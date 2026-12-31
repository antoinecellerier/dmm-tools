//! The past of a line the user picks that the graph kept no trace of,
//! filled in from the readings the app keeps, so that it draws as if it had
//! been recorded since the graph started. One pass over them, at the click:
//! each reading goes through [`Graph::record`], as it would have on arrival.
//!
//! The line starts where the readings do, which can be later than the graph
//! (their bound counts frames, a trace's its points), and a stop in it is
//! judged by the sample interval in force now.

use std::time::Instant;

use super::Graph;
use super::plotted::OverlaySeries;

/// What a frame has of one sub-value: its unit and value, the value `None`
/// over range, or nothing.
pub(crate) type InFrame<'a> = Option<(&'a str, Option<f64>)>;

/// A line whose past is asked for.
pub(crate) struct PastOf {
    pub(crate) label: String,
    /// The series plotted, by label, which it is drawn beside; `None` for
    /// the main reading.
    pub(crate) plotted: Option<String>,
    /// The mode plotted.
    pub(crate) mode: String,
    /// When the graph last started: no reading before it counts.
    pub(crate) since: Instant,
}

impl Graph {
    /// The user picked `series` under **Plot:**, `None` the main reading. A
    /// kept one is plotted at once, any other by [`Graph::draw_picked`].
    pub(crate) fn pick_series(&mut self, series: Option<String>) {
        self.selected_series = series;
        self.swap_to_selected();
        self.picked = true;
    }

    /// Draw what the user picked since the last call: plot the series picked
    /// under **Plot:**, and give every line to be drawn that has no place one,
    /// each with its past. `past` hands over, oldest first, each kept frame
    /// that sub-values are taken from: its time, and what it has of the line.
    pub(crate) fn draw_picked(
        &mut self,
        past: impl Fn(&PastOf, &mut dyn FnMut(Instant, InFrame<'_>)),
    ) {
        if !std::mem::take(&mut self.picked) {
            return;
        }
        self.plot_picked(&past);
        // The lines the pick leaves to be drawn: with the main reading
        // plotted again there is a place for one more.
        let placed: Vec<String> = self.placed().into_iter().map(str::to_owned).collect();
        for label in &placed {
            let sent = self.series_options.iter().any(|o| o.label == *label);
            if sent && !self.overlays.iter().any(|o| o.label == *label) {
                self.place_picked(label);
            }
        }
        for i in 0..self.overlays.len() {
            if self.overlays[i].points.is_empty() {
                self.fill_in(i, &past);
            }
        }
    }

    /// Plot the series picked, if it is not yet: filled in as a line beside
    /// the plotted one, over the places there are for a moment, it changes
    /// places with it. Without a reading to draw it is left to the next one,
    /// which restarts the graph on it.
    fn plot_picked(&mut self, past: &impl Fn(&PastOf, &mut dyn FnMut(Instant, InFrame<'_>))) {
        let picked = self.selected_series.clone();
        if self.current_series == picked || self.swap_to_selected() {
            return;
        }
        let label = picked.as_deref().unwrap_or(self.main_name());
        let unit = self.series_options.iter().find(|o| o.label == label);
        let unit = unit.map_or("", |o| o.unit.as_str());
        let trace = OverlaySeries::new(label, self.axis_of(unit));
        let i = self.overlays.len();
        self.overlays.push(trace);
        self.fill_in(i, past);
        if self.overlays[i].points.is_empty() {
            self.overlays.pop();
            return;
        }
        self.swap_to_selected();
        // The one plotted before takes a place if it is to be drawn, or if
        // one is free.
        let Some(before) = self.overlays.pop() else {
            return;
        };
        let placed: Vec<String> = self.placed().into_iter().map(str::to_owned).collect();
        let must = placed.contains(&before.label);
        self.place(before, must, &placed);
    }

    /// Fill the empty trace `i` in with its past.
    fn fill_in(&mut self, i: usize, past: &impl Fn(&PastOf, &mut dyn FnMut(Instant, InFrame<'_>))) {
        let (Some(mode), Some(since)) = (self.current_mode.clone(), self.origin) else {
            return;
        };
        self.touch();
        let of = PastOf {
            label: self.overlays[i].label.clone(),
            plotted: self.current_series.clone(),
            mode,
            since,
        };
        let mut losses = self.losses.clone().into_iter().peekable();
        let mut last_unit = String::new();
        past(&of, &mut |at, found| {
            while losses.next_if(|&lost| lost < at).is_some() {
                self.overlays[i].push_gap(self.max_points);
            }
            if let Some((unit, Some(_))) = found
                && last_unit != unit
            {
                last_unit = unit.to_string();
            }
            self.record(i, at, found);
        });
        if losses.next().is_some() {
            self.overlays[i].push_gap(self.max_points);
        }
        // Once, to where the axis would have followed the line to: in step
        // with each reading, every change of prefix goes over all its points.
        if !last_unit.is_empty() {
            self.step_axis(i, &last_unit);
        }
    }

    /// Drop the line `label` and its place, as if another had needed it.
    #[cfg(test)]
    pub(crate) fn forget_line(&mut self, label: &str) {
        self.overlays.retain(|o| o.label != label);
    }

    /// The line `label`, plotted or beside it, for a test to compare: its
    /// unit, its points and the frames it has been missing from.
    #[cfg(test)]
    pub(crate) fn line_points(&self, label: &str) -> LinePoints {
        if self.current_series.as_deref().unwrap_or(self.main_name()) == label {
            let points = self.history.iter();
            let points = points.map(|p| (p.time, Some(p.value), p.break_before.is_some()));
            let missing = self.main_missing_frames;
            return (self.current_unit.clone(), points.collect(), missing);
        }
        let line = self.overlays.iter().find(|o| o.label == label);
        let line = line.unwrap_or_else(|| panic!("no line {label:?}"));
        let points = line.points.iter().map(|p| (p.time, p.value, false));
        (line.unit.clone(), points.collect(), line.missing_frames)
    }
}

/// See [`Graph::line_points`]. A point of the plotted series says whether the
/// line breaks before it.
#[cfg(test)]
pub(crate) type LinePoints = (String, Vec<(Instant, Option<f64>, bool)>, u32);
