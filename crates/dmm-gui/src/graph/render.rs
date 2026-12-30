//! Painting the main graph: the traces, the analysis overlays, the axes and
//! the accessibility summary that describes them. The key, the hover and
//! the text labels have files of their own (`key.rs`, `hover.rs`,
//! `labels.rs`).

use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Ui, Vec2b};
use egui_plot::{
    AxisHints, GridInput, GridMark, Line, Plot, PlotBounds, PlotPoint, PlotPoints, PlotResponse,
    PlotTransform, PlotUi, Points, Span, VLine,
};
use std::cell::RefCell;
use std::time::Instant;

use super::axes::{self, AxisMap};
use super::empty::{EmptyNote, paint_time_origin};
use super::hover::{
    height_tags, hover_lines, paint_height_tags, paint_hover_dots, reading_near, show_hover_readout,
};
use super::jump::{Glow, Target};
use super::labels::{FLAG_AIR, OverlayLabelData, marker_flags};
use super::menu::{MenuOpeners, plot_menu_id};
use super::minimap::bucket_secs;
use super::pattern::{DASH_GAP, PatternKey, Patterns, SegmentedLine, TimedHLine, anchor_layout};
use super::time::{MIN_GRID_SPACING, format_pointer_time, format_time_axis_label, time_marks};
use super::traces::{DrawnOverlay, Traces, TracesKey};
use super::{GapKind, Graph, OverlaySeries, SegmentsAndGaps};
use crate::markers::Markers;
use crate::theme::ThemeColors;

/// One sub-value trace ready to draw: (overlay index, name, segments).
///
/// The index — not a colour — because it is what both the trace and the
/// sample on its chip derive their colour and line style from, so the two
/// cannot drift.
pub(super) type OverlayTrace = (usize, String, Vec<Vec<[f64; 2]>>);

/// Shapes for a line from `a` to `b`, matching how `egui_plot` renders the
/// same `LineStyle` on the plot — otherwise a chip's line sample, or the
/// histogram a line crosses, would promise a dash pattern the plot doesn't
/// use.
pub(super) fn styled_line(
    a: egui::Pos2,
    b: egui::Pos2,
    stroke: egui::Stroke,
    style: egui_plot::LineStyle,
) -> Vec<egui::Shape> {
    match style {
        egui_plot::LineStyle::Solid => vec![egui::Shape::line_segment([a, b], stroke)],
        egui_plot::LineStyle::Dotted { spacing } => {
            egui::Shape::dotted_line(&[a, b], stroke.color, spacing, stroke.width)
        }
        egui_plot::LineStyle::Dashed { length } => {
            egui::Shape::dashed_line(&[a, b], stroke, length, length * DASH_GAP)
        }
    }
}

/// Quantize a `f64` to ~3 decimal digits before hashing so animated plot
/// transforms (which produce sub-pixel jitter on the y bounds) don't
/// invalidate label caches every frame. Returns an `i64` so the result is
/// `Hash`-stable and not affected by `f64::NaN` weirdness.
pub(super) fn quantize_for_hash(v: f64) -> i64 {
    if v.is_nan() {
        i64::MIN
    } else {
        (v * 1000.0).round() as i64
    }
}

/// The points of one line worth drawing: each `bucket_secs` span of session
/// time keeps its first, lowest, highest and last point, in time order.
///
/// A zoomed-out window holds tens of samples per pixel, and past a few all
/// that shows is how far the line reaches in each column, so the points
/// drawn follow the plot's width rather than the window's. A span holding
/// one sample keeps it, so a sparse window draws exactly as before.
///
/// Buckets are cut from the graph origin, as the minimap's are, never from
/// the view's edge: in live view that edge moves with every sample, and
/// screen-column buckets would change members each frame and flicker.
///
/// Input is in time order, as the segment builders produce it.
pub(super) fn thin_for_drawing(points: &[[f64; 2]], bucket_secs: f64) -> Vec<[f64; 2]> {
    let bucket = |x: f64| (x / bucket_secs).floor();
    let mut out = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let key = bucket(points[i][0]);
        let first = i;
        let (mut lo, mut hi) = (i, i);
        while i < points.len() && bucket(points[i][0]) == key {
            if points[i][1] < points[lo][1] {
                lo = i;
            }
            if points[i][1] > points[hi][1] {
                hi = i;
            }
            i += 1;
        }
        let mut kept = [first, lo, hi, i - 1];
        kept.sort_unstable();
        let mut last = None;
        for k in kept {
            if last != Some(k) {
                out.push(points[k]);
                last = Some(k);
            }
        }
    }
    out
}

/// Points between the plotted unit's grid lines, at most, when right axes
/// share them: room for a label each, without crowding the grid.
const AXIS_TICK_SPACING: f32 = 50.0;

/// The finest round step a plot without right axes is gridded in: the six
/// decimals egui_plot's own grid is labelled to at most.
const FINEST_OWN_STEP: f64 = 1e-6;

/// Points a right axis keeps beside its widest label: egui_plot's margin
/// either side of the text, plus a pixel of air.
const RIGHT_AXIS_MARGIN: f32 = 9.0;

/// Colours the palette has for sub-value traces before they repeat
/// (`ThemeColors::graph_overlay`).
const OVERLAY_COLORS: usize = 3;

/// Rows of stacked right-axis labels: a gap of this many points between
/// one gridline's stack and the next.
const STACK_GAP: f32 = 6.0;

/// One right axis's tick label at a height on the plot, and its colour.
type RightAxisLabel = (Box<dyn Fn(f64) -> String>, egui::Color32);

/// A frame's grid of round steps and the right axes on it: see
/// [`Graph::right_axes`].
#[derive(Default)]
struct RightAxes {
    /// The plotted unit's grid step; `None` on egui_plot's own grid.
    step: Option<f64>,
    /// Each other unit's map onto the plot, in key order.
    maps: Vec<(String, AxisMap)>,
    /// The gridlines in view, in the plotted unit.
    ticks: Vec<f64>,
}

impl RightAxes {
    /// The map of `unit`'s axis, if it has one.
    fn map_of(&self, unit: &str) -> Option<AxisMap> {
        self.maps.iter().find(|(u, _)| u == unit).map(|&(_, m)| m)
    }
}

/// An axis's tick colour for a line drawn in `series`: that colour where it
/// reads as text on the panel, else the text colour. The unit on every tick
/// stays the cue that needs no colour.
fn tick_color(ui: &Ui, series: egui::Color32) -> egui::Color32 {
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
fn unlabelled(axis: AxisHints<'static>) -> AxisHints<'static> {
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

/// A trace of levels drawn as steps: each level held until the next reading,
/// then a riser. A slope between two readings would draw levels in between
/// that the meter never showed.
pub(super) fn stepped(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(points.len() * 2);
    for p in points {
        if let Some(&[_, held]) = out.last()
            && held != p[1]
        {
            out.push([p[0], held]);
        }
        out.push(*p);
    }
    out
}

/// How wide the halo behind a line a jump landed on is at rest, how much
/// wider it starts out, and how much of the line's colour it takes at full
/// strength.
const HALO_WIDTH: f32 = 14.0;
pub(super) const HALO_SPREAD: f32 = 44.0;
pub(super) const HALO_OPACITY: f32 = 0.4;

/// The halo behind the vertical line at `x` that a jump landed on: wide as
/// the jump lands, closing in to its resting width.
fn halo_line(plot_ui: &mut PlotUi<'_>, x: f64, color: egui::Color32, glow: Glow) {
    plot_ui.vline(
        VLine::new("", x)
            .color(color.gamma_multiply(HALO_OPACITY * glow.strength))
            .width(HALO_WIDTH + HALO_SPREAD * glow.spread),
    );
}

/// A line's `width`, heavier while a jump's emphasis is on it: picked out
/// by weight and not by colour.
fn heavier(width: f32, glow: Option<Glow>) -> f32 {
    width + 1.5 * glow.map_or(0.0, |glow| glow.strength)
}

/// Say what a jump landed on to a screen reader, which the emphasis on the
/// plot does not reach: a live label at the plot's corner, there while the
/// emphasis shows. A node that appears is said once.
fn speak_landing(
    ui: &Ui,
    l10n: &Localizer,
    body: egui::Rect,
    glow: Glow,
    in_view: &[(f64, &crate::markers::Marker)],
) {
    let text = match glow.target {
        Target::Marker(number) => {
            let note = in_view
                .iter()
                .find(|(_, marker)| marker.number == number)
                .map_or("", |(_, marker)| marker.note.as_str());
            if note.is_empty() {
                tr!(l10n, "graph-landed-marker", number = number)
            } else {
                tr!(
                    l10n,
                    "graph-landed-marker-note",
                    number = number,
                    note = note
                )
            }
        }
        Target::Gap(GapKind::NoData) => tr!(l10n, "graph-landed-gap"),
        Target::Gap(GapKind::Overload) => tr!(l10n, "graph-landed-overload"),
        Target::Crossing { rising: true, .. } => tr!(l10n, "graph-landed-trigger-rising"),
        Target::Crossing { rising: false, .. } => tr!(l10n, "graph-landed-trigger-falling"),
        Target::Cursor(cursor) => tr!(l10n, "graph-landed-cursor", cursor = cursor.name()),
    };
    // A node per landing: two triggers or gaps in a row read the same, and
    // a live region whose text does not change says nothing the second
    // time.
    let id = ui.scope_id().with(("graph_landing", glow.t.to_bits()));
    let rect = egui::Rect::from_min_size(body.min, egui::Vec2::splat(1.0));
    ui.interact(rect, id, egui::Sense::hover());
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_value(&*text);
        node.set_live(egui::accesskit::Live::Polite);
    });
}

/// What the main plot draws this frame, worked out before it is shown: the
/// plot's closure draws from it, and what is painted after the plot — the
/// hover, the flags, the menu — reads it. The labelled horizontal lines are
/// [`OverlayLabelData`]'s; everything else drawn is here.
struct MainFrame<'m> {
    /// The time range in view, and the Y range drawn.
    view: (f64, f64),
    y: (f64, f64),
    /// The lines, the gaps and the crossings.
    traces: &'m Traces,
    /// Overload spans, including one still in progress. Used both to draw
    /// the bands and to answer the crosshair tooltip, which is the only
    /// non-visual cue available — `Span` is never a hover target.
    overload_spans: Vec<(f64, f64)>,
    /// The sub-value traces drawn, each with the map of its axis when it is
    /// on one of its own.
    overlay_traces: Vec<&'m DrawnOverlay>,
    trace_maps: Vec<Option<AxisMap>>,
    /// The markers in view, at their times.
    in_view: Vec<(f64, &'m crate::markers::Marker)>,
    /// What the last jump landed on, drawn heavier while it shows.
    glow: Option<Glow>,
    /// The user chose solid sub-value lines.
    solid_lines: bool,
    /// The sentence of a plot with nothing in it.
    empty_note: Option<EmptyNote>,
}

impl MainFrame<'_> {
    /// Draw the frame into the plot, back to front, with `overlay`'s lines
    /// over the data.
    fn draw<'p>(
        &mut self,
        plot_ui: &mut PlotUi<'p>,
        patterns: &Patterns<'p>,
        tc: &ThemeColors,
        overlay: &OverlayLabelData,
    ) {
        // Set exact bounds: our X view range + computed Y range
        plot_ui.set_plot_bounds(PlotBounds::from_min_max(
            [self.view.0, self.y.0],
            [self.view.1, self.y.1],
        ));
        // Under everything but the grid.
        if let Some(note) = self.empty_note.take() {
            plot_ui.add(note);
        }
        self.draw_behind_trace(plot_ui, patterns, tc);
        self.draw_trace(plot_ui, tc);
        self.draw_over_trace(plot_ui, tc, overlay);
    }

    /// What sits behind the plotted series: the overload bands, the
    /// envelope and the sub-value traces.
    fn draw_behind_trace<'p>(
        &self,
        plot_ui: &mut PlotUi<'p>,
        patterns: &Patterns<'p>,
        tc: &ThemeColors,
    ) {
        // Overload bands, before everything else so they sit behind the
        // data. An overload is the meter reporting a condition, not an
        // absence of one, so it reads as a filled region rather than the
        // dashed edges used for a dropout — a distinction that survives
        // without colour.
        //
        // Drawn at true duration with no minimum width: a brief excursion
        // collapses to a line rather than overstating how long the meter
        // was over range. `Span` clamps itself to the visible range, so a
        // band wider than the window still fills the plot — the case where
        // two edge markers would both be off-screen and show nothing.
        for &(start, end) in &self.overload_spans {
            if let Some(glow) = Glow::on_gap(self.glow, GapKind::Overload, start) {
                for edge in [start, end] {
                    halo_line(plot_ui, edge, tc.graph_overload(), glow);
                }
            }
            plot_ui.span(
                // Empty name: `Span` renders its name as a label inside
                // the band, which would collide at narrow widths.
                Span::new("", start..=end)
                    .fill(tc.graph_overload_fill())
                    .border_color(tc.graph_overload())
                    .border_style(egui_plot::LineStyle::Solid),
            );
        }

        // Min/max envelope
        if let Some((env_min, env_max)) = &self.traces.envelope {
            // Never from where it begins: that is the oldest point held,
            // which moves once the buffer's bound starts dropping them.
            for (edge, key) in [
                (env_max, PatternKey::EnvelopeMax),
                (env_min, PatternKey::EnvelopeMin),
            ] {
                patterns.line(
                    plot_ui,
                    Line::new("", PlotPoints::new(edge.clone())),
                    tc.graph_envelope(),
                    egui_plot::LineStyle::dashed_dense(),
                    key,
                    false,
                );
            }
        }

        // Sub-values first: the plotted series goes on top of them. One in
        // another unit is drawn at its axis's heights.
        for (trace, map) in self.overlay_traces.iter().zip(&self.trace_maps) {
            let (k, label, _) = &trace.trace;
            let (color, style) = Graph::overlay_color_and_style(tc, *k, self.solid_lines);
            for (i, seg) in trace.thinned.iter().enumerate() {
                let mut points = seg.clone();
                if let Some(map) = map {
                    for p in &mut points {
                        p[1] = map.height_of(p[1]);
                    }
                }
                // A later segment begins after a break, at a fixed time.
                // The first begins at the oldest point held, which moves
                // once the buffer's bound starts dropping them.
                patterns.line(
                    plot_ui,
                    Line::new("", PlotPoints::new(points)),
                    color,
                    style,
                    PatternKey::Overlay(label.clone()),
                    i > 0,
                );
            }
        }
    }

    /// The plotted series.
    fn draw_trace(&self, plot_ui: &mut PlotUi<'_>, tc: &ThemeColors) {
        for seg in self.traces.drawn.iter().filter(|s| !s.is_empty()) {
            plot_ui.add(SegmentedLine::new(
                Line::new("", PlotPoints::new(seg.clone())),
                tc.graph_line(),
            ));
        }
    }

    /// What sits over the plotted series: the dropout edges, the markers'
    /// lines, and `overlay`'s mean, reference and limit lines, crossings and
    /// cursors.
    fn draw_over_trace(
        &self,
        plot_ui: &mut PlotUi<'_>,
        tc: &ThemeColors,
        overlay: &OverlayLabelData,
    ) {
        // No data: two dashed edges, no fill.
        for &(gap_start, gap_end, kind) in &self.traces.gaps {
            if kind != GapKind::NoData {
                continue;
            }
            let glow = Glow::on_gap(self.glow, kind, gap_start);
            for edge in [gap_start, gap_end] {
                if let Some(glow) = glow {
                    halo_line(plot_ui, edge, tc.graph_gap(), glow);
                }
                plot_ui.vline(
                    VLine::new("", edge)
                        .color(tc.graph_gap())
                        .width(heavier(1.0, glow))
                        .style(egui_plot::LineStyle::dashed_dense()),
                );
            }
        }

        // Markers: dotted, apart from the dashed data-loss edges and the
        // solid cursors; each flag below carries its number.
        for &(x, marker) in &self.in_view {
            let glow = Glow::on_marker(self.glow, marker.number);
            if let Some(glow) = glow {
                halo_line(plot_ui, x, tc.graph_marker(), glow);
            }
            plot_ui.vline(
                VLine::new("", x)
                    .color(tc.graph_marker())
                    .width(heavier(1.5, glow))
                    .style(egui_plot::LineStyle::dotted_dense()),
            );
        }

        // Mean line overlay
        if overlay.show_mean
            && let Some(avg) = overlay.mean_value
        {
            plot_ui.add(TimedHLine::new(
                avg,
                tc.graph_mean(),
                egui_plot::LineStyle::dashed_loose(),
            ));
        }

        // Reference line overlays
        if overlay.show_ref {
            for &v in &overlay.ref_values {
                plot_ui.add(TimedHLine::new(
                    v,
                    tc.graph_ref(),
                    egui_plot::LineStyle::dashed_dense(),
                ));
            }
        }

        // Alarm limits, loosely dotted: the trace is solid and the mean
        // and reference lines dashed, so the limits read apart from all
        // of them without the colour — the error colour can be the
        // trace's own hue, as in the default themes. Wider than the
        // others, so the sparse dots still read as a line.
        for &(v, _) in &overlay.limit_lines {
            plot_ui.add(
                TimedHLine::new(v, tc.status_error(), egui_plot::LineStyle::dotted_loose())
                    .width(2.0),
            );
        }

        // Trigger crossing markers (where data crosses reference lines)
        if !self.traces.crossings.is_empty() {
            plot_ui.points(
                Points::new("", PlotPoints::new(self.traces.crossings.clone()))
                    .color(tc.graph_crossing())
                    .radius(4.0_f32)
                    .shape(egui_plot::MarkerShape::Diamond),
            );
        }

        // The crossing a jump landed on: a halo and a ring around its mark,
        // and the mark again, larger.
        if let Some((glow, level)) = self.glow.and_then(|glow| Some((glow, glow.crossing()?))) {
            let at = || PlotPoints::new(vec![[glow.t, level]]);
            let color = tc.graph_crossing();
            plot_ui.points(
                Points::new("", at())
                    .color(color.gamma_multiply(HALO_OPACITY * glow.strength))
                    .radius((HALO_WIDTH + HALO_SPREAD * glow.spread) / 2.0),
            );
            plot_ui.points(
                Points::new("", at())
                    .color(color.gamma_multiply(glow.strength))
                    .filled(false)
                    .radius(9.0_f32),
            );
            plot_ui.points(
                Points::new("", at())
                    .color(color)
                    .radius(4.0 + 2.0 * glow.strength)
                    .shape(egui_plot::MarkerShape::Diamond),
            );
        }

        // Measurement cursors (vertical + horizontal Y-value lines)
        let cursors = overlay.cursors;
        let cursor_line = |plot_ui: &mut PlotUi<'_>, t: f64, cursor| {
            let glow = Glow::on_cursor(self.glow, cursor);
            if let Some(glow) = glow {
                halo_line(plot_ui, t, tc.graph_cursor(), glow);
            }
            plot_ui.vline(
                VLine::new("", t)
                    .color(tc.graph_cursor())
                    .width(heavier(1.0, glow)),
            );
        };
        if cursors.active {
            if let Some(t) = cursors.a {
                cursor_line(plot_ui, t, super::Cursor::A);
            }
            if let Some(v) = overlay.cursor_va {
                plot_ui.add(TimedHLine::new(
                    v,
                    tc.graph_cursor_dim(),
                    egui_plot::LineStyle::dashed_dense(),
                ));
            }
            if let Some(t) = cursors.b {
                cursor_line(plot_ui, t, super::Cursor::B);
            }
            if let Some(v) = overlay.cursor_vb {
                plot_ui.add(TimedHLine::new(
                    v,
                    tc.graph_cursor_dim(),
                    egui_plot::LineStyle::dashed_dense(),
                ));
            }
        }
    }
}

/// Where the pointer reads on the main plot: see [`Graph::hover_at`].
struct Hover<'f> {
    /// On screen: the reading it snapped to, or the pointer.
    at: egui::Pos2,
    /// The height and the time it reads at.
    y: f64,
    t: f64,
    /// Inside an overload.
    overload: bool,
    series: Vec<super::hover::HoverSeries<'f>>,
    /// Read where a tap left the crosshair, not under a pointer.
    pinned: bool,
}

/// The main plot, configured: `height` tall, panned by a plain drag along
/// X when `allow_x_drag`, with its axes, and a Y grid of `grid_step`s with
/// fainter lines between them (`axes::round_grid_marks`), or without one
/// egui_plot's decades, of whole numbers for `levels`.
fn main_plot(
    height: f32,
    allow_x_drag: bool,
    x_axis: AxisHints<'static>,
    y_axes: Vec<AxisHints<'static>>,
    levels: bool,
    grid_step: Option<f64>,
    left_axis: f32,
) -> Plot<'static> {
    let mut plot = Plot::new("main_plot")
        .height(height)
        .allow_drag(Vec2b::new(allow_x_drag, false))
        // handle_interaction owns the Ctrl+wheel zoom: it reads the same
        // `zoom_delta` egui_plot would, so leaving egui_plot's own zoom on
        // applies the tick twice — once to `time_window_secs`, once to the
        // transform the frame is drawn with. It gates nothing else; the
        // Shift+drag bbox is ours. egui_plot's own boxed zoom, on a
        // right-drag, would draw a box the view pinned below undoes;
        // the right button opens the plot's menu instead.
        .allow_zoom(Vec2b::FALSE)
        .allow_boxed_zoom(false)
        // Its drag-an-axis zoom would show a resize cursor over the axes
        // and jitter the view the per-frame `reset` pins back.
        .allow_axis_zoom_drag(false)
        .allow_scroll(Vec2b::new(false, false))
        .allow_double_click_reset(false)
        .reset()
        .custom_x_axes(vec![x_axis])
        .custom_y_axes(y_axes)
        .y_axis_min_width(left_axis)
        // The hover is ours, painted after `plot.show`: egui_plot's
        // snaps to the nearest drawn point and reads the height there, so
        // one number was a reading or a height with nothing to say which.
        .show_x(false)
        .show_y(false);
    // egui_plot's own range, set here as `time_marks` reckons with it.
    plot = plot
        .grid_spacing(egui::Rangef::new(MIN_GRID_SPACING, 300.0))
        .x_grid_spacer(time_marks);
    if let Some(step) = grid_step {
        let minor = axes::minor_step(step, if levels { 1.0 } else { 0.0 });
        plot = plot.y_grid_spacer(move |input: GridInput| {
            // Lines egui_plot would find too close to draw are not made.
            let minor = minor.filter(|&m| m > input.base_step_size);
            axes::round_grid_marks(input.bounds.0, input.bounds.1, step, minor)
                .into_iter()
                .map(|(value, step_size)| GridMark { value, step_size })
                .collect()
        });
    } else if levels {
        plot = plot.y_grid_spacer(whole_number_marks);
    }
    plot
}

impl Graph {
    /// Build segment and gap data for a slice of history, suitable for
    /// passing to egui_plot. Only the points in `[start, end)` are visited.
    pub(super) fn build_segments_for_range(&self, start: usize, end: usize) -> SegmentsAndGaps {
        let mut segments: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut gaps: Vec<(f64, f64, GapKind)> = Vec::new();
        // Room for an unbroken trace, as most are: growing to half a million
        // points copies them several times over.
        let mut current_segment: Vec<[f64; 2]> = Vec::with_capacity(end.saturating_sub(start));
        // Only the trace's first point looks back past the slice: to the
        // over-range reading it opened on, if it did.
        let mut prev_time: Option<Instant> = if start == 0 {
            self.time_before(0)
        } else {
            None
        };

        for i in start..end {
            let point = &self.history[i];
            let t = self.elapsed_secs(point.time);

            if let Some(prev) = prev_time
                && let Some(kind) = self.breaks_before(prev, point)
            {
                // Through the same helper the minimap's level appends with,
                // so the plot's bands and the strip's cannot come to describe
                // one interruption differently.
                gaps.extend(self.gap_entries(prev, point, kind).into_iter().flatten());
                if !current_segment.is_empty() {
                    segments.push(std::mem::take(&mut current_segment));
                }
            }

            current_segment.push([t, point.value]);
            prev_time = Some(point.time);
        }

        if !current_segment.is_empty() {
            segments.push(current_segment);
        }

        (segments, gaps)
    }

    /// Build the drawable segments of one overlay whose points fall within
    /// `[x_min, x_max]`, plus one point either side so a line reaching the
    /// edge of the view is not clipped to nothing.
    ///
    /// Deliberately separate from `build_segments_for_range` rather than
    /// generalising it: that one also derives the gap ranges the bands and
    /// dropout markers are drawn from, and its data-loss split is subtle and
    /// tested. Overlays draw no bands and no markers. Their points keep their
    /// own times, so they break on their own: at a point with no value (over
    /// range, or a lost link) and across a silence longer than the gap
    /// threshold, as the plotted series does. Where the plotted series is over
    /// range says nothing about a sub-value beside it.
    pub(super) fn build_overlay_segments_for_range(
        &self,
        o: &OverlaySeries,
        x_min: f64,
        x_max: f64,
    ) -> Vec<Vec<[f64; 2]>> {
        let (start, end) = self.time_index_range(&o.points, |p| p.time, x_min, x_max);
        let start = start.saturating_sub(1);
        let end = (end + 1).min(o.points.len());
        let mut segments: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut current: Vec<[f64; 2]> = Vec::with_capacity(end.saturating_sub(start));
        let mut prev_time: Option<Instant> = None;

        for &point in o.points.range(start..end) {
            if let Some(prev) = prev_time
                && self.silent_between(prev, point.time)
                && !current.is_empty()
            {
                segments.push(std::mem::take(&mut current));
            }
            prev_time = Some(point.time);

            match point.value {
                Some(v) => current.push([self.elapsed_secs(point.time), v]),
                None if !current.is_empty() => segments.push(std::mem::take(&mut current)),
                None => {}
            }
        }

        if !current.is_empty() {
            segments.push(current);
        }
        segments
    }

    /// The drawn overlays the user has not switched off, paired with their
    /// index.
    ///
    /// The index is the overlay's position among the kept ones, which is what
    /// keys its colour and line style — so hiding one, or an axis shed for
    /// width, does not reshuffle the palette of the others.
    pub(super) fn shown_overlays(&self) -> impl Iterator<Item = (usize, &OverlaySeries)> {
        let units = self.drawn_units();
        self.overlays
            .iter()
            .enumerate()
            .filter(move |(_, o)| units.contains(&o.unit.as_str()) && !self.is_hidden(o))
    }

    /// The unit a kept trace is in; the plotted unit for one no longer kept.
    pub(super) fn overlay_unit(&self, label: &str) -> &str {
        self.overlays
            .iter()
            .find(|o| o.label == label)
            .map_or(self.current_unit.as_str(), |o| o.unit.as_str())
    }

    /// The sub-value traces actually drawn over `[x_min, x_max]`.
    ///
    /// Leaves out the ones the user switched off, and the ones with no points
    /// in this window.
    pub(super) fn visible_overlay_traces(&self, x_min: f64, x_max: f64) -> Vec<OverlayTrace> {
        self.shown_overlays()
            .filter_map(|(k, o)| {
                let segments = self.build_overlay_segments_for_range(o, x_min, x_max);
                (!segments.is_empty()).then(|| (k, o.label.clone(), segments))
            })
            .collect()
    }

    /// Colour and line style of one overlay trace.
    ///
    /// Keyed on the overlay's index — never on a hash of its label, which
    /// would reshuffle the palette when a sub-value appears or disappears
    /// mid-capture. The line style carries the same information without
    /// colour, as `.claude/rules/gui.md` requires — unless the user chose
    /// solid lines (`solid`, Settings → Graph lines). Even then a fourth
    /// trace, which shares the first one's colour, keeps its pattern.
    pub(super) fn overlay_color_and_style(
        tc: &ThemeColors,
        index: usize,
        solid: bool,
    ) -> (egui::Color32, egui_plot::LineStyle) {
        let style = match index % 4 {
            _ if solid && index < OVERLAY_COLORS => egui_plot::LineStyle::Solid,
            0 => egui_plot::LineStyle::dashed_loose(),
            1 => egui_plot::LineStyle::dotted_loose(),
            2 => egui_plot::LineStyle::dashed_dense(),
            _ => egui_plot::LineStyle::dotted_dense(),
        };
        (tc.graph_overlay(index), style)
    }

    /// The plotted unit's axis, on the left. On a grid of round steps
    /// (`grid_step`) every whole step carries a label, written
    /// to the step's decimals like the right axes', and beside those in the
    /// colour of the plotted line (`beside`).
    fn left_axis(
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
    fn right_axes(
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
    fn right_axis_labels(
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
    fn paint_stacked_ticks(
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

    /// Render the main graph.
    pub fn show_main(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        markers: &Markers,
        limits: Option<super::WatchedLimits>,
        digits: super::ReadingDigits,
    ) {
        let (view_min, view_max) = self.view_bounds();
        let in_view = self.markers_between(markers, view_min, view_max);
        let glow = self.glow(ui.input(|i| i.time)).map(|(glow, changes_in)| {
            // Only while it shows: a frame when the hold ends, then one
            // after another through the fade.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(changes_in));
            glow
        });

        let (vis_start, vis_end) = self.visible_index_range(view_min, view_max);
        // Drawn lines are thinned to a few points per bucket about half a
        // pixel wide; everything that answers with a value (statistics,
        // cursors, crossings, the hover, the Y range) still reads the full
        // slice. At a whole pixel, a column could fall between two buckets'
        // vertical strokes and a dense band drew with dark streaks through
        // it. The width is taken before the plot, axis included, so it errs
        // finer.
        let bucket = bucket_secs(
            (view_max - view_min)
                / f64::from(2.0 * ui.available_width() * ui.ctx().pixels_per_point()),
        );
        // The dashed and dotted lines are built from further left, so the
        // pattern they carry from anchor to anchor stays on the line as the
        // view moves (`pattern.rs`).
        let (anchor_secs, draw_min) = anchor_layout(
            view_min,
            bucket,
            (view_max - view_min) / f64::from(ui.available_width()),
        );
        self.dash_phases
            .begin_frame(draw_min, view_max + anchor_secs);
        let phases = RefCell::new(std::mem::take(&mut self.dash_phases));
        let patterns = Patterns {
            anchor_secs,
            phases: &phases,
        };
        let ref_values = self.ref_lines.values().to_vec();
        let traces = self.take_traces(TracesKey {
            revision: self.revision,
            view: (view_min, view_max),
            bucket,
            draw_min,
            shown: self.shown_overlays().map(|(i, _)| i).collect(),
            fixed_y: self.y_axis.fixed,
            envelope: self.show_envelope.then(|| self.envelope_window.value()),
            thresholds: if !self.crossing_levels().is_empty() {
                ref_values.clone()
            } else {
                Vec::new()
            },
        });
        // Overload spans, including one still in progress. Used both to draw
        // the bands and to answer the crosshair tooltip, which is the only
        // non-visual cue available — `Span` is never a hover target.
        let overload_spans: Vec<(f64, f64)> = traces
            .gaps
            .iter()
            .filter(|(_, _, kind)| *kind == GapKind::Overload)
            .map(|&(a, b, _)| (a, b))
            .chain(self.pending_overload_span())
            .collect();

        // The user's range, or the one the readings in view take.
        let y_range = if self.y_axis.fixed {
            self.y_range_for_view(view_min, view_max, true)
        } else {
            traces.auto_y
        };
        let (y_min, y_max) = y_range.unwrap_or((-1.0, 1.0));
        self.update_histogram(ui, l10n, vis_start..vis_end, (y_min, y_max));

        // The time labels' row whether or not there are any: egui_plot sizes
        // it from the previous frame's, and the plot would move with them.
        let time_row = time_row_height(ui);
        // The plot's whole area, axes included, as egui_plot is about to
        // allocate it, and the body the time axis leaves of it.
        let plot_height = ui.available_height();
        let body_height = plot_height - time_row;

        let right = self.right_axes(ui, &traces.targets, (y_min, y_max), (body_height, time_row));
        self.axis_maps.clone_from(&right.maps);
        let grid_step = right.step;
        let map_of = |label: &str| right.map_of(self.overlay_unit(label));

        // Sub-value traces over the same window as the main series, minus
        // any the user switched off in the toolbar's Show: group, and any in
        // a unit with no axis in view to read them against.
        let overlay_traces: Vec<&DrawnOverlay> = traces
            .overlays
            .iter()
            .filter(|overlay| {
                let (_, label, _) = &overlay.trace;
                self.overlay_unit(label) == self.current_unit || map_of(label).is_some()
            })
            .collect();
        let trace_maps: Vec<Option<AxisMap>> = overlay_traces
            .iter()
            .map(|overlay| map_of(&overlay.trace.1))
            .collect();

        // An axis with nothing to span — no reading in view, or a view no
        // wider than its one reading — is drawn from -1 to 1, on either
        // side of a zero nothing was read at: it carries no labels.
        let mut y_axes = vec![match y_range {
            Some(_) => {
                let beside = (!right.maps.is_empty()).then(|| tc.graph_line());
                self.left_axis(ui, grid_step, beside)
            }
            None => unlabelled(AxisHints::new_y()),
        }];
        // The right axes share one column, their labels painted once the plot
        // is drawn (`paint_stacked_ticks`); egui_plot only keeps its width.
        let (right_labels, column_width) = self.right_axis_labels(ui, tc, &right, &overlay_traces);
        if !right_labels.is_empty() {
            let column_width = self.widest(ui, "right axes", column_width);
            y_axes.push(unlabelled(
                AxisHints::new_y()
                    .placement(egui_plot::HPlacement::Right)
                    .min_thickness(column_width + RIGHT_AXIS_MARGIN),
            ));
        }
        // A view no wider than its one reading, or than none, has no span
        // of time to label: the axis's zero is painted in its row instead.
        let time_labelled = view_max > view_min;
        let x_axis = if time_labelled {
            self.time_axis(ui, &in_view, (view_min, view_max))
        } else {
            unlabelled(AxisHints::new_x())
        };
        let x_axis = x_axis.min_thickness(time_row);

        let ref_labels: Vec<String> = self.ref_lines.labels().map(str::to_string).collect();
        let cursors = self.cursors;
        // The lines the plot draws over the data and the labels painted on
        // them after, from one place so their values cannot disagree.
        let overlay = OverlayLabelData {
            show_mean: self.show_mean,
            mean_value: self.visible_stats().and_then(|s| s.avg()),
            show_ref: self.show_ref_line,
            ref_values,
            ref_labels,
            limit_lines: self.limit_lines(limits),
            cursors,
            cursor_va: cursors
                .a
                .and_then(|t| self.nearest_point(t).map(|(_, v)| v)),
            cursor_vb: cursors
                .b
                .and_then(|t| self.nearest_point(t).map(|(_, v)| v)),
            // Each the reading the cursor is on, as the meter showed it.
            cursor_texts: [cursors.a, cursors.b].map(|t| {
                let (at, v) = self.nearest_point(t?)?;
                let key = self.current_series.as_deref();
                let (number, unit) = self.point_text(key, &self.current_unit, [at, v], digits);
                Some(format!("{number} {unit}").trim_end().to_string())
            }),
            marker_times: in_view.iter().map(|&(t, _)| t).collect(),
            overlay_unit: self.current_unit.clone(),
            other_decimals: self.decimals(false),
            levels: self.levels,
            view_max,
            mean_color: tc.graph_mean(),
            ref_color: tc.graph_ref(),
            limit_color: tc.status_error(),
            cursor_color: tc.graph_cursor(),
            halo_color: tc.plot_background(),
        };
        let mut frame = MainFrame {
            view: (view_min, view_max),
            y: (y_min, y_max),
            traces: &traces,
            overload_spans,
            overlay_traces,
            trace_maps,
            in_view,
            glow,
            solid_lines: self.solid_lines,
            empty_note: self.empty_note(ui, l10n, tc, overlay.limit_lines.iter().map(|&(v, _)| v)),
        };

        // The axes' strips around the plot body take the menu's right-click
        // too.
        let complete_rect = egui::Rect::from_min_size(
            ui.cursor().min,
            egui::vec2(ui.available_size_before_wrap().x, plot_height),
        );
        // Plain drag-to-pan is allowed even in live mode — starting a drag
        // drops out of live (see handle_interaction). Bbox and shift-drag
        // always suppress the built-in pan.
        let allow_x_drag = !ui.input(|i| i.modifiers.shift) && self.box_zoom.is_none();
        // Among sub-values the axis takes in each one's readings as they
        // come and go, so it keeps the room its labels have needed.
        let keeps_room = self.has_series_row();
        let left_axis = if keeps_room {
            self.widest(ui, "left axis", super::LEFT_AXIS_ROOM)
        } else {
            super::LEFT_AXIS_ROOM
        };
        let plot = main_plot(
            plot_height,
            allow_x_drag,
            x_axis,
            y_axes,
            self.levels,
            grid_step,
            left_axis,
        );
        let PlotResponse {
            response,
            transform,
            ..
        } = plot.show(ui, |plot_ui| frame.draw(plot_ui, &patterns, tc, &overlay));

        self.dash_phases = phases.into_inner();
        // Not of the first reading alone: the axis of its sliver of a range
        // has the longest labels, for that moment.
        if keeps_room && time_labelled && y_range.is_some() {
            let left_axis = response.rect.left() - complete_rect.left();
            self.widest(ui, "left axis", left_axis);
        }
        self.plot_rect = Some(response.rect);
        self.plot_transform = Some(transform);
        let body = response.rect;
        let hover = self.hover_at(ui, l10n, tc, &frame, &response, &transform);
        // Once: written back every frame, a pin would walk along the line.
        if let (Some(hover), Some(pin)) = (hover.as_ref(), self.pin.as_mut())
            && hover.pinned
            && !pin.on_reading
        {
            (pin.t, pin.y, pin.on_reading) = (hover.t, hover.y, true);
        }
        // The crosshair under the labels, where egui_plot's sat: on the
        // reading it snapped to, or on the pointer.
        if let Some(hover) = hover.as_ref() {
            // The pointer's own crosshair, not one a tap left: that one
            // says nothing of where the pointer is.
            if !hover.pinned {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            let painter = ui.painter().with_clip_rect(body);
            let stroke = egui::Stroke::new(1.0, tc.graph_crosshair());
            painter.vline(hover.at.x, body.y_range(), stroke);
            painter.hline(body.x_range(), hover.at.y, stroke);
        }
        if !time_labelled {
            paint_time_origin(ui, body);
        }
        Self::paint_stacked_ticks(ui, body, &transform, &right.ticks, &right_labels);

        // Before the flags, which sit in the time axis's row and must stay
        // on top of it for their clicks.
        let mut openers = Self::axis_strips(ui, complete_rect, body);
        let (flag_click, flags) =
            Self::paint_marker_flags(ui, l10n, &transform, body, &frame.in_view, glow, tc);
        self.clicked_marker = flag_click
            .filter(|&(_, button)| button == egui::PointerButton::Primary)
            .map(|(number, _)| number);
        openers.flag = flag_click
            .filter(|&(_, button)| button == egui::PointerButton::Secondary)
            .map(|(number, _)| number);
        // The flags first: the labels lay themselves out around them.
        let labels =
            Self::paint_overlay_labels(ui, l10n, body, &transform, &overlay, &traces.drawn, flags);
        let rows = hover.as_ref().map(|hover| {
            let rows = hover_lines(l10n, &hover.series, hover.t, hover.overload, &|s, point| {
                self.hover_value(s, point, digits)
            });
            paint_hover_dots(
                ui,
                body,
                &transform,
                &hover.series,
                &rows,
                tc.plot_background(),
            );
            rows
        });
        // The height's tags and the readout over everything else.
        if let (
            Some(Hover {
                at,
                y,
                t,
                series,
                pinned,
                ..
            }),
            Some(rows),
        ) = (hover, rows)
        {
            let per_point = transform.dvalue_dpos()[1].abs();
            let max_decimals = if self.levels {
                overlay.other_decimals
            } else {
                usize::MAX
            };
            let bounds = transform.bounds();
            let prefix = axes::axis_prefix(&self.current_unit, bounds.min()[1], bounds.max()[1]);
            if let Some((left, right_tags)) = height_tags(
                y,
                per_point,
                &self.current_unit,
                prefix.as_ref(),
                &right.maps,
                max_decimals,
            ) {
                let left_color = if grid_step.is_some() {
                    tick_color(ui, tc.graph_line())
                } else {
                    ui.visuals().text_color()
                };
                let right_rows: Vec<_> = right_tags
                    .into_iter()
                    .map(|(i, text)| (text, right_labels[i].1))
                    .collect();
                paint_height_tags(
                    ui,
                    (complete_rect, body),
                    at.y,
                    &[(left, left_color)],
                    &right_rows,
                    tc.graph_crosshair(),
                );
            }
            // The time alone where no series has a reading. Not over the box
            // being drawn.
            if self.box_zoom.is_none() {
                let by_touch = pinned || ui.input(|i| i.any_touches());
                let unpin = pinned.then(|| tr!(l10n, "graph-unpin.a11y"));
                if show_hover_readout(
                    &response,
                    at,
                    &format_pointer_time(t),
                    &series,
                    &rows,
                    by_touch,
                    unpin.as_deref(),
                ) {
                    self.pin = None;
                }
            }
        }
        self.handle_interaction(ui, &response, &transform);
        self.show_context_menu(
            l10n,
            &response,
            &openers,
            &transform,
            &frame.in_view,
            &overlay,
            &labels,
            digits,
        );
        self.plot_id = Some(response.id);
        if response.has_focus() {
            // Left and Right scroll the view: without this egui also moves
            // the focus to the next widget that way.
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                );
            });
        }
        self.update_plot_a11y_label(ui, l10n, response.id, y_min, y_max, frame.in_view.len());
        if let Some(glow) = glow {
            speak_landing(ui, l10n, body, glow, &frame.in_view);
        }
        self.traces = Some(traces);
        // Draw a focus ring on the main plot body when it's keyboard-focused,
        // the plot's one Tab stop: egui_plot's axes take no focus.
        crate::a11y::paint_focus_ring(ui, &response);
    }

    /// Bin the histogram strip's bars, when it is shown, over the Y range
    /// drawn (`y`), so they sit at the heights of the values they count,
    /// into bins sized for the plot's extent they span, last frame's until
    /// it has one. Counted by bins, a plot settling by a pixel doesn't bin
    /// it again.
    fn update_histogram(
        &mut self,
        ui: &Ui,
        l10n: &Localizer,
        visible: std::ops::Range<usize>,
        y: (f64, f64),
    ) {
        let Some(place) = self.histogram_place else {
            self.histogram = None;
            return;
        };
        let plot = self.plot_rect.unwrap_or(ui.available_rect_before_wrap());
        let cursors = self.cursor_range();
        let key = super::figures::HistogramKey {
            view: self.readings_key(visible.clone()),
            interval: cursors.clone().map(|r| self.readings_key(r)),
            overloads: (
                self.overloads_in_view(visible.clone()),
                cursors.map(|r| self.overloads_in(r)),
            ),
            range: y,
            bins: super::histogram::target_bins(match place.dock {
                super::histogram::Dock::Side => plot.height(),
                super::histogram::Dock::Below => plot.width(),
            }),
            decimals: (self.decimals(true), self.decimals(false)),
            language: l10n.language().id,
        };
        self.bin_histogram(l10n, key, visible);
    }

    /// The time axis for `view`. A label is centred on its tick, so one
    /// whose half would pass the plot's right edge is left out: the window
    /// cuts it there, or the right axes' labels stand in its way. Left out
    /// rather than moved, so a label is only ever on its tick; the left end
    /// has the value axis's room to run into. The marker flags hang in the
    /// axis's row, so the time labels they would cover are left out too.
    /// The formatter runs before this frame's plot exists, so both are
    /// placed on last frame's.
    fn time_axis(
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

    /// The hover: where the pointer on the plot `response` reads, snapped to
    /// the reading near it — its place on screen, its height, the time it
    /// reads at and whether that is inside an overload. None off the plot
    /// body, and while the plot's menu is open: the readout under the
    /// pointer would cover the menu's entry, which opens where it is. With
    /// no pointer on the plot, where a tap pinned the crosshair
    /// ([`super::hover::Pin`]), read the same way.
    fn hover_at<'f>(
        &self,
        ui: &Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        frame: &'f MainFrame<'_>,
        response: &egui::Response,
        transform: &PlotTransform,
    ) -> Option<Hover<'f>> {
        let menu_open = egui::Popup::is_id_open(ui.ctx(), plot_menu_id());
        let body = response.rect;
        let pointer = response
            .hover_pos()
            .filter(|pos| !menu_open && body.contains(*pos));
        let pinned = pointer.is_none();
        let pos = match pointer {
            Some(pos) => pos,
            // Not under a dialog or an open menu or dropdown: the readout
            // is a tooltip, which egui draws over everything and which, for
            // its × button, takes the pointer.
            None => {
                let covered = menu_open
                    || egui::Popup::is_any_open(ui.ctx())
                    || ui.ctx().memory(|m| m.top_modal_layer().is_some());
                self.pin_on_screen(transform, body).filter(|_| !covered)?
            }
        };
        // The plotted series' name as the screen shows it, which the hover's
        // row names it by. The lines themselves are unnamed: nothing reads
        // their names now that the hover is ours.
        let main_name = self
            .series_text(l10n, &self.plotted_series_name())
            .into_owned();
        let series = self.hover_series(
            l10n,
            tc,
            &main_name,
            &frame.traces.segments,
            &frame.overlay_traces,
            &frame.trace_maps,
        );
        let p = transform.value_from_position(pos);
        let radius = ui.style().interaction.interact_radius;
        let reach = |dx: f32| transform.value_from_position(pos + egui::vec2(dx, 0.0)).x;
        let [t, y] = reading_near(
            &series,
            (reach(-radius), reach(radius)),
            frame.view,
            pos,
            radius,
            |t, h| transform.position_from_point(&PlotPoint::new(t, h)),
        )
        .unwrap_or([p.x, p.y]);
        // Strictly inside: a band's edges are readings that keep their
        // values.
        let overload = frame.overload_spans.iter().any(|&(a, b)| a < t && t < b);
        // A height off at infinity, as a Y range of "inf" gives, has no place
        // on screen: the crosshair stays on the pointer.
        let at = Some(transform.position_from_point(&PlotPoint::new(t, y)))
            .filter(|at| at.is_finite())
            .unwrap_or(pos);
        Some(Hover {
            at,
            y,
            t,
            overload,
            series,
            pinned,
        })
    }

    /// Where the pinned crosshair is on the plot `body`, if there is one in
    /// this history and its time is in view. Its height is kept on the
    /// plot: the Y range may have moved on without it.
    pub(super) fn pin_on_screen(
        &self,
        transform: &PlotTransform,
        body: egui::Rect,
    ) -> Option<egui::Pos2> {
        let pin = self.pin.filter(|pin| pin.epoch == self.history_epoch)?;
        let pos = transform.position_from_point(&PlotPoint::new(pin.t, pin.y));
        (pos.x.is_finite() && body.x_range().contains(pos.x))
            .then(|| egui::pos2(pos.x, pos.y.clamp(body.top(), body.bottom())))
    }

    /// Set an AccessKit label on the plot that summarizes current state so
    /// screen readers have a text alternative to the pixels. Throttled: the
    /// label is only re-formatted when the underlying state changes.
    fn update_plot_a11y_label(
        &mut self,
        ui: &Ui,
        l10n: &Localizer,
        plot_id: egui::Id,
        y_min: f64,
        y_max: f64,
        markers_in_view: usize,
    ) {
        use std::hash::{Hash, Hasher};
        let last_value = self.history.back().map(|p| p.value);
        let spoken_histogram = self.histogram.as_ref().map_or("", |b| b.spoken.as_str());
        // Only the traces actually drawn are spoken: a sub-value the user
        // switched off is not on screen, so announcing it would describe a
        // graph that isn't there.
        // Each with its unit when it is on a right axis of its own.
        let shown_labels: Vec<(&str, Option<&str>)> = self
            .shown_overlays()
            .map(|(_, o)| {
                let own_axis = o.unit != self.current_unit;
                (o.label.as_str(), own_axis.then_some(o.unit.as_str()))
            })
            .collect();
        let sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.time_window_secs.to_bits().hash(&mut h);
            // Quantize y bounds before hashing. Otherwise sub-pixel jitter
            // from animated auto-fit (and last-bit f64 noise from plot
            // transforms) busts the cache every frame, defeating the
            // throttle and forcing a fresh format! per render.
            quantize_for_hash(y_min).hash(&mut h);
            quantize_for_hash(y_max).hash(&mut h);
            self.history.len().hash(&mut h);
            // The words are the language's.
            l10n.language().id.hash(&mut h);
            self.live.hash(&mut h);
            last_value.map(f64::to_bits).hash(&mut h);
            self.current_unit.hash(&mut h);
            // Which series is plotted, and what is drawn beside it, are both
            // spoken below — so both have to bust the cache.
            self.current_series.as_deref().unwrap_or("").hash(&mut h);
            self.main_label.hash(&mut h);
            shown_labels.hash(&mut h);
            // What an empty plot says, in place of a last reading.
            self.empty_spoken(l10n).hash(&mut h);
            // Mode + display_raw drive the spoken last-reading; if either
            // changes (e.g. mode switch during paused playback) the label
            // must follow.
            self.current_mode.as_deref().unwrap_or("").hash(&mut h);
            self.last_display_raw.as_deref().unwrap_or("").hash(&mut h);
            // The over-range state is announced below, so it has to bust the
            // cache — otherwise the band appears with no spoken counterpart.
            self.breaks.kind.is_some().hash(&mut h);
            markers_in_view.hash(&mut h);
            spoken_histogram.hash(&mut h);
            h.finish()
        };
        if sig != self.a11y_label_sig {
            let also = if shown_labels.is_empty() {
                String::new()
            } else {
                let named: Vec<String> = shown_labels
                    .iter()
                    .map(|&(label, unit)| {
                        let label = self.series_text(l10n, label);
                        match unit {
                            Some(unit) => tr!(
                                l10n,
                                "graph-plot-a11y-also-axis",
                                series = label,
                                unit = crate::display::spoken_unit(l10n, unit, "")
                            )
                            .into_owned(),
                            None => label.into_owned(),
                        }
                    })
                    .collect();
                let separator = tr!(l10n, "graph-plot-a11y-also-separator");
                tr!(
                    l10n,
                    "graph-plot-a11y-also",
                    series = named.join(&*separator)
                )
                .into_owned()
            };
            self.a11y_label_sig = sig;
            let unit = if self.current_unit.is_empty() {
                ""
            } else {
                &self.current_unit
            };
            let state = tr!(
                l10n,
                "graph-plot-a11y-state",
                state = if self.live { "live" } else { "paused" }
            );
            // Prefer the meter's own raw display string for the spoken
            // reading — it already encodes range/scale (e.g. "  1.234"
            // for a 22 V range vs " 12.34" for a 220 V range), so AT
            // users hear what sighted users see. Fall back to the f64
            // value only if the protocol doesn't provide display_raw.
            let reading = match (self.last_display_raw.as_deref(), last_value) {
                // Over range is the present state, so it outranks the last
                // plotted value — which is stale by definition while the
                // meter has nothing to measure. The band is otherwise a
                // purely visual cue.
                _ if self.breaks.overloaded() => tr!(l10n, "graph-plot-a11y-over-range"),
                // Units by name, as the reading says them.
                (Some(raw), _) => tr!(
                    l10n,
                    "graph-plot-a11y-reading",
                    value = crate::display::spoken_amount(l10n, raw.trim(), unit)
                ),
                (None, Some(v)) => {
                    let value = format!("{v:.prec$}", prec = self.decimals(true));
                    let value = crate::display::spoken_amount(l10n, &value, unit);
                    tr!(l10n, "graph-plot-a11y-reading", value = value)
                }
                (None, None) => self
                    .empty_spoken(l10n)
                    .unwrap_or_else(|| tr!(l10n, "graph-plot-a11y-no-data")),
            };
            // The plot draws several traces at once for a multi-display
            // meter, and which one the axis belongs to is otherwise purely
            // visual — the sample on its **Plot:** chip.
            let series = match (self.current_series.as_deref(), self.main_label) {
                (Some(series), _) => Some(l10n.label(TextKind::Aux, series)),
                (None, Some(label)) => Some(l10n.main_label(label)),
                (None, None) => None,
            };
            let title = match series {
                Some(series) => tr!(l10n, "graph-plot-a11y-title-series", series = series),
                None => tr!(l10n, "graph-plot-a11y-title"),
            };
            let markers = match markers_in_view {
                0 => String::new(),
                n => tr!(l10n, "graph-plot-a11y-markers", count = n).into_owned(),
            };
            // Whole seconds, as the window is written: `{:.0}`'s rounding.
            let seconds = format!("{:.0}", self.time_window_secs)
                .parse::<i64>()
                .unwrap_or(0);
            let window = tr!(l10n, "graph-plot-a11y-window", seconds = seconds);
            // In the prefix the axis is written in.
            let prefix = axes::axis_prefix(unit, y_min, y_max);
            let (y_min, _) = axes::in_prefix(prefix.as_ref(), unit, y_min);
            let (y_max, axis_unit) = axes::in_prefix(prefix.as_ref(), unit, y_max);
            let y_axis = tr!(
                l10n,
                "graph-plot-a11y-y-axis",
                min = format!("{y_min:.3}"),
                max = crate::display::spoken_amount(l10n, &format!("{y_max:.3}"), axis_unit)
            );
            let samples = tr!(l10n, "graph-plot-a11y-samples", count = self.history.len());
            let sentences = [
                &*title,
                &*window,
                &*y_axis,
                &*samples,
                &also,
                &markers,
                spoken_histogram,
                &*state,
                &*reading,
            ];
            let separator = tr!(l10n, "graph-plot-a11y-separator");
            self.a11y_label = sentences
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(&*separator);
        }
        crate::a11y::set_accessible_label(ui, plot_id, &self.a11y_label);
    }

    /// Click areas over the left value axis and the time axis, beside and
    /// under `plot` in `complete`, for the menu to open from: egui_plot's own
    /// axis widgets only hover. Clicks only, so neither is a Tab stop.
    fn axis_strips(ui: &Ui, complete: egui::Rect, plot: egui::Rect) -> MenuOpeners {
        let strip = |rect: egui::Rect, salt: &str| {
            ui.interact(rect, ui.scope_id().with(salt), egui::Sense::CLICK)
        };
        MenuOpeners {
            value: strip(
                egui::Rect::from_min_max(
                    egui::pos2(complete.left(), plot.top()),
                    egui::pos2(plot.left(), plot.bottom()),
                ),
                "value_axis_menu",
            ),
            time: strip(
                egui::Rect::from_min_max(
                    egui::pos2(plot.left(), plot.bottom()),
                    egui::pos2(plot.right(), complete.bottom()),
                ),
                "time_axis_menu",
            ),
            flag: None,
        }
    }
}
