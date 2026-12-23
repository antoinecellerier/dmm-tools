//! Picking the link an open goes through: the USB-HID bridges in
//! [`KNOWN_TRANSPORTS`], tried in the order a meter's links ask for, and the
//! Bluetooth fallback when none answers. The public entry points in `lib.rs`
//! (`open_transport`, `open_device_transport`, `list_devices`, ...) call in
//! here.

use crate::error::{BluetoothIssue, BluetoothOnlyMiss, Error, Result};
use crate::protocol::registry::{self, SelectableDevice};
use crate::transport::{
    BluetoothPeers, Transport, ble, bu86x, ch9325, ch9329, cp2110, hid, is_bd_addr,
    is_bluetooth_link, spp, usbtmc,
};
use crate::{BLUETOOTH, BLUETOOTH_SUPPORTED, DeviceInfo, OpenOptions};
use log::{debug, info, warn};
use std::ffi::CString;
#[cfg(not(target_os = "android"))]
use std::sync::OnceLock;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Descriptor for a known USB-HID transport bridge.
pub(crate) struct KnownTransport {
    pub(crate) vid: u16,
    pub(crate) pid: u16,
    /// Also what the opened transport's `transport_name()` returns, which is
    /// where detection and capture read the bridge from.
    pub(crate) name: &'static str,
    /// The cable passes the meter's UART bytes through, so any UART meter
    /// can be tried on it. A cable that speaks a meter's protocol itself does
    /// not, and is opened only for a meter that lists it or for `auto`.
    pub(crate) relays_uart: bool,
    /// Open the HID device, initialise the bridge, return a boxed Transport.
    init: fn(hid::HidDevice) -> Result<Box<dyn Transport>>,
}

impl KnownTransport {
    /// Whether the HID device `dev` is this bridge, by VID and PID.
    fn matches(&self, dev: &hid::DeviceInfo) -> bool {
        dev.vendor_id() == self.vid && dev.product_id() == self.pid
    }
}

/// The cables of `table` an open tries, in order, for a meter whose links
/// are `preferred` (empty when the meter is not named yet).
///
/// The meter's own cables come first, in its link order. A meter on a
/// relaying cable falls back to the other relaying ones, so an unusual
/// pairing still connects; it never falls back to a cable that does not
/// relay, which could not carry it and would stand in the way of its
/// Bluetooth fallback. A meter listing only non-relaying cables gets exactly
/// those. With nothing named, every cable is tried, the relaying ones first.
fn usb_candidates<'a>(table: &'a [KnownTransport], preferred: &[&str]) -> Vec<&'a KnownTransport> {
    let mut ordered: Vec<&KnownTransport> = preferred
        .iter()
        .filter_map(|name| table.iter().find(|kt| kt.name == *name))
        .collect();
    let others = |relays: bool| {
        table
            .iter()
            .filter(move |kt| kt.relays_uart == relays && !preferred.contains(&kt.name))
    };
    if preferred.is_empty() || ordered.iter().any(|kt| kt.relays_uart) {
        ordered.extend(others(true));
    }
    if preferred.is_empty() {
        ordered.extend(others(false));
    }
    ordered
}

/// The names of the USB links an open tries for `links`: the HID cables
/// [`usb_candidates`] gives, then the USBTMC link when the meter lists it
/// (or when nothing is named).
pub(crate) fn cable_kinds(links: &[&str]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = usb_candidates(KNOWN_TRANSPORTS, links)
        .iter()
        .map(|kt| kt.name)
        .collect();
    if links.is_empty() || links.contains(&usbtmc::NAME) {
        out.push(usbtmc::NAME);
    }
    out
}

/// The Bluetooth peers an open for `device` takes, by name: UNI-T's adapters
/// for a meter behind one, a meter with the radio built in by its own names,
/// and every one of both for a meter not named yet (`auto`, `dmm-cli list`).
///
/// A meter is never taken for another: a UT60BT answering an open for a
/// UT61E+ would be decoded with the UT61E+'s range tables. An address on
/// `--adapter` bypasses this: it opens whatever answers there.
pub(crate) fn bluetooth_peers(device: Option<&SelectableDevice>) -> BluetoothPeers {
    match device {
        Some(device) if device.links.contains(&BLUETOOTH) && !device.bluetooth_names.is_empty() => {
            BluetoothPeers {
                adapters: false,
                meters: device.bluetooth_names.to_vec(),
            }
        }
        Some(_) => BluetoothPeers {
            adapters: true,
            meters: Vec::new(),
        },
        None => {
            // Several meters may advertise one name; the search needs it once.
            let mut meters: Vec<&'static str> = Vec::new();
            for name in registry::DEVICES
                .iter()
                .filter(|d| d.links.contains(&BLUETOOTH))
                .flat_map(|d| d.bluetooth_names)
            {
                if !meters.contains(name) {
                    meters.push(name);
                }
            }
            BluetoothPeers {
                adapters: true,
                meters,
            }
        }
    }
}

/// The names of the classic Bluetooth SPP peers an open or a listing takes:
/// the meters that list the SPP link and advertise names of their own.
pub(crate) fn spp_peers(device: Option<&SelectableDevice>) -> Vec<&'static str> {
    match device {
        Some(device) if device.links.contains(&spp::NAME) => device.bluetooth_names.to_vec(),
        Some(_) => Vec::new(),
        None => {
            let mut names: Vec<&'static str> = Vec::new();
            for name in registry::DEVICES
                .iter()
                .filter(|d| d.links.contains(&spp::NAME))
                .flat_map(|d| d.bluetooth_names)
            {
                if !names.contains(name) {
                    names.push(name);
                }
            }
            names
        }
    }
}

/// Transports are tried in order — most common first.
pub(crate) const KNOWN_TRANSPORTS: &[KnownTransport] = &[
    KnownTransport {
        vid: cp2110::VID,
        pid: cp2110::PID,
        name: cp2110::NAME,
        relays_uart: true,
        init: |dev| Ok(Box::new(cp2110::Cp2110::open(dev)?)),
    },
    KnownTransport {
        vid: ch9329::VID,
        pid: ch9329::PID,
        name: ch9329::NAME,
        relays_uart: true,
        init: |dev| Ok(Box::new(ch9329::Ch9329::open(dev)?)),
    },
    KnownTransport {
        vid: ch9325::VID,
        pid: ch9325::PID,
        name: ch9325::NAME,
        relays_uart: true,
        init: |dev| Ok(Box::new(ch9325::Ch9325::open(dev)?)),
    },
    // Speaks Brymen's protocol itself, so only the meters that list it, or
    // `auto`, open it.
    KnownTransport {
        vid: bu86x::VID,
        pid: bu86x::PID,
        name: bu86x::NAME,
        relays_uart: false,
        init: |dev| Ok(Box::new(bu86x::Bu86x::open(dev)?)),
    },
];

/// Refuse a link `device` cannot be reached through, before anything is
/// sent on it: what `--adapter` opens is not checked against the meter's
/// links, and a cable that speaks its own meters' protocol carries no other
/// meter, nor such a meter another cable. The same rule as
/// [`usb_candidates`]. The radio carries a meter that lists it, or one on a
/// relaying cable through a UART relay such as the UT-D07B.
fn check_cable(device: &SelectableDevice, bridge: &'static str) -> Result<()> {
    let candidates = usb_candidates(KNOWN_TRANSPORTS, device.links);
    let usable = if bridge == BLUETOOTH {
        device.links.contains(&BLUETOOTH) || candidates.iter().any(|kt| kt.relays_uart)
    } else if bridge == spp::NAME {
        device.links.contains(&spp::NAME)
    } else if bridge == usbtmc::NAME {
        device.links.contains(&usbtmc::NAME)
    } else {
        candidates.iter().any(|kt| kt.name == bridge)
    };
    if usable {
        return Ok(());
    }
    Err(Error::WrongCable {
        cable: bridge,
        model: device.display_name(),
    })
}

/// Open a meter with the radio built in, over Bluetooth alone.
///
/// It is on no cable, so whatever the bus holds is another meter and the bus
/// is not opened. Every way this fails is the meter's own: a stack fault
/// ([`Error::Bluetooth`]) is passed on, and the rest name what kept the radio
/// from being searched, or that nothing in range carried the meter's name.
pub(crate) fn open_bluetooth_only(
    entry: &SelectableDevice,
    opts: OpenOptions<'_>,
) -> Result<Box<dyn Transport>> {
    if entry.links.contains(&spp::NAME) && !entry.links.contains(&BLUETOOTH) {
        let miss = if !spp::SUPPORTED {
            BluetoothOnlyMiss::NotBuilt
        } else if let Some(selector) = opts.adapter {
            if !ble::is_bluetooth_selector(selector) {
                BluetoothOnlyMiss::UsbAdapter
            } else {
                return spp::open_selected(selector, opts.stop);
            }
        } else if !opts.bluetooth {
            BluetoothOnlyMiss::SwitchedOff
        } else if let Some(peer) = opts.bluetooth_peer {
            return spp::open_selected(peer, opts.stop);
        } else {
            match spp::open_first(&spp_peers(Some(entry)), opts.stop) {
                Err(Error::NoTransportFound { .. }) => BluetoothOnlyMiss::NotInRange,
                opened => return opened,
            }
        };
        return Err(Error::BluetoothOnly {
            model: entry.display_name(),
            activation: entry.activation_instructions,
            miss,
        });
    }
    let miss = if !BLUETOOTH_SUPPORTED {
        BluetoothOnlyMiss::NotBuilt
    } else if let Some(selector) = opts.adapter {
        if !ble::is_bluetooth_selector(selector) {
            BluetoothOnlyMiss::UsbAdapter
        } else {
            return ble::open_selected(selector, opts.stop);
        }
    } else if !opts.bluetooth {
        BluetoothOnlyMiss::SwitchedOff
    } else if let Some(peer) = opts.bluetooth_peer {
        return ble::open_selected(peer, opts.stop);
    } else {
        match ble::open_first(&bluetooth_peers(Some(entry)), opts.stop, opts.heard) {
            Err(Error::NoTransportFound { .. }) => BluetoothOnlyMiss::NotInRange,
            opened => return opened,
        }
    };
    Err(Error::BluetoothOnly {
        model: entry.display_name(),
        activation: entry.activation_instructions,
        miss,
    })
}

/// [`crate::open_transport`], taking only `peers` on the radio, and refusing
/// a link `meter` cannot be reached through ([`check_cable`]).
pub(crate) fn open_links(
    preferred: &[&'static str],
    peers: &BluetoothPeers,
    meter: Option<&SelectableDevice>,
    opts: OpenOptions<'_>,
) -> Result<Box<dyn Transport>> {
    // An address or a peripheral UUID can only be a Bluetooth adapter, so the
    // selector alone says which opener the user meant — and asking for one by
    // name is asking for the radio, whatever the probing setting says.
    if let Some(selector) = opts.adapter.filter(|s| ble::is_bluetooth_selector(s)) {
        return open_bluetooth_selector(selector, preferred, meter, opts.stop);
    }

    let radio_gets_a_turn = bluetooth_is_next(preferred, opts);
    let usbtmc_gets_a_turn = preferred.is_empty() || preferred.contains(&usbtmc::NAME);
    let hid = open_hid_transport(preferred, meter, opts.adapter);
    let err = match hid {
        Ok(transport) => return Ok(transport),
        Err(hid_err) if usbtmc_gets_a_turn => match open_usbtmc_transport(meter, opts.adapter) {
            Ok(transport) => return Ok(transport),
            Err(usb_err) => combine_usb_errors(hid_err, usb_err),
        },
        Err(err) => err,
    };
    if radio_gets_a_turn && usb_failure_falls_through(&err) {
        let android = cfg!(target_os = "android");
        let radio = open_radio(preferred, peers, meter, opts);
        radio.map_err(|radio| {
            if opts.bluetooth_peer.is_some() {
                no_cable_nor_peer(err, radio, android)
            } else {
                neither_link(err, radio, android)
            }
        })
    } else {
        Err(err)
    }
}

/// The Bluetooth links an open for `preferred` may try: BLE and/or classic
/// SPP, each only when this build supports it and the meter lists it (or
/// nothing is named).
fn radio_kinds(preferred: &[&'static str]) -> (bool, bool) {
    let unnamed = preferred.is_empty();
    let ble = crate::BLUETOOTH_SUPPORTED && (unnamed || preferred.contains(&BLUETOOTH));
    let spp = crate::BLUETOOTH_SPP_SUPPORTED && (unnamed || preferred.contains(&spp::NAME));
    (ble, spp)
}

/// Open the Bluetooth selector `selector` on the right radio link for
/// `preferred` and `meter`, refusing a meter that cannot be reached over it.
fn open_bluetooth_selector(
    selector: &str,
    preferred: &[&'static str],
    meter: Option<&SelectableDevice>,
    stop: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Box<dyn Transport>> {
    if let Some(meter) = meter {
        if preferred.iter().any(|link| is_bluetooth_link(link)) {
            if preferred.contains(&spp::NAME) && !preferred.contains(&BLUETOOTH) {
                check_cable(meter, spp::NAME)?;
                return spp::open_selected(selector, stop);
            }
            if preferred.contains(&BLUETOOTH) && !preferred.contains(&spp::NAME) {
                check_cable(meter, BLUETOOTH)?;
                return ble::open_selected(selector, stop);
            }
        } else {
            check_cable(meter, BLUETOOTH)?;
        }
    }
    let (try_ble, try_spp) = radio_kinds(preferred);
    // A dual-mode module's classic address advertises Serial Port; take its
    // SPP link directly rather than spending a BLE connect on it first.
    if try_spp && is_bd_addr(selector) && (!try_ble || spp::advertises_spp(selector)) {
        return spp::open_selected(selector, stop);
    }
    if try_ble {
        match ble::open_selected(selector, stop) {
            Ok(transport) => return Ok(transport),
            Err(err) if try_spp && is_bd_addr(selector) && ble_falls_through_to_spp(&err) => {
                debug!("Bluetooth: no BLE answer at {selector}, trying classic SPP: {err}");
                match spp::open_selected(selector, stop) {
                    Ok(transport) => return Ok(transport),
                    Err(spp_err) => {
                        debug!("Bluetooth: classic SPP at {selector} failed too: {spp_err}");
                        // A device that answered BLE but carries no profile we
                        // know is better explained by that than by a failed
                        // classic connect on the same address.
                        return Err(
                            if matches!(
                                err,
                                Error::Bluetooth(BluetoothIssue::NoCharacteristic { .. })
                            ) {
                                err
                            } else {
                                spp_err
                            },
                        );
                    }
                }
            }
            Err(err) => return Err(err),
        }
    }
    if try_spp {
        return spp::open_selected(selector, stop);
    }
    ble::open_selected(selector, stop)
}

/// Whether a BLE failure on a Bluetooth address may be answered by the same
/// address's classic SPP link: nothing on BLE, or a BLE object with no GATT
/// profile we know (the classic side of a dual-mode meter).
fn ble_falls_through_to_spp(err: &Error) -> bool {
    matches!(
        err,
        Error::NoTransportFound { .. }
            | Error::AdapterNotFound(_)
            | Error::Bluetooth(BluetoothIssue::NoCharacteristic { .. })
    )
}

/// The radio's turn after no USB link answered: the chosen peer, or the first
/// peer in range the meter's entry takes, over BLE and/or classic SPP.
fn open_radio(
    preferred: &[&'static str],
    peers: &BluetoothPeers,
    meter: Option<&SelectableDevice>,
    opts: OpenOptions<'_>,
) -> Result<Box<dyn Transport>> {
    if let Some(peer) = opts.bluetooth_peer {
        return open_bluetooth_selector(peer, preferred, meter, opts.stop);
    }
    let (try_ble, try_spp) = radio_kinds(preferred);
    if try_ble {
        match ble::open_first(peers, opts.stop, opts.heard) {
            Ok(transport) => return Ok(transport),
            Err(err @ (Error::NoTransportFound { .. } | Error::AdapterNotFound(_)))
                if try_spp && meter.is_none_or(|m| m.links.contains(&spp::NAME)) =>
            {
                debug!("Bluetooth: no BLE meter answered, trying classic SPP: {err}");
            }
            Err(err) => return Err(err),
        }
    }
    if try_spp {
        let names = spp_peers(meter);
        return spp::open_first(&names, opts.stop);
    }
    Err(Error::NoTransportFound {
        cables: Vec::new(),
        bluetooth_searched: false,
    })
}

/// Open the USBTMC link when it is one the meter lists (or nothing is named),
/// refusing a meter that cannot be reached over it. `adapter` is the USB
/// serial or listing path, matched by [`usbtmc::open`].
fn open_usbtmc_transport(
    meter: Option<&SelectableDevice>,
    adapter: Option<&str>,
) -> Result<Box<dyn Transport>> {
    if let Some(meter) = meter {
        check_cable(meter, usbtmc::NAME)?;
    }
    usbtmc::open(adapter, meter.map_or(&[], registry::usbtmc_ids))
}

/// The error after both USB links were tried: the HID cables (`hid`) and the
/// USBTMC link (`usb`). No device found on either lists every link looked
/// for; a real USB failure on the meter's own link is what the user acts on.
fn combine_usb_errors(hid: Error, usb: Error) -> Error {
    match (&hid, &usb) {
        (
            Error::NoTransportFound {
                cables: hid_cables, ..
            },
            Error::NoTransportFound {
                cables: usb_cables,
                bluetooth_searched,
            },
        ) => {
            let mut cables = hid_cables.clone();
            for cable in usb_cables {
                if !cables.contains(cable) {
                    cables.push(*cable);
                }
            }
            Error::NoTransportFound {
                cables,
                bluetooth_searched: *bluetooth_searched,
            }
        }
        (_, Error::Usb(_)) | (Error::NoTransportFound { .. }, Error::AdapterNotFound(_)) => usb,
        (_, Error::NoTransportFound { .. }) => hid,
        (Error::AdapterNotFound(_) | Error::NotAnAdapter(_), Error::AdapterNotFound(_)) => usb,
        _ => hid,
    }
}

/// What an open reports when no cable opened (`usb`) and the radio, tried
/// next, opened nothing either (`radio`). `android` for the platform, where
/// the radio is the link most meters are on and a cable is one the user has
/// to allow.
fn neither_link(usb: Error, radio: Error, android: bool) -> Error {
    match radio {
        // Called off, nothing was found or missed: the caller asked.
        Error::Cancelled => Error::Cancelled,
        // A cable that only waits to be allowed is what the user acts on,
        // whatever the radio found; so is, on Android, one that is plugged
        // in and would not open.
        radio
            if matches!(usb, Error::CableNotAllowed)
                || (android && matches!(usb, Error::Hid(_))) =>
        {
            info!("no meter over Bluetooth either: {radio}");
            usb
        }
        // On Android what kept the radio from being searched is what the
        // user acts on: with no cable in, that and the cable.
        Error::Bluetooth(BluetoothIssue::PoweredOff)
            if android && matches!(usb, Error::NoTransportFound { .. }) =>
        {
            Error::NoCableBluetoothOff
        }
        stack @ Error::Bluetooth(_) if android => stack,
        radio => {
            // The USB error is what the user acts on: it lists the cables
            // that were looked for. Why Bluetooth found nothing — stack
            // off, nothing in range — stays in the log. The error says the
            // radio was searched, so the help titles itself on both links
            // rather than on the cable.
            info!("no meter over Bluetooth either: {radio}");
            searched_bluetooth(usb)
        }
    }
}

/// [`neither_link`] when the radio was asked for one device
/// ([`OpenOptions::bluetooth_peer`]): with no cable in, why that device did
/// not open is what the user acts on, having chosen it. A radio that is
/// off or missing says nothing about the device, and is reported as for any
/// open.
fn no_cable_nor_peer(usb: Error, radio: Error, android: bool) -> Error {
    let about_the_device = match &radio {
        Error::Cancelled => false,
        Error::Bluetooth(issue) => !issue.is_about_the_radio(),
        _ => true,
    };
    if about_the_device && matches!(usb, Error::NoTransportFound { .. }) {
        radio
    } else {
        neither_link(usb, radio, android)
    }
}

/// Whether the radio gets a turn when no cable answers.
///
/// Only on the auto path: a user who named a USB adapter asked for that one,
/// and a meter answering on a radio instead is not what they meant. A build
/// without the feature has no radio to search, and neither has a caller that
/// switched probing off.
pub(crate) fn bluetooth_is_next(preferred: &[&'static str], opts: OpenOptions<'_>) -> bool {
    let (ble, spp) = radio_kinds(preferred);
    opts.bluetooth && opts.adapter.is_none() && (ble || spp)
}

/// Whether this USB failure is one the radio may answer instead. `Hid` is in
/// the list because it is what a missing or broken HID API returns, which on
/// a machine with no USB support at all must not stop Bluetooth working.
fn usb_failure_falls_through(err: &Error) -> bool {
    matches!(
        err,
        Error::NoTransportFound { .. } | Error::CableNotAllowed | Error::Hid(_) | Error::Usb(_)
    )
}

/// Whether an open failed because the user has not allowed the cable, which
/// only Android asks them.
#[cfg(target_os = "android")]
fn not_allowed(err: &hid::HidError) -> bool {
    matches!(err, hid::HidError::NotAllowed)
}
#[cfg(not(target_os = "android"))]
fn not_allowed(_err: &hid::HidError) -> bool {
    false
}

/// A failed open of a cable the user named, as this crate's error.
fn open_failure(err: hid::HidError) -> Error {
    if not_allowed(&err) {
        Error::CableNotAllowed
    } else {
        Error::Hid(err)
    }
}

/// Mark a "nothing found" error as having looked at the radio as well.
fn searched_bluetooth(err: Error) -> Error {
    match err {
        Error::NoTransportFound { cables, .. } => Error::NoTransportFound {
            cables,
            bluetooth_searched: true,
        },
        other => other,
    }
}

/// Open one of the USB-HID bridges, the path every meter but a Bluetooth one
/// takes. A cable `meter` cannot be reached through is refused before its
/// bridge is initialised.
fn open_hid_transport(
    preferred: &[&'static str],
    meter: Option<&SelectableDevice>,
    adapter: Option<&str>,
) -> Result<Box<dyn Transport>> {
    let (device, kt) = {
        let _bus = hid_bus();
        let api = hid::HidApi::new().map_err(Error::Hid)?;
        match adapter {
            Some(adapter) => open_with_adapter(&api, adapter),
            None => open_first_match(&api, preferred),
        }?
    };
    if let Some(meter) = meter {
        check_cable(meter, kt.name)?;
    }
    info!(
        "found {} adapter (VID={:#06x} PID={:#06x})",
        kt.name, kt.vid, kt.pid
    );
    (kt.init)(device)
}

/// One call into hidapi's process-wide state at a time: listing the bus and
/// opening a device by serial, ids or path. The C library is not thread-safe
/// there — on macOS every listing re-targets one shared `IOHIDManager`, and
/// the last error is a global string each call frees and replaces — while
/// hidapi-rs locks only its own `hid_init`. Two threads listing at once (the
/// GUI asking what is plugged in while a session reopens) can crash the
/// process. Reads and writes on an open device keep to that device and need
/// no lock.
static HID_BUS: Mutex<()> = Mutex::new(());

/// Set once hidapi has been initialised on [`start_hid_home`]'s thread.
#[cfg(not(target_os = "android"))]
static HID_HOME: OnceLock<()> = OnceLock::new();

/// Take the bus, initialising hidapi first if this is the first call.
fn hid_bus() -> MutexGuard<'static, ()> {
    let bus = HID_BUS.lock().unwrap_or_else(PoisonError::into_inner);
    // Android has no hidapi to initialise.
    #[cfg(not(target_os = "android"))]
    HID_HOME.get_or_init(start_hid_home);
    bus
}

/// Initialise hidapi on a thread that lives as long as the process. On macOS
/// `hid_init` ties the shared `IOHIDManager` to the run loop of the thread
/// that calls it, and once that thread has ended, the next listing from any
/// thread dies in Core Foundation (SIGTRAP on Apple silicon, SIGILL on
/// Intel; hidapi-rs issue #127). Each session runs on a thread of its own, so
/// a second connect would otherwise list on a dead first session's run loop.
/// Should the thread or the init fail, the first listing initialises hidapi
/// where it runs, as before.
#[cfg(not(target_os = "android"))]
fn start_hid_home() {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("hidapi".to_string())
        .spawn(move || {
            let _ = ready_tx.send(hid::HidApi::new().is_ok());
            loop {
                std::thread::park();
            }
        });
    if spawned.is_ok() {
        let _ = ready_rx.recv();
    }
}

/// The serial number of a cable just opened, for
/// [`Transport::cable_serial`].
pub(crate) fn cable_serial(device: &hid::HidDevice) -> Option<String> {
    device
        .get_serial_number_string()
        .ok()
        .flatten()
        .filter(|serial| can_pin(serial))
}

/// Whether `serial` can name its cable on [`crate::OpenOptions::adapter`]:
/// [`open_links`] takes one shaped like a Bluetooth address for the radio.
fn can_pin(serial: &str) -> bool {
    !serial.is_empty() && !ble::is_bluetooth_selector(serial)
}

/// Open a specific adapter identified by serial number or HID path.
///
/// Tries serial number matching first (most common), then falls back to
/// HID path matching. This avoids needing to guess the format — path
/// formats vary across platforms (Linux `/dev/hidrawN`, Windows `\\?\HID#...`,
/// macOS `IOService:...`).
fn open_with_adapter(
    api: &hid::HidApi,
    adapter: &str,
) -> Result<(hid::HidDevice, &'static KnownTransport)> {
    // Try serial number first — fast, no enumeration needed.
    for kt in KNOWN_TRANSPORTS {
        match api.open_serial(kt.vid, kt.pid, adapter) {
            Ok(device) => return Ok((device, kt)),
            // Plugged in and would not open: the reason, not "not found".
            Err(e)
                if api
                    .device_list()
                    .any(|dev| kt.matches(dev) && dev.serial_number() == Some(adapter)) =>
            {
                return Err(open_failure(e));
            }
            Err(_) => {}
        }
    }

    // Fall back to HID path — enumerate to determine which transport.
    let dev_info = api
        .device_list()
        .find(|dev| dev.path().to_string_lossy() == adapter);

    if let Some(dev_info) = dev_info {
        let kt = KNOWN_TRANSPORTS
            .iter()
            .find(|kt| kt.matches(dev_info))
            .ok_or_else(|| Error::NotAnAdapter(adapter.to_string()))?;

        let path =
            CString::new(adapter).map_err(|_| Error::AdapterNotFound(adapter.to_string()))?;
        let device = api.open_path(&path).map_err(open_failure)?;
        Ok((device, kt))
    } else {
        Err(Error::AdapterNotFound(adapter.to_string()))
    }
}

/// Open the first matching adapter, `preferred` naming the cables to try
/// first — the ones the selected family ships with, or nothing at all when no
/// family has been selected. Warns if multiple adapters are found.
fn open_first_match(
    api: &hid::HidApi,
    preferred: &[&'static str],
) -> Result<(hid::HidDevice, &'static KnownTransport)> {
    let candidates = usb_candidates(KNOWN_TRANSPORTS, preferred);
    // By path: hidapi lists a record per usage pair, so one cable can list
    // several times.
    let cables = api
        .device_list()
        .filter(|dev| candidates.iter().any(|kt| kt.matches(dev)))
        .map(|dev| dev.path())
        .collect::<std::collections::HashSet<_>>()
        .len();

    let mut waiting_to_be_allowed = false;
    let mut would_not_open = None;
    for &kt in &candidates {
        let mut tried = std::collections::HashSet::new();
        for dev in api.device_list().filter(|dev| kt.matches(dev)) {
            if !tried.insert(dev.path()) {
                continue;
            }
            match api.open_path(dev.path()) {
                Ok(device) => {
                    if cables > 1 {
                        // What was found, for the log: both apps say it
                        // themselves, with how to pick another
                        // (`cables-at-open`).
                        info!(
                            "{cables} USB cables this session could open are plugged in; it took the first that opened."
                        );
                    }
                    return Ok((device, kt));
                }
                Err(e) => {
                    waiting_to_be_allowed |= not_allowed(&e);
                    would_not_open = Some((kt.name, e));
                }
            }
        }
    }
    if waiting_to_be_allowed {
        return Err(Error::CableNotAllowed);
    }
    if let Some((name, e)) = would_not_open {
        // On Android alone: there the next thing said would be that no cable
        // is plugged in. Elsewhere the error stays "not found", whose help
        // has the steps that fix most of these, and the log has the reason.
        if cfg!(target_os = "android") {
            return Err(Error::Hid(e));
        }
        warn!("a {name} cable is plugged in but would not open: {e}");
    }

    // The bus alone was looked at here; [`open_links`] marks the error
    // if it goes on to search the radio.
    Err(Error::NoTransportFound {
        cables: candidates.iter().map(|kt| kt.name).collect(),
        bluetooth_searched: false,
    })
}

/// The connected USB adapters, for [`crate::list_devices`].
pub(crate) fn list_usb() -> Result<Vec<DeviceInfo>> {
    let _bus = hid_bus();
    let api = hid::HidApi::new().map_err(Error::Hid)?;
    let mut devices = Vec::new();

    for dev in api.device_list() {
        let transport = KNOWN_TRANSPORTS.iter().find(|kt| kt.matches(dev));
        let Some(kt) = transport else { continue };

        devices.push(DeviceInfo {
            path: dev.path().to_string_lossy().into_owned(),
            product: dev.product_string().map(|s| s.to_string()),
            serial: dev
                .serial_number()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            transport: kt.name,
            not_heard: false,
        });
    }

    // A USBTMC device is listed beside the HID cables; a failure to enumerate
    // it (a machine without USB access, or an unsupported USB stack) leaves
    // the HID listing as it was.
    match usbtmc::list() {
        Ok(found) => devices.extend(found.into_iter().map(|dev| DeviceInfo {
            path: dev.path,
            product: dev.product,
            serial: dev.serial,
            transport: usbtmc::NAME,
            not_heard: false,
        })),
        Err(err) => log::debug!("USBTMC listing failed: {err}"),
    }

    Ok(devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_cable() -> Error {
        Error::NoTransportFound {
            cables: vec!["CP2110"],
            bluetooth_searched: false,
        }
    }

    fn radio_off() -> Error {
        BluetoothIssue::PoweredOff.into()
    }

    fn would_not_open() -> Error {
        Error::Hid(hid::HidError::HidApiError {
            message: "claiming the interface failed".to_string(),
        })
    }

    /// With no link open, a desktop reports the cables it looked for and
    /// that the radio was searched, whatever the radio said.
    #[test]
    fn a_desktop_reports_the_cable_search_when_neither_link_opens() {
        for radio in [radio_off(), Error::LinkLost] {
            assert!(matches!(
                neither_link(no_cable(), radio, false),
                Error::NoTransportFound {
                    bluetooth_searched: true,
                    ..
                }
            ));
        }
        assert!(matches!(
            neither_link(would_not_open(), radio_off(), false),
            Error::Hid(_)
        ));
    }

    /// Android reports what the user can act on: the cable waiting for
    /// them or failing, before the radio's state; the radio's state before
    /// a list of cables; both when there is no cable and the radio is off.
    #[test]
    fn android_reports_the_cable_then_the_radio_when_neither_link_opens() {
        assert!(matches!(
            neither_link(Error::CableNotAllowed, radio_off(), true),
            Error::CableNotAllowed
        ));
        assert!(matches!(
            neither_link(would_not_open(), radio_off(), true),
            Error::Hid(_)
        ));
        assert!(matches!(
            neither_link(no_cable(), radio_off(), true),
            Error::NoCableBluetoothOff
        ));
        assert!(matches!(
            neither_link(no_cable(), BluetoothIssue::NoAdapter.into(), true),
            Error::Bluetooth(BluetoothIssue::NoAdapter)
        ));
        // Nothing in range is no fault of the radio's: the cable search.
        assert!(matches!(
            neither_link(no_cable(), Error::LinkLost, true),
            Error::NoTransportFound {
                bluetooth_searched: true,
                ..
            }
        ));
    }

    /// The radio gets its turn after no cable, a cable not allowed, or a HID
    /// API that is missing or broken; not after a cable that was there and
    /// failed otherwise.
    #[test]
    fn the_usb_failures_the_radio_may_answer() {
        for err in [
            no_cable(),
            Error::CableNotAllowed,
            would_not_open(),
            Error::cable_pulled(),
        ] {
            assert!(usb_failure_falls_through(&err), "{err:?}");
        }
        for err in [
            Error::LinkLost,
            Error::Timeout,
            Error::NotAnAdapter("CP2110".to_string()),
            Error::AdapterNotFound("CP2110".to_string()),
        ] {
            assert!(!usb_failure_falls_through(&err), "{err:?}");
        }
    }

    /// A stack that failed the chosen device, not a radio that is off, is
    /// reported for that device.
    #[test]
    fn a_stack_failure_on_a_chosen_peer_is_reported_for_it() {
        let stack = BluetoothIssue::Stack("Timed out".to_string()).into();
        assert!(matches!(
            no_cable_nor_peer(no_cable(), stack, false),
            Error::Bluetooth(BluetoothIssue::Stack(_))
        ));
    }

    /// With no cable in, a chosen Bluetooth device that did not open is
    /// reported for itself; a cable that is the user's to act on, a radio
    /// that is off and an open called off are reported as for any open.
    #[test]
    fn a_chosen_peer_that_did_not_open_is_what_is_reported() {
        let not_heard = || Error::AdapterNotFound("12:34:56:78:9A:BC".to_string());
        for android in [false, true] {
            assert!(matches!(
                no_cable_nor_peer(no_cable(), not_heard(), android),
                Error::AdapterNotFound(_)
            ));
            assert!(matches!(
                no_cable_nor_peer(Error::CableNotAllowed, not_heard(), android),
                Error::CableNotAllowed
            ));
            assert!(matches!(
                no_cable_nor_peer(no_cable(), Error::Cancelled, android),
                Error::Cancelled
            ));
        }
        assert!(matches!(
            no_cable_nor_peer(no_cable(), radio_off(), true),
            Error::NoCableBluetoothOff
        ));
        assert!(matches!(
            no_cable_nor_peer(no_cable(), BluetoothIssue::NoAdapter.into(), false),
            Error::NoTransportFound {
                bluetooth_searched: true,
                ..
            }
        ));
    }

    /// An open called off during the radio's turn is called off, on either
    /// platform and whatever the cable search found.
    #[test]
    fn an_open_called_off_on_the_radio_is_called_off() {
        for android in [false, true] {
            for usb in [no_cable(), Error::CableNotAllowed] {
                assert!(matches!(
                    neither_link(usb, Error::Cancelled, android),
                    Error::Cancelled
                ));
            }
        }
    }

    /// A cable with no serial has nothing to reopen it by, and one shaped
    /// like a Bluetooth address would be sent to the radio.
    #[test]
    fn only_a_serial_an_open_would_take_for_a_cable_can_pin_one() {
        assert!(can_pin("SERIAL01"));
        assert!(!can_pin(""));
        // A build with no radio has nothing to send it to.
        assert_eq!(can_pin("12:34:56:78:9A:BC"), !cfg!(feature = "bluetooth"));
    }

    /// Listings from threads that have since ended, and from several threads
    /// at once, all return, whatever the machine has plugged in. On macOS
    /// hidapi used to stay tied to the first lister's thread, and the next
    /// listing after it ended took the process down.
    #[test]
    fn listings_from_ended_and_concurrent_threads_return() {
        for _ in 0..5 {
            std::thread::spawn(list_usb).join().unwrap().ok();
        }
        let threads: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    for _ in 0..3 {
                        let _ = list_usb();
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
    }

    /// A typo in an entry's `links` would silently degrade to the old fixed
    /// order rather than failing to build.
    #[test]
    fn preferred_transport_names_exist() {
        for device in registry::DEVICES {
            for name in device.links {
                assert!(
                    *name == BLUETOOTH
                        || *name == spp::NAME
                        || *name == usbtmc::NAME
                        || KNOWN_TRANSPORTS.iter().any(|kt| kt.name == *name),
                    "device {} prefers unknown transport {name:?}",
                    device.id,
                );
            }
        }
    }

    /// Which links a failed open looked at, which is what the binaries title
    /// their help on. A build without the feature searches no radio, and
    /// neither does a meter that only ships with a cable or a user who named
    /// a USB adapter.
    #[test]
    fn the_radio_gets_a_turn_only_where_it_could_answer() {
        let bluetooth = cfg!(feature = "bluetooth");
        let opts = OpenOptions::new();
        assert_eq!(bluetooth_is_next(&[], opts), bluetooth, "the auto path");
        assert_eq!(
            bluetooth_is_next(registry::find_device("ut61eplus").unwrap().links, opts),
            bluetooth,
            "a family the adapter carries"
        );
        assert!(
            !bluetooth_is_next(registry::find_device("ut804").unwrap().links, opts),
            "a cable-only family"
        );
        assert!(
            !bluetooth_is_next(
                &[],
                OpenOptions {
                    adapter: Some("00C5B27A"),
                    ..OpenOptions::new()
                }
            ),
            "a named USB adapter"
        );
        assert!(
            !bluetooth_is_next(
                &[],
                OpenOptions {
                    bluetooth: false,
                    ..OpenOptions::new()
                }
            ),
            "probing switched off"
        );
    }

    /// The cables an open tries for `id`'s meter, `auto` for none.
    fn cables_for(id: &str) -> Vec<&'static str> {
        cable_kinds(match id {
            "auto" => &[][..],
            id => registry::find_device(id).unwrap().links,
        })
    }

    /// The preferred cable comes first and the other relaying ones stay
    /// reachable, so an unusual pairing still connects; the BU-86X, which
    /// speaks Brymen's protocol itself, is tried only for `auto` and its
    /// own meters.
    #[test]
    fn preference_orders_without_excluding() {
        assert_eq!(
            cables_for("auto"),
            ["CP2110", "CH9329", "CH9325", "BU-86X", "USBTMC"],
            "every USB link, the ones that relay nothing last"
        );
        assert_eq!(
            cables_for("ut804"),
            ["CH9325", "CP2110", "CH9329"],
            "the UT80x family uses the CH9325 and keeps its fallbacks"
        );
        assert_eq!(cables_for("ut61eplus"), ["CP2110", "CH9329", "CH9325"]);
        assert_eq!(cables_for("bm86x"), ["BU-86X"]);
    }

    /// `--adapter` can open any cable: one the named meter cannot be
    /// reached through is refused, naming it.
    #[test]
    fn a_cable_the_meter_cannot_use_is_refused() {
        let device = |id| registry::find_device(id).unwrap();
        for (id, cable) in [
            ("ut61eplus", "BU-86X"),
            ("ut804", "BU-86X"),
            ("bm86x", "CP2110"),
            // No UART relay can carry a meter on a cable of its own.
            ("bm86x", BLUETOOTH),
            ("opendm40", "CP2110"),
            ("opendm40", BLUETOOTH),
            ("bm86x", "USBTMC"),
            ("ut61eplus", "USBTMC"),
        ] {
            match check_cable(device(id), cable) {
                Err(Error::WrongCable {
                    cable: named,
                    model,
                }) => {
                    assert_eq!((named, model), (cable, device(id).display_name()));
                }
                other => panic!("{id} on {cable}: {other:?}"),
            }
        }
        for (id, cable) in [
            ("ut61eplus", "CP2110"),
            ("ut61eplus", "CH9325"),
            ("ut804", "CP2110"),
            ("bm86x", "BU-86X"),
            ("ut61eplus", BLUETOOTH),
            // A meter on relaying cables alone, through a UART relay.
            ("ut804", BLUETOOTH),
            ("ut8802", BLUETOOTH),
            ("opendm40", "USBTMC"),
        ] {
            assert!(check_cable(device(id), cable).is_ok(), "{id} on {cable}");
        }
        let refused = |cable| check_cable(device("bm86x"), cable).unwrap_err().to_string();
        assert!(
            refused("CP2110").starts_with("--adapter names a CP2110 cable, which cannot carry"),
            "{}",
            refused("CP2110")
        );
        assert!(
            refused(BLUETOOTH).starts_with("--adapter names a Bluetooth adapter, which cannot"),
            "{}",
            refused(BLUETOOTH)
        );
    }

    /// A table with a cable that does not relay UART bytes between two that
    /// do, for the candidate-order tests.
    fn table_with_non_relaying_cable() -> [KnownTransport; 3] {
        fn cable(name: &'static str, relays_uart: bool) -> KnownTransport {
            KnownTransport {
                vid: 0,
                pid: 0,
                name,
                relays_uart,
                init: |_| Err(Error::Timeout),
            }
        }
        [cable("A", true), cable("OWN", false), cable("B", true)]
    }

    fn candidate_names(table: &[KnownTransport], preferred: &[&str]) -> Vec<&'static str> {
        usb_candidates(table, preferred)
            .iter()
            .map(|kt| kt.name)
            .collect()
    }

    /// With no meter named, every cable is tried, the non-relaying ones last.
    #[test]
    fn candidates_for_auto_try_every_cable() {
        let table = table_with_non_relaying_cable();
        assert_eq!(candidate_names(&table, &[]), ["A", "B", "OWN"]);
    }

    /// A UART meter falls back to the relaying cables only, never to one that
    /// could not carry it; a Bluetooth link in its list changes nothing.
    #[test]
    fn candidates_for_a_uart_meter_skip_non_relaying_cables() {
        let table = table_with_non_relaying_cable();
        assert_eq!(candidate_names(&table, &["A", BLUETOOTH]), ["A", "B"]);
    }

    /// A meter listing only a non-relaying cable gets exactly that one.
    #[test]
    fn candidates_for_a_non_relaying_meter_are_its_cables() {
        let table = table_with_non_relaying_cable();
        assert_eq!(candidate_names(&table, &["OWN"]), ["OWN"]);
    }

    /// The meter's link order wins over the table order.
    #[test]
    fn candidates_keep_the_link_order_first() {
        let table = table_with_non_relaying_cable();
        assert_eq!(candidate_names(&table, &["B", "A"]), ["B", "A"]);
        assert_eq!(candidate_names(&table, &["B"]), ["B", "A"]);
    }

    /// Each entry takes only its own peers on the radio: a meter behind an
    /// adapter the adapters, a meter with the radio built in its own names,
    /// and a meter not named yet every one of them.
    #[test]
    fn each_entry_takes_only_its_own_bluetooth_peers() {
        let peers = |id| bluetooth_peers(Some(registry::find_device(id).expect("registry entry")));
        let adapters = BluetoothPeers {
            adapters: true,
            meters: Vec::new(),
        };
        for id in ["ut61eplus", "ut61b+", "ut161e", "ut171", "ut181a"] {
            assert_eq!(peers(id), adapters, "{id}");
        }
        for (id, name) in [
            ("ut60bt", "UT60BT"),
            ("ut202bt", "UT202BT"),
            ("zt300ab", "Bluetooth DMM"),
            ("zt5566se", "Bluetooth DMM"),
            ("zt5bq", "Bluetooth DMM"),
            ("zt5b", "Bluetooth DMM"),
            ("121gw", "121GW"),
            ("bm78xbt", "BM78xBT"),
        ] {
            assert_eq!(
                peers(id),
                BluetoothPeers {
                    adapters: false,
                    meters: vec![name],
                }
            );
        }
        for (id, own) in [
            ("ow18b", &["OW18B", "OW16B"][..]),
            ("ow18e", &["OW18E"]),
            ("b33", &[]),
            ("b35t+", &[]),
            ("b41t+", &[]),
            ("cm2100b", &["CM2100"]),
        ] {
            assert_eq!(
                peers(id),
                BluetoothPeers {
                    adapters: false,
                    meters: [&["BDM", "LILLIPUT"], own].concat(),
                },
                "{id}"
            );
        }
        for (id, own) in [
            ("cms101", "CMS101"),
            ("cms061", "CMS061"),
            ("ow65b", "OW65B"),
            ("ow67b", "OW67B"),
            ("ow69b", "OW69B"),
        ] {
            assert_eq!(
                peers(id),
                BluetoothPeers {
                    adapters: false,
                    meters: vec!["BDM", own],
                },
                "{id}"
            );
        }
        for id in ["vc871", "vc891", "vc915", "vc925pv"] {
            assert_eq!(
                peers(id),
                BluetoothPeers {
                    adapters: false,
                    meters: vec!["BDM", "VC8", "VC9"],
                },
                "{id}"
            );
        }
        assert_eq!(
            bluetooth_peers(None),
            BluetoothPeers {
                adapters: true,
                meters: vec![
                    "UT60BT",
                    "UT202BT",
                    "Bluetooth DMM",
                    "121GW",
                    "BM78xBT",
                    "BDM",
                    "LILLIPUT",
                    "OW18B",
                    "OW16B",
                    "OW18E",
                    "CM2100",
                    "CMS101",
                    "CMS061",
                    "OW65B",
                    "OW67B",
                    "OW69B",
                    "VC8",
                    "VC9"
                ],
            }
        );
    }

    /// A meter with the radio built in never falls back to the bus, and says
    /// what kept it from the radio rather than that no cable was found.
    #[test]
    fn a_bluetooth_only_meter_names_what_kept_it_off_the_radio() {
        let ut60bt = registry::find_device("ut60bt").expect("registry entry");
        let miss = |opts| match open_bluetooth_only(ut60bt, opts) {
            Err(Error::BluetoothOnly {
                model,
                activation,
                miss,
                ..
            }) => {
                assert_eq!(model, "UNI-T UT60BT");
                assert_eq!(activation, ut60bt.activation_instructions);
                miss
            }
            Err(e) => panic!("unexpected error: {e}"),
            Ok(_) => panic!("opened a meter with no radio searched"),
        };
        let switched_off = OpenOptions {
            bluetooth: false,
            ..OpenOptions::new()
        };
        let usb_adapter = OpenOptions {
            adapter: Some("00C5B27A"),
            ..OpenOptions::new()
        };
        let (off, usb) = if BLUETOOTH_SUPPORTED {
            (
                BluetoothOnlyMiss::SwitchedOff,
                BluetoothOnlyMiss::UsbAdapter,
            )
        } else {
            (BluetoothOnlyMiss::NotBuilt, BluetoothOnlyMiss::NotBuilt)
        };
        assert_eq!(miss(switched_off), off);
        assert_eq!(miss(usb_adapter), usb);
    }

    /// Pull the hex value out of `ATTRS{idVendor}=="1a86"` or
    /// `ATTR{idVendor}=="1209"` in a udev rule.
    fn rule_attr(line: &str, name: &str) -> Option<u16> {
        for attr in ["ATTRS", "ATTR"] {
            if let Some(value) = line
                .split_once(&format!("{attr}{{{name}}}==\""))
                .map(|(_, v)| v)
            {
                return u16::from_str_radix(value.split_once('"')?.0, 16).ok();
            }
        }
        None
    }

    /// The shipped udev rules and the transports must name the same devices:
    /// `SUBSYSTEM=="hidraw"` rules against `KNOWN_TRANSPORTS`, and
    /// `SUBSYSTEM=="usb"` rules against the registry's USBTMC device IDs. A missing rule
    /// leaves a plugged-in meter root-only on Linux, and a stale one hands
    /// out access to hardware nothing here opens any more.
    #[test]
    fn udev_rules_cover_exactly_the_known_transports() {
        // The crate is only ever tested from the repository, where the rules
        // file sits two levels up from crates/dmm-lib.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../udev/70-dmm-tools.rules");
        let rules = std::fs::read_to_string(path).expect("read udev/70-dmm-tools.rules");

        let mut hidraw: Vec<String> = Vec::new();
        let mut usb: Vec<String> = Vec::new();
        for line in rules
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
        {
            let (Some(vid), Some(pid)) =
                (rule_attr(line, "idVendor"), rule_attr(line, "idProduct"))
            else {
                continue;
            };
            let id = format!("{vid:04x}:{pid:04x}");
            if line.contains("SUBSYSTEM==\"hidraw\"") {
                hidraw.push(id);
            } else if line.contains("SUBSYSTEM==\"usb\"") {
                usb.push(id);
            }
        }
        let mut hid_code: Vec<String> = KNOWN_TRANSPORTS
            .iter()
            .map(|kt| format!("{:04x}:{:04x}", kt.vid, kt.pid))
            .collect();
        let mut usb_code: Vec<String> = registry::DEVICES
            .iter()
            .flat_map(|d| {
                registry::usbtmc_ids(d)
                    .iter()
                    .map(|&(vid, pid)| format!("{vid:04x}:{pid:04x}"))
            })
            .collect();
        usb_code.sort_unstable();
        usb_code.dedup();

        hidraw.sort_unstable();
        hid_code.sort_unstable();
        assert_eq!(
            hidraw, hid_code,
            "the hidraw rules and KNOWN_TRANSPORTS disagree on vid:pid"
        );
        usb.sort_unstable();
        assert_eq!(
            usb, usb_code,
            "the usb rules and the USBTMC devices disagree on vid:pid"
        );
    }

    /// The cables the Android application tells the system are its own must
    /// be the known transports too: one left out is asked about at every
    /// plug-in, and a stale one has Android offer the application for
    /// hardware nothing here opens.
    #[test]
    fn android_usb_filter_covers_exactly_the_known_transports() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../android/app/src/main/res/xml/usb_cables.xml"
        );
        let filter = std::fs::read_to_string(path).expect("read usb_cables.xml");

        // Ids are decimal in this file.
        let id = |line: &str, name: &str| -> Option<u16> {
            let rest = line.split_once(&format!("{name}=\""))?.1;
            rest.split_once('"')?.0.parse().ok()
        };
        let mut in_filter: Vec<String> = filter
            .lines()
            .filter(|line| line.contains("<usb-device"))
            .map(|line| {
                let vid = id(line, "vendor-id").expect("vendor-id");
                let pid = id(line, "product-id").expect("product-id");
                format!("{vid:04x}:{pid:04x}")
            })
            .collect();
        let mut in_code: Vec<String> = KNOWN_TRANSPORTS
            .iter()
            .map(|kt| format!("{:04x}:{:04x}", kt.vid, kt.pid))
            .collect();

        in_filter.sort_unstable();
        in_code.sort_unstable();
        assert_eq!(
            in_filter, in_code,
            "usb_cables.xml and KNOWN_TRANSPORTS disagree on vid:pid"
        );
    }
    /// The classic SPP link carries only the opendm40 entry, by the name its
    /// module advertises; the BLE search does not take that name.
    #[test]
    fn the_spp_link_takes_only_the_opendm40_name() {
        let opendm40 = registry::find_device("opendm40").unwrap();
        assert_eq!(spp_peers(Some(opendm40)), ["C-*-ATK-DM40-CALI"]);
        assert_eq!(spp_peers(None), ["C-*-ATK-DM40-CALI"]);
        assert!(spp_peers(registry::find_device("ut61eplus")).is_empty());
        assert!(!bluetooth_peers(None).meters.contains(&"C-*-ATK-DM40-CALI"));
    }

    /// An adapter named by address is routed to SPP for a meter that lists
    /// it, and to BLE for one that always was; each link refuses the other's
    /// meters before any I/O.
    #[test]
    fn the_spp_link_is_checked_against_the_meters_links() {
        let opendm40 = registry::find_device("opendm40").unwrap();
        let ut61eplus = registry::find_device("ut61eplus").unwrap();
        assert!(check_cable(opendm40, spp::NAME).is_ok());
        assert!(matches!(
            check_cable(opendm40, BLUETOOTH),
            Err(Error::WrongCable { .. })
        ));
        assert!(matches!(
            check_cable(ut61eplus, spp::NAME),
            Err(Error::WrongCable { .. })
        ));
        let (ble, spp) = radio_kinds(opendm40.links);
        assert!(!ble);
        assert_eq!(spp, crate::BLUETOOTH_SPP_SUPPORTED);
        let (ble, spp) = radio_kinds(&[]);
        assert_eq!(ble, crate::BLUETOOTH_SUPPORTED);
        assert_eq!(spp, crate::BLUETOOTH_SPP_SUPPORTED);
        assert!(ble_falls_through_to_spp(&Error::NoTransportFound {
            cables: Vec::new(),
            bluetooth_searched: true,
        }));
        assert!(ble_falls_through_to_spp(&Error::from(
            BluetoothIssue::NoCharacteristic {
                role: crate::error::CharacteristicRole::Write,
            }
        )));
        assert!(!ble_falls_through_to_spp(&Error::from(
            BluetoothIssue::PoweredOff
        )));
        assert!(!ble_falls_through_to_spp(&Error::Cancelled));
    }
}
