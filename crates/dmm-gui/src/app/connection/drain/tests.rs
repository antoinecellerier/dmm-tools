use super::*;
use crate::app::connection::test_support::{
    AC, DC, app, connected, connected_app, deliver_readings, modes, reading,
};
use crate::app::connection::{ConnectionState, Worker};
use crate::app::connection_issue::NoticeKind;
use crate::app::test_support::test_app;
use crate::app::toast::ToastKind;
use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
            "# dmm-replay 1\n# device: ut61eplus\n# recorded: 2026-09-02T10:00:00Z\n".to_string();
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
    let mut app = crate::app::test_support::test_app();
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
        command_failed_toast(&l10n, &mode, &refused, None).ends_with(". Check the dial position.")
    );
    // A button press is no switch: its words stand alone.
    let hold = RemoteCommand::Named("hold");
    assert!(!command_failed_toast(&l10n, &hold, &refused, None).contains("dial"));
    // A reason that says what to do gets no dial advice beside it.
    let locked = Error::CommandRejected(Rejected::MinMaxLocksRange);
    assert!(!command_failed_toast(&l10n, &range, &locked, None).contains("dial"));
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
