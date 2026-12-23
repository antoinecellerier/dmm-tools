//! Voltcraft VC-880 / VC650BT multimeter protocol.
//!
//! Streaming protocol: meter streams live data continuously after the user
//! presses the PC button — no trigger command needed from the host.
//!
//! Frame format: identical to UT61E+ — AB CD header, BE16 checksum.
//! Reuses `extract_frame_abcd_be16()`.
//!
//! Live data frame (39 bytes): header(2) + length(1) + type(1) +
//!   function(1) + range(1) + main_value(7) + sub1(7) + sub2(7) +
//!   bar(3) + status(7) + checksum(2).
//!
//! The driver itself is [`super::Vc8x0Protocol`], shared with the
//! VC-890; this module is the [`Vc8x0Model`] it runs on.
//!
//! See docs/research/vc880/reverse-engineered-protocol.md

use super::{
    BUTTON_LABELS, COMMANDS, RangeEntry, StepText, Vc8x0Model, Vc8x0Protocol, build_command, re,
    read_live,
};
use crate::error::Result;
use crate::flags::StatusFlags;
use crate::protocol::cycle::{CycleButton, DialPosition, Ring, Settle};
use crate::protocol::framing;
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{CaptureStep, DeviceProfile, Expect, MeterKeys, Stability};
use crate::transport::Transport;
use log::debug;
use std::time::Duration;

/// Minimum payload length for a live data frame.
/// Payload from `extract_frame_abcd_be16` = everything between length byte
/// and checksum. For a 39-byte frame: type(1) + function(1) + range(1) +
/// main(7) + sub1(7) + sub2(7) + bar(3) + status(7) = 34 bytes.
const LIVE_DATA_PAYLOAD_LEN: usize = 34;

/// Function code table: (code, mode_name, unit).
///
/// From the vendor software's function table (spec §4.1). The unit here
/// is the base unit; the
/// actual unit depends on the range byte (e.g., function 0x06 can be
/// Ω, kΩ, or MΩ depending on range).
const FUNCTION_TABLE: &[(u8, &str, &str)] = &[
    (0x00, "DC V", "V"),
    (0x01, "AC+DC V", "V"),
    (0x02, "DC mV", "mV"),
    (0x03, "Frequency", "Hz"),
    (0x04, "Duty %", "%"),
    (0x05, "AC V", "V"),
    (0x06, "Ω", "Ω"),
    (0x07, "Diode", "V"),
    (0x08, "Continuity", "Ω"),
    (0x09, "Capacitance", "F"),
    (0x0A, "°C", "°C"),
    (0x0B, "°F", "°F"),
    (0x0C, "DC µA", "µA"),
    (0x0D, "AC µA", "µA"),
    (0x0E, "DC mA", "mA"),
    (0x0F, "AC mA", "mA"),
    (0x10, "DC A", "A"),
    (0x11, "AC A", "A"),
    (0x12, "ACV LPF", "V"),
];

/// The range table of a function code, empty for a single-range or unknown
/// function.
///
/// Range tables from the vendor software (spec §4.2), cross-referenced
/// against VC880 user manual pages 62-65. The meter
/// reports the index into this table as `range_raw - 0x30`, so it is also
/// the manual range ladder [`crate::protocol::Setting::Range`] offers.
fn range_table(function: u8) -> &'static [RangeEntry] {
    // `const` items rather than inline literals: a `&[...]` expression would
    // be a temporary this function cannot return.
    const VOLTAGE: &[RangeEntry] = &[re("", "4V"), re("", "40V"), re("", "400V"), re("", "1000V")];
    const FREQUENCY: &[RangeEntry] = &[
        re("Hz", "40Hz"),
        re("Hz", "400Hz"),
        re("kHz", "4kHz"),
        re("kHz", "40kHz"),
        re("kHz", "400kHz"),
        re("MHz", "4MHz"),
        re("MHz", "40MHz"),
        re("MHz", "400MHz"),
    ];
    const RESISTANCE: &[RangeEntry] = &[
        re("\u{03A9}", "400\u{03A9}"),
        re("k\u{03A9}", "4k\u{03A9}"),
        re("k\u{03A9}", "40k\u{03A9}"),
        re("k\u{03A9}", "400k\u{03A9}"),
        re("M\u{03A9}", "4M\u{03A9}"),
        re("M\u{03A9}", "40M\u{03A9}"),
    ];
    const CAPACITANCE: &[RangeEntry] = &[
        re("nF", "40nF"),
        re("nF", "400nF"),
        re("\u{00B5}F", "4\u{00B5}F"),
        re("\u{00B5}F", "40\u{00B5}F"),
        re("\u{00B5}F", "400\u{00B5}F"),
        re("\u{00B5}F", "4000\u{00B5}F"),
        re("mF", "40mF"),
    ];
    const MICROAMPS: &[RangeEntry] = &[re("", "400\u{00B5}A"), re("", "4000\u{00B5}A")];
    const MILLIAMPS: &[RangeEntry] = &[re("", "40mA"), re("", "400mA")];
    const AMPS: &[RangeEntry] = &[re("", "10A")];
    const MILLIVOLTS: &[RangeEntry] = &[re("", "400mV")];

    match function {
        // DCV, ACV, AC+DC V, ACV LPF — all share voltage ranges; no source
        // gives LPF's range byte (spec §4.2)
        0x00 | 0x01 | 0x05 | 0x12 => VOLTAGE,
        // DC mV
        0x02 => MILLIVOLTS,
        // Frequency
        0x03 => FREQUENCY,
        // Impedance (Resistance)
        0x06 => RESISTANCE,
        // Capacitance
        0x09 => CAPACITANCE,
        // DC/AC µA
        0x0C | 0x0D => MICROAMPS,
        // DC/AC mA
        0x0E | 0x0F => MILLIAMPS,
        // DC/AC A
        0x10 | 0x11 => AMPS,
        // Single-range functions (duty, diode, continuity, temperature)
        _ => &[],
    }
}

/// The dial, position by position, and the functions SHIFT/SETUP reaches on
/// each -- `[MANUAL]`, no hardware has confirmed it.
///
/// From the "Drehschalter (4)" figure on printed page 10 of the VC880 manual
/// (the red symbols beside a position are its SHIFT/SETUP sub-functions, §3)
/// and the §8 measurement procedures. Membership only: the manual says which
/// symbol each position offers, never the press order, so the driver presses
/// and reads the mode back. See `docs/research/vc880/reverse-engineered-protocol.md`
/// §4.4, which also records where the manual's own text disagrees with its
/// figure.
///
/// Function 0x02 is the only code on two positions — the V position may
/// report it for a 400 mV auto range, which no source says (§4.4). The two
/// share nothing else, so a
/// bare 0x02 puts the dial nowhere (`cycle::DialState::observe`) and offers
/// no switch until a reading has named one of the positions.
const DIAL: &[DialPosition] = &[
    // mV⎓ / Hz % : DC mV, Frequency, Duty %
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x02, 0x03, 0x04],
        }],
    },
    // V⎓ (red AC+DC): DC V, AC+DC V, and DC mV if it auto-ranges to 400 mV
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x00, 0x01, 0x02],
        }],
    },
    // V~ : AC V alone — the figure gives this position no red symbol
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x05],
        }],
    },
    // Lo : ACV low-pass, its own dial position (§8j)
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x12],
        }],
    },
    // Ω (red diode, continuity)
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x06, 0x07, 0x08],
        }],
    },
    // ⊣⊢ : Capacitance
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x09],
        }],
    },
    // °C°F
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x0A, 0x0B],
        }],
    },
    // µA≂ : DC µA, AC µA
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x0C, 0x0D],
        }],
    },
    // mA≂ : DC mA, AC mA
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x0E, 0x0F],
        }],
    },
    // A≂ : DC A, AC A
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x10, 0x11],
        }],
    },
];

/// The VC650BT's dial -- `[MANUAL]`, no hardware has confirmed it.
///
/// From the front-panel figure (printed page 3), the position list (p.49) and
/// the measuring procedures (pp.55-58) of its operating instructions: the
/// low-pass filter is under V~ and °C/°F under mV, Hz % has a position of its
/// own, and there is no Lo or °C°F position (spec §4.4). Same function codes
/// as the VC-880, and membership only, as [`DIAL`] is. 0x02 sits on V and mV
/// for the reason given there.
const VC650BT_DIAL: &[DialPosition] = &[
    // V~ (Lo): AC V, ACV low-pass
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x05, 0x12],
        }],
    },
    // V⎓ (AC+DC): DC V, AC+DC V, and DC mV if it auto-ranges to 400 mV
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x00, 0x01, 0x02],
        }],
    },
    // mV⎓ (°C°F): DC mV, °C, °F
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x02, 0x0A, 0x0B],
        }],
    },
    // Ω (diode, continuity)
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x06, 0x07, 0x08],
        }],
    },
    // ⊣⊢ : Capacitance
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x09],
        }],
    },
    // Hz % : Frequency, Duty %
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x03, 0x04],
        }],
    },
    // µA≂ : DC µA, AC µA
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x0C, 0x0D],
        }],
    },
    // mA≂ : DC mA, AC mA
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x0E, 0x0F],
        }],
    },
    // A≂ : DC A, AC A
    DialPosition {
        rings: &[Ring {
            button: CycleButton::Select,
            modes: &[0x10, 0x11],
        }],
    },
];

/// How long a press takes to show up in the stream. Not hardware-tuned:
/// nobody has timed a real VC-880.
///
/// No delay, because the meter streams and every read already waits for the
/// next frame; the budget is in reads instead. `press` drops what was queued
/// when the press landed, so four reads is for the frame mid-flight and the
/// meter's own reaction time.
const SETTLE: Settle = Settle {
    delay: Duration::ZERO,
    reads: 4,
};

/// The capture steps in the VC-880's words, from the English part of its
/// manual: the dial figure (p.41), the jacks and SHIFT/SETUP (§3, p.38) and
/// the §8 procedures (pp.44-50), which say what the display shows. AC V is
/// on its own position as the figure has it, not reached by SHIFT/SETUP from
/// V as the §8b text says (spec §4.4). The manual says nothing of what shows
/// for AC+DC or the low-pass filter.
const VC880_STEPS: StepText = StepText {
    dcv: "Turn the dial to V\u{2393}, red lead in the °CHzVΩ jack, black in COM. \
          Leave leads open.",
    acv: "Turn the dial to V~. The display shows AC and TrueRMS.",
    acdcv: "Turn the dial to V\u{2393} and press SHIFT/SETUP for AC+DC.",
    dcmv: "Turn the dial to mV\u{2393} Hz %.",
    dcua: "Turn the dial to µA\u{2242} and move the red lead to the mAµA jack.",
    acua: "µA\u{2242} position: press SHIFT/SETUP for AC. The display shows AC.",
    dcma: "Turn the dial to mA\u{2242}, red lead still in the mAµA jack.",
    acma: "mA\u{2242} position: press SHIFT/SETUP for AC. The display shows AC.",
    dca: "Turn the dial to A\u{2242} and move the red lead to the 10 A jack.",
    aca: "A\u{2242} position: press SHIFT/SETUP for AC. The display shows AC.",
    ohm: "Turn the dial to Ω and move the red lead back to the °CHzVΩ jack. \
          Leave leads open (should show OL).",
    cont: "Ω position: press SHIFT/SETUP until the •))) symbol shows.",
    diode: "Ω position: press SHIFT/SETUP until the diode symbol shows.",
    cap: "Turn the dial to ⊣⊢. The display shows nF.",
    hz: "Turn the dial to mV\u{2393} Hz % and press SHIFT/SETUP until the display shows Hz.",
    duty: "mV\u{2393} Hz % position: press SHIFT/SETUP again until the display shows %.",
    tempc: "Turn the dial to °C°F and swap the leads for a K-type thermocouple: plus in \
            the °CHzVΩ jack, minus in COM. The display shows the temperature in °C.",
    tempf: "°C°F position: press SHIFT/SETUP. The display shows the temperature in °F.",
    lpf: "Unplug the thermocouple, red lead in the °CHzVΩ jack, black in COM. \
          Turn the dial to Lo.",
    comp: "Turn the dial to V\u{2393}, hold SHIFT/SETUP for 2 seconds (SHIFT shows) and press \
           COMP (PASS or NG shows), then Enter. Press COMP again afterwards.",
    misplug: "Probes touching nothing: V\u{2393} position, move the red lead to the mAµA jack. \
              The meter beeps and WARNING! flashes.",
};

/// The capture steps in the VC650BT's words, from the English part of its
/// operating instructions: the front-panel figure (p.3), the controls and
/// dial list (pp.48-49), the SHIFT/SLEEP button (p.53) and the measuring
/// procedures (pp.53-58). Holding SHIFT/SLEEP puts the meter to sleep
/// (p.63), hence "briefly"; holding COMP/CLEAR clears the stored readings
/// (p.62). The manual says nothing of what shows for AC+DC, frequency or the
/// low-pass filter, nor how to leave COMP.
const VC650BT_STEPS: StepText = StepText {
    dcv: "Turn the dial to V\u{2393}, red lead in the →|⊣⊢VΩLo°CHz jack, black in COM. \
          Leave leads open. The display shows DC.",
    acv: "Turn the dial to V~. The display shows AC and TrueRMS.",
    acdcv: "Turn the dial to V\u{2393} and press SHIFT/SLEEP briefly for AC+DC.",
    dcmv: "Turn the dial to mV\u{2393}.",
    dcua: "Turn the dial to µA\u{2242} and move the red lead to the mAµA jack.",
    acua: "µA\u{2242} position: press SHIFT/SLEEP briefly for AC. \
           The display shows AC and TrueRMS.",
    dcma: "Turn the dial to mA\u{2242}, red lead still in the mAµA jack.",
    acma: "mA\u{2242} position: press SHIFT/SLEEP briefly for AC. \
           The display shows AC and TrueRMS.",
    dca: "Turn the dial to A\u{2242} and move the red lead to the 10 A jack.",
    aca: "A\u{2242} position: press SHIFT/SLEEP briefly for AC. \
          The display shows AC and TrueRMS.",
    ohm: "Turn the dial to Ω and move the red lead back to the →|⊣⊢VΩLo°CHz jack. \
          Leave leads open (should show OL).",
    cont: "Ω position: press SHIFT/SLEEP briefly until the •))) symbol shows.",
    diode: "Ω position: press SHIFT/SLEEP briefly until the diode symbol shows.",
    cap: "Turn the dial to ⊣⊢. The display shows nF.",
    hz: "Turn the dial to Hz %.",
    duty: "Hz % position: press SHIFT/SLEEP briefly until the display shows %.",
    tempc: "Turn the dial to mV\u{2393} and swap the leads for a K-type thermocouple: plus \
            in the →|⊣⊢VΩLo°CHz jack, minus in COM. Press SHIFT/SLEEP briefly for °C: \
            the display shows the temperature in °C.",
    tempf: "mV\u{2393} position: press SHIFT/SLEEP briefly again. \
            The display shows the temperature in °F.",
    lpf: "Unplug the thermocouple, red lead in the →|⊣⊢VΩLo°CHz jack, black in COM. \
          Turn the dial to V~ and press SHIFT/SLEEP briefly for Lo.",
    comp: "Turn the dial to V\u{2393} and press COMP/CLEAR briefly: holding it erases the \
           meter's stored readings. PASS or NG shows. Then Enter. Press it briefly again \
           afterwards; if PASS or NG stays, turn the dial away and back.",
    misplug: "Probes touching nothing: V\u{2393} position, move the red lead to the mAµA jack. \
              The meter beeps and WARNING! flashes.",
};

/// The drain after a press: reads of up to this timeout, until one comes
/// back empty or the count runs out. A gap of 50 ms never occurs inside a
/// frame at 9600 baud, so an empty read means the queue is clear; the count
/// bounds it should the stream never pause: a full queue, one report a read,
/// and the 7-byte Result frame behind it (spec §3), which a CP2110 hands up
/// about a byte at a time.
const PRESS_DRAIN_TIMEOUT_MS: i32 = 50;
const PRESS_DRAIN_READS: usize = framing::HID_QUEUE_REPORTS + 7;

/// The Result frame's type byte (spec §3); its first data byte is the status.
const MSG_TYPE_RESULT: u8 = 0xFF;

/// The last Result status spec §5/§6 give: 0 success, 1 resend, 2 error.
const LAST_RESULT_STATUS: u8 = 2;

/// Report a Result frame among the bytes drained after `cmd` whose status
/// the spec does not list. A frame cut off by the drain is not looked at.
fn report_unrecognised_results(id: &'static str, cmd: u8, drained: &[u8]) {
    for start in framing::abcd_header_offsets(drained) {
        if let Ok(Some((payload, _))) = framing::extract_frame_abcd_be16(&drained[start..])
            && let [MSG_TYPE_RESULT, status, ..] = payload[..]
            && status > LAST_RESULT_STATUS
        {
            report_unknown(
                id,
                "button result",
                format_args!("{status:#04x} for command {cmd:#04x}"),
            );
        }
    }
}

/// What the shared Voltcraft driver needs to speak VC-880.
///
/// Live data payload — everything between the length byte and the checksum:
///
/// ```text
/// payload[0]  = type byte (0x01, already filtered by the accept fn)
/// payload[1]  = function code (0x00-0x12)
/// payload[2]  = range byte (0x30-based ASCII)
/// payload[3..10]  = main display value (7 ASCII bytes)
/// payload[10..17] = sub display 1 (7 ASCII bytes)
/// payload[17..24] = sub display 2 (7 ASCII bytes)
/// payload[24..27] = bar graph / sub display 3 (3 bytes)
/// payload[27..34] = status flag bytes (7 bytes)
/// ```
pub(crate) struct Vc880Model;

impl Vc8x0Model for Vc880Model {
    const LOG: &'static str = "vc880";
    const NAME: &'static str = "VC-880";
    const DELIVERY: crate::protocol::Delivery = crate::protocol::Delivery::Streamed;
    // The VC650BT speaks the same protocol and shares this entry; see
    // `Vc8x0Model::DETECTED`.
    const DETECTED: &'static crate::protocol::registry::SelectableDevice = &super::devices::VC880;
    const PAYLOAD_LEN: usize = LIVE_DATA_PAYLOAD_LEN;
    const STATUS_AT: usize = 27;
    const DIAL: &'static [DialPosition] = DIAL;
    const SETTLE: Settle = SETTLE;
    const FUNCTION_TABLE: &'static [(u8, &'static str, &'static str)] = FUNCTION_TABLE;
    // Spec §4.2: no source gives ACV LPF's range byte, and the vendor fixes
    // it at 1000 V without reading the byte. The voltage table still labels it
    // on the VC-880; the VC650BT has its one `fixed_range`.
    const LOW_PASS: u8 = 0x12;
    // Spec §4.3: bits 0-3 of frame bytes 30-35, bits 0-5 of byte 36.
    const NAMED_STATUS_BITS: &'static [u8] = &[0x0F, 0x0F, 0x0F, 0x0F, 0x0F, 0x0F, 0x3F];

    fn profile() -> DeviceProfile {
        DeviceProfile {
            id: "vc880",
            stability: Stability::Experimental,
            supported_commands: COMMANDS,
            max_aux_values: 0,
            verification_issue: Some(13),
            meter_keys: MeterKeys {
                button_labels: BUTTON_LABELS,
                ..MeterKeys::NONE
            },
        }
    }

    fn range_table(function: u8) -> &'static [RangeEntry] {
        range_table(function)
    }

    /// The VC650BT's low-pass has one range in its manual, and its LCD shows
    /// 1000 there, as the vendor's software does (spec §4.2).
    fn fixed_range(id: &str, function: u8) -> Option<&'static str> {
        (id == super::devices::VC650BT.id && function == Self::LOW_PASS).then_some("1000V")
    }

    /// The VC650BT shares this protocol but not the VC-880's dial.
    fn dial(id: &str) -> &'static [DialPosition] {
        if id == super::devices::VC650BT.id {
            VC650BT_DIAL
        } else {
            DIAL
        }
    }

    /// Nor its keys: its steps are worded for its own dial and SHIFT key.
    fn step_text(id: &str) -> &'static StepText {
        if id == super::devices::VC650BT.id {
            &VC650BT_STEPS
        } else {
            &VC880_STEPS
        }
    }

    /// Which range bytes the low-pass filter sends, one or several: no
    /// source says for the VC-880 (spec §4.2).
    fn extra_capture_steps() -> Vec<CaptureStep> {
        vec![
            CaptureStep::basic(
                "lpf_range",
                "Move the red lead back to its V jack and set the low-pass filter as in the lpf \
                 step. Press Enter, then press RANGE about once a second until the samples \
                 print. Hold RANGE for 2 seconds afterwards (AUTO shows, if the meter ranges \
                 by itself here).",
            )
            .samples(20)
            .wait_for_enter()
            .unswept()
            .expect(Expect::mode("ACV LPF")),
        ]
    }

    fn extra_flags(flags: &mut StatusFlags, status: &[u8]) {
        // Status byte 3 (payload[30]): bit3=LowBatt
        flags.low_battery = status[3] & 0x08 != 0;
        // Status byte 4 (payload[31]): bit3=MisplugWarn
        flags.lead_error = status[4] & 0x08 != 0;
    }

    /// Status byte 6 (`payload[33]`) bit 1: Setup (spec §4.3).
    fn setup_screen(status: &[u8]) -> bool {
        status[6] & 0x02 != 0
    }

    /// The meter streams: a frame is simply there to be read.
    fn read_live_frame(
        rx_buf: &mut Vec<u8>,
        transport: &dyn Transport,
        id: &'static str,
    ) -> Result<Vec<u8>> {
        read_live::<Self>(rx_buf, transport, id)
    }

    /// Write the frame and drop what the stream had already queued.
    ///
    /// The meter streams, so whatever was buffered when the command landed
    /// still describes the old state — and `read_frame` hands frames out
    /// oldest first. Drop it here rather than spend the settle budget on it.
    /// The 0xFF Result frame the meter answers with goes the same way, once
    /// its status has been checked; one that arrives later is skipped by
    /// the live-frame accept filter (type byte 0x01).
    fn write_button(
        rx_buf: &mut Vec<u8>,
        transport: &dyn Transport,
        id: &'static str,
        cmd: u8,
    ) -> Result<()> {
        transport.write(&build_command(cmd))?;
        rx_buf.clear();
        let mut tmp = [0u8; 64];
        // At most PRESS_DRAIN_READS × 64 bytes.
        let mut drained = Vec::new();
        for _ in 0..PRESS_DRAIN_READS {
            let n = transport.read_timeout(&mut tmp, PRESS_DRAIN_TIMEOUT_MS)?;
            if n == 0 {
                break;
            }
            debug!("vc880: drained {n} bytes after the command");
            drained.extend_from_slice(&tmp[..n]);
        }
        report_unrecognised_results(id, cmd, &drained);
        Ok(())
    }
}

/// Protocol implementation for the Voltcraft VC-880 and VC650BT.
pub(crate) type Vc880Protocol = Vc8x0Protocol<Vc880Model>;

impl Vc880Protocol {
    /// Build the protocol for one specific model of the family.
    ///
    /// The VC650BT speaks the same protocol, but it has to carry its own
    /// entry's id — otherwise a user who selected the VC650BT sees "Voltcraft
    /// VC-880" in the header and can't tell whether the right device was
    /// picked.
    pub(crate) fn for_model(id: &'static str) -> Self {
        Self::with_profile(DeviceProfile {
            id,
            ..Vc880Model::profile()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::parse_measurement as parse;
    use super::super::test_support::{self as shared, current_ids, ids};
    use super::*;
    use crate::error::Error;
    use crate::measurement::{MeasuredValue, Measurement};
    use crate::protocol::cycle::CycleMeter;
    use crate::protocol::test_support::snapshot;
    use crate::protocol::{Protocol, Setting, framing};
    use crate::transport::mock::MockTransport;

    /// Build a minimal 34-byte VC880 live data payload for testing.
    fn make_payload(function: u8, range: u8, main_display: &[u8; 7], status: [u8; 7]) -> Vec<u8> {
        shared::make_payload::<Vc880Model>(function, range, main_display, &status)
    }

    fn zero_status() -> [u8; 7] {
        [0u8; 7]
    }

    /// Parse a VC880 live data payload; the layout is on [`Vc880Model`].
    fn parse_measurement(payload: &[u8]) -> crate::error::Result<Measurement> {
        parse::<Vc880Model>(payload)
    }

    /// One payload parsed and rendered as a snapshot string.
    fn snap(function: u8, range: u8, display: &[u8; 7], status: [u8; 7]) -> String {
        let m = parse_measurement(&make_payload(function, range, display, status))
            .expect("the frame parses");
        snapshot(&m)
    }

    /// The single command frame a press or exit wrote.
    fn command_frame(transport: &MockTransport) -> Vec<u8> {
        let writes = transport.written.borrow();
        assert_eq!(writes.len(), 1, "the VC-880 sends the frame bare");
        writes[0].clone()
    }

    #[test]
    fn parse_dcv() {
        let payload = make_payload(0x00, 0x31, b" 12.345", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.unit, "V");
        assert_eq!(m.range_label, "40V");
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 12.345).abs() < 1e-6));
    }

    #[test]
    fn parse_acv() {
        let payload = make_payload(0x05, 0x30, b"  1.234", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "AC V");
        assert_eq!(m.unit, "V");
        assert_eq!(m.range_label, "4V");
    }

    #[test]
    fn parse_resistance() {
        let payload = make_payload(0x06, 0x32, b" 12.345", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "Ω");
        assert_eq!(m.unit, "kΩ");
        assert_eq!(m.range_label, "40kΩ");
    }

    #[test]
    fn parse_capacitance_nf() {
        let payload = make_payload(0x09, 0x30, b" 12.345", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "Capacitance");
        assert_eq!(m.unit, "nF");
        assert_eq!(m.range_label, "40nF");
    }

    #[test]
    fn parse_frequency_khz() {
        let payload = make_payload(0x03, 0x32, b" 1.2345", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "Frequency");
        assert_eq!(m.unit, "kHz");
        assert_eq!(m.range_label, "4kHz");
    }

    #[test]
    fn parse_temperature() {
        let payload = make_payload(0x0A, 0x30, b"  23.45", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode, "°C");
        assert_eq!(m.unit, "°C");
    }

    #[test]
    fn parse_overload_flag() {
        // OL1 = status byte 2, bit 2
        shared::assert_overload_flag::<Vc880Model>(0x06);
    }

    /// `OL`, `.OL` and `OL.` (vc880 spec §4, "Display values"); a point
    /// between the letters reads the same.
    #[test]
    fn parse_overload_display_string() {
        for display in [b"     OL", b"    .OL", b"    O.L", b"    OL."] {
            let payload = make_payload(0x06, 0x30, display, zero_status());
            let m = parse_measurement(&payload).unwrap();
            assert!(matches!(m.value, MeasuredValue::Overload), "{display:?}");
        }
    }

    #[test]
    fn parse_negative_value() {
        let payload = make_payload(0x00, 0x31, b" -12.34", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - (-12.34)).abs() < 1e-6));
    }

    /// Every named status bit alone against the whole flag set: byte 3 bit 1
    /// is the HV warning and bit 3 LowBatt (spec §4.3); AutoPower, Light,
    /// the Setup bit and the rest set no flag. DC V, auto range.
    #[test]
    fn each_status_bit_sets_its_own_flag() {
        use crate::flags::Flag::*;
        use crate::protocol::test_support::FlagBits;
        let auto = StatusFlags {
            auto_range: true,
            ..Default::default()
        };
        let byte3: FlagBits = &[(0x02, &[HvWarning]), (0x08, &[LowBattery])];
        shared::assert_status_bits::<Vc880Model>(
            0x00,
            auto,
            &[(3, byte3), (4, &[(0x04, &[Comp]), (0x08, &[LeadError])])],
        );
    }

    /// Only the Setup bit (byte 6 bit 1) turns a reading into the setup
    /// screen: each other named bit of byte 6 leaves the value alone.
    #[test]
    fn only_the_setup_bit_hides_the_reading() {
        for bit in [0x01, 0x04, 0x08, 0x10, 0x20] {
            let mut status = zero_status();
            status[6] = bit;
            let payload = make_payload(0x00, 0x30, b" -1.234", status);
            let m = parse_measurement(&payload).unwrap();
            assert!(
                matches!(m.value, MeasuredValue::Normal(v) if (v + 1.234).abs() < 1e-9),
                "byte 6 = {bit:#04x}: {:?}",
                m.value
            );
        }
    }

    /// Whatever the setup screen shows is the menu: a number is no reading,
    /// and neither `OL`, dashes nor the OL1 bit make it an overload.
    #[test]
    fn the_setup_screen_is_no_reading() {
        for (display, ol1) in [
            (b"  1.234", false),
            (b"     OL", false),
            (b"    ---", false),
            (b"  Err  ", false),
            (b"    nan", false),
            (b"  1.234", true),
        ] {
            let mut status = zero_status();
            status[6] = 0x02; // Setup bit
            if ol1 {
                status[2] = 0x04;
            }
            let payload = make_payload(0x00, 0x30, display, status);
            let (m, reports) = crate::protocol::capture_reports(|| parse_measurement(&payload));
            assert!(
                matches!(m.unwrap().value, MeasuredValue::NoReading("SETUP")),
                "{display:?}"
            );
            assert!(reports.is_empty(), "{display:?}: {reports:?}");
        }
    }

    /// Words on the main display are reported, except on the setup screen,
    /// where they are the menu rather than a reading.
    #[test]
    fn unrecognised_display_text_is_reported_outside_setup() {
        let payload = make_payload(0x00, 0x30, b"  Err  ", zero_status());
        let (m, reports) = crate::protocol::capture_reports(|| parse_measurement(&payload));
        assert!(matches!(m.unwrap().value, MeasuredValue::NoReading("?")));
        assert_eq!(
            reports,
            ["vc880: unrecognised display text: \"Err\", shown as no reading"]
        );

        let mut status = zero_status();
        status[6] = 0x02; // Setup bit
        let payload = make_payload(0x00, 0x30, b"  Err  ", status);
        let (_, reports) = crate::protocol::capture_reports(|| parse_measurement(&payload));
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// A report names the entry being read, which its hint passes to
    /// `--device`, so a VC650BT's is not sent to the VC-880 entry.
    #[test]
    fn a_vc650bt_report_names_the_vc650bt() {
        let protocol = Vc880Protocol::for_model(super::super::devices::VC650BT.id);
        let payload = make_payload(0x00, 0x30, b"  Err  ", zero_status());
        let (_, reports) = crate::protocol::capture_reports(|| protocol.parse_payload(&payload));
        assert_eq!(
            reports,
            ["vc650bt: unrecognised display text: \"Err\", shown as no reading"]
        );
    }

    #[test]
    fn an_unknown_function_code_is_reported() {
        shared::assert_unknown_function_reported::<Vc880Model>();
    }

    #[test]
    fn a_range_byte_past_the_table_is_reported() {
        shared::assert_range_past_the_table_reported::<Vc880Model>(0x00);
    }

    /// Frequency, resistance and capacitance.
    #[test]
    fn a_range_byte_past_a_scale_table_gives_no_unit() {
        shared::assert_unknown_scale_has_no_unit::<Vc880Model>(&[0x03, 0x06, 0x09]);
    }

    /// Duty cycle and diode have no range table, and the vendor never reads
    /// ACV LPF's range byte although the voltage table labels it.
    #[test]
    fn unread_range_bytes_are_not_reported() {
        shared::assert_unread_range_bytes_are_silent::<Vc880Model>(&[0x04, 0x07, 0x12]);
    }

    #[test]
    fn a_sign_bit_without_a_minus_is_reported() {
        shared::assert_sign_bit_without_minus_reported::<Vc880Model>(30);
    }

    /// The setup screen shows words, not a reading, so its sign bit is not
    /// checked against them.
    #[test]
    fn the_sign_bit_is_not_checked_on_the_setup_screen() {
        let mut status = zero_status();
        status[0] = 0x04; // Sign1
        status[6] = 0x02; // Setup
        let payload = make_payload(0x00, 0x30, b"  1.234", status);
        let (m, reports) = shared::parse_capturing::<Vc880Model>(&payload);
        m.unwrap();
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Bits 6-7 of frame bytes 30-36; bits 4-5 of bytes 30-35 are left out
    /// as their documented 0x30 prefix (spec §4.3), and byte 36 names them.
    #[test]
    fn undefined_status_bits_are_reported() {
        shared::assert_undefined_status_bits_reported::<Vc880Model>(30, &[0xC0; 7]);
    }

    #[test]
    fn a_live_frame_of_another_length_is_reported() {
        shared::assert_frame_length_reported::<Vc880Model>();
    }

    /// A frame type spec §3 does not list is reported and skipped. The
    /// VC-880 answers a command with a Result frame, so a frame typed as a
    /// command byte is unknown here.
    #[test]
    fn an_unlisted_frame_type_is_reported() {
        assert_eq!(
            shared::frame_type_reports::<Vc880Model>(&[0x05, super::super::CMD_SELECT]),
            [
                "vc880: unrecognised frame type: 0x05, 2 payload bytes",
                "vc880: unrecognised frame type: 0x4c, 2 payload bytes",
            ]
        );
    }

    /// The drain after a press, with the Result frame split across reads.
    fn press_with_result(status: u8) -> Vec<String> {
        let mut stream =
            framing::test_frame_be16(&make_payload(0x00, 0x30, b"  1.234", zero_status()));
        stream.extend(framing::test_frame_be16(&[MSG_TYPE_RESULT, status]));
        let transport = MockTransport::new(stream.chunks(20).map(<[u8]>::to_vec).collect());
        let mut proto = Vc880Protocol::new();
        let (pressed, reports) =
            crate::protocol::capture_reports(|| proto.press(&transport, CycleButton::Select));
        pressed.expect("the frame is written");
        reports
    }

    #[test]
    fn an_unlisted_button_result_is_reported() {
        assert_eq!(
            press_with_result(0x03),
            ["vc880: unrecognised button result: 0x03 for command 0x4c"]
        );
    }

    /// Every function code with each of its ranges, the display forms, the
    /// named status bits, the listed frame types and result statuses.
    #[test]
    fn documented_frames_report_nothing() {
        let reports = shared::documented_frame_reports::<Vc880Model>();
        assert!(reports.is_empty(), "{reports:?}");

        let reports = shared::frame_type_reports::<Vc880Model>(&[0x00, 0x02, 0x03, 0x04, 0xFF]);
        assert!(reports.is_empty(), "{reports:?}");

        for status in 0..=2 {
            let reports = press_with_result(status);
            assert!(reports.is_empty(), "result {status}: {reports:?}");
        }
    }

    #[test]
    fn parse_unknown_function() {
        let payload = make_payload(0x20, 0x30, b"  1.234", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert!(crate::protocol::is_unknown_mode(&m.mode));
    }

    #[test]
    fn parse_all_valid_functions() {
        shared::assert_all_functions_named::<Vc880Model>();
    }

    #[test]
    fn display_raw_preserved() {
        let payload = make_payload(0x00, 0x30, b" 12.345", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some(" 12.345"));
    }

    #[test]
    fn mode_raw_preserved() {
        let payload = make_payload(0x03, 0x32, b"  1.234", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.mode_raw, 0x03);
    }

    #[test]
    fn range_unit_override_works() {
        // Capacitance with nF range
        let payload = make_payload(0x09, 0x30, b"  12.34", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.unit, "nF"); // overridden from base "F"

        // Capacitance with µF range
        let payload = make_payload(0x09, 0x32, b"  12.34", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.unit, "µF");

        // Capacitance with mF range
        let payload = make_payload(0x09, 0x36, b"  12.34", zero_status());
        let m = parse_measurement(&payload).unwrap();
        assert_eq!(m.unit, "mF");
    }

    #[test]
    fn all_voltage_functions_share_ranges() {
        for func in [0x00, 0x01, 0x05, 0x12] {
            let payload = make_payload(func, 0x32, b"  123.4", zero_status());
            let m = parse_measurement(&payload).unwrap();
            assert_eq!(m.range_label, "400V", "function {func:#04x}");
        }
    }

    /// Whatever the range byte says, and with no ladder to step through.
    #[test]
    fn a_vc650bt_low_pass_has_the_one_range() {
        let vc650bt = super::super::devices::VC650BT.id;
        for range in [0x30, 0x32, 0x39] {
            let payload = make_payload(0x12, range, b"  123.4", zero_status());
            let m = super::super::parse_measurement::<Vc880Model>(vc650bt, &payload).unwrap();
            assert_eq!((m.unit.as_ref(), m.range_label.as_ref()), ("V", "1000V"));
            let choices = |p: Vc880Protocol| p.choices(Setting::Range, &m).len();
            assert_eq!(choices(Vc880Protocol::for_model(vc650bt)), 0);
            assert_ne!(choices(Vc880Protocol::new()), 0);
        }
    }

    #[test]
    fn the_name_comes_from_the_device_id_answer() {
        shared::assert_device_name::<Vc880Model>(&[]);
    }

    /// A command is its frame alone, written bare (spec §5).
    #[test]
    fn send_command_builds_correct_frame() {
        let transport = MockTransport::new(Vec::new());
        Vc880Protocol::new()
            .send_command(&transport, crate::protocol::command::AUTO)
            .unwrap();
        // Checksum: 0xAB + 0xCD + 0x03 + 0x47 = 0x01C2
        assert_eq!(
            *transport.written.borrow(),
            [[0xAB, 0xCD, 0x03, 0x47, 0x01, 0xC2]]
        );
    }

    /// Every status byte 0xFF: the Setup bit outranks OL1, the manual-range
    /// bit clears AUTO, and hold/rel/min/max/avg/HV/low-battery all light.
    #[test]
    fn snapshot_every_status_bit_set() {
        assert_eq!(
            snap(0x00, b'1', b"-1.2345", [0xFF; 7]),
            r#"mode=DC V
mode_raw=0x00
range_raw=0x31
value=NoReading("SETUP")
unit=V
range_label=40V
display_raw=Some("-1.2345")
flags=hold,rel,min,max,avg,low_battery,hv_warning,lead_error,comp
aux=0
raw_payload=34"#
        );
    }

    /// The same frame with every status byte clear: AUTO on (the manual bit
    /// is inverted), nothing else set, and the digits parsed as a value.
    #[test]
    fn snapshot_zero_status() {
        assert_eq!(
            snap(0x00, b'1', b"-1.2345", zero_status()),
            r#"mode=DC V
mode_raw=0x00
range_raw=0x31
value=Normal(-1.2345)
unit=V
range_label=40V
display_raw=Some("-1.2345")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// Overload spelled out in the digits rather than flagged by OL1.
    #[test]
    fn snapshot_overload_display_string() {
        assert_eq!(
            snap(0x06, b'0', b"     OL", zero_status()),
            r#"mode=Ω
mode_raw=0x06
range_raw=0x30
value=Overload
unit=Ω
range_label=400Ω
display_raw=Some("     OL")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// The meter's "---" blank-reading form is no reading, not an overload.
    #[test]
    fn snapshot_dashes_display() {
        assert_eq!(
            snap(0x06, b'0', b"    ---", zero_status()),
            r#"mode=Ω
mode_raw=0x06
range_raw=0x30
value=NoReading("---")
unit=Ω
range_label=400Ω
display_raw=Some("    ---")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// An all-spaces display: nothing to parse, so no reading.
    #[test]
    fn snapshot_blank_display() {
        assert_eq!(
            snap(0x00, b'1', b"       ", zero_status()),
            r#"mode=DC V
mode_raw=0x00
range_raw=0x31
value=NoReading("?")
unit=V
range_label=40V
display_raw=Some("       ")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// Digits that are not a number: no reading, as with a blank one.
    #[test]
    fn snapshot_unparsable_display() {
        assert_eq!(
            snap(0x00, b'1', b"1.2.3.4", zero_status()),
            r#"mode=DC V
mode_raw=0x00
range_raw=0x31
value=NoReading("?")
unit=V
range_label=40V
display_raw=Some("1.2.3.4")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// A function code outside FUNCTION_TABLE: mode falls back to
    /// `Unknown(..)` and the unit is empty.
    #[test]
    fn snapshot_unknown_function_code() {
        assert_eq!(
            snap(0x7F, b'0', b"  1.234", zero_status()),
            r#"mode=Unknown(0x7f)
mode_raw=0x7f
range_raw=0x30
value=Normal(1.234)
unit=
range_label=
display_raw=Some("  1.234")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// Range byte b'9' indexes past the 4-entry voltage table: the range
    /// label goes empty and the unit falls back to the function's base unit.
    #[test]
    fn snapshot_range_index_past_the_table() {
        assert_eq!(
            snap(0x00, b'9', b"  1.234", zero_status()),
            r#"mode=DC V
mode_raw=0x00
range_raw=0x39
value=Normal(1.234)
unit=V
range_label=
display_raw=Some("  1.234")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// DC mV has a one-entry range table.
    #[test]
    fn snapshot_single_range_function() {
        assert_eq!(
            snap(0x02, b'0', b" 123.45", zero_status()),
            r#"mode=DC mV
mode_raw=0x02
range_raw=0x30
value=Normal(123.45)
unit=mV
range_label=400mV
display_raw=Some(" 123.45")
flags=auto_range
aux=0
raw_payload=34"#
        );
    }

    /// The whole range table as one string: every function code crossed with
    /// every range index, rendered `unit|range_label` (`-` where the lookup
    /// returns None). Pins both the labels and the unit-override fallback.
    #[test]
    fn range_table_snapshot() {
        assert_eq!(
            shared::render_range_table::<Vc880Model>(),
            r#"0x00: V|4V V|40V V|400V V|1000V - - - - -
0x01: V|4V V|40V V|400V V|1000V - - - - -
0x02: mV|400mV - - - - - - - -
0x03: Hz|40Hz Hz|400Hz kHz|4kHz kHz|40kHz kHz|400kHz MHz|4MHz MHz|40MHz MHz|400MHz -
0x04: - - - - - - - - -
0x05: V|4V V|40V V|400V V|1000V - - - - -
0x06: Ω|400Ω kΩ|4kΩ kΩ|40kΩ kΩ|400kΩ MΩ|4MΩ MΩ|40MΩ - - -
0x07: - - - - - - - - -
0x08: - - - - - - - - -
0x09: nF|40nF nF|400nF µF|4µF µF|40µF µF|400µF µF|4000µF mF|40mF - -
0x0a: - - - - - - - - -
0x0b: - - - - - - - - -
0x0c: µA|400µA µA|4000µA - - - - - - -
0x0d: µA|400µA µA|4000µA - - - - - - -
0x0e: mA|40mA mA|400mA - - - - - - -
0x0f: mA|40mA mA|400mA - - - - - - -
0x10: A|10A - - - - - - - -
0x11: A|10A - - - - - - - -
0x12: V|4V V|40V V|400V V|1000V - - - - -"#
        );
    }

    // ---- dial table and mode switching ----

    /// One live-data frame through `request_measurement`, the way the mode
    /// driver gets its picture of the dial.
    fn read_one(function: u8) -> (Vc880Protocol, Measurement) {
        shared::read_one::<Vc880Model>(function)
    }

    #[test]
    fn the_dial_table_is_well_formed() {
        // The V position reports DC mV for its 400 mV auto range, so 0x02 is
        // deliberately on two positions.
        shared::assert_dial_table_is_well_formed::<Vc880Model>(&[0x02]);
    }

    #[test]
    fn a_reading_records_the_dial_position() {
        // Position 4 is the Ω position.
        shared::assert_reading_records_dial_position::<Vc880Model>(0x06, 4);
    }

    /// One live-data frame through a VC650BT's `request_measurement`.
    fn read_one_vc650bt(function: u8) -> (Vc880Protocol, Measurement) {
        let payload = make_payload(function, 0x30, b"  1.234", zero_status());
        let transport = MockTransport::new(vec![framing::test_frame_be16(&payload)]);
        let mut proto = Vc880Protocol::for_model("vc650bt");
        let m = proto
            .request_measurement(&transport)
            .expect("the frame parses");
        (proto, m)
    }

    #[test]
    fn the_vc650bt_dial_table_is_well_formed() {
        crate::protocol::cycle::assert_table_invariants(
            VC650BT_DIAL,
            // 0x02 on V and mV, as on the VC-880.
            &[0x02],
            &[CycleButton::Select],
            &|mode| super::super::resolve_function(FUNCTION_TABLE, mode as u8, "vc650bt").0,
        );
        // Every function the VC-880's dial reaches.
        let modes = |dial: &[DialPosition]| {
            let mut all: Vec<u16> = dial.iter().flat_map(DialPosition::modes).collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        assert_eq!(modes(VC650BT_DIAL), modes(DIAL));
    }

    /// The VC650BT plans over its own dial: low-pass under V~, °C and °F
    /// under mV and Hz % a position of its own (spec §4.4), where the VC-880
    /// has V~ alone on its position and keeps Hz with mV.
    #[test]
    fn a_vc650bt_offers_its_own_dials_modes() {
        let (proto, m) = read_one_vc650bt(0x05);
        assert_eq!(ids(&proto.choices(Setting::Mode, &m)), vec![0x05, 0x12]);
        let (proto, m) = read_one_vc650bt(0x0A);
        // The reading is placed on its own dial: mV is its third position,
        // where the VC-880's table has °C on its seventh.
        assert_eq!(proto.dial_state().position(), Some(2));
        assert_eq!(
            ids(&proto.choices(Setting::Mode, &m)),
            vec![0x02, 0x0A, 0x0B]
        );
        let (proto, m) = read_one_vc650bt(0x03);
        assert_eq!(ids(&proto.choices(Setting::Mode, &m)), vec![0x03, 0x04]);

        // 0x02 alone is on V and mV here too, and names neither.
        let (proto, m) = read_one_vc650bt(0x02);
        assert!(proto.choices(Setting::Mode, &m).is_empty());

        let (proto, m) = read_one(0x05);
        assert_eq!(ids(&proto.choices(Setting::Mode, &m)), vec![0x05]);
        let (proto, m) = read_one(0x03);
        assert_eq!(
            ids(&proto.choices(Setting::Mode, &m)),
            vec![0x02, 0x03, 0x04]
        );
    }

    /// 0x02 is on both the mV and the V position, which share nothing else,
    /// so a fresh process has no safe guess: nothing to list, and a switch
    /// is refused before any frame is written.
    #[test]
    fn a_dc_mv_reading_without_history_offers_nothing() {
        let (mut proto, m) = read_one(0x02);
        assert!(proto.choices(Setting::Mode, &m).is_empty());

        let transport = MockTransport::new(vec![framing::test_frame_be16(&make_payload(
            0x02,
            0x30,
            b"  1.234",
            zero_status(),
        ))]);
        let err = proto.select(&transport, Setting::Mode, 0x03).unwrap_err();
        assert!(
            matches!(
                &err,
                Error::UnsupportedCommand(crate::error::Unsupported::SeveralPositions { .. })
            ),
            "got {err:?}"
        );
        assert!(transport.written.borrow().is_empty());
    }

    /// A mode switch end to end: one SELECT press, its drain, then the
    /// settle reads find the new function on the same position.
    #[test]
    fn selecting_a_mode_presses_once_and_reads_it_back() {
        let (mut proto, _) = read_one(0x06);
        let transport = MockTransport::new(vec![framing::test_frame_be16(&make_payload(
            0x06,
            0x30,
            b"  0.512",
            zero_status(),
        ))]);
        // The drain finds the queue empty; then the meter shows diode.
        transport.push_reply(Vec::new());
        transport.push_reply(framing::test_frame_be16(&make_payload(
            0x07,
            0x30,
            b"  0.512",
            zero_status(),
        )));
        proto
            .select(&transport, Setting::Mode, 0x07)
            .expect("switched");
        // AB CD | len 03 | 4C (SELECT, spec §5) | 01 | checksum.
        assert_eq!(
            *transport.written.borrow(),
            vec![vec![0xAB, 0xCD, 0x03, 0x4C, 0x01, 0xC7]]
        );
        let m = proto.request_measurement(&MockTransport::new(vec![framing::test_frame_be16(
            &make_payload(0x07, 0x30, b"  0.512", zero_status()),
        )]));
        let current: Vec<u16> = (proto.choices(Setting::Mode, &m.unwrap()).iter())
            .filter(|c| c.current)
            .map(|c| c.id)
            .collect();
        assert_eq!(current, vec![0x07]);
    }

    /// The settle budget is four reads after the drain: a new function in
    /// the fourth is found, one in the fifth is not.
    #[test]
    fn a_switch_must_show_within_four_reads() {
        let frame = |function| {
            framing::test_frame_be16(&make_payload(function, 0x30, b"  0.512", zero_status()))
        };
        for (stale, found) in [(3, true), (4, false)] {
            let (mut proto, _) = read_one(0x06);
            let transport = MockTransport::new(vec![frame(0x06)]);
            transport.push_reply(Vec::new());
            for _ in 0..stale {
                transport.push_reply(frame(0x06));
            }
            transport.push_reply(frame(0x07));
            let result = proto.select(&transport, Setting::Mode, 0x07);
            assert_eq!(result.is_ok(), found, "{stale} stale: {result:?}");
            assert_eq!(transport.written.borrow().len(), 1, "{stale} stale");
        }
    }

    /// Once a reading has named a position, 0x02 keeps it.
    #[test]
    fn a_dc_mv_reading_keeps_the_position_the_stream_established() {
        for (first, expected) in [
            (0x03, vec![0x02, 0x03, 0x04]),
            (0x00, vec![0x00, 0x01, 0x02]),
        ] {
            let (mut proto, _) = read_one(first);
            let transport = MockTransport::new(vec![framing::test_frame_be16(&make_payload(
                0x02,
                0x30,
                b"  1.234",
                zero_status(),
            ))]);
            let m = proto.request_measurement(&transport).expect("parses");
            assert_eq!(
                ids(&proto.choices(Setting::Mode, &m)),
                expected,
                "after {first:#04x}"
            );
        }
    }

    /// From the V position the same code is reachable, so a meter that
    /// auto-ranged down to 400 mV can still be switched back.
    #[test]
    fn the_v_position_lists_ac_dc_and_the_400_mv_code() {
        let (proto, m) = read_one(0x00);
        let choices = proto.choices(Setting::Mode, &m);
        assert_eq!(ids(&choices), vec![0x00, 0x01, 0x02]);
        assert_eq!(current_ids(&choices), vec![0x00]);
    }

    #[test]
    fn the_ohm_position_lists_diode_and_continuity() {
        shared::assert_ohm_position_lists_diode_and_continuity::<Vc880Model>(
            0x06,
            &[0x06, 0x07, 0x08],
        );
    }

    // --- Range selection --------------------------------------------------

    #[test]
    fn the_resistance_ladder_is_listed_with_auto_first() {
        shared::assert_resistance_ladder::<Vc880Model>(
            0x06,
            &["400Ω", "4kΩ", "40kΩ", "400kΩ", "4MΩ", "40MΩ"],
        );
    }

    #[test]
    fn an_auto_ranging_reading_marks_auto_current() {
        let (proto, m) = read_one(0x06);
        let choices = proto.choices(Setting::Range, &m);
        assert_eq!(current_ids(&choices), vec![0]);
    }

    /// DC mV has one range and diode none at all: neither is a choice.
    #[test]
    fn single_range_functions_offer_no_ranges() {
        shared::assert_no_range_choices::<Vc880Model>(&[0x02, 0x07, 0x0A]);
    }

    #[test]
    fn pressing_range_writes_one_range_frame() {
        shared::assert_range_button_writes_the_range_frame::<Vc880Model>(&command_frame);
    }

    #[test]
    fn auto_range_writes_the_auto_frame() {
        shared::assert_auto_range_writes_the_auto_frame::<Vc880Model>(&command_frame);
    }

    #[test]
    fn pressing_select_writes_one_shift_setup_frame() {
        shared::assert_select_writes_the_shift_setup_frame::<Vc880Model>(&command_frame);
    }

    /// After a pause the next frame is a new one, and a replay reads a
    /// payload the way the stream did. A frame is 39 bytes, so the second
    /// held one comes in the read that completes the first.
    #[test]
    fn a_discard_drops_held_and_queued_frames() {
        let x = framing::test_frame_be16(&make_payload(0x06, 0x30, b"  1.234", zero_status()));
        let y = make_payload(0x07, 0x30, b"  5.678", zero_status());
        let read = crate::protocol::test_support::assert_driver_contract(
            &mut Vc880Protocol::new(),
            vec![x[..25].to_vec(), [&x[25..], &x[..]].concat()],
            vec![x],
            vec![framing::test_frame_be16(&y)],
        );
        assert_eq!(read.raw_payload, y);
    }

    /// A press drains a bounded number of reads, so a meter streaming without
    /// a gap can't hold it up: the frame after the last is the next one read.
    #[test]
    fn a_press_drains_a_bounded_number_of_reads() {
        let frame = |i: usize| {
            let display: [u8; 7] = format!("{i:>7}").into_bytes().try_into().unwrap();
            framing::test_frame_be16(&make_payload(0x06, 0x30, &display, zero_status()))
        };
        let transport = MockTransport::new((0..PRESS_DRAIN_READS + 4).map(frame).collect());
        let mut proto = Vc880Protocol::new();
        proto.press(&transport, CycleButton::Select).unwrap();
        let next = proto.request_measurement(&transport).unwrap();
        let expected = format!("{PRESS_DRAIN_READS:>7}");
        assert_eq!(next.display_raw.as_deref(), Some(expected.as_str()));
    }

    /// A link lost while draining is the press's error, not a success.
    #[test]
    fn a_link_lost_while_draining_fails_the_press() {
        let stale = framing::test_frame_be16(&make_payload(0x06, 0x30, b"  1.234", zero_status()));
        let transport = MockTransport::new(vec![stale]).fail_after(1, Error::cable_pulled);
        let err = Vc880Protocol::new()
            .press(&transport, CycleButton::Select)
            .unwrap_err();
        assert!(matches!(err, Error::Hid(_)), "{err:?}");
    }

    /// A frame queued before the press names the old function; the press
    /// discards it so the settle reads start with what comes after.
    #[test]
    fn pressing_select_drops_the_frames_already_queued() {
        let stale = framing::test_frame_be16(&make_payload(0x06, 0x30, b"  1.234", zero_status()));
        let transport = MockTransport::new(vec![stale.clone(), stale]);
        let mut proto = Vc880Protocol::new();
        proto.rx_buf().extend_from_slice(&[0xAB, 0xCD, 0x01]);
        proto
            .press(&transport, CycleButton::Select)
            .expect("the frame is written");
        assert!(proto.rx_buf().is_empty());
        // The next frame after the press is the first one read back.
        transport.push_response(framing::test_frame_be16(&make_payload(
            0x07,
            0x30,
            b"  1.234",
            zero_status(),
        )));
        let m = proto.request_measurement(&transport).expect("parses");
        assert_eq!(m.mode_raw, 0x07, "both queued 0x06 frames were dropped");
    }

    #[test]
    fn pressing_hz_is_refused_without_writing() {
        shared::assert_button_refused::<Vc880Model>(CycleButton::Hz, "Hz/%");
    }

    // --- Flag-backed settings ---------------------------------------------

    #[test]
    fn minmax_lists_the_three_step_ring_and_off() {
        shared::assert_minmax_ring::<Vc880Model>(0x00);
    }

    #[test]
    fn the_flag_buttons_write_their_own_command_bytes() {
        shared::assert_flag_buttons_write_their_bytes::<Vc880Model>(&command_frame);
    }

    #[test]
    fn leaving_minmax_writes_the_exit_frame() {
        shared::assert_leaving_minmax_writes_the_exit_frame::<Vc880Model>(&command_frame);
    }

    #[test]
    fn pressing_peak_is_refused_without_writing() {
        shared::assert_button_refused::<Vc880Model>(CycleButton::Peak, "PEAK");
    }

    #[test]
    fn every_functions_labels_are_listed() {
        shared::assert_labels_listed(&Vc880Protocol::new());
        shared::assert_labels_listed(&Vc880Protocol::for_model("vc650bt"));
    }
}
