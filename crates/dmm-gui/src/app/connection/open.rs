//! Opening and closing the link: Connect picks what to open (a recording, a
//! simulated meter or a real one) and starts the acquisition thread on it,
//! Disconnect stops the thread, and quitting waits for it to let go.

use dmm_shared::reopen::ReopenPin;
use dmm_shared::tr;
use eframe::egui;
use log::warn;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use super::channel::{DmmMessage, RemoteCommand, ThreadControl};
use super::thread::{
    RECONNECT_INTERVAL, RECONNECT_LIMIT, ReopenSource, ThreadContext, spawn_acquisition,
};
use super::{ConnectionState, Worker};
use crate::app::toast::Toast;
use crate::app::{App, bluetooth_device, import};

impl App {
    pub(in crate::app) fn connect(&mut self, ctx: &egui::Context) {
        self.start_connection(ctx, false);
    }

    /// Connect again for a device or mock mode picked in Settings, still
    /// paused if the session was: Pause halts acquisition until the user
    /// resumes, and a pick in Settings is no resume. The new thread reads its
    /// controls before its first reading; the gap is already marked.
    pub(in crate::app) fn reconnect_keeping_pause(&mut self, ctx: &egui::Context) {
        let paused = self.connection.paused;
        self.start_connection(ctx, paused);
        self.connection.paused = paused;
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
            let _ = ctrl_tx.send(ThreadControl::SetPaused(true));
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
                self.source.replay_view =
                    replay
                        .view
                        .as_deref()
                        .and_then(import::parse_view)
                        .map(|view| {
                            let reach = import::view_reach(&view);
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
                        *heard = bluetooth_device::scenario_devices(count);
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
                        bluetooth_device::wait_for_scan(&scanning, &stop);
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

    pub(in crate::app) fn disconnect(&mut self) {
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
    pub(in crate::app) fn disconnect_and_wait(&mut self) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::connection::ConnectedMeter;
    use crate::app::connection::test_support::{app, connected};
    use crate::app::connection_issue::{ConnectionIssue, NoticeKind};
    use crate::app::test_support::test_app;
    use crate::settings::Settings;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use dmm_lib::protocol::Stability;
    use std::sync::atomic::Ordering;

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
}
