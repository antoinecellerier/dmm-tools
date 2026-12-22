//! UT8803/UT8803E bench multimeter protocol.
//!
//! Streaming protocol: the meter streams 21-byte measurement frames
//! continuously, unprompted; the host sends nothing. The frame rate is
//! unmeasured.
//!
//! Frame format:
//!
//! ```text
//! AB CD [byte2] 02 [mode] [range] [byte6] [display x5]
//!   [flags0 x2] [flags1 x2] [flags2 x2] [flags3] [chk_hi] [chk_lo]
//! ```
//!
//! See docs/research/ut8803/reverse-engineered-protocol.md

pub(crate) mod devices;
pub(crate) mod frame;

use crate::error::{Error, Result};
use crate::flags::StatusFlags;
use crate::measurement::{MeasuredValue, Measurement};
use crate::protocol::framing::{self, FrameErrorRecovery};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    DeviceFamily, DeviceProfile, Evidence, Fingerprint, MeterKeys, Probing, Protocol, Stability,
    check_len, display_number, spells_ol, unknown_mode, unknown_scale,
};
use crate::transport::Transport;
use log::debug;
use std::borrow::Cow;

/// UT8803 position coding → mode label (programming manual §4.2).
const POSITION_TABLE: &[(u8, &str)] = &[
    (0x00, "AC V"),
    (0x01, "DC V"),
    (0x02, "AC µA"),
    (0x03, "AC mA"),
    (0x04, "AC A"),
    (0x05, "DC µA"),
    (0x06, "DC mA"),
    (0x07, "DC A"),
    (0x08, "Ω"),
    (0x09, "Continuity"),
    (0x0A, "Diode"),
    (0x0B, "Inductance"),
    (0x0C, "Inductance Q"),
    (0x0D, "Inductance R"),
    (0x0E, "Capacitance"),
    (0x0F, "Capacitance D"),
    (0x10, "Capacitance R"),
    (0x11, "hFE"),
    (0x12, "SCR"),
    (0x13, "°C"),
    (0x14, "°F"),
    (0x15, "Hz"),
    (0x16, "Duty %"),
];

/// Every label the parser produces: the position table's modes. It names
/// no range.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    for &(_, mode) in POSITION_TABLE {
        out.add(crate::text::TextKind::Mode, mode, devices::UT8803.id);
    }
}

const UT8803_COMMANDS: &[&str] = &[];

/// Display unit (magnitude prefix + base unit) for a (mode, range) pair.
///
/// The display value is range-relative — e.g. 5.999 on Ω range 1 means
/// 5.999 kΩ — so the unit must carry the magnitude prefix. Base units per
/// mode from the vendor's base-unit lookup (spec §2.3: 2=Ω also
/// for IndR/CapR ESR sub-modes, default 0xF=no unit for IndQ/CapD);
/// prefixes per (mode, range) from its prefix lookup (spec §2.3:
/// 0=n, 1=µ, 2=m, 3=none, 4=k, 5=M). That lookup gives no prefix for Ω and Hz
/// at range 6 as at range 0, and milli for capacitance above range 5.
/// `range_idx` is 0 to 6, all the vendor accepts.
fn display_unit(mode_byte: u8, range_idx: u8) -> &'static str {
    match mode_byte {
        // V: range 0 = mV, others V
        0x00 | 0x01 => {
            if range_idx == 0 {
                "mV"
            } else {
                "V"
            }
        }
        0x02 | 0x05 => "µA",
        0x03 | 0x06 => "mA",
        0x04 | 0x07 => "A",
        // Ω, Continuity, Inductance R (ESR), Capacitance R (ESR)
        0x08 | 0x09 | 0x0D | 0x10 => match range_idx {
            1..=3 => "kΩ",
            4..=5 => "MΩ",
            _ => "Ω",
        },
        0x0A | 0x12 => "V",
        // Inductance: 600µH, then 6-600mH, then 6-100H (spec §2.3, §5).
        0x0B => match range_idx {
            0 => "µH",
            1..=3 => "mH",
            _ => "H",
        },
        // Inductance Q / Capacitance D: dimensionless
        0x0C | 0x0F => "",
        0x0E => match range_idx {
            0..=2 => "nF",
            3..=5 => "µF",
            _ => "mF",
        },
        // hFE: unit type 8, β (spec §4.4; programming manual, "unit is β").
        0x11 => "β",
        0x13 => "°C",
        0x14 => "°F",
        0x15 => match range_idx {
            1..=3 => "kHz",
            4..=5 => "MHz",
            _ => "Hz",
        },
        0x16 => "%",
        _ => "",
    }
}

/// The bits the vendor reads in frame bytes 14-18 (payload[12..=16]), per
/// docs/research/ut8803/reverse-engineered-protocol.md §2.3:
/// - 14: HOLD, over-range, OL, sign (bits 0-3)
/// - 15: REL, AUTO, error (bits 0-2)
/// - 16: MIN, MAX, decimal position (bits 0-3)
/// - 17: inductance test frequency, serial/parallel (bits 0-2)
/// - 18: diode direction left-to-right, right-to-left (bits 0-1)
const FLAG_BYTE_MASKS: [u8; 5] = [0x0F, 0x07, 0x0F, 0x07, 0x03];

/// Bits of a flag byte that are not reported even though the vendor never
/// reads them: the range byte carries a 0x30 ASCII prefix, and so do the
/// UT61E+'s flag bytes, so these may too. Until a capture settles it, a
/// prefix must not make every session report.
const POSSIBLE_ASCII_PREFIX: u8 = 0x30;

/// Whether a mode measures a DC quantity, per the vendor's AC/DC lookup
/// (spec §2.3: AC = modes 0x00/0x02-0x04,
/// DC = 0x01/0x05-0x07).
fn mode_is_dc(mode_byte: u8) -> bool {
    matches!(mode_byte, 0x01 | 0x05..=0x07)
}

/// Protocol implementation for the UT8803/UT8803E bench multimeter.
pub(crate) struct Ut8803Protocol {
    rx_buf: Vec<u8>,
    profile: DeviceProfile,
}

impl Default for Ut8803Protocol {
    fn default() -> Self {
        Self::new()
    }
}

impl Ut8803Protocol {
    pub(crate) fn new() -> Self {
        Self {
            rx_buf: Vec::with_capacity(128),
            profile: DeviceProfile {
                id: "ut8803",
                stability: Stability::Experimental,
                supported_commands: UT8803_COMMANDS,
                max_aux_values: 0,
                verification_issue: Some(3),
                meter_keys: MeterKeys::NONE,
            },
        }
    }
}

impl Protocol for Ut8803Protocol {
    fn delivery(&self) -> crate::protocol::Delivery {
        crate::protocol::Delivery::Streamed
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        self.rx_buf.clear();
        crate::protocol::framing::discard_queued(transport)
    }

    fn init(&mut self, _transport: &dyn Transport) -> Result<()> {
        // No trigger byte: the vendor's CP2110 init path (spec §1.3)
        // configures the UART and reads — it never writes. The 0x5A trigger
        // we previously sent here belongs to the QinHeng/CH9325 init path for
        // other meters (spec §1.3). Whether the UT8803 tolerates a stray 0x5A
        // is untested on hardware.
        debug!("ut8803: init (no trigger byte; meter streams unprompted)");
        Ok(())
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        let payload = framing::read_frame(
            &mut self.rx_buf,
            transport,
            frame::extract_frame_ut8803,
            |_| true,
            FrameErrorRecovery::SkipAndRetry {
                header: &framing::HEADER,
            },
            "ut8803",
        )?;
        parse_measurement(&payload)
    }

    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        parse_measurement(payload)
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    fn capture_steps(&self) -> Vec<crate::protocol::CaptureStep> {
        use crate::protocol::steps::{self, Ohms, Volts};
        use crate::protocol::{CaptureStep, Expect, Need};

        // The dial legends and keys are the UT8803E user manual's: one V≂
        // position and one each for µA, mA and A, where SELECT picks DC or
        // AC; SELECT also steps the Ω position through resistance, diode
        // and continuity, hFE/SCR, °C/°F and Hz/% (manual §VIII, p.9-20).
        // DC and AC are LCD symbols of their own (display items 21-22).
        let [dcv, dcv_short, dcv_negative, ohm, ohm_body, ohm_short] = steps::gate_steps(
            Volts::DcV,
            CaptureStep::basic(
                "dcv",
                "Set meter to DC V: V≂ on the dial, then SELECT until DC shows",
            ),
            Ohms::Word,
            CaptureStep::basic(
                "ohm",
                "Set meter to Resistance: Ω on the dial, then SELECT until Ω shows. \
                 Leave leads open (should show OL).",
            ),
        );

        // All 23 UT8803 position codes (modes 0x00-0x16)
        vec![
            dcv,
            dcv_short,
            dcv_negative,
            CaptureStep::basic("acv", "V≂: press SELECT until AC shows (AC V)")
                .expect(Expect::mode("AC V")),
            CaptureStep::basic(
                "dcua",
                "Set meter to DC µA: µA≂ on the dial, then SELECT until DC shows",
            )
            .expect(Expect::mode("DC µA")),
            CaptureStep::basic(
                "dcma",
                "Set meter to DC mA: mA≂ on the dial, then SELECT until DC shows",
            )
            .expect(Expect::mode("DC mA")),
            CaptureStep::basic(
                "dca",
                "Set meter to DC A: A≂ on the dial, then SELECT until DC shows",
            )
            .expect(Expect::mode("DC A")),
            CaptureStep::basic(
                "acua",
                "Set meter to AC µA: µA≂ on the dial, then SELECT until AC shows",
            )
            .expect(Expect::mode("AC µA")),
            CaptureStep::basic(
                "acma",
                "Set meter to AC mA: mA≂ on the dial, then SELECT until AC shows",
            )
            .expect(Expect::mode("AC mA")),
            CaptureStep::basic(
                "aca",
                "Set meter to AC A: A≂ on the dial, then SELECT until AC shows",
            )
            .expect(Expect::mode("AC A")),
            ohm,
            ohm_body,
            ohm_short,
            CaptureStep::basic(
                "cont",
                "Ω position: press SELECT until •))) shows (continuity)",
            )
            .expect(Expect::mode("Continuity")),
            CaptureStep::basic(
                "diode",
                "Ω position: press SELECT until the diode symbol shows",
            )
            .expect(Expect::mode("Diode")),
            CaptureStep::basic("ind", "Set meter to Inductance: L on the dial")
                .expect(Expect::mode("Inductance")),
            // L and C each report three sub-measurements (spec §6.5: code 13
            // is "Inductance, incl. Q and R"); the DQR key steps them, and a
            // long press returns to L or C (manual p.14-15). The display
            // names them D, Q and R (display item 19).
            CaptureStep::basic("ind_q", "Inductance: press DQR until Q shows")
                .expect(Expect::mode("Inductance Q")),
            CaptureStep::basic(
                "ind_r",
                "Inductance: press DQR until R shows. Long-press DQR afterwards to \
                 return to L.",
            )
            .expect(Expect::mode("Inductance R")),
            CaptureStep::basic("cap", "Set meter to Capacitance: ⊣⊢ on the dial")
                .expect(Expect::mode("Capacitance")),
            CaptureStep::basic("cap_d", "Capacitance: press DQR until D shows")
                .expect(Expect::mode("Capacitance D")),
            CaptureStep::basic(
                "cap_r",
                "Capacitance: press DQR until R shows. Long-press DQR afterwards to \
                 return to capacitance.",
            )
            .expect(Expect::mode("Capacitance R")),
            // hFE, SCR and temperature read through the UT-S03A
            // multi-function socket (manual §VI, p.16-18).
            CaptureStep::basic(
                "hfe",
                "Set meter to hFE: the UT-S03A multi-function socket plugged in, SCR/hFE \
                 on the dial, then SELECT until hFE shows; a transistor in the socket \
                 (B, E, C)",
            )
            .needs(&[Need::Transistor])
            .expect(Expect::mode("hFE")),
            CaptureStep::basic(
                "scr",
                "SCR/hFE position: press SELECT until SCR shows; a thyristor in the \
                 multi-function socket (G, A, K)",
            )
            .needs(&[Need::Scr])
            .expect(Expect::mode("SCR")),
            CaptureStep::basic(
                "tempc",
                "Set meter to temperature: °C°F on the dial, then SELECT until °C shows; \
                 the thermocouple in the multi-function socket",
            )
            .needs(&[Need::Thermocouple])
            .expect(Expect::mode("°C")),
            CaptureStep::basic("tempf", "Temperature: press SELECT until °F shows")
                .needs(&[Need::Thermocouple])
                .expect(Expect::mode("°F")),
            CaptureStep::basic(
                "hz",
                "Set meter to Frequency: Hz% on the dial, then SELECT until Hz shows",
            )
            .expect(Expect::mode("Hz")),
            CaptureStep::basic(
                "duty",
                "Hz% position: press SELECT until % shows (duty cycle)",
            )
            .expect(Expect::mode("Duty %")),
        ]
    }
}

/// Parse a UT8803 measurement payload (17 bytes = frame bytes 2..19).
///
/// Layout (spec §2.3):
/// - byte 0:    (frame byte 2, part of mode word, not directly consumed)
/// - byte 1:    type byte (0x02 = measurement, already verified by framing)
/// - byte 2:    mode byte (raw, 0x00-0x16)
/// - byte 3:    range byte (has 0x30 prefix, mask with -0x30, max 6)
/// - byte 4:    (included in checksum, not parsed — reserved/padding)
/// - bytes 5-9: display (5 raw bytes)
/// - bytes 10-11: (included in checksum, not read by the vendor)
/// - bytes 12-16: status flags, bits per [`FLAG_BYTE_MASKS`]
///
/// Data outside the spec — mode, range, display or flag bits — is reported
/// through `report_unknown`.
pub(crate) fn parse_measurement(payload: &[u8]) -> Result<Measurement> {
    check_len("ut8803", payload, 17)?;

    let mode_byte = payload[2];
    let range_raw = payload[3];
    // The vendor rejects a range byte outside 0x30-0x36: it subtracts 0x30
    // with wrap-around and requires at most 6
    // (docs/research/ut8803/reverse-engineered-protocol.md §2.3). Here, and
    // not beside the other fields, so a bad display byte can't hide the report.
    let unit = if (0x30..=0x36).contains(&range_raw) {
        display_unit(mode_byte, range_raw - 0x30)
    } else if (1..=6).all(|range| display_unit(mode_byte, range) == display_unit(mode_byte, 0)) {
        // The range can't change this mode's unit, so nothing is in doubt.
        report_unknown("ut8803", "range byte", format_args!("{range_raw:#04x}"));
        display_unit(mode_byte, 0)
    } else {
        unknown_scale("ut8803", "range byte", format_args!("{range_raw:#04x}"))
    };
    let display_bytes = &payload[5..10];

    // Parse mode. The vendor rejects a mode byte above 0x16, the last
    // position code (spec §2.3, §4.2).
    let mode: Cow<'static, str> =
        if let Some(&(_, name)) = POSITION_TABLE.iter().find(|(code, _)| *code == mode_byte) {
            Cow::Borrowed(name)
        } else {
            report_unknown("ut8803", "mode byte", format_args!("{mode_byte:#04x}"));
            unknown_mode(mode_byte)
        };

    // Parse display value: 5 raw ASCII bytes the vendor parser appends to a
    // string and converts to a float (spec §2.3). Validate that every byte
    // is in the character set a numeric-or-"OL" display can produce; a byte
    // outside that set means the frame is malformed and should be surfaced
    // as a parse error rather than silently smuggled past
    // `String::from_utf8_lossy` as U+FFFD, which would mask real corruption
    // during HW verification.
    for (i, &b) in display_bytes.iter().enumerate() {
        let allowed = b == 0x00
            || b == b' '
            || b == b'+'
            || b == b'-'
            || b == b'.'
            || b.is_ascii_digit()
            || b == b'O'
            || b == b'L';
        if !allowed {
            // Display bytes are frame bytes 7-11 (spec §2.3).
            report_unknown(
                "ut8803",
                "display byte",
                format_args!("frame byte {} = {b:#04x}", 7 + i),
            );
            return Err(Error::invalid_response(
                format!("ut8803 invalid display byte {b:#04x} in {display_bytes:02X?}"),
                payload,
            ));
        }
    }
    // All bytes validated as ASCII; construct string without the lossy path.
    // Null padding is dropped so the numeric parse below sees a clean string.
    let display_str: String = display_bytes
        .iter()
        .filter(|&&b| b != 0x00)
        .map(|&b| b as char)
        .collect();
    let display_trimmed: String = display_str.chars().filter(|c| !c.is_whitespace()).collect();

    // Flag bit positions from the vendor's UT8803 parser (spec §2.3), which
    // builds a 32-bit status word and names each bit in its debug output
    // (`isauto` = bit 6, `ismax` = bit 28, ...). Each bit's source byte:
    //
    //   HOLD (D31) ← frame byte 14 bit 0 = payload[12] & 0x01
    //   OL   (D7)  ← frame byte 14 bit 2 = payload[12] & 0x04
    //   Sign (D19) ← frame byte 14 bit 3 = payload[12] & 0x08
    //   REL  (D30) ← frame byte 15 bit 0 = payload[13] & 0x01
    //   AUTO (D6)  ← frame byte 15 bit 1 = payload[13] & 0x02, **inverted**
    //                (the vendor sets AUTO when the bit is clear)
    //   MIN  (D29) ← frame byte 16 bit 0 = payload[14] & 0x01
    //   MAX  (D28) ← frame byte 16 bit 1 = payload[14] & 0x02
    //
    // See docs/research/ut8803/reverse-engineered-protocol.md §2.3 for the
    // full derivation. The other bits the vendor reads (over-range, error,
    // decimal position, inductance test frequency, serial/parallel, diode
    // direction) are not surfaced.
    let flags1_lo = payload[12];
    let flags1_hi = payload[13];
    let flags2_lo = payload[14];

    // Any other bit in frame bytes 14-18 is one the vendor never reads
    // (spec §2.3, payload layout), bar a possible ASCII prefix.
    for (i, (&b, mask)) in payload[12..=16].iter().zip(FLAG_BYTE_MASKS).enumerate() {
        if b & !(mask | POSSIBLE_ASCII_PREFIX) != 0 {
            report_unknown(
                "ut8803",
                "status bits",
                format_args!("frame byte {} = {b:#04x}", 14 + i),
            );
        }
    }

    let hold = flags1_lo & 0x01 != 0;
    let overload = flags1_lo & 0x04 != 0;
    let negative = flags1_lo & 0x08 != 0;
    let rel = flags1_hi & 0x01 != 0;
    let auto_range = flags1_hi & 0x02 == 0; // inverted: clear = AUTO active
    let min_flag = flags2_lo & 0x01 != 0;
    let max_flag = flags2_lo & 0x02 != 0;

    let flags = StatusFlags {
        hold,
        rel,
        min: min_flag,
        max: max_flag,
        auto_range,
        low_battery: false, // D15, would need to extract from status word
        hv_warning: false,
        dc: mode_is_dc(mode_byte),
        peak_max: false,
        peak_min: false,
        ..Default::default()
    };

    // A zero for the `O` is a precaution: what this field holds is unverified,
    // and the display check above lets digits, `O` and `L` through.
    let spelled_ol = display_trimmed.contains('L') && spells_ol(&display_trimmed.replace('0', "O"));
    let value = if overload || spelled_ol {
        MeasuredValue::Overload
    } else {
        match display_number("ut8803", &display_trimmed) {
            // The vendor parser (spec §2.3) checks status-word bit
            // 19 and negates the parsed float when set. `-abs` keeps the
            // reading negative whether or not the field spells the minus.
            MeasuredValue::Normal(v) if negative => MeasuredValue::Normal(-v.abs()),
            value => value,
        }
    };
    // Every display and export path prefers `display_raw` for a normal
    // value, so the sign bit goes into the digits too, as on the UT8802.
    // On the OL bit the meter shows OL (spec §3.2, D7), so digits beside it
    // are not its screen: with none, every renderer falls back to OL. An OL
    // the field spells itself, or text we can't read, is the meter's own
    // and stays.
    let display_raw = match value {
        MeasuredValue::Normal(_) if negative && !display_trimmed.starts_with('-') => Some(format!(
            "-{}",
            display_str.trim_start().trim_start_matches('+')
        )),
        MeasuredValue::Overload if overload && !spelled_ol => None,
        _ => Some(display_str),
    };

    Ok(Measurement {
        mode,
        mode_raw: mode_byte as u16,
        // Unmasked (0x31 for range 1), like vc8x0's; nothing reads it as an
        // index until a UT8803 spec table does.
        range_raw,
        unit: Cow::Borrowed(unit),
        display_raw,
        flags,
        // `range_label` keeps the default empty string: labelling a UT8803
        // range would need the full range table, which we don't have.
        ..Measurement::from_payload(payload, value)
    })
}

/// Detection for the UT8803.
///
/// The meter streams unprompted, so it is identified in whichever window it
/// first speaks and needs no trigger of its own. Its 21-byte frame carries a
/// 16-bit checksum, which is what ranks its claim above an unchecksummed one
/// or a bare UT61+ reading (`docs/detection-design.md`, "Evidence
/// strength").
pub(crate) static FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Ut8803,
    label: "ut8803 stream",
    trigger: None,
    send_after: &[],
    checksummed: true,
    claims_info_links: false,
    recognise,
};

fn recognise(buf: &[u8], _probing: &Probing) -> Option<Evidence> {
    for start in framing::abcd_header_offsets(buf) {
        // Only a measurement frame identifies the meter. Checking the type
        // first also keeps another AB CD meter's bytes, which can pass the
        // checksum by chance, from being reported as a UT8803 frame type.
        if buf.get(start + 3) != Some(&0x02) {
            continue;
        }
        if matches!(frame::extract_frame_ut8803(&buf[start..]), Ok(Some(_))) {
            return Some(Evidence::Model {
                device: &devices::UT8803,
                reported_name: None,
            });
        }
    }
    None
}

/// Every unit a reading of this family can carry, for
/// [`crate::protocol::all_units`].
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    for mode in 0..=u8::MAX {
        for range in 0..=6 {
            out.insert(display_unit(mode, range));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::capture_reports;
    use crate::protocol::test_support::{assert_driver_contract, assert_flag_bits, snapshot};
    use crate::transport::mock::MockTransport;
    use frame::test_frame_ut8803;

    /// A 21-byte frame around a 17-byte payload.
    fn wire(payload: &[u8]) -> Vec<u8> {
        test_frame_ut8803(payload.try_into().expect("17 bytes"))
    }

    /// After a pause the next frame is a new one, and a replay reads a
    /// payload the way the stream did.
    #[test]
    fn a_discard_drops_held_and_queued_frames() {
        let x = wire(&make_payload(0x01, 0x01, b"12.34", 0x00, 0x00, 0x00));
        let y = make_payload(0x00, 0x01, b" 5.67", 0x00, 0x00, 0x00);
        let read = assert_driver_contract(
            &mut Ut8803Protocol::new(),
            vec![x.repeat(2)],
            vec![x],
            vec![wire(&y)],
        );
        assert_eq!(read.raw_payload, y);
    }

    /// A whole frame of a type the spec doesn't list is reported once and
    /// skipped for the reading behind it, however the bytes arrive.
    #[test]
    fn a_frame_of_another_type_is_skipped_for_the_next_reading() {
        let mut other = make_payload(0x01, 0x01, b"12.34", 0x00, 0x00, 0x00);
        other[1] = 0x05;
        let reading = make_payload(0x00, 0x01, b" 5.67", 0x00, 0x00, 0x00);
        let stream = [wire(&other), wire(&reading)].concat();
        for responses in [
            vec![stream.clone()],
            stream.chunks(1).map(<[u8]>::to_vec).collect(),
        ] {
            let mock = MockTransport::new(responses);
            let (m, reports) = capture_reports(|| Ut8803Protocol::new().request_measurement(&mock));
            assert_eq!(m.unwrap().raw_payload, reading);
            assert_eq!(reports, ["ut8803: unrecognised frame type: 0x05"]);
        }
    }

    fn make_payload(
        mode: u8,
        range: u8,
        display: &[u8; 5],
        flags1_lo: u8,
        flags1_hi: u8,
        _flags3: u8,
    ) -> Vec<u8> {
        make_payload_full(mode, range, display, flags1_lo, flags1_hi, 0x00)
    }

    fn make_payload_full(
        mode: u8,
        range: u8,
        display: &[u8; 5],
        flags1_lo: u8,
        flags1_hi: u8,
        flags2_lo: u8,
    ) -> Vec<u8> {
        vec![
            0x00,         // byte 0 (frame byte 2)
            0x02,         // byte 1 (type = measurement)
            mode,         // byte 2 (mode)
            range | 0x30, // byte 3 (range with 0x30 prefix)
            0x00,         // byte 4 (reserved)
            display[0],   // bytes 5-9 (display)
            display[1],
            display[2],
            display[3],
            display[4],
            0x00,
            0x00, // bytes 10-11 (flags0)
            flags1_lo,
            flags1_hi, // bytes 12-13 (flags1)
            flags2_lo,
            0x00, // bytes 14-15 (flags2)
            0x00, // byte 16 (flags3)
        ]
    }

    /// The one payload whose every parsed field is pinned, `range_raw`
    /// included: this family stores it unmasked (0x31 for range 1).
    #[test]
    fn parse_dcv() {
        let payload = make_payload(0x01, 0x01, b"12.34", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x31
value=Normal(12.34)
unit=V
range_label=
display_raw=Some("12.34")
flags=auto_range,dc
aux=0
raw_payload=17"#
        );
    }

    #[test]
    fn parse_acv() {
        let payload = make_payload(0x00, 0x01, b" 5.67", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "AC V");
        assert_eq!(m.unit, "V");
        assert!(!m.flags.dc);
    }

    #[test]
    fn parse_ohm() {
        // Range 1 is the kΩ range: the display value is range-relative,
        // so the unit must carry the vendor's magnitude prefix
        // (spec §2.3).
        let payload = make_payload(0x08, 0x01, b"123.4", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "Ω");
        assert_eq!(m.unit, "kΩ");
    }

    /// Every mode's unit on every range the vendor accepts (spec §2.3, §5).
    #[test]
    fn display_unit_per_mode_and_range() {
        let ohm = ["Ω", "kΩ", "kΩ", "kΩ", "MΩ", "MΩ", "Ω"];
        let rows: [(&[u8], [&str; 7]); 15] = [
            (&[0x00, 0x01], ["mV", "V", "V", "V", "V", "V", "V"]),
            (&[0x02, 0x05], ["µA"; 7]),
            (&[0x03, 0x06], ["mA"; 7]),
            (&[0x04, 0x07], ["A"; 7]),
            (&[0x08, 0x09, 0x0D, 0x10], ohm),
            (&[0x0A, 0x12], ["V"; 7]),
            (&[0x0B], ["µH", "mH", "mH", "mH", "H", "H", "H"]),
            (&[0x0C, 0x0F], [""; 7]),
            (&[0x0E], ["nF", "nF", "nF", "µF", "µF", "µF", "mF"]),
            (&[0x11], ["β"; 7]),
            (&[0x13], ["°C"; 7]),
            (&[0x14], ["°F"; 7]),
            (&[0x15], ["Hz", "kHz", "kHz", "kHz", "MHz", "MHz", "Hz"]),
            (&[0x16], ["%"; 7]),
            (&[0x17, 0xFF], [""; 7]),
        ];
        for (modes, units) in rows {
            for &mode in modes {
                for (range, unit) in units.iter().enumerate() {
                    assert_eq!(
                        display_unit(mode, range as u8),
                        *unit,
                        "{mode:#04x} {range}"
                    );
                }
            }
        }
    }

    #[test]
    fn display_unit_magnitude_prefixes() {
        // Spot-check the (mode, range) → prefixed-unit table against
        // the vendor's prefix and base-unit lookups (spec §2.3).
        assert_eq!(display_unit(0x01, 0), "mV"); // V range 0 = mV
        assert_eq!(display_unit(0x08, 0), "Ω");
        assert_eq!(display_unit(0x08, 4), "MΩ");
        assert_eq!(display_unit(0x0D, 2), "kΩ"); // Inductance R = ESR in Ω
        assert_eq!(display_unit(0x10, 0), "Ω"); // Capacitance R = ESR in Ω
        assert_eq!(display_unit(0x0C, 0), ""); // Inductance Q: unitless
        assert_eq!(display_unit(0x0F, 0), ""); // Capacitance D: unitless
        assert_eq!(display_unit(0x0B, 0), "µH");
        assert_eq!(display_unit(0x0B, 1), "mH");
        assert_eq!(display_unit(0x0B, 4), "H");
        assert_eq!(display_unit(0x0E, 0), "nF");
        assert_eq!(display_unit(0x0E, 3), "µF");
        assert_eq!(display_unit(0x0E, 6), "mF");
        assert_eq!(display_unit(0x15, 0), "Hz");
        assert_eq!(display_unit(0x15, 2), "kHz");
        assert_eq!(display_unit(0x15, 5), "MHz");
        assert_eq!(display_unit(0x02, 0), "µA");
        assert_eq!(display_unit(0x07, 0), "A");
    }

    #[test]
    fn parse_unknown_mode_permissive() {
        let payload = make_payload(0x20, 0x00, b" 1.23", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Unknown(0x20)
mode_raw=0x20
range_raw=0x30
value=Normal(1.23)
unit=
range_label=
display_raw=Some(" 1.23")
flags=auto_range
aux=0
raw_payload=17"#
        );
    }

    #[test]
    fn parse_overload_flag() {
        // OL = payload[12] bit 2 (D7 of the status word)
        let payload = make_payload(0x08, 0x00, b"    0", 0x04, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Ω
mode_raw=0x08
range_raw=0x30
value=Overload
unit=Ω
range_label=
display_raw=None
flags=auto_range
aux=0
raw_payload=17"#
        );
        // With the bit set, a field that spells OL keeps its text.
        let m = parse_measurement(&make_payload(0x08, 0x00, b"   OL", 0x04, 0x00, 0x00)).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload), "{:?}", m.value);
        assert_eq!(m.display_raw.as_deref(), Some("   OL"));
    }

    /// Each documented bit of the status bytes (payload 12-16, per
    /// `FLAG_BYTE_MASKS`) alone against the whole flag set: HOLD is 12 bit
    /// 0, REL 13 bit 0, 13 bit 1 the inverted AUTO, MIN and MAX 14 bits 0
    /// and 1. Over-range, OL, the sign, the error bit, the decimal position,
    /// the inductance and diode bits set no flag. Mode 0x01 is DC V.
    #[test]
    fn each_status_bit_sets_its_own_flag() {
        use crate::flags::Flag::*;
        use crate::protocol::test_support::FlagBits;
        let base = StatusFlags {
            auto_range: true,
            dc: true,
            ..Default::default()
        };
        let tables: [(usize, u32, FlagBits); 5] = [
            (12, 0x0F, &[(0x01, &[Hold])]),
            (13, 0x07, &[(0x01, &[Rel]), (0x02, &[AutoRange])]),
            (14, 0x0F, &[(0x01, &[Min]), (0x02, &[Max])]),
            (15, 0x07, &[]),
            (16, 0x03, &[]),
        ];
        for (byte, sweep, table) in tables {
            assert_flag_bits(sweep, base, table, |bit| {
                let mut payload = make_payload(0x01, 0x00, b" 1.23", 0x00, 0x00, 0x00);
                payload[byte] = bit as u8;
                parse_measurement(&payload).unwrap().flags
            });
        }
    }

    #[test]
    fn parse_negative_value() {
        // Sign = payload[12] bit 3 (D19 of the status word); vendor negates
        // the parsed float when set.
        // Display and export render `display_raw`, so the sign has to reach
        // the digits as well, whether or not the field spells it.
        for (display, value, raw) in [
            (b"12.34", -12.34, "-12.34"),
            (b"-12.3", -12.3, "-12.3"),
            (b"+1.23", -1.23, "-1.23"),
            (b"  123", -123.0, "-123"),
        ] {
            let payload = make_payload(0x01, 0x00, display, 0x08, 0x00, 0x00);
            let m = parse_measurement(&payload).unwrap();
            assert!(
                matches!(m.value, MeasuredValue::Normal(v) if (v - value).abs() < 1e-6),
                "{display:?}: {:?}",
                m.value
            );
            assert_eq!(m.display_raw.as_deref(), Some(raw), "{display:?}");
        }
    }

    #[test]
    fn parse_negative_overload_keeps_the_text() {
        let payload = make_payload(0x01, 0x00, b"   OL", 0x08, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload));
        assert_eq!(m.display_raw.as_deref(), Some("   OL"));
    }

    /// Every length short of the 17-byte payload is refused, not indexed.
    #[test]
    fn parse_payload_too_short() {
        let payload = make_payload(0x01, 0x00, b" 1.23", 0x00, 0x00, 0x00);
        assert_eq!(payload.len(), 17);
        assert!(parse_measurement(&payload).is_ok());
        for len in 0..payload.len() {
            assert!(
                matches!(
                    parse_measurement(&payload[..len]),
                    Err(crate::error::Error::InvalidResponse { .. })
                ),
                "{len} bytes"
            );
        }
    }

    #[test]
    fn parse_all_valid_modes() {
        for (code, name) in POSITION_TABLE {
            let payload = make_payload(*code, 0x00, b" 1.00", 0x00, 0x00, 0x00);
            let m = parse_measurement(&payload).unwrap();
            assert_eq!(m.mode, *name, "mode {code:#04x}");
        }
    }

    #[test]
    fn mode_raw_preserved() {
        let payload = make_payload(0x15, 0x00, b" 50.0", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode_raw, 0x15);
        assert_eq!(m.mode, "Hz");
    }

    #[test]
    fn display_raw_preserved() {
        let payload = make_payload(0x01, 0x00, b"12.34", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("12.34"));
    }

    #[test]
    fn display_overload_string() {
        // "   OL" is explicitly allowed by the validator
        let payload = make_payload(0x09, 0x00, b"   OL", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Continuity
mode_raw=0x09
range_raw=0x30
value=Overload
unit=Ω
range_label=
display_raw=Some("   OL")
flags=auto_range
aux=0
raw_payload=17"#
        );
    }

    /// Text the parser can't read is no reading but keeps the meter's own
    /// characters: only the OL bit's digits are dropped.
    #[test]
    fn unreadable_display_text_keeps_its_characters() {
        let payload = make_payload(0x01, 0x00, b" ----", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert!(matches!(m.value, MeasuredValue::NoReading("?")));
        assert_eq!(m.display_raw.as_deref(), Some(" ----"));
    }

    /// The field can spell OL without the OL bit, with a point among the
    /// letters or a zero for the `O`.
    #[test]
    fn overload_spelled_in_the_field_reads_as_overload() {
        for display in [b"   OL", b"  .OL", b"  O.L", b"  OL.", b"   0L", b"  0.L"] {
            let payload = make_payload(0x01, 0x00, display, 0x00, 0x00, 0x00);
            let m = parse_measurement(&payload).unwrap();
            assert!(matches!(m.value, MeasuredValue::Overload), "{display:?}");
        }
    }

    #[test]
    fn display_null_padding_dropped() {
        // Trailing nulls are treated as padding, not data.
        let payload = make_payload(0x01, 0x00, b"1.2\0\0", 0x00, 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("1.2"));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 1.2).abs() < 1e-6));
    }

    #[test]
    fn invalid_display_byte_rejects_frame() {
        // A byte with the high bit set can't come from a numeric display;
        // surface it as a parse error rather than silently turning it into
        // U+FFFD via `from_utf8_lossy`.
        let payload = make_payload(0x01, 0x00, b"1\xff234", 0x00, 0x00, 0x00);
        let err = parse_measurement(&payload).unwrap_err();
        assert!(
            format!("{err}").contains("invalid display byte"),
            "expected display-byte error, got: {err}"
        );
    }

    fn parse_capturing(payload: &[u8]) -> (Result<Measurement>, Vec<String>) {
        crate::protocol::capture_reports(|| parse_measurement(payload))
    }

    /// A mode byte past 0x16 is reported and still labelled Unknown.
    #[test]
    fn unknown_mode_byte_is_reported() {
        let (m, reports) = parse_capturing(&make_payload(0x17, 0x00, b" 1.23", 0, 0, 0));
        assert_eq!(m.unwrap().mode, "Unknown(0x17)");
        assert_eq!(reports, ["ut8803: unrecognised mode byte: 0x17"]);
    }

    /// A range byte outside 0x30-0x36 is reported, and the digits' scale is
    /// unknown, so the reading has no unit.
    #[test]
    fn range_byte_outside_the_prefixed_range_is_reported() {
        for range in [0x37, 0x2F, 0x05] {
            let mut payload = make_payload(0x0E, 0x00, b" 1.23", 0, 0, 0);
            payload[3] = range;
            let (m, reports) = parse_capturing(&payload);
            let m = m.unwrap();
            assert_eq!(m.range_raw, range);
            assert_eq!(m.unit, "");
            assert_eq!(
                reports,
                [format!("ut8803: unrecognised range byte: {range:#04x}")]
            );
        }
    }

    /// A mode whose rows all have one unit keeps it, reported: the range byte
    /// can't change its scale. A mode whose rows change the unit has none.
    #[test]
    fn a_range_byte_outside_the_band_keeps_a_unit_it_cannot_change() {
        for (mode, unit) in [
            (0x07, "A"),
            (0x13, "°C"),
            (0x16, "%"),
            (0x00, ""),
            (0x08, ""),
        ] {
            let mut payload = make_payload(mode, 0x00, b" 1.23", 0, 0, 0);
            payload[3] = 0x37;
            let (m, reports) = parse_capturing(&payload);
            assert_eq!(m.unwrap().unit, unit, "{mode:#04x}");
            assert_eq!(reports, ["ut8803: unrecognised range byte: 0x37"]);
        }
    }

    /// Range byte 0x36 is one the vendor accepts, with no prefix on Ω and Hz.
    #[test]
    fn the_last_range_byte_is_silent_on_its_base_unit() {
        for (mode, unit) in [(0x08, "Ω"), (0x15, "Hz")] {
            let mut payload = make_payload(mode, 0x00, b" 1.23", 0, 0, 0);
            payload[3] = 0x36;
            let (m, reports) = parse_capturing(&payload);
            assert_eq!(m.unwrap().unit, unit);
            assert!(reports.is_empty(), "{reports:?}");
        }
    }

    /// A bad display byte errors, and its bad range byte is still reported.
    #[test]
    fn a_bad_display_byte_does_not_hide_a_bad_range_byte() {
        let mut payload = make_payload(0x0E, 0x00, b" 1.23", 0, 0, 0);
        payload[3] = 0x37;
        payload[5] = 0xFF;
        let (m, reports) = parse_capturing(&payload);
        assert!(m.is_err());
        assert_eq!(reports[0], "ut8803: unrecognised range byte: 0x37");
    }

    /// A display byte outside the allowed set is reported and still errors.
    #[test]
    fn invalid_display_byte_is_reported() {
        let (m, reports) = parse_capturing(&make_payload(0x01, 0x00, b"1\xff234", 0, 0, 0));
        assert!(m.is_err());
        assert_eq!(
            reports,
            ["ut8803: unrecognised display byte: frame byte 8 = 0xff"]
        );
    }

    /// The lowest bit the vendor never reads in each of frame bytes 14-18,
    /// past the possible ASCII prefix, is reported, and the reading stays
    /// the same.
    #[test]
    fn undefined_status_bits_are_reported() {
        let clean = make_payload(0x01, 0x01, b"12.34", 0, 0, 0);
        for (i, bit) in [0x40, 0x08, 0x40, 0x08, 0x04].into_iter().enumerate() {
            let mut payload = clean.clone();
            payload[12 + i] = bit;
            let (m, reports) = parse_capturing(&payload);
            assert_eq!(
                snapshot(&m.unwrap()),
                snapshot(&parse_measurement(&clean).unwrap())
            );
            assert_eq!(
                reports,
                [format!(
                    "ut8803: unrecognised status bits: frame byte {} = {bit:#04x}",
                    14 + i
                )]
            );
        }
    }

    /// Every documented value — each mode and range, the display forms the
    /// tests use, and every combination of the bits the vendor reads in
    /// each flag byte, with and without a 0x30 prefix — parses silently.
    #[test]
    fn documented_frames_report_nothing() {
        let ((), reports) = crate::protocol::capture_reports(|| {
            for mode in 0x00..=0x16 {
                for range in 0..=6 {
                    for display in [b"12.34", b"   OL", b"1.2\0\0", b"-1.23"] {
                        parse_measurement(&make_payload(mode, range, display, 0, 0, 0)).unwrap();
                    }
                }
            }
            for (i, mask) in FLAG_BYTE_MASKS.into_iter().enumerate() {
                for value in 0..=mask {
                    for prefix in [0, POSSIBLE_ASCII_PREFIX] {
                        let mut payload = make_payload(0x0B, 0x02, b"1.234", 0, 0, 0);
                        payload[12 + i] = value | prefix;
                        parse_measurement(&payload).unwrap();
                    }
                }
            }
        });
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Detection listens to every meter: a checksummed AB CD window of
    /// another type identifies nothing and reports nothing.
    #[test]
    fn detection_does_not_report_other_frame_types() {
        let mut body = frame::test_ut8803_body();
        body[1] = 0x05;
        let frame = frame::test_frame_ut8803(&body);
        let (evidence, reports) =
            crate::protocol::capture_reports(|| recognise(&frame, &Probing::default()));
        assert_eq!(evidence, None);
        assert!(reports.is_empty(), "{reports:?}");
    }

    #[test]
    fn unexpected_letter_rejects_frame() {
        // A stray ASCII letter that isn't O/L is also rejected.
        let payload = make_payload(0x01, 0x00, b"1A.34", 0x00, 0x00, 0x00);
        assert!(parse_measurement(&payload).is_err());
    }

    /// Every position's labels are listed, read plain and with each status
    /// bit the vendor reads (frame bytes 14-18) set alone: a label a bit
    /// qualifies would otherwise go unlisted. A bit that makes the frame
    /// unreadable has nothing to list.
    #[test]
    fn every_positions_labels_are_listed() {
        let all = crate::text::listed();
        let protocol = Ut8803Protocol::new();
        for (code, _) in POSITION_TABLE {
            let plain = make_payload(*code, 0x00, b" 1.00", 0x00, 0x00, 0x00);
            let mut payloads = vec![plain.clone()];
            for (i, mask) in FLAG_BYTE_MASKS.iter().enumerate() {
                for bit in (0..8).map(|b| 1u8 << b).filter(|b| mask & b != 0) {
                    let mut payload = plain.clone();
                    payload[12 + i] |= bit;
                    payloads.push(payload);
                }
            }
            for payload in payloads {
                if let Ok(m) = capture_reports(|| parse_measurement(&payload)).0 {
                    crate::text::assert_listed(all, &protocol, &m, devices::UT8803.id);
                }
            }
        }
    }
}
