//! AiLink's challenge/response handshake: the frames, their checksum, the
//! TEA cipher and judging what the meter sends back
//! (`docs/research/ailink/reverse-engineered-protocol.md` §3.2, §3.3).
//!
//! Bytes only: the Bluetooth transport writes the challenge and reads the
//! meter's frames back (`transport/ble/ailink.rs`).

use super::ID;
use crate::protocol::unrecognised::report_unknown;
use log::debug;
use std::time::Duration;

/// A handshake frame: `A6 11`, its kind, 16 bytes and the checksum, with no
/// `6A` end byte (§3.2).
pub(crate) const FRAME_LEN: usize = 20;
/// An A6 (BLE-module) frame's first byte (§5.1).
const HEAD: u8 = 0xA6;
/// The length byte of both handshake frames: the kind and 16 bytes (§3.2).
const LEN: u8 = 0x11;
/// A challenge, from either side (§3.2 steps 1, 4).
const CHALLENGE: u8 = 0x23;
/// The answer to a challenge (§3.2 steps 3, 4).
const REPLY: u8 = 0x24;
/// The 16 bytes between the kind and the checksum (§3.2).
const DATA: std::ops::Range<usize> = 3..19;

/// How long the app waits for the meter's reply before it gives up (§3.2
/// step 2).
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// The challenge this driver sends: the app sends 16 random bytes 0-254
/// (§3.2), and these are among them. Fixed, so the log compares with the
/// spec's worked example by eye (§8.2).
const R: [u8; 16] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F,
];

/// The default key, without a licence entry: bytes
/// `69 4c 69 41 08 80 6b 6e da 22 c3 61 15 72 40 1e` as four little-endian
/// words (§3.3).
const KEY: [u32; 4] = [0x4169_4C69, 0x6E6B_8008, 0x61C3_22DA, 0x1E40_7215];
/// TEA's round constant and round count (§3.3).
const DELTA: u32 = 0x9E37_79B9;
const ROUNDS: usize = 32;

/// The 8-bit sum of a handshake frame's bytes 1 to len−2: what its last
/// byte holds (§3.2).
fn checksum(frame: &[u8]) -> u8 {
    frame[1..frame.len() - 1]
        .iter()
        .fold(0u8, |sum, b| sum.wrapping_add(*b))
}

/// A handshake frame of `kind` carrying `data` (§3.2).
fn frame(kind: u8, data: &[u8; 16]) -> [u8; FRAME_LEN] {
    let mut frame = [0u8; FRAME_LEN];
    frame[..3].copy_from_slice(&[HEAD, LEN, kind]);
    frame[DATA].copy_from_slice(data);
    frame[FRAME_LEN - 1] = checksum(&frame);
    frame
}

/// The challenge the transport writes first (§3.2 step 1, §8.2).
pub(crate) fn challenge() -> [u8; FRAME_LEN] {
    frame(CHALLENGE, &R)
}

/// One 8-byte TEA block, two little-endian words, encrypted under [`KEY`]:
/// 32 rounds, the sum starting at 0 (§3.3).
fn tea_block(block: &[u8]) -> [u8; 8] {
    let word =
        |at: usize| u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
    let (mut v0, mut v1) = (word(0), word(4));
    let [k0, k1, k2, k3] = KEY;
    let mut sum = 0u32;
    for _ in 0..ROUNDS {
        sum = sum.wrapping_add(DELTA);
        v0 = v0.wrapping_add(
            (v1 << 4).wrapping_add(k0) ^ v1.wrapping_add(sum) ^ (v1 >> 5).wrapping_add(k1),
        );
        v1 = v1.wrapping_add(
            (v0 << 4).wrapping_add(k2) ^ v0.wrapping_add(sum) ^ (v0 >> 5).wrapping_add(k3),
        );
    }
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&v0.to_le_bytes());
    out[4..].copy_from_slice(&v1.to_le_bytes());
    out
}

/// `encrypt16` under the default key: bytes 0-7 and 8-15 as two
/// independent TEA blocks (§3.3).
fn encrypt16(data: &[u8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&tea_block(&data[..8]));
    out[8..].copy_from_slice(&tea_block(&data[8..]));
    out
}

/// What a notification received during the handshake is.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Received {
    /// The meter's reply, our challenge encrypted under the default key
    /// (§3.2 step 3).
    Accepted,
    /// A reply that is not, already reported: the meter may use a licensed
    /// key (§3.3). The app disconnects (§3.2 step 5), and the HP-7200-APP
    /// dropped links whose handshake was not complete (§3.1).
    Mismatch,
    /// The meter's own challenge, with the answer to write (§3.2 step 4).
    Challenge([u8; FRAME_LEN]),
    /// No handshake frame: a reading, another A6 frame, a frame whose
    /// checksum fails.
    Other,
}

/// What `note` is to the handshake (§3.2).
///
/// Taken as a handshake frame when it is 20 bytes opening `A6 11 23` or
/// `A6 11 24` and its last byte is the checksum (§3.2, "Receive check").
pub(crate) fn judge(note: &[u8]) -> Received {
    let Ok(note) = <&[u8; FRAME_LEN]>::try_from(note) else {
        return Received::Other;
    };
    if note[..2] != [HEAD, LEN] || !matches!(note[2], CHALLENGE | REPLY) {
        return Received::Other;
    }
    if note[FRAME_LEN - 1] != checksum(note) {
        debug!("{ID}: handshake frame with a bad checksum: {note:02X?}");
        return Received::Other;
    }
    let mut data = [0u8; 16];
    data.copy_from_slice(&note[DATA]);
    if note[2] == CHALLENGE {
        return Received::Challenge(frame(REPLY, &encrypt16(&data)));
    }
    if data == encrypt16(&R) {
        Received::Accepted
    } else {
        report_unknown(ID, "handshake reply", format_args!("{note:02X?}"));
        Received::Mismatch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ailink::tests::hex;
    use crate::protocol::capture_reports;

    /// The meter's expected reply to the fixed challenge (§8.2).
    const SPEC_REPLY: &str = "A6 11 24 DF AC BB F0 E7 D1 B1 D8 E2 8A 6D 88 F9 42 5C 9F 43";

    /// The §3.3 key bytes, as the library holds them, give the words.
    #[test]
    fn the_key_is_the_librarys_bytes() {
        let bytes = hex("69 4c 69 41 08 80 6b 6e da 22 c3 61 15 72 40 1e");
        for (i, word) in KEY.iter().enumerate() {
            assert_eq!(word.to_le_bytes(), bytes[i * 4..i * 4 + 4], "k{i}");
        }
    }

    /// 00..0F encrypts to the §8.2 bytes.
    #[test]
    fn tea_matches_the_worked_example() {
        assert_eq!(
            encrypt16(&R).to_vec(),
            hex("DF AC BB F0 E7 D1 B1 D8 E2 8A 6D 88 F9 42 5C 9F")
        );
    }

    /// The two halves are independent blocks: changing one leaves the
    /// other's output alone.
    #[test]
    fn the_halves_are_separate_blocks() {
        let mut data = R;
        data[12] ^= 0xFF;
        let (plain, changed) = (encrypt16(&R), encrypt16(&data));
        assert_eq!(plain[..8], changed[..8]);
        assert_ne!(plain[8..], changed[8..]);
    }

    /// The challenge is the §8.2 frame byte for byte, its checksum the sum
    /// of bytes 1-18.
    #[test]
    fn the_challenge_matches_the_worked_example() {
        assert_eq!(
            challenge().to_vec(),
            hex("A6 11 23 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F AC")
        );
        assert_eq!(checksum(&hex(SPEC_REPLY)), 0x43);
    }

    /// The §8.2 reply is accepted, silently.
    #[test]
    fn the_expected_reply_is_accepted() {
        let (judged, reports) = capture_reports(|| judge(&hex(SPEC_REPLY)));
        assert_eq!(judged, Received::Accepted);
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// A well-formed reply to another key is reported, once.
    #[test]
    fn a_reply_under_another_key_is_reported() {
        let other = frame(REPLY, &[0x55; 16]);
        let (judged, reports) = capture_reports(|| judge(&other));
        assert_eq!(judged, Received::Mismatch);
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(
            reports[0].starts_with("hp7200app: unrecognised handshake reply: [A6, 11, 24"),
            "{reports:?}"
        );
    }

    /// The meter's challenge is answered with its bytes encrypted, as a
    /// reply frame; ours echoed back is answered the way the §8.2 reply
    /// reads.
    #[test]
    fn a_meter_challenge_gets_its_answer() {
        assert_eq!(
            judge(&challenge()),
            Received::Challenge(hex(SPEC_REPLY).try_into().unwrap())
        );
        let theirs = frame(CHALLENGE, &[0xA5; 16]);
        let Received::Challenge(answer) = judge(&theirs) else {
            panic!("a challenge");
        };
        assert_eq!(answer[..3], [HEAD, LEN, REPLY]);
        assert_eq!(answer[DATA], encrypt16(&[0xA5; 16]));
        assert_eq!(answer[FRAME_LEN - 1], checksum(&answer));
    }

    /// Readings, other A6 frames, a broken checksum and short or long
    /// notifications are not handshake frames, and nothing is reported.
    #[test]
    fn other_notifications_are_not_handshake_frames() {
        let mut corrupt = hex(SPEC_REPLY);
        corrupt[5] ^= 1;
        let mut long = hex(SPEC_REPLY);
        long.push(0x6A);
        let reading = hex("16 20 3A 4B 5D 68 7F 84 9E A0 B0 C0 D2 E0 F0");
        let version = hex("A6 01 0E 0F 6A");
        for note in [
            corrupt,
            long,
            hex(SPEC_REPLY)[..19].to_vec(),
            reading,
            version,
            Vec::new(),
        ] {
            let (judged, reports) = capture_reports(|| judge(&note));
            assert_eq!(judged, Received::Other, "{note:02X?}");
            assert!(reports.is_empty(), "{reports:?}");
        }
    }
}
