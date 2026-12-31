//! The reading pipeline: what every reading from the meter goes through —
//! the software transform, the session statistics, the graph, the history
//! and the recording — in that order, and the stores it is kept in.

use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_lib::stats::SeriesStats;
use dmm_lib::transform::Transform;
use dmm_lib::transport::Link;

use super::Connection;
use super::connection::channel::SourceMeter;
use super::plot_input::{PlotInput, Plotted, line_in, resolve_plot_input};
use crate::graph::{Graph, PlotSample};
use crate::recording::Recording;

/// Provenance and column layout the sample buffer is exported with. Taken
/// from the connection the first reading of a recording, or of the history,
/// arrived on — or from an imported file — and kept across disconnect, so a
/// file describes the meter its samples came from rather than whatever is
/// selected at export time.
#[derive(Default)]
pub(super) struct CaptureLayout {
    /// Meter the buffered samples came from. Outlives disconnect so a capture
    /// can still be exported with the right provenance after the meter is
    /// unplugged. Owned for an imported file, which may name a meter the
    /// registry doesn't.
    pub(super) device: Option<std::borrow::Cow<'static, str>>,
    /// Registry id of that meter, for a replay file's `# device:` line, taken
    /// at the same moment and for the same reason as `device`.
    ///
    /// `None` for the mock, whose readings are synthesised rather than decoded
    /// from frames — there is nothing to play back.
    pub(super) device_id: Option<&'static str>,
    /// The name that meter gave for itself, for a replay file's `# model:`
    /// line, which holds what the meter reported. `None` when it gave none.
    pub(super) model: Option<String>,
    /// Whether that meter's protocol was short of verified, for the JSON
    /// export's `experimental` field. Taken alongside `device` and for the
    /// same reason: disconnecting clears the connection's stability, so read
    /// at export time it would mark an unplugged UT181A's readings verified.
    pub(super) experimental: bool,
    /// The link those samples came over, for the replay export's `# link:`
    /// line. Taken alongside `device_id` and for the same reason: a
    /// disconnect clears the connection's link, and a file exported after
    /// unplugging would then claim the cable every unmarked file is read as.
    pub(super) link: Option<Link>,
    /// The poll query the samples answer, from an imported replay's
    /// `# query:` line, for a family that records one. Latched alongside the
    /// rest so a re-export writes the recording's own query, not today's.
    /// `None` for a live session, whose samples answer the current poll.
    pub(super) query: Option<String>,
    /// Sub-value slots the meter itself can fill in the buffered samples,
    /// taken alongside `device` and for the same reason: the CSV column layout has to describe the meter the
    /// samples came from, not whatever is selected at export time.
    pub(super) aux_slots: usize,
    /// Extra sub-value slots the export reserves *after* the meter's own, for
    /// the ones software appends (a transform's `Raw`). Kept apart from
    /// `aux_slots` so `Raw` gets a fixed trailing column instead of sliding
    /// forward whenever the meter sends fewer sub-values. Only ever grows
    /// during a recording — turning a scale off mid-capture leaves the
    /// trailing group empty rather than renumbering the columns already
    /// written into the user's mental model of the file.
    pub(super) extra_slots: usize,
}

impl CaptureLayout {
    /// The layout for samples arriving on `connection`, by the name the
    /// session calls its meter, as the first reading of a recording and of
    /// the history both latch it. A reading only arrives on a live
    /// connection, so its stability and link are the meter's rather than the
    /// defaults a disconnect leaves behind.
    fn from_connection(connection: &Connection, aux_slots: usize, extra_slots: usize) -> Self {
        let meter = connection.listing();
        Self {
            device: meter.map(|l| l.display_name().into()),
            // Only a meter's frames can be replayed, so the mock names no
            // device here and the export offers no replay file for it. A
            // replay file keeps the name the meter was picked by.
            device_id: meter.filter(|l| l.device.requires_hardware).map(|l| l.id()),
            model: connection.meter.as_ref().and_then(|m| m.name.clone()),
            experimental: !connection.stability().is_verified(),
            link: connection.link(),
            // A live session's samples answer the poll of the day, which the
            // writer looks up itself.
            query: None,
            aux_slots,
            extra_slots,
        }
    }
}

/// The stores the reading pipeline fills, apart from the graph: the session
/// statistics, the sample buffer, and the layouts its two exports are
/// written with.
pub(super) struct Capture {
    /// Min/max/avg and the running integral of the current series. The GUI
    /// always integrates: the stats panel shows the integral whenever the
    /// current unit has a meaningful one.
    pub(super) session: SeriesStats,
    pub(super) recording: Recording,
    /// What the recording's export names and lays out, latched at its first
    /// sample.
    pub(super) recording_layout: CaptureLayout,
    /// The same for the graph's history, latched as it starts.
    pub(super) history_layout: CaptureLayout,
    /// Sub-value slots the connected meter family can report, from its
    /// profile. 0 until the first `Connected`, and kept on disconnect so a
    /// capture stays exportable with its full column layout.
    pub(super) device_aux_slots: usize,
    /// Registry id of the meter the readings on screen come from: the one
    /// connected, whatever the Settings pick, or the one an imported replay
    /// names. What the settings kept per meter are looked up by; `None` for
    /// a file that names none. Kept on disconnect, as the last reading is.
    pub(super) meter_id: Option<&'static str>,
    /// The meter whose readings these stores hold, from the first reading
    /// since another meter last answered; `None` before any. Clear keeps it:
    /// a recording still holds that meter's samples.
    pub(super) source: Option<SourceMeter>,
}

impl Capture {
    /// Empty stores, the sample buffer bounded at `max_samples`.
    pub(super) fn new(max_samples: usize) -> Self {
        let mut recording = Recording::new();
        // A fresh buffer holds nothing, so this cannot stop anything.
        recording.set_max_samples(max_samples);
        Self {
            session: SeriesStats::new(true),
            recording,
            recording_layout: CaptureLayout::default(),
            history_layout: CaptureLayout::default(),
            device_aux_slots: 0,
            meter_id: None,
            source: None,
        }
    }

    /// Take one reading from `connection` through the pipeline: `transform`,
    /// then the session statistics, then `graph`, then the history and a
    /// running recording.
    ///
    /// Returns the reading as transformed, for the display, and whether it
    /// was the one that filled the recording.
    pub(super) fn ingest(
        &mut self,
        mut m: Measurement,
        transform: &Transform,
        graph: &mut Graph,
        connection: &Connection,
    ) -> (Measurement, bool) {
        // The single point a software transform is applied. Every consumer
        // below — the session statistics, the graph's series list and plot
        // input, the recording buffer and `last_measurement` — then sees one
        // already-scaled reading, and none of them has to know transforms
        // exist. No-op when identity.
        transform.apply(&mut m);

        // Session stats follow the meter's *main* reading whatever the graph
        // plots: they describe the reading, not the view. `SeriesStats`
        // resets them on a dial turn or a change of quantity, so the panel
        // never labels volt-scale numbers with an ohms unit, and re-expresses
        // them on an auto-range step that moves the unit a decade (mV→V)
        // without touching the mode. The GUI resets silently, so the
        // returned `SeriesChange` is not needed here.
        self.session.push(&m);

        plot(graph, &m);

        // `m` has already been through the transform, so the count it
        // appended is what this sample carries.
        let filled = self.keep_sample(&m, transform.extra_aux_count(), graph, connection);
        (m, filled)
    }

    /// Take one reading of an imported file through the pipeline: as
    /// [`Capture::ingest`], less the software transform — the file holds the
    /// readings as they were shown, scaled or not — and less the meter the
    /// connection names: the recording the import runs was latched from the
    /// file. `extra_aux` is how many of its sub-values a scale appended when
    /// the file was written. Returns whether it filled the recording.
    pub(super) fn ingest_imported(
        &mut self,
        m: &Measurement,
        extra_aux: usize,
        graph: &mut Graph,
    ) -> bool {
        self.session.push(m);
        plot(graph, m);
        if let Some(start) = graph.first_point_time() {
            self.recording.trim_before(start);
        }
        self.recording.push(m, extra_aux)
    }

    /// Hand `graph` the past of what the user picked on it, if anything, from
    /// the readings kept.
    pub(super) fn draw_picked(&self, graph: &mut Graph) {
        graph.draw_picked(|of, take| {
            // The history starts where the graph does, but for the readings
            // before a restart that has no point to cut it at yet.
            let kept = self.recording.history_samples().map(|s| &s.measurement);
            for m in kept.filter(|m| m.timestamp >= of.since) {
                if let Some(found) = line_in(m, of) {
                    take(m.timestamp, found);
                }
            }
        });
    }

    /// Keep a reading: in the graph's history, which Export… saves with
    /// nothing recorded, cut to what the graph holds — and in a running
    /// recording. Returns whether it filled the recording.
    ///
    /// Runs after the graph has taken the reading, so a mode change the graph
    /// restarted on already shows as its first point. An auto-range step
    /// (mV→V) cuts nothing: the graph keeps the trace before it, in the new
    /// prefix, while the history keeps each reading as shown. A trace that
    /// opens over range starts at its first OL, drawn as a band: those are
    /// readings to export too, and a dial turn into OL cuts at it.
    fn keep_sample(
        &mut self,
        m: &Measurement,
        extra_aux: usize,
        graph: &Graph,
        connection: &Connection,
    ) -> bool {
        // The connected meter's row, not the selection: a device picked in
        // Settings takes effect at the next connect, and this reading may
        // still be the old meter's. Another meter answering has already
        // started the stores again (`App::start_new_source`).
        if self.source.is_none() {
            self.source = connection.meter.as_ref().map(|m| m.source());
        }
        if let Some(start) = graph.first_point_time() {
            self.recording.trim_before(start);
        }
        // A scale change clears the history, so the transform in force now
        // is the one every sample in it went through.
        if self.recording.history_is_empty() {
            self.history_layout =
                CaptureLayout::from_connection(connection, self.device_aux_slots, extra_aux);
        }
        // Record works before any meter answers: the first sample says which
        // one the recording is of.
        if self.recording.is_active() && self.recording.recording_samples().len() == 0 {
            self.recording_layout =
                CaptureLayout::from_connection(connection, self.device_aux_slots, extra_aux);
        }
        self.recording.push(m, extra_aux)
    }
}

/// Hand one transformed reading to the graph: the sub-values it offers, and
/// the point, break or gap it adds to the plotted series.
fn plot(graph: &mut Graph, m: &Measurement) {
    // Offer this frame's sub-values before resolving what to plot, so that
    // the frame the graph finally gives the selection up on is also the one
    // that plots the main reading again, not the one after it. Until then a
    // frame of the plotted mode missing the selected sub-value adds no point
    // to its trace, only to the ones beside it (see `resolve_plot_input`). A
    // sub-value with no value in this frame (a scale's Raw beside the
    // UT61E+'s AC+DC V AC component) is not offered.
    let options: Vec<(&str, &str)> = m
        .present_aux()
        // A comparison's result has nothing to plot.
        .filter(|aux| !matches!(aux.value, MeasuredValue::Verdict { .. }))
        .map(|aux| (aux.label.as_ref(), aux.unit_or(&m.unit)))
        .collect();
    graph.set_series_options(&options, m.timestamp);
    // Owned, so the plot input doesn't hold the graph borrowed while it is
    // pushed into. Only while a sub-value is selected — the common case
    // allocates nothing.
    let selected = graph
        .selected_series_offer()
        .map(|(label, unit)| (label.to_string(), unit.to_string()));
    let plotted_mode = selected
        .as_ref()
        .and_then(|_| graph.plotted_mode().map(str::to_string));
    let input = resolve_plot_input(
        m,
        selected.as_ref().map(|(l, u)| (l.as_str(), u.as_str())),
        plotted_mode.as_deref(),
    );
    let Some(PlotInput {
        plotted,
        levels,
        unit,
        display_raw,
        series,
        overlays,
    }) = input
    else {
        return;
    };
    let sample = |value| PlotSample {
        value,
        timestamp: m.timestamp,
        mode: &m.mode,
        unit,
        display_raw,
        series,
        main_label: m.main_label,
        levels,
        overlays: &overlays,
    };
    match plotted {
        Plotted::Point(v) => graph.push_sample(sample(Some(v))),
        // A word instead of a reading ("Auto" with the probes lifted): a
        // break too, but not an over-range one. It never reaches
        // `push_sample`, so its mode and unit cannot restart the trace
        // either.
        Plotted::NoReading => graph.push_no_reading(m.timestamp),
        // The plotted series is over range: no point, but the trace has to
        // break so it isn't drawn straight through the excursion. The
        // sub-values beside it are not over range and keep theirs. The
        // sample goes first: a frame that switches the plotted series swaps
        // it in, or one in a new mode restarts the trace, and the break lands
        // on it.
        Plotted::OverRange => {
            graph.push_sample(sample(None));
            graph.push_break(m.timestamp);
        }
        Plotted::Absent => graph.push_sample(sample(None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::AuxValue;
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::{Duration, Instant};

    /// The transform comes first: the statistics, the graph, the history and
    /// the reading handed back for the display all see the scaled value in
    /// the relabelled unit, never the meter's own.
    #[test]
    fn every_store_sees_the_transformed_reading() {
        let clock = dmm_lib::Clock::real();
        let transform = Transform::linear(2.0, 0.0, Some("A".to_string()));
        let mut capture = Capture::new(100);
        let mut graph = Graph::new();
        let reading = Measurement {
            timestamp: clock.now(),
            ..Measurement::test_fixture(MeasuredValue::Normal(1.5), "V", StatusFlags::default())
        };

        let (shown, filled) =
            capture.ingest(reading, &transform, &mut graph, &Connection::default());

        assert!(!filled, "nothing is recording");
        let scaled = |v: &MeasuredValue| matches!(v, MeasuredValue::Normal(x) if *x == 3.0);
        assert!(scaled(&shown.value), "shown {:?}", shown.value);
        assert_eq!(shown.unit, "A");
        assert_eq!(capture.session.stats().min, Some(3.0));
        assert_eq!(graph.plotted_unit(), "A");
        let kept: Vec<_> = capture.recording.history_samples().collect();
        assert_eq!(kept.len(), 1);
        assert!(scaled(&kept[0].measurement.value));
        assert_eq!(kept[0].measurement.unit, "A");
        assert_eq!(
            capture.history_layout.extra_slots,
            transform.extra_aux_count(),
            "the history latched the scale in force"
        );
    }

    /// A meter with more sub-values than the graph has places, its readings
    /// going through the pipeline.
    struct Session {
        capture: Capture,
        graph: Graph,
        transform: Transform,
        named: BTreeMap<String, bool>,
        t0: Instant,
        ms: u64,
        /// The readings come from a file.
        imported: bool,
    }

    impl Session {
        /// With the lines `on` chosen from the start.
        fn new(t0: Instant, on: &[&str], transform: &Transform) -> Self {
            let mut session = Self {
                capture: Capture::new(100_000),
                graph: Graph::new(),
                transform: transform.clone(),
                named: BTreeMap::new(),
                t0,
                ms: 0,
                imported: false,
            };
            for label in ["A", "B", "C", "D", "E", "F"] {
                session.named.insert(label.into(), on.contains(&label));
            }
            session
        }

        fn at(&self) -> Instant {
            self.t0 + Duration::from_millis(self.ms)
        }

        /// A reading a tenth of a second after the last: `e` is what it has
        /// of the sub-value E, if anything.
        fn read(
            &mut self,
            mode: &'static str,
            value: MeasuredValue,
            e: Option<(MeasuredValue, &'static str)>,
        ) {
            self.ms += 100;
            let aux = |label: &'static str, value, unit: &'static str| AuxValue {
                label: label.into(),
                value,
                unit: unit.into(),
                display_raw: None,
                elapsed_secs: None,
            };
            let x = self.ms as f64;
            let mut aux_values: Vec<AuxValue> = ["A", "B", "C", "D", "F"]
                .map(|label| aux(label, MeasuredValue::Normal(x), "V"))
                .into();
            aux_values.extend(e.map(|(value, unit)| aux("E", value, unit)));
            let m = Measurement {
                timestamp: self.at(),
                mode: mode.into(),
                aux_values,
                ..Measurement::test_fixture(value, "V", StatusFlags::default())
            };
            let named = &self.named;
            self.graph
                .set_trace_choice("", mode, named, &BTreeSet::new());
            if self.imported {
                self.capture.ingest_imported(&m, 0, &mut self.graph);
                return;
            }
            let connection = Connection::default();
            self.capture
                .ingest(m, &self.transform, &mut self.graph, &connection);
        }

        fn show(&mut self, label: &str) {
            self.graph.click_overlay_chip(label.to_string());
            if let Some((_, named)) = self.graph.take_trace_choice() {
                self.named = named;
            }
            self.capture.draw_picked(&mut self.graph);
        }

        fn plot(&mut self, label: Option<&str>) {
            self.graph.pick_series(label.map(str::to_string));
            self.capture.draw_picked(&mut self.graph);
        }

        /// Everything a line has to break on or be converted for, `e_units`
        /// two prefixes of the unit E is in.
        fn scenario(&mut self, e_units: [&'static str; 2]) {
            use MeasuredValue::{Absent, NoReading, Normal, Overload};
            let [small, large] = e_units;
            let main = |s: &Self| Normal(s.ms as f64 / 7.0);
            let e = |s: &Self| Some((Normal(s.ms as f64 / 3.0), small));
            // Another mode, which the graph restarts after.
            for _ in 0..5 {
                self.read("Other", main(self), e(self));
            }
            for _ in 0..5 {
                self.read("Power", main(self), e(self));
            }
            self.read("Power", main(self), Some((Overload, small)));
            self.read("Power", main(self), Some((NoReading("----"), small)));
            for i in 0..12 {
                let e = (
                    Normal(1.0 / 3.0 + f64::from(i)),
                    [small, large][i as usize / 3 % 2],
                );
                self.read("Power", main(self), Some(e));
            }
            // Missing for less than a stop, then for one.
            for missing in [2, 15] {
                for _ in 0..missing {
                    self.read("Power", main(self), None);
                }
                self.read("Power", main(self), e(self));
            }
            // The plotted series over range, a word, and not there.
            for value in [Overload, NoReading("Auto"), Absent] {
                self.read("Power", value, e(self));
            }
            self.graph.push_data_loss();
            self.read("Power", main(self), e(self));
            // Silence.
            self.ms += 5_000;
            for _ in 0..3 {
                self.read("Power", main(self), e(self));
            }
            self.read("Power", main(self), Some((Normal(4.0), large)));
            // Its last value and the last unit it is offered in differ.
            self.read("Power", main(self), Some((Overload, small)));
            self.read("Power", main(self), None);
            // The link is lost.
            self.graph.push_data_loss();
        }
    }

    /// Units and points of the line `label` are the same in both sessions,
    /// the values but for the last digit: a line recorded all along went
    /// through each change of prefix with its axis.
    #[track_caller]
    fn assert_same_line(picked: &Session, all_along: &Session, label: &str) {
        let (unit, points, missing) = picked.graph.line_points(label);
        let (expected_unit, expected, expected_missing) = all_along.graph.line_points(label);
        assert_eq!((unit, missing), (expected_unit, expected_missing));
        assert!(expected.len() > 20, "{} points", expected.len());
        assert_eq!(points.len(), expected.len());
        for (a, b) in points.iter().zip(&expected) {
            assert_eq!((a.0, a.2), (b.0, b.2), "{a:?} {b:?}");
            match (a.1, b.1) {
                (Some(x), Some(y)) => assert!((x - y).abs() <= 1e-12 * y.abs(), "{x} {y}"),
                (x, y) => assert_eq!(x, y, "at {:?}", a.0),
            }
        }
    }

    /// A line switched on at the end is the one switched on from the start:
    /// on an axis of its own, on the plotted one, and scaled, with no reading
    /// coming once the link is lost.
    #[test]
    fn a_line_shown_later_has_its_past() {
        let relabel = Transform::linear(100.0, 0.0, Some("A".into()));
        for transform in [Transform::default(), relabel] {
            for units in [["mA", "A"], ["mV", "V"], ["%", "%"]] {
                let t0 = Instant::now();
                let mut all_along = Session::new(t0, &["A", "E"], &transform);
                all_along.scenario(units);
                let mut picked = Session::new(t0, &["A", "B"], &transform);
                picked.scenario(units);
                picked.show("E");
                assert_same_line(&picked, &all_along, "E");

                // And goes on from there as the other does.
                for session in [&mut picked, &mut all_along] {
                    session.read("Power", MeasuredValue::Normal(1.0), None);
                    let e = Some((MeasuredValue::Normal(2.0), units[0]));
                    session.read("Power", MeasuredValue::Normal(1.0), e);
                }
                assert_same_line(&picked, &all_along, "E");
            }
        }
    }

    /// So has one switched on after an import, which records the file.
    #[test]
    fn a_line_shown_after_an_import_has_its_past() {
        let t0 = Instant::now();
        let mut all_along = Session::new(t0, &["E"], &Transform::default());
        let mut picked = Session::new(t0, &["A"], &Transform::default());
        for session in [&mut all_along, &mut picked] {
            session.imported = true;
            session.capture.recording.toggle(t0);
            session.scenario(["mA", "A"]);
            session.capture.recording.toggle(session.at());
        }
        picked.show("E");
        assert_same_line(&picked, &all_along, "E");
    }

    /// Once another quantity under the same name, the line starts there.
    #[test]
    fn a_past_in_another_quantity_is_left_out() {
        let t0 = Instant::now();
        let mut all_along = Session::new(t0, &["E"], &Transform::default());
        let mut picked = Session::new(t0, &["A"], &Transform::default());
        for session in [&mut all_along, &mut picked] {
            session.scenario(["Hz", "kHz"]);
            session.scenario(["mV", "V"]);
            for i in 0..30 {
                let e = Some((MeasuredValue::Normal(f64::from(i)), "ms"));
                session.read("Power", MeasuredValue::Normal(1.0), e);
            }
        }
        picked.show("E");
        assert_same_line(&picked, &all_along, "E");
        assert_eq!(picked.graph.line_points("E").1.len(), 30);
    }

    /// The graph restarts at a change of mode even where it has no point to
    /// show for it, the main reading missing and every line switched off: a
    /// line picked then has nothing from the mode before.
    #[test]
    fn a_past_ends_at_the_last_restart() {
        let t0 = Instant::now();
        let mut all_along = Session::new(t0, &["E"], &Transform::default());
        let mut picked = Session::new(t0, &[], &Transform::default());
        for session in [&mut all_along, &mut picked] {
            for (mode, value) in [
                ("Other", MeasuredValue::Normal(1.0)),
                ("Power", MeasuredValue::Absent),
            ] {
                for i in 0..30 {
                    let e = Some((MeasuredValue::Normal(f64::from(i)), "A"));
                    session.read(mode, value.clone(), e);
                }
            }
        }
        picked.show("E");
        assert_same_line(&picked, &all_along, "E");
    }

    /// Plotting a value the graph had no place for changes the line plotted
    /// and nothing else: the trace is the one a kept line would have swapped
    /// in, the view and the cursors stay, and the main reading keeps its
    /// past beside it. Plotted again, it gives every line chosen its place
    /// and its past back.
    #[test]
    fn a_value_without_a_place_is_plotted_with_its_past() {
        let t0 = Instant::now();
        let four = ["A", "B", "C", "D"];
        let mut all_along = Session::new(t0, &["A", "B", "C", "E"], &Transform::default());
        let mut picked = Session::new(t0, &four, &Transform::default());
        for session in [&mut all_along, &mut picked] {
            session.scenario(["mA", "A"]);
            session.graph.cursors.place_both(0.5, 1.5);
            session.graph.live = false;
        }
        let view = |s: &Session| {
            let view = s.graph.view_state(t0);
            (view.start, view.window, view.cursors)
        };
        let before = view(&picked);
        let main = picked.graph.line_points("Main").1.len();
        let d = picked.graph.line_points("D");

        for session in [&mut all_along, &mut picked] {
            session.plot(Some("E"));
        }
        assert_eq!(picked.graph.plotted_unit(), "A");
        assert_same_line(&picked, &all_along, "E");
        assert_eq!(view(&picked), before);
        assert_eq!(picked.graph.overlay_labels(), ["A", "B", "C", "Main"]);
        let points = picked.graph.line_points("Main").1;
        assert_eq!(points.iter().filter(|p| p.1.is_some()).count(), main);

        // The next reading carries on with it.
        let len = picked.graph.len();
        let e = Some((MeasuredValue::Normal(2.0), "A"));
        picked.read("Power", MeasuredValue::Normal(1.0), e);
        assert_eq!(picked.graph.len(), len + 1);

        picked.plot(None);
        assert_eq!(picked.graph.overlay_labels(), four);
        assert_eq!(picked.graph.line_points("D").1.len(), d.1.len() + 1);
        assert_eq!(picked.graph.line_points("D").1[..d.1.len()], d.1);
    }

    /// A value picked while another without a line of its own in **Show:**
    /// is plotted, every place taken by lines to be drawn.
    #[test]
    fn a_value_is_plotted_with_every_place_taken() {
        let mut session = Session::new(Instant::now(), &["A", "B", "C"], &Transform::default());
        session.scenario(["mA", "A"]);
        for label in ["F", "E", "F"] {
            session.plot(Some(label));
            assert_eq!(session.graph.overlay_labels(), ["A", "B", "C", "Main"]);
            let points = session.graph.line_points(label).1;
            assert!(points.len() > 20, "{label}: {} points", points.len());
        }
    }

    /// With the oldest readings dropped, the line starts where they do, and
    /// holds no more than the graph's bound.
    #[test]
    fn a_past_cut_short_starts_where_the_readings_do() {
        let mut session = Session::new(Instant::now(), &["A"], &Transform::default());
        session.capture.recording.set_max_samples(20);
        session.graph.set_max_points(12);
        for i in 0..100 {
            let e = Some((MeasuredValue::Normal(f64::from(i)), "V"));
            session.read("Power", MeasuredValue::Normal(1.0), e);
        }
        session.show("E");
        let points = session.graph.line_points("E").1;
        assert_eq!(points.len(), 12);
        assert_eq!(points[0].0, session.graph.line_points("Main").1[0].0);
        assert_eq!(points[11].1, Some(99.0));

        // Cleared while paused, there is nothing to fill in, nor to plot.
        session.graph.clear();
        session.capture.recording.clear_history();
        session.show("F");
        session.plot(Some("E"));
        assert_eq!(session.graph.len(), 0);
        let e = Some((MeasuredValue::Normal(5.0), "V"));
        session.read("Power", MeasuredValue::Normal(1.0), e);
        assert_eq!(session.graph.line_points("E").1.len(), 1, "from here on");
    }

    /// What filling a line in costs, once, at the click, with a full default
    /// buffer. Its one pass is over the readings and not over their
    /// sub-values, so 15 of them must not cost several times what 4 do.
    #[test]
    #[ignore = "timing-sensitive; run with --release"]
    fn the_past_of_a_line_costs_one_pass() {
        fn measure(subs: usize) -> (Duration, Duration) {
            const LABELS: [&str; 15] = [
                "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O",
            ];
            let t0 = Instant::now();
            let mut capture = Capture::new(crate::settings::DEFAULT_MAX_SAMPLES);
            let mut graph = Graph::new();
            let named = LABELS.iter().map(|&l| (l.to_string(), l == "A")).collect();
            for i in 0..crate::settings::DEFAULT_MAX_SAMPLES as u64 {
                let value = MeasuredValue::Normal((i as f64 * 0.017).sin() * 10.0);
                // The last one autoranges.
                let unit = |l| {
                    if l == subs - 1 && i / 100 % 2 == 0 {
                        "mA"
                    } else {
                        "A"
                    }
                };
                let aux_values = (0..subs).map(|l| AuxValue {
                    label: LABELS[l].into(),
                    value: value.clone(),
                    unit: unit(l).into(),
                    display_raw: Some("12.345".to_string()),
                    elapsed_secs: None,
                });
                let m = Measurement {
                    timestamp: t0 + Duration::from_millis(i * 100),
                    aux_values: aux_values.collect(),
                    ..Measurement::test_fixture(value.clone(), "V", StatusFlags::default())
                };
                graph.set_trace_choice("", &m.mode, &named, &BTreeSet::new());
                let connection = Connection::default();
                capture.ingest(m, &Transform::default(), &mut graph, &connection);
            }
            let label = LABELS[subs - 1];
            let mut time = |pick: &dyn Fn(&mut Graph)| {
                // With four sub-values there is a place for each.
                graph.forget_line(label);
                pick(&mut graph);
                let start = Instant::now();
                capture.draw_picked(&mut graph);
                let elapsed = start.elapsed();
                assert_eq!(graph.line_points(label).1.len(), 500_000);
                elapsed
            };
            // The best of a few: other work on the machine only adds.
            let show = (0..5).map(|_| time(&|g| g.click_overlay_chip(label.to_string())));
            let show = show.min().expect("five");
            (show, time(&|g| g.pick_series(Some(label.to_string()))))
        }

        let (four, fifteen) = (measure(4), measure(15));
        println!("500K readings, (show, plot): 4 sub-values {four:?}, 15 {fifteen:?}");
        assert!(fifteen.0 < 5 * four.0);
    }
}
