use super::*;
use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::MeasuredValue;
use dmm_lib::transport::Link;

#[test]
fn no_messages_keeps_running() {
    let (_tx, rx) = mpsc::channel::<ThreadControl>();
    let mut paused = false;
    let mut tick = Duration::ZERO;
    assert!(handle_control(&rx, &mut paused, &mut tick));
    assert!(!paused);
}

/// The UI dropping its sender (Disconnect, a panic on the UI thread, or
/// a reconnect that replaced the channel) has to end the thread —
/// otherwise it keeps the USB handle and polls forever.
#[test]
fn hung_up_channel_ends_the_loop() {
    let (tx, rx) = mpsc::channel::<ThreadControl>();
    drop(tx);
    let mut paused = false;
    let mut tick = Duration::ZERO;
    assert!(!handle_control(&rx, &mut paused, &mut tick));
}

/// A Sample interval picked while connected reaches the thread, clamped
/// as the one it started with is.
#[test]
fn an_interval_picked_while_connected_is_applied() {
    let (tx, rx) = mpsc::channel();
    let mut paused = false;
    let mut tick = Duration::ZERO;
    tx.send(ThreadControl::SetInterval(1000)).unwrap();
    assert!(handle_control(&rx, &mut paused, &mut tick));
    assert_eq!(tick, Duration::from_secs(1));
    tx.send(ThreadControl::SetInterval(u32::MAX)).unwrap();
    assert!(handle_control(&rx, &mut paused, &mut tick));
    assert_eq!(
        tick,
        Duration::from_millis(u64::from(MAX_SAMPLE_INTERVAL_MS))
    );
}

#[test]
fn pause_is_recorded_and_resume_returns_immediately() {
    let (tx, rx) = mpsc::channel();
    let mut paused = false;
    let mut tick = Duration::ZERO;

    tx.send(ThreadControl::SetPaused(true)).unwrap();
    // Queue the resume too, so the paused branch has a message waiting
    // and the test doesn't sit through the poll interval.
    tx.send(ThreadControl::SetPaused(false)).unwrap();
    assert!(handle_control(&rx, &mut paused, &mut tick));
    assert!(!paused, "resume must clear the pause");
}

/// While paused the thread waits rather than spinning, but it still has
/// to notice the UI hanging up.
#[test]
fn hung_up_channel_ends_the_loop_while_paused() {
    let (tx, rx) = mpsc::channel::<ThreadControl>();
    drop(tx);
    let mut paused = true;
    let mut tick = Duration::ZERO;
    assert!(!handle_control(&rx, &mut paused, &mut tick));
}

fn reading(mode_raw: u16, mode: &'static str) -> Measurement {
    Measurement {
        mode: mode.into(),
        mode_raw,
        ..Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default())
    }
}

/// A reading on a given rung, auto-ranging or not.
fn ranged(range_raw: u8, auto_range: bool) -> Measurement {
    Measurement {
        range_raw,
        ..Measurement::test_fixture(
            MeasuredValue::Normal(1.0),
            "V",
            StatusFlags {
                auto_range,
                ..StatusFlags::default()
            },
        )
    }
}

/// The re-list has to survive being run per sample: an unchanged mode must
/// not keep rebuilding and resending the list.
#[test]
fn mode_choices_are_listed_once_per_mode() {
    let m = reading(0x0A, "Temperature");
    assert!(
        choices_stale(None, Setting::Mode, &m),
        "first reading must list"
    );
    let key = ChoiceKey::of(Setting::Mode, &m);
    assert!(!choices_stale(Some(&key), Setting::Mode, &m));
}

/// The mock cycles Temp / Temp dual / Temp diff under one mode word, and
/// the live entry moves with each. Keying on the word alone left the
/// dropdown marking a mode the meter had already left.
#[test]
fn mode_choices_are_relisted_when_only_the_mode_text_changes() {
    let key = ChoiceKey::Mode(0x0A, Cow::Borrowed("Temperature"));
    assert!(choices_stale(
        Some(&key),
        Setting::Mode,
        &reading(0x0A, "Temperature (dual)")
    ));
}

#[test]
fn mode_choices_are_relisted_when_the_mode_word_changes() {
    let key = ChoiceKey::Mode(0x0A, Cow::Borrowed("Temperature"));
    assert!(choices_stale(
        Some(&key),
        Setting::Mode,
        &reading(0x00, "Temperature")
    ));
}

/// Stepping the meter to another rung moves the mark in the range list,
/// so the list has to be re-sent — while an unchanged rung must not
/// re-send it once per sample.
#[test]
fn range_choices_are_relisted_when_the_rung_changes() {
    let m = ranged(2, false);
    let key = ChoiceKey::of(Setting::Range, &m);
    assert!(!choices_stale(Some(&key), Setting::Range, &m));
    assert!(choices_stale(Some(&key), Setting::Range, &ranged(3, false)));
}

/// Leaving auto-range moves the mark from `Auto` to the rung the meter
/// was already on, so the rung alone cannot key the list.
#[test]
fn range_choices_are_relisted_when_auto_range_changes() {
    let key = ChoiceKey::of(Setting::Range, &ranged(2, true));
    assert!(choices_stale(Some(&key), Setting::Range, &ranged(2, false)));
}

/// A mode change re-lists the ranges too: the ladder belongs to the mode.
#[test]
fn range_choices_are_relisted_when_the_mode_changes() {
    let key = ChoiceKey::of(Setting::Range, &ranged(2, true));
    let mut moved = ranged(2, true);
    moved.mode_raw = 0x0B;
    assert!(choices_stale(Some(&key), Setting::Range, &moved));
}

/// Collect the settings a batch of messages listed, with the id of the
/// entry each list marked live.
fn listed(rx: &mpsc::Receiver<DmmMessage>) -> Vec<(Setting, Option<u16>)> {
    rx.try_iter()
        .filter_map(|msg| match msg {
            DmmMessage::Choices(setting, choices) => {
                Some((setting, choices.iter().find(|c| c.current).map(|c| c.id)))
            }
            _ => None,
        })
        .collect()
}

/// The first reading lists both settings; an unchanged one lists nothing;
/// a rung change lists the ranges again, with the new rung marked.
#[test]
fn a_rung_change_sends_a_fresh_range_list() {
    let mut dmm = dmm_lib::mock::open_mock_mode(dmm_lib::mock::MockMode::DcV).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut keys: ListedKeys = Default::default();

    let m = dmm.request_measurement().unwrap();
    send_stale_choices(&dmm, &m, &mut keys, &tx);
    // The mock's DC V position is in no mode group, so its mode list is
    // empty and marks nothing; its range list is the ladder, on `Auto`.
    assert_eq!(
        listed(&rx),
        vec![(Setting::Mode, None), (Setting::Range, Some(0))],
        "the first reading lists both settings"
    );

    send_stale_choices(&dmm, &m, &mut keys, &tx);
    assert!(listed(&rx).is_empty(), "an unchanged reading lists nothing");

    dmm.select(Setting::Range, 2).unwrap();
    let m = dmm.request_measurement().unwrap();
    send_stale_choices(&dmm, &m, &mut keys, &tx);
    assert_eq!(listed(&rx), vec![(Setting::Range, Some(2))]);
}

/// A successful switch re-lists that setting alone, even where the
/// reading it is keyed on has not moved — which entry is live has.
#[test]
fn a_successful_select_forces_that_settings_re_list() {
    let mut dmm = dmm_lib::mock::open_mock_mode(dmm_lib::mock::MockMode::DcV).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut keys: ListedKeys = Default::default();
    let m = dmm.request_measurement().unwrap();
    send_stale_choices(&dmm, &m, &mut keys, &tx);
    let _ = listed(&rx);

    invalidate(&mut keys, Setting::Range);
    send_stale_choices(&dmm, &m, &mut keys, &tx);
    assert_eq!(listed(&rx), vec![(Setting::Range, Some(0))]);
}

/// A setting the thread does not list must not disturb the keys of the
/// ones it does.
#[test]
fn invalidating_an_unlisted_setting_changes_nothing() {
    let m = ranged(2, true);
    let mut keys: ListedKeys = [
        Some(ChoiceKey::of(Setting::Mode, &m)),
        Some(ChoiceKey::of(Setting::Range, &m)),
    ];
    invalidate(&mut keys, Setting::Hold);
    assert!(keys.iter().all(Option::is_some));
}

/// A paused thread with nothing to do returns to the caller so queued
/// device commands still get sent, and stays paused.
#[test]
fn paused_thread_wakes_periodically_and_stays_paused() {
    let (_tx, rx) = mpsc::channel::<ThreadControl>();
    let mut paused = true;
    let mut tick = Duration::ZERO;
    let start = std::time::Instant::now();
    assert!(handle_control(&rx, &mut paused, &mut tick));
    assert!(paused);
    assert!(
        start.elapsed() >= PAUSE_POLL_INTERVAL,
        "must wait rather than spin"
    );
}

/// A stop request cuts the pacing sleep short, on the first stream and on
/// every one rebuilt after a reconnect: a reconnect used to rebuild it
/// without the check, so Disconnect then waited out the sample interval.
#[test]
fn a_stream_stops_pacing_when_the_flag_is_set() {
    let clock = dmm_lib::Clock::manual();
    let mock = dmm_lib::protocol::registry::find_device("mock").expect("registry");
    let mut dmm = dmm_lib::mock::open_simulated(mock, None, clock.clone()).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let tick = Duration::from_secs(10);
    let mut stream = new_stream(&mut dmm, tick, false, &stop, &Arc::default());
    stream.tick().unwrap(); // the first tick fires immediately
    stop.store(true, Ordering::Relaxed);
    let start = clock.now();
    stream.tick().unwrap();
    let waited = clock.now().saturating_duration_since(start);
    assert!(waited < tick, "waited out the interval: {waited:?}");
}

/// The next message `rx` brings that `pick` takes, within `within`.
fn next_of<T>(
    rx: &mpsc::Receiver<DmmMessage>,
    within: Duration,
    mut pick: impl FnMut(DmmMessage) -> Option<T>,
) -> Option<T> {
    let deadline = std::time::Instant::now() + within;
    loop {
        let left = deadline.checked_duration_since(std::time::Instant::now())?;
        match rx.recv_timeout(left) {
            Ok(msg) => {
                if let Some(found) = pick(msg) {
                    return Some(found);
                }
            }
            // The thread has ended: nothing more will come.
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// A command and a new interval sent through the worker reach a meter at
/// the longest Sample interval at once, not when the next reading is due.
#[test]
fn commands_and_control_do_not_wait_out_the_interval() {
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    thread_ctx.sample_interval_ms = MAX_SAMPLE_INTERVAL_MS;
    let worker = super::super::Worker {
        rx: msg_rx,
        ctrl_tx,
        stop_flag: Arc::clone(&thread_ctx.stop_flag),
        cmd_tx,
        wake: Arc::clone(&thread_ctx.wake),
        frame_asked: Arc::clone(&thread_ctx.frame_asked),
    };
    // On real time: a manual clock would pass the interval at once.
    let open_fn = |_: Option<&ReopenPin>| {
        let mock = dmm_lib::protocol::registry::find_device("mock").expect("registry");
        dmm_lib::mock::open_simulated(mock, None, dmm_lib::Clock::real()).map(|d| (d, None))
    };
    let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));
    let reading = |m| matches!(m, DmmMessage::Measurement(_)).then_some(());
    let bound = Duration::from_secs(20);
    next_of(&worker.rx, bound, reading).expect("the first reading, at once");

    // Each bound is a third of the interval it must beat.
    worker.command(RemoteCommand::Named("no-such-key"));
    next_of(&worker.rx, bound, |m| {
        matches!(m, DmmMessage::CommandFailed { .. }).then_some(())
    })
    .expect("the command is tried before the next reading is due");
    worker.control(ThreadControl::SetInterval(1000));
    next_of(&worker.rx, bound, reading).expect("the new interval starts at once");

    drop(worker.stop());
    thread.join().unwrap();
}

/// A link that drops on the first read, counting how many are open.
struct Dropout {
    live: Arc<std::sync::atomic::AtomicUsize>,
    link: Option<Link>,
    selector: Option<&'static str>,
    serial: Option<&'static str>,
}

impl Dropout {
    fn open(live: &Arc<std::sync::atomic::AtomicUsize>) -> Self {
        live.fetch_add(1, Ordering::SeqCst);
        Self {
            live: Arc::clone(live),
            link: None,
            selector: None,
            serial: None,
        }
    }

    /// On `link`, with the address or serial it reopens by.
    fn on(
        live: &Arc<std::sync::atomic::AtomicUsize>,
        link: Link,
        selector: Option<&'static str>,
        serial: Option<&'static str>,
    ) -> Self {
        let mut dropout = Self::open(live);
        dropout.link = Some(link);
        dropout.selector = selector;
        dropout.serial = serial;
        dropout
    }
}

impl Drop for Dropout {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Transport for Dropout {
    fn link(&self) -> Option<Link> {
        self.link
    }

    fn write(&self, _data: &[u8]) -> dmm_lib::error::Result<()> {
        Ok(())
    }
    fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> dmm_lib::error::Result<usize> {
        Err(dmm_lib::error::Error::LinkLost)
    }
    fn bluetooth_selector(&self) -> Option<&str> {
        self.selector
    }

    fn cable_serial(&self) -> Option<&str> {
        self.serial
    }
}

fn thread_context(
    msg_tx: mpsc::Sender<DmmMessage>,
    ctrl_rx: mpsc::Receiver<ThreadControl>,
    cmd_rx: mpsc::Receiver<RemoteCommand>,
) -> ThreadContext {
    ThreadContext {
        msg_tx,
        ctrl_rx,
        cmd_rx,
        ctx: crate::app::styled_context(),
        selected: None,
        query_name: false,
        sample_interval_ms: 10,
        simulated: false,
        reconnect_interval: Duration::from_millis(10),
        reconnect_limit: RECONNECT_LIMIT,
        stop_flag: Arc::new(AtomicBool::new(false)),
        wake: Arc::default(),
        frame_asked: Arc::default(),
        reopen: None,
        after: None,
    }
}

/// The acquisition thread carries its name, for a debugger and a panic
/// message.
#[test]
fn the_acquisition_thread_is_named() {
    let (msg_tx, _msg_rx) = mpsc::channel();
    let (_ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    type Opened = dmm_lib::error::Result<(dmm_lib::Dmm<Box<dyn Transport>>, Option<Detected>)>;
    let (name_tx, name_rx) = mpsc::channel();
    spawn_acquisition(
        move |_: Option<&ReopenPin>| -> Opened {
            let _ = name_tx.send(std::thread::current().name().map(str::to_owned));
            Err(dmm_lib::error::Error::Cancelled)
        },
        thread_context(msg_tx, ctrl_rx, cmd_rx),
    );
    let name = name_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the open runs");
    assert_eq!(name.as_deref(), Some("acquisition"));
}

/// A command queued while the link was down is dropped once it is back:
/// it names a dial position, or a model, the reopened link may not have.
/// Sent, this one would come back refused.
#[test]
fn a_command_queued_across_a_reconnect_is_dropped() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let open_live = Arc::clone(&live);
    let open_fn = move |_: Option<&ReopenPin>| match opens.fetch_add(1, Ordering::SeqCst) {
        0 => {
            dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)()).map(|d| (d, None))
        }
        1 => {
            // Pressed while the thread is retrying the link.
            let _ = cmd_tx.send(RemoteCommand::Named("no-such-command"));
            dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)()).map(|d| (d, None))
        }
        _ => {
            let _ = done_tx.send(());
            Err(dmm_lib::error::Error::Timeout)
        }
    };
    let thread = std::thread::spawn(move || {
        run_device_thread(open_fn, thread_context(msg_tx, ctrl_rx, cmd_rx))
    });
    done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the thread reconnects twice");
    drop(ctrl_tx);
    thread.join().unwrap();
    assert!(
        !msg_rx
            .try_iter()
            .any(|m| matches!(m, DmmMessage::CommandFailed { .. })),
        "the queued command reached the reopened link"
    );
}

/// A Bluetooth transport disconnects its peripheral when dropped, so a
/// reconnect that opened the new link before dropping the old one cut
/// the link it had just brought up. The old one has to be gone by the
/// time the opener runs again.
#[test]
fn a_reconnect_releases_the_old_link_before_opening_a_new_one() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (seen_tx, seen_rx) = mpsc::channel();
    let (msg_tx, _msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let open_live = Arc::clone(&live);
    let open_fn = move |_: Option<&ReopenPin>| {
        if opens.fetch_add(1, Ordering::SeqCst) > 0 {
            let _ = seen_tx.send(open_live.load(Ordering::SeqCst));
            return Err(dmm_lib::error::Error::Timeout);
        }
        dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)()).map(|d| (d, None))
    };
    let thread = std::thread::spawn(move || {
        run_device_thread(open_fn, thread_context(msg_tx, ctrl_rx, cmd_rx))
    });
    let open_at_reopen = seen_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the thread reconnects");
    drop(ctrl_tx);
    thread.join().unwrap();
    assert_eq!(open_at_reopen, 0, "the old link was still open");
}

/// The reconnect wait records a pause and a new interval, runs to its
/// deadline all the same, and ends at once when the UI hangs up.
#[test]
fn the_reconnect_wait_records_control_and_ends_on_a_hang_up() {
    let interval = Duration::from_millis(50);
    let (tx, rx) = mpsc::channel();
    tx.send(ThreadControl::SetPaused(true)).unwrap();
    tx.send(ThreadControl::SetInterval(2000)).unwrap();
    let (mut paused, mut tick) = (false, Duration::ZERO);
    let start = Instant::now();
    assert!(wait_to_reconnect(&rx, interval, &mut paused, &mut tick));
    assert!(start.elapsed() >= interval);
    assert!(paused);
    assert_eq!(tick, Duration::from_millis(2000));

    drop(tx);
    assert!(!wait_to_reconnect(
        &rx,
        Duration::from_secs(60),
        &mut paused,
        &mut tick
    ));
}

/// A Pause clicked while reconnecting is recorded without cutting the
/// wait short: each click used to start an attempt at once.
#[test]
fn control_messages_leave_the_reconnect_wait_whole() {
    let interval = Duration::from_millis(200);
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (opened_tx, opened_rx) = mpsc::channel();
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let open_fn = move |_: Option<&ReopenPin>| {
        if opens.fetch_add(1, Ordering::SeqCst) > 0 {
            // Stamped here, as the attempt starts, so load on the test
            // thread can't make two look closer than they were.
            let _ = opened_tx.send(Instant::now());
            return Err(dmm_lib::error::Error::Timeout);
        }
        dmm_lib::Dmm::new(Dropout::open(&live), (entry.new_protocol)()).map(|d| (d, None))
    };
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    thread_ctx.reconnect_interval = interval;
    let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));
    let mut attempts = Vec::new();
    while attempts.len() < 3 {
        // Each Reconnecting goes out just before the wait.
        let waiting = next_of(&msg_rx, Duration::from_secs(10), |m| {
            matches!(m, DmmMessage::Reconnecting { .. }).then_some(())
        });
        waiting.expect("the thread reconnects");
        for paused in [true, false, true] {
            ctrl_tx.send(ThreadControl::SetPaused(paused)).unwrap();
        }
        attempts.push(
            opened_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("an attempt follows the wait"),
        );
    }
    drop(ctrl_tx);
    thread.join().unwrap();
    for pair in attempts.windows(2) {
        let gap = pair[1].saturating_duration_since(pair[0]);
        assert!(gap >= interval, "attempts {gap:?} apart");
    }
}

/// The same across threads: a thread stopped mid-open (Disconnect, Cancel
/// or Stop retrying during a slow Bluetooth connect) drops its link
/// straight after that open, without reporting it, so the next Connect's
/// thread opens only after.
#[test]
fn a_new_thread_opens_after_the_stopped_one_lets_go() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (first_tx, first_rx) = mpsc::channel();
    let (first_ctrl_tx, first_ctrl_rx) = mpsc::channel();
    let (_first_cmd_tx, first_cmd_rx) = mpsc::channel();
    let first_ctx = thread_context(first_tx, first_ctrl_rx, first_cmd_rx);
    let first_stop = Arc::clone(&first_ctx.stop_flag);
    let first_live = Arc::clone(&live);
    let gate = std::sync::Mutex::new(gate_rx);
    let (opening_tx, opening_rx) = mpsc::channel();
    let first = std::thread::spawn(move || {
        run_device_thread(
            move |_| {
                let _ = opening_tx.send(());
                let _ = gate.lock().unwrap().recv();
                dmm_lib::Dmm::new(Dropout::open(&first_live), (entry.new_protocol)())
                    .map(|d| (d, None))
            },
            first_ctx,
        )
    });
    // Stopped while its open blocks, as Disconnect does.
    opening_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the first thread opens");
    first_stop.store(true, Ordering::Relaxed);
    drop(first_ctrl_tx);

    let (seen_tx, seen_rx) = mpsc::channel();
    let (second_tx, _second_rx) = mpsc::channel();
    let (second_ctrl_tx, second_ctrl_rx) = mpsc::channel();
    let (_second_cmd_tx, second_cmd_rx) = mpsc::channel();
    let mut second_ctx = thread_context(second_tx, second_ctrl_rx, second_cmd_rx);
    second_ctx.after = Some(first_rx);
    let second_live = Arc::clone(&live);
    let second = std::thread::spawn(move || {
        run_device_thread(
            move |_| {
                let _ = seen_tx.send(second_live.load(Ordering::SeqCst));
                Err::<(dmm_lib::Dmm<Dropout>, _), _>(dmm_lib::error::Error::Timeout)
            },
            second_ctx,
        )
    });
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        seen_rx.try_recv().is_err(),
        "opened while the first was opening"
    );
    gate_tx.send(()).unwrap();
    let open_at_second = seen_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the second thread opens");
    first.join().unwrap();
    drop(second_ctrl_tx);
    second.join().unwrap();
    assert_eq!(open_at_second, 0, "the first thread's link was still open");
}

/// A thread stopped while its open ran drops the link it got without
/// asking the meter's name (which beeps) or reporting `Connected`.
#[test]
fn a_thread_stopped_mid_open_drops_the_link_unreported() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let (msg_tx, msg_rx) = mpsc::channel();
    let (_ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    thread_ctx.query_name = true;
    let stop = Arc::clone(&thread_ctx.stop_flag);
    let open_live = Arc::clone(&live);
    run_device_thread(
        move |_| {
            stop.store(true, Ordering::Relaxed);
            dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)()).map(|d| (d, None))
        },
        thread_ctx,
    );
    assert!(
        !msg_rx
            .try_iter()
            .any(|m| matches!(m, DmmMessage::Connected(_))),
        "reported a session that was stopped"
    );
    assert_eq!(live.load(Ordering::SeqCst), 0, "the link stayed open");
}

/// Stopped while a reconnect's open brings a link up, the thread drops
/// it unreported, as it does the first open's.
#[test]
fn a_thread_stopped_mid_reopen_drops_the_link_unreported() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let (msg_tx, msg_rx) = mpsc::channel();
    let (_ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    // Bounds a thread that would go on past the stop.
    thread_ctx.reconnect_limit = Duration::from_secs(2);
    let stop = Arc::clone(&thread_ctx.stop_flag);
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let open_live = Arc::clone(&live);
    run_device_thread(
        move |_| {
            if opens.fetch_add(1, Ordering::SeqCst) == 1 {
                stop.store(true, Ordering::Relaxed);
            }
            // Each link drops at its first read.
            dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)()).map(|d| (d, None))
        },
        thread_ctx,
    );
    let connected = msg_rx
        .try_iter()
        .filter(|m| matches!(m, DmmMessage::Connected(_)))
        .count();
    assert_eq!(connected, 1, "the reopened link was reported");
    assert_eq!(live.load(Ordering::SeqCst), 0, "the link stayed open");
}

/// A reconnect's open called off by the stop flag ends the thread there,
/// with no further attempt.
#[test]
fn a_reopen_called_off_ends_the_reconnect() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let (msg_tx, msg_rx) = mpsc::channel();
    let (_ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    thread_ctx.reconnect_limit = Duration::from_millis(500);
    let stop = Arc::clone(&thread_ctx.stop_flag);
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let open_live = Arc::clone(&live);
    run_device_thread(
        move |_| {
            if opens.fetch_add(1, Ordering::SeqCst) == 0 {
                return dmm_lib::Dmm::new(Dropout::open(&open_live), (entry.new_protocol)())
                    .map(|d| (d, None));
            }
            stop.store(true, Ordering::Relaxed);
            Err(dmm_lib::error::Error::Cancelled)
        },
        thread_ctx,
    );
    let attempts: Vec<u32> = msg_rx
        .try_iter()
        .filter_map(|m| match m {
            DmmMessage::Reconnecting { attempt, .. } => Some(attempt),
            _ => None,
        })
        .collect();
    assert_eq!(attempts, [1], "an attempt after the stop");
}

/// A frame that won't read keeps the link: reported at the first, then
/// at every 20th, never as a lost link.
#[test]
fn corrupt_frames_are_reported_sparingly_and_keep_the_link() {
    let mut text = dmm_lib::replay::header("ut61eplus", "2026-09-16T10:22:31+02:00", None, None);
    for i in 0..40 {
        let offset = Duration::from_millis(i * 10);
        text.push_str(&dmm_lib::replay::sample_line(
            offset,
            &[0x02, 0x30, 0x20],
            false,
        ));
    }
    let replay = dmm_lib::replay::Replay::parse(&text).expect("a valid replay");
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    thread_ctx.sample_interval_ms = 0;
    let thread = std::thread::spawn(move || {
        run_device_thread(
            move |_| replay.open(dmm_lib::Clock::manual()).map(|dmm| (dmm, None)),
            thread_ctx,
        )
    });
    let mut seen = Vec::new();
    let ended = next_of(&msg_rx, Duration::from_secs(10), |m| {
        let kind = match m {
            DmmMessage::Ended => return Some(()),
            DmmMessage::Connected(_) => "connected",
            DmmMessage::BadFrame(_) => "bad frame",
            DmmMessage::Disconnected(_) => "disconnected",
            _ => "other",
        };
        seen.push(kind);
        None
    });
    drop(ctrl_tx);
    thread.join().unwrap();
    assert!(ended.is_some(), "the recording did not end: {seen:?}");
    assert_eq!(seen, ["connected", "bad frame", "bad frame", "bad frame"]);
}

/// An open the stop flag called off is the thread being stopped, not a
/// failure: nothing reaches the UI as an error.
#[test]
fn an_open_called_off_is_not_reported() {
    let (msg_tx, msg_rx) = mpsc::channel();
    let (_ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    let stop = Arc::clone(&thread_ctx.stop_flag);
    run_device_thread(
        move |_| -> dmm_lib::error::Result<(dmm_lib::Dmm<Dropout>, Option<Detected>)> {
            stop.store(true, Ordering::Relaxed);
            Err(dmm_lib::error::Error::Cancelled)
        },
        thread_ctx,
    );
    assert!(
        !msg_rx
            .try_iter()
            .any(|m| matches!(m, DmmMessage::Failed(..) | DmmMessage::BadFrame(_))),
        "reported an open it stopped itself"
    );
}

/// A replay's session names the link its file was recorded over: the
/// playback has no cable or radio of its own, and the status line and a
/// re-export both take the link from `Connected`.
#[test]
fn a_replay_connects_on_its_recorded_link() {
    let mut text = dmm_lib::replay::header(
        "ut61eplus",
        "2026-09-16T10:22:31+02:00",
        Some("UT61E+"),
        Some(Link::Bluetooth),
    );
    let dcv = [
        0x02, 0x31, 0x20, 0x20, 0x34, 0x2E, 0x30, 0x30, 0x30, 0x00, 0x08, 0x30, 0x30, 0x30,
    ];
    text.push_str(&dmm_lib::replay::sample_line(Duration::ZERO, &dcv, false));
    let replay = dmm_lib::replay::Replay::parse(&text).expect("a valid replay");
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        run_device_thread(
            move |_| replay.open(dmm_lib::Clock::manual()).map(|dmm| (dmm, None)),
            thread_context(msg_tx, ctrl_rx, cmd_rx),
        )
    });
    let first = msg_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the replay connects");
    drop(ctrl_tx);
    thread.join().unwrap();
    let DmmMessage::Connected(meter) = first else {
        panic!("the replay did not connect");
    };
    assert_eq!(meter.link, Some(Link::Bluetooth), "its recorded link");
    // Named from the file, though the context doesn't ask the meter.
    assert_eq!(meter.name.as_deref(), Some("UT61E+"));
}

/// A lost Bluetooth link is reopened at its own adapter's address, with
/// no scan for others. That open fails with a Bluetooth error while the
/// adapter is off — a Configuration kind, which must still be retried
/// and shown as reconnecting rather than end the session in an error.
#[test]
fn a_lost_bluetooth_link_is_retried_at_its_address() {
    const ADDRESS: &str = "12:34:56:78:9A:BC";
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (seen_tx, seen_rx) = mpsc::channel();
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let timeout = || {
        dmm_lib::error::Error::Bluetooth(dmm_lib::error::BluetoothIssue::Stack(
            "connection timed out".to_string(),
        ))
    };
    assert_eq!(timeout().kind(), ErrorKind::Configuration);
    let open_fn = move |pin: Option<&ReopenPin>| {
        if opens.fetch_add(1, Ordering::SeqCst) > 0 {
            let adapter = pin.and_then(|pin| pin.options(None).adapter.map(str::to_owned));
            let _ = seen_tx.send(adapter);
            return Err(timeout());
        }
        let link = Dropout::on(&live, Link::Bluetooth, Some(ADDRESS), None);
        dmm_lib::Dmm::new(link, (entry.new_protocol)()).map(|d| (d, None))
    };
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    thread_ctx.reopen = Some(reopen_source(Some(entry), || {
        panic!("nothing to count over Bluetooth")
    }));
    let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));
    let reopens: Vec<Option<String>> = (0..2)
        .map(|_| {
            seen_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("the thread keeps reconnecting")
        })
        .collect();
    drop(ctrl_tx);
    thread.join().unwrap();
    assert_eq!(
        reopens,
        [Some(ADDRESS.to_string()), Some(ADDRESS.to_string())]
    );
    let messages: Vec<DmmMessage> = msg_rx.try_iter().collect();
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, DmmMessage::Failed(..) | DmmMessage::BadFrame(_))),
        "a failed reconnect ended in an error notice"
    );
    assert!(messages.iter().any(|m| matches!(
        m,
        DmmMessage::Reconnecting {
            attempt: 2,
            last_error: Some(_),
            waiting_for_own_cable: false,
        }
    )));
}

/// A link that stays down past the limit ends the thread, with what the
/// last attempt found, rather than retrying for as long as the app runs.
#[test]
fn a_link_down_past_the_limit_ends_the_thread() {
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (msg_tx, msg_rx) = mpsc::channel();
    let (_ctrl_tx, ctrl_rx) = mpsc::channel();
    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let opens = std::sync::atomic::AtomicUsize::new(0);
    let entry = dmm_lib::protocol::registry::find_device("ut61eplus").expect("registry");
    let open_fn = move |_: Option<&ReopenPin>| {
        if opens.fetch_add(1, Ordering::SeqCst) > 0 {
            return Err(dmm_lib::error::Error::Timeout);
        }
        dmm_lib::Dmm::new(Dropout::open(&live), (entry.new_protocol)()).map(|d| (d, None))
    };
    let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
    // Room for a second attempt on a slow timer.
    thread_ctx.reconnect_limit = Duration::from_millis(300);
    // Ends on its own: the UI's channels stay open.
    std::thread::spawn(move || run_device_thread(open_fn, thread_ctx))
        .join()
        .unwrap();
    let messages: Vec<DmmMessage> = msg_rx.try_iter().collect();
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, DmmMessage::Reconnecting { attempt: 2, .. })),
        "it retried before the limit"
    );
    assert!(matches!(
        messages.last(),
        Some(DmmMessage::GaveUp(Some(dmm_lib::error::Error::Timeout)))
    ));
}

/// A reopen source with no flag on a machine where `listed` is plugged in.
fn reopen_source(
    device: Option<&'static registry::SelectableDevice>,
    listed: impl Fn() -> Vec<dmm_lib::DeviceInfo> + Send + 'static,
) -> ReopenSource {
    ReopenSource {
        device,
        adapter: None,
        bluetooth: true,
        listed: Box::new(listed),
    }
}

fn cable(path: &str, serial: Option<&str>) -> dmm_lib::DeviceInfo {
    dmm_lib::DeviceInfo {
        path: path.to_owned(),
        product: None,
        serial: serial.map(str::to_owned),
        transport: "CP2110",
        not_heard: false,
    }
}

/// A session on a cable whose link drops at the first read. [`run`](Self::run).
struct Session {
    serial: Option<&'static str>,
    adapter: Option<&'static str>,
    /// What is plugged in at each look, the first being the first open's;
    /// the last repeats.
    looks: Vec<Vec<dmm_lib::DeviceInfo>>,
    /// The reopens to see before hanging up; with none, the session has to
    /// end by itself.
    reopens: usize,
    /// What reopen `n` does: a link with this serial, or a failure.
    reopened: fn(usize) -> dmm_lib::error::Result<Option<&'static str>>,
}

/// What one reopen was asked to open.
#[derive(Debug, PartialEq)]
struct Reopened {
    adapter: Option<String>,
    bluetooth: bool,
    /// How many looks at the bus came before it.
    looks: usize,
}

impl Session {
    fn on_cable(serial: Option<&'static str>, looks: Vec<Vec<dmm_lib::DeviceInfo>>) -> Self {
        Self {
            serial,
            adapter: None,
            looks,
            reopens: 0,
            reopened: |_| Err(dmm_lib::error::Error::Timeout),
        }
    }

    /// Run it until it refuses or has reopened enough: the reopens and the
    /// messages it sent.
    fn run(self) -> (Vec<Reopened>, Vec<DmmMessage>) {
        let Self {
            serial,
            adapter,
            looks,
            reopens,
            reopened,
        } = self;
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (seen_tx, seen_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        let (ctrl_tx, ctrl_rx) = mpsc::channel();
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let looked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let entry = registry::find_device("ut61eplus").expect("registry");
        let looked_at_open = Arc::clone(&looked);
        let open_fn = move |pin: Option<&ReopenPin>| {
            let link_serial = match opens.fetch_add(1, Ordering::SeqCst).checked_sub(1) {
                None => serial,
                Some(reopen) => {
                    let options = pin.expect("a reopen has a pin").options(None);
                    let _ = seen_tx.send(Reopened {
                        adapter: options.adapter.map(str::to_owned),
                        bluetooth: options.bluetooth,
                        looks: looked_at_open.load(Ordering::SeqCst),
                    });
                    reopened(reopen)?
                }
            };
            let link = Dropout::on(&live, Link::UsbCable, None, link_serial);
            dmm_lib::Dmm::new(link, (entry.new_protocol)()).map(|d| (d, None))
        };
        let mut thread_ctx = thread_context(msg_tx, ctrl_rx, cmd_rx);
        let last = std::sync::Mutex::new(Vec::new());
        let looks = std::sync::Mutex::new(looks.into_iter());
        let mut source = reopen_source(Some(entry), move || {
            looked.fetch_add(1, Ordering::SeqCst);
            let mut last = last.lock().unwrap();
            if let Some(next) = looks.lock().unwrap().next() {
                *last = next;
            }
            last.clone()
        });
        source.adapter = adapter.map(str::to_owned);
        thread_ctx.reopen = Some(source);
        let thread = std::thread::spawn(move || run_device_thread(open_fn, thread_ctx));

        // One deadline: messages keep coming every reconnect interval, so a
        // session that never refuses would outrun a per-message timeout.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let left = || {
            deadline
                .checked_duration_since(std::time::Instant::now())
                .unwrap_or_default()
        };
        let mut seen = Vec::new();
        while seen.len() < reopens {
            match seen_rx.recv_timeout(left()) {
                Ok(reopen) => seen.push(reopen),
                Err(_) => panic!("{} of {reopens} reopens came", seen.len()),
            }
        }
        let mut messages = Vec::new();
        // With no reopen to wait for, the thread ends by itself: hanging up
        // first would stop it before its link dropped.
        while reopens == 0 && refused(&messages).is_none() {
            messages.push(msg_rx.recv_timeout(left()).expect("the session refuses"));
        }
        drop(ctrl_tx);
        thread.join().unwrap();
        seen.extend(seen_rx.try_iter());
        messages.extend(msg_rx.try_iter());
        (seen, messages)
    }
}

fn at_open(messages: &[DmmMessage]) -> Option<(SeveralCables, bool)> {
    messages.iter().find_map(|m| match m {
        DmmMessage::CablesAtOpen {
            several,
            reconnects,
        } => Some((*several, *reconnects)),
        _ => None,
    })
}

/// The first open says what it found beside it, once, either way: a
/// reopen isn't a new choice of cable.
#[test]
fn the_first_open_says_when_other_cables_were_there_to_take() {
    let two = SeveralCables { count: 2 };
    let nameless = vec![vec![cable("a", None), cable("b", None)]];
    let (_, messages) = Session::on_cable(None, nameless).run();
    assert_eq!(at_open(&messages), Some((two, false)));

    let session = Session {
        reopens: 2,
        reopened: |_| Ok(Some("S1")),
        ..Session::on_cable(
            Some("S1"),
            vec![vec![cable("a", Some("S1")), cable("b", Some("S2"))]],
        )
    };
    let (_, messages) = session.run();
    assert_eq!(at_open(&messages), Some((two, true)));
    let said = messages
        .iter()
        .filter(|m| matches!(m, DmmMessage::CablesAtOpen { .. }))
        .count();
    assert_eq!(said, 1, "said again at a reopen");
}

/// One cable, or one the user named, has nothing to say.
#[test]
fn a_lone_or_named_cable_says_nothing_at_the_first_open() {
    let session = Session {
        reopens: 1,
        ..Session::on_cable(Some("S1"), vec![vec![cable("a", Some("S1"))]])
    };
    assert_eq!(at_open(&session.run().1), None);
    let session = Session {
        adapter: Some("S1"),
        reopens: 1,
        ..Session::on_cable(
            Some("S1"),
            vec![vec![cable("a", Some("S1")), cable("b", Some("S2"))]],
        )
    };
    assert_eq!(at_open(&session.run().1), None);
}

fn refused(messages: &[DmmMessage]) -> Option<SeveralCables> {
    messages.iter().find_map(|m| match m {
        DmmMessage::SeveralCables(several) => Some(*several),
        _ => None,
    })
}

/// Two cables that can't be told apart at the first open: the session
/// ends with its link, with no reopen that could be the other meter.
#[test]
fn a_session_opened_beside_a_cable_it_cant_be_told_from_ends_with_its_link() {
    let two = vec![vec![cable("a", None), cable("b", None)]];
    let (reopens, messages) = Session::on_cable(None, two).run();
    assert_eq!(reopens, []);
    assert_eq!(refused(&messages), Some(SeveralCables { count: 2 }));
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, DmmMessage::Disconnected(_))),
        "the link's loss is marked as for any other"
    );
}

/// A serial of its own brings the cable back by it, beside any other, and
/// a cable session stays off the radio.
#[test]
fn a_cable_with_a_serial_of_its_own_reopens_by_it_and_off_the_radio() {
    let two = vec![vec![cable("a", Some("S1")), cable("b", Some("S2"))]];
    let session = Session {
        reopens: 2,
        ..Session::on_cable(Some("S1"), two)
    };
    let (reopens, messages) = session.run();
    assert_eq!(reopens[0].adapter.as_deref(), Some("S1"));
    assert!(!reopens[0].bluetooth);
    assert_eq!(refused(&messages), None);
}

/// A lone cable with no serial reopens on what's there, off the radio.
#[test]
fn a_lone_cable_with_no_serial_reopens_unpinned() {
    let session = Session {
        reopens: 1,
        ..Session::on_cable(None, vec![vec![cable("a", None)]])
    };
    let (reopens, _) = session.run();
    assert_eq!(reopens[0].adapter, None);
    assert!(!reopens[0].bluetooth);
}

/// The pin is the first open's for the whole session: the cable a reopen
/// lands on doesn't choose another.
#[test]
fn a_session_keeps_its_pin_across_reopens() {
    let session = Session {
        reopens: 2,
        reopened: |reopen| match reopen {
            0 => Ok(Some("S2")),
            _ => Err(dmm_lib::error::Error::Timeout),
        },
        ..Session::on_cable(None, vec![vec![cable("a", Some("S2"))]])
    };
    let (reopens, messages) = session.run();
    assert_eq!(reopens[0].adapter, None);
    assert_eq!(reopens[1].adapter, None, "chose a pin at the reopen");
    assert_eq!(
        messages
            .iter()
            .filter(|m| matches!(m, DmmMessage::Connected(_)))
            .count(),
        2,
        "the reopen connected"
    );
}

/// Its cable out, a pinned session's error reads as the cable being out:
/// the user named no adapter, and shouldn't be shown a serial for one.
#[test]
fn a_pinned_cable_out_is_shown_as_the_cable_being_out() {
    let session = Session {
        reopens: 2,
        reopened: |_| Err(dmm_lib::error::Error::AdapterNotFound("S1".to_owned())),
        ..Session::on_cable(Some("S1"), vec![vec![cable("a", Some("S1"))]])
    };
    let (_, messages) = session.run();
    let shown = messages.iter().find_map(|m| match m {
        DmmMessage::Reconnecting {
            last_error: Some(error),
            ..
        } => Some(error),
        _ => None,
    });
    assert!(
        matches!(shown, Some(dmm_lib::error::Error::NoTransportFound { .. })),
        "{shown:?}"
    );
}

/// A second cable found mid-session holds the attempt, with no open that
/// could take it, and ends the session on the next.
#[test]
fn a_second_cable_found_at_the_reopen_ends_the_session_without_opening() {
    let looks = vec![
        vec![cable("a", None)],
        vec![cable("a", None), cable("b", None)],
    ];
    let (reopens, messages) = Session::on_cable(None, looks).run();
    assert_eq!(reopens, []);
    assert_eq!(refused(&messages), Some(SeveralCables { count: 2 }));
}

/// A replacement cable isn't opened: the session says it's waiting, and
/// opens again only when its own is back.
#[test]
fn a_replacement_cable_waits_without_opening_it() {
    let looks = vec![
        vec![cable("a", Some("S1"))],
        vec![cable("b", Some("S2"))],
        vec![cable("b", Some("S2"))],
        vec![cable("c", Some("S1")), cable("b", Some("S2"))],
    ];
    let session = Session {
        reopens: 1,
        ..Session::on_cable(Some("S1"), looks)
    };
    let (reopens, messages) = session.run();
    assert_eq!(reopens[0].adapter.as_deref(), Some("S1"));
    assert_eq!(reopens[0].looks, 4, "opened on a look without its cable");
    assert!(messages.iter().any(|m| matches!(
        m,
        DmmMessage::Reconnecting {
            waiting_for_own_cable: true,
            ..
        }
    )));
}

/// The user's `--adapter` is taken at its word beside other cables.
#[test]
fn a_session_with_an_adapter_setting_is_not_refused() {
    let session = Session {
        adapter: Some("/dev/hidraw3"),
        reopens: 1,
        ..Session::on_cable(None, vec![vec![cable("a", None), cable("b", None)]])
    };
    let (reopens, messages) = session.run();
    assert_eq!(reopens[0].adapter.as_deref(), Some("/dev/hidraw3"));
    assert_eq!(refused(&messages), None);
}
