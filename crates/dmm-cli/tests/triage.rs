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
