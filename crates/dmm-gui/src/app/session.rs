//! What the session holds from its readings, and what starts it again or
//! breaks it: Clear, another meter answering, a stretch without readings, the
//! spacing its gaps are judged by, and the buffer's bound.

use dmm_lib::protocol::registry;
use dmm_shared::tr;
use log::info;

use super::App;
use super::connection::ThreadControl;
use super::toast::Toast;
use crate::settings::format_sample_count;

impl App {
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
    pub(super) fn start_new_source(&mut self) {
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
            worker.control(ThreadControl::SetInterval(ms));
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::connection::test_support::{
        DC, app, connected, connected_app, deliver_readings, reading, toast_text,
    };
    use crate::app::connection::{ConnectedMeter, DmmMessage};
    use crate::app::test_support::test_app;
    use dmm_lib::measurement::MeasuredValue;
    use dmm_lib::protocol::Stability;
    use std::sync::Arc;
    use std::time::Instant;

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
}
