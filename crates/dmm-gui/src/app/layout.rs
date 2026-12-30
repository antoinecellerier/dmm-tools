//! The window's panels and the columns that stack them — the reading with
//! its remote controls, the specs and the stats — plus the specs section variants, the
//! big meter toggle that cycles the reading to full screen and back, and the
//! window and panel sizes kept for the next launch.

use crate::app::shortcuts::Shortcut;
use dmm_lib::specs::{ModeSpecInfo, SpecInfo};
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, RichText, Ui};

use super::stats_panel::StatsPlace;
use super::{App, BigMeterMode, Sizing, frame_panel, on_frame};
use crate::a11y::ResponseA11yExt;
use crate::display;
pub(super) use crate::settings::Panel;
use crate::settings::{DEFAULT_WINDOW_SIZE, SIDE_PANEL_MAX_WIDTH, SIDE_PANEL_MIN_WIDTH};
use crate::specs;

/// The least width left to the column that takes what the others leave:
/// the others give way to it, down to their own least.
const FLEXIBLE_MIN_WIDTH: f32 = 300.0;

/// How wide each of a window's columns is drawn, `available` points to
/// share and `wishes` the widths kept for them. The column at `flexible`
/// has none: it takes the rest.
///
/// The others take their wish within the range a column may have, on whole
/// points. Where that leaves the flexible column under its least, each
/// gives up the same share of what it has over its own, so a window made
/// narrower squeezes them and one made wider gives the widths back: the
/// wishes are never written from here.
pub(super) fn column_widths(available: f32, wishes: &[f32], flexible: usize) -> Vec<f32> {
    let mut widths: Vec<f32> = wishes
        .iter()
        .map(|w| w.clamp(SIDE_PANEL_MIN_WIDTH, SIDE_PANEL_MAX_WIDTH))
        .collect();
    let Some(rest) = widths.get_mut(flexible) else {
        return widths;
    };
    *rest = 0.0;
    let taken: f32 = widths.iter().sum();
    let fixed = (widths.len() - 1) as f32;
    let spare = taken - fixed * SIDE_PANEL_MIN_WIDTH;
    let over = (taken + FLEXIBLE_MIN_WIDTH - available).clamp(0.0, spare);
    for (i, width) in widths.iter_mut().enumerate() {
        if i == flexible {
            continue;
        }
        if spare > 0.0 {
            *width -= (*width - SIDE_PANEL_MIN_WIDTH) * over / spare;
        }
        *width = width.round();
    }
    let taken: f32 = widths.iter().sum();
    widths[flexible] = (available - taken).max(0.0);
    widths
}

/// The column beside the graph in the default two-column layout, for tests
/// that draw a column on its own.
#[cfg(test)]
pub(super) const SIDE_COLUMN: &[Panel] =
    &[Panel::Reading, Panel::Specifications, Panel::Statistics];

/// The default one-column layout's column, for the same tests.
#[cfg(test)]
pub(super) const ONE_COLUMN: &[Panel] = &Panel::ALL;

/// The page scrollers a window of panels ends up with, one a column.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "tests read whether a column had to scroll")
)]
pub(super) struct Columns {
    /// The column holding the reading.
    pub(super) reading: egui::scroll_area::ScrollAreaOutput<()>,
    /// The column that takes the spare width, when it is another one.
    pub(super) graph: Option<egui::scroll_area::ScrollAreaOutput<()>>,
    /// Any other column.
    pub(super) rest: Vec<egui::scroll_area::ScrollAreaOutput<()>>,
}

/// What a column measured of itself last frame, for sizing the part of it
/// that takes the height the rest leaves.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct ColumnHeights {
    /// The panels under that part.
    pub(super) tail: f32,
    /// The panels between the graph and the recording inside it.
    pub(super) middle: f32,
}

/// Which of its two forms each panel of a column takes: the full one, or
/// the short one that leaves the height to the graph or the recording.
///
/// The choice is made from the column's size and from fixed budgets, never
/// from what the panels measure: a reading's sub-values and a range's
/// specifications come and go with the dial, and a form that followed them
/// would change under the user's eyes. What a panel draws past its budget
/// comes off the graph or the log, which take what is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Forms {
    pub(super) reading_full: bool,
    pub(super) stats_full: bool,
    pub(super) specs_full: bool,
}

/// What the reading asks of its column, for [`Forms::for_column`].
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ReadingRoom {
    /// How many sub-values the reading shows.
    pub(super) sub_values: usize,
    /// Whether the layout asks for the reading larger than standard: the
    /// one-line form, which is smaller, is then not offered.
    pub(super) enlarged: bool,
    /// The size the value was last drawn at.
    pub(super) size: f32,
}

impl ReadingRoom {
    /// The reading at its standard size with `sub_values` sub-values.
    #[cfg(test)]
    pub(super) fn standard(sub_values: usize) -> Self {
        Self {
            sub_values,
            enlarged: false,
            size: display::BASE_READING_FONT_SIZE,
        }
    }

    /// The height the reading takes over its standard form's, in points:
    /// the value's row, the mode line under it and the sub-value rows all
    /// grow with the value.
    fn extra(self) -> f32 {
        let over = (self.size - display::BASE_READING_FONT_SIZE).max(0.0);
        over * (1.7 + 0.5 * self.sub_values as f32)
    }
}

impl Forms {
    /// A column with neither the graph nor the recording: the panels have
    /// its height to themselves.
    pub(super) const FULL: Self = Self {
        reading_full: true,
        stats_full: true,
        specs_full: true,
    };

    fn full(self, panel: Panel) -> bool {
        match panel {
            Panel::Reading => self.reading_full,
            Panel::Statistics => self.stats_full,
            Panel::Specifications => self.specs_full,
            Panel::Graph | Panel::Recording => true,
        }
    }

    /// The forms for a column `width` by `height` that holds `panels`,
    /// with controls `scale` times the Compact density's height.
    ///
    /// The panels start short and take their full form one at a time, the
    /// reading first, then the statistics, then the specifications, while
    /// the graph or the log keeps a comfortable height. Beside the graph
    /// the specifications stay a line: their height changes with the range,
    /// and the plot would jump at every auto-range step. A column too
    /// narrow for the reading's one line has the full reading whatever its
    /// height: that form is the one built for a narrow column.
    pub(super) fn for_column(
        panels: &[Panel],
        width: f32,
        height: f32,
        scale: f32,
        recording_height: f32,
        reading_room: ReadingRoom,
    ) -> Self {
        let has = |panel| panels.contains(&panel);
        let graph = has(Panel::Graph);
        let stretch = graph || has(Panel::Recording);
        // (short, full), in points at the Compact density. The reading's
        // sub-values are counted: they change with the mode alone, when
        // the whole reading changes.
        let subs = reading_room.sub_values as f32;
        // A larger reading is not a matter of density: its extra height
        // is undone here for the `scale` every budget is multiplied by.
        let extra = reading_room.extra() / scale;
        let reading = (90.0 + 16.0 * subs.min(1.0), 120.0 + 20.0 * subs + extra);
        // The statistics by the shape each form takes at this width: the
        // strip folds onto more lines as it narrows, and under a few
        // hundred points the table is the shorter of the two.
        let stats = match width {
            w if w < 230.0 => (160.0, 270.0),
            w if w < 420.0 => (140.0, 130.0),
            w if w < 700.0 => (75.0, 130.0),
            _ => (60.0, 60.0),
        };
        let specs = (16.0, 110.0);
        if !stretch {
            // Nothing here gives way, so what does not fit is cut off at
            // the column's foot: the specifications fold first, then the
            // statistics, and only then does the column scroll. The
            // specifications count for the tallest a range makes them,
            // there being no graph or log to take the difference.
            let specs_tall = 200.0;
            let mut need: f32 = 0.0;
            if has(Panel::Reading) {
                need += reading.1 * scale;
            }
            if has(Panel::Statistics) {
                need += f32::max(stats.0, stats.1) * scale;
            }
            let specs_full = need + specs_tall * scale <= height;
            if has(Panel::Specifications) {
                need += if specs_full { specs_tall } else { specs.0 } * scale;
            }
            return Self {
                reading_full: true,
                stats_full: stats.1 <= stats.0 || need <= height,
                specs_full,
            };
        }
        let mut need = match (graph, has(Panel::Recording)) {
            (true, true) => GRAPH_COMFORT + recording_height,
            (true, false) => GRAPH_COMFORT,
            (false, _) => RECORDING_COMFORT,
        };
        for (panel, (short, _)) in [
            (Panel::Reading, reading),
            (Panel::Statistics, stats),
            (Panel::Specifications, specs),
        ] {
            if has(panel) {
                need += short * scale;
            }
        }
        // One at a time, and none past the first that does not fit: a
        // later panel never takes the room an earlier one was refused.
        let mut room_left = true;
        let mut grow = |panel, (short, full): (f32, f32), forced: bool, allowed: bool| {
            if !has(panel) {
                return false;
            }
            let more = (full - short) * scale;
            // A full form no taller than the short one costs nothing.
            let free = allowed && more <= 0.0;
            let fits = forced || free || (allowed && room_left && need + more <= height);
            if fits {
                need += more;
            } else if allowed {
                room_left = false;
            }
            fits
        };
        let reading_full = grow(
            Panel::Reading,
            reading,
            reading_room.enlarged || width < ONE_LINE_READING * scale,
            true,
        );
        let stats_full = grow(Panel::Statistics, stats, false, true);
        let specs_full = grow(Panel::Specifications, specs, false, !graph);
        Self {
            reading_full,
            stats_full,
            specs_full,
        }
    }
}

/// The plot's comfortable height with its toolbar, axis and minimap, and
/// the log's: what a column keeps for them before its other panels take
/// their full forms.
const GRAPH_COMFORT: f32 = 320.0;
const RECORDING_COMFORT: f32 = 140.0;
/// The least column width, at the Compact density, for the reading on one
/// line with its mode, range and badges.
const ONE_LINE_READING: f32 = 340.0;

/// Draw `add`, one of the window's panels, under an id scope of its own.
///
/// What egui keeps under ids derived from the scope — a scroll offset, an
/// open dropdown or fold, the focus on a button — then stays with the panel
/// whichever column or scroller holds it, where a scope inherited from the
/// column would lose it each time the window changes layout. Only called
/// for a panel that draws: an empty scope still takes a line's spacing.
pub(super) fn in_panel_scope<R>(
    ui: &mut Ui,
    panel: &'static str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let scope = egui::UiBuilder::new().scope_id(egui::Id::unique(("panel", panel)));
    ui.scope_builder(scope, add).inner
}

impl App {
    /// Whether the settings show `panel`. The reading always is.
    pub(super) fn shows(&self, panel: Panel) -> bool {
        self.settings.shows(panel)
    }

    /// The window's columns side by side, each its place in the layout and
    /// the panels it draws, in its own page scroller. The column at
    /// `flexible` takes the width the others
    /// leave and sits on the background; the others sit on `frame_fill`, the
    /// palette's Frame surface, at the widths in `wishes`, which a divider
    /// dragged or moved from the keyboard rewrites.
    ///
    /// Drawn left to right, so Tab and a screen reader walk them in order,
    /// from rects worked out here rather than as egui panels, which keep a
    /// width of their own that a squeezed window would write over the kept
    /// one.
    ///
    /// Returns each column's scroller.
    pub(super) fn show_columns(
        &mut self,
        ui: &mut Ui,
        frame_fill: egui::Color32,
        columns: &[(usize, Vec<Panel>)],
        flexible: usize,
        wishes: &mut [f32],
    ) -> Vec<egui::scroll_area::ScrollAreaOutput<()>> {
        let area = ui.available_rect_before_wrap();
        let widths = column_widths(area.width(), wishes, flexible);
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let mut left = area.left();
        let mut scrollers = Vec::with_capacity(columns.len());
        // Where two columns meet, and which of the two the line resizes.
        let mut edges = Vec::new();
        for (i, ((column_id, panels), width)) in columns.iter().zip(&widths).enumerate() {
            let rect = egui::Rect::from_min_size(
                egui::pos2(left, area.top()),
                egui::vec2(*width, area.height()),
            );
            left = rect.right();
            let mut column = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("column", column_id))
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            column.shrink_clip_rect(rect);
            let frame = if i == flexible {
                egui::Frame::central_panel(ui.style())
            } else {
                // Room for the line on the edge facing the flexible column,
                // outside the frame, as egui's panels leave it.
                let mut margin = egui::Margin::ZERO;
                let room = line.width.round() as i8;
                if i < flexible {
                    margin.right = room;
                } else {
                    margin.left = room;
                }
                frame_panel(ui.style(), frame_fill).outer_margin(margin)
            };
            let shown = frame.show(&mut column, |ui| {
                ui.expand_to_include_rect(ui.max_rect());
                if i != flexible {
                    on_frame(ui, frame_fill);
                }
                self.show_column_scrolled(ui, *column_id, panels)
            });
            if i == flexible {
                shown.response.a11y_role(egui::accesskit::Role::Main);
            } else {
                let x = if i < flexible {
                    rect.right() - 0.5 * line.width
                } else {
                    rect.left() + 0.5 * line.width
                };
                ui.painter().vline(x, rect.y_range(), line);
                edges.push((i, x));
            }
            scrollers.push(shown.inner);
        }
        ui.advance_cursor_after_rect(area);
        // After every column, so the handles are over their contents and a
        // lit line is not half covered by the next column.
        for (i, x) in edges {
            let grows = if i < flexible { 1.0 } else { -1.0 };
            let most = widths[i] + (widths[flexible] - FLEXIBLE_MIN_WIDTH).max(0.0);
            let fit = |width: f32| {
                width
                    .min(SIDE_PANEL_MAX_WIDTH)
                    .min(most)
                    .max(SIDE_PANEL_MIN_WIDTH)
                    .round()
            };
            if let Some(moved) = self.show_column_divider(ui, i, x, area.y_range()) {
                let width = fit(widths[i] + grows * moved);
                // A column the window squeezes under its kept width has no
                // room to grow: only a move that narrows it further is one
                // to keep, or the squeezed width would replace the kept one.
                let squeezed = wishes[i] > widths[i] + 0.5;
                if !squeezed || width < widths[i] {
                    wishes[i] = width;
                }
            }
        }
        scrollers
    }

    /// The handle on the line at `x` between column `column` and the next
    /// one over: how far a drag or an arrow key moved it this frame, to the
    /// right counted up.
    fn show_column_divider(
        &self,
        ui: &Ui,
        column: usize,
        x: f32,
        y_range: egui::Rangef,
    ) -> Option<f32> {
        let id = egui::Id::unique(("column_divider", column));
        let reach = Sizing::of(ui.ctx()).grab(ui.style().interaction.resize_grab_radius_side);
        let rect = egui::Rect::from_x_y_ranges(x - reach..=x + reach, y_range);
        let response = ui
            .interact(rect, id, egui::Sense::drag())
            .a11y_label(&tr!(self.l10n, "recording-reading-resize.a11y"));
        // To where the pointer is, not by how far it moved this frame: a
        // press that arrives in the frame the pointer got there would count
        // the way there as the drag. Less where on the handle it was
        // pressed, so a press alone moves nothing.
        let pointer = response.interact_pointer_pos().map(|p| p.x - x);
        if let Some(held_at) = pointer.filter(|_| response.drag_started()) {
            ui.data_mut(|d| d.insert_temp(id, held_at));
        }
        let held_at = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        let mut moved = match pointer {
            Some(pointer) if response.dragged() => pointer - held_at,
            _ => 0.0,
        };
        moved += crate::a11y::arrow_resize(ui.ctx(), id, crate::a11y::ResizeAxis::Horizontal, 20.0);
        if response.has_focus() {
            // The standard ring around a handle this thin would be two
            // lines a hair apart: one heavy line instead.
            let color = crate::a11y::focus_ring_color(ui.visuals());
            ui.painter()
                .vline(x, y_range, egui::Stroke::new(3.0_f32, color));
        }
        // Lit while hovered or held, as the recording and histogram
        // dividers are: under a finger, with no cursor to change, the line
        // is the only sign it moves.
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            // On whole pixels: a line centred between two columns of
            // them blurs over both and reads heavier than the same stroke.
            let stroke = ui.style().interact(&response).fg_stroke;
            let ppp = ui.ctx().pixels_per_point();
            let half = 0.5 * stroke.width * ppp;
            let x = ((x * ppp - half).round() + half) / ppp;
            ui.painter().vline(x, y_range, stroke);
        }
        (moved != 0.0).then_some(moved)
    }

    /// A column inside its page scroller: in a window too short for it, what
    /// is at the bottom used to be cut off with no way to reach it.
    /// `column` is its place in the layout.
    ///
    /// Returns the scroller's output so tests can see whether it had to scroll.
    pub(super) fn show_column_scrolled(
        &mut self,
        ui: &mut Ui,
        column: usize,
        panels: &[Panel],
    ) -> egui::scroll_area::ScrollAreaOutput<()> {
        let area = egui::ScrollArea::vertical()
            .id_salt(("column", column))
            .auto_shrink([false, true]);
        // A scope of its own: the frame around the column is already the
        // main landmark, and one node cannot be both.
        ui.scope(|ui| {
            crate::a11y::show_scrolling(ui, area, |ui| {
                self.show_column(ui, column, panels);
                crate::a11y::scroll_to_focus(ui);
            })
        })
        .inner
    }

    /// Whether `panel` draws anything: shown, and for the specifications,
    /// with something to say about the meter's mode.
    pub(super) fn draws(&self, panel: Panel) -> bool {
        match panel {
            Panel::Specifications => self.specs_shown(),
            _ => self.shows(panel),
        }
    }

    /// The panels of `panels` that draw, top to bottom, as the layout's
    /// column `column`.
    ///
    /// A panel's form follows what shares its column. Beside the graph or
    /// the recording, which take whatever height is left, the others are
    /// drawn short: the reading on one line, the specifications as a line
    /// and the statistics as a strip. In a column of their own they have its
    /// height: the large reading, the specifications that fold and the
    /// statistics table.
    ///
    /// The graph, or the recording where the column has no graph, takes the
    /// height the other panels leave. Those above it are drawn first and
    /// have taken theirs; those under it are not drawn yet, so the column
    /// keeps what they measured last frame, and draws again when it
    /// changes.
    pub(super) fn show_column(&mut self, ui: &mut Ui, column: usize, panels: &[Panel]) {
        let shown: Vec<Panel> = panels.iter().copied().filter(|p| self.draws(*p)).collect();
        // The height as it is with the settings closed: opening them,
        // where the layouts are arranged, must not change what is being
        // arranged. Kept as what the window's height leaves the columns,
        // so a window resized under the open settings is followed; the
        // width is the column's own, which the settings do not take from.
        let window = ui.ctx().content_rect().height();
        if !self.settings_open || self.columns_under_window.is_none() {
            self.columns_under_window = Some(window - ui.available_height());
        }
        let taken = self.columns_under_window.unwrap_or_default();
        let room = egui::vec2(ui.available_width(), window - taken);
        let sizing = Sizing::of(ui.ctx());
        self.forms = Forms::for_column(
            &shown,
            room.x,
            room.y,
            sizing.control / crate::app::appearance::ROW_HEIGHT,
            self.settings.recording_height(),
            ReadingRoom {
                sub_values: self
                    .last_measurement
                    .as_ref()
                    .map_or(0, |m| m.aux_values.len()),
                enlarged: self.settings.reading_zoom_pct() > 100,
                // No more than the layout asks for: the size drawn under
                // another layout, or before the size was turned down.
                size: self.reading_size_drawn.min(
                    display::BASE_READING_FONT_SIZE * self.settings.reading_zoom_pct() as f32
                        / 100.0,
                ),
            },
        );
        let first = shown.iter().position(|p| p.stretches());
        let last = shown.iter().rposition(|p| p.stretches());
        let (Some(first), Some(last)) = (first, last) else {
            let mut prev = None;
            for panel in shown {
                self.show_natural_panel(ui, panel, prev);
                prev = Some(panel);
            }
            return;
        };
        let mut prev = None;
        for &panel in &shown[..first] {
            self.show_natural_panel(ui, panel, prev);
            prev = Some(panel);
        }
        if prev.is_some() {
            ui.separator();
        }
        let kept = self.column_heights.get(column).copied().unwrap_or_default();
        #[cfg(test)]
        if let Some(seen) = self.column_seen.get_mut(column) {
            *seen = Some((
                self.forms,
                ui.available_height() - kept.tail - kept.middle,
                room.x,
            ));
        }
        let middle = self.show_stretch_part(ui, &shown[first..=last], kept);
        let tail_top = ui.cursor().top();
        prev = shown.get(last).copied();
        for &panel in &shown[last + 1..] {
            self.show_natural_panel(ui, panel, prev);
            prev = Some(panel);
        }
        let now = ColumnHeights {
            tail: ui.cursor().top() - tail_top,
            middle,
        };
        if let Some(heights) = self.column_heights.get_mut(column) {
            let moved =
                (heights.tail - now.tail).abs() > 0.5 || (heights.middle - now.middle).abs() > 0.5;
            *heights = now;
            if moved {
                ui.ctx().request_repaint();
            }
        }
    }

    /// One of the panels that take the height they need, with the
    /// separator that parts it from `prev`, the panel above it. The short
    /// specifications line has none under the reading: it reads as the
    /// reading's last line.
    pub(super) fn show_natural_panel(&mut self, ui: &mut Ui, panel: Panel, prev: Option<Panel>) {
        let forms = self.forms;
        let full = forms.full(panel);
        let joined = !full
            && panel == Panel::Specifications
            && prev == Some(Panel::Reading)
            && !forms.reading_full;
        if prev.is_some() && !joined {
            ui.separator();
        }
        match panel {
            Panel::Reading => {
                in_panel_scope(ui, "reading", |ui| {
                    self.show_reading_panel(ui, !full);
                });
                if full {
                    ui.add_space(8.0);
                }
            }
            Panel::Specifications => in_panel_scope(ui, "specifications", |ui| {
                if !full {
                    self.show_specs_section_compact(ui);
                } else {
                    self.show_specs_section(ui, 1.0);
                }
            }),
            Panel::Statistics => {
                let place = if !full {
                    StatsPlace::Strip
                } else {
                    StatsPlace::Column
                };
                in_panel_scope(ui, "statistics", |ui| {
                    self.show_stats_section(ui, place, 1.0);
                });
            }
            // Drawn by `show_stretch_part`.
            Panel::Graph | Panel::Recording => {}
        }
    }

    /// The reading with what belongs to it: the meter's buttons and the
    /// Scale and Alarm chips, their editors, and the notices about the
    /// connection.
    ///
    /// `compact` draws the reading on one line.
    fn show_reading_panel(&mut self, ui: &mut Ui, compact: bool) {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let cx = display::ReadingCtx {
            l10n: &self.l10n,
            tc: &tc,
            state: self.reading_state(),
            choices: self.readouts(),
        };
        let measurement = self.last_measurement.as_ref();
        // In a scope, which counts as one widget whatever it holds: the two
        // forms draw different numbers of them, and the ids egui gives the
        // buttons below count from the panel's top.
        let mut drawn = None;
        let picked = ui
            .scope(|ui| {
                if compact {
                    display::show_reading_compact(ui, &cx, measurement)
                } else {
                    let pct = self.settings.reading_zoom_pct();
                    let (picked, size) = display::show_reading_scaled(ui, &cx, measurement, pct);
                    drawn = Some(size);
                    picked
                }
            })
            .inner;
        if let Some(pick) = picked {
            self.apply_pick(pick);
        }
        // The forms are picked from the size drawn: the frame after it
        // changes picks them again.
        if let Some(size) = drawn
            && (size - self.reading_size_drawn).abs() > 0.5
        {
            self.reading_size_drawn = size;
            ui.ctx().request_repaint();
        }
        let controls_top = ui.cursor().top();
        self.show_remote_controls(ui, 1.0, Self::big_meter_toggle_width(ui));
        let controls_bottom = ui.cursor().top();
        // Overlay toggle on the last controls row, right-aligned.
        let toggle_rect = egui::Rect::from_min_max(
            egui::pos2(ui.max_rect().left(), controls_top),
            egui::pos2(ui.max_rect().right(), controls_bottom),
        );
        self.show_big_meter_toggle_at(ui, toggle_rect);
        self.show_transform_editor(ui, 1.0);
        self.show_alarm_editor(ui, 1.0);
        self.show_connection_help(ui);
        self.show_bluetooth_offers(ui);
        self.show_screen_only_note(ui);
        self.show_late_readings(ui);
        self.show_capture_ask(ui);
    }

    /// Width the toggle drawn by
    /// [`show_big_meter_toggle_at`](Self::show_big_meter_toggle_at) covers at
    /// the right edge of the controls row, so that row can keep its last chip
    /// clear of it.
    pub(crate) fn big_meter_toggle_width(ui: &Ui) -> f32 {
        // Both icons are the same glyph width; measure the one shown when
        // the toggle sits on the controls row.
        crate::app::controls::remote::button_width(
            ui,
            Self::big_meter_toggle_icon(BigMeterMode::Off),
        )
        .max(Sizing::of(ui.ctx()).glyph().x)
    }

    /// Icon of the big-meter toggle in `mode`: ⊞ while a press gives the
    /// reading more of the window, ⊟ when it brings the panels back.
    fn big_meter_toggle_icon(mode: BigMeterMode) -> RichText {
        let icon = match mode {
            BigMeterMode::Off | BigMeterMode::Full => "\u{229E}",
            BigMeterMode::Minimal => "\u{229F}",
        };
        RichText::new(icon).size(14.0)
    }

    /// Paint the big meter toggle button at a given rect (overlay, no layout impact).
    pub(super) fn show_big_meter_toggle_at(&mut self, ui: &mut Ui, rect: egui::Rect) {
        let icon = Self::big_meter_toggle_icon(self.big_meter_mode);
        let keys = self
            .keymap
            .keys(Shortcut::CycleBigMeter, ui.ctx(), &self.l10n);
        // What the next press does, as `cycle_big_meter` steps.
        let meter_layout = self.settings.layouts.current().is_big_meter();
        let tooltip = match self.big_meter_mode {
            BigMeterMode::Off if !meter_layout => {
                tr_keys!(self.l10n, "recording-big-meter-on.hover", keys = &keys)
            }
            BigMeterMode::Off | BigMeterMode::Full => {
                tr_keys!(self.l10n, "recording-big-meter-minimal.hover", keys = &keys)
            }
            BigMeterMode::Minimal if meter_layout => {
                tr_keys!(self.l10n, "recording-big-meter-buttons.hover", keys = &keys)
            }
            BigMeterMode::Minimal => {
                tr_keys!(self.l10n, "recording-big-meter-off.hover", keys = &keys)
            }
        }
        .into_owned();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
            let color = ui.visuals().weak_text_color();
            let btn = egui::Button::new(icon.color(color)).min_size(Sizing::of(ui.ctx()).glyph());
            let response = ui.add(btn).on_hover_text(&tooltip).a11y_label(&tooltip);
            // The same round as the shortcut, so the reading alone can be
            // reached, and left, without a keyboard.
            if response.clicked() {
                self.cycle_big_meter();
            }
        });
    }

    /// Keep the window's size and maximized state and the reading panel's
    /// width in the settings, for the next launch to open with. The
    /// recording panel's height is kept where it is dragged.
    ///
    /// The size is taken from `content_rect`, not the viewport's
    /// `inner_rect`: that is always `None` on Wayland, and computed with the
    /// old zoom on the frame a zoom is applied. Times `zoom_factor`, it is in
    /// the OS logical points the window is built with, so a UI zoom doesn't
    /// resize the next launch's window.
    ///
    /// Not kept:
    /// - the size while maximized or fullscreen, so un-maximizing goes back to
    ///   the size the user picked;
    /// - anything while minimized, where some platforms report a maximized
    ///   window as not maximized;
    /// - the size in big meter mode: the mode isn't kept, and a small readout
    ///   window would cramp the next launch's full layout;
    /// - the maximized state on macOS after launch, which winit only reports
    ///   when the window is created.
    pub(super) fn track_layout(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        let (maximized, fullscreen, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.maximized, v.fullscreen, v.minimized)
        });
        // Not on Android: the window is the screen, whose size is not the
        // user's to keep, and the soft keyboard coming and going would
        // write the settings each time.
        if !cfg!(target_os = "android") && fullscreen != Some(true) && minimized != Some(true) {
            if let Some(maximized) = maximized
                && maximized != self.settings.window_maximized
            {
                self.settings.window_maximized = maximized;
            }
            let size = (ctx.content_rect().size() * ctx.zoom_factor()).round();
            let kept = self.settings.window_size.unwrap_or(DEFAULT_WINDOW_SIZE);
            if maximized != Some(true)
                && self.big_meter_mode == BigMeterMode::Off
                && size.is_finite()
                && size != egui::Vec2::from(kept)
            {
                self.settings.window_size = Some(size.into());
            }
        }
    }

    /// Step the big meter round: the panels, the reading filling the
    /// window, the reading alone, and back. A layout that shows neither the
    /// graph nor the recording is the reading filling the window already,
    /// so there the round is two steps, to the reading alone and back.
    pub(super) fn cycle_big_meter(&mut self) {
        let meter_layout = self.settings.layouts.current().is_big_meter();
        self.big_meter_mode = match self.big_meter_mode {
            BigMeterMode::Off if meter_layout => BigMeterMode::Minimal,
            BigMeterMode::Off => BigMeterMode::Full,
            BigMeterMode::Full => BigMeterMode::Minimal,
            BigMeterMode::Minimal => BigMeterMode::Off,
        };
    }

    /// Render a specs section, calling `render_fn` when spec data is available
    /// — a range row, or the mode's data alone — or showing a manual-only link
    /// as fallback.
    fn show_specs_with(
        &self,
        ui: &mut Ui,
        scale: f32,
        render_fn: impl FnOnce(
            &mut Ui,
            Option<&'static SpecInfo>,
            Option<&'static ModeSpecInfo>,
            Option<&'static str>,
            f32,
        ),
    ) {
        if !self.specs_shown() {
            return;
        }
        let manual_url = self.manual_url();
        let spec = self.last_measurement.as_ref().and_then(|m| m.spec);
        let mode_spec = self.last_measurement.as_ref().and_then(|m| m.mode_spec);
        if spec.is_some() || mode_spec.is_some() {
            render_fn(ui, spec, mode_spec, manual_url, scale);
        } else if let Some(url) = manual_url {
            specs::show_manual_only(ui, &self.l10n, url, scale);
        }
    }

    /// Whether the Specifications section draws anything: it is switched
    /// on, and the reading has spec data or the meter a manual to link.
    fn specs_shown(&self) -> bool {
        self.settings.shows(Panel::Specifications)
            && (self
                .last_measurement
                .as_ref()
                .is_some_and(|m| m.spec.is_some() || m.mode_spec.is_some())
                || self.manual_url().is_some())
    }

    /// Render specs for the wide (side panel) layout, folded or not as the
    /// user last left its heading, with the fields picked in Settings.
    fn show_specs_section(&mut self, ui: &mut Ui, scale: f32) {
        let expanded = self.settings.specs_expanded();
        let fields = self.settings.spec_fields;
        let heading = self.settings.theme_colors(ui.visuals().dark_mode).heading();
        let mut toggled = false;
        let l10n = &self.l10n;
        self.show_specs_with(ui, scale, |ui, spec, mode_spec, manual_url, scale| {
            toggled = specs::show_specs(
                ui, l10n, spec, mode_spec, manual_url, scale, expanded, fields, heading,
            );
        });
        if toggled {
            self.settings.set_specs_expanded(!expanded);
        }
    }

    /// Render specs for big meter mode (pipe-separated inline).
    pub(super) fn show_specs_section_inline(&self, ui: &mut Ui, scale: f32) {
        let fields = self.settings.spec_fields;
        self.show_specs_with(ui, scale, |ui, spec, _, manual_url, scale| {
            specs::show_specs_inline(ui, &self.l10n, spec, manual_url, scale, fields);
        });
    }

    /// Render specs for the narrow (compact single-line) layout.
    fn show_specs_section_compact(&self, ui: &mut Ui) {
        let fields = self.settings.spec_fields;
        self.show_specs_with(ui, 1.0, |ui, spec, _, manual_url, _| {
            specs::show_specs_compact(ui, &self.l10n, spec, manual_url, fields);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{headless_frame, headless_run, test_app};
    use crate::settings::Settings;
    use eframe::egui::ViewportInfo;
    use eframe::egui::scroll_area::ScrollAreaOutput;

    /// Specifications hidden draws no section, so the wide column draws no
    /// separator for it either, though the meter has a manual to link.
    #[test]
    fn hidden_specifications_take_no_separator() {
        let mut app = test_app();
        app.settings.shared.device_family = "ut61eplus".to_string();
        assert!(app.manual_url().is_some(), "the UT61E+ links its manual");
        assert!(app.specs_shown());
        app.settings.set_shown(Panel::Specifications, false);
        assert!(!app.specs_shown());
    }

    /// With panels to go back to, the big meter goes round three steps.
    /// A layout showing neither the graph nor the recording is the big
    /// meter already: the round is to the reading alone and back, and the
    /// layout's panels stay as they were set.
    #[test]
    fn the_big_meter_round_follows_the_layout() {
        let mut app = crate::app::test_support::test_app();
        let round = |app: &mut App| {
            app.cycle_big_meter();
            app.big_meter_mode
        };
        assert_eq!(round(&mut app), BigMeterMode::Full);
        assert_eq!(round(&mut app), BigMeterMode::Minimal);
        assert_eq!(round(&mut app), BigMeterMode::Off);

        for panel in [Panel::Graph, Panel::Recording, Panel::Statistics] {
            app.settings.set_shown(panel, false);
        }
        assert!(app.meter_only());
        assert_eq!(round(&mut app), BigMeterMode::Minimal);
        assert_eq!(round(&mut app), BigMeterMode::Off);
        assert!(!app.settings.shows(Panel::Graph), "nothing is shown again");
        assert!(!app.settings.shows(Panel::Statistics));
        assert!(app.settings.shows(Panel::Specifications));
    }

    /// A panel's scope is its own: what egui keeps under an id made in it is
    /// found again when the panel is drawn under another parent, as it is
    /// each time the window changes layout.
    #[test]
    fn a_panel_keeps_its_ids_under_another_parent() {
        let ctx = crate::app::styled_context();
        let mut ids = Vec::new();
        headless_frame(&ctx, None, None, vec![], |ui| {
            let id = |ui: &mut Ui| ui.make_persistent_id("fold");
            ids.push(in_panel_scope(ui, "reading", id));
            ui.push_id("another column", |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ids.push(in_panel_scope(ui, "reading", id));
                    ids.push(in_panel_scope(ui, "statistics", id));
                });
            });
        });
        assert_eq!(ids[0], ids[1], "the same panel under two parents");
        assert_ne!(ids[1], ids[2], "two panels in one column");
    }

    /// The ids of the buttons named `labels`, in `app`'s window at `width`.
    fn button_ids(
        app: &mut App,
        width: f32,
        labels: &[&str],
    ) -> Vec<Option<egui::accesskit::NodeId>> {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 640.0));
        let mut tree = Vec::new();
        for _ in 0..3 {
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            tree = crate::app::test_support::a11y(&out).0;
        }
        labels
            .iter()
            .map(|label| {
                tree.iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .map(|(id, _)| *id)
            })
            .collect()
    }

    /// Each panel's buttons are the same widgets to
    /// egui on either side of the width that restacks the window, so a focus
    /// or an open menu on one stays where it was.
    #[test]
    fn the_panels_keep_their_ids_across_the_layouts() {
        let labels = ["Scale", "Mean", "Mark"];
        let mut app = session_app(Settings::default(), true, 0);
        let narrow = button_ids(&mut app, 699.0, &labels);
        let wide = button_ids(&mut app, 700.0, &labels);
        assert!(narrow.iter().all(Option::is_some), "drawn: {narrow:?}");
        assert_eq!(narrow, wide);
    }

    /// Lay the window out at `width` x `height` as a frame does — top bar
    /// pinned outside the scrollers, then the wide or narrow layout — and
    /// return the last frame's scrollers. Three frames because a scroll area
    /// sizes itself from the state the previous one left.
    fn run_layout(width: f32, height: f32) -> Columns {
        run_layout_with(width, height, Settings::default())
    }

    /// As [`run_layout`], with the panels the given settings show.
    fn run_layout_with(width: f32, height: f32, settings: Settings) -> Columns {
        run_layout_as(width, height, settings, true)
    }

    /// As [`run_layout_with`]; `record` says whether the session's samples
    /// are a recording or, with nothing recorded, the graph's history.
    fn run_layout_as(width: f32, height: f32, settings: Settings, record: bool) -> Columns {
        run_layout_marked(width, height, settings, record, 0)
    }

    /// As [`run_layout_as`], with `markers` markers in the Markers list.
    fn run_layout_marked(
        width: f32,
        height: f32,
        settings: Settings,
        record: bool,
        markers: u64,
    ) -> Columns {
        let mut app = session_app(settings, record, markers);
        run_layout_of(&mut app, width, height)
    }

    /// An app on `settings` with a session's worth of data and `markers`
    /// markers; `record` says whether the samples are a recording.
    fn session_app(settings: Settings, record: bool, markers: u64) -> App {
        let settings = Settings {
            // No acquisition thread: this is about layout only.
            auto_connect: false,
            ..settings
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        // A session's worth of data: only then does the graph draw its traces
        // and the recording its sample log — or the line saying Export… saves
        // the graph's samples — and only then does the split fill its
        // allocation to the last pixel, the case where a stray fraction of
        // content would raise a scrollbar on a window that fits.
        let m = dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(1.234),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        if record {
            app.capture.recording.toggle(app.clock.now());
        }
        for _ in 0..50 {
            app.graph.push(
                1.234,
                std::time::Instant::now(),
                "DC V",
                "V",
                Some("  1.234"),
            );
            app.capture.recording.push(&m, 0);
        }
        for i in 0..markers {
            let at = m.timestamp + std::time::Duration::from_millis(i);
            let _ = app
                .markers
                .add(at, std::time::SystemTime::now(), "1.234 V".to_string());
        }
        app.last_measurement = Some(m);
        app
    }

    /// The scrollers of `app`'s window laid out at `width` x `height`.
    fn run_layout_of(app: &mut App, width: f32, height: f32) -> Columns {
        let ctx = crate::app::styled_context();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
        let mut columns = None;

        // Three frames because a scroll area sizes itself from the state
        // the previous one left, and as many again for a column that sizes
        // its graph from what the panels under it measured.
        for _ in 0..6 {
            headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                columns = app.show_window(ui, &ctx).1;
            });
        }

        columns.expect("the settings leave a panel beside the reading")
    }

    /// Settings whose layout of `columns` columns has `placed`, each panel
    /// with its column, top to bottom, and `hidden` unticked.
    fn arranged(columns: usize, placed: &[(Panel, usize)], hidden: &[Panel]) -> Settings {
        use crate::settings::layouts::Placed;
        let mut settings = Settings::default();
        let layout = &mut settings.layouts.all_mut()[columns - 1];
        layout.panels = placed
            .iter()
            .map(|&(panel, column)| Placed {
                panel,
                column,
                shown: !hidden.contains(&panel),
            })
            .collect();
        assert_eq!(layout.panels.len(), Panel::ALL.len(), "every panel placed");
        settings
    }

    /// The reading is drawn at the size its layout asks for, as far as
    /// its column's width allows: twice the standard in a column with the
    /// room, less in the 300 pt side column, and no smaller than standard
    /// for asking.
    #[test]
    fn the_reading_takes_its_layouts_size_within_its_columns_width() {
        let base = display::BASE_READING_FONT_SIZE;
        let drawn = |settings: Settings, pct: u32, width: f32| {
            let mut settings = settings;
            for layout in settings.layouts.all_mut() {
                layout.reading_zoom_pct = pct;
            }
            let mut app = session_app(settings, true, 0);
            run_layout_of(&mut app, width, 800.0);
            app.reading_size_drawn
        };
        let above_graph = || {
            arranged(
                3,
                &[
                    (Specs, 0),
                    (Stats, 0),
                    (Reading, 1),
                    (Graph, 1),
                    (Recording, 2),
                ],
                &[],
            )
        };
        assert_eq!(drawn(above_graph(), 100, 1400.0), base);
        assert_eq!(drawn(above_graph(), 200, 1400.0), 2.0 * base);
        // The default first column: the width decides.
        let side = drawn(Settings::default(), 300, 1400.0);
        assert!(base < side && side < 3.0 * base, "{side}");
        assert_eq!(drawn(Settings::default(), 100, 1400.0), base);

        // Turned back down, the reading has its standard form again: the
        // size it was last drawn at counts for no more than is asked for.
        let mut settings = above_graph();
        settings.layouts.all_mut()[2].reading_zoom_pct = 300;
        let mut app = session_app(settings, true, 0);
        run_layout_of(&mut app, 1400.0, 520.0);
        assert_eq!(app.reading_size_drawn, 3.0 * base);
        app.settings.layouts.all_mut()[2].reading_zoom_pct = 100;
        run_layout_of(&mut app, 1400.0, 520.0);
        assert_eq!(
            app.reading_size_drawn, base,
            "the full form, at its standard size"
        );
    }

    /// Every column of `columns` fits its viewport, and the one that takes
    /// the spare height fills it: no scrollbar, and no gap under the last
    /// panel.
    fn assert_columns_fit(name: &str, columns: &Columns, graph_shown: bool) {
        let all = std::iter::once(&columns.reading)
            .chain(&columns.graph)
            .chain(&columns.rest);
        for (i, column) in all.enumerate() {
            assert_no_scrollbar(&format!("{name}, column {i}"), column);
        }
        if !graph_shown {
            // The recording's log is as tall as its rows, not as its column.
            return;
        }
        let stretch = columns.graph.as_ref().unwrap_or(&columns.reading);
        assert!(
            stretch.content_size.y > stretch.inner_rect.height() - 1.5,
            "{name}: content {} leaves a gap in the {} viewport",
            stretch.content_size.y,
            stretch.inner_rect.height(),
        );
    }

    use Panel::{Graph, Reading, Recording, Specifications as Specs, Statistics as Stats};

    /// A name, each panel with its column, top to bottom, and the panels
    /// unticked.
    type Arrangement = (&'static str, &'static [(Panel, usize)], &'static [Panel]);

    /// A column dragged to its least width still holds what it draws:
    /// nothing runs past its edge, whichever panels it has and whichever
    /// forms they take at that height.
    #[test]
    fn a_column_at_its_least_width_holds_its_content() {
        let arrangements: [Arrangement; 3] = [
            (
                "the recording under the reading",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Recording, 0),
                    (Graph, 1),
                ],
                &[],
            ),
            (
                "the defaults",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Graph, 1),
                    (Recording, 1),
                ],
                &[],
            ),
            (
                "the graph under the reading",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Graph, 0),
                    (Recording, 1),
                ],
                &[],
            ),
        ];
        for (name, placed, hidden) in arrangements {
            for density in [
                crate::settings::Density::Compact,
                crate::settings::Density::Touch,
            ] {
                for height in [1000.0, 480.0] {
                    let mut settings = Settings {
                        density: Some(density),
                        ..arranged(2, placed, hidden)
                    };
                    settings.layouts.all_mut()[1].column_widths = vec![180.0, 180.0];
                    let mut app = session_app(settings, true, 3);
                    let columns = run_layout_of(&mut app, 900.0, height);
                    let all = std::iter::once(&columns.reading)
                        .chain(&columns.graph)
                        .chain(&columns.rest);
                    for (i, column) in all.enumerate() {
                        assert!(
                            column.content_size.x <= column.inner_rect.width() + 0.5,
                            "{name}, {density:?}, {height} high, column {i}: content {} wide \
                             in {}",
                            column.content_size.x,
                            column.inner_rect.width()
                        );
                    }
                }
            }
        }
    }

    /// Under the open settings the forms keep the height the columns have
    /// with them closed, and still follow the window: one narrowed there
    /// gets the forms of its new width.
    #[test]
    fn the_forms_follow_the_window_under_the_open_settings() {
        let mut app = session_app(Settings::default(), true, 0);
        app.settings_open = true;
        let reading_full = |app: &mut App, width| {
            run_layout_of(app, width, 480.0);
            app.column_seen[0]
                .expect("the column was drawn")
                .0
                .reading_full
        };
        assert!(!reading_full(&mut app, 650.0));
        assert!(reading_full(&mut app, 320.0), "too narrow for the one line");
    }

    /// Whatever the arrangement, the column's width and height, the
    /// density and the reading's sub-values, the forms are a fair use of
    /// the column: nothing past its edge, no full form taken out of a log
    /// or a graph left a sliver, and no panel kept short beside a log or
    /// a graph with room to give.
    #[test]
    fn the_forms_are_reasonable_at_any_size() {
        let arrangements: [Arrangement; 5] = [
            (
                "the specifications under the recording",
                &[
                    (Reading, 0),
                    (Stats, 0),
                    (Recording, 0),
                    (Specs, 0),
                    (Graph, 1),
                ],
                &[],
            ),
            (
                "the recording under the reading",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Recording, 0),
                    (Graph, 1),
                ],
                &[],
            ),
            (
                "the graph under the reading",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Graph, 0),
                    (Recording, 1),
                ],
                &[],
            ),
            (
                "everything but the reading on the right",
                &[
                    (Reading, 0),
                    (Specs, 1),
                    (Stats, 1),
                    (Graph, 1),
                    (Recording, 1),
                ],
                &[],
            ),
            (
                "the statistics with the recording",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Graph, 0),
                    (Stats, 1),
                    (Recording, 1),
                ],
                &[],
            ),
        ];
        let mut checked = 0;
        for (name, placed, hidden) in arrangements {
            for density in [
                crate::settings::Density::Compact,
                crate::settings::Density::Touch,
            ] {
                for side in [180.0, 240.0, 300.0, 420.0] {
                    for height in [360.0, 480.0, 600.0, 760.0, 940.0, 1200.0] {
                        for subs in [0, 3] {
                            let mut settings = Settings {
                                density: Some(density),
                                ..arranged(2, placed, hidden)
                            };
                            settings.layouts.all_mut()[1].column_widths = vec![side, side];
                            let mut app = session_app(settings, true, 0);
                            if let Some(m) = app.last_measurement.as_mut() {
                                m.aux_values = (0..subs)
                                    .map(|i| dmm_lib::measurement::AuxValue {
                                        label: format!("Sub {i}").into(),
                                        value: dmm_lib::measurement::MeasuredValue::Normal(59.962),
                                        unit: "Hz".into(),
                                        display_raw: Some("59.962".to_string()),
                                        elapsed_secs: None,
                                    })
                                    .collect();
                            }
                            let columns = run_layout_of(&mut app, 1000.0, height);
                            let at = format!(
                                "{name}, {density:?}, {side} wide side column, {height} high, \
                                 {subs} sub-values"
                            );
                            let all = std::iter::once(&columns.reading)
                                .chain(&columns.graph)
                                .chain(&columns.rest);
                            for (i, column) in all.enumerate() {
                                assert!(
                                    column.content_size.x <= column.inner_rect.width() + 0.5,
                                    "{at}, column {i}: content {} wide in {}",
                                    column.content_size.x,
                                    column.inner_rect.width()
                                );
                            }
                            for (c, seen) in app.column_seen.iter().enumerate() {
                                let Some((forms, room, width)) = *seen else {
                                    continue;
                                };
                                let panels: Vec<Panel> = placed
                                    .iter()
                                    .filter(|(_, column)| *column == c)
                                    .map(|(panel, _)| *panel)
                                    .filter(|panel| app.draws(*panel))
                                    .collect();
                                let graph = panels.contains(&Graph);
                                let comfort = match (graph, panels.contains(&Recording)) {
                                    (true, true) => GRAPH_COMFORT + 120.0,
                                    (true, false) => GRAPH_COMFORT,
                                    (false, _) => RECORDING_COMFORT,
                                };
                                // A form taken for its height, not forced by
                                // the width or free: the stretch part keeps
                                // most of its comfortable height.
                                let lowest = Forms::for_column(
                                    &panels,
                                    width,
                                    0.0,
                                    1.0,
                                    120.0,
                                    ReadingRoom::standard(subs),
                                );
                                if forms != lowest {
                                    // The reading's column is the first here: a form
                                    // taken for the room does not make it scroll.
                                    if c == 0 {
                                        assert_no_scrollbar(&at, &columns.reading);
                                    }
                                    assert!(
                                        room >= 0.5 * comfort,
                                        "{at}, column {c}: {forms:?} leaves the stretch part {room}"
                                    );
                                }
                                // A panel kept short: the stretch part has
                                // no more than its comfort and that panel's
                                // full form to give.
                                let short = (panels.contains(&Reading) && !forms.reading_full)
                                    || (panels.contains(&Stats) && !forms.stats_full)
                                    || (panels.contains(&Specs) && !graph && !forms.specs_full);
                                if short {
                                    assert!(
                                        room <= comfort + 260.0,
                                        "{at}, column {c}: {forms:?} with {room} left to the \
                                         stretch part"
                                    );
                                }
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 500, "{checked}");
    }

    /// The panels of a column take their full forms one at a time as it
    /// gets taller, the reading first; beside the graph the specifications
    /// stay a line; and a column too narrow for the one-line reading has
    /// the full one at any height.
    #[test]
    fn a_columns_forms_follow_its_room() {
        let with_log = [Reading, Specs, Stats, Recording];
        let forms = |panels: &[Panel], width, height| {
            let f = Forms::for_column(panels, width, height, 1.0, 120.0, ReadingRoom::standard(0));
            (f.reading_full, f.stats_full, f.specs_full)
        };
        // A column of their own: full where they fit, the
        // specifications folding first, then the statistics.
        let alone = [Reading, Specs, Stats];
        assert_eq!(forms(&alone, 500.0, 600.0), (true, true, true));
        assert_eq!(forms(&alone, 500.0, 300.0), (true, true, false));
        assert_eq!(forms(&alone, 500.0, 200.0), (true, false, false));
        let mut last = (false, false, false);
        let mut steps = Vec::new();
        for height in (300..=1200).step_by(10) {
            let now = forms(&with_log, 500.0, height as f32);
            if now != last {
                steps.push(now);
                last = now;
            }
        }
        assert_eq!(
            steps,
            [
                (true, false, false),
                (true, true, false),
                (true, true, true)
            ]
        );
        // Beside the graph: never the specifications.
        let with_graph = [Reading, Specs, Stats, Graph, Recording];
        assert_eq!(forms(&with_graph, 500.0, 400.0), (false, false, false));
        assert_eq!(forms(&with_graph, 500.0, 5000.0), (true, true, false));
        // Too narrow for the one line.
        assert_eq!(forms(&with_log, 200.0, 300.0), (true, false, false));
        // Where the strip has folded past the table's height, the table
        // it is, whatever the room.
        assert_eq!(forms(&with_log, 300.0, 100.0), (true, true, false));
        // A reading with sub-values asks for more.
        let tall = |subs| {
            Forms::for_column(
                &with_log,
                500.0,
                400.0,
                1.0,
                120.0,
                ReadingRoom::standard(subs),
            )
            .reading_full
        };
        assert!(tall(0) && !tall(3));
        // A statistics panel left out does not hold the specifications back.
        assert_eq!(
            forms(&[Reading, Specs, Recording], 400.0, 5000.0),
            (true, false, true)
        );
    }

    /// The arrangements a user can make in the two-column layout, each in
    /// a window with room for it: the graph fills what the panels around it
    /// leave, wherever they are.
    #[test]
    fn two_column_arrangements_fit_without_a_scrollbar() {
        let arrangements: [Arrangement; 7] = [
            (
                "the reading on the right",
                &[
                    (Graph, 0),
                    (Recording, 0),
                    (Reading, 1),
                    (Specs, 1),
                    (Stats, 1),
                ],
                &[],
            ),
            (
                "statistics between the graph and the recording",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Graph, 1),
                    (Stats, 1),
                    (Recording, 1),
                ],
                &[],
            ),
            (
                "statistics under the recording",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Graph, 1),
                    (Recording, 1),
                    (Stats, 1),
                ],
                &[],
            ),
            (
                "the recording above the graph",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Recording, 1),
                    (Graph, 1),
                ],
                &[],
            ),
            (
                "the reading under the graph",
                &[
                    (Specs, 0),
                    (Stats, 0),
                    (Graph, 1),
                    (Reading, 1),
                    (Recording, 1),
                ],
                &[],
            ),
            (
                "the graph hidden",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Graph, 1),
                    (Recording, 1),
                ],
                &[Graph],
            ),
            (
                "the recording alone beside everything",
                &[
                    (Reading, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Graph, 0),
                    (Recording, 1),
                ],
                &[],
            ),
        ];
        for (name, placed, hidden) in arrangements {
            for (width, height) in [(1000.0, 640.0), (760.0, 900.0)] {
                let mut app = session_app(arranged(2, placed, hidden), true, 3);
                let columns = run_layout_of(&mut app, width, height);
                assert_columns_fit(
                    &format!("{name} at {width} x {height}"),
                    &columns,
                    !hidden.contains(&Graph),
                );
            }
        }
    }

    /// The one-column layout in any order, on a phone held upright.
    #[test]
    fn one_column_arrangements_fit_without_a_scrollbar() {
        let arrangements: [Arrangement; 3] = [
            (
                "the graph on top",
                &[
                    (Graph, 0),
                    (Reading, 0),
                    (Stats, 0),
                    (Recording, 0),
                    (Specs, 0),
                ],
                &[],
            ),
            (
                "the recording first",
                &[
                    (Recording, 0),
                    (Reading, 0),
                    (Graph, 0),
                    (Stats, 0),
                    (Specs, 0),
                ],
                &[],
            ),
            (
                "the recording hidden",
                &[
                    (Reading, 0),
                    (Graph, 0),
                    (Specs, 0),
                    (Stats, 0),
                    (Recording, 0),
                ],
                &[Recording],
            ),
        ];
        for (name, placed, hidden) in arrangements {
            for density in [
                crate::settings::Density::Compact,
                crate::settings::Density::Touch,
            ] {
                let settings = Settings {
                    density: Some(density),
                    ..arranged(1, placed, hidden)
                };
                let mut app = session_app(settings, true, 3);
                let columns = run_layout_of(&mut app, 457.0, 940.0);
                assert!(columns.graph.is_none() && columns.rest.is_empty());
                assert_columns_fit(&format!("{name}, {density:?}"), &columns, true);
            }
        }
    }

    /// Three columns: the graph between the reading and a recording column
    /// at its least width, in both densities; and everything stacked in
    /// one column of the three, which draws as one.
    #[test]
    fn three_column_arrangements_fit_without_a_scrollbar() {
        let apart: &[(Panel, usize)] = &[
            (Reading, 0),
            (Specs, 0),
            (Stats, 0),
            (Graph, 1),
            (Recording, 2),
        ];
        for density in [
            crate::settings::Density::Compact,
            crate::settings::Density::Touch,
        ] {
            let mut settings = Settings {
                density: Some(density),
                ..arranged(3, apart, &[])
            };
            settings.layouts.all_mut()[2].column_widths[2] = SIDE_PANEL_MIN_WIDTH;
            let mut app = session_app(settings, true, 3);
            let columns = run_layout_of(&mut app, 1600.0, 900.0);
            assert_eq!(columns.rest.len(), 1, "three columns drawn");
            let recording = &columns.rest[0];
            assert_eq!(recording.inner_rect.width().round(), 180.0 - 16.0 - 1.0);
            assert_columns_fit(&format!("apart, {density:?}"), &columns, true);
        }

        let stacked: Vec<(Panel, usize)> = Panel::ALL.into_iter().map(|p| (p, 2)).collect();
        let mut app = session_app(arranged(3, &stacked, &[]), true, 3);
        let columns = run_layout_of(&mut app, 1600.0, 900.0);
        assert!(columns.graph.is_none() && columns.rest.is_empty());
        assert_eq!(columns.reading.inner_rect.width().round(), 1600.0 - 16.0);
        assert_columns_fit("one column of three", &columns, true);
    }

    /// A window too short for an arrangement scrolls its columns, and the
    /// frames settle: the heights a column keeps from one frame to size
    /// the next stop changing.
    #[test]
    fn a_short_window_scrolls_and_the_frames_settle() {
        let placed: &[(Panel, usize)] = &[
            (Reading, 0),
            (Specs, 0),
            (Graph, 1),
            (Stats, 1),
            (Recording, 1),
        ];
        let settings = Settings {
            density: Some(crate::settings::Density::Touch),
            ..arranged(2, placed, &[])
        };
        let mut app = session_app(settings, true, 3);
        let columns = run_layout_of(&mut app, 800.0, 360.0);
        let graph = columns.graph.expect("two columns");
        assert!(graph.content_size.y > graph.inner_rect.height() + 1.0);
        let kept = app.column_heights;
        assert!(kept[1].middle > 0.0, "{kept:?}");
        run_layout_of(&mut app, 800.0, 360.0);
        assert_eq!(app.column_heights, kept);
    }

    /// The nodes of `app`'s window at `width` x `height` under Touch.
    fn window_nodes(
        app: &mut App,
        width: f32,
        height: f32,
    ) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
        let ctx = crate::app::styled_context_touch();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
        let mut nodes = Vec::new();
        for _ in 0..6 {
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            nodes = crate::app::test_support::a11y(&out).0;
        }
        nodes
    }

    /// Swiping scrolls the page of a window too short for it, and not the
    /// recording's log inside it, which would hold the swipe for as many
    /// rows as were recorded. The log's rows are in a group of their own,
    /// which the page does not cut, and the count before them says whose
    /// they are.
    #[test]
    fn a_screen_reader_scrolls_the_page_and_not_the_log() {
        use egui::accesskit::{Action, Role};
        for (height, scrolls) in [(360.0, true), (1400.0, false)] {
            let settings = Settings {
                density: Some(crate::settings::Density::Touch),
                ..Settings::default()
            };
            let mut app = session_app(settings, true, 3);
            let nodes = window_nodes(&mut app, 400.0, height);
            let with_role = |role: Role| {
                let mut found = nodes.iter().filter(|(_, n)| n.role() == role);
                let (_, node) = found.next().unwrap_or_else(|| panic!("no {role:?}"));
                assert!(found.next().is_none(), "one {role:?}");
                node
            };
            let page = with_role(Role::ScrollView);
            assert!(page.clips_children());
            assert_eq!(page.supports_action(Action::ScrollDown), scrolls);
            with_role(Role::Main);

            let log = with_role(Role::Group);
            assert!(!log.clips_children());
            assert!(!log.supports_action(Action::ScrollDown));
            assert!(!log.supports_action(Action::ScrollUp));
            assert!(
                nodes
                    .iter()
                    .filter_map(|(_, n)| n.value())
                    .any(|said| said.starts_with("Recording, 50 samples | ")),
                "the count is named"
            );
        }
    }

    /// A screen reader's scroll moves the page, to its end and back, with a
    /// recording in it or not: the log, a scroller inside the page, took the
    /// move for itself. Every button shows on the way.
    #[test]
    fn a_screen_reader_pages_through_the_page() {
        use egui::accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
        for record in [false, true] {
            let settings = Settings {
                density: Some(crate::settings::Density::Touch),
                ..Settings::default()
            };
            let mut app = session_app(settings, record, 0);
            let ctx = crate::app::styled_context_touch();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360.0, 360.0));
            let mut seconds = 0.0;
            let mut frame = |events: Vec<egui::Event>| -> Vec<(NodeId, Node)> {
                seconds += 1.0;
                let out = headless_frame(&ctx, Some(screen), Some(seconds), events, |ui| {
                    let ctx = ui.ctx().clone();
                    app.show_window(ui, &ctx);
                });
                crate::app::test_support::a11y(&out).0
            };
            for _ in 0..6 {
                frame(vec![]);
            }
            let mut seen = std::collections::BTreeSet::new();
            let mut buttons = std::collections::BTreeSet::new();
            // The page after `action`, and where it is.
            let mut turn = |action: Option<Action>| {
                let page = |nodes: &[(NodeId, Node)]| {
                    let found = nodes.iter().find(|(_, n)| n.role() == Role::ScrollView);
                    found.expect("the page scrolls").clone()
                };
                let (target_node, _) = page(&frame(vec![]));
                if let Some(action) = action {
                    let request = ActionRequest {
                        action,
                        target_tree: TreeId::ROOT,
                        target_node,
                        data: None,
                    };
                    frame(vec![egui::Event::AccessKitActionRequest(request)]);
                    frame(vec![]);
                }
                let nodes = frame(vec![]);
                let (_, page) = page(&nodes);
                let view = page.bounds().unwrap();
                for (id, node) in &nodes {
                    let Some(bounds) = node.bounds().filter(|_| node.role() == Role::Button) else {
                        continue;
                    };
                    buttons.insert(*id);
                    if !bounds.intersect(view).is_empty() {
                        seen.insert(*id);
                    }
                }
                page
            };

            let mut page = turn(None);
            assert_eq!(page.scroll_y(), Some(0.0));
            for (action, turns) in [(Action::ScrollDown, 2..10), (Action::ScrollUp, 2..10)] {
                let mut taken = 0;
                while page.supports_action(action) {
                    let from = page.scroll_y().unwrap();
                    page = turn(Some(action));
                    let to = page.scroll_y().unwrap();
                    let moved = if action == Action::ScrollDown {
                        to - from
                    } else {
                        from - to
                    };
                    assert!(moved > 1.0, "record {record}: {action:?} at {from}");
                    taken += 1;
                    assert!(taken < turns.end, "record {record}: {action:?} never ends");
                }
                assert!(taken >= turns.start, "record {record}: {taken} turns");
            }
            // The window's own buttons above the page are never in it.
            let missed = buttons.difference(&seen).count();
            assert!(
                missed <= 4,
                "record {record}: {missed} buttons never in view"
            );
        }
    }

    /// A column whose content is no taller than its viewport: egui raises a
    /// scrollbar — and starts taking the wheel — the moment it is taller.
    fn assert_no_scrollbar(name: &str, column: &ScrollAreaOutput<()>) {
        assert!(
            column.content_size.y <= column.inner_rect.height() + 0.01,
            "{name}: content {} taller than the {} viewport",
            column.content_size.y,
            column.inner_rect.height(),
        );
        assert_eq!(
            column.state.clamped_offset(),
            egui::Vec2::ZERO,
            "{name} is scrolled"
        );
    }

    /// The Markers list takes only the room the recording panel has, with a
    /// recording's sample log after it or as the panel's last line.
    #[test]
    fn markers_fit_the_recording_panel_without_a_scrollbar() {
        for record in [false, true] {
            for (width, name) in [(1000.0, "wide"), (640.0, "narrow")] {
                let columns = run_layout_marked(width, 640.0, Settings::default(), record, 5);
                let column = columns.graph.as_ref().unwrap_or(&columns.reading);
                assert_no_scrollbar(&format!("{name}, record = {record}"), column);
            }
        }
    }

    /// A window with room for everything looks exactly as it did before the
    /// columns became scrollable: no scrollbar over the reading or the graph,
    /// and nothing scrolled out of sight at the top.
    #[test]
    fn a_wide_window_that_fits_shows_no_scrollbar_on_either_column() {
        let columns = run_layout(1000.0, 640.0);
        assert_no_scrollbar("the reading column", &columns.reading);
        assert_no_scrollbar(
            "the graph column",
            columns.graph.as_ref().expect("wide has a graph column"),
        );
    }

    /// With the recording panel hidden the graph is alone in the column and
    /// sizes itself, so nothing downstream can absorb a pixel it overshoots by.
    #[test]
    fn a_wide_window_without_the_recording_panel_shows_no_scrollbar() {
        let columns = run_layout_with(
            1000.0,
            640.0,
            Settings::default().hiding(&[Panel::Recording]),
        );
        assert_no_scrollbar(
            "the graph column",
            columns.graph.as_ref().expect("wide has a graph column"),
        );
    }

    /// The histogram's band under the minimap is counted in the graph's own
    /// height: alone in the narrow column, the graph has nothing after it to
    /// absorb what it overshoots.
    #[test]
    fn a_histogram_band_without_the_recording_panel_shows_no_scrollbar() {
        let settings = Settings::default().hiding(&[Panel::Recording]);
        let mut app = session_app(settings, true, 0);
        app.graph.show_histogram = true;
        let columns = run_layout_of(&mut app, 454.0, 800.0);
        assert!(columns.graph.is_none(), "narrow has one column");
        assert!(app.graph.histogram_band_height(454.0) > 0.0, "a band");
        assert_no_scrollbar("the narrow column", &columns.reading);
    }

    /// The narrow column stacks the graph and recording below the reading, so
    /// it is the one that has to fill its viewport exactly — the split is
    /// handed the height that is left rather than reading the viewport itself.
    #[test]
    fn a_narrow_window_that_fits_shows_no_scrollbar() {
        let columns = run_layout(640.0, 640.0);
        assert_no_scrollbar("the narrow column", &columns.reading);
        assert!(columns.graph.is_none(), "narrow has one column");
    }

    /// The narrow layout's log takes the rest of its panel, as the wide
    /// layout's does: a recording panel dragged tall shows more of the log,
    /// down to the bottom of the window, and the column still fits.
    #[test]
    fn a_tall_recording_panel_in_the_narrow_layout_is_filled_by_its_log() {
        let mut settings = Settings::default();
        settings.set_recording_heights(500.0);
        let mut app = session_app(settings, true, 0);
        // A row a second, more than the panel holds.
        let mut m = app.last_measurement.clone().expect("a reading");
        for _ in 0..50 {
            m.timestamp += std::time::Duration::from_secs(1);
            m.wall_time = app.clock.wall_time_for(m.timestamp);
            app.capture.recording.push(&m, 0);
        }
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(454.0, 980.0));
        let mut columns = None;
        let mut tree = Vec::new();
        for _ in 0..3 {
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                columns = app.show_window(ui, &ctx).1;
            });
            tree = crate::app::test_support::a11y(&out).0;
        }
        let columns = columns.expect("a column");
        assert!(columns.graph.is_none(), "narrow has one column");
        assert_no_scrollbar("the narrow column", &columns.reading);

        // The log's rows, each a time of day and its reading.
        let rows: Vec<egui::Rect> = tree
            .iter()
            .filter(|(_, n)| n.value().is_some_and(|v| v.contains(':')))
            .filter_map(|(_, n)| n.bounds())
            .map(crate::app::test_support::to_rect)
            .filter(|r| r.top() > screen.bottom() - 500.0)
            .collect();
        let top = rows.iter().map(|r| r.top()).fold(f32::INFINITY, f32::min);
        let bottom = rows.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        assert!(
            bottom > screen.bottom() - 30.0,
            "the log ends at {bottom}, short of the window's {}",
            screen.bottom()
        );
        assert!(
            bottom - top > 400.0,
            "the log shows rows from {top} to {bottom} of a 500-point panel"
        );
    }

    /// With nothing recorded the panel shows one wrapped line instead of the
    /// sample log, and the columns still fit without a scrollbar.
    #[test]
    fn a_session_with_nothing_recorded_shows_no_scrollbar() {
        let wide = run_layout_as(1000.0, 640.0, Settings::default(), false);
        assert_no_scrollbar("the reading column", &wide.reading);
        assert_no_scrollbar(
            "the graph column",
            wide.graph.as_ref().expect("wide has a graph column"),
        );
        let narrow = run_layout_as(640.0, 640.0, Settings::default(), false);
        assert_no_scrollbar("the narrow column", &narrow.reading);
    }

    /// Too short for the stack: the graph keeps its floor and the column grows
    /// past the viewport, which is what hands the user a scrollbar and the
    /// wheel instead of cropping the graph.
    #[test]
    fn a_window_too_short_for_the_stack_scrolls_the_column() {
        let columns = run_layout(640.0, 300.0);
        assert!(
            columns.reading.content_size.y > columns.reading.inner_rect.height() + 1.0,
            "content {} fits the {} viewport, so nothing would scroll",
            columns.reading.content_size.y,
            columns.reading.inner_rect.height(),
        );
    }

    /// One frame of [`App::track_layout`] in a `size` window (OS logical
    /// points) at `zoom`, with the viewport state the backend reports. The
    /// screen is in egui points, as egui-winit passes it: `size / zoom`.
    fn track(app: &mut App, ctx: &egui::Context, size: [f32; 2], zoom: f32, info: ViewportInfo) {
        ctx.set_zoom_factor(zoom);
        // Twice: a zoom set between passes applies from the next one.
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::from(size) / zoom,
                )),
                viewports: std::iter::once((egui::ViewportId::ROOT, info.clone())).collect(),
                ..Default::default()
            };
            headless_run(ctx, raw, |ui| app.track_layout(ui));
        }
    }

    fn normal() -> ViewportInfo {
        ViewportInfo {
            maximized: Some(false),
            fullscreen: Some(false),
            minimized: Some(false),
            ..Default::default()
        }
    }

    /// A phone held sideways has the width for two columns: the reading
    /// beside the graph, not above a graph that is under the bottom edge.
    #[test]
    fn a_landscape_phone_puts_the_reading_beside_the_graph() {
        let settings = Settings {
            density: Some(crate::settings::Density::Touch),
            ..Settings::default()
        };
        let mut app = session_app(settings, true, 0);
        let columns = run_layout_of(&mut app, 800.0, 360.0);
        let graph = columns.graph.expect("two columns");
        assert!(graph.inner_rect.width() >= 500.0, "{:?}", graph.inner_rect);
    }

    /// The side columns take their kept widths within the range a column
    /// may have; a window too narrow for them and the flexible column's
    /// least squeezes them, each by the same share of what it has to give.
    #[test]
    fn the_columns_share_the_window_width() {
        assert_eq!(column_widths(1000.0, &[240.0, 0.0], 1), [240.0, 760.0]);
        assert_eq!(column_widths(1000.0, &[0.0, 240.0], 0), [760.0, 240.0]);
        assert_eq!(column_widths(700.0, &[0.0], 0), [700.0]);
        // Out of range, as a hand-edited file can make them.
        assert_eq!(column_widths(1000.0, &[50.0, 0.0], 1), [180.0, 820.0]);
        assert_eq!(column_widths(1000.0, &[900.0, 0.0], 1), [480.0, 520.0]);
        // Squeezed: the flexible column keeps 300 pt.
        assert_eq!(column_widths(630.0, &[480.0, 0.0], 1), [330.0, 300.0]);
        assert_eq!(
            column_widths(1010.0, &[480.0, 0.0, 380.0], 1),
            [390.0, 300.0, 320.0]
        );
        // Nothing left to give: the side columns keep their least.
        assert_eq!(column_widths(400.0, &[480.0, 0.0], 1), [180.0, 220.0]);
    }

    /// `app`'s window at 1200 x 800 over `frames` frames of events; the
    /// last frame's AccessKit tree.
    fn wide_frames(
        app: &mut App,
        ctx: &egui::Context,
        frames: Vec<Vec<egui::Event>>,
    ) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let mut tree = Vec::new();
        for events in frames {
            let out = headless_frame(ctx, Some(screen), None, events, |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            tree = crate::app::test_support::a11y(&out).0;
        }
        tree
    }

    /// The line between the columns is dragged to resize the side column,
    /// within its range, and the width is the one the settings keep.
    #[test]
    fn dragging_the_column_edge_sets_the_kept_width() {
        use crate::app::test_support::{primary_button, to_rect};
        let mut app = session_app(Settings::default(), true, 0);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let tree = wide_frames(&mut app, &ctx, vec![vec![], vec![]]);
        let edge = tree
            .iter()
            .find(|(_, n)| n.label().is_some_and(|l| l.starts_with("Resize column")))
            .and_then(|(_, n)| n.bounds())
            .map(to_rect)
            .expect("the divider is in the tree");
        let before = app.settings.side_column_width();
        assert!((edge.center().x - before).abs() < 2.0, "{edge:?}");

        let from = edge.center();
        let to = from + egui::vec2(60.0, 0.0);
        wide_frames(
            &mut app,
            &ctx,
            vec![
                vec![egui::Event::PointerMoved(from)],
                vec![primary_button(from, true)],
                vec![egui::Event::PointerMoved(to)],
                vec![primary_button(to, false)],
                vec![],
            ],
        );
        assert_eq!(app.settings.side_column_width(), before + 60.0);

        // Far past the most a side column takes.
        let far = to + egui::vec2(600.0, 0.0);
        wide_frames(
            &mut app,
            &ctx,
            vec![
                vec![egui::Event::PointerMoved(to)],
                vec![primary_button(to, true)],
                vec![egui::Event::PointerMoved(far)],
                vec![primary_button(far, false)],
                vec![],
            ],
        );
        assert_eq!(app.settings.side_column_width(), SIDE_PANEL_MAX_WIDTH);
    }

    /// A window too narrow for the kept width draws the column narrower and
    /// leaves the kept width alone, so widening the window gives it back.
    #[test]
    fn a_squeezed_column_keeps_its_width_in_the_settings() {
        let mut settings = Settings::default();
        settings.set_side_column_width(480.0);
        let mut app = session_app(settings, true, 0);
        let columns = run_layout_of(&mut app, 700.0, 640.0);
        assert_eq!(app.settings.side_column_width(), 480.0);
        assert!(columns.graph.is_some());
        let columns = run_layout_of(&mut app, 2000.0, 640.0);
        assert!(columns.reading.inner_rect.width() > 440.0);
    }

    /// A resized window is kept in OS logical points whatever the UI zoom;
    /// the default size, the same size again, and a maximized, fullscreen,
    /// minimized or big-meter window change nothing but the maximized flag.
    #[test]
    fn the_window_size_is_kept_only_when_the_user_picked_it() {
        let mut app = test_app();
        let ctx = crate::app::styled_context();

        track(
            &mut app,
            &ctx,
            crate::settings::DEFAULT_WINDOW_SIZE,
            1.0,
            normal(),
        );
        assert_eq!(app.settings.window_size, None);
        assert!(!app.settings_save_owed(), "the default size");

        track(&mut app, &ctx, [1300.0, 900.0], 1.5, normal());
        assert_eq!(
            app.settings.window_size,
            Some([1300.0, 900.0]),
            "zoom undone"
        );
        assert!(app.settings_save_owed(), "resized");
        track(&mut app, &ctx, [1300.0, 900.0], 1.0, normal());
        assert!(!app.settings_save_owed(), "a zoom change alone");

        let maximized = ViewportInfo {
            maximized: Some(true),
            ..normal()
        };
        track(&mut app, &ctx, [1920.0, 1080.0], 1.0, maximized);
        assert_eq!(app.settings.window_size, Some([1300.0, 900.0]));
        assert!(app.settings.window_maximized);
        assert!(app.settings_save_owed(), "maximized");

        for info in [
            ViewportInfo {
                fullscreen: Some(true),
                ..normal()
            },
            // Some platforms report a minimized maximized window as not
            // maximized.
            ViewportInfo {
                minimized: Some(true),
                ..normal()
            },
        ] {
            track(&mut app, &ctx, [640.0, 480.0], 1.0, info);
            assert_eq!(app.settings.window_size, Some([1300.0, 900.0]));
            assert!(app.settings.window_maximized);
            assert!(!app.settings_save_owed());
        }

        track(&mut app, &ctx, [1300.0, 900.0], 1.0, normal());
        assert!(!app.settings.window_maximized, "un-maximized");
        app.settings_save_owed();
        app.big_meter_mode = BigMeterMode::Minimal;
        track(&mut app, &ctx, [300.0, 200.0], 1.0, normal());
        assert_eq!(app.settings.window_size, Some([1300.0, 900.0]));
        assert!(!app.settings_save_owed(), "a big meter readout");
    }
}
