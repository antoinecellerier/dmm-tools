//! The mock reaches every command through the same dispatch arm as a real
//! meter.
//!
//! `read`, `get`, `set` and `command` used to have a second set of arms in
//! `main`, guarded on `!requires_hardware`, that called the same functions
//! with different arguments. Those functions each pick the mock transport
//! themselves, so the arms were removed — and only a run of the binary
//! covers the dispatch, which no unit test can reach.

mod common;

use common::{dmm_cli, p, test_dir};
use std::time::Instant;

fn run(args: &[&str]) -> (String, String) {
    let out = dmm_cli().args(args).output().expect("run dmm-cli");
    (
        String::from_utf8(out.stdout).expect("utf-8 stdout"),
        String::from_utf8(out.stderr).expect("utf-8 stderr"),
    )
}

#[test]
fn read_prints_one_line_per_sample_and_a_summary() {
    let (stdout, stderr) = run(&["--device", "mock", "read", "--count", "2"]);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "one line per reading: {stdout}");
    for line in &lines {
        assert!(line.ends_with(" V [AUTO]"), "got {line}");
    }
    assert!(stderr.contains("2 readings | Min:"), "got {stderr}");
}

/// `--mock-mode` reaching the mock is the part the removed arms carried: the
/// surviving arm used to pass `None` here.
#[test]
fn read_honours_mock_mode() {
    let (stdout, _) = run(&[
        "--device",
        "mock",
        "read",
        "--mock-mode",
        "ohm",
        "--count",
        "1",
        "--format",
        "json",
    ]);
    let mut lines = stdout.lines();
    let header: serde_json::Value =
        serde_json::from_str(lines.next().expect("metadata line")).expect("metadata json");
    assert!(header["_metadata"]["device"].is_string(), "got {header}");
    let reading: serde_json::Value =
        serde_json::from_str(lines.next().expect("reading line")).expect("reading json");
    assert_eq!(reading["mode"], "\u{3a9}");
    assert_eq!(reading["unit"], "k\u{3a9}");
}

/// The GUI's Mock mode row writes `mock_mode` to the settings file both
/// binaries read; a run without `--mock-mode` pins the mock to it, and the
/// flag still wins. Linux only: `XDG_CONFIG_HOME` moves the file there, and
/// nothing moves it on Windows.
#[cfg(target_os = "linux")]
#[test]
fn read_follows_the_saved_mock_mode() {
    let config = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("dmm-cli-saved-mock-mode");
    let run_with = |saved_mode: &str, args: &[&str]| {
        std::fs::create_dir_all(config.join("dmm-tools")).expect("config dir");
        std::fs::write(
            config.join("dmm-tools/settings.json"),
            format!(r#"{{"device_family": "mock", "mock_mode": "{saved_mode}"}}"#),
        )
        .expect("settings file");
        let out = dmm_cli()
            .env("XDG_CONFIG_HOME", &config)
            .args(["read", "--count", "1", "--format", "csv"])
            .args(args)
            .output()
            .expect("run dmm-cli");
        (
            String::from_utf8(out.stdout).expect("utf-8 stdout"),
            String::from_utf8(out.stderr).expect("utf-8 stderr"),
        )
    };
    let (csv, _) = run_with("ohm", &[]);
    assert!(csv.contains(",k\u{3a9},"), "pinned to ohm: {csv}");
    let (csv, _) = run_with("ohm", &["--mock-mode", "acv"]);
    assert!(csv.contains("AC V,"), "the flag wins: {csv}");
    let (csv, stderr) = run_with("nonsense", &[]);
    assert!(csv.lines().count() == 3, "still reads, cycling: {csv}");
    assert!(
        stderr.contains("Warning: The settings file's mock_mode \"nonsense\" is not a mock mode"),
        "got {stderr}"
    );
    let replay = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/replays/dcv-steps.replay"
    );
    let (_, stderr) = run_with(
        "nonsense",
        &["--replay", replay, "--mock-clock-scale", "max"],
    );
    assert!(
        !stderr.contains("mock_mode"),
        "a replay opens no mock: {stderr}"
    );
}

/// The mock answers instantly, so the read loop floors a `0` interval at
/// 100 ms; without it `--count` would spin as fast as the CPU allows.
#[test]
fn read_paces_the_mock_at_the_interval_floor() {
    let started = Instant::now();
    run(&["--device", "mock", "read", "--count", "5"]);
    assert!(
        started.elapsed().as_millis() >= 300,
        "five samples returned in {:?}",
        started.elapsed()
    );
}

#[test]
fn get_and_set_honour_mock_mode() {
    let (listing, _) = run(&["--device", "mock", "get", "range", "--mock-mode", "ohm"]);
    assert!(listing.contains("k\u{3a9}"), "got {listing}");

    let (switched, _) = run(&[
        "--device",
        "mock",
        "set",
        "range",
        "22kohm",
        "--mock-mode",
        "ohm",
    ]);
    assert!(switched.contains("22k\u{3a9}"), "got {switched}");
}

#[test]
fn command_sends_to_the_mock() {
    let (stdout, _) = run(&["--device", "mock", "command", "hold"]);
    assert_eq!(stdout.trim(), "Sent hold");
}

/// `auto` is a `--device` value like any other, and the one the registry does
/// not carry: it has to reach the open path rather than be rejected as an
/// unknown device.
///
/// Pinned to an adapter that cannot exist so the run stays hermetic — without
/// it, a machine with a meter plugged in would have that meter probed by the
/// test suite.
#[test]
fn auto_is_a_device_value_and_reaches_the_usb_cable() {
    let (_, stderr) = run(&["--device", "auto", "--adapter", "no-such-adapter", "info"]);
    assert!(
        !stderr.contains("no such device"),
        "auto was rejected before anything was opened: {stderr}"
    );
    assert!(stderr.contains("adapter not found"), "got {stderr}");
}

/// A typed `--device` that names no meter is refused as clap refuses a
/// value, pointing at the list, before anything opens.
#[test]
fn an_unknown_device_points_at_the_list() {
    let out = dmm_cli()
        .args(["--device", "ut62", "info"])
        .output()
        .expect("run dmm-cli");
    let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
    assert!(
        stderr.starts_with(
            "error: invalid value 'ut62' for '--device <DEVICE>': no such device; --help lists them"
        ),
        "{stderr}"
    );
    assert_eq!(out.status.code(), Some(2));
}

/// A saved device id this build doesn't know is detected over, said where
/// a meter is opened, naming the id and the file; a command that opens
/// none, or a replay that names its own, runs as if it weren't there.
#[cfg(target_os = "linux")]
#[test]
fn an_unknown_saved_device_is_detected_instead() {
    let config = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("dmm-cli-saved-unknown");
    std::fs::create_dir_all(config.join("dmm-tools")).expect("config dir");
    std::fs::write(
        config.join("dmm-tools/settings.json"),
        r#"{"device_family": "ut62"}"#,
    )
    .expect("settings file");
    let run_with = |args: &[&str]| {
        let out = dmm_cli()
            .env("XDG_CONFIG_HOME", &config)
            .args(args)
            .output()
            .expect("run dmm-cli");
        let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
        (out.status.code(), stderr)
    };
    // An adapter that isn't there: the open fails without probing a meter
    // this machine may have plugged in, after the warning.
    let (_, stderr) = run_with(&["--no-bluetooth", "--adapter", "no-such-adapter", "info"]);
    let file = config.join("dmm-tools/settings.json");
    assert!(
        stderr.starts_with(&format!(
            "Warning: The settings file {} names the device \"ut62\", which this version \
             doesn't know, so the meter is detected instead. To name the meter, pass \
             --device or run 'dmm-cli config set device_family <id>' ('dmm-cli --help' lists \
             the ids).\n",
            file.display()
        )),
        "{stderr}"
    );

    let (code, stderr) = run_with(&["completions", "bash"]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    let (_, stderr) = run_with(&["--no-bluetooth", "list"]);
    assert!(!stderr.contains("ut62"), "{stderr}");
    let replay = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/replays/dcv-steps.replay"
    );
    let (code, stderr) = run_with(&["read", "--replay", replay, "--mock-clock-scale", "max"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stderr.contains("ut62"), "{stderr}");
    // Typed, the same id is refused.
    let (code, _) = run_with(&["--device", "ut62", "completions", "bash"]);
    assert_eq!(code, Some(2));
}

/// The mock-only flags need the mock as the run's device, typed or saved:
/// under Auto-detect, nothing implies it, and they are refused before any
/// cable is opened, against the flag given.
#[test]
fn a_mock_only_flag_needs_the_mock() {
    for (args, flag) in [
        (
            &["read", "--mock-mode", "dcv"][..],
            "'--mock-mode <MOCK_MODE>'",
        ),
        (
            &["get", "mode", "--mock-mode", "dcv"][..],
            "'--mock-mode <MOCK_MODE>'",
        ),
        (
            &["read", "--mock-clock-preseed", "5"][..],
            "'--mock-clock-preseed <MOCK_CLOCK_PRESEED>'",
        ),
        (
            &["read", "--mock-clock-scale", "2"][..],
            "'--mock-clock-scale <MOCK_CLOCK_SCALE>'",
        ),
        (
            &["set", "hold", "on", "--mock-mode", "dcv"][..],
            "'--mock-mode <MOCK_MODE>'",
        ),
    ] {
        let out = dmm_cli()
            .args(["--lang", "en", "--no-bluetooth"])
            .args(args)
            .output()
            .expect("run dmm-cli");
        let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
        assert!(stderr.starts_with("error: invalid value"), "{stderr}");
        assert!(stderr.contains(flag), "{stderr}");
        assert!(stderr.contains("only appl"), "{stderr}");
        assert_eq!(out.status.code(), Some(2), "{stderr}");
    }
}

/// A command name the meter doesn't have is answered with the ones it
/// takes, on the error line.
#[test]
fn a_mistyped_command_lists_the_meters_commands() {
    let (_, stderr) = run(&["--lang", "en", "--device", "mock", "command", "hlod"]);
    assert!(
        stderr.contains("has no 'hlod' command; it takes hold, "),
        "{stderr}"
    );
}

/// Naming the mock still picks it, rather than probing for a meter: the
/// dispatch every command goes through now resolves `auto` too.
#[test]
fn a_named_device_is_not_detected() {
    let (stdout, stderr) = run(&["--device", "mock", "command", "hold"]);
    assert_eq!(stdout.trim(), "Sent hold");
    assert!(!stderr.contains("Detected"), "got {stderr}");
    assert!(!stderr.contains("Auto-detecting"), "got {stderr}");
}

/// The ZT-5B mock opens as itself: its own keys, its AUTO word, and a
/// refusal the ZOTEK driver makes rather than the UT61E+ mock's.
#[test]
fn the_zt5b_mock_opens_as_its_own_device() {
    let (stdout, _) = run(&["--device", "mock-zt5b", "read", "--count", "1"]);
    assert_eq!(stdout.trim(), "Auto", "got {stdout}");
    let (stdout, _) = run(&["--device", "mock-zt5b", "command", "ncv"]);
    assert_eq!(stdout.trim(), "Sent ncv");
    let (_, stderr) = run(&["--device", "mock-zt5b", "command", "zero"]);
    assert!(
        stderr.contains("ZERO works in capacitance only"),
        "got {stderr}"
    );
}

/// Piped into a reader that goes away, as `head` does once it has its lines,
/// an endless run ends as Ctrl+C ends it: with the summary and success,
/// not "Broken pipe".
#[test]
fn read_ends_with_its_summary_when_the_pipe_closes() {
    let mut child = dmm_cli()
        .args([
            "--device",
            "mock",
            "read",
            "--count",
            "0",
            "--interval-ms",
            "10",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run dmm-cli");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("the run ends");
    let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
    assert!(out.status.success(), "{:?}: {stderr}", out.status);
    assert!(stderr.contains("| Min:"), "got {stderr}");
}

/// `command` with no action lists the meter's commands on stdout, and says
/// on stderr when it has none; neither opens the meter.
#[test]
fn a_bare_command_lists_the_meters_commands() {
    let (stdout, stderr, ok) = common::run(&["--device", "mock", "command"]);
    assert!(ok, "{stderr}");
    assert!(
        stdout.starts_with("Available commands for Mock UT61E+:\n"),
        "{stdout}"
    );
    assert!(stdout.lines().any(|line| line == "  hold"), "{stdout}");

    let (stdout, stderr, ok) = common::run(&["--device", "ut8803", "command"]);
    assert!(ok, "{stderr}");
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "Note: No remote commands implemented yet for UNI-T UT8803.\n"
    );
}

/// `info` and `debug` read a real meter's link, which a simulated one has
/// none of: refused, naming the device, with a failing exit.
#[test]
fn info_and_debug_need_real_hardware() {
    for (device, command) in [
        ("mock", &["info"][..]),
        ("mock-zt5b", &["debug", "--count", "1"]),
    ] {
        let out = dmm_cli()
            .args(["--device", device])
            .args(command)
            .output()
            .expect("run dmm-cli");
        let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        assert_eq!(
            stderr,
            format!(
                "Error: This command requires real hardware (not supported with --device {device}).\n"
            )
        );
    }
}

/// `capture` lists its steps, or writes them out to translate, without
/// opening the meter; each answers as asked, not the other.
#[test]
fn capture_lists_and_exports_its_steps_without_a_meter() {
    let (stdout, stderr, ok) = common::run(&["--device", "ut61eplus", "capture", "--list-steps"]);
    assert!(ok, "{stderr}");
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with("Available capture steps for UNI-T UT61E+\n"),
        "{stderr}"
    );
    assert!(stderr.contains(" dcv "), "{stderr}");

    let (stdout, stderr, ok) = common::run(&[
        "--device",
        "ut61eplus",
        "capture",
        "--list-steps",
        "--format",
        "md",
    ]);
    assert!(ok, "{stderr}");
    assert!(stdout.contains("- [x] `dcv` — "), "{stdout}");

    let dir = test_dir("capture-export");
    let path = dir.join("steps.ftl");
    let (_, stderr, ok) = common::run(&[
        "--device",
        "ut61eplus",
        "capture",
        "--export-instructions",
        p(&path),
    ]);
    assert!(ok, "{stderr}");
    assert!(stderr.starts_with("Wrote "), "{stderr}");
    let written = std::fs::read_to_string(&path).expect("the instructions are written");
    assert!(
        written.starts_with("### Capture step instructions for UNI-T UT61E+"),
        "{written}"
    );
}
