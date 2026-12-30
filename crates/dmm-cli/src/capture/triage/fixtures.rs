//! `--fixtures`: each distinct sample payload as a golden fixture, in the
//! shape `crates/dmm-lib/tests/golden/` holds, printed to
//! pick from. Nothing is written: a fixture needs comment lines saying what
//! its frame shows and the reporter's handle, which only someone who read
//! the step and the issue can write.

use super::Triage;
use crate::capture::report::SampleData;
use dmm_lib::flags::{Flag, StatusFlags};
use dmm_lib::protocol::registry;

pub(super) fn render(triage: &Triage) -> String {
    let mut out = String::from("\nFixtures\n");
    let Some(device) = triage.device else {
        out.push_str("  none: no device to parse with\n");
        return out;
    };
    let report = triage.report;
    let date = report.date.get(..10).unwrap_or(&report.date);
    let link = report.transport_name.as_deref().unwrap_or("its cable");
    // "0.8.0-dev (eea85ba)" as the fixtures cite it: "0.8.0-dev eea85ba".
    let version = report.tool_version.replace(['(', ')'], "");
    // The meter as the run picked it, a rebrand under its own name; the
    // reporter's handle is the one field the report cannot fill.
    let meter = report
        .picked_as
        .as_deref()
        .and_then(registry::find_listing)
        .filter(|l| l.device.id == device.id)
        .map_or_else(|| device.display_name(), |l| l.display_name());
    let protocol = (device.new_protocol)();
    let issue = protocol
        .profile()
        .verification_issue
        .map_or_else(|| "TODO".to_string(), |n| n.to_string());
    // Not from a take the operator retook: its setup was not the step's.
    let current = |s: &&super::StepView| !crate::capture::report::is_earlier_take(s.id());
    for step in triage.steps.iter().filter(current) {
        let mut seen: Vec<String> = Vec::new();
        for (sample, parsed) in step.result.samples.iter().zip(&step.parsed) {
            let stored = sample.stored().to_string();
            if parsed.is_err() || seen.contains(&stored) {
                continue;
            }
            seen.push(stored);
            let name = match seen.len() {
                1 => file_name(step.id()),
                n => format!("{}_{n}", file_name(step.id())),
            };
            let Ok(m) = parsed else { continue };
            let sample = SampleData::from_measurement(m)
                .under(sample.query.as_deref(), protocol.text_payloads());
            out.push_str(&format!("--- {}/{name}.yaml\n", device.id));
            out.push_str("# TODO: what this frame shows.\n");
            out.push_str(&format!(
                "# Captured {date} from {} {meter} over {link} (issue #{issue}, @TODO, {version} \
                 report, step {}).\n",
                article(meter),
                step.id()
            ));
            let resolution = protocol.spec_info(m).map(|s| s.resolution);
            out.push_str(&fixture(&sample, resolution));
        }
    }
    out
}

/// "an" before a name read with a vowel first ("an OWON CMS061"), "a"
/// otherwise; a leading U is read "you" ("a UNI-T UT61E+").
fn article(name: &str) -> &'static str {
    match name.chars().next() {
        Some('A' | 'E' | 'I' | 'O') => "an",
        _ => "a",
    }
}

/// A step id as a file name: `dcv/range:22V` is `dcv_range_22V`, and
/// `dcv/range~restore` is `dcv_range_restore`.
fn file_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '~' | ' ') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// The sample's fields, the flags that are set and the resolution of the
/// reading's spec row. Sub-values and the main label are left out when there
/// are none, as the report leaves them: the golden test reads a missing one
/// as none.
fn fixture(s: &SampleData, resolution: Option<&str>) -> String {
    let mut out = String::new();
    // The poll the sample answers, so the fixture outlives a change to it.
    if let Some(query) = &s.query {
        out.push_str(&format!("query: {}\n", quoted(query)));
    }
    // The payload as the family holds it: its text, or its hex bytes. The
    // text is a literal block, the reply's own line break ending it.
    match &s.raw_text {
        Some(text) => {
            out.push_str("raw_text: ");
            out.push_str(&dmm_lib::payload_text::yaml_block(text));
        }
        None => out.push_str(&format!("raw_hex: {}\n", quoted(&s.raw_hex))),
    }
    out.push_str(&format!(
        "mode_byte: {}\nmode: {}\ndisplay_raw: {}\nvalue: {}\nunit: {}\n\
         range_label: {}\nprogress: {}\n",
        quoted(&s.mode_byte),
        quoted(&s.mode),
        quoted(&s.display_raw),
        quoted(&s.value),
        quoted(&s.unit),
        quoted(&s.range_label),
        s.progress
    ));
    let flags = StatusFlags::from(&s.flags);
    let set: Vec<&str> = flags.active().map(Flag::name).collect();
    if set.is_empty() {
        out.push_str("flags: {}\n");
    } else {
        out.push_str("flags:\n");
        for name in set {
            out.push_str(&format!("  {name}: true\n"));
        }
    }
    if !s.aux.is_empty() {
        out.push_str("aux:\n");
        for a in &s.aux {
            out.push_str(&format!(
                "  - label: {}\n    value: {}\n    unit: {}\n",
                quoted(&a.label),
                quoted(&a.value),
                quoted(&a.unit)
            ));
            if let Some(secs) = a.elapsed_secs {
                out.push_str(&format!("    elapsed_secs: {secs}\n"));
            }
            if let Some(kind) = &a.elapsed_kind {
                out.push_str(&format!("    elapsed_kind: {}\n", quoted(kind)));
            }
        }
    }
    if let Some(label) = &s.main_label {
        out.push_str(&format!("main_label: {}\n", quoted(label)));
    }
    if let Some(resolution) = resolution {
        out.push_str(&format!("resolution: {}\n", quoted(resolution)));
    }
    out
}

/// `text` as a double-quoted YAML scalar. The meter's digits come straight
/// off the wire, and a control character in them is written as YAML's own
/// `\xNN`: Rust's `{:?}` would write `\u{0}`, which YAML does not read.
fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\x{:02X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::{dcv, step, ut61eplus_report};
    use super::*;
    use crate::capture::report::hex_bytes;
    use dmm_lib::protocol::registry::find_device;

    /// One fixture per distinct payload, numbered within the step.
    #[test]
    fn each_distinct_sample_is_a_fixture() {
        let mut report = ut61eplus_report(vec![step(
            "dcv/range:2.2V",
            vec![dcv(b" 0.0001"), dcv(b" 0.0001"), dcv(b" 0.0002")],
        )]);
        report.date = "2026-10-03T06:03:49+02:00".to_string();
        let triage = Triage::new(&report, find_device("ut61eplus"), None);
        let text = render(&triage);
        assert_eq!(text.matches("--- ").count(), 2, "{text}");
        assert!(
            text.contains(
                "--- ut61eplus/dcv_range_2.2V_2.yaml\n# TODO: what this frame shows.\n\
                 # Captured 2026-10-03 from a UNI-T UT61E+ over CP2110 (issue #TODO, @TODO, 0.8.0-dev test report, step dcv/range:2.2V).\n\
                 raw_hex: \"02 31 20 30 2E 30 30 30 32 00 00 30 30 30\"\n\
                 mode_byte: \"0x02\"\nmode: \"DC V\"\ndisplay_raw: \" 0.0002\"\n\
                 value: \"0.0002\"\nunit: \"V\"\nrange_label: \"22V\"\nprogress: 0\n\
                 flags:\n  auto_range: true\nresolution: \"1mV\"\n"
            ),
            "{text}"
        );
    }

    /// A labelled reading's fixture carries its label, which the golden
    /// test checks; an unlabelled one has no line.
    #[test]
    fn a_fixture_carries_the_main_label() {
        let ut61eplus = find_device("ut61eplus").unwrap();
        // AC+DC V, its DC part labelled beside the AC sub-value.
        let acdc = (ut61eplus.new_protocol)()
            .parse_payload(b"\x19\x30 0.0010\x00\x00001")
            .unwrap();
        let text = fixture(&SampleData::from_measurement(&acdc), None);
        assert!(text.ends_with("main_label: \"DC\"\n"), "{text}");
        let text = fixture(&dcv(b" 0.0001"), None);
        assert!(!text.contains("main_label"), "{text}");
    }

    /// A sub-value carries the meter's time where it has one, and a
    /// reading without sub-values lists none, as the report leaves them out.
    #[test]
    fn a_fixture_lists_sub_values_only_when_there_are_some() {
        let mut sample = dcv(b" 0.0001");
        assert!(!fixture(&sample, None).contains("aux"));
        sample.aux.push(crate::capture::report::AuxSample {
            label: "Max".to_string(),
            value: "0.0040".to_string(),
            unit: "V".to_string(),
            elapsed_secs: Some(3),
            elapsed_kind: None,
        });
        let text = fixture(&sample, None);
        assert!(
            text.contains(
                "aux:\n  - label: \"Max\"\n    value: \"0.0040\"\n    unit: \"V\"\n    \
                 elapsed_secs: 3\n"
            ),
            "{text}"
        );
        assert!(!text.contains("elapsed_kind"), "{text}");
        sample.aux[0].elapsed_kind = Some("over".to_string());
        let text = fixture(&sample, None);
        assert!(
            text.contains("    elapsed_secs: 3\n    elapsed_kind: \"over\"\n"),
            "{text}"
        );
    }

    /// The meter's digits come off the wire: a control character among them
    /// is written so that YAML reads it back as the same text.
    #[test]
    fn a_control_character_reads_back_from_the_fixture() {
        let mut sample = dcv(b" 0.0001");
        sample.display_raw = "1\u{0}\"\\".to_string();
        let text = fixture(&sample, None);
        let line = text
            .lines()
            .find(|l| l.starts_with("display_raw:"))
            .unwrap();
        assert_eq!(line, r#"display_raw: "1\x00\"\\""#);
        #[derive(serde::Deserialize)]
        struct Shown {
            display_raw: String,
        }
        let read: Shown = serde_saphyr::from_str(line).unwrap();
        assert_eq!(read.display_raw, sample.display_raw);
    }

    /// A take a retake dropped, and its sweep, are not what a fixture is
    /// made from: the meter was not set up as the step asked.
    #[test]
    fn an_earlier_take_gives_no_fixture() {
        let report = ut61eplus_report(vec![
            step("dcv~take1", vec![dcv(b" 0.0001")]),
            step("dcv~take1/range:2.2V", vec![dcv(b" 0.0002")]),
            step("dcv", vec![dcv(b" 0.0003")]),
        ]);
        let triage = Triage::new(&report, find_device("ut61eplus"), None);
        let text = render(&triage);
        assert_eq!(text.matches("--- ").count(), 1, "{text}");
        assert!(text.contains("--- ut61eplus/dcv.yaml"), "{text}");
    }

    /// What `--fixtures` prints is what the golden test reads: two checked-in
    /// fixtures, one with a sub-value and one with no flag set, come out of
    /// their own frames as the files hold them, comments aside. The golden
    /// test refuses a key it does not know, so a change to either side
    /// shows here.
    #[test]
    fn a_fixture_is_printed_as_the_golden_test_reads_it() {
        let golden =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../dmm-lib/tests/golden");
        // The DM40's carries the poll its reply answers.
        for (dir, name) in [
            ("bm52x", "hz_acv"),
            ("cm2100b", "diode"),
            ("opendm40", "dcv"),
            ("opendm40", "power"),
            ("opendm40", "power_ac"),
            ("opendm40", "power_acdc"),
            ("opendm40", "power_acdc_at_load"),
            ("opendm40", "power_acdc_dc_load"),
            ("opendm40", "power_dc_load"),
            ("opendm40", "power_values"),
        ] {
            let file = std::fs::read_to_string(golden.join(dir).join(format!("{name}.yaml")))
                .expect("a golden fixture");
            let body: String = file
                .lines()
                .filter(|l| !l.starts_with('#'))
                .map(|l| format!("{l}\n"))
                .collect();
            // The payload and its query from whichever form the fixture
            // holds: a literal block is the reply as the meter sent it, the
            // hex its bytes. Read as YAML, as `golden_readings` reads a
            // fixture: only the YAML reader knows which escapes are its own.
            #[derive(serde::Deserialize)]
            struct FixturePayload {
                #[serde(default)]
                raw_hex: Option<String>,
                #[serde(default)]
                raw_text: Option<String>,
                #[serde(default)]
                query: Option<String>,
            }
            let read: FixturePayload = serde_saphyr::from_str(&body).expect("a fixture as YAML");
            let payload = match (read.raw_hex, read.raw_text) {
                (Some(_), Some(_)) | (None, None) => {
                    panic!("a fixture holds one of raw_hex or raw_text")
                }
                (Some(hex), None) => hex_bytes(&hex).expect("a hex payload"),
                // The text is the reply itself, not a spelling of it.
                (None, Some(text)) => text.into_bytes(),
            };
            let protocol = (find_device(dir).unwrap().new_protocol)();
            // With the poll its reply answers: a fixture from before the
            // DM40's burden query keeps that earlier one.
            let query = read.query.as_deref();
            let m = protocol.parse_recorded(&payload, query).expect("parses");
            let resolution = protocol.spec_info(&m).map(|s| s.resolution);
            assert_eq!(
                fixture(
                    &SampleData::from_measurement(&m).under(query, protocol.text_payloads()),
                    resolution
                ),
                body,
                "{dir}/{name}"
            );
        }
    }

    /// With no meter to parse with, there is nothing to print but that.
    #[test]
    fn no_device_gives_no_fixtures() {
        let report = ut61eplus_report(vec![step("dcv", vec![dcv(b" 0.0001")])]);
        let text = render(&Triage::new(&report, None, None));
        assert_eq!(text, "\nFixtures\n  none: no device to parse with\n");
    }

    #[test]
    fn a_fixture_is_named_after_its_step() {
        assert_eq!(file_name("dcv/range:22V"), "dcv_range_22V");
        assert_eq!(file_name("dcv/range~restore"), "dcv_range_restore");
    }

    /// A run picked by another brand's name is captured from that meter,
    /// with the entry's verification issue and the article its name reads
    /// with.
    #[test]
    fn a_fixture_names_the_meter_as_picked_and_its_issue() {
        // A UT217A's Ω frame with the probe tips together (#45).
        let cms061 = find_device("cms061").unwrap();
        let ohms = (cms061.new_protocol)()
            .parse_payload(&[
                0x22, 0x01, 0xF0, 0x07, 0x00, 0x00, 0x20, 0x00, 0xF0, 0x00, 0x00, 0x00, 0x04, 0x00,
                0x00,
            ])
            .unwrap();
        let mut report = ut61eplus_report(vec![step(
            "ohm_short",
            vec![SampleData::from_measurement(&ohms)],
        )]);
        report.device_id = Some("cms061".to_string());
        report.transport_name = Some("Bluetooth".to_string());
        report.date = "2026-11-03T11:12:35+01:00".to_string();
        let header = |report: &crate::capture::report::CaptureReport| {
            let text = render(&Triage::new(report, Some(cms061), None));
            let line = text.lines().find(|l| l.starts_with("# Captured"));
            line.unwrap().to_string()
        };
        assert_eq!(
            header(&report),
            "# Captured 2026-11-03 from an OWON CMS061 over Bluetooth (issue #45, @TODO, \
             0.8.0-dev test report, step ohm_short)."
        );
        report.picked_as = Some("ut217a".to_string());
        assert!(
            header(&report).contains("from a UNI-T UT217A over Bluetooth (issue #45,"),
            "{}",
            header(&report)
        );
    }
}
