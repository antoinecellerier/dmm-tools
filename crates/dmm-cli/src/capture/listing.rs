//! What `--list-steps` prints for a device, and the check that `--steps`
//! only names steps that device declares.

use super::step::{DETECTION_STEP_ID, FREEFORM_STEP_ID};
use clap::ValueEnum;
use console::style;
use dmm_lib::protocol::registry::{Listing, SelectableDevice};

/// How `capture --list-steps` prints the step list. `Md` is the checklist the
/// device verification issues carry, so the issue and the code can't drift.
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub(crate) enum StepListFormat {
    Text,
    Md,
}

/// Print the step IDs `--steps` accepts for the selected device.
///
/// The steps come from the device's own protocol, so what this prints is
/// exactly what will run. It used to list a table held in this file, which no
/// device had used since protocols started declaring their own steps: the IDs
/// shown matched nothing, so `--steps` filtered everything out and wrote an
/// empty report.
pub(crate) fn list_steps(device: &'static SelectableDevice, format: StepListFormat) {
    let protocol = (device.new_protocol)();
    let steps = protocol.capture_steps();
    // The row picked: a UT217A pick is told `--device ut217a`, not the
    // CMS061 entry it opens.
    let listing = crate::open::meter_listing(device);
    match format {
        StepListFormat::Text => eprint!("{}", render_step_list(listing, &steps)),
        // stdout: the checklist is meant to be piped or pasted into the issue.
        StepListFormat::Md => print!("{}", render_step_checklist(listing, &steps)),
    }
}

/// The one-line ask a reporter runs to cover what hardware has not confirmed,
/// by the id the meter was picked as.
fn unverified_ask(listing: Listing) -> String {
    format!("dmm-cli --device {} capture --unverified", listing.id())
}

/// How many of `steps` still lack hardware evidence.
fn unverified_count(steps: &[dmm_lib::protocol::CaptureStep]) -> usize {
    steps.iter().filter(|s| !s.verified).count()
}

/// The human listing: a mark per step, so the reporter and the issue read the
/// same verification state, and the ask that covers what is left.
fn render_step_list(listing: Listing, steps: &[dmm_lib::protocol::CaptureStep]) -> String {
    let device = listing.device;
    let mut out = format!(
        "{} {}\n\n",
        style("Available capture steps for").bold(),
        style(listing.display_name()).bold().cyan()
    );
    if steps.is_empty() {
        out.push_str("  This device declares no capture steps.\n");
    }
    for s in steps {
        let mark = if s.verified {
            style("\u{2713}").green()
        } else {
            style("\u{b7}").dim()
        };
        let gate = if s.gate { "gate" } else { "" };
        out.push_str(&format!(
            "  {mark} {:<16} {gate:<5} {}\n",
            style(s.id).bold(),
            s.instruction
        ));
    }
    out.push_str(&format!("\n{}\n", style("  Always available:").cyan()));
    out.push_str(&format!(
        "    {:<16} Freeform captures — describe any mode not covered above\n",
        style(FREEFORM_STEP_ID).bold()
    ));
    // The mock has no link to detect anything on.
    if device.requires_hardware {
        out.push_str(&format!(
            "    {:<16} Restart the meter and check that auto-detection finds it{}\n",
            style(DETECTION_STEP_ID).bold(),
            detection_confirmed(device)
        ));
    }
    out.push('\n');
    // Three of the device's own steps, spread over the list: a fixed example
    // named steps some lists lack.
    let mut example: Vec<&str> = [1, 2, 3]
        .iter()
        .filter_map(|q| steps.get(steps.len() * q / 4))
        .map(|s| s.id)
        .collect();
    example.dedup();
    if !example.is_empty() {
        out.push_str(&format!(
            "Usage: {} {}\n\n",
            style("dmm-cli capture --steps").dim(),
            style(example.join(",")).dim()
        ));
    }
    let unverified = unverified_count(steps);
    out.push_str(&format!(
        "{unverified} of {} steps still unverified.\n",
        steps.len()
    ));
    if unverified > 0 {
        out.push_str(&format!(
            "Run only those with: {}\n",
            unverified_ask(listing)
        ));
    }
    out
}

/// Where auto-detection is already confirmed, as the detection line says
/// it; `--unverified` skips the check over those links.
fn detection_confirmed(device: &SelectableDevice) -> String {
    let links = device.detection_verified;
    if links.is_empty() {
        return String::new();
    }
    format!(
        " (\u{2713} over {}; --unverified skips it there)",
        links.join(", ")
    )
}

/// The checklist the device verification issues carry, generated so the issue
/// and the step list cannot drift. No colour: it is pasted into GitHub.
fn render_step_checklist(listing: Listing, steps: &[dmm_lib::protocol::CaptureStep]) -> String {
    let mut out = String::from("## What needs verification\n\n");
    for s in steps {
        let mark = if s.verified { 'x' } else { ' ' };
        out.push_str(&format!("- [{mark}] `{}` — {}\n", s.id, s.instruction));
    }
    out.push_str(&format!("\n```bash\n{}\n```\n", unverified_ask(listing)));
    out
}

/// Reject `--steps` IDs that no step will match.
///
/// Without this an unknown ID silently filtered every step out, leaving a
/// report with `steps: []` that the CLI still announced as "Capture
/// complete!" — so the user attached an empty file to their bug report.
pub(super) fn validate_step_filter(
    step_filter: &Option<std::collections::HashSet<String>>,
    steps: &[dmm_lib::protocol::CaptureStep],
) -> Result<(), crate::l10n::Failure> {
    let Some(filter) = step_filter else {
        return Ok(());
    };
    let known: std::collections::HashSet<&str> = steps
        .iter()
        .map(|s| s.id)
        .chain([FREEFORM_STEP_ID, DETECTION_STEP_ID])
        .collect();
    let mut unknown: Vec<&str> = filter
        .iter()
        .map(String::as_str)
        .filter(|id| !known.contains(id))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    unknown.sort_unstable();
    Err(UnknownSteps(unknown.join(", ")).into())
}

/// `--steps` named steps the device doesn't have, listed: the run's closing
/// `Error:` line ([`crate::l10n::Localized`]).
#[derive(Debug)]
pub(crate) struct UnknownSteps(String);

impl crate::l10n::Localized for UnknownSteps {
    fn text<'a>(&'a self, l: &'a dmm_shared::l10n::Localizer) -> std::borrow::Cow<'a, str> {
        dmm_shared::tr!(
            l,
            "capture-error-unknown-steps",
            steps = &self.0,
            command = "`dmm-cli capture --list-steps`",
        )
    }
}

crate::l10n::localized_error!(UnknownSteps);

/// Returns true if the given step ID is included by the filter (or if there is no filter).
pub(super) fn step_included(
    step_filter: &Option<std::collections::HashSet<String>>,
    id: &str,
) -> bool {
    step_filter.as_ref().is_none_or(|f| f.contains(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_step_ids_are_rejected() {
        let steps = (ut61eplus().new_protocol)().capture_steps();
        let filter: Option<std::collections::HashSet<String>> = Some(
            ["dcv".to_string(), "range_cycle".to_string()]
                .into_iter()
                .collect(),
        );
        let err = validate_step_filter(&filter, &steps)
            .unwrap_err()
            .to_string();
        assert!(err.contains("range_cycle"), "got {err}");
        assert!(
            !err.contains("dcv"),
            "known IDs must not be reported: {err}"
        );
    }

    #[test]
    fn known_step_ids_and_the_pass_keywords_pass() {
        let steps = (ut61eplus().new_protocol)().capture_steps();
        let filter: Option<std::collections::HashSet<String>> = Some(
            [
                "dcv".to_string(),
                "range".to_string(),
                FREEFORM_STEP_ID.to_string(),
                DETECTION_STEP_ID.to_string(),
            ]
            .into_iter()
            .collect(),
        );
        assert!(validate_step_filter(&filter, &steps).is_ok());
    }

    fn lib_step(id: &'static str, verified: bool, gate: bool) -> dmm_lib::protocol::CaptureStep {
        let step = dmm_lib::protocol::CaptureStep::basic(id, "do the thing");
        let step = if verified { step.verified() } else { step };
        if gate { step.gate() } else { step }
    }

    fn ut61eplus() -> &'static SelectableDevice {
        dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry has the UT61E+")
    }

    fn row(id: &str) -> Listing {
        dmm_lib::protocol::registry::find_listing(id).expect("registry has the row")
    }

    /// A meter picked by another brand's name is asked for by that name, in
    /// the heading and the ask: `ut217a`, not the `cms061` entry it opens.
    #[test]
    fn a_rebrand_pick_is_listed_and_asked_for_by_its_own_name() {
        let steps = vec![lib_step("dcv", false, true)];
        let out = console::strip_ansi_codes(&render_step_list(row("ut217a"), &steps)).into_owned();
        assert!(out.contains("UNI-T UT217A"), "{out}");
        assert!(
            out.contains("dmm-cli --device ut217a capture --unverified"),
            "{out}"
        );
        assert!(
            render_step_checklist(row("ut217a"), &steps)
                .contains("dmm-cli --device ut217a capture --unverified")
        );
    }

    /// The issue checklist is generated, so its shape is asserted line by line.
    #[test]
    fn markdown_listing_is_the_issue_checklist() {
        let steps = vec![lib_step("dcv", true, true), lib_step("temp", false, false)];
        assert_eq!(
            render_step_checklist(row("ut61eplus"), &steps),
            "## What needs verification\n\
             \n\
             - [x] `dcv` — do the thing\n\
             - [ ] `temp` — do the thing\n\
             \n\
             ```bash\n\
             dmm-cli --device ut61eplus capture --unverified\n\
             ```\n"
        );
    }

    #[test]
    fn text_listing_marks_each_step_and_asks_for_what_is_left() {
        let steps = vec![lib_step("dcv", true, true), lib_step("temp", false, false)];
        let out =
            console::strip_ansi_codes(&render_step_list(row("ut61eplus"), &steps)).into_owned();
        assert!(out.contains("\u{2713} dcv"), "{out}");
        assert!(out.contains("\u{b7} temp"), "{out}");
        assert!(out.contains("gate"), "{out}");
        assert!(out.contains("1 of 2 steps still unverified."), "{out}");
        assert!(
            out.contains("dmm-cli --device ut61eplus capture --unverified"),
            "{out}"
        );
    }

    /// The mock declares no steps and has no link to detect a meter on;
    /// a meter whose detection nothing has confirmed gets the line without
    /// a mark.
    #[test]
    fn the_listing_says_what_a_device_lacks() {
        let out = console::strip_ansi_codes(&render_step_list(row("mock"), &[])).into_owned();
        assert!(
            out.contains("This device declares no capture steps."),
            "{out}"
        );
        assert!(!out.contains(DETECTION_STEP_ID), "{out}");
        assert!(out.contains(FREEFORM_STEP_ID), "{out}");

        let ut8803 = dmm_lib::protocol::registry::find_device("ut8803").unwrap();
        assert!(ut8803.detection_verified.is_empty());
        assert_eq!(detection_confirmed(ut8803), "");
        let confirmed = detection_confirmed(ut61eplus());
        let links = ut61eplus().detection_verified.join(", ");
        assert_eq!(
            confirmed,
            format!(" (\u{2713} over {links}; --unverified skips it there)")
        );
    }

    /// A fully verified list has nothing to ask for.
    #[test]
    fn text_listing_omits_the_ask_when_nothing_is_unverified() {
        let steps = vec![lib_step("dcv", true, false)];
        let out =
            console::strip_ansi_codes(&render_step_list(row("ut61eplus"), &steps)).into_owned();
        assert!(out.contains("0 of 1 steps still unverified."), "{out}");
        assert!(!out.contains("--unverified\n"), "{out}");
    }

    /// The real list is the one reporters see: the UT61E+ is verified hardware,
    /// so `--unverified` must leave it something smaller than the whole run.
    #[test]
    fn unverified_count_is_a_subset_of_the_ut61eplus_steps() {
        let steps = (ut61eplus().new_protocol)().capture_steps();
        let unverified = unverified_count(&steps);
        assert!(unverified < steps.len(), "{unverified} of {}", steps.len());
    }

    #[test]
    fn no_filter_accepts_everything() {
        let steps = (ut61eplus().new_protocol)().capture_steps();
        assert!(validate_step_filter(&None, &steps).is_ok());
    }
}
