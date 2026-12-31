//! The acquisition thread: it opens the meter, streams its readings to the app
//! at the sample interval, applies the control messages and commands between
//! two of them, and reopens a link that was lost.

use dmm_lib::detect::Detected;
use dmm_lib::error::ErrorKind;
use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::{Setting, registry};
use dmm_lib::stream::{MeasurementStream, StreamEvent};
use dmm_lib::transport::Transport;
use dmm_shared::help::unsupported_instruments;
use dmm_shared::reopen::{Attempt, ReopenPin, SeveralCables, reopen_pin};
use eframe::egui;
use log::{error, info, warn};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::channel::{ConnectedMeter, DmmMessage, RemoteCommand, ThreadControl};
use crate::app::task;

/// How long a lost link waits before each attempt to reopen it.
pub(super) const RECONNECT_INTERVAL: Duration = dmm_shared::RECONNECT_INTERVAL;

/// How long after the link drops the thread stops trying to reopen it.
pub(super) const RECONNECT_LIMIT: Duration = dmm_shared::RECONNECT_LIMIT;

/// Channels and settings the acquisition thread needs, besides the opener.
pub(super) struct ThreadContext {
    pub msg_tx: mpsc::Sender<DmmMessage>,
    pub ctrl_rx: mpsc::Receiver<ThreadControl>,
    pub cmd_rx: mpsc::Receiver<RemoteCommand>,
    pub ctx: egui::Context,
    /// The row the user picked, `None` when the opener detects the meter
    /// instead. The opener already knows the entry; this is how the
    /// *reporting* side learns it, so a named meter reaches the UI as a
    /// registry entry too, under the name it was picked by.
    pub selected: Option<registry::Listing>,
    pub query_name: bool,
    pub sample_interval_ms: u32,
    /// A simulated meter, whose interval takes the floor
    /// [`dmm_lib::mock::simulated_tick`] gives it once open.
    pub simulated: bool,
    /// [`RECONNECT_INTERVAL`] outside the tests, which have no meter to wait for.
    pub reconnect_interval: Duration,
    /// [`RECONNECT_LIMIT`] outside the tests, which have no time to wait it out.
    pub reconnect_limit: Duration,
    pub stop_flag: Arc<AtomicBool>,
    /// Raised by the UI after each control message and command
    /// ([`super::Worker`]): it ends the wait for the next reading.
    pub wake: Arc<AtomicBool>,
    /// Raised here when a frame is asked for to draw a reading, cleared by
    /// the UI as it takes the readings ([`super::Worker`]).
    pub frame_asked: Arc<AtomicBool>,
    /// What a real meter's reopen goes by; `None` for the mock and a replay,
    /// which reopen as they opened.
    pub reopen: Option<ReopenSource>,
    /// The message channel of the thread stopped before this one, which
    /// closes once that thread has dropped its link. Nothing opens until
    /// then: a Bluetooth transport disconnects its peripheral on drop, and
    /// an earlier thread still finishing an open would cut this one's link.
    pub after: Option<mpsc::Receiver<DmmMessage>>,
}

/// What the acquisition thread chooses a session's [`ReopenPin`] from, once
/// its first open has said which link it is on.
pub(super) struct ReopenSource {
    /// The entry the reopen opens, `None` when it detects the meter again.
    pub device: Option<&'static registry::SelectableDevice>,
    /// `--adapter`.
    pub adapter: Option<String>,
    /// The **Look for Bluetooth devices** setting.
    pub bluetooth: bool,
    /// The USB cables plugged in now.
    pub listed: Box<dyn Fn() -> Vec<dmm_lib::DeviceInfo> + Send>,
}

impl ReopenSource {
    fn pin<T: Transport>(&self, dmm: &dmm_lib::Dmm<T>) -> Result<ReopenPin, SeveralCables> {
        let transport = dmm.transport();
        reopen_pin(
            self.device,
            self.adapter.as_deref(),
            self.bluetooth,
            transport.link(),
            transport.bluetooth_selector(),
            transport.cable_serial(),
            &self.listed,
        )
    }
}

/// Run [`run_device_thread`] on a thread of its own, named `acquisition`,
/// turning a panic in it — or a thread the system refused to start — into
/// an error message for the UI rather than a silently dead channel.
pub(super) fn spawn_acquisition<T, F>(open_fn: F, thread_ctx: ThreadContext)
where
    T: Transport + Send + 'static,
    F: Fn(Option<&ReopenPin>) -> dmm_lib::error::Result<(dmm_lib::Dmm<T>, Option<Detected>)>
        + Send
        + 'static,
{
    let failed_tx = thread_ctx.msg_tx.clone();
    let failed_ctx = thread_ctx.ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("acquisition".to_owned())
        .spawn(move || {
            let panic_tx = thread_ctx.msg_tx.clone();
            let panic_ctx = thread_ctx.ctx.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_device_thread(open_fn, thread_ctx);
            }));
            if let Err(panic) = result {
                handle_thread_panic(panic, &panic_tx, &panic_ctx);
            }
        });
    if let Err(e) = spawned {
        // Logged where it is received, as a failed open is.
        let _ = failed_tx.send(DmmMessage::Internal(task::spawn_refused(&e)));
        failed_ctx.request_repaint();
    }
}

fn handle_thread_panic(
    panic: Box<dyn std::any::Any + Send>,
    tx: &mpsc::Sender<DmmMessage>,
    ctx: &egui::Context,
) {
    let msg = panic_text(panic.as_ref());
    error!("background thread panicked: {msg}");
    let _ = tx.send(DmmMessage::Internal(msg));
    ctx.request_repaint();
}

/// A caught panic's message, for the log and the user.
pub(in crate::app) fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = panic.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = panic.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// How soon a new reading is drawn.
///
/// Non-zero on purpose: egui answers a zero-delay request with two frames,
/// and pending requests collapse to the earliest, so readings arriving faster
/// than this share one frame. egui takes `predicted_dt` (1/60 s) off every
/// delay, so 50 ms puts frames about 33 ms apart: roughly 30 fps at most.
const READING_REPAINT_DELAY: Duration = Duration::from_millis(50);

/// How long the thread trusts a frame it asked for to come before it asks
/// again: a window the desktop is not drawing can drop the request.
const FRAME_ASKED_AGAIN: Duration = Duration::from_millis(100);

/// Run the measurement loop on a background thread, generic over transport type.
fn run_device_thread<T, F>(open_fn: F, thread_ctx: ThreadContext)
where
    T: Transport + Send + 'static,
    F: Fn(Option<&ReopenPin>) -> dmm_lib::error::Result<(dmm_lib::Dmm<T>, Option<Detected>)>
        + Send
        + 'static,
{
    let ThreadContext {
        msg_tx,
        ctrl_rx,
        cmd_rx,
        ctx,
        selected,
        query_name,
        sample_interval_ms,
        simulated,
        reconnect_interval,
        reconnect_limit,
        stop_flag,
        wake,
        frame_asked,
        reopen,
        after,
    } = thread_ctx;

    // Waited out even when stopped meanwhile: this thread's own channel
    // closing is what the next one waits for, so it must not close before
    // the one it follows.
    if let Some(previous) = after {
        while previous.recv().is_ok() {}
    }
    if stop_flag.load(Ordering::Relaxed) {
        return;
    }
    info!("background thread: connecting to device");
    let mut dmm = match open_fn(None) {
        // Stopped while the open ran: drop the link now, without asking the
        // meter its name or reporting a session nobody wants — nor an open
        // the stop flag called off as a failure.
        Ok(_) if stop_flag.load(Ordering::Relaxed) => {
            info!("background thread: stopped while opening");
            return;
        }
        Err(e) if stop_flag.load(Ordering::Relaxed) => {
            info!("background thread: stopped while opening ({e})");
            return;
        }
        Ok((mut d, detected)) => {
            establish_connection(&mut d, detected, selected, query_name, &msg_tx, &ctx);
            d
        }
        Err(e) => {
            // Listed here, before the notice shows, so the UI thread never
            // walks the bus and the notice doesn't grow once drawn.
            let instruments = match e {
                dmm_lib::error::Error::NoTransportFound { .. } => unsupported_instruments(),
                _ => Vec::new(),
            };
            let _ = msg_tx.send(DmmMessage::Failed(e, instruments));
            ctx.request_repaint();
            return;
        }
    };

    // How often to re-report an ongoing protocol error to the UI. The first
    // one is always reported; repeats are throttled so a meter parked in an
    // unparseable state doesn't flood the channel.
    const PROTOCOL_ERROR_REPORT_INTERVAL: u32 = 20;

    let mut tick = interval_tick(sample_interval_ms);
    // What a reconnect goes back to, chosen now while this meter's cable is
    // still listed, or why it can't.
    let mut pin = reopen.as_ref().map(|source| source.pin(&dmm)).transpose();
    let at_open =
        dmm_shared::reopen::at_open(pin.as_ref().map(Option::as_ref).map_err(|several| *several));
    if let Some(count) = dmm.transport().tied_peers() {
        let _ = msg_tx.send(DmmMessage::BluetoothTied(count));
        ctx.request_repaint();
    }
    if let Some((several, reconnects)) = at_open {
        let _ = msg_tx.send(DmmMessage::CablesAtOpen {
            several,
            reconnects,
        });
        ctx.request_repaint();
    }
    let mut stream = new_stream(&mut dmm, tick, simulated, &stop_flag, &wake);
    let mut protocol_errors: u32 = 0;
    let mut told_other_data = false;
    let mut looked_at_name = false;
    let mut paused = false;
    let mut last_keys: ListedKeys = Default::default();
    let mut frame_asked_at: Option<Instant> = None;
    loop {
        // Cleared before the channels are read, and by a swap, which reads
        // the UI's raise and so sees every message sent before it; a plain
        // store clears without that ordering.
        wake.swap(false, Ordering::SeqCst);
        let asked = tick;
        if stop_flag.load(Ordering::Relaxed) || !handle_control(&ctrl_rx, &mut paused, &mut tick) {
            info!("background thread: stopping");
            break;
        }
        if tick != asked {
            let applied = session_tick(stream.dmm(), tick, simulated);
            stream.set_tick(applied);
        }

        // Process any pending remote commands. Goes through the stream's
        // `dmm_mut()` so the underlying `Dmm` stays owned by the stream
        // across command sends and doesn't reset its tick schedule.
        while let Ok(cmd) = cmd_rx.try_recv() {
            let result = match &cmd {
                RemoteCommand::Named(name) => stream.dmm_mut().send_command(name),
                RemoteCommand::Select(setting, id) => stream.dmm_mut().select(*setting, *id),
            };
            match (result, cmd) {
                (Ok(()), RemoteCommand::Select(setting, _)) => {
                    invalidate(&mut last_keys, setting);
                }
                (Ok(()), RemoteCommand::Named(_)) => {}
                (Err(error), command) => {
                    warn!("background thread: {command} failed: {error}");
                    let _ = msg_tx.send(DmmMessage::CommandFailed { command, error });
                    ctx.request_repaint();
                }
            }
        }

        // Pause halts acquisition itself, rather than letting the UI discard
        // measurements it asked for: the meter is not polled at all. Without
        // this the meter kept being read while "paused", so unplugging it then
        // dropped the GUI into its reconnect loop.
        if paused {
            continue;
        }

        match stream.tick() {
            Ok(StreamEvent::Measurement(m)) => {
                protocol_errors = 0;
                let relisted = send_stale_choices(stream.dmm(), &m, &mut last_keys, &msg_tx);
                if msg_tx.send(DmmMessage::Measurement(m)).is_err() {
                    break;
                }
                if let Some(notice) = stream.take_late_readings() {
                    let _ = msg_tx.send(DmmMessage::LateReadings(notice));
                }
                if !told_other_data
                    && let Some(named) = stream.dmm().sends_other_model()
                    && let Some(opened) = registry::find_device(stream.dmm().profile().id)
                {
                    told_other_data = true;
                    let _ = msg_tx.send(DmmMessage::OtherData { named, opened });
                }
                // Looked at once: the name cannot change under the link.
                if !looked_at_name {
                    looked_at_name = true;
                    if let Some(name) = stream.dmm().unlisted_bluetooth_name()
                        && let Some(opened) = registry::find_device(stream.dmm().profile().id)
                    {
                        let name = name.to_string();
                        let _ = msg_tx.send(DmmMessage::UnlistedName { opened, name });
                    }
                }
                // A new mode or range can change the reading's width, the one
                // layout change that arrives without input: give it egui's
                // second pass so what sizes from the last frame settles even
                // when no reading follows (paused, a long sample interval).
                //
                // Otherwise one request per frame: readings the frame asked
                // for has yet to take need no second one. Every request
                // takes egui's lock, which the UI thread holds while it
                // turns a frame into triangles, several milliseconds on a
                // long graph; a thread asking per reading stops there once
                // a frame, and on a sped-up session clock those
                // milliseconds are a hole in the graph.
                if relisted {
                    ctx.request_repaint();
                } else if !frame_asked.swap(true, Ordering::SeqCst)
                    || frame_asked_at.is_none_or(|at| at.elapsed() >= FRAME_ASKED_AGAIN)
                {
                    ctx.request_repaint_after(READING_REPAINT_DELAY);
                    frame_asked_at = Some(Instant::now());
                }
            }
            // Back to the top, where control messages and commands are
            // applied: the stream read nothing.
            Ok(StreamEvent::Woken) => {}
            Ok(StreamEvent::Ended) => {
                info!("background thread: the recording has ended");
                let _ = msg_tx.send(DmmMessage::Ended);
                ctx.request_repaint();
                wait_to_be_stopped(&ctrl_rx, &stop_flag);
                return;
            }
            Ok(StreamEvent::Timeout { consecutive }) => {
                warn!("background thread: measurement timeout ({consecutive})");
                let _ = msg_tx.send(DmmMessage::WaitingForMeter(consecutive));
                ctx.request_repaint();
            }
            Err(e) if e.kind() == ErrorKind::Protocol => {
                // A frame we couldn't parse is not a dead link. Either line
                // noise corrupted a checksum, or the meter sends something no
                // parser reads — and reconnecting fixes neither. It costs a
                // 2 s stall plus an audible identification beep, and for a
                // frame the meter keeps sending it flaps forever: connect,
                // read, fail, repeat.
                //
                // Report it and keep reading. The next good frame clears the
                // message (`DmmMessage::Measurement` resets `last_error`), so
                // one corrupt frame is a blip rather than a hole in the graph.
                protocol_errors = protocol_errors.saturating_add(1);
                warn!("background thread: protocol error ({protocol_errors}): {e}");
                if protocol_errors == 1
                    || protocol_errors.is_multiple_of(PROTOCOL_ERROR_REPORT_INTERVAL)
                {
                    let _ = msg_tx.send(DmmMessage::BadFrame(e));
                    ctx.request_repaint();
                }
            }
            Err(e) => {
                error!("background thread: device error: {e}");
                let _ = msg_tx.send(DmmMessage::Disconnected(e));
                ctx.request_repaint();

                // Reconnection loop. Waits on the stop channel so disconnects
                // propagate within the retry interval instead of up to 2s later,
                // and reports each attempt to the UI so the user sees progress.
                //
                // Release the old link before opening a new one: a Bluetooth
                // transport disconnects its peripheral on drop, and dropped
                // after the reopen that would cut the link just brought back
                // up on the same adapter.
                drop(dmm);
                let refuse = |several| {
                    let _ = msg_tx.send(DmmMessage::SeveralCables(several));
                    ctx.request_repaint();
                };
                let mut pin = match &mut pin {
                    Ok(pin) => pin.as_mut(),
                    Err(several) => {
                        refuse(*several);
                        return;
                    }
                };
                let mut attempt: u32 = 0;
                // Each failure goes out with the next attempt's message, which
                // the UI keeps until the one after.
                let mut last_error: Option<dmm_lib::error::Error> = None;
                let mut waiting_for_own_cable = false;
                let lost = Instant::now();
                loop {
                    // Whatever the link: a meter that stays away this long
                    // doesn't come back on its own.
                    if Instant::now()
                        .checked_duration_since(lost)
                        .is_some_and(|down| down >= reconnect_limit)
                    {
                        warn!("background thread: no reconnect in {reconnect_limit:?}, giving up");
                        let _ = msg_tx.send(DmmMessage::GaveUp(last_error));
                        ctx.request_repaint();
                        return;
                    }
                    attempt += 1;
                    let _ = msg_tx.send(DmmMessage::Reconnecting {
                        attempt,
                        last_error: last_error.take(),
                        waiting_for_own_cable,
                    });
                    ctx.request_repaint();

                    if !wait_to_reconnect(&ctrl_rx, reconnect_interval, &mut paused, &mut tick) {
                        return;
                    }

                    let check = match (pin.as_deref_mut(), &reopen) {
                        (Some(pin), Some(source)) => pin.check(&source.listed),
                        _ => Attempt::Open,
                    };
                    waiting_for_own_cable = check == Attempt::WaitForOwnCable;
                    match check {
                        Attempt::Open => {}
                        Attempt::Hold | Attempt::WaitForOwnCable => continue,
                        Attempt::Refuse(several) => {
                            refuse(several);
                            return;
                        }
                    }

                    // Re-runs the opener whole, detection included: under
                    // Auto the meter that comes back is identified again
                    // rather than assumed to be the one that went away. What
                    // it may open is the pin's to say. Every failure here is
                    // retried, whatever its kind — an adapter that does not
                    // answer yet is the case this loop waits out, so it only
                    // updates the Reconnecting notice. A UT-D07B switched off
                    // and on came back on the third attempt, under BlueZ and
                    // Windows 11 (#25).
                    match open_fn(pin.as_deref()) {
                        // Stopped as it ended: as for the first open, the
                        // link is dropped unasked and unreported.
                        Ok(_) if stop_flag.load(Ordering::Relaxed) => return,
                        Ok((mut d, detected)) => {
                            info!("background thread: reconnected on attempt {attempt}");
                            // Before the UI hears of the new link, so every
                            // command still queued was sent for the one that
                            // went: its dial position, or under Auto-detect
                            // its model, may be gone. Dropped, not sent to
                            // whatever answered.
                            while cmd_rx.try_recv().is_ok() {}
                            establish_connection(
                                &mut d, detected, selected, query_name, &msg_tx, &ctx,
                            );
                            dmm = d;
                            break;
                        }
                        // Called off by the stop flag: not a failed attempt.
                        Err(_) if stop_flag.load(Ordering::Relaxed) => return,
                        Err(err) => {
                            let err = match pin.as_deref() {
                                Some(pin) => pin.open_error(err),
                                None => err,
                            };
                            warn!("background thread: reconnect attempt {attempt} failed: {err}");
                            last_error = Some(err);
                        }
                    }
                }
                // A fresh stream restarts tick scheduling from the
                // post-reconnect instant.
                stream = new_stream(&mut dmm, tick, simulated, &stop_flag, &wake);
                protocol_errors = 0;
                // The dial may have moved while the link was down.
                last_keys = Default::default();
            }
        }
    }
}

/// Extract profile info from a newly opened device, optionally query its name,
/// and send a `Connected` message to the UI.
///
/// `detected` is what identified the meter when nothing named it; `selected`
/// is the row the user picked. Exactly one of them is set, and together they
/// tell the UI which meter it is now looking at, and by what name.
fn establish_connection<T: Transport>(
    dmm: &mut dmm_lib::Dmm<T>,
    detected: Option<Detected>,
    selected: Option<registry::Listing>,
    query_name: bool,
    msg_tx: &mpsc::Sender<DmmMessage>,
    ctx: &egui::Context,
) {
    let profile = dmm.profile();
    let stability = profile.stability;
    let feedback_url = profile.feedback_url();
    let cmds = profile.supported_commands.to_vec();
    // Read before `get_name`, which borrows the device mutably.
    let max_aux_values = profile.max_aux_values;
    let meter_keys = profile.meter_keys;
    // A replay's transport reports the link its file was recorded over.
    let link = dmm.transport().link();
    let bluetooth_selector = dmm.transport().bluetooth_selector().map(str::to_owned);
    let device = detected
        .as_ref()
        .map(|d| d.device)
        .or(selected.map(|l| l.device));
    // A name the meter already gave on this link — to detection, say — is
    // shown either way: it costs nothing more. Asking is what beeps.
    let name = if query_name {
        dmm.get_name().ok().flatten()
    } else {
        dmm.known_name().map(str::to_owned)
    };
    let named_other = dmm.named_other_model();
    let _ = msg_tx.send(DmmMessage::Connected(ConnectedMeter {
        name: name.filter(|n| !n.is_empty()),
        listing: device.map(|d| registry::connected_listing(selected, d)),
        device,
        stability,
        feedback_url,
        link,
        bluetooth_selector,
        supported_commands: cmds,
        meter_keys,
        max_aux_values,
        read_wait: dmm.read_wait(),
        named_other,
    }));
    ctx.request_repaint();
}

/// A stream over `dmm` whose pacing sleep observes the stop request and the
/// wake too.
///
/// Without the stop a 2 s interval keeps the USB handle open for the rest of
/// the tick (plus the read timeout) after the user clicks Disconnect, while
/// the UI already shows Disconnected and offers Connect again. Without the
/// wake a command, Pause or a new interval waits for the next reading. Every
/// stream the thread builds, the first and each one after a reconnect, goes
/// through here.
fn new_stream<'a, T: Transport>(
    dmm: &'a mut dmm_lib::Dmm<T>,
    tick: Duration,
    simulated: bool,
    stop_flag: &Arc<AtomicBool>,
    wake: &Arc<AtomicBool>,
) -> MeasurementStream<'a, T> {
    let tick = session_tick(dmm, tick, simulated);
    let stop = Arc::clone(stop_flag);
    let wake = Arc::clone(wake);
    MeasurementStream::new(dmm, tick)
        .with_cancel(move || stop.load(Ordering::Relaxed))
        .with_wake(move || wake.load(Ordering::SeqCst))
}

/// The tick a stream over `dmm` runs at for an interval of `tick`: floored
/// for a simulated meter that answers at once. Session time on a mock, which
/// is what lets a preseed burst hand out tick-spaced history without waiting
/// for it.
fn session_tick<T: Transport>(dmm: &dmm_lib::Dmm<T>, tick: Duration, simulated: bool) -> Duration {
    if simulated {
        dmm_lib::mock::simulated_tick(dmm.delivery(), tick)
    } else {
        tick
    }
}

/// How often a paused thread wakes to look for work.
///
/// Nothing is read from the meter while paused, but device commands (HOLD,
/// REL, RANGE, …) are user actions rather than acquisition, so they must still
/// reach the meter promptly instead of queueing until resume.
const PAUSE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Apply pending control messages, blocking while paused.
///
/// Returns `false` when the thread should exit: the channel hung up. That is
/// how the UI stops the thread — Disconnect, a `connect()` that replaced the
/// channel, or a panic on the UI thread all drop the sender — and it used to
/// be indistinguishable from "no messages", so the thread kept the USB handle
/// open and polled the meter forever.
fn handle_control(
    ctrl_rx: &mpsc::Receiver<ThreadControl>,
    paused: &mut bool,
    tick: &mut Duration,
) -> bool {
    loop {
        let msg = if *paused {
            match ctrl_rx.recv_timeout(PAUSE_POLL_INTERVAL) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => return true,
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            }
        } else {
            match ctrl_rx.try_recv() {
                Ok(m) => m,
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        };
        apply_control(msg, paused, tick);
    }
}

fn apply_control(msg: ThreadControl, paused: &mut bool, tick: &mut Duration) {
    match msg {
        ThreadControl::SetPaused(p) => *paused = p,
        ThreadControl::SetInterval(ms) => *tick = interval_tick(ms),
    }
}

/// Upper bound on the configured sample interval.
///
/// `sample_interval_ms` is deserialized with `#[serde(default)]` and never
/// validated, so a hand-edited `settings.json` can ask for minutes between
/// samples. The meter then looks dead with nothing on screen explaining why.
/// The UI presets top out at 2 s; this leaves generous room above them while
/// keeping a mistyped value diagnosable.
const MAX_SAMPLE_INTERVAL_MS: u32 = 60_000;

/// The tick for a sample interval of `ms`, clamped to
/// [`MAX_SAMPLE_INTERVAL_MS`].
fn interval_tick(ms: u32) -> Duration {
    if ms > MAX_SAMPLE_INTERVAL_MS {
        warn!("sample_interval_ms {ms} exceeds the {MAX_SAMPLE_INTERVAL_MS} ms maximum, clamping");
    }
    Duration::from_millis(u64::from(ms.min(MAX_SAMPLE_INTERVAL_MS)))
}

/// Wait `interval` before the next reconnect attempt, applying control
/// messages as they come: a pause or a new interval is recorded, and takes
/// effect once the link is back, as there is nothing to halt until then.
/// None cuts the wait short, so a click doesn't start an early attempt or
/// bring two cable checks closer than the interval. On real time, as every
/// wait on the control channel is.
///
/// Returns `false` when the UI hung up, which ends the thread.
fn wait_to_reconnect(
    ctrl_rx: &mpsc::Receiver<ThreadControl>,
    interval: Duration,
    paused: &mut bool,
    tick: &mut Duration,
) -> bool {
    let deadline = Instant::now() + interval;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match ctrl_rx.recv_timeout(left) {
            Ok(msg) => apply_control(msg, paused, tick),
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
    true
}

/// Block until the UI stops the thread: its stop flag, or its control
/// channel hung up.
fn wait_to_be_stopped(ctrl_rx: &mpsc::Receiver<ThreadControl>, stop_flag: &AtomicBool) {
    while !stop_flag.load(Ordering::Relaxed) {
        if let Err(mpsc::RecvTimeoutError::Disconnected) = ctrl_rx.recv_timeout(PAUSE_POLL_INTERVAL)
        {
            return;
        }
    }
}

/// The settings the acquisition thread lists for the readout dropdowns, in
/// the order they are drawn. The others stay on the remote-control buttons;
/// adding one here is what puts it on the readout.
const LISTED_SETTINGS: [Setting; 2] = [Setting::Mode, Setting::Range];

/// The lists last sent for each of [`LISTED_SETTINGS`], keyed by the reading
/// they were built from. `None` — a fresh connection, or a setting the user
/// just changed — forces a re-list.
type ListedKeys = [Option<ChoiceKey>; LISTED_SETTINGS.len()];

/// What a setting's choice list depends on in the reading it was listed for.
///
/// Re-listing is driven by this key moving rather than by every sample: the
/// list is the same for every reading in between, and building it runs on the
/// acquisition thread's hot path.
#[derive(Clone, PartialEq, Eq)]
enum ChoiceKey {
    /// The mode word plus the decoded text. The text is part of the key
    /// because the choice list is not always a pure function of the word. The
    /// mock device keeps one word per dial position and cycles between
    /// scenarios underneath it (Temp, TempDual and TempDiff all report 0x0A),
    /// and a family whose choices depend on more than the word would behave
    /// the same way. Keying on the word alone leaves the dropdown marking a
    /// mode the meter has already left, so picking the live one does nothing.
    Mode(u16, Cow<'static, str>),
    /// The mode word, the live rung, and whether the meter is auto-ranging.
    /// The ladder comes from the mode; the mark moves with the rung; and
    /// auto ↔ manual moves the mark without the rung changing at all.
    Range(u16, u8, bool),
}

impl ChoiceKey {
    /// The key `setting`'s list is built under in `m`.
    fn of(setting: Setting, m: &Measurement) -> Self {
        match setting {
            Setting::Range => Self::Range(m.mode_raw, m.range_raw, m.flags.auto_range),
            // Everything else follows the dial: what a meter can be switched
            // to is decided by the mode it is in.
            _ => Self::Mode(m.mode_raw, m.mode.clone()),
        }
    }
}

/// Send the lists whose key moved with this reading, and record the new keys.
/// Returns whether any did: the mode or range moved.
///
/// Split out of the acquisition loop so it can be driven from a test without
/// a device on the other end.
fn send_stale_choices<T: Transport>(
    dmm: &dmm_lib::Dmm<T>,
    m: &Measurement,
    keys: &mut ListedKeys,
    msg_tx: &mpsc::Sender<DmmMessage>,
) -> bool {
    let mut sent = false;
    for (slot, setting) in keys.iter_mut().zip(LISTED_SETTINGS) {
        if !choices_stale(slot.as_ref(), setting, m) {
            continue;
        }
        *slot = Some(ChoiceKey::of(setting, m));
        let _ = msg_tx.send(DmmMessage::Choices(setting, dmm.choices(setting, m)));
        sent = true;
    }
    sent
}

/// Whether `setting` needs re-listing for `m`, given the key its list was
/// last sent under.
fn choices_stale(last: Option<&ChoiceKey>, setting: Setting, m: &Measurement) -> bool {
    last != Some(&ChoiceKey::of(setting, m))
}

/// Forget the key of a setting the user just changed, so the next reading
/// re-lists it. Which entry is live has changed even where the reading has
/// not — the mock keeps one mode word per dial position.
fn invalidate(keys: &mut ListedKeys, setting: Setting) {
    if let Some(i) = LISTED_SETTINGS.iter().position(|s| *s == setting) {
        keys[i] = None;
    }
}

#[cfg(test)]
mod tests;
