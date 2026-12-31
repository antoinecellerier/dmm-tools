//! Jumps along the time axis to what the graph already draws there, and
//! the emphasis that shows where one landed.
//!
//! A jump adds nothing to the plot: the target's own shape is drawn heavier
//! for a moment ([`Glow`]), then as it was. Where the next jump starts from
//! is [`Graph::jump_from`].

use super::cursors::Cursor;
use super::{GapKind, Graph};
use crate::markers::Markers;

/// How long a landing stays emphasised, then how long it takes to fade, in
/// seconds of real time: UI cadence, not the session clock's.
const HOLD_SECS: f64 = 2.0;
const FADE_SECS: f64 = 0.5;
/// How long the halo takes to close in on its target as a jump lands: the
/// movement is what the eye catches on a large plot, where a halo at rest
/// is a small thing wherever it is.
const PULSE_SECS: f64 = 0.4;

/// What a jump lands on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Target {
    /// The marker of this number.
    Marker(u32),
    /// The start of an interruption of the trace: a stretch with no
    /// readings, or an over-range band.
    Gap(GapKind),
    /// Where the trace crosses the reference line at `level`, upwards if
    /// `rising`.
    Crossing { level: f64, rising: bool },
    /// One of the measurement cursors.
    Cursor(Cursor),
}

impl Target {
    /// The order of targets at one time: a jump takes them one per press.
    fn rank(self) -> u8 {
        match self {
            Self::Marker(_) => 0,
            Self::Gap(_) => 1,
            Self::Crossing { .. } => 2,
            Self::Cursor(_) => 3,
        }
    }
}

/// Which way along the time axis.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Direction {
    Previous,
    Next,
}

/// The targets a key steps through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Among {
    Markers,
    /// Trigger markers: crossings of the reference lines, while their
    /// marks are drawn.
    Triggers,
    /// Gaps and over-range bands.
    Breaks,
    /// Every kind the plot shows.
    Shown,
}

/// A jump that found nothing to land on, for the app to say so: nothing on
/// the plot changes then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct NoFurther(pub(crate) Among, pub(crate) Direction);

/// A target's place among all of them: its time in seconds from the origin,
/// then its kind's rank, then, for crossings of several lines by one
/// reading, the line.
type Place = (f64, u8, usize);

fn place_order(a: &Place, b: &Place) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
}

/// Where the last jump landed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Landed {
    place: Place,
    target: Target,
    /// The view as the jump left it, in the history's `epoch`: once either
    /// differs the user has moved on, and the next jump starts from where
    /// they look.
    view_center: f64,
    epoch: u64,
    /// When the emphasis was first drawn, in egui's time. `None` until a
    /// frame draws it, so a jump made while the window is hidden still
    /// shows when it comes back.
    shown_at: Option<f64>,
}

/// A landing's emphasis this frame: on what and when, how strong, from 1
/// down to 0 as it fades, and how far its halo still spreads past its
/// resting width, from 1 as the jump lands down to 0.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Glow {
    pub(super) target: Target,
    /// The target's time, in seconds from the origin.
    pub(super) t: f64,
    pub(super) strength: f32,
    pub(super) spread: f32,
}

impl Glow {
    /// The glow on the marker of `number`, if that is what it is on.
    pub(super) fn on_marker(glow: Option<Self>, number: u32) -> Option<Self> {
        glow.filter(|glow| glow.target == Target::Marker(number))
    }

    /// The glow on the gap of `kind` that starts at `start`.
    pub(super) fn on_gap(glow: Option<Self>, kind: GapKind, start: f64) -> Option<Self> {
        glow.filter(|glow| glow.target == Target::Gap(kind) && glow.t == start)
    }

    /// The glow on `cursor`.
    pub(super) fn on_cursor(glow: Option<Self>, cursor: Cursor) -> Option<Self> {
        glow.filter(|glow| glow.target == Target::Cursor(cursor))
    }

    /// The level of the crossing the glow is on, if it is on one.
    pub(super) fn crossing(self) -> Option<f64> {
        match self.target {
            Target::Crossing { level, .. } => Some(level),
            _ => None,
        }
    }
}

/// How far the halo spreads `age` seconds after it was first drawn: wide at
/// first and slowing as it closes in.
fn spread_at(age: f64) -> f32 {
    let left = (1.0 - age / PULSE_SECS).clamp(0.0, 1.0);
    (left * left) as f32
}

/// How strong the emphasis is `age` seconds after it was first drawn; `None`
/// once it has faded out.
fn strength_at(age: f64) -> Option<f32> {
    if age < HOLD_SECS {
        Some(1.0)
    } else if age < HOLD_SECS + FADE_SECS {
        Some((1.0 - (age - HOLD_SECS) / FADE_SECS) as f32)
    } else {
        None
    }
}

/// Which way a reading crossed `level` from the one before it, upwards as
/// `true`. Strict on the side it comes from: a signal resting exactly on
/// the level (a steady 5.000 V against Ref 5, or open leads reading 0.000
/// against Ref 0) is not crossing it with every sample, while a reading
/// that arrives at the level is still marked once, from whichever side.
pub(super) fn crossed(before: f64, value: f64, level: f64) -> Option<bool> {
    if before < level && value >= level {
        Some(true)
    } else if before > level && value <= level {
        Some(false)
    } else {
        None
    }
}

impl Graph {
    /// Jump to the target of `among` before or after the place the user is
    /// at. With none there the view stays, and the app is told
    /// ([`Graph::take_no_further`]).
    pub(super) fn jump(&mut self, markers: &Markers, among: Among, direction: Direction) {
        // Nothing drawn, nothing to step through: the key is inert, as it
        // is with the graph hidden. So is the crossings' key while their
        // marks are not drawn, like the key that draws them.
        if self.history.is_empty()
            || (among == Among::Triggers && self.crossing_levels().is_empty())
        {
            return;
        }
        let from = self.jump_from(direction);
        let beyond = |place: &Place| match direction {
            Direction::Next => place_order(place, &from).is_gt(),
            Direction::Previous => place_order(place, &from).is_lt(),
        };
        let kinds = |kind: Among| among == kind || among == Among::Shown;
        let mut found: Vec<(Place, Target)> = Vec::new();
        if kinds(Among::Markers) {
            found.extend(self.nearest(self.marker_places(markers), direction, &beyond));
        }
        if kinds(Among::Breaks) {
            found.extend(self.nearest(self.gap_places(), direction, &beyond));
        }
        if kinds(Among::Triggers) {
            found.extend(self.nearest_crossing(direction, from.0, &beyond));
        }
        if among == Among::Shown {
            found.extend(self.nearest(self.cursor_places(), direction, &beyond));
        }
        let nearest = match direction {
            Direction::Next => found.into_iter().min_by(|a, b| place_order(&a.0, &b.0)),
            Direction::Previous => found.into_iter().max_by(|a, b| place_order(&a.0, &b.0)),
        };
        match nearest {
            Some((place, target)) => self.land(place, target),
            None => self.no_further = Some(NoFurther(among, direction)),
        }
    }

    /// Jump to `cursor`. Inert while the cursors are off or it is not
    /// placed: there is nothing drawn to go to.
    pub(super) fn jump_to_cursor(&mut self, cursor: Cursor) {
        if let Some(found) = self
            .cursor_places()
            .into_iter()
            .find(|(_, target)| *target == Target::Cursor(cursor))
        {
            self.land(found.0, found.1);
        }
    }

    /// The first of `places`, which are in time order, that is `beyond` the
    /// user's place in `direction`.
    fn nearest(
        &self,
        places: Vec<(Place, Target)>,
        direction: Direction,
        beyond: &impl Fn(&Place) -> bool,
    ) -> Option<(Place, Target)> {
        match direction {
            Direction::Next => places.into_iter().find(|(place, _)| beyond(place)),
            Direction::Previous => places.into_iter().rev().find(|(place, _)| beyond(place)),
        }
    }

    /// The markers on readings the graph still shows, oldest first: one the
    /// recording alone holds has no line to land on.
    fn marker_places(&self, markers: &Markers) -> Vec<(Place, Target)> {
        markers
            .iter()
            .filter(|m| self.holds(m.at))
            .map(|m| {
                let target = Target::Marker(m.number);
                ((self.elapsed_secs(m.at), target.rank(), 0), target)
            })
            .collect()
    }

    /// The interruptions of the trace the plot draws, oldest first, each
    /// at its start: those a later reading closed, then an overload still
    /// running at the newest one, whose band is drawn as far as it has got.
    /// A stretch with no readings that is still open has no edges yet. The
    /// closed ones come from the minimap's level, which keeps them all as
    /// readings arrive; rebuilt from the history in the frames it is not
    /// there.
    fn gap_places(&self) -> Vec<(Place, Target)> {
        let place = |start: f64, kind: GapKind| {
            let target = Target::Gap(kind);
            ((start, target.rank(), 0), target)
        };
        let mut places: Vec<_> = match &self.minimap_level {
            Some(level) => level
                .gaps()
                .map(|(start, _, kind)| place(start, kind))
                .collect(),
            None => {
                let (_, gaps) = self.build_segments_for_range(0, self.history.len());
                gaps.into_iter()
                    .map(|(start, _, kind)| place(start, kind))
                    .collect()
            }
        };
        places.extend(
            self.pending_overload_span()
                .map(|(start, _)| place(start, GapKind::Overload)),
        );
        places
    }

    /// The placed cursors, while they are on, in time order.
    fn cursor_places(&self) -> Vec<(Place, Target)> {
        if !self.cursors.active {
            return Vec::new();
        }
        let mut places: Vec<(Place, Target)> =
            [(self.cursors.a, Cursor::A), (self.cursors.b, Cursor::B)]
                .into_iter()
                .filter_map(|(t, cursor)| {
                    let target = Target::Cursor(cursor);
                    // A before B at one time.
                    Some(((t?, target.rank(), cursor as usize), target))
                })
                .collect();
        places.sort_by(|a, b| place_order(&a.0, &b.0));
        places
    }

    /// The reference values whose crossings are marked on the plot: none
    /// while the lines or their marks are off.
    pub(super) fn crossing_levels(&self) -> &[f64] {
        if self.show_ref_line && self.show_crossings {
            self.ref_lines.values()
        } else {
            &[]
        }
    }

    /// The crossing nearest `t` that is `beyond` the user's place: one walk
    /// outwards through the readings, made for a key press and never for a
    /// frame, which stops at the first reading that crossed a line. A
    /// crossing sits on the reading that completed it, as its mark does.
    fn nearest_crossing(
        &self,
        direction: Direction,
        t: f64,
        beyond: &impl Fn(&Place) -> bool,
    ) -> Option<(Place, Target)> {
        let levels = self.crossing_levels();
        let rank = Target::Crossing {
            level: 0.0,
            rising: true,
        }
        .rank();
        // The crossings the reading at `i` completed, in the lines' order.
        let at = |i: usize| -> Vec<(Place, Target)> {
            let (before, point) = (&self.history[i - 1], &self.history[i]);
            let time = self.elapsed_secs(point.time);
            levels
                .iter()
                .enumerate()
                .filter_map(|(line, &level)| {
                    let rising = crossed(before.value, point.value, level)?;
                    Some(((time, rank, line), Target::Crossing { level, rising }))
                })
                .filter(|(place, _)| beyond(place))
                .collect()
        };
        let len = self.history.len();
        match direction {
            Direction::Next => {
                // From the first reading at `t`: one there may still be ahead
                // of a marker landed on at the same time.
                let first = self
                    .history
                    .partition_point(|p| self.elapsed_secs(p.time) < t);
                (first.max(1)..len).find_map(|i| at(i).into_iter().next())
            }
            Direction::Previous => {
                let last = self
                    .history
                    .partition_point(|p| self.elapsed_secs(p.time) <= t);
                (1..last.min(len))
                    .rev()
                    .find_map(|i| at(i).into_iter().next_back())
            }
        }
    }

    /// The place the next jump is counted from: the last landing while the
    /// view is still where that jump left it, so that a target the view
    /// could not centre on (one near either end of the data) is stepped
    /// past all the same. Otherwise where the user looks: past the newest
    /// reading while the view follows it — "previous" is then the last
    /// target, the one just placed included — and the middle of the view
    /// when it does not, on the far side of anything exactly there.
    fn jump_from(&self, direction: Direction) -> Place {
        let landed = self.landed.filter(|landed| {
            !self.live
                && landed.epoch == self.history_epoch
                && landed.view_center == self.view_center
        });
        let t = match landed {
            Some(landed) => return landed.place,
            None if self.live => f64::INFINITY,
            None => self.view_center,
        };
        match direction {
            Direction::Next => (t, u8::MAX, usize::MAX),
            Direction::Previous => (t, 0, 0),
        }
    }

    /// Centre the view on `target` at `place`, at the width it shows, and
    /// emphasise it. The view stays within the data, so a target near
    /// either end sits off the middle, and it is never back to live, even
    /// at the newest reading: the view would walk off the target as
    /// readings arrive. `End` returns.
    fn land(&mut self, place: Place, target: Target) {
        if self.live {
            self.leave_live();
        }
        let (data_min, data_max) = self.data_time_range();
        let half = self.browse_width() / 2.0;
        let first = data_min + half;
        self.view_center = place.0.clamp(first, (data_max - half).max(first));
        self.landed = Some(Landed {
            place,
            target,
            view_center: self.view_center,
            epoch: self.history_epoch,
            shown_at: None,
        });
    }

    /// The emphasis to draw this frame, at egui's time `now`, with how long
    /// until it next changes: zero while it pulses or fades.
    pub(super) fn glow(&mut self, now: f64) -> Option<(Glow, f64)> {
        let epoch = self.history_epoch;
        let landed = self.landed.as_mut().filter(|l| l.epoch == epoch)?;
        let age = now - *landed.shown_at.get_or_insert(now);
        let strength = strength_at(age)?;
        let glow = Glow {
            target: landed.target,
            t: landed.place.0,
            strength,
            spread: spread_at(age),
        };
        // Still while it holds, between the pulse and the fade.
        let still_for = if age < PULSE_SECS {
            0.0
        } else {
            (HOLD_SECS - age).max(0.0)
        };
        Some((glow, still_for))
    }

    /// The jump since the last call that had nowhere to go.
    pub(crate) fn take_no_further(&mut self) -> Option<NoFurther> {
        self.no_further.take()
    }

    /// What the last jump landed on, while its emphasis shows.
    #[cfg(test)]
    pub(crate) fn landed_on(&self) -> Option<Target> {
        self.landed.map(|landed| landed.target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_emphasis_holds_then_fades_out() {
        assert_eq!(strength_at(0.0), Some(1.0));
        assert_eq!(strength_at(HOLD_SECS - 0.01), Some(1.0));
        assert_eq!(strength_at(HOLD_SECS + FADE_SECS / 2.0), Some(0.5));
        assert_eq!(strength_at(HOLD_SECS + FADE_SECS), None);
    }

    #[test]
    fn the_halo_closes_in_as_the_jump_lands() {
        assert_eq!(spread_at(0.0), 1.0);
        assert_eq!(spread_at(PULSE_SECS / 2.0), 0.25);
        assert_eq!(spread_at(PULSE_SECS), 0.0);
        assert_eq!(spread_at(HOLD_SECS), 0.0);
    }
}
