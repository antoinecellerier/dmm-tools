//! Which of several sub-values a reading draws, and the controls that go
//! with them: the line that unfolds the others, and the pin that opens the
//! list of the ones to keep in view.
//!
//! What is folded is worked out by the app (`app/pins.rs`); this only draws
//! it. The exports and the graph keep every value.

use std::borrow::Cow;
use std::sync::Arc;

use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    Align2, Color32, FontFamily, FontId, Galley, Id, Painter, Rect, Response, Role, Sense,
    TextFormat, TextStyle, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use super::{MIN_AUX_FONT_SIZE, MODE_SIZE_RATIO, ReadingCtx, ReadoutPick};
use crate::a11y::paint_focus_ring;
use crate::app::{App, Sizing};
use crate::layout::{
    Draw, Item, Len, Measure, Node, Piece, Size, Slot, em, measure_text, piece, pt, text_size,
};

/// The carets of the fold line: more to show, and shown.
const FOLDED: &str = "\u{25BE}";
const UNFOLDED: &str = "\u{25B4}";
/// The pin, in the bundled emoji font.
const PIN: &str = "\u{1F4CC}";

/// Size of the fold line's text, and of the pin beside the values, relative
/// to theirs.
const FOLD_SIZE_RATIO: f32 = 0.85;
/// What the fold line has over its text's height, for a pointer to hit.
const FOLD_PADDING: f32 = 4.0;
/// Between the fold line's two buttons.
const FOLD_GAP: f32 = 14.0;
/// Between the warnings in the minimal mode's corner and what is beside them.
const CORNER_GAP: f32 = 4.0;
/// The pin at the right edge of the values: its text size, whatever theirs is,
/// as it is no part of the reading, and the width of its button, that of the
/// big meter's. The glyph's blank in it keeps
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
    /// Whether the pin stands beside them when there is no such line.
    pub(crate) pin: bool,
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
const SMALLEST: Len = pt(MIN_AUX_FONT_SIZE);

/// The line that folds and unfolds the sub-values.
pub(super) fn fold_line(ui: &Ui, cx: &ReadingCtx<'_>, fold: &AuxFold) -> Node {
    piece(FoldLine {
        parts: fold_parts(ui, cx, fold),
        name: fold_name(cx.l10n, fold),
        unfolded: fold.unfolded,
        pin: format!("{PIN} {}", tr!(cx.l10n, "reading-pins")),
        choosing: cx.aux.choosing,
    })
}

/// The button that shows the folded sub-values, or folds them again, and the
/// pin beside it. Where they don't fit the pin loses its words, and then the
/// folded values that warn are cut short.
struct FoldLine {
    /// The first says how many there are.
    parts: Vec<(String, Color32)>,
    name: String,
    unfolded: bool,
    /// The pin and its words.
    pin: String,
    choosing: bool,
}

impl FoldLine {
    fn unfold(&self, app: &mut App, ui: &Ui, rect: Rect, galley: Arc<Galley>) {
        let cut = galley.elided;
        let response = text_button(ui, rect, fold_id(), |painter, _| {
            let place = Align2::LEFT_CENTER.align_size_within_rect(galley.size(), rect);
            painter.galley(place.min, galley.clone(), Color32::PLACEHOLDER);
        });
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &self.name));
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(self.unfolded));
        show_focus(ui, &response);
        if response.clicked() {
            app.apply_pick(ui.ctx(), ReadoutPick::Unfold(!self.unfolded));
        }
        if cut {
            response.on_hover_text(galley.text());
        }
    }
}

impl Draw for FoldLine {
    fn measure(&self, ui: &Ui) -> Measure {
        let measure = |text: &str, size| measure_text(ui, text, size, &FontFamily::Proportional);
        let whole: String = self.parts.iter().map(|(text, _)| &**text).collect();
        let line = measure(&(whole + &self.pin), FOLD_TEXT);
        let least = measure(&format!("{}{PIN}", self.parts[0].0), SMALLEST);
        Measure {
            pad: Size {
                w: line.pad.w + FOLD_GAP,
                h: FOLD_PADDING,
            },
            high: Sizing::of(ui.ctx()).glyph().y,
            least: Some(least.width * least.text.least + FOLD_GAP),
            ..line
        }
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let ui = at.ui;
        let font = FontId::proportional(FOLD_TEXT.at(at.scale));
        let text = |text: &str| {
            let (text, font) = (text.to_owned(), font.clone());
            ui.painter()
                .layout_no_wrap(text, font, Color32::PLACEHOLDER)
        };
        let mut job = parts_job(&self.parts, &font);
        let mut fold = ui.painter().layout_job(job.clone());
        let mut pin = text(&self.pin);
        // The edge can be put on a pixel to the left.
        let room = at.rect.width() - FOLD_GAP + 1.0 / ui.pixels_per_point();
        if fold.size().x + pin.size().x > room {
            pin = text(PIN);
            job.wrap = TextWrapping::truncate_at_width(room - pin.size().x);
            fold = ui.painter().layout_job(job);
        }
        let beside = |x: f32, galley: &Galley| {
            let size = vec2(galley.size().x, at.rect.height());
            Rect::from_min_size(pos2(x, at.rect.top()), size)
        };
        let fold_at = beside(at.rect.left(), &fold);
        let pin_at = beside(fold_at.right() + FOLD_GAP, &pin);
        self.unfold(app, ui, fold_at, fold);
        let response = text_button(ui, pin_at, pin_id(), |painter, lit| {
            let place = Align2::LEFT_CENTER.align_size_within_rect(pin.size(), pin_at);
            let color = pin_color(ui, lit || self.choosing);
            painter.galley_with_override_text_color(place.min, pin.clone(), color);
        });
        if pin_response(ui, &app.l10n, response, self.choosing) {
            app.apply_pick(ui.ctx(), ReadoutPick::ChoosePins);
        }
    }
}

/// The pin that opens the list of the sub-values to keep in view, at the right
/// edge of the values, on their first row.
pub(super) struct Pin {
    pub(super) open: bool,
}

impl Draw for Pin {
    fn measure(&self, ui: &Ui) -> Measure {
        Measure {
            width: 0.0,
            pad: Size {
                w: PIN_WIDTH,
                h: 0.0,
            },
            ..measure_text(ui, "0", AUX_TEXT, &FontFamily::Proportional)
        }
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        if show_bare_pin(at.ui, &app.l10n, at.rect, self.open) {
            app.apply_pick(at.ui.ctx(), ReadoutPick::ChoosePins);
        }
    }
}

/// The names of the folded values that warn, where there is no fold line to
/// have them: the minimal mode, left of the button in the corner. As much of
/// them as there is room for beside the last line of the reading: every name,
/// the first and how many more, or the bare "OL", whole on hover.
#[derive(Clone)]
pub(crate) struct CornerWarnings {
    /// How many values are folded, and could warn.
    pub(crate) folded: usize,
    pub(crate) warnings: Vec<(Cow<'static, str>, String)>,
}

impl CornerWarnings {
    /// Its place is there whether any warns or not, or the reading would move
    /// each time.
    pub(super) fn node(self) -> Item<Piece> {
        piece(self).grow(1.0)
    }

    /// The ways to write them, the longest first.
    fn forms(&self, ui: &Ui, l10n: &Localizer, error: Color32) -> Vec<LayoutJob> {
        let Some((label, value)) = self.warnings.first() else {
            return Vec::new();
        };
        let weak = ui.visuals().weak_text_color();
        let font = TextStyle::Small.resolve(ui.style());
        let name = |label: &str| format!("{} ", l10n.label(TextKind::Aux, label));
        let more = match self.warnings.len() {
            1 => String::new(),
            n => format!(" +{}", n - 1),
        };
        let mut whole = Vec::new();
        for (i, (label, value)) in self.warnings.iter().enumerate() {
            let gap = if i > 0 { " · " } else { "" };
            whole.push((format!("{gap}{}", name(label)), weak));
            whole.push((value.clone(), error));
        }
        let first = [(value.clone(), error), (more, weak)];
        let named = std::iter::once((name(label), weak)).chain(first.clone());
        let forms = [whole, named.collect(), first.to_vec()];
        forms.iter().map(|parts| parts_job(parts, &font)).collect()
    }
}

impl Draw for CornerWarnings {
    fn measure(&self, ui: &Ui) -> Measure {
        // The bare "OL" of as many as there can be.
        let shown = format!("OL +{}", self.folded);
        let size = text_size(ui, &TextStyle::Small);
        let least = measure_text(ui, &shown, size, &FontFamily::Proportional);
        Measure {
            pad: Size {
                w: 2.0 * CORNER_GAP,
                h: 0.0,
            },
            ..least
        }
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let ui = at.ui;
        let tc = app.settings.theme_colors(ui.visuals().dark_mode);
        let forms = self.forms(ui, &app.l10n, tc.status_error());
        let Some(whole) = forms.first().map(|job| job.text.clone()) else {
            return;
        };
        let forms: Vec<_> = forms
            .into_iter()
            .map(|job| ui.painter().layout_job(job))
            .collect();
        let room = at.rect.width() - 2.0 * CORNER_GAP;
        let fits = forms.iter().find(|galley| galley.size().x <= room);
        let Some(galley) = fits.or(forms.last()) else {
            return;
        };
        // Level with the button's sign.
        let end = at.rect.right_bottom() - vec2(CORNER_GAP, 2.0);
        let rect = Align2::RIGHT_BOTTOM.anchor_size(end, galley.size());
        let weak = ui.visuals().weak_text_color();
        ui.painter().galley(rect.min, galley.clone(), weak);
        let response = ui.interact(rect, Id::unique("aux_warnings"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &whole));
        // The spoken reading names them.
        crate::a11y::hide_from_screen_readers(ui, response.id);
        if galley.text() != whole {
            response.on_hover_text(whole);
        }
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

/// Draw the pin on the values' `first_row`, at the right edge of the area
/// they stand in: the section's own control, which their widths don't move.
pub(super) fn show_bare_pin(ui: &mut Ui, l10n: &Localizer, first_row: Rect, open: bool) -> bool {
    let font = FontId::proportional(PIN_SIZE);
    let glyph = ui
        .painter()
        .layout_no_wrap(PIN.to_owned(), font, Color32::PLACEHOLDER);
    let right = first_row.right();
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
