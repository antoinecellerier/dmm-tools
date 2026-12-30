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

use dmm_lib::transform::prefix_ratio;

use super::{
    AxisRefusal, Graph, MAX_AXES, MAX_OVERLAYS, OverlaySeries, SERIES_DROP_FRAMES, SeriesOption,
};

/// What decides, for each sub-value, whether its line is drawn.
#[derive(Debug, Default)]
pub(super) struct TraceChoice {
    /// The user's choice in the mode plotted, by label, as the settings keep
    /// it ([`Graph::set_trace_choice`]): empty until there is one.
    named: BTreeMap<String, bool>,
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
    /// come: `named` for their mode, on and off by label, and the labels
    /// `off` until there is one. Asked for before each reading.
    pub(crate) fn set_trace_choice(
        &mut self,
        meter: &'static str,
        named: &BTreeMap<String, bool>,
        off: &BTreeSet<String>,
    ) {
        self.meter = meter;
        // A choice made since is on its way to where `named` comes from.
        if self.traces_chosen.is_none() && self.trace_choice.named != *named {
            self.trace_choice.named.clone_from(named);
        }
        if self.trace_choice.off != *off {
            self.trace_choice.off.clone_from(off);
        }
    }

    /// The sub-values the meter is sending, in the order first offered.
    fn sent(&self) -> impl Iterator<Item = &SeriesOption> {
        self.series_options
            .iter()
            .filter(|o| o.missing_frames < SERIES_DROP_FRAMES)
    }

    /// The sub-values the meter is sending, by label, each with whether its
    /// line is to be drawn while the main reading is plotted: as the user
    /// chose, or one of the first the meter sends. A value the user's choice
    /// doesn't name is off beside one it does.
    fn choices(&self) -> Vec<(&str, bool)> {
        let choice = &self.trace_choice;
        let labels: Vec<&str> = self.sent().map(|o| o.label.as_str()).collect();
        let own = labels.iter().any(|label| choice.named.contains_key(*label));
        let on = |i: usize, label: &str| {
            let on = if own {
                choice.named.get(label) == Some(&true)
            } else {
                i < MAX_OVERLAYS && !choice.off.contains(label)
            };
            on && !choice.off_for_now.contains(label)
        };
        let labels = labels.into_iter().enumerate();
        labels.map(|(i, label)| (label, on(i, label))).collect()
    }

    /// Whether the line `label` is to be drawn while the main reading is
    /// plotted: one of [`Graph::choices`], or one the meter no longer sends,
    /// which stays as it was.
    fn chosen(&self, label: &str) -> bool {
        let choices = self.choices();
        match choices.iter().find(|(l, _)| *l == label) {
            Some(&(_, on)) => on,
            None => {
                let choice = &self.trace_choice;
                let named = choice.named.get(label).copied();
                named.unwrap_or(!choice.off.contains(label)) && !choice.off_for_now.contains(label)
            }
        }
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
        let choices = self.choices().into_iter();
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

    /// Whether there is a place for every line, drawn or not.
    fn all_have_a_place(&self) -> bool {
        let plotted = self.current_series.as_deref();
        self.sent().filter(|o| Some(&*o.label) != plotted).count() <= self.places()
    }

    /// Give each sub-value of a frame, `(label, unit, value)`, its place: a
    /// free one, or for a line that must have one, that of a line that need
    /// not. Its trace starts with its first point here: a value comes in for
    /// the first time, or takes the place of one that no longer does. What
    /// the user picks starts with its past ([`Graph::draw_picked`]).
    pub(super) fn place_overlays(&mut self, overlays: &[(&str, &str, Option<f64>)]) {
        if overlays
            .iter()
            .all(|(label, ..)| self.overlays.iter().any(|o| o.label == *label))
        {
            return;
        }
        let all = self.all_have_a_place();
        let placed: Vec<String> = self.placed().into_iter().map(str::to_owned).collect();
        for &(label, unit, _) in overlays {
            let must = placed.iter().any(|l| l == label);
            if (all || must) && !self.overlays.iter().any(|o| o.label == label) {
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
    /// or in the list: flip it, and leave the choice, of every line on offer,
    /// for the settings to remember ([`Graph::take_trace_choice`]).
    ///
    /// The main reading's own line flips [`Graph::main_hidden`] instead and
    /// leaves nothing to remember: kept, it would hide that reading on the
    /// next meter to plot a sub-value.
    pub(crate) fn click_overlay_chip(&mut self, label: String) {
        if self.is_main_trace(&label) {
            self.main_hidden = !self.main_hidden;
            return;
        }
        let mut named: BTreeMap<String, bool> = self
            .choices()
            .into_iter()
            .map(|(label, on)| (label.to_owned(), on))
            .collect();
        // One without a place isn't drawn, though it may be chosen.
        let has_a_place = self.overlays.iter().any(|o| o.label == label);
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
    /// window goes only where its place is needed.
    fn leave_out_the_undrawn(&self, label: &str, named: &mut BTreeMap<String, bool>) {
        if self.all_have_a_place() {
            return;
        }
        let plotted = self.current_series.as_deref();
        for line in self.lines().iter().rev() {
            let needed = match line.state {
                LineState::Drawn => false,
                LineState::Refused(AxisRefusal::Narrow) if line.place.is_some() => {
                    let on = named
                        .iter()
                        .filter(|(l, on)| **on && Some(&***l) != plotted);
                    on.count() > self.places()
                }
                _ => true,
            };
            if needed && line.label != label && !self.is_main_trace(&line.label) {
                named.insert(line.label.clone(), false);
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
}
