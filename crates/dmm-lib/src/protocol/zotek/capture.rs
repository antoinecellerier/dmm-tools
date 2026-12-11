//! Capture steps per layout: what each layout's annunciators can show,
//! worded for the meter the layout is named for.
//!
//! Only the ZT-5B's steps have run on a meter (issue #31). The keys are the manuals'
//! (`docs/research/zotek/reverse-engineered-protocol.md` §1 lists them).
//! After them come the remote keys the layout's entry offers (spec §8.2),
//! each sent once from a state it would change. A key whose instruction, or
//! the step before, names that state waits for it, so neither a key sent
//! before the meter is set up (#45) nor the step before's cleanup passes for
//! its effect; one that acts from anywhere goes out at once.

use super::layout::Layout;
use crate::flags::Flag;
use crate::protocol::steps::{self, Ohms, Volts};
use crate::protocol::{CaptureStep, Expect, Need, ValueExpect, command};

pub(super) fn steps(layout: &Layout) -> Vec<CaptureStep> {
    let (mut steps, keys) = match layout.type_byte {
        3 => (zt300ab(), zt300ab_keys()),
        4 => (zt5566se(), zt5566se_keys()),
        1 => (zt5bq(), zt5bq_keys()),
        2 => (zt5b(), zt5b_keys()),
        _ => return Vec::new(),
    };
    // A key leaves the meter wherever the key put it, which no manual step
    // starts from, so the keys go last.
    steps.extend(keys);
    steps
}

const HOLD_ON: &[(Flag, bool)] = &[(Flag::Hold, true)];
const HOLD_OFF: &[(Flag, bool)] = &[(Flag::Hold, false)];
const REL_ON: &[(Flag, bool)] = &[(Flag::Rel, true)];
const MAX_MIN_OFF: &[(Flag, bool)] = &[(Flag::Max, false), (Flag::Min, false)];
const HOLD_MAX_MIN_OFF: &[(Flag, bool)] =
    &[(Flag::Hold, false), (Flag::Max, false), (Flag::Min, false)];

/// The ZT-300AB's dial runs OFF, AUTO, V, mV, Ω, Hz %, A, mA, µA; SEL steps
/// AC/DC and each position's other functions, and a long press enters NCV
/// (ZT-300AB manual p.9, p.11-12). AUTO picks voltage, resistance or
/// continuity by what the leads touch (p.12, p.14). Hz % gives frequency,
/// then duty, on the V, mV and Hz % positions (p.10, p.18-19); held, it
/// switches Bluetooth, so no step holds it. MAX/MIN toggles MAX and MIN, and
/// a dial turn ends manual range (p.10). Temperature is SEL twice on mV, and
/// SEL again toggles °C/°F (p.19). Current goes in the 10A jack or the mAµA
/// one (p.13, p.15). The gate first, then the dial one way round.
fn zt300ab() -> Vec<CaptureStep> {
    let [dcv, dcv_short, dcv_negative, ohm_ol, ohm_body, ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic("dcv", "Set the dial to V and press SEL until DC shows"),
        Ohms::Word,
        CaptureStep::basic(
            "ohm_ol",
            "Set the dial to Ω with open leads (should show 0L)",
        ),
    );
    vec![
        dcv,
        dcv_short,
        dcv_negative,
        ohm_ol,
        ohm_body,
        ohm_short,
        // The AUTO position shows Auto across the digits until it sees a
        // voltage or a resistance (manual p.12, p.14). Which annunciators
        // light beside it is undocumented, so only the value is checked.
        CaptureStep::basic(
            "auto_idle",
            "Set the dial to AUTO with open leads (the display shows Auto)",
        )
        .expect(Expect::new().value(crate::protocol::ValueExpect::NoReading)),
        CaptureStep::basic(
            "auto_dcv",
            "AUTO position: hold the leads on a battery or any DC source above 0.8 V \
             (DC V shows)",
        )
        .needs(&[Need::DcSource])
        .expect(Expect::mode("DC V")),
        CaptureStep::basic(
            "auto_ohm",
            "AUTO position: hold one probe tip between the fingers of each hand \
             (resistance shows)",
        )
        .expect(Expect::mode("Ω")),
        CaptureStep::basic(
            "auto_cont",
            "AUTO position: touch the probe tips together (continuity shows)",
        )
        .needs(&[Need::ShortedLeads])
        .expect(Expect::mode("Continuity")),
        // REL, MAX/MIN, HOLD and RANGE each leave a state of their own, and
        // the next step's clean-up another, so these capture on Enter.
        CaptureStep::basic(
            "rel",
            "Set the dial to V and press SEL until DC shows, then press REL (Δ shows), then \
             Enter. Press REL again afterwards.",
        )
        .wait_for_enter()
        .expect(Expect::new().flags(REL_ON)),
        // Which of MAX and MIN the first press lands on is not documented.
        CaptureStep::basic(
            "max_min",
            "DC V: press MAX/MIN once (MAX or MIN shows), then Enter.",
        )
        .wait_for_enter(),
        CaptureStep::basic(
            "max_min_again",
            "DC V: press MAX/MIN again (it toggles between MAX and MIN, so the other one \
             shows), then Enter. Hold MAX/MIN for 2 s afterwards.",
        )
        .wait_for_enter(),
        CaptureStep::basic(
            "hold",
            "DC V: press HOLD (HOLD shows), then Enter. Press HOLD again afterwards.",
        )
        .wait_for_enter()
        .expect(Expect::new().flags(HOLD_ON)),
        CaptureStep::basic(
            "manual_range",
            "DC V: press RANGE (MANUAL shows), then Enter. Turn the dial off V and back \
             afterwards (that ends manual range).",
        )
        .wait_for_enter(),
        CaptureStep::basic("acv", "V position: press SEL until AC shows")
            .expect(Expect::mode("AC V")),
        CaptureStep::basic("hz", "V position, AC: press Hz % for frequency")
            .expect(Expect::mode("Hz")),
        CaptureStep::basic("duty", "V position: press Hz % again for duty cycle (%)")
            .expect(Expect::mode("Duty %")),
        CaptureStep::basic("dcmv", "Set the dial to mV and press SEL until DC shows")
            .expect(Expect::mode("DC mV")),
        CaptureStep::basic("acmv", "mV position: press SEL until AC shows")
            .expect(Expect::mode("AC mV")),
        CaptureStep::basic(
            "temp",
            "mV position: press SEL until °C shows (temperature; K-type thermocouple, \
             if available)",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°C")),
        CaptureStep::basic(
            "temp_f",
            "Temperature: press SEL for °F (K-type thermocouple, if available)",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°F")),
        CaptureStep::basic(
            "hz_mv",
            "mV position: press SEL until AC shows, then Hz % for frequency",
        )
        .expect(Expect::mode("Hz")),
        CaptureStep::basic(
            "duty_mv",
            "mV position: press Hz % again for duty cycle (%)",
        )
        .expect(Expect::mode("Duty %")),
        CaptureStep::basic(
            "cont",
            "Set the dial to Ω and press SEL for continuity; touch the probe tips together",
        )
        .needs(&[Need::ShortedLeads])
        .expect(Expect::mode("Continuity")),
        CaptureStep::basic("diode", "Ω position: press SEL again for diode, leads open")
            .expect(Expect::mode("Diode")),
        CaptureStep::basic("cap", "Ω position: press SEL again for capacitance")
            .expect(Expect::mode("Capacitance")),
        // The manual's own sequence for this position (p.18); it does not
        // say what the position shows before the presses.
        CaptureStep::basic(
            "hz_dial",
            "Set the dial to Hz %, then press SEL for AC V and Hz % for frequency",
        )
        .expect(Expect::mode("Hz")),
        CaptureStep::basic("duty_dial", "Hz % position: press Hz % for duty cycle (%)")
            .expect(Expect::mode("Duty %")),
        CaptureStep::basic(
            "ncv",
            "Hold SEL/NCV for NCV, then hold the meter near a live mains wire",
        )
        .needs(&[Need::LiveWire])
        .expect(Expect::mode("NCV").value(crate::protocol::ValueExpect::NcvDetected)),
        CaptureStep::basic(
            "dca",
            "Set the dial to A, red lead in the 10A jack, and press SEL until DC shows",
        )
        .expect(Expect::mode("DC A")),
        CaptureStep::basic("aca", "A position: press SEL for AC").expect(Expect::mode("AC A")),
        CaptureStep::basic(
            "dcma",
            "Set the dial to mA, red lead in the mAµA jack, and press SEL until DC shows",
        )
        .expect(Expect::mode("DC mA")),
        CaptureStep::basic("acma", "mA position: press SEL for AC").expect(Expect::mode("AC mA")),
        CaptureStep::basic(
            "dcua",
            "Set the dial to µA (red lead in the mAµA jack) and press SEL until DC shows",
        )
        .expect(Expect::mode("DC µA")),
        CaptureStep::basic("acua", "µA position: press SEL for AC").expect(Expect::mode("AC µA")),
    ]
}

/// The ZT-5566SE has a button per function rather than a dial: V~/⎓ Hz,
/// mV~/⎓ Hz, Ω, capacitance, diode/continuity and A~/⎓ mA~/⎓, then HOLD,
/// MAX/MIN, REL and VOL/RANGE, whose knob picks a range (ZT-5566SE manual
/// p.11-12). Its secondary display shows the frequency in V and the duty
/// cycle in Hz; the V button reaches frequency for AC above 36 V, the mV
/// button below it (p.11, p.21). MAX/MIN records both, and a long press
/// leaves it; no way to show MIN alone is documented (p.12). It has no
/// temperature, NCV or peak key, though the layout has a PEAK bit (spec
/// §7.4); its °C/°F button is for the knob's room temperature (p.13).
fn zt5566se() -> Vec<CaptureStep> {
    let [dcv, dcv_short, dcv_negative, ohm_ol, ohm_body, ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic("dcv", "Press the V~/⎓ Hz button until DC V shows"),
        Ohms::Word,
        CaptureStep::basic(
            "ohm_ol",
            "Press the Ω button with open leads (should show 0L)",
        ),
    );
    vec![
        dcv,
        dcv_short,
        dcv_negative,
        ohm_ol,
        ohm_body,
        ohm_short,
        CaptureStep::basic(
            "acv",
            "Press the V~/⎓ Hz button until AC V shows; the secondary display shows the frequency",
        )
        .expect(Expect::mode("AC V")),
        CaptureStep::basic(
            "hz",
            "Press the V~/⎓ Hz button until Hz shows; the secondary display shows the duty cycle",
        )
        .expect(Expect::mode("Hz")),
        CaptureStep::basic(
            "rel",
            "Press the V~/⎓ Hz button until DC V shows, then press REL (REL shows), then \
             Enter. Press REL again afterwards.",
        )
        .wait_for_enter()
        .expect(Expect::new().flags(REL_ON)),
        CaptureStep::basic("max_min", "DC V: press MAX/MIN, then Enter.").wait_for_enter(),
        // Whether a second press steps between MAX and MIN is open
        // (`verification.md`, Keys and commands): the manual only says a
        // press records both and a long press exits (p.12).
        CaptureStep::basic(
            "max_min_again",
            "DC V: press MAX/MIN again, then Enter (any change, or none, is a valid result). \
             Long-press MAX/MIN afterwards (that exits).",
        )
        .wait_for_enter(),
        CaptureStep::basic(
            "hold",
            "DC V: press HOLD (HOLD shows), then Enter. Press HOLD again afterwards.",
        )
        .wait_for_enter()
        .expect(Expect::new().flags(HOLD_ON)),
        CaptureStep::basic(
            "manual_range",
            "DC V: press VOL/RANGE and turn the knob one step (MANU shows), then Enter.",
        )
        .wait_for_enter(),
        CaptureStep::basic("dcmv", "Press the mV~/⎓ Hz button until DC mV shows")
            .expect(Expect::mode("DC mV")),
        CaptureStep::basic("acmv", "Press the mV~/⎓ Hz button until AC mV shows")
            .expect(Expect::mode("AC mV")),
        CaptureStep::basic(
            "hz_mv",
            "Press the mV~/⎓ Hz button until Hz shows (for AC below 36 V); the secondary \
             display shows the duty cycle",
        )
        .expect(Expect::mode("Hz")),
        CaptureStep::basic(
            "cont",
            "Press the diode/continuity button for continuity; touch the probe tips together",
        )
        .needs(&[Need::ShortedLeads])
        .expect(Expect::mode("Continuity")),
        CaptureStep::basic(
            "diode",
            "Press the diode/continuity button again for diode, leads open",
        )
        .expect(Expect::mode("Diode")),
        CaptureStep::basic("cap", "Press the capacitance button")
            .expect(Expect::mode("Capacitance")),
        CaptureStep::basic(
            "dca",
            "Press the A~/⎓ mA~/⎓ button until DC A shows (leads in the A jack)",
        )
        .expect(Expect::mode("DC A")),
        CaptureStep::basic("aca", "Press the A~/⎓ mA~/⎓ button until AC A shows")
            .expect(Expect::mode("AC A")),
        CaptureStep::basic(
            "dcma",
            "Press the A~/⎓ mA~/⎓ button until DC mA shows (leads in the mA jack)",
        )
        .expect(Expect::mode("DC mA")),
        CaptureStep::basic("acma", "Press the A~/⎓ mA~/⎓ button until AC mA shows")
            .expect(Expect::mode("AC mA")),
    ]
}

/// The ZT-5BQ clamp is auto-ranging: with open leads it shows Auto, and it
/// takes V above 0.8 V and Ω or continuity by what the leads touch; its
/// panel legend lists continuity under AUTO (ZT-5BQ manual p.1/-1-, -4-,
/// p.2/-5-). Its jaw is the only current input, AC only (p.2/-5-).
/// Power/Select steps continuity/diode, then capacitance (p.2/-5-); the
/// temperature section says one press, then one more for °F (p.2/-6-), so
/// that step presses until °C shows. The manual never says how to get back
/// to Auto from these, so they run together and the Auto steps start "back
/// at Auto". Hz/NCV gives frequency, and held over 2 s NCV, which one page
/// ends on release and the other toggles (p.1/-4-, p.2/-6-); in NCV the
/// red probe tells the live wire from neutral (p.2/-6-), which no step asks
/// for: it means touching a mains conductor. The side button
/// gives HOLD, then INRUSH, and PEAK HOLD with the leads in, on one press
/// or two as the pages disagree (p.1/-4-, p.2/-6-). The layout's REL and %
/// have no documented key.
///
/// Shorted leads read as continuity and open leads as Auto, so the gate
/// keeps DC V, the reversed source and the body resistance, and takes its
/// OL from the diode with open leads.
fn zt5bq() -> Vec<CaptureStep> {
    let [dcv, _dcv_short, dcv_negative, _ohm_ol, ohm_body, _ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic(
            "dcv",
            "Hold the leads on a battery or any DC source above 0.8 V (DC V shows)",
        )
        .needs(&[Need::DcSource]),
        Ohms::Auto,
        CaptureStep::basic("ohm_ol", "unused"),
    );
    vec![
        dcv,
        dcv_negative,
        ohm_body,
        CaptureStep::basic(
            "diode_ol",
            "Press Power/Select once for continuity/diode, leads open (should show 0L)",
        )
        .gate()
        .expect(Expect::new().value(ValueExpect::Overload)),
        CaptureStep::basic(
            "cont",
            "Continuity/diode (Power/Select once from Auto): touch the probe tips together",
        )
        .needs(&[Need::ShortedLeads]),
        CaptureStep::basic(
            "cap",
            "Press Power/Select once more for capacitance (twice from Auto), leads open",
        )
        .expect(Expect::mode("Capacitance")),
        CaptureStep::basic(
            "temp",
            "Press Power/Select until °C shows (temperature; K-type thermocouple, if available)",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°C")),
        CaptureStep::basic(
            "temp_f",
            "Temperature: press Power/Select for °F (K-type thermocouple, if available)",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°F")),
        CaptureStep::basic(
            "auto_idle",
            "Leads open, back at Auto: the display shows Auto",
        )
        .expect(Expect::new().value(ValueExpect::NoReading)),
        // The legend is the only source for this, and too coarse a print
        // to pin the annunciators on.
        CaptureStep::basic(
            "auto_cont",
            "At Auto: touch the probe tips together (continuity is picked by itself)",
        )
        .needs(&[Need::ShortedLeads]),
        CaptureStep::basic(
            "acv",
            "Hold the leads on a low-voltage AC source above 0.8 V, such as a transformer's \
             output (AC V shows)",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("AC V")),
        CaptureStep::basic(
            "hz",
            "Leads on the AC source: press Hz/NCV once for its frequency",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("Hz")),
        CaptureStep::basic(
            "ncv",
            "Leads off the source: hold Hz/NCV down over 2 s for NCV and keep holding it \
             near a live mains wire",
        )
        .needs(&[Need::LiveWire])
        .expect(Expect::mode("NCV").value(ValueExpect::NcvDetected)),
        CaptureStep::basic(
            "aca",
            "Leads out: clamp the jaw around one wire carrying AC current",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("AC A")),
        CaptureStep::basic(
            "hz_a",
            "Jaw on the AC current, leads out: press Hz/NCV once for its frequency",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("Hz")),
        CaptureStep::basic(
            "hold",
            "AC A: press the side HOLD button once (HOLD shows), then Enter.",
        )
        .wait_for_enter()
        .expect(Expect::new().flags(HOLD_ON)),
        CaptureStep::basic(
            "inrush",
            "Press the side HOLD button again for INRUSH, leads out (INRUSH shows, and \
             dashes until a motor starts), then Enter.",
        )
        .wait_for_enter()
        .expect(Expect::mode("Inrush")),
        CaptureStep::basic(
            "peak",
            "Leads on a DC source above 0.8 V: press the side HOLD button until PEAK HOLD \
             shows, then Enter. Press it until PEAK HOLD clears afterwards.",
        )
        .needs(&[Need::DcSource])
        .wait_for_enter()
        .expect(Expect::mode("DC V peak")),
    ]
}

/// The ZT-5B is auto-only: with open leads it shows Auto, and it takes V
/// above 0.8 V, Ω and current by what the leads touch (ZT-5B manual
/// p.1/-1-, -3-, -4-, p.2/-5-). SEL steps continuity/diode, capacitance,
/// frequency and temperature, one to four presses (p.1/-4-, p.2/-5-, -6-);
/// held, it gives NCV while held, never with a lead in the A mA jack
/// (p.1/-3-, p.2/-5-). H/ZERO holds, and in capacitance clears the reading
/// (p.1/-3-). The manual has no °F key, and never says how to get back to
/// Auto from a SEL mode; a ZT-5B's SEL steps on through °C and °F to Auto
/// (spec §8.2), so the SEL steps run together and `auto_idle` presses SEL
/// on to Auto. The gate as the ZT-5BQ's, for the same reason.
/// No step checks the over-voltage warning (spec §7.3): community captures
/// have it from 180 V AC, and no step puts the leads on mains.
fn zt5b() -> Vec<CaptureStep> {
    let [dcv, _dcv_short, dcv_negative, _ohm_ol, ohm_body, _ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic(
            "dcv",
            "Hold the leads on a battery or any DC source above 0.8 V (DC V shows)",
        )
        .needs(&[Need::DcSource]),
        Ohms::Auto,
        CaptureStep::basic("ohm_ol", "unused"),
    );
    vec![
        dcv.verified(),
        dcv_negative.verified(),
        ohm_body.verified(),
        CaptureStep::basic(
            "diode_ol",
            "Press SEL once for continuity/diode, leads open (should show 0L)",
        )
        .gate()
        .expect(Expect::new().value(ValueExpect::Overload))
        .verified(),
        CaptureStep::basic(
            "cont",
            "Continuity/diode (SEL once from Auto): touch the probe tips together",
        )
        .needs(&[Need::ShortedLeads])
        .expect(Expect::mode("Continuity"))
        .verified(),
        CaptureStep::basic(
            "cap",
            "Press SEL once more for capacitance (twice from Auto), leads open",
        )
        .expect(Expect::mode("Capacitance"))
        .verified(),
        // The press lights neither HOLD nor any other flag: the layout has
        // no REL bit (issue #31).
        CaptureStep::basic(
            "cap_zero",
            "Capacitance, leads open: press H/ZERO once (in capacitance it clears the \
             reading), then Enter.",
        )
        .wait_for_enter()
        .expect(Expect::mode("Capacitance"))
        .verified(),
        CaptureStep::basic(
            "hz",
            "Press SEL once more for frequency (three times from Auto); put the leads on an AC voltage if you have one",
        )
        .expect(Expect::mode("Hz"))
        .verified(),
        CaptureStep::basic(
            "temp",
            "Press SEL once more for temperature (four times from Auto; K-type \
             thermocouple, if available)",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°C"))
        .verified(),
        CaptureStep::basic(
            "auto_idle",
            "Leads open: press SEL until Auto shows (twice from °C)",
        )
        // Issue #31's meter lit nothing beside the word.
        .expect(Expect::mode("Auto").value(ValueExpect::NoReading))
        .verified(),
        CaptureStep::basic(
            "acv",
            "Hold the leads on a low-voltage AC source above 0.8 V, such as a transformer's \
             output (AC V shows)",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("AC V"))
        .verified(),
        CaptureStep::basic(
            "hold",
            "Leads on a DC source above 0.8 V (DC V shows): press H/ZERO once, then Enter. \
             Press it again afterwards.",
        )
        .needs(&[Need::DcSource])
        .wait_for_enter()
        .expect(Expect::new().flags(HOLD_ON))
        .verified(),
        CaptureStep::basic(
            "ncv",
            "Leads out of the A mA jack: hold SEL/NCV down for NCV and keep holding it \
             near a live mains wire",
        )
        .needs(&[Need::LiveWire])
        .expect(Expect::mode("NCV").value(ValueExpect::NcvDetected))
        .verified(),
        CaptureStep::basic(
            "dca",
            "Red lead in the A mA jack, in series with a battery and a load such as a \
             resistor or LED (DC A shows)",
        )
        .needs(&[Need::DcSource])
        .expect(Expect::mode("DC A"))
        .verified(),
        CaptureStep::basic(
            "aca",
            "Red lead in the A mA jack, in series with a low-voltage AC load such as a \
             transformer's output and a resistor (skip if none)",
        )
        .needs(&[Need::AcSource])
        .expect(Expect::mode("AC A")),
    ]
}

/// What ZERO leaves: capacitance still showing, as before the key, and a
/// reading of zero, which open leads' stray capacitance is not. A ZT-5B read
/// 0.010 nF before ZERO and held 0.000 after (issue #31); the other layouts'
/// meters are assumed to hold it too, which their first ZERO step checks.
const ZERO_DONE: Expect = Expect::mode("Capacitance").value(ValueExpect::Zero);

/// A step that sends `command` once the user has set the meter up.
///
/// With no expectation, a key step captures the first change in what the
/// meter shows (its function, flags or sub-values; the digits moving is not
/// one), and files "did nothing" when none comes.
const fn key(id: &'static str, instruction: &'static str, command: &'static str) -> CaptureStep {
    CaptureStep::with_command(id, instruction, command, 5)
}

/// The ZT-300AB entry's keys: the app greys out capacitance, NCV, Hz and
/// HOLD, and locks AUTO on, for this layout (spec §8.2). A key cannot turn
/// the dial, and which keys a meter acts on is open (`verification.md`), so
/// each step starts on a position the key would leave. Only Ω names one
/// mode: V, mV and current leave AC or DC open, diode/continuity either
/// function, the apps disagree on this layout's °C/°F code (§8.2), and which
/// of MAX and MIN a press shows is undocumented, so those expect nothing.
fn zt300ab_keys() -> Vec<CaptureStep> {
    vec![
        key(
            "key_ohms",
            "Dial at V, leads open: the tool will send the Ω key.",
            "ohms",
        )
        .expect(Expect::mode("Ω")),
        key(
            "key_diode_cont",
            "Dial at V, leads open: the tool will send the diode/continuity key.",
            "diode_continuity",
        ),
        key(
            "key_millivolts",
            "Dial at V, leads open: the tool will send the mV key.",
            "millivolts",
        ),
        key(
            "key_volts",
            "Dial at mV, leads open: the tool will send the V key.",
            "volts",
        ),
        key(
            "key_current",
            "Dial at V, leads open: the tool will send the current key.",
            "current",
        ),
        key(
            "key_temp_unit",
            "Dial at mV, thermocouple in, temperature showing °C (SEL twice): the tool will \
             send °C/°F.",
            "temp_unit",
        )
        .starts_from(Expect::mode("°C"))
        .needs(&[Need::Thermocouple]),
        key(
            "key_zero",
            "Dial at Ω, SEL until capacitance shows, leads open: the tool will send ZERO.",
            "zero",
        )
        .starts_from(Expect::mode("Capacitance"))
        .expect(ZERO_DONE),
        key(
            "key_minmax",
            "Dial at V, SEL until DC shows, leads open: the tool will send MAX/MIN. Hold MAX/MIN \
             for 2 s afterwards.",
            command::MINMAX,
        )
        .starts_from(Expect::mode("DC V").flags(MAX_MIN_OFF)),
    ]
}

/// The ZT-5566SE entry's keys, every one the app has (spec §8.2). V, mV and
/// current leave AC or DC open, and the current codes' meanings are
/// unverified; diode/continuity names either function; a ZT-5566SE is
/// reported to ignore AUTO (§11.4); it has no NCV, and °C/°F only on its
/// knob's display, which no packet carries (§7.4); which of MAX and MIN a
/// press shows is undocumented. Those expect nothing.
fn zt5566se_keys() -> Vec<CaptureStep> {
    vec![
        key(
            "key_capacitance",
            "Leads open, DC V showing (V~/⎓ Hz button): the tool will send the capacitance key.",
            "capacitance",
        )
        .starts_from(Expect::mode("DC V"))
        .expect(Expect::mode("Capacitance")),
        key(
            "key_zero",
            "Capacitance showing (capacitance button if not), leads open: the tool will send ZERO.",
            "zero",
        )
        .starts_from(Expect::mode("Capacitance"))
        .expect(ZERO_DONE),
        key("key_hz", "Leads open: the tool will send the Hz key.", "hz")
            .expect(Expect::mode("Hz")),
        key(
            "key_diode_cont",
            "Leads open: the tool will send the diode/continuity key.",
            "diode_continuity",
        ),
        key(
            "key_ohms",
            "Leads open: the tool will send the Ω key.",
            "ohms",
        )
        .expect(Expect::mode("Ω")),
        key(
            "key_volts",
            "Leads open: the tool will send the V key.",
            "volts",
        ),
        key(
            "key_millivolts",
            "Leads open: the tool will send the mV key.",
            "millivolts",
        ),
        key(
            "key_current",
            "Leads out of the A and mA jacks: the tool will send the current key.",
            "current",
        ),
        key(
            "key_auto",
            "Leads open: the tool will send AUTO. A ZT-5566SE is reported to ignore it, so \
             no change is a valid result.",
            "auto_function",
        ),
        key(
            "key_ncv",
            "Leads open: the tool will send the NCV key. The meter has no NCV, so no change \
             is a valid result.",
            "ncv",
        ),
        key(
            "key_temp_unit",
            "Leads open: the tool will send the °C/°F key. Watch the temperature on the \
             round display by the knob: if the meter acts on the key, it switches between °C \
             and °F. No reading carries that display, so the tool reports no change either way.",
            "temp_unit",
        ),
        key(
            "key_minmax",
            "Leads open, DC V showing (V~/⎓ Hz button): the tool will send MAX/MIN. Long-press \
             MAX/MIN afterwards.",
            command::MINMAX,
        )
        .starts_from(Expect::mode("DC V").flags(MAX_MIN_OFF)),
        key(
            "key_hold",
            "DC V showing: the tool will send HOLD.",
            command::HOLD,
        )
        .starts_from(Expect::mode("DC V").flags(HOLD_MAX_MIN_OFF))
        .expect(Expect::new().flags(HOLD_ON)),
        key(
            "key_hold_off",
            "The tool will send HOLD again.",
            command::HOLD,
        )
        .expect(Expect::new().flags(HOLD_OFF)),
    ]
}

/// The ZT-5BQ entry's keys: all but MAX/MIN (spec §8.2). No clamp has run
/// them (§11.4), so each expects what the app's button names, except V, mV
/// and current, which leave AC or DC open (and mV reads as a V range on
/// this layout), and diode/continuity, which names either function. The
/// °C/°F code follows the °C shown on this layout, so it is sent both ways.
fn zt5bq_keys() -> Vec<CaptureStep> {
    vec![
        key(
            "key_capacitance",
            "Leads open, meter showing Auto: the tool will send the capacitance key.",
            "capacitance",
        )
        .starts_from(Expect::new().value(ValueExpect::NoReading))
        .expect(Expect::mode("Capacitance")),
        key(
            "key_zero",
            "Capacitance showing (Power/Select twice from Auto if not), leads open: the tool \
             will send ZERO.",
            "zero",
        )
        .starts_from(Expect::mode("Capacitance"))
        .expect(ZERO_DONE),
        key("key_hz", "Leads open: the tool will send the Hz key.", "hz")
            .expect(Expect::mode("Hz")),
        key(
            "key_diode_cont",
            "Leads open: the tool will send the diode/continuity key.",
            "diode_continuity",
        ),
        key(
            "key_ohms",
            "Leads open: the tool will send the Ω key.",
            "ohms",
        )
        .expect(Expect::mode("Ω")),
        key(
            "key_auto",
            "Leads open, meter not showing Auto (Power/Select once if it is): the tool will send \
             AUTO.",
            "auto_function",
        )
        .expect(Expect::new().value(ValueExpect::NoReading)),
        key(
            "key_volts",
            "Leads open: the tool will send the V key.",
            "volts",
        ),
        key(
            "key_millivolts",
            "Leads open: the tool will send the mV key.",
            "millivolts",
        ),
        key(
            "key_current",
            "Leads out, jaw empty: the tool will send the current key.",
            "current",
        ),
        key(
            "key_ncv",
            "Leads out, away from mains wiring: the tool will send the NCV key.",
            "ncv",
        )
        .expect(Expect::mode("NCV")),
        key(
            "key_temp_unit",
            "Thermocouple in, temperature showing °C (Power/Select until °C shows): the tool \
             will send °C/°F.",
            "temp_unit",
        )
        .starts_from(Expect::mode("°C"))
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°F")),
        key(
            "key_temp_back",
            "Temperature showing °F: the tool will send °C/°F again.",
            "temp_unit",
        )
        .starts_from(Expect::mode("°F"))
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°C")),
        key(
            "key_hold",
            "Leads on a DC source above 0.8 V (DC V shows): the tool will send HOLD.",
            command::HOLD,
        )
        .needs(&[Need::DcSource])
        .starts_from(Expect::mode("DC V").flags(HOLD_OFF))
        .expect(Expect::new().flags(HOLD_ON)),
        key(
            "key_hold_off",
            "The tool will send HOLD again.",
            command::HOLD,
        )
        .expect(Expect::new().flags(HOLD_OFF)),
    ]
}

/// The ZT-5B entry's keys. A ZT-5B's function keys pick their function
/// rather than step to the next as SEL does (spec §8.2), so each step
/// expects the function its key picks, and ZERO a zeroed capacitance. With
/// the red lead in the A mA jack it acknowledged them and stayed in DC A
/// (issue #31), so the first step brings the lead back to the V jack. A V05B
/// does not beep for Ω, mV or MAX/MIN (§11.4), and a ZT-5B ignores V and
/// current (issue #31), so no step sends them.
fn zt5b_keys() -> Vec<CaptureStep> {
    vec![
        key(
            "key_capacitance",
            "Red lead back in the V jack, leads open, meter showing Auto (SEL until it \
             does): the tool will send the capacitance key.",
            "capacitance",
        )
        .starts_from(Expect::new().value(ValueExpect::NoReading))
        .expect(Expect::mode("Capacitance"))
        .verified(),
        key(
            "key_zero",
            "Capacitance showing (SEL twice from Auto if not), leads open: the tool will send ZERO.",
            "zero",
        )
        .starts_from(Expect::mode("Capacitance"))
        .expect(ZERO_DONE)
        .verified(),
        key("key_hz", "Leads open: the tool will send the Hz key.", "hz")
            .expect(Expect::mode("Hz"))
            .verified(),
        // With the leads open the continuity/diode position shows the
        // diode's OL (the `diode_ol` step).
        key(
            "key_diode_cont",
            "Leads open: the tool will send the diode/continuity key.",
            "diode_continuity",
        )
        .expect(Expect::mode("Diode"))
        .verified(),
        key(
            "key_auto",
            "Leads open, meter not showing Auto (SEL once if it is): the tool will send AUTO.",
            "auto_function",
        )
        .expect(Expect::new().value(ValueExpect::NoReading))
        .verified(),
        key(
            "key_ncv",
            "Leads out of the A mA jack, away from mains wiring: the tool will send the NCV key.",
            "ncv",
        )
        .expect(Expect::mode("NCV"))
        .verified(),
        // From anything but °C the driver sends `B6`, which picks °C; from
        // °C, `B7`, which picks °F (spec §8.2).
        key(
            "key_temp_unit",
            "Thermocouple in, any function but temperature: the tool will send °C/°F for \
             temperature.",
            "temp_unit",
        )
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°C"))
        .verified(),
        key(
            "key_temp_back",
            "Temperature showing °C: the tool will send °C/°F again.",
            "temp_unit",
        )
        .starts_from(Expect::mode("°C"))
        .needs(&[Need::Thermocouple])
        .expect(Expect::mode("°F"))
        .verified(),
        key(
            "key_hold",
            "Leads on a DC source above 0.8 V (DC V shows; SEL once from °F for Auto): the tool \
             will send HOLD.",
            command::HOLD,
        )
        .needs(&[Need::DcSource])
        .starts_from(Expect::mode("DC V").flags(HOLD_OFF))
        .expect(Expect::new().flags(HOLD_ON))
        .verified(),
        key("key_hold_off", "The tool will send HOLD again.", command::HOLD)
            .expect(Expect::new().flags(HOLD_OFF))
            .verified(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::zotek::keys;
    use crate::protocol::zotek::layout::LAYOUTS;

    /// Only the ZT-5B's steps, which a reporter's meter has run (issue #31),
    /// claim a hardware run.
    #[test]
    fn only_the_zt5bs_steps_are_verified() {
        for layout in LAYOUTS {
            let steps = steps(layout);
            let verified: Vec<_> = steps.iter().filter(|s| s.verified).map(|s| s.id).collect();
            if layout.entry.id == "zt5b" {
                // #31 ran every step but AC A.
                let unverified: Vec<_> =
                    steps.iter().filter(|s| !s.verified).map(|s| s.id).collect();
                assert_eq!(unverified, ["aca"]);
            } else {
                assert!(verified.is_empty(), "{}: {verified:?}", layout.entry.id);
            }
        }
    }

    /// A key step sends a key its layout's entry offers, or the run files
    /// the refusal instead of the key's effect; and every key offered has
    /// a step, or capture never checks it on the meter.
    #[test]
    fn key_steps_send_offered_keys_and_every_key_has_one() {
        for layout in LAYOUTS {
            let offered = keys::commands(layout);
            let steps = steps(layout);
            for step in &steps {
                if let Some(command) = step.command {
                    assert!(
                        offered.contains(&command),
                        "{} {}",
                        layout.entry.id,
                        step.id
                    );
                }
            }
            for command in offered {
                assert!(
                    steps.iter().any(|s| s.command == Some(*command)),
                    "{} {command}",
                    layout.entry.id
                );
            }
        }
    }
}
