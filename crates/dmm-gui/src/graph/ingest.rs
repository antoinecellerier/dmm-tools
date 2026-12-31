//! Taking readings in: pushing samples and sub-values, the breaks an
//! overload, a no-reading or a dropout leaves, restarting the trace on a
//! mode or quantity change, re-expressing it on an auto-range step, and
//! evicting the oldest points.

use std::time::{Duration, Instant};

use dmm_lib::measurement::MainLabel;
use dmm_lib::transform::{PrefixRatio, prefix_ratio};

use super::breaks::Breaks;
use super::minimap::MinimapDrag;
use super::past::InFrame;
use super::plotted::{OverlayPoint, SERIES_DROP_FRAMES};
use super::{Graph, pattern};

/// One measurement as the graph should plot it.
///
/// Built by the App, which decides *which* series is plotted; the graph never
/// sees `dmm_lib` measurement types.
pub struct PlotSample<'a> {
    /// The plotted series' value, or `None` for a frame that carries only
    /// sub-values: its overlays are recorded and nothing else is touched.
    pub value: Option<f64>,
    pub timestamp: Instant,
    pub mode: &'a str,
    pub unit: &'a str,
    pub display_raw: Option<&'a str>,
    /// Label of the sub-value being plotted, or `None` for the meter's main
    /// reading. A change here swaps the plotted trace with the one of that
    /// name kept beside it, or restarts the graph when there is none (no
    /// reading of it was kept to draw at the click): two sub-values can
    /// share a mode and a unit (T1 and T2), so nothing else would tell them
    /// apart.
    pub series: Option<&'a str>,
    /// The meter's name for its main reading ("DC" beside an "AC" part), or
    /// `None` for [`MAIN_SERIES`](super::MAIN_SERIES).
    pub main_label: Option<MainLabel>,
    /// The plotted series is a level — an NCV reading's bars — rather than a
    /// quantity: its axis steps in whole numbers and its readouts drop the
    /// decimals.
    pub levels: bool,
    /// The frame's other series, as (label, unit, value), of which the graph
    /// draws those chosen beside the plotted series — those of another base
    /// unit than `unit` on axes of their own. `None` for an over-range
    /// sub-value — it breaks that trace without breaking the others.
    pub overlays: &'a [(&'a str, &'a str, Option<f64>)],
}

impl Graph {
    /// Judge gaps by a sample interval of `ms`, as the session integral
    /// does (`dmm_lib::stats::gap_threshold`).
    pub fn set_sample_interval_ms(&mut self, ms: u32) {
        let threshold =
            dmm_lib::stats::gap_threshold(Duration::from_millis(u64::from(ms))).as_secs_f64();
        // The history keeps its breaks: each was decided when its silence
        // ended, against the threshold then in force.
        self.gap_threshold_secs = threshold;
        self.silence_threshold_secs = self.silence_threshold_secs.max(threshold);
    }

    /// Change how many points the history keeps, dropping the oldest at once
    /// when the new bound is below what is already in it.
    ///
    /// Lowering it is a user's answer to memory pressure, so it has to take
    /// effect now rather than at the next sample — and give the memory back,
    /// which `pop_front` alone never does.
    pub fn set_max_points(&mut self, n: usize) {
        self.touch();
        self.max_points = n;
        for o in &mut self.overlays {
            if o.points.len() > n {
                o.points.drain(..o.points.len() - n);
                o.points.shrink_to_fit();
            }
        }
        if self.history.len() <= n {
            return;
        }
        // Drop the level rather than evict into it. One eviction costs a
        // front-bucket rescan whenever the point leaving was that bucket's
        // extreme, which on a ramp is every point: draining a bucket that way
        // is quadratic, and dropping millions of points froze the settings
        // panel for half a minute. A recut is one pass, on the next frame.
        self.minimap_level = None;
        self.evict_to(n);
        self.history.shrink_to_fit();
        for o in &mut self.overlays {
            o.points.shrink_to_fit();
        }
    }

    /// Drop the oldest points until at most `keep` are left, taking the
    /// overlay points no newer than each and the minimap's bucket with them.
    ///
    /// Only an evicted point takes overlay points with it: a point of a frame
    /// that carried only sub-values, older than the whole history, stays
    /// until the history moves past it.
    ///
    /// `push_sample` asks for one below the bound — it is about to add a
    /// point — while `set_max_points` asks for the bound itself, after
    /// dropping the level. For the one point a push sheds, evicting into the
    /// level is cheaper than the full pass a recut costs.
    fn evict_to(&mut self, keep: usize) {
        while self.history.len() > keep {
            let Some(oldest) = self.history.pop_front() else {
                break;
            };
            // The opening over-range band hung from the first point.
            self.lead_in = None;
            for o in &mut self.overlays {
                while o.points.front().is_some_and(|p| p.time <= oldest.time) {
                    o.points.pop_front();
                }
            }
            while self
                .silences
                .front()
                .is_some_and(|&(_, end)| end <= oldest.time)
            {
                self.silences.pop_front();
            }
            while self.losses.front().is_some_and(|&t| t <= oldest.time) {
                self.losses.pop_front();
            }
            let first_seq = self.pushed_total.saturating_sub(self.history.len() as u64);
            if let Some(level) = &mut self.minimap_level {
                level.evict(
                    oldest.value,
                    self.history.iter().map(|p| p.value),
                    first_seq,
                );
            }
        }
    }

    /// Push a single-series sample.
    ///
    /// Test-only since the App began routing every sample through
    /// `push_sample`: it keeps the graph's own tests expressing the
    /// single-display case — by far the common one — without restating the
    /// two sub-value fields each time.
    #[cfg(test)]
    pub fn push(
        &mut self,
        value: f64,
        timestamp: Instant,
        mode: &str,
        unit: &str,
        display_raw: Option<&str>,
    ) {
        self.push_sample(PlotSample {
            value: Some(value),
            timestamp,
            mode,
            unit,
            display_raw,
            series: None,
            main_label: None,
            levels: false,
            overlays: &[],
        });
    }

    /// Push a sample together with the sub-values drawn beside it.
    ///
    /// A sample without a value (a frame carrying only sub-values) records
    /// its overlay points and switches or restarts the trace on a change of
    /// mode, quantity or series like any other, but leaves the history, the
    /// minimap, an open break and the spoken last reading alone, and never
    /// re-expresses a trace in its unit's other prefix. A sample with neither
    /// (an over-range reading) restarts on a new mode only.
    pub fn push_sample(&mut self, sample: PlotSample<'_>) {
        self.touch();
        let (value, timestamp, mode, unit, display_raw) = (
            sample.value,
            sample.timestamp,
            sample.mode,
            sample.unit,
            sample.display_raw,
        );
        let now = timestamp;
        if value.is_none() && sample.overlays.is_empty() {
            // An over-range reading after a dial turn (mV to Ω with the leads
            // open) belongs to the new mode, not at the end of the old one's
            // trace. Only the mode counts: auto-range lifts an open Ω reading
            // to its top range (kΩ to MΩ), and restarting on that unit would
            // drop the trace each time the leads lift.
            if self.current_mode.as_deref() != Some(mode) {
                self.restart_trace(now, mode, unit, sample.series);
                let plotted = self.plotted_unit_if_any().map(str::to_string);
                self.ref_lines.follow(plotted.as_deref());
            }
            return;
        }

        if self.origin.is_none() {
            self.origin = Some(now);
        }
        self.main_label = sample.main_label;

        // Auto-range keeps the mode string fixed while the unit moves a
        // decade (Ω→kΩ, mV→V, nF→µF): the trace is re-expressed in the new
        // prefix rather than left 1000x off its axis, so a sweep across the
        // step stays one trace. A change of quantity is a new scale, and
        // restarts it as a mode change does.
        // A change of plotted series restarts the trace too: two sub-values
        // can share a mode *and* a unit (T1 and T2 are both "DC V"/"°C"), so
        // switching from one to the other would otherwise append onto the
        // previous one's trace with nothing to mark the join — unless the new
        // series is already kept beside the old one, and the two traces only
        // change places.
        if self.current_mode.as_deref() == Some(mode)
            && self.current_series.as_deref() != sample.series
        {
            let incoming = sample.series.unwrap_or(self.main_name()).to_owned();
            if let Some(i) = self.overlays.iter().position(|o| o.label == incoming) {
                if prefix_ratio(&self.overlays[i].unit, unit).is_none() {
                    self.restart_overlay(i, unit);
                }
                let kept_in = self.overlays[i].unit.clone();
                self.swap_plotted_series(sample.series, &kept_in);
            }
        }
        let same = self.current_mode.as_deref() == Some(mode)
            && self.current_series.as_deref() == sample.series;
        match prefix_ratio(&self.current_unit, unit).filter(|_| same) {
            None => self.restart_trace(now, mode, unit, sample.series),
            Some(ratio) if value.is_some() && self.current_unit != unit => {
                self.rescale(ratio, unit);
            }
            // The same unit, or a frame over range in another decade ("OL
            // MΩ" between kΩ readings) with its sub-values still coming: the
            // trace stays in the prefix its readings are in.
            Some(_) => {}
        }
        // The reference lines keep the units they were typed in.
        let plotted = self.plotted_unit_if_any().map(str::to_string);
        self.ref_lines.follow(plotted.as_deref());
        // The plotted axis is framed by the Y fields, never a pin: one left
        // under the unit now plotted would frame a trace again once another
        // series is plotted.
        self.y_axis.pins.remove(&self.current_unit);
        self.heard(now);
        self.learn_set();
        self.place_overlays(sample.overlays);
        match value {
            Some(value) => {
                self.levels = sample.levels;
                let last = self.history.back().map(|p| p.time);
                if self.stopped_for(self.main_missing_frames, last, now) {
                    self.breaks.gap();
                }
                self.main_missing_frames = 0;
                self.push_point(value, now, display_raw);
            }
            None => self.main_missing_frames += 1,
        }
        for i in 0..self.overlays.len() {
            let label = self.overlays[i].label.as_str();
            let found = sample.overlays.iter().find(|(l, _, _)| *l == label);
            let found = found.map(|&(_, unit, v)| (unit, v));
            if let Some((unit, Some(_))) = found {
                self.step_axis(i, unit);
            }
            self.record(i, now, found);
        }
    }

    /// Take into the kept trace `i` what the frame at `now` has of it:
    /// nothing, or its unit and value. For a frame as it arrives, and for
    /// one the app kept ([`Graph::draw_picked`]).
    pub(super) fn record(&mut self, i: usize, now: Instant, found: InFrame) {
        let Some((unit, v)) = found else {
            self.overlays[i].missing_frames += 1;
            return;
        };
        let v = self.on_its_axis(i, unit, v);
        let o = &self.overlays[i];
        let stopped = self.stopped_for(o.missing_frames, o.points.back().map(|p| p.time), now);
        let o = &mut self.overlays[i];
        if stopped {
            o.push_gap(self.max_points);
        }
        o.missing_frames = 0;
        o.push(
            OverlayPoint {
                time: now,
                value: v,
            },
            self.max_points,
        );
    }

    /// Whether a series that last had a point at `last`, and has been missing
    /// from `missing` frames since, stopped rather than paused: its trace
    /// breaks before its next point instead of being drawn across.
    ///
    /// Frames kept coming, so no silence says so — a UT181A with REL off for
    /// half a minute, or a held UT61E+ sending only its AC component. Both a
    /// run of frames and a stretch past the gap threshold are needed, as for
    /// dropping a series option: the frames alone would break a part the
    /// meter sends every other frame at a slow interval, and the time alone
    /// one it sends every other frame at 0.67 s.
    fn stopped_for(&self, missing: u32, last: Option<Instant>, now: Instant) -> bool {
        missing >= SERIES_DROP_FRAMES
            && last.is_some_and(|last| {
                now.checked_duration_since(last)
                    .is_some_and(|d| d.as_secs_f64() > self.gap_threshold_secs)
            })
    }

    /// Note that a frame arrived at `t`, recording the silence before it if
    /// there was one worth remembering (see `silences`).
    fn heard(&mut self, t: Instant) {
        if let Some(last) = self.last_heard
            && t.checked_duration_since(last)
                .is_some_and(|d| d.as_secs_f64() > self.silence_threshold_secs)
        {
            // A stream that never grows the history is never evicted from;
            // the bound keeps it from growing without limit all the same.
            while self.silences.len() >= self.max_points.max(1) {
                self.silences.pop_front();
            }
            self.silences.push_back((last, t));
        }
        self.last_heard = Some(t);
        self.silence_threshold_secs = self.gap_threshold_secs;
    }

    /// Whether nothing has been heard for longer than the gap threshold by
    /// `now`: a gap, though no frame has come yet to end it.
    pub fn quiet_past_a_gap(&self, now: Instant) -> bool {
        self.last_heard.is_some_and(|last| {
            now.checked_duration_since(last)
                .is_some_and(|d| d.as_secs_f64() > self.gap_threshold_secs)
        })
    }

    /// Whether a silence (see `silences`) falls between the frames at `from`
    /// and `to`.
    pub(super) fn silent_between(&self, from: Instant, to: Instant) -> bool {
        let first = self.silences.partition_point(|&(start, _)| start < from);
        self.silences
            .range(first..)
            .take_while(|&&(_, end)| end <= to)
            .next()
            .is_some()
    }

    /// Number the history's readings from its first: it was replaced or
    /// restarted, and figures cached on the old numbers are for other
    /// readings.
    pub(super) fn restart_sequence(&mut self) {
        self.pushed_total = self.history.len() as u64;
        self.history_epoch += 1;
    }

    /// Re-express the plotted axis in `unit`, the prefix `ratio` takes its
    /// unit to: the meter auto-ranged a decade (Ω→kΩ). The kept traces on it
    /// follow, and the fixed Y range, so the view keeps framing the same
    /// readings; the reference lines, which keep the units they were typed
    /// in, are read again in `push_sample`, as after any change of the
    /// plotted unit. A right axis's step is [`Graph::step_axis`]'s; what
    /// either has to reach, `a_decade_step_reaches_every_value_bearing_field`
    /// lists.
    fn rescale(&mut self, ratio: PrefixRatio, unit: &str) {
        for p in &mut self.history {
            p.value = ratio.apply(p.value);
        }
        let old = std::mem::replace(&mut self.current_unit, unit.to_string());
        self.rescale_overlays(&old, ratio, unit);
        self.y_axis.min.rescale(ratio);
        self.y_axis.max.rescale(ratio);
        // The same readings, numbered as before, but every figure cached on
        // them and every bucket of the minimap is in the old prefix.
        self.history_epoch += 1;
        self.minimap_level = None;
    }

    /// Re-express the kept traces of the axis in `old` in `unit`.
    fn rescale_overlays(&mut self, old: &str, ratio: PrefixRatio, unit: &str) {
        for o in self.overlays.iter_mut().filter(|o| o.unit == old) {
            for v in o.points.iter_mut().filter_map(|p| p.value.as_mut()) {
                *v = ratio.apply(*v);
            }
            o.unit = unit.to_string();
        }
    }

    /// Start a new trace for `mode`, `unit` and `series` at `now`: a
    /// [`Graph::clear`] that keeps the stream's last frame time, so `heard`
    /// still records a silence spanning the change, and a minimap drag the
    /// user is in the middle of.
    fn restart_trace(&mut self, now: Instant, mode: &str, unit: &str, series: Option<&str>) {
        let (last_heard, minimap_drag) = (self.last_heard, self.minimap_drag);
        self.clear();
        self.last_heard = last_heard;
        self.minimap_drag = minimap_drag;
        self.restart_choice(mode, self.last_mode != mode);
        if self.last_mode != mode {
            // The last mode's sub-values are not this one's to draw, though
            // their chips stay for the frames an option may be missing.
            for o in &mut self.series_options {
                if o.missing_frames > 0 {
                    o.missing_frames = o.missing_frames.max(SERIES_DROP_FRAMES);
                }
            }
            self.last_mode = mode.to_string();
        }
        self.current_mode = Some(mode.to_string());
        self.current_unit = unit.to_string();
        self.current_series = series.map(str::to_owned);
        // The main reading's chip hid this mode's reading, not the next's.
        self.main_hidden = false;
        self.origin = Some(now);
    }

    /// The value `v` that the kept trace `i` has in `unit` in a frame, in
    /// the unit of its axis. A trace whose quantity changed under the same
    /// name starts again, on its new axis.
    fn on_its_axis(&mut self, i: usize, unit: &str, v: Option<f64>) -> Option<f64> {
        if self.overlays[i].unit == unit {
            return v;
        }
        if prefix_ratio(&self.overlays[i].unit, unit).is_none() {
            let old = self.overlays[i].unit.clone();
            self.restart_overlay(i, unit);
            // A range fixed for another quantity means nothing in this one,
            // nor when the unit comes back: the axis fits its data again.
            if !self.overlays.iter().any(|o| o.unit == old) {
                self.y_axis.pins.remove(&old);
            }
        }
        let ratio = prefix_ratio(unit, &self.overlays[i].unit);
        v.zip(ratio).map(|(v, ratio)| ratio.apply(v))
    }

    /// Re-express the axis of the kept trace `i` in `unit`, which the trace
    /// has a value in, if the axis is in that trace's prefix.
    ///
    /// The traces of one base unit share an axis, whatever prefix the meter
    /// sends each in: the plotted series', or a right axis, in the prefix of
    /// the first of them that is switched on. When that one steps to another
    /// prefix (a frequency auto-ranging Hz→kHz), the axis is re-expressed
    /// with all its traces and its fixed range.
    pub(super) fn step_axis(&mut self, i: usize, unit: &str) {
        if self.overlays[i].unit == unit || self.overlays[i].unit == self.current_unit {
            return;
        }
        let old = self.overlays[i].unit.clone();
        let Some(ratio) = prefix_ratio(&old, unit).filter(|_| self.leads_its_axis(i)) else {
            return;
        };
        self.rescale_overlays(&old, ratio, unit);
        if let Some((lo, hi)) = self.y_axis.pins.remove(&old) {
            let pin = (ratio.apply(lo), ratio.apply(hi));
            self.y_axis.pins.insert(unit.to_string(), pin);
        }
    }

    /// Start the kept trace `i` again, in `unit`: another quantity than its
    /// points were in.
    fn restart_overlay(&mut self, i: usize, unit: &str) {
        let o = &mut self.overlays[i];
        o.points.clear();
        o.missing_frames = 0;
        // On no axis itself while the others are asked for theirs.
        o.unit.clear();
        self.overlays[i].unit = self.axis_of(unit).to_string();
    }

    /// Whether the kept trace `i` is the one whose prefix its right axis is
    /// in: the first on it that is switched on, or the first.
    fn leads_its_axis(&self, i: usize) -> bool {
        let unit = &self.overlays[i].unit;
        let mut on_it = (0..self.overlays.len()).filter(|&k| self.overlays[k].unit == *unit);
        let first = on_it.clone().next();
        on_it
            .find(|&k| !self.is_hidden(&self.overlays[k]))
            .or(first)
            == Some(i)
    }

    /// Append one point of the plotted series.
    fn push_point(&mut self, value: f64, now: Instant, display_raw: Option<&str>) {
        // Track the most recent raw display string so the a11y plot
        // summary can speak it verbatim. We update it in-place to avoid
        // allocating per push when the underlying `Cow<'static, str>` is a
        // borrowed protocol-level constant.
        match (display_raw, &mut self.last_display_raw) {
            (Some(s), Some(buf)) => {
                buf.clear();
                buf.push_str(s);
            }
            (Some(s), None) => self.last_display_raw = Some(s.to_string()),
            (None, _) => self.last_display_raw = None,
        }

        // One short of the bound: this sample is about to take the last slot.
        self.evict_to(self.max_points.saturating_sub(1));

        let point = self.breaks.point(now, value);
        // Everything the minimap's level needs, decided against the point
        // before this one exactly as `build_segments_for_range` decides it for
        // a consecutive pair — so appending and rebuilding cannot disagree.
        let seq = self.pushed_total;
        let t = self.elapsed_secs(point.time);
        let prev_time = self.time_before(self.history.len());
        let break_kind = prev_time.and_then(|prev| self.breaks_before(prev, &point));
        let gaps = match (prev_time, break_kind) {
            (Some(prev), Some(kind)) => self.gap_entries(prev, &point, kind),
            _ => [None, None],
        };
        self.history.push_back(point);
        if let Some(level) = &mut self.minimap_level {
            level.append(t, value, break_kind);
            for (start, end, kind) in gaps.into_iter().flatten() {
                level.push_gap(start, end, kind, seq);
            }
        }
        self.pushed_total += 1;
    }

    /// Record that the series was interrupted — the meter reported a value
    /// that can't be plotted (an overload), so the next point starts a new
    /// segment.
    ///
    /// Needed because gap detection is otherwise purely time-based: an
    /// over-range excursion shorter than the gap threshold leaves no hole in
    /// the timestamps, so the trace would be drawn straight through it and
    /// the visible-range stats and integral would run across a value the
    /// meter never measured.
    ///
    /// Sub-value traces are not split by it: each point keeps its own time,
    /// and an over-range sub-value breaks its own trace. The App records the
    /// frame's sub-values before this, as a sample without a value, so that a
    /// frame switching the plotted series breaks the series it switched to.
    ///
    /// Arriving after a word shown instead of a reading, it starts the band
    /// here and leaves the word's stretch a gap (`gap_entries`). A word
    /// after that band is drawn into it: one interruption splits in two, not
    /// three.
    ///
    /// In a trace with no point yet, it opens the trace here (`lead_in`):
    /// the band runs from it to the first point. A word or a lost link
    /// before it is forgotten, as it has nothing to break from.
    pub fn push_break(&mut self, timestamp: Instant) {
        self.touch();
        self.heard(timestamp);
        if self.history.is_empty() && self.lead_in.is_none() {
            self.origin.get_or_insert(timestamp);
            self.breaks.forget_interruption();
            self.lead_in = Some(timestamp);
        }
        self.breaks.overload(timestamp);
    }

    /// Record that the meter showed a word instead of a reading ("Auto" with
    /// the probes lifted): the trace breaks as for an overload, but the
    /// stretch is drawn as a gap rather than an over-range band, since the
    /// meter was not over range.
    ///
    /// Keeps the live view moving the way an overload does — the meter is
    /// still sending. Arriving during an overload, it closes the band at the
    /// last OL sample and leaves the rest a gap, through the same split a
    /// dropout mid-overload takes (`gap_entries`).
    pub fn push_no_reading(&mut self, timestamp: Instant) {
        self.touch();
        self.heard(timestamp);
        self.breaks.no_reading(timestamp);
    }

    /// Record that data was genuinely lost — the link dropped, or
    /// acquisition was stopped — as opposed to the meter merely going quiet.
    ///
    /// The graph cannot tell those apart from timestamps. This meter pauses
    /// its output for over a second while auto-ranging (measured: 462 ms then
    /// 1153 ms stepping 2.2MΩ → 22MΩ → 220MΩ, against a 97 ms steady
    /// cadence), which by elapsed time alone is indistinguishable from an
    /// unplugged cable. The App receives the disconnect and drives pause, so
    /// it states what happened instead of leaving the graph to infer it.
    ///
    /// Every sub-value trace breaks here too, with a `None` at its own last
    /// time: a loss says nothing about when the next point comes, and with no
    /// timestamp of its own the call has no other time to put it at.
    pub fn push_data_loss(&mut self) {
        self.touch();
        self.breaks.mark_data_loss();
        for o in &mut self.overlays {
            o.push_gap(self.max_points);
        }
        if let Some(last) = self.last_heard
            && self.losses.back() != Some(&last)
        {
            // Bounded as `silences` is.
            while self.losses.len() >= self.max_points.max(1) {
                self.losses.pop_front();
            }
            self.losses.push_back(last);
        }
    }

    /// Drop every reading and everything drawn from them, for a cleared
    /// session. [`Graph::restart_trace`] builds on it, so a per-trace field
    /// reset here is reset on a mode change too.
    pub fn clear(&mut self) {
        self.touch();
        self.history.clear();
        // `selected_series` deliberately survives: Ctrl+L clears the data, not
        // the user's choice of what to plot. `series_options` and
        // `trace_choice` survive too — the meter is still sending, and the
        // next sample refreshes the offer.
        self.overlays.clear();
        self.current_series = None;
        self.breaks = Breaks::default();
        self.lead_in = None;
        self.silences.clear();
        self.losses.clear();
        self.last_heard = None;
        self.main_missing_frames = 0;
        self.current_mode = None;
        self.current_unit.clear();
        self.levels = false;
        self.last_display_raw = None;
        self.origin = None;
        self.set_live(true);
        self.view_center = 0.0;
        // Drop any pinned Y range too: it was chosen for the old trace's
        // scale, and after a mode change keeping it would plot ohms against
        // volt bounds — the trace lands far outside the plot and the graph
        // just looks empty, with the old numbers still on the axis.
        // `reset_view()` releases it for the same reason.
        self.y_axis.release();
        self.cursors.clear();
        self.minimap_drag = MinimapDrag::None;
        self.box_zoom = None;
        self.minimap_level = None;
        self.restart_sequence();
        self.dash_phases = pattern::DashPhases::default();
        self.on_round_steps = false;
    }
}
