//! How much things take.

use crate::tree::Len;

/// Lengths are whole numbers inside, 64 to a point: a place that was found to
/// fit is then exactly as large when it is given out, with nothing to allow
/// for rounding. A length is rounded once, as it comes in.
pub(crate) type Unit = i32;
const PER_POINT: f32 = 64.0;
/// Wider than any window, and small enough to add up.
pub(crate) const ENDLESS: Unit = Unit::MAX / 64;

/// What something needs, in points: never less.
pub(crate) fn needs(points: f32) -> Unit {
    // A text measured twice in floats differs in the last digits.
    ((points * PER_POINT - 0.01).ceil() as Unit).clamp(0, ENDLESS)
}
/// What there is, in points: never more.
pub(crate) fn has(points: f32) -> Unit {
    ((points * PER_POINT + 0.01).floor() as Unit).clamp(0, ENDLESS)
}
pub(crate) fn points(units: Unit) -> f32 {
    units as f32 / PER_POINT
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

/// What a leaf takes at any text size: asked once a frame, however many sizes
/// and forms are tried.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Its text's size.
    pub text: Len,
    /// Width, line height and the way down to the baseline, for each
    /// point of the text's size.
    pub width: f32,
    pub line: f32,
    pub ascent: f32,
    /// What is round the text, in all.
    pub pad: Size,
    /// It is at least so high, its text in the middle.
    pub high: f32,
    /// The narrowest it can be cut to.
    pub least: Option<f32>,
    /// It folds into the width it has: [`Host::folded`] says how high it is.
    pub folds: bool,
}

impl Measure {
    /// Something of one size, whatever the text's.
    pub fn fixed(w: f32, h: f32) -> Self {
        Self {
            text: Len {
                em: 0.0,
                least: 0.0,
            },
            width: 0.0,
            line: 0.0,
            ascent: 0.0,
            pad: Size { w, h },
            high: 0.0,
            least: None,
            folds: false,
        }
    }
    pub(crate) fn wide(&self) -> Wide {
        Wide {
            fixed: self.pad.w,
            by: vec![(self.text, self.width)],
            parts: 1,
        }
    }
}

/// Measures the leaves.
pub trait Host<L> {
    fn measure(&mut self, leaf: &L) -> Measure;
    /// The height, in all, of a leaf that folds into `width` with its text at
    /// `text`.
    fn folded(&mut self, leaf: &L, text: f32, width: f32) -> f32;
    /// How many pixels a point has: lines of text are whole pixels high.
    fn pixels_per_point(&self) -> f32 {
        1.0
    }
}

/// A width at any text size.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Wide {
    pub fixed: f32,
    /// What follows each length.
    pub by: Vec<(Len, f32)>,
    /// How many things it is the width of, each a whole number.
    pub parts: Unit,
}

impl Wide {
    /// Never less than its parts, each rounded up.
    pub fn at(&self, scale: f32) -> Unit {
        let each = self.by.iter().map(|(len, per)| len.at(scale) * per);
        needs(each.sum::<f32>() + self.fixed) + (self.parts - 1).max(0)
    }
    pub fn add(&mut self, len: Len, per: f32) {
        match self.by.iter_mut().find(|(l, _)| *l == len) {
            Some((_, p)) => *p += per,
            None => self.by.push((len, per)),
        }
    }
    pub fn plus(&mut self, o: &Self) {
        self.fixed += o.fixed;
        self.parts += o.parts;
        o.by.iter().for_each(|(len, per)| self.add(*len, *per));
    }
    /// At least `o`, at every text size.
    pub fn widen(&mut self, o: &Self) {
        self.fixed = self.fixed.max(o.fixed);
        self.parts = self.parts.max(o.parts);
        for (len, per) in &o.by {
            match self.by.iter_mut().find(|(l, _)| l == len) {
                Some((_, p)) => *p = p.max(*per),
                None => self.by.push((*len, *per)),
            }
        }
    }
}
