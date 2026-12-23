//! The `capture` command: the guided run that walks a meter through its
//! protocol's steps and writes the report a device report is built on.

mod detection;
mod drive;
mod input;
mod instructions;
mod listing;
mod plan;
mod progress;
pub(crate) mod recording;
mod report;
mod session;
mod step;
mod triage;
mod watch;

pub(crate) use detection::Reopen;
pub(crate) use input::{ErrorLog, Input};
pub(crate) use instructions::export as export_instructions;
pub(crate) use listing::{StepListFormat, list_steps};
pub(crate) use report::{
    CaptureReport, SampleData, StepResult, StepStatus, needs_attention, save_report,
};
pub(crate) use step::{
    CaptureStep, DETECTION_STEP_ID, FREEFORM_STEP_ID, link_gone, read_past_blank,
    samples_after_switch,
};
pub(crate) use triage::{cmd_triage, install_triage_logger};

use crate::cli::CaptureArgs;
use crate::open::BoxedDmm;
use console::style;
use detection::run_detection_check;
use dmm_lib::text::TextKind;
use dmm_shared::tr;
use listing::{step_included, validate_step_filter};
use recording::SharedRecorder;
use report::{
    FrameRecord, Trust, captured_count, load_or_create_report, no_response_path,
    populate_report_metadata,
};
use session::{CaptureRun, verify_meter};

/// The id the run was picked by, when it is not the entry's own.
fn picked_as(device: &'static dmm_lib::protocol::registry::SelectableDevice) -> Option<String> {
    let id = crate::open::meter_listing(device).id();
    (id != device.id).then(|| id.to_string())
}

pub(crate) fn cmd_capture(
    args: CaptureArgs,
    dmm: BoxedDmm,
    recorder: SharedRecorder,
    device: &'static dmm_lib::protocol::registry::SelectableDevice,
    detected_at_open: Option<&dmm_lib::detect::Detected>,
    reopen: Reopen<'_>,
) -> Result<(), crate::l10n::Failure> {
    capture_with(
        args,
        dmm,
        recorder,
        device,
        detected_at_open,
        reopen,
        Input::start,
    )
}

/// [`cmd_capture`], its keyboard from `start_input`, called once the meter
/// has answered.
fn capture_with(
    args: CaptureArgs,
    mut dmm: BoxedDmm,
    recorder: SharedRecorder,
    device: &'static dmm_lib::protocol::registry::SelectableDevice,
    detected_at_open: Option<&dmm_lib::detect::Detected>,
    reopen: Reopen<'_>,
    start_input: impl FnOnce() -> Input,
) -> Result<(), crate::l10n::Failure> {
    // `--list-steps` and `--format` never get here: `main` answers them
    // without opening the meter.
    let CaptureArgs {
        output: output_override,
        steps: filter,
        unverified: unverified_only,
        plan: plan_path,
        instructions: instructions_path,
        sniff,
        no_drive,
        settle,
        ..
    } = args;
    let settle = std::time::Duration::from_millis(settle);
    let step_filter: Option<std::collections::HashSet<String>> =
        filter.map(|v| v.into_iter().collect());
    // Before the meter is touched: a plan the tool can't read is the
    // reporter's typo, and they should hear about it straight away.
    let plan_steps = plan_path.as_deref().map(plan::load).transpose()?;
    if let Some(path) = instructions_path.as_deref() {
        instructions::install(path, device, plan_steps.as_deref())?;
    }

    let l = crate::l10n::get();
    let (device_name, supported) = match verify_meter(&mut dmm, device) {
        Ok(verified) => verified,
        Err(e) => {
            // The wire is the evidence for a meter that stayed silent or
            // sent what the parser refuses. A lost link or a setting to
            // change has its own closing line and nothing worth attaching.
            if matches!(
                e.kind(),
                dmm_lib::error::ErrorKind::Timeout | dmm_lib::error::ErrorKind::Protocol
            ) {
                save_no_response(
                    l,
                    &mut dmm,
                    &recorder,
                    device,
                    output_override.as_deref(),
                    &e,
                );
            }
            return Err(session::closing_error(e));
        }
    };

    let input = start_input();
    if !input.is_tty() {
        warn_no_terminal(l);
    }
    if let Some(named) = dmm.named_other_model() {
        let opened = crate::open::meter_listing(device);
        let named = dmm_lib::protocol::registry::named_under_pick(Some(opened), named);
        if !session::confirm_other_model(&input, opened, named)? {
            return Ok(());
        }
    }
    let (mut report, output_path) =
        match load_or_create_report(output_override, device.id, plan_path.as_deref(), &input)? {
            Some(pair) => pair,
            None => return Ok(()),
        };

    eprintln!("{}\n", tr!(l, "capture-output-file", path = &output_path));

    populate_report_metadata(&mut report, &mut dmm, device_name, supported);
    report.device_id = Some(device.id.to_string());
    report.picked_as = picked_as(device);
    report.plan = plan_path.clone();
    report.unverified_only = unverified_only;
    // Stays set on a resume from a terminal: the earlier steps went unconfirmed.
    report.no_terminal |= !input.is_tty();
    // Everything on the wire so far is the detection probe (when the meter
    // was not named), the init handshake and the name query.
    report.init_frames = recording::lock(&recorder)
        .drain()
        .iter()
        .map(FrameRecord::from)
        .collect();

    validate_step_filter(&step_filter, &dmm.capture_steps())?;

    // The device's own steps cover modes, flags and button commands;
    // the freeform pass afterwards is device-agnostic and always offered,
    // since it is the only way to capture a mode the step list doesn't
    // anticipate — and the only step that records what the meter's screen
    // actually said next to what we parsed.
    let protocol_steps = dmm.capture_steps();
    let unverified_ids: std::collections::HashSet<&str> = protocol_steps
        .iter()
        .filter(|s| !s.verified)
        .map(|s| s.id)
        .collect();
    // A plan replaces the device's list for the run — same watcher, tiers,
    // needs checklist and sweeps, but only the steps the plan holds.
    let cli_steps: Vec<CaptureStep> = match &plan_steps {
        Some(steps) => steps.clone(),
        None => protocol_steps,
    };
    // `--unverified` leaves out the steps hardware has already confirmed,
    // which is the same evidence the gate is looking for: counting one of
    // those as a gate step it never sees would leave the gate undecided for
    // the whole run — no deferred review, no sweeps — on the very command
    // `--list-steps` tells a reporter to run.
    let gate_scope: Vec<CaptureStep> = cli_steps
        .iter()
        .copied()
        .filter(|s| !(unverified_only && s.verified))
        .collect();
    let trust = Trust::new(
        sniff,
        supported || gate_already_confirmed(&cli_steps, &gate_scope),
        &gate_scope,
    );
    report.tier = Some(trust.tier);
    let mut run = CaptureRun {
        dmm,
        recorder,
        report,
        output_path,
        input,
        trust,
        driver: drive::Driver::new(!no_drive).settling(settle),
        command_timeout: step::COMMAND_TIMEOUT,
    };
    let passes = (|| {
        let pass = run.protocol_pass(&cli_steps, &step_filter, unverified_only)?;
        run.report.drive = Some(drive::Drive::merged(run.report.drive, run.driver.state()));

        let reviewed = run.batch_review(&pass.to_review, &cli_steps)?;
        // A retake sweeps too, and may be where the driver gave up.
        run.report.drive = Some(drive::Drive::merged(run.report.drive, run.driver.state()));

        if !pass.quit && reviewed != session::Reviewed::Quit {
            run.freeform_pass(&step_filter)?;
        }
        Ok::<_, crate::l10n::Failure>(())
    })();
    if let Err(e) = passes {
        // A pulled cable or a lost link ends the run part-way: keep what the
        // finished steps captured, and say where and how to pick it up.
        run.report.drive = Some(drive::Drive::merged(run.report.drive, run.driver.state()));
        if save_report(&run.report, &run.output_path).is_ok() {
            eprintln!(
                "\n{}",
                tr!(
                    l,
                    "capture-report-saved",
                    path = style(&run.output_path).bold().to_string(),
                )
            );
            eprintln!("{}", unfinished_hint(l, plan_path.is_some()));
        }
        if !run.input.is_tty() {
            warn_no_terminal(l);
        }
        return Err(e);
    }
    let CaptureRun {
        dmm,
        recorder,
        mut report,
        output_path,
        input,
        ..
    } = run;

    report.wire_events_dropped = recording::lock(&recorder).dropped();
    save_report(&report, &output_path)?;

    // Last, and after a `q` too: the protocol data is saved whatever the
    // detection probes do to the meter. `--steps` names it like the freeform
    // pass; a plan runs only the steps it lists.
    let feedback_url = dmm.profile().feedback_url();
    let previous = report.detection.as_ref();
    let bridge = dmm.transport().transport_name();
    let confirmed = detection_already_confirmed(unverified_only, &step_filter, device, bridge);
    let wanted =
        plan_path.is_none() && !confirmed && step_included(&step_filter, DETECTION_STEP_ID);
    if confirmed {
        eprintln!(
            "{}",
            style(tr!(l, "capture-detect-confirmed", bridge = bridge)).dim()
        );
    }
    let check = if wanted {
        run_detection_check(dmm, device, detected_at_open, previous, &input, reopen)
    } else {
        Ok(None)
    };
    match check {
        Ok(Some(check)) => {
            report.detection = Some(check);
            save_report(&report, &output_path)?;
        }
        Ok(None) => {}
        // The report is saved: a keyboard gone at the last prompt must not
        // hide where to send it.
        Err(e) => eprintln!(
            "{} {}",
            crate::l10n::warning_label(),
            tr!(l, "capture-detect-failed", error = e.text(l))
        ),
    }

    eprintln!();
    eprintln!(
        "{}",
        style(format!("=== {} ===", tr!(l, "capture-complete")))
            .bold()
            .green()
    );
    eprintln!(
        "{}",
        tr!(
            l,
            "capture-report-saved",
            path = style(&output_path).bold().to_string(),
        )
    );
    let (covered, total) = if let Some(plan) = &plan_path {
        // The plan's steps are not in the device's unverified list, so its
        // coverage line would read zero for a run that captured everything.
        let ids: std::collections::HashSet<&str> = cli_steps.iter().map(|s| s.id).collect();
        let covered = captured_count(&report, &ids);
        eprintln!(
            "{}",
            tr!(
                l,
                "capture-plan-covered",
                plan = plan,
                covered = covered,
                total = ids.len(),
            )
        );
        (covered, ids.len())
    } else {
        let covered = captured_count(&report, &unverified_ids);
        if unverified_only && covered == 0 {
            eprintln!("{}", tr!(l, "capture-nothing-new"));
        } else if !unverified_ids.is_empty() {
            // A verified meter has none: "Covered 0 of 0" read as a failed
            // run after `--steps`.
            eprintln!(
                "{}",
                tr!(
                    l,
                    "capture-covered",
                    covered = covered,
                    total = unverified_ids.len(),
                    meter = l.label(TextKind::Model, crate::open::meter_name(device)),
                )
            );
        }
        (covered, unverified_ids.len())
    };
    if let Some(hint) = resume_hint(l, covered, total, plan_path.is_some()) {
        eprintln!("{hint}");
    }
    if input.is_tty() {
        eprintln!("{}", tr!(l, "capture-attach", url = feedback_url));
        if let Some(ask) = commit_ask(l, env!("GIT_HASH")) {
            eprintln!("{ask}");
        }
    } else {
        warn_no_terminal(l);
    }
    Ok(())
}

/// A run with nobody at a terminal still files a report, but the steps that
/// rely on someone at the meter have gone unconfirmed. Said at the start and
/// again at the end, where the eye lands once the run is over.
fn warn_no_terminal(l: &dmm_shared::l10n::Localizer) {
    eprintln!(
        "{} {}",
        crate::l10n::warning_label(),
        tr!(l, "capture-not-a-terminal")
    );
}

/// Whether `--unverified` left out every gate step because hardware has
/// confirmed them all. The gate then has nothing to rule on, and what it
/// would have shown is already known, so the run is trusted from the start
/// the way a verified family's is — otherwise it would sweep nothing.
fn gate_already_confirmed(steps: &[CaptureStep], in_scope: &[CaptureStep]) -> bool {
    steps.iter().any(|s| s.gate) && !in_scope.iter().any(|s| s.gate)
}

/// Whether `--unverified` leaves the detection check out: a report has
/// already confirmed detection of `device` over `bridge`, as `.verified()`
/// marks a step, and `--steps` does not name it.
fn detection_already_confirmed(
    unverified_only: bool,
    step_filter: &Option<std::collections::HashSet<String>>,
    device: &dmm_lib::protocol::registry::SelectableDevice,
    bridge: &str,
) -> bool {
    unverified_only && step_filter.is_none() && device.detection_verified.contains(&bridge)
}

/// The way back into a run that left steps undone. A capture that ended on the
/// first `q` signs off with the same "Capture complete!" as one that walked
/// every step, and said nothing about the report being resumable.
fn resume_hint(
    l: &dmm_shared::l10n::Localizer,
    covered: usize,
    total: usize,
    plan: bool,
) -> Option<String> {
    (covered < total).then(|| unfinished_hint(l, plan))
}

/// How to resume a run, and — outside a plan — how to run named steps.
fn unfinished_hint(l: &dmm_shared::l10n::Localizer, plan: bool) -> String {
    let mut hint = tr!(l, "capture-not-finished", resume = "r").into_owned();
    // `--steps` conflicts with `--plan`, so it is not on offer for a plan run.
    if !plan {
        hint.push('\n');
        hint.push_str(&tr!(l, "capture-steps-hint", flag = "--steps <ids>"));
    }
    hint
}

/// Asks for the commit a report's build came from, when its `tool_version`
/// can't say: `build.rs` stamps a debug build `dev`, and a release build made
/// outside a git checkout `unknown`.
fn commit_ask(l: &dmm_shared::l10n::Localizer, git_hash: &str) -> Option<String> {
    matches!(git_hash, "dev" | "unknown").then(|| tr!(l, "capture-name-commit").into_owned())
}

/// Save the no-response file ([`write_no_response_report`]) and say where
/// it went and where to send it, or why it could not be saved.
fn save_no_response(
    l: &dmm_shared::l10n::Localizer,
    dmm: &mut BoxedDmm,
    recorder: &SharedRecorder,
    device: &'static dmm_lib::protocol::registry::SelectableDevice,
    output_override: Option<&str>,
    error: &dmm_lib::error::Error,
) {
    match write_no_response_report(dmm, recorder, device, output_override, error) {
        Ok((path, rx_bytes)) => {
            eprintln!(
                "{}",
                tr!(
                    l,
                    "capture-no-response-saved",
                    bytes = rx_bytes,
                    path = style(&path).bold().to_string(),
                )
            );
            eprintln!(
                "{}",
                tr!(
                    l,
                    "capture-no-response-attach",
                    url = dmm.profile().feedback_url(),
                )
            );
            if let Some(ask) = commit_ask(l, env!("GIT_HASH")) {
                eprintln!("{ask}");
            }
        }
        Err(save) => eprintln!(
            "{}",
            tr!(l, "capture-no-response-not-saved", error = save.text(l))
        ),
    }
}

/// Keep what the cable delivered when the meter never answered, and the
/// `error` that said so: on a meter being brought up, bytes that did not
/// decode are all the evidence there is.
/// Returns the file written and how many bytes it holds.
fn write_no_response_report(
    dmm: &mut BoxedDmm,
    recorder: &SharedRecorder,
    device: &'static dmm_lib::protocol::registry::SelectableDevice,
    output_override: Option<&str>,
    error: &dmm_lib::error::Error,
) -> Result<(String, usize), crate::l10n::Failure> {
    let mut report = CaptureReport::default();
    let supported = dmm.profile().stability.is_verified();
    // `verify_meter` only fails when the meter gave no name, so there is none
    // to put here; "unknown" is what a nameless meter's report says too.
    populate_report_metadata(&mut report, dmm, "unknown".to_string(), supported);
    report.device_id = Some(device.id.to_string());
    report.picked_as = picked_as(device);
    report.no_response = true;
    // In English, as the rest of the report is.
    report.no_response_error = Some(error.to_string());
    let events = {
        let mut recorder = recording::lock(recorder);
        report.wire_events_dropped = recorder.dropped();
        recorder.drain()
    };
    let rx_bytes = events
        .iter()
        .filter(|e| e.dir == recording::Direction::Rx)
        .map(|e| e.bytes.len())
        .sum();
    report.init_frames = events.iter().map(FrameRecord::from).collect();

    // Reserve a fresh name, then write over the reservation atomically.
    let (path, _) = crate::output::create_new(&no_response_path(output_override, device.id))?;
    let path = path.to_string_lossy().into_owned();
    save_report(&report, &path)?;
    Ok((path, rx_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dmm_lib::transport::Transport;
    use dmm_lib::transport::mock::MockTransport;

    /// Only a build that doesn't know its commit asks for it.
    #[test]
    fn a_build_without_its_commit_asks_for_it() {
        let l = crate::l10n::english();
        for hash in ["dev", "unknown"] {
            assert!(commit_ask(l, hash).is_some(), "{hash}");
        }
        assert_eq!(commit_ask(l, "ea3cc65"), None);
    }

    /// A capture run on a UT804 whose cable delivers `wire`, writing to
    /// `output`: the run's error, which must come at the meter check.
    fn capture_on_ut804(wire: Vec<Vec<u8>>, output: &std::path::Path) -> String {
        capture_on_ut804_over(MockTransport::new(wire), output)
    }

    /// The same over `cable`.
    fn capture_on_ut804_over(cable: MockTransport, output: &std::path::Path) -> String {
        let device = dmm_lib::protocol::registry::find_device("ut804").unwrap();
        // The mock's silence comes at once rather than after a USB poll, so
        // the framing's empty-read guard ends the wait, not its 2 s deadline.
        let (transport, recorder) =
            crate::capture::recording::RecordingTransport::new(Box::new(cable));
        let dmm = dmm_lib::Dmm::new(
            Box::new(transport) as Box<dyn Transport>,
            (device.new_protocol)(),
        )
        .unwrap();

        let args = CaptureArgs {
            output: Some(output.to_string_lossy().into_owned()),
            steps: None,
            unverified: false,
            plan: None,
            instructions: None,
            export_instructions: None,
            sniff: false,
            no_drive: false,
            settle: 0,
            list_steps: false,
            format: StepListFormat::Text,
        };
        let result = cmd_capture(
            args,
            dmm,
            recorder,
            device,
            None,
            Box::new(|_| panic!("the run stopped at the meter check")),
        );
        result.unwrap_err().to_string()
    }

    /// A UT804 that sends bytes the decoder never frames: the run stops at
    /// the meter check, and the bytes land in a report of their own beside
    /// the one `-o` names, which a later run can still resume.
    #[test]
    fn a_meter_that_never_answers_leaves_its_bytes_beside_the_report() {
        let dir = std::env::temp_dir().join(format!("dmm-no-response-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("capture.yaml");
        std::fs::write(&output, "steps: []\n").unwrap();
        let taken = dir.join("capture-no-response.yaml");
        std::fs::write(&taken, "an earlier run\n").unwrap();

        let error = capture_on_ut804(vec![vec![0x55, 0xAA, 0x01], vec![0x02]], &output);
        assert_eq!(error, "meter not responding");

        assert_eq!(std::fs::read_to_string(&output).unwrap(), "steps: []\n");
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "an earlier run\n");
        let saved = dir.join("capture-no-response-2.yaml");
        let report: CaptureReport =
            super::report::from_yaml(&std::fs::read_to_string(&saved).unwrap()).unwrap();
        assert!(report.no_response);
        assert_eq!(
            report.no_response_error.as_deref(),
            Some("timeout waiting for response")
        );
        assert!(report.steps.is_empty());
        assert_eq!(report.device_id.as_deref(), Some("ut804"));
        let hex: Vec<&str> = report.init_frames.iter().map(|f| f.hex.as_str()).collect();
        assert_eq!(hex, ["55 AA 01 02"]);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A UT804 packet whose digit the parser refuses: enabling transmission
    /// would not help, so the run ends on the parser's own error, and the
    /// report keeps it next to the bytes.
    #[test]
    fn a_meter_whose_answer_does_not_parse_ends_on_the_parse_error() {
        let dir = std::env::temp_dir().join(format!("dmm-bad-answer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("capture.yaml");

        // Digits 1F00A: 0xF is no digit nibble.
        let packet = vec![
            0x31, 0x3F, 0x30, 0x30, 0x3A, 0x31, 0x31, 0x32, 0x30, 0x0D, 0x0A,
        ];
        let error = capture_on_ut804(vec![packet], &output);
        assert!(error.starts_with("invalid response:"), "{error}");

        let saved = dir.join("capture-no-response.yaml");
        let report: CaptureReport =
            super::report::from_yaml(&std::fs::read_to_string(&saved).unwrap()).unwrap();
        assert!(report.no_response);
        assert_eq!(report.no_response_error.as_deref(), Some(error.as_str()));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A cable pulled at the meter check ends the run on the lost link, and
    /// leaves no no-response report asking to be attached: the meter never
    /// had the chance to answer.
    #[test]
    fn a_link_lost_at_the_meter_check_saves_no_report() {
        let dir = std::env::temp_dir().join(format!("dmm-lost-at-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("capture.yaml");

        let cable =
            MockTransport::new(Vec::new()).fail_after(0, dmm_lib::error::Error::cable_pulled);
        let error = capture_on_ut804_over(cable, &output);
        assert_eq!(error, dmm_lib::error::Error::cable_pulled().to_string());
        assert!(!dir.join("capture-no-response.yaml").exists());
        assert!(!output.exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Capture arguments writing to `output`, for the `--steps` given.
    fn capture_args(output: &std::path::Path, steps: Option<&[&str]>) -> CaptureArgs {
        CaptureArgs {
            output: Some(output.to_string_lossy().into_owned()),
            steps: steps.map(|ids| ids.iter().map(|id| id.to_string()).collect()),
            unverified: false,
            plan: None,
            instructions: None,
            export_instructions: None,
            sniff: false,
            no_drive: false,
            settle: 0,
            list_steps: false,
            format: StepListFormat::Text,
        }
    }

    /// A whole run of `device` over `link`, its keyboard `input`: the run's
    /// result, and the report it saved.
    fn run_capture(
        device_id: &str,
        link: Box<dyn Transport>,
        args: impl FnOnce(&std::path::Path) -> CaptureArgs,
        input: Input,
    ) -> (Result<(), String>, Option<CaptureReport>) {
        let device = dmm_lib::protocol::registry::find_device(device_id).unwrap();
        let (transport, recorder) = crate::capture::recording::RecordingTransport::new(link);
        let dmm = dmm_lib::Dmm::new(
            Box::new(transport) as Box<dyn Transport>,
            (device.new_protocol)(),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("capture.yaml");
        let result = capture_with(
            args(&output),
            dmm,
            recorder,
            device,
            None,
            Box::new(|_| panic!("no reopen in a test")),
            || input,
        )
        .map_err(|e| e.to_string());
        let report = std::fs::read_to_string(&output)
            .ok()
            .map(|yaml| super::report::from_yaml(&yaml).unwrap());
        (result, report)
    }

    /// The mock, run from a terminal: no steps of its own, so the run goes
    /// on to the freeform pass, where one capture is described and
    /// confirmed and `q` finishes the run with the report saved.
    #[test]
    fn a_whole_run_on_the_mock_saves_its_report() {
        let (keys, input) = Input::typed();
        for line in ["probe", "", "q"] {
            for c in line.chars() {
                keys.send(console::Key::Char(c)).unwrap();
            }
            keys.send(console::Key::Enter).unwrap();
        }
        let (result, report) = run_capture(
            "mock",
            Box::new(dmm_lib::transport::NullTransport),
            |output| capture_args(output, None),
            input,
        );
        result.unwrap();
        let report = report.expect("the report was saved");
        assert_eq!(report.device_id.as_deref(), Some("mock"));
        assert!(report.tier.is_some());
        assert!(report.drive.is_some());
        assert!(!report.no_terminal);
        let ids: Vec<&str> = report.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["extra_0"]);
        assert_eq!(report.steps[0].confirmed, Some(true));
        drop(keys);
    }

    /// A piped run says so in its report, and one that names only the
    /// detection check asks nothing: the mock has no link to check.
    #[test]
    fn a_piped_run_is_marked_and_asks_nothing() {
        let (result, report) = run_capture(
            "mock",
            Box::new(dmm_lib::transport::NullTransport),
            |output| capture_args(output, Some(&[DETECTION_STEP_ID])),
            Input::piped(),
        );
        result.unwrap();
        let report = report.expect("the report was saved");
        assert!(report.no_terminal);
        assert!(report.steps.is_empty());
        assert!(report.detection.is_none());
    }

    /// A UT61E+ whose frames are DC V readings, with Enter typed at every
    /// read from `enter_from` on, as an operator keeps answering.
    struct Keyed {
        link: MockTransport,
        reads: std::cell::Cell<usize>,
        enter_from: usize,
        keys: std::sync::mpsc::Sender<console::Key>,
    }

    impl Transport for Keyed {
        fn write(&self, data: &[u8]) -> dmm_lib::error::Result<()> {
            self.link.write(data)
        }
        fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> dmm_lib::error::Result<usize> {
            let n = self.link.read_timeout(buf, timeout_ms)?;
            if n > 0 {
                self.reads.set(self.reads.get() + 1);
                if self.reads.get() >= self.enter_from {
                    self.keys.send(console::Key::Enter).ok();
                }
            }
            Ok(n)
        }
        fn link(&self) -> Option<dmm_lib::transport::Link> {
            None
        }
    }

    fn keyed(link: MockTransport) -> (Box<dyn Transport>, Input) {
        let (keys, input) = Input::typed();
        let keyed = Keyed {
            link,
            reads: std::cell::Cell::new(0),
            enter_from: 6,
            keys,
        };
        (Box::new(keyed), input)
    }

    fn dc_volts(n: usize) -> Vec<Vec<u8>> {
        use crate::test_fixtures::{NO_FLAGS, ut61eplus_frame};
        vec![ut61eplus_frame(0x02, b"  5.678", NO_FLAGS); n]
    }

    /// `--steps` naming one step runs it and files it, answered at the
    /// step.
    #[test]
    fn a_run_of_one_step_files_it() {
        let (link, input) = keyed(MockTransport::new(dc_volts(60)));
        let (result, report) = run_capture(
            "ut61eplus",
            link,
            |output| capture_args(output, Some(&["dcv"])),
            input,
        );
        result.unwrap();
        let report = report.expect("the report was saved");
        let ids: Vec<&str> = report.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["dcv"]);
        assert_eq!(report.steps[0].status, StepStatus::Captured);
        assert_eq!(report.steps[0].confirmed, Some(true));
    }

    /// A link lost part-way ends the run on that error, with the steps it
    /// finished saved.
    #[test]
    fn a_link_lost_mid_run_keeps_the_finished_steps() {
        // `dcv` is done within a dozen reads, and the nine steps would take
        // some forty; none needs equipment, whose checklist reads no frame,
        // and no sweeps, whose presses would read on.
        let link =
            MockTransport::new(dc_volts(80)).fail_after(20, dmm_lib::error::Error::cable_pulled);
        let (link, input) = keyed(link);
        let steps = [
            "dcv",
            "ohm",
            "ohm_body",
            "ohm_ranges",
            "diode",
            "capacitance",
            "dcv_ranges",
            "acv",
            "dcmv",
        ];
        let (result, report) = run_capture(
            "ut61eplus",
            link,
            |output| CaptureArgs {
                no_drive: true,
                ..capture_args(output, Some(&steps))
            },
            input,
        );
        assert_eq!(
            result.unwrap_err(),
            dmm_lib::error::Error::cable_pulled().to_string()
        );
        let report = report.expect("the finished steps were saved");
        let dcv = report.steps.iter().find(|s| s.id == "dcv").unwrap();
        assert_eq!(dcv.status, StepStatus::Captured);
        // Written only by the save that closes a run cut short.
        assert!(report.drive.is_some());
    }

    /// The resume hint names `--steps` only where the run could take it.
    #[test]
    fn the_unfinished_hint_offers_steps_only_without_a_plan() {
        let l = crate::l10n::english();
        assert!(unfinished_hint(l, false).contains("--steps <ids>"));
        assert!(!unfinished_hint(l, true).contains("--steps"));
    }

    /// `--unverified` skips the check over a link detection is confirmed
    /// on, and only there; a plain run, or `--steps detect`, still runs it.
    #[test]
    fn unverified_skips_a_confirmed_detection_only() {
        let zt5b = dmm_lib::protocol::registry::find_device("zt5b").unwrap();
        let ut181a = dmm_lib::protocol::registry::find_device("ut181a").unwrap();
        let named = Some(std::iter::once(DETECTION_STEP_ID.to_string()).collect());
        assert!(detection_already_confirmed(
            true,
            &None,
            zt5b,
            dmm_lib::BLUETOOTH
        ));
        assert!(!detection_already_confirmed(
            false,
            &None,
            zt5b,
            dmm_lib::BLUETOOTH
        ));
        assert!(!detection_already_confirmed(
            true,
            &named,
            zt5b,
            dmm_lib::BLUETOOTH
        ));
        assert!(!detection_already_confirmed(true, &None, zt5b, "CP2110"));
        assert!(!detection_already_confirmed(true, &None, ut181a, "CH9329"));
    }

    /// A run that stopped early has to say it can be picked up; one that
    /// covered everything has nothing to add.
    #[test]
    fn an_unfinished_run_says_how_to_resume() {
        let l = crate::l10n::english();
        let hint = resume_hint(l, 1, 27, false).expect("26 steps left");
        assert!(hint.contains("run the same command again"), "{hint}");
        assert!(hint.contains("--steps"), "{hint}");

        // `--steps` conflicts with `--plan`, so a plan run is not sent to it.
        let hint = resume_hint(l, 1, 2, true).expect("1 step left");
        assert!(hint.contains("run the same command again"), "{hint}");
        assert!(!hint.contains("--steps"), "{hint}");

        assert_eq!(resume_hint(l, 27, 27, false), None);
        assert_eq!(resume_hint(l, 0, 0, false), None);
    }

    #[test]
    fn the_no_response_report_is_named_after_the_device_or_the_output() {
        assert_eq!(
            no_response_path(None, "ut804"),
            std::path::PathBuf::from("capture-ut804-no-response.yaml")
        );
        assert_eq!(
            no_response_path(Some("runs/bench.yaml"), "ut804"),
            std::path::PathBuf::from("runs/bench-no-response.yaml")
        );
    }

    fn step(id: &'static str, gate: bool, verified: bool) -> CaptureStep {
        CaptureStep {
            gate,
            ..CaptureStep::basic(id, "").samples(1).verified_if(verified)
        }
    }

    /// `--unverified` on a family whose gate hardware has confirmed must still
    /// sweep; any other run keeps its gate.
    #[test]
    fn a_gate_left_out_as_confirmed_trusts_the_run() {
        let steps = [step("dcv", true, true), step("acv", false, false)];
        let unverified: Vec<CaptureStep> = steps.iter().copied().filter(|s| !s.verified).collect();
        assert!(gate_already_confirmed(&steps, &unverified));
        assert!(
            !gate_already_confirmed(&steps, &steps),
            "the full run keeps its gate"
        );

        let open_gate = [step("dcv", true, false), step("acv", false, false)];
        assert!(!gate_already_confirmed(&open_gate, &open_gate));
        let no_gate = [step("acv", false, false)];
        assert!(
            !gate_already_confirmed(&no_gate, &no_gate),
            "a plan without a gate"
        );
    }
}
