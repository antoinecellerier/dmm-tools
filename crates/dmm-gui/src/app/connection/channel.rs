//! What passes between the app and the acquisition thread: the control messages
//! and the meter commands sent to the thread, and the messages it sends back,
//! with what a meter that answered said about itself.

use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::registry::{self, SelectableDevice};
use dmm_lib::protocol::{Choice, MeterKeys, Setting, Stability};
use dmm_lib::transport::Link;
use dmm_shared::reopen::SeveralCables;
use std::time::Duration;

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
    /// A lost link stayed down for [`super::thread::RECONNECT_LIMIT`], with the last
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
    /// [`dmm_lib::error::ErrorKind`] and by variant, which a message string can only be
    /// string-matched back into. With the unsupported instruments on USB
    /// ([`dmm_shared::help::unsupported_instruments`]) when it found no meter.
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
