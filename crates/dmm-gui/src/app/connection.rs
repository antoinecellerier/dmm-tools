use dmm_lib::detect::Detected;
use dmm_lib::error::ErrorKind;
use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::registry::{self, SelectableDevice};
use dmm_lib::protocol::{Choice, MeterKeys, Setting, Stability};
use dmm_lib::stream::{MeasurementStream, StreamEvent};
use dmm_lib::transport::Link;
use dmm_lib::transport::Transport;
use dmm_shared::help::unsupported_instruments;
use dmm_shared::reopen::{Attempt, ReopenPin, SeveralCables, reopen_pin};
use eframe::egui;
use log::{error, info, warn};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Control messages from the UI to the background thread.
///
/// There is no stop message: the UI stops the thread by dropping its sender,
/// which every wait on this channel sees at once, and by raising the stop
/// flag, which the pacing sleep sees.
pub(crate) enum ThreadControl {
    /// Halt (`true`) or resume (`false`) acquisition. Halting stops the meter
    /// being polled at all — it is not a display-side freeze.
    SetPaused(bool),
    /// Keep at most one reading per this many milliseconds from now on,
    /// the **Sample interval** picked while connected.
    SetInterval(u32),
}

/// A command the UI asks the acquisition thread to send to the meter.
pub(crate) enum RemoteCommand {
    /// A named button command (`hold`, `range`, …) from the remote controls.
    Named(&'static str),
    /// Switch a setting to one of the values `Dmm::choices` listed, by its id.
    Select(Setting, u16),
}

impl std::fmt::Display for RemoteCommand {
    /// The subject of the failure's log line: "Command 'hold' failed: …".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Named(name) => write!(f, "Command '{name}'"),
            Self::Select(Setting::Mode, _) => f.write_str("Mode switch"),
            Self::Select(Setting::Range, _) => f.write_str("Range switch"),
            Self::Select(setting, _) => write!(f, "{setting} switch"),
        }
    }
}

/// Upper bound on the configured sample interval.
///
/// `sample_interval_ms` is deserialized with `#[serde(default)]` and never
/// validated, so a hand-edited `settings.json` can ask for minutes between
/// samples. The meter then looks dead with nothing on screen explaining why.
/// The UI presets top out at 2 s; this leaves generous room above them while
/// keeping a mistyped value diagnosable.
const MAX_SAMPLE_INTERVAL_MS: u32 = 60_000;

/// What the log says once that threshold is crossed.
pub(super) fn no_response(l10n: &dmm_shared::l10n::Localizer) -> String {
    let title = l10n.help().no_response();
    dmm_shared::tr!(l10n, "connection-no-response-check", title = title).into_owned()
}

/// How often a paused thread wakes to look for work.
///
/// Nothing is read from the meter while paused, but device commands (HOLD,
/// REL, RANGE, …) are user actions rather than acquisition, so they must still
/// reach the meter promptly instead of queueing until resume.
const PAUSE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How long a lost link waits before each attempt to reopen it.
pub(super) const RECONNECT_INTERVAL: Duration = dmm_shared::RECONNECT_INTERVAL;

/// How long after the link drops the thread stops trying to reopen it.
pub(super) const RECONNECT_LIMIT: Duration = dmm_shared::RECONNECT_LIMIT;

/// How soon a new reading is drawn.
///
/// Non-zero on purpose: egui answers a zero-delay request with two frames,
/// and pending requests collapse to the earliest, so readings arriving faster
/// than this share one frame. egui takes `predicted_dt` (1/60 s) off every
/// delay, so 50 ms puts frames about 33 ms apart: roughly 30 fps at most.
const READING_REPAINT_DELAY: Duration = Duration::from_millis(50);

/// How long the thread trusts a frame it asked for to come before it asks
/// again: a window the desktop is not drawing can drop the request.
const FRAME_ASKED_AGAIN: Duration = Duration::from_millis(100);

/// The tick for a sample interval of `ms`, clamped to
/// [`MAX_SAMPLE_INTERVAL_MS`].
fn interval_tick(ms: u32) -> Duration {
    if ms > MAX_SAMPLE_INTERVAL_MS {
        warn!("sample_interval_ms {ms} exceeds the {MAX_SAMPLE_INTERVAL_MS} ms maximum, clamping");
    }
    Duration::from_millis(u64::from(ms.min(MAX_SAMPLE_INTERVAL_MS)))
}

/// Apply pending control messages, blocking while paused.
///
/// Returns `false` when the thread should exit: the channel hung up. That is
/// how the UI stops the thread — Disconnect, a `connect()` that replaced the
/// channel, or a panic on the UI thread all drop the sender — and it used to
/// be indistinguishable from "no messages", so the thread kept the USB handle
/// open and polled the meter forever.
fn handle_control(
    ctrl_rx: &mpsc::Receiver<ThreadControl>,
    paused: &mut bool,
    tick: &mut Duration,
) -> bool {
    loop {
        let msg = if *paused {
            match ctrl_rx.recv_timeout(PAUSE_POLL_INTERVAL) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => return true,
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            }
        } else {
            match ctrl_rx.try_recv() {
                Ok(m) => m,
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        };
        apply_control(msg, paused, tick);
    }
}

fn apply_control(msg: ThreadControl, paused: &mut bool, tick: &mut Duration) {
    match msg {
        ThreadControl::SetPaused(p) => *paused = p,
        ThreadControl::SetInterval(ms) => *tick = interval_tick(ms),
    }
}

/// Wait `interval` before the next reconnect attempt, applying control
/// messages as they come: a pause or a new interval is recorded, and takes
/// effect once the link is back, as there is nothing to halt until then.
/// None cuts the wait short, so a click doesn't start an early attempt or
/// bring two cable checks closer than the interval. On real time, as every
/// wait on the control channel is.
///
/// Returns `false` when the UI hung up, which ends the thread.
fn wait_to_reconnect(
    ctrl_rx: &mpsc::Receiver<ThreadControl>,
    interval: Duration,
    paused: &mut bool,
    tick: &mut Duration,
) -> bool {
    let deadline = Instant::now() + interval;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match ctrl_rx.recv_timeout(left) {
            Ok(msg) => apply_control(msg, paused, tick),
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
    true
}

/// What a newly opened meter told us about itself: sent once per connection,
/// reconnects included, and kept by the UI as [`super::Connection::meter`]
/// until the user disconnects.
pub(crate) struct ConnectedMeter {
    /// The name the meter gave for itself, when it was asked or had already
    /// said. `None` when it gave none.
    pub(crate) name: Option<String>,
    /// The row the session calls the meter by
    /// ([`registry::connected_listing`]): the user's pick, or the maker's name
    /// of what answered. `None` exactly when [`Self::device`] is.
    pub(crate) listing: Option<registry::Listing>,
    /// Registry entry behind that protocol — what detection settled on, or
    /// the entry the user picked. Under Auto-detect it is the only thing
    /// that knows which meter is on the cable.
    pub(crate) device: Option<&'static SelectableDevice>,
    /// How far the protocol is verified; anything short of `Verified` shows
    /// the badge, and the level words its hover text.
    pub(crate) stability: Stability,
    /// URL for reporting feedback on experimental protocols.
    pub(crate) feedback_url: String,
    /// What the meter answered over, for the status line — for a replay, the
    /// link its recording was made on. `None` for the mock, which is on no
    /// link at all.
    pub(crate) link: Option<Link>,
    /// The Bluetooth device the session is on, by what opens it; `None` on
    /// a cable, and for a simulated or replayed meter.
    pub(crate) bluetooth_selector: Option<String>,
    /// Commands the connected protocol supports.
    pub(crate) supported_commands: Vec<&'static str>,
    /// The function and context keys the protocol lists, drawn as the mode
    /// readout's list and as chips beside HOLD.
    pub(crate) meter_keys: MeterKeys,
    /// Sub-value slots this meter family can report, from its profile.
    /// Fixes the CSV export's aux column count for the whole recording.
    pub(crate) max_aux_values: usize,
    /// The longest one exchange waits on this meter once it goes silent.
    pub(crate) read_wait: Duration,
    /// The entry the meter's own name names, when it is not the one opened
    /// ([`dmm_lib::Dmm::named_other_model`]).
    pub(crate) named_other: Option<&'static SelectableDevice>,
}

impl ConnectedMeter {
    /// Which meter this is, as far as a later link can be compared with it.
    pub(crate) fn source(&self) -> SourceMeter {
        SourceMeter {
            entry: self.named_other.or(self.device),
            opened: self.device,
            named: self.name.is_some(),
        }
    }
}

/// What tells one meter from another across links: the model it names, or
/// else the entry it opened as, and whether it named itself.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceMeter {
    entry: Option<&'static SelectableDevice>,
    opened: Option<&'static SelectableDevice>,
    named: bool,
}

impl SourceMeter {
    /// Whether `now` is this meter again: the same model named or opened, or
    /// this one with its name missed this time. Detection that misses the
    /// name falls back to the family's first model, as a UT161E reads as the
    /// UT61E+; a pick opens the entry picked whatever the meter names. A
    /// meter picked by its own name that names nothing now is another entry.
    pub(crate) fn same_meter(&self, now: &SourceMeter, detecting: bool) -> bool {
        let id = |d: Option<&SelectableDevice>| d.map(|d| d.id);
        id(self.entry) == id(now.entry) || name_missed(self, now, detecting)
    }

    /// Whether `now` carries this meter's session on: the same meter, or one
    /// link knowing its model where this one heard no name. Not
    /// [`Self::same_meter`]: the model it names is still news to save and
    /// announce.
    pub(crate) fn continues(&self, now: &SourceMeter, detecting: bool) -> bool {
        self.same_meter(now, detecting) || name_missed(now, self, detecting)
    }
}

/// Whether `unnamed` can be `named` with its name missed: no name heard, of
/// the family `named` names, and either under detection, which falls back,
/// or opened as the same entry, as a pick is.
fn name_missed(named: &SourceMeter, unnamed: &SourceMeter, detecting: bool) -> bool {
    named.named
        && !unnamed.named
        && named
            .entry
            .zip(unnamed.opened)
            .is_some_and(|(entry, opened)| entry.family == opened.family)
        && (detecting
            || named
                .opened
                .zip(unnamed.opened)
                .is_some_and(|(before, now)| before.id == now.id))
}

#[cfg(test)]
impl ConnectedMeter {
    /// A meter that said nothing about itself beyond which entry it is: no
    /// name, no link, no commands, verified.
    pub(crate) fn test_fixture(device_id: Option<&str>) -> Self {
        Self {
            name: None,
            listing: device_id
                .and_then(dmm_lib::protocol::registry::find_device)
                .map(|d| d.listing()),
            device: device_id.and_then(dmm_lib::protocol::registry::find_device),
            stability: Stability::Verified,
            feedback_url: String::new(),
            link: None,
            bluetooth_selector: None,
            supported_commands: Vec::new(),
            meter_keys: MeterKeys::NONE,
            max_aux_values: 0,
            read_wait: Duration::from_secs(2),
            named_other: None,
        }
    }
}

/// Messages from the background thread to the UI.
pub(crate) enum DmmMessage {
    Measurement(Measurement),
    Connected(ConnectedMeter),
    /// Link lost mid-acquisition; the thread is about to start reconnecting.
    Disconnected(dmm_lib::error::Error),
    /// Reconnect attempt in progress — `attempt` is 1-based.
    /// `last_error` is the previous attempt's failure, if any, carried whole
    /// so the UI words it in its own language.
    Reconnecting {
        attempt: u32,
        last_error: Option<dmm_lib::error::Error>,
        /// The last attempt found another cable plugged in and not this
        /// session's, which it goes on waiting for.
        waiting_for_own_cable: bool,
    },
    /// A lost link can't be reopened: nothing says which cable is this
    /// meter's. The thread has ended.
    SeveralCables(SeveralCables),
    /// A lost link stayed down for [`RECONNECT_LIMIT`], with the last
    /// attempt's failure, if one was made. The thread has ended.
    GaveUp(Option<dmm_lib::error::Error>),
    /// The first open found other cables it could have taken, and nothing
    /// named the one it did. `reconnects` says whether a lost link would come
    /// back to this one, or end the session.
    CablesAtOpen {
        several: SeveralCables,
        reconnects: bool,
    },
    /// The open failed and the thread has ended. Carried whole rather than
    /// pre-formatted, as [`Self::BadFrame`]: the UI classifies it by
    /// [`ErrorKind`] and by variant, which a message string can only be
    /// string-matched back into. With the unsupported instruments on USB
    /// ([`unsupported_instruments`]) when it found no meter.
    Failed(dmm_lib::error::Error, Vec<String>),
    /// A frame the meter sent could not be read. The link is fine and the
    /// thread reads on; the next good frame clears it.
    BadFrame(dmm_lib::error::Error),
    /// The thread panicked, with the panic's own text, and has ended — or
    /// it never started, with the system's reason.
    Internal(String),
    /// A command the user sent was refused or could not be sent. Shown as a
    /// toast, not as a connection issue: the link is fine and the meter is
    /// still streaming, so neither the help text nor a reconnect applies.
    CommandFailed {
        command: RemoteCommand,
        error: dmm_lib::error::Error,
    },
    /// Values a setting can be switched to from where the meter sits now.
    /// Sent when the reading they depend on changes and after a successful
    /// switch; empty for families that cannot drive the setting.
    Choices(Setting, Vec<Choice>),
    /// Waiting for meter response (consecutive timeout count). The count
    /// reaching [`dmm_lib::stream::NO_RESPONSE_TIMEOUTS`] is what the UI
    /// calls no response.
    WaitingForMeter(u32),
    /// A replay handed out its last frame: nothing more will come, and the
    /// thread only waits to be stopped.
    Ended,
    /// The link hands readings over two at a time: what to tell the user,
    /// once per connection.
    LateReadings(dmm_lib::transport::LateReadings),
    /// The meter's packets are `named`'s, not those of `opened`, the entry
    /// it was opened as: once per Connect, as a reconnect reopens the same
    /// pick.
    OtherData {
        named: &'static registry::SelectableDevice,
        opened: &'static registry::SelectableDevice,
    },
    /// The open took the first of this many Bluetooth peers that matched
    /// equally well.
    BluetoothTied(usize),
    /// The meter `opened`, with the radio built in, reads under this
    /// Bluetooth name, which its entry does not list: once per Connect.
    UnlistedName {
        opened: &'static registry::SelectableDevice,
        name: String,
    },
}

/// Extract profile info from a newly opened device, optionally query its name,
/// and send a `Connected` message to the UI.
///
/// `detected` is what identified the meter when nothing named it; `selected`
/// is the row the user picked. Exactly one of them is set, and together they
/// tell the UI which meter it is now looking at, and by what name.
fn establish_connection<T: Transport>(
    dmm: &mut dmm_lib::Dmm<T>,
    detected: Option<Detected>,
    selected: Option<registry::Listing>,
    query_name: bool,
    msg_tx: &mpsc::Sender<DmmMessage>,
    ctx: &egui::Context,
) {
    let profile = dmm.profile();
    let stability = profile.stability;
    let feedback_url = profile.feedback_url();
    let cmds = profile.supported_commands.to_vec();
    // Read before `get_name`, which borrows the device mutably.
    let max_aux_values = profile.max_aux_values;
    let meter_keys = profile.meter_keys;
    // A replay's transport reports the link its file was recorded over.
    let link = dmm.transport().link();
    let bluetooth_selector = dmm.transport().bluetooth_selector().map(str::to_owned);
    let device = detected
        .as_ref()
        .map(|d| d.device)
        .or(selected.map(|l| l.device));
    // A name the meter already gave on this link — to detection, say — is
    // shown either way: it costs nothing more. Asking is what beeps.
    let name = if query_name {
        dmm.get_name().ok().flatten()
    } else {
        dmm.known_name().map(str::to_owned)
    };
    let named_other = dmm.named_other_model();
    let _ = msg_tx.send(DmmMessage::Connected(ConnectedMeter {
        name: name.filter(|n| !n.is_empty()),
        listing: device.map(|d| registry::connected_listing(selected, d)),
        device,
        stability,
        feedback_url,
        link,
        bluetooth_selector,
        supported_commands: cmds,
        meter_keys,
        max_aux_values,
        read_wait: dmm.read_wait(),
        named_other,
    }));
    ctx.request_repaint();
}

/// Channels and settings the acquisition thread needs, besides the opener.
pub(super) struct ThreadContext {
    pub msg_tx: mpsc::Sender<DmmMessage>,
    pub ctrl_rx: mpsc::Receiver<ThreadControl>,
    pub cmd_rx: mpsc::Receiver<RemoteCommand>,
    pub ctx: egui::Context,
    /// The row the user picked, `None` when the opener detects the meter
    /// instead. The opener already knows the entry; this is how the
    /// *reporting* side learns it, so a named meter reaches the UI as a
    /// registry entry too, under the name it was picked by.
    pub selected: Option<registry::Listing>,
    pub query_name: bool,
    pub sample_interval_ms: u32,
    /// A simulated meter, whose interval takes the floor
    /// [`dmm_lib::mock::simulated_tick`] gives it once open.
    pub simulated: bool,
    /// [`RECONNECT_INTERVAL`] outside the tests, which have no meter to wait for.
    pub reconnect_interval: Duration,
    /// [`RECONNECT_LIMIT`] outside the tests, which have no time to wait it out.
    pub reconnect_limit: Duration,
    pub stop_flag: Arc<AtomicBool>,
    /// Raised by the UI after each control message and command
    /// ([`super::Worker`]): it ends the wait for the next reading.
    pub wake: Arc<AtomicBool>,
    /// Raised here when a frame is asked for to draw a reading, cleared by
    /// the UI as it takes the readings ([`super::Worker`]).
    pub frame_asked: Arc<AtomicBool>,
    /// What a real meter's reopen goes by; `None` for the mock and a replay,
    /// which reopen as they opened.
    pub reopen: Option<ReopenSource>,
    /// The message channel of the thread stopped before this one, which
    /// closes once that thread has dropped its link. Nothing opens until
    /// then: a Bluetooth transport disconnects its peripheral on drop, and
    /// an earlier thread still finishing an open would cut this one's link.
    pub after: Option<mpsc::Receiver<DmmMessage>>,
}

/// What the acquisition thread chooses a session's [`ReopenPin`] from, once
/// its first open has said which link it is on.
pub(super) struct ReopenSource {
    /// The entry the reopen opens, `None` when it detects the meter again.
    pub device: Option<&'static registry::SelectableDevice>,
    /// `--adapter`.
    pub adapter: Option<String>,
    /// The **Look for Bluetooth devices** setting.
    pub bluetooth: bool,
    /// The USB cables plugged in now.
    pub listed: Box<dyn Fn() -> Vec<dmm_lib::DeviceInfo> + Send>,
}

impl ReopenSource {
    fn pin<T: Transport>(&self, dmm: &dmm_lib::Dmm<T>) -> Result<ReopenPin, SeveralCables> {
        let transport = dmm.transport();
        reopen_pin(
            self.device,
            self.adapter.as_deref(),
            self.bluetooth,
            transport.link(),
            transport.bluetooth_selector(),
            transport.cable_serial(),
            &self.listed,
        )
    }
}

/// The settings the acquisition thread lists for the readout dropdowns, in
/// the order they are drawn. The others stay on the remote-control buttons;
/// adding one here is what puts it on the readout.
const LISTED_SETTINGS: [Setting; 2] = [Setting::Mode, Setting::Range];

/// The lists last sent for each of [`LISTED_SETTINGS`], keyed by the reading
/// they were built from. `None` — a fresh connection, or a setting the user
/// just changed — forces a re-list.
type ListedKeys = [Option<ChoiceKey>; LISTED_SETTINGS.len()];

/// What a setting's choice list depends on in the reading it was listed for.
///
/// Re-listing is driven by this key moving rather than by every sample: the
/// list is the same for every reading in between, and building it runs on the
/// acquisition thread's hot path.
#[derive(Clone, PartialEq, Eq)]
enum ChoiceKey {
    /// The mode word plus the decoded text. The text is part of the key
    /// because the choice list is not always a pure function of the word. The
    /// mock device keeps one word per dial position and cycles between
    /// scenarios underneath it (Temp, TempDual and TempDiff all report 0x0A),
    /// and a family whose choices depend on more than the word would behave
    /// the same way. Keying on the word alone leaves the dropdown marking a
    /// mode the meter has already left, so picking the live one does nothing.
    Mode(u16, Cow<'static, str>),
    /// The mode word, the live rung, and whether the meter is auto-ranging.
    /// The ladder comes from the mode; the mark moves with the rung; and
    /// auto ↔ manual moves the mark without the rung changing at all.
    Range(u16, u8, bool),
}

impl ChoiceKey {
    /// The key `setting`'s list is built under in `m`.
    fn of(setting: Setting, m: &Measurement) -> Self {
        match setting {
            Setting::Range => Self::Range(m.mode_raw, m.range_raw, m.flags.auto_range),
            // Everything else follows the dial: what a meter can be switched
            // to is decided by the mode it is in.
            _ => Self::Mode(m.mode_raw, m.mode.clone()),
        }
    }
}

/// Whether `setting` needs re-listing for `m`, given the key its list was
/// last sent under.
fn choices_stale(last: Option<&ChoiceKey>, setting: Setting, m: &Measurement) -> bool {
    last != Some(&ChoiceKey::of(setting, m))
}

/// Send the lists whose key moved with this reading, and record the new keys.
/// Returns whether any did: the mode or range moved.
///
/// Split out of the acquisition loop so it can be driven from a test without
/// a device on the other end.
fn send_stale_choices<T: Transport>(
    dmm: &dmm_lib::Dmm<T>,
    m: &Measurement,
    keys: &mut ListedKeys,
    msg_tx: &mpsc::Sender<DmmMessage>,
) -> bool {
    let mut sent = false;
    for (slot, setting) in keys.iter_mut().zip(LISTED_SETTINGS) {
        if !choices_stale(slot.as_ref(), setting, m) {
            continue;
        }
        *slot = Some(ChoiceKey::of(setting, m));
        let _ = msg_tx.send(DmmMessage::Choices(setting, dmm.choices(setting, m)));
        sent = true;
    }
    sent
}

/// Forget the key of a setting the user just changed, so the next reading
/// re-lists it. Which entry is live has changed even where the reading has
/// not — the mock keeps one mode word per dial position.
fn invalidate(keys: &mut ListedKeys, setting: Setting) {
    if let Some(i) = LISTED_SETTINGS.iter().position(|s| *s == setting) {
        keys[i] = None;
    }
}

/// Run the measurement loop on a background thread, generic over transport type.
pub(super) fn run_device_thread<T, F>(open_fn: F, thread_ctx: ThreadContext)
where
    T: Transport + Send + 'static,
    F: Fn(Option<&ReopenPin>) -> dmm_lib::error::Result<(dmm_lib::Dmm<T>, Option<Detected>)>
        + Send
        + 'static,
{
    let ThreadContext {
        msg_tx,
        ctrl_rx,
        cmd_rx,
        ctx,
        selected,
        query_name,
        sample_interval_ms,
        simulated,
        reconnect_interval,
        reconnect_limit,
        stop_flag,
        wake,
        frame_asked,
        reopen,
        after,
    } = thread_ctx;

    // Waited out even when stopped meanwhile: this thread's own channel
    // closing is what the next one waits for, so it must not close before
    // the one it follows.
    if let Some(previous) = after {
        while previous.recv().is_ok() {}
    }
    if stop_flag.load(Ordering::Relaxed) {
        return;
    }
    info!("background thread: connecting to device");
    let mut dmm = match open_fn(None) {
        // Stopped while the open ran: drop the link now, without asking the
        // meter its name or reporting a session nobody wants — nor an open
        // the stop flag called off as a failure.
        Ok(_) if stop_flag.load(Ordering::Relaxed) => {
            info!("background thread: stopped while opening");
            return;
        }
        Err(e) if stop_flag.load(Ordering::Relaxed) => {
            info!("background thread: stopped while opening ({e})");
            return;
        }
        Ok((mut d, detected)) => {
            establish_connection(&mut d, detected, selected, query_name, &msg_tx, &ctx);
            d
        }
        Err(e) => {
            // Listed here, before the notice shows, so the UI thread never
            // walks the bus and the notice doesn't grow once drawn.
            let instruments = match e {
                dmm_lib::error::Error::NoTransportFound { .. } => unsupported_instruments(),
                _ => Vec::new(),
            };
            let _ = msg_tx.send(DmmMessage::Failed(e, instruments));
            ctx.request_repaint();
            return;
        }
    };

    // How often to re-report an ongoing protocol error to the UI. The first
    // one is always reported; repeats are throttled so a meter parked in an
    // unparseable state doesn't flood the channel.
    const PROTOCOL_ERROR_REPORT_INTERVAL: u32 = 20;

    let mut tick = interval_tick(sample_interval_ms);
    // What a reconnect goes back to, chosen now while this meter's cable is
    // still listed, or why it can't.
    let mut pin = reopen.as_ref().map(|source| source.pin(&dmm)).transpose();
    let at_open =
        dmm_shared::reopen::at_open(pin.as_ref().map(Option::as_ref).map_err(|several| *several));
    if let Some(count) = dmm.transport().tied_peers() {
        let _ = msg_tx.send(DmmMessage::BluetoothTied(count));
        ctx.request_repaint();
    }
    if let Some((several, reconnects)) = at_open {
        let _ = msg_tx.send(DmmMessage::CablesAtOpen {
            several,
            reconnects,
        });
        ctx.request_repaint();
    }
    let mut stream = new_stream(&mut dmm, tick, simulated, &stop_flag, &wake);
    let mut protocol_errors: u32 = 0;
    let mut told_other_data = false;
    let mut looked_at_name = false;
    let mut paused = false;
    let mut last_keys: ListedKeys = Default::default();
    let mut frame_asked_at: Option<Instant> = None;
    loop {
        // Cleared before the channels are read, and by a swap, which reads
        // the UI's raise and so sees every message sent before it; a plain
        // store clears without that ordering.
        wake.swap(false, Ordering::SeqCst);
        let asked = tick;
        if stop_flag.load(Ordering::Relaxed) || !handle_control(&ctrl_rx, &mut paused, &mut tick) {
            info!("background thread: stopping");
            break;
        }
        if tick != asked {
            let applied = session_tick(stream.dmm(), tick, simulated);
            stream.set_tick(applied);
        }

        // Process any pending remote commands. Goes through the stream's
        // `dmm_mut()` so the underlying `Dmm` stays owned by the stream
        // across command sends and doesn't reset its tick schedule.
        while let Ok(cmd) = cmd_rx.try_recv() {
            let result = match &cmd {
                RemoteCommand::Named(name) => stream.dmm_mut().send_command(name),
                RemoteCommand::Select(setting, id) => stream.dmm_mut().select(*setting, *id),
            };
            match (result, cmd) {
                (Ok(()), RemoteCommand::Select(setting, _)) => {
                    invalidate(&mut last_keys, setting);
                }
                (Ok(()), RemoteCommand::Named(_)) => {}
                (Err(error), command) => {
                    warn!("background thread: {command} failed: {error}");
                    let _ = msg_tx.send(DmmMessage::CommandFailed { command, error });
                    ctx.request_repaint();
                }
            }
        }

        // Pause halts acquisition itself, rather than letting the UI discard
        // measurements it asked for: the meter is not polled at all. Without
        // this the meter kept being read while "paused", so unplugging it then
        // dropped the GUI into its reconnect loop.
        if paused {
            continue;
        }

        match stream.tick() {
            Ok(StreamEvent::Measurement(m)) => {
                protocol_errors = 0;
                let relisted = send_stale_choices(stream.dmm(), &m, &mut last_keys, &msg_tx);
                if msg_tx.send(DmmMessage::Measurement(m)).is_err() {
                    break;
                }
                if let Some(notice) = stream.take_late_readings() {
                    let _ = msg_tx.send(DmmMessage::LateReadings(notice));
                }
                if !told_other_data
                    && let Some(named) = stream.dmm().sends_other_model()
                    && let Some(opened) = registry::find_device(stream.dmm().profile().id)
                {
                    told_other_data = true;
                    let _ = msg_tx.send(DmmMessage::OtherData { named, opened });
                }
                // Looked at once: the name cannot change under the link.
                if !looked_at_name {
                    looked_at_name = true;
                    if let Some(name) = stream.dmm().unlisted_bluetooth_name()
                        && let Some(opened) = registry::find_device(stream.dmm().profile().id)
                    {
                        let name = name.to_string();
                        let _ = msg_tx.send(DmmMessage::UnlistedName { opened, name });
                    }
                }
                // A new mode or range can change the reading's width, the one
                // layout change that arrives without input: give it egui's
                // second pass so what sizes from the last frame settles even
                // when no reading follows (paused, a long sample interval).
                //
                // Otherwise one request per frame: readings the frame asked
                // for has yet to take need no second one. Every request
                // takes egui's lock, which the UI thread holds while it
                // turns a frame into triangles, several milliseconds on a
                // long graph; a thread asking per reading stops there once
                // a frame, and on a sped-up session clock those
                // milliseconds are a hole in the graph.
                if relisted {
                    ctx.request_repaint();
                } else if !frame_asked.swap(true, Ordering::SeqCst)
                    || frame_asked_at.is_none_or(|at| at.elapsed() >= FRAME_ASKED_AGAIN)
                {
                    ctx.request_repaint_after(READING_REPAINT_DELAY);
                    frame_asked_at = Some(Instant::now());
                }
            }
            // Back to the top, where control messages and commands are
            // applied: the stream read nothing.
            Ok(StreamEvent::Woken) => {}
            Ok(StreamEvent::Ended) => {
                info!("background thread: the recording has ended");
                let _ = msg_tx.send(DmmMessage::Ended);
                ctx.request_repaint();
                wait_to_be_stopped(&ctrl_rx, &stop_flag);
                return;
            }
            Ok(StreamEvent::Timeout { consecutive }) => {
                warn!("background thread: measurement timeout ({consecutive})");
                let _ = msg_tx.send(DmmMessage::WaitingForMeter(consecutive));
                ctx.request_repaint();
            }
            Err(e) if e.kind() == ErrorKind::Protocol => {
                // A frame we couldn't parse is not a dead link. Either line
                // noise corrupted a checksum, or the meter sends something no
                // parser reads — and reconnecting fixes neither. It costs a
                // 2 s stall plus an audible identification beep, and for a
                // frame the meter keeps sending it flaps forever: connect,
                // read, fail, repeat.
                //
                // Report it and keep reading. The next good frame clears the
                // message (`DmmMessage::Measurement` resets `last_error`), so
                // one corrupt frame is a blip rather than a hole in the graph.
                protocol_errors = protocol_errors.saturating_add(1);
                warn!("background thread: protocol error ({protocol_errors}): {e}");
                if protocol_errors == 1
                    || protocol_errors.is_multiple_of(PROTOCOL_ERROR_REPORT_INTERVAL)
                {
                    let _ = msg_tx.send(DmmMessage::BadFrame(e));
                    ctx.request_repaint();
                }
            }
            Err(e) => {
                error!("background thread: device error: {e}");
                let _ = msg_tx.send(DmmMessage::Disconnected(e));
                ctx.request_repaint();

                // Reconnection loop. Waits on the stop channel so disconnects
                // propagate within the retry interval instead of up to 2s later,
                // and reports each attempt to the UI so the user sees progress.
                //
                // Release the old link before opening a new one: a Bluetooth
                // transport disconnects its peripheral on drop, and dropped
                // after the reopen that would cut the link just brought back
                // up on the same adapter.
                drop(dmm);
                let refuse = |several| {
                    let _ = msg_tx.send(DmmMessage::SeveralCables(several));
                    ctx.request_repaint();
                };
                let mut pin = match &mut pin {
                    Ok(pin) => pin.as_mut(),
                    Err(several) => {
                        refuse(*several);
                        return;
                    }
                };
                let mut attempt: u32 = 0;
                // Each failure goes out with the next attempt's message, which
                // the UI keeps until the one after.
                let mut last_error: Option<dmm_lib::error::Error> = None;
                let mut waiting_for_own_cable = false;
                let lost = Instant::now();
                loop {
                    // Whatever the link: a meter that stays away this long
                    // doesn't come back on its own.
                    if Instant::now()
                        .checked_duration_since(lost)
                        .is_some_and(|down| down >= reconnect_limit)
                    {
                        warn!("background thread: no reconnect in {reconnect_limit:?}, giving up");
                        let _ = msg_tx.send(DmmMessage::GaveUp(last_error));
                        ctx.request_repaint();
                        return;
                    }
                    attempt += 1;
                    let _ = msg_tx.send(DmmMessage::Reconnecting {
                        attempt,
                        last_error: last_error.take(),
                        waiting_for_own_cable,
                    });
                    ctx.request_repaint();

                    if !wait_to_reconnect(&ctrl_rx, reconnect_interval, &mut paused, &mut tick) {
                        return;
                    }

                    let check = match (pin.as_deref_mut(), &reopen) {
                        (Some(pin), Some(source)) => pin.check(&source.listed),
                        _ => Attempt::Open,
                    };
                    waiting_for_own_cable = check == Attempt::WaitForOwnCable;
                    match check {
                        Attempt::Open => {}
                        Attempt::Hold | Attempt::WaitForOwnCable => continue,
                        Attempt::Refuse(several) => {
                            refuse(several);
                            return;
                        }
                    }

                    // Re-runs the opener whole, detection included: under
                    // Auto the meter that comes back is identified again
                    // rather than assumed to be the one that went away. What
                    // it may open is the pin's to say. Every failure here is
                    // retried, whatever its kind — an adapter that does not
                    // answer yet is the case this loop waits out, so it only
                    // updates the Reconnecting notice. A UT-D07B switched off
                    // and on came back on the third attempt, under BlueZ and
                    // Windows 11 (#25).
                    match open_fn(pin.as_deref()) {
                        // Stopped as it ended: as for the first open, the
                        // link is dropped unasked and unreported.
                        Ok(_) if stop_flag.load(Ordering::Relaxed) => return,
                        Ok((mut d, detected)) => {
                            info!("background thread: reconnected on attempt {attempt}");
                            // Before the UI hears of the new link, so every
                            // command still queued was sent for the one that
                            // went: its dial position, or under Auto-detect
                            // its model, may be gone. Dropped, not sent to
                            // whatever answered.
                            while cmd_rx.try_recv().is_ok() {}
                            establish_connection(
                                &mut d, detected, selected, query_name, &msg_tx, &ctx,
                            );
                            dmm = d;
                            break;
                        }
                        // Called off by the stop flag: not a failed attempt.
                        Err(_) if stop_flag.load(Ordering::Relaxed) => return,
                        Err(err) => {
                            let err = match pin.as_deref() {
                                Some(pin) => pin.open_error(err),
                                None => err,
                            };
                            warn!("background thread: reconnect attempt {attempt} failed: {err}");
                            last_error = Some(err);
                        }
                    }
                }
                // A fresh stream restarts tick scheduling from the
                // post-reconnect instant.
                stream = new_stream(&mut dmm, tick, simulated, &stop_flag, &wake);
                protocol_errors = 0;
                // The dial may have moved while the link was down.
                last_keys = Default::default();
            }
        }
    }
}

/// Block until the UI stops the thread: its stop flag, or its control
/// channel hung up.
fn wait_to_be_stopped(ctrl_rx: &mpsc::Receiver<ThreadControl>, stop_flag: &AtomicBool) {
    while !stop_flag.load(Ordering::Relaxed) {
        if let Err(mpsc::RecvTimeoutError::Disconnected) = ctrl_rx.recv_timeout(PAUSE_POLL_INTERVAL)
        {
            return;
        }
    }
}

/// The tick a stream over `dmm` runs at for an interval of `tick`: floored
/// for a simulated meter that answers at once. Session time on a mock, which
/// is what lets a preseed burst hand out tick-spaced history without waiting
/// for it.
fn session_tick<T: Transport>(dmm: &dmm_lib::Dmm<T>, tick: Duration, simulated: bool) -> Duration {
    if simulated {
        dmm_lib::mock::simulated_tick(dmm.delivery(), tick)
    } else {
        tick
    }
}

/// A stream over `dmm` whose pacing sleep observes the stop request and the
/// wake too.
///
/// Without the stop a 2 s interval keeps the USB handle open for the rest of
/// the tick (plus the read timeout) after the user clicks Disconnect, while
/// the UI already shows Disconnected and offers Connect again. Without the
/// wake a command, Pause or a new interval waits for the next reading. Every
/// stream the thread builds, the first and each one after a reconnect, goes
/// through here.
fn new_stream<'a, T: Transport>(
    dmm: &'a mut dmm_lib::Dmm<T>,
    tick: Duration,
    simulated: bool,
    stop_flag: &Arc<AtomicBool>,
    wake: &Arc<AtomicBool>,
) -> MeasurementStream<'a, T> {
    let tick = session_tick(dmm, tick, simulated);
    let stop = Arc::clone(stop_flag);
    let wake = Arc::clone(wake);
    MeasurementStream::new(dmm, tick)
        .with_cancel(move || stop.load(Ordering::Relaxed))
        .with_wake(move || wake.load(Ordering::SeqCst))
}

/// Run [`run_device_thread`] on a thread of its own, named `acquisition`,
/// turning a panic in it — or a thread the system refused to start — into
/// an error message for the UI rather than a silently dead channel.
pub(super) fn spawn_acquisition<T, F>(open_fn: F, thread_ctx: ThreadContext)
where
    T: Transport + Send + 'static,
    F: Fn(Option<&ReopenPin>) -> dmm_lib::error::Result<(dmm_lib::Dmm<T>, Option<Detected>)>
        + Send
        + 'static,
{
    let failed_tx = thread_ctx.msg_tx.clone();
    let failed_ctx = thread_ctx.ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("acquisition".to_owned())
        .spawn(move || {
            let panic_tx = thread_ctx.msg_tx.clone();
            let panic_ctx = thread_ctx.ctx.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_device_thread(open_fn, thread_ctx);
            }));
            if let Err(panic) = result {
                handle_thread_panic(panic, &panic_tx, &panic_ctx);
            }
        });
    if let Err(e) = spawned {
        // Logged where it is received, as a failed open is.
        let _ = failed_tx.send(DmmMessage::Internal(super::task::spawn_refused(&e)));
        failed_ctx.request_repaint();
    }
}

/// A caught panic's message, for the log and the user.
pub(super) fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = panic.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = panic.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn handle_thread_panic(
    panic: Box<dyn std::any::Any + Send>,
    tx: &mpsc::Sender<DmmMessage>,
    ctx: &egui::Context,
) {
    let msg = panic_text(panic.as_ref());
    error!("background thread panicked: {msg}");
    let _ = tx.send(DmmMessage::Internal(msg));
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::MeasuredValue;

    #[test]
    fn no_messages_keeps_running() {
        let (_tx, rx) = mpsc::channel::<ThreadControl>();
        let mut paused = false;
        let mut tick = Duration::ZERO;
        assert!(handle_control(&rx, &mut paused, &mut tick));
        assert!(!paused);
    }

    /// The UI dropping its sender (Disconnect, a panic on the UI thread, or
    /// a reconnect that replaced the channel) has to end the thread —
    /// otherwise it keeps the USB handle and polls forever.
    #[test]
    fn hung_up_channel_ends_the_loop() {
        let (tx, rx) = mpsc::channel::<ThreadControl>();
        drop(tx);
        let mut paused = false;
        let mut tick = Duration::ZERO;
        assert!(!handle_control(&rx, &mut paused, &mut tick));
    }

    /// A Sample interval picked while connected reaches the thread, clamped
    /// as the one it started with is.
    #[test]
    fn an_interval_picked_while_connected_is_applied() {
        let (tx, rx) = mpsc::channel();
        let mut paused = false;
        let mut tick = Duration::ZERO;
        tx.send(ThreadControl::SetInterval(1000)).unwrap();
        assert!(handle_control(&rx, &mut paused, &mut tick));
        assert_eq!(tick, Duration::from_secs(1));
        tx.send(ThreadControl::SetInterval(u32::MAX)).unwrap();
        assert!(handle_control(&rx, &mut paused, &mut tick));
        assert_eq!(
            tick,
            Duration::from_millis(u64::from(MAX_SAMPLE_INTERVAL_MS))
        );
    }

    #[test]
    fn pause_is_recorded_and_resume_returns_immediately() {
        let (tx, rx) = mpsc::channel();
        let mut paused = false;
        let mut tick = Duration::ZERO;

        tx.send(ThreadControl::SetPaused(true)).unwrap();
        // Queue the resume too, so the paused branch has a message waiting
        // and the test doesn't sit through the poll interval.
        tx.send(ThreadControl::SetPaused(false)).unwrap();
        assert!(handle_control(&rx, &mut paused, &mut tick));
        assert!(!paused, "resume must clear the pause");
    }

    /// While paused the thread waits rather than spinning, but it still has
    /// to notice the UI hanging up.
    #[test]
    fn hung_up_channel_ends_the_loop_while_paused() {
        let (tx, rx) = mpsc::channel::<ThreadControl>();
        drop(tx);
        let mut paused = true;
        let mut tick = Duration::ZERO;
        assert!(!handle_control(&rx, &mut paused, &mut tick));
    }

    fn reading(mode_raw: u16, mode: &'static str) -> Measurement {
        Measurement {
            mode: mode.into(),
            mode_raw,
            ..Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default())
        }
    }

    /// A reading on a given rung, auto-ranging or not.
    fn ranged(range_raw: u8, auto_range: bool) -> Measurement {
        Measurement {
            range_raw,
            ..Measurement::test_fixture(
                MeasuredValue::Normal(1.0),
                "V",
                StatusFlags {
                    auto_range,
                    ..StatusFlags::default()
                },
            )
        }
    }

    /// The re-list has to survive being run per sample: an unchanged mode must
    /// not keep rebuilding and resending the list.
    #[test]
    fn mode_choices_are_listed_once_per_mode() {
        let m = reading(0x0A, "Temperature");
        assert!(
            choices_stale(None, Setting::Mode, &m),
            "first reading must list"
        );
        let key = ChoiceKey::of(Setting::Mode, &m);
        assert!(!choices_stale(Some(&key), Setting::Mode, &m));
    }

    /// The mock cycles Temp / Temp dual / Temp diff under one mode word, and
    /// the live entry moves with each. Keying on the word alone left the
    /// dropdown marking a mode the meter had already left.
    #[test]
    fn mode_choices_are_relisted_when_only_the_mode_text_changes() {
        let key = ChoiceKey::Mode(0x0A, Cow::Borrowed("Temperature"));
        assert!(choices_stale(
            Some(&key),
            Setting::Mode,
            &reading(0x0A, "Temperature (dual)")
        ));
    }

    #[test]
    fn mode_choices_are_relisted_when_the_mode_word_changes() {
        let key = ChoiceKey::Mode(0x0A, Cow::Borrowed("Temperature"));
        assert!(choices_stale(
            Some(&key),
            Setting::Mode,
            &reading(0x00, "Temperature")
        ));
    }

    /// Stepping the meter to another rung moves the mark in the range list,
    /// so the list has to be re-sent — while an unchanged rung must not
    /// re-send it once per sample.
    #[test]
    fn range_choices_are_relisted_when_the_rung_changes() {
        let m = ranged(2, false);
        let key = ChoiceKey::of(Setting::Range, &m);
        assert!(!choices_stale(Some(&key), Setting::Range, &m));
        assert!(choices_stale(Some(&key), Setting::Range, &ranged(3, false)));
    }

    /// Leaving auto-range moves the mark from `Auto` to the rung the meter
    /// was already on, so the rung alone cannot key the list.
    #[test]
    fn range_choices_are_relisted_when_auto_range_changes() {
        let key = ChoiceKey::of(Setting::Range, &ranged(2, true));
        assert!(choices_stale(Some(&key), Setting::Range, &ranged(2, false)));
    }

    /// A mode change re-lists the ranges too: the ladder belongs to the mode.
    #[test]
    fn range_choices_are_relisted_when_the_mode_changes() {
        let key = ChoiceKey::of(Setting::Range, &ranged(2, true));
        let mut moved = ranged(2, true);
        moved.mode_raw = 0x0B;
        assert!(choices_stale(Some(&key), Setting::Range, &moved));
    }

    /// Collect the settings a batch of messages listed, with the id of the
    /// entry each list marked live.
    fn listed(rx: &mpsc::Receiver<DmmMessage>) -> Vec<(Setting, Option<u16>)> {
        rx.try_iter()
            .filter_map(|msg| match msg {
                DmmMessage::Choices(setting, choices) => {
                    Some((setting, choices.iter().find(|c| c.current).map(|c| c.id)))
                }
                _ => None,
            })
            .collect()
    }

    /// The first reading lists both settings; an unchanged one lists nothing;
    /// a rung change lists the ranges again, with the new rung marked.
    #[test]
    fn a_rung_change_sends_a_fresh_range_list() {
        let mut dmm = dmm_lib::mock::open_mock_mode(dmm_lib::mock::MockMode::DcV).unwrap();
        let (tx, rx) = mpsc::channel();
        let mut keys: ListedKeys = Default::default();

        let m = dmm.request_measurement().unwrap();
        send_stale_choices(&dmm, &m, &mut keys, &tx);
        // The mock's DC V position is in no mode group, so its mode list is
        // empty and marks nothing; its range list is the ladder, on `Auto`.
        assert_eq!(
            listed(&rx),
            vec![(Setting::Mode, None), (Setting::Range, Some(0))],
            "the first reading lists both settings"
        );

        send_stale_choices(&dmm, &m, &mut keys, &tx);
        assert!(listed(&rx).is_empty(), "an unchanged reading lists nothing");

        dmm.select(Setting::Range, 2).unwrap();
        let m = dmm.request_measurement().unwrap();
        send_stale_choices(&dmm, &m, &mut keys, &tx);
        assert_eq!(listed(&rx), vec![(Setting::Range, Some(2))]);
    }

    /// A successful switch re-lists that setting alone, even where the
    /// reading it is keyed on has not moved — which entry is live has.
    #[test]
    fn a_successful_select_forces_that_settings_re_list() {
        let mut dmm = dmm_lib::mock::open_mock_mode(dmm_lib::mock::MockMode::DcV).unwrap();
        let (tx, rx) = mpsc::channel();
        let mut keys: ListedKeys = Default::default();
        let m = dmm.request_measurement().unwrap();
        send_stale_choices(&dmm, &m, &mut keys, &tx);
        let _ = listed(&rx);

        invalidate(&mut keys, Setting::Range);
        send_stale_choices(&dmm, &m, &mut keys, &tx);
        assert_eq!(listed(&rx), vec![(Setting::Range, Some(0))]);
    }

    /// A setting the thread does not list must not disturb the keys of the
    /// ones it does.
    #[test]
    fn invalidating_an_unlisted_setting_changes_nothing() {
        let m = ranged(2, true);
        let mut keys: ListedKeys = [
            Some(ChoiceKey::of(Setting::Mode, &m)),
            Some(ChoiceKey::of(Setting::Range, &m)),
        ];
        invalidate(&mut keys, Setting::Hold);
        assert!(keys.iter().all(Option::is_some));
    }

    /// A paused thread with nothing to do returns to the caller so queued
    /// device commands still get sent, and stays paused.
    #[test]
    fn paused_thread_wakes_periodically_and_stays_paused() {
        let (_tx, rx) = mpsc::channel::<ThreadControl>();
        let mut paused = true;
        let mut tick = Duration::ZERO;
        let start = std::time::Instant::now();
        assert!(handle_control(&rx, &mut paused, &mut tick));
        assert!(paused);
        assert!(
            start.elapsed() >= PAUSE_POLL_INTERVAL,
            "must wait rather than spin"
        );
    }

    /// A stop request cuts the pacing sleep short, on the first stream and on
    /// every one rebuilt after a reconnect: a reconnect used to rebuild it
    /// without the check, so Disconnect then waited out the sample interval.
    #[test]
    fn a_stream_stops_pacing_when_the_flag_is_set() {
        let clock = dmm_lib::Clock::manual();
        let mock = dmm_lib::protocol::registry::find_device("mock").expect("registry");
        let mut dmm = dmm_lib::mock::open_simulated(mock, None, clock.clone()).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let tick = Duration::from_secs(10);
        let mut stream = new_stream(&mut dmm, tick, false, &stop, &Arc::default());
        stream.tick().unwrap(); // the first tick fires immediately
        stop.store(true, Ordering::Relaxed);
        let start = clock.now();
        stream.tick().unwrap();
        let waited = clock.now().saturating_duration_since(start);
        assert!(waited < tick, "waited out the interval: {waited:?}");
    }

    /// The next message `rx` brings that `pick` takes, within `within`.
    fn next_of<T>(
        rx: &mpsc::Receiver<DmmMessage>,
        within: Duration,
        mut pick: impl FnMut(DmmMessage) -> Option<T>,
    ) -> Option<T> {
        let deadline = std::time::Instant::now() + within;
        loop {
            let left = deadline.checked_duration_since(std::time::Instant::now())?;
            match rx.recv_timeout(left) {
                Ok(msg) => {
                    if let Some(found) = pick(msg) {
                        return Some(found);
                    }
                }
                // The thread has ended: nothing more will come.
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// A command and a new interval sent through the worker reach a meter at
    /// the longest Sample interval at once, not when the next reading is due.
    #[test]
    fn commands_and_control_do_not_wait_out_the_interval() {
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        thread_ctx.sample_interval_ms = MAX_SAMPLE_INTERVAL_MS;
        let worker = super::super::Worker {
            rx: msg_rx,
            ctrl_tx,
            stop_flag: Arc::clone(&thread_ctx.stop_flag),
            cmd_tx,
            wake: Arc::clone(&thread_ctx.wake),
            frame_asked: Arc::clone(&thread_ctx.frame_asked),
        };
        // On real time: a manual clock would pass the interval at once.
        let open_fn = |_: Option<&ReopenPin>| {
            let mock = dmm_lib::protocol::registry::find_device("mock").expect("registry");
            dmm_lib::mock::open_simulated(mock, None, dmm_lib::Clock::real()).map(|d| (d, None))
        };
        let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));
        let reading = |m| matches!(m, DmmMessage::Measurement(_)).then_some(());
        let bound = Duration::from_secs(20);
        next_of(&worker.rx, bound, reading).expect("the first reading, at once");

        // Each bound is a third of the interval it must beat.
        worker.command(RemoteCommand::Named("no-such-key"));
        next_of(&worker.rx, bound, |m| {
            matches!(m, DmmMessage::CommandFailed { .. }).then_some(())
        })
        .expect("the command is tried before the next reading is due");
        worker.control(ThreadControl::SetInterval(1000));
        next_of(&worker.rx, bound, reading).expect("the new interval starts at once");

        drop(worker.stop());
        thread.join().unwrap();
    }

    /// A link that drops on the first read, counting how many are open.
    struct Dropout {
        live: Arc<std::sync::atomic::AtomicUsize>,
        link: Option<Link>,
        selector: Option<&'static str>,
        serial: Option<&'static str>,
    }

    impl Dropout {
        fn open(live: &Arc<std::sync::atomic::AtomicUsize>) -> Self {
            live.fetch_add(1, Ordering::SeqCst);
            Self {
                live: Arc::clone(live),
                link: None,
                selector: None,
                serial: None,
            }
        }

        /// On `link`, with the address or serial it reopens by.
        fn on(
            live: &Arc<std::sync::atomic::AtomicUsize>,
            link: Link,
            selector: Option<&'static str>,
            serial: Option<&'static str>,
        ) -> Self {
            let mut dropout = Self::open(live);
            dropout.link = Some(link);
            dropout.selector = selector;
            dropout.serial = serial;
            dropout
        }
    }

    impl Drop for Dropout {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl Transport for Dropout {
        fn link(&self) -> Option<Link> {
            self.link
        }

        fn write(&self, _data: &[u8]) -> dmm_lib::error::Result<()> {
            Ok(())
        }
        fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> dmm_lib::error::Result<usize> {
            Err(dmm_lib::error::Error::LinkLost)
        }
        fn bluetooth_selector(&self) -> Option<&str> {
            self.selector
        }

        fn cable_serial(&self) -> Option<&str> {
            self.serial
        }
    }

    fn thread_context(
        msg_tx: mpsc::Sender<DmmMessage>,
        ctrl_rx: mpsc::Receiver<ThreadControl>,
        cmd_rx: mpsc::Receiver<RemoteCommand>,
    ) -> ThreadContext {
        ThreadContext {
            msg_tx,
            ctrl_rx,
            cmd_rx,
            ctx: crate::app::styled_context(),
            selected: None,
            query_name: false,
            sample_interval_ms: 10,
            simulated: false,
            reconnect_interval: Duration::from_millis(10),
            reconnect_limit: RECONNECT_LIMIT,
            stop_flag: Arc::new(AtomicBool::new(false)),
            wake: Arc::default(),
            frame_asked: Arc::default(),
            reopen: None,
            after: None,
        }
    }

    /// The acquisition thread carries its name, for a debugger and a panic
    /// message.
    #[test]
    fn the_acquisition_thread_is_named() {
        let (msg_tx, _msg_rx) = mpsc::channel();
        let (_ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        type Opened = dmm_lib::error::Result<(dmm_lib::Dmm<Box<dyn Transport>>, Option<Detected>)>;
        let (name_tx, name_rx) = mpsc::channel();
        spawn_acquisition(
            move |_: Option<&ReopenPin>| -> Opened {
                let _ = name_tx.send(std::thread::current().name().map(str::to_owned));
                Err(dmm_lib::error::Error::Cancelled)
            },
            thread_context(msg_tx, ctrl_rx, cmd_rx),
        );
        let name = name_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the open runs");
        assert_eq!(name.as_deref(), Some("acquisition"));
    }

    /// A command queued while the link was down is dropped once it is back:
    /// it names a dial position, or a model, the reopened link may not have.
    /// Sent, this one would come back refused.
    #[test]
    fn a_command_queued_across_a_reconnect_is_dropped() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let open_live = Arc::clone(&live);
        let open_fn = move |_: Option<&ReopenPin>| match opens.fetch_add(1, Ordering::SeqCst) {
            0 => dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)())
                .map(|d| (d, None)),
            1 => {
                // Pressed while the thread is retrying the link.
                let _ = cmd_tx.send(RemoteCommand::Named("no-such-command"));
                dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)())
                    .map(|d| (d, None))
            }
            _ => {
                let _ = done_tx.send(());
                Err(dmm_lib::error::Error::Timeout)
            }
        };
        let thread = std::thread::spawn(move || {
            run_device_thread(open_fn, thread_context(msg_tx, ctrl_rx, cmd_rx))
        });
        done_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the thread reconnects twice");
        drop(ctrl_tx);
        thread.join().unwrap();
        assert!(
            !msg_rx
                .try_iter()
                .any(|m| matches!(m, DmmMessage::CommandFailed { .. })),
            "the queued command reached the reopened link"
        );
    }

    /// A Bluetooth transport disconnects its peripheral when dropped, so a
    /// reconnect that opened the new link before dropping the old one cut
    /// the link it had just brought up. The old one has to be gone by the
    /// time the opener runs again.
    #[test]
    fn a_reconnect_releases_the_old_link_before_opening_a_new_one() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (seen_tx, seen_rx) = mpsc::channel();
        let (msg_tx, _msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let open_live = Arc::clone(&live);
        let open_fn = move |_: Option<&ReopenPin>| {
            if opens.fetch_add(1, Ordering::SeqCst) > 0 {
                let _ = seen_tx.send(open_live.load(Ordering::SeqCst));
                return Err(dmm_lib::error::Error::Timeout);
            }
            dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)()).map(|d| (d, None))
        };
        let thread = std::thread::spawn(move || {
            run_device_thread(open_fn, thread_context(msg_tx, ctrl_rx, cmd_rx))
        });
        let open_at_reopen = seen_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the thread reconnects");
        drop(ctrl_tx);
        thread.join().unwrap();
        assert_eq!(open_at_reopen, 0, "the old link was still open");
    }

    /// The reconnect wait records a pause and a new interval, runs to its
    /// deadline all the same, and ends at once when the UI hangs up.
    #[test]
    fn the_reconnect_wait_records_control_and_ends_on_a_hang_up() {
        let interval = Duration::from_millis(50);
        let (tx, rx) = mpsc::channel();
        tx.send(ThreadControl::SetPaused(true)).unwrap();
        tx.send(ThreadControl::SetInterval(2000)).unwrap();
        let (mut paused, mut tick) = (false, Duration::ZERO);
        let start = Instant::now();
        assert!(wait_to_reconnect(&rx, interval, &mut paused, &mut tick));
        assert!(start.elapsed() >= interval);
        assert!(paused);
        assert_eq!(tick, Duration::from_millis(2000));

        drop(tx);
        assert!(!wait_to_reconnect(
            &rx,
            Duration::from_secs(60),
            &mut paused,
            &mut tick
        ));
    }

    /// A Pause clicked while reconnecting is recorded without cutting the
    /// wait short: each click used to start an attempt at once.
    #[test]
    fn control_messages_leave_the_reconnect_wait_whole() {
        let interval = Duration::from_millis(200);
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (opened_tx, opened_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let open_fn = move |_: Option<&ReopenPin>| {
            if opens.fetch_add(1, Ordering::SeqCst) > 0 {
                // Stamped here, as the attempt starts, so load on the test
                // thread can't make two look closer than they were.
                let _ = opened_tx.send(Instant::now());
                return Err(dmm_lib::error::Error::Timeout);
            }
            dmm_lib::Dmm::new(Dropout::open(&live), (entry.new_protocol)()).map(|d| (d, None))
        };
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        thread_ctx.reconnect_interval = interval;
        let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));
        let mut attempts = Vec::new();
        while attempts.len() < 3 {
            // Each Reconnecting goes out just before the wait.
            let waiting = next_of(&msg_rx, Duration::from_secs(10), |m| {
                matches!(m, DmmMessage::Reconnecting { .. }).then_some(())
            });
            waiting.expect("the thread reconnects");
            for paused in [true, false, true] {
                ctrl_tx.send(ThreadControl::SetPaused(paused)).unwrap();
            }
            attempts.push(
                opened_rx
                    .recv_timeout(Duration::from_secs(10))
                    .expect("an attempt follows the wait"),
            );
        }
        drop(ctrl_tx);
        thread.join().unwrap();
        for pair in attempts.windows(2) {
            let gap = pair[1].saturating_duration_since(pair[0]);
            assert!(gap >= interval, "attempts {gap:?} apart");
        }
    }

    /// The same across threads: a thread stopped mid-open (Disconnect, Cancel
    /// or Stop retrying during a slow Bluetooth connect) drops its link
    /// straight after that open, without reporting it, so the next Connect's
    /// thread opens only after.
    #[test]
    fn a_new_thread_opens_after_the_stopped_one_lets_go() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let (first_tx, first_rx) = mpsc::channel();
        let (first_ctrl_tx, first_ctrl_rx) = mpsc::channel();
        let (_first_cmd_tx, first_cmd_rx) = mpsc::channel();
        let first_ctx = thread_context(first_tx, first_ctrl_rx, first_cmd_rx);
        let first_stop = Arc::clone(&first_ctx.stop_flag);
        let first_live = Arc::clone(&live);
        let gate = std::sync::Mutex::new(gate_rx);
        let (opening_tx, opening_rx) = mpsc::channel();
        let first = std::thread::spawn(move || {
            run_device_thread(
                move |_| {
                    let _ = opening_tx.send(());
                    let _ = gate.lock().unwrap().recv();
                    dmm_lib::Dmm::new(Dropout::open(&first_live), (entry.new_protocol)())
                        .map(|d| (d, None))
                },
                first_ctx,
            )
        });
        // Stopped while its open blocks, as Disconnect does.
        opening_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the first thread opens");
        first_stop.store(true, Ordering::Relaxed);
        drop(first_ctrl_tx);

        let (seen_tx, seen_rx) = mpsc::channel();
        let (second_tx, _second_rx) = mpsc::channel();
        let (second_ctrl_tx, second_ctrl_rx) = mpsc::channel();
        let (_second_cmd_tx, second_cmd_rx) = mpsc::channel();
        let mut second_ctx = thread_context(second_tx, second_ctrl_rx, second_cmd_rx);
        second_ctx.after = Some(first_rx);
        let second_live = Arc::clone(&live);
        let second = std::thread::spawn(move || {
            run_device_thread(
                move |_| {
                    let _ = seen_tx.send(second_live.load(Ordering::SeqCst));
                    Err::<(dmm_lib::Dmm<Dropout>, _), _>(dmm_lib::error::Error::Timeout)
                },
                second_ctx,
            )
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            seen_rx.try_recv().is_err(),
            "opened while the first was opening"
        );
        gate_tx.send(()).unwrap();
        let open_at_second = seen_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the second thread opens");
        first.join().unwrap();
        drop(second_ctrl_tx);
        second.join().unwrap();
        assert_eq!(open_at_second, 0, "the first thread's link was still open");
    }

    /// A thread stopped while its open ran drops the link it got without
    /// asking the meter's name (which beeps) or reporting `Connected`.
    #[test]
    fn a_thread_stopped_mid_open_drops_the_link_unreported() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let (msg_tx, msg_rx) = mpsc::channel();
        let (_ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        thread_ctx.query_name = true;
        let stop = Arc::clone(&thread_ctx.stop_flag);
        let open_live = Arc::clone(&live);
        run_device_thread(
            move |_| {
                stop.store(true, Ordering::Relaxed);
                dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)())
                    .map(|d| (d, None))
            },
            thread_ctx,
        );
        assert!(
            !msg_rx
                .try_iter()
                .any(|m| matches!(m, DmmMessage::Connected(_))),
            "reported a session that was stopped"
        );
        assert_eq!(live.load(Ordering::SeqCst), 0, "the link stayed open");
    }

    /// Stopped while a reconnect's open brings a link up, the thread drops
    /// it unreported, as it does the first open's.
    #[test]
    fn a_thread_stopped_mid_reopen_drops_the_link_unreported() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let (msg_tx, msg_rx) = mpsc::channel();
        let (_ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        // Bounds a thread that would go on past the stop.
        thread_ctx.reconnect_limit = Duration::from_secs(2);
        let stop = Arc::clone(&thread_ctx.stop_flag);
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let open_live = Arc::clone(&live);
        run_device_thread(
            move |_| {
                if opens.fetch_add(1, Ordering::SeqCst) == 1 {
                    stop.store(true, Ordering::Relaxed);
                }
                // Each link drops at its first read.
                dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)())
                    .map(|d| (d, None))
            },
            thread_ctx,
        );
        let connected = msg_rx
            .try_iter()
            .filter(|m| matches!(m, DmmMessage::Connected(_)))
            .count();
        assert_eq!(connected, 1, "the reopened link was reported");
        assert_eq!(live.load(Ordering::SeqCst), 0, "the link stayed open");
    }

    /// A reconnect's open called off by the stop flag ends the thread there,
    /// with no further attempt.
    #[test]
    fn a_reopen_called_off_ends_the_reconnect() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let (msg_tx, msg_rx) = mpsc::channel();
        let (_ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        thread_ctx.reconnect_limit = Duration::from_millis(500);
        let stop = Arc::clone(&thread_ctx.stop_flag);
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let open_live = Arc::clone(&live);
        run_device_thread(
            move |_| {
                if opens.fetch_add(1, Ordering::SeqCst) == 0 {
                    return dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)())
                        .map(|d| (d, None));
                }
                stop.store(true, Ordering::Relaxed);
                Err(dmm_lib::error::Error::Cancelled)
            },
            thread_ctx,
        );
        let attempts: Vec<u32> = msg_rx
            .try_iter()
            .filter_map(|m| match m {
                DmmMessage::Reconnecting { attempt, .. } => Some(attempt),
                _ => None,
            })
            .collect();
        assert_eq!(attempts, [1], "an attempt after the stop");
    }

    /// A frame that won't read keeps the link: reported at the first, then
    /// at every 20th, never as a lost link.
    #[test]
    fn corrupt_frames_are_reported_sparingly_and_keep_the_link() {
        let mut text =
            dmm_lib::replay::header("ut61eplus", "2026-09-16T10:22:31+02:00", None, None);
        for i in 0..40 {
            let offset = Duration::from_millis(i * 10);
            text.push_str(&dmm_lib::replay::sample_line(
                offset,
                &[0x02, 0x30, 0x20],
                false,
            ));
        }
        let replay = dmm_lib::replay::Replay::parse(&text).expect("a valid replay");
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        thread_ctx.sample_interval_ms = 0;
        let thread = std::thread::spawn(move || {
            run_device_thread(
                move |_| replay.open(dmm_lib::Clock::manual()).map(|dmm| (dmm, None)),
                thread_ctx,
            )
        });
        let mut seen = Vec::new();
        let ended = next_of(&msg_rx, Duration::from_secs(10), |m| {
            let kind = match m {
                DmmMessage::Ended => return Some(()),
                DmmMessage::Connected(_) => "connected",
                DmmMessage::BadFrame(_) => "bad frame",
                DmmMessage::Disconnected(_) => "disconnected",
                _ => "other",
            };
            seen.push(kind);
            None
        });
        drop(ctrl_tx);
        thread.join().unwrap();
        assert!(ended.is_some(), "the recording did not end: {seen:?}");
        assert_eq!(seen, ["connected", "bad frame", "bad frame", "bad frame"]);
    }

    /// An open the stop flag called off is the thread being stopped, not a
    /// failure: nothing reaches the UI as an error.
    #[test]
    fn an_open_called_off_is_not_reported() {
        let (msg_tx, msg_rx) = mpsc::channel();
        let (_ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        let stop = Arc::clone(&thread_ctx.stop_flag);
        run_device_thread(
            move |_| -> dmm_lib::error::Result<(dmm_lib::Dmm<Dropout>, Option<Detected>)> {
                stop.store(true, Ordering::Relaxed);
                Err(dmm_lib::error::Error::Cancelled)
            },
            thread_ctx,
        );
        assert!(
            !msg_rx
                .try_iter()
                .any(|m| matches!(m, DmmMessage::Failed(..) | DmmMessage::BadFrame(_))),
            "reported an open it stopped itself"
        );
    }

    /// A replay's session names the link its file was recorded over: the
    /// playback has no cable or radio of its own, and the status line and a
    /// re-export both take the link from `Connected`.
    #[test]
    fn a_replay_connects_on_its_recorded_link() {
        let mut text = dmm_lib::replay::header(
            "ut61eplus",
            "2026-09-16T10:22:31+02:00",
            Some("UT61E+"),
            Some(Link::Bluetooth),
        );
        let dcv = [
            0x02, 0x31, 0x20, 0x20, 0x34, 0x2E, 0x30, 0x30, 0x30, 0x00, 0x08, 0x30, 0x30, 0x30,
        ];
        text.push_str(&dmm_lib::replay::sample_line(Duration::ZERO, &dcv, false));
        let replay = dmm_lib::replay::Replay::parse(&text).expect("a valid replay");
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            run_device_thread(
                move |_| replay.open(dmm_lib::Clock::manual()).map(|dmm| (dmm, None)),
                thread_context(msg_tx, ctrl_rx, cmd_rx),
            )
        });
        let first = msg_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the replay connects");
        drop(ctrl_tx);
        thread.join().unwrap();
        let DmmMessage::Connected(meter) = first else {
            panic!("the replay did not connect");
        };
        assert_eq!(meter.link, Some(Link::Bluetooth), "its recorded link");
        // Named from the file, though the context doesn't ask the meter.
        assert_eq!(meter.name.as_deref(), Some("UT61E+"));
    }

    /// A lost Bluetooth link is reopened at its own adapter's address, with
    /// no scan for others. That open fails with a Bluetooth error while the
    /// adapter is off — a Configuration kind, which must still be retried
    /// and shown as reconnecting rather than end the session in an error.
    #[test]
    fn a_lost_bluetooth_link_is_retried_at_its_address() {
        const ADDRESS: &str = "12:34:56:78:9A:BC";
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (seen_tx, seen_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let timeout = || {
            dmm_lib::error::Error::Bluetooth(dmm_lib::error::BluetoothIssue::Stack(
                "connection timed out".to_string(),
            ))
        };
        assert_eq!(timeout().kind(), ErrorKind::Configuration);
        let open_fn = move |pin: Option<&ReopenPin>| {
            if opens.fetch_add(1, Ordering::SeqCst) > 0 {
                let adapter = pin.and_then(|pin| pin.options(None).adapter.map(str::to_owned));
                let _ = seen_tx.send(adapter);
                return Err(timeout());
            }
            let link = Dropout::on(&live, Link::Bluetooth, Some(ADDRESS), None);
            dmm_lib::Dmm::new(link, (entry.new_protocol)()).map(|d| (d, None))
        };
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        thread_ctx.reopen = Some(reopen_source(Some(entry), || {
            panic!("nothing to count over Bluetooth")
        }));
        let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));
        let reopens: Vec<Option<String>> = (0..2)
            .map(|_| {
                seen_rx
                    .recv_timeout(Duration::from_secs(10))
                    .expect("the thread keeps reconnecting")
            })
            .collect();
        drop(ctrl_tx);
        thread.join().unwrap();
        assert_eq!(
            reopens,
            [Some(ADDRESS.to_string()), Some(ADDRESS.to_string())]
        );
        let messages: Vec<DmmMessage> = msg_rx.try_iter().collect();
        assert!(
            !messages
                .iter()
                .any(|m| matches!(m, DmmMessage::Failed(..) | DmmMessage::BadFrame(_))),
            "a failed reconnect ended in an error notice"
        );
        assert!(messages.iter().any(|m| matches!(
            m,
            DmmMessage::Reconnecting {
                attempt: 2,
                last_error: Some(_),
                waiting_for_own_cable: false,
            }
        )));
    }

    /// A link that stays down past the limit ends the thread, with what the
    /// last attempt found, rather than retrying for as long as the app runs.
    #[test]
    fn a_link_down_past_the_limit_ends_the_thread() {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (msg_tx, msg_rx) = mpsc::channel();
        let (_ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
        let open_fn = move |_: Option<&ReopenPin>| {
            if opens.fetch_add(1, Ordering::SeqCst) > 0 {
                return Err(dmm_lib::error::Error::Timeout);
            }
            dmm_lib::Dmm::new(Dropout::open(&live), (entry.new_protocol)()).map(|d| (d, None))
        };
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        // Room for a second attempt on a slow timer.
        thread_ctx.reconnect_limit = Duration::from_millis(300);
        // Ends on its own: the UI's channels stay open.
        std::thread::spawn(move || run_device_thread(open_fn, thread_ctx))
            .join()
            .unwrap();
        let messages: Vec<DmmMessage> = msg_rx.try_iter().collect();
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, DmmMessage::Reconnecting { attempt: 2, .. })),
            "it retried before the limit"
        );
        assert!(matches!(
            messages.last(),
            Some(DmmMessage::GaveUp(Some(dmm_lib::error::Error::Timeout)))
        ));
    }

    /// A reopen source with no flag on a machine where `listed` is plugged in.
    fn reopen_source(
        device: Option<&'static registry::SelectableDevice>,
        listed: impl Fn() -> Vec<dmm_lib::DeviceInfo> + Send + 'static,
    ) -> ReopenSource {
        ReopenSource {
            device,
            adapter: None,
            bluetooth: true,
            listed: Box::new(listed),
        }
    }

    fn cable(path: &str, serial: Option<&str>) -> dmm_lib::DeviceInfo {
        dmm_lib::DeviceInfo {
            path: path.to_owned(),
            product: None,
            serial: serial.map(str::to_owned),
            transport: "CP2110",
            not_heard: false,
        }
    }

    /// A session on a cable whose link drops at the first read. [`run`](Self::run).
    struct Session {
        serial: Option<&'static str>,
        adapter: Option<&'static str>,
        /// What is plugged in at each look, the first being the first open's;
        /// the last repeats.
        looks: Vec<Vec<dmm_lib::DeviceInfo>>,
        /// The reopens to see before hanging up; with none, the session has to
        /// end by itself.
        reopens: usize,
        /// What reopen `n` does: a link with this serial, or a failure.
        reopened: fn(usize) -> dmm_lib::error::Result<Option<&'static str>>,
    }

    /// What one reopen was asked to open.
    #[derive(Debug, PartialEq)]
    struct Reopened {
        adapter: Option<String>,
        bluetooth: bool,
        /// How many looks at the bus came before it.
        looks: usize,
    }

    impl Session {
        fn on_cable(serial: Option<&'static str>, looks: Vec<Vec<dmm_lib::DeviceInfo>>) -> Self {
            Self {
                serial,
                adapter: None,
                looks,
                reopens: 0,
                reopened: |_| Err(dmm_lib::error::Error::Timeout),
            }
        }

        /// Run it until it refuses or has reopened enough: the reopens and the
        /// messages it sent.
        fn run(self) -> (Vec<Reopened>, Vec<DmmMessage>) {
            let Self {
                serial,
                adapter,
                looks,
                reopens,
                reopened,
            } = self;
            let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (seen_tx, seen_rx) = mpsc::channel();
            let (msg_tx, msg_rx) = mpsc::channel();
            let (ctrl_tx, ctrl_rx) = mpsc::channel();
            let (_cmd_tx, cmd_rx) = mpsc::channel();
            let opens = std::sync::atomic::AtomicUsize::new(0);
            let looked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let entry = registry::find_device("ut61eplus").expect("registry");
            let looked_at_open = Arc::clone(&looked);
            let open_fn = move |pin: Option<&ReopenPin>| {
                let link_serial = match opens.fetch_add(1, Ordering::SeqCst).checked_sub(1) {
                    None => serial,
                    Some(reopen) => {
                        let options = pin.expect("a reopen has a pin").options(None);
                        let _ = seen_tx.send(Reopened {
                            adapter: options.adapter.map(str::to_owned),
                            bluetooth: options.bluetooth,
                            looks: looked_at_open.load(Ordering::SeqCst),
                        });
                        reopened(reopen)?
                    }
                };
                let link = Dropout::on(&live, Link::UsbCable, None, link_serial);
                dmm_lib::Dmm::new(link, (entry.new_protocol)()).map(|d| (d, None))
            };
            let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
            let last = std::sync::Mutex::new(Vec::new());
            let looks = std::sync::Mutex::new(looks.into_iter());
            let mut source = reopen_source(Some(entry), move || {
                looked.fetch_add(1, Ordering::SeqCst);
                let mut last = last.lock().unwrap();
                if let Some(next) = looks.lock().unwrap().next() {
                    *last = next;
                }
                last.clone()
            });
            source.adapter = adapter.map(str::to_owned);
            thread_ctx.reopen = Some(source);
            let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));

            // One deadline: messages keep coming every reconnect interval, so a
            // session that never refuses would outrun a per-message timeout.
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            let left = || {
                deadline
                    .checked_duration_since(std::time::Instant::now())
                    .unwrap_or_default()
            };
            let mut seen = Vec::new();
            while seen.len() < reopens {
                match seen_rx.recv_timeout(left()) {
                    Ok(reopen) => seen.push(reopen),
                    Err(_) => panic!("{} of {reopens} reopens came", seen.len()),
                }
            }
            let mut messages = Vec::new();
            // With no reopen to wait for, the thread ends by itself: hanging up
            // first would stop it before its link dropped.
            while reopens == 0 && refused(&messages).is_none() {
                messages.push(msg_rx.recv_timeout(left()).expect("the session refuses"));
            }
            drop(ctrl_tx);
            thread.join().unwrap();
            seen.extend(seen_rx.try_iter());
            messages.extend(msg_rx.try_iter());
            (seen, messages)
        }
    }

    fn at_open(messages: &[DmmMessage]) -> Option<(SeveralCables, bool)> {
        messages.iter().find_map(|m| match m {
            DmmMessage::CablesAtOpen {
                several,
                reconnects,
            } => Some((*several, *reconnects)),
            _ => None,
        })
    }

    /// The first open says what it found beside it, once, either way: a
    /// reopen isn't a new choice of cable.
    #[test]
    fn the_first_open_says_when_other_cables_were_there_to_take() {
        let two = SeveralCables { count: 2 };
        let nameless = vec![vec![cable("a", None), cable("b", None)]];
        let (_, messages) = Session::on_cable(None, nameless).run();
        assert_eq!(at_open(&messages), Some((two, false)));

        let session = Session {
            reopens: 2,
            reopened: |_| Ok(Some("S1")),
            ..Session::on_cable(
                Some("S1"),
                vec![vec![cable("a", Some("S1")), cable("b", Some("S2"))]],
            )
        };
        let (_, messages) = session.run();
        assert_eq!(at_open(&messages), Some((two, true)));
        let said = messages
            .iter()
            .filter(|m| matches!(m, DmmMessage::CablesAtOpen { .. }))
            .count();
        assert_eq!(said, 1, "said again at a reopen");
    }

    /// One cable, or one the user named, has nothing to say.
    #[test]
    fn a_lone_or_named_cable_says_nothing_at_the_first_open() {
        let session = Session {
            reopens: 1,
            ..Session::on_cable(Some("S1"), vec![vec![cable("a", Some("S1"))]])
        };
        assert_eq!(at_open(&session.run().1), None);
        let session = Session {
            adapter: Some("S1"),
            reopens: 1,
            ..Session::on_cable(
                Some("S1"),
                vec![vec![cable("a", Some("S1")), cable("b", Some("S2"))]],
            )
        };
        assert_eq!(at_open(&session.run().1), None);
    }

    fn refused(messages: &[DmmMessage]) -> Option<SeveralCables> {
        messages.iter().find_map(|m| match m {
            DmmMessage::SeveralCables(several) => Some(*several),
            _ => None,
        })
    }

    /// Two cables that can't be told apart at the first open: the session
    /// ends with its link, with no reopen that could be the other meter.
    #[test]
    fn a_session_opened_beside_a_cable_it_cant_be_told_from_ends_with_its_link() {
        let two = vec![vec![cable("a", None), cable("b", None)]];
        let (reopens, messages) = Session::on_cable(None, two).run();
        assert_eq!(reopens, []);
        assert_eq!(refused(&messages), Some(SeveralCables { count: 2 }));
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, DmmMessage::Disconnected(_))),
            "the link's loss is marked as for any other"
        );
    }

    /// A serial of its own brings the cable back by it, beside any other, and
    /// a cable session stays off the radio.
    #[test]
    fn a_cable_with_a_serial_of_its_own_reopens_by_it_and_off_the_radio() {
        let two = vec![vec![cable("a", Some("S1")), cable("b", Some("S2"))]];
        let session = Session {
            reopens: 2,
            ..Session::on_cable(Some("S1"), two)
        };
        let (reopens, messages) = session.run();
        assert_eq!(reopens[0].adapter.as_deref(), Some("S1"));
        assert!(!reopens[0].bluetooth);
        assert_eq!(refused(&messages), None);
    }

    /// A lone cable with no serial reopens on what's there, off the radio.
    #[test]
    fn a_lone_cable_with_no_serial_reopens_unpinned() {
        let session = Session {
            reopens: 1,
            ..Session::on_cable(None, vec![vec![cable("a", None)]])
        };
        let (reopens, _) = session.run();
        assert_eq!(reopens[0].adapter, None);
        assert!(!reopens[0].bluetooth);
    }

    /// The pin is the first open's for the whole session: the cable a reopen
    /// lands on doesn't choose another.
    #[test]
    fn a_session_keeps_its_pin_across_reopens() {
        let session = Session {
            reopens: 2,
            reopened: |reopen| match reopen {
                0 => Ok(Some("S2")),
                _ => Err(dmm_lib::error::Error::Timeout),
            },
            ..Session::on_cable(None, vec![vec![cable("a", Some("S2"))]])
        };
        let (reopens, messages) = session.run();
        assert_eq!(reopens[0].adapter, None);
        assert_eq!(reopens[1].adapter, None, "chose a pin at the reopen");
        assert_eq!(
            messages
                .iter()
                .filter(|m| matches!(m, DmmMessage::Connected(_)))
                .count(),
            2,
            "the reopen connected"
        );
    }

    /// Its cable out, a pinned session's error reads as the cable being out:
    /// the user named no adapter, and shouldn't be shown a serial for one.
    #[test]
    fn a_pinned_cable_out_is_shown_as_the_cable_being_out() {
        let session = Session {
            reopens: 2,
            reopened: |_| Err(dmm_lib::error::Error::AdapterNotFound("S1".to_owned())),
            ..Session::on_cable(Some("S1"), vec![vec![cable("a", Some("S1"))]])
        };
        let (_, messages) = session.run();
        let shown = messages.iter().find_map(|m| match m {
            DmmMessage::Reconnecting {
                last_error: Some(error),
                ..
            } => Some(error),
            _ => None,
        });
        assert!(
            matches!(shown, Some(dmm_lib::error::Error::NoTransportFound { .. })),
            "{shown:?}"
        );
    }

    /// A second cable found mid-session holds the attempt, with no open that
    /// could take it, and ends the session on the next.
    #[test]
    fn a_second_cable_found_at_the_reopen_ends_the_session_without_opening() {
        let looks = vec![
            vec![cable("a", None)],
            vec![cable("a", None), cable("b", None)],
        ];
        let (reopens, messages) = Session::on_cable(None, looks).run();
        assert_eq!(reopens, []);
        assert_eq!(refused(&messages), Some(SeveralCables { count: 2 }));
    }

    /// A replacement cable isn't opened: the session says it's waiting, and
    /// opens again only when its own is back.
    #[test]
    fn a_replacement_cable_waits_without_opening_it() {
        let looks = vec![
            vec![cable("a", Some("S1"))],
            vec![cable("b", Some("S2"))],
            vec![cable("b", Some("S2"))],
            vec![cable("c", Some("S1")), cable("b", Some("S2"))],
        ];
        let session = Session {
            reopens: 1,
            ..Session::on_cable(Some("S1"), looks)
        };
        let (reopens, messages) = session.run();
        assert_eq!(reopens[0].adapter.as_deref(), Some("S1"));
        assert_eq!(reopens[0].looks, 4, "opened on a look without its cable");
        assert!(messages.iter().any(|m| matches!(
            m,
            DmmMessage::Reconnecting {
                waiting_for_own_cable: true,
                ..
            }
        )));
    }

    /// The user's `--adapter` is taken at its word beside other cables.
    #[test]
    fn a_session_with_an_adapter_setting_is_not_refused() {
        let session = Session {
            adapter: Some("/dev/hidraw3"),
            reopens: 1,
            ..Session::on_cable(None, vec![vec![cable("a", None), cable("b", None)]])
        };
        let (reopens, messages) = session.run();
        assert_eq!(reopens[0].adapter.as_deref(), Some("/dev/hidraw3"));
        assert_eq!(refused(&messages), None);
    }
}
