//! The tree as it is worked on, and the way through it.

use std::ops::Range;

use crate::choose::Turn;
use crate::kept::Kept;
use crate::measure::{ENDLESS, Host, Measure, Size, Unit, Wide, has, points};
use crate::place::{Layout, Place, Rect};
use crate::size::{Known, Of};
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
    solve_and_least(tree, area, None, scale, host, kept).0
}

/// [`solve`], and what [`least`] says of the same tree in a `width`, which is
/// read and measured once for both.
pub fn solve_and_least<'t, L>(
    tree: &'t Node<L>,
    area: Rect,
    width: Option<f32>,
    scale: f32,
    host: &mut impl Host<L>,
    kept: &mut Kept,
) -> (Layout<'t, L>, Option<Size>) {
    let mut s = Solver::new(tree, host, kept, scale);
    let layout = s.lay_out(area, scale);
    (layout, width.map(|width| s.least(width, scale)))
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
    let mut kept = kept.clone();
    let mut s = Solver::new(tree, host, &mut kept, scale);
    s.why = Some(vec![]);
    s.lay_out(area, scale);
    s.why.unwrap_or_default()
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
    Solver::new(tree, host, &mut kept.clone(), scale).least(width, scale)
}

pub(crate) struct Info<'t, L> {
    pub node: &'t Node<L>,
    pub kids: Range<usize>,
    pub epoch: u64,
    /// The choice it is.
    pub slot: Option<usize>,
    /// The bits of the choices under it, in `forms`.
    pub under: u128,
    /// Too many to remember its size by.
    pub crowded: bool,
    /// The last size worked out of it, in `known`, [of](Of) each sort.
    pub known: [Option<usize>; 7],
    pub measure: Option<Measure>,
    /// The room it holds.
    pub wide: Option<Wide>,
}

/// A choice, wherever in the tree it is found.
pub(crate) struct Slot {
    pub name: Id,
    pub epoch: u64,
    pub turn: Turn,
    /// Its forms, the best first.
    pub keys: Vec<&'static str>,
    /// The one it has.
    pub form: usize,
    /// The one that is the narrowest.
    pub narrowest: usize,
    /// The one on screen.
    pub last: Option<usize>,
    /// The tightest place it is in: what gives its content a height.
    pub scope: usize,
}

pub(crate) struct Solver<'a, 't, L, H> {
    pub host: &'a mut H,
    pub kept: &'a mut Kept,
    pub nodes: Vec<Info<'t, L>>,
    pub kids: Vec<usize>,
    /// The children read so far of each node that is not read to its end.
    reading: Vec<usize>,
    /// Those that can have clones further on, and the scope of each.
    shared: Vec<(usize, usize)>,
    /// Those read so far that hold room, in a debug build.
    held: Vec<usize>,
    pub slots: Vec<Slot>,
    /// The form of each choice, packed.
    pub forms: u128,
    pub known: Vec<Known>,
    pub pixel: f32,
    pub origin: (f32, f32),
    /// The width of a layout that has the height it takes, where others have
    /// what that leaves.
    pub endless: Option<Unit>,
    /// Nothing got less than it takes so far.
    pub sound: bool,
    pub out: Layout<'t, L>,
    /// What [`why`] says so far, where it is asked.
    pub why: Option<Vec<String>>,
}

impl<'a, 't, L, H: Host<L>> Solver<'a, 't, L, H> {
    fn new(tree: &'t Node<L>, host: &'a mut H, kept: &'a mut Kept, scale: f32) -> Self {
        kept.begin();
        let pixel = 1.0 / host.pixels_per_point();
        let mut s = Self {
            host,
            kept,
            nodes: Vec::new(),
            kids: Vec::new(),
            reading: Vec::new(),
            shared: Vec::new(),
            held: Vec::new(),
            slots: Vec::new(),
            forms: 0,
            known: Vec::new(),
            pixel,
            origin: (0.0, 0.0),
            endless: None,
            sound: false,
            out: Layout::default(),
            why: None,
        };
        s.read(tree, 0, 0);
        s.set_turns();
        s.narrowest(0, scale);
        s
    }

    fn lay_out(&mut self, area: Rect, scale: f32) -> Layout<'t, L> {
        let mut place = Place {
            x: 0,
            y: 0,
            w: has(area.w),
            h: has(area.h),
        };
        self.origin = (area.x, area.y);
        self.endless = (place.h == ENDLESS).then_some(place.w);
        self.decide(0, 0, place.w, place.h, scale);
        let of = if self.endless.is_some() {
            Of::Drawn
        } else {
            Of::Tight
        };
        let takes = self.size(0, place.w, scale, of);
        if self.endless.is_some() {
            place.h = takes.h;
        }
        self.out.found.size = Size {
            w: points(takes.w),
            h: points(takes.h),
        };
        self.place(0, place, scale);
        self.kept.end();
        std::mem::take(&mut self.out)
    }

    fn least(&mut self, width: f32, scale: f32) -> Size {
        self.narrowest(0, scale);
        let w = self.least_w(0, scale);
        let at = w.max(has(width));
        self.lowest(0, 0, at, scale);
        Size {
            w: points(w),
            h: points(self.size(0, at, scale, Of::Tight).h),
        }
    }

    // --- reading the tree ---

    fn read(&mut self, node: &'t Node<L>, epoch: u64, scope: usize) -> usize {
        let epoch = node.epoch.map_or(epoch, |e| crate::tree::id((epoch, e)).0);
        let at = self.nodes.len();
        if node.is_shared() {
            if let Some(before) = self.read_before(node, epoch, scope) {
                return before;
            }
            self.shared.push((at, scope));
        }
        self.nodes.push(Info {
            node,
            kids: 0..0,
            epoch,
            slot: None,
            under: 0,
            crowded: false,
            known: [None; 7],
            measure: None,
            wide: None,
        });
        // What scrolls or is given its text size by its place has one of its
        // own, so its choices are made there.
        let own = matches!(*node.kind, Kind::Scroll { .. } | Kind::Fill { .. });
        let scope = if own { at } else { scope };
        if let Kind::Leaf { leaf, .. } = &*node.kind {
            self.nodes[at].measure = Some(self.host.measure(leaf));
        }
        if let Kind::Choice { .. } = &*node.kind {
            self.read_choice(node, at, epoch, scope);
        }
        let sized = |i: usize| matches!(&*node.kind, Kind::Stack { items, .. } if items[i].track.want.is_some());
        let first = self.reading.len();
        node.kids(|kid| {
            let is_sized = sized(self.reading.len() - first);
            let scope = if is_sized { self.nodes.len() } else { scope };
            let kid = self.read(kid, epoch, scope);
            self.reading.push(kid);
            self.nodes[at].under |= self.nodes[kid].under;
            self.nodes[at].crowded |= self.nodes[kid].crowded;
        });
        let start = self.kids.len();
        self.kids.extend(self.reading.drain(first..));
        self.nodes[at].kids = start..self.kids.len();
        if let Kind::Leaf { room_for, .. } = &*node.kind
            && !room_for.is_empty()
        {
            let mut wide = Wide::default();
            room_for
                .iter()
                .for_each(|other| wide.widen(&self.host.measure(other).wide()));
            self.nodes[at].wide = Some(wide);
        }
        if let Some(name) = node.hold {
            debug_assert!(
                self.holds_alone(at),
                "held under a name that holds something else: {}",
                node.sketch()
            );
            if let Some(wide) = self.own_wide(at) {
                self.nodes[at].wide = Some(self.kept.widest(name, epoch, &wide));
            } else {
                debug_assert!(
                    matches!(
                        *node.kind,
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

    /// Whether the room held for the node `at` is its own. One text can have a
    /// name in several forms, and the width of its widest. Lines that break
    /// another way would be counted as high as the others.
    fn holds_alone(&mut self, at: usize) -> bool {
        let Info { node, epoch, .. } = self.nodes[at];
        let has_lines = self.own_wide(at).is_none();
        let before = self.held.iter().map(|other| &self.nodes[*other]);
        let alone = before
            .filter(|other| other.node.hold == node.hold)
            .all(|other| {
                let is_same = || other.node.is(node) || other.node.sketch() == node.sketch();
                other.epoch == epoch && (!has_lines || is_same())
            });
        self.held.push(at);
        alone
    }

    /// Where a clone of `node` was read, if it is the same thing here: its
    /// choices are of the place they are in.
    fn read_before(&self, node: &Node<L>, epoch: u64, scope: usize) -> Option<usize> {
        let same = |(at, of): &&(usize, usize)| {
            let info = &self.nodes[*at];
            let has_choices = info.under != 0 || info.crowded;
            info.node.is(node) && info.epoch == epoch && (*of == scope || !has_choices)
        };
        self.shared.iter().find(same).map(|(at, _)| *at)
    }

    fn read_choice(&mut self, node: &'t Node<L>, at: usize, epoch: u64, scope: usize) {
        let Kind::Choice {
            name,
            rank,
            no_line,
            forms,
        } = &*node.kind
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
                self.slots.iter().all(|s| s.scope != scope
                    || s.turn.no_line
                    || *no_line
                    || s.turn.rank != *rank),
                "two choices of rank {rank} in one place"
            );
            let place = &*self.nodes[scope].node.kind;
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
                turn: Turn {
                    no_line: *no_line,
                    rank: *rank,
                    within: 0,
                    own: *rank,
                },
                keys,
                form: 0,
                narrowest: 0,
                last,
                scope,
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

    /// The width of `n` at any text size, where it is a row of leaves.
    fn own_wide(&self, n: usize) -> Option<Wide> {
        match &*self.nodes[n].node.kind {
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
