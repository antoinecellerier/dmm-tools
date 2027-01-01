//! Which form each choice has.

use crate::measure::{ENDLESS, Host, Unit, points};
use crate::size::{Of, Takes};
use crate::solve::{Solver, TOLD_APART};
use crate::tree::Kind;

/// What a better layout than the one on screen has to leave free of the height,
/// and how much a place has to have widened before it counts as wider.
pub(crate) const SPARE: Unit = 12 * 64;
/// How many ways the choices of one place are gone through.
const MOST: usize = 512;

/// When a choice counts, the most important first: by rank, and those that add
/// no line last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Turn {
    pub no_line: bool,
    pub rank: u8,
    /// How many choices with this rank it is in, and its own rank among them.
    pub within: u8,
    pub own: u8,
}

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    pub fn form_of(&self, n: usize) -> usize {
        let Kind::Choice { forms, .. } = &*self.nodes[n].node.kind else {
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

    /// Give the choices under `n` the forms that can be the narrowest, the last
    /// of them where several can. A thing is narrowest when its parts are, so
    /// these are the forms of the least width there is. One that adds no line
    /// has its last: that is the one a text's size goes by, and a page's own
    /// choices are made once it has its place.
    pub fn narrowest(&mut self, n: usize, s: f32) {
        if self.nodes[n].under == 0 && !self.nodes[n].crowded {
            return;
        }
        let s = match &*self.nodes[n].node.kind {
            Kind::Fit { least, .. } => least.at(s),
            Kind::Fill { least, .. } => *least,
            _ => s,
        };
        for i in 0..self.len(n) {
            self.narrowest(self.kid(n, i), s);
        }
        let Some(slot) = self.nodes[n].slot else {
            return;
        };
        let (mut best, forms) = ((Unit::MAX, 0), self.slots[slot].keys.len());
        let no_line = self.slots[slot].turn.no_line;
        for form in if no_line { forms - 1 } else { 0 }..forms {
            self.choose(slot, form);
            let kid = self.kid(n, self.form_of(n));
            self.narrowest(kid, s);
            let w = self.least_w(kid, s);
            if w <= best.0 {
                best = (w, form);
            }
        }
        self.choose(slot, best.1);
        self.slots[slot].narrowest = best.1;
        // Its other forms may have the same choices in them.
        self.narrowest(self.kid(n, self.form_of(n)), s);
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
    /// `w` by `h`: every [way](Ways) they can be is weighed, and they have the
    /// best of them.
    pub fn decide(&mut self, scope: usize, n: usize, w: Unit, h: Unit, s: f32) {
        if scope == n && matches!(*self.nodes[n].node.kind, Kind::Scroll { .. }) {
            // Its content's height is what counts, and is known once it has
            // its own place.
            return;
        }
        let Some(first) = self.slots.iter().find(|s| s.scope == scope) else {
            return;
        };
        let narrow = self.kept.narrow(first.name, w, SPARE);
        let ways = self.ways(scope, n, s);
        let need = self.each(&ways, w, Of::Need);
        let best = self.pick(&ways, &need, w, h);
        let way = match ways.on_screen {
            Some(now) if now != best => self.leave(&ways, now, best, &need, (w, h), narrow),
            _ => best,
        };
        self.take(&ways, way);
        for slot in self.on_show(scope, n) {
            let slot = &self.slots[slot];
            self.kept
                .show(slot.name, slot.epoch, slot.keys[slot.form], 0.0);
        }
        if self.why.is_some() {
            self.say_why(scope, n, (w, h), s);
        }
    }

    /// What is on screen, `now`, or the way it is left for: the `best`, or one
    /// that is better with [`SPARE`] left of the height, in the width the place
    /// had just before it widened. Between the two, a window resized by an edge
    /// or a line that comes and goes changes nothing. A width that stays asks
    /// for nothing to spare, or what fits would go by how the window got there.
    fn leave(
        &mut self,
        ways: &Ways,
        now: usize,
        best: usize,
        need: &[Takes],
        (w, h): (Unit, Unit),
        narrow: Unit,
    ) -> usize {
        let would_scroll = !self.takes(ways, now, w, Of::Tight).fits(h)
            && self.takes(ways, best, w, Of::Tight).fits(h);
        if need[now].over > 0 || ways.costs_a_line(need, now) || would_scroll {
            return best;
        }
        let fits = need[now].fits(h);
        let h_left = if fits { h - SPARE } else { h };
        let there = self.each(ways, narrow, Of::Need);
        let new = self.pick(ways, &there, narrow, h_left);
        let mut lowest = |way| self.takes(ways, way, w, Of::Short).cost();
        let better = if fits {
            there[new].fits(h_left) && need[new].fits(h) && ways.all[new] < ways.all[now]
        } else {
            need[new].fits(h) || lowest(new) < lowest(now)
        };
        // A line can be broken in the narrow width and not in the real one.
        if better && !ways.costs_a_line(need, new) {
            new
        } else {
            now
        }
    }

    /// The best of the `ways` that fits, or the lowest where none leaves what
    /// grows its comfort: a better one would take from what is short already.
    fn pick(&mut self, ways: &Ways, need: &[Takes], w: Unit, h: Unit) -> usize {
        ways.best(need, h).unwrap_or_else(|| {
            let short = self.each(ways, w, Of::Short);
            ways.lowest(&short)
        })
    }

    /// Give the choices of the place `scope` the forms that take the least.
    pub fn lowest(&mut self, scope: usize, n: usize, w: Unit, s: f32) {
        let ways = self.ways(scope, n, s);
        let tight = self.each(&ways, w, Of::Tight);
        self.take(&ways, ways.lowest(&tight));
    }

    /// Every way the choices of the place `scope` can be.
    fn ways(&mut self, scope: usize, n: usize, s: f32) -> Ways {
        let here = |slot: &usize| self.slots[*slot].scope == scope;
        let mut slots: Vec<usize> = (0..self.slots.len()).filter(here).collect();
        slots.sort_by_key(|slot| self.slots[*slot].turn);
        let ranked = slots.iter().filter(|s| !self.slots[**s].turn.no_line);
        let ranked = ranked.count();
        for slot in &slots {
            self.choose(*slot, 0);
        }
        let mut ways = Ways {
            scope,
            n,
            s,
            ranked,
            slots,
            all: Vec::new(),
            on_screen: None,
        };
        self.go_through(&mut ways, &mut Vec::new(), MOST);
        ways
    }

    /// Add to `ways` each one of those left once some choices are `made`,
    /// `most` of them. The most important choices are the ones gone through:
    /// one with more forms than there are ways left has its narrowest.
    fn go_through(&mut self, ways: &mut Ways, made: &mut Vec<usize>, most: usize) {
        let shown = self.on_show(ways.scope, ways.n);
        let left = shown.iter().filter(|slot| !made.contains(slot));
        let Some(&slot) = left.min_by_key(|slot| self.slots[**slot].turn) else {
            let mut shown = shown.iter().map(|slot| &self.slots[*slot]);
            if shown.all(|slot| slot.last == Some(slot.form)) {
                ways.on_screen = Some(ways.all.len());
            }
            let forms = ways.slots.iter().map(|slot| self.slots[*slot].form);
            ways.all.push(forms.collect());
            return;
        };
        let (count, narrowest) = (self.slots[slot].keys.len(), self.slots[slot].narrowest);
        let forms = if count <= most {
            0..count
        } else {
            narrowest..narrowest + 1
        };
        let most = most / forms.len();
        made.push(slot);
        for form in forms {
            self.choose(slot, form);
            self.go_through(ways, made, most);
        }
        self.choose(slot, 0);
        made.pop();
    }

    fn take(&mut self, ways: &Ways, way: usize) {
        for (slot, form) in ways.slots.iter().zip(&ways.all[way]) {
            self.choose(*slot, *form);
        }
    }

    /// What the place takes one `way`, `w` wide.
    fn takes(&mut self, ways: &Ways, way: usize, w: Unit, of: Of) -> Takes {
        self.take(ways, way);
        self.size(ways.n, w, ways.s, of)
    }
    /// What it takes each way.
    fn each(&mut self, ways: &Ways, w: Unit, of: Of) -> Vec<Takes> {
        let all = 0..ways.all.len();
        all.map(|way| self.takes(ways, way, w, of)).collect()
    }

    /// A line of [`why`](crate::why) for each choice on show in the place `scope`.
    fn say_why(&mut self, scope: usize, n: usize, (w, h): (Unit, Unit), s: f32) {
        let mut slots = self.on_show(scope, n);
        slots.sort_by_key(|slot| self.slots[*slot].turn);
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

    /// Have a choice that only some forms of another show count after that one:
    /// how good it is says nothing while it is hidden.
    pub fn set_turns(&mut self) {
        for n in 0..self.nodes.len() {
            let Some(outer) = self.nodes[n].slot else {
                continue;
            };
            let outer = self.slots[outer].turn;
            let forms = (0..self.len(n)).map(|i| self.nodes[self.kid(n, i)].under);
            let (any, all) = forms.fold((0, !0), |(any, all), it| (any | it, all & it));
            for (i, inner) in self.slots.iter_mut().enumerate().take(TOLD_APART) {
                if (any & !all) >> (i * 4) & 0xf != 0 {
                    let after = Turn {
                        within: outer.within + 1,
                        own: inner.turn.own,
                        ..outer
                    };
                    inner.turn = inner.turn.max(after);
                }
            }
        }
    }

    /// The choices of the place `scope` that are on show under `n` as the
    /// forms are.
    fn on_show(&self, scope: usize, n: usize) -> Vec<usize> {
        let mut shown = Vec::new();
        self.shown(scope, n, &mut shown);
        shown
    }
}

/// Every way the choices of a place can be, together.
struct Ways {
    /// The place and its content, with the text size it has.
    scope: usize,
    n: usize,
    s: f32,
    /// The choices, the most important first, and last those that add no line.
    slots: Vec<usize>,
    /// How many there are before those.
    ranked: usize,
    /// The form of each choice; its best for one that is not on show.
    all: Vec<Vec<usize>>,
    /// The one on screen, where all of it was.
    on_screen: Option<usize>,
}

impl Ways {
    /// In which order they are, the best first, by what they take. The forms
    /// count before the height, so that a form is not given up to save any,
    /// but for those that add no line.
    fn order(&self, takes: &[Takes], way: usize) -> (&[usize], Unit, &[usize]) {
        let (ranked, free) = self.all[way].split_at(self.ranked);
        (ranked, takes[way].h, free)
    }

    /// The best that fits `h`.
    ///
    /// From the first choice that had to do without a better form for want of
    /// height, the rest are as low as they can be: any more would be room that
    /// a more important one was refused.
    fn best(&self, takes: &[Takes], h: Unit) -> Option<usize> {
        let first = |fits: &dyn Fn(&usize) -> bool| {
            let ways = (0..self.all.len()).filter(fits);
            ways.min_by_key(|way| self.order(takes, *way))
        };
        let best = first(&|way| takes[*way].fits(h))?;
        let wished = first(&|way| takes[*way].over == 0)?;
        let (best_forms, wished) = (&self.all[best], &self.all[wished]);
        let Some(refused) = (0..self.ranked).find(|i| best_forms[*i] != wished[*i]) else {
            return Some(best);
        };
        let same = |way: &usize| self.all[*way][..=refused] == best_forms[..=refused];
        let ways = (0..self.all.len()).filter(|way| takes[*way].fits(h) && same(way));
        ways.min_by_key(|way| (takes[*way].h, &self.all[*way]))
    }

    /// The one that takes the least, and the best of several.
    fn lowest(&self, takes: &[Takes]) -> usize {
        let ways = 0..self.all.len();
        let lowest = ways.min_by_key(|way| (takes[*way].cost(), &self.all[*way]));
        lowest.unwrap_or(0)
    }

    /// Whether `way` is higher only for a choice that is to add no line.
    fn costs_a_line(&self, takes: &[Takes], way: usize) -> bool {
        let (ranked, h, _) = self.order(takes, way);
        (0..self.all.len()).any(|other| {
            let (same, lower, _) = self.order(takes, other);
            same == ranked && lower < h && takes[other].over == 0
        })
    }
}

fn across(w: Unit, h: Unit) -> String {
    let part = |units| match units {
        ENDLESS.. => "any".to_string(),
        _ => format!("{:.0}", points(units).ceil()),
    };
    format!("{} x {}", part(w), part(h))
}
