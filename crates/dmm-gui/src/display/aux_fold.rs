//! Which of several sub-values a reading draws, and the controls that go
//! with them: the line that unfolds the others, and the pin that opens the
//! list of the ones to keep in view.
//!
//! What is folded is worked out by the app (`app/pins.rs`); this only draws
//! it. The exports and the graph keep every value.

use std::borrow::Cow;

use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Align2, Color32, FontFamily, FontId, Id, Painter, Rect, Response, Role, Sense, TextFormat,
    TextStyle, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use super::aux_grid::aux_font_size;
use super::aux_scroll::scrolled_view;
use super::{MIN_AUX_FONT_SIZE, MODE_SIZE_RATIO, ReadingCtx, ReadoutPick};
use crate::a11y::paint_focus_ring;
use crate::app::{App, Sizing};
use crate::layout::{
    Draw, Len, Measure, Node, Size, Slot, choice, em, form, measure_text, piece, pt, row,
};
use crate::theme::ThemeColors;

/// The carets of the fold line: more to show, and shown.
const FOLDED: &str = "\u{25BE}";
const UNFOLDED: &str = "\u{25B4}";
/// The pin, in the bundled emoji font.
const PIN: &str = "\u{1F4CC}";

/// The pin's width over its font size, the blank around it included.
const PIN_ADVANCE: f32 = 1.3;

/// Size of the fold line's text, and of the pin beside the values, relative
/// to theirs.
const FOLD_SIZE_RATIO: f32 = 0.85;
/// What the fold line has over its text's height, for a pointer to hit.
const FOLD_PADDING: f32 = 4.0;
/// Between the fold line's two buttons.
const FOLD_GAP: f32 = 14.0;
/// Between the warnings in the minimal mode's corner and what is beside them.
const CORNER_GAP: f32 = 4.0;
/// How finely they look for room up the window's edge.
const EDGE_STEP: f32 = 2.0;
/// The pin at the right edge of the values: its text size, whatever theirs is,
/// as it is no part of the reading, and the width of its button, that of the
/// big meter's, which it stands in line with. The glyph's blank in it keeps
/// the values off.
const PIN_SIZE: f32 = 13.0;
const PIN_WIDTH: f32 = 21.0;
/// The margin right of the reading, in every column and in the window
/// itself.
const MARGIN: f32 = 8.0;

/// What a reading layout draws of the sub-values of the reading it is given.
#[derive(Clone, Default)]
pub(crate) struct AuxShown {
    /// The reading with only the sub-values to draw, in their order; `None`
    /// for all of them.
    pub(crate) rows: Option<Measurement>,
    /// The reading as a screen reader says it, where that is not with all
    /// its sub-values: the same whichever of them are drawn.
    pub(crate) spoken: Option<Measurement>,
    /// Which of the rows drawn the spoken reading leaves out, in their
    /// order: a screen reader moves to those one by one. Empty for none.
    pub(crate) unspoken: Vec<bool>,
    /// The line under them, whenever some are folded or unfolded.
    pub(crate) fold: Option<AuxFold>,
    /// Whether the list of the values to keep is open.
    pub(crate) choosing: bool,
    /// How far in from the right edge the pin stands when there is no such
    /// line, to be in line with the big meter's button where that is; `None`
    /// for no pin.
    pub(crate) pin: Option<f32>,
}

/// The sub-values a reading does not always draw.
#[derive(Clone)]
pub(crate) struct AuxFold {
    pub(crate) count: usize,
    /// They are drawn, until folded again.
    pub(crate) unfolded: bool,
    /// The ones of them the user has to know of although they are folded:
    /// over range, or a comparison failed. Name and value.
    pub(crate) warnings: Vec<(Cow<'static, str>, String)>,
}

/// The sub-values of a reading that stay where they don't all have room.
pub(crate) struct Folded {
    pub(crate) shown: AuxShown,
    /// What they count as in the choice of the panels' forms, where that is
    /// not how they are drawn: the user has unfolded them for now.
    pub(crate) weighed_as: Option<AuxShown>,
}

impl AuxShown {
    /// The reading whose sub-values are the ones to draw, out of `m`.
    pub(super) fn of<'a>(&'a self, m: &'a Measurement) -> &'a Measurement {
        self.rows.as_ref().unwrap_or(m)
    }

    /// The reading whose sub-values are the ones said with it, out of `m`.
    pub(super) fn said<'a>(&'a self, m: &'a Measurement) -> &'a Measurement {
        self.spoken.as_ref().unwrap_or(m)
    }

    /// The width the pin takes at the right edge of `m`'s values, on their
    /// first row: zero where the fold line has it.
    pub(super) fn pin_room(&self, m: &Measurement) -> f32 {
        match (self.pin, pin_room(m)) {
            (Some(inset), pin) if pin > 0.0 && self.fold.is_none() => pin + inset,
            _ => 0.0,
        }
    }
}

/// The width the pin takes of the values of `m` with none folded: zero for a
/// lone one, which leaves nothing to choose.
pub(crate) fn pin_room(m: &Measurement) -> f32 {
    if m.aux_values.len() > 1 {
        PIN_WIDTH
    } else {
        0.0
    }
}

/// Whether a sub-value is one the user has to know of though it is not
/// pinned: named on the line that folds it, and with the spoken reading.
pub(crate) fn warns(value: &MeasuredValue) -> bool {
    matches!(
        value,
        MeasuredValue::Overload | MeasuredValue::Verdict { pass: false }
    )
}

/// The pin's id, the same beside the values as on the fold line: only one is
/// ever drawn, and the focus stays on it when it changes place.
pub(crate) fn pin_id() -> Id {
    Id::unique("aux_pin")
}

fn fold_id() -> Id {
    Id::unique("aux_fold")
}

fn fold_font(values_size: f32) -> FontId {
    FontId::proportional(aux_font_size(values_size * FOLD_SIZE_RATIO))
}

/// The fold line as the big meter's fit weighs it: measured at one size and
/// scaled to the others, as the values are.
#[derive(Clone, Copy)]
pub(super) struct FoldSize {
    font_size: f32,
    /// With the pin alone: its words give way to a narrow window.
    least: Vec2,
    /// The height of a control under the density in force, if it sets one.
    control: f32,
}

impl FoldSize {
    pub(super) fn measure(ui: &Ui, cx: &ReadingCtx<'_>, values_size: f32) -> Option<Self> {
        let fold = cx.aux.fold.as_ref()?;
        let font = fold_font(values_size);
        let more = ui.painter().layout_job(fold_job(ui, cx, fold, &font));
        Some(Self {
            font_size: font.size,
            least: more.size() + vec2(FOLD_GAP + PIN_ADVANCE * font.size, 0.0),
            control: Sizing::of(ui.ctx()).glyph().y,
        })
    }

    pub(super) fn at(&self, values_size: f32) -> Vec2 {
        let k = fold_font(values_size).size / self.font_size;
        vec2(self.least.x * k, self.least.y * k + FOLD_PADDING).max(vec2(0.0, self.control))
    }
}

/// "▾ 11 more", with the folded values that warn, or "▴ Fewer": each part and
/// its colour.
fn fold_parts(ui: &Ui, cx: &ReadingCtx<'_>, fold: &AuxFold) -> Vec<(String, Color32)> {
    let ReadingCtx { l10n, tc, .. } = *cx;
    let weak = ui.visuals().weak_text_color();
    let accent = tc.accent();
    if fold.unfolded {
        let text = format!("{UNFOLDED} {}", tr!(l10n, "reading-fold-fewer"));
        return vec![(text, accent)];
    }
    let more = tr!(l10n, "reading-fold-more", count = fold.count);
    let mut parts = vec![(format!("{FOLDED} {more}"), accent)];
    for (label, value) in &fold.warnings {
        let label = l10n.label(TextKind::Aux, label);
        parts.push((format!(" · {label} "), weak));
        parts.push((value.clone(), tc.status_error()));
    }
    parts
}

fn parts_job(parts: &[(String, Color32)], font: &FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (text, color) in parts {
        job.append(text, 0.0, TextFormat::simple(font.clone(), *color));
    }
    job
}

fn fold_job(ui: &Ui, cx: &ReadingCtx<'_>, fold: &AuxFold, font: &FontId) -> LayoutJob {
    parts_job(&fold_parts(ui, cx, fold), font)
}

/// What a screen reader calls the button that unfolds them.
fn fold_name(l10n: &Localizer, fold: &AuxFold) -> String {
    if fold.unfolded {
        return tr!(l10n, "reading-fold-fewer.a11y").into_owned();
    }
    let mut name = tr!(l10n, "reading-fold-more.a11y", count = fold.count).into_owned();
    for (label, value) in &fold.warnings {
        name += &format!(" · {} {value}", l10n.label(TextKind::Aux, label));
    }
    name
}

/// The size of the sub-values' text, as a part of the reading's.
pub(super) const AUX_TEXT: Len = em(MODE_SIZE_RATIO, MIN_AUX_FONT_SIZE);
/// The size of the fold line's text, as a part of the reading's.
const FOLD_TEXT: Len = em(FOLD_SIZE_RATIO * MODE_SIZE_RATIO, MIN_AUX_FONT_SIZE);

/// The line that folds and unfolds the sub-values: the pin loses its words
/// where they don't fit, and then the folded values that warn are cut short.
pub(super) fn fold_line(ui: &Ui, cx: &ReadingCtx<'_>, fold: &AuxFold) -> Node {
    let button = |least| Unfold {
        parts: fold_parts(ui, cx, fold),
        name: fold_name(cx.l10n, fold),
        unfolded: fold.unfolded,
        least,
    };
    let pin = |words: Option<String>| Pin {
        words,
        ..Pin::bare(0.0, cx.aux.choosing)
    };
    let line = |unfold, pin| row(vec![piece(unfold).into(), piece(pin).into()]).gap(pt(FOLD_GAP));
    let words = tr!(cx.l10n, "reading-pins").into_owned();
    choice(
        "pin words",
        vec![
            form("words", line(button(None), pin(Some(words)))),
            form("pin", line(button(Some(0.0)), pin(Some(String::new())))),
        ],
    )
    .rank(u8::MAX)
    .free()
}

/// The height of a button on the fold line, over its text's.
fn on_fold_line(ui: &Ui, text: Measure) -> Measure {
    Measure {
        pad: Size {
            w: text.pad.w,
            h: FOLD_PADDING,
        },
        high: Sizing::of(ui.ctx()).glyph().y,
        ..text
    }
}

/// The button that shows the folded sub-values, or folds them again.
struct Unfold {
    parts: Vec<(String, Color32)>,
    name: String,
    unfolded: bool,
    least: Option<f32>,
}

impl Draw for Unfold {
    fn measure(&self, ui: &Ui) -> Measure {
        let text: String = self.parts.iter().map(|(text, _)| &**text).collect();
        let text = measure_text(ui, &text, FOLD_TEXT, &FontFamily::Proportional);
        Measure {
            least: self.least,
            ..on_fold_line(ui, text)
        }
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let ui = at.ui;
        let mut job = parts_job(&self.parts, &FontId::proportional(FOLD_TEXT.at(at.scale)));
        if self.least.is_some() {
            // The edge can be put on a pixel to the left.
            let room = at.rect.width() + 1.0 / ui.pixels_per_point();
            job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(room);
        }
        let whole = job.text.clone();
        let galley = ui.painter().layout_job(job);
        let cut = galley.elided;
        let response = text_button(ui, at.rect, fold_id(), |painter, _| {
            let place = Align2::LEFT_CENTER.align_size_within_rect(galley.size(), at.rect);
            painter.galley(place.min, galley, Color32::PLACEHOLDER);
        });
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &self.name));
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(self.unfolded));
        show_focus(ui, &response);
        if response.clicked() {
            app.apply_pick(ui.ctx(), ReadoutPick::Unfold(!self.unfolded));
        }
        if cut {
            response.on_hover_text(whole);
        }
    }
}

/// The pin that opens the list of the sub-values to keep in view.
pub(super) struct Pin {
    /// What stands after its sign on the fold line; `None` for the one at the
    /// right edge of the values, on their first row.
    words: Option<String>,
    /// How far in from the right edge that one stands.
    inset: f32,
    open: bool,
}

impl Pin {
    pub(super) fn bare(inset: f32, open: bool) -> Self {
        Self {
            words: None,
            inset,
            open,
        }
    }
    fn text(words: &str) -> String {
        if words.is_empty() {
            PIN.to_owned()
        } else {
            format!("{PIN} {words}")
        }
    }
}

impl Draw for Pin {
    fn measure(&self, ui: &Ui) -> Measure {
        let family = FontFamily::Proportional;
        match &self.words {
            Some(words) => {
                on_fold_line(ui, measure_text(ui, &Self::text(words), FOLD_TEXT, &family))
            }
            None => Measure {
                width: 0.0,
                pad: Size {
                    w: PIN_WIDTH + self.inset,
                    h: 0.0,
                },
                ..measure_text(ui, "0", AUX_TEXT, &family)
            },
        }
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let ui = at.ui;
        let picked = if let Some(words) = &self.words {
            let font = FontId::proportional(FOLD_TEXT.at(at.scale));
            let text = Self::text(words);
            let galley = ui
                .painter()
                .layout_no_wrap(text, font, Color32::PLACEHOLDER);
            let response = text_button(ui, at.rect, pin_id(), |painter, lit| {
                let place = Align2::LEFT_CENTER.align_size_within_rect(galley.size(), at.rect);
                let color = pin_color(ui, lit || self.open);
                painter.galley_with_override_text_color(place.min, galley, color);
            });
            pin_response(ui, &app.l10n, response, self.open)
        } else {
            show_bare_pin(ui, &app.l10n, at.rect, self.inset, self.open)
        };
        if picked {
            app.apply_pick(ui.ctx(), ReadoutPick::ChoosePins);
        }
    }
}

/// Name the folded values that warn where there is no fold line to do it:
/// the minimal mode, in the corner left of `button`. It takes no room, since
/// one that comes and goes would move the reading each time, so it is as
/// long as what is drawn there leaves free: every name, the first and how
/// many more, or the bare "OL", whole on hover. Where the values reach along
/// the bottom to the button it stands above that, in the top corner, or else
/// as low along the right edge as there is room: beside the mode line, which
/// can be all that leaves any.
pub(crate) fn show_corner_warnings(
    ui: &Ui,
    l10n: &Localizer,
    tc: &ThemeColors,
    warnings: &[(Cow<'static, str>, String)],
    button: Option<Rect>,
) {
    let Some((_, value)) = warnings.first() else {
        return;
    };
    // Which a reading too tall for a very small window has grown.
    let panel = ui.max_rect().intersect(ui.ctx().content_rect());
    let layer = ui.layer_id();
    // The panel's own background aside.
    let mut drawn: Vec<Rect> = ui.ctx().graphics(|g| {
        let shapes = g.get(layer).into_iter().flat_map(|list| list.all_entries());
        shapes
            // What a scrolled view cuts off is not there.
            .map(|clipped| {
                let shape = clipped.shape.visual_bounding_rect();
                shape.intersect(clipped.clip_rect)
            })
            .filter(|rect| rect.is_positive() && !rect.contains_rect(panel))
            .collect()
    });
    // All of it: what is free there now may not be a row further.
    drawn.extend(scrolled_view(ui.ctx()));
    let weak = ui.visuals().weak_text_color();
    let font = TextStyle::Small.resolve(ui.style());
    let error = tc.status_error();
    let galley = |parts: &[(&str, Color32)]| {
        let mut job = LayoutJob::default();
        for (text, color) in parts {
            job.append(text, 0.0, TextFormat::simple(font.clone(), *color));
        }
        ui.painter().layout_job(job)
    };
    let names: Vec<String> = warnings
        .iter()
        .map(|(label, _)| format!("{} ", l10n.label(TextKind::Aux, label)))
        .collect();
    let mut whole = Vec::new();
    for (i, (name, (_, value))) in names.iter().zip(warnings).enumerate() {
        let gap = if i > 0 { " · " } else { "" };
        whole.extend([(gap, weak), (name, weak), (value, error)]);
    }
    let text: String = whole.iter().map(|(text, _)| *text).collect();
    let more = match warnings.len() {
        1 => String::new(),
        n => format!(" +{}", n - 1),
    };
    let forms = [
        galley(&whole),
        galley(&[(&names[0], weak), (value, error), (&more, weak)]),
        galley(&[(value, error), (&more, weak)]),
    ];
    let bottom = button.map_or(panel.right_bottom(), |b| {
        // Level with the button's sign.
        pos2(b.left() - CORNER_GAP, b.bottom() - 2.0)
    });
    let above = button.map_or(bottom, |b| pos2(panel.right(), b.top()));
    let mut places = [
        (bottom, Align2::RIGHT_BOTTOM),
        (above, Align2::RIGHT_BOTTOM),
        (panel.right_top(), Align2::RIGHT_TOP),
    ]
    .into_iter()
    .flat_map(|(at, align)| {
        let forms = forms.iter();
        forms.map(move |galley| (galley, align.anchor_size(at, galley.size())))
    });
    let free = |rect: &Rect| {
        let apart = rect.expand2(vec2(CORNER_GAP, 0.0));
        panel.contains_rect(*rect) && !drawn.iter().any(|d| d.intersects(apart))
    };
    let along_edge = || {
        forms.iter().find_map(|galley| {
            let mut rect = Align2::RIGHT_BOTTOM.anchor_size(above, galley.size());
            while rect.top() >= panel.top() && !free(&rect) {
                rect = rect.translate(vec2(0.0, -EDGE_STEP));
            }
            free(&rect).then_some((galley, rect))
        })
    };
    let Some((galley, rect)) = places.find(|(_, rect)| free(rect)).or_else(along_edge) else {
        return;
    };
    ui.painter().galley(rect.min, galley.clone(), weak);
    let response = ui.interact(rect, Id::unique("aux_warnings"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    // The spoken reading names them.
    crate::a11y::hide_from_screen_readers(ui, response.id);
    if galley.text() != text {
        response.on_hover_text(text);
    }
}

/// A button drawn as its text alone. It lights up under the pointer.
fn text_button(ui: &Ui, rect: Rect, id: Id, add: impl FnOnce(&Painter, bool)) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    if response.hovered() {
        let fill = ui.visuals().widgets.hovered.weak_bg_fill;
        ui.painter()
            .rect_filled(rect.expand2(vec2(2.0, 0.0)), 2.0, fill);
    }
    add(ui.painter(), response.hovered() || response.has_focus());
    response
}

/// Ring the button with the keyboard focus, close enough above and below to
/// keep off the row of values over it.
fn show_focus(ui: &Ui, button: &Response) {
    let mut ringed = button.clone();
    ringed.rect = button.rect.shrink2(vec2(0.0, 2.0));
    paint_focus_ring(ui, &ringed);
}

/// Name the pin for a screen reader, with whether its list is open, and say
/// on hover what it opens.
fn pin_response(ui: &Ui, l10n: &Localizer, response: Response, open: bool) -> bool {
    response
        .widget_info(|| WidgetInfo::labeled(Role::Button, true, tr!(l10n, "reading-pins.a11y")));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    show_focus(ui, &response);
    let clicked = response.clicked();
    if !open {
        response.on_hover_text(tr!(l10n, "reading-pins.hover"));
    }
    clicked
}

fn pin_color(ui: &Ui, lit: bool) -> Color32 {
    if lit {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    }
}

/// Draw the line that folds and unfolds the sub-values, under them, in
/// `room` points of width: the pin loses its words where they don't fit, and
/// then the folded values that warn are cut short, whole on hover.
pub(super) fn show_fold_line(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    fold: &AuxFold,
    values_size: f32,
    room: f32,
) -> Option<ReadoutPick> {
    let l10n = cx.l10n;
    let font = fold_font(values_size);
    let galley = |text: String| {
        ui.painter()
            .layout_no_wrap(text, font.clone(), Color32::PLACEHOLDER)
    };
    let words = galley(format!("{PIN} {}", tr!(l10n, "reading-pins")));
    let glyph = galley(PIN.to_owned());
    let whole = fold_job(ui, cx, fold, &font);
    let whole_text = whole.text.clone();
    let mut job = whole;
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(
        (room - FOLD_GAP - glyph.size().x).max(0.0),
    );
    let more = ui.painter().layout_job(job);
    let pin = if more.size().x + FOLD_GAP + words.size().x <= room {
        words
    } else {
        glyph
    };

    let height = (more.size().y + FOLD_PADDING).max(Sizing::of(ui.ctx()).glyph().y);
    let width = more.size().x + FOLD_GAP + pin.size().x;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let slot =
        |left: f32, width: f32| Rect::from_min_size(pos2(left, rect.top()), vec2(width, height));
    let centred = |slot: Rect, size: Vec2| pos2(slot.left(), slot.center().y - size.y / 2.0);
    let mut picked = None;

    let at = slot(rect.left(), more.size().x);
    let cut = more.elided;
    let response = text_button(ui, at, fold_id(), |painter, _| {
        painter.galley(centred(at, more.size()), more.clone(), cx.tc.accent());
    });
    let name = fold_name(l10n, fold);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(fold.unfolded));
    show_focus(ui, &response);
    if response.clicked() {
        picked = Some(ReadoutPick::Unfold(!fold.unfolded));
    }
    if cut {
        response.on_hover_text(whole_text);
    }

    let at = slot(rect.right() - pin.size().x, pin.size().x);
    let open = cx.aux.choosing;
    let response = text_button(ui, at, pin_id(), |painter, lit| {
        let color = pin_color(ui, lit || open);
        painter.galley_with_override_text_color(centred(at, pin.size()), pin.clone(), color);
    });
    if pin_response(ui, l10n, response, open) {
        picked = Some(ReadoutPick::ChoosePins);
    }
    picked
}

/// Draw the pin on the values' `first_row`, at the right edge of the area
/// they stand in: the section's own control, which their widths don't move.
pub(super) fn show_bare_pin(
    ui: &mut Ui,
    l10n: &Localizer,
    first_row: Rect,
    inset: f32,
    open: bool,
) -> bool {
    let font = FontId::proportional(PIN_SIZE);
    let glyph = ui
        .painter()
        .layout_no_wrap(PIN.to_owned(), font, Color32::PLACEHOLDER);
    let right = first_row.right() - inset;
    let size = vec2(PIN_WIDTH, first_row.height().min(PIN_WIDTH));
    let slot = Rect::from_center_size(pos2(right - size.x / 2.0, first_row.center().y), size);
    // A finger's reach grows down and to the left, over the values, which
    // take no press: right above are the mode's and the range's dropdowns.
    let reach = slot.size().max(Sizing::of(ui.ctx()).glyph());
    let hit = Rect::from_min_max(
        pos2(slot.right() - reach.x, slot.top()),
        pos2(slot.right(), slot.top() + reach.y),
    );
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(hit));
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.with_max_x(clip.right() + MARGIN));
    let response = text_button(ui, hit, pin_id(), |painter, lit| {
        let color = pin_color(ui, lit || open);
        let place = slot.center() - glyph.size() / 2.0;
        painter.galley_with_override_text_color(place, glyph.clone(), color);
    });
    pin_response(ui, l10n, response, open)
}
