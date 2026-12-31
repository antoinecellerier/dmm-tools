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
    held: HashMap<Id, Held>,
    forms: HashMap<Id, OnScreen>,
    /// The width of each place with choices, by the first of them, which goes
    /// down with it at once and up a little later. And when it was seen.
    narrow: HashMap<Id, (Unit, u64)>,
}

#[derive(Debug, Clone, Default)]
struct Held {
    epoch: u64,
    /// The frame that began in.
    since: u64,
    seen: u64,
    wide: Wide,
    high: Unit,
    /// How many a wrap was last drawn on.
    lines: usize,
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

    pub(crate) fn begin(&mut self) {
        self.now += 1;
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
                since: self.now,
                ..Held::default()
            };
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
    /// `h`, or the most `name` has been high in the same width, text size and
    /// forms. What it was in others says nothing of it, nor what it was before
    /// another epoch, which may not have asked about them.
    pub(crate) fn highest(&mut self, name: Id, epoch: u64, at: (Unit, f32, u128), h: Unit) -> Unit {
        let (width, s, forms) = at;
        let since = self.held(name, epoch).since;
        let held = self.held(id((name, since, width, s.to_bits(), forms)), epoch);
        held.high = held.high.max(h);
        held.high
    }
    /// How many lines the wrap `name` was last drawn on.
    pub(crate) fn lines(&mut self, name: Id, epoch: u64) -> &mut usize {
        &mut self.held(name, epoch).lines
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
