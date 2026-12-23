//! UT803/UT804 bench multimeter protocol, which the UT71 and Voltcraft
//! VC920/VC940/VC960 handhelds speak too.
//!
//! These meters send 11-byte packets: 9 data bytes (`0x30`-`0x3F`, with odd
//! parity in bit 7 on the UT804), then CR LF. No checksum. Only the low
//! nibbles carry data, and they hold structured measurement data (mode
//! codes, range codes, digit values, status flags), NOT raw LCD segment
//! data.
//!
//! The UT71A/B, UT71C/D/E and VC920/VC940/VC960 send the UT804's layout:
//! their vendor apps decode it with the UT804 app's parser, at the same 2400
//! baud. Only the range labels differ, as the full scales do, and function
//! code E is their power position
//! (docs/research/ut71/reverse-engineered-protocol.md §1-§4).
//!
//! **UT803 and UT804 use different payload layouts** (2026-06 review of
//! the vendor software, spec §7).
//! Positions are the vendor parsers' 1-based indices into the low nibbles.
//!
//! UT804 (position k = byte k):
//! - positions 1-5: digits 1-5 (MSD first; 0xA = blank)
//! - position 6: range (decimal point position via per-mode table)
//! - position 7: mode code (1-15)
//! - position 8: AC/DC (0=default, 1=AC, 2=DC, 3=AC+DC)
//! - position 9: status — bit 3 unknown, bit 2 = **negative sign** (duty-%
//!   selector in frequency mode), bits 1-0: AUTO when == 1
//! - positions 10-11: 0xD 0xA (low nibbles of CR/LF)
//!
//! UT803 (position k = byte k-1: the vendor parser reads 0xA, bytes 1-9,
//! then 0xD):
//! - position 2: range
//! - positions 3-6: digits 1-4 (MSD first)
//! - position 7: mode code (different meanings from UT804!)
//! - position 8: bit 3 = alt-mode (°C over °F), bit 2 = **negative
//!   sign**, bit 1 = low battery, bit 0 = overload
//! - position 9: bit 3 = HOLD, bit 2 = MAX, bit 1 = MIN
//! - position 10: bit 3 = DC, bit 2 = AC, bit 1 = AUTO (else MANU)
//! - positions 1, 11: the fixed 0xA and 0xD, never read by the parser
//!
//! The decimal point value in the per-mode range tables is the position
//! FROM THE LEFT (point placed after digit position+1), matching the
//! vendor's display assembly.
//!
//! See docs/research/ut803/reverse-engineered-protocol.md

use crate::error::{Error, Result};
use crate::flags::StatusFlags;
use crate::measurement::{MeasuredValue, Measurement};
use crate::protocol::framing::{self, FrameErrorRecovery};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    CaptureStep, DeviceFamily, DeviceProfile, Evidence, Fingerprint, MeterKeys, Probing, Protocol,
    Stability, unknown_mode,
};
use crate::specs::{ModeSpecInfo, ModeSpecs, RangeSpec, SpecInfo, SpecSheetTable};
use crate::transport::Transport;
use log::debug;
use std::borrow::Cow;
use std::fmt;

mod capture;
pub(crate) mod devices;
mod specs_ut71;
mod specs_ut71a;
mod specs_ut71b;
mod specs_ut71cde;
mod specs_ut803;
mod specs_ut804;
mod specs_vc920;

/// Which meter model the packets come from. All share the framing; the
/// UT803 has a payload layout of its own, and the rest send the UT804's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Model {
    Ut803,
    Ut804,
    /// UT71A: the UT804's packets, on a 20000-count display
    /// (docs/research/ut71/reverse-engineered-protocol.md §3.5, §4).
    Ut71A,
    /// UT71B: the UT71A's packets and range labels; nothing on the wire
    /// tells the two apart (ut71 spec §3.5, §4).
    Ut71B,
    /// UT71C/D/E: the UT804's packets and range labels (ut71 spec §3.5, §4).
    Ut71Cde,
    /// Voltcraft VC920/VC940/VC960: the UT71C/D/E's packets, with a 750V
    /// top AC V range (ut71 spec §3.5, §4).
    Vc920,
}

impl Model {
    /// Whether the model sends the UT804's payload layout.
    fn ut804_layout(self) -> bool {
        match self {
            Model::Ut803 => false,
            Model::Ut804 | Model::Ut71A | Model::Ut71B | Model::Ut71Cde | Model::Vc920 => true,
        }
    }

    /// The model's registry id: the profile's, and the one reports name the
    /// model by, so the hint they print selects the same parser.
    fn report_id(self) -> &'static str {
        match self {
            Model::Ut803 => devices::UT803.id,
            Model::Ut804 => devices::UT804.id,
            Model::Ut71A => devices::UT71A.id,
            Model::Ut71B => devices::UT71B.id,
            Model::Ut71Cde => devices::UT71CDE.id,
            Model::Vc920 => devices::VC920.id,
        }
    }

    /// The UT71 model's column of the manual's spec tables.
    fn ut71_tables(self) -> Option<&'static specs_ut71::Ut71Tables> {
        match self {
            Model::Ut71A => Some(&specs_ut71a::TABLES),
            Model::Ut71B => Some(&specs_ut71b::TABLES),
            Model::Ut71Cde => Some(&specs_ut71cde::TABLES),
            Model::Ut803 | Model::Ut804 | Model::Vc920 => None,
        }
    }

    /// The range label this model shows for a (mode, range) pair
    /// [`ut804_mode_info`] labels `ut804`: the same codes and decimal points
    /// on every UT804-layout model, with full scales of their own (ut71 spec
    /// §3.5). The UT803 parser gives no labels and never asks.
    fn range_label(self, mode: u8, range: u8, ut804: &'static str) -> &'static str {
        match self {
            Model::Ut803 | Model::Ut804 | Model::Ut71Cde => ut804,
            Model::Ut71A | Model::Ut71B => ut71ab_range_label(mode, range),
            // The Voltcraft manuals stop AC V at 750V; DC V keeps 1000V.
            Model::Vc920 if (mode, range) == (0x2, 4) => "750V",
            Model::Vc920 => ut804,
        }
    }
}

/// UT804 per-(mode, range) display info: mode name, unit, decimal point
/// position from the left (point after digit `pos+1`; a position past the
/// last digit means an integer display), and range label.
///
/// From the vendor parser's unit strings and range switches (spec §7.4
/// item 7), with unit glyphs resolved from
/// the vendor LCD fonts (`#`=°C, `?`=°F, `)`=diode, `&`=beeper, `*`=Ω).
/// The labels are the full ranges of the UT804 manual's Table 2-3 (spec
/// §3.7), which match the decimal points, with two corrections. That table
/// gives AC mA the µA ranges, a typo, as the meter's `00.000 mA` on AC mA
/// range 0 shows (#16). It gives AC V's top range as 750V, where the
/// manual's own spec tables and the datasheet give 1000V, as for DC.
/// Temperature has no label, as on the other families, nor do duty and the
/// 4-20 mA %, which the table gives no range.
fn ut804_mode_info(mode: u8, range: u8) -> Option<(&'static str, &'static str, u8, &'static str)> {
    Some(match mode {
        // Modes 1 and 2 have byte-identical handlers; the AC/DC label
        // comes solely from position 8. DC V sends 1, AC V 2 (#16).
        0x1 | 0x2 => match range {
            1 => ("V", "V", 0, "4V"),    // 3.9999
            2 => ("V", "V", 1, "40V"),   // 39.999
            3 => ("V", "V", 2, "400V"),  // 399.99
            4 => ("V", "V", 3, "1000V"), // 1000.0
            _ => return None,
        },
        0x3 => ("mV", "mV", 2, "400mV"), // 399.99 fixed
        0x4 => match range {
            1 => ("Ω", "Ω", 2, "400Ω"), // 399.99 Ω
            2 => ("Ω", "kΩ", 0, "4kΩ"),
            3 => ("Ω", "kΩ", 1, "40kΩ"),
            4 => ("Ω", "kΩ", 2, "400kΩ"),
            5 => ("Ω", "MΩ", 0, "4MΩ"),
            6 => ("Ω", "MΩ", 1, "40MΩ"),
            _ => return None,
        },
        0x5 => match range {
            1 => ("Capacitance", "nF", 1, "40nF"),
            2 => ("Capacitance", "nF", 2, "400nF"),
            3 => ("Capacitance", "µF", 0, "4µF"),
            4 => ("Capacitance", "µF", 1, "40µF"),
            5 => ("Capacitance", "µF", 2, "400µF"),
            6 => ("Capacitance", "mF", 0, "4mF"),
            7 => ("Capacitance", "mF", 1, "40mF"),
            _ => return None,
        },
        0x6 => ("Temperature", "°C", 3, ""),
        0x7 => match range {
            0 => ("µA", "µA", 2, "400µA"),  // 399.99
            1 => ("µA", "µA", 3, "4000µA"), // 3999.9
            _ => return None,
        },
        0x8 => match range {
            0 => ("mA", "mA", 1, "40mA"),  // 39.999
            1 => ("mA", "mA", 2, "400mA"), // 399.99
            _ => return None,
        },
        0x9 => ("A", "A", 1, "10A"), // 10.000
        0xA => ("Continuity", "Ω", 2, "400Ω"),
        0xB => ("Diode", "V", 0, "4V"),
        0xC => match range {
            0 => ("Frequency", "Hz", 1, "40Hz"),
            1 => ("Frequency", "Hz", 2, "400Hz"),
            2 => ("Frequency", "kHz", 0, "4kHz"),
            3 => ("Frequency", "kHz", 1, "40kHz"),
            4 => ("Frequency", "kHz", 2, "400kHz"),
            5 => ("Frequency", "MHz", 0, "4MHz"),
            6 => ("Frequency", "MHz", 1, "40MHz"),
            7 => ("Frequency", "MHz", 2, "400MHz"),
            _ => return None,
        },
        0xD => ("Temperature", "°F", 3, ""),
        // Power in watts, on the UT71E's and VC940's W position; the UT804
        // has none and never sends it
        // (docs/research/ut71/reverse-engineered-protocol.md §3.2).
        0xE => ("Power", "W", 3, ""),
        // The 4-20 mA loop current as a % reading, on the mA position (UT804
        // manual Table 2-1). The mode keeps the vendor's unit string "mA%"
        // as its name; the LCD shows the unit as "%" (#16).
        0xF => ("mA%", "%", 2, ""),
        _ => return None,
    })
}

/// UT804 modes whose AC/DC nibble value 0 defaults to a DC label
/// (vendor applies "DC" to DC V/mV/µA/mA/A, spec §3.5).
///
/// Mode 2, AC V, is left out: the vendor gives it no label at 0
/// (spec §3.5; ut71 spec §3.3): AC V sends 1 and 3, and no meter has sent it
/// with 0 (#16), which is reported.
fn ut804_default_dc(mode: u8) -> bool {
    mode != UT804_AC_V && ut804_takes_coupling(mode)
}

const UT804_AC_V: u8 = 0x2;

/// UT804 modes that take couplings 1-3 (spec §3.5): V, mV, µA, mA and A.
fn ut804_takes_coupling(mode: u8) -> bool {
    matches!(mode, 0x1 | UT804_AC_V | 0x3 | 0x7 | 0x8 | 0x9)
}

/// UT71A/B range labels for the pairs [`ut804_mode_info`] knows: the UT804's
/// codes and decimal points on a 20000-count display, so half its full
/// scales, with 1000V still on top. Each is the full scale both the A/B
/// vendor app and the UT71 manual's A/B ranges give
/// (docs/research/ut71/reverse-engineered-protocol.md §3.5). Neither gives
/// continuity or diode a range (the app gives them only chart scales), so
/// they have no label, nor, as on the
/// UT804, do temperature, power and the 4-20 mA %.
fn ut71ab_range_label(mode: u8, range: u8) -> &'static str {
    match (mode, range) {
        (0x1 | 0x2, 1) => "2V",
        (0x1 | 0x2, 2) => "20V",
        (0x1 | 0x2, 3) => "200V",
        (0x1 | 0x2, 4) => "1000V",
        (0x3, _) => "200mV",
        (0x4, 1) => "200Ω",
        (0x4, 2) => "2kΩ",
        (0x4, 3) => "20kΩ",
        (0x4, 4) => "200kΩ",
        (0x4, 5) => "2MΩ",
        (0x4, 6) => "20MΩ",
        (0x5, 1) => "20nF",
        (0x5, 2) => "200nF",
        (0x5, 3) => "2µF",
        (0x5, 4) => "20µF",
        (0x5, 5) => "200µF",
        (0x5, 6) => "2mF",
        (0x5, 7) => "20mF",
        (0x7, 0) => "200µA",
        (0x7, 1) => "2000µA",
        (0x8, 0) => "20mA",
        (0x8, 1) => "200mA",
        (0x9, _) => "10A",
        (0xC, 0) => "20Hz",
        (0xC, 1) => "200Hz",
        (0xC, 2) => "2kHz",
        (0xC, 3) => "20kHz",
        (0xC, 4) => "200kHz",
        (0xC, 5) => "2MHz",
        (0xC, 6) => "20MHz",
        (0xC, 7) => "200MHz",
        _ => "",
    }
}

/// UT803 per-(mode, range) display info, same convention as
/// [`ut804_mode_info`] but with 4 digits and the UT803's own mode codes
/// (spec §7.4 item 4). `alt` is position 8 bit 3, which picks °C over °F
/// for temperature.
fn ut803_mode_info(mode: u8, range: u8, alt: bool) -> Option<(&'static str, &'static str, u8)> {
    Some(match mode {
        0xB => match range {
            0 => ("V", "V", 0),   // 5.999
            1 => ("V", "V", 1),   // 59.99
            2 => ("V", "V", 2),   // 599.9
            3 => ("V", "V", 3),   // 1000
            4 => ("mV", "mV", 2), // 599.9 mV
            _ => return None,
        },
        0xD => match range {
            0 => ("µA", "µA", 2), // 599.9
            1 => ("µA", "µA", 3), // 5999
            _ => return None,
        },
        0xF => match range {
            0 => ("mA", "mA", 1), // 59.99
            1 => ("mA", "mA", 2), // 599.9
            _ => return None,
        },
        0x9 => ("A", "A", 1), // 10.00
        0x3 => match range {
            0 => ("Ω", "Ω", 2), // 599.9
            1 => ("Ω", "kΩ", 0),
            2 => ("Ω", "kΩ", 1),
            3 => ("Ω", "kΩ", 2),
            4 => ("Ω", "MΩ", 0),
            5 => ("Ω", "MΩ", 1),
            _ => return None,
        },
        // Frequency whatever the alt bit says, as the vendor app shows it;
        // range 0 is whole hertz (spec §3.4).
        0x2 => match range {
            0 => ("Frequency", "Hz", 3),
            1 => ("Frequency", "kHz", 1),
            2 => ("Frequency", "kHz", 2),
            3 => ("Frequency", "MHz", 0),
            4 => ("Frequency", "MHz", 1),
            5 => ("Frequency", "MHz", 2),
            _ => return None,
        },
        0x4 => {
            if alt {
                ("Temperature", "°C", 3)
            } else {
                ("Temperature", "°F", 3)
            }
        }
        // The Ω function's 600 Ω range, digits 1-3 whole ohms: digit 4, which
        // the vendor app's LCD hides, is tenths (spec §3.4).
        0x5 => ("Continuity", "Ω", 2),
        0x1 => ("Diode", "V", 0), // 5.999
        0x6 => match range {
            0 => ("Capacitance", "nF", 0),
            1 => ("Capacitance", "nF", 1),
            2 => ("Capacitance", "nF", 2),
            3 => ("Capacitance", "µF", 0),
            4 => ("Capacitance", "µF", 1),
            5 => ("Capacitance", "µF", 2),
            6 => ("Capacitance", "mF", 0),
            7 => ("Capacitance", "mF", 1),
            _ => return None,
        },
        // The hFE and β indicators, no point (spec §3.4).
        0xE => ("hFE", "β", 3),
        _ => return None,
    })
}

/// The packet being parsed, for reporting what in it no spec section
/// covers. Displays as the low nibbles of data bytes 1-9 in hex, the same
/// wire order for both models.
#[derive(Clone, Copy)]
struct Unrecognised<'a> {
    model: &'static str,
    nibbles: &'a [u8],
}

impl Unrecognised<'_> {
    fn report(self, what: &'static str) {
        report_unknown(self.model, what, format_args!("nibbles {self}"));
    }
}

impl fmt::Display for Unrecognised<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.nibbles.iter().try_for_each(|n| write!(f, "{n:X}"))
    }
}

/// Build the value and display string from MSD-first digit nibbles and a
/// decimal position from the left (point after digit `dp_pos + 1`, none past
/// the last). Digit nibble 0xA is a blank: `blank` is the digit the spec
/// documents as one, if any (the UT804's digit 5 on its 4000-count setting).
/// Any other blank is reported. Before the first digit it still reads, as
/// the point's place does not depend on it; after one, or with no digit at
/// all, what the packet means is unknown and the reading is `?`.
fn assemble_value(
    unrecognised: Unrecognised,
    digits: &[u8],
    blank: Option<usize>,
    dp_pos: u8,
    negative: bool,
) -> Result<(MeasuredValue, Option<String>)> {
    let undocumented = |i: usize, d: u8| d == 0xA && blank != Some(i);
    // Digits are 0-9 (spec §3.2), blank only where `blank` says (§3.1).
    if (digits.iter().enumerate()).any(|(i, &d)| d > 0xA || undocumented(i, d)) {
        unrecognised.report("digit nibble");
    }
    if let Some(&d) = digits.iter().find(|&&d| d > 0xA) {
        return Err(Error::invalid_response(
            format!("ut80x invalid digit nibble {d:#04x}"),
            digits,
        ));
    }
    let leading = digits.iter().take_while(|&&d| d == 0xA).count();
    if leading == digits.len()
        || (digits.iter().enumerate().skip(leading)).any(|(i, &d)| undocumented(i, d))
    {
        return Ok((MeasuredValue::UNRECOGNISED, None));
    }
    let mut s = String::with_capacity(digits.len() + 2);
    if negative {
        s.push('-');
    }
    for (i, &d) in digits.iter().enumerate() {
        if d != 0xA {
            s.push((b'0' + d) as char);
        }
        if i == dp_pos as usize && i + 1 < digits.len() {
            s.push('.');
        }
    }
    let trimmed = s.trim_end_matches('.').to_string();
    let value: f64 = trimmed.parse().map_err(|_| {
        unrecognised.report("value");
        Error::invalid_response(format!("ut80x unparseable value {trimmed:?}"), digits)
    })?;
    Ok((MeasuredValue::Normal(value), Some(trimmed)))
}

/// Packet length: 9 data bytes, CR, LF (spec §2.1).
const PACKET_LEN: usize = 11;

/// The packet terminator, compared with bit 7 masked: issue #16's UT804
/// sends CR as `0D` and LF as `8A`.
const CR: u8 = 0x0D;
const LF: u8 = 0x0A;

/// Whether `bytes` is one whole packet: nine `0x30`-`0x3F` data bytes, CR,
/// LF.
///
/// Bit 7 is masked, not checked. The UT804 puts odd parity there (7O1 read
/// as 8N1, issue #16), but which data-bit setting the CH9325 takes from our
/// feature report is unverified (spec §1.2), so a stream with the parity
/// bit stripped is accepted too.
fn is_packet(bytes: &[u8]) -> bool {
    bytes.len() == PACKET_LEN
        && bytes[..PACKET_LEN - 2].iter().all(|b| b & 0x70 == 0x30)
        && bytes[PACKET_LEN - 2] & 0x7F == CR
        && bytes[PACKET_LEN - 1] & 0x7F == LF
}

/// Find the first whole packet in `buf`.
///
/// Returns the packet's bytes as received, bit 7 included, and the offset
/// just past it. Never fails: the stream has no header to resync on, so a
/// partial first packet, or one that lost a byte, is only a window that is
/// not a packet — the previous packet's CR or LF sits where a data byte
/// should be. `Ok(None)` until a whole packet has arrived.
fn extract_packet(buf: &[u8]) -> Result<Option<(Vec<u8>, usize)>> {
    Ok(buf
        .windows(PACKET_LEN)
        .position(is_packet)
        .map(|start| (buf[start..start + PACKET_LEN].to_vec(), start + PACKET_LEN)))
}

/// The low nibbles of a whole packet: the UT804 parser's positions 1-11.
fn low_nibbles(packet: &[u8]) -> Result<[u8; PACKET_LEN]> {
    if !is_packet(packet) {
        return Err(Error::invalid_response(
            "ut80x: not a packet of 9 data bytes and CR LF",
            packet,
        ));
    }
    let mut nibbles = [0u8; PACKET_LEN];
    for (nibble, byte) in nibbles.iter_mut().zip(packet) {
        *nibble = byte & 0x0F;
    }
    Ok(nibbles)
}

/// The AC/DC coupling a packet names for its reading.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Coupling {
    Dc,
    Ac,
    AcDc,
}

/// Which display a UT71 or VC9x0 packet's reading came from (ut71 spec
/// §3.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CountMode {
    /// The display's full count: 40000, or 20000 on the UT71A/B.
    Full,
    /// The 4000-count display: the blue key held at power-on, or the
    /// VC9x0's resistance, whose fifth digit is blank.
    Count4000,
}

/// A UT804 packet's positions (spec §2.1), read here once for everything
/// that decodes a UT804 payload.
struct Ut804Fields {
    /// Positions 1-11; `nibbles[k-1]` is position k.
    nibbles: [u8; PACKET_LEN],
    /// Position 6 (spec §3.7).
    range: u8,
    /// Position 7 (spec §3.4).
    mode: u8,
    /// Position 8 (spec §3.5).
    acdc: u8,
    /// Position 9 (spec §3.6).
    status: u8,
}

impl Ut804Fields {
    /// Fails on anything that is not one whole packet.
    fn decode(packet: &[u8]) -> Result<Self> {
        let nibbles = low_nibbles(packet)?;
        Ok(Self {
            nibbles,
            range: nibbles[5],
            mode: nibbles[6],
            acdc: nibbles[7],
            status: nibbles[8],
        })
    }

    /// Status bit 2: the minus sign (spec §3.6).
    fn sign_bit(&self) -> bool {
        self.status & 0x4 != 0
    }

    /// In frequency mode the sign bit selects the duty-cycle display
    /// (spec §7.4 item 7) — a negative frequency is impossible, so the
    /// bit is reused.
    fn duty(&self) -> bool {
        self.mode == 0xC && self.sign_bit()
    }

    /// The coupling position 8 names (spec §3.5): 1 AC, 2 DC, 3 AC+DC, and
    /// 0 DC on the modes [`ut804_default_dc`] lists. A 1-3 on a mode without
    /// coupling is still returned (the parser reports it); `None` is a 0
    /// there, or a value past 3.
    fn coupling(&self) -> Option<Coupling> {
        ut804_coupling(self.mode, self.acdc)
    }

    /// The display the reading came from: byte 4 (the fifth digit) is `A`,
    /// blank, on the 4000-count display (ut71 spec §3.1). `None` for an
    /// overload or LO packet, whose bytes 2-4 carry no digits: a UT71D sent
    /// `A` there on its full display too (#22).
    fn count_mode(&self) -> Option<CountMode> {
        match self.nibbles {
            [0xA, ..] => None,
            [_, _, _, _, 0xA, ..] => Some(CountMode::Count4000),
            _ => Some(CountMode::Full),
        }
    }
}

/// [`Ut804Fields::coupling`], from the mode and the coupling nibble.
fn ut804_coupling(mode: u8, acdc: u8) -> Option<Coupling> {
    match acdc {
        1 => Some(Coupling::Ac),
        2 => Some(Coupling::Dc),
        3 => Some(Coupling::AcDc),
        0 if ut804_default_dc(mode) => Some(Coupling::Dc),
        _ => None,
    }
}

/// Whether the coupling nibble holds a value §3.5 gives `mode`: 0-3, and
/// only V, mV, µA, mA and A have one, AC V no 0.
fn ut804_acdc_documented(mode: u8, acdc: u8) -> bool {
    match acdc {
        0 => mode != UT804_AC_V,
        1..=3 => ut804_takes_coupling(mode),
        _ => false,
    }
}

/// The 4-20 mA % packet a UT71D sends on turning from AC mA, its coupling
/// still AC (#22, ut71 spec §3.3): seen, so not reported, and read with no
/// coupling. Only the UT71C/D/E entry has sent it.
fn loop_percent_keeps_ac(model: Model, mode: u8, acdc: u8) -> bool {
    model == Model::Ut71Cde && (mode, acdc) == (0xF, 1)
}

/// A UT803 packet's positions (spec §2.1), read here once for everything
/// that decodes a UT803 payload.
struct Ut803Fields {
    /// The vendor parser reads 0xA, the low nibbles of bytes 1-9, then
    /// 0xD; this rebuilds that string, so `nibbles[k-1]` is position k, as
    /// for the UT804.
    nibbles: [u8; PACKET_LEN],
    /// Position 2.
    range: u8,
    /// Position 7 (spec §7.4 item 4).
    mode: u8,
    /// Position 8: alt, sign, overload (module doc).
    nib8: u8,
    /// Position 9: HOLD and indicators (module doc).
    nib9: u8,
    /// Position 10: DC, AC, AUTO (module doc).
    nib10: u8,
}

impl Ut803Fields {
    /// Fails on anything that is not one whole packet.
    fn decode(packet: &[u8]) -> Result<Self> {
        let wire = low_nibbles(packet)?;
        let mut nibbles = [0u8; PACKET_LEN];
        nibbles[0] = 0xA;
        nibbles[1..PACKET_LEN - 1].copy_from_slice(&wire[..PACKET_LEN - 2]);
        nibbles[PACKET_LEN - 1] = 0xD;
        Ok(Self {
            nibbles,
            range: nibbles[1],
            mode: nibbles[6],
            nib8: nibbles[7],
            nib9: nibbles[8],
            nib10: nibbles[9],
        })
    }

    /// Position 8 bit 3: °C for temperature (spec §7.4 item 4).
    fn alt(&self) -> bool {
        self.nib8 & 0x8 != 0
    }

    /// Position 10 bit 3 is DC and bit 2 AC; both is AC+DC, open on the
    /// UT803 (spec §5), and neither is `None`.
    fn coupling(&self) -> Option<Coupling> {
        match (self.nib10 & 0x8 != 0, self.nib10 & 0x4 != 0) {
            (true, false) => Some(Coupling::Dc),
            (false, true) => Some(Coupling::Ac),
            (true, true) => Some(Coupling::AcDc),
            (false, false) => None,
        }
    }
}

/// Mode name, unit and decimal point position, with no name when the (mode,
/// range) pair is absent from the per-model table.
fn mode_info_or_unknown(
    unrecognised: Unrecognised,
    info: Option<(&'static str, &'static str, u8)>,
) -> (Option<&'static str>, &'static str, u8) {
    match info {
        Some((name, unit, dp_pos)) => (Some(name), unit, dp_pos),
        None => {
            // The tables hold every pair the spec gives (§7.4 items 4 and 7).
            // Position 4 is past the last digit of either layout, so no point:
            // no source gives one (spec §3.8, ut71 spec §3.6).
            unrecognised.report("mode/range pair");
            (None, "", 4)
        }
    }
}

/// The mode a UT804-layout reading names in frequency mode with the sign
/// bit set (spec §7.4 item 7).
const DUTY_MODE: &str = "Duty %";

/// A UT804-layout reading's mode: `name` from [`ut804_mode_info`], with the
/// coupling position 8 names on the V/mV/current modes (0 = default DC);
/// other modes keep their plain name.
fn ut804_mode_name(name: &'static str, coupling: Option<Coupling>) -> &'static str {
    let label = match coupling {
        Some(Coupling::Ac) => match name {
            "V" => Some("AC V"),
            "mV" => Some("AC mV"),
            "µA" => Some("AC µA"),
            "mA" => Some("AC mA"),
            "A" => Some("AC A"),
            _ => None,
        },
        Some(Coupling::Dc) => match name {
            "V" => Some("DC V"),
            "mV" => Some("DC mV"),
            "µA" => Some("DC µA"),
            "mA" => Some("DC mA"),
            "A" => Some("DC A"),
            _ => None,
        },
        Some(Coupling::AcDc) => match name {
            "V" => Some("AC+DC V"),
            "mV" => Some("AC+DC mV"),
            "µA" => Some("AC+DC µA"),
            "mA" => Some("AC+DC mA"),
            "A" => Some("AC+DC A"),
            _ => None,
        },
        None => None,
    };
    label.unwrap_or(name)
}

/// The vendor app's overload text, signed when the sign bit is set.
fn overload_display(negative: bool) -> &'static str {
    if negative { "-0L" } else { "0L" }
}

/// What a UT804's LCD shows for a packet whose digit 1 is blank — an
/// overload, or LO on the 4-20 mA % reading: the digit nibbles as drawn, A
/// a blank and C an `L`, with the range's decimal point after digit
/// `dp_pos + 1` and the sign in front (spec §3.3). `None` where a nibble is
/// one the LCD has not been seen to draw.
///
/// Issue #16's LCD confirmed four frames: `A A 0 C A` on Ω range 6 shows
/// `.OL`, on diode `. OL`, on continuity `0.L`, and `A C 0 A A` on mode F
/// with the sign bit `- LO.`. The 7-segment O is the digit 0, so the text
/// keeps `0`, and a blank draws nothing, so the diode's reads `.0L`.
fn ut804_lcd_text(digits: &[u8], dp_pos: u8, negative: bool) -> Option<String> {
    let mut s = String::with_capacity(digits.len() + 2);
    if negative {
        s.push('-');
    }
    for (i, &d) in digits.iter().enumerate() {
        match d {
            0x0..=0x9 => s.push((b'0' + d) as char),
            0xA => {}
            0xC => s.push('L'),
            _ => return None,
        }
        // The point follows a digit position, drawn or blank: Ω range 6
        // has two blanks before it. None past the last digit.
        if i == dp_pos as usize && i + 1 < digits.len() {
            s.push('.');
        }
    }
    Some(s)
}

/// Parse a UT804 packet. Position k is byte k (spec §2.1), so
/// `nibbles[k-1]` is position k.
#[cfg(test)]
fn parse_measurement_ut804(packet: &[u8]) -> Result<Measurement> {
    parse_ut804_layout(Model::Ut804, packet)
}

/// Parse a packet in the UT804's layout for `model`. The UT71 and VC9x0 send
/// the UT804's packets, which their vendor apps decode with the UT804 app's
/// parser (docs/research/ut71/reverse-engineered-protocol.md §2, §3); only
/// the range labels, and the id in reports, differ.
fn parse_ut804_layout(model: Model, packet: &[u8]) -> Result<Measurement> {
    let f = Ut804Fields::decode(packet)?;
    let nibbles = &f.nibbles;
    let unrecognised = Unrecognised {
        model: model.report_id(),
        nibbles: &nibbles[..9],
    };

    // Status nibble (vendor char 9, spec §3.6):
    // bit 3 stripped (unknown), bit 2 = sign, remaining value == 1 → AUTO.
    let sign_bit = f.sign_bit();
    let auto_range = f.status & 0x3 == 0x1;
    // Bit 3 has no known meaning (§3.6); bits 1 and 0 are MAN and AUTO,
    // never both (§8).
    if f.status & 0x8 != 0 || f.status & 0x3 == 0x3 {
        unrecognised.report("status bits");
    }
    let stale_ac = loop_percent_keeps_ac(model, f.mode, f.acdc);
    if !stale_ac && !ut804_acdc_documented(f.mode, f.acdc) {
        unrecognised.report("ac/dc nibble");
    }

    let coupling = if stale_ac { None } else { f.coupling() };
    let info = ut804_mode_info(f.mode, f.range);
    let (mode_name, unit, dp_pos) = mode_info_or_unknown(
        unrecognised,
        info.map(|(name, unit, dp_pos, _)| (name, unit, dp_pos)),
    );

    let (mode, negative, dp_pos, unit): (Cow<'static, str>, bool, u8, &'static str) = if f.duty() {
        (Cow::Borrowed(DUTY_MODE), false, 2, "%")
    } else {
        let mode = match mode_name {
            Some(name) => Cow::Borrowed(ut804_mode_name(name, coupling)),
            None => unknown_mode(f.mode),
        };
        (mode, sign_bit, dp_pos, unit)
    };
    // Duty has no range of its own (spec §3.7).
    let range_label = match info {
        Some((.., label)) if !f.duty() => model.range_label(f.mode, f.range, label),
        _ => "",
    };

    let dc = matches!(coupling, Some(Coupling::Dc | Coupling::AcDc));

    // Overload frames: digit 1 = 0xA, digit 2 picks the pattern: A an
    // overload (possibly negative), C LO; digits 3-5 are ignored (spec §7.4
    // item 6). The vendor reads LO as 0.0, but the LCD shows LO with no
    // number (spec §3.3), so it is no reading here: a 0 would pass for a real
    // 4 mA. On the UT804, F is the "HI" pattern of the §8 cross-reference,
    // and the manual names HI beside LO; what the LCD draws for it is
    // unknown (§3.2), so it carries no digits. The vendor takes any other
    // pattern as an overload; nothing says the meter shows OL for it, so it
    // is reported and read as `?`. The vendor shows
    // zeros for B in digit 4 and nothing says why (§3.2), so no 0 is made
    // up for it.
    let (value, display_raw) = if nibbles[0] == 0xA {
        // The LCD's own text for the patterns it has been seen to draw,
        // the vendor's fixed "L0" / "0L" for the rest.
        let lcd = || ut804_lcd_text(&nibbles[0..5], dp_pos, negative);
        match nibbles[1] {
            0xA => (
                MeasuredValue::Overload,
                Some(lcd().unwrap_or_else(|| overload_display(negative).to_string())),
            ),
            0xC => (
                MeasuredValue::NoReading("LO"),
                Some(lcd().unwrap_or_else(|| "L0".to_string())),
            ),
            0xF if model == Model::Ut804 => (MeasuredValue::NoReading("HI"), None),
            _ => {
                unrecognised.report("overload pattern");
                (MeasuredValue::UNRECOGNISED, None)
            }
        }
    } else if nibbles[3] == 0xB {
        unrecognised.report("digit");
        (MeasuredValue::UNRECOGNISED, None)
    } else {
        // Digit 5 is blank on the 4000-count display (§3.1, §5).
        assemble_value(unrecognised, &nibbles[0..5], Some(4), dp_pos, negative)?
    };

    let flags = StatusFlags {
        auto_range,
        dc,
        ..Default::default()
    };

    Ok(Measurement {
        mode,
        mode_raw: f.mode as u16,
        range_raw: f.range,
        unit: Cow::Borrowed(unit),
        range_label: Cow::Borrowed(range_label),
        display_raw,
        flags,
        ..Measurement::from_payload(packet, value)
    })
}

/// A UT803 reading's mode: `name` from [`ut803_mode_info`], volts named
/// DC or AC by position 10's DC bit.
fn ut803_mode_name(name: &'static str, dc: bool) -> &'static str {
    match (name, dc) {
        ("V", true) => "DC V",
        ("V", false) => "AC V",
        ("mV", true) => "DC mV",
        ("mV", false) => "AC mV",
        _ => name,
    }
}

/// Every label the parsers produce, by model: each (mode, range) pair the
/// model's table knows, with every coupling (UT804 layout) or DC bit and
/// alt bit (UT803), and the UT804 layout's range labels.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    use crate::text::TextKind;
    let models = [
        Model::Ut803,
        Model::Ut804,
        Model::Ut71A,
        Model::Ut71B,
        Model::Ut71Cde,
        Model::Vc920,
    ];
    // Positions 6 and 7 are nibbles.
    let nibbles = || 0..=0x0F_u8;
    for model in models {
        let by = model.report_id();
        for (mode, range) in nibbles().flat_map(|m| nibbles().map(move |r| (m, r))) {
            if !model.ut804_layout() {
                for alt in [false, true] {
                    if let Some((name, ..)) = ut803_mode_info(mode, range, alt) {
                        for dc in [false, true] {
                            out.add(TextKind::Mode, ut803_mode_name(name, dc), by);
                        }
                    }
                }
                continue;
            }
            let Some((name, _, _, label)) = ut804_mode_info(mode, range) else {
                continue;
            };
            for acdc in nibbles().filter(|&acdc| ut804_acdc_documented(mode, acdc)) {
                let coupling = ut804_coupling(mode, acdc);
                out.add(TextKind::Mode, ut804_mode_name(name, coupling), by);
            }
            out.add(TextKind::Range, model.range_label(mode, range, label), by);
        }
        if model.ut804_layout() {
            out.add(TextKind::Mode, DUTY_MODE, by);
        }
    }
    // A VC920 reading's bands are relabelled from the sheet's.
    for label in specs_vc920::view_labels() {
        out.add(TextKind::Band, label, Model::Vc920.report_id());
    }
}

/// Parse a UT803 packet, by the vendor parser's positions
/// ([`Ut803Fields`]).
pub(crate) fn parse_measurement_ut803(packet: &[u8]) -> Result<Measurement> {
    let f = Ut803Fields::decode(packet)?;
    let nibbles = &f.nibbles;
    // Positions 2-10 are data bytes 1-9.
    let unrecognised = Unrecognised {
        model: Model::Ut803.report_id(),
        nibbles: &nibbles[1..10],
    };

    let alt = f.alt();
    let negative = f.nib8 & 0x4 != 0;
    let overload = f.nib8 & 0x1 != 0;
    // Nibble 8 bit 1 lights the battery glyph, and nibble 9 bits 3, 2 and 1
    // HOLD, MAX and MIN (spec §7.4 item 2).
    let low_battery = f.nib8 & 0x2 != 0;
    let hold = f.nib9 & 0x8 != 0;
    let max = f.nib9 & 0x4 != 0;
    let min = f.nib9 & 0x2 != 0;
    let dc = f.nib10 & 0x8 != 0;
    let auto_range = f.nib10 & 0x2 != 0;
    // Nibble 9 bit 0 has no known meaning, and the alt bit only picks °C
    // (§7.4 items 2 and 4; bit map in the module doc).
    if f.nib9 & 0x1 != 0 || (alt && f.mode != 0x4) {
        unrecognised.report("status bits");
    }

    let (mode_name, unit, dp_pos) =
        mode_info_or_unknown(unrecognised, ut803_mode_info(f.mode, f.range, alt));

    let mode: Cow<'static, str> = match mode_name {
        Some(name) => {
            // Volts are DC or AC: both bits is AC+DC, open on the UT803 (§5),
            // and neither is undocumented.
            if matches!(name, "V" | "mV")
                && !matches!(f.coupling(), Some(Coupling::Dc | Coupling::Ac))
            {
                unrecognised.report("ac/dc bits");
            }
            Cow::Borrowed(ut803_mode_name(name, dc))
        }
        None => unknown_mode(f.mode),
    };

    let (value, display_raw) = if overload {
        (
            MeasuredValue::Overload,
            Some(overload_display(negative).to_string()),
        )
    } else {
        // The spec documents no UT803 blank digit (§7.4 item 4).
        assemble_value(unrecognised, &nibbles[2..6], None, dp_pos, negative)?
    };

    let flags = StatusFlags {
        hold,
        max,
        min,
        low_battery,
        auto_range,
        dc,
        ..Default::default()
    };

    Ok(Measurement {
        mode,
        mode_raw: f.mode as u16,
        range_raw: f.range,
        unit: Cow::Borrowed(unit),
        display_raw,
        flags,
        ..Measurement::from_payload(packet, value)
    })
}

// --- Protocol trait implementation ---

const COMMANDS: &[&str] = &[];

/// How long the UT803's init leaves the CH9325 after changing its rate,
/// as the transport's own start-up does after its first report.
const UT803_RATE_SETTLE: std::time::Duration = std::time::Duration::from_millis(100);

/// Protocol implementation for the meters on the CH9325 11-byte packet
/// stream: the UT803/UT804 bench meters, and the UT71 and Voltcraft VC9x0
/// handhelds that send the UT804's packets.
pub(crate) struct Ut80xProtocol {
    rx_buf: Vec<u8>,
    model: Model,
    profile: DeviceProfile,
}

impl Ut80xProtocol {
    fn new(model: Model, stability: Stability, verification_issue: u16) -> Self {
        Self {
            rx_buf: Vec::with_capacity(128),
            model,
            profile: DeviceProfile {
                id: model.report_id(),
                stability,
                supported_commands: COMMANDS,
                max_aux_values: 0,
                verification_issue: Some(verification_issue),
                meter_keys: MeterKeys::NONE,
            },
        }
    }

    pub(crate) fn new_ut803() -> Self {
        Self::new(Model::Ut803, Stability::Experimental, 15)
    }

    pub(crate) fn new_ut804() -> Self {
        Self::new(Model::Ut804, Stability::Verified, 16)
    }

    pub(crate) fn new_ut71a() -> Self {
        Self::new(Model::Ut71A, Stability::Experimental, 22)
    }

    pub(crate) fn new_ut71b() -> Self {
        Self::new(Model::Ut71B, Stability::Experimental, 22)
    }

    /// A UT71D has run every function and button it has but AC+DC on the
    /// current positions (issue #22, 2026-11-22); the UT71E's power
    /// position has not run either.
    pub(crate) fn new_ut71cde() -> Self {
        Self::new(Model::Ut71Cde, Stability::Verified, 22)
    }

    pub(crate) fn new_vc920() -> Self {
        Self::new(Model::Vc920, Stability::Experimental, 23)
    }

    /// The manual table for reading `m`, decoded again from the payload:
    /// the coupling, alt and sign bits that pick the table are not in the
    /// reading's fields. With it, the range byte whose row the reading
    /// takes, or `None` where it takes the table's mode data only. `None`
    /// for a payload that is not a packet; a pair the parser does not know
    /// has no spec either.
    fn spec_table(&self, m: &Measurement) -> Option<(&'static ModeSpecs, Option<u8>)> {
        match self.model {
            Model::Ut803 => {
                let f = Ut803Fields::decode(&m.raw_payload).ok()?;
                ut803_mode_info(f.mode, f.range, f.alt())?;
                let table = specs_ut803::table(f.mode, f.range, f.alt(), f.coupling())?;
                Some((table, Some(f.range)))
            }
            Model::Ut804 => {
                let f = Ut804Fields::decode(&m.raw_payload).ok()?;
                ut804_mode_info(f.mode, f.range)?;
                let table = specs_ut804::table(f.mode, f.coupling(), f.duty())?;
                let row = specs_ut804::has_rows(f.coupling()).then_some(f.range);
                Some((table, row))
            }
            Model::Ut71A | Model::Ut71B | Model::Ut71Cde => {
                let f = Ut804Fields::decode(&m.raw_payload).ok()?;
                ut804_mode_info(f.mode, f.range)?;
                let tables = self.model.ut71_tables()?;
                let table = specs_ut71::table(tables, f.mode, f.coupling(), f.duty())?;
                let row = specs_ut71::has_rows(f.coupling(), f.count_mode()).then_some(f.range);
                Some((table, row))
            }
            Model::Vc920 => {
                let f = Ut804Fields::decode(&m.raw_payload).ok()?;
                ut804_mode_info(f.mode, f.range)?;
                let table = specs_vc920::table(f.mode, f.coupling(), f.duty())?;
                if !specs_vc920::has_rows(f.mode, f.coupling()) {
                    return Some((table, None));
                }
                // A range the table does not list takes its mode data only:
                // frequency starts at 4kHz.
                let Some(row) = table.row(f.range) else {
                    return Some((table, None));
                };
                let shown = f
                    .count_mode()
                    .and_then(|counts| specs_vc920::count_mode_spec(row, counts));
                Some((table, shown.map(|_| f.range)))
            }
        }
    }

    /// The manual row reading `m` takes, if any.
    fn spec_row(&self, m: &Measurement) -> Option<&'static RangeSpec> {
        let (table, range) = self.spec_table(m)?;
        table.row(range?)
    }
}

impl Protocol for Ut80xProtocol {
    fn delivery(&self) -> crate::protocol::Delivery {
        crate::protocol::Delivery::Streamed
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        // The CH9325 carries one meter byte per report, and a HID queue left
        // unread drops reports: #16's Windows captures kept the newest, and
        // Linux's hidraw keeps the oldest (`RESYNC_AFTER`). Old bytes left here
        // or in the queue could splice two packets into one that passes
        // `is_packet`, so both go together.
        self.rx_buf.clear();
        crate::protocol::framing::discard_queued(transport)
    }

    fn init(&mut self, transport: &dyn Transport) -> Result<()> {
        // The meter streams once its SEND or RS232 button is on (spec
        // §4.2); nothing is sent to it. [UNVERIFIED] whether the CH9325
        // transport's 0x5A trigger helps.
        match self.model {
            // The CH9325 transport starts at 2400 baud, the UT804's rate,
            // and a UT804 streams there (#16). The UT71 and VC9x0 vendor apps
            // set the same 2400 baud (docs/research/ut71/
            // reverse-engineered-protocol.md §1).
            Model::Ut804 | Model::Ut71A | Model::Ut71B | Model::Ut71Cde | Model::Vc920 => {
                debug!(
                    "ut80x: init ({}, the transport's 2400 baud)",
                    self.profile.id
                );
            }
            // The UT803 talks at 19200 (spec §1.2), which the transport's
            // start-up only reaches when nothing answers at 2400 — and the
            // bridge reports even while the meter is silent (spec §2.2).
            Model::Ut803 => {
                debug!("ut80x: init (UT803, setting the link to 19200 baud)");
                transport.set_baud(19200)?;
                std::thread::sleep(UT803_RATE_SETTLE);
            }
        }
        Ok(())
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        // `extract_packet` never fails, so the recovery mode is never used.
        let packet = framing::read_frame(
            &mut self.rx_buf,
            transport,
            extract_packet,
            |_| true,
            FrameErrorRecovery::Propagate,
            "ut80x",
        )?;
        self.parse_payload(&packet)
    }

    /// The parsers refuse anything that is not a whole packet, so a golden
    /// fixture can only pin what the stream would have delivered.
    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        match self.model {
            Model::Ut803 => parse_measurement_ut803(payload),
            Model::Ut804 | Model::Ut71A | Model::Ut71B | Model::Ut71Cde | Model::Vc920 => {
                parse_ut804_layout(self.model, payload)
            }
        }
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    fn spec_info(&self, m: &Measurement) -> Option<&'static SpecInfo> {
        let row = self.spec_row(m)?;
        match self.model {
            // Only the bands of the reading's own display (`specs_vc920`).
            Model::Vc920 => {
                let counts = Ut804Fields::decode(&m.raw_payload).ok()?.count_mode()?;
                specs_vc920::count_mode_spec(row, counts)
            }
            _ => Some(&row.spec),
        }
    }

    #[cfg(test)]
    fn spec_source(&self, m: &Measurement) -> Option<&'static SpecInfo> {
        self.spec_info(m)?;
        self.spec_row(m).map(|row| &row.spec)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn relabels_sheet_bands(&self) -> bool {
        self.model == Model::Vc920
    }

    fn mode_spec_info(&self, m: &Measurement) -> Option<&'static ModeSpecInfo> {
        self.spec_table(m).map(|(table, _)| &table.mode)
    }

    fn spec_sheet(&self) -> Vec<SpecSheetTable> {
        match self.model {
            Model::Ut803 => specs_ut803::ALL.iter().map(|t| t.sheet_table()).collect(),
            Model::Ut804 => specs_ut804::ALL.iter().map(|t| t.sheet_table()).collect(),
            Model::Ut71A | Model::Ut71B | Model::Ut71Cde => (self.model.ut71_tables().into_iter())
                .flat_map(|tables| tables.all)
                .map(|t| t.sheet_table())
                .collect(),
            Model::Vc920 => specs_vc920::ALL.iter().map(|t| t.sheet_table()).collect(),
        }
    }

    fn capture_steps(&self) -> Vec<CaptureStep> {
        capture::steps(self.model)
    }
}

/// Detection for the meters on this packet stream.
///
/// The meters stream 11-byte CR LF packets and take no commands past the
/// CH9325 transport's own init, so there is nothing to send
/// (`docs/research/ut803/reverse-engineered-protocol.md`). A UT71 or VC9x0
/// packet is the UT804's, so those meters are claimed as a UT804 and have to
/// be named for their own range labels
/// (`docs/research/ut71/reverse-engineered-protocol.md` §4).
pub(crate) static FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Ut80x,
    label: "ut80x stream",
    trigger: None,
    send_after: &[],
    checksummed: false,
    claims_info_links: false,
    recognise,
};

fn recognise(buf: &[u8], _probing: &Probing) -> Option<Evidence> {
    // A packet does not say which model sent it. The CH9325 starts at 2400
    // baud, where the UT804 is heard: the UT803 talks at 19200 (spec §1.2,
    // §5), so it is not detected and has to be named. The UT71 and VC9x0
    // send the UT804's packets at 2400 (ut71 spec §1, §2), so they are
    // claimed as a UT804, and have to be named too.
    extract_packet(buf).ok().flatten().map(|_| Evidence::Model {
        device: &devices::UT804,
        reported_name: None,
    })
}

/// Every unit a reading of this family can carry, for
/// [`crate::protocol::all_units`].
#[cfg(test)]
pub(crate) fn all_units(out: &mut crate::protocol::Units) {
    // A code off the tables reads with no unit, and duty is a percentage.
    out.extend(["", "%"]);
    for mode in 0..=u8::MAX {
        for range in 0..=u8::MAX {
            if let Some((_, unit, ..)) = ut804_mode_info(mode, range) {
                out.insert(unit);
            }
            for alt in [false, true] {
                if let Some((_, unit, _)) = ut803_mode_info(mode, range, alt) {
                    out.insert(unit);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::test_support::{assert_flag_bits, assert_flag_cases, snapshot};
    use crate::transport::mock::MockTransport;

    // Real packets from a UT804 on its bundled CH9325 cable at 2400 baud
    // (issue #16), all on DC V range 1 with AUTO on.

    /// Open leads: digits 00000, range 1, mode 1, coupling 0, status 1.
    const ISSUE16_OPEN_LEADS: [u8; 11] = [
        0xB0, 0xB0, 0xB0, 0xB0, 0xB0, 0x31, 0x31, 0xB0, 0x31, 0x0D, 0x8A,
    ];
    /// Digits 00013 with status 5 (sign and AUTO).
    const ISSUE16_MINUS_0_0013: [u8; 11] = [
        0xB0, 0xB0, 0xB0, 0x31, 0xB3, 0x31, 0x31, 0xB0, 0xB5, 0x0D, 0x8A,
    ];
    /// Digits 00000 with the sign bit set.
    const ISSUE16_SIGNED_ZERO: [u8; 11] = [
        0xB0, 0xB0, 0xB0, 0xB0, 0xB0, 0x31, 0x31, 0xB0, 0xB5, 0x0D, 0x8A,
    ];
    /// Digits 00008 with status 5.
    const ISSUE16_MINUS_0_0008: [u8; 11] = [
        0xB0, 0xB0, 0xB0, 0xB0, 0x38, 0x31, 0x31, 0xB0, 0xB5, 0x0D, 0x8A,
    ];

    /// A packet as the UT804 sends it: each data nibble as `0x30 | n`, bit 7
    /// set for odd parity, then CR LF as `0D 8A`.
    fn wire(data: [u8; 9]) -> Vec<u8> {
        let mut packet: Vec<u8> = data
            .iter()
            .map(|&n| {
                let byte = 0x30 | n;
                if byte.count_ones() % 2 == 0 {
                    byte | 0x80
                } else {
                    byte
                }
            })
            .collect();
        packet.extend_from_slice(&[0x0D, 0x8A]);
        packet
    }

    /// Reports as the CH9325 delivers them: one byte each.
    fn one_byte_per_report(bytes: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
        bytes.iter().map(|&b| vec![b])
    }

    /// Random nibbles in packets every byte of which is well formed, so
    /// each reaches the parser, on every model: no panic parsing, nor
    /// looking up the reading's spec.
    #[test]
    fn well_formed_random_packets_never_panic() {
        let mut seed = 0x2127_599B_F432_5C37;
        for proto in [
            Ut80xProtocol::new_ut803(),
            Ut80xProtocol::new_ut804(),
            Ut80xProtocol::new_ut71a(),
            Ut80xProtocol::new_ut71b(),
            Ut80xProtocol::new_ut71cde(),
            Ut80xProtocol::new_vc920(),
        ] {
            for _ in 0..5_000 {
                let nibbles = std::array::from_fn(|_| {
                    (crate::protocol::test_support::pseudo_random(&mut seed) & 0x0F) as u8
                });
                let p = wire(nibbles);
                let (m, _) = crate::protocol::capture_reports(|| proto.parse_payload(&p));
                if let Ok(m) = m {
                    proto.spec_info(&m);
                    proto.mode_spec_info(&m);
                }
            }
        }
    }

    #[test]
    fn wire_builds_the_bytes_the_meter_sends() {
        assert_eq!(wire([0, 0, 0, 0, 0, 1, 1, 0, 1]), ISSUE16_OPEN_LEADS);
        assert_eq!(wire([0, 0, 0, 1, 3, 1, 1, 0, 5]), ISSUE16_MINUS_0_0013);
        assert_eq!(wire([0, 0, 0, 0, 8, 1, 1, 0, 5]), ISSUE16_MINUS_0_0008);
    }

    /// After a pause the next packet is a new one, and a replay reads a
    /// packet the way the stream did: old bytes kept could splice two
    /// packets into one.
    #[test]
    fn a_discard_drops_held_and_queued_packets() {
        let x = ISSUE16_OPEN_LEADS.to_vec();
        let read = crate::protocol::test_support::assert_driver_contract(
            &mut Ut80xProtocol::new_ut804(),
            vec![x.repeat(2)],
            one_byte_per_report(&x).collect(),
            one_byte_per_report(&ISSUE16_MINUS_0_0013).collect(),
        );
        assert_eq!(read.raw_payload, ISSUE16_MINUS_0_0013);
    }

    // --- Packet extraction ---

    /// Arbitrary bytes: no panic, and each packet returned is a whole
    /// packet, the bytes ending where it says.
    #[test]
    fn arbitrary_bytes_never_panic() {
        crate::protocol::test_support::assert_extractor_survives(
            0xD6E8_FEB8_6659_FD93,
            &ISSUE16_OPEN_LEADS,
            40,
            |b| {
                let found = extract_packet(b);
                if let Ok(Some((packet, consumed))) = &found {
                    assert!(b[..*consumed].ends_with(packet), "{b:02X?}");
                    assert!(is_packet(packet), "{b:02X?}");
                }
                found
            },
        );
    }

    #[test]
    fn a_whole_packet_comes_back_as_received() {
        let (packet, consumed) = extract_packet(&ISSUE16_OPEN_LEADS).unwrap().unwrap();
        assert_eq!(packet, ISSUE16_OPEN_LEADS);
        assert_eq!(consumed, PACKET_LEN);
        // The start of the next packet stays for the next read.
        let mut buf = ISSUE16_OPEN_LEADS.to_vec();
        buf.extend_from_slice(&ISSUE16_MINUS_0_0013[..4]);
        let (packet, consumed) = extract_packet(&buf).unwrap().unwrap();
        assert_eq!(packet, ISSUE16_OPEN_LEADS);
        assert_eq!(consumed, PACKET_LEN);
    }

    /// Joining the stream mid-packet: the tail is not a packet, because the
    /// CR and LF sit where data bytes should be.
    #[test]
    fn a_partial_first_packet_is_skipped() {
        let mut buf = ISSUE16_OPEN_LEADS[4..].to_vec();
        buf.extend_from_slice(&ISSUE16_MINUS_0_0013);
        let (packet, consumed) = extract_packet(&buf).unwrap().unwrap();
        assert_eq!(packet, ISSUE16_MINUS_0_0013);
        assert_eq!(consumed, buf.len());
    }

    /// A packet that lost a data byte: the 11 bytes ending at its LF start
    /// at the previous packet's LF, which is not a data byte.
    #[test]
    fn a_packet_that_lost_a_byte_is_skipped() {
        let mut short = ISSUE16_MINUS_0_0013.to_vec();
        short.remove(4);
        let mut buf = vec![0x0D, 0x8A];
        buf.extend_from_slice(&short);
        assert_eq!(extract_packet(&buf).unwrap(), None);

        buf.extend_from_slice(&ISSUE16_MINUS_0_0008);
        let (packet, consumed) = extract_packet(&buf).unwrap().unwrap();
        assert_eq!(packet, ISSUE16_MINUS_0_0008);
        assert_eq!(consumed, buf.len());
    }

    #[test]
    fn a_packet_is_not_whole_until_its_lf_arrives() {
        assert_eq!(extract_packet(&ISSUE16_OPEN_LEADS[..10]).unwrap(), None);
        assert_eq!(extract_packet(&[]).unwrap(), None);
    }

    /// The parity bit is masked, not checked: a parity-stripped stream and a
    /// CR with bit 7 set are packets too, and read the same.
    #[test]
    fn bit_7_is_ignored() {
        let stripped: Vec<u8> = ISSUE16_MINUS_0_0013.iter().map(|b| b & 0x7F).collect();
        let mut cr_high = ISSUE16_MINUS_0_0013;
        cr_high[9] = 0x8D;
        for packet in [stripped.as_slice(), &cr_high] {
            let (found, _) = extract_packet(packet).unwrap().unwrap();
            assert_eq!(found, packet);
            let m = parse_measurement_ut804(packet).unwrap();
            assert_eq!(m.display_raw.as_deref(), Some("-0.0013"));
        }
    }

    #[test]
    fn a_data_byte_outside_0x30_to_0x3f_breaks_the_packet() {
        for bad in [0x00, 0x2F, 0x40, 0xC0, 0x70, 0xF5] {
            let mut packet = ISSUE16_OPEN_LEADS;
            packet[3] = bad;
            assert_eq!(extract_packet(&packet).unwrap(), None, "{bad:#04x}");
        }
    }

    /// `parse_payload` feeds golden fixtures straight to the parsers, which
    /// take nothing but a whole packet.
    #[test]
    fn parse_payload_refuses_what_is_not_a_packet() {
        let fs9721_frame: Vec<u8> = (1..=14u8).map(|i| i << 4).collect();
        let mut no_lf = ISSUE16_OPEN_LEADS;
        no_lf[10] = 0xB0;
        let not_packets: [&[u8]; 4] =
            [&[0u8; 12], &fs9721_frame, &no_lf, &ISSUE16_OPEN_LEADS[..10]];
        for proto in [
            Box::new(Ut80xProtocol::new_ut803()) as Box<dyn Protocol>,
            Box::new(Ut80xProtocol::new_ut804()),
            Box::new(Ut80xProtocol::new_ut71a()),
            Box::new(Ut80xProtocol::new_ut71b()),
            Box::new(Ut80xProtocol::new_ut71cde()),
            Box::new(Ut80xProtocol::new_vc920()),
        ] {
            let name = proto.profile().id;
            for bytes in not_packets {
                assert!(proto.parse_payload(bytes).is_err(), "{name}: {bytes:02X?}");
            }
            assert!(proto.parse_payload(&ISSUE16_OPEN_LEADS).is_ok(), "{name}");
        }
    }

    /// Issue #16's cable delivers one byte per report and empty reports
    /// between packets; a read that joins mid-packet waits for the next
    /// whole one and keeps its wire bytes as the payload.
    #[test]
    fn request_measurement_reads_a_packet_a_byte_at_a_time() {
        let reports: Vec<Vec<u8>> = one_byte_per_report(&ISSUE16_OPEN_LEADS[6..])
            .chain(std::iter::repeat_n(Vec::new(), 50))
            .chain(one_byte_per_report(&ISSUE16_MINUS_0_0013))
            .chain(std::iter::repeat_n(Vec::new(), 50))
            .chain(one_byte_per_report(&ISSUE16_MINUS_0_0008))
            .collect();
        let mock = MockTransport::new(reports);
        let mut proto = Ut80xProtocol::new_ut804();

        let m = proto.request_measurement(&mock).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("-0.0013"));
        assert_eq!(m.raw_payload, ISSUE16_MINUS_0_0013);
        let m = proto.request_measurement(&mock).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("-0.0008"));
        assert!(matches!(
            proto.request_measurement(&mock),
            Err(Error::Timeout)
        ));
    }

    /// The UT803 talks at 19200, which the CH9325's start-up at 2400 never
    /// leaves while the bridge keeps reporting; the UT804, the UT71 and the
    /// VC9x0 stay at 2400, their start-up untouched.
    #[test]
    fn only_the_ut803_init_changes_the_bridge_rate() {
        let mock = MockTransport::new(Vec::new());
        for mut proto in [
            Ut80xProtocol::new_ut804(),
            Ut80xProtocol::new_ut71a(),
            Ut80xProtocol::new_ut71b(),
            Ut80xProtocol::new_ut71cde(),
            Ut80xProtocol::new_vc920(),
        ] {
            proto.init(&mock).unwrap();
            let name = proto.profile().id;
            assert!(mock.bauds.borrow().is_empty(), "{name}");
            assert!(mock.written.borrow().is_empty(), "{name}");
        }

        Ut80xProtocol::new_ut803().init(&mock).unwrap();
        assert_eq!(*mock.bauds.borrow(), [19200]);
        assert!(mock.written.borrow().is_empty());
    }

    /// Each current step asks for its own model's label: the UT803 names its
    /// current modes by unit alone, the UT804 by coupling and unit. That a
    /// label is one the parser builds at all is checked for every device by
    /// `every_mode_a_step_waits_for_is_one_its_device_shows`.
    #[test]
    fn each_model_is_asked_for_the_labels_its_parser_reports() {
        let expected = |proto: &dyn Protocol, id: &str| -> Option<&'static str> {
            proto
                .capture_steps()
                .into_iter()
                .find(|s| s.id == id)
                .expect("the step list has the step")
                .expect
                .and_then(|e| e.mode)
        };

        let ut803 = Ut80xProtocol::new_ut803();
        assert_eq!(expected(&ut803, "dcua"), Some("µA"));
        assert_eq!(expected(&ut803, "acma"), Some("mA"));
        assert_eq!(expected(&ut803, "dca"), Some("A"));

        let ut804 = Ut80xProtocol::new_ut804();
        assert_eq!(expected(&ut804, "dcua"), Some("DC µA"));
        assert_eq!(expected(&ut804, "duty"), Some("Duty %"));
        assert_eq!(expected(&ut804, "acdcv"), Some("AC+DC V"));
    }

    /// The UT804 has no AC mV or hFE position (its manual's Table 2-1), and
    /// the reporter walking it in #16 found none: its list asks for neither,
    /// and adds RANGE, MAX MIN and REL before HOLD. The UT803's manual has no
    /// duty, tachometer or 4-20 mA position, and no REL key.
    #[test]
    fn each_model_is_asked_only_for_what_it_has() {
        let ids = |proto: Ut80xProtocol| -> Vec<&'static str> {
            proto.capture_steps().iter().map(|s| s.id).collect()
        };

        // No acmv or hfe, and RANGE, MAX MIN and REL before HOLD.
        assert_eq!(
            ids(Ut80xProtocol::new_ut804()),
            [
                "dcv",
                "dcv_short",
                "dcv_negative",
                "acv",
                "acdcv",
                "dcmv",
                "ohm",
                "ohm_ol",
                "ohm_body",
                "ohm_short",
                "cap",
                "hz",
                "duty",
                "diode",
                "cont",
                "temp",
                "dcua",
                "acua",
                "acdcua",
                "dcma",
                "acma",
                "acdcma",
                "dca",
                "aca",
                "acdca",
                "ma_percent",
                "manual_range",
                "max_min",
                "rel",
                "hold",
            ]
        );

        // Button sequences capture on Enter alone (#16: REL captured the
        // state MAX MIN's clean-up left). Everything else still captures on
        // its own.
        let waits = |proto: Ut80xProtocol| -> Vec<&'static str> {
            let steps = proto.capture_steps();
            steps
                .iter()
                .filter(|s| s.wait_for_enter)
                .map(|s| s.id)
                .collect()
        };
        assert_eq!(
            waits(Ut80xProtocol::new_ut804()),
            ["manual_range", "max_min", "rel", "hold"]
        );
        assert_eq!(
            waits(Ut80xProtocol::new_ut803()),
            ["cont_resistor", "manual_range", "max_min", "hold"]
        );

        // #16's UT804 ran every step but AC+DC current, added after; no
        // UT803 has been run.
        let unverified = |proto: Ut80xProtocol| -> Vec<&'static str> {
            let steps = proto.capture_steps();
            steps.iter().filter(|s| !s.verified).map(|s| s.id).collect()
        };
        assert_eq!(
            unverified(Ut80xProtocol::new_ut804()),
            ["acdcua", "acdcma", "acdca"]
        );
        assert_eq!(
            unverified(Ut80xProtocol::new_ut803()),
            ids(Ut80xProtocol::new_ut803())
        );

        // No duty, 4-20 mA % or REL.
        assert_eq!(
            ids(Ut80xProtocol::new_ut803()),
            [
                "dcv",
                "dcv_short",
                "dcv_negative",
                "acv",
                "acdcv",
                "dcmv",
                "acmv",
                "ohm",
                "ohm_ol",
                "ohm_body",
                "ohm_short",
                "cap",
                "hz",
                "diode",
                "cont",
                "cont_resistor",
                "temp",
                "dcua",
                "acua",
                "dcma",
                "acma",
                "dca",
                "aca",
                "hfe",
                "manual_range",
                "max_min",
                "hold",
            ]
        );
    }

    // --- UT71 and VC9x0 --------------------------------------------------

    /// The UT804-layout models that are not the UT804.
    const HANDHELDS: [Model; 4] = [Model::Ut71A, Model::Ut71B, Model::Ut71Cde, Model::Vc920];

    /// The handhelds' protocols, in [`HANDHELDS`] order.
    fn handheld_protocols() -> [Ut80xProtocol; 4] {
        [
            Ut80xProtocol::new_ut71a(),
            Ut80xProtocol::new_ut71b(),
            Ut80xProtocol::new_ut71cde(),
            Ut80xProtocol::new_vc920(),
        ]
    }

    /// The UT71 and VC9x0 walk their own dials: the gate, the UT804's list
    /// reworded for their blue and yellow buttons, W and °F, and a step back
    /// to AUTO after MAX MIN, which works on a manual range only. Issue
    /// #22's UT71D confirmed all but six UT71C/D/E steps; no UT71A/B or
    /// VC9x0 has run.
    #[test]
    fn the_handhelds_walk_their_own_list() {
        let expected = [
            "dcv",
            "dcv_short",
            "dcv_negative",
            "acv",
            "acdcv",
            "dcmv",
            "hz",
            "duty",
            "ohm",
            "ohm_ol",
            "ohm_body",
            "ohm_short",
            "cont",
            "diode",
            "power",
            "cap",
            "temp",
            "temp_f",
            "dcua",
            "acua",
            "acdcua",
            "dcma",
            "acma",
            "acdcma",
            "ma_percent",
            "dca",
            "aca",
            "acdca",
            "manual_range",
            "max_min",
            "auto_range",
            "rel",
            "hold",
            "fast_mode",
        ];
        for proto in handheld_protocols() {
            let name = proto.profile().id;
            let steps = proto.capture_steps();
            let ids: Vec<&str> = steps.iter().map(|s| s.id).collect();
            assert_eq!(ids, expected, "{name}");
            let open: Vec<&str> = steps.iter().filter(|s| !s.verified).map(|s| s.id).collect();
            if name == "ut71cde" {
                assert_eq!(open, ["power", "acdcua", "acdcma", "acdca"], "{name}");
            } else {
                assert_eq!(open, expected, "{name}");
            }
            let waits: Vec<&str> = steps
                .iter()
                .filter(|s| s.wait_for_enter)
                .map(|s| s.id)
                .collect();
            assert_eq!(
                waits,
                [
                    "manual_range",
                    "max_min",
                    "auto_range",
                    "rel",
                    "hold",
                    "fast_mode"
                ],
                "{name}"
            );
            // EXIT turns SEND off (UT71 manual Table 2-2).
            for step in steps.iter().filter(|s| s.instruction.contains("EXIT")) {
                assert!(
                    step.instruction.contains("turn SEND on again"),
                    "{name} {}: {:?}",
                    step.id,
                    step.instruction
                );
            }
        }
    }

    /// The handhelds send the UT804's packets, which their vendor apps read
    /// with the UT804 app's parser (ut71 spec §2, §3): every reading the
    /// UT804 accepts reads the same on them, range label aside. The UT71C/D/E
    /// keeps the UT804's labels and the VC9x0 all but AC V's top one; the
    /// UT71A/B's have a test of their own.
    #[test]
    fn the_handhelds_read_every_ut804_reading_the_same() {
        for (p, ut804) in ut804_accepted_readings() {
            let f = Ut804Fields::decode(&p).unwrap();
            for model in HANDHELDS {
                let (m, reports) =
                    crate::protocol::capture_reports(|| parse_ut804_layout(model, &p));
                let m = m.unwrap();
                assert!(reports.is_empty(), "{model:?} {p:02X?}: {reports:?}");
                assert_eq!(m.raw_payload, ut804.raw_payload);
                let label = match model {
                    Model::Vc920 if (f.mode, f.range) == (0x2, 4) => Some("750V"),
                    Model::Ut71Cde | Model::Vc920 => Some(ut804.range_label.as_ref()),
                    Model::Ut71A | Model::Ut71B | Model::Ut803 | Model::Ut804 => None,
                };
                if let Some(label) = label {
                    assert_eq!(m.range_label, label, "{model:?} {p:02X?}");
                }
                let relabelled = Measurement {
                    range_label: ut804.range_label.clone(),
                    ..m
                };
                assert_eq!(
                    snapshot(&relabelled),
                    snapshot(&ut804),
                    "{model:?} {p:02X?}"
                );
            }
        }
    }

    /// The UT71A/B counts to 20000 on the UT804's codes and decimal points
    /// (ut71 spec §3.5): each label is half the UT804's full scale, apart
    /// from the 1000V and 10A tops, and continuity and diode, which neither
    /// the A/B vendor app nor the UT71 manual gives a range.
    #[test]
    fn ut71ab_range_labels_are_half_the_ut804s() {
        for model in [Model::Ut71A, Model::Ut71B] {
            for (p, ut804) in ut804_accepted_readings() {
                let f = Ut804Fields::decode(&p).unwrap();
                let ab = parse_ut804_layout(model, &p).unwrap();
                let label = ab.range_label.as_ref();
                let context = format!(
                    "{model:?} {} {p:02X?}: {label:?} for {:?}",
                    ut804.mode, ut804.range_label
                );
                match (f.mode, f.range) {
                    _ if ut804.range_label.is_empty() => {
                        assert_eq!(label, "", "{context}")
                    }
                    (0xA | 0xB, _) => assert_eq!(label, "", "{context}"),
                    (0x1 | 0x2, 4) | (0x9, _) => {
                        assert_eq!(label, ut804.range_label, "{context}")
                    }
                    _ => {
                        let (full, unit) = si_quantity(&ut804.range_label).unwrap();
                        let (half, ab_unit) = si_quantity(label).expect(&context);
                        assert_eq!(ab_unit, unit, "{context}");
                        assert!((half - full / 2.0).abs() <= 1e-9 * full, "{context}");
                    }
                }
            }
            // As the A/B app's chart and the manual's A/B tables give them.
            for (mode, range, acdc, label) in [
                (0x1, 1, 2, "2V"),
                (0x2, 4, 1, "1000V"),
                (0x3, 0, 0, "200mV"),
                (0x4, 1, 0, "200Ω"),
                (0x4, 6, 0, "20MΩ"),
                (0x5, 1, 0, "20nF"),
                (0x5, 7, 0, "20mF"),
                (0x7, 1, 0, "2000µA"),
                (0x8, 0, 1, "20mA"),
                (0x9, 0, 0, "10A"),
                (0xC, 0, 0, "20Hz"),
                (0xC, 7, 0, "200MHz"),
                (0xA, 0, 0, ""),
                (0xB, 0, 0, ""),
                (0x6, 0, 0, ""),
                (0xE, 0, 0, ""),
                (0xF, 0, 0, ""),
            ] {
                let p = ut804_payload(&[0, 1, 2, 3, 0xA], range, mode, acdc, 0x0);
                let m = parse_ut804_layout(model, &p).unwrap();
                assert_eq!(
                    m.range_label, label,
                    "{model:?} mode {mode:#x} range {range}"
                );
            }
        }
    }

    /// The Voltcraft manuals stop AC V at 750V; DC V, and every UT71's AC V,
    /// stop at 1000V (ut71 spec §3.5).
    #[test]
    fn only_the_vc920s_ac_v_tops_out_at_750v() {
        let label = |model, range, mode, acdc| {
            let p = ut804_payload(&[0, 2, 3, 0, 0], range, mode, acdc, 0x0);
            parse_ut804_layout(model, &p).unwrap().range_label
        };
        assert_eq!(label(Model::Vc920, 4, 0x2, 1), "750V");
        assert_eq!(label(Model::Vc920, 4, 0x2, 3), "750V");
        assert_eq!(label(Model::Vc920, 3, 0x2, 1), "400V");
        assert_eq!(label(Model::Vc920, 4, 0x1, 2), "1000V");
        for model in [Model::Ut71A, Model::Ut71B, Model::Ut71Cde] {
            assert_eq!(label(model, 4, 0x2, 1), "1000V", "{model:?}");
        }
    }

    /// Function code E is the UT71E's and VC940's power position, in watts
    /// with the point after digit 4 (ut71 spec §3.2), and reads without a
    /// report on every UT804-layout model. Function 0 has no position in any
    /// of their manuals (§3.2, §6), so it is still reported, under each
    /// model's own id.
    #[test]
    fn code_e_is_power_and_code_0_is_still_reported() {
        let power = ut804_payload(&[0, 1, 2, 3, 4], 0, 0xE, 0, 0x0);
        let code_0 = ut804_payload(&[1, 2, 3, 4, 0xA], 0, 0x0, 0, 0x0);
        for proto in [
            Ut80xProtocol::new_ut804(),
            Ut80xProtocol::new_ut71a(),
            Ut80xProtocol::new_ut71b(),
            Ut80xProtocol::new_ut71cde(),
            Ut80xProtocol::new_vc920(),
        ] {
            let id = proto.model.report_id();
            let (m, reports) = crate::protocol::capture_reports(|| proto.parse_payload(&power));
            let m = m.unwrap();
            assert_eq!(
                (m.mode.as_ref(), m.unit.as_ref(), m.display_raw.as_deref()),
                ("Power", "W", Some("0123.4")),
                "{id}"
            );
            assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 123.4).abs() < 1e-9));
            assert!(reports.is_empty(), "{id}: {reports:?}");

            let (m, reports) = crate::protocol::capture_reports(|| proto.parse_payload(&code_0));
            assert_eq!(m.unwrap().mode, "Unknown(0x00)", "{id}");
            assert_eq!(
                reports,
                [format!(
                    "{id}: unrecognised mode/range pair: nibbles 1234A0000"
                )]
            );
        }
    }

    /// A report's hint reruns `--device <id>`, so each model reports under
    /// its own registry id: a VC920 owner is not sent to the UT804's parser.
    #[test]
    fn each_model_reports_under_its_registry_id() {
        use crate::protocol::registry;
        // A digit nibble past 0xA among either layout's digits, on a UT804
        // mode that is not a UT803 overload.
        let p = wire([1, 0xF, 0xF, 0, 0xA, 1, 8, 2, 0]);
        let devices: Vec<_> = registry::DEVICES
            .iter()
            .filter(|d| d.family == DeviceFamily::Ut80x)
            .collect();
        assert_eq!(devices.len(), 6);
        for device in devices {
            let proto = (device.new_protocol)();
            let (_, reports) = crate::protocol::capture_reports(|| proto.parse_payload(&p));
            let prefix = format!("{}: ", device.id);
            assert!(
                !reports.is_empty() && reports.iter().all(|r| r.starts_with(&prefix)),
                "{}: {reports:?}",
                device.id
            );
        }
        let (_, reports) =
            crate::protocol::capture_reports(|| Ut80xProtocol::new_vc920().parse_payload(&p));
        assert_eq!(
            reports,
            ["vc920: unrecognised digit nibble: nibbles 1FF0A1820"]
        );
    }

    /// Build a UT804 packet.
    /// digits = MSD-first positions 1-5; then range, mode, acdc, status at
    /// positions 6-9.
    fn ut804_payload(digits: &[u8; 5], range: u8, mode: u8, acdc: u8, status: u8) -> Vec<u8> {
        wire([
            digits[0], digits[1], digits[2], digits[3], digits[4], range, mode, acdc, status,
        ])
    }

    /// Continuity's digit 4 is tenths of an ohm (spec §3.4).
    #[test]
    fn ut803_continuity_reads_in_tenths_of_an_ohm() {
        let p = ut803_payload(&[0, 0, 5, 0], 0, 0x5, 0x0, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!((m.mode.as_ref(), m.unit.as_ref()), ("Continuity", "Ω"));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 5.0).abs() < 1e-9));
    }

    /// Build a UT803 packet.
    /// Position k is byte k-1: range at position 2 (byte 1), digits =
    /// MSD-first positions 3-6 (bytes 2-5), mode at 7 (byte 6), nib8/nib9/
    /// nib10 at positions 8/9/10 (bytes 7-9).
    fn ut803_payload(
        digits: &[u8; 4],
        range: u8,
        mode: u8,
        nib8: u8,
        nib9: u8,
        nib10: u8,
    ) -> Vec<u8> {
        wire([
            range, digits[0], digits[1], digits[2], digits[3], mode, nib8, nib9, nib10,
        ])
    }

    // --- UT804 ---

    #[test]
    fn ut804_dcv_range1() {
        // DC V range 1: 3.999 full scale → decimal after digit 1.
        let p = ut804_payload(&[3, 9, 9, 9, 0xA], 1, 0x1, 2, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.unit, "V");
        assert!(m.flags.dc);
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 3.999).abs() < 1e-9));
        assert_eq!(m.display_raw.as_deref(), Some("3.999"));
    }

    #[test]
    fn ut804_negative_sign_nibble9_bit2() {
        // Status nibble bit 2 = negative sign (NOT hold).
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, 0x4);
        let m = parse_measurement_ut804(&p).unwrap();
        assert!(!m.flags.hold);
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - (-12.34)).abs() < 1e-9));
        assert_eq!(m.display_raw.as_deref(), Some("-12.34"));
    }

    /// Status bits 0-2 alone against the whole flag set: bit 0 is AUTO, bit 1
    /// MAN (which a UT804 sends after RANGE) and bit 2 the sign set none. DC V,
    /// so `dc` is on throughout.
    #[test]
    fn ut804_each_status_bit_sets_its_own_flag() {
        use crate::flags::Flag::*;
        use crate::protocol::test_support::FlagBits;
        let dc = StatusFlags {
            dc: true,
            ..Default::default()
        };
        let table: FlagBits = &[(0x1, &[AutoRange])];
        assert_flag_bits(0x7, dc, table, |bit| {
            let p = ut804_payload(&[1, 0, 0, 0, 0xA], 1, 0x1, 2, bit as u8);
            parse_measurement_ut804(&p).unwrap().flags
        });
    }

    #[test]
    fn ut804_auto_flag() {
        // Sign bit set alongside: AUTO still derived after stripping.
        let p = ut804_payload(&[1, 0, 0, 0, 0xA], 1, 0x1, 2, 0x5);
        let m = parse_measurement_ut804(&p).unwrap();
        assert!(m.flags.auto_range);
        assert!(matches!(m.value, MeasuredValue::Normal(v) if v < 0.0));
    }

    #[test]
    fn ut804_overload_nibble1() {
        // Digit 1 = 0xA and digit 2 = 0xA → overload.
        let p = ut804_payload(&[0xA, 0xA, 0xE, 0, 0], 1, 0x4, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload));

        // Negative overload via status bit 2.
        let p = ut804_payload(&[0xA, 0xA, 0xE, 0, 0], 1, 0x1, 2, 0x4);
        let m = parse_measurement_ut804(&p).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload));
        assert_eq!(m.display_raw.as_deref(), Some("-0L"));
    }

    #[test]
    fn ut804_resistance_kilo_range() {
        // Ω range 2 = 39.99 kΩ? No: range 2 → kΩ with point after digit 1
        // (3.999 kΩ style).
        let p = ut804_payload(&[3, 9, 9, 9, 0xA], 2, 0x4, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "Ω");
        assert_eq!(m.unit, "kΩ");
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 3.999).abs() < 1e-9));
    }

    #[test]
    fn ut804_frequency_and_duty() {
        // Mode 0xC range 2 = kHz, point after digit 1.
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0xC, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "Frequency");
        assert_eq!(m.unit, "kHz");
        // Sign bit in frequency mode = duty-cycle display, not negative.
        let p = ut804_payload(&[5, 0, 0, 0, 0xA], 2, 0xC, 0, 0x4);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "Duty %");
        assert_eq!(m.unit, "%");
        assert!(matches!(m.value, MeasuredValue::Normal(v) if v > 0.0));
    }

    #[test]
    fn ut804_temperature_modes() {
        let p = ut804_payload(&[0, 0, 2, 5, 0xA], 0, 0x6, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "Temperature");
        assert_eq!(m.unit, "°C");
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 25.0).abs() < 1e-9));
        let p = ut804_payload(&[0, 0, 7, 7, 0xA], 0, 0xD, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.unit, "°F");
    }

    #[test]
    fn ut804_acv_label_from_acdc_nibble() {
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x2, 1, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "AC V");
        assert!(!m.flags.dc);
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x2, 3, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "AC+DC V");
    }

    #[test]
    fn ut804_current_modes() {
        // Mode 7 = µA (not Hz as the old table claimed).
        let p = ut804_payload(&[3, 9, 9, 9, 0xA], 0, 0x7, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "DC µA");
        assert_eq!(m.unit, "µA");
        // 400 µA reads 399.99 (spec §3.7); digit 5 is blank here.
        assert_eq!(m.display_raw.as_deref(), Some("399.9"));
        // Mode 8 = mA; 40 mA reads 39.999.
        let p = ut804_payload(&[3, 9, 9, 9, 9], 0, 0x8, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "DC mA");
        assert_eq!(m.unit, "mA");
        assert_eq!(m.display_raw.as_deref(), Some("39.999"));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 39.999).abs() < 1e-9));
        // Mode 9 = A.
        let p = ut804_payload(&[1, 0, 0, 0, 0xA], 0, 0x9, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(m.mode, "DC A");
        assert_eq!(m.unit, "A");
    }

    /// The labels are the manual's full ranges: the top volts range is 1000V
    /// on AC and AC+DC too, AC mA has DC mA's ranges, and temperature, duty
    /// and the 4-20 mA % have none.
    #[test]
    fn ut804_range_labels_follow_the_manual() {
        for (range, mode, acdc, status, label) in [
            (4, 0x1, 0, 0x0, "1000V"),
            (4, 0x1, 2, 0x0, "1000V"),
            (4, 0x2, 1, 0x0, "1000V"),
            (4, 0x2, 3, 0x0, "1000V"),
            (0, 0x8, 1, 0x1, "40mA"),
            (1, 0x8, 1, 0x1, "400mA"),
            (0, 0xA, 0, 0x0, "400Ω"),
            (0, 0xB, 0, 0x0, "4V"),
            (7, 0xC, 0, 0x1, "400MHz"),
            (0, 0x6, 0, 0x0, ""),
            (0, 0xC, 0, 0x5, ""),
            (0, 0xF, 0, 0x0, ""),
        ] {
            let p = ut804_payload(&[0, 1, 2, 3, 0xA], range, mode, acdc, status);
            let m = parse_measurement_ut804(&p).unwrap();
            assert_eq!(m.range_label, label, "mode {mode:#x} range {range}");
        }
    }

    /// AC V with coupling 0, which no meter has sent and the vendor gives no
    /// label, is not named DC V.
    #[test]
    fn ut804_ac_v_without_coupling_is_reported() {
        let p = ut804_payload(&[1, 2, 3, 4, 5], 1, 0x2, 0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        let m = m.unwrap();
        assert_eq!(m.mode, "V");
        assert!(!m.flags.dc);
        assert_eq!(
            reports,
            ["ut804: unrecognised ac/dc nibble: nibbles 123451200"]
        );
    }

    #[test]
    fn ut804_digit_4_b_is_no_zero() {
        for digits in [[0, 0, 0, 0xB, 0], [1, 2, 3, 0xB, 0]] {
            let p = ut804_payload(&digits, 1, 0x1, 2, 0x0);
            let (m, reports) =
                crate::protocol::capture_reports(|| parse_measurement_ut804(&p).unwrap());
            assert!(
                matches!(m.value, MeasuredValue::NoReading(_)),
                "{:?}",
                m.value
            );
            assert_eq!(reports.len(), 1, "{reports:?}");
        }
    }

    #[test]
    fn ut804_packet_without_cr_rejected() {
        let mut p = ut804_payload(&[1, 2, 3, 4, 0xA], 1, 0x1, 2, 0x0);
        p[9] = 0x0;
        assert!(parse_measurement_ut804(&p).is_err());
    }

    #[test]
    fn ut804_five_digit_reading() {
        // All five digits present (no blank): the 40000-count display.
        let p = ut804_payload(&[1, 2, 3, 4, 5], 2, 0x1, 2, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 12.345).abs() < 1e-9));
    }

    /// Issue #16, open leads: an AUTO DC V reading of zero.
    #[test]
    fn ut804_snapshot_issue16_open_leads() {
        let m = parse_measurement_ut804(&ISSUE16_OPEN_LEADS).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x01
value=Normal(0.0)
unit=V
range_label=4V
display_raw=Some("0.0000")
flags=auto_range,dc
aux=0
raw_payload=11"#
        );
    }

    /// Issue #16: the status nibble's sign bit alongside AUTO.
    #[test]
    fn ut804_snapshot_issue16_negative() {
        let m = parse_measurement_ut804(&ISSUE16_MINUS_0_0013).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x01
value=Normal(-0.0013)
unit=V
range_label=4V
display_raw=Some("-0.0013")
flags=auto_range,dc
aux=0
raw_payload=11"#
        );
    }

    /// Issue #16: zero digits with the sign bit, which the LCD shows with
    /// the minus (spec §3.2).
    #[test]
    fn ut804_snapshot_issue16_signed_zero() {
        let m = parse_measurement_ut804(&ISSUE16_SIGNED_ZERO).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x01
value=Normal(-0.0)
unit=V
range_label=4V
display_raw=Some("-0.0000")
flags=auto_range,dc
aux=0
raw_payload=11"#
        );
    }

    #[test]
    fn ut804_issue16_last_digit() {
        let m = parse_measurement_ut804(&ISSUE16_MINUS_0_0008).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("-0.0008"));
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - (-0.0008)).abs() < 1e-12));
        assert!(m.flags.auto_range);
    }

    // --- UT803 ---

    /// The UT803 parser reads positions 2-10, which are bytes 1-9.
    #[test]
    fn ut803_positions_2_to_10_are_bytes_1_to_9() {
        // Byte 1 range, 2-5 digits, 6 mode, 7 sign, 8 HOLD, 9 DC + AUTO.
        let packet = wire([0x1, 5, 6, 7, 8, 0xB, 0x4, 0x8, 0xA]);
        let m = parse_measurement_ut803(&packet).unwrap();
        assert_eq!(m.range_raw, 1);
        assert_eq!(m.mode_raw, 0xB);
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.display_raw.as_deref(), Some("-56.78"));
        assert!(m.flags.hold && m.flags.dc && m.flags.auto_range);
        assert_eq!(m.raw_payload, packet);
    }

    #[test]
    fn ut803_dcv() {
        let p = ut803_payload(&[5, 9, 9, 9], 0, 0xB, 0x0, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.unit, "V");
        assert!(m.flags.dc);
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 5.999).abs() < 1e-9));
    }

    #[test]
    fn ut803_negative_sign_nib8_bit2() {
        let p = ut803_payload(&[1, 2, 3, 4], 1, 0xB, 0x4, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - (-12.34)).abs() < 1e-9));
    }

    #[test]
    fn ut803_overload_nib8_bit0() {
        let p = ut803_payload(&[0, 0, 0, 0], 0, 0x3, 0x1, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert!(matches!(m.value, MeasuredValue::Overload));
    }

    #[test]
    fn ut803_auto_and_ac() {
        // nib10: bit 2 = AC, bit 1 = AUTO.
        let p = ut803_payload(&[2, 3, 0, 0], 1, 0xB, 0x0, 0x0, 0x6);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(m.mode, "AC V");
    }

    #[test]
    fn ut803_mv_range4() {
        let p = ut803_payload(&[5, 9, 9, 9], 4, 0xB, 0x0, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(m.mode, "DC mV");
        assert_eq!(m.unit, "mV");
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 599.9).abs() < 1e-9));
    }

    #[test]
    fn ut803_resistance_mega() {
        let p = ut803_payload(&[5, 9, 9, 9], 4, 0x3, 0x0, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(m.mode, "Ω");
        assert_eq!(m.unit, "MΩ");
        assert!(matches!(m.value, MeasuredValue::Normal(v) if (v - 5.999).abs() < 1e-9));
    }

    #[test]
    fn ut803_temperature_alt_bit() {
        // nib8 bit 3 set → °C; clear → °F.
        let p = ut803_payload(&[0, 0, 2, 5], 0, 0x4, 0x8, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(m.unit, "°C");
        let p = ut803_payload(&[0, 0, 7, 7], 0, 0x4, 0x0, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(m.unit, "°F");
    }

    /// The vendor app shows the alt bit on frequency as frequency (spec §5),
    /// and reports it: nothing documents the bit there.
    #[test]
    fn ut803_alt_bit_on_frequency_reads_hz_and_is_reported() {
        let clean = ut803_payload(&[1, 2, 3, 4], 1, 0x2, 0x0, 0x0, 0x0);
        let p = ut803_payload(&[1, 2, 3, 4], 1, 0x2, 0x8, 0x0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut803, &p);
        assert_eq!(
            snapshot(&m.unwrap()),
            snapshot(&parse_measurement_ut803(&clean).unwrap())
        );
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("status bits"), "{reports:?}");
    }

    #[test]
    fn ut803_unknown_mode_permissive() {
        let p = ut803_payload(&[1, 0, 0, 0], 0, 0x7, 0x0, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert!(crate::protocol::is_unknown_mode(&m.mode));
    }

    #[test]
    fn payload_too_short() {
        assert!(parse_measurement_ut804(&[0x1, 0x2]).is_err());
        assert!(parse_measurement_ut803(&[0x1, 0x2]).is_err());
    }

    #[test]
    fn invalid_digit_nibble_errors() {
        let p = ut804_payload(&[1, 0xF, 0, 0, 0xA], 1, 0x1, 2, 0x0);
        assert!(parse_measurement_ut804(&p).is_err());
    }

    /// DC V range 2 (39.99 full scale): a plain positive reading.
    #[test]
    fn ut804_snapshot_normal_positive() {
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x02
value=Normal(12.34)
unit=V
range_label=40V
display_raw=Some("12.34")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// The same frame with the status nibble's sign bit set.
    #[test]
    fn ut804_snapshot_negative() {
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, 0x4);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x02
value=Normal(-12.34)
unit=V
range_label=40V
display_raw=Some("-12.34")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// Overload: digit 1 and digit 2 = 0xA. A digit the LCD has not been
    /// seen to draw leaves the vendor's fixed "0L".
    #[test]
    fn ut804_snapshot_overload_positive() {
        let p = ut804_payload(&[0xA, 0xA, 0xE, 0, 0], 1, 0x4, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Ω
mode_raw=0x04
range_raw=0x01
value=Overload
unit=Ω
range_label=400Ω
display_raw=Some("0L")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// The same overload with the sign bit: the digits read "-0L".
    #[test]
    fn ut804_snapshot_overload_negative() {
        let p = ut804_payload(&[0xA, 0xA, 0xE, 0, 0], 1, 0x1, 2, 0x4);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x01
value=Overload
unit=V
range_label=4V
display_raw=Some("-0L")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// Digit 1 = 0xA with digit 2 = 0xC: LO, recorded as no reading (the
    /// vendor reads it as zero) rather than an overload. Issue #16's 4-20 mA
    /// % reading below its range, as run 1 sent it.
    #[test]
    fn ut804_snapshot_l0() {
        let p = [
            0xBA, 0xBC, 0xB0, 0xBA, 0xBA, 0xB0, 0xBF, 0xB0, 0xB0, 0x0D, 0x8A,
        ];
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=mA%
mode_raw=0x0f
range_raw=0x00
value=NoReading("LO")
unit=%
range_label=
display_raw=Some("L0.")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// Four frames whose LCD issue #16's reporter read back: the text is
    /// the digit nibbles as drawn, with the range's point and the sign.
    #[test]
    fn ut804_overload_and_lo_text_is_the_lcds() {
        for (packet, mode, unit, lcd) in [
            // Ω range 6, open leads: ".OL MΩ".
            (
                [
                    0xBA, 0xBA, 0xB0, 0xBC, 0xBA, 0xB6, 0x34, 0xB0, 0x31, 0x0D, 0x8A,
                ],
                "Ω",
                "MΩ",
                ".0L",
            ),
            // Diode, open leads: ". OL", the point where a reading's is.
            (
                [
                    0xBA, 0xBA, 0xB0, 0xBC, 0xBA, 0xB0, 0x3B, 0xB0, 0xB0, 0x0D, 0x8A,
                ],
                "Diode",
                "V",
                ".0L",
            ),
            // Continuity, open leads: "0.L Ω".
            (
                [
                    0xBA, 0xBA, 0xB0, 0xBC, 0xBA, 0xB0, 0xBA, 0xB0, 0xB0, 0x0D, 0x8A,
                ],
                "Continuity",
                "Ω",
                "0.L",
            ),
            // The 4-20 mA % reading with the sign bit: "- LO. %".
            (
                [
                    0xBA, 0xBC, 0xB0, 0xBA, 0xBA, 0xB0, 0xBF, 0xB0, 0x34, 0x0D, 0x8A,
                ],
                "mA%",
                "%",
                "-L0.",
            ),
        ] {
            let m = parse_measurement_ut804(&packet).unwrap();
            assert_eq!(
                (m.mode.as_ref(), m.unit.as_ref(), m.display_raw.as_deref()),
                (mode, unit, Some(lcd)),
                "{packet:02X?}"
            );
            // LO carries no number; the open leads are overloads.
            let value = if mode == "mA%" { "LO" } else { "OL" };
            assert_eq!(m.value.to_string(), value, "{packet:02X?}");
        }
    }

    /// Mode code 0 is not in the table: `Unknown(..)`, no unit, and the
    /// fallback decimal position.
    #[test]
    fn ut804_snapshot_unknown_mode() {
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 0, 0x0, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Unknown(0x00)
mode_raw=0x00
range_raw=0x00
value=Normal(1234.0)
unit=
range_label=
display_raw=Some("1234")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// A known mode (V) with a range its table doesn't list: `ut804_mode_info`
    /// returns None, so the reading takes the same fallback as an unknown mode.
    #[test]
    fn ut804_snapshot_range_outside_the_mode_table() {
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 9, 0x1, 2, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Unknown(0x01)
mode_raw=0x01
range_raw=0x09
value=Normal(1234.0)
unit=
range_label=
display_raw=Some("1234")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// In frequency mode the sign bit selects the duty-cycle display instead
    /// of a negative value.
    #[test]
    fn ut804_snapshot_duty() {
        let p = ut804_payload(&[5, 0, 0, 0, 0xA], 2, 0xC, 0, 0x4);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Duty %
mode_raw=0x0c
range_raw=0x02
value=Normal(500.0)
unit=%
range_label=
display_raw=Some("500.0")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// AC/DC nibble 0 on V: the vendor's default DC label.
    #[test]
    fn ut804_snapshot_acdc_default() {
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x1, 0, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x03
value=Normal(230.0)
unit=V
range_label=400V
display_raw=Some("230.0")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// AC/DC nibble 1 on V.
    #[test]
    fn ut804_snapshot_acdc_ac() {
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x1, 1, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=AC V
mode_raw=0x01
range_raw=0x03
value=Normal(230.0)
unit=V
range_label=400V
display_raw=Some("230.0")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// AC/DC nibble 2 on V.
    #[test]
    fn ut804_snapshot_acdc_dc() {
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x1, 2, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x01
range_raw=0x03
value=Normal(230.0)
unit=V
range_label=400V
display_raw=Some("230.0")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// AC/DC nibble 3 on V.
    #[test]
    fn ut804_snapshot_acdc_ac_plus_dc() {
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x1, 3, 0x0);
        let m = parse_measurement_ut804(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=AC+DC V
mode_raw=0x01
range_raw=0x03
value=Normal(230.0)
unit=V
range_label=400V
display_raw=Some("230.0")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// DC V range 0 (5.999 full scale), DC bit set in nibble 10.
    #[test]
    fn ut803_snapshot_normal_positive() {
        let p = ut803_payload(&[5, 9, 9, 9], 0, 0xB, 0x0, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x0b
range_raw=0x00
value=Normal(5.999)
unit=V
range_label=
display_raw=Some("5.999")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// Nibble 8 bit 2 is the sign.
    #[test]
    fn ut803_snapshot_negative() {
        let p = ut803_payload(&[1, 2, 3, 4], 1, 0xB, 0x4, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x0b
range_raw=0x01
value=Normal(-12.34)
unit=V
range_label=
display_raw=Some("-12.34")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// Nibble 8 bit 0 is overload; the digits are ignored.
    #[test]
    fn ut803_snapshot_overload_positive() {
        let p = ut803_payload(&[0, 0, 0, 0], 0, 0x3, 0x1, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Ω
mode_raw=0x03
range_raw=0x00
value=Overload
unit=Ω
range_label=
display_raw=Some("0L")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// Overload with the sign bit: the digits read "-0L".
    #[test]
    fn ut803_snapshot_overload_negative() {
        let p = ut803_payload(&[0, 0, 0, 0], 0, 0x3, 0x5, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Ω
mode_raw=0x03
range_raw=0x00
value=Overload
unit=Ω
range_label=
display_raw=Some("-0L")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// Mode code 7 is not in the UT803 table.
    #[test]
    fn ut803_snapshot_unknown_mode() {
        let p = ut803_payload(&[1, 0, 0, 0], 0, 0x7, 0x0, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Unknown(0x07)
mode_raw=0x07
range_raw=0x00
value=Normal(1000.0)
unit=
range_label=
display_raw=Some("1000")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// A known mode (V) with a range its table doesn't list: `ut803_mode_info`
    /// returns None, so the reading takes the unknown-mode fallback.
    #[test]
    fn ut803_snapshot_range_outside_the_mode_table() {
        let p = ut803_payload(&[1, 2, 3, 4], 9, 0xB, 0x0, 0x0, 0x8);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Unknown(0x0b)
mode_raw=0x0b
range_raw=0x09
value=Normal(1234.0)
unit=
range_label=
display_raw=Some("1234")
flags=dc
aux=0
raw_payload=11"#
        );
    }

    /// Temperature with the alt bit clear reads °F.
    #[test]
    fn ut803_snapshot_temperature_alt_clear() {
        let p = ut803_payload(&[0, 0, 7, 7], 0, 0x4, 0x0, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Temperature
mode_raw=0x04
range_raw=0x00
value=Normal(77.0)
unit=°F
range_label=
display_raw=Some("0077")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// The same frame with nibble 8 bit 3 set reads °C.
    #[test]
    fn ut803_snapshot_temperature_alt_set() {
        let p = ut803_payload(&[0, 0, 2, 5], 0, 0x4, 0x8, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Temperature
mode_raw=0x04
range_raw=0x00
value=Normal(25.0)
unit=°C
range_label=
display_raw=Some("0025")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// Mode 2 is a frequency.
    #[test]
    fn ut803_snapshot_frequency_alt_clear() {
        let p = ut803_payload(&[1, 2, 3, 4], 1, 0x2, 0x0, 0x0, 0x0);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=Frequency
mode_raw=0x02
range_raw=0x01
value=Normal(12.34)
unit=kHz
range_label=
display_raw=Some("12.34")
flags=
aux=0
raw_payload=11"#
        );
    }

    /// Nibble 9 bit 3 = HOLD, nibble 10 bit 3 = DC, nibble 10 bit 1 = AUTO.
    #[test]
    fn ut803_snapshot_hold_dc_and_auto() {
        let p = ut803_payload(&[1, 2, 3, 4], 1, 0xB, 0x0, 0x8, 0xA);
        let m = parse_measurement_ut803(&p).unwrap();
        assert_eq!(
            snapshot(&m),
            r#"mode=DC V
mode_raw=0x0b
range_raw=0x01
value=Normal(12.34)
unit=V
range_label=
display_raw=Some("12.34")
flags=hold,auto_range,dc
aux=0
raw_payload=11"#
        );
    }

    /// The message a non-packet produces, pinned so the wording survives
    /// the shared packet check.
    #[test]
    fn ut804_error_not_a_packet() {
        let err = parse_measurement_ut804(&[0x1, 0x2]).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid response: ut80x: not a packet of 9 data bytes and CR LF"
        );
    }

    /// As `ut804_error_not_a_packet`, for the UT803 layout.
    #[test]
    fn ut803_error_not_a_packet() {
        let err = parse_measurement_ut803(&[0x1, 0x2]).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid response: ut80x: not a packet of 9 data bytes and CR LF"
        );
    }

    /// A digit nibble outside 0x0-0xA is rejected by `assemble_value`.
    #[test]
    fn ut804_error_invalid_digit_nibble() {
        let p = ut804_payload(&[1, 0xF, 0, 0, 0xA], 1, 0x1, 2, 0x0);
        let err = parse_measurement_ut804(&p).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid response: ut80x invalid digit nibble 0x0f"
        );
    }

    /// As `ut804_error_invalid_digit_nibble`, for the UT803 layout.
    #[test]
    fn ut803_error_invalid_digit_nibble() {
        let p = ut803_payload(&[1, 0xF, 0, 0], 0, 0xB, 0x0, 0x0, 0x8);
        let err = parse_measurement_ut803(&p).unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid response: ut80x invalid digit nibble 0x0f"
        );
    }

    // --- Unrecognised data -----------------------------------------------

    /// Parse `packet` with `parse` and return what was reported with it.
    fn parse_reported(
        parse: fn(&[u8]) -> Result<Measurement>,
        packet: &[u8],
    ) -> (Result<Measurement>, Vec<String>) {
        crate::protocol::capture_reports(|| parse(packet))
    }

    /// The packets the tests above take from issue #16 or build from the
    /// spec, and the overload patterns of spec §8, report nothing: a report
    /// there would warn every user of the meter.
    #[test]
    fn documented_packets_report_nothing() {
        let mut ut804 = vec![
            ISSUE16_OPEN_LEADS.to_vec(),
            ISSUE16_MINUS_0_0013.to_vec(),
            ISSUE16_SIGNED_ZERO.to_vec(),
            ISSUE16_MINUS_0_0008.to_vec(),
            ut804_payload(&[3, 9, 9, 9, 0xA], 1, 0x1, 2, 0x0),
            ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, 0x4),
            ut804_payload(&[1, 0, 0, 0, 0xA], 1, 0x1, 2, 0x1),
            ut804_payload(&[1, 0, 0, 0, 0xA], 1, 0x1, 2, 0x5),
            ut804_payload(&[3, 9, 9, 9, 0xA], 2, 0x4, 0, 0x0),
            ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0xC, 0, 0x0),
            ut804_payload(&[5, 0, 0, 0, 0xA], 2, 0xC, 0, 0x4),
            ut804_payload(&[0, 0, 2, 5, 0xA], 0, 0x6, 0, 0x0),
            ut804_payload(&[0, 0, 7, 7, 0xA], 0, 0xD, 0, 0x0),
            ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x2, 1, 0x0),
            ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x2, 3, 0x0),
            ut804_payload(&[3, 9, 9, 9, 0xA], 0, 0x7, 0, 0x0),
            ut804_payload(&[1, 0, 0, 0, 0xA], 0, 0x9, 0, 0x0),
            ut804_payload(&[1, 2, 3, 4, 5], 2, 0x1, 2, 0x0),
            ut804_payload(&[0xA, 0xC, 2, 3, 4], 1, 0x1, 2, 0x0),
            // Overload and "L0" (spec §8).
            ut804_payload(&[0xA, 0xA, 0, 0xC, 0xA], 3, 0x4, 0, 0x1),
            ut804_payload(&[0xA, 0xC, 0, 0xA, 0xA], 0, 0xF, 0, 0x0),
        ];
        // "HI" (spec §8), the UT804's alone.
        let hi = ut804_payload(&[0xA, 0xF, 1, 0xA, 0xA], 0, 0xF, 0, 0x0);
        for acdc in 0..=3 {
            ut804.push(ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x1, acdc, 0x0));
        }
        let ut803 = [
            wire([0x1, 5, 6, 7, 8, 0xB, 0x4, 0x8, 0xA]),
            ut803_payload(&[5, 9, 9, 9], 0, 0xB, 0x0, 0x0, 0x8),
            ut803_payload(&[1, 2, 3, 4], 1, 0xB, 0x4, 0x0, 0x8),
            ut803_payload(&[0, 0, 0, 0], 0, 0x3, 0x1, 0x0, 0x0),
            ut803_payload(&[0, 0, 0, 0], 0, 0x3, 0x5, 0x0, 0x0),
            ut803_payload(&[1, 0, 0, 0], 0, 0xB, 0x0, 0x8, 0x8),
            ut803_payload(&[2, 3, 0, 0], 1, 0xB, 0x0, 0x0, 0x6),
            ut803_payload(&[5, 9, 9, 9], 4, 0xB, 0x0, 0x0, 0x8),
            ut803_payload(&[5, 9, 9, 9], 4, 0x3, 0x0, 0x0, 0x0),
            ut803_payload(&[0, 0, 2, 5], 0, 0x4, 0x8, 0x0, 0x0),
            ut803_payload(&[0, 0, 7, 7], 0, 0x4, 0x0, 0x0, 0x0),
            ut803_payload(&[1, 2, 3, 4], 1, 0x2, 0x0, 0x0, 0x0),
            ut803_payload(&[1, 2, 3, 4], 1, 0xB, 0x0, 0x8, 0xA),
        ];
        let cases = ut804
            .iter()
            .chain([&hi])
            .map(|p| (parse_measurement_ut804 as fn(&[u8]) -> _, p))
            .chain(
                ut803
                    .iter()
                    .map(|p| (parse_measurement_ut803 as fn(&[u8]) -> _, p)),
            );
        for (parse, packet) in cases {
            let (m, reports) = parse_reported(parse, packet);
            assert!(m.is_ok(), "{packet:02X?}: {m:?}");
            assert!(reports.is_empty(), "{packet:02X?}: {reports:?}");
        }
        // The handhelds send the UT804's packets (ut71 spec §2, §3).
        for model in HANDHELDS {
            for packet in &ut804 {
                let (m, reports) =
                    crate::protocol::capture_reports(|| parse_ut804_layout(model, packet));
                assert!(m.is_ok(), "{model:?} {packet:02X?}: {m:?}");
                assert!(reports.is_empty(), "{model:?} {packet:02X?}: {reports:?}");
            }
        }
    }

    /// A pair outside the model's table still reads as an unknown mode.
    #[test]
    fn a_mode_range_pair_outside_the_table_is_reported() {
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 0, 0x0, 0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        assert_eq!(m.unwrap().mode, "Unknown(0x00)");
        // No point: no source gives one there (spec §3.8).
        let five = ut804_payload(&[1, 2, 3, 4, 5], 0, 0x0, 0, 0x0);
        let (m, _) = parse_reported(parse_measurement_ut804, &five);
        assert_eq!(m.unwrap().display_raw.as_deref(), Some("12345"));
        assert_eq!(
            reports,
            ["ut804: unrecognised mode/range pair: nibbles 1234A0000"]
        );

        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 9, 0x1, 2, 0x0);
        let (_, reports) = parse_reported(parse_measurement_ut804, &p);
        assert_eq!(
            reports,
            ["ut804: unrecognised mode/range pair: nibbles 1234A9120"]
        );

        let p = ut803_payload(&[1, 0, 0, 0], 0, 0x7, 0x0, 0x0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut803, &p);
        assert_eq!(m.unwrap().mode, "Unknown(0x07)");
        assert_eq!(
            reports,
            ["ut803: unrecognised mode/range pair: nibbles 010007000"]
        );
    }

    /// A digit nibble past 0xA, or digits that make no number, still fail
    /// the parse, and are reported first.
    #[test]
    fn a_bad_digit_or_value_is_reported_with_its_error() {
        let p = ut804_payload(&[1, 0xF, 0, 0, 0xA], 1, 0x1, 2, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        assert!(m.is_err());
        assert_eq!(
            reports,
            ["ut804: unrecognised digit nibble: nibbles 1F00A1120"]
        );

        let p = ut803_payload(&[1, 0xF, 0, 0], 0, 0xB, 0x0, 0x0, 0x8);
        let (m, reports) = parse_reported(parse_measurement_ut803, &p);
        assert!(m.is_err());
        assert_eq!(
            reports,
            ["ut803: unrecognised digit nibble: nibbles 01F00B008"]
        );

        // Four blanks are no number: only the UT803 can get there, as a
        // UT804 packet with digit 1 blank is an overload.
        let p = ut803_payload(&[0xA; 4], 0, 0xB, 0x0, 0x0, 0x8);
        let (m, reports) = parse_reported(parse_measurement_ut803, &p);
        assert!(matches!(m.unwrap().value, MeasuredValue::NoReading("?")));
        assert_eq!(
            reports,
            ["ut803: unrecognised digit nibble: nibbles 0AAAAB008"]
        );
    }

    #[test]
    fn ut804_coupling_outside_its_modes_or_values_is_reported() {
        // Value 4 on V: no label, as before.
        let p = ut804_payload(&[2, 3, 0, 0, 0xA], 3, 0x1, 4, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        let m = m.unwrap();
        assert_eq!(m.mode, "V");
        assert!(!m.flags.dc);
        assert_eq!(
            reports,
            ["ut804: unrecognised ac/dc nibble: nibbles 2300A3140"]
        );

        // AC on resistance: the label stays plain.
        let p = ut804_payload(&[3, 9, 9, 9, 0xA], 2, 0x4, 1, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        assert_eq!(m.unwrap().mode, "Ω");
        assert_eq!(
            reports,
            ["ut804: unrecognised ac/dc nibble: nibbles 3999A2410"]
        );

        // AC+DC on the current modes is known.
        for mode in [0x7, 0x8, 0x9] {
            let p = ut804_payload(&[1, 0, 0, 0, 0xA], 1, mode, 3, 0x0);
            let (_, reports) = parse_reported(parse_measurement_ut804, &p);
            assert!(reports.is_empty(), "mode {mode:#x}: {reports:?}");
        }
    }

    /// #22's UT71D, turning from AC mA to the 4-20 mA %: one LO packet still
    /// carrying AC. It reads as the mode it names, and reports nothing; from
    /// a model no one has seen send it, it is still reported.
    #[test]
    fn the_loop_percent_after_ac_ma_is_not_reported() {
        let p = crate::protocol::test_support::hex("BA BC B0 BA BA B0 BF 31 B0 0D 8A");
        let (m, reports) = parse_reported(|p| parse_ut804_layout(Model::Ut71Cde, p), &p);
        let m = m.unwrap();
        assert_eq!(m.mode, "mA%");
        assert!(
            matches!(m.value, MeasuredValue::NoReading("LO")),
            "{:?}",
            m.value
        );
        assert!(!m.flags.dc);
        assert!(reports.is_empty(), "{reports:?}");

        let (_, reports) = parse_reported(parse_measurement_ut804, &p);
        assert_eq!(reports.len(), 1, "{reports:?}");
    }

    #[test]
    fn ut804_undefined_status_bits_are_reported() {
        for status in [0x8, 0x3, 0x7, 0x9] {
            let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, status);
            let (m, reports) = parse_reported(parse_measurement_ut804, &p);
            assert!(m.is_ok());
            assert_eq!(
                reports,
                [format!(
                    "ut804: unrecognised status bits: nibbles 1234A212{status:X}"
                )]
            );
        }
        // Bit 1 alone is MAN, with or without the sign (spec §8).
        for status in [0x2, 0x6] {
            let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, status);
            let (_, reports) = parse_reported(parse_measurement_ut804, &p);
            assert!(reports.is_empty(), "status {status:#x}: {reports:?}");
        }
    }

    /// Digit 1 blank with digit 2 other than A, C or F is no pattern the
    /// meter is known to send: reported, and read as `?`, not OL.
    #[test]
    fn ut804_undocumented_overload_pattern_is_reported() {
        let p = ut804_payload(&[0xA, 0x1, 0, 0, 0], 1, 0x4, 0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        let m = m.unwrap();
        assert!(
            matches!(m.value, MeasuredValue::NoReading("?")),
            "{:?}",
            m.value
        );
        assert_eq!(m.display_raw, None);
        assert_eq!(
            reports,
            ["ut804: unrecognised overload pattern: nibbles A10001400"]
        );
    }

    /// Digit 2 = F on the UT804 is HI (§8, the manual's HI): a word, silent,
    /// not OL. Those sources are the UT804's alone, so on a UT71 it is an
    /// unknown pattern.
    #[test]
    fn ut804_hi_is_a_word() {
        let p = ut804_payload(&[0xA, 0xF, 0, 0xA, 0xA], 0, 0xF, 0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        let m = m.unwrap();
        assert!(
            matches!(m.value, MeasuredValue::NoReading("HI")),
            "{:?}",
            m.value
        );
        assert_eq!(m.display_raw, None);
        assert!(reports.is_empty(), "{reports:?}");

        let (m, reports) = parse_reported(|p| parse_ut804_layout(Model::Ut71Cde, p), &p);
        assert!(matches!(m.unwrap().value, MeasuredValue::NoReading("?")));
        assert_eq!(reports.len(), 1, "{reports:?}");
    }

    /// A blank after a UT804 reading's first digit leaves no number, as no
    /// meter has been seen to send one; digit 5 blank is the 4000-count
    /// display.
    #[test]
    fn ut804_blank_inside_a_reading_is_no_number() {
        for (digits, nibbles) in [
            ([1, 0xA, 3, 4, 5], "1A3452120"),
            ([1, 2, 0xA, 4, 5], "12A452120"),
            ([1, 2, 3, 0xA, 5], "123A52120"),
            ([1, 2, 3, 0xA, 0xA], "123AA2120"),
        ] {
            let p = ut804_payload(&digits, 2, 0x1, 2, 0x0);
            let (m, reports) = parse_reported(parse_measurement_ut804, &p);
            let m = m.unwrap();
            assert!(matches!(m.value, MeasuredValue::NoReading("?")), "{m:?}");
            assert_eq!(m.display_raw, None);
            assert_eq!(
                reports,
                [format!(
                    "ut804: unrecognised digit nibble: nibbles {nibbles}"
                )]
            );
        }

        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0x1, 2, 0x0);
        let (_, reports) = parse_reported(parse_measurement_ut804, &p);
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Blanks before a UT803 reading's first digit do not move its point,
    /// which the range places by digit position.
    #[test]
    fn ut803_leading_blanks_keep_the_point() {
        let read = |digits: &[u8; 4]| {
            let p = ut803_payload(digits, 1, 0xB, 0x0, 0x0, 0x8);
            let (m, reports) = parse_reported(parse_measurement_ut803, &p);
            assert_eq!(reports.len(), usize::from(digits[0] == 0xA), "{reports:?}");
            m.unwrap().display_raw.unwrap()
        };
        let full = read(&[0, 2, 3, 4]);
        assert_eq!(read(&[0xA, 2, 3, 4]), full[1..]);
    }

    /// An LO packet whose digits 3-5 the LCD has not been seen to draw
    /// shows the vendor's fixed "L0" (spec §3.3), silently.
    #[test]
    fn an_lo_the_lcd_has_not_drawn_shows_l0() {
        let p = ut804_payload(&[0xA, 0xC, 0xE, 0, 0], 0, 0xF, 0, 0x0);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        let m = m.unwrap();
        assert!(
            matches!(m.value, MeasuredValue::NoReading("LO")),
            "{:?}",
            m.value
        );
        assert_eq!(m.display_raw.as_deref(), Some("L0"));
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// The sign bit still makes a duty reading on a frequency range the
    /// table lacks, and the pair is reported.
    #[test]
    fn duty_on_an_unlisted_frequency_range_is_reported() {
        let p = ut804_payload(&[5, 0, 0, 0, 0xA], 9, 0xC, 0, 0x4);
        let (m, reports) = parse_reported(parse_measurement_ut804, &p);
        let m = m.unwrap();
        assert_eq!(m.mode, "Duty %");
        assert_eq!(m.display_raw.as_deref(), Some("500.0"));
        assert_eq!(
            reports,
            ["ut804: unrecognised mode/range pair: nibbles 5000A9C04"]
        );
    }

    /// A mode and range pair the parser doesn't know has no manual spec on
    /// any model, not even the mode's.
    #[test]
    fn an_unknown_mode_and_range_pair_has_no_spec() {
        let ut804_layout = [
            ut804_payload(&[1, 2, 3, 4, 0xA], 9, 0x1, 2, 0x0),
            ut804_payload(&[1, 2, 3, 4, 0xA], 1, 0x0, 0, 0x0),
        ];
        let ut803 = [ut803_payload(&[1, 2, 3, 4], 9, 0xB, 0x0, 0x0, 0x8)];
        for (proto, packets) in [
            (Ut80xProtocol::new_ut803(), &ut803[..]),
            (Ut80xProtocol::new_ut804(), &ut804_layout),
            (Ut80xProtocol::new_ut71a(), &ut804_layout),
            (Ut80xProtocol::new_ut71b(), &ut804_layout),
            (Ut80xProtocol::new_ut71cde(), &ut804_layout),
            (Ut80xProtocol::new_vc920(), &ut804_layout),
        ] {
            let id = proto.profile().id;
            for p in packets {
                let (m, _) = crate::protocol::capture_reports(|| proto.parse_payload(p));
                let m = m.unwrap();
                assert!(proto.spec_info(&m).is_none(), "{id} {p:02X?}");
                assert!(proto.mode_spec_info(&m).is_none(), "{id} {p:02X?}");
            }
        }
    }

    #[test]
    fn ut803_blank_digit_is_reported() {
        for (digits, nibbles) in [([0xA, 2, 3, 4], "1A234B008"), ([1, 2, 3, 0xA], "1123AB008")] {
            let p = ut803_payload(&digits, 1, 0xB, 0x0, 0x0, 0x8);
            let (m, reports) = parse_reported(parse_measurement_ut803, &p);
            assert!(m.is_ok());
            assert_eq!(
                reports,
                [format!(
                    "ut803: unrecognised digit nibble: nibbles {nibbles}"
                )]
            );
        }
        // An overload's digits are not read.
        let p = ut803_payload(&[0xA; 4], 0, 0x3, 0x1, 0x0, 0x0);
        let (_, reports) = parse_reported(parse_measurement_ut803, &p);
        assert!(reports.is_empty(), "{reports:?}");
    }

    #[test]
    fn ut803_undefined_status_bits_are_reported() {
        // Nibble 9 bit 0, and the alt bit on volts.
        for (nib8, nib9, nibbles) in [(0x0, 0x1, "11234B018"), (0x8, 0x0, "11234B808")] {
            let p = ut803_payload(&[1, 2, 3, 4], 1, 0xB, nib8, nib9, 0x8);
            let (m, reports) = parse_reported(parse_measurement_ut803, &p);
            assert_eq!(m.unwrap().mode, "DC V");
            assert_eq!(
                reports,
                [format!(
                    "ut803: unrecognised status bits: nibbles {nibbles}"
                )]
            );
        }
    }

    /// Each flag bit of nibbles 8-10 alone against the whole flag set, on
    /// DC V: nibble 8 bit 1 lights the battery glyph, bit 0 (overload) and
    /// bit 2 (sign) set no flag; nibble 9 bits 3, 2 and 1 are HOLD, MAX and
    /// MIN (§7.4 item 2). Nibble 10's coupling bits are read as a pair: on V
    /// exactly one of AC (bit 2) and DC (bit 3) is set, beside AUTO (bit 1).
    #[test]
    fn ut803_each_flag_bit_sets_its_own_flag() {
        use crate::flags::Flag::*;
        use crate::protocol::test_support::{FlagBits, FlagCases};
        let flags_of = |nib8: u8, nib9: u8, nib10: u8| {
            let p = ut803_payload(&[1, 2, 3, 4], 1, 0xB, nib8, nib9, nib10);
            let m = parse_measurement_ut803(&p).unwrap();
            let volts = if nib10 & 0x8 != 0 { "DC V" } else { "AC V" };
            assert_eq!(m.mode, volts, "nibbles {nib8:#x} {nib9:#x} {nib10:#x}");
            m.flags
        };
        let dc = StatusFlags {
            dc: true,
            ..Default::default()
        };
        let nib8: FlagBits = &[(0x2, &[LowBattery])];
        assert_flag_bits(0x7, dc, nib8, |bit| flags_of(bit as u8, 0, 0x8));
        let nib9: FlagBits = &[(0x8, &[Hold]), (0x4, &[Max]), (0x2, &[Min])];
        assert_flag_bits(0xE, dc, nib9, |bit| flags_of(0, bit as u8, 0x8));
        let nib10: FlagCases<u8> = &[
            (0x8, &[Dc]),
            (0xA, &[Dc, AutoRange]),
            (0x4, &[]),
            (0x6, &[AutoRange]),
        ];
        assert_flag_cases(nib10, |nib10| flags_of(0, 0, nib10));
    }

    #[test]
    fn ut803_volts_with_both_or_neither_coupling_bit_are_reported() {
        for (nib10, mode, nibbles) in [
            (0xC, "DC V", "11234B00C"),
            (0x0, "AC V", "11234B000"),
            (0x2, "AC V", "11234B002"),
        ] {
            let p = ut803_payload(&[1, 2, 3, 4], 1, 0xB, 0x0, 0x0, nib10);
            let (m, reports) = parse_reported(parse_measurement_ut803, &p);
            assert_eq!(m.unwrap().mode, mode);
            assert_eq!(
                reports,
                [format!("ut803: unrecognised ac/dc bits: nibbles {nibbles}")]
            );
        }
        // Neither bit on resistance is not about coupling.
        let p = ut803_payload(&[1, 2, 3, 4], 1, 0x3, 0x0, 0x0, 0x0);
        let (_, reports) = parse_reported(parse_measurement_ut803, &p);
        assert!(reports.is_empty(), "{reports:?}");
    }

    // --- UT803 specs ------------------------------------------------------

    /// Why a reading has no spec, and which readings that is.
    type NoSpec = (&'static str, fn(&Ut803Fields) -> bool);

    /// UT803 readings the parser accepts that have no spec in the manual.
    const UT803_NO_SPEC: &[NoSpec] = &[
        (
            "frequency range 5 (600MHz): the manual stops at 60MHz",
            |f| f.mode == 0x2 && f.range == 5,
        ),
        ("capacitance range 7 (60mF): the manual stops at 6mF", |f| {
            f.mode == 0x6 && f.range == 7
        }),
        ("current with both or neither coupling bit", |f| {
            matches!(f.mode, 0x9 | 0xD | 0xF)
                && !matches!(f.coupling(), Some(Coupling::Dc | Coupling::Ac))
        }),
    ];

    /// Every mode, range, coupling and alt bit the parser accepts without a
    /// report, as a packet and its reading.
    fn ut803_accepted_readings() -> Vec<(Vec<u8>, Measurement)> {
        let mut readings = Vec::new();
        for mode in 0..=0xF {
            for range in 0..=0xF {
                for nib10 in [0x0, 0x4, 0x8, 0xC] {
                    for nib8 in [0x0, 0x8] {
                        let p = ut803_payload(&[1, 2, 3, 4], range, mode, nib8, 0x0, nib10);
                        if let (Ok(m), reports) = parse_reported(parse_measurement_ut803, &p)
                            && reports.is_empty()
                        {
                            readings.push((p, m));
                        }
                    }
                }
            }
        }
        readings
    }

    /// Each reading resolves a spec or is listed as having none, and every
    /// row of every table is some reading's, apart from the transistor
    /// table, which no reading reaches (its comment says why).
    #[test]
    fn ut803_every_reading_has_a_spec_or_is_listed() {
        let proto = Ut80xProtocol::new_ut803();
        let mut rows_reached = std::collections::HashSet::new();
        let mut listed_reached = [false; UT803_NO_SPEC.len()];
        for (p, m) in ut803_accepted_readings() {
            let f = Ut803Fields::decode(&p).unwrap();
            let listed: Vec<usize> = (0..UT803_NO_SPEC.len())
                .filter(|&i| (UT803_NO_SPEC[i].1)(&f))
                .collect();
            let row = proto.spec_row(&m);
            match (row, listed.as_slice()) {
                (Some(row), []) => {
                    assert!(std::ptr::eq(proto.spec_info(&m).unwrap(), &row.spec));
                    assert!(proto.mode_spec_info(&m).is_some());
                    rows_reached.insert(std::ptr::from_ref(row));
                }
                (None, [i]) => {
                    assert!(proto.spec_info(&m).is_none());
                    listed_reached[*i] = true;
                }
                (Some(_), _) => panic!("{} {p:02X?}: has a spec, yet is listed", m.mode),
                (None, _) => panic!("{} {p:02X?}: no spec, and not listed once", m.mode),
            }
        }
        for (i, (why, _)) in UT803_NO_SPEC.iter().enumerate() {
            assert!(listed_reached[i], "no reading is {why}");
        }
        assert_eq!(proto.spec_sheet().len(), specs_ut803::ALL.len());
        for table in specs_ut803::ALL {
            for row in table.ranges {
                assert!(
                    rows_reached.contains(&std::ptr::from_ref(row)),
                    "{} / {}",
                    table.name,
                    row.label
                );
            }
        }
    }

    /// `label` as a value in its base unit, and that unit: "6kHz" is
    /// (6000.0, "Hz"). `None` for a label that is not a number, an SI
    /// prefix and a unit.
    fn si_quantity(label: &str) -> Option<(f64, &str)> {
        let digits = label
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(label.len());
        let value: f64 = label[..digits].parse().ok()?;
        let unit = &label[digits..];
        let base = ["Hz", "Ω", "V", "A", "F"]
            .into_iter()
            .find(|base| unit.ends_with(base))?;
        let factor = match &unit[..unit.len() - base.len()] {
            "" => 1.0,
            "n" => 1e-9,
            "µ" => 1e-6,
            "m" => 1e-3,
            "k" => 1e3,
            "M" => 1e6,
            _ => return None,
        };
        Some((value * factor, base))
    }

    /// UT803 ranges whose full scale is not the 6000 counts the decimal
    /// point gives, as (mode, range byte, full scale in the reading's unit).
    const UT803_FULL_SCALE_EXCEPTIONS: &[(u8, u8, f64)] = &[
        // The 1000V range is an integer display that stops at 1000, not 5999.
        (0xB, 3, 1000.0),
    ];

    /// A row answers the reading's range: its label's full scale is the one
    /// the reading's decimal point gives, 6000 counts. A row mapped to the
    /// wrong range byte names another decade, or another quantity. The rows
    /// with no range byte (10A, continuity, diode, temperature) are one
    /// fixed range each, and are left out.
    #[test]
    fn ut803_rows_match_the_readings_full_scale() {
        let proto = Ut80xProtocol::new_ut803();
        for (p, m) in ut803_accepted_readings() {
            let Some(row) = proto.spec_row(&m) else {
                continue;
            };
            if row.range.is_none() {
                continue;
            }
            let f = Ut803Fields::decode(&p).unwrap();
            let (_, unit, dp) = ut803_mode_info(f.mode, f.range, f.alt()).unwrap();
            let scale = UT803_FULL_SCALE_EXCEPTIONS
                .iter()
                .find(|&&(mode, range, _)| (mode, range) == (f.mode, f.range))
                .map_or(6000.0 / 10f64.powi(3 - i32::from(dp)), |&(.., scale)| scale);
            let full_scale = format!("{scale}{unit}");
            let reading = si_quantity(&full_scale).unwrap();
            let label =
                si_quantity(row.label).unwrap_or_else(|| panic!("{} is not a quantity", row.label));
            assert!(
                label.1 == reading.1 && (label.0 - reading.0).abs() <= 1e-9 * reading.0,
                "{} {p:02X?}: row {} for a {full_scale} range",
                m.mode,
                row.label
            );
        }
    }

    /// A DC table answers only DC readings and an AC one only AC readings,
    /// by the coupling bits; the other tables have no coupling.
    #[test]
    fn ut803_tables_match_the_readings_coupling() {
        let proto = Ut80xProtocol::new_ut803();
        for (p, m) in ut803_accepted_readings() {
            let Some((table, _)) = proto.spec_table(&m) else {
                continue;
            };
            let expected = match table.name {
                "A. DC Voltage" | "C. DC Current" => Coupling::Dc,
                "B. AC Voltage" | "D. AC Current" => Coupling::Ac,
                _ => continue,
            };
            let coupling = Ut803Fields::decode(&p).unwrap().coupling();
            assert_eq!(
                coupling,
                Some(expected),
                "{} {p:02X?}: {}",
                m.mode,
                table.name
            );
        }
    }

    /// A row's resolution is in the reading's unit, prefix aside: a row of
    /// another quantity (continuity for diode, °F for °C) resolves in
    /// another unit.
    #[test]
    fn ut803_rows_resolve_in_the_readings_unit() {
        use crate::transform::si_prefix;
        let proto = Ut80xProtocol::new_ut803();
        for (p, m) in ut803_accepted_readings() {
            let Some(row) = proto.spec_row(&m) else {
                continue;
            };
            let unit = row
                .spec
                .resolution
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            assert_eq!(
                si_prefix(unit).0,
                si_prefix(&m.unit).0,
                "{} {p:02X?}: row {} resolves in {}",
                m.mode,
                row.label,
                row.spec.resolution
            );
        }
    }

    fn ut803_table_name(p: &[u8]) -> Option<&'static str> {
        let m = parse_measurement_ut803(p).unwrap();
        let (table, _) = Ut80xProtocol::new_ut803().spec_table(&m)?;
        Some(table.name)
    }

    fn ut803_spec(p: &[u8]) -> Option<&'static SpecInfo> {
        let m = parse_measurement_ut803(p).unwrap();
        Ut80xProtocol::new_ut803().spec_info(&m)
    }

    /// DC and AC current share their mode codes; the coupling bits pick the
    /// table.
    #[test]
    fn ut803_ac_and_dc_ma_pick_their_own_tables() {
        let dc = ut803_payload(&[1, 2, 3, 4], 0, 0xF, 0x0, 0x0, 0x8);
        let ac = ut803_payload(&[1, 2, 3, 4], 0, 0xF, 0x0, 0x0, 0x4);
        assert_eq!(ut803_table_name(&dc), Some("C. DC Current"));
        assert_eq!(ut803_table_name(&ac), Some("D. AC Current"));
        assert_eq!(ut803_spec(&dc).unwrap().accuracy[0].accuracy, "0.5%+3");
        assert_eq!(ut803_spec(&ac).unwrap().accuracy[0].accuracy, "1.0%+5");
    }

    /// The alt bit leaves a frequency a frequency (spec §3.4).
    #[test]
    fn ut803_hz_has_its_spec_whatever_the_alt_bit() {
        for alt in [0x0, 0x8] {
            let hz = ut803_payload(&[1, 2, 3, 4], 1, 0x2, alt, 0x0, 0x0);
            assert_eq!(ut803_spec(&hz).unwrap().resolution, "0.01kHz");
        }
    }

    #[test]
    fn ut803_alt_bit_picks_the_temperature_row() {
        let c = ut803_payload(&[0, 0, 2, 5], 0, 0x4, 0x8, 0x0, 0x0);
        let f = ut803_payload(&[0, 0, 7, 7], 0, 0x4, 0x0, 0x0, 0x0);
        assert_eq!(ut803_spec(&c).unwrap().resolution, "1°C");
        assert_eq!(ut803_spec(&f).unwrap().resolution, "1°F");
    }

    /// The 600mV range is range 4 of the volts mode, with an input impedance
    /// of its own.
    #[test]
    fn ut803_600mv_has_its_own_input_impedance() {
        let proto = Ut80xProtocol::new_ut803();
        let impedance = |range| {
            let p = ut803_payload(&[1, 2, 3, 4], range, 0xB, 0x0, 0x0, 0x8);
            let m = parse_measurement_ut803(&p).unwrap();
            proto.mode_spec_info(&m).unwrap().input_impedance
        };
        assert_eq!(impedance(4), Some("About > 3000MΩ"));
        assert_eq!(impedance(0), Some("About 10MΩ"));
    }

    #[test]
    fn ut803_malformed_payload_has_no_spec() {
        let proto = Ut80xProtocol::new_ut803();
        let p = ut803_payload(&[1, 2, 3, 4], 0, 0xB, 0x0, 0x0, 0x8);
        let mut m = parse_measurement_ut803(&p).unwrap();
        assert!(proto.spec_info(&m).is_some());
        for payload in [vec![], p[..10].to_vec(), vec![0xFF; PACKET_LEN]] {
            m.raw_payload = payload;
            assert!(proto.spec_info(&m).is_none());
            assert!(proto.mode_spec_info(&m).is_none());
        }
    }

    // --- UT804 specs ------------------------------------------------------

    /// Why a UT804 reading has no row or no spec, and which readings that is.
    type Ut804NoSpec = (&'static str, fn(&Ut804Fields) -> bool);

    /// UT804 readings that take their table's mode data but no row.
    const UT804_MODE_SPEC_ONLY: &[Ut804NoSpec] = &[(
        "AC+DC V and current: the remarks add (1%+35 digits) to the AC table, a sum the manual does not print",
        |f| matches!(f.mode, 0x1 | 0x2 | 0x7 | 0x8 | 0x9) && f.coupling() == Some(Coupling::AcDc),
    )];

    /// UT804 readings the parser accepts that have no spec in the manual.
    const UT804_NO_SPEC: &[Ut804NoSpec] = &[
        ("power: no dial position, and no table", |f| f.mode == 0xE),
        (
            "AC or AC+DC mV: the manual gives the UT804 no AC mV function, and table B no 400mV row",
            |f| f.mode == 0x3 && matches!(f.coupling(), Some(Coupling::Ac | Coupling::AcDc)),
        ),
    ];

    /// Every mode, range, coupling, sign and AUTO bit the parser accepts
    /// without a report, as a packet and its reading.
    fn ut804_accepted_readings() -> Vec<(Vec<u8>, Measurement)> {
        ut804_layout_accepted_readings(Model::Ut804)
    }

    /// As [`ut804_accepted_readings`], read as `model`.
    fn ut804_layout_accepted_readings(model: Model) -> Vec<(Vec<u8>, Measurement)> {
        let mut readings = Vec::new();
        for mode in 0..=0xF {
            for range in 0..=0xF {
                for acdc in 0..=0x4 {
                    for status in [0x0, 0x1, 0x4, 0x5] {
                        let p = ut804_payload(&[1, 2, 3, 4, 0xA], range, mode, acdc, status);
                        if let (Ok(m), reports) =
                            crate::protocol::capture_reports(|| parse_ut804_layout(model, &p))
                            && reports.is_empty()
                        {
                            readings.push((p, m));
                        }
                    }
                }
            }
        }
        readings
    }

    /// Each reading resolves a spec, is listed as taking its table's mode
    /// data only, or is listed as having none; every row of every table is
    /// some reading's.
    #[test]
    fn ut804_every_reading_has_a_spec_or_is_listed() {
        let proto = Ut80xProtocol::new_ut804();
        let lists = [UT804_MODE_SPEC_ONLY, UT804_NO_SPEC];
        let mut rows_reached = std::collections::HashSet::new();
        let mut listed_reached = std::collections::HashSet::new();
        for (p, m) in ut804_accepted_readings() {
            let f = Ut804Fields::decode(&p).unwrap();
            let listed: Vec<(usize, &str)> = lists
                .iter()
                .enumerate()
                .flat_map(|(l, list)| list.iter().map(move |entry| (l, entry)))
                .filter(|(_, (_, hit))| hit(&f))
                .map(|(l, (why, _))| (l, *why))
                .collect();
            let has_mode_spec = proto.mode_spec_info(&m).is_some();
            match (proto.spec_row(&m), listed.as_slice()) {
                (Some(row), []) => {
                    assert!(std::ptr::eq(proto.spec_info(&m).unwrap(), &row.spec));
                    assert!(has_mode_spec);
                    rows_reached.insert(std::ptr::from_ref(row));
                }
                (None, [(l, why)]) => {
                    assert!(proto.spec_info(&m).is_none());
                    // The first list keeps the mode data, the second has none.
                    assert_eq!(has_mode_spec, *l == 0, "{} {p:02X?}: {why}", m.mode);
                    listed_reached.insert(*why);
                }
                (Some(_), _) => panic!("{} {p:02X?}: has a spec, yet is listed", m.mode),
                (None, _) => panic!("{} {p:02X?}: no spec, and not listed once", m.mode),
            }
        }
        for (why, _) in lists.iter().flat_map(|list| list.iter()) {
            assert!(listed_reached.contains(why), "no reading is {why}");
        }
        for table in specs_ut804::ALL {
            for row in table.ranges {
                assert!(
                    rows_reached.contains(&std::ptr::from_ref(row)),
                    "{} / {} is no reading's",
                    table.name,
                    row.label
                );
            }
        }
    }

    /// A row carries the range label the parser gives the reading. The
    /// continuity and diode rows are labelled by a symbol.
    #[test]
    fn ut804_rows_carry_the_readings_range_label() {
        let proto = Ut80xProtocol::new_ut804();
        for (p, m) in ut804_accepted_readings() {
            let Some(row) = proto.spec_row(&m) else {
                continue;
            };
            if m.range_label.is_empty() || row.label.ends_with("symbol)") {
                continue;
            }
            assert_eq!(row.label, m.range_label, "{} {p:02X?}", m.mode);
        }
    }

    /// A DC table answers only DC readings, and an AC table AC and AC+DC
    /// ones, by the coupling nibble; the other tables answer readings with
    /// no coupling.
    #[test]
    fn ut804_tables_match_the_readings_coupling() {
        let proto = Ut80xProtocol::new_ut804();
        for (p, m) in ut804_accepted_readings() {
            let Some((table, _)) = proto.spec_table(&m) else {
                continue;
            };
            let coupling = Ut804Fields::decode(&p).unwrap().coupling();
            let fits = match table.name {
                "A. DC Voltage" | "C. DC Current" => coupling == Some(Coupling::Dc),
                "B. AC Voltage (AC+DC measurement is available)"
                | "D. AC Current (AC+DC measurement is available)" => {
                    matches!(coupling, Some(Coupling::Ac | Coupling::AcDc))
                }
                _ => coupling.is_none(),
            };
            assert!(fits, "{} {p:02X?}: {} for {coupling:?}", m.mode, table.name);
        }
    }

    /// A row's resolution is in the reading's unit, prefix aside: a row of
    /// another quantity (continuity for diode, °F for °C) resolves in
    /// another unit.
    #[test]
    fn ut804_rows_resolve_in_the_readings_unit() {
        use crate::transform::si_prefix;
        let proto = Ut80xProtocol::new_ut804();
        for (p, m) in ut804_accepted_readings() {
            let Some(row) = proto.spec_row(&m) else {
                continue;
            };
            let unit = row
                .spec
                .resolution
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            assert_eq!(
                si_prefix(unit).0,
                si_prefix(&m.unit).0,
                "{} {p:02X?}: row {} resolves in {}",
                m.mode,
                row.label,
                row.spec.resolution
            );
        }
    }

    fn ut804_table_name(p: &[u8]) -> Option<&'static str> {
        let m = parse_measurement_ut804(p).unwrap();
        let (table, _) = Ut80xProtocol::new_ut804().spec_table(&m)?;
        Some(table.name)
    }

    fn ut804_spec(p: &[u8]) -> Option<&'static SpecInfo> {
        let m = parse_measurement_ut804(p).unwrap();
        Ut80xProtocol::new_ut804().spec_info(&m)
    }

    /// DC V and AC V share range 4, 1000V, in their own tables. AC+DC takes
    /// the AC table's mode data, whose remarks give its adder, but no row.
    #[test]
    fn ut804_coupling_picks_the_volts_table() {
        let volts = |acdc| ut804_payload(&[0, 2, 3, 0, 0], 4, 0x2, acdc, 0x0);
        assert_eq!(ut804_table_name(&volts(2)), Some("A. DC Voltage"));
        assert_eq!(
            ut804_spec(&volts(2)).unwrap().accuracy[0].accuracy,
            "0.1%+8"
        );
        let ac = "B. AC Voltage (AC+DC measurement is available)";
        assert_eq!(ut804_table_name(&volts(1)), Some(ac));
        assert_eq!(ut804_spec(&volts(1)).unwrap().accuracy[0].accuracy, "1%+30");

        let acdc = parse_measurement_ut804(&volts(3)).unwrap();
        let proto = Ut80xProtocol::new_ut804();
        assert_eq!(ut804_table_name(&volts(3)), Some(ac));
        assert!(proto.spec_info(&acdc).is_none());
        let notes = proto.mode_spec_info(&acdc).unwrap().notes;
        assert!(notes.iter().any(|n| n.contains("AC+DC")), "{notes:?}");
    }

    #[test]
    fn ut804_sign_bit_picks_duty_over_frequency() {
        let hz = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0xC, 0, 0x0);
        let duty = ut804_payload(&[1, 2, 3, 4, 0xA], 2, 0xC, 0, 0x4);
        assert_eq!(ut804_spec(&hz).unwrap().resolution, "0.0001kHz");
        assert_eq!(ut804_table_name(&duty), Some("J. Duty Cycle"));
    }

    /// DC mV is A's 400mV row, with its own input impedance; AC mV has no
    /// row to take.
    #[test]
    fn ut804_millivolts_take_the_400mv_row_on_dc_only() {
        let proto = Ut80xProtocol::new_ut804();
        let dc = parse_measurement_ut804(&ut804_payload(&[1, 1, 1, 3, 7], 0, 0x3, 0, 0x0));
        let dc = dc.unwrap();
        assert_eq!(proto.spec_info(&dc).unwrap().resolution, "0.01mV");
        assert_eq!(
            proto.mode_spec_info(&dc).unwrap().input_impedance,
            Some("About 2.5GΩ")
        );
        let ac = ut804_payload(&[1, 1, 1, 3, 7], 0, 0x3, 1, 0x0);
        assert_eq!(ut804_table_name(&ac), None);
    }

    #[test]
    fn ut804_malformed_payload_has_no_spec() {
        let proto = Ut80xProtocol::new_ut804();
        let p = ut804_payload(&[1, 2, 3, 4, 0xA], 1, 0x1, 2, 0x0);
        let mut m = parse_measurement_ut804(&p).unwrap();
        assert!(proto.spec_info(&m).is_some());
        for payload in [vec![], p[..10].to_vec(), vec![0xFF; PACKET_LEN]] {
            m.raw_payload = payload;
            assert!(proto.spec_info(&m).is_none());
            assert!(proto.mode_spec_info(&m).is_none());
        }
    }

    // --- UT71 and VC9x0 specs ----------------------------------------------

    /// Why a UT71 or VC9x0 reading has no row or no spec, and which readings
    /// that is.
    type HandheldNoSpec = (&'static str, fn(&Ut804Fields) -> bool);

    /// What a handheld model's spec coverage is expected to be.
    struct HandheldSpecs {
        model: Model,
        /// Readings with no spec at all, tried before `mode_spec_only`.
        no_spec: &'static [HandheldNoSpec],
        /// Readings that take their table's mode data but no row.
        mode_spec_only: &'static [HandheldNoSpec],
        /// Rows no reading reaches, as (table, row label, why).
        unreached: &'static [(&'static str, &'static str, &'static str)],
    }

    /// The UT71 readings that take their table's mode data but no row, on
    /// every UT71 entry.
    const UT71_MODE_SPEC_ONLY: &[HandheldNoSpec] = &[
        (
            "AC+DC V and current: the remarks add (1%+35 digits) to the AC table, a sum the manual does not print",
            |f| f.coupling() == Some(Coupling::AcDc),
        ),
        (
            "the 4000-count display: the manual prints the full display's figures only",
            |f| f.count_mode() == Some(CountMode::Count4000),
        ),
        (
            "an overload or LO: the packet does not say which display it came from",
            |f| f.count_mode().is_none(),
        ),
    ];

    /// UT71 readings with no table, on every UT71 entry.
    const UT71_NO_SPEC: &[HandheldNoSpec] = &[
        ("duty cycle: the frequency table prints none", |f| f.duty()),
        (
            "AC or AC+DC mV: no UT71 document has an AC mV function",
            |f| f.mode == 0x3 && matches!(f.coupling(), Some(Coupling::Ac | Coupling::AcDc)),
        ),
    ];

    const UT71CDE_SPECS: HandheldSpecs = HandheldSpecs {
        model: Model::Ut71Cde,
        no_spec: UT71_NO_SPEC,
        mode_spec_only: UT71_MODE_SPEC_ONLY,
        unreached: &[
            (
                "L. Power Measurement (UT71E only)",
                "VA POWER 2500W",
                "the VA display is a secondary one, which no packet carries",
            ),
            (
                "L. Power Measurement (UT71E only)",
                "Cosφ POWER 0 ~ 1",
                "the cos φ display is a secondary one, which no packet carries",
            ),
        ],
    };

    const UT71A_SPECS: HandheldSpecs = HandheldSpecs {
        model: Model::Ut71A,
        no_spec: &[
            UT71_NO_SPEC[0],
            UT71_NO_SPEC[1],
            (
                "temperature, 4-20 mA and power: tables J-L are not the UT71A's",
                |f| matches!(f.mode, 0x6 | 0xD | 0xE | 0xF),
            ),
        ],
        mode_spec_only: UT71_MODE_SPEC_ONLY,
        unreached: &[],
    };

    const UT71B_SPECS: HandheldSpecs = HandheldSpecs {
        model: Model::Ut71B,
        no_spec: &[
            UT71_NO_SPEC[0],
            UT71_NO_SPEC[1],
            ("power: table L is the UT71E's", |f| f.mode == 0xE),
        ],
        mode_spec_only: UT71_MODE_SPEC_ONLY,
        unreached: &[],
    };

    const VC920_SPECS: HandheldSpecs = HandheldSpecs {
        model: Model::Vc920,
        no_spec: &[
            (
                "duty cycle: its row prints neither resolution nor accuracy",
                |f| f.duty(),
            ),
            (
                "AC or AC+DC mV: no Voltcraft manual has an AC mV function",
                |f| f.mode == 0x3 && matches!(f.coupling(), Some(Coupling::Ac | Coupling::AcDc)),
            ),
        ],
        mode_spec_only: &[
            ("continuity: only a remark of the Ω table covers it", |f| {
                f.mode == 0xA
            }),
            ("°F: the temperature table is °C only", |f| f.mode == 0xD),
            (
                "frequency ranges 0 and 1 (40Hz, 400Hz): the table starts at 4kHz",
                |f| f.mode == 0xC && f.range <= 1,
            ),
            (
                "AC+DC V and current: the remarks add (1%+30 digits) to the AC table, a sum the manual does not print",
                |f| f.coupling() == Some(Coupling::AcDc),
            ),
            (
                "an overload or LO: the packet does not say which display it came from",
                |f| f.count_mode().is_none(),
            ),
            (
                "AC V 400V and diode on the 4000-count display: their rows print nothing for it",
                |f| {
                    f.count_mode() == Some(CountMode::Count4000)
                        && (f.mode == 0xB
                            || (matches!(f.mode, 0x1 | 0x2)
                                && f.coupling() == Some(Coupling::Ac)
                                && f.range == 3))
                },
            ),
            (
                "AC V 40V and 750V on the 4000-count display: their rows print only Not specified for it",
                |f| {
                    f.count_mode() == Some(CountMode::Count4000)
                        && matches!(f.mode, 0x1 | 0x2)
                        && f.coupling() == Some(Coupling::Ac)
                        && matches!(f.range, 2 | 4)
                },
            ),
            ("capacitance 40mF: its row prints only Not specified", |f| {
                f.mode == 0x5 && f.range == 7
            }),
        ],
        unreached: &[
            (
                "Duty Cycle",
                "10Hz - 2kHz",
                "duty readings have no spec: the row prints neither resolution nor accuracy",
            ),
            (
                "Capacity",
                "40mF",
                "40mF readings take the table's mode data only: the row prints only Not specified",
            ),
        ],
    };

    /// The protocol for handheld `model`.
    fn handheld_protocol(model: Model) -> Ut80xProtocol {
        let i = HANDHELDS.iter().position(|&m| m == model).unwrap();
        handheld_protocols().into_iter().nth(i).unwrap()
    }

    /// Every mode, range, coupling, sign and AUTO bit `model`'s parser
    /// accepts without a report, on the full display, on the 4000-count one
    /// and as an overload, as a packet and its reading.
    fn handheld_accepted_readings(model: Model) -> Vec<(Vec<u8>, Measurement)> {
        let digits = [[1, 2, 3, 4, 5], [1, 2, 3, 4, 0xA], [0xA, 0xA, 0, 0xC, 0xA]];
        let mut readings = Vec::new();
        for digits in &digits {
            for mode in 0..=0xF {
                for range in 0..=0xF {
                    for acdc in 0..=0x4 {
                        for status in [0x0, 0x1, 0x4, 0x5] {
                            let p = ut804_payload(digits, range, mode, acdc, status);
                            if let (Ok(m), reports) =
                                crate::protocol::capture_reports(|| parse_ut804_layout(model, &p))
                                && reports.is_empty()
                            {
                                readings.push((p, m));
                            }
                        }
                    }
                }
            }
        }
        readings
    }

    /// The coupling the parser reads a packet with: none for the UT71D's
    /// 4-20 mA % packet that keeps AC mA's.
    fn handheld_coupling(model: Model, f: &Ut804Fields) -> Option<Coupling> {
        if loop_percent_keeps_ac(model, f.mode, f.acdc) {
            None
        } else {
            f.coupling()
        }
    }

    /// Each reading resolves a row, is listed as taking its table's mode data
    /// only, or is listed as having no spec; the table it gets is on the
    /// sheet; every row of the sheet is some reading's, but the ones listed
    /// as unreached, which none is.
    fn assert_handheld_coverage(case: &HandheldSpecs) {
        let proto = handheld_protocol(case.model);
        let sheet = proto.spec_sheet();
        let lists = [case.no_spec, case.mode_spec_only];
        let mut rows_reached = std::collections::HashSet::new();
        let mut listed_reached = std::collections::HashSet::new();
        for (p, m) in handheld_accepted_readings(case.model) {
            let f = Ut804Fields::decode(&p).unwrap();
            // The first entry that names the reading, no-spec entries first.
            let listed = lists.iter().enumerate().find_map(|(l, list)| {
                list.iter()
                    .find(|(_, hit)| hit(&f))
                    .map(|(why, _)| (l, *why))
            });
            let mode_spec = proto.mode_spec_info(&m);
            if let Some(mode) = mode_spec {
                assert!(
                    sheet.iter().any(|t| std::ptr::eq(t.mode, mode)),
                    "{} {p:02X?}: its table is not on the sheet",
                    m.mode
                );
            }
            match (proto.spec_row(&m), listed) {
                (Some(row), None) => {
                    let spec = proto.spec_info(&m);
                    assert!(spec.is_some(), "{} {p:02X?}: a row, no spec", m.mode);
                    // A VC920 reading shows its own display's view of the row.
                    let expected = match case.model {
                        Model::Vc920 => f
                            .count_mode()
                            .and_then(|counts| specs_vc920::count_mode_spec(row, counts)),
                        _ => Some(&row.spec),
                    };
                    assert!(
                        expected.is_some_and(|e| std::ptr::eq(spec.unwrap(), e)),
                        "{} {p:02X?}: not its row's spec",
                        m.mode
                    );
                    assert!(mode_spec.is_some());
                    rows_reached.insert(std::ptr::from_ref(&row.spec));
                }
                (None, Some((l, why))) => {
                    assert!(proto.spec_info(&m).is_none(), "{} {p:02X?}: {why}", m.mode);
                    // The second list keeps the mode data, the first has none.
                    assert_eq!(mode_spec.is_some(), l == 1, "{} {p:02X?}: {why}", m.mode);
                    listed_reached.insert(why);
                }
                (Some(row), Some((_, why))) => {
                    panic!("{} {p:02X?}: row {}, yet listed: {why}", m.mode, row.label)
                }
                (None, None) => panic!("{} {p:02X?}: no row, and not listed", m.mode),
            }
        }
        for (why, _) in lists.iter().flat_map(|list| list.iter()) {
            assert!(listed_reached.contains(why), "no reading is {why}");
        }
        for table in &sheet {
            for row in &table.rows {
                let unreached = case
                    .unreached
                    .iter()
                    .find(|(name, label, _)| (*name, *label) == (table.name, row.label));
                let reached = rows_reached.contains(&std::ptr::from_ref(row.spec));
                match unreached {
                    Some((.., why)) => assert!(!reached, "{} / {}: {why}", table.name, row.label),
                    None => assert!(reached, "{} / {} is no reading's", table.name, row.label),
                }
            }
        }
    }

    /// Row labels that name no range: the manuals' continuity and diode
    /// symbols, and the VC920's diode row.
    const SYMBOL_LABELS: &[&str] = &["•)))", "▶|", "Diode test"];

    /// A row carries the range label the parser gives the reading.
    fn assert_handheld_rows_carry_range_labels(model: Model) {
        let proto = handheld_protocol(model);
        for (p, m) in handheld_accepted_readings(model) {
            let Some(row) = proto.spec_row(&m) else {
                continue;
            };
            if m.range_label.is_empty() || SYMBOL_LABELS.contains(&row.label) {
                continue;
            }
            // The VC920's 750V label goes by AC V's code (`Model::range_label`),
            // the table by the coupling, so on range 4 a volts code that
            // disagrees with its coupling has the other table's full scale.
            // The meters seen send code 1 for DC V, 2 for AC V (ut71 spec
            // §3.2, §3.3).
            let f = Ut804Fields::decode(&p).unwrap();
            let code_is_ac = f.mode == 0x2;
            let coupling_is_ac = f.coupling() != Some(Coupling::Dc);
            let volts = matches!(f.mode, 0x1 | 0x2);
            if model == Model::Vc920 && volts && f.range == 4 && code_is_ac != coupling_is_ac {
                continue;
            }
            assert_eq!(row.label, m.range_label, "{} {p:02X?}", m.mode);
        }
    }

    /// A DC table answers only DC readings, and an AC table AC and AC+DC
    /// ones; the other tables answer readings with no coupling.
    fn assert_handheld_tables_match_coupling(model: Model) {
        let proto = handheld_protocol(model);
        for (p, m) in handheld_accepted_readings(model) {
            let Some((table, _)) = proto.spec_table(&m) else {
                continue;
            };
            let coupling = handheld_coupling(model, &Ut804Fields::decode(&p).unwrap());
            let fits = match table.name {
                "A. DC Voltage" | "C. DC Current" | "DC / V" | "DC / A" => {
                    coupling == Some(Coupling::Dc)
                }
                "B. AC Voltage (AC+DC measurement is available)"
                | "D. AC Current (AC+DC measurement is available)"
                | "AC / V"
                | "AC / A" => matches!(coupling, Some(Coupling::Ac | Coupling::AcDc)),
                _ => coupling.is_none(),
            };
            assert!(fits, "{} {p:02X?}: {} for {coupling:?}", m.mode, table.name);
        }
    }

    /// The resolution a reading is given is in its unit, prefix aside: a row
    /// of another quantity (continuity for diode, °F for °C) resolves in
    /// another unit.
    fn assert_handheld_rows_resolve_in_the_readings_unit(model: Model) {
        use crate::transform::si_prefix;
        let proto = handheld_protocol(model);
        for (p, m) in handheld_accepted_readings(model) {
            let Some(spec) = proto.spec_info(&m).filter(|s| !s.resolution.is_empty()) else {
                continue;
            };
            let unit = spec
                .resolution
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            assert_eq!(
                si_prefix(unit).0,
                si_prefix(&m.unit).0,
                "{} {p:02X?}: resolves in {}",
                m.mode,
                spec.resolution
            );
        }
    }

    #[test]
    fn ut71_every_reading_has_a_spec_or_is_listed() {
        assert_handheld_coverage(&UT71A_SPECS);
        assert_handheld_coverage(&UT71B_SPECS);
        assert_handheld_coverage(&UT71CDE_SPECS);
    }

    #[test]
    fn ut71_rows_carry_the_readings_range_label() {
        assert_handheld_rows_carry_range_labels(Model::Ut71A);
        assert_handheld_rows_carry_range_labels(Model::Ut71B);
        assert_handheld_rows_carry_range_labels(Model::Ut71Cde);
    }

    #[test]
    fn ut71_tables_match_the_readings_coupling() {
        assert_handheld_tables_match_coupling(Model::Ut71A);
        assert_handheld_tables_match_coupling(Model::Ut71B);
        assert_handheld_tables_match_coupling(Model::Ut71Cde);
    }

    #[test]
    fn ut71_rows_resolve_in_the_readings_unit() {
        assert_handheld_rows_resolve_in_the_readings_unit(Model::Ut71A);
        assert_handheld_rows_resolve_in_the_readings_unit(Model::Ut71B);
        assert_handheld_rows_resolve_in_the_readings_unit(Model::Ut71Cde);
    }

    /// The same bytes take each model's own column: DC V range 1 is the
    /// UT71A's and UT71B's 2V row and the UT71C/D/E's 4V row, at their own
    /// accuracies.
    #[test]
    fn each_ut71_reads_its_own_column() {
        let p = ut804_payload(&[0, 1, 2, 3, 4], 1, 0x1, 0, 0x1);
        for (model, label, accuracy) in [
            (Model::Ut71A, "2V", "0.1%+8"),
            (Model::Ut71B, "2V", "0.08%+5"),
            (Model::Ut71Cde, "4V", "0.05%+5"),
        ] {
            let m = parse_ut804_layout(model, &p).unwrap();
            let row = handheld_protocol(model).spec_row(&m).unwrap();
            assert_eq!(row.label, label, "{model:?}");
            assert_eq!(row.spec.accuracy[0].accuracy, accuracy, "{model:?}");
        }
    }

    /// The UT71D's DC V on the 4V range (#22, `tests/golden/ut71cde/`): on
    /// the full display it takes table A's 4V row; with the fifth digit
    /// blank, the 4000-count display, table A's mode data only.
    #[test]
    fn a_ut71_reading_on_the_4000_count_display_takes_no_row() {
        let full = [
            0xB0, 0xB0, 0xB0, 0xB0, 0x31, 0x31, 0x31, 0xB0, 0x31, 0x0D, 0x8A,
        ];
        let count4000 = [
            0xB0, 0xB0, 0xB0, 0xB0, 0xBA, 0x31, 0x31, 0xB0, 0x31, 0x0D, 0x8A,
        ];
        let proto = Ut80xProtocol::new_ut71cde();
        let full = proto.parse_payload(&full).unwrap();
        let count4000 = proto.parse_payload(&count4000).unwrap();
        assert_eq!(full.range_label, count4000.range_label);
        assert_eq!(
            proto.spec_info(&full).map(|s| s.resolution),
            Some("0.0001V")
        );
        assert!(proto.spec_info(&count4000).is_none());
        let table = |m| proto.spec_table(m).map(|(t, _)| t.name);
        assert_eq!(table(&count4000), Some("A. DC Voltage"));
        assert_eq!(table(&full), table(&count4000));
    }

    #[test]
    fn vc920_every_reading_has_a_spec_or_is_listed() {
        assert_handheld_coverage(&VC920_SPECS);
    }

    #[test]
    fn vc920_rows_carry_the_readings_range_label() {
        assert_handheld_rows_carry_range_labels(Model::Vc920);
    }

    #[test]
    fn vc920_tables_match_the_readings_coupling() {
        assert_handheld_tables_match_coupling(Model::Vc920);
    }

    #[test]
    fn vc920_rows_resolve_in_the_readings_unit() {
        assert_handheld_rows_resolve_in_the_readings_unit(Model::Vc920);
    }

    /// The VC920's spec for `digits` on mode `mode`, range `range` and
    /// coupling `acdc`, with its row.
    fn vc920_spec(
        digits: &[u8; 5],
        range: u8,
        mode: u8,
        acdc: u8,
    ) -> (Option<&'static SpecInfo>, Option<&'static RangeSpec>) {
        let p = ut804_payload(digits, range, mode, acdc, 0x1);
        let m = parse_ut804_layout(Model::Vc920, &p).unwrap();
        let proto = Ut80xProtocol::new_vc920();
        (proto.spec_info(&m), proto.spec_row(&m))
    }

    const FULL: [u8; 5] = [0, 1, 2, 3, 4];
    const COUNT4000: [u8; 5] = [0, 1, 2, 3, 0xA];

    /// A spec's bands as the panel lists them, label and figure.
    fn bands(spec: &SpecInfo) -> Vec<(Option<&str>, &str)> {
        (spec.accuracy.iter())
            .map(|b| (b.freq_range, b.accuracy))
            .collect()
    }

    /// AC V's 4V row prints eight sub-rows in each column: the full display
    /// lists the "40.000" ones with the resolution, the 4000-count display
    /// the "4.000" ones without it, its three cells that span two sub-rows
    /// each one band; neither keeps the column heading. DC V's 4V row is one
    /// band a display.
    #[test]
    fn a_vc920_reading_shows_its_own_displays_bands() {
        let (full, row) = vc920_spec(&FULL, 1, 0x2, 1);
        let (full, row) = (full.unwrap(), row.unwrap());
        let count4000 = vc920_spec(&COUNT4000, 1, 0x2, 1).0.unwrap();
        assert_eq!(row.label, "4V");
        assert_eq!(full.resolution, "0.0001V");
        assert_eq!(
            bands(full),
            [
                (Some("45Hz~1kHz"), "0.5%+40"),
                (Some("1kHz~10kHz"), "2%+40"),
                (Some("10kHz~120kHz, 10 - 15% of MR"), "6%+40"),
                (Some("10kHz~120kHz, 15 - 100% of MR"), "3%+40"),
                (Some("120kHz~250kHz, 10 - 30% of MR"), "10%+40"),
                (Some("120kHz~250kHz, 30 - 100% of MR"), "7%+50"),
                (Some("250kHz~400kHz, 10 - 30% of MR"), "15%+40"),
                (Some("30 - 100% of MR"), "12%+50"),
            ]
        );
        assert_eq!(count4000.resolution, "");
        assert_eq!(
            bands(count4000),
            [
                (Some("45Hz~1kHz (4000 counts)"), "0.5%+10"),
                (Some("1kHz~10kHz (4000 counts)"), "1.5%+10"),
                (Some("10kHz~120kHz (4000 counts)"), "4%+8"),
                (Some("120kHz~250kHz (4000 counts)"), "5%+10"),
                // The last sub-row's frequency cell is printed empty.
                (
                    Some("250kHz~400kHz, 10 - 30% of MR (4000 counts)"),
                    "12%+20"
                ),
                (Some("30 - 100% of MR (4000 counts)"), "12%+20"),
            ]
        );
        let (full, _) = vc920_spec(&FULL, 1, 0x1, 2);
        assert_eq!(full.map(bands), Some(vec![(None, "0.08%+10")]));
        let (count4000, _) = vc920_spec(&COUNT4000, 1, 0x1, 2);
        let count4000 = count4000.unwrap();
        assert_eq!(bands(count4000), [(Some("(4000 counts)"), "0.2%+5")]);
        assert_eq!(count4000.resolution, "");
    }

    /// Every view lists only figures of its own column, the 4000-count
    /// column's marked as such, none under a column heading, and "Not
    /// specified" after every figure; it has the row's resolution, but for
    /// the 4000-count column of a row that prints both.
    #[test]
    fn vc920_views_list_their_own_column_relabelled() {
        for table in specs_vc920::ALL {
            for row in table.ranges {
                let printed = |heading: &str| -> Vec<&str> {
                    (row.spec.accuracy.iter())
                        .filter(|b| b.freq_range.unwrap().starts_with(heading))
                        .map(|b| b.accuracy)
                        .collect()
                };
                let full_printed = !printed("40.000").is_empty();
                for counts in [CountMode::Full, CountMode::Count4000] {
                    let what = format!("{} / {}: {counts:?}", table.name, row.label);
                    let Some(spec) = specs_vc920::count_mode_spec(row, counts) else {
                        continue;
                    };
                    if std::ptr::eq(spec, &row.spec) {
                        assert!(row.spec.accuracy.is_empty(), "{what}");
                        continue;
                    }
                    // Ω prints the 4000-count column alone.
                    let column = if full_printed {
                        counts
                    } else {
                        CountMode::Count4000
                    };
                    let (heading, marked, resolution) = match column {
                        CountMode::Full => ("40.000", false, row.spec.resolution),
                        CountMode::Count4000 if full_printed => ("4.000", true, ""),
                        CountMode::Count4000 => ("4.000", true, row.spec.resolution),
                    };
                    assert_eq!(spec.resolution, resolution, "{what}");
                    let figures = printed(heading);
                    for (label, figure) in bands(spec) {
                        let label = label.unwrap_or_default();
                        assert!(
                            !label.starts_with("40.000") && !label.starts_with("4.000"),
                            "{what}: {label:?}"
                        );
                        assert_eq!(
                            label.ends_with("(4000 counts)"),
                            marked,
                            "{what}: {label:?}"
                        );
                        assert!(
                            figures.contains(&figure),
                            "{what}: {figure} is not its column's"
                        );
                    }
                    let specified = (spec.accuracy.iter())
                        .take_while(|b| b.accuracy != "Not specified")
                        .count();
                    assert!(specified > 0, "{what}: no figure first");
                    let rest = &spec.accuracy[specified..];
                    assert!(rest.iter().all(|b| b.accuracy == "Not specified"), "{what}");
                }
            }
        }
    }

    /// "Not specified" goes after the figures, and a display whose bands are
    /// all "Not specified" takes the table's mode data only, as one that
    /// prints nothing does (AC V 400V at 4000 counts).
    #[test]
    fn vc920_not_specified_goes_last_or_takes_mode_data_only() {
        let (full, _) = vc920_spec(&FULL, 4, 0x2, 1);
        assert_eq!(
            full.map(bands),
            Some(vec![
                (Some("45Hz~1kHz"), "2%+40"),
                (Some("1kHz~5kHz"), "6%+40"),
                (Some("5kHz~10kHz"), "12%+40"),
                (Some("10kHz~250kHz"), "Not specified"),
            ])
        );
        let proto = Ut80xProtocol::new_vc920();
        for (digits, range, mode, acdc, table) in [
            (COUNT4000, 2, 0x2, 1, "AC / V"),
            (COUNT4000, 3, 0x2, 1, "AC / V"),
            (COUNT4000, 4, 0x2, 1, "AC / V"),
            (FULL, 7, 0x5, 0, "Capacity"),
            (COUNT4000, 7, 0x5, 0, "Capacity"),
        ] {
            let p = ut804_payload(&digits, range, mode, acdc, 0x1);
            let m = parse_ut804_layout(Model::Vc920, &p).unwrap();
            assert!(proto.spec_info(&m).is_none(), "{p:02X?}");
            assert_eq!(proto.spec_table(&m).map(|(t, _)| t.name), Some(table));
        }
    }

    /// Resistance is fixed at 4000 counts, its one column and resolution
    /// that display's: on either display, the 4000-count view with the
    /// printed resolution.
    #[test]
    fn vc920_ohms_show_the_4000_count_column_with_its_resolution() {
        for digits in [FULL, COUNT4000] {
            let (spec, row) = vc920_spec(&digits, 1, 0x4, 0);
            let (spec, row) = (spec.unwrap(), row.unwrap());
            assert!(!std::ptr::eq(spec, &row.spec));
            assert_eq!(spec.resolution, "0.1Ω");
            assert_eq!(bands(spec), [(Some("(4000 counts)"), "0.8%+20")]);
        }
    }

    /// Frequency on ranges 0 and 1 (the table starts at 4kHz) and °F (the
    /// table is °C) take their table's mode data only.
    #[test]
    fn vc920_unlisted_frequency_ranges_and_fahrenheit_take_mode_data_only() {
        let proto = Ut80xProtocol::new_vc920();
        for (range, mode, table) in [
            (0, 0xC, "Frequency"),
            (1, 0xC, "Frequency"),
            (0, 0xD, "Temperature"),
        ] {
            let p = ut804_payload(&FULL, range, mode, 0, 0x1);
            let m = parse_ut804_layout(Model::Vc920, &p).unwrap();
            assert!(proto.spec_info(&m).is_none(), "{p:02X?}");
            assert_eq!(proto.spec_table(&m).map(|(t, _)| t.name), Some(table));
        }
    }

    /// Every VC920 reading passes the check the golden readings go through
    /// (`protocol::assert_spec_on_sheet`), its views included: the VC920 has
    /// no golden fixture yet.
    #[test]
    fn vc920_readings_pass_the_golden_spec_check() {
        let proto = handheld_protocol(Model::Vc920);
        let mut reached = false;
        for (p, m) in handheld_accepted_readings(Model::Vc920) {
            let by = format!("vc920 {p:02X?}");
            reached |= crate::protocol::assert_spec_on_sheet(&proto, &m, &by);
        }
        assert!(reached);
    }

    /// The UT71E's W position takes table L's power row, the one the packet's
    /// watts are.
    #[test]
    fn ut71e_power_takes_the_power_row() {
        let p = ut804_payload(&[0, 1, 2, 3, 4], 0, 0xE, 0, 0x0);
        let m = parse_ut804_layout(Model::Ut71Cde, &p).unwrap();
        let proto = Ut80xProtocol::new_ut71cde();
        let row = proto.spec_row(&m).unwrap();
        assert_eq!(row.label, "POWER 2500W");
        assert_eq!(row.spec.resolution, "0.1W");
    }

    // --- Detection (crate::detect) ---------------------------------------

    /// A packet does not name its model, and the UT804 is heard at the
    /// CH9325's 2400 baud start-up rate, so any whole packet is a UT804.
    #[test]
    fn a_whole_packet_is_recognised_as_a_ut804() {
        let recognise = FINGERPRINT.recognise;
        let mut buf = ISSUE16_OPEN_LEADS[3..].to_vec();
        assert_eq!(recognise(&buf, &Probing::default()), None);
        buf.extend_from_slice(&ISSUE16_MINUS_0_0008);
        assert_eq!(
            recognise(&buf, &Probing::default()),
            Some(Evidence::Model {
                device: &devices::UT804,
                reported_name: None,
            })
        );
    }

    /// Whether a UT71 or VC9x0 sets the UT804's parity bit is open (ut71
    /// spec §6): a packet with bit 7 clear throughout, CR LF as `0D 0A`, is
    /// still claimed as a UT804, which reads it as one.
    #[test]
    fn a_packet_without_parity_is_recognised_as_a_ut804() {
        // DC V 12.345 on range 2, AUTO: every nibble as 0x30 | n.
        let packet = [
            0x31, 0x32, 0x33, 0x34, 0x35, 0x32, 0x31, 0x30, 0x31, 0x0D, 0x0A,
        ];
        assert!(packet.iter().all(|b| b & 0x80 == 0));
        assert_eq!(
            (FINGERPRINT.recognise)(&packet, &Probing::default()),
            Some(Evidence::Model {
                device: &devices::UT804,
                reported_name: None,
            })
        );
        let m = parse_ut804_layout(Model::Ut71Cde, &packet).unwrap();
        assert_eq!(m.display_raw.as_deref(), Some("12.345"));
        assert_eq!(m.mode, "DC V");
    }

    /// The list holds exactly the labels of the readings each model's parser
    /// accepts without a report.
    #[test]
    fn the_listed_labels_are_the_accepted_readings() {
        use crate::text::TextKind;
        let all = crate::text::listed();
        let models = [
            Model::Ut803,
            Model::Ut804,
            Model::Ut71A,
            Model::Ut71B,
            Model::Ut71Cde,
            Model::Vc920,
        ];
        for model in models {
            let readings = match model {
                Model::Ut803 => ut803_accepted_readings(),
                _ => ut804_layout_accepted_readings(model),
            };
            let mut read = std::collections::BTreeSet::new();
            for (_, m) in readings {
                crate::protocol::assert_units_walked(&m);
                crate::protocol::assert_digits_spell_value(&m);
                read.insert((TextKind::Mode, m.mode.to_string()));
                if !m.range_label.is_empty() {
                    read.insert((TextKind::Range, m.range_label.to_string()));
                }
            }
            let kinds = [TextKind::Mode, TextKind::Range, TextKind::Aux];
            assert_eq!(all.of_device(model.report_id(), &kinds), read, "{model:?}");
        }
    }
}
