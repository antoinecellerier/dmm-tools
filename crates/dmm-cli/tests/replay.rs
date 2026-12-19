//! `read --replay` plays a recording back as a session, `read --format
//! replay` writes one, and `-o` decides where it lands and what shape it is.
//!
//! The point of a replay is that it prints the same thing every time — a doc
//! snippet is generated from one — so the timestamps are asserted exactly
//! rather than by shape, and a second run is compared byte for byte.
//!
//! `read` prints times in the machine's own zone, which the tests leave as
//! it is, so the expected times are the recorded instant rendered in that
//! same zone.
//!
//! `--format replay` against a meter has no test here: it needs the cable.

mod common;

use common::{dmm_cli, p, run, run_in, test_dir};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The `# recorded:` line every recording below carries.
const RECORDED: &str = "2026-09-02T10:00:00Z";

/// Three real UT61E+ frames, from the golden fixtures in dmm-lib
/// (`dcv_battery`, `dcv_negative`, `dcv_negative_zero`), 100 ms apart.
const RECORDING: &str = "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30
100 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31
200 02 31 2D 20 30 2E 30 30 30 00 00 30 34 31
";

/// [`RECORDING`] as a Bluetooth adapter recorded it: a copy has to keep the
/// model and the link, which nothing in a CSV shows.
const RECORDING_OVER_BLUETOOTH: &str = "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
# link: Bluetooth
0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30
100 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31
200 02 31 2D 20 30 2E 30 30 30 00 00 30 34 31
";

/// When the frame `offset_ms` into a recording below was recorded: the
/// `# recorded:` header plus the frame's own offset.
fn recorded_at(offset_ms: u64) -> SystemTime {
    let start = dmm_shared::wall_time::parse(RECORDED).expect("the recordings' start");
    start + Duration::from_millis(offset_ms)
}

/// What that frame exports as, in the RFC3339 form `read` prints, in this
/// machine's zone.
fn timestamp(offset_ms: u64) -> String {
    dmm_shared::export::timestamp(recorded_at(offset_ms))
}

/// Two frames six seconds apart: a meter that stopped answering part-way
/// through the recording, which plays back as a run of timeouts.
const RECORDING_WITH_A_GAP: &str = "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30
6000 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31
";

/// A session someone turned the dial during: DC V, then 80.45 kΩ across an
/// 82 kΩ resistor (the `ohm_82k_auto` golden fixture).
const RECORDING_ACROSS_MODES: &str = "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30
100 06 33 20 20 38 30 2E 34 35 01 06 30 30 30
";

/// A recording whose only frame is truncated: it parses as a file, but the
/// family refuses every frame in it, so a run of it never gets a reading.
const RECORDING_ALL_CORRUPT: &str = "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
0 02 30 20
";

/// What a file `-o` named itself is called, for the recordings above: the
/// registry's name for the meter the file names, whatever the meter reported
/// in its `# model:` line, and the first frame's own time. Not the family
/// name the CSV comment carries.
const AUTO_NAME_STEM: &str = "measurements-UT61E+";

/// The first frame's time as a file name carries it.
fn auto_name_start() -> String {
    dmm_shared::wall_time::local(recorded_at(0))
        .strftime("%Y-%m-%d_%H-%M-%S")
        .to_string()
}

/// `text` written into `dir` as the recording to play back.
fn recording_of(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("bench.replay");
    std::fs::write(&path, text).expect("write recording");
    path
}

/// The three-frame recording, in `dir`.
fn recording_in(dir: &Path) -> PathBuf {
    recording_of(dir, RECORDING)
}

fn read_csv(path: &Path, extra: &[&str]) -> (String, String, bool) {
    let mut args = vec![
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--count",
        "3",
        "--format",
        "csv",
    ];
    args.extend_from_slice(extra);
    run(&args)
}

/// A recording that is missing, or that won't parse or date, ends the run
/// in an error that names the file, so a typo or a broken file is the
/// first thing the user sees.
#[test]
fn a_recording_that_will_not_load_is_named() {
    let dir = test_dir("will-not-load");
    let undated = RECORDING.replace(RECORDED, "yesterday");
    let deviceless = RECORDING.replace("# device: ut61eplus\n", "");
    for (name, text, reason) in [
        // The system's own words, which differ by platform.
        ("gone.replay", None, ""),
        (
            "undated.replay",
            Some(undated.as_str()),
            "is not an RFC 3339 date",
        ),
        (
            "deviceless.replay",
            Some(deviceless.as_str()),
            "no `# device:` line",
        ),
    ] {
        let path = dir.join(name);
        if let Some(text) = text {
            std::fs::write(&path, text).expect("write recording");
        }
        let (stdout, stderr, ok) = run(&["read", "--replay", p(&path)]);
        assert!(!ok, "{name}: {stderr}");
        assert_eq!(stdout, "", "{name}");
        assert!(
            stderr.contains(&format!("{}: ", path.display())),
            "{name}: {stderr}"
        );
        assert!(stderr.contains(reason), "{name}: {stderr}");
    }
}

#[test]
fn replay_exports_the_times_the_frames_were_recorded_at() {
    let dir = test_dir("timestamps");
    let path = recording_in(&dir);
    let (stdout, _, ok) = read_csv(&path, &[]);
    assert!(ok, "replay failed: {stdout}");

    let rows: Vec<&str> = stdout.lines().skip(2).collect();
    assert_eq!(rows.len(), 3, "one row per frame: {stdout}");
    for (row, offset_ms) in rows.iter().zip([0, 100, 200]) {
        assert_eq!(
            row.split(',').next(),
            Some(timestamp(offset_ms).as_str()),
            "got {row}"
        );
    }
    // The frames decode through the family's own parser, so the values are
    // the ones the goldens carry.
    assert!(rows[0].contains(",DC V,1.6109,V,"), "got {}", rows[0]);
}

#[test]
fn replaying_twice_prints_the_same_bytes() {
    let dir = test_dir("deterministic");
    let path = recording_in(&dir);
    let (first, _, _) = read_csv(&path, &[]);
    let (second, _, _) = read_csv(&path, &[]);
    assert_eq!(first, second);
}

/// The clock flags are the mock's, and a replay is paced the same way — a
/// preseed spends the recording's sleeps at once without moving a timestamp.
#[test]
fn replay_takes_the_clock_flags() {
    let dir = test_dir("preseed");
    let path = recording_in(&dir);
    let (plain, _, _) = read_csv(&path, &[]);
    let (preseeded, _, ok) = read_csv(&path, &["--mock-clock-preseed", "10"]);
    assert!(ok, "preseeded replay failed: {preseeded}");
    assert_eq!(plain, preseeded);
}

/// `--mock-clock-scale max` plays the file exactly as the recorded pace
/// does, without the wait.
#[test]
fn a_max_speed_replay_prints_what_a_paced_one_does() {
    let dir = test_dir("max");
    let path = recording_in(&dir);
    let (paced, paced_err, _) = read_csv(&path, &[]);
    let (max, max_err, ok) = read_csv(&path, &["--mock-clock-scale", "max"]);
    assert!(ok, "max-speed replay failed: {max_err}");
    assert_eq!(paced, max);
    assert_eq!(paced_err, max_err);
}

/// `max` already plays every frame without waiting, so it has no burst to
/// take.
#[test]
fn a_max_speed_replay_refuses_a_preseed() {
    let dir = test_dir("max-preseed");
    let path = recording_in(&dir);
    let (_, stderr, ok) = read_csv(
        &path,
        &["--mock-clock-scale", "max", "--mock-clock-preseed", "10"],
    );
    assert!(!ok, "a preseed alongside max was taken");
    assert!(stderr.contains("'max' takes no preseed"), "got {stderr}");
}

/// A replay played at its recorded pace into a file says once how not to
/// wait; one on screen, or at max speed, says nothing.
#[test]
fn a_paced_replay_into_a_file_says_how_not_to_wait() {
    let dir = test_dir("hint");
    let path = recording_in(&dir);
    let hint = "add --mock-clock-scale max to convert without waiting";
    let paced = dir.join("paced.csv");
    let (_, stderr, ok) = read_csv(&path, &["-o", paced.to_str().expect("utf-8 path")]);
    assert!(ok, "the run failed: {stderr}");
    assert_eq!(stderr.matches(hint).count(), 1, "got {stderr}");
    let (_, stderr, _) = read_csv(&path, &[]);
    assert!(!stderr.contains(hint), "on screen: {stderr}");
    let max = dir.join("max.csv");
    let (_, stderr, _) = read_csv(
        &path,
        &[
            "-o",
            max.to_str().expect("utf-8 path"),
            "--mock-clock-scale",
            "max",
        ],
    );
    assert!(!stderr.contains(hint), "at max speed: {stderr}");
}

/// A gap plays back as the timeouts it was, and they are not a quiet meter:
/// there is no `--device` to check and nothing on the cable to switch a USB
/// mode on. At max speed the six seconds of silence pass at once, and the
/// run still ends with the file.
#[test]
fn a_gap_in_a_recording_does_not_print_the_no_response_help() {
    let dir = test_dir("gap");
    let path = recording_of(&dir, RECORDING_WITH_A_GAP);
    let (stdout, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "csv",
        "--mock-clock-scale",
        "max",
    ]);
    assert!(ok, "replay failed: {stderr}");
    assert!(
        !stderr.contains("No response from meter"),
        "the gap was reported as a quiet meter: {stderr}"
    );
    // And the frame on the far side of the gap still plays, at its own time.
    assert!(stdout.contains(&timestamp(6000)), "got {stdout}");
}

/// A recording logged every 10 s integrates across every interval: its gaps
/// are judged by its own spacing, and its pauses, played back as a timeout a
/// second, break nothing on their own.
#[test]
fn a_slow_recording_integrates_every_interval() {
    let dir = test_dir("slow");
    let path = recording_of(
        &dir,
        &RECORDING
            .replace("\n100 ", "\n10000 ")
            .replace("\n200 ", "\n20000 "),
    );
    let (stdout, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "csv",
        "--integrate",
        "--mock-clock-scale",
        "max",
    ]);
    assert!(ok, "replay failed: {stderr}");
    // (1.6109 − 0.5137) / 2 × 10 s, then (−0.5137 + 0) / 2 × 10 s.
    assert!(stdout.ends_with(",2.917500,V·s,,,\n"), "got {stdout}");
    assert!(!stderr.contains("skipped"), "got {stderr}");
}

/// A recording written from a recording is the same session: the copy carries
/// the frames and the time they were recorded at, so both play back alike.
#[test]
fn a_replay_written_from_a_replay_plays_back_identically() {
    let dir = test_dir("round-trip");
    let path = recording_of(&dir, RECORDING_OVER_BLUETOOTH);
    let copy = dir.join("copy.replay");
    let (_, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "replay",
        "-o",
        copy.to_str().expect("utf-8 path"),
    ]);
    assert!(ok, "writing the copy failed: {stderr}");
    // The summary is the run's, whatever it wrote.
    assert!(stderr.contains("--- 3 readings"), "got {stderr}");

    // The same file, line for line: header, model, link and every frame.
    // Only the start is written in this machine's zone, so it is compared
    // as the instant it names.
    let written = std::fs::read_to_string(&copy).expect("the copy");
    let (copied, original): (Vec<&str>, Vec<&str>) = (
        written.lines().collect(),
        RECORDING_OVER_BLUETOOTH.lines().collect(),
    );
    assert_eq!(copied.len(), original.len(), "got {written}");
    for (copied, original) in copied.into_iter().zip(original) {
        match (
            copied.strip_prefix("# recorded: "),
            original.strip_prefix("# recorded: "),
        ) {
            (Some(copied), Some(original)) => assert_eq!(
                dmm_shared::wall_time::parse(copied).expect("a date"),
                dmm_shared::wall_time::parse(original).expect("a date"),
            ),
            _ => assert_eq!(copied, original),
        }
    }

    let (original, _, _) = read_csv(&path, &[]);
    let (played, _, ok) = read_csv(&copy, &[]);
    assert!(ok, "the copy did not play back: {played}");
    assert_eq!(original, played);
}

/// Given no file name, `-o` builds one from the meter, the mode the run
/// stayed in and the first reading's time, and says where it went.
#[test]
fn a_bare_output_names_the_file_after_the_meter_and_the_mode() {
    let dir = test_dir("auto-name");
    let path = recording_in(&dir);
    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--count",
            "3",
            "--format",
            "csv",
            "-o",
        ],
    );
    assert!(ok, "the run failed: {stderr}");

    let start = auto_name_start();
    let name = format!("{AUTO_NAME_STEM}-DC-V-{start}.csv");
    assert!(
        stderr.contains(&format!("Written to {name}")),
        "got {stderr}"
    );
    let written = std::fs::read_to_string(dir.join(&name)).expect("the named file");
    assert!(
        written.starts_with("# device: UNI-T UT61E+\n"),
        "got {written}"
    );
    assert_eq!(written.lines().count(), 5, "comment, header, three rows");
}

/// The name carries the second the run started in, so two runs that start in
/// the same one — here, two plays of the same recording — ask for the same
/// file. The second steps aside instead of writing over the first.
#[test]
fn two_runs_that_name_the_same_file_both_keep_their_readings() {
    let dir = test_dir("same-second");
    let path = recording_in(&dir);
    let args = [
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--count",
        "3",
        "--format",
        "csv",
        "-o",
    ];
    let (_, first, ok) = run_in(&dir, &args);
    assert!(ok, "the first run failed: {first}");
    let (_, second, ok) = run_in(&dir, &args);
    assert!(ok, "the second run failed: {second}");

    let start = auto_name_start();
    let name = format!("{AUTO_NAME_STEM}-DC-V-{start}.csv");
    let beside = format!("{AUTO_NAME_STEM}-DC-V-{start}-2.csv");
    assert!(first.contains(&format!("Written to {name}")), "got {first}");
    assert!(
        second.contains(&format!("Written to {beside}")),
        "got {second}"
    );
    for file in [&name, &beside] {
        let written = std::fs::read_to_string(dir.join(file)).expect("the named file");
        assert_eq!(written.lines().count(), 5, "{file} holds {written}");
    }
}

/// A run that crossed a function switch is no one mode's, so the mode comes
/// back out of the name when the run ends.
#[test]
fn a_run_that_changes_mode_drops_the_mode_from_the_name() {
    let dir = test_dir("mode-change");
    let path = recording_of(&dir, RECORDING_ACROSS_MODES);
    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--count",
            "2",
            "--format",
            "csv",
            "-o",
        ],
    );
    assert!(ok, "the run failed: {stderr}");

    let start = auto_name_start();
    let name = format!("{AUTO_NAME_STEM}-{start}.csv");
    assert!(
        stderr.contains(&format!("Written to {name}")),
        "got {stderr}"
    );
    assert!(dir.join(&name).exists(), "no file at {name}");
    // Nothing is left behind under the mode the run started in.
    let strays: Vec<String> = dir
        .read_dir()
        .expect("read the run's directory")
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with(AUTO_NAME_STEM) && *n != name)
        .collect();
    assert!(strays.is_empty(), "left behind {strays:?}");
}

/// The rename that drops the mode at the end of a run is a write too: the
/// name it renames onto may be a file another run already left there.
#[test]
fn a_rename_onto_an_existing_name_steps_aside() {
    let dir = test_dir("rename");
    let path = recording_of(&dir, RECORDING_ACROSS_MODES);
    let args = [
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--count",
        "2",
        "--format",
        "csv",
        "-o",
    ];
    let (_, first, ok) = run_in(&dir, &args);
    assert!(ok, "the first run failed: {first}");
    let (_, second, ok) = run_in(&dir, &args);
    assert!(ok, "the second run failed: {second}");

    let start = auto_name_start();
    let name = format!("{AUTO_NAME_STEM}-{start}.csv");
    let beside = format!("{AUTO_NAME_STEM}-{start}-2.csv");
    assert!(first.contains(&format!("Written to {name}")), "got {first}");
    assert!(
        second.contains(&format!("Written to {beside}")),
        "got {second}"
    );
    for file in [&name, &beside] {
        let written = std::fs::read_to_string(dir.join(file)).expect("the named file");
        assert_eq!(written.lines().count(), 4, "{file} holds {written}");
    }
}

/// A bare `-o` promises the path it wrote, so a run that never got a reading
/// has to say there is no file rather than ending in silence.
#[test]
fn a_bare_output_with_no_readings_says_no_file_was_written() {
    let dir = test_dir("no-readings");
    let path = recording_of(&dir, RECORDING_ALL_CORRUPT);
    // The file's one frame is refused, and the run ends with the file.
    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--format",
            "csv",
            "-o",
        ],
    );
    assert!(ok, "a run with no readings ends cleanly: {stderr}");
    assert!(stderr.contains("1 reading skipped"), "got {stderr}");
    assert!(
        stderr.contains("No readings arrived, so no file was written"),
        "got {stderr}"
    );
    let files: Vec<String> = dir
        .read_dir()
        .expect("read the run's directory")
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with("measurements-"))
        .collect();
    assert!(files.is_empty(), "left behind {files:?}");
}

/// A replay ends with its recording, with no `--count` to stop it: past the
/// last frame there is nothing the meter sent.
#[test]
fn a_replay_ends_with_its_recording() {
    let dir = test_dir("ends");
    let path = recording_in(&dir);
    let (stdout, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "csv",
    ]);
    assert!(ok, "replay failed: {stderr}");
    assert_eq!(stdout.lines().skip(2).count(), 3, "got {stdout}");
    assert!(stderr.contains("--- 3 readings"), "got {stderr}");
}

/// With no `--format`, the file name says what to write.
#[test]
fn the_output_file_extension_picks_the_format() {
    let dir = test_dir("inferred");
    let path = recording_in(&dir);
    for (name, starts_with) in [
        ("readings.csv", "# device: UNI-T UT61E+"),
        ("readings.json", "{\"_metadata\":"),
        ("readings.replay", "# dmm-replay 1"),
        // Nothing recognises `.dat`, so it holds what stdout would have.
        ("readings.dat", "1.6109 V"),
    ] {
        let (_, stderr, ok) = run_in(
            &dir,
            &[
                "read",
                "--replay",
                path.to_str().expect("utf-8 path"),
                "--count",
                "1",
                "-o",
                name,
            ],
        );
        assert!(ok, "{name} failed: {stderr}");
        let written = std::fs::read_to_string(dir.join(name)).expect("the file");
        assert!(written.starts_with(starts_with), "{name} holds {written}");
    }
}

/// The flag wins over the file name, and says so rather than refusing: the
/// user asked for both, and only one of them can be honoured.
#[test]
fn a_format_that_disagrees_with_the_file_name_is_noted() {
    let dir = test_dir("mismatch");
    let path = recording_in(&dir);
    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--count",
            "1",
            "--format",
            "csv",
            "-o",
            "readings.json",
        ],
    );
    assert!(ok, "the run failed: {stderr}");
    assert!(
        stderr.contains("Note: --format csv written to readings.json"),
        "got {stderr}"
    );
    let written = std::fs::read_to_string(dir.join("readings.json")).expect("the file");
    assert!(written.starts_with("# device:"), "got {written}");
}

/// A replay file holds the meter's own frames, so what to make of them is a
/// choice for the run that plays them back.
#[test]
fn a_replay_run_refuses_the_flags_that_change_the_reading() {
    let dir = test_dir("refusals");
    let path = recording_in(&dir);
    for (flag, value) in [
        ("--scale", Some("100")),
        ("--offset", Some("1")),
        ("--unit", Some("A")),
        ("--integrate", None),
    ] {
        let mut args = vec![
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--count",
            "1",
            "--format",
            "replay",
            flag,
        ];
        args.extend(value);
        let (_, stderr, ok) = run(&args);
        assert!(!ok, "{flag} should be refused");
        assert!(stderr.contains(flag), "got {stderr}");
        assert!(stderr.contains("playing it back"), "got {stderr}");
    }
}

/// A refusal ends the run, so it comes before the note about where the output
/// would have gone: the note described a run that never happened.
#[test]
fn a_refused_run_prints_the_refusal_and_no_note() {
    let dir = test_dir("refusal-first");
    let path = recording_in(&dir);
    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--count",
            "1",
            "--format",
            "replay",
            "-o",
            "readings.csv",
            "--scale",
            "2",
        ],
    );
    assert!(!ok, "--scale should be refused: {stderr}");
    assert!(stderr.contains("playing it back"), "got {stderr}");
    assert!(!stderr.contains("Note:"), "got {stderr}");
    assert!(!dir.join("readings.csv").exists(), "the run wrote a file");
}

#[test]
fn recording_the_mock_is_refused() {
    let (_, stderr, ok) = run(&[
        "--device", "mock", "read", "--format", "replay", "--count", "1",
    ]);
    assert!(!ok, "expected a refusal");
    assert!(
        stderr.contains("--format replay needs a real meter"),
        "got {stderr}"
    );
}

/// A recording is written with `--format replay` now; the flag it used to
/// take must not quietly do something else.
#[test]
fn the_old_record_flag_is_gone() {
    let (_, stderr, ok) = run(&["read", "--record", "bench.replay", "--count", "1"]);
    assert!(!ok, "expected a refusal");
    assert!(stderr.contains("--record"), "got {stderr}");
}

/// The file names the meter, so a `--device` on the command line is either
/// redundant or a contradiction.
#[test]
fn naming_a_device_alongside_a_replay_is_refused() {
    let dir = test_dir("device");
    let path = recording_in(&dir);
    let (_, stderr, ok) = run(&[
        "--device",
        "ut61eplus",
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--count",
        "1",
    ]);
    assert!(!ok, "expected a refusal");
    assert!(
        stderr.contains("--replay names its own meter"),
        "got {stderr}"
    );
}

/// Imported, the same recording is refused under the flag typed: `--import`,
/// not the `--replay` it is played as.
#[test]
fn naming_a_device_alongside_an_imported_replay_names_import() {
    let dir = test_dir("device-import");
    let path = recording_in(&dir);
    let (_, stderr, ok) = run(&[
        "--device",
        "ut61eplus",
        "read",
        "--import",
        path.to_str().expect("utf-8 path"),
    ]);
    assert!(!ok, "expected a refusal");
    assert!(
        stderr.contains("--import names its own meter"),
        "got {stderr}"
    );
}

/// Every recording the repo ships is real meter data: played with the default
/// log level, none of it may be reported as unrecognised — or warn at all.
#[test]
fn the_bundled_recordings_play_without_a_warning() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/replays");
    let mut played = 0;
    for entry in std::fs::read_dir(&dir).expect("assets/replays") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|e| e != "replay") {
            continue;
        }
        // Every frame, and the run ends with the file.
        let (_, stderr, ok) = run(&[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--format",
            "csv",
            "--mock-clock-scale",
            "max",
        ]);
        assert!(ok, "{}: {stderr}", path.display());
        assert!(!stderr.contains("WARN"), "{}: {stderr}", path.display());
        played += 1;
    }
    assert!(played > 0, "no recordings in {}", dir.display());
}

/// A golden fixture plays as a one-frame recording of the meter its
/// directory names: the frame's reading, then the end of the file.
#[test]
fn a_golden_fixture_plays_as_its_one_frame() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dmm-lib/tests/golden/ut804/aca.yaml");
    let (stdout, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "csv",
    ]);
    assert!(ok, "{stderr}");
    let rows: Vec<&str> = stdout.lines().skip(2).collect();
    assert_eq!(rows.len(), 1, "got {stdout}");
    assert!(rows[0].contains(",AC A,00.000,A,10A,"), "got {}", rows[0]);
}

/// A display the parser can't read warns once, by default, with where to
/// report it — not once per frame.
#[test]
fn unrecognised_data_warns_once_by_default() {
    let dir = test_dir("unrecognised");
    let path = recording_of(
        &dir,
        "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
0 02 30 20 20 43 55 54 20 20 00 00 30 30 30
100 02 30 20 20 43 55 54 20 20 00 00 30 30 30
200 02 30 20 20 43 55 54 20 20 00 00 30 30 30
",
    );
    let (stdout, stderr, ok) = read_csv(&path, &[]);
    assert!(ok, "replay failed: {stderr}");
    assert_eq!(stdout.matches(",DC V,,V,").count(), 3, "got {stdout}");
    assert_eq!(
        stderr
            .matches(
                "sent data this tool doesn't know (display text: \"CUT\", shown as no reading)"
            )
            .count(),
        1,
        "got {stderr}"
    );
    assert_eq!(
        stderr
            .matches("https://github.com/antoinecellerier/dmm-tools/issues")
            .count(),
        1,
        "got {stderr}"
    );
    // A recording is the report: no meter to run the debug command on.
    assert!(stderr.contains("attaching the recording"), "got {stderr}");
    assert!(!stderr.contains("debug --count"), "got {stderr}");
}

/// The three-frame recording with markers on its second frame and between
/// its second and third.
fn marked_recording() -> String {
    format!("{RECORDING}# marker: 100 2 load on, 2.2 ohm\n# marker: 150 5 \n")
}

/// A recording's markers come through a conversion: in the marker columns
/// of a CSV, the marker keys of JSON, and the `# marker:` lines of a replay.
/// A marker between frames goes on the next one.
#[test]
fn replay_keeps_its_markers() {
    let dir = test_dir("markers");
    let path = recording_of(&dir, &marked_recording());
    let path = path.to_str().expect("utf-8 path");

    let (csv, _, ok) = read_csv(Path::new(path), &[]);
    assert!(ok, "replay failed: {csv}");
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[1].ends_with(",marker,note"), "got {}", lines[1]);
    assert!(lines[2].ends_with(",,"), "unmarked: {}", lines[2]);
    assert!(
        lines[3].ends_with(",2,\"load on, 2.2 ohm\""),
        "got {}",
        lines[3]
    );
    assert!(lines[4].ends_with(",5,"), "the next frame: {}", lines[4]);

    let (json, _, ok) = run(&["read", "--replay", path, "--count", "3", "--format", "json"]);
    assert!(ok, "replay failed: {json}");
    let rows: Vec<serde_json::Value> = json
        .lines()
        .skip(1)
        .map(|l| serde_json::from_str(l).expect("a JSON line"))
        .collect();
    assert_eq!(rows[0].get("marker"), None);
    assert_eq!(rows[1]["marker"], 2);
    assert_eq!(rows[1]["note"], "load on, 2.2 ohm");
    assert_eq!(rows[2]["marker"], 5);

    let (copy, _, ok) = run(&[
        "read", "--replay", path, "--count", "3", "--format", "replay",
    ]);
    assert!(ok, "replay failed: {copy}");
    assert!(
        copy.contains(
            "\n100 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31\n# marker: 100 2 load on, 2.2 ohm\n"
        ),
        "got {copy}"
    );
    assert!(copy.contains("\n# marker: 200 5 \n"), "got {copy}");
}

/// The three frames of [`RECORDING`] reordered — -0.000, 1.6109, then
/// -0.5137 V — with a marker on the last, so each limit is crossed once
/// after a reading inside both.
const RECORDING_CROSSING: &str = "\
# dmm-replay 1
# device: ut61eplus
# recorded: 2026-09-02T10:00:00Z
# model: UT61E+
0 02 31 2D 20 30 2E 30 30 30 00 00 30 34 31
100 02 30 20 31 2E 36 31 30 39 03 02 30 30 30
200 02 30 2D 30 2E 35 31 33 37 01 00 30 30 31
# marker: 200 2 load on, 2.2 ohm
";

/// A breach is marked on the reading that crossed the limit, after the
/// file's own markers in number; on a reading the file already marked, its
/// note follows the file's.
#[test]
fn an_alarm_marks_each_breach() {
    let dir = test_dir("alarm");
    let path = recording_of(&dir, RECORDING_CROSSING);
    let (csv, stderr, ok) = read_csv(&path, &["--alarm-high", "1", "--alarm-low", "-0.1"]);
    assert!(ok, "replay failed: {stderr}");
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[2].ends_with(",,"), "inside both: {}", lines[2]);
    assert!(
        lines[3].ends_with(",3,Above high limit 1 V"),
        "got {}",
        lines[3]
    );
    assert!(
        lines[4].ends_with(",2,\"load on, 2.2 ohm; Below low limit -0.1 V\""),
        "got {}",
        lines[4]
    );
    assert!(
        stderr.contains("Alarm: Above high limit 1 V (1.6109 V)\n"),
        "got {stderr}"
    );
    assert!(
        stderr.contains("Alarms: 1 above 1 V, 1 below -0.1 V\n"),
        "got {stderr}"
    );
}

/// A breach's note is written in the run's language, as a note the user
/// typed would be: the pseudo-locale marks every translated text.
#[test]
fn an_alarm_note_is_in_the_runs_language() {
    let dir = test_dir("alarm-language");
    let path = recording_of(&dir, RECORDING_CROSSING);
    let out = dmm_cli()
        .args(["read", "--replay", path.to_str().expect("utf-8 path")])
        .args(["--count", "3", "--format", "csv", "--alarm-high", "1"])
        .env("NO_COLOR", "1")
        .env("DMM_TOOLS_PSEUDO_LOCALE", "1")
        .output()
        .expect("run dmm-cli");
    let csv = String::from_utf8(out.stdout).expect("utf-8 stdout");
    let breach = csv.lines().nth(3).expect("the breach's row");
    assert!(
        breach.contains(",3,[") && breach.contains("1 V") && !breach.contains("Above"),
        "got {breach}"
    );
}

/// A reading already out when the alarm starts is said, not marked or
/// counted: no crossing was seen. A file marker on it stays as it was.
#[test]
fn a_reading_already_out_is_noted_not_marked() {
    let dir = test_dir("alarm-already-out");
    let path = recording_of(&dir, &marked_recording());
    let (csv, stderr, ok) = read_csv(&path, &["--alarm-high", "1"]);
    assert!(ok, "replay failed: {stderr}");
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[2].ends_with(",,"), "not marked: {}", lines[2]);
    assert!(
        lines[3].ends_with(",2,\"load on, 2.2 ohm\""),
        "got {}",
        lines[3]
    );
    assert!(
        stderr.contains("Note: Already above high limit 1 V; alarms start at the next crossing\n"),
        "got {stderr}"
    );
    assert_eq!(stderr.matches("Alarm: ").count(), 0, "got {stderr}");
    assert!(stderr.contains("Alarms: 0 above 1 V\n"), "got {stderr}");
}

/// A reading flickering at the limit is one breach under the automatic
/// band, not one per crossing; with no band, each crossing counts.
#[test]
fn a_reading_hovering_at_the_limit_is_one_breach() {
    let path = common::repo_root().join("assets/replays/dcv-steps.replay");
    let alarms = |extra: &[&str]| {
        let mut args = vec![
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--mock-clock-scale",
            "max",
            "--alarm-high",
            "7.2975",
        ];
        args.extend_from_slice(extra);
        let (_, stderr, ok) = run(&args);
        assert!(ok, "replay failed: {stderr}");
        stderr.matches("Alarm: ").count()
    };
    assert_eq!(alarms(&[]), 1);
    assert!(alarms(&["--alarm-hysteresis", "0"]) > 1);
}

/// Limits typed for volts don't judge ohms after a dial turn.
#[test]
fn an_alarm_idles_on_another_quantity() {
    let dir = test_dir("alarm-idle");
    // On to capacitance after the resistance (the `capacitance` golden
    // fixture): each turn is said, not only the first away.
    let recording =
        format!("{RECORDING_ACROSS_MODES}200 09 30 20 20 30 2E 30 31 35 00 00 30 30 30\n");
    let path = recording_of(&dir, &recording);
    let (_, stderr, ok) = read_csv(&path, &["--alarm-high", "2"]);
    assert!(ok, "replay failed: {stderr}");
    assert_eq!(stderr.matches("Alarm: ").count(), 0, "got {stderr}");
    assert!(
        stderr.contains("Note: alarm idle: readings in Ω, limits in V"),
        "got {stderr}"
    );
    assert!(
        stderr.contains("Note: alarm idle: readings in F, limits in V"),
        "got {stderr}"
    );
}

#[test]
fn alarm_flags_are_checked_before_the_run() {
    let dir = test_dir("alarm-refusals");
    let path = recording_in(&dir);
    let path = path.to_str().expect("utf-8 path");
    for (args, wanted) in [
        (
            &["--alarm-low", "2", "--alarm-high", "1"][..],
            "--alarm-low, --alarm-high: the low limit must be below the high one",
        ),
        (&["--alarm-bell"][..], "--alarm-bell needs"),
    ] {
        let mut argv = vec!["read", "--replay", path];
        argv.extend_from_slice(args);
        let (stdout, stderr, ok) = run(&argv);
        assert!(!ok, "{args:?} should be refused");
        assert!(stdout.is_empty(), "got {stdout}");
        assert!(stderr.contains(wanted), "got {stderr}");
    }
}

/// A recording of `frames` (offset in ms, frame hex) behind the usual header.
fn recording_with(frames: &[(u64, &str)]) -> String {
    let header = RECORDING.lines().take(4).collect::<Vec<_>>().join("\n");
    let lines: Vec<String> = frames
        .iter()
        .map(|(offset, frame)| format!("{offset} {frame}"))
        .collect();
    format!("{header}\n{}\n", lines.join("\n"))
}

/// The first frame of [`RECORDING`]: 1.6109 V DC.
const DCV_FRAME: &str = "02 30 20 31 2E 36 31 30 39 03 02 30 30 30";

/// `path` replayed at full speed as CSV, with `extra` flags.
fn replay_at_max(path: &Path, extra: &[&str]) -> (String, String, bool) {
    let mut args = vec![
        "read",
        "--replay",
        p(path),
        "--format",
        "csv",
        "--mock-clock-scale",
        "max",
    ];
    args.extend_from_slice(extra);
    run(&args)
}

/// A meter parked on data that won't read is warned of at the first frame
/// and every 100th after, not at each, and the summary counts them all.
#[test]
fn unreadable_frames_are_warned_of_the_first_time_and_every_100th() {
    let dir = test_dir("unreadable-throttle");
    let frames: Vec<(u64, &str)> = (0..150).map(|i| (i * 100, "02 30 20")).collect();
    let path = recording_of(&dir, &recording_with(&frames));
    let (_, stderr, ok) = replay_at_max(&path, &[]);
    assert!(ok, "{stderr}");
    let warned: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("(skipped "))
        .collect();
    assert_eq!(warned.len(), 2, "{stderr}");
    assert!(warned[0].ends_with("(skipped 1 so far)"), "{stderr}");
    assert!(warned[1].ends_with("(skipped 100 so far)"), "{stderr}");
    assert!(
        stderr.contains("150 readings skipped (unreadable frames)"),
        "{stderr}"
    );
}

/// A gap far beyond a recording's own spacing is left out of the integral,
/// and the summary says how many and past what.
#[test]
fn a_gap_in_the_readings_is_left_out_of_the_integral_and_said() {
    let dir = test_dir("integral-gap");
    let frames: Vec<(u64, &str)> = [0, 100, 200, 300, 10_000]
        .into_iter()
        .map(|offset| (offset, DCV_FRAME))
        .collect();
    let path = recording_of(&dir, &recording_with(&frames));
    let (_, stderr, ok) = replay_at_max(&path, &["--integrate"]);
    assert!(ok, "{stderr}");
    assert_eq!(
        stderr
            .matches("1 interval skipped (no reading for more than 2 s,")
            .count(),
        1,
        "{stderr}"
    );
}

/// One reading has no span to integrate over: the integral comes without a
/// time.
#[test]
fn a_one_reading_integral_has_no_time() {
    let dir = test_dir("integral-one");
    let path = recording_in(&dir);
    let (_, stderr, ok) = replay_at_max(&path, &["--count", "1", "--integrate"]);
    assert!(ok, "{stderr}");
    let integral = stderr
        .lines()
        .find(|line| line.trim_start().starts_with("Integral: "))
        .unwrap_or_else(|| panic!("no integral: {stderr}"));
    assert!(!integral.contains("s)"), "{integral}");
}

/// A low limit alone counts the crossings below it, and says only those.
#[test]
fn a_low_limit_alone_counts_the_crossings_below_it() {
    let dir = test_dir("alarm-low");
    let path = recording_in(&dir);
    let (_, stderr, ok) = replay_at_max(&path, &["--alarm-low", "-0.1"]);
    assert!(ok, "{stderr}");
    assert!(
        stderr
            .lines()
            .any(|line| line.trim() == "Alarms: 1 below -0.1 V"),
        "{stderr}"
    );
}

/// An alarm idle on another quantity says so when the readings come back
/// to the one its limits are in.
#[test]
fn an_idle_alarm_says_when_it_watches_again() {
    let dir = test_dir("alarm-again");
    let path = recording_of(&dir, &format!("{RECORDING_ACROSS_MODES}200 {DCV_FRAME}\n"));
    let (_, stderr, ok) = replay_at_max(&path, &["--alarm-high", "2"]);
    assert!(ok, "{stderr}");
    assert!(
        stderr.contains("Note: alarm idle: readings in Ω, limits in V"),
        "{stderr}"
    );
    assert_eq!(
        stderr
            .matches("Note: alarm watching readings in V again")
            .count(),
        1,
        "{stderr}"
    );
}

/// A reading only the meter's screen shows is said once, however many come.
#[test]
fn a_screen_only_reading_is_said_once() {
    let dir = test_dir("screen-only");
    let scope = "E2 03 F0 00 00 00 A2 01 F0 00 00 00 00 00 04";
    let path = recording_of(
        &dir,
        &format!(
            "# dmm-replay 1\n# device: cms061\n# recorded: {RECORDED}\n0 {scope}\n100 {scope}\n"
        ),
    );
    let (_, stderr, ok) = replay_at_max(&path, &[]);
    assert!(ok, "{stderr}");
    assert_eq!(
        stderr
            .matches("Note: See the meter's screen for oscilloscope readings")
            .count(),
        1,
        "{stderr}"
    );
}

/// `--marked-only` keeps the readings a marker is on, in the same columns,
/// in CSV, JSON and text alike: a replay's markers on its second and third
/// frame are its two rows.
#[test]
fn marked_only_writes_the_marked_readings_alone() {
    let dir = test_dir("marked-only");
    let path = recording_of(&dir, &marked_recording());
    let (csv, stderr, ok) = read_csv(&path, &["--marked-only"]);
    assert!(ok, "the run failed: {stderr}");
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 4, "comment, header, two rows: {csv}");
    assert!(lines[1].ends_with(",marker,note"), "got {}", lines[1]);
    assert!(
        lines[2].ends_with(",2,\"load on, 2.2 ohm\""),
        "got {}",
        lines[2]
    );
    assert!(lines[3].ends_with(",5,"), "got {}", lines[3]);

    let path = path.to_str().expect("utf-8 path");
    let (json, _, ok) = run(&[
        "read",
        "--replay",
        path,
        "--format",
        "json",
        "--marked-only",
    ]);
    assert!(ok, "the run failed: {json}");
    let numbers: Vec<serde_json::Value> = json
        .lines()
        .skip(1)
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).expect("a JSON line")["marker"].clone()
        })
        .collect();
    assert_eq!(numbers, [2, 5], "got {json}");

    let (text, _, ok) = run(&["read", "--replay", path, "--marked-only"]);
    assert!(ok, "the run failed: {text}");
    assert_eq!(text.lines().count(), 2, "got {text}");
}

/// An alarm's breach marks its reading, so it is a row of a marked-only run
/// too; the summary still counts every reading.
#[test]
fn marked_only_keeps_the_alarms_breaches() {
    let dir = test_dir("marked-only-alarm");
    let path = recording_of(&dir, RECORDING_CROSSING);
    let (csv, stderr, ok) = read_csv(
        &path,
        &["--marked-only", "--alarm-high", "1", "--alarm-low", "-0.1"],
    );
    assert!(ok, "the run failed: {stderr}");
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 4, "comment, header, two breaches: {csv}");
    assert!(
        lines[2].contains(",3,Above high limit 1 V"),
        "got {}",
        lines[2]
    );
    assert!(
        lines[3].contains(",2,\"load on, 2.2 ohm; Below"),
        "got {}",
        lines[3]
    );
    assert!(
        stderr.contains("3 readings"),
        "the summary counts all: {stderr}"
    );
}

/// Nothing marked writes nothing: no header on stdout, a FILE named on the
/// command line left as it was, and no file a bare `-o` would name. The run
/// still ends cleanly and says so.
#[test]
fn marked_only_with_nothing_marked_writes_nothing() {
    let dir = test_dir("marked-only-nothing");
    let path = recording_in(&dir);
    let path = path.to_str().expect("utf-8 path");

    let (stdout, stderr, ok) = run(&["read", "--replay", path, "--format", "csv", "--marked-only"]);
    assert!(ok, "the run failed: {stderr}");
    assert_eq!(stdout, "", "nothing on stdout");
    assert!(
        stderr.contains("No reading was marked, so nothing was written"),
        "got {stderr}"
    );

    let kept = dir.join("kept.csv");
    std::fs::write(&kept, "an earlier run\n").expect("a file to keep");
    let (_, stderr, ok) = run(&[
        "read",
        "--replay",
        path,
        "--marked-only",
        "-o",
        kept.to_str().expect("utf-8 path"),
    ]);
    assert!(ok, "the run failed: {stderr}");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "an earlier run\n");

    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path,
            "--format",
            "csv",
            "--marked-only",
            "-o",
        ],
    );
    assert!(ok, "the run failed: {stderr}");
    let named: Vec<String> = dir
        .read_dir()
        .expect("read the run's directory")
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with("measurements-"))
        .collect();
    assert!(named.is_empty(), "left behind {named:?}");
}

/// A bare `-o` names a marked-only file as the GUI's "Marked readings" entry
/// does: after the readings in it, ending in `-marked`.
#[test]
fn a_bare_output_names_a_marked_only_file() {
    let dir = test_dir("marked-only-name");
    let path = recording_of(&dir, &marked_recording());
    let (_, stderr, ok) = run_in(
        &dir,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--format",
            "csv",
            "--marked-only",
            "-o",
        ],
    );
    assert!(ok, "the run failed: {stderr}");
    let name = format!("{AUTO_NAME_STEM}-DC-V-{}-marked.csv", auto_name_start());
    assert!(
        stderr.contains(&format!("Written to {name}")),
        "got {stderr}"
    );
    let written = std::fs::read_to_string(dir.join(&name)).expect("the named file");
    assert_eq!(written.lines().count(), 4, "comment, header, two rows");
}

/// A bare `-o` in a folder that takes no file is refused before the run, not
/// at the first marked reading, which may be hours in.
#[cfg(unix)]
#[test]
fn a_marked_only_bare_output_needs_a_writable_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = test_dir("marked-only-read-only");
    let path = recording_of(&dir, &marked_recording());
    let closed = dir.join("closed");
    std::fs::create_dir_all(&closed).expect("a folder");
    let mode = |m| {
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(m)).expect("its mode")
    };
    mode(0o555);
    // Root writes anywhere, so there is nothing to refuse.
    if std::fs::write(closed.join("probe"), "").is_ok() {
        return;
    }
    let (_, stderr, ok) = run_in(
        &closed,
        &[
            "read",
            "--replay",
            path.to_str().expect("utf-8 path"),
            "--format",
            "csv",
            "--marked-only",
            "--alarm-high",
            "-1000",
            "-o",
        ],
    );
    mode(0o755);
    assert!(!ok, "the run started: {stderr}");
    assert!(stderr.contains("-marked.csv: "), "got {stderr}");
    assert!(!stderr.contains("Above high limit"), "got {stderr}");
}

/// `--count` counts the readings read, not the rows written: a source with
/// few markers must still end.
#[test]
fn marked_only_counts_the_readings_read() {
    let dir = test_dir("marked-only-count");
    let path = recording_of(&dir, &marked_recording());
    let (csv, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "csv",
        "--marked-only",
        "--count",
        "2",
    ]);
    assert!(ok, "the run failed: {stderr}");
    let rows: Vec<&str> = csv.lines().skip(2).collect();
    assert_eq!(rows.len(), 1, "the second reading's marker only: {csv}");
    assert!(rows[0].contains(",2,"), "got {}", rows[0]);
}

/// An exported JSON file keeps the graph's view, its times counted from the
/// file's first reading. A marked-only copy starts on another reading, so it
/// keeps none rather than a view that lands elsewhere.
#[test]
fn a_marked_only_copy_keeps_no_view() {
    let dir = test_dir("marked-only-view");
    let path = recording_of(&dir, &marked_recording());
    let path = path.to_str().expect("utf-8 path");
    let (json, _, ok) = run(&["read", "--replay", path, "--format", "json"]);
    assert!(ok, "the run failed: {json}");
    let mut lines = json.lines();
    let metadata = lines.next().expect("the metadata line");
    let with_view = metadata
        .strip_suffix("}}")
        .map(|open| format!("{open},\"view\":{{\"window_secs\":5}}}}}}"))
        .expect("a metadata object");
    assert!(with_view.contains("\"view\""), "got {with_view}");
    let export = dir.join("export.json");
    let rest: Vec<&str> = lines.collect();
    std::fs::write(&export, format!("{with_view}\n{}\n", rest.join("\n"))).expect("the export");
    let export = export.to_str().expect("utf-8 path");

    let (full, stderr, ok) = run(&["read", "--import", export, "--format", "json"]);
    assert!(ok, "the run failed: {stderr}");
    assert!(
        full.lines().next().unwrap().contains("\"view\""),
        "got {full}"
    );
    let (marked, stderr, ok) = run(&[
        "read",
        "--import",
        export,
        "--format",
        "json",
        "--marked-only",
    ]);
    assert!(ok, "the run failed: {stderr}");
    assert!(
        !marked.lines().next().unwrap().contains("\"view\""),
        "got {marked}"
    );
    assert_eq!(marked.lines().count(), 3, "metadata, two rows: {marked}");
}

/// A replay copies every frame, and a meter or the mock marks nothing
/// without an alarm: both are refused before anything opens.
#[test]
fn marked_only_is_refused_where_it_could_write_nothing_useful() {
    let dir = test_dir("marked-only-refused");
    let path = recording_of(&dir, &marked_recording());
    let (_, stderr, ok) = run(&[
        "read",
        "--replay",
        path.to_str().expect("utf-8 path"),
        "--format",
        "replay",
        "--marked-only",
    ]);
    assert!(!ok, "a marked-only replay ran");
    assert!(stderr.contains("a replay copies them all"), "got {stderr}");

    // A marker on a frame the interval skips would land on another reading.
    for source in ["--replay", "--import"] {
        let (_, stderr, ok) = run(&[
            "read",
            source,
            path.to_str().expect("utf-8 path"),
            "--marked-only",
            "--interval-ms",
            "1000",
        ]);
        assert!(!ok, "a thinned marked-only {source} ran");
        assert!(stderr.contains("can skip a marked reading"), "got {stderr}");
    }

    let (_, stderr, ok) = run(&["--device", "mock", "read", "--marked-only", "--count", "1"]);
    assert!(!ok, "a mock run with nothing to mark ran");
    assert!(
        stderr.contains("--marked-only needs readings"),
        "got {stderr}"
    );
    let (_, stderr, ok) = run(&[
        "--device",
        "mock",
        "read",
        "--marked-only",
        "--count",
        "1",
        "--alarm-high",
        "1000",
    ]);
    assert!(ok, "an alarm can mark: {stderr}");
    let (_, stderr, ok) = run(&[
        "--device",
        "mock",
        "read",
        "--marked-only",
        "--count",
        "1",
        "--interval-ms",
        "10",
        "--alarm-high",
        "1000",
    ]);
    assert!(ok, "an alarm marks the readings kept: {stderr}");
}
