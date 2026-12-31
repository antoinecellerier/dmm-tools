//! The plotted series and the traces kept beside it: their points, what they
//! are called and what unit they are in, the sub-values the meter offers for
//! **Plot:**, and the swap that makes a kept trace the plotted one.

use dmm_lib::measurement::MainLabel;
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use std::borrow::Cow;
use std::collections::VecDeque;
use std::time::Instant;

use super::breaks::Breaks;
use super::{GapKind, Graph};

/// What the meter's main reading is called when the meter gives it no name
/// of its own: on the **Plot:** chip, and on the **Show:** chip of its trace
/// drawn beside a plotted sub-value. The graph's key for that trace, in English
/// whatever the language: what is drawn is [`Graph::series_text`].
pub(crate) const MAIN_SERIES: &str = "Main";

/// Consecutive frames without a sub-value before it is no longer offered —
/// and, if it was selected, before the selection is dropped. The gap
/// threshold has to pass too: see [`Graph::set_series_options`].
///
/// A single short or bit-clear frame from the UT181A isn't a mode change: it
/// gates its sub-values on both a status bit and the frame being long enough,
/// so one truncated reply omits them without the meter having moved. Three
/// consecutive frames without the label is.
pub(super) const SERIES_DROP_FRAMES: u32 = 3;

/// A data point with an absolute timestamp.
#[derive(Clone, Copy)]
pub(super) struct DataPoint {
    pub(super) time: Instant,
    pub(super) value: f64,
    /// The series was interrupted immediately before this point, and why —
    /// an overload produces no plottable value, so the line must break here
    /// even though the two neighbouring samples are adjacent in time.
    /// `None` when this point continues the previous one.
    pub(super) break_before: Option<GapKind>,
    /// Timestamp of the last non-plottable sample in that interruption, or
    /// with `break_band_late` the first OL sample.
    ///
    /// Bounds what we actually observed. If the meter goes over range and
    /// then the link drops, OL samples stop arriving and this stays at the
    /// last one we heard — everything after it is silence, not over-range.
    pub(super) break_last_sample: Option<Instant>,
    /// The interruption included a genuine loss of data, as reported by the
    /// App — not merely a quiet meter. See `push_data_loss`.
    pub(super) break_had_data_loss: bool,
    /// The meter showed a word instead of a reading before going over range:
    /// the band starts at `break_last_sample`, a gap before it. See
    /// `push_break`.
    pub(super) break_band_late: bool,
    /// Over-range readings since the trace began, up to this point: the
    /// histogram counts those between two points as the difference.
    pub(super) overloads_before: u64,
}

/// One point of a sub-value trace, at the time of the frame that carried it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OverlayPoint {
    pub(super) time: Instant,
    /// `None` breaks the trace here: the sub-value was over range, or the
    /// link was lost (`push_data_loss`).
    pub(super) value: Option<f64>,
}

/// One sub-value trace kept beside the plotted series: drawn while it is
/// switched on and its unit has an axis, kept in the background otherwise so
/// that **Plot:** can switch to it with its past.
///
/// Its points keep their own times rather than riding on the plotted
/// series' points: a meter that sends the parts of one reading in frames of
/// their own (the UT61E+'s AC+DC V) puts each at its own moment, and a frame
/// without the plotted series still carries them. A point is appended only
/// for frames that carry the label, so the single-display meters that make up
/// most of the device table pay nothing.
pub(super) struct OverlaySeries {
    pub(super) label: String,
    /// The unit of its axis, which its points are held in: see
    /// [`Graph::axis_of`]. A trace of another base unit than the plotted
    /// series is drawn on an axis of its own: see [`Graph::axis_units`].
    pub(super) unit: String,
    pub(super) points: VecDeque<OverlayPoint>,
    /// Frames since the last one that carried this sub-value; see
    /// [`Graph::stopped_for`].
    pub(super) missing_frames: u32,
}

impl OverlaySeries {
    /// A trace with no point yet, on the axis in `unit`.
    pub(super) fn new(label: &str, unit: &str) -> Self {
        Self {
            label: label.to_string(),
            unit: unit.to_string(),
            points: VecDeque::new(),
            missing_frames: 0,
        }
    }

    /// Break the trace after its last point, unless it breaks there already
    /// or has none.
    pub(super) fn push_gap(&mut self, max_points: usize) {
        if let Some(&OverlayPoint {
            time,
            value: Some(_),
        }) = self.points.back()
        {
            self.push(OverlayPoint { time, value: None }, max_points);
        }
    }

    /// Append a point, dropping the oldest once `max_points` are held — the
    /// bound that keeps a stream carrying only this sub-value, which never
    /// grows the history, from growing without limit.
    pub(super) fn push(&mut self, point: OverlayPoint, max_points: usize) {
        while self.points.len() >= max_points.max(1) {
            self.points.pop_front();
        }
        self.points.push_back(point);
    }
}

/// A sub-value the meter has offered for plotting, kept while it is sent.
pub(super) struct SeriesOption {
    pub(super) label: String,
    pub(super) unit: String,
    /// Consecutive offers that did not include it.
    pub(super) missing_frames: u32,
    /// Timestamp of the last frame that did.
    pub(super) last_seen: Instant,
}

impl Graph {
    /// What the main reading goes by: the meter's name for it, or
    /// [`MAIN_SERIES`].
    pub(crate) fn main_name(&self) -> &'static str {
        self.main_label.map_or(MAIN_SERIES, MainLabel::as_str)
    }

    /// Name the plotted series goes by: a sub-value's label, or
    /// [`Graph::main_name`].
    pub(crate) fn plotted_series_name(&self) -> String {
        self.current_series
            .clone()
            .unwrap_or_else(|| self.main_name().to_string())
    }

    /// What the main reading is called on screen: [`Graph::main_name`] in
    /// `l10n`'s language.
    pub(crate) fn main_text<'a>(&self, l10n: &'a Localizer) -> Cow<'a, str> {
        match self.main_label {
            Some(label) => l10n.main_label(label),
            None => tr!(l10n, "graph-plot-main"),
        }
    }

    /// What series `name` — [`Graph::main_name`] or a sub-value's label, as
    /// the graph keys its traces and the settings remember them — is called
    /// on screen.
    pub(crate) fn series_text<'a>(&self, l10n: &'a Localizer, name: &'a str) -> Cow<'a, str> {
        if name == self.main_name() {
            self.main_text(l10n)
        } else {
            l10n.label(TextKind::Aux, name)
        }
    }

    /// Whether `label` names the main reading's trace, drawn beside a
    /// plotted sub-value.
    pub(super) fn is_main_trace(&self, label: &str) -> bool {
        self.current_series.is_some() && label == self.main_name()
    }

    /// Mode of the trace being drawn, or `None` before the first sample.
    pub fn plotted_mode(&self) -> Option<&str> {
        self.current_mode.as_deref()
    }

    /// Unit of the series being plotted. The stats panel captions its
    /// visible-window block with this, which is not the meter's main unit
    /// when a sub-value is plotted.
    pub fn plotted_unit(&self) -> &str {
        &self.current_unit
    }

    /// The plotted unit while a reading is plotted, `None` before one: a
    /// unitless reading's "" is a unit, the absence of a reading is not.
    pub(super) fn plotted_unit_if_any(&self) -> Option<&str> {
        self.current_mode
            .as_ref()
            .map(|_| self.current_unit.as_str())
    }

    /// The units of the readings the graph holds or is offered: the
    /// plotted series', its sub-values' and the traces drawn over it. The
    /// reference field takes a unit among them for one of another quantity
    /// rather than no unit, as it does any unit a prefix goes on.
    pub(super) fn shown_units(&self) -> Vec<String> {
        let mut units = vec![self.current_unit.clone()];
        let others = self.series_options.iter().map(|o| &o.unit);
        for unit in others.chain(self.overlays.iter().map(|o| &o.unit)) {
            if !units.contains(unit) {
                units.push(unit.clone());
            }
        }
        units
    }

    /// Whether the plotted series is a level (an NCV bar), whose points
    /// are whole numbers: see [`PlotSample::levels`](super::PlotSample::levels).
    pub fn plots_levels(&self) -> bool {
        self.levels
    }

    /// Whether the history holds the meter's main reading rather than a
    /// sub-value.
    pub fn plots_main(&self) -> bool {
        self.current_series.is_none()
    }

    /// Decimals a figure of the plotted series is written with: four, or
    /// none for one of a level's own points, which is a whole number. A
    /// figure of a level's that isn't one of its points — a mean, a typed
    /// reference line, a height on the axis — gets one.
    pub fn decimals(&self, point: bool) -> usize {
        match (self.levels, point) {
            (false, _) => 4,
            (true, true) => 0,
            (true, false) => 1,
        }
    }

    /// Sub-value traces kept beside the plotted series, drawn or not — what
    /// the Buffer size hint multiplies its per-point cost by.
    pub fn overlays_len(&self) -> usize {
        self.overlays.len()
    }

    /// Offer the sub-values this frame carries, as (label, resolved unit),
    /// for the toolbar's series selector. `now` is the frame's timestamp.
    ///
    /// An option outlives frames that lack it: it is dropped only once
    /// [`SERIES_DROP_FRAMES`] consecutive frames went without it *and* it has
    /// not been seen for longer than the gap threshold. The frame count alone
    /// would drop a sub-value the meter sends every other frame (the UT61E+'s
    /// AC+DC V) or less; the time alone would drop every option across a
    /// pause. A selection whose option is dropped falls back to the main
    /// reading — the meter left the mode that produced it. Dropping it on the
    /// first frame instead would throw the trace away every time one reply
    /// arrives short or with the sub-value bit clear.
    pub fn set_series_options(&mut self, options: &[(&str, &str)], now: Instant) {
        for o in &mut self.series_options {
            match options.iter().find(|(label, _)| *label == o.label) {
                Some(&(_, unit)) => {
                    o.missing_frames = 0;
                    o.last_seen = now;
                    if o.unit != unit {
                        o.unit = unit.to_string();
                    }
                }
                None => o.missing_frames += 1,
            }
        }
        let threshold = self.gap_threshold_secs;
        self.series_options.retain(|o| {
            let unseen = now
                .checked_duration_since(o.last_seen)
                .is_some_and(|d| d.as_secs_f64() > threshold);
            o.missing_frames < SERIES_DROP_FRAMES || !unseen
        });
        let kept = self.series_options.len();
        for &(label, unit) in options {
            if !self.series_options.iter().any(|o| o.label == label) {
                self.series_options.push(SeriesOption {
                    label: label.to_string(),
                    unit: unit.to_string(),
                    missing_frames: 0,
                    last_seen: now,
                });
            }
        }
        if self.series_options.len() > kept {
            // One that is back takes its turn again.
            let mut options = std::mem::take(&mut self.series_options);
            options.sort_by_key(|o| self.turn_of(&o.label));
            self.series_options = options;
        }
        if let Some(sel) = &self.selected_series
            && !self.series_options.iter().any(|o| &o.label == sel)
        {
            self.selected_series = None;
        }
    }

    /// The sub-value label currently selected for plotting, or `None` for the
    /// meter's main reading.
    #[cfg(test)]
    pub fn selected_series(&self) -> Option<&str> {
        self.selected_series.as_deref()
    }

    /// The selected sub-value with the unit it was last offered in, or
    /// `None` while the main reading is plotted.
    pub fn selected_series_offer(&self) -> Option<(&str, &str)> {
        let sel = self.selected_series.as_deref()?;
        self.series_options
            .iter()
            .find(|o| o.label == sel)
            .map(|o| (o.label.as_str(), o.unit.as_str()))
    }

    /// Make the **Plot:** choice the plotted series now, where its trace is
    /// kept beside the plotted one; `false` when it is not:
    /// [`Graph::draw_picked`] fills it in first.
    pub(crate) fn swap_to_selected(&mut self) -> bool {
        let series = self.selected_series.clone();
        if self.current_series == series {
            return false;
        }
        let name = series.as_deref().unwrap_or(self.main_name());
        let Some(unit) = self
            .overlays
            .iter()
            .find(|o| o.label == name)
            .map(|o| o.unit.clone())
        else {
            return false;
        };
        self.swap_plotted_series(series.as_deref(), &unit)
    }

    /// Plot `series`, in `unit`, in place of the current one by swapping the
    /// two traces: the one of that name kept beside the plotted series becomes
    /// the plotted one, and the plotted one is kept beside it under its own
    /// name. `false`, touching nothing, when no such trace is kept in `unit`.
    ///
    /// The time axis and the cursors still apply. A switch to another unit
    /// moves the Y axis to it and releases a pinned Y range, chosen for the
    /// old unit's scale. A break in a sub-value's trace carries no reason, so
    /// on becoming the plotted series it is drawn as a gap, an over-range
    /// stretch included.
    pub(super) fn swap_plotted_series(&mut self, series: Option<&str>, unit: &str) -> bool {
        let incoming_name = series.unwrap_or(self.main_name());
        let Some(i) = self
            .overlays
            .iter()
            .position(|o| o.label == incoming_name && o.unit == unit)
        else {
            return false;
        };
        self.touch();
        let incoming = std::mem::take(&mut self.overlays[i].points);
        let incoming_missing = self.overlays[i].missing_frames;

        let mut outgoing: VecDeque<OverlayPoint> = VecDeque::with_capacity(self.history.len());
        let mut prev: Option<Instant> = None;
        for p in self.history.drain(..) {
            if let (Some(_), Some(time)) = (p.break_before, prev) {
                outgoing.push_back(OverlayPoint { time, value: None });
            }
            outgoing.push_back(OverlayPoint {
                time: p.time,
                value: Some(p.value),
            });
            prev = Some(p.time);
        }
        if let (Some(_), Some(time)) = (self.breaks.kind, prev) {
            outgoing.push_back(OverlayPoint { time, value: None });
        }
        while outgoing.len() > self.max_points.max(1) {
            outgoing.pop_front();
        }

        let mut pending = None;
        for p in incoming {
            match p.value {
                Some(value) => self.history.push_back(DataPoint {
                    time: p.time,
                    value,
                    break_before: pending.take(),
                    break_last_sample: None,
                    break_had_data_loss: false,
                    break_band_late: false,
                    overloads_before: 0,
                }),
                None => pending = Some(GapKind::NoData),
            }
        }
        self.breaks = Breaks {
            kind: pending,
            ..Breaks::default()
        };
        // The plotted series' opening over-range stretch went with it.
        self.lead_in = None;

        self.overlays[i] = OverlaySeries {
            label: self
                .current_series
                .take()
                .unwrap_or_else(|| self.main_name().to_string()),
            unit: std::mem::replace(&mut self.current_unit, unit.to_string()),
            points: outgoing,
            // A stop in progress goes along with each trace, or a series
            // already missing for a few frames would be drawn straight across
            // the rest of its absence.
            missing_frames: self.main_missing_frames,
        };
        if self.overlays[i].unit != unit {
            self.y_axis.release();
        }
        self.main_missing_frames = incoming_missing;
        self.current_series = series.map(str::to_owned);
        self.minimap_level = None;
        self.restart_sequence();
        self.last_display_raw = None;
        true
    }

    /// Pick a series under **Plot:**, as the toolbar does.
    #[cfg(test)]
    pub(crate) fn select_series(&mut self, label: Option<&str>) {
        self.selected_series = label.map(str::to_owned);
    }

    /// Labels the series selector offers, in order.
    #[cfg(test)]
    pub(super) fn series_option_labels(&self) -> Vec<&str> {
        self.series_options
            .iter()
            .map(|o| o.label.as_str())
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn overlay_labels(&self) -> Vec<&str> {
        self.overlays.iter().map(|o| o.label.as_str()).collect()
    }

    #[cfg(test)]
    pub(crate) fn overlay_values(&self, label: &str) -> Vec<Option<f64>> {
        self.overlay(label).points.iter().map(|p| p.value).collect()
    }

    /// An overlay's points as (seconds from origin, value).
    #[cfg(test)]
    pub(super) fn overlay_points(&self, label: &str) -> Vec<(f64, Option<f64>)> {
        self.overlay(label)
            .points
            .iter()
            .map(|p| (self.elapsed_secs(p.time), p.value))
            .collect()
    }

    #[cfg(test)]
    pub(super) fn overlay(&self, label: &str) -> &OverlaySeries {
        self.overlays
            .iter()
            .find(|o| o.label == label)
            .unwrap_or_else(|| panic!("no overlay {label:?}"))
    }
}
