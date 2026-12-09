//! `dmm-cli triage` as a user runs it: what reaches the terminal.

mod common;

use common::{p, run, test_dir};

/// A report is a file someone else wrote, so the text it carries reaches
/// the terminal as text: an escape that would clear the screen or set the
/// clipboard is shown, not sent.
#[test]
fn a_report_cannot_send_terminal_escapes() {
    let dir = test_dir("triage-escapes");
    let path = dir.join("escapes.yaml");
    std::fs::write(
        &path,
        "date: x\ntool_version: 0.9.0\ndevice_name: UT61E+\nsupported: true\n\
         steps:\n- id: dcv\n  instruction: ''\n  status: error\n  \
         error: \"\\e[2J\\e]52;c;ZWNobw==\\a\"\n",
    )
    .expect("report");
    let (stdout, stderr, ok) = run(&["--device", "ut61eplus", "triage", p(&path)]);
    assert!(ok, "{stderr}");
    assert!(!stdout.contains(['\u{1b}', '\u{7}']), "{stdout}");
    assert!(
        stdout.contains(r"[error] dcv: \u{1b}[2J\u{1b}]52;c;ZWNobw==\u{7}"),
        "{stdout}"
    );
}

/// The whole output a maintainer reads, timeline and fixtures included,
/// with a device address in the report masked before it is printed.
#[test]
fn a_full_triage_masks_addresses_and_prints_every_section() {
    let dir = test_dir("triage-full");
    let path = dir.join("report.yaml");
    std::fs::write(
        &path,
        "date: x\ntool_version: 0.9.0\ndevice_name: UT61E+\nsupported: true\n\
         transport_name: BLE\ndetection:\n  outcome: skipped\n  power_cycled: false\n\
         steps:\n- id: dcv\n  instruction: Set DC V\n  status: error\n  \
         error: lost the link to 12:34:56:78:9A:BC\n",
    )
    .expect("report");
    let (stdout, stderr, ok) = run(&[
        "--device",
        "ut61eplus",
        "triage",
        p(&path),
        "--timeline",
        "--fixtures",
    ]);
    assert!(ok, "{stderr}");
    assert!(!stdout.contains("12:34:56"), "{stdout}");
    assert!(
        stdout.contains("[error] dcv: lost the link to XX:XX:XX:XX:XX:XX"),
        "{stdout}"
    );
    assert!(stdout.contains("\nDetection: skipped\n"), "{stdout}");
    assert!(
        stdout.contains("\nTimeline\n  dcv\n    no frames\n"),
        "{stdout}"
    );
    assert!(stdout.contains("\nFixtures\n"), "{stdout}");
}
