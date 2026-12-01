#[cfg(feature = "bluetooth")]
pub(crate) mod ble;
/// Same module path either way, so nothing that opens a device needs a `cfg`.
#[cfg(not(feature = "bluetooth"))]
#[path = "ble_disabled.rs"]
pub(crate) mod ble;
pub(crate) mod bu86x;
pub(crate) mod ch9325;
pub(crate) mod ch9329;
pub(crate) mod cp2110;
/// hidapi, or on Android, where it does not build, the same calls on the
/// cables the application's `UsbManager` opens. Same module path either way,
/// so the bridges and `open` need no `cfg`.
#[cfg(not(target_os = "android"))]
pub(crate) mod hid {
    pub(crate) use hidapi::{DeviceInfo, HidApi, HidDevice, HidError, MAX_REPORT_DESCRIPTOR_SIZE};
}
#[cfg(target_os = "android")]
#[path = "hid_android.rs"]
pub(crate) mod hid;
#[cfg(any(target_os = "android", test))]
mod hid_wire;
pub(crate) mod open;

use crate::error::Result;

/// Abstraction over a meter link's byte I/O: a USB-HID bridge, Bluetooth LE,
/// or a mock for tests.
///
/// The `Send` bound enables `Box<dyn Transport>` to be moved across threads
/// (required by the GUI's background device thread).
pub trait Transport: Send {
    /// Write data to the device (interrupt OUT report).
    fn write(&self, data: &[u8]) -> Result<()>;

    /// Read data from the device (interrupt IN report).
    /// Returns the number of bytes read, or 0 on timeout.
    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize>;

    /// Move the meter's serial line to `baud`, for a meter that talks at
    /// another rate than the one the link set up. Default: unsupported, for a
    /// link that cannot change its rate. The error names the link, not the
    /// chip. The one bridge setting the trait exposes: each HID bridge keeps
    /// its feature reports inside its own transport.
    fn set_baud(&self, baud: u32) -> Result<()> {
        Err(crate::error::Unsupported::Baud {
            link: self.link(),
            baud,
        }
        .into())
    }

    /// Transport-specific version/identification info, human-readable.
    /// `Ok(None)` — the default — when the transport has none to give; an
    /// error only when asking for it failed.
    fn transport_info(&self) -> Result<Option<String>> {
        Ok(None)
    }

    /// Transport-specific diagnostic status, human-readable. `Ok(None)` —
    /// the default — when the transport has none to give; an error only
    /// when asking for it failed.
    fn transport_status(&self) -> Result<Option<String>> {
        Ok(None)
    }

    /// The bridge's name as `KNOWN_TRANSPORTS` spells it ("CP2110",
    /// "CH9329", "CH9325", "BU-86X", [`crate::BLUETOOTH`]). Default:
    /// "unknown", for a transport with no bridge behind it.
    ///
    /// Detection picks its probes by it, and capture compares it with the
    /// registry's verified bridges and with the bridge a reopen came back on.
    /// Whether the meter is on a cable or a radio is [`Transport::link`]'s
    /// to say.
    fn transport_name(&self) -> &'static str {
        "unknown"
    }

    /// The link the meter is on, and `None` for a transport with nothing on
    /// the far end: the mock answers from inside the process. A replay's
    /// reports the link its file was recorded over.
    /// Required, so a wrapper cannot forget to pass it on.
    fn link(&self) -> Option<Link>;

    /// For a Bluetooth link, the [`crate::OpenOptions::adapter`] value that
    /// opens this same adapter again by address, with no scan. `None` for
    /// every other link.
    fn bluetooth_selector(&self) -> Option<&str> {
        None
    }

    /// For a Bluetooth link the open took among several peers that matched
    /// equally well, how many there were (2 or more), for the apps to say
    /// how to pick another. `None` for every other link.
    fn tied_peers(&self) -> Option<usize> {
        None
    }

    /// For a USB cable, its serial number as the [`crate::list_devices`]
    /// listing spells it, which [`crate::OpenOptions::adapter`] opens again
    /// across a replug, where a HID path is renumbered. `None` for a cable
    /// with none, and for every other link. Kept out of
    /// [`transport_info`](Self::transport_info), which capture reports carry.
    fn cable_serial(&self) -> Option<&str> {
        None
    }

    /// For a Bluetooth link, the name the peer goes by, as the open found
    /// it: what it advertises, or the host's alias for it. `None` for every
    /// other link, and for a peer opened by address that no name was heard
    /// from.
    ///
    /// A fact about the link, not a model: which meters advertise it is the
    /// registry's to say (`crate::built_in_meters`), and when any does,
    /// detection runs only their fingerprints (`docs/detection-design.md`,
    /// Names and the registry).
    fn advertised_name(&self) -> Option<&str> {
        None
    }

    /// For a Bluetooth link, the registry advertisement the search took the
    /// peer by ([`advert_matches`]). `None` for every other link, and for a
    /// peer whose advertisement matched none.
    ///
    /// A fact about the link, as [`Transport::advertised_name`] is: which
    /// meters send it is the registry's to say (`crate::built_in_meters`).
    fn advert(&self) -> Option<&'static Advert> {
        None
    }

    /// For a Bluetooth link whose profile reads a characteristic at
    /// bring-up, the value it read. `None` for every other link, and for a
    /// read that failed.
    ///
    /// A fact about the link, as [`Transport::advertised_name`] is: what the
    /// bytes say about the meter is its protocol's to read.
    fn info_characteristic(&self) -> Option<&[u8]> {
        None
    }

    /// The notice to give when this link's readings are seen arriving two
    /// at a time ([`LateReadings`]), for a link known to bunch them. `None`
    /// for every other link: pairs there are logged, not shown.
    fn late_readings(&self) -> Option<LateReadings> {
        None
    }
}

/// What to tell the user when a link hands over readings two at a time: a
/// Bluetooth link slower than the meter carries one reading late, together
/// with the next. [`MeasurementStream`](crate::stream::MeasurementStream)
/// logs it as a warning and hands it to the GUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateReadings {
    /// A command that shortens the link's interval for this connection,
    /// where there is one to run (Linux; `hcitool`, as root).
    pub command: Option<String>,
    /// Whether the link is one of UNI-T's adapters, which [`Self::advice`]
    /// names; any other Bluetooth meter's is just a link.
    pub adapter: bool,
    /// Whether to ask the user to report it: a link the tool has no answer
    /// for yet. Each app words the request.
    pub report: bool,
}

impl LateReadings {
    pub const TITLE: &'static str = "Some Bluetooth readings arrive late";

    /// What happens and, with a [`Self::command`], what to do about it.
    pub fn advice(&self) -> &'static str {
        match (self.adapter, self.command.is_some()) {
            (true, true) => {
                "On this adapter, a reading sometimes arrives grouped with the next \
                 one. None are lost. For accurate timestamps until the meter \
                 disconnects, run:"
            }
            (true, false) => {
                "On this adapter, a reading sometimes arrives grouped with the next \
                 one. None are lost."
            }
            (false, true) => {
                "A reading sometimes arrives grouped with the next one. None are \
                 lost. For accurate timestamps until the meter disconnects, run:"
            }
            (false, false) => {
                "A reading sometimes arrives grouped with the next one. None are lost."
            }
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl LateReadings {
    /// An adapter's notice with no command and no report, for tests.
    pub fn plain() -> Self {
        Self {
            command: None,
            adapter: true,
            report: false,
        }
    }
}

/// The title, the advice and the command, on one line: the command last, so
/// it copies clean out of a log line.
impl std::fmt::Display for LateReadings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}. {}", Self::TITLE, self.advice())?;
        if let Some(command) = &self.command {
            write!(f, " {command}")?;
        }
        Ok(())
    }
}

/// The Bluetooth peers an open or a listing takes, by the name they
/// advertise or by what their advertisement carries. The caller picks them
/// from the registry (`bluetooth_peers()` in `transport/open.rs`), so an open
/// for one meter never lands on another — unless `--adapter` names an
/// address, which opens whatever answers there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BluetoothPeers {
    /// UNI-T's Bluetooth adapters, which carry a family's meter; the
    /// transport knows their names itself.
    pub(crate) adapters: bool,
    /// Name prefixes of meters with the radio built in, as the registry
    /// lists them.
    pub(crate) meters: Vec<&'static str>,
    /// Advertisements of meters with the radio built in whose name tells
    /// them from nothing, as the registry lists them ([`advert_matches`]).
    pub(crate) adverts: Vec<&'static Advert>,
}

/// What a meter with the radio built in carries in its advertisement, for
/// one whose name cannot pick it out: a 16-bit service it lists, and the
/// start of its manufacturer data.
///
/// Public only because [`Transport::advert`] returns it; its fields are the
/// registry's.
#[derive(Debug, PartialEq, Eq)]
pub struct Advert {
    /// A 16-bit service UUID the peer advertises.
    pub(crate) service: u16,
    /// The bytes the manufacturer data's value starts with, after the
    /// two-byte company ID the host splits off as the key.
    pub(crate) data_prefix: &'static [u8],
    /// The fewest bytes that value may hold, company ID not counted.
    pub(crate) min_len: usize,
}

/// The Bluetooth base UUID, into whose bits 96–111 a 16-bit UUID goes.
#[cfg_attr(not(feature = "bluetooth"), allow(dead_code))]
const BLUETOOTH_BASE_UUID: u128 = 0x0000_0000_0000_1000_8000_0080_5F9B_34FB;

/// Whether a peer advertising `services` (as 128-bit UUIDs) and
/// `manufacturer` data (keyed by company ID, as btleplug hands it over)
/// carries `advert`: the service is among them, and some company's value
/// starts with the prefix and is long enough.
///
/// Any company ID: the key is not the meter's to choose and none is checked.
/// Plain integers rather than btleplug's UUID type, so this builds without
/// the `bluetooth` feature beside [`name_matches`]; only the search calls it.
#[cfg_attr(not(feature = "bluetooth"), allow(dead_code))]
pub(crate) fn advert_matches(
    advert: &Advert,
    services: impl IntoIterator<Item = u128>,
    manufacturer: &std::collections::HashMap<u16, Vec<u8>>,
) -> bool {
    let service = BLUETOOTH_BASE_UUID | (u128::from(advert.service) << 96);
    services.into_iter().any(|s| s == service)
        && manufacturer
            .values()
            .any(|data| data.len() >= advert.min_len && data.starts_with(advert.data_prefix))
}

/// Whether a peer that goes by `name` carries `prefix`: the name starts with
/// it once trimmed, in any case.
///
/// A prefix because one UT60BT advertises `UT60BTk`
/// (`docs/research/ut61-family/reverse-engineering-approach.md`,
/// cross-reference). The one rule
/// both the search and the registry lookup of a peer's name apply
/// (`registry::advertising`), so a peer the search took is found there too.
pub(crate) fn name_matches(prefix: &str, name: &str) -> bool {
    name.trim()
        .to_ascii_uppercase()
        .starts_with(&prefix.to_ascii_uppercase())
}

/// Whether `name` is a Bluetooth address written with dashes
/// (`12-34-56-78-9A-BC`): BlueZ's alias for a device that sent no name, so
/// no name at all.
pub(crate) fn is_address_alias(name: &str) -> bool {
    let name = name.trim();
    name.len() == 17
        && name
            .split('-')
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The link a meter is on, as the user knows it.
///
/// Never the bridge chip: someone plugged in a USB cable or switched a
/// Bluetooth adapter on, and has no reason to know which chip is inside it.
/// The error text, the CLI help and the GUI's connection messages all take
/// their wording from [`Link::full_name`] (and `dmm_shared::help` for the
/// shorter status-line form), so the three cannot drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Link {
    UsbCable,
    Bluetooth,
}

impl Link {
    /// The name for text with the room to spell it out — an error, or a
    /// hover where the bar had to shorten or drop it.
    ///
    /// `built_in_radio` is a meter with Bluetooth built in on the far end
    /// (a registry entry on Bluetooth alone, or a peer advertising the name
    /// or the advertisement of one): there is no adapter to name.
    ///
    /// Here rather than with the apps' other wording because [`Error`]'s
    /// messages use it.
    ///
    /// [`Error`]: crate::error::Error
    pub const fn full_name(self, built_in_radio: bool) -> &'static str {
        match self {
            Self::UsbCable => "USB cable",
            Self::Bluetooth if built_in_radio => "Bluetooth link",
            Self::Bluetooth => "Bluetooth adapter",
        }
    }

    /// The link a bridge is on, by the bridge's name in an error or a
    /// report: [`crate::BLUETOOTH`] is the radio, any other name a USB cable.
    pub fn of_bridge(bridge: &str) -> Self {
        if bridge == crate::BLUETOOTH {
            Self::Bluetooth
        } else {
            Self::UsbCable
        }
    }
}

/// The full name of the link a bridge is on, by the bridge's name in an
/// error: Bluetooth or a USB cable. `built_in_radio` as for
/// [`Link::full_name`].
pub fn bridge_link_name(bridge: &str, built_in_radio: bool) -> &'static str {
    Link::of_bridge(bridge).full_name(built_in_radio)
}

/// Delegate trait through `Box<dyn Transport>` so `Dmm<Box<dyn Transport>>`
/// works for runtime transport selection (whichever cable or radio the open
/// found).
impl Transport for Box<dyn Transport> {
    fn write(&self, data: &[u8]) -> Result<()> {
        (**self).write(data)
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        (**self).read_timeout(buf, timeout_ms)
    }

    fn set_baud(&self, baud: u32) -> Result<()> {
        (**self).set_baud(baud)
    }

    fn transport_info(&self) -> Result<Option<String>> {
        (**self).transport_info()
    }

    fn transport_status(&self) -> Result<Option<String>> {
        (**self).transport_status()
    }

    fn transport_name(&self) -> &'static str {
        (**self).transport_name()
    }

    fn link(&self) -> Option<Link> {
        (**self).link()
    }

    fn bluetooth_selector(&self) -> Option<&str> {
        (**self).bluetooth_selector()
    }

    fn tied_peers(&self) -> Option<usize> {
        (**self).tied_peers()
    }

    fn cable_serial(&self) -> Option<&str> {
        (**self).cable_serial()
    }

    fn advertised_name(&self) -> Option<&str> {
        (**self).advertised_name()
    }

    fn advert(&self) -> Option<&'static Advert> {
        (**self).advert()
    }

    fn info_characteristic(&self) -> Option<&[u8]> {
        (**self).info_characteristic()
    }

    fn late_readings(&self) -> Option<LateReadings> {
        (**self).late_readings()
    }
}

/// A no-op transport for the mock/simulated device.
pub struct NullTransport;

impl Transport for NullTransport {
    fn write(&self, _data: &[u8]) -> Result<()> {
        Ok(())
    }

    fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
        Ok(0)
    }

    fn set_baud(&self, _baud: u32) -> Result<()> {
        Ok(())
    }

    fn link(&self) -> Option<Link> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user plugged in a cable or switched an adapter on; either way the
    /// bridge chip must stay out of what they read.
    #[test]
    fn a_link_is_named_cable_or_adapter_never_the_chip() {
        assert_eq!(
            bridge_link_name(crate::BLUETOOTH, false),
            "Bluetooth adapter"
        );
        for bridge in ["CP2110", "CH9329", "CH9325", "BU-86X"] {
            for built_in in [false, true] {
                assert_eq!(bridge_link_name(bridge, built_in), "USB cable");
            }
        }
    }

    /// A meter with the radio built in has no adapter for the text to name.
    #[test]
    fn a_built_in_radio_is_no_adapter() {
        assert_eq!(bridge_link_name(crate::BLUETOOTH, true), "Bluetooth link");
        assert_eq!(Link::Bluetooth.full_name(true), "Bluetooth link");
    }

    #[test]
    fn null_transport_all_methods_ok() {
        let t = NullTransport;
        assert!(t.write(&[1, 2, 3]).is_ok());
        let mut buf = [0u8; 64];
        assert_eq!(t.read_timeout(&mut buf, 1000).unwrap(), 0);
        assert!(t.set_baud(19200).is_ok());
        assert_eq!(t.link(), None);
    }

    /// A wrapper that let the rate fall to the default would fail every
    /// UT803 open, which sets its rate through the boxed transport.
    #[test]
    fn a_boxed_transport_forwards_the_rate() {
        let t: Box<dyn Transport> = Box::new(NullTransport);
        assert!(t.set_baud(19200).is_ok());
    }

    /// A link with no rate to set says so by the link the user plugged in,
    /// never the bridge chip inside it.
    #[test]
    fn the_default_rate_change_names_the_link() {
        struct Cable(Option<Link>);
        impl Transport for Cable {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                Ok(0)
            }
            fn transport_name(&self) -> &'static str {
                "CP2110"
            }
            fn link(&self) -> Option<Link> {
                self.0
            }
        }
        let reason = |t: Cable| match t.set_baud(19200) {
            Err(crate::error::Error::UnsupportedCommand(reason)) => reason.to_string(),
            other => panic!("expected UnsupportedCommand, got {other:?}"),
        };
        assert_eq!(
            reason(Cable(Some(Link::UsbCable))),
            "the USB cable cannot change its rate to 19200 baud"
        );
        assert_eq!(
            reason(Cable(None)),
            "the link cannot change its rate to 19200 baud"
        );
    }

    /// The UT61+ protocol streams or polls by the link, so a box must pass
    /// on a transport's link, not stand in for it.
    #[test]
    fn a_boxed_transport_forwards_the_link() {
        struct Radio;
        impl Transport for Radio {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                Ok(0)
            }
            fn link(&self) -> Option<Link> {
                Some(Link::Bluetooth)
            }
        }
        let t: Box<dyn Transport> = Box::new(Radio);
        assert_eq!(t.link(), Some(Link::Bluetooth));
    }

    /// A link with nothing to report says so with `Ok(None)`, leaving errors
    /// for a query that failed; a box passes on the transport's own answer,
    /// failure included.
    #[test]
    fn a_boxed_transport_forwards_its_info_and_status() {
        assert_eq!(NullTransport.transport_info().unwrap(), None);
        assert_eq!(NullTransport.transport_status().unwrap(), None);
        struct Bridge;
        impl Transport for Bridge {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                Ok(0)
            }
            fn transport_info(&self) -> Result<Option<String>> {
                Ok(Some("bridge v1".to_string()))
            }
            fn transport_status(&self) -> Result<Option<String>> {
                Err(crate::error::Error::Timeout)
            }
            fn link(&self) -> Option<Link> {
                Some(Link::UsbCable)
            }
        }
        let t: Box<dyn Transport> = Box::new(Bridge);
        assert_eq!(t.transport_info().unwrap().as_deref(), Some("bridge v1"));
        assert!(t.transport_status().is_err());
    }

    /// Both binaries read a boxed transport: a box that fell back on the
    /// default would never give the notice.
    #[test]
    fn a_boxed_transport_forwards_the_late_readings_notice() {
        struct Radio;
        impl Transport for Radio {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                Ok(0)
            }
            fn link(&self) -> Option<Link> {
                Some(Link::Bluetooth)
            }
            fn late_readings(&self) -> Option<LateReadings> {
                Some(LateReadings::plain())
            }
            fn tied_peers(&self) -> Option<usize> {
                Some(2)
            }
        }
        let t: Box<dyn Transport> = Box::new(Radio);
        assert_eq!(t.late_readings(), Some(LateReadings::plain()));
        // And how many peers tied, for the apps to say so.
        assert_eq!(t.tied_peers(), Some(2));
    }

    /// A protocol reads the value through a boxed transport: a box that
    /// fell back on the default would hide it.
    #[test]
    fn a_boxed_transport_forwards_the_info_characteristic() {
        struct Radio;
        impl Transport for Radio {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                Ok(0)
            }
            fn link(&self) -> Option<Link> {
                Some(Link::Bluetooth)
            }
            fn info_characteristic(&self) -> Option<&[u8]> {
                Some(&[0x12, 0x63])
            }
        }
        let t: Box<dyn Transport> = Box::new(Radio);
        assert_eq!(t.info_characteristic(), Some(&[0x12, 0x63][..]));
        assert_eq!(NullTransport.info_characteristic(), None);
    }

    /// Detection reads the advertisement through a boxed transport: a box
    /// that fell back on the default would run every family's probes.
    #[test]
    fn a_boxed_transport_forwards_the_advert() {
        struct Radio;
        impl Transport for Radio {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                Ok(0)
            }
            fn link(&self) -> Option<Link> {
                Some(Link::Bluetooth)
            }
            fn advert(&self) -> Option<&'static Advert> {
                Some(&crate::protocol::ailink::devices::ADVERT)
            }
        }
        let t: Box<dyn Transport> = Box::new(Radio);
        assert_eq!(t.advert(), Some(&crate::protocol::ailink::devices::ADVERT));
        assert_eq!(NullTransport.advert(), None);
    }

    /// The FFE0 service as btleplug lists it, and one it lists beside it.
    const FFE0: u128 = 0x0000_FFE0_0000_1000_8000_0080_5F9B_34FB;
    const FEE0: u128 = 0x0000_FEE0_0000_1000_8000_0080_5F9B_34FB;

    /// An HP-7200-APP's manufacturer data as btleplug keys it: device type,
    /// VID, PID, then six bytes of the meter's address (zeros here).
    fn ailink_data(company: u16) -> std::collections::HashMap<u16, Vec<u8>> {
        let mut value = vec![0x00, 0x15, 0x00, 0x03, 0x00, 0x01];
        value.extend([0; 6]);
        [(company, value)].into_iter().collect()
    }

    /// The service and the data's start both have to be there, under any
    /// company ID, with the length the vendor app asks for.
    #[test]
    fn an_advert_needs_its_service_and_its_data() {
        let advert = &crate::protocol::ailink::devices::ADVERT;
        assert!(advert_matches(advert, [FEE0, FFE0], &ailink_data(0x496E)));
        assert!(
            advert_matches(advert, [FFE0], &ailink_data(0x0059)),
            "any company"
        );

        assert!(
            !advert_matches(advert, [FEE0], &ailink_data(0x496E)),
            "no FFE0"
        );
        assert!(
            !advert_matches(advert, [], &ailink_data(0x496E)),
            "no services"
        );

        let mut other_type = ailink_data(0x496E);
        other_type.get_mut(&0x496E).unwrap()[1] = 0x16;
        assert!(!advert_matches(advert, [FFE0], &other_type), "another type");

        let mut short = ailink_data(0x496E);
        short.get_mut(&0x496E).unwrap().truncate(11);
        assert!(!advert_matches(advert, [FFE0], &short), "too short");

        assert!(
            !advert_matches(advert, [FFE0], &Default::default()),
            "no data"
        );
        let empty = [(0x496E, Vec::new())].into_iter().collect();
        assert!(!advert_matches(advert, [FFE0], &empty), "empty data");
    }

    #[test]
    fn the_late_readings_command_ends_the_line() {
        let notice = LateReadings {
            command: Some("sudo fix".to_string()),
            ..LateReadings::plain()
        };
        let text = notice.to_string();
        assert!(
            text.starts_with("Some Bluetooth readings arrive late. On this adapter, "),
            "{text}"
        );
        assert!(
            text.ends_with("until the meter disconnects, run: sudo fix"),
            "{text}"
        );
        assert!(!text.contains('\n'), "{text}");
        let plain = LateReadings::plain().to_string();
        assert!(!plain.contains('\n'));
        assert!(plain.ends_with("None are lost."));
        let link = LateReadings {
            adapter: false,
            ..LateReadings::plain()
        };
        assert!(!link.advice().contains("adapter"), "{}", link.advice());
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod mock {
    use super::*;
    use crate::error::Error;
    use std::cell::{Cell, RefCell};

    /// A mock transport that replays pre-recorded responses.
    pub struct MockTransport {
        responses: RefCell<Vec<Vec<u8>>>,
        /// Held back until the next write, as a polled meter's answer is.
        replies: RefCell<Vec<Vec<u8>>>,
        pub written: RefCell<Vec<Vec<u8>>>,
        /// The rates `set_baud` was asked for, in order.
        pub bauds: RefCell<Vec<u32>>,
        /// See [`fail_after`](Self::fail_after).
        reads_left: Cell<usize>,
        failure: Option<fn() -> Error>,
        /// See [`on_bridge`](Self::on_bridge).
        bridge: &'static str,
    }

    impl MockTransport {
        /// Build a mock that replays `responses` in order.
        ///
        /// An empty entry models an HID report that carried no UART payload
        /// (an idle poll); once the queue is exhausted the mock stays silent,
        /// which is what a real timeout looks like.
        ///
        /// A read hands over one whole entry, so an entry longer than the
        /// reader's buffer panics rather than losing its tail: queue it in
        /// pieces, as the link would deliver them.
        pub fn new(responses: Vec<Vec<u8>>) -> Self {
            Self {
                responses: RefCell::new(responses),
                replies: RefCell::new(Vec::new()),
                written: RefCell::new(Vec::new()),
                bauds: RefCell::new(Vec::new()),
                reads_left: Cell::new(0),
                failure: None,
                bridge: "unknown",
            }
        }

        /// Report `bridge` as [`Transport::transport_name`], as a real link
        /// on that bridge would; "unknown" until then.
        pub fn on_bridge(mut self, bridge: &'static str) -> Self {
            self.bridge = bridge;
            self
        }

        /// Fail like a link that went away: `reads` reads go as usual, then
        /// every call returns `error()`. A constructor, as a pulled
        /// cable keeps failing and an [`Error`] can't be cloned.
        pub fn fail_after(mut self, reads: usize, error: fn() -> Error) -> Self {
            self.reads_left.set(reads);
            self.failure = Some(error);
            self
        }

        /// The error the link has failed with, once it has.
        fn failed(&self) -> Option<Error> {
            self.failure
                .filter(|_| self.reads_left.get() == 0)
                .map(|error| error())
        }

        /// Queue another response after the mock has gone silent.
        pub fn push_response(&self, response: Vec<u8>) {
            self.responses.borrow_mut().push(response);
        }

        /// Queue a response that arrives only once something is next
        /// written: a polled meter's answer to the next request, rather than
        /// a reply already waiting.
        pub fn push_reply(&self, response: Vec<u8>) {
            self.replies.borrow_mut().push(response);
        }
    }

    impl Transport for MockTransport {
        fn write(&self, data: &[u8]) -> Result<()> {
            if let Some(error) = self.failed() {
                return Err(error);
            }
            self.written.borrow_mut().push(data.to_vec());
            let replies = std::mem::take(&mut *self.replies.borrow_mut());
            self.responses.borrow_mut().extend(replies);
            Ok(())
        }

        fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
            if let Some(error) = self.failed() {
                return Err(error);
            }
            self.reads_left.set(self.reads_left.get().saturating_sub(1));
            let mut responses = self.responses.borrow_mut();
            if responses.is_empty() {
                return Ok(0);
            }
            let response = responses.remove(0);
            assert!(
                response.len() <= buf.len(),
                "a {}-byte response into a {}-byte read: queue it in pieces",
                response.len(),
                buf.len()
            );
            buf[..response.len()].copy_from_slice(&response);
            Ok(response.len())
        }

        fn set_baud(&self, baud: u32) -> Result<()> {
            if let Some(error) = self.failed() {
                return Err(error);
            }
            self.bauds.borrow_mut().push(baud);
            Ok(())
        }

        fn transport_name(&self) -> &'static str {
            self.bridge
        }

        fn link(&self) -> Option<Link> {
            None
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// What a test feeds is what the code under test reads: a long entry
        /// used to lose its tail without a word.
        #[test]
        #[should_panic(expected = "a 5-byte response into a 4-byte read")]
        fn a_response_longer_than_the_read_is_refused() {
            let mock = MockTransport::new(vec![vec![0; 5]]);
            let _ = mock.read_timeout(&mut [0; 4], 0);
        }

        /// The reads before the failure go as usual, silent ones included,
        /// and from then on nothing gets through in either direction.
        #[test]
        fn a_failing_link_keeps_failing_once_its_reads_are_spent() {
            let mock = MockTransport::new(vec![vec![1]]).fail_after(2, Error::cable_pulled);
            let mut buf = [0; 4];
            mock.write(&[9]).unwrap();
            assert_eq!(mock.read_timeout(&mut buf, 0).unwrap(), 1);
            assert_eq!(mock.read_timeout(&mut buf, 0).unwrap(), 0);
            for _ in 0..2 {
                assert!(matches!(mock.write(&[9]), Err(Error::Hid(_))));
                assert!(matches!(mock.read_timeout(&mut buf, 0), Err(Error::Hid(_))));
                assert!(matches!(mock.set_baud(9600), Err(Error::Hid(_))));
            }
            assert!(mock.bauds.borrow().is_empty());
            assert_eq!(
                mock.written.borrow().len(),
                1,
                "a failed write goes nowhere"
            );
        }

        /// A link that is already gone has nothing to give.
        #[test]
        fn a_link_can_fail_from_the_start() {
            let mock = MockTransport::new(vec![vec![1]]).fail_after(0, || Error::LinkLost);
            assert!(matches!(
                mock.read_timeout(&mut [0; 4], 0),
                Err(Error::LinkLost)
            ));
        }

        /// Without `fail_after`, a mock with nothing left stays silent.
        #[test]
        fn a_mock_that_was_not_told_to_fail_never_does() {
            let mock = MockTransport::new(Vec::new());
            assert_eq!(mock.read_timeout(&mut [0; 4], 0).unwrap(), 0);
            mock.write(&[9]).unwrap();
        }
    }
}
