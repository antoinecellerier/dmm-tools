//! The UI side of the acquisition channel: opening and closing it, draining
//! the messages the device thread sends, and drawing the connection help the
//! reading column shows when there is nothing to read.

use dmm_lib::protocol::{Stability, registry};
use dmm_lib::text::TextKind;
use dmm_shared::help::{Diagnosis, MeterChoice};
use dmm_shared::l10n::Localizer;
use dmm_shared::reopen::ReopenPin;
use dmm_shared::tr;
use eframe::egui::{self, RichText, Ui};
use log::{error, info, warn};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use super::alarm::PendingBreach;
use super::connection::{
    self, ConnectedMeter, DmmMessage, RECONNECT_INTERVAL, RECONNECT_LIMIT, RemoteCommand,
    ReopenSource, ThreadContext, spawn_acquisition,
};
use super::connection_issue::{ConnectionIssue, ConnectionNotice, NoticeKind, Unsupported};
use super::toast::{ERROR_GLYPH, Toast, note_dismiss_button, note_dismissed};
use super::{App, ConnectionState, Worker, named_device};
use crate::settings::{CaptureAsk, format_sample_count};

/// Where the capture ask sends a reader for how to run one.
const CAPTURE_GUIDE_URL: &str =
    "https://github.com/antoinecellerier/dmm-tools/blob/main/CONTRIBUTING.md#running-a-capture";

/// The button that copies a note's command, small beside the command's small
/// text; under Touch a button of the usual height, which a finger can hit.
fn copy_button(ui: &mut Ui, l10n: &Localizer) -> egui::Response {
    let label = tr!(l10n, "connection-late-copy");
    if super::Sizing::of(ui.ctx()).touch {
        ui.button(label)
    } else {
        ui.small_button(label)
    }
}

/// How long quitting waits, past the exchange in flight, for the transport's own
/// bounded disconnect.
const EXIT_CLOSE_WAIT: Duration = Duration::from_secs(2);

/// The read quitting allows for while no meter is identified. A backstop: a
/// Bluetooth open the stop flag calls off returns in about half a second.
const EXIT_OPEN_WAIT: Duration = Duration::from_secs(2);

/// How long quitting waits at most for the meter to be let go, `read_wait`
/// being the meter's own ([`dmm_lib::Dmm::read_wait`]), where one is known.
fn exit_wait(read_wait: Option<Duration>) -> Duration {
    read_wait.unwrap_or(EXIT_OPEN_WAIT) + EXIT_CLOSE_WAIT
}

/// The meter a `Connected` identified for a session that was told none, or
/// `None` when there is nothing to tell the user.
///
/// `None` covers the two quiet cases: the session opened a named meter
/// (`detecting` false), so the id that came back is the user's own pick
/// returning, and the mock, which is never on the far end of a cable. A
/// detecting session keeps detecting through its reconnects, so a meter
/// swapped on the cable is identified too, after the first one was saved.
fn detected_under_auto(
    detecting: bool,
    device_id: Option<&'static str>,
) -> Option<&'static registry::SelectableDevice> {
    if !detecting {
        return None;
    }
    device_id
        .and_then(registry::find_device)
        .filter(|d| d.requires_hardware)
}

/// The id to write into `device_family` once a meter has identified itself,
/// or `None` when this connection leaves the settings file alone.
///
/// Saving is the whole point: a session that opens a named model skips the
/// detection cascade, so the `0x5F` a UT61+ beeps at is sent only if
/// `query_device_name` asks for the name — while detecting it goes out either
/// way. Two cases deliberately write nothing.
/// `--device auto` is a session-only override, and session-only
/// values never reach the file ([`crate::settings::Settings::save`] writes the
/// original back under one). And a value that already names that meter is left
/// alone, so a drop and reconnect doesn't rewrite the file each time.
fn detected_device_to_save(
    family: &str,
    detecting: bool,
    overridden: bool,
    device_id: Option<&'static str>,
) -> Option<&'static str> {
    if overridden {
        return None;
    }
    let saved = named_device(family).map(|d| d.id);
    detected_under_auto(detecting, device_id)
        .map(|d| d.id)
        .filter(|id| saved != Some(*id))
}

/// What the toast says when a meter identifies itself under Auto-detect.
///
/// `saved` splits the settings selection, which now names the meter that
/// answered, from a `--device auto` run, which detects for this session only.
fn detected_toast(
    l10n: &Localizer,
    device: &registry::SelectableDevice,
    reported: &str,
    saved: bool,
) -> String {
    let meter = device.display_name();
    let saved = if saved { "yes" } else { "no" };
    // The reported name earns its place only when it is not the model already
    // on screen: a UT61E+ answers "UT61E+". A model no entry claims falls back
    // to the UT61E+ tables, and then the name is the whole story — it is what
    // the user has to quote to get an alias added.
    if !reported.is_empty() && !device.answers_to(reported) {
        tr!(
            l10n,
            "connection-detected-reports",
            meter = meter,
            reported = reported,
            saved = saved
        )
    } else {
        tr!(l10n, "connection-detected", meter = meter, saved = saved)
    }
    .into_owned()
}

/// What the toast says when the meter names another model than the one
/// picked: its tables, specs and keys are the picked model's until `named`
/// is chosen, under the brand of `pick`.
fn other_model_toast(
    l10n: &Localizer,
    reported: &str,
    picked: &str,
    named: &'static registry::SelectableDevice,
    pick: Option<registry::Listing>,
) -> String {
    l10n.help().sentences(
        &l10n.help().other_model(reported, picked),
        &l10n
            .help()
            .gui_choose_meter(MeterChoice::Entry(named), pick),
    )
}

/// What the toast says when detection fell back without hearing the meter's
/// name and the session's own ask then got it: the readings use the fallback
/// model's tables until the next connect, which opens the named one.
fn named_after_detection_toast(
    l10n: &Localizer,
    reported: &str,
    named: &str,
    saved: bool,
) -> String {
    let saved = if saved { "yes" } else { "no" };
    tr!(
        l10n,
        "connection-named-after-detection",
        reported = reported,
        named = named,
        saved = saved
    )
    .into_owned()
}

/// What the toast says when a command the user sent failed: `command`'s
/// subject, and the library's `error`, then what to pick when the meter is
/// another model than `picked`.
fn command_failed_toast(
    l10n: &Localizer,
    command: &RemoteCommand,
    error: &dmm_lib::error::Error,
    picked: Option<registry::Listing>,
) -> String {
    let remedy = match (Diagnosis::of(error, None, picked), command) {
        (Diagnosis::OtherMeter(choice), _) => Some(l10n.help().gui_choose_meter(choice, picked)),
        // A switch the meter refused or didn't take: the dial is the usual
        // reason, as dmm-cli's `set` says.
        (_, RemoteCommand::Select(setting, _))
            if matches!(error, dmm_lib::error::Error::CommandRejected(reason)
                if dmm_shared::help::dial_explains(reason)) =>
        {
            Some(l10n.help().switch_check_dial(setting.name()).into_owned())
        }
        _ => None,
    };
    let error = l10n.error(error);
    let failed = match command {
        RemoteCommand::Named(name) => {
            tr!(
                l10n,
                "connection-command-failed",
                command = *name,
                error = error
            )
        }
        RemoteCommand::Select(setting, _) => tr!(
            l10n,
            "connection-switch-failed",
            setting = setting.name(),
            error = error
        ),
    };
    match remedy {
        Some(remedy) => tr!(
            l10n,
            "connection-failed-then",
            failed = failed,
            remedy = remedy
        )
        .into_owned(),
        None => failed.into_owned(),
    }
}

/// A meter that identified itself under Auto-detect.
struct Detected {
    device: &'static registry::SelectableDevice,
    /// Whether it became the saved device.
    saved: bool,
}

impl App {
    /// Save the meter that just identified itself as the device: what was
    /// detected, or `None` where there is nothing to save or say.
    ///
    /// Only a session that was detecting gets here: under a named model the
    /// `Connected` id is the pick the user already made. What is saved is what
    /// the *next* session opens — this one is already running that protocol,
    /// so nothing reconnects and no reading is lost. `new_meter` is false for
    /// a reconnect that found the meter already on screen, which changes
    /// nothing.
    fn save_detected_device(
        &mut self,
        device_id: Option<&'static str>,
        new_meter: bool,
    ) -> Option<Detected> {
        if !new_meter {
            return None;
        }
        let device = detected_under_auto(self.connection.detecting, device_id)?;
        let to_save = detected_device_to_save(
            &self.settings.shared.device_family,
            self.connection.detecting,
            self.settings.overrides.has_device(),
            device_id,
        );
        if let Some(id) = to_save {
            info!("UI: saving detected device {id} as the selected device");
            self.settings.shared.device_family = id.to_string();
        }
        Some(Detected {
            device,
            saved: to_save.is_some(),
        })
    }

    /// Save the meter that just identified itself as the device (see
    /// `save_detected_device`), and say so.
    fn remember_detected_device(
        &mut self,
        device_id: Option<&'static str>,
        reported: &str,
        new_meter: bool,
    ) {
        let Some(detected) = self.save_detected_device(device_id, new_meter) else {
            return;
        };
        let news = detected_toast(&self.l10n, detected.device, reported, detected.saved);
        self.toasts.push(Toast::info(news));
    }

    /// Say that lowering Buffer size ended the capture that was running.
    ///
    /// Deliberately not the full-buffer wording: that names the new bound,
    /// which here is *smaller* than what the buffer holds — a capture keeps
    /// every sample it took, so quoting the bound would read as if the
    /// difference had been thrown away.
    pub(super) fn buffer_shrunk_toast(&mut self) {
        let count = self.capture.recording.recording_samples().len();
        self.toasts.push(Toast::error(tr!(
            self.l10n,
            "connection-buffer-shrunk",
            count = count,
            kept = format_sample_count(count)
        )));
    }

    /// Say that the recording stopped because it filled the buffer, at the
    /// size the user configured.
    pub(super) fn buffer_full_toast(&mut self) {
        let count = self.settings.max_samples;
        self.toasts.push(Toast::error(tr!(
            self.l10n,
            "connection-buffer-full",
            count = count,
            kept = format_sample_count(count)
        )));
    }

    /// The interval the graph judges its gaps by for a sample interval of
    /// `ms`: an imported file's or a replay's readings come no more often
    /// than the file has them, and judged by the viewer's interval alone a
    /// recording spaced wider than it broke at every point.
    pub(super) fn gap_interval_ms(&self, ms: u32) -> u32 {
        let file = self.source.import_cadence_ms.or_else(|| {
            self.source.replay.as_ref().map(|source| {
                u32::try_from(source.replay.cadence().as_millis()).unwrap_or(u32::MAX)
            })
        });
        file.map_or(ms, |cadence| ms.max(cadence))
    }

    /// Tell the graph and the session integral how far apart readings come
    /// at a sample interval of `ms`, so both judge a gap alike.
    pub(super) fn set_gap_interval(&mut self, ms: u32) {
        let gap_ms = self.gap_interval_ms(ms);
        self.graph.set_sample_interval_ms(gap_ms);
        self.capture
            .session
            .integrator
            .set_sample_interval(std::time::Duration::from_millis(u64::from(gap_ms)));
    }

    /// Readings stopped (a pause, a lost link, a meter gone quiet): the graph
    /// marks the gap, and the session integral does not bridge it.
    pub(super) fn mark_data_loss(&mut self) {
        self.graph.push_data_loss();
        self.capture.session.integrator.push_gap();
    }

    /// Put the **Sample interval** in Settings into effect: the graph's gap
    /// threshold, and a running session's acquisition, at once.
    pub(super) fn apply_sample_interval(&mut self) {
        let ms = self.settings.sample_interval_ms;
        self.set_gap_interval(ms);
        if let Some(worker) = &self.connection.worker {
            worker.control(connection::ThreadControl::SetInterval(ms));
        }
    }

    /// Make this Connect the session's zero, the first time a recording is
    /// opened.
    ///
    /// Playback measures every frame's offset from the origin, so pinning it
    /// while the arguments were parsed dropped whatever fell due while the
    /// window and the GPU were starting — and with auto-connect off, a Connect
    /// past the recording's length found it already ended. A later
    /// Disconnect/Connect keeps the origin, so the recording resumes where the
    /// session has got to.
    ///
    /// `true` when this call pinned it: the recording starts from the top.
    fn pin_replay_origin(&mut self, recorded: SystemTime) -> bool {
        if self.clock.wall_origin().is_some() {
            return false;
        }
        self.clock = self.clock.clone().with_wall_origin(recorded);
        true
    }

    pub(super) fn connect(&mut self, ctx: &egui::Context) {
        self.start_connection(ctx, false);
    }

    /// `paused` starts the thread paused.
    fn start_connection(&mut self, ctx: &egui::Context, paused: bool) {
        self.disconnect();
        // A new attempt reports afresh: the last failure would otherwise hide
        // the Detecting and Waiting notices until this attempt fails too.
        self.connection.last_error = None;
        // An imported session's readings are the file's, stamped on a time
        // base of their own: a meter's never join them.
        if self.source.is_import() {
            self.reset_session_for_import();
        }
        self.saved_device_toast();

        // Unbounded: `drain_messages` empties the message channel every
        // frame, and from `App::logic` while the window is hidden, so it only
        // ever holds what arrived since the last pass. On Android eframe
        // calls neither while the activity has no window, and the channel
        // grows until it is back ("Readings while the Android app is in the
        // background" in docs/future-improvements.md).
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        if paused {
            // Queued before the thread starts: sent after, a meter that opens
            // at once could be read first.
            let _ = ctrl_tx.send(connection::ThreadControl::SetPaused(true));
        }
        let (cmd_tx, cmd_rx) = mpsc::channel::<RemoteCommand>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let wake = Arc::new(AtomicBool::new(false));
        let frame_asked = Arc::new(AtomicBool::new(false));
        self.connection.worker = Some(Worker {
            rx: msg_rx,
            ctrl_tx,
            stop_flag: Arc::clone(&stop_flag),
            cmd_tx,
            wake: Arc::clone(&wake),
            frame_asked: Arc::clone(&frame_asked),
        });
        let sample_interval_ms = self.settings.sample_interval_ms;
        // `None` = Auto-detect: nothing names the meter, so the opener works
        // it out from the bytes it sends.
        let device_entry = self.selected_device();
        // Where this Connect's scan leaves the other devices it hears.
        let heard = self.begin_bluetooth_offer();
        self.set_gap_interval(sample_interval_ms);
        let mut thread_ctx = ThreadContext {
            msg_tx,
            ctrl_rx,
            cmd_rx,
            ctx: ctx.clone(),
            selected: self.picked_listing(),
            query_name: self.settings.query_device_name,
            sample_interval_ms,
            simulated: false,
            reconnect_interval: RECONNECT_INTERVAL,
            reconnect_limit: RECONNECT_LIMIT,
            stop_flag,
            wake,
            frame_asked,
            reopen: None,
            after: self.connection.stopping.take(),
        };

        let playback = self
            .source
            .replay
            .as_ref()
            .map(|source| (Arc::clone(&source.replay), source.recorded));
        if let Some((replay, recorded)) = playback {
            // Queued at the first Connect, and again after an import cleared
            // the session; a plain Disconnect/Connect resumes the playback,
            // and the markers already played are on their readings.
            if self.pin_replay_origin(recorded) || std::mem::take(&mut self.source.requeue_replay) {
                self.markers
                    .reserve(replay.markers.iter().map(|m| m.number).max().unwrap_or(0));
                self.source.replay_markers = replay.markers.iter().cloned().collect();
                self.source.replay_view = replay
                    .view
                    .as_deref()
                    .and_then(super::import::parse_view)
                    .map(|view| {
                        let reach = super::import::view_reach(&view);
                        (view, reach)
                    });
            }
            self.drop_replay_markers_passed(replay.cadence());
            // The file says which meter its frames came from, so that entry is
            // reported rather than whatever the Settings row currently names.
            // No interval floor: the protocol sleeps until each frame is due,
            // and the Sample interval keeps one frame per tick of the file's
            // as it does a live meter's.
            thread_ctx.selected = Some(replay.listing);
            let clock = self.clock.clone();
            spawn_acquisition(
                // A replay cannot fail once it is open, so the retry loop
                // never re-runs this; a manual Disconnect then Connect does.
                // The origin the first Connect pinned stands for the rest of
                // the session, so re-opening picks the recording up where the
                // session has got to instead of starting it again. Nothing to
                // detect — the file names it.
                move |_| replay.open(clock.clone()).map(|dmm| (dmm, None)),
                thread_ctx,
            );
        } else if let Some(device) = device_entry.filter(|d| !d.requires_hardware) {
            // Only the mock has scenarios: another simulated meter ignores
            // the setting.
            let saved_mode = if device.id == dmm_lib::mock::MOCK.id {
                self.settings.shared.mock_mode()
            } else {
                Ok(None)
            };
            let mock_mode = match saved_mode {
                Ok(mode) => mode,
                // Only a hand-edited settings file reaches this: clap
                // rejects a bad `--mock-mode` and the Settings row writes
                // labels. Auto-cycling silently looked like the pin was
                // ignored, so say so; the log lists the modes.
                Err(unknown) => {
                    warn!(
                        "the settings file's mock_mode {:?} is not a mock mode; modes: {}",
                        unknown.given,
                        dmm_lib::mock::MockMode::label_list()
                    );
                    let message = self.l10n.help().sentences(
                        &self.l10n.help().saved_mock_mode_unknown(&unknown),
                        &tr!(self.l10n, "connection-saved-mock-mode-unknown-action"),
                    );
                    self.toasts.push(Toast::error(message));
                    None
                }
            };
            thread_ctx.simulated = true;
            let clock = self.clock.clone();
            spawn_acquisition(
                // Cloned inside: this closure is re-run on every reconnect,
                // and the session clock outlives each `Dmm` it opens. Nothing
                // to detect — the mock is what it says it is.
                move |_| {
                    dmm_lib::mock::open_simulated(device, mock_mode, clock.clone())
                        .map(|dmm| (dmm, None))
                },
                thread_ctx,
            );
        } else if let Some(count) = self.bluetooth.scenario {
            // `--bluetooth-scenario`: no radio and no bus, and no meter. Only
            // an address is reported as not found: any other selector would
            // have the notice list the bus.
            let peer = self
                .bluetooth_peer()
                .map(|d| d.selector.clone())
                .filter(|s| dmm_lib::is_bluetooth_selector(s));
            spawn_acquisition(
                move |_| {
                    if peer.is_none()
                        && let Ok(mut heard) = heard.lock()
                    {
                        *heard = super::bluetooth_device::scenario_devices(count);
                    }
                    type Opened = (
                        dmm_lib::Dmm<Box<dyn dmm_lib::transport::Transport>>,
                        Option<dmm_lib::detect::Detected>,
                    );
                    Err::<Opened, _>(match &peer {
                        Some(selector) => dmm_lib::error::Error::AdapterNotFound(selector.clone()),
                        None => dmm_lib::error::Error::NoTransportFound {
                            cables: Vec::new(),
                            bluetooth_searched: true,
                        },
                    })
                },
                thread_ctx,
            );
        } else {
            let adapter = self.settings.overrides.adapter.clone();
            let peer = self.bluetooth_peer().map(|d| d.selector.clone());
            // Only an open the radio may get a turn in waits for the list's
            // scan: a cable-only meter has nothing to do with it.
            let on_radio = adapter.is_some()
                || (self.settings.shared.bluetooth
                    && device_entry.is_none_or(|d| {
                        d.bluetooth_only() || dmm_lib::searches_bluetooth(Some(d))
                    }));
            let scanning = self.bluetooth.scanning();
            let bluetooth = self.settings.shared.bluetooth;
            // A Bluetooth open can take seconds; stopping the thread calls it
            // off, so Disconnect and quit don't wait for it.
            let stop = Arc::clone(&thread_ctx.stop_flag);
            thread_ctx.reopen = Some(ReopenSource {
                device: device_entry,
                adapter: adapter.clone(),
                bluetooth,
                listed: Box::new(dmm_shared::reopen::listed_cables),
            });
            spawn_acquisition(
                // Re-run on every reconnect, detection included: a meter that
                // comes back is identified again rather than assumed to be the
                // one that left. The pin says what a reconnect may open.
                move |pin: Option<&ReopenPin>| {
                    if pin.is_none() && on_radio {
                        super::bluetooth_device::wait_for_scan(&scanning, &stop);
                    }
                    let opts = match pin {
                        Some(pin) => pin.options(Some(&stop)),
                        None => dmm_lib::OpenOptions {
                            adapter: adapter.as_deref(),
                            bluetooth,
                            bluetooth_peer: peer.as_deref(),
                            stop: Some(&stop),
                            heard: Some(&heard),
                        },
                    };
                    match device_entry {
                        Some(device) => dmm_lib::open_device(device, opts).map(|dmm| (dmm, None)),
                        None => {
                            dmm_lib::open_auto(opts).map(|(dmm, detected)| (dmm, Some(detected)))
                        }
                    }
                },
                thread_ctx,
            );
            self.connection.detecting = device_entry.is_none();
        }
        // Until the thread reports the meter open, or fails to: Connect
        // turns into Cancel meanwhile, as a second open on the same meter
        // would fight the first for its replies.
        self.connection.state = ConnectionState::Connecting;
    }

    /// Connect again for a device or mock mode picked in Settings, still
    /// paused if the session was: Pause halts acquisition until the user
    /// resumes, and a pick in Settings is no resume. The new thread reads its
    /// controls before its first reading; the gap is already marked.
    pub(super) fn reconnect_keeping_pause(&mut self, ctx: &egui::Context) {
        let paused = self.connection.paused;
        self.start_connection(ctx, paused);
        self.connection.paused = paused;
    }

    pub(super) fn disconnect(&mut self) {
        // Data stops here. The graph keeps its history across a reconnect, so
        // the resulting hole needs marking as a genuine gap.
        self.mark_data_loss();
        self.connection.hang_up();
    }

    /// [`disconnect`](Self::disconnect), then wait for the acquisition
    /// thread to end, so its transport is closed cleanly before the process
    /// exits.
    ///
    /// The thread holds the only senders of the message channel and drops
    /// its `Dmm` before them, so the channel hanging up means the transport
    /// has closed. A thread stopped earlier by Disconnect is waited for the
    /// same way, and a running one only closes its channel after the one
    /// before it. Returns at once when no thread is left; one stuck past
    /// [`exit_wait`] is left behind.
    pub(super) fn disconnect_and_wait(&mut self) {
        if self.connection.worker.is_some() {
            self.disconnect();
        }
        let Some(rx) = self.connection.stopping.take() else {
            return;
        };
        let mut wait = exit_wait(self.connection.stopping_read_wait);
        let mut deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match rx.recv_timeout(left) {
                // Identified, but not shown yet when the app quit: the thread
                // may be in its first read.
                Ok(DmmMessage::Connected(meter)) => {
                    wait = exit_wait(Some(meter.read_wait));
                    deadline = Instant::now() + wait;
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        warn!("the acquisition thread did not stop within {wait:?}");
    }

    /// Drop everything derived from the sample stream: graph history and
    /// the samples Export… would save from it, session statistics, the
    /// integrator and the last reading.
    ///
    /// Shared by `Ctrl+L`, the Clear button and a change of software scale,
    /// which all mean the same thing — the numbers accumulated so far no
    /// longer describe what is being measured. A recording is deliberately
    /// not touched; Clear has never discarded a capture.
    pub(super) fn clear_session(&mut self) {
        self.graph.clear();
        self.capture.recording.clear_history();
        self.capture.session.reset();
        if let Some(alarm) = &mut self.alarm {
            alarm.clear_counts();
        }
        self.last_measurement = None;
        self.held.clear();
    }

    /// Another meter answered: what the session holds is the last one's.
    /// The graph, the history, the statistics and the alarm counts start
    /// again, as Clear starts them, and a running recording with samples
    /// stops, as a file names one meter; what it recorded stays, to export
    /// under the meter it came from.
    fn start_new_source(&mut self) {
        info!("UI: another meter answered; the session starts again");
        self.clear_session();
        self.graph.start_new_source();
        self.restart_alarm();
        self.capture.source = None;
        if self.capture.recording.is_active()
            && self.capture.recording.recording_samples().len() > 0
        {
            self.apply_recording_toggle();
            // The model the meter names, as the other-model news does.
            let meter = self.connection.meter.as_ref().and_then(|m| {
                m.named_other
                    .map(|named| registry::named_under_pick(self.picked_listing(), named))
                    .or(m.listing)
            });
            let name = meter.map_or(super::export::UNKNOWN_DEVICE, |l| l.display_name());
            let stopped = tr!(
                self.l10n,
                "connection-other-meter-recording",
                meter = self.l10n.label(dmm_lib::text::TextKind::Model, name)
            );
            self.toasts.push(Toast::error(stopped));
        }
    }

    /// Judge the next reading afresh against the same limits: bound to its
    /// own first reading, not to the quantity and zone the last source left.
    /// Should that reading put the limits in another unit, the alarm goes
    /// off instead (see `check_alarm`).
    pub(super) fn restart_alarm(&mut self) {
        if let Some(alarm) = &self.alarm {
            // A restart before the last one bound keeps the binding before it.
            if let Some(binding) = alarm.binding() {
                self.alarm_bound_before = Some(binding.clone());
            }
            self.alarm = Some(dmm_lib::alarm::Alarm::new(
                alarm.limits(),
                alarm.hysteresis(),
            ));
        }
    }

    pub(super) fn drain_messages(&mut self) {
        self.tell_unrecognised(dmm_lib::protocol::first_unrecognised());
        // Drain with `try_recv` rather than `try_iter` so a hung-up sender is
        // distinguishable from an empty queue: the acquisition thread dropping
        // its sender is the only signal that it has died.
        let mut messages: Vec<DmmMessage> = Vec::new();
        let mut thread_gone = false;
        if let Some(worker) = &self.connection.worker {
            worker.take_frame();
            loop {
                match worker.rx.try_recv() {
                    Ok(msg) => messages.push(msg),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        thread_gone = true;
                        break;
                    }
                }
            }
        }

        let mut clear_channel = false;
        let mut breaches = Vec::new();
        for msg in messages {
            match msg {
                DmmMessage::Connected(meter) => self.on_connected(meter),
                DmmMessage::Ended => {
                    self.connection.ended = true;
                }
                DmmMessage::WaitingForMeter(count) => self.on_waiting_for_meter(count),
                DmmMessage::Reconnecting {
                    attempt,
                    last_error,
                    waiting_for_own_cable,
                } => {
                    self.connection.reconnect_attempt = attempt;
                    self.connection.reconnect_last_error = last_error;
                    self.connection.waiting_for_own_cable = waiting_for_own_cable;
                }
                DmmMessage::SeveralCables(several) => {
                    warn!("UI: no reconnect: {} USB cables", several.count);
                    self.connection.last_error = Some(ConnectionIssue::SeveralCables(several));
                    // A next Connect could open the other meter's cable, and
                    // what it reads must not join this recording.
                    if self.capture.recording.is_active() {
                        self.apply_recording_toggle();
                        self.toasts.push(Toast::error(tr!(
                            self.l10n,
                            "connection-several-cables-recording"
                        )));
                    }
                    clear_channel = true;
                }
                DmmMessage::GaveUp(last_error) => {
                    warn!("UI: no reconnect: the link stayed down");
                    let reason = self.l10n.help().reconnect_gave_up().into_owned();
                    self.toasts.push(Toast::error(reason));
                    // What the last attempt found, and its help, is what
                    // to act on. It found nothing when it waited for its
                    // own cable, which the top bar said meanwhile.
                    self.connection.last_error =
                        Some(last_error.map_or(ConnectionIssue::GaveUp, |e| self.issue_from(e)));
                    clear_channel = true;
                }
                DmmMessage::CablesAtOpen {
                    several,
                    reconnects,
                } => {
                    let opened = self.l10n.help().cables_at_open(several);
                    let message = if reconnects {
                        opened.into_owned()
                    } else {
                        let no_reconnect = self.l10n.help().cables_no_reconnect();
                        format!("{opened} {no_reconnect}")
                    };
                    self.toasts.push(Toast::caution(message));
                }
                DmmMessage::Measurement(m) => breaches.extend(self.on_measurement(m)),
                DmmMessage::Disconnected(err) => {
                    info!("UI: disconnected: {err} ({:?})", err.kind());
                    self.connection.link_lost();
                    self.held.clear();
                    // Tell the graph this was a real loss of data. It can't
                    // infer that from timestamps — the meter goes quiet for
                    // over a second while auto-ranging, which looks the same
                    // as an unplugged cable.
                    self.mark_data_loss();
                }
                // The thread has ended: the session goes with it.
                DmmMessage::Failed(e, instruments) => {
                    error!("UI: error: {e}");
                    self.connection.last_error =
                        Some(self.issue_from(e).with_instruments(instruments));
                    self.keep_bluetooth_offer();
                    clear_channel = true;
                }
                // The thread reads on, and the next good frame clears it.
                DmmMessage::BadFrame(e) => {
                    error!("UI: error: {e}");
                    self.connection.last_error = Some(self.issue_from(e));
                }
                DmmMessage::Internal(msg) => {
                    error!("UI: error: internal error: {msg}");
                    self.connection.last_error = Some(ConnectionIssue::Internal(msg));
                    clear_channel = true;
                }
                DmmMessage::CommandFailed { command, error } => {
                    let message =
                        command_failed_toast(&self.l10n, &command, &error, self.picked_listing());
                    self.toasts.push(Toast::error(message));
                }
                DmmMessage::Choices(setting, choices) => {
                    self.connection.choices.set(setting, choices);
                }
                DmmMessage::LateReadings(notice) => {
                    self.connection.late_readings = Some(notice);
                }
                DmmMessage::BluetoothTied(count) => {
                    let message = self.l10n.help().bluetooth_tied(count).into_owned();
                    self.toasts.push(Toast::caution(message));
                }
                DmmMessage::UnlistedName { opened, name } => {
                    // A device chosen in Settings opens at every start:
                    // its name is asked for once, not each time.
                    if self.bluetooth_peer().is_some()
                        && let Some(chosen) = self.settings.shared.bluetooth_device.as_mut()
                    {
                        if chosen.report_asked {
                            continue;
                        }
                        chosen.report_asked = true;
                    }
                    let pick = self.picked_listing();
                    let opened = registry::connected_listing(pick, opened).display_name();
                    let opened = self.l10n.label(dmm_lib::text::TextKind::Model, opened);
                    let message = self.l10n.help().sentences(
                        &self.l10n.help().unlisted_bluetooth_name(&opened, &name),
                        &tr!(self.l10n, "connection-unlisted-name-report"),
                    );
                    self.toasts.push(Toast::caution(message));
                }
                DmmMessage::OtherData { named, opened } => {
                    // Both by the names the pick's brand sells them under.
                    let pick = self.picked_listing();
                    let shown = registry::named_under_pick(pick, named).display_name();
                    let opened = registry::connected_listing(pick, opened).display_name();
                    let label = |name| self.l10n.label(dmm_lib::text::TextKind::Model, name);
                    let help = self.l10n.help();
                    let message = help.sentences(
                        &help.other_data(&label(shown), &label(opened)),
                        &help.gui_choose_meter(MeterChoice::Entry(named), pick),
                    );
                    self.toasts.push(Toast::error(message));
                }
            }
        }

        self.mark_breaches(breaches);

        if thread_gone && !clear_channel {
            // The acquisition thread ended without saying why: a panic or a
            // failed open says so and ends the session itself. Nothing more
            // will ever arrive on this channel, so drop the connection instead
            // of leaving a green "Connected" dot and enabled controls in
            // front of a dead thread.
            error!("UI: acquisition thread exited unexpectedly");
            if self.connection.last_error.is_none() {
                self.connection.last_error = Some(ConnectionIssue::Stopped);
            }
            clear_channel = true;
        }

        if clear_channel {
            // Disconnect properly: send stop signal so the background thread exits
            self.disconnect();
        }
    }

    /// Ask for a report, once, when a meter sent data no parser knows: the
    /// library logs it, which a desktop user never sees.
    fn tell_unrecognised(&mut self, report: Option<&dmm_lib::protocol::Unrecognised>) {
        if self.told_unrecognised {
            return;
        }
        let Some(report) = report else {
            return;
        };
        self.told_unrecognised = true;
        let message = self.l10n.help().sentences(
            &self.l10n.help().unrecognised_data(report),
            &tr!(self.l10n, "connection-unrecognised-report"),
        );
        self.toasts.push(Toast::caution(message));
    }

    /// What to tell the user about a library failure, for this session's
    /// pick and adapter.
    fn issue_from(&self, e: dmm_lib::error::Error) -> ConnectionIssue {
        let adapter = dmm_shared::help::explaining_address(
            &e,
            self.settings.overrides.adapter.as_deref(),
            self.bluetooth_peer().map(|d| d.selector.as_str()),
        );
        ConnectionIssue::from_error(e, adapter, self.picked_listing())
    }

    /// A link is up: record the meter, save or toast about the model it
    /// names, and clear the error and reconnect state.
    fn on_connected(&mut self, meter: ConnectedMeter) {
        self.connection.link_up();
        self.held.clear();
        self.capture.device_aux_slots = meter.max_aux_values;
        let device_id = meter.device.map(|d| d.id);
        self.capture.meter_id = device_id;
        let reported = meter.name.clone().unwrap_or_default();
        let (named, picked) = (meter.named_other, meter.device);
        // A reconnect is the same meter, told about already.
        let id = |d: Option<&registry::SelectableDevice>| d.map(|d| d.id);
        let told = named.is_some()
            && self
                .connection
                .meter
                .as_ref()
                .is_some_and(|m| id(m.named_other) == id(named));
        // A detecting reconnect saves and announces only a meter other than
        // the one on screen.
        let source = meter.source();
        let new_meter = !self
            .connection
            .meter
            .as_ref()
            .is_some_and(|m| m.source().same_meter(&source, self.connection.detecting));
        self.connection.meter = Some(meter);
        let detected = detected_under_auto(self.connection.detecting, device_id).is_some();
        match (named, picked) {
            // Detection fell back without hearing the name: the meter that then
            // named itself is the one to save.
            (Some(named), _) if detected => {
                // Saved, and said by the failure below rather than as news.
                let saved = self
                    .save_detected_device(Some(named.id), new_meter)
                    .is_some_and(|d| d.saved);
                if new_meter {
                    self.toasts.push(Toast::error(named_after_detection_toast(
                        &self.l10n,
                        &reported,
                        named.display_name(),
                        saved,
                    )));
                }
            }
            (Some(named), Some(picked)) => {
                if !told {
                    // Under the name it was picked by, and the named model
                    // under the same brand.
                    let pick = self.picked_listing();
                    let picked = registry::connected_listing(pick, picked).display_name();
                    self.toasts.push(Toast::error(other_model_toast(
                        &self.l10n, &reported, picked, named, pick,
                    )));
                }
            }
            // Under Auto-detect the meter that just named itself becomes the
            // saved device, so the next session opens it pinned instead of
            // probing the cable again.
            _ => self.remember_detected_device(device_id, &reported, new_meter),
        }
        // Last, so a recording stopped is the newest card, over the news above.
        if self
            .capture
            .source
            .is_some_and(|before| !before.continues(&source, self.connection.detecting))
        {
            self.start_new_source();
        }
        if let Some(meter) = &self.connection.meter {
            info!(
                "UI: connected to {} (meter reports {:?})",
                meter
                    .listing
                    .map_or("an unnamed meter", |l| l.display_name()),
                meter.name
            );
        }
    }

    /// The meter missed `count` reads in a row: the waiting notice, and past
    /// the threshold the no-response one. The link is up, so the session
    /// stays.
    fn on_waiting_for_meter(&mut self, count: u32) {
        self.connection.waiting_timeouts = count;
        // A recording plays its pauses back as timeouts, and they break
        // nothing on their own: its spacing judges its gaps, for the graph and
        // the integral alike (`gap_interval_ms`). A pause past that is a gap,
        // marked as a meter's outage is, so an over-range band stops where
        // the recording did. Nor is it a quiet meter: there is no device
        // selection to check, no USB mode to switch on, and the file carries
        // on by itself once the pause is over.
        if self.source.replay.is_some() {
            if self.graph.quiet_past_a_gap(self.clock.now()) {
                self.mark_data_loss();
            }
            return;
        }
        // No reading for a read timeout: nothing to integrate across, whatever
        // the interval.
        self.capture.session.integrator.push_gap();
        // A timeout never raises Disconnected — the bridge is still enumerated,
        // the meter just isn't answering (auto power-off, or unplugged at the
        // meter end). Without this an outage during an overload would be drawn
        // as one long band, claiming over-range for a stretch nothing was heard
        // in. Same threshold the "no response" notice uses.
        if count >= dmm_lib::stream::NO_RESPONSE_TIMEOUTS {
            self.mark_data_loss();
        }
        // Crossing the threshold is a failure, recorded once.
        if count == dmm_lib::stream::NO_RESPONSE_TIMEOUTS {
            // The log stays English.
            error!(
                "UI: error: {}",
                connection::no_response(&crate::l10n::english())
            );
            // What the threshold counts is timeouts, so the notice is a
            // timeout's.
            self.connection.last_error = Some(self.issue_from(dmm_lib::error::Error::Timeout));
        }
    }

    /// A reading from the meter, unless paused: into the capture, the graph
    /// and the display. The alarm breach it raises, if any, to be marked
    /// once the drain is done.
    fn on_measurement(&mut self, m: dmm_lib::measurement::Measurement) -> Option<PendingBreach> {
        self.connection.last_error = None;
        self.connection.waiting_timeouts = 0;
        // Before the pause check: a paused link has still answered.
        if !self.connection.has_read {
            self.note_first_reading(jiff::Timestamp::now());
        }
        self.connection.has_read = true;
        if self.connection.paused {
            return None;
        }

        self.give_trace_choice(&m.mode);
        let (m, filled) =
            self.capture
                .ingest(m, &self.transform, &mut self.graph, &self.connection);
        if filled {
            self.buffer_full_toast();
        }

        self.place_replay_marker(&m);
        // After the file's marker: a breach on the same reading adds its note
        // to that marker rather than pushing it on.
        let breach = self.check_alarm(&m);
        self.apply_replay_view(&m);
        // Specs are attached to each measurement by `Dmm::request_measurement`;
        // last_measurement.spec / .mode_spec is what render code reads.
        // Filled in from the frames before it when the meter sends a reading's
        // parts in frames of their own.
        let shown = self.held.fill_in(self.last_measurement.as_ref(), m);
        self.last_measurement = Some(shown);
        breach
    }

    /// Draw the notice for readings arriving two at a time under the
    /// reading, until dismissed: the title, what happens and, where there
    /// is one, the command that fixes the link, with a button to copy it.
    ///
    /// Not drawn in the big-meter modes, as the connection help is not.
    pub(super) fn show_late_readings(&mut self, ui: &mut Ui) {
        let Some(notice) = &self.connection.late_readings else {
            return;
        };
        let warn_color = self
            .settings
            .theme_colors(ui.visuals().dark_mode)
            .status_warning();
        let mut close = None;
        let mut copied = false;
        ui.add_space(8.0);
        // The close button goes in first, from the right, so the title wraps
        // in what is left, as in a toast; inset by a scrollbar's width, as
        // the column's bar floats over its right edge when it scrolls.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            let scroll = &ui.spacing().scroll;
            ui.add_space(scroll.bar_width + scroll.bar_outer_margin);
            close = Some(note_dismiss_button(ui, &self.l10n));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{ERROR_GLYPH} {}", self.l10n.late_readings_title()))
                            .color(warn_color),
                    )
                    .wrap(),
                );
            });
        });
        ui.add(
            egui::Label::new(RichText::new(self.l10n.late_readings_advice(notice)).small()).wrap(),
        );
        if let Some(command) = &notice.command {
            ui.add_space(4.0);
            // Copy follows the command's last word, on that line when there
            // is room for it.
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(command)
                            .small()
                            .family(egui::FontFamily::Monospace),
                    )
                    .wrap()
                    .selectable(true),
                );
                copied = copy_button(ui, &self.l10n).clicked();
            });
            if copied {
                ui.ctx().copy_text(command.clone());
            }
        }
        if notice.report {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(RichText::new(tr!(self.l10n, "connection-late-report")).small())
                    .wrap(),
            );
        }
        if close.is_some_and(|close| note_dismissed(ui, &close)) {
            self.connection.late_readings = None;
        }
        if copied {
            self.toasts
                .push(Toast::info(tr!(self.l10n, "connection-late-copied")));
        }
    }

    /// A link's first reading, at `now`: an experimental meter this machine
    /// has not read before is noted, and one first read a few days ago has
    /// its capture asked for, unless that was dismissed.
    ///
    /// Only a meter on the bench counts, so neither a replay nor the mock;
    /// nor one that names another model than the entry opened, whose id
    /// would name the wrong meter in the command. `--replay-capture-ask`
    /// counts a replay's meter as one on the bench.
    fn note_first_reading(&mut self, now: jiff::Timestamp) {
        if self.source.replay.as_ref().is_some_and(|r| !r.asks_capture) {
            return;
        }
        let Some(meter) = &self.connection.meter else {
            return;
        };
        let (Some(device), Some(listing)) = (meter.device, meter.listing) else {
            return;
        };
        if meter.stability != Stability::Experimental
            || !device.requires_hardware
            || meter.named_other.is_some()
        {
            return;
        }
        match self.settings.capture_asks.get(device.id) {
            None => {
                // To the second, as the file's other times are.
                let first_used = jiff::Timestamp::from_second(now.as_second()).unwrap_or(now);
                let ask = CaptureAsk {
                    first_used,
                    dismissed: false,
                };
                self.settings
                    .capture_asks
                    .insert(device.id.to_string(), ask);
            }
            Some(ask) if ask.is_due(now) => self.connection.capture_ask = Some(listing),
            Some(_) => {}
        }
        // Noted under a clock that ran ahead, the ask would wait for the
        // clock to catch up: the wait starts over from now.
        if let Some(ask) = self.settings.capture_asks.get_mut(device.id)
            && ask.first_used > now
        {
            ask.first_used = now;
        }
    }

    /// Whether [`Self::show_capture_ask`] draws its note: not over a link
    /// that has a problem to tell, which comes first. A missed read is not
    /// one yet, and the note going and coming back with it would resize the
    /// reading the meter-only view fits, which keys its fit on this too.
    pub(super) fn capture_ask_shown(&self) -> bool {
        self.connection.capture_ask.is_some()
            && self.connection.last_error.is_none()
            && self.connection.late_readings.is_none()
    }

    /// Draw the ask for a capture of an experimental meter under the
    /// reading, until dismissed, which is for good: what a capture is for,
    /// the command that runs one with a button to copy it, and a link to
    /// the guide. A phone has no `dmm-cli`, so there the text says where to
    /// run it and the command is left out.
    ///
    /// Not drawn in the big-meter modes, as the connection help is not.
    pub(super) fn show_capture_ask(&mut self, ui: &mut Ui) {
        if !self.capture_ask_shown() {
            return;
        }
        let (Some(listing), Some(meter)) = (self.connection.capture_ask, &self.connection.meter)
        else {
            return;
        };
        let model = self.l10n.label(TextKind::Model, listing.display_name());
        let warning = self.l10n.help().stability_warning(&model, meter.stability);
        let no_cli = cfg!(target_os = "android");
        let body = if no_cli {
            tr!(
                self.l10n,
                "connection-capture-ask-body-computer",
                warning = warning
            )
        } else {
            tr!(self.l10n, "connection-capture-ask-body", warning = warning)
        };
        let mut close = None;
        let mut copied = false;
        ui.add_space(8.0);
        // The close button first, from the right, as in the late-readings
        // notice.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            let scroll = &ui.spacing().scroll;
            ui.add_space(scroll.bar_width + scroll.bar_outer_margin);
            close = Some(note_dismiss_button(ui, &self.l10n));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                let title = tr!(self.l10n, "connection-capture-ask-title");
                ui.add(egui::Label::new(RichText::new(title).strong()).wrap());
            });
        });
        ui.add(egui::Label::new(RichText::new(body).small()).wrap());
        ui.add_space(4.0);
        if !no_cli {
            // One program reads the meter at a time, and this one has it.
            let first = tr!(self.l10n, "connection-capture-ask-disconnect");
            ui.add(egui::Label::new(RichText::new(first).small()).wrap());
            let command = dmm_shared::help::capture_command(listing);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(&command)
                            .small()
                            .family(egui::FontFamily::Monospace),
                    )
                    .wrap()
                    .selectable(true),
                );
                copied = copy_button(ui, &self.l10n).clicked();
            });
            if copied {
                ui.ctx().copy_text(command);
            }
        }
        ui.hyperlink_to(
            RichText::new(tr!(self.l10n, "connection-capture-ask-link")).small(),
            CAPTURE_GUIDE_URL,
        )
        .on_hover_text(tr!(self.l10n, "connection-capture-ask-link.hover"));
        if close.is_some_and(|close| note_dismissed(ui, &close)) {
            if let Some(ask) = self.settings.capture_asks.get_mut(listing.device.id) {
                ask.dismissed = true;
            }
            self.connection.capture_ask = None;
        }
        if copied {
            self.toasts
                .push(Toast::info(tr!(self.l10n, "connection-late-copied")));
        }
    }

    /// Whether [`Self::show_late_readings`] draws its notice. The meter-only
    /// view keys its fit on this, the notice taking room from the reading.
    pub(super) fn late_readings_note_shown(&self) -> bool {
        self.connection.late_readings.is_some()
    }

    /// Whether [`Self::show_screen_only_note`] draws its line, for the
    /// meter-only view's fit as well.
    pub(super) fn screen_only_note_shown(&self) -> bool {
        self.last_measurement
            .as_ref()
            .is_some_and(|m| m.screen_only)
    }

    /// A muted line under a reading the meter shows on its own screen only,
    /// as a CMS's oscilloscope: the readout's dashes alone read as a fault.
    pub(super) fn show_screen_only_note(&self, ui: &mut Ui) {
        if !self.screen_only_note_shown() {
            return;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.l10n.help().screen_only_reading())
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    }

    /// Draw the whole notice under the reading: title, steps, and the
    /// support-level feedback link where there is one.
    ///
    /// The big-meter modes do not call this — see [`App::connection_notice`].
    pub(super) fn show_connection_help(&self, ui: &mut Ui) {
        if let Some(notice) = self.connection_notice() {
            self.show_notice_help(ui, &notice);
        }
    }

    /// [`Self::show_connection_help`] for a notice the caller built: the
    /// meter-only view, which keys its fit on the notice it draws.
    pub(super) fn show_notice_help(&self, ui: &mut Ui, notice: &ConnectionNotice) {
        let warn_color = self
            .settings
            .theme_colors(ui.visuals().dark_mode)
            .status_warning();

        // The two transient notices sit closer to the reading than an error
        // does, as they always have: they replace themselves within seconds.
        ui.add_space(match notice.kind {
            NoticeKind::Detecting | NoticeKind::Waiting | NoticeKind::Ended => 4.0,
            _ => 8.0,
        });
        ui.label(RichText::new(&notice.title).color(warn_color));
        let unsupported = notice.unsupported.as_ref();
        if let Some(found) = unsupported.filter(|found| found.leads) {
            self.show_unsupported(ui, found);
        }
        // One section per link, each under its own bold label, so the cable
        // steps and the Bluetooth steps are never read as one list.
        for section in &notice.sections {
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    self.l10n
                        .help()
                        .section_label(&section.link, &section.check),
                )
                .small()
                .strong(),
            );
            ui.label(
                RichText::new(
                    section
                        .steps
                        .iter()
                        .map(|step| format!("  {step}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        }
        if !notice.body.is_empty() {
            if !notice.sections.is_empty() {
                ui.add_space(4.0);
            }
            ui.label(
                RichText::new(&notice.body)
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        }
        if let Some((text, url)) = &notice.feedback_link {
            ui.hyperlink_to(RichText::new(text).small().color(warn_color), url)
                .on_hover_text(tr!(self.l10n, "connection-feedback.hover"));
        }
        if let Some(found) = unsupported.filter(|found| !found.leads) {
            self.show_unsupported(ui, found);
        }
    }

    /// Draw the unsupported instruments a failed Connect found on USB, as a
    /// section like the steps', with the link that reports one.
    fn show_unsupported(&self, ui: &mut Ui, found: &Unsupported) {
        let help = self.l10n.help();
        let weak = ui.visuals().weak_text_color();
        ui.add_space(4.0);
        ui.label(RichText::new(help.unsupported_heading()).small().strong());
        let line = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).small().color(weak));
        for instrument in &found.instruments {
            line(ui, &format!("  {instrument}"));
        }
        line(ui, &help.unsupported_question());
        let link = RichText::new(tr!(self.l10n, "connection-unsupported-report")).small();
        ui.hyperlink_to(link, found.report_url())
            .on_hover_text(tr!(self.l10n, "connection-unsupported-report.hover"));
        line(ui, &help.unsupported_help());
        if found.leads {
            ui.add_space(4.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::toast::ToastKind;
    use super::*;
    use crate::app::connection::ConnectedMeter;
    use crate::app::test_support::test_app;
    use crate::settings::Settings;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    /// An app whose settings name `family`, with `overridden` saying whether
    /// that came from `--device` rather than the file.
    ///
    /// Nothing here may reach [`Settings::save`] — it writes the real config
    /// file — so every app-level case below is one the save decision refuses.
    fn app(family: &str, overridden: bool) -> App {
        let mut settings = Settings::default();
        settings.shared.device_family = family.to_string();
        if overridden {
            settings.overrides.device_family = Some(String::new());
        }
        App::from_settings(settings, dmm_lib::Clock::real())
    }

    fn toast_text(app: &App) -> Option<&str> {
        app.toasts.latest().map(|t| t.message.as_str())
    }

    /// A reading says the link reads, so a frame that won't read after it is
    /// a noisy moment, not a wrong pick; a new link, first or again, starts
    /// over.
    #[test]
    fn a_reading_marks_the_link_as_read_until_the_next_link() {
        let mut app = app("ut61eplus", false);
        app.connection.state = ConnectionState::Connected;
        assert!(!app.connection.has_read);
        let reading = Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        app.deliver(DmmMessage::Measurement(reading));
        assert!(app.connection.has_read);
        app.connection.link_up();
        assert!(!app.connection.has_read);
    }

    /// A Brymen with the leads lifted in AutoV sends "Auto" under a mode of
    /// its own, which the graph leaves the plotted trace for: the lines of
    /// that trace stay as chosen for it, and a click is kept under its mode.
    #[test]
    fn a_word_in_another_mode_leaves_the_lines_of_the_one_plotted() {
        let mut app = linked("bm78xbt", Stability::Verified);
        app.capture.meter_id = Some("bm78xbt");
        let line = |label: &str, on| (label.to_owned(), on);
        let chosen = [line("AC", false), line("DC", true)];
        let meters = &mut app.settings.meters;
        meters.set_traces("bm78xbt", "V DC+AC", chosen);
        meters.set_traces("bm78xbt", "Auto V", [line("AC", true), line("DC", false)]);
        let frame = |mode: &'static str, value| {
            let mut m = Measurement::test_fixture(value, "V", StatusFlags::default());
            m.mode = mode.into();
            m.aux_values = ["AC", "DC"]
                .map(|label| dmm_lib::measurement::AuxValue {
                    label: label.into(),
                    value: MeasuredValue::Normal(1.0),
                    unit: "V".into(),
                    display_raw: None,
                    elapsed_secs: None,
                })
                .into();
            DmmMessage::Measurement(m)
        };
        app.deliver(frame("V DC+AC", MeasuredValue::Normal(1.0)));
        for _ in 0..5 {
            app.deliver(frame("Auto V", MeasuredValue::NoReading("Auto")));
            assert_eq!(app.graph.plotted_mode(), Some("V DC+AC"));
            assert!(!app.graph.line_drawn("AC"), "hidden in the mode plotted");
            assert!(app.graph.line_drawn("DC"));
        }
        app.graph.click_overlay_chip("DC".into());
        let choice = [line("AC", false), line("DC", false)].into();
        assert_eq!(
            app.graph.take_trace_choice(),
            Some(("V DC+AC".to_owned(), choice))
        );

        // Its own choice from its first reading on.
        app.deliver(frame("Auto V", MeasuredValue::Normal(1.0)));
        assert!(app.graph.line_drawn("AC") && !app.graph.line_drawn("DC"));
    }

    /// An app connected to the entry `id` at `stability`, nothing read yet.
    fn linked(id: &str, stability: Stability) -> App {
        let mut app = app(id, false);
        app.connection.state = ConnectionState::Connected;
        app.connection.meter = Some(ConnectedMeter {
            stability,
            ..ConnectedMeter::test_fixture(Some(id))
        });
        app
    }

    fn a_reading() -> DmmMessage {
        DmmMessage::Measurement(Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            StatusFlags::default(),
        ))
    }

    /// The record of a meter first read `days` ago.
    fn first_used(days: i64) -> CaptureAsk {
        CaptureAsk {
            first_used: jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * days),
            dismissed: false,
        }
    }

    /// An experimental meter's first reading is noted and nothing is asked;
    /// read again a few days on, its capture is asked for, at each link
    /// until dismissed.
    #[test]
    fn a_capture_is_asked_for_a_few_days_after_the_first_reading() {
        let mut app = linked("ut8803", Stability::Experimental);
        assert!(app.settings.capture_asks.is_empty(), "nothing read yet");
        app.deliver(a_reading());
        assert!(app.settings.capture_asks.contains_key("ut8803"));
        assert!(!app.capture_ask_shown(), "not on the first day");

        app.settings
            .capture_asks
            .insert("ut8803".to_string(), first_used(4));
        app.deliver(a_reading());
        assert!(
            !app.capture_ask_shown(),
            "decided at a link's first reading"
        );
        app.connection.link_up();
        assert!(!app.capture_ask_shown(), "not before the meter answers");
        app.deliver(a_reading());
        assert!(app.capture_ask_shown());
        let listing = app.connection.capture_ask.expect("asked");
        assert_eq!(listing.id(), "ut8803");

        // A record from a clock that ran ahead starts its wait over.
        app.settings
            .capture_asks
            .insert("ut8803".to_string(), first_used(-30));
        app.connection.link_up();
        app.deliver(a_reading());
        assert!(!app.capture_ask_shown());
        let noted = app.settings.capture_asks["ut8803"].first_used;
        assert!(noted <= jiff::Timestamp::now(), "{noted}");
        app.settings
            .capture_asks
            .insert("ut8803".to_string(), first_used(4));
        app.connection.link_up();
        app.deliver(a_reading());

        app.connection.link_lost();
        assert!(!app.capture_ask_shown(), "gone with the link");
        app.connection.link_up();
        app.deliver(a_reading());
        assert!(app.capture_ask_shown(), "and back with it");
    }

    /// A problem on the link comes first: the ask waits under an error and
    /// the late-readings notice, but stays through a missed read.
    #[test]
    fn the_capture_ask_waits_for_a_link_without_a_problem() {
        let mut app = linked("ut8803", Stability::Experimental);
        app.settings
            .capture_asks
            .insert("ut8803".to_string(), first_used(4));
        app.deliver(a_reading());
        assert!(app.capture_ask_shown());
        app.connection.waiting_timeouts = 1;
        assert!(app.capture_ask_shown(), "a missed read is no problem yet");
        app.connection.waiting_timeouts = 0;
        app.connection.last_error = Some(ConnectionIssue::Stopped);
        assert!(!app.capture_ask_shown());
        app.connection.last_error = None;
        app.connection.late_readings = Some(dmm_lib::transport::LateReadings::plain());
        assert!(!app.capture_ask_shown());
        app.connection.late_readings = None;
        assert!(app.capture_ask_shown());
    }

    /// Only an experimental meter on the bench is noted and asked about:
    /// not a verified or partly verified one, the mock, a replay, or a
    /// meter that names another model than the entry opened.
    #[test]
    fn only_an_experimental_meter_on_the_bench_is_asked_about() {
        let untouched = |mut app: App, why: &str| {
            let id = app.connection.detected().expect("an entry").id;
            app.deliver(a_reading());
            assert!(app.settings.capture_asks.is_empty(), "{why}: noted");
            // Nor asked where a record is already there.
            app.settings
                .capture_asks
                .insert(id.to_string(), first_used(4));
            app.connection.link_up();
            app.deliver(a_reading());
            assert!(!app.capture_ask_shown(), "{why}: asked");
        };
        untouched(linked("ut61eplus", Stability::Verified), "verified");
        untouched(
            linked("ut181a", Stability::PartlyVerified),
            "partly verified",
        );
        untouched(linked("mock", Stability::Experimental), "the mock");

        let mut named = linked("ut8803", Stability::Experimental);
        named
            .connection
            .meter
            .as_mut()
            .expect("a meter")
            .named_other = registry::find_device("ut8802");
        untouched(named, "names another model");

        let mut replay = linked("ut8803", Stability::Experimental);
        replay.source.replay = Some(crate::ReplaySource::fixture());
        untouched(replay, "a replay");

        // `--replay-capture-ask` counts a replay's meter as one on the bench.
        let mut counted = linked("ut8803", Stability::Experimental);
        counted.source.replay = Some(crate::ReplaySource {
            asks_capture: true,
            ..crate::ReplaySource::fixture()
        });
        counted.deliver(a_reading());
        assert!(counted.settings.capture_asks.contains_key("ut8803"));
        counted
            .settings
            .capture_asks
            .insert("ut8803".to_string(), first_used(4));
        counted.connection.link_up();
        counted.deliver(a_reading());
        assert!(counted.capture_ask_shown());
    }

    /// A link nothing can reopen ends the session with its reason on screen,
    /// and the recording with it: the next Connect could open the other
    /// meter's cable. What was recorded stays.
    #[test]
    fn several_cables_end_the_session_and_the_recording() {
        let mut app = app("ut61eplus", false);
        app.capture.recording.toggle(app.clock.now());
        app.connection.state = ConnectionState::Connected;
        let reading = Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        app.deliver(DmmMessage::Measurement(reading));
        assert_eq!(app.capture.recording.export_samples().len(), 1);
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection.state, ConnectionState::Reconnecting);
        let several = dmm_shared::reopen::SeveralCables { count: 2 };
        app.deliver(DmmMessage::SeveralCables(several));
        assert_eq!(app.connection.state, ConnectionState::Disconnected);
        assert!(matches!(
            app.connection.last_error,
            Some(ConnectionIssue::SeveralCables(s)) if s == several
        ));
        assert!(!app.capture.recording.is_active());
        assert_eq!(app.capture.recording.export_samples().len(), 1);
        assert!(!app.toasts.is_empty(), "the recording stopping is said");
        let notice = app.connection_notice().expect("the reason is on screen");
        assert_eq!(notice.kind, NoticeKind::SeveralCables);
        assert!(notice.body.starts_with("2 USB cables"), "{}", notice.body);
        assert!(notice.body.ends_with("then Connect."), "{}", notice.body);
    }

    /// A link that stayed down past the limit ends the session: a toast says
    /// why the retries stopped, and the notice what the last one found.
    #[test]
    fn giving_up_on_a_lost_link_ends_the_session() {
        let mut app = app("ut61eplus", false);
        app.connection.state = ConnectionState::Connected;
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection.state, ConnectionState::Reconnecting);
        app.deliver(DmmMessage::GaveUp(Some(dmm_lib::error::Error::Timeout)));
        assert_eq!(app.connection.state, ConnectionState::Disconnected);
        assert!(matches!(
            app.connection.last_error,
            Some(ConnectionIssue::Lib {
                error: dmm_lib::error::Error::Timeout,
                ..
            })
        ));
        let toast = app.toasts.take_latest().expect("a toast");
        assert_eq!(toast.kind, ToastKind::Error);
        assert!(
            toast.message.starts_with("Stopped reconnecting"),
            "{}",
            toast.message
        );
        // A last attempt that waited for its own cable has no error: the
        // notice says why the retries stopped instead.
        app.connection.state = ConnectionState::Connected;
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        app.deliver(DmmMessage::GaveUp(None));
        let notice = app.connection_notice().expect("the reason is on screen");
        assert_eq!(notice.kind, NoticeKind::GaveUp);
        assert!(
            notice.body.starts_with("Stopped reconnecting"),
            "{}",
            notice.body
        );
    }

    /// What the first open found beside it is said once connected, as a
    /// caution, in either form: the pick was arbitrary, and how to make another.
    #[test]
    fn other_cables_at_the_first_open_are_a_caution() {
        let several = dmm_shared::reopen::SeveralCables { count: 2 };
        let mut app = app("ut61eplus", false);
        for reconnects in [false, true] {
            app.deliver(DmmMessage::CablesAtOpen {
                several,
                reconnects,
            });
            let toast = app.toasts.take_latest().expect("a toast");
            assert_eq!(toast.kind, ToastKind::Caution);
            let text = toast.message;
            assert!(text.starts_with("2 USB cables"), "{text}");
            assert!(text.contains("took the first it found"), "{text}");
            assert!(text.contains("--adapter"), "{text}");
            assert_eq!(text.contains("can't be told apart"), !reconnects, "{text}");
            assert_eq!(text.contains("a cable's path"), !reconnects, "{text}");
        }
    }

    /// A caution is a card of its own, beside the news and the failure
    /// already up.
    #[test]
    fn a_caution_stacks_on_news_and_on_a_failure() {
        let several = dmm_shared::reopen::SeveralCables { count: 2 };
        let mut app = app("ut61eplus", false);
        app.toasts.push(Toast::info("Detected the UT61E+"));
        app.toasts
            .push(Toast::error("the meter reports another model"));
        app.deliver(DmmMessage::CablesAtOpen {
            several,
            reconnects: true,
        });
        let said = app.toasts.messages();
        assert_eq!(
            said[..2],
            ["Detected the UT61E+", "the meter reports another model"]
        );
        assert!(said[2].starts_with("2 USB cables"), "{said:?}");
        let toast = app.toasts.latest().expect("a toast");
        assert_eq!(toast.kind, ToastKind::Caution);
    }

    /// With no recording running, nothing has to stop and no toast says so.
    #[test]
    fn several_cables_with_no_recording_only_show_the_notice() {
        let mut app = app("ut61eplus", false);
        let several = dmm_shared::reopen::SeveralCables { count: 3 };
        app.deliver(DmmMessage::SeveralCables(several));
        assert!(app.toasts.is_empty());
        assert!(!app.capture.recording.is_active());
        let notice = app.connection_notice().expect("the reason is on screen");
        assert!(notice.body.starts_with("3 USB cables"), "{}", notice.body);
    }

    /// The notice for readings arriving in pairs stays until the link goes:
    /// its command names that link, and a new link says so again itself.
    #[test]
    fn the_late_readings_notice_lasts_as_long_as_its_link() {
        let notice = || dmm_lib::transport::LateReadings {
            command: Some("sudo hcitool lecup --handle 2048".to_string()),
            ..dmm_lib::transport::LateReadings::plain()
        };
        let mut app = app("ut61eplus", false);
        app.deliver(DmmMessage::LateReadings(notice()));
        assert_eq!(app.connection.late_readings, Some(notice()));
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection.late_readings, None, "the link went");

        app.deliver(DmmMessage::LateReadings(notice()));
        app.disconnect();
        assert_eq!(app.connection.late_readings, None, "disconnected");
    }

    /// A lost link stops the waiting notice it was counting towards: the top
    /// bar says Reconnecting, and a count frozen beside it said the meter
    /// was being waited for. The link coming back starts the count afresh.
    #[test]
    fn a_lost_link_ends_the_wait_for_the_meter() {
        let mut app = app("ut61eplus", false);
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        app.deliver(DmmMessage::WaitingForMeter(2));
        assert_eq!(
            app.connection_notice().map(|n| n.kind),
            Some(NoticeKind::Waiting)
        );
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection_notice().map(|n| n.kind), None);

        // Nor does the notice the old link raised.
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        app.deliver(DmmMessage::WaitingForMeter(
            dmm_lib::stream::NO_RESPONSE_TIMEOUTS,
        ));
        assert_eq!(
            app.connection_notice().map(|n| n.kind),
            Some(NoticeKind::NoResponse)
        );
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        assert_eq!(app.connection_notice().map(|n| n.kind), None);

        app.connection.waiting_timeouts = 2;
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        assert_eq!(app.connection.waiting_timeouts, 0);
    }

    /// While the link is being retried the readouts take no pick: one would
    /// wait for the meter and reach whatever answered, with its dial wherever
    /// it was by then. They stay drawn where they were, as labels.
    #[test]
    fn the_readouts_take_no_pick_while_reconnecting() {
        let mut app = app("ut61eplus", false);
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        let choice = |id, label: &'static str, current| dmm_lib::protocol::Choice {
            id,
            label: label.into(),
            current,
        };
        app.deliver(DmmMessage::Choices(
            dmm_lib::protocol::Setting::Range,
            vec![choice(0, "Auto", true), choice(1, "22V", false)],
        ));
        assert!(!app.readouts().plain);

        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        let readouts = app.readouts();
        assert!(readouts.plain, "no pick while reconnecting");
        assert_eq!(readouts.range.len(), 2, "the readout keeps its place");

        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        let readouts = app.readouts();
        assert!(!readouts.plain);
        assert!(readouts.range.is_empty(), "listed again by the new link");
    }

    /// A device or mock mode picked in Settings reconnects the session, and a
    /// pause holds across it: the new thread reads nothing until Resume. A
    /// Connect of the user's own starts reading again.
    #[test]
    fn a_settings_reconnect_keeps_the_pause() {
        let mut app = app("mock", false);
        let ctx = crate::app::styled_context();
        app.connect(&ctx);
        app.set_paused(true);
        app.reconnect_keeping_pause(&ctx);
        assert!(app.connection.paused);
        std::thread::sleep(Duration::from_millis(400));
        let worker = app.connection.worker.as_ref().expect("a thread");
        assert!(
            !worker
                .rx
                .try_iter()
                .any(|m| matches!(m, DmmMessage::Measurement(_))),
            "the new thread read the meter"
        );
        app.connect(&ctx);
        assert!(!app.connection.paused);
        app.disconnect_and_wait();
    }

    /// A Sample interval picked while connected goes to the running session
    /// at once, with no reconnect.
    #[test]
    fn a_new_sample_interval_reaches_the_session() {
        let mut app = app("ut61eplus", false);
        let (tx, rx) = mpsc::channel();
        app.connection.worker = Some(Worker {
            ctrl_tx: tx,
            ..Worker::reading(mpsc::channel().1)
        });
        app.settings.sample_interval_ms = 1000;
        app.apply_sample_interval();
        assert!(matches!(
            rx.try_recv(),
            Ok(connection::ThreadControl::SetInterval(1000))
        ));
    }

    /// A replay that played to its end says so, and keeps its last reading;
    /// a Disconnect clears it for the next Connect.
    #[test]
    fn a_replay_that_ended_says_so() {
        let mut app = app("ut61eplus", false);
        app.source.replay = Some(crate::ReplaySource::fixture());
        let reading = Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        app.last_measurement = Some(reading);
        app.deliver(DmmMessage::Ended);
        let n = app.connection_notice().expect("a notice");
        assert_eq!(n.kind, NoticeKind::Ended);
        assert_eq!(n.title, "The recording has ended");
        assert!(app.last_measurement.is_some(), "the last reading stays");
        app.disconnect();
        assert!(app.connection_notice().is_none());
    }

    /// A gap in a recording plays back as timeouts, and they are not a quiet
    /// meter: nothing is on the cable to select and no USB mode to switch on.
    /// The gap says what it is, and the help stays away.
    #[test]
    fn a_replay_gap_is_not_a_quiet_meter() {
        let mut app = app("ut61eplus", false);
        app.source.replay = Some(crate::ReplaySource::fixture());
        app.deliver(DmmMessage::WaitingForMeter(
            dmm_lib::stream::NO_RESPONSE_TIMEOUTS,
        ));

        assert!(app.connection.last_error.is_none(), "no failure on record");
        let n = app.connection_notice().expect("the gap is still reported");
        assert_eq!(n.title, "No frames in the recording here");
        assert!(n.body.is_empty(), "got {:?}", n.body);
    }

    /// And a meter that really did go quiet still gets the steps it always
    /// did.
    #[test]
    fn a_quiet_meter_still_gets_the_no_response_help() {
        let mut app = app("ut61eplus", false);
        app.deliver(DmmMessage::WaitingForMeter(
            dmm_lib::stream::NO_RESPONSE_TIMEOUTS,
        ));

        let n = app.connection_notice().expect("a quiet meter is a failure");
        assert_eq!(n.kind, NoticeKind::NoResponse);
        assert!(
            n.body.contains("enable data transmission"),
            "got {:?}",
            n.body
        );
    }

    /// A retried Connect drops the last failure, so the new attempt's own
    /// progress shows rather than the old help, which made the click look
    /// inert.
    #[test]
    fn a_retried_connect_drops_the_last_failure() {
        // The mock: Auto-detect would probe the machine's USB and Bluetooth
        // from a thread that outlives the test.
        let mut app = app("mock", false);
        app.connection.last_error = Some(ConnectionIssue::of(
            dmm_lib::error::Error::NoTransportFound {
                cables: Vec::new(),
                bluetooth_searched: true,
            },
        ));
        app.connect(&crate::app::styled_context());
        assert!(app.connection.last_error.is_none());
        assert!(
            app.connection_notice()
                .is_none_or(|n| n.kind != NoticeKind::NoMeterFound),
            "the old failure is gone"
        );
        app.disconnect();
    }

    /// A Connect is Connecting until the meter answers, then Connected.
    #[test]
    fn a_connect_is_connecting_until_the_meter_answers() {
        let mut app = app("mock", false);
        app.connect(&crate::app::styled_context());
        assert_eq!(app.connection.state, ConnectionState::Connecting);
        app.deliver(connected("mock", Stability::Verified, 0));
        assert_eq!(app.connection.state, ConnectionState::Connected);
        app.disconnect();
    }

    /// An open that fails drops back to Disconnected and lets its thread go,
    /// so Connect comes back with the failure on screen.
    #[test]
    fn a_failed_open_leaves_connecting() {
        let mut app = app("ut61eplus", false);
        app.connection.state = ConnectionState::Connecting;
        app.deliver(DmmMessage::Failed(
            dmm_lib::error::Error::Timeout,
            Vec::new(),
        ));
        assert_eq!(app.connection.state, ConnectionState::Disconnected);
        assert!(app.connection.worker.is_none(), "the thread is let go");
        assert!(app.connection.last_error.is_some());
    }

    /// A panicked thread ends the session in the drain that hears of it,
    /// whether or not its channel has hung up yet: nothing will read the
    /// meter again, and Connected over it would say otherwise.
    #[test]
    fn a_panic_ends_a_connected_session_at_once() {
        let mut app = connected_app();
        app.deliver(DmmMessage::Internal("index out of bounds".into()));
        assert_eq!(app.connection.state, ConnectionState::Disconnected);
        assert!(app.connection.worker.is_none(), "the thread is let go");
        let notice = app.connection_notice().expect("a notice");
        assert!(
            notice
                .body
                .starts_with("Internal error: index out of bounds"),
            "{}",
            notice.body
        );
    }

    /// A frame that can't be read is said, and the session reads on.
    #[test]
    fn a_bad_frame_keeps_the_session() {
        let mut app = connected_app();
        app.deliver(DmmMessage::BadFrame(
            dmm_lib::error::Error::ChecksumMismatch {
                expected: 0x01a3,
                actual: 0x0003,
            },
        ));
        assert_eq!(app.connection.state, ConnectionState::Connected);
        assert!(app.connection.worker.is_some());
        assert!(app.connection.last_error.is_some());
    }

    /// Session zero is the Connect, not the launch: playback measures every
    /// frame's offset from the origin, so pinning it while the arguments were
    /// parsed dropped whatever fell due while the window was starting.
    #[test]
    fn a_replay_pins_session_zero_at_the_first_connect() {
        let mut app = test_app();
        app.source.replay = Some(crate::ReplaySource::fixture());
        let recorded = app.source.replay.as_ref().expect("the recording").recorded;
        assert!(
            app.clock.wall_origin().is_none(),
            "nothing pinned at launch"
        );

        // Whatever the window and the GPU spent starting is behind us.
        let connected_at = Instant::now();
        app.connect(&crate::app::styled_context());
        let (origin, at) = app.clock.wall_origin().expect("the Connect pins it");
        assert_eq!(at, recorded);
        assert!(
            origin >= connected_at,
            "the recording starts at the Connect"
        );
        // The wall time of a moment with no reading, a marker's, maps from it too.
        assert_eq!(app.clock.wall_time_for(origin), recorded);

        // A Disconnect/Connect keeps the origin, so the recording resumes
        // where the session has got to rather than starting again.
        app.disconnect();
        app.connect(&crate::app::styled_context());
        assert_eq!(app.clock.wall_origin().expect("still pinned").0, origin);
        app.disconnect();
    }

    /// A recording whose link handed readings over in pairs at one instant
    /// is judged by the pairs' spacing, as an import of it is: judged by the
    /// zero within a pair it broke at every point.
    #[test]
    fn a_replay_in_pairs_is_judged_by_the_pairs() {
        let mut app = test_app();
        let mut source = crate::ReplaySource::fixture();
        let mut text =
            "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n".to_string();
        for ms in [0, 0, 3000, 3000, 6000, 6000] {
            text.push_str(&format!("{ms} 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n"));
        }
        source.replay = Arc::new(dmm_lib::replay::Replay::parse(&text).expect("a recording"));
        app.source.replay = Some(source);
        assert_eq!(app.gap_interval_ms(200), 3000);
    }

    /// A recording plays its pauses back as timeouts, and they break neither
    /// the integral nor the graph: its spacing judges its gaps. A meter's
    /// timeouts break both.
    #[test]
    fn a_replays_pause_is_judged_by_its_spacing() {
        let after_a_pause = |replaying: bool| {
            let mut app = test_app();
            if replaying {
                let mut source = crate::ReplaySource::fixture();
                let mut text =
                    "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n"
                        .to_string();
                for ms in [0, 10_000, 20_000] {
                    text.push_str(&format!("{ms} 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n"));
                }
                source.replay = Arc::new(dmm_lib::replay::Replay::parse(&text).expect("parses"));
                app.source.replay = Some(source);
            }
            // 10 s is under the threshold either way (50 s): only the
            // timeouts can break it.
            app.settings.sample_interval_ms = 10_000;
            app.apply_sample_interval();
            let t0 = std::time::Instant::now();
            let reading = |s| {
                let mut m = Measurement::test_fixture(
                    MeasuredValue::Normal(1.0),
                    "V",
                    dmm_lib::flags::StatusFlags::default(),
                );
                m.timestamp = t0 + Duration::from_secs(s);
                DmmMessage::Measurement(m)
            };
            app.deliver(reading(0));
            // A second a timeout, past the no-response threshold.
            for count in 1..=9 {
                app.deliver(DmmMessage::WaitingForMeter(count));
            }
            app.deliver(reading(10));
            (
                app.capture.session.integral_display().map(|(v, _)| v),
                app.graph.visible_gaps().len(),
            )
        };
        assert_eq!(after_a_pause(true), (Some(10.0), 0));
        assert_eq!(after_a_pause(false), (Some(0.0), 1));
    }

    /// A meter quiet for [`dmm_lib::stream::NO_RESPONSE_TIMEOUTS`] timeouts
    /// in a row is a gap in the graph; one fewer is not.
    #[test]
    fn a_gap_starts_at_the_no_response_threshold() {
        let gaps_after = |timeouts: u32| {
            let mut app = test_app();
            // 10 s is under the gap threshold (50 s): only the timeouts can
            // break the line.
            app.settings.sample_interval_ms = 10_000;
            app.apply_sample_interval();
            let t0 = std::time::Instant::now();
            let reading = |s| {
                let mut m = Measurement::test_fixture(
                    MeasuredValue::Normal(1.0),
                    "V",
                    dmm_lib::flags::StatusFlags::default(),
                );
                m.timestamp = t0 + Duration::from_secs(s);
                DmmMessage::Measurement(m)
            };
            app.deliver(reading(0));
            for count in 1..=timeouts {
                app.deliver(DmmMessage::WaitingForMeter(count));
            }
            app.deliver(reading(10));
            app.graph.visible_gaps().len()
        };
        let threshold = dmm_lib::stream::NO_RESPONSE_TIMEOUTS;
        assert_eq!(gaps_after(threshold - 1), 0);
        assert_eq!(gaps_after(threshold), 1);
    }

    /// A recording's pause past its gap threshold is a gap: an over-range
    /// band stops where the recording did rather than claiming the pause. A
    /// shorter pause stays part of the band.
    #[test]
    fn a_replays_long_pause_ends_an_over_range_band() {
        let gaps_after_a_pause = |pause_secs: u64| {
            let clock = dmm_lib::Clock::manual();
            let mut app = App::from_settings(Default::default(), clock.clone());
            let mut source = crate::ReplaySource::fixture();
            let mut text =
                "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n"
                    .to_string();
            for ms in [0, 10_000, 20_000] {
                text.push_str(&format!("{ms} 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n"));
            }
            source.replay = Arc::new(dmm_lib::replay::Replay::parse(&text).expect("parses"));
            app.source.replay = Some(source);
            // A 50 s gap threshold, from the recording's 10 s spacing.
            app.apply_sample_interval();
            let t0 = clock.now();
            let reading = |s, value| {
                let mut m =
                    Measurement::test_fixture(value, "V", dmm_lib::flags::StatusFlags::default());
                m.timestamp = t0 + Duration::from_secs(s);
                DmmMessage::Measurement(m)
            };
            app.deliver(reading(0, MeasuredValue::Normal(1.0)));
            app.deliver(reading(10, MeasuredValue::Overload));
            for count in 1..=pause_secs as u32 {
                clock.advance(Duration::from_secs(1));
                app.deliver(DmmMessage::WaitingForMeter(count));
            }
            app.deliver(reading(10 + pause_secs, MeasuredValue::Normal(1.0)));
            app.graph
                .visible_gaps()
                .into_iter()
                .map(|(_, _, kind)| kind)
                .collect::<Vec<_>>()
        };
        use crate::graph::GapKind;
        assert_eq!(gaps_after_a_pause(30), [GapKind::Overload]);
        assert_eq!(gaps_after_a_pause(80), [GapKind::Overload, GapKind::NoData]);
    }

    /// A replay's markers go back on their readings as playback reaches
    /// them, under their own numbers: each on the first reading played at or
    /// after its offset, one per reading, so a marker whose frame never plays
    /// lands on the next one. The first Connect queues them; a later one
    /// resumes the playback and queues nothing again.
    #[test]
    fn a_replays_markers_go_on_their_readings() {
        let mut app = test_app();
        let mut source = crate::ReplaySource::fixture();
        source.replay = Arc::new(
            dmm_lib::replay::Replay::parse(
                "# dmm-replay 1\n\
                 # device: ut61eplus\n\
                 # recorded: 2026-09-02T10:00:00Z\n\
                 0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n\
                 # marker: 0 3 probes on\n\
                 # marker: 150 5 skipped\n\
                 # marker: 200 6 \n",
            )
            .expect("a well-formed recording"),
        );
        app.source.replay = Some(source);
        let ctx = crate::app::styled_context();
        app.connect(&ctx);
        app.disconnect();
        assert_eq!(app.source.replay_markers.len(), 3);

        let (start, _) = app.clock.wall_origin().expect("the Connect pins it");
        let play = |app: &mut App, ms| {
            let mut m = Measurement::test_fixture(
                MeasuredValue::Normal(1.0),
                "V",
                dmm_lib::flags::StatusFlags::default(),
            );
            m.timestamp = start + Duration::from_millis(ms);
            app.deliver(DmmMessage::Measurement(m));
        };
        for ms in [0, 100, 250, 300] {
            play(&mut app, ms);
        }
        let placed: Vec<(u128, u32, &str)> = app
            .markers
            .iter()
            .map(|m| {
                (
                    m.at.duration_since(start).as_millis(),
                    m.number,
                    m.note.as_str(),
                )
            })
            .collect();
        assert_eq!(
            placed,
            [(0, 3, "probes on"), (250, 5, "skipped"), (300, 6, "")]
        );

        app.connect(&ctx);
        app.disconnect();
        assert!(
            app.source.replay_markers.is_empty(),
            "queued once per session"
        );
        // A marker placed by hand numbers on past the file's.
        play(&mut app, 400);
        app.add_marker(false);
        assert_eq!(app.markers.iter().last().map(|m| m.number), Some(7));
    }

    /// A Connect that resumes a playback drops the markers the playback has
    /// passed, rather than piling them onto its next readings; after an
    /// import cleared the session, the next Connect queues the recording's
    /// markers and view again, less the ones passed.
    #[test]
    fn a_resumed_replay_drops_the_markers_it_passed() {
        let mut app = App::from_settings(Settings::default(), dmm_lib::Clock::manual());
        let mut source = crate::ReplaySource::fixture();
        source.replay = Arc::new(
            dmm_lib::replay::Replay::parse(
                "# dmm-replay 1\n\
                 # device: ut61eplus\n\
                 # recorded: 2026-09-02T10:00:00Z\n\
                 # view: {\"mean\":true}\n\
                 0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n\
                 # marker: 1000 1 early\n\
                 # marker: 90000 2 passed\n\
                 # marker: 120000 3 ahead\n",
            )
            .expect("a well-formed recording"),
        );
        app.source.replay = Some(source);
        let ctx = crate::app::styled_context();
        app.connect(&ctx);
        app.disconnect();
        assert_eq!(app.source.replay_markers.len(), 3);

        app.clock.sleep(Duration::from_secs(100));
        app.connect(&ctx);
        app.disconnect();
        let left: Vec<u32> = app.source.replay_markers.iter().map(|m| m.number).collect();
        assert_eq!(left, [3], "the playback resumed past the first two");

        app.reset_session_for_import();
        assert!(app.source.replay_markers.is_empty() && app.source.replay_view.is_none());
        app.connect(&ctx);
        app.disconnect();
        let left: Vec<u32> = app.source.replay_markers.iter().map(|m| m.number).collect();
        assert_eq!(left, [3], "queued again, less the ones passed");
        assert!(app.source.replay_view.is_some(), "the view is queued again");
    }

    /// Quitting waits for the acquisition thread to close its transport:
    /// the process exits as soon as `on_exit` returns.
    #[test]
    fn quitting_waits_for_the_meter_to_be_let_go() {
        let mut app = app("ut61eplus", false);
        let (msg_tx, msg_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let released = Arc::new(AtomicBool::new(false));
        app.connection.worker = Some(Worker {
            stop_flag: Arc::clone(&stop),
            ..Worker::reading(msg_rx)
        });
        let worker = {
            let (stop, released) = (Arc::clone(&stop), Arc::clone(&released));
            // Readings until the stop request, then a transport slow to
            // close, as a Bluetooth one is, before the channel hangs up.
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _ = msg_tx.send(DmmMessage::WaitingForMeter(1));
                    std::thread::sleep(Duration::from_millis(10));
                }
                std::thread::sleep(Duration::from_millis(50));
                released.store(true, Ordering::Relaxed);
                drop(msg_tx);
            })
        };
        let quit = Instant::now();
        eframe::App::on_exit(&mut app, None);
        assert!(released.load(Ordering::Relaxed), "the meter was let go");
        assert!(quit.elapsed() < exit_wait(None), "not left to time out");
        worker.join().expect("the worker ends");
    }

    /// The meter's own read wait decides how long quitting allows, though
    /// disconnecting forgets the meter first.
    #[test]
    fn quitting_allows_for_the_meters_own_read() {
        let waits = |id: &str| {
            let entry = dmm_lib::protocol::registry::find_device(id).expect("registry");
            let dmm = dmm_lib::Dmm::new(
                dmm_lib::transport::mock::MockTransport::new(vec![]),
                (entry.new_protocol)(),
            )
            .expect("opens");
            let mut app = app(id, false);
            app.connection.worker = Some(Worker::reading(mpsc::channel().1));
            app.connection.meter = Some(ConnectedMeter {
                read_wait: dmm.read_wait(),
                ..ConnectedMeter::test_fixture(Some(id))
            });
            app.disconnect();
            app.disconnect();
            exit_wait(app.connection.stopping_read_wait)
        };
        assert_eq!(waits("ut8803"), Duration::from_secs(4));
        // A press's ack, then the read.
        assert_eq!(waits("ut61eplus"), Duration::from_secs(5));
        assert_eq!(waits("bm86x"), Duration::from_secs(6));
        assert_eq!(waits("bm78xbt"), Duration::from_secs(6));
        assert_eq!(exit_wait(None), Duration::from_secs(4), "none identified");
    }

    /// A meter identified just before the app quits is still given its own
    /// wait, though its `Connected` was never taken off the channel.
    #[test]
    fn quitting_reads_the_wait_from_an_unread_connected() {
        let mut app = app("bm78xbt", false);
        let (msg_tx, msg_rx) = mpsc::channel::<DmmMessage>();
        app.connection.stopping = Some(msg_rx);
        app.connection.stopping_read_wait = Some(Duration::ZERO);
        let first_wait = exit_wait(Some(Duration::ZERO));
        let released = Arc::new(AtomicBool::new(false));
        let worker = {
            let released = Arc::clone(&released);
            std::thread::spawn(move || {
                let _ = msg_tx.send(DmmMessage::Connected(ConnectedMeter {
                    read_wait: Duration::from_secs(4),
                    ..ConnectedMeter::test_fixture(Some("bm78xbt"))
                }));
                // Past what was allowed before the meter was known.
                std::thread::sleep(first_wait + Duration::from_millis(500));
                released.store(true, Ordering::Relaxed);
                drop(msg_tx);
            })
        };
        eframe::App::on_exit(&mut app, None);
        assert!(released.load(Ordering::Relaxed), "the meter was let go");
        worker.join().expect("the worker ends");
    }

    /// A thread stopped by Disconnect but still letting go of the meter is
    /// waited for on quit too, though nothing is connected any more.
    #[test]
    fn quitting_waits_for_a_thread_stopped_earlier() {
        let mut app = app("ut61eplus", false);
        let (msg_tx, msg_rx) = mpsc::channel::<DmmMessage>();
        let released = Arc::new(AtomicBool::new(false));
        app.connection.worker = Some(Worker::reading(msg_rx));
        app.disconnect();
        let worker = {
            let released = Arc::clone(&released);
            // An open that only returns after the Disconnect, then a link
            // slow to close.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                released.store(true, Ordering::Relaxed);
                drop(msg_tx);
            })
        };
        eframe::App::on_exit(&mut app, None);
        assert!(released.load(Ordering::Relaxed), "the meter was let go");
        worker.join().expect("the worker ends");
    }

    /// Quitting while an open is in flight calls the open off instead of
    /// waiting it out: the opener gets the thread's stop flag, and returns
    /// once it rises, as the library's Bluetooth open does.
    #[test]
    fn quitting_mid_open_calls_the_open_off() {
        type Opened = dmm_lib::error::Result<(
            dmm_lib::Dmm<Box<dyn dmm_lib::transport::Transport>>,
            Option<dmm_lib::detect::Detected>,
        )>;
        let mut app = app("ut61eplus", false);
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let stop_flag = Arc::new(AtomicBool::new(false));
        app.connection.worker = Some(Worker {
            rx: msg_rx,
            ctrl_tx,
            stop_flag: Arc::clone(&stop_flag),
            cmd_tx,
            wake: Arc::default(),
            frame_asked: Arc::default(),
        });
        let (opening_tx, opening_rx) = mpsc::channel();
        let stop = Arc::clone(&stop_flag);
        let open_fn = move |_: Option<&ReopenPin>| -> Opened {
            let _ = opening_tx.send(());
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(dmm_lib::error::Error::Cancelled)
        };
        spawn_acquisition(
            open_fn,
            ThreadContext {
                msg_tx,
                ctrl_rx,
                cmd_rx,
                ctx: crate::app::styled_context(),
                selected: None,
                query_name: false,
                sample_interval_ms: 10,
                simulated: false,
                reconnect_interval: RECONNECT_INTERVAL,
                reconnect_limit: RECONNECT_LIMIT,
                stop_flag,
                wake: Arc::default(),
                frame_asked: Arc::default(),
                reopen: None,
                after: None,
            },
        );
        opening_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the open starts");
        let quit = Instant::now();
        eframe::App::on_exit(&mut app, None);
        assert!(
            quit.elapsed() < Duration::from_secs(1),
            "waited {:?} for an open called off",
            quit.elapsed()
        );
    }

    /// The mock's own acquisition thread ends on quit, well before the bound.
    #[test]
    fn quitting_stops_the_mock() {
        let mut app = app("mock", false);
        app.connect(&crate::app::styled_context());
        let quit = Instant::now();
        eframe::App::on_exit(&mut app, None);
        assert!(app.connection.worker.is_none());
        assert!(quit.elapsed() < exit_wait(None), "the thread ended");
    }

    /// With nothing connected there is nothing to wait for.
    #[test]
    fn quitting_unconnected_returns_at_once() {
        let mut app = app("ut61eplus", false);
        let quit = Instant::now();
        eframe::App::on_exit(&mut app, None);
        assert!(quit.elapsed() < Duration::from_millis(100));
    }

    /// A replay's saved view waits until the playback reaches the furthest
    /// moment it shows, then goes in once.
    #[test]
    fn a_replays_view_waits_for_its_readings() {
        let mut app = test_app();
        let mut source = crate::ReplaySource::fixture();
        source.replay = Arc::new(
            dmm_lib::replay::Replay::parse(
                "# dmm-replay 1\n\
                 # device: ut61eplus\n\
                 # recorded: 2026-09-02T10:00:00Z\n\
                 # view: {\"mean\":true,\"cursors\":{\"a\":0.1}}\n\
                 0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n",
            )
            .expect("a well-formed recording"),
        );
        app.source.replay = Some(source);
        let ctx = crate::app::styled_context();
        app.connect(&ctx);
        app.disconnect();
        let (start, _) = app.clock.wall_origin().expect("the Connect pins it");
        let play = |app: &mut App, ms| {
            let mut m = Measurement::test_fixture(
                MeasuredValue::Normal(1.0),
                "V",
                dmm_lib::flags::StatusFlags::default(),
            );
            m.timestamp = start + Duration::from_millis(ms);
            app.deliver(DmmMessage::Measurement(m));
        };
        play(&mut app, 0);
        assert!(!app.graph.show_mean, "the cursor's reading has not played");
        play(&mut app, 100);
        assert!(app.graph.show_mean);
        assert!(app.graph.cursors.active);
        assert!(app.source.replay_view.is_none(), "applied once");
    }

    /// A word shown first (the leads lifted) plots no trace, so the view's
    /// range waits for the first reading that does: it goes back only on
    /// the trace it was set on.
    #[test]
    fn a_replays_view_waits_for_a_plotted_reading() {
        let mut app = test_app();
        let mut source = crate::ReplaySource::fixture();
        source.replay = Arc::new(
            dmm_lib::replay::Replay::parse(
                "# dmm-replay 1\n\
                 # device: ut61eplus\n\
                 # recorded: 2026-09-02T10:00:00Z\n\
                 # view: {\"y\":{\"min\":0.5,\"max\":1.5},\"mode\":\"DC V\",\"unit\":\"V\"}\n\
                 0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n",
            )
            .expect("a well-formed recording"),
        );
        app.source.replay = Some(source);
        let ctx = crate::app::styled_context();
        app.connect(&ctx);
        app.disconnect();
        let (start, _) = app.clock.wall_origin().expect("the Connect pins it");
        let play = |app: &mut App, ms, value| {
            let mut m =
                Measurement::test_fixture(value, "V", dmm_lib::flags::StatusFlags::default());
            m.mode = "DC V".into();
            m.timestamp = start + Duration::from_millis(ms);
            app.deliver(DmmMessage::Measurement(m));
        };
        play(&mut app, 0, MeasuredValue::NoReading("Auto"));
        assert!(
            app.source.replay_view.is_some(),
            "no trace to put it on yet"
        );
        play(&mut app, 100, MeasuredValue::Normal(1.0));
        assert!(app.source.replay_view.is_none());
        assert!(app.graph.view_state(start).y.is_some(), "the range is in");
    }

    /// The mitigation itself: the meter that answered the probe is saved, so
    /// the session after this one opens it pinned rather than walking the
    /// cascade at every connect.
    #[test]
    fn a_detected_meter_is_saved_as_the_device() {
        assert_eq!(
            detected_device_to_save(registry::AUTO_DEVICE_ID, true, false, Some("ut61eplus")),
            Some("ut61eplus")
        );
    }

    /// An id no entry answers to is detected over, as Auto is, and the
    /// meter found is saved in its place.
    #[test]
    fn a_detected_meter_replaces_an_unknown_saved_device() {
        assert_eq!(
            detected_device_to_save("nope", true, false, Some("ut61eplus")),
            Some("ut61eplus")
        );
    }

    /// The caution that the saved device is unknown stays up, and the news
    /// of the meter found in its place goes up over it.
    #[test]
    fn detection_news_stacks_on_a_caution_on_screen() {
        let mut settings = crate::settings::Settings::default();
        settings.shared.device_family = "nope".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.connection.detecting = true;
        app.toasts
            .push(Toast::caution("The settings file names nope."));
        app.remember_detected_device(Some("ut61eplus"), "UT61E+", true);
        let said = app.toasts.messages();
        assert_eq!(said[0], "The settings file names nope.");
        assert!(
            said[1].starts_with("Detected UNI-T UT61E+, saved"),
            "{said:?}"
        );
        assert!(!app.toasts.latest().expect("the news").is_caution());
    }

    /// `--device auto` detects for one run. Saving under it would either be
    /// undone by `Settings::save` (which writes the file's own value back
    /// under an override) or persist a choice made for a single session.
    #[test]
    fn a_command_line_auto_detects_without_saving() {
        assert_eq!(
            detected_device_to_save(registry::AUTO_DEVICE_ID, true, true, Some("ut61eplus")),
            None
        );
    }

    /// The mock is a debugging aid, never the meter on the cable — detection
    /// cannot land on it, and nothing here should be what makes that true.
    #[test]
    fn a_mock_connect_is_never_saved() {
        assert_eq!(
            detected_device_to_save(registry::AUTO_DEVICE_ID, true, false, Some("mock")),
            None
        );
    }

    /// A drop mid-session re-probes and reports the same meter again. Writing
    /// the file on each of those would rewrite it for the life of the session.
    #[test]
    fn a_value_that_already_names_that_meter_is_not_re_saved() {
        assert_eq!(
            detected_device_to_save("ut61eplus", true, false, Some("ut61eplus")),
            None
        );
        // Including when the file spells it as one of the entry's aliases.
        assert_eq!(
            detected_device_to_save("ut61e", true, false, Some("ut61eplus")),
            None
        );
        // And a meter the user picked themselves is left as they left it.
        assert_eq!(
            detected_device_to_save("ut61b+", false, false, Some("ut61eplus")),
            None
        );
        // While a meter swapped in during a detecting session is saved.
        assert_eq!(
            detected_device_to_save("ut61eplus", true, false, Some("ut161e")),
            Some("ut161e")
        );
    }

    /// Several Bluetooth peers matching equally well is a caution, with how
    /// to pick another.
    #[test]
    fn tied_bluetooth_peers_say_how_to_pick_another() {
        let mut app = app("ut61eplus", false);
        app.connection.state = ConnectionState::Connected;
        app.deliver(DmmMessage::BluetoothTied(2));
        let toast = app.toasts.take_latest().expect("a toast");
        assert!(!toast.is_error());
        assert_eq!(
            toast.message,
            "2 Bluetooth adapters or meters match equally well. This session took the first it \
             found. Pass --adapter with one that 'dmm-cli list' prints to pick another."
        );
    }

    /// A meter whose packets are another model's says so, with that model
    /// to pick, by the names the app shows.
    #[test]
    fn another_models_data_names_the_one_to_pick() {
        let mut app = app("zt300ab", false);
        app.connection.state = ConnectionState::Connected;
        let named = dmm_lib::protocol::registry::find_device("zt5566se").expect("an entry");
        let opened = dmm_lib::protocol::registry::find_device("zt300ab").expect("an entry");
        app.deliver(DmmMessage::OtherData { named, opened });
        let toast = app.toasts.take_latest().expect("a toast");
        assert!(
            toast.message.starts_with(&format!(
                "The meter sends {} data, not the ",
                named.display_name()
            )),
            "{}",
            toast.message
        );
        assert!(
            toast.message.ends_with(&format!(
                "Pick {} or Auto-detect in Settings (\u{2699}).",
                named.display_name()
            )),
            "{}",
            toast.message
        );
    }

    /// A meter reading under a Bluetooth name its entry lacks asks for the
    /// name to be reported, by the meter's name and the one it advertises.
    #[test]
    fn an_unlisted_bluetooth_name_asks_for_a_report() {
        let mut app = app("cm2100b", false);
        app.connection.state = ConnectionState::Connected;
        let opened = dmm_lib::protocol::registry::find_device("cm2100b").expect("an entry");
        app.deliver(DmmMessage::UnlistedName {
            opened,
            name: "Bench clamp".to_string(),
        });
        let toast = app.toasts.take_latest().expect("a toast");
        assert!(
            toast.message.starts_with(&format!(
                "The {} goes by the Bluetooth name \"Bench clamp\"",
                opened.display_name()
            )),
            "{}",
            toast.message
        );
        assert!(
            toast.message.contains("Help & Feedback"),
            "{}",
            toast.message
        );
    }

    /// Data no parser knows is reported once, under the meter's name, with
    /// where to send it; the library keeps one report a process, so the app
    /// asks once too.
    #[test]
    fn unrecognised_data_is_reported_once() {
        let mut app = app("ut61eplus", false);
        let report = dmm_lib::protocol::Unrecognised {
            device: "ut61eplus",
            what: "mode byte",
            value: "0x7f".to_string(),
        };
        app.tell_unrecognised(None);
        assert!(app.toasts.is_empty());
        app.tell_unrecognised(Some(&report));
        let toast = app.toasts.take_latest().expect("a toast");
        assert_eq!(
            toast.message,
            "The UNI-T UT61E+ sent data this tool doesn't know (mode byte: 0x7f). Please report \
             it through Help & Feedback in the top bar."
        );
        app.tell_unrecognised(Some(&report));
        assert!(app.toasts.is_empty(), "asked once");

        // An error on screen stays, and the ask goes up with it.
        let mut app = super::super::test_support::test_app();
        app.toasts.push(Toast::error("refused".to_string()));
        app.tell_unrecognised(Some(&report));
        let said = app.toasts.messages();
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0], "refused");
    }

    /// A key the meter refused because it is another model says which to
    /// pick, in the GUI's terms; any other failure keeps its bare words.
    #[test]
    fn a_refusal_from_another_model_says_what_to_pick() {
        use crate::app::connection::RemoteCommand;
        use dmm_lib::error::{Error, Rejected};
        let l10n = crate::l10n::english();
        let hold = RemoteCommand::Named("hold");
        let other = Error::CommandRejected(Rejected::OtherModel {
            code: 61,
            model: "OWON CMS061",
            opened: "OWON B35T+",
            id: "cms061",
        });
        assert_eq!(
            command_failed_toast(&l10n, &hold, &other, None),
            "Command 'hold' failed: command rejected: the meter reports OWON model code 61 \
             (OWON CMS061), not the OWON B35T+ it was opened as, so remote keys are off. Pick \
             OWON CMS061 in Settings (\u{2699})."
        );
        assert_eq!(
            command_failed_toast(&l10n, &hold, &Error::LinkLost, None),
            format!("Command 'hold' failed: {}", l10n.error(&Error::LinkLost))
        );
    }

    /// A switch the meter refused says what to check, as dmm-cli's `set`
    /// does; a range names the input too.
    #[test]
    fn a_refused_switch_says_to_check_the_dial() {
        use crate::app::connection::RemoteCommand;
        use dmm_lib::error::{Error, Rejected};
        use dmm_lib::protocol::Setting;
        let l10n = crate::l10n::english();
        let refused = Error::CommandRejected(Rejected::NeverAppeared {
            target: "22V".into(),
            now: "220V".into(),
            kind: dmm_lib::text::TextKind::Range,
        });
        let range = RemoteCommand::Select(Setting::Range, 2);
        assert!(
            command_failed_toast(&l10n, &range, &refused, None)
                .ends_with(". Check the dial position and that the input is within the range.")
        );
        let mode = RemoteCommand::Select(Setting::Mode, 2);
        assert!(
            command_failed_toast(&l10n, &mode, &refused, None)
                .ends_with(". Check the dial position.")
        );
        // A button press is no switch: its words stand alone.
        let hold = RemoteCommand::Named("hold");
        assert!(!command_failed_toast(&l10n, &hold, &refused, None).contains("dial"));
        // A reason that says what to do gets no dial advice beside it.
        let locked = Error::CommandRejected(Rejected::MinMaxLocksRange);
        assert!(!command_failed_toast(&l10n, &range, &locked, None).contains("dial"));
    }

    /// The saved case tells the user what changed and how to undo it; a
    /// UT61E+ reports its own display name, so quoting it back adds nothing.
    #[test]
    fn the_toast_says_what_was_saved() {
        let device = |id| registry::find_device(id).expect("a registry entry");
        assert_eq!(
            detected_toast(&crate::l10n::english(), device("ut61eplus"), "UT61E+", true),
            "Detected UNI-T UT61E+, saved as your device. \
             Pick Auto-detect in Settings to probe again."
        );
        // A family that never reports a name says only what it is.
        assert_eq!(
            detected_toast(&crate::l10n::english(), device("ut8803"), "", true),
            "Detected UNI-T UT8803, saved as your device. \
             Pick Auto-detect in Settings to probe again."
        );
    }

    /// An unknown name falls back to the UT61E+ entry, so the toast has to
    /// carry the model the meter actually reported — it is what the user
    /// quotes when reporting it.
    #[test]
    fn the_toast_names_a_model_that_differs_from_the_entry() {
        let ut61eplus = registry::find_device("ut61eplus").expect("a registry entry");
        assert_eq!(
            detected_toast(&crate::l10n::english(), ut61eplus, "UT216XD", true),
            "Detected UNI-T UT61E+ (the meter reports \"UT216XD\"), saved as your device. \
             Pick Auto-detect in Settings to probe again."
        );
        assert_eq!(
            detected_toast(&crate::l10n::english(), ut61eplus, "UT216XD", false),
            "Detected UNI-T UT61E+ (the meter reports \"UT216XD\")"
        );
    }

    /// Nothing was saved, so the toast must not say it was.
    #[test]
    fn the_toast_under_a_command_line_auto_only_names_the_meter() {
        let mut app = app(registry::AUTO_DEVICE_ID, true);
        app.connection.detecting = true;
        app.remember_detected_device(Some("ut61eplus"), "UT61E+", true);
        assert_eq!(toast_text(&app), Some("Detected UNI-T UT61E+"));
        assert_eq!(
            app.settings.shared.device_family,
            registry::AUTO_DEVICE_ID,
            "a session-only override must not reach the settings"
        );
        // The session is already talking to that meter; re-opening it would
        // cost a reconnect and a hole in the graph for nothing.
        assert!(!app.connection.needs_reconnect);
    }

    /// The detection notice leaves an error on screen in place: the notice
    /// that the settings file could not be read goes up as the auto-connect
    /// starts, and detection answers a moment later.
    #[test]
    fn detection_does_not_cover_an_error() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.toasts.push(Toast::error("settings could not be read"));
        app.connection.detecting = true;
        app.remember_detected_device(Some("ut61eplus"), "UT61E+", true);
        let said = app.toasts.messages();
        assert_eq!(said[0], "settings could not be read");
        assert!(said[1].starts_with("Detected UNI-T UT61E+"), "{said:?}");
        assert_eq!(app.settings.shared.device_family, "ut61eplus");
    }

    /// A reconnect under a saved or picked meter has nothing to announce —
    /// the user is looking at the model they chose.
    #[test]
    fn a_connect_under_a_named_meter_is_silent() {
        for family in ["ut61eplus", "mock"] {
            let mut app = app(family, false);
            app.remember_detected_device(Some(family), "UT61E+", true);
            assert_eq!(toast_text(&app), None, "{family} should say nothing");
        }
    }

    /// A meter that names another model than the one picked says so, and
    /// one that names its own stays quiet.
    #[test]
    fn a_meter_naming_another_model_says_so() {
        let connect = |named: Option<&str>| {
            let mut app = app("ut61eplus", false);
            app.deliver(DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                named_other: named.and_then(dmm_lib::protocol::registry::find_device),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            }));
            toast_text(&app).map(str::to_owned)
        };
        assert_eq!(
            connect(Some("ut161e")).as_deref(),
            Some(
                "The meter reports \"UT161E\", not the UNI-T UT61E+ selected. Pick UNI-T UT161E or \
                 Auto-detect in Settings (\u{2699})."
            )
        );
        assert_eq!(connect(None), None);
    }

    /// A reconnect of a mis-picked meter does not raise the toast again.
    #[test]
    fn a_reconnect_does_not_repeat_the_other_model_toast() {
        let mut app = app("ut61eplus", false);
        let hello = || {
            DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                named_other: dmm_lib::protocol::registry::find_device("ut161e"),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            })
        };
        app.deliver(hello());
        assert!(toast_text(&app).is_some());
        app.toasts.clear();
        app.deliver(hello());
        assert_eq!(toast_text(&app), None);
    }

    /// Detection fell back to the UT61E+ without hearing the name, and the
    /// session's ask then got "UT161E": the UT161E is saved, not the fallback.
    #[test]
    fn a_name_heard_after_a_fallback_saves_the_named_meter() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(
            toast_text(&app),
            Some(
                "The meter reports \"UT161E\", saved as your device: reconnect to read it as a UNI-T UT161E."
            )
        );
    }

    /// A detecting session re-identifies the meter at every reconnect: one
    /// swapped on the cable is saved and named in its turn, and the same
    /// meter coming back says nothing.
    #[test]
    fn a_meter_swapped_during_a_detecting_session_replaces_the_saved_one() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        let hello = |id| DmmMessage::Connected(ConnectedMeter::test_fixture(Some(id)));
        app.deliver(hello("ut61eplus"));
        assert_eq!(app.settings.shared.device_family, "ut61eplus");
        app.toasts.clear();
        app.deliver(hello("ut161e"));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(app.active_device().map(|d| d.id), Some("ut161e"));
        assert!(
            toast_text(&app).is_some_and(|t| t.starts_with("Detected UNI-T UT161E")),
            "{:?}",
            toast_text(&app)
        );
        app.toasts.clear();
        app.deliver(hello("ut161e"));
        assert_eq!(toast_text(&app), None, "the same meter again");
    }

    /// A UT161E saved through the UT61E+ fallback and its name, then a
    /// reconnect that misses the name: the fallback is the same meter, not
    /// a UT61E+ to save over it.
    #[test]
    fn a_reconnect_missing_the_name_keeps_the_named_meter() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        app.toasts.clear();
        app.deliver(DmmMessage::Connected(ConnectedMeter::test_fixture(Some(
            "ut61eplus",
        ))));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(toast_text(&app), None);
    }

    /// A UT161E detected by its own model, then a reconnect that falls back
    /// to the UT61E+ and hears the name: the same meter, so no toast.
    #[test]
    fn a_reconnect_naming_the_detected_meter_says_nothing() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(DmmMessage::Connected(ConnectedMeter::test_fixture(Some(
            "ut161e",
        ))));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        app.toasts.clear();
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert_eq!(app.settings.shared.device_family, "ut161e");
        assert_eq!(toast_text(&app), None);
    }

    /// A reading in `mode` stamped `at`, as the acquisition thread sends one.
    fn reading(mode: &'static str, value: MeasuredValue, at: Instant) -> Measurement {
        let mut m = Measurement::test_fixture(value, "V", StatusFlags::default());
        m.mode = mode.into();
        m.timestamp = at;
        m
    }

    /// The thread's hello for `device_id`.
    fn connected(
        device_id: &'static str,
        stability: Stability,
        max_aux_values: usize,
    ) -> DmmMessage {
        DmmMessage::Connected(ConnectedMeter {
            stability,
            max_aux_values,
            ..ConnectedMeter::test_fixture(Some(device_id))
        })
    }

    /// Deliver one reading per entry of `modes`, each stamped as it is sent.
    fn deliver_readings(app: &mut App, modes: &[(&'static str, MeasuredValue)]) {
        for (mode, value) in modes {
            let m = reading(mode, value.clone(), Instant::now());
            app.deliver(DmmMessage::Measurement(m));
        }
    }

    /// A UT61E+ connected and sending, with nothing recorded.
    fn connected_app() -> App {
        let mut app = app("ut61eplus", false);
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        app
    }

    const DC: (&str, MeasuredValue) = ("DC V", MeasuredValue::Normal(1.0));
    const AC: (&str, MeasuredValue) = ("AC V", MeasuredValue::Normal(1.0));

    fn modes(app: &App) -> Vec<&str> {
        app.capture
            .recording
            .export_samples()
            .map(|s| s.measurement.mode.as_ref())
            .collect()
    }

    /// With nothing recorded the buffer holds what the graph does: a turn of
    /// the dial restarts both.
    #[test]
    fn the_history_restarts_with_the_graph() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC, DC, DC]);
        assert_eq!(modes(&app), ["DC V"; 3]);
        deliver_readings(&mut app, &[AC, AC]);
        assert_eq!(modes(&app), ["AC V"; 2]);
    }

    /// An auto-range step is no dial turn: the graph keeps its trace, and
    /// the history every reading, each in the unit the meter showed.
    #[test]
    fn an_auto_range_step_keeps_the_history() {
        let mut app = connected_app();
        for (value, unit) in [(900.0, "mV"), (950.0, "mV"), (1.1, "V")] {
            let mut m = reading("DC V", MeasuredValue::Normal(value), Instant::now());
            m.unit = unit.into();
            app.deliver(DmmMessage::Measurement(m));
        }
        let units: Vec<&str> = app
            .capture
            .recording
            .export_samples()
            .map(|s| s.measurement.unit.as_ref())
            .collect();
        assert_eq!(units, ["mV", "mV", "V"]);
        assert_eq!(app.graph.len(), 3);
    }

    /// A minimized window gets `logic` passes and no `ui`: the second one in
    /// a row takes the readings in, while one right after a `ui` pass leaves
    /// them to the next frame's.
    #[test]
    fn readings_come_in_while_the_window_is_hidden() {
        let ctx = crate::app::styled_context();
        let mut app = connected_app();
        let (tx, rx) = mpsc::channel();
        app.connection.worker = Some(Worker::reading(rx));
        let t0 = Instant::now();
        let send = |i: u64| {
            tx.send(DmmMessage::Measurement(reading(
                DC.0,
                DC.1,
                t0 + Duration::from_secs(i),
            )))
            .expect("the channel is open");
        };
        send(0);
        app.ui_ran = true;
        app.logic_pass(&ctx);
        assert!(modes(&app).is_empty(), "left to the frame being drawn");
        app.logic_pass(&ctx);
        assert_eq!(modes(&app), ["DC V"]);
        send(1);
        app.logic_pass(&ctx);
        assert_eq!(modes(&app), ["DC V"; 2]);
        assert_eq!(app.graph.len(), 2);
    }

    /// An over-range reading adds no graph point but is still a reading.
    #[test]
    fn an_over_range_reading_stays_in_the_history() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC, ("DC V", MeasuredValue::Overload), DC]);
        assert_eq!(app.capture.recording.export_samples().len(), 3);
        assert_eq!(
            app.capture
                .recording
                .export_samples()
                .nth(1)
                .expect("a sample")
                .measurement
                .value_export_str(),
            "OL"
        );
    }

    /// A dial turn into OL starts the graph at the first OL, drawn as a band
    /// before the new mode's first reading: the history keeps those
    /// over-range readings and drops the old mode's.
    #[test]
    fn a_dial_turn_into_ol_keeps_the_ol_in_the_history() {
        let mut app = connected_app();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        for (ms, mode, value) in [
            (0, "DC V", MeasuredValue::Normal(1.0)),
            (100, "DC V", MeasuredValue::Normal(1.0)),
            (200, "Ω", MeasuredValue::Overload),
            (300, "Ω", MeasuredValue::Overload),
            (400, "Ω", MeasuredValue::Normal(1.0)),
        ] {
            app.deliver(DmmMessage::Measurement(reading(mode, value, at(ms))));
        }
        assert_eq!(modes(&app), ["Ω"; 3]);
        assert_eq!(app.graph.first_point_time(), Some(at(200)));
        assert_eq!(app.graph.len(), 1);
    }

    /// "Auto" with the probes lifted comes under a mode of its own, but it is
    /// no dial turn: the graph, the history and the statistics carry on.
    #[test]
    fn a_no_reading_between_readings_restarts_nothing() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC]);
        let first = app.graph.first_point_time();
        let mut idle = reading("Auto", MeasuredValue::NoReading("Auto"), Instant::now());
        idle.unit = "".into();
        app.deliver(DmmMessage::Measurement(idle));
        deliver_readings(&mut app, &[DC]);
        assert_eq!(modes(&app), ["DC V", "Auto", "DC V"]);
        assert!(first.is_some());
        assert_eq!(app.graph.first_point_time(), first);
        assert_eq!(app.capture.session.stats().count, 2);
        assert_eq!(
            app.capture
                .recording
                .export_samples()
                .nth(1)
                .expect("a sample")
                .measurement
                .value_export_str(),
            ""
        );
    }

    /// A UT61E+ in AC+DC V sends its DC and AC components in turn, the AC
    /// frames without a main reading. Every frame is kept, the AC component
    /// becomes a trace beside the DC one, and the statistics follow DC alone.
    #[test]
    fn alternating_component_frames_keep_both_and_plot_ac_beside_dc() {
        let mut app = connected_app();
        let t0 = Instant::now();
        for i in 0..4u64 {
            let at = t0 + std::time::Duration::from_millis(i * 667);
            let m = if i % 2 == 0 {
                reading("AC+DC V", MeasuredValue::Normal(1.6112), at)
            } else {
                let mut ac = reading("AC+DC V", MeasuredValue::Absent, at);
                ac.display_raw = None;
                ac.aux_values = vec![dmm_lib::measurement::AuxValue {
                    label: "AC".into(),
                    value: MeasuredValue::Normal(0.0),
                    unit: "".into(),
                    display_raw: Some(" 0.0000".to_string()),
                    elapsed_secs: None,
                }];
                ac
            };
            app.deliver(DmmMessage::Measurement(m));
        }
        assert_eq!(modes(&app), ["AC+DC V"; 4]);
        assert_eq!(app.graph.overlays_len(), 1, "AC drawn beside DC");
        assert_eq!(app.graph.first_point_time(), Some(t0));
        assert_eq!(app.capture.session.stats().count, 2);
        assert_eq!(app.capture.session.stats().min, Some(1.6112));
    }

    /// A UT181A in V AC + Hz: picking Frequency under **Plot:** keeps the
    /// voltage's past and plots the frequency's, an over-range frequency on
    /// the switching frame included, and the graph gives the voltage back
    /// with its past once the meter stops sending the frequency.
    #[test]
    fn switching_plot_to_another_unit_keeps_both_series() {
        use crate::graph::GapKind;
        let mut app = app("ut181a", false);
        app.deliver(connected("ut181a", Stability::PartlyVerified, 4));
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let frame = |ms: u64, hz: Option<MeasuredValue>| {
            let mut m = reading("V AC Hz", MeasuredValue::Normal(230.0), at(ms));
            if let Some(hz) = hz {
                m.aux_values = ["Frequency", "Period"]
                    .into_iter()
                    .zip([(hz, "Hz"), (MeasuredValue::Normal(20.0), "ms")])
                    .map(|(label, (value, unit))| dmm_lib::measurement::AuxValue {
                        label: label.into(),
                        value,
                        unit: unit.into(),
                        display_raw: None,
                        elapsed_secs: None,
                    })
                    .collect();
            }
            DmmMessage::Measurement(m)
        };
        for i in 0..3 {
            app.deliver(frame(i * 100, Some(MeasuredValue::Normal(50.0))));
        }

        app.graph.select_series(Some("Frequency"));
        app.deliver(frame(300, Some(MeasuredValue::Overload)));
        app.deliver(frame(400, Some(MeasuredValue::Normal(50.1))));
        assert_eq!(app.graph.plotted_unit(), "Hz");
        assert_eq!(app.graph.len(), 4, "the kept frequency and the new point");
        assert_eq!(app.graph.overlay_values("Main").len(), 5);
        assert_eq!(
            app.graph.visible_gaps(),
            vec![(0.2, 0.4, GapKind::Overload)],
            "the over-range frame breaks the frequency, not the voltage"
        );

        // The meter stops sending the frequency: once the graph gives the
        // selection up, the voltage comes back with its past.
        for i in 5..=30 {
            app.deliver(frame(i * 100, None));
        }
        assert_eq!(app.graph.plotted_unit(), "V");
        assert!(app.graph.len() > 5, "got {}", app.graph.len());
        assert_eq!(app.graph.first_point_time(), Some(t0));
    }

    /// Turning the dial to NCV restarts the graph on the levels, as any
    /// other mode does — the amps before it are not left on screen — and the
    /// history with it.
    #[test]
    fn turning_to_ncv_restarts_the_graph_on_its_levels() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC, DC]);
        assert_eq!(app.graph.decimals(true), 4);
        let ncv = |l| ("NCV", MeasuredValue::NcvLevel(l));
        deliver_readings(&mut app, &[ncv(0), ncv(2), ncv(3)]);
        assert_eq!(app.graph.plotted_mode(), Some("NCV"));
        assert_eq!(app.graph.len(), 3);
        assert_eq!(app.graph.decimals(true), 0, "written as the level it is");
        assert_eq!(modes(&app), ["NCV"; 3]);
    }

    /// Clear drops the history with the graph, and never a recording.
    #[test]
    fn clear_drops_the_history_but_not_a_recording() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC, DC]);
        app.clear_session();
        assert!((app.capture.recording.export_samples().len() == 0));

        app.toggle_recording();
        deliver_readings(&mut app, &[DC, DC]);
        app.clear_session();
        assert_eq!(app.capture.recording.export_samples().len(), 2);
    }

    /// A recording spans the dial turns the graph restarts on.
    #[test]
    fn a_recording_keeps_every_mode() {
        let mut app = connected_app();
        app.toggle_recording();
        deliver_readings(&mut app, &[DC, DC, AC, AC]);
        assert_eq!(modes(&app), ["DC V", "DC V", "AC V", "AC V"]);
    }

    /// Pause halts acquisition: whatever was still queued is not kept.
    #[test]
    fn a_paused_session_keeps_nothing() {
        let mut app = connected_app();
        app.connection.paused = true;
        deliver_readings(&mut app, &[DC]);
        assert!((app.capture.recording.export_samples().len() == 0));
    }

    /// The history's file names the meter it came from, as a recording's
    /// does, and keeps naming it once the cable is out.
    #[test]
    fn the_history_names_the_meter_it_came_from() {
        let mut app = app("ut181a", false);
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        deliver_readings(&mut app, &[DC]);

        let ut181a = registry::find_device("ut181a").expect("a registry entry");
        assert_eq!(
            app.capture.history_layout.device.as_deref(),
            Some(ut181a.display_name())
        );
        assert_eq!(app.capture.history_layout.device_id, Some("ut181a"));
        assert!(app.capture.history_layout.experimental);
        assert_eq!(app.capture.history_layout.aux_slots, 4);

        app.disconnect();
        assert!(app.experimental(), "the samples are still that meter's");
        assert_eq!(app.replay_device_id(), Some("ut181a"));
    }

    /// The mock sends no frames, so its history offers no replay file.
    #[test]
    fn a_mock_history_has_no_replay_file() {
        let mut app = app("mock", false);
        app.deliver(connected("mock", Stability::Verified, 0));
        deliver_readings(&mut app, &[DC]);
        assert_eq!(app.capture.history_layout.device_id, None);
        assert_eq!(app.replay_device_id(), None);
    }

    /// A file names one meter: another one answering starts another history,
    /// while the same one coming back continues it.
    #[test]
    fn another_meter_starts_another_history() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC, DC]);

        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::Timeout));
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        deliver_readings(&mut app, &[DC]);
        assert_eq!(
            app.capture.recording.export_samples().len(),
            3,
            "the same meter came back"
        );

        app.deliver(connected("ut181a", Stability::Experimental, 4));
        deliver_readings(&mut app, &[DC]);
        assert_eq!(app.capture.recording.export_samples().len(), 1);
        let ut181a = registry::find_device("ut181a").expect("a registry entry");
        assert_eq!(
            app.capture.history_layout.device.as_deref(),
            Some(ut181a.display_name())
        );
    }

    /// Another meter answering mid-recording ends the recording, which keeps
    /// its samples and the meter they came from, and starts the history
    /// under the new one's name.
    #[test]
    fn a_new_meter_mid_recording_stops_it() {
        let mut app = connected_app();
        app.toggle_recording();
        deliver_readings(&mut app, &[DC]);
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        assert!(!app.capture.recording.is_active(), "stopped");
        assert!(
            toast_text(&app).is_some_and(|t| t.starts_with("Recording stopped: UNI-T UT181A")),
            "{:?}",
            toast_text(&app)
        );
        deliver_readings(&mut app, &[DC]);

        let ut61eplus = registry::find_device("ut61eplus").expect("a registry entry");
        let ut181a = registry::find_device("ut181a").expect("a registry entry");
        assert_eq!(
            app.capture.recording_layout.device.as_deref(),
            Some(ut61eplus.display_name())
        );
        assert_eq!(app.capture.recording.recording_samples().len(), 1);
        assert_eq!(
            app.capture.history_layout.device.as_deref(),
            Some(ut181a.display_name())
        );
        assert_eq!(app.capture.recording.history_samples().len(), 1);
    }

    /// Which lines the graph draws until the user chooses are the first ones
    /// of the meter that answers, whatever the last one sent in that mode.
    #[test]
    fn another_meter_starts_with_its_own_lines() {
        let mut app = connected_app();
        let read = |app: &mut App, labels: [&'static str; 5]| {
            let mut m = reading("DC V", MeasuredValue::Normal(1.0), Instant::now());
            let aux = |label: &'static str| dmm_lib::measurement::AuxValue {
                label: label.into(),
                value: MeasuredValue::Normal(1.0),
                unit: "V".into(),
                display_raw: None,
                elapsed_secs: None,
            };
            m.aux_values = labels.map(aux).into();
            app.deliver(DmmMessage::Measurement(m));
        };
        read(&mut app, ["A", "B", "C", "D", "E"]);
        app.deliver(connected("ut181a", Stability::Experimental, 5));
        read(&mut app, ["F", "G", "H", "I", "A"]);
        assert!(["F", "G", "H", "I"].iter().all(|l| app.graph.line_drawn(l)));
        assert!(!app.graph.line_drawn("A"));
    }

    /// Another meter in the same mode is still another meter: the
    /// statistics, the graph and the alarm counts start again with the
    /// history.
    #[test]
    fn another_meter_in_the_same_mode_starts_the_statistics_again() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC, DC]);
        assert_eq!(app.capture.session.stats().count, 2);
        app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        assert_eq!(app.capture.session.stats().count, 0);
        assert_eq!(app.graph.len(), 0);
        deliver_readings(&mut app, &[DC]);
        assert_eq!(app.capture.session.stats().count, 1);
        assert_eq!(app.graph.len(), 1);
        assert_eq!(app.capture.recording.export_samples().len(), 1);
    }

    /// Record pressed before any meter answered waits for one: the first
    /// meter to answer is the recording's, not another one.
    #[test]
    fn a_recording_started_before_a_meter_answered_keeps_running() {
        let mut app = app("ut61eplus", false);
        app.toggle_recording();
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        deliver_readings(&mut app, &[DC]);
        assert!(app.capture.recording.is_active());
        assert_eq!(app.capture.recording.recording_samples().len(), 1);
    }

    /// The same meter back after a manual Disconnect and Connect carries on:
    /// nothing is cleared and the recording keeps going.
    #[test]
    fn the_same_meter_after_a_disconnect_carries_on() {
        let mut app = connected_app();
        app.toggle_recording();
        deliver_readings(&mut app, &[DC, DC]);
        app.disconnect();
        app.deliver(connected("ut61eplus", Stability::Verified, 0));
        assert!(app.capture.recording.is_active());
        assert_eq!(app.capture.session.stats().count, 2);
        assert!(app.toasts.is_empty());
    }

    /// Another meter answering after Disconnect, a pick in Settings and
    /// Connect is another source too: the link went in between, the
    /// session's stores did not.
    #[test]
    fn another_meter_after_a_disconnect_stops_the_recording() {
        let mut app = connected_app();
        app.toggle_recording();
        deliver_readings(&mut app, &[DC]);
        app.disconnect();
        app.settings.shared.device_family = "ut181a".to_string();
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        assert!(!app.capture.recording.is_active());
        assert_eq!(app.capture.session.stats().count, 0);
    }

    /// A meter picked in Settings is the entry picked: another one of the
    /// family is another meter, even when the first named itself and this
    /// one doesn't, which under detection would be a missed name.
    #[test]
    fn another_pick_of_the_same_family_stops_the_recording() {
        let mut app = app("mock", false);
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("Mock UT61E+".to_string()),
            ..ConnectedMeter::test_fixture(Some("mock"))
        }));
        app.toggle_recording();
        deliver_readings(&mut app, &[DC]);
        app.settings.shared.device_family = "mock-zt5b".to_string();
        app.deliver(connected("mock-zt5b", Stability::Verified, 0));
        assert!(!app.capture.recording.is_active());
        assert!(
            toast_text(&app).is_some_and(|t| t.starts_with("Recording stopped: Mock ZT-5B")),
            "{:?}",
            toast_text(&app)
        );
    }

    /// A UT61E+ pick opens that entry whatever the meter names, so a UT161E
    /// on its cable is the same meter whether a link hears its name or not.
    #[test]
    fn a_picked_meter_whose_name_comes_and_goes_is_the_same_meter() {
        let named = || {
            DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                named_other: dmm_lib::protocol::registry::find_device("ut161e"),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            })
        };
        let unnamed = || DmmMessage::Connected(ConnectedMeter::test_fixture(Some("ut61eplus")));
        for (first, second) in [(named(), unnamed()), (unnamed(), named())] {
            let mut app = app("ut61eplus", false);
            app.deliver(first);
            app.toggle_recording();
            deliver_readings(&mut app, &[DC]);
            app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
            app.deliver(second);
            assert!(app.capture.recording.is_active());
        }
    }

    /// The toast that stops a recording names the model the meter named, and
    /// goes up over what the same hello had to say: under Auto-detect, that
    /// the new meter is now the saved device.
    #[test]
    fn the_stop_toast_names_the_model_and_keeps_the_news() {
        let mut app = app(registry::AUTO_DEVICE_ID, false);
        app.connection.detecting = true;
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        app.toggle_recording();
        deliver_readings(&mut app, &[DC]);
        app.toasts.clear();
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT161E".to_string()),
            named_other: dmm_lib::protocol::registry::find_device("ut161e"),
            ..ConnectedMeter::test_fixture(Some("ut61eplus"))
        }));
        assert!(!app.capture.recording.is_active());
        let said = app.toasts.messages();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].contains("saved as your device"), "{said:?}");
        assert!(
            said[1].starts_with("Recording stopped: UNI-T UT161E answered"),
            "{said:?}"
        );
    }

    /// The alarm judges a new meter afresh, as it does a file: bound to the
    /// new meter's first reading, not to the quantity the last one left.
    #[test]
    fn another_meter_restarts_the_alarm() {
        let mut app = connected_app();
        let limits = dmm_lib::alarm::Limits::check(None, Some(5.0)).expect("a limit");
        app.alarm = Some(dmm_lib::alarm::Alarm::new(limits, Default::default()));
        deliver_readings(&mut app, &[DC]);
        assert!(app.alarm.as_ref().and_then(|a| a.bound_unit()).is_some());
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        let alarm = app.alarm.as_ref().expect("the limits stay");
        assert_eq!(alarm.bound_unit(), None);
        assert_eq!(alarm.limits(), limits);
    }

    /// Limits typed for the last meter's volts mean nothing for the next
    /// one's ohms: the alarm goes off at its first reading, saying so over
    /// the news already up, with the fields kept for Apply.
    #[test]
    fn a_restarted_alarm_in_another_unit_turns_off() {
        let mut app = connected_app();
        let limits = dmm_lib::alarm::Limits::check(None, Some(5.0)).expect("a limit");
        app.alarm = Some(dmm_lib::alarm::Alarm::new(limits, Default::default()));
        app.alarm_editor.set_drafts("", "5");
        deliver_readings(&mut app, &[DC]);
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        app.toasts.push(super::Toast::info("news"));
        let mut ohms = reading("\u{3a9}", MeasuredValue::Normal(12.0), Instant::now());
        ohms.unit = "k\u{3a9}".into();
        app.deliver(DmmMessage::Measurement(ohms));
        assert!(app.alarm.is_none());
        assert!(!app.alarm_editor.is_blank(), "the fields stay for Apply");
        assert_eq!(
            app.toasts.messages(),
            [
                "news",
                "Readings in \u{3a9} \u{2014} alarm off; set its limits again in the new unit"
            ]
        );
        assert!(app.toasts.latest().is_some_and(|t| t.is_caution()));
        // A new alarm starts with nothing carried.
        app.set_limits(limits, Default::default());
        deliver_readings(&mut app, &[DC]);
        assert!(app.alarm.is_some());
    }

    /// A label the scale pins cannot hide a new meter's quantity: limits in
    /// amps from a clamp's millivolts mean nothing for ohms shown as "A".
    #[test]
    fn a_relabel_does_not_carry_an_alarm_to_another_quantity() {
        let mut app = connected_app();
        app.transform = dmm_lib::transform::Transform::linear(100.0, 0.0, Some("A".into()));
        let limits = dmm_lib::alarm::Limits::check(None, Some(5.0)).expect("a limit");
        app.set_limits(limits, Default::default());
        let mut mv = reading("DC mV", MeasuredValue::Normal(12.3), Instant::now());
        mv.unit = "mV".into();
        app.deliver(DmmMessage::Measurement(mv));
        assert_eq!(app.alarm.as_ref().and_then(|a| a.bound_unit()), Some("A"));
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        let mut ohms = reading("\u{3a9}", MeasuredValue::Normal(12.0), Instant::now());
        ohms.unit = "k\u{3a9}".into();
        app.deliver(DmmMessage::Measurement(ohms));
        assert!(app.alarm.is_none());
        let toast = app.toasts.latest().expect("a toast");
        assert!(
            toast.message.contains("Readings in \u{3a9}"),
            "{}",
            toast.message
        );
    }

    /// Clear empties the history, not the recording: another meter after it
    /// still stops a recording holding the first one's samples.
    #[test]
    fn another_meter_after_clear_still_stops_the_recording() {
        let mut app = connected_app();
        app.toggle_recording();
        deliver_readings(&mut app, &[DC]);
        app.clear_session();
        app.deliver(connected("ut181a", Stability::Experimental, 4));
        assert!(!app.capture.recording.is_active());
        assert_eq!(app.capture.recording.recording_samples().len(), 1);
    }

    /// A UT161E is the same meter whichever way detection finds it: by its
    /// own model, or through the UT61E+ fallback with or without its name.
    /// None of those reconnects stops its recording.
    #[test]
    fn a_ut161e_found_either_way_is_the_same_meter() {
        let ut161e = || dmm_lib::protocol::registry::find_device("ut161e");
        let by_model = || DmmMessage::Connected(ConnectedMeter::test_fixture(Some("ut161e")));
        let fallback_named = || {
            DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                named_other: ut161e(),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            })
        };
        let by_name = || {
            DmmMessage::Connected(ConnectedMeter {
                name: Some("UT161E".to_string()),
                ..ConnectedMeter::test_fixture(Some("ut161e"))
            })
        };
        let fallback = || DmmMessage::Connected(ConnectedMeter::test_fixture(Some("ut61eplus")));
        for (first, second) in [
            (by_model(), fallback_named()),
            (by_name(), fallback()),
            (fallback(), fallback_named()),
            (fallback_named(), fallback()),
            (fallback_named(), by_model()),
        ] {
            let mut app = app(registry::AUTO_DEVICE_ID, false);
            app.connection.detecting = true;
            app.deliver(first);
            app.toggle_recording();
            deliver_readings(&mut app, &[DC]);
            app.deliver(DmmMessage::Disconnected(dmm_lib::error::Error::LinkLost));
            app.deliver(second);
            assert!(app.capture.recording.is_active());
            assert_eq!(app.capture.session.stats().count, 1);
        }
    }

    /// A device picked in Settings only takes effect at the next connect;
    /// readings still queued are the old meter's and stay under its name.
    #[test]
    fn a_device_pick_does_not_relabel_queued_readings() {
        let mut app = connected_app();
        deliver_readings(&mut app, &[DC]);
        app.settings.shared.device_family = "ut181a".to_string();
        deliver_readings(&mut app, &[DC]);

        assert_eq!(app.capture.recording.export_samples().len(), 2);
        let ut61eplus = registry::find_device("ut61eplus").expect("a registry entry");
        assert_eq!(
            app.capture.history_layout.device.as_deref(),
            Some(ut61eplus.display_name())
        );
    }

    /// With nothing recorded every reading is also kept for export — cut to
    /// the graph and dropping its oldest at the bound — so a reading must not
    /// cost more the longer the session has run. Measured over the whole
    /// drain: stats, graph and sample buffer.
    #[test]
    #[ignore = "timing-sensitive; run with --release"]
    fn a_reading_costs_the_same_however_long_the_history() {
        fn measure(points: u64) -> Duration {
            let mut app = connected_app();
            // Bound at exactly what the run holds, so both sizes push into a
            // full buffer, as the graph's own cost test does.
            app.graph.set_max_points(points as usize);
            app.capture.recording.set_max_samples(points as usize);
            let t0 = Instant::now();
            let send = |app: &mut App, range: std::ops::Range<u64>| {
                let (tx, rx) = mpsc::channel();
                for i in range {
                    let value = MeasuredValue::Normal((i as f64 * 0.017).sin() * 10.0);
                    let at = t0 + Duration::from_millis(i * 10);
                    tx.send(DmmMessage::Measurement(reading("DC V", value, at)))
                        .expect("the channel is open");
                }
                app.connection.worker = Some(Worker::reading(rx));
                let start = Instant::now();
                app.drain_messages();
                let elapsed = start.elapsed();
                drop(tx);
                elapsed
            };
            send(&mut app, 0..points);
            assert_eq!(
                app.capture.recording.export_samples().len(),
                points as usize
            );
            let elapsed = send(&mut app, points..points + 1_000);
            assert_eq!(
                app.capture.recording.export_samples().len(),
                points as usize,
                "still bounded"
            );
            elapsed
        }

        let short = measure(50_000);
        let long = measure(500_000);
        let ratio = long.as_secs_f64() / short.as_secs_f64().max(1e-9);
        println!("1K readings: 50K history {short:?}, 500K history {long:?}, ratio {ratio:.2}x");
        assert!(ratio < 2.0, "a reading costs more in a longer session");
    }
}
