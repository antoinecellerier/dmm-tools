//! What an export is called and what its CSV columns and JSON hold, wherever
//! it is written from.
//!
//! `dmm-gui`'s Export… and `dmm-cli read` write the same objects under the
//! same names because both come through here: a script reading one file works
//! on the other, and a field added to a reading reaches both binaries at once.

mod csv_layout;
mod read;
mod read_error;

pub use csv_layout::{CsvLayout, device_comment};
pub use read::{
    ExportKind, Imported, ImportedAux, ImportedMarker, ImportedReading, escape_controls, read_csv,
    read_csv_from, read_json, read_json_from, timestamp,
};
pub use read_error::{ReadError, ReadReason};

use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::{Elapsed, MeasuredValue, Measurement};
use serde::Serialize;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::time::SystemTime;

/// Longest note a marker takes, in characters. A note labels a moment; the
/// cap bounds what a stuck key or a paste can put in every export row.
pub const NOTE_MAX_CHARS: usize = 200;

/// Put `more` after a marker's `note`, `; ` between, within
/// [`NOTE_MAX_CHARS`]: an alarm's note on a reading that already carries a
/// marker, written the same by both binaries. The marker's own note is what
/// gets shortened, ending in `…`, so the alarm's always shows.
pub fn append_note(note: &mut String, more: &str) {
    if !note.is_empty() {
        let room = NOTE_MAX_CHARS.saturating_sub(more.chars().count() + "; ".len());
        if note.chars().count() > room {
            truncate_chars(note, room.saturating_sub(1));
            note.push('…');
        }
        note.push_str("; ");
    }
    note.push_str(more);
    truncate_chars(note, NOTE_MAX_CHARS);
}

fn truncate_chars(text: &mut String, max: usize) {
    if let Some((cut, _)) = text.char_indices().nth(max) {
        text.truncate(cut);
    }
}

/// The `_metadata` object a JSON export opens with, as its line — without the
/// newline that ends it.
///
/// `view` is the viewer's view of the readings, as JSON text the GUI writes
/// and reads back. It goes in as an object, written as it came — not re-keyed
/// by a JSON value, whose key order depends on how the binary was built — and
/// text that is not a one-line JSON object is left out rather than written as
/// a string nothing could read back.
pub fn metadata_line(device_model: &str, view: Option<&str>) -> String {
    let view = view.filter(|v| {
        let object = !v.contains(['\n', '\r'])
            && matches!(serde_json::from_str::<Value>(v), Ok(Value::Object(_)));
        if !object {
            log::warn!("export: the view is not a one-line JSON object and is left out");
        }
        object
    });
    match view {
        Some(view) => format!(
            "{{\"_metadata\":{{\"device\":{},\"view\":{view}}}}}",
            Value::from(device_model)
        ),
        None => json!({"_metadata": {"device": device_model}}).to_string(),
    }
}

/// Write one reading to `w` as a JSON export line, without the newline that
/// ends it.
///
/// `timestamp_rfc3339` is the wall time the reading was taken at, as
/// [`timestamp`] formats it, which only the caller can work out: the CLI derives it from the session's clock
/// origin, the GUI stamped it onto the sample as it arrived. `marker` is the
/// number and note of the marker the user placed on this reading, if any.
///
/// Serialized straight from borrowed fields: a `Value` tree per reading cost
/// dozens of allocations, and a long recording's export froze the GUI.
pub fn write_measurement_json<W: std::io::Write + ?Sized>(
    w: &mut W,
    m: &Measurement,
    timestamp_rfc3339: &str,
    experimental: bool,
    integral: Option<(f64, &str)>,
    marker: Option<(u32, &str)>,
) -> std::io::Result<()> {
    let value = match &m.value {
        // The digits the CSV cell and the sub-values here carry: a float-based
        // family's f64 is its f32 widened, which printed 12.345000267028809.
        // The reading in memory stays widened for the stats, and a `.replay`
        // keeps the float as sent, with any digits past the shown ones.
        MeasuredValue::Normal(v) => Value::from(m.value_export_str().parse().unwrap_or(*v)),
        MeasuredValue::Overload => json!(m.value_export_str()),
        MeasuredValue::NcvLevel(l) => json!({"ncv_level": l}),
        // Null rather than a missing key or the word: every line keeps its
        // "value" key, as `display_raw` and `progress` stay present as null
        // when absent, and the word is not a value. A frame without a main
        // reading has its sub-values in "aux".
        MeasuredValue::Verdict { .. } => json!(m.value_export_str()),
        MeasuredValue::NoReading(_) | MeasuredValue::Absent => Value::Null,
    };
    let reading = JsonReading {
        timestamp: timestamp_rfc3339,
        mode: &m.mode,
        value,
        unit: &m.unit,
        range: &m.range_label,
        display_raw: m.display_raw.as_deref(),
        progress: m.progress,
        experimental,
        flags: JsonFlags(&m.flags),
        aux: m
            .aux_values
            .iter()
            .map(|aux| JsonAuxValue {
                label: &aux.label,
                // Null for a no-reading word, as for the main value.
                value: match aux.value {
                    MeasuredValue::NoReading(_) | MeasuredValue::Absent => None,
                    _ => Some(aux.value_export_str()),
                },
                unit: aux.unit_or(&m.unit),
                elapsed_secs: aux.elapsed_secs.map(Elapsed::secs),
                elapsed_kind: aux.elapsed_secs.and_then(Elapsed::kind),
            })
            .collect(),
        integral: integral.map(|(v, _)| v),
        integral_unit: integral.map(|(_, u)| u),
        marker: marker.map(|(n, _)| n),
        note: marker.map(|(_, n)| n),
    };
    serde_json::to_writer(w, &reading).map_err(std::io::Error::from)
}

/// One JSON export line. The field order is the line's key order, which is
/// part of what both binaries write: a field added in the wrong place
/// reorders every export (the goldens in the tests catch it).
#[derive(Serialize)]
struct JsonReading<'a> {
    timestamp: &'a str,
    mode: &'a str,
    /// A number allocates nothing; "OL" and NCV are rare.
    value: Value,
    unit: &'a str,
    range: &'a str,
    display_raw: Option<&'a str>,
    progress: Option<u16>,
    experimental: bool,
    flags: JsonFlags<'a>,
    /// Omitted entirely when there are none, so output for the families
    /// that never produce sub-values has no "aux" key.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    aux: Vec<JsonAuxValue<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integral: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integral_unit: Option<&'a str>,
    /// Only on the marked readings, so an unmarked line is what it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    marker: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'a str>,
}

/// The flags object, from [`StatusFlags::as_pairs`] rather than a
/// hand-written list: the old list had drifted and was missing `loz` and
/// `void`, so a VC-890 reading the meter had marked invalid was
/// indistinguishable from a good one in JSON — while the text and CSV formats
/// reported it.
struct JsonFlags<'a>(&'a StatusFlags);

impl Serialize for JsonFlags<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.as_pairs())
    }
}

/// One sub-value in "aux". A missing value or elapsed time stays as null.
#[derive(Serialize)]
struct JsonAuxValue<'a> {
    label: &'a str,
    value: Option<Cow<'a, str>>,
    unit: &'a str,
    elapsed_secs: Option<u32>,
    /// Only on a time that isn't a moment, so every other line is what it
    /// was before there were two kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    elapsed_kind: Option<&'static str>,
}

/// Which readings an export writes: every one, or only those carrying a
/// marker (`dmm-cli read --marked-only`, and the GUI's "Marked readings"
/// entries) — one row per marker, the columns unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rows {
    #[default]
    All,
    Marked,
}

impl Rows {
    /// Whether a reading carrying `marker` (its number and note, if any) is
    /// written.
    pub fn keeps(self, marker: Option<(u32, &str)>) -> bool {
        match self {
            Self::All => true,
            Self::Marked => marker.is_some(),
        }
    }
}

/// The name an export opens with: the meter's model, the mode it stayed in
/// and the moment the recording started, as
/// `measurements-UT61E+-DC-V-2026-09-15_14-30-05.csv`, so a folder of exports
/// sorts by meter and by run. The brand is left out: the model alone tells a
/// user's meters apart, and the file's own `device` field names both. A
/// recording that crossed a function switch has no one mode and leaves that
/// segment out. A file of the marked readings only ends in `-marked`; like
/// any file, it takes its mode and time from the first reading it holds, here
/// the first marked one.
pub fn default_name(
    model: &str,
    mode: Option<&str>,
    start: SystemTime,
    extension: &str,
    rows: Rows,
) -> String {
    let mode = mode
        .map(|m| format!("{}-", file_safe(m)))
        .unwrap_or_default();
    let marked = match rows {
        Rows::All => "",
        Rows::Marked => "-marked",
    };
    format!(
        "measurements-{}-{mode}{}{marked}.{extension}",
        file_safe(dmm_lib::protocol::registry::without_brand(model)),
        crate::wall_time::local(start).strftime("%Y-%m-%d_%H-%M-%S"),
    )
}

/// A meter or mode name as one file-name word: runs of whitespace become a
/// single `-` and the separators a path could read drop out, so "Mock
/// UT61E+" exports as `Mock-UT61E+`.
///
/// A slash separates words rather than vanishing — deleting it ran the
/// registry's `UT171A/B/C` together as `UT171ABC`.
pub fn file_safe(name: &str) -> String {
    name.replace(':', "")
        .replace(['/', '\\'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dmm_lib::measurement::AuxValue;

    /// An alarm's note follows the marker's own, and the pair stays within
    /// the cap a typed note has: the marker's own note gives way.
    #[test]
    fn an_appended_note_keeps_to_the_cap() {
        let mut note = String::new();
        append_note(&mut note, "Above high limit 5 V");
        assert_eq!(note, "Above high limit 5 V");
        let mut note = "probe moved".to_string();
        append_note(&mut note, "Above high limit 5 V");
        assert_eq!(note, "probe moved; Above high limit 5 V");
        let mut note = "Ω".repeat(NOTE_MAX_CHARS);
        append_note(&mut note, "Above high limit 5 V");
        assert_eq!(note.chars().count(), NOTE_MAX_CHARS);
        assert!(note.ends_with("Ω…; Above high limit 5 V"), "{note}");
    }

    fn start() -> SystemTime {
        jiff::civil::date(2026, 9, 15)
            .at(14, 30, 5, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .and_then(SystemTime::try_from)
            .expect("a date in range")
    }

    #[test]
    fn a_name_carries_the_meter_the_mode_and_the_start() {
        assert_eq!(
            default_name("UT61E+", Some("DC V"), start(), "csv", Rows::All),
            "measurements-UT61E+-DC-V-2026-09-15_14-30-05.csv"
        );
        // The brand stays in the file; the name carries the model.
        assert_eq!(
            default_name("UNI-T UT61E+", Some("DC V"), start(), "csv", Rows::All),
            "measurements-UT61E+-DC-V-2026-09-15_14-30-05.csv"
        );
        // A recording with no one mode keeps meter and time, nothing between.
        assert_eq!(
            default_name("UT61E+", None, start(), "replay", Rows::All),
            "measurements-UT61E+-2026-09-15_14-30-05.replay"
        );
    }

    #[test]
    fn a_marked_only_name_ends_in_marked() {
        assert_eq!(
            default_name("UT161E", Some("AC mV"), start(), "csv", Rows::Marked),
            "measurements-UT161E-AC-mV-2026-09-15_14-30-05-marked.csv"
        );
        assert_eq!(
            default_name("UT161E", None, start(), "json", Rows::Marked),
            "measurements-UT161E-2026-09-15_14-30-05-marked.json"
        );
    }

    #[test]
    fn marked_rows_keep_only_readings_with_a_marker() {
        assert!(Rows::All.keeps(None));
        assert!(Rows::All.keeps(Some((1, ""))));
        assert!(!Rows::Marked.keeps(None));
        assert!(Rows::Marked.keeps(Some((3, "load on"))));
    }

    /// One reading's export line, as both binaries write it.
    fn line(
        m: &Measurement,
        ts: &str,
        experimental: bool,
        integral: Option<(f64, &str)>,
        marker: Option<(u32, &str)>,
    ) -> String {
        let mut out = Vec::new();
        write_measurement_json(&mut out, m, ts, experimental, integral, marker)
            .expect("a Vec takes every write");
        String::from_utf8(out).expect("JSON is UTF-8")
    }

    /// The line parsed back, for tests that look at one key.
    fn parsed(line: &str) -> Value {
        serde_json::from_str(line).expect("valid JSON")
    }

    /// A "Max" sub-value.
    fn aux(value: MeasuredValue, unit: &'static str, display_raw: Option<&str>) -> AuxValue {
        AuxValue {
            label: "Max".into(),
            value,
            unit: unit.into(),
            display_raw: display_raw.map(str::to_string),
            elapsed_secs: None,
        }
    }

    /// A DC V reading of `value`, flags clear.
    fn reading(value: MeasuredValue) -> Measurement {
        Measurement::test_fixture(value, "V", StatusFlags::default())
    }

    /// One row of [`every_reading_shape_exports_byte_for_byte`].
    struct Shape {
        label: &'static str,
        m: Measurement,
        experimental: bool,
        integral: Option<(f64, &'static str)>,
        marker: Option<(u32, &'static str)>,
        expected: &'static str,
    }

    impl Shape {
        fn new(label: &'static str, m: Measurement, expected: &'static str) -> Self {
            Shape {
                label,
                m,
                experimental: false,
                integral: None,
                marker: None,
                expected,
            }
        }
    }

    /// Every shape a reading's line takes, with the whole line it exports
    /// as: key order, nulls, number formatting and string escapes. The flags
    /// object is in `Flag::ALL` order, so reordering that changes the
    /// exported bytes. The expected lines were printed by the `Value`-tree
    /// writer, not written by hand.
    #[test]
    fn every_reading_shape_exports_byte_for_byte() {
        const TS: &str = "2026-09-15T14:30:05.123456789+02:00";
        let mut rows = vec![
            Shape::new(
                "overload",
                reading(MeasuredValue::Overload),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":\"OL\",\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
            Shape::new(
                "ncv",
                reading(MeasuredValue::NcvLevel(3)),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":{\"ncv_level\":3},\"unit\":\"V\",\
                \"range\":\"22V\",\"display_raw\":\"  5.678\",\"progress\":0,\
                \"experimental\":false,\"flags\":{\"hold\":false,\"rel\":false,\
                \"auto_range\":false,\"min\":false,\"max\":false,\"avg\":false,\
                \"low_battery\":false,\"hv_warning\":false,\"peak_max\":false,\
                \"peak_min\":false,\"lead_error\":false,\"comp\":false,\"record\":false,\
                \"loz\":false,\"at_load\":false,\"void\":false,\"dc\":false}}",
            ),
            Shape::new(
                "no reading",
                reading(MeasuredValue::NoReading("Auto")),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":null,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
            Shape::new(
                "absent",
                reading(MeasuredValue::Absent),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":null,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
        ];

        let mut m = reading(MeasuredValue::Normal(1.5));
        m.display_raw = None;
        m.progress = None;
        rows.push(Shape::new(
            "no display_raw, no progress",
            m,
            "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
            \"mode\":\"DC V\",\"value\":1.5,\"unit\":\"V\",\"range\":\"22V\",\
            \"display_raw\":null,\"progress\":null,\"experimental\":false,\
            \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
            \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
            \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
            \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
            \"void\":false,\"dc\":false}}",
        ));

        let every_flag = StatusFlags {
            hold: true,
            rel: true,
            min: true,
            max: true,
            avg: true,
            auto_range: true,
            low_battery: true,
            hv_warning: true,
            dc: true,
            peak_max: true,
            peak_min: true,
            lead_error: true,
            comp: true,
            record: true,
            loz: true,
            at_load: true,
            void: true,
        };
        rows.push(Shape::new(
            "every flag",
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", every_flag),
            "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
            \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
            \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
            \"flags\":{\"hold\":true,\"rel\":true,\"auto_range\":true,\"min\":true,\
            \"max\":true,\"avg\":true,\"low_battery\":true,\"hv_warning\":true,\
            \"peak_max\":true,\"peak_min\":true,\"lead_error\":true,\"comp\":true,\
            \"record\":true,\"loz\":true,\"at_load\":true,\"void\":true,\"dc\":true}}",
        ));

        rows.push(Shape {
            experimental: true,
            ..Shape::new(
                "experimental",
                reading(MeasuredValue::Normal(5.678)),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":true,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            )
        });

        // Unit falling back to the main one, elapsed seconds, OL, NCV, a
        // float without digits, digits with a space after the sign, none.
        let mut m = reading(MeasuredValue::Normal(5.678));
        m.aux_values = vec![
            aux(MeasuredValue::Normal(5.7), "", Some(" 5.700")),
            AuxValue {
                elapsed_secs: Some(Elapsed::At(12)),
                ..aux(MeasuredValue::Normal(0.25), "Hz", Some("0.250"))
            },
            aux(MeasuredValue::Overload, "", Some(" 9.999")),
            aux(MeasuredValue::NcvLevel(2), "", None),
            aux(MeasuredValue::Normal(0.1), "mV", None),
            aux(MeasuredValue::Normal(-1.2), "", Some("- 1.2")),
            aux(MeasuredValue::Absent, "", None),
            AuxValue {
                elapsed_secs: Some(Elapsed::Over(2917)),
                ..aux(MeasuredValue::Normal(23.6), "Wh", Some("23.6"))
            },
        ];
        rows.push(Shape::new(
            "sub-values",
            m,
            "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
            \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
            \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
            \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
            \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
            \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
            \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
            \"void\":false,\"dc\":false},\"aux\":[{\"label\":\"Max\",\
            \"value\":\"5.700\",\"unit\":\"V\",\
            \"elapsed_secs\":null},{\"label\":\"Max\",\"value\":\"0.250\",\
            \"unit\":\"Hz\",\"elapsed_secs\":12},{\"label\":\"Max\",\
            \"value\":\"OL\",\"unit\":\"V\",\
            \"elapsed_secs\":null},{\"label\":\"Max\",\"value\":\"NCV:2\",\
            \"unit\":\"V\",\"elapsed_secs\":null},{\"label\":\"Max\",\
            \"value\":\"0.1\",\"unit\":\"mV\",\
            \"elapsed_secs\":null},{\"label\":\"Max\",\"value\":\"-1.2\",\
            \"unit\":\"V\",\"elapsed_secs\":null},{\"label\":\"Max\",\"value\":null,\
            \"unit\":\"V\",\"elapsed_secs\":null},{\"label\":\"Max\",\
            \"value\":\"23.6\",\"unit\":\"Wh\",\"elapsed_secs\":2917,\
            \"elapsed_kind\":\"over\"}]}",
        ));

        rows.push(Shape {
            integral: Some((1.5e-7, "C")),
            ..Shape::new(
                "integral",
                reading(MeasuredValue::Normal(5.678)),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false},\"integral\":1.5e-7,\
                \"integral_unit\":\"C\"}",
            )
        });
        // The key stays, its value null.
        rows.push(Shape {
            integral: Some((f64::NAN, "V·s")),
            ..Shape::new(
                "NaN integral",
                reading(MeasuredValue::Normal(5.678)),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false},\"integral\":null,\
                \"integral_unit\":\"V·s\"}",
            )
        });
        rows.push(Shape {
            marker: Some((7, "say \"hi\" \\ then\nnext\u{1}\u{2028}Ω")),
            ..Shape::new(
                "escaped note",
                reading(MeasuredValue::Normal(5.678)),
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false},\"marker\":7,\
                \"note\":\"say \\\"hi\\\" \\\\ then\\nnext\\u0001\u{2028}Ω\"}",
            )
        });

        let mut m = reading(MeasuredValue::Normal(5.678));
        m.aux_values = vec![aux(MeasuredValue::Normal(5.7), "", Some(" 5.700"))];
        rows.push(Shape {
            integral: Some((2.5, "V·s")),
            marker: Some((1, "a")),
            ..Shape::new(
                "aux, integral and marker",
                m,
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":5.678,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":\"  5.678\",\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false},\"aux\":[{\"label\":\"Max\",\
                \"value\":\"5.700\",\"unit\":\"V\",\"elapsed_secs\":null}],\
                \"integral\":2.5,\"integral_unit\":\"V·s\",\"marker\":1,\"note\":\"a\"}",
            )
        });

        for (label, v, expected) in [
            (
                "-0.0",
                -0.0,
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":-0.0,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":null,\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
            (
                "0.1 + 0.2",
                0.1 + 0.2,
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":0.30000000000000004,\"unit\":\"V\",\
                \"range\":\"22V\",\"display_raw\":null,\"progress\":0,\
                \"experimental\":false,\"flags\":{\"hold\":false,\"rel\":false,\
                \"auto_range\":false,\"min\":false,\"max\":false,\"avg\":false,\
                \"low_battery\":false,\"hv_warning\":false,\"peak_max\":false,\
                \"peak_min\":false,\"lead_error\":false,\"comp\":false,\"record\":false,\
                \"loz\":false,\"at_load\":false,\"void\":false,\"dc\":false}}",
            ),
            (
                "1e21",
                1e21,
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":1e+21,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":null,\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
            (
                "5e-324",
                5e-324,
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":5e-324,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":null,\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
            (
                "infinity",
                f64::INFINITY,
                "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
                \"mode\":\"DC V\",\"value\":null,\"unit\":\"V\",\"range\":\"22V\",\
                \"display_raw\":null,\"progress\":0,\"experimental\":false,\
                \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
                \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
                \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
                \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
                \"void\":false,\"dc\":false}}",
            ),
        ] {
            let mut m = reading(MeasuredValue::Normal(v));
            m.display_raw = None;
            rows.push(Shape::new(label, m, expected));
        }

        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(21.5), "°C", StatusFlags::default());
        m.mode = "Temp °C".into();
        m.range_label = "".into();
        m.display_raw = Some("21.5".to_string());
        m.aux_values = vec![aux(MeasuredValue::Normal(3.3), "µA", Some("3.3"))];
        rows.push(Shape::new(
            "°C and µA",
            m,
            "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\
            \"mode\":\"Temp °C\",\"value\":21.5,\"unit\":\"°C\",\"range\":\"\",\
            \"display_raw\":\"21.5\",\"progress\":0,\"experimental\":false,\
            \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
            \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
            \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
            \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
            \"void\":false,\"dc\":false},\"aux\":[{\"label\":\"Max\",\
            \"value\":\"3.3\",\"unit\":\"µA\",\"elapsed_secs\":null}]}",
        ));
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.234), "kΩ", StatusFlags::default());
        m.mode = "Ω".into();
        m.range_label = "2.2kΩ".into();
        m.display_raw = Some("1.234".to_string());
        rows.push(Shape::new(
            "Ω",
            m,
            "{\"timestamp\":\"2026-09-15T14:30:05.123456789+02:00\",\"mode\":\"Ω\",\
            \"value\":1.234,\"unit\":\"kΩ\",\"range\":\"2.2kΩ\",\
            \"display_raw\":\"1.234\",\"progress\":0,\"experimental\":false,\
            \"flags\":{\"hold\":false,\"rel\":false,\"auto_range\":false,\
            \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\
            \"hv_warning\":false,\"peak_max\":false,\"peak_min\":false,\
            \"lead_error\":false,\"comp\":false,\"record\":false,\"loz\":false,\"at_load\":false,\
            \"void\":false,\"dc\":false}}",
        ));

        for row in &rows {
            let got = line(&row.m, TS, row.experimental, row.integral, row.marker);
            assert_eq!(got, row.expected, "{}", row.label);
        }

        let got = metadata_line("Say \"UT\" \\ 61", None);
        assert_eq!(
            got,
            "{\"_metadata\":{\"device\":\"Say \\\"UT\\\" \\\\ 61\"}}"
        );
    }

    /// The shape both binaries write, spelled out: the CLI's `read --format
    /// json` and the GUI's JSON export are this line, whichever wrote it.
    #[test]
    fn a_reading_exports_as_one_object_per_line() {
        let m = Measurement::test_fixture(
            MeasuredValue::Normal(5.678),
            "V",
            StatusFlags {
                hold: true,
                ..Default::default()
            },
        );
        let line = line(&m, "2026-09-15T14:30:05+02:00", false, None, None);
        assert_eq!(
            line,
            "{\"timestamp\":\"2026-09-15T14:30:05+02:00\",\"mode\":\"DC V\",\"value\":5.678,\
             \"unit\":\"V\",\"range\":\"22V\",\"display_raw\":\"  5.678\",\"progress\":0,\
             \"experimental\":false,\"flags\":{\"hold\":true,\"rel\":false,\"auto_range\":false,\
             \"min\":false,\"max\":false,\"avg\":false,\"low_battery\":false,\"hv_warning\":false,\
             \"peak_max\":false,\"peak_min\":false,\"lead_error\":false,\"comp\":false,\
             \"record\":false,\"loz\":false,\"at_load\":false,\"void\":false,\"dc\":false}}"
        );
        assert_eq!(
            metadata_line("UNI-T UT61E+", None),
            "{\"_metadata\":{\"device\":\"UNI-T UT61E+\"}}"
        );
    }

    /// The main value is the number the CSV cell has: not the widened f32 of a
    /// float-based family, and no more digits than the reading shows. Its
    /// trailing zeros stay in "display_raw".
    #[test]
    fn the_main_value_is_the_digits_the_csv_has() {
        for (value, digits, expected) in [
            (f64::from(12.345f32), "12.345", "12.345"),
            (f64::from(25.366f32), "25.4", "25.4"),
            (5.0, "5.0000", "5.0"),
            (-55.79, "- 55.79", "-55.79"),
            (-0.0002, "-0.000", "-0.0"),
        ] {
            let mut m = reading(MeasuredValue::Normal(value));
            m.display_raw = Some(digits.to_string());
            let line = line(&m, "ts", false, None, None);
            assert!(line.contains(&format!("\"value\":{expected},")), "{line}");
        }
    }

    /// With no digits, or text that is no number, the reading's own value is
    /// what there is to write.
    #[test]
    fn a_main_value_without_digits_is_the_readings_own() {
        for digits in [None, Some(".")] {
            let mut m = reading(MeasuredValue::Normal(1.5));
            m.display_raw = digits.map(str::to_string);
            assert_eq!(
                parsed(&line(&m, "ts", false, None, None))["value"],
                json!(1.5)
            );
        }
    }

    /// A value written as the digits reads back as them, the digits kept.
    #[test]
    fn a_main_value_reads_back_with_its_digits() {
        let mut m = reading(MeasuredValue::Normal(f64::from(12.345f32)));
        m.display_raw = Some("12.3450".to_string());
        let text = format!(
            "{}\n{}\n",
            metadata_line("UNI-T UT181A", None),
            line(&m, "2026-09-15T14:30:05+02:00", false, None, None)
        );
        let imported = read_json(&text).expect("a JSON export");
        let reading = &imported.readings[0];
        assert!(matches!(reading.value, MeasuredValue::Normal(v) if v == 12.345));
        assert_eq!(reading.display_raw.as_deref(), Some("12.3450"));
    }

    /// A word the meter shows instead of a reading exports a null value, the
    /// key kept, and the word in "mode"; a sub-value showing one likewise.
    #[test]
    fn a_no_reading_exports_a_null_value() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::NoReading("Auto"), "", StatusFlags::default());
        m.mode = "Auto".into();
        m.display_raw = None;
        m.aux_values = vec![dmm_lib::measurement::AuxValue {
            label: "Raw".into(),
            value: MeasuredValue::NoReading("Auto"),
            unit: "".into(),
            display_raw: None,
            elapsed_secs: None,
        }];
        let line = line(&m, "2026-09-15T14:30:05+02:00", false, None, None);
        assert!(
            line.starts_with(
                "{\"timestamp\":\"2026-09-15T14:30:05+02:00\",\"mode\":\"Auto\",\
                 \"value\":null,\"unit\":\"\","
            ),
            "got {line}"
        );
        let v = parsed(&line);
        assert_eq!(v["aux"][0]["value"], Value::Null);
        assert_eq!(v["aux"][0]["label"], json!("Raw"));
    }

    /// A frame carrying only the AC component of an AC+DC reading: a null
    /// main value, the component in "aux", and a transform's `Raw` beside it
    /// null too.
    #[test]
    fn a_frame_without_a_main_reading_exports_a_null_value() {
        let mut m = Measurement::test_fixture(MeasuredValue::Absent, "V", StatusFlags::default());
        m.mode = "AC+DC V".into();
        m.display_raw = None;
        m.aux_values = vec![
            dmm_lib::measurement::AuxValue {
                label: "AC".into(),
                value: MeasuredValue::Normal(0.0123),
                unit: "".into(),
                display_raw: Some(" 0.0123".to_string()),
                elapsed_secs: None,
            },
            dmm_lib::measurement::AuxValue {
                label: "Raw".into(),
                value: MeasuredValue::Absent,
                unit: "V".into(),
                display_raw: None,
                elapsed_secs: None,
            },
        ];
        let v = parsed(&line(&m, "2026-09-26T14:35:03+02:00", false, None, None));
        assert_eq!(v["value"], Value::Null);
        assert_eq!(v["aux"][0]["label"], json!("AC"));
        assert_eq!(v["aux"][0]["value"], json!("0.0123"));
        assert_eq!(v["aux"][0]["unit"], json!("V"));
        assert_eq!(v["aux"][1]["value"], Value::Null);
    }

    /// A marked reading ends with its marker's number and note; an unmarked
    /// one carries neither key.
    #[test]
    fn a_marked_reading_carries_its_marker_last() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let marked = line(&m, "ts", false, None, Some((3, "load on")));
        assert!(
            marked.ends_with(",\"marker\":3,\"note\":\"load on\"}"),
            "got {marked}"
        );
        let v = parsed(&line(&m, "ts", false, None, None));
        assert!(v.get("marker").is_none() && v.get("note").is_none(), "{v}");
    }

    /// A model or mode name goes into the file name as one word: the dialog
    /// opens on a name the user can save as typed, not one carrying a path
    /// separator.
    #[test]
    fn a_name_is_folded_into_one_file_name_word() {
        assert_eq!(file_safe("Mock UT61E+"), "Mock-UT61E+");
        assert_eq!(file_safe("UT61E+ / UT61B+"), "UT61E+-UT61B+");
        // A slash with no space around it is still a word boundary: the
        // registry's own `UT171A/B/C` used to come out as `UT171ABC`.
        assert_eq!(file_safe("UT171A/B/C"), "UT171A-B-C");
        assert_eq!(file_safe("DC:V\\A"), "DCV-A");
        assert_eq!(file_safe("DC V"), "DC-V");
        assert_eq!(file_safe("\u{3a9}"), "\u{3a9}");
    }
}
