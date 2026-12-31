//! Placing markers on readings and keeping them: `N` and `Ctrl+N`, the plot's
//! menu and a click on a marker's flag, what a `--replay` file puts back, and
//! how long a marker lasts. Its row and note are the log's ([`super::recording_log`]).

use super::recording_log::{NoteEdit, log_line};
use super::toast::Toast;
use super::{App, BigMeterMode};
use crate::settings::Panel;
use dmm_shared::tr;
use std::time::Instant;

impl App {
    /// `N`, or with `write_note` `Ctrl+N`: mark the reading on screen.
    ///
    /// The reading on screen rather than the moment of the key press: paused
    /// or disconnected, that reading is the moment the user is looking at.
    pub(super) fn add_marker(&mut self, write_note: bool) {
        let Some(m) = self.last_measurement.as_ref() else {
            self.toasts
                .push(Toast::info(tr!(self.l10n, "markers-no-reading")));
            return;
        };
        let (at, reading) = (m.timestamp, log_line(&self.l10n, m));
        self.mark_reading(at, reading, write_note);
    }

    /// Mark the reading taken at `at`, which `reading` shows; with
    /// `write_note`, put the cursor in its note, the one already there if the
    /// reading has a marker.
    ///
    /// A reading neither the graph nor the buffer holds any more — cleared,
    /// or gone with a graph restart while the plot's menu was open — gets no
    /// marker: the next frame's trim would take it away unseen.
    pub(super) fn mark_reading(&mut self, at: Instant, reading: String, write_note: bool) {
        if !reading_held(&self.graph, &self.capture.recording, at) {
            self.toasts
                .push(Toast::info(tr!(self.l10n, "markers-no-reading")));
            return;
        }
        // The reading's own wall time where the buffer holds it; a point
        // only the graph still has maps through the session clock.
        let wall_time = self
            .capture
            .recording
            .sample_at(at)
            .map(|s| s.wall_time)
            .unwrap_or_else(|| self.clock.wall_time_for(at));
        let (number, added) = match self.markers.add(at, wall_time, reading) {
            Ok(number) => (number, true),
            // Ctrl+N opens the note already there.
            Err(number) if write_note => (number, false),
            Err(number) => {
                self.toasts.push(Toast::info(tr!(
                    self.l10n,
                    "markers-already-marked",
                    number = number
                )));
                return;
            }
        };
        match self.where_notes_are_written() {
            None if write_note => self.marker_list.focus = Some(number),
            None => {}
            Some(hidden) => {
                let text = if added {
                    tr!(
                        self.l10n,
                        "markers-added",
                        number = number,
                        hidden = hidden.key()
                    )
                } else {
                    tr!(
                        self.l10n,
                        "markers-already-marked-hidden",
                        number = number,
                        hidden = hidden.key()
                    )
                };
                self.toasts.push(Toast::info(text));
            }
        }
    }

    /// The plot's menu asked for a marker on the reading taken at `at`, of
    /// `value` on the trace.
    pub(super) fn mark_from_graph(&mut self, at: Instant, value: f64) {
        // The sample's line when the buffer has it; otherwise all the
        // graph knows, its trace's value — without the meter's own
        // digits, its flags or its sub-values.
        let reading = match self.capture.recording.sample_at(at) {
            Some(s) => log_line(&self.l10n, &s.measurement),
            None => format!(
                "{:>10} {}",
                format!("{value:.prec$}", prec = self.graph.decimals(true)),
                self.graph.plotted_unit()
            ),
        };
        self.mark_reading(at, reading, true);
    }

    /// What the graph asked of the markers this frame: the note of a flag
    /// that was clicked.
    pub(super) fn take_clicked_marker(&mut self) {
        if let Some(number) = self.graph.take_clicked_marker() {
            self.open_marker_note(number);
        }
    }

    /// A marker's flag was clicked on the graph: put the cursor in its note,
    /// or say how to bring back the panel it is written in.
    pub(super) fn open_marker_note(&mut self, number: u32) {
        match self.where_notes_are_written() {
            None => self.marker_list.focus = Some(number),
            Some(hidden) => {
                let text = tr!(self.l10n, "markers-note-hidden", hidden = hidden.key());
                self.toasts.push(Toast::info(text));
            }
        }
    }

    /// `None` while the Recording panel is on screen; otherwise what hides
    /// it, where notes are written.
    fn where_notes_are_written(&self) -> Option<NotesHidden> {
        if self.big_meter_mode != BigMeterMode::Off {
            Some(NotesHidden::BigMeter)
        } else if !self.settings.shows(Panel::Recording) {
            Some(NotesHidden::Recording)
        } else {
            None
        }
    }

    /// Drop the markers whose readings have left both the graph and the
    /// sample buffer. Every frame, after the new readings are in.
    ///
    /// Each reading is looked up in both rather than cut at one point: what
    /// the two hold together need not be one stretch of time — a stopped
    /// recording, then a graph restarted long after it.
    pub(super) fn trim_markers(&mut self) {
        let (graph, recording) = (&self.graph, &self.capture.recording);
        self.markers.retain(|at| reading_held(graph, recording, at));
        // The row whose note ends its edit is gone too, so the edit ends here.
        let markers = &self.markers;
        let gone = |edit: &mut NoteEdit| markers.get(edit.number).is_none();
        if let Some(edit) = self.marker_list.editing.take_if(gone) {
            self.marker_list.refollow |= edit.following;
        }
    }

    /// Put the `--replay` file's next marker on `m` when it is due
    /// (`ReplayMarker::is_due`). One per reading: a second marker due by now
    /// waits for the next reading rather than losing its place to the first.
    pub(super) fn place_replay_marker(&mut self, m: &dmm_lib::measurement::Measurement) {
        let Some((start, _)) = self.clock.wall_origin() else {
            return;
        };
        let Some(elapsed) = m.timestamp.checked_duration_since(start) else {
            return;
        };
        if !self
            .source
            .replay_markers
            .front()
            .is_some_and(|next| next.is_due(elapsed))
        {
            return;
        }
        let Some(next) = self.source.replay_markers.pop_front() else {
            return;
        };
        if !self.markers.insert(
            m.timestamp,
            next.number,
            next.note.clone(),
            m.wall_time,
            log_line(&self.l10n, m),
        ) {
            // A marker the user put on this reading first: this one waits.
            self.source.replay_markers.push_front(next);
        }
    }

    /// Drop the queued `--replay` markers the playback has passed: a Connect
    /// resumes at the newest frame due, and the frames before it never play,
    /// so their markers would pile onto the first readings after it, far
    /// from their own moment. `cadence` spares the frame playback resumes
    /// on.
    pub(super) fn drop_replay_markers_passed(&mut self, cadence: std::time::Duration) {
        let Some((start, _)) = self.clock.wall_origin() else {
            return;
        };
        let resume = self
            .clock
            .now()
            .saturating_duration_since(start)
            .saturating_sub(cadence);
        let before = self.source.replay_markers.len();
        self.source.replay_markers.retain(|m| m.offset >= resume);
        let dropped = before - self.source.replay_markers.len();
        if dropped > 0 {
            log::info!("replay resumed past {dropped} markers; they are left out");
        }
    }

    /// Put the `--replay` file's saved view in place once `m` is at or past
    /// the furthest moment it shows, so its window and cursors land on
    /// readings the graph already holds, and once a reading is plotted: its
    /// Y range and references go back only on the trace they were set on.
    pub(super) fn apply_replay_view(&mut self, m: &dmm_lib::measurement::Measurement) {
        let Some((start, _)) = self.clock.wall_origin() else {
            return;
        };
        let due = self.graph.plotted_mode().is_some()
            && self.source.replay_view.as_ref().is_some_and(|(_, reach)| {
                start
                    .checked_add(*reach)
                    .is_some_and(|at| at <= m.timestamp)
            });
        if due && let Some((view, _)) = self.source.replay_view.take() {
            self.graph.apply_view_state(&view, start);
        }
    }
}

/// Why notes cannot be written now: what hides the list they are written
/// in.
#[derive(Debug, Clone, Copy)]
enum NotesHidden {
    BigMeter,
    Recording,
}

impl NotesHidden {
    /// The selector the messages saying so take.
    fn key(self) -> &'static str {
        match self {
            Self::BigMeter => "big-meter",
            Self::Recording => "recording",
        }
    }
}

/// Whether the graph or the sample buffer still holds the reading taken at
/// `at`.
fn reading_held(
    graph: &crate::graph::Graph,
    recording: &crate::recording::Recording,
    at: Instant,
) -> bool {
    graph.holds(at) || recording.holds(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{numbers, secs, send, test_app};
    use crate::recording::Recording;
    use std::time::Duration;

    /// Marking a reading that has a marker, from the log or the graph's
    /// menu, opens the note already there.
    #[test]
    fn marking_a_marked_reading_opens_its_note() {
        let mut app = test_app();
        let at = Instant::now();
        send(&mut app, "DC V", at);
        app.add_marker(false);
        app.mark_reading(at, "1.234 V".into(), true);
        assert_eq!(numbers(&app), [1]);
        assert_eq!(app.marker_list.focus, Some(1));
    }

    /// A reading gone from both stores by the time it is marked — the plot's
    /// menu open across a graph restart — says so rather than adding a
    /// marker the next trim takes away.
    #[test]
    fn marking_a_reading_no_longer_held_says_so() {
        let mut app = test_app();
        let at = Instant::now();
        send(&mut app, "DC V", at);
        send(&mut app, "AC V", at + Duration::from_secs(1));
        app.mark_reading(at, "1.234 V".into(), true);
        assert!(app.markers.is_empty());
        assert_eq!(toast(&app), Some("No reading to mark yet"));
    }

    fn toast(app: &App) -> Option<&str> {
        app.toasts.latest().map(|t| t.message.as_str())
    }

    #[test]
    fn nothing_is_marked_before_a_reading() {
        let mut app = test_app();
        app.add_marker(false);
        assert!(app.markers.is_empty());
        assert_eq!(toast(&app), Some("No reading to mark yet"));
    }

    /// The reading on screen is what gets marked, once.
    #[test]
    fn n_marks_the_reading_on_screen() {
        let mut app = test_app();
        let t0 = Instant::now();
        send(&mut app, "DC V", t0);
        send(&mut app, "DC V", secs(t0, 1));
        app.add_marker(false);
        let m = app.markers.iter().next().expect("a marker");
        assert_eq!((m.number, m.at), (1, secs(t0, 1)));
        // Its log line, as the log shows the sample: the fixture's digits,
        // right-aligned in the value column.
        assert_eq!(m.reading, "     5.678 V");
        assert_eq!(toast(&app), None, "the new row is the feedback");

        app.add_marker(false);
        assert_eq!(numbers(&app), [1]);
        assert_eq!(toast(&app), Some("Marker 1 is already on this reading"));

        // Ctrl+N on the same reading opens the note already there.
        app.toasts.clear();
        app.add_marker(true);
        assert_eq!(numbers(&app), [1]);
        assert_eq!(app.marker_list.focus, Some(1));
        assert_eq!(toast(&app), None);
    }

    /// After Clear there is no reading left to mark, even if one is still
    /// on record somewhere.
    #[test]
    fn nothing_is_marked_after_clear() {
        let mut app = test_app();
        send(&mut app, "DC V", Instant::now());
        app.clear_session();
        app.add_marker(false);
        assert!(app.markers.is_empty());
        assert_eq!(toast(&app), Some("No reading to mark yet"));
    }

    /// With the Recording panel out of view, the toast says where notes are
    /// written.
    #[test]
    fn a_hidden_panel_says_how_to_bring_it_back() {
        let mut app = test_app();
        let t0 = Instant::now();
        send(&mut app, "DC V", t0);
        app.settings.set_shown(Panel::Recording, false);
        app.add_marker(true);
        assert_eq!(
            toast(&app),
            Some("Marker 1 added. Turn on Recording in Settings to add a note.")
        );
        assert_eq!(app.marker_list.focus, None, "no note to focus");

        send(&mut app, "DC V", secs(t0, 1));
        app.big_meter_mode = BigMeterMode::Full;
        app.add_marker(false);
        assert_eq!(
            toast(&app),
            Some("Marker 2 added. Leave big meter mode to add a note.")
        );
    }

    /// With nothing recorded, markers go with the readings the graph drops.
    #[test]
    fn history_markers_go_with_the_graph_restart() {
        let mut app = test_app();
        let t0 = Instant::now();
        send(&mut app, "DC V", t0);
        app.add_marker(false);
        send(&mut app, "AC V", secs(t0, 1));
        assert!(app.markers.is_empty(), "the graph restarted on AC V");
    }

    /// Record empties the sample buffer but the graph keeps its trace, and
    /// the markers on it.
    #[test]
    fn markers_placed_before_record_stay_while_the_graph_holds_them() {
        let mut app = test_app();
        let t0 = Instant::now();
        send(&mut app, "DC V", t0);
        app.add_marker(false);
        app.toggle_recording();
        assert!(app.capture.recording.is_active());
        send(&mut app, "DC V", secs(t0, 1));
        assert_eq!(numbers(&app), [1]);
        assert!(
            app.capture.recording.marked(app.markers.iter()).is_empty(),
            "not in the recording, so not in its export"
        );
        assert!(
            app.capture.recording.unsaved_marker_count(&app.markers) == 0,
            "a marker outside the recording is not the recording's to lose"
        );

        // Clear takes the graph's trace, and the recording never had it.
        app.clear_session();
        app.trim_markers();
        assert!(app.markers.is_empty());
    }

    /// A recording spans the graph's restarts, and so do its markers.
    #[test]
    fn a_recordings_markers_outlive_the_graph_restart() {
        let mut app = test_app();
        let t0 = Instant::now();
        app.toggle_recording();
        send(&mut app, "DC V", t0);
        app.add_marker(false);
        send(&mut app, "AC V", secs(t0, 1));
        assert_eq!(numbers(&app), [1]);
        assert_eq!(app.capture.recording.marked(app.markers.iter()).len(), 1);

        // Discard hands the buffer back to the graph, which no longer
        // holds that reading.
        app.capture.recording.toggle(Instant::now());
        app.capture.recording.discard();
        app.trim_markers();
        assert!(app.markers.is_empty());
    }

    /// A marker or note the recording holds and no file does is asked about
    /// before Record or Discard drops it; one outside the recording is not,
    /// and neither is an edit that ends where the file has it.
    #[test]
    fn a_recordings_marker_changes_count_as_unsaved() {
        let mut app = test_app();
        let t0 = Instant::now();
        send(&mut app, "DC V", t0);
        app.add_marker(false); // on the history, before Record
        app.toggle_recording();
        send(&mut app, "DC V", secs(t0, 1));
        let epoch = app.capture.recording.epoch();
        let saved =
            |app: &App| Recording::marker_keys(&app.capture.recording.marked(app.markers.iter()));
        app.capture.recording.mark_exported(epoch, 1, saved(&app));
        let asks = |app: &App| {
            app.capture.recording.unexported_count() > 0
                || app.capture.recording.unsaved_marker_count(&app.markers) > 0
        };
        assert!(!asks(&app));

        app.markers.iter_mut().next().unwrap().note = "before Record".into();
        assert!(!asks(&app), "marker 1 is on no sample of the recording");

        app.add_marker(false);
        assert!(asks(&app), "a new marker");
        app.markers.remove(2);
        assert!(!asks(&app), "added and deleted: the file has it as it is");

        app.add_marker(false);
        app.capture.recording.mark_exported(epoch, 1, saved(&app));
        app.markers.remove(3);
        assert!(!asks(&app), "deleted since the export: the file has more");
        app.add_marker(false);
        assert!(asks(&app), "a marker added since the export");
        app.capture
            .recording
            .mark_exported(epoch - 1, 1, saved(&app));
        assert!(asks(&app), "a file of an earlier recording saves none");
        app.capture.recording.mark_exported(epoch, 1, saved(&app));
        assert!(!asks(&app));
    }

    /// The two stores together need not hold one stretch of time: a marker
    /// on a reading between a stopped recording and a restarted graph is
    /// held by neither, and goes.
    #[test]
    fn a_marker_between_a_recording_and_a_restarted_graph_goes() {
        let mut app = test_app();
        let t0 = Instant::now();
        app.toggle_recording();
        send(&mut app, "DC V", t0);
        app.toggle_recording(); // stopped: the buffer keeps t0
        send(&mut app, "DC V", secs(t0, 5));
        app.add_marker(false); // on t0 + 5, on the graph only
        assert_eq!(numbers(&app), [1]);
        send(&mut app, "AC V", secs(t0, 9)); // the graph restarts
        assert!(app.markers.is_empty(), "t0 + 5 is in neither store");

        app.add_marker(false);
        assert_eq!(numbers(&app), [1], "the new reading, on the graph");
    }

    /// A click on a marker's flag opens its note, or says how to bring back
    /// the panel notes are written in.
    #[test]
    fn a_flag_click_opens_the_note() {
        let mut app = test_app();
        send(&mut app, "DC V", Instant::now());
        app.add_marker(false);
        app.open_marker_note(1);
        assert_eq!(app.marker_list.focus, Some(1));

        app.marker_list.focus = None;
        app.settings.set_shown(Panel::Recording, false);
        app.open_marker_note(1);
        assert_eq!(app.marker_list.focus, None);
        assert_eq!(
            toast(&app),
            Some("Turn on Recording in Settings to add a note.")
        );
    }

    /// Ctrl+N on a reading already marked opens that marker's note; with
    /// the panel hidden, the toast doesn't claim it was added.
    #[test]
    fn ctrl_n_on_a_marked_reading_says_so() {
        let mut app = test_app();
        send(&mut app, "DC V", Instant::now());
        app.add_marker(false);
        app.big_meter_mode = BigMeterMode::Full;
        app.add_marker(true);
        assert_eq!(
            toast(&app),
            Some("Marker 1 is already on this reading. Leave big meter mode to add a note.")
        );
    }
}
