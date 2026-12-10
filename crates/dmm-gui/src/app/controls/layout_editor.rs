//! The **Layout** section of the settings: the three layouts, one for each
//! number of columns, each a list of the panels by column with a tick to
//! show one and arrows to move it, and between them the window widths at
//! which one layout gives way to the next.
//!
//! The window under the settings is drawn from the same layouts, so every
//! tick and arrow shows at once on the layout in use; there is nothing to
//! apply and nothing to cancel, and **Reset layouts** is the way back.

use crate::a11y::ResponseA11yExt;
use crate::app::{App, BigMeterMode, Sizing, Toast};
use crate::settings::Panel;
use crate::settings::layouts::{Layout, Layouts, MAX_COLUMNS, Move, SWITCH_STEP, Switch};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, RichText, Ui};
use std::borrow::Cow;

/// The arrows on a panel's row. Both draw from the bundled fonts
/// (`the_editor_glyphs_draw`).
const UP: &str = "\u{25B2}";
const DOWN: &str = "\u{25BC}";
/// The switch widths' steps, and the mark on the layout in use.
const LOWER: &str = "\u{2212}";
const RAISE: &str = "+";
const IN_USE: &str = "\u{25CF}";

/// `panel` as the editor, and the panel's own heading, name it.
fn panel_name(l10n: &Localizer, panel: Panel) -> Cow<'_, str> {
    match panel {
        Panel::Reading => tr!(l10n, "layout-reading"),
        Panel::Specifications => tr!(l10n, "settings-specs", fields = "hidden"),
        Panel::Statistics => tr!(l10n, "settings-statistics"),
        Panel::Graph => tr!(l10n, "settings-graph"),
        Panel::Recording => tr!(l10n, "settings-recording"),
    }
}

/// What ticking `panel` shows.
fn panel_hover(l10n: &Localizer, panel: Panel) -> Cow<'_, str> {
    match panel {
        Panel::Reading => tr!(l10n, "layout-reading.hover"),
        Panel::Specifications => tr!(l10n, "settings-specs.hover"),
        Panel::Statistics => tr!(l10n, "settings-statistics.hover"),
        Panel::Graph => tr!(l10n, "settings-graph.hover"),
        Panel::Recording => tr!(l10n, "settings-recording.hover"),
    }
}

/// A closed layout on one line: the panels it shows, a column after
/// another.
fn summary(l10n: &Localizer, layout: &Layout) -> String {
    (0..layout.columns())
        .map(|c| {
            layout
                .column(c)
                .filter(|p| p.shown)
                .map(|p| panel_name(l10n, p.panel))
                .collect::<Vec<_>>()
                .join(" \u{00B7} ")
        })
        .filter(|column| !column.is_empty())
        .collect::<Vec<_>>()
        .join("  |  ")
}

/// A line of small print under a heading or a list.
fn note(ui: &mut Ui, text: &str) {
    let weak = ui.visuals().weak_text_color();
    ui.label(RichText::new(text).small().color(weak));
}

impl App {
    /// The **Layout** section, closed until asked for: three lists are a
    /// lot of rows for a panel most sessions never open.
    pub(super) fn show_layout_rows(&mut self, ui: &mut Ui) {
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let id = ui.make_persistent_id("Layout");
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        let title = tr!(l10n, "layout-heading");
        let row = ui.spacing().interact_size.y;
        let header = ui.horizontal(|ui| {
            ui.set_min_height(row);
            state
                .show_toggle_button(ui, egui::collapsing_header::paint_default_icon)
                .a11y_label(&title);
            let name = ui.add(egui::Label::new(&*title).sense(egui::Sense::click()));
            if name.clicked() {
                state.toggle(ui);
            }
            // Closed, the line says what opening it is for: which layout
            // this width takes, and what it holds.
            if !state.is_open() {
                let layouts = &self.settings.layouts;
                let caption = tr!(
                    l10n,
                    "layout-heading-caption",
                    count = layouts.columns_in_use() as u32,
                    panels = summary(l10n, layouts.current())
                );
                let weak = ui.visuals().weak_text_color();
                let caption = RichText::new(caption).small().color(weak);
                // The whole line opens it, the caption included.
                let caption = egui::Label::new(caption)
                    .truncate()
                    .sense(egui::Sense::CLICK);
                if ui.add(caption).clicked() {
                    state.toggle(ui);
                }
            }
        });
        state.show_body_indented(&header.response, ui, |ui| {
            let before = self.settings.layouts.clone();
            // Rounded down: a switch set to this width must be one the
            // window has reached.
            let window = ui.ctx().content_rect().width().floor();
            note(ui, &tr!(l10n, "layout-window-width", width = window as u32));
            self.open_the_layout_in_use(ui);
            for columns in 1..=MAX_COLUMNS {
                self.show_layout_section(ui, l10n, columns);
                match columns {
                    1 => self.show_switch_row(ui, l10n, Switch::Two, window),
                    2 => self.show_switch_row(ui, l10n, Switch::Three, window),
                    _ => {}
                }
            }
            let reset = ui
                .add_enabled(
                    self.settings.layouts != Layouts::default(),
                    egui::Button::new(tr!(l10n, "layout-reset")),
                )
                .on_hover_text(tr!(l10n, "layout-reset.hover"));
            if reset.clicked() {
                self.settings.layouts = Layouts::default();
                self.toasts
                    .push(Toast::info(tr!(l10n, "layout-reset-toast")));
            }
            if self.settings.layouts != before {
                // The window shows what was just arranged, not the big
                // meter over it; and at once, by the layout its width
                // now takes.
                self.big_meter_mode = BigMeterMode::Off;
                self.settings.layouts.use_for_width(window);
            }
        });
    }

    /// Opens the list of the layout in use and closes the others when the
    /// window takes another layout, by its width or by a switch width
    /// moved here: the open list is the one whose changes show.
    fn open_the_layout_in_use(&self, ui: &Ui) {
        let now = self.settings.layouts.columns_in_use();
        let seen = ui.make_persistent_id("layout_in_use_seen");
        let before = ui.data_mut(|d| d.get_temp::<usize>(seen));
        ui.data_mut(|d| d.insert_temp(seen, now));
        if before.is_none_or(|before| before == now) {
            return;
        }
        for columns in 1..=MAX_COLUMNS {
            let id = ui.make_persistent_id(("layout_section", columns));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                columns == now,
            );
            state.set_open(columns == now);
            state.store(ui.ctx());
        }
    }

    /// One layout: a line that opens on its list. The layout in use starts
    /// open and is marked; the others say what they show on their line.
    fn show_layout_section(&mut self, ui: &mut Ui, l10n: &Localizer, columns: usize) {
        let in_use = self.settings.layouts.columns_in_use() == columns;
        let id = ui.make_persistent_id(("layout_section", columns));
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, in_use);
        let title = tr!(l10n, "layout-columns", count = columns as u32);
        let layout = &self.settings.layouts.all()[columns - 1];
        let row = ui.spacing().interact_size.y;
        let header = ui.horizontal(|ui| {
            ui.set_min_height(row);
            state
                .show_toggle_button(ui, egui::collapsing_header::paint_default_icon)
                .a11y_label(&title);
            let name = ui.add(egui::Label::new(&*title).sense(egui::Sense::click()));
            if name.clicked() {
                state.toggle(ui);
            }
            if in_use {
                let mark = format!("{IN_USE} {}", tr!(l10n, "layout-in-use"));
                ui.label(RichText::new(mark).color(ui.visuals().strong_text_color()))
                    .on_hover_text(tr!(l10n, "layout-in-use.hover"));
            }
            if !state.is_open() {
                let weak = ui.visuals().weak_text_color();
                let text = RichText::new(summary(l10n, layout)).small().color(weak);
                let text = egui::Label::new(text).truncate().sense(egui::Sense::CLICK);
                if ui.add(text).clicked() {
                    state.toggle(ui);
                }
            }
        });
        state.show_body_indented(&header.response, ui, |ui| {
            self.show_layout_body(ui, l10n, columns);
        });
    }

    /// A layout's panels, a column after another, each on a row with its
    /// arrows and its tick. An empty column keeps its heading: it is where
    /// an arrow can take a panel.
    fn show_layout_body(&mut self, ui: &mut Ui, l10n: &Localizer, columns: usize) {
        let mut layout = self.settings.layouts.all()[columns - 1].clone();
        let before = layout.clone();
        for column in 0..columns {
            if columns > 1 {
                note(ui, &tr!(l10n, "layout-column", number = column as u32 + 1));
            }
            // The rows as the frame began: a panel an arrow has just sent
            // to the next column is not drawn there too, where the same
            // click would move it a second row.
            let placed: Vec<Panel> = before.column(column).map(|p| p.panel).collect();
            if placed.is_empty() {
                note(ui, &tr!(l10n, "layout-column-empty"));
            }
            for panel in placed {
                // A scope with an id of its own, so the arrows keep their
                // ids, and the keyboard its place on them, as the row
                // moves: `push_id` would still count the rows above.
                let row = egui::UiBuilder::new().scope_id(egui::Id::unique((
                    "layout_row",
                    columns,
                    panel,
                )));
                ui.scope_builder(row, |ui| {
                    ui.horizontal(|ui| panel_row(ui, l10n, &mut layout, panel));
                });
            }
        }
        if layout.is_big_meter() {
            note(ui, &tr!(l10n, "layout-big-meter"));
        }
        if layout != before {
            self.settings.layouts.all_mut()[columns - 1] = layout;
        }
    }

    /// A switch width: where it is, a step either way, and the window's
    /// own width, which is the one the user can see.
    fn show_switch_row(&mut self, ui: &mut Ui, l10n: &Localizer, switch: Switch, window: f32) {
        let layouts = &mut self.settings.layouts;
        let at = layouts.switch_width(switch);
        let columns: u32 = match switch {
            Switch::Two => 2,
            Switch::Three => 3,
        };
        ui.push_id(("layout_switch", columns), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(
                    l10n,
                    "layout-switch",
                    count = columns,
                    width = at as u32
                ));
                let size = Sizing::of(ui.ctx()).glyph();
                for (glyph, step, hover) in [
                    (LOWER, -SWITCH_STEP, "lower"),
                    (RAISE, SWITCH_STEP, "raise"),
                ] {
                    let to = layouts.switch_fit(switch, at + step);
                    let hover = tr!(
                        l10n,
                        "layout-switch-step.hover",
                        to = hover,
                        count = columns
                    );
                    let button = ui
                        .add_enabled(to != at, egui::Button::new(glyph).min_size(size))
                        .on_hover_text(&*hover)
                        .a11y_label(&hover);
                    if button.clicked() {
                        layouts.set_switch(switch, to);
                    }
                }
                let to = layouts.switch_fit(switch, window);
                let here = ui
                    .add_enabled(to != at, egui::Button::new(tr!(l10n, "layout-switch-here")))
                    .on_hover_text(tr!(
                        l10n,
                        "layout-switch-here.hover",
                        count = columns,
                        width = to as u32
                    ));
                if here.clicked() {
                    layouts.set_switch(switch, to);
                }
            });
        });
    }
}

/// `panel`'s row: up, down, and the tick that shows it. The reading's tick
/// is set and greyed: it can move, and is always shown.
fn panel_row(ui: &mut Ui, l10n: &Localizer, layout: &mut Layout, panel: Panel) {
    let name = panel_name(l10n, panel);
    let size = Sizing::of(ui.ctx()).glyph();
    for (glyph, step) in [(UP, Move::Up), (DOWN, Move::Down)] {
        let to = layout.moved(panel, step);
        let hover = match step {
            Move::Up => tr!(l10n, "layout-move-up.hover", panel = &*name),
            Move::Down => tr!(l10n, "layout-move-down.hover", panel = &*name),
        };
        let button = ui
            .add_enabled(to.is_some(), egui::Button::new(glyph).min_size(size))
            .on_hover_text(&*hover)
            .a11y_label(&hover);
        if let Some(to) = to.filter(|_| button.clicked()) {
            layout.panels = to;
        }
    }
    let mut shown = layout.shows(panel);
    let tick = ui
        .add_enabled(
            panel != Panel::Reading,
            egui::Checkbox::new(&mut shown, &*name),
        )
        .on_hover_text(panel_hover(l10n, panel))
        .on_disabled_hover_text(panel_hover(l10n, panel));
    if tick.changed() {
        layout.set_shown(panel, shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_glyphs_draw() {
        crate::app::test_support::assert_glyphs_drawn(
            egui::TextStyle::Button,
            &[UP, DOWN, LOWER, RAISE, IN_USE],
        );
    }

    /// A closed layout's line lists what it shows, by column, and leaves
    /// out a column that shows nothing.
    #[test]
    fn a_closed_layout_says_what_it_shows() {
        let l10n = crate::l10n::english();
        let mut layout = Layout::default_for(3);
        assert_eq!(
            summary(&l10n, &layout),
            "Reading \u{00B7} Specifications \u{00B7} Statistics  |  Graph  |  Recording"
        );
        layout.set_shown(Panel::Specifications, false);
        layout.set_shown(Panel::Graph, false);
        layout.set_shown(Panel::Recording, false);
        assert_eq!(summary(&l10n, &layout), "Reading \u{00B7} Statistics");
    }
}
