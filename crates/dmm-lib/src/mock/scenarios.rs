//! The scenario catalogue: what the mock measures and how its readings move.
//!
//! One entry per [`MockMode`], each a mode's names, its fixed fields and the
//! waveform its readings trace. Nothing here knows about button presses or
//! meter state — [`super::state`] holds that.

use std::f64::consts::{SQRT_2, TAU};

use super::MockMode;
use crate::measurement::{Elapsed, MainLabel, MeasuredValue, NO_UNIT};

/// A scenario defines a measurement mode with a time-varying value pattern.
///
/// Values are a pure function of elapsed seconds since the scenario started,
/// so displayed waveforms trace smooth curves regardless of read cadence or
/// scheduling jitter. Each waveform is periodic over `duration_secs` — it
/// returns identical values at `t = 0` and `t = duration_secs`, so the
/// scenario can loop without a visible jump when it wraps. Only the sub-values
/// of a pinned-only scenario ([`MockMode::pinned_only`]) may accumulate: its
/// elapsed time runs on past the period.
pub(super) struct Scenario {
    pub(super) id: MockMode,
    /// Short string label for CLI and display.
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    /// Extra spellings `FromStr` accepts, beyond `label`.
    pub(super) aliases: &'static [&'static str],
    pub(super) mode: &'static str,
    pub(super) mode_raw: u16,
    pub(super) range_raw: u8,
    /// Every unit the main reading is shown in, as [`AuxSpec::units`].
    /// `value_fn` and `range_max` are in the first; with a second,
    /// [`autoranged`] picks between them.
    pub(super) units: &'static [&'static str],
    pub(super) range_label: &'static str,
    pub(super) range_max: f64,
    /// Period of the waveform, and of the auto-cycle's stay on this
    /// scenario. Must be positive — the value functions divide by it, which
    /// `every_scenario_has_a_positive_duration` enforces.
    pub(super) duration_secs: f64,
    pub(super) value_fn: fn(f64, f64) -> MeasuredValue,
    /// Secondary readings emitted with every measurement. Empty for the
    /// single-display scenarios.
    pub(super) aux: &'static [AuxSpec],
    /// What the main reading is, where the sub-values beside it make "main"
    /// ambiguous — as the UT181A decoder names it for the same arrangement.
    pub(super) main_label: Option<MainLabel>,
}

/// A secondary reading a scenario emits alongside its main value.
///
/// Same `(elapsed, duration)` arguments as the main `value_fn`, so sub-values
/// are evaluated at the same instant as the main reading and stay consistent
/// with it (and with each other) at any read cadence.
pub(super) struct AuxSpec {
    pub(super) label: &'static str,
    /// Every unit this sub-value is shown in, which [`AuxReading::unit`]
    /// picks from. An empty one means "same as the main reading", the
    /// convention `AuxValue::unit_or` resolves.
    pub(super) units: &'static [&'static str],
    /// `None` leaves the sub-value out of the frame, as a decoder leaves out
    /// one the meter has not measured.
    pub(super) read_fn: fn(f64, f64) -> Option<AuxReading>,
}

/// A row of a scenario's sub-value table.
const fn aux(
    label: &'static str,
    units: &'static [&'static str],
    read_fn: fn(f64, f64) -> Option<AuxReading>,
) -> AuxSpec {
    AuxSpec {
        label,
        units,
        read_fn,
    }
}

/// What a sub-value reads at one instant.
pub(super) struct AuxReading {
    pub(super) value: MeasuredValue,
    /// Index into [`AuxSpec::units`].
    pub(super) unit: usize,
    /// Digits after the point; `None` for as many as the main reading would
    /// show.
    pub(super) decimals: Option<usize>,
    pub(super) elapsed_secs: Option<Elapsed>,
}

/// A value in the sub-value's first unit, with the main reading's digits and
/// no time.
impl From<MeasuredValue> for AuxReading {
    fn from(value: MeasuredValue) -> Self {
        Self {
            value,
            unit: 0,
            decimals: None,
            elapsed_secs: None,
        }
    }
}

/// Triangle wave on `[lo, hi]`, period-1 in phase. `phase = 0` and `phase = 1`
/// both map to `lo`, so the wave loops continuously.
fn triangle(phase: f64, lo: f64, hi: f64) -> f64 {
    let p = phase.rem_euclid(1.0);
    let span = hi - lo;
    if p < 0.5 {
        lo + p * 2.0 * span
    } else {
        hi - (p - 0.5) * 2.0 * span
    }
}

fn dcv_value(t: f64, duration: f64) -> MeasuredValue {
    // One full sine cycle per duration.
    MeasuredValue::Normal(5.0 + 3.0 * (t / duration * TAU).sin())
}

/// The AC V scenarios' period: no whole number of tenths of a second, so
/// the mock, read about every 100 ms, lands on new points of the sine each
/// cycle instead of the same fifty, which a histogram would show as a comb.
const AC_DURATION_SECS: f64 = 10.37;

fn acv_value(t: f64, duration: f64) -> MeasuredValue {
    // Two sine cycles per duration.
    MeasuredValue::Normal(120.0 + 2.0 * (t / duration * 2.0 * TAU).sin())
}

fn ohm_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(triangle(t / duration, 1.0, 10.0))
}

fn cap_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(triangle(t / duration, 1.0, 20.0))
}

fn hz_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(60.0 + 0.5 * (t / duration * TAU).sin())
}

/// T1, the thermocouple every temperature scenario puts on the main display,
/// in °C: one slow ramp across 20–30 °C per duration.
///
/// Named separately from [`temp_value`] so the differential arrangements can
/// subtract the very same waveform rather than restating the math.
fn temp_t1_celsius(t: f64, duration: f64) -> f64 {
    triangle(t / duration, 20.0, 30.0)
}

pub(super) fn temp_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(temp_t1_celsius(t, duration))
}

fn dcma_value(t: f64, duration: f64) -> MeasuredValue {
    // Two sine cycles per duration.
    MeasuredValue::Normal(50.0 + 5.0 * (t / duration * 2.0 * TAU).sin())
}

fn ohm_ol_value(_t: f64, _duration: f64) -> MeasuredValue {
    MeasuredValue::Overload
}

fn ncv_value(t: f64, duration: f64) -> MeasuredValue {
    // Discrete triangle: 0,1,2,3,4,3,2,1 stepped across the duration, so the
    // level at t=duration is the starting level at t=0.
    const LEVELS: [u8; 8] = [0, 1, 2, 3, 4, 3, 2, 1];
    let phase = (t / duration).rem_euclid(1.0);
    let idx = ((phase * LEVELS.len() as f64) as usize).min(LEVELS.len() - 1);
    MeasuredValue::NcvLevel(LEVELS[idx])
}

/// Line frequency behind the `acv-hz` sub-displays, in Hz. Drifts by 0.05 Hz
/// around 60 — the scale a mains-frequency reading actually moves on.
///
/// Three cycles per duration against the main AC voltage's two, so on the
/// graph the frequency trace visibly runs at its own rate instead of looking
/// like a rescaled copy of the voltage it sits beside.
fn acv_line_hz(t: f64, duration: f64) -> f64 {
    60.0 + 0.05 * (t / duration * 3.0 * TAU).sin()
}

fn acv_hz_freq_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(acv_line_hz(t, duration))
}

fn acv_hz_period_value(t: f64, duration: f64) -> MeasuredValue {
    // Derived from the same frequency so the two sub-displays never disagree,
    // as they can't on the meter either.
    MeasuredValue::Normal(1000.0 / acv_line_hz(t, duration))
}

/// T2, the second thermocouple of the `temp2` scenario, in °C.
///
/// Deliberately not derived from T1: two sine cycles per duration with a
/// smaller swing, against T1's single triangle ramp. The two traces then cross
/// repeatedly instead of running parallel, which is the point of the scenario —
/// a graph with two sub-values on it has to show them apart. The 21–25 °C swing
/// stays inside T1's 20–30 °C band so both share one Y axis.
///
/// Named separately from [`temp2_value`] for the same reason as
/// [`temp_t1_celsius`]: the differential arrangements subtract this waveform.
fn temp_t2_celsius(t: f64, duration: f64) -> f64 {
    23.0 + 2.0 * (t / duration * 2.0 * TAU).sin()
}

pub(super) fn temp2_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(temp_t2_celsius(t, duration))
}

/// The `temp-diff` scenario's reading: T1 − T2, the real difference of the two
/// probes `temp2` displays, at the same elapsed time. All four temperature
/// scenarios share a duration, so switching between them shows arithmetic that
/// adds up.
pub(super) fn temp_diff_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(temp_t1_celsius(t, duration) - temp_t2_celsius(t, duration))
}

/// The `temp-diff-rev` scenario's reading: the same difference the other way
/// round, T2 − T1.
pub(super) fn temp_diff_rev_value(t: f64, duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(temp_t2_celsius(t, duration) - temp_t1_celsius(t, duration))
}

/// Noise samples per second: one fresh value per 100 ms, the cadence a
/// reading arrives on, so a spike occupies exactly one displayed sample
/// instead of smearing across its neighbours.
const NOISE_STEPS_PER_SEC: f64 = 10.0;

/// Spike strides, in steps. Coprime and offset so the two trains never land
/// on the same step within a period (`noise_spikes_are_single_samples`
/// checks it) — a step carrying both would show as neither spike.
const NOISE_SPIKE_UP: (u64, u64) = (73, 5);
const NOISE_SPIKE_DOWN: (u64, u64) = (111, 41);

/// One reproducible pseudo-random value per step index, in [-0.5, 0.5).
///
/// splitmix64's finalizer, written out: `dmm-lib` carries no utility crates,
/// and what the waveform needs is a hash that decorrelates neighbouring
/// indices, not a stateful generator — state would make the reading depend on
/// how often it was sampled.
fn noise_hash(i: u64) -> f64 {
    let mut z = i.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    // Top 53 bits: as many as an f64 mantissa holds exactly.
    (z >> 11) as f64 / (1u64 << 53) as f64 - 0.5
}

/// The `noise` scenario's reading, in mV: a slow drift with per-sample noise
/// on it and the occasional single-sample spike.
///
/// Every other scenario traces a smooth curve, which survives any amount of
/// decimation — so none of them can tell whether the minimap's per-bucket
/// min/max is working. Here a spike one sample wide has to stay visible once
/// a bucket covers dozens of samples, and the noise band has to stay a band
/// rather than collapsing to a line.
///
/// Still a pure function of elapsed time like the rest: the noise is a hash
/// of the step index, and the index is taken within the period, so `t` and
/// `t + duration` read the same.
fn noise_value(t: f64, duration: f64) -> MeasuredValue {
    let cycle_t = t.rem_euclid(duration);
    let base = 12.0 + 1.5 * (cycle_t / duration * TAU).sin();
    let i = (cycle_t * NOISE_STEPS_PER_SEC) as u64;
    let mut v = base + noise_hash(i);
    if i % NOISE_SPIKE_UP.0 == NOISE_SPIKE_UP.1 {
        v += 8.0;
    }
    if i % NOISE_SPIKE_DOWN.0 == NOISE_SPIKE_DOWN.1 {
        v -= 6.0;
    }
    MeasuredValue::Normal(v)
}

/// Frequency then period — the order the UT181A's `0x1121` frame sends them.
const ACV_HZ_AUX: &[AuxSpec] = &[
    aux("Frequency", &["Hz"], |t, d| {
        Some(acv_hz_freq_value(t, d).into())
    }),
    aux("Period", &["ms"], |t, d| {
        Some(acv_hz_period_value(t, d).into())
    }),
];

/// The second thermocouple of the UT181A's `0x4211` frame.
const TEMP_DUAL_AUX: &[AuxSpec] = &[aux("T2", &["\u{00B0}C"], |t, d| {
    Some(temp2_value(t, d).into())
})];

/// A temperature difference carries both probes, T1 then T2, as a real
/// UT181A sends them (issue #5, 2026-09-27).
const TEMP_BOTH_AUX: &[AuxSpec] = &[
    aux("T1", &["\u{00B0}C"], |t, d| Some(temp_value(t, d).into())),
    aux("T2", &["\u{00B0}C"], |t, d| Some(temp2_value(t, d).into())),
];

/// The `power` scenario's period, one pass through [`POWER_STAGES`].
const POWER_PERIOD_SECS: f64 = 40.0;

/// How long the energy meter had run when the scenario starts: whole periods,
/// so Energy is in Wh from the first reading.
const POWER_ENERGY_HEAD_START_SECS: f64 = 60.0 * POWER_PERIOD_SECS;

/// One setting of the mains load behind the `power` scenario.
struct PowerStage {
    /// Seconds into the period this stage ends at.
    until: f64,
    /// RMS current at [`POWER_VOLTS`]; it follows the voltage, as a
    /// resistor's does.
    amps: f64,
    /// P over S.
    pf: f64,
    /// Current is shown in µA with one decimal, the DM40's 6 mA rung, rather
    /// than mA with two, its 600 mA one.
    micro: bool,
}

const POWER_STAGES: [PowerStage; 4] = [
    PowerStage {
        until: 14.0,
        amps: 0.143,
        pf: 0.412,
        micro: false,
    },
    PowerStage {
        until: 24.0,
        amps: 0.42,
        pf: 0.93,
        micro: false,
    },
    PowerStage {
        until: 32.0,
        amps: 0.0048,
        pf: 0.45,
        micro: true,
    },
    PowerStage {
        until: POWER_PERIOD_SECS,
        amps: 0.26,
        pf: 0.68,
        micro: false,
    },
];

/// Seconds into the period, start and end, with no Frequency in the frame.
const POWER_NO_FREQUENCY: std::ops::Range<f64> = 4.0..8.0;
/// Seconds into the period, start and end, with DC V over range. The values
/// a real meter would derive from it read on: one over-range sub-value among
/// normal ones is what this is for.
const POWER_DC_V_OL: std::ops::Range<f64> = 17.0..21.0;

/// The mains voltage around which [`power_volts`] drifts, and by how much.
const POWER_VOLTS: f64 = 230.0;
const POWER_VOLTS_SWING: f64 = 0.8;
/// Angular speed of that drift: three cycles per period.
const POWER_VOLTS_OMEGA: f64 = 3.0 * TAU / POWER_PERIOD_SECS;

/// RMS volts across the load, DC part included.
fn power_volts(t: f64) -> f64 {
    POWER_VOLTS + POWER_VOLTS_SWING * (POWER_VOLTS_OMEGA * t).sin()
}

/// The integral of [`power_volts`] squared from 0 to `t`. S is proportional
/// to that square within a stage, so this makes the energies the exact
/// integrals of the powers, whatever the read cadence.
fn power_volts_squared_integral(t: f64) -> f64 {
    let (v, a, w) = (POWER_VOLTS, POWER_VOLTS_SWING, POWER_VOLTS_OMEGA);
    v * v * t
        + 2.0 * v * a * (1.0 - (w * t).cos()) / w
        + a * a * (t / 2.0 - (2.0 * w * t).sin() / (4.0 * w))
}

/// Everything the DM40's power page measures at once. The rest of the page
/// is derived from it: V and I each the hypotenuse of their AC and DC parts,
/// P the sum of its own.
struct PowerPage {
    stage: &'static PowerStage,
    volts: f64,
    volts_dc: f64,
    amps: f64,
    amps_dc: f64,
}

impl PowerPage {
    fn at(t: f64) -> Self {
        let in_period = t.rem_euclid(POWER_PERIOD_SECS);
        let stage = POWER_STAGES
            .iter()
            .find(|stage| in_period < stage.until)
            .unwrap_or(&POWER_STAGES[POWER_STAGES.len() - 1]);
        let volts = power_volts(in_period);
        let amps = stage.amps * volts / POWER_VOLTS;
        Self {
            stage,
            volts,
            volts_dc: 1.42 + 0.05 * (in_period / POWER_PERIOD_SECS * 2.0 * TAU).sin(),
            amps,
            amps_dc: 0.03 * amps,
        }
    }

    fn apparent(&self) -> f64 {
        self.volts * self.amps
    }

    fn active(&self) -> f64 {
        self.apparent() * self.stage.pf
    }

    fn active_dc(&self) -> f64 {
        self.volts_dc * self.amps_dc
    }

    // The DM40's digits on its 600 V range, those of W and A by the current's
    // rung.

    fn volts_reading(volts: f64) -> Option<AuxReading> {
        shown(volts, 2)
    }

    fn watts_reading(&self, watts: f64) -> Option<AuxReading> {
        shown(watts, if self.stage.micro { 4 } else { 2 })
    }

    fn amps_reading(&self, amps: f64) -> Option<AuxReading> {
        let (scale, unit, decimals) = if self.stage.micro {
            (1e6, 1, 1)
        } else {
            (1e3, 0, 2)
        };
        Some(AuxReading {
            unit,
            ..shown(amps * scale, decimals)?
        })
    }
}

/// The other part of a hypotenuse.
fn leg(hypotenuse: f64, part: f64) -> f64 {
    (hypotenuse * hypotenuse - part * part).max(0.0).sqrt()
}

/// A sub-value in its first unit with `decimals` digits after the point.
fn shown(value: f64, decimals: usize) -> Option<AuxReading> {
    Some(AuxReading {
        decimals: Some(decimals),
        ..MeasuredValue::Normal(value).into()
    })
}

/// A sub-value with `digits` digits in all, one of them at least before the
/// point.
fn shown_digits(value: f64, digits: usize) -> Option<AuxReading> {
    shown(value, decimals_for(value, digits))
}

/// Digits after the point that give `value` `digits` in all.
fn decimals_for(value: f64, digits: usize) -> usize {
    let before_point = value.abs().max(1.0).log10() as usize + 1;
    digits.saturating_sub(before_point)
}

/// Watt-hours or volt-ampere-hours up to `t`: S integrated, each stage's
/// share weighted by `weight`, with the seconds it ran.
fn power_energy(t: f64, weight: fn(&PowerStage) -> f64) -> Option<AuxReading> {
    let t = t + POWER_ENERGY_HEAD_START_SECS;
    let joules_until = |in_period: f64| -> f64 {
        let mut from = 0.0;
        let mut joules = 0.0;
        for stage in &POWER_STAGES {
            let to = in_period.min(stage.until);
            if to > from {
                let volts_squared =
                    power_volts_squared_integral(to) - power_volts_squared_integral(from);
                joules += weight(stage) * stage.amps / POWER_VOLTS * volts_squared;
            }
            from = stage.until;
        }
        joules
    };
    let periods = (t / POWER_PERIOD_SECS).floor();
    let joules =
        periods * joules_until(POWER_PERIOD_SECS) + joules_until(t - periods * POWER_PERIOD_SECS);
    Some(AuxReading {
        elapsed_secs: Some(Elapsed::Over(t as u32)),
        ..shown_digits(joules / 3600.0, 5)?
    })
}

fn power_value(t: f64, _duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(PowerPage::at(t).active())
}

/// The DM40's power page in AC+DC coupling, in the order, units and digits
/// its decoder gives.
const POWER_AUX: &[AuxSpec] = &[
    aux("Voltage", &["V"], |t, _| {
        PowerPage::volts_reading(PowerPage::at(t).volts)
    }),
    aux("Current", &["mA", "\u{00B5}A"], |t, _| {
        let page = PowerPage::at(t);
        page.amps_reading(page.amps)
    }),
    aux("Energy", &["Wh"], |t, _| power_energy(t, |stage| stage.pf)),
    aux("PF", &[NO_UNIT], |t, _| shown(PowerPage::at(t).stage.pf, 3)),
    aux("Apparent power", &["VA"], |t, _| {
        shown_digits(PowerPage::at(t).apparent(), 4)
    }),
    aux("Reactive power", &["var"], |t, _| {
        let page = PowerPage::at(t);
        shown_digits(leg(page.apparent(), page.active()), 4)
    }),
    aux("Frequency", &["Hz"], |t, _| {
        let in_period = t.rem_euclid(POWER_PERIOD_SECS);
        if POWER_NO_FREQUENCY.contains(&in_period) {
            return None;
        }
        let phase = in_period / POWER_PERIOD_SECS;
        shown_digits(50.0 + 0.1 * (phase * 4.0 * TAU).sin(), 3)
    }),
    aux("Apparent energy", &["VAh"], |t, _| power_energy(t, |_| 1.0)),
    // The capture this page is modelled on: 72 mV at 143 mA.
    aux("Burden voltage", &["V"], |t, _| {
        shown_digits(0.5 * PowerPage::at(t).amps, 4)
    }),
    aux("DC power", &["W"], |t, _| {
        let page = PowerPage::at(t);
        page.watts_reading(page.active_dc())
    }),
    aux("AC power", &["W"], |t, _| {
        let page = PowerPage::at(t);
        page.watts_reading(page.active() - page.active_dc())
    }),
    aux("DC V", &["V"], |t, _| {
        if POWER_DC_V_OL.contains(&t.rem_euclid(POWER_PERIOD_SECS)) {
            return Some(MeasuredValue::Overload.into());
        }
        PowerPage::volts_reading(PowerPage::at(t).volts_dc)
    }),
    aux("AC V", &["V"], |t, _| {
        let page = PowerPage::at(t);
        PowerPage::volts_reading(leg(page.volts, page.volts_dc))
    }),
    aux("DC A", &["mA", "\u{00B5}A"], |t, _| {
        let page = PowerPage::at(t);
        page.amps_reading(page.amps_dc)
    }),
    aux("AC A", &["mA", "\u{00B5}A"], |t, _| {
        let page = PowerPage::at(t);
        page.amps_reading(leg(page.amps, page.amps_dc))
    }),
];

/// Readings per second of the `minmax` scenario. Its voltage moves in steps,
/// so the extremes are those of readings that were shown and never of a peak
/// between two.
const MINMAX_STEPS_PER_SEC: u64 = 10;
const MINMAX_PERIOD_SECS: u64 = 40;
const MINMAX_STEPS: u64 = MINMAX_PERIOD_SECS * MINMAX_STEPS_PER_SEC;

fn minmax_step(t: f64) -> u64 {
    (t * MINMAX_STEPS_PER_SEC as f64) as u64
}

/// The voltage at a step: a sine whose swing grows over half the period and
/// shrinks back, so new extremes keep coming before they settle.
fn minmax_volts(step: u64) -> f64 {
    let phase = (step % MINMAX_STEPS) as f64 / MINMAX_STEPS as f64;
    5.0 + triangle(phase, 0.5, 3.0) * (phase * 8.0 * TAU).sin()
}

fn minmax_value(t: f64, _duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(minmax_volts(minmax_step(t)))
}

/// The reading since the start that `beats` every one before it, with the
/// second it was set.
fn minmax_extreme(t: f64, beats: fn(&f64, &f64) -> bool) -> Option<AuxReading> {
    // Later periods repeat the first one's readings and beat none.
    let last = minmax_step(t).min(MINMAX_STEPS - 1);
    let (mut set_at, mut extreme) = (0, minmax_volts(0));
    for step in 1..=last {
        let volts = minmax_volts(step);
        if beats(&volts, &extreme) {
            (set_at, extreme) = (step, volts);
        }
    }
    Some(AuxReading {
        elapsed_secs: Some(Elapsed::At((set_at / MINMAX_STEPS_PER_SEC) as u32)),
        ..MeasuredValue::Normal(extreme).into()
    })
}

/// The mean of every reading since the start, with the seconds it covers.
fn minmax_average(t: f64) -> Option<AuxReading> {
    let readings = minmax_step(t) + 1;
    let sum = |steps: u64| (0..steps).map(minmax_volts).sum::<f64>();
    let total = (readings / MINMAX_STEPS) as f64 * sum(MINMAX_STEPS) + sum(readings % MINMAX_STEPS);
    Some(AuxReading {
        elapsed_secs: Some(Elapsed::Over(t as u32)),
        ..MeasuredValue::Normal(total / readings as f64).into()
    })
}

/// Max, Average, Min beside the live reading, as the UT181A's min/max frame
/// sends them (ut181 spec §5.3): the extremes with the second each was set,
/// the average with the seconds elapsed.
const MINMAX_AUX: &[AuxSpec] = &[
    aux("Max", &["V"], |t, _| minmax_extreme(t, f64::gt)),
    aux("Average", &["V"], |t, _| minmax_average(t)),
    aux("Min", &["V"], |t, _| minmax_extreme(t, f64::lt)),
];

/// The first reading four digits with one after the point can't show, where
/// an autoranged value goes to its next unit: 999.9 mV, then 1.000 V.
const FULL_COUNT: f64 = 1000.0;

/// `value` as an autoranging meter shows it, with four digits: in its first
/// unit, or in its second, a thousand times it, once it would read
/// [`FULL_COUNT`].
pub(super) fn autoranged(value: f64) -> AuxReading {
    // As shown, so 999.96 is 1.000 of the next unit and never 1000.0.
    let full = (value.abs() * 10.0).round() / 10.0 >= FULL_COUNT;
    let (value, unit) = if full {
        (value / 1000.0, 1)
    } else {
        (value, 0)
    };
    AuxReading {
        unit,
        decimals: Some(decimals_for(value, 4)),
        ..MeasuredValue::Normal(value).into()
    }
}

/// The `autorange` scenario's period. A graph of one minute shows it whole.
const AUTORANGE_PERIOD_SECS: f64 = 60.0;

/// The level at which the `autorange` load draws 1 mA, half the one where the
/// main reading changes unit. Its current grows with the level's square: a
/// resistor's trace would lie under the main one on a graph.
const AUTORANGE_MILLIAMP_AT: f64 = 500.0;

/// The `autorange` signal's RMS level: seconds into the period and mV, with
/// a steady ratio per second between two points.
///
/// Three parts, each a worse case for a layout than the one before:
/// 1. A sweep up and back down, in which each unit changes on its own.
/// 2. The level hovers ([`AUTORANGE_HOVERS`]) where Current changes unit,
///    then where the main reading does.
/// 3. The level swings across both, while the frequency swings at a pace of
///    its own across the one where Frequency changes unit.
///
/// The flipping of parts 2 and 3 is a deliberate worst case: a real meter
/// ranges with hysteresis and doesn't change unit every few readings.
const AUTORANGE_LEVEL: &[(f64, f64)] = &[
    (0.0, 300.0),
    (AUTORANGE_PEAK_SECS, 1700.0),
    (30.0, 300.0),
    (32.5, 500.0),
    (39.5, 500.0),
    (41.5, 1000.0),
    (48.5, 1000.0),
    (49.5, 350.0),
    (50.7, 1400.0),
    (51.9, 350.0),
    (53.1, 1400.0),
    (54.3, 350.0),
    (55.5, 1400.0),
    (56.7, 350.0),
    (AUTORANGE_PERIOD_SECS, 300.0),
];

/// When [`AUTORANGE_LEVEL`] is at its highest.
const AUTORANGE_PEAK_SECS: f64 = 15.0;

/// The `autorange` signal's frequency, in Hz, as [`AUTORANGE_LEVEL`] gives
/// its level: one slower sweep, then the swings of part 3.
const AUTORANGE_HERTZ: &[(f64, f64)] = &[
    (0.0, 400.0),
    (22.5, 1600.0),
    (45.0, 400.0),
    (49.2, 800.0),
    (51.0, 1250.0),
    (52.8, 800.0),
    (54.6, 1250.0),
    (56.4, 800.0),
    (AUTORANGE_PERIOD_SECS, 400.0),
];

/// When the level starts to hover, how long it does, and how: by 1% either
/// side, slowly enough for a few readings on each. It ends on the upper side
/// as it starts there, so the level leaves without one more, shorter flip.
const AUTORANGE_HOVERS: [f64; 2] = [32.5, 41.5];
const AUTORANGE_HOVER_SECS: f64 = 7.0;
const AUTORANGE_RIPPLE: f64 = 0.01;
const AUTORANGE_RIPPLE_SECS: f64 = AUTORANGE_HOVER_SECS / 7.5;

/// The sweep through `points` at `in_period`.
fn swept(points: &[(f64, f64)], in_period: f64) -> f64 {
    let next = points
        .partition_point(|&(secs, _)| secs <= in_period)
        .clamp(1, points.len() - 1);
    let ((from, start), (to, end)) = (points[next - 1], points[next]);
    start * (end / start).powf((in_period - from) / (to - from))
}

fn autorange_millivolts(t: f64) -> f64 {
    let in_period = t.rem_euclid(AUTORANGE_PERIOD_SECS);
    let ripple = AUTORANGE_HOVERS
        .iter()
        .map(|start| in_period - start)
        .find(|hovered| (0.0..AUTORANGE_HOVER_SECS).contains(hovered))
        .map_or(0.0, |hovered| {
            AUTORANGE_RIPPLE * (hovered / AUTORANGE_RIPPLE_SECS * TAU).sin()
        });
    swept(AUTORANGE_LEVEL, in_period) * (1.0 + ripple)
}

fn autorange_value(t: f64, _duration: f64) -> MeasuredValue {
    MeasuredValue::Normal(autorange_millivolts(t))
}

/// The signal's current and frequency, and the highest its wave has reached
/// since the period started.
const AUTORANGE_AUX: &[AuxSpec] = &[
    aux("Current", &["\u{00B5}A", "mA"], |t, _| {
        let level = autorange_millivolts(t) / AUTORANGE_MILLIAMP_AT;
        Some(autoranged(1000.0 * level * level))
    }),
    aux("Frequency", &["Hz", "kHz"], |t, _| {
        let in_period = t.rem_euclid(AUTORANGE_PERIOD_SECS);
        Some(autoranged(swept(AUTORANGE_HERTZ, in_period)))
    }),
    // A sine's crest, not its RMS level: Max would otherwise go to V with
    // the main reading, never on its own. The level only rises up to its
    // peak, so the highest so far is the one there or the live one.
    aux("Max", &["mV", "V"], |t, _| {
        let highest_at = t.rem_euclid(AUTORANGE_PERIOD_SECS).min(AUTORANGE_PEAK_SECS);
        Some(autoranged(SQRT_2 * autorange_millivolts(highest_at)))
    }),
];

/// Every scenario, in [`MockMode`]'s declaration order: a mode's index here
/// is its discriminant, its place in [`MockMode::ALL`] and its
/// `Protocol::choices` id. Those up to `Noise` come in auto-cycle order; the
/// ones after it are pinned-only ([`MockMode::pinned_only`]). The order of
/// the first nine entries is load-bearing for the GUI demo and several
/// tests; the multi-display and differential modes, and the noisy one after
/// them, were appended so it stayed unchanged.
pub(super) static SCENARIOS: [Scenario; 17] = [
    Scenario {
        id: MockMode::DcV,
        label: "dcv",
        description: "DC Voltage (sine wave around 5V)",
        aliases: &["dc-v", "dc_v"],
        mode: "DC V",
        mode_raw: 0x02,
        range_raw: 1,
        units: &["V"],
        range_label: "22V",
        range_max: 22.0,
        duration_secs: 10.0,
        value_fn: dcv_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::AcV,
        label: "acv",
        description: "AC Voltage (sine wave around 120V)",
        aliases: &["ac-v", "ac_v"],
        mode: "AC V",
        mode_raw: 0x00,
        range_raw: 2,
        units: &["V"],
        range_label: "220V",
        range_max: 220.0,
        duration_secs: AC_DURATION_SECS,
        value_fn: acv_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::Ohm,
        label: "ohm",
        description: "Resistance (step 1-10 kΩ)",
        aliases: &["ohms", "resistance"],
        mode: "\u{03A9}",
        mode_raw: 0x06,
        range_raw: 2,
        units: &["k\u{03A9}"],
        range_label: "22k\u{03A9}",
        range_max: 22.0,
        duration_secs: 10.0,
        value_fn: ohm_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::Capacitance,
        label: "cap",
        description: "Capacitance (ramp 1-20 µF)",
        aliases: &["capacitance"],
        mode: "Capacitance",
        mode_raw: 0x09,
        range_raw: 3,
        units: &["\u{00B5}F"],
        range_label: "22\u{00B5}F",
        range_max: 22.0,
        duration_secs: 10.0,
        value_fn: cap_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::Hz,
        label: "hz",
        description: "Frequency (sine wave around 60Hz)",
        aliases: &["freq", "frequency"],
        mode: "Hz",
        mode_raw: 0x04,
        range_raw: 1,
        units: &["Hz"],
        range_label: "220Hz",
        range_max: 220.0,
        duration_secs: 8.0,
        value_fn: hz_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::Temp,
        label: "temp",
        description: "Temperature (ramp 20-30°C)",
        aliases: &["temperature"],
        mode: "Temp \u{00B0}C",
        mode_raw: 0x0A,
        range_raw: 0,
        units: &["\u{00B0}C"],
        range_label: "",
        range_max: 400.0,
        duration_secs: 8.0,
        value_fn: temp_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::DcMa,
        label: "dcma",
        description: "DC mA (sine wave around 50mA)",
        aliases: &["dc-ma", "dc_ma", "ma"],
        mode: "DC mA",
        mode_raw: 0x0E,
        range_raw: 1,
        units: &["mA"],
        range_label: "220mA",
        range_max: 220.0,
        duration_secs: 8.0,
        value_fn: dcma_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::OhmOl,
        label: "ohm-ol",
        description: "Resistance overload (OL)",
        aliases: &["ohm_ol", "ol", "overload"],
        mode: "\u{03A9}",
        mode_raw: 0x06,
        range_raw: 5,
        units: &["M\u{03A9}"],
        range_label: "22M\u{03A9}",
        range_max: 22.0,
        duration_secs: 2.0,
        value_fn: ohm_ol_value,
        aux: &[],
        main_label: None,
    },
    Scenario {
        id: MockMode::Ncv,
        label: "ncv",
        description: "NCV (cycling levels 0-4)",
        aliases: &[],
        mode: "NCV",
        mode_raw: 0x14,
        range_raw: 0,
        units: &[""],
        range_label: "",
        range_max: 4.0,
        duration_secs: 4.0,
        value_fn: ncv_value,
        aux: &[],
        main_label: None,
    },
    // Multi-display scenarios, appended so the auto-cycle order of the
    // single-display ones above is unchanged. They exercise the
    // `aux_values` path (UT181A, UT171) without the hardware.
    //
    // Their mode strings name the sub-displays, as a multi-display meter
    // does — the UT181A calls `0x1121` "V AC Hz", not "V AC". Without
    // that, each of these read identically to the single-display scenario
    // it sits beside, and the mode selector would offer two entries with
    // the same label.
    Scenario {
        id: MockMode::AcVHz,
        label: "acv-hz",
        description: "AC Voltage with frequency and period sub-displays",
        aliases: &["acvhz", "acv_hz"],
        mode: "AC V Hz",
        mode_raw: 0x00,
        range_raw: 2,
        units: &["V"],
        range_label: "220V",
        range_max: 220.0,
        duration_secs: AC_DURATION_SECS,
        value_fn: acv_value,
        aux: ACV_HZ_AUX,
        main_label: None,
    },
    Scenario {
        id: MockMode::TempDual,
        label: "temp2",
        description: "Temperature with a second thermocouple (T2)",
        aliases: &["temp-dual", "temp_dual"],
        mode: "Temp \u{00B0}C T1 (T2)",
        mode_raw: 0x0A,
        range_raw: 0,
        units: &["\u{00B0}C"],
        range_label: "",
        range_max: 400.0,
        duration_secs: 8.0,
        value_fn: temp_value,
        aux: TEMP_DUAL_AUX,
        main_label: Some(MainLabel::T1),
    },
    // The temperature dial's two arithmetic arrangements, so the mode
    // group has the four entries a real UT181A offers there. They run on
    // the same 8 s clock as `temp` and `temp2` and subtract those very
    // waveforms, so the four readings agree with each other, and carry
    // both probes beside the difference the way the meter does.
    Scenario {
        id: MockMode::TempDiff,
        label: "temp-diff",
        description: "Temperature difference T1-T2",
        aliases: &["tempdiff", "temp_diff"],
        mode: "Temp \u{00B0}C T1-T2",
        mode_raw: 0x0A,
        range_raw: 0,
        units: &["\u{00B0}C"],
        range_label: "",
        range_max: 400.0,
        duration_secs: 8.0,
        value_fn: temp_diff_value,
        aux: TEMP_BOTH_AUX,
        main_label: None,
    },
    Scenario {
        id: MockMode::TempDiffRev,
        label: "temp-diff-rev",
        description: "Temperature difference T2-T1",
        aliases: &["tempdiffrev", "temp_diff_rev"],
        mode: "Temp \u{00B0}C T2-T1",
        mode_raw: 0x0A,
        range_raw: 0,
        units: &["\u{00B0}C"],
        range_label: "",
        range_max: 400.0,
        duration_secs: 8.0,
        value_fn: temp_diff_rev_value,
        aux: TEMP_BOTH_AUX,
        main_label: None,
    },
    // Appended last for the reason the block above was: the auto-cycle
    // order of everything before it stays unchanged.
    //
    // The one scenario that is not a smooth curve, and the one that runs
    // a minute — the spike trains need room to repeat, and a graph filled
    // with a minute of 100 ms samples is what the minimap has to condense.
    Scenario {
        id: MockMode::Noise,
        label: "noise",
        description: "DC mV, noisy with spikes (for graph and minimap checks)",
        aliases: &["noisy", "spikes"],
        mode: "DC mV",
        mode_raw: 0x03,
        range_raw: 0,
        units: &["mV"],
        range_label: "220mV",
        range_max: 220.0,
        duration_secs: 60.0,
        value_fn: noise_value,
        aux: &[],
        main_label: None,
    },
    // Pinned-only scenarios from here on.
    Scenario {
        id: MockMode::Power,
        label: "power",
        description: "AC+DC power of a mains load, with 15 sub-displays",
        aliases: &[],
        mode: "AC+DC Power",
        // No byte of the UT61+ mode table, which has no power mode: one of
        // its bytes would bring that mode's ranges and specifications.
        mode_raw: 0x40,
        range_raw: 0,
        units: &["W"],
        range_label: "",
        range_max: 360.0,
        duration_secs: POWER_PERIOD_SECS,
        value_fn: power_value,
        aux: POWER_AUX,
        main_label: None,
    },
    Scenario {
        id: MockMode::MinMax,
        label: "minmax",
        description: "DC Voltage with maximum, average and minimum sub-displays",
        aliases: &["min-max", "min_max"],
        mode: "V DC",
        mode_raw: 0x02,
        range_raw: 1,
        units: &["V"],
        range_label: "22V",
        range_max: 22.0,
        duration_secs: MINMAX_PERIOD_SECS as f64,
        value_fn: minmax_value,
        aux: MINMAX_AUX,
        main_label: None,
    },
    Scenario {
        id: MockMode::AutoRange,
        label: "autorange",
        description: "AC Voltage, current and frequency, each changing unit on its own",
        aliases: &["auto-range", "auto_range"],
        mode: "AC V",
        // No byte of the UT61+ mode table: its AC V has no mV range, and its
        // ranges and specifications would not be this reading's.
        mode_raw: 0x41,
        range_raw: 0,
        units: &["mV", "V"],
        range_label: "",
        range_max: 2000.0,
        duration_secs: AUTORANGE_PERIOD_SECS,
        value_fn: autorange_value,
        aux: AUTORANGE_AUX,
        main_label: None,
    },
];

// `MockMode::scenario` indexes the table by discriminant, so every entry must
// sit at its own variant's index, and the table must reach the last variant
// (`AutoRange` — a variant declared after it moves the second check there).
const _: () = {
    let mut i = 0;
    while i < SCENARIOS.len() {
        assert!(
            SCENARIOS[i].id as usize == i,
            "SCENARIOS must list MockMode's variants in declaration order"
        );
        i += 1;
    }
    assert!(
        MockMode::AutoRange as usize + 1 == SCENARIOS.len(),
        "SCENARIOS must have one entry per MockMode variant"
    );
};

/// Duration of the scenario driving `mode`, for sampling its waveforms.
#[cfg(test)]
pub(super) fn scenario_duration(mode: MockMode) -> f64 {
    mode.scenario().duration_secs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value functions divide by it to compute phase, so a zero would
    /// make the whole scenario NaN. All current entries use 2–20 s.
    #[test]
    fn every_scenario_has_a_positive_duration() {
        for s in &SCENARIOS {
            assert!(s.duration_secs > 0.0, "{:?}: {}", s.id, s.duration_secs);
        }
    }

    #[test]
    fn test_dcv_is_smooth_function_of_time() {
        // dcv_value completes one full sine cycle over `duration`, so samples
        // one period apart must match exactly and samples a quarter period
        // apart must be symmetric about the centre value. This is what makes
        // the displayed waveform jitter-free — the value depends only on the
        // sample time, not on the read cadence.
        let duration = 10.0;
        let a = match dcv_value(0.0, duration) {
            MeasuredValue::Normal(v) => v,
            _ => panic!("expected Normal"),
        };
        let b = match dcv_value(duration, duration) {
            MeasuredValue::Normal(v) => v,
            _ => panic!("expected Normal"),
        };
        let c = match dcv_value(2.0 * duration, duration) {
            MeasuredValue::Normal(v) => v,
            _ => panic!("expected Normal"),
        };
        assert!((a - b).abs() < 1e-9, "period mismatch: {a} vs {b}");
        assert!((b - c).abs() < 1e-9, "period mismatch: {b} vs {c}");

        // Half-period (sin is odd about zero): values symmetric about 5.0.
        let left = match dcv_value(duration / 4.0, duration) {
            MeasuredValue::Normal(v) => v,
            _ => panic!("expected Normal"),
        };
        let right = match dcv_value(3.0 * duration / 4.0, duration) {
            MeasuredValue::Normal(v) => v,
            _ => panic!("expected Normal"),
        };
        assert!(
            ((left - 5.0) + (right - 5.0)).abs() < 1e-9,
            "half-period samples should be symmetric about 5.0: {left}, {right}"
        );
    }

    #[test]
    fn test_waveforms_loop_continuously() {
        // Every scenario must satisfy f(0) == f(duration): when the pattern
        // wraps back to t=0 the displayed value must not jump. Sub-value
        // waveforms wrap on the same schedule, so they get the same check,
        // except a pinned-only scenario's: it runs on past its period, and an
        // energy or an extreme must not go back.
        fn assert_loops(start: &MeasuredValue, end: &MeasuredValue, what: &str) {
            match (start, end) {
                (MeasuredValue::Normal(a), MeasuredValue::Normal(b)) => {
                    assert!((a - b).abs() < 1e-9, "{what}: f(0)={a} but f(duration)={b}");
                }
                (MeasuredValue::Overload, MeasuredValue::Overload) => {}
                (MeasuredValue::NcvLevel(a), MeasuredValue::NcvLevel(b)) => {
                    assert_eq!(a, b, "{what}: ncv level jumps at wrap");
                }
                _ => panic!("{what}: variant differs at wrap: {start:?} vs {end:?}"),
            }
        }

        for s in &SCENARIOS {
            assert_loops(
                &(s.value_fn)(0.0, s.duration_secs),
                &(s.value_fn)(s.duration_secs, s.duration_secs),
                &format!("{:?}", s.id),
            );
            if s.id.pinned_only() {
                continue;
            }
            for spec in s.aux {
                let value = |t| {
                    (spec.read_fn)(t, s.duration_secs)
                        .expect("a cycled scenario always sends its sub-values")
                        .value
                };
                assert_loops(
                    &value(0.0),
                    &value(s.duration_secs),
                    &format!("{:?} aux {}", s.id, spec.label),
                );
            }
        }
    }

    /// Assert `aux_fn` is not `a * main_fn + b`: fit the line through the two
    /// samples whose main values are furthest apart, then require some other
    /// sample to miss it by a visible fraction of the sub-value's own swing.
    /// A sub-value that passed would be drawn as a parallel copy of the main
    /// trace, which is exactly what these scenarios exist to avoid.
    fn assert_not_affine_in_main(
        main_fn: fn(f64, f64) -> MeasuredValue,
        aux_fn: fn(f64, f64) -> MeasuredValue,
        duration: f64,
        label: &str,
    ) {
        const SAMPLES: usize = 32;
        let points: Vec<(f64, f64)> = (0..SAMPLES)
            .map(|i| {
                let t = i as f64 / SAMPLES as f64 * duration;
                match (main_fn(t, duration), aux_fn(t, duration)) {
                    (MeasuredValue::Normal(m), MeasuredValue::Normal(a)) => (m, a),
                    other => panic!("{label}: expected Normal values, got {other:?}"),
                }
            })
            .collect();

        let (x0, y0) = points[0];
        let &(x1, y1) = points
            .iter()
            .max_by(|a, b| {
                (a.0 - x0)
                    .abs()
                    .partial_cmp(&(b.0 - x0).abs())
                    .expect("waveform produced NaN")
            })
            .expect("SAMPLES > 0");
        assert!((x1 - x0).abs() > 1e-9, "{label}: main waveform is constant");
        let slope = (y1 - y0) / (x1 - x0);
        let offset = y0 - slope * x0;

        let worst = points
            .iter()
            .map(|&(x, y)| (y - (slope * x + offset)).abs())
            .fold(0.0_f64, f64::max);
        let aux_span = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max)
            - points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        assert!(
            worst > 0.1 * aux_span,
            "{label}: sub-value is an affine copy of the main value \
             (worst deviation {worst}, sub-value swing {aux_span})"
        );
    }

    fn normal(value: MeasuredValue, what: &str) -> f64 {
        match value {
            MeasuredValue::Normal(v) => v,
            other => panic!("{what}: expected Normal, got {other:?}"),
        }
    }

    /// Every noise step index within one period, sampled mid-step so the
    /// value sits inside the 100 ms the index covers.
    fn noise_steps() -> impl Iterator<Item = (u64, f64)> {
        let duration = scenario_duration(MockMode::Noise);
        let steps = (duration * NOISE_STEPS_PER_SEC) as u64;
        (0..steps).map(move |i| {
            let t = (i as f64 + 0.5) / NOISE_STEPS_PER_SEC;
            (i, normal(noise_value(t, duration), "noise"))
        })
    }

    /// `test_waveforms_loop_continuously` only checks the wrap point, which a
    /// hash-driven waveform can pass while being different everywhere else —
    /// so check the whole period, and check it twice for purity.
    #[test]
    fn noise_repeats_exactly_and_wraps_with_its_period() {
        let duration = scenario_duration(MockMode::Noise);
        for (i, v) in noise_steps() {
            let t = (i as f64 + 0.5) / NOISE_STEPS_PER_SEC;
            let again = normal(noise_value(t, duration), "noise");
            assert_eq!(v, again, "noise_value is not pure at t={t}");
            let wrapped = normal(noise_value(t + duration, duration), "noise");
            assert!(
                (v - wrapped).abs() < 1e-9,
                "t={t} reads {v} but t+{duration} reads {wrapped}"
            );
        }
    }

    /// The scenario exists to give the graph and the minimap something that
    /// decimates badly: a band the drift and noise never leave, and spikes
    /// one sample wide that clear it.
    #[test]
    fn noise_spikes_are_single_samples() {
        // Drift 12 ± 1.5, noise ± 0.5.
        let band = 10.0..=14.0;
        let mut up = 0;
        let mut down = 0;
        for (i, v) in noise_steps() {
            let is_up = i % NOISE_SPIKE_UP.0 == NOISE_SPIKE_UP.1;
            let is_down = i % NOISE_SPIKE_DOWN.0 == NOISE_SPIKE_DOWN.1;
            assert!(!(is_up && is_down), "step {i} carries both spikes");
            if is_up {
                up += 1;
                assert!(v > 17.0, "up spike at step {i} only reached {v}");
            } else if is_down {
                down += 1;
                assert!(v < 9.0, "down spike at step {i} only reached {v}");
            } else {
                assert!(band.contains(&v), "step {i} left the band at {v}");
            }
        }
        assert!(up > 0 && down > 0, "{up} up spikes, {down} down spikes");
    }

    /// A hash that returned the same value for neighbouring indices would
    /// pass every check above while drawing a staircase, not noise.
    #[test]
    fn noise_actually_varies_between_steps() {
        let quiet: Vec<f64> = noise_steps()
            .filter(|(i, _)| {
                i % NOISE_SPIKE_UP.0 != NOISE_SPIKE_UP.1
                    && i % NOISE_SPIKE_DOWN.0 != NOISE_SPIKE_DOWN.1
            })
            .map(|(_, v)| v)
            .collect();
        let jumps = quiet
            .windows(2)
            .filter(|w| (w[1] - w[0]).abs() > 0.1)
            .count();
        assert!(
            jumps > quiet.len() / 2,
            "only {jumps} of {} steps moved",
            quiet.len()
        );
    }

    #[test]
    fn sub_values_are_not_affine_copies_of_the_main_waveform() {
        assert_not_affine_in_main(
            temp_value,
            temp2_value,
            scenario_duration(MockMode::TempDual),
            "T2",
        );
        assert_not_affine_in_main(
            acv_value,
            acv_hz_freq_value,
            scenario_duration(MockMode::AcVHz),
            "Frequency",
        );
    }
}
