//! How the big meter sizes its reading: the cached text ratios, the
//! candidate layouts and the pick between them.

use eframe::egui::{Ui, Vec2, vec2};

use super::aux_fold::FoldSize;
use super::aux_grid::{AuxMetrics, aux_font_size};
use super::aux_scroll::BAR_ROOM;
use super::{
    BASE_READING_FONT_SIZE, MIN_AUX_FONT_SIZE, MIN_BIG_METER_FONT_SIZE, MODE_SIZE_RATIO,
    ReadingCtx, SEPARATOR_WIDTH, divider_gap,
};
use dmm_lib::measurement::Measurement;

/// The value's size at which the mode line and the sub-values have shrunk to
/// the smallest text there is. A window too small for them there keeps them at
/// it, and the sub-values scroll.
pub(super) const SCROLLS_UNDER: f32 = MIN_AUX_FONT_SIZE / MODE_SIZE_RATIO;

/// The value's size at which the buttons under a reading, 12 pt text at
/// [`BASE_READING_FONT_SIZE`], have shrunk to the smallest text there is.
pub(crate) const BUTTONS_STOP_AT: f32 = BASE_READING_FONT_SIZE * MIN_AUX_FONT_SIZE / 12.0;

/// Cached ratios of rendered reading dimensions to font size.
/// Used by `show_reading_large` to compute the optimal font size and
/// updated by the caller only on window resize (to avoid oscillation).
///
/// The two one-row layouts share the line — value, separator, mode — and
/// differ only in where the sub-value grid goes, under it or beside it. So
/// the cache holds the line alone, and the fit adds the grid, whose size it
/// works out from the text: either layout measures the line for both, and
/// the one not drawn is never judged by a stale guess. The two-line layout's
/// leave the sub-values' columns out too, whose number follows the size being
/// weighed; a lone sub-value's row is in them. Those of a reading drawn
/// smaller than [`SCROLLS_UNDER`], whose mode line no longer shrinks with it,
/// are the ones it would have at that size.
#[derive(Clone)]
pub struct ReadingRatios {
    /// Two-line layout: reading width / font_size.
    pub w: f32,
    /// Two-line layout: reading height / font_size.
    pub h: f32,
    /// One-row layouts: the line's width / font_size, without the grid.
    pub row_w: f32,
    /// One-row layouts: the line's height / font_size, the space under it
    /// included, without the grid.
    pub row_h: f32,
}

impl ReadingRatios {
    /// Whether a re-measure agrees with these within 2%: text snaps to
    /// pixels, so the ratios never repeat exactly.
    pub(crate) fn settled(&self, measured: &Self) -> bool {
        near(self.w, measured.w)
            && near(self.h, measured.h)
            && near(self.row_w, measured.row_w)
            && near(self.row_h, measured.row_h)
    }

    /// Whether a frame drew the reading larger than these, by more than a
    /// re-measure may differ and still be [`settled`](Self::settled).
    pub(crate) fn outgrown_by(&self, measured: &Self) -> bool {
        let larger = |cached: f32, drawn: f32| drawn > cached && !near(cached, drawn);
        larger(self.w, measured.w)
            || larger(self.h, measured.h)
            || larger(self.row_w, measured.row_w)
            || larger(self.row_h, measured.row_h)
    }

    /// Whether any of `measured` is larger than these at all: what taking
    /// the [`max`](Self::max) of the two would change.
    pub(crate) fn raised_by(&self, measured: &Self) -> bool {
        measured.w > self.w
            || measured.h > self.h
            || measured.row_w > self.row_w
            || measured.row_h > self.row_h
    }

    /// The larger of each ratio: a reading that size fits both measures.
    pub(crate) fn max(&self, other: &Self) -> Self {
        Self {
            w: self.w.max(other.w),
            h: self.h.max(other.h),
            row_w: self.row_w.max(other.row_w),
            row_h: self.row_h.max(other.row_h),
        }
    }
}

/// Whether two measures of one ratio agree within 2%.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.02 * a.abs().max(b.abs())
}

impl Default for ReadingRatios {
    fn default() -> Self {
        Self {
            w: 6.5,
            h: 1.8,
            row_w: 10.0,
            row_h: 1.0,
        }
    }
}

/// The cached measurements the big meter sizes its font from. One parameter
/// because the two are measured, cached and invalidated together, and the
/// solver needs both to arrive at a single font size.
pub struct ReadingFit<'a> {
    /// Total height of all content below the reading (buttons, stats, etc.)
    /// rendered at scale=1. The caller measures it once and passes it back
    /// in so the optimal scale can be computed.
    pub base_content_height: f32,
    pub ratios: &'a ReadingRatios,
    /// Whether the two are still guesses. The rows of several sub-values do not
    /// scroll then: what the guess leaves no room for may well fit once it is
    /// measured.
    pub guessed: bool,
    /// How far the button in the window's corner reaches into the space the
    /// reading is given, from its bottom right.
    pub button: Vec2,
    /// Whether it is there: the smallest windows have none.
    pub button_shown: bool,
}

/// The space the big meter has for the reading and what is under it.
#[derive(Clone, Copy)]
pub(super) struct Room {
    pub(super) avail: Vec2,
    /// The height under the reading, per point of the value's size.
    pub(super) content_coeff: f32,
    /// Whether the text stops shrinking at the smallest there is and the
    /// sub-values scroll, rather than all of it shrinking in proportion.
    pub(super) scrolls: bool,
    /// [`ReadingFit::button`], while the rows have to keep off it.
    pub(super) button: Option<Vec2>,
}

impl Room {
    /// The height of what is under a reading whose value is `value_size`.
    pub(super) fn content(&self, value_size: f32) -> f32 {
        let stop = if self.scrolls { BUTTONS_STOP_AT } else { 0.0 };
        self.content_coeff * value_size.max(stop)
    }

    /// What is left for a grid drawn under `above` points of reading, over
    /// `content` points of what follows, `pin` of the width being the pin's.
    pub(super) fn under(&self, above: f32, content: f32, pin: f32) -> GridSpace {
        GridSpace {
            width: self.avail.x - pin,
            height: self.avail.y,
            taken: above + content,
            button: self.button.map(|b| self.avail - b - vec2(0.0, above)),
        }
    }

    /// The same under a reading `ratio` points tall per point of `value_size`.
    pub(super) fn under_lines(&self, ratio: f32, value_size: f32, pin: f32) -> GridSpace {
        let stop = if self.scrolls { BUTTONS_STOP_AT } else { 0.0 };
        let per_size = self.content_coeff * (stop / value_size).max(1.0);
        GridSpace {
            taken: (ratio + per_size) * value_size,
            ..self.under(ratio * value_size, 0.0, pin)
        }
    }
}

/// The space a grid has, its gap to what is under it included.
#[derive(Clone, Copy)]
pub(super) struct GridSpace {
    pub(super) width: f32,
    pub(super) height: f32,
    /// What the rest takes of that height.
    pub(super) taken: f32,
    /// Where the corner button's top left is, from the grid's own.
    pub(super) button: Option<Vec2>,
}

/// How the sub-values are laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum AuxRows {
    /// In as few rows as the width allows.
    Fewest,
    Whole(usize),
    /// In one column this wide, its names cut short.
    Cut(f32),
    /// In more rows than there is room for, scrolling in `view`. Another
    /// `turn` starts at the top again.
    Scrolled {
        rows: usize,
        view: Vec2,
        turn: u32,
    },
}

/// Where the big meter puts the mode line and the sub-values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReadingLayout {
    /// Value, then the mode line wrapped under it, then the sub-value rows.
    TwoLine,
    /// Value │ mode on one line, the sub-value rows under it.
    Below,
    /// Value │ sub-values │ mode, all on one row.
    Beside,
}

impl ReadingLayout {
    /// The width the sub-values have in this layout, `value_size` the
    /// value's: the window's, or what the line leaves of it beside the value,
    /// less the pin's.
    pub(super) fn grid_room(
        self,
        avail: Vec2,
        ratios: &ReadingRatios,
        grid: &GridFit,
        value_size: f32,
    ) -> f32 {
        let width = match self {
            Self::TwoLine | Self::Below => avail.x,
            Self::Beside => {
                avail.x - ratios.row_w * value_size - grid.beside_extra_width(value_size, 0.0)
            }
        };
        width - grid.pin
    }
}

/// The sub-value grid as the fit weighs it: its text, laid out once, the
/// controls that fold it, and the pixel spacing egui puts around it.
pub(super) struct GridFit {
    pub(super) metrics: AuxMetrics,
    /// The line under the values, when some are folded or unfolded.
    pub(super) fold: Option<FoldSize>,
    /// The width the pin takes right of the values, in points at any size.
    pub(super) pin: f32,
    /// egui's `interact_size`, the floor under every cell of a lone row.
    pub(super) min_cell: Vec2,
    /// egui's vertical `item_spacing`, left under the grid as under any
    /// widget.
    pub(super) spacing_y: f32,
    /// Whether the mode line carries selectors, which space its dividers
    /// wider ([`divider_gap`]).
    pub(super) selectors: bool,
}

impl GridFit {
    /// The grid of `m`'s sub-values, laid out beside or under a value at
    /// `value_size`; `None` when it has none.
    pub(super) fn measure(
        ui: &Ui,
        cx: &ReadingCtx<'_>,
        m: &Measurement,
        value_size: f32,
    ) -> Option<Self> {
        let mode_size = value_size * MODE_SIZE_RATIO;
        Some(Self {
            metrics: AuxMetrics::measure(ui, cx, m, mode_size)?,
            fold: FoldSize::measure(ui, cx, aux_font_size(mode_size)),
            pin: cx.aux.pin_room(m),
            min_cell: ui.spacing().interact_size,
            spacing_y: ui.spacing().item_spacing.y,
            selectors: cx.choices.any_offered(),
        })
    }

    /// The rows the grid has in `room` points of width, beside or under a
    /// value at `value_size`.
    pub(super) fn rows(&self, value_size: f32, room: f32) -> usize {
        self.metrics.rows_in(value_size * MODE_SIZE_RATIO, room)
    }

    /// The grid's size with those rows.
    pub(super) fn size(&self, value_size: f32, room: f32) -> Vec2 {
        self.size_of(self.rows(value_size, room), value_size)
    }

    /// The fewest rows that fit `space` whole and off the corner's button.
    /// Every number of rows is tried, so that a larger value never fits where
    /// a smaller one does not.
    pub(super) fn rows_within(&self, value_size: f32, space: &GridSpace) -> Option<usize> {
        let count = match &self.metrics {
            AuxMetrics::Row(_) => 1,
            AuxMetrics::Columns(columns) => columns.count(),
        };
        let clear = |rows: usize| match (&self.metrics, space.button) {
            (AuxMetrics::Columns(columns), Some(button)) => {
                columns.clear_of(rows, aux_font_size(value_size * MODE_SIZE_RATIO), button)
            }
            _ => true,
        };
        (count.min(1)..=count).find(|&rows| {
            let size = self.size_of(rows, value_size);
            size.x <= space.width
                && space.taken + size.y + self.spacing_y <= space.height
                && clear(rows)
        })
    }

    /// How the grid is laid out in `space` at the smallest text: whole if it
    /// fits, else in the view it scrolls in. It comes from the widths the rows
    /// keep and from the space alone, so what the rows show changes it once at
    /// most. The bar's width is taken from the rows only once they scroll, and
    /// narrower rows are no fewer, so there is no size at which one answer
    /// calls for the other.
    pub(super) fn arrange(&self, space: &GridSpace, turn: u32) -> AuxRows {
        let AuxMetrics::Columns(columns) = &self.metrics else {
            return AuxRows::Whole(1);
        };
        if let Some(rows) = self.rows_within(SCROLLS_UNDER, space) {
            return AuxRows::Whole(rows);
        }
        let size = MIN_AUX_FONT_SIZE;
        let height = |rows: usize| columns.size(rows, size).y;
        let below = self.fold_height() + self.spacing_y;
        let mut view = vec2(space.width, space.height - space.taken - below);
        // Beside the corner's button, or over it where the names would be cut
        // short for it and rows are left all the same.
        if let Some(button) = space.button.filter(|b| view.y > b.y && view.x > b.x) {
            let whole = columns.widest(size) + BAR_ROOM <= button.x;
            if whole || button.y < height(2) {
                view.x = button.x;
            } else {
                view.y = button.y;
            }
        }
        // A window can be a frame or two below the smallest it is asked to be.
        view = view.max(vec2(BAR_ROOM, height(1)));
        let rows = columns.rows_in(size, view.x - BAR_ROOM);
        if height(rows) <= view.y {
            // It is their width that did not fit.
            return AuxRows::Cut(view.x);
        }
        AuxRows::Scrolled { rows, view, turn }
    }

    /// The size of the grid laid out that way, without the pin.
    pub(super) fn arranged_size(&self, rows: AuxRows, value_size: f32) -> Vec2 {
        match rows {
            AuxRows::Fewest => self.size_of(1, value_size),
            AuxRows::Whole(rows) => self.size_of(rows, value_size),
            AuxRows::Cut(width) => {
                let count = self.metrics.rows_in(value_size * MODE_SIZE_RATIO, 0.0);
                vec2(width, self.size_of(count, value_size).y)
            }
            AuxRows::Scrolled { view, .. } => view + vec2(0.0, self.fold_height()),
        }
    }

    /// How many sub-values are in view, laid out that way.
    fn in_view(&self, rows: AuxRows) -> usize {
        let AuxMetrics::Columns(columns) = &self.metrics else {
            return 1;
        };
        match rows {
            AuxRows::Fewest | AuxRows::Whole(_) | AuxRows::Cut(_) => columns.count(),
            AuxRows::Scrolled { rows, view, .. } => {
                let whole =
                    (1..=rows).take_while(|r| columns.size(*r, MIN_AUX_FONT_SIZE).y <= view.y);
                (whole.count() * columns.count().div_ceil(rows)).min(columns.count())
            }
        }
    }

    /// The fold line and the gap over it at the smallest text.
    fn fold_height(&self) -> f32 {
        let line = self.fold.as_ref().map(|fold| fold.at(MIN_AUX_FONT_SIZE).y);
        line.map_or(0.0, |line| self.spacing_y + line)
    }

    /// The least a grid takes at the smallest text: one row, its names whole,
    /// the line under it, the pin and, where the others scroll, their `bar`.
    pub(super) fn least(&self, bar: f32) -> Vec2 {
        let AuxMetrics::Columns(columns) = &self.metrics else {
            // A lone sub-value never scrolls.
            return Vec2::ZERO;
        };
        let row_h = columns.size(1, MIN_AUX_FONT_SIZE).y;
        let bar = if columns.count() > 1 { bar } else { 0.0 };
        let fold = self.fold.as_ref();
        let fold_w = fold.map_or(0.0, |fold| fold.at(MIN_AUX_FONT_SIZE).x);
        vec2(
            (columns.widest(MIN_AUX_FONT_SIZE) + bar).max(fold_w) + self.pin,
            row_h + self.fold_height() + self.spacing_y,
        )
    }

    /// The size of `rows` rows and the line under them, without the pin.
    pub(super) fn size_of(&self, rows: usize, value_size: f32) -> Vec2 {
        let mode_size = value_size * MODE_SIZE_RATIO;
        let values = self.metrics.size(rows, mode_size, self.min_cell);
        let Some(fold) = &self.fold else {
            return values;
        };
        let line = fold.at(aux_font_size(mode_size));
        let gap = if values.y > 0.0 { self.spacing_y } else { 0.0 };
        vec2(values.x.max(line.x), values.y + gap + line.y)
    }

    /// What the beside layout adds to the line's width at `value_size` for a
    /// grid `grid_width` wide, without the pin.
    pub(super) fn beside_extra_width(&self, value_size: f32, grid_width: f32) -> f32 {
        let gap = divider_gap(value_size * MODE_SIZE_RATIO, self.selectors);
        beside_extra_width(grid_width, gap)
    }
}

/// What the beside layout adds to the line's width, for a grid `grid_width`
/// wide and `gap` either side of a divider: the grid, a second separator, and
/// the spacing either side of it. The fit adds it to the line, for the grid
/// its text measures, and the layout takes it off the row it drew, for the
/// grid as drawn there; on a still reading the two agree.
pub(super) fn beside_extra_width(grid_width: f32, gap: f32) -> f32 {
    grid_width + SEPARATOR_WIDTH + 2.0 * gap
}

/// The largest font size at which `fits` holds, searched up to `limit`; 0
/// when even the smallest does not fit. `fits` must grow monotonically
/// stricter with the size, as every layout's extent does.
pub(super) fn largest_fitting_size(limit: f32, fits: impl Fn(f32) -> bool) -> f32 {
    let (mut lo, mut hi) = (0.0_f32, limit.max(1.0));
    if fits(hi) {
        return hi;
    }
    // Forty halvings take any window's range well under a hundredth of a
    // point, far below what a pixel shows.
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Pick the big meter's layout and value font size for a reading in
/// `room`: whichever layout gives the largest value wins, so there is no
/// width breakpoint. `grid` is `None` when there are no sub-values, and
/// then the beside layout is no different from the below one and is never
/// offered.
///
/// Beside has to beat the others outright: at a tie the below layout, which
/// predates it, keeps the picture it always drew.
///
/// `last` is the layout drawn the frame before. With sub-values the choice
/// is weighed every frame from their live text, so a timestamp growing a
/// digit or a value turning to OL near the boundary would otherwise flip the
/// whole reading back and forth; the last layout stays until another beats
/// it by [`LAYOUT_SWITCH_MARGIN`]. Without sub-values the choice comes from
/// the cached ratios alone, which move only on a re-measure, and `last` is
/// ignored.
pub(super) fn pick_layout(
    room: &Room,
    ratios: &ReadingRatios,
    grid: Option<&GridFit>,
    last: Option<ReadingLayout>,
) -> (ReadingLayout, f32) {
    let Room {
        avail,
        content_coeff,
        ..
    } = *room;
    // The closed form, as the ratios are of the whole reading: with no
    // sub-values, or for the two-line layout with a lone one.
    let closed = |w: f32, h: f32| (avail.x / w).min(avail.y / (h + content_coeff));
    // The largest size at which the reading and the grid under it fit.
    let over = |grid: &GridFit, w: f32, h: f32| {
        largest_fitting_size(avail.x.max(avail.y), |s| {
            let space = room.under_lines(h, s, grid.pin);
            w * s <= avail.x && grid.rows_within(s, &space).is_some()
        })
    };
    let two_line = match grid {
        Some(grid) if matches!(grid.metrics, AuxMetrics::Columns(_)) => {
            over(grid, ratios.w, ratios.h)
        }
        _ => closed(ratios.w, ratios.h),
    };
    let (below, beside) = match grid {
        None => (closed(ratios.row_w, ratios.row_h), 0.0),
        Some(grid) => {
            let below = over(grid, ratios.row_w, ratios.row_h);
            let beside = largest_fitting_size(avail.x.max(avail.y), |s| {
                let width = ReadingLayout::Beside.grid_room(avail, ratios, grid, s);
                let g = grid.size(s, width);
                ratios.row_w * s + grid.beside_extra_width(s, g.x) + grid.pin <= avail.x
                    && (ratios.row_h * s).max(g.y + grid.spacing_y) + room.content(s) <= avail.y
            });
            (below, beside)
        }
    };
    let (layout, size) = if below >= two_line {
        (ReadingLayout::Below, below)
    } else {
        (ReadingLayout::TwoLine, two_line)
    };
    let best = if beside > size {
        (ReadingLayout::Beside, beside)
    } else {
        (layout, size)
    };
    let kept = last.filter(|_| grid.is_some()).map(|last| {
        let size = match last {
            ReadingLayout::TwoLine => two_line,
            ReadingLayout::Below => below,
            ReadingLayout::Beside => beside,
        };
        (last, size)
    });
    match kept {
        Some((last, size)) if size > 0.0 && best.1 <= size * (1.0 + LAYOUT_SWITCH_MARGIN) => {
            (last, size)
        }
        _ => best,
    }
}

/// [`pick_layout`] for a reading with several sub-values in a `room` too small
/// for all of it at [`SCROLLS_UNDER`]: the mode line, the sub-values and what
/// is under them keep the smallest text, and the value gives way only until
/// one row fits, the rest scrolling. Of the layouts with the largest value,
/// the one with the most sub-values in view.
///
/// `value` is the size of the value and the gap under it, by its font size.
pub(super) fn pick_scrolled(
    room: &Room,
    lines: &SmallLines,
    grid: &GridFit,
    value: &dyn Fn(f32) -> Vec2,
) -> (ReadingLayout, f32) {
    let content = room.content(0.0);
    let fits = |layout: ReadingLayout, s: f32| {
        let least = lines.least(layout, grid, value(s));
        least.x <= room.avail.x && least.y + content <= room.avail.y
    };
    let size = |layout| {
        let size = largest_fitting_size(SCROLLS_UNDER, |s| fits(layout, s));
        size.clamp(MIN_BIG_METER_FONT_SIZE, SCROLLS_UNDER)
    };
    let in_view = |layout: ReadingLayout, s: f32| {
        grid.in_view(grid.arrange(&lines.space(layout, room, grid, value(s)), 0))
    };
    let mut best = (ReadingLayout::TwoLine, size(ReadingLayout::TwoLine));
    for layout in [ReadingLayout::Below, ReadingLayout::Beside] {
        let s = size(layout);
        if !fits(layout, s) {
            continue;
        }
        let larger = s > best.1 + 0.1;
        let level = (s - best.1).abs() <= 0.1;
        if larger || level && in_view(layout, s) > in_view(best.0, best.1) {
            best = (layout, s);
        }
    }
    best
}

/// The mode line at the smallest text, which stays as large while the value
/// shrinks on.
pub(super) struct SmallLines {
    /// What it adds to the value's width beside it, the divider included.
    beside_w: f32,
    /// Its height there, the space under it included.
    row_h: f32,
    /// What it adds to the value's height under it.
    under_h: f32,
}

impl SmallLines {
    /// From the ratios under a value, `at` its size at [`SCROLLS_UNDER`], and
    /// from the text `beside` one, which may never have been drawn there.
    pub(super) fn of(ratios: &ReadingRatios, at: Vec2, beside: Vec2) -> Self {
        Self {
            beside_w: beside.x,
            row_h: beside.y,
            under_h: (ratios.h * SCROLLS_UNDER - at.y).max(0.0),
        }
    }

    /// The size of the lines over the grid, or beside it, for a value whose
    /// own is `value`.
    fn above(&self, layout: ReadingLayout, value: Vec2) -> Vec2 {
        match layout {
            ReadingLayout::TwoLine => value + vec2(0.0, self.under_h),
            _ => vec2(value.x + self.beside_w, value.y.max(self.row_h)),
        }
    }

    /// The least room those and one row of `grid` take, the others scrolling.
    pub(super) fn least(&self, layout: ReadingLayout, grid: &GridFit, value: Vec2) -> Vec2 {
        let (above, row) = (self.above(layout, value), grid.least(BAR_ROOM));
        match layout {
            ReadingLayout::Beside => vec2(
                above.x + grid.beside_extra_width(SCROLLS_UNDER, row.x),
                above.y.max(row.y),
            ),
            _ => vec2(above.x, above.y + row.y),
        }
    }

    /// The space those leave the grid.
    pub(super) fn space(
        &self,
        layout: ReadingLayout,
        room: &Room,
        grid: &GridFit,
        value: Vec2,
    ) -> GridSpace {
        let above = self.above(layout, value);
        let content = room.content(0.0);
        if layout == ReadingLayout::Beside {
            let extra = grid.beside_extra_width(SCROLLS_UNDER, grid.pin);
            // The mode line stands between it and the button.
            return GridSpace {
                width: room.avail.x - above.x - extra,
                height: room.avail.y,
                taken: content,
                button: None,
            };
        }
        room.under(above.y, content, grid.pin)
    }

    /// The ratios the lines `drawn` under [`SCROLLS_UNDER`] would have there:
    /// the value is `now` in size, and would be `at`.
    pub(super) fn ratios_at(layout: ReadingLayout, drawn: Vec2, now: Vec2, at: Vec2) -> Vec2 {
        let there = match layout {
            ReadingLayout::TwoLine => vec2(drawn.x.max(at.x), drawn.y - now.y + at.y),
            _ => vec2(drawn.x - now.x + at.x, drawn.y.max(at.y)),
        };
        there / SCROLLS_UNDER
    }
}

/// How much larger another layout must make the value before the big meter
/// leaves the one it drew last; see [`pick_layout`].
const LAYOUT_SWITCH_MARGIN: f32 = 0.02;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::BASE_READING_FONT_SIZE;
    use crate::display::aux_columns::AuxColumns;
    use eframe::egui::vec2;

    /// Two T1/T2-sized sub-values, as `GridFit` sees them at the side
    /// panel's size: a 2-row grid about 120 px wide and 40 tall there.
    fn two_row_grid() -> GridFit {
        GridFit {
            metrics: AuxMetrics::Columns(AuxColumns::of_rows(
                2,
                BASE_READING_FONT_SIZE * MODE_SIZE_RATIO,
                18.0,
                80.0,
            )),
            fold: None,
            pin: 0.0,
            min_cell: vec2(40.0, 18.0),
            spacing_y: 3.0,
            selectors: true,
        }
    }

    fn room(avail: Vec2, content_coeff: f32) -> Room {
        Room {
            avail,
            content_coeff,
            scrolls: true,
            button: None,
        }
    }

    /// A value │ mode line about seven value-widths long, as measured.
    fn line_ratios() -> ReadingRatios {
        ReadingRatios {
            w: 6.5,
            h: 1.8,
            row_w: 7.0,
            row_h: 1.2,
        }
    }

    /// A wide, short window is the one the rows under the value starve of
    /// height: the sub-values move beside it, and the value grows.
    #[test]
    fn a_wide_short_window_puts_the_sub_values_beside_the_value() {
        let grid = two_row_grid();
        for avail in [vec2(1998.0, 275.0), vec2(1200.0, 200.0)] {
            let (layout, size) = pick_layout(&room(avail, 0.0), &line_ratios(), Some(&grid), None);
            assert_eq!(layout, ReadingLayout::Beside, "{avail:?}");
            // And what it picked fits.
            let room = layout.grid_room(avail, &line_ratios(), &grid, size);
            let g = grid.size(size, room);
            let width = line_ratios().row_w * size + grid.beside_extra_width(size, g.x);
            assert!(
                width <= avail.x + 0.01,
                "{avail:?}: {width} px wide at {size}"
            );
            let height = (line_ratios().row_h * size).max(g.y + grid.spacing_y);
            assert!(
                height <= avail.y + 0.01,
                "{avail:?}: {height} px tall at {size}"
            );
        }
    }

    /// Where width is what runs out first, a third column only costs size:
    /// a narrow or tall window keeps the rows under the value.
    #[test]
    fn a_narrow_or_tall_window_keeps_the_sub_values_under_the_value() {
        let grid = two_row_grid();
        for avail in [vec2(420.0, 170.0), vec2(900.0, 640.0), vec2(1998.0, 1400.0)] {
            let (layout, _) = pick_layout(&room(avail, 0.0), &line_ratios(), Some(&grid), None);
            assert_ne!(layout, ReadingLayout::Beside, "{avail:?}");
        }
    }

    /// With no sub-values the beside layout is the below one, and is never
    /// picked; the choice and size are the closed form the big meter has
    /// always used.
    #[test]
    fn a_reading_without_sub_values_never_goes_beside() {
        let ratios = line_ratios();
        for avail in [vec2(1998.0, 275.0), vec2(420.0, 170.0), vec2(900.0, 640.0)] {
            for content_coeff in [0.0, 2.5] {
                let (layout, size) = pick_layout(&room(avail, content_coeff), &ratios, None, None);
                assert_ne!(layout, ReadingLayout::Beside, "{avail:?}");
                let last = Some(ReadingLayout::Beside);
                assert_eq!(
                    pick_layout(&room(avail, content_coeff), &ratios, None, last),
                    (layout, size),
                    "{avail:?}: a last layout moved a reading with no sub-values"
                );
                let two_line = (avail.x / ratios.w).min(avail.y / (ratios.h + content_coeff));
                let below = (avail.x / ratios.row_w).min(avail.y / (ratios.row_h + content_coeff));
                assert_eq!(size, two_line.max(below), "{avail:?}");
            }
        }
    }

    /// Near the boundary the layout drawn last stays, unless another makes
    /// the value clearly larger: with sub-values the choice is weighed every
    /// frame, and a timestamp growing a digit must not flip the reading.
    #[test]
    fn the_last_layout_stays_until_another_clearly_wins() {
        let grid = two_row_grid();
        let ratios = line_ratios();
        let pick = |avail, last| pick_layout(&room(avail, 0.0), &ratios, Some(&grid), last);
        // Grow the height until beside stops winning: one pixel short of
        // that, it wins by a hair over the layout that takes over.
        let mut avail = vec2(1200.0, 100.0);
        while pick(avail, None).0 == ReadingLayout::Beside {
            avail.y += 1.0;
        }
        let (other, _) = pick(avail, None);
        avail.y -= 1.0;
        assert_eq!(pick(avail, None).0, ReadingLayout::Beside);
        assert_eq!(
            pick(avail, Some(other)).0,
            other,
            "a marginal gain flipped the layout from {other:?}"
        );
        // A window where beside wins outright switches straight away.
        assert_eq!(
            pick(vec2(1998.0, 275.0), Some(ReadingLayout::Below)).0,
            ReadingLayout::Beside
        );
    }

    /// At any size, every height to the point, with and without a corner
    /// button: rows that scroll are taller than their view, which is at least
    /// a row tall and off the button, and more room never sends whole rows
    /// back to scrolling.
    #[test]
    fn rows_scroll_only_where_they_do_not_fit() {
        for button in [None, Some(vec2(40.0, 30.0))] {
            for count in [2, 15] {
                let mut grid = two_row_grid();
                let size = BASE_READING_FONT_SIZE * MODE_SIZE_RATIO;
                let columns = AuxColumns::of_rows(count, size, 72.0, 80.0);
                let row = columns.size(1, MIN_AUX_FONT_SIZE).y;
                grid.metrics = AuxMetrics::Columns(columns);
                let mut scrolled = 0;
                for w in (160..460).step_by(17) {
                    let mut whole = false;
                    for h in 20..260 {
                        let mut room = room(vec2(w as f32, h as f32), 0.0);
                        room.button = button;
                        let space = room.under(0.0, 0.0, 0.0);
                        let AuxRows::Scrolled { rows, view, .. } = grid.arrange(&space, 0) else {
                            whole = true;
                            continue;
                        };
                        scrolled += 1;
                        assert!(!whole, "{count} at {w}x{h}: whole with less height");
                        let AuxMetrics::Columns(columns) = &grid.metrics else {
                            unreachable!()
                        };
                        assert!(columns.size(rows, MIN_AUX_FONT_SIZE).y > view.y);
                        assert!(view.y >= row, "{count} at {w}x{h}: {view}");
                        let clear = space.button.is_none_or(|b| view.x <= b.x || view.y <= b.y);
                        assert!(clear || view.y == row, "{count} at {w}x{h}: {view}");
                    }
                    assert!(whole, "{count} at {w}: never whole");
                }
                assert!(scrolled > 0, "{count}");
            }
        }
    }
}
