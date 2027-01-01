//! How large a text can be.

use crate::choose::SPARE;
use crate::measure::{Host, Unit};
use crate::size::Of;
use crate::solve::Solver;
use crate::tree::Kind;

/// The steps text sizes are tried in.
const STEP: f32 = 0.1;
/// How much larger its text has to be for another arrangement to be taken.
const LARGER: f32 = 1.02;

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    /// The text size of something fitted to `w`.
    pub fn fit(&mut self, n: usize, w: Unit, s: f32) -> f32 {
        let node = self.nodes[n].node;
        let Kind::Fit {
            least, most, by, ..
        } = &*node.kind
        else {
            return s;
        };
        let (lo, hi) = (least.at(s), most.at(s).max(least.at(s)));
        let what = self.kid(n, usize::from(by.is_some()));
        largest(lo, hi, |size| self.whole_w(what, size) <= w).unwrap_or(lo)
    }

    /// The arrangement of `n` in `w` by `h`, and its text size.
    pub fn arrange(&mut self, n: usize, w: Unit, h: Unit) -> (usize, f32) {
        let info = &self.nodes[n];
        let (node, epoch) = (info.node, info.epoch);
        let Kind::Fill {
            name,
            least,
            most,
            forms,
        } = &*node.kind
        else {
            return (0, 0.0);
        };
        let narrow = self.kept.narrow(*name, w, SPARE);
        let fits = |me: &mut Self, i: usize, size: f32, w: Unit| {
            me.size(me.kid(n, i), w, size, Of::Drawn).fits(h)
        };
        let last = self
            .kept
            .on_screen(*name, epoch)
            .and_then(|form| Some((forms.iter().position(|f| f.key == form.key)?, form.scale)));
        // As for a choice, another counts in the width the place had just
        // before it widened too, while the one on screen can stay: where a
        // line breaks in it, a text is much larger from one point to the next.
        let stays = last.map(|l| l.0).filter(|i| fits(self, *i, *least, w));
        let holds = |me: &mut Self, i: usize, size: f32| {
            let other = stays.is_some_and(|now| now != i);
            fits(me, i, size, w) && (!other || fits(me, i, size, narrow))
        };
        // Most frames the one on screen is still it: it fits where it is, no
        // larger, and no other is worth a change.
        if let Some((i, size)) = last
            && size >= *least
            && size <= *most
            && ((size - least) / STEP)
                .fract()
                .min(1.0 - ((size - least) / STEP).fract())
                < 0.01
            && holds(self, i, size)
            && (size + STEP > *most || !holds(self, i, size + STEP))
        {
            let worth = least + ((size * LARGER - least) / STEP).ceil() * STEP;
            if worth > *most || (0..forms.len()).all(|o| o == i || !holds(self, o, worth)) {
                return (i, size);
            }
        }
        let mut best: Option<(usize, f32)> = None;
        let mut kept = None;
        for i in 0..forms.len() {
            let Some(size) = largest(*least, *most, |size| holds(self, i, size)) else {
                continue;
            };
            if last.is_some_and(|l| l.0 == i) {
                kept = Some((i, size));
            }
            if best.is_none_or(|b| size > b.1 + STEP / 2.0) {
                best = Some((i, size));
            }
        }
        if let (Some(kept), Some(best)) = (kept, best)
            && best.1 < kept.1 * LARGER
        {
            return kept;
        }
        if let Some((i, _)) = best {
            // In all of the width, now that it has it.
            let size = largest(*least, *most, |size| fits(self, i, size, w));
            return (i, size.unwrap_or(*least));
        }
        let mut cheapest = (0, (Unit::MAX, Unit::MAX));
        for i in 0..forms.len() {
            let cost = self.size(self.kid(n, i), w, *least, Of::Tight).cost();
            if cost < cheapest.1 {
                cheapest = (i, cost);
            }
        }
        (cheapest.0, *least)
    }
}

/// The largest size from `lo` to `hi` at which it `holds`, in steps, so that a
/// frame drawn again comes to the same one and a resize to few. It is looked
/// for from below, in strides that double: no size far over it is asked about.
///
/// What holds at a size need not at a smaller one: a table can be wider in
/// smaller text. So only a size that was asked about is given back.
fn largest(lo: f32, hi: f32, mut holds: impl FnMut(f32) -> bool) -> Option<f32> {
    if !holds(lo) {
        return None;
    }
    let steps = ((hi - lo) / STEP).floor() as u32;
    let at = |step: u32| lo + step as f32 * STEP;
    let (mut fits, mut stride) = (0, 1);
    let mut over = loop {
        if fits == steps {
            return Some(if holds(hi) { hi } else { at(fits) });
        }
        let next = (fits + stride).min(steps);
        if !holds(at(next)) {
            break next;
        }
        fits = next;
        stride *= 2;
    };
    while over - fits > 1 {
        let mid = fits + (over - fits) / 2;
        if holds(at(mid)) {
            fits = mid
        } else {
            over = mid
        }
    }
    Some(at(fits))
}
