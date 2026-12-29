//! The passes a capture run makes: the meter handshake, the device's own
//! steps and the equipment they ask for, the end-of-run review, and freeform.

use super::drive::Driver;
use super::input::{ErrorLog, Input};
use super::listing::step_included;
use super::recording::{self, SharedRecorder};
use super::report::{
    CaptureReport, SampleData, StepResult, StepStatus, Trust, already_captured,
    baseline_from_report, needs_attention, save_report, upsert_step,
};
use super::step::{
    CaptureStep, Confirmed, Frames, PrevState, Retake, Retaken, ask_confirmation, capture_samples,
    empty_result, file_taken, take_frames,
};
use crate::open::BoxedDmm;
use console::style;
use dmm_lib::error::ErrorKind;
use dmm_lib::protocol::registry;
use dmm_lib::protocol::{Need, Stability};
use dmm_lib::text::TextKind;
use dmm_lib::transport::Link;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use std::borrow::Cow;

/// The meter never answered the check: the run's closing `Error:` line
/// ([`crate::l10n::Localized`]).
#[derive(Debug)]
pub(crate) struct NotResponding;

impl crate::l10n::Localized for NotResponding {
    fn text<'a>(&'a self, l: &'a Localizer) -> Cow<'a, str> {
        tr!(l, "capture-error-not-responding")
    }
}

crate::l10n::localized_error!(NotResponding);

/// The run's closing error for a failed [`verify_meter`]: [`NotResponding`]
/// for a meter that never answered, whose activation steps are already on
/// screen, and the library's own error for anything else.
pub(super) fn closing_error(e: dmm_lib::error::Error) -> crate::l10n::Failure {
    if e.kind() == ErrorKind::Timeout {
        NotResponding.into()
    } else {
        e.into()
    }
}

/// What every pass of a capture run works on: the meter and the recording
/// of its wire, the report and the file it is saved to, the keyboard, what
/// the gate has ruled, and the sweeps' budget.
pub(super) struct CaptureRun {
    pub(super) dmm: BoxedDmm,
    pub(super) recorder: SharedRecorder,
    pub(super) report: CaptureReport,
    pub(super) output_path: String,
    pub(super) input: Input,
    pub(super) trust: Trust,
    pub(super) driver: Driver,
    /// How long a command step waits for the meter to react:
    /// [`super::step::COMMAND_TIMEOUT`] on every run, shorter in a test.
    pub(super) command_timeout: std::time::Duration,
}

#[cfg(test)]
impl CaptureRun {
    /// A run on `dmm` for a test: nobody at the keyboard, an empty report
    /// with no file behind it, a trusted parser and no sweeps.
    pub(super) fn on(dmm: BoxedDmm, recorder: SharedRecorder) -> Self {
        CaptureRun {
            dmm,
            recorder,
            report: CaptureReport::default(),
            output_path: String::new(),
            input: Input::piped(),
            trust: Trust::new(false, true, &[]),
            driver: Driver::new(false),
            command_timeout: super::step::COMMAND_TIMEOUT,
        }
    }
}

/// What the status banner says about the model the run was started for: the
/// headline, and the line under it for a family hardware has not fully
/// confirmed.
fn status_banner(l: &Localizer, stability: Stability) -> (Cow<'_, str>, Option<Cow<'_, str>>) {
    match stability {
        Stability::Verified => (tr!(l, "capture-status-verified"), None),
        Stability::PartlyVerified => (
            tr!(l, "capture-status-partly-verified"),
            Some(tr!(l, "capture-status-partly-verified-detail")),
        ),
        Stability::Experimental => (
            tr!(l, "capture-status-experimental"),
            Some(tr!(l, "capture-status-experimental-detail")),
        ),
    }
}

/// Verify that the meter is responding. Returns `(device_name, supported)` on
/// success, and on failure the measurement request's error: one of the
/// [`ErrorKind::Timeout`] kind has had the activation steps printed, and
/// [`closing_error`] words it for the run's closing line.
///
/// The name is what the meter calls itself, and "unknown" for the families
/// that answer no name query — the report records it as such, while the file
/// and the banner name the model the run was started for.
///
/// A name the detection probe already got is the session's: the meter has
/// answered once, so it is neither asked again nor made to beep again.
pub(super) fn verify_meter(
    dmm: &mut BoxedDmm,
    device: &'static dmm_lib::protocol::registry::SelectableDevice,
) -> Result<(String, bool), dmm_lib::error::Error> {
    let l = crate::l10n::get();
    eprintln!("{}", style(tr!(l, "capture-checking")).dim());
    let reported = match dmm.get_name() {
        Ok(Some(name)) => Some(name),
        Ok(None) | Err(_) => {
            // get_name failed or unsupported — try a plain measurement as
            // fallback, whose error is the one that says why.
            match dmm.request_measurement() {
                Ok(_) => None,
                // A meter that answered with something the parser refuses,
                // or a link that failed, is not cured by enabling
                // transmission: its own error is the run's closing line,
                // followed by the `--device` to pass when the meter names one.
                Err(e) if e.kind() != ErrorKind::Timeout => return Err(e),
                Err(e) => {
                    eprintln!();
                    let link = link_word(dmm.transport().link(), device);
                    eprintln!(
                        "{}",
                        style(tr!(l, "capture-not-responding", link = link))
                            .yellow()
                            .bold()
                    );
                    eprintln!("{}", tr!(l, "capture-enable-transmission"));
                    let steps = l.label(TextKind::Activation, device.activation_instructions);
                    for line in steps.lines().filter(|line| !line.is_empty()) {
                        eprintln!("  {line}");
                    }
                    eprintln!();
                    eprintln!("{}", tr!(l, "capture-run-again"));
                    return Err(e);
                }
            }
        }
    };

    // The meter the run was started for, then the meter's own name: a
    // detected meter was named by the open already.
    if let Some(line) = crate::open::picked_line(l) {
        eprintln!("{line}");
    }
    crate::open::print_reported_name(l, reported.as_deref(), |line| eprintln!("{line}"));
    let stability = dmm.profile().stability;
    let (headline, detail) = status_banner(l, stability);
    let headline = if stability.is_verified() {
        style(headline).green()
    } else {
        style(headline).yellow().bold()
    };
    eprintln!(
        "{}",
        tr!(l, "capture-status", status = headline.to_string())
    );
    if let Some(detail) = detail {
        eprintln!("        {detail}");
    }
    eprintln!();

    Ok((
        reported.unwrap_or_else(|| "unknown".to_string()),
        stability.is_verified(),
    ))
}

/// The link the not-responding line names, as its message selects it:
/// "adapter" reads as the Bluetooth one, and over a cable it never was one.
fn link_word(
    link: Option<Link>,
    device: &dmm_lib::protocol::registry::SelectableDevice,
) -> &'static str {
    match link {
        Some(Link::UsbCable) => "usb",
        Some(Link::Bluetooth) if device.has_built_in_bluetooth() => "radio",
        Some(Link::Bluetooth) => "adapter",
        None => "other",
    }
}

/// A meter that names another model than the one the run opened, `opened`:
/// say so and ask whether to go on, so an operator who missed the connect
/// warning can run again with the named model's `--device` before any step
/// is captured (#45). Returns whether to go on; anything but `y` stops.
pub(super) fn confirm_other_model(
    input: &Input,
    opened: registry::Listing,
    named: registry::Listing,
) -> Result<bool, crate::l10n::Failure> {
    let l = crate::l10n::get();
    let (opened_name, named_name) = (
        l.label(TextKind::Model, opened.display_name()),
        l.label(TextKind::Model, named.display_name()),
    );
    eprintln!(
        "{}",
        style(tr!(
            l,
            "capture-other-model",
            named = named_name.as_ref(),
            opened = opened_name.as_ref()
        ))
        .yellow()
        .bold()
    );
    eprintln!(
        "{}",
        tr!(
            l,
            "capture-other-model-detail",
            opened = opened_name.as_ref()
        )
    );
    let answer = input.key(&format!(
        "{} ",
        tr!(
            l,
            "capture-other-model-confirm",
            opened = opened_name.as_ref(),
            yes = "y",
            no = "n"
        )
    ))?;
    if matches!(answer, 'y' | 'Y') {
        eprintln!();
        return Ok(true);
    }
    eprintln!("{}", tr!(l, "capture-other-model-rerun", id = named.id()));
    eprintln!("{}", tr!(l, "capture-aborted"));
    Ok(false)
}

/// What the protocol pass left behind: whether the operator asked to finish,
/// and the steps captured without a confirmation.
pub(super) struct ProtocolPass {
    pub(super) quit: bool,
    pub(super) to_review: Vec<String>,
}

impl CaptureRun {
    /// Run the device's own capture steps: modes, flags, and the manual range
    /// sweep, in the order the protocol declares them.
    pub(super) fn protocol_pass(
        &mut self,
        all_steps: &[CaptureStep],
        step_filter: &Option<std::collections::HashSet<String>>,
        unverified_only: bool,
    ) -> Result<ProtocolPass, crate::l10n::Failure> {
        // Keep only what this run selects: the checklist below covers the steps
        // that will actually run.
        let mut steps: Vec<CaptureStep> = all_steps
            .iter()
            .copied()
            .filter(|s| step_selected(s, step_filter, unverified_only))
            .collect();

        // Only what is still to do: a resumed run must not ask for the equipment
        // of a step it already has samples for, nor overwrite that step's result.
        let pending: Vec<CaptureStep> = steps
            .iter()
            .filter(|s| !already_captured(&self.report, s.id))
            .copied()
            .collect();
        let missing = ask_missing_needs(&pending, &self.input)?;
        let dropped = steps_without(&pending, &missing);
        for (step, label) in &dropped {
            let result = StepResult {
                // Never shown: the step is dropped before its header prints.
                instruction_shown: None,
                ..empty_result(
                    step,
                    StepStatus::Skipped,
                    Some(format!("skipped: no {label}")),
                )
            };
            upsert_step(&mut self.report, result);
        }
        if !dropped.is_empty() {
            let ids: Vec<&str> = dropped.iter().map(|(s, _)| s.id).collect();
            steps.retain(|s| !ids.contains(&s.id));
            save_report(&self.report, &self.output_path)?;
        }

        let l = crate::l10n::get();
        eprintln!(
            "{}",
            style(heading(&tr!(l, "capture-modes-heading"))).bold()
        );
        eprintln!(
            "{}",
            style(tr!(l, "capture-modes-keys", skip = "s", quit = "q")).dim()
        );

        // A resumed run inherits the gate its earlier half already passed.
        self.trust.update(&mut self.report);

        // What the meter was left showing, so the next step can tell a new state
        // from it.
        let mut prev = PrevState::default();
        let mut to_review = Vec::new();
        for step in &steps {
            let outcome = self.capture_step(step, true, &prev)?;
            if outcome.to_review {
                to_review.push(step.id.to_string());
            }
            self.trust.update(&mut self.report);
            // After the gate, and only for a step the operator set by hand: a
            // command step's own flag is what the sweep would be undoing. A step
            // the report already holds captures nothing, so a resumed run does
            // not sweep it — the dial is no longer where its sub-steps assume.
            if self.trust.drives()
                && !step.gate
                && step.command.is_none()
                && let Some(last) = &outcome.last
            {
                self.sweep_step(step, last)?;
            }
            prev.last = outcome.last;
            // From the report, so a resumed run gets its baseline from the steps
            // it skipped as already captured. A step that captured nothing leaves
            // the previous baseline standing: it is still the last state the
            // meter was seen in.
            if let Some(next) = baseline_from_report(&self.report, step.id) {
                prev.baseline = Some(next);
            }
            save_report(&self.report, &self.output_path)?;
            if outcome.quit {
                return Ok(ProtocolPass {
                    quit: true,
                    to_review,
                });
            }
        }

        Ok(ProtocolPass {
            quit: false,
            to_review,
        })
    }
}

/// Whether the protocol pass runs this step: `--steps` and `--unverified`
/// narrow the list together, so naming a verified step under `--unverified`
/// still skips it.
fn step_selected(
    step: &CaptureStep,
    step_filter: &Option<std::collections::HashSet<String>>,
    unverified_only: bool,
) -> bool {
    step_included(step_filter, step.id) && !(unverified_only && step.verified)
}

/// A pass's heading, between heavy lines.
pub(super) fn heading(title: &str) -> String {
    format!("\u{2501}\u{2501}\u{2501} {title} \u{2501}\u{2501}\u{2501}")
}

/// What the checklist calls `need`: the run's language for [`Need::label`],
/// which the report keeps. A `match`, so a new [`Need`] has to be worded
/// here.
fn need_text(l: &Localizer, need: Need) -> Cow<'_, str> {
    match need {
        Need::ShortedLeads => tr!(l, "capture-need-shorted-leads"),
        Need::DcSource => tr!(l, "capture-need-dc-source"),
        Need::AcSource => tr!(l, "capture-need-ac-source"),
        Need::Thermocouple => tr!(l, "capture-need-thermocouple"),
        Need::LiveWire => tr!(l, "capture-need-live-wire"),
        Need::PowerAdapter => tr!(l, "capture-need-power-adapter"),
        Need::Transistor => tr!(l, "capture-need-transistor"),
        Need::Scr => tr!(l, "capture-need-scr"),
        Need::LoopSource => tr!(l, "capture-need-loop-source"),
        Need::PowerModule => tr!(l, "capture-need-power-module"),
        Need::PvAdapter => tr!(l, "capture-need-pv-adapter"),
    }
}

/// The equipment the given steps ask for, numbered in `Need::ALL` order, and
/// the needs behind those numbers. `None` when the run needs nothing beyond
/// the meter and its leads.
fn render_needs(l: &Localizer, steps: &[CaptureStep]) -> Option<(String, Vec<Need>)> {
    let mut needs = Vec::new();
    let mut lines = String::new();
    for need in Need::ALL {
        let ids: Vec<&str> = steps
            .iter()
            .filter(|s| s.needs.contains(&need))
            .map(|s| s.id)
            .collect();
        if ids.is_empty() {
            continue;
        }
        needs.push(need);
        let item = tr!(
            l,
            "capture-needs-item",
            item = need_text(l, need),
            steps = ids.join(", "),
        );
        lines.push_str(&format!("  [{}] {item}\n", needs.len()));
    }
    (!needs.is_empty()).then(|| {
        (
            format!("{}\n{lines}", tr!(l, "capture-needs-heading")),
            needs,
        )
    })
}

/// The steps waiting on something the operator hasn't got, each with the item
/// it was waiting on.
fn steps_without<'a>(
    steps: &'a [CaptureStep],
    missing: &[Need],
) -> Vec<(&'a CaptureStep, &'static str)> {
    steps
        .iter()
        .filter_map(|s| {
            let need = missing.iter().find(|n| s.needs.contains(n))?;
            Some((s, need.label()))
        })
        .collect()
}

/// Show what the run needs and ask which of it is missing, so the bench is set
/// up once instead of a thermocouple turning up as a step in the middle.
///
/// A run with nobody to ask attempts everything: the steps are still worth
/// offering to a meter that might be sitting on the right source already.
fn ask_missing_needs(
    steps: &[CaptureStep],
    input: &Input,
) -> Result<Vec<Need>, crate::l10n::Failure> {
    let l = crate::l10n::get();
    let Some((table, needs)) = render_needs(l, steps) else {
        return Ok(Vec::new());
    };
    eprintln!();
    eprint!("{table}");
    if !input.is_tty() {
        return Ok(Vec::new());
    }
    let missing = loop {
        let answer = input.line(&format!("{} ", tr!(l, "capture-needs-prompt")))?;
        match parse_review_indices(l, &answer, needs.len()) {
            Ok(indices) => break indices,
            Err(e) => eprintln!("  {}", style(e).yellow()),
        }
    };
    Ok(missing.into_iter().map(|i| needs[i]).collect())
}

/// The numbered list the operator reads against the meter's screen, one line
/// per reading captured without a confirmation.
fn render_review_table(rows: &[(String, String)]) -> String {
    let mut out = String::new();
    for (i, (id, summary)) in rows.iter().enumerate() {
        out.push_str(&format!(
            "  {:>3}  {:<16} {summary}\n",
            i + 1,
            style(id).cyan()
        ));
    }
    out
}

/// The readings the operator listed as wrong, as indices into the table.
///
/// One-based on the way in, since that is what the table shows; an empty line
/// means every reading matched.
fn parse_review_indices(l: &Localizer, input: &str, len: usize) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    for token in input.split([',', ' ', '\t']).filter(|t| !t.is_empty()) {
        let n = token
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=len).contains(n))
            .ok_or_else(|| {
                tr!(
                    l,
                    "capture-not-a-number",
                    token = format!("{token:?}"),
                    max = len,
                )
                .into_owned()
            })?;
        if !out.contains(&(n - 1)) {
            out.push(n - 1);
        }
    }
    out.sort_unstable();
    Ok(out)
}

/// Write the review's verdict into the report: `Some(text)` is what the meter
/// showed for a reading the operator called wrong, `None` confirms it.
fn apply_review(report: &mut CaptureReport, answers: &[(String, Option<String>)]) {
    for (id, lcd) in answers {
        if let Some(step) = report.steps.iter_mut().find(|s| s.id == *id) {
            step.set_batch_confirmation(lcd.clone());
        }
    }
}

impl CaptureRun {
    /// Ask about every reading the run captured without stopping for it, once.
    ///
    /// A piped run has nobody to ask, so those readings stay unconfirmed rather
    /// than being recorded as agreed. By now the dial has moved on from every
    /// step listed, so one the operator wants over — probes not yet in place,
    /// or anything else they noticed — is asked for by number and run again as
    /// a step of its own, instruction and all, once the rest are answered. A
    /// command step cannot be: pressing its key again would undo what the
    /// first press did.
    pub(super) fn batch_review(
        &mut self,
        to_review: &[String],
        steps: &[CaptureStep],
    ) -> Result<Reviewed, crate::l10n::Failure> {
        let rows: Vec<(String, String)> = to_review
            .iter()
            .filter_map(|id| {
                let step = self.report.steps.iter().find(|s| s.id == *id)?;
                Some((id.clone(), step.samples.last()?.summary()))
            })
            .collect();
        if rows.is_empty() || !self.input.is_tty() {
            return Ok(Reviewed::Done);
        }

        let l = crate::l10n::get();
        eprintln!(
            "\n{}",
            style(heading(&tr!(l, "capture-review-heading"))).bold()
        );
        eprint!("{}", render_review_table(&rows));

        let wrong = loop {
            let answer = self
                .input
                .line(&format!("{} ", tr!(l, "capture-review-prompt")))?;
            match parse_review_indices(l, &answer, rows.len()) {
                Ok(indices) => break indices,
                Err(e) => eprintln!("  {}", style(e).yellow()),
            }
        };
        let retakable = |i: usize| {
            steps
                .iter()
                .find(|s| s.id == rows[i].0 && s.command.is_none())
        };
        let again = loop {
            let answer = self
                .input
                .line(&format!("{} ", tr!(l, "capture-review-retake-prompt")))?;
            let indices = match parse_review_indices(l, &answer, rows.len()) {
                Ok(indices) => indices,
                Err(e) => {
                    eprintln!("  {}", style(e).yellow());
                    continue;
                }
            };
            let keyed: Vec<String> = indices
                .iter()
                .filter(|&&i| retakable(i).is_none())
                .map(|i| (i + 1).to_string())
                .collect();
            if keyed.is_empty() {
                break indices;
            }
            eprintln!(
                "  {}",
                style(tr!(
                    l,
                    "capture-review-no-retake",
                    count = keyed.len(),
                    numbers = keyed.join(", "),
                ))
                .yellow()
            );
        };

        // Every answer is in the report before the first retake: a link lost
        // during one must not cost the others theirs. A step to retake keeps
        // the first question's answer, with no screen text to go with a
        // mismatch, until its retake captures and asks at the step.
        let mut answers: Vec<(String, Option<String>)> = Vec::with_capacity(rows.len());
        for (i, (id, _)) in rows.iter().enumerate() {
            let lcd = match (wrong.contains(&i), again.contains(&i)) {
                (false, _) => None,
                (true, true) => Some(String::new()),
                (true, false) => Some(
                    self.input
                        .line(&format!("[{id}] {} ", tr!(l, "capture-what-shown")))?,
                ),
            };
            answers.push((id.clone(), lcd));
        }
        apply_review(&mut self.report, &answers);
        save_report(&self.report, &self.output_path)?;

        for i in again {
            let Some(step) = retakable(i) else { continue };
            let retaken = self.retake_step(step)?;
            save_report(&self.report, &self.output_path)?;
            if retaken == Retaken::Quit {
                return Ok(Reviewed::Quit);
            }
        }
        Ok(Reviewed::Done)
    }
}

/// How the end-of-run review ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reviewed {
    Done,
    /// `q` at a retake: the run finishes there, as it does on `q` at a step.
    Quit,
}

/// Samples taken per freeform capture.
const FREEFORM_SAMPLES: usize = 3;

/// Whether what was typed at the freeform prompt ends the pass rather than
/// describing a capture. Any word starting with `q` used to end it, so
/// "quick check on Ω" finished the run.
fn ends_freeform(desc: &str) -> bool {
    desc.is_empty() || desc.eq_ignore_ascii_case("q") || desc.eq_ignore_ascii_case("quit")
}

impl CaptureRun {
    /// Capture whatever the operator describes beyond the device's own steps,
    /// until they answer with an empty line or `q`.
    pub(super) fn freeform_pass(
        &mut self,
        step_filter: &Option<std::collections::HashSet<String>>,
    ) -> Result<(), crate::l10n::Failure> {
        let (dmm, recorder, input) = (&mut self.dmm, &self.recorder, &self.input);
        let is_filtered = step_filter.is_some();
        if is_filtered && !step_included(step_filter, "extra") {
            return Ok(());
        }

        let l = crate::l10n::get();
        eprintln!(
            "\n{}",
            style(heading(&tr!(l, "capture-freeform-heading"))).bold()
        );
        eprintln!("{}\n", tr!(l, "capture-freeform-intro"));

        // A resumed report keeps its freeform steps: number on from them.
        let mut extra = self
            .report
            .steps
            .iter()
            .filter_map(|s| s.id.strip_prefix("extra_")?.parse::<u32>().ok())
            .max()
            .map_or(0, |n| n + 1);
        loop {
            let desc = input.line(&format!(
                "[extra_{extra}] {} ",
                tr!(l, "capture-freeform-prompt", quit = "q")
            ))?;
            if ends_freeform(&desc) {
                break;
            }

            let step_id = format!("extra_{extra}");
            recording::lock(recorder).set_step(Some(&step_id));
            let mut errors = ErrorLog::default();
            let measurements = capture_samples(dmm, FREEFORM_SAMPLES, &mut errors)?;
            let diagnostics = errors.into_diagnostics();
            let sample_data = SampleData::recorded(dmm, &measurements);
            // Before the prompt below, as every step takes its frames where it
            // finished sampling.
            let (frames, frames_dropped) = take_frames(recorder, &step_id, Frames::Drained);

            for (i, s) in sample_data.iter().enumerate() {
                eprintln!("    {} {}", style(format!("[{i}]")).dim(), s.summary());
            }

            let confirmation = if let Some(last) = sample_data.last() {
                eprintln!(
                    "  {}",
                    tr!(
                        l,
                        "capture-we-read",
                        reading = style(last.summary()).green().to_string(),
                    )
                );
                match ask_confirmation(input, Retake::NotOffered)? {
                    Confirmed::Reading(shown) => Some(shown),
                    // No retake is offered above, so this cannot come back; a step
                    // left unanswered is the one outcome that records nothing the
                    // operator did not say.
                    Confirmed::Retake => None,
                }
            } else {
                eprintln!("  {}", tr!(l, "capture-no-response"));
                None
            };

            let status = if sample_data.is_empty() {
                StepStatus::Timeout
            } else {
                StepStatus::Captured
            };
            let mut result = StepResult {
                needs_attention: needs_attention(&sample_data, FREEFORM_SAMPLES, &diagnostics),
                samples: sample_data,
                frames,
                frames_dropped,
                diagnostics,
                ..StepResult::new(&step_id, &desc, status)
            };
            if let Some(shown) = confirmation {
                result.set_inline_confirmation(shown);
            }
            file_taken(&mut self.report, recorder, result);
            save_report(&self.report, &self.output_path)?;
            extra += 1;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::report::ConfirmedBy;
    use crate::capture::step::cli_step;

    fn typed(keys: &[console::Key]) -> Input {
        let (tx, input) = Input::typed();
        for key in keys {
            tx.send(key.clone()).unwrap();
        }
        // Keep the channel open: a closed one reads as a keyboard gone away.
        std::mem::forget(tx);
        input
    }

    /// A meter with a radio of its own is not told about an adapter; one
    /// that takes an adapter is, over Bluetooth only.
    #[test]
    fn the_not_responding_line_names_the_link() {
        let zt5b = registry::find_device("zt5b").unwrap();
        let ut61eplus = registry::find_device("ut61eplus").unwrap();
        assert!(zt5b.bluetooth_only() && !ut61eplus.bluetooth_only());
        assert_eq!(link_word(Some(Link::Bluetooth), zt5b), "radio");
        assert_eq!(link_word(Some(Link::Bluetooth), ut61eplus), "adapter");
        assert_eq!(link_word(Some(Link::UsbCable), ut61eplus), "usb");
        assert_eq!(link_word(None, ut61eplus), "other");
        let l = crate::l10n::get();
        for link in ["usb", "radio", "adapter", "other"] {
            let line = tr!(l, "capture-not-responding", link = link);
            assert!(!line.contains("capture-not-responding"), "{link}: {line}");
        }
        assert_ne!(
            tr!(l, "capture-not-responding", link = "radio"),
            tr!(l, "capture-not-responding", link = "adapter")
        );
    }

    /// A meter that answers no name query but sends a reading is the
    /// meter the run was started for, named "unknown" in the report.
    #[test]
    fn a_meter_with_no_name_query_is_unknown_by_name() {
        use dmm_lib::transport::mock::MockTransport;
        let device = registry::find_device("ut804").unwrap();
        // 1.0000 V DC: digits 10000, position 1, range 1.
        let packet = vec![
            0x31, 0x30, 0x30, 0x30, 0x30, 0x31, 0x31, 0x32, 0x30, 0x0D, 0x0A,
        ];
        let mut dmm = dmm_lib::Dmm::new(
            Box::new(MockTransport::new(vec![packet])) as Box<dyn dmm_lib::transport::Transport>,
            (device.new_protocol)(),
        )
        .unwrap();
        let (name, _) = verify_meter(&mut dmm, device).unwrap();
        assert_eq!(name, "unknown");
    }

    /// A UT217A opened as a CMS101 (#45): only `y` captures it as the
    /// CMS101; `n`, Enter or another key stops before the report is touched.
    #[test]
    fn a_meter_naming_another_model_captures_only_on_yes() {
        use console::Key;
        let opened = registry::find_listing("cms101").unwrap();
        let named = registry::find_listing("cms061").unwrap();
        for (key, go_on) in [
            (Key::Char('y'), true),
            (Key::Char('Y'), true),
            (Key::Char('n'), false),
            (Key::Enter, false),
            (Key::Char('q'), false),
        ] {
            let input = typed(std::slice::from_ref(&key));
            assert_eq!(
                confirm_other_model(&input, opened, named).unwrap(),
                go_on,
                "{key:?}"
            );
        }
    }

    /// The model offered is the one the meter names, under the brand picked:
    /// a UT217B pick on a meter sending the CMS061's code is told `ut217a`.
    #[test]
    fn the_model_offered_keeps_the_picked_brand() {
        let picked = registry::find_listing("ut217b").unwrap();
        let named = registry::find_device("cms061").unwrap();
        assert_eq!(
            registry::named_under_pick(Some(picked), named).id(),
            "ut217a"
        );
    }

    /// The freeform prompt takes a description, so only `q` itself finishes
    /// the run: any word starting with `q` used to, and "quick check on Ω"
    /// ended the capture.
    #[test]
    fn only_q_itself_finishes_the_freeform_pass() {
        for quit in ["", "q", "Q", "quit", "QUIT"] {
            assert!(ends_freeform(quit), "{quit:?}");
        }
        for desc in ["quick check", "Q10 range", "qualifying Ω", "dcv"] {
            assert!(!ends_freeform(desc), "{desc:?}");
        }
    }

    /// Every model is picked from the registry, so the banner's job is to say
    /// how far its protocol has been confirmed. It had two branches and told a
    /// partly verified meter's owner they had an unknown model.
    #[test]
    fn the_banner_says_how_far_the_family_is_confirmed() {
        let l = crate::l10n::english();
        let (headline, detail) = status_banner(l, Stability::Verified);
        assert_eq!(headline, "supported model");
        assert_eq!(detail, None);

        let (headline, detail) = status_banner(l, Stability::PartlyVerified);
        assert!(headline.starts_with("partly verified"), "{headline}");
        assert!(detail.unwrap().contains("still unconfirmed"));

        let (headline, detail) = status_banner(l, Stability::Experimental);
        assert!(headline.starts_with("experimental"), "{headline}");
        assert!(detail.unwrap().contains("as many steps as possible"));
    }

    #[test]
    fn review_indices_are_one_based_and_bounded() {
        assert_eq!(
            parse_review_indices(crate::l10n::english(), "", 3),
            Ok(vec![])
        );
        assert_eq!(
            parse_review_indices(crate::l10n::english(), "  ", 3),
            Ok(vec![])
        );
        assert_eq!(
            parse_review_indices(crate::l10n::english(), "1,3", 3),
            Ok(vec![0, 2])
        );
        assert_eq!(
            parse_review_indices(crate::l10n::english(), "3 1", 3),
            Ok(vec![0, 2])
        );
        assert_eq!(
            parse_review_indices(crate::l10n::english(), "2, 2", 3),
            Ok(vec![1])
        );

        for bad in ["0", "4", "-1", "two", "1,x"] {
            assert!(
                parse_review_indices(crate::l10n::english(), bad, 3).is_err(),
                "{bad:?} must be rejected"
            );
        }
    }

    #[test]
    fn the_review_table_numbers_every_reading() {
        let rows = vec![
            ("dcv".to_string(), "5.678 V [AUTO]".to_string()),
            ("acv".to_string(), "239.22 V [AUTO HV!]".to_string()),
        ];
        let out = console::strip_ansi_codes(&render_review_table(&rows)).into_owned();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("    1  dcv"), "{out}");
        assert!(lines[0].ends_with("5.678 V [AUTO]"), "{out}");
        assert!(lines[1].starts_with("    2  acv"), "{out}");
    }

    /// The review is the only confirmation a trusted run's readings get, so
    /// it has to record both verdicts the way the inline prompt does.
    #[test]
    fn the_review_confirms_and_corrects_the_readings_it_covers() {
        let mut report = CaptureReport::default();
        for id in ["dcv", "acv", "ohm"] {
            upsert_step(&mut report, StepResult::new(id, "t", StepStatus::Captured));
        }

        apply_review(
            &mut report,
            &[
                ("dcv".to_string(), None),
                ("acv".to_string(), Some("239.4 V".to_string())),
                // Listed as wrong but typed nothing: still a mismatch.
                ("ohm".to_string(), Some(String::new())),
            ],
        );

        assert_eq!(report.steps[0].confirmed, Some(true));
        assert_eq!(report.steps[0].lcd, None);
        assert_eq!(report.steps[0].confirmed_by, Some(ConfirmedBy::Batch));
        assert_eq!(report.steps[1].confirmed, Some(false));
        assert_eq!(report.steps[1].lcd.as_deref(), Some("239.4 V"));
        assert_eq!(report.steps[1].confirmed_by, Some(ConfirmedBy::Batch));
        assert_eq!(report.steps[2].confirmed, Some(false));
        assert_eq!(report.steps[2].lcd, None);
    }

    fn needy_step(id: &'static str, needs: &'static [Need]) -> CaptureStep {
        CaptureStep {
            needs,
            ..cli_step(id, false, false)
        }
    }

    /// The checklist is what the operator sets the bench up from, so it lists
    /// each item once, in one fixed order, with the steps waiting on it.
    #[test]
    fn needs_checklist_lists_each_item_once_in_need_order() {
        let steps = [
            needy_step("temp", &[Need::Thermocouple]),
            needy_step("dcv_short", &[Need::ShortedLeads]),
            needy_step("tempf", &[Need::Thermocouple]),
            needy_step("acv", &[]),
            needy_step("ohm_short", &[Need::ShortedLeads]),
        ];
        let (table, needs) = render_needs(crate::l10n::english(), &steps).unwrap();
        assert_eq!(needs, vec![Need::ShortedLeads, Need::Thermocouple]);
        assert_eq!(
            table,
            "You will need:\n\
             \x20 [1] shorted test leads  (steps: dcv_short, ohm_short)\n\
             \x20 [2] K-type thermocouple  (steps: temp, tempf)\n"
        );
    }

    /// Nothing to gather, nothing to ask about: a run whose steps need only
    /// the meter opens straight into the first step.
    #[test]
    fn no_needs_shows_no_checklist() {
        let steps = [needy_step("acv", &[]), needy_step("hold", &[])];
        assert!(render_needs(crate::l10n::english(), &steps).is_none());
    }

    /// Saying "no thermocouple" drops the temperature steps and nothing else.
    #[test]
    fn deselecting_a_need_drops_exactly_its_steps() {
        let steps = [
            needy_step("dcv_short", &[Need::ShortedLeads]),
            needy_step("temp", &[Need::Thermocouple]),
            needy_step("tempf", &[Need::Thermocouple]),
            needy_step("acv", &[]),
        ];
        let dropped = steps_without(&steps, &[Need::Thermocouple]);
        assert_eq!(
            dropped
                .iter()
                .map(|(s, label)| (s.id, *label))
                .collect::<Vec<_>>(),
            vec![
                ("temp", "K-type thermocouple"),
                ("tempf", "K-type thermocouple"),
            ]
        );
        assert!(steps_without(&steps, &[]).is_empty());
    }

    /// `--steps` and `--unverified` narrow together: a verified step named on
    /// the command line still doesn't run under `--unverified`.
    #[test]
    fn steps_and_unverified_intersect() {
        let done = cli_step("dcv", true, false);
        let todo = cli_step("temp", false, false);
        let filter: Option<std::collections::HashSet<String>> = Some(
            ["dcv".to_string(), "temp".to_string()]
                .into_iter()
                .collect(),
        );

        assert!(step_selected(&done, &None, false));
        assert!(!step_selected(&done, &None, true));
        assert!(step_selected(&todo, &None, true));

        assert!(step_selected(&done, &filter, false));
        assert!(!step_selected(&done, &filter, true));
        assert!(step_selected(&todo, &filter, true));

        let other: Option<std::collections::HashSet<String>> =
            Some(["dcv".to_string()].into_iter().collect());
        assert!(!step_selected(&todo, &other, true));
    }

    /// Keys for `lines`, each typed and then Enter.
    fn lines(lines: &[&str]) -> Input {
        let keys: Vec<console::Key> = lines
            .iter()
            .flat_map(|line| {
                line.chars()
                    .map(console::Key::Char)
                    .chain([console::Key::Enter])
            })
            .collect();
        typed(&keys)
    }

    /// A run on the mock at DC V with `input`, saving to a fresh directory.
    fn mock_run(input: Input) -> (CaptureRun, tempfile::TempDir) {
        let (transport, recorder) =
            recording::RecordingTransport::new(Box::new(dmm_lib::transport::NullTransport));
        let dmm = dmm_lib::Dmm::new(
            Box::new(transport) as Box<dyn dmm_lib::transport::Transport>,
            Box::new(dmm_lib::mock::MockProtocol::with_mode(
                dmm_lib::mock::MockMode::DcV,
            )),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let run = CaptureRun {
            input,
            output_path: dir.path().join("r.yaml").to_string_lossy().into_owned(),
            ..CaptureRun::on(dmm, recorder)
        };
        (run, dir)
    }

    fn ids(run: &CaptureRun) -> Vec<&str> {
        run.report.steps.iter().map(|s| s.id.as_str()).collect()
    }

    /// A DC V reading, as a step files it.
    fn reading() -> dmm_lib::measurement::Measurement {
        dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(5.678),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        )
    }

    /// A resumed report's freeform steps are numbered on from the highest,
    /// and left as they were.
    #[test]
    fn freeform_captures_number_on_from_a_resumed_report() {
        let (mut run, _dir) = mock_run(lines(&["probe on the 9 V cell", "", ""]));
        for id in ["extra_0", "extra_3"] {
            upsert_step(
                &mut run.report,
                StepResult::new(id, "earlier", StepStatus::Captured),
            );
        }
        run.freeform_pass(&None).unwrap();
        assert_eq!(ids(&run), ["extra_0", "extra_3", "extra_4"]);
        let new = &run.report.steps[2];
        assert_eq!(new.instruction, "probe on the 9 V cell");
        assert_eq!(new.status, StepStatus::Captured);
        assert_eq!(new.samples.len(), FREEFORM_SAMPLES);
        assert_eq!(new.confirmed, Some(true));
        assert_eq!(run.report.steps[0].instruction, "earlier");
    }

    /// A meter that sends nothing files the description as timed out, with
    /// nothing to confirm.
    #[test]
    fn a_freeform_capture_with_no_reading_times_out() {
        let (_, recorder) =
            recording::RecordingTransport::new(Box::new(dmm_lib::transport::NullTransport));
        let device = registry::find_device("ut61eplus").unwrap();
        let dmm = dmm_lib::Dmm::new(
            Box::new(dmm_lib::transport::mock::MockTransport::new(vec![]))
                as Box<dyn dmm_lib::transport::Transport>,
            (device.new_protocol)(),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut run = CaptureRun {
            input: lines(&["probe", ""]),
            output_path: dir.path().join("r.yaml").to_string_lossy().into_owned(),
            ..CaptureRun::on(dmm, recorder)
        };
        run.freeform_pass(&None).unwrap();
        let [step] = &run.report.steps[..] else {
            panic!("{:?}", ids(&run))
        };
        assert_eq!(step.id, "extra_0");
        assert_eq!(step.status, StepStatus::Timeout);
        assert_eq!(step.confirmed, None);
        assert!(step.needs_attention);
    }

    /// A `--steps` run that does not name `extra` asks for nothing.
    #[test]
    fn a_steps_filter_without_extra_skips_the_freeform_pass() {
        // A closed keyboard: any prompt would fail the call.
        let (_, input) = Input::typed();
        let (mut run, _dir) = mock_run(input);
        let filter = Some(["dcv".to_string()].into_iter().collect());
        run.freeform_pass(&filter).unwrap();
        assert!(run.report.steps.is_empty());
    }

    /// The sweep follows a step the operator set by hand once the run is
    /// trusted: not a gate step, and not a command step, whose own press
    /// the sweep would undo.
    #[test]
    fn only_a_plain_step_is_swept() {
        let (mut run, _dir) = mock_run(Input::piped());
        run.driver = Driver::new(true);
        let steps = [
            cli_step("gate", false, true),
            CaptureStep {
                command: Some("hold"),
                ..cli_step("held", false, false)
            },
            cli_step("plain", false, false),
        ];
        run.trust = Trust::new(false, true, &steps);
        run.protocol_pass(&steps, &None, false).unwrap();
        let ids = ids(&run);
        let swept: Vec<&str> = ids.iter().copied().filter(|id| id.contains('/')).collect();
        assert!(!swept.is_empty(), "{ids:?}");
        assert!(swept.iter().all(|id| id.starts_with("plain/")), "{ids:?}");
    }

    /// A step the report already holds is neither run again nor swept.
    #[test]
    fn a_resumed_step_is_not_run_again() {
        let (mut run, _dir) = mock_run(Input::piped());
        run.driver = Driver::new(true);
        let mut earlier = StepResult::new("plain", "earlier", StepStatus::Captured);
        earlier.samples = SampleData::from_all(&[reading()]);
        upsert_step(&mut run.report, earlier);
        let steps = [cli_step("plain", false, false)];
        run.protocol_pass(&steps, &None, false).unwrap();
        assert_eq!(ids(&run), ["plain"]);
        assert_eq!(run.report.steps[0].instruction, "earlier");
        assert_eq!(run.report.steps[0].samples.len(), 1);
    }

    /// A need the operator says is missing files its steps as skipped,
    /// naming it, without running them.
    #[test]
    fn a_missing_need_files_its_steps_as_skipped() {
        let (mut run, _dir) = mock_run(lines(&["1"]));
        let steps = [needy_step("short", &[Need::ShortedLeads])];
        let pass = run.protocol_pass(&steps, &None, false).unwrap();
        assert!(!pass.quit);
        let [step] = &run.report.steps[..] else {
            panic!("{:?}", ids(&run))
        };
        assert_eq!(step.id, "short");
        assert_eq!(step.status, StepStatus::Skipped);
        assert_eq!(
            step.error.as_deref(),
            Some("skipped: no shorted test leads")
        );
        assert!(step.samples.is_empty());
    }

    /// The checklist's numbers are one-based, and a bad answer is asked
    /// again; a run with nobody to ask is missing nothing.
    #[test]
    fn missing_needs_are_asked_by_number() {
        let steps = [
            needy_step("short", &[Need::ShortedLeads]),
            needy_step("temp", &[Need::Thermocouple]),
        ];
        assert_eq!(
            ask_missing_needs(&steps, &lines(&["x", "2"])).unwrap(),
            [Need::Thermocouple]
        );
        assert!(
            ask_missing_needs(&steps, &Input::piped())
                .unwrap()
                .is_empty()
        );
    }

    /// Two readings captured unasked, as the review finds them.
    fn reviewed(input: Input) -> (CaptureRun, tempfile::TempDir) {
        let (mut run, dir) = mock_run(input);
        for id in ["dcv", "acv"] {
            let mut step = StepResult::new(id, "do the thing", StepStatus::Captured);
            step.samples = SampleData::from_all(&[reading()]);
            upsert_step(&mut run.report, step);
        }
        (run, dir)
    }

    /// A piped run has nobody to ask, so nothing is recorded as agreed.
    #[test]
    fn a_piped_review_confirms_nothing() {
        let (mut run, _dir) = reviewed(Input::piped());
        let to_review = ["dcv".to_string(), "acv".to_string()];
        assert_eq!(run.batch_review(&to_review, &[]).unwrap(), Reviewed::Done);
        assert!(run.report.steps.iter().all(|s| s.confirmed.is_none()));
    }

    /// A number past the table is asked again; a reading called wrong and
    /// not retaken keeps what the meter showed, and the rest are confirmed.
    #[test]
    fn a_review_reasks_a_bad_number_and_files_the_screen_text() {
        let (mut run, _dir) = reviewed(lines(&["9", "1", "", "239.4 V"]));
        let to_review = ["dcv".to_string(), "acv".to_string()];
        let steps = [cli_step("dcv", false, false), cli_step("acv", false, false)];
        assert_eq!(
            run.batch_review(&to_review, &steps).unwrap(),
            Reviewed::Done
        );
        let [dcv, acv] = &run.report.steps[..] else {
            panic!("{:?}", ids(&run))
        };
        assert_eq!(dcv.confirmed, Some(false));
        assert_eq!(dcv.lcd.as_deref(), Some("239.4 V"));
        assert_eq!(dcv.confirmed_by, Some(ConfirmedBy::Batch));
        assert_eq!(acv.confirmed, Some(true));
    }
}
