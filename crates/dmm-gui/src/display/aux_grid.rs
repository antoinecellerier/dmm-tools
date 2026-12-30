//! The sub-values under or beside the reading: a lone one in a row of its
//! own, drawn here, or the ones shown of two and more in columns
//! (`aux_columns`) with the controls that fold them (`aux_fold`), and the
//! measurements the big meter's fit weighs either by.

use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Color32, FontId, Grid, Id, Rect, RichText, TextFormat, TextStyle, TextWrapMode, Ui, UiBuilder,
    Vec2, WidgetText, vec2,
};

use super::aux_columns::{AuxColumns, row_rooms, show_aux_columns};
use super::aux_fold::{show_bare_pin, show_fold_line};
use super::aux_scroll::{BAR_ROOM, show_scrolled};
use super::fit::AuxRows;
use super::text::{live_region_context, row_fingerprint, row_label};
use super::{MIN_AUX_FONT_SIZE, MODE_SIZE_RATIO, ReadingCtx, ReadoutPick};
use crate::theme::ThemeColors;

/// Screen rects of one sub-value row: (label, value+unit).
///
/// Returned by [`show_sub_values`] so a test can assert the two are on the same
/// baseline. Production callers drop it — the rows are laid out by the grid,
/// not by their caller.
pub(super) type AuxRowRects = (Rect, Rect);

/// The digits, signs and points every sub-value has room for, as the
/// reading's own value has.
pub(super) const AUX_VALUE_WIDTH: usize = 7;

/// Gap between a value and its unit, as between the reading and its own.
pub(super) const UNIT_GAP: f32 = 2.0;

/// Gap between two sub-value rows.
pub(super) const AUX_ROW_GAP: f32 = 2.0;

/// The colour of a sub-value's digits: the error colour for an overload, as
/// the main value has it, and for a failed comparison — and the text still
/// reads "OL" or "FAIL", so the state is never signalled by color alone.
pub(crate) fn aux_color(aux: &AuxValue, tc: &ThemeColors) -> Color32 {
    match aux.value {
        MeasuredValue::Overload | MeasuredValue::Verdict { pass: false } => tc.status_error(),
        _ => tc.reading(),
    }
}

/// A value right-aligned to `width` characters, and its unit, as one label:
/// in a fixed-width font the digits then hold still as signs and digits come
/// and go, and stand under each other from row to row.
///
/// One label, not a nested `ui.horizontal`. A horizontal scope allocates its
/// child `Ui` at `interact_size.y` (~18 px) and then expands downwards, so
/// taller content lands half a line below the row it belongs to: 12 px out at
/// the side panel's 36 px, 66 px out at the big meter's 130 px.
pub(super) fn value_job(
    (value, color): (&str, Color32),
    width: usize,
    (unit, unit_color): (&str, Color32),
    size: f32,
) -> LayoutJob {
    let format = |color| TextFormat {
        font_id: FontId::monospace(size),
        color,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(&format!("{value:>width$}"), 0.0, format(color));
    if !unit.is_empty() {
        job.append(unit, UNIT_GAP, format(unit_color));
    }
    job
}

/// A lone sub-value's cells: label, value with its unit, and the time it was
/// caught. Built in one place for drawing and for measuring, so the fit's
/// idea of the row's size can't drift from the row drawn.
struct AuxCells {
    label: RichText,
    value: LayoutJob,
    time: Option<RichText>,
}

fn aux_cells(
    ui: &Ui,
    l10n: &Localizer,
    m: &Measurement,
    aux: &AuxValue,
    size: f32,
    tc: &ThemeColors,
) -> AuxCells {
    let weak = |text: RichText| {
        text.font(FontId::proportional(size))
            .color(ui.visuals().weak_text_color())
    };
    // As wide as its unit has been in this mode, as a row in columns is: the
    // mode line can stand beside it.
    let unit = aux.unit_or(&m.unit);
    let unit_room = row_rooms(ui.ctx(), m).first().map_or(0, |row| row.unit);
    AuxCells {
        label: weak(RichText::new(l10n.label(TextKind::Aux, &aux.label))),
        value: value_job(
            (&aux.value_str(), aux_color(aux, tc)),
            AUX_VALUE_WIDTH,
            (&format!("{unit:<unit_room$}"), tc.reading()),
            size,
        ),
        time: aux
            .elapsed_secs
            .map(|time| weak(RichText::new(time.to_string()))),
    }
}

/// The compact layout's line for a lone sub-value, `aux` of `m`: the text of
/// `Measurement::aux_summary`, coloured as the row's cells are.
pub(super) fn aux_summary_job(
    ui: &Ui,
    l10n: &Localizer,
    m: &Measurement,
    aux: &AuxValue,
    tc: &ThemeColors,
) -> LayoutJob {
    let format = |color| TextFormat {
        font_id: FontId::monospace(MIN_AUX_FONT_SIZE),
        color,
        ..Default::default()
    };
    let weak = ui.visuals().weak_text_color();
    let mut job = LayoutJob::default();
    job.append(&l10n.label(TextKind::Aux, &aux.label), 0.0, format(weak));
    job.append(" ", 0.0, format(weak));
    job.append(&aux.value_str(), 0.0, format(aux_color(aux, tc)));
    let unit = aux.unit_or(&m.unit);
    if !unit.is_empty() {
        job.append(" ", 0.0, format(weak));
        job.append(unit, 0.0, format(tc.reading()));
    }
    if let Some(time) = aux.elapsed_secs {
        job.append(&format!(" {time}"), 0.0, format(weak));
    }
    job
}

/// The sub-values' font size for a mode line at `font_size`: the rows are
/// secondary information and should not compete with the main value, but they
/// still have to stay readable.
pub(super) fn aux_font_size(font_size: f32) -> f32 {
    font_size.max(MIN_AUX_FONT_SIZE)
}

/// Gap between the lone row's cells.
fn aux_column_gap(size: f32) -> f32 {
    (size * 0.5).max(4.0)
}

/// The sub-values' text, laid out at one font size. The big meter's fit
/// scales it to whatever size it is weighing rather than laying text out at
/// every candidate size, which would fill the font atlas with sizes never
/// drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AuxMetrics {
    /// A lone sub-value, whose size the reading's own ratios include.
    Row(AuxRow),
    Columns(AuxColumns),
}

/// The lone row's cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AuxRow {
    /// The size the cells were laid out at, floored as the grid floors it.
    pub(super) font_size: f32,
    pub(super) label_w: f32,
    pub(super) value_w: f32,
    /// Zero without a time: the row then has two cells, not three.
    pub(super) time_w: f32,
    pub(super) text_h: f32,
}

impl AuxMetrics {
    /// Lay the text out with a mode line at `font_size`; `None` when the
    /// measurement has no sub-values and nothing is drawn.
    pub(super) fn measure(
        ui: &Ui,
        cx: &ReadingCtx<'_>,
        m: &Measurement,
        font_size: f32,
    ) -> Option<Self> {
        let ReadingCtx { l10n, tc, .. } = *cx;
        let size = aux_font_size(font_size);
        let aux = match m.aux_values.as_slice() {
            [] => return None,
            [aux] => aux,
            _ => {
                let drawn = cx.aux.of(m);
                return Some(Self::Columns(AuxColumns::measure(ui, l10n, drawn, size)));
            }
        };
        let galley = |text: WidgetText| {
            text.into_galley(
                ui,
                Some(TextWrapMode::Extend),
                f32::INFINITY,
                TextStyle::Body,
            )
            .size()
        };
        let cells = aux_cells(ui, l10n, m, aux, size, tc);
        let label = galley(cells.label.into());
        let value = galley(cells.value.into());
        let time = cells.time.map_or(Vec2::ZERO, |t| galley(t.into()));
        Some(Self::Row(AuxRow {
            font_size: size,
            label_w: label.x,
            value_w: value.x,
            time_w: time.x,
            text_h: label.y.max(value.y).max(time.y),
        }))
    }

    /// The rows drawn with a mode line at `font_size` in `room` points of
    /// width.
    pub(super) fn rows_in(&self, font_size: f32, room: f32) -> usize {
        match self {
            Self::Row(_) => 1,
            Self::Columns(columns) => columns.rows_in(aux_font_size(font_size), room),
        }
    }

    /// The size of `rows` rows with a mode line at `font_size`. A lone row is
    /// an egui grid's, each cell at least `min_cell` (`interact_size`).
    pub(super) fn size(&self, rows: usize, font_size: f32, min_cell: Vec2) -> Vec2 {
        let size = aux_font_size(font_size);
        let row = match self {
            Self::Row(row) => row,
            Self::Columns(columns) => return columns.size(rows, size),
        };
        let k = size / row.font_size;
        let col = |w: f32| (w * k).max(min_cell.x);
        let (mut width, mut columns) = (col(row.label_w) + col(row.value_w), 2.0);
        if row.time_w > 0.0 {
            width += col(row.time_w);
            columns += 1.0;
        }
        width += (columns - 1.0) * aux_column_gap(size);
        vec2(width, (row.text_h * k).max(min_cell.y))
    }
}

/// How many rows the sub-values of `m`, all of them drawn, take under a
/// value at `value_size`, or under the compact reading where that is `None`,
/// in `room` points of width. Nothing is laid out for a lone one or none.
pub(crate) fn aux_rows_drawn(
    ui: &Ui,
    l10n: &Localizer,
    m: &Measurement,
    value_size: Option<f32>,
    room: f32,
) -> usize {
    match m.aux_values.len() {
        few @ 0..=1 => few,
        _ => {
            let size = aux_font_size(value_size.map_or(0.0, |size| size * MODE_SIZE_RATIO));
            AuxColumns::measure(ui, l10n, m, size).rows_in(size, room)
        }
    }
}

/// What [`show_sub_values`] drew.
#[derive(Default)]
pub(super) struct SubValues {
    /// One [`AuxRowRects`] per sub-value, which only tests read.
    pub(super) rects: Vec<AuxRowRects>,
    /// What the user asked of the controls beside or under them.
    pub(super) picked: Option<ReadoutPick>,
}

/// Render the sub-values: beneath the primary reading, or in their own column
/// beside it. Of several, the ones `cx.aux` leaves, with the pin at the right
/// edge of the first row or the line that shows the rest under them.
///
/// Draws nothing at all when the measurement has none, so single-display
/// meters keep the layout they had before sub-values existed.
///
/// `font_size` is the caller's mode-line size, floored at
/// [`MIN_AUX_FONT_SIZE`]. `rows` is how the caller laid them out, and `width`
/// that of the area they stand in: the reading's ([`width_under`]), or their
/// column beside the value. `id` is the rows' scope, used as it is rather
/// than mixed with the id of the `ui` it is drawn in: the beside layout nests
/// them deeper than the others do, and a grid under a new id spends a frame
/// sizing itself unseen, then keeps column widths from another size.
pub(super) fn show_sub_values(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    id: Id,
    m: &Measurement,
    font_size: f32,
    rows: AuxRows,
    width: f32,
) -> SubValues {
    let size = aux_font_size(font_size);
    let mut drawn = SubValues::default();
    match m.aux_values.as_slice() {
        [] => {}
        [aux] => drawn.rects.push(show_lone_row(ui, cx, id, m, aux, size)),
        _ => {
            let shown = cx.aux.of(m);
            let pin = cx.aux.pin_room(m);
            let right = ui.cursor().left() + width;
            if !shown.aux_values.is_empty() {
                let room = (width - pin).max(0.0);
                let show = |ui: &mut Ui, rows: Option<usize>, room: f32| {
                    let columns = show_aux_columns(ui, cx.l10n, id, shown, size, rows, room, cx.tc);
                    // With the rows, so that a screen reader moving to one out
                    // of view scrolls it in.
                    speak_rows(ui, cx, shown, &columns.rows);
                    columns
                };
                let mut columns = match rows {
                    AuxRows::Fewest => show(ui, None, room),
                    AuxRows::Whole(rows) => show(ui, Some(rows), room),
                    AuxRows::Cut(room) => show(ui, None, room),
                    AuxRows::Scrolled { rows, view, turn } => {
                        let row = AuxColumns::measure(ui, cx.l10n, shown, size)
                            .size(1, size)
                            .y;
                        let id = id.with(("scrolled", turn));
                        let step = row + AUX_ROW_GAP;
                        let (view, mut columns) =
                            show_scrolled(ui, cx.l10n, id, view, step, |ui| {
                                show(ui, Some(rows), view.x - BAR_ROOM)
                            });
                        // The pin stays at the first row in view.
                        columns.first_row = Rect::from_min_size(view.min, vec2(view.width(), row));
                        columns
                    }
                };
                drawn.rects = std::mem::take(&mut columns.rows);
                if pin > 0.0 {
                    drawn.picked = show_bare_pin(ui, cx, columns.first_row.with_max_x(right));
                }
            }
            if let Some(fold) = &cx.aux.fold {
                drawn.picked = show_fold_line(ui, cx, fold, size, width);
            }
        }
    }
    drawn
}

/// Give a screen reader an item over each row of `m` the spoken reading
/// leaves out, in the order drawn. Its id is the row's name's, so that the
/// reader's cursor keeps its place whatever the row shows.
fn speak_rows(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement, rows: &[AuxRowRects]) {
    if !crate::a11y::screen_reader_on(ui.ctx()) {
        return;
    }
    let context = live_region_context(Some(m));
    let rows = m.aux_values.iter().zip(rows).zip(&cx.aux.unspoken);
    for ((aux, (name, value)), _) in rows.filter(|(_, unspoken)| **unspoken) {
        crate::a11y::speak_item(
            ui,
            Id::unique(("sub_value", &aux.label)),
            name.union(*value),
            cx.state.announce,
            row_fingerprint(cx.l10n, m, aux),
            context,
            || row_label(cx.l10n, m, aux),
        );
    }
}

/// The width of the area under a value: up to the right edge of its column, or
/// of what the window shows of it.
pub(super) fn width_under(ui: &Ui) -> f32 {
    let left = ui.cursor().left();
    ui.available_width().min(ui.clip_rect().right() - left)
}

/// Draw a lone sub-value, `aux` of `m`, in a row of cells.
fn show_lone_row(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    id: Id,
    m: &Measurement,
    aux: &AuxValue,
    size: f32,
) -> AuxRowRects {
    let mut rects = (Rect::NOTHING, Rect::NOTHING);
    // Hidden from screen readers, as the reading's own labels are: the spoken
    // reading says the sub-values.
    let scope = ui.scope_builder(UiBuilder::new().scope_id(id), |ui| {
        Grid::new("aux_rows")
            .num_columns(3)
            .spacing([aux_column_gap(size), AUX_ROW_GAP])
            .show(ui, |ui| {
                let cells = aux_cells(ui, cx.l10n, m, aux, size, cx.tc);
                let label = ui.label(cells.label);
                let value = ui.label(cells.value);
                rects = (label.rect, value.rect);
                if let Some(time) = cells.time {
                    ui.label(time);
                }
                ui.end_row();
            });
    });
    crate::a11y::hide_from_screen_readers(ui, scope.response.id);
    rects
}

/// The id every layout gives the sub-value grid drawn into `ui`.
pub(super) fn aux_grid_id(ui: &Ui) -> Id {
    ui.scope_id().with("aux_rows")
}
