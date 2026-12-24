//! The opendm40 firmware on the Alientek DM40: SCPI over USBTMC and classic
//! SPP (`docs/research/opendm40/protocol.md`, spec §1–§9). The wire-level
//! SCPI helpers are in the parent module.
//!
//! Every poll is one joined SCPI message, `CONFigure?;UNIT:TEMPerature?;
//! VOLT:RANG:AUTO?;CURR:RANG:AUTO?;RES:RANG:AUTO?;CAP:RANG:AUTO?;
//! FREQ:RANG:AUTO?;READ?`. `CONFigure?` names the function and range,
//! `UNIT:TEMPerature?` the temperature unit, and `READ?` returns the next
//! reading in SI units. The auto-range queries for functions not selected
//! answer `1` (SCPI reference, "SENSe"), so the field matching the current
//! function gives its auto-range flag.
//!
//! A reading of `+9.9E37` is overload (`OL`) and `+9.91E37` is no value
//! (`----`) (spec §2). Those replies can queue `-230,"Data stale"`; the queue
//! is drained right after them. A set command drains the queue before it, then
//! reads one error entry to report a refused mode or range (spec §6).

mod capture;
pub(crate) mod devices;
mod specs;

use crate::error::{Error, Result, Sent, Unsupported};
use crate::flags::StatusFlags;
use crate::measurement::{MeasuredValue, Measurement};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    AUTO_RANGE_ID, AUTO_RANGE_LABEL, CaptureStep, Choice, Delivery, DeviceFamily, DeviceProfile,
    Evidence, Fingerprint, MeterKeys, Protocol, Setting, Stability, command, unsupported_setting,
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

/// The joined poll message (spec §4), without its line ending.
const POLL_QUERY: &str = "CONF?;UNIT:TEMP?;VOLT:RANG:AUTO?;CURR:RANG:AUTO?;RES:RANG:AUTO?;CAP:RANG:AUTO?;FREQ:RANG:AUTO?;CALC:AVER:STAT?;READ?";

/// The mode-choice id of temperature in °F; °C uses the temperature
/// function's own id.
const TEMPERATURE_F_ID: u16 = 0x100;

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

/// One fixed range of a function: what SCPI takes and shows, and its label.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Range {
    value: f64,
    label: &'static str,
}

const fn range(value: f64, label: &'static str) -> Range {
    Range { value, label }
}

static VOLT_RANGES: [Range; 6] = [
    range(0.06, "60mV"),
    range(0.6, "600mV"),
    range(6.0, "6V"),
    range(60.0, "60V"),
    range(600.0, "600V"),
    range(1000.0, "1000V"),
];

static CURRENT_RANGES: [Range; 6] = [
    range(0.0006, "600µA"),
    range(0.006, "6mA"),
    range(0.06, "60mA"),
    range(0.6, "600mA"),
    range(6.0, "6A"),
    range(10.0, "10A"),
];

static RESISTANCE_RANGES: [Range; 8] = [
    range(60.0, "60Ω"),
    range(600.0, "600Ω"),
    range(6_000.0, "6kΩ"),
    range(60_000.0, "60kΩ"),
    range(600_000.0, "600kΩ"),
    range(6_000_000.0, "6MΩ"),
    range(60_000_000.0, "60MΩ"),
    range(600_000_000.0, "600MΩ"),
];

/// The meter's 6 nF value for its merged 60 nF capacitance range.
const CAPACITANCE_6NF: f64 = 6e-9;

static CAPACITANCE_RANGES: [Range; 7] = [
    range(6e-8, "60nF"),
    range(6e-7, "600nF"),
    range(6e-6, "6µF"),
    range(6e-5, "60µF"),
    range(6e-4, "600µF"),
    range(6e-3, "6mF"),
    range(6e-2, "60mF"),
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
                stability: Stability::Experimental,
                supported_commands: &[command::MINMAX],
                max_aux_values: 0,
                verification_issue: None,
                meter_keys: MeterKeys::NONE,
            },
            last_function: None,
        }
    }

    fn scpi<'a>(&self, transport: &'a dyn Transport) -> Scpi<'a> {
        Scpi::new(transport, ID, SETTLE_TIMEOUT_MS)
    }

    /// Query `CONFigure?` for the present function, caching it.
    fn current_function(&mut self, transport: &dyn Transport) -> Result<Function> {
        if let Some(function) = self.last_function {
            return Ok(function);
        }
        let line = self.scpi(transport).query("CONF?")?;
        let (function, _, _) = parse_conf(&line)?;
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
}

impl Protocol for OpenDm40Protocol {
    fn init(&mut self, transport: &dyn Transport) -> Result<()> {
        // Clear the error queue; the meter measures continuously, so there is
        // no stream to arm. The current function is left as the meter has it.
        self.scpi(transport).write_line("*CLS")
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        let raw = self.scpi(transport).query_raw(POLL_QUERY)?;
        let m = self.parse_payload(&raw)?;
        self.last_function = Function::from_id(m.mode_raw);
        if matches!(
            m.value,
            MeasuredValue::Overload | MeasuredValue::NoReading(_)
        ) {
            // Sentinel replies can queue -230,"Data stale".
            self.scpi(transport).drain_errors()?;
        }
        Ok(m)
    }

    fn delivery(&self) -> Delivery {
        Delivery::Polled
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        crate::protocol::framing::discard_queued(transport)
    }

    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        parse_poll_reply(payload)
    }

    fn send_command(&mut self, transport: &dyn Transport, command: &str) -> Result<()> {
        if !self.profile.supported_commands.contains(&command) {
            return Err(Unsupported::Command(command.to_string()).into());
        }
        match command {
            command::MINMAX => self.toggle_minmax(transport),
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
                let function = self.current_function(transport)?;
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
/// read as HP 34401A. Stock firmware has no USBTMC/SCPI link at all.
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

/// One joined poll reply, parsed with no I/O.
fn parse_poll_reply(payload: &[u8]) -> Result<Measurement> {
    let text = std::str::from_utf8(payload)
        .map_err(|_| Error::invalid_response_msg(format!("{ID}: reply is not UTF-8")))?;
    let text = text.trim_end_matches(['\r', '\n']);
    let fields = split_fields(text, ID)?;
    if fields.len() != 9 {
        return Err(Error::invalid_response(
            format!("{ID}: joined reply has {} fields, expected 9", fields.len()),
            payload,
        ));
    }
    let (function, conf_range, conf_auto) = parse_conf(fields[0])?;
    let temperature = match fields[1].trim().to_ascii_uppercase().as_str() {
        "C" => 'C',
        "F" => 'F',
        other => {
            return Err(Error::invalid_response(
                format!("{ID}: temperature unit {other:?}, expected C or F"),
                payload,
            ));
        }
    };
    let auto_fields = &fields[2..7];
    let mut auto_values = Vec::with_capacity(auto_fields.len());
    for field in auto_fields {
        match field.trim() {
            "1" => auto_values.push(true),
            "0" => auto_values.push(false),
            other => {
                return Err(Error::invalid_response(
                    format!("{ID}: auto-range query answered {other:?}, expected 1 or 0"),
                    payload,
                ));
            }
        }
    }
    let recording = match fields[7].trim() {
        "1" => true,
        "0" => false,
        other => {
            return Err(Error::invalid_response(
                format!("{ID}: statistics query answered {other:?}, expected 1 or 0"),
                payload,
            ));
        }
    };
    let value = parse_reading(fields[8].trim())?;

    let temp = function.mode_label(temperature);
    let unit = function.unit(temperature);
    let auto_range = match function.auto_query_index() {
        Some(index) => auto_values.get(index).copied().unwrap_or(false),
        None => conf_auto.unwrap_or(false),
    };
    let (range_label, range_raw) = if function.ranges().is_empty() {
        if auto_range && matches!(function, Function::Frequency | Function::Power) {
            (Cow::Borrowed(AUTO_RANGE_LABEL), 0)
        } else {
            (Cow::Borrowed(""), 0)
        }
    } else if let Some(value) = conf_range {
        // 6 nF is the merged 60 nF capacitance range; opendm40 can report
        // its value as 6e-9 (spec §3).
        let canonical = if function == Function::Capacitance
            && (value - CAPACITANCE_6NF).abs() <= CAPACITANCE_6NF * 1e-3 + 1e-12
        {
            CAPACITANCE_RANGES[0].value
        } else {
            value
        };
        match function
            .ranges()
            .iter()
            .enumerate()
            .find(|(_, rung)| (canonical - rung.value).abs() <= rung.value.abs() * 1e-3 + 1e-12)
        {
            Some((i, rung)) => (Cow::Borrowed(rung.label), i as u8 + 1),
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
    let mut m = Measurement::from_payload(payload, value);
    m.mode = Cow::Borrowed(temp);
    m.mode_raw = function.id();
    m.range_raw = range_raw;
    m.unit = Cow::Borrowed(unit);
    m.range_label = range_label;
    m.flags = flags;
    Ok(m)
}

/// Parse the quoted `CONFigure?` reply: the function, the numeric range if
/// any, and AUTO/MAN when the reply names autorange directly.
fn parse_conf(field: &str) -> Result<(Function, Option<f64>, Option<bool>)> {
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
    let function = Function::from_scpi_word(word)
        .ok_or_else(|| Error::invalid_response_msg(format!("{ID}: unknown function {word:?}")))?;
    let Some(rest) = parts.next() else {
        return Ok((function, None, None));
    };
    let first = rest.split(',').next().unwrap_or("").trim();
    if first.eq_ignore_ascii_case("AUTO") {
        return Ok((function, None, Some(true)));
    }
    if first.eq_ignore_ascii_case("MAN") || first.eq_ignore_ascii_case("MANUAL") {
        return Ok((function, None, Some(false)));
    }
    if first.eq_ignore_ascii_case("DEF") || first.is_empty() {
        return Ok((function, None, None));
    }
    let value: f64 = first.parse().map_err(|_| {
        Error::invalid_response_msg(format!("{ID}: range {first:?} is not a number"))
    })?;
    if !value.is_finite() {
        return Err(Error::invalid_response_msg(format!(
            "{ID}: range {first:?} is not finite"
        )));
    }
    Ok((function, Some(value), Some(false)))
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
        for rung in function.ranges() {
            out.add(TextKind::Range, rung.label, by);
        }
    }
    out.add(TextKind::Range, AUTO_RANGE_LABEL, by);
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::test_support::{
        assert_driver_contract, assert_extractor_survives, snapshot,
    };
    use crate::transport::mock::MockTransport;

    fn reply(conf: &str, reading: &str) -> Vec<u8> {
        format!("\"{conf}\";C;1;1;1;1;1;0;{reading}\n").into_bytes()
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
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 1.234567).abs() < 1e-6));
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
            ("POW", "Power", "W"),
        ] {
            let payload = format!("\"{word} +6.000000E+00\";C;1;1;1;1;1;0;+1.000000E+00\n");
            let m = proto().parse_payload(payload.as_bytes()).unwrap();
            assert_eq!((m.mode.as_ref(), m.unit.as_ref()), (mode, unit), "{word}");
        }
    }

    #[test]
    fn a_statistics_session_sets_the_record_flag() {
        let m = proto()
            .parse_payload(b"\"VOLT +6.000000E+00,+1.000000E-05\";C;1;1;1;1;1;1;+1.234567E+00\n")
            .unwrap();
        assert!(m.flags.record);
        let off = proto()
            .parse_payload(b"\"VOLT +6.000000E+00,+1.000000E-05\";C;1;1;1;1;1;0;+1.234567E+00\n")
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
    fn a_fahrenheit_temperature_reports_its_own_unit() {
        let m = proto()
            .parse_payload(b"\"TEMP\";F;1;1;1;1;1;0;+2.120000E+01\n")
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
        let payload = b"\"VOLT +6.000000E+00,+1.000000E-05\";C;0;1;1;1;1;0;+1.234567E+00\n";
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
        assert_eq!(choices.len(), Function::ALL.len() + 1);
        assert!(choices.iter().any(|c| c.label == "DC V" && c.current));
        assert!(choices.iter().any(|c| c.label == "Power"));
        assert!(choices.iter().any(|c| c.label == "°C" && !c.current));
        assert!(choices.iter().any(|c| c.label == "°F" && !c.current));
    }

    #[test]
    fn temperature_choices_follow_the_meter_unit() {
        let f = proto()
            .parse_payload(b"\"TEMP\";F;1;1;1;1;1;0;+2.120000E+01\n")
            .unwrap();
        let choices = proto().choices(Setting::Mode, &f);
        assert!(choices.iter().any(|c| c.label == "°F" && c.current));
        assert!(choices.iter().any(|c| c.label == "°C" && !c.current));
        let c = proto()
            .parse_payload(b"\"TEMP\";C;1;1;1;1;1;0;+1.000000E+01\n")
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
    fn a_capacitance_6nf_reply_is_the_60nf_range() {
        let m = proto()
            .parse_payload(&reply("CAP +6.000000E-09,+1.000000E-12", "+0.000000E+00"))
            .unwrap();
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("Capacitance", "F"));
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
                    "\"{} {:E}\";C;1;1;1;1;1;0;+1.000000E+00\n",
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
        for bad in [
            b"".as_slice(),
            b"not scpi\n",
            b"\"VOLT\";C\n", // two fields only
            b"\"NOPE\";C;1;1;1;1;1;+1.0E+00\n",
            b"\"VOLT\";X;1;1;1;1;1;+1.0E+00\n",
            b"\"VOLT\";C;2;1;1;1;1;+1.0E+00\n",
            b"\"VOLT\";C;1;1;1;1;1;2;+1.0E+00\n",
            b"\"VOLT\";C;1;1;1;1;1;abc\n",
            b"\"VOLT +x\";C;1;1;1;1;1;+1.0E+00\n",
            b"\"VOLT;\"C;1;1;1;1;1;+1.0E+00\n",
        ] {
            assert!(proto().parse_payload(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_poll_writes_the_joined_query_and_sends_cals_after_a_sentinel() {
        let mock = MockTransport::new(vec![
            reply("VOLT +6.000000E+00,+1.000000E-05", "+9.91000000E+37"),
            b"0,\"No error\"\n".to_vec(),
        ]);
        let mut p = proto();
        let m = p.request_measurement(&mock).unwrap();
        assert!(matches!(m.value, MeasuredValue::NoReading("----")));
        let written = mock.written.borrow();
        assert_eq!(written[0], format!("{POLL_QUERY}\n").into_bytes());
        assert_eq!(written[1], b"SYST:ERR?\n");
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
        let mock = MockTransport::new(vec![
            b"0,\"No error\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
            b"0,\"No error\"\n".to_vec(),
        ]);
        let mut p = proto();
        p.last_function = Some(Function::DcV);
        p.select(&mock, Setting::Range, 3).unwrap();
        assert_eq!(
            mock.written.borrow().as_slice(),
            &[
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
        let held = vec![reply("VOLT +6.000000E+00,+1.000000E-05", "+1.000000E+00")];
        let queued = vec![reply("VOLT +6.000000E+00,+1.000000E-05", "+2.000000E+00")];
        let fresh = vec![reply("VOLT +6.000000E+00,+1.000000E-05", "+2.500000E+00")];
        let m = assert_driver_contract(&mut proto(), held, queued, fresh);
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
                "\"{} +6.000000E+00\";C;1;1;1;1;1;0;+1.000000E+00\n",
                function.scpi_word()
            );
            let m = proto().parse_payload(payload.as_bytes()).unwrap();
            assert_listed(all, &proto(), &m, ID);
        }
        let f = b"\"TEMP\";F;1;1;1;1;1;0;+2.120000E+01\n";
        let m = proto().parse_payload(f).unwrap();
        assert_listed(all, &proto(), &m, ID);
    }
}
