use crate::transport::hid::HidError;
use crate::transport::open::KNOWN_TRANSPORTS;
use crate::transport::usbtmc;
use thiserror::Error;

mod bluetooth;
mod reason;
mod wrong_meter;
pub use bluetooth::{BluetoothIssue, CharacteristicRole};
pub use reason::{Rejected, Sent, Unsupported};
pub use wrong_meter::{FrameRemedy, Unread, WrongMeter};

#[derive(Debug, Error)]
pub enum Error {
    #[error("HID error: {0}")]
    Hid(#[from] HidError),

    #[error("USB error: {0}")]
    Usb(String),

    #[error("invalid response: {message}")]
    InvalidResponse {
        message: String,
        /// Raw bytes that caused the error, for remote debugging.
        raw: Vec<u8>,
    },

    /// The meter on the link is not one the entry it was opened as can
    /// read; the reason says which to choose. A response the entry cannot
    /// parse, as [`Error::InvalidResponse`] is, and worded as one.
    #[error("invalid response: {reason}")]
    WrongMeter {
        reason: WrongMeter,
        /// Raw bytes that showed it, for remote debugging.
        raw: Vec<u8>,
    },

    #[error("checksum mismatch: expected {expected:#06x}, got {actual:#06x}")]
    ChecksumMismatch { expected: u16, actual: u16 },

    #[error("timeout waiting for response")]
    Timeout,

    /// A command the meter, the link or the dial position cannot carry out,
    /// refused before anything is sent.
    #[error("unsupported command: {0}")]
    UnsupportedCommand(Unsupported),

    /// The meter received the command and refused it — typically because the
    /// dial isn't where the command needs it — or the driver refused it
    /// unsent for the same reason. Retrying the same command won't help; the
    /// user has to change something.
    #[error("command rejected: {0}")]
    CommandRejected(Rejected),

    /// A registry entry opened as a simulated meter that no simulation
    /// serves; its id.
    #[error("unknown device: {0} is not simulated")]
    NotSimulated(&'static str),

    /// A replay file could not be read or makes no sense. The message names
    /// the offending line, so a hand-edited recording says where it broke.
    #[error("replay file: {0}")]
    Replay(String),

    #[error("adapter not found: {0}")]
    AdapterNotFound(String),

    /// `--adapter` named a HID path whose device is no cable we support;
    /// the path. Handled as [`Error::AdapterNotFound`].
    #[error("adapter not found: {0} (device exists but is not a supported USB adapter)")]
    NotAnAdapter(String),

    /// `--adapter` named a link the named meter cannot be reached through:
    /// a cable that speaks its own meters' protocol and a meter it does not
    /// list, or such a meter and a cable that relays UART bytes or the radio.
    /// `cable` is the name `dmm-cli list` shows, `model` the entry's display
    /// name.
    #[error(
        "--adapter names {}, which cannot carry the {model}: name the meter's own cable with \
         --adapter, or leave --adapter out",
        named_link(.cable)
    )]
    WrongCable {
        cable: &'static str,
        model: &'static str,
    },

    /// The Bluetooth link went away mid-session — out of range, meter powered
    /// off, adapter asleep. The same shape as a pulled USB cable, and the same
    /// kind.
    #[error("Bluetooth link lost")]
    LinkLost,

    /// The Bluetooth stack cannot do what was asked: no adapter, powered off,
    /// permission denied, the device carries no UART. The message carries
    /// what the user has to change.
    #[error("Bluetooth: {0}")]
    Bluetooth(BluetoothIssue),

    /// Auto-detection ran its whole probe cascade and nothing on the far end
    /// of the cable answered with a frame we recognise.
    ///
    /// The message names the *link*, never the bridge chip: the user plugged
    /// in a USB cable or switched a Bluetooth adapter on, and has no reason to
    /// know whether it carries a CP2110, a CH9329 or a CH9325. `bridge` is
    /// carried for the logs and for help text that lists the meters reachable
    /// over that bridge. `built_in_radio` says the link is a registry meter's
    /// own radio, by its advertised name (`built_in_meters()` in `lib.rs`)
    /// or by what it read at bring-up (`detect_device`): a meter with the
    /// radio built in has no adapter for the message to name.
    #[error(
        "no meter answered over the {}",
        crate::transport::bridge_link_name(.bridge, *.built_in_radio)
    )]
    DeviceNotIdentified {
        bridge: &'static str,
        built_in_radio: bool,
    },

    /// `cables` are the cables the open looked for, by the names `dmm-cli
    /// list` shows: every one for `auto`, only those it can be on for a named
    /// meter, none when only the radio was. "Looked for", not "tried". The
    /// IDs come from the transport modules themselves rather than being
    /// spelled out here, so a corrected PID or another cable can't leave this
    /// message describing adapters we no longer look for.
    ///
    /// `bluetooth_searched` says whether the radio got a turn as well, which
    /// is what the binaries' help titles itself on — they would otherwise
    /// have to work the answer out again from the build, the settings and the
    /// selected meter.
    #[error(
        "no supported USB adapter found{}{}",
        looked_for(.cables),
        bluetooth_clause(.bluetooth_searched)
    )]
    NoTransportFound {
        cables: Vec<&'static str>,
        bluetooth_searched: bool,
    },

    /// A meter with the radio built in, which has no cable, was not opened:
    /// nothing in range carried its name, or the radio was not searched.
    ///
    /// `model` and `activation` are the registry entry's display name and
    /// activation steps, which the binaries' help is built from.
    #[error("{}", bluetooth_only_message(.model, .miss))]
    BluetoothOnly {
        model: &'static str,
        activation: &'static str,
        miss: BluetoothOnlyMiss,
    },

    /// On Android, a cable is plugged in and the user has not allowed the
    /// application to open it: the system's prompt is unanswered or was
    /// refused, and it is not shown again until the cable is plugged in
    /// again.
    #[error(
        "the USB cable is waiting for your permission: accept Android's prompt, or plug the \
         cable in again to see it"
    )]
    CableNotAllowed,

    /// On Android, where either link may carry the meter: no cable is
    /// plugged in, and the radio is off so it was not searched.
    #[error("no USB cable is plugged in, and Bluetooth is turned off")]
    NoCableBluetoothOff,

    /// The caller called the open off through
    /// [`OpenOptions::stop`](crate::OpenOptions::stop) before it finished.
    #[error("open called off")]
    Cancelled,
}

/// Why a meter with the radio built in was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothOnlyMiss {
    /// The radio was searched and nothing in range carried the meter's name.
    NotInRange,
    /// The Bluetooth setting is off, or `--no-bluetooth` was given.
    SwitchedOff,
    /// This build has no Bluetooth support.
    NotBuilt,
    /// `--adapter` names a USB device, which this meter cannot be behind.
    UsbAdapter,
}

/// The sentence both binaries print for a [`Error::BluetoothOnly`].
///
/// Switched off, it names no remedy: the switch is each binary's own
/// (`dmm_shared::help::cli_bluetooth_off_hint`, `gui_bluetooth_off_hint`).
fn bluetooth_only_message(model: &str, miss: &BluetoothOnlyMiss) -> String {
    let why = match miss {
        BluetoothOnlyMiss::NotInRange => return format!("no {model} found in Bluetooth range"),
        BluetoothOnlyMiss::SwitchedOff => "and Bluetooth is switched off",
        BluetoothOnlyMiss::NotBuilt => "and this build has no Bluetooth support",
        BluetoothOnlyMiss::UsbAdapter => {
            "and --adapter names a USB device: pass the meter's Bluetooth address, \
             or leave --adapter out"
        }
    };
    format!("{model} connects over Bluetooth only, {why}")
}

/// The link `--adapter` named, as [`Error::WrongCable`] words it.
fn named_link(link: &str) -> String {
    match crate::transport::Link::of_bridge(link) {
        crate::transport::Link::Bluetooth => "a Bluetooth adapter".to_string(),
        crate::transport::Link::UsbCable => format!("a {link} cable"),
    }
}

/// The cables [`Error::NoTransportFound`] looked for, with their IDs.
fn looked_for(cables: &[&str]) -> String {
    let ids = cable_ids(cables);
    if ids.is_empty() {
        String::new()
    } else {
        format!(" (looked for {ids})")
    }
}

/// `cables`, by the names [`Error::NoTransportFound`] carries, each with its
/// USB IDs as that message lists them: `CP2110 0x10c4:0xea80, …`. Empty
/// when none is a known cable. For an app that words the message itself.
pub fn cable_ids(cables: &[&str]) -> String {
    cables
        .iter()
        .filter_map(|name| {
            if let Some(kt) = KNOWN_TRANSPORTS.iter().find(|kt| kt.name == *name) {
                Some(format!("{} {:#06x}:{:#06x}", kt.name, kt.vid, kt.pid))
            } else if *name == usbtmc::NAME {
                let ids: Vec<String> = crate::protocol::registry::DEVICES
                    .iter()
                    .filter(|d| d.links.contains(&usbtmc::NAME))
                    .flat_map(|d| {
                        crate::protocol::registry::usbtmc_ids(d)
                            .iter()
                            .map(|&(vid, pid)| format!("{vid:#06x}:{pid:#06x}"))
                    })
                    .collect();
                if ids.is_empty() {
                    Some(usbtmc::NAME.to_string())
                } else {
                    Some(format!("{} {}", usbtmc::NAME, ids.join(", ")))
                }
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The rest of the "nothing found" message when the radio was searched too.
/// Saying so keeps the user from hunting for a cable fault that isn't there.
fn bluetooth_clause(searched: &bool) -> &'static str {
    if *searched {
        ", nor a Bluetooth device in range"
    } else {
        ""
    }
}

impl Error {
    /// Convenience constructor for InvalidResponse with raw bytes.
    pub(crate) fn invalid_response(message: impl Into<String>, raw: &[u8]) -> Self {
        Self::InvalidResponse {
            message: message.into(),
            raw: raw.to_vec(),
        }
    }

    /// [`Error::WrongMeter`] for `reason`, shown by `raw`.
    pub(crate) fn wrong_meter(reason: WrongMeter, raw: &[u8]) -> Self {
        Self::WrongMeter {
            reason,
            raw: raw.to_vec(),
        }
    }

    /// Convenience constructor for InvalidResponse without raw bytes.
    pub(crate) fn invalid_response_msg(message: impl Into<String>) -> Self {
        Self::InvalidResponse {
            message: message.into(),
            raw: Vec::new(),
        }
    }

    /// What hidapi's hidraw backend reports when a cable is pulled mid-read,
    /// for tests that fake one. Its text names a timeout, as the real one
    /// does, for code that has to go by the variant rather than the message.
    #[cfg(any(test, feature = "test-support"))]
    pub fn cable_pulled() -> Self {
        Self::Hid(HidError::HidApiError {
            message: "hid_read_timeout: unexpected poll error (device disconnected)".to_string(),
        })
    }

    /// What a HID read returns when a signal cuts it short, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn interrupted() -> Self {
        Self::Hid(HidError::IoError {
            error: std::io::Error::from(std::io::ErrorKind::Interrupted),
        })
    }

    /// True when the underlying cause is an interrupted system call (EINTR),
    /// which typically means a signal (e.g. Ctrl-C) arrived mid-read.
    pub fn is_interrupted(&self) -> bool {
        match self {
            Self::Hid(HidError::HidApiError { message }) => message.contains("Interrupted"),
            Self::Hid(HidError::IoError { error }) => {
                error.kind() == std::io::ErrorKind::Interrupted
            }
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Coarse classification of an [`Error`](enum@Error) for consumers that need to branch
/// on the failure category without matching every variant. Small and
/// `Copy` so it can be sent across channels or stored in UI state without
/// moving the underlying [`Error`](enum@Error).
///
/// Each kind says what went wrong, not what to do about it: that is each
/// consumer's to decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Nothing the open looked for was found: no cable on the bus, nothing
    /// in Bluetooth range, or a Bluetooth-only meter out of range.
    DeviceNotFound,
    /// The link failed: an I/O error underneath the HID layer (a pulled
    /// cable, a permission refused) or a Bluetooth link lost.
    Transport,
    /// The meter didn't answer in time, or no meter answered the probes.
    Timeout,
    /// A response arrived but couldn't be parsed (checksum, invalid response,
    /// another meter's frames): one frame, not the link.
    Protocol,
    /// Something only the user can change: an unknown device ID, an adapter
    /// selector that names nothing found, an unsupported or refused command, a Bluetooth
    /// stack that can't do what was asked, a bad replay file.
    Configuration,
    /// Interrupted system call — typically a Ctrl-C signal mid-read — or an
    /// open the caller called off.
    Interrupted,
}

impl Error {
    /// Classify this error into a coarse [`ErrorKind`] for consumers that
    /// want to branch on the failure category.
    pub fn kind(&self) -> ErrorKind {
        if self.is_interrupted() {
            return ErrorKind::Interrupted;
        }
        match self {
            Self::NoTransportFound { .. }
            | Self::CableNotAllowed
            | Self::NoCableBluetoothOff
            | Self::BluetoothOnly {
                miss: BluetoothOnlyMiss::NotInRange,
                ..
            } => ErrorKind::DeviceNotFound,
            // A lost link is the Bluetooth spelling of a pulled cable.
            Self::Hid(_) | Self::Usb(_) | Self::LinkLost => ErrorKind::Transport,
            // Nothing answered the probes — the same shape as a timeout, and
            // the same cure: reconnect once transmission is enabled.
            Self::Timeout | Self::DeviceNotIdentified { .. } => ErrorKind::Timeout,
            Self::InvalidResponse { .. }
            | Self::WrongMeter { .. }
            | Self::ChecksumMismatch { .. } => ErrorKind::Protocol,
            Self::NotSimulated(_)
            | Self::AdapterNotFound(_)
            | Self::NotAnAdapter(_)
            | Self::WrongCable { .. }
            | Self::UnsupportedCommand(_)
            | Self::CommandRejected(_)
            | Self::Bluetooth(_)
            | Self::BluetoothOnly { .. }
            | Self::Replay(_) => ErrorKind::Configuration,
            Self::Cancelled => ErrorKind::Interrupted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ctrl+C during a hidapi read comes back as its message, which names
    /// the interrupted call; any other hidapi failure is not an interrupt.
    #[test]
    fn an_interrupted_hidapi_read_is_an_interrupt() {
        let interrupted = Error::Hid(HidError::HidApiError {
            message: "hid_read_timeout: Interrupted system call".to_string(),
        });
        assert!(interrupted.is_interrupted());
        assert!(Error::interrupted().is_interrupted());
        assert!(!Error::cable_pulled().is_interrupted());
        assert!(!Error::Cancelled.is_interrupted());
        assert_eq!(Error::Cancelled.kind(), ErrorKind::Interrupted);
    }

    #[test]
    fn kind_maps_timeout() {
        assert_eq!(Error::Timeout.kind(), ErrorKind::Timeout);
    }

    /// Nothing answering the probes is a timeout, as a silent meter is: the
    /// cure is the same, transmission switched on, not a setting to change.
    /// The message must stay chip-free — the user plugged in a cable, not a
    /// CH9329.
    #[test]
    fn kind_maps_not_identified() {
        let err = Error::DeviceNotIdentified {
            bridge: "CH9329",
            built_in_radio: false,
        };
        assert_eq!(err.kind(), ErrorKind::Timeout);
        let msg = err.to_string();
        assert!(msg.contains("USB cable"), "got {msg}");
        assert!(!msg.contains("CH9329"), "got {msg}");
    }

    /// The same error, over the other link: the user switched a Bluetooth
    /// adapter on, so the message must not send them looking at a cable.
    #[test]
    fn not_identified_names_the_link_it_happened_on() {
        let err = |built_in_radio| Error::DeviceNotIdentified {
            bridge: crate::BLUETOOTH,
            built_in_radio,
        };
        let msg = err(false).to_string();
        assert_eq!(msg, "no meter answered over the Bluetooth adapter");
        // A meter with the radio built in is no adapter.
        let msg = err(true).to_string();
        assert_eq!(msg, "no meter answered over the Bluetooth link");
    }

    /// The error a failed `auto` open carries, every cable looked for, with
    /// `bluetooth_searched` as the open path would have set it.
    fn not_found(bluetooth_searched: bool) -> Error {
        Error::NoTransportFound {
            cables: KNOWN_TRANSPORTS.iter().map(|kt| kt.name).collect(),
            bluetooth_searched,
        }
    }

    #[test]
    fn kind_maps_not_found() {
        assert_eq!(not_found(false).kind(), ErrorKind::DeviceNotFound);
        assert_eq!(not_found(true).kind(), ErrorKind::DeviceNotFound);
    }

    /// A named meter's open lists the cables it looked for, and only those.
    #[test]
    fn not_found_lists_only_the_cables_looked_for() {
        let msg = Error::NoTransportFound {
            cables: vec!["BU-86X"],
            bluetooth_searched: false,
        }
        .to_string();
        assert_eq!(
            msg,
            format!(
                "no supported USB adapter found (looked for BU-86X {:#06x}:{:#06x})",
                crate::transport::bu86x::VID,
                crate::transport::bu86x::PID
            )
        );
        // Only the radio was looked at.
        let msg = Error::NoTransportFound {
            cables: Vec::new(),
            bluetooth_searched: true,
        }
        .to_string();
        assert_eq!(
            msg,
            "no supported USB adapter found, nor a Bluetooth device in range"
        );
    }

    /// A lost link is what a pulled cable is, a link fault. A stack that
    /// cannot do what was asked is not: it is something the user has to
    /// change, though the GUI's reconnect still retries it, as an adapter
    /// switched back on comes back (`connection.rs`'s reconnect tests).
    #[test]
    fn kind_separates_a_lost_link_from_a_misconfigured_stack() {
        assert_eq!(Error::LinkLost.kind(), ErrorKind::Transport);
        assert_eq!(
            Error::Bluetooth(BluetoothIssue::PoweredOff).kind(),
            ErrorKind::Configuration
        );
    }

    /// A meter with the radio built in says what kept it from the radio, and
    /// only a meter out of range is not found; the rest are the user's to
    /// change.
    #[test]
    fn a_bluetooth_only_meter_says_why_it_was_not_opened() {
        let err = |miss| Error::BluetoothOnly {
            model: "UT60BT",
            activation: "",
            miss,
        };
        assert_eq!(
            err(BluetoothOnlyMiss::NotInRange).to_string(),
            "no UT60BT found in Bluetooth range"
        );
        assert_eq!(
            err(BluetoothOnlyMiss::NotInRange).kind(),
            ErrorKind::DeviceNotFound
        );
        // No remedy: each binary adds its own switch.
        assert_eq!(
            err(BluetoothOnlyMiss::SwitchedOff).to_string(),
            "UT60BT connects over Bluetooth only, and Bluetooth is switched off"
        );
        for (miss, names) in [
            (BluetoothOnlyMiss::SwitchedOff, "switched off"),
            (BluetoothOnlyMiss::NotBuilt, "no Bluetooth support"),
            (BluetoothOnlyMiss::UsbAdapter, "--adapter"),
        ] {
            let msg = err(miss).to_string();
            assert!(
                msg.starts_with("UT60BT connects over Bluetooth only, and "),
                "{msg}"
            );
            assert!(msg.contains(names), "{msg}");
            assert!(!msg.contains("USB cable"), "{msg}");
            assert_eq!(err(miss).kind(), ErrorKind::Configuration);
        }
    }

    /// The GUI hands whole errors from the acquisition thread to the UI
    /// thread, so a variant that isn't `Send` would break that channel at a
    /// call site far from here.
    #[test]
    fn error_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Error>();
    }

    #[test]
    fn kind_maps_protocol() {
        assert_eq!(
            Error::ChecksumMismatch {
                expected: 1,
                actual: 2
            }
            .kind(),
            ErrorKind::Protocol
        );
        let other_series = WrongMeter::OtherSeries {
            found: "Brymen BM82x",
            opened: "Brymen BM86x",
            id: "bm82x",
        };
        assert_eq!(
            Error::wrong_meter(other_series, &[]).kind(),
            ErrorKind::Protocol
        );
    }

    /// The reasons say what is wrong, as the messages they replaced did; the
    /// entry to pick is a field, for each app to word.
    #[test]
    fn wrong_meter_reasons_read_as_invalid_responses() {
        let read = |reason| Error::wrong_meter(reason, &[]).to_string();
        assert_eq!(
            read(WrongMeter::OtherFrame {
                code: 87,
                model: "Voltcraft VC871",
                frame: 15,
                opened: "OWON B35T+",
                id: "vc871",
            }),
            "invalid response: the meter reports OWON model code 87 (Voltcraft VC871), which \
             sends OWON's 15-byte frame, not the OWON B35T+ it was opened as"
        );
        assert_eq!(
            read(WrongMeter::OtherFrameKind {
                sent: 6,
                expected: 15,
                opened: "Voltcraft VC871",
                remedy: FrameRemedy::AutoDetect,
            }),
            "invalid response: the meter sends OWON's 6-byte frames, not the 15-byte frames of \
             the Voltcraft VC871 it was opened as"
        );
        assert_eq!(
            read(WrongMeter::UnreadModel {
                code: 55,
                why: Unread::SignInFunctionWord,
            }),
            "invalid response: the meter reports OWON model code 55: it sends OWON's 6-byte \
             frame with the sign in the function word, which this tool does not read yet"
        );
        assert_eq!(
            read(WrongMeter::OtherSeries {
                found: "Brymen BM82x",
                opened: "Brymen BM86x",
                id: "bm82x",
            }),
            "invalid response: the meter on the cable is a Brymen BM82x, not a Brymen BM86x"
        );
    }

    #[test]
    fn kind_maps_config() {
        assert_eq!(
            Error::NotSimulated("ut61eplus").kind(),
            ErrorKind::Configuration
        );
        // The variant it was carved out of.
        assert_eq!(
            Error::NotAnAdapter("/dev/hidraw3".into()).kind(),
            Error::AdapterNotFound("/dev/hidraw3".into()).kind()
        );
        assert_eq!(
            Error::NotAnAdapter("/dev/hidraw3".into()).to_string(),
            "adapter not found: /dev/hidraw3 (device exists but is not a supported USB adapter)"
        );
        assert_eq!(
            Error::from(Unsupported::Command("bar".into())).kind(),
            ErrorKind::Configuration
        );
        // A bad replay file is a file the user has to fix, not a meter that
        // might answer the next poll.
        assert_eq!(
            Error::Replay("line 3: `ZZ` is not a hex byte".into()).kind(),
            ErrorKind::Configuration
        );
        // A refused command is not a link fault: the meter answered, and
        // only the user can move its dial.
        assert_eq!(
            Error::from(Rejected::MinMaxLocksRange).kind(),
            ErrorKind::Configuration
        );
    }

    /// The message must name the adapters the code actually scans for. It
    /// used to hardcode all six literals, so a corrected PID would have left
    /// it advertising the old one.
    #[test]
    fn no_transport_message_uses_the_transport_constants() {
        let msg = not_found(false).to_string();
        for (vid, pid) in [
            (crate::transport::cp2110::VID, crate::transport::cp2110::PID),
            (crate::transport::ch9329::VID, crate::transport::ch9329::PID),
            (crate::transport::ch9325::VID, crate::transport::ch9325::PID),
            (crate::transport::bu86x::VID, crate::transport::bu86x::PID),
        ] {
            assert!(msg.contains(&format!("{vid:#06x}:{pid:#06x}")), "got {msg}");
        }
        assert!(
            msg.contains("(looked for CP2110 0x10c4:0xea80, "),
            "got {msg}"
        );
        assert!(msg.contains(", BU-86X 0x0820:0x0001)"), "got {msg}");
    }

    /// A cable the named meter cannot use is the user's to change, and the
    /// message names the cable and the meter.
    #[test]
    fn a_wrong_cable_names_both_and_is_the_users_to_fix() {
        let err = Error::WrongCable {
            cable: "BU-86X",
            model: "UT61E+",
        };
        assert_eq!(err.kind(), ErrorKind::Configuration);
        let msg = err.to_string();
        assert_eq!(
            msg,
            "--adapter names a BU-86X cable, which cannot carry the UT61E+: name the meter's own \
             cable with --adapter, or leave --adapter out"
        );
    }

    /// An open that reached the radio says so; one that never did must not
    /// promise a search it never ran. Which it was is the open path's answer
    /// (see `bluetooth_is_next`), and it names no product — the adapters we
    /// speak to are the catalog's business.
    #[test]
    fn no_transport_message_names_every_link_tried() {
        let msg = not_found(true).to_string();
        assert!(
            msg.contains(", nor a Bluetooth device in range"),
            "got {msg}"
        );
        assert!(!msg.contains("UT-D07"), "got {msg}");
        assert!(
            !not_found(false).to_string().contains("Bluetooth"),
            "got {msg}"
        );
    }
}
