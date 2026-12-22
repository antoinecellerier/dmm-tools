//! Shared framing: the read loop every framed family uses, and the `AB CD`
//! extractors and helpers more than one family shares. A frame shape only
//! one family sends lives in that family.

use crate::error::{Error, Result};
use crate::transport::{Link, Transport};
use log::{debug, trace};
use std::time::{Duration, Instant};

/// How to handle frame extraction errors (checksum mismatches).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameErrorRecovery {
    /// Propagate the error immediately (UT61E+ behavior).
    Propagate,
    /// Drop the buffer up to and past the next `header` and retry
    /// (the UT8802, UT8803, UT171, UT181A and VC8x0 behavior).
    SkipAndRetry { header: &'static [u8] },
}

/// Real time [`read_frame`] waits for a frame: it bounds the total time spent
/// waiting for bytes, not each individual read — see [`read_uart_bytes`] for
/// why a single read can come back empty.
pub(crate) const READ_TIMEOUT: Duration = Duration::from_millis(2000);

/// Frames extracted or rejected before [`read_frame`] gives up. It counts
/// frames, not reads: a CP2110 hands up about a byte per report, so a long
/// frame takes more reads than any fixed read cap would allow. It guards
/// against an extractor that consumes nothing and against a stream of
/// refused or corrupt frames; reads are bounded by
/// [`MAX_READS_PER_FRAME`], the deadline and [`MAX_RX_BUF`].
const MAX_FRAMES_EXAMINED: usize = 64;

/// Reads that hand up bytes but no frame before [`read_frame`] gives up,
/// counted again from each frame examined. A little over two of the longest
/// frames read here at a byte per report, as a CP2110 hands them up — a
/// VC-890's live frame is 66 bytes, the longest UT181A reading seen 63 — so
/// a frame joined just after its start still completes. A stream that never
/// frames (a wrong baud rate, an unsupported meter) ends after as many
/// reads, not at the deadline.
const MAX_READS_PER_FRAME: usize = 160;

/// Bounded growth: the largest legitimate frame we handle is a 152-byte
/// BM78xBT notification, and we drain on successful extraction or on
/// SkipAndRetry. Cap at 4 KiB so a misbehaving / unsupported protocol family that speaks a
/// stream we can't parse doesn't grow `rx_buf` without bound.
const MAX_RX_BUF: usize = 4096;

/// Empty reads a read loop takes before giving up early. Every empty report
/// costs a USB poll interval (~10 ms), so the deadline is normally what stops
/// a loop; this guards against a transport that returns empty without
/// blocking — `MockTransport` does exactly that once drained — which would
/// otherwise busy-spin until the deadline.
pub(crate) const MAX_EMPTY_READS: usize = 256;

/// How long a drain waits for the next queued frame, real time. Not zero:
/// the Bluetooth transport's runtime only moves notifications from the
/// platform's socket onto its queue while a read is waiting, and a zero wait
/// gives it no turn to. Anything arriving within it counts as already
/// queued.
const DRAIN_WAIT_MS: i32 = 10;

/// Input reports a HID queue keeps for a reader that is not reading: the
/// hidraw ring on Linux, hidapi's buffer on Windows. More empty reads in a
/// row than this cannot all have come from the queue.
pub(crate) const HID_QUEUE_REPORTS: usize = 64;

/// Longest [`discard_queued`] runs, real time: a stream arriving faster than
/// it is read off ends here rather than never.
const DISCARD_CAP: Duration = Duration::from_secs(1);

/// Read off and drop what the link queued while nobody read it.
///
/// Over HID a queued report comes back at once, so the reads don't wait,
/// and the queue is empty once more reads in a row come back empty than it
/// holds: a CH9325 or CH9329 queues empty reports between packets, so a
/// single empty read proves nothing. Over Bluetooth notifications only move
/// while a read waits ([`DRAIN_WAIT_MS`]), and one wait that brings nothing
/// ends it.
pub(crate) fn discard_queued(transport: &dyn Transport) -> Result<()> {
    let (wait_ms, quiet_reads) = if transport.link() == Some(Link::Bluetooth) {
        (DRAIN_WAIT_MS, 1)
    } else {
        (0, HID_QUEUE_REPORTS + 1)
    };
    let deadline = Instant::now() + DISCARD_CAP;
    let mut chunk = [0u8; 64];
    let mut dropped = 0usize;
    let mut empty = 0;
    while empty < quiet_reads {
        if Instant::now() >= deadline {
            debug!("discard: still receiving after {DISCARD_CAP:?}, reading on");
            break;
        }
        match transport.read_timeout(&mut chunk, wait_ms)? {
            0 => empty += 1,
            n => {
                trace!("discard: dropped {:02X?}", &chunk[..n]);
                dropped += n;
                empty = 0;
            }
        }
    }
    if dropped > 0 {
        debug!("discard: dropped {dropped} bytes queued while nobody read");
    }
    Ok(())
}

/// Shared read loop: extract frames from `rx_buf`, reading more data from
/// `transport` when needed.
///
/// - `extract_fn`: protocol-specific frame extractor (e.g. `extract_frame_abcd_be16`).
/// - `accept_fn`: predicate on the extracted payload. Return `true` to accept
///   the frame, `false` to skip it and continue reading (used by UT171/UT181A
///   to filter non-measurement frames).
/// - `recovery`: whether to skip-and-retry on frame errors or propagate them.
/// - `label`: protocol label for log messages (e.g. `"ut8803"`).
///
/// Waits up to [`READ_TIMEOUT`], or `wait` in [`read_frame_within`], and
/// examines up to [`MAX_FRAMES_EXAMINED`] frames. The first accepted frame is
/// the answer, oldest first: a polled meter's reply, or a streaming meter's
/// next frame — the stream reads a streaming meter continuously, so none waits
/// long in a queue.
pub(crate) fn read_frame<F, A>(
    rx_buf: &mut Vec<u8>,
    transport: &dyn Transport,
    extract_fn: F,
    accept_fn: A,
    recovery: FrameErrorRecovery,
    label: &str,
) -> Result<Vec<u8>>
where
    F: Fn(&[u8]) -> Result<Option<(Vec<u8>, usize)>>,
    A: Fn(&[u8]) -> bool,
{
    read_frame_within(
        READ_TIMEOUT,
        rx_buf,
        transport,
        extract_fn,
        accept_fn,
        recovery,
        label,
    )
}

/// [`read_frame`] with its own `wait`, for a meter that can pause longer
/// between frames.
pub(crate) fn read_frame_within<F, A>(
    wait: Duration,
    rx_buf: &mut Vec<u8>,
    transport: &dyn Transport,
    extract_fn: F,
    accept_fn: A,
    recovery: FrameErrorRecovery,
    label: &str,
) -> Result<Vec<u8>>
where
    F: Fn(&[u8]) -> Result<Option<(Vec<u8>, usize)>>,
    A: Fn(&[u8]) -> bool,
{
    // Real time, not the session clock: this bounds a USB read, and the wire
    // takes as long as it takes whatever session time is doing.
    let deadline = Instant::now() + wait;
    let mut examined = 0;
    let mut reads = 0;
    while examined < MAX_FRAMES_EXAMINED {
        match extract_fn(rx_buf) {
            Ok(Some((payload, consumed))) => {
                examined += 1;
                reads = 0;
                rx_buf.drain(..consumed);
                if accept_fn(&payload) {
                    return Ok(payload);
                }
                debug!(
                    "{label}: skipping non-matching frame ({} bytes): {:02X?}",
                    payload.len(),
                    &payload[..payload.len().min(4)]
                );
            }
            Ok(None) => {
                if rx_buf.len() >= MAX_RX_BUF {
                    // Per buffer while nothing frames (a wrong device, a
                    // wrong baud rate); the timeout it returns is reported.
                    debug!(
                        "{label}: rx_buf hit {MAX_RX_BUF} bytes without a valid frame, clearing"
                    );
                    rx_buf.clear();
                    return Err(Error::Timeout);
                }
                if reads >= MAX_READS_PER_FRAME {
                    debug!("{label}: {reads} reads without a valid frame, giving up");
                    return Err(Error::Timeout);
                }
                let mut tmp = [0u8; 64];
                let n = read_uart_bytes(transport, &mut tmp, deadline)?;
                if n == 0 {
                    return Err(Error::Timeout);
                }
                reads += 1;
                rx_buf.extend_from_slice(&tmp[..n]);
            }
            Err(e) => match recovery {
                FrameErrorRecovery::Propagate => {
                    // Discard the corrupt data so the next request starts
                    // clean — matching the vendor parser's "discard and
                    // clear buffer" on a bad frame (UT61E+ spec §2.1).
                    // Leaving it in place would re-extract the same
                    // corrupt frame on every subsequent request.
                    rx_buf.clear();
                    return Err(e);
                }
                FrameErrorRecovery::SkipAndRetry { header } => {
                    // Per bad frame, e.g. joining a stream mid-frame; a
                    // stream of nothing else ends in a reported timeout.
                    examined += 1;
                    reads = 0;
                    debug!("{label}: frame error: {e}, skipping");
                    skip_past_header(rx_buf, header);
                }
            },
        }
    }

    Err(Error::Timeout)
}

/// Drop `rx_buf` up to and including the first `header`, so extraction
/// resyncs on the next one; all of it if there is none.
pub(crate) fn skip_past_header(rx_buf: &mut Vec<u8>, header: &[u8]) {
    if let Some(pos) = rx_buf.windows(header.len()).position(|w| w == header) {
        rx_buf.drain(..pos + header.len());
    } else {
        rx_buf.clear();
    }
}

/// Read UART bytes from `transport`, retrying reports that carry no payload.
///
/// A zero-length result from [`Transport::read_timeout`] does not mean the
/// meter went quiet: the HID bridges deliver a report whenever the host polls
/// them, and that report carries no UART payload if nothing arrived since the
/// last poll. The CH9325 signals this with its `0xF0` header (payload length
/// zero, §4.2) and the CH9329 with a zero length byte. A UT804 delivers one
/// byte per report and about 50 empty reports between its packets (issue
/// #16), so most polls are empty and treating the first one as a timeout
/// would abort every frame read.
///
/// Returns `Ok(0)` once `deadline` has passed, i.e. a genuine timeout.
pub(crate) fn read_uart_bytes(
    transport: &dyn Transport,
    buf: &mut [u8],
    deadline: Instant,
) -> Result<usize> {
    for _ in 0..MAX_EMPTY_READS {
        // `checked_duration_since` rather than `duration_since`: a backward
        // clock jump must not panic here.
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .unwrap_or_default();
        let timeout_ms = i32::try_from(remaining.as_millis()).unwrap_or(i32::MAX);
        if timeout_ms == 0 {
            return Ok(0);
        }
        let n = transport.read_timeout(buf, timeout_ms)?;
        if n > 0 {
            return Ok(n);
        }
        trace!("read_frame: report carried no payload, retrying until deadline");
    }

    Ok(0)
}

/// Header bytes the `AB CD` families share, UNI-T's and Voltcraft's.
pub(crate) const HEADER: [u8; 2] = [0xAB, 0xCD];

/// Minimum valid response length: header(2) + length(1) + checksum(2) = 5
/// (length byte value must be >= 2 to hold at least the checksum)
const MIN_RESPONSE_LEN: usize = 5;

/// Offsets of every [`HEADER`] in `buf`.
///
/// What the detection recognisers scan: each of them asks its own extractor
/// whether a frame starts here, so a false header costs one rejected frame
/// rather than a resync.
pub(crate) fn abcd_header_offsets(buf: &[u8]) -> impl Iterator<Item = usize> + '_ {
    buf.windows(HEADER.len())
        .enumerate()
        .filter(|(_, w)| *w == HEADER)
        .map(|(i, _)| i)
}

/// Build the `AB CD <len> <cmd> [data] <BE16 checksum>` command frame the
/// UT61+ family and both Voltcraft meters send — the write side of
/// [`extract_frame_abcd_be16`].
///
/// `N` is the whole frame: header(2) + len(1) + cmd(1) + `data` + checksum(2).
/// Naming it keeps the frame a plain array, so a `const` ack frame is still a
/// `const`; getting it wrong fails to compile rather than putting a
/// wrong-length frame on the wire.
pub(crate) const fn build_abcd_be16<const N: usize>(cmd: u8, data: &[u8]) -> [u8; N] {
    assert!(
        N == data.len() + 6,
        "frame is header(2) + len(1) + cmd(1) + data + checksum(2)"
    );
    let mut frame = [0u8; N];
    frame[0] = HEADER[0];
    frame[1] = HEADER[1];
    // The length byte counts everything after itself: command, data, checksum.
    frame[2] = (data.len() + 3) as u8;
    frame[3] = cmd;
    let mut i = 0;
    while i < data.len() {
        frame[4 + i] = data[i];
        i += 1;
    }
    let mut sum: u16 = 0;
    let mut i = 0;
    while i < N - 2 {
        sum += frame[i] as u16;
        i += 1;
    }
    frame[N - 2] = (sum >> 8) as u8;
    frame[N - 1] = (sum & 0xFF) as u8;
    frame
}

/// Find `header` in `buf` and return `(start, remaining)` — the offset of the
/// header and the slice from it to the end — but only once at least `min_len`
/// bytes are available from that offset.
///
/// `None` covers both "no header yet" and "header found but the frame is still
/// arriving"; every caller turns it into `Ok(None)`, i.e. "read more".
pub(crate) fn locate<'a>(
    buf: &'a [u8],
    header: &[u8],
    min_len: usize,
) -> Option<(usize, &'a [u8])> {
    let start = buf.windows(header.len()).position(|w| w == header)?;
    let remaining = &buf[start..];
    (remaining.len() >= min_len).then_some((start, remaining))
}

/// 16-bit sum of `bytes`, the shape every AB CD checksum takes.
///
/// `wrapping_add` rather than `Iterator::sum`: for the 2-byte-length framing
/// the summed range can be ~4 KiB of attacker-controlled bytes, and a plain
/// `u16` sum would overflow-panic in debug builds on malformed input. The
/// be16 and ut8803 frames cannot overflow (a 1-byte length caps the range at
/// 256 bytes), so wrapping changes nothing there.
pub(crate) fn sum16(bytes: &[u8]) -> u16 {
    bytes
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(b as u16))
}

/// Compare a frame's computed checksum against the one it carries, logging
/// and erroring on a mismatch.
///
/// `expected` is the value read off the wire and `actual` the one we computed
/// — pinned by tests, because swapping them makes every bug report read
/// backwards.
pub(crate) fn checksum_ok(label: &str, computed: u16, received: u16, frame: &[u8]) -> Result<()> {
    if computed != received {
        trace!(
            "framing: {label} checksum mismatch: computed={computed:#06x}, received={received:#06x}, frame={frame:02X?}"
        );
        return Err(Error::ChecksumMismatch {
            expected: received,
            actual: computed,
        });
    }
    Ok(())
}

/// Extract a frame using UT61E+ format: AB CD len payload checksum_BE.
///
/// Length byte counts everything after itself (payload + 2-byte checksum).
/// Checksum is 16-bit BE sum of all bytes before the checksum.
///
/// Returns `Ok(Some((payload, consumed)))` if a valid frame is found,
/// `Ok(None)` if incomplete, `Err` on checksum mismatch.
pub(crate) fn extract_frame_abcd_be16(buf: &[u8]) -> Result<Option<(Vec<u8>, usize)>> {
    let Some((start, remaining)) = locate(buf, &HEADER, MIN_RESPONSE_LEN) else {
        return Ok(None);
    };

    // Byte after header is the "length" — counts everything after itself,
    // i.e. payload + 2-byte checksum. Verified against real device traces.
    let len_byte = remaining[2] as usize;
    if len_byte < 2 {
        // A real frame's length always covers at least the checksum.
        // Returning Ok(None) here would leave this header at the buffer
        // head forever (poisoning reads until the buffer cap); error out
        // so the recovery policy can resync.
        return Err(Error::invalid_response(
            format!("abcd_be16 length byte {len_byte} < 2"),
            remaining,
        ));
    }
    let frame_len = 2 + 1 + len_byte; // header + len_byte + (payload + checksum)
    let payload_len = len_byte - 2;

    if remaining.len() < frame_len {
        return Ok(None);
    }

    let frame = &remaining[..frame_len];
    trace!("framing: raw frame: {:02X?}", frame);

    // Checksum: 16-bit BE sum of all bytes except the last two
    let computed = sum16(&frame[..frame_len - 2]);
    let received = u16::from_be_bytes([frame[frame_len - 2], frame[frame_len - 1]]);
    checksum_ok("abcd_be16", computed, received, frame)?;

    let payload = frame[3..3 + payload_len].to_vec();
    let consumed = start + frame_len;

    trace!("framing: valid frame, payload_len={payload_len}, consumed={consumed}");
    Ok(Some((payload, consumed)))
}

/// Longest length field [`extract_frame_abcd_2byte_le16`] accepts: one whose
/// high byte is zero, as in every frame the library asks for (59 is the
/// longest a UT181A has sent it, 0x19 the UT171's longest by its spec §3.4).
/// A damaged high byte would otherwise claim up to 64 KiB, and readings would
/// wait until that much had come. The recording data a UT181A sends on
/// request, which nothing here requests, runs to 2254 (UT181A spec §10.3).
const MAX_LE16_LEN: usize = 0xFF;

/// How a family on the LE16 framing waits for the reply to a command.
pub(crate) struct ReplyWait {
    /// Family label for the logs and reports.
    pub(crate) family: &'static str,
    /// Called on each frame that is not the reply as it is dropped: the
    /// family's own check of what else may arrive.
    pub(crate) on_other: fn(&[u8]),
    /// The two-letter reply words that refuse the command; `OK` accepts it.
    pub(crate) refusals: &'static [[u8; 2]],
}

/// Write `frame`, then wait for the type-0x01 packet that answers it.
///
/// A refusal becomes [`Rejected::ByMeter`](crate::error::Rejected::ByMeter),
/// the only signal that the meter refused what the dial doesn't allow;
/// without it a refused command looked exactly like an accepted one.
///
/// Frames that arrive while we wait are handed to `on_other` and dropped —
/// the meter keeps streaming through a command. Whatever follows the reply
/// stays in `rx_buf`, so the next read resumes mid-stream instead of losing
/// the bytes a blind drain used to throw away.
///
/// Silence is treated as success: a meter that answers nothing must not
/// fail every command.
pub(crate) fn send_le16_command(
    rx_buf: &mut Vec<u8>,
    transport: &dyn Transport,
    frame: &[u8],
    what: &crate::error::Sent,
    wait: &ReplyWait,
) -> Result<()> {
    /// How long to wait for the reply before assuming the meter is not
    /// going to send one.
    const REPLY_TIMEOUT: Duration = Duration::from_millis(300);
    let family = wait.family;

    debug!("{family}: sending {what}: {frame:02X?}");
    transport.write(frame)?;

    let deadline = Instant::now() + REPLY_TIMEOUT;
    let mut tmp = [0u8; 64];
    loop {
        match extract_frame_abcd_2byte_le16(rx_buf) {
            Ok(Some((payload, consumed))) => {
                rx_buf.drain(..consumed);
                if payload.first() == Some(&0x01) {
                    return reply_result(&payload, what, wait);
                }
                (wait.on_other)(&payload);
                debug!(
                    "{family}: dropping a {} byte frame while waiting for the {what} reply",
                    payload.len()
                );
                continue;
            }
            Ok(None) => {}
            Err(e) => {
                // Resync on the next header, as a read does: the reply may
                // already sit behind the bad one. Per bad frame, so at debug.
                debug!("{family}: frame error waiting for the {what} reply: {e}, skipping");
                skip_past_header(rx_buf, &HEADER);
                continue;
            }
        }

        let n = read_uart_bytes(transport, &mut tmp, deadline)?;
        if n == 0 {
            debug!("{family}: no reply to {what} within {REPLY_TIMEOUT:?}, assuming accepted");
            return Ok(());
        }
        rx_buf.extend_from_slice(&tmp[..n]);
    }
}

/// Turn a type-0x01 reply packet into a result. Anything but `OK` or a
/// refusal word is reported and taken as acceptance: an unrecognised answer
/// is more likely our gap than a refusal.
fn reply_result(payload: &[u8], what: &crate::error::Sent, wait: &ReplyWait) -> Result<()> {
    match &payload[1..] {
        [b'O', b'K', ..] => {
            debug!("{}: {what} acknowledged", wait.family);
            Ok(())
        }
        [a, b, ..] if wait.refusals.contains(&[*a, *b]) => {
            Err(crate::error::Rejected::ByMeter(what.clone()).into())
        }
        other => {
            crate::protocol::unrecognised::report_unknown(
                wait.family,
                "command reply",
                format_args!("{other:02X?} to {what}, taken as accepted"),
            );
            Ok(())
        }
    }
}

/// Extract a frame using UT181A format: AB CD len_lo len_hi payload chk_lo chk_hi.
///
/// Length is 2-byte LE uint16 = payload_size + 2 (includes checksum bytes).
/// Checksum is 16-bit LE sum of bytes from offset 2 through end of payload
/// (covers length field + payload, excludes header and checksum).
pub(crate) fn extract_frame_abcd_2byte_le16(buf: &[u8]) -> Result<Option<(Vec<u8>, usize)>> {
    // 6 = header(2) + length(2) + checksum(2) minimum
    let Some((start, remaining)) = locate(buf, &HEADER, 6) else {
        return Ok(None);
    };

    let len_val = u16::from_le_bytes([remaining[2], remaining[3]]) as usize;
    if !(2..=MAX_LE16_LEN).contains(&len_val) {
        // See abcd_be16: Ok(None) would pin this header at the buffer
        // head until the cap clears; error out so recovery can resync.
        // A false AB CD inside a payload claims a random length, nearly
        // always beyond any frame either family sends.
        return Err(Error::invalid_response(
            format!("2byte_le16 length field {len_val} outside 2..={MAX_LE16_LEN}"),
            remaining,
        ));
    }

    let payload_len = len_val - 2;
    let frame_len = 2 + 2 + payload_len + 2; // header + length_field + payload + checksum

    if remaining.len() < frame_len {
        return Ok(None);
    }

    let frame = &remaining[..frame_len];
    trace!("framing: 2byte_le16 raw frame: {:02X?}", frame);

    // Checksum: 16-bit LE sum of bytes[2..frame_len-2] (length field +
    // payload), mod 2^16.
    let computed = sum16(&frame[2..frame_len - 2]);
    let received = u16::from_le_bytes([frame[frame_len - 2], frame[frame_len - 1]]);
    checksum_ok("2byte_le16", computed, received, frame)?;

    let payload = frame[4..4 + payload_len].to_vec();
    let consumed = start + frame_len;

    trace!("framing: 2byte_le16 valid frame, payload_len={payload_len}, consumed={consumed}");
    Ok(Some((payload, consumed)))
}

/// Build the `AB CD <len LE16> <payload> <LE16 checksum>` frame the UT181A
/// and UT171 send their commands in — the write side of
/// [`extract_frame_abcd_2byte_le16`]. The length counts payload and checksum;
/// the checksum sums the length field and the payload.
pub(crate) fn build_abcd_le16(payload: &[u8]) -> Vec<u8> {
    let len_val = (payload.len() + 2) as u16;
    let mut frame = vec![0xAB, 0xCD];
    frame.extend_from_slice(&len_val.to_le_bytes());
    frame.extend_from_slice(payload);
    let sum = sum16(&frame[2..]);
    frame.extend_from_slice(&sum.to_le_bytes());
    frame
}

/// Build a valid AB CD BE16 frame (UT61E+ wire format) around `payload`:
/// length byte = payload + 2 checksum bytes, checksum = 16-bit BE sum.
///
/// Shared with the `lib` and `stream` tests, which drive the same framing
/// through `Dmm`.
#[cfg(test)]
pub(crate) fn test_frame_be16(payload: &[u8]) -> Vec<u8> {
    let len_byte = (payload.len() + 2) as u8;
    let mut frame = vec![0xAB, 0xCD, len_byte];
    frame.extend_from_slice(payload);
    let sum = sum16(&frame);
    frame.push((sum >> 8) as u8);
    frame.push((sum & 0xFF) as u8);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::mock::MockTransport;

    #[test]
    fn a_discard_reads_past_empty_reports_to_the_end_of_the_queue() {
        // A CH9325 queues empty reports between packets: a run of them in
        // the middle of the queue does not end the discard.
        let mut queued = vec![vec![0x11]];
        queued.extend(std::iter::repeat_n(Vec::new(), HID_QUEUE_REPORTS));
        queued.push(vec![0x22, 0x33]);
        let mock = MockTransport::new(queued);
        discard_queued(&mock).unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(mock.read_timeout(&mut buf, 0).unwrap(), 0);
        mock.push_response(vec![0x44]);
        assert_eq!(mock.read_timeout(&mut buf, 0).unwrap(), 1);
        assert_eq!(buf[0], 0x44);
    }

    /// Data between two runs of empty reports starts the count again: a
    /// short run after it doesn't end the discard early.
    #[test]
    fn data_restarts_the_count_of_empty_reports() {
        let mut queued = vec![vec![0x11]];
        queued.extend(std::iter::repeat_n(Vec::new(), HID_QUEUE_REPORTS));
        queued.extend([vec![0x22], Vec::new(), vec![0x33]]);
        let mock = MockTransport::new(queued);
        discard_queued(&mock).unwrap();
        assert_eq!(mock.read_timeout(&mut [0u8; 8], 0).unwrap(), 0);
    }

    /// A transport on a Bluetooth link that records each read's wait.
    struct Bluetooth {
        mock: MockTransport,
        waits: std::cell::RefCell<Vec<i32>>,
    }

    impl Transport for Bluetooth {
        fn write(&self, data: &[u8]) -> Result<()> {
            self.mock.write(data)
        }
        fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
            self.waits.borrow_mut().push(timeout_ms);
            self.mock.read_timeout(buf, timeout_ms)
        }
        fn link(&self) -> Option<Link> {
            Some(Link::Bluetooth)
        }
    }

    /// Over Bluetooth a read that waits and brings nothing ends the discard:
    /// notifications only move while a read waits, and none came.
    #[test]
    fn over_bluetooth_one_quiet_wait_ends_the_discard() {
        let link = Bluetooth {
            mock: MockTransport::new(vec![vec![0x11], Vec::new(), vec![0x22]]),
            waits: Default::default(),
        };
        discard_queued(&link).unwrap();
        assert_eq!(*link.waits.borrow(), [DRAIN_WAIT_MS; 2]);
        let mut buf = [0u8; 8];
        assert_eq!(link.mock.read_timeout(&mut buf, 0).unwrap(), 1);
        assert_eq!(buf[0], 0x22);
    }

    /// A deadline already past reads nothing more, leaving what is queued.
    #[test]
    fn a_past_deadline_reads_nothing() {
        let mock = MockTransport::new(vec![vec![0x11]]);
        let mut buf = [0u8; 8];
        assert_eq!(read_uart_bytes(&mock, &mut buf, Instant::now()).unwrap(), 0);
        assert_eq!(mock.read_timeout(&mut buf, 0).unwrap(), 1);
    }

    /// Arbitrary bytes through both AB CD extractors: no panic, and each
    /// frame returned is a well-formed frame, checksum and all, that ends
    /// where it says.
    #[test]
    fn arbitrary_bytes_through_the_abcd_extractors() {
        use crate::protocol::test_support::assert_extractor_survives;
        assert_extractor_survives(
            0x9E37_79B9_7F4A_7C15,
            &test_frame_be16(&[1, 2, 3]),
            96,
            |b| {
                let found = extract_frame_abcd_be16(b);
                if let Ok(Some((payload, consumed))) = &found {
                    assert!(
                        b[..*consumed].ends_with(&test_frame_be16(payload)),
                        "{b:02X?}"
                    );
                }
                found
            },
        );
        assert_extractor_survives(
            0xD1B5_4A32_D192_ED03,
            &build_abcd_le16(&[1, 2, 3]),
            96,
            |b| {
                let found = extract_frame_abcd_2byte_le16(b);
                if let Ok(Some((payload, consumed))) = &found {
                    assert!(
                        b[..*consumed].ends_with(&build_abcd_le16(payload)),
                        "{b:02X?}"
                    );
                }
                found
            },
        );
    }

    /// `read_frame` over arbitrary bytes, a read at a time: no panic, and
    /// every payload it returns was sent as a whole frame.
    #[test]
    fn read_frame_survives_arbitrary_bytes() {
        use crate::protocol::test_support::pseudo_random;
        let frame = test_frame_be16(&[1, 2, 3]);
        let mut seed = 0x2545_F491_4F6C_DD1D;
        for _ in 0..500 {
            let len = (pseudo_random(&mut seed) % 160) as usize;
            let mut stream: Vec<u8> = (0..len).map(|_| pseudo_random(&mut seed) as u8).collect();
            if len > 0 && pseudo_random(&mut seed).is_multiple_of(2) {
                let at = (pseudo_random(&mut seed) as usize) % len;
                let n = frame.len().min(len - at);
                stream[at..at + n].copy_from_slice(&frame[..n]);
            }
            let reads = stream.chunks(64).map(<[u8]>::to_vec).collect();
            let mock = MockTransport::new(reads);
            let mut rx_buf = Vec::new();
            while let Ok(payload) = read_frame(
                &mut rx_buf,
                &mock,
                extract_frame_abcd_be16,
                |_| true,
                FrameErrorRecovery::SkipAndRetry { header: &HEADER },
                "test",
            ) {
                let sent = test_frame_be16(&payload);
                assert!(
                    stream.windows(sent.len()).any(|w| w == sent),
                    "{stream:02X?}"
                );
            }
        }
    }

    #[test]
    fn extract_valid_frame() {
        let payload = vec![0x01, 0x02, 0x03];
        let frame = test_frame_be16(&payload);
        let result = extract_frame_abcd_be16(&frame).unwrap().unwrap();
        assert_eq!(result.0, payload);
        assert_eq!(result.1, frame.len());
    }

    #[test]
    fn extract_with_leading_garbage() {
        let payload = vec![0x01, 0x02, 0x03];
        let frame = test_frame_be16(&payload);
        let mut buf = vec![0xFF, 0xFE, 0xFD];
        buf.extend_from_slice(&frame);
        let result = extract_frame_abcd_be16(&buf).unwrap().unwrap();
        assert_eq!(result.0, payload);
        assert_eq!(result.1, 3 + frame.len());
    }

    #[test]
    fn extract_incomplete() {
        let frame = vec![0xAB, 0xCD, 0x03, 0x01]; // incomplete
        assert!(extract_frame_abcd_be16(&frame).unwrap().is_none());
    }

    /// A corrupted checksum reports the frame's own value as `expected` and
    /// the sum we computed as `actual` — both pinned, because a swap makes
    /// every bug report read backwards.
    #[test]
    fn extract_bad_checksum() {
        let mut frame = test_frame_be16(&[0x01, 0x02, 0x03]);
        let last = frame.len() - 1;
        frame[last] ^= 0xFF;
        assert!(matches!(
            extract_frame_abcd_be16(&frame),
            Err(Error::ChecksumMismatch {
                expected: 380,
                actual: 387,
            })
        ));
    }

    /// A frame that is complete except for its last byte is incomplete, not
    /// an error: the extractor must wait for the rest rather than consume it.
    #[test]
    fn abcd_be16_one_byte_short_is_incomplete() {
        let frame = test_frame_be16(&[0x01, 0x02, 0x03]);
        let truncated = &frame[..frame.len() - 1];
        assert!(extract_frame_abcd_be16(truncated).unwrap().is_none());
    }

    #[test]
    fn extract_no_header() {
        let buf = vec![0x00, 0x01, 0x02, 0x03];
        assert!(extract_frame_abcd_be16(&buf).unwrap().is_none());
    }

    #[test]
    fn extract_real_device_frame() {
        // Real frame captured from UT61E+ on DC mV mode, reading " 0.0004"
        let frame = vec![
            0xAB, 0xCD, 0x10, 0x02, 0x30, 0x20, 0x30, 0x2E, 0x30, 0x30, 0x30, 0x34, 0x00, 0x02,
            0x30, 0x30, 0x30, 0x03, 0x8E,
        ];
        let (payload, consumed) = extract_frame_abcd_be16(&frame).unwrap().unwrap();
        assert_eq!(consumed, 19);
        assert_eq!(payload.len(), 14);
        assert_eq!(payload[0], 0x02);
        assert_eq!(payload[1] & 0x0F, 0x00);
        assert_eq!(&payload[2..9], b" 0.0004");
    }

    #[test]
    fn abcd_be16_short_length_errors_for_resync() {
        let buf = vec![0xAB, 0xCD, 0x01, 0x00, 0x00, 0x00];
        assert!(extract_frame_abcd_be16(&buf).is_err());
    }

    #[test]
    fn abcd_2byte_le16_short_length_errors_for_resync() {
        let buf = vec![0xAB, 0xCD, 0x01, 0x00, 0x00, 0x00];
        assert!(extract_frame_abcd_2byte_le16(&buf).is_err());
    }

    #[test]
    fn abcd_2byte_le16_long_length_errors_for_resync() {
        let mut buf = vec![0xAB, 0xCD];
        buf.extend_from_slice(&(MAX_LE16_LEN as u16 + 1).to_le_bytes());
        buf.extend_from_slice(&[0x00, 0x00]);
        assert!(extract_frame_abcd_2byte_le16(&buf).is_err());
    }

    /// Both ends of the length field's range are frames: an empty payload,
    /// and the longest, a UT181A's fullest recording reply.
    #[test]
    fn abcd_2byte_le16_takes_the_shortest_and_longest_frame() {
        for payload_len in [0, MAX_LE16_LEN - 2] {
            let payload: Vec<u8> = (0..payload_len).map(|i| i as u8).collect();
            let frame = build_abcd_le16(&payload);
            let (got, consumed) = extract_frame_abcd_2byte_le16(&frame)
                .unwrap_or_else(|e| panic!("{payload_len} bytes: {e}"))
                .unwrap_or_else(|| panic!("{payload_len} bytes: no frame"));
            assert_eq!(got, payload, "{payload_len} bytes");
            assert_eq!(consumed, frame.len(), "{payload_len} bytes");
        }
    }

    #[test]
    fn abcd_2byte_le16_checksum_overflow_does_not_panic() {
        // 300 bytes of 0xFF after the length field: a plain u16 Sum over
        // the checksum range would overflow-panic in debug builds.
        let len: u16 = 300;
        let mut buf = vec![0xAB, 0xCD];
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend(std::iter::repeat_n(0xFFu8, len as usize + 2));
        // Wrong checksum is fine — it must reject, not panic.
        assert!(extract_frame_abcd_2byte_le16(&buf).is_err());
    }

    #[test]
    fn le16_frame_ut181a() {
        // Build a valid UT181A frame (2-byte LE length = payload + 2)
        let payload = vec![0x02, 0x00, 0x11, 0x31]; // type + some data
        let len_val = (payload.len() + 2) as u16; // payload + checksum
        let mut frame = vec![0xAB, 0xCD];
        frame.push((len_val & 0xFF) as u8);
        frame.push((len_val >> 8) as u8);
        frame.extend_from_slice(&payload);
        // Checksum over bytes[2..frame.len()] = length + payload
        let sum: u16 = frame[2..].iter().map(|&b| b as u16).sum();
        frame.push((sum & 0xFF) as u8);
        frame.push((sum >> 8) as u8);

        let (p, consumed) = extract_frame_abcd_2byte_le16(&frame).unwrap().unwrap();
        assert_eq!(p, payload);
        assert_eq!(consumed, frame.len());
    }

    #[test]
    fn le16_frame_ut171() {
        // UT171 shares the UT181A framing: 2-byte LE length = payload +
        // checksum. This is the real connect command capture.
        let frame = [0xAB, 0xCD, 0x04, 0x00, 0x0A, 0x01, 0x0F, 0x00];
        let (p, consumed) = extract_frame_abcd_2byte_le16(&frame).unwrap().unwrap();
        assert_eq!(p, vec![0x0A, 0x01]);
        assert_eq!(consumed, frame.len());
    }

    /// As `extract_with_leading_garbage`, for the 2-byte-length framing.
    #[test]
    fn le16_leading_garbage() {
        let payload = vec![0x02, 0x00, 0x11, 0x31];
        let frame = build_abcd_le16(&payload);
        let mut buf = vec![0xFF, 0xFE, 0xFD];
        buf.extend_from_slice(&frame);
        let (p, consumed) = extract_frame_abcd_2byte_le16(&buf).unwrap().unwrap();
        assert_eq!(p, payload);
        assert_eq!(consumed, 3 + frame.len());
    }

    /// As `extract_bad_checksum`, for the LE checksum. `expected` is the
    /// little-endian read of the corrupted trailer, not a byte-swap of it.
    #[test]
    fn le16_bad_checksum() {
        let mut frame = build_abcd_le16(&[0x02, 0x00, 0x11, 0x31]);
        let last = frame.len() - 1;
        frame[last] ^= 0xFF;
        assert!(matches!(
            extract_frame_abcd_2byte_le16(&frame),
            Err(Error::ChecksumMismatch {
                expected: 65354,
                actual: 74,
            })
        ));
    }

    /// As `abcd_be16_one_byte_short_is_incomplete`, for the 2-byte length.
    #[test]
    fn le16_one_byte_short_is_incomplete() {
        let frame = build_abcd_le16(&[0x02, 0x00, 0x11, 0x31]);
        let truncated = &frame[..frame.len() - 1];
        assert!(extract_frame_abcd_2byte_le16(truncated).unwrap().is_none());
    }

    // --- read_frame tests ---

    #[test]
    fn read_frame_single_chunk() {
        let payload = vec![0x01, 0x02, 0x03];
        let frame = test_frame_be16(&payload);
        let mock = MockTransport::new(vec![frame]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        )
        .unwrap();
        assert_eq!(result, payload);
        assert!(rx_buf.is_empty());
    }

    #[test]
    fn read_frame_split_across_reads() {
        let payload = vec![0x01, 0x02, 0x03];
        let frame = test_frame_be16(&payload);
        // Split the frame into two parts
        let part1 = frame[..3].to_vec();
        let part2 = frame[3..].to_vec();
        let mock = MockTransport::new(vec![part1, part2]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        )
        .unwrap();
        assert_eq!(result, payload);
    }

    /// A CP2110 hands up about a byte per report, so a VC-890's 66-byte live
    /// frame (61-byte payload) takes 66 reads. The cap counts frames, not
    /// reads, or the frame would time out a few bytes short.
    #[test]
    fn read_frame_takes_a_long_frame_a_byte_at_a_time() {
        let payload: Vec<u8> = (0..61).collect();
        let frame = test_frame_be16(&payload);
        let mock = MockTransport::new(frame.iter().map(|&b| vec![b]).collect());
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::SkipAndRetry { header: &HEADER },
            "test",
        )
        .unwrap();
        assert_eq!(result, payload);
    }

    /// A frame joined just after its start, a byte per report, completes:
    /// the rest of the one in flight, then a whole one.
    #[test]
    fn read_frame_takes_a_long_frame_joined_mid_way_a_byte_at_a_time() {
        let payload: Vec<u8> = (0..61).collect();
        let frame = test_frame_be16(&payload);
        let mut stream = frame[1..].to_vec();
        stream.extend(&frame);
        let mock = MockTransport::new(stream.iter().map(|&b| vec![b]).collect());
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::SkipAndRetry { header: &HEADER },
            "test",
        );
        assert_eq!(result.unwrap(), payload);
    }

    /// A byte per report that never frames — a wrong baud rate, an
    /// unsupported meter — ends after [`MAX_READS_PER_FRAME`] reads, not at
    /// the deadline or the buffer cap.
    #[test]
    fn read_frame_gives_up_on_noise_after_a_bounded_number_of_reads() {
        struct Noise(std::cell::Cell<usize>);
        impl Transport for Noise {
            fn write(&self, _data: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
                self.0.set(self.0.get() + 1);
                buf[0] = 0x55;
                Ok(1)
            }
            fn link(&self) -> Option<crate::transport::Link> {
                None
            }
        }
        let noise = Noise(std::cell::Cell::new(0));
        let mut rx_buf = Vec::new();
        let start = Instant::now();

        let result = read_frame(
            &mut rx_buf,
            &noise,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        );
        assert!(matches!(result, Err(Error::Timeout)));
        assert_eq!(noise.0.get(), MAX_READS_PER_FRAME);
        assert!(
            start.elapsed() < READ_TIMEOUT / 2,
            "ended before the deadline"
        );
    }

    /// The cap still ends a stream of frames the filter refuses, after 64 of
    /// them, while more are queued.
    #[test]
    fn read_frame_gives_up_on_a_stream_of_refused_frames() {
        let frames = (0..70).map(|i| test_frame_be16(&[0x01, i])).collect();
        let mock = MockTransport::new(frames);
        let mut rx_buf = Vec::new();
        let refused = std::cell::Cell::new(0);

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| {
                refused.set(refused.get() + 1);
                false
            },
            FrameErrorRecovery::SkipAndRetry { header: &HEADER },
            "test",
        );
        assert!(matches!(result, Err(Error::Timeout)));
        assert_eq!(refused.get(), 64);
    }

    /// The cap ends a stream of corrupt frames too, after 64 of them,
    /// leaving the rest queued.
    #[test]
    fn read_frame_gives_up_on_a_stream_of_corrupt_frames() {
        let frames = (0..70)
            .map(|i| {
                let mut frame = test_frame_be16(&[0x01, i]);
                *frame.last_mut().unwrap() ^= 0xFF;
                frame
            })
            .collect();
        let mock = MockTransport::new(frames);
        let mut rx_buf = Vec::new();
        let corrupt = std::cell::Cell::new(0);

        let result = read_frame(
            &mut rx_buf,
            &mock,
            |buf| {
                let extracted = extract_frame_abcd_be16(buf);
                corrupt.set(corrupt.get() + usize::from(extracted.is_err()));
                extracted
            },
            |_| true,
            FrameErrorRecovery::SkipAndRetry { header: &HEADER },
            "test",
        );
        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
        assert_eq!(corrupt.get(), 64);
        let left = std::iter::from_fn(|| match mock.read_timeout(&mut [0u8; 64], 0) {
            Ok(0) => None,
            n => Some(n),
        });
        assert_eq!(left.count(), 6);
    }

    /// HID bridges answer a poll with an empty payload whenever the meter has
    /// sent nothing since the last one. Those must not end the frame read —
    /// a UT804 sends about 50 empty reports between its packets (issue #16).
    #[test]
    fn read_frame_survives_empty_reports_between_data() {
        let payload = vec![0x01, 0x02, 0x03];
        let frame = test_frame_be16(&payload);
        let part1 = frame[..3].to_vec();
        let part2 = frame[3..].to_vec();
        let mock = MockTransport::new(vec![Vec::new(), Vec::new(), part1, Vec::new(), part2]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        )
        .unwrap();
        assert_eq!(result, payload);
    }

    #[test]
    fn read_frame_timeout_when_no_data() {
        let mock = MockTransport::new(vec![]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        );
        assert!(matches!(result, Err(Error::Timeout)));
    }

    #[test]
    fn read_frame_propagate_error() {
        // Build a frame with a corrupted checksum
        let mut frame = test_frame_be16(&[0x01, 0x02, 0x03]);
        let last = frame.len() - 1;
        frame[last] ^= 0xFF;
        let mock = MockTransport::new(vec![frame]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        );
        assert!(matches!(result, Err(Error::ChecksumMismatch { .. })));
        // The corrupt bytes go with the error, so the next request reads
        // the next frame rather than the same error again.
        assert!(rx_buf.is_empty());
        mock.push_response(test_frame_be16(&[0x04]));
        let next = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        );
        assert_eq!(next.unwrap(), [0x04]);
    }

    #[test]
    fn read_frame_skip_and_retry_on_error() {
        // First frame has bad checksum, second is valid
        let mut bad_frame = test_frame_be16(&[0x01, 0x02, 0x03]);
        let last = bad_frame.len() - 1;
        bad_frame[last] ^= 0xFF;

        let good_payload = vec![0x04, 0x05, 0x06];
        let good_frame = test_frame_be16(&good_payload);

        // Concatenate bad + good into one response chunk so the retry finds the good frame
        let mut combined = bad_frame;
        combined.extend_from_slice(&good_frame);
        let mock = MockTransport::new(vec![combined]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::SkipAndRetry { header: &HEADER },
            "test",
        )
        .unwrap();
        assert_eq!(result, good_payload);
    }

    /// A false AB CD claiming a frame longer than either LE16 family sends,
    /// as one inside float bytes can on a mid-stream join, is skipped at
    /// once rather than waited on until the buffer cap clears it.
    #[test]
    fn read_frame_skips_a_false_le16_header_claiming_a_long_frame() {
        let payload = vec![0x02, 0x00, 0x11, 0x31];
        let mut chunk = vec![0xAB, 0xCD, 0xFF, 0xFF];
        chunk.extend(build_abcd_le16(&payload));
        let mock = MockTransport::new(vec![chunk]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_2byte_le16,
            |_| true,
            FrameErrorRecovery::SkipAndRetry { header: &HEADER },
            "test",
        )
        .unwrap();
        assert_eq!(result, payload);
        assert!(rx_buf.is_empty());
    }

    #[test]
    fn read_frame_accept_filter_skips_non_matching() {
        // First frame has payload starting with 0x01 (rejected), second with 0x02 (accepted)
        let rejected_payload = vec![0x01, 0xAA, 0xBB];
        let accepted_payload = vec![0x02, 0xCC, 0xDD];
        let frame1 = test_frame_be16(&rejected_payload);
        let frame2 = test_frame_be16(&accepted_payload);

        let mut combined = frame1;
        combined.extend_from_slice(&frame2);
        let mock = MockTransport::new(vec![combined]);
        let mut rx_buf = Vec::new();

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |p| !p.is_empty() && p[0] == 0x02,
            FrameErrorRecovery::Propagate,
            "test",
        )
        .unwrap();
        assert_eq!(result, accepted_payload);
    }

    #[test]
    fn read_frame_existing_data_in_rx_buf() {
        // Frame data is already in rx_buf before read_frame is called
        let payload = vec![0x01, 0x02, 0x03];
        let frame = test_frame_be16(&payload);
        let mock = MockTransport::new(vec![]); // no transport reads needed
        let mut rx_buf = frame;

        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        )
        .unwrap();
        assert_eq!(result, payload);
        assert!(rx_buf.is_empty());
    }

    #[test]
    fn read_frame_caps_rx_buf_when_garbage_spans_calls() {
        // rx_buf is persistent across `read_frame` calls, so a previous
        // call can leave it partially filled. Simulate that: preload it
        // with 4000 bytes of junk, then give the transport 64-byte reads
        // of more junk. The cap should fire on the first iteration where
        // `rx_buf.len() >= 4096` and clear the buffer before returning.
        let garbage = vec![vec![0x55u8; 64]; 10];
        let mock = MockTransport::new(garbage);
        let mut rx_buf = vec![0x55u8; 4000];
        let result = read_frame(
            &mut rx_buf,
            &mock,
            extract_frame_abcd_be16,
            |_| true,
            FrameErrorRecovery::Propagate,
            "test",
        );
        assert!(matches!(result, Err(Error::Timeout)));
        // Cap path clears rx_buf; the MAX_FRAMES_EXAMINED exit path does not.
        assert!(
            rx_buf.is_empty(),
            "rx_buf should have been cleared by the 4 KiB cap (got {} bytes)",
            rx_buf.len()
        );
    }
}
