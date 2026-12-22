//! Finding UT8802 frames in the byte stream
//! (`docs/research/uci-bench-family/reverse-engineered-protocol.md` §3).

use crate::error::{Error, Result};
use crate::protocol::framing::locate;
use log::trace;

/// Header byte for UT8802 frames.
pub(super) const UT8802_HEADER: [u8; 1] = [0xAC];

/// Fixed frame length for UT8802: header(1) + position(1) + digits(3) + dp and direction(1) + status(1) + error(1) = 8.
pub(super) const UT8802_FRAME_LEN: usize = 8;

/// Valid BCD nibble values: 0x0-0x9 (digits), 0x0A (treated as zero), and
/// 0x0C, once taken for an overload `L`: passed on so the parser reports it.
fn is_valid_bcd_nibble(nibble: u8) -> bool {
    nibble <= 0x0A || nibble == 0x0C
}

/// Valid position codes for the UT8802 (§3.3: the programming manual's
/// table, which the vendor DLL matches).
/// Gaps: 0x00, 0x02, 0x07, 0x08, 0x0F, 0x15, 0x17, 0x1E, 0x20, 0x21, 0x26, and anything > 0x2D.
fn is_valid_ut8802_position(pos: u8) -> bool {
    matches!(
        pos,
        0x01 | 0x03..=0x06
            | 0x09..=0x0E
            | 0x10..=0x14
            | 0x16
            | 0x18..=0x1D
            | 0x1F
            | 0x22..=0x25
            | 0x27..=0x2D
    )
}

/// Extract a frame using UT8802 format: `0xAC` header, fixed 8-byte frame, no checksum.
///
/// The UT8802 wire protocol has no checksum field (all 8 bytes are data).
/// The vendor parser checks the header, the position code and the decimal
/// point (spec §3.1); this also refuses digit nibbles the meter isn't known
/// to send, to make up for the missing checksum.
///
/// Returns `Ok(Some((payload, consumed)))` where payload is bytes 1..8 (7 bytes),
/// `Ok(None)` if incomplete, `Err` on validation failure (invalid position code
/// or BCD nibble).
///
/// See docs/research/uci-bench-family/reverse-engineered-protocol.md section 3.
pub(super) fn extract_frame_ut8802(buf: &[u8]) -> Result<Option<(Vec<u8>, usize)>> {
    let Some((start, remaining)) = locate(buf, &UT8802_HEADER, UT8802_FRAME_LEN) else {
        return Ok(None);
    };

    let frame = &remaining[..UT8802_FRAME_LEN];
    trace!("framing: ut8802 raw frame: {:02X?}", frame);

    // Validate position code (byte 1)
    let position = frame[1];
    if !is_valid_ut8802_position(position) {
        trace!(
            "framing: ut8802 invalid position code {:#04x}, frame={frame:02X?}",
            position
        );
        return Err(Error::invalid_response(
            format!("ut8802 invalid position code {position:#04x}"),
            frame,
        ));
    }

    // Validate the 5 display nibbles from bytes 2-4. Display order is
    // MSD = byte 4 low nibble … LSD = byte 2 low nibble (see
    // ut8802::parse_measurement); the order is irrelevant for validation.
    let nibbles = [
        frame[4] & 0x0F, // digit 1 (MSD)
        frame[3] >> 4,   // digit 2
        frame[3] & 0x0F, // digit 3
        frame[2] >> 4,   // digit 4
        frame[2] & 0x0F, // digit 5 (LSD)
    ];
    for (i, &nibble) in nibbles.iter().enumerate() {
        if !is_valid_bcd_nibble(nibble) {
            trace!(
                "framing: ut8802 invalid BCD nibble {:#04x} at digit {}, frame={frame:02X?}",
                nibble,
                i + 1
            );
            return Err(Error::invalid_response(
                format!("ut8802 invalid BCD nibble {nibble:#04x} at digit {}", i + 1),
                frame,
            ));
        }
    }

    // Validate decimal point position (byte 5 low nibble, must be 0-4)
    let dp_pos = frame[5] & 0x0F;
    if dp_pos > 4 {
        trace!("framing: ut8802 invalid decimal point position {dp_pos}, frame={frame:02X?}");
        return Err(Error::invalid_response(
            format!("ut8802 invalid decimal point position {dp_pos}"),
            frame,
        ));
    }

    // Byte 7 is the error flag, bit 7, alone (spec §3.1). The header there
    // is the next frame's: a byte of this one was lost, and its digits moved.
    if frame[7] == UT8802_HEADER[0] {
        trace!("framing: ut8802 frame runs into the next, frame={frame:02X?}");
        return Err(Error::invalid_response(
            "ut8802 frame a byte short".to_string(),
            frame,
        ));
    }

    // Payload = bytes 1..8 (everything after the header)
    let payload = frame[1..UT8802_FRAME_LEN].to_vec();
    let consumed = start + UT8802_FRAME_LEN;

    trace!("framing: ut8802 valid frame, position={position:#04x}, consumed={consumed}");
    Ok(Some((payload, consumed)))
}

/// The position code of the buffer's first whole frame, when the table doesn't
/// list it and the frame's decimal point is one the vendor accepts (spec §3.2,
/// §3.3). A `0xAC` in a frame's last two bytes starts a false frame whose
/// position or the byte after it is the next frame's header, and so is
/// refused: otherwise the false frame's position would come between the
/// real ones. A real frame whose digits 4-5 byte is `0xAC` is refused too,
/// and a `0xAC` in an undocumented digit byte can still start a false frame:
/// neither is a nibble pair the meter is known to send.
pub(super) fn unlisted_position(buf: &[u8]) -> Option<u8> {
    let (_, frame) = locate(buf, &UT8802_HEADER, UT8802_FRAME_LEN)?;
    let (position, dp_pos) = (frame[1], frame[5] & 0x0F);
    let next_header = frame[1..=2].contains(&UT8802_HEADER[0]);
    (!is_valid_ut8802_position(position) && !next_header && dp_pos <= 4).then_some(position)
}

/// Build a valid UT8802 frame from components. `digits` is MSD-first; on
/// the wire d1 is byte 4's low nibble, d2/d3 byte 3's high/low and d4/d5
/// byte 2's high/low (spec §3.2). `direction` is frame byte 5's bits 4-5,
/// `status` frame byte 6 (flags and sign) and `error` frame byte 7.
#[cfg(test)]
pub(super) fn test_frame_ut8802(
    position: u8,
    digits: [u8; 5],
    dp_pos: u8,
    direction: u8,
    status: u8,
    error: u8,
) -> Vec<u8> {
    vec![
        0xAC,
        position,
        (digits[3] << 4) | digits[4],
        (digits[1] << 4) | digits[2],
        digits[0], // high nibble unused
        (direction << 4) | dp_pos,
        status,
        error,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::framing::{FrameErrorRecovery, read_frame};
    use crate::transport::mock::MockTransport;

    /// Arbitrary bytes: no panic, and each frame returned is the bytes
    /// after a header, ending where it says.
    #[test]
    fn arbitrary_bytes_never_panic() {
        let frame = test_frame_ut8802(0x05, [1, 2, 3, 4, 5], 1, 0x02, 0x00, 0x00);
        crate::protocol::test_support::assert_extractor_survives(
            0x8CB9_2BA7_2F3D_8DD7,
            &frame,
            48,
            |b| {
                let found = extract_frame_ut8802(b);
                if let Ok(Some((payload, consumed))) = &found {
                    assert_eq!(b[consumed - UT8802_FRAME_LEN], UT8802_HEADER[0]);
                    assert!(b[..*consumed].ends_with(payload), "{b:02X?}");
                }
                found
            },
        );
    }

    #[test]
    fn ut8802_valid_frame() {
        // DC V 200V range, display "12345", decimal pos 1
        let frame = test_frame_ut8802(0x05, [1, 2, 3, 4, 5], 1, 0x02, 0x00, 0x00);
        let (payload, consumed) = extract_frame_ut8802(&frame).unwrap().unwrap();
        assert_eq!(consumed, 8);
        assert_eq!(payload.len(), 7); // bytes 1..8
        assert_eq!(payload[0], 0x05); // position code
    }

    #[test]
    fn ut8802_leading_garbage() {
        let mut buf = vec![0xFF, 0xFE, 0xFD];
        buf.extend_from_slice(&test_frame_ut8802(
            0x01,
            [0, 0, 2, 0, 0],
            3,
            0x02,
            0x00,
            0x00,
        ));
        let (payload, consumed) = extract_frame_ut8802(&buf).unwrap().unwrap();
        assert_eq!(consumed, 3 + 8); // 3 garbage bytes + 8 frame bytes
        assert_eq!(payload[0], 0x01);
    }

    /// Every length short of the 8-byte frame waits for more.
    #[test]
    fn ut8802_incomplete() {
        let frame = test_frame_ut8802(0x05, [1, 2, 3, 4, 5], 1, 0x02, 0x00, 0x00);
        for len in 0..frame.len() {
            assert!(
                extract_frame_ut8802(&frame[..len]).unwrap().is_none(),
                "{len} bytes"
            );
        }
    }

    #[test]
    fn ut8802_no_header() {
        let buf = vec![0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07];
        assert!(extract_frame_ut8802(&buf).unwrap().is_none());
    }

    #[test]
    fn ut8802_invalid_position_code() {
        // 0x02 is a gap in the position code space
        let frame = test_frame_ut8802(0x02, [1, 2, 3, 4, 5], 1, 0x00, 0x00, 0x00);
        assert!(extract_frame_ut8802(&frame).is_err());
    }

    /// 0x0B, 0x0D-0x0F are no digit the meter sends, at any of the five
    /// places, and the error names the place.
    #[test]
    fn ut8802_invalid_bcd_nibble() {
        for place in 0..5 {
            for nibble in [0x0B, 0x0D, 0x0E, 0x0F] {
                let mut digits = [1, 2, 3, 4, 5];
                digits[place] = nibble;
                let frame = test_frame_ut8802(0x01, digits, 1, 0x00, 0x00, 0x00);
                let err = extract_frame_ut8802(&frame).expect_err("bad nibble accepted");
                let want = format!(
                    "ut8802 invalid BCD nibble {nibble:#04x} at digit {}",
                    place + 1
                );
                assert!(err.to_string().contains(&want), "{err}");
            }
        }
    }

    /// Byte 4's high nibble carries no digit: whatever it holds, the frame
    /// passes on (the parser reports it).
    #[test]
    fn ut8802_byte_4_high_nibble_is_not_checked() {
        let mut frame = test_frame_ut8802(0x01, [1, 2, 3, 4, 5], 1, 0x00, 0x00, 0x00);
        frame[4] |= 0xF0;
        assert!(extract_frame_ut8802(&frame).unwrap().is_some());
    }

    /// An unlisted position counts as one only in a frame whose decimal
    /// point the vendor accepts, 0-4.
    #[test]
    fn an_unlisted_position_needs_a_decimal_point_the_vendor_accepts() {
        for (dp, want) in [(4, Some(0x02)), (5, None)] {
            let frame = test_frame_ut8802(0x02, [1, 2, 3, 4, 5], dp, 0x00, 0x00, 0x00);
            assert_eq!(unlisted_position(&frame), want, "dp {dp}");
        }
    }

    /// Decimal positions 0-4 are frames, 5 and up are not.
    #[test]
    fn ut8802_invalid_decimal_position() {
        for dp in 0..=15 {
            let frame = test_frame_ut8802(0x01, [1, 2, 3, 4, 5], dp, 0x00, 0x00, 0x00);
            let extracted = extract_frame_ut8802(&frame);
            if dp <= 4 {
                assert!(extracted.unwrap().is_some(), "dp {dp}");
            } else {
                assert!(extracted.is_err(), "dp {dp}");
            }
        }
    }

    #[test]
    fn ut8802_nibble_0c_accepted() {
        // 0x0C reaches the parser, which reports it
        let frame = test_frame_ut8802(0x01, [0, 0, 0, 0x0C, 0], 0, 0x00, 0x00, 0x00);
        let result = extract_frame_ut8802(&frame).unwrap();
        assert!(result.is_some());
    }

    #[test]
    fn ut8802_nibble_0a_accepted() {
        // 0x0A is treated as '0' — should be accepted
        let frame = test_frame_ut8802(0x01, [0x0A, 0, 0, 0, 0], 0, 0x00, 0x00, 0x00);
        let result = extract_frame_ut8802(&frame).unwrap();
        assert!(result.is_some());
    }

    #[test]
    fn ut8802_all_valid_positions() {
        let valid_positions: &[u8] = &[
            0x01, 0x03, 0x04, 0x05, 0x06, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x10, 0x11, 0x12,
            0x13, 0x14, 0x16, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1F, 0x22, 0x23, 0x24, 0x25,
            0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D,
        ];
        for &pos in valid_positions {
            let frame = test_frame_ut8802(pos, [1, 2, 3, 4, 5], 1, 0x00, 0x00, 0x00);
            assert!(
                extract_frame_ut8802(&frame).unwrap().is_some(),
                "position {pos:#04x} should be valid"
            );
        }
    }

    #[test]
    fn ut8802_invalid_positions() {
        let invalid_positions: &[u8] = &[
            0x00, 0x02, 0x07, 0x08, 0x0F, 0x15, 0x17, 0x1E, 0x20, 0x21, 0x26, 0x2E, 0xFF,
        ];
        for &pos in invalid_positions {
            let frame = test_frame_ut8802(pos, [1, 2, 3, 4, 5], 1, 0x00, 0x00, 0x00);
            assert!(
                extract_frame_ut8802(&frame).is_err(),
                "position {pos:#04x} should be invalid"
            );
        }
    }

    /// A frame a byte short ends on the next one's header: its digits have
    /// moved, so it is dropped and the next one read.
    #[test]
    fn ut8802_frame_a_byte_short_is_skipped() {
        let whole = test_frame_ut8802(0x05, [1, 2, 3, 4, 5], 1, 0x02, 0x00, 0x00);
        let next = test_frame_ut8802(0x05, [5, 4, 3, 2, 1], 1, 0x02, 0x00, 0x00);
        for lost in 2..whole.len() {
            let mut stream = whole.clone();
            stream.remove(lost);
            stream.extend_from_slice(&next);
            let got = read_frame(
                &mut Vec::new(),
                &MockTransport::new(vec![stream]),
                extract_frame_ut8802,
                |_| true,
                FrameErrorRecovery::SkipAndRetry {
                    header: &UT8802_HEADER,
                },
                "test",
            )
            .unwrap();
            assert_eq!(got, next[1..], "byte {lost} lost");
        }
    }

    #[test]
    fn ut8802_false_header_in_garbage() {
        // Garbage contains a false 0xAC byte followed by an invalid position code,
        // then the real frame. The extractor should error on the false header;
        // read_frame's skip-and-retry should advance past it to the real frame.
        let false_frame = vec![0xAC, 0x00, 0x12, 0x34, 0x50, 0x01, 0x00, 0x00]; // pos 0x00 = invalid
        let real_frame = test_frame_ut8802(0x05, [1, 2, 3, 4, 5], 1, 0x02, 0x00, 0x00);

        // First: the extractor should error on the false frame
        assert!(extract_frame_ut8802(&false_frame).is_err());

        // Second: in a combined buffer, after the false frame the real one is found
        let mut combined = false_frame.clone();
        combined.extend_from_slice(&real_frame);
        let mock = MockTransport::new(vec![combined]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_ut8802,
            |_| true,
            FrameErrorRecovery::SkipAndRetry {
                header: &UT8802_HEADER,
            },
            "test",
        )
        .unwrap();
        assert_eq!(result[0], 0x05); // position code of the real frame
    }
}
