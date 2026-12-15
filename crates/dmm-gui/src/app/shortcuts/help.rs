//! The keyboard and mouse help modal: the grids it renders from
//! [`crate::app::shortcuts::help_rows`] and the graph's own tables, the scrolling
//! that keeps it usable in a short window, and the focus bookkeeping that
//! returns the caret to the button that opened it.

use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Key, RichText};
use std::borrow::Cow;

use crate::a11y::ResponseA11yExt;
use crate::app::shortcuts::editor::Editor;
use crate::app::shortcuts::editor::Target;
use crate::app::shortcuts::global_keys;
use crate::app::shortcuts::{self, GraphKeys};
use crate::app::toast::Toast;
use crate::app::{App, HelpScroll};

/// How many lines an arrow key moves the help.
const SCROLL_LINES: f32 = 3.0;

/// Gap left between the modal and the window edge, on each axis.
pub(in crate::app) const SCREEN_MARGIN: f32 = 16.0;

/// Width of one column of tables; a narrow window gets less.
const COLUMN_WIDTH: f32 = 520.0;

/// Space between two columns, on top of the item spacing.
pub(in crate::app) const COLUMN_GAP: f32 = 24.0;

/// Space between two tables in a column, on top of the item spacing.
const SECTION_GAP: f32 = 8.0;

/// The keys that scroll the open help, in the order
/// `handle_shortcut_help_keys` reads them.
const SCROLL_KEYS: [Key; 6] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::PageUp,
    Key::PageDown,
    Key::Home,
    Key::End,
];

/// The prompt that asks before every shortcut goes back to its default,
/// shown over the help or the editor.
#[derive(Default)]
pub(in crate::app) struct ResetPrompt {
    open: bool,
    /// Set as it opens, so that its first frame gives the keyboard to the
    /// answer that changes nothing (one-shot trigger).
    focus_pending: bool,
}

/// How many sections the help has — General, the graph's navigation keys,
/// its overlay keys, Graph (mouse and touch) with the note — and the editor
/// its groups, and the most columns either takes.
pub(in crate::app) const SECTIONS: usize = 4;
pub(in crate::app) const MOST_COLUMNS: usize = 3;

/// Each section as tall as it was drawn.
pub(in crate::app) type Heights = [f32; SECTIONS];

/// The sections split into `columns` columns of whole sections, in order,
/// each column the `start..end` of its sections: of every such split, the
/// one whose tallest column is shortest, so that a short section stands
/// under a neighbour with room for it and not over one that then scrolls.
/// Of equals, the one whose next tallest column is shortest, and so on.
pub(in crate::app) fn column_sections(
    heights: Heights,
    columns: usize,
    gap_y: f32,
) -> Vec<(usize, usize)> {
    let splits: Vec<Vec<(usize, usize)>> = match columns {
        1 => vec![vec![(0, SECTIONS)]],
        2 => (1..SECTIONS).map(|a| vec![(0, a), (a, SECTIONS)]).collect(),
        _ => (1..SECTIONS)
            .flat_map(|a| (a + 1..SECTIONS).map(move |b| vec![(0, a), (a, b), (b, SECTIONS)]))
            .collect(),
    };
    // Each split's columns, tallest first: the least of them, compared
    // column by column.
    let tallest_first = |split: &[(usize, usize)]| {
        let mut columns: Vec<f32> = split
            .iter()
            .map(|&column| column_height(heights, column, gap_y))
            .collect();
        columns.sort_by(|a, b| b.total_cmp(a));
        columns
    };
    splits
        .into_iter()
        .min_by(|a, b| {
            let (a, b) = (tallest_first(a), tallest_first(b));
            a.iter()
                .zip(&b)
                .map(|(a, b)| a.total_cmp(b))
                .find(|order| order.is_ne())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or_default()
}

/// How tall the column of sections `start..end` is, `gap_y` apart.
fn column_height(heights: Heights, (start, end): (usize, usize), gap_y: f32) -> f32 {
    heights[start..end].iter().sum::<f32>() + gap_y * (end - start - 1) as f32
}

/// What last frame measured of the help. The modal's width has to be set
/// before anything is placed in it, so the column count is chosen from these.
pub(in crate::app) struct HelpLayout {
    /// Each section as tall as it was drawn. Zero until measured.
    section_heights: Heights,
    /// The title row and its separator, the spacing below included.
    title_height: f32,
    /// How many columns last frame was drawn in, and which sections each
    /// held ([`column_sections`]).
    columns: usize,
    split: Vec<(usize, usize)>,
    /// Whether the tables were taller than their scroller last frame: the
    /// line that says which keys scroll is then shown under it.
    scrolls: bool,
    /// How tall that line was drawn, the spacing above it included.
    footer_height: f32,
}

impl Default for HelpLayout {
    fn default() -> Self {
        Self {
            section_heights: [0.0; SECTIONS],
            title_height: 0.0,
            columns: 1,
            split: Vec::new(),
            scrolls: false,
            footer_height: 0.0,
        }
    }
}

/// How many columns the help takes: the fewest whose tallest column fits
/// `room`, or as many as its width holds when none does. `gap` is the space
/// between columns (x) and between sections in a column (y).
fn help_columns(heights: Heights, room: egui::Vec2, gap: egui::Vec2) -> usize {
    columns_for(heights, COLUMN_WIDTH, room, gap)
}

/// [`help_columns`] for sections of any kind in columns `column_width`
/// wide, split as [`column_sections`] says: the shortcut editor's groups
/// are laid out by it too.
pub(in crate::app) fn columns_for(
    heights: Heights,
    column_width: f32,
    room: egui::Vec2,
    gap: egui::Vec2,
) -> usize {
    if heights.iter().any(|h| *h <= 0.0) {
        return 1;
    }
    let fit = ((room.x + gap.x) / (column_width + gap.x)).floor() as usize;
    let most = fit.clamp(1, MOST_COLUMNS);
    (1..=most)
        .find(|&columns| tallest_column(heights, columns, gap.y) <= room.y)
        .unwrap_or(most)
}

/// The height of the tallest column when the sections are split into
/// `columns`, `gap_y` apart within a column.
pub(in crate::app) fn tallest_column(heights: Heights, columns: usize, gap_y: f32) -> f32 {
    column_sections(heights, columns, gap_y)
        .into_iter()
        .map(|column| column_height(heights, column, gap_y))
        .fold(0.0, f32::max)
}

/// A key cell's text: the keys in the monospace face, and the words that
/// stand for "no key" (`no_key`) in the body face and the weak colour, so
/// that they differ from a key's name by form as well as by colour.
fn key_cell(ui: &egui::Ui, keys: &str, no_key: &str, inert: bool) -> egui::text::LayoutJob {
    let weak = ui.visuals().weak_text_color();
    let format = |style: egui::TextStyle, color| egui::TextFormat {
        font_id: style.resolve(ui.style()),
        color,
        ..Default::default()
    };
    let key_color = if inert {
        weak
    } else {
        ui.visuals().text_color()
    };
    let mut job = egui::text::LayoutJob::default();
    let mut parts = keys.split(no_key);
    if let Some(first) = parts.next() {
        job.append(first, 0.0, format(egui::TextStyle::Monospace, key_color));
    }
    for part in parts {
        job.append(no_key, 0.0, format(egui::TextStyle::Body, weak));
        job.append(part, 0.0, format(egui::TextStyle::Monospace, key_color));
    }
    job
}

/// One heading and its table. `num_columns` is what makes the wrapped
/// action column work: without it egui hands the last cell the previous
/// frame's column width — the 120 pt minimum — and a wrapping label never
/// grows past what it is given, so every row wrapped into a narrow ribbon.
fn help_section<K: Into<String>, A: Into<String>>(
    ui: &mut egui::Ui,
    l10n: &Localizer,
    id: &str,
    title: &str,
    rows: impl IntoIterator<Item = (K, A, bool)>,
) {
    help_sections(ui, l10n, id, title, rows, None);
}

/// A second table's rows, with their heading.
type MoreRows<'a> = (&'a str, &'a [(String, Cow<'static, str>, bool)]);

/// [`help_section`], with `more` under it in the same grid, so the two
/// tables' columns line up.
fn help_sections<K: Into<String>, A: Into<String>>(
    ui: &mut egui::Ui,
    l10n: &Localizer,
    id: &str,
    title: &str,
    rows: impl IntoIterator<Item = (K, A, bool)>,
    more: Option<MoreRows<'_>>,
) {
    let no_key = tr!(l10n, "shortcuts-no-key");
    let row = |ui: &mut egui::Ui, key: String, action: String, inert: bool| {
        let mut action = RichText::new(action);
        // Greyed like the setting it mirrors; the text still says
        // why, so colour is only the cue.
        if inert {
            action = action.color(ui.visuals().weak_text_color());
        }
        ui.label(key_cell(ui, &key, &no_key, inert));
        // Wrapped, not extended: the Wayland note on Ctrl+T is a
        // sentence, and a grid cell that wide would push the modal
        // past its max width.
        ui.add(egui::Label::new(action).wrap());
        ui.end_row();
    };
    egui::Grid::new(id)
        .num_columns(2)
        .min_col_width(120.0)
        .show(ui, |ui| {
            ui.label(RichText::new(title).strong());
            ui.end_row();
            for (key, action, inert) in rows {
                row(ui, key.into(), action.into(), inert);
            }
            let Some((title, rows)) = more else {
                return;
            };
            // The gap the tables of a column keep, less the grid's own.
            let gap = (ui.spacing().item_spacing.y - ui.spacing().interact_size.y).max(0.0);
            ui.allocate_exact_size(egui::vec2(0.0, gap), egui::Sense::hover());
            ui.end_row();
            // A heading names a model and runs long: laid over the row, it
            // takes no width, which would push every action column out.
            let height = ui.text_style_height(&egui::TextStyle::Body);
            let (cell, _) = ui.allocate_exact_size(egui::vec2(0.0, height), egui::Sense::hover());
            let over = egui::Rect::from_min_size(cell.min, egui::vec2(f32::INFINITY, height));
            ui.new_child(egui::UiBuilder::new().max_rect(over))
                .add(egui::Label::new(RichText::new(title).strong()).extend());
            ui.end_row();
            for (key, action, inert) in rows {
                row(ui, key.clone(), action.to_string(), *inert);
            }
        });
}

/// The modal's title row.
pub(in crate::app) struct TitleRow {
    pub(in crate::app) close: egui::Response,
    /// The buttons beside the close button, one for each the row was given.
    pub(in crate::app) actions: Vec<egui::Response>,
}

/// A button of the title row.
pub(in crate::app) struct TitleAction<'a> {
    pub(in crate::app) caption: &'a str,
    /// The caption where the row has no room for the title beside the
    /// whole one.
    pub(in crate::app) short: Option<&'a str>,
    pub(in crate::app) hover: &'a str,
}

/// The button that asks whether every action gets its default keys back:
/// the same in the help's title row and in the editor's.
pub(in crate::app) fn reset_action<'a>(
    caption: &'a str,
    short: &'a str,
    hover: &'a str,
) -> TitleAction<'a> {
    TitleAction {
        caption,
        short: Some(short),
        hover,
    }
}

/// The title with the close button at the far end and, before it, the
/// `actions`: the first is next to the close button. Tab walks them as
/// they read, left to right, and reaches the close button last.
pub(in crate::app) fn title_row(
    ui: &mut egui::Ui,
    l10n: &Localizer,
    title: &str,
    actions: &[TitleAction<'_>],
) -> TitleRow {
    let width_of = |ui: &egui::Ui, text: &str, style: egui::TextStyle| {
        egui::WidgetText::from(text)
            .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, style)
            .size()
            .x
    };
    let spacing = ui.spacing().item_spacing.x;
    let padding = 2.0 * ui.spacing().button_padding.x;
    let glyph = crate::app::Sizing::of(ui.ctx()).glyph().x;
    let close_width =
        (width_of(ui, "\u{00D7}", egui::TextStyle::Button) + padding).max(glyph) + spacing;
    let buttons_width = |ui: &egui::Ui, short: bool| -> f32 {
        actions
            .iter()
            .map(|action| {
                let caption = action.short.filter(|_| short).unwrap_or(action.caption);
                width_of(ui, caption, egui::TextStyle::Button) + padding + spacing
            })
            .sum()
    };
    // By the room measured, on any platform: the short captions where the
    // whole ones would cut the title.
    let whole_title = width_of(ui, title, egui::TextStyle::Heading);
    let short = whole_title + close_width + buttons_width(ui, false) > ui.available_width();
    let action_width = buttons_width(ui, short);
    // What the buttons leave: a title too long for it is cut short with an
    // ellipsis, and its hover reads it whole. A second line for it would
    // come out of the tables' height, which a short window has none to
    // spare of.
    let title_width = whole_title
        .min(ui.available_width() - close_width - action_width)
        .max(0.0);
    ui.horizontal(|ui| {
        let height = ui.text_style_height(&egui::TextStyle::Heading);
        ui.allocate_ui_with_layout(
            egui::vec2(title_width, height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| ui.add(egui::Label::new(RichText::new(title).heading()).truncate()),
        );
        // The buttons sit at the far end, but are made left to right: Tab
        // takes widgets in the order they are made, and a row made from
        // the close button back walked it right to left.
        let buttons = egui::vec2(action_width + close_width - spacing, height);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.allocate_ui_with_layout(
                buttons,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let mut actions: Vec<_> = actions
                        .iter()
                        .rev()
                        .map(|action| match action.short.filter(|_| short) {
                            // Named in full for a screen reader all the same.
                            Some(caption) => ui
                                .button(caption)
                                .on_hover_text(action.hover)
                                .a11y_label(action.caption),
                            None => ui.button(action.caption).on_hover_text(action.hover),
                        })
                        .collect();
                    actions.reverse();
                    // U+00D7: none of egui's bundled fonts has U+2715
                    // (MULTIPLICATION X), which drew a missing-glyph box.
                    let close = ui
                        .add(
                            egui::Button::new("\u{00D7}")
                                .min_size(crate::app::Sizing::of(ui.ctx()).glyph()),
                        )
                        .a11y_label(&tr!(l10n, "shortcuts-close.a11y"));
                    TitleRow { close, actions }
                },
            )
            .inner
        })
        .inner
    })
    .inner
}

/// Spend a pending keyboard scroll on the scroller `ui` is the content of.
/// `ScrollArea` handles the wheel but no keys, so the keys arrive as a
/// pending delta. A negative y moves the content up, i.e. scrolls down.
pub(in crate::app) fn scroll_by(ui: &egui::Ui, scroll: HelpScroll) {
    let line = ui.text_style_height(&egui::TextStyle::Body);
    let delta = match scroll {
        HelpScroll::None => None,
        HelpScroll::Lines(dir) => Some(-dir * SCROLL_LINES * line),
        // A line of overlap, so a page turn keeps a
        // landmark on screen.
        HelpScroll::Page(dir) => Some(-dir * (ui.clip_rect().height() - line)),
        // Past either end; `ScrollArea` clamps the offset.
        HelpScroll::Top => Some(1e4),
        HelpScroll::Bottom => Some(-1e4),
    };
    if let Some(dy) = delta {
        ui.scroll_with_delta(egui::vec2(0.0, dy));
    }
}

fn graph_keys(ui: &mut egui::Ui, keymap: &shortcuts::Keymap, l10n: &Localizer, keys: GraphKeys) {
    let (id, title) = match keys {
        GraphKeys::Navigation => (
            "shortcuts_graph_navigation",
            tr!(l10n, "shortcuts-graph-navigation"),
        ),
        GraphKeys::Overlays => (
            "shortcuts_graph_overlays",
            tr!(l10n, "shortcuts-graph-overlays"),
        ),
    };
    // From the binding table, as the General rows are.
    help_section(
        ui,
        l10n,
        id,
        &title,
        shortcuts::graph_help_rows_of(keymap, ui.ctx(), l10n, keys),
    );
}

/// The mouse table and the closing notes, which stay last in every layout.
/// `keyless` is how many actions have no key, while the editor is there to
/// give them one. Returns whether the notes' link to the editor was clicked.
fn graph_mouse(ui: &mut egui::Ui, l10n: &Localizer, global_keys: bool, keyless: usize) -> bool {
    // Each gesture travels with what it does, as one message. The modifiers
    // are the ones the graph reads: egui zooms on the command modifier, which
    // is Cmd on a Mac.
    // Two gestures that do the same share a row, the second on a line of
    // its own: the column is never wrapped, and one line naming both would
    // widen it past a narrow window.
    let with_touch = |mouse: Cow<'_, str>, touch: Cow<'_, str>| format!("{mouse}\n{touch}").into();
    let ctrl = shortcuts::modifier_text(ui.ctx(), l10n, egui::Modifiers::COMMAND);
    let shift = shortcuts::modifier_text(ui.ctx(), l10n, egui::Modifiers::SHIFT);
    let rows = [
        (
            with_touch(
                tr!(l10n, "shortcuts-mouse-drag.gesture"),
                tr!(l10n, "shortcuts-mouse-drag.swipe"),
            ),
            tr!(l10n, "shortcuts-mouse-drag"),
        ),
        (
            tr!(
                l10n,
                "shortcuts-mouse-box-zoom.gesture",
                shift = shift.as_str()
            ),
            tr!(l10n, "shortcuts-mouse-box-zoom"),
        ),
        (
            with_touch(
                tr!(l10n, "shortcuts-mouse-zoom.gesture", ctrl = ctrl.as_str()),
                tr!(l10n, "shortcuts-mouse-zoom.touch"),
            ),
            tr!(l10n, "shortcuts-mouse-zoom"),
        ),
        (
            tr!(l10n, "shortcuts-mouse-scroll.gesture"),
            tr!(l10n, "shortcuts-mouse-scroll"),
        ),
        (
            with_touch(
                tr!(l10n, "shortcuts-mouse-reset.gesture"),
                tr!(l10n, "shortcuts-mouse-reset.touch"),
            ),
            tr!(l10n, "shortcuts-mouse-reset"),
        ),
        (
            with_touch(
                tr!(l10n, "shortcuts-mouse-cursor.gesture"),
                tr!(l10n, "shortcuts-mouse-cursor.touch"),
            ),
            tr!(l10n, "shortcuts-mouse-cursor"),
        ),
        (
            with_touch(
                tr!(l10n, "shortcuts-mouse-menu.gesture"),
                tr!(l10n, "shortcuts-mouse-menu.touch"),
            ),
            tr!(l10n, "shortcuts-mouse-menu"),
        ),
        (
            tr!(l10n, "shortcuts-touch-pin.gesture"),
            tr!(l10n, "shortcuts-touch-pin"),
        ),
        (
            tr!(l10n, "shortcuts-mouse-minimap.gesture"),
            tr!(l10n, "shortcuts-mouse-minimap"),
        ),
    ];
    help_section(
        ui,
        l10n,
        "gestures_graph",
        &tr!(l10n, "shortcuts-graph-mouse"),
        rows.into_iter()
            .map(|(gesture, action)| (gesture, action, false)),
    );
    ui.add_space(SECTION_GAP);
    ui.label(
        RichText::new(tr!(l10n, "shortcuts-note-focused"))
            .small()
            .color(ui.visuals().weak_text_color()),
    );
    // What the mark before a key says, while a table has one.
    if global_keys {
        ui.label(
            RichText::new(tr!(l10n, "shortcuts-note-global", mark = global_keys::MARK))
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    }
    // The actions the tables do not list, having no key: where they are is
    // otherwise learned only by opening the editor.
    if keyless == 0 {
        return false;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tr!(l10n, "shortcuts-note-keyless", count = keyless))
                .small()
                .color(ui.visuals().weak_text_color()),
        );
        ui.link(RichText::new(tr!(l10n, "shortcuts-customize")).small())
            .on_hover_text(tr!(l10n, "shortcuts-customize.hover"))
            .clicked()
    })
    .inner
}

/// Whether the help offers the editor. Not on Android: a key can only be
/// given by pressing it, and the app has no way yet to tell that a keyboard
/// is attached to the phone.
pub(in crate::app) fn can_customize() -> bool {
    !cfg!(target_os = "android")
}

impl App {
    /// Whether a press of `chord` scrolls the help right now, so that no
    /// binding on it may take the press. The help reads its keys with
    /// Shift or Alt held too (`consume_key` matches logically), so a chord
    /// with either is as much the help's as the bare key.
    pub(in crate::app) fn help_scrolls_with(&self, chord: shortcuts::Chord) -> bool {
        let m = chord.modifiers;
        self.shortcut_help.open
            && chord.key().is_some_and(|key| SCROLL_KEYS.contains(&key))
            && !(m.ctrl || m.command || m.mac_cmd)
    }

    /// Turn the scroll keys into a pending [`HelpScroll`] while the help is
    /// open.
    ///
    /// Called before the panels. The graph binds Home and End too, and
    /// would take them the moment a click on the modal frame surrenders
    /// focus: the binding walk leaves them here while the help is open
    /// ([`App::help_scrolls_with`]). And `Focus::begin_pass` has already
    /// turned an unmodified Up/Down into a focus move by the time we run, so
    /// the arrows have to cancel that too: the focus cache still holds the
    /// top-bar widgets under the modal, and the close button would lose the
    /// keyboard to one of them. The minimap cancels the same way.
    pub(in crate::app) fn handle_shortcut_help_keys(&mut self, ctx: &egui::Context) {
        // Under the reset prompt the help is out of reach, its scrolling
        // too: the arrows are the prompt's, to move between its answers.
        if !self.shortcut_help.open || self.reset_prompt_open() {
            return;
        }

        // Every key is consumed, not only the first that matches: one left
        // behind would still be there for a widget drawn later.
        let taken = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let [up, down, page_up, page_down, home, end] = SCROLL_KEYS.map(taken);

        // First match wins, so two keys arriving in one frame still scroll
        // somewhere sensible.
        let scroll = if down {
            Some(HelpScroll::Lines(1.0))
        } else if up {
            Some(HelpScroll::Lines(-1.0))
        } else if page_down {
            Some(HelpScroll::Page(1.0))
        } else if page_up {
            Some(HelpScroll::Page(-1.0))
        } else if home {
            Some(HelpScroll::Top)
        } else if end {
            Some(HelpScroll::Bottom)
        } else {
            None
        };
        if let Some(scroll) = scroll {
            self.shortcut_help.scroll = scroll;
        }
        if up || down {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
    }

    pub(in crate::app) fn show_shortcut_help(&mut self, ctx: &egui::Context) {
        if !self.shortcut_help.open {
            // However it was closed, it opens on the help again, and takes
            // its prompt with it.
            self.shortcut_help.editor = None;
            self.shortcut_help.reset_prompt = ResetPrompt::default();
            return;
        }
        if self.shortcut_help.editor.is_some() {
            self.show_shortcut_editor(ctx);
        } else {
            self.show_help_tables(ctx);
        }
        // After the modal it is asked over, so that egui stacks it on top.
        if self.shortcut_help.open {
            self.show_reset_prompt(ctx);
        }
    }

    /// Whether the reset prompt is up, over the help or the editor.
    pub(in crate::app) fn reset_prompt_open(&self) -> bool {
        self.shortcut_help.open && self.shortcut_help.reset_prompt.open
    }

    /// Ask before every shortcut goes back to its default: the reset
    /// button's click, in the help or in the editor.
    pub(in crate::app) fn ask_to_reset_shortcuts(&mut self) {
        self.shortcut_help.reset_prompt = ResetPrompt {
            open: true,
            focus_pending: true,
        };
    }

    /// Take the prompt down and give the keyboard back to the button that
    /// asked, in whichever body the modal shows; where the reset left that
    /// button nothing to offer, to the one beside it.
    pub(in crate::app) fn close_reset_prompt(&mut self) {
        self.shortcut_help.reset_prompt = ResetPrompt::default();
        match self.shortcut_help.editor.as_mut() {
            Some(editor) => editor.focus = Some(Target::ResetAll),
            None => self.shortcut_help.focus_reset = true,
        }
    }

    /// The prompt itself, built as the discard prompt is
    /// (`show_discard_confirmation`): a modal of its own with a heading, a
    /// sentence and two buttons, the one that changes nothing first and
    /// with the keyboard. Esc and a click outside answer with that one, and
    /// close nothing under it.
    fn show_reset_prompt(&mut self, ctx: &egui::Context) {
        if !self.shortcut_help.reset_prompt.open {
            return;
        }
        let focus_pending = std::mem::take(&mut self.shortcut_help.reset_prompt.focus_pending);
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let mut reset = false;
        let mut keep = false;
        let modal =
            egui::Modal::new(egui::Id::unique("confirm_reset_shortcuts_modal")).show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.heading(tr!(l10n, "shortcuts-reset-heading"));
                ui.add_space(4.0);
                ui.label(tr!(l10n, "shortcuts-reset-text"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let keep_btn = ui.button(tr!(l10n, "shortcuts-reset-keep"));
                    if focus_pending {
                        keep_btn.request_focus();
                    }
                    keep = keep_btn.clicked();
                    reset = ui.button(tr!(l10n, "shortcuts-reset-confirm")).clicked();
                });
            });
        if reset {
            shortcuts::reset_all(&mut self.settings.keybindings);
            self.sync_keymap(ctx);
            let done = if self.global_keys.take_left_with_desktop() {
                tr!(self.l10n, "shortcuts-reset-done-desktop")
            } else {
                tr!(self.l10n, "shortcuts-reset-done")
            };
            self.toasts.push(Toast::info(done));
            self.close_reset_prompt();
        } else if keep || modal.should_close() {
            self.close_reset_prompt();
        }
    }

    /// The modal with the tables for a body.
    fn show_help_tables(&mut self, ctx: &egui::Context) {
        let focus_pending = std::mem::take(&mut self.shortcut_help.focus_pending);
        // A fresh open starts at the top: egui keeps the scroll offset
        // between shows, so the help would otherwise reopen wherever it was
        // last read.
        if focus_pending {
            self.shortcut_help.scroll = HelpScroll::Top;
        }
        let mut focus_customize = std::mem::take(&mut self.shortcut_help.focus_customize);
        let focus_reset = std::mem::take(&mut self.shortcut_help.focus_reset);
        let can_customize = can_customize();
        // Offered where the editor is, while there is something to reset.
        let can_reset = can_customize && self.shortcuts_changed();
        let mut close_clicked = false;
        let mut customize_clicked = false;
        let keyless = if can_customize {
            self.keyless_actions()
        } else {
            0
        };
        let note_clicked = std::cell::Cell::new(false);
        let mut reset_clicked = false;
        // The reset button's place in the focus is Customize's while it is
        // gone: after the reset, which leaves nothing to reset.
        focus_customize |= focus_reset && !can_reset;
        // Both caps are measured against the screen rather than
        // `ui.available_*`: inside an `Area` the max rect is *last frame's*
        // area rect, which on the sizing pass is the default window. And the
        // height cap has to exist at all — egui clamps the modal's sizing
        // pass only, after which the area rect is the content's min size,
        // nudged on-screen and clipped, so in a window shorter than the help
        // the lower grids were painted away with no way to reach them.
        let screen = ctx.content_rect();
        let style = ctx.global_style();
        let margins = egui::Frame::popup(&style).total_margin().sum();
        let room = egui::vec2(
            screen.width() - margins.x - SCREEN_MARGIN,
            screen.height() - margins.y - SCREEN_MARGIN,
        );
        let spacing = style.spacing.item_spacing;
        let gap = spacing + egui::vec2(COLUMN_GAP, SECTION_GAP);
        // Chosen before the modal opens: the title row fills whatever width
        // it is given, so the width has to be right before anything is
        // placed, and the heights are last frame's.
        let layout = &mut self.shortcut_help.layout;
        let columns = help_columns(
            layout.section_heights,
            room - egui::vec2(0.0, layout.title_height),
            gap,
        );
        let split = column_sections(layout.section_heights, columns, gap.y);
        if columns != layout.columns || split != layout.split {
            layout.columns = columns;
            layout.split.clone_from(&split);
            // egui widens the modal from last frame's left edge, so the
            // switch would show off-centre and clipped until the next input
            // had the anchor re-centre it. It also hides the frame the tables
            // spend under new grid ids, each moved into another column, with
            // every action column at the 120 pt minimum and every row
            // wrapped into a ribbon.
            ctx.request_discard("shortcut help columns");
        }
        let column_width = COLUMN_WIDTH.min(room.x);
        let on_wayland = self.on_wayland;
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let keymap = &self.keymap;
        // Empty until the user gives a meter button a key: the help then
        // reads as it always has.
        let meter_rows = self.meter_help_rows(ctx);
        let meter_heading = self.meter_heading();
        let any_global = keymap.global_keys().next().is_some();
        let mut measured = None;
        // egui::Modal (vs. egui::Window) calls `set_modal_layer`, which makes
        // Tab navigation skip widgets in the layers below — i.e. it actually
        // traps keyboard focus inside the dialog. Window does not do this.
        let modal_response =
            egui::Modal::new(egui::Id::unique("shortcut_help_modal")).show(ctx, |ui| {
                ui.set_max_width(if columns > 1 {
                    let n = columns as f32;
                    n * COLUMN_WIDTH + (n - 1.0) * gap.x
                } else {
                    column_width
                });
                ui.set_max_height(room.y);
                let (customize, hover) = (
                    tr!(l10n, "shortcuts-customize"),
                    tr!(l10n, "shortcuts-customize.hover"),
                );
                let (reset, reset_short, reset_hover) = (
                    tr!(l10n, "shortcuts-reset"),
                    tr!(l10n, "shortcuts-reset.short"),
                    tr!(l10n, "shortcuts-reset.hover"),
                );
                let mut actions = Vec::new();
                if can_customize {
                    actions.push(TitleAction {
                        caption: &customize,
                        short: None,
                        hover: &hover,
                    });
                }
                if can_reset {
                    actions.push(reset_action(&reset, &reset_short, &reset_hover));
                }
                let title = title_row(ui, l10n, &tr!(l10n, "shortcuts-title"), &actions);
                // First focus stop: the close button, or the button the
                // editor was opened with on the way back from it.
                if focus_pending {
                    title.close.request_focus();
                }
                if title.close.clicked() {
                    close_clicked = true;
                }
                if let Some(customize) = title.actions.first() {
                    if focus_customize {
                        customize.request_focus();
                    }
                    customize_clicked = customize.clicked();
                }
                if let Some(reset) = title.actions.get(1) {
                    if focus_reset {
                        reset.request_focus();
                    }
                    reset_clicked = reset.clicked();
                }
                ui.separator();
                let title_height = ui.min_rect().height() + spacing.y;
                // The title row stays put; only the tables scroll. With room
                // for all of them the scroller shrinks to its content and the
                // modal looks exactly as it did before it had one.
                // Under them, while they scroll, the line that says which
                // keys do: at the end of the tables it showed only to a
                // reader who had already scrolled there.
                let scrolls = self.shortcut_help.layout.scrolls;
                let footer = if scrolls {
                    self.shortcut_help.layout.footer_height
                } else {
                    0.0
                };
                let scroller = egui::ScrollArea::vertical()
                    .id_salt("shortcut_help_scroll")
                    .max_height((ui.available_height() - footer).max(0.0))
                    .show(ui, |ui| {
                        // The modal keeps focus on the close button, so
                        // the keys that scroll arrive here.
                        scroll_by(ui, std::mem::take(&mut self.shortcut_help.scroll));

                        let section = |ui: &mut egui::Ui, index: usize| {
                            ui.vertical(|ui| match index {
                                // Rendered from the same table
                                // `handle_keyboard_shortcuts` dispatches, so
                                // the two cannot drift. The meter's buttons
                                // that have a key follow under the editor's
                                // heading for them: at the foot of General
                                // they were not found.
                                0 => help_sections(
                                    ui,
                                    l10n,
                                    "shortcuts_app",
                                    &tr!(l10n, "shortcuts-general"),
                                    shortcuts::help_rows(
                                        keymap,
                                        ctx,
                                        l10n,
                                        on_wayland,
                                        cfg!(target_os = "android"),
                                    ),
                                    Some((meter_heading.as_str(), meter_rows.as_slice()))
                                        .filter(|(_, rows)| !rows.is_empty()),
                                ),
                                1 => graph_keys(ui, keymap, l10n, GraphKeys::Navigation),
                                2 => graph_keys(ui, keymap, l10n, GraphKeys::Overlays),
                                _ => note_clicked.set(graph_mouse(ui, l10n, any_global, keyless)),
                            })
                            .response
                            .rect
                            .height()
                        };
                        // A grid's id comes from its parents', so a table
                        // moving into another column gets a new one; the
                        // discard on a column change hides that frame.
                        let mut heights = [0.0; SECTIONS];
                        ui.horizontal_top(|ui| {
                            for (i, &(start, end)) in split.iter().enumerate() {
                                if i > 0 {
                                    ui.add_space(COLUMN_GAP);
                                }
                                ui.allocate_ui_with_layout(
                                    egui::vec2(column_width, ui.available_height()),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        for (index, height) in
                                            heights.iter_mut().enumerate().take(end).skip(start)
                                        {
                                            if index > start {
                                                ui.add_space(SECTION_GAP);
                                            }
                                            *height = section(ui, index);
                                        }
                                    },
                                );
                            }
                        });
                        heights
                    });
                let heights = scroller.inner;
                let mut footer_height = 0.0;
                if scrolls {
                    let top = ui.min_rect().bottom();
                    ui.add(
                        egui::Label::new(
                            RichText::new(tr!(l10n, "shortcuts-note-scroll"))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        )
                        .wrap(),
                    );
                    // The spacing above the line with it.
                    footer_height = ui.min_rect().bottom() - top;
                }
                // The sizing pass lays out fresh grids, taller than they
                // settle; choosing from it would open in the wrong layout.
                if !ui.is_sizing_pass() {
                    // Against the room the tables would have without the
                    // line: tables that only overflow for want of the
                    // line's own height fit, and get neither.
                    let overflows =
                        scroller.content_size.y > scroller.inner_rect.height() + footer + 0.5;
                    measured = Some((heights, title_height, overflows, footer_height));
                }
            });
        if let Some((heights, title_height, overflows, footer_height)) = measured {
            let layout = &mut self.shortcut_help.layout;
            layout.section_heights = heights;
            layout.title_height = title_height;
            // A frame drawn before the line had its room is taller than the
            // window allows, and the modal keeps that height: discard it.
            let footer_changed =
                footer_height > 0.0 && (footer_height - layout.footer_height).abs() > 0.5;
            if overflows != layout.scrolls || footer_changed {
                ctx.request_discard("shortcut help footer");
            }
            layout.scrolls = overflows;
            if footer_height > 0.0 {
                layout.footer_height = footer_height;
            }
        }

        // Close on: (a) close button click, (b) Esc / backdrop click via
        // Modal::should_close, or (c) Ctrl+W (still consumed in
        // handle_keyboard_shortcuts so it works while focus is in the modal).
        if close_clicked || modal_response.should_close() {
            self.close_shortcut_help();
        } else if customize_clicked || note_clicked.get() {
            self.shortcut_help.editor = Some(Editor::opened());
            self.shortcut_help.scroll = HelpScroll::Top;
        } else if reset_clicked {
            self.ask_to_reset_shortcuts();
        }
    }

    /// How many of the actions the editor lists have no key.
    pub(super) fn keyless_actions(&self) -> usize {
        shortcuts::Shortcut::editable_general(cfg!(target_os = "android"))
            .chain(shortcuts::Shortcut::editable_graph())
            .chain(
                self.editor_meter_actions()
                    .into_iter()
                    .map(shortcuts::Shortcut::Meter),
            )
            .filter(|shortcut| self.keymap.of(*shortcut).next().is_none())
            .count()
    }

    /// Open the modal on the editor, from outside the help: Settings'
    /// **Shortcuts** row. Focus starts on **Done**, as from **Customize…**,
    /// and goes back to `opener` when the modal closes.
    pub(in crate::app) fn open_shortcut_editor(&mut self, opener: egui::Id) {
        self.shortcut_help.open = true;
        self.shortcut_help.editor = Some(Editor::opened());
        self.shortcut_help.opener = Some(opener);
        self.shortcut_help.scroll = HelpScroll::Top;
    }

    /// Close the modal, whichever body it shows.
    pub(in crate::app) fn close_shortcut_help(&mut self) {
        self.shortcut_help.open = false;
        self.shortcut_help.editor = None;
        // Defer focus restoration. On this frame `top_modal_layer` is
        // still set, and egui's `create_widget` will call
        // `surrender_focus` on every top-bar widget below the modal
        // layer on the *next* frame — including the `?` button — which
        // silently wipes any focus we set here. The deferred restore
        // fires once `top_modal_layer` has actually cleared, so the
        // target widget can keep the focus it's given.
        self.shortcut_help.restore_focus = self.shortcut_help.opener.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{a11y, headless_frame, key_tap, test_app};
    use eframe::egui::accesskit::{Node, NodeId};
    use eframe::egui::{Id, Pos2, Rect, vec2};

    /// Shorter than the help is tall — the window the scrolling is for.
    fn short_window() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0))
    }

    fn help_app() -> App {
        let mut app = test_app();
        app.shortcut_help.open = true;
        app
    }

    /// What one headless frame left behind: the AccessKit tree and the node
    /// holding the keyboard.
    struct TestFrame {
        nodes: Vec<(NodeId, Node)>,
        focus: Option<NodeId>,
    }

    /// One frame of the modal over a stand-in for the top bar, in `App::ui`'s
    /// order: the keys are handled before any widget is drawn.
    fn run_frame(
        ctx: &egui::Context,
        app: &mut App,
        screen: Rect,
        events: Vec<egui::Event>,
    ) -> TestFrame {
        let out = headless_frame(ctx, Some(screen), Some(next_second()), events, |ui| {
            let ctx = ui.ctx().clone();
            app.handle_shortcut_help_keys(&ctx);
            // A widget under the modal, low enough to be where an
            // unhandled ArrowDown would send the focus: egui searches its
            // focus cache, which keeps whatever registered interest
            // before the modal opened — the real top bar included.
            ui.add_space(screen.height() - 40.0);
            let _ = ui.add_sized(
                vec2(screen.width(), 20.0),
                egui::Button::new("under the modal"),
            );
            app.show_shortcut_help(&ctx);
        });
        let (nodes, focus) = a11y(&out);
        TestFrame { nodes, focus }
    }

    /// A clock that jumps a second per frame, so egui's scroll animation —
    /// a few hundred milliseconds — has always finished by the next one.
    fn next_second() -> f64 {
        static SECONDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        SECONDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64
    }

    /// Where a grid heading sits on screen, as AccessKit reports it. A label
    /// carries its text as the node's *value*, not its label.
    fn row_bounds(frame: &TestFrame, value: &str) -> egui::accesskit::Rect {
        frame
            .nodes
            .iter()
            .find(|(_, n)| n.value() == Some(value))
            .and_then(|(_, n)| n.bounds())
            .unwrap_or_else(|| {
                let values: Vec<_> = frame.nodes.iter().filter_map(|(_, n)| n.value()).collect();
                panic!("no {value:?} row in the help; values: {values:?}")
            })
    }

    fn row_top(frame: &TestFrame, value: &str) -> f64 {
        row_bounds(frame, value).y0
    }

    fn modal_rect(ctx: &egui::Context) -> Rect {
        egui::AreaState::load(ctx, Id::unique("shortcut_help_modal"))
            .expect("the modal registers an area")
            .rect()
    }

    /// egui clips an over-tall modal instead of shrinking it, and inside an
    /// `Area` the available height is last frame's area rect — so a help that
    /// has already been shown at its full height has to follow the window
    /// down to 300x200 and stay a dialog rather than a sliver.
    #[test]
    fn the_help_fits_a_short_window() {
        let ctx = crate::app::styled_context();
        let mut app = help_app();
        let roomy = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        for _ in 0..3 {
            run_frame(&ctx, &mut app, roomy, vec![]);
        }
        let screen = short_window();
        // Several passes: a `Grid` hands out last pass's column widths, so
        // the shrink takes a few of them to settle.
        for _ in 0..8 {
            run_frame(&ctx, &mut app, screen, vec![]);
        }
        let rect = modal_rect(&ctx);
        assert!(
            screen.contains_rect(rect),
            "the modal {rect:?} hangs out of the {screen:?} window"
        );
        assert!(rect.height() > 100.0, "the modal collapsed to {rect:?}");
    }

    /// The modal keeps focus on its close button and `ScrollArea` handles no
    /// keys, so without this the lower grids stay unreachable.
    #[test]
    fn arrow_down_scrolls_the_help() {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = help_app();
        let screen = short_window();
        run_frame(&ctx, &mut app, screen, vec![]);
        let before = row_top(
            &run_frame(&ctx, &mut app, screen, vec![]),
            "Graph (mouse and touch)",
        );
        run_frame(&ctx, &mut app, screen, key_tap(egui::Key::ArrowDown));
        // egui animates the move and places the content a frame behind the
        // offset, so the rows have moved two frames after the key.
        run_frame(&ctx, &mut app, screen, vec![]);
        let after = row_top(
            &run_frame(&ctx, &mut app, screen, vec![]),
            "Graph (mouse and touch)",
        );
        assert!(
            after < before,
            "ArrowDown left the rows at {before} (now {after})"
        );
    }

    /// `Focus::begin_pass` turns an unmodified arrow into a focus move before
    /// the app runs, and the focus cache still holds the widgets under the
    /// modal — scrolling must not hand one of them the keyboard.
    #[test]
    fn arrow_keys_keep_focus_on_the_close_button() {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = test_app();
        let screen = short_window();
        // Closed for the first frame, so the widget under the modal registers
        // its interest in focus first, the way the top bar does.
        run_frame(&ctx, &mut app, screen, vec![]);
        app.shortcut_help.open = true;
        app.shortcut_help.focus_pending = true;
        run_frame(&ctx, &mut app, screen, vec![]);
        let frame = run_frame(&ctx, &mut app, screen, key_tap(egui::Key::ArrowDown));
        let close = frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Close keyboard shortcuts"))
            .map(|(id, _)| *id);
        assert!(close.is_some(), "the close button is missing from the tree");
        assert_eq!(
            frame.focus, close,
            "ArrowDown moved the keyboard off the close button"
        );
    }

    /// The line naming the keys that scroll the help shows while there is
    /// something to scroll, from the first screenful, and not otherwise.
    #[test]
    fn the_scroll_keys_are_named_while_the_help_scrolls() {
        let hint = "Up/Down, PgUp/PgDn and Home/End scroll this help.";
        let shown = |screen: Rect| {
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let mut app = help_app();
            for _ in 0..4 {
                run_frame(&ctx, &mut app, screen, vec![]);
            }
            let frame = run_frame(&ctx, &mut app, screen, vec![]);
            let rect = modal_rect(&ctx);
            assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
            frame.nodes.iter().any(|(_, n)| n.value() == Some(hint))
        };
        assert!(shown(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 400.0))));
        assert!(!shown(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))));
    }

    /// Given the room, nothing scrolls: a 900 pt window shows the whole help,
    /// in one column or two as the platform's fonts make it (macOS needs
    /// two). The scroller's id is nested inside the modal
    /// and can't be rebuilt from here, so this reads the modal's height
    /// instead: short of the cap the screen puts on it.
    #[test]
    fn the_help_shows_no_scrollbar_when_it_fits() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let ctx = crate::app::styled_context();
        let mut app = help_app();
        settled_help(&ctx, &mut app, screen);
        assert_whole_and_centred(&ctx, screen);
        let height = modal_rect(&ctx).height();
        assert!(
            height > 400.0,
            "the help is {height} tall: not the whole list"
        );
    }

    /// The scroll offset outlives the modal — egui stores it by id — so a
    /// help closed near its end came back there, "General" already gone.
    #[test]
    fn the_help_opens_at_the_top_again() {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = help_app();
        app.shortcut_help.focus_pending = true;
        for _ in 0..3 {
            run_frame(&ctx, &mut app, short_window(), vec![]);
        }
        let first = run_frame(&ctx, &mut app, short_window(), vec![]);
        let at_top = row_top(&first, "General");
        // "General" leaves the accessibility tree once it is scrolled out of
        // view, so the scroll itself is read off a heading that stays.
        let mouse_at_top = row_top(&first, "Graph (mouse and touch)");

        run_frame(&ctx, &mut app, short_window(), key_tap(egui::Key::End));
        run_frame(&ctx, &mut app, short_window(), vec![]);
        let scrolled = run_frame(&ctx, &mut app, short_window(), vec![]);
        assert!(
            row_top(&scrolled, "Graph (mouse and touch)") < mouse_at_top,
            "End did not scroll the help"
        );

        app.shortcut_help.open = false;
        run_frame(&ctx, &mut app, short_window(), vec![]);
        app.shortcut_help.open = true;
        app.shortcut_help.focus_pending = true;
        run_frame(&ctx, &mut app, short_window(), vec![]);
        run_frame(&ctx, &mut app, short_window(), vec![]);
        let reopened = run_frame(&ctx, &mut app, short_window(), vec![]);
        assert_eq!(
            row_top(&reopened, "General"),
            at_top,
            "the help reopened scrolled"
        );
    }

    /// An action left without a key says so in words: a dash in the key
    /// column read as the dash key.
    #[test]
    fn an_action_without_a_key_says_so_in_words() {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = help_app();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let says = |frame: &TestFrame, text: &str| {
            frame.nodes.iter().any(|(_, n)| n.value() == Some(text))
        };
        let bound = settled_help(&ctx, &mut app, screen);
        assert!(!says(&bound, "(no key)"));
        app.settings
            .keybindings
            .insert("connect".to_owned(), vec![]);
        app.settings
            .keybindings
            .insert("graph_window_longer".to_owned(), vec![]);
        app.sync_keymap(&ctx);
        let unbound = settled_help(&ctx, &mut app, screen);
        assert!(says(&unbound, "(no key)") && says(&unbound, "[ / (no key)"));
        assert!(!unbound.nodes.iter().any(|(_, n)| {
            n.value()
                .is_some_and(|value| value.contains('\u{2014}') && value.len() < 12)
        }));
    }

    const GAP: egui::Vec2 = egui::vec2(32.0, 12.0);

    #[test]
    fn the_fewest_columns_that_fit_or_as_many_as_the_width_holds() {
        let heights = [400.0, 100.0, 88.0, 210.0];
        let columns = |w, h| help_columns(heights, vec2(w, h), GAP);
        assert_eq!(columns(1400.0, 900.0), 1, "fits stacked");
        assert_eq!(columns(1400.0, 600.0), 2, "General beside the graph tables");
        assert_eq!(columns(2000.0, 415.0), 3, "only three fit");
        assert_eq!(
            columns(1400.0, 415.0),
            2,
            "too narrow for three: scroll two"
        );
        assert_eq!(columns(1000.0, 600.0), 1, "too narrow for two");
        assert_eq!(
            help_columns([0.0; SECTIONS], vec2(2000.0, 10.0), GAP),
            1,
            "nothing measured yet"
        );
    }

    /// A short table stands under the neighbour with room for it: beside a
    /// long last table the navigation keys join General, which they leave
    /// alone when it is the tall one.
    #[test]
    fn the_columns_are_split_where_the_tallest_is_shortest() {
        let split = |heights, columns| column_sections(heights, columns, GAP.y);
        assert_eq!(split([400.0, 150.0, 150.0, 300.0], 2), [(0, 2), (2, 4)]);
        assert_eq!(split([400.0, 100.0, 88.0, 210.0], 2), [(0, 1), (1, 4)]);
        assert_eq!(
            split([400.0, 100.0, 88.0, 210.0], 3),
            [(0, 1), (1, 3), (3, 4)]
        );
        assert_eq!(split([400.0, 150.0, 150.0, 300.0], 1), [(0, 4)]);
    }

    /// Modal heights for one, two and three columns, read off a one-column
    /// help so the windows built from them follow font changes.
    fn modal_heights() -> [f32; 3] {
        let ctx = crate::app::styled_context();
        let mut app = help_app();
        let tall = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 2000.0));
        for _ in 0..3 {
            run_frame(&ctx, &mut app, tall, vec![]);
        }
        let layout = &app.shortcut_help.layout;
        assert_eq!(layout.columns, 1, "a 2000 pt window split the help");
        let style = ctx.global_style();
        let chrome = layout.title_height + egui::Frame::popup(&style).total_margin().sum().y;
        let gap_y = style.spacing.item_spacing.y + SECTION_GAP;
        let heights = [1, 2, 3].map(|n| tallest_column(layout.section_heights, n, gap_y) + chrome);
        assert_eq!(
            heights[0],
            modal_rect(&ctx).height(),
            "the measured sections don't add up to the modal"
        );
        assert!(
            heights[0] > heights[1] + 40.0 && heights[1] > heights[2] + 20.0,
            "no band to test in: {heights:?}"
        );
        heights
    }

    /// A window of `width` whose height falls between what `columns` and
    /// `columns - 1` columns need.
    fn window_for(columns: usize, width: f32) -> Rect {
        let heights = modal_heights();
        let height = (heights[columns - 1] + heights[columns - 2]) / 2.0 + SCREEN_MARGIN;
        Rect::from_min_size(Pos2::ZERO, vec2(width, height))
    }

    /// A few frames from a fresh open; the last one's AccessKit tree.
    fn settled_help(ctx: &egui::Context, app: &mut App, screen: Rect) -> TestFrame {
        app.shortcut_help.focus_pending = true;
        let mut frame = run_frame(ctx, app, screen, vec![]);
        for _ in 0..3 {
            frame = run_frame(ctx, app, screen, vec![]);
        }
        frame
    }

    /// Inside the window, short of the height cap — nothing scrolls — and
    /// centred however much wider it grew.
    fn assert_whole_and_centred(ctx: &egui::Context, screen: Rect) {
        let rect = modal_rect(ctx);
        assert!(
            screen.contains_rect(rect),
            "the modal {rect:?} hangs out of the {screen:?} window"
        );
        assert!(
            rect.height() < screen.height() - SCREEN_MARGIN - 1.0,
            "the modal {rect:?} is at the height cap, so the help still scrolls"
        );
        assert!(
            (rect.center().x - screen.center().x).abs() < 1.0,
            "the widened modal {rect:?} is off centre"
        );
    }

    /// The window the help was too tall for in the user's screenshot: wide
    /// enough for two columns, so the tables go two and two, the short
    /// navigation keys under General and not over the long mouse table.
    #[test]
    fn the_help_uses_two_columns_in_a_short_wide_window() {
        let screen = window_for(2, 1425.0);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = help_app();
        let frame = settled_help(&ctx, &mut app, screen);
        let general = row_bounds(&frame, "General");
        let navigation = row_bounds(&frame, "Graph navigation (keys)");
        let keys = row_bounds(&frame, "Graph overlays (keys)");
        let mouse = row_bounds(&frame, "Graph (mouse and touch)");
        assert!(
            navigation.x0 == general.x0 && navigation.y0 > general.y0,
            "the navigation keys at {navigation:?} are not under General at {general:?}"
        );
        assert_eq!(
            keys.y0, general.y0,
            "the overlay keys are not beside General"
        );
        assert!(
            keys.x0 > general.x0 + f64::from(COLUMN_WIDTH) / 2.0,
            "the overlay keys at {keys:?} are not right of General at {general:?}"
        );
        assert!(
            mouse.x0 == keys.x0 && mouse.y0 > keys.y0,
            "the mouse table at {mouse:?} is not under the keys at {keys:?}"
        );
        assert_whole_and_centred(&ctx, screen);
    }

    /// Shorter still, a window wide enough for three gives each table its
    /// own column.
    #[test]
    fn the_help_uses_three_columns_in_a_very_wide_window() {
        let screen = window_for(3, 2000.0);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = help_app();
        let frame = settled_help(&ctx, &mut app, screen);
        let tops = [
            "General",
            "Graph navigation (keys)",
            "Graph (mouse and touch)",
        ]
        .map(|t| row_bounds(&frame, t));
        for pair in tops.windows(2) {
            assert_eq!(pair[0].y0, pair[1].y0, "the tables are not side by side");
            assert!(
                pair[1].x0 > pair[0].x0 + f64::from(COLUMN_WIDTH) / 2.0,
                "{:?} is not right of {:?}",
                pair[1],
                pair[0]
            );
        }
        assert_whole_and_centred(&ctx, screen);
    }

    /// The column count is chosen from last frame's heights; it must not
    /// flip between layouts frame after frame, from a fresh open on.
    #[test]
    fn the_help_layout_settles() {
        for (columns, screen) in [(2, window_for(2, 1425.0)), (3, window_for(3, 2000.0))] {
            let ctx = crate::app::styled_context();
            let mut app = help_app();
            settled_help(&ctx, &mut app, screen);
            let settled = modal_rect(&ctx);
            for _ in 0..5 {
                run_frame(&ctx, &mut app, screen, vec![]);
                assert_eq!(modal_rect(&ctx), settled, "the help changed layout again");
                assert_eq!(app.shortcut_help.layout.columns, columns);
            }
        }
    }

    /// Narrowing the window folds the help into fewer columns, and widening
    /// it spreads it out again.
    #[test]
    fn the_help_reflows_on_resize() {
        let wide = window_for(3, 2000.0);
        let at_width = |width| Rect::from_min_size(Pos2::ZERO, vec2(width, wide.height()));
        let ctx = crate::app::styled_context();
        let mut app = help_app();
        let mut columns_at = |screen| {
            for _ in 0..3 {
                run_frame(&ctx, &mut app, screen, vec![]);
            }
            let rect = modal_rect(&ctx);
            assert!(screen.contains_rect(rect), "{rect:?} is out of {screen:?}");
            app.shortcut_help.layout.columns
        };
        assert_eq!(columns_at(wide), 3);
        assert_eq!(columns_at(at_width(1425.0)), 2);
        assert_eq!(columns_at(at_width(800.0)), 1);
        assert_eq!(columns_at(wide), 3, "widening again kept fewer columns");
    }
}
