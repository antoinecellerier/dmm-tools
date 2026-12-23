//! The driver the Voltcraft VC-880 and VC-890 protocol families share.
//!
//! Both use AB CD framing with BE16 checksums, the same command byte
//! assignments and the same DeviceID retrieval, and both drive their mode,
//! range and flag settings through [`crate::protocol::cycle`]. So
//! [`Vc8x0Protocol`] implements [`Protocol`] and [`CycleMeter`] once, and
//! each family supplies a [`Vc8x0Model`] with what actually differs: the
//! labels, the dial, function and range tables, the live-frame layout, and
//! the choreography each meter wraps its reads and writes in (the VC-880
//! streams and drains, the VC-890 polls behind an ack burst).
//!
//! The pieces the model implementations build on live here too:
//! [`RangeEntry`]/[`re`] and [`resolve_range`] for the range tables, and
//! [`resolve_function`], [`main_display`], [`common_flags`] and
//! [`parse_value`] for the steps of [`parse_measurement`].

pub(crate) mod devices;
pub(crate) mod vc880;
pub(crate) mod vc890;

use crate::error::{Result, Unsupported};
use crate::flags::{Flag, StatusFlags};
use crate::measurement::{MeasuredValue, Measurement};
use crate::protocol::cycle::{
    self, CycleButton, CycleMeter, DialPosition, DialState, RANGE_BUTTON_NAME, Settle,
};
use crate::protocol::framing::{self, FrameErrorRecovery};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    ButtonLabel, CaptureStep, Choice, DeviceFamily, DeviceProfile, Evidence, Expect, Fingerprint,
    Probing, Protocol, Setting, check_len, command as cmd, display_number, spells_ol, unknown_mode,
    unknown_scale, unsupported_setting,
};
use crate::transport::Transport;
use log::debug;
use std::borrow::Cow;
use std::marker::PhantomData;

/// Build a data-less command frame: `[0xAB, 0xCD, 0x03, cmd, chk_hi, chk_lo]`.
pub(crate) const fn build_command(cmd: u8) -> [u8; 6] {
    framing::build_abcd_be16(cmd, &[])
}

/// The button the command table calls `Select` (spec §5, "SELECT button (cycle
/// sub-function)"). The VC-880's and VC-890's front panels label it SHIFT/SETUP,
/// the VC650BT's SHIFT/SLEEP, and it is what steps a dial position through its
/// sub-functions.
pub(crate) const CMD_SELECT: u8 = 0x4C;

/// What the remote row and the messages call [`CMD_SELECT`]: the half of the
/// printed key that a command reaches. Holding the key (SHIFT mode and SETUP,
/// or the VC650BT's sleep) has no command in the spec's table.
pub(crate) const SHIFT_BUTTON_NAME: &str = "SHIFT";

/// The RANGE button: one press steps the manual range ladder (spec §5,
/// "RANGE button"). Whether repeated presses really step it one rung at a
/// time is unverified on both meters — see `docs/research/vc880/verification.md`
/// and `docs/research/vc890/verification.md` — which is why the range driver
/// reads the range back after every press rather than counting them.
pub(crate) const CMD_RANGE_MANUAL: u8 = 0x46;

/// Return to auto-ranging: its own command, as it is its own button.
pub(crate) const CMD_RANGE_AUTO: u8 = 0x47;

/// HOLD, REL and the MAX/MIN/AVG pair (spec §5). The MAX/MIN/AVG button
/// steps the states and only 0x43 leaves them, exactly as the UT61+ family's
/// 0x41/0x42 pair does.
pub(crate) const CMD_HOLD: u8 = 0x4A;
pub(crate) const CMD_REL: u8 = 0x48;
pub(crate) const CMD_MAX_MIN_AVG: u8 = 0x49;
pub(crate) const CMD_EXIT_MAX_MIN_AVG: u8 = 0x43;

/// The backlight toggle (spec §5).
pub(crate) const CMD_LIGHT: u8 = 0x4B;

/// What messages call the buttons the flag-backed settings press.
pub(crate) const HOLD_BUTTON_NAME: &str = "HOLD";
pub(crate) const REL_BUTTON_NAME: &str = "REL";
/// The key printed MAX/MIN (VC-880 manual p.38, VC-890 manual §3), named by
/// the states it walks: MAX, MIN, then AVG (VC-880 manual p.52, VC-890 manual
/// §15, VC650BT instructions §15).
pub(crate) const MAX_MIN_AVG_BUTTON_NAME: &str = "MAX/MIN/AVG";

/// What the three meters show on the shared buttons.
pub(crate) const BUTTON_LABELS: &[ButtonLabel] = &[
    ButtonLabel {
        command: cmd::MINMAX,
        label: Some(MAX_MIN_AVG_BUTTON_NAME),
        hover: Some("Record maximum, minimum, and average readings — click to cycle, × to exit"),
    },
    ButtonLabel {
        command: cmd::SELECT,
        label: Some(SHIFT_BUTTON_NAME),
        hover: None,
    },
];

/// The command byte one press of `button` sends, or `None` for a button
/// neither Voltcraft meter has.
pub(crate) fn press_command(button: cycle::CycleButton) -> Option<u8> {
    Some(match button {
        cycle::CycleButton::Select => CMD_SELECT,
        cycle::CycleButton::Range => CMD_RANGE_MANUAL,
        cycle::CycleButton::Hold => CMD_HOLD,
        cycle::CycleButton::Rel => CMD_REL,
        cycle::CycleButton::MinMax => CMD_MAX_MIN_AVG,
        // No Hz/% button (the SHIFT/SETUP ring reaches Hz), and no Peak
        // function at all: the vendor command table lists neither.
        cycle::CycleButton::Hz | cycle::CycleButton::Peak => return None,
    })
}

/// What the messages the user reads call `button`.
pub(crate) fn button_name(button: cycle::CycleButton) -> &'static str {
    match button {
        cycle::CycleButton::Select => SHIFT_BUTTON_NAME,
        cycle::CycleButton::Range => RANGE_BUTTON_NAME,
        cycle::CycleButton::Hold => HOLD_BUTTON_NAME,
        cycle::CycleButton::Rel => REL_BUTTON_NAME,
        cycle::CycleButton::MinMax => MAX_MIN_AVG_BUTTON_NAME,
        cycle::CycleButton::Hz => "Hz/%",
        cycle::CycleButton::Peak => "PEAK",
    }
}

/// The states each flag-backed setting offers; identical on both meters.
///
/// HOLD and REL toggle. MAX/MIN/AVG is a ring of three plus off, its press
/// order unverified — which is why the driver reads the flags back after
/// every press instead of counting them. Neither meter has Peak.
pub(crate) fn flag_states(setting: cycle::FlagSetting) -> &'static [u16] {
    match setting {
        cycle::FlagSetting::Hold | cycle::FlagSetting::Rel => &[0, 1],
        cycle::FlagSetting::MinMax => &[0, 1, 2, 3],
        cycle::FlagSetting::Peak => &[],
    }
}

/// Map a command name to its byte value.
///
/// Command bytes are identical for VC-880 and VC-890. The names these meters
/// listed before they took the shared ones stay accepted, unlisted, for the
/// scripts that type them.
pub(crate) fn command_byte(command: &str) -> Result<u8> {
    match command {
        cmd::HOLD => Ok(CMD_HOLD),
        cmd::REL => Ok(CMD_REL),
        cmd::MINMAX | "max_min_avg" => Ok(CMD_MAX_MIN_AVG),
        cmd::EXIT_MINMAX | "exit_max_min_avg" => Ok(CMD_EXIT_MAX_MIN_AVG),
        cmd::AUTO | "range_auto" => Ok(CMD_RANGE_AUTO),
        cmd::RANGE | "range_manual" => Ok(CMD_RANGE_MANUAL),
        cmd::LIGHT => Ok(CMD_LIGHT),
        cmd::SELECT => Ok(CMD_SELECT),
        _ => Err(Unsupported::Command(command.to_string()).into()),
    }
}

/// Send the GetDeviceID command (0x00) and read the 20-byte ASCII name.
pub(crate) fn read_device_name(
    rx_buf: &mut Vec<u8>,
    transport: &dyn Transport,
    label: &str,
) -> Result<Option<String>> {
    let frame = build_command(0x00);
    debug!("{label}: sending GetDeviceID command");
    transport.write(&frame)?;

    match framing::read_frame(
        rx_buf,
        transport,
        framing::extract_frame_abcd_be16,
        |p| !p.is_empty() && p[0] == 0x00, // DeviceID type
        FrameErrorRecovery::SkipAndRetry {
            header: &framing::HEADER,
        },
        &format!("{label}-id"),
    ) {
        Ok(payload) if payload.len() >= 21 => {
            let name = String::from_utf8_lossy(&payload[1..21]).trim().to_string();
            debug!("{label}: device name: {name}");
            if name.is_empty() {
                Ok(None)
            } else {
                Ok(Some(name))
            }
        }
        Ok(_) => {
            debug!("{label}: DeviceID response too short");
            Ok(None)
        }
        Err(e) => {
            debug!("{label}: failed to read DeviceID: {e}");
            Ok(None)
        }
    }
}

/// Button commands, identical on both meters.
pub(crate) const COMMANDS: &[&str] = &[
    cmd::HOLD,
    cmd::REL,
    cmd::MINMAX,
    cmd::EXIT_MINMAX,
    cmd::AUTO,
    cmd::RANGE,
    cmd::LIGHT,
    cmd::SELECT,
];

/// What the steps of [`capture_steps`] tell the operator on one model: its
/// dial legends, the name printed on its SHIFT key, its jacks, and what its
/// manual says the display then shows. One field per step, named by step id.
///
/// The three dials differ (VC-880 spec §4.4, which also gives the VC650BT's;
/// VC-890 spec "Rotary positions"): the low-pass filter is its own position
/// on the VC-880 but a SHIFT function of V~ on the other two, °C/°F sits on
/// mV⎓ on the VC650BT, and Hz % has its own position there. So each model
/// words the shared list from its own manual.
pub(crate) struct StepText {
    pub(crate) dcv: &'static str,
    pub(crate) acv: &'static str,
    pub(crate) acdcv: &'static str,
    pub(crate) dcmv: &'static str,
    pub(crate) dcua: &'static str,
    pub(crate) acua: &'static str,
    pub(crate) dcma: &'static str,
    pub(crate) acma: &'static str,
    pub(crate) dca: &'static str,
    pub(crate) aca: &'static str,
    pub(crate) ohm: &'static str,
    pub(crate) cont: &'static str,
    pub(crate) diode: &'static str,
    pub(crate) cap: &'static str,
    pub(crate) hz: &'static str,
    pub(crate) duty: &'static str,
    pub(crate) tempc: &'static str,
    pub(crate) tempf: &'static str,
    pub(crate) lpf: &'static str,
    pub(crate) comp: &'static str,
    pub(crate) misplug: &'static str,
}

/// Capture steps shared by the VC-880, VC650BT and VC-890, worded by `text`.
///
/// The meters offer the same functions, so the list lived as ~120
/// duplicated lines in each protocol. Device-specific steps are appended by
/// the caller.
pub(crate) fn capture_steps(text: &StepText) -> Vec<CaptureStep> {
    use crate::protocol::Need;
    use crate::protocol::steps::{self, Ohms, Volts};

    let [dcv, dcv_short, dcv_negative, ohm, ohm_body, ohm_short] = steps::gate_steps(
        Volts::DcV,
        CaptureStep::basic("dcv", text.dcv),
        Ohms::Symbol,
        CaptureStep::basic("ohm", text.ohm),
    );

    vec![
        dcv,
        dcv_short,
        dcv_negative,
        CaptureStep::basic("acv", text.acv).expect(Expect::mode("AC V")),
        CaptureStep::basic("acdcv", text.acdcv).expect(Expect::mode("AC+DC V")),
        CaptureStep::basic("dcmv", text.dcmv).expect(Expect::mode("DC mV")),
        CaptureStep::basic("dcua", text.dcua).expect(Expect::mode("DC µA")),
        CaptureStep::basic("acua", text.acua).expect(Expect::mode("AC µA")),
        CaptureStep::basic("dcma", text.dcma).expect(Expect::mode("DC mA")),
        CaptureStep::basic("acma", text.acma).expect(Expect::mode("AC mA")),
        CaptureStep::basic("dca", text.dca).expect(Expect::mode("DC A")),
        CaptureStep::basic("aca", text.aca).expect(Expect::mode("AC A")),
        ohm,
        ohm_body,
        ohm_short,
        CaptureStep::basic("cont", text.cont).expect(Expect::mode("Continuity")),
        CaptureStep::basic("diode", text.diode).expect(Expect::mode("Diode")),
        CaptureStep::basic("cap", text.cap).expect(Expect::mode("Capacitance")),
        CaptureStep::basic("hz", text.hz).expect(Expect::mode("Frequency")),
        CaptureStep::basic("duty", text.duty).expect(Expect::mode("Duty %")),
        CaptureStep::basic("tempc", text.tempc)
            .needs(&[Need::Thermocouple])
            .expect(Expect::mode("°C")),
        CaptureStep::basic("tempf", text.tempf)
            .needs(&[Need::Thermocouple])
            .expect(Expect::mode("°F")),
        CaptureStep::basic("lpf", text.lpf).expect(Expect::mode("ACV LPF")),
        CaptureStep::basic("comp", text.comp)
            .wait_for_enter()
            .unswept()
            .expect(Expect::mode("DC V").flags(&[(Flag::Comp, true)])),
        misplug_step("misplug", text.misplug),
    ]
}

/// A lead in the wrong jack, its probe touching nothing: the warning is
/// flagged, whatever the function byte then says.
fn misplug_step(id: &'static str, instruction: &'static str) -> CaptureStep {
    CaptureStep::basic(id, instruction)
        .samples(3)
        .unswept()
        .expect(Expect::new().flags(&[(Flag::LeadError, true)]))
}

/// Range table entry: `unit_override` replaces the function's base unit
/// when non-empty. `range_label` is a human-readable string like "40kΩ".
pub(crate) struct RangeEntry {
    unit_override: &'static str,
    range_label: &'static str,
}

/// Shorthand for a [`RangeEntry`] literal, so a range table reads as one
/// line per range.
pub(crate) const fn re(unit_override: &'static str, range_label: &'static str) -> RangeEntry {
    RangeEntry {
        unit_override,
        range_label,
    }
}

/// Index a range table and resolve the entry's unit override against the
/// function's base unit from `function_table`.
///
/// Returns (unit, range_label), or None if the range index is out of bounds.
pub(crate) fn resolve_range(
    table: &[RangeEntry],
    range_idx: u8,
    function_table: &[(u8, &'static str, &'static str)],
    function: u8,
) -> Option<(&'static str, &'static str)> {
    table.get(range_idx as usize).map(|e| {
        let unit = if e.unit_override.is_empty() {
            // Use the function's base unit
            function_table
                .iter()
                .find(|(c, _, _)| *c == function)
                .map(|(_, _, u)| *u)
                .unwrap_or("")
        } else {
            e.unit_override
        };
        (unit, e.range_label)
    })
}

/// The manual range ladder of a function's range table, for
/// `Setting::Range`. Rung `n` of the choice list is entry `n - 1`, which is
/// what the meter reports as `range_raw - 0x30`.
pub(crate) fn range_ladder(table: &'static [RangeEntry]) -> Vec<Cow<'static, str>> {
    cycle::usable_ladder(table.iter().map(|e| Cow::Borrowed(e.range_label)).collect())
}

/// Look a function code up in a family's function table.
///
/// Returns (mode name, base unit); an unrecognised code becomes a generic
/// `unknown_mode` label with an empty base unit.
pub(crate) fn resolve_function(
    table: &[(u8, &'static str, &'static str)],
    code: u8,
    family: &str,
) -> (Cow<'static, str>, &'static str) {
    if let Some((_, name, unit)) = table.iter().find(|(c, _, _)| *c == code) {
        (Cow::Borrowed(*name), *unit)
    } else {
        debug!("{family}: unknown function code {code:#04x}");
        (unknown_mode(code), "")
    }
}

/// Decode the ASCII main display field.
///
/// Returns (raw string, same string with all whitespace removed).
pub(crate) fn main_display(bytes: &[u8]) -> (String, String) {
    let raw = String::from_utf8_lossy(bytes).to_string();
    let trimmed: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    (raw, trimmed)
}

/// Extract the status flags both families encode in the same bits of
/// status bytes 1-3, plus the OL1 (primary overload) bit.
///
/// Callers add their family-specific flags to the returned `StatusFlags`.
pub(crate) fn common_flags(status: &[u8]) -> (StatusFlags, bool) {
    // Status byte 2: bit2 = OL1 (primary overload)
    let ol1 = status[2] & 0x04 != 0;

    let flags = StatusFlags {
        // Status byte 2: bit0=Hold, bit1=Manual
        hold: status[2] & 0x01 != 0,
        // Status byte 1: bit0=Rel, bit1=Avg, bit2=Min, bit3=Max
        // (vc880 spec §4 byte 31 and §4.3; vc890 spec, Live Data Frame byte
        // 57 — both families share this byte layout.)
        rel: status[1] & 0x01 != 0,
        avg: status[1] & 0x02 != 0,
        min: status[1] & 0x04 != 0,
        max: status[1] & 0x08 != 0,
        auto_range: status[2] & 0x02 == 0, // Manual bit: 0=auto, 1=manual
        // Status byte 3: bit1=Warning
        hv_warning: status[3] & 0x02 != 0,
        // Status byte 4: bit2=Comp, comparator mode on
        comp: status[4] & 0x04 != 0,
        dc: false,
        peak_max: false,
        peak_min: false,
        ..Default::default()
    };

    (flags, ol1)
}

/// Whether the main display says overload: the overload bit, or the text the
/// meter puts there (vc880 spec §4, "Display values").
pub(crate) fn overloaded(ol1: bool, trimmed: &str) -> bool {
    ol1 || spells_ol(trimmed)
}

/// Whether the main display is all dashes, wherever a decimal point lands among
/// them: no reading, distinct from overload (vc880 spec §4, "Display values").
fn dashes(trimmed: &str) -> bool {
    let mut marks = trimmed.bytes().filter(|&b| b != b'.');
    marks.clone().count() >= 3 && marks.all(|b| b == b'-')
}

/// Turn the decoded main display into a `MeasuredValue`.
///
/// `trimmed` is the whitespace-stripped display. `setup` says the meter is on
/// its setup screen: whatever that shows is the menu, so it is neither a
/// reading nor an overload, and is not reported.
pub(crate) fn parse_value(
    family: &'static str,
    ol1: bool,
    trimmed: &str,
    setup: bool,
) -> MeasuredValue {
    if setup {
        return MeasuredValue::NoReading("SETUP");
    }
    if overloaded(ol1, trimmed) {
        return MeasuredValue::Overload;
    }
    if dashes(trimmed) {
        return MeasuredValue::NoReading("---");
    }
    // The sign is in the ASCII string itself (leading '-').
    display_number(family, trimmed)
}

/// Live-data message type byte: what both meters mark a reading frame with.
pub(crate) const MSG_TYPE_LIVE_DATA: u8 = 0x01;

/// The last function code either meter sends: both tables run 0x00-0x12
/// (`docs/research/vc880/reverse-engineered-protocol.md` §4.1, and "Function
/// Codes" in `docs/research/vc890/reverse-engineered-protocol.md`).
const LAST_FUNCTION: u8 = 0x12;

/// Primary display sign, status byte 0 bit 2 on both meters (vc880 spec
/// §4.3, frame byte 30; vc890 spec, frame byte 56).
const STATUS0_SIGN1: u8 = 0x04;

/// Status bits never reported, named or not. The range byte carries a 0x30
/// ASCII prefix (vc880 spec §4.2), and so do the UT61E+'s flag bytes, so the
/// status bytes may too. Until a capture settles it, a prefix must not make
/// every session report.
const POSSIBLE_ASCII_PREFIX: u8 = 0x30;

/// Where payload byte 0 sits in the frame, after the header and the length
/// byte: the specs number bytes by frame offset.
const PAYLOAD_AT: usize = 3;

/// Read one live-data frame off the wire.
///
/// The accept filter is what makes the meters' other frames — the 0xFF
/// command result, the DeviceID answer — cost nothing: they are skipped
/// here rather than drained by the caller. A frame of a type nobody
/// accounts for is reported on the way, under `id`, the registry entry
/// being read.
pub(crate) fn read_live<M: Vc8x0Model>(
    rx_buf: &mut Vec<u8>,
    transport: &dyn Transport,
    id: &'static str,
) -> Result<Vec<u8>> {
    framing::read_frame(
        rx_buf,
        transport,
        framing::extract_frame_abcd_be16,
        |p| match p.first() {
            Some(&MSG_TYPE_LIVE_DATA) => true,
            Some(&frame_type) => {
                report_frame_type::<M>(id, frame_type, p.len());
                false
            }
            None => false,
        },
        FrameErrorRecovery::SkipAndRetry {
            header: &framing::HEADER,
        },
        M::LOG,
    )
}

/// Report a checksummed frame whose type neither the spec's message list
/// nor this meter's command echoes explain.
///
/// Only the read path calls this: detection scans every meter's bytes, and
/// another family's frame is not this meter's unknown one.
fn report_frame_type<M: Vc8x0Model>(id: &'static str, frame_type: u8, len: usize) {
    // vc880 spec §3: DeviceID 0x00, LiveData 0x01, CompData 0x02, the two
    // log transfers 0x03/0x04 and Result 0xFF.
    let listed =
        matches!(frame_type, 0x00..=0x04 | 0xFF) || M::DOCUMENTED_FRAME_TYPES.contains(&frame_type);
    if !listed && !M::ECHOED_COMMANDS.contains(&frame_type) {
        report_unknown(
            id,
            "frame type",
            format_args!("{frame_type:#04x}, {len} payload bytes"),
        );
    }
}

/// What one Voltcraft meter's driver has to say for itself.
///
/// Everything a [`Vc8x0Protocol`] does that both meters do the same way is
/// written once against this trait; a model is only the differences.
///
/// `Send + 'static` because the driver carrying it is a `Box<dyn Protocol>`,
/// which the CLI and GUI hand to their reader threads.
pub(crate) trait Vc8x0Model: Send + 'static {
    /// Log target, and the family label parse errors quote. Reports of
    /// unrecognised data name the registry entry being read instead.
    const LOG: &'static str;

    /// What the front panel calls this meter, for the errors a user reads.
    const NAME: &'static str;

    /// The [`crate::protocol::registry`] entry detection pins for this meter.
    ///
    /// The VC650BT shares the VC-880's protocol byte for byte, so a frame
    /// cannot tell the two apart and detection always reports the VC-880;
    /// `--device vc650bt` carries the other name, the same wire tables and
    /// its own dial ([`Vc8x0Model::dial`]).
    const DETECTED: &'static crate::protocol::registry::SelectableDevice;

    /// The VC-880 streams once its PC button is pressed; the VC-890 answers
    /// one request at a time.
    const DELIVERY: crate::protocol::Delivery;

    /// Length of a live-data payload — everything the frame extractor hands
    /// back, between the length byte and the checksum.
    const PAYLOAD_LEN: usize;

    /// Where the status bytes start in that payload; they run to its end.
    const STATUS_AT: usize;

    /// The dial table the mode driver plans its presses over.
    const DIAL: &'static [DialPosition];

    /// The dial of the registry entry `id`, for a model whose entries do not
    /// all share one.
    fn dial(_id: &str) -> &'static [DialPosition] {
        Self::DIAL
    }

    /// How long a press takes to show up in a reading.
    const SETTLE: Settle;

    /// Function code table: (code, mode name, base unit).
    const FUNCTION_TABLE: &'static [(u8, &'static str, &'static str)];

    /// ACV LPF's function code. The vendor never reads its range byte, so
    /// no value there is unrecognised.
    const LOW_PASS: u8;

    /// The bits the spec names in each status byte, from the first one on.
    /// A status byte past the end holds a value rather than flags and is
    /// left to [`Vc8x0Model::report_unrecognised_status`].
    const NAMED_STATUS_BITS: &'static [u8];

    /// Frame types this meter answers the driver's commands with, beyond the
    /// spec's message list: none on a meter that answers with a Result
    /// frame.
    const ECHOED_COMMANDS: &'static [u8] = &[];

    /// Frame types this meter's own protocol document lists beyond the
    /// shared message list.
    const DOCUMENTED_FRAME_TYPES: &'static [u8] = &[];

    /// The profile a driver for this meter reports.
    fn profile() -> DeviceProfile;

    /// The range table of a function code, empty for a single-range or
    /// unknown function.
    fn range_table(function: u8) -> &'static [RangeEntry];

    /// The one range of a function whose range byte is not read, on model
    /// `id`: it offers no range choices.
    fn fixed_range(_id: &str, _function: u8) -> Option<&'static str> {
        None
    }

    /// Unit and range label for a function's range index, `None` when the
    /// index is past that function's table.
    fn lookup_range(function: u8, range_idx: u8) -> Option<(&'static str, &'static str)> {
        resolve_range(
            Self::range_table(function),
            range_idx,
            Self::FUNCTION_TABLE,
            function,
        )
    }

    /// Set the flags [`common_flags`] does not: each meter puts a few of its
    /// own beyond the bits the two share.
    fn extra_flags(flags: &mut StatusFlags, status: &[u8]);

    /// Whether the status bytes say the meter shows its setup screen.
    fn setup_screen(_status: &[u8]) -> bool {
        false
    }

    /// Report the values in this meter's own status bytes that its spec
    /// does not document. Nothing to check by default.
    fn report_unrecognised_status(_id: &'static str, _status: &[u8]) {}

    /// How [`capture_steps`] words its steps for the registry entry `id`.
    fn step_text(id: &str) -> &'static StepText;

    /// Capture steps this meter needs on top of [`capture_steps`].
    fn extra_capture_steps() -> Vec<CaptureStep> {
        Vec::new()
    }

    /// The vendor ack burst the VC-890 brackets every exchange with. The
    /// VC-880 needs none, which is what the default does.
    fn ack(_transport: &dyn Transport) -> Result<()> {
        Ok(())
    }

    /// Take one live-data frame, with whatever the meter needs around the
    /// read: the VC-880 streams, the VC-890 has to be asked. `id` is the
    /// registry entry being read, for reports.
    fn read_live_frame(
        rx_buf: &mut Vec<u8>,
        transport: &dyn Transport,
        id: &'static str,
    ) -> Result<Vec<u8>>;

    /// Write one button press, with whatever the meter needs around the
    /// frame so that the reading which follows describes the new state.
    /// `id` is the registry entry being read, for reports.
    fn write_button(
        rx_buf: &mut Vec<u8>,
        transport: &dyn Transport,
        id: &'static str,
        cmd: u8,
    ) -> Result<()>;
}

/// Protocol implementation for both Voltcraft families, `M` supplying what
/// differs. Each family exports it under its own name.
pub(crate) struct Vc8x0Protocol<M: Vc8x0Model> {
    rx_buf: Vec<u8>,
    profile: DeviceProfile,
    /// Which dial position the readings say the meter is on, for the mode
    /// driver in [`crate::protocol::cycle`].
    dial: DialState,
    model: PhantomData<M>,
}

impl<M: Vc8x0Model> Default for Vc8x0Protocol<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Vc8x0Model> Vc8x0Protocol<M> {
    pub(crate) fn new() -> Self {
        Self::with_profile(M::profile())
    }

    /// Build the driver with a profile the family adjusted — the VC-880 one
    /// serves two model names.
    pub(crate) fn with_profile(profile: DeviceProfile) -> Self {
        Self {
            rx_buf: Vec::with_capacity(128),
            profile,
            dial: DialState::default(),
            model: PhantomData,
        }
    }

    /// The frame-reassembly buffer, for tests that seed or inspect the
    /// bytes it holds.
    #[cfg(test)]
    pub(crate) fn rx_buf(&mut self) -> &mut Vec<u8> {
        &mut self.rx_buf
    }
}

impl<M: Vc8x0Model> Protocol for Vc8x0Protocol<M> {
    fn delivery(&self) -> crate::protocol::Delivery {
        M::DELIVERY
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        self.rx_buf.clear();
        crate::protocol::framing::discard_queued(transport)
    }

    fn init(&mut self, _transport: &dyn Transport) -> Result<()> {
        // Neither meter needs a trigger: the VC-880 streams once the user
        // presses the PC button, and the VC-890 answers one request at a
        // time.
        debug!("{}: init (no trigger needed)", M::LOG);
        Ok(())
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        let payload = M::read_live_frame(&mut self.rx_buf, transport, self.profile.id)?;
        let measurement = parse_measurement::<M>(self.profile.id, &payload)?;
        // Readings are the only place the meter states its function, so
        // every one of them is what keeps the dial position current.
        self.dial
            .observe(M::dial(self.profile.id), measurement.mode_raw);
        Ok(measurement)
    }

    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        parse_measurement::<M>(self.profile.id, payload)
    }

    fn send_command(&mut self, transport: &dyn Transport, command: &str) -> Result<()> {
        let cmd_byte = command_byte(command)?;
        debug!("{}: sending command {command} ({cmd_byte:#04x})", M::LOG);
        M::ack(transport)?;
        transport.write(&build_command(cmd_byte))
    }

    fn get_name(&mut self, transport: &dyn Transport) -> Result<Option<String>> {
        M::ack(transport)?;
        read_device_name(&mut self.rx_buf, transport, M::LOG)
    }

    /// The Device ID names the model by its first digits (vc880 spec §5).
    fn entry_named(
        &self,
        name: &str,
    ) -> Option<&'static crate::protocol::registry::SelectableDevice> {
        devices::entry_for_device_id(name)
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    fn capture_steps(&self) -> Vec<CaptureStep> {
        let mut steps = capture_steps(M::step_text(self.profile.id));
        steps.extend(M::extra_capture_steps());
        steps
    }

    fn choices(&self, setting: Setting, current: &Measurement) -> Vec<Choice> {
        cycle::choices(self, setting, current)
    }

    fn select(&mut self, transport: &dyn Transport, setting: Setting, id: u16) -> Result<()> {
        cycle::select(self, transport, setting, id)
    }
}

impl<M: Vc8x0Model> CycleMeter for Vc8x0Protocol<M> {
    fn dial_positions(&self) -> &'static [DialPosition] {
        M::dial(self.profile.id)
    }

    fn dial_state(&self) -> &DialState {
        &self.dial
    }

    fn dial_state_mut(&mut self) -> &mut DialState {
        &mut self.dial
    }

    fn press(&mut self, transport: &dyn Transport, button: CycleButton) -> Result<()> {
        let name = self.button_name(button);
        let Some(cmd) = press_command(button) else {
            return Err(Unsupported::NoButton {
                model: M::NAME,
                button: name,
            }
            .into());
        };
        debug!("{}: pressing {name} ({cmd:#04x})", M::LOG);
        M::write_button(&mut self.rx_buf, transport, self.profile.id, cmd)
    }

    fn read(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        Protocol::request_measurement(self, transport)
    }

    fn mode_label(&self, mode: u16) -> Cow<'static, str> {
        resolve_function(M::FUNCTION_TABLE, mode as u8, M::LOG).0
    }

    fn settle(&self) -> Settle {
        M::SETTLE
    }

    fn button_name(&self, button: CycleButton) -> &'static str {
        button_name(button)
    }

    fn range_ladder(&self, mode: u16) -> Vec<Cow<'static, str>> {
        match u8::try_from(mode) {
            Ok(function) if M::fixed_range(self.profile.id, function).is_some() => Vec::new(),
            Ok(function) => range_ladder(M::range_table(function)),
            Err(_) => Vec::new(),
        }
    }

    /// The range byte is 0x30-based ASCII, so rung 1 arrives as 0x30.
    fn range_rung(&self, range_raw: u8) -> u16 {
        u16::from(range_raw.wrapping_sub(0x30)) + 1
    }

    fn set_auto_range(&mut self, transport: &dyn Transport) -> Result<()> {
        debug!("{}: sending auto-range ({CMD_RANGE_AUTO:#04x})", M::LOG);
        M::write_button(&mut self.rx_buf, transport, self.profile.id, CMD_RANGE_AUTO)
    }

    fn flag_states(&self, setting: cycle::FlagSetting, _mode: u16) -> &'static [u16] {
        flag_states(setting)
    }

    fn exit_flag(&mut self, transport: &dyn Transport, setting: cycle::FlagSetting) -> Result<()> {
        match setting {
            cycle::FlagSetting::MinMax => {
                debug!(
                    "{}: exiting MAX/MIN/AVG ({CMD_EXIT_MAX_MIN_AVG:#04x})",
                    M::LOG
                );
                M::write_button(
                    &mut self.rx_buf,
                    transport,
                    self.profile.id,
                    CMD_EXIT_MAX_MIN_AVG,
                )
            }
            // HOLD and REL press their own button back off, and neither
            // meter has Peak, so the driver never asks this of them.
            other => Err(unsupported_setting(other.setting())),
        }
    }
}

/// Every label both families' parsers and choice lists produce: each
/// function's name and its range labels, and
/// [`cycle::all_choice_labels`], for each registry entry.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    labels_of(&vc880::Vc880Protocol::new(), out);
    labels_of(&vc880::Vc880Protocol::for_model(devices::VC650BT.id), out);
    labels_of(&vc890::Vc890Protocol::new(), out);
}

#[cfg(any(test, feature = "test-support"))]
fn labels_of<M: Vc8x0Model>(protocol: &Vc8x0Protocol<M>, out: &mut crate::text::Labels) {
    use crate::text::TextKind;
    let by = protocol.profile.id;
    for &(_, name, _) in M::FUNCTION_TABLE {
        out.add(TextKind::Mode, name, by);
    }
    for function in 0..=u8::MAX {
        for range_idx in 0..=u8::MAX {
            if let Some((_, label)) = M::lookup_range(function, range_idx) {
                out.add(TextKind::Range, label, by);
            }
        }
    }
    let modes = M::FUNCTION_TABLE.iter().map(|&(code, ..)| u16::from(code));
    cycle::all_choice_labels(protocol, modes, by, out);
}

/// Parse one live-data payload into a [`Measurement`].
///
/// The steps are the same on both meters — length guard, function code,
/// range byte, main display, status flags, value — and the header they open
/// with is at the same offsets: type byte, function, range, then the 7 ASCII
/// bytes of the main display. What differs is where the status bytes start
/// and which extra flags they carry, both of which the model states; each
/// family module maps its own payload byte for byte.
///
/// Data outside the spec is reported through `report_unknown`, under `id`,
/// the registry entry being read: the VC650BT reads with the VC-880's model.
pub(crate) fn parse_measurement<M: Vc8x0Model>(
    id: &'static str,
    payload: &[u8],
) -> Result<Measurement> {
    // vc880 spec §3/§4 (39-byte frame) and the vc890 spec's live data frame
    // (66 bytes): nothing else carries type 0x01. A longer payload parses
    // from its first bytes, a shorter one is refused.
    if payload.len() != M::PAYLOAD_LEN {
        report_unknown(
            id,
            "frame length",
            format_args!(
                "{} payload bytes, expected {}",
                payload.len(),
                M::PAYLOAD_LEN
            ),
        );
    }
    check_len(M::LOG, payload, M::PAYLOAD_LEN)?;

    let function_code = payload[1];
    let range_raw = payload[2];
    let main_bytes = &payload[3..10];
    let status_bytes = &payload[M::STATUS_AT..M::PAYLOAD_LEN];

    let (mode, base_unit) = resolve_function(M::FUNCTION_TABLE, function_code, M::LOG);

    let (unit, range_label) = unit_and_range::<M>(id, function_code, range_raw, base_unit);

    let (display_str, display_trimmed) = main_display(main_bytes);

    let (mut flags, ol1) = common_flags(status_bytes);
    M::extra_flags(&mut flags, status_bytes);

    let setup = M::setup_screen(status_bytes);
    report_unrecognised_fields::<M>(
        id,
        function_code,
        &display_trimmed,
        status_bytes,
        setup,
        overloaded(ol1, &display_trimmed),
    );

    let value = parse_value(id, ol1, &display_trimmed, setup);

    Ok(Measurement {
        mode,
        mode_raw: function_code as u16,
        range_raw,
        unit: Cow::Borrowed(unit),
        range_label: Cow::Borrowed(range_label),
        display_raw: Some(display_str),
        flags,
        ..Measurement::from_payload(payload, value)
    })
}

/// The unit and range label `range_raw` names in `function`, whose unit with
/// no range is `base_unit`.
///
/// vc880 spec §4.2, vc890 spec "Range Tables": the range byte is 0x30 plus an
/// index into the function's table. Past the table, only a table whose rows
/// change the unit leaves the scale unknown. The specs describe no range byte
/// for a single-range function (an empty table), and the vendor never reads
/// LPF's, so neither is reported.
fn unit_and_range<M: Vc8x0Model>(
    id: &'static str,
    function: u8,
    range_raw: u8,
    base_unit: &'static str,
) -> (&'static str, &'static str) {
    if let Some(label) = M::fixed_range(id, function) {
        return (base_unit, label);
    }
    if let Some(found) = M::lookup_range(function, range_raw.wrapping_sub(0x30)) {
        return found;
    }
    let table = M::range_table(function);
    let unit = if table.iter().any(|row| !row.unit_override.is_empty()) {
        unknown_scale(
            id,
            "range byte",
            format_args!("{range_raw:#04x} for function {function:#04x}"),
        )
    } else {
        if function != M::LOW_PASS && !table.is_empty() {
            report_unknown(
                id,
                "range byte",
                format_args!("{range_raw:#04x} for function {function:#04x}"),
            );
        }
        base_unit
    };
    (unit, "")
}

/// Report what in a live-data payload the spec does not document: the
/// function code, the sign bit against the display, and the status bits.
/// Nothing here changes the reading.
///
/// `display` is the whitespace-stripped main display; `setup` says the meter
/// shows its setup screen, whose words are not a reading, and `overload` that
/// it shows an overload.
fn report_unrecognised_fields<M: Vc8x0Model>(
    id: &'static str,
    function: u8,
    display: &str,
    status: &[u8],
    setup: bool,
    overload: bool,
) {
    // vc880 spec §4.1, vc890 spec "Function Codes".
    if function > LAST_FUNCTION {
        report_unknown(id, "function code", format_args!("{function:#04x}"));
    }
    // vc880 spec §4.3, vc890 spec byte 56: Sign1 is the main display's sign.
    // The reading is the display text as sent (vc880 spec §4, "Display
    // values"), so a negative one carries its '-'. An overload has no digits
    // to sign, and neither spec says what the bit does there.
    if status[0] & STATUS0_SIGN1 != 0 && !setup && !overload && !display.contains('-') {
        report_unknown(
            id,
            "sign bit",
            format_args!(
                "frame byte {} = {:#04x}, display {display:?}",
                M::STATUS_AT + PAYLOAD_AT,
                status[0]
            ),
        );
    }
    // vc880 spec §4.3, vc890 spec bytes 56-61: any bit the spec leaves
    // unnamed, bar a possible ASCII prefix.
    for (i, (&byte, &named)) in status.iter().zip(M::NAMED_STATUS_BITS).enumerate() {
        if byte & !(named | POSSIBLE_ASCII_PREFIX) != 0 {
            report_unknown(
                id,
                "status bits",
                format_args!("frame byte {} = {byte:#04x}", M::STATUS_AT + PAYLOAD_AT + i),
            );
        }
    }
    M::report_unrecognised_status(id, status);
}

/// Detection for the VC-880: the meter streams live frames unprompted once
/// its PC button is pressed, so there is nothing to send.
pub(crate) static VC880_FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Vc880,
    label: "vc-880 stream",
    trigger: None,
    send_after: &[],
    checksummed: true,
    claims_info_links: false,
    recognise: recognise_vc880,
};

/// Detection for the VC-890: the meter answers nothing but the `0x5E` poll
/// behind the vendor's ack burst, which is what the trigger sends.
pub(crate) static VC890_FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Vc890,
    label: "vc-890 poll",
    trigger: Some(vc890::request_live),
    send_after: &[],
    checksummed: true,
    claims_info_links: false,
    recognise: recognise_vc890,
};

fn recognise_vc880(buf: &[u8], _probing: &Probing) -> Option<Evidence> {
    recognise_live::<vc880::Vc880Model>(buf)
}

fn recognise_vc890(buf: &[u8], _probing: &Probing) -> Option<Evidence> {
    recognise_live::<vc890::Vc890Model>(buf)
}

/// A live-data frame of `M`'s length: the type byte is the same on both
/// meters, so only the payload length tells them apart.
fn recognise_live<M: Vc8x0Model>(buf: &[u8]) -> Option<Evidence> {
    for start in framing::abcd_header_offsets(buf) {
        let Ok(Some((payload, _))) = framing::extract_frame_abcd_be16(&buf[start..]) else {
            continue;
        };
        if payload.first() == Some(&MSG_TYPE_LIVE_DATA) && payload.len() == M::PAYLOAD_LEN {
            return Some(Evidence::Model {
                device: M::DETECTED,
                reported_name: None,
            });
        }
    }
    None
}

/// Every unit a reading of this family can carry, for
/// [`crate::protocol::all_units`].
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    out.insert("");
    units_of::<vc880::Vc880Model>(out);
    units_of::<vc890::Vc890Model>(out);
}

#[cfg(test)]
fn units_of<M: Vc8x0Model>(out: &mut crate::protocol::Units) {
    out.extend(M::FUNCTION_TABLE.iter().map(|&(_, _, unit)| unit));
    for function in 0..=u8::MAX {
        for range_idx in 0..=u8::MAX {
            if let Some((unit, _)) = M::lookup_range(function, range_idx) {
                out.insert(unit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A live frame payload: the type byte, then display fields the
    /// recogniser never looks at.
    fn live_payload(len: usize) -> Vec<u8> {
        let mut payload = vec![b'0'; len];
        payload[0] = MSG_TYPE_LIVE_DATA;
        payload
    }

    fn recognise(buf: &[u8]) -> Option<Evidence> {
        super::recognise_vc880(buf, &Probing::default())
            .or_else(|| super::recognise_vc890(buf, &Probing::default()))
    }

    /// Only the payload length separates the two meters' live frames.
    #[test]
    fn the_payload_length_picks_the_meter() {
        for (len, device) in [
            (vc880::Vc880Model::PAYLOAD_LEN, &devices::VC880),
            (vc890::Vc890Model::PAYLOAD_LEN, &devices::VC890),
        ] {
            assert_eq!(
                recognise(&framing::test_frame_be16(&live_payload(len))),
                Some(Evidence::Model {
                    device,
                    reported_name: None,
                }),
                "a {len}-byte live payload is a {}",
                device.id
            );
        }
    }

    /// Any other length is some other family's frame, or junk.
    #[test]
    fn other_lengths_are_not_voltcraft_frames() {
        for len in [1, 14, 33, 35, 60, 62] {
            assert_eq!(
                recognise(&framing::test_frame_be16(&live_payload(len))),
                None,
                "a {len}-byte payload is not a live frame"
            );
        }
    }

    /// Detection listens to every meter: checksummed frames of another type
    /// or length identify nothing and report nothing.
    #[test]
    fn detection_does_not_report_other_frames() {
        let mut buf = framing::test_frame_be16(&[0x05, 0x00]);
        buf.extend(framing::test_frame_be16(&live_payload(35)));
        let (evidence, reports) = crate::protocol::capture_reports(|| recognise(&buf));
        assert_eq!(evidence, None);
        assert!(reports.is_empty(), "{reports:?}");
    }

    #[test]
    fn build_command_checksum() {
        let frame = build_command(0x4A);
        assert_eq!(frame.len(), 6);
        assert_eq!(&frame[..4], &[0xAB, 0xCD, 0x03, 0x4A]);
        let sum: u16 = frame[..4].iter().map(|&b| b as u16).sum();
        assert_eq!(frame[4], (sum >> 8) as u8);
        assert_eq!(frame[5], (sum & 0xFF) as u8);
    }

    /// A script written against the names these meters listed first keeps
    /// pressing the same keys, and the list stays the shared names alone.
    #[test]
    fn the_first_names_still_press_their_keys() {
        for (first, shared) in [
            ("max_min_avg", "minmax"),
            ("exit_max_min_avg", "exit_minmax"),
            ("range_auto", "auto"),
            ("range_manual", "range"),
        ] {
            assert_eq!(
                command_byte(first).unwrap(),
                command_byte(shared).unwrap(),
                "{first}"
            );
            assert!(!COMMANDS.contains(&first), "{first}");
            assert!(COMMANDS.contains(&shared), "{shared}");
        }
    }

    #[test]
    fn command_byte_known() {
        // The range driver presses the same byte "range" sends.
        assert_eq!(command_byte("range").unwrap(), CMD_RANGE_MANUAL);
        assert_eq!(command_byte("auto").unwrap(), CMD_RANGE_AUTO);
        assert_eq!(command_byte("hold").unwrap(), 0x4A);
        assert_eq!(command_byte("rel").unwrap(), 0x48);
        // The flag-setting driver presses the same bytes.
        assert_eq!(press_command(cycle::CycleButton::Hold), Some(0x4A));
        assert_eq!(press_command(cycle::CycleButton::Rel), Some(0x48));
        assert_eq!(press_command(cycle::CycleButton::MinMax), Some(0x49));
        assert_eq!(command_byte("minmax").unwrap(), CMD_MAX_MIN_AVG);
        assert_eq!(command_byte("exit_minmax").unwrap(), CMD_EXIT_MAX_MIN_AVG);
        // Neither meter has these two.
        assert_eq!(press_command(cycle::CycleButton::Hz), None);
        assert_eq!(press_command(cycle::CycleButton::Peak), None);
        assert_eq!(command_byte("light").unwrap(), 0x4B);
        // The mode driver presses the same byte the "select" command sends.
        assert_eq!(command_byte("select").unwrap(), CMD_SELECT);
    }

    #[test]
    fn command_byte_unknown() {
        assert!(command_byte("nonexistent").is_err());
    }
}

/// The test bodies both families share, in the shape
/// [`cycle::assert_table_invariants`] set: an assertion helper the family's
/// own `#[test]` calls, so a failure still names the meter it broke on.
///
/// What differs between the two — the function codes, the range labels —
/// is an argument. A test whose *content* is those numbers (the parse and
/// snapshot cases, the range table, each meter's write choreography) stays
/// in its family's module.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::error::Error;
    use crate::flags::StatusFlags;
    use crate::protocol::capture_reports;
    use crate::protocol::test_support::{FlagBits, assert_flag_bits, snapshot};
    use crate::transport::mock::MockTransport;

    /// [`super::parse_measurement`] as `M`'s own entry reads.
    pub(crate) fn parse_measurement<M: Vc8x0Model>(payload: &[u8]) -> Result<Measurement> {
        super::parse_measurement::<M>(M::DETECTED.id, payload)
    }

    /// Build a live-data payload for `M`: the header, the 7-byte main
    /// display, blanks through the display fields the parser ignores, then
    /// `status`.
    pub(crate) fn make_payload<M: Vc8x0Model>(
        function: u8,
        range: u8,
        main_display: &[u8; 7],
        status: &[u8],
    ) -> Vec<u8> {
        let mut p = vec![MSG_TYPE_LIVE_DATA, function, range];
        p.extend_from_slice(main_display);
        p.resize(M::STATUS_AT, b' ');
        p.extend_from_slice(status);
        assert_eq!(p.len(), M::PAYLOAD_LEN, "status block is the wrong length");
        p
    }

    /// A status block with every bit clear.
    pub(crate) fn zero_status<M: Vc8x0Model>() -> Vec<u8> {
        vec![0u8; M::PAYLOAD_LEN - M::STATUS_AT]
    }

    /// A status block with the MANUAL range bit set (status byte 2, bit 1).
    pub(crate) fn manual_status<M: Vc8x0Model>() -> Vec<u8> {
        let mut s = zero_status::<M>();
        s[2] |= 0x02;
        s
    }

    /// One reading through `request_measurement`, the way the mode driver
    /// gets its picture of the dial.
    ///
    /// The frame is fed in two chunks: `read_frame` reads at most 64 bytes
    /// at a time and a VC-890 live-data frame is 66.
    pub(crate) fn read_one<M: Vc8x0Model>(function: u8) -> (Vc8x0Protocol<M>, Measurement) {
        let payload = make_payload::<M>(function, 0x30, b"  1.234", &zero_status::<M>());
        let frame = framing::test_frame_be16(&payload);
        let (head, tail) = frame.split_at(32);
        let transport = MockTransport::new(vec![head.to_vec(), tail.to_vec()]);
        let mut proto = Vc8x0Protocol::<M>::new();
        let m = proto
            .request_measurement(&transport)
            .expect("the frame parses");
        (proto, m)
    }

    pub(crate) fn ids(choices: &[Choice]) -> Vec<u16> {
        choices.iter().map(|c| c.id).collect()
    }

    pub(crate) fn labels(choices: &[Choice]) -> Vec<String> {
        choices.iter().map(|c| c.label.to_string()).collect()
    }

    pub(crate) fn current_ids(choices: &[Choice]) -> Vec<u16> {
        choices.iter().filter(|c| c.current).map(|c| c.id).collect()
    }

    /// Every code in the model's function table decodes to a named mode.
    pub(crate) fn assert_all_functions_named<M: Vc8x0Model>() {
        for &(code, _, _) in M::FUNCTION_TABLE {
            let payload = make_payload::<M>(code, 0x30, b"  1.234", &zero_status::<M>());
            let m = parse_measurement::<M>(&payload).unwrap();
            assert!(
                !crate::protocol::is_unknown_mode(&m.mode),
                "function {code:#04x} should be known"
            );
        }
    }

    /// OL1 — status byte 2, bit 2 — reads as overload.
    pub(crate) fn assert_overload_flag<M: Vc8x0Model>(function: u8) {
        let mut status = zero_status::<M>();
        status[2] = 0x04; // OL1
        let payload = make_payload::<M>(function, 0x30, b"     OL", &status);
        let m = parse_measurement::<M>(&payload).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload));
    }

    /// Each named status bit alone (`M::NAMED_STATUS_BITS`) against the
    /// whole flag set, on a negative reading so the sign bit has its digit.
    ///
    /// Byte 1 is REL, AVG, MIN and MAX (bits 0-3) and byte 2 bit 0 HOLD and
    /// bit 1 the inverted AUTO (MANUAL) on both meters; `own` lists the
    /// model's other bytes that set a flag. Every other named bit sets none:
    /// OL1 and OL2, the signs, and the comparator's limits and result (byte
    /// 0 bits 0-1, byte 4 bits 0-1), which no flag carries.
    pub(crate) fn assert_status_bits<M: Vc8x0Model>(
        function: u8,
        base: StatusFlags,
        own: &[(usize, FlagBits)],
    ) {
        use crate::flags::Flag::*;
        let shared: [(usize, FlagBits); 2] = [
            (
                1,
                &[
                    (0x01, &[Rel]),
                    (0x02, &[Avg]),
                    (0x04, &[Min]),
                    (0x08, &[Max]),
                ],
            ),
            (2, &[(0x01, &[Hold]), (0x02, &[AutoRange])]),
        ];
        for (byte, &named) in M::NAMED_STATUS_BITS.iter().enumerate() {
            let table = shared
                .iter()
                .chain(own)
                .find(|(at, _)| *at == byte)
                .map_or(&[][..], |(_, table)| *table);
            assert_flag_bits(u32::from(named), base, table, |bit| {
                let mut status = zero_status::<M>();
                status[byte] = bit as u8;
                let payload = make_payload::<M>(function, 0x30, b" -1.234", &status);
                parse_measurement::<M>(&payload).unwrap().flags
            });
        }
    }

    /// The whole range table as one string: every function code crossed
    /// with every range index, rendered `unit|range_label` (`-` where the
    /// lookup returns None).
    pub(crate) fn render_range_table<M: Vc8x0Model>() -> String {
        (0x00u8..=0x12)
            .map(|function| {
                let cells: Vec<String> = (0u8..=8)
                    .map(|range_idx| match M::lookup_range(function, range_idx) {
                        Some((unit, label)) => format!("{unit}|{label}"),
                        None => "-".to_string(),
                    })
                    .collect();
                format!("{function:#04x}: {}", cells.join(" "))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The name comes from the DeviceID answer, asked for after `acks`
    /// (the writes `M::ack` makes): a live frame before it is skipped, and
    /// a blank or short answer names nothing.
    pub(crate) fn assert_device_name<M: Vc8x0Model>(acks: &[&[u8]]) {
        let answer = |name: &[u8]| framing::test_frame_be16(&[&[0x00][..], name].concat());
        let live = framing::test_frame_be16(&make_payload::<M>(
            0x02,
            0x30,
            b"  1.234",
            &zero_status::<M>(),
        ));
        let named = answer(b"VC-8x0 test meter   ");
        for (reads, want) in [
            (vec![named.clone()], Some("VC-8x0 test meter")),
            (vec![answer(&[b' '; 20])], None),
            (vec![answer(b"VC-8x0 te")], None),
            (
                live.chunks(33).map(<[u8]>::to_vec).chain([named]).collect(),
                Some("VC-8x0 test meter"),
            ),
        ] {
            let transport = MockTransport::new(reads);
            let name = Vc8x0Protocol::<M>::new().get_name(&transport).unwrap();
            assert_eq!(name.as_deref(), want);
            // GetDeviceID, 0x00. Checksum: 0xAB + 0xCD + 0x03 + 0x00 = 0x017B
            let get_id: &[u8] = &[0xAB, 0xCD, 0x03, 0x00, 0x01, 0x7B];
            let wrote: Vec<&[u8]> = acks.iter().copied().chain([get_id]).collect();
            assert_eq!(*transport.written.borrow(), wrote);
        }
    }

    /// The dial table holds together: `shared_modes` are the codes this
    /// meter deliberately reports from more than one position.
    pub(crate) fn assert_dial_table_is_well_formed<M: Vc8x0Model>(shared_modes: &[u16]) {
        cycle::assert_table_invariants(
            M::DIAL,
            shared_modes,
            // Neither meter has an Hz/% button; SHIFT/SETUP is the only one.
            &[CycleButton::Select],
            &|mode| resolve_function(M::FUNCTION_TABLE, mode as u8, M::LOG).0,
        );
    }

    /// A reading records the mode and the dial position it implies.
    pub(crate) fn assert_reading_records_dial_position<M: Vc8x0Model>(
        function: u8,
        position: usize,
    ) {
        let (proto, _) = read_one::<M>(function);
        assert_eq!(proto.dial_state().last_mode(), Some(u16::from(function)));
        assert_eq!(
            proto.dial_state().position(),
            Some(position),
            "the position {function:#04x} sits on"
        );
    }

    /// The Ω position offers diode and continuity too, in `expected` order.
    pub(crate) fn assert_ohm_position_lists_diode_and_continuity<M: Vc8x0Model>(
        ohm: u8,
        expected: &[u16],
    ) {
        let (proto, m) = read_one::<M>(ohm);
        let choices = proto.choices(Setting::Mode, &m);
        assert_eq!(ids(&choices), expected);
        assert_eq!(labels(&choices), ["Ω", "Diode", "Continuity"]);
        assert_eq!(current_ids(&choices), vec![u16::from(ohm)]);
    }

    /// The resistance ladder is offered with Auto first, and a reading on
    /// the third rung marks that rung current.
    pub(crate) fn assert_resistance_ladder<M: Vc8x0Model>(ohm: u8, rungs: &[&str]) {
        // Range byte 0x32 is the third rung.
        let m = parse_measurement::<M>(&make_payload::<M>(
            ohm,
            0x32,
            b" 12.345",
            &manual_status::<M>(),
        ))
        .expect("the frame parses");
        let proto = Vc8x0Protocol::<M>::new();
        let choices = proto.choices(Setting::Range, &m);
        assert_eq!(
            ids(&choices),
            (0..=rungs.len() as u16).collect::<Vec<_>>(),
            "Auto plus one id per rung"
        );
        let expected: Vec<&str> = std::iter::once("Auto")
            .chain(rungs.iter().copied())
            .collect();
        assert_eq!(labels(&choices), expected);
        assert_eq!(current_ids(&choices), vec![3]);
    }

    /// A function with one range or none offers no range choice at all.
    pub(crate) fn assert_no_range_choices<M: Vc8x0Model>(functions: &[u8]) {
        let proto = Vc8x0Protocol::<M>::new();
        for &function in functions {
            let m = parse_measurement::<M>(&make_payload::<M>(
                function,
                0x30,
                b"  1.234",
                &manual_status::<M>(),
            ))
            .expect("the frame parses");
            assert!(
                proto.choices(Setting::Range, &m).is_empty(),
                "function {function:#04x} should offer no range"
            );
        }
    }

    /// MAX/MIN/AVG is a three-step ring plus off, with AVG lit; HOLD and
    /// REL are plain toggles and Peak is not a function of these meters.
    pub(crate) fn assert_minmax_ring<M: Vc8x0Model>(volts: u8) {
        /// Status byte 1: bit0=Rel, bit1=Avg, bit2=Min, bit3=Max.
        const S_AVG: u8 = 0x02;

        let mut status = zero_status::<M>();
        status[1] = S_AVG;
        let m = parse_measurement::<M>(&make_payload::<M>(volts, 0x31, b" 12.345", &status))
            .expect("the frame parses");
        assert!(m.flags.avg);

        let proto = Vc8x0Protocol::<M>::new();
        let choices = proto.choices(Setting::MinMax, &m);
        assert_eq!(
            choices.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        assert_eq!(
            choices.iter().map(|c| c.label.as_ref()).collect::<Vec<_>>(),
            vec!["off", "MAX", "MIN", "AVG"]
        );
        assert!(choices[3].current, "AVG is lit");

        assert_eq!(proto.choices(Setting::Hold, &m).len(), 2);
        assert_eq!(proto.choices(Setting::Rel, &m).len(), 2);
        assert!(proto.choices(Setting::Peak, &m).is_empty());
    }

    /// A button neither meter has: refused, and nothing written.
    pub(crate) fn assert_button_refused<M: Vc8x0Model>(button: CycleButton, name: &str) {
        let transport = MockTransport::new(vec![]);
        let mut proto = Vc8x0Protocol::<M>::new();
        let err = proto.press(&transport, button).unwrap_err();
        assert!(
            matches!(&err, Error::UnsupportedCommand(Unsupported::NoButton { model, button })
                if *model == M::NAME && *button == name),
            "got {err:?}"
        );
        assert!(transport.written.borrow().is_empty());
    }

    /// One RANGE press writes the manual-range command frame.
    ///
    /// `command_frame` is the family's own check of the write shape — the
    /// VC-880 sends the frame bare, the VC-890 behind its ack burst — and
    /// returns the command frame out of it.
    pub(crate) fn assert_range_button_writes_the_range_frame<M: Vc8x0Model>(
        command_frame: &dyn Fn(&MockTransport) -> Vec<u8>,
    ) {
        let transport = MockTransport::new(vec![]);
        let mut proto = Vc8x0Protocol::<M>::new();
        proto
            .press(&transport, CycleButton::Range)
            .expect("the frame is written");
        assert_eq!(
            command_frame(&transport),
            build_command(CMD_RANGE_MANUAL),
            "RANGE is command 0x46"
        );
    }

    /// Returning to auto-ranging writes its own command, not a RANGE press.
    ///
    /// `command_frame` as in [`assert_range_button_writes_the_range_frame`].
    pub(crate) fn assert_auto_range_writes_the_auto_frame<M: Vc8x0Model>(
        command_frame: &dyn Fn(&MockTransport) -> Vec<u8>,
    ) {
        let transport = MockTransport::new(vec![]);
        let mut proto = Vc8x0Protocol::<M>::new();
        proto.set_auto_range(&transport).expect("written");
        assert_eq!(
            command_frame(&transport),
            build_command(CMD_RANGE_AUTO),
            "AUTO is command 0x47"
        );
    }

    /// One SHIFT/SETUP press writes the six-byte SELECT command frame.
    ///
    /// `command_frame` as in [`assert_range_button_writes_the_range_frame`].
    pub(crate) fn assert_select_writes_the_shift_setup_frame<M: Vc8x0Model>(
        command_frame: &dyn Fn(&MockTransport) -> Vec<u8>,
    ) {
        let transport = MockTransport::new(vec![]);
        let mut proto = Vc8x0Protocol::<M>::new();
        proto
            .press(&transport, CycleButton::Select)
            .expect("the frame is written");
        let frame = command_frame(&transport);
        assert_eq!(
            frame,
            build_command(CMD_SELECT),
            "SHIFT/SETUP is command 0x4C"
        );
        assert_eq!(frame.len(), 6);
    }

    /// Each flag button writes its own command byte.
    ///
    /// `command_frame` as in [`assert_range_button_writes_the_range_frame`].
    pub(crate) fn assert_flag_buttons_write_their_bytes<M: Vc8x0Model>(
        command_frame: &dyn Fn(&MockTransport) -> Vec<u8>,
    ) {
        for (button, byte) in [
            (CycleButton::Hold, 0x4Au8),
            (CycleButton::Rel, 0x48),
            (CycleButton::MinMax, 0x49),
        ] {
            let transport = MockTransport::new(vec![]);
            let mut proto = Vc8x0Protocol::<M>::new();
            proto.press(&transport, button).expect("written");
            assert_eq!(command_frame(&transport), build_command(byte), "{button:?}");
        }
    }

    // --- Unrecognised data --------------------------------------------------

    /// Parse `payload` for `M` and return what the parse reported.
    pub(crate) fn parse_capturing<M: Vc8x0Model>(
        payload: &[u8],
    ) -> (Result<Measurement>, Vec<String>) {
        capture_reports(|| parse_measurement::<M>(payload))
    }

    /// The line `M` reports `value` of kind `what` with.
    fn report<M: Vc8x0Model>(what: &str, value: &str) -> String {
        format!("{}: unrecognised {what}: {value}", M::LOG)
    }

    /// A reading's snapshot without the payload length, for comparing a
    /// frame with a longer copy of itself.
    fn snapshot_without_length(m: &Measurement) -> String {
        snapshot(m)
            .lines()
            .filter(|l| !l.starts_with("raw_payload="))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A function code past 0x12 is reported and still labelled Unknown;
    /// naming one for a label is not a reading and reports nothing.
    pub(crate) fn assert_unknown_function_reported<M: Vc8x0Model>() {
        let payload = make_payload::<M>(0x13, 0x30, b"  1.234", &zero_status::<M>());
        let (m, reports) = parse_capturing::<M>(&payload);
        assert_eq!(m.unwrap().mode, "Unknown(0x13)");
        assert_eq!(reports, [report::<M>("function code", "0x13")]);

        let proto = Vc8x0Protocol::<M>::new();
        let (label, reports) = capture_reports(|| proto.mode_label(0x13));
        assert_eq!(label, "Unknown(0x13)");
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Past a table whose rows change the unit, `functions` read with no
    /// unit, reported: the base unit could be off by 10⁹.
    pub(crate) fn assert_unknown_scale_has_no_unit<M: Vc8x0Model>(functions: &[u8]) {
        for &function in functions {
            for range in [0x2F, 0x39] {
                let payload = make_payload::<M>(function, range, b"  1.234", &zero_status::<M>());
                let (m, reports) = parse_capturing::<M>(&payload);
                let m = m.unwrap();
                assert!(matches!(m.value, MeasuredValue::Normal(v) if v == 1.234));
                assert_eq!((m.unit.as_ref(), m.range_label.as_ref()), ("", ""));
                assert_eq!(
                    reports,
                    [report::<M>(
                        "range byte",
                        &format!("{range:#04x} for function {function:#04x}")
                    )]
                );
            }
        }
    }

    /// A range byte past `volts`' four-rung table, or below 0x30, is
    /// reported. Every row is in volts, so the reading keeps its unit.
    pub(crate) fn assert_range_past_the_table_reported<M: Vc8x0Model>(volts: u8) {
        for range in [0x34, 0x2F] {
            let payload = make_payload::<M>(volts, range, b"  1.234", &zero_status::<M>());
            let (m, reports) = parse_capturing::<M>(&payload);
            let m = m.unwrap();
            assert_eq!((m.unit.as_ref(), m.range_label.as_ref()), ("V", ""));
            assert_eq!(
                reports,
                [report::<M>(
                    "range byte",
                    &format!("{range:#04x} for function {volts:#04x}")
                )]
            );
        }
    }

    /// Nothing is reported for the range byte of `functions`, and they keep
    /// their unit: they have no
    /// range table or whose range byte the vendor never reads.
    pub(crate) fn assert_unread_range_bytes_are_silent<M: Vc8x0Model>(functions: &[u8]) {
        for &function in functions {
            for range in [0x2F, 0x31, 0x39, 0xFF] {
                let payload = make_payload::<M>(function, range, b"  1.234", &zero_status::<M>());
                let (m, reports) = parse_capturing::<M>(&payload);
                let base = M::FUNCTION_TABLE.iter().find(|row| row.0 == function);
                assert_eq!(m.unwrap().unit, base.unwrap().2, "{function:#04x}");
                assert!(
                    reports.is_empty(),
                    "function {function:#04x} range {range:#04x}: {reports:?}"
                );
            }
        }
    }

    /// Sign1 on a display without a '-' is reported and the value kept as
    /// sent; with the '-' it is a negative reading. `frame_byte` is status
    /// byte 0's offset in the frame.
    pub(crate) fn assert_sign_bit_without_minus_reported<M: Vc8x0Model>(frame_byte: usize) {
        let mut status = zero_status::<M>();
        status[0] = 0x04;
        let payload = make_payload::<M>(0x00, 0x30, b"  1.234", &status);
        let (m, reports) = parse_capturing::<M>(&payload);
        assert!(matches!(m.unwrap().value, MeasuredValue::Normal(v) if (v - 1.234).abs() < 1e-9));
        assert_eq!(
            reports,
            [report::<M>(
                "sign bit",
                &format!("frame byte {frame_byte} = 0x04, display \"1.234\"")
            )]
        );

        let payload = make_payload::<M>(0x00, 0x30, b" -1.234", &status);
        let (_, reports) = parse_capturing::<M>(&payload);
        assert!(reports.is_empty(), "{reports:?}");

        // An overload has no digits to sign, however it is marked, and
        // neither do dashes.
        let payload = make_payload::<M>(0x00, 0x30, b"     OL", &status);
        let (m, reports) = parse_capturing::<M>(&payload);
        assert!(matches!(m.unwrap().value, MeasuredValue::Overload));
        assert!(reports.is_empty(), "{reports:?}");
        let payload = make_payload::<M>(0x00, 0x30, b"  -----", &status);
        let (m, reports) = parse_capturing::<M>(&payload);
        assert!(matches!(m.unwrap().value, MeasuredValue::NoReading("---")));
        assert!(reports.is_empty(), "{reports:?}");
        // A point among the dashes changes nothing.
        for display in [b"   .---", b"   ---.", b"  -.---"] {
            let payload = make_payload::<M>(0x00, 0x30, display, &zero_status::<M>());
            let (m, reports) = parse_capturing::<M>(&payload);
            assert!(
                matches!(m.unwrap().value, MeasuredValue::NoReading("---")),
                "{display:?}"
            );
            assert!(reports.is_empty(), "{display:?}: {reports:?}");
        }
        // Too few are not dashes.
        let payload = make_payload::<M>(0x00, 0x30, b"    .--", &zero_status::<M>());
        let (m, reports) = parse_capturing::<M>(&payload);
        assert!(matches!(m.unwrap().value, MeasuredValue::NoReading("?")));
        assert_eq!(reports.len(), 1, "{reports:?}");
        let mut ol_status = status;
        ol_status[2] = 0x04;
        let payload = make_payload::<M>(0x00, 0x30, b"  1.234", &ol_status);
        let (m, reports) = parse_capturing::<M>(&payload);
        assert!(matches!(m.unwrap().value, MeasuredValue::Overload));
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Each bit of `unnamed[i]` set alone in status byte `i` is reported,
    /// and the reading stays what it was. `frame_byte` is status byte 0's
    /// offset in the frame.
    pub(crate) fn assert_undefined_status_bits_reported<M: Vc8x0Model>(
        frame_byte: usize,
        unnamed: &[u8],
    ) {
        let clean = parse_measurement::<M>(&make_payload::<M>(
            0x00,
            0x30,
            b"  1.234",
            &zero_status::<M>(),
        ))
        .unwrap();
        for (i, &bits) in unnamed.iter().enumerate() {
            for bit in (0..8).map(|b| 1u8 << b).filter(|b| bits & b != 0) {
                let mut status = zero_status::<M>();
                status[i] = bit;
                let payload = make_payload::<M>(0x00, 0x30, b"  1.234", &status);
                let (m, reports) = parse_capturing::<M>(&payload);
                assert_eq!(snapshot(&m.unwrap()), snapshot(&clean));
                assert_eq!(
                    reports,
                    [report::<M>(
                        "status bits",
                        &format!("frame byte {} = {bit:#04x}", frame_byte + i)
                    )]
                );
            }
        }
    }

    /// A longer live payload is reported and parsed from its first bytes; a
    /// shorter one is reported and refused.
    pub(crate) fn assert_frame_length_reported<M: Vc8x0Model>() {
        let payload = make_payload::<M>(0x00, 0x31, b"  1.234", &zero_status::<M>());
        let expected = parse_measurement::<M>(&payload).unwrap();
        let len = M::PAYLOAD_LEN;

        let mut longer = payload.clone();
        longer.push(b' ');
        let (m, reports) = parse_capturing::<M>(&longer);
        assert_eq!(
            snapshot_without_length(&m.unwrap()),
            snapshot_without_length(&expected)
        );
        assert_eq!(
            reports,
            [report::<M>(
                "frame length",
                &format!("{} payload bytes, expected {len}", len + 1)
            )]
        );

        let (m, reports) = parse_capturing::<M>(&payload[..len - 1]);
        assert!(m.is_err());
        assert_eq!(
            reports,
            [report::<M>(
                "frame length",
                &format!("{} payload bytes, expected {len}", len - 1)
            )]
        );
    }

    /// Read one live frame for `M` queued behind a frame of each of `types`,
    /// and return what the read reported.
    pub(crate) fn frame_type_reports<M: Vc8x0Model>(types: &[u8]) -> Vec<String> {
        let mut stream: Vec<u8> = types
            .iter()
            .flat_map(|&t| framing::test_frame_be16(&[t, 0x00]))
            .collect();
        stream.extend(framing::test_frame_be16(&make_payload::<M>(
            0x00,
            0x30,
            b"  1.234",
            &zero_status::<M>(),
        )));
        // `read_frame` reads at most 64 bytes at a time.
        let transport = MockTransport::new(stream.chunks(32).map(<[u8]>::to_vec).collect());
        let mut rx_buf = Vec::new();
        let (payload, reports) =
            capture_reports(|| read_live::<M>(&mut rx_buf, &transport, M::DETECTED.id));
        assert_eq!(payload.unwrap().len(), M::PAYLOAD_LEN);
        reports
    }

    /// Parse the documented frames of `M` and return what they reported:
    /// every function code with each of its ranges, four display forms, and
    /// each status byte's named bits one at a time and all together, with
    /// and without a 0x30 prefix.
    pub(crate) fn documented_frame_reports<M: Vc8x0Model>() -> Vec<String> {
        let codes: Vec<u8> = M::FUNCTION_TABLE.iter().map(|e| e.0).collect();
        assert_eq!(codes, (0..=LAST_FUNCTION).collect::<Vec<_>>());
        capture_reports(|| {
            for &function in &codes {
                let rungs = M::range_table(function).len().max(1) as u8;
                for range in 0x30..0x30 + rungs {
                    for display in [b"  1.234", b" -1.234", b"     OL", b"    ---"] {
                        let status = zero_status::<M>();
                        parse_measurement::<M>(&make_payload::<M>(
                            function, range, display, &status,
                        ))
                        .unwrap();
                    }
                }
            }
            for (i, &named) in M::NAMED_STATUS_BITS.iter().enumerate() {
                let bits = (0..8).map(|b| 1u8 << b).filter(|b| named & b != 0);
                for value in bits.chain([named]) {
                    for prefix in [0, POSSIBLE_ASCII_PREFIX] {
                        let mut status = zero_status::<M>();
                        status[i] = value | prefix;
                        let payload = make_payload::<M>(0x00, 0x30, b" -1.234", &status);
                        parse_measurement::<M>(&payload).unwrap();
                    }
                }
            }
        })
        .1
    }

    /// Panic unless every label of `protocol`'s readings in each function
    /// at each of its ranges, and of the choices they offer, is listed.
    pub(crate) fn assert_labels_listed<M: Vc8x0Model>(protocol: &Vc8x0Protocol<M>) {
        let all = crate::text::listed();
        for &(function, ..) in M::FUNCTION_TABLE {
            let rungs = M::range_table(function).len().max(1) as u8;
            for range in 0x30..0x30 + rungs {
                let status = zero_status::<M>();
                let payload = make_payload::<M>(function, range, b"  1.234", &status);
                let m = parse_measurement::<M>(&payload).unwrap();
                crate::text::assert_listed(all, protocol, &m, protocol.profile.id);
            }
        }
    }

    /// Leaving MAX/MIN/AVG writes the exit command, not another press.
    pub(crate) fn assert_leaving_minmax_writes_the_exit_frame<M: Vc8x0Model>(
        command_frame: &dyn Fn(&MockTransport) -> Vec<u8>,
    ) {
        let transport = MockTransport::new(vec![]);
        let mut proto = Vc8x0Protocol::<M>::new();
        proto
            .exit_flag(&transport, cycle::FlagSetting::MinMax)
            .expect("written");
        assert_eq!(
            command_frame(&transport),
            build_command(CMD_EXIT_MAX_MIN_AVG),
            "ExitMaxMinAvg is command 0x43"
        );
    }
}
