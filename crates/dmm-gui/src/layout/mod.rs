//! dmm-gui's side of the layout engine (`docs/layout-design.md`): what a leaf
//! is here, and how a solved layout is drawn with egui.
//!
//! A panel returns a [`Node`]: a tree of [`Piece`]s put together with the
//! engine's own functions, which this module passes on. [`show`] solves it
//! for a place in the window and draws it.

mod build;
mod draw;
mod piece;

/// What gives way last comes first: one scale for the window. A `free` choice
/// comes after them all, whatever its rank.
#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Rank {
    ModeLine,
    ReadingLine,
    SubValues,
    Reading,
    Statistics,
    Specifications,
}

impl From<Rank> for u8 {
    fn from(rank: Rank) -> Self {
        rank as Self
    }
}

pub(crate) use build::{
    AsNode, Cx, Forms, Part, Parts, Said, column, column_of, filler, forms, parts, row, row_of,
    said, wrap, wrap_of,
};
pub(crate) use dmm_layout::{
    Align, Id, Item, Kept, Len, Measure, Size, choice, column, em, fill, fit_width, flow, follow,
    form, id, leaf, nothing, page, pt, row, scroll, sized_text, wrap,
};
#[cfg(test)]
pub(crate) use draw::{Scrolled, scrolled, show_plain};
pub(crate) use draw::{height_across, least, show, show_across, show_kept};
pub(crate) use piece::{
    Button, Content, Custom, Draw, FOLDS_AT, LINE_ACROSS, Link, Piece, Slot, Style, Text, button,
    custom, landmark, line_across, link, measure_text, panel, piece, rule, space, text, text_size,
};

/// A part of the window: what it is made of, and the ways it can be shown.
pub(crate) type Node<C = crate::app::App> = dmm_layout::Node<Piece<C>>;

#[cfg(test)]
mod tests;
