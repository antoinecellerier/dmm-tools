//! Work out which meter is on the far end of the USB cable from the bytes it
//! sends.
//!
//! Every CP2110 cable enumerates as the same `10C4:EA80`, so the bridge chip
//! says nothing about the meter behind it. This module probes: it sends the
//! commands the families answer, accumulates whatever comes back, and
//! classifies the buffer after every read. Streaming meters (UT8803, UT8802,
//! VC-880) never need a probe — they are identified in whichever window they
//! first speak.
//!
//! What each family sends and what it recognises is the family's own
//! [`Fingerprint`], next to the constants it already puts on the wire; this
//! module is the engine that runs them. Which fingerprints run, and the order
//! their triggers go out in, is derived: membership and preference from
//! [`registry::DEVICES`], the one hard ordering constraint from the
//! fingerprint that needs it. Nothing here names a family. The reasoning
//! lives in `docs/detection-design.md`.

use crate::error::{Error, Result};
use crate::protocol::framing::MAX_EMPTY_READS;
use crate::protocol::registry::{self, SelectableDevice};
use crate::protocol::{DeviceFamily, Evidence, Fingerprint, Probing};
use crate::transport::Transport;
use log::{debug, info, warn};
use std::time::{Duration, Instant};

/// What the probe cascade concluded.
#[derive(Debug)]
pub struct Detected {
    /// The registry entry to open the meter with.
    pub device: &'static SelectableDevice,
    /// The model name the meter reported, when it sent one. Kept even when it
    /// resolves to no registry entry, so the user can be told what answered.
    pub reported_name: Option<String>,
}

/// How long each probe step listens.
///
/// Real time, not the session clock: this paces physical USB. The UT61+ name
/// frame has been seen 144–191 ms after the request on both bridges and the
/// UT8803 streams at 2–3 Hz, so 600 ms clears both. Through the detector, the
/// `init_frames` of a capture on our UT61E+ stamp the ack at 85 ms and the name
/// frame at 193 ms (CP2110, #9), and with the meter off the CP2110 cascade
/// ended in 2.7 s. A step that sends nothing
/// listens for [`LISTEN_ONLY_WINDOW`] instead.
const WINDOW: Duration = Duration::from_millis(600);

/// How long a step that sends nothing listens, on a bridge no probe belongs to.
///
/// There the meter sets the pace. The slowest stream measured, issue #16's
/// UT804, sends a packet every 656 ms, and a [`WINDOW`] holds a whole one only
/// when it starts in the first ~554 ms — about five runs in six. 1.5 s gives
/// two chances.
const LISTEN_ONLY_WINDOW: Duration = Duration::from_millis(1500);

/// Per-read timeout inside a window. Short, because a window ends on its
/// deadline rather than on a single read, and a frame split across reads has
/// to be re-classified promptly.
const READ_TIMEOUT_MS: i32 = 50;

/// Buffer cap. A wrong baud rate or a noisy line can deliver garbage forever;
/// the oldest bytes are dropped so growth stays bounded.
const MAX_RX_BUF: usize = 4096;

/// What the windows of one detection heard that settles nothing yet.
#[derive(Default)]
struct Heard {
    /// A frame that settles the family but not the model — a bare UT61+
    /// reading, stale from an earlier session or caught mid-poll — and the
    /// entry it falls back to. Kept while listening goes on: a name frame
    /// later in the same window outranks it, and when the window ends it
    /// settles detection.
    family_only: Option<&'static SelectableDevice>,
    /// Reads on which two families tied. The tied bytes stay in the buffer,
    /// so every later read ties again: only the first one warns.
    ties: u32,
}

/// The fingerprints worth running on `bridge`, in registry order and each one
/// once: the ones the entries the registry places on that cable point at.
///
/// That is what keeps the AB CD probes off the CH9325, whose UT80x-family
/// meters they mean nothing to, and the UT80x rule off every other bridge,
/// where its frames cannot arrive — without this module knowing either bridge
/// by name. A family has one fingerprint and several entries point at it, so
/// the list is deduplicated by identity.
///
/// `named` narrows it further: the meters the peer's advertised name or
/// advertisement belongs to ([`crate::built_in_meters`]). Either already
/// says which families the meter can be, so the other families' probes stay
/// off it. Empty — an adapter, a cable, a peer neither was heard from —
/// leaves the bridge's whole set.
fn fingerprints_on(bridge: &str, named: &[&'static SelectableDevice]) -> Vec<&'static Fingerprint> {
    let entries = if named.is_empty() {
        crate::devices_on_bridge(bridge)
    } else {
        named
            .iter()
            .copied()
            .filter(|d| crate::is_on_bridge(d, bridge))
            .collect()
    };
    let mut carried: Vec<&'static Fingerprint> = Vec::new();
    for fp in entries.iter().filter_map(|d| d.fingerprint) {
        if !carried.iter().any(|seen| std::ptr::eq(*seen, fp)) {
            carried.push(fp);
        }
    }
    carried
}

/// The triggers `carried` has to send, in the order they go out.
///
/// Registry order is the preference, because [`registry::DEVICES`] lists the
/// most common meters first: that is what puts the UT61+ Get Name — the
/// best-verified probe and the fastest to answer — at the head of the
/// cascade, without this module saying so.
///
/// The one hard constraint is a fingerprint's own [`Fingerprint::send_after`]:
/// it waits until every family it names has had its trigger taken. The UT171
/// connect frame is UT181A opcode `0x0A` (start recording), so SET_MONITOR
/// goes first and a UT181A is identified before the opcode reaches it. A
/// named family whose trigger does not go out on this bridge is ignored —
/// there is nothing there to wait for.
fn probe_order(carried: &[&'static Fingerprint]) -> Vec<&'static Fingerprint> {
    let mut pending: Vec<&'static Fingerprint> = carried
        .iter()
        .copied()
        .filter(|fp| fp.trigger.is_some())
        .collect();
    let sending: Vec<DeviceFamily> = pending.iter().map(|fp| fp.family).collect();
    let mut ordered: Vec<&'static Fingerprint> = Vec::with_capacity(pending.len());

    while !pending.is_empty() {
        // The earliest entry still waiting for nothing. One at a time,
        // rescanning from the top, so a probe that was deferred goes out as
        // soon as its constraint is met rather than at the back of the queue.
        let ready = pending.iter().position(|fp| {
            fp.send_after.iter().all(|needed| {
                !sending.contains(needed) || ordered.iter().any(|o| o.family == *needed)
            })
        });
        match ready {
            Some(i) => ordered.push(pending.remove(i)),
            None => {
                // The declarations contradict each other, so no order
                // satisfies them. Registry order at least still sends every
                // probe, which beats sending none — and the contradiction is
                // a code bug the log has to name.
                let labels: Vec<&str> = pending.iter().map(|fp| fp.label).collect();
                warn!(
                    "detect: the send-after rules of {} cannot all be met; falling back to \
                     registry order",
                    labels.join(", ")
                );
                ordered.append(&mut pending);
            }
        }
    }
    ordered
}

/// Identify the meter answering on `transport`, through the bridge its
/// [`Transport::transport_name`] names.
///
/// Sends each family's trigger in turn and classifies everything that comes
/// back; the receive buffer persists across steps, so a meter that speaks
/// slowly still gets the whole cascade's worth of time.
pub fn detect_device(transport: &dyn Transport) -> Result<Detected> {
    let bridge = transport.transport_name();
    // A transport that keeps the trait's "unknown" carries no meter, so
    // nothing would be probed: a wrapper that forgot to forward the name.
    debug_assert!(
        !crate::devices_on_bridge(bridge).is_empty(),
        "detection on a transport naming no known bridge ({bridge:?})"
    );
    // A link that read a device-information characteristic is the radio of
    // the family whose profile reads one, even when its name matched no
    // entry (renamed, or opened by address): it narrows to that family's
    // entries as a heard name would, and the other families' probes stay
    // off its key characteristic.
    let named = if transport.info_characteristic().is_some() {
        registry::DEVICES
            .iter()
            .copied()
            .filter(|d| d.fingerprint.is_some_and(|fp| fp.claims_info_links))
            .collect()
    } else {
        crate::built_in_meters(transport)
    };
    detect_among(transport, bridge, &named)
}

/// [`detect_device`], `named` being the meters the peer's advertised name
/// or advertisement belongs to: their fingerprints alone run, and when the
/// name is one meter's alone, that meter is what a frame naming no model falls back to.
/// Several meters sharing a name leave the fallback to the frames.
fn detect_among(
    transport: &dyn Transport,
    bridge: &'static str,
    named: &[&'static SelectableDevice],
) -> Result<Detected> {
    let carried = fingerprints_on(bridge, named);
    let probes = probe_order(&carried);
    // A bridge no probe belongs to gets one listen window per family it
    // carries instead: those meters stream on their own, and the window
    // sends nothing — which is what makes probing such a bridge blind safe.
    let probes = if probes.is_empty() {
        carried.clone()
    } else {
        probes
    };

    let mut buf: Vec<u8> = Vec::with_capacity(MAX_RX_BUF);
    let mut probing = Probing {
        advertised: match named {
            [one] => Some(*one),
            _ => None,
        },
        info_characteristic: transport.info_characteristic().map(<[u8]>::to_vec),
        ..Probing::default()
    };
    let mut heard = Heard::default();

    for fp in probes {
        let window = match fp.trigger {
            Some(send) => {
                debug!("detect: probing {bridge} with {}", fp.label);
                send(transport)?;
                probing.sent.push(fp.family);
                WINDOW
            }
            None => {
                debug!("detect: listening on {bridge} for {}", fp.label);
                LISTEN_ONLY_WINDOW
            }
        };
        if let Some(detected) = listen(
            transport, &mut buf, window, fp.label, &carried, &probing, &mut heard,
        )? {
            // The meter's own answer wins over the name its radio advertises;
            // a mismatch is worth a report, not a second guess.
            if let Some(advertised) = probing.advertised.filter(|a| a.id != detected.device.id) {
                warn!(
                    "detect: the meter on {bridge} advertises itself as a {}, but its own reply \
                     identifies the {model}; using the {model} tables",
                    advertised.display_name(),
                    model = detected.device.display_name()
                );
            }
            return Ok(announce(detected, bridge));
        }
        // The family is settled, only the model is not — the remaining
        // probes belong to other families and would go out to a meter we
        // already know the family of.
        if let Some(fallback) = heard.family_only {
            let (device, why) = family_fallback(fallback, probing.advertised, bridge);
            warn!("{why}");
            return Ok(announce(
                Detected {
                    device,
                    reported_name: None,
                },
                bridge,
            ));
        }
    }

    debug!("detect: nothing recognisable on {bridge}");
    Err(Error::DeviceNotIdentified {
        bridge,
        built_in_radio: !named.is_empty(),
    })
}

/// Log the one INFO line the whole detection produces.
fn announce(detected: Detected, bridge: &'static str) -> Detected {
    match &detected.reported_name {
        Some(name) if !detected.device.answers_to(name) => info!(
            "detected {} over {bridge} (the meter reports {name:?})",
            detected.device.display_name()
        ),
        _ => info!("detected {} over {bridge}", detected.device.display_name()),
    }
    detected
}

/// Read for `window` (or until the empty-read cap), classifying the whole
/// buffer after every non-empty read.
///
/// The buffer is the caller's, and never cleared: CP2110 can deliver a single
/// UART byte per HID report, and a frame that straddles a step boundary has to
/// survive it. `label` names the probe this window follows, for the log.
fn listen(
    transport: &dyn Transport,
    buf: &mut Vec<u8>,
    window: Duration,
    label: &str,
    recognisers: &[&'static Fingerprint],
    probing: &Probing,
    heard: &mut Heard,
) -> Result<Option<Detected>> {
    let deadline = Instant::now() + window;
    let mut chunk = [0u8; 64];
    // Consecutive, as in `framing::read_uart_bytes`: the CH9325 answers every
    // idle poll with an empty report, so a meter that is merely between frames
    // would otherwise spend the whole cap long before the deadline. At one
    // such report every ~12 ms the cap is ~3 s, past the longest window.
    let mut empty_reads = 0usize;

    while empty_reads < MAX_EMPTY_READS && Instant::now() < deadline {
        let n = transport.read_timeout(&mut chunk, READ_TIMEOUT_MS)?;
        if n == 0 {
            empty_reads += 1;
            continue;
        }
        empty_reads = 0;
        push(buf, &chunk[..n]);
        match classify(buf, recognisers, probing) {
            Verdict::Claim(Evidence::Model {
                device,
                reported_name,
            }) => {
                debug!(
                    "detect: {} identified from {} received bytes during {label}",
                    device.id,
                    buf.len()
                );
                return Ok(Some(Detected {
                    device,
                    reported_name,
                }));
            }
            Verdict::Claim(Evidence::FamilyOnly { fallback }) => heard.family_only = Some(fallback),
            Verdict::Tie(family, other) => {
                heard.ties += 1;
                if heard.ties == 1 {
                    warn!(
                        "detect: the {family} and {other} rules claim the same bytes with \
                         equal confidence; identifying neither and listening on"
                    );
                } else {
                    debug!("detect: the {family} and {other} rules still tie");
                }
            }
            Verdict::Nothing => {}
        }
    }
    Ok(None)
}

/// Append `bytes`, dropping the oldest data past [`MAX_RX_BUF`].
fn push(buf: &mut Vec<u8>, bytes: &[u8]) {
    buf.extend_from_slice(bytes);
    if buf.len() > MAX_RX_BUF {
        let excess = buf.len() - MAX_RX_BUF;
        buf.drain(..excess);
    }
}

/// How much a rule's answer is worth, weakest first.
///
/// This is what arbitrates when two rules claim the same bytes, in place of a
/// hand-ordered list of families: the ranking is a property of the evidence,
/// which each rule already knows about itself.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Strength {
    /// A model claimed by a rule whose extractor validates no 16-bit
    /// checksum: UT8802, UT80x, ZOTEK, the BU-86X series, the 121GW, whose
    /// 8-bit XOR passes one window in 256, and OWON frames with no model
    /// code read, which carry no checksum at all. The UT8802's `0xAC`
    /// format passes roughly 1% of random bytes, and a UT181A frame is full
    /// of arbitrary float32 bytes.
    Unchecksummed,
    /// A checksummed frame that settles the family but names no model — a
    /// bare UT61+ reading. Above an unchecksummed claim, below anything that
    /// picks a model with a checksum behind it.
    FamilyOnly,
    /// A model claimed from a frame whose checksum held.
    Checksummed,
    /// A model the meter named itself: the UT61+ name frame, which tells
    /// the siblings of that family apart, and an OWON meter's model code,
    /// which its link read at bring-up.
    Named,
}

/// What one rule's answer is worth: a checksum behind it, and whether the
/// meter named itself, are all it takes to rank it.
fn strength(fp: &Fingerprint, evidence: &Evidence) -> Strength {
    match evidence {
        Evidence::Model {
            reported_name: Some(_),
            ..
        } => Strength::Named,
        Evidence::Model { .. } if fp.checksummed => Strength::Checksummed,
        Evidence::Model { .. } => Strength::Unchecksummed,
        Evidence::FamilyOnly { .. } => Strength::FamilyOnly,
    }
}

/// What [`classify`] made of the buffer.
enum Verdict {
    /// The strongest evidence, which no other family matched.
    Claim(Evidence),
    /// Two families claimed the same bytes just as strongly.
    Tie(DeviceFamily, DeviceFamily),
    /// No rule claimed anything.
    Nothing,
}

/// Classify everything received so far: every rule runs, and the strongest
/// evidence wins.
///
/// Two rules claiming the same bytes at the same [`Strength`] for *different*
/// families is a coincidence — a 2^-16 checksum collision, or a rule that
/// claims too much — and nothing is identified from it: the caller warns,
/// naming both, and keeps listening.
///
/// Extractor errors are ignored inside every recogniser: to a classifier
/// "this is not that format here" is the answer, not a failure, and a
/// checksum mismatch at one offset says nothing about the next.
fn classify(buf: &[u8], recognisers: &[&'static Fingerprint], probing: &Probing) -> Verdict {
    let mut best: Option<(Strength, DeviceFamily, Evidence)> = None;
    let mut tied_with: Option<DeviceFamily> = None;

    for fp in recognisers {
        let Some(evidence) = (fp.recognise)(buf, probing) else {
            continue;
        };
        let rank = strength(fp, &evidence);
        if let Some((top, family, _)) = &best {
            if rank < *top {
                continue;
            }
            if rank == *top {
                if *family != fp.family {
                    tied_with = Some(fp.family);
                }
                continue;
            }
        }
        // Strictly stronger than anything seen, which also settles any tie
        // between the weaker claims below it.
        tied_with = None;
        best = Some((rank, fp.family, evidence));
    }

    match (best, tied_with) {
        (None, _) => Verdict::Nothing,
        (Some((_, family, _)), Some(other)) => Verdict::Tie(family, other),
        (Some((_, _, evidence)), None) => Verdict::Claim(evidence),
    }
}

/// The entry a detection that settled only the family opens, and the warning
/// that says which and why.
///
/// A meter with the radio built in named its model in the name it advertises
/// (`advertised`, when that name is its alone), and its ranges are not the
/// family fallback's: a UT60BT's V position starts at 999.9mV, the UT61E+'s
/// at 2.2V (ut61-family spec §9). Every other link — an adapter, a cable —
/// gets `fallback`, the entry the rule named.
fn family_fallback(
    fallback: &'static SelectableDevice,
    advertised: Option<&'static SelectableDevice>,
    bridge: &str,
) -> (&'static SelectableDevice, String) {
    let unnamed = format!(
        "detect: a frame in the {} format arrived on {bridge} but the meter never named its model",
        fallback.family
    );
    match advertised.filter(|d| d.family == fallback.family) {
        Some(device) => (
            device,
            format!(
                "{unnamed}; falling back to the {} tables, the model its Bluetooth name \
                 advertises",
                device.display_name()
            ),
        ),
        None => (
            fallback,
            format!(
                "{unnamed}; falling back to the {} tables",
                fallback.display_name()
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::framing::{build_abcd_le16, test_frame_be16};
    use crate::protocol::ut61eplus::command::Command;
    use crate::protocol::ut171::connect_frame;
    use crate::protocol::ut181a::parse::tests::{real_frame_temp_dual_probe, real_frame_vac_hz};
    use crate::protocol::ut181a::set_monitor_frame;
    use crate::protocol::ut8803::frame::{test_frame_ut8803, test_ut8803_body};
    use crate::protocol::vc8x0::vc890::{ACK_FRAME, POLL_FRAME};
    use crate::protocol::vc8x0::{MSG_TYPE_LIVE_DATA, Vc8x0Model, vc890::Vc890Model};
    use crate::transport::mock::MockTransport;
    use std::cell::{OnceCell, RefCell};
    use std::collections::VecDeque;

    /// A packet from issue #16's UT804: DC V, digits 00000, open leads.
    const ISSUE16_DC_V_ZERO: [u8; 11] = [
        0xB0, 0xB0, 0xB0, 0xB0, 0xB0, 0x31, 0x31, 0xB0, 0x31, 0x0D, 0x8A,
    ];

    /// The two frames a UT61+ answers Get Name with: the ack, then the ASCII
    /// name. The bytes our UT61E+ sends over CP2110, and what
    /// `protocol::ut61eplus`'s own tests pin.
    fn ack_frame() -> Vec<u8> {
        test_frame_be16(&[0xFF, 0x00])
    }
    fn name_frame() -> Vec<u8> {
        test_frame_be16(b"UT61E+")
    }

    /// A meter that only speaks when it is asked the right question.
    ///
    /// `MockTransport` replays its queue regardless of what was written, so it
    /// cannot express "silent until the trigger arrives" — which is exactly
    /// what separates a UT181A from a UT171, and a VC-890 from a VC-880. It
    /// covers the meters that stream unprompted; this one covers the rest.
    /// Modelled on `VoltsDial` in `protocol::ut61eplus`.
    struct ScriptedMeter {
        /// `(trigger, reply)`: the reply is queued when exactly those bytes
        /// are written.
        script: Vec<(Vec<u8>, Vec<u8>)>,
        queued: RefCell<VecDeque<Vec<u8>>>,
        /// The bridge it is reached through, a CP2110 unless [`Self::on`].
        bridge: &'static str,
    }

    impl ScriptedMeter {
        /// A meter that answers `trigger` with `reply` and is otherwise silent.
        fn answering(trigger: &[u8], reply: Vec<u8>) -> Self {
            Self {
                script: vec![(trigger.to_vec(), reply)],
                queued: RefCell::new(VecDeque::new()),
                bridge: "CP2110",
            }
        }

        /// The same meter reached through `bridge`.
        fn on(mut self, bridge: &'static str) -> Self {
            self.bridge = bridge;
            self
        }
    }

    impl Transport for ScriptedMeter {
        fn transport_name(&self) -> &'static str {
            self.bridge
        }

        fn link(&self) -> Option<crate::transport::Link> {
            None
        }

        fn write(&self, data: &[u8]) -> Result<()> {
            for (trigger, reply) in &self.script {
                if data == trigger.as_slice() {
                    self.queued.borrow_mut().push_back(reply.clone());
                }
            }
            Ok(())
        }

        /// A frame longer than the caller's buffer is split across reads, as
        /// a bridge splits one over several HID reports — the VC-890's live
        /// frame is 66 bytes and never arrives in one.
        fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
            let mut queued = self.queued.borrow_mut();
            let Some(frame) = queued.pop_front() else {
                return Ok(0);
            };
            let len = frame.len().min(buf.len());
            buf[..len].copy_from_slice(&frame[..len]);
            if len < frame.len() {
                queued.push_front(frame[len..].to_vec());
            }
            Ok(len)
        }
    }

    /// A CH9325 whose meter is between packets when the listen starts: each
    /// read takes ~12 ms, the bridge's idle report interval, and carries
    /// nothing until `silent_for` has passed since the first read. Then
    /// `packet` arrives in one read: a read per byte made the test hang on
    /// a dozen real-time sleeps fitting the window's slack on a loaded CI
    /// runner, and `the_ch9325_window_writes_nothing` covers single bytes.
    struct PacedStream {
        silent_for: Duration,
        packet: RefCell<VecDeque<u8>>,
        first_read: OnceCell<Instant>,
    }

    impl Transport for PacedStream {
        fn transport_name(&self) -> &'static str {
            "CH9325"
        }

        fn link(&self) -> Option<crate::transport::Link> {
            None
        }

        fn write(&self, _data: &[u8]) -> Result<()> {
            Ok(())
        }

        fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
            let first = *self.first_read.get_or_init(Instant::now);
            std::thread::sleep(Duration::from_millis(12));
            if first.elapsed() < self.silent_for {
                return Ok(0);
            }
            let mut packet = self.packet.borrow_mut();
            let len = packet.len().min(buf.len());
            for (slot, byte) in buf.iter_mut().zip(packet.drain(..len)) {
                *slot = byte;
            }
            Ok(len)
        }
    }

    /// A LE16 measurement payload of `len` bytes, shaped like a UT171 or
    /// UT181A reading: type 0x02, two status bytes, the mode, then zeros.
    fn le16_measurement_payload(len: usize) -> Vec<u8> {
        let mut payload = vec![0u8; len];
        payload[0] = 0x02; // response type = measurement
        payload[2] = 0x01; // auto range, on either family
        payload
    }

    /// A UT61+ measurement frame, as one arrives from a meter mid-poll.
    fn ut61plus_reading() -> Vec<u8> {
        test_frame_be16(&[
            0x02, 0x30, 0x20, 0x30, 0x2E, 0x30, 0x30, 0x30, 0x34, 0x00, 0x02, 0x30, 0x30, 0x30,
        ])
    }

    /// A mock on a CP2110, replaying `responses`.
    fn cp2110(responses: Vec<Vec<u8>>) -> MockTransport {
        MockTransport::new(responses).on_bridge("CP2110")
    }

    #[test]
    fn ut61eplus_answers_get_name_with_whole_frames() {
        let mock = cp2110(vec![ack_frame(), name_frame()]);
        let detected = detect_device(&mock).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name.as_deref(), Some("UT61E+"));
        // The name arrives in the first window, so nothing after Get Name is
        // ever sent to a meter that answers it.
        let written = mock.written.borrow();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0], Command::GetName.encode());
    }

    /// CP2110 can deliver one UART byte per HID report, with idle polls in
    /// between: the classifier has to accumulate and re-run after every read.
    #[test]
    fn ut61eplus_name_arrives_one_byte_at_a_time() {
        let mut reports: Vec<Vec<u8>> = Vec::new();
        for byte in ack_frame().iter().chain(name_frame().iter()) {
            reports.push(Vec::new()); // an HID report with no UART payload
            reports.push(vec![*byte]);
        }
        let mock = cp2110(reports);
        let detected = detect_device(&mock).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name.as_deref(), Some("UT61E+"));
    }

    /// The cap on empty reads guards against a transport that never blocks,
    /// not against a meter pacing its frames: the CH9325 answers every idle
    /// poll with an empty report, so one window can hold many times the cap
    /// in total and still be a meter answering normally.
    #[test]
    fn idle_reports_between_frames_do_not_end_a_window_early() {
        const IDLE_PER_BYTE: usize = 40;
        let mut reports: Vec<Vec<u8>> = Vec::new();
        for byte in ack_frame().iter().chain(name_frame().iter()) {
            reports.extend(vec![Vec::new(); IDLE_PER_BYTE]);
            reports.push(vec![*byte]);
        }
        let empty = reports.iter().filter(|r| r.is_empty()).count();
        assert!(
            empty > MAX_EMPTY_READS,
            "{empty} idle reports is under the cap"
        );
        let mock = cp2110(reports);
        let detected = detect_device(&mock).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name.as_deref(), Some("UT61E+"));
        // Still inside the first window, so no other family's trigger went out.
        assert_eq!(
            mock.written.borrow().as_slice(),
            &[Command::GetName.encode().to_vec()]
        );
    }

    /// The CH9329 does not purge its RX buffer on open, so a reading from an
    /// earlier session can arrive before the name. The name outranks it.
    #[test]
    fn a_stale_measurement_frame_does_not_outrank_the_name() {
        let mock = cp2110(vec![ut61plus_reading(), ack_frame(), name_frame()]);
        let detected = detect_device(&mock).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name.as_deref(), Some("UT61E+"));
    }

    /// A meter that only ever sends a measurement frame is still a UT61+, and
    /// the UT61E+ tables are the family fallback — but no model is claimed.
    #[test]
    fn a_lone_measurement_frame_falls_back_to_the_family() {
        let mock = cp2110(vec![ut61plus_reading()]);
        let detected = detect_device(&mock).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name, None);
        // The family is known after the name window, so no other family's
        // trigger goes out to it.
        assert_eq!(
            mock.written.borrow().as_slice(),
            &[Command::GetName.encode().to_vec()]
        );
    }

    /// A Bluetooth peer that advertises `name`, as `Ble` reports one.
    struct Advertising {
        inner: MockTransport,
        name: &'static str,
        /// What the link read at bring-up, as OWON's profile reads FFF2.
        info: Option<Vec<u8>>,
        /// The registry advertisement the search took it by.
        advert: Option<&'static crate::transport::Advert>,
    }

    impl Advertising {
        fn new(name: &'static str, responses: Vec<Vec<u8>>) -> Self {
            Self {
                inner: MockTransport::new(responses),
                name,
                info: None,
                advert: None,
            }
        }

        /// The name one UT60BT advertises.
        fn ut60bt(responses: Vec<Vec<u8>>) -> Self {
            Self::new("UT60BTk", responses)
        }
    }

    impl Transport for Advertising {
        fn transport_name(&self) -> &'static str {
            crate::BLUETOOTH
        }

        fn link(&self) -> Option<crate::transport::Link> {
            self.inner.link()
        }

        fn write(&self, data: &[u8]) -> Result<()> {
            self.inner.write(data)
        }

        fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
            self.inner.read_timeout(buf, timeout_ms)
        }

        fn set_baud(&self, baud: u32) -> Result<()> {
            self.inner.set_baud(baud)
        }

        fn advertised_name(&self) -> Option<&str> {
            Some(self.name)
        }

        fn info_characteristic(&self) -> Option<&[u8]> {
            self.info.as_deref()
        }

        fn advert(&self) -> Option<&'static crate::transport::Advert> {
            self.advert
        }
    }

    /// What a silent peer on the radio, whose writes land in `mock`, was sent
    /// before detection gave up on it, and whether the error called the link
    /// a meter's own radio.
    fn probes_to_silent(transport: &dyn Transport, mock: &MockTransport) -> (Vec<Vec<u8>>, bool) {
        match detect_device(transport) {
            Err(Error::DeviceNotIdentified { built_in_radio, .. }) => {
                (mock.written.take(), built_in_radio)
            }
            other => panic!("silence identified as {other:?}"),
        }
    }

    /// Every probe the Bluetooth link carries, in the order they go out.
    fn every_bluetooth_probe() -> Vec<Vec<u8>> {
        vec![
            Command::GetName.encode().to_vec(),
            set_monitor_frame(),
            connect_frame(),
        ]
    }

    /// A meter's own name says which families it can be: a UT60BT gets the
    /// UT61+ Get Name alone, never the UT181A's or the UT171's probes, and
    /// the error calls the link its own radio.
    #[test]
    fn a_meters_own_name_keeps_the_other_families_probes_off_it() {
        let meter = Advertising::ut60bt(vec![]);
        let (sent, built_in_radio) = probes_to_silent(&meter, &meter.inner);
        assert_eq!(sent, [Command::GetName.encode().to_vec()]);
        assert!(built_in_radio);
    }

    /// An adapter's name belongs to no meter, and neither does a peer opened
    /// by address with no name heard: both get every probe the link carries.
    #[test]
    fn a_peer_no_meter_advertises_gets_every_probe() {
        let adapter = Advertising::new("UT-D07B", vec![]);
        let (sent, built_in_radio) = probes_to_silent(&adapter, &adapter.inner);
        assert_eq!(sent, every_bluetooth_probe());
        assert!(!built_in_radio);

        let unnamed = MockTransport::new(vec![]).on_bridge(crate::BLUETOOTH);
        let (sent, built_in_radio) = probes_to_silent(&unnamed, &unnamed);
        assert_eq!(sent, every_bluetooth_probe());
        assert!(!built_in_radio);
    }

    /// Two made-up meters with the radio built in that advertise one name,
    /// on the fingerprints of `families`' first registry entries.
    fn sharing_a_name(families: [DeviceFamily; 2]) -> Vec<&'static SelectableDevice> {
        families
            .into_iter()
            .zip(["first", "second"])
            .map(|(family, id)| {
                let base = registry::DEVICES
                    .iter()
                    .copied()
                    .find(|d| d.family == family)
                    .unwrap();
                &*Box::leak(Box::new(SelectableDevice {
                    id,
                    links: &[crate::BLUETOOTH],
                    detection_verified: &[],
                    bluetooth_names: &["Shared DMM"],
                    bluetooth_adverts: &[],
                    ..*base
                }))
            })
            .collect()
    }

    /// A name several meters share runs the fingerprints of those meters
    /// alone, each family's once, and none of the others'.
    #[test]
    fn a_shared_name_runs_the_fingerprints_of_the_meters_sharing_it() {
        let meter = Advertising::new("Shared DMM", vec![]);
        let named = sharing_a_name([DeviceFamily::Ut171, DeviceFamily::Ut181a]);
        let err = detect_among(&meter, crate::BLUETOOTH, &named).unwrap_err();
        assert!(matches!(
            err,
            Error::DeviceNotIdentified {
                built_in_radio: true,
                ..
            }
        ));
        // The UT181A goes first, as its constraint with the UT171 says.
        assert_eq!(
            meter.inner.written.take(),
            [set_monitor_frame(), connect_frame()]
        );

        let meter = Advertising::new("Shared DMM", vec![]);
        let named = sharing_a_name([DeviceFamily::Ut61EPlus, DeviceFamily::Ut61EPlus]);
        assert!(detect_among(&meter, crate::BLUETOOTH, &named).is_err());
        assert_eq!(
            meter.inner.written.take(),
            [Command::GetName.encode().to_vec()]
        );
    }

    /// A name several meters share names none of them: a frame that names no
    /// model gets the family's fallback, not one of the sharers.
    #[test]
    fn a_shared_name_picks_no_model() {
        let meter = Advertising::new("Shared DMM", vec![ut61plus_reading()]);
        let named = sharing_a_name([DeviceFamily::Ut61EPlus, DeviceFamily::Ut61EPlus]);
        let detected = detect_among(&meter, crate::BLUETOOTH, &named).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name, None);
    }

    /// A UT60BT whose name reply went missing still reads with its own
    /// tables: the name it advertises already picked the model.
    #[test]
    fn a_built_in_meter_that_never_names_itself_falls_back_to_its_own_entry() {
        let meter = Advertising::ut60bt(vec![ut61plus_reading()]);
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "ut60bt");
        assert_eq!(detected.reported_name, None);
    }

    /// The meter's own name reply outranks the name its radio advertises.
    #[test]
    fn a_name_reply_outranks_the_advertised_name() {
        let meter = Advertising::ut60bt(vec![ack_frame(), name_frame()]);
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name.as_deref(), Some("UT61E+"));
    }

    /// A name reply no registry entry carries opens the advertised model on a
    /// meter with Bluetooth built in, and the UT61E+ everywhere else.
    #[test]
    fn an_unknown_name_falls_back_to_the_advertised_model() {
        let unknown = || vec![ack_frame(), test_frame_be16(b"UT216XD")];
        let meter = Advertising::ut60bt(unknown());
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "ut60bt");
        assert_eq!(detected.reported_name.as_deref(), Some("UT216XD"));

        let detected = detect_device(&cp2110(unknown())).unwrap();
        assert_eq!(detected.device.id, "ut61eplus");
        assert_eq!(detected.reported_name.as_deref(), Some("UT216XD"));
    }

    /// The warning names the entry fallen back to and why; an adapter or a
    /// cable keeps the family fallback and its wording.
    #[test]
    fn the_family_fallback_says_which_tables_and_why() {
        let fallback = &crate::protocol::ut61eplus::devices::UT61EPLUS;
        let (device, why) = family_fallback(fallback, None, "CP2110");
        assert_eq!(device.id, "ut61eplus");
        assert_eq!(
            why,
            "detect: a frame in the UT61+/UT161 format arrived on CP2110 but the meter never named its model; \
             falling back to the UNI-T UT61E+ tables"
        );
        let ut60bt = registry::find_device("ut60bt");
        let (device, why) = family_fallback(fallback, ut60bt, crate::BLUETOOTH);
        assert_eq!(device.id, "ut60bt");
        assert_eq!(
            why,
            "detect: a frame in the UT61+/UT161 format arrived on Bluetooth but the meter never named its model; \
             falling back to the UNI-T UT60BT tables, the model its Bluetooth name advertises"
        );
    }

    /// Real UT181A frames, the ones `ut181a::parse` pins: 32 and 57 payload
    /// bytes, both well past the length only a UT181A reaches. They arrive
    /// only after SET_MONITOR, as the meter does on the bench.
    #[test]
    fn ut181a_real_frames_after_set_monitor() {
        for payload in [real_frame_temp_dual_probe(), real_frame_vac_hz()] {
            let meter = ScriptedMeter::answering(&set_monitor_frame(), build_abcd_le16(&payload));
            let detected = detect_device(&meter).unwrap();
            assert_eq!(detected.device.id, "ut181a", "payload {}", payload.len());
            assert_eq!(detected.reported_name, None);
        }
    }

    /// A UT181A in its shortest normal format is 19 payload bytes — inside
    /// the UT171's range. The probe that elicited it is what decides.
    #[test]
    fn a_short_le16_frame_after_set_monitor_is_a_ut181a() {
        let meter = ScriptedMeter::answering(
            &set_monitor_frame(),
            build_abcd_le16(&le16_measurement_payload(19)),
        );
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "ut181a");
    }

    /// The same frame after the UT171 connect instead: a UT181A would have
    /// answered the probe before.
    #[test]
    fn a_short_le16_frame_after_the_connect_is_a_ut171() {
        let meter = ScriptedMeter::answering(
            &connect_frame(),
            build_abcd_le16(&le16_measurement_payload(15)),
        );
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "ut171");
    }

    /// The UT8803 streams without being asked, so it is identified in the
    /// first window — before any probe can reach it.
    #[test]
    fn ut8803_stream_is_identified_unprompted() {
        let mock = cp2110(vec![test_frame_ut8803(&test_ut8803_body())]);
        let detected = detect_device(&mock).unwrap();
        assert_eq!(detected.device.id, "ut8803");
    }

    /// The VC-890 is polled: it answers only the `0x5E` that follows the
    /// three acks, in the last step of the cascade.
    #[test]
    fn vc890_answers_only_the_poll() {
        let mut payload = vec![b'0'; Vc890Model::PAYLOAD_LEN];
        payload[0] = MSG_TYPE_LIVE_DATA;
        let meter = ScriptedMeter::answering(&POLL_FRAME, test_frame_be16(&payload));
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "vc890");
    }

    /// The BU-86X's meters answer only a reading request naming their
    /// series; its reply's model bytes name it (bm86x spec §4.2).
    #[test]
    fn a_bm86x_answers_its_reading_request() {
        const REQUEST: [u8; 3] = [0x00, 0x86, 0x66];
        // The BM860 sheet's example (bm86x spec §9.1), bytes 20-22 `86`.
        let reply = vec![
            0x00, 0x01, 0x11, 0xF8, 0xA0, 0xDA, 0xA9, 0xA0, 0x00, 0x00, 0x7E, 0xBF, 0xA0, 0xA0,
            0x04, 0x00, 0x86, 0x86, 0x86, 0x86, 0x00, 0x00, 0x00, 0x00,
        ];
        let meter = ScriptedMeter::answering(&REQUEST, reply).on("BU-86X");
        assert_eq!(detect_device(&meter).unwrap().device.id, "bm86x");
        // Nothing answers: each series' request went out, in registry
        // order, and nothing else did.
        let silent = MockTransport::new(Vec::new()).on_bridge("BU-86X");
        assert!(matches!(
            detect_device(&silent),
            Err(Error::DeviceNotIdentified {
                bridge: "BU-86X",
                built_in_radio: false
            })
        ));
        assert_eq!(
            silent.written.borrow().as_slice(),
            [
                REQUEST.to_vec(),
                vec![0x00, 0x82, 0x66],
                vec![0x00, 0x52, 0x66]
            ]
        );
    }

    /// The BM820 sheet's example (bm86x spec §9.2, report II's ID at byte
    /// 10), its model bytes `code`.
    fn bm820_reply(code: u8) -> Vec<u8> {
        vec![
            0x00, 0x10, 0x00, 0xE9, 0xEF, 0xBF, 0xA0, 0x00, 0x6D, 0xBF, 0xA0, 0xCB, 0x00, 0x01,
            0x20, 0x00, code, code, code, code, 0x10, 0x00, 0x00, 0x00,
        ]
    }

    /// A BM52x answers its own sheet's request (bm86x spec §3.1), after the
    /// other two series' have gone unanswered; a BM82x answers the second.
    #[test]
    fn a_bm82x_or_bm52x_answers_its_own_request() {
        let bm52x = ScriptedMeter::answering(&[0x00, 0x52, 0x66], bm820_reply(0x52)).on("BU-86X");
        assert_eq!(detect_device(&bm52x).unwrap().device.id, "bm52x");
        let bm82x = ScriptedMeter::answering(&[0x00, 0x82, 0x66], bm820_reply(0x82)).on("BU-86X");
        assert_eq!(detect_device(&bm82x).unwrap().device.id, "bm82x");
    }

    /// Brymen's programs expect a BM52x to answer the BM82x's request with
    /// its own model bytes (bm86x spec §3.1): the model bytes decide,
    /// whichever request drew them.
    #[test]
    fn model_bytes_decide_whichever_request_drew_them() {
        let meter = ScriptedMeter::answering(&[0x00, 0x82, 0x66], bm820_reply(0x52)).on("BU-86X");
        assert_eq!(detect_device(&meter).unwrap().device.id, "bm52x");
    }

    /// The CH9325 window sends nothing at all, and the UT80x family is the
    /// only one it can identify.
    #[test]
    fn the_ch9325_window_writes_nothing() {
        // Two packets from issue #16's UT804, one byte per report with empty
        // reports between them, joined mid-packet as a real listen would be.
        const DC_V_MINUS_0_0013: [u8; 11] = [
            0xB0, 0xB0, 0xB0, 0x31, 0xB3, 0x31, 0x31, 0xB0, 0xB5, 0x0D, 0x8A,
        ];
        let reports: Vec<Vec<u8>> = ISSUE16_DC_V_ZERO[5..]
            .iter()
            .map(|&b| vec![b])
            .chain(std::iter::repeat_n(Vec::new(), 50))
            .chain(DC_V_MINUS_0_0013.iter().map(|&b| vec![b]))
            .collect();
        let mock = MockTransport::new(reports).on_bridge("CH9325");
        assert_eq!(detect_device(&mock).unwrap().device.id, "ut804");
        assert!(mock.written.borrow().is_empty(), "nothing is sent");
    }

    /// The UT804 sends a packet every 656 ms, so a listen can start just
    /// after one and hear nothing for longer than a probe window. The window
    /// on a bridge that sends nothing still catches the next packet.
    #[test]
    fn a_listen_only_window_waits_out_a_slow_meters_gap() {
        let meter = PacedStream {
            silent_for: Duration::from_millis(700),
            packet: RefCell::new(ISSUE16_DC_V_ZERO.into()),
            first_read: OnceCell::new(),
        };
        assert!(meter.silent_for > WINDOW, "the gap outlasts a probe window");
        assert_eq!(detect_device(&meter).unwrap().device.id, "ut804");
    }

    #[test]
    fn silence_is_not_identified() {
        let mock = cp2110(vec![]);
        let err = detect_device(&mock).unwrap_err();
        assert!(matches!(
            err,
            Error::DeviceNotIdentified {
                bridge: "CP2110",
                built_in_radio: false
            }
        ));
    }

    /// An OWON meter advertising "BDM" gets OWON's listen window alone:
    /// nothing is written, and the model code its link read picks the
    /// entry (owon spec §14.5's B41T+ value and frame).
    #[test]
    fn bdm_with_its_model_code_opens_that_entry_and_sends_nothing() {
        let frame = vec![0x24, 0xF0, 0x04, 0x00, 0x03, 0x00];
        let mut meter = Advertising::new("BDM", vec![frame]);
        meter.info = Some(vec![0x29, 0xFF, 0x00, 0x01, 0x02, 0x00]);
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "b41t+");
        assert_eq!(detected.reported_name.as_deref(), Some("B41T+"));
        assert!(meter.inner.written.borrow().is_empty());

        // With no model code read, two frames in a row open the B35T+. Each
        // comes in a notification of its own, as on the meter.
        let frames = crate::protocol::owon::frame::tests::VECTORS.map(|v| v.to_vec());
        let meter = Advertising::new("BDM", frames.to_vec());
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "b35t+");
        assert_eq!(detected.reported_name, None);
        assert!(meter.inner.written.borrow().is_empty());

        // Under a name one 6-byte entry alone lists, the same frames open
        // that entry.
        let meter = Advertising::new("CM2100B", frames.to_vec());
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "cm2100b");
        assert_eq!(detected.reported_name, None);
        assert!(meter.inner.written.borrow().is_empty());

        // And a 15-byte entry's own name opens it on a frame's worth of
        // bytes, as its model code would.
        let meter = Advertising::new("OW67B", vec![vec![0x00; 15]]);
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "ow67b");
        assert!(meter.inner.written.borrow().is_empty());
    }

    /// A renamed OWON meter, or one opened by address, whose link read its
    /// model code: OWON's listen window alone, and nothing is written.
    #[test]
    fn a_renamed_owon_meter_with_its_model_code_gets_no_probe() {
        let mut meter = Advertising::new("My meter", vec![]);
        meter.info = Some(vec![0x29, 0xFF, 0x00, 0x01, 0x02, 0x00]);
        let (sent, built_in_radio) = probes_to_silent(&meter, &meter.inner);
        assert!(sent.is_empty(), "{sent:02X?}");
        assert!(built_in_radio);

        let frame = vec![0x24, 0xF0, 0x04, 0x00, 0x03, 0x00];
        let mut meter = Advertising::new("My meter", vec![frame]);
        meter.info = Some(vec![0x29, 0xFF, 0x00, 0x01, 0x02, 0x00]);
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "b41t+");
        assert!(meter.inner.written.borrow().is_empty());
    }

    /// OWON's frames, run past every rule a Bluetooth link carries: only
    /// OWON's claims them.
    #[test]
    fn an_owon_stream_is_claimed_by_owon_alone() {
        let stream = crate::protocol::owon::frame::tests::stream().repeat(3);
        let probing = Probing::default();
        let claims: Vec<DeviceFamily> = fingerprints_on(crate::BLUETOOTH, &[])
            .iter()
            .filter(|fp| (fp.recognise)(&stream, &probing).is_some())
            .map(|fp| fp.family)
            .collect();
        assert_eq!(claims, [DeviceFamily::Owon]);
    }

    /// The HP-7200-APP's and HP-770HC-APP's frames, after the handshake
    /// reply that may still arrive, run past every rule a Bluetooth link
    /// carries: only AiLink's claims them.
    #[test]
    fn an_ailink_stream_is_claimed_by_ailink_alone() {
        use crate::protocol::ailink::tests::{example, hex, second};
        let reply = hex("A6 11 24 DF AC BB F0 E7 D1 B1 D8 E2 8A 6D 88 F9 42 5C 9F 43");
        let stream = [reply, [example(), second()].concat().repeat(3)].concat();
        let probing = Probing::default();
        let claims: Vec<DeviceFamily> = fingerprints_on(crate::BLUETOOTH, &[])
            .iter()
            .filter(|fp| (fp.recognise)(&stream, &probing).is_some())
            .map(|fp| fp.family)
            .collect();
        assert_eq!(claims, [DeviceFamily::Ailink]);
    }

    /// A peer taken by AiLink's advertisement, under the SDK's name, is an
    /// HP-7200-APP: AiLink's listen window alone runs, nothing is written,
    /// the error calls the link the meter's own radio, and its frames open
    /// its entry.
    #[test]
    fn an_ailink_advert_keeps_every_probe_off_the_meter() {
        use crate::protocol::ailink::tests::{example, second};
        let ailink = || {
            let mut meter = Advertising::new("AiLink_XXXX", vec![]);
            meter.advert = Some(&crate::protocol::ailink::devices::ADVERT);
            meter
        };
        let meter = ailink();
        let ids: Vec<&str> = crate::built_in_meters(&meter)
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, ["hp7200app"]);
        let (sent, built_in_radio) = probes_to_silent(&meter, &meter.inner);
        assert!(sent.is_empty(), "{sent:02X?}");
        assert!(built_in_radio);

        let mut meter = ailink();
        meter.inner = MockTransport::new(vec![[example(), second()].concat()]);
        let detected = detect_device(&meter).unwrap();
        assert_eq!(detected.device.id, "hp7200app");
        assert!(meter.inner.written.borrow().is_empty());

        // Without the advertisement, the SDK's name is no meter's.
        let unnamed = Advertising::new("AiLink_XXXX", vec![]);
        assert!(crate::built_in_meters(&unnamed).is_empty());
    }

    /// The full cascade as it comes out of the registry and the rules: Get
    /// Name first (the registry's first entry, and the most verified probe),
    /// SET_MONITOR before the UT171 connect because the UT171 asks to be sent
    /// after it, then the VC-890 ack burst and poll. Pinned byte for byte, so
    /// a registry reshuffle that moves a probe fails here.
    #[test]
    fn the_probes_go_out_in_the_designed_order() {
        let mock = cp2110(vec![]);
        assert!(detect_device(&mock).is_err());
        let written = mock.written.borrow();
        assert_eq!(
            written[0],
            Command::GetName.encode(),
            "Get Name is always first"
        );
        assert_eq!(
            *written,
            vec![
                Command::GetName.encode().to_vec(),
                set_monitor_frame(),
                connect_frame(),
                ACK_FRAME.to_vec(),
                ACK_FRAME.to_vec(),
                ACK_FRAME.to_vec(),
                POLL_FRAME.to_vec(),
            ]
        );
    }

    /// A garbage flood (wrong baud, noisy line) must neither grow the buffer
    /// without bound nor stop the cascade from finishing.
    #[test]
    fn a_garbage_flood_stays_bounded_and_finishes() {
        // `AB CD 00` repeated: a header at every third offset, none of which
        // can ever complete a frame, so the classifier walks them all.
        let junk: Vec<u8> = [0xABu8, 0xCD, 0x00]
            .iter()
            .cycle()
            .take(64)
            .copied()
            .collect();
        let mock = cp2110(vec![junk; 200]);
        assert!(matches!(
            detect_device(&mock),
            Err(Error::DeviceNotIdentified { .. })
        ));
    }

    #[test]
    fn push_drops_the_oldest_bytes_at_the_cap() {
        let mut buf = Vec::new();
        for _ in 0..(MAX_RX_BUF / 64 + 10) {
            push(&mut buf, &[0xAA; 64]);
            assert!(buf.len() <= MAX_RX_BUF, "buffer grew to {}", buf.len());
        }
        assert_eq!(buf.len(), MAX_RX_BUF);
    }

    /// The registry, not this module, says which rules a bridge gets, and in
    /// which order: exactly the families `devices_on_bridge` yields there,
    /// each one once though six registry entries share the UT61+'s.
    #[test]
    fn the_registry_decides_which_fingerprints_a_bridge_gets() {
        let families = |bridge: &str| -> Vec<DeviceFamily> {
            fingerprints_on(bridge, &[])
                .iter()
                .map(|fp| fp.family)
                .collect()
        };
        // The CH9325 carries the UT80x family (UT803/UT804, UT71, VC9x0)
        // and nothing else.
        assert_eq!(families("CH9325"), vec![DeviceFamily::Ut80x]);
        // The UT-D07B gets the probes of the families UNI-T lists for it, and
        // not the UT80x's — the UT71 is on the UT-D07A, a different adapter.
        // The ZOTEK meters, the 121GW, the BM78xBT, OWON's meters and the
        // HP-7200-APP and HP-770HC-APP have the radio built in.
        assert_eq!(
            families(crate::BLUETOOTH),
            vec![
                DeviceFamily::Ut61EPlus,
                DeviceFamily::Ut171,
                DeviceFamily::Ut181a,
                DeviceFamily::Zotek,
                DeviceFamily::Eevblog121gw,
                DeviceFamily::Bm78xbt,
                DeviceFamily::Owon,
                DeviceFamily::Ailink,
            ],
            "the registry places these families on the UT-D07B"
        );
        // Every AB CD family: the UT61+, the two bench meters, the LE16 twins
        // and the Voltcraft pair.
        assert_eq!(
            families("CP2110"),
            vec![
                DeviceFamily::Ut61EPlus,
                DeviceFamily::Ut8802,
                DeviceFamily::Ut8803,
                DeviceFamily::Ut171,
                DeviceFamily::Ut181a,
                DeviceFamily::Vc880,
                DeviceFamily::Vc890,
            ]
        );
        // The CH9329 carries the three handhelds seen on it — a UT61B+ is
        // verified there (issue #19) — and not the CP2110-only bench meters.
        assert_eq!(
            families("CH9329"),
            vec![
                DeviceFamily::Ut61EPlus,
                DeviceFamily::Ut171,
                DeviceFamily::Ut181a,
            ]
        );
        for bridge in ["CP2110", "CH9329"] {
            assert!(!families(bridge).contains(&DeviceFamily::Ut80x), "{bridge}");
        }
        // The BU-86X carries Brymen's meters that speak its protocol, and
        // they are on no other link.
        let brymen = [
            DeviceFamily::Bm86x,
            DeviceFamily::Bm82x,
            DeviceFamily::Bm52x,
        ];
        assert_eq!(families("BU-86X"), brymen);
        for bridge in ["CP2110", "CH9329", "CH9325", crate::BLUETOOTH] {
            for family in brymen {
                assert!(!families(bridge).contains(&family), "{bridge}");
            }
        }
        assert!(fingerprints_on("no such bridge", &[]).is_empty());
    }

    /// The `0x0A` constraint, derived: whatever the registry order, the
    /// UT181A's SET_MONITOR goes out before the UT171 connect — on whichever
    /// cable the two share.
    #[test]
    fn the_ut181a_is_probed_before_the_ut171() {
        for bridge in ["CP2110", "CH9329"] {
            let order: Vec<DeviceFamily> = probe_order(&fingerprints_on(bridge, &[]))
                .iter()
                .map(|fp| fp.family)
                .collect();
            let at = |family| {
                order
                    .iter()
                    .position(|f| *f == family)
                    .unwrap_or_else(|| panic!("{family} sends nothing on {bridge}"))
            };
            assert!(
                at(DeviceFamily::Ut181a) < at(DeviceFamily::Ut171),
                "{bridge}"
            );
        }
    }

    /// Recognises nothing: a synthetic fingerprint is only ever asked what it
    /// sends and what it waits for.
    fn recognise_nothing(_buf: &[u8], _probing: &Probing) -> Option<Evidence> {
        None
    }

    fn send_nothing(_transport: &dyn Transport) -> Result<()> {
        Ok(())
    }

    /// A trigger that waits for a family no bridge here carries.
    static WAITS_FOR_AN_ABSENT_FAMILY: Fingerprint = Fingerprint {
        family: DeviceFamily::Vc890,
        label: "waits for the mock",
        trigger: Some(send_nothing),
        send_after: &[DeviceFamily::Mock],
        checksummed: true,
        claims_info_links: false,
        recognise: recognise_nothing,
    };

    static FIRST_IN_A_CYCLE: Fingerprint = Fingerprint {
        family: DeviceFamily::Ut171,
        label: "first in a cycle",
        trigger: Some(send_nothing),
        send_after: &[DeviceFamily::Ut181a],
        checksummed: true,
        claims_info_links: false,
        recognise: recognise_nothing,
    };

    static SECOND_IN_A_CYCLE: Fingerprint = Fingerprint {
        family: DeviceFamily::Ut181a,
        label: "second in a cycle",
        trigger: Some(send_nothing),
        send_after: &[DeviceFamily::Ut171],
        checksummed: true,
        claims_info_links: false,
        recognise: recognise_nothing,
    };

    /// A family that is not on this bridge cannot be waited for: there is no
    /// trigger of its to go out first, so the constraint is moot.
    #[test]
    fn a_send_after_naming_an_absent_family_is_ignored() {
        let order = probe_order(&[&WAITS_FOR_AN_ABSENT_FAMILY]);
        assert_eq!(order.len(), 1);
        assert_eq!(order[0].label, "waits for the mock");
    }

    /// Two triggers each waiting for the other satisfy no order. Registry
    /// order still sends both, which beats sending neither.
    #[test]
    fn a_cycle_falls_back_to_registry_order() {
        let order: Vec<&str> = probe_order(&[&FIRST_IN_A_CYCLE, &SECOND_IN_A_CYCLE])
            .iter()
            .map(|fp| fp.label)
            .collect();
        assert_eq!(order, vec!["first in a cycle", "second in a cycle"]);
    }

    /// A rule that always claims `evidence`, for the ranking tests.
    macro_rules! claiming {
        ($name:ident, $family:expr, $checksummed:expr, $evidence:expr) => {
            static $name: Fingerprint = Fingerprint {
                family: $family,
                label: stringify!($name),
                trigger: None,
                send_after: &[],
                checksummed: $checksummed,
                claims_info_links: false,
                recognise: |_buf: &[u8], _probing: &Probing| Some($evidence),
            };
        };
    }

    claiming!(
        NAMED,
        DeviceFamily::Ut61EPlus,
        true,
        Evidence::Model {
            device: &crate::protocol::ut61eplus::devices::UT61BPLUS,
            reported_name: Some("UT61B+".to_string()),
        }
    );
    claiming!(
        CHECKSUMMED,
        DeviceFamily::Ut8803,
        true,
        Evidence::Model {
            device: &crate::protocol::ut8803::devices::UT8803,
            reported_name: None,
        }
    );
    claiming!(
        FAMILY_ONLY,
        DeviceFamily::Vc880,
        true,
        Evidence::FamilyOnly {
            fallback: &crate::protocol::vc8x0::devices::VC880
        }
    );
    claiming!(
        UNCHECKSUMMED,
        DeviceFamily::Ut8802,
        false,
        Evidence::Model {
            device: &crate::protocol::ut8802::devices::UT8802,
            reported_name: None,
        }
    );
    claiming!(
        RIVAL_CHECKSUMMED,
        DeviceFamily::Ut171,
        true,
        Evidence::Model {
            device: &crate::protocol::ut171::devices::UT171,
            reported_name: None,
        }
    );

    /// The ranking, in place of the old hand-ordered table: a named model
    /// beats a checksummed one, which beats a settled family, which beats a
    /// model claimed with no checksum behind it. Order in the slice is
    /// deliberately the reverse of the ranking.
    #[test]
    fn the_strongest_evidence_wins_whatever_the_order() {
        let rules: [&'static Fingerprint; 4] = [&UNCHECKSUMMED, &FAMILY_ONLY, &CHECKSUMMED, &NAMED];
        let probing = Probing::default();
        let family = |rules: &[&'static Fingerprint]| claimed_family(b"", rules, &probing);

        assert_eq!(family(&rules), Some(DeviceFamily::Ut61EPlus));
        assert_eq!(family(&rules[..3]), Some(DeviceFamily::Ut8803));
        assert_eq!(family(&rules[..2]), Some(DeviceFamily::Vc880));
        assert_eq!(family(&rules[..1]), Some(DeviceFamily::Ut8802));
    }

    /// Two families claiming the same bytes just as strongly is a
    /// coincidence, not an identification — the window keeps listening.
    #[test]
    fn two_families_tied_at_the_top_identify_nothing() {
        let probing = Probing::default();
        assert!(matches!(
            classify(b"", &[&CHECKSUMMED, &RIVAL_CHECKSUMMED], &probing),
            Verdict::Tie(DeviceFamily::Ut8803, DeviceFamily::Ut171)
        ));
        // The tie is only between the leaders: something stronger settles it.
        assert_eq!(
            claimed_family(b"", &[&CHECKSUMMED, &RIVAL_CHECKSUMMED, &NAMED], &probing),
            Some(DeviceFamily::Ut61EPlus)
        );
    }

    /// The family of the entry `classify` claims; `None` on a tie or nothing.
    fn claimed_family(
        buf: &[u8],
        rules: &[&'static Fingerprint],
        probing: &Probing,
    ) -> Option<DeviceFamily> {
        match classify(buf, rules, probing) {
            Verdict::Claim(Evidence::Model { device, .. }) => Some(device.family),
            Verdict::Claim(Evidence::FamilyOnly { fallback }) => Some(fallback.family),
            Verdict::Tie(..) | Verdict::Nothing => None,
        }
    }

    /// The tied bytes stay in the buffer, so every later read ties again,
    /// across windows; the count is what keeps the warning to the first.
    #[test]
    fn a_tie_is_counted_across_windows_and_identifies_nothing() {
        let rules: [&'static Fingerprint; 2] = [&CHECKSUMMED, &RIVAL_CHECKSUMMED];
        let probing = Probing::default();
        let mut buf = Vec::new();
        let mut heard = Heard::default();
        // Long enough never to cut a read short: the drained mock's empty
        // reads end each window.
        let window = Duration::from_secs(10);
        let first = MockTransport::new(vec![vec![0x01], vec![0x02], vec![0x03]]);
        let found = listen(
            &first, &mut buf, window, "first", &rules, &probing, &mut heard,
        );
        assert!(found.unwrap().is_none());
        assert_eq!(heard.ties, 3);
        let second = MockTransport::new(vec![vec![0x04], vec![0x05]]);
        let found = listen(
            &second, &mut buf, window, "second", &rules, &probing, &mut heard,
        );
        assert!(found.unwrap().is_none());
        assert_eq!(heard.ties, 5);
        assert!(heard.family_only.is_none());
    }
}
