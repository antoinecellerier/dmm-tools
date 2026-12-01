//! AiLink's Bluetooth clamp-meter type: the Holdpeak HP-7200-APP clamp
//! meter, and the HP-770HC-APP multimeter, which the apps' screenshots
//! place in the same type (spec §1)
//! (`docs/research/ailink/reverse-engineered-protocol.md`).
//!
//! After AiLink's challenge/response handshake, which the Bluetooth
//! transport runs at bring-up with the frames `handshake.rs` builds (spec
//! §3), the meter notifies bare 15-byte frames: its LCD's segments and
//! annunciators, one low nibble per byte (spec §4). Nothing goes to the
//! meter after the handshake: the app sends no command that reaches its
//! measuring side (spec §7).
//!
//! - `decode.rs`: finding frames in the stream, and frame → `Measurement`
//! - `handshake.rs`: the handshake's frames, its cipher, and judging the
//!   meter's answer
//! - `capture.rs`: the capture steps
//! - `devices.rs`: the registry entry

mod capture;
pub(crate) mod decode;
pub(crate) mod devices;
// The Bluetooth transport and the tests are its users.
#[cfg_attr(not(feature = "bluetooth"), allow(dead_code))]
pub(crate) mod handshake;

/// Whether a notification is a frame (spec §4.1), for the Bluetooth
/// transport to tell which characteristic carries readings.
#[cfg(feature = "bluetooth")]
pub(crate) use decode::is_frame;

use crate::error::Result;
use crate::measurement::Measurement;
use crate::protocol::framing::{self, FrameErrorRecovery};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    CaptureStep, Delivery, DeviceFamily, DeviceProfile, Evidence, Fingerprint, MeterKeys, Probing,
    Protocol, Stability,
};
use crate::transport::Transport;
use log::debug;

/// The registry id, which the report hint names as `--device`.
pub(crate) const ID: &str = "hp7200app";

/// Log label for the read loop.
const LOG: &str = "hp7200app";

/// Report what in frame `f` no spec section covers.
fn report(f: &[u8], what: &'static str) {
    report_unknown(ID, what, format_args!("frame {f:02X?}"));
}

/// The Holdpeak HP-7200-APP and HP-770HC-APP.
pub(crate) struct AilinkProtocol {
    rx_buf: Vec<u8>,
    profile: DeviceProfile,
    /// The last frame's digit patterns ([`decode::UnknownDigits`]).
    last_digits: Option<[u8; 4]>,
}

impl AilinkProtocol {
    pub(crate) fn new() -> Self {
        Self {
            // A few notifications: frames and any A6 frame between them.
            rx_buf: Vec::with_capacity(128),
            last_digits: None,
            profile: DeviceProfile {
                id: ID,
                // Our HP-7200-APP (2026-11-03) and HP-770HC-APP-C (2026-11-17)
                // ran every capture step, and detection found both after a
                // restart (2026-12-01).
                stability: Stability::Verified,
                // No command reaches the meter (spec §7).
                supported_commands: &[],
                max_aux_values: 0,
                verification_issue: None,
                meter_keys: MeterKeys::NONE,
            },
        }
    }
}

impl Protocol for AilinkProtocol {
    fn delivery(&self) -> Delivery {
        Delivery::Streamed
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        self.rx_buf.clear();
        framing::discard_queued(transport)
    }

    fn init(&mut self, _transport: &dyn Transport) -> Result<()> {
        // The transport ran the handshake before this (spec §3.2), and the
        // meter streams from then on. The app's module commands — version,
        // clock, MTU (spec §3.4) — and its 180 s restart (spec §5.3) give a
        // reading nothing, so none is sent; the HP-7200-APP kept streaming
        // for 15 minutes without them (§5.3).
        debug!("{ID}: init (listen only)");
        Ok(())
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        // The extractor never fails, so the recovery mode and the skip
        // pattern are never used.
        let frame = framing::read_frame(
            &mut self.rx_buf,
            transport,
            decode::extract,
            |_| true,
            FrameErrorRecovery::Propagate,
            LOG,
        )?;
        // A digit half drawn comes in one frame alone (spec §4.3), so an
        // unknown one is reported only when the frame before showed the same
        // digits.
        let digits = decode::digits(&frame);
        let unknown = if self.last_digits == Some(digits) {
            decode::UnknownDigits::Report
        } else {
            decode::UnknownDigits::Log
        };
        self.last_digits = Some(digits);
        decode::decode(&frame, unknown)
    }

    /// `payload` is one 15-byte frame.
    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        decode::decode(payload, decode::UnknownDigits::Report)
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    fn capture_steps(&self) -> Vec<CaptureStep> {
        capture::steps()
    }
}

/// Detection for the HP-7200-APP and HP-770HC-APP: they stream once the
/// transport's handshake is done, so nothing is sent first.
pub(crate) static FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Ailink,
    label: "ailink stream",
    trigger: None,
    send_after: &[],
    // No checksum: the frame is matched by its nibble pattern (spec §4.1).
    checksummed: false,
    claims_info_links: false,
    recognise,
};

/// One frame anywhere in `buf`: 15 bytes whose high nibbles run 1 to F
/// (spec §4.1).
fn recognise(buf: &[u8], _probing: &Probing) -> Option<Evidence> {
    decode::first_frame(buf).map(|_| Evidence::Model {
        device: &devices::HP7200APP,
        reported_name: None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::measurement::MeasuredValue;
    use crate::protocol::{capture_reports, registry};
    use crate::transport::mock::MockTransport;
    use decode::tests::display;

    /// Parse the spec's space-separated hex.
    pub(crate) fn hex(text: &str) -> Vec<u8> {
        text.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    /// Spec §8.1: 1.234 V DC.
    pub(crate) fn example() -> Vec<u8> {
        hex("16 20 3A 4B 5D 68 7F 84 9E A0 B0 C0 D2 E0 F0")
    }

    /// 56.78 V AC, so two readings in a row tell apart.
    pub(crate) fn second() -> Vec<u8> {
        display(0x1, "5678", Some(2), false, [0, 0, 0, 0x2, 0, 0])
    }

    /// The meter's reply to the challenge (spec §8.2), as it may still
    /// arrive after the handshake.
    fn reply() -> Vec<u8> {
        hex("A6 11 24 DF AC BB F0 E7 D1 B1 D8 E2 8A 6D 88 F9 42 5C 9F 43")
    }

    fn proto() -> AilinkProtocol {
        AilinkProtocol::new()
    }

    /// Two readings, whole notifications or split anywhere, with an A6
    /// frame and junk before them, give their readings in order, silently.
    #[test]
    fn readings_arrive_in_any_pieces() {
        let stream = [reply(), vec![0x00, 0x13], example(), second()].concat();
        for size in [1, 4, 7, 15, 20, 64] {
            let mock = MockTransport::new(stream.chunks(size).map(<[u8]>::to_vec).collect());
            let mut proto = proto();
            let (first, reports) = capture_reports(|| proto.request_measurement(&mock));
            assert!(reports.is_empty(), "{reports:?}");
            let first = first.unwrap();
            assert_eq!(first.display_raw.as_deref(), Some("1.234"), "{size}");
            assert_eq!(first.mode, "DC V");
            assert_eq!(first.raw_payload, example());
            let second = proto.request_measurement(&mock).unwrap();
            assert_eq!(second.display_raw.as_deref(), Some("56.78"), "{size}");
            assert_eq!(second.mode, "AC V");
        }
    }

    /// Joining mid-frame, the cut frame is skipped for the next whole one.
    #[test]
    fn joining_mid_frame_reads_the_next_whole_one() {
        let stream = [example(), second()].concat();
        for skip in [1, 7, 14] {
            let mock = MockTransport::new(vec![stream[skip..].to_vec()]);
            let m = proto().request_measurement(&mock).unwrap();
            assert_eq!(m.display_raw.as_deref(), Some("56.78"), "{skip}");
        }
    }

    /// A frame that lost a byte is skipped for the next whole one: the
    /// HP-7200-APP sent byte 0 alone, then 13 bytes with byte 1 missing,
    /// then the next frame whole (spec §4.1; 2026-11-03, 600A≂ position).
    #[test]
    fn a_frame_missing_a_byte_is_skipped() {
        let whole = hex("1A 2E 3B 4E 5B 60 7A 85 9E A0 B0 C0 D1 E0 F0");
        let notes = vec![
            hex("1A"),
            hex("3B 4E 5B 60 7A 85 9E A0 B0 C0 D1 E0 F0"),
            whole.clone(),
        ];
        let mock = MockTransport::new(notes);
        let m = proto().request_measurement(&mock).unwrap();
        assert_eq!(m.raw_payload, whole);
    }

    #[test]
    fn parse_payload_decodes_a_frame() {
        let m = proto().parse_payload(&example()).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("1.234"));
        assert!(proto().parse_payload(&reply()).is_err());
    }

    #[test]
    fn init_writes_nothing() {
        let mock = MockTransport::new(Vec::new());
        proto().init(&mock).unwrap();
        assert!(mock.written.borrow().is_empty());
        assert!(mock.bauds.borrow().is_empty());
    }

    #[test]
    fn no_command_is_offered() {
        let mock = MockTransport::new(Vec::new());
        let mut proto = proto();
        for command in ["hold", "range", "rel", ""] {
            assert!(proto.send_command(&mock, command).is_err(), "{command}");
        }
        assert!(mock.written.borrow().is_empty());
        assert!(proto.profile().supported_commands.is_empty());
        assert_eq!(proto.delivery(), Delivery::Streamed);
    }

    fn found(buf: &[u8]) -> bool {
        recognise(buf, &Probing::default()).is_some()
    }

    #[test]
    fn recognise_takes_a_frame_anywhere() {
        assert_eq!(
            recognise(&example(), &Probing::default()),
            Some(Evidence::Model {
                device: &devices::HP7200APP,
                reported_name: None
            })
        );
        assert!(found(&[reply(), example()].concat()));
        assert!(found(
            &[vec![0x10, 0x20], second(), example()[..5].to_vec()].concat()
        ));
    }

    #[test]
    fn recognise_declines_what_is_not_a_frame() {
        assert!(!found(&example()[..14]));
        assert!(!found(&reply()));
        assert!(!found(&hex(
            "A6 11 23 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F AC"
        )));
        let mut broken = example();
        broken[9] = 0xB0;
        assert!(!found(&broken));
        assert!(!found(&[0u8; 64]));
    }

    /// A digit half drawn while the LCD redraws comes in one frame alone:
    /// no reading and no report. The same unknown digits twice running are
    /// a glyph to report. Frames from our HP-7200-APP's 2026-12-01 load run.
    #[test]
    fn a_frame_sent_mid_redraw_is_not_reported() {
        let before = hex("1A 2E 3B 40 5A 69 7F 84 9E A0 B0 C0 D1 E0 F0");
        let torn = hex("19 2E 3B 40 5B 6F 7B 8E 9B A0 B0 C0 D1 E0 F0");
        let mock = MockTransport::new(vec![[before.clone(), torn.clone(), before].concat()]);
        let mut meter = proto();
        let (read, reports) = capture_reports(|| {
            (0..3)
                .map(|_| meter.request_measurement(&mock).unwrap())
                .collect::<Vec<_>>()
        });
        assert!(reports.is_empty(), "{reports:?}");
        assert!(matches!(read[1].value, MeasuredValue::NoReading("?")));
        assert!(matches!(read[2].value, MeasuredValue::Normal(_)));

        let mock = MockTransport::new(vec![[torn.clone(), torn].concat()]);
        let mut meter = proto();
        let (_, reports) = capture_reports(|| {
            meter.request_measurement(&mock).unwrap();
            meter.request_measurement(&mock).unwrap();
        });
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("digit glyph"), "{reports:?}");
    }

    /// One entry for the two meters, found by its advertisement: the name
    /// is AiLink's SDK's, not the meter's (spec §2.1).
    #[test]
    fn registry_entry_is_the_hp7200app_and_hp770hcapp() {
        let entry = registry::find_device(ID).expect("registry entry");
        assert_eq!(entry.family, DeviceFamily::Ailink);
        assert_eq!(entry.display_name(), "Holdpeak HP-7200-APP/HP-770HC-APP");
        assert_eq!(entry.model, "HP-7200-APP/HP-770HC-APP");
        assert!(entry.bluetooth_names.is_empty());
        assert_eq!(entry.bluetooth_adverts, [devices::ADVERT]);
        assert_eq!(entry.links, [crate::BLUETOOTH]);
        assert!(entry.bluetooth_only());
        for alias in [
            "hp-7200-app",
            "HP-7200-APP",
            "holdpeak-hp-7200-app",
            "hp770hcapp",
            "hp-770hc-app",
            "HP-770HC-APP",
            "holdpeak-hp-770hc-app",
        ] {
            assert_eq!(
                registry::resolve_device(alias).map(|d| d.id),
                Some(ID),
                "{alias}"
            );
        }
        let proto = (entry.new_protocol)();
        assert_eq!(proto.profile().id, entry.id);
        assert_eq!(proto.profile().max_aux_values, 0);
        assert_eq!(proto.profile().verification_issue, None);
        assert!(std::ptr::eq(entry.fingerprint.unwrap(), &FINGERPRINT));
        // Found by its advertisement: no address to look up.
        assert!(
            !entry.activation_instructions.contains("--adapter"),
            "{}",
            entry.activation_instructions
        );
        // The HP-770HC-APP's Bluetooth is off until REL▲ is held (its
        // manual §7-12).
        assert!(
            entry
                .activation_instructions
                .contains("hold REL▲ for over 2 seconds until the Bluetooth symbol shows"),
            "{}",
            entry.activation_instructions
        );
    }

    /// Other meters' bytes on the same Bluetooth links: the UT61+ ack and
    /// name frames the detection tests use, the UT-D07B's heartbeat
    /// (`transport/ble/issc.rs`), ZOTEK's worked examples as they arrive on
    /// air (ZOTEK spec §9), the 121GW's worked example 1 (121GW spec §13),
    /// a BM78xBT notification and OWON's
    /// 6-byte frames, several times over.
    #[test]
    fn recognise_declines_other_meters() {
        use crate::protocol::framing::test_frame_be16;
        let mut ut61 = test_frame_be16(&[0xFF, 0x00]);
        ut61.extend(test_frame_be16(b"UT61E+"));
        assert!(!found(&ut61.repeat(4)));
        let heartbeat = [0xAB, 0xCD, 0x06, 0xAA, 0xAA, 0x6E, 0x67, 0x03, 0xA7];
        assert!(!found(&[heartbeat; 20].concat()));
        let zotek: [&[u8]; 4] = [
            &[
                0x1B, 0x84, 0x70, 0x41, 0x08, 0x5C, 0x7D, 0x7F, 0x66, 0xFA, 0x3A,
            ],
            &[0x1B, 0x84, 0x72, 0xF3, 0x2F, 0x2E, 0xE9, 0xD6, 0x66, 0xAA],
            &[0x1B, 0x84, 0x71, 0x15, 0x3C, 0x2B, 0xD9, 0xFA, 0x66, 0xA9],
            &[
                0x1B, 0x84, 0x77, 0x51, 0xF2, 0x2A, 0xC9, 0x9A, 0xA1, 0x6D, 0x75, 0x5F, 0x5F, 0xA6,
                0x33, 0x14, 0x20, 0x1A, 0xAA,
            ],
        ];
        assert!(!found(&[zotek.concat(), zotek.concat()].concat()));
        let gw121: [u8; 19] = [
            0xF2, 0x12, 0x61, 0x23, 0x45, 0x01, 0x00, 0x30, 0x39, 0x64, 0x01, 0x00, 0xF3, 0x00,
            0x00, 0x0C, 0x40, 0x00, 0x35,
        ];
        assert!(!found(&[gw121; 8].concat()));
        // BM78xBT spec §10's information packet and example 1's reading,
        // padded to a whole notification.
        let mut bm78xbt = vec![
            0xFF, 0x01, 0x18, 0x04, 0x01, 0x02, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0x00, 0x00,
            0x00, 0x00, 0x04, 0x00, 0x00, 0x01, 0xFC, 0x94, 0xFF, 0x03, 0xFF, 0x02, 0x20, 0x05,
            0x01, 0x00, 0x00, 0x01, 0xFA, 0x78, 0x85, 0x03, 0x3A, 0x35, 0x10, 0x40, 0x00, 0x01,
            0x03, 0x00, 0x01, 0xC7, 0xCF, 0xFF, 0x01, 0x00, 0x02, 0x05, 0x76, 0xC3, 0xFF, 0x03,
        ];
        bm78xbt.resize(152, 0);
        assert!(!found(&bm78xbt.repeat(4)));
        let owon = crate::protocol::owon::frame::tests::stream();
        assert!(!found(&owon.repeat(3)));
    }
}
