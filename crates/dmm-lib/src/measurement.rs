use crate::flags::StatusFlags;
use crate::specs::{ModeSpecInfo, SpecInfo};
use std::borrow::Cow;
use std::time::{Instant, SystemTime};

/// Represents a parsed measurement value.
///
/// [`Overload`](Self::Overload) is only for an explicit OL: the text on the
/// meter's display, or its family's OL bit. Dashes, a setup screen and text
/// nothing recognises are a [`NoReading`](Self::NoReading), and unrecognised
/// text is reported once.
#[derive(Debug, Clone)]
pub enum MeasuredValue {
    /// A normal numeric reading.
    Normal(f64),
    /// The meter is showing OL (overload).
    Overload,
    /// NCV (non-contact voltage) detection level (0-4 typically).
    NcvLevel(u8),
    /// The meter shows a word in place of a reading (e.g. "Auto" while idle
    /// in auto mode, "----" while a clamp waits for inrush), or `?`, our own
    /// mark for what it shows that nothing recognises, or for a value a scale
    /// took past what a number can hold.
    ///
    /// Neither an overload nor a gap in the stream: the meter is alive, with
    /// no number to give. Carries no number, so it starts no series, feeds no
    /// statistics and exports an empty value cell.
    NoReading(&'static str),
    /// Whether the reading passed the comparison the meter makes of it (the
    /// UT181A's COMP). Only a sub-value: it is no number, so nothing plots or
    /// counts it, but unlike a [`NoReading`](Self::NoReading) word it is an
    /// answer, exported as `PASS` or `FAIL`.
    Verdict { pass: bool },
    /// This frame carries no main reading, only sub-values: the meter sends
    /// the parts of one reading in frames of their own, and this is one of
    /// the others.
    ///
    /// Not a gap and not a break — the main reading simply has no new value
    /// in this frame. It feeds no statistics, exports an empty value cell and
    /// leaves the plotted trace untouched.
    Absent,
}

impl MeasuredValue {
    /// In place of a reading that nothing recognises, or that has no number
    /// left to show.
    pub(crate) const UNRECOGNISED: Self = Self::NoReading("?");

    /// Whether this is [`Self::UNRECOGNISED`]: no word the meter shows.
    pub(crate) fn is_unrecognised(&self) -> bool {
        matches!(self, Self::NoReading("?"))
    }

    /// `value` as a reading, `None` when it is not finite: NaN or an infinity
    /// is no number a meter measured.
    pub fn finite(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self::Normal(value))
    }
}

/// The parsed value's canonical string — the form the capture report and the
/// golden fixtures store, so a fixture reads back as what the parser produced
/// and nothing else.
///
/// Deliberately ignores the meter's own digits, which live on the
/// [`Measurement`], not here. [`Measurement::value_display_str`] and
/// [`Measurement::value_export_str`] prefer those digits for
/// [`MeasuredValue::Normal`] and fall back to this.
impl std::fmt::Display for MeasuredValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeasuredValue::Normal(v) => write!(f, "{v}"),
            MeasuredValue::Overload => write!(f, "OL"),
            MeasuredValue::NcvLevel(level) => write!(f, "NCV:{level}"),
            MeasuredValue::NoReading(word) => f.write_str(word),
            MeasuredValue::Verdict { pass } => f.write_str(verdict_str(*pass)),
            MeasuredValue::Absent => Ok(()),
        }
    }
}

/// A [`MeasuredValue::Verdict`]'s word, as the meter's manual writes it.
fn verdict_str(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

/// An overload's text, `-OL` when the meter's own digits carry a minus: an
/// input past the range's negative end.
pub fn overload_str(display_raw: Option<&str>) -> &'static str {
    match display_raw {
        Some(raw) if raw.trim_start().starts_with('-') => "-OL",
        _ => "OL",
    }
}

/// Format a measured value as a string that reads back as a number.
///
/// Shared by [`Measurement::value_export_str`] and [`AuxValue::value_str`] so
/// the main reading and its sub-values cannot drift apart: the parsed value
/// decides OL/NCV first, the meter's own digits are preferred over the
/// re-formatted float, and any space the meter puts between the sign and the
/// digits is removed. A [`MeasuredValue::NoReading`] exports empty: the word
/// is not a value. So does a [`MeasuredValue::Absent`], which has nothing to
/// export.
fn export_value_str<'a>(value: &'a MeasuredValue, display_raw: Option<&'a str>) -> Cow<'a, str> {
    match value {
        MeasuredValue::Normal(_) => match display_raw {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.contains(' ') {
                    Cow::Owned(trimmed.chars().filter(|c| *c != ' ').collect())
                } else {
                    Cow::Borrowed(trimmed)
                }
            }
            None => Cow::Owned(value.to_string()),
        },
        MeasuredValue::Overload => Cow::Borrowed(overload_str(display_raw)),
        MeasuredValue::NcvLevel(_) => Cow::Owned(value.to_string()),
        MeasuredValue::Verdict { pass } => Cow::Borrowed(verdict_str(*pass)),
        MeasuredValue::NoReading(_) | MeasuredValue::Absent => Cow::Borrowed(""),
    }
}

/// Digits after the decimal point in a meter's digit string.
///
/// Counts digits rather than characters, so the UT61E+'s sign-space form
/// ("- 55.79") and any padding are measured correctly. The one rule for
/// every count of shown decimals: [`Measurement::decimals`] and
/// [`AuxValue::decimals`] apply it to a reading's own digits.
pub(crate) fn decimals_in(display: &str) -> usize {
    match display.split_once('.') {
        Some((_, frac)) => frac.chars().filter(char::is_ascii_digit).count(),
        None => 0,
    }
}

/// The decimals `display_raw` shows, for a number: `None` for anything else,
/// or when the meter sent no digits.
fn shown_decimals(value: &MeasuredValue, display_raw: Option<&str>) -> Option<usize> {
    match value {
        MeasuredValue::Normal(_) => display_raw.map(decimals_in),
        _ => None,
    }
}

/// The time a meter sends with a sub-value, in whole seconds. Seconds alone
/// don't say which of the two it is, so the decoder does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Elapsed {
    /// When the value was caught, counted from the mode's start: a MIN/MAX
    /// extreme.
    At(u32),
    /// How long the value has been counted or averaged over: an energy, a
    /// running mean.
    Over(u32),
}

impl Elapsed {
    /// [`Elapsed::kind`] of [`Elapsed::Over`].
    const OVER: &'static str = "over";

    /// The seconds, whichever kind they are.
    pub fn secs(self) -> u32 {
        match self {
            Self::At(secs) | Self::Over(secs) => secs,
        }
    }

    /// What a file writes beside the seconds: nothing for [`Elapsed::At`],
    /// which is what seconds alone mean.
    pub fn kind(self) -> Option<&'static str> {
        match self {
            Self::At(_) => None,
            Self::Over(_) => Some(Self::OVER),
        }
    }

    /// The time a file holds, from its seconds and its [`Elapsed::kind`]. A
    /// kind this build doesn't know reads as [`Elapsed::At`], so the file
    /// still opens.
    pub fn from_file(secs: u32, kind: Option<&str>) -> Self {
        match kind {
            Some(Self::OVER) => Self::Over(secs),
            _ => Self::At(secs),
        }
    }
}

/// As it follows a value in a line of text: `@2m 5s` or `(48m 37s)`.
impl std::fmt::Display for Elapsed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let duration = duration_str(self.secs());
        match self {
            Self::At(_) => write!(f, "@{duration}"),
            Self::Over(_) => write!(f, "({duration})"),
        }
    }
}

/// A duration in its two largest units, zeros included so that it keeps its
/// shape as it counts: `12s`, `2m 0s`, `1h 03m`. From an hour up the seconds
/// are left out.
pub fn duration_str(secs: u32) -> String {
    let (hours, minutes) = (secs / 3600, secs / 60 % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m")
    } else if minutes > 0 {
        format!("{minutes}m {}s", secs % 60)
    } else {
        format!("{secs}s")
    }
}

/// Render sub-values as one `", "`-joined line, each entry reading
/// `"{label} {value}"` plus `" {unit}"` when the sub-value has a unit
/// (unitless modes like NCV would otherwise trail a space) and `" {time}"`
/// when it carries one, usually an [`Elapsed`].
///
/// Takes already-resolved strings rather than [`AuxValue`]s so the same line
/// can be built from a capture report loaded off disk, where the sub-values
/// are plain strings and the originating [`Measurement`] is long gone. See
/// [`Measurement::aux_summary`] for the common case.
pub fn aux_summary_line<'a, V: AsRef<str>, T: std::fmt::Display>(
    entries: impl IntoIterator<Item = (&'a str, V, &'a str, Option<T>)>,
) -> String {
    let mut out = String::new();
    for (label, value, unit, time) in entries {
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(label);
        out.push(' ');
        out.push_str(value.as_ref());
        if !unit.is_empty() {
            out.push(' ');
            out.push_str(unit);
        }
        if let Some(time) = time {
            out.push_str(&format!(" {time}"));
        }
    }
    out
}

/// [`AuxValue::unit`] of a value without a unit, such as a power factor
/// beside watts, or one whose unit code no table lists. Never shown:
/// [`AuxValue::unit_or`] reads it as empty.
pub const NO_UNIT: &str = "\0";

/// `unit` for an [`AuxValue`], where empty means there is none.
pub fn own_unit(unit: Cow<'static, str>) -> Cow<'static, str> {
    if unit.is_empty() {
        Cow::Borrowed(NO_UNIT)
    } else {
        unit
    }
}

/// An auxiliary value associated with a measurement.
///
/// Used by protocols that report multiple related values per reading:
/// UT181A secondary displays (a second thermocouple, a frequency and its
/// period), relative mode (delta/reference/absolute), min/max mode
/// (current/max/avg/min with times), peak mode (max/min).
#[derive(Debug, Clone)]
pub struct AuxValue {
    /// Human-readable label (e.g. "Reference", "Max", "Peak Min").
    pub label: Cow<'static, str>,
    /// The numeric value (or overload).
    pub value: MeasuredValue,
    /// Unit string. Empty if same as main measurement unit, [`NO_UNIT`] for
    /// a value that has none beside a main reading that has one.
    pub unit: Cow<'static, str>,
    /// Formatted display string (like `Measurement::display_raw`).
    pub display_raw: Option<String>,
    /// The time the meter sends with the value, if any.
    pub elapsed_secs: Option<Elapsed>,
}

impl AuxValue {
    /// Digits shown after the point, for a number with its digits:
    /// the meter's, or a transform's. `None` otherwise.
    pub(crate) fn decimals(&self) -> Option<usize> {
        shown_decimals(&self.value, self.display_raw.as_deref())
    }

    /// The sub-value formatted for display.
    ///
    /// The export form ([`AuxValue::value_export_str`]) except for a
    /// [`MeasuredValue::NoReading`], which shows its word where the export
    /// leaves the cell empty.
    pub fn value_str(&self) -> Cow<'_, str> {
        match self.value {
            MeasuredValue::NoReading(word) => Cow::Borrowed(word),
            _ => self.value_export_str(),
        }
    }

    /// The sub-value formatted for export.
    ///
    /// Applies the same rules as [`Measurement::value_export_str`], through
    /// the same helper: the parsed value decides first, so an overloaded
    /// sub-value reads "OL" rather than whatever digits happened to be in
    /// `display_raw`; the meter's own digits are preferred over the parsed
    /// float; and spaces are stripped — including one between the sign and
    /// the digits — so the string reads back as a number in the CSV column
    /// the sub-value is exported to.
    pub fn value_export_str(&self) -> Cow<'_, str> {
        export_value_str(&self.value, self.display_raw.as_deref())
    }

    /// The unit to show for this sub-value, given the main reading's unit.
    ///
    /// Protocols leave `unit` empty when the sub-value shares the main
    /// reading's unit — a relative-mode reference or a min/max sample always
    /// measures the same quantity as the value it tracks, so the wire never
    /// repeats the unit. Only genuinely different units (the UT181A's
    /// "Hz"/"ms" frequency pair, a second thermocouple) are spelled out.
    pub fn unit_or<'a>(&'a self, main_unit: &'a str) -> &'a str {
        if self.unit.is_empty() {
            main_unit
        } else if self.unit == NO_UNIT {
            ""
        } else {
            &self.unit
        }
    }
}

/// The name of a main reading that is one part of what the meter measures,
/// beside sub-values that are the others.
///
/// An enum rather than a string: it is carried on every reading, and one
/// byte fits in padding the struct already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MainLabel {
    /// The DC component, beside an "AC" one.
    Dc,
    /// The first thermocouple, beside a "T2" one.
    T1,
    /// The second thermocouple, beside a "T1" one.
    T2,
    /// The difference from a reference, beside "Reference" and "Absolute".
    Relative,
    /// The highest peak, beside a "Peak Min" one.
    PeakMax,
}

impl MainLabel {
    pub fn as_str(self) -> &'static str {
        match self {
            MainLabel::Dc => "DC",
            MainLabel::T1 => "T1",
            MainLabel::T2 => "T2",
            MainLabel::Relative => "Relative",
            MainLabel::PeakMax => "Peak Max",
        }
    }
}

/// A fully parsed measurement from the meter.
///
/// This is the unified measurement type used by all protocol implementations.
/// String-based mode/unit fields allow each protocol to produce human-readable
/// values without sharing a common mode enum.
///
/// The `mode`, `unit`, and `range_label` fields use `Cow<'static, str>` to
/// avoid per-measurement heap allocations. Most values come from static lookup
/// tables (`Cow::Borrowed`); only fallback paths like `format!("Unknown(0x{:02x})")`
/// produce owned strings (`Cow::Owned`), and so does a reading read back from
/// an export, whose text comes from the file.
#[derive(Debug, Clone)]
pub struct Measurement {
    /// Session time the reading was taken, stamped by [`crate::Dmm`].
    pub timestamp: Instant,
    /// The wall time it was taken, stamped with `timestamp`: what exports
    /// write. Read from the system clock per reading on the real clock (see
    /// [`crate::Clock::wall_time_for`]), so a computer that slept in between
    /// does not shift it.
    pub wall_time: SystemTime,
    /// Human-readable mode string (e.g. "DC V", "AC mV", "Unknown(0x05)").
    pub mode: Cow<'static, str>,
    /// Raw protocol-level mode value (for debugging and spec lookup).
    pub mode_raw: u16,
    /// Raw protocol-level range byte (for spec lookup).
    pub range_raw: u8,
    pub value: MeasuredValue,
    /// Unit string (e.g. "V", "mV", "kΩ", "nS").
    pub unit: Cow<'static, str>,
    /// Range label (e.g. "22V", "220mV", "" if not applicable).
    pub range_label: Cow<'static, str>,
    /// Bar graph progress value, None if the protocol doesn't provide it.
    pub progress: Option<u16>,
    /// The digits to show for this reading, in the meter's own precision.
    ///
    /// Character-display meters (UT61E+, UT8802, …) put the ASCII field
    /// straight from the wire here. Float-based meters (UT171, UT181A) format
    /// their f32 into it, because the widened f64 in `value` prints its
    /// binary-to-decimal artefact ("12.345000267028809") when formatted
    /// directly. `None` means no display string is available — formatters then
    /// fall back to `value`.
    ///
    /// Only meaningful for `MeasuredValue::Normal`, bar an overload's sign
    /// ([`overload_str`]): overload and NCV have no digits, and consumers must
    /// decide from `value`, not from this field.
    pub display_raw: Option<String>,
    pub flags: StatusFlags,
    /// Auxiliary values (e.g. relative reference/absolute, min/max/avg sub-values).
    /// Empty for normal single-value measurements.
    pub aux_values: Vec<AuxValue>,
    /// What the main reading is called beside sub-values of the same
    /// quantity, or `None` for the plain "main reading": the UT61E+'s AC+DC V
    /// reading is "DC" beside the "AC" sub-value — on the frames without a
    /// main reading too, so the name is known from the first frame — and the
    /// UT181A's is "T1", "Relative" or "Peak Max" in the modes that show one
    /// beside the others.
    pub main_label: Option<MainLabel>,
    /// The main reading is the difference of two others, such as T1 minus
    /// T2: a scale applies to it, an offset does not. REL has its own flag.
    pub difference: bool,
    /// Raw payload bytes as received (for protocol debugging).
    pub raw_payload: Vec<u8>,
    /// Per-range resolution/accuracy for this mode+range, if the protocol provides specs.
    /// Populated by `Dmm::request_measurement` — protocols that don't override
    /// `Protocol::spec_info` leave this as `None`.
    pub spec: Option<&'static SpecInfo>,
    /// Per-mode input impedance and notes, if the protocol provides specs.
    pub mode_spec: Option<&'static ModeSpecInfo>,
    /// The meter shows this mode's readings on its own screen only: the
    /// frames carry none, as in a CMS's oscilloscope. `value` says no reading.
    pub screen_only: bool,
}

impl Measurement {
    /// A reading of `value` with the wire bytes filled in, for parsers to
    /// complete with struct-update syntax:
    /// `Measurement { mode, mode_raw, .., ..Measurement::from_payload(payload, value) }`.
    ///
    /// Timestamp is now; mode/unit/range_label empty; mode_raw/range_raw 0;
    /// flags default; progress/display_raw/main_label/spec/mode_spec `None`;
    /// no sub-values. Every field a parser leaves out is one it would
    /// otherwise have spelled out identically, so the per-family literals
    /// only name what the wire decided. The value is an argument rather than
    /// a default, so no parser can forget it and report a plausible OL.
    pub(crate) fn from_payload(payload: &[u8], value: MeasuredValue) -> Self {
        Measurement {
            timestamp: Instant::now(),
            wall_time: SystemTime::now(),
            mode: Cow::Borrowed(""),
            mode_raw: 0,
            range_raw: 0,
            value,
            unit: Cow::Borrowed(""),
            range_label: Cow::Borrowed(""),
            progress: None,
            display_raw: None,
            flags: StatusFlags::default(),
            aux_values: vec![],
            main_label: None,
            difference: false,
            raw_payload: payload.to_vec(),
            spec: None,
            mode_spec: None,
            screen_only: false,
        }
    }

    /// Digits shown after the point, for a number with its digits:
    /// the meter's, or a transform's. `None` otherwise.
    pub(crate) fn decimals(&self) -> Option<usize> {
        shown_decimals(&self.value, self.display_raw.as_deref())
    }

    /// The measured value formatted for on-screen display.
    ///
    /// Prefers the meter's own display digits with the padding trimmed off,
    /// but keeps any space the meter puts between the sign and the digits —
    /// the UT61E+ sends `"- 55.79"` on some ranges, and that space is part of
    /// how the reading looks on the meter. Overload, NCV, and protocols that
    /// provide no digits fall back to the parsed value's canonical string.
    ///
    /// For exports use [`Measurement::value_export_str`], which applies the
    /// same rules but strips that inner space so the column stays numeric.
    pub fn value_display_str(&self) -> Cow<'_, str> {
        match (&self.value, self.display_raw.as_deref()) {
            (MeasuredValue::Normal(_), Some(raw)) => Cow::Borrowed(raw.trim()),
            (MeasuredValue::Overload, raw) => Cow::Borrowed(overload_str(raw)),
            _ => Cow::Owned(self.value.to_string()),
        }
    }

    /// The measured value formatted for machine-readable export: the CSV cell,
    /// and as a number the JSON value.
    ///
    /// Prefers the meter's own display digits so the exported precision
    /// matches what the meter showed ("5.0000", not "5"), but strips the
    /// spaces some protocols place between the sign and the digits — the
    /// UT61E+ sends `"- 55.79"` on some ranges, which would make the whole
    /// column parse as text. The digits spell the value to within half their
    /// last digit, which every parser sweep's check holds a family to.
    ///
    /// For display use [`Measurement::value_display_str`] instead, which
    /// keeps the space after the sign and trims the padding.
    pub fn value_export_str(&self) -> Cow<'_, str> {
        export_value_str(&self.value, self.display_raw.as_deref())
    }

    /// The sub-values as one line, for status bars and log messages.
    ///
    /// Each entry reads `"{label} {value} {unit}"`, with the main reading's
    /// unit substituted where the sub-value doesn't carry its own (see
    /// [`AuxValue::unit_or`]), and its [`Elapsed`] appended when it carries
    /// one. Entries are joined by `", "`:
    ///
    /// - `"Frequency 50.01 Hz, Period 20.00 ms"`
    /// - `"Max 5.0123 V @12s, Average 4.9902 V (2m 5s), Min 4.9654 V @3s"`
    ///
    /// Empty when the measurement has no sub-values, so callers can print it
    /// unconditionally and get nothing for single-display meters. A
    /// [`MeasuredValue::Absent`] sub-value is left out: it has nothing to say.
    pub fn aux_summary(&self) -> String {
        aux_summary_line(self.present_aux().map(|aux| {
            (
                aux.label.as_ref(),
                aux.value_str(),
                aux.unit_or(&self.unit),
                aux.elapsed_secs,
            )
        }))
    }

    /// Whether this frame carries the main reading — false for one that
    /// carries only sub-values ([`MeasuredValue::Absent`]).
    pub fn has_main_reading(&self) -> bool {
        !matches!(self.value, MeasuredValue::Absent)
    }

    /// The sub-values that carry something, [`MeasuredValue::Absent`] ones
    /// left out.
    pub fn present_aux(&self) -> impl Iterator<Item = &AuxValue> {
        self.aux_values
            .iter()
            .filter(|aux| !matches!(aux.value, MeasuredValue::Absent))
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Measurement {
    /// Create a `Measurement` with sensible defaults for testing.
    ///
    /// Only `value`, `unit`, and `flags` are caller-specified; all other fields
    /// get safe dummy values (mode="DC V", range_label="22V", etc.).
    pub fn test_fixture(
        value: MeasuredValue,
        unit: &'static str,
        flags: StatusFlags,
    ) -> Measurement {
        Measurement {
            timestamp: Instant::now(),
            wall_time: SystemTime::now(),
            mode: "DC V".into(),
            mode_raw: 0x02,
            range_raw: 1,
            value,
            unit: unit.into(),
            range_label: "22V".into(),
            progress: Some(0),
            display_raw: Some("  5.678".to_string()),
            flags,
            aux_values: vec![],
            main_label: None,
            difference: false,
            raw_payload: vec![],
            spec: None,
            mode_spec: None,
            screen_only: false,
        }
    }
}

/// `"{value} {unit} [{flags}]"`, led by the reading's name when it has one
/// (`"DC 1.6112 V [AUTO]"`), or for a frame without a main reading
/// ([`MeasuredValue::Absent`]) its sub-values in the value's place:
/// `"AC 0.0000 V [AUTO]"`.
impl std::fmt::Display for Measurement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.has_main_reading() {
            f.write_str(&self.aux_summary())?;
        } else {
            if let Some(label) = self.main_label {
                write!(f, "{} ", label.as_str())?;
            }
            write!(f, "{} {}", self.value_display_str(), self.unit)?;
        }
        let flags_str = self.flags.to_string();
        if !flags_str.is_empty() {
            write!(f, " [{flags_str}]")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_normal() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let s = m.to_string();
        assert!(s.contains("5.678"));
        assert!(s.contains("V"));
    }

    /// An AC+DC V frame carrying only the AC component, as the UT61E+ sends
    /// every other frame.
    fn ac_component_frame() -> Measurement {
        let mut m = Measurement::test_fixture(
            MeasuredValue::Absent,
            "V",
            StatusFlags {
                auto_range: true,
                ..Default::default()
            },
        );
        m.display_raw = None;
        m.aux_values = vec![AuxValue {
            label: "AC".into(),
            value: MeasuredValue::Normal(0.0),
            unit: "".into(),
            display_raw: Some(" 0.0000".to_string()),
            elapsed_secs: None,
        }];
        m
    }

    #[test]
    fn a_frame_without_a_main_reading_shows_its_sub_values_in_its_place() {
        let m = ac_component_frame();
        assert_eq!(m.to_string(), "AC 0.0000 V [AUTO]");
        assert_eq!(m.value_export_str(), "");
        assert_eq!(m.value.to_string(), "");
    }

    /// A transform's `Raw` beside such a frame has nothing to say either, so
    /// the summary leaves it out rather than printing a label and a blank.
    #[test]
    fn the_summary_leaves_out_a_sub_value_without_a_value() {
        let mut m = ac_component_frame();
        m.aux_values.push(AuxValue {
            label: "Raw".into(),
            value: MeasuredValue::Absent,
            unit: "V".into(),
            display_raw: None,
            elapsed_secs: None,
        });
        assert_eq!(m.aux_summary(), "AC 0.0000 V");
        assert_eq!(m.aux_values[1].value_export_str(), "");
    }

    #[test]
    fn display_overload() {
        let m = Measurement::test_fixture(MeasuredValue::Overload, "Ω", StatusFlags::default());
        assert!(m.to_string().contains("OL"));
    }

    #[test]
    fn measured_value_display_is_the_canonical_form() {
        assert_eq!(MeasuredValue::Normal(5.678).to_string(), "5.678");
        assert_eq!(MeasuredValue::Overload.to_string(), "OL");
        assert_eq!(MeasuredValue::NcvLevel(3).to_string(), "NCV:3");
        assert_eq!(MeasuredValue::NoReading("Auto").to_string(), "Auto");
    }

    /// The word shows wherever the reading is shown, and exports empty: it is
    /// not a value, and the mode column carries it already.
    #[test]
    fn a_no_reading_shows_its_word_and_exports_empty() {
        let mut m = Measurement::test_fixture(
            MeasuredValue::NoReading("----"),
            "A",
            StatusFlags::default(),
        );
        // Whatever the display field held, the parsed value decides.
        m.display_raw = Some("   ----".to_string());
        assert_eq!(m.value_display_str(), "----");
        assert_eq!(m.value_export_str(), "");
        assert_eq!(m.to_string(), "---- A");
    }

    #[test]
    fn an_aux_no_reading_shows_its_word_and_exports_empty() {
        let mut a = aux("Max", "9.999", "");
        a.value = MeasuredValue::NoReading("Auto");
        assert_eq!(a.value_str(), "Auto");
        assert_eq!(a.value_export_str(), "");
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
        m.aux_values = vec![a];
        assert_eq!(m.aux_summary(), "Max Auto V");
    }

    /// The display form keeps the UT61E+'s sign space, the export form drops
    /// it (see `export_str_strips_the_sign_space`) — the one difference
    /// between the two.
    #[test]
    fn value_display_str_keeps_the_sign_space() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(-55.79), "V", StatusFlags::default());
        m.display_raw = Some("- 55.79".to_string());
        assert_eq!(m.value_display_str(), "- 55.79");
        assert_eq!(m.value_export_str(), "-55.79");
    }

    #[test]
    fn export_str_keeps_the_meter_digits() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        // test_fixture's display_raw is "  5.678" — padding only.
        assert_eq!(m.value_export_str(), "5.678");
    }

    /// The UT61E+ sends the sign and digits separated by a space on some
    /// ranges; leaving it in makes the CSV `value` column non-numeric.
    #[test]
    fn export_str_strips_the_sign_space() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(-55.79), "V", StatusFlags::default());
        m.display_raw = Some("- 55.79".to_string());
        assert_eq!(m.value_export_str(), "-55.79");
        assert_eq!(m.value_export_str().parse::<f64>().unwrap(), -55.79);
    }

    #[test]
    fn export_str_falls_back_to_the_parsed_value() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.25), "V", StatusFlags::default());
        m.display_raw = None;
        assert_eq!(m.value_export_str(), "1.25");
    }

    /// Sub-values land in numeric CSV columns of their own, so `value_str`
    /// has to strip the sign space exactly like the main value does
    /// (see `export_str_strips_the_sign_space`).
    #[test]
    fn aux_value_str_strips_the_sign_space() {
        let mut a = aux("Reference", "- 5.000", "");
        // The helper's parse can't read the spaced form; the wire value is
        // parsed by the protocol, not from `display_raw`.
        a.value = MeasuredValue::Normal(-5.0);
        assert_eq!(a.value_str(), "-5.000");
        assert_eq!(a.value_str().parse::<f64>().unwrap(), -5.0);
    }

    #[test]
    fn export_str_labels_overload_and_ncv() {
        let mut m = Measurement::test_fixture(MeasuredValue::Overload, "Ω", StatusFlags::default());
        assert_eq!(m.value_export_str(), "OL");
        // The UT61+'s forms, and the UT804's.
        for (raw, shown) in [
            ("  -.OL ", "-OL"),
            ("- OL.  ", "-OL"),
            ("-0L", "-OL"),
            ("   .OL ", "OL"),
        ] {
            m.display_raw = Some(raw.to_string());
            assert_eq!(m.value_export_str(), shown, "{raw:?}");
            assert_eq!(m.value_display_str(), shown, "{raw:?}");
        }
        m.value = MeasuredValue::NcvLevel(3);
        assert_eq!(m.value_export_str(), "NCV:3");
    }

    #[test]
    fn display_ncv() {
        let m = Measurement::test_fixture(MeasuredValue::NcvLevel(3), "", StatusFlags::default());
        assert!(m.to_string().contains("NCV:3"));
    }

    fn aux(label: &'static str, display: &str, unit: &'static str) -> AuxValue {
        AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(display.trim().parse().unwrap_or(0.0)),
            unit: unit.into(),
            display_raw: Some(display.to_string()),
            elapsed_secs: None,
        }
    }

    #[test]
    fn aux_unit_falls_back_to_the_main_unit() {
        // Empty on the wire means "same unit as the main reading".
        assert_eq!(aux("Reference", "5.0000", "").unit_or("V"), "V");
    }

    #[test]
    fn aux_unit_keeps_its_own_when_set() {
        assert_eq!(aux("Period", "20.00", "ms").unit_or("V"), "ms");
    }

    #[test]
    fn aux_summary_is_empty_without_sub_values() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        assert_eq!(m.aux_summary(), "");
    }

    #[test]
    fn aux_summary_joins_labelled_sub_values() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(230.0), "V", StatusFlags::default());
        m.aux_values = vec![
            aux("Frequency", "50.01", "Hz"),
            aux("Period", "20.00", "ms"),
        ];
        assert_eq!(m.aux_summary(), "Frequency 50.01 Hz, Period 20.00 ms");
    }

    #[test]
    fn aux_summary_uses_the_main_unit_and_times() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(5.0), "V", StatusFlags::default());
        let mut max = aux("Max", "5.0123", "");
        max.elapsed_secs = Some(Elapsed::At(12));
        let mut avg = aux("Average", "4.9902", "");
        avg.elapsed_secs = Some(Elapsed::Over(125));
        let mut min = aux("Min", "4.9654", "");
        min.elapsed_secs = Some(Elapsed::At(3));
        m.aux_values = vec![max, avg, min];
        assert_eq!(
            m.aux_summary(),
            "Max 5.0123 V @12s, Average 4.9902 V (2m 5s), Min 4.9654 V @3s"
        );
    }

    #[test]
    fn a_duration_shows_its_two_largest_units() {
        for (secs, shown) in [
            (0, "0s"),
            (59, "59s"),
            (60, "1m 0s"),
            (125, "2m 5s"),
            (2917, "48m 37s"),
            (3599, "59m 59s"),
            (3600, "1h 00m"),
            (3839, "1h 03m"),
            (90_000, "25h 00m"),
            (u32::MAX, "1193046h 28m"),
        ] {
            assert_eq!(duration_str(secs), shown, "{secs}");
        }
        assert_eq!(Elapsed::At(125).to_string(), "@2m 5s");
        assert_eq!(Elapsed::Over(2917).to_string(), "(48m 37s)");
    }

    /// Seconds without a kind, or with one from a later version, are a
    /// moment, as in every file written before there was a kind.
    #[test]
    fn a_time_survives_a_file() {
        for time in [Elapsed::At(12), Elapsed::Over(12)] {
            assert_eq!(Elapsed::from_file(time.secs(), time.kind()), time);
        }
        assert_eq!(Elapsed::At(12).kind(), None);
        assert_eq!(Elapsed::from_file(12, Some("until")), Elapsed::At(12));
    }

    #[test]
    fn aux_summary_reads_overload_from_the_value() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
        let mut over = aux("Max", "9.9999", "");
        over.value = MeasuredValue::Overload;
        m.aux_values = vec![over];
        assert_eq!(m.aux_summary(), "Max OL V");
    }

    #[test]
    fn display_with_flags() {
        let flags = StatusFlags {
            hold: true,
            auto_range: true,
            ..Default::default()
        };
        let m = Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", flags);
        let s = m.to_string();
        assert!(s.contains("HOLD"));
        assert!(s.contains("AUTO"));
    }

    /// One rule for the decimals shown: digits after the point, so a sign
    /// space or padding doesn't count, and only for a number with digits.
    #[test]
    fn decimals_count_the_digits_a_number_shows() {
        let with = |value, display: Option<&str>| Measurement {
            display_raw: display.map(str::to_string),
            ..Measurement::test_fixture(value, "V", StatusFlags::default())
        };
        assert_eq!(
            with(MeasuredValue::Normal(5.678), Some("  5.678")).decimals(),
            Some(3)
        );
        assert_eq!(
            with(MeasuredValue::Normal(-55.79), Some("- 55.79")).decimals(),
            Some(2)
        );
        assert_eq!(
            with(MeasuredValue::Normal(12.0), Some("12")).decimals(),
            Some(0)
        );
        assert_eq!(
            with(MeasuredValue::Normal(1.5), Some("1.5 ")).decimals(),
            Some(1)
        );
        assert_eq!(with(MeasuredValue::Normal(1.5), None).decimals(), None);
        assert_eq!(with(MeasuredValue::Overload, Some(" 0.L")).decimals(), None);
        assert_eq!(
            with(MeasuredValue::NoReading("----"), Some("----")).decimals(),
            None
        );

        let aux = |value, display: &str| AuxValue {
            label: Cow::Borrowed("Max"),
            value,
            unit: Cow::Borrowed(""),
            display_raw: Some(display.to_string()),
            elapsed_secs: None,
        };
        assert_eq!(
            aux(MeasuredValue::Normal(0.12), "0.120").decimals(),
            Some(3)
        );
        assert_eq!(aux(MeasuredValue::Overload, "OL").decimals(), None);
    }
}
