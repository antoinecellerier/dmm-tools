//! Two sub-values or more, in columns: as many as fit by the width of what
//! they hold, filled top to bottom and then left to right. A row is its name,
//! with its time beside it, and its value, right-aligned, with its unit.
//!
//! The columns stay where they are while the values change. A cell's width
//! comes from the characters its row keeps room for, a digit being as wide as
//! any other in the reading's font, never from the text of the moment: room
//! for seven digits, signs and points, for the longest value and unit the row
//! has shown since the mode or the rows drawn last changed, and for a time in
//! minutes, with one more digit from ten minutes on. A row therefore only
//! ever gets wider, and what it shows can cost a column once but never win it
//! back and lose it again.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use dmm_lib::measurement::{AuxValue, Elapsed, MeasuredValue, Measurement, duration_str};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use eframe::egui::emath::GuiRounding as _;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    Align, Color32, Context, FontId, Id, Label, Layout, Rect, Sense, Ui, UiBuilder, Vec2, pos2,
    vec2,
};

use super::MIN_AUX_FONT_SIZE;
use super::aux_grid::{
    AUX_ROW_GAP, AUX_VALUE_WIDTH, AuxRowRects, UNIT_GAP, aux_color, aux_font_size, value_job,
};
use super::text::aux_with_times;
use crate::theme::ThemeColors;

/// What a row shows when the meter stopped sending its value: several dashes,
/// as one is easily missed at the smallest text size.
pub(crate) const DASHES: &str = "---";

/// Size of a row's time relative to its name.
const TIME_SIZE_RATIO: f32 = 0.8;

/// The gaps of a row and between columns, for text at `size`.
fn name_gap(size: f32) -> f32 {
    // Small, as the value's first place is the sign's and mostly empty.
    0.35 * size
}
fn time_gap(size: f32) -> f32 {
    0.3 * size
}
fn column_gap(size: f32) -> f32 {
    size
}

fn time_font(size: f32) -> FontId {
    FontId::proportional(aux_font_size(size * TIME_SIZE_RATIO))
}

/// A time beside its value's name: a moment behind an `@`, a span alone.
pub(super) fn time_text(time: Elapsed) -> String {
    let duration = duration_str(time.secs());
    match time {
        Elapsed::At(_) => format!("@{duration}"),
        Elapsed::Over(_) => duration,
    }
}

/// What one row keeps room for, in characters so that it holds at every text
/// size.
#[derive(Clone, Copy, Default)]
pub(super) struct RowRoom {
    value: usize,
    pub(super) unit: usize,
    /// The longest time the row has shown.
    time: Option<Elapsed>,
}

/// The rooms of a reading's rows, kept from frame to frame.
#[derive(Clone)]
struct KeptRooms {
    /// The mode and the rows' names they were gathered under.
    mode: u64,
    names: u64,
    rows: Vec<RowRoom>,
}

/// How many sets of rows of one mode are kept: all of them, which decide
/// whether they fit, and the ones drawn while the rest are folded.
const KEPT_SETS: usize = 2;

/// The room each row of `m` keeps, widened to what it shows now. One set for
/// the window, whichever layout draws the reading.
pub(super) fn row_rooms(ctx: &Context, m: &Measurement) -> Vec<RowRoom> {
    let hash = |add: &dyn Fn(&mut std::hash::DefaultHasher)| {
        let mut h = std::hash::DefaultHasher::new();
        add(&mut h);
        h.finish()
    };
    let mode = hash(&|h| m.mode.hash(h));
    let names = hash(&|h| m.aux_values.iter().for_each(|aux| aux.label.hash(h)));
    ctx.data_mut(|d| {
        let sets: &mut Vec<KeptRooms> = d.get_temp_mut_or_default(Id::unique("aux_row_rooms"));
        sets.retain(|set| set.mode == mode);
        // The set asked for goes last, so the first is the one to drop.
        let mut kept = match sets.iter().position(|set| set.names == names) {
            Some(at) => sets.remove(at),
            None => KeptRooms {
                mode,
                names,
                rows: vec![RowRoom::default(); m.aux_values.len()],
            },
        };
        for (room, (aux, time)) in kept.rows.iter_mut().zip(aux_with_times(m)) {
            let (value, unit) = shown(aux, &m.unit);
            room.value = room.value.max(value.chars().count()).max(AUX_VALUE_WIDTH);
            room.unit = room.unit.max(unit.chars().count());
            room.time = match (room.time, time) {
                (Some(kept), Some(time)) if kept.secs() >= time.secs() => Some(kept),
                (kept, time) => time.or(kept),
            };
        }
        let rows = kept.rows.clone();
        sets.push(kept);
        if sets.len() > KEPT_SETS {
            sets.remove(0);
        }
        rows
    })
}

/// The value and unit a row draws: dashes, and no unit, for a value the
/// meter did not send.
fn shown<'a>(aux: &'a AuxValue, main_unit: &'a str) -> (Cow<'a, str>, &'a str) {
    match aux.value {
        MeasuredValue::Absent => (DASHES.into(), ""),
        _ => (aux.value_str(), aux.unit_or(main_unit)),
    }
}

/// The widths of one row's cells, or the widest of a column's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Widths {
    /// The name, its time included.
    name: f32,
    value: f32,
    /// The unit with the gap before it; zero for none.
    unit: f32,
}

impl Widths {
    fn max(self, other: Self) -> Self {
        Self {
            name: self.name.max(other.name),
            value: self.value.max(other.value),
            unit: self.unit.max(other.unit),
        }
    }

    fn total(self, size: f32) -> f32 {
        self.name + name_gap(size) + self.value + self.unit
    }
}

/// The rows' cells measured at one text size. The big meter's fit scales
/// them to the sizes it weighs, as it does the single row's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuxColumns {
    font_size: f32,
    rows: Vec<Widths>,
    text_h: f32,
    /// What is left of a row under its digits.
    under_digits: f32,
    /// The width of a digit.
    digit_w: f32,
}

impl AuxColumns {
    /// Lay the names out at `size`: the rows drawn of a reading with two
    /// sub-values or more, which can be a single one of them, or none.
    pub(super) fn measure(ui: &Ui, l10n: &Localizer, m: &Measurement, size: f32) -> Self {
        let galley = |text: &str, font: FontId| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        };
        let digits = galley("0000000000", FontId::monospace(size));
        let digit_w = digits.size().x / 10.0;
        let mut text_h = digits.size().y;
        let rows = row_rooms(ui.ctx(), m)
            .into_iter()
            .zip(&m.aux_values)
            .map(|(room, aux)| {
                let name = galley(
                    &l10n.label(TextKind::Aux, &aux.label),
                    FontId::proportional(size),
                )
                .size();
                text_h = text_h.max(name.y);
                let time_w = room.time.map_or(0.0, |longest| {
                    // Minutes from the start, so that the first one passing
                    // moves nothing.
                    let slots: &[u32] = match longest.secs() {
                        0..600 => &[599],
                        _ => &[3599, 36_000],
                    };
                    let widest = slots
                        .iter()
                        .map(|secs| {
                            let slot = match longest {
                                Elapsed::At(_) => Elapsed::At(*secs),
                                Elapsed::Over(_) => Elapsed::Over(*secs),
                            };
                            galley(&time_text(slot), time_font(size)).size().x
                        })
                        .fold(0.0, f32::max);
                    time_gap(size) + widest
                });
                Widths {
                    name: name.x + time_w,
                    value: room.value as f32 * digit_w,
                    unit: if room.unit == 0 {
                        0.0
                    } else {
                        UNIT_GAP + room.unit as f32 * digit_w
                    },
                }
            })
            .collect();
        Self {
            font_size: size,
            rows,
            text_h,
            // Centred in their row.
            under_digits: (text_h + digits.size().y) / 2.0 - digits.mesh_bounds.bottom(),
            digit_w,
        }
    }

    /// `rows` rows alike, `name` and `value` points wide at `size`.
    #[cfg(test)]
    pub(super) fn of_rows(rows: usize, size: f32, name: f32, value: f32) -> Self {
        Self {
            font_size: size,
            rows: vec![
                Widths {
                    name,
                    value,
                    unit: 0.0,
                };
                rows
            ],
            text_h: 1.25 * size,
            under_digits: 0.0,
            digit_w: 0.6 * size,
        }
    }

    /// The columns' widths with `rows` rows in each.
    fn columns(&self, rows: usize) -> impl Iterator<Item = Widths> + '_ {
        self.rows
            .chunks(rows.max(1))
            .map(|c| c.iter().copied().fold(Widths::default(), Widths::max))
    }

    fn width(&self, rows: usize, size: f32) -> f32 {
        let (mut width, mut gap) = (0.0, 0.0);
        for column in self.columns(rows) {
            width += gap + column.total(self.font_size);
            gap = column_gap(self.font_size);
        }
        width * size / self.font_size
    }

    /// How many sub-values there are.
    pub(super) fn count(&self) -> usize {
        self.rows.len()
    }

    /// The width of all of them in one column at `size`.
    pub(super) fn widest(&self, size: f32) -> f32 {
        self.width(self.rows.len(), size)
    }

    /// Whether `rows` rows at `size` keep off all that is right of `corner.x`
    /// and under `corner.y`, from the first row's top left. Each to the end of
    /// its own unit, as one without leaves room its column has for the others',
    /// and down to its baseline, as no figure or unit hangs under it.
    pub(super) fn clear_of(&self, rows: usize, size: f32, corner: Vec2) -> bool {
        let k = size / self.font_size;
        // Texts take whole pixels, which adds up over many rows.
        let row = (self.text_h * k).ceil() + AUX_ROW_GAP;
        let mut left = 0.0;
        self.columns(rows)
            .zip(self.rows.chunks(rows.max(1)))
            .all(|(column, cells)| {
                let value_end = left + (column.total(self.font_size) - column.unit) * k;
                left += (column.total(self.font_size) + column_gap(self.font_size)) * k;
                cells.iter().enumerate().all(|(i, cell)| {
                    let bottom = (i + 1) as f32 * row - AUX_ROW_GAP - self.under_digits * k;
                    bottom <= corner.y || value_end + cell.unit * k <= corner.x
                })
            })
    }

    /// The rows drawn at `size` in `room` points of width: the fewest whose
    /// columns fit, all of them in one column where no two do.
    pub(super) fn rows_in(&self, size: f32, room: f32) -> usize {
        let all = self.rows.len();
        (1..all)
            .find(|rows| self.width(*rows, size) <= room)
            .unwrap_or(all)
    }

    /// The size of `rows` rows at `size`.
    pub(super) fn size(&self, rows: usize, size: f32) -> Vec2 {
        let row = self.text_h * size / self.font_size;
        let rows_f = rows as f32;
        vec2(
            self.width(rows, size),
            rows_f * row + (rows_f - 1.0).max(0.0) * AUX_ROW_GAP,
        )
    }
}

/// What [`show_aux_columns`] drew.
pub(super) struct DrawnColumns {
    pub(super) rows: Vec<AuxRowRects>,
    /// The first row, over all the columns.
    pub(super) first_row: Rect,
}

/// Draw the sub-values of `m`, one with two or more, in `room` points of
/// width, with text at `size` and `rows` rows in a column: where the caller
/// has not worked them out, the fewest that fit.
///
/// One column wider than the room is drawn smaller, and from the smallest
/// text size down its names are cut short, whole on hover: a value is never
/// cut, nor drawn past the column's edge.
///
/// Hidden from screen readers, as the single row is: the spoken reading says
/// them, or an item of their own over the row (`aux_grid::speak_rows`).
#[expect(clippy::too_many_arguments, reason = "what the rows are drawn with")]
pub(super) fn show_aux_columns(
    ui: &mut Ui,
    l10n: &Localizer,
    id: Id,
    m: &Measurement,
    size: f32,
    rows: Option<usize>,
    room: f32,
    tc: &ThemeColors,
) -> DrawnColumns {
    let mut size = size;
    let mut columns = AuxColumns::measure(ui, l10n, m, size);
    let mut rows = rows.unwrap_or_else(|| columns.rows_in(size, room));
    // Beside the value the room is the very width worked out for them.
    let too_wide = |width: f32| width > room + 0.1;
    let wanted = columns.width(rows, size);
    if too_wide(wanted) && size > MIN_AUX_FONT_SIZE {
        // A little under the exact ratio: text does not scale to the pixel.
        size = (size * room / wanted * 0.99).max(MIN_AUX_FONT_SIZE);
        columns = AuxColumns::measure(ui, l10n, m, size);
    }
    if too_wide(columns.width(rows, size)) {
        rows = columns.rows_in(size, room);
    }
    let drawn = columns.size(rows, size);
    // Only a single column is ever too wide here.
    let cut = if rows < m.aux_values.len() || !too_wide(drawn.x) {
        0.0
    } else {
        drawn.x - room
    };

    let weak = ui.visuals().weak_text_color();
    let row_h = columns.text_h;
    let mut rects = Vec::with_capacity(m.aux_values.len());
    let left = ui.cursor().left();
    let scope = ui.scope_builder(UiBuilder::new().scope_id(id), |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(drawn.x - cut, drawn.y), Sense::hover());
        let mut shown_rows = aux_with_times(m);
        let mut left = rect.left();
        for column in columns.columns(rows) {
            let name_w = column.name - cut;
            let digits = (column.value / columns.digit_w).round() as usize;
            for (row, (aux, time)) in shown_rows.by_ref().take(rows).enumerate() {
                let top = rect.top() + row as f32 * (row_h + AUX_ROW_GAP);
                let slot = |x: f32, width: f32| {
                    Rect::from_min_size(pos2(left + x, top), vec2(width.max(0.0), row_h))
                };
                // A text on one line of at most `width`, and the height of its
                // baseline. The cell paints this very galley: laid out again
                // by a label, the baseline can round to another pixel row.
                let line = |text: String, font: FontId, width: f32| {
                    let mut format = TextFormat::simple(font, weak);
                    format.valign = Align::Center;
                    let mut job = LayoutJob::single_section(text, format);
                    job.wrap = TextWrapping::truncate_at_width(width);
                    let galley = ui.painter().layout_job(job);
                    let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
                    let baseline = glyph.map_or(0.0, |glyph| glyph.pos.y);
                    (galley, baseline)
                };
                let time = time.map(|time| line(time_text(time), time_font(size), f32::INFINITY));
                let name_room = if cut > 0.0 {
                    let taken = time
                        .as_ref()
                        .map_or(0.0, |(time, _)| time_gap(size) + time.size().x);
                    name_w - taken
                } else {
                    f32::INFINITY
                };
                let label = l10n.label(TextKind::Aux, &aux.label).into_owned();
                let (name, name_baseline) =
                    line(label, FontId::proportional(size), name_room.max(0.0));
                let name = cell(
                    ui,
                    slot(0.0, name_room.min(name_w)),
                    Align::Center,
                    Label::new(name),
                );
                if let Some((time, time_baseline)) = time {
                    // Smaller than the name, and on its baseline, from the
                    // pixel row the name is painted at.
                    let top = name.top().round_to_pixels(ui.pixels_per_point());
                    let at = pos2(
                        name.right() + time_gap(size),
                        top + name_baseline - time_baseline,
                    );
                    let slot = Rect::from_min_size(at, vec2(time.size().x, row_h));
                    cell(ui, slot, Align::Min, Label::new(time));
                }
                let (text, unit) = shown(aux, &m.unit);
                let color = match aux.value {
                    MeasuredValue::Absent => weak,
                    _ => aux_color(aux, tc),
                };
                let value = value_job((&text, color), digits, (unit, tc.reading()), size);
                let slot = slot(name_w + name_gap(size), column.value + column.unit);
                let value = cell(ui, slot, Align::Center, Label::new(value).extend());
                rects.push((name, value));
            }
            left += column.total(size) + column_gap(size);
        }
    });
    crate::a11y::hide_from_screen_readers(ui, scope.response.id);
    DrawnColumns {
        rows: rects,
        first_row: Rect::from_min_size(
            pos2(left, scope.response.rect.top()),
            vec2(drawn.x - cut, row_h),
        ),
    }
}

/// Draw `label` from the left of `slot`, whose place the caller worked out
/// and has already taken from `ui`.
fn cell(ui: &mut Ui, slot: Rect, align: Align, label: Label) -> Rect {
    let layout = Layout::left_to_right(align);
    ui.new_child(UiBuilder::new().max_rect(slot).layout(layout))
        .add(label)
        .rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{assert_glyphs_drawn, headless_frame};
    use crate::display::aux_grid::aux_grid_id;
    use crate::display::tests::aux;
    use dmm_lib::flags::StatusFlags;

    const COMPACT: f32 = MIN_AUX_FONT_SIZE;
    const FULL: f32 = 14.4;

    fn reading(unit: &'static str, aux_values: Vec<AuxValue>) -> Measurement {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(5.0), unit, StatusFlags::default());
        m.aux_values = aux_values;
        m
    }

    fn timed(label: &'static str, display: &str, unit: &'static str, time: Elapsed) -> AuxValue {
        AuxValue {
            elapsed_secs: Some(time),
            ..aux(label, display, unit)
        }
    }

    fn absent(label: &'static str) -> AuxValue {
        AuxValue {
            value: MeasuredValue::Absent,
            display_raw: None,
            ..aux(label, "0", "")
        }
    }

    /// A UT181A's MIN/MAX, `secs` in.
    fn minmax(secs: u32) -> Measurement {
        reading(
            "V",
            vec![
                timed("Max", "3.6107", "", Elapsed::At(secs)),
                timed("Average", "3.1900", "", Elapsed::Over(secs)),
                timed("Min", "2.7893", "", Elapsed::At(secs)),
            ],
        )
    }

    /// A power meter's fifteen.
    fn power() -> Measurement {
        reading(
            "W",
            vec![
                aux("Voltage", "229.53", "V"),
                aux("Current", "142.71", "mA"),
                timed("Energy", "23.665", "Wh", Elapsed::Over(2412)),
                aux("PF", "0.412", ""),
                aux("Apparent power", "32.76", "VA"),
                aux("Reactive power", "29.85", "var"),
                aux("Frequency", "50.1", "Hz"),
                timed("Apparent energy", "31.994", "VAh", Elapsed::Over(2412)),
                aux("Burden voltage", "0.071", "V"),
                aux("DC power", "0.01", "W"),
                aux("AC power", "13.49", "W"),
                aux("DC V", "1.39", "V"),
                aux("AC V", "229.53", "V"),
                aux("DC A", "4.28", "mA"),
                aux("AC A", "142.64", "mA"),
            ],
        )
    }

    /// Draw `m` in a column `room` wide: its rows' rects, and the right edge
    /// of everything drawn.
    fn draw(ctx: &Context, m: &Measurement, size: f32, room: f32) -> (Vec<AuxRowRects>, f32) {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let l10n = crate::l10n::english();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(room, 900.0));
        let mut rects = Vec::new();
        let out = headless_frame(ctx, Some(screen), None, vec![], |ui| {
            let id = aux_grid_id(ui);
            rects = show_aux_columns(ui, &l10n, id, m, size, None, ui.available_width(), &tc).rows;
        });
        let texts: Vec<Rect> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                eframe::egui::Shape::Text(t) => Some(Rect::from_min_size(t.pos, t.galley.size())),
                _ => None,
            })
            .collect();
        // Names, times and values each keep to their own place.
        for (i, a) in texts.iter().enumerate() {
            for b in &texts[i + 1..] {
                let overlap = a.shrink(0.5).intersects(b.shrink(0.5));
                assert!(!overlap, "{size} pt in {room}: {a:?} is over {b:?}");
            }
        }
        let right = texts.iter().map(|t| t.right()).fold(0.0, f32::max);
        (rects, right)
    }

    /// How many columns the rows stand in.
    fn columns_of(rects: &[AuxRowRects]) -> usize {
        1 + rects
            .windows(2)
            .filter(|w| w[1].0.left() > w[0].0.left() + 1.0)
            .count()
    }

    /// Where the rows' names start and their values' digits line up.
    fn places(rects: &[AuxRowRects]) -> Vec<(f32, f32, f32)> {
        rects
            .iter()
            .map(|(name, value)| (name.left(), name.top(), value.left()))
            .collect()
    }

    #[test]
    fn the_dashes_have_a_glyph() {
        assert_glyphs_drawn(FontId::monospace(COMPACT), &[DASHES]);
    }

    /// The narrow window's column holds the three values and their times on
    /// one line, with room for a small button after them.
    #[test]
    fn min_max_fits_one_line_of_a_narrow_window() {
        for (secs, button) in [(17, 28.0), (599, 28.0), (600, 8.0), (3700, 8.0)] {
            let ctx = crate::app::styled_context();
            let (rects, right) = draw(&ctx, &minmax(secs), COMPACT, 446.0);
            assert_eq!(columns_of(&rects), 3, "{secs} s");
            let spare = 446.0 - right;
            assert!(spare >= button, "{secs} s: {spare} pt left");
        }
    }

    #[test]
    fn columns_fill_from_the_top_and_then_to_the_right() {
        let ctx = crate::app::styled_context();
        let (rects, _) = draw(&ctx, &power(), COMPACT, 446.0);
        assert_eq!(columns_of(&rects), 3);
        for (i, pair) in rects.windows(2).enumerate() {
            let (a, b) = (pair[0].0, pair[1].0);
            assert!(
                b.top() > a.top() || b.left() > a.left(),
                "row {i}: {a:?} then {b:?}"
            );
        }
        // Digits stand under each other within a column.
        assert_eq!(rects[0].1.left(), rects[1].1.left());
    }

    /// Digits, signs and overloads come and go within the room kept from the
    /// start: nothing moves by a pixel.
    #[test]
    fn a_change_of_digits_moves_nothing() {
        for (size, room) in [(COMPACT, 446.0), (FULL, 446.0), (FULL, 240.0)] {
            let ctx = crate::app::styled_context();
            let before = places(&draw(&ctx, &power(), size, room).0);
            let mut m = power();
            m.aux_values[0].display_raw = Some("-1.5".into());
            m.aux_values[1].value = MeasuredValue::Overload;
            for i in [2, 7] {
                m.aux_values[i].elapsed_secs = Some(Elapsed::Over(36_000));
            }
            m.aux_values[6] = absent("Frequency");
            let after = places(&draw(&ctx, &m, size, room).0);
            assert_eq!(before, after, "{size} pt in {room}");
        }
    }

    /// A time passing its first minute moves nothing; from ten minutes on its
    /// extra digit widens the row once, and a MIN/MAX started again keeps it.
    #[test]
    fn a_time_growing_widens_its_row_once() {
        let ctx = crate::app::styled_context();
        let at = |secs| places(&draw(&ctx, &minmax(secs), COMPACT, 446.0).0);
        let start = at(0);
        assert_eq!(at(59), start);
        assert_eq!(at(599), start);
        let long = at(600);
        assert_ne!(long, start);
        for secs in [3599, 3600, 35_999, 359_999, 5] {
            assert_eq!(at(secs), long, "{secs} s");
        }
    }

    /// A longer unit or value widens its row once, and going back to the
    /// shorter one gives nothing back: the columns never flip to and fro,
    /// at any width.
    #[test]
    fn a_unit_changing_back_and_forth_settles() {
        let with_unit = |unit: &'static str, display: &str| {
            let mut m = power();
            m.aux_values[0] = aux("Voltage", display, unit);
            m
        };
        for room in (240..=1600).step_by(20) {
            let ctx = crate::app::styled_context();
            draw(&ctx, &with_unit("V", "229.53"), COMPACT, room as f32);
            let wide = places(
                &draw(
                    &ctx,
                    &with_unit("counts", "-1234.567"),
                    COMPACT,
                    room as f32,
                )
                .0,
            );
            let back = places(&draw(&ctx, &with_unit("V", "229.53"), COMPACT, room as f32).0);
            assert_eq!(wide, back, "in {room} pt");
        }
    }

    /// Another set of rows starts afresh: the room an earlier one kept is
    /// not carried over to it.
    #[test]
    fn other_rows_keep_none_of_the_last_ones_room() {
        let ctx = crate::app::styled_context();
        let fresh = places(&draw(&ctx, &minmax(17), COMPACT, 446.0).0);
        draw(&ctx, &power(), COMPACT, 446.0);
        assert_eq!(places(&draw(&ctx, &minmax(17), COMPACT, 446.0).0), fresh);
    }

    /// Nothing passes the column's edge and no two cells touch, from the
    /// narrowest side column to a maximized window, at the sizes the reading
    /// is drawn at.
    #[test]
    fn nothing_overflows_at_any_width() {
        for m in [power(), minmax(125)] {
            for size in [COMPACT, FULL, 3.0 * FULL] {
                let ctx = crate::app::styled_context();
                for room in (240..=1600).step_by(20) {
                    let room = room as f32;
                    let (rects, right) = draw(&ctx, &m, size, room);
                    assert_eq!(rects.len(), m.aux_values.len());
                    assert!(right <= room + 0.5, "{size} pt in {room}: drawn to {right}");
                    for (i, (name, value)) in rects.iter().enumerate() {
                        assert!(
                            name.right() < value.left(),
                            "{size} pt in {room}, row {i}: {name:?} runs into {value:?}"
                        );
                        for (next, _) in rects.iter().skip(i + 1) {
                            assert!(
                                next.top() != name.top() || next.left() > value.right(),
                                "{size} pt in {room}: {next:?} touches {value:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// A time ends on the pixel row its name does, at every width, size and
    /// density, cut names included: read from the texts as painted.
    #[test]
    fn a_time_stands_on_its_names_baseline() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let l10n = crate::l10n::english();
        let m = minmax(125);
        for density in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for size in [COMPACT, 12.7, FULL, 3.0 * FULL] {
                let ctx = crate::app::styled_context();
                ctx.set_pixels_per_point(density);
                for room in (100..=600).step_by(11) {
                    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(room as f32, 900.0));
                    let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                        let id = aux_grid_id(ui);
                        let room = ui.available_width();
                        show_aux_columns(ui, &l10n, id, &m, size, None, room, &tc);
                    });
                    // Texts start on a whole pixel when painted.
                    let baselines: Vec<f32> = out
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            eframe::egui::Shape::Text(t) => Some(t),
                            _ => None,
                        })
                        .map(|t| {
                            let row = &t.galley.rows[0];
                            let inside = row.pos.y + row.glyphs[0].pos.y;
                            (t.pos.y * density).round() + inside * density
                        })
                        .collect();
                    assert_eq!(baselines.len(), 9, "a name, a time and a value a row");
                    for row in baselines.chunks(3) {
                        assert!(
                            (row[0] - row[1]).abs() < 0.01,
                            "{size} pt in {room} at {density}: name at {}, time at {}",
                            row[0],
                            row[1]
                        );
                    }
                }
            }
        }
    }
}
