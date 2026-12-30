//! Golden file tests for measurement parsing.
//!
//! Every subdirectory of `tests/golden/` is named after a registry device id
//! (`ut61eplus`, `ut804`, …) and its `.yaml` files are parsed by that device's
//! [`Protocol::parse_payload`]. A fixture is a capture report's sample, so a
//! sample can be copied out of a report unchanged, plus the `resolution` its
//! reading's spec row gives. Every key is compared:
//! - `raw_hex`: the payload the reading was parsed from, as hex bytes; or
//!   `raw_text`: the reply as the meter sent it, held as a YAML literal
//!   block, for a family whose payloads are text (the opendm40 DM40). One
//!   of the two, never both.
//! - `query`: the poll a polled family's reply answers, so a fixture outlives
//!   a change to that poll (the opendm40 DM40 has one)
//! - `mode_byte`, `mode`, `display_raw`, `value`, `unit`, `range_label`,
//!   `progress`, `flags`, `aux`, `main_label`: the parsed reading, in the
//!   form the report stores it (no meter digits is `""`, no bar graph is 0)
//!
//! A fixture must also parse without anything reported as unrecognised, and
//! may hold no key but these: a misspelt one fails rather than checking
//! nothing. Every failing fixture is listed, not only the first.
//!
//! The `value` field is a string matching capture output:
//! - Numeric: `"5.678"`, `"-12.345"`
//! - Overload: `"OL"`
//! - NCV: `"NCV:3"`
//! - No reading, as the parser words it: `"----"`
//! - No main reading in this frame, only sub-values: `""`
//!
//! `aux` lists the sub-values the reading carries, as the capture report
//! stores them: `label`, `value` (the display form), `unit` resolved against
//! the reading's, `elapsed_secs` where the meter sends a time with it, and
//! `elapsed_kind` where that time is one it counts over (`Elapsed::kind`). A
//! fixture that omits it expects none, as the report omits it.
//!
//! `main_label` is the reading's own name beside sub-values of the same
//! quantity ([`MainLabel::as_str`]: `DC`, `T1`, `Peak Max`, …); a fixture
//! that omits it expects none.
//!
//! `resolution` is the resolution of the manual row [`Protocol::spec_info`]
//! finds for the reading; a fixture that omits it expects no row. A report's
//! sample has no such key: where the reading has a row, the failure names
//! the line to add.
//!
//! `flags` is a map of snake_case flag name (the names [`Flag::name`] returns)
//! to the expected bool. A fixture may list only the flags it cares about:
//! every name it omits is expected to be false. An unknown name fails the
//! test rather than being ignored, so a typo can't silently check nothing.

use dmm_lib::flags::Flag;
use dmm_lib::measurement::{Elapsed, MainLabel, MeasuredValue, Measurement};
use dmm_lib::protocol::registry::find_device;
use dmm_lib::protocol::{Protocol, capture_reports};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

/// A golden test case in capture-compatible YAML format.
///
/// A key no field names fails the fixture, so a misspelt one can't look
/// checked while checking nothing.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenTestCase {
    /// The payload as hex bytes, or as the literal block the reply is held
    /// in: one of the two, never both.
    #[serde(default)]
    raw_hex: Option<String>,
    #[serde(default)]
    raw_text: Option<String>,
    /// The raw mode code, as `0x31`.
    mode_byte: String,
    mode: String,
    /// The meter's own digits; `""` when the reading has none.
    display_raw: String,
    /// Value as string: "5.678", "OL", "NCV:3"
    value: String,
    unit: String,
    range_label: String,
    /// The bar graph; 0 when the meter sends none.
    progress: u16,
    /// Expected flags by snake_case name; omitted names expect false.
    flags: BTreeMap<String, bool>,
    /// Resolution of the reading's spec row; omitted means no row.
    #[serde(default)]
    resolution: Option<String>,
    /// The reading's sub-values; omitted means none.
    #[serde(default)]
    aux: Vec<GoldenAux>,
    /// The reading's own label beside its sub-values; omitted means none.
    #[serde(default)]
    main_label: Option<String>,
    /// The poll query the reply answers, for a family that records it with
    /// its samples; omitted means the family's current poll.
    #[serde(default)]
    query: Option<String>,
}

/// One expected sub-value, in the capture report's shape.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct GoldenAux {
    label: String,
    value: String,
    unit: String,
    /// The time the meter sends with it, where it does.
    #[serde(default)]
    elapsed_secs: Option<u32>,
    #[serde(default)]
    elapsed_kind: Option<String>,
}

fn golden_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// A fixture's payload from whichever form it holds.
fn case_payload(case: &GoldenTestCase) -> Result<Vec<u8>, String> {
    match (&case.raw_hex, &case.raw_text) {
        (Some(_), Some(_)) => Err("a fixture with both `raw_hex` and `raw_text`".to_string()),
        (Some(hex), None) => decode_hex(hex),
        (None, Some(text)) => Ok(text.clone().into_bytes()),
        (None, None) => Err("a fixture with neither `raw_hex` nor `raw_text`".to_string()),
    }
}

/// Decode a hex string (with optional spaces) into bytes.
fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    // Before slicing: a non-ASCII character would split a char boundary,
    // and `from_str_radix` would take a `+` as a sign.
    if let Some(c) = clean.chars().find(|c| !c.is_ascii_hexdigit()) {
        return Err(format!("raw_hex: {c:?} is not a hex digit: {clean}"));
    }
    if !clean.len().is_multiple_of(2) {
        return Err(format!("raw_hex has an odd number of digits: {clean}"));
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&clean[i..i + 2], 16)
                .map_err(|e| format!("raw_hex: invalid hex at offset {i}: {e}: {clean}"))
        })
        .collect()
}

/// Record a mismatch of `field` unless `got` is what the fixture says.
fn expect<T: PartialEq + Debug>(
    errors: &mut Vec<String>,
    stem: &str,
    field: &str,
    got: T,
    want: T,
) {
    if got != want {
        errors.push(format!(
            "golden {stem}: {field}: parsed {got:?}, fixture says {want:?}"
        ));
    }
}

/// Fail every test that collected a mismatch, listing them all: one
/// regression then shows each fixture it breaks, not only the first.
fn assert_no_mismatches(errors: &[String]) {
    assert!(
        errors.is_empty(),
        "{} golden mismatch(es):\n{}",
        errors.len(),
        errors.join("\n")
    );
}

/// Record a fixture flag name no `Flag` answers to.
///
/// Omitted names expect false, so without this a misspelled key would just be
/// ignored — the fixture would look like it checked a flag it never did.
fn check_flag_names(errors: &mut Vec<String>, stem: &str, flags: &BTreeMap<String, bool>) {
    for key in flags.keys() {
        if !Flag::ALL.iter().any(|f| f.name() == key) {
            errors.push(format!("golden {stem}: unknown flag name {key:?}"));
        }
    }
}

/// The device id each golden subdirectory is named after, sorted.
fn golden_device_dirs() -> Vec<(String, PathBuf)> {
    let root = golden_root();
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("cannot read golden dir {}: {e}", root.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?.to_string();
            path.is_dir().then_some((name, path))
        })
        .collect();
    dirs.sort();
    dirs
}

/// Discover all `.yaml` golden files in the given directory.
fn discover_golden_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read golden dir {}: {e}", dir.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension().and_then(|s| s.to_str()) == Some("yaml")).then_some(path)
        })
        .collect();
    files.sort();
    files
}

/// The protocol of the device a golden directory is named after: its exact
/// registry id, as `protocol::golden_readings` looks it up, not an alias.
fn directory_protocol(id: &str) -> Box<dyn Protocol> {
    let device = find_device(id)
        .unwrap_or_else(|| panic!("golden directory {id:?} is not a device id in the registry"));
    (device.new_protocol)()
}

/// Read one fixture's text.
fn parse_case(yaml: &str) -> Result<GoldenTestCase, String> {
    serde_saphyr::from_str(yaml).map_err(|e| e.to_string())
}

/// Read one fixture file.
fn load_case(path: &Path) -> Result<GoldenTestCase, String> {
    let yaml = std::fs::read_to_string(path).map_err(|e| format!("cannot read: {e}"))?;
    parse_case(&yaml).map_err(|e| format!("cannot parse: {e}"))
}

/// Check one fixture against what its device's parser produces.
fn check_fixture(errors: &mut Vec<String>, protocol: &dyn Protocol, stem: &str, path: &Path) {
    match load_case(path) {
        Ok(case) => check_case(errors, protocol, stem, &case),
        Err(e) => errors.push(format!("golden {stem}: {e}")),
    }
}

/// Check a fixture's reading and its resolution.
fn check_case(
    errors: &mut Vec<String>,
    protocol: &dyn Protocol,
    stem: &str,
    case: &GoldenTestCase,
) {
    let Some(measurement) = check_reading(errors, protocol, stem, case) else {
        return;
    };
    let resolution = protocol.spec_info(&measurement).map(|s| s.resolution);
    match (resolution, case.resolution.as_deref()) {
        // A sample copied out of a report has no resolution to compare.
        (Some(got), None) => errors.push(format!(
            "golden {stem}: the reading has a spec row: add `resolution: \"{got}\"`"
        )),
        (got, want) => expect(errors, stem, "resolution", got, want),
    }
}

/// Check a fixture's reading, everything but the resolution, and return it.
fn check_reading(
    errors: &mut Vec<String>,
    protocol: &dyn Protocol,
    stem: &str,
    case: &GoldenTestCase,
) -> Option<Measurement> {
    let payload = match case_payload(case) {
        Ok(payload) => payload,
        Err(e) => {
            errors.push(format!("golden {stem}: {e}"));
            return None;
        }
    };
    let (parsed, reports) =
        capture_reports(|| protocol.parse_recorded(&payload, case.query.as_deref()));
    let measurement = match parsed {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("golden {stem}: parse failed: {e}"));
            return None;
        }
    };
    // A captured frame is known data by definition: a report here means a
    // parser check is wrong, and would warn every user who sends this frame.
    if !reports.is_empty() {
        errors.push(format!(
            "golden {stem}: reported as unrecognised: {reports:?}"
        ));
    }

    expect(
        errors,
        stem,
        "mode_byte",
        format!("{:#04x}", measurement.mode_raw),
        case.mode_byte.clone(),
    );
    expect(errors, stem, "mode", &*measurement.mode, &case.mode);
    expect(
        errors,
        stem,
        "display_raw",
        measurement.display_raw.as_deref().unwrap_or_default(),
        &case.display_raw,
    );
    expect(
        errors,
        stem,
        "value",
        measurement.value.to_string(),
        case.value.clone(),
    );
    // An overload and a word reading "OL" print alike, but the apps treat
    // them apart: one is a reading state, the other starts no series.
    expect(
        errors,
        stem,
        "value is an overload",
        matches!(measurement.value, MeasuredValue::Overload),
        case.value == "OL",
    );
    expect(errors, stem, "unit", &*measurement.unit, &case.unit);
    expect(
        errors,
        stem,
        "range_label",
        &*measurement.range_label,
        &case.range_label,
    );
    expect(
        errors,
        stem,
        "progress",
        measurement.progress.unwrap_or(0),
        case.progress,
    );
    expect(
        errors,
        stem,
        "main_label",
        measurement.main_label.map(MainLabel::as_str),
        case.main_label.as_deref(),
    );

    // Driven by `as_pairs`, so a flag added to `StatusFlags` is checked by
    // every fixture from the moment it exists — the hand-written list this
    // replaced had never gained `loz` or `void`.
    for (name, actual) in measurement.flags.as_pairs() {
        let want = case.flags.get(name).copied().unwrap_or(false);
        expect(errors, stem, &format!("flags.{name}"), actual, want);
    }
    check_flag_names(errors, stem, &case.flags);
    let aux: Vec<GoldenAux> = measurement
        .aux_values
        .iter()
        .map(|a| GoldenAux {
            label: a.label.to_string(),
            value: a.value_str().into_owned(),
            unit: a.unit_or(&measurement.unit).to_string(),
            elapsed_secs: a.elapsed_secs.map(Elapsed::secs),
            elapsed_kind: a.elapsed_secs.and_then(Elapsed::kind).map(str::to_string),
        })
        .collect();
    expect(errors, stem, "aux", &aux, &case.aux);
    Some(measurement)
}

#[test]
fn golden_fixtures_parse_as_recorded() {
    let dirs = golden_device_dirs();
    assert!(
        !dirs.is_empty(),
        "no golden directories in {}",
        golden_root().display()
    );

    let mut errors = Vec::new();
    let mut checked = 0;
    for (id, dir) in &dirs {
        let protocol = directory_protocol(id);
        let files = discover_golden_files(dir);
        assert!(!files.is_empty(), "no golden files in {}", dir.display());
        for path in &files {
            let stem = format!("{id}/{}", path.file_stem().unwrap().to_string_lossy());
            check_fixture(&mut errors, protocol.as_ref(), &stem, path);
            checked += 1;
        }
    }
    assert_no_mismatches(&errors);

    eprintln!(
        "golden: {checked} fixtures passed across {} devices",
        dirs.len()
    );
}

/// The UT71C/D/E sends the UT804's packets and shows the UT804's range
/// labels (docs/research/ut71/reverse-engineered-protocol.md §2, §3.5), so
/// every UT804 fixture reads the same under it. It has no spec tables, so
/// the resolution is left out.
#[test]
fn ut804_fixtures_read_the_same_as_a_ut71cde() {
    let protocol = directory_protocol("ut71cde");
    let files = discover_golden_files(&golden_root().join("ut804"));
    assert!(!files.is_empty(), "no UT804 golden files");
    let mut errors = Vec::new();
    for path in &files {
        let stem = format!(
            "ut804/{} as ut71cde",
            path.file_stem().unwrap().to_string_lossy()
        );
        match load_case(path) {
            Ok(case) => _ = check_reading(&mut errors, protocol.as_ref(), &stem, &case),
            Err(e) => errors.push(format!("golden {stem}: {e}")),
        }
    }
    assert_no_mismatches(&errors);
}

/// A synthetic UT61E+ fixture, its text ending in `tail`.
fn synthetic_case(tail: &str) -> Result<GoldenTestCase, String> {
    parse_case(&format!(
        "raw_hex: \"02 31 20 20 35 2E 36 37 38 00 00 30 30 30\"\n\
         mode_byte: \"0x02\"\n\
         mode: DC V\n\
         display_raw: \"  5.678\"\n\
         value: \"5.678\"\n\
         unit: V\n\
         range_label: 22V\n\
         progress: 0\n\
         {tail}"
    ))
}

/// A text family's fixture holds its reply as text and reads as the same
/// bytes; a fixture with both forms, or neither, is refused.
#[test]
fn a_text_fixture_reads_and_only_one_form_is_held() {
    let protocol = directory_protocol("opendm40");
    let bytes =
        b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+6.5E-10;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9000000E+37;DC;0\n";
    // The reply as the meter sent it, in the literal block a report holds
    // it in.
    let text = dmm_lib::payload_text::block_text(bytes).unwrap();
    let case = parse_case(&format!(
        "raw_text: {}\nmode_byte: \"0x0f\"\nmode: DC Power\ndisplay_raw: \"0.0000\"\n\
         value: \"0\"\nunit: mW\nrange_label: Auto\nprogress: 0\nflags:\n\
         \x20 auto_range: true\nresolution: \"0.0001mW~0.001kW\"\n",
        dmm_lib::payload_text::yaml_block(text).trim_end()
    ))
    .expect("a fixture");

    let mut errors = Vec::new();
    let m = check_reading(&mut errors, protocol.as_ref(), "text", &case)
        .unwrap_or_else(|| panic!("{errors:?}"));
    assert_eq!(m.mode, "DC Power", "{errors:?}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(case_payload(&case).unwrap(), bytes);
    // Both forms is not a fixture.
    let both = parse_case(
        "raw_text: |\n  ok\nraw_hex: 6F 6B 0A\nmode_byte: \"0x0f\"\nmode: Power\n\
         display_raw: \"0\"\nvalue: \"0\"\nunit: mW\nrange_label: Auto\nprogress: 0\nflags: {}\n",
    )
    .unwrap();
    assert!(case_payload(&both).unwrap_err().contains("both"));
    // Neither: the case loads, and has no payload to read.
    let none = "mode_byte: \"0x0f\"\nmode: Power\ndisplay_raw: \"0\"\nvalue: \"0\"\nunit: mW\n\
                range_label: Auto\nprogress: 0\nflags: {}\n";
    let case = parse_case(none).unwrap();
    assert!(case_payload(&case).unwrap_err().contains("neither"));
}

/// A fixture that misspells a flag name must fail rather than quietly expect
/// nothing.
#[test]
fn unknown_fixture_flag_names_fail() {
    let case = synthetic_case("flags:\n  auto_rnage: true\n").expect("synthetic case must parse");
    let mut errors = Vec::new();
    check_flag_names(&mut errors, "typo", &case.flags);
    assert_eq!(errors, ["golden typo: unknown flag name \"auto_rnage\""]);
}

/// A fixture that misspells a key must fail rather than quietly check
/// nothing.
#[test]
fn unknown_fixture_keys_fail() {
    assert!(synthetic_case("flags: {}\n").is_ok());
    let error = synthetic_case("flags: {}\nresolutoin: 0.5V\n").unwrap_err();
    assert!(error.contains("resolutoin"), "{error}");
}

/// A stray character in `raw_hex` is an error listed with the others, not a
/// panic that hides them, and a sign is no hex digit.
#[test]
fn a_stray_character_in_raw_hex_is_refused() {
    assert_eq!(decode_hex("02 3a"), Ok(vec![0x02, 0x3A]));
    for hex in ["02 µ0", "+A", "0x02"] {
        assert!(decode_hex(hex).is_err(), "{hex}");
    }
}

/// A sample copied out of a capture report has no `resolution`; where its
/// reading has a spec row, the failure names the line to add.
#[test]
fn a_missing_resolution_names_the_line_to_add() {
    let protocol = directory_protocol("ut61eplus");
    let mut errors = Vec::new();
    let case = synthetic_case("flags:\n  auto_range: true\n").expect("synthetic case must parse");
    check_case(&mut errors, protocol.as_ref(), "copied", &case);
    assert_eq!(
        errors,
        ["golden copied: the reading has a spec row: add `resolution: \"1mV\"`"]
    );
}

/// No fixture's payload, cut short, grown by a byte or with bytes changed,
/// panics its parser: replay files and `dmm-cli triage` hand file bytes to
/// `parse_payload` with no checksum in front. Only that the call returns is
/// checked, `Ok` or `Err`.
#[test]
fn damaged_fixture_payloads_never_panic() {
    let mut panics = Vec::new();
    for (id, dir) in golden_device_dirs() {
        let protocol = directory_protocol(&id);
        for path in discover_golden_files(&dir) {
            // A fixture that doesn't load is the other test's failure.
            let Ok(payload) = load_case(&path).and_then(|case| case_payload(&case)) else {
                continue;
            };
            // A small LCG seeded from the fixture's name (FNV-1a), so a
            // failure reproduces and adding a fixture changes no other's
            // bytes.
            let name = format!("{id}/{}", path.file_name().unwrap().to_string_lossy());
            let mut seed = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
            }) as u32;
            let mut next = move || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            };
            let mut inputs: Vec<(String, Vec<u8>)> = (0..payload.len())
                .map(|n| (format!("first {n} bytes"), payload[..n].to_vec()))
                .collect();
            let mut longer = payload.clone();
            longer.push(next());
            inputs.push(("a byte appended".into(), longer));
            for i in 0..payload.len() {
                // Zeroed, all ones, and two single bits flipped.
                let flip = |random: u8| payload[i] ^ (1 << (random % 8));
                for byte in [0x00, 0xFF, flip(next()), flip(next())] {
                    let mut changed = payload.clone();
                    changed[i] = byte;
                    inputs.push((format!("byte {i} = {byte:02X}"), changed));
                }
            }
            // A code that matters may need several bytes to reach: rewrite
            // two to four at random, a few dozen times.
            if !payload.is_empty() {
                for _ in 0..32 {
                    let mut changed = payload.clone();
                    for _ in 0..2 + next() % 3 {
                        let i = usize::from(next()) % payload.len();
                        changed[i] = next();
                    }
                    inputs.push(("bytes rewritten".into(), changed));
                }
            }
            for (mutation, input) in inputs {
                let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    capture_reports(|| protocol.parse_payload(&input))
                }));
                if parsed.is_err() {
                    panics.push(format!(
                        "{id} {}: {mutation}: {input:02X?}",
                        path.file_stem().unwrap().to_string_lossy()
                    ));
                }
            }
        }
    }
    assert!(
        panics.is_empty(),
        "parsers panicked:\n{}",
        panics.join("\n")
    );
}
