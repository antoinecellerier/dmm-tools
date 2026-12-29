//! The report file: its YAML, where a run writes it, and how a run
//! resumes, overwrites or starts one.

use super::{CaptureReport, FrameDir, FrameRecord, StepStatus};
use crate::capture::input::Input;
use dmm_shared::tr;
use serde::Serialize;

/// Bytes as a report writes them: "02 30 20".
pub(in crate::capture) fn hex_string(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// "02 30 20" back to the payload it was written from.
pub(in crate::capture) fn hex_bytes(hex: &str) -> Option<Vec<u8>> {
    hex.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).ok())
        .collect()
}

pub(crate) fn save_report(report: &CaptureReport, path: &str) -> Result<(), crate::l10n::Failure> {
    let mut report = report.clone();
    redact_report(&mut report);
    let yaml = to_yaml(&report)?;
    // Atomic write (.tmp + fsync + rename), so a crash mid-write doesn't
    // corrupt the existing report.
    dmm_shared::write_atomic(std::path::Path::new(path), yaml.as_bytes())?;
    Ok(())
}

/// What stands in for a hardware address.
const ADDRESS_MASK: &str = "XX:XX:XX:XX:XX:XX";

/// `text` with every device identifier masked: a run of hex digits, `:`
/// and `-` holding four or more separators and twelve or more digits
/// (`AA:BB:CC:DD:EE:FF`, Windows' dashes, the two addresses a Windows
/// Bluetooth device id joins, a macOS peripheral UUID), or twelve hex
/// digits alone with a letter among them (an address written as one
/// number; twelve plain digits are likelier a reading). A Bluetooth
/// meter's address is in the transport's info text and can turn up in any
/// error text, and a report and triage output are pasted into issues.
/// Frame hex is space-separated and times and dates have fewer
/// separators, so neither is caught.
pub(in crate::capture) fn scrub_addresses(text: &str) -> String {
    let in_run = |c: &u8| c.is_ascii_hexdigit() || *c == b':' || *c == b'-';
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        if !in_run(&b[i]) {
            i += 1;
            continue;
        }
        let end = i + b[i..].iter().take_while(|c| in_run(c)).count();
        let run = &b[i..end];
        let separators = run.iter().filter(|c| !c.is_ascii_hexdigit()).count();
        let digits = run.len() - separators;
        let bare_address = separators == 0
            && digits == 12
            && run
                .iter()
                .any(|c| c.is_ascii_hexdigit() && !c.is_ascii_digit());
        if (separators >= 4 && digits >= 12) || bare_address {
            // ASCII both ends, so these are character boundaries.
            out.push_str(&text[copied..i]);
            out.push_str(ADDRESS_MASK);
            copied = end;
        }
        i = end;
    }
    out.push_str(&text[copied..]);
    out
}

/// Let the meter's protocol scrub identifying data (a serial number) from
/// captured wire frames before a report reaches disk.
fn redact_report(report: &mut CaptureReport) {
    // The Bluetooth address in the transport's info text and the error
    // messages identifies the meter as stably as a serial does, and needs
    // no protocol to find.
    report.transport_info = report.transport_info.as_deref().map(scrub_addresses);
    if let Some(error) = &mut report.no_response_error {
        *error = scrub_addresses(error);
    }
    if let Some(check) = &mut report.detection {
        for error in check.error.iter_mut().chain(&mut check.failed_opens) {
            *error = scrub_addresses(error);
        }
    }
    let Some(device) = report
        .device_id
        .as_deref()
        .and_then(dmm_lib::protocol::registry::find_device)
    else {
        return;
    };
    let protocol = (device.new_protocol)();
    // A reply can arrive over several notifications. The recorder joins
    // neighbouring ones (`RX_COALESCE_GAP_MS`), but a slower link splits one
    // reply over consecutive Rx frames, and a redaction reading one frame
    // alone would miss a serial across the boundary. Consecutive received
    // frames form a run, ended by a sent or link-set-up frame; an exchange's
    // probe is sent within the frame list it belongs to, so a run stays in
    // one. The protocol scrubs the run whole.
    let mut scrub = |bytes: &[u8]| protocol.redact_capture_frame(bytes);
    let mut run = RxRun::default();
    redact_frames(&mut report.init_frames, &mut run, &mut scrub);
    if let Some(check) = &mut report.detection {
        redact_frames(&mut check.frames, &mut run, &mut scrub);
    }
    for step in &mut report.steps {
        redact_frames(&mut step.frames, &mut run, &mut scrub);
    }
}

/// Received frames since the last sent or link-set-up frame.
#[derive(Default)]
struct RxRun {
    records: Vec<FrameRecord>,
    bytes: Vec<u8>,
}

fn redact_frames(
    frames: &mut Vec<FrameRecord>,
    run: &mut RxRun,
    scrub: &mut dyn FnMut(&[u8]) -> Vec<u8>,
) {
    let mut out = Vec::with_capacity(frames.len());
    for frame in frames.drain(..) {
        let bytes = match frame.dir {
            FrameDir::Rx => hex_bytes(&frame.hex),
            FrameDir::Tx => None,
        };
        // An empty hex decodes to no bytes: link set-up, not a reply.
        match bytes {
            Some(bytes) if !bytes.is_empty() => {
                run.records.push(frame);
                run.bytes.extend(bytes);
            }
            _ => {
                flush_run(run, &mut out, scrub);
                out.push(frame);
            }
        }
    }
    flush_run(run, &mut out, scrub);
    *frames = out;
}

/// Scrub `run` whole: a serial can span the frames it was received in. A
/// run that scrubs to itself keeps its records, so a report only changes
/// shape where a serial was; one that changed collapses to a single frame
/// at its first time, which no reader of a report needs to follow.
fn flush_run(run: &mut RxRun, out: &mut Vec<FrameRecord>, scrub: &mut dyn FnMut(&[u8]) -> Vec<u8>) {
    let run = std::mem::take(run);
    let Some(first) = run.records.first() else {
        return;
    };
    let scrubbed = scrub(&run.bytes);
    if scrubbed == run.bytes {
        out.extend(run.records);
    } else {
        out.push(FrameRecord {
            at_ms: first.at_ms,
            dir: FrameDir::Rx,
            hex: hex_string(&scrubbed),
            feature: first.feature,
            baud: first.baud,
        });
    }
}

/// `value` as the YAML a report or plan file holds.
///
/// Every string stays on one line: frame hex runs to thousands of
/// characters and is grepped, so no folding into `>` blocks. Strings a
/// YAML 1.1 reader would type otherwise (`'on'`, a date) are quoted, so
/// older builds and other tools read them back as strings.
pub(crate) fn to_yaml<T: Serialize>(value: &T) -> Result<String, serde_saphyr::SerializeError> {
    serde_saphyr::to_string_with_options(
        value,
        serde_saphyr::ser_options! { prefer_block_scalars: false },
    )
}

/// A report or plan file's YAML as `T`.
///
/// Errors stay one line without the source snippet: they follow a file
/// name, and a quoted report line can carry a meter's Bluetooth address.
///
/// No cap on how much the file holds: a long run's report passes the
/// parser's default node count, and limits that grow with the file's
/// length guard nothing once it is in memory. The depth and alias limits,
/// which bound the work a small hostile file can cause, stay.
pub(crate) fn from_yaml<T: serde::de::DeserializeOwned>(
    yaml: &str,
) -> Result<T, serde_saphyr::Error> {
    serde_saphyr::from_str_with_options(
        yaml,
        serde_saphyr::options! {
            with_snippet: false,
            budget: serde_saphyr::budget! {
                max_events: usize::MAX,
                max_nodes: usize::MAX,
                max_total_scalar_bytes: usize::MAX,
            },
        },
    )
}

/// A name reduced to what a file name can safely carry.
fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// The plan file's name without its directory or extension.
fn plan_stem(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "plan".to_string())
}

/// Where the run's report goes: named after the registry id the run was
/// started for, as the no-response report already is. The meter's own name
/// would be "unknown" for every family that answers no name query, so a
/// UT804, a UT171 and a UT181A all wrote `capture-unknown.yaml`.
pub(in crate::capture) fn capture_path(
    output_override: Option<String>,
    device_id: &str,
    plan_path: Option<&str>,
) -> String {
    output_override.unwrap_or_else(|| match plan_path {
        // A plan run covers a handful of steps nobody else asked for, so it
        // gets its own file rather than resuming into the full report.
        Some(plan) => format!(
            "capture-{}-{}.yaml",
            slug(device_id),
            slug(&plan_stem(plan))
        ),
        None => format!("capture-{}.yaml", slug(device_id)),
    })
}

/// Determine the output path and load an existing report (with resume/overwrite prompt)
/// or create a fresh one. Returns `None` if the user chose to abort.
pub(in crate::capture) fn load_or_create_report(
    output_override: Option<String>,
    device_id: &str,
    plan_path: Option<&str>,
    input: &Input,
) -> Result<Option<(CaptureReport, String)>, crate::l10n::Failure> {
    let output_path = capture_path(output_override, device_id, plan_path);
    let l = crate::l10n::get();

    // Only a missing file starts a fresh report: the first save replaces
    // whatever is at the path, so a file that can't be read must not count
    // as none. One that isn't UTF-8 (an editor re-saved it as UTF-16, say)
    // is as unreadable as bad YAML and gets the same prompt.
    let parsed = match std::fs::read_to_string(&output_path) {
        Ok(contents) => Some(from_yaml::<CaptureReport>(&contents).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => Some(None),
        Err(e) => {
            return Err(crate::output::at_path(std::path::Path::new(&output_path), e).into());
        }
    };
    let report = match parsed {
        None => CaptureReport::default(),
        Some(Some(mut r)) => {
            for step in &mut r.steps {
                step.normalize_legacy();
            }
            let captured = r
                .steps
                .iter()
                .filter(|s| s.status == StepStatus::Captured)
                .count();
            let skipped = r
                .steps
                .iter()
                .filter(|s| s.status == StepStatus::Skipped)
                .count();
            eprintln!(
                "{}",
                tr!(
                    l,
                    "capture-found-existing",
                    path = &output_path,
                    captured = captured,
                    skipped = skipped,
                )
            );
            let ch = input.key(&format!(
                "{} ",
                tr!(
                    l,
                    "capture-resume-prompt",
                    resume = "r",
                    fresh = "n",
                    abort = "q",
                )
            ))?;
            if ch == 'q' || ch == 'Q' {
                eprintln!("{}", tr!(l, "capture-aborted"));
                return Ok(None);
            }
            if ch == 'n' || ch == 'N' {
                let confirm = input.key(&format!(
                    "{} ",
                    tr!(l, "capture-overwrite-confirm", yes = "y", no = "n")
                ))?;
                if confirm != 'y' && confirm != 'Y' {
                    eprintln!("{}", tr!(l, "capture-aborted"));
                    return Ok(None);
                }
                CaptureReport::default()
            } else if ch == 'r' || ch == 'R' {
                eprintln!("{}\n", tr!(l, "capture-resuming"));
                r
            } else {
                eprintln!("{}", tr!(l, "capture-aborted"));
                return Ok(None);
            }
        }
        Some(None) => {
            eprintln!("{}", tr!(l, "capture-unreadable", path = &output_path));
            let ch = input.key(&format!(
                "{} ",
                tr!(l, "capture-overwrite-unreadable", yes = "y")
            ))?;
            if ch != 'y' && ch != 'Y' {
                eprintln!("{}", tr!(l, "capture-aborted"));
                return Ok(None);
            }
            CaptureReport::default()
        }
    };

    Ok(Some((report, output_path)))
}

/// Where the report of a meter that never answered goes: beside the path the
/// run would have written, so `-o` still picks the directory, under its own
/// name so a report in progress is never replaced by an empty one.
pub(in crate::capture) fn no_response_path(
    output_override: Option<&str>,
    device_id: &str,
) -> std::path::PathBuf {
    let path = std::path::PathBuf::from(
        output_override
            .map(str::to_string)
            .unwrap_or_else(|| format!("capture-{}.yaml", slug(device_id))),
    );
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-no-response.yaml"))
}

/// The version a report section was written by, with the commit.
pub(in crate::capture) fn tool_version() -> String {
    format!("{} ({})", env!("CARGO_PKG_VERSION"), env!("GIT_HASH"))
}

/// The operating system and processor this build runs on, as Rust names
/// them: nothing of the machine's own (no host or user name).
fn platform() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Populate report metadata (date, version, platform, device info).
pub(in crate::capture) fn populate_report_metadata(
    report: &mut CaptureReport,
    dmm: &mut crate::open::BoxedDmm,
    device_name: String,
    supported: bool,
) {
    report.date = dmm_shared::wall_time::rfc3339(std::time::SystemTime::now());
    report.tool_version = tool_version();
    report.platform = Some(platform());
    report.device_name = device_name;
    report.transport_name = Some(dmm.transport().transport_name().to_string());
    // A report is one meter's: a run whose link has nothing to say, or
    // whose query failed, keeps what an earlier session of it wrote.
    match dmm.transport().transport_info() {
        // One line in the report, as it has always been.
        Ok(Some(info)) => report.transport_info = Some(info.replace('\n', "; ")),
        Ok(None) => {}
        Err(e) => log::debug!("capture: no transport info for the report: {e}"),
    }
    // The bytes are the meter's, and a report is one meter's: a run whose
    // link reads none keeps what an earlier session of it wrote.
    if let Some(info) = dmm.transport().info_characteristic() {
        report.device_information = Some(hex_string(info));
    }
    report.supported = supported;
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::report::{ConfirmedBy, StepResult};

    /// The families that answer no name query — UT803/UT804, UT171, UT181A —
    /// all reported themselves as "unknown", so every one of their runs wrote
    /// `capture-unknown.yaml` and resumed into the last meter's report.
    #[test]
    fn the_report_is_named_after_the_device_the_run_was_started_for() {
        assert_eq!(capture_path(None, "ut804", None), "capture-ut804.yaml");
        assert_eq!(
            capture_path(None, "ut804", Some("plans/hz-walk.yaml")),
            "capture-ut804-hz-walk.yaml"
        );
        assert_eq!(
            capture_path(Some("runs/bench.yaml".to_string()), "ut804", None),
            "runs/bench.yaml"
        );
    }

    /// Every field set to something other than its default, so one that
    /// is not saved, or not read back, shows.
    #[test]
    fn save_and_load_report_file() {
        use super::super::{FrameDir, FrameRecord, StepResult};

        let report = CaptureReport {
            date: "2026-01-01".to_string(),
            tool_version: "test".to_string(),
            device_name: "UT61E+".to_string(),
            transport_name: None,
            transport_info: None,
            device_information: Some("3D 00 01 04 00 00".to_string()),
            supported: true,
            steps: vec![StepResult {
                frames: vec![FrameRecord {
                    at_ms: 120,
                    dir: FrameDir::Rx,
                    hex: "AB CD 03".to_string(),
                    feature: false,
                    baud: None,
                }],
                ..StepResult::new("dcv", "Set meter to DC V", StepStatus::Timeout)
            }],
            ..CaptureReport::default()
        };

        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join("capture.yaml")
            .to_string_lossy()
            .to_string();

        save_report(&report, &path).unwrap();

        let contents = std::fs::read_to_string(&path).unwrap();
        let parsed: CaptureReport = from_yaml(&contents).unwrap();
        assert_eq!(parsed.date, "2026-01-01");
        assert_eq!(parsed.tool_version, "test");
        assert_eq!(parsed.device_name, "UT61E+");
        assert_eq!(
            parsed.device_information.as_deref(),
            Some("3D 00 01 04 00 00")
        );
        assert!(parsed.supported);
        assert_eq!(parsed.steps.len(), 1);
        assert_eq!(parsed.steps[0].id, "dcv");
        assert_eq!(parsed.steps[0].status, StepStatus::Timeout);
        assert_eq!(parsed.steps[0].frames.len(), 1);
        assert_eq!(parsed.steps[0].frames[0].at_ms, 120);
        assert_eq!(parsed.steps[0].frames[0].hex, "AB CD 03");
        // What was read back saves as the same file.
        assert_eq!(to_yaml(&parsed).unwrap(), contents);
    }

    /// The DM40's serial in an IDN reply does not survive into the report's
    /// raw frame.
    #[test]
    fn an_opendm40_report_redacts_the_meter_serial_from_its_idn_frame() {
        use super::super::{FrameDir, FrameRecord};
        let serial = "0123456789ABCDEF01234567";
        let report = CaptureReport {
            device_id: Some("opendm40".to_string()),
            transport_info: Some("USBTMC".to_string()),
            init_frames: vec![FrameRecord {
                at_ms: 1,
                dir: FrameDir::Rx,
                hex: hex_string(format!("Alientek,DM40C,{serial},opendm40 0.4.1\n").as_bytes()),
                feature: false,
                baud: None,
            }],
            steps: vec![StepResult::new(
                "dcv",
                "Set meter to DC V",
                StepStatus::Timeout,
            )],
            ..CaptureReport::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.yaml");
        let path = path.to_string_lossy().to_string();
        save_report(&report, &path).unwrap();
        let yaml = std::fs::read_to_string(&path).unwrap();
        assert!(!yaml.contains(serial), "{yaml}");
        let parsed: CaptureReport = from_yaml(&yaml).unwrap();
        assert_eq!(
            parsed.init_frames[0].hex,
            hex_string(b"Alientek,DM40C,0,opendm40 0.4.1\n")
        );
    }

    /// A reply the recorder did not join — notifications slower than the
    /// coalescing gap — arrives as several Rx frames, and the serial it
    /// carries spans them: the run is redacted together.
    #[test]
    fn an_opendm40_serial_split_over_frames_is_redacted() {
        use super::super::{FrameDir, FrameRecord};
        let serial = "0123456789ABCDEF01234567";
        let idn: Vec<u8> = format!("Alientek,DM40C,{serial},opendm40 0.4.1\n").into_bytes();
        let report = CaptureReport {
            device_id: Some("opendm40".to_string()),
            transport_info: Some("USBTMC".to_string()),
            init_frames: idn
                .chunks(20)
                .enumerate()
                .map(|(i, chunk)| FrameRecord {
                    at_ms: 60 * i as u64,
                    dir: FrameDir::Rx,
                    hex: hex_string(chunk),
                    feature: false,
                    baud: None,
                })
                .collect(),
            steps: vec![StepResult::new(
                "dcv",
                "Set meter to DC V",
                StepStatus::Timeout,
            )],
            ..CaptureReport::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.yaml");
        let path = path.to_string_lossy().to_string();
        save_report(&report, &path).unwrap();
        let yaml = std::fs::read_to_string(&path).unwrap();
        assert!(!yaml.contains(serial), "{yaml}");
        let parsed: CaptureReport = from_yaml(&yaml).unwrap();
        assert_eq!(parsed.init_frames.len(), 1);
        assert_eq!(
            parsed.init_frames[0].hex,
            hex_string(b"Alientek,DM40C,0,opendm40 0.4.1\n")
        );
    }

    /// Consecutive received frames scrub as one run: a reply split over two
    /// of them is redacted, and the poll it follows joins its run, so the
    /// run collapses to one record at its first time. A sent frame ends the
    /// run and keeps its own record; a report with nothing to scrub saves as
    /// it was built.
    #[test]
    fn runs_end_at_sent_frames_and_untouched_reports_save_as_built() {
        use super::super::{FrameDir, FrameRecord};
        let serial = "0123456789ABCDEF01234567";
        let idn: Vec<u8> = format!("Alientek,DM40C,{serial},opendm40 0.4.1\n").into_bytes();
        let poll = b"\"VOLT +6.000000E+00\";C;1\n";
        let frame = |at_ms: u64, dir: FrameDir, bytes: &[u8], baud: Option<u32>| FrameRecord {
            at_ms,
            dir,
            hex: hex_string(bytes),
            feature: false,
            baud,
        };
        let report = CaptureReport {
            device_id: Some("opendm40".to_string()),
            init_frames: vec![
                frame(1, FrameDir::Rx, poll, None),
                frame(61, FrameDir::Rx, &idn[..20], None),
                frame(122, FrameDir::Rx, &idn[20..], None),
                // Link set-up, not a reply: it ends the run.
                frame(183, FrameDir::Tx, &[], Some(115200)),
                frame(244, FrameDir::Rx, poll, None),
            ],
            ..CaptureReport::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join("capture.yaml")
            .to_string_lossy()
            .into_owned();
        save_report(&report, &path).unwrap();
        let yaml = std::fs::read_to_string(&path).unwrap();
        assert!(!yaml.contains(serial), "{yaml}");
        let parsed: CaptureReport = from_yaml(&yaml).unwrap();
        let frames = &parsed.init_frames;
        assert_eq!(
            frames.len(),
            3,
            "the run collapses to one record, the rest keeps its own"
        );
        let mut scrubbed = poll.to_vec();
        scrubbed.extend_from_slice(b"Alientek,DM40C,0,opendm40 0.4.1\n");
        assert_eq!((frames[0].at_ms, frames[0].dir), (1, FrameDir::Rx));
        assert_eq!(frames[0].hex, hex_string(&scrubbed));
        assert_eq!(frames[1].dir, FrameDir::Tx);
        assert_eq!(frames[1].baud, Some(115200));
        assert_eq!(frames[1].hex, "");
        assert_eq!(frames[2].hex, hex_string(poll));

        // Nothing to scrub: the file is the report as it was built.
        let quiet = CaptureReport {
            device_id: Some("opendm40".to_string()),
            init_frames: vec![frame(1, FrameDir::Rx, poll, None)],
            ..CaptureReport::default()
        };
        let quiet_path = dir.path().join("quiet.yaml").to_string_lossy().into_owned();
        save_report(&quiet, &quiet_path).unwrap();
        assert_eq!(
            std::fs::read_to_string(&quiet_path).unwrap(),
            to_yaml(&quiet).unwrap()
        );
    }

    /// The Bluetooth address in the transport's info text identifies the
    /// meter as stably as a serial: the report masks it.
    #[test]
    fn a_bluetooth_address_is_scrubbed_from_the_report_text() {
        let report = CaptureReport {
            device_id: Some("opendm40".to_string()),
            transport_info: Some(
                "DM40C (AA:BB:CC:DD:EE:FF); Advertised: services fff0".to_string(),
            ),
            ..CaptureReport::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.yaml");
        let path = path.to_string_lossy().to_string();
        save_report(&report, &path).unwrap();
        let yaml = std::fs::read_to_string(&path).unwrap();
        assert!(!yaml.contains("AA:BB:CC:DD:EE:FF"), "{yaml}");
        let parsed: CaptureReport = from_yaml(&yaml).unwrap();
        assert_eq!(
            parsed.transport_info.as_deref(),
            Some("DM40C (XX:XX:XX:XX:XX:XX); Advertised: services fff0")
        );
    }

    /// A capture run on `--adapter <address>` whose detection check does not
    /// reach the meter again files the address in every open's error, the
    /// tries before the last included.
    #[test]
    fn a_bluetooth_address_is_scrubbed_from_the_detection_errors() {
        let error =
            dmm_lib::error::Error::AdapterNotFound("12:34:56:78:9A:BC".to_string()).to_string();
        let mut report: CaptureReport = from_yaml(&format!(
            "date: x\ntool_version: x\ndevice_name: x\nsupported: true\nsteps: []\n\
             detection:\n  outcome: open_failed\n  error: '{error}'\n  \
             failed_opens: ['{error}', '{error}']\n"
        ))
        .unwrap();
        redact_report(&mut report);
        let check = report.detection.unwrap();
        let masked = "adapter not found: XX:XX:XX:XX:XX:XX";
        assert_eq!(check.error.as_deref(), Some(masked));
        assert_eq!(check.failed_opens, [masked, masked]);
    }

    /// Colon-joined hex pairs are an address, so are Windows' dashes, a
    /// macOS peripheral UUID and a bare twelve-digit hex number with a
    /// letter in it; a run of five groups, hex without separators, a
    /// longer bare hex run and a reading's plain digits are not.
    #[test]
    fn only_a_full_address_is_scrubbed() {
        assert_eq!(scrub_addresses("aa:bb:cc:dd:ee:ff"), "XX:XX:XX:XX:XX:XX");
        assert_eq!(
            scrub_addresses("peer (AA:BB:CC:DD:EE:FF) answered"),
            "peer (XX:XX:XX:XX:XX:XX) answered"
        );
        assert_eq!(
            scrub_addresses("Bluetooth DMM (00:11:22:AA:BB:CC) and 00-11-22-aa-bb-cc."),
            "Bluetooth DMM (XX:XX:XX:XX:XX:XX) and XX:XX:XX:XX:XX:XX."
        );
        assert_eq!(
            scrub_addresses("BluetoothLE#BluetoothLE00:11:22:33:44:55-66:77:88:99:aa:bb"),
            "BluetoothLE#BluetoothLXX:XX:XX:XX:XX:XX"
        );
        assert_eq!(
            scrub_addresses("peripheral 8F3A1B2C-1234-5678-9ABC-DEF012345678, addr 001122AABBCC."),
            "peripheral XX:XX:XX:XX:XX:XX, addr XX:XX:XX:XX:XX:XX."
        );
        assert_eq!(scrub_addresses("AA:BB:CC:DD:EE"), "AA:BB:CC:DD:EE");
        assert_eq!(
            scrub_addresses("0123456789ABCDEF01234567"),
            "0123456789ABCDEF01234567"
        );
        assert_eq!(
            scrub_addresses("Energy 0.00000000001461135 mWh, 123456789012"),
            "Energy 0.00000000001461135 mWh, 123456789012"
        );
        let frame = "AB CD 03 5E 01 D9 00:11:22:33:44 Ω at 2026-10-03T12:30:05 (eea85ba)";
        assert_eq!(scrub_addresses(frame), frame);
    }

    /// A meter on a link that reads device information, as an OWON over
    /// Bluetooth does.
    struct Owon;
    impl dmm_lib::transport::Transport for Owon {
        fn write(&self, _data: &[u8]) -> dmm_lib::error::Result<()> {
            Ok(())
        }
        fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> dmm_lib::error::Result<usize> {
            Ok(0)
        }
        fn link(&self) -> Option<dmm_lib::transport::Link> {
            Some(dmm_lib::transport::Link::Bluetooth)
        }
        fn info_characteristic(&self) -> Option<&[u8]> {
            Some(&[0x3D, 0x00, 0x01, 0x04, 0x00, 0x00])
        }
    }

    /// The report written from `transport` over `report`, as a run fills it.
    fn populated(
        transport: Box<dyn dmm_lib::transport::Transport>,
        mut report: CaptureReport,
    ) -> CaptureReport {
        let mut dmm =
            dmm_lib::Dmm::new(transport, Box::new(dmm_lib::mock::MockProtocol::new())).unwrap();
        populate_report_metadata(&mut report, &mut dmm, "Mock".to_string(), true);
        report
    }

    /// A run writes the platform it ran on, and a report from before the
    /// field still loads, with none.
    #[test]
    fn the_report_names_the_platform() {
        let report = populated(Box::new(Owon), CaptureReport::default());
        let platform = report.platform.as_deref().unwrap();
        assert_eq!(
            platform,
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
        );
        let yaml = to_yaml(&report).unwrap();
        assert!(yaml.contains(&format!("platform: {platform}\n")), "{yaml}");
        let older =
            "date: x\ntool_version: 0.11.0\ndevice_name: UT61E+\nsupported: true\nsteps: []\n";
        let older: CaptureReport = from_yaml(older).unwrap();
        assert_eq!(older.platform, None);
    }

    /// A run writes the bytes its link read at connect, and a resumed run
    /// whose link read none keeps those an earlier session wrote.
    #[test]
    fn the_report_keeps_the_device_information_read() {
        let report = populated(Box::new(Owon), CaptureReport::default());
        assert_eq!(
            report.device_information.as_deref(),
            Some("3D 00 01 04 00 00")
        );
        let resumed = populated(Box::new(dmm_lib::transport::NullTransport), report);
        assert_eq!(
            resumed.device_information.as_deref(),
            Some("3D 00 01 04 00 00")
        );
    }

    /// A bridge whose identity query fails, as a CP2110's feature report can.
    struct Unanswering;

    impl dmm_lib::transport::Transport for Unanswering {
        fn write(&self, _data: &[u8]) -> dmm_lib::error::Result<()> {
            Ok(())
        }
        fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> dmm_lib::error::Result<usize> {
            Ok(0)
        }
        fn link(&self) -> Option<dmm_lib::transport::Link> {
            Some(dmm_lib::transport::Link::UsbCable)
        }
        fn transport_info(&self) -> dmm_lib::error::Result<Option<String>> {
            Err(dmm_lib::error::Error::Timeout)
        }
    }

    /// A query that failed, or a link with nothing to say, keeps what an
    /// earlier session wrote.
    #[test]
    fn a_failed_bridge_query_keeps_the_transport_info_written() {
        let earlier = || CaptureReport {
            transport_info: Some("CP2110 part=0x0a firmware=1".to_string()),
            ..CaptureReport::default()
        };
        let resumed = populated(Box::new(Unanswering), earlier());
        assert_eq!(
            resumed.transport_info.as_deref(),
            Some("CP2110 part=0x0a firmware=1")
        );
        let other = populated(Box::new(dmm_lib::transport::NullTransport), earlier());
        assert_eq!(
            other.transport_info.as_deref(),
            Some("CP2110 part=0x0a firmware=1")
        );
    }

    /// A report an editor re-saved as UTF-16 is still someone's captures:
    /// it gets the unreadable prompt, and declining leaves it alone, where
    /// it used to read as no report and be replaced by the first save.
    #[test]
    fn a_report_that_is_not_utf8_is_asked_about_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.yaml");
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("date: x\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        std::fs::write(&path, &utf16).unwrap();

        let (keys, input) = Input::typed();
        keys.send(console::Key::Char('q')).unwrap();
        let path_str = path.to_string_lossy().to_string();
        let loaded = load_or_create_report(Some(path_str), "ut61eplus", None, &input).unwrap();
        assert!(loaded.is_none(), "declining must abort the run");
        assert_eq!(std::fs::read(&path).unwrap(), utf16);
    }

    /// A readable report in `dir`, holding one step confirmed the way
    /// reports before the structured fields did, as free text.
    fn existing_report(dir: &std::path::Path) -> (String, Vec<u8>) {
        let path = dir.join("capture.yaml");
        let report = CaptureReport {
            steps: vec![StepResult::new("dcv", "DC V", StepStatus::Captured)],
            ..CaptureReport::default()
        };
        let yaml = to_yaml(&report).unwrap().replace(
            "  status: captured\n",
            "  status: captured\n  screen: 5.68 V\n",
        );
        assert!(yaml.contains("screen: 5.68 V"), "{yaml}");
        std::fs::write(&path, &yaml).unwrap();
        (path.to_string_lossy().to_string(), yaml.into_bytes())
    }

    /// Load the report at `path`, answering its prompts with `keys`.
    fn loaded_with(path: &str, keys: &[char]) -> Option<CaptureReport> {
        let (sender, input) = Input::typed();
        for key in keys {
            sender.send(console::Key::Char(*key)).unwrap();
        }
        load_or_create_report(Some(path.to_string()), "ut61eplus", None, &input)
            .unwrap()
            .map(|(report, _)| report)
    }

    /// `r` resumes with the earlier steps, an old free-text confirmation
    /// read into the structured fields; `n` starts over only once `y`
    /// confirms it; anything else aborts and leaves the file as it was.
    #[test]
    fn an_existing_report_is_resumed_replaced_or_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (path, bytes) = existing_report(dir.path());

        let resumed = loaded_with(&path, &['r']).expect("r resumes");
        let step = &resumed.steps[0];
        assert_eq!(step.id, "dcv");
        assert_eq!(step.confirmed, Some(false));
        assert_eq!(step.lcd.as_deref(), Some("5.68 V"));
        assert_eq!(step.confirmed_by, Some(ConfirmedBy::Inline));
        assert!(step.screen.is_none());

        let fresh = loaded_with(&path, &['n', 'y']).expect("n then y starts over");
        assert!(fresh.steps.is_empty());

        for keys in [&['n', 'n'][..], &['n', 'x'], &['q'], &['x']] {
            assert!(loaded_with(&path, keys).is_none(), "{keys:?} aborts");
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "{keys:?}");
        }
    }

    /// An unreadable report is replaced only once `y` says so.
    #[test]
    fn an_unreadable_report_is_replaced_on_yes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.yaml");
        std::fs::write(&path, "steps: [unclosed").unwrap();
        let path = path.to_string_lossy().to_string();
        let fresh = loaded_with(&path, &['y']).expect("y replaces it");
        assert!(fresh.steps.is_empty());
    }

    /// A bridge that answers its identity query, over two lines.
    struct Answering;

    impl dmm_lib::transport::Transport for Answering {
        fn write(&self, _data: &[u8]) -> dmm_lib::error::Result<()> {
            Ok(())
        }
        fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> dmm_lib::error::Result<usize> {
            Ok(0)
        }
        fn link(&self) -> Option<dmm_lib::transport::Link> {
            Some(dmm_lib::transport::Link::UsbCable)
        }
        fn transport_info(&self) -> dmm_lib::error::Result<Option<String>> {
            Ok(Some("CP2110\npart=0x0a".to_string()))
        }
    }

    /// A link that answers replaces what an earlier session wrote, folded
    /// onto one line.
    #[test]
    fn a_bridge_answer_replaces_the_transport_info_on_one_line() {
        let earlier = CaptureReport {
            transport_info: Some("CP2110 part=0x01".to_string()),
            ..CaptureReport::default()
        };
        let report = populated(Box::new(Answering), earlier);
        assert_eq!(report.transport_info.as_deref(), Some("CP2110; part=0x0a"));
    }

    /// Only a missing file starts fresh, without a prompt; any other read
    /// failure ends the run naming the path.
    #[test]
    fn only_a_missing_report_starts_fresh() {
        let dir = tempfile::tempdir().unwrap();
        // No keys and a closed keyboard: a prompt would fail the call.
        let (_, input) = Input::typed();

        let missing = dir
            .path()
            .join("capture.yaml")
            .to_string_lossy()
            .to_string();
        let (report, _) = load_or_create_report(Some(missing), "ut61eplus", None, &input)
            .unwrap()
            .unwrap();
        assert!(report.steps.is_empty());

        // A directory where the report goes: unreadable, but not missing.
        let dir_path = dir.path().to_string_lossy().to_string();
        let err = load_or_create_report(Some(dir_path.clone()), "ut61eplus", None, &input)
            .err()
            .expect("a path that can't be read must not start a fresh report");
        assert!(err.to_string().contains(&dir_path), "{err}");
    }
}
