//! The opendm40 firmware on the Alientek DM40: SCPI over USBTMC and
//! Bluetooth LE (`docs/research/opendm40/reverse-engineered-protocol.md`, spec §1–§9). The
//! wire-level SCPI helpers are in the parent module.
//!
//! Every poll is one joined SCPI message, `*CLS;CONFigure?;UNIT:TEMPerature?;
//! VOLT:RANG:AUTO?;CURR:RANG:AUTO?;RES:RANG:AUTO?;CAP:RANG:AUTO?;
//! FREQ:RANG:AUTO?;CALC:AVER:STAT?;READ?;POW:VOLT:RANG?;POW:CURR:RANG?;
//! FETCh:BURDen?;FETCh:POWer:ALL?;POWer:COUPling?`. `CONFigure?` names the function and range,
//! `UNIT:TEMPerature?` the temperature unit, and `READ?` returns the next
//! reading in SI units. The auto-range queries for functions not selected
//! answer `1` (SCPI reference, "SENSe"), so the field matching the current
//! function gives its auto-range flag.
//!
//! A reading of `+9.9E37` is overload (`OL`) and `+9.91E37` is no value
//! (`----`) (spec §2). Those replies, and the burden query outside the
//! current functions, queue `-230,"Data stale"`; each poll starts with
//! `*CLS`, so the queue never fills with them. A set command drains the
//! queue before it, then reads one error entry to report a refused mode or
//! range (spec §6).

mod capture;
pub(crate) mod devices;
mod specs;

use crate::error::{Error, Result, Sent, Unsupported};
use crate::flags::StatusFlags;
use crate::measurement::{AuxValue, Elapsed, MeasuredValue, Measurement, NO_UNIT};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    AUTO_RANGE_ID, AUTO_RANGE_LABEL, CaptureStep, Choice, Delivery, DeviceFamily, DeviceProfile,
    Evidence, Fingerprint, MeterKey, MeterKeys, Protocol, Setting, Stability, command,
    unsupported_setting,
};
use crate::specs::{ModeSpecInfo, SpecInfo, SpecSheetTable};
use crate::transport::Transport;
use std::borrow::Cow;

use super::{Scpi, parse_idn, parse_number, split_fields};

/// The registry id, also the report hint's `--device` value.
pub(crate) const ID: &str = "opendm40";

/// A reading can wait for the input to settle after a function or range
/// change (up to about 3.9 s for AUTO coupling); the host budget is 5 s.
const SETTLE_TIMEOUT_MS: i32 = 5_000;
/// The poll's own budget: the manual gives up to 8 s for the first reading on
/// the 60 MΩ and 600 MΩ ranges after a switch. Only the poll gets it; other
/// queries keep the shorter budget so a dead meter still fails fast.
const POLL_TIMEOUT_MS: i32 = 9_000;

/// The joined poll's queries (spec §4), without the line ending. After the
/// reading come the power meter's present V and I rungs while it autoranges,
/// so its display unit and digits are known in auto too, the burden voltage
/// of the latest current reading, the power meter's thirteen values (spec
/// §10), its coupling and its At load state. Outside the power meter the
/// meter leaves the thirteen values out and queues `Settings conflict`,
/// which the next poll's `*CLS` clears. A macro, so the message below can splice the one literal.
macro_rules! poll_queries {
    () => {
        "CONF?;UNIT:TEMP?;VOLT:RANG:AUTO?;CURR:RANG:AUTO?;RES:RANG:AUTO?;CAP:RANG:AUTO?;FREQ:RANG:AUTO?;CALC:AVER:STAT?;READ?;POW:VOLT:RANG?;POW:CURR:RANG?;FETC:BURD?;FETC:POW:ALL?;POW:COUP?;POW:BURD:STAT?"
    };
}

/// What a recording stores as its `query`: the poll's queries.
const POLL_QUERY: &str = poll_queries!();

/// What goes on the wire per poll: the queries behind `*CLS`, in one message.
/// Clearing the queue first keeps the `Data stale` entries the burden query
/// queues outside the current functions from piling up. A message holds at
/// most 256 bytes (spec §2).
const POLL_MESSAGE: &str = concat!("*CLS;", poll_queries!());

/// The label of the burden-voltage sub-value, as the 121GW's is spelled.
const BURDEN: &str = "Burden voltage";

/// The commands the GUI's remote row and `dmm-cli command` offer.
const COMMANDS: &[&str] = &[
    command::MINMAX,
    command::EXIT_MINMAX,
    command::RANGE,
    command::AUTO,
    AHOLD,
    CLEAR_STATISTICS,
    ATLOAD_ON,
    ATLOAD_OFF,
];

/// AutoHold (spec §10): RUN held for a second on the meter. It captures a
/// reading that stays stable; the reading keeps running live meanwhile, so
/// it is not the meter's HOLD and lights no flag. `CALCulate:AHOLd?` says
/// only whether it is on.
const AHOLD: &str = "ahold";
static AHOLD_KEY: MeterKey = MeterKey {
    command: AHOLD,
    label: "AutoHold",
    in_words: true,
    hover: Some("Capture a stable reading; on the meter, RUN held for a second"),
    applies: |_| true,
};

/// The meter's context keys, as the remote row lists them.
static CONTEXT_KEYS: [MeterKey; 4] = [AHOLD_KEY, CLEAR_KEY, ATLOAD_ON_KEY, ATLOAD_OFF_KEY];

/// The power meter's At load (`POW:BURD:STAT`, spec §5): the compensation
/// subtracts the burden drop, so V and P are the load's (V − I·R, P − I²·R)
/// while the reply's DC parts stay the raw readings — the AC+DC parts lines
/// are therefore sent only with it off.
const ATLOAD_ON: &str = "atload_on";
const ATLOAD_OFF: &str = "atload_off";
static ATLOAD_ON_KEY: MeterKey = MeterKey {
    command: ATLOAD_ON,
    label: "At load on",
    in_words: true,
    hover: Some("Subtracts the burden drop: V and P become the load's (V − I·R, P − I²·R)"),
    applies: |m| m.mode_raw == Function::Power.id(),
};
static ATLOAD_OFF_KEY: MeterKey = MeterKey {
    command: ATLOAD_OFF,
    label: "At load off",
    in_words: true,
    hover: Some("Stops the burden compensation; the AC+DC parts lines need it off"),
    applies: |m| m.mode_raw == Function::Power.id(),
};

/// Restart the MIN/MAX/AVG statistics (spec §8).
const CLEAR_STATISTICS: &str = "stats_clear";
static CLEAR_KEY: MeterKey = MeterKey {
    command: CLEAR_STATISTICS,
    label: "Clear statistics",
    in_words: true,
    hover: Some("Restarts the meter's own MIN/MAX/AVG statistics, not the Statistics panel's"),
    applies: |_| true,
};

/// The mode-choice id of temperature in °F; °C uses the temperature
/// function's own id.
const TEMPERATURE_F_ID: u16 = 0x100;

/// The mode-choice ids of the power meter's AC and AC+DC couplings; DC uses
/// the power function's own id, as °C uses the temperature function's.
const POWER_AC_ID: u16 = 0x101;
const POWER_ACDC_ID: u16 = 0x102;

/// One measurement function of the meter, with its SCPI headers and labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Function {
    DcV,
    AcV,
    AcDcV,
    AutoV,
    DcA,
    AcA,
    AcDcA,
    AutoA,
    Resistance,
    Continuity,
    Diode,
    Capacitance,
    Frequency,
    Temperature,
    Power,
}

impl Function {
    /// Every function, in mode-choice order.
    pub(crate) const ALL: [Function; 15] = [
        Function::DcV,
        Function::AcV,
        Function::AcDcV,
        Function::AutoV,
        Function::DcA,
        Function::AcA,
        Function::AcDcA,
        Function::AutoA,
        Function::Resistance,
        Function::Continuity,
        Function::Diode,
        Function::Capacitance,
        Function::Frequency,
        Function::Temperature,
        Function::Power,
    ];

    /// The choice id and `mode_raw` value: 1-based, so 0 is no function.
    pub(crate) const fn id(self) -> u16 {
        self as u16 + 1
    }

    pub(crate) fn from_id(id: u16) -> Option<Function> {
        Self::ALL.get(usize::from(id.checked_sub(1)?)).copied()
    }

    /// The `CONFigure?` function token (SCPI reference, "Measurement").
    pub(crate) const fn scpi_word(self) -> &'static str {
        match self {
            Function::DcV => "VOLT",
            Function::AcV => "VOLT:AC",
            Function::AcDcV => "VOLT:ACDC",
            Function::AutoV => "VOLT:AUTO",
            Function::DcA => "CURR",
            Function::AcA => "CURR:AC",
            Function::AcDcA => "CURR:ACDC",
            Function::AutoA => "CURR:AUTO",
            Function::Resistance => "RES",
            Function::Continuity => "CONT",
            Function::Diode => "DIOD",
            Function::Capacitance => "CAP",
            Function::Frequency => "FREQ",
            Function::Temperature => "TEMP",
            Function::Power => "POW",
        }
    }

    /// The header naming this function's range state, for `:RANGe:AUTO`:
    /// the bare quantity of the V and A functions, whatever their coupling,
    /// as the SCPI reference has it ("SENSe"). `None` where there is no
    /// ladder to step.
    const fn range_header(self) -> Option<&'static str> {
        match self {
            Function::DcV | Function::AcV | Function::AcDcV | Function::AutoV => Some("VOLT"),
            Function::DcA | Function::AcA | Function::AcDcA | Function::AutoA => Some("CURR"),
            Function::Resistance => Some("RES"),
            Function::Capacitance => Some("CAP"),
            Function::Continuity
            | Function::Diode
            | Function::Frequency
            | Function::Temperature
            | Function::Power => None,
        }
    }

    fn from_scpi_word(word: &str) -> Option<Function> {
        Self::ALL
            .iter()
            .copied()
            .find(|f| f.scpi_word().eq_ignore_ascii_case(word))
    }

    /// The `CONFigure:<FUNC>` header selecting this function (spec §5).
    pub(crate) const fn configure_header(self) -> &'static str {
        match self {
            Function::DcV => "CONF:VOLT:DC",
            Function::AcV => "CONF:VOLT:AC",
            Function::AcDcV => "CONF:VOLT:ACDC",
            Function::AutoV => "CONF:VOLT:AUTO",
            Function::DcA => "CONF:CURR:DC",
            Function::AcA => "CONF:CURR:AC",
            Function::AcDcA => "CONF:CURR:ACDC",
            Function::AutoA => "CONF:CURR:AUTO",
            Function::Resistance => "CONF:RES",
            Function::Continuity => "CONF:CONT",
            Function::Diode => "CONF:DIOD",
            Function::Capacitance => "CONF:CAP",
            Function::Frequency => "CONF:FREQ",
            Function::Temperature => "CONF:TEMP",
            Function::Power => "CONF:POW",
        }
    }

    /// The mode label, in the vocabulary the other families use. Temperature
    /// takes the meter's current unit; `°C` for every other caller.
    pub(crate) const fn mode_label(self, temperature: char) -> &'static str {
        match self {
            Function::DcV => "DC V",
            Function::AcV => "AC V",
            Function::AcDcV => "AC+DC V",
            Function::AutoV => "AUTO V",
            Function::DcA => "DC A",
            Function::AcA => "AC A",
            Function::AcDcA => "AC+DC A",
            Function::AutoA => "AUTO A",
            Function::Resistance => "Ω",
            Function::Continuity => "Continuity",
            Function::Diode => "Diode",
            Function::Capacitance => "Capacitance",
            Function::Frequency => "Frequency",
            Function::Temperature if temperature == 'F' => "°F",
            Function::Temperature => "°C",
            Function::Power => "Power",
        }
    }

    /// The reading's SI unit (temperature follows the meter's unit setting).
    pub(crate) const fn unit(self, temperature: char) -> &'static str {
        match self {
            Function::DcV | Function::AcV | Function::AcDcV | Function::AutoV => "V",
            Function::DcA | Function::AcA | Function::AcDcA | Function::AutoA => "A",
            Function::Resistance | Function::Continuity => "Ω",
            Function::Diode => "V",
            Function::Capacitance => "F",
            Function::Frequency => "Hz",
            Function::Temperature if temperature == 'F' => "°F",
            Function::Temperature => "°C",
            Function::Power => "W",
        }
    }

    /// The function's fixed-range ladder, if it has one. Continuity, diode,
    /// temperature, frequency (autorange only) and the power meter have none.
    pub(crate) const fn ranges(self) -> &'static [Range] {
        match self {
            Function::DcV | Function::AcV | Function::AcDcV | Function::AutoV => &VOLT_RANGES,
            Function::DcA | Function::AcA | Function::AcDcA | Function::AutoA => &CURRENT_RANGES,
            Function::Resistance => &RESISTANCE_RANGES,
            Function::Capacitance => &CAPACITANCE_RANGES,
            Function::Continuity
            | Function::Diode
            | Function::Frequency
            | Function::Temperature
            | Function::Power => &[],
        }
    }

    /// Which joined auto-range query reports this function: 0 volts,
    /// 1 current, 2 resistance, 3 capacitance, 4 frequency; `None` for a
    /// function with no range choice.
    const fn auto_query_index(self) -> Option<usize> {
        match self {
            Function::DcV | Function::AcV | Function::AcDcV | Function::AutoV => Some(0),
            Function::DcA | Function::AcA | Function::AcDcA | Function::AutoA => Some(1),
            Function::Resistance => Some(2),
            Function::Capacitance => Some(3),
            Function::Frequency => Some(4),
            Function::Continuity | Function::Diode | Function::Temperature | Function::Power => {
                None
            }
        }
    }
}

/// One fixed range of a function: what SCPI takes and shows, the display
/// unit and scale of that range, and its label.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Range {
    value: f64,
    unit: &'static str,
    /// The value in `unit` is the base SI value divided by this.
    scale: f64,
    label: &'static str,
}

const fn range(value: f64, unit: &'static str, scale: f64, label: &'static str) -> Range {
    Range {
        value,
        unit,
        scale,
        label,
    }
}

static VOLT_RANGES: [Range; 6] = [
    range(0.06, "mV", 1e-3, "60mV"),
    range(0.6, "mV", 1e-3, "600mV"),
    range(6.0, "V", 1.0, "6V"),
    range(60.0, "V", 1.0, "60V"),
    range(600.0, "V", 1.0, "600V"),
    range(1000.0, "V", 1.0, "1000V"),
];

static CURRENT_RANGES: [Range; 6] = [
    range(0.0006, "µA", 1e-6, "600µA"),
    range(0.006, "µA", 1e-6, "6000µA"),
    range(0.06, "mA", 1e-3, "60mA"),
    range(0.6, "mA", 1e-3, "600mA"),
    range(6.0, "A", 1.0, "6A"),
    range(10.0, "A", 1.0, "10A"),
];

static RESISTANCE_RANGES: [Range; 8] = [
    range(60.0, "Ω", 1.0, "60Ω"),
    range(600.0, "Ω", 1.0, "600Ω"),
    range(6_000.0, "kΩ", 1e3, "6kΩ"),
    range(60_000.0, "kΩ", 1e3, "60kΩ"),
    range(600_000.0, "kΩ", 1e3, "600kΩ"),
    range(6_000_000.0, "MΩ", 1e6, "6MΩ"),
    range(60_000_000.0, "MΩ", 1e6, "60MΩ"),
    range(600_000_000.0, "MΩ", 1e6, "600MΩ"),
];

/// The meter's 6 nF value for its merged 60 nF capacitance range.
const CAPACITANCE_6NF: f64 = 6e-9;

static CAPACITANCE_RANGES: [Range; 7] = [
    range(6e-8, "nF", 1e-9, "60nF"),
    range(6e-7, "nF", 1e-9, "600nF"),
    range(6e-6, "µF", 1e-6, "6µF"),
    range(6e-5, "µF", 1e-6, "60µF"),
    range(6e-4, "µF", 1e-6, "600µF"),
    // The meter shows the 6 mF and 60 mF ranges in µF.
    range(6e-3, "µF", 1e-6, "6mF"),
    range(6e-2, "µF", 1e-6, "60mF"),
];

/// The opendm40 SCPI protocol.
pub(crate) struct OpenDm40Protocol {
    profile: DeviceProfile,
    /// The function the last reading or `select` saw, for range selection.
    last_function: Option<Function>,
}

impl OpenDm40Protocol {
    pub(crate) fn new() -> Self {
        Self {
            profile: DeviceProfile {
                id: ID,
                stability: Stability::Verified,
                supported_commands: COMMANDS,
                max_aux_values: 15,
                verification_issue: None,
                meter_keys: MeterKeys {
                    context: &CONTEXT_KEYS,
                    ..MeterKeys::NONE
                },
            },
            last_function: None,
        }
    }

    fn scpi<'a>(&self, transport: &'a dyn Transport) -> Scpi<'a> {
        Scpi::new(transport, ID, SETTLE_TIMEOUT_MS)
    }

    /// Ask the meter which function it is in, live: `last_function` can lag
    /// a dial turn, and a range or a power coupling names a function — one
    /// the meter has left is refused, or pulls it off the page. Caches the
    /// answer.
    fn asked_function(&mut self, transport: &dyn Transport) -> Result<Function> {
        let line = self.scpi(transport).query("CONF?")?;
        let conf = parse_conf(&line)?;
        let function = conf.function.ok_or_else(|| {
            Error::invalid_response_msg(format!("{ID}: unknown function {:?}", conf.word))
        })?;
        self.last_function = Some(function);
        Ok(function)
    }

    /// Toggle `CALCulate:AVERage:STATe` (spec §8).
    fn toggle_minmax(&mut self, transport: &dyn Transport) -> Result<()> {
        let scpi = self.scpi(transport);
        let line = scpi.query("CALC:AVER:STAT?")?;
        let on = match line.trim() {
            "1" => true,
            "0" => false,
            other => {
                return Err(Error::invalid_response(
                    format!("{ID}: CALC:AVER:STAT? answered {other:?}"),
                    other.as_bytes(),
                ));
            }
        };
        let command = if on {
            "CALC:AVER:STAT OFF"
        } else {
            "CALC:AVER:STAT ON"
        };
        scpi.set_command(command, Sent::Command(command::MINMAX.into()))?;
        let after = scpi.query("CALC:AVER:STAT?")?;
        let expected = if on { "0" } else { "1" };
        if after.trim() != expected {
            return Err(Error::invalid_response(
                format!("{ID}: CALC:AVER:STAT? answered {after:?} after {command}"),
                after.as_bytes(),
            ));
        }
        Ok(())
    }

    /// Stop the statistics session, off or on already (spec §8).
    fn stop_minmax(&mut self, transport: &dyn Transport) -> Result<()> {
        let scpi = self.scpi(transport);
        scpi.set_command(
            "CALC:AVER:STAT OFF",
            Sent::Command(command::EXIT_MINMAX.into()),
        )?;
        let after = scpi.query("CALC:AVER:STAT?")?;
        if after.trim() != "0" {
            return Err(Error::invalid_response(
                format!("{ID}: CALC:AVER:STAT? answered {after:?} after CALC:AVER:STAT OFF"),
                after.as_bytes(),
            ));
        }
        Ok(())
    }

    /// Switch AutoHold over, reading the state first and back after, as
    /// [`Self::toggle_minmax`] does, so a retaken step cannot flip it.
    fn toggle_ahold(&mut self, transport: &dyn Transport) -> Result<()> {
        let scpi = self.scpi(transport);
        let line = scpi.query("CALC:AHOL?")?;
        let on = match line.trim() {
            "1" => true,
            "0" => false,
            other => {
                return Err(Error::invalid_response(
                    format!("{ID}: CALC:AHOL? answered {other:?}"),
                    other.as_bytes(),
                ));
            }
        };
        let command = if on { "CALC:AHOL OFF" } else { "CALC:AHOL ON" };
        scpi.set_command(command, Sent::Command(AHOLD.into()))?;
        let after = scpi.query("CALC:AHOL?")?;
        let expected = if on { "0" } else { "1" };
        if after.trim() != expected {
            return Err(Error::invalid_response(
                format!("{ID}: CALC:AHOL? answered {after:?} after {command}"),
                after.as_bytes(),
            ));
        }
        Ok(())
    }

    /// One press of the meter's AUTO key (user manual, "AUTO"): in
    /// autorange, fix the present range; in a fixed range, step up to the
    /// next rung, from the highest back to the lowest (spec §5). The range
    /// commands name the selected function only; another's is refused.
    fn step_range(&mut self, transport: &dyn Transport) -> Result<()> {
        let scpi = self.scpi(transport);
        let line = scpi.query("CONF?")?;
        let conf = parse_conf(&line)?;
        let function = conf.function.ok_or_else(|| {
            Error::invalid_response_msg(format!("{ID}: unknown function {:?}", conf.word))
        })?;
        self.last_function = Some(function);
        let ladder = function.ranges();
        let header = function.range_header().filter(|_| !ladder.is_empty());
        let Some(header) = header else {
            return Err(Unsupported::NoRanges {
                mode: Cow::Borrowed(function.mode_label('C')),
            }
            .into());
        };
        let line = scpi.query(&format!("{header}:RANG:AUTO?"))?;
        let auto = match line.trim() {
            "1" => true,
            "0" => false,
            other => {
                return Err(Error::invalid_response(
                    format!("{ID}: {header}:RANG:AUTO? answered {other:?}, expected 1 or 0"),
                    other.as_bytes(),
                ));
            }
        };
        let present = conf.range.and_then(|value| rung_index(function, value));
        let (command, label) = if auto {
            let label = present.map(|i| ladder[i].label).unwrap_or(AUTO_RANGE_LABEL);
            (format!("{header}:RANG:AUTO OFF"), label)
        } else {
            let Some(index) = present else {
                // A rung outside the ladder was reported with the reading.
                return Err(Unsupported::NoSuchRange {
                    id: 0,
                    count: ladder.len(),
                    mode: Cow::Borrowed(function.mode_label('C')),
                }
                .into());
            };
            let next = ladder[(index + 1) % ladder.len()];
            (
                format!("{} {}", function.configure_header(), next.value),
                next.label,
            )
        };
        scpi.set_command(&command, Sent::Range(Cow::Borrowed(label)))
    }
}

impl Protocol for OpenDm40Protocol {
    fn init(&mut self, transport: &dyn Transport) -> Result<()> {
        // Clear the error queue; the meter measures continuously, so there is
        // no stream to arm. The current function is left as the meter has it.
        self.scpi(transport).write_line("*CLS")
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        let raw = self
            .scpi(transport)
            .with_timeout(POLL_TIMEOUT_MS)
            .query_raw(POLL_MESSAGE)?;
        let m = self.parse_payload(&raw)?;
        self.last_function = Function::from_id(m.mode_raw);
        Ok(m)
    }

    fn delivery(&self) -> Delivery {
        Delivery::Polled
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        crate::protocol::framing::discard_queued(transport)
    }

    fn redact_capture_frame(&self, payload: &[u8]) -> Vec<u8> {
        redact_idn_frame(payload)
    }

    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        parse_poll_reply(payload, POLL_QUERY)
    }

    /// A sample taken under another poll, as before the power ranges or
    /// the burden query were added, answers that poll's field order.
    fn parse_recorded(&self, payload: &[u8], query: Option<&str>) -> Result<Measurement> {
        parse_poll_reply(payload, query.unwrap_or(POLL_QUERY))
    }

    /// Every reply is a line of SCPI text, so recordings hold it as such.
    fn text_payloads(&self) -> bool {
        true
    }

    /// Recordings keep their readings decodable after the poll changes: a
    /// replay stores this query in its optional `# query:` header line, and a
    /// capture report or golden fixture beside each sample as `query`, which
    /// [`Self::parse_recorded`] reads the reply with. One without the query
    /// answers today's poll.
    fn recording_query(&self) -> Option<&'static str> {
        Some(POLL_QUERY)
    }

    fn send_command(&mut self, transport: &dyn Transport, command: &str) -> Result<()> {
        if !self.profile.supported_commands.contains(&command) {
            return Err(Unsupported::Command(command.to_string()).into());
        }
        match command {
            command::MINMAX => self.toggle_minmax(transport),
            command::EXIT_MINMAX => self.stop_minmax(transport),
            command::RANGE => self.step_range(transport),
            command::AUTO => self.select(transport, Setting::Range, AUTO_RANGE_ID),
            AHOLD => self.toggle_ahold(transport),
            CLEAR_STATISTICS => self
                .scpi(transport)
                .set_command("CALC:AVER:CLEar", Sent::Command(CLEAR_STATISTICS.into())),
            ATLOAD_ON => self
                .scpi(transport)
                .set_command("POW:BURD:STAT ON", Sent::Command(ATLOAD_ON.into())),
            ATLOAD_OFF => self
                .scpi(transport)
                .set_command("POW:BURD:STAT OFF", Sent::Command(ATLOAD_OFF.into())),
            other => Err(Unsupported::Command(other.to_string()).into()),
        }
    }

    fn get_name(&mut self, transport: &dyn Transport) -> Result<Option<String>> {
        let line = self.scpi(transport).query("*IDN?")?;
        Ok(parse_idn(&line).map(|idn| idn.model.to_string()))
    }

    fn entry_named(
        &self,
        name: &str,
    ) -> Option<&'static crate::protocol::registry::SelectableDevice> {
        let model = name.trim();
        let known = ["DM40A", "DM40B", "DM40C"]
            .iter()
            .any(|m| m.eq_ignore_ascii_case(model));
        known.then_some(&devices::OPENDM40)
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    fn capture_steps(&self) -> Vec<CaptureStep> {
        capture::steps()
    }

    fn spec_info(&self, m: &Measurement) -> Option<&'static SpecInfo> {
        specs::row(m).map(|row| &row.spec)
    }

    fn mode_spec_info(&self, m: &Measurement) -> Option<&'static ModeSpecInfo> {
        specs::table(m).map(|table| &table.mode)
    }

    fn spec_sheet(&self) -> Vec<SpecSheetTable> {
        specs::ALL.iter().map(|t| t.sheet_table()).collect()
    }

    fn choices(&self, setting: Setting, current: &Measurement) -> Vec<Choice> {
        match setting {
            Setting::Mode => Function::ALL
                .iter()
                .flat_map(|&f| {
                    if f == Function::Temperature {
                        vec![
                            Choice {
                                id: f.id(),
                                label: Cow::Borrowed(f.mode_label('C')),
                                current: current.mode_raw == f.id() && current.mode == "°C",
                            },
                            Choice {
                                id: TEMPERATURE_F_ID,
                                label: Cow::Borrowed(f.mode_label('F')),
                                current: current.mode_raw == f.id() && current.mode == "°F",
                            },
                        ]
                    } else if f == Function::Power {
                        // The couplings, as temperature's °F: told apart by
                        // the mode text the reading carries, since the mode
                        // word is the power function's for all three. A
                        // recording under the earlier poll reads "Power" and
                        // marks none (spec §4).
                        POWER_COUPLINGS
                            .iter()
                            .map(|&(_, id, label, _)| Choice {
                                id,
                                label: Cow::Borrowed(label),
                                current: current.mode_raw == Function::Power.id()
                                    && current.mode == label,
                            })
                            .collect()
                    } else {
                        vec![Choice {
                            id: f.id(),
                            label: Cow::Borrowed(f.mode_label('C')),
                            current: current.mode_raw == f.id(),
                        }]
                    }
                })
                .collect(),
            Setting::Range => {
                let Some(function) = Function::from_id(current.mode_raw) else {
                    return Vec::new();
                };
                let ladder = function.ranges();
                if ladder.is_empty() {
                    return Vec::new();
                }
                let auto = current.flags.auto_range;
                let mut choices = Vec::with_capacity(ladder.len() + 1);
                choices.push(Choice {
                    id: AUTO_RANGE_ID,
                    label: Cow::Borrowed(AUTO_RANGE_LABEL),
                    current: auto,
                });
                choices.extend(ladder.iter().enumerate().map(|(i, rung)| Choice {
                    id: i as u16 + 1,
                    label: Cow::Borrowed(rung.label),
                    current: !auto && current.range_raw == i as u8 + 1,
                }));
                choices
            }
            _ => Vec::new(),
        }
    }

    fn select(&mut self, transport: &dyn Transport, setting: Setting, id: u16) -> Result<()> {
        match setting {
            Setting::Mode => {
                // A power coupling goes out only after the CONFigure that
                // selects the power meter: entering the function from
                // another starts in DC (spec §5). And when the meter is
                // already in the power meter, the CONFigure is left out — a
                // bare `CONF:POW` resets both ranges to AUTO and aborts a
                // running job. Which of the two applies is asked live: the
                // cached function can lag a dial turn.
                if let Some(&(_, _, label, word)) =
                    POWER_COUPLINGS.iter().find(|&(_, pid, _, _)| *pid == id)
                {
                    let scpi = self.scpi(transport);
                    let here = self.asked_function(transport)?;
                    if here != Function::Power {
                        // A refusal here reports as the coupling, like the
                        // temperature unit refused after CONF:TEMP.
                        scpi.set_command(
                            Function::Power.configure_header(),
                            Sent::Mode(Cow::Borrowed(label)),
                        )?;
                    }
                    let command = format!("POW:COUP {word}");
                    scpi.set_command(&command, Sent::Mode(Cow::Borrowed(label)))?;
                    // Both commands took: the meter is in the power meter now.
                    self.last_function = Some(Function::Power);
                    return Ok(());
                }
                let (function, temperature) = if id == TEMPERATURE_F_ID {
                    (Function::Temperature, Some('F'))
                } else {
                    let Some(function) = Function::from_id(id) else {
                        return Err(Unsupported::NoSuchChoice { setting, id }.into());
                    };
                    let temperature = (function == Function::Temperature).then_some('C');
                    (function, temperature)
                };
                let label = Cow::Borrowed(function.mode_label(temperature.unwrap_or('C')));
                let scpi = self.scpi(transport);
                scpi.set_command(function.configure_header(), Sent::Mode(label.clone()))?;
                if let Some(unit) = temperature {
                    let command = format!("UNIT:TEMP {unit}");
                    scpi.set_command(&command, Sent::Mode(label))?;
                }
                self.last_function = Some(function);
                Ok(())
            }
            Setting::Range => {
                // Asked live: the last reading's function can lag a dial
                // turn, and a range naming another function is refused — or
                // in the power meter's case, pulls the meter off its page.
                let function = self.asked_function(transport)?;
                let ladder = function.ranges();
                if ladder.is_empty() {
                    return Err(Unsupported::NoRanges {
                        mode: Cow::Borrowed(function.mode_label('C')),
                    }
                    .into());
                }
                if id != AUTO_RANGE_ID && usize::from(id) > ladder.len() {
                    return Err(Unsupported::NoSuchRange {
                        id,
                        count: ladder.len(),
                        mode: Cow::Borrowed(function.mode_label('C')),
                    }
                    .into());
                }
                let (command, label) = if id == AUTO_RANGE_ID {
                    (
                        format!("{} AUTO", function.configure_header()),
                        Cow::Borrowed(AUTO_RANGE_LABEL),
                    )
                } else {
                    let rung = ladder[usize::from(id - 1)];
                    (
                        format!("{} {}", function.configure_header(), rung.value),
                        Cow::Borrowed(rung.label),
                    )
                };
                self.scpi(transport)
                    .set_command(&command, Sent::Range(label))
            }
            other => Err(unsupported_setting(other)),
        }
    }
}

/// The family's detection rule (spec §7): the firmware field of an `*IDN?` reply is
/// `opendm40`, even when `SYSTem:IDN:EMULation` makes the maker and model
/// read as HP 34401A. Stock firmware has no USBTMC interface and no SCPI
/// link over Bluetooth.
pub(crate) static FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Scpi,
    label: "opendm40 *IDN?",
    trigger: Some(trigger),
    send_after: &[],
    checksummed: false,
    claims_info_links: false,
    recognise,
};

fn trigger(transport: &dyn Transport) -> Result<()> {
    transport.write(b"*IDN?\n")
}

fn recognise(buf: &[u8], _probing: &crate::protocol::Probing) -> Option<Evidence> {
    let text = std::str::from_utf8(buf).ok()?;
    for line in text.lines() {
        let Some(idn) = parse_idn(line) else {
            continue;
        };
        if idn.firmware.eq_ignore_ascii_case("opendm40") {
            return Some(Evidence::Model {
                device: &devices::OPENDM40,
                reported_name: Some(idn.model.to_string()),
            });
        }
    }
    None
}

/// Replace the serial field of a complete `*IDN?` reply line in a captured
/// frame with `0`. Frames not holding such a reply are left unchanged.
fn redact_idn_frame(payload: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(payload) else {
        return payload.to_vec();
    };
    let mut out = String::with_capacity(text.len());
    for part in text.split_inclusive('\n') {
        let (body, ending) = match part.strip_suffix('\n') {
            Some(rest) => match rest.strip_suffix('\r') {
                Some(body) => (body, "\r\n"),
                None => (rest, "\n"),
            },
            None => (part, ""),
        };
        let fields: Vec<&str> = body.splitn(4, ',').collect();
        if fields.len() == 4 && fields[3].trim_start().starts_with("opendm40") {
            out.push_str(fields[0]);
            out.push(',');
            out.push_str(fields[1]);
            out.push_str(",0,");
            out.push_str(fields[3]);
        } else {
            out.push_str(body);
        }
        out.push_str(ending);
    }
    out.into_bytes()
}

/// The role of one field in a joined poll reply, from the query that asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueryField {
    Conf,
    Temp,
    Auto(usize),
    Record,
    Reading,
    PowerVoltageRange,
    PowerCurrentRange,
    Burden,
    /// `FETCh:POWer:ALL?`: thirteen comma-separated numbers.
    PowerAll,
    PowerCoupling,
    /// `POWer:BURDen:STATe?`: the power meter's At load state.
    PowerBurdenState,
}

/// The fields `query` asks for, in reply order.
fn query_fields(query: &str) -> Result<Vec<QueryField>> {
    let mut roles = Vec::new();
    for raw in query.split(';').map(str::trim).filter(|q| !q.is_empty()) {
        let upper = raw.to_ascii_uppercase();
        let role = if upper.starts_with("CONF") {
            QueryField::Conf
        } else if upper.starts_with("UNIT:TEMP") {
            QueryField::Temp
        } else if upper.starts_with("CALC:AVER:STAT") {
            QueryField::Record
        } else if upper.starts_with("FETC") && upper.contains("POW") {
            QueryField::PowerAll
        } else if upper.starts_with("FETC") && upper.contains("BURD") {
            QueryField::Burden
        } else if upper.starts_with("POW") && upper.contains("COUP") {
            QueryField::PowerCoupling
        } else if upper.starts_with("POW") && upper.contains("BURD") && upper.contains("STAT") {
            QueryField::PowerBurdenState
        } else if upper.starts_with("READ")
            || upper.starts_with("FETC")
            || upper.starts_with("MEAS")
        {
            QueryField::Reading
        } else if upper.starts_with("POW") && upper.contains("VOLT") && upper.contains("RANG") {
            QueryField::PowerVoltageRange
        } else if upper.starts_with("POW") && upper.contains("CURR") && upper.contains("RANG") {
            QueryField::PowerCurrentRange
        } else if upper.contains("RANG") && upper.contains("AUTO") {
            let kind = if upper.contains("VOLT") {
                Some(0)
            } else if upper.contains("CURR") {
                Some(1)
            } else if upper.contains("RES") {
                Some(2)
            } else if upper.contains("CAP") {
                Some(3)
            } else if upper.contains("FREQ") {
                Some(4)
            } else {
                None
            };
            match kind {
                Some(kind) => QueryField::Auto(kind),
                None => {
                    return Err(Error::invalid_response_msg(format!(
                        "{ID}: recording query has an unknown auto-range field {raw:?}"
                    )));
                }
            }
        } else {
            return Err(Error::invalid_response_msg(format!(
                "{ID}: recording query has an unknown field {raw:?}"
            )));
        };
        roles.push(role);
    }
    if roles.is_empty() {
        return Err(Error::invalid_response_msg(format!(
            "{ID}: recording query asks for no fields"
        )));
    }
    Ok(roles)
}

/// One joined poll reply, parsed with no I/O, according to the query that
/// produced it.
fn parse_poll_reply(payload: &[u8], query: &str) -> Result<Measurement> {
    let text = std::str::from_utf8(payload)
        .map_err(|_| Error::invalid_response_msg(format!("{ID}: reply is not UTF-8")))?;
    let text = text.trim_end_matches(['\r', '\n']);
    let fields = split_fields(text, ID)?;
    let mut roles = query_fields(query)?;
    if fields.len() + 1 == roles.len() && roles.contains(&QueryField::PowerAll) {
        // Not on the power meter: that field is left out, the rest answered.
        roles.retain(|role| *role != QueryField::PowerAll);
    }
    if fields.len() != roles.len() {
        return Err(Error::invalid_response(
            format!(
                "{ID}: joined reply has {} fields, expected {}",
                fields.len(),
                roles.len()
            ),
            payload,
        ));
    }
    let mut conf = None;
    let mut temperature = None;
    let mut auto_values = [false; 5];
    let mut recording = None;
    let mut reading = None;
    let mut power_voltage_range = None;
    let mut power_current_range = None;
    let mut burden = None;
    let mut power = None;
    let mut coupling = None;
    let mut burden_state = None;
    for (field, &role) in fields.iter().zip(&roles) {
        match role {
            QueryField::Conf => conf = Some(parse_conf(field)?),
            QueryField::PowerVoltageRange => {
                power_voltage_range = Some(parse_power_range(field)?);
            }
            QueryField::PowerCurrentRange => {
                power_current_range = Some(parse_power_range(field)?);
            }
            QueryField::Temp => {
                temperature = Some(match field.trim().to_ascii_uppercase().as_str() {
                    "C" => 'C',
                    "F" => 'F',
                    other => {
                        return Err(Error::invalid_response(
                            format!("{ID}: temperature unit {other:?}, expected C or F"),
                            payload,
                        ));
                    }
                });
            }
            QueryField::Auto(index) => {
                auto_values[index] = match field.trim() {
                    "1" => true,
                    "0" => false,
                    other => {
                        return Err(Error::invalid_response(
                            format!("{ID}: auto-range query answered {other:?}, expected 1 or 0"),
                            payload,
                        ));
                    }
                };
            }
            QueryField::Record => {
                recording = Some(match field.trim() {
                    "1" => true,
                    "0" => false,
                    other => {
                        return Err(Error::invalid_response(
                            format!("{ID}: statistics query answered {other:?}, expected 1 or 0"),
                            payload,
                        ));
                    }
                });
            }
            QueryField::Reading => reading = Some(parse_reading(field.trim())?),
            QueryField::Burden => burden = Some(parse_reading(field.trim())?),
            QueryField::PowerAll => power = Some(parse_power_all(field.trim())?),
            QueryField::PowerCoupling => {
                // The coupling is the meter's own menu state; a word we do
                // not know must not fail the reading. It is reported, and
                // the reading falls back to the bare Power label.
                coupling = match field.trim().to_ascii_uppercase().as_str() {
                    "DC" => Some(PowerCoupling::Dc),
                    "AC" => Some(PowerCoupling::Ac),
                    other if other.starts_with("ACDC") => Some(PowerCoupling::AcDc),
                    other => {
                        report_unknown(ID, "power coupling", format_args!("{other:?}"));
                        None
                    }
                };
            }
            QueryField::PowerBurdenState => {
                // Unlike the coupling, an answer outside 1 or 0 is refused:
                // the statistics and auto-range booleans are, and this is
                // the same kind of field, asked fresh every poll.
                burden_state = Some(match field.trim() {
                    "1" => true,
                    "0" => false,
                    other => {
                        return Err(Error::invalid_response(
                            format!("{ID}: burden state {other:?}, expected 1 or 0"),
                            payload,
                        ));
                    }
                });
            }
        }
    }
    let conf = conf.ok_or_else(|| {
        Error::invalid_response_msg(format!("{ID}: recording query has no CONFigure? field"))
    })?;
    let temperature = temperature.ok_or_else(|| {
        Error::invalid_response_msg(format!(
            "{ID}: recording query has no temperature unit field"
        ))
    })?;
    let recording = recording.unwrap_or(false);
    let value = reading.ok_or_else(|| {
        Error::invalid_response_msg(format!("{ID}: recording query has no reading field"))
    })?;
    let Some(function) = conf.function else {
        // Outside the spec: read on, so the user is asked to report it, with
        // no mode, unit or range claimed for the reading.
        report_unknown(ID, "function", format_args!("{}", conf.word));
        let mut m = Measurement::from_payload(payload, value);
        m.flags = StatusFlags {
            record: recording,
            ..StatusFlags::default()
        };
        return Ok(m);
    };

    let mode_label = if function == Function::Power {
        power_label(coupling)
    } else {
        function.mode_label(temperature)
    };
    let auto_range = match function.auto_query_index() {
        Some(index) => auto_values.get(index).copied().unwrap_or(false),
        None => conf.auto.unwrap_or(false),
    };
    let (range_label, range_raw) = if function.ranges().is_empty() {
        if auto_range && matches!(function, Function::Frequency | Function::Power) {
            (Cow::Borrowed(AUTO_RANGE_LABEL), 0)
        } else {
            (Cow::Borrowed(""), 0)
        }
    } else if let Some(value) = conf.range {
        match rung_index(function, value) {
            Some(i) => {
                let rung = &function.ranges()[i];
                (Cow::Borrowed(rung.label), i as u8 + 1)
            }
            None => {
                report_unknown(
                    ID,
                    "range",
                    format_args!("{value:?} in {}", function.scpi_word()),
                );
                (Cow::Borrowed(""), 0)
            }
        }
    } else if auto_range {
        (Cow::Borrowed(AUTO_RANGE_LABEL), 0)
    } else {
        (Cow::Borrowed(""), 0)
    };
    let flags = StatusFlags {
        auto_range,
        record: recording,
        ..StatusFlags::default()
    };
    let (shown_unit, value, display_raw) = if function == Function::Power {
        let (voltage_range, current_range) = match (power_voltage_range, power_current_range) {
            (Some(v), Some(i)) => (v, i),
            _ => (conf.range, conf.second_range),
        };
        match power_format(voltage_range, current_range) {
            Some((unit, scale, decimals)) => {
                let (value, display_raw) = format_native(value, scale, decimals);
                (unit, value, display_raw)
            }
            None => {
                let (unit, scale) = display_unit(function, temperature, &value, voltage_range);
                let (value, display_raw) = native_reading(value, scale, None);
                (unit, value, display_raw)
            }
        }
    } else {
        let (shown_unit, scale, resolution) = match range_raw.checked_sub(1).and_then(|i| {
            function
                .ranges()
                .get(usize::from(i))
                .map(|rung| (rung.unit, rung.scale, conf.resolution))
        }) {
            Some((unit, scale, resolution)) => (unit, scale, resolution),
            None => {
                let (unit, scale) = display_unit(function, temperature, &value, conf.range);
                let resolution = fixed_resolution(function).or(conf.resolution);
                (unit, scale, resolution)
            }
        };
        let (value, display_raw) = native_reading(value, scale, resolution);
        (shown_unit, value, display_raw)
    };
    let mut m = Measurement::from_payload(payload, value);
    if let Some(v) = burden_voltage(function, burden) {
        m.aux_values.push(v);
    }
    if function == Function::Power {
        m.aux_values.extend(power_sub_values(
            power,
            coupling,
            burden_state,
            power_voltage_range.flatten(),
            power_current_range.flatten(),
        ));
    }
    m.mode = Cow::Borrowed(mode_label);
    m.mode_raw = function.id();
    m.range_raw = range_raw;
    m.unit = Cow::Borrowed(shown_unit);
    m.display_raw = display_raw;
    m.range_label = range_label;
    m.flags = flags;
    Ok(m)
}

/// The unit and scale for a function without a fixed range ladder.
fn display_unit(
    function: Function,
    temperature: char,
    value: &MeasuredValue,
    conf_range: Option<f64>,
) -> (&'static str, f64) {
    if function == Function::Frequency {
        let threshold = conf_range.or(match value {
            MeasuredValue::Normal(v) => Some(v.abs()),
            _ => None,
        });
        return match threshold {
            Some(v) if v >= 1e6 => ("MHz", 1e6),
            Some(v) if v >= 1e3 => ("kHz", 1e3),
            _ => ("Hz", 1.0),
        };
    }
    (function.unit(temperature), 1.0)
}

/// The meter's fixed resolution for a function whose display does not follow
/// `CONFigure?`'s resolution (continuity, diode, temperature), which can also
/// briefly carry the previous function's value right after a switch.
fn fixed_resolution(function: Function) -> Option<f64> {
    match function {
        Function::Continuity => Some(0.01),
        Function::Diode => Some(0.0001),
        Function::Temperature => Some(0.1),
        _ => None,
    }
}

/// Express a reading in the meter's display unit and digits: `value` scaled
/// to `unit`, rounded to `resolution` (in base SI units), with `display_raw`
/// spelling the shown number. A sentinel keeps its word/OL and no digits.
fn native_reading(
    value: MeasuredValue,
    scale: f64,
    resolution: Option<f64>,
) -> (MeasuredValue, Option<String>) {
    let MeasuredValue::Normal(base) = value else {
        return (value, None);
    };
    let Some(resolution) = resolution.filter(|r| *r > 0.0 && r.is_finite()) else {
        let scaled = base / scale;
        return (MeasuredValue::Normal(scaled), None);
    };
    let step = resolution / scale;
    let decimals = if step < 1.0 {
        (-step.log10()).round().max(0.0) as usize
    } else {
        0
    };
    if decimals == 0 && step >= 1.0 {
        let scaled = base / scale;
        let rounded = (scaled / step).round() * step;
        let (rounded, text) = unsigned_zero(rounded, format!("{rounded:.0}"));
        return (MeasuredValue::Normal(rounded), Some(text));
    }
    format_native(value, scale, decimals)
}

/// Express a reading in `unit` with exactly `decimals` shown digits.
fn format_native(
    value: MeasuredValue,
    scale: f64,
    decimals: usize,
) -> (MeasuredValue, Option<String>) {
    let MeasuredValue::Normal(base) = value else {
        return (value, None);
    };
    let shown = base / scale;
    let (rounded, text) = unsigned_zero(shown, format!("{shown:.decimals$}"));
    (MeasuredValue::Normal(rounded), Some(text))
}

/// A reading that rounds to zero from below has no sign: the meter drops it
/// (its own value format skips `-` for a zero), so `-0.000` would not match
/// the screen.
fn unsigned_zero(shown: f64, text: String) -> (f64, String) {
    let rounded = text.parse::<f64>().unwrap_or(shown);
    if text.starts_with('-') && rounded == 0.0 {
        (0.0, text[1..].to_string())
    } else {
        (rounded, text)
    }
}

/// The power meter's displayed unit, scale and decimals for a manual range
/// pair (V range, I range), matching the firmware's main-value format.
fn power_format(
    voltage_range: Option<f64>,
    current_range: Option<f64>,
) -> Option<(&'static str, f64, usize)> {
    let fs = voltage_range? * current_range?;
    if !fs.is_finite() || fs <= 0.0 {
        return None;
    }
    if fs >= 9000.0 {
        return Some(("kW", 1e3, 3));
    }
    let (scale, unit) = if fs < 1.0 { (1e-3, "mW") } else { (1.0, "W") };
    let f = fs / scale * 1.05;
    let decimals = if f < 10.0 {
        4
    } else if f < 100.0 {
        3
    } else if f < 1000.0 {
        2
    } else {
        1
    };
    Some((unit, scale, decimals))
}

/// The Energy reading's displayed unit, scale and decimals, matching the
/// firmware's `energy_format`: mWh below 1 Wh, kWh from 1000 Wh, five
/// digits. The scale is the unit's size in base units, as `power_format`'s.
/// VAh is not one of its units: the side column draws it with `sig_text`'s
/// five digits under a fixed VAh label, and the formatter's mWh/kVAh steps
/// serve the main readout's fallback, which the host does not show. The
/// energy box also drops a decimal when its unit is too wide for the
/// pixels, which the host does not mirror.
fn energy_format(wh: f64) -> (&'static str, f64, usize) {
    let (scale, unit) = if wh.abs() < 1.0 {
        (1e-3, "mWh")
    } else if wh.abs() < 1000.0 {
        (1.0, "Wh")
    } else {
        (1e3, "kWh")
    };
    let shown = (wh / scale).abs();
    let decimals = if shown < 10.0 {
        4
    } else if shown < 100.0 {
        3
    } else if shown < 1000.0 {
        2
    } else {
        1
    };
    (unit, scale, decimals)
}

/// The ladder rung a `CONFigure?` range value names, within 0.1 % (spec §9);
/// 6 nF is the merged 60 nF capacitance range (spec §3).
fn rung_index(function: Function, value: f64) -> Option<usize> {
    let canonical = if function == Function::Capacitance
        && (value - CAPACITANCE_6NF).abs() <= CAPACITANCE_6NF * 1e-3 + 1e-12
    {
        CAPACITANCE_RANGES[0].value
    } else {
        value
    };
    function
        .ranges()
        .iter()
        .enumerate()
        .find(|(_, rung)| (canonical - rung.value).abs() <= rung.value.abs() * 1e-3 + 1e-12)
        .map(|(i, _)| i)
}

/// The burden voltage of the latest current reading, as a sub-value (spec
/// §10). Only the current functions have one. Its no-reading reply is the
/// overload number `+9.9E37` too, so that value gives no sub-value rather
/// than an `OL` the meter may not be showing. Shown in mV below 1 V, as the
/// meter's readout is, with three significant digits, `5.90` kept as the
/// page shows it.
fn burden_voltage(function: Function, burden: Option<MeasuredValue>) -> Option<AuxValue> {
    let MeasuredValue::Normal(volts) = burden? else {
        return None;
    };
    if !matches!(
        function,
        Function::DcA | Function::AcA | Function::AcDcA | Function::AutoA
    ) {
        return None;
    }
    let (unit, scale) = if volts.abs() < 1.0 {
        ("mV", 1e-3)
    } else {
        ("V", 1.0)
    };
    // Three significant digits: two decimals below 10, one below 100.
    let shown = (volts / scale).abs();
    let decimals = if shown < 10.0 {
        2
    } else if shown < 100.0 {
        1
    } else {
        0
    };
    let (value, display_raw) = format_native(MeasuredValue::Normal(volts), scale, decimals);
    Some(AuxValue {
        label: Cow::Borrowed(BURDEN),
        value,
        unit: Cow::Borrowed(unit),
        display_raw,
        elapsed_secs: None,
    })
}

/// The power meter's coupling (`POWer:COUPling?`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerCoupling {
    Dc,
    Ac,
    AcDc,
}

/// The power meter's couplings as mode choices: the coupling, its
/// mode-choice id, the reading's mode text, and the SCPI word
/// `POWer:COUPling` takes (spec §5). DC carries the power function's own id,
/// so a reading's `mode_raw` never says which coupling it is in — the mode
/// text does, as with temperature's °C and °F.
const POWER_COUPLINGS: [(PowerCoupling, u16, &str, &str); 3] = [
    (PowerCoupling::Dc, Function::Power.id(), "DC Power", "DC"),
    (PowerCoupling::Ac, POWER_AC_ID, "AC Power", "AC"),
    (PowerCoupling::AcDc, POWER_ACDC_ID, "AC+DC Power", "ACDC"),
];

/// The power meter's mode text: the coupling's label, or the bare function
/// name when the reply carries no coupling — a recording under the poll
/// before `POWer:COUPling?` joined it, or a coupling word we do not know.
fn power_label(coupling: Option<PowerCoupling>) -> &'static str {
    POWER_COUPLINGS
        .iter()
        .find(|&(value, ..)| Some(*value) == coupling)
        .map_or("Power", |(.., label, _)| *label)
}

/// `FETCh:POWer:ALL?`: P, S, Q, PF, Vrms, Irms, F, E_Wh, seconds, Vdc,
/// Idc, VAh and the burden voltage, as plain numbers (spec §10).
fn parse_power_all(field: &str) -> Result<[f64; 13]> {
    if field.split(',').count() != 13 {
        return Err(Error::invalid_response_msg(format!(
            "{ID}: FETC:POW:ALL? has {} values, expected 13",
            field.split(',').count()
        )));
    }
    let mut values = [0.0; 13];
    for (slot, part) in values.iter_mut().zip(field.split(',')) {
        *slot = parse_number(part.trim(), ID)?;
    }
    Ok(values)
}

/// The page's digits for `sig` significant digits, at most four decimals,
/// and a decimal fewer where rounding would carry into the next decade
/// (999.99 at four digits reads 1000): the firmware's `sig_text`. It rounds
/// an f32 half away from zero where `format!` rounds an f64 half to even:
/// the two differ only on an exact tie, which no capture has hit.
fn sig_text(value: f64, sig: usize) -> String {
    let a = value.abs();
    let mut decimals = sig - 1;
    let mut decade = 1.0;
    while a >= decade * 10.0 && decimals > 0 {
        decade *= 10.0;
        decimals -= 1;
    }
    let p = 10f64.powi(decimals.min(4) as i32);
    if decimals > 0 && a * p + 0.5 >= decade * 10.0 * p {
        decimals -= 1;
    }
    format!("{value:.decimals$}")
}

/// The power meter's readings beside P, in the order the graph overlays
/// take first (spec §10): V, I, Energy, PF, S, Q, f, VAh, the burden voltage,
/// and in AC+DC coupling the page's parts lines, power, V and I. A value
/// the meter has not measured (`+9.91E37`) is left out; the energy timer is
/// the Energy's elapsed time. Every value carries the page's own unit and
/// digits, read from the firmware's formatters, and the parsed reply is
/// rounded to them, as the main reading is. The parts lines join only with
/// At load off (`POW:BURD:STAT?` 0): on, the compensation reports the load's
/// V and P — V − I·R, P − I²·R — while the reply's DC parts stay the raw
/// readings, so the parts would not be the page's.
fn power_sub_values(
    power: Option<[f64; 13]>,
    coupling: Option<PowerCoupling>,
    burden_state: Option<bool>,
    voltage_range: Option<f64>,
    current_range: Option<f64>,
) -> Vec<AuxValue> {
    let Some([p, s, q, pf, v, i, f, wh, secs, vdc, idc, vah, burden_v]) = power else {
        return Vec::new();
    };
    let have = |x: f64| x.abs() < 9.905e37;
    // Fixed decimals: the value rounded to them, no sign on a zero.
    let native = |value: f64, scale: f64, decimals: usize| {
        format_native(MeasuredValue::Normal(value), scale, decimals)
    };
    // Significant digits in the unit's own size. `scale` is the unit's size
    // in base units, as `native` divides by it — one convention for both, so
    // a unit change cannot invert a scale again.
    let sig = |value: f64, scale: f64, sig: usize| -> (MeasuredValue, Option<String>) {
        let shown = value / scale;
        let (rounded, text) = unsigned_zero(shown, sig_text(shown, sig));
        (MeasuredValue::Normal(rounded), Some(text))
    };
    let aux = |label: &'static str,
               (value, display_raw): (MeasuredValue, Option<String>),
               unit: &'static str| AuxValue {
        label: Cow::Borrowed(label),
        value,
        unit: Cow::Borrowed(if unit.is_empty() { NO_UNIT } else { unit }),
        display_raw,
        elapsed_secs: None,
    };
    // The power meter's own rungs: V 6 V to 1000 V, four decimals down to
    // one; I 600 µA to 10 A, shown in µA, mA or A by pairs of rungs.
    const V_RUNG: [f64; 4] = [6.0, 60.0, 600.0, 1000.0];
    const I_RUNG: [f64; 6] = [600e-6, 6e-3, 0.06, 0.6, 6.0, 10.0];
    let at = |range: Option<f64>, rungs: &[f64]| {
        rungs
            .iter()
            .position(|lim| range.is_some_and(|r| (r - lim).abs() <= lim * 1e-3))
    };
    let v_decimals = at(voltage_range, &V_RUNG).map_or(4, |vr| 4 - vr.min(3));
    let (i_unit, i_scale, i_decimals) = match at(current_range, &I_RUNG) {
        Some(k) => match (2 - k / 2, k % 2) {
            (0, ir) => ("A", 1.0, 4 - ir),
            (1, ir) => ("mA", 1e-3, 3 - ir),
            (_, ir) => ("µA", 1e-6, 2 - ir),
        },
        None => ("A", 1.0, 4),
    };

    let mut out = Vec::new();
    out.extend(have(v).then(|| aux("Voltage", native(v, 1.0, v_decimals), "V")));
    out.extend(have(i).then(|| aux("Current", native(i, i_scale, i_decimals), i_unit)));
    let energy_secs = (0.0..=u32::MAX as f64)
        .contains(&secs)
        .then_some(Elapsed::Over(secs as u32));
    if have(wh) {
        // mWh below 1 Wh, kWh from 1000 Wh, five digits.
        let (unit, scale, decimals) = energy_format(wh);
        let (value, display_raw) = native(wh, scale, decimals);
        out.push(AuxValue {
            label: Cow::Borrowed("Energy"),
            value,
            unit: Cow::Borrowed(unit),
            display_raw,
            // One timer runs for Wh and VAh alike: the page's Reset Wh
            // clears both with the time.
            elapsed_secs: energy_secs,
        });
    }
    // The page blanks PF, S, Q and f in the DC method (spec §10); the reply
    // still carries PF, S and Q there — PF as the sign of P, S and Q at the
    // noise level — and f as a +9.91E37 no-value, so the host leaves all
    // four out of a DC reading, as it leaves out any no-value. VAh stays:
    // the side column shows it in DC and AC, and in AC+DC a tap on the main
    // value does.
    // A coupling word we do not know (None) reads as not-DC: PF, S and Q
    // show, AC's set; the report on the word asks for it to be added.
    let dc = coupling == Some(PowerCoupling::Dc);
    if !dc {
        out.extend(have(pf).then(|| aux("PF", native(pf, 1.0, 3), "")));
        // S's size picks the unit and the digits of S and Q both.
        let (scale, s_unit, q_unit, digits) = if s < 1.0 {
            (1e-3, "mVA", "mvar", 3)
        } else {
            (1.0, "VA", "var", 4)
        };
        out.extend(have(s).then(|| aux("Apparent power", sig(s, scale, digits), s_unit)));
        out.extend(have(q).then(|| aux("Reactive power", sig(q, scale, digits), q_unit)));
        // kHz from 1000 Hz, as the page: it has no MHz step. No value at 0.
        if have(f) && f > 0.0 {
            let (unit, scale) = if f >= 1000.0 {
                ("kHz", 1e3)
            } else {
                ("Hz", 1.0)
            };
            out.push(aux("Frequency", sig(f, scale, 3), unit));
        }
    }
    // The side column's own rule (`ui_power`): five digits under a fixed
    // VAh label — not the energy box's formatter, whose mWh/kVAh steps
    // serve the main readout's fallback that the host does not show.
    if have(vah) {
        let mut vah = aux("Apparent energy", sig(vah, 1.0, 5), "VAh");
        vah.elapsed_secs = energy_secs;
        out.push(vah);
    }
    out.extend(have(burden_v).then(|| aux("Burden voltage", sig(burden_v, 1.0, 4), "V")));
    // The page's parts lines in AC+DC coupling: under P, V and I it shows
    // the DC part beside the AC one. The reply carries the DC parts but not
    // the AC ones; the firmware composes the totals as V = hypot(V_ac,
    // V_dc), I = hypot(I_ac, I_dc), P = P_ac + V_dc·I_dc (spec §10), so the
    // AC parts derive from the totals and the DC parts. Exact with At load
    // off. With At load on (`POW:BURD:STAT?` 1) the DC parts stay the raw
    // readings, so the host sends no parts rather than wrong ones.
    if coupling == Some(PowerCoupling::AcDc) && !burden_state.unwrap_or(false) {
        if have(vdc)
            && have(idc)
            && let Some((unit, scale, decimals)) = power_format(voltage_range, current_range)
        {
            out.push(aux("DC power", native(vdc * idc, scale, decimals), unit));
            if have(p) {
                out.push(aux(
                    "AC power",
                    native(p - vdc * idc, scale, decimals),
                    unit,
                ));
            }
        }
        out.extend(have(vdc).then(|| aux("DC V", native(vdc, 1.0, v_decimals), "V")));
        if have(v) && have(vdc) {
            let ac = (v * v - vdc * vdc).max(0.0).sqrt();
            out.push(aux("AC V", native(ac, 1.0, v_decimals), "V"));
        }
        out.extend(have(idc).then(|| aux("DC A", native(idc, i_scale, i_decimals), i_unit)));
        if have(i) && have(idc) {
            let ac = (i * i - idc * idc).max(0.0).sqrt();
            out.push(aux("AC A", native(ac, i_scale, i_decimals), i_unit));
        }
    }
    out
}

/// The fields of a quoted `CONFigure?` reply: the function, and the
/// numeric range, resolution and AUTO/MAN state when the reply carries them.
struct Configured<'a> {
    /// The function word as sent, for a report when it is one we do not
    /// know.
    word: &'a str,
    /// `None` for a word outside the spec: the poll reads on and reports it,
    /// as it does for an unknown range; a command refuses it.
    function: Option<Function>,
    range: Option<f64>,
    /// The power meter's second `CONFigure?` range (its current channel).
    second_range: Option<f64>,
    resolution: Option<f64>,
    auto: Option<bool>,
}

/// Parse the quoted `CONFigure?` reply.
fn parse_conf(field: &str) -> Result<Configured<'_>> {
    let text = field.trim();
    let text = match text.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"').ok_or_else(|| {
            Error::invalid_response_msg(format!("{ID}: CONFigure? reply has no closing quote"))
        })?,
        None => text,
    };
    let text = text.trim();
    let mut parts = text.split_whitespace();
    let word = parts.next().ok_or_else(|| {
        Error::invalid_response_msg(format!("{ID}: CONFigure? reply names no function"))
    })?;
    let function = Function::from_scpi_word(word);
    let Some(rest) = parts.next() else {
        return Ok(Configured {
            word,
            function,
            range: None,
            second_range: None,
            resolution: None,
            auto: None,
        });
    };
    let mut fields = rest.split(',');
    let first = fields.next().unwrap_or("").trim();
    if first.eq_ignore_ascii_case("AUTO") {
        return Ok(Configured {
            word,
            function,
            range: None,
            second_range: None,
            resolution: None,
            auto: Some(true),
        });
    }
    if first.eq_ignore_ascii_case("MAN") || first.eq_ignore_ascii_case("MANUAL") {
        return Ok(Configured {
            word,
            function,
            range: None,
            second_range: None,
            resolution: None,
            auto: Some(false),
        });
    }
    if first.eq_ignore_ascii_case("DEF") || first.is_empty() {
        return Ok(Configured {
            word,
            function,
            range: None,
            second_range: None,
            resolution: None,
            auto: None,
        });
    }
    let value: f64 = first.parse().map_err(|_| {
        Error::invalid_response_msg(format!("{ID}: range {first:?} is not a number"))
    })?;
    if !value.is_finite() {
        return Err(Error::invalid_response_msg(format!(
            "{ID}: range {first:?} is not finite"
        )));
    }
    let second = fields.next().map(str::trim).filter(|s| !s.is_empty());
    let (second_range, resolution) = if function == Some(Function::Power) {
        let current_range = match second {
            Some(text) if !text.eq_ignore_ascii_case("AUTO") => {
                let current: f64 = text.parse().map_err(|_| {
                    Error::invalid_response_msg(format!(
                        "{ID}: power current range {text:?} is not a number"
                    ))
                })?;
                current.is_finite().then_some(current)
            }
            _ => None,
        };
        (current_range, None)
    } else {
        let resolution = match second {
            Some(text) => {
                let resolution: f64 = text.parse().map_err(|_| {
                    Error::invalid_response_msg(format!(
                        "{ID}: resolution {text:?} is not a number"
                    ))
                })?;
                resolution.is_finite().then_some(resolution)
            }
            None => None,
        };
        (None, resolution)
    };
    Ok(Configured {
        word,
        function,
        range: Some(value),
        second_range,
        resolution,
        auto: Some(false),
    })
}

/// Parse a `POW:VOLT:RANG?` or `POW:CURR:RANG?` reply: `AUTO,<range>` or
/// `MAN,<range>`, both in SI units.
fn parse_power_range(field: &str) -> Result<Option<f64>> {
    let field = field.trim();
    let (state, value) = field.split_once(',').ok_or_else(|| {
        Error::invalid_response_msg(format!(
            "{ID}: power range {field:?} has no state and value"
        ))
    })?;
    let value = parse_number(value.trim(), ID)?;
    match state.trim().to_ascii_uppercase().as_str() {
        "AUTO" | "MAN" | "MANUAL" => Ok(Some(value)),
        other => Err(Error::invalid_response_msg(format!(
            "{ID}: power range state {other:?}, expected AUTO or MAN"
        ))),
    }
}

/// Parse one reading: an NR3 number, or one of the two SCPI sentinels
/// (spec §2).
fn parse_reading(field: &str) -> Result<MeasuredValue> {
    let value = parse_number(field, ID)?;
    let magnitude = value.abs();
    if magnitude >= 9.905e37 {
        return Ok(MeasuredValue::NoReading("----"));
    }
    if magnitude >= 9.895e37 {
        return Ok(MeasuredValue::Overload);
    }
    Ok(MeasuredValue::Normal(value))
}

/// Every label the family builds, for [`crate::text::all_texts`].
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    use crate::text::TextKind;
    let by = devices::OPENDM40.id;
    for function in Function::ALL {
        out.add(TextKind::Mode, function.mode_label('C'), by);
        if function == Function::Temperature {
            out.add(TextKind::Mode, function.mode_label('F'), by);
        }
        if function == Function::Power {
            for &(_, _, label, _) in &POWER_COUPLINGS {
                out.add(TextKind::Mode, label, by);
            }
        }
        for rung in function.ranges() {
            out.add(TextKind::Range, rung.label, by);
        }
    }
    out.add(TextKind::Range, AUTO_RANGE_LABEL, by);
    out.add(TextKind::Aux, BURDEN, by);
    for label in [
        "Voltage",
        "Current",
        "Frequency",
        "PF",
        "DC V",
        "DC A",
        "AC V",
        "AC A",
        "DC power",
        "AC power",
        "Energy",
        "Apparent power",
        "Reactive power",
        "Apparent energy",
    ] {
        out.add(TextKind::Aux, label, by);
    }
}

/// Every unit a reading of this family can carry.
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    out.insert("");
    for function in Function::ALL {
        out.insert(function.unit('C'));
        if function == Function::Temperature {
            out.insert(function.unit('F'));
        }
        for rung in function.ranges() {
            out.insert(rung.unit);
        }
    }
    out.insert("kHz");
    out.insert("MHz");
    out.insert("mW");
    out.insert("kW");
    for unit in [
        "VA", "var", "Wh", "VAh", "µVA", "µvar", "µWh", "µVAh", "mVA", "mvar", "mWh", "mVAh",
        "kVA", "kvar", "kWh", "kVAh", "MVA", "Mvar", "MWh", "MVAh", "GVA", "Gvar", "GWh", "GVAh",
    ] {
        out.insert(unit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::test_support::{
        assert_driver_contract, assert_extractor_survives, snapshot,
    };
    use crate::protocol::unrecognised::capture_reports;
    use crate::transport::mock::MockTransport;

    fn reply(conf: &str, reading: &str) -> Vec<u8> {
        format!(
            "\"{conf}\";C;1;1;1;1;1;0;{reading};AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n"
        )
        .into_bytes()
    }

    fn proto() -> OpenDm40Protocol {
        OpenDm40Protocol::new()
    }

    #[test]
    fn a_dc_voltage_reply_parses_to_a_reading() {
        let m = proto()
            .parse_payload(&reply("VOLT +6.000000E+00,+1.000000E-05", "+1.234567E+00"))
            .unwrap();
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.unit, "V");
        assert_eq!(m.range_label, "6V");
        assert_eq!(m.mode_raw, Function::DcV.id());
        assert_eq!(m.range_raw, 3);
        assert!(m.flags.auto_range);
        // The 6 V rung's 1e-5 V resolution rounds the reading to 5 decimals.
        assert_eq!(m.display_raw.as_deref(), Some("1.23457"));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 1.23457).abs() < 1e-6));
    }

    #[test]
    fn every_function_maps_to_its_label_and_unit() {
        for (word, mode, unit) in [
            ("VOLT", "DC V", "V"),
            ("VOLT:AC", "AC V", "V"),
            ("VOLT:ACDC", "AC+DC V", "V"),
            ("VOLT:AUTO", "AUTO V", "V"),
            ("CURR", "DC A", "A"),
            ("CURR:AC", "AC A", "A"),
            ("CURR:ACDC", "AC+DC A", "A"),
            ("CURR:AUTO", "AUTO A", "A"),
            ("RES", "Ω", "Ω"),
            ("CONT", "Continuity", "Ω"),
            ("DIOD", "Diode", "V"),
            ("CAP", "Capacitance", "F"),
            ("FREQ", "Frequency", "Hz"),
            ("TEMP", "°C", "°C"),
            // The generic payload's appended 6 V × 600 µA ranges make power
            // show mW; its coupling field answers DC.
            ("POW", "DC Power", "mW"),
        ] {
            let payload = format!(
                "\"{word} +6.000000E+00\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n"
            );
            let m = proto().parse_payload(payload.as_bytes()).unwrap();
            assert_eq!((m.mode.as_ref(), m.unit.as_ref()), (mode, unit), "{word}");
        }
    }

    #[test]
    fn a_statistics_session_sets_the_record_flag() {
        let m = proto()
            .parse_payload(
                b"\"VOLT +6.000000E+00,+1.000000E-05\";C;1;1;1;1;1;1;+1.234567E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
            )
            .unwrap();
        assert!(m.flags.record);
        let off = proto()
            .parse_payload(
                b"\"VOLT +6.000000E+00,+1.000000E-05\";C;1;1;1;1;1;0;+1.234567E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
            )
            .unwrap();
        assert!(!off.flags.record);
        // The old eight-field reply (without the session query) is refused.
        assert!(
            proto()
                .parse_payload(b"\"VOLT +6.000000E+00,+1.000000E-05\";C;1;1;1;1;1;+1.234567E+00\n")
                .is_err()
        );
    }

    #[test]
    fn a_current_reading_carries_its_burden_voltage() {
        let current = |burden: &str| {
            format!(
                "\"CURR +6.000000E-02,+1.000000E-06\";F;1;1;1;1;1;0;-9.988334E-03;AUTO,+6.000000E+00;AUTO,+6.000000E-04;{burden};DC;0\n"
            )
        };
        // 2026-12-27, our DM40C over USBTMC: 9.99 mA on the 60 mA range,
        // the meter showing -4.99 mV.
        let m = proto()
            .parse_payload(current("-4.994167E-03").as_bytes())
            .unwrap();
        let [burden] = m.aux_values.as_slice() else {
            panic!("{:?}", m.aux_values);
        };
        assert_eq!(burden.label, "Burden voltage");
        assert_eq!(
            (burden.unit.as_ref(), burden.display_raw.as_deref()),
            ("mV", Some("-4.99"))
        );
        assert!(matches!(burden.value, MeasuredValue::Normal(v) if (v + 4.99).abs() < 1e-9));
        // Three significant digits, trailing zero kept.
        assert_eq!(
            proto()
                .parse_payload(current("+5.900000E-03").as_bytes())
                .unwrap()
                .aux_values[0]
                .display_raw
                .as_deref(),
            Some("5.90")
        );
        // Volts from 1 V up.
        let m = proto()
            .parse_payload(current("+1.200000E+00").as_bytes())
            .unwrap();
        assert_eq!(
            (
                m.aux_values[0].unit.as_ref(),
                m.aux_values[0].display_raw.as_deref()
            ),
            ("V", Some("1.20"))
        );
        // The no-reading number is the overload number: no sub-value, and
        // never an OL the meter may not be showing.
        for none in ["+9.9E37", "+9.90000000E+37"] {
            let m = proto().parse_payload(current(none).as_bytes()).unwrap();
            assert!(m.aux_values.is_empty(), "{none}");
        }
        // Only the current functions have one.
        let m = proto()
            .parse_payload(&super::tests::reply(
                "VOLT +6.000000E+00,+1.000000E-05",
                "+1.234567E+00",
            ))
            .unwrap();
        assert!(m.aux_values.is_empty());
    }

    #[test]
    fn a_power_reading_carries_the_meters_other_values() {
        // 2026-12-27, our DM40C over USBTMC, DC coupling, leads open. The
        // host leaves PF, S and Q out of a DC reading (spec §10), and shows
        // every value in the page's own digits, which the noise-level
        // energy, VAh and burden round to zero.
        let all = "+1.423973E-09,+1.423973E-09,+0.000000E+00,+1.000000E+00,+1.424000E-02,+1.111559E-07,+9.91000000E+37,+2.213170E-09,+1.016000E+03,+1.423973E-02,+1.111559E-07,+2.958581E-08,+5.279905E-06";
        let reply = |coupling: &str| {
            format!(
                "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.423973E-09;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;{all};{coupling};0\n"
            )
        };
        let m = proto().parse_payload(reply("DC").as_bytes()).unwrap();
        let shown: Vec<(&str, &str, &str)> = m
            .aux_values
            .iter()
            .map(|a| {
                (
                    a.label.as_ref(),
                    a.display_raw.as_deref().unwrap_or(""),
                    a.unit.as_ref(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("Voltage", "0.0142", "V"),
                ("Current", "0.11", "µA"),
                ("Energy", "0.0000", "mWh"),
                ("Apparent energy", "0.0000", "VAh"),
                ("Burden voltage", "0.000", "V"),
            ]
        );
        // The energies' time is the meter's one timer.
        assert_eq!(m.aux_values[2].elapsed_secs, Some(Elapsed::Over(1016)));
        assert_eq!(m.aux_values[3].elapsed_secs, Some(Elapsed::Over(1016)));
        // AC+DC coupling adds the DC parts and derives the AC ones; no
        // field, none of it.
        let m = proto().parse_payload(reply("ACDC").as_bytes()).unwrap();
        let labels: Vec<&str> = m.aux_values.iter().map(|a| a.label.as_ref()).collect();
        assert_eq!(
            labels[8..],
            ["DC power", "AC power", "DC V", "AC V", "DC A", "AC A"]
        );
        // A 60 MHz frequency, in AC coupling, in the unit the meter shows:
        // kHz, with no MHz step, three digits.
        let all_hf = all.replace(
            "+9.91000000E+37,+2.213170E-09",
            "+2.000000E+07,+2.213170E-09",
        );
        let reply = format!(
            "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.423973E-09;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;{all_hf};AC;0\n"
        );
        let m = proto().parse_payload(reply.as_bytes()).unwrap();
        let freq = m
            .aux_values
            .iter()
            .find(|a| a.label == "Frequency")
            .unwrap();
        assert_eq!(
            (freq.display_raw.as_deref(), freq.unit.as_ref()),
            (Some("20000"), "kHz")
        );

        let without = b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.423973E-09;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n";
        let m = proto().parse_payload(&without[..]).unwrap();
        assert!(m.aux_values.is_empty());
    }

    #[test]
    fn an_acdc_power_reading_derives_the_ac_parts() {
        // The page's parts lines: the reply carries the totals and the DC
        // parts, and the firmware composes the totals as V = hypot(V_ac,
        // V_dc), I = hypot(I_ac, I_dc), P = P_ac + V_dc·I_dc — so the AC
        // parts derive: 5 V total, 3 V DC → 4 V AC, I likewise, 25 W total
        // with 3 V · 3 A DC → 16 W AC (spec §10).
        let payload = "\"POW +6.000000E+00,+1.000000E+01\";C;1;1;1;1;1;0;+2.500000E+01;MAN,+6.000000E+00;MAN,+1.000000E+01;+9.9E37;+2.500000E+01,+2.500000E+01,+0.0,+1.0,+5.000000E+00,+5.000000E+00,+4.999000E+01,+1.0E-14,+0.0,+3.000000E+00,+3.000000E+00,+2.500000E+01,+9.9E37;ACDC;0\n";
        let m = proto().parse_payload(payload.as_bytes()).unwrap();
        // Every sub-value present: the count the profile promises the CSV
        // layout, which truncates past it.
        assert_eq!(m.aux_values.len(), proto().profile().max_aux_values);
        let part = |label: &str| {
            m.aux_values
                .iter()
                .find(|a| a.label == label)
                .map(|a| (a.display_raw.as_deref().unwrap(), a.unit.as_ref()))
        };
        assert_eq!(part("DC power"), Some(("9.000", "W")));
        assert_eq!(part("AC power"), Some(("16.000", "W")));
        assert_eq!(part("DC V"), Some(("3.0000", "V")));
        assert_eq!(part("AC V"), Some(("4.0000", "V")));
        assert_eq!(part("DC A"), Some(("3.000", "A")));
        assert_eq!(part("AC A"), Some(("4.000", "A")));
        // The AC part of a purely DC signal clamps to zero rather than a
        // square root of a negative.
        let payload = payload.replace("+5.000000E+00,+5.000000E+00", "+3.000000E+00,+3.000000E+00");
        let m = proto().parse_payload(payload.as_bytes()).unwrap();
        let ac_v = m.aux_values.iter().find(|a| a.label == "AC V").unwrap();
        assert_eq!(ac_v.display_raw.as_deref(), Some("0.0000"));
        // A DC part that is not measured: no parts of that channel.
        let payload = payload.replace(
            "+3.000000E+00,+3.000000E+00,+2.500000E+01",
            "+9.91000000E+37,+9.91000000E+37,+2.500000E+01",
        );
        let m = proto().parse_payload(payload.as_bytes()).unwrap();
        let labels: Vec<&str> = m.aux_values.iter().map(|a| a.label.as_ref()).collect();
        for gone in ["DC power", "AC power", "DC V", "AC V", "DC A", "AC A"] {
            assert!(!labels.contains(&gone), "{gone} without its DC part");
        }
    }

    #[test]
    fn with_at_load_on_a_power_reading_sends_no_parts() {
        // At load (POW:BURD:STAT? 1) reports the load's V and P — V − I·R,
        // P − I²·R — while the DC parts stay the raw readings, so the six
        // parts would not be the page's and the reading sends none. Off,
        // they are there.
        let payload = |burden: &str| {
            format!(
                "\"POW +6.000000E+00,+1.000000E+01\";C;1;1;1;1;1;0;+2.500000E+01;MAN,+6.000000E+00;MAN,+1.000000E+01;+9.9E37;+2.500000E+01,+2.500000E+01,+0.0,+1.0,+5.000000E+00,+5.000000E+00,+4.999000E+01,+1.0E-14,+0.0,+3.000000E+00,+3.000000E+00,+2.500000E+01,+9.9E37;ACDC;{burden}\n"
            )
        };
        let parts = |burden: &str| -> Vec<String> {
            proto()
                .parse_payload(payload(burden).as_bytes())
                .unwrap()
                .aux_values
                .iter()
                .map(|v| v.label.to_string())
                .collect()
        };
        assert!(
            parts("1")
                .iter()
                .all(|l| !l.starts_with("DC ") && !l.starts_with("AC ")),
            "{:?}",
            parts("1")
        );
        for part in ["DC power", "AC power", "DC V", "AC V", "DC A", "AC A"] {
            assert!(
                parts("0").contains(&part.to_string()),
                "{part} with At load off"
            );
        }
    }

    #[test]
    fn a_burden_state_outside_1_or_0_is_refused() {
        let payload = |state: &str| {
            format!(
                "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;{state}\n"
            )
        };
        let m = proto().parse_payload(payload("1").as_bytes()).unwrap();
        assert_eq!(m.mode.as_ref(), "DC Power");
        let err = proto()
            .parse_payload(payload("ON").as_bytes())
            .unwrap_err()
            .to_string();
        assert!(err.contains("burden state"), "{err}");
    }

    #[test]
    fn an_unknown_coupling_word_reads_on() {
        // The coupling is the meter's menu state; a word we do not know must
        // not fail the reading. It is reported, a DC V
        // reading keeps its mode, and a power reading falls back to the bare
        // Power label.
        let payload = |conf: &str, coupling: &str| {
            format!(
                "\"{conf}\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;{coupling};0\n"
            )
        };
        let (m, reports) = capture_reports(|| {
            proto()
                .parse_payload(payload("VOLT +6.000000E+00,+1.000000E-05", "XY").as_bytes())
                .unwrap()
        });
        assert_eq!(m.mode.as_ref(), "DC V");
        assert!(!reports.is_empty(), "no report for the coupling word");
        let (m, reports) = capture_reports(|| {
            proto()
                .parse_payload(payload("POW AUTO,AUTO", "XY").as_bytes())
                .unwrap()
        });
        assert!(!reports.is_empty());
        assert_eq!(m.mode.as_ref(), "Power");
        assert!(m.aux_values.is_empty());
    }

    #[test]
    fn the_energy_takes_the_units_digits_by_its_size() {
        // The firmware's energy_format: mWh below 1 Wh, kWh from 1000 Wh,
        // five digits. The scale is the unit's size — handing the
        // firmware's multipliers to a division read 0.1234 Wh as 0.00 mWh
        // and 1500 Wh as 1500000.0000 kWh. 999.996 is the carry into six digits; 999.995
        // is a tie f64 rounds down where the firmware's f32 rounds up (the
        // sig_text note).
        for (wh, text, want_unit) in [
            (0.1234, "123.40", "mWh"),
            (-0.9999, "-999.90", "mWh"),
            (0.9999, "999.90", "mWh"),
            (1.0, "1.0000", "Wh"),
            (34.775, "34.775", "Wh"),
            (999.99, "999.99", "Wh"),
            (999.996, "1000.00", "Wh"),
            (1500.0, "1.5000", "kWh"),
        ] {
            let (unit, scale, decimals) = energy_format(wh);
            assert_eq!(unit, want_unit, "{wh}");
            let (_, raw) = format_native(MeasuredValue::Normal(wh), scale, decimals);
            assert_eq!(raw.as_deref(), Some(text), "{wh}");
        }
    }

    #[test]
    fn readings_use_the_meters_native_units_and_digits() {
        let cases = [
            // (CONFigure?, reading, mode, unit, display, value)
            (
                "VOLT +6.000000E-01,+1.000000E-05",
                "+2.500000E-01",
                "DC V",
                "mV",
                "250.00",
                250.0,
            ),
            (
                "CURR +6.000000E-03,+1.000000E-07",
                "-9.444900E-06",
                "DC A",
                "µA",
                "-9.4",
                -9.4,
            ),
            (
                "RES +6.000000E+03,+1.000000E+00",
                "+2.059973E+03",
                "Ω",
                "kΩ",
                "2.060",
                2.06,
            ),
            (
                "CAP +6.000000E-02,+1.000000E-06",
                "+1.234567E-05",
                "Capacitance",
                "µF",
                "12",
                12.0,
            ),
            (
                "TEMP +6.000000E+03,+1.000000E-01",
                "+2.120000E+01",
                "°C",
                "°C",
                "21.2",
                21.2,
            ),
        ];
        for (conf, reading, mode, unit, display, value) in cases {
            let m = proto().parse_payload(&reply(conf, reading)).unwrap();
            assert_eq!(m.mode, mode, "{conf}");
            assert_eq!(m.unit, unit, "{conf}");
            assert_eq!(m.display_raw.as_deref(), Some(display), "{conf}");
            assert!(
                matches!(m.value, MeasuredValue::Normal(v) if (v - value).abs() < 1e-9),
                "{conf}: {:?}",
                m.value
            );
        }
    }

    #[test]
    fn a_manual_power_range_uses_the_firmware_unit_and_digits() {
        for (conf, v, i, reading, unit, display) in [
            (
                "POW +6.000000E+00,+6.000000E-04",
                "MAN,+6.000000E+00",
                "MAN,+6.000000E-04",
                "+1.234567E-03",
                "mW",
                "1.2346",
            ),
            (
                "POW +6.000000E+02,+6.000000E-01",
                "MAN,+6.000000E+02",
                "MAN,+6.000000E-01",
                "-1.234567E+00",
                "W",
                "-1.23",
            ),
            (
                "POW +1.000000E+03,+1.000000E+01",
                "MAN,+1.000000E+03",
                "MAN,+1.000000E+01",
                "+4.784154E+03",
                "kW",
                "4.784",
            ),
        ] {
            let payload = format!("\"{conf}\";C;1;1;1;1;1;0;{reading};{v};{i};+9.9E37;DC;0\n");
            let m = proto().parse_payload(payload.as_bytes()).unwrap();
            assert_eq!(m.unit, unit, "{conf}");
            assert_eq!(m.display_raw.as_deref(), Some(display), "{conf}");
        }
    }

    #[test]
    fn an_auto_power_range_formats_with_the_reported_ranges() {
        let payload = b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.730243E-09;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n";
        let m = proto().parse_payload(payload).unwrap();
        assert_eq!(
            (m.unit.as_ref(), m.display_raw.as_deref()),
            ("mW", Some("0.0000"))
        );
        assert!(matches!(m.value, MeasuredValue::Normal(v) if v == 0.0));
        let payload = b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.234567E-03;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n";
        let m = proto().parse_payload(payload).unwrap();
        assert_eq!(
            (m.unit.as_ref(), m.display_raw.as_deref()),
            ("mW", Some("1.2346"))
        );
    }

    /// A reading that rounds to zero from below shows no sign, as on the
    /// meter; a real negative reading keeps it.
    #[test]
    fn a_rounded_zero_has_no_sign() {
        for (conf, reading, unit, digits) in [
            (
                "CURR:AC +6.000000E-04,+1.000000E-08",
                "-2.000000E-09",
                "µA",
                "0.00",
            ),
            (
                "VOLT:AC +6.000000E+00,+1.000000E-04",
                "-3.000000E-05",
                "V",
                "0.0000",
            ),
        ] {
            let m = proto().parse_payload(&reply(conf, reading)).unwrap();
            assert_eq!(m.display_raw.as_deref(), Some(digits), "{conf}");
            assert_eq!(m.unit.as_ref(), unit);
            assert!(matches!(m.value, MeasuredValue::Normal(v) if v == 0.0));
        }
        let m = proto()
            .parse_payload(&reply("CURR +6.000000E-03,+1.000000E-07", "-9.444900E-06"))
            .unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("-9.4"));
        // A range with whole-number digits goes the same way.
        assert_eq!(unsigned_zero(-0.0, "-0".into()), (0.0, "0".to_string()));
        assert_eq!(unsigned_zero(-3.0, "-3".into()), (-3.0, "-3".to_string()));
    }

    #[test]
    fn a_temperature_ignores_a_stale_configure_resolution() {
        let m = proto()
            .parse_payload(&reply("TEMP +6.000000E+00,+1.000000E-04", "+2.123400E+01"))
            .unwrap();
        assert_eq!(
            (m.unit.as_ref(), m.display_raw.as_deref()),
            ("°C", Some("21.2"))
        );
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 21.2).abs() < 1e-9));
    }

    #[test]
    fn a_frequency_range_picks_its_prefix() {
        let khz = proto()
            .parse_payload(&reply("FREQ +6.000000E+04,+1.000000E+00", "+5.012345E+04"))
            .unwrap();
        assert_eq!(
            (khz.unit.as_ref(), khz.display_raw.as_deref()),
            ("kHz", Some("50.123"))
        );
        let mhz = proto()
            .parse_payload(&reply("FREQ +6.000000E+06,+1.000000E+02", "+5.012345E+06"))
            .unwrap();
        assert_eq!(
            (mhz.unit.as_ref(), mhz.display_raw.as_deref()),
            ("MHz", Some("5.0123"))
        );
    }

    #[test]
    fn a_sample_answering_an_earlier_poll_decodes_with_its_own_query() {
        let nine = "CONF?;UNIT:TEMP?;VOLT:RANG:AUTO?;CURR:RANG:AUTO?;RES:RANG:AUTO?;CAP:RANG:AUTO?;FREQ:RANG:AUTO?;CALC:AVER:STAT?;READ?";
        let sample = b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.000000E+00\n";
        let m = proto().parse_recorded(sample, Some(nine)).unwrap();
        assert_eq!(m.mode, "Power");
        // Without that query the live poll expects its power ranges.
        assert!(proto().parse_recorded(sample, None).is_err());
        // A sample with no query recorded reads as answering today's poll.
        assert!(
            proto()
                .parse_recorded(&reply("POW AUTO,AUTO", "+1.0E+00"), None)
                .is_ok()
        );
    }

    #[test]
    fn a_recorded_query_decides_the_reply_layout() {
        let p = proto();
        let m = p
            .parse_recorded(
                b"+1.234567E+00;F;1;\"VOLT +6.000000E+00,+1.000000E-05\"\n",
                Some("READ?;UNIT:TEMP?;VOLT:RANG:AUTO?;CONF?"),
            )
            .unwrap();
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.display_raw.as_deref(), Some("1.23457"));
        assert!(!m.flags.record);
        assert!(p.parse_recorded(b"x\n", Some("BOGUS?")).is_err());
        // No recorded query: the live poll.
        assert!(
            p.parse_recorded(&reply("VOLT +6.000000E+00", "+1.0E+00"), None)
                .is_ok()
        );
        assert!(p.parse_recorded(b"+1.234567E+00;F;1;x\n", None).is_err());
    }

    #[test]
    fn a_serial_is_redacted_from_idn_frames() {
        let serial = "0123456789ABCDEF01234567";
        let idn = format!("Alientek,DM40C,{serial},opendm40 0.4.1\n");
        assert_eq!(
            proto().redact_capture_frame(idn.as_bytes()),
            b"Alientek,DM40C,0,opendm40 0.4.1\n"
        );
        let poll = b"\"VOLT +6.000000E+00\";C;1\n";
        assert_eq!(proto().redact_capture_frame(poll), poll);
    }

    #[test]
    fn a_fahrenheit_temperature_reports_its_own_unit() {
        let m = proto()
            .parse_payload(
                b"\"TEMP\";F;1;1;1;1;1;0;+2.120000E+01;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
            )
            .unwrap();
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("°F", "°F"));
    }

    #[test]
    fn the_sentinels_are_overload_and_no_reading() {
        let ol = proto()
            .parse_payload(&reply(
                "VOLT +6.000000E+00,+1.000000E-05",
                "+9.90000000E+37",
            ))
            .unwrap();
        assert!(matches!(ol.value, MeasuredValue::Overload));
        let none = proto()
            .parse_payload(&reply(
                "VOLT +6.000000E+00,+1.000000E-05",
                "+9.91000000E+37",
            ))
            .unwrap();
        assert!(matches!(none.value, MeasuredValue::NoReading("----")));
    }

    #[test]
    fn a_manual_range_comes_from_the_auto_query() {
        let payload = b"\"VOLT +6.000000E+00,+1.000000E-05\";C;0;1;1;1;1;0;+1.234567E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n";
        let m = proto().parse_payload(payload).unwrap();
        assert!(!m.flags.auto_range);
        let choices = proto().choices(Setting::Range, &m);
        assert_eq!(
            choices.iter().map(|c| c.label.as_ref()).collect::<Vec<_>>(),
            ["Auto", "60mV", "600mV", "6V", "60V", "600V", "1000V"]
        );
        assert!(choices.iter().any(|c| c.id == 3 && c.current));
        assert!(!choices[0].current);
    }

    #[test]
    fn all_modes_appear_in_the_mode_choices() {
        let m = proto()
            .parse_payload(&reply("VOLT +6.000000E+00,+1.000000E-05", "+1.000000E+00"))
            .unwrap();
        let choices = proto().choices(Setting::Mode, &m);
        assert_eq!(choices.len(), Function::ALL.len() + 3);
        assert!(choices.iter().any(|c| c.label == "DC V" && c.current));
        assert!(choices.iter().any(|c| c.label == "DC Power"));
        assert!(choices.iter().any(|c| c.label == "AC Power"));
        assert!(choices.iter().any(|c| c.label == "AC+DC Power"));
        assert!(choices.iter().any(|c| c.label == "°C" && !c.current));
        assert!(choices.iter().any(|c| c.label == "°F" && !c.current));
    }

    #[test]
    fn a_dc_power_reading_leaves_the_ac_quantities_out() {
        // The reply carries PF, S and Q in DC coupling too — PF reads 1
        // here — but the page blanks them in the DC method, so the reading
        // leaves them out; AC and AC+DC keep them (spec §10).
        let payload = |coupling: &str| {
            format!(
                "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;+1.0E-09,+1.0E-09,+0.0,+1.0,+1.0E-09,+1.0E-09,+9.91000000E+37,+1.0E-14,+0.0,+1.0E-09,+1.0E-09,+1.0E-14,+0.0;{coupling};0\n"
            )
        };
        let labels = |coupling: &str| -> Vec<String> {
            proto()
                .parse_payload(payload(coupling).as_bytes())
                .unwrap()
                .aux_values
                .iter()
                .map(|v| v.label.to_string())
                .collect()
        };
        let dc = labels("DC");
        for gone in ["PF", "Apparent power", "Reactive power", "Frequency"] {
            assert!(!dc.contains(&gone.to_string()), "{gone} in DC");
        }
        for kept in [
            "Voltage",
            "Current",
            "Energy",
            "Apparent energy",
            "Burden voltage",
        ] {
            assert!(dc.contains(&kept.to_string()), "{kept} not in DC");
        }
        for coupling in ["AC", "ACDC"] {
            let labels = labels(coupling);
            for kept in ["PF", "Apparent power", "Reactive power"] {
                assert!(
                    labels.contains(&kept.to_string()),
                    "{kept} not in {coupling}"
                );
            }
        }
    }

    #[test]
    fn the_power_couplings_mark_the_live_one() {
        let payload = |coupling: &str| {
            format!(
                "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;+1.0E-09,+1.0E-09,+0.0,+1.0,+1.0E-09,+1.0E-09,+9.91000000E+37,+1.0E-14,+0.0,+1.0E-09,+1.0E-09,+1.0E-14,+0.0;{coupling};0\n"
            )
        };
        for (field, label) in [
            ("DC", "DC Power"),
            ("AC", "AC Power"),
            ("ACDC", "AC+DC Power"),
        ] {
            let m = proto().parse_payload(payload(field).as_bytes()).unwrap();
            assert_eq!(m.mode, label);
            let choices = proto().choices(Setting::Mode, &m);
            let live = choices.iter().find(|c| c.current).unwrap();
            assert_eq!(live.label, label, "{field}");
            assert_eq!(choices.iter().filter(|c| c.current).count(), 1);
        }
    }

    #[test]
    fn temperature_choices_follow_the_meter_unit() {
        let f = proto()
            .parse_payload(
                b"\"TEMP\";F;1;1;1;1;1;0;+2.120000E+01;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
            )
            .unwrap();
        let choices = proto().choices(Setting::Mode, &f);
        assert!(choices.iter().any(|c| c.label == "°F" && c.current));
        assert!(choices.iter().any(|c| c.label == "°C" && !c.current));
        let c = proto()
            .parse_payload(
                b"\"TEMP\";C;1;1;1;1;1;0;+1.000000E+01;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
            )
            .unwrap();
        let choices = proto().choices(Setting::Mode, &c);
        assert!(choices.iter().any(|c| c.label == "°C" && c.current));
        assert!(choices.iter().any(|c| c.label == "°F" && !c.current));
    }

    #[test]
    fn selecting_temperature_sends_its_unit() {
        for (id, unit) in [(Function::Temperature.id(), "C"), (TEMPERATURE_F_ID, "F")] {
            let no_error = b"0,\"No error\"\n".to_vec();
            let mock = MockTransport::new(vec![no_error; 4]);
            let mut p = proto();
            p.select(&mock, Setting::Mode, id).unwrap();
            assert_eq!(
                mock.written.borrow().as_slice(),
                &[
                    b"SYST:ERR?\n".to_vec(),
                    b"CONF:TEMP\n".to_vec(),
                    b"SYST:ERR?\n".to_vec(),
                    b"SYST:ERR?\n".to_vec(),
                    format!("UNIT:TEMP {unit}\n").into_bytes(),
                    b"SYST:ERR?\n".to_vec(),
                ]
            );
        }
    }

    #[test]
    fn selecting_a_power_coupling_asks_where_the_meter_is() {
        // The cache says Power, the meter says DC V (a dial turn the host
        // missed): the CONFigure goes out before the coupling.
        let mock = MockTransport::new(vec![
            b"\"VOLT +6.000000E+00\"\n".to_vec(), // CONF?
            b"0,\"No error\"\n".to_vec(),         // drain before CONF:POW
            b"0,\"No error\"\n".to_vec(),         // after CONF:POW
            b"0,\"No error\"\n".to_vec(),         // drain before POW:COUP
            b"0,\"No error\"\n".to_vec(),         // after POW:COUP
        ]);
        let mut p = proto();
        p.last_function = Some(Function::Power);
        let id = POWER_COUPLINGS[2].1;
        p.select(&mock, Setting::Mode, id).unwrap();
        assert_eq!(
            mock.written.borrow().as_slice(),
            &[
                b"CONF?\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
                b"CONF:POW\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
                b"POW:COUP ACDC\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
            ]
        );
        assert_eq!(p.last_function, Some(Function::Power));
    }

    #[test]
    fn selecting_a_power_coupling_inside_the_power_meter_sends_only_the_coupling() {
        // A bare CONFigure resets the power meter's ranges (spec §5), so
        // when the meter is already there only the coupling goes out.
        let mock = MockTransport::new(vec![
            b"\"POW AUTO,AUTO\"\n".to_vec(), // CONF?
            b"0,\"No error\"\n".to_vec(),    // drain before POW:COUP
            b"0,\"No error\"\n".to_vec(),    // after POW:COUP
        ]);
        let mut p = proto();
        p.last_function = Some(Function::DcV);
        let id = POWER_COUPLINGS[1].1;
        p.select(&mock, Setting::Mode, id).unwrap();
        assert_eq!(
            mock.written.borrow().as_slice(),
            &[
                b"CONF?\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
                b"POW:COUP AC\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
            ]
        );
        assert_eq!(p.last_function, Some(Function::Power));
    }

    #[test]
    fn selecting_dc_power_from_another_function_sends_the_configure_first() {
        // DC carries the power function's own id, so it takes the same
        // CONFigure + coupling pair as the other couplings.
        let mock = MockTransport::new(vec![
            b"\"VOLT +6.000000E+00\"\n".to_vec(), // CONF?
            b"0,\"No error\"\n".to_vec(),         // drain before CONF:POW
            b"0,\"No error\"\n".to_vec(),         // after CONF:POW
            b"0,\"No error\"\n".to_vec(),         // drain before POW:COUP
            b"0,\"No error\"\n".to_vec(),         // after POW:COUP
        ]);
        let mut p = proto();
        p.last_function = Some(Function::Power);
        p.select(&mock, Setting::Mode, POWER_COUPLINGS[0].1)
            .unwrap();
        let written = mock.written.borrow();
        assert_eq!(&written[2], b"CONF:POW\n");
        assert_eq!(&written[5], b"POW:COUP DC\n");
        assert_eq!(p.last_function, Some(Function::Power));
    }

    #[test]
    fn a_refused_function_switch_stops_before_the_coupling() {
        let mock = MockTransport::new(vec![
            b"\"VOLT +6.000000E+00\"\n".to_vec(),     // CONF?
            b"0,\"No error\"\n".to_vec(),             // drain before CONF:POW
            b"-222,\"Data out of range\"\n".to_vec(), // CONF:POW refused
        ]);
        let mut p = proto();
        let err = p
            .select(&mock, Setting::Mode, POWER_COUPLINGS[2].1)
            .unwrap_err();
        assert!(matches!(err, Error::CommandRejected(_)));
        // The coupling is not sent after a refused CONFigure.
        assert!(
            mock.written
                .borrow()
                .iter()
                .all(|w| w.as_slice() != b"POW:COUP ACDC\n")
        );
    }

    #[test]
    fn an_unknown_power_coupling_id_is_refused() {
        let mock = MockTransport::new(vec![]);
        let mut p = proto();
        let err = p.select(&mock, Setting::Mode, 0x103).unwrap_err();
        assert!(matches!(
            err,
            Error::UnsupportedCommand(Unsupported::NoSuchChoice { .. })
        ));
        // Nothing went out: the id is refused before any I/O.
        assert!(mock.written.borrow().is_empty());
    }

    #[test]
    fn a_capacitance_6nf_reply_is_the_60nf_range() {
        let m = proto()
            .parse_payload(&reply("CAP +6.000000E-09,+1.000000E-12", "+0.000000E+00"))
            .unwrap();
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("Capacitance", "nF"));
        assert_eq!((&*m.range_label, m.range_raw), ("60nF", 1));
        let m = proto()
            .parse_payload(&reply("CAP +6.000000E-08,+1.000000E-12", "+0.000000E+00"))
            .unwrap();
        assert_eq!((&*m.range_label, m.range_raw), ("60nF", 1));
    }

    #[test]
    fn every_range_in_every_ladder_is_recognised() {
        for function in Function::ALL {
            for rung in function.ranges() {
                let payload = format!(
                    "\"{} {:E}\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
                    function.scpi_word(),
                    rung.value
                );
                let m = proto().parse_payload(payload.as_bytes()).unwrap();
                assert_eq!(
                    m.range_label,
                    rung.label,
                    "{} on {}",
                    function.scpi_word(),
                    rung.label
                );
            }
        }
        // Frequency is autorange only, but its CONFigure? still names a range.
        let m = proto()
            .parse_payload(&reply("FREQ +6.000000E+01,+1.000000E-01", "+1.000000E+06"))
            .unwrap();
        assert_eq!(
            (m.mode.as_ref(), m.range_label.as_ref()),
            ("Frequency", "Auto")
        );
    }

    #[test]
    fn malformed_replies_are_refused_without_panicking() {
        // Each case is a full eleven-field reply with one field at fault, so
        // it fails for that field and not for the count.
        let tail = ";AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n";
        for bad in [
            b"".as_slice(),
            b"not scpi\n",
            b"\"VOLT\";C\n",                       // two fields only
            b"\"VOLT\";X;1;1;1;1;1;0;+1.0E+00",    // temperature unit
            b"\"VOLT\";C;2;1;1;1;1;0;+1.0E+00",    // auto query not 0 or 1
            b"\"VOLT\";C;1;1;1;1;1;2;+1.0E+00",    // statistics not 0 or 1
            b"\"VOLT\";C;1;1;1;1;1;0;abc",         // reading not a number
            b"\"VOLT +x\";C;1;1;1;1;1;0;+1.0E+00", // range not a number
            b"\"VOLT;\"C;1;1;1;1;1;0;+1.0E+00",    // quote left open
        ] {
            let bad = [bad, tail.as_bytes()].concat();
            assert!(proto().parse_payload(&bad).is_err(), "{bad:?}");
        }
    }

    /// A function word outside the spec is reported, as an unknown range is,
    /// and the reading still comes through with no mode, unit or range
    /// claimed for it.
    #[test]
    fn an_unknown_function_is_reported_and_reads_on() {
        let (m, reports) = capture_reports(|| {
            proto()
                .parse_payload(&reply("NOPE +6.000000E+00", "+1.234567E+00"))
                .unwrap()
        });
        assert_eq!(
            (m.mode.as_ref(), m.unit.as_ref(), m.range_label.as_ref()),
            ("", "", "")
        );
        assert_eq!(m.mode_raw, 0);
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 1.234567).abs() < 1e-9));
        assert_eq!(reports, ["opendm40: unrecognised function: NOPE"]);
        // A command asked for the function refuses the same word.
        assert!(
            proto()
                .asked_function(&MockTransport::new(vec![b"\"NOPE\"\n".to_vec()]))
                .is_err()
        );
    }

    #[test]
    fn a_poll_writes_one_message_starting_with_cls() {
        let mock = MockTransport::new(vec![reply(
            "VOLT +6.000000E+00,+1.000000E-05",
            "+9.91000000E+37",
        )]);
        let m = proto().request_measurement(&mock).unwrap();
        assert!(matches!(m.value, MeasuredValue::NoReading("----")));
        // A sentinel queues "Data stale": the next poll's *CLS clears it, so
        // the poll reads nothing more.
        assert_eq!(
            mock.written.borrow().as_slice(),
            [format!("{POLL_MESSAGE}\n").into_bytes()]
        );
    }

    #[test]
    fn the_poll_message_fits_the_meters_limit() {
        assert!(POLL_MESSAGE.len() < 256, "{}", POLL_MESSAGE.len());
    }

    #[test]
    fn init_sends_only_cls() {
        let mock = MockTransport::new(vec![]);
        proto().init(&mock).unwrap();
        assert_eq!(mock.written.borrow().as_slice(), &[b"*CLS\n".to_vec()]);
    }

    #[test]
    fn a_set_drains_and_reads_the_error_queue() {
        let mock = MockTransport::new(vec![
            b"0,\"No error\"\n".to_vec(),             // drain before
            b"-222,\"Data out of range\"\n".to_vec(), // after set
        ]);
        let mut p = proto();
        let err = p
            .select(&mock, Setting::Mode, Function::DcV.id())
            .unwrap_err();
        assert!(matches!(err, Error::CommandRejected(_)));
        let written = mock.written.borrow();
        assert_eq!(written[0], b"SYST:ERR?\n");
        assert_eq!(written[1], b"CONF:VOLT:DC\n");
        assert_eq!(written[2], b"SYST:ERR?\n");
    }

    #[test]
    fn selecting_a_valid_range_sends_it_in_si_units() {
        // The function is asked live, never taken from the last reading.
        let mock = MockTransport::new(vec![
            b"\"VOLT +6.000000E+00,+1.000000E-05\"\n".to_vec(), // CONF?
            b"0,\"No error\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
        ]);
        let mut p = proto();
        p.last_function = Some(Function::DcA);
        p.select(&mock, Setting::Range, 3).unwrap();
        assert_eq!(
            mock.written.borrow().as_slice(),
            &[
                b"CONF?\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
                b"CONF:VOLT:DC 6\n".to_vec(),
                b"SYST:ERR?\n".to_vec(),
            ]
        );
    }

    #[test]
    fn minmax_toggles_the_statistics_session() {
        let mock = MockTransport::new(vec![
            b"0\n".to_vec(),              // CALC:AVER:STAT? off
            b"0,\"No error\"\n".to_vec(), // drain
            b"0,\"No error\"\n".to_vec(), // after set
            b"1\n".to_vec(),              // read-back after ON
        ]);
        let mut p = proto();
        p.send_command(&mock, command::MINMAX).unwrap();
        let written = mock.written.borrow();
        assert_eq!(written[0], b"CALC:AVER:STAT?\n");
        assert_eq!(written[1], b"SYST:ERR?\n");
        assert_eq!(written[2], b"CALC:AVER:STAT ON\n");
        assert_eq!(written[3], b"SYST:ERR?\n");
        assert_eq!(written[4], b"CALC:AVER:STAT?\n");
    }

    #[test]
    fn exit_minmax_stops_the_session_whatever_its_state() {
        let mock = MockTransport::new(vec![
            b"0,\"No error\"\n".to_vec(), // drain
            b"0,\"No error\"\n".to_vec(), // after set
            b"0\n".to_vec(),              // read-back
        ]);
        let mut p = proto();
        p.send_command(&mock, command::EXIT_MINMAX).unwrap();
        let written = mock.written.borrow();
        assert_eq!(written[1], b"CALC:AVER:STAT OFF\n");
        assert_eq!(written[3], b"CALC:AVER:STAT?\n");
        // Nothing is asked first: off already, it stays off.
        assert_eq!(written[0], b"SYST:ERR?\n");
        assert_eq!(written.len(), 4);
    }

    #[test]
    fn a_range_step_fixes_the_range_while_autoranging() {
        // 2026-12-27, our DM40C over USBTMC on DC V, 6 V autoranging.
        let mock = MockTransport::new(vec![
            b"\"VOLT +6.000000E+00,+1.000000E-04\"\n".to_vec(),
            b"1\n".to_vec(),              // VOLT:RANG:AUTO?
            b"0,\"No error\"\n".to_vec(), // drain
            b"0,\"No error\"\n".to_vec(), // after set
        ]);
        let mut p = proto();
        p.send_command(&mock, command::RANGE).unwrap();
        let written = mock.written.borrow();
        assert_eq!(written[0], b"CONF?\n");
        assert_eq!(written[1], b"VOLT:RANG:AUTO?\n");
        assert_eq!(written[2], b"SYST:ERR?\n");
        assert_eq!(written[3], b"VOLT:RANG:AUTO OFF\n");
        // The meter's function is known from here on.
        assert_eq!(p.last_function, Some(Function::DcV));
    }

    #[test]
    fn a_range_step_climbs_the_ladder_and_wraps() {
        for (range, next) in [("60", "600"), ("1000", "0.06")] {
            let mock = MockTransport::new(vec![
                format!("\"VOLT +{range}.000000E+00,+1.000000E-04\"\n").into_bytes(),
                b"0\n".to_vec(), // VOLT:RANG:AUTO?
                b"0,\"No error\"\n".to_vec(),
                b"0,\"No error\"\n".to_vec(),
            ]);
            proto()
                .send_command(&mock, command::RANGE)
                .unwrap_or_else(|e| panic!("{range}: {e}"));
            let written = mock.written.borrow();
            assert_eq!(written[3], format!("CONF:VOLT:DC {next}\n").into_bytes());
        }
    }

    #[test]
    fn a_range_step_names_the_selected_functions_quantity() {
        // AC V's range state is the V button's, whatever the coupling.
        let mock = MockTransport::new(vec![
            b"\"VOLT:AC +6.000000E+01,+1.000000E-03\"\n".to_vec(),
            b"1\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
        ]);
        proto().send_command(&mock, command::RANGE).unwrap();
        assert_eq!(mock.written.borrow()[3], b"VOLT:RANG:AUTO OFF\n".to_vec());
    }

    #[test]
    fn a_range_step_is_refused_where_there_is_no_ladder() {
        let mock = MockTransport::new(vec![b"\"DIOD\"\n".to_vec()]);
        let err = proto().send_command(&mock, command::RANGE).unwrap_err();
        assert!(
            matches!(
                err,
                Error::UnsupportedCommand(Unsupported::NoRanges { ref mode }) if mode == "Diode"
            ),
            "{err}"
        );
        // Only the CONFigure? read went out.
        assert_eq!(mock.written.borrow().len(), 1);
    }

    #[test]
    fn auto_returns_the_function_to_autorange() {
        let mock = MockTransport::new(vec![
            b"\"CURR +6.000000E-04,+1.000000E-08\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
        ]);
        proto().send_command(&mock, command::AUTO).unwrap();
        let written = mock.written.borrow();
        assert_eq!(written[0], b"CONF?\n");
        assert_eq!(written[2], b"CONF:CURR:DC AUTO\n");
    }

    #[test]
    fn ahold_switches_over_from_the_state_it_reads() {
        for (before, set, after) in [("0", "ON", "1"), ("1", "OFF", "0")] {
            let mock = MockTransport::new(vec![
                format!("{before}\n").into_bytes(),
                b"0,\"No error\"\n".to_vec(),
                b"0,\"No error\"\n".to_vec(),
                format!("{after}\n").into_bytes(),
            ]);
            proto().send_command(&mock, AHOLD).unwrap();
            let written = mock.written.borrow();
            assert_eq!(written[0], b"CALC:AHOL?\n".to_vec());
            assert_eq!(written[2], format!("CALC:AHOL {set}\n").into_bytes());
            assert_eq!(written[4], b"CALC:AHOL?\n".to_vec());
        }
    }

    #[test]
    fn clear_statistics_restarts_them() {
        let mock = MockTransport::new(vec![
            b"0,\"No error\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
        ]);
        proto().send_command(&mock, CLEAR_STATISTICS).unwrap();
        let written = mock.written.borrow();
        assert_eq!(written[1], b"CALC:AVER:CLEar\n".to_vec());
    }

    #[test]
    fn atload_commands_set_the_state() {
        for (command, scpi) in [
            (ATLOAD_ON, "POW:BURD:STAT ON"),
            (ATLOAD_OFF, "POW:BURD:STAT OFF"),
        ] {
            let mock = MockTransport::new(vec![
                b"0,\"No error\"\n".to_vec(),
                b"0,\"No error\"\n".to_vec(),
            ]);
            proto().send_command(&mock, command).unwrap();
            assert_eq!(mock.written.borrow()[1], format!("{scpi}\n").into_bytes());
        }
    }

    #[test]
    fn the_atload_keys_apply_only_to_power_readings() {
        let v = proto()
            .parse_payload(b"\"VOLT +6.000000E+00,+1.000000E-05\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n")
            .unwrap();
        let p = proto()
            .parse_payload(b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n")
            .unwrap();
        // An unknown function leaves mode_raw 0: the keys hide there too.
        let none = proto()
            .parse_payload(b"\"XYZ +6.000000E+00\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n")
            .unwrap();
        for key in proto().profile.meter_keys.context {
            assert_eq!(
                (key.applies)(&v),
                key.command != ATLOAD_ON && key.command != ATLOAD_OFF,
                "{} on a DC V reading",
                key.label
            );
            assert!((key.applies)(&p), "{} on a power reading", key.label);
            if key.command == ATLOAD_ON || key.command == ATLOAD_OFF {
                assert!(
                    !(key.applies)(&none),
                    "{} on an unknown function",
                    key.label
                );
            }
        }
    }

    #[test]
    fn every_meter_key_is_a_command() {
        let keys = proto().profile.meter_keys.context;
        assert!(
            keys.iter()
                .all(|key| proto().profile.supported_commands.contains(&key.command))
        );
    }

    #[test]
    fn unknown_commands_are_refused_unsent() {
        let mock = MockTransport::new(vec![]);
        let mut p = proto();
        assert!(matches!(
            p.send_command(&mock, "hold"),
            Err(Error::UnsupportedCommand(_))
        ));
        assert!(mock.written.borrow().is_empty());
    }

    #[test]
    fn name_and_entry_mapping() {
        let mock = MockTransport::new(vec![
            b"Alientek,DM40C,0123456789ABCDEF01234567,opendm40 0.2.0\n".to_vec(),
        ]);
        let mut p = proto();
        assert_eq!(p.get_name(&mock).unwrap().as_deref(), Some("DM40C"));
        assert_eq!(p.entry_named("DM40C").map(|d| d.id), Some(ID));
        assert!(p.entry_named("UT61E+").is_none());
        let written = mock.written.borrow();
        assert_eq!(written[0], b"*IDN?\n");
    }

    #[test]
    fn the_fingerprint_recognises_the_firmware_field() {
        for line in [
            "Alientek,DM40C,0123456789ABCDEF01234567,opendm40 0.2.0\n",
            "HEWLETT-PACKARD,34401A,0,opendm40 0.2.0\n",
        ] {
            let evidence = recognise(line.as_bytes(), &crate::protocol::Probing::default())
                .expect("recognised");
            assert!(matches!(evidence, Evidence::Model { device, .. } if device.id == ID));
        }
        assert!(
            recognise(
                b"Alientek,DM40C,0123,stock 1.0\n",
                &crate::protocol::Probing::default()
            )
            .is_none()
        );
    }

    #[test]
    fn the_driver_contract_holds() {
        let pieces = |bytes: &[u8]| bytes.chunks(64).map(<[u8]>::to_vec).collect::<Vec<_>>();
        let x = reply("VOLT +6.000000E+00,+1.000000E-05", "+1.000000E+00");
        let y = reply("VOLT +6.000000E+00,+1.000000E-05", "+2.000000E+00");
        let z = reply("VOLT +6.000000E+00,+1.000000E-05", "+2.500000E+00");
        let mut held = pieces(&x);
        held.extend(pieces(&x));
        let m = assert_driver_contract(&mut proto(), held, pieces(&y), pieces(&z));
        assert_eq!(m.mode, "DC V");
        assert_eq!(snapshot(&m).lines().count(), 10);
    }

    #[test]
    fn the_line_splitter_tolerates_any_bytes() {
        assert_extractor_survives(0x51, b"VOLT +1.0E+00\n", 256, |buf| {
            let Ok(text) = std::str::from_utf8(buf) else {
                return Ok(None);
            };
            if let Some(at) = text.find('\n') {
                Ok(Some((text.as_bytes()[..=at].to_vec(), at + 1)))
            } else {
                Ok(None)
            }
        });
    }

    #[test]
    fn every_label_is_listed() {
        let all = crate::text::listed();
        let assert_listed = crate::text::assert_listed;
        for function in Function::ALL {
            let payload = format!(
                "\"{} +6.000000E+00\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n",
                function.scpi_word()
            );
            let m = proto().parse_payload(payload.as_bytes()).unwrap();
            assert_listed(all, &proto(), &m, ID);
        }
        let f =
            b"\"TEMP\";F;1;1;1;1;1;0;+2.120000E+01;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;DC;0\n";
        let m = proto().parse_payload(f).unwrap();
        assert_listed(all, &proto(), &m, ID);
        // The power meter's other couplings: their mode texts never appear
        // under the DC payload above.
        for coupling in ["AC", "ACDC"] {
            let payload = format!(
                "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+1.000000E+00;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9E37;+1.0E-09,+1.0E-09,+0.0,+1.0,+1.0E-09,+1.0E-09,+9.91000000E+37,+1.0E-14,+0.0,+1.0E-09,+1.0E-09,+1.0E-14,+0.0;{coupling};0\n"
            );
            let m = proto().parse_payload(payload.as_bytes()).unwrap();
            assert_listed(all, &proto(), &m, ID);
        }
    }
}
