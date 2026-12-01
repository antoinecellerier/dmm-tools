//! The capture steps of the HP-7200-APP and HP-770HC-APP, one list for the
//! two, worded from their manuals (HP-7200-APP p.1; HP-770HC-APP p.1–2).
//!
//! One HP-7200-APP has run the list (2026-11-03), and one HP-770HC-APP-C
//! (2026-11-17), which stands for the HP-770HC-APP here; no plain
//! HP-770HC-APP has (ailink verification.md). A step is verified when every
//! model that can take it has confirmed it. A step not both models can take
//! names the one that can and says to skip it on the other. The keys are SEL
//! on the HP-7200-APP and SELECT on the HP-770HC-APP, so a shared step names
//! both.
//!
//! - **HP-7200-APP.** The dial, as the manual's panel drawing shows it, runs
//!   OFF, V≂, Ω (with diode, continuity and capacitance), Hz, °C/°F, NCV,
//!   60A≂, 400A≂ (600A≂ on our meter). Held for over 2 s, HOLD lights the lamp and backlight
//!   (item 6), so every step presses it briefly.
//! - **HP-770HC-APP.** Its dial adds mV≂, hFE and µA≂, mA≂, A≂ and 600A≂ in
//!   place of the clamp positions (§7). The panel drawing's labels are not
//!   legible, so the order these steps take is not the dial's. RANGE leaves
//!   auto-ranging, and held for over 2 s returns to it (item 7). Held for
//!   over 2 s, REL▲ ends the Bluetooth output (item 8), so every step
//!   presses REL briefly.
//!
//! After the gate, which reads V≂ and Ω, the run goes back to V≂ for AC
//! volts and the keys, then on through the shared positions, leads in until
//! the temperature steps and out from there, ending at each meter's current
//! positions with nothing connected. SEL/SELECT picks a position's functions
//! and DC or AC; Hz/Duty switches to frequency or duty cycle on ACV, ACA and
//! Hz. Continuity lights a sign of its own on the HP-7200-APP (spec §4.2),
//! so it reads as Continuity.

use crate::flags::Flag;
use crate::protocol::steps::{self, Ohms, Volts};
use crate::protocol::{CaptureStep, Expect, Need};

const HOLD_ON: &[(Flag, bool)] = &[(Flag::Hold, true)];
const REL_ON: &[(Flag, bool)] = &[(Flag::Rel, true)];
const MAX_ON: &[(Flag, bool)] = &[(Flag::Max, true), (Flag::Min, false)];
const MIN_ON: &[(Flag, bool)] = &[(Flag::Min, true), (Flag::Max, false)];
const MAX_MIN_ON: &[(Flag, bool)] = &[(Flag::Max, true), (Flag::Min, true)];
const MANUAL_RANGE: &[(Flag, bool)] = &[(Flag::AutoRange, false)];
const AUTO_RANGE: &[(Flag, bool)] = &[(Flag::AutoRange, true)];

pub(super) fn steps() -> Vec<CaptureStep> {
    let [dcv, dcv_short, dcv_negative, ohm_ol, ohm_body, ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic(
            "dcv",
            "Leads in V and COM: set the dial to V≂ and press SEL/SELECT until DC shows, leads \
             open",
        ),
        Ohms::Symbol,
        CaptureStep::basic(
            "ohm_ol",
            "Set the dial to Ω and press SEL/SELECT until Ω shows without the diode, \
             continuity or capacitance symbol, leads open (over-range, OL shows)",
        ),
    )
    // Both meters ran the gate.
    .map(CaptureStep::verified);
    vec![
        dcv,
        dcv_short,
        dcv_negative,
        ohm_ol,
        ohm_body,
        ohm_short,
        // V≂: AC, its Hz/Duty, and the keys.
        CaptureStep::basic(
            "acv",
            "Set the dial back to V≂ and press SEL/SELECT until AC shows; leads on a \
             low-voltage AC source such as a transformer's output (skip if none)",
        )
        .expect(Expect::mode("AC V"))
        .verified(),
        CaptureStep::basic("acv_hz", "V≂ position, AC: press Hz/Duty until Hz shows")
            .expect(Expect::mode("Hz"))
            .verified(),
        CaptureStep::basic("acv_duty", "V≂ position, AC: press Hz/Duty until % shows")
            .expect(Expect::mode("Duty %"))
            .verified(),
        CaptureStep::basic(
            "hold",
            "V≂ position: press Hz/Duty until V shows and SEL/SELECT until DC shows, leads \
             open; press HOLD briefly (DH shows), then Enter. Press HOLD briefly again \
             afterwards.",
        )
        .wait_for_enter()
        .expect(Expect::mode("DC V").flags(HOLD_ON))
        .verified(),
        CaptureStep::basic(
            "rel",
            "DC V: press REL briefly (the REL▲ key on an HP-770HC-APP; △ or REL shows), then \
             Enter. Press REL briefly again afterwards.",
        )
        .wait_for_enter()
        .expect(Expect::mode("DC V").flags(REL_ON))
        .verified(),
        CaptureStep::basic("max", "DC V: press MAX/MIN until MAX shows, then Enter.")
            .wait_for_enter()
            .expect(Expect::mode("DC V").flags(MAX_ON))
            .verified(),
        CaptureStep::basic(
            "min",
            "MAX/MIN: press MAX/MIN until MIN shows, then Enter. On an HP-7200-APP, press \
             MAX/MIN for over 2 seconds afterwards to leave it.",
        )
        .wait_for_enter()
        .expect(Expect::mode("DC V").flags(MIN_ON))
        .verified(),
        CaptureStep::basic(
            "maxmin",
            "MAX/MIN (HP-770HC-APP only; skip if your meter lacks it): press MAX/MIN until \
             MAX-MIN shows, then Enter. Press MAX/MIN for over 2 seconds afterwards to leave \
             it.",
        )
        .wait_for_enter()
        .expect(Expect::mode("DC V").flags(MAX_MIN_ON))
        .verified(),
        CaptureStep::basic(
            "range",
            "DC V (HP-770HC-APP only; skip if your meter lacks it): press RANGE briefly (Auto \
             goes off), then Enter.",
        )
        .wait_for_enter()
        .expect(Expect::mode("DC V").flags(MANUAL_RANGE))
        .verified(),
        CaptureStep::basic(
            "range_auto",
            "DC V (HP-770HC-APP only; skip if your meter lacks it): hold RANGE for over 2 \
             seconds until Auto shows, then Enter.",
        )
        .wait_for_enter()
        .expect(Expect::mode("DC V").flags(AUTO_RANGE))
        .verified(),
        // mV≂.
        CaptureStep::basic(
            "mv_dc",
            "Set the dial to mV≂ and press SELECT until DC shows, leads open (HP-770HC-APP \
             only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC V"))
        .verified(),
        CaptureStep::basic(
            "mv_ac",
            "mV≂ position: press SELECT until AC shows, leads open (HP-770HC-APP only; skip if \
             your meter lacks it)",
        )
        .expect(Expect::mode("AC V"))
        .verified(),
        // Ω position: continuity, diode, capacitance.
        CaptureStep::basic(
            "cont",
            "Set the dial to Ω and press SEL/SELECT until the continuity symbol shows; touch \
             the probe tips together",
        )
        .needs(&[Need::ShortedLeads])
        .expect(Expect::mode("Continuity"))
        .verified(),
        CaptureStep::basic(
            "diode",
            "Ω position: press SEL/SELECT until the diode symbol shows, leads open",
        )
        .expect(Expect::mode("Diode"))
        .verified(),
        CaptureStep::basic(
            "cap",
            "Ω position: press SEL/SELECT until the capacitance symbol shows, leads open",
        )
        .expect(Expect::mode("Capacitance"))
        .verified(),
        // hFE.
        CaptureStep::basic(
            "hfe",
            "Set the dial to hFE and insert a transistor's emitter, base and collector in the \
             matching holes of the hFE socket for its type, NPN or PNP (HP-770HC-APP only; \
             skip if your meter lacks it, or if you have no transistor)",
        )
        .needs(&[Need::Transistor])
        .expect(Expect::mode("hFE"))
        .verified(),
        // Hz.
        CaptureStep::basic(
            "hz",
            "Remove any transistor and set the dial to Hz, leads open",
        )
        .expect(Expect::mode("Hz"))
        .verified(),
        CaptureStep::basic("hz_duty", "Hz position: press Hz/Duty until % shows")
            .expect(Expect::mode("Duty %"))
            .verified(),
        // °C/°F.
        CaptureStep::basic(
            "temp_c",
            "Remove the test leads, set the dial to °C/°F and plug a thermocouple's + into the \
             jack marked T+ and its − into COM (the temperature jacks); press SEL/SELECT until \
             °C shows",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°C"))
        .verified(),
        CaptureStep::basic(
            "temp_f",
            "°C/°F position (temperature): press SEL/SELECT until °F shows",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°F"))
        .verified(),
        // NCV.
        CaptureStep::basic(
            "ncv_idle",
            "Remove the thermocouple and set the dial to NCV, away from any wiring",
        )
        .expect(Expect::mode("NCV"))
        .verified(),
        CaptureStep::basic(
            "ncv",
            "NCV: hold the meter's NCV detection area (the tips of the clamp jaws on an \
             HP-7200-APP, the top of the meter on an HP-770HC-APP) near a live wire without \
             touching it, then Enter.",
        )
        .needs(&[Need::LiveWire])
        .wait_for_enter()
        .expect(Expect::mode("NCV"))
        .verified(),
        // The HP-770HC-APP's current positions, nothing connected.
        CaptureStep::basic(
            "ua_dc",
            "Set the dial to µA≂ and press SELECT until DC shows, nothing connected \
             (HP-770HC-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "ua_ac",
            "µA≂ position: press SELECT until AC shows, nothing connected (HP-770HC-APP only; \
             skip if your meter lacks it)",
        )
        .expect(Expect::mode("AC A"))
        .verified(),
        CaptureStep::basic(
            "ma_dc",
            "Set the dial to mA≂ and press SELECT until DC shows, nothing connected \
             (HP-770HC-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "ma_ac",
            "mA≂ position: press SELECT until AC shows, nothing connected (HP-770HC-APP only; \
             skip if your meter lacks it)",
        )
        .expect(Expect::mode("AC A"))
        .verified(),
        CaptureStep::basic(
            "a_dc",
            "Set the dial to A≂ and press SELECT until DC shows, nothing connected \
             (HP-770HC-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "a_ac",
            "A≂ position: press SELECT until AC shows, nothing connected (HP-770HC-APP only; \
             skip if your meter lacks it)",
        )
        .expect(Expect::mode("AC A"))
        .verified(),
        CaptureStep::basic(
            "a600_dc",
            "Set the dial to 600A≂ and press SELECT until DC shows, no clamp adapter connected \
             (HP-770HC-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "a600_ac",
            "600A≂ position: press SELECT until AC shows, no clamp adapter connected \
             (HP-770HC-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("AC A"))
        .verified(),
        // The HP-7200-APP's 60A≂ and its high current position, 400A≂ in the
        // manual and 600A≂ on our meter, nothing in the jaws.
        CaptureStep::basic(
            "dca_60a",
            "Set the dial to 60A≂ and press SEL until DC shows, nothing in the jaws \
             (HP-7200-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "aca_60a",
            "60A≂ position: press SEL until AC shows, nothing in the jaws (HP-7200-APP only; \
             skip if your meter lacks it)",
        )
        .expect(Expect::mode("AC A"))
        .verified(),
        CaptureStep::basic(
            "aca_load",
            "60A≂ position, AC: close the jaws around one insulated conductor carrying AC \
             current, such as a line splitter's loop, fingers behind the jaw guard, then Enter. \
             Never open a cord to reach one (HP-7200-APP only; skip if your meter lacks it, or \
             if you have none).",
        )
        .wait_for_enter()
        .expect(Expect::mode("AC A"))
        .verified(),
        CaptureStep::basic(
            "aca_hz",
            "60A≂ position, AC: press Hz/Duty until Hz shows (HP-7200-APP only; skip if your \
             meter lacks it)",
        )
        .expect(Expect::mode("Hz"))
        .verified(),
        CaptureStep::basic(
            "aca_duty",
            "60A≂ position, AC: press Hz/Duty until % shows (HP-7200-APP only; skip if your \
             meter lacks it)",
        )
        .expect(Expect::mode("Duty %"))
        .verified(),
        CaptureStep::basic(
            "dca_high",
            "Set the dial to 400A≂ (600A≂ on some units) and press SEL until DC shows, \
             nothing in the jaws (HP-7200-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "aca_high",
            "400A≂ or 600A≂ position: press SEL until AC shows, nothing in the jaws \
             (HP-7200-APP only; skip if your meter lacks it)",
        )
        .expect(Expect::mode("AC A"))
        .verified(),
    ]
    .into_iter()
    .map(|step| {
        if ONLY.iter().any(|(id, _)| *id == step.id) {
            step.wait_for_enter()
        } else {
            step
        }
    })
    .collect()
}

const HP7200: &str = "HP-7200-APP";
const HP770HC: &str = "HP-770HC-APP";
#[cfg(test)]
const MODELS: [&str; 2] = [HP7200, HP770HC];

/// The steps not both models can take, and the models that can; every
/// other step is for both.
///
/// Each waits for Enter. One list serves the two models and the tool
/// cannot tell them apart, so the reading such a step expects may be one
/// another model shows too: run on an HP-7200-APP, the HP-770HC-APP's mV
/// step took the DC mV left from the MAX/MIN steps (2026-11-03).
const ONLY: &[(&str, &[&str])] = &[
    ("maxmin", &[HP770HC]),
    ("range", &[HP770HC]),
    ("range_auto", &[HP770HC]),
    ("mv_dc", &[HP770HC]),
    ("mv_ac", &[HP770HC]),
    ("hfe", &[HP770HC]),
    ("ua_dc", &[HP770HC]),
    ("ua_ac", &[HP770HC]),
    ("ma_dc", &[HP770HC]),
    ("ma_ac", &[HP770HC]),
    ("a_dc", &[HP770HC]),
    ("a_ac", &[HP770HC]),
    ("a600_dc", &[HP770HC]),
    ("a600_ac", &[HP770HC]),
    ("dca_60a", &[HP7200]),
    ("aca_60a", &[HP7200]),
    ("aca_load", &[HP7200]),
    ("aca_hz", &[HP7200]),
    ("aca_duty", &[HP7200]),
    ("dca_high", &[HP7200]),
    ("aca_high", &[HP7200]),
];

/// The models that take step `id`.
#[cfg(test)]
fn models_of(id: &str) -> &'static [&'static str] {
    ONLY.iter()
        .find(|(only, _)| *only == id)
        .map_or(&MODELS[..], |(_, models)| models)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mode the decoder names has a step that expects it; hFE is on
    /// the HP-770HC-APP's dial alone (spec §6).
    #[test]
    fn every_mode_is_reached() {
        let steps = steps();
        let expected: Vec<&str> = steps.iter().filter_map(|s| s.expect?.mode).collect();
        for mode in [
            "DC V",
            "AC V",
            "DC A",
            "AC A",
            "Ω",
            "Continuity",
            "Capacitance",
            "Hz",
            "Duty %",
            "°C",
            "°F",
            "hFE",
            "Diode",
            "NCV",
        ] {
            assert!(expected.contains(&mode), "{mode}");
        }
    }

    /// Every step is verified: each meter that takes it confirmed it.
    #[test]
    fn the_gate_leads_and_every_step_is_verified() {
        let steps = steps();
        assert!(steps[..6].iter().all(|s| s.gate));
        assert!(steps[6..].iter().all(|s| !s.gate));
        let verified: Vec<&str> = steps.iter().filter(|s| s.verified).map(|s| s.id).collect();
        assert_eq!(verified.len(), steps.len());
        assert!(steps.iter().all(|s| s.command.is_none()), "no remote keys");
        let mut ids: Vec<&str> = steps.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), steps.len(), "ids are unique");
    }

    /// Never the leads on mains: a live wire is for the NCV step alone.
    #[test]
    fn only_the_ncv_step_needs_a_live_wire() {
        let live: Vec<&str> = steps()
            .iter()
            .filter(|s| s.needs.contains(&Need::LiveWire))
            .map(|s| s.id)
            .collect();
        assert_eq!(live, ["ncv"]);
    }

    /// Held, HOLD lights the HP-7200-APP's lamp and backlight (its manual
    /// p.1 item 6): it is only pressed briefly.
    #[test]
    fn hold_is_pressed_briefly() {
        for step in steps() {
            if step.instruction.contains("press HOLD") {
                assert!(step.instruction.contains("HOLD briefly"), "{}", step.id);
            }
        }
    }

    /// Held, REL▲ ends the HP-770HC-APP's Bluetooth output (its manual §2
    /// item 8): it is only pressed briefly.
    #[test]
    fn rel_is_pressed_briefly() {
        for step in steps() {
            if step.instruction.contains("press REL") {
                assert!(step.instruction.contains("REL briefly"), "{}", step.id);
            }
            assert!(!step.instruction.contains("hold REL"), "{}", step.id);
        }
    }

    /// A position or key not every model has names the models that have
    /// it, and says to skip the step on the others.
    #[test]
    fn model_only_steps_name_their_models() {
        // Each waits for Enter, so a reading another model shows too is not
        // taken for it.
        for step in steps() {
            let only = ONLY.iter().any(|(id, _)| *id == step.id);
            assert!(!only || step.wait_for_enter, "{}", step.id);
        }
        let steps = steps();
        for (id, _) in ONLY {
            assert!(steps.iter().any(|s| s.id == *id), "{id} is a step");
        }
        for step in steps {
            let at = step.instruction;
            match ONLY.iter().find(|(id, _)| *id == step.id) {
                Some((_, models)) => {
                    let says = format!(
                        "({} only; skip if your meter lacks it",
                        models.join(" and ")
                    );
                    assert!(at.contains(&says), "{}: {at}", step.id);
                }
                None => assert!(!at.contains(" only;"), "{}: {at}", step.id),
            }
        }
    }

    /// The thermocouple comes out before anything else happens on every
    /// model's run: the first step after `temp_f` that a model takes tells
    /// it to remove the thermocouple.
    #[test]
    fn every_model_removes_the_thermocouple_after_temp_f() {
        let steps = steps();
        for model in MODELS {
            let path: Vec<&CaptureStep> = steps
                .iter()
                .filter(|s| models_of(s.id).contains(&model))
                .collect();
            let temp_f = path.iter().position(|s| s.id == "temp_f").expect("temp_f");
            let next = path.get(temp_f + 1).expect("a step after temp_f");
            assert!(
                next.instruction.starts_with("Remove the thermocouple"),
                "{model}: {}",
                next.id
            );
        }
    }
}
