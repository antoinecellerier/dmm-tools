//! Which lines the graph draws beside the plotted one: the user's choice of
//! them, or the first ones the meter sends, and the places the graph keeps
//! for them.
//!
//! There are [`MAX_OVERLAYS`] places, [`Graph::overlays`], and a line's
//! place gives it its colour and dash. A line keeps its place, and is
//! recorded, while it is switched off: until one the user chooses needs it.
//! A line without a place that the user picks is filled in ([`super::past`]).
//! A meter that sends no more values than there are places has them all kept.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use dmm_lib::transform::{RAW_LABEL, prefix_ratio};

use super::Graph;
use super::plot_axes::MAX_AXES;
use super::plotted::OverlaySeries;
use crate::settings::chosen_among;

/// Most lines drawn beside the plotted series, in its unit or another, and
/// the places the graph keeps for them: more would be hard to tell apart.
/// Most meters send no more sub-values than this.
pub(super) const MAX_OVERLAYS: usize = 4;

/// What decides, for each sub-value, whether its line is drawn.
#[derive(Debug, Default)]
pub(super) struct TraceChoice {
    /// The user's choice in the mode plotted, by label, as the settings keep
    /// it ([`Graph::set_trace_choice`]): empty until there is one.
    named: BTreeMap<String, bool>,
    /// The choice for another mode than the one plotted, with that mode,
    /// until the graph restarts on it. A frame may never get there: the
    /// graph plots nothing of a word shown instead of a reading.
    next: Option<(String, BTreeMap<String, bool>)>,
    /// The sub-values of the mode plotted, by label, in the sets they come
    /// in, the one sent last at the end ([`Graph::learn_set`]).
    sets: Vec<Vec<String>>,
    /// The labels that are off until the user chooses.
    off: BTreeSet<String>,
    /// The labels switched off for the session, whatever the choice says,
    /// until the user switches them on: see [`Graph::hide_overlay`].
    off_for_now: HashSet<String>,
}

/// How a line stands: drawn, or why it isn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LineState {
    Drawn,
    /// Switched off.
    Hidden,
    /// Switched off, with [`MAX_OVERLAYS`] lines drawn already.
    Crowded,
    /// No axis for its unit.
    Refused(AxisRefusal),
}

impl LineState {
    /// Whether the user can switch the line on or off.
    pub(super) fn can_toggle(self) -> bool {
        matches!(self, Self::Drawn | Self::Hidden)
    }
}

/// Why a sub-value's unit gets no Y axis: see [`Graph::axis_refusal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AxisRefusal {
    /// [`MAX_AXES`] units are drawn already.
    Full,
    /// The window is too narrow for its axis.
    Narrow,
}

/// A line the graph draws, or could, beside the plotted one.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    pub(super) label: String,
    /// The unit of its axis: see [`Graph::axis_of`].
    pub(super) unit: String,
    /// Its place among [`Graph::overlays`], if it has one.
    pub(super) place: Option<usize>,
    pub(super) state: LineState,
}

impl Graph {
    /// Take the user's choice of lines for the readings of `meter` about to
    /// come: `named` for their `mode`, on and off by label, and the labels
    /// `off` until there is one. Asked for before each reading; in another
    /// mode than the one plotted, it counts from the restart on.
    pub(crate) fn set_trace_choice(
        &mut self,
        meter: &'static str,
        mode: &str,
        named: &BTreeMap<String, bool>,
        off: &BTreeSet<String>,
    ) {
        self.meter = meter;
        if self.plotted_mode().is_some_and(|plotted| plotted != mode) {
            self.trace_choice.next = Some((mode.to_owned(), named.clone()));
        } else {
            self.trace_choice.next = None;
            // A choice made since is on its way to where `named` comes from.
            if self.traces_chosen.is_none() && self.trace_choice.named != *named {
                self.trace_choice.named.clone_from(named);
            }
        }
        if self.trace_choice.off != *off {
            self.trace_choice.off.clone_from(off);
        }
    }

    /// The graph restarts on `mode`: take the choice waiting for it, and with
    /// `new_mode` forget the last one's sub-values.
    pub(super) fn restart_choice(&mut self, mode: &str, new_mode: bool) {
        let choice = &mut self.trace_choice;
        if let Some((_, named)) = choice.next.take_if(|(next, _)| next == mode) {
            choice.named = named;
        }
        if new_mode {
            choice.sets.clear();
        }
    }

    /// Readings of another meter or file follow: which sub-values the last
    /// one sent says nothing of theirs.
    pub(crate) fn start_new_source(&mut self) {
        self.series_options.clear();
        self.trace_choice.sets.clear();
    }

    /// Take in which sub-values the frame about to be plotted offers.
    ///
    /// A meter can send another set of them under the same mode name (a
    /// UT181A's comparison, then its MIN/MAX), each with a choice of its own.
    /// Those that come together are of one set, whichever of them a frame
    /// leaves out. A Scale's Raw comes with any of them and is of none.
    pub(super) fn learn_set(&mut self) {
        let options = self.series_options.iter();
        let coming: Vec<&str> = options
            .filter(|o| o.missing_frames == 0 && o.label != RAW_LABEL)
            .map(|o| o.label.as_str())
            .collect();
        if coming.is_empty() {
            return;
        }
        let sets = std::mem::take(&mut self.trace_choice.sets);
        let (known, mut sets): (Vec<_>, Vec<_>) = sets
            .into_iter()
            .partition(|set| set.iter().any(|label| coming.contains(&label.as_str())));
        let mut set: Vec<String> = known.into_iter().flatten().collect();
        for label in coming {
            if !set.iter().any(|l| l == label) {
                set.push(label.to_owned());
            }
        }
        if set.len() > MAX_OVERLAYS {
            // One that stopped leaves its turn to those that come.
            set.sort_by_key(|label| !self.is_offered(label));
        }
        sets.push(set);
        self.trace_choice.sets = sets;
    }

    fn is_offered(&self, label: &str) -> bool {
        self.series_options.iter().any(|o| o.label == label)
    }

    fn has_a_place(&self, label: &str) -> bool {
        self.overlays.iter().any(|o| o.label == label)
    }

    /// The turn of the sub-value `label` among those of the mode plotted; one
    /// not of them comes last.
    pub(super) fn turn_of(&self, label: &str) -> usize {
        let mut known = self.trace_choice.sets.iter().flatten();
        known.position(|l| l == label).unwrap_or(usize::MAX)
    }

    /// The set of sub-values the meter is sending, if any.
    fn set_sent(&self) -> Vec<&str> {
        let set = self.trace_choice.sets.last();
        set.filter(|set| set.iter().any(|label| self.is_offered(label)))
            .map_or_else(Vec::new, |set| set.iter().map(String::as_str).collect())
    }

    /// The set the sub-value `label` is of.
    fn set_of<'a>(&'a self, label: &'a str) -> Vec<&'a str> {
        let mut sets = self.trace_choice.sets.iter();
        match sets.find(|set| set.iter().any(|l| l == label)) {
            Some(set) => set.iter().map(String::as_str).collect(),
            None if label == RAW_LABEL => self.set_sent(),
            None => vec![label],
        }
    }

    /// The sub-values of `set`, and a Scale's Raw, each with whether its line
    /// is to be drawn while the main reading is plotted: as the user chose,
    /// or one of the first.
    fn choices<'a>(&'a self, set: Vec<&'a str>) -> Vec<(&'a str, bool)> {
        let choice = &self.trace_choice;
        let mut labels = set;
        if self.is_offered(RAW_LABEL) || self.has_a_place(RAW_LABEL) {
            // Chosen, it has its place before the automatic ones.
            let chosen = choice.named.get(RAW_LABEL) == Some(&true);
            labels.insert(if chosen { 0 } else { labels.len() }, RAW_LABEL);
        }
        let chosen = chosen_among(&choice.named, &labels);
        let labels = labels.into_iter().zip(chosen).enumerate();
        labels
            .map(|(i, (label, chosen))| {
                let first = i < MAX_OVERLAYS && !choice.off.contains(label);
                let on = chosen.unwrap_or(first) && !choice.off_for_now.contains(label);
                (label, on)
            })
            .collect()
    }

    /// Whether the line `label` is to be drawn while the main reading is
    /// plotted.
    fn chosen(&self, label: &str) -> bool {
        let choices = self.choices(self.set_of(label));
        choices.into_iter().any(|(l, on)| l == label && on)
    }

    /// Whether the user switched a kept trace off, or left it off: the main
    /// reading's by its own chip ([`Graph::main_hidden`]).
    pub(super) fn is_hidden(&self, o: &OverlaySeries) -> bool {
        if self.is_main_trace(&o.label) {
            self.main_hidden
        } else {
            !self.chosen(&o.label)
        }
    }

    /// The lines beside the plotted series that must have a place, by label:
    /// those chosen, as many as there are places, but for the last place
    /// while a sub-value is plotted, which is the main reading's.
    pub(super) fn placed(&self) -> Vec<&str> {
        let plotted = self.current_series.as_deref();
        let choices = self.choices(self.set_sent()).into_iter();
        choices
            .filter(|&(label, on)| on && Some(label) != plotted)
            .map(|(label, _)| label)
            .take(self.places())
            .chain(plotted.map(|_| self.main_name()))
            .collect()
    }

    /// The places for sub-values.
    fn places(&self) -> usize {
        MAX_OVERLAYS - usize::from(self.current_series.is_some())
    }

    /// Whether there is a place for each of `labels`.
    fn have_places<'a>(&self, labels: impl IntoIterator<Item = &'a str>) -> bool {
        let plotted = self.current_series.as_deref();
        let labels = labels.into_iter().filter(|label| Some(*label) != plotted);
        labels.count() <= self.places()
    }

    /// Give each sub-value of a frame, `(label, unit, value)`, its place: a
    /// free one, or for a line that must have one, that of a line that need
    /// not. Its trace starts with its first point here: a value comes in for
    /// the first time, or takes the place of one that no longer does. What
    /// the user picks starts with its past ([`Graph::draw_picked`]).
    pub(super) fn place_overlays(&mut self, overlays: &[(&str, &str, Option<f64>)]) {
        if overlays.iter().all(|(label, ..)| self.has_a_place(label)) {
            return;
        }
        let sent = self.choices(self.set_sent());
        let all = self.have_places(sent.into_iter().map(|(label, _)| label));
        let placed: Vec<String> = self.placed().into_iter().map(str::to_owned).collect();
        for &(label, unit, _) in overlays {
            let must = placed.iter().any(|l| l == label);
            if (all || must) && !self.has_a_place(label) {
                let trace = OverlaySeries::new(label, self.axis_of(unit));
                self.place(trace, must, &placed);
            }
        }
    }

    /// Give `trace` a free place, or if it `must` have one, the first whose
    /// line isn't among `placed`. With neither it is dropped.
    pub(super) fn place(&mut self, trace: OverlaySeries, must: bool, placed: &[String]) {
        if self.overlays.len() < MAX_OVERLAYS {
            self.overlays.push(trace);
        } else if must
            && let Some(i) = self
                .overlays
                .iter()
                .position(|o| !placed.contains(&o.label))
        {
            self.touch();
            self.overlays[i] = trace;
        }
    }

    /// The unit of the axis a value in `unit` is drawn on: the plotted one,
    /// or that of a kept trace, where `unit` is another prefix of it. The
    /// lines of one base unit share one axis, in one prefix.
    pub(super) fn axis_of<'a>(&'a self, unit: &'a str) -> &'a str {
        std::iter::once(self.current_unit.as_str())
            .chain(self.overlays.iter().map(|o| o.unit.as_str()))
            .find(|axis| prefix_ratio(unit, axis).is_some())
            .unwrap_or(unit)
    }

    /// The unit a kept trace is in; the plotted unit for one no longer kept.
    pub(super) fn overlay_unit(&self, label: &str) -> &str {
        self.overlays
            .iter()
            .find(|o| o.label == label)
            .map_or(self.current_unit.as_str(), |o| o.unit.as_str())
    }

    /// The drawn overlays the user has not switched off, paired with their
    /// index.
    ///
    /// The index is the overlay's position among the kept ones, which is what
    /// keys its colour and line style — so hiding one, or an axis shed for
    /// width, does not reshuffle the palette of the others.
    pub(super) fn shown_overlays(&self) -> impl Iterator<Item = (usize, &OverlaySeries)> {
        let units = self.drawn_units();
        self.overlays
            .iter()
            .enumerate()
            .filter(move |(_, o)| units.contains(&o.unit.as_str()) && !self.is_hidden(o))
    }

    /// Each line the graph draws or could beside the plotted one. In the
    /// order of their places while each has one, else in the meter's, so
    /// that a line keeps its turn as it is switched on; the main reading's
    /// is then the last.
    pub(super) fn lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        let kept = self.overlays.iter().enumerate().map(|(i, o)| Line {
            label: o.label.clone(),
            unit: o.unit.clone(),
            place: Some(i),
            state: if self.is_hidden(o) {
                LineState::Hidden
            } else {
                LineState::Drawn
            },
        });
        let kept: Vec<Line> = kept.collect();
        let plotted = self.current_series.as_deref();
        for option in self
            .series_options
            .iter()
            .filter(|o| Some(&*o.label) != plotted)
        {
            let known = kept.iter().find(|line| line.label == option.label);
            lines.push(known.cloned().unwrap_or_else(|| Line {
                label: option.label.clone(),
                unit: self.axis_of(&option.unit).to_string(),
                place: None,
                state: LineState::Hidden,
            }));
        }
        if lines.iter().all(|line| line.place.is_some()) {
            lines = kept;
        } else {
            // No longer sent, then the main reading.
            let (main, gone): (Vec<_>, Vec<_>) = kept
                .into_iter()
                .filter(|k| !lines.iter().any(|line| line.label == k.label))
                .partition(|line| self.is_main_trace(&line.label));
            lines.extend(gone);
            lines.extend(main);
        }

        for line in &mut lines {
            if let Some(refusal) = self.axis_refusal(&line.unit) {
                line.state = LineState::Refused(refusal);
            }
        }
        // The main reading's place is its own, drawn or not.
        let drawn = lines
            .iter()
            .filter(|line| line.state == LineState::Drawn || self.is_main_trace(&line.label))
            .count();
        for line in &mut lines {
            if drawn >= MAX_OVERLAYS
                && line.state == LineState::Hidden
                && !self.is_main_trace(&line.label)
            {
                line.state = LineState::Crowded;
            }
        }
        lines
    }

    /// Why a line in `unit` has no axis, if it hasn't: the window is too
    /// narrow for any but the plotted unit's, or they are all taken. `None`
    /// while it has one, or while switched off with one free to take.
    pub(super) fn axis_refusal(&self, unit: &str) -> Option<AxisRefusal> {
        let units = self.axis_units();
        if unit == self.current_unit {
            None
        } else if self.axis_room == 1 {
            Some(AxisRefusal::Narrow)
        } else {
            (units.len() == MAX_AXES && !units.contains(&unit)).then_some(AxisRefusal::Full)
        }
    }

    /// The user switched the line `label` on or off, by its **Show:** chip
    /// or in the list: flip it, and leave the choice for the settings to
    /// remember ([`Graph::take_trace_choice`]). It names the whole set the
    /// line is of, as it stands, those the meter leaves out now too: one it
    /// didn't name would be off once back. Of another set it says nothing.
    ///
    /// The main reading's own line flips [`Graph::main_hidden`] instead and
    /// leaves nothing to remember: kept, it would hide that reading on the
    /// next meter to plot a sub-value.
    pub(crate) fn click_overlay_chip(&mut self, label: String) {
        if self.is_main_trace(&label) {
            self.main_hidden = !self.main_hidden;
            return;
        }
        let choices = self.choices(self.set_of(&label)).into_iter();
        let mut named: BTreeMap<String, bool> =
            choices.map(|(label, on)| (label.to_owned(), on)).collect();
        // One without a place isn't drawn, though it may be chosen.
        let has_a_place = self.has_a_place(&label);
        let on = !has_a_place || !self.chosen(&label);
        named.insert(label.clone(), on);
        if on {
            self.trace_choice.off_for_now.remove(&label);
        }
        self.leave_out_the_undrawn(&label, &mut named);
        self.trace_choice.named.extend(named.clone());
        if !has_a_place {
            self.place_picked(&label);
            self.picked = true;
        }
        self.traces_chosen = Some(named);
    }

    /// Give the line `label`, which the user picked, a place, its trace to be
    /// filled in by [`Graph::draw_picked`].
    pub(super) fn place_picked(&mut self, label: &str) {
        let unit = self.series_options.iter().find(|o| o.label == label);
        let unit = unit.map_or("", |o| o.unit.as_str());
        let trace = OverlaySeries::new(label, self.axis_of(unit));
        let placed: Vec<String> = self.placed().into_iter().map(str::to_owned).collect();
        self.place(trace, true, &placed);
    }

    /// Switch off in `named` the lines that are on but not drawn, but for
    /// `label`, the one the user switched: of a meter that sends more values
    /// than there are places, one waiting for a place or an axis would come
    /// in where the user makes room for another. One waiting for a wider
    /// window, or for the meter to send it again, goes only where its place
    /// is needed.
    fn leave_out_the_undrawn(&self, label: &str, named: &mut BTreeMap<String, bool>) {
        if self.have_places(named.keys().map(String::as_str)) {
            return;
        }
        let lines = self.lines();
        let coming = |label: &str| {
            let mut options = self.series_options.iter();
            options.any(|o| o.label == label && o.missing_frames == 0)
        };
        let others = self.choices(self.set_of(label)).into_iter().rev();
        let others = others.map(|(other, _)| other);
        for other in others.filter(|l| *l != label && Some(*l) != self.current_series.as_deref()) {
            let line = lines.iter().find(|line| line.label == other);
            let waits = match line.map(|line| (line.state, line.place)) {
                Some((LineState::Drawn, _)) => continue,
                Some((LineState::Refused(AxisRefusal::Narrow), Some(_))) => true,
                Some((_, Some(_))) => false,
                _ => !coming(other),
            };
            let on = named.iter().filter(|(_, on)| **on);
            if !waits || !self.have_places(on.map(|(l, _)| l.as_str())) {
                named.insert(other.to_owned(), false);
            }
        }
    }

    /// Switch one line off until the user switches it on, whatever they
    /// chose before. Nothing is remembered of it.
    pub(crate) fn hide_overlay(&mut self, label: &str) {
        self.trace_choice.off_for_now.insert(label.to_string());
    }

    /// The lines the user chose since the last call, on and off by label,
    /// with the mode they are of, for the settings to remember.
    pub(crate) fn take_trace_choice(&mut self) -> Option<(String, BTreeMap<String, bool>)> {
        let chosen = self.traces_chosen.take()?;
        Some((self.current_mode.clone()?, chosen))
    }

    /// The lines drawn beside the plotted one, by label.
    #[cfg(test)]
    pub(crate) fn drawn_lines(&self) -> Vec<String> {
        let drawn = self.shown_overlays().map(|(_, o)| o.label.clone());
        drawn.collect()
    }

    /// How the line `label` stands.
    #[cfg(test)]
    pub(super) fn line_state(&self, label: &str) -> LineState {
        let line = self.lines().into_iter().find(|line| line.label == label);
        line.unwrap_or_else(|| panic!("no line {label:?}")).state
    }

    /// Whether the line `label` is drawn beside the plotted series.
    #[cfg(test)]
    pub(crate) fn line_drawn(&self, label: &str) -> bool {
        self.line_state(label) == LineState::Drawn
    }
}
