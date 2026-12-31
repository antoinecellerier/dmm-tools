//! What is remembered from one frame to the next.

use std::collections::HashMap;

use crate::measure::{Unit, Wide};
use crate::tree::{Id, id};

/// How many frames something unseen is remembered for.
const REMEMBERED: u64 = 600;

/// What layouts keep: the forms on screen and the room held. One for a
/// window.
#[derive(Debug, Default, Clone)]
pub struct Kept {
    now: u64,
    size: (f32, f32),
    /// Changes with the window's size, which lets go of the lines held. What a
    /// width is held for needs it in any window.
    resized: u64,
    held: HashMap<Id, Held>,
    forms: HashMap<Id, OnScreen>,
    /// The width of each place with choices, by the first of them, which goes
    /// down with it at once and up a little later. And when it was seen.
    narrow: HashMap<Id, (Unit, u64)>,
}

#[derive(Debug, Clone, Default)]
struct Held {
    epoch: u64,
    /// Which size of the window `lines` is for.
    resized: u64,
    seen: u64,
    wide: Wide,
    /// Of a column.
    high: Unit,
    lines: Lines,
}

/// The lines something was drawn on. They count for the same forms in the
/// same width or less, at that text size or larger: there, what was drawn
/// takes as many again, so holding them changes nothing for it.
#[derive(Debug, Clone, Copy, Default)]
struct Lines {
    of: HeldLines,
    forms: u128,
    width: Unit,
}

/// How many lines, and how high.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HeldLines {
    pub count: usize,
    /// The highest of them.
    pub high: Unit,
    /// All of them, without what is between them.
    pub all: Unit,
    /// The size of their text.
    pub scale: f32,
}

/// The form something was last drawn in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OnScreen {
    pub key: &'static str,
    pub scale: f32,
    /// Which epoch it was drawn in.
    epoch: u64,
    seen: u64,
}

impl Kept {
    /// The room held, without the forms.
    pub(crate) fn room(&self) -> Self {
        Self {
            forms: HashMap::new(),
            ..self.clone()
        }
    }

    pub(crate) fn begin(&mut self, w: f32, h: f32) {
        self.now += 1;
        if (self.size.0 - w).abs() > 0.5 || (self.size.1 - h).abs() > 0.5 {
            self.size = (w, h);
            self.resized += 1;
        }
    }
    pub(crate) fn end(&mut self) {
        let now = self.now;
        self.held.retain(|_, h| now - h.seen < REMEMBERED);
        self.forms.retain(|_, f| now - f.seen < REMEMBERED);
        self.narrow.retain(|_, (_, seen)| now - *seen < REMEMBERED);
    }

    fn held(&mut self, name: Id, epoch: u64) -> &mut Held {
        let held = self.held.entry(name).or_default();
        if held.epoch != epoch {
            *held = Held {
                epoch,
                ..Held::default()
            };
        }
        if held.resized != self.resized {
            held.resized = self.resized;
            held.lines = Lines::default();
        }
        held.seen = self.now;
        held
    }
    /// `wide`, or the most of it so far. The same text in another size, as
    /// another form may have it, needs other room: a row goes by its first.
    pub(crate) fn widest(&mut self, name: Id, epoch: u64, wide: &Wide) -> Wide {
        let text = wide.by.first().map(|(len, _)| *len);
        let of = text.map(|len| (len.em.to_bits(), len.least.to_bits()));
        let held = self.held(id((name, of)), epoch);
        held.wide.widen(wide);
        held.wide.clone()
    }
    /// The most `h` has been of the column `name`, `width` wide in text of the
    /// size `s`.
    pub(crate) fn highest(&mut self, name: Id, epoch: u64, width: Unit, s: f32, h: Unit) -> Unit {
        let held = self.held(id((name, width, s.to_bits())), epoch);
        held.high = held.high.max(h);
        held.high
    }
    pub(crate) fn lines(
        &mut self,
        name: Id,
        epoch: u64,
        forms: u128,
        width: Unit,
        scale: f32,
    ) -> HeldLines {
        let held = self.held(name, epoch).lines;
        if held.forms == forms && width <= held.width && held.of.scale <= scale {
            let mut of = held.of;
            if width < held.width {
                // Where a line breaks, what stood before the rest of it goes,
                // which can have been the highest of it.
                of.all = 0;
            }
            of
        } else {
            HeldLines::default()
        }
    }
    pub(crate) fn keep_lines(
        &mut self,
        name: Id,
        epoch: u64,
        forms: u128,
        width: Unit,
        lines: HeldLines,
    ) {
        let held = self.lines(name, epoch, forms, width, lines.scale);
        self.held(name, epoch).lines = Lines {
            of: HeldLines {
                count: held.count.max(lines.count),
                high: held.high.max(lines.high),
                all: held.all.max(lines.all),
                scale: lines.scale,
            },
            forms,
            width,
        };
    }

    /// The width a place that is `w` wide counts as having for another form: up
    /// to `lag` less, where it has just widened.
    pub(crate) fn narrow(&mut self, name: Id, w: Unit, lag: Unit) -> Unit {
        let (narrow, seen) = self.narrow.entry(name).or_insert((w, 0));
        *narrow = (*narrow).clamp((w - lag).max(0), w);
        *seen = self.now;
        *narrow
    }

    /// The form of `name` on screen, if it is of this epoch: after another
    /// mode or meter it is chosen as if it were the first.
    pub(crate) fn on_screen(&self, name: Id, epoch: u64) -> Option<OnScreen> {
        self.forms.get(&name).filter(|f| f.epoch == epoch).copied()
    }
    pub(crate) fn show(&mut self, name: Id, epoch: u64, key: &'static str, scale: f32) {
        self.forms.insert(
            name,
            OnScreen {
                key,
                scale,
                epoch,
                seen: self.now,
            },
        );
    }
}
