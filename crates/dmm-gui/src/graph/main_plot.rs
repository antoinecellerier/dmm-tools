//! The main plot: one frame of it, from the readings in view to what is
//! painted over it, and the layers inside it — the traces, the bands and
//! edges of the interruptions, the markers, the guide lines and the cursors.

use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Ui, Vec2b};
use egui_plot::{
    AxisHints, GridInput, GridMark, Line, Plot, PlotBounds, PlotPoints, PlotResponse, PlotUi,
    Points, Span, VLine,
};
use std::cell::RefCell;

use super::axes::{self, AxisMap};
use super::cursors::Cursor;
use super::empty::{EmptyNote, paint_time_origin};
use super::hover::{
    Hover, height_tags, hover_lines, paint_height_tags, paint_hover_dots, show_hover_readout,
};
use super::jump::Glow;
use super::labels::OverlayLabelData;
use super::minimap::bucket_secs;
use super::pattern::{PatternKey, Patterns, SegmentedLine, TimedHLine, anchor_layout};
use super::plot_axes::{
    LEFT_AXIS_ROOM, RIGHT_AXIS_MARGIN, tick_color, time_row_height, unlabelled, whole_number_marks,
};
use super::spoken::speak_landing;
use super::time::{MIN_GRID_SPACING, format_pointer_time, time_marks};
use super::traces::{DrawnOverlay, Traces, TracesKey};
use super::{GapKind, Graph};
use crate::markers::Markers;
use crate::theme::ThemeColors;

/// What the main plot draws this frame, worked out before it is shown: the
/// plot's closure draws from it, and what is painted after the plot — the
/// hover, the flags, the menu — reads it. The labelled horizontal lines are
/// [`OverlayLabelData`]'s; everything else drawn is here.
pub(super) struct MainFrame<'m> {
    /// The time range in view, and the Y range drawn.
    pub(super) view: (f64, f64),
    y: (f64, f64),
    /// The lines, the gaps and the crossings.
    pub(super) traces: &'m Traces,
    /// Overload spans, including one still in progress. Used both to draw
    /// the bands and to answer the crosshair tooltip, which is the only
    /// non-visual cue available — `Span` is never a hover target.
    pub(super) overload_spans: Vec<(f64, f64)>,
    /// The sub-value traces drawn, each with the map of its axis when it is
    /// on one of its own.
    pub(super) overlay_traces: Vec<&'m DrawnOverlay>,
    pub(super) trace_maps: Vec<Option<AxisMap>>,
    /// The markers in view, at their times.
    in_view: Vec<(f64, &'m crate::markers::Marker)>,
    /// What the last jump landed on, drawn heavier while it shows.
    glow: Option<Glow>,
    /// The user chose solid sub-value lines.
    solid_lines: bool,
    /// The sentence of a plot with nothing in it.
    empty_note: Option<EmptyNote>,
}

impl Graph {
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
            self.widest(ui, "left axis", LEFT_AXIS_ROOM)
        } else {
            LEFT_AXIS_ROOM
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
                cursor_line(plot_ui, t, Cursor::A);
            }
            if let Some(v) = overlay.cursor_va {
                plot_ui.add(TimedHLine::new(
                    v,
                    tc.graph_cursor_dim(),
                    egui_plot::LineStyle::dashed_dense(),
                ));
            }
            if let Some(t) = cursors.b {
                cursor_line(plot_ui, t, Cursor::B);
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
