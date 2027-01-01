//! What each thing takes, its choices as they are.

use crate::lines::columns;
use crate::measure::{ENDLESS, Host, Measure, Unit, needs, points};
use crate::solve::Solver;
use crate::tree::{Align, Axis, Item, Kind};

/// What something takes in a width.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Takes {
    pub w: Unit,
    pub h: Unit,
    /// How much wider than its place it is.
    pub over: Unit,
}

impl Takes {
    /// Too wide is worse than any height.
    pub fn cost(self) -> (Unit, Unit) {
        (self.over, self.h)
    }
    pub fn fits(self, h: Unit) -> bool {
        self.over == 0 && self.h <= h
    }
}

/// Which size of a thing is asked for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Of {
    /// As the choices weigh it: with the comfort it is left.
    Need,
    /// As it is drawn where there is room.
    Drawn,
    /// The least it is drawn in: what gives way has done so.
    Tight,
    /// The same as the choices weigh it, where there is no room for comfort.
    Short,
    /// Not a size: its widths.
    Least,
    Whole,
    Wish,
}

/// What a node takes, worked out before.
pub(crate) struct Known {
    w: Unit,
    s: f32,
    /// The forms of the choices under it.
    forms: u128,
    takes: Takes,
    /// The same of that node known before. They are few.
    before: Option<usize>,
}

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    /// The narrowest `n` can be.
    pub fn least_w(&mut self, n: usize, s: f32) -> Unit {
        self.narrow_w(n, s, Of::Least)
    }

    /// The narrowest `n` can be with every text whole and on one line, and
    /// what [adds no line](crate::Node::adds_no_line) at its least.
    pub fn whole_w(&mut self, n: usize, s: f32) -> Unit {
        self.narrow_w(n, s, Of::Whole)
    }

    fn narrow_w(&mut self, n: usize, s: f32, of: Of) -> Unit {
        self.remember(n, 0, s, of, |me| Takes {
            w: me.work_narrow(n, s, of),
            ..Takes::default()
        })
        .w
    }

    /// The width `n` takes given all it wants.
    pub fn wish_w(&mut self, n: usize, s: f32) -> Unit {
        self.remember(n, 0, s, Of::Wish, |me| Takes {
            w: me.work_wish(n, s),
            ..Takes::default()
        })
        .w
    }

    fn work_narrow(&mut self, n: usize, s: f32, of: Of) -> Unit {
        let node = self.nodes[n].node;
        match &*node.kind {
            Kind::Nothing => 0,
            Kind::Leaf { .. } => {
                let wish = self.wish_w(n, s);
                if of == Of::Whole {
                    return wish;
                }
                self.nodes[n]
                    .measure
                    .and_then(|m| m.least)
                    .map_or(wish, |l| needs(l).min(wish))
            }
            Kind::Stack {
                axis: Axis::Down, ..
            } => self.most(n, |me, k| me.narrow_w(k, s, of)),
            Kind::Wrap { hanging, .. } => {
                // Any but the first can start a line.
                let first = (0..self.len(n)).map(|i| self.kid(n, i)).next();
                let hanging = hanging.units(s);
                self.most(n, |me, k| {
                    let least = me.narrow_w(k, s, of);
                    let hangs = least > 0 && Some(k) != first;
                    least + if hangs { hanging } else { 0 }
                })
            }
            Kind::Stack { gap, items, .. } => {
                let (mut sum, mut wish, mut count) = (0, 0, 0);
                for (i, item) in items.iter().enumerate() {
                    let k = self.kid(n, i);
                    let one = self.narrow_w(k, s, of).max(item.track.least);
                    wish += self.wish_w(k, s).max(item.track.least);
                    sum += one;
                    count += Unit::from(one > 0 && item.has_gaps());
                }
                // One held gives way only by what its items do.
                let held = self.nodes[n].wide.as_ref().map_or(0, |w| w.at(s) - wish);
                let gaps = gap.units(s) * (count - 1).max(0);
                sum + gaps + (held - gaps).max(0)
            }
            Kind::Flow { cells, across, .. } => {
                if cells.is_empty() {
                    return 0;
                }
                let wishes = self.wishes(n, s);
                let (tracks, w) = columns(node, &wishes, cells.len() / across, s);
                let mut first = 0;
                for i in (0..cells.len()).step_by(*across) {
                    first = first.max(self.narrow_w(self.kid(n, i), s, of));
                }
                w - tracks[0] + first
            }
            Kind::Table { .. } => self.table_w(n, s),
            Kind::ByWidth { .. } => {
                let f = self.way(n, 0, s);
                self.narrow_w(self.kid(n, f), s, of)
            }
            Kind::Choice { no_line, forms, .. } => {
                let f = if *no_line && of == Of::Whole {
                    forms.len() - 1
                } else {
                    self.form_of(n)
                };
                self.narrow_w(self.kid(n, f), s, of)
            }
            Kind::Fit { least, .. } => self.most(n, |me, k| me.narrow_w(k, least.at(s), of)),
            Kind::Fill { least, .. } => {
                let mut w = ENDLESS;
                for i in 0..self.len(n) {
                    w = w.min(self.narrow_w(self.kid(n, i), *least, of));
                }
                w
            }
            Kind::Scroll { gutter, .. } => self.narrow_w(self.kid(n, 0), s, of) + needs(*gutter),
            Kind::Within { pad, .. } => self.narrow_w(self.kid(n, 0), s, of) + needs(pad.w) * 2,
            Kind::Weigh { .. } => self.narrow_w(self.kid(n, 0), s, of),
        }
    }

    fn work_wish(&mut self, n: usize, s: f32) -> Unit {
        let node = self.nodes[n].node;
        match &*node.kind {
            Kind::Nothing => 0,
            Kind::Leaf { .. } => {
                let own = self.nodes[n]
                    .measure
                    .map_or(0, |m| needs(m.text.at(s) * m.width + m.pad.w));
                own.max(self.nodes[n].wide.as_ref().map_or(0, |w| w.at(s)))
            }
            Kind::Stack {
                axis: Axis::Down, ..
            } => self.most(n, |me, k| me.wish_w(k, s)),
            Kind::Stack { gap, items, .. } => {
                let (mut w, mut count) = (0, 0);
                for (i, item) in items.iter().enumerate() {
                    let one = self.asks(self.kid(n, i), item, s);
                    w += one;
                    count += item.gaps(one);
                }
                let w = w + gap.units(s) * (count - 1).max(0);
                w.max(self.nodes[n].wide.as_ref().map_or(0, |h| h.at(s)))
            }
            Kind::Wrap { .. } => self.lines(n, ENDLESS, s).w,
            Kind::Flow { .. } => {
                let wishes = self.wishes(n, s);
                columns(node, &wishes, 1, s).1.max(self.least_w(n, s))
            }
            Kind::Table { .. } => self.table_w(n, s),
            Kind::ByWidth { .. } => self.wish_w(self.kid(n, 0), s),
            Kind::Choice { .. } => {
                let f = self.form_of(n);
                self.wish_w(self.kid(n, f), s)
            }
            Kind::Fit { most, .. } => {
                let w = self.wish_w(self.kid(n, 0), most.at(s));
                w.max(self.least_w(n, s))
            }
            // It takes what it is given, so it asks for no more than it needs.
            Kind::Fill { .. } => self.least_w(n, s),
            Kind::Scroll { gutter, .. } => self.wish_w(self.kid(n, 0), s) + needs(*gutter),
            Kind::Within { pad, .. } => self.wish_w(self.kid(n, 0), s) + needs(pad.w) * 2,
            Kind::Weigh { .. } => self.wish_w(self.kid(n, 0), s),
        }
    }

    fn most(&mut self, n: usize, f: impl Fn(&mut Self, usize) -> Unit) -> Unit {
        let mut w = 0;
        for i in 0..self.len(n) {
            w = w.max(f(self, self.kid(n, i)));
        }
        w
    }

    /// The width item `k` asks of its row.
    fn asks(&mut self, k: usize, item: &Item<L>, s: f32) -> Unit {
        let floor = self.least_w(k, s).max(item.track.least);
        match item.track.want {
            Some(want) => want.max(floor),
            None => self.wish_w(k, s).max(floor),
        }
    }

    /// The widths of a row's items in `w`.
    pub fn widths(&mut self, n: usize, w: Unit, s: f32) -> Vec<Unit> {
        let node = self.nodes[n].node;
        let Kind::Stack { gap, items, .. } = &*node.kind else {
            return Vec::new();
        };
        let (mut lens, mut floors, mut count) = (Vec::new(), Vec::new(), 0);
        for (i, item) in items.iter().enumerate() {
            let k = self.kid(n, i);
            let floor = self.least_w(k, s).max(item.track.least);
            // One that grows takes what the others leave, and does not press
            // them for more.
            let grows = item.track.grow > 0.0 && item.track.want.is_none() && w < ENDLESS / 2;
            let len = if grows { floor } else { self.asks(k, item, s) };
            count += item.gaps(len);
            lens.push(len);
            floors.push(floor);
        }
        let room = w - gap.units(s) * (count - 1).max(0);
        let grow: Vec<_> = items.iter().map(|i| i.track.grow).collect();
        let mut widths = share(room, &lens, &floors, &grow);
        // One that folded may need less than it was given, which goes to those
        // that grow, or leaves its neighbour nearer.
        let mut spare = 0;
        for (i, item) in items.iter().enumerate() {
            if widths[i] < lens[i] && item.track.want.is_none() && item.track.grow == 0.0 {
                let k = self.kid(n, i);
                let snug = self.snug(k, widths[i], s);
                spare += widths[i] - snug;
                widths[i] = snug;
            }
        }
        let more = split(spare, &grow);
        widths.iter_mut().zip(more).for_each(|(w, more)| *w += more);
        widths
    }

    /// What `n` has use for of `w`: all of it where its lines would break
    /// elsewhere in less.
    pub fn snug(&mut self, n: usize, w: Unit, s: f32) -> Unit {
        let one = self.size(n, w, s, Of::Drawn);
        let lower = |me: &mut Self, of| me.size(n, one.w, s, of).h <= me.size(n, w, s, of).h;
        if one.w < w && lower(self, Of::Drawn) && lower(self, Of::Tight) {
            one.w
        } else {
            w
        }
    }

    fn remember(
        &mut self,
        n: usize,
        w: Unit,
        s: f32,
        of: Of,
        work: impl FnOnce(&mut Self) -> Takes,
    ) -> Takes {
        let info = &self.nodes[n];
        if info.crowded {
            return work(self);
        }
        let forms = self.forms & info.under;
        let mut at = info.known[of as usize];
        while let Some(known) = at.map(|at| &self.known[at]) {
            if known.w == w && known.s == s && known.forms == forms {
                return known.takes;
            }
            at = known.before;
        }
        let takes = work(self);
        let before = self.nodes[n].known[of as usize].replace(self.known.len());
        self.known.push(Known {
            w,
            s,
            forms,
            takes,
            before,
        });
        takes
    }

    /// What `n` takes in `w`, its choices as they are.
    pub fn size(&mut self, n: usize, w: Unit, s: f32, of: Of) -> Takes {
        self.remember(n, w, s, of, |me| me.work_size(n, w, s, of))
    }

    /// The height of a leaf, and down to its baseline.
    pub fn line(&self, m: &Measure, s: f32) -> (Unit, Unit) {
        let text = m.text.at(s);
        let whole = |v: f32| (v / self.pixel).round() * self.pixel;
        let own = whole(m.line * text) + m.pad.h;
        let above = (m.pad.h + (m.high - own).max(0.0)) / 2.0;
        (
            needs(own.max(m.high)),
            needs(whole(m.ascent * text) + above),
        )
    }

    fn work_size(&mut self, n: usize, w: Unit, s: f32, of: Of) -> Takes {
        let node = self.nodes[n].node;
        match &*node.kind {
            Kind::Nothing => Takes::default(),
            Kind::Leaf { leaf, .. } => {
                let Some(m) = self.nodes[n].measure else {
                    return Takes::default();
                };
                let (least, wish) = (self.least_w(n, s), self.wish_w(n, s));
                let h = if m.folds {
                    needs(self.host.folded(leaf, m.text.at(s), points(w)))
                } else {
                    self.line(&m, s).0
                };
                Takes {
                    w: wish.min(w.max(least)),
                    h,
                    over: past(least, w),
                }
            }
            Kind::Stack {
                axis: Axis::Down,
                gap,
                items,
                ..
            } => {
                let (mut all, mut count) = (Takes::default(), 0);
                for (i, item) in items.iter().enumerate() {
                    let one = self.size(self.kid(n, i), w, s, of);
                    let mut h = item.track.least.max(one.h);
                    if !matches!(of, Of::Tight | Of::Short) {
                        h = h.max(item.track.want.unwrap_or(0));
                    }
                    if of == Of::Need {
                        h = h.max(item.track.comfort);
                    }
                    all.h += h;
                    count += Unit::from(h > 0 && item.has_gaps());
                    all.w = all.w.max(one.w);
                    all.over += one.over;
                }
                all.h += gap.units(s) * (count - 1).max(0);
                if of == Of::Need {
                    all.h = self.held_h(n, w, s, all.h);
                }
                all
            }
            Kind::Stack {
                gap, align, items, ..
            } => {
                let widths = self.widths(n, w, s);
                let (mut all, mut count) = (Takes::default(), 0);
                let (mut up, mut down) = (0, 0);
                for (i, iw) in widths.iter().enumerate() {
                    let k = self.kid(n, i);
                    let one = self.size(k, *iw, s, of);
                    count += Unit::from(*iw > 0 && items[i].has_gaps());
                    all.w += iw;
                    all.over += one.over;
                    all.h = all.h.max(one.h);
                    if *align == Align::Baseline {
                        let base = self.base(k, *iw, s, one.h);
                        up = up.max(base);
                        down = down.max(one.h - base);
                    }
                }
                all.h = all.h.max(up + down);
                all.w += gap.units(s) * (count - 1).max(0);
                all.over += past(all.w, w);
                // The room it holds has to fit too, as a leaf's does.
                all.over = all.over.max(past(self.least_w(n, s), w));
                // One that gave way has all of its place: in only what it
                // came to it would give way again.
                let wish = self.wish_w(n, s);
                all.w = if wish > w {
                    all.w.max(w)
                } else {
                    all.w.max(wish)
                };
                all
            }
            Kind::Wrap { .. } => {
                let lines = self.lines(n, w, s);
                Takes {
                    w: lines.w,
                    h: lines.h,
                    over: lines.over,
                }
            }
            Kind::Flow { row_gap, .. } => {
                let least = self.least_w(n, s);
                let flow = self.flow(n, w, s);
                Takes {
                    w: flow.w.min(w.max(least)),
                    h: stacked(flow.rows, flow.row_h, row_gap.units(s)),
                    over: past(least, w),
                }
            }
            Kind::Table { .. } => self.table_size(n, w, s),
            Kind::ByWidth { .. } => {
                let f = self.way(n, w, s);
                self.size(self.kid(n, f), w, s, of)
            }
            Kind::Choice { .. } => {
                let f = self.form_of(n);
                self.size(self.kid(n, f), w, s, of)
            }
            Kind::Fit { .. } => {
                let size = self.fit(n, w, s);
                let takes = self.size(self.kid(n, 0), w, size, of);
                // A table can be wider in smaller text, and the place it gets
                // has to do for the smallest as well.
                Takes {
                    w: takes.w.max(self.least_w(n, s)),
                    ..takes
                }
            }
            Kind::Fill { least, .. } => {
                let mut best = Takes {
                    over: ENDLESS,
                    ..Takes::default()
                };
                for i in 0..self.len(n) {
                    let one = self.size(self.kid(n, i), w, *least, of);
                    if one.cost() < best.cost() {
                        best = one;
                    }
                }
                Takes {
                    w: if w < ENDLESS { w } else { self.least_w(n, s) },
                    ..best
                }
            }
            Kind::Scroll { gutter, lines, .. } => {
                let k = self.kid(n, 0);
                let inner = (w - needs(*gutter)).max(0);
                let h = self.first_lines(k, inner, s, *lines);
                Takes {
                    w: self.wish_w(n, s).min(w),
                    h,
                    over: self.size(k, inner, s, of).over,
                }
            }
            Kind::Within { pad, .. } => {
                let pads = (needs(pad.w) * 2, needs(pad.h) * 2);
                let one = self.size(self.kid(n, 0), (w - pads.0).max(0), s, of);
                Takes {
                    w: one.w + pads.0,
                    h: one.h + pads.1,
                    over: one.over,
                }
            }
            Kind::Weigh { .. } => {
                let child = self.size(self.kid(n, 0), w, s, of);
                // The rest of it can scroll, but not to the side.
                let h = if matches!(of, Of::Need | Of::Short) {
                    self.size(self.kid(n, 1), w, s, of).h
                } else {
                    child.h
                };
                Takes { h, ..child }
            }
        }
    }

    /// `h`, or where `n` is held the most it has been.
    pub fn held_h(&mut self, n: usize, w: Unit, s: f32, h: Unit) -> Unit {
        let (hold, epoch) = (self.nodes[n].node.hold, self.nodes[n].epoch);
        let at = (w, s, self.forms_under(n));
        hold.map_or(h, |name| self.kept.highest(name, epoch, at, h))
    }

    /// Down to the baseline of `n`, `h` high: that of the text it starts with.
    /// What has lines of its own, or goes by the height it gets, stands on its
    /// bottom edge.
    pub fn base(&mut self, n: usize, w: Unit, s: f32, h: Unit) -> Unit {
        let node = self.nodes[n].node;
        match &*node.kind {
            Kind::Leaf { .. } => self.nodes[n].measure.map_or(h, |m| self.line(&m, s).1),
            Kind::Stack { axis, align, .. } => {
                let across = *axis == Axis::Across;
                let widths = if across {
                    self.widths(n, w, s)
                } else {
                    vec![w; self.len(n)]
                };
                let mut line = None;
                for (i, w) in widths.into_iter().enumerate() {
                    let k = self.kid(n, i);
                    let one = self.size(k, w, s, Of::Drawn).h;
                    if one == 0 {
                        continue;
                    }
                    let base = self.base(k, w, s, one);
                    match align {
                        Align::Baseline => line = line.max(Some(base)),
                        Align::Center if across => return base + (h - one) / 2,
                        _ => return base,
                    }
                }
                line.unwrap_or(h)
            }
            Kind::ByWidth { .. } => {
                let f = self.way(n, w, s);
                self.base(self.kid(n, f), w, s, h)
            }
            Kind::Choice { .. } => {
                let f = self.form_of(n);
                self.base(self.kid(n, f), w, s, h)
            }
            Kind::Fit { .. } => {
                let s = self.fit(n, w, s);
                self.base(self.kid(n, 0), w, s, h)
            }
            Kind::Within { pad, .. } => {
                let (x, y) = (needs(pad.w), needs(pad.h));
                let inside = ((w - x * 2).max(0), (h - y * 2).max(0));
                y + self.base(self.kid(n, 0), inside.0, s, inside.1)
            }
            Kind::Weigh { .. } => self.base(self.kid(n, 0), w, s, h),
            _ => h,
        }
    }

    /// The height of the first `lines` lines of `n`.
    fn first_lines(&mut self, n: usize, w: Unit, s: f32, lines: usize) -> Unit {
        let node = self.nodes[n].node;
        match &*node.kind {
            _ if lines == 0 => 0,
            Kind::Flow { row_gap, .. } => {
                let flow = self.flow(n, w, s);
                stacked(flow.rows.min(lines), flow.row_h, row_gap.units(s))
            }
            // What is under it is its last lines.
            Kind::Stack {
                axis: Axis::Down,
                items,
                ..
            } if !items.is_empty() => {
                let kids = (0..self.len(n)).map(|i| self.kid(n, i));
                let kids: Vec<_> = kids.collect();
                let mut firsts = kids.into_iter().map(|k| self.first_lines(k, w, s, lines));
                firsts.find(|h| *h > 0).unwrap_or(0)
            }
            _ => self.size(n, w, s, Of::Drawn).h,
        }
    }
}

/// `count` of `each`, `gap` apart.
fn stacked(count: usize, each: Unit, gap: Unit) -> Unit {
    count as Unit * each + (count as Unit - 1).max(0) * gap
}

fn past(needs: Unit, has: Unit) -> Unit {
    (needs - has).max(0)
}

/// Share `room` between lengths: what is short comes from what each has over
/// its floor, in proportion, and what is left goes to those that grow. All of
/// it is given out, to the last unit.
pub(crate) fn share(room: Unit, lens: &[Unit], floors: &[Unit], grow: &[f32]) -> Vec<Unit> {
    let mut out = lens.to_vec();
    let over = lens.iter().sum::<Unit>() - room;
    if over > 0 {
        let gives: Vec<f32> = lens
            .iter()
            .zip(floors)
            .map(|(l, f)| (l - f) as f32)
            .collect();
        let all = lens.iter().zip(floors).map(|(l, f)| l - f).sum::<Unit>();
        let parts = split(over.min(all), &gives);
        // None gives more than it has; what that leaves the next ones do.
        let mut left = 0;
        for i in 0..out.len() {
            let gives = (parts[i] + left).min(lens[i] - floors[i]);
            left += parts[i] - gives;
            out[i] -= gives;
        }
        for i in 0..out.len() {
            let gives = left.min(out[i] - floors[i]);
            left -= gives;
            out[i] -= gives;
        }
    } else if room < ENDLESS / 2 {
        out.iter_mut()
            .zip(split(-over, grow))
            .for_each(|(l, part)| *l += part);
    }
    out
}

/// `all` in parts as large as `by` says, which add up to it.
fn split(all: Unit, by: &[f32]) -> Vec<Unit> {
    let sum: f32 = by.iter().sum();
    let (mut upto, mut given) = (0.0, 0);
    by.iter()
        .map(|part| {
            if sum <= 0.0 {
                return 0;
            }
            upto += part;
            let end = ((f64::from(all) * f64::from(upto / sum)).round() as Unit).min(all);
            let part = end - given;
            given = end;
            part
        })
        .collect()
}
