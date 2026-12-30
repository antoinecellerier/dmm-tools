//! How the big meter sizes its reading: the cached text ratios, the
//! candidate layouts and the pick between them.

use eframe::egui::{Ui, Vec2, vec2};

use super::aux_fold::FoldSize;
use super::aux_grid::{AuxMetrics, aux_font_size};
use super::{MODE_SIZE_RATIO, ReadingCtx, SEPARATOR_WIDTH, divider_gap};
use dmm_lib::measurement::Measurement;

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
/// weighed; a lone sub-value's row is in them.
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
}

/// Where the big meter puts the mode line and the sub-values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReadingLayout {
    /// Value, then the sub-value rows, then the mode line wrapped under them.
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
/// `avail`, with `content_coeff` points of content under it per point of
/// font: whichever layout gives the largest value wins, so there is no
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
    avail: Vec2,
    content_coeff: f32,
    ratios: &ReadingRatios,
    grid: Option<&GridFit>,
    last: Option<ReadingLayout>,
) -> (ReadingLayout, f32) {
    // The closed form, as the ratios are of the whole reading: with no
    // sub-values, or for the two-line layout with a lone one.
    let closed = |w: f32, h: f32| (avail.x / w).min(avail.y / (h + content_coeff));
    // The largest size at which the reading and the grid under it fit.
    let over = |grid: &GridFit, w: f32, h: f32| {
        largest_fitting_size(avail.x.max(avail.y), |s| {
            let room = avail.x - grid.pin;
            let g = grid.size(s, room);
            w * s <= avail.x
                && g.x <= room
                && (h + content_coeff) * s + g.y + grid.spacing_y <= avail.y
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
                let room = ReadingLayout::Beside.grid_room(avail, ratios, grid, s);
                let g = grid.size(s, room);
                ratios.row_w * s + grid.beside_extra_width(s, g.x) + grid.pin <= avail.x
                    && (ratios.row_h * s).max(g.y + grid.spacing_y) + content_coeff * s <= avail.y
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
            let (layout, size) = pick_layout(avail, 0.0, &line_ratios(), Some(&grid), None);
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
            let (layout, _) = pick_layout(avail, 0.0, &line_ratios(), Some(&grid), None);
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
                let (layout, size) = pick_layout(avail, content_coeff, &ratios, None, None);
                assert_ne!(layout, ReadingLayout::Beside, "{avail:?}");
                let last = Some(ReadingLayout::Beside);
                assert_eq!(
                    pick_layout(avail, content_coeff, &ratios, None, last),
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
        let pick = |avail, last| pick_layout(avail, 0.0, &ratios, Some(&grid), last);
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
}
