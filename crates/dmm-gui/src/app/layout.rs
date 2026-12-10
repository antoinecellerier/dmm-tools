//! The window's panels and the columns that stack them — the reading with
//! its remote controls, the specs and the stats — plus the specs section variants, the
//! big meter toggle that cycles the reading to full screen and back, and the
//! window and panel sizes kept for the next launch.

use crate::app::shortcuts::Shortcut;
use dmm_lib::specs::{ModeSpecInfo, SpecInfo};
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, RichText, Ui};

use super::stats_panel::StatsPlace;
use super::{App, BigMeterMode, Sizing};
use crate::a11y::ResponseA11yExt;
use crate::display;
use crate::settings::{DEFAULT_WINDOW_SIZE, SIDE_PANEL_MAX_WIDTH, SIDE_PANEL_MIN_WIDTH};
use crate::specs;

/// The wide layout's resizable reading panel, as `Panel::left` names it.
pub(super) const READING_PANEL: &str = "reading_panel";

/// The id egui keeps the reading panel's state under when it is shown in
/// `ui`: the panel's salt under `ui`'s scope, the way `Panel` derives it.
pub(super) fn reading_panel_id(ui: &Ui) -> egui::Id {
    ui.scope_id().with_salt(egui::IdSalt::new(READING_PANEL))
}

/// The id of the reading panel's resize handle: egui derives it from the
/// panel's id in `resize_widget_id` (`containers/panel.rs`).
fn reading_panel_resize_id(ui: &Ui) -> egui::Id {
    reading_panel_id(ui).with("__resize")
}

/// One of the window's panels: what a column is a list of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Panel {
    /// The reading with the meter's buttons, the Scale and Alarm chips and
    /// their editors, and the notices about the connection.
    Reading,
    Specifications,
    Statistics,
    /// The toolbar, the plot, the minimap and the histogram.
    Graph,
    Recording,
}

/// The column beside the graph in a wide window.
pub(super) const SIDE_COLUMN: &[Panel] =
    &[Panel::Reading, Panel::Specifications, Panel::Statistics];

/// The wide window's centre column.
pub(super) const GRAPH_COLUMN: &[Panel] = &[Panel::Graph, Panel::Recording];

/// The narrow window's one column.
pub(super) const ONE_COLUMN: &[Panel] = &[
    Panel::Reading,
    Panel::Specifications,
    Panel::Statistics,
    Panel::Graph,
    Panel::Recording,
];

/// The page scrollers one multi-panel layout ends up with: the wide layout
/// has one per column, the narrow layout only the reading column (the graph
/// is stacked inside it).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "tests read whether a column had to scroll")
)]
pub(super) struct Columns {
    pub(super) reading: egui::scroll_area::ScrollAreaOutput<()>,
    pub(super) graph: Option<egui::scroll_area::ScrollAreaOutput<()>>,
}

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
        match panel {
            Panel::Reading => true,
            Panel::Specifications => self.settings.show_specs,
            Panel::Statistics => self.settings.show_stats,
            Panel::Graph => self.settings.show_graph,
            Panel::Recording => self.settings.show_recording,
        }
    }

    /// A column inside its page scroller: in a window too short for it, what
    /// is at the bottom used to be cut off with no way to reach it.
    ///
    /// Returns the scroller's output so tests can see whether it had to scroll.
    pub(super) fn show_column_scrolled(
        &mut self,
        ui: &mut Ui,
        salt: &'static str,
        panels: &[Panel],
    ) -> egui::scroll_area::ScrollAreaOutput<()> {
        egui::ScrollArea::vertical()
            .id_salt(salt)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                self.show_column(ui, panels);
                crate::a11y::scroll_to_focus(ui);
            })
    }

    /// The shown ones of `panels`, top to bottom.
    ///
    /// A panel's form follows what shares its column. Beside the graph or
    /// the recording, which take whatever height is left, the others are
    /// drawn short: the reading on one line, the specifications as a line
    /// and the statistics as a strip. In a column of their own they have its
    /// height: the large reading, the specifications that fold and the
    /// statistics table.
    ///
    /// A separator parts two panels, but not the short specifications line
    /// from what is above it.
    pub(super) fn show_column(&mut self, ui: &mut Ui, panels: &[Panel]) {
        let stretches = |p: &Panel| matches!(p, Panel::Graph | Panel::Recording);
        let with_stretch = panels.iter().any(|p| stretches(p) && self.shows(*p));
        let mut drawn_any = false;
        let mut split_drawn = false;
        for &panel in panels {
            let part = |ui: &mut Ui| {
                if drawn_any {
                    ui.separator();
                }
            };
            match panel {
                Panel::Reading => {
                    part(ui);
                    in_panel_scope(ui, "reading", |ui| {
                        self.show_reading_panel(ui, with_stretch);
                    });
                    if !with_stretch {
                        ui.add_space(8.0);
                    }
                }
                Panel::Specifications if self.specs_shown() => {
                    if !with_stretch {
                        part(ui);
                    }
                    in_panel_scope(ui, "specifications", |ui| {
                        if with_stretch {
                            self.show_specs_section_compact(ui);
                        } else {
                            self.show_specs_section(ui, 1.0);
                        }
                    });
                }
                Panel::Statistics if self.shows(panel) => {
                    part(ui);
                    let place = if with_stretch {
                        StatsPlace::Strip
                    } else {
                        StatsPlace::Column
                    };
                    in_panel_scope(ui, "statistics", |ui| {
                        self.show_stats_section(ui, place, 1.0);
                    });
                }
                // The two share the height left, split by a divider: drawn
                // together where the first of them stands.
                Panel::Graph | Panel::Recording if with_stretch && !split_drawn => {
                    part(ui);
                    self.show_split_in_scroller(ui);
                    split_drawn = true;
                }
                _ => continue,
            }
            drawn_any = true;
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
        let picked = ui
            .scope(|ui| {
                if compact {
                    display::show_reading_compact(ui, &cx, measurement)
                } else {
                    display::show_reading(ui, &cx, measurement)
                }
            })
            .inner;
        if let Some(pick) = picked {
            self.apply_pick(pick);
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
        let tooltip = match self.big_meter_mode {
            BigMeterMode::Off => tr_keys!(self.l10n, "recording-big-meter-on.hover", keys = &keys),
            BigMeterMode::Full => {
                tr_keys!(self.l10n, "recording-big-meter-minimal.hover", keys = &keys)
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
    ///
    /// `ui` is the one the reading panel is shown in, whose id it is under.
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
        // egui stores the panel's state when a drag ends, not during it.
        if let Some(panel) = egui::PanelState::load(ctx, reading_panel_id(ui)) {
            let width = panel.outer_rect.width().round();
            if width.is_finite() && width != self.settings.reading_panel_width {
                self.settings.reading_panel_width = width;
            }
        }
    }

    /// Keyboard access to the wide layout's reading-panel resize handle.
    /// egui's `Panel::left(..).resizable(true)` allocates a drag-sense
    /// handle at the panel's right edge, which is focusable but has no
    /// visible focus indicator and no keyboard action. This labels it, wires
    /// Left/Right to resize the panel and paints a focus ring, consistent
    /// with the recording-panel divider.
    ///
    /// The reading panel's edge, lit again over the graph column while it is
    /// hovered or held. egui lights it under the panels drawn after it
    /// (its TODO on emilk/egui#1516), and the graph column covers half the
    /// line: half as heavy as the recording and histogram dividers. Called
    /// once the graph column is drawn; the stroke and place are egui's.
    pub(super) fn reading_panel_edge_on_top(ui: &Ui, panel_rect: egui::Rect) {
        let Some(edge) = ui.ctx().read_response(reading_panel_resize_id(ui)) else {
            return;
        };
        let widgets = &ui.visuals().widgets;
        let stroke = if edge.dragged() {
            widgets.active.fg_stroke
        } else if edge.hovered() {
            widgets.hovered.fg_stroke
        } else {
            return;
        };
        let x = panel_rect.right() - 0.5 * stroke.width;
        ui.painter().vline(x, panel_rect.y_range(), stroke);
    }

    /// `ui` is the one the reading panel is shown in, whose id it is under;
    /// `panel_rect` is the panel's rect this frame.
    pub(super) fn reading_panel_resize_a11y(&self, ui: &Ui, panel_rect: egui::Rect) {
        let ctx = ui.ctx();
        let reading_panel_id = reading_panel_id(ui);
        let reading_panel_resize_id = reading_panel_resize_id(ui);
        crate::a11y::set_accessible_label(
            ui,
            reading_panel_resize_id,
            &tr!(self.l10n, "recording-reading-resize.a11y"),
        );
        if ctx.memory(|m| m.focused()) == Some(reading_panel_resize_id) {
            let delta = crate::a11y::arrow_resize(
                ctx,
                reading_panel_resize_id,
                crate::a11y::ResizeAxis::Horizontal,
                20.0,
            );
            if delta != 0.0
                && let Some(mut state) = egui::PanelState::load(ctx, reading_panel_id)
            {
                let new_width = (state.outer_rect.width() + delta)
                    .clamp(SIDE_PANEL_MIN_WIDTH, SIDE_PANEL_MAX_WIDTH);
                state.outer_rect.max.x = state.outer_rect.min.x + new_width;
                ctx.data_mut(|d| d.insert_persisted(reading_panel_id, state));
            }
            // Paint a 3px focus indicator on the panel's right edge — the
            // standard focus ring is invisible on the thin vline egui uses
            // to draw the panel boundary.
            let stroke_color = crate::a11y::focus_ring_color(ui.visuals());
            ui.painter().vline(
                panel_rect.right(),
                panel_rect.y_range(),
                egui::Stroke::new(3.0_f32, stroke_color),
            );
        }
    }

    pub(super) fn cycle_big_meter(&mut self) {
        match self.big_meter_mode {
            BigMeterMode::Off => {
                let already_big = !self.settings.show_graph
                    && !self.settings.show_recording
                    && !self.settings.show_stats
                    && !self.settings.show_specs;
                if already_big {
                    // All panels already hidden via settings — restore them all.
                    self.settings.show_graph = true;
                    self.settings.show_recording = true;
                    self.settings.show_stats = true;
                    self.settings.show_specs = true;
                } else {
                    self.big_meter_mode = BigMeterMode::Full;
                }
            }
            BigMeterMode::Full => {
                self.big_meter_mode = BigMeterMode::Minimal;
            }
            BigMeterMode::Minimal => {
                self.big_meter_mode = BigMeterMode::Off;
            }
        }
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
        self.settings.show_specs
            && (self
                .last_measurement
                .as_ref()
                .is_some_and(|m| m.spec.is_some() || m.mode_spec.is_some())
                || self.manual_url().is_some())
    }

    /// Render specs for the wide (side panel) layout, folded or not as the
    /// user last left its heading, with the fields picked in Settings.
    fn show_specs_section(&mut self, ui: &mut Ui, scale: f32) {
        let expanded = self.settings.specs_expanded;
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
            self.settings.specs_expanded = !expanded;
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
        app.settings.show_specs = false;
        assert!(!app.specs_shown());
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
        let narrow = button_ids(&mut app, 899.0, &labels);
        let wide = button_ids(&mut app, 900.0, &labels);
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

        for _ in 0..3 {
            headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                columns = app.show_window(ui, &ctx).1;
            });
        }

        columns.expect("the settings leave a panel beside the reading")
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
            for (width, name) in [(1000.0, "wide"), (700.0, "narrow")] {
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
            Settings {
                show_recording: false,
                ..Settings::default()
            },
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
        let settings = Settings {
            show_recording: false,
            ..Settings::default()
        };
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
        let columns = run_layout(700.0, 640.0);
        assert_no_scrollbar("the narrow column", &columns.reading);
        assert!(columns.graph.is_none(), "narrow has one column");
    }

    /// The narrow layout's log takes the rest of its panel, as the wide
    /// layout's does: a recording panel dragged tall shows more of the log,
    /// down to the bottom of the window, and the column still fits.
    #[test]
    fn a_tall_recording_panel_in_the_narrow_layout_is_filled_by_its_log() {
        let settings = Settings {
            recording_height: 500.0,
            ..Settings::default()
        };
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
        let narrow = run_layout_as(700.0, 640.0, Settings::default(), false);
        assert_no_scrollbar("the narrow column", &narrow.reading);
    }

    /// Too short for the stack: the graph keeps its floor and the column grows
    /// past the viewport, which is what hands the user a scrollbar and the
    /// wheel instead of cropping the graph.
    #[test]
    fn a_window_too_short_for_the_stack_scrolls_the_column() {
        let columns = run_layout(700.0, 300.0);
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

    /// The width is read from the state egui keeps under the panel's own id,
    /// which nothing checks at compile time: egui 0.37 moved panel ids under
    /// the parent ui's scope, and the width silently stopped being kept.
    #[test]
    fn the_reading_panel_width_is_kept() {
        let mut app = test_app();
        let ctx = crate::app::styled_context();
        let width = app.settings.reading_panel_width + 40.0;
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                viewports: std::iter::once((egui::ViewportId::ROOT, normal())).collect(),
                ..Default::default()
            };
            headless_run(&ctx, raw, |ui| {
                egui::Panel::left(READING_PANEL)
                    .default_size(width)
                    .resizable(true)
                    .frame(egui::Frame::NONE)
                    // Filled, as the reading column fills it: an empty panel
                    // shrinks to its minimum.
                    .show(ui, |ui| ui.allocate_space(ui.available_size()));
                app.track_layout(ui);
            });
        }
        assert_eq!(app.settings.reading_panel_width, width);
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
