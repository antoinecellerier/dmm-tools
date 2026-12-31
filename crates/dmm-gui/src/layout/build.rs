//! How a surface is written: the context its parts are made with, what a
//! control says, and lists of parts.
//!
//! ```ignore
//! row![
//!     cx.text(name).strong(),
//!     paused.then(|| cx.note("paused")),
//!     cx.button(said!(cx, "graph-reset-zoom")).does(Graph::reset_view),
//! ]
//! ```

use std::borrow::Cow;
use std::hash::Hash;
use std::marker::PhantomData;
use std::sync::Arc;

use dmm_layout::{Cell, Form, Item, Len, Size, pt};
use dmm_shared::l10n::{Arg, Localizer};
use eframe::egui::{Color32, TextStyle, Ui};

use super::piece::{
    Button, Draw, Link, Piece, Rule, SaidLine, Style, Text, link, rule, text, text_size,
};
use super::{Node, nothing};
use crate::app::{App, Sizing};
use crate::theme::ThemeColors;

/// What a surface is made with: the language, the theme and the sizes in
/// force. Its controls act on a `C`.
pub(crate) struct Cx<'a, C = App> {
    pub(crate) ui: &'a Ui,
    pub(crate) l10n: &'a Arc<Localizer>,
    pub(crate) tc: ThemeColors,
    acts_on: PhantomData<fn(&mut C)>,
}

impl<C> Clone for Cx<'_, C> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<C> Copy for Cx<'_, C> {}

impl<'a, C: 'static> Cx<'a, C> {
    pub(crate) fn new(ui: &'a Ui, l10n: &'a Arc<Localizer>, tc: ThemeColors) -> Self {
        Self {
            ui,
            l10n,
            tc,
            acts_on: PhantomData,
        }
    }

    pub(crate) fn text(&self, words: impl Into<String>) -> Text {
        text(words, text_size(self.ui, &TextStyle::Body))
    }

    /// The title of a dialog.
    pub(crate) fn heading(&self, words: impl Into<String>) -> Text {
        text(words, text_size(self.ui, &TextStyle::Heading))
    }

    pub(crate) fn small(&self, words: impl Into<String>) -> Text {
        self.text(words).style(self.small_style())
    }

    /// A few words beside something: small, in the weak colour.
    pub(crate) fn note(&self, words: impl Into<String>) -> Text {
        self.text(words).style(self.note_style())
    }

    pub(crate) fn weak(&self) -> Color32 {
        self.ui.visuals().weak_text_color()
    }

    pub(crate) fn small_style(&self) -> Style {
        Style {
            size: text_size(self.ui, &TextStyle::Small),
            color: None,
        }
    }

    pub(crate) fn note_style(&self) -> Style {
        Style {
            color: Some(self.weak()),
            ..self.small_style()
        }
    }

    /// A button that says `said` and [`does`](Button::does) something. Its id
    /// is the message's, unless it is [`named`](Button::named).
    pub(crate) fn button(&self, said: Said<'_>) -> Button<C> {
        debug_assert!(!said.label.is_empty(), "`{}` has no words", said.id);
        let hover = self.l10n.with_keys(said.hover, &said.keys);
        let button = Button::shown(said.id, self.on_button(said.label).hover(hover));
        match said.a11y {
            Some(name) => button.a11y_label(name),
            None => button,
        }
    }

    /// One that shows its frame only while it is `on`.
    pub(crate) fn chip(&self, said: Said<'_>, on: bool) -> Button<C> {
        self.button(said).chip(on)
    }

    /// A button with only a sign on it, as large as a finger needs.
    pub(crate) fn glyph(&self, said: Said<'_>) -> Button<C> {
        self.button(said)
            .min_size(Sizing::of(self.ui.ctx()).glyph())
    }

    pub(crate) fn link(&self, said: Said<'_>, url: impl Into<String>) -> Link {
        let face = self.text(said.label).hover(said.hover);
        let link = link(said.id, face, url);
        match said.a11y {
            Some(name) => link.a11y_label(name),
            None => link,
        }
    }

    /// Words as large as a button's.
    pub(crate) fn on_button(&self, words: impl Into<String>) -> Text {
        text(words, text_size(self.ui, &TextStyle::Button))
    }

    /// A line down between two groups, as high as a control.
    pub(crate) fn rule(&self) -> Rule {
        rule(self.control())
    }

    /// The height of a control.
    pub(crate) fn control(&self) -> f32 {
        Sizing::of(self.ui.ctx()).control
    }

    /// The gap between the parts of a row.
    pub(crate) fn gap(&self) -> Len {
        pt(self.ui.spacing().item_spacing.x)
    }

    /// The gap between lines.
    pub(crate) fn line_gap(&self) -> Len {
        pt(self.ui.spacing().item_spacing.y)
    }

    /// The words of a [`line`], which only a screen reader says: none are
    /// made up while nothing listens.
    pub(crate) fn heard(&self, words: impl FnOnce() -> String) -> String {
        if crate::a11y::screen_reader_on(self.ui.ctx()) {
            words()
        } else {
            String::new()
        }
    }

    /// A gap of `points`, or what a finger needs.
    pub(crate) fn finger_gap(&self, points: f32) -> f32 {
        Sizing::of(self.ui.ctx()).gap(points)
    }
}

/// What a control says: a message's text, its `.hover` and its `.a11y`, the
/// ones it has. [`said!`] looks them up.
pub(crate) struct Said<'a> {
    id: &'static str,
    label: Cow<'a, str>,
    hover: Cow<'a, str>,
    a11y: Option<Cow<'a, str>>,
    keys: String,
}

impl<'a> Said<'a> {
    pub(crate) fn look_up(
        l10n: &'a Localizer,
        ids: [&'static str; 3],
        args: &[(&str, Arg<'_>)],
    ) -> Self {
        let [label, hover, a11y] = ids.map(|id| l10n.message_if_any(id, args));
        Self {
            id: ids[0],
            label: label.unwrap_or_default(),
            hover: hover.unwrap_or_default(),
            a11y,
            keys: String::new(),
        }
    }

    /// Words that are no message's own: a meter's, or a sign.
    pub(crate) fn label(mut self, label: impl Into<Cow<'a, str>>) -> Self {
        self.label = label.into();
        self
    }

    /// Its label and its hover, for a control that isn't a button.
    pub(crate) fn into_words(self) -> (String, String) {
        (self.label.into_owned(), self.hover.into_owned())
    }

    #[cfg(test)]
    pub(crate) fn hover_text(&self, l10n: &Localizer) -> String {
        l10n.with_keys(self.hover.clone(), &self.keys).into_owned()
    }

    /// Another hover than the message's own.
    pub(crate) fn hover(mut self, hover: impl Into<Cow<'a, str>>) -> Self {
        self.hover = hover.into();
        self
    }

    /// The keys that do the same, after the hover.
    pub(crate) fn keys(mut self, keys: &str) -> Self {
        keys.clone_into(&mut self.keys);
        self
    }
}

/// What the control of message `id` says, as [`Said`]. The message check
/// (`dmm_shared::l10n::check`) reads the calls: the id is a literal.
macro_rules! said {
    ($cx:expr, $id:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::layout::Said::look_up(
            $cx.l10n,
            [$id, concat!($id, ".hover"), concat!($id, ".a11y")],
            &[$((stringify!($name), dmm_shared::l10n::Arg::from($value))),*],
        )
    };
}

/// One thing in a list, with what stands before it unless it starts a line.
pub(crate) struct Part<C = App> {
    lead: Option<Node<C>>,
    item: Item<Piece<C>>,
}

impl<C> Clone for Part<C> {
    fn clone(&self) -> Self {
        Self {
            lead: self.lead.clone(),
            item: self.item.clone(),
        }
    }
}

impl<C> From<Node<C>> for Part<C> {
    fn from(node: Node<C>) -> Self {
        Self {
            lead: None,
            item: node.into(),
        }
    }
}

/// What can stand in a list: a piece, a node, one that grows, one that is not
/// always there, or several.
#[diagnostic::on_unimplemented(message = "`{Self}` can't stand in a list of parts")]
pub(crate) trait Parts<C> {
    fn add(self, to: &mut Vec<Part<C>>);
}

impl<C> Parts<C> for Part<C> {
    fn add(self, to: &mut Vec<Self>) {
        to.push(self);
    }
}

impl<C> Parts<C> for Item<Piece<C>> {
    fn add(self, to: &mut Vec<Part<C>>) {
        to.push(Part {
            lead: None,
            item: self,
        });
    }
}

impl<C> Parts<C> for Node<C> {
    fn add(self, to: &mut Vec<Part<C>>) {
        Item::from(self).add(to);
    }
}

impl<C, P: Parts<C>> Parts<C> for Option<P> {
    fn add(self, to: &mut Vec<Part<C>>) {
        if let Some(part) = self {
            part.add(to);
        }
    }
}

impl<C, P: Parts<C>> Parts<C> for Vec<P> {
    fn add(self, to: &mut Vec<Part<C>>) {
        for part in self {
            part.add(to);
        }
    }
}

/// See [`forms!`].
pub(crate) trait Forms<L> {
    fn list(self) -> impl IntoIterator<Item = Form<L>>;
}

impl<L> Forms<L> for Form<L> {
    fn list(self) -> impl IntoIterator<Item = Self> {
        [self]
    }
}

impl<L> Forms<L> for Option<Form<L>> {
    fn list(self) -> impl IntoIterator<Item = Form<L>> {
        self
    }
}

impl<L> Forms<L> for Vec<Form<L>> {
    fn list(self) -> impl IntoIterator<Item = Form<L>> {
        self
    }
}

/// A row of a [`table`]: what a screen reader says of it, and its cells.
pub(crate) struct Line<C = App> {
    said: String,
    cells: Vec<Cell<Piece<C>>>,
}

pub(crate) fn line<C>(said: impl Into<String>, cells: Vec<Cell<Piece<C>>>) -> Line<C> {
    Line {
        said: said.into(),
        cells,
    }
}

/// `lines` whose cells stand on the same columns. Each is heard as one.
pub(crate) fn table<C: 'static>(name: impl Hash, lines: Vec<Line<C>>) -> Node<C> {
    let mut said: Vec<Piece<C>> = Vec::with_capacity(lines.len());
    let mut rows = Vec::with_capacity(lines.len());
    for (i, line) in lines.into_iter().enumerate() {
        said.push(std::rc::Rc::new(SaidLine::new((&name, i), line.said)));
        rows.push(line.cells);
    }
    dmm_layout::table(rows).rows_within(said)
}

/// What can stand in a row of a table: a cell, what is one by itself, one
/// that is not always there, or several.
#[diagnostic::on_unimplemented(message = "`{Self}` can't stand in a row of cells")]
pub(crate) trait Cells<C> {
    fn add(self, to: &mut Vec<Cell<Piece<C>>>);
}
impl<C> Cells<C> for Cell<Piece<C>> {
    fn add(self, to: &mut Vec<Self>) {
        to.push(self);
    }
}
impl<C> Cells<C> for Node<C> {
    fn add(self, to: &mut Vec<Cell<Piece<C>>>) {
        to.push(dmm_layout::cell(self));
    }
}
impl<C: 'static> Cells<C> for Text {
    fn add(self, to: &mut Vec<Cell<Piece<C>>>) {
        to.push(dmm_layout::cell(self));
    }
}
impl<C, T: Cells<C>> Cells<C> for Vec<T> {
    fn add(self, to: &mut Vec<Cell<Piece<C>>>) {
        for cell in self {
            cell.add(to);
        }
    }
}

pub(crate) fn row_of<C>(parts: Vec<Part<C>>) -> Node<C> {
    let mut items = Vec::new();
    for part in parts {
        // The first starts the line.
        let lead = part.lead.filter(|_| !items.is_empty());
        items.extend(lead.map(Item::from));
        items.push(part.item);
    }
    dmm_layout::row(items)
}

pub(crate) fn column_of<C>(parts: Vec<Part<C>>) -> Node<C> {
    // Each starts a line, so none has anything before it.
    dmm_layout::column(parts.into_iter().map(|part| part.item).collect())
}

pub(crate) fn wrap_of<C>(parts: Vec<Part<C>>) -> Node<C> {
    let both = |part: Part<C>| (part.lead, part.item.into_node());
    dmm_layout::wrap_led(parts.into_iter().map(both).collect())
}

macro_rules! parts {
    ($($part:expr),* $(,)?) => {{
        #[allow(unused_mut, reason = "an empty list")]
        let mut all = Vec::new();
        $($crate::layout::Parts::add($part, &mut all);)*
        all
    }};
}
/// The forms of a [`choice`](super::choice), best first: each a form, one
/// that is not always there, or several.
macro_rules! forms {
    ($($form:expr),* $(,)?) => {{
        let mut all = Vec::new();
        $(all.extend($crate::layout::Forms::list($form));)*
        all
    }};
}
/// The cells of a [`line`], each in the next column.
macro_rules! cells {
    ($($cell:expr),* $(,)?) => {{
        let mut all = Vec::new();
        $($crate::layout::Cells::add($cell, &mut all);)*
        all
    }};
}
/// Beside each other: [`parts!`] in a `row`.
macro_rules! row {
    ($($part:expr),* $(,)?) => { $crate::layout::row_of($crate::layout::parts![$($part),*]) };
}
/// Under each other.
macro_rules! column {
    ($($part:expr),* $(,)?) => { $crate::layout::column_of($crate::layout::parts![$($part),*]) };
}
/// On as many lines as they take.
macro_rules! wrap {
    ($($part:expr),* $(,)?) => { $crate::layout::wrap_of($crate::layout::parts![$($part),*]) };
}
pub(crate) use {cells, column, forms, parts, row, said, wrap};

/// What is said of a node, said of anything that becomes one.
pub(crate) trait AsNode<C: 'static = App>: Into<Node<C>> + Sized {
    /// Keeps the room it has once needed: see [`Node::hold`].
    fn hold(self, name: impl Hash) -> Node<C> {
        self.into().hold(name)
    }

    /// Never smaller than `other` would be.
    fn with_room_for<P: Draw<C> + 'static>(self, other: P) -> Node<C> {
        self.into().room_for(std::rc::Rc::new(other))
    }

    /// The cell of a table it is, to say where that stands.
    fn cell(self) -> Cell<Piece<C>> {
        dmm_layout::cell(self)
    }

    /// Drawn inside `around`: a landmark, a panel, what a screen reader says
    /// of it.
    fn inside<P: Draw<C> + 'static>(self, around: P) -> Node<C> {
        self.into()
            .within(std::rc::Rc::new(around), Size::default())
    }

    /// With `lead` before it, unless it starts a line.
    fn led_by(self, lead: impl Into<Node<C>>) -> Part<C> {
        Part {
            lead: Some(lead.into()),
            item: self.into().into(),
        }
    }
}
impl<C: 'static, P: Into<Node<C>>> AsNode<C> for P {}

/// The room the others leave: what follows it stands at the end.
pub(crate) fn filler<C>() -> Item<Piece<C>> {
    nothing().grow(1.0)
}
