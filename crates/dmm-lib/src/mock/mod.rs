//! A meter without hardware: the device the GUI, the CLI demos and the
//! screenshots run against.
//!
//! The mock stands in for a UT61E+, so it emits that family's mode and range
//! bytes, answers spec lookups from its table, and reaches its settings
//! through the same [`cycle`] driver the button-cycling families use — a
//! press being a change to [`state::MeterState`] instead of a wire write,
//! and a fresh frame being the next synthesised reading. Only the mode
//! selector is its own (see [`MockProtocol::mode_choices`]).
//!
//! [`scenarios`](mod@scenarios) holds what it measures, [`state`] what its buttons do.

pub(crate) mod devices;
mod scenarios;
mod state;

/// The mock's registry entry. The GUI shows its scenario picker, and repins
/// it, for this entry alone.
pub use devices::MOCK;

use crate::Dmm;
use crate::clock::Clock;
use crate::error::{Error, Rejected, Result, Unsupported};
use crate::measurement::{AuxValue, MeasuredValue, Measurement};
use crate::protocol::cycle::{self, CycleButton, CycleMeter, FlagSetting};
use crate::protocol::registry::SelectableDevice;
use crate::protocol::ut61eplus::mode::Mode;
use crate::protocol::ut61eplus::specs::SpecModel;
use crate::protocol::ut61eplus::{METER_KEYS, UT61EPLUS_COMMANDS, flag_states_for};
// The mock stands in for a UT61E+, so it labels its ranges from the UT61E+
// table rather than carrying a second copy that can drift.
use crate::protocol::ut61eplus::tables::{self, ut61e_plus::UT61E_PLUS};
use crate::protocol::zotek;
use crate::protocol::{
    Choice, DeviceProfile, Protocol, Setting, Stability, command as cmd, unsupported_setting,
};
use crate::transport::{NullTransport, Transport};
use scenarios::{AuxSpec, SCENARIOS, Scenario};
use state::MeterState;
use std::borrow::Cow;
use std::time::{Duration, Instant};

/// Short identifier for a mock scenario, usable from CLI `--mock-mode` and GUI selector.
///
/// Declared in [`SCENARIOS`] order: a variant's discriminant is its index
/// there, which a const assertion beside the table checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockMode {
    DcV,
    AcV,
    Ohm,
    Capacitance,
    Hz,
    Temp,
    DcMa,
    OhmOl,
    Ncv,
    AcVHz,
    TempDual,
    TempDiff,
    TempDiffRev,
    Noise,
    Power,
    MinMax,
    AutoRange,
}

/// How many scenarios the auto-cycle and SELECT go round: those up to
/// `Noise`.
const CYCLE_LEN: usize = MockMode::Noise as usize + 1;

/// [`SCENARIOS`] projected to bare variants, so `ALL` can't drift from the table.
const fn all_modes() -> [MockMode; SCENARIOS.len()] {
    let mut out = [MockMode::DcV; SCENARIOS.len()];
    let mut i = 0;
    while i < SCENARIOS.len() {
        out[i] = SCENARIOS[i].id;
        i += 1;
    }
    out
}

/// Most sub-values a frame of the auto-cycling scenarios carries.
const CYCLE_MAX_AUX_VALUES: usize = 2;

impl MockMode {
    /// All available modes in scenario order.
    pub const ALL: &[MockMode] = &all_modes();

    /// This mode's scenario: its row in [`SCENARIOS`], which lists the
    /// variants in declaration order.
    fn scenario(self) -> &'static Scenario {
        &SCENARIOS[self as usize]
    }

    /// Short string label for CLI and display.
    pub fn label(self) -> &'static str {
        self.scenario().label
    }

    /// Human-readable description.
    pub fn description(self) -> &'static str {
        self.scenario().description
    }

    /// This mode's index in [`MockMode::ALL`] — the id the mock hands to
    /// `Protocol::choices` and takes back in `Protocol::select`.
    fn choice_id(self) -> u16 {
        self as u16
    }

    /// Whether only pinning reaches this mode: it is outside the auto-cycle
    /// and SELECT's round. A frame there may carry more sub-values than
    /// [`CYCLE_MAX_AUX_VALUES`], and the CSV columns of the cycling mock are
    /// sized by that count.
    fn pinned_only(self) -> bool {
        self as usize >= CYCLE_LEN
    }

    /// Every label, comma-separated: the list `--mock-mode` help and the
    /// parse error both quote, so the two can't name different modes.
    pub fn label_list() -> String {
        MockMode::ALL
            .iter()
            .map(|m| m.label())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The mode behind a `Protocol::choices` id — the inverse of
    /// [`Self::choice_id`], for a consumer that has to name the scenario it
    /// just picked (the GUI re-pins its Settings row with it).
    pub fn from_choice_id(id: u16) -> Option<MockMode> {
        SCENARIOS.get(usize::from(id)).map(|s| s.id)
    }
}

/// The mode groups the mock offers as remote mode choices, standing in for a
/// meter's "same dial position, different function" set (the UT181A's V AC
/// with and without its Hz sub-display, say). Everything outside a group
/// reports no choices, so consumers exercise the unsupported path too.
const MOCK_MODE_GROUPS: [&[MockMode]; 2] = [
    &[MockMode::AcV, MockMode::AcVHz],
    // Four entries, like a real UT181A on the temperature dial: one probe,
    // both probes, and the two arithmetic arrangements.
    &[
        MockMode::Temp,
        MockMode::TempDual,
        MockMode::TempDiff,
        MockMode::TempDiffRev,
    ],
];

impl std::str::FromStr for MockMode {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        let needle = s.to_lowercase();
        for scenario in &SCENARIOS {
            if scenario.label == needle || scenario.aliases.contains(&needle.as_str()) {
                return Ok(scenario.id);
            }
        }
        Err(format!(
            "unknown mock mode: {s}\nValid modes: {}",
            MockMode::label_list()
        ))
    }
}

impl std::fmt::Display for MockMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

/// Mock protocol that generates synthetic measurements without hardware.
///
/// Remote mode selection (`Protocol::choices` / `Protocol::select`)
/// is modelled on the two multi-display scenario pairs listed in
/// [`MOCK_MODE_GROUPS`]: from either member the mock offers both, and
/// selecting one jumps the live scenario there and restarts its waveform. An
/// auto-cycling mock keeps auto-cycling — it resumes the cycle from the
/// selected scenario rather than pinning to it, so the demo keeps moving.
pub struct MockProtocol {
    /// The live scenario.
    current: MockMode,
    /// Session instant the current scenario started. Values are evaluated at
    /// `now - scenario_started`, so the waveform is a smooth function of time
    /// regardless of read cadence. On scenario advance, this is reset to `now`.
    scenario_started: Instant,
    /// The session's time base, so a scaled or preseeded run gets the waveform
    /// a real run of that length would have produced. Real by default.
    clock: Clock,
    /// When false, stays on the current scenario indefinitely.
    auto_cycle: bool,
    /// What the buttons have done to the meter, and what that does to a
    /// reading.
    state: MeterState,
    /// The mode last read back, for the cycle driver. There is no dial to
    /// infer (see [`MockProtocol::dial_positions`]).
    dial: cycle::DialState,
    profile: DeviceProfile,
}

impl MockProtocol {
    /// Create a mock protocol that auto-cycles through every scenario that is
    /// not pinned-only.
    pub fn new() -> Self {
        let clock = Clock::real();
        Self {
            current: SCENARIOS[0].id,
            scenario_started: clock.now(),
            clock,
            auto_cycle: true,
            state: MeterState::default(),
            dial: cycle::DialState::default(),
            profile: DeviceProfile {
                id: "mock",
                // Verified so the GUI doesn't show the stability badge —
                // mock behavior is deterministic and needs no hardware validation.
                stability: Stability::Verified,
                supported_commands: UT61EPLUS_COMMANDS,
                max_aux_values: CYCLE_MAX_AUX_VALUES,
                verification_issue: None,
                meter_keys: METER_KEYS,
            },
        }
    }

    /// Create a mock protocol pinned to a specific mode.
    /// The mode repeats indefinitely; use `select`/`select2` commands to switch manually.
    pub fn with_mode(mode: MockMode) -> Self {
        let mut proto = Self::new();
        proto.current = mode;
        proto.auto_cycle = false;
        // The other modes keep the cycle's count, as SELECT leads from one to
        // another.
        if mode.pinned_only() {
            proto.profile.max_aux_values = mode.scenario().aux.len();
        }
        proto
    }

    /// Run the waveform on `clock` instead of wall time, restarting the
    /// current scenario at its `now`.
    ///
    /// `pub(crate)` because a mock session is built as a whole by
    /// [`open_mock_clocked`], which hands the same clock to the [`Dmm`].
    pub(crate) fn with_clock(mut self, clock: Clock) -> Self {
        self.scenario_started = clock.now();
        self.clock = clock;
        self
    }

    /// Return the current scenario's `MockMode`.
    pub fn current_mode(&self) -> MockMode {
        self.current
    }

    fn current_scenario(&self) -> &'static Scenario {
        self.current.scenario()
    }

    fn advance_scenario(&mut self) {
        // A pinned-only scenario is not on the round; SELECT leaves it for
        // the first one.
        let next = self.current as usize + 1;
        self.current = SCENARIOS[if next < CYCLE_LEN { next } else { 0 }].id;
        self.scenario_started = self.clock.now();
        self.state.leave_scenario();
    }

    /// A scenario's mode byte as the UT61E+ table knows it.
    fn table_mode(mode_raw: u16) -> Option<Mode> {
        u8::try_from(mode_raw).ok().and_then(Mode::from_byte)
    }

    /// The range byte the meter reports: the rung RANGE was stepped to, or
    /// the one auto-ranging picked for the scenario.
    fn reported_range(&self) -> u8 {
        self.state.reported_range(self.current_scenario().range_raw)
    }

    /// What the reading calls its range.
    ///
    /// A manually selected rung renames the range the way the meter's own
    /// reading would. The value and its unit stay the scenario's: the label
    /// table carries no numeric limit to rescale them with, and a unit
    /// swapped on its own would put the reading off by a decade.
    fn range_label(&self, scenario: &Scenario, range_raw: u8) -> Cow<'static, str> {
        if self.state.on_a_manual_rung()
            && let Some(info) = Self::table_mode(scenario.mode_raw)
                .and_then(|mode| UT61E_PLUS.range_info(mode, range_raw))
        {
            return Cow::Borrowed(info.label);
        }
        Cow::Borrowed(scenario.range_label)
    }

    /// The mock's own state as a reading, for the cycle driver's benefit.
    ///
    /// `Protocol::choices` is handed a reading by the caller, but the mock is
    /// its own source of truth for what it is measuring and the caller's may
    /// be stale — so the mode, range and flag fields the driver looks at are
    /// filled from the live scenario instead. It reads no other field.
    fn state_frame(&self) -> Measurement {
        Measurement {
            mode_raw: self.current_scenario().mode_raw,
            range_raw: self.reported_range(),
            flags: self.state.flags(),
            // The driver reads no value.
            ..Measurement::from_payload(&[], MeasuredValue::Absent)
        }
    }

    /// The scenarios reachable from the live one, for `Protocol::choices`.
    ///
    /// Not `cycle::mode_choices`: the mock has no dial table to resolve a
    /// position from, and its ids are scenario indices rather than mode
    /// bytes — four temperature scenarios all report 0x0A, so a mode byte
    /// cannot name which one is live. [`MOCK_MODE_GROUPS`] stands in for the
    /// dial position.
    fn mode_choices(&self) -> Vec<Choice> {
        let live = self.current_mode();
        let Some(group) = MOCK_MODE_GROUPS.iter().find(|g| g.contains(&live)) else {
            return Vec::new();
        };
        group
            .iter()
            .map(|&mode| Choice {
                id: mode.choice_id(),
                label: Cow::Borrowed(mode.scenario().mode),
                current: mode == live,
            })
            .collect()
    }

    /// Jump the live scenario, for `Protocol::select`.
    ///
    /// Not `cycle::select_mode`, for the reason [`Self::mode_choices`] gives:
    /// there is no ring to walk, so the scenario is switched outright and its
    /// waveform restarted.
    fn select_scenario(&mut self, id: u16) -> Result<()> {
        let mode = MockMode::from_choice_id(id)
            .filter(|&mode| !mode.pinned_only() || mode == self.current);
        let Some(mode) = mode else {
            return Err(Unsupported::NoSuchChoice {
                setting: Setting::Mode,
                id,
            }
            .into());
        };
        self.current = mode;
        self.scenario_started = self.clock.now();
        // A UT61E+ switch never ends held: SELECT clears HOLD, and the
        // driver releases it for the Hz/% press HOLD drops.
        self.state.release_hold();
        Ok(())
    }

    /// The scenario's sub-values at `elapsed`.
    fn aux_values(specs: &'static [AuxSpec], elapsed: f64, duration: f64) -> Vec<AuxValue> {
        specs
            .iter()
            .filter_map(|spec| {
                let reading = (spec.read_fn)(elapsed, duration)?;
                let (value, display_raw) = Self::shown(reading.value, reading.decimals);
                Some(AuxValue {
                    label: Cow::Borrowed(spec.label),
                    display_raw,
                    value,
                    unit: Cow::Borrowed(spec.units[reading.unit]),
                    elapsed_secs: reading.elapsed_secs,
                })
            })
            .collect()
    }

    /// `value` as the display shows it, and its digits: `decimals` after the
    /// point, or as many as the display holds.
    fn shown(value: MeasuredValue, decimals: Option<usize>) -> (MeasuredValue, Option<String>) {
        match (value, decimals) {
            (MeasuredValue::Normal(v), Some(decimals)) => {
                let v = Self::rounded(v, decimals);
                (MeasuredValue::Normal(v), Some(format!("{v:.decimals$}")))
            }
            (value, _) => {
                let value = Self::as_displayed(value);
                let display_raw = Self::format_display(&value);
                (value, display_raw)
            }
        }
    }

    /// Elapsed seconds since the current scenario started. Uses
    /// `checked_duration_since` so a backward clock jump returns 0 instead of
    /// panicking.
    fn elapsed_secs(&self) -> f64 {
        self.clock
            .now()
            .checked_duration_since(self.scenario_started)
            .unwrap_or(Duration::ZERO)
            .as_secs_f64()
    }

    /// Decimals the display writes `v` with: enough to fill its 7 chars.
    fn display_decimals(v: f64) -> usize {
        let abs = v.abs();
        if abs >= 100.0 {
            2
        } else if abs >= 10.0 {
            3
        } else {
            4
        }
    }

    fn rounded(v: f64, decimals: usize) -> f64 {
        let scale = 10f64.powi(decimals as i32);
        (v * scale).round() / scale
    }

    /// `value` as the display shows it: a meter sends the reading it
    /// displays, in steps of its last digit, never the waveform behind it.
    fn as_displayed(value: MeasuredValue) -> MeasuredValue {
        match value {
            MeasuredValue::Normal(v) => {
                MeasuredValue::Normal(Self::rounded(v, Self::display_decimals(v)))
            }
            other => other,
        }
    }

    /// Format a value as a 7-char right-justified display string matching real meter format.
    fn format_display(value: &MeasuredValue) -> Option<String> {
        match value {
            MeasuredValue::Normal(v) => {
                let decimals = Self::display_decimals(*v);
                let mut s = format!("{v:>7.*}", decimals);
                // Clamp to exactly 7 chars — real meter display is always 7
                s.truncate(7);
                Some(s)
            }
            MeasuredValue::Overload => Some("    OL ".to_string()),
            // The UT61E+ the mock imitates never shows a word instead of a
            // reading, and no mock scenario sends a frame without one; the
            // arm is here for exhaustiveness only.
            MeasuredValue::NcvLevel(_)
            | MeasuredValue::NoReading(_)
            | MeasuredValue::Verdict { .. }
            | MeasuredValue::Absent => None,
        }
    }

    /// Lit segments on the UT61E+'s bar graph at full scale.
    ///
    /// The real meter sends `byte12 * 10 + byte13` = segments on a
    /// 46-segment LCD bar (hardware-verified, see
    /// docs/research/ut61eplus/reverse-engineered-protocol.md §"Bar graph
    /// encoding"). The mock previously scaled to 0-800, roughly 17x that, so
    /// anything developed or tested against `--device mock` saw a range the
    /// hardware never produces.
    const BAR_GRAPH_SEGMENTS: f64 = 46.0;

    /// Bar-graph position for a reading, on the meter's own segment scale.
    fn compute_progress(value: &MeasuredValue, range_max: f64) -> Option<u16> {
        match value {
            MeasuredValue::Normal(v) => {
                let ratio = v.abs() / range_max;
                Some((ratio * Self::BAR_GRAPH_SEGMENTS).min(Self::BAR_GRAPH_SEGMENTS) as u16)
            }
            // Over-range pins the bar full.
            MeasuredValue::Overload => Some(Self::BAR_GRAPH_SEGMENTS as u16),
            MeasuredValue::NcvLevel(_)
            | MeasuredValue::NoReading(_)
            | MeasuredValue::Verdict { .. }
            | MeasuredValue::Absent => None,
        }
    }
}

impl Default for MockProtocol {
    fn default() -> Self {
        Self::new()
    }
}

/// The UT61E+'s answers, from the mock's own state rather than a wrapped
/// driver. `capture_steps` stays empty on purpose: a capture confirms a
/// decoder against a meter, and the mock has neither.
impl Protocol for MockProtocol {
    // Answers each request at once, like the UT61E+ on its cable.
    fn delivery(&self) -> crate::protocol::Delivery {
        crate::protocol::Delivery::Polled
    }

    // The waveform is a function of session time: nothing queues.
    fn discard_input(&mut self, _transport: &dyn Transport) -> Result<()> {
        Ok(())
    }

    fn init(&mut self, _transport: &dyn Transport) -> Result<()> {
        Ok(())
    }

    fn request_measurement(&mut self, _transport: &dyn Transport) -> Result<Measurement> {
        let elapsed = self.elapsed_secs();
        let scenario = self.current_scenario();
        let raw = (scenario.value_fn)(elapsed, scenario.duration_secs);
        let aux_values = Self::aux_values(
            scenario.aux,
            self.state.aux_elapsed(elapsed),
            scenario.duration_secs,
        );
        // The buttons act on the first unit's numbers, so a REL baseline or a
        // stored extreme outlasts a change of unit.
        let value = Self::as_displayed(self.state.apply(raw));
        let progress = Self::compute_progress(&value, scenario.range_max);
        let reading = match value {
            MeasuredValue::Normal(v) if scenario.units.len() > 1 => scenarios::autoranged(v),
            value => value.into(),
        };
        let (value, display_raw) = Self::shown(reading.value, reading.decimals);
        let range_raw = self.reported_range();

        let measurement = Measurement {
            mode: Cow::Borrowed(scenario.mode),
            mode_raw: scenario.mode_raw,
            range_raw,
            range_label: self.range_label(scenario, range_raw),
            unit: Cow::Borrowed(scenario.units[reading.unit]),
            display_raw,
            progress,
            flags: self.state.flags(),
            aux_values,
            main_label: scenario.main_label,
            // The mock has no wire bytes to report.
            ..Measurement::from_payload(&[], value)
        };
        // Every reading the cycle driver takes is one of these, so record the
        // mode from here as the hardware families do from their parser.
        let positions = self.dial_positions();
        self.dial.observe(positions, measurement.mode_raw);

        if elapsed >= scenario.duration_secs {
            if self.auto_cycle {
                self.advance_scenario();
            } else if !self.current.pinned_only() {
                // Loop the pattern without changing mode. A pinned-only
                // scenario runs on: its waveform repeats by itself, and its
                // energy or extremes carry over from one period to the next.
                self.scenario_started = self.clock.now();
            }
        }

        Ok(measurement)
    }

    fn parse_payload(&self, _payload: &[u8]) -> Result<Measurement> {
        // The mock synthesises readings; there are no wire bytes to decode.
        Err(Unsupported::NoWireFormat.into())
    }

    fn send_command(&mut self, _transport: &dyn Transport, command: &str) -> Result<()> {
        let elapsed = self.elapsed_secs();
        let scenario = self.current_scenario();
        let value = || (scenario.value_fn)(elapsed, scenario.duration_secs);
        // A press that would turn a flag on where the UT61E+ ignores that
        // button leaves it off, as does the meter: the UT61E+ driver's own
        // answer. One already lit, carried over from another scenario, still
        // answers its button.
        let applies = |flag| !flag_states_for(&UT61E_PLUS, flag, scenario.mode_raw).is_empty();
        match command {
            cmd::HOLD if !self.state.held() && !applies(FlagSetting::Hold) => {}
            cmd::HOLD => self.state.press_hold(value(), elapsed),
            // Under HOLD the UT61E+ drops REL and Hz/%, and SELECT, RANGE and
            // AUTO land and release it (ut61-family spec §6.3).
            cmd::REL if self.state.held() => {}
            // The meter also refuses REL over OL, whatever the mode. The
            // scenario's live value stands for the screen: only `ohm_ol`
            // reads OL, and it reads nothing else, so a MIN/MAX or Peak
            // started there shows OL too.
            cmd::REL
                if !self.state.rel_on()
                    && (!applies(FlagSetting::Rel)
                        || !matches!(value(), MeasuredValue::Normal(_))) => {}
            cmd::REL => self.state.press_rel(value()),
            cmd::RANGE => {
                self.state.release_hold();
                let ladder = self.range_ladder(scenario.mode_raw);
                self.state.press_range(ladder.len(), scenario.range_raw);
            }
            cmd::AUTO => {
                self.state.release_hold();
                self.state.set_auto_range();
            }
            cmd::MINMAX if !self.state.minmax_recording() && !applies(FlagSetting::MinMax) => {}
            cmd::MINMAX => self.state.press_minmax(),
            cmd::EXIT_MINMAX => self.state.exit_minmax(),
            cmd::PEAK if !self.state.peak_on() && !applies(FlagSetting::Peak) => {}
            cmd::PEAK => self.state.press_peak(),
            cmd::EXIT_PEAK => self.state.exit_peak(),
            "select2" if self.state.held() => {}
            cmd::SELECT | "select2" => {
                self.state.release_hold();
                self.advance_scenario();
            }
            cmd::LIGHT => { /* no-op */ }
            _ => return Err(Unsupported::Command(command.to_string()).into()),
        }
        Ok(())
    }

    fn get_name(&mut self, _transport: &dyn Transport) -> Result<Option<String>> {
        Ok(Some("Mock UT61E+".to_string()))
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    // The mock emits UT61E+ mode and range bytes, so it answers spec lookups
    // from the UT61E+ manual tables (with `mock_specs_match_the_ut61eplus_ones`
    // asserting it). Without these overrides the trait defaults returned None,
    // so `Measurement::spec` was never populated and the GUI's Specifications
    // panel stayed empty for the whole mock session — the path used for demos,
    // screenshots and UI development.
    fn spec_info(&self, m: &Measurement) -> Option<&'static crate::specs::SpecInfo> {
        SpecModel::Ut61ePlus.row(m).map(|row| &row.spec)
    }

    fn mode_spec_info(&self, m: &Measurement) -> Option<&'static crate::specs::ModeSpecInfo> {
        SpecModel::Ut61ePlus.table(m).map(|table| &table.mode)
    }

    fn spec_sheet(&self) -> Vec<crate::specs::SpecSheetTable> {
        SpecModel::Ut61ePlus.sheet()
    }

    /// The `current` argument is ignored: the mock is its own source of
    /// truth for what it is measuring, and a caller could hand back a stale
    /// reading, so the driver is given [`Self::state_frame`] instead.
    fn choices(&self, setting: Setting, _current: &Measurement) -> Vec<Choice> {
        match setting {
            Setting::Mode => self.mode_choices(),
            Setting::Range => cycle::range_choices(self, &self.state_frame()),
            flag => match FlagSetting::of(flag) {
                Some(flag) => cycle::flag_choices(self, flag, &self.state_frame()),
                None => Vec::new(),
            },
        }
    }

    fn select(&mut self, transport: &dyn Transport, setting: Setting, id: u16) -> Result<()> {
        match setting {
            Setting::Mode => self.select_scenario(id),
            Setting::Range => {
                // The meter locks the range while MIN/MAX records (verified
                // 2026-03-21), and the walk cannot discover that: the lock
                // freezes the reading on the rung it caught, so a select of
                // that very rung would look like it had already arrived.
                // Only the rungs the walk would otherwise reach are refused,
                // leaving an unknown id to the driver's own validation.
                if self.state.minmax_recording()
                    && cycle::range_choices(self, &self.state_frame())
                        .iter()
                        .any(|c| c.id == id)
                {
                    return Err(Rejected::MinMaxLocksRange.into());
                }
                cycle::select_range(self, transport, id)
            }
            flag => match FlagSetting::of(flag) {
                Some(flag) => cycle::select_flag(self, transport, flag, id),
                None => Err(unsupported_setting(setting)),
            },
        }
    }
}

/// The mock reaches its settings through the same driver the button-cycling
/// families use, so a choice list or a select that works here works there. A
/// press is a change to [`MeterState`] rather than a wire write, and the
/// fresh frame the driver reads back is the next synthesised reading.
impl CycleMeter for MockProtocol {
    /// No dial to walk: the mock's ids are scenario indices, not mode bytes
    /// (see [`MockProtocol::mode_choices`]), so mode walking never applies
    /// and the inferred position stays unknown.
    fn dial_positions(&self) -> &'static [cycle::DialPosition] {
        &[]
    }

    fn dial_state(&self) -> &cycle::DialState {
        &self.dial
    }

    fn dial_state_mut(&mut self) -> &mut cycle::DialState {
        &mut self.dial
    }

    /// The button's own command — the one `dmm-cli command` sends.
    fn press(&mut self, transport: &dyn Transport, button: CycleButton) -> Result<()> {
        let command = match button {
            CycleButton::Select => cmd::SELECT,
            CycleButton::Hz => "select2",
            CycleButton::Range => cmd::RANGE,
            CycleButton::Hold => cmd::HOLD,
            CycleButton::Rel => cmd::REL,
            CycleButton::MinMax => cmd::MINMAX,
            CycleButton::Peak => cmd::PEAK,
        };
        self.send_command(transport, command)
    }

    fn read(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        Protocol::request_measurement(self, transport)
    }

    /// The scenario's own name, so a message names the mode the way the
    /// reading does. The live scenario answers first: several share a mode
    /// byte, and the messages are always about the one the mock is in.
    fn mode_label(&self, mode: u16) -> Cow<'static, str> {
        let live = self.current_scenario();
        if live.mode_raw == mode {
            return Cow::Borrowed(live.mode);
        }
        match SCENARIOS.iter().find(|s| s.mode_raw == mode) {
            Some(scenario) => Cow::Borrowed(scenario.mode),
            // Spelled as the UT61E+ it simulates spells a mode it lacks.
            None => crate::protocol::unknown_byte_mode(mode),
        }
    }

    /// Nothing to wait for: a press lands in the mock's own state and the
    /// next synthesised reading already shows it, so no stale frame can
    /// arrive.
    fn settle(&self) -> cycle::Settle {
        cycle::Settle {
            delay: Duration::ZERO,
            reads: 1,
        }
    }

    /// The mock stands in for a UT61E+, so the ladder is that meter's, from
    /// the same table the range labels come from.
    fn range_ladder(&self, mode: u16) -> Vec<Cow<'static, str>> {
        match Self::table_mode(mode) {
            Some(mode) => tables::range_ladder(&UT61E_PLUS, mode),
            None => Vec::new(),
        }
    }

    fn set_auto_range(&mut self, transport: &dyn Transport) -> Result<()> {
        self.send_command(transport, cmd::AUTO)
    }

    /// The UT61E+ driver's own answer for the scenario's mode byte: each
    /// flag only where that meter reacts to it, so nobody developing against
    /// the mock sees a control work where the real meter ignores it. Every
    /// scenario reports a UT61+ mode byte, the temperature and sub-value
    /// ones included, so none needs a rule of its own.
    fn flag_states(&self, setting: FlagSetting, mode: u16) -> &'static [u16] {
        flag_states_for(&UT61E_PLUS, setting, mode)
    }

    fn exit_flag(&mut self, transport: &dyn Transport, setting: FlagSetting) -> Result<()> {
        match setting {
            FlagSetting::MinMax => self.send_command(transport, cmd::EXIT_MINMAX),
            FlagSetting::Peak => self.send_command(transport, cmd::EXIT_PEAK),
            // HOLD and REL press their own button back off, so the driver
            // never asks this of them.
            other => Err(unsupported_setting(other.setting())),
        }
    }
}

/// Every label the simulated devices show: each mock scenario's mode,
/// range and sub-value labels, the UT61E+ rungs a manual range renames it
/// to, and [`cycle::all_choice_labels`] with each scenario live; and the
/// simulated ZT-5B's.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    use crate::text::TextKind;
    let by = devices::MOCK.id;
    for scenario in &SCENARIOS {
        out.add(TextKind::Mode, scenario.mode, by);
        out.add(TextKind::Range, scenario.range_label, by);
        for aux in scenario.aux {
            out.add(TextKind::Aux, aux.label, by);
        }
        let mock = MockProtocol::with_mode(scenario.id);
        if let Some(mode) = MockProtocol::table_mode(scenario.mode_raw) {
            // The range byte is a nibble (UT61+ family spec §2.4).
            for range in 0..=0x0F {
                if let Some(info) = UT61E_PLUS.range_info(mode, range) {
                    out.add(TextKind::Range, info.label, by);
                }
            }
        }
        cycle::all_choice_labels(&mock, [scenario.mode_raw], by, out);
    }
    zotek::sim::all_labels(out);
}

/// Create a mock Dmm instance pinned to a specific mode.
pub fn open_mock_mode(mode: MockMode) -> Result<Dmm<NullTransport>> {
    open_mock_clocked(Some(mode), Clock::real())
}

/// Create a mock Dmm instance running on `clock`, pinned to `mode` if given.
///
/// The one entry point that takes a clock: both halves of a mock session need
/// it — the waveform is a function of session time, and the `Dmm` stamps its
/// readings with the same clock — and the mock is the only device a virtual
/// clock makes sense for, a real meter being paced by USB.
pub(crate) fn open_mock_clocked(
    mode: Option<MockMode>,
    clock: Clock,
) -> Result<Dmm<NullTransport>> {
    let protocol = match mode {
        Some(mode) => MockProtocol::with_mode(mode),
        None => MockProtocol::new(),
    };
    let dmm = Dmm::new(NullTransport, Box::new(protocol.with_clock(clock.clone())))?;
    Ok(dmm.with_clock(clock))
}

/// Shortest tick a simulated meter that answers requests is read at.
///
/// The mock UT61E+ answers a request at once, so a 0 ms interval would spin
/// the loop; 100 ms is about how fast a real one answers on its USB cable.
const POLLED_TICK_FLOOR: Duration = Duration::from_millis(100);

/// The tick to read a simulated meter at, for an interval of `tick`: floored
/// at [`POLLED_TICK_FLOOR`] for one that answers requests, as given for one
/// that streams at its own pace. Asked after open, where the delivery is
/// known; both binaries go through here so a mock runs alike in each.
pub fn simulated_tick(delivery: crate::protocol::Delivery, tick: Duration) -> Duration {
    match delivery {
        crate::protocol::Delivery::Polled => tick.max(POLLED_TICK_FLOOR),
        crate::protocol::Delivery::Streamed => tick,
    }
}

/// Open the simulated registry entry `device` on `clock`: the UT61E+ mock,
/// pinned to `mode` when one is given, or the ZT-5B one, which has no
/// scenarios and ignores `mode`, as `--mock-mode` documents for every
/// device but `mock`.
///
/// What both binaries open for an entry that needs no hardware, so a new
/// simulated device needs no change in either.
pub fn open_simulated(
    device: &SelectableDevice,
    mode: Option<MockMode>,
    clock: Clock,
) -> Result<Dmm<NullTransport>> {
    if device.id == devices::MOCK.id {
        open_mock_clocked(mode, clock)
    } else if device.id == zotek::sim::MOCK_ZT5B.id {
        let protocol = zotek::sim::MockZt5b::new(clock.clone());
        Ok(Dmm::new(NullTransport, Box::new(protocol))?.with_clock(clock))
    } else {
        Err(Error::NotSimulated(device.id))
    }
}

/// Every unit a mock reading can carry, for [`crate::protocol::all_units`].
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    use crate::measurement::NO_UNIT;
    for scenario in &SCENARIOS {
        let units = scenario.aux.iter().flat_map(|aux| aux.units);
        let units = scenario.units.iter().chain(units);
        // Walked as it is shown: none.
        out.extend(units.map(|&unit| if unit == NO_UNIT { "" } else { unit }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measurement::{Elapsed, MainLabel, NO_UNIT};
    use scenarios::{
        scenario_duration, temp_diff_rev_value, temp_diff_value, temp_value, temp2_value,
    };

    /// A mock that auto-cycles.
    fn open_mock() -> Result<Dmm<NullTransport>> {
        open_mock_clocked(None, Clock::real())
    }

    #[test]
    fn labels_and_aliases_are_unique_and_round_trip() {
        let mut seen: Vec<&str> = Vec::new();
        for scenario in &SCENARIOS {
            for name in std::iter::once(&scenario.label).chain(scenario.aliases) {
                assert!(!seen.contains(name), "'{name}' appears twice in SCENARIOS");
                seen.push(name);
                assert_eq!(
                    name.parse::<MockMode>().unwrap(),
                    scenario.id,
                    "'{name}' should parse as {:?}",
                    scenario.id
                );
            }
            assert_eq!(scenario.id.label(), scenario.label);
            assert_eq!(scenario.id.to_string(), scenario.label);
        }
    }

    /// Each entry that needs no hardware opens as the device it names, on
    /// the clock it is given.
    #[test]
    fn only_a_polled_mock_is_floored() {
        use crate::protocol::Delivery;
        let ms = Duration::from_millis;
        assert_eq!(simulated_tick(Delivery::Polled, ms(0)), ms(100));
        assert_eq!(simulated_tick(Delivery::Polled, ms(500)), ms(500));
        assert_eq!(simulated_tick(Delivery::Streamed, ms(0)), ms(0));
        let clock = Clock::manual();
        let delivery = |id| {
            let device = crate::protocol::registry::find_device(id).unwrap();
            open_simulated(device, None, clock.clone())
                .unwrap()
                .delivery()
        };
        assert_eq!(delivery("mock"), Delivery::Polled);
        assert_eq!(delivery(zotek::sim::MOCK_ZT5B.id), Delivery::Streamed);
    }

    #[test]
    fn open_simulated_opens_each_mock_by_its_entry() {
        use crate::protocol::registry;
        let clock = Clock::manual();
        for device in registry::DEVICES.iter().filter(|d| !d.requires_hardware) {
            let mut dmm = open_simulated(device, None, clock.clone()).unwrap();
            let expected = (device.new_protocol)().profile().id;
            assert_eq!(dmm.profile().id, expected, "{}", device.id);
            assert_eq!(dmm.request_measurement().unwrap().timestamp, clock.now());
        }
        let ohm = open_simulated(
            registry::find_device("mock").unwrap(),
            Some(MockMode::Ohm),
            clock,
        );
        assert_eq!(ohm.unwrap().request_measurement().unwrap().mode, "Ω");
        let meter = registry::find_device("ut61eplus").unwrap();
        assert!(open_simulated(meter, None, Clock::real()).is_err());
    }

    #[test]
    fn test_produces_measurements() {
        let mut dmm = open_mock().unwrap();
        for _ in 0..5 {
            let m = dmm.request_measurement().unwrap();
            assert_eq!(m.mode, "DC V");
            assert_eq!(m.unit, "V");
            assert!(m.flags.auto_range);
        }
    }

    /// `Dmm::request_measurement` is what attaches specs, so go through it —
    /// the parser alone leaves `spec` as None by design. Without the mock's
    /// spec_info overrides the GUI's Specifications panel is empty for the
    /// whole session.
    #[test]
    fn mock_measurements_carry_specs() {
        let mut dmm = open_mock().unwrap();
        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "DC V");
        let spec = m.spec.expect("DC V should resolve a spec from the table");
        assert!(!spec.resolution.is_empty());
        assert!(
            m.mode_spec.is_some_and(|ms| ms.input_impedance.is_some()),
            "DC V should report an input impedance"
        );
    }

    /// The mock is meant to stand in for a UT61E+, so its specs must be the
    /// UT61E+'s — the very same statics, not a second copy that can drift.
    #[test]
    fn mock_specs_match_the_ut61eplus_ones() {
        fn same<T>(a: Option<&T>, b: Option<&T>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => std::ptr::eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
        }
        let ut61e = crate::protocol::ut61eplus::Ut61PlusProtocol::for_id("ut61eplus");
        for &mode in MockMode::ALL {
            let mut dmm = open_mock_mode(mode).unwrap();
            let m = dmm.request_measurement().unwrap();
            assert!(same(m.spec, ut61e.spec_info(&m)), "{mode:?}: spec");
            assert!(
                same(m.mode_spec, ut61e.mode_spec_info(&m)),
                "{mode:?}: mode spec"
            );
        }
    }

    /// .claude/rules/protocol.md: "Mocks must match real-device behavior …
    /// Mocks that diverge create false confidence." The real UT61E+ bar graph
    /// is 46 segments; the mock used to emit up to 800.
    #[test]
    fn progress_stays_on_the_real_bar_graph_scale() {
        let mut dmm = open_mock().unwrap();
        for _ in 0..20 {
            let m = dmm.request_measurement().unwrap();
            if let Some(p) = m.progress {
                assert!(
                    p <= MockProtocol::BAR_GRAPH_SEGMENTS as u16,
                    "progress {p} exceeds the meter's 46-segment bar"
                );
            }
        }
    }

    #[test]
    fn overload_pins_the_bar_full() {
        let p = MockProtocol::compute_progress(&MeasuredValue::Overload, 22.0);
        assert_eq!(p, Some(MockProtocol::BAR_GRAPH_SEGMENTS as u16));
    }

    #[test]
    fn progress_scales_with_the_range() {
        // Half of full scale → half the segments.
        let half = MockProtocol::compute_progress(&MeasuredValue::Normal(11.0), 22.0);
        assert_eq!(half, Some(23));
        let zero = MockProtocol::compute_progress(&MeasuredValue::Normal(0.0), 22.0);
        assert_eq!(zero, Some(0));
    }

    #[test]
    fn test_mode_cycling() {
        // Values are a function of elapsed time, so triggering auto-advance
        // means moving session time past the scenario duration rather than
        // counting reads. Drive the protocol directly, on a clock the test owns.
        let clock = Clock::manual();
        let mut proto = MockProtocol::new().with_clock(clock.clone());
        let transport = NullTransport;
        let first_mode = proto
            .request_measurement(&transport)
            .unwrap()
            .mode
            .into_owned();
        // Move past the current scenario's duration and take a reading, which
        // triggers auto-advance.
        clock.advance(Duration::from_secs(60));
        let _ = proto.request_measurement(&transport).unwrap();
        let new_mode = proto.request_measurement(&transport).unwrap().mode;
        assert_ne!(first_mode, new_mode.as_ref());
    }

    #[test]
    fn test_hold_command() {
        let mut dmm = open_mock().unwrap();
        let m1 = dmm.request_measurement().unwrap();
        dmm.send_command("hold").unwrap();
        // Read several more — value should be frozen
        let m2 = dmm.request_measurement().unwrap();
        let m3 = dmm.request_measurement().unwrap();
        assert!(m2.flags.hold);
        assert!(m3.flags.hold);
        // Value should be the same
        if let (MeasuredValue::Normal(v2), MeasuredValue::Normal(v3)) = (&m2.value, &m3.value) {
            assert!((v2 - v3).abs() < 1e-10, "held values should be identical");
        }
        // Turn hold off
        dmm.send_command("hold").unwrap();
        let m4 = dmm.request_measurement().unwrap();
        assert!(!m4.flags.hold);
        let _ = m1; // used to establish initial state
    }

    #[test]
    fn test_rel_command() {
        let mut dmm = open_mock().unwrap();
        let _ = dmm.request_measurement().unwrap();
        dmm.send_command("rel").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.rel);
        // REL should produce a delta (value should be smaller than raw)
        if let MeasuredValue::Normal(v) = &m.value {
            // The delta should be close to zero for the first reading after baseline
            assert!(v.abs() < 10.0, "rel delta should be reasonable");
        }
        dmm.send_command("rel").unwrap();
        let m2 = dmm.request_measurement().unwrap();
        assert!(!m2.flags.rel);
    }

    #[test]
    fn test_select_advances() {
        let mut dmm = open_mock().unwrap();
        let m1 = dmm.request_measurement().unwrap();
        assert_eq!(m1.mode, "DC V");
        dmm.send_command("select").unwrap();
        let m2 = dmm.request_measurement().unwrap();
        assert_eq!(m2.mode, "AC V");
    }

    #[test]
    fn test_unsupported_command() {
        let mut dmm = open_mock().unwrap();
        let result = dmm.send_command("nonexistent");
        assert!(matches!(result, Err(Error::UnsupportedCommand(_))));
    }

    #[test]
    fn test_get_name() {
        let mut dmm = open_mock().unwrap();
        let name = dmm.get_name().unwrap();
        assert_eq!(name, Some("Mock UT61E+".to_string()));
    }

    #[test]
    fn test_profile() {
        let dmm = open_mock().unwrap();
        let profile = dmm.profile();
        assert_eq!(profile.id, "mock");
        assert_eq!(profile.stability, Stability::Verified);
        assert!(profile.supported_commands.contains(&"hold"));
        assert!(profile.supported_commands.contains(&"rel"));
        assert!(profile.supported_commands.contains(&"range"));
    }

    #[test]
    fn profile_max_aux_values_covers_every_scenario() {
        // The CLI and GUI size their fixed sub-value columns from this, so a
        // scenario may never emit more than the profile promises.
        let widest = SCENARIOS[..CYCLE_LEN]
            .iter()
            .map(|s| s.aux.len())
            .max()
            .unwrap_or(0);
        assert_eq!(widest, 2);
        assert_eq!(MockProtocol::new().profile().max_aux_values, widest);
        // A pinned-only mode has its own count; the others keep the cycle's.
        for &mode in MockMode::ALL {
            let count = match mode {
                MockMode::Power => 15,
                MockMode::MinMax | MockMode::AutoRange => 3,
                _ => widest,
            };
            let profile = *MockProtocol::with_mode(mode).profile();
            assert_eq!(profile.max_aux_values, count, "{mode:?}");
            assert!(mode.scenario().aux.len() <= count, "{mode:?}");
        }
    }

    /// Neither the auto-cycle, SELECT nor a pick by id reaches a pinned-only
    /// mode, whose frames would outgrow the profile's count.
    #[test]
    fn pinned_only_modes_are_reached_by_pinning_alone() {
        let transport = NullTransport;
        let pinned_only: Vec<MockMode> = MockMode::ALL
            .iter()
            .copied()
            .filter(|mode| mode.pinned_only())
            .collect();
        assert_eq!(
            pinned_only,
            [MockMode::Power, MockMode::MinMax, MockMode::AutoRange]
        );

        let clock = Clock::manual();
        let mut cycling = MockProtocol::new().with_clock(clock.clone());
        let mut selected = MockProtocol::with_mode(MockMode::DcV);
        for step in 1..=2 * CYCLE_LEN {
            clock.advance(Duration::from_secs(60));
            cycling.request_measurement(&transport).unwrap();
            selected.send_command(&transport, cmd::SELECT).unwrap();
            let expected = MockMode::ALL[step % CYCLE_LEN];
            assert_eq!(cycling.current_mode(), expected);
            assert_eq!(selected.current_mode(), expected);
        }

        for mode in pinned_only {
            let mut proto = MockProtocol::new();
            let picked = proto.select(&transport, Setting::Mode, mode.choice_id());
            assert!(
                matches!(picked, Err(Error::UnsupportedCommand(_))),
                "{mode:?}: {picked:?}"
            );
            assert_eq!(proto.current_mode(), MockMode::DcV);
            // SELECT leaves one for the start of the round, not for the next
            // pinned-only one.
            let mut proto = MockProtocol::with_mode(mode);
            proto.send_command(&transport, cmd::SELECT).unwrap();
            assert_eq!(proto.current_mode(), MockMode::DcV);
        }
    }

    /// `mode`'s readings every 100 ms for `secs` seconds, with their time.
    fn readings_over(mode: MockMode, secs: u64) -> Vec<(f64, Measurement)> {
        let clock = Clock::manual();
        let mut proto = MockProtocol::with_mode(mode).with_clock(clock.clone());
        (0..secs * 10)
            .map(|i| {
                let m = proto.request_measurement(&NullTransport).unwrap();
                clock.advance(Duration::from_millis(100));
                (i as f64 / 10.0, m)
            })
            .collect()
    }

    fn aux<'a>(m: &'a Measurement, label: &str) -> Option<&'a AuxValue> {
        m.aux_values.iter().find(|a| a.label == label)
    }

    /// A sub-value's number, its current in mA whatever unit it is shown in.
    fn number(m: &Measurement, label: &str) -> f64 {
        let a = aux(m, label).unwrap_or_else(|| panic!("no {label}"));
        match a.value {
            MeasuredValue::Normal(v) if a.unit == "\u{00B5}A" => v / 1000.0,
            MeasuredValue::Normal(v) => v,
            ref other => panic!("{label}: expected Normal, got {other:?}"),
        }
    }

    fn main_number(m: &Measurement) -> f64 {
        match m.value {
            MeasuredValue::Normal(v) => v,
            ref other => panic!("expected Normal, got {other:?}"),
        }
    }

    #[track_caller]
    fn assert_close(a: f64, b: f64, tolerance: f64, what: &str) {
        assert!((a - b).abs() <= tolerance, "{what}: {a} vs {b}");
    }

    /// The first frame, whole: labels, order, units, digits and times
    /// as the DM40's decoder gives them for a mains load.
    #[test]
    fn power_sends_the_dm40s_fifteen_sub_values() {
        let (_, m) = &readings_over(MockMode::Power, 1)[0];
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("AC+DC Power", "W"));
        let row = |a: &AuxValue| {
            let text = a.display_raw.clone().unwrap();
            (
                a.label.to_string(),
                text,
                a.unit.to_string(),
                a.elapsed_secs,
            )
        };
        let rows: Vec<_> = m.aux_values.iter().map(row).collect();
        let expected = [
            ("Voltage", "230.00", "V", None),
            ("Current", "143.00", "mA", None),
            ("Energy", "23.619", "Wh", Some(Elapsed::Over(2400))),
            ("PF", "0.412", NO_UNIT, None),
            ("Apparent power", "32.89", "VA", None),
            ("Reactive power", "29.97", "var", None),
            ("Frequency", "50.0", "Hz", None),
            (
                "Apparent energy",
                "31.884",
                "VAh",
                Some(Elapsed::Over(2400)),
            ),
            ("Burden voltage", "0.072", "V", None),
            ("DC power", "0.01", "W", None),
            ("AC power", "13.54", "W", None),
            ("DC V", "1.42", "V", None),
            ("AC V", "230.00", "V", None),
            ("DC A", "4.29", "mA", None),
            ("AC A", "142.94", "mA", None),
        ];
        let expected =
            expected.map(|(l, t, u, e)| (l.to_string(), t.to_string(), u.to_string(), e));
        assert_eq!(rows, expected);
    }

    /// Frequency leaves the frame, DC V reads OL and the currents go to µA
    /// and back, each for a few seconds with neither of the others.
    #[test]
    fn power_shows_its_three_events_one_at_a_time() {
        let period = scenario_duration(MockMode::Power) as u64;
        // Runs of the same state over two periods, with their readings.
        let mut runs: Vec<([bool; 3], usize)> = Vec::new();
        for (t, m) in readings_over(MockMode::Power, 2 * period) {
            let no_frequency = aux(&m, "Frequency").is_none();
            assert_eq!(m.aux_values.len(), 15 - usize::from(no_frequency), "t={t}");
            let dc_v_ol = matches!(aux(&m, "DC V").unwrap().value, MeasuredValue::Overload);
            let units = ["Current", "DC A", "AC A"].map(|l| aux(&m, l).unwrap().unit.clone());
            assert!(units.iter().all(|u| *u == units[0]), "t={t}: {units:?}");
            let state = [no_frequency, dc_v_ol, units[0] == "\u{00B5}A"];
            match runs.last_mut() {
                Some((last, readings)) if *last == state => *readings += 1,
                _ => runs.push((state, 1)),
            }
        }
        let states: Vec<[bool; 3]> = runs.iter().map(|(state, _)| *state).collect();
        let none = [false; 3];
        let pass = [
            none,
            [true, false, false],
            none,
            [false, true, false],
            none,
            [false, false, true],
        ];
        assert_eq!(states, [&pass[..], &pass[..], &[none]].concat());
        assert!(runs.iter().all(|(_, readings)| *readings >= 30), "{runs:?}");
    }

    /// Every frame's numbers agree with one another to the digits shown, and
    /// the energies are the powers summed over the time that passed.
    #[test]
    fn power_values_are_consistent() {
        let period = scenario_duration(MockMode::Power) as u64;
        let readings = readings_over(MockMode::Power, 2 * period + 1);
        let (mut watt_hours, mut volt_ampere_hours) = (0.0, 0.0);
        let mut last = [0.0; 2];
        for (t, m) in &readings {
            let n = |label| number(m, label);
            let w = main_number(m);
            let (v, a, s) = (n("Voltage"), n("Current") / 1000.0, n("Apparent power"));
            assert_close(s, v * a, 0.01, "S = V\u{00B7}I");
            assert_close(w, s * n("PF"), 0.01, "P = S\u{00B7}PF");
            assert_close(s, w.hypot(n("Reactive power")), 0.02, "S = P and Q");
            assert_close(w, n("AC power") + n("DC power"), 0.011, "P = AC + DC");
            assert_close(n("Current"), n("AC A").hypot(n("DC A")), 0.02, "I parts");
            if !matches!(aux(m, "DC V").unwrap().value, MeasuredValue::Overload) {
                assert_close(v, n("AC V").hypot(n("DC V")), 0.02, "V parts");
                assert_close(
                    n("DC power"),
                    n("DC V") * n("DC A") / 1000.0,
                    0.01,
                    "DC power",
                );
            }

            let energies = [n("Energy"), n("Apparent energy")];
            assert!(energies[0] >= last[0] && energies[1] >= last[1], "t={t}");
            last = energies;
            assert_eq!(
                aux(m, "Energy").unwrap().elapsed_secs,
                Some(Elapsed::Over(2400 + *t as u32))
            );
            watt_hours += w / 36_000.0;
            volt_ampere_hours += s / 36_000.0;
        }
        let start = |label| number(&readings[0].1, label);
        assert_close(last[0] - start("Energy"), watt_hours, 0.01, "Energy");
        assert_close(
            last[1] - start("Apparent energy"),
            volt_ampere_hours,
            0.01,
            "Apparent energy",
        );
    }

    /// Max, Average and Min are those of the readings shown so far, over
    /// more than one period, with the UT181A's times.
    #[test]
    fn minmax_sub_values_follow_the_live_reading() {
        let period = scenario_duration(MockMode::MinMax) as u64;
        let (mut max, mut min, mut sum) = ((f64::MIN, 0), (f64::MAX, 0), 0.0);
        let mut renewed = 0;
        for (i, (t, m)) in readings_over(MockMode::MinMax, 2 * period + 5)
            .iter()
            .enumerate()
        {
            let labels: Vec<&str> = m.aux_values.iter().map(|a| a.label.as_ref()).collect();
            assert_eq!(labels, ["Max", "Average", "Min"]);
            assert!(m.aux_values.iter().all(|a| a.unit == m.unit));
            // The main reading is the live one, neither extreme.
            assert!(m.flags.auto_range && !m.flags.min && !m.flags.max);
            let v = main_number(m);
            sum += v;
            if v > max.0 {
                max = (v, *t as u32);
                renewed += 1;
            }
            if v < min.0 {
                min = (v, *t as u32);
            }
            let time = |label| aux(m, label).unwrap().elapsed_secs.unwrap();
            let at = |(v, secs)| (v, Elapsed::At(secs));
            assert_eq!((number(m, "Max"), time("Max")), at(max), "t={t}");
            assert_eq!((number(m, "Min"), time("Min")), at(min), "t={t}");
            assert_close(number(m, "Average"), sum / (i + 1) as f64, 1e-4, "Average");
            assert_eq!(time("Average"), Elapsed::Over(*t as u32));
        }
        assert!(max.0 > 7.0 && min.0 < 3.0, "{max:?} {min:?}");
        assert!(renewed > 10, "Max was only set {renewed} times");
    }

    /// What `autorange` shows over its first `secs` seconds, a reading every
    /// `step_ms`: the time, then value and unit of the main reading and of
    /// each sub-value, in the frame's order.
    fn autorange_over(secs: u64, step_ms: u64) -> Vec<(f64, [(f64, String); 4])> {
        let clock = Clock::manual();
        let mut proto = MockProtocol::with_mode(MockMode::AutoRange).with_clock(clock.clone());
        (0..=secs * 1000 / step_ms)
            .map(|i| {
                let m = proto.request_measurement(&NullTransport).unwrap();
                clock.advance(Duration::from_millis(step_ms));
                assert_eq!(m.mode, "AC V");
                let labels: Vec<&str> = m.aux_values.iter().map(|a| a.label.as_ref()).collect();
                assert_eq!(labels, ["Current", "Frequency", "Max"]);
                let mains = (&m.value, m.display_raw.as_deref(), m.unit.as_ref());
                let row = |i: usize| {
                    let a = &m.aux_values[i];
                    (&a.value, a.display_raw.as_deref(), a.unit.as_ref())
                };
                let shown = [mains, row(0), row(1), row(2)].map(|(value, digits, unit)| {
                    let digits = digits.unwrap();
                    assert_eq!(digits.len(), 5, "{digits} is not four digits and a point");
                    let v = digits.parse().unwrap();
                    assert!(matches!(value, MeasuredValue::Normal(n) if *n == v));
                    (v, unit.to_string())
                });
                ((i * step_ms) as f64 / 1000.0, shown)
            })
            .collect()
    }

    /// Each unit of `autorange` changes on its own on the way up and back
    /// down; then Current's and after it the main reading's flips every few
    /// readings; then all but Max's do, no two at one reading.
    #[test]
    fn autorange_units_change_at_different_points() {
        const MAIN: usize = 0;
        const CURRENT: usize = 1;
        const FREQUENCY: usize = 2;
        const MAX: usize = 3;
        let readings = autorange_over(59, 100);
        assert_eq!(
            readings[0].1.clone().map(|(_, unit)| unit),
            ["mV", "\u{00B5}A", "Hz", "mV"]
        );
        let mut changes = Vec::new();
        for pair in readings.windows(2) {
            let ((_, before), (t, now)) = (&pair[0], &pair[1]);
            changes.extend((0..4).filter(|&i| before[i].1 != now[i].1).map(|i| (*t, i)));
        }
        let during = |from: f64, to: f64| -> (Vec<usize>, Vec<f64>) {
            let part: Vec<_> = changes
                .iter()
                .filter(|c| (from..to).contains(&c.0))
                .collect();
            let gaps = part.windows(2).map(|w| w[1].0 - w[0].0).collect();
            (part.iter().map(|c| c.1).collect(), gaps)
        };

        let (which, gaps) = during(0.0, 32.0);
        let up = [CURRENT, MAX, MAIN, FREQUENCY];
        assert_eq!(which, [&up[..], &[MAIN, CURRENT, FREQUENCY]].concat());
        assert!(gaps.iter().all(|gap| *gap > 2.0), "{gaps:?}");

        for (from, to, hovering) in [(32.0, 40.0, CURRENT), (40.0, 49.0, MAIN)] {
            let (which, gaps) = during(from, to);
            assert!(which.len() > 10, "{which:?}");
            assert!(which.iter().all(|i| *i == hovering), "{which:?}");
            assert!(gaps.iter().all(|gap| (0.15..1.0).contains(gap)), "{gaps:?}");
        }

        let (which, gaps) = during(49.0, 60.0);
        for i in [MAIN, CURRENT, FREQUENCY] {
            assert!(which.iter().filter(|w| **w == i).count() >= 4, "{which:?}");
        }
        assert!(!which.contains(&MAX), "{which:?}");
        assert!(gaps.iter().all(|gap| *gap > 0.15), "{gaps:?}");
    }

    /// A change of unit moves no value: in base units each reads on from the
    /// reading before. Max is the exception where a period starts, and never
    /// falls within one.
    #[test]
    fn autorange_values_are_continuous_across_a_change_of_unit() {
        let (mut last, mut max_alone_in_volts) = (None::<[f64; 4]>, false);
        for (t, shown) in autorange_over(121, 5) {
            let base = shown
                .clone()
                .map(|(value, unit)| value * crate::transform::si_prefix(&unit).1);
            let starts = t % 60.0 == 0.0;
            if let Some(last) = last {
                for (i, (a, b)) in last.into_iter().zip(base).enumerate() {
                    if i == 3 && starts {
                        assert!(b < a / 2.0, "t={t}: Max goes on from {a} to {b}");
                    } else {
                        assert!((b / a - 1.0).abs() < 0.02, "t={t}: {i} from {a} to {b}");
                    }
                }
                assert!(starts || base[3] >= last[3], "t={t}: Max fell");
            }
            assert!(base[3] > base[0], "t={t}: {shown:?}");
            let milliamps = (base[0] / 0.5).powi(2);
            assert!(
                (base[1] * 1000.0 / milliamps - 1.0).abs() < 2e-3,
                "t={t}: {shown:?}"
            );
            max_alone_in_volts |= shown[3].1 == "V" && shown[0].1 == "mV" && t > 20.0;
            last = Some(base);
        }
        assert!(max_alone_in_volts);
    }

    #[test]
    fn autoranged_neighbours_meet_at_the_full_count() {
        for (value, unit, digits) in [
            (999.94, 0, "999.9"),
            (999.96, 1, "1.000"),
            (1000.0, 1, "1.000"),
            (-1000.0, 1, "-1.000"),
            (-300.0, 0, "-300.0"),
        ] {
            let reading = scenarios::autoranged(value);
            assert_eq!(reading.unit, unit, "{value}");
            let (_, shown) = MockProtocol::shown(reading.value, reading.decimals);
            assert_eq!(shown.as_deref(), Some(digits), "{value}");
        }
    }

    /// REL's baseline is the reading it was taken at, whatever unit that was
    /// in and the difference is.
    #[test]
    fn rel_outlasts_a_change_of_unit() {
        let clock = Clock::manual();
        let mut proto = MockProtocol::with_mode(MockMode::AutoRange).with_clock(clock.clone());
        proto.send_command(&NullTransport, cmd::REL).unwrap();
        clock.advance(Duration::from_secs(15));
        let m = proto.request_measurement(&NullTransport).unwrap();
        // 300 mV at the start, 1.7 V at the top of the sweep.
        assert_eq!((m.display_raw.as_deref(), &*m.unit), (Some("1.400"), "V"));
    }

    /// Every unit a sub-value can name is one its table lists.
    #[test]
    fn every_scenarios_units_are_listed() {
        for &mode in MockMode::ALL {
            let secs = mode.scenario().duration_secs.ceil() as u64;
            for (_, m) in readings_over(mode, secs) {
                crate::protocol::assert_units_walked(&m);
            }
        }
    }

    #[test]
    fn test_open_mock() {
        let mut dmm = open_mock().unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(!m.mode.is_empty());
    }

    #[test]
    fn test_display_raw_format() {
        let mut dmm = open_mock().unwrap();
        let m = dmm.request_measurement().unwrap();
        // DC V scenario should have a display_raw
        let display = m.display_raw.as_ref().unwrap();
        assert_eq!(display.len(), 7, "display_raw should be 7 chars");
    }

    #[test]
    fn test_overload_display() {
        let display = MockProtocol::format_display(&MeasuredValue::Overload);
        assert_eq!(display, Some("    OL ".to_string()));
    }

    #[test]
    fn test_ncv_no_display() {
        let display = MockProtocol::format_display(&MeasuredValue::NcvLevel(3));
        assert!(display.is_none());
    }

    #[test]
    fn test_minmax_flags_cycle() {
        let mut dmm = open_mock().unwrap();

        // First press → MAX only (matching real device)
        dmm.send_command("minmax").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.max, "first press should show MAX");
        assert!(!m.flags.min, "first press should NOT show MIN");
        assert!(
            !m.flags.auto_range,
            "auto_range should be off during MIN/MAX"
        );

        // Second press → MIN only
        dmm.send_command("minmax").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(!m.flags.max, "second press should NOT show MAX");
        assert!(m.flags.min, "second press should show MIN");

        // Third press → back to MAX
        dmm.send_command("minmax").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.max, "third press should show MAX again");
        assert!(!m.flags.min, "third press should NOT show MIN");

        // Exit → both off, auto_range restored
        dmm.send_command("exit_minmax").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(!m.flags.min);
        assert!(!m.flags.max);
        assert!(
            m.flags.auto_range,
            "auto_range should be restored after exit"
        );
    }

    #[test]
    fn test_minmax_reports_stored_values() {
        // Drive the protocol directly so we can move session time between
        // reads, giving the MIN/MAX tracker actual variation to follow.
        let clock = Clock::manual();
        let mut proto = MockProtocol::with_mode(MockMode::DcV).with_clock(clock.clone());
        let transport = NullTransport;

        // Advance the waveform a few times before enabling MIN/MAX so the
        // initial stored values are non-zero.
        for _ in 0..5 {
            clock.advance(Duration::from_millis(100));
            let _ = proto.request_measurement(&transport).unwrap();
        }

        proto.send_command(&transport, "minmax").unwrap();
        let mut max_values = Vec::new();
        for _ in 0..10 {
            clock.advance(Duration::from_millis(100));
            let m = proto.request_measurement(&transport).unwrap();
            if let MeasuredValue::Normal(v) = &m.value {
                max_values.push(*v);
            }
        }

        // In MAX state, the reported value is the running maximum —
        // non-decreasing regardless of the underlying waveform.
        for window in max_values.windows(2) {
            assert!(
                window[1] >= window[0] - 1e-10,
                "MAX value should be non-decreasing: {} then {}",
                window[0],
                window[1]
            );
        }

        proto.send_command(&transport, "minmax").unwrap();
        let mut min_values = Vec::new();
        for _ in 0..10 {
            clock.advance(Duration::from_millis(100));
            let m = proto.request_measurement(&transport).unwrap();
            if let MeasuredValue::Normal(v) = &m.value {
                min_values.push(*v);
            }
        }

        // In MIN state, the reported value is the running minimum —
        // non-increasing regardless of the underlying waveform.
        for window in min_values.windows(2) {
            assert!(
                window[1] <= window[0] + 1e-10,
                "MIN value should be non-increasing: {} then {}",
                window[0],
                window[1]
            );
        }

        proto.send_command(&transport, "exit_minmax").unwrap();
    }

    #[test]
    fn test_with_mode_pins_scenario() {
        let clock = Clock::manual();
        let mut proto = MockProtocol::with_mode(MockMode::Hz).with_clock(clock.clone());
        let transport = NullTransport;
        let m1 = proto.request_measurement(&transport).unwrap();
        assert_eq!(m1.mode, "Hz");
        // Run several times past the scenario duration — auto_cycle is off so
        // we should stay in Hz no matter how much time passes.
        for _ in 0..5 {
            clock.advance(Duration::from_secs(30));
            let _ = proto.request_measurement(&transport).unwrap();
        }
        let m2 = proto.request_measurement(&transport).unwrap();
        assert_eq!(m2.mode, "Hz");
    }

    #[test]
    fn test_with_mode_select_still_advances() {
        let mut dmm = open_mock_mode(MockMode::DcV).unwrap();
        let m1 = dmm.request_measurement().unwrap();
        assert_eq!(m1.mode, "DC V");
        // Manual select should still advance
        dmm.send_command("select").unwrap();
        let m2 = dmm.request_measurement().unwrap();
        assert_eq!(m2.mode, "AC V");
    }

    #[test]
    fn test_mock_mode_from_str() {
        assert_eq!("dcv".parse::<MockMode>().unwrap(), MockMode::DcV);
        assert_eq!("ohm-ol".parse::<MockMode>().unwrap(), MockMode::OhmOl);
        assert_eq!("temp".parse::<MockMode>().unwrap(), MockMode::Temp);
        assert_eq!("ncv".parse::<MockMode>().unwrap(), MockMode::Ncv);
        assert_eq!("acv-hz".parse::<MockMode>().unwrap(), MockMode::AcVHz);
        assert_eq!("acv_hz".parse::<MockMode>().unwrap(), MockMode::AcVHz);
        assert_eq!("acvhz".parse::<MockMode>().unwrap(), MockMode::AcVHz);
        assert_eq!("temp2".parse::<MockMode>().unwrap(), MockMode::TempDual);
        assert_eq!("temp-dual".parse::<MockMode>().unwrap(), MockMode::TempDual);
        assert_eq!("temp_dual".parse::<MockMode>().unwrap(), MockMode::TempDual);
        assert_eq!("temp-diff".parse::<MockMode>().unwrap(), MockMode::TempDiff);
        assert_eq!("temp_diff".parse::<MockMode>().unwrap(), MockMode::TempDiff);
        assert_eq!(
            "temp-diff-rev".parse::<MockMode>().unwrap(),
            MockMode::TempDiffRev
        );
        assert_eq!(
            "temp_diff_rev".parse::<MockMode>().unwrap(),
            MockMode::TempDiffRev
        );
        assert_eq!("noise".parse::<MockMode>().unwrap(), MockMode::Noise);
        assert_eq!("noisy".parse::<MockMode>().unwrap(), MockMode::Noise);
        assert_eq!("spikes".parse::<MockMode>().unwrap(), MockMode::Noise);
        assert_eq!("power".parse::<MockMode>().unwrap(), MockMode::Power);
        assert_eq!("minmax".parse::<MockMode>().unwrap(), MockMode::MinMax);
        assert_eq!("min-max".parse::<MockMode>().unwrap(), MockMode::MinMax);
        assert!("invalid".parse::<MockMode>().is_err());
    }

    /// A mode no scenario has is named as the UT61E+ names one its table
    /// lacks.
    #[test]
    fn a_mode_the_mock_lacks_is_named_as_the_ut61e_plus_names_it() {
        let mock = MockProtocol::new();
        for mode in [0x7F, 0x0105] {
            assert!(SCENARIOS.iter().all(|s| s.mode_raw != mode));
            assert_eq!(
                mock.mode_label(mode),
                crate::protocol::unknown_byte_mode(mode)
            );
        }
    }

    #[test]
    fn test_mock_mode_label_roundtrip() {
        for mode in MockMode::ALL {
            let label = mode.label();
            let parsed: MockMode = label.parse().unwrap();
            assert_eq!(*mode, parsed);
        }
    }

    #[test]
    fn test_open_mock_mode_all_modes() {
        for mode in MockMode::ALL {
            let mut dmm = open_mock_mode(*mode).unwrap();
            let m = dmm.request_measurement().unwrap();
            assert!(
                !m.mode.is_empty(),
                "mode {:?} produced empty mode string",
                mode
            );
        }
    }

    #[test]
    fn test_peak_ignored_on_dc_mode() {
        // Real device silently ignores Peak on DC modes (spec §2.7).
        let mut dmm = open_mock().unwrap(); // starts on DC V
        dmm.send_command("peak").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(!m.flags.peak_max && !m.flags.peak_min);
    }

    #[test]
    fn test_peak_and_minmax_mutually_exclusive() {
        let mut dmm = open_mock().unwrap();
        dmm.send_command("select").unwrap(); // DC V → AC V
        dmm.send_command("minmax").unwrap();
        dmm.send_command("peak").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.peak_max, "peak engaged");
        assert!(
            !m.flags.min && !m.flags.max,
            "minmax must end when peak starts"
        );
        dmm.send_command("minmax").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.max, "minmax engaged");
        assert!(
            !m.flags.peak_max && !m.flags.peak_min,
            "peak must end when minmax starts"
        );
    }

    #[test]
    fn test_peak_flags_cycle() {
        let mut dmm = open_mock().unwrap();
        dmm.send_command("select").unwrap(); // move off DC V (peak ignored there)

        // First press → P-MAX only (matching real device)
        dmm.send_command("peak").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.peak_max, "first press should show P-MAX");
        assert!(!m.flags.peak_min, "first press should NOT show P-MIN");

        // Second press → P-MIN only
        dmm.send_command("peak").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(!m.flags.peak_max, "second press should NOT show P-MAX");
        assert!(m.flags.peak_min, "second press should show P-MIN");

        // Third press → back to P-MAX
        dmm.send_command("peak").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(m.flags.peak_max, "third press should show P-MAX again");
        assert!(!m.flags.peak_min, "third press should NOT show P-MIN");

        // Exit → both off
        dmm.send_command("exit_peak").unwrap();
        let m = dmm.request_measurement().unwrap();
        assert!(!m.flags.peak_min);
        assert!(!m.flags.peak_max);
    }

    /// A reading is what the display shows, in steps of its last digit, as
    /// a meter sends it: never the waveform's value behind the digits.
    #[test]
    fn readings_carry_only_the_digits_shown() {
        let mut dmm = open_mock_mode(MockMode::AcVHz).unwrap();
        for _ in 0..5 {
            let m = dmm.request_measurement().unwrap();
            let shown: f64 = m.display_raw.as_deref().unwrap().trim().parse().unwrap();
            assert!(
                matches!(m.value, MeasuredValue::Normal(v) if v == shown),
                "{shown}"
            );
            for a in &m.aux_values {
                let shown: f64 = a.display_raw.as_deref().unwrap().trim().parse().unwrap();
                let as_shown = matches!(a.value, MeasuredValue::Normal(v) if v == shown);
                assert!(as_shown, "{}: {shown}", a.label);
            }
        }
    }

    #[test]
    fn acv_hz_emits_frequency_and_period_sub_values() {
        let mut dmm = open_mock_mode(MockMode::AcVHz).unwrap();
        let m = dmm.request_measurement().unwrap();
        // Named for its sub-displays, so it doesn't read as the plain AC V
        // scenario it shares a mode group with.
        assert_eq!(m.mode, "AC V Hz");
        assert_eq!(m.unit, "V");
        assert_eq!(m.aux_values.len(), 2);
        assert_eq!(m.aux_values[0].label, "Frequency");
        assert_eq!(m.aux_values[0].unit, "Hz");
        assert_eq!(m.aux_values[1].label, "Period");
        assert_eq!(m.aux_values[1].unit, "ms");
        for a in &m.aux_values {
            assert!(
                a.display_raw.is_some(),
                "{}: sub-values need display digits",
                a.label
            );
        }
        // Period must be the reciprocal of the frequency it sits next to, to
        // the last digit each display shows.
        let (hz, ms) = match (&m.aux_values[0].value, &m.aux_values[1].value) {
            (MeasuredValue::Normal(hz), MeasuredValue::Normal(ms)) => (*hz, *ms),
            other => panic!("expected Normal sub-values, got {other:?}"),
        };
        assert!(
            (ms - 1000.0 / hz).abs() < 1e-3,
            "period {ms} ms should be 1000/{hz}"
        );
    }

    #[test]
    fn temp_dual_emits_a_second_thermocouple() {
        let mut dmm = open_mock_mode(MockMode::TempDual).unwrap();
        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "Temp \u{00B0}C T1 (T2)");
        assert_eq!(m.unit, "\u{00B0}C");
        assert_eq!(m.main_label, Some(MainLabel::T1));
        assert_eq!(m.aux_values.len(), 1);
        assert_eq!(m.aux_values[0].label, "T2");
        assert_eq!(m.aux_values[0].unit, "\u{00B0}C");
        assert!(m.aux_values[0].display_raw.is_some());

        // T2 has its own shape, so it must actually leave T1 somewhere over a
        // period — while staying in the same band, so one Y axis holds both.
        let duration = scenario_duration(MockMode::TempDual);
        const SAMPLES: usize = 16;
        let mut differed = false;
        for i in 0..SAMPLES {
            let t = i as f64 / SAMPLES as f64 * duration;
            let (t1, t2) = match (temp_value(t, duration), temp2_value(t, duration)) {
                (MeasuredValue::Normal(t1), MeasuredValue::Normal(t2)) => (t1, t2),
                other => panic!("expected Normal values, got {other:?}"),
            };
            assert!(
                (20.0..=30.0).contains(&t2),
                "T2 {t2} at t={t} left T1's 20-30 °C band"
            );
            differed |= (t1 - t2).abs() > 0.1;
        }
        assert!(differed, "T2 never departs from T1");
    }

    /// The arithmetic arrangements must show the real difference of the two
    /// probes `temp2` displays — a separate waveform would read as a
    /// contradiction when switching between the modes — and the reversed
    /// arrangement must be its negation. Both carry T1 and T2 beside the
    /// difference, as a real UT181A does (issue #5, 2026-09-27).
    #[test]
    fn temperature_differentials_are_opposite_and_carry_both_probes() {
        let labels = |m: &Measurement| -> Vec<String> {
            m.aux_values.iter().map(|a| a.label.to_string()).collect()
        };
        let mut dmm = open_mock_mode(MockMode::TempDiff).unwrap();
        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "Temp \u{00B0}C T1-T2");
        assert_eq!(m.unit, "\u{00B0}C");
        assert_eq!(labels(&m), ["T1", "T2"]);
        assert_eq!(m.main_label, None, "a difference is neither probe");

        let mut dmm = open_mock_mode(MockMode::TempDiffRev).unwrap();
        let m = dmm.request_measurement().unwrap();
        assert_eq!(m.mode, "Temp \u{00B0}C T2-T1");
        assert_eq!(labels(&m), ["T1", "T2"]);
        assert_eq!(m.main_label, None, "a difference is neither probe");

        // Sharing the dual scenario's clock is what lets the four readings
        // agree: the same elapsed time must mean the same T1 and T2 in all of
        // them.
        let duration = scenario_duration(MockMode::TempDiff);
        assert_eq!(duration, scenario_duration(MockMode::TempDual));
        assert_eq!(duration, scenario_duration(MockMode::TempDiffRev));

        const SAMPLES: usize = 16;
        let mut swing: f64 = 0.0;
        for i in 0..SAMPLES {
            let t = i as f64 / SAMPLES as f64 * duration;
            let (t1, t2) = match (temp_value(t, duration), temp2_value(t, duration)) {
                (MeasuredValue::Normal(t1), MeasuredValue::Normal(t2)) => (t1, t2),
                other => panic!("expected Normal probe values, got {other:?}"),
            };
            match (
                temp_diff_value(t, duration),
                temp_diff_rev_value(t, duration),
            ) {
                (MeasuredValue::Normal(fwd), MeasuredValue::Normal(rev)) => {
                    assert!(
                        (fwd - (t1 - t2)).abs() < 1e-9,
                        "T1-T2 read {fwd} but the probes say {t1} - {t2} at t={t}"
                    );
                    assert!(
                        (rev - (t2 - t1)).abs() < 1e-9,
                        "T2-T1 read {rev} but the probes say {t2} - {t1} at t={t}"
                    );
                    swing = swing.max(fwd.abs());
                }
                other => panic!("expected Normal values, got {other:?}"),
            }
        }
        // The probes are shaped to cross, so the difference has to move — a
        // constant zero would satisfy every assertion above.
        assert!(swing > 1.0, "the differential never left {swing} °C");
    }

    #[test]
    fn hold_freezes_sub_values_with_the_main_value() {
        let clock = Clock::manual();
        let mut proto = MockProtocol::with_mode(MockMode::AcVHz).with_clock(clock.clone());
        let transport = NullTransport;
        let _ = proto.request_measurement(&transport).unwrap();
        proto.send_command(&transport, "hold").unwrap();
        let held1 = proto.request_measurement(&transport).unwrap();
        // Advance the waveform on the session clock, as the other time-travel
        // tests do — well short of the 10 s scenario duration.
        clock.advance(Duration::from_secs(2));
        let held2 = proto.request_measurement(&transport).unwrap();
        assert!(held2.flags.hold);
        assert_eq!(held1.aux_values.len(), 2);
        for (a, b) in held1.aux_values.iter().zip(&held2.aux_values) {
            assert_eq!(a.label, b.label);
            assert_eq!(a.value_str(), b.value_str(), "{} moved while held", a.label);
        }

        // Release: the same 2 s shift must move the sub-values again,
        // otherwise the assertions above would pass on a frozen waveform.
        proto.send_command(&transport, "hold").unwrap();
        let live1 = proto.request_measurement(&transport).unwrap();
        clock.advance(Duration::from_secs(2));
        let live2 = proto.request_measurement(&transport).unwrap();
        assert!(!live2.flags.hold);
        assert_ne!(
            live1.aux_values[0].value_str(),
            live2.aux_values[0].value_str()
        );
    }

    #[test]
    fn single_display_scenarios_have_no_sub_values() {
        for mode in MockMode::ALL {
            if matches!(
                mode,
                MockMode::AcVHz
                    | MockMode::TempDual
                    | MockMode::TempDiff
                    | MockMode::TempDiffRev
                    | MockMode::Power
                    | MockMode::MinMax
                    | MockMode::AutoRange
            ) {
                continue;
            }
            let mut dmm = open_mock_mode(*mode).unwrap();
            let m = dmm.request_measurement().unwrap();
            assert!(
                m.aux_values.is_empty(),
                "{mode:?} should not emit sub-values"
            );
        }
    }

    #[test]
    fn test_commands_match_profile() {
        // Every command the mock lists must be accepted by send_command,
        // and every accepted command should be listed.
        let mut proto = MockProtocol::new();
        let transport = NullTransport;
        for &cmd in UT61EPLUS_COMMANDS {
            assert!(
                proto.send_command(&transport, cmd).is_ok(),
                "the mock lists '{cmd}' but send_command rejects it"
            );
        }
        // Verify unlisted commands are rejected
        assert!(proto.send_command(&transport, "nonexistent").is_err());
    }

    /// Every group member must offer the whole group, with exactly one entry
    /// flagged as the live one.
    #[test]
    fn mode_choices_cover_the_live_scenario_group() {
        let transport = NullTransport;
        for group in MOCK_MODE_GROUPS {
            for mode in group {
                let mut proto = MockProtocol::with_mode(*mode);
                let m = proto.request_measurement(&transport).unwrap();
                let choices = proto.choices(Setting::Mode, &m);
                assert_eq!(choices.len(), group.len(), "{mode:?}");

                let current: Vec<&Choice> = choices.iter().filter(|c| c.current).collect();
                assert_eq!(current.len(), 1, "{mode:?} flagged {current:?} as current");
                assert_eq!(current[0].id, mode.choice_id());

                let ids: Vec<u16> = choices.iter().map(|c| c.id).collect();
                let expected: Vec<u16> = group.iter().map(|m| m.choice_id()).collect();
                assert_eq!(ids, expected, "{mode:?}");

                // The GUI shows these as popup entries, so two choices that
                // read the same are indistinguishable to the user.
                let labels: Vec<&str> = choices.iter().map(|c| c.label.as_ref()).collect();
                let mut unique = labels.clone();
                unique.sort_unstable();
                unique.dedup();
                assert_eq!(
                    unique.len(),
                    labels.len(),
                    "{mode:?} offers duplicate labels: {labels:?}"
                );
            }
        }
    }

    /// Labels use the same vocabulary as `Measurement::mode`, so a consumer
    /// can put a choice and the live reading's mode side by side.
    #[test]
    fn mode_choice_labels_match_the_measurement_mode() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::AcV);
        let m = proto.request_measurement(&transport).unwrap();
        for choice in proto.choices(Setting::Mode, &m) {
            let mut other = MockProtocol::with_mode(MockMode::ALL[choice.id as usize]);
            let reading = other.request_measurement(&transport).unwrap();
            assert_eq!(choice.label, reading.mode);
        }
    }

    /// Scenarios outside a group report nothing, which is how a consumer
    /// learns the control doesn't apply.
    #[test]
    fn ungrouped_scenarios_offer_no_mode_choices() {
        let transport = NullTransport;
        for mode in MockMode::ALL {
            if MOCK_MODE_GROUPS.iter().any(|g| g.contains(mode)) {
                continue;
            }
            let mut proto = MockProtocol::with_mode(*mode);
            let m = proto.request_measurement(&transport).unwrap();
            assert!(proto.choices(Setting::Mode, &m).is_empty(), "{mode:?}");
        }
    }

    #[test]
    fn select_mode_switches_the_live_scenario() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::Temp);
        let id = MockMode::TempDual.choice_id();
        proto.select(&transport, Setting::Mode, id).unwrap();
        assert_eq!(proto.current_mode(), MockMode::TempDual);
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(m.aux_values.len(), 1, "temp2 emits its second probe");
    }

    /// Selecting a mode on an auto-cycling mock moves it there and lets the
    /// cycle continue, rather than pinning the scenario.
    #[test]
    fn select_mode_keeps_an_auto_cycling_mock_cycling() {
        let transport = NullTransport;
        let clock = Clock::manual();
        let mut proto = MockProtocol::new().with_clock(clock.clone());
        proto
            .select(&transport, Setting::Mode, MockMode::AcVHz.choice_id())
            .unwrap();
        assert_eq!(proto.current_mode(), MockMode::AcVHz);
        // Run the scenario past its duration: the cycle must advance.
        clock.advance(Duration::from_secs(60));
        proto.request_measurement(&transport).unwrap();
        assert_ne!(proto.current_mode(), MockMode::AcVHz);
    }

    /// The UT61E+ under HOLD (ut61-family spec §6.3): Hz/% and REL are
    /// dropped, SELECT lands and releases HOLD.
    #[test]
    fn hold_drops_select2_and_rel_but_not_select() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::AcV);
        proto.send_command(&transport, "hold").unwrap();
        proto.send_command(&transport, "select2").unwrap();
        proto.send_command(&transport, "rel").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(proto.current_mode(), MockMode::AcV);
        assert!(m.flags.hold && !m.flags.rel);

        proto.send_command(&transport, "select").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_ne!(proto.current_mode(), MockMode::AcV);
        assert!(!m.flags.hold);
    }

    #[test]
    fn range_and_auto_release_hold() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        proto.send_command(&transport, "hold").unwrap();
        proto.send_command(&transport, "range").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert!(!m.flags.hold && !m.flags.auto_range);

        proto.send_command(&transport, "hold").unwrap();
        proto.send_command(&transport, "auto").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert!(!m.flags.hold && m.flags.auto_range);
    }

    /// A mode or range picked from the list ends with HOLD off, as it does
    /// on the meter.
    #[test]
    fn a_switch_under_hold_leaves_hold_off() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::AcV);
        proto.send_command(&transport, "hold").unwrap();
        proto.select(&transport, Setting::Range, 2).unwrap();
        assert!(!proto.request_measurement(&transport).unwrap().flags.hold);

        proto.send_command(&transport, "hold").unwrap();
        let id = MockMode::AcVHz.choice_id();
        proto.select(&transport, Setting::Mode, id).unwrap();
        assert_eq!(proto.current_mode(), MockMode::AcVHz);
        assert!(!proto.request_measurement(&transport).unwrap().flags.hold);
    }

    // --- Flag-backed settings ----------------------------------------------

    #[test]
    fn every_flag_setting_round_trips() {
        let transport = NullTransport;
        // AC V: the one scenario where all four settings do something.
        let mut proto = MockProtocol::with_mode(MockMode::AcV);
        for (setting, states) in [
            (Setting::Hold, &[1u16, 0][..]),
            (Setting::Rel, &[1, 0][..]),
            (Setting::MinMax, &[1, 2, 1, 0][..]),
            (Setting::Peak, &[1, 2, 1, 0][..]),
        ] {
            for &id in states {
                proto.select(&transport, setting, id).expect("switched");
                let m = proto.request_measurement(&transport).unwrap();
                let live: Vec<u16> = proto
                    .choices(setting, &m)
                    .iter()
                    .filter(|c| c.current)
                    .map(|c| c.id)
                    .collect();
                assert_eq!(live, vec![id], "{setting} -> {id}");
            }
        }
    }

    #[test]
    fn flag_choices_are_named_like_the_badges() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::AcV);
        let m = proto.request_measurement(&transport).unwrap();
        let labels = |setting| -> Vec<String> {
            proto
                .choices(setting, &m)
                .iter()
                .map(|c| c.label.to_string())
                .collect()
        };
        assert_eq!(labels(Setting::Hold), vec!["off", "on"]);
        assert_eq!(labels(Setting::MinMax), vec!["off", "MAX", "MIN"]);
        assert_eq!(labels(Setting::Peak), vec!["off", "P-MAX", "P-MIN"]);
    }

    /// The mock stands in for a UT61E+, which ignores Peak on DC.
    #[test]
    fn peak_is_not_offered_where_the_meter_ignores_it() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        let m = proto.request_measurement(&transport).unwrap();
        assert!(proto.choices(Setting::Peak, &m).is_empty());
        assert!(proto.select(&transport, Setting::Peak, 1).is_err());
        // The other three are still offered.
        assert_eq!(proto.choices(Setting::MinMax, &m).len(), 3);
    }

    #[test]
    fn selecting_peak_ends_minmax_and_the_other_way_round() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::AcV);
        proto.select(&transport, Setting::MinMax, 2).unwrap();
        proto.select(&transport, Setting::Peak, 1).unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert!(m.flags.peak_max);
        assert!(
            !m.flags.min && !m.flags.max,
            "MIN/MAX ends when peak starts"
        );

        proto.select(&transport, Setting::MinMax, 1).unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert!(m.flags.max);
        assert!(
            !m.flags.peak_max && !m.flags.peak_min,
            "peak ends when MIN/MAX starts"
        );
    }

    /// Selecting MIN/MAX locks the range, as the meter does while recording.
    #[test]
    fn minmax_selected_by_name_still_locks_the_range() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        proto.select(&transport, Setting::MinMax, 1).unwrap();
        let err = proto.select(&transport, Setting::Range, 2).unwrap_err();
        assert!(matches!(err, Error::CommandRejected(_)), "{err}");
        proto.select(&transport, Setting::MinMax, 0).unwrap();
        proto.select(&transport, Setting::Range, 2).expect("free");
    }

    // --- Range selection ---------------------------------------------------

    /// A manual rung relabels the range only: the value and its unit stay the
    /// scenario's, since swapping the unit alone would move the reading a
    /// decade. Resistance, because its rungs cross Ω/kΩ/MΩ — Hz used to stand
    /// here, but RANGE is dead in Hz on the real meter and the mock follows.
    #[test]
    fn a_manual_rung_keeps_the_scenarios_value_and_unit() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::Ohm);
        let before = proto.request_measurement(&transport).unwrap();
        // Rung 5 is 2.2MΩ, two decades off the scenario's own kΩ reading.
        proto.select(&transport, Setting::Range, 5).unwrap();
        let after = proto.request_measurement(&transport).unwrap();
        assert_eq!(after.unit, before.unit);
        assert_ne!(after.range_label, before.range_label, "the rung shows");
        assert!(!after.flags.auto_range);
    }

    #[test]
    fn range_choices_are_auto_plus_the_modes_ladder() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        let m = proto.request_measurement(&transport).unwrap();
        let choices = proto.choices(Setting::Range, &m);
        let listed: Vec<(u16, &str)> = choices.iter().map(|c| (c.id, c.label.as_ref())).collect();
        assert_eq!(
            listed,
            vec![
                (0, "Auto"),
                (1, "2.2V"),
                (2, "22V"),
                (3, "220V"),
                (4, "1000V")
            ]
        );
        assert_eq!(
            choices
                .iter()
                .filter(|c| c.current)
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            vec![0],
            "the mock starts auto-ranging"
        );
    }

    /// Temperature and NCV have no ladder on the UT61E+ the mock stands in
    /// for, so it offers no range there either.
    #[test]
    fn a_scenario_without_a_ladder_offers_no_ranges() {
        let transport = NullTransport;
        for mode in [MockMode::Temp, MockMode::Ncv] {
            let mut proto = MockProtocol::with_mode(mode);
            let m = proto.request_measurement(&transport).unwrap();
            assert!(proto.choices(Setting::Range, &m).is_empty(), "{mode:?}");
        }
    }

    #[test]
    fn selecting_a_range_reports_it_and_auto_comes_back() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        proto.select(&transport, Setting::Range, 4).unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(m.range_label, "1000V");
        assert_eq!(m.range_raw, 3);
        assert!(!m.flags.auto_range);
        let current: Vec<u16> = proto
            .choices(Setting::Range, &m)
            .into_iter()
            .filter(|c| c.current)
            .map(|c| c.id)
            .collect();
        assert_eq!(current, vec![4]);

        proto.select(&transport, Setting::Range, 0).unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert!(m.flags.auto_range);
        assert_eq!(m.range_label, "22V", "back to the scenario's own range");
    }

    /// The RANGE button and `select` drive the same state: a press engages
    /// manual ranging where auto had left the meter, then steps the ladder.
    #[test]
    fn the_range_command_and_select_agree() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        proto.send_command(&transport, "range").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert!(!m.flags.auto_range);
        assert_eq!(m.range_label, "22V", "manual at the rung auto had picked");

        proto.send_command(&transport, "range").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(m.range_label, "220V");

        proto.select(&transport, Setting::Range, 3).unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(m.range_label, "220V", "the same rung, chosen absolutely");

        proto.send_command(&transport, "auto").unwrap();
        assert!(
            proto
                .request_measurement(&transport)
                .unwrap()
                .flags
                .auto_range
        );
    }

    #[test]
    fn select_range_rejects_an_id_the_ladder_lacks() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        let err = proto.select(&transport, Setting::Range, 5).unwrap_err();
        assert!(
            matches!(err, Error::UnsupportedCommand(_)),
            "got {err:?}, want UnsupportedCommand"
        );
    }

    /// The meter locks the range while MIN/MAX records (verified
    /// 2026-03-21), so the mock refuses a range change there.
    #[test]
    fn minmax_locks_the_range() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::DcV);
        proto.send_command(&transport, "minmax").unwrap();
        let err = proto.select(&transport, Setting::Range, 2).unwrap_err();
        assert!(
            matches!(err, Error::CommandRejected(_)),
            "got {err:?}, want CommandRejected"
        );
        // The RANGE button is equally dead while MIN/MAX holds the range.
        proto.send_command(&transport, "range").unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(m.range_label, "22V");
        // The lock only answers for rungs that exist; an id off the ladder is
        // still an unknown id, as it is with MIN/MAX off.
        let err = proto.select(&transport, Setting::Range, 5).unwrap_err();
        assert!(
            matches!(err, Error::UnsupportedCommand(_)),
            "got {err:?}, want UnsupportedCommand"
        );

        proto.send_command(&transport, "exit_minmax").unwrap();
        proto.select(&transport, Setting::Range, 2).unwrap();
        let m = proto.request_measurement(&transport).unwrap();
        assert_eq!(m.range_label, "22V");
        assert!(!m.flags.auto_range);
    }

    #[test]
    fn select_mode_rejects_an_unknown_id() {
        let transport = NullTransport;
        let mut proto = MockProtocol::new();
        let err = proto
            .select(&transport, Setting::Mode, MockMode::ALL.len() as u16)
            .unwrap_err();
        assert!(
            matches!(err, Error::UnsupportedCommand(_)),
            "got {err:?}, want UnsupportedCommand"
        );
    }

    /// `from_choice_id` inverts `choice_id` for every mode, and gives nothing
    /// for an id past the table.
    #[test]
    fn choice_ids_round_trip() {
        for mode in MockMode::ALL {
            let id = mode.choice_id();
            assert_eq!(MockMode::from_choice_id(id), Some(*mode), "{mode:?}");
        }
        assert_eq!(MockMode::from_choice_id(MockMode::ALL.len() as u16), None);
    }

    /// Every scenario's readings, on each rung and in each flag state its
    /// choices offer, and the choices themselves, carry listed labels.
    #[test]
    fn every_scenarios_labels_are_listed() {
        let all = crate::text::listed();
        let transport = NullTransport;
        for &mode in MockMode::ALL {
            let mut proto = MockProtocol::with_mode(mode);
            let m = proto.request_measurement(&transport).unwrap();
            crate::text::assert_listed(all, &proto, &m, devices::MOCK.id);
            for setting in [
                Setting::Range,
                Setting::Hold,
                Setting::Rel,
                Setting::MinMax,
                Setting::Peak,
            ] {
                for choice in proto.choices(setting, &m) {
                    match proto.select(&transport, setting, choice.id) {
                        // Listed, as the UT61E+ lists REL in Ω, but refused
                        // over the OL on screen: nothing new to read.
                        Err(Error::CommandRejected(Rejected::DidNothing { .. }))
                            if mode == MockMode::OhmOl && setting == Setting::Rel =>
                        {
                            continue;
                        }
                        other => other.unwrap(),
                    }
                    let m = proto.request_measurement(&transport).unwrap();
                    crate::text::assert_listed(all, &proto, &m, devices::MOCK.id);
                }
                proto = MockProtocol::with_mode(mode);
            }
        }
    }

    /// The mock offers what the UT61E+ driver offers for the same reading,
    /// in every scenario: the flag rules are the driver's, not a copy.
    #[test]
    fn every_scenario_offers_what_the_ut61eplus_driver_does() {
        let transport = NullTransport;
        let driver = crate::protocol::ut61eplus::Ut61PlusProtocol::for_id("ut61eplus");
        for &mode in MockMode::ALL {
            let mut proto = MockProtocol::with_mode(mode);
            let m = proto.request_measurement(&transport).unwrap();
            for setting in Setting::ALL {
                if setting == Setting::Mode {
                    continue;
                }
                assert_eq!(
                    proto.choices(setting, &m),
                    driver.choices(setting, &m),
                    "{mode:?} {setting:?}"
                );
            }
        }
    }

    /// The flag a press would turn on, read off a reading.
    fn lit(m: &Measurement, command: &str) -> bool {
        let f = &m.flags;
        match command {
            cmd::HOLD => f.hold,
            cmd::REL => f.rel,
            cmd::MINMAX => f.min || f.max,
            cmd::PEAK => f.peak_max || f.peak_min,
            other => panic!("{other} is no flag"),
        }
    }

    /// A press lights its flag exactly where the UT61E+ driver offers it,
    /// in every scenario, except that REL is refused over OL as the meter
    /// refuses it.
    #[test]
    fn a_press_lights_its_flag_where_the_driver_offers_it() {
        let transport = NullTransport;
        let driver = crate::protocol::ut61eplus::Ut61PlusProtocol::for_id("ut61eplus");
        for &mode in MockMode::ALL {
            for (command, setting) in [
                (cmd::HOLD, Setting::Hold),
                (cmd::REL, Setting::Rel),
                (cmd::MINMAX, Setting::MinMax),
                (cmd::PEAK, Setting::Peak),
            ] {
                let mut proto = MockProtocol::with_mode(mode);
                let before = proto.request_measurement(&transport).unwrap();
                let offered = !driver.choices(setting, &before).is_empty();
                let over_ol = command == cmd::REL && mode == MockMode::OhmOl;
                proto.send_command(&transport, command).unwrap();
                let m = proto.request_measurement(&transport).unwrap();
                assert_eq!(lit(&m, command), offered && !over_ol, "{mode:?} {command}");
            }
        }
    }

    /// A flag lit before a switch into a mode that ignores its button still
    /// goes off at that button. The mock keeps REL across SELECT, which no
    /// capture has settled for the meter; the button is what this pins.
    #[test]
    fn a_flag_carried_into_a_dead_mode_still_turns_off() {
        let transport = NullTransport;
        let mut proto = MockProtocol::with_mode(MockMode::Capacitance);
        proto.send_command(&transport, cmd::REL).unwrap();
        proto.send_command(&transport, cmd::SELECT).unwrap();
        assert_eq!(proto.current_mode(), MockMode::Hz);
        assert!(proto.request_measurement(&transport).unwrap().flags.rel);
        proto.send_command(&transport, cmd::REL).unwrap();
        assert!(!proto.request_measurement(&transport).unwrap().flags.rel);
    }
}
