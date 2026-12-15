//! Jumps along the time axis to what the graph already draws there, and
//! the emphasis that shows where one landed.
//!
//! A jump adds nothing to the plot: the target's own shape is drawn heavier
//! for a moment ([`Glow`]), then as it was. Where the next jump starts from
//! is [`Graph::jump_from`].

use super::Graph;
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
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    /// The marker of this number.
    Marker(u32),
}

/// Which way along the time axis.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Direction {
    Previous,
    Next,
}

/// A jump that found nothing to land on, for the app to say so: nothing on
/// the plot changes then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct NoFurther(pub(crate) Direction);

/// Where the last jump landed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Landed {
    /// The target's time, in seconds from the origin.
    t: f64,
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

/// A landing's emphasis this frame: on what, how strong, from 1 down to 0
/// as it fades, and how far its halo still spreads past its resting width,
/// from 1 as the jump lands down to 0.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Glow {
    pub(super) target: Target,
    pub(super) strength: f32,
    pub(super) spread: f32,
}

impl Glow {
    /// The glow on the marker of `number`, if that is what it is on.
    pub(super) fn on_marker(glow: Option<Self>, number: u32) -> Option<Self> {
        glow.filter(|glow| glow.target == Target::Marker(number))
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

impl Graph {
    /// Jump to the marker before or after the place the user is at. With
    /// none there the view stays, and the app is told ([`Graph::take_no_further`]).
    pub(super) fn jump_to_marker(&mut self, markers: &Markers, direction: Direction) {
        // Nothing drawn, nothing to step through: the key is inert, as it
        // is with the graph hidden.
        if self.history.is_empty() {
            return;
        }
        let from = self.jump_from();
        // Only the markers on readings the graph still shows: one the
        // recording alone holds has no line to land on.
        let mut held = markers
            .iter()
            .filter(|m| self.holds(m.at))
            .map(|m| (self.elapsed_secs(m.at), m.number));
        let found = match direction {
            Direction::Next => held.find(|&(t, _)| t > from),
            Direction::Previous => held.rev().find(|&(t, _)| t < from),
        };
        match found {
            Some((t, number)) => self.land(t, Target::Marker(number)),
            None => self.no_further = Some(NoFurther(direction)),
        }
    }

    /// The time the next jump is counted from: the last landing while the
    /// view is still where that jump left it, so that a target the view
    /// could not centre on (one near the start of the data) is stepped past
    /// all the same. Otherwise where the user looks: past the newest reading
    /// while the view follows it — "previous" is then the last target, the
    /// one just placed included — and the middle of the view when it does not.
    fn jump_from(&self) -> f64 {
        let landed = self.landed.filter(|landed| {
            !self.live
                && landed.epoch == self.history_epoch
                && landed.view_center == self.view_center
        });
        match landed {
            Some(landed) => landed.t,
            None if self.live => f64::INFINITY,
            None => self.view_center,
        }
    }

    /// Centre the view on `target` at `t` seconds, at the width it shows,
    /// and emphasise it. The view stays within the data, so a target near
    /// either end sits off the middle, and it is never back to live, even
    /// at the newest reading: the view would walk off the target as
    /// readings arrive. `End` returns.
    fn land(&mut self, t: f64, target: Target) {
        if self.live {
            self.leave_live();
        }
        let (data_min, data_max) = self.data_time_range();
        let half = self.browse_width() / 2.0;
        let first = data_min + half;
        self.view_center = t.clamp(first, (data_max - half).max(first));
        self.landed = Some(Landed {
            t,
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
