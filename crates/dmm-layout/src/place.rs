//! Where everything goes.

use crate::kept::HeldLines;
use crate::measure::{Host, Size, Unit, needs, points};
use crate::size::{Of, share};
use crate::solve::Solver;
use crate::tree::{Align, Axis, Id, Item, Kind, id};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// A place inside the area, in units.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub x: Unit,
    pub y: Unit,
    pub w: Unit,
    pub h: Unit,
    /// The width its size was asked in, of which it may have only what it has
    /// use for: what its lines are held for.
    pub given: Unit,
}

impl Place {
    /// One with all the width it was given.
    pub fn new((x, y): (Unit, Unit), w: Unit, h: Unit) -> Self {
        let given = w;
        Self { x, y, w, h, given }
    }
}

/// What to draw, in order. What is entered is left again.
#[derive(Debug, PartialEq)]
pub enum Event<'t, L> {
    /// Draw this there, with text at `scale`.
    Leaf {
        leaf: &'t L,
        rect: Rect,
        scale: f32,
    },
    /// What follows is within this.
    Enter {
        around: &'t L,
        rect: Rect,
    },
    Leave,
    /// What follows scrolls in `rect` by its place in the tree, and is
    /// `height` high in all.
    Scroll {
        id: Id,
        /// What draws that, where it is not the usual.
        by: Option<&'t L>,
        rect: Rect,
        height: f32,
    },
    EndScroll,
}

/// A layout, made.
#[derive(Debug)]
pub struct Layout<'t, L> {
    pub events: Vec<Event<'t, L>>,
    pub found: Found,
    /// The first thing that got less than it takes, in a window that was
    /// large enough for the whole: a fault in the engine. Looked for in debug
    /// builds.
    pub fault: Option<String>,
}

impl<L> Default for Layout<'_, L> {
    fn default() -> Self {
        Self {
            events: vec![],
            found: Found::default(),
            fault: None,
        }
    }
}

impl<L> std::ops::Deref for Layout<'_, L> {
    type Target = Found;
    fn deref(&self) -> &Found {
        &self.found
    }
}

/// What a layout came to: which form each choice has, and where things are.
#[derive(Debug, Default, Clone)]
pub struct Found {
    forms: Vec<(Id, &'static str)>,
    scales: Vec<(Id, f32)>,
    places: Vec<(Id, (Rect, f32))>,
    /// The room it takes, which can be less or more than it was given.
    pub size: Size,
}

impl Found {
    /// The form the choice or fill `name` has, where it is drawn.
    pub fn form(&self, name: impl std::hash::Hash) -> Option<&'static str> {
        find(&self.forms, name)
    }
    /// The text size the fill `name`, or the node with that id, came to.
    pub fn scale(&self, name: impl std::hash::Hash) -> Option<f32> {
        find(&self.scales, &name).or_else(|| find(&self.places, &name).map(|(_, s)| s))
    }
    /// Where the node with the id `name` is.
    pub fn place(&self, name: impl std::hash::Hash) -> Option<Rect> {
        find(&self.places, name).map(|(rect, _)| rect)
    }
}

/// The gap before each cell of a row: none before the first.
fn cell_gaps_of(gaps: &[crate::Len], s: f32) -> impl Iterator<Item = Unit> + '_ {
    std::iter::once(0).chain(gaps.iter().map(move |gap| gap.units(s)))
}

fn find<T: Copy>(of: &[(Id, T)], name: impl std::hash::Hash) -> Option<T> {
    let name = id(name);
    of.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

impl<'t, L, H: Host<L>> Solver<'_, 't, L, H> {
    pub fn rect(&self, r: Place) -> Rect {
        Rect {
            x: self.origin.0 + points(r.x),
            y: self.origin.1 + points(r.y),
            w: points(r.w),
            h: points(r.h),
        }
    }

    /// Stand `n` in `r`.
    pub fn place(&mut self, n: usize, r: Place, s: f32) {
        let info = &self.nodes[n];
        let (node, epoch) = (info.node, info.epoch);
        if let Some(name) = node.id {
            self.out.found.places.push((name, (self.rect(r), s)));
        }
        if cfg!(debug_assertions) {
            self.check(n, r, s);
        }
        match &node.kind {
            Kind::Nothing => {}
            Kind::Leaf { leaf, .. } => self.out.events.push(Event::Leaf {
                leaf,
                rect: self.rect(r),
                scale: s,
            }),
            Kind::Stack {
                axis: Axis::Down, ..
            } => self.place_column(n, r, s),
            Kind::Stack { .. } => self.place_row(n, r, s),
            Kind::Wrap { .. } => self.place_wrap(n, r, s),
            Kind::Flow { .. } => self.place_flow(n, r, s),
            Kind::Table { .. } => self.place_table(n, r, s),
            Kind::ByWidth { name, forms } => {
                let f = self.way(n, r.w, s);
                self.out.found.forms.push((*name, forms[f].key));
                if self.why.is_some() {
                    let mut line = format!("in {:.0}:", points(r.w));
                    for (i, form) in forms.iter().enumerate() {
                        let needs = points(self.least_w(self.kid(n, i), s)).ceil();
                        let mark = if i == f { ["[", "]"] } else { ["", ""] };
                        line += &format!(" {}{}{} {needs:.0}", mark[0], form.key, mark[1]);
                    }
                    self.why.get_or_insert_default().push(line);
                }
                self.place(self.kid(n, f), r, s);
            }
            Kind::Choice { name, forms, .. } => {
                let f = self.form_of(n);
                debug_assert!(
                    self.out.found.forms.iter().all(|(n, _)| n != name),
                    "a choice is drawn twice: {}",
                    node.sketch()
                );
                self.out.found.forms.push((*name, forms[f].key));
                self.place(self.kid(n, f), r, s);
            }
            Kind::Fit { .. } => {
                let s = self.fit(n, r.w, s);
                self.place(self.kid(n, 0), r, s);
            }
            Kind::Fill { name, forms, .. } => {
                let (f, s) = self.arrange(n, r.w, r.h);
                self.out.found.forms.push((*name, forms[f].key));
                self.out.found.scales.push((*name, s));
                self.kept.show(*name, epoch, forms[f].key, s);
                self.place(self.kid(n, f), r, s);
            }
            Kind::Scroll { .. } => self.place_scroll(n, r, s),
            Kind::Within { around, pad, .. } => {
                self.out.events.push(Event::Enter {
                    around,
                    rect: self.rect(r),
                });
                let (x, y) = (needs(pad.w), needs(pad.h));
                let inner = Place {
                    x: r.x + x,
                    y: r.y + y,
                    w: (r.w - x * 2).max(0),
                    h: (r.h - y * 2).max(0),
                    given: (r.given - x * 2).max(0),
                };
                self.place(self.kid(n, 0), inner, s);
                self.out.events.push(Event::Leave);
            }
            Kind::Weigh { .. } => self.place(self.kid(n, 0), r, s),
        }
    }

    /// What everything rests on: a thing that has the room it takes gives each
    /// of its parts the room that takes. Then it is enough that the whole
    /// fits.
    fn check(&mut self, n: usize, r: Place, s: f32) {
        let takes = self.size(n, r.w, s, Of::Tight);
        if n == 0 {
            self.sound = takes.fits(r.h);
        } else if self.sound && !takes.fits(r.h) {
            self.sound = false;
            let what = self.nodes[n].node.sketch();
            self.out.fault = Some(format!(
                "node {n} has {}x{}, takes {takes:?}: {what}",
                r.w, r.h
            ));
        }
    }

    /// The height past which `n` has no use for more: that of all of what
    /// scrolls in it, unless something else in it grows.
    fn useful_h(&mut self, n: usize, w: Unit, s: f32) -> Unit {
        let node = self.nodes[n].node;
        match &node.kind {
            Kind::Scroll {
                fits_content: true, ..
            } => self.size(self.kid(n, 0), w, s, Of::Drawn).h,
            Kind::Within { pad, .. } => {
                let pads = (needs(pad.w) * 2, needs(pad.h) * 2);
                let inside = self.useful_h(self.kid(n, 0), (w - pads.0).max(0), s);
                inside.saturating_add(pads.1)
            }
            Kind::Stack {
                axis: Axis::Down,
                gap,
                items,
                ..
            } => {
                let (mut all, mut count) = (0, 0);
                for (i, item) in items.iter().enumerate() {
                    let one = if item.track.grow > 0.0 && !item.node.has_scroll() {
                        Unit::MAX
                    } else {
                        self.useful_h(self.kid(n, i), w, s)
                    };
                    let one = one.max(item.track.least).max(item.track.want.unwrap_or(0));
                    count += item.gaps(one);
                    all = one.saturating_add(all);
                }
                all.saturating_add(gap.units(s) * (count - 1).max(0))
            }
            Kind::Stack {
                axis: Axis::Across, ..
            } => {
                let widths = self.widths(n, w, s);
                let kids = (0..self.len(n)).map(|i| (self.kid(n, i), widths[i]));
                let kids: Vec<_> = kids.collect();
                kids.into_iter()
                    .map(|(k, w)| self.useful_h(k, w, s))
                    .max()
                    .unwrap_or(0)
            }
            _ => self.size(n, w, s, Of::Drawn).h,
        }
    }

    fn place_column(&mut self, n: usize, r: Place, s: f32) {
        let node = self.nodes[n].node;
        let Kind::Stack {
            gap, align, items, ..
        } = &node.kind
        else {
            return;
        };
        let gap = gap.units(s);
        let (mut lens, mut floors, mut mosts, mut count) = (vec![], vec![], vec![], 0);
        for (i, item) in items.iter().enumerate() {
            let k = self.kid(n, i);
            let floor = self.size(k, r.w, s, Of::Tight).h.max(item.track.least);
            let len = item.track.want.unwrap_or(0).max(floor);
            count += item.gaps(len);
            floors.push(floor);
            lens.push(len);
            mosts.push(if item.node.has_scroll() {
                self.useful_h(k, r.w, s)
            } else {
                Unit::MAX
            });
        }
        let room = r.h - gap * (count - 1).max(0);
        // What scrolls has all of its height before the rest grows, and one
        // that reaches its most leaves its part to the others.
        let grows = |scrolls: bool| {
            let grow = |i: &Item<L>| match i.node.has_scroll() == scrolls {
                true => i.track.grow,
                false => 0.0,
            };
            items.iter().map(grow).collect::<Vec<_>>()
        };
        let mut grow = grows(true);
        let mut hs = share(room, &lens, &floors, &grow);
        while let Some(i) =
            (0..hs.len()).find(|i| grow[*i] > 0.0 && hs[*i] > mosts[*i].max(lens[*i]))
        {
            grow[i] = 0.0;
            lens[i] = mosts[i].max(lens[i]);
            hs = share(room, &lens, &floors, &grow);
        }
        let hs = share(room, &hs, &hs, &grows(false));
        let mut y = r.y;
        for (i, item) in items.iter().enumerate() {
            let (k, h) = (self.kid(n, i), hs[i]);
            if h <= 0 {
                continue;
            }
            if item.track.want.is_some() {
                self.decide(k, k, r.w, h, s);
            }
            let w = match align {
                Align::Fill | Align::Baseline => r.w,
                _ => self.snug(k, r.w, s),
            };
            let x = r.x + across(*align, r.w - w);
            self.place(k, Place { x, y, w, h, ..r }, s);
            y += h + if item.has_gaps() { gap } else { 0 };
        }
    }

    fn place_row(&mut self, n: usize, r: Place, s: f32) {
        let node = self.nodes[n].node;
        let Kind::Stack {
            gap, align, items, ..
        } = &node.kind
        else {
            return;
        };
        let widths = self.widths(n, r.w, s);
        let whole = self.size(n, r.w, s, Of::Drawn).h <= r.h;
        let of = if whole { Of::Drawn } else { Of::Tight };
        let mut hs = Vec::with_capacity(widths.len());
        let mut bases = Vec::with_capacity(widths.len());
        for (i, w) in widths.iter().enumerate() {
            let k = self.kid(n, i);
            let h = self.size(k, *w, s, of).h;
            hs.push(h);
            bases.push(if *align == Align::Baseline {
                self.base(k, *w, s, h)
            } else {
                0
            });
        }
        let line = bases.iter().copied().max().unwrap_or(0);
        for (i, w) in widths.iter().enumerate() {
            if items[i].node.has_scroll() {
                let useful = self.useful_h(self.kid(n, i), *w, s);
                hs[i] = hs[i].max(useful.min(r.h - (line - bases[i])));
            }
        }
        let mut x = r.x;
        for (i, item) in items.iter().enumerate() {
            let (k, w) = (self.kid(n, i), widths[i]);
            if w <= 0 {
                continue;
            }
            let (y, h) = match align {
                Align::Fill => (r.y, r.h),
                Align::Baseline => (r.y + line - bases[i], hs[i]),
                _ => (r.y + across(*align, r.h - hs[i]), hs[i]),
            };
            if item.track.want.is_some() {
                self.decide(k, k, w, h, s);
            }
            self.place(k, Place::new((x, y), w, h), s);
            x += w + if item.has_gaps() { gap.units(s) } else { 0 };
        }
    }

    fn place_wrap(&mut self, n: usize, r: Place, s: f32) {
        let info = &self.nodes[n];
        let (node, epoch) = (info.node, info.epoch);
        let Kind::Wrap {
            gap,
            line_gap,
            hanging,
            last_fills,
            items,
        } = &node.kind
        else {
            return;
        };
        let lines = self.lines(n, r.w, s);
        if let Some(name) = node.hold {
            let drawn = HeldLines {
                count: lines.lines.len(),
                high: lines.high().unwrap_or(0),
                all: lines.lines.iter().map(|l| l.1).sum(),
                scale: s,
            };
            self.kept
                .keep_lines(name, epoch, self.forms_under(n), r.given, drawn);
        }
        let mut firsts = Vec::with_capacity(items.len());
        let mut k = 0;
        for (lead, _) in items {
            firsts.push(k);
            k += 1 + usize::from(lead.is_some());
        }
        let mut y = r.y;
        for (i, (range, h)) in lines.lines.into_iter().enumerate() {
            let start = r.x + if i == 0 { 0 } else { hanging.units(s) };
            let mut x = start;
            for i in range {
                let (one, lead) = lines.items[i];
                if one.w == 0 {
                    continue;
                }
                if x > start {
                    x += gap.units(s);
                    if let Some(lead) = lead {
                        let lead_at = Place::new((x, y), lead.w, h);
                        self.place(self.kid(n, firsts[i] + 1), lead_at, s);
                        x += lead.w + gap.units(s);
                    }
                }
                let last = *last_fills && i + 1 == items.len();
                let rest = if last { r.x + r.w - x } else { 0 };
                let spot = Place::new((x, y + (h - one.h) / 2), one.w.max(rest), one.h);
                self.place(self.kid(n, firsts[i]), spot, s);
                x += spot.w;
            }
            y += h + line_gap.units(s);
        }
    }

    fn place_flow(&mut self, n: usize, r: Place, s: f32) {
        let node = self.nodes[n].node;
        let Kind::Flow {
            cells,
            across,
            cell_gaps,
            ends,
            column_gap,
            row_gap,
            within,
            ..
        } = &node.kind
        else {
            return;
        };
        let rows = self.rows(n, r.w, s);
        let (tracks, row_h) = self.table(n, rows, r.w, s);
        let mut left = r.x;
        for (column, tracks) in tracks.chunks(*across).enumerate() {
            let mut end = left;
            for line in 0..rows {
                let first = (column * rows + line) * across;
                if first >= cells.len() {
                    break;
                }
                let y = r.y + line as Unit * (row_h + row_gap.units(s));
                let mut x = left;
                let around = within.get(first / across);
                if let Some(around) = around {
                    let gaps = tracks.iter().zip(cell_gaps_of(cell_gaps, s));
                    let w = gaps.map(|(t, gap)| if *t > 0 { t + gap } else { 0 }).sum();
                    let row = Place::new((x, y), w, row_h);
                    self.out.events.push(Event::Enter {
                        around,
                        rect: self.rect(row),
                    });
                }
                for (c, track) in tracks.iter().enumerate() {
                    if c > 0 && *track > 0 {
                        x += cell_gaps[c - 1].units(s);
                    }
                    let k = self.kid(n, first + c);
                    let w = self.size(k, *track, s, Of::Drawn).w.min(*track);
                    let shift = if ends[c] { track - w } else { 0 };
                    if w > 0 {
                        self.place(k, Place::new((x + shift, y), w, row_h), s);
                    }
                    x += track;
                }
                if around.is_some() {
                    self.out.events.push(Event::Leave);
                }
                end = x;
            }
            left = end + column_gap.units(s);
        }
    }

    fn place_scroll(&mut self, n: usize, r: Place, s: f32) {
        let node = self.nodes[n].node;
        let Kind::Scroll {
            name,
            by,
            gutter,
            judged_at,
            ..
        } = &node.kind
        else {
            return;
        };
        let (k, judged) = (self.kid(n, 0), r.h.max(needs(*judged_at)));
        let mut w = r.w;
        self.decide(n, k, w, judged, s);
        let mut h = self.size(k, w, s, Of::Tight).h;
        if h > r.h && *gutter > 0.0 {
            // Narrower content is no lower, so it still scrolls.
            w = (w - needs(*gutter)).max(0);
            h = self.size(k, w, s, Of::Tight).h;
        }
        self.out.events.push(Event::Scroll {
            id: *name,
            by: by.as_ref(),
            rect: self.rect(r),
            height: points(h.max(r.h)),
        });
        self.place(k, Place::new((r.x, r.y), w, h.max(r.h)), s);
        self.out.events.push(Event::EndScroll);
    }
}

fn across(align: Align, spare: Unit) -> Unit {
    match align {
        Align::Center => spare / 2,
        _ => 0,
    }
}
