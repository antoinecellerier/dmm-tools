// `pub` only on what the binaries can reach; the rest is `pub(crate)`.
#![warn(unreachable_pub)]

pub mod alarm;
pub mod clock;
pub mod detect;
pub mod error;
pub mod flags;
pub mod measurement;
pub mod mock;
pub mod protocol;
pub mod replay;
pub mod specs;
pub mod stats;
pub mod stream;
pub mod text;
pub mod transform;
pub mod transport;

pub use clock::Clock;
/// How an Android application, which has no environment, asks for a short
/// Bluetooth interval on every peer, as `DMM_BLE_SHORT_INTERVAL=1` does.
#[cfg(all(target_os = "android", feature = "bluetooth"))]
pub use transport::ble::set_short_interval_for_every_peer;
/// How an Android application gives the library its USB cables.
#[cfg(target_os = "android")]
pub use transport::hid::{UsbCable, UsbHost, UsbRefusal, set_usb_host};
/// How an Android application gives the library its classic Bluetooth SPP
/// peers and RFCOMM sockets.
#[cfg(any(target_os = "android", test))]
pub use transport::spp_host::{SppHost, SppHostIssue, SppHostPeer, set_spp_host};

use error::{Error, Result};
use log::{debug, info, warn};
use protocol::Protocol;
use protocol::registry::{self, SelectableDevice};
use std::time::{Duration, Instant};
use transport::{Transport, ble, open};

/// Top-level handle for communicating with the multimeter.
pub struct Dmm<T: Transport> {
    transport: T,
    protocol: Box<dyn Protocol>,
    /// The session's time base. Real unless a mock or replay session was
    /// opened with a clock of its own; see [`Dmm::clock`].
    clock: Clock,
    /// Whether the protocol stamps its own readings; see
    /// [`Dmm::with_protocol_timestamps`].
    protocol_stamps: bool,
    /// The name the meter gave on this link, once it has: to detection
    /// ([`Dmm::from_detected`]), to the ask ahead of `init`
    /// ([`Protocol::name_before_init`]) or to [`Dmm::get_name`]. The one copy
    /// of it, for every family; the binaries take it from here rather than
    /// asking the meter: asking again costs a round trip, and a UT61+ beeps
    /// at every ask.
    name: Option<String>,
    /// When the last read returned (or the session opened), on
    /// [`Clock::queue_now`]: how long a streaming meter's frames have been
    /// queuing unread.
    last_read: Instant,
    /// The last read timed out, so a polled meter's late reply may still
    /// arrive and be taken for the next request's.
    timed_out: bool,
}

/// How long a streaming meter can go unread before what it queued meanwhile
/// is dropped. A loop reading continuously never gets near it; Pause, a
/// reconnect, detection or a stalled caller do. Measured in real time, which
/// a queue fills in: on a fast mock clock, session time would count a
/// millisecond's stall as seconds away and drop a replay's frames. A manual
/// clock is the exception, see [`Clock::queue_now`]. On our UT61E+ behind a
/// UT-D07B, the first reading after a 10-minute GUI Pause was current, memory
/// stayed flat and a HOLD sent then landed at once (2026-09-28, #25). What a
/// HID meter queued is old, not recent: Linux's hidraw skips a report that
/// would fill its 64-slot ring (`hidraw_report_event`), so it keeps the oldest
/// (kernel source; not yet seen on a meter).
const RESYNC_AFTER: Duration = Duration::from_millis(250);

impl<T: Transport + 'static> Dmm<T> {
    /// This session with its transport type erased, the type a meter opened
    /// on a cable has: so a caller that opens either a simulated meter or a
    /// real one gets one type back.
    pub fn boxed(self) -> Dmm<Box<dyn Transport>> {
        Dmm {
            transport: Box::new(self.transport),
            protocol: self.protocol,
            clock: self.clock,
            protocol_stamps: self.protocol_stamps,
            name: self.name,
            last_read: self.last_read,
            timed_out: self.timed_out,
        }
    }
}

impl<T: Transport> Dmm<T> {
    /// Create a new Dmm with the given transport and protocol.
    pub fn new(transport: T, protocol: Box<dyn Protocol>) -> Result<Self> {
        Self::open(transport, protocol, None)
    }

    /// Open the meter [`detect::detect_device`] identified on `transport`,
    /// with the registry entry it picked and the name it reported: the meter
    /// has answered on this link already, so it is not asked again.
    pub fn from_detected(transport: T, detected: &detect::Detected) -> Result<Self> {
        let protocol = (detected.device.new_protocol)();
        Self::open(transport, protocol, detected.reported_name.clone())
    }

    /// `name` is the one the meter already gave, to detection or in a
    /// recording's header, so [`Dmm::get_name`] doesn't ask for it again.
    fn open(transport: T, protocol: Box<dyn Protocol>, name: Option<String>) -> Result<Self> {
        let clock = Clock::real();
        let mut dmm = Self {
            transport,
            protocol,
            last_read: clock.queue_now(),
            timed_out: false,
            clock,
            protocol_stamps: false,
            name,
        };
        if dmm.protocol.name_before_init(&dmm.transport) {
            dmm.ask_name_before_init();
        }
        dmm.protocol.init(&dmm.transport)?;
        let profile = dmm.protocol.profile();
        info!("connected to {}", profile.display_name());
        Ok(dmm)
    }

    /// The name, for a meter that wants it asked before `init` starts it. A
    /// name already in hand will do: the meter gave it on this link. No name
    /// is no reason to give up: `init` runs either way.
    fn ask_name_before_init(&mut self) {
        match self.get_name() {
            Ok(Some(_)) => {}
            Ok(None) => debug!("no name before init; starting the meter anyway"),
            Err(e) => debug!("no name before init ({e}); starting the meter anyway"),
        }
    }

    /// Stamp this session's readings with `clock` instead of wall time.
    ///
    /// `pub(crate)` because the only sessions that run on a non-real clock are
    /// mock and replay ones, opened through [`mock::open_mock_clocked`] and
    /// [`replay::Replay::open`].
    pub(crate) fn with_clock(mut self, clock: Clock) -> Self {
        self.last_read = clock.queue_now();
        self.clock = clock;
        self
    }

    /// Keep the timestamp the protocol put on each reading.
    ///
    /// `pub(crate)` for [`replay`], the one protocol that knows when its
    /// readings happened: a recording's samples carry the session time they
    /// were taken at, and re-stamping them would move each one to whenever
    /// its playback sleep happened to end.
    pub(crate) fn with_protocol_timestamps(mut self) -> Self {
        self.protocol_stamps = true;
        self
    }

    /// The clock this session's readings are stamped with.
    ///
    /// Callers that need session time — the pacing loop, the wall time of a
    /// moment with no reading ([`Clock::wall_time_for`]) — take it from here
    /// rather than reading `Instant::now()`, so a scaled or preseeded session
    /// stays consistent with its own timestamps.
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// The link this session reads through, for link-level queries: which
    /// link, the transport's name, info and status, the Bluetooth selector.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Whether the session has nothing more to read: a replay past its end.
    pub fn ended(&self) -> bool {
        self.protocol.ended()
    }

    /// Whether this meter answers requests or sends readings on its own.
    pub fn delivery(&self) -> protocol::Delivery {
        self.protocol.delivery()
    }

    /// Request a single measurement from the meter.
    ///
    /// Enriches the parsed measurement with the protocol's per-range and
    /// per-mode spec metadata when available, so consumers can display
    /// resolution/accuracy/impedance without knowing which protocol family
    /// they're talking to.
    pub fn request_measurement(&mut self) -> Result<measurement::Measurement> {
        self.drop_stale_input()?;
        let result = self.protocol.request_measurement(&self.transport);
        self.mark_read(&result);
        let mut m = result?;
        m.spec = self.protocol.spec_info(&m);
        m.mode_spec = self.protocol.mode_spec_info(&m);
        // Session time is stamped here and nowhere else: the parsers set
        // `Instant::now()` when they build the measurement, which is the same
        // thing on a real clock and wrong on any other. The exception is a
        // replay, whose samples already carry the session time they were
        // recorded at — so its exports are the recording's own timestamps.
        if !self.protocol_stamps {
            m.timestamp = self.clock.now();
        }
        m.wall_time = self.clock.wall_time_for(m.timestamp);
        Ok(m)
    }

    /// Send a named command to the meter (e.g. "hold", "range", "auto").
    pub fn send_command(&mut self, command: &str) -> Result<()> {
        self.drop_stale_input()?;
        let result = self.protocol.send_command(&self.transport, command);
        self.mark_read(&result);
        result
    }

    /// Values `setting` can be switched to from where the meter sits now.
    ///
    /// Empty for families that cannot drive the setting remotely. A one-entry
    /// list is the live value alone, which is the same offer, so a caller
    /// draws the control only once the list holds more than one entry.
    pub fn choices(
        &self,
        setting: protocol::Setting,
        current: &measurement::Measurement,
    ) -> Vec<protocol::Choice> {
        self.protocol.choices(setting, current)
    }

    /// Switch `setting` to one of the values [`Dmm::choices`] listed.
    pub fn select(&mut self, setting: protocol::Setting, id: u16) -> Result<()> {
        self.drop_stale_input()?;
        let result = self.protocol.select(&self.transport, setting, id);
        self.mark_read(&result);
        result
    }

    /// Drop what the meter sent that nobody read, before a read or command
    /// that must see the meter as it is now. A streaming meter queues frames
    /// all the while it is not read, so after [`RESYNC_AFTER`] away the next
    /// frame in line is an old one; a polled meter queues only a reply that
    /// came after its request timed out, which the next request would
    /// otherwise take for its own answer.
    fn drop_stale_input(&mut self) -> Result<()> {
        let stale = match self.protocol.delivery() {
            protocol::Delivery::Streamed => self
                .clock
                .queue_now()
                .checked_duration_since(self.last_read)
                .is_some_and(|away| away > RESYNC_AFTER),
            protocol::Delivery::Polled => self.timed_out,
        };
        if stale {
            debug!("dropping what the meter queued while nobody read it");
            self.protocol.discard_input(&self.transport)?;
        }
        Ok(())
    }

    fn mark_read<R>(&mut self, result: &Result<R>) {
        self.last_read = self.clock.queue_now();
        self.timed_out = matches!(result, Err(Error::Timeout));
    }

    /// The meter's name for itself: the one it already gave on this link,
    /// else asked of it, and kept once it answers. `None` for a family with no
    /// name query.
    pub fn get_name(&mut self) -> Result<Option<String>> {
        if let Some(name) = &self.name {
            return Ok(Some(name.clone()));
        }
        let name = self.protocol.get_name(&self.transport)?;
        if name.is_some() {
            self.name.clone_from(&name);
            // Once per session: the name is asked once. For the log: both
            // apps say it themselves, with what to pick.
            if let (Some(name), Some(entry)) = (&name, self.named_other_model()) {
                info!(
                    "the meter reports {name:?}, the name of entry {}, not the {} it was opened as",
                    entry.id,
                    self.protocol.profile().display_name()
                );
            }
        }
        Ok(name)
    }

    /// The entry the meter's own name names when it is not the model this
    /// session was opened as: a UT161E opened as a UT61E+ shows the UT61E+'s
    /// fuses, a UT61E+ opened as a UT61B+ reads with the wrong range tables,
    /// an OWON meter opened as another model has its keys refused.
    /// `None` until the meter has given its name, and for a name no entry
    /// claims (a model the registry lacks still reads with the tables chosen).
    pub fn named_other_model(&self) -> Option<&'static SelectableDevice> {
        let named = self.protocol.entry_named(self.name.as_deref()?)?;
        (named.id != self.protocol.profile().id).then_some(named)
    }

    /// The entry whose data the meter sends, once its packets showed it is
    /// another model than the one this session was opened as
    /// ([`Protocol::sends_other_entry`]).
    pub fn sends_other_model(&self) -> Option<&'static SelectableDevice> {
        self.protocol.sends_other_entry()
    }

    /// The Bluetooth name a meter with the radio built in goes by, when its
    /// entry lists none like it: it was opened by address, and is worth a
    /// report, since a search by name does not find it. `None` on every
    /// other link, and for a peer no name was heard from.
    pub fn unlisted_bluetooth_name(&self) -> Option<&str> {
        let advertised = self.transport.advertised_name()?;
        registry::find_device(self.protocol.profile().id)?
            .lacks_bluetooth_name(advertised)
            .then_some(advertised)
    }

    /// The name the meter already gave on this link, without asking it: for
    /// a caller that shows the name only when it costs nothing.
    pub fn known_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Get the device profile.
    pub fn profile(&self) -> &protocol::DeviceProfile {
        self.protocol.profile()
    }

    /// The longest one exchange waits on a meter that has gone silent: a read,
    /// or a press and the read after it.
    pub fn read_wait(&self) -> std::time::Duration {
        self.protocol.read_wait()
    }

    /// Whether the meter itself sends some readings two at a time
    /// ([`protocol::Protocol::groups_readings`]).
    pub(crate) fn groups_readings(&self) -> bool {
        self.protocol.groups_readings()
    }

    /// Get capture steps defined by the protocol.
    pub fn capture_steps(&self) -> Vec<protocol::CaptureStep> {
        self.protocol.capture_steps()
    }
}

/// The entries of the meters with the radio built in whose name the peer on
/// `transport` advertises ([`registry::advertising`]): what the meter on the
/// far end can be, before any frame. Empty for an adapter, a cable, or a
/// peer no name was heard from.
///
/// Non-empty is what makes the link a meter's own radio rather than an
/// adapter in front of one (`built_in_radio`, [`crate::transport::Link::full_name`]).
/// Kept out of the transport, which reports the name alone: which meters
/// advertise it is the registry's business, and several may.
pub(crate) fn built_in_meters(transport: &dyn Transport) -> Vec<&'static SelectableDevice> {
    transport
        .advertised_name()
        .map_or_else(Vec::new, registry::advertising)
}

/// The Bluetooth link, as `--adapter`, `dmm-cli list` and the detection
/// engine name it.
///
/// Not a [`KnownTransport`](transport::open::KnownTransport): that table is
/// the USB one, and the udev and VID:PID invariants that guard it have
/// nothing to say about a radio. It still appears in the registry entries'
/// links, which is what puts the UT61+'s fingerprint on this link for
/// detection.
pub const BLUETOOTH: &str = "Bluetooth";

/// The classic Bluetooth serial (SPP/RFCOMM) link, as `dmm-cli list` and the
/// registry entries name it. [`BLUETOOTH`] is the BLE link; both report
/// [`transport::Link::Bluetooth`] to the user.
pub const BLUETOOTH_SPP: &str = "Bluetooth SPP";

/// Whether this build can reach the Bluetooth link at all.
///
/// The open path answers this for itself; a binary needs it where nothing was
/// opened — `dmm-cli list` deciding whether its "nothing found" help may
/// offer Bluetooth steps.
pub const BLUETOOTH_SUPPORTED: bool = cfg!(feature = "bluetooth");

/// Whether this build has the classic Bluetooth SPP transport (Linux, Windows
/// and Android, with the `bluetooth` feature).
pub const BLUETOOTH_SPP_SUPPORTED: bool = cfg!(all(
    feature = "bluetooth",
    any(
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    )
));

/// Whether an open of `device` with no adapter named would look over
/// Bluetooth once no cable answered, if searching the radio is on: a meter
/// behind a Bluetooth adapter, and every meter when none is named. For the
/// help a failed open gets when the search was switched off. False in a
/// build without Bluetooth, and for a meter with the radio built in, which
/// opens over Bluetooth alone and fails on its own terms.
pub fn searches_bluetooth(device: Option<&SelectableDevice>) -> bool {
    match device {
        None => BLUETOOTH_SUPPORTED || BLUETOOTH_SPP_SUPPORTED,
        Some(d) if d.bluetooth_only() => false,
        Some(d) => d.links.iter().any(|link| {
            (*link == BLUETOOTH && BLUETOOTH_SUPPORTED)
                || (*link == BLUETOOTH_SPP && BLUETOOTH_SPP_SUPPORTED)
        }),
    }
}

/// What a caller asks of the open path besides which meter to open.
///
/// The two travel together everywhere an open happens, so they are one value
/// rather than a pair of arguments each caller has to keep in the right order.
#[derive(Debug, Clone, Copy)]
pub struct OpenOptions<'a> {
    /// A specific adapter to open — a USB one by serial number or HID device
    /// path (as shown by [`list_devices`]), a Bluetooth one by address or
    /// peripheral identifier (as shown by [`list_bluetooth_devices`]).
    /// `None` picks the first matching adapter (and logs a warning if several
    /// are found).
    pub adapter: Option<&'a str>,
    /// Whether an open with nothing on the bus may go on to look for a
    /// Bluetooth adapter or meter in range. Off, nothing scans the radio — but an
    /// address in `adapter` is still opened, having been asked for by name.
    pub bluetooth: bool,
    /// The Bluetooth device to open when the radio gets its turn, by address
    /// or peripheral identifier, in place of the first one in range whose
    /// name the meter's entry takes: a meter that goes by another name, or
    /// one adapter among several. Unlike [`adapter`](Self::adapter) it leaves
    /// the rest of the open as it is: USB cables are still tried first, and
    /// it is not looked at when the meter has no Bluetooth link or
    /// [`bluetooth`](Self::bluetooth) is off. No other device is opened when
    /// this one does not answer.
    pub bluetooth_peer: Option<&'a str>,
    /// Calls a Bluetooth open off. Once the flag is set, a search or connect
    /// in flight is abandoned, what it brought up is taken down, and the open
    /// returns [`Error::Cancelled`](error::Error::Cancelled). A USB open, and
    /// the detection that follows any open, run to their end: each is
    /// bounded, and quick next to a Bluetooth bring-up. `None` lets every
    /// open run to its end.
    pub stop: Option<&'a std::sync::atomic::AtomicBool>,
    /// Where an open that searches the radio by name leaves the other named
    /// devices its scan heard, as [`BluetoothListing::unrecognised`] lists
    /// them: a meter going by a name no entry lists is among them, and
    /// [`adapter`](Self::adapter) opens one. A caller that found no meter can
    /// then offer them without a second scan. Written whether or not the open
    /// succeeds, and left alone when no such search ran. `None` asks for
    /// nothing.
    pub heard: Option<&'a std::sync::Mutex<Vec<DeviceInfo>>>,
}

impl<'a> OpenOptions<'a> {
    /// Open whatever answers first, radio included: what a caller with no
    /// settings of its own wants.
    pub fn new() -> Self {
        Self {
            adapter: None,
            bluetooth: true,
            bluetooth_peer: None,
            stop: None,
            heard: None,
        }
    }
}

impl Default for OpenOptions<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// Open a named meter, picking the link it is on.
///
/// Tries the meter's USB cables, then the others it can be on (CP2110, CH9329,
/// CH9325, BU-86X, see `usb_candidates` in `transport/open.rs`), then an
/// adapter in Bluetooth range.
/// Returns a type-erased `Dmm<Box<dyn Transport>>` suitable for both CLI and GUI.
///
/// The same for a meter not named yet is [`open_auto`], which identifies it
/// from the bytes it sends.
pub fn open_device(
    device: &SelectableDevice,
    opts: OpenOptions<'_>,
) -> Result<Dmm<Box<dyn Transport>>> {
    Dmm::new(
        open_device_transport(device, opts)?,
        (device.new_protocol)(),
    )
}

/// Open the link a named meter is on, without running `Protocol::init`.
///
/// Lets a caller wrap the transport — recording wire bytes, say — before the
/// init handshake runs, so those bytes are observable too. Pass it with the
/// entry's protocol to [`Dmm::new`] to finish opening the device.
///
/// The same for a meter not named yet is [`open_transport`], then
/// [`detect::detect_device`] and [`Dmm::from_detected`], which keeps the name
/// detection got.
pub fn open_device_transport(
    device: &SelectableDevice,
    opts: OpenOptions<'_>,
) -> Result<Box<dyn Transport>> {
    if device.bluetooth_only() {
        return open::open_bluetooth_only(device, opts);
    }
    let peers = open::bluetooth_peers(Some(device));
    open::open_links(device.links, &peers, Some(device), opts)
}

/// Open the meter on the cable without being told which one it is.
///
/// Opens the first bridge found, identifies the meter on it
/// ([`detect::detect_device`]) and opens it with the entry that came back.
/// The [`detect::Detected`] is returned as well, so a caller can tell the user
/// which meter was picked and what name it reported.
pub fn open_auto(opts: OpenOptions<'_>) -> Result<(Dmm<Box<dyn Transport>>, detect::Detected)> {
    let (transport, detected) = open_detected(opts)?;
    Ok((Dmm::from_detected(transport, &detected)?, detected))
}

/// Open a bridge with no family in mind and identify the meter behind it.
fn open_detected(opts: OpenOptions<'_>) -> Result<(Box<dyn Transport>, detect::Detected)> {
    // No family, so no link to prefer: whichever bridge answers first is the
    // one the meter is probed through.
    let transport = open_transport(&[], opts)?;
    let detected = detect::detect_device(&*transport)?;
    Ok((transport, detected))
}

/// Open a bridge and hand back the transport alone, with no protocol, for a
/// meter not identified yet.
///
/// `preferred` orders the links to try, empty when nothing is known about
/// the meter; on the radio, any adapter or meter we support is taken, since
/// detection picks the entry afterwards. Which bridge it opened is the
/// transport's [`Transport::transport_name`].
///
/// The USB bus comes first and Bluetooth is the fallback, which has one known
/// consequence: a cable with a silent meter on it wins over a live meter on a
/// UT-D07B, and detection ends in [`Error::DeviceNotIdentified`] on the cable.
/// Unplug it, or name the adapter.
///
/// This is the split half of [`open_auto`]: a caller that wants to wrap the
/// transport before *any* byte flows — recording the detection probe itself,
/// say — opens it here, detects separately and finishes with
/// [`Dmm::from_detected`].
pub fn open_transport(
    preferred: &[&'static str],
    opts: OpenOptions<'_>,
) -> Result<Box<dyn Transport>> {
    open::open_links(preferred, &open::bluetooth_peers(None), None, opts)
}

/// The hardware meters reachable over `bridge`, the inverse of an entry's
/// `links`.
///
/// What the "no meter answered" help lists: with nothing identified on a
/// bridge, these are the meters that could have been on it, and their
/// activation instructions are what the user has to act on.
pub fn devices_on_bridge(bridge: &str) -> Vec<&'static SelectableDevice> {
    registry::DEVICES
        .iter()
        .copied()
        .filter(|d| is_on_bridge(d, bridge))
        .collect()
}

/// The kinds of cable ([`DeviceInfo::transport`]) an open of `device` with
/// no adapter named may take, in the order it tries them: every kind for an
/// open with no meter named.
pub fn cable_kinds(device: Option<&SelectableDevice>) -> Vec<&'static str> {
    open::cable_kinds(device.map_or(&[], |device| device.links))
}

/// Whether `device` is a hardware meter reachable over `bridge`: the test
/// [`devices_on_bridge`] applies to the whole registry, for a caller holding
/// only some of its entries.
pub(crate) fn is_on_bridge(device: &SelectableDevice, bridge: &str) -> bool {
    device.requires_hardware && device.links.contains(&bridge)
}

/// List all connected USB adapters (CP2110, CH9329, CH9325, BU-86X).
///
/// USB only, and instant: the Bluetooth adapters and meters in range come from
/// [`list_bluetooth_devices`], which has to scan for them.
pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    open::list_usb()
}

/// The Bluetooth adapters and meters with the radio built in that are
/// in range, then the known ones the scan did not hear
/// ([`DeviceInfo::not_heard`]).
///
/// Separate from [`list_devices`] because it scans, which takes seconds: the
/// USB listing backs a GUI control and has to stay instant. `path` is what
/// `--adapter` takes to pin one — its address, or the peripheral identifier
/// on a platform that exposes no address.
pub fn list_bluetooth_devices() -> Result<BluetoothListing> {
    let mut listing = BluetoothListing::default();
    let mut first_error = None;
    let mut any_ok = false;
    match ble::list(&open::bluetooth_peers(None)) {
        Ok(found) => {
            any_ok = true;
            listing.devices.extend(found.devices);
            listing.unrecognised.extend(found.unrecognised);
        }
        Err(e) => first_error = Some(e),
    }
    if BLUETOOTH_SPP_SUPPORTED {
        match transport::spp::list(&open::spp_peers(None)) {
            Ok(found) => {
                any_ok = true;
                listing.devices.extend(found.devices);
                listing.unrecognised.extend(found.unrecognised);
            }
            Err(e) => {
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }
    if any_ok {
        Ok(listing)
    } else if let Some(err) = first_error {
        Err(err)
    } else {
        Ok(listing)
    }
}

/// What a Bluetooth scan turned up, for a listing.
#[derive(Debug, Clone, Default)]
pub struct BluetoothListing {
    /// The adapters and meters in range, then the known ones the scan did
    /// not hear ([`DeviceInfo::not_heard`]).
    pub devices: Vec<DeviceInfo>,
    /// The other named devices the scan heard, strongest signal first and
    /// bounded: no entry lists a name of theirs, so a meter going by an
    /// unexpected one is among them, with the neighbours' phones and
    /// speakers. `path` opens one as `--adapter` does.
    pub unrecognised: Vec<DeviceInfo>,
}

/// Whether an `--adapter` value names a Bluetooth adapter rather than a USB
/// one — an address or a peripheral identifier, neither of which a HID serial
/// number or device path can look like.
///
/// The open path decides this for itself; both binaries ask so that an
/// adapter nothing answered is explained in terms of the link it was on. A
/// build without the `bluetooth` feature answers `false`: there is no radio
/// for the value to have named.
pub fn is_bluetooth_selector(selector: &str) -> bool {
    ble::is_bluetooth_selector(selector)
}

/// Information about a connected adapter.
#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub path: String,
    pub product: Option<String>,
    pub serial: Option<String>,
    /// Transport type: "CP2110", "CH9329", "CH9325", "BU-86X", "USBTMC",
    /// or [`BLUETOOTH`].
    pub transport: &'static str,
    /// A Bluetooth adapter the platform knows (paired) that the scan did not
    /// hear: asleep, or missed by the scan. `--adapter` still tries it.
    /// Always false for a cable.
    pub not_heard: bool,
}

impl std::fmt::Display for DeviceInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} [{}]", self.path, self.transport)?;
        if let Some(ref product) = self.product {
            write!(f, " — {product}")?;
        }
        if let Some(ref serial) = self.serial {
            write!(f, " (S/N: {serial})")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ut61eplus::Ut61PlusProtocol;
    use crate::transport::mock::MockTransport;
    use crate::transport::open::KNOWN_TRANSPORTS;

    /// A meter whose every reading is one byte off the transport, streamed
    /// or polled; the polled one writes a request byte first.
    struct ByteMeter(protocol::Delivery);

    const BYTE_METER: protocol::DeviceProfile = protocol::DeviceProfile {
        id: "byte-meter",
        stability: protocol::Stability::Verified,
        supported_commands: &[],
        max_aux_values: 0,
        verification_issue: None,
        meter_keys: protocol::MeterKeys::NONE,
    };

    impl Protocol for ByteMeter {
        fn init(&mut self, _t: &dyn Transport) -> Result<()> {
            Ok(())
        }
        fn request_measurement(&mut self, t: &dyn Transport) -> Result<measurement::Measurement> {
            if self.0 == protocol::Delivery::Polled {
                t.write(&[0x5E])?;
            }
            let mut buf = [0u8; 1];
            match t.read_timeout(&mut buf, 0)? {
                0 => Err(Error::Timeout),
                _ => Ok(measurement::Measurement::from_payload(
                    &buf,
                    measurement::MeasuredValue::Overload,
                )),
            }
        }
        fn delivery(&self) -> protocol::Delivery {
            self.0
        }
        fn discard_input(&mut self, t: &dyn Transport) -> Result<()> {
            protocol::framing::discard_queued(t)
        }
        fn parse_payload(&self, payload: &[u8]) -> Result<measurement::Measurement> {
            Ok(measurement::Measurement::from_payload(
                payload,
                measurement::MeasuredValue::Overload,
            ))
        }
        fn profile(&self) -> &protocol::DeviceProfile {
            &BYTE_METER
        }
    }

    fn byte_meter(delivery: protocol::Delivery, queued: &[u8]) -> (Dmm<MockTransport>, Clock) {
        let clock = Clock::manual();
        let transport = MockTransport::new(queued.iter().map(|&b| vec![b]).collect());
        let dmm = Dmm::new(transport, Box::new(ByteMeter(delivery)))
            .unwrap()
            .with_clock(clock.clone());
        (dmm, clock)
    }

    fn byte(dmm: &mut Dmm<MockTransport>) -> Result<u8> {
        dmm.request_measurement().map(|m| m.raw_payload[0])
    }

    /// The radio is searched for a meter behind an adapter and for one not
    /// named, never for a cable-only meter or one with the radio built in,
    /// which opens over Bluetooth alone.
    #[test]
    fn bluetooth_is_searched_for_adapter_meters_and_auto() {
        let entry = |id| registry::find_device(id).expect("registry entry");
        assert_eq!(searches_bluetooth(None), BLUETOOTH_SUPPORTED);
        assert_eq!(
            searches_bluetooth(Some(entry("ut61eplus"))),
            BLUETOOTH_SUPPORTED
        );
        assert!(!searches_bluetooth(Some(entry("bm86x"))));
        assert!(!searches_bluetooth(Some(entry("ut60bt"))));
        assert_eq!(
            searches_bluetooth(Some(entry("opendm40"))),
            BLUETOOTH_SPP_SUPPORTED
        );
    }

    /// The help's answer is the open's own: for every hardware entry that
    /// opens by its links, the radio gets a turn exactly when
    /// `searches_bluetooth` says, with searching on and no adapter named.
    #[test]
    fn searches_bluetooth_agrees_with_the_open() {
        let opts = OpenOptions::new();
        for device in registry::DEVICES
            .iter()
            .filter(|d| d.requires_hardware && !d.bluetooth_only())
        {
            assert_eq!(
                searches_bluetooth(Some(device)),
                crate::transport::open::bluetooth_is_next(device.links, opts),
                "{}",
                device.id
            );
        }
        assert_eq!(
            searches_bluetooth(None),
            crate::transport::open::bluetooth_is_next(&[], opts)
        );
    }

    #[test]
    fn a_streaming_meter_left_unread_drops_what_it_queued() {
        let (mut dmm, clock) = byte_meter(protocol::Delivery::Streamed, &[1, 2, 3]);
        assert_eq!(byte(&mut dmm).unwrap(), 1);
        clock.advance(RESYNC_AFTER + Duration::from_millis(1));
        // 2 and 3 were sent while nobody read: gone, and nothing fresh yet.
        assert!(matches!(byte(&mut dmm), Err(Error::Timeout)));
        dmm.transport().push_response(vec![4]);
        assert_eq!(byte(&mut dmm).unwrap(), 4);
    }

    #[test]
    fn a_streaming_meter_read_in_time_keeps_its_frames() {
        let (mut dmm, clock) = byte_meter(protocol::Delivery::Streamed, &[1, 2, 3]);
        assert_eq!(byte(&mut dmm).unwrap(), 1);
        clock.advance(RESYNC_AFTER);
        assert_eq!(byte(&mut dmm).unwrap(), 2);
    }

    /// A fast mock clock runs session time far ahead of the real time a
    /// stall takes: a millisecond between reads is no pause.
    #[test]
    fn a_fast_clock_does_not_count_a_short_stall_as_away() {
        let clock = Clock::scaled(1000.0);
        let transport = MockTransport::new(vec![vec![1], vec![2]]);
        let mut dmm = Dmm::new(transport, Box::new(ByteMeter(protocol::Delivery::Streamed)))
            .unwrap()
            .with_clock(clock);
        assert_eq!(byte(&mut dmm).unwrap(), 1);
        std::thread::sleep(Duration::from_millis(1));
        assert_eq!(byte(&mut dmm).unwrap(), 2);
    }

    #[test]
    fn a_command_after_a_pause_starts_from_a_fresh_frame() {
        let (mut dmm, clock) = byte_meter(protocol::Delivery::Streamed, &[1, 2, 3]);
        assert_eq!(byte(&mut dmm).unwrap(), 1);
        clock.advance(Duration::from_secs(60));
        // The byte meter takes no commands; the stale frames go all the same.
        assert!(dmm.send_command("hold").is_err());
        dmm.transport().push_response(vec![4]);
        assert_eq!(byte(&mut dmm).unwrap(), 4);
    }

    #[test]
    fn a_reply_late_for_a_timed_out_poll_is_not_the_next_answer() {
        let (mut dmm, clock) = byte_meter(protocol::Delivery::Polled, &[]);
        assert!(matches!(byte(&mut dmm), Err(Error::Timeout)));
        // The first request's reply turns up late, before the next request;
        // the next request's own reply follows its write.
        dmm.transport().push_response(vec![7]);
        dmm.transport().push_reply(vec![8]);
        clock.advance(Duration::from_secs(1));
        assert_eq!(byte(&mut dmm).unwrap(), 8);
    }

    #[test]
    fn a_polled_meter_that_answered_keeps_what_is_queued() {
        // Nothing timed out, so nothing can be late: the queue is left alone.
        let (mut dmm, clock) = byte_meter(protocol::Delivery::Polled, &[1, 2]);
        assert_eq!(byte(&mut dmm).unwrap(), 1);
        clock.advance(Duration::from_secs(60));
        assert_eq!(byte(&mut dmm).unwrap(), 2);
    }

    #[test]
    fn a_lost_link_during_the_discard_is_the_answer() {
        let clock = Clock::manual();
        let lost = MockTransport::new(Vec::new()).fail_after(0, || Error::LinkLost);
        let mut dmm = Dmm::new(lost, Box::new(ByteMeter(protocol::Delivery::Streamed)))
            .unwrap()
            .with_clock(clock.clone());
        clock.advance(Duration::from_secs(1));
        assert!(matches!(dmm.request_measurement(), Err(Error::LinkLost)));
    }

    /// Build a complete response frame (header + length + payload + checksum)
    /// for a measurement with the given parameters.
    fn make_measurement_response(
        mode: u8,
        range: u8,
        display: &[u8; 7],
        progress: (u8, u8),
        flags: (u8, u8, u8),
    ) -> Vec<u8> {
        let payload: Vec<u8> = vec![
            mode,         // raw, no 0x30 prefix
            range | 0x30, // has 0x30 prefix
            display[0],
            display[1],
            display[2],
            display[3],
            display[4],
            display[5],
            display[6],
            progress.0,     // raw, no 0x30 prefix
            progress.1,     // raw, no 0x30 prefix
            flags.0 | 0x30, // has 0x30 prefix
            flags.1 | 0x30, // has 0x30 prefix
            flags.2 | 0x30, // has 0x30 prefix
        ];
        crate::protocol::framing::test_frame_be16(&payload)
    }

    #[test]
    fn dmm_request_measurement() {
        let response =
            make_measurement_response(0x02, 0x01, b"  5.678", (0x05, 0x0A), (0x00, 0x00, 0x00));
        let mock = MockTransport::new(vec![response]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.unit, "V");
        assert!(m.flags.auto_range);
    }

    #[test]
    fn dmm_split_response() {
        let full =
            make_measurement_response(0x06, 0x02, b" 12.345", (0x00, 0x00), (0x00, 0x00, 0x00));
        let (part1, part2) = full.split_at(10);
        let mock = MockTransport::new(vec![part1.to_vec(), part2.to_vec()]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "Ω");
        assert_eq!(m.range_label, "22kΩ");
    }

    #[test]
    fn dmm_timeout() {
        let mock = MockTransport::new(vec![]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let result = dmm.request_measurement();
        assert!(matches!(result, Err(Error::Timeout)));
    }

    #[test]
    fn dmm_sends_correct_request_bytes() {
        let response =
            make_measurement_response(0x02, 0x00, b" 0.0000", (0x00, 0x00), (0x00, 0x00, 0x00));
        let mock = MockTransport::new(vec![response]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let _ = dmm.request_measurement().unwrap();

        let written = dmm.transport.written.borrow();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0], [0xAB, 0xCD, 0x03, 0x5E, 0x01, 0xD9]);
    }

    #[test]
    fn dmm_send_command() {
        let mock = MockTransport::new(vec![]);
        mock.push_reply(crate::protocol::test_support::UT61_ACK.to_vec());
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        dmm.send_command("hold").unwrap();

        let written = dmm.transport.written.borrow();
        assert_eq!(written.len(), 1);
        assert_eq!(
            written[0],
            crate::protocol::ut61eplus::command::Command::Hold.encode()
        );
    }

    #[test]
    fn dmm_unsupported_command() {
        let mock = MockTransport::new(vec![]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let result = dmm.send_command("nonexistent");
        assert!(matches!(result, Err(Error::UnsupportedCommand(_))));
    }

    #[test]
    fn dmm_response_with_leading_garbage() {
        let mut data = vec![0xFF, 0xFE, 0x00];
        data.extend_from_slice(&make_measurement_response(
            0x00,
            0x00,
            b"  1.234",
            (0x00, 0x00),
            (0x00, 0x00, 0x00),
        ));
        let mock = MockTransport::new(vec![data]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "AC V");
    }

    #[test]
    fn dmm_multiple_measurements() {
        let r1 =
            make_measurement_response(0x02, 0x00, b"  1.000", (0x00, 0x00), (0x00, 0x00, 0x00));
        let r2 =
            make_measurement_response(0x02, 0x00, b"  2.000", (0x00, 0x00), (0x00, 0x00, 0x00));
        let mock = MockTransport::new(vec![r1, r2]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m1 = dmm.request_measurement().unwrap();
        let m2 = dmm.request_measurement().unwrap();
        assert!(
            matches!(m1.value, measurement::MeasuredValue::Normal(v) if (v - 1.0).abs() < 1e-6)
        );
        assert!(
            matches!(m2.value, measurement::MeasuredValue::Normal(v) if (v - 2.0).abs() < 1e-6)
        );
    }

    /// Readings carry session time, not the instant the parser happened to
    /// build them: a scaled or preseeded session must be able to hand out
    /// timestamps its own clock agrees with.
    #[test]
    fn dmm_stamps_readings_with_its_clock() {
        let r1 =
            make_measurement_response(0x02, 0x00, b"  1.000", (0x00, 0x00), (0x00, 0x00, 0x00));
        let r2 =
            make_measurement_response(0x02, 0x00, b"  2.000", (0x00, 0x00), (0x00, 0x00, 0x00));
        let clock = Clock::manual();
        let mock = MockTransport::new(vec![r1, r2]);
        let mut dmm = Dmm::new(mock, Box::new(Ut61PlusProtocol::new()))
            .unwrap()
            .with_clock(clock.clone());

        let m1 = dmm.request_measurement().unwrap();
        assert_eq!(m1.timestamp, clock.now());

        clock.advance(std::time::Duration::from_secs(5));
        let m2 = dmm.request_measurement().unwrap();
        assert_eq!(
            m2.timestamp.saturating_duration_since(m1.timestamp),
            std::time::Duration::from_secs(5)
        );
    }

    /// A mock on the named link, as `open_transport` hands one back.
    struct Link {
        mock: MockTransport,
        name: &'static str,
    }

    impl Transport for Link {
        fn write(&self, data: &[u8]) -> Result<()> {
            self.mock.write(data)
        }
        fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
            self.mock.read_timeout(buf, timeout_ms)
        }
        fn set_baud(&self, baud: u32) -> Result<()> {
            self.mock.set_baud(baud)
        }
        fn transport_name(&self) -> &'static str {
            self.name
        }
        fn link(&self) -> Option<transport::Link> {
            Some(transport::Link::of_bridge(self.name))
        }
    }

    /// What a caller does with the name once the session is open.
    #[derive(Clone, Copy, Debug)]
    enum NameUse {
        /// `read` in text, CSV or JSON, and the GUI with its name option off:
        /// only a name already in hand.
        Known,
        /// `info`, `capture`, `read --format replay`, the GUI with its name
        /// option on — asked twice, to show the second costs nothing.
        Asked,
    }

    /// Open `model` on `link` the way the binaries do, `auto` through
    /// detection, and use the name as `then` says. Returns the Get Name
    /// writes, every write, and the name the caller ends up with.
    fn name_asks(
        model: &str,
        name: &str,
        link: &'static str,
        auto: bool,
        then: NameUse,
    ) -> (usize, Vec<Vec<u8>>, Option<String>) {
        use crate::protocol::test_support::UT61_ACK as ACK;
        let transport = Link {
            mock: MockTransport::new(vec![
                ACK.to_vec(),
                crate::protocol::framing::test_frame_be16(name.as_bytes()),
            ]),
            name: link,
        };
        let mut dmm = if auto {
            let detected = detect::detect_device(&transport).unwrap();
            assert_eq!(detected.device.id, model);
            Dmm::from_detected(transport, &detected).unwrap()
        } else {
            let entry = registry::find_device(model).expect("registry entry");
            Dmm::new(transport, (entry.new_protocol)()).unwrap()
        };
        let shown = match then {
            NameUse::Known => dmm.known_name().map(str::to_owned),
            NameUse::Asked => {
                let first = dmm.get_name().unwrap();
                assert_eq!(dmm.get_name().unwrap(), first);
                first
            }
        };
        let written = dmm.transport().mock.written.borrow().clone();
        let get_name = crate::protocol::ut61eplus::command::Command::GetName.encode();
        let asks = written.iter().filter(|w| **w == get_name).count();
        (asks, written, shown)
    }

    /// The meter is asked its name at most once a session, whoever wants it:
    /// detection's answer, or the ask ahead of `init`, is the one every later
    /// caller gets. A meter nothing asked stays unasked.
    #[test]
    fn a_session_asks_the_meter_its_name_at_most_once() {
        use NameUse::{Asked, Known};
        let ut61e = |link, auto, then| name_asks("ut61eplus", "UT61E+", link, auto, then);
        let ut60bt = |auto, then| name_asks("ut60bt", "UT60BT", BLUETOOTH, auto, then);
        let named = |name: &str| Some(name.to_string());
        for link in ["CP2110", BLUETOOTH] {
            // Detection asks; nothing after it does.
            assert_eq!(ut61e(link, true, Known).0, 1, "{link}");
            assert_eq!(ut61e(link, true, Known).2, named("UT61E+"), "{link}");
            assert_eq!(ut61e(link, true, Asked).0, 1, "{link}");
            assert_eq!(ut61e(link, true, Asked).2, named("UT61E+"), "{link}");
            // Named: only a caller that wants the name asks for it.
            assert_eq!(ut61e(link, false, Known), (0, ut61e_init(link), None));
            assert_eq!(ut61e(link, false, Asked).0, 1, "{link}");
            assert_eq!(ut61e(link, false, Asked).2, named("UT61E+"), "{link}");
        }
        // Asked before the stream, by detection or by the session, and never
        // again.
        let name_then_start = vec![
            crate::protocol::ut61eplus::command::Command::GetName
                .encode()
                .to_vec(),
            crate::protocol::ut61eplus::command::Command::StartStream
                .encode()
                .to_vec(),
        ];
        for auto in [true, false] {
            for then in [Known, Asked] {
                assert_eq!(
                    ut60bt(auto, then),
                    (1, name_then_start.clone(), named("UT60BT")),
                    "auto {auto}, {then:?}"
                );
            }
        }
    }

    /// A name that names another entry than the one opened is told apart
    /// once the meter has given it; its own name, or one no entry claims, is
    /// not.
    #[test]
    fn a_name_naming_another_model_is_flagged() {
        use crate::protocol::test_support::UT61_ACK as ACK;
        let other = |model: &str, name: &str| {
            let transport = MockTransport::new(vec![
                ACK.to_vec(),
                crate::protocol::framing::test_frame_be16(name.as_bytes()),
            ]);
            let entry = registry::find_device(model).expect("registry entry");
            let mut dmm = Dmm::new(transport, (entry.new_protocol)()).unwrap();
            assert_eq!(dmm.named_other_model().map(|d| d.id), None, "unasked");
            dmm.get_name().unwrap();
            dmm.named_other_model().map(|d| d.id)
        };
        assert_eq!(other("ut61eplus", "UT161E"), Some("ut161e"));
        assert_eq!(other("ut61b+", "UT61E+"), Some("ut61eplus"));
        assert_eq!(other("ut161e", "UT161E"), None);
        assert_eq!(other("ut61eplus", "UT61E+"), None);
        assert_eq!(other("ut61eplus", "UT99X"), None);
    }

    /// What a UT61E+ session's `init` writes on `link`: nothing on a cable,
    /// the stream start over Bluetooth.
    fn ut61e_init(link: &str) -> Vec<Vec<u8>> {
        if link == BLUETOOTH {
            vec![
                crate::protocol::ut61eplus::command::Command::StartStream
                    .encode()
                    .to_vec(),
            ]
        } else {
            Vec::new()
        }
    }

    #[test]
    fn device_info_display() {
        let info = DeviceInfo {
            path: "/dev/hidraw0".to_string(),
            product: Some("UT61E+".to_string()),
            serial: Some("12345".to_string()),
            transport: "CP2110",
            not_heard: false,
        };
        let s = info.to_string();
        assert!(s.contains("/dev/hidraw0"));
        assert!(s.contains("CP2110"));
        assert!(s.contains("UT61E+"));
        assert!(s.contains("12345"));
    }

    #[test]
    fn device_info_display_no_optional_fields() {
        let info = DeviceInfo {
            path: "/dev/hidraw0".to_string(),
            product: None,
            serial: None,
            transport: "CH9329",
            not_heard: false,
        };
        assert_eq!(info.to_string(), "/dev/hidraw0 [CH9329]");
    }

    #[test]
    fn dmm_capacitance_mode() {
        let response =
            make_measurement_response(0x09, 0x03, b"  4.567", (0x00, 0x00), (0x00, 0x00, 0x00));
        let mock = MockTransport::new(vec![response]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "Capacitance");
        assert_eq!(m.unit, "µF");
        assert_eq!(m.range_label, "22µF");
    }

    #[test]
    fn dmm_hz_mode() {
        let response =
            make_measurement_response(0x04, 0x02, b" 1.2345", (0x00, 0x00), (0x00, 0x00, 0x00));
        let mock = MockTransport::new(vec![response]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "Hz");
        assert_eq!(m.unit, "kHz");
        assert_eq!(m.range_label, "2.2kHz");
    }

    #[test]
    fn dmm_negative_value() {
        let response =
            make_measurement_response(0x02, 0x01, b"-12.345", (0x00, 0x00), (0x00, 0x00, 0x00));
        let mock = MockTransport::new(vec![response]);
        let protocol = Box::new(Ut61PlusProtocol::new());
        let mut dmm = Dmm::new(mock, protocol).unwrap();

        let m = dmm.request_measurement().unwrap();
        assert!(
            matches!(m.value, measurement::MeasuredValue::Normal(v) if (v - (-12.345)).abs() < 1e-6)
        );
    }

    /// Every hardware device must name the cable it ships with, otherwise it
    /// falls back to opening whichever adapter happens to be first on the bus.
    #[test]
    fn every_hardware_family_names_its_cable() {
        for device in protocol::registry::DEVICES {
            if !device.requires_hardware {
                continue;
            }
            assert!(
                !device.links.is_empty(),
                "device {} has no preferred transport",
                device.id,
            );
        }
    }

    /// Every bridge carries meters, so the "no meter answered" help always has
    /// something to list — an empty list would print a bare failure.
    #[test]
    fn every_bridge_carries_meters() {
        for kt in KNOWN_TRANSPORTS {
            assert!(
                !devices_on_bridge(kt.name).is_empty(),
                "no device lists {} as its cable",
                kt.name
            );
        }
        // The families UNI-T's accessory page names for the UT-D07B, and the
        // meters with the radio built in (ZOTEK's, the 121GW, the BM78xBT,
        // OWON's): that is what
        // detection probes for over it and what the help it prints offers.
        // The UT80x is not among them — the UT71 is listed for the UT-D07A,
        // a different adapter.
        use protocol::DeviceFamily as F;
        let on_bluetooth: Vec<&str> = devices_on_bridge(BLUETOOTH).iter().map(|d| d.id).collect();
        let listed: Vec<&str> = registry::DEVICES
            .iter()
            .filter(|d| d.requires_hardware)
            .filter(|d| {
                matches!(
                    d.family,
                    F::Ut61EPlus
                        | F::Ut171
                        | F::Ut181a
                        | F::Zotek
                        | F::Eevblog121gw
                        | F::Bm78xbt
                        | F::Owon
                )
            })
            .map(|d| d.id)
            .collect();
        assert_eq!(on_bluetooth, listed);
        assert!(!on_bluetooth.is_empty());
        assert!(
            !devices_on_bridge(BLUETOOTH)
                .iter()
                .any(|d| d.family == F::Ut80x)
        );
        assert!(devices_on_bridge("no such bridge").is_empty());
    }

    /// A meter with Bluetooth built in has no cable, so no cable's "no meter
    /// answered" help offers its Bluetooth steps.
    #[test]
    fn bluetooth_only_meters_are_on_no_cable() {
        let bluetooth_only: Vec<&SelectableDevice> = registry::DEVICES
            .iter()
            .copied()
            .filter(|d| d.bluetooth_only())
            .collect();
        assert!(!bluetooth_only.is_empty());
        let on_bluetooth = devices_on_bridge(BLUETOOTH);
        for device in &bluetooth_only {
            assert!(on_bluetooth.contains(device), "{}", device.id);
        }
        for kt in KNOWN_TRANSPORTS {
            for device in devices_on_bridge(kt.name) {
                assert!(!device.bluetooth_only(), "{} on {}", device.id, kt.name);
            }
        }
    }

    /// The CH9325 carries the UT80x family (UT803/UT804, UT71, VC9x0) and
    /// nothing else; the help it prints must not offer a UT61+ setup to a
    /// UT803 owner.
    #[test]
    fn ch9325_carries_exactly_the_ut80x_family() {
        let on_bridge: Vec<&str> = devices_on_bridge("CH9325").iter().map(|d| d.id).collect();
        let ut80x_family: Vec<&str> = registry::DEVICES
            .iter()
            .filter(|d| d.family == protocol::DeviceFamily::Ut80x)
            .map(|d| d.id)
            .collect();
        assert_eq!(on_bridge, ut80x_family);
    }

    /// The BU-86X carries Brymen's meters that speak its protocol and
    /// nothing else, and none of them is on another cable: the help it
    /// prints must not offer a UT61+ setup to a Brymen owner.
    #[test]
    fn bu86x_carries_exactly_the_brymen_families() {
        use protocol::DeviceFamily as F;
        let on_bridge: Vec<&str> = devices_on_bridge("BU-86X").iter().map(|d| d.id).collect();
        let brymen: Vec<&str> = registry::DEVICES
            .iter()
            .filter(|d| matches!(d.family, F::Bm86x | F::Bm82x | F::Bm52x))
            .map(|d| d.id)
            .collect();
        assert_eq!(on_bridge, brymen);
        assert_eq!(on_bridge, ["bm86x", "bm82x", "bm52x"]);
        for id in on_bridge {
            assert_eq!(registry::find_device(id).unwrap().links, ["BU-86X"], "{id}");
        }
        let kt = KNOWN_TRANSPORTS
            .iter()
            .find(|kt| kt.name == "BU-86X")
            .unwrap();
        assert!(!kt.relays_uart);
        assert!(
            KNOWN_TRANSPORTS
                .iter()
                .filter(|kt| kt.name != "BU-86X")
                .all(|kt| kt.relays_uart)
        );
    }

    /// A UT61B+ is verified over the CH9329 (issue #19), so the help for a
    /// silent CH9329 must offer the UT61+ setup — and detection must send
    /// Get Name there.
    #[test]
    fn ch9329_carries_the_ut61plus_family() {
        assert!(
            devices_on_bridge("CH9329")
                .iter()
                .any(|d| d.family == protocol::DeviceFamily::Ut61EPlus)
        );
    }

    /// The mocks need no cable or radio, and offering one as a candidate on
    /// a link that answered nothing would send the user looking for a meter
    /// that does not exist.
    #[test]
    fn no_link_lists_a_mock() {
        let links = KNOWN_TRANSPORTS
            .iter()
            .map(|kt| kt.name)
            .chain([BLUETOOTH, BLUETOOTH_SPP]);
        for link in links {
            assert!(
                devices_on_bridge(link).iter().all(|d| d.requires_hardware),
                "{link}"
            );
        }
    }
}
