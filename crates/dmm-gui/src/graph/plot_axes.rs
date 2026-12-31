//! The axes drawn round the main plot: which units get one in the graph's
//! width, and the axes themselves, the plotted unit's on the left, the
//! sub-values' own on the right, their labels stacked in one column, and the
//! time axis under it. The arithmetic of their steps is in `axes.rs`.

use eframe::egui::{self, Ui};
use egui_plot::{AxisHints, GridInput, GridMark, PlotPoint, PlotTransform};

use super::Graph;
use super::axes::{self, AxisMap};
use super::labels::{FLAG_AIR, marker_flags};
use super::time::format_time_axis_label;
use super::traces::DrawnOverlay;
use crate::theme::ThemeColors;

/// Most units drawn at once, each on its own Y axis: the plotted series' on
/// the left, the others on the right. Four leaves room for a scaled
/// reading's Raw beside a UT181A's V, Hz and ms; more axes would squeeze
/// the plot.
pub(super) const MAX_AXES: usize = 4;

/// Width kept for the plotted unit's axis, and the narrowest plot worth
/// giving up the right axes for, in points. Their one column is reckoned at
/// [`RIGHT_AXIS_ROOM`]: a label such as "49.98 Hz" plus margins.
pub(super) const LEFT_AXIS_ROOM: f32 = 60.0;
pub(super) const MIN_PLOT_WIDTH: f32 = 240.0;
pub(super) const RIGHT_AXIS_ROOM: f32 = 90.0;

/// Points between the plotted unit's grid lines, at most, when right axes
/// share them: room for a label each, without crowding the grid.
const AXIS_TICK_SPACING: f32 = 50.0;

/// The finest round step a plot without right axes is gridded in: the six
/// decimals egui_plot's own grid is labelled to at most.
const FINEST_OWN_STEP: f64 = 1e-6;

/// Points a right axis keeps beside its widest label: egui_plot's margin
/// either side of the text, plus a pixel of air.
pub(super) const RIGHT_AXIS_MARGIN: f32 = 9.0;

/// Rows of stacked right-axis labels: a gap of this many points between
/// one gridline's stack and the next.
const STACK_GAP: f32 = 6.0;

/// One right axis's tick label at a height on the plot, and its colour.
pub(super) type RightAxisLabel = (Box<dyn Fn(f64) -> String>, egui::Color32);

/// A frame's grid of round steps and the right axes on it: see
/// [`Graph::right_axes`].
#[derive(Default)]
pub(super) struct RightAxes {
    /// The plotted unit's grid step; `None` on egui_plot's own grid.
    pub(super) step: Option<f64>,
    /// Each other unit's map onto the plot, in key order.
    pub(super) maps: Vec<(String, AxisMap)>,
    /// The gridlines in view, in the plotted unit.
    pub(super) ticks: Vec<f64>,
}

impl RightAxes {
    /// The map of `unit`'s axis, if it has one.
    pub(super) fn map_of(&self, unit: &str) -> Option<AxisMap> {
        self.maps.iter().find(|(u, _)| u == unit).map(|&(_, m)| m)
    }
}

impl Graph {
    /// The units given a Y axis, the plotted series' first, then each shown
    /// trace's in the order of their places, up to [`MAX_AXES`].
    /// A hidden trace claims none, so hiding one frees its axis for the next,
    /// and nor does one with no reading in view: a sub-value the meter
    /// stopped sending doesn't hold an axis it has nothing to draw on.
    /// Not cut to the width: see [`Graph::drawn_units`].
    pub(super) fn axis_units(&self) -> Vec<&str> {
        let (x_min, x_max) = self.view_bounds();
        let mut units = vec![self.current_unit.as_str()];
        for o in &self.overlays {
            if units.len() == MAX_AXES {
                break;
            }
            if self.is_hidden(o) || units.contains(&o.unit.as_str()) {
                continue;
            }
            let (start, end) = self.time_index_range(&o.points, |p| p.time, x_min, x_max);
            if o.points.range(start..end).any(|p| p.value.is_some()) {
                units.push(&o.unit);
            }
        }
        units
    }

    /// [`Graph::axis_units`] cut to the axes the graph's width has room for:
    /// all of them, or the plotted unit's alone.
    pub(super) fn drawn_units(&self) -> Vec<&str> {
        let mut units = self.axis_units();
        units.truncate(self.axis_room.max(1));
        units
    }

    /// Set how many axes fit a graph `width` points wide: room for the plot
    /// beside the plotted unit's axis, then [`RIGHT_AXIS_ROOM`] for the one
    /// column every right axis shares, their labels stacked.
    pub(super) fn fit_axes_to(&mut self, width: f32) {
        let spare = width - LEFT_AXIS_ROOM - MIN_PLOT_WIDTH;
        self.axis_room = if spare >= RIGHT_AXIS_ROOM {
            MAX_AXES
        } else {
            1
        };
    }

    /// The plotted unit's axis, on the left. On a grid of round steps
    /// (`grid_step`) every whole step carries a label, written
    /// to the step's decimals like the right axes', and beside those in the
    /// colour of the plotted line (`beside`).
    pub(super) fn left_axis(
        &self,
        ui: &Ui,
        grid_step: Option<f64>,
        beside: Option<egui::Color32>,
    ) -> AxisHints<'static> {
        let plotted = self.current_unit.clone();
        let axis = AxisHints::new_y().formatter(move |mark, range| {
            // The lines between two steps (`axes::minor_step`) carry none.
            if grid_step.is_some_and(|step| mark.step_size < step * (1.0 - 1e-9)) {
                return String::new();
            }
            let (value, step) = match grid_step {
                Some(step) => ((mark.value / step).round() * step, step),
                None => (mark.value, mark.step_size),
            };
            // In a prefix that fits the span shown, which a trace the meter
            // auto-ranged out of may hold a thousand times over.
            let prefix = axes::axis_prefix(&plotted, *range.start(), *range.end());
            let (value, unit) = axes::in_prefix(prefix.as_ref(), &plotted, value);
            let step = axes::in_prefix(prefix.as_ref(), &plotted, step).0.abs();
            let decimals = match grid_step {
                Some(_) => axes::step_decimals(step),
                None => (-step.log10().round() as usize).min(6),
            };
            let val = eframe::emath::format_with_decimals_in_range(value, decimals..=decimals);
            if unit.is_empty() {
                val
            } else {
                format!("{val} {unit}  ")
            }
        });
        let axis = match grid_step {
            Some(_) => labelled_on_every_line(axis),
            None => axis.label_spacing(decade_label_fade()),
        };
        match beside {
            Some(line_color) => axis.tick_label_color(tick_color(ui, line_color)),
            None => axis,
        }
    }

    /// This frame's grid of round steps of the plotted unit, and the right
    /// axes aligned on it (`axes.rs`): one per sub-value unit drawn beside
    /// the plotted series. No step — egui_plot's own grid — where no right
    /// axis needs one and its decades label two lines readably on a plot
    /// `body_height` tall (`axes::takes_decades`, which keeps the grid of a
    /// range near the line between the two), or on a flat or non-finite
    /// range (a Y: Fixed of "inf"), which has no steps to share. A level's
    /// whole-number grid has no right axes. A round step leaves each line
    /// room for a label `label_height` tall.
    pub(super) fn right_axes(
        &mut self,
        ui: &Ui,
        targets: &[(String, (f64, f64))],
        (y_min, y_max): (f64, f64),
        (body_height, label_height): (f32, f32),
    ) -> RightAxes {
        let span = y_max - y_min;
        if !(y_min.is_finite() && y_max.is_finite() && span > 0.0 && body_height > 0.0) {
            return RightAxes::default();
        }
        let secondaries = match self.levels {
            true => Vec::new(),
            false => self.pinned_targets(targets.to_vec()),
        };
        // A level is a whole number, on either grid.
        let finest = if self.levels { 1.0 } else { 0.0 };
        if secondaries.is_empty() {
            let decades = axes::takes_decades(span, body_height, finest, self.on_round_steps);
            self.on_round_steps = !decades;
            if decades {
                return RightAxes::default();
            }
        }
        // The stacked labels need a row each between gridlines.
        let rows = secondaries.len() as f32;
        let row_height = ui.text_style_height(&egui::TextStyle::Body);
        let spacing = AXIS_TICK_SPACING.max(rows * row_height + STACK_GAP);
        let max_ticks = (ui.available_height() / spacing).floor().clamp(2.0, 10.0);
        let label_room = span * f64::from((label_height + axes::LABEL_AIR) / body_height);
        let step = axes::primary_step(y_min, y_max, max_ticks as usize, label_room.max(finest));
        // A range collapsed around a flat trace keeps egui_plot's grid when
        // it can: steps this fine take more decimals than a label has room
        // for.
        if secondaries.is_empty() && step < FINEST_OWN_STEP {
            return RightAxes::default();
        }
        RightAxes {
            step: Some(step),
            maps: secondaries
                .into_iter()
                .map(|(unit, target)| (unit, axes::fit_secondary(y_min, y_max, step, target)))
                .collect(),
            ticks: (((y_min / step).ceil() as i64)..=((y_max / step).floor() as i64))
                .map(|k| k as f64 * step)
                .collect(),
        }
    }

    /// The labels of `right`'s axes, each in the colour of the first of
    /// `traces` drawn against it, and the width of the column they share:
    /// this frame's widest label. egui_plot would otherwise size it from the
    /// previous frame's, and the plot would shift sideways as labels change
    /// length.
    pub(super) fn right_axis_labels(
        &self,
        ui: &Ui,
        tc: &ThemeColors,
        right: &RightAxes,
        traces: &[&DrawnOverlay],
    ) -> (Vec<RightAxisLabel>, f32) {
        // The palette repeats after three colours, so a later axis whose
        // colour an earlier one already wears takes the text colour: two
        // axes in one colour would say their lines are one.
        let mut worn: Vec<egui::Color32> = Vec::new();
        let labels: Vec<RightAxisLabel> = right
            .maps
            .iter()
            .map(|(unit, map)| {
                let first = traces
                    .iter()
                    .map(|overlay| &overlay.trace)
                    .find(|(_, label, _)| self.overlay_unit(label) == unit.as_str());
                let color = match first.map(|&(k, _, _)| tc.graph_overlay(k)) {
                    Some(c) if !worn.contains(&c) => {
                        worn.push(c);
                        tick_color(ui, c)
                    }
                    _ => ui.visuals().text_color(),
                };
                (Box::new(right_axis_label(*map, unit.clone())) as _, color)
            })
            .collect();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let width = labels
            .iter()
            .flat_map(|(label, _)| right.ticks.iter().map(move |&y| label(y)))
            .map(|text| {
                ui.fonts_mut(|f| {
                    f.layout_no_wrap(text, font.clone(), egui::Color32::PLACEHOLDER)
                        .size()
                        .x
                })
            })
            .fold(0.0_f32, f32::max);
        (labels, width)
    }

    /// Paint the right axes' labels in the column right of `plot`: at each
    /// gridline, one row per axis, in key order and in its axis's colour,
    /// centred on the line as egui_plot centres its own. They sit on the same
    /// gridlines by construction, so one column holds them all.
    pub(super) fn paint_stacked_ticks(
        ui: &Ui,
        plot: egui::Rect,
        transform: &PlotTransform,
        ticks: &[f64],
        rows: &[RightAxisLabel],
    ) {
        if rows.is_empty() {
            return;
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let painter = ui.painter();
        // egui_plot's margin before a right axis's text.
        const INSET: f32 = 4.0;
        let x = transform.bounds().min()[0];
        let row_height = ui.text_style_height(&egui::TextStyle::Body);
        let mids: Vec<f32> = ticks
            .iter()
            .map(|&y| transform.position_from_point(&PlotPoint::new(x, y)).y)
            .collect();
        let height = row_height * rows.len() as f32;
        let fits = stacks_that_fit(&mids, height, plot.y_range().expand(row_height / 2.0));
        for (&y, &mid) in ticks
            .iter()
            .zip(&mids)
            .filter(|&(_, mid)| fits.contains(mid))
        {
            let galleys: Vec<_> = rows
                .iter()
                .map(|(label, color)| painter.layout_no_wrap(label(y), font.clone(), *color))
                .collect();
            let mut top = mid - height / 2.0;
            // A row a step apart, an unlabelled one included, so each unit
            // keeps its place in the stack.
            for (galley, (_, color)) in galleys.into_iter().zip(rows) {
                painter.galley(egui::pos2(plot.right() + INSET, top), galley, *color);
                top += row_height;
            }
        }
    }

    /// The time axis for `view`. A label is centred on its tick, so one
    /// whose half would pass the plot's right edge is left out: the window
    /// cuts it there, or the right axes' labels stand in its way. Left out
    /// rather than moved, so a label is only ever on its tick; the left end
    /// has the value axis's room to run into. The marker flags hang in the
    /// axis's row, so the time labels they would cover are left out too.
    /// The formatter runs before this frame's plot exists, so both are
    /// placed on last frame's.
    pub(super) fn time_axis(
        &self,
        ui: &Ui,
        in_view: &[(f64, &crate::markers::Marker)],
        (view_min, view_max): (f64, f64),
    ) -> AxisHints<'static> {
        let Some(plot) = self.plot_rect else {
            return AxisHints::new_x()
                .formatter(|mark, _range| format_time_axis_label(mark.value, mark.step_size));
        };
        let x_of = move |t: f64| {
            let share = ((t - view_min) / (view_max - view_min).max(f64::EPSILON)) as f32;
            plot.left() + share * plot.width()
        };
        let flag_spans: Vec<egui::Rangef> = if in_view.is_empty() || view_max <= view_min {
            Vec::new()
        } else {
            let at: Vec<(f32, u32, &str)> = in_view
                .iter()
                .map(|&(t, m)| (x_of(t), m.number, m.note.as_str()))
                .collect();
            marker_flags(ui, &at, plot)
                .iter()
                .map(|f| f.rect.x_range().expand(FLAG_AIR))
                .collect()
        };
        let tick_font = egui::TextStyle::Body.resolve(ui.style());
        let ctx = ui.ctx().clone();
        AxisHints::new_x().formatter(move |mark, _range| {
            let text = format_time_axis_label(mark.value, mark.step_size);
            let width = ctx.fonts_mut(|f| {
                f.layout_no_wrap(text.clone(), tick_font.clone(), egui::Color32::PLACEHOLDER)
                    .size()
                    .x
            });
            let x = x_of(mark.value);
            let label = egui::Rangef::new(x - width / 2.0, x + width / 2.0);
            if label.max > plot.right() || flag_spans.iter().any(|f| f.intersects(label)) {
                String::new()
            } else {
                text
            }
        })
    }
}

/// An axis's tick colour for a line drawn in `series`: that colour where it
/// reads as text on the panel, else the text colour. The unit on every tick
/// stays the cue that needs no colour.
pub(super) fn tick_color(ui: &Ui, series: egui::Color32) -> egui::Color32 {
    crate::theme::legible_on(series, ui.visuals().panel_fill).unwrap_or(ui.visuals().text_color())
}

/// The height of the plot's time axis: the row its labels take, kept whether
/// or not there are any. A label's own height, which is not quite the
/// style's row height.
pub(super) fn time_row_height(ui: &Ui) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.fonts_mut(|f| {
        f.layout_no_wrap("0 s".to_owned(), font, egui::Color32::PLACEHOLDER)
            .size()
            .y
    })
}

/// `axis` with no tick labels: for a range nothing was read on, which
/// egui_plot draws from -1 to 1, and for the column the right axes' labels
/// are painted in.
pub(super) fn unlabelled(axis: AxisHints<'static>) -> AxisHints<'static> {
    axis.formatter(|_, _| String::new())
}

/// `axis` with a label on every gridline its text fits beside, at full
/// strength: for a grid whose step was chosen with room for them
/// (`axes::primary_step`). egui_plot's own spacing is for its decades,
/// which it fades in as they part.
fn labelled_on_every_line(axis: AxisHints<'static>) -> AxisHints<'static> {
    axis.label_spacing(egui::Rangef::point(0.0))
}

/// The spacing egui_plot's decade labels fade in over
/// (`axes::DECADE_LABEL_FADE`).
fn decade_label_fade() -> egui::Rangef {
    let (none, full) = axes::DECADE_LABEL_FADE;
    egui::Rangef::new(none, full)
}

/// The tick label a right axis writes at a height on the plot: the whole
/// step of its unit there, then the unit — or nothing on a gridline it
/// leaves unlabelled.
fn right_axis_label(map: AxisMap, unit: String) -> impl Fn(f64) -> String {
    let decimals = map.decimals();
    move |y| {
        let v = (map.value_at(y) / map.step).round() * map.step;
        if !map.labels(v) {
            return String::new();
        }
        let val = eframe::emath::format_with_decimals_in_range(v, decimals..=decimals);
        format!("  {val} {unit}")
    }
}

/// The gridlines, by height on screen (`mids`), whose stack of labels
/// `height` tall fits: within `room`, and clear of the stack kept before
/// it. A plot too short for a stack at each line keeps every other one, or
/// none, as egui_plot drops labels it has no room for.
pub(super) fn stacks_that_fit(mids: &[f32], height: f32, room: egui::Rangef) -> Vec<f32> {
    let mut sorted = mids.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut kept: Vec<f32> = Vec::new();
    for mid in sorted {
        let (top, bottom) = (mid - height / 2.0, mid + height / 2.0);
        let clear = kept.last().is_none_or(|&last| top >= last + height / 2.0);
        if top >= room.min && bottom <= room.max && clear {
            kept.push(mid);
        }
    }
    kept
}

/// The Y grid of a level's axis: egui_plot's decade steps, the finest of
/// them never under one — a level is a whole number, and a tick at 0.5 of
/// one names a reading the meter cannot give.
pub(super) fn whole_number_marks(input: GridInput) -> Vec<GridMark> {
    egui_plot::uniform_grid_spacer(|input| {
        let step = 10f64.powf(input.base_step_size.max(1.0).log10().ceil());
        [step, step * 10.0, step * 100.0]
    })(input)
}
