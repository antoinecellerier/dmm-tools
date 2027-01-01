//! dmm-gui's side of the layout engine (`docs/layout-design.md`): what a leaf
//! is here, and how a solved layout is drawn with egui.
//!
//! A panel returns a [`Node`]: a tree of [`Piece`]s put together with the
//! engine's own functions, which this module passes on. [`show`] solves it
//! for a place in the window and draws it.

mod build;
mod draw;
mod piece;
#[cfg(test)]
mod seen;

/// What gives way last comes first: one scale for the window. A choice that
/// adds no line comes after them all, whatever its rank.
#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Rank {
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
    AsNode, Cells, Cx, Forms, Line, Part, Parts, Said, cells, column, column_of, filler, forms,
    line, parts, row, row_of, said, table, wrap, wrap_of,
};
pub(crate) use dmm_layout::{
    Align, Cell, Id, Len, Measure, Size, by_width, choice, column, em, fill, fit_width, flow, form,
    id, leaf, nothing, page, pt, row, scroll, sized_text, wrap,
};
#[cfg(test)]
pub(crate) use draw::{Room, room, set_room};
pub(crate) use draw::{
    area_left, height_across, least, place_of, room_is_for, show, show_across, show_and_least,
    size_of,
};
pub(crate) use piece::{
    Button, Content, Custom, Draw, FOLDS_AT, LINE_ACROSS, Link, Piece, SaidLine, Slot, Style, Text,
    button, custom, landmark, line_across, link, measure_text, panel, piece, rule, space, text,
    text_size,
};
#[cfg(test)]
pub(crate) use seen::{Scrolled, found, look_into, look_no_more, scrolled, show_plain};

/// A part of the window: what it is made of, and the ways it can be shown.
pub(crate) type Node<C = crate::app::App> = dmm_layout::Node<Piece<C>>;

#[cfg(test)]
mod tests;
