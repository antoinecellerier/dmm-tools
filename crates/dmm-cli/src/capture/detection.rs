//! The auto-detection check that ends a capture run.
//!
//! A reporter names their meter with `--device`, which skips detection, so
//! the meters we don't own never go through it. The check runs last: the
//! protocol data is what the run is for, and a detection probe that upsets
//! the meter must not cost it. `docs/capture-design.md` ("The auto-detection
//! check") has the why.

use super::input::Input;
use super::progress::Progress;
use super::recording::{self, RecordingTransport, SharedRecorder};
use super::report::{FrameRecord, SampleData, tool_version};
use super::step::{DETECTION_STEP_ID, frames_for_step, mismatch_line};
use super::watch::{StateWatcher, Verdict};
use console::{Key, style};
use dmm_lib::detect::Detected;
use dmm_lib::error::Error;
use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::registry::{self, SelectableDevice};
use dmm_lib::protocol::{CaptureStep, Expect, Mismatch, ValueExpect};
use dmm_lib::text::TextKind;
use dmm_lib::transport::{Link, Transport};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// How long the read-back waits for the meter to settle in its mode before
/// filing what it last read.
const READ_BACK_TIMEOUT: Duration = Duration::from_secs(60);

/// How many times a Bluetooth link is opened before the check is filed as
/// [`DetectionOutcome::OpenFailed`]. A search can miss a meter that is on, and
/// one just switched on can refuse its first connect (UT-D07B spec §4); a
/// reporter's restart is too much to ask for to lose it to either (#45). No
/// try turns to the address the capture ran on: a peer opened by address may
/// bring no name, and detection picks its probes by it.
const BLUETOOTH_TRIES: usize = 3;

/// How the check ended.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DetectionOutcome {
    /// Detection settled on a registry entry, the capture's or another.
    Found,
    /// The link opened and nothing on it was recognised.
    NotIdentified,
    /// The link the capture ran on could not be opened again.
    OpenFailed,
    /// The operator chose not to run it.
    Skipped,
}

/// What auto-detection made of the captured meter, filed beside the steps.
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct DetectionCheck {
    pub outcome: DetectionOutcome,
    /// The registry entry detection picked.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub device_id: Option<String>,
    /// The model name the meter sent during detection.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub reported_name: Option<String>,
    /// The bridge the capture ran on, which the check asks to open again.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub capture_bridge: Option<String>,
    /// The bridge the check opened.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub bridge: Option<String>,
    /// The name a Bluetooth peer went by, which narrows the fingerprints run.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub advertised_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<String>,
    /// Why each open before the last one failed ([`BLUETOOTH_TRIES`]).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub failed_opens: Vec<String>,
    /// The run itself was opened through detection: nothing was run again,
    /// and the probe is in `init_frames`.
    #[serde(skip_serializing_if = "is_false", default)]
    pub at_open: bool,
    /// The operator restarted the meter first, so detection met it as a
    /// user connecting it would — not left mid-stream by the capture.
    #[serde(default)]
    pub power_cycled: bool,
    /// The USB cable was unplugged while the meter was off, so the bridge
    /// came back empty — no frames left over from the capture — as on a
    /// first connection.
    #[serde(skip_serializing_if = "is_false", default)]
    pub cable_replugged: bool,
    /// The meter opened through what detection picked, and read in another
    /// function than the one it was detected in.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub read_back: Option<ReadBack>,
    /// How long detection took, the open excluded.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub elapsed_ms: Option<u64>,
    /// A resumed report keeps a section an older run wrote.
    #[serde(default)]
    pub tool_version: String,
    /// The probes and the replies to them.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub frames: Vec<FrameRecord>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl DetectionCheck {
    fn new(outcome: DetectionOutcome) -> Self {
        DetectionCheck {
            outcome,
            device_id: None,
            reported_name: None,
            capture_bridge: None,
            bridge: None,
            advertised_name: None,
            error: None,
            failed_opens: vec![],
            at_open: false,
            power_cycled: false,
            cable_replugged: false,
            read_back: None,
            elapsed_ms: None,
            tool_version: tool_version(),
            frames: vec![],
        }
    }

    fn found(&mut self, detected: &Detected) {
        self.device_id = Some(detected.device.id.to_string());
        self.reported_name = detected.reported_name.clone();
    }
}

/// How the read-back went.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReadBackOutcome {
    /// The meter settled in the step's mode.
    Matched,
    /// Readings came, but not the ones the step asks for: the operator took
    /// one early, or the wait ran out.
    Unexpected,
    /// Nothing decodable came.
    NoReading,
    /// The operator chose not to run it.
    Skipped,
}

/// The meter opened through detection's pick — its `init` and readings,
/// as an `auto` session gets them — and read at the family's Ω gate step.
/// Ω, where detection ran at DC V: a reading that followed the dial there
/// is live, not a frame left over from before the restart. That is also
/// where a probe from another family that switched the meter's function or
/// stopped its stream shows. Beeps and display-only changes go unseen: asking
/// the operator about them drew mostly the meter's own beep at its own probe
/// (a UT61E+ beeps at Get Name).
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct ReadBack {
    /// The capture step whose instruction and expectation were used.
    pub step: String,
    pub outcome: ReadBackOutcome,
    /// The reading before the operator was asked to turn the dial, which
    /// should be the DC V the meter was switched on at. One already in the
    /// step's mode means the dial was turned early, and the read-back no
    /// longer shows the readings following it.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub start_reading: Option<SampleData>,
    /// The last reading, the one the outcome was decided on.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub reading: Option<SampleData>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<String>,
    /// The `init` exchange and the readings, newest kept.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub frames: Vec<FrameRecord>,
    #[serde(skip_serializing_if = "is_zero", default)]
    pub frames_dropped: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Opens the link again, the way `auto` would but trying the bridge named
/// first. It can still land elsewhere; [`detect_on`] refuses that link.
pub(crate) type Reopen<'a> =
    Box<dyn Fn(&'static str) -> dmm_lib::error::Result<Box<dyn Transport>> + 'a>;

/// Run the check, or file what the open already found when the run was
/// itself opened through detection. `None` leaves the report's section as it
/// is: for the mock, which has no link to detect anything on, and for a
/// resumed report whose section came from a restarted meter — that is the
/// evidence, and the operator is not asked for another restart. A restarted
/// meter whose link never opened again is no evidence, so that one is asked
/// for again (#45).
///
/// `dmm` is closed before the operator restarts the meter, so a Bluetooth
/// link is let go of rather than dropped from the meter's end.
pub(super) fn run_detection_check(
    dmm: crate::open::BoxedDmm,
    device: &'static SelectableDevice,
    detected_at_open: Option<&Detected>,
    previous: Option<&DetectionCheck>,
    input: &Input,
    reopen: Reopen<'_>,
) -> Result<Option<DetectionCheck>, crate::l10n::Failure> {
    let has_evidence =
        |p: &DetectionCheck| p.power_cycled && p.outcome != DetectionOutcome::OpenFailed;
    if !device.requires_hardware || previous.is_some_and(has_evidence) {
        return Ok(None);
    }
    let capture_bridge = dmm.transport().transport_name();
    let capture_name = dmm.transport().advertised_name().map(str::to_string);
    let on_cable = matches!(dmm.transport().link(), Some(Link::UsbCable));
    if let Some(detected) = detected_at_open {
        let mut check = DetectionCheck::new(DetectionOutcome::Found);
        check.found(detected);
        check.at_open = true;
        check.capture_bridge = Some(capture_bridge.to_string());
        check.advertised_name = capture_name;
        return Ok(Some(check));
    }
    drop(dmm);
    // A piped run has nobody at the meter to restart it, and a check on a
    // meter the capture left mid-stream would be filed as one on a fresh one.
    if !input.is_tty() {
        return Ok(Some(DetectionCheck::new(DetectionOutcome::Skipped)));
    }

    let l = crate::l10n::get();
    eprintln!(
        "\n{}",
        style(super::session::heading(&tr!(l, "capture-detect-heading"))).bold()
    );
    // Two prompts: on a dial meter off is a dial position, so "off and on
    // again at DC V" is not one thing to do.
    // A cable comes out too: a bridge can hold frames from the capture (the
    // CH9329 keeps them across an open), which detection would read as the
    // restarted meter's. A Bluetooth link is scanned for and joined afresh
    // anyway, and a meter with the radio built in restarts it.
    if on_cable {
        eprintln!("{}", tr!(l, "capture-detect-off-cable"));
    } else {
        eprintln!("{}", tr!(l, "capture-detect-off"));
    }
    let off = tr!(l, "capture-detect-off-prompt", skip = "s");
    if !confirmed(input, &format!("{off} "))? {
        return Ok(Some(DetectionCheck::new(DetectionOutcome::Skipped)));
    }
    // Some meters keep transmission on across a restart (the UT61E+), some
    // switch it off (the UT181A), so the steps are only for the second kind.
    let dc_v = l.label(TextKind::Mode, "DC V");
    if on_cable {
        eprintln!("{}", tr!(l, "capture-detect-on-cable", mode = &*dc_v));
    } else {
        eprintln!("{}", tr!(l, "capture-detect-on", mode = &*dc_v));
    }
    eprintln!("{}", tr!(l, "capture-detect-transmission"));
    let steps = l.label(TextKind::Activation, device.activation_instructions);
    for line in steps.lines().filter(|line| !line.is_empty()) {
        eprintln!("{}", style(format!("  {line}")).dim());
    }
    let ready = tr!(l, "capture-detect-ready-prompt", skip = "s");
    if !confirmed(input, &format!("{ready} "))? {
        return Ok(Some(DetectionCheck::new(DetectionOutcome::Skipped)));
    }

    let (mut check, opened) = detect_on(reopen, capture_bridge, capture_name.as_deref());
    check.power_cycled = true;
    check.cable_replugged = on_cable;
    if let (Some(opened), Some(step)) = (opened, read_back_step(device)) {
        check.read_back = Some(read_back(opened, &step, input, READ_BACK_TIMEOUT));
    }
    let (line, advice) = closing_line(l, &check, device);
    if advice {
        eprintln!("{}", style(line).yellow());
    } else {
        eprintln!("{}", style(line).dim());
    }
    Ok(Some(check))
}

/// Enter goes on, `s` or `q` skips. Only Enter says the meter was restarted:
/// `q` ends every other prompt, and a stray key must not file a stale meter
/// as a fresh one.
fn confirmed(input: &Input, msg: &str) -> Result<bool, crate::l10n::Failure> {
    loop {
        match input.key(msg)? {
            '\n' => return Ok(true),
            's' | 'S' | 'q' | 'Q' => return Ok(false),
            _ => {}
        }
    }
}

/// A link detection identified a meter on, still open for the read-back.
struct Opened {
    transport: RecordingTransport,
    recorder: SharedRecorder,
    detected: Detected,
}

/// Whether two names can be one Bluetooth peer's: the same, or one the start of
/// the other. A UT60BT opened as `UT60BTk` came back after its restart as
/// `UT60BT` (issue #26).
fn same_peer_name(a: &str, b: &str) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Open the capture's bridge again. The error is as the report files it.
///
/// A reopen that lands on another bridge, or a Bluetooth peer by another
/// unrelated name ([`same_peer_name`]), is refused: detection would be probing
/// some other meter, and its answer would be filed as this one's.
fn open_again(
    reopen: &Reopen<'_>,
    capture_bridge: &'static str,
    capture_name: Option<&str>,
    check: &mut DetectionCheck,
) -> Result<Box<dyn Transport>, String> {
    check.bridge = None;
    check.advertised_name = None;
    let transport = reopen(capture_bridge).map_err(|e| match e {
        // It holds what `--adapter` named, a cable's serial number or a
        // Bluetooth address, and the report is attached to a public issue.
        Error::AdapterNotFound(_) => "adapter not found".to_string(),
        e => e.to_string(),
    })?;
    let bridge = transport.transport_name();
    check.bridge = Some(bridge.to_string());
    check.advertised_name = transport.advertised_name().map(str::to_string);
    if bridge != capture_bridge
        || capture_name.is_some_and(|name| {
            !check
                .advertised_name
                .as_deref()
                .is_some_and(|reopened| same_peer_name(name, reopened))
        })
    {
        return Err(format!(
            "reopened {bridge}{} rather than the capture's link",
            check
                .advertised_name
                .as_deref()
                .map_or(String::new(), |name| format!(" ({name})"))
        ));
    }
    Ok(transport)
}

/// Open the capture's bridge again, a Bluetooth one up to [`BLUETOOTH_TRIES`]
/// times, and let detection loose on it, recording every byte. Nothing here
/// fails the run: what went wrong is the finding.
fn detect_on(
    reopen: Reopen<'_>,
    capture_bridge: &'static str,
    capture_name: Option<&str>,
) -> (DetectionCheck, Option<Opened>) {
    let l = crate::l10n::get();
    eprintln!("{}", style(tr!(l, "capture-detect-checking")).dim());
    let mut check = DetectionCheck::new(DetectionOutcome::OpenFailed);
    check.capture_bridge = Some(capture_bridge.to_string());
    let tries = if capture_bridge == dmm_lib::BLUETOOTH {
        BLUETOOTH_TRIES
    } else {
        1
    };
    let transport = loop {
        match open_again(&reopen, capture_bridge, capture_name, &mut check) {
            Ok(transport) => break transport,
            Err(e) if check.failed_opens.len() + 1 < tries => {
                check.failed_opens.push(e);
                let again = tr!(
                    l,
                    "capture-detect-again",
                    attempt = check.failed_opens.len() + 1,
                    total = tries,
                );
                eprintln!("{}", style(again).dim());
            }
            Err(e) => {
                check.error = Some(e);
                return (check, None);
            }
        }
    };
    let (transport, recorder) = RecordingTransport::new(transport);
    let started = std::time::Instant::now();
    let result = dmm_lib::detect::detect_device(&transport);
    check.elapsed_ms = Some(started.elapsed().as_millis() as u64);
    check.frames = recording::lock(&recorder)
        .drain()
        .iter()
        .map(FrameRecord::from)
        .collect();
    match result {
        Ok(detected) => {
            check.outcome = DetectionOutcome::Found;
            check.found(&detected);
            let opened = Opened {
                transport,
                recorder,
                detected,
            };
            (check, Some(opened))
        }
        Err(e) => {
            check.outcome = DetectionOutcome::NotIdentified;
            check.error = Some(e.to_string());
            (check, None)
        }
    }
}

/// The step the read-back uses: the family's Ω gate step, open leads
/// reading OL. Every family's gate has one, and the words are the meter's
/// own (a dial legend, or "At Auto").
fn read_back_step(device: &SelectableDevice) -> Option<CaptureStep> {
    (device.new_protocol)()
        .capture_steps()
        .into_iter()
        .find(|s| {
            s.gate
                && s.expect
                    .is_some_and(|e| e.value == Some(ValueExpect::Overload))
        })
}

/// Open the meter through detection's pick and wait for it to settle in
/// `step`'s mode. Nothing here fails the run either.
fn read_back(opened: Opened, step: &CaptureStep, input: &Input, timeout: Duration) -> ReadBack {
    let mut out = ReadBack {
        step: step.id.to_string(),
        outcome: ReadBackOutcome::NoReading,
        start_reading: None,
        reading: None,
        error: None,
        frames: vec![],
        frames_dropped: 0,
    };
    let Opened {
        transport,
        recorder,
        detected,
    } = opened;
    recording::lock(&recorder).set_step(Some(DETECTION_STEP_ID));
    match dmm_lib::Dmm::from_detected(transport, &detected) {
        Ok(mut dmm) => {
            let start_reading = dmm.request_measurement().ok();
            let query = dmm.recording_query();
            out.start_reading = start_reading
                .as_ref()
                .map(|m| SampleData::from_measurement(m).under_query(query));
            let l = crate::l10n::get();
            // The step's instruction, in the user's words when they gave some.
            eprintln!(
                "{}",
                tr!(
                    l,
                    "capture-detect-now",
                    instruction = super::instructions::shown(step)
                )
            );
            eprintln!(
                "{}",
                style(tr!(l, "capture-detect-read-keys", skip = "s")).dim()
            );
            // `read_back_step` only picks a step with an expectation.
            let expect = step.expect.unwrap_or_default();
            let (outcome, reading, error) = wait_for(&mut dmm, expect, input, timeout, |m| {
                eprintln!("  {}", style(mismatch_line(l, m)).dim());
            });
            out.outcome = outcome;
            let query = dmm.recording_query();
            out.reading = reading
                .as_ref()
                .map(|m| SampleData::from_measurement(m).under_query(query));
            out.error = error;
        }
        Err(e) => out.error = Some(e.to_string()),
    }
    let events = recording::lock(&recorder).drain();
    (out.frames, out.frames_dropped) = frames_for_step(&events, DETECTION_STEP_ID);
    out
}

/// Read until the meter settles in what `expect` asks for, the operator takes
/// or skips, or `timeout` passes, telling `on_mismatch` what it settled in
/// instead. Returns the outcome, the last reading and the last error.
fn wait_for<T: Transport>(
    dmm: &mut dmm_lib::Dmm<T>,
    expect: Expect,
    input: &Input,
    timeout: Duration,
    mut on_mismatch: impl FnMut(&Mismatch),
) -> (ReadBackOutcome, Option<Measurement>, Option<String>) {
    let deadline = Instant::now() + timeout;
    let mut last: Option<Measurement> = None;
    let mut error: Option<String> = None;
    let mut watcher = StateWatcher::for_step(Some(expect), None, true);
    let mut progress = Progress::new(input);
    let decided = |last: Option<Measurement>, error: Option<String>| {
        let outcome = match &last {
            Some(m) if expect.check(m).is_ok() => ReadBackOutcome::Matched,
            Some(_) => ReadBackOutcome::Unexpected,
            None => ReadBackOutcome::NoReading,
        };
        (outcome, last, error)
    };
    while Instant::now() < deadline {
        match input.try_key() {
            // Only once there is a reading to take: a second Enter at the
            // ready prompt would otherwise end the wait before it starts.
            Ok(Some(Key::Enter)) if last.is_some() => break,
            Ok(Some(Key::Char('s' | 'S' | 'q' | 'Q'))) => {
                return (ReadBackOutcome::Skipped, last, error);
            }
            Ok(_) => {}
            Err(e) => {
                error = Some(e.to_string());
                break;
            }
        }
        match dmm.request_measurement() {
            Ok(m) => {
                let verdict = watcher.feed(&m);
                if let Verdict::Mismatch(reason) = &verdict {
                    progress.clear();
                    on_mismatch(reason);
                }
                progress.waiting(&m);
                last = Some(m);
                if verdict == Verdict::Ready {
                    return decided(last, error);
                }
            }
            Err(e) => {
                watcher.feed_error();
                error = Some(e.to_string());
                // A link that fails at once must not spin until the deadline.
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    decided(last, error)
}

/// The line the check ends on, and whether it carries advice. A pick other
/// than the capture's device — or none — means `auto` would open this meter
/// with the wrong tables or not at all, so the reporter is told what to keep
/// doing. Some of those are known and can't be fixed (a UT803 never
/// identifies, a UT71 reads as a UT804); the advice is right for them too.
fn closing_line(
    l: &Localizer,
    check: &DetectionCheck,
    device: &'static SelectableDevice,
) -> (String, bool) {
    // Nothing was probed, so there is nothing to say about the meter.
    if check.outcome == DetectionOutcome::OpenFailed {
        // The error as the report keeps it.
        let why = match check.error.as_deref() {
            Some(why) => why.into(),
            None => tr!(l, "capture-detect-no-reason"),
        };
        return (
            tr!(l, "capture-detect-not-reopened", reason = why).into_owned(),
            true,
        );
    }
    let id = crate::open::meter_listing(device).id();
    let meter = l.label(TextKind::Model, crate::open::meter_name(device));
    let picked = check.device_id.as_deref().and_then(registry::find_device);
    let (line, advice) = match picked {
        Some(picked) if picked.id == device.id => {
            let found = l.label(TextKind::Model, picked.display_name());
            let Some(read_back) = &check.read_back else {
                return (
                    tr!(l, "capture-detect-found", found = found).into_owned(),
                    false,
                );
            };
            let read = read_back.reading.as_ref().map(SampleData::summary);
            match (read_back.outcome, read) {
                (ReadBackOutcome::Matched, Some(read)) => (
                    tr!(
                        l,
                        "capture-detect-found-read",
                        found = found,
                        reading = read
                    ),
                    false,
                ),
                (ReadBackOutcome::Unexpected, Some(read)) => (
                    tr!(
                        l,
                        "capture-detect-found-read-other",
                        found = found,
                        reading = read,
                        device = id,
                        meter = meter,
                    ),
                    true,
                ),
                (ReadBackOutcome::NoReading | ReadBackOutcome::Matched, _) => (
                    tr!(
                        l,
                        "capture-detect-found-read-nothing",
                        found = found,
                        device = id,
                        meter = meter,
                    ),
                    true,
                ),
                _ => (tr!(l, "capture-detect-found", found = found), false),
            }
        }
        Some(picked) => (
            tr!(
                l,
                "capture-detect-picked-other",
                found = l.label(TextKind::Model, picked.display_name()),
                device = id,
                meter = meter,
            ),
            true,
        ),
        None => (
            tr!(l, "capture-detect-not-found", device = id, meter = meter),
            true,
        ),
    };
    (line.into_owned(), advice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use console::Key;
    use dmm_lib::transport::mock::MockTransport;

    /// The two frames our UT61E+ answers Get Name with: the ack, then its
    /// name, each `AB CD` framed with a big-endian byte sum.
    const ACK: [u8; 7] = [0xAB, 0xCD, 0x04, 0xFF, 0x00, 0x02, 0x7B];
    const NAME: [u8; 11] = [
        0xAB, 0xCD, 0x08, b'U', b'T', b'6', b'1', b'E', b'+', 0x03, 0x00,
    ];

    fn ut61eplus() -> &'static SelectableDevice {
        registry::find_device("ut61eplus").unwrap()
    }

    /// The link the capture ran on: a CP2110 nothing is read from any more.
    struct CaptureLink(Option<Link>);

    impl Transport for CaptureLink {
        fn write(&self, _data: &[u8]) -> dmm_lib::error::Result<()> {
            Ok(())
        }

        fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> dmm_lib::error::Result<usize> {
            Ok(0)
        }

        fn transport_name(&self) -> &'static str {
            "CP2110"
        }

        fn link(&self) -> Option<Link> {
            self.0
        }
    }

    fn capture_dmm() -> crate::open::BoxedDmm {
        dmm_on(None)
    }

    fn dmm_on(link: Option<Link>) -> crate::open::BoxedDmm {
        dmm_lib::Dmm::new(
            Box::new(CaptureLink(link)) as Box<dyn Transport>,
            (ut61eplus().new_protocol)(),
        )
        .unwrap()
    }

    /// A UT61E+ on `bridge` that answers the first probe it is sent, as ours
    /// does.
    fn answering_ut61eplus(bridge: &'static str) -> Box<dyn Transport> {
        let meter = MockTransport::new(vec![]).on_bridge(bridge);
        meter.push_reply(ACK.to_vec());
        meter.push_reply(NAME.to_vec());
        Box::new(meter)
    }

    fn typed(keys: &[Key]) -> Input {
        let (tx, input) = Input::typed();
        for key in keys {
            tx.send(key.clone()).unwrap();
        }
        // Keep the channel open: a closed one reads as a keyboard gone away.
        std::mem::forget(tx);
        input
    }

    #[test]
    fn a_meter_detection_names_is_filed_with_its_bytes() {
        // The read-back is skipped: this meter sends no readings.
        let input = typed(&[Key::Enter, Key::Enter, Key::Char('s')]);
        let asked = std::cell::Cell::new(None);
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &input,
            Box::new(|bridge| {
                asked.set(Some(bridge));
                Ok(answering_ut61eplus(bridge))
            }),
        )
        .unwrap()
        .unwrap();

        assert_eq!(check.outcome, DetectionOutcome::Found);
        assert_eq!(check.device_id.as_deref(), Some("ut61eplus"));
        assert_eq!(check.reported_name.as_deref(), Some("UT61E+"));
        assert_eq!(check.bridge.as_deref(), Some("CP2110"));
        assert!(check.power_cycled);
        assert!(!check.cable_replugged, "no cable to unplug");
        let read_back = check.read_back.as_ref().expect("a found meter is read");
        assert_eq!(read_back.step, "ohm");
        assert_eq!(read_back.outcome, ReadBackOutcome::Skipped);
        assert!(check.elapsed_ms.is_some());
        assert_eq!(asked.get(), Some("CP2110"), "the capture's bridge first");
        let hex: Vec<&str> = check.frames.iter().map(|f| f.hex.as_str()).collect();
        assert_eq!(hex[0], "AB CD 03 5F 01 DA", "Get Name goes out first");
        assert!(
            hex.contains(&"AB CD 04 FF 00 02 7B AB CD 08 55 54 36 31 45 2B 03 00"),
            "{hex:?}"
        );
    }

    #[test]
    fn a_peer_is_known_by_a_longer_or_shorter_name() {
        assert!(same_peer_name("UT60BTk", "UT60BT"));
        assert!(same_peer_name("UT60BT", "UT60BTk"));
        assert!(same_peer_name("UT-D07B", "UT-D07B"));
        assert!(!same_peer_name("UT60BT", "UT202BT"));
        assert!(!same_peer_name("UT-D07B", "UT60BT"));
    }

    #[test]
    fn a_silent_link_is_not_identified_and_the_run_goes_on() {
        // A stray key at a restart prompt is asked again, not taken as done.
        let input = typed(&[Key::Char('x'), Key::Enter, Key::Enter]);
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &input,
            Box::new(|bridge| Ok(Box::new(MockTransport::new(vec![]).on_bridge(bridge)))),
        )
        .unwrap()
        .unwrap();

        assert_eq!(check.outcome, DetectionOutcome::NotIdentified);
        assert_eq!(check.device_id, None);
        assert!(check.error.is_some());
        assert!(check.read_back.is_none(), "nothing to read through");
        assert!(!check.frames.is_empty(), "the probes are kept");
    }

    #[test]
    fn a_link_that_will_not_reopen_is_recorded_without_a_question() {
        let input = typed(&[Key::Enter, Key::Enter]);
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &input,
            Box::new(|_| {
                Err(dmm_lib::error::Error::NoTransportFound {
                    cables: vec!["CP2110"],
                    bluetooth_searched: false,
                })
            }),
        )
        .unwrap()
        .unwrap();

        assert_eq!(check.outcome, DetectionOutcome::OpenFailed);
        assert!(check.error.is_some());
        assert!(check.failed_opens.is_empty(), "a cable gets one try");
        assert!(check.read_back.is_none());
    }

    /// A Bluetooth link is opened again when a try fails, a peer by another
    /// name included, and the report keeps why.
    #[test]
    fn a_bluetooth_link_gets_three_tries() {
        let detect = |working_try: usize| {
            let tries = std::cell::Cell::new(0);
            let (check, _) = detect_on(
                Box::new(|bridge| {
                    tries.set(tries.get() + 1);
                    match tries.get() {
                        n if n == working_try => Ok(answering_ut61eplus(bridge)),
                        1 => Ok(answering_ut61eplus("CP2110")),
                        _ => Err(dmm_lib::error::Error::LinkLost),
                    }
                }),
                dmm_lib::BLUETOOTH,
                None,
            );
            (check, tries.get())
        };
        let lost = dmm_lib::error::Error::LinkLost.to_string();

        let (check, tries) = detect(1);
        assert_eq!((check.outcome, tries), (DetectionOutcome::Found, 1));
        assert!(check.failed_opens.is_empty());

        let (check, tries) = detect(3);
        assert_eq!((check.outcome, tries), (DetectionOutcome::Found, 3));
        assert_eq!(check.bridge.as_deref(), Some(dmm_lib::BLUETOOTH));
        assert_eq!(check.error, None);
        assert!(check.failed_opens[0].starts_with("reopened CP2110"));
        assert_eq!(check.failed_opens[1..], std::slice::from_ref(&lost)[..]);

        let (check, tries) = detect(4);
        assert_eq!((check.outcome, tries), (DetectionOutcome::OpenFailed, 3));
        assert_eq!(check.failed_opens.len(), 2);
        assert_eq!(check.error, Some(lost));
        assert_eq!(check.bridge, None, "not the first try's");
    }

    /// `--adapter` can name a cable by its serial number or a meter by its
    /// address: neither is in what the check files when nothing answers there.
    #[test]
    fn a_failed_reopen_does_not_file_the_adapter() {
        for (bridge, adapter) in [
            ("USBTMC", "0123456789ABCDEF01234567"),
            (dmm_lib::BLUETOOTH, "12:34:56:78:9A:BC"),
        ] {
            let (check, _) = detect_on(
                Box::new(|_| Err(Error::AdapterNotFound(adapter.to_string()))),
                bridge,
                None,
            );
            assert_eq!(check.error.as_deref(), Some("adapter not found"));
            assert!(check.failed_opens.iter().all(|e| e == "adapter not found"));
        }
    }

    /// A resumed run keeps what a restarted meter showed, and tries again
    /// where its link had not opened.
    #[test]
    fn a_resume_repeats_only_a_check_whose_link_did_not_open() {
        let resume = |outcome| {
            let mut previous = DetectionCheck::new(outcome);
            previous.power_cycled = true;
            run_detection_check(
                capture_dmm(),
                ut61eplus(),
                None,
                Some(&previous),
                &typed(&[Key::Enter, Key::Enter, Key::Char('s')]),
                Box::new(|bridge| Ok(answering_ut61eplus(bridge))),
            )
            .unwrap()
            .map(|check| check.outcome)
        };
        assert_eq!(
            resume(DetectionOutcome::OpenFailed),
            Some(DetectionOutcome::Found)
        );
        assert_eq!(resume(DetectionOutcome::Found), None);
        assert_eq!(resume(DetectionOutcome::NotIdentified), None);
    }

    #[test]
    fn skipping_never_opens_the_link() {
        let input = typed(&[Key::Char('s')]);
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &input,
            Box::new(|_| panic!("a skipped check opened the link")),
        )
        .unwrap()
        .unwrap();

        assert_eq!(check.outcome, DetectionOutcome::Skipped);
        assert!(!check.power_cycled);
    }

    /// A capture over a USB cable has it replugged along with the restart.
    #[test]
    fn a_cable_capture_records_the_replug() {
        let check = run_detection_check(
            dmm_on(Some(Link::UsbCable)),
            ut61eplus(),
            None,
            None,
            &typed(&[Key::Enter, Key::Enter, Key::Char('s')]),
            Box::new(|bridge| Ok(answering_ut61eplus(bridge))),
        )
        .unwrap()
        .unwrap();
        assert_eq!(check.outcome, DetectionOutcome::Found);
        assert!(check.power_cycled);
        assert!(check.cable_replugged);
    }

    /// The meter is off, and the operator stops there.
    #[test]
    fn skipping_once_the_meter_is_off_never_opens_the_link() {
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &typed(&[Key::Enter, Key::Char('s')]),
            Box::new(|_| panic!("a skipped check opened the link")),
        )
        .unwrap()
        .unwrap();
        assert_eq!(check.outcome, DetectionOutcome::Skipped);
        assert!(!check.power_cycled);
    }

    #[test]
    fn q_skips_as_it_ends_every_other_prompt() {
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &typed(&[Key::Char('q')]),
            Box::new(|_| panic!("q opened the link")),
        )
        .unwrap()
        .unwrap();
        assert_eq!(check.outcome, DetectionOutcome::Skipped);
    }

    /// Nobody at a piped run can restart the meter, so nothing is probed.
    #[test]
    fn a_piped_run_skips_the_check() {
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &Input::piped(),
            Box::new(|_| panic!("a piped run opened the link")),
        )
        .unwrap()
        .unwrap();
        assert_eq!(check.outcome, DetectionOutcome::Skipped);
    }

    /// A resumed report keeps the check its restarted meter answered.
    #[test]
    fn a_restarted_meters_check_is_kept_on_resume() {
        let mut previous = DetectionCheck::new(DetectionOutcome::Found);
        previous.power_cycled = true;
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            Some(&previous),
            &typed(&[]),
            Box::new(|_| panic!("the report already has the check")),
        )
        .unwrap();
        assert!(check.is_none());
    }

    /// A reopen that lands on another cable would probe another meter.
    #[test]
    fn a_reopen_on_another_bridge_is_refused() {
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            None,
            None,
            &typed(&[Key::Enter, Key::Enter]),
            Box::new(|_| Ok(answering_ut61eplus("CH9329"))),
        )
        .unwrap()
        .unwrap();
        assert_eq!(check.outcome, DetectionOutcome::OpenFailed);
        assert_eq!(check.device_id, None);
        assert!(check.frames.is_empty(), "nothing was probed");
        let (line, _) = closing_line(crate::l10n::english(), &check, ut61eplus());
        assert!(line.starts_with("Auto-detection was not checked"), "{line}");
    }

    /// A run opened through detection has already been through it: the
    /// open's result is filed, and the operator is not asked anything.
    #[test]
    fn a_run_opened_through_detection_files_the_open() {
        let input = typed(&[]);
        let detected = Detected {
            device: ut61eplus(),
            reported_name: Some("UT61E+".to_string()),
        };
        let check = run_detection_check(
            capture_dmm(),
            ut61eplus(),
            Some(&detected),
            None,
            &input,
            Box::new(|_| panic!("the open already detected the meter")),
        )
        .unwrap()
        .unwrap();

        assert_eq!(check.outcome, DetectionOutcome::Found);
        assert!(check.at_open);
        assert_eq!(check.device_id.as_deref(), Some("ut61eplus"));
        assert!(check.frames.is_empty(), "they are in init_frames");
    }

    #[test]
    fn the_mock_has_nothing_to_detect() {
        let mock = registry::find_device("mock").unwrap();
        let dmm = dmm_lib::Dmm::new(
            Box::new(dmm_lib::transport::NullTransport) as Box<dyn Transport>,
            (mock.new_protocol)(),
        )
        .unwrap();
        let check = run_detection_check(
            dmm,
            mock,
            None,
            None,
            &typed(&[]),
            Box::new(|_| panic!("the mock has no link")),
        )
        .unwrap();
        assert!(check.is_none());
    }

    #[test]
    fn the_closing_line_advises_only_when_auto_would_not_open_this_meter() {
        let mut check = DetectionCheck::new(DetectionOutcome::Found);
        check.device_id = Some("ut61eplus".to_string());
        let (line, advice) = closing_line(crate::l10n::english(), &check, ut61eplus());
        assert_eq!(line, "Auto-detection found UNI-T UT61E+.");
        assert!(!advice);

        let ut71 = registry::find_device("ut71cde").unwrap();
        check.device_id = Some("ut804".to_string());
        let (line, advice) = closing_line(crate::l10n::english(), &check, ut71);
        assert!(advice);
        assert!(
            line.starts_with("Auto-detection picked UNI-T UT804 for this meter"),
            "{line}"
        );
        assert!(line.contains("--device ut71cde"), "{line}");

        let (line, advice) = closing_line(
            crate::l10n::english(),
            &DetectionCheck::new(DetectionOutcome::NotIdentified),
            ut71,
        );
        assert!(advice);
        assert!(
            line.starts_with("Auto-detection did not find this meter"),
            "{line}"
        );
    }

    fn simulated(mode: dmm_lib::mock::MockMode) -> dmm_lib::Dmm<dmm_lib::transport::NullTransport> {
        let mock = registry::find_device("mock").unwrap();
        dmm_lib::mock::open_simulated(mock, Some(mode), dmm_lib::Clock::real()).unwrap()
    }

    fn ohm_expect() -> Expect {
        read_back_step(ut61eplus()).unwrap().expect.unwrap()
    }

    #[test]
    fn a_meter_settled_at_ol_is_read_back() {
        let mut dmm = simulated(dmm_lib::mock::MockMode::OhmOl);
        let (outcome, reading, _) = wait_for(
            &mut dmm,
            ohm_expect(),
            &typed(&[]),
            Duration::from_secs(10),
            |_| {},
        );
        assert_eq!(outcome, ReadBackOutcome::Matched);
        assert!(reading.is_some());
    }

    /// A meter left at DC V never settles at Ω: the wait runs out, and the
    /// last reading is filed as not what was asked for. The operator is told
    /// once what the meter shows instead.
    #[test]
    fn a_meter_left_in_another_mode_is_unexpected() {
        let mut dmm = simulated(dmm_lib::mock::MockMode::DcV);
        let mut said = Vec::new();
        let (outcome, reading, _) = wait_for(
            &mut dmm,
            ohm_expect(),
            &typed(&[]),
            Duration::from_millis(500),
            |m| said.push(m.to_string()),
        );
        assert_eq!(outcome, ReadBackOutcome::Unexpected);
        assert_eq!(reading.expect("the mock reads").mode, "DC V");
        assert_eq!(said, [r#"mode is "DC V", want "Ω""#]);
    }

    #[test]
    fn s_skips_the_read_back() {
        let mut dmm = simulated(dmm_lib::mock::MockMode::OhmOl);
        let (outcome, _, _) = wait_for(
            &mut dmm,
            ohm_expect(),
            &typed(&[Key::Char('s')]),
            Duration::from_secs(10),
            |_| {},
        );
        assert_eq!(outcome, ReadBackOutcome::Skipped);
    }

    /// An Enter left over from the ready prompt, before any reading, is not
    /// taken as the operator taking a reading that is not there.
    #[test]
    fn an_early_enter_does_not_end_the_wait() {
        let mut dmm = simulated(dmm_lib::mock::MockMode::OhmOl);
        let (outcome, reading, _) = wait_for(
            &mut dmm,
            ohm_expect(),
            &typed(&[Key::Enter]),
            Duration::from_secs(10),
            |_| {},
        );
        assert_eq!(outcome, ReadBackOutcome::Matched);
        assert!(reading.is_some());
    }

    /// A link that fails every read ends the wait with no reading and its
    /// error.
    #[test]
    fn a_failing_link_reads_nothing_and_says_why() {
        let ut804 = registry::find_device("ut804").unwrap();
        let link = MockTransport::new(vec![]).fail_after(0, dmm_lib::error::Error::interrupted);
        let mut dmm = dmm_lib::Dmm::new(link, (ut804.new_protocol)()).unwrap();
        let (outcome, reading, error) = wait_for(
            &mut dmm,
            ohm_expect(),
            &typed(&[]),
            Duration::from_millis(300),
            |_| {},
        );
        assert_eq!(outcome, ReadBackOutcome::NoReading);
        assert!(reading.is_none());
        assert_eq!(
            error,
            Some(dmm_lib::error::Error::interrupted().to_string())
        );
    }

    /// A keyboard gone away ends the wait at once, with its error.
    #[test]
    fn a_lost_keyboard_ends_the_wait() {
        let mut dmm = simulated(dmm_lib::mock::MockMode::DcV);
        let (_, input) = Input::typed();
        let started = Instant::now();
        let (outcome, _, error) = wait_for(
            &mut dmm,
            ohm_expect(),
            &input,
            Duration::from_secs(10),
            |_| {},
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(outcome, ReadBackOutcome::NoReading);
        assert!(error.is_some());
    }

    /// A meter the pick cannot be opened on — a UT181A whose start-stream
    /// command fails — is filed with the error, and nothing is waited for.
    #[test]
    fn a_pick_that_will_not_open_is_filed_with_its_error() {
        let ut181a = registry::find_device("ut181a").unwrap();
        let link = MockTransport::new(vec![]).fail_after(0, dmm_lib::error::Error::cable_pulled);
        let (transport, recorder) = RecordingTransport::new(Box::new(link));
        let opened = Opened {
            transport,
            recorder,
            detected: Detected {
                device: ut181a,
                reported_name: None,
            },
        };
        let step = read_back_step(ut181a).unwrap();
        let started = Instant::now();
        let back = read_back(opened, &step, &typed(&[]), Duration::from_secs(10));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(back.outcome, ReadBackOutcome::NoReading);
        assert_eq!(
            back.error,
            Some(dmm_lib::error::Error::cable_pulled().to_string())
        );
        assert!(back.reading.is_none());
    }

    /// Every meter detection can find has a step to read it back at.
    #[test]
    fn every_meter_has_a_read_back_step() {
        for device in registry::DEVICES.iter().filter(|d| d.requires_hardware) {
            assert!(read_back_step(device).is_some(), "{}", device.id);
            let steps = (device.new_protocol)().capture_steps();
            assert!(
                !steps.iter().any(|s| s.id == DETECTION_STEP_ID),
                "{} declares a step named {DETECTION_STEP_ID}",
                device.id
            );
        }
    }

    #[test]
    fn the_closing_line_reports_the_read_back() {
        let mut check = DetectionCheck::new(DetectionOutcome::Found);
        check.device_id = Some("ut61eplus".to_string());
        let reading = simulated(dmm_lib::mock::MockMode::OhmOl)
            .request_measurement()
            .unwrap();
        let summary = SampleData::from_measurement(&reading).summary();
        check.read_back = Some(ReadBack {
            step: "ohm".to_string(),
            outcome: ReadBackOutcome::Matched,
            start_reading: None,
            reading: Some(SampleData::from_measurement(&reading)),
            error: None,
            frames: vec![],
            frames_dropped: 0,
        });
        let (line, advice) = closing_line(crate::l10n::english(), &check, ut61eplus());
        assert_eq!(
            line,
            format!("Auto-detection found UNI-T UT61E+ and read {summary}.")
        );
        assert!(!advice);

        check.read_back.as_mut().unwrap().outcome = ReadBackOutcome::Unexpected;
        let (line, advice) = closing_line(crate::l10n::english(), &check, ut61eplus());
        assert!(line.contains("but then read"), "{line}");
        assert!(line.contains("--device ut61eplus"), "{line}");
        assert!(advice);

        let read_back = check.read_back.as_mut().unwrap();
        read_back.outcome = ReadBackOutcome::NoReading;
        read_back.reading = None;
        let (line, advice) = closing_line(crate::l10n::english(), &check, ut61eplus());
        assert!(line.contains("read nothing"), "{line}");
        assert!(advice);
    }

    /// Reports written before the check existed still load, so they resume.
    #[test]
    fn a_report_without_the_section_still_loads() {
        let yaml = "date: '2026-01-01'\ntool_version: test\ndevice_name: UT61E+\n\
                    supported: true\nsteps: []\n";
        let report: super::super::CaptureReport = super::super::report::from_yaml(yaml).unwrap();
        assert!(report.detection.is_none());
    }

    /// A section an older run wrote, before the power-cycle, read-back and
    /// version fields existed, still loads with them unset.
    #[test]
    fn an_older_section_still_loads() {
        let yaml = "date: '2026-01-01'\ntool_version: test\ndevice_name: UT61E+\n\
                    supported: true\nsteps: []\ndetection:\n  outcome: found\n  device_id: ut61eplus\n";
        let report: super::super::CaptureReport = super::super::report::from_yaml(yaml).unwrap();
        let detection = report.detection.expect("the section");
        assert!(!detection.power_cycled);
        assert!(detection.read_back.is_none());
        assert_eq!(detection.tool_version, "");
    }
}
