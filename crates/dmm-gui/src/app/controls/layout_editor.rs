//! The **Layout** section of the settings: the three layouts, one for each
//! number of columns, behind three tabs. The one picked is drawn as its
//! columns, side by side where the settings are wide enough, each a card
//! of rows: a panel's tick to show it and a grip to move it, by a drag or
//! by the arrow keys. Under them, how many columns a window as wide as
//! this one has.
//!
//! The window under the settings is drawn from the same layouts, so every
//! tick and move shows at once on the layout in use; there is nothing to
//! apply and nothing to cancel, and **Reset layouts** is the way back.

use crate::a11y::ResponseA11yExt;
use crate::app::{App, BigMeterMode, Sizing, Toast};
use crate::settings::Panel;
use crate::settings::layouts::{Layout, Layouts, MAX_COLUMNS, Move, Switch};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, RichText, Ui};
use std::borrow::Cow;

/// The mark on the layout in use.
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
            let tab = self.show_layout_tabs(ui, l10n);
            let layouts = &self.settings.layouts;
            note(
                ui,
                &tr!(
                    l10n,
                    "layout-widths",
                    window = window as u32,
                    two = layouts.switch_width(Switch::Two) as u32,
                    three = layouts.switch_width(Switch::Three) as u32
                ),
            );
            self.show_layout_body(ui, l10n, tab, window);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(l10n, "layout-use-here"));
                let in_use = self.settings.layouts.columns_in_use();
                for columns in 1..=MAX_COLUMNS {
                    let hover = tr!(l10n, "layout-use-here.hover", count = columns as u32);
                    let pick = ui
                        .add_enabled(
                            Layouts::can_use_at(window, columns),
                            egui::Button::selectable(columns == in_use, columns.to_string()),
                        )
                        .on_hover_text(&*hover)
                        .a11y_label(&hover);
                    if pick.clicked() {
                        self.settings.layouts.use_columns_at(window, columns);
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
            });
            if self.settings.layouts != before {
                // The window shows what was just arranged, not the big
                // meter over it; and at once, by the layout its width
                // now takes.
                self.big_meter_mode = BigMeterMode::Off;
                self.settings.layouts.use_for_width(window);
            }
        });
    }

    /// The three layouts as tabs, the one the window uses marked; the
    /// number of columns of the one picked. It starts on the layout in
    /// use and goes back to it whenever the window takes another, by its
    /// width or by a choice made here: that is the one whose changes show.
    fn show_layout_tabs(&self, ui: &mut Ui, l10n: &Localizer) -> usize {
        let in_use = self.settings.layouts.columns_in_use();
        let id = ui.make_persistent_id("layout_tab");
        let (seen, mut tab) = ui
            .data(|d| d.get_temp::<(usize, usize)>(id))
            .unwrap_or((in_use, in_use));
        if seen != in_use {
            tab = in_use;
        }
        ui.horizontal_wrapped(|ui| {
            for columns in 1..=MAX_COLUMNS {
                let title = tr!(l10n, "layout-columns", count = columns as u32);
                let button = if columns == in_use {
                    let said = tr!(l10n, "layout-columns-in-use", count = columns as u32);
                    ui.add(egui::Button::selectable(
                        tab == columns,
                        format!("{title} {IN_USE}"),
                    ))
                    .on_hover_text(tr!(l10n, "layout-in-use.hover"))
                    .a11y_label(&said)
                } else {
                    ui.add(egui::Button::selectable(tab == columns, &*title))
                };
                if button.clicked() {
                    tab = columns;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(id, (in_use, tab)));
        tab
    }

    /// A layout's panels by column, each on a row with its arrows and its
    /// tick: the columns side by side where the settings are wide enough,
    /// each as wide as its share of the window, so the list has the
    /// window's shape; one under another otherwise. An empty column keeps
    /// its place: it is where an arrow can take a panel.
    fn show_layout_body(&mut self, ui: &mut Ui, l10n: &Localizer, columns: usize, window: f32) {
        let mut layout = self.settings.layouts.all()[columns - 1].clone();
        // The rows as the frame began: a panel an arrow has just sent to
        // another column is not drawn there too, where the same click
        // would move it again.
        let before = layout.clone();
        let mut cards = Cards::default();
        if let Some(widths) = card_widths(ui, l10n, &before, window) {
            cards.side_by_side = true;
            // The cards are as tall as the tallest was last frame.
            let id = ui.make_persistent_id(("layout_cards", columns));
            let tallest: f32 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let mut tallest_now: f32 = 0.0;
            ui.horizontal_top(|ui| {
                for (column, width) in widths.into_iter().enumerate() {
                    let card = egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(width - card_edges(ui));
                            ui.set_min_height(tallest);
                            let rows = ui.scope(|ui| {
                                column_rows(ui, l10n, &mut layout, &before, column, &mut cards);
                            });
                            tallest_now = tallest_now.max(rows.response.rect.height());
                        });
                    });
                    cards.rects.push(card.response.rect);
                }
            });
            if tallest_now != tallest {
                ui.data_mut(|d| d.insert_temp(id, tallest_now));
                ui.ctx().request_repaint();
            }
        } else {
            // One under another, each the settings' width: the same rows,
            // moved the same way.
            for column in 0..columns {
                let card = if columns > 1 {
                    egui::Frame::group(ui.style())
                        .show(ui, |ui| {
                            ui.set_width(cards_room(ui) - card_edges(ui));
                            column_rows(ui, l10n, &mut layout, &before, column, &mut cards);
                        })
                        .response
                } else {
                    ui.scope(|ui| column_rows(ui, l10n, &mut layout, &before, column, &mut cards))
                        .response
                };
                cards.rects.push(card.rect);
            }
        }
        // This frame's widest row, not the widest ever: a denser look or
        // a shorter language gives the cards their room back.
        let kept: f32 = ui.data(|d| d.get_temp(card_row_id())).unwrap_or_default();
        if cards.widest > 0.0 && cards.widest != kept {
            ui.data_mut(|d| d.insert_temp(card_row_id(), cards.widest));
            ui.ctx().request_repaint();
        }
        if let Some(panel) = cards.show_drag(ui, l10n, &mut layout) {
            cards.moved = Some(panel);
        }
        say_move(ui, l10n, &layout, cards.moved, &cards.rects);
        if layout.is_big_meter() {
            note(ui, &tr!(l10n, "layout-big-meter"));
        }
        if layout != before {
            self.settings.layouts.all_mut()[columns - 1] = layout;
        }
    }
}

/// How much taller than a row the graph and the recording are drawn in a
/// card: they take their column's spare height in the window too.
const GRAPH_ROWS: f32 = 2.5;
const RECORDING_ROWS: f32 = 1.5;

/// Where the width of the widest row drawn in a card is kept, for
/// [`card_widths`] to know what a card must hold.
fn card_row_id() -> egui::Id {
    egui::Id::unique("layout_card_row")
}

/// The width the cards have: the settings' own, less the scroll bar that
/// floats over their right edge when they scroll.
fn cards_room(ui: &Ui) -> f32 {
    let bar = &ui.spacing().scroll;
    ui.available_width() - bar.bar_width - bar.bar_inner_margin
}

/// What a card's frame takes of its width: its margins and its outline.
fn card_edges(ui: &Ui) -> f32 {
    egui::Frame::group(ui.style()).total_margin().sum().x
}

/// The widths of `layout`'s columns drawn side by side as cards in the
/// room `ui` has, in the proportions a window `window` points wide gives
/// them; `None` for one column, or where a card would be too narrow for a
/// row.
fn card_widths(ui: &Ui, l10n: &Localizer, layout: &Layout, window: f32) -> Option<Vec<f32>> {
    let columns = layout.columns();
    if columns < 2 {
        return None;
    }
    let spacing = ui.spacing();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let name = Panel::ALL
        .into_iter()
        .map(|panel| {
            let name = panel_name(l10n, panel).into_owned();
            ui.painter()
                .layout_no_wrap(name, font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let arrow =
        Sizing::of(ui.ctx()).glyph().x.max(GRIP_WIDTH) + spacing.item_spacing.x + 2.0 * ROW_PAD;
    let least =
        arrow + spacing.icon_width + spacing.icon_spacing + name + 2.0 * spacing.button_padding.x;
    // An estimate until a row has been drawn in a card; from then on,
    // what the widest one took.
    let drawn: f32 = ui.data(|d| d.get_temp(card_row_id())).unwrap_or_default();
    let least = least.max(drawn) + card_edges(ui);
    let gaps = spacing.item_spacing.x * (columns - 1) as f32;
    let spare = cards_room(ui) - gaps - least * columns as f32;
    if spare < 0.0 {
        return None;
    }
    // The column that takes the window's spare width: the graph's, or
    // the recording's where the graph is hidden, as in the window.
    let column_of = |panel| {
        layout
            .panels
            .iter()
            .find(|p| p.panel == panel && p.shown)
            .map(|p| p.column)
    };
    let flexible = column_of(Panel::Graph).or_else(|| column_of(Panel::Recording));
    let kept = |c: usize| layout.column_widths.get(c).copied().unwrap_or_default();
    let sides: f32 = (0..columns)
        .filter(|c| Some(*c) != flexible)
        .map(kept)
        .sum();
    let share = |c: usize| {
        if Some(c) == flexible {
            (window - sides).max(kept(c))
        } else {
            kept(c)
        }
    };
    let total: f32 = (0..columns).map(share).sum();
    Some(
        (0..columns)
            .map(|c| (least + spare * share(c) / total).floor())
            .collect(),
    )
}

/// How far the settings scroll in a frame while a row is dragged at their
/// edge.
const DRAG_SCROLL: f32 = 8.0;

/// What the cards of a layout drew, for a row dragged over them to find
/// its place.
#[derive(Default)]
struct Cards {
    /// Whether the columns are side by side, each in the place it has in
    /// the window, or one under another in settings too narrow for that.
    side_by_side: bool,
    /// Each column's card.
    rects: Vec<egui::Rect>,
    /// Each row: its column, its panel and where it is.
    rows: Vec<(usize, Panel, egui::Rect)>,
    /// The panel being dragged by its grip, and whether it was let go
    /// this frame.
    dragged: Option<(Panel, bool)>,
    /// The panel this frame moved, if any.
    moved: Option<Panel>,
    /// The width the widest row drawn this frame needs.
    widest: f32,
}

impl Cards {
    /// The row being dragged: a line where it would land, its name by the
    /// pointer, and its move once it is let go. A drop outside the cards
    /// moves nothing. The panel, where the drop moved it.
    fn show_drag(&self, ui: &Ui, l10n: &Localizer, layout: &mut Layout) -> Option<Panel> {
        let (panel, dropped) = self.dragged?;
        let pos = ui.ctx().pointer_interact_pos()?;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // Near the top or the foot of what the settings show of the cards,
        // they scroll: a list longer than the screen is reached to its end.
        let clip = ui.clip_rect();
        let edge = ui.spacing().interact_size.y;
        if !dropped {
            if pos.y > clip.bottom() - edge {
                ui.scroll_with_delta(egui::vec2(0.0, -DRAG_SCROLL));
            } else if pos.y < clip.top() + edge {
                ui.scroll_with_delta(egui::vec2(0.0, DRAG_SCROLL));
            }
            ui.ctx().request_repaint();
        }
        // The card under the pointer, or between two, the nearer.
        let all = self
            .rects
            .iter()
            .fold(egui::Rect::NOTHING, |all, card| all.union(*card));
        if !all.expand(edge).contains(pos) {
            return None;
        }
        let column = (0..self.rects.len()).min_by(|a, b| {
            let far = |c: &usize| self.rects[*c].distance_sq_to_pos(pos);
            far(a).total_cmp(&far(b))
        })?;
        let card = self.rects[column];
        let others: Vec<egui::Rect> = self
            .rows
            .iter()
            .filter(|(c, p, _)| *c == column && *p != panel)
            .map(|(_, _, rect)| *rect)
            .collect();
        let index = others.iter().filter(|r| r.center().y < pos.y).count();
        let stroke = ui.visuals().selection.stroke;
        let gap = ui.spacing().item_spacing.y / 2.0;
        let line = match (others.get(index), others.last()) {
            (Some(next), _) => Some(next.top() - gap),
            (None, Some(last)) => Some(last.bottom() + gap),
            (None, None) => None,
        };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("layout_drag"),
        ));
        // The mark stays inside the settings: a card scrolled half out
        // of them would put it over the top bar.
        let inside = painter.with_clip_rect(ui.clip_rect());
        match line {
            Some(y) => {
                inside.hline(card.shrink(4.0).x_range(), y, stroke);
            }
            // An empty column: the whole card is where it lands.
            None => {
                inside.rect_stroke(card, 2.0, stroke, egui::StrokeKind::Inside);
            }
        }
        painter.text(
            // Left of the pointer: the grip is at the row's right end.
            pos - egui::vec2(16.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            panel_name(l10n, panel),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().strong_text_color(),
        );
        if dropped
            && let Some(to) = layout.placed_at(panel, column, index)
            && to != layout.panels
        {
            layout.panels = to;
            return Some(panel);
        }
        None
    }
}

/// The reading's size in `layout`, between its name and its grip: the
/// steps side by side where the row has the room, a dropdown of them where
/// it has not. A size that is no step, written into the settings file by
/// hand, lights none and is what the dropdown shows.
///
/// Drawn from the right, after the grip. Returns the width the row has
/// to keep for it: the dropdown's.
fn reading_size_choice(ui: &mut Ui, l10n: &Localizer, layout: &mut Layout) -> f32 {
    use crate::listbox::{listbox_dropdown, navigate_choice_entries};
    use crate::settings::layouts::READING_STEPS;
    let text = |pct: u32| format!("{pct}%");
    let hover = tr!(l10n, "layout-reading-size.hover");
    let spoken = |pct: u32| tr!(l10n, "layout-reading-size.a11y", pct = pct).into_owned();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width = |ui: &Ui, pct: u32| {
        ui.fonts_mut(|f| f.layout_no_wrap(text(pct), font.clone(), egui::Color32::WHITE))
            .size()
            .x
            + 2.0 * ui.spacing().button_padding.x
    };
    let gap = ui.spacing().item_spacing.x;
    let steps: f32 = READING_STEPS.iter().map(|pct| width(ui, *pct) + gap).sum();
    let widest = READING_STEPS.iter().map(|pct| width(ui, *pct));
    let dropdown = widest.fold(0.0, f32::max) + ui.spacing().icon_width + gap;
    let now = layout.reading_zoom_pct;
    let mut picked = None;
    if steps <= ui.available_width() {
        let size = egui::vec2(steps - gap, ui.spacing().interact_size.y);
        let left_to_right = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, left_to_right, |ui| {
            for pct in READING_STEPS {
                let chip = ui
                    .selectable_label(pct == now, text(pct))
                    .on_hover_text(&*hover)
                    .a11y_label(&spoken(pct));
                if chip.clicked() {
                    picked = Some(pct);
                }
            }
        });
    } else {
        let shown = text(now);
        let combo = |combo| egui::ComboBox::selected_text(combo, shown).width(dropdown);
        let (response, pick) = listbox_dropdown(
            ui,
            "reading_size",
            || 0,
            combo,
            |ui, was_open| {
                let mut picked = None;
                let mut entries = Vec::new();
                for pct in READING_STEPS {
                    let live = pct == now;
                    let entry = ui
                        .selectable_label(live, text(pct))
                        .a11y_label(&spoken(pct));
                    // Focus lands on the live entry as the list opens, or on
                    // the first where the size is no step.
                    if !was_open
                        && (live || (pct == READING_STEPS[0] && !READING_STEPS.contains(&now)))
                    {
                        entry.request_focus();
                    }
                    if entry.clicked() {
                        picked = Some(pct);
                    }
                    entries.push(entry);
                }
                navigate_choice_entries(ui.ctx(), &entries);
                picked
            },
        );
        response.on_hover_text(&*hover).a11y_label(&spoken(now));
        picked = pick;
    }
    if let Some(pct) = picked {
        layout.reading_zoom_pct = pct;
    }
    dropdown
}

/// `panel`'s place in `layout`: its column, its row there and how many
/// rows the column has, all from 1.
fn place_of(layout: &Layout, panel: Panel) -> (u32, u32, u32) {
    let at = layout.panels.iter().find(|p| p.panel == panel);
    let column = at.map_or(0, |p| p.column);
    let rows: Vec<Panel> = layout.column(column).map(|p| p.panel).collect();
    let row = rows.iter().position(|p| *p == panel).unwrap_or_default();
    (column as u32 + 1, row as u32 + 1, rows.len() as u32)
}

/// Tell a screen reader where `moved` went: a move by the arrow keys
/// leaves the focus on the grip, with nothing new to read. A live region
/// over the cards, as the reading has, that keeps the last move as its
/// text and is said when the text changes.
fn say_move(
    ui: &Ui,
    l10n: &Localizer,
    layout: &Layout,
    moved: Option<Panel>,
    cards: &[egui::Rect],
) {
    let id = egui::Id::unique("layout_moved");
    if let Some(panel) = moved {
        let (column, row, rows) = place_of(layout, panel);
        let said = tr!(
            l10n,
            "layout-moved",
            panel = &*panel_name(l10n, panel),
            column = column,
            row = row,
            rows = rows
        )
        .into_owned();
        ui.data_mut(|d| d.insert_temp(id, said));
    }
    let Some(said) = ui.data(|d| d.get_temp::<String>(id)) else {
        return;
    };
    let rect = cards
        .iter()
        .fold(egui::Rect::NOTHING, |all, card| all.union(*card));
    ui.interact(rect, id, egui::Sense::hover());
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_value(&*said);
        node.set_live(egui::accesskit::Live::Polite);
    });
}

/// The rows of `column`, under its number where the layout has more than
/// one, noted in `cards`.
fn column_rows(
    ui: &mut Ui,
    l10n: &Localizer,
    layout: &mut Layout,
    before: &Layout,
    column: usize,
    cards: &mut Cards,
) {
    let columns = before.columns();
    if columns > 1 {
        note(ui, &tr!(l10n, "layout-column", number = column as u32 + 1));
    }
    let placed: Vec<Panel> = before.column(column).map(|p| p.panel).collect();
    if placed.is_empty() {
        note(ui, &tr!(l10n, "layout-column-empty"));
    }
    let row_height = ui.spacing().interact_size.y;
    for panel in placed {
        // A scope with an id of its own, so the arrows keep their ids,
        // and the keyboard its place on them, as the row moves: `push_id`
        // would still count the rows above.
        let row = egui::UiBuilder::new().scope_id(egui::Id::unique(("layout_row", columns, panel)));
        ui.scope_builder(row, |ui| {
            let fill = ui.painter().add(egui::Shape::Noop);
            let drawn = ui.horizontal(|ui| {
                if cards.side_by_side {
                    ui.set_min_height(
                        row_height
                            * match panel {
                                Panel::Graph => GRAPH_ROWS,
                                Panel::Recording => RECORDING_ROWS,
                                _ => 1.0,
                            },
                    );
                }
                // Clear of the row's own edge.
                ui.add_space(ROW_PAD);
                let places = |layout: &Layout| -> Vec<(Panel, usize)> {
                    layout.panels.iter().map(|p| (p.panel, p.column)).collect()
                };
                let was = places(layout);
                let row = panel_row(ui, l10n, layout, panel, cards.side_by_side);
                if places(layout) != was {
                    cards.moved = Some(panel);
                }
                row
            });
            let (dragged, width) = drawn.inner;
            cards.widest = cards.widest.max(width);
            let mut rect = drawn.response.rect;
            rect.max.x = ui.max_rect().right();
            cards.rows.push((column, panel, rect));
            if let Some(dropped) = dragged {
                cards.dragged = Some((panel, dropped));
            }
            ui.painter().set(
                fill,
                egui::Shape::rect_filled(rect, 2.0, ui.visuals().faint_bg_color),
            );
        });
    }
}

/// The grip's width at the Compact density, where a glyph button has no
/// least size of its own; a finger's under Touch.
const GRIP_WIDTH: f32 = 16.0;

/// The room a row keeps at each end, and between its name and its grip.
const ROW_PAD: f32 = 4.0;

/// The handle a row in a card is moved by: dragged to its place with the
/// pointer or a finger, or moved a step by the arrow keys while it has the
/// focus. Six dots, as on a list that reorders.
///
/// `label` is what a screen reader says of it: the panel it moves and
/// where that is, the place being in the name because a button's value
/// goes unread.
fn grip(ui: &mut Ui, l10n: &Localizer, label: &str) -> egui::Response {
    // As tall as the row's other widgets, so the dots sit on their line.
    let height = ui.spacing().interact_size.y;
    let size = egui::vec2(Sizing::of(ui.ctx()).glyph().x.max(GRIP_WIDTH), height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let response = response
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(tr!(l10n, "layout-move.hover"))
        .a11y_label(label)
        .a11y_role(egui::accesskit::Role::Button);
    let lit = response.hovered() || response.dragged() || response.has_focus();
    let color = if lit {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    for x in [-2.5, 2.5] {
        for y in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(rect.center() + egui::vec2(x, y), 1.25, color);
        }
    }
    if response.has_focus() {
        let stroke = ui.visuals().selection.stroke;
        ui.painter()
            .rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
    }
    response
}

/// `panel`'s row: the grip that moves it, and the tick that shows it. The
/// reading has no tick: it can move, and is always shown.
///
/// The grip is dragged anywhere in the cards, or with the focus takes the
/// arrow keys. With the columns side by side (`side_by_side`), up and down
/// stay in the column and left and right go to the foot of the
/// neighbouring one; one under another, up and down also leave a column
/// by its end for the next. Whether the grip is being dragged, and then
/// whether it was let go this frame; and the width the row needs.
fn panel_row(
    ui: &mut Ui,
    l10n: &Localizer,
    layout: &mut Layout,
    panel: Panel,
    side_by_side: bool,
) -> (Option<bool>, f32) {
    let name = panel_name(l10n, panel);
    if panel == Panel::Reading {
        // Always shown, so nothing to tick: its name at full strength,
        // in line with the names beside the ticks.
        let spacing = ui.spacing();
        ui.add_space(spacing.icon_width + spacing.icon_spacing);
        ui.label(&*name).on_hover_text(panel_hover(l10n, panel));
    } else {
        let mut shown = layout.shows(panel);
        let tick = ui
            .checkbox(&mut shown, &*name)
            .on_hover_text(panel_hover(l10n, panel));
        if tick.changed() {
            layout.set_shown(panel, shown);
        }
    }
    let named = ui.min_rect().right() - ui.max_rect().left();
    let mut choice_width = 0.0;
    // The grip at the row's far end: a finger on it leaves the name in
    // view.
    let grip = ui
        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(ROW_PAD);
            let (column, row, rows) = place_of(layout, panel);
            let label = tr!(
                l10n,
                "layout-move.a11y",
                panel = &*name,
                column = column,
                row = row,
                rows = rows
            );
            let grip = grip(ui, l10n, &label);
            if panel == Panel::Reading {
                choice_width = reading_size_choice(ui, l10n, layout) + ROW_PAD;
            }
            grip
        })
        .inner;
    let needs = named + choice_width + grip.rect.width() + 3.0 * ROW_PAD;
    let mut dragged = None;
    if grip.dragged() || grip.drag_stopped() {
        dragged = Some(grip.drag_stopped());
        // Esc puts the row back where it was.
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ui.ctx().stop_dragging();
            dragged = None;
        }
    }
    if grip.has_focus() {
        // The arrows move the panel, not the focus.
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        let [left, right, up, down] = crate::a11y::consume_arrows(ui.ctx());
        let column = |panels: &[crate::settings::layouts::Placed]| {
            panels.iter().find(|p| p.panel == panel).map(|p| p.column)
        };
        let step = [
            (left, Move::Left),
            (right, Move::Right),
            (up, Move::Up),
            (down, Move::Down),
        ]
        .into_iter()
        .find_map(|(pressed, step)| pressed.then_some(step));
        let within = side_by_side && matches!(step, Some(Move::Up | Move::Down));
        let to = step
            .and_then(|step| layout.moved(panel, step))
            .filter(|to| !within || column(to) == column(&layout.panels));
        if let Some(to) = to {
            layout.panels = to;
        }
    }
    (dragged, needs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_glyphs_draw() {
        crate::app::test_support::assert_glyphs_drawn(egui::TextStyle::Button, &[IN_USE]);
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
