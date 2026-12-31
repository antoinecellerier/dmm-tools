//! The sizes of the texts of a reading and the gaps between them, each a part
//! of the value's size with the least it goes down to.

use crate::layout::{Len, Node, em, fit_width, pt};

/// No text is smaller, in points.
pub(super) const LEGIBLE: f32 = 11.0;

/// The value and its unit.
pub(super) const VALUE: Len = em(1.0, LEGIBLE);
/// The words that go with it: the mode, the range and the badges, the
/// sub-values, what is wrong.
pub(super) const WORDS: Len = em(WORDS_PART, LEGIBLE);
const WORDS_PART: f32 = 0.4;
/// What stands under the reading: the buttons, the specifications, the
/// statistics. And what is less than the [`WORDS`] among them.
pub(crate) const UNDER_READING: Len = em(1.0 / 3.0, LEGIBLE);
/// What to do about there being no reading.
pub(super) const HINT: Len = em(0.6 * WORDS_PART, LEGIBLE);

/// The value's size under which the [`WORDS`] shrink no more.
pub(super) const WORDS_SHRINK_TO: f32 = LEGIBLE / WORDS_PART;

/// Between two things that belong together, and between two that don't.
pub(super) const GAP: Len = em(0.12, 2.0);
pub(super) const WIDE_GAP: Len = em(0.2, 4.0);
/// Between a value and its unit, and between two rows of sub-values, in points.
pub(super) const CLOSE: f32 = 2.0;

/// `node` in smaller text where it is too wide, down to that of a value `least`
/// large.
pub(super) fn shrinks(least: f32, node: impl Into<Node>) -> Node {
    fit_width(pt(least), em(1.0, 0.0), node)
}
