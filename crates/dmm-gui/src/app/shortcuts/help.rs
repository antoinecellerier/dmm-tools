//! The keyboard and mouse help modal: the tables it lays out from
//! [`crate::app::shortcuts::help_rows`] and the mouse's own, the keys that
//! scroll it, and the focus bookkeeping that returns the caret to the button
//! that opened it. The shortcut editor, its other body, takes the dialog, its
//! title row and its columns from here.

use dmm_shared::tr;
use eframe::egui::{self, Key, RichText};
use std::borrow::Cow;

use crate::app::shortcuts::editor::{Editing, Editor, Target};
use crate::app::shortcuts::global_keys;
use crate::app::shortcuts::{self, Section};
use crate::app::toast::Toast;
use crate::app::{App, HelpScroll};
use crate::layout::{
    self, Align, AsNode as _, Button, Custom, Cx, Draw, FOLDS_AT, Len, Measure, Node, Part, Slot,
    Text, by_width, choice, column, custom, filler, form, forms, line_across, parts, piece, pt,
    row, said, scroll, size_of, space, wrap,
};

/// How many lines an arrow key moves the help.
const SCROLL_LINES: f32 = 3.0;

/// Gap left between the modal and the window edge, on each axis.
pub(super) const SCREEN_MARGIN: f32 = 16.0;

/// Width of one column of tables; a narrow window gets less.
const COLUMN_WIDTH: f32 = 520.0;

/// Space between two columns, on top of the item spacing.
pub(super) const COLUMN_GAP: f32 = 24.0;

/// Space between two tables in a column, on top of the item spacing.
const SECTION_GAP: f32 = 8.0;

/// The least width of a table's keys.
const KEYS_LEAST: f32 = 120.0;

/// The least width of the title: that of the ellipsis it is cut to.
const TITLE_LEAST: f32 = 20.0;

/// The dialog's name in its layout.
const DIALOG: &str = "shortcut help";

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

/// Each section as tall as it was drawn.
pub(in crate::app) type Heights = [f32; SECTIONS];

/// The sections split into `columns` columns of whole sections, in order,
/// each column the `start..end` of its sections: of every such split, the
/// one whose tallest column is shortest, so that a short section stands
/// under a neighbour with room for it and not over one that then scrolls.
/// Of equals, the one whose next tallest column is shortest, and so on.
fn column_sections(heights: Heights, columns: usize, gap_y: f32) -> Vec<(usize, usize)> {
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

/// A row of a table: its keys and what they do.
type KeyRow = (Keys, Text);

/// The keys of a row: a text in two faces, so not a [`Text`]. An action can
/// have many, which fold in a narrow window.
struct Keys(egui::text::LayoutJob);

impl Keys {
    fn size(&self, ui: &egui::Ui, width: f32) -> egui::Vec2 {
        let mut job = self.0.clone();
        job.wrap.max_width = width;
        ui.fonts_mut(|f| f.layout_job(job)).size()
    }
}

impl Draw for Keys {
    fn measure(&self, ui: &egui::Ui) -> Measure {
        let size = self.size(ui, f32::INFINITY);
        Measure {
            least: Some(FOLDS_AT),
            folds: true,
            ..Measure::fixed(size.x, size.y)
        }
    }
    fn folded(&self, ui: &egui::Ui, _text: f32, width: f32) -> f32 {
        self.size(ui, width).y
    }
    fn draw(&self, _app: &mut App, at: Slot<'_>) {
        at.ui.add(egui::Label::new(self.0.clone()).wrap());
    }
}

/// The row for `keys` and their `action`. The keys are in the monospace face,
/// and the words that stand for "no key" in the body face and the weak colour,
/// so that they differ from a key's name by form as well as by colour.
///
/// One that is `inert` is greyed like the setting it mirrors; its text still
/// says why, so colour is only the cue.
fn key_row(cx: &Cx<'_>, keys: &str, action: &str, inert: bool) -> KeyRow {
    let format = |style: egui::TextStyle, color| egui::TextFormat {
        font_id: style.resolve(cx.ui.style()),
        color,
        ..Default::default()
    };
    let color = if inert {
        cx.weak()
    } else {
        cx.ui.visuals().text_color()
    };
    let no_key = tr!(cx.l10n, "shortcuts-no-key");
    let mut job = egui::text::LayoutJob::default();
    for (i, part) in keys.split(&*no_key).enumerate() {
        if i > 0 {
            job.append(&no_key, 0.0, format(egui::TextStyle::Body, cx.weak()));
        }
        job.append(part, 0.0, format(egui::TextStyle::Monospace, color));
    }
    (Keys(job), cx.text(action).color(color))
}

/// Tables of keys under each other, each with its heading, and the actions of
/// them all lined up.
fn key_tables(cx: &Cx<'_>, tables: Vec<(Cow<'_, str>, Vec<KeyRow>)>) -> Node {
    let rows = tables.iter().flat_map(|(_, rows)| rows);
    let width = rows
        .map(|(keys, _)| keys.size(cx.ui, f32::INFINITY).x)
        .fold(KEYS_LEAST, f32::max);
    let high = cx.ui.spacing().interact_size.y;
    let line = |parts: Vec<Part>| row![space(0.0, high), parts].gap(cx.gap());
    let folded = |text: Text| Node::from(text.folds()).grow(1.0);
    let table = |(title, rows): (Cow<'_, str>, Vec<KeyRow>)| {
        let heading = line(parts![folded(cx.text(&*title).strong())]);
        let row = |(keys, action)| line(parts![piece(keys).sized(width, 0.0), folded(action)]);
        let rows: Vec<_> = rows.into_iter().map(row).collect();
        column![heading, rows].gap(cx.line_gap())
    };
    let tables: Vec<_> = tables.into_iter().map(table).collect();
    column![tables].gap(section_gap(cx))
}

/// The gap between two tables under each other.
fn section_gap(cx: &Cx<'_>) -> Len {
    pt(cx.ui.spacing().item_spacing.y + SECTION_GAP)
}

/// What the parts that scroll with the pending `scroll` stand inside.
/// `ScrollArea` handles the wheel but no keys, and the keys arrive at the
/// dialog, so they are spent here. A negative y moves the content up, i.e.
/// scrolls down.
pub(super) fn scroll_keys(scroll: HelpScroll) -> Custom {
    custom("shortcut help keys", egui::Vec2::ZERO, move |_, at| {
        let line = at.ui.text_style_height(&egui::TextStyle::Body);
        let delta = match scroll {
            HelpScroll::None => return,
            HelpScroll::Lines(dir) => -dir * SCROLL_LINES * line,
            // A line of overlap, so a page turn keeps a landmark on screen.
            HelpScroll::Page(dir) => -dir * (at.ui.clip_rect().height() - line),
            // Past either end; `ScrollArea` clamps the offset.
            HelpScroll::Top => 1e4,
            HelpScroll::Bottom => -1e4,
        };
        at.ui.scroll_with_delta(egui::vec2(0.0, delta));
    })
}

/// The sections of a dialog, which stand in columns.
pub(super) struct Sections {
    pub(super) heights: Heights,
    /// The width of a column. A narrow window gives the only one less.
    pub(super) width: f32,
    /// Room beside them for the scroll bar.
    pub(super) bar: f32,
    /// Whether a line can open in them. One the window has no room for then
    /// scrolls, in the columns they are whole in without it.
    pub(super) opens_lines: bool,
}

/// A dialog named `name` with its `sections` in the fewest columns that are
/// whole in `room`, or scrolling in as many as its width holds.
///
/// `dialog` puts it together, with what stands the sections in those columns
/// and whether they are to scroll.
pub(super) fn in_columns(
    cx: &Cx<'_>,
    name: &'static str,
    room: egui::Vec2,
    sections: &Sections,
    dialog: impl Fn(&dyn Fn(&[Node]) -> Node, bool) -> Node,
) -> Node {
    let (across, down) = (cx.ui.spacing().item_spacing.x + COLUMN_GAP, section_gap(cx));
    let dialog = |columns: usize, scrolls: bool| {
        let split = column_sections(sections.heights, columns, down.least);
        let stand = |parts: &[Node]| {
            let columns = split.iter().map(|&(start, end)| {
                let parts = column![parts[start..end].to_vec()].gap(down);
                parts.sized(sections.width, 0.0)
            });
            row![columns.collect::<Vec<_>>()]
                .gap(pt(across))
                .align(Align::Start)
        };
        let n = columns as f32;
        let width = n * sections.width + (n - 1.0) * across + sections.bar;
        // One column gives way to a narrow window, more are not tried.
        let least = if columns > 1 { width } else { 0.0 };
        let dialog = dialog(&stand, scrolls).gap(cx.line_gap()).id(name);
        row![filler(), dialog.sized(width, least), filler()]
    };
    let whole = |columns| match sections.opens_lines {
        true => dialog(columns, true).weighed_as(dialog(columns, false)),
        false => dialog(columns, false),
    };
    choice(
        (name, "columns"),
        forms![
            form("one", whole(1)),
            form("two", whole(2)),
            form("three", whole(3)),
            form(
                "scrolls",
                by_width(
                    (name, "scrolls"),
                    forms![
                        form("three", dialog(3, true)),
                        form("two", dialog(2, true)),
                        form("one", dialog(1, true)),
                    ]
                )
            ),
        ],
    )
    // It goes by the window and its sections alone, and not by what it was in
    // the last frame: nothing in it changes as readings come in.
    .epoch((
        [room.x, room.y].map(f32::to_bits),
        sections.heights.map(f32::to_bits),
    ))
}

/// What the mouse and a finger do on the graph.
fn gestures(cx: &Cx<'_>) -> Vec<KeyRow> {
    let l10n = cx.l10n;
    // Each gesture travels with what it does, as one message. The modifiers
    // are the ones the graph reads: egui zooms on the command modifier, which
    // is Cmd on a Mac.
    // Two gestures that do the same share a row, the second on a line of
    // its own: one line naming both would widen the column of keys.
    let with_touch =
        |mouse: Cow<'_, str>, touch: Cow<'_, str>| Cow::from(format!("{mouse}\n{touch}"));
    let ctrl = shortcuts::modifier_text(cx.ui.ctx(), l10n, egui::Modifiers::COMMAND);
    let shift = shortcuts::modifier_text(cx.ui.ctx(), l10n, egui::Modifiers::SHIFT);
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
    let row =
        |(gesture, action): (Cow<'_, str>, Cow<'_, str>)| key_row(cx, &gesture, &action, false);
    rows.into_iter().map(row).collect()
}

/// Whether the help offers the editor. Not on Android: a key can only be
/// given by pressing it, and the app has no way yet to tell that a keyboard
/// is attached to the phone.
pub(in crate::app) fn can_customize() -> bool {
    !cfg!(target_os = "android")
}

/// What gives a button the focus while it is `owed` it.
pub(super) fn takes_focus(owed: bool) -> impl Fn(&mut App, &egui::Response) {
    move |_, button| {
        if owed {
            button.request_focus();
        }
    }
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

    pub(in crate::app) fn show_shortcut_help(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        if !self.shortcut_help.open {
            // However it was closed, it opens on the help again, and takes
            // its prompt with it.
            self.shortcut_help.editor = None;
            self.shortcut_help.reset_prompt = ResetPrompt::default();
            return;
        }
        if self.shortcut_help.editor.is_some() {
            self.show_shortcut_editor(ui);
        } else {
            self.show_help_tables(ui);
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
        if let Some(editor) = &mut self.shortcut_help.editor {
            editor.state = Editing::Resting;
        }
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

    /// The help, in the fewest columns that are whole in `room`, or scrolling
    /// in as many as its width holds.
    fn help(&self, cx: &Cx<'_>, room: egui::Vec2, owed: HelpScroll) -> Node {
        let title = self.help_title(cx);
        let sections = self.help_sections(cx);
        let heights = std::array::from_fn(|i| size_of(cx.ui, &sections[i], COLUMN_WIDTH).h);
        let in_all = Sections {
            heights,
            width: COLUMN_WIDTH,
            bar: 0.0,
            opens_lines: false,
        };
        in_columns(cx, DIALOG, room, &in_all, |stand, scrolls| {
            let tables = stand(&sections);
            let tables = if scrolls {
                let tables = tables.inside(scroll_keys(owed));
                scroll("shortcut help tables", 0.0, 0, tables)
            } else {
                tables
            };
            // Under them and not at their end, where only a reader who had
            // scrolled there would see it.
            let hint = scrolls.then(|| cx.note(tr!(cx.l10n, "shortcuts-note-scroll")).folds());
            column![title.clone(), line_across(), tables, hint]
        })
    }

    /// The help's title. The way to the editor is offered where there is one.
    fn help_title(&self, cx: &Cx<'_>) -> Node {
        let help = &self.shortcut_help;
        // The reset button's place in the focus is Customize's while it is
        // gone: after the reset, which leaves nothing to reset.
        let owed = help.focus_customize || help.focus_reset && !self.can_reset_shortcuts();
        let customize = || {
            let customize = cx.button(said!(cx, "shortcuts-customize"));
            let customize = customize.does(Self::customize_shortcuts);
            can_customize().then(|| customize.each_frame(takes_focus(owed)))
        };
        let words = tr!(cx.l10n, "shortcuts-title");
        self.dialog_title(cx, &words, customize, help.focus_reset, help.focus_pending)
    }

    /// Whether the dialog offers to give every action its default keys back.
    pub(super) fn can_reset_shortcuts(&self) -> bool {
        can_customize() && self.shortcuts_changed()
    }

    /// The title `words`, cut short where the buttons beside it leave it no
    /// room: the reset while there is something to reset, `other`, and the
    /// close button. The first and the last can be owed the focus.
    pub(super) fn dialog_title(
        &self,
        cx: &Cx<'_>,
        words: &str,
        other: impl Fn() -> Option<Button>,
        focus_reset: bool,
        focus_close: bool,
    ) -> Node {
        let bar = |title: Text, short: bool| {
            let reset = said!(cx, "shortcuts-reset");
            // Named in full for a screen reader all the same.
            let reset = if short {
                reset.label(tr!(cx.l10n, "shortcuts-reset.short"))
            } else {
                reset
            };
            let reset = cx
                .button(reset)
                .a11y_label(tr!(cx.l10n, "shortcuts-reset"))
                .does(Self::ask_to_reset_shortcuts);
            // U+00D7: none of egui's bundled fonts has U+2715
            // (MULTIPLICATION X), which drew a missing-glyph box.
            let close = cx
                .glyph(said!(cx, "shortcuts-close").label("\u{00D7}"))
                .does(Self::close_shortcut_help);
            row![
                title,
                filler(),
                self.can_reset_shortcuts()
                    .then(|| reset.each_frame(takes_focus(focus_reset))),
                other(),
                close.each_frame(takes_focus(focus_close)),
            ]
            .gap(cx.gap())
        };
        by_width(
            "shortcut help title",
            forms![
                form("whole", bar(cx.heading(words), false)),
                form("short", bar(cx.heading(words).cut(TITLE_LEAST), true)),
            ],
        )
    }

    /// The help's sections in their order: General with the meter's buttons,
    /// the graph's navigation keys, its overlay keys, and the mouse with the
    /// notes, which stay last in every layout.
    fn help_sections(&self, cx: &Cx<'_>) -> [Node; SECTIONS] {
        let l10n = cx.l10n;
        let shown = |(keys, action, inert): (String, Cow<'_, str>, bool)| {
            key_row(cx, &keys, &action, inert)
        };
        // Rendered from the same table `handle_keyboard_shortcuts` dispatches,
        // so the two cannot drift.
        let rows = |section| {
            let android = cfg!(target_os = "android");
            shortcuts::help_rows(
                &self.keymap,
                cx.ui.ctx(),
                l10n,
                section,
                self.on_wayland,
                android,
            )
            .map(shown)
            .collect::<Vec<_>>()
        };
        let mut general = vec![(tr!(l10n, "shortcuts-general"), rows(Section::General))];
        // The meter's buttons that have a key follow under the editor's
        // heading for them: at the foot of General they were not found. Empty
        // until the user gives one a key.
        let meter = self.meter_help_rows(cx.ui.ctx());
        if !meter.is_empty() {
            let rows = meter.into_iter().map(shown).collect();
            general.push((self.meter_heading().into(), rows));
        }
        let table = |title, rows| key_tables(cx, vec![(title, rows)]);
        [
            key_tables(cx, general),
            table(
                tr!(l10n, "shortcuts-graph-navigation"),
                rows(Section::GraphNavigation),
            ),
            table(
                tr!(l10n, "shortcuts-graph-overlays"),
                rows(Section::GraphOverlays),
            ),
            column![
                table(tr!(l10n, "shortcuts-graph-mouse"), gestures(cx)),
                self.help_notes(cx)
            ]
            .gap(section_gap(cx)),
        ]
    }

    fn help_notes(&self, cx: &Cx<'_>) -> Node {
        let l10n = cx.l10n;
        // What the mark before a key says, while a table has one.
        let global = self.keymap.global_keys().next().is_some();
        // The actions the tables do not list, having no key: where they are is
        // otherwise learned only by opening the editor.
        let keyless = if can_customize() {
            self.keyless_actions()
        } else {
            0
        };
        let (words, hover) = said!(cx, "shortcuts-customize").into_words();
        let size = size_of::<Self>(cx.ui, &cx.small(&*words).into(), f32::INFINITY);
        let link = custom(
            "shortcut help link",
            egui::vec2(size.w, size.h),
            move |app, at| {
                let link = at.ui.link(RichText::new(&words).small());
                if link.on_hover_text(&hover).clicked() {
                    app.customize_shortcuts();
                }
            },
        );
        column![
            cx.note(tr!(l10n, "shortcuts-note-focused")).folds(),
            global.then(|| cx
                .note(tr!(l10n, "shortcuts-note-global", mark = global_keys::MARK))
                .folds()),
            (keyless > 0).then(|| {
                wrap![
                    cx.note(tr!(l10n, "shortcuts-note-keyless", count = keyless))
                        .folds(),
                    link,
                ]
                .gap(cx.gap())
            }),
        ]
        .gap(cx.line_gap())
    }

    /// The modal with the tables for a body.
    fn show_help_tables(&mut self, ui: &egui::Ui) {
        // A fresh open starts at the top: egui keeps the scroll offset
        // between shows, so the help would otherwise reopen wherever it was
        // last read.
        if self.shortcut_help.focus_pending {
            self.shortcut_help.scroll = HelpScroll::Top;
        }
        let scroll = std::mem::take(&mut self.shortcut_help.scroll);
        self.show_dialog(ui, DIALOG, |app, cx, room| app.help(cx, room, scroll));
        let state = &mut self.shortcut_help;
        state.focus_pending = false;
        state.focus_customize = false;
        state.focus_reset = false;
    }

    /// The modal with the `dialog` named `name`, made for the room there is,
    /// for a body: the help and the editor share it, so that a swap keeps its
    /// hold on the focus.
    pub(super) fn show_dialog(
        &mut self,
        ui: &egui::Ui,
        name: &'static str,
        dialog: impl FnOnce(&Self, &Cx<'_>, egui::Vec2) -> Node,
    ) {
        let frame = egui::Frame::popup(ui.style()).total_margin();
        let window = ui.ctx().content_rect();
        let room = window.shrink(SCREEN_MARGIN / 2.0) - frame;
        let dialog = dialog(self, &self.cx(ui), room.size());
        let Some(place) = layout::place_of(ui, room, name, &dialog, name) else {
            return;
        };
        // Where it goes by its size now, not by the last frame's as egui
        // centres a modal.
        let id = egui::Id::unique("shortcut_help_modal");
        let corner = (place + frame).min - window.min;
        let area = egui::Modal::default_area(id)
            .anchor(egui::Align2::LEFT_TOP, corner)
            .constrain(false);
        // egui::Modal (vs. egui::Window) calls `set_modal_layer`, which makes
        // Tab navigation skip widgets in the layers below — i.e. it actually
        // traps keyboard focus inside the dialog. Window does not do this.
        let modal = egui::Modal::new(id).area(area).show(ui.ctx(), |ui| {
            layout::show(self, ui, place, name, &dialog);
        });
        // Its close button closes it as it is drawn, and Ctrl+W in
        // `handle_keyboard_shortcuts`: here Esc and a click beside it do.
        if modal.should_close() && self.shortcut_help.open {
            self.close_shortcut_help();
        }
    }

    /// Swap the help for the editor.
    fn customize_shortcuts(&mut self) {
        self.shortcut_help.editor = Some(Editor::opened());
        self.shortcut_help.scroll = HelpScroll::Top;
    }

    /// How many of the actions the editor lists have no key.
    pub(super) fn keyless_actions(&self) -> usize {
        shortcuts::Shortcut::editable(cfg!(target_os = "android"))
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
    use crate::app::test_support::{AppRun, a_point_apart, key_tap, sweep_forms, test_app};
    use eframe::egui::{Id, Key, Rect, vec2};

    /// Shorter than the help is tall — the window the scrolling is for.
    const SHORT: egui::Vec2 = vec2(300.0, 200.0);
    /// Holds the whole help.
    const ROOMY: egui::Vec2 = vec2(1200.0, 900.0);

    /// The help over a stand-in for the top bar.
    fn help_run(size: egui::Vec2) -> AppRun {
        let mut run = AppRun::new(test_app(), size, |app, ui| {
            // A widget under the modal, low enough to be where an
            // unhandled ArrowDown would send the focus: egui searches its
            // focus cache, which keeps whatever registered interest
            // before the modal opened — the real top bar included.
            let window = ui.ctx().content_rect().size();
            ui.add_space(window.y - 40.0);
            let _ = ui.add_sized(vec2(window.x, 20.0), egui::Button::new("under the modal"));
            app.show_shortcut_help(ui);
        });
        run.app.shortcut_help.open = true;
        run
    }

    fn modal_rect(run: &AppRun) -> Rect {
        egui::AreaState::load(&run.ctx, Id::unique("shortcut_help_modal"))
            .expect("the modal registers an area")
            .rect()
    }

    /// egui clips an over-tall modal instead of shrinking it, and inside an
    /// `Area` the available height is last frame's area rect — so a help that
    /// has already been shown at its full height has to follow the window
    /// down to 300x200 and stay a dialog rather than a sliver.
    #[test]
    fn the_help_fits_a_short_window() {
        let mut run = help_run(ROOMY);
        run.frames(3);
        run.size = SHORT;
        run.frames(8);
        let (rect, screen) = (modal_rect(&run), run.screen());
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
        let mut run = help_run(SHORT);
        run.ctx.enable_accesskit();
        run.frames(2);
        let before = run.text_rect("Graph (mouse and touch)").top();
        // egui animates the move and places the content a frame behind the
        // offset, so the rows have moved two frames after the key.
        run.key(Key::ArrowDown);
        run.frame(vec![]);
        let after = run.text_rect("Graph (mouse and touch)").top();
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
        let mut run = help_run(SHORT);
        run.ctx.enable_accesskit();
        // Closed for the first frame, so the widget under the modal registers
        // its interest in focus first, the way the top bar does.
        run.app.shortcut_help.open = false;
        run.frame(vec![]);
        run.app.shortcut_help.open = true;
        run.app.shortcut_help.focus_pending = true;
        run.frame(vec![]);
        run.frame(key_tap(Key::ArrowDown));
        assert_eq!(
            run.focused(),
            Some("Close keyboard shortcuts"),
            "ArrowDown moved the keyboard off the close button"
        );
    }

    /// The line naming the keys that scroll the help shows while there is
    /// something to scroll, from the first screenful, and not otherwise.
    #[test]
    fn the_scroll_keys_are_named_while_the_help_scrolls() {
        let shown = |size| {
            let mut run = help_run(size);
            run.ctx.enable_accesskit();
            run.frames(5);
            let (rect, screen) = (modal_rect(&run), run.screen());
            assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
            run.says("Up/Down, PgUp/PgDn and Home/End scroll this help.")
        };
        assert!(shown(vec2(500.0, 400.0)));
        assert!(!shown(ROOMY));
    }

    /// Given the room, nothing scrolls: a 900 pt window shows the whole help,
    /// in one column or two as the platform's fonts make it (macOS needs
    /// two). The scroller's id is nested inside the modal
    /// and can't be rebuilt from here, so this reads the modal's height
    /// instead: short of the cap the screen puts on it.
    #[test]
    fn the_help_shows_no_scrollbar_when_it_fits() {
        let mut run = help_run(ROOMY);
        settle(&mut run);
        assert_whole_and_centred(&run);
        let height = modal_rect(&run).height();
        assert!(
            height > 400.0,
            "the help is {height} tall: not the whole list"
        );
    }

    /// The scroll offset outlives the modal — egui stores it by id — so a
    /// help closed near its end came back there, "General" already gone.
    #[test]
    fn the_help_opens_at_the_top_again() {
        let mut run = help_run(SHORT);
        run.ctx.enable_accesskit();
        settle(&mut run);
        let at_top = run.text_rect("General");
        // "General" leaves the accessibility tree once it is scrolled out of
        // view, so the scroll itself is read off a heading that stays.
        let mouse_at_top = run.text_rect("Graph (mouse and touch)");

        run.key(Key::End);
        run.frame(vec![]);
        assert!(
            run.text_rect("Graph (mouse and touch)").top() < mouse_at_top.top(),
            "End did not scroll the help"
        );

        run.app.shortcut_help.open = false;
        run.frame(vec![]);
        run.app.shortcut_help.open = true;
        run.app.shortcut_help.focus_pending = true;
        run.frames(3);
        assert_eq!(
            run.text_rect("General").top(),
            at_top.top(),
            "the help reopened scrolled"
        );
    }

    /// An action left without a key says so in words: a dash in the key
    /// column read as the dash key.
    #[test]
    fn an_action_without_a_key_says_so_in_words() {
        let mut run = help_run(ROOMY);
        run.ctx.enable_accesskit();
        settle(&mut run);
        assert!(!run.says("(no key)"));
        for id in ["connect", "graph_window_longer"] {
            let keys = &mut run.app.settings.keybindings;
            keys.insert(id.to_owned(), vec![]);
        }
        run.app.sync_keymap(&run.ctx);
        settle(&mut run);
        assert!(run.says("(no key)") && run.says("[ / (no key)"));
        let dash = |text: &&str| text.contains('\u{2014}') && text.len() < 12;
        assert!(!run.texts().iter().any(dash));
    }

    const GAP: egui::Vec2 = egui::vec2(32.0, 12.0);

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

    /// How many columns the help was drawn in, and whether they scroll.
    fn columns(ctx: &egui::Context) -> (usize, bool) {
        let found = layout::found(ctx, DIALOG).expect("the help was drawn");
        columns_in(&found)
    }

    fn columns_in(found: &dmm_layout::Found) -> (usize, bool) {
        let whole = found.form((DIALOG, "columns")).expect("a form");
        let scrolls = whole == "scrolls";
        let form = found.form((DIALOG, "scrolls")).unwrap_or(whole);
        let at = ["one", "two", "three"].iter().position(|key| *key == form);
        (at.expect("a number of columns") + 1, scrolls)
    }

    /// Modal heights for one, two and three columns, asked of the help itself
    /// so the windows built from them follow font changes.
    fn modal_heights() -> [f32; 3] {
        let mut run = help_run(vec2(1000.0, 2000.0));
        run.frames(3);
        assert_eq!(columns(&run.ctx).0, 1, "a 2000 pt window split the help");
        let heights = std::sync::Arc::new(std::sync::Mutex::new([0.0; 3]));
        let into = heights.clone();
        layout::look_into(&run.ctx, move |name, solve| {
            if name != layout::id(DIALOG) {
                return;
            }
            // The least height that has no more than so many columns, whole.
            *into.lock().unwrap() = [1, 2, 3].map(|most| {
                let (mut low, mut high) = (0.0, 2000.0);
                while high - low > 0.01 {
                    let middle = (low + high) / 2.0;
                    let (columns, scrolls) = columns_in(&solve(vec2(2000.0, middle), true));
                    if columns <= most && !scrolls {
                        high = middle;
                    } else {
                        low = middle;
                    }
                }
                high
            });
        });
        run.frame(vec![]);
        layout::look_no_more(&run.ctx);
        let margin = egui::Frame::popup(&run.ctx.global_style()).total_margin();
        let heights = heights.lock().unwrap().map(|h| h + margin.sum().y);
        assert!(
            (heights[0] - modal_rect(&run).height()).abs() < 1.0,
            "{heights:?} is not what was drawn: {:?}",
            modal_rect(&run)
        );
        assert!(
            heights[0] > heights[1] + 40.0 && heights[1] > heights[2] + 20.0,
            "no band to test in: {heights:?}"
        );
        heights
    }

    /// A window of `width` whose height falls between what `columns` and
    /// `columns - 1` columns need.
    fn window_for(columns: usize, width: f32) -> egui::Vec2 {
        let heights = modal_heights();
        let height = (heights[columns - 1] + heights[columns - 2]) / 2.0 + SCREEN_MARGIN;
        vec2(width, height)
    }

    /// A few frames from a fresh open.
    fn settle(run: &mut AppRun) {
        run.app.shortcut_help.focus_pending = true;
        run.frames(4);
    }

    /// Inside the window, short of the height cap — nothing scrolls — and
    /// centred however much wider it grew.
    fn assert_whole_and_centred(run: &AppRun) {
        let (rect, screen) = (modal_rect(run), run.screen());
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
        let mut run = help_run(window_for(2, 1425.0));
        run.ctx.enable_accesskit();
        settle(&mut run);
        let general = run.text_rect("General");
        let navigation = run.text_rect("Graph navigation (keys)");
        let keys = run.text_rect("Graph overlays (keys)");
        let mouse = run.text_rect("Graph (mouse and touch)");
        assert!(
            navigation.left() == general.left() && navigation.top() > general.top(),
            "the navigation keys at {navigation:?} are not under General at {general:?}"
        );
        assert_eq!(
            keys.top(),
            general.top(),
            "the overlay keys are not beside General"
        );
        assert!(
            keys.left() > general.left() + COLUMN_WIDTH / 2.0,
            "the overlay keys at {keys:?} are not right of General at {general:?}"
        );
        assert!(
            mouse.left() == keys.left() && mouse.top() > keys.top(),
            "the mouse table at {mouse:?} is not under the keys at {keys:?}"
        );
        assert_whole_and_centred(&run);
    }

    /// Shorter still, a window wide enough for three gives each table its
    /// own column.
    #[test]
    fn the_help_uses_three_columns_in_a_very_wide_window() {
        let mut run = help_run(window_for(3, 2000.0));
        run.ctx.enable_accesskit();
        settle(&mut run);
        let tables = [
            "General",
            "Graph navigation (keys)",
            "Graph (mouse and touch)",
        ]
        .map(|heading| run.text_rect(heading));
        for pair in tables.windows(2) {
            let (table, next) = (pair[0], pair[1]);
            assert_eq!(table.top(), next.top(), "the tables are not side by side");
            assert!(
                next.left() > table.left() + COLUMN_WIDTH / 2.0,
                "{next:?} is not right of {table:?}"
            );
        }
        assert_whole_and_centred(&run);
    }

    /// The column count is chosen from last frame's heights; it must not
    /// flip between layouts frame after frame, from a fresh open on.
    #[test]
    fn the_help_layout_settles() {
        for (columns, window) in [(2, window_for(2, 1425.0)), (3, window_for(3, 2000.0))] {
            let mut run = help_run(window);
            settle(&mut run);
            let settled = modal_rect(&run);
            for _ in 0..5 {
                run.frame(vec![]);
                assert_eq!(modal_rect(&run), settled, "the help changed layout again");
                assert_eq!(super::tests::columns(&run.ctx), (columns, false));
            }
        }
    }

    /// Narrowing the window folds the help into fewer columns, and widening
    /// it spreads it out again.
    #[test]
    fn the_help_reflows_on_resize() {
        let wide = window_for(3, 2000.0);
        let mut run = help_run(wide);
        let mut columns_at = |width| {
            run.size.x = width;
            run.frames(3);
            let (rect, screen) = (modal_rect(&run), run.screen());
            assert!(screen.contains_rect(rect), "{rect:?} is out of {screen:?}");
            columns(&run.ctx).0
        };
        assert_eq!(columns_at(wide.x), 3);
        assert_eq!(columns_at(1425.0), 2);
        assert_eq!(columns_at(800.0), 1);
        assert_eq!(columns_at(wide.x), 3, "widening again kept fewer columns");
    }

    /// An action with more keys than a narrow window holds beside each other
    /// has them on several lines: the close button stays in reach.
    #[test]
    fn many_keys_fold_in_a_narrow_window() {
        let mut run = help_run(vec2(400.0, 600.0));
        run.ctx.enable_accesskit();
        let many = ["Ctrl+O", "Ctrl+Shift+F5", "Ctrl+Alt+P", "Ctrl+Alt+Shift+K"];
        let keys = &mut run.app.settings.keybindings;
        keys.insert("connect".to_owned(), many.map(str::to_owned).to_vec());
        run.app.sync_keymap(&run.ctx);
        settle(&mut run);
        let (rect, screen) = (modal_rect(&run), run.screen());
        assert!(screen.contains_rect(rect), "{rect:?} is out of {screen:?}");
        for part in [
            run.node_rect("Close keyboard shortcuts"),
            run.text_rect("Connect / Disconnect"),
            run.text_rect(&many.join(" / ")),
        ] {
            assert!(rect.contains_rect(part), "{part:?} is cut off by {rect:?}");
        }
    }

    /// By a point at a time, a window that grows folds the help once at each
    /// change and one that shrinks again folds it at the same ones; and all
    /// of it is in the window, or scrolls between its title and the line that
    /// says how.
    #[test]
    fn a_resize_by_a_point_never_turns_the_help_to_and_fro() {
        let [one, two, three] = modal_heights().map(|h| (h + SCREEN_MARGIN).round());
        let column = |n: f32| n * COLUMN_WIDTH + (n - 1.0) * 32.0 + 28.0;
        let mut sweeps: Vec<Vec<egui::Vec2>> = Vec::new();
        for width in [400.0, 800.0, 1200.0, 1750.0] {
            sweeps.push(a_point_apart([three, two, one], |h| vec2(width, h)));
        }
        for height in [200.0, (three + two) / 2.0, (two + one) / 2.0, one + 20.0] {
            let widths = [260.0, column(1.0), column(2.0), column(3.0)];
            sweeps.push(a_point_apart(widths, |w| vec2(w, height)));
        }
        let mut run = help_run(ROOMY);
        run.ctx.enable_accesskit();
        run.frames(3);
        let mut at = |size: egui::Vec2| {
            run.size = size;
            run.frame(vec![]);
            let (rect, screen) = (modal_rect(&run), run.screen());
            assert!(screen.contains_rect(rect), "{rect:?} is out of {screen:?}");
            let off = rect.center() - screen.center();
            assert!(
                off.abs().max_elem() <= 1.0,
                "{rect:?} is off centre in {screen:?}"
            );
            let shown = columns(&run.ctx);
            let last = if shown.1 {
                "Up/Down, PgUp/PgDn and Home/End scroll this help."
            } else {
                "Space, the arrows and Home/End act on a focused button or list instead \u{2014} press Escape to release it."
            };
            for part in [
                run.text_rect(last),
                run.node_rect("Close keyboard shortcuts"),
            ] {
                assert!(
                    rect.expand(1.0).contains_rect(part),
                    "{part:?} is cut off by {rect:?} in {size}"
                );
            }
            shown
        };
        let mut seen = std::collections::BTreeSet::new();
        for sweep in sweeps {
            seen.extend(sweep_forms(&sweep, &mut at));
        }
        let all = [
            (1, false),
            (1, true),
            (2, false),
            (2, true),
            (3, false),
            (3, true),
        ];
        assert!(seen.iter().eq(all.iter()), "only {seen:?} were seen");
    }
}
