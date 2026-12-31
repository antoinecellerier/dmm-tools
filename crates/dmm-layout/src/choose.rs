//! Which form each choice has.

use crate::measure::{ENDLESS, Host, Unit, points};
use crate::size::Of;
use crate::solve::Solver;
use crate::tree::Kind;

/// What a better layout than the one on screen has to leave free of the height,
/// and how much a place has to have widened before it counts as wider.
const SPARE: Unit = 12 * 64;

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    pub fn form_of(&self, n: usize) -> usize {
        let Kind::Choice { forms, .. } = &self.nodes[n].node.kind else {
            return 0;
        };
        let slot = &self.slots[self.nodes[n].slot.unwrap_or(0)];
        let key = slot.keys[slot.form];
        forms
            .iter()
            .position(|f| f.key == key)
            .unwrap_or(forms.len() - 1)
    }

    fn choose(&mut self, slot: usize, form: usize) {
        self.slots[slot].form = form;
        if self.told_apart(slot) {
            self.forms = self.forms & !(0xf << (slot * 4)) | (form as u128) << (slot * 4);
        }
    }

    /// The choices made in the place `scope` is that are a part of `parent`'s
    /// forms, or of none there.
    fn slots_under(&self, scope: usize, parent: Option<usize>) -> Vec<usize> {
        let inside = |p: Option<usize>| p.filter(|p| self.slots[*p].scope == scope);
        (0..self.slots.len())
            .filter(|s| self.slots[*s].scope == scope && inside(self.slots[*s].parent) == parent)
            .collect()
    }

    /// Give the choices of the place `scope` the forms that cost the least:
    /// over again while it helps, as one can wait for another to make room.
    pub fn cheapest(&mut self, scope: usize, cost: &impl Fn(&mut Self) -> (Unit, Unit)) {
        let mut least = (Unit::MAX, Unit::MAX);
        loop {
            self.cheapest_under(scope, None, cost);
            let now = cost(self);
            if now >= least {
                return;
            }
            least = now;
        }
    }

    /// Give the choices under `parent` the forms that together cost the least,
    /// the ones they have where others do no better.
    fn cheapest_under(
        &mut self,
        scope: usize,
        parent: Option<usize>,
        cost: &impl Fn(&mut Self) -> (Unit, Unit),
    ) {
        for slot in self.slots_under(scope, parent) {
            let had = self.slots[slot].form;
            self.cheapest_under(scope, Some(slot), cost);
            let mut best = (cost(self), had);
            for form in 0..self.slots[slot].keys.len() {
                if form == had {
                    continue;
                }
                self.choose(slot, form);
                self.cheapest_under(scope, Some(slot), cost);
                let cost = cost(self);
                if cost < best.0 {
                    best = (cost, form);
                }
            }
            self.choose(slot, best.1);
            self.cheapest_under(scope, Some(slot), cost);
        }
    }

    /// Give the choices under `n`, or those of them in one place, the forms
    /// that can be the narrowest, the last of them where several can. A thing
    /// is narrowest when its parts are, so these are the forms of the least
    /// width there is.
    pub fn narrowest(&mut self, scope: Option<usize>, n: usize, s: f32) {
        if self.nodes[n].under == 0 && !self.nodes[n].crowded {
            return;
        }
        let s = match &self.nodes[n].node.kind {
            Kind::Fit { least, .. } => least.at(s),
            Kind::Fill { least, .. } => *least,
            _ => s,
        };
        for i in 0..self.len(n) {
            self.narrowest(scope, self.kid(n, i), s);
        }
        let Some(slot) = self.nodes[n]
            .slot
            .filter(|s| scope.is_none_or(|scope| self.slots[*s].scope == scope))
        else {
            return;
        };
        let mut best = (Unit::MAX, 0);
        for form in 0..self.slots[slot].keys.len() {
            self.choose(slot, form);
            let kid = self.kid(n, self.form_of(n));
            self.narrowest(scope, kid, s);
            let w = self.least_w(kid, s);
            if w <= best.0 {
                best = (w, form);
            }
        }
        self.choose(slot, best.1);
        // Its other forms may have the same choices in them.
        self.narrowest(scope, self.kid(n, self.form_of(n)), s);
    }

    fn shown(&self, scope: usize, n: usize, into: &mut Vec<usize>) {
        if self.nodes[n].under == 0 && !self.nodes[n].crowded {
            return;
        }
        if let Some(slot) = self.nodes[n].slot {
            if self.slots[slot].scope == scope && !into.contains(&slot) {
                into.push(slot);
            }
            return self.shown(scope, self.kid(n, self.form_of(n)), into);
        }
        for i in 0..self.len(n) {
            self.shown(scope, self.kid(n, i), into);
        }
    }

    /// The forms of the choices under `n`, packed.
    pub fn forms_under(&self, n: usize) -> u128 {
        self.forms & self.nodes[n].under
    }

    /// Make the choices of the place `scope` for its content `n`, which has
    /// `w` by `h`.
    ///
    /// What is on screen stays as long as it fits, unless something better
    /// would with [`SPARE`] left of the height, in the width the place had just
    /// before it widened: between the two, a window resized by an edge or a
    /// line that comes and goes changes nothing. A width that stays asks for
    /// nothing to spare, or what fits would go by how the window got there.
    pub fn decide(&mut self, scope: usize, n: usize, w: Unit, h: Unit, s: f32) {
        if scope == n && matches!(self.nodes[n].node.kind, Kind::Scroll { .. }) {
            // Its content's height is what counts, and is known once it has
            // its own place.
            return;
        }
        let Some(first) = self.slots.iter().find(|s| s.scope == scope) else {
            return;
        };
        let narrow = self.kept.narrow(first.name, w, SPARE);
        // Choices interact, so a change is looked at again as what is on
        // screen, which the next frame would do. This ends: what fits is only
        // left for what is better, in an order in which no two are each
        // better than the other.
        loop {
            self.settle(scope, n, (w, h), narrow, s);
            let shown = self.on_show(scope, n);
            let mut news = false;
            for slot in shown {
                let slot = &mut self.slots[slot];
                news |= slot.last != Some(slot.form);
                slot.last = Some(slot.form);
                self.kept
                    .show(slot.name, slot.epoch, slot.keys[slot.form], 0.0);
            }
            if !news {
                #[cfg(debug_assertions)]
                self.look_for_costly(scope, n, (w, h), s);
                if self.why.is_some() {
                    self.say_why(scope, n, (w, h), s);
                }
                return;
            }
        }
    }

    /// A line of [`why`](crate::why) for each choice on show in the place `scope`.
    fn say_why(&mut self, scope: usize, n: usize, (w, h): (Unit, Unit), s: f32) {
        let mut slots = self.on_show(scope, n);
        slots.sort_by_key(|slot| self.turn(*slot));
        for slot in slots {
            let has = self.slots[slot].form;
            let mut line = format!("in {}:", across(w, h));
            for form in 0..self.slots[slot].keys.len() {
                self.choose(slot, form);
                let takes = self.size(n, w, s, Of::Need);
                let key = self.slots[slot].keys[form];
                let mark = if form == has { ["[", "]"] } else { ["", ""] };
                let needs = across(w + takes.over, takes.h);
                line += &format!(" {}{key}{} {needs}", mark[0], mark[1]);
            }
            self.choose(slot, has);
            self.why.get_or_insert_default().push(line);
        }
    }

    /// One round of [`Self::decide`]. Where the content does not fit in its
    /// cheapest forms with the comfort it is to be left, those are the ones it
    /// has: a better one would take from what is short already.
    fn settle(&mut self, scope: usize, n: usize, room: (Unit, Unit), narrow: Unit, s: f32) {
        let slots: Vec<usize> = (0..self.slots.len())
            .filter(|s| self.slots[*s].scope == scope)
            .collect();
        let drawn = |me: &mut Self| me.size(n, room.0, s, Of::Tight);
        if self.settle_in(scope, n, &slots, room, narrow, s) || drawn(self).fits(room.1) {
            return;
        }
        // What is cheapest with the comfort may not be as it is drawn.
        let now = self.forms(&slots);
        self.cheapest(scope, &|me| drawn(me).cost());
        if drawn(self).fits(room.1) {
            return;
        }
        // Looked for one choice at a time, the cheapest can be missed. From
        // the narrowest it is the one `least` finds.
        self.narrowest(Some(scope), n, s);
        self.cheapest(scope, &|me| drawn(me).cost());
        if !drawn(self).fits(room.1) {
            self.put_back(&slots, now);
        }
    }

    /// Whether it then fits.
    fn settle_in(
        &mut self,
        scope: usize,
        n: usize,
        slots: &[usize],
        (w, h): (Unit, Unit),
        narrow: Unit,
        s: f32,
    ) -> bool {
        for slot in slots {
            let slot_now = &self.slots[*slot];
            self.choose(*slot, slot_now.last.unwrap_or(slot_now.keys.len() - 1));
        }
        let shown = self.on_show(scope, n);
        let was = self.forms(slots);
        let took = self.size(n, w, s, Of::Need);
        let can_stay = took.over == 0
            && shown.iter().all(|s| self.slots[*s].last.is_some())
            && self.costly(&shown, n, w, s).is_none();
        if !(can_stay && took.fits(h)) {
            self.choose_by_rank(scope, n, (w, h), s);
            if !self.size(n, w, s, Of::Need).fits(h) {
                // Short of height whichever they are, the ones on screen go
                // only for some that are lower in the narrow width too, or a
                // place by the edge would have them change to and fro.
                if can_stay {
                    self.choose_by_rank(scope, n, (narrow, h), s);
                    let fits = self.size(n, narrow, s, Of::Need).over == 0;
                    if !fits || self.size(n, w, s, Of::Need).h >= took.h {
                        self.put_back(slots, was);
                    }
                }
                return false;
            }
        }
        let now = self.forms(slots);
        let than = self.standing(scope, n);
        let tight = (narrow, h - SPARE);
        self.choose_by_rank(scope, n, tight, s);
        // A line can be broken in the tight place and not in the real one.
        self.spare_height(scope, n, w, s);
        let better = self.size(n, tight.0, s, Of::Need).fits(tight.1)
            && self.size(n, w, s, Of::Need).fits(h)
            && self.standing(scope, n) < than;
        if !better {
            self.put_back(slots, now);
        }
        true
    }

    /// The forms `slots` have.
    fn forms(&self, slots: &[usize]) -> Vec<usize> {
        slots.iter().map(|s| self.slots[*s].form).collect()
    }
    fn put_back(&mut self, slots: &[usize], forms: Vec<usize>) {
        for (slot, form) in slots.iter().zip(forms) {
            self.choose(*slot, form);
        }
    }

    /// Have the choices whose better forms may cost no height cost none.
    fn spare_height(&mut self, scope: usize, n: usize, w: Unit, s: f32) {
        // This ends: it gets lower each time.
        while let Some((slot, form)) = self.costly(&self.on_show(scope, n), n, w, s) {
            self.choose(slot, form);
        }
    }

    /// The form that spares height, for one of `shown` whose better forms may
    /// cost none.
    fn costly(&mut self, shown: &[usize], n: usize, w: Unit, s: f32) -> Option<(usize, usize)> {
        shown.iter().find_map(|&slot| {
            if !self.slots[slot].no_line {
                return None;
            }
            let had = self.slots[slot].form;
            let now = self.size(n, w, s, Of::Need);
            let lower = (had + 1..self.slots[slot].keys.len()).find(|&form| {
                self.choose(slot, form);
                let takes = self.size(n, w, s, Of::Need);
                takes.h < now.h && takes.over <= now.over
            });
            self.choose(slot, had);
            Some((slot, lower?))
        })
    }

    #[cfg(debug_assertions)]
    fn look_for_costly(&mut self, scope: usize, n: usize, (w, h): (Unit, Unit), s: f32) {
        let shown = self.on_show(scope, n);
        if self.size(n, w, s, Of::Need).fits(h)
            && let Some((slot, form)) = self.costly(&shown, n, w, s)
        {
            let slot = &self.slots[slot];
            let (has, spares) = (slot.keys[slot.form], slot.keys[form]);
            self.out
                .fault
                .get_or_insert_with(|| format!("adds no line, and {has} costs more than {spares}"));
        }
    }

    /// When a choice is made: by rank, and those that may cost no height last,
    /// as what the others have decides what costs any.
    fn turn(&self, slot: usize) -> (bool, u8) {
        (self.slots[slot].no_line, self.slots[slot].rank)
    }

    /// How good the forms are: the less the better. The first in rank counts
    /// first, and one that is not on show is as good as its best.
    fn standing(&self, scope: usize, n: usize) -> Vec<usize> {
        let shown = self.on_show(scope, n);
        let mut slots: Vec<usize> = (0..self.slots.len())
            .filter(|s| self.slots[*s].scope == scope)
            .collect();
        slots.sort_by_key(|s| self.turn(*s));
        slots
            .into_iter()
            .map(|s| {
                if shown.contains(&s) {
                    self.slots[s].form
                } else {
                    0
                }
            })
            .collect()
    }

    /// The choices of the place `scope` that are on show under `n` as the
    /// forms are.
    fn on_show(&self, scope: usize, n: usize) -> Vec<usize> {
        let mut shown = Vec::new();
        self.shown(scope, n, &mut shown);
        shown
    }

    /// Give the choices of the place `scope` the best forms its content `n`
    /// fits `w` by `h` in, or its cheapest where none do.
    ///
    /// Every choice has a form all along, the lowest at first, so what is
    /// weighed is always a whole layout. By rank, each then takes the best
    /// form that fits with what the others have. Past the first that had to
    /// do without a better one for want of height, the rest take none that
    /// costs height: that would be room a more important one was refused. Nor
    /// do any where nothing fits.
    fn choose_by_rank(&mut self, scope: usize, n: usize, (w, h): (Unit, Unit), s: f32) {
        self.narrowest(Some(scope), n, s);
        let whole = |me: &mut Self| me.size(n, w, s, Of::Need);
        // The narrowest is not always the lowest, and one that takes more than
        // it has to would have the others refused.
        self.cheapest(scope, &|me| whole(me).cost());
        let fits = whole(self).fits(h);
        let (mut made, mut refused) = (Vec::new(), !fits);
        loop {
            let mut shown = self.on_show(scope, n);
            shown.retain(|s| !made.contains(s));
            let Some(slot) = shown.into_iter().min_by_key(|s| self.turn(*s)) else {
                return self.spare_height(scope, n, w, s);
            };
            made.push(slot);
            let had = self.slots[slot].form;
            let now = whole(self);
            let mut short = false;
            let no_line = self.slots[slot].no_line;
            for form in 0..had {
                self.choose(slot, form);
                let takes = whole(self);
                let room = takes.fits(h) || !fits && takes.over <= now.over;
                if room && (!(refused || no_line) || takes.h <= now.h) {
                    break;
                }
                short |= takes.over == 0 && !no_line;
                self.choose(slot, had);
            }
            refused |= short;
        }
    }
}

fn across(w: Unit, h: Unit) -> String {
    let part = |units| match units {
        ENDLESS.. => "any".to_string(),
        _ => format!("{:.0}", points(units).ceil()),
    };
    format!("{} x {}", part(w), part(h))
}
