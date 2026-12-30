//! UT181A measurement payloads: mode words, range labels and the normal,
//! REL, MIN/MAX, Peak and COMP layouts, decoded into a `Measurement`.

use super::mode;
use crate::error::{Error, Result};
use crate::flags::StatusFlags;
use crate::measurement::{AuxValue, Elapsed, MainLabel, MeasuredValue, Measurement, NO_UNIT};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{check_len, unknown_mode16};
use crate::text::qualify;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Response type of a live measurement frame, the only one that carries a
/// reading: `0x01` is the OK/ER reply to a command
/// (`docs/research/ut181/reverse-engineered-protocol.md` §5).
pub(super) const RESPONSE_MEASUREMENT: u8 = 0x02;

/// A measurement payload this long can only be a UT181A: its normal format
/// passes 31 bytes as soon as it carries an aux value or a bargraph (§5.3),
/// while the UT171's longest measurement response is 23 payload bytes
/// (`docs/research/ut171/reverse-engineered-protocol.md` §3.4). Below it the
/// two families are told apart by which trigger elicited the frame.
pub(super) const EXCLUSIVE_PAYLOAD_MIN: usize = 31;

/// The header every measurement payload opens with: type(1) + misc(1) +
/// misc2(1) + mode(2) + range(1). The format's values follow it.
const HEADER_LEN: usize = 6;

/// A "full value": float32(4) + precision(1) + unit string(8).
const FULL_VALUE_LEN: usize = 13;

/// A "short value": float32(4) + precision(1).
const SHORT_VALUE_LEN: usize = 5;

/// The Min/Max format's values: current(5) + max(5)+ts(4) + avg(5)+ts(4) +
/// min(5)+ts(4) + unit(8).
const MINMAX_VALUES_LEN: usize = 40;

/// Decode a UT181A mode word (uint16 LE) into a human-readable string.
///
/// A word research spec §6 lists is named from a table built once from
/// [`compose_mode_name`], so a reading in one costs no allocation; any other
/// is composed afresh.
pub(super) fn decode_mode_word(mode: u16) -> Cow<'static, str> {
    static NAMES: OnceLock<Vec<(u16, String)>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        mode::known_words()
            .into_iter()
            .map(|word| (word, compose_mode_name(word).into_owned()))
            .collect()
    });
    match names.iter().find(|(word, _)| *word == mode) {
        Some((_, name)) => Cow::Borrowed(name.as_str()),
        None => compose_mode_name(mode),
    }
}

/// A mode word's name, from its nibbles.
///
/// Nibble encoding: N3 N2 N1 N0
/// N3 = measurement family, N2 = sub-function, N1 = variant, N0 = 1=std/2=REL
fn compose_mode_name(mode: u16) -> Cow<'static, str> {
    let n3 = (mode >> 12) & 0xF;
    let n2 = (mode >> 8) & 0xF;
    let n1 = (mode >> 4) & 0xF;
    let n0 = mode & 0xF;

    // Two mode words break the "N0=2 means REL" rule (spec §6):
    match mode {
        0x5212 => return Cow::Borrowed("Continuity (open)"),
        0x6112 => return Cow::Borrowed("Diode Alarm"),
        _ => {}
    }

    // Temperature families use N1 as the display arrangement, not the
    // generic variant nibble (T1(T2), T2(T1), T1-T2, T2-T1; spec §6).
    if n3 == 0x4 && (n2 == 0x2 || n2 == 0x3) {
        let family = if n2 == 0x2 { "°C" } else { "°F" };
        let arrangement = match n1 {
            0x2 => " T2",
            0x3 => " T1-T2",
            0x4 => " T2-T1",
            _ => "",
        };
        let name = if arrangement.is_empty() {
            Cow::Borrowed(family)
        } else {
            Cow::Owned(format!("{family}{arrangement}"))
        };
        return with_rel(name, n0);
    }

    let family = match n3 {
        0x1 => "V AC",
        0x2 => "mV AC",
        0x3 => "V DC",
        0x4 => match n2 {
            0x1 => "mV DC",
            0x2 => "°C",
            0x3 => "°F",
            _ => return unknown_mode16(mode),
        },
        0x5 => match n2 {
            0x1 => "Ω",
            0x2 => "Continuity",
            0x3 => "nS",
            _ => return unknown_mode16(mode),
        },
        0x6 => match n2 {
            0x1 => "Diode",
            0x2 => "Capacitance",
            _ => return unknown_mode16(mode),
        },
        0x7 => match n2 {
            0x1 => "Hz",
            0x2 => "Duty %",
            0x3 => "Pulse Width",
            _ => return unknown_mode16(mode),
        },
        0x8 => match n2 {
            0x1 => "µA DC",
            0x2 => "µA AC",
            _ => return unknown_mode16(mode),
        },
        0x9 => match n2 {
            0x1 => "mA DC",
            0x2 => "mA AC",
            _ => return unknown_mode16(mode),
        },
        0xA => match n2 {
            0x1 => "A DC",
            0x2 => "A AC",
            _ => return unknown_mode16(mode),
        },
        _ => return unknown_mode16(mode),
    };

    let variant = match n1 {
        0x1 => "",
        0x2 => match (n3, n2) {
            // V AC / mV AC: frequency display
            (0x1 | 0x2, _) => " Hz",
            // V DC: AC+DC
            (0x3, _) => " AC+DC",
            // mV DC: 0x4121 = mV DC Peak, the word a real meter sends
            // (research spec §6, issue #5)
            (0x4, 0x1) => " Peak",
            // Currents: n1=2 on the DC sub-function (n2=1) is AC+DC
            // (0x8121/0x9121/0xA121, research spec §6.1 "Agreement with the
            // community table"); Hz applies only to the AC sub-function (n2=2)
            (0x8..=0xA, 0x1) => " AC+DC",
            (0x8..=0xA, 0x2) => " Hz",
            _ => "",
        },
        0x3 => " Peak",
        0x4 => match n3 {
            0x1 => " LPF",
            0x2 => " AC+DC",
            _ => "",
        },
        0x5 => " dBV",
        0x6 => " dBm",
        _ => "",
    };

    let name = if variant.is_empty() {
        Cow::Borrowed(family)
    } else {
        Cow::Owned(format!("{family}{variant}"))
    };
    with_rel(name, n0)
}

/// What REL (nibble 0 = 2) puts after a mode word's name
/// ([`crate::text::TextKind::Qualifier`]). The variants before it are part
/// of the mode word's name, each a mode of its own.
const REL_MODE: &str = "{mode} REL";

/// `name` with [`REL_MODE`] when nibble 0 says REL.
fn with_rel(name: Cow<'static, str>, n0: u16) -> Cow<'static, str> {
    if n0 == 0x2 {
        Cow::Owned(qualify(REL_MODE, &name))
    } else {
        name
    }
}

/// Parse a UT181A unit string from 8 bytes (null-terminated), in the form
/// every other family reports units.
///
/// The meter sends Latin-1, not UTF-8 (spec §8: 0xB0 = degree symbol),
/// so decode byte-by-byte — `from_utf8_lossy` would mangle °C/°F into
/// replacement characters. What it sends is then rewritten:
///
/// - `~` is its ohm sign: `k~` → `kΩ` (U+03A9, the sign `transform::si_prefix`
///   splits);
/// - a leading `u` is micro: `uF` → `µF`, `uADC` → `µA`;
/// - volts and amps drop the coupling the mode word already names:
///   `VDC`, `VAC` → `V`, `mVac+dc` → `mV`, `uAac+dc` → `µA`.
///
/// `°C`, `°F`, `Hz`, `ms`, `%`, `nS`, `dBV`, `dBm` and the diode's `V` pass
/// through.
///
/// A string research spec §8 lists comes from [`SPEC_UNITS`] without
/// allocating; any other is rewritten afresh.
fn parse_unit_string(bytes: &[u8]) -> Cow<'static, str> {
    let wire = bytes.split(|&b| b == 0).next().unwrap_or(bytes);
    match SPEC_UNITS.iter().find(|(known, _)| *known == wire) {
        Some((_, unit)) => Cow::Borrowed(unit),
        None => Cow::Owned(rewrite_unit(wire)),
    }
}

/// Research spec §8's unit strings — every one sent by a real meter on
/// issue #5 — and how they read: what [`rewrite_unit`] makes of each, which
/// `every_spec_unit_is_static_and_matches_the_rewrite` keeps in step.
const SPEC_UNITS: &[(&[u8], &str)] = &[
    (b"mVDC", "mV"),
    (b"VDC", "V"),
    (b"mVAC", "mV"),
    (b"VAC", "V"),
    (b"mVac+dc", "mV"),
    (b"Vac+dc", "V"),
    (b"uADC", "\u{b5}A"),
    (b"mADC", "mA"),
    (b"ADC", "A"),
    (b"uAAC", "\u{b5}A"),
    (b"mAAC", "mA"),
    (b"AAC", "A"),
    (b"uAac+dc", "\u{b5}A"),
    (b"mAac+dc", "mA"),
    (b"Aac+dc", "A"),
    (b"~", "\u{3a9}"),
    (b"k~", "k\u{3a9}"),
    (b"M~", "M\u{3a9}"),
    (b"nS", "nS"),
    (b"nF", "nF"),
    (b"uF", "\u{b5}F"),
    (b"mF", "mF"),
    (b"Hz", "Hz"),
    (b"kHz", "kHz"),
    (b"MHz", "MHz"),
    (b"%", "%"),
    (b"ms", "ms"),
    (b"dBV", "dBV"),
    (b"dBm", "dBm"),
    (b"\xB0C", "\u{b0}C"),
    (b"\xB0F", "\u{b0}F"),
    (b"V", "V"),
];

/// A unit string's bytes, up to its NUL, rewritten as [`parse_unit_string`]
/// describes.
fn rewrite_unit(wire: &[u8]) -> String {
    let wire: String = wire.iter().map(|&b| b as char).collect();
    let unit = wire.replace('~', "\u{3a9}");
    let unit = match unit.strip_prefix('u') {
        Some(rest) if !rest.is_empty() => format!("\u{b5}{rest}"),
        _ => unit,
    };
    for coupling in ["ac+dc", "DC", "AC"] {
        if let Some(base) = unit.strip_suffix(coupling)
            && matches!(base, "V" | "mV" | "A" | "mA" | "\u{b5}A")
        {
            return base.to_string();
        }
    }
    unit
}

/// Labels for the two aux slots of a normal-format measurement.
///
/// The meter sends each sub-value's own unit but never says what the value
/// *is*, so the label has to come from the mode word. Every arrangement named
/// here is pinned by a real UT181A capture (@diego351, issue #5; research spec
/// §5.3's table), the numbers checking out between the slots: the period is
/// 1/frequency, AC+DC's main reading is the RMS sum of its AC and DC parts,
/// dBV and dBm are the voltage in aux1 over 1 V and over the reference
/// impedance in aux2, and a temperature difference is aux1 − aux2 (T1-T2) or
/// aux2 − aux1 (T2-T1). Any other slot keeps its positional label.
fn aux_labels(mode: u16) -> (&'static str, &'static str) {
    let n3 = (mode >> 12) & 0xF;
    let n2 = (mode >> 8) & 0xF;
    let n1 = (mode >> 4) & 0xF;

    // Temperature: n1 selects the display arrangement. With one probe on the
    // main display the aux slot holds the other; a difference carries both.
    if is_temperature(mode) {
        return match n1 {
            0x1 => ("T2", POSITIONAL_AUX.1),
            0x2 => ("T1", POSITIONAL_AUX.1),
            0x3 | 0x4 => ("T1", "T2"),
            _ => POSITIONAL_AUX,
        };
    }

    match (n3, n2, n1) {
        // The same n1 = 2 codes `decode_mode_word` suffixes with " Hz": the
        // frequency display, with the period alongside it.
        (0x1 | 0x2, _, 0x2) | (0x8..=0xA, 0x2, 0x2) => ("Frequency", "Period"),
        // AC+DC: V DC and the DC currents at n1 = 2, mV AC at n1 = 4.
        (0x3, _, 0x2) | (0x8..=0xA, 0x1, 0x2) | (0x2, _, 0x4) => ("AC", "DC"),
        (0x1, _, 0x5) => ("Voltage", POSITIONAL_AUX.1),
        (0x1, _, 0x6) => ("Voltage", "Impedance"),
        _ => POSITIONAL_AUX,
    }
}

/// Whether the mode word is one of the two temperature dial positions, °C or
/// °F, whose nibble 1 is the probe arrangement.
fn is_temperature(mode: u16) -> bool {
    mode >> 12 == 0x4 && matches!((mode >> 8) & 0xF, 0x2 | 0x3)
}

/// What the main display shows, where the sub-values beside it make the
/// plain "main reading" ambiguous: the probe on the main display of a
/// thermocouple pair, the difference in relative format, the highest peak in
/// peak format. MIN/MAX shows the live reading, which "main" already names,
/// and a temperature difference is what the mode says it is.
fn main_label(format_type: u8, mode_word: u16) -> Option<MainLabel> {
    match format_type {
        0x00 if is_temperature(mode_word) => match (mode_word >> 4) & 0xF {
            0x1 => Some(MainLabel::T1),
            0x2 => Some(MainLabel::T2),
            _ => None,
        },
        0x01 => Some(MainLabel::Relative),
        0x04 => Some(MainLabel::PeakMax),
        _ => None,
    }
}

/// The labels [`aux_labels`] gives a slot nothing describes.
const POSITIONAL_AUX: (&str, &str) = ("Aux1", "Aux2");

/// Report a sub-value that went into a slot [`aux_labels`] has no name for.
///
/// Research spec §5.3 says what the aux slots hold for every variant a real
/// meter has filled them on; a sub-value anywhere else is undocumented.
fn report_positional_aux(label: &str, mode_word: u16) {
    if label == POSITIONAL_AUX.0 || label == POSITIONAL_AUX.1 {
        report_unknown(
            "ut181a",
            "aux value",
            format_args!("{label} in mode {mode_word:#06x}"),
        );
    }
}

/// Report a float and precision byte outside research spec §5.2. The value
/// is read the same either way.
fn report_unrecognised_value(float: f32, precision: u8) {
    // Bits 0 and 1 are +OL and -OL and bits 4-7 the decimals: bits 2-3 are
    // undefined, and both overloads at once only ever come with a 0.0 float,
    // the blank value.
    if precision & 0x0C != 0 || (precision & 0x03 == 0x03 && float != 0.0) {
        report_unknown("ut181a", "precision byte", format_args!("{precision:#04x}"));
    }
    // An overload is signalled by those bits; NaN and infinity are never
    // mentioned.
    if !float.is_finite() && precision & 0x03 == 0 {
        report_unknown(
            "ut181a",
            "float",
            format_args!(
                "{float} ({:#010x}) without an overload bit, shown as no reading",
                float.to_bits()
            ),
        );
    }
}

/// Look up range label from mode word and range byte.
///
/// Uses the table from protocol spec Section 7. The family nibble (N3) and
/// sub-function nibble (N2) together determine which range table applies.
/// Temperature and A current have fixed ranges (no label).
pub(super) fn lookup_range_label(mode_word: u16, range: u8) -> &'static str {
    // Range 0 on a fixed-range position, or on Duty and Pulse width on auto,
    // only comes from synthetic frames: a real meter sends 1 there (research
    // spec §7, issue #5).
    if range == 0 {
        return "Auto";
    }
    let family = (mode_word >> 12) & 0xF;
    let sub = (mode_word >> 8) & 0xF;

    match (family, sub, range) {
        // mV DC (0x4, sub 0x1) and mV AC (0x2, sub 0x1)
        (0x2 | 0x4, 0x1, 1) => "60mV",
        (0x2 | 0x4, 0x1, 2) => "600mV",

        // V AC (0x1) and V DC (0x3)
        (0x1 | 0x3, _, 1) => "6V",
        (0x1 | 0x3, _, 2) => "60V",
        (0x1 | 0x3, _, 3) => "600V",
        (0x1 | 0x3, _, 4) => "1000V",

        // µA DC (0x8, sub 0x1) and µA AC (0x8, sub 0x2)
        (0x8, _, 1) => "600\u{00B5}A",
        (0x8, _, 2) => "6000\u{00B5}A",

        // mA DC (0x9, sub 0x1) and mA AC (0x9, sub 0x2)
        (0x9, _, 1) => "60mA",
        (0x9, _, 2) => "600mA",

        // A DC/AC (0xA): fixed 10A range, no label needed
        (0xA, _, _) => "",

        // Resistance (0x5, sub 0x1)
        (0x5, 0x1, 1) => "600\u{3a9}",
        (0x5, 0x1, 2) => "6k\u{3a9}",
        (0x5, 0x1, 3) => "60k\u{3a9}",
        (0x5, 0x1, 4) => "600k\u{3a9}",
        (0x5, 0x1, 5) => "6M\u{3a9}",
        (0x5, 0x1, 6) => "60M\u{3a9}",

        // Continuity (0x5, sub 0x2), Conductance (0x5, sub 0x3): fixed range
        (0x5, _, _) => "",

        // Diode (0x6, sub 0x1): fixed range
        (0x6, 0x1, _) => "",

        // Capacitance (0x6, sub 0x2)
        (0x6, 0x2, 1) => "6nF",
        (0x6, 0x2, 2) => "60nF",
        (0x6, 0x2, 3) => "600nF",
        (0x6, 0x2, 4) => "6\u{00B5}F",
        (0x6, 0x2, 5) => "60\u{00B5}F",
        (0x6, 0x2, 6) => "600\u{00B5}F",
        (0x6, 0x2, 7) => "6mF",
        (0x6, 0x2, 8) => "60mF",

        // Frequency (0x7, sub 0x1)
        (0x7, 0x1, 1) => "60Hz",
        (0x7, 0x1, 2) => "600Hz",
        (0x7, 0x1, 3) => "6kHz",
        (0x7, 0x1, 4) => "60kHz",
        (0x7, 0x1, 5) => "600kHz",
        (0x7, 0x1, 6) => "6MHz",
        (0x7, 0x1, 7) => "60MHz",

        // Duty cycle (0x7, sub 0x2), Pulse width (0x7, sub 0x3): the vendor
        // range combo holds four items (60/600/6000/60000, see the spec's
        // §7.1) but no source says what the LCD calls them, so the rungs
        // stay unnamed and `range_choices` offers none of them.
        (0x7, _, _) => "",

        // Temperature (0x4, sub 0x2/0x3): fixed range
        (0x4, _, _) => "",

        _ => "",
    }
}

/// The sub-values the relative format carries beside the difference.
const REFERENCE: &str = "Reference";
const ABSOLUTE: &str = "Absolute";
/// The sub-values the MIN/MAX format carries beside the live reading.
const MAX: &str = "Max";
const AVERAGE: &str = "Average";
const MIN: &str = "Min";
/// The sub-value the peak format carries beside the highest peak.
const PEAK_MIN: &str = "Peak Min";
/// The result of the normal format's COMP extension, under the name of the
/// comparison the meter made, by its byte, as the manual writes it
/// (spec §5.4).
const COMP_MODES: [&str; 4] = ["COMP INNER", "COMP OUTER", "COMP <Value", "COMP >Value"];
/// Its limits.
const COMP_HIGH: &str = "COMP High";
const COMP_LOW: &str = "COMP Low";

/// Every label a reading takes: each spec §6 word's name, its range labels,
/// the sub-value labels [`aux_labels`] names for it, and those of the
/// formats and the COMP extension.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn all_labels(out: &mut crate::text::Labels, by: &'static str) {
    use crate::text::TextKind;
    out.add(TextKind::Qualifier, REL_MODE, by);
    for word in mode::known_words() {
        out.add(TextKind::Mode, decode_mode_word(word), by);
        for range in (0..=u8::MAX).filter(|&range| mode::is_known_range(word, range)) {
            out.add(TextKind::Range, lookup_range_label(word, range), by);
        }
        let (aux1, aux2) = aux_labels(word);
        // A positional label is reported wherever it is used.
        for label in [aux1, aux2] {
            if label != POSITIONAL_AUX.0 && label != POSITIONAL_AUX.1 {
                out.add(TextKind::Aux, label, by);
            }
        }
    }
    let formats = [
        REFERENCE, ABSOLUTE, MAX, AVERAGE, MIN, PEAK_MIN, COMP_HIGH, COMP_LOW,
    ];
    for label in formats.into_iter().chain(COMP_MODES) {
        out.add(TextKind::Aux, label, by);
    }
}

/// Parse a UT181A measurement payload (type 0x02 packet).
///
/// Common header (after type byte):
/// - byte 0:   type (0x02, already verified)
/// - byte 1:   misc (flags: bit7=HOLD, bits4-6=format, bit3=bargraph, etc.)
/// - byte 2:   misc2 (bit0=auto, bit1=HV, bit3=lead_error, bit4=COMP, bit5=record)
/// - bytes 3-4: mode word (uint16 LE)
/// - byte 5:   range (0x01-0x08, the active rung, in auto too)
///
/// After header, the format-dependent value section starts at byte 6.
///
/// Full value = 13 bytes: float32(4) + precision(1) + unit_string(8)
/// Short value = 5 bytes: float32(4) + precision(1)
/// Parse a 13-byte "full value": float32(4) + precision(1) + unit_string(8).
fn parse_full_value(data: &[u8]) -> Result<(MeasuredValue, Option<String>, Cow<'static, str>)> {
    check_len("ut181a full value", data, FULL_VALUE_LEN)?;
    let float = f32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let unit = parse_unit_string(&data[5..13]);
    let (value, display) = read_value(float, data[4]);
    Ok((value, display, unit))
}

/// Parse a 5-byte "short value": float32(4) + precision(1).
fn parse_short_value(data: &[u8]) -> Result<(MeasuredValue, Option<String>)> {
    check_len("ut181a short value", data, SHORT_VALUE_LEN)?;
    let float = f32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    Ok(read_value(float, data[4]))
}

/// What a UT181A shows while it has no value to give: research spec §5.2's
/// blank value, both overload bits over a float of 0.0. The wire says nothing
/// about the LCD, so this is the dashes other meters show for no reading.
const BLANK: &str = "----";

/// A float and its precision byte as a reading and its display digits.
fn read_value(float: f32, precision: u8) -> (MeasuredValue, Option<String>) {
    report_unrecognised_value(float, precision);
    // §5.2: after every switch, and in a MIN/MAX or Peak slot not yet filled.
    if precision & 0x03 == 0x03 && float == 0.0 {
        return (MeasuredValue::NoReading(BLANK), None);
    }
    let is_overload = precision & 0x03 != 0;
    let dp = ((precision >> 4) & 0x0F) as usize;

    if is_overload {
        // Bit 1 alone is -OL (§5.2).
        let negative = precision & 0x03 == 0x02;
        (MeasuredValue::Overload, negative.then(|| "-OL".to_string()))
    } else if !float.is_finite() {
        // OL is the bits' to say: a NaN or an infinity without one is no
        // number the meter measured, and nothing says it shows OL.
        (MeasuredValue::UNRECOGNISED, None)
    } else {
        let v = float as f64;
        (MeasuredValue::Normal(v), Some(format!("{v:.dp$}")))
    }
}

/// Build an `AuxValue` from a full value parse result.
fn make_aux(
    label: &'static str,
    value: MeasuredValue,
    unit: Cow<'static, str>,
    display_raw: Option<String>,
    elapsed_secs: Option<Elapsed>,
) -> AuxValue {
    AuxValue {
        label: Cow::Borrowed(label),
        value,
        unit,
        display_raw,
        elapsed_secs,
    }
}

/// One format's reading: the main value with its display digits and unit,
/// and the values the meter shows beside it.
struct Parsed {
    value: MeasuredValue,
    display_raw: Option<String>,
    unit: Cow<'static, str>,
    aux_values: Vec<AuxValue>,
}

pub(super) fn parse_measurement(payload: &[u8]) -> Result<Measurement> {
    check_len("ut181a", payload, HEADER_LEN)?;

    // The meter answers commands on the same stream it measures on, and only
    // type 0x02 carries a reading. `request_measurement` filters the stream
    // to that type, but a payload handed straight to `Protocol::parse_payload`
    // — a golden fixture — has not been through it, and a command reply read
    // as a measurement decodes its mode word out of the wrong bytes and
    // "parses" cleanly.
    if payload[0] != RESPONSE_MEASUREMENT {
        return Err(Error::invalid_response(
            format!(
                "ut181a: not a measurement packet (type {:#04x}, expected 0x02)",
                payload[0]
            ),
            payload,
        ));
    }

    let misc = payload[1];
    let misc2 = payload[2];
    let mode_word = u16::from_le_bytes([payload[3], payload[4]]);
    let range = payload[5];

    let format_type = (misc >> 4) & 0x07;
    let hold = misc & 0x80 != 0;
    let auto_range = misc2 & 0x01 != 0;
    let hv_warning = misc2 & 0x02 != 0;
    let lead_error = misc2 & 0x08 != 0;
    let comp_active = misc2 & 0x10 != 0;
    let record = misc2 & 0x20 != 0;

    // MIN/MAX and COMP frames keep their own layout (spec §5.5).
    let recording = record && !comp_active && format_type != 0x02;

    let mode = decode_mode_word(mode_word);
    // Research spec §6 lists 79 mode words; any other decodes to a label the
    // nibble rule guesses, or to Unknown.
    if !mode::is_known_word(mode_word) {
        report_unknown(
            "ut181a",
            "mode word",
            format_args!("{mode_word:#06x}, shown as {mode}"),
        );
    }
    // §7 and §7.1: the dial family's range ladder.
    if !mode::is_known_range(mode_word, range) {
        report_unknown(
            "ut181a",
            "range byte",
            format_args!("mode {mode_word:#06x} range {range:#04x}"),
        );
    }
    // Misc bit 0 is set in every MIN/MAX frame and seen in no other; §5.1
    // doesn't define misc2 bits 2, 6 and 7.
    if (misc & 0x01 != 0 && format_type != 0x02) || misc2 & 0xC4 != 0 {
        report_unknown(
            "ut181a",
            "misc bits",
            format_args!("misc {misc:#04x} misc2 {misc2:#04x}"),
        );
    }

    let Parsed {
        value,
        display_raw,
        unit,
        aux_values,
    } = match format_type {
        _ if recording => parse_recording(payload)?,
        // COMP extension can also apply to relative/peak, but only documented
        // for normal format. Parse it there only; for other formats, just set
        // the flag.
        0x00 => parse_normal(payload, misc, mode_word, comp_active)?,
        0x01 => parse_relative(payload)?, // misc 0x10 >> 4
        0x02 => parse_minmax(payload)?,   // misc 0x20 >> 4
        0x04 => parse_peak(payload)?,     // misc 0x40 >> 4
        // Unknown format — try to parse as normal
        _ => {
            // §5.1 lists formats 0x00, 0x10, 0x20 and 0x40 only.
            report_unknown(
                "ut181a",
                "format type",
                format_args!("{:#04x}, read as normal", misc & 0x70),
            );
            check_len(
                "ut181a unknown format",
                payload,
                HEADER_LEN + FULL_VALUE_LEN,
            )?;
            let (value, display_raw, unit) = parse_full_value(&payload[HEADER_LEN..])?;
            Parsed {
                value,
                display_raw,
                unit,
                aux_values: vec![],
            }
        }
    };

    let flags = StatusFlags {
        hold,
        auto_range,
        hv_warning,
        lead_error,
        comp: comp_active,
        record,
        min: format_type == 0x02,
        max: format_type == 0x02,
        rel: format_type == 0x01,
        peak_max: format_type == 0x04,
        peak_min: format_type == 0x04,
        ..Default::default()
    };

    Ok(Measurement {
        mode,
        mode_raw: mode_word,
        range_raw: range,
        unit,
        range_label: Cow::Borrowed(lookup_range_label(mode_word, range)),
        display_raw,
        flags,
        aux_values,
        main_label: if recording {
            None
        } else {
            main_label(format_type, mode_word)
        },
        difference: mode::is_difference(mode_word),
        ..Measurement::from_payload(payload, value)
    })
}

/// A frame sent while the meter records (spec §5.5): the reading, then the
/// recording's times and sample count, whatever misc says of sub-values.
fn parse_recording(payload: &[u8]) -> Result<Parsed> {
    check_len(
        "ut181a recording format",
        payload,
        HEADER_LEN + FULL_VALUE_LEN,
    )?;
    let (value, display_raw, unit) = parse_full_value(&payload[HEADER_LEN..])?;
    Ok(Parsed {
        value,
        display_raw,
        unit,
        aux_values: vec![],
    })
}

/// The normal format (0x00): the reading, then the optional aux values,
/// bargraph and COMP extension that misc's bits and misc2's COMP bit say
/// follow it.
fn parse_normal(payload: &[u8], misc: u8, mode_word: u16, comp_active: bool) -> Result<Parsed> {
    check_len("ut181a normal format", payload, HEADER_LEN + FULL_VALUE_LEN)?;
    let data = &payload[HEADER_LEN..];
    let (value, display_raw, unit) = parse_full_value(data)?;
    let mut aux = Vec::new();
    let mut offset = FULL_VALUE_LEN;
    let (aux1_label, aux2_label) = aux_labels(mode_word);

    // Aux1 (optional, misc bit 1)
    if misc & 0x02 != 0 && data.len() >= offset + FULL_VALUE_LEN {
        let (av, ad, au) = parse_full_value(&data[offset..])?;
        report_positional_aux(aux1_label, mode_word);
        aux.push(make_aux(aux1_label, av, au, ad, None));
        offset += FULL_VALUE_LEN;
    }
    // Aux2 (optional, misc bit 2)
    if misc & 0x04 != 0 && data.len() >= offset + FULL_VALUE_LEN {
        let (av, ad, au) = parse_full_value(&data[offset..])?;
        report_positional_aux(aux2_label, mode_word);
        aux.push(make_aux(aux2_label, av, au, ad, None));
        offset += FULL_VALUE_LEN;
    }
    // Bargraph (optional, misc bit 3): the meter's fast sample, not the
    // reading on its display (research spec §5.3), so it is skipped.
    if misc & 0x08 != 0 && data.len() >= offset + 12 {
        offset += 12; // float32(4) + unit(8)
    }
    // COMP extension (when misc2 bit 4 set)
    if comp_active && data.len() >= offset + 7 {
        aux.extend(parse_comp(&data[offset..], unit.clone()));
    }

    Ok(Parsed {
        value,
        display_raw,
        unit,
        aux_values: aux,
    })
}

/// The COMP extension (research spec §5.4) at the start of `comp`, at least
/// 7 bytes: its result, its high limit, and its low limit for the INNER and
/// OUTER modes, the limits in the reading's `unit`. A mode or a result §5.4
/// doesn't list gives no result.
fn parse_comp(comp: &[u8], unit: Cow<'static, str>) -> Vec<AuxValue> {
    let comp_mode = comp[0];
    let comp_result = comp[1];
    let comp_prec = comp[2];
    let high_float = f32::from_le_bytes([comp[3], comp[4], comp[5], comp[6]]);
    // Low limit present for INNER/OUTER modes
    let low_float = ((comp_mode == 0 || comp_mode == 1) && comp.len() >= 11)
        .then(|| f32::from_le_bytes([comp[7], comp[8], comp[9], comp[10]]));
    // §5.4: modes 0-3, results 0-1, digits in the low nibble and
    // two float32 limits.
    if comp_mode > 3
        || comp_result > 1
        || comp_prec > 0x0F
        || !high_float.is_finite()
        || low_float.is_some_and(|f| !f.is_finite())
    {
        let end = if low_float.is_some() { 11 } else { 7 };
        report_unknown(
            "ut181a",
            "comp field",
            format_args!("{:02X?}", &comp[..end]),
        );
    }
    // COMP digits live in the LOW nibble, unshifted — unlike
    // the other precision fields (spec §5.4).
    let dp = (comp_prec & 0x0F) as usize;
    let mut aux = Vec::with_capacity(3);
    if let (Some(&label), 0 | 1) = (COMP_MODES.get(usize::from(comp_mode)), comp_result) {
        let pass = comp_result == 0;
        let result = MeasuredValue::Verdict { pass };
        aux.push(make_aux(label, result, NO_UNIT.into(), None, None));
    }
    let (high, high_digits) = comp_limit(high_float, dp);
    aux.push(make_aux(COMP_HIGH, high, unit.clone(), high_digits, None));
    if let Some(low_float) = low_float {
        let (low, low_digits) = comp_limit(low_float, dp);
        aux.push(make_aux(COMP_LOW, low, unit, low_digits, None));
    }
    aux
}

/// A COMP limit and its digits. A non-finite one (§5.4 defines a float32 limit,
/// and has no overload bit) is no number the meter was set to, so no reading.
fn comp_limit(limit: f32, dp: usize) -> (MeasuredValue, Option<String>) {
    let limit = limit as f64;
    match MeasuredValue::finite(limit) {
        Some(value) => (value, Some(format!("{limit:.dp$}"))),
        None => (MeasuredValue::UNRECOGNISED, None),
    }
}

/// The relative format (misc 0x10, format type 1): three full values —
/// the relative reading (the delta), the reference and the absolute.
fn parse_relative(payload: &[u8]) -> Result<Parsed> {
    check_len(
        "ut181a relative format",
        payload,
        HEADER_LEN + 3 * FULL_VALUE_LEN,
    )?;
    let data = &payload[HEADER_LEN..];
    let (value, display_raw, unit) = parse_full_value(data)?;
    let (ref_val, ref_disp, ref_unit) = parse_full_value(&data[FULL_VALUE_LEN..])?;
    let (abs_val, abs_disp, abs_unit) = parse_full_value(&data[2 * FULL_VALUE_LEN..])?;
    // Main value = delta (matches meter display)
    Ok(Parsed {
        value,
        display_raw,
        unit,
        aux_values: vec![
            make_aux(REFERENCE, ref_val, ref_unit, ref_disp, None),
            make_aux(ABSOLUTE, abs_val, abs_unit, abs_disp, None),
        ],
    })
}

/// The Min/Max format (misc 0x20, format type 2): the current value, then
/// the maximum, average and minimum, each with its timestamp, sharing one
/// unit string.
fn parse_minmax(payload: &[u8]) -> Result<Parsed> {
    check_len(
        "ut181a minmax format",
        payload,
        HEADER_LEN + MINMAX_VALUES_LEN,
    )?;
    let data = &payload[HEADER_LEN..];
    let (value, display_raw) = parse_short_value(data)?;

    let (max_val, max_disp) = parse_short_value(&data[5..])?;
    let max_ts = u32::from_le_bytes([data[10], data[11], data[12], data[13]]);

    let (avg_val, avg_disp) = parse_short_value(&data[14..])?;
    let avg_ts = u32::from_le_bytes([data[19], data[20], data[21], data[22]]);

    let (min_val, min_disp) = parse_short_value(&data[23..])?;
    let min_ts = u32::from_le_bytes([data[28], data[29], data[30], data[31]]);

    let unit = parse_unit_string(&data[32..40]);
    // Max and Min carry the second each was set, Average the seconds its
    // mean covers so far (spec §5.3).
    let aux_values = vec![
        make_aux(
            MAX,
            max_val,
            unit.clone(),
            max_disp,
            Some(Elapsed::At(max_ts)),
        ),
        make_aux(
            AVERAGE,
            avg_val,
            unit.clone(),
            avg_disp,
            Some(Elapsed::Over(avg_ts)),
        ),
        make_aux(
            MIN,
            min_val,
            unit.clone(),
            min_disp,
            Some(Elapsed::At(min_ts)),
        ),
    ];

    Ok(Parsed {
        value,
        display_raw,
        unit,
        aux_values,
    })
}

/// The Peak format (misc 0x40, format type 4): two full values, the peak
/// maximum and the peak minimum.
fn parse_peak(payload: &[u8]) -> Result<Parsed> {
    check_len(
        "ut181a peak format",
        payload,
        HEADER_LEN + 2 * FULL_VALUE_LEN,
    )?;
    let data = &payload[HEADER_LEN..];
    let (value, display_raw, unit) = parse_full_value(data)?;
    let (pmin_val, pmin_disp, pmin_unit) = parse_full_value(&data[FULL_VALUE_LEN..])?;
    Ok(Parsed {
        value,
        display_raw,
        unit,
        aux_values: vec![make_aux(PEAK_MIN, pmin_val, pmin_unit, pmin_disp, None)],
    })
}

/// Every unit the UT181A's spec lists, for [`crate::protocol::all_units`]. Any
/// other text on the wire is rewritten as it comes, so there is no list of it.
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    out.insert("");
    out.extend(SPEC_UNITS.iter().map(|&(_, unit)| unit));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::protocol::test_support::{hex, snapshot};

    pub(crate) fn make_payload(
        mode: u16,
        value: f32,
        precision: u8,
        unit: &[u8; 8],
        misc: u8,
        misc2: u8,
    ) -> Vec<u8> {
        let vbytes = value.to_le_bytes();
        let mbytes = mode.to_le_bytes();
        let mut p = vec![
            0x02,  // type
            misc,  // misc
            misc2, // misc2
            mbytes[0], mbytes[1], // mode word LE
            0x00,      // range
            vbytes[0], vbytes[1], vbytes[2], vbytes[3], // value
            precision, // precision
        ];
        p.extend_from_slice(unit); // 8 bytes
        p
    }

    /// A reply packet is not a reading. The stream filter drops those before
    /// they reach the parser, but a golden fixture goes straight in, and a
    /// 0x01 "OK" or a 0x03 saved measurement used to decode as a measurement
    /// with every field read a byte out of place.
    #[test]
    fn only_measurement_packets_parse() {
        let mut payload = make_payload(0x3111, 12.345, 0x40, b"VDC\0\0\0\0\0", 0x00, 0x01);
        for kind in [0x01, 0x03, 0x04, 0x05, 0x72] {
            payload[0] = kind;
            assert!(
                parse_measurement(&payload).is_err(),
                "packet type {kind:#04x} should not parse as a measurement"
            );
        }
    }

    /// The one payload whose every parsed field is pinned: an ordinary
    /// auto-ranging V DC reading, precision 0x40 (bits 4-7 = 4 decimals).
    #[test]
    fn parse_vdc() {
        let payload = make_payload(0x3111, 12.345, 0x40, b"VDC\0\0\0\0\0", 0x00, 0x01);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=V DC
mode_raw=0x3111
range_raw=0x00
value=Normal(12.345000267028809)
unit=V
range_label=Auto
display_raw=Some("12.3450")
flags=auto_range
aux=0
raw_payload=19"#
        );
    }

    #[test]
    fn parse_vac() {
        let payload = make_payload(0x1111, 230.5, 0x20, b"VAC\0\0\0\0\0", 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "V AC");
        assert_eq!(m.unit, "V");
    }

    #[test]
    fn parse_resistance() {
        let payload = make_payload(0x5111, 470.0, 0x20, b"~\0\0\0\0\0\0\0", 0x00, 0x01);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "Ω");
        assert_eq!(m.unit, "Ω");
    }

    /// Precision bit 0 = +OL, and an overload carries no digits of its own.
    #[test]
    fn parse_overload_precision() {
        let payload = make_payload(0x5111, 0.0, 0x01, b"~\0\0\0\0\0\0\0", 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Ω
mode_raw=0x5111
range_raw=0x00
value=Overload
unit=Ω
range_label=Auto
display_raw=None
flags=
aux=0
raw_payload=19"#
        );
    }

    /// Precision bit 1 = -OL: an overload too, with its minus.
    #[test]
    fn parse_negative_overload_precision() {
        let payload = make_payload(0x5111, 0.0, 0x02, b"~\0\0\0\0\0\0\0", 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload), "{:?}", m.value);
        assert_eq!(m.value_export_str(), "-OL");
    }

    #[test]
    fn parse_hold_flag() {
        let payload = make_payload(0x3111, 1.0, 0x00, b"VDC\0\0\0\0\0", 0x80, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert!(m.flags.hold);
    }

    #[test]
    fn parse_hv_warning() {
        let payload = make_payload(0x3111, 500.0, 0x00, b"VDC\0\0\0\0\0", 0x00, 0x02);
        let m = parse_measurement(&payload).unwrap();
        assert!(m.flags.hv_warning);
    }

    #[test]
    fn decode_mode_word_known() {
        assert_eq!(decode_mode_word(0x1111), "V AC");
        assert_eq!(decode_mode_word(0x3111), "V DC");
        assert_eq!(decode_mode_word(0x5111), "Ω");
        assert_eq!(decode_mode_word(0x6211), "Capacitance");
        assert_eq!(decode_mode_word(0x7111), "Hz");
        assert_eq!(decode_mode_word(0x8111), "µA DC");
        assert_eq!(decode_mode_word(0xA111), "A DC");
    }

    #[test]
    fn decode_mode_word_variants() {
        assert_eq!(decode_mode_word(0x1121), "V AC Hz");
        assert_eq!(decode_mode_word(0x1131), "V AC Peak");
        assert_eq!(decode_mode_word(0x1141), "V AC LPF");
        assert_eq!(decode_mode_word(0x3121), "V DC AC+DC");
        assert_eq!(decode_mode_word(0x1112), "V AC REL");
        // DC currents with n1=2 are AC+DC (spec §6), not Hz;
        // Hz applies only to the AC sub-function.
        assert_eq!(decode_mode_word(0x8121), "µA DC AC+DC");
        assert_eq!(decode_mode_word(0x9121), "mA DC AC+DC");
        assert_eq!(decode_mode_word(0xA121), "A DC AC+DC");
        assert_eq!(decode_mode_word(0x8221), "µA AC Hz");
        // 0x4121 = mV DC Peak (spec §6)
        assert_eq!(decode_mode_word(0x4121), "mV DC Peak");
        // Non-REL exceptions to the n0=2 rule
        assert_eq!(decode_mode_word(0x5212), "Continuity (open)");
        assert_eq!(decode_mode_word(0x6112), "Diode Alarm");
        // Temperature display arrangements
        assert_eq!(decode_mode_word(0x4211), "°C");
        assert_eq!(decode_mode_word(0x4221), "°C T2");
        assert_eq!(decode_mode_word(0x4231), "°C T1-T2");
        assert_eq!(decode_mode_word(0x4241), "°C T2-T1");
        assert_eq!(decode_mode_word(0x4321), "°F T2");
    }

    /// Every unit string a real UT181A sent (@diego351, issue #5,
    /// 2026-09-27) comes from the table without allocating, and reads as
    /// the rewrite would make it: the table cannot drift from the rule.
    #[test]
    fn every_spec_unit_is_static_and_matches_the_rewrite() {
        for (wire, unit) in SPEC_UNITS {
            let mut bytes = [0u8; 8];
            bytes[..wire.len()].copy_from_slice(wire);
            let parsed = parse_unit_string(&bytes);
            assert!(matches!(parsed, Cow::Borrowed(_)), "wire {wire:?}");
            assert_eq!(parsed, *unit, "wire {wire:?}");
            assert_eq!(rewrite_unit(wire), *unit, "wire {wire:?}");
        }
        // A unit read like other meters', spot-checked by hand.
        assert_eq!(parse_unit_string(b"uAac+dc\0"), "\u{b5}A");
        assert_eq!(parse_unit_string(b"k~\0\0\0\0\0\0"), "k\u{3a9}");
    }

    /// A unit the spec doesn't list still decodes, by the rule.
    #[test]
    fn an_unlisted_unit_is_rewritten() {
        let parsed = parse_unit_string(b"uV\0\0\0\0\0\0");
        assert!(matches!(parsed, Cow::Owned(_)));
        assert_eq!(parsed, "\u{b5}V");
    }

    /// Every mode word the spec lists is named from the table, as the
    /// nibble rule names it; an unlisted one is still composed.
    #[test]
    fn every_known_mode_word_is_named_without_allocating() {
        let words = mode::known_words();
        assert_eq!(words.len(), 79, "research spec §6");
        for word in words {
            let name = decode_mode_word(word);
            assert!(matches!(name, Cow::Borrowed(_)), "{word:#06x}");
            assert_eq!(name, compose_mode_name(word), "{word:#06x}");
        }
        let unknown = decode_mode_word(0xFFFF);
        assert!(matches!(unknown, Cow::Owned(_)));
        assert_eq!(unknown, compose_mode_name(0xFFFF));
    }

    #[test]
    fn parse_unit_string_latin1_degree() {
        // 0xB0 = '°' in Latin-1; from_utf8_lossy would produce U+FFFD.
        assert_eq!(parse_unit_string(&[0xB0, b'C', 0, 0, 0, 0, 0, 0]), "°C");
        assert_eq!(parse_unit_string(&[0xB0, b'F', 0, 0, 0, 0, 0, 0]), "°F");
    }

    #[test]
    fn aux_labels_by_mode() {
        // One probe on the main display, the other in aux1. Both
        // arrangements are hardware-confirmed (issue #5, spec §5.3).
        assert_eq!(aux_labels(0x4211).0, "T2");
        assert_eq!(aux_labels(0x4221).0, "T1");
        assert_eq!(aux_labels(0x4311).0, "T2");
        // The differences carry both probes (issue #5, 2026-09-27).
        assert_eq!(aux_labels(0x4231), ("T1", "T2"));
        assert_eq!(aux_labels(0x4341), ("T1", "T2"));
        // The main display holds the probe the aux slot does not; a
        // difference is neither probe.
        assert_eq!(main_label(0x00, 0x4211), Some(MainLabel::T1));
        assert_eq!(main_label(0x00, 0x4221), Some(MainLabel::T2));
        assert_eq!(main_label(0x00, 0x4231), None);
        assert_eq!(main_label(0x00, 0x4341), None);
        assert_eq!(main_label(0x00, 0x3111), None);
        assert_eq!(main_label(0x02, 0x3111), None, "MIN/MAX: the live reading");
        // The modes decode_mode_word suffixes with " Hz" carry the frequency
        // and its period.
        assert_eq!(aux_labels(0x1121), ("Frequency", "Period"));
        assert_eq!(aux_labels(0x2121), ("Frequency", "Period"));
        assert_eq!(aux_labels(0x8221), ("Frequency", "Period"));
        assert_eq!(aux_labels(0x9221), ("Frequency", "Period"));
        // AC+DC's two parts, and the voltage behind a dB reading.
        for word in [0x2141, 0x3121, 0x8121, 0x9121, 0xA121] {
            assert_eq!(aux_labels(word), ("AC", "DC"), "{word:#06x}");
        }
        assert_eq!(aux_labels(0x1151).0, "Voltage");
        assert_eq!(aux_labels(0x1161), ("Voltage", "Impedance"));
        // Everything else keeps the positional labels.
        assert_eq!(aux_labels(0x3111), ("Aux1", "Aux2"));
        assert_eq!(aux_labels(0x1141), ("Aux1", "Aux2"));
    }

    /// Real UT181A frame: temperature with two thermocouples connected
    /// (@diego351, issue #5, 2026-09-02 — the first hardware confirmation of
    /// a UT181A mode other than V DC).
    ///
    /// Reaches the normal-format aux walk that the synthetic `make_payload`
    /// frames never do: 26 payload bytes after the 6-byte header = 2 x 13, so
    /// the aux1 slot is what makes the frame add up. The meter sends 0xB0 for
    /// the degree sign (Latin-1), precision 0x10 is the LCD's one decimal,
    /// and temperature is fixed-range, so no label despite range byte 0x01.
    /// The frame's bytes, named so `crate::detect`'s tests can put the same
    /// real capture on the wire instead of a second copy of it.
    pub(crate) fn real_frame_temp_dual_probe() -> Vec<u8> {
        hex(
            "02 02 01 11 42 01 F0 ED CA 41 10 B0 43 00 43 00 00 00 00 26 FC C4 41 \
             10 B0 43 00 00 00 00 00 5A",
        )
    }

    #[test]
    fn parse_real_frame_temp_dual_probe() {
        let payload = real_frame_temp_dual_probe();
        assert_eq!(payload.len(), 32);

        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=°C
mode_raw=0x4211
range_raw=0x01
value=Normal(25.366180419921875)
unit=°C
range_label=
display_raw=Some("25.4")
main_label=T1
flags=auto_range
aux=1
aux1=T2 value=Normal(24.623119354248047) unit=°C display_raw=Some("24.6") elapsed_secs=None
raw_payload=32"#
        );
    }

    /// Real UT181A frame: V AC with the Hz secondary display, mains on the
    /// 600 V range (@diego351, issue #5, 2026-09-02).
    ///
    /// The 51 payload bytes after the header only add up as 13 + 13 + 13 + 12:
    /// main, aux1 and aux2 each carry a precision byte, the bargraph does not
    /// (spec §5.3). Get the bargraph field's size wrong and this frame
    /// desynchronises. misc2 bit 1 is the meter flagging mains voltage, and
    /// auto-range settled on 600V (range byte 0x03).
    /// As [`real_frame_temp_dual_probe`], for the V AC frame.
    pub(crate) fn real_frame_vac_hz() -> Vec<u8> {
        hex(
            "02 0E 03 21 11 03 52 38 6F 43 20 56 41 43 00 00 00 00 00 F6 08 48 42 \
             20 48 7A 00 00 00 00 00 5A D5 F8 9F 41 20 6D 73 00 43 00 00 00 00 3D \
             06 71 43 56 41 43 00 00 00 00 00",
        )
    }

    #[test]
    fn parse_real_frame_vac_hz_bargraph() {
        let payload = real_frame_vac_hz();
        assert_eq!(payload.len(), 57);

        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=V AC Hz
mode_raw=0x1121
range_raw=0x03
value=Normal(239.22000122070313)
unit=V
range_label=600V
display_raw=Some("239.22")
flags=auto_range,hv_warning
aux=2
aux1=Frequency value=Normal(50.008750915527344) unit=Hz display_raw=Some("50.01") elapsed_secs=None
aux2=Period value=Normal(19.99650001525879) unit=ms display_raw=Some("20.00") elapsed_secs=None
raw_payload=57"#
        );
    }

    #[test]
    fn decode_mode_word_unknown() {
        let s = decode_mode_word(0xFFFF);
        assert!(crate::protocol::is_unknown_mode(&s));
    }

    #[test]
    fn parse_nan_is_no_reading() {
        let payload = make_payload(0x5111, f32::NAN, 0x00, b"~\0\0\0\0\0\0\0", 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Ω
mode_raw=0x5111
range_raw=0x00
value=NoReading("?")
unit=Ω
range_label=Auto
display_raw=None
flags=
aux=0
raw_payload=19"#
        );
    }

    #[test]
    fn parse_payload_too_short() {
        let payload = vec![0x02, 0x00, 0x00, 0x11, 0x31]; // 5 bytes, need >= 19
        assert!(parse_measurement(&payload).is_err());
    }

    #[test]
    fn mode_raw_preserved() {
        let payload = make_payload(0x7211, 50.0, 0x00, b"%\0\0\0\0\0\0\0", 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode_raw, 0x7211);
        assert_eq!(m.mode, "Duty %");
        // Range byte 0 answers "Auto" before the mode's ladder is consulted,
        // so this fixed-range mode reads as auto-ranging; a real meter sends
        // range byte 1 there (research spec §7).
        assert_eq!(m.range_label, "Auto");
    }

    /// The precision byte's high nibble is the decimal-place count: the three
    /// payloads below ask for 4, 2 and 0 places.
    #[test]
    fn display_raw_uses_precision_decimal_places() {
        // precision 0x40 => bits 4-7 = 4 decimal places
        let payload = make_payload(0x3111, 12.345, 0x40, b"VDC\0\0\0\0\0", 0x00, 0x01);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("12.3450"));

        // precision 0x20 => bits 4-7 = 2 decimal places
        let payload = make_payload(0x1111, 230.5, 0x20, b"VAC\0\0\0\0\0", 0x00, 0x00);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("230.50"));

        // precision 0x00 => 0 decimal places
        let payload = make_payload(0x5111, 470.0, 0x00, b"~\0\0\0\0\0\0\0", 0x00, 0x01);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("470"));
    }

    #[test]
    fn range_label_auto() {
        assert_eq!(lookup_range_label(0x3111, 0x00), "Auto");
        assert_eq!(lookup_range_label(0x5111, 0x00), "Auto");
    }

    #[test]
    fn range_label_voltage() {
        assert_eq!(lookup_range_label(0x3111, 1), "6V");
        assert_eq!(lookup_range_label(0x3111, 2), "60V");
        assert_eq!(lookup_range_label(0x3111, 3), "600V");
        assert_eq!(lookup_range_label(0x3111, 4), "1000V");
        // V AC uses same ranges
        assert_eq!(lookup_range_label(0x1111, 2), "60V");
    }

    #[test]
    fn range_label_millivolt() {
        assert_eq!(lookup_range_label(0x4111, 1), "60mV");
        assert_eq!(lookup_range_label(0x4111, 2), "600mV");
        assert_eq!(lookup_range_label(0x2111, 1), "60mV");
    }

    #[test]
    fn range_label_resistance() {
        assert_eq!(lookup_range_label(0x5111, 1), "600\u{3a9}");
        assert_eq!(lookup_range_label(0x5111, 3), "60k\u{3a9}");
        assert_eq!(lookup_range_label(0x5111, 6), "60M\u{3a9}");
    }

    #[test]
    fn range_label_capacitance() {
        assert_eq!(lookup_range_label(0x6211, 1), "6nF");
        assert_eq!(lookup_range_label(0x6211, 4), "6\u{00B5}F");
        assert_eq!(lookup_range_label(0x6211, 8), "60mF");
    }

    #[test]
    fn range_label_frequency() {
        assert_eq!(lookup_range_label(0x7111, 1), "60Hz");
        assert_eq!(lookup_range_label(0x7111, 5), "600kHz");
        assert_eq!(lookup_range_label(0x7111, 7), "60MHz");
    }

    #[test]
    fn range_label_current() {
        assert_eq!(lookup_range_label(0x8111, 1), "600\u{00B5}A");
        assert_eq!(lookup_range_label(0x9111, 2), "600mA");
        // A current: fixed range
        assert_eq!(lookup_range_label(0xA111, 1), "");
    }

    #[test]
    fn range_label_fixed_range_modes() {
        // Temperature, continuity, conductance, diode: no range label
        assert_eq!(lookup_range_label(0x4211, 1), ""); // Temp C
        assert_eq!(lookup_range_label(0x5211, 1), ""); // Continuity
        assert_eq!(lookup_range_label(0x5311, 1), ""); // Conductance
        assert_eq!(lookup_range_label(0x6111, 1), ""); // Diode
        assert_eq!(lookup_range_label(0x7211, 1), ""); // Duty cycle
    }

    /// The range byte is at payload[5], which `make_payload` sets to 0x00 —
    /// the meter's autorange.
    #[test]
    fn range_raw_populated() {
        let payload = make_payload(0x3111, 12.0, 0x20, b"VDC\0\0\0\0\0", 0x00, 0x01);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.range_raw, 0x00);
        assert_eq!(m.range_label, "Auto");
    }

    /// Build a full value block (13 bytes): float32 LE + precision + unit(8).
    fn full_value(val: f32, precision: u8, unit: &[u8; 8]) -> Vec<u8> {
        let mut v = val.to_le_bytes().to_vec();
        v.push(precision);
        v.extend_from_slice(unit);
        v
    }

    /// Build a short value block (5 bytes): float32 LE + precision.
    fn short_value(val: f32, precision: u8) -> Vec<u8> {
        let mut v = val.to_le_bytes().to_vec();
        v.push(precision);
        v
    }

    /// Build a relative format payload (format 0x10).
    pub(crate) fn make_relative_payload(
        mode: u16,
        delta: f32,
        reference: f32,
        absolute: f32,
    ) -> Vec<u8> {
        let mbytes = mode.to_le_bytes();
        let mut p = vec![
            0x02, // type
            0x10, // misc: format_type=1 (relative) in bits 4-6
            0x01, // misc2: auto_range
            mbytes[0], mbytes[1], 0x00, // range
        ];
        p.extend_from_slice(&full_value(delta, 0x30, b"VDC\0\0\0\0\0"));
        p.extend_from_slice(&full_value(reference, 0x30, b"VDC\0\0\0\0\0"));
        p.extend_from_slice(&full_value(absolute, 0x30, b"VDC\0\0\0\0\0"));
        p
    }

    /// The main value is the delta; reference and absolute follow as
    /// sub-values.
    #[test]
    fn parse_relative_format() {
        let payload = make_relative_payload(0x3112, 2.345, 10.0, 12.345);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=V DC REL
mode_raw=0x3112
range_raw=0x00
value=Normal(2.3450000286102295)
unit=V
range_label=Auto
display_raw=Some("2.345")
main_label=Relative
flags=rel,auto_range
aux=2
aux1=Reference value=Normal(10.0) unit=V display_raw=Some("10.000") elapsed_secs=None
aux2=Absolute value=Normal(12.345000267028809) unit=V display_raw=Some("12.345") elapsed_secs=None
raw_payload=45"#
        );
    }

    #[test]
    fn parse_relative_too_short() {
        // 6 header + only 26 bytes of data (need 39)
        let mut payload = vec![0x02, 0x10, 0x01, 0x11, 0x31, 0x00];
        payload.extend_from_slice(&full_value(1.0, 0x20, b"VDC\0\0\0\0\0"));
        payload.extend_from_slice(&full_value(2.0, 0x20, b"VDC\0\0\0\0\0"));
        // Missing third value
        assert!(parse_measurement(&payload).is_err());
    }

    /// A MIN/MAX-format payload (misc format_type 2) — how the meter reports
    /// while SET_MIN_MAX is on, which is what sets the MIN and MAX flags.
    pub(crate) fn minmax_payload(mode: u16) -> Vec<u8> {
        let mbytes = mode.to_le_bytes();
        let mut payload = vec![
            0x02, // type
            0x20, // misc: format_type=2 (minmax)
            0x01, // misc2: auto_range
            mbytes[0], mbytes[1], 0x00, // range
        ];
        // current: 5.0
        payload.extend_from_slice(&short_value(5.0, 0x30));
        // max: 10.0, timestamp 120s
        payload.extend_from_slice(&short_value(10.0, 0x30));
        payload.extend_from_slice(&120u32.to_le_bytes());
        // avg: 7.5, timestamp 60s
        payload.extend_from_slice(&short_value(7.5, 0x30));
        payload.extend_from_slice(&60u32.to_le_bytes());
        // min: 3.0, timestamp 30s
        payload.extend_from_slice(&short_value(3.0, 0x30));
        payload.extend_from_slice(&30u32.to_le_bytes());
        // shared unit
        payload.extend_from_slice(b"VDC\0\0\0\0\0");
        payload
    }

    /// The main value is the current reading; max, average and min follow as
    /// sub-values, the extremes with the second each was set and the average
    /// with the seconds it covers.
    #[test]
    fn parse_minmax_format() {
        let payload = minmax_payload(0x3111);
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=V DC
mode_raw=0x3111
range_raw=0x00
value=Normal(5.0)
unit=V
range_label=Auto
display_raw=Some("5.000")
flags=auto_range,min,max
aux=3
aux1=Max value=Normal(10.0) unit=V display_raw=Some("10.000") elapsed_secs=Some(At(120))
aux2=Average value=Normal(7.5) unit=V display_raw=Some("7.500") elapsed_secs=Some(Over(60))
aux3=Min value=Normal(3.0) unit=V display_raw=Some("3.000") elapsed_secs=Some(At(30))
raw_payload=46"#
        );
    }

    #[test]
    fn parse_minmax_too_short() {
        let mbytes = 0x3111u16.to_le_bytes();
        let mut payload = vec![0x02, 0x20, 0x01, mbytes[0], mbytes[1], 0x00];
        // Only 10 bytes of data (need 40)
        payload.extend_from_slice(&short_value(5.0, 0x30));
        payload.extend_from_slice(&short_value(10.0, 0x30));
        assert!(parse_measurement(&payload).is_err());
    }

    /// The main value is the peak max; the peak min follows as a sub-value.
    #[test]
    fn parse_peak_format() {
        let mbytes = 0x3131u16.to_le_bytes(); // V DC Peak
        let mut payload = vec![
            0x02, // type
            0x40, // misc: format_type=4 (peak)
            0x01, // misc2: auto_range
            mbytes[0], mbytes[1], 0x00, // range
        ];
        payload.extend_from_slice(&full_value(15.0, 0x30, b"VDC\0\0\0\0\0"));
        payload.extend_from_slice(&full_value(-3.0, 0x30, b"VDC\0\0\0\0\0"));

        let m = parse_measurement(&payload).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=V DC Peak
mode_raw=0x3131
range_raw=0x00
value=Normal(15.0)
unit=V
range_label=Auto
display_raw=Some("15.000")
main_label=Peak Max
flags=auto_range,peak_max,peak_min
aux=1
aux1=Peak Min value=Normal(-3.0) unit=V display_raw=Some("-3.000") elapsed_secs=None
raw_payload=32"#
        );
    }

    #[test]
    fn parse_peak_too_short() {
        let mbytes = 0x3131u16.to_le_bytes();
        let mut payload = vec![0x02, 0x40, 0x01, mbytes[0], mbytes[1], 0x00];
        // Only one full value (need two)
        payload.extend_from_slice(&full_value(15.0, 0x30, b"VDC\0\0\0\0\0"));
        assert!(parse_measurement(&payload).is_err());
    }

    #[test]
    fn parse_lead_error_flag() {
        let payload = make_payload(0x3111, 1.0, 0x00, b"VDC\0\0\0\0\0", 0x00, 0x08);
        let m = parse_measurement(&payload).unwrap();
        assert!(m.flags.lead_error);
    }

    #[test]
    fn parse_comp_flag() {
        let payload = make_payload(0x3111, 1.0, 0x00, b"VDC\0\0\0\0\0", 0x00, 0x10);
        let m = parse_measurement(&payload).unwrap();
        assert!(m.flags.comp);
    }

    #[test]
    fn parse_record_flag() {
        let payload = make_payload(0x3111, 1.0, 0x00, b"VDC\0\0\0\0\0", 0x00, 0x20);
        let m = parse_measurement(&payload).unwrap();
        assert!(m.flags.record);
    }

    /// While recording, the times after the reading are not sub-values,
    /// whatever the aux, bar and REL bits say (spec §5.5): V AC Hz one hour
    /// in with one to go, and the same in REL.
    #[test]
    fn a_recording_s_times_are_no_sub_values() {
        for misc in [0x0E, 0x1E] {
            let mut payload = make_payload(0x1121, 230.5, 0x10, b"VAC\0\0\0\0\0", misc, 0x21);
            payload.truncate(HEADER_LEN + FULL_VALUE_LEN);
            for field in [3600u32, 3600, 720, 0] {
                payload.extend_from_slice(&field.to_le_bytes());
            }
            let (m, reports) = parse_reporting(&payload);
            let m = m.unwrap();
            assert!(reports.is_empty(), "{reports:?}");
            assert!(m.flags.record);
            assert_eq!(m.display_raw.as_deref(), Some("230.5"));
            assert!(m.aux_values.is_empty(), "{:?}", m.aux_values);
        }
    }

    /// A normal-format frame with COMP active carries the result and the two
    /// limits as sub-values: INNER, PASS, high 10.0 and low 1.0, with the limits'
    /// digits in the low nibble as spec §5.4 has them, `0x04` as captured
    /// on V DC.
    #[test]
    fn parse_comp_extension() {
        let (m, reports) = parse_reporting(&comp_payload(0, 0, 0x04, 10.0, Some(1.0)));
        assert!(reports.is_empty(), "{reports:?}");
        let m = m.unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=V DC
mode_raw=0x3111
range_raw=0x00
value=Normal(5.0)
unit=V
range_label=Auto
display_raw=Some("5.000")
flags=auto_range,comp
aux=3
aux1=COMP INNER value=Verdict { pass: true } unit=\0 display_raw=None elapsed_secs=None
aux2=COMP High value=Normal(10.0) unit=V display_raw=Some("10.0000") elapsed_secs=None
aux3=COMP Low value=Normal(1.0) unit=V display_raw=Some("1.0000") elapsed_secs=None
raw_payload=30"#
                .replace("\\0", "\0")
        );
    }

    /// OUTER (mode 1) carries a low limit as INNER does; the other modes
    /// have the high limit alone (spec §5.4).
    #[test]
    fn only_inner_and_outer_carry_a_low_limit() {
        for (comp_mode, labels) in [
            (1, &["COMP OUTER", "COMP High", "COMP Low"][..]),
            (2, &["COMP <Value", "COMP High"][..]),
            (3, &["COMP >Value", "COMP High"][..]),
        ] {
            let (m, reports) = parse_reporting(&comp_payload(comp_mode, 0, 0x04, 10.0, Some(1.0)));
            assert!(reports.is_empty(), "{reports:?}");
            let m = m.unwrap();
            let aux: Vec<&str> = m.aux_values.iter().map(|a| a.label.as_ref()).collect();
            assert_eq!(aux, labels, "mode {comp_mode}");
        }
    }

    /// An optional section the frame's bits announce but its length cuts
    /// off is dropped without a report, as it stands: a missing aux value,
    /// the second of two, and INNER's low limit.
    #[test]
    fn a_cut_optional_section_is_dropped_silently() {
        let t1 = full_value(23.5, 0x10, CELSIUS);
        let t2 = full_value(21.0, 0x10, CELSIUS);
        for (payload, labels) in [
            (frame(0x02, 0x01, 0x4211, 0, &[&t1]), &[][..]),
            (frame(0x06, 0x01, 0x4211, 0, &[&t1, &t2]), &["T2"][..]),
            (
                comp_payload(0, 0, 0x04, 10.0, None),
                &["COMP INNER", "COMP High"][..],
            ),
        ] {
            let (m, reports) = parse_reporting(&payload);
            assert!(reports.is_empty(), "{reports:?}");
            let m = m.unwrap();
            let aux: Vec<&str> = m.aux_values.iter().map(|a| a.label.as_ref()).collect();
            assert_eq!(aux, labels);
        }
    }

    #[test]
    fn parse_normal_with_aux1() {
        let mbytes = 0x4211u16.to_le_bytes(); // Temp C T1(T2)
        let mut payload = vec![
            0x02, // type
            0x02, // misc: bit 1 = has aux1
            0x01, // misc2: auto_range
            mbytes[0], mbytes[1], 0x00, // range
        ];
        // Main value: T1
        payload.extend_from_slice(&full_value(23.5, 0x10, b"\xB0C\0\0\0\0\0\0"));
        // Aux1: T2
        payload.extend_from_slice(&full_value(21.0, 0x10, b"\xB0C\0\0\0\0\0\0"));

        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "\u{00B0}C");
        assert_eq!(m.aux_values.len(), 1);
        assert_eq!(m.aux_values[0].label, "T2");
        assert!(
            matches!(m.aux_values[0].value, MeasuredValue::Normal(v) if (v - 21.0).abs() < 0.01)
        );
    }

    // --- Unrecognised data (protocol::unrecognised) -----------------------

    use crate::protocol::capture_reports;

    const VDC: &[u8; 8] = b"VDC\0\0\0\0\0";
    const CELSIUS: &[u8; 8] = b"\xB0C\0\0\0\0\0\0";

    /// Parse `payload`, keeping what it reported.
    fn parse_reporting(payload: &[u8]) -> (Result<Measurement>, Vec<String>) {
        capture_reports(|| parse_measurement(payload))
    }

    /// A measurement payload: the six header bytes, then `body`.
    fn frame(misc: u8, misc2: u8, mode: u16, range: u8, body: &[&[u8]]) -> Vec<u8> {
        let [lo, hi] = mode.to_le_bytes();
        let mut p = vec![0x02, misc, misc2, lo, hi, range];
        for part in body {
            p.extend_from_slice(part);
        }
        p
    }

    /// A normal-format V DC frame with the COMP extension (misc2 bit 4).
    fn comp_payload(
        comp_mode: u8,
        result: u8,
        precision: u8,
        high: f32,
        low: Option<f32>,
    ) -> Vec<u8> {
        let mut comp = vec![comp_mode, result, precision];
        comp.extend_from_slice(&high.to_le_bytes());
        if let Some(low) = low {
            comp.extend_from_slice(&low.to_le_bytes());
        }
        frame(0x00, 0x11, 0x3111, 0, &[&full_value(5.0, 0x30, VDC), &comp])
    }

    /// The highest manual rung research spec §7 and §7.1 give each dial
    /// family. A fixed range reports 1, as the real temperature frame does.
    fn top_rung(word: u16) -> u8 {
        match word >> 8 {
            0x11 | 0x31 | 0x72 | 0x73 => 4,
            0x21 | 0x41 | 0x81 | 0x82 | 0x91 | 0x92 => 2,
            0x51 => 6,
            0x62 => 8,
            0x71 => 7,
            _ => 1,
        }
    }

    /// The captured payloads, and frames shaped as the spec documents them.
    fn documented_payloads() -> Vec<Vec<u8>> {
        let mut payloads = vec![
            real_frame_temp_dual_probe(),
            real_frame_vac_hz(),
            // V DC, leads open, bargraph only (PR #8; golden
            // `vdc_open_leads.yaml`).
            hex(
                "02 08 01 11 31 01 AF 73 D1 38 40 56 44 43 00 00 00 00 00 60 A2 23 BC \
                 56 44 43 00 00 00 00 00",
            ),
        ];
        // Every spec §6 word, on every rung of its family's ladder.
        for word in mode::known_words() {
            for range in 0..=top_rung(word) {
                let mut p = make_payload(word, 1.5, 0x10, VDC, 0x00, 0x01);
                p[5] = range;
                payloads.push(p);
            }
        }
        // The sub-values §6 names: the other probe on the T1/T2
        // arrangements, frequency and period on the Hz variants.
        for word in [0x4211, 0x4212, 0x4221, 0x4222, 0x4311, 0x4321] {
            let t = full_value(21.5, 0x10, CELSIUS);
            payloads.push(frame(0x02, 0x01, word, 1, &[&t, &t]));
        }
        let bargraph = [&230.0f32.to_le_bytes()[..], b"VAC\0\0\0\0\0".as_slice()].concat();
        for word in [0x1121, 0x2121, 0x8221, 0x9221, 0xA221] {
            let main = full_value(230.0, 0x20, b"VAC\0\0\0\0\0");
            let hz = full_value(50.0, 0x20, b"Hz\0\0\0\0\0\0");
            let period = full_value(20.0, 0x20, b"ms\0\0\0\0\0\0");
            payloads.push(frame(
                0x0E,
                0x03,
                word,
                1,
                &[&main, &hz, &period, &bargraph],
            ));
        }
        // The other formats, every documented status bit, and overloads.
        payloads.push(make_relative_payload(0x3112, 2.345, 10.0, 12.345));
        payloads.push(minmax_payload(0x3111));
        let peak = [full_value(15.0, 0x30, VDC), full_value(-3.0, 0x30, VDC)];
        payloads.push(frame(0x40, 0x01, 0x3131, 0, &[&peak[0], &peak[1]]));
        payloads.push(make_payload(0x3111, 1.5, 0x10, VDC, 0x80, 0x2B));
        for (value, precision) in [
            (0.0, 0x01),
            (0.0, 0x02),
            (9.9, 0x41),
            (f32::NAN, 0x01),
            (f32::INFINITY, 0x01),
            (f32::NEG_INFINITY, 0x02),
        ] {
            payloads.push(make_payload(
                0x5111,
                value,
                precision,
                b"~\0\0\0\0\0\0\0",
                0,
                1,
            ));
        }
        for (comp_mode, result) in [(0, 0), (1, 1), (2, 0), (3, 1)] {
            let low = (comp_mode < 2).then_some(1.0);
            payloads.push(comp_payload(comp_mode, result, 0x0F, 10.0, low));
        }
        payloads
    }

    /// The documented payloads report nothing: a report there would warn
    /// every user of the meter.
    #[test]
    fn documented_frames_report_nothing() {
        for payload in &documented_payloads() {
            let (m, reports) = parse_reporting(payload);
            assert!(m.is_ok(), "{payload:02X?}: {m:?}");
            assert!(reports.is_empty(), "{payload:02X?}: {reports:?}");
        }
    }

    /// A word outside §6 keeps the label it always had.
    #[test]
    fn a_mode_word_off_the_spec_table_is_reported() {
        for (word, shown) in [
            (0x4131, "mV DC Peak"),  // the alternative mV DC Peak code
            (0x1122, "V AC Hz REL"), // no REL on a Hz variant
            (0x1113, "V AC"),        // no n0 = 3
            (0x3141, "V DC"),        // no n1 = 4 on V DC
            (0x5121, "Ω"),           // one variant only
            (0x4251, "°C"),          // no fifth probe arrangement
            (0xB111, "Unknown(0xb111)"),
            (0x6311, "Unknown(0x6311)"),
            (0x5411, "Unknown(0x5411)"), // no fourth Ω sub-function
            (0x9311, "Unknown(0x9311)"), // nor a third mA one
            (0xA311, "Unknown(0xa311)"), // nor a third A one
        ] {
            let (m, reports) = parse_reporting(&make_payload(word, 1.5, 0x10, VDC, 0, 1));
            assert_eq!(m.unwrap().mode, shown);
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised mode word: {word:#06x}, shown as {shown}"
                )]
            );
        }
    }

    /// One rung past each family's ladder is reported, except on duty cycle
    /// and pulse width, whose range bytes nothing names: there only §7's
    /// cap of 8 applies.
    #[test]
    fn a_range_byte_past_the_ladder_is_reported() {
        for word in mode::known_words() {
            let range = top_rung(word) + 1;
            let mut p = make_payload(word, 1.5, 0x10, VDC, 0, 1);
            p[5] = range;
            let (m, reports) = parse_reporting(&p);
            assert_eq!(m.unwrap().range_raw, range);
            if matches!(word >> 8, 0x72 | 0x73) {
                assert!(reports.is_empty(), "{word:#06x}: {reports:?}");
            } else {
                assert_eq!(
                    reports,
                    [format!(
                        "ut181a: unrecognised range byte: mode {word:#06x} range {range:#04x}"
                    )]
                );
            }
        }

        for (word, range) in [(0x7211, 9), (0x7312, 0xFF)] {
            let mut p = make_payload(word, 1.5, 0x10, b"%\0\0\0\0\0\0\0", 0, 0);
            p[5] = range;
            let (_, reports) = parse_reporting(&p);
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised range byte: mode {word:#06x} range {range:#04x}"
                )]
            );
        }

        // A word from no family: the word, and the byte past the cap.
        let mut p = make_payload(0xB111, 1.5, 0x10, VDC, 0, 0);
        p[5] = 9;
        let (_, reports) = parse_reporting(&p);
        assert_eq!(
            reports,
            [
                "ut181a: unrecognised mode word: 0xb111, shown as Unknown(0xb111)",
                "ut181a: unrecognised range byte: mode 0xb111 range 0x09",
            ]
        );
    }

    /// NaN or infinity with neither overload bit is no reading, reported.
    #[test]
    fn a_non_finite_value_without_an_overload_bit_is_reported() {
        for bits in [0x7FC0_0000u32, 0x7F80_0000, 0xFF80_0000] {
            let value = f32::from_bits(bits);
            let p = make_payload(0x5111, value, 0x20, b"~\0\0\0\0\0\0\0", 0, 1);
            let (m, reports) = parse_reporting(&p);
            let m = m.unwrap();
            assert!(matches!(m.value, MeasuredValue::NoReading("?")), "{m:?}");
            assert_eq!(m.display_raw, None);
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised float: {value} ({bits:#010x}) without an overload bit, \
                     shown as no reading"
                )]
            );
        }

        // A MIN/MAX short value too.
        let mut p = minmax_payload(0x3111);
        p[6..10].copy_from_slice(&0x7FC0_0000u32.to_le_bytes());
        let (m, reports) = parse_reporting(&p);
        assert!(matches!(m.unwrap().value, MeasuredValue::NoReading("?")));
        assert_eq!(
            reports,
            [
                "ut181a: unrecognised float: NaN (0x7fc00000) without an overload bit, shown as no reading"
            ]
        );
    }

    /// Precision bits 2-3, or both overload bits, are outside §5.2; the
    /// value is read as before.
    #[test]
    fn undefined_precision_bits_are_reported() {
        for (precision, display) in [
            (0x04, Some("1")),
            (0x28, Some("1.25")),
            (0x03, None),
            (0x43, None),
        ] {
            let p = make_payload(0x3111, 1.25, precision, VDC, 0, 1);
            let (m, reports) = parse_reporting(&p);
            assert_eq!(m.unwrap().display_raw.as_deref(), display);
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised precision byte: {precision:#04x}"
                )]
            );
        }

        // A MIN/MAX short value too.
        let mut p = minmax_payload(0x3111);
        p[10] = 0x3C;
        let (m, reports) = parse_reporting(&p);
        assert_eq!(m.unwrap().display_raw.as_deref(), Some("5.000"));
        assert_eq!(reports, ["ut181a: unrecognised precision byte: 0x3c"]);
    }

    /// §5.2's blank value — both overload bits over 0.0 — is no reading, in
    /// every slot, and nothing to report. Frames from @diego351's UT181A
    /// (issue #5, 2026-09-27): Hz just after a range switch, and µA DC AC+DC
    /// as the meter entered Peak.
    #[test]
    fn a_blank_value_is_no_reading() {
        let (m, reports) = parse_reporting(&hex(
            "02 08 00 11 71 01 00 00 00 00 33 48 7A 00 00 10 00 00 00 00 00 00 00 \
             48 7A 00 00 00 00 00 00",
        ));
        let m = m.unwrap();
        assert!(matches!(m.value, MeasuredValue::NoReading("----")));
        assert_eq!(m.display_raw, None);
        assert!(reports.is_empty(), "{reports:?}");

        let (m, reports) = parse_reporting(&hex(
            "02 06 01 21 81 01 00 00 00 00 13 75 41 61 63 2B 64 63 00 00 00 00 00 \
             13 75 41 41 43 00 00 00 00 00 00 00 00 13 75 41 44 43 00 2B 64 63",
        ));
        let m = m.unwrap();
        assert!(matches!(m.value, MeasuredValue::NoReading("----")));
        assert!(
            m.aux_values
                .iter()
                .all(|a| matches!(a.value, MeasuredValue::NoReading("----")))
        );
        assert!(
            !reports.iter().any(|r| r.contains("precision")),
            "{reports:?}"
        );

        // A MIN/MAX slot before its first reading.
        let mut p = minmax_payload(0x3111);
        p[11..15].copy_from_slice(&0.0f32.to_le_bytes());
        p[15] = 0x13;
        let (m, reports) = parse_reporting(&p);
        let m = m.unwrap();
        assert!(matches!(
            m.aux_values[0].value,
            MeasuredValue::NoReading("----")
        ));
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// misc bit 0 and misc2 bits 2, 6 and 7 are undefined (§5.1); the flags
    /// read the same.
    #[test]
    fn undefined_misc_bits_are_reported() {
        for (misc, misc2) in [(0x01, 0x01), (0x00, 0x05), (0x80, 0x41), (0x00, 0x81)] {
            let p = make_payload(0x3111, 1.5, 0x10, VDC, misc, misc2);
            let (m, reports) = parse_reporting(&p);
            let m = m.unwrap();
            assert_eq!(m.flags.hold, misc & 0x80 != 0);
            assert_eq!(m.flags.auto_range, misc2 & 0x01 != 0);
            assert!(m.aux_values.is_empty());
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised misc bits: misc {misc:#04x} misc2 {misc2:#04x}"
                )]
            );
        }

        // Every MIN/MAX frame sets misc bit 0 (issue #5, 2026-09-27).
        let mut p = minmax_payload(0x3111);
        p[1] |= 0x07;
        let (m, reports) = parse_reporting(&p);
        assert!(m.unwrap().flags.max);
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Formats 0x30, 0x50, 0x60 and 0x70 are read as normal, as before, and
    /// one too short for that still fails.
    #[test]
    fn an_undocumented_format_type_is_reported() {
        for misc in [0x30, 0x50, 0x60, 0x70] {
            let p = make_payload(0x3111, 1.5, 0x10, VDC, misc, 0x01);
            let (m, reports) = parse_reporting(&p);
            let m = m.unwrap();
            assert_eq!(m.display_raw.as_deref(), Some("1.5"));
            assert!(!(m.flags.rel || m.flags.min || m.flags.max || m.flags.peak_max));
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised format type: {misc:#04x}, read as normal"
                )]
            );
        }

        let p = make_payload(0x3111, 1.5, 0x10, VDC, 0x30, 0x01);
        let (m, reports) = parse_reporting(&p[..10]);
        assert!(m.is_err());
        assert_eq!(
            reports,
            ["ut181a: unrecognised format type: 0x30, read as normal"]
        );
    }

    /// A limit that is not finite is no reading; the other keeps its digits.
    #[test]
    fn a_non_finite_comp_limit_is_no_reading() {
        let (m, _) = parse_reporting(&comp_payload(2, 0, 0x03, f32::INFINITY, None));
        let m = m.unwrap();
        assert!(matches!(
            m.aux_values[1].value,
            MeasuredValue::NoReading("?")
        ));
        assert_eq!(m.aux_values[1].display_raw, None);

        let (m, _) = parse_reporting(&comp_payload(0, 1, 0x03, 10.0, Some(f32::NAN)));
        let m = m.unwrap();
        assert!(matches!(m.aux_values[1].value, MeasuredValue::Normal(v) if v == 10.0));
        assert_eq!(m.aux_values[1].display_raw.as_deref(), Some("10.000"));
        assert!(matches!(
            m.aux_values[2].value,
            MeasuredValue::NoReading("?")
        ));
        assert_eq!(m.aux_values[2].display_raw, None);
    }

    /// A COMP mode past ABOVE, a result past FAIL, digits past the low
    /// nibble or a non-finite limit (§5.4) keep each limit's row; the first two
    /// give no result.
    #[test]
    fn undocumented_comp_fields_are_reported() {
        for (p, rows) in [
            (comp_payload(4, 0, 0x03, 10.0, None), 1),
            (comp_payload(2, 2, 0x03, 10.0, None), 1),
            (comp_payload(3, 0, 0x13, 10.0, None), 2),
            (comp_payload(2, 0, 0x03, f32::INFINITY, None), 2),
            (comp_payload(0, 1, 0x03, 10.0, Some(f32::NAN)), 3),
        ] {
            let (m, reports) = parse_reporting(&p);
            assert_eq!(m.unwrap().aux_values.len(), rows, "{p:02X?}");
            assert_eq!(
                reports,
                [format!(
                    "ut181a: unrecognised comp field: {:02X?}",
                    &p[19..]
                )]
            );
        }
    }

    /// A sub-value where §6 names none keeps its positional label.
    #[test]
    fn a_sub_value_in_an_unnamed_slot_is_reported() {
        let v = full_value(1.5, 0x10, VDC);
        let t = full_value(21.5, 0x10, CELSIUS);
        for (p, labels, expected) in [
            (
                frame(0x02, 0x01, 0x3111, 0, &[&v, &v]),
                &["Aux1"][..],
                &["Aux1 in mode 0x3111"][..],
            ),
            (
                frame(0x06, 0x01, 0x3111, 0, &[&v, &v, &v]),
                &["Aux1", "Aux2"][..],
                &["Aux1 in mode 0x3111", "Aux2 in mode 0x3111"][..],
            ),
            (
                frame(0x02, 0x01, 0x1141, 4, &[&v, &v]),
                &["Aux1"][..],
                &["Aux1 in mode 0x1141"][..],
            ),
            (
                frame(0x06, 0x01, 0x4211, 1, &[&t, &t, &t]),
                &["T2", "Aux2"][..],
                &["Aux2 in mode 0x4211"][..],
            ),
        ] {
            let (m, reports) = parse_reporting(&p);
            let got: Vec<String> = m
                .unwrap()
                .aux_values
                .iter()
                .map(|a| a.label.to_string())
                .collect();
            assert_eq!(got, labels);
            let expected: Vec<String> = expected
                .iter()
                .map(|e| format!("ut181a: unrecognised aux value: {e}"))
                .collect();
            assert_eq!(reports, expected);
        }
    }

    /// The list holds exactly the labels of the readings parsed without a
    /// report: the documented payloads, and every spec §6 word with both
    /// sub-values on every rung.
    #[test]
    fn the_listed_labels_are_the_quiet_readings() {
        use crate::text::TextKind;
        let all = crate::text::listed();
        let protocol = super::super::Ut181aProtocol::new();
        let mut payloads = documented_payloads();
        for word in mode::known_words() {
            for range in 0..=top_rung(word) {
                let v = full_value(1.5, 0x10, VDC);
                payloads.push(frame(0x06, 0x01, word, range, &[&v, &v, &v]));
            }
        }
        let mut read = std::collections::BTreeSet::new();
        for payload in &payloads {
            let (m, reports) = parse_reporting(payload);
            let m = m.unwrap();
            if reports.is_empty() {
                crate::text::assert_listed(all, &protocol, &m, "ut181a");
                read.insert((TextKind::Mode, m.mode.to_string()));
                read.insert((TextKind::Range, m.range_label.to_string()));
                for aux in &m.aux_values {
                    read.insert((TextKind::Aux, aux.label.to_string()));
                }
            }
        }
        read.remove(&(TextKind::Range, String::new()));
        let kinds = [TextKind::Mode, TextKind::Range, TextKind::Aux];
        assert_eq!(all.of_device("ut181a", &kinds), read);
    }
}
