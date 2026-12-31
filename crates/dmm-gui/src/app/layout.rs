//! The window's panels and the columns that stack them — the reading with
//! its remote controls, the specs and the stats — plus the specs section variants, the
//! big meter toggle that cycles the reading to full screen and back, and the
//! window and panel sizes kept for the next launch.

use crate::app::shortcuts::Shortcut;
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, Ui};

use super::{App, BigMeterMode, Sizing, frame_panel, on_frame};
use crate::a11y::ResponseA11yExt;
use crate::app::{PANEL_TEXT_SIZE, SMALL_TEXT_SIZE};
use crate::display;
use crate::divider::{Divider, Moves};
use crate::layout::{
    Align, AsNode as _, Button, Cx, Node, Rank, Slot, button, choice, column, custom, form, forms,
    line_across, nothing, page, parts, pt, row, show, size_of, text,
};
pub(super) use crate::settings::Panel;
use crate::settings::{DEFAULT_WINDOW_SIZE, SIDE_PANEL_MAX_WIDTH, SIDE_PANEL_MIN_WIDTH};
use crate::specs::Specs;

/// The least width left to the column that takes what the others leave:
/// the others give way to it, down to their own least.
const FLEXIBLE_MIN_WIDTH: f32 = 300.0;

/// The window's `columns` beside each other, each drawn by `paint`, at the
/// widths in `wishes`: whole, within the range a column may have. The column
/// at `flexible` has none and takes the rest. Where that is under its least,
/// each of the others gives up the same share of what it has over its own, so
/// a window made narrower squeezes them and one made wider gives the widths
/// back: the wishes are never written from here.
fn columns_node(
    width: f32,
    columns: &[usize],
    flexible: usize,
    wishes: &[f32],
    paint: impl Fn(&mut App, usize, Slot<'_>) + Clone + 'static,
) -> Node {
    let others = SIDE_PANEL_MIN_WIDTH * (columns.len() - 1) as f32;
    // In a window too narrow for all of them it has what there is.
    let least = FLEXIBLE_MIN_WIDTH.min(width - others).max(0.0);
    let column = |(i, (id, wish)): (usize, (&usize, &f32))| {
        let paint = paint.clone();
        let paint = move |app: &mut App, at: Slot<'_>| paint(app, i, at);
        let column = Node::from(custom(("column", id), egui::Vec2::ZERO, paint)).id(i);
        if i == flexible {
            return column.grow(1.0).least(least);
        }
        let wish = wish.clamp(SIDE_PANEL_MIN_WIDTH, SIDE_PANEL_MAX_WIDTH);
        column.sized(wish, SIDE_PANEL_MIN_WIDTH)
    };
    let columns = columns.iter().zip(wishes).enumerate().map(column);
    row(columns.collect()).align(Align::Fill)
}

/// The plot's comfortable height with its toolbar, axis and minimap, and
/// the log's: what a column keeps for them before its other panels take
/// their full forms.
const GRAPH_COMFORT: f32 = 320.0;
const RECORDING_COMFORT: f32 = 140.0;

impl App {
    /// Whether the settings show `panel`. The reading always is.
    pub(super) fn shows(&self, panel: Panel) -> bool {
        self.settings.shows(panel)
    }

    /// The window's columns side by side, each its place in the layout and
    /// the panels it draws, in its own page scroller. The column at
    /// `flexible` sits on the background; the others sit on `frame_fill`, the
    /// palette's Frame surface, at the widths in `wishes`, which a divider
    /// dragged or moved from the keyboard rewrites.
    ///
    /// Not egui panels, which keep a width of their own that a squeezed
    /// window would write over the kept one.
    pub(super) fn show_columns(
        &mut self,
        ui: &mut Ui,
        frame_fill: egui::Color32,
        columns: Vec<(usize, Vec<Panel>)>,
        flexible: usize,
        wishes: &mut [f32],
    ) {
        let area = ui.available_rect_before_wrap();
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let ids: Vec<usize> = columns.iter().map(|(id, _)| *id).collect();
        let columns = std::rc::Rc::new(columns);
        let paint = move |app: &mut Self, i: usize, at: Slot<'_>| {
            let (column, panels) = &columns[i];
            let (ui, rect) = (at.ui, at.rect);
            ui.shrink_clip_rect(rect);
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
            let shown = frame.show(ui, |ui| {
                ui.expand_to_include_rect(ui.max_rect());
                if i != flexible {
                    on_frame(ui, frame_fill);
                }
                app.show_column(ui, *column, panels);
            });
            if i == flexible {
                shown.response.a11y_role(egui::accesskit::Role::Main);
            }
        };
        let node = columns_node(area.width(), &ids, flexible, wishes, paint);
        let layout = show(self, ui, area, "columns", &node);
        let Some(rest) = layout.place(flexible).map(|at| at.w) else {
            return;
        };
        // After every column, so the handles are over their contents and a
        // lit line is not half covered by the next column.
        for i in (0..ids.len()).filter(|i| *i != flexible) {
            let Some(at) = layout.place(i) else {
                continue;
            };
            let before = i < flexible;
            let x = if before {
                at.x + at.w - 0.5 * line.width
            } else {
                at.x + 0.5 * line.width
            };
            ui.painter().vline(x, area.y_range(), line);
            let Some(moved) = self.show_column_divider(ui, i, x, area.y_range()) else {
                continue;
            };
            let most = at.w + (rest - FLEXIBLE_MIN_WIDTH).max(0.0);
            let widths = SIDE_PANEL_MIN_WIDTH..=most.min(SIDE_PANEL_MAX_WIDTH);
            let grown = if before { moved } else { -moved };
            if let Some(width) = resized(wishes[i], at.w, grown, widths) {
                wishes[i] = width.round();
            }
        }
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
        let reach = Sizing::of(ui.ctx()).grab(ui.style().interaction.resize_grab_radius_side);
        let divider = Divider {
            id: egui::Id::unique(("column_divider", column)),
            name: &tr!(self.l10n, "recording-reading-resize.a11y"),
            moves: Moves::Sideways,
            at: x,
            span: y_range,
            reach: [reach; 2],
        };
        divider.show(ui)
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
    /// column `column`: a page, which scrolls in a window too short for it.
    pub(super) fn show_column(&mut self, ui: &mut Ui, column: usize, panels: &[Panel]) {
        let shown: Vec<Panel> = panels.iter().copied().filter(|p| self.draws(*p)).collect();
        // The forms are those of the height with the settings closed: opening
        // them, where the layouts are arranged, must not change what is being
        // arranged. Kept as what the window's height leaves the columns, so a
        // window resized under the open settings is followed.
        let window = ui.ctx().content_rect().height();
        let area = ui.available_rect_before_wrap();
        if !self.settings_open || self.columns_under_window.is_none() {
            self.columns_under_window = Some(window - area.height());
        }
        let under_window = self.columns_under_window.unwrap_or_default();
        let (panels, graph_least) = self.panels(ui, &shown, area.width());
        let page = page(("column", column), panels).judged_at(window - under_window);

        let layout = show(self, ui, area, ("column", column), &page);
        if let Some(form) = layout.form("sub-values") {
            self.set_all_shown(form == "all");
        }
        if layout.form("reading") == Some("full")
            && let Some(size) = layout.scale("value")
        {
            self.reading_size_drawn = size;
        }
        let height = |panel: Panel| layout.place(panel.key()).map(|place| place.h);
        let (graph, recording) = (height(Panel::Graph), height(Panel::Recording));
        if let (Some(graph), Some(recording)) = (graph, recording) {
            self.recording_panel.most_height = recording + graph - graph_least;
        }
    }

    /// What a surface is made with.
    pub(super) fn cx<'a>(&'a self, ui: &'a Ui) -> Cx<'a> {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        Cx::new(ui, &self.l10n, tc)
    }

    /// `shown`, the panels of a column `width` wide, under each other with a
    /// line between them, and the least height of the graph among them.
    ///
    /// The graph takes the height the others leave, or the recording where
    /// there is no graph. Beside either, the others are in full only while it
    /// keeps its comfort.
    fn panels(&mut self, ui: &Ui, shown: &[Panel], width: f32) -> (Node, f32) {
        let at = |panel| shown.iter().position(|p| *p == panel);
        let (graph, recording) = (at(Panel::Graph), at(Panel::Recording));
        let shares = graph.is_some() || recording.is_some();
        // The recording's height is dragged on its side to the graph.
        let dragged = graph.zip(recording);
        let dragged = dragged.map(|(graph, it)| if graph < it { it } else { it + 1 });
        let mut graph_least = 0.0;
        let mut parts = Vec::new();
        for (i, &panel) in shown.iter().enumerate() {
            let line = if dragged == Some(i) {
                self.recording_divider(panel == Panel::Recording)
            } else {
                line_across().into()
            };
            let named = |node: Node| {
                let around = crate::layout::panel(("panel", panel.key()));
                node.inside(around).id(panel.key())
            };
            let part = match panel {
                Panel::Reading => named(self.reading_panel(ui, shares)).into(),
                Panel::Statistics => named(self.stats_panel(ui)).into(),
                Panel::Specifications => named(self.specs_panel(ui, graph.is_some())).into(),
                Panel::Graph => {
                    let (node, least) = self.graph_panel(ui, width);
                    graph_least = least;
                    named(node).grow(1.0).least(least).comfort(GRAPH_COMFORT)
                }
                Panel::Recording => {
                    let (node, least) = self.recording_part(ui, width);
                    if graph.is_some() {
                        let height = self.settings.recording_height();
                        named(node).sized(height, least.min(height))
                    } else {
                        named(node)
                            .grow(1.0)
                            .least(least)
                            .comfort(RECORDING_COMFORT)
                    }
                }
            };
            parts.extend(parts![(i > 0).then_some(line), part]);
        }
        let gap = pt(ui.spacing().item_spacing.y);
        (column![parts].gap(gap), graph_least)
    }

    /// The reading with what belongs to it: the meter's buttons and the
    /// Scale and Alarm chips, their editors, and the notices about the
    /// connection.
    ///
    /// Where it `shares` the column's height the reading can be on one line,
    /// unless it is asked for larger than standard.
    fn reading_panel(&self, ui: &Ui, shares: bool) -> Node {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let folded = self.aux_folded();
        let aux = self.aux_shown_where(true);
        let cx = display::ReadingCtx {
            l10n: &self.l10n,
            tc: &tc,
            state: self.reading_state(),
            choices: self.readouts(),
            meter: self.capture.meter_id,
            aux: &aux,
        };
        let measurement = self.last_measurement.as_ref();
        let zoom = self.settings.reading_zoom_pct();
        let most = display::BASE_READING_FONT_SIZE * zoom as f32 / 100.0;
        let size = match measurement {
            Some(_) => most,
            // At the size the reading had, so that a lost link leaves the
            // panels under it where they were.
            None => self.reading_size_drawn.min(most),
        };
        let short = shares && zoom <= 100;
        // What comes for a moment costs no panel its form.
        let passing = |node: Node| node.weighed_as(nothing());
        let editors = parts![
            self.transform_editor(ui).map(passing),
            self.alarm_editor(ui).map(passing),
        ];
        let notices = self.notices(ui, self.connection_notice().as_ref());
        let notices: Vec<_> = notices.into_iter().map(passing).collect();
        column![
            display::reading(ui, cx, measurement, folded.as_ref(), size, short),
            self.remote_controls(ui, pt(PANEL_TEXT_SIZE), true),
            editors,
            notices,
        ]
        .gap(pt(ui.spacing().item_spacing.y))
    }

    /// The big-meter toggle: ⊞ while a press gives the reading more of the
    /// window, ⊟ when it brings the panels back. The same round as the
    /// shortcut, so the reading alone can be reached, and left, without a
    /// keyboard.
    pub(super) fn big_meter_toggle(&self, ui: &Ui) -> Button {
        let keys = self
            .keymap
            .keys(Shortcut::CycleBigMeter, ui.ctx(), &self.l10n);
        // What the next press does, as `cycle_big_meter` steps.
        let meter_layout = self.settings.layouts.current().is_big_meter();
        let hover = match self.big_meter_mode {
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
        };
        toggle_button(ui, self.big_meter_mode)
            .hover(&*hover)
            .a11y_label(&*hover)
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

    /// What the specifications have to say of the reading.
    fn specs<'a>(&'a self, cx: Cx<'a>) -> Specs<'a> {
        let m = self.last_measurement.as_ref();
        Specs {
            cx,
            spec: m.and_then(|m| m.spec),
            mode_spec: m.and_then(|m| m.mode_spec),
            manual_url: self.manual_url(),
            fields: self.settings.spec_fields,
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

    /// The specifications in a column: on one line beside the graph, whose
    /// plot would jump at every auto-range step under anything taller, and
    /// elsewhere in full where they have the room, folded or not as their
    /// heading was last left. Their height changes with the range, and holding it
    /// keeps the panels' forms through auto-ranging.
    fn specs_panel(&self, ui: &Ui, beside_graph: bool) -> Node {
        let specs = self.specs(self.cx(ui));
        let expanded = self.settings.specs_expanded();
        let full = || specs.panel(expanded).hold("specs full");
        let forms = forms![
            (!beside_graph).then(|| form("full", full())),
            form("line", specs.line(pt(SMALL_TEXT_SIZE))),
        ];
        let mode = self.last_measurement.as_ref().map(|m| &m.mode);
        let of = (
            self.capture.meter_id,
            mode,
            expanded,
            self.settings.spec_fields,
        );
        choice("specifications", forms)
            .rank(Rank::Specifications)
            .epoch(of)
    }

    /// The specifications under the big meter, on a line of their own.
    pub(super) fn specs_under_reading(&self, ui: &Ui) -> Option<Node> {
        let specs = self.specs(self.cx(ui));
        let line = || specs.line(display::UNDER_READING);
        self.specs_shown().then(line)
    }
}

/// What a panel drawn `drawn` long has for its length once a drag or a key has
/// made it `grown` longer, within `lengths`.
///
/// One the window squeezes under its `kept` length has no room to grow: only a
/// move that shortens it further is one to keep, or the squeezed length would
/// replace the kept one.
pub(super) fn resized(
    kept: f32,
    drawn: f32,
    grown: f32,
    lengths: std::ops::RangeInclusive<f32>,
) -> Option<f32> {
    let length = (drawn + grown).min(*lengths.end()).max(*lengths.start());
    (kept <= drawn + 0.5 || length < drawn).then_some(length)
}

/// The big-meter toggle, with no word on what it does.
fn toggle_button(ui: &Ui, mode: BigMeterMode) -> Button {
    let icon = match mode {
        BigMeterMode::Off | BigMeterMode::Full => "\u{229E}",
        BigMeterMode::Minimal => "\u{229F}",
    };
    let face = text(icon, pt(14.0)).color(ui.visuals().weak_text_color());
    button("big meter", face, |app, _| app.cycle_big_meter()).min_size(Sizing::of(ui.ctx()).glyph())
}

/// How wide the toggle beside the panels is, for what lines up with it.
pub(crate) fn big_meter_toggle_width(ui: &Ui) -> f32 {
    big_meter_toggle_size(ui, BigMeterMode::Off).x
}

/// The size of the big-meter toggle.
pub(super) fn big_meter_toggle_size(ui: &Ui, mode: BigMeterMode) -> egui::Vec2 {
    let size = size_of(ui, &toggle_button(ui, mode).into(), 0.0);
    egui::vec2(size.w, size.h)
}

#[cfg(test)]
mod tests;
