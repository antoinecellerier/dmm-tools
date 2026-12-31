//! The tree as it is worked on, and the way through it.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::ops::Range;

use crate::kept::Kept;
use crate::measure::{ENDLESS, Host, Measure, Size, Wide, has, points};
use crate::place::{Layout, Place, Rect};
use crate::size::{Asked, Mix, Of, Takes};
use crate::tree::{Axis, Id, Kind, Node, Track};

/// The choices told apart in what is remembered of sizes.
pub(crate) const TOLD_APART: usize = 32;

/// Make the choices in `tree` for `area` and say where everything goes, with
/// text at `scale` where the tree does not say another. In an area without
/// end below, it has the height it takes.
pub fn solve<'t, L>(
    tree: &'t Node<L>,
    area: Rect,
    scale: f32,
    host: &mut impl Host<L>,
    kept: &mut Kept,
) -> Layout<'t, L> {
    solve_with(tree, area, scale, host, kept, None).0
}

/// Why the choices in `tree` have the forms [`solve`] gives them: a line for
/// each on show, in the order they are made. `[ ]` marks the form it has; what
/// is after a form is the width and height all of its place would need with it.
/// Of a [`by_width`](crate::by_width) it is the width it needs itself.
pub fn why<L>(
    tree: &Node<L>,
    area: Rect,
    scale: f32,
    host: &mut impl Host<L>,
    kept: &Kept,
) -> Vec<String> {
    solve_with(tree, area, scale, host, &mut kept.clone(), Some(vec![])).1
}

fn solve_with<'t, L>(
    tree: &'t Node<L>,
    area: Rect,
    scale: f32,
    host: &mut impl Host<L>,
    kept: &mut Kept,
    why: Option<Vec<String>>,
) -> (Layout<'t, L>, Vec<String>) {
    kept.begin(area.w, area.h);
    let mut s = Solver::new(tree, host, kept, scale);
    s.why = why;
    let mut place = Place {
        x: 0,
        y: 0,
        w: has(area.w),
        h: has(area.h),
        given: has(area.w),
    };
    s.origin = (area.x, area.y);
    s.decide(0, 0, place.w, place.h, scale);
    let endless = place.h == ENDLESS;
    let of = if endless { Of::Drawn } else { Of::Tight };
    let takes = s.size(0, place.w, scale, of);
    if endless {
        place.h = takes.h;
    }
    s.out.found.size = Size {
        w: points(takes.w),
        h: points(takes.h),
    };
    s.place(0, place, scale);
    let made = (s.out, s.why.unwrap_or_default());
    kept.end();
    made
}

/// The least place `tree` is whole in, with all that gives way at its least,
/// and the least height in `width` where that is wider: with the room `kept`
/// holds, whatever forms are on screen.
pub fn least<L>(
    tree: &Node<L>,
    width: f32,
    scale: f32,
    host: &mut impl Host<L>,
    kept: &Kept,
) -> Size {
    let mut kept = kept.room();
    let mut s = Solver::new(tree, host, &mut kept, scale);
    let w = s.least_w(0, scale);
    let at = w.max(has(width));
    s.cheapest(0, &|s| s.size(0, at, scale, Of::Tight).cost());
    Size {
        w: points(w),
        h: points(s.size(0, at, scale, Of::Tight).h),
    }
}

pub(crate) struct Info<'t, L> {
    pub node: &'t Node<L>,
    pub kids: Range<usize>,
    pub end: usize,
    pub epoch: u64,
    /// The choice it is.
    pub slot: Option<usize>,
    /// The bits of the choices under it, in `forms`.
    pub under: u128,
    /// Too many to remember its size by.
    pub crowded: bool,
    pub measure: Option<Measure>,
    /// The room it holds: of a wrap, all of it on one line.
    pub wide: Option<Wide>,
}

/// A choice, wherever in the tree it is found.
pub(crate) struct Slot {
    pub name: Id,
    pub epoch: u64,
    pub rank: u8,
    /// Its better forms may cost no height.
    pub no_line: bool,
    /// Its forms, the best first.
    pub keys: Vec<&'static str>,
    /// The one it has.
    pub form: usize,
    /// The one on screen.
    pub last: Option<usize>,
    /// The tightest place it is in: what gives its content a height.
    pub scope: usize,
    /// The choice it is a part of a form of.
    pub parent: Option<usize>,
}

pub(crate) struct Solver<'a, 't, L, H> {
    pub host: &'a mut H,
    pub kept: &'a mut Kept,
    pub nodes: Vec<Info<'t, L>>,
    pub kids: Vec<usize>,
    pub slots: Vec<Slot>,
    /// The form of each choice, packed.
    pub forms: u128,
    pub memo: HashMap<Asked, Takes, BuildHasherDefault<Mix>>,
    pub pixel: f32,
    pub origin: (f32, f32),
    /// Nothing got less than it takes so far.
    pub sound: bool,
    pub out: Layout<'t, L>,
    /// What [`why`] says so far, where it is asked.
    pub why: Option<Vec<String>>,
}

impl<'a, 't, L, H: Host<L>> Solver<'a, 't, L, H> {
    fn new(tree: &'t Node<L>, host: &'a mut H, kept: &'a mut Kept, scale: f32) -> Self {
        let pixel = 1.0 / host.pixels_per_point();
        let mut s = Self {
            host,
            kept,
            nodes: Vec::new(),
            kids: Vec::new(),
            slots: Vec::new(),
            forms: 0,
            memo: HashMap::default(),
            pixel,
            origin: (0.0, 0.0),
            sound: false,
            out: Layout::default(),
            why: None,
        };
        s.read(tree, 0, 0, None);
        s.narrowest(None, 0, scale);
        s
    }

    // --- reading the tree ---

    fn read(
        &mut self,
        node: &'t Node<L>,
        epoch: u64,
        scope: usize,
        parent: Option<usize>,
    ) -> usize {
        let epoch = node.epoch.map_or(epoch, |e| crate::tree::id((epoch, e)).0);
        let at = self.nodes.len();
        self.nodes.push(Info {
            node,
            kids: 0..0,
            end: 0,
            epoch,
            slot: None,
            under: 0,
            crowded: false,
            measure: None,
            wide: None,
        });
        // What scrolls or is given its text size by its place has one of its
        // own, so its choices are made there.
        let own = matches!(node.kind, Kind::Scroll { .. } | Kind::Fill { .. });
        let scope = if own { at } else { scope };
        if let Kind::Leaf { leaf, .. } = &node.kind {
            self.nodes[at].measure = Some(self.host.measure(leaf));
        }
        if let Kind::Choice { .. } = &node.kind {
            self.read_choice(node, at, epoch, scope, parent);
        }
        let parent = self.nodes[at].slot.or(parent);
        let mut under = Vec::new();
        node.kids(|kid| under.push(kid));
        let sized = |i: usize| matches!(&node.kind, Kind::Stack { items, .. } if items[i].track.want.is_some());
        let under: Vec<usize> = under
            .into_iter()
            .enumerate()
            .map(|(i, kid)| {
                let inner = if sized(i) { self.nodes.len() } else { scope };
                self.read(kid, epoch, inner, parent)
            })
            .collect();
        for kid in &under {
            self.nodes[at].under |= self.nodes[*kid].under;
            self.nodes[at].crowded |= self.nodes[*kid].crowded;
        }
        let first = self.kids.len();
        self.kids.extend(under);
        self.nodes[at].kids = first..self.kids.len();
        self.nodes[at].end = self.nodes.len();
        if let Kind::Leaf { room_for, .. } = &node.kind
            && !room_for.is_empty()
        {
            let mut wide = Wide::default();
            room_for
                .iter()
                .for_each(|other| wide.widen(&self.host.measure(other).wide()));
            self.nodes[at].wide = Some(wide);
        }
        if let Some(name) = node.hold {
            if let Some(wide) = self.own_wide(at).or_else(|| self.on_one_line(at)) {
                self.nodes[at].wide = Some(self.kept.widest(name, epoch, &wide));
            } else {
                debug_assert!(
                    matches!(
                        node.kind,
                        Kind::Wrap { .. }
                            | Kind::Stack {
                                axis: Axis::Down,
                                ..
                            }
                    ),
                    "nothing to hold of {}",
                    node.sketch()
                );
            }
        }
        at
    }

    fn read_choice(
        &mut self,
        node: &'t Node<L>,
        at: usize,
        epoch: u64,
        scope: usize,
        parent: Option<usize>,
    ) {
        let Kind::Choice {
            name,
            rank,
            no_line,
            forms,
        } = &node.kind
        else {
            return;
        };
        let made = self.slots.iter().position(|s| s.name == *name);
        debug_assert!(
            made.is_none_or(|slot| self.slots[slot].scope == scope),
            "one choice is made in one place"
        );
        let slot = made.unwrap_or_else(|| {
            let keys: Vec<_> = forms.iter().map(|f| f.key).collect();
            debug_assert!(!keys.is_empty(), "a choice has forms");
            debug_assert!(
                self.slots
                    .iter()
                    .all(|s| s.scope != scope || s.no_line || *no_line || s.rank != *rank),
                "two choices of rank {rank} in one place"
            );
            let place = &self.nodes[scope].node.kind;
            debug_assert!(
                !matches!(place, Kind::Fill { .. }),
                "a fill's arrangements are its choices"
            );
            debug_assert!(
                !matches!(place, Kind::Scroll { fits_content, .. } if *fits_content),
                "how high a scroll is goes by what is in it: a page can have choices"
            );
            let last = self
                .kept
                .on_screen(*name, epoch)
                .and_then(|form| keys.iter().position(|k| *k == form.key));
            self.slots.push(Slot {
                name: *name,
                epoch,
                rank: *rank,
                no_line: *no_line,
                keys,
                form: 0,
                last,
                scope,
                parent,
            });
            self.slots.len() - 1
        });
        let told_apart = self.told_apart(slot);
        let info = &mut self.nodes[at];
        info.slot = Some(slot);
        if told_apart {
            info.under = 0xf << (slot * 4);
        } else {
            info.crowded = true;
        }
    }

    /// Whether the form of `slot` is a part of what sizes are remembered by.
    pub fn told_apart(&self, slot: usize) -> bool {
        slot < TOLD_APART && self.slots[slot].keys.len() <= 16
    }

    pub fn kid(&self, n: usize, i: usize) -> usize {
        self.kids[self.nodes[n].kids.start + i]
    }
    pub fn len(&self, n: usize) -> usize {
        self.nodes[n].kids.len()
    }

    /// The width of the wrap `n` were it not broken, at any text size.
    pub fn on_one_line(&self, n: usize) -> Option<Wide> {
        let Kind::Wrap { gap, .. } = &self.nodes[n].node.kind else {
            return None;
        };
        let mut wide = Wide::default();
        for i in 0..self.len(n) {
            wide.plus(&self.own_wide(self.kid(n, i))?);
            if i > 0 {
                wide.add(*gap, 1.0);
                wide.parts += 1;
            }
        }
        Some(wide)
    }

    /// The width of `n` at any text size, where it is a row of leaves.
    fn own_wide(&self, n: usize) -> Option<Wide> {
        match &self.nodes[n].node.kind {
            Kind::Nothing => Some(Wide::default()),
            Kind::Leaf { .. } => {
                let mut wide = self.nodes[n].measure?.wide();
                if let Some(w) = &self.nodes[n].wide {
                    wide.widen(w);
                }
                Some(wide)
            }
            Kind::Stack {
                axis: Axis::Across,
                gap,
                items,
                ..
            } => {
                let mut wide = Wide::default();
                let mut count = 0;
                for (i, item) in items.iter().enumerate() {
                    if item.track != Track::default() {
                        return None;
                    }
                    let one = self.own_wide(self.kid(n, i))?;
                    if one.at(100.0) > 0 {
                        wide.plus(&one);
                        count += 1;
                    }
                }
                let gaps = (count - 1).max(0);
                wide.add(*gap, gaps as f32);
                wide.parts += gaps;
                Some(wide)
            }
            _ => None,
        }
    }
}
