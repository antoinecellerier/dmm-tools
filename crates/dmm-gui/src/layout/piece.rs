//! The leaves of a layout: what is drawn, and how much room it takes.

use std::rc::Rc;
use std::sync::Arc;

use dmm_layout::{Id, Len, Measure, Size, id, leaf, pt};
use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Ui};

use super::Node;
use crate::a11y::{ResponseA11yExt, hide_from_screen_readers, set_role, speak_line};
use crate::app::{App, Sizing};

/// A leaf. It owns all it shows: a tree is built from the app, and drawn with
/// the app free to change. `C` is what it acts on, where that is a part of
/// the app that lays itself out.
pub(crate) type Piece<C = App> = Rc<dyn Draw<C>>;

/// Where a piece is drawn: a ui of its own over just that place.
pub(crate) struct Slot<'u> {
    pub(crate) ui: &'u mut Ui,
    pub(crate) rect: egui::Rect,
    /// The text size in force, which an [`em`](super::em) is a part of.
    pub(crate) scale: f32,
    /// It is in something that [says it all](Draw::says_it_all).
    pub(crate) silent: bool,
}

/// Something that knows its size and can draw itself.
///
/// The two have to agree: what is drawn is no larger than what was measured.
/// One that others stand [`within`](dmm_layout::Node::within) is drawn first,
/// over the whole of its place, and they go in the same ui.
pub(crate) trait Draw<C = App> {
    /// Its name, for what keeps a focus, a scroll offset or an animation: it
    /// stays the same whatever is drawn around it.
    fn id(&self) -> Option<Id> {
        None
    }
    fn measure(&self, ui: &Ui) -> Measure;
    /// How high it is folded into `width`, for one that [`Measure::folds`].
    fn folded(&self, _ui: &Ui, _text: f32, _width: f32) -> f32 {
        0.0
    }
    fn draw(&self, app: &mut C, at: Slot<'_>);
    /// A screen reader hears what stands in it as one, from it: the texts in
    /// it say nothing themselves, and the controls still do.
    fn says_it_all(&self) -> bool {
        false
    }
    /// Scroll `content`, `height` high in all, in the slot: for one given to
    /// [`scrolled_by`](dmm_layout::Node::scrolled_by), with a bar, keys or
    /// offsets of its own.
    fn scroll(&self, app: &mut C, at: Slot<'_>, height: f32, content: &mut Content<'_, C>) {
        let _ = height;
        scroll_area().show(at.ui, |ui| content(app, ui));
    }
}

/// Draws what scrolls, all of it, from the top of the ui it is given.
pub(crate) type Content<'c, C = App> = dyn FnMut(&mut C, &mut Ui) + 'c;

/// The scroll area a scrolling part is drawn in: the whole of its ui, however
/// low that is.
pub(crate) fn scroll_area() -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        // egui's own least would draw over what is under a low one.
        .min_scrolled_height(0.0)
}

/// The size text is measured at that is drawn at any: large enough that the
/// rounding of its width stays under what can be seen when scaled up.
const REFERENCE: f32 = 32.0;
/// What that rounding can still add at the largest reading there is.
const ROUNDING: f32 = 0.125;

/// The width of `text`, its line and the way down to its baseline, at text
/// size 1 where it scales and in points where it doesn't.
pub(crate) fn measure_text(ui: &Ui, text: &str, size: Len, family: &FontFamily) -> Measure {
    let fixed = size.em == 0.0;
    let at = if fixed { size.least } else { REFERENCE };
    // Digits are as wide as each other, whatever is beside them: with zeros
    // for all of them a value is shaped once, and not each time it changes.
    let text = text.replace(|c: char| c.is_ascii_digit(), "0");
    let font = FontId::new(at, family.clone());
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text, font.clone(), Color32::PLACEHOLDER));
    let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
    let (line, ascent) = match glyph {
        Some(glyph) => (glyph.line_height, glyph.font_ascent),
        None => {
            let line = ui.fonts_mut(|f| f.row_height(&font));
            (line, line)
        }
    };
    Measure {
        text: size,
        width: galley.size().x / at,
        line: line / at,
        ascent: ascent / at,
        pad: Size {
            w: if fixed { 0.0 } else { ROUNDING },
            h: 0.0,
        },
        high: 0.0,
        least: None,
        folds: false,
    }
}

/// The narrowest a line of text folds to.
pub(crate) const FOLDS_AT: f32 = 60.0;

/// A text on one line, or folded into the width it has.
#[derive(Clone)]
pub(crate) struct Text {
    text: String,
    size: Len,
    family: FontFamily,
    color: Option<Color32>,
    strong: bool,
    hover: String,
    cut: Option<f32>,
    folds: bool,
    silent: bool,
    unseen: bool,
    at_end: bool,
}

/// How large a text is and in what colour, its own where there is none.
#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub(crate) size: Len,
    pub(crate) color: Option<Color32>,
}

/// A text at `size`.
pub(crate) fn text(text: impl Into<String>, size: Len) -> Text {
    Text {
        text: text.into(),
        size,
        family: FontFamily::Proportional,
        color: None,
        strong: false,
        hover: String::new(),
        cut: None,
        folds: false,
        silent: false,
        unseen: false,
        at_end: false,
    }
}

impl Text {
    /// A screen reader passes over it: something else says it.
    pub(crate) fn silent(mut self) -> Self {
        self.silent = true;
        self
    }
    /// It takes its room and is not drawn.
    pub(crate) fn unseen(mut self) -> Self {
        self.unseen = true;
        self
    }
    /// It stands at the end of the room it has.
    pub(crate) fn at_end(mut self) -> Self {
        self.at_end = true;
        self
    }
    /// In digits of one width.
    pub(crate) fn mono(mut self) -> Self {
        self.family = FontFamily::Monospace;
        self
    }
    pub(crate) fn style(mut self, style: Style) -> Self {
        (self.size, self.color) = (style.size, style.color);
        self
    }

    pub(crate) fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }
    pub(crate) fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
    pub(crate) fn hover(mut self, hover: impl Into<String>) -> Self {
        self.hover = hover.into();
        self
    }
    /// It can be cut down to `least`, and ends in an ellipsis then.
    pub(crate) fn cut(mut self, least: f32) -> Self {
        self.cut = Some(least);
        self
    }
    /// It takes as many lines as it needs, down to [`FOLDS_AT`].
    pub(crate) fn folds(mut self) -> Self {
        self.cut = Some(FOLDS_AT);
        self.folds = true;
        self
    }
    fn rich(&self, size: f32) -> RichText {
        let mut rich = RichText::new(&self.text).font(FontId::new(size, self.family.clone()));
        if let Some(color) = self.color {
            rich = rich.color(color);
        }
        if self.strong { rich.strong() } else { rich }
    }
}

impl<C> Draw<C> for Text {
    fn measure(&self, ui: &Ui) -> Measure {
        Measure {
            least: self.cut,
            folds: self.folds,
            ..measure_text(ui, &self.text, self.size, &self.family)
        }
    }
    fn folded(&self, ui: &Ui, text: f32, width: f32) -> f32 {
        let font = FontId::new(text, self.family.clone());
        ui.fonts_mut(|f| f.layout(self.text.clone(), font, Color32::PLACEHOLDER, width))
            .size()
            .y
    }
    fn draw(&self, _app: &mut C, at: Slot<'_>) {
        if self.text.is_empty() || self.unseen {
            return;
        }
        let label = egui::Label::new(self.rich(self.size.at(at.scale)));
        let label = match (self.folds, self.cut) {
            (true, _) => label.wrap(),
            (_, Some(_)) => label.truncate(),
            _ => label.extend(),
        };
        let response = if self.at_end {
            let place = egui::UiBuilder::new()
                .max_rect(at.rect)
                .layout(egui::Layout::top_down(egui::Align::Max));
            at.ui.scope_builder(place, |ui| ui.add(label)).inner
        } else {
            at.ui.add(label)
        };
        if self.silent || at.silent {
            hide_from_screen_readers(at.ui, response.id);
        }
        if !self.hover.is_empty() {
            response.on_hover_text(&self.hover);
        }
    }
}

/// The size of the text `style` stands for.
pub(crate) fn text_size(ui: &Ui, style: &egui::TextStyle) -> Len {
    pt(style.resolve(ui.style()).size)
}

/// A link to a page.
pub(crate) struct Link {
    id: Id,
    face: Text,
    url: String,
    name: Option<String>,
}

/// A link to `url`. `name` is its own, not one shown.
pub(crate) fn link(name: impl std::hash::Hash, face: Text, url: impl Into<String>) -> Link {
    Link {
        id: id(name),
        face,
        url: url.into(),
        name: None,
    }
}

impl Link {
    pub(crate) fn style(mut self, style: Style) -> Self {
        self.face = self.face.style(style);
        self
    }
    /// See [`Text::folds`].
    pub(crate) fn folds(mut self) -> Self {
        self.face = self.face.folds();
        self
    }

    pub(crate) fn a11y_label(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

impl<C> Draw<C> for Link {
    fn id(&self) -> Option<Id> {
        Some(self.id)
    }
    fn measure(&self, ui: &Ui) -> Measure {
        Draw::<C>::measure(&self.face, ui)
    }
    fn folded(&self, ui: &Ui, text: f32, width: f32) -> f32 {
        Draw::<C>::folded(&self.face, ui, text, width)
    }
    fn draw(&self, _app: &mut C, at: Slot<'_>) {
        let face = self.face.rich(self.face.size.at(at.scale));
        let mut response = at.ui.hyperlink_to(face, &self.url);
        if !self.face.hover.is_empty() {
            response = response.on_hover_text(&self.face.hover);
        }
        if let Some(name) = &self.name {
            response.a11y_label(name);
        }
    }
}

/// A line between two things beside each other, `high` in all.
pub(crate) struct Rule {
    high: f32,
    /// As high as a text of this size, where that is over `high`.
    beside: Option<Len>,
}

pub(crate) fn rule(high: f32) -> Rule {
    Rule { high, beside: None }
}

impl Rule {
    /// As high as a text at `size`, which it stands beside.
    pub(crate) fn beside(mut self, size: Len) -> Self {
        self.beside = Some(size);
        self
    }
}

impl<C> Draw<C> for Rule {
    fn measure(&self, ui: &Ui) -> Measure {
        let fixed = Measure::fixed(LINE_ACROSS, self.high);
        match self.beside {
            Some(size) => Measure {
                pad: Size {
                    w: LINE_ACROSS,
                    h: 0.0,
                },
                high: self.high,
                width: 0.0,
                ..measure_text(ui, "0", size, &FontFamily::Monospace)
            },
            None => fixed,
        }
    }
    fn draw(&self, _app: &mut C, at: Slot<'_>) {
        let line = egui::Separator::default().vertical().spacing(LINE_ACROSS);
        at.ui.add_sized(at.rect.size(), line);
    }
}

/// How thick a line between two things is, with the room around it that egui's
/// own separator has.
pub(crate) const LINE_ACROSS: f32 = 6.0;

/// A line between two things under each other.
pub(crate) struct LineAcross;

pub(crate) fn line_across() -> LineAcross {
    LineAcross
}

impl<C> Draw<C> for LineAcross {
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, LINE_ACROSS)
    }
    fn draw(&self, _app: &mut C, at: Slot<'_>) {
        let line = egui::Separator::default().horizontal().spacing(LINE_ACROSS);
        at.ui.add_sized(at.rect.size(), line);
    }
}

/// Room with nothing in it.
pub(crate) struct Space(egui::Vec2);

pub(crate) fn space(w: f32, h: f32) -> Space {
    Space(egui::vec2(w, h))
}

impl<C> Draw<C> for Space {
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(self.0.x, self.0.y)
    }
    fn draw(&self, _app: &mut C, _at: Slot<'_>) {}
}

/// What is done with a button's response.
type Act<C> = Box<dyn Fn(&mut C, &egui::Response)>;

/// A button with a word or a sign on it.
pub(crate) struct Button<C = App> {
    id: Id,
    face: Text,
    /// What is drawn before the words, and how large it is.
    picture: Option<(egui::Vec2, Picture)>,
    /// Whether it is on, for one that has such a state.
    selected: Option<bool>,
    enabled: bool,
    /// What it is called when the word on it doesn't say.
    name: Option<String>,
    corners: Option<egui::CornerRadius>,
    /// Nothing yet, for one just made: only a disabled one may be shown so.
    act: Option<Act<C>>,
    each_frame: Option<Act<C>>,
    least: egui::Vec2,
    quiet: bool,
    bare: bool,
    small: bool,
    filled: bool,
    open: Option<bool>,
    reach: Option<egui::Vec2>,
}

/// A button that does `act`. `name` is its own, not one shown.
pub(crate) fn button(
    name: impl std::hash::Hash,
    face: Text,
    act: impl Fn(&mut App, &egui::Response) + 'static,
) -> Button {
    Button::new(name, face, act)
}

impl<C> Button<C> {
    pub(crate) fn new(
        name: impl std::hash::Hash,
        face: Text,
        act: impl Fn(&mut C, &egui::Response) + 'static,
    ) -> Self {
        Self::shown(name, face).does_with(act)
    }

    /// One that does nothing yet ([`does`](Self::does)).
    pub(super) fn shown(name: impl std::hash::Hash, face: Text) -> Self {
        Self {
            id: id(name),
            face,
            picture: None,
            selected: None,
            enabled: true,
            name: None,
            corners: None,
            act: None,
            each_frame: None,
            least: egui::Vec2::ZERO,
            quiet: false,
            bare: false,
            small: false,
            filled: false,
            open: None,
            reach: None,
        }
    }
    /// Something `size` large before its words, which `paint` draws.
    pub(crate) fn picture(
        mut self,
        size: egui::Vec2,
        paint: impl Fn(&Ui, egui::Rect) + Send + Sync + 'static,
    ) -> Self {
        self.picture = Some((size, Arc::new(paint)));
        self
    }

    /// What a click does.
    pub(crate) fn does(self, act: impl Fn(&mut C) + 'static) -> Self {
        self.does_with(move |on, _| act(on))
    }

    /// What a click does, with the button's response.
    pub(crate) fn does_with(mut self, act: impl Fn(&mut C, &egui::Response) + 'static) -> Self {
        self.act = Some(Box::new(act));
        self
    }

    /// Another id than its message's: one button that says one thing or
    /// another ([`said!`](super::said) of two messages) keeps the focus, and
    /// two that say the same are two.
    pub(crate) fn named(mut self, name: impl std::hash::Hash) -> Self {
        self.id = id(name);
        self
    }

    pub(crate) fn style(mut self, style: Style) -> Self {
        self.face = self.face.style(style);
        self
    }
    /// See [`Text::folds`].
    pub(crate) fn folds(mut self) -> Self {
        self.face = self.face.folds();
        self
    }

    /// It switches something, which is `on` or off: a screen reader says so.
    pub(crate) fn selected(mut self, on: bool) -> Self {
        self.selected = Some(on);
        self
    }
    /// Framed only while it is on, as one of several beside each other.
    pub(crate) fn chip(mut self, on: bool) -> Self {
        self.bare = !on;
        self.selected(on)
    }
    pub(crate) fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub(crate) fn a11y_label(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    /// What is done with it every frame it is drawn: what opens from it, say.
    pub(crate) fn each_frame(mut self, act: impl Fn(&mut C, &egui::Response) + 'static) -> Self {
        self.each_frame = Some(Box::new(act));
        self
    }
    pub(crate) fn hover(mut self, hover: impl Into<String>) -> Self {
        self.face = self.face.hover(hover);
        self
    }
    /// It shows or hides something, which is `open` or not: a screen reader
    /// says so.
    pub(crate) fn expanded(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }
    /// It has the fill of a button that is on, and is an action, not a switch
    /// a screen reader should call pressed.
    pub(crate) fn filled(mut self) -> Self {
        self.filled = true;
        self
    }
    /// It is no smaller than this, and where its text scales with what it is
    /// in, no lower.
    pub(crate) fn min_size(mut self, least: egui::Vec2) -> Self {
        self.least = least;
        self
    }
    /// It looks like a text until it is pointed at.
    pub(crate) fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
    /// Under Touch a tap beside it is one on it: `across` wide in all, and so
    /// far `over` and under it.
    pub(crate) fn reach(mut self, across: f32, over: f32) -> Self {
        self.reach = Some(egui::vec2(across, over));
        self
    }
    /// It is no higher than its text.
    pub(crate) fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub(crate) fn corners(mut self, corners: egui::CornerRadius) -> Self {
        self.corners = Some(corners);
        self
    }
}

impl<C> Draw<C> for Button<C> {
    fn id(&self) -> Option<Id> {
        Some(self.id)
    }
    fn measure(&self, ui: &Ui) -> Measure {
        let mut pad = ui.spacing().button_padding * 2.0;
        let mut high = ui.spacing().interact_size.y;
        if self.small {
            (pad.y, high) = (0.0, 0.0);
        }
        let text = measure_text(ui, &self.face.text, self.face.size, &self.face.family);
        let mut w = text.pad.w + pad.x;
        if let Some((size, _)) = &self.picture {
            w += size.x + ui.spacing().icon_spacing;
            high = high.max(size.y + pad.y);
        }
        if self.face.size.em == 0.0 {
            w = w.max(self.least.x - text.width * self.face.size.least);
        }
        Measure {
            pad: Size { w, h: pad.y },
            high: high.max(self.least.y),
            least: self.face.cut,
            folds: self.face.folds,
            ..text
        }
    }
    fn folded(&self, ui: &Ui, text: f32, width: f32) -> f32 {
        let pad = ui.spacing().button_padding * 2.0;
        let words = <Text as Draw<C>>::folded(&self.face, ui, text, width - pad.x);
        (words + pad.y).max(ui.spacing().interact_size.y)
    }
    fn draw(&self, app: &mut C, at: Slot<'_>) {
        let wrap = if self.face.folds {
            egui::TextWrapMode::Wrap
        } else {
            egui::TextWrapMode::Extend
        };
        let face = self.face.rich(self.face.size.at(at.scale));
        let button = match &self.picture {
            Some((size, paint)) => {
                let paint = paint.clone();
                let picture = egui::Atom::paint(*size, move |ui, args| paint(ui, args.rect));
                egui::Button::new((picture, face))
            }
            None => egui::Button::new(face),
        };
        let mut button = button
            .frame_when_inactive(!self.quiet && !self.bare)
            .wrap_mode(wrap)
            .min_size(at.rect.size());
        if let Some(on) = self.selected.or(self.filled.then_some(true)) {
            button = button.selected(on);
        }
        if self.small {
            button = button.small();
        }
        if let Some(corners) = self.corners {
            button = button.corner_radius(corners);
        }
        // One that looks like a text starts where the texts around it do.
        let layout = if self.quiet {
            egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Min)
        } else {
            egui::Layout::centered_and_justified(egui::Direction::TopDown)
        };
        let place = egui::UiBuilder::new().max_rect(at.rect).layout(layout);
        let fill = |ui: &mut Ui| ui.scope_builder(place, |ui| ui.add(button)).inner;
        let mut response = at.ui.add_enabled_ui(self.enabled, fill).inner;
        if !self.face.hover.is_empty() {
            response = response
                .on_hover_text(&self.face.hover)
                .on_disabled_hover_text(&self.face.hover);
        }
        if let Some(name) = &self.name {
            response = response.a11y_label(name);
        }
        debug_assert!(
            self.act.is_some() || !self.enabled,
            "`{}` does nothing",
            self.face.text
        );
        if self.filled || self.open.is_some() {
            let ctx = &response.ctx;
            ctx.accesskit_node_builder(response.id, |node| {
                if self.filled {
                    node.clear_toggled();
                }
                if let Some(open) = self.open {
                    node.set_expanded(open);
                }
            });
        }
        let near = |reach: egui::Vec2| {
            let reach = egui::vec2(reach.x, response.rect.height() + reach.y);
            Sizing::tapped_around(at.ui, &response, reach)
        };
        if (response.clicked() || self.reach.is_some_and(near))
            && let Some(act) = &self.act
        {
            act(app, &response);
        }
        if let Some(act) = &self.each_frame {
            act(app, &response);
        }
        if self.quiet {
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
}

type Picture = Arc<dyn Fn(&Ui, egui::Rect) + Send + Sync>;

/// How something of its own kind is drawn.
type Paint<C> = Box<dyn Fn(&mut C, Slot<'_>)>;

/// Something drawn by code of its own in whatever place it gets: the graph,
/// the log, a text field.
pub(crate) struct Custom<C = App> {
    id: Id,
    size: egui::Vec2,
    paint: Paint<C>,
}

/// Something named `name` that takes at least `size` and is drawn by `paint`.
pub(crate) fn custom(
    name: impl std::hash::Hash,
    size: egui::Vec2,
    paint: impl Fn(&mut App, Slot<'_>) + 'static,
) -> Custom {
    Custom::new(name, size, paint)
}

impl<C> Custom<C> {
    pub(crate) fn new(
        name: impl std::hash::Hash,
        size: egui::Vec2,
        paint: impl Fn(&mut C, Slot<'_>) + 'static,
    ) -> Self {
        Self {
            id: id(name),
            size,
            paint: Box::new(paint),
        }
    }
}

impl<C> Draw<C> for Custom<C> {
    fn id(&self) -> Option<Id> {
        Some(self.id)
    }
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(self.size.x, self.size.y)
    }
    fn draw(&self, app: &mut C, at: Slot<'_>) {
        // What it stands to its right edge stands there exactly.
        at.ui.set_max_width(at.rect.width());
        (self.paint)(app, at);
    }
}

/// A part of the window a screen reader can go to.
pub(crate) struct Landmark {
    id: Id,
    role: egui::accesskit::Role,
}

/// What a landmark of the kind `role`, named `name`, stands
/// [`inside`](super::AsNode::inside).
pub(crate) fn landmark(name: impl std::hash::Hash, role: egui::accesskit::Role) -> Landmark {
    Landmark { id: id(name), role }
}

impl<C> Draw<C> for Landmark {
    fn id(&self) -> Option<Id> {
        Some(self.id)
    }
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn draw(&self, _app: &mut C, at: Slot<'_>) {
        set_role(at.ui, at.ui.unique_id(), self.role);
    }
}

/// What a screen reader says of the texts that stand
/// [`inside`](super::AsNode::inside) it.
pub(crate) struct SaidLine {
    id: Id,
    said: String,
}

impl SaidLine {
    pub(crate) fn new(name: impl std::hash::Hash, said: impl Into<String>) -> Self {
        Self {
            id: id(name),
            said: said.into(),
        }
    }
}

impl<C> Draw<C> for SaidLine {
    fn id(&self) -> Option<Id> {
        Some(self.id)
    }
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn says_it_all(&self) -> bool {
        true
    }
    fn draw(&self, _app: &mut C, at: Slot<'_>) {
        if !self.said.is_empty() {
            let id = at.ui.unique_id().with("said");
            speak_line(at.ui, id, at.rect, &self.said);
        }
    }
}

/// A panel of the window.
pub(crate) struct Panel(Id);

/// What the panel `name` stands [`inside`](super::AsNode::inside): the ids
/// egui makes up for what is in it stay the same whichever column has it and
/// whatever is drawn before it, and with them a focus or an open list.
pub(crate) fn panel(name: impl std::hash::Hash) -> Panel {
    Panel(id(name))
}

impl<C> Draw<C> for Panel {
    fn id(&self) -> Option<Id> {
        Some(self.0)
    }
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn draw(&self, _app: &mut C, _at: Slot<'_>) {}
}

/// A piece of a panel's own.
pub(crate) fn piece(piece: impl Draw + 'static) -> Node {
    leaf(Rc::new(piece))
}

macro_rules! node_from {
    ($($piece:ty),*) => {$(
        impl<C: 'static> From<$piece> for Node<C> {
            fn from(piece: $piece) -> Self {
                leaf(Rc::new(piece))
            }
        }
        impl<C: 'static> From<$piece> for dmm_layout::Item<Piece<C>> {
            fn from(piece: $piece) -> Self {
                Node::from(piece).into()
            }
        }
        impl<C: 'static> super::Parts<C> for $piece {
            fn add(self, to: &mut Vec<super::Part<C>>) {
                Node::from(self).add(to);
            }
        }
    )*};
}
node_from!(Text, Link, Rule, LineAcross, Space, Button<C>, Custom<C>);
