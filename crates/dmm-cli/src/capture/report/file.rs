//! The report file: its YAML, where a run writes it, and how a run
//! resumes, overwrites or starts one.

use super::{CaptureReport, StepStatus};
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

/// Let the meter's protocol scrub identifying data (a serial number) from
/// text and wire frames before a report reaches disk.
fn redact_report(report: &mut CaptureReport) {
    let Some(device) = report
        .device_id
        .as_deref()
        .and_then(dmm_lib::protocol::registry::find_device)
    else {
        return;
    };
    let protocol = (device.new_protocol)();
    let redact_text = |text: &mut String| {
        let scrubbed = protocol.redact_capture_text(text);
        if scrubbed != *text {
            *text = scrubbed;
        }
    };
    if let Some(info) = &mut report.transport_info {
        redact_text(info);
    }
    if let Some(error) = &mut report.no_response_error {
        redact_text(error);
    }
    let redact_frames = |frames: &mut Vec<super::FrameRecord>| {
        for frame in frames {
            if let Some(bytes) = hex_bytes(&frame.hex) {
                let scrubbed = protocol.redact_capture_frame(&bytes);
                if scrubbed != bytes {
                    frame.hex = hex_string(&scrubbed);
                }
            }
        }
    };
    redact_frames(&mut report.init_frames);
    if let Some(check) = &mut report.detection {
        if let Some(error) = &mut check.error {
            redact_text(error);
        }
        redact_frames(&mut check.frames);
    }
    for step in &mut report.steps {
        if let Some(error) = &mut step.error {
            redact_text(error);
        }
        for diagnostic in &mut step.diagnostics {
            redact_text(diagnostic);
        }
        if let Some(lcd) = &mut step.lcd {
            redact_text(lcd);
        }
        redact_frames(&mut step.frames);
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

    /// The DM40's serial reaches neither the report's text nor its raw IDN
    /// frame.
    #[test]
    fn an_opendm40_report_redacts_the_meter_serial() {
        use super::super::{FrameDir, FrameRecord};
        let serial = "0123456789ABCDEF01234567";
        let report = CaptureReport {
            device_id: Some("opendm40".to_string()),
            transport_info: Some(format!("USBTMC, serial {serial}")),
            init_frames: vec![FrameRecord {
                at_ms: 1,
                dir: FrameDir::Rx,
                hex: hex_string(format!("Alientek,DM40C,{serial},opendm40 0.4.1\n").as_bytes()),
                feature: false,
                baud: None,
            }],
            steps: vec![StepResult {
                diagnostics: vec![format!("bad reply from {serial}")],
                ..StepResult::new("dcv", "Set meter to DC V", StepStatus::Timeout)
            }],
            ..CaptureReport::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.yaml");
        let path = path.to_string_lossy().to_string();
        save_report(&report, &path).unwrap();
        let yaml = std::fs::read_to_string(&path).unwrap();
        assert!(!yaml.contains(serial), "{yaml}");
        assert!(yaml.contains("USBTMC, serial 0"), "{yaml}");
        let parsed: CaptureReport = from_yaml(&yaml).unwrap();
        assert_eq!(
            parsed.init_frames[0].hex,
            hex_string(b"Alientek,DM40C,0,opendm40 0.4.1\n")
        );
        // The original object is untouched for the resumed run's next save.
        assert_eq!(
            report.transport_info.as_deref(),
            Some(format!("USBTMC, serial {serial}").as_str())
        );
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
