//! AiLink live frames: finding them in the stream, and frame → [`Measurement`]
//! (`docs/research/ailink/reverse-engineered-protocol.md` §4).
//!
//! A frame is the meter's LCD, one low nibble per byte: four seven-segment
//! digits and the annunciators (§4.2). It carries no number, no range code
//! and no checksum; the reading is what the digits spell, and its unit and
//! function what the annunciators light (§4.3, §4.4).

use super::{ID, report};
use crate::error::{Error, Result};
use crate::flags::StatusFlags;
use crate::measurement::{MeasuredValue, Measurement};
use crate::protocol::unknown_mode16;
use log::debug;
use std::borrow::Cow;

/// A frame: 15 bytes, no header, length or checksum (§4.1).
pub(super) const FRAME_LEN: usize = 15;

/// Whether `bytes` is a frame: byte *i*'s high nibble is *i* + 1 (§4.1).
pub(crate) fn is_frame(bytes: &[u8]) -> bool {
    bytes.len() == FRAME_LEN && bytes.iter().zip(1u8..).all(|(b, i)| b >> 4 == i)
}

/// The offset of the first frame in `buf`.
pub(super) fn first_frame(buf: &[u8]) -> Option<usize> {
    buf.windows(FRAME_LEN).position(is_frame)
}

/// Find the first frame in `buf`, for
/// [`crate::protocol::framing::read_frame`].
///
/// The transport joins notifications into one byte stream, so a frame is
/// found by its index nibbles alone, wherever it starts (§4.1); what comes
/// before it — an A6 frame (§5.1), a frame cut short, other bytes — goes
/// with it. `Ok(None)` until a whole frame has arrived. Never fails.
pub(super) fn extract(buf: &[u8]) -> Result<Option<(Vec<u8>, usize)>> {
    let Some(at) = first_frame(buf) else {
        return Ok(None);
    };
    if at > 0 {
        debug!(
            "{ID}: skipped {at} bytes before a frame: {:02X?}",
            &buf[..at]
        );
    }
    let end = at + FRAME_LEN;
    Ok(Some((buf[at..end].to_vec(), end)))
}

/// A digit pattern's point bit: a decimal point before digits 2-4, the
/// minus on digit 1 (§4.3).
const POINT: u8 = 0x10;

/// One seven-segment glyph (§4.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Glyph {
    Digit(u8),
    E,
    F,
    L,
    Dash,
    /// `00`, which the app drops (§4.3).
    Blank,
    /// A pattern §4.3 does not list.
    Unknown,
}

/// The patterns the app decodes, point bit clear (§4.3).
const GLYPHS: [(u8, Glyph); 14] = [
    (0xEB, Glyph::Digit(0)),
    (0x0A, Glyph::Digit(1)),
    (0xAD, Glyph::Digit(2)),
    (0x8F, Glyph::Digit(3)),
    (0x4E, Glyph::Digit(4)),
    (0xC7, Glyph::Digit(5)),
    (0xE7, Glyph::Digit(6)),
    (0x8A, Glyph::Digit(7)),
    (0xEF, Glyph::Digit(8)),
    (0xCF, Glyph::Digit(9)),
    (0xE5, Glyph::E),
    (0xE4, Glyph::F),
    (0x61, Glyph::L),
    (0x04, Glyph::Dash),
];

impl Glyph {
    /// The glyph `pattern` draws, its point bit aside (§4.3).
    fn of(pattern: u8) -> Self {
        match pattern & !POINT {
            0x00 => Glyph::Blank,
            p => GLYPHS
                .iter()
                .find(|(code, _)| *code == p)
                .map_or(Glyph::Unknown, |(_, glyph)| *glyph),
        }
    }

    /// How it reads in `display_raw`: a blank is a space.
    fn char(self) -> char {
        match self {
            Glyph::Digit(d) => char::from(b'0' + d),
            Glyph::E => 'E',
            Glyph::F => 'F',
            Glyph::L => 'L',
            Glyph::Dash => '-',
            Glyph::Blank => ' ',
            Glyph::Unknown => '?',
        }
    }
}

/// What the four digits show.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shown {
    Number(f64),
    /// `0` then `L`, wherever the points sit (§4.3) [INFERRED].
    Overload,
    /// Four dashes or four blanks, both glyphs §4.3 lists: no number, and
    /// nothing to report. What the meter means by them no source says.
    Idle,
    /// No number: letters, some dashes, or a gap between digits.
    Text,
    /// A pattern §4.3 does not list, already reported.
    Unrecognised,
}

/// The digits as read: what they show, and their text with the point and
/// sign.
struct Readout {
    shown: Shown,
    text: String,
}

/// Digit *n*'s pattern: the low nibbles of its byte pair, high first
/// (§4.3).
fn patterns(frame: &[u8]) -> [u8; 4] {
    std::array::from_fn(|n| ((frame[1 + 2 * n] & 0x0F) << 4) | (frame[2 + 2 * n] & 0x0F))
}

/// What digits that read as no glyph, text or two decimal points do. The
/// meter can send a frame while its LCD redraws, with a digit half drawn,
/// and never sent the same one twice running on our meters (§4.3): a stream
/// reports such digits only when the next frame's digits repeat them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum UnknownDigits {
    Report,
    /// Logged at debug level: likely a frame sent mid-redraw.
    Log,
}

/// The four digit patterns of `frame`, a frame [`is_frame`] accepts, for
/// telling a repeat from a frame sent mid-redraw.
pub(super) fn digits(frame: &[u8]) -> [u8; 4] {
    patterns(frame)
}

/// Report `what` in `frame`'s digits, or log it once as a frame likely sent
/// mid-redraw ([`UnknownDigits`]).
fn torn_or_report(frame: &[u8], what: &'static str, unknown: UnknownDigits) {
    match unknown {
        UnknownDigits::Report => report(frame, what),
        UnknownDigits::Log => debug!("{ID}: {what} §4.3 does not list, once: {frame:02X?}"),
    }
}

/// Read the four digits (§4.3).
///
/// The point on digit 1 is the minus; one on digit 2, 3 or 4 puts the
/// decimal point before that digit. Two of those are reported and the
/// leftmost kept. Blank digits are taken before the first lit one only.
fn read(frame: &[u8], unknown: UnknownDigits) -> Readout {
    let patterns = patterns(frame);
    let glyphs = patterns.map(Glyph::of);
    let negative = patterns[0] & POINT != 0;
    let mut points = (1..4).filter(|&i| patterns[i] & POINT != 0);
    let point = points.next();
    if points.next().is_some() {
        torn_or_report(frame, "decimal points", unknown);
    }

    let mut text = String::with_capacity(6);
    if negative {
        text.push('-');
    }
    for (i, glyph) in glyphs.iter().enumerate() {
        if point == Some(i) {
            text.push('.');
        }
        text.push(glyph.char());
    }

    let first_lit = glyphs.iter().position(|g| *g != Glyph::Blank);
    let lit: Vec<Glyph> = glyphs
        .iter()
        .copied()
        .filter(|g| *g != Glyph::Blank)
        .collect();
    let shown = if lit.contains(&Glyph::Unknown) {
        torn_or_report(frame, "digit glyph", unknown);
        Shown::Unrecognised
    } else if glyphs.iter().all(|g| *g == Glyph::Dash) || lit.is_empty() {
        Shown::Idle
    } else if lit == [Glyph::Digit(0), Glyph::L] {
        Shown::Overload
    } else if let Some(first) = first_lit
        && glyphs[first..].iter().all(|g| matches!(g, Glyph::Digit(_)))
    {
        number(&glyphs, point, negative)
    } else {
        Shown::Text
    };
    Readout { shown, text }
}

/// The number a row of digits, blank ones leading, shows.
fn number(glyphs: &[Glyph; 4], point: Option<usize>, negative: bool) -> Shown {
    // A leading 0 so a point before a blank still parses; blanks count 0.
    let mut s = String::with_capacity(7);
    if negative {
        s.push('-');
    }
    s.push('0');
    for (i, glyph) in glyphs.iter().enumerate() {
        if point == Some(i) {
            s.push('.');
        }
        s.push(match glyph {
            Glyph::Digit(d) => char::from(b'0' + d),
            _ => '0',
        });
    }
    // Digits, at most one point and a sign always parse.
    s.parse().map_or(Shown::Unrecognised, Shown::Number)
}

/// The function the annunciators show, with the code
/// [`Measurement::mode_raw`] carries for it.
///
/// `mode_raw` is this code, plus `0x10` for DC and `0x20` for AC on volts
/// and amps: an internal number, stable for bug reports, not a byte the
/// meter sends. The frame's unit bits span five nibbles (§4.2), more than
/// `mode_raw` holds, and share them with HOLD, REL and icons that must not
/// read as a change of mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Function {
    /// No function, or several, lit.
    None = 0x00,
    Volts = 0x01,
    Amps = 0x02,
    Ohms = 0x03,
    Capacitance = 0x04,
    Frequency = 0x05,
    Duty = 0x06,
    Celsius = 0x07,
    Fahrenheit = 0x08,
    Hfe = 0x09,
    Diode = 0x0A,
    Ncv = 0x0B,
    /// Ω with the continuity sign (icon 5) lit.
    Continuity = 0x0C,
}

impl Function {
    /// Whether AC/DC (B0) is part of the mode.
    fn coupled(self) -> bool {
        matches!(self, Function::Volts | Function::Amps)
    }
}

/// The base-unit annunciators, as (byte, bit, function) (§4.2, §4.4).
const BASE_UNITS: [(usize, u8, Function); 9] = [
    (10, 0x2, Function::Duty),
    (11, 0x1, Function::Capacitance),
    (11, 0x2, Function::Ohms),
    (12, 0x1, Function::Amps),
    (12, 0x2, Function::Volts),
    (12, 0x4, Function::Frequency),
    (13, 0x1, Function::Fahrenheit),
    (13, 0x2, Function::Celsius),
    (13, 0x4, Function::Hfe),
];

/// A metric prefix (§4.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Prefix {
    Nano,
    Micro,
    Milli,
    Kilo,
    Mega,
}

/// The prefix annunciators, as (byte, bit, prefix) (§4.2, §4.4).
const PREFIXES: [(usize, u8, Prefix); 5] = [
    (9, 0x1, Prefix::Micro),
    (9, 0x2, Prefix::Nano),
    (9, 0x4, Prefix::Kilo),
    (10, 0x1, Prefix::Milli),
    (10, 0x4, Prefix::Mega),
];

/// B0 (§4.2). Bit 3, which the app does not decode, is the Bluetooth sign
/// on our HP-7200-APP and HP-770HC-APP-C: nothing a reading shows, so it is
/// read as nothing.
const AC: u8 = 0x1;
const DC: u8 = 0x2;
const AUTO: u8 = 0x4;
/// B9 bit 3, icon 4: the diode sign (§4.2).
const DIODE: u8 = 0x8;
/// B10 bit 3, icon 5: the continuity sign (§4.2).
const CONTINUITY: u8 = 0x8;
/// B11 (§4.2).
const REL: u8 = 0x4;
const HOLD: u8 = 0x8;
/// B12 bit 3, icon 3: the battery sign (§4.2).
const LOW_BATTERY: u8 = 0x8;
/// B13 bit 3 (§4.2).
const NCV: u8 = 0x8;
/// B14 (§4.2). Icon 1 is the HP-7200-APP's high-voltage sign, and the
/// dash of MAX-MIN on our HP-770HC-APP-C, which has no high-voltage sign;
/// icon 2 is the auto power-off sign, which these models never light.
const ICON_2: u8 = 0x1;
const MIN: u8 = 0x2;
const HV: u8 = 0x4;
const MAX: u8 = 0x8;

/// The unit `function` reads in with `prefix`, or `None` for a pair
/// no model's ranges give (§6.1 HP-7200-APP, §6.2 HP-770HC-APP); µA and
/// mA are the HP-770HC-APP's, and mV its and the HP-7200-APP's 600 mV
/// range.
fn unit(function: Function, prefix: Option<Prefix>) -> Option<&'static str> {
    use Function as F;
    use Prefix as P;
    Some(match (function, prefix) {
        (F::Volts | F::Diode, None) => "V",
        (F::Volts | F::Diode, Some(P::Milli)) => "mV",
        (F::Amps, None) => "A",
        (F::Amps, Some(P::Milli)) => "mA",
        (F::Amps, Some(P::Micro)) => "µA",
        (F::Ohms, None) => "Ω",
        (F::Ohms, Some(P::Kilo)) => "kΩ",
        (F::Ohms, Some(P::Mega)) => "MΩ",
        (F::Continuity, None) => "Ω",
        (F::Capacitance, None) => "F",
        (F::Capacitance, Some(P::Nano)) => "nF",
        (F::Capacitance, Some(P::Micro)) => "µF",
        (F::Capacitance, Some(P::Milli)) => "mF",
        (F::Frequency, None) => "Hz",
        (F::Frequency, Some(P::Kilo)) => "kHz",
        (F::Frequency, Some(P::Mega)) => "MHz",
        (F::Duty, None) => "%",
        (F::Celsius, None) => "°C",
        (F::Fahrenheit, None) => "°F",
        (F::Hfe | F::Ncv | F::None, None) => "",
        _ => return None,
    })
}

/// The mode name, in the vocabulary the other families use; `None` for
/// volts or amps with neither or both of AC and DC lit.
fn mode(function: Function, ac: bool, dc: bool) -> Option<&'static str> {
    let coupled = |names: [&'static str; 2]| match (dc, ac) {
        (true, false) => Some(names[0]),
        (false, true) => Some(names[1]),
        _ => None,
    };
    match function {
        Function::Volts => coupled(["DC V", "AC V"]),
        Function::Amps => coupled(["DC A", "AC A"]),
        Function::Ohms => Some("Ω"),
        Function::Continuity => Some("Continuity"),
        Function::Capacitance => Some("Capacitance"),
        Function::Frequency => Some("Hz"),
        Function::Duty => Some("Duty %"),
        Function::Celsius => Some("°C"),
        Function::Fahrenheit => Some("°F"),
        Function::Hfe => Some("hFE"),
        Function::Diode => Some("Diode"),
        Function::Ncv => Some("NCV"),
        Function::None => None,
    }
}

/// Every function, for [`all_labels`] and [`all_units`].
#[cfg(any(test, feature = "test-support"))]
const FUNCTIONS: [Function; 13] = [
    Function::None,
    Function::Volts,
    Function::Amps,
    Function::Ohms,
    Function::Capacitance,
    Function::Frequency,
    Function::Duty,
    Function::Celsius,
    Function::Fahrenheit,
    Function::Hfe,
    Function::Diode,
    Function::Ncv,
    Function::Continuity,
];

/// Every label the decoder produces: each function's mode, AC and DC
/// alike. A reading names no range and carries no sub-value.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    for function in FUNCTIONS {
        for (ac, dc) in [(false, true), (true, false)] {
            if let Some(mode) = mode(function, ac, dc) {
                out.add(crate::text::TextKind::Mode, mode, ID);
            }
        }
    }
}

/// Every unit a reading can carry, for [`crate::protocol::all_units`].
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    let prefixes = [
        None,
        Some(Prefix::Nano),
        Some(Prefix::Micro),
        Some(Prefix::Milli),
        Some(Prefix::Kilo),
        Some(Prefix::Mega),
    ];
    for function in FUNCTIONS {
        for prefix in prefixes {
            if let Some(unit) = unit(function, prefix) {
                out.insert(unit);
            }
        }
    }
}

/// Decode one frame (§4).
pub(super) fn decode(frame: &[u8], unknown: UnknownDigits) -> Result<Measurement> {
    if !is_frame(frame) {
        return Err(Error::invalid_response(
            format!("{ID} payload is not a {FRAME_LEN}-byte frame with index nibbles 1-F"),
            frame,
        ));
    }
    let nibble = |i: usize| frame[i] & 0x0F;
    let on = |byte: usize, bit: u8| nibble(byte) & bit != 0;

    // Auto power-off (§4.2): no flag carries it, and the -APP models never
    // light it, so it is only logged.
    if on(14, ICON_2) {
        debug!("{ID}: the auto power-off sign is lit: {frame:02X?}");
    }

    let bases: Vec<Function> = BASE_UNITS
        .iter()
        .filter(|(byte, bit, _)| on(*byte, *bit))
        .map(|(_, _, f)| *f)
        .collect();
    let prefixes: Vec<Prefix> = PREFIXES
        .iter()
        .filter(|(byte, bit, _)| on(*byte, *bit))
        .map(|(_, _, p)| *p)
        .collect();
    let readout = read(frame, unknown);
    let diode = nibble(9) & DIODE != 0;
    let ncv = nibble(13) & NCV != 0;
    // Our HP-770HC-APP-C lights no NCV sign: in NCV its frames carry no
    // unit or prefix bit, only `EF` or dashes in the digits (§4.2).
    let unlit_ncv = bases.is_empty()
        && prefixes.is_empty()
        && matches!(readout.shown, Shown::Idle | Shown::Text);
    // The diode icon beside V or alone; NCV alone, or nothing lit over no
    // number; else one base unit.
    let continuity = on(10, CONTINUITY);
    let function = match (ncv, diode, bases.as_slice()) {
        (true, false, []) => Function::Ncv,
        (false, false, []) if unlit_ncv => Function::Ncv,
        (false, true, [] | [Function::Volts]) => Function::Diode,
        (false, false, [Function::Ohms]) if continuity => Function::Continuity,
        (false, false, [base]) => *base,
        _ => {
            report(frame, "unit annunciators");
            Function::None
        }
    };

    // The continuity sign was seen only with Ω (§4.2).
    if continuity && function != Function::Continuity {
        report(frame, "icon 5");
    }
    // Two prefixes, or one the function's ranges never give, leave the
    // scale unknown: no unit, as the base unit could be off by powers of a
    // thousand.
    let unit = match prefixes.as_slice() {
        [] => unit(function, None),
        [prefix] => unit(function, Some(*prefix)),
        _ => None,
    }
    .unwrap_or_else(|| {
        crate::protocol::unknown_scale(ID, "unit prefix", format_args!("frame {frame:02X?}"))
    });

    let (ac, dc) = (nibble(0) & AC != 0, nibble(0) & DC != 0);
    let coupling = if function.coupled() {
        (if dc { 0x10 } else { 0 }) | (if ac { 0x20 } else { 0 })
    } else {
        0
    };
    let mode_raw = function as u16 | coupling;
    let mode = match mode(function, ac, dc) {
        Some(mode) => Cow::Borrowed(mode),
        None => {
            if function != Function::None {
                report(frame, "ac/dc annunciators");
            }
            unknown_mode16(mode_raw)
        }
    };

    let value = match readout.shown {
        Shown::Number(v) => MeasuredValue::Normal(v),
        Shown::Overload => MeasuredValue::Overload,
        Shown::Unrecognised => MeasuredValue::NoReading("?"),
        // The spec gives no NCV display; whatever it shows that is not a
        // number is no reading, and `display_raw` keeps its text.
        Shown::Idle | Shown::Text if function == Function::Ncv => MeasuredValue::NoReading("NCV"),
        Shown::Idle => MeasuredValue::NoReading("----"),
        Shown::Text => {
            torn_or_report(frame, "display text", unknown);
            MeasuredValue::NoReading("?")
        }
    };

    let flags = StatusFlags {
        auto_range: nibble(0) & AUTO != 0,
        rel: nibble(11) & REL != 0,
        hold: nibble(11) & HOLD != 0,
        min: nibble(14) & MIN != 0,
        max: nibble(14) & MAX != 0,
        // MAX and MIN lit together are the HP-770HC-APP-C's MAX-MIN, whose
        // dash is icon 1; the HP-7200-APP has no MAX-MIN (§4.2).
        hv_warning: nibble(14) & HV != 0 && nibble(14) & (MAX | MIN) != MAX | MIN,
        low_battery: nibble(12) & LOW_BATTERY != 0,
        dc: function.coupled() && dc,
        ..StatusFlags::default()
    };

    // The frame has no range field (§4.4), so `range_raw` stays 0 and the
    // range label empty.
    Ok(Measurement {
        mode,
        mode_raw,
        unit: Cow::Borrowed(unit),
        display_raw: Some(readout.text),
        flags,
        ..Measurement::from_payload(frame, value)
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::protocol::ailink::tests::hex;
    use crate::protocol::capture_reports;
    use crate::protocol::test_support::snapshot;

    /// A frame from its 15 low nibbles.
    pub(crate) fn frame(nibbles: [u8; 15]) -> Vec<u8> {
        nibbles
            .iter()
            .zip(1u8..)
            .map(|(n, i)| (i << 4) | (n & 0x0F))
            .collect()
    }

    /// The pattern of a glyph character: `0`-`9`, `E`, `F`, `L`, `-`, or a
    /// space for a blank.
    fn pattern(c: char) -> u8 {
        match c {
            ' ' => 0x00,
            _ => GLYPHS
                .iter()
                .find(|(_, g)| g.char() == c)
                .map(|(code, _)| *code)
                .unwrap(),
        }
    }

    /// A frame with `b0`, the digits `digits` (four glyph characters), the
    /// point before digit `point` (1-3, 0-based), a minus if `negative`,
    /// and annunciator nibbles B9-B14.
    pub(crate) fn display(
        b0: u8,
        digits: &str,
        point: Option<usize>,
        negative: bool,
        units: [u8; 6],
    ) -> Vec<u8> {
        let mut nibbles = [0u8; 15];
        nibbles[0] = b0;
        for (n, c) in digits.chars().enumerate() {
            let mut p = pattern(c);
            if point == Some(n) || (n == 0 && negative) {
                p |= POINT;
            }
            nibbles[1 + 2 * n] = p >> 4;
            nibbles[2 + 2 * n] = p & 0x0F;
        }
        nibbles[9..].copy_from_slice(&units);
        frame(nibbles)
    }

    /// B9-B14 with V lit.
    const VOLTS: [u8; 6] = [0, 0, 0, 0x2, 0, 0];

    /// Decode `f`, and what it reported.
    fn decoded(f: &[u8]) -> (Measurement, Vec<String>) {
        let (m, reports) = capture_reports(|| decode(f, UnknownDigits::Report));
        (m.unwrap(), reports)
    }

    /// Decode `f`, which must report nothing.
    fn quiet(f: &[u8]) -> Measurement {
        let (m, reports) = decoded(f);
        assert!(reports.is_empty(), "{f:02X?}: {reports:?}");
        m
    }

    /// Spec §8.1: `1.234`, DC, AUTO, V.
    #[test]
    fn the_worked_example() {
        let f = hex("16 20 3A 4B 5D 68 7F 84 9E A0 B0 C0 D2 E0 F0");
        assert_eq!(f, display(0x6, "1234", Some(1), false, VOLTS));
        assert_eq!(
            snapshot(&quiet(&f)),
            "mode=DC V\nmode_raw=0x11\nrange_raw=0x00\nvalue=Normal(1.234)\nunit=V\n\
             range_label=\ndisplay_raw=Some(\"1.234\")\nflags=auto_range,dc\naux=0\n\
             raw_payload=15"
        );
    }

    /// Every pattern §4.3 lists reads as its glyph, with and without its
    /// point bit; blank and a point alone are blanks; anything else is
    /// unknown.
    #[test]
    fn every_glyph() {
        for (code, glyph) in GLYPHS {
            assert_eq!(Glyph::of(code), glyph, "{code:02X}");
            assert_eq!(Glyph::of(code | POINT), glyph, "{code:02X}");
        }
        assert_eq!(Glyph::of(0x00), Glyph::Blank);
        assert_eq!(Glyph::of(0x10), Glyph::Blank);
        for code in [0x01, 0x11, 0xEE, 0xF0, 0x27] {
            assert_eq!(Glyph::of(code), Glyph::Unknown, "{code:02X}");
        }
        for d in 0..=9u8 {
            let digits = format!("123{d}");
            let m = quiet(&display(0x2, &digits, None, false, VOLTS));
            assert_eq!(m.display_raw.as_deref(), Some(digits.as_str()));
            assert!(
                matches!(m.value, MeasuredValue::Normal(v) if v == f64::from(1230 + u16::from(d)))
            );
        }
    }

    /// The point on digit 1 is the minus; one before digit 2, 3 or 4 leaves
    /// 3, 2 or 1 decimals (§4.3).
    #[test]
    fn sign_and_decimals() {
        for (point, negative, text, value) in [
            (Some(1), false, "1.234", 1.234),
            (Some(2), false, "12.34", 12.34),
            (Some(3), false, "123.4", 123.4),
            (None, false, "1234", 1234.0),
            (Some(1), true, "-1.234", -1.234),
            (None, true, "-1234", -1234.0),
        ] {
            let m = quiet(&display(0x2, "1234", point, negative, VOLTS));
            assert_eq!(m.display_raw.as_deref(), Some(text));
            assert!(
                matches!(m.value, MeasuredValue::Normal(v) if v == value),
                "{text}: {:?}",
                m.value
            );
        }
    }

    /// Blank leading digits are padding; a minus can sit on a blank.
    #[test]
    fn blank_leading_digits() {
        let m = quiet(&display(0x2, "  12", Some(3), true, VOLTS));
        assert_eq!(m.display_raw.as_deref(), Some("-  1.2"));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if v == -1.2));
        // A blank after a lit digit is a gap, no number.
        let (m, reports) = decoded(&display(0x2, " 0  ", None, false, VOLTS));
        assert!(matches!(m.value, MeasuredValue::NoReading("?")));
        assert_eq!(reports.len(), 1, "{reports:?}");
    }

    /// `0L` is overload wherever it sits and wherever the point is
    /// [INFERRED].
    #[test]
    fn zero_l_is_overload() {
        for (digits, point) in [(" 0L ", Some(2)), ("0L  ", None), ("  0L", Some(3))] {
            let m = quiet(&display(0, digits, point, false, [0, 0, 0x2, 0, 0, 0]));
            assert!(matches!(m.value, MeasuredValue::Overload), "{digits:?}");
            assert_eq!(m.mode, "Ω");
        }
    }

    /// Words, dashes beside other glyphs or blanks, and a gap between
    /// digits are no number: reported outside NCV.
    #[test]
    fn text_outside_ncv_is_reported() {
        for digits in ["  E ", "1 23", "L0  ", "--  ", "-1--"] {
            let (m, reports) = decoded(&display(0x2, digits, None, false, VOLTS));
            assert!(
                matches!(m.value, MeasuredValue::NoReading("?")),
                "{digits:?}"
            );
            assert_eq!(reports.len(), 1, "{digits:?}: {reports:?}");
            assert!(reports[0].contains("display text"), "{reports:?}");
        }
    }

    /// Four dashes or four blanks, glyphs §4.3 lists, are no reading and
    /// nothing to report.
    #[test]
    fn dashes_or_blanks_are_no_reading_unreported() {
        for digits in ["----", "    "] {
            let (m, reports) = decoded(&display(0x2, digits, None, false, VOLTS));
            assert!(
                matches!(m.value, MeasuredValue::NoReading("----")),
                "{digits:?}"
            );
            assert!(reports.is_empty(), "{digits:?}: {reports:?}");
        }
    }

    /// An unlisted pattern is no reading, reported as a glyph.
    #[test]
    fn an_unknown_glyph_is_reported() {
        let mut f = display(0x2, "1234", None, false, VOLTS);
        // Digit 3 = 0x01: segment d alone.
        f[5] = 0x60;
        f[6] = 0x71;
        let (m, reports) = decoded(&f);
        assert!(matches!(m.value, MeasuredValue::NoReading("?")));
        assert_eq!(m.display_raw.as_deref(), Some("12?4"));
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("digit glyph"), "{reports:?}");
    }

    /// Two decimal points: reported, the leftmost kept.
    #[test]
    fn two_points_report_and_keep_the_leftmost() {
        let mut f = display(0x2, "1234", Some(1), false, VOLTS);
        f[7] |= 0x01; // digit 4's point
        let (m, reports) = decoded(&f);
        assert!(matches!(m.value, MeasuredValue::Normal(v) if v == 1.234));
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("decimal points"), "{reports:?}");
    }

    /// Each unit and prefix bit, alone or with the other bits in its nibble
    /// that are not units: HOLD and REL share B11 with F and Ω, MIN and MAX
    /// sit in B14 (§4.2, §4.4).
    #[test]
    fn unit_bits() {
        // (B0, B9-B14, mode, unit, flags set).
        type Case = (
            u8,
            [u8; 6],
            &'static str,
            &'static str,
            &'static [&'static str],
        );
        let cases: [Case; 25] = [
            (0x2, [0, 0x1, 0, 0x2, 0, 0], "DC V", "mV", &["dc"]),
            // B0 bit 3, the Bluetooth sign, reads as nothing.
            (
                0xE,
                [0, 0x1, 0, 0x2, 0, 0],
                "DC V",
                "mV",
                &["auto_range", "dc"],
            ),
            (0, [0, 0x8, 0x2, 0, 0, 0], "Continuity", "Ω", &[]),
            (
                0xA,
                [0, 0, 0, 0xA, 0, 0],
                "DC V",
                "V",
                &["low_battery", "dc"],
            ),
            (0x1, [0, 0, 0, 0x2, 0, 0], "AC V", "V", &[]),
            (0x2, [0, 0, 0, 0x1, 0, 0], "DC A", "A", &["dc"]),
            (0x1, [0, 0, 0, 0x1, 0, 0], "AC A", "A", &[]),
            (0x2, [0x1, 0, 0, 0x1, 0, 0], "DC A", "µA", &["dc"]),
            (0x2, [0, 0x1, 0, 0x1, 0, 0], "DC A", "mA", &["dc"]),
            (0, [0, 0, 0x2, 0, 0, 0], "Ω", "Ω", &[]),
            (0, [0x4, 0, 0x2, 0, 0, 0], "Ω", "kΩ", &[]),
            (0, [0, 0x4, 0x2, 0, 0, 0], "Ω", "MΩ", &[]),
            (0, [0, 0, 0xE, 0, 0, 0], "Ω", "Ω", &["hold", "rel"]),
            (0, [0x2, 0, 0x1, 0, 0, 0], "Capacitance", "nF", &[]),
            (0, [0x1, 0, 0x9, 0, 0, 0], "Capacitance", "µF", &["hold"]),
            (0, [0, 0x1, 0x5, 0, 0, 0], "Capacitance", "mF", &["rel"]),
            (0x1, [0, 0, 0, 0x4, 0, 0], "Hz", "Hz", &[]),
            (0, [0x4, 0, 0, 0x4, 0, 0], "Hz", "kHz", &[]),
            (0, [0, 0x4, 0, 0x4, 0, 0], "Hz", "MHz", &[]),
            (0x1, [0, 0x2, 0, 0, 0, 0], "Duty %", "%", &[]),
            (0, [0, 0, 0, 0, 0x2, 0], "°C", "°C", &[]),
            (0, [0, 0, 0, 0, 0x1, 0], "°F", "°F", &[]),
            (0, [0x8, 0, 0, 0x2, 0, 0], "Diode", "V", &[]),
            (
                0x6,
                [0, 0, 0, 0x2, 0, 0xA],
                "DC V",
                "V",
                &["auto_range", "min", "max", "dc"],
            ),
            (
                0x2,
                [0, 0, 0, 0x2, 0, 0x4],
                "DC V",
                "V",
                &["hv_warning", "dc"],
            ),
        ];
        for (b0, units, mode, unit, flags) in cases {
            let m = quiet(&display(b0, "1234", None, false, units));
            assert_eq!(
                (m.mode.as_ref(), m.unit.as_ref()),
                (mode, unit),
                "{units:X?}"
            );
            let set: Vec<&str> = m
                .flags
                .as_pairs()
                .iter()
                .filter(|(_, on)| *on)
                .map(|(name, _)| *name)
                .collect();
            assert_eq!(set, flags, "{units:X?}");
        }
    }

    /// DC and AC volts, and the same function with HOLD on, share a mode
    /// code only as far as they should.
    #[test]
    fn mode_raw_follows_function_and_coupling() {
        let dc = quiet(&display(0x2, "1234", None, false, VOLTS));
        let ac = quiet(&display(0x1, "1234", None, false, VOLTS));
        let held = quiet(&display(0x2, "1234", None, false, [0, 0, 0x8, 0x2, 0, 0]));
        let milli = quiet(&display(0x2, "1234", None, false, [0, 0x1, 0, 0x2, 0, 0]));
        assert_ne!(dc.mode_raw, ac.mode_raw);
        assert_eq!(dc.mode_raw, held.mode_raw);
        assert_eq!(dc.mode_raw, milli.mode_raw);
        assert_eq!(dc.range_raw, 0);
    }

    /// NCV shows no reading unless digits show (§4.2).
    #[test]
    fn ncv() {
        let ncv = [0, 0, 0, 0, 0x8, 0];
        for digits in ["    ", "----", " EF "] {
            let m = quiet(&display(0, digits, None, false, ncv));
            assert_eq!(m.mode, "NCV");
            assert_eq!(m.unit, "");
            assert!(
                matches!(m.value, MeasuredValue::NoReading("NCV")),
                "{digits:?}"
            );
        }
        let m = quiet(&display(0, "   3", None, false, ncv));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if v == 3.0));
    }

    /// Our HP-770HC-APP-C's NCV frames, which light no NCV sign: away from
    /// wiring (`EF`), then one and two dashes near a live wire.
    #[test]
    fn ncv_without_its_sign() {
        for frame in [
            [
                0x18, 0x20, 0x30, 0x4E, 0x55, 0x6E, 0x74, 0x80, 0x90, 0xA0, 0xB0, 0xC0, 0xD0, 0xE0,
                0xF0,
            ],
            [
                0x18, 0x20, 0x34, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90, 0xA0, 0xB0, 0xC0, 0xD0, 0xE0,
                0xF0,
            ],
            [
                0x18, 0x20, 0x34, 0x40, 0x54, 0x60, 0x70, 0x80, 0x90, 0xA0, 0xB0, 0xC0, 0xD0, 0xE0,
                0xF0,
            ],
        ] {
            let m = quiet(&frame);
            assert_eq!(m.mode, "NCV", "{frame:02X?}");
            assert!(matches!(m.value, MeasuredValue::NoReading("NCV")));
        }
        // A number with nothing lit is still reported.
        let (_, reports) = decoded(&display(0x2, "1234", None, false, [0; 6]));
        assert_eq!(reports.len(), 1, "{reports:?}");
    }

    /// The continuity sign was seen only with Ω, so it is reported beside
    /// V; icon 2, auto power-off, and icon 1, the high-voltage warning,
    /// are silent.
    #[test]
    fn continuity_beside_another_unit_is_reported() {
        let (m, reports) = decoded(&display(0x2, "1234", None, false, [0, 0x8, 0, 0x2, 0, 0]));
        assert_eq!(m.mode, "DC V");
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("unrecognised icon 5"), "{reports:?}");
        let m = quiet(&display(0x2, "1234", None, false, [0, 0, 0, 0x2, 0, 0x1]));
        assert_eq!(m.mode, "DC V");
        let m = quiet(&display(0x2, "1234", None, false, [0, 0, 0, 0x2, 0, 0x4]));
        assert!(m.flags.hv_warning);
    }

    /// The HP-770HC-APP-C's MAX-MIN lights MAX, MIN and icon 1, its dash:
    /// no high-voltage warning.
    #[test]
    fn max_min_dash_is_no_warning() {
        let frame = [
            0x1A, 0x2E, 0x3B, 0x4F, 0x5B, 0x6A, 0x7D, 0x88, 0x9A, 0xA0, 0xB0, 0xC0, 0xD2, 0xE0,
            0xFE,
        ];
        let m = quiet(&frame);
        assert_eq!(m.mode, "DC V");
        assert!(m.flags.max && m.flags.min);
        assert!(!m.flags.hv_warning);
    }

    /// No unit, two units, NCV beside a unit, two prefixes, a prefix the
    /// unit does not take, and volts with neither or both of AC and DC are
    /// reported.
    #[test]
    fn contradictory_annunciators_are_reported() {
        for (b0, units, what) in [
            (0x2, [0, 0, 0, 0, 0, 0], "unit annunciators"),
            (0x2, [0, 0, 0, 0x3, 0, 0], "unit annunciators"),
            (0x2, [0, 0, 0, 0x2, 0x8, 0], "unit annunciators"),
            (0x2, [0x8, 0, 0x2, 0, 0, 0], "unit annunciators"),
            (0x2, [0x4, 0x1, 0, 0x2, 0, 0], "unit prefix"),
            (0x2, [0x2, 0, 0, 0x2, 0, 0], "unit prefix"),
            (0x0, VOLTS, "ac/dc annunciators"),
            (0x3, VOLTS, "ac/dc annunciators"),
        ] {
            let (m, reports) = decoded(&display(b0, "1234", None, false, units));
            assert_eq!(reports.len(), 1, "{units:X?}: {reports:?}");
            assert!(reports[0].contains(what), "{reports:?}");
            if what == "unit prefix" {
                assert_eq!(m.unit, "", "{units:X?}");
            } else {
                assert!(crate::protocol::is_unknown_mode(&m.mode), "{}", m.mode);
            }
        }
    }

    /// What is not a frame is refused, not decoded.
    #[test]
    fn a_payload_that_is_not_a_frame_is_refused() {
        let f = display(0x2, "1234", None, false, VOLTS);
        assert!(decode(&f[..14], UnknownDigits::Report).is_err());
        let mut swapped = f.clone();
        swapped.swap(3, 4);
        assert!(decode(&swapped, UnknownDigits::Report).is_err());
        assert!(decode(&[f.clone(), f].concat(), UnknownDigits::Report).is_err());
    }

    /// The extractor finds a frame after junk, after an A6 frame, and across
    /// reads; returns nothing for a frame cut short.
    #[test]
    fn extract_resyncs() {
        let f = hex("16 20 3A 4B 5D 68 7F 84 9E A0 B0 C0 D2 E0 F0");
        let reply = hex("A6 11 24 DF AC BB F0 E7 D1 B1 D8 E2 8A 6D 88 F9 42 5C 9F 43");
        let version = hex("A6 01 0E 0F 6A");
        // The index run starting one byte early, broken, then a real one.
        let mut junk = vec![0x00, 0x16, 0x16, 0x20, 0xFF];
        junk.extend(&f[..9]);
        for before in [vec![], junk, reply, version] {
            let buf = [before.as_slice(), &f].concat();
            assert_eq!(extract(&buf).unwrap(), Some((f.clone(), buf.len())));
            assert_eq!(extract(&buf[..buf.len() - 1]).unwrap(), None);
        }
        let two = [f.clone(), f.clone()].concat();
        assert_eq!(extract(&two).unwrap(), Some((f.clone(), FRAME_LEN)));
    }
}
