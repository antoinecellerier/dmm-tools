//! The shortcut editor: the help modal's other body, where each action's
//! keys are chips to click and re-press.
//!
//! It changes `settings.keybindings` and nothing else: the keymap follows
//! the settings ([`App::sync_keymap`]) and the settings save themselves.
//! What a press means while the editor waits for one is decided in
//! [`App::handle_shortcut_editor_keys`], which runs ahead of every other
//! reader of the keyboard.

use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Key, Modifiers, RichText};

use super::App;
use super::controls::meter_buttons::{Buttons, MeterAction, is_shared};
use super::controls::remote::{split_corners, split_gap};
use super::global_keys::{self, Change, KeyState, Refusal};
use super::shortcut_help::{
    COLUMN_GAP, COLUMN_SECTIONS, SCREEN_MARGIN, TitleAction, columns_for, reset_action, scroll_by,
    title_row,
};
use super::shortcuts::{self, BoundKey, Chord, Shortcut, SideButton, Unbindable};
use super::toast::ERROR_GLYPH;
use crate::a11y::ResponseA11yExt;

/// Width of one column of groups; a narrow window gets less. At the default
/// density the longest name ("Toggle reference lines, and type the values",
/// 247 pt) fits its share on one line, beside a key as long as
/// `Ctrl+Shift+R` with its "×", the "+" and "↺" (170 pt); an action with
/// more keys wraps them. Two columns then fit a 940 pt window and three a
/// 1400 pt one.
const COLUMN_WIDTH: f32 = 430.0;

/// Narrower than this, an action's keys go under its name instead of
/// beside it.
const STACKED_BELOW: f32 = 420.0;

/// The share of the width the names' column takes when the keys are beside
/// it.
const LABEL_SHARE: f32 = 0.58;

/// What `meter:` ids start with in the settings.
const METER_PREFIX: &str = "meter:";

/// Which of an action's chips: one of its keys, or the "+" after them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Key(usize),
    Add,
}

/// One chip of the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Slot {
    pub(super) shortcut: Shortcut,
    pub(super) place: Place,
}

impl Slot {
    /// The key this chip replaces, or `None` for the one it adds.
    fn index(self) -> Option<usize> {
        match self.place {
            Place::Key(index) => Some(index),
            Place::Add => None,
        }
    }

    /// Fixed, not counted from the widgets drawn before it: the lines that
    /// come and go under the rows above would move it, and the chip that
    /// waits for a key has to keep the keyboard.
    fn id(self) -> egui::Id {
        egui::Id::unique(("shortcut_slot", self.shortcut.id(), self.index()))
    }
}

/// What the editor is in the middle of.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Editing {
    #[default]
    Resting,
    /// The "+" of `shortcut` was pressed where a key can be global, and its
    /// menu asks which kind of key to add.
    Choosing { shortcut: Shortcut },
    /// The next press is the key for `slot`, a global key if `global`.
    /// `refused` is the last press, when it was one no action may have.
    Capturing {
        slot: Slot,
        global: bool,
        refused: Option<(BoundKey, Unbindable)>,
    },
    /// `key` was pressed for `slot` and is `holder`'s: asked before it is
    /// taken.
    Conflict {
        slot: Slot,
        key: BoundKey,
        holder: Shortcut,
    },
}

/// The "+" menu's choices, in the order it lists them.
const KINDS: [bool; 2] = [false, true];

/// A widget owed the keyboard the next time it is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Target {
    Slot(Slot),
    /// A choice of the "+" menu, by its place in [`KINDS`].
    Kind(usize),
    /// The answer to a key in use that changes nothing.
    KeepKey,
    /// The title row's reset button, or Done while there is nothing to
    /// reset.
    ResetAll,
    Done,
}

/// What the editor measured of itself the last time it was drawn at rest.
/// The modal's width has to be set before anything is placed in it, so the
/// column count is chosen from these, as the help's is.
///
/// At rest only: a line that opens under a row while a key is waited for or
/// asked about makes its group taller, and a count that followed it would
/// move every row as the user starts to edit one. The count stays a
/// function of the window and of what the list holds, so resizing the
/// window mid-question still reflows it; the taller column scrolls.
pub(super) struct EditorLayout {
    /// Each group as tall as it was drawn. Zero until measured.
    group_heights: [f32; 3],
    /// What the modal is taller than its list by — the title, the
    /// instructions and the foot — in one, two and three columns: their
    /// text wraps less in a wider modal. Zero until measured in `room`.
    /// With the latest alone, a list that fits one column only under the
    /// shorter head of two would change columns every frame.
    chrome: [f32; 3],
    /// The room `chrome` was measured in.
    room: egui::Vec2,
    /// How many columns last frame was drawn in.
    columns: usize,
}

impl Default for EditorLayout {
    fn default() -> Self {
        Self {
            group_heights: [0.0; 3],
            chrome: [0.0; 3],
            room: egui::Vec2::ZERO,
            columns: 1,
        }
    }
}

impl EditorLayout {
    /// How many columns the groups take in `room`, the bar's width taken
    /// off it: the help's choice ([`columns_for`]), made for each count
    /// with the chrome that count is drawn with. A count not drawn yet is
    /// tried with the least chrome known: if that was too hopeful, drawing
    /// it once measures it, and the choice is then made on the facts.
    fn columns(&self, room: egui::Vec2, gap: egui::Vec2) -> usize {
        let least = self
            .chrome
            .iter()
            .copied()
            .filter(|chrome| *chrome > 0.0)
            .fold(f32::INFINITY, f32::min);
        let least = if least.is_finite() { least } else { 0.0 };
        let most = COLUMN_SECTIONS.len();
        (1..=most)
            .find(|&columns| {
                let chrome = match self.chrome[columns - 1] {
                    measured if measured > 0.0 => measured,
                    _ => least,
                };
                let room = room - egui::vec2(0.0, chrome);
                // No more than `columns`: these fit, or are all the width
                // holds.
                columns_for(self.group_heights, COLUMN_WIDTH, room, gap) <= columns
            })
            .unwrap_or(most)
    }
}

/// The editor's state while it shows.
#[derive(Default)]
pub(super) struct Editor {
    pub(super) state: Editing,
    pub(super) focus: Option<Target>,
    /// The key chip that had the keyboard when last drawn: the one Delete
    /// removes.
    focused: Option<Slot>,
    /// The choice of the "+" menu that had the keyboard when last drawn.
    focused_kind: Option<usize>,
    /// How tall the note under the list was drawn, the spacing above it
    /// included: the list gets what is left.
    footer_height: f32,
}

impl Editor {
    /// The editor as "Customize…" opens it.
    pub(super) fn opened() -> Self {
        Self {
            focus: Some(Target::Done),
            ..Self::default()
        }
    }
}

/// What a press meant to a waiting chip.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Captured {
    Cancel,
    /// The chord, and where on the keyboard its key was pressed, as the
    /// key that has that place on a US keyboard
    /// ([`egui::Event::Key::physical_key`]): on AZERTY `A` is pressed at
    /// `Q`. `None` where the system did not say, or said a place egui has
    /// no key for, and for what was no key's press: a side button, and the
    /// clipboard events that stand for Ctrl+C, X and V.
    Chord(Chord, Option<Key>),
}

/// The first key freshly pressed in this frame's input, as [`take_press`]
/// tells one: no repeat, and no modifier's own press.
fn fresh_key_press(ctx: &egui::Context) -> Option<Key> {
    ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if !is_modifier(*key) => Some(*key),
            _ => None,
        })
    })
}

/// Take what is left of the press of `key` that answered a waiting chip
/// out of this frame's input, its repeats and its release, and say whether
/// the key is still held.
///
/// That press named a key, cancelled the wait or was refused, and is done:
/// held on, it must not go on to press the action it was just given, the
/// answer to a question about it or, as Esc, the modal's close. A fresh
/// press of the key is another press and stays: its release was lost, as
/// one is when the window loses the focus, which also empties `keys_down`.
fn swallow_held(ctx: &egui::Context, key: Key) -> bool {
    ctx.input_mut(|i| {
        let mut over = false;
        i.events.retain(|event| match event {
            egui::Event::Key {
                key: k,
                pressed,
                repeat,
                ..
            } if *k == key && !over => {
                let fresh = *pressed && !*repeat;
                over = fresh || !*pressed;
                fresh
            }
            _ => true,
        });
        !over && i.keys_down.contains(&key)
    })
}

/// Whether `key` is one held for another: egui reports its press as a key
/// of its own, ahead of the key it is held for.
fn is_modifier(key: Key) -> bool {
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
    )
}

/// Take every key, and every press of the mouse's side buttons, out of
/// this frame's input, and say what the first fresh press was. The one
/// place an input becomes a binding: whatever else can be bound is read
/// here.
///
/// Releases and repeats go too: the Enter that started the wait is still
/// held, and none of it may reach a shortcut, the help's scrolling or the
/// modal's Esc. A modifier's own press is no key yet: the wait goes on
/// for the key it is held for. So do the clipboard events egui-winit makes
/// of Ctrl+C, X and V in place of their presses, which are answered as the
/// keys they were. Ctrl+V has three shapes there: the text pasted, an image
/// pasted, and nothing at all where the clipboard holds neither (an empty
/// one, or a Wayland selection of another kind). Its press is swallowed in
/// every case, so the V released with the command key still held, the one
/// event left, stands for it.
fn take_press(ctx: &egui::Context) -> Option<Captured> {
    ctx.input_mut(|i| {
        let mut first = None;
        i.events.retain(|event| {
            let command = |key| Some((Chord::new(Modifiers::COMMAND, key), None));
            let pressed = match event {
                egui::Event::Key {
                    key: Key::V,
                    pressed: false,
                    modifiers,
                    ..
                } if modifiers.command_only() => command(Key::V),
                egui::Event::Key { key, repeat, .. } => {
                    shortcuts::press_of(event).filter(|_| !*repeat && !is_modifier(*key))
                }
                egui::Event::Copy => command(Key::C),
                egui::Event::Cut => command(Key::X),
                egui::Event::Paste(_) | egui::Event::PasteImage(_) => command(Key::V),
                egui::Event::Text(_) => None,
                egui::Event::PointerButton { button, .. } if SideButton::of(*button).is_some() => {
                    shortcuts::press_of(event)
                }
                // A click, or anything else that presses no key.
                _ => return true,
            };
            first = first.or(pressed);
            false
        });
        first.map(|(chord, position)| {
            if chord == Chord::new(Modifiers::NONE, Key::Escape) {
                Captured::Cancel
            } else {
                Captured::Chord(chord, position)
            }
        })
    })
}

/// One key of a row.
struct KeyChip {
    /// The key as written.
    text: String,
    /// The key itself: what one chip is told from another by.
    chord: Chord,
    /// Whether it is none of the defaults.
    changed: bool,
    global: bool,
    /// The desktop's words for the key it holds in this one's place, which
    /// the chip then shows: the key that works.
    granted_as: Option<String>,
    /// What a click does where the key is the desktop's to pick and this
    /// session's desktop does pick: no key is waited for here.
    change: Option<Change>,
}

/// One action's row, as plain data: the modal's closure borrows nothing of
/// the app.
struct Row {
    shortcut: Shortcut,
    label: String,
    keys: Vec<KeyChip>,
    /// Whether the keys are not the defaults: the row then offers "↺".
    changed: bool,
    /// What there is to know about its global keys for as long as it
    /// holds: one that no other app receives any more, one the system does
    /// not hold.
    notes: Vec<String>,
}

struct Group {
    heading: String,
    caption: Option<String>,
    rows: Vec<Row>,
}

/// A saved `meter:` entry the meter group does not list.
struct OtherMeterKeys {
    id: String,
    command: String,
    keys: String,
}

/// What a click in the editor asked for, applied once the modal is drawn.
enum Act {
    /// Wait for `slot`'s key, a global one if the flag is set.
    Capture(Slot, bool),
    /// Give the action a global key of the desktop's choosing.
    AddDesktopKey(Shortcut),
    /// Have the desktop change the key it picked for `slot`.
    ChangeDesktopKey(Slot),
    /// Open the "+" menu of an action, or close the open one.
    Choose(Shortcut),
    CloseMenu,
    Remove(Slot),
    Reset(Shortcut),
    Replace,
    Cancel,
    AskResetAll,
    Forget(String),
    Done,
    Close,
}

/// The "×" joined to a key's chip: what it shows on hover and what a screen
/// reader calls it.
struct Joined<'a> {
    id: egui::Id,
    hover: &'a str,
    name: &'a str,
}

/// A button with an id of its own (`id` is its scope's), sized before it is
/// placed so that a wrapped row can move it to the next line whole.
fn fixed_button(ui: &mut egui::Ui, id: egui::Id, text: RichText, selected: bool) -> egui::Response {
    joined_button(ui, id, text, selected, None).0
}

/// [`fixed_button`] and, joined to its right as the remote row joins a
/// mode's exit to its button, a "×": the two wrap as one. The "×" is for the
/// pointer and no Tab stop: the keyboard has Delete on the chip itself, and
/// a stop a key would double the walk along a row.
fn joined_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: RichText,
    selected: bool,
    joined: Option<Joined<'_>>,
) -> (egui::Response, Option<egui::Response>) {
    let size_of = |ui: &egui::Ui, text: RichText| {
        egui::WidgetText::from(text)
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Button,
            )
            .size()
            + 2.0 * ui.spacing().button_padding
    };
    let least = ui.spacing().interact_size.y;
    let size = size_of(ui, text.clone()).max(egui::Vec2::splat(least));
    // U+00D7, as the title row's close button.
    let cross = RichText::new("\u{00D7}");
    // Finger-sized under Touch, as every glyph button.
    let cross_size = size_of(ui, cross.clone())
        .max(crate::app::Sizing::of(ui.ctx()).glyph())
        .max(egui::vec2(0.0, size.y));
    let gap = split_gap(ui);
    let whole = match joined {
        Some(_) => egui::vec2(size.x + gap + cross_size.x, size.y),
        None => size,
    };
    let (body_radius, cross_radius) = split_corners(ui, joined.is_some());
    ui.allocate_ui_with_layout(
        whole,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let button = ui
                .scope_builder(egui::UiBuilder::new().scope_id(id), |ui| {
                    ui.add(
                        egui::Button::new(text)
                            .selected(selected)
                            .corner_radius(body_radius)
                            .min_size(size),
                    )
                })
                .inner;
            let cross = joined.map(|joined| {
                ui.scope_builder(egui::UiBuilder::new().scope_id(joined.id), |ui| {
                    ui.add(
                        egui::Button::new(cross)
                            // Clicked, never focused.
                            .sense(egui::Sense::CLICK)
                            .corner_radius(cross_radius)
                            .min_size(cross_size),
                    )
                })
                .inner
                .on_hover_text(joined.hover)
                .a11y_label(joined.name)
            });
            (button, cross)
        },
    )
    .inner
}

/// A dashed frame around `rect`: the mark of the chip a Replace would take
/// the key from. A line style, so it does not rest on colour.
fn dashed_frame(ui: &egui::Ui, rect: egui::Rect) {
    let rect = rect.expand(2.0);
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    let stroke = egui::Stroke::new(2.0, ui.visuals().text_color());
    ui.painter()
        .extend(egui::Shape::dashed_line(&corners, stroke, 4.0, 3.0));
}

/// A line under a row that says what the editor is waiting for or why it
/// refused: a live region, so a screen reader says it when it appears.
fn inline_line(ui: &mut egui::Ui, text: RichText) {
    let line = ui.add(egui::Label::new(text).wrap());
    ui.ctx().accesskit_node_builder(line.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}

/// Width of the frame around a question, as a toast's.
const QUESTION_STROKE: f32 = 1.5;

/// A question the editor asks where it arose — a key that is another
/// action's — as a block of its own: a frame in the warning colour and the
/// warning glyph, so that it does not rest on colour, around the question
/// in the text's own colour and its `answers`. The app's other questions
/// are prompts, the reset's too; one over this row would hide the key the
/// question is about, which is marked beside it. The answer that changes
/// nothing comes first and has the keyboard.
fn question_block(
    ui: &mut egui::Ui,
    warning: egui::Color32,
    question: &str,
    answers: impl FnOnce(&mut egui::Ui),
) {
    framed_block(ui, warning, |ui| {
        inline_line(ui, RichText::new(question).strong());
        let line = ui.spacing().interact_size.y;
        let wrapped = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
        let width = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(width, line), wrapped, answers);
    });
}

/// Something a row's global key calls for the user to know, for as long as
/// it holds: the question's frame and glyph around a statement, with
/// nothing to answer.
fn note_block(ui: &mut egui::Ui, warning: egui::Color32, note: &str) {
    framed_block(ui, warning, |ui| inline_line(ui, RichText::new(note)));
}

/// A frame in the warning colour with the warning glyph, around `body`.
fn framed_block(ui: &mut egui::Ui, warning: egui::Color32, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(QUESTION_STROKE, warning))
        .corner_radius(ui.visuals().widgets.noninteractive.corner_radius)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(ERROR_GLYPH).color(warning));
                ui.vertical(body);
            });
        });
}

/// Why the key written as `key`, whose chord is `chord`, was refused, as
/// the line under the row says it.
fn refusal_text(l10n: &Localizer, key: &str, chord: Chord, why: Unbindable) -> String {
    match why {
        Unbindable::Navigation if chord.key() == Some(Key::Tab) => {
            tr!(l10n, "shortcuts-edit-refused-tab", key = key)
        }
        Unbindable::Navigation => tr!(l10n, "shortcuts-edit-refused-enter", key = key),
        Unbindable::TextEditing => tr!(l10n, "shortcuts-edit-refused-text", key = key),
        Unbindable::Fixed(Shortcut::Quit) => tr!(l10n, "shortcuts-edit-refused-quit", key = key),
        Unbindable::Fixed(Shortcut::Close) => tr!(l10n, "shortcuts-edit-refused-close", key = key),
        Unbindable::Fixed(Shortcut::Minimize) => {
            tr!(l10n, "shortcuts-edit-refused-minimize", key = key)
        }
        // The zoom keys are the only other fixed ones.
        Unbindable::Fixed(_) => tr!(l10n, "shortcuts-edit-refused-zoom", key = key),
        Unbindable::SideButtonGlobal => tr!(l10n, "shortcuts-edit-refused-global", key = key),
    }
    .into_owned()
}

/// What drawing a row needs of the editor around it.
struct RowContext<'a> {
    l10n: &'a Localizer,
    state: Editing,
    focus: Option<Target>,
    /// The key a conflict is about, as written.
    pressed: Option<&'a str>,
    /// The line to show under the row the state is about.
    conflict: Option<&'a str>,
    refusal: Option<&'a str>,
    /// The theme's warning colour, for a question's frame and glyph.
    warning: egui::Color32,
    /// Whether "+" asks which kind of key to add: where a key can be
    /// global.
    kinds: bool,
    /// Whether a global key is the desktop's to pick: adding one waits for
    /// no key here.
    desktop_picks: bool,
}

/// What a drawn row reports back.
#[derive(Default)]
struct RowOutcome {
    act: Option<Act>,
    /// The key chip that has the keyboard.
    focused: Option<Slot>,
    /// The choice of the "+" menu that has the keyboard.
    focused_kind: Option<usize>,
    /// Whether the widget [`RowContext::focus`] names was drawn and given
    /// the keyboard.
    took_focus: bool,
}

/// One action: its name, its keys as chips, "+", and "↺" while they are not
/// the defaults; then the line its state calls for.
fn row(ui: &mut egui::Ui, context: &RowContext<'_>, row: &Row, out: &mut RowOutcome) {
    let l10n = context.l10n;
    let label = row.label.as_str();
    let (waiting, losing) = match context.state {
        Editing::Capturing { slot, .. } if slot.shortcut == row.shortcut => (Some(slot), None),
        Editing::Conflict { slot, .. } if slot.shortcut == row.shortcut => (Some(slot), None),
        Editing::Conflict { key, holder, .. } if holder == row.shortcut => (None, Some(key.chord)),
        _ => (None, None),
    };
    let choosing = context.state
        == Editing::Choosing {
            shortcut: row.shortcut,
        };
    let capturing = matches!(context.state, Editing::Capturing { .. });
    let mut chips = |ui: &mut egui::Ui| {
        let mut chip = |ui: &mut egui::Ui,
                        slot: Slot,
                        text: RichText,
                        hover: &str,
                        name: &str,
                        remove: Option<&str>,
                        click: Act| {
            let pressing = waiting == Some(slot);
            let text = match context.pressed {
                // The key that was pressed for it, while the question of
                // taking it stands.
                Some(pressed) if pressing => RichText::new(pressed).monospace(),
                None if pressing => RichText::new(tr!(l10n, "shortcuts-edit-press")),
                _ => text,
            };
            let name = if pressing && capturing {
                tr!(l10n, "shortcuts-edit-press.a11y", action = label).into_owned()
            } else {
                name.to_owned()
            };
            // No "×" on the chip that waits for its key or its answer.
            let remove_hover = tr!(l10n, "shortcuts-edit-remove.hover");
            let joined = remove.filter(|_| !pressing).map(|name| Joined {
                id: egui::Id::unique(("shortcut_remove", slot.shortcut.id(), slot.index())),
                hover: &remove_hover,
                name,
            });
            let (chip, cross) = joined_button(ui, slot.id(), text, pressing, joined);
            let chip = chip.on_hover_text(hover).a11y_label(&name);
            // The key with its "×", for the frame that marks the two.
            let mut whole = chip.rect;
            if let Some(cross) = cross {
                whole = whole.union(cross.rect);
                if cross.clicked() {
                    out.act = Some(Act::Remove(slot));
                }
            }
            // Held here for as long as the chip waits: `Focus::begin_pass`
            // drops the focus on Esc before the press can be taken back.
            if (pressing && capturing) || context.focus == Some(Target::Slot(slot)) {
                chip.request_focus();
                out.took_focus |= context.focus == Some(Target::Slot(slot));
            }
            if chip.gained_focus() {
                chip.scroll_to_me(None);
            }
            if chip.has_focus() && matches!(slot.place, Place::Key(_)) {
                out.focused = Some(slot);
            }
            if chip.clicked() {
                out.act = Some(click);
            }
            whole
        };
        for (index, key) in row.keys.iter().enumerate() {
            let slot = Slot {
                shortcut: row.shortcut,
                place: Place::Key(index),
            };
            // A global key under its mark: a sign, so that it does not
            // rest on colour, which the hover and the name spell out.
            let key_text = key.granted_as.as_deref().unwrap_or(&key.text);
            let shown = if key.global {
                global_keys::marked(key_text)
            } else {
                key_text.to_owned()
            };
            let mut text = RichText::new(shown).monospace();
            // The app has no bold face: a changed key is underlined as
            // well as drawn in the strong colour.
            if key.changed {
                text = text.strong().underline();
            }
            let (name, hover) = if key.change == Some(Change::Settings) {
                (
                    tr!(
                        l10n,
                        "shortcuts-edit-desktop-key.a11y",
                        action = label,
                        key = key_text
                    ),
                    tr!(l10n, "shortcuts-edit-desktop-key.hover"),
                )
            } else if key.change == Some(Change::AskAgain) {
                (
                    tr!(
                        l10n,
                        "shortcuts-edit-desktop-key-ask.a11y",
                        action = label,
                        key = key_text
                    ),
                    tr!(l10n, "shortcuts-edit-desktop-key-ask.hover"),
                )
            } else if key.global {
                (
                    tr!(
                        l10n,
                        "shortcuts-edit-global-key.a11y",
                        action = label,
                        key = key_text
                    ),
                    tr!(l10n, "shortcuts-edit-global-key.hover"),
                )
            } else {
                (
                    tr!(
                        l10n,
                        "shortcuts-edit-key.a11y",
                        action = label,
                        key = key_text
                    ),
                    tr!(l10n, "shortcuts-edit-key.hover"),
                )
            };
            let remove = tr!(
                l10n,
                "shortcuts-edit-remove.a11y",
                action = label,
                key = key_text
            );
            // Changed, a key stays the kind it is.
            let click = match key.change {
                Some(_) => Act::ChangeDesktopKey(slot),
                None => Act::Capture(slot, key.global),
            };
            let chip = chip(ui, slot, text, &hover, &name, Some(&remove), click);
            if losing == Some(key.chord) {
                dashed_frame(ui, chip);
            }
        }
        let add = Slot {
            shortcut: row.shortcut,
            place: Place::Add,
        };
        let name = tr!(l10n, "shortcuts-edit-add.a11y", action = label);
        let hover = tr!(l10n, "shortcuts-edit-add.hover");
        let click = if context.kinds {
            Act::Choose(row.shortcut)
        } else {
            Act::Capture(add, false)
        };
        let plus = chip(ui, add, RichText::new("+"), &hover, &name, None, click);
        if choosing {
            kind_menu(ui, context, add, plus, out);
        }
        if row.changed {
            let id = egui::Id::unique(("shortcut_reset", row.shortcut.id()));
            // At the row's end where the line has the room, else next in
            // the run.
            let width = ui.spacing().interact_size.y + ui.spacing().item_spacing.x;
            let room = ui.available_size_before_wrap().x - width - 1.0;
            if room > 0.0 {
                ui.add_space(room);
            }
            let reset = fixed_button(ui, id, RichText::new("\u{21BA}"), false)
                .on_hover_text(tr!(l10n, "shortcuts-edit-reset.hover"))
                .a11y_label(&tr!(l10n, "shortcuts-edit-reset.a11y", action = label));
            if reset.gained_focus() {
                reset.scroll_to_me(None);
            }
            if reset.clicked() {
                out.act = Some(Act::Reset(row.shortcut));
            }
        }
    };
    let wrapped = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
    let width = ui.available_width();
    let line = ui.spacing().interact_size.y;
    if width < STACKED_BELOW {
        ui.add(egui::Label::new(label).wrap());
        ui.allocate_ui_with_layout(egui::vec2(width, line), wrapped, |ui| {
            ui.set_width(width);
            chips(ui);
        });
    } else {
        ui.horizontal_top(|ui| {
            let label_width = (width * LABEL_SHARE).floor();
            ui.allocate_ui_with_layout(
                egui::vec2(label_width, line),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(label_width);
                    // On the chips' text line, not above it.
                    let text = ui.text_style_height(&egui::TextStyle::Body);
                    ui.add_space(((line - text) / 2.0).max(0.0));
                    ui.add(egui::Label::new(label).wrap());
                },
            );
            let rest = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(rest, line), wrapped, |ui| {
                ui.set_width(rest);
                chips(ui);
            });
        });
    }
    for note in &row.notes {
        note_block(ui, context.warning, note);
    }
    if waiting.is_none() {
        return;
    }
    match context.state {
        Editing::Capturing { global, .. } => {
            // Told, not asked: the warning's glyph and colour without the
            // frame a question has.
            if let Some(refusal) = context.refusal {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(ERROR_GLYPH).color(context.warning));
                    inline_line(ui, RichText::new(refusal).color(context.warning));
                });
            }
            let weak = ui.visuals().weak_text_color();
            let waiting = if global {
                tr!(l10n, "shortcuts-edit-capture-global")
            } else {
                tr!(l10n, "shortcuts-edit-capture")
            };
            inline_line(ui, RichText::new(waiting).color(weak));
        }
        Editing::Conflict { .. } => {
            let question = context.conflict.unwrap_or_default();
            question_block(ui, context.warning, question, |ui| {
                let id = egui::Id::unique("shortcut_replace_cancel");
                let text = RichText::new(tr!(l10n, "shortcuts-edit-cancel"));
                let cancel = fixed_button(ui, id, text, false);
                if context.focus == Some(Target::KeepKey) {
                    cancel.request_focus();
                    out.took_focus = true;
                }
                if cancel.clicked() {
                    out.act = Some(Act::Cancel);
                }
                let id = egui::Id::unique("shortcut_replace");
                let text = RichText::new(tr!(l10n, "shortcuts-edit-replace"));
                let replace = fixed_button(ui, id, text, false);
                // The whole question in view, its last button being its
                // lowest part.
                if context.focus == Some(Target::KeepKey) {
                    replace.scroll_to_me(None);
                }
                if replace.clicked() {
                    out.act = Some(Act::Replace);
                }
            });
        }
        Editing::Resting | Editing::Choosing { .. } => {}
    }
}

/// The menu "+" opens where a key can be global: which kind of key to add.
/// A popup under the "+" (`plus`), above the modal's layer, so its
/// choices take the keyboard; the keys that move in it and leave it are
/// [`App::handle_shortcut_editor_keys`]'s.
fn kind_menu(
    ui: &egui::Ui,
    context: &RowContext<'_>,
    add: Slot,
    plus: egui::Rect,
    out: &mut RowOutcome,
) {
    let l10n = context.l10n;
    let id = egui::Id::unique("shortcut_add_menu");
    let anchor = egui::PopupAnchor::ParentRect(plus);
    let shown = egui::Popup::new(id, ui.ctx().clone(), anchor, ui.layer_id())
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .show(|ui| {
            for (place, global) in KINDS.into_iter().enumerate() {
                let text = if global {
                    tr!(l10n, "shortcuts-edit-add-global")
                } else {
                    tr!(l10n, "shortcuts-edit-add-key")
                };
                let hover = if global && context.desktop_picks {
                    tr!(l10n, "shortcuts-edit-add-desktop.hover")
                } else if global {
                    tr!(l10n, "shortcuts-edit-add-global.hover")
                } else {
                    tr!(l10n, "shortcuts-edit-add-key.hover")
                };
                let id = egui::Id::unique(("shortcut_add_kind", place));
                // As wide as the menu, both of them: the layout's doing.
                let choice = ui
                    .scope_builder(egui::UiBuilder::new().scope_id(id), |ui| {
                        ui.add(egui::Button::new(text))
                    })
                    .inner
                    .on_hover_text(hover);
                if context.focus == Some(Target::Kind(place)) {
                    choice.request_focus();
                    out.took_focus = true;
                }
                if choice.has_focus() {
                    out.focused_kind = Some(place);
                }
                if choice.clicked() {
                    out.act = Some(if global && context.desktop_picks {
                        Act::AddDesktopKey(add.shortcut)
                    } else {
                        Act::Capture(add, global)
                    });
                }
            }
        });
    // A click anywhere else is the user going elsewhere.
    if out.act.is_none() && shown.is_some_and(|shown| shown.response.should_close()) {
        out.act = Some(Act::CloseMenu);
    }
}

impl App {
    /// Whether the help modal shows the editor.
    fn editor_open(&self) -> bool {
        self.shortcut_help.open && self.shortcut_help.editor.is_some()
    }

    /// Whether the editor is waiting for the key to give an action: every
    /// press is then that key, one the system holds for us included.
    pub(super) fn shortcut_editor_waits(&self) -> bool {
        let editor = self.shortcut_help.editor.as_ref();
        self.editor_open()
            && editor.is_some_and(|editor| matches!(editor.state, Editing::Capturing { .. }))
    }

    /// The editor's share of the keyboard, taken before anything else
    /// reads it.
    ///
    /// Called first of the key handlers, ahead of
    /// [`App::handle_keyboard_shortcuts`]: while a chip waits for its key,
    /// every press is that key — Ctrl+Q must not quit, an arrow must not
    /// scroll the list and Esc must not close the modal — so the events are
    /// taken out of the frame's input here. egui has acted on some of them
    /// already (`Focus::begin_pass` moves the focus on Tab and the arrows
    /// and drops it on Esc): the move is cancelled here, and the waiting
    /// chip asks for the focus again when it is drawn.
    pub(super) fn handle_shortcut_editor_keys(&mut self, ctx: &egui::Context) {
        // Whatever the editor is doing by now, or whether it is still
        // open: the key is held until it is let go.
        if let Some(key) = self.shortcut_help.captured_key
            && !swallow_held(ctx, key)
        {
            self.shortcut_help.captured_key = None;
        }
        // Under the reset prompt the editor is out of reach: Delete must
        // not remove the key that had the focus before the prompt took it.
        if !self.editor_open() || self.reset_prompt_open() {
            return;
        }
        self.sync_keymap(ctx);
        let Some(editor) = self.shortcut_help.editor.as_mut() else {
            return;
        };
        // The press a waiting chip is answered with is over once it has
        // answered: what follows of it is swallowed from the next frame on.
        if matches!(editor.state, Editing::Capturing { .. })
            && let Some(key) = fresh_key_press(ctx)
        {
            self.shortcut_help.captured_key = Some(key);
        }
        let escaped =
            |ctx: &egui::Context| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        match editor.state {
            // The menu's keys, as a list's: the arrows move between its
            // choices, Esc and Tab leave it for the "+" that opened it, and
            // Enter or Space presses the choice that has the keyboard.
            Editing::Choosing { shortcut } => {
                let add = Target::Slot(Slot {
                    shortcut,
                    place: Place::Add,
                });
                let (leave, step) = ctx.input_mut(|i| {
                    let leave = i.consume_key(Modifiers::NONE, Key::Escape)
                        | i.consume_key(Modifiers::SHIFT, Key::Tab)
                        | i.consume_key(Modifiers::NONE, Key::Tab);
                    let down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
                    let up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
                    (leave, isize::from(down) - isize::from(up))
                });
                // egui has moved the focus on Tab and the arrows already.
                if leave || step != 0 {
                    ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                }
                if leave {
                    editor.state = Editing::Resting;
                    editor.focus = Some(add);
                } else if step != 0 {
                    let last = KINDS.len() - 1;
                    let at = editor.focused_kind.unwrap_or(0);
                    editor.focus = Some(Target::Kind(at.saturating_add_signed(step).min(last)));
                }
            }
            Editing::Capturing { slot, global, .. } => {
                // A click anywhere is the user going elsewhere; what it
                // lands on acts on it as usual. A side button clicks
                // nothing: its press is the key being given.
                let clicked = ctx.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::PointerButton {
                                button,
                                pressed: true,
                                ..
                            } if SideButton::of(*button).is_none()
                        )
                    })
                });
                if clicked {
                    editor.state = Editing::Resting;
                    return;
                }
                // A key pressed with Super held is given with it.
                shortcuts::mark_presses_with_super(ctx);
                let pressed = take_press(ctx);
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                match pressed {
                    None => {}
                    Some(Captured::Cancel) => {
                        editor.state = Editing::Resting;
                        editor.focus = Some(Target::Slot(slot));
                    }
                    Some(Captured::Chord(chord, position)) => {
                        let key = if global {
                            BoundKey::global_at(chord, position)
                        } else {
                            BoundKey::window_at(chord, position)
                        };
                        self.capture(ctx, slot, key);
                    }
                }
            }
            // Esc answers the question instead of closing the modal under
            // it.
            Editing::Conflict { slot, .. } => {
                if escaped(ctx) {
                    editor.state = Editing::Resting;
                    editor.focus = Some(Target::Slot(slot));
                }
            }
            // Here and not where the chip is drawn: a key the user gave an
            // action would be that action's by then.
            Editing::Resting => {
                let Some(slot) = editor.focused else {
                    return;
                };
                let delete = ctx.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Delete)
                        | i.consume_key(Modifiers::NONE, Key::Backspace)
                });
                if delete {
                    self.remove_key(ctx, slot);
                }
            }
        }
    }

    /// Take `slot`'s key from its action and leave the keyboard on the row:
    /// on the key that took its place, or the "+" after the last one.
    fn remove_key(&mut self, ctx: &egui::Context, slot: Slot) {
        let Place::Key(index) = slot.place else {
            return;
        };
        let left = self
            .keymap
            .bound_keys(slot.shortcut)
            .len()
            .saturating_sub(1);
        shortcuts::remove(
            &mut self.settings.keybindings,
            &self.keymap,
            slot.shortcut,
            index,
        );
        let place = if index < left {
            Place::Key(index)
        } else {
            Place::Add
        };
        if let Some(editor) = self.shortcut_help.editor.as_mut() {
            editor.state = Editing::Resting;
            editor.focus = Some(Target::Slot(Slot { place, ..slot }));
        }
        self.sync_keymap(ctx);
    }

    /// The user turned `shortcut`'s key of the desktop's choosing down
    /// (`GlobalKeys::take_turned_down`): take it from the settings and say
    /// so. In an open editor the keyboard goes to the row's "+".
    pub(super) fn drop_turned_down_key(
        &mut self,
        ctx: &egui::Context,
        shortcut: Shortcut,
        chord: Chord,
    ) {
        let keys = self.keymap.bound_keys(shortcut);
        let Some(index) = keys.iter().position(|key| key.chord == chord) else {
            return;
        };
        shortcuts::remove(
            &mut self.settings.keybindings,
            &self.keymap,
            shortcut,
            index,
        );
        // The chip that had the keyboard since the key was added is gone:
        // the row's "+" takes it, unless a key is being waited for.
        if let Some(editor) = self.shortcut_help.editor.as_mut()
            && editor.state == Editing::Resting
        {
            let place = Place::Add;
            editor.focus = Some(Target::Slot(Slot { shortcut, place }));
        }
        self.sync_keymap(ctx);
        let action = self.shortcut_label(shortcut);
        let dropped = tr!(
            self.l10n,
            "shortcuts-edit-desktop-turned-down",
            action = action
        );
        self.toasts.push(crate::app::Toast::info(dropped));
    }

    /// `key` was pressed for `slot`: bind it, ask before taking it from
    /// another action, or say why nobody may have it.
    fn capture(&mut self, ctx: &egui::Context, slot: Slot, key: BoundKey) {
        let key = BoundKey {
            chord: key.chord.normalised(self.keymap.is_mac()),
            ..key
        };
        let Some(editor) = self.shortcut_help.editor.as_mut() else {
            return;
        };
        if let Some(why) = self.keymap.unbindable(key) {
            // Still waiting: the next press may be one that can be bound.
            editor.state = Editing::Capturing {
                slot,
                global: key.global,
                refused: Some((key, why)),
            };
            return;
        }
        match self.keymap.holder(key.chord) {
            Some(holder) if holder != slot.shortcut => {
                editor.state = Editing::Conflict { slot, key, holder };
                editor.focus = Some(Target::KeepKey);
            }
            _ => self.assign(ctx, slot, key),
        }
    }

    /// Save `key` as `slot`'s and leave the keyboard on that chip.
    fn assign(&mut self, ctx: &egui::Context, slot: Slot, key: BoundKey) {
        shortcuts::assign(
            &mut self.settings.keybindings,
            &self.keymap,
            slot.shortcut,
            slot.index(),
            key,
        );
        self.sync_keymap(ctx);
        if let Some(editor) = self.shortcut_help.editor.as_mut() {
            editor.state = Editing::Resting;
            editor.focus = Some(Target::Slot(slot));
        }
    }

    /// Give `shortcut` a global key of the desktop's choosing, which is
    /// asked at once, and leave the keyboard on its chip. An action has one
    /// at most: asked for again, the one it has takes the keyboard.
    fn add_desktop_key(&mut self, ctx: &egui::Context, shortcut: Shortcut) {
        // A key of its own, which the desktop has never been asked for:
        // one it remembers is given again without a word to the user.
        let key = BoundKey::desktops_added(shortcut);
        shortcuts::assign(
            &mut self.settings.keybindings,
            &self.keymap,
            shortcut,
            None,
            key,
        );
        self.sync_keymap(ctx);
        let keys = self.keymap.bound_keys(shortcut);
        let place = match keys.iter().position(|own| own.is_desktops()) {
            Some(index) => Place::Key(index),
            None => Place::Add,
        };
        if let Some(editor) = self.shortcut_help.editor.as_mut() {
            editor.state = Editing::Resting;
            editor.focus = Some(Target::Slot(Slot { shortcut, place }));
        }
    }

    /// Whether any action of this build, a button of any meter included,
    /// has other keys than its defaults: whether there is anything for the
    /// reset to do. A saved id no action answers to is not one.
    pub(super) fn shortcuts_changed(&self) -> bool {
        Shortcut::editable_general(cfg!(target_os = "android"))
            .chain(Shortcut::editable_graph())
            .chain(
                MeterAction::all()
                    .iter()
                    .map(|action| Shortcut::Meter(*action)),
            )
            .any(|shortcut| self.keymap.bound_keys(shortcut) != self.keymap.default_keys(shortcut))
    }

    fn editor_row(&self, ctx: &egui::Context, shortcut: Shortcut, label: String) -> Row {
        let keys = self.keymap.bound_keys(shortcut);
        let defaults = self.keymap.default_keys(shortcut);
        Row {
            shortcut,
            label,
            keys: keys
                .iter()
                .map(|key| KeyChip {
                    text: self.keymap.render(ctx, &self.l10n, *key),
                    chord: key.chord,
                    changed: !defaults.contains(key),
                    global: key.global,
                    granted_as: self
                        .global_keys
                        .granted_as(key.chord)
                        .filter(|_| key.global)
                        .map(str::to_owned),
                    change: self
                        .global_keys
                        .change_of(key.chord)
                        .filter(|_| key.is_desktops()),
                })
                .collect(),
            changed: keys != defaults,
            notes: keys
                .iter()
                .filter(|key| key.global)
                .filter_map(|key| self.global_key_note(ctx, key.chord))
                .collect(),
        }
    }

    /// What the user has to know about the global key `chord`, if
    /// anything. Held, a key that types is no other app's any more: said,
    /// not refused, since a key nothing else uses is the user's to judge;
    /// and a key the desktop put in its place is not the one that was
    /// pressed for it. Not held, it is a key of this window's alone, or of
    /// another app's altogether, which the mark on it does not say.
    fn global_key_note(&self, ctx: &egui::Context, chord: Chord) -> Option<String> {
        let l10n = &self.l10n;
        if chord.is_desktops() {
            return self.desktop_key_note(chord);
        }
        let key = self.keymap.render(ctx, l10n, self.keymap.bound(chord));
        let key = key.as_str();
        let granted = self.global_keys.granted_as(chord);
        let note = match self.global_keys.state(chord)? {
            KeyState::Held if granted.is_some() => {
                let granted = granted.unwrap_or_default();
                tr!(
                    l10n,
                    "shortcuts-edit-global-granted-as",
                    key = key,
                    granted = granted
                )
            }
            KeyState::Held if chord.types(self.keymap.is_mac()) => {
                tr!(l10n, "shortcuts-edit-global-typing", key = key)
            }
            KeyState::Held => return None,
            KeyState::Pending => tr!(l10n, "shortcuts-edit-global-pending", key = key),
            KeyState::Refused(Refusal::Denied) => {
                tr!(l10n, "shortcuts-edit-global-denied", key = key)
            }
            KeyState::Refused(Refusal::Taken) => {
                tr!(l10n, "shortcuts-edit-global-taken", key = key)
            }
            KeyState::Refused(Refusal::NoSuchKey) => {
                tr!(l10n, "shortcuts-edit-global-no-key", key = key)
            }
            KeyState::Refused(Refusal::Failed) => {
                tr!(l10n, "shortcuts-edit-global-failed", key = key)
            }
            KeyState::Unsupported => tr!(l10n, "shortcuts-edit-global-unsupported", key = key),
        };
        Some(note.into_owned())
    }

    /// The same for a global key of the desktop's choosing, which has no
    /// key to name: where the desktop is with it, or that this session has
    /// no desktop that picks one. It types nothing the app knows of, so it
    /// is never warned of as a key that does.
    fn desktop_key_note(&self, chord: Chord) -> Option<String> {
        let l10n = &self.l10n;
        let note = match self.global_keys.state(chord)? {
            KeyState::Unsupported => tr!(l10n, "shortcuts-edit-desktop-unsupported"),
            _ if !self.global_keys.desktop_picks() => {
                tr!(l10n, "shortcuts-edit-desktop-needs-key")
            }
            KeyState::Held => return None,
            KeyState::Pending => tr!(l10n, "shortcuts-edit-desktop-pending"),
            KeyState::Refused(Refusal::Denied) => tr!(l10n, "shortcuts-edit-desktop-denied"),
            KeyState::Refused(_) => tr!(l10n, "shortcuts-edit-desktop-failed"),
        };
        Some(note.into_owned())
    }

    /// The meter's buttons the editor lists: those of the meter the session
    /// is about ([`App::named_meter`]), or the shared ones while there is
    /// none.
    fn editor_meter_actions(&self) -> Vec<MeterAction> {
        let meter = self.named_meter();
        MeterAction::all()
            .iter()
            .copied()
            .filter(|action| match &meter {
                Some(buttons) => buttons.find(action.command()).is_some(),
                None => is_shared(action.command()),
            })
            .collect()
    }

    /// The heading of the meter's buttons, in the editor and in the help:
    /// with the meter they are named for, by the name the session calls
    /// it, once there is one.
    pub(super) fn meter_heading(&self) -> String {
        let l10n = &self.l10n;
        match self
            .active_listing()
            .filter(|_| self.named_meter().is_some())
        {
            Some(listing) => {
                let model = l10n.label(TextKind::Model, listing.display_name());
                tr!(l10n, "shortcuts-edit-meter", model = &*model).into_owned()
            }
            None => tr!(l10n, "shortcuts-edit-meter-any").into_owned(),
        }
    }

    fn editor_groups(&self, ctx: &egui::Context) -> Vec<Group> {
        let l10n = &self.l10n;
        let rows = |shortcuts: &mut dyn Iterator<Item = Shortcut>| {
            shortcuts
                .map(|s| self.editor_row(ctx, s, self.shortcut_label(s)))
                .collect()
        };
        let meter = self.named_meter();
        let heading = self.meter_heading();
        let caption = if meter.is_some() {
            tr!(l10n, "shortcuts-edit-meter-caption")
        } else {
            tr!(l10n, "shortcuts-edit-meter-any-caption")
        };
        let buttons = meter.unwrap_or(Buttons::GENERIC);
        vec![
            Group {
                heading: tr!(l10n, "shortcuts-general").into_owned(),
                caption: None,
                rows: rows(&mut Shortcut::editable_general(cfg!(target_os = "android"))),
            },
            Group {
                heading: tr!(l10n, "shortcuts-edit-graph").into_owned(),
                caption: None,
                rows: rows(&mut Shortcut::editable_graph()),
            },
            Group {
                heading,
                caption: Some(caption.into_owned()),
                // By the word on the button alone: the heading says whose
                // it is.
                rows: self
                    .editor_meter_actions()
                    .into_iter()
                    .map(|action| {
                        let label = buttons.name(l10n, action.command()).into_owned();
                        self.editor_row(ctx, Shortcut::Meter(action), label)
                    })
                    .collect(),
            },
        ]
    }

    /// The saved `meter:` keys the meter group has no row for: another
    /// model's, or a button no model of this build has.
    fn other_meter_keys(&self, ctx: &egui::Context) -> Vec<OtherMeterKeys> {
        let listed = self.editor_meter_actions();
        self.settings
            .keybindings
            .iter()
            .filter(|(_, keys)| !keys.is_empty())
            .filter_map(|(id, keys)| {
                let command = id.strip_prefix(METER_PREFIX)?;
                if listed.iter().any(|action| action.id() == id) {
                    return None;
                }
                let keys: Vec<_> = keys
                    .iter()
                    .map(|text| match BoundKey::parse(text) {
                        _ if BoundKey::names_the_desktops(text) => {
                            let key = tr!(self.l10n, "shortcuts-key-desktop");
                            global_keys::marked(&key)
                        }
                        Some(key) => {
                            let written = self.keymap.render(ctx, &self.l10n, key);
                            if key.global {
                                global_keys::marked(&written)
                            } else {
                                written
                            }
                        }
                        None => text.clone(),
                    })
                    .collect();
                Some(OtherMeterKeys {
                    id: id.clone(),
                    command: command.to_owned(),
                    keys: keys.join(" / "),
                })
            })
            .collect()
    }

    /// The help modal with the editor for a body. The same modal, by its
    /// id: the swap keeps its place on screen and its hold on the focus.
    pub(super) fn show_shortcut_editor(&mut self, ctx: &egui::Context) {
        self.sync_keymap(ctx);
        let groups = self.editor_groups(ctx);
        let others = self.other_meter_keys(ctx);
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let changed = self.shortcuts_changed();
        let warning = self
            .settings
            .theme_colors(ctx.global_style().visuals.dark_mode)
            .status_warning();
        let Some(editor) = self.shortcut_help.editor.as_ref() else {
            return;
        };
        let (state, focus, footer) = (editor.state, editor.focus, editor.footer_height);
        // The reset button's place in the focus is Done's while it is gone:
        // after the reset, which leaves nothing to reset.
        let focus = match focus {
            Some(Target::ResetAll) if !changed => Some(Target::Done),
            focus => focus,
        };
        let pressed = match state {
            Editing::Conflict { key, .. } => Some(self.keymap.render(ctx, l10n, key)),
            _ => None,
        };
        let conflict = match (state, &pressed) {
            (Editing::Conflict { holder, .. }, Some(key)) => Some(
                tr!(
                    l10n,
                    "shortcuts-edit-conflict",
                    key = key.as_str(),
                    action = self.shortcut_label(holder).as_str()
                )
                .into_owned(),
            ),
            _ => None,
        };
        let refusal = match state {
            Editing::Capturing {
                refused: Some((key, why)),
                ..
            } => {
                let written = self.keymap.render(ctx, l10n, key);
                Some(refusal_text(l10n, &written, key.chord, why))
            }
            _ => None,
        };
        let context = RowContext {
            l10n,
            state,
            focus,
            pressed: pressed.as_deref(),
            conflict: conflict.as_deref(),
            refusal: refusal.as_deref(),
            warning,
            kinds: self.global_keys.supported(),
            desktop_picks: self.global_keys.desktop_picks(),
        };
        let scroll = std::mem::take(&mut self.shortcut_help.scroll);

        // Measured against the screen, as the help is: inside a modal the
        // available size is last frame's.
        let screen = ctx.content_rect();
        let style = ctx.global_style();
        let margins = egui::Frame::popup(&style).total_margin().sum();
        let room = egui::vec2(
            screen.width() - margins.x - SCREEN_MARGIN,
            screen.height() - margins.y - SCREEN_MARGIN,
        );
        let spacing = style.spacing.item_spacing;
        // The bar floats over the list's edge: the columns stay clear of it.
        let bar = style.spacing.scroll.bar_width + style.spacing.scroll.bar_inner_margin;
        let group_gap = spacing.y * 2.0;
        let gap = spacing + egui::vec2(COLUMN_GAP, group_gap);
        // Chosen before the modal opens, from what the editor last measured
        // at rest: see `EditorLayout`.
        let layout = &mut self.shortcut_help.editor_layout;
        let columns = layout.columns(room - egui::vec2(bar, 0.0), gap);
        if columns != layout.columns {
            layout.columns = columns;
            // The modal widens from last frame's left edge, off centre: not
            // a frame to show, as in the help.
            ctx.request_discard("shortcut editor columns");
            ctx.request_repaint();
        }
        let column_width = COLUMN_WIDTH.min(room.x - bar).max(0.0);
        let n = columns as f32;
        let width = n * column_width + (n - 1.0) * gap.x + bar;
        let mut out = RowOutcome::default();
        let mut footer_height = None;
        let mut measured = None;
        let modal = egui::Modal::new(egui::Id::unique("shortcut_help_modal")).show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_height(room.y);
            let (done, done_hover) = (
                tr!(l10n, "shortcuts-edit-done"),
                tr!(l10n, "shortcuts-edit-done.hover"),
            );
            let (reset, reset_short, reset_hover) = (
                tr!(l10n, "shortcuts-reset"),
                tr!(l10n, "shortcuts-reset.short"),
                tr!(l10n, "shortcuts-reset.hover"),
            );
            let mut actions = vec![TitleAction {
                caption: &done,
                short: None,
                hover: &done_hover,
            }];
            // While there is something to reset.
            if changed {
                actions.push(reset_action(&reset, &reset_short, &reset_hover));
            }
            let title = title_row(ui, l10n, &tr!(l10n, "shortcuts-edit-title"), &actions);
            if let Some(done) = title.actions.first() {
                if focus == Some(Target::Done) {
                    done.request_focus();
                    out.took_focus = true;
                }
                if done.clicked() {
                    out.act = Some(Act::Done);
                }
            }
            if let Some(reset) = title.actions.get(1) {
                if focus == Some(Target::ResetAll) {
                    reset.request_focus();
                    out.took_focus = true;
                }
                if reset.clicked() {
                    out.act = Some(Act::AskResetAll);
                }
            }
            if title.close.clicked() {
                out.act = Some(Act::Close);
            }
            ui.add(egui::Label::new(tr!(l10n, "shortcuts-edit-intro")).wrap());
            ui.separator();
            let head_height = ui.min_rect().height() + spacing.y;
            // One group: its heading, its rows and, under the meter's, the
            // keys saved for other meters.
            let mut group = |ui: &mut egui::Ui, index: usize| {
                let group = &groups[index];
                ui.label(RichText::new(&group.heading).strong());
                if let Some(caption) = &group.caption {
                    let weak = ui.visuals().weak_text_color();
                    ui.add(egui::Label::new(RichText::new(caption).small().color(weak)).wrap());
                }
                for each in &group.rows {
                    row(ui, &context, each, &mut out);
                }
                if index + 1 < groups.len() || others.is_empty() {
                    return;
                }
                ui.add_space(group_gap);
                egui::CollapsingHeader::new(tr!(l10n, "shortcuts-edit-others"))
                    .id_salt("shortcut_editor_others")
                    .default_open(false)
                    .show(ui, |ui| {
                        for other in &others {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&other.command).monospace());
                                ui.label(RichText::new(&other.keys).monospace());
                                let id = egui::Id::unique(("shortcut_other", &other.id));
                                let text = RichText::new(tr!(l10n, "shortcuts-edit-others-remove"));
                                let remove = fixed_button(ui, id, text, false).a11y_label(&tr!(
                                    l10n,
                                    "shortcuts-edit-others-remove.a11y",
                                    button = other.command.as_str()
                                ));
                                if remove.clicked() {
                                    out.act = Some(Act::Forget(other.id.clone()));
                                }
                            });
                        }
                    });
            };
            // The title and the foot stay put and the list scrolls between
            // them; with room for all of it the scroller shrinks to its
            // content and shows no bar.
            let heights = egui::ScrollArea::vertical()
                .id_salt("shortcut_editor_scroll")
                .auto_shrink([false, true])
                .max_height((ui.available_height() - footer).max(0.0))
                .show(ui, |ui| {
                    scroll_by(ui, scroll);
                    // Drawn column by column, so Tab runs down one and then
                    // the next. A group is never split: the columns are
                    // whole groups, the help's split of three.
                    let mut heights = [0.0; 3];
                    ui.horizontal_top(|ui| {
                        for (i, &(start, end)) in COLUMN_SECTIONS[columns - 1].iter().enumerate() {
                            if i > 0 {
                                ui.add_space(COLUMN_GAP);
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(column_width, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    // Each column as wide as the next,
                                    // whatever its rows hold.
                                    ui.set_width(column_width);
                                    for (index, height) in
                                        heights.iter_mut().enumerate().take(end).skip(start)
                                    {
                                        if index > start {
                                            ui.add_space(group_gap);
                                        }
                                        *height = ui
                                            .vertical(|ui| group(ui, index))
                                            .response
                                            .rect
                                            .height();
                                    }
                                },
                            );
                        }
                    });
                    heights
                })
                .inner;
            let top = ui.min_rect().bottom();
            ui.separator();
            let weak = ui.visuals().weak_text_color();
            ui.add(
                egui::Label::new(
                    RichText::new(tr!(l10n, "shortcuts-edit-note"))
                        .small()
                        .color(weak),
                )
                .wrap(),
            );
            if !ui.is_sizing_pass() {
                let foot = ui.min_rect().bottom() - top;
                footer_height = Some(foot);
                if state == Editing::Resting {
                    measured = Some((heights, head_height + foot));
                }
            }
        });
        if let Some((heights, chrome)) = measured {
            let layout = &mut self.shortcut_help.editor_layout;
            if layout.group_heights != heights {
                // The next frame may be owed other columns.
                ctx.request_repaint();
            }
            layout.group_heights = heights;
            if layout.room != room {
                layout.chrome = [0.0; 3];
                layout.room = room;
            }
            layout.chrome[columns - 1] = chrome;
        }

        let closing = modal.should_close();
        let Some(editor) = self.shortcut_help.editor.as_mut() else {
            return;
        };
        editor.focused = out.focused;
        editor.focused_kind = out.focused_kind;
        if out.took_focus {
            editor.focus = None;
        }
        if let Some(height) = footer_height
            && (height - editor.footer_height).abs() > 0.5
        {
            editor.footer_height = height;
            // This frame's list was sized for another foot: too tall for
            // the window, or short of it.
            ctx.request_discard("shortcut editor footer");
        }
        // A question's own slot, to hand the keyboard back to.
        let asked_for = match editor.state {
            Editing::Capturing { slot, .. } | Editing::Conflict { slot, .. } => {
                Some(Target::Slot(slot))
            }
            Editing::Resting | Editing::Choosing { .. } => None,
        };
        match out.act {
            None => {}
            Some(Act::Capture(slot, global)) => {
                editor.state = Editing::Capturing {
                    slot,
                    global,
                    refused: None,
                };
            }
            Some(Act::AddDesktopKey(shortcut)) => self.add_desktop_key(ctx, shortcut),
            Some(Act::ChangeDesktopKey(slot)) => {
                editor.state = Editing::Resting;
                editor.focus = Some(Target::Slot(slot));
                let keys = self.keymap.bound_keys(slot.shortcut);
                if let Some(key) = slot.index().and_then(|index| keys.get(index)) {
                    self.global_keys.change(key.chord);
                }
            }
            // "+" again closes its menu, as a click anywhere else does.
            Some(Act::Choose(shortcut)) if editor.state == (Editing::Choosing { shortcut }) => {
                editor.state = Editing::Resting;
            }
            Some(Act::Choose(shortcut)) => {
                editor.state = Editing::Choosing { shortcut };
                editor.focus = Some(Target::Kind(0));
            }
            Some(Act::CloseMenu) => {
                if matches!(editor.state, Editing::Choosing { .. }) {
                    editor.state = Editing::Resting;
                }
            }
            Some(Act::Cancel) => {
                editor.state = Editing::Resting;
                editor.focus = asked_for;
            }
            Some(Act::AskResetAll) => {
                editor.state = Editing::Resting;
                self.ask_to_reset_shortcuts();
            }
            Some(Act::Replace) => {
                if let Editing::Conflict { slot, key, .. } = editor.state {
                    self.assign(ctx, slot, key);
                }
            }
            Some(Act::Remove(slot)) => self.remove_key(ctx, slot),
            Some(Act::Reset(shortcut)) => {
                editor.state = Editing::Resting;
                // "↺" goes with the change it undoes.
                editor.focus = Some(Target::Slot(Slot {
                    shortcut,
                    place: Place::Add,
                }));
                shortcuts::reset(&mut self.settings.keybindings, &self.keymap, shortcut);
                self.sync_keymap(ctx);
            }
            Some(Act::Forget(id)) => {
                self.settings.keybindings.remove(&id);
                self.sync_keymap(ctx);
            }
            Some(Act::Done) => {
                self.shortcut_help.editor = None;
                self.shortcut_help.focus_customize = true;
                self.shortcut_help.scroll = super::HelpScroll::Top;
            }
            Some(Act::Close) => self.close_shortcut_help(),
        }
        if closing && self.shortcut_help.open {
            self.close_shortcut_help();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{
        a11y, button_tap, click_frames, connected_to, headless_frame, key_tap, key_tap_with,
        node_rect, test_app,
    };
    use eframe::egui::accesskit::{Node, NodeId};
    use eframe::egui::{Pos2, Rect, vec2};

    const MARKER_N: &str = "Add a marker at the reading on screen: N. Press Enter to change, Delete or Backspace to remove";
    const MARKER_ADD: &str = "Add a marker at the reading on screen: add a key";
    const MARKER_WAITING: &str =
        "Add a marker at the reading on screen: press the key to use, Esc cancels";

    fn roomy() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 2400.0))
    }

    /// The help open on the editor, on a Linux keyboard.
    fn editor_app(mut app: App) -> (egui::Context, App) {
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        ctx.enable_accesskit();
        app.shortcut_help.open = true;
        app.shortcut_help.editor = Some(Editor::opened());
        (ctx, app)
    }

    struct TestFrame {
        nodes: Vec<(NodeId, Node)>,
        focus: Option<NodeId>,
        /// Whether the frame asked for the window to close.
        closes: bool,
    }

    impl TestFrame {
        fn has(&self, label: &str) -> bool {
            self.nodes.iter().any(|(_, n)| n.label() == Some(label))
        }

        /// A label's text is its node's value.
        fn says(&self, text: &str) -> bool {
            self.nodes.iter().any(|(_, n)| n.value() == Some(text))
        }

        fn centre(&self, label: &str) -> Pos2 {
            node_rect(&self.nodes, |n| n.label() == Some(label))
                .unwrap_or_else(|| panic!("no {label:?} on screen; {:?}", self.labels()))
                .center()
        }

        fn labels(&self) -> Vec<&str> {
            self.nodes.iter().filter_map(|(_, n)| n.label()).collect()
        }

        fn focused(&self) -> Option<&str> {
            let focus = self.focus?;
            let (_, node) = self.nodes.iter().find(|(id, _)| *id == focus)?;
            node.label()
        }
    }

    /// One frame in `App::logic`'s and `App::ui`'s order: the global keys,
    /// the editor's keys, the shortcuts, the help's scroll keys, a widget
    /// under the modal, the modal.
    fn frame_on(
        ctx: &egui::Context,
        app: &mut App,
        screen: Rect,
        events: Vec<egui::Event>,
    ) -> TestFrame {
        // A quarter of a second a frame: long enough for egui's scroll
        // animation to land within a few, short enough that a button held
        // for one frame is a click and not a long press. Each test's own
        // clock: one shared with the tests running beside it would jump.
        thread_local!(static FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
        let time = f64::from(FRAMES.replace(FRAMES.get() + 1)) / 4.0;
        let out = headless_frame(ctx, Some(screen), Some(time), events, |ui| {
            let ctx = ui.ctx().clone();
            app.handle_global_keys(&ctx);
            app.handle_shortcut_editor_keys(&ctx);
            app.handle_keyboard_shortcuts(&ctx);
            app.handle_shortcut_help_keys(&ctx);
            ui.add_space(screen.height() - 40.0);
            let _ = ui.add_sized(
                vec2(screen.width(), 20.0),
                egui::Button::new("under the modal"),
            );
            app.show_shortcut_help(&ctx);
        });
        let closes = out.viewport_output.values().any(|viewport| {
            viewport
                .commands
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Close))
        });
        let (nodes, focus) = a11y(&out);
        TestFrame {
            nodes,
            focus,
            closes,
        }
    }

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> TestFrame {
        frame_on(ctx, app, roomy(), events)
    }

    /// A few frames with no input: the modal sized and the focus settled.
    fn settle(ctx: &egui::Context, app: &mut App) -> TestFrame {
        for _ in 0..3 {
            frame(ctx, app, vec![]);
        }
        frame(ctx, app, vec![])
    }

    fn click(ctx: &egui::Context, app: &mut App, label: &str) -> TestFrame {
        let at = settle(ctx, app).centre(label);
        for events in click_frames(at, egui::PointerButton::Primary) {
            frame(ctx, app, events);
        }
        settle(ctx, app)
    }

    fn tap(ctx: &egui::Context, app: &mut App, key: Key, modifiers: Modifiers) -> TestFrame {
        let pressed = frame(ctx, app, key_tap_with(key, modifiers));
        let after = settle(ctx, app);
        TestFrame {
            closes: pressed.closes || after.closes,
            ..after
        }
    }

    fn state(app: &App) -> Editing {
        app.shortcut_help.editor.as_ref().expect("the editor").state
    }

    fn saved(app: &App) -> Vec<(&str, Vec<&str>)> {
        app.settings
            .keybindings
            .iter()
            .map(|(id, keys)| (id.as_str(), keys.iter().map(String::as_str).collect()))
            .collect()
    }

    fn save(app: &mut App, id: &str, keys: &[&str]) {
        let keys = keys.iter().map(|key| key.to_string()).collect();
        app.settings.keybindings.insert(id.to_owned(), keys);
    }

    const CTRL: Modifiers = Modifiers::COMMAND;

    #[test]
    fn customize_opens_the_editor_and_done_returns() {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = test_app();
        app.shortcut_help.open = true;
        let help = settle(&ctx, &mut app);
        assert!(help.says("Shortcuts & gestures") && !help.has(MARKER_N));

        let editor = click(&ctx, &mut app, "Customize…");
        assert!(editor.says("Customize shortcuts"), "{:?}", editor.labels());
        assert!(editor.has(MARKER_N));
        assert_eq!(editor.focused(), Some("Done"));

        let help = click(&ctx, &mut app, "Done");
        assert!(help.says("Shortcuts & gestures") && !help.has(MARKER_N));
        assert_eq!(help.focused(), Some("Customize…"));
        assert!(app.shortcut_help.open);
    }

    #[test]
    fn a_click_and_a_press_replace_a_key() {
        let (ctx, mut app) = editor_app(test_app());
        let waiting = click(&ctx, &mut app, MARKER_N);
        assert!(waiting.has(MARKER_WAITING), "{:?}", waiting.labels());
        assert!(waiting.says(
            "Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself."
        ));
        assert_eq!(waiting.focused(), Some(MARKER_WAITING));

        let done = tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
        assert_eq!(saved(&app), [("add_marker", vec!["F13"])]);
        assert_eq!(state(&app), Editing::Resting);
        // The keymap has followed, and the keyboard is still on the chip.
        let chip = "Add a marker at the reading on screen: F13. Press Enter to change, Delete or Backspace to remove";
        assert_eq!(done.focused(), Some(chip));
        assert!(
            done.has("Add a marker at the reading on screen: reset to the default keys"),
            "a changed row offers its reset"
        );
    }

    /// Enter on a chip starts the wait, and is not itself taken for the
    /// key; the modifiers held for the key come with it.
    #[test]
    fn enter_starts_the_wait_and_plus_adds_a_key() {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        let add = Slot {
            shortcut: Shortcut::AddMarker,
            place: Place::Add,
        };
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(add));
        assert_eq!(settle(&ctx, &mut app).focused(), Some(MARKER_ADD));
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(
            state(&app),
            Editing::Capturing {
                slot: add,
                global: false,
                refused: None
            }
        );
        // As a Linux keyboard reports Ctrl: its own press first.
        frame(&ctx, &mut app, key_tap(Key::ControlLeft));
        assert!(matches!(state(&app), Editing::Capturing { .. }));
        let held = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
        let done = tap(&ctx, &mut app, Key::M, held);
        assert_eq!(saved(&app), [("add_marker", vec!["N", "Ctrl+Shift+M"])]);
        assert_eq!(done.focused(), Some(MARKER_ADD));
    }

    /// A key pressed with Super held is given with it, as with any
    /// modifier; Super's own press is no key, and the wait goes on.
    #[test]
    fn a_key_pressed_with_super_is_captured_with_it() {
        let name = if cfg!(target_os = "windows") {
            "Win"
        } else {
            "Super"
        };
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        let add = Slot {
            shortcut: Shortcut::AddMarker,
            place: Place::Add,
        };
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(add));
        settle(&ctx, &mut app);
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        let mut with_super = key_tap(Key::SuperLeft);
        let released = with_super.split_off(1);
        frame(&ctx, &mut app, with_super);
        assert!(matches!(state(&app), Editing::Capturing { .. }));
        assert_eq!(saved(&app), []);
        let done = tap(&ctx, &mut app, Key::I, Modifiers::SHIFT);
        let super_shift_i = format!("{name}+Shift+I");
        assert_eq!(saved(&app), [("add_marker", vec!["N", &super_shift_i])]);
        // The chip names the key as this desktop does, and it is no key
        // that types: a global one would need no warning.
        assert!(
            done.has("Add a marker at the reading on screen: Super+Shift+I. Press Enter to change, Delete or Backspace to remove"),
            "{:?}",
            done.labels()
        );
        let chord = Chord::parse(&super_shift_i).unwrap().normalised(false);
        assert!(!chord.types(false));
        assert_eq!(app.keymap.holder(chord), Some(Shortcut::AddMarker));
        frame(&ctx, &mut app, released);

        // Without Super the same key is another one, and free; with it,
        // the key is the marker's, and asked about before it moves.
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(Slot {
            shortcut: Shortcut::TogglePause,
            place: Place::Add,
        }));
        settle(&ctx, &mut app);
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        // The whole press within one frame, as a macro pad sends it.
        let mut burst = key_tap(Key::SuperRight);
        burst.splice(1..1, key_tap_with(Key::I, Modifiers::SHIFT));
        frame(&ctx, &mut app, burst);
        let asked = settle(&ctx, &mut app);
        assert!(
            matches!(
                state(&app),
                Editing::Conflict {
                    holder: Shortcut::AddMarker,
                    ..
                }
            ),
            "{:?}",
            state(&app)
        );
        assert!(asked.has("Replace"));
        click(&ctx, &mut app, "Replace");
        // The marker is back on its default key alone.
        assert_eq!(saved(&app), [("pause", vec!["Space", &super_shift_i])]);
    }

    #[test]
    fn delete_removes_the_focused_key() {
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "add_marker", &["N", "F13"]);
        settle(&ctx, &mut app);
        let first = Slot {
            shortcut: Shortcut::AddMarker,
            place: Place::Key(0),
        };
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
        settle(&ctx, &mut app);
        let left = tap(&ctx, &mut app, Key::Delete, Modifiers::NONE);
        assert_eq!(saved(&app), [("add_marker", vec!["F13"])]);
        // The keyboard stays on the row: on the key that moved up.
        let chip = "Add a marker at the reading on screen: F13. Press Enter to change, Delete or Backspace to remove";
        assert_eq!(left.focused(), Some(chip));
        // The last key leaves the action with none, and the focus on "+".
        let none = tap(&ctx, &mut app, Key::Backspace, Modifiers::NONE);
        assert_eq!(saved(&app), [("add_marker", vec![])]);
        assert_eq!(none.focused(), Some(MARKER_ADD));
    }

    /// `key` going down, repeating while held, or coming up.
    fn key_event(key: Key, pressed: bool, repeat: bool) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        }]
    }

    /// The press that gives an action its key is not a press of that
    /// action, however long it is held: the key acts from its next press.
    #[test]
    fn a_key_held_past_its_capture_does_not_act() {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        let mean = Shortcut::Graph(crate::graph::GraphAction::ToggleMean);
        waiting_for(&mut app, mean, Place::Add);
        settle(&ctx, &mut app);

        frame(&ctx, &mut app, key_event(Key::F13, true, false));
        assert_eq!(saved(&app), [("graph_mean", vec!["M", "F13"])]);
        for _ in 0..3 {
            frame(&ctx, &mut app, key_event(Key::F13, true, true));
            assert_eq!(app.graph.presses().len(), 0, "the held key acted");
        }
        frame(&ctx, &mut app, key_event(Key::F13, false, false));
        frame(&ctx, &mut app, key_event(Key::F13, true, false));
        assert_eq!(app.graph.presses().len(), 1, "let go, the key is bound");
        frame(&ctx, &mut app, key_event(Key::F13, true, true));
        assert_eq!(app.graph.presses().len(), 1, "and repeats as any other");
        frame(&ctx, &mut app, key_event(Key::F13, false, false));

        // Held while the window loses the focus, its release never
        // arrives: the next press is a press.
        waiting_for(&mut app, mean, Place::Add);
        settle(&ctx, &mut app);
        frame(&ctx, &mut app, key_event(Key::F14, true, false));
        assert_eq!(saved(&app), [("graph_mean", vec!["M", "F13", "F14"])]);
        frame(&ctx, &mut app, vec![egui::Event::WindowFocused(false)]);
        frame(&ctx, &mut app, vec![egui::Event::WindowFocused(true)]);
        frame(&ctx, &mut app, key_event(Key::F14, true, false));
        assert_eq!(app.graph.presses().len(), 1, "the key stayed swallowed");
    }

    /// Esc held past the wait it cancels does not go on to close the modal.
    #[test]
    fn esc_held_past_a_cancelled_wait_does_not_close_the_modal() {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        settle(&ctx, &mut app);
        frame(&ctx, &mut app, key_event(Key::Escape, true, false));
        assert_eq!(state(&app), Editing::Resting);
        frame(&ctx, &mut app, key_event(Key::Escape, true, true));
        assert!(app.shortcut_help.open, "the held Esc closed the modal");
        frame(&ctx, &mut app, key_event(Key::Escape, false, false));
        frame(&ctx, &mut app, key_event(Key::Escape, true, false));
        assert!(!app.shortcut_help.open);
    }

    fn waiting_for(app: &mut App, shortcut: Shortcut, place: Place) -> Slot {
        let slot = Slot { shortcut, place };
        app.shortcut_help.editor.as_mut().unwrap().state = Editing::Capturing {
            slot,
            global: false,
            refused: None,
        };
        slot
    }

    /// The keys that are an action's while nothing waits are the waiting
    /// chip's: quit is refused without quitting, and Esc ends the wait
    /// without closing the modal.
    #[test]
    fn the_fixed_keys_neither_act_nor_bind_and_esc_cancels() {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
        settle(&ctx, &mut app);

        let quit = tap(&ctx, &mut app, Key::Q, CTRL);
        assert!(!quit.closes, "Ctrl+Q quit while a chip waited for a key");
        assert!(quit.says("Ctrl+Q quits the app and can't be reassigned."));
        assert!(matches!(state(&app), Editing::Capturing { slot: s, .. } if s == slot));

        let close = tap(&ctx, &mut app, Key::W, CTRL);
        assert!(!close.closes && app.shortcut_help.open);
        assert!(close.says("Ctrl+W closes this dialog or the window and can't be reassigned."));

        for (key, modifiers, reason) in [
            (
                Key::Tab,
                Modifiers::NONE,
                "Tab moves between controls and can't be a shortcut.",
            ),
            (
                Key::Enter,
                Modifiers::NONE,
                "Enter presses the control that has the focus and can't be a shortcut.",
            ),
            (
                Key::Z,
                CTRL,
                "Ctrl+Z edits text in a field and can't be a shortcut.",
            ),
            (
                Key::Plus,
                CTRL,
                "Ctrl+Plus is zoom and can't be reassigned.",
            ),
        ] {
            let refused = tap(&ctx, &mut app, key, modifiers);
            assert!(refused.says(reason), "{key:?}: no {reason:?}");
            assert_eq!(refused.focused(), Some(MARKER_WAITING), "{key:?}");
        }
        // Ctrl+C never arrives as a key.
        frame(&ctx, &mut app, vec![egui::Event::Copy]);
        assert!(
            settle(&ctx, &mut app).says("Ctrl+C edits text in a field and can't be a shortcut.")
        );
        assert_eq!(saved(&app), [], "a refused key was bound");

        let cancelled = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert_eq!(state(&app), Editing::Resting);
        assert!(app.shortcut_help.open, "Esc closed the modal with the wait");
        assert!(app.shortcut_help.editor.is_some());
        assert_eq!(cancelled.focused(), Some(MARKER_N));
        assert_eq!(saved(&app), []);

        // With nothing waiting, Esc is the modal's again.
        tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(!app.shortcut_help.open);
    }

    #[test]
    fn a_key_in_use_is_asked_about_before_it_moves() {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        let asked = tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
        assert!(
            asked.says("Space is the key for “Pause / Resume”. Replace takes it from there."),
            "{:?}",
            asked.labels()
        );
        // On the answer that changes nothing, which comes first.
        assert_eq!(asked.focused(), Some("Cancel"));
        assert!(asked.centre("Cancel").x < asked.centre("Replace").x);
        assert_eq!(saved(&app), [], "the key moved before the answer");

        // Cancel, by its button and by Esc, changes nothing.
        click(&ctx, &mut app, "Cancel");
        assert_eq!((state(&app), saved(&app)), (Editing::Resting, vec![]));
        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
        let back = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert_eq!((state(&app), saved(&app)), (Editing::Resting, vec![]));
        assert!(app.shortcut_help.open);
        assert_eq!(back.focused(), Some(MARKER_ADD));

        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
        assert!(matches!(state(&app), Editing::Conflict { slot: s, .. } if s == slot));
        click(&ctx, &mut app, "Replace");
        assert_eq!(
            saved(&app),
            [("add_marker", vec!["N", "Space"]), ("pause", vec![])]
        );
        assert_eq!(state(&app), Editing::Resting);
    }

    /// A side button pressed and released while the pointer is over the
    /// list, then the frames that settle it.
    fn side_tap(
        ctx: &egui::Context,
        app: &mut App,
        button: egui::PointerButton,
        modifiers: Modifiers,
    ) -> TestFrame {
        let at = modal_rect(ctx).center();
        frame(ctx, app, button_tap(at, button, modifiers));
        settle(ctx, app)
    }

    /// A side button is given as a key is: pressed while the chip waits.
    /// The press is the key and no click: it neither ends the wait nor
    /// fires what the button was just bound to.
    #[test]
    fn a_side_button_pressed_for_a_waiting_chip_is_bound() {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
        let waiting = settle(&ctx, &mut app);
        assert!(waiting.says(
            "Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself."
        ));
        let back = side_tap(&ctx, &mut app, egui::PointerButton::Extra1, Modifiers::NONE);
        assert_eq!(saved(&app), [("add_marker", vec!["Mouse4"])]);
        assert_eq!(state(&app), Editing::Resting);
        assert!(app.toasts.is_empty(), "the press went on to place a marker");
        // The chip and what a screen reader says for it.
        let chip = "Add a marker at the reading on screen: Mouse back. Press Enter to change, Delete or Backspace to remove";
        assert_eq!(back.focused(), Some(chip), "{:?}", back.labels());

        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        settle(&ctx, &mut app);
        let forward = side_tap(&ctx, &mut app, egui::PointerButton::Extra2, CTRL);
        assert_eq!(saved(&app), [("add_marker", vec!["Mouse4", "Ctrl+Mouse5"])]);
        assert!(forward.has(
            "Add a marker at the reading on screen: Ctrl+Mouse forward. Press Enter to change, Delete or Backspace to remove"
        ));
    }

    /// The buttons that click still end the wait, and bind nothing.
    #[test]
    fn a_click_still_cancels_the_wait() {
        for button in [
            egui::PointerButton::Primary,
            egui::PointerButton::Secondary,
            egui::PointerButton::Middle,
        ] {
            let (ctx, mut app) = editor_app(test_app());
            settle(&ctx, &mut app);
            waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
            settle(&ctx, &mut app);
            // On the modal's own margin: nothing there to act on the click.
            let at = modal_rect(&ctx).left_top() + vec2(3.0, 3.0);
            for events in click_frames(at, button) {
                frame(&ctx, &mut app, events);
            }
            assert_eq!(state(&app), Editing::Resting, "{button:?}");
            assert_eq!(saved(&app), [], "{button:?}");
            assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
        }
    }

    /// A side button that is another action's is asked about as a key is,
    /// and Replace leaves that action its other key.
    #[test]
    fn a_side_button_in_use_is_asked_about_before_it_moves() {
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "pause", &["Space", "Mouse4"]);
        settle(&ctx, &mut app);
        let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        settle(&ctx, &mut app);
        let asked = side_tap(&ctx, &mut app, egui::PointerButton::Extra1, Modifiers::NONE);
        assert!(
            asked.says("Mouse back is the key for “Pause / Resume”. Replace takes it from there."),
            "{:?}",
            asked.labels()
        );
        assert!(matches!(state(&app), Editing::Conflict { slot: s, .. } if s == slot));
        assert_eq!(saved(&app), [("pause", vec!["Space", "Mouse4"])]);
        // The same button with Ctrl held is another chord, and free.
        click(&ctx, &mut app, "Cancel");
        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        settle(&ctx, &mut app);
        side_tap(&ctx, &mut app, egui::PointerButton::Extra1, CTRL);
        assert_eq!(state(&app), Editing::Resting);

        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        settle(&ctx, &mut app);
        side_tap(&ctx, &mut app, egui::PointerButton::Extra1, Modifiers::NONE);
        click(&ctx, &mut app, "Replace");
        // Pause is back on its default key alone, which needs no entry.
        assert_eq!(
            saved(&app),
            [("add_marker", vec!["N", "Ctrl+Mouse4", "Mouse4"])]
        );
        assert_eq!(
            app.keymap.bound_keys(Shortcut::TogglePause),
            [Chord::new(Modifiers::NONE, Key::Space).into()]
        );
    }

    #[test]
    fn a_row_resets_to_its_defaults() {
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "add_marker", &["N", "Space"]);
        save(&mut app, "pause", &[]);
        let before = settle(&ctx, &mut app);
        assert!(
            !before.has("Toggle recording: reset to the default keys"),
            "a row on its defaults offers a reset"
        );
        // Pause takes Space back from the action that was saved it.
        click(&ctx, &mut app, "Pause / Resume: reset to the default keys");
        assert_eq!(saved(&app), []);
    }

    #[test]
    fn reset_all_asks_and_keeps_the_ids_it_does_not_know() {
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "add_marker", &["F13"]);
        save(&mut app, "meter:hold", &["F14"]);
        save(&mut app, "from_another_build", &["F15"]);
        let asked = click(&ctx, &mut app, RESET);
        assert!(asked.says(RESET_ASK));
        assert!(asked.says("The keys you set are lost."));
        assert!(app.reset_prompt_open());
        assert_eq!(app.settings.keybindings.len(), 3, "reset before the answer");
        // The keyboard is on the answer that changes nothing, which comes
        // first.
        assert_eq!(asked.focused(), Some("Keep my keys"));
        assert!(asked.centre("Keep my keys").x < asked.centre("Reset every shortcut").x);
        let kept = click(&ctx, &mut app, "Keep my keys");
        assert_eq!(app.settings.keybindings.len(), 3);
        assert_eq!(kept.focused(), Some(RESET));
        assert!(app.toasts.is_empty());

        // Esc answers no too, and so does Ctrl+W: each closes the prompt
        // and leaves the editor under it open.
        click(&ctx, &mut app, RESET);
        let back = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(!app.reset_prompt_open());
        assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
        click(&ctx, &mut app, RESET);
        let closed = tap(&ctx, &mut app, Key::W, CTRL);
        assert!(!closed.closes && !app.reset_prompt_open());
        assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
        assert_eq!(closed.focused(), Some(RESET));

        // Under the prompt the editor's keys are out of reach: Delete does
        // not remove the key that had the focus, nor End scroll the list.
        let first = Slot {
            shortcut: Shortcut::AddMarker,
            place: Place::Key(0),
        };
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
        settle(&ctx, &mut app);
        app.ask_to_reset_shortcuts();
        settle(&ctx, &mut app);
        tap(&ctx, &mut app, Key::Delete, Modifiers::NONE);
        tap(&ctx, &mut app, Key::End, Modifiers::NONE);
        assert_eq!(app.settings.keybindings.len(), 3);
        assert_eq!(app.shortcut_help.scroll, super::super::HelpScroll::None);
        tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert_eq!(app.settings.keybindings.len(), 3);
        assert_eq!(back.focused(), Some(RESET));

        click(&ctx, &mut app, RESET);
        let done = click(&ctx, &mut app, "Reset every shortcut");
        assert_eq!(saved(&app), [("from_another_build", vec!["F15"])]);
        assert_eq!(
            app.toasts.messages(),
            ["Shortcuts are back to their defaults"]
        );
        // Nothing is left to reset: the button goes, and Done has the
        // keyboard. An id no action answers to does not bring it back.
        assert!(!done.has(RESET), "{:?}", done.labels());
        assert_eq!(done.focused(), Some("Done"));
    }

    const RESET: &str = "Reset shortcuts…";
    const RESET_ASK: &str = "Put every shortcut back to its default?";

    /// The reset is offered in the title row of the help and of the editor,
    /// while there is something to reset, and asks from either with the
    /// one prompt, over the view it was asked from.
    #[test]
    fn the_reset_is_offered_from_the_help_while_a_key_is_changed() {
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        ctx.enable_accesskit();
        let mut app = test_app();
        app.shortcut_help.open = true;
        save(&mut app, "from_another_build", &["F15"]);
        let help = settle(&ctx, &mut app);
        assert!(help.says("Shortcuts & gestures") && !help.has(RESET));
        let editor = click(&ctx, &mut app, "Customize…");
        assert!(!editor.has(RESET), "offered with every key a default");

        // A meter button's key counts, whichever meter it is of.
        save(&mut app, "meter:save", &["F14"]);
        assert!(settle(&ctx, &mut app).has(RESET));
        let help = click(&ctx, &mut app, "Done");
        assert!(help.says("Shortcuts & gestures") && help.has(RESET));

        let asked = click(&ctx, &mut app, RESET);
        assert!(asked.says(RESET_ASK) && app.reset_prompt_open());
        assert!(app.shortcut_help.editor.is_none(), "the help was swapped");
        assert_eq!(asked.focused(), Some("Keep my keys"));
        let kept = click(&ctx, &mut app, "Keep my keys");
        assert_eq!(app.settings.keybindings.len(), 2);
        assert!(kept.says("Shortcuts & gestures") && !kept.says(RESET_ASK));
        assert_eq!(kept.focused(), Some(RESET));

        // Esc closes the prompt and not the help under it.
        click(&ctx, &mut app, RESET);
        let back = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(app.shortcut_help.open && !app.reset_prompt_open());
        assert_eq!(back.focused(), Some(RESET));

        click(&ctx, &mut app, RESET);
        let help = click(&ctx, &mut app, "Reset every shortcut");
        assert_eq!(saved(&app), [("from_another_build", vec!["F15"])]);
        assert_eq!(
            app.toasts.messages(),
            ["Shortcuts are back to their defaults"]
        );
        assert!(help.says("Shortcuts & gestures") && !help.has(RESET));
        assert_eq!(help.focused(), Some("Customize…"));
    }

    /// A title row too narrow for the title beside the whole caption takes
    /// the short one, by the room and not by the platform; the button keeps
    /// its name and the row stays inside the window.
    #[test]
    fn a_narrow_title_row_shortens_the_reset_button() {
        for editing in [false, true] {
            let (ctx, mut app) = editor_app(test_app());
            if !editing {
                app.shortcut_help.editor = None;
            }
            save(&mut app, "add_marker", &["F13"]);
            let screen = at(300.0, 260.0);
            let frame = settle_on(&ctx, &mut app, screen);
            let rect = modal_rect(&ctx);
            assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
            let other = if editing { "Done" } else { "Customize…" };
            for label in [RESET, other, "Close keyboard shortcuts"] {
                let button = node_rect(&frame.nodes, |n| n.label() == Some(label))
                    .unwrap_or_else(|| panic!("no {label:?}; {:?}", frame.labels()));
                assert!(rect.contains_rect(button), "{label:?} at {button:?}");
            }
            let width = |frame: &TestFrame| {
                node_rect(&frame.nodes, |n| n.label() == Some(RESET))
                    .expect("the reset button")
                    .width()
            };
            let narrow = width(&frame);
            let wide = width(&settle_on(&ctx, &mut app, at(1000.0, 700.0)));
            assert!(narrow < wide, "{narrow} against {wide}");
        }
    }

    /// Tab walks the title row's buttons as they read, the close button
    /// last: it takes widgets in the order they are made.
    #[test]
    fn tab_walks_the_title_row_left_to_right() {
        for editing in [false, true] {
            let (ctx, mut app) = editor_app(test_app());
            if !editing {
                app.shortcut_help.editor = None;
            }
            save(&mut app, "add_marker", &["F13"]);
            settle(&ctx, &mut app);
            let other = if editing { "Done" } else { "Customize…" };
            let row = [RESET, other, "Close keyboard shortcuts"];
            let mut walked = Vec::new();
            for _ in 0..200 {
                let frame = tap(&ctx, &mut app, Key::Tab, Modifiers::NONE);
                let focused = frame.focused().map(str::to_owned);
                if let Some(label) = focused.filter(|l| row.contains(&l.as_str())) {
                    if walked.contains(&label) {
                        break;
                    }
                    walked.push(label);
                }
            }
            // The walk starts wherever the focus was: it is a ring.
            let start = walked.iter().position(|l| l == RESET).expect("the reset");
            walked.rotate_left(start);
            assert_eq!(walked, row);
        }
    }

    /// A key given to a meter button is listed in the help too, under the
    /// editor's heading for them.
    #[test]
    fn the_help_lists_a_meter_buttons_key() {
        let (ctx, mut app) = editor_app(test_app());
        app.shortcut_help.editor = None;
        save(&mut app, "meter:hold", &["F14"]);
        let help = settle(&ctx, &mut app);
        assert!(help.says("Meter buttons"), "{:?}", help.labels());
        assert!(help.says("Press HOLD on the meter"));
        assert!(help.says("F14"));
    }

    #[test]
    fn the_meter_group_follows_the_meter() {
        let shown = |mut app: App| {
            app.shortcut_help.open = true;
            let (ctx, mut app) = editor_app(app);
            settle(&ctx, &mut app)
        };
        // Auto-detect, nothing connected: the shared buttons.
        let none = shown(test_app());
        assert!(none.says("Meter buttons"));
        assert!(
            none.says(
                "Connect a meter, or pick one in Device, to list the keys of that model too."
            )
        );
        assert!(none.has("HOLD: add a key") && none.has("MAX/MIN \u{00D7}: add a key"));
        assert!(!none.has("Hz/%: add a key"));

        // The model picked in Device: its buttons, as it prints them.
        let mut picked = test_app();
        picked.settings.shared.device_family = "121gw".to_owned();
        let picked = shown(picked);
        assert!(
            picked.says("Meter buttons — EEVblog 121GW"),
            "{:?}",
            picked
                .nodes
                .iter()
                .filter_map(|(_, n)| n.value())
                .collect::<Vec<_>>()
        );
        assert!(picked.says("The buttons of this meter. Keys set for other models are kept."));
        assert!(picked.has("HOLD/AutoHOLD: add a key"));

        // A connected meter: its own keys with the shared ones.
        let mut connected = connected_to("ut61eplus");
        connected.settings.shared.device_family = "ut61eplus".to_owned();
        let connected = shown(connected);
        assert!(connected.says("Meter buttons — UNI-T UT61E+"));
        assert!(connected.has("HOLD: add a key") && connected.has("Hz/%: add a key"));
    }

    #[test]
    fn keys_saved_for_other_meters_are_listed_and_removed() {
        let (ctx, mut app) = editor_app(test_app());
        app.settings.shared.device_family = "ut61eplus".to_owned();
        save(&mut app, "meter:hold", &["F13"]);
        assert!(!settle(&ctx, &mut app).says("Keys saved for other meters"));
        assert!(
            !settle(&ctx, &mut app).has("Keys saved for other meters"),
            "nothing saved for another meter"
        );

        save(&mut app, "meter:save", &["F14"]);
        save(&mut app, "meter:no_such_button", &["Ctrl+F15"]);
        // Closed until asked for.
        let closed = settle(&ctx, &mut app);
        assert!(!closed.has("Remove the keys saved for save"));
        let open = click(&ctx, &mut app, "Keys saved for other meters");
        assert!(open.says("save") && open.says("F14"));
        assert!(open.says("no_such_button") && open.says("Ctrl+F15"));
        assert!(!open.has("Remove the keys saved for hold"));

        // A key saved for another meter is still an action's.
        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        let asked = tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
        assert!(matches!(state(&app), Editing::Conflict { .. }));
        let line = asked
            .nodes
            .iter()
            .filter_map(|(_, n)| n.value())
            .find(|value| value.starts_with("F14 is the key for"));
        assert_eq!(
            line,
            Some("F14 is the key for “Press STORE on the meter”. Replace takes it from there.")
        );
        tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);

        click(&ctx, &mut app, "Remove the keys saved for save");
        assert_eq!(
            saved(&app),
            [
                ("meter:hold", vec!["F13"]),
                ("meter:no_such_button", vec!["Ctrl+F15"])
            ]
        );
    }

    /// A press that is taken for the waiting chip is nobody else's: no
    /// shortcut fires on it, the list does not scroll and the focus stays.
    #[test]
    fn nothing_else_acts_on_a_key_while_a_chip_waits() {
        let (ctx, mut app) = editor_app(connected_to("ut61eplus"));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        for _ in 0..4 {
            frame_on(&ctx, &mut app, screen, vec![]);
        }
        waiting_for(&mut app, Shortcut::ConnectToggle, Place::Add);
        for _ in 0..3 {
            frame_on(&ctx, &mut app, screen, vec![]);
        }
        let top = |frame: &TestFrame| {
            let chip = "Connect / Disconnect: Ctrl+O. Press Enter to change, Delete or Backspace to remove";
            frame.centre(chip).y
        };
        let before = frame_on(&ctx, &mut app, screen, vec![]);
        assert_eq!(
            before.focused(),
            Some("Connect / Disconnect: press the key to use, Esc cancels")
        );
        assert!(app.toasts.is_empty());

        // N would add a marker; it becomes Connect's second key instead.
        frame_on(&ctx, &mut app, screen, key_tap(Key::N));
        // A marker, or the toast that says why there is none.
        assert!(app.toasts.is_empty(), "N went on to mark the reading");
        assert!(matches!(state(&app), Editing::Conflict { .. }));
        frame_on(&ctx, &mut app, screen, key_tap(Key::Escape));

        // An arrow would scroll the list and move the focus.
        waiting_for(&mut app, Shortcut::ConnectToggle, Place::Add);
        frame_on(&ctx, &mut app, screen, vec![]);
        frame_on(&ctx, &mut app, screen, key_tap(Key::ArrowDown));
        assert_eq!(app.shortcut_help.scroll, super::super::HelpScroll::None);
        for _ in 0..5 {
            frame_on(&ctx, &mut app, screen, vec![]);
        }
        let after = frame_on(&ctx, &mut app, screen, vec![]);
        assert_eq!(top(&after), top(&before), "the arrow scrolled the list");
        assert_eq!(
            saved(&app),
            [("connect", vec!["Ctrl+O", "Down"])],
            "the arrow was not taken for the key"
        );
        assert_eq!(after.focused(), Some("Connect / Disconnect: add a key"));
        assert!(app.connection.state == crate::app::ConnectionState::Connected);
        assert!(!app.connection.paused);
    }

    /// The line under the list.
    const NOTE: &str =
        "A key without Ctrl types into a note field instead while you are writing one.";

    fn modal_rect(ctx: &egui::Context) -> Rect {
        egui::AreaState::load(ctx, egui::Id::unique("shortcut_help_modal"))
            .expect("the modal registers an area")
            .rect()
    }

    /// With room for every row the list shows whole, short of the height
    /// the window caps it at, so nothing scrolls and no bar shows; in a
    /// short window it scrolls between the title and the foot, which stay.
    #[test]
    fn the_list_scrolls_only_when_it_does_not_fit() {
        let last = "LIGHT: add a key";
        let (ctx, mut app) = editor_app(test_app());
        let whole = settle(&ctx, &mut app);
        let rect = modal_rect(&ctx);
        assert!(roomy().contains_rect(rect), "{rect:?}");
        assert!(
            rect.height() < roomy().height() - SCREEN_MARGIN - 1.0,
            "the editor {rect:?} is at the height cap: it scrolls with room to spare"
        );
        assert!(whole.has(last) && whole.says(NOTE));

        for screen in [vec2(600.0, 400.0), vec2(300.0, 260.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, screen);
            let (ctx, mut app) = editor_app(test_app());
            for _ in 0..6 {
                frame_on(&ctx, &mut app, screen, vec![]);
            }
            let top = frame_on(&ctx, &mut app, screen, vec![]);
            let rect = modal_rect(&ctx);
            assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
            // A row scrolled out of view keeps its node, below the modal.
            let shows = |frame: &TestFrame, label| rect.contains(frame.centre(label));
            let foot = |frame: &TestFrame| rect.contains_rect(text_rect(frame, NOTE));
            assert!(!shows(&top, last), "the whole list fits {screen:?}");
            assert!(foot(&top) && shows(&top, "Done"), "{screen:?}");
            let done = top.centre("Done");

            frame_on(&ctx, &mut app, screen, key_tap(Key::End));
            for _ in 0..6 {
                frame_on(&ctx, &mut app, screen, vec![]);
            }
            let end = frame_on(&ctx, &mut app, screen, vec![]);
            assert!(
                shows(&end, last),
                "End did not reach the last row at {screen:?}"
            );
            assert!(foot(&end));
            assert_eq!(end.centre("Done"), done, "the title row scrolled");
        }
    }

    /// Every chip says which action and which key it is, and each button
    /// with a glyph for a caption has a name.
    #[test]
    fn the_chips_are_named_for_a_screen_reader() {
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "toggle_recording", &["Ctrl+Shift+R"]);
        let frame = settle(&ctx, &mut app);
        for label in [
            MARKER_N,
            MARKER_ADD,
            "Connect / Disconnect: Ctrl+O. Press Enter to change, Delete or Backspace to remove",
            "Open shortcuts & gestures: F1. Press Enter to change, Delete or Backspace to remove",
            "Shorter time window: [. Press Enter to change, Delete or Backspace to remove",
            "Toggle recording: Ctrl+Shift+R. Press Enter to change, Delete or Backspace to remove",
            "Toggle recording: reset to the default keys",
            "HOLD: add a key",
            "Close keyboard shortcuts",
        ] {
            assert!(frame.has(label), "no {label:?}; {:?}", frame.labels());
        }
        // The fixed actions have no row.
        assert!(!frame.labels().iter().any(|l| l.starts_with("Quit")));
        assert!(!frame.labels().iter().any(|l| l.starts_with("Zoom")));
    }

    fn at(width: f32, height: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(width, height))
    }

    /// Enough frames on `screen` for the columns to be chosen, measured and
    /// chosen again; the last one's tree.
    fn settle_on(ctx: &egui::Context, app: &mut App, screen: Rect) -> TestFrame {
        for _ in 0..8 {
            frame_on(ctx, app, screen, vec![]);
        }
        frame_on(ctx, app, screen, vec![])
    }

    fn columns(app: &App) -> usize {
        app.shortcut_help.editor_layout.columns
    }

    /// Where the label reading `text` was drawn.
    fn text_rect(frame: &TestFrame, text: &str) -> Rect {
        node_rect(&frame.nodes, |n| n.value() == Some(text))
            .unwrap_or_else(|| panic!("no {text:?} on screen"))
    }

    const HEADINGS: [&str; 3] = ["General", "Graph", "Meter buttons"];

    /// The left edge of each column that holds a heading, and every group
    /// whole under its own: each row starts at its heading's edge, below it.
    fn column_edges(ctx: &egui::Context, app: &App, frame: &TestFrame) -> Vec<f32> {
        let mut edges: Vec<f32> = Vec::new();
        for (group, heading) in app.editor_groups(ctx).iter().zip(HEADINGS) {
            let heading = text_rect(frame, heading);
            for row in &group.rows {
                let label = text_rect(frame, &row.label);
                assert_eq!(
                    label.left(),
                    heading.left(),
                    "{:?} left its group's column",
                    row.label
                );
                assert!(label.top() > heading.top(), "{:?}", row.label);
            }
            if !edges.contains(&heading.left()) {
                edges.push(heading.left());
            }
        }
        edges
    }

    /// The height of the editor's modal in one column, where a window has
    /// the room for that.
    fn height_in_one_column() -> f32 {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        assert_eq!(columns(&app), 1, "a 2400 pt window split the list");
        modal_rect(&ctx).height()
    }

    /// Inside the window, short of the height it is capped at — so nothing
    /// scrolls and no bar shows — and centred.
    fn assert_whole_and_centred(ctx: &egui::Context, screen: Rect) {
        let rect = modal_rect(ctx);
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        assert!(
            rect.height() < screen.height() - SCREEN_MARGIN - 1.0,
            "the editor {rect:?} is at the height cap of {screen:?}: it scrolls"
        );
        assert!(
            (rect.center().x - screen.center().x).abs() < 1.0,
            "the editor {rect:?} is off centre"
        );
    }

    /// A window too narrow for two columns keeps the one that scrolls,
    /// however short it is.
    #[test]
    fn a_narrow_window_keeps_one_column() {
        for screen in [at(600.0, 400.0), at(900.0, 300.0), at(300.0, 260.0)] {
            let (ctx, mut app) = editor_app(test_app());
            let frame = settle_on(&ctx, &mut app, screen);
            assert_eq!(columns(&app), 1, "{screen:?}");
            assert_eq!(column_edges(&ctx, &app, &frame).len(), 1, "{screen:?}");
            let rect = modal_rect(&ctx);
            assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        }
    }

    /// A window too short for the list in one column and wide enough for
    /// more shows it whole in the fewest columns that fit: General beside
    /// the other two, then each group in a column of its own. No group is
    /// ever split.
    #[test]
    fn a_wide_window_shows_the_groups_in_columns() {
        let one = height_in_one_column();
        let (ctx, mut app) = editor_app(test_app());
        let screen = at(2000.0, one - 40.0);
        let frame = settle_on(&ctx, &mut app, screen);
        assert_eq!(columns(&app), 2);
        let edges = column_edges(&ctx, &app, &frame);
        assert_eq!(edges.len(), 2, "{edges:?}");
        assert!((edges[1] - edges[0] - COLUMN_WIDTH - COLUMN_GAP - 8.0).abs() < 1.0);
        let [general, graph, meter] = HEADINGS.map(|heading| text_rect(&frame, heading));
        assert_eq!(graph.top(), general.top(), "Graph is not beside General");
        assert!(meter.left() == graph.left() && meter.top() > graph.top());
        assert_whole_and_centred(&ctx, screen);
        let two = modal_rect(&ctx).height();

        let screen = at(2000.0, two - 40.0);
        let frame = settle_on(&ctx, &mut app, screen);
        assert_eq!(columns(&app), 3);
        let edges = column_edges(&ctx, &app, &frame);
        assert_eq!(edges.len(), 3, "{edges:?}");
        assert_eq!(edges[2] - edges[1], edges[1] - edges[0], "uneven columns");
        let tops = HEADINGS.map(|heading| text_rect(&frame, heading).top());
        assert!(tops[0] == tops[1] && tops[1] == tops[2], "{tops:?}");
        assert_whole_and_centred(&ctx, screen);

        // The same height in a window that holds only two: two, scrolling.
        let screen = at(1100.0, two - 40.0);
        let frame = settle_on(&ctx, &mut app, screen);
        assert_eq!(columns(&app), 2);
        assert_eq!(column_edges(&ctx, &app, &frame).len(), 2);
        let rect = modal_rect(&ctx);
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        // And the layout does not flip from frame to frame.
        for _ in 0..5 {
            frame_on(&ctx, &mut app, screen, vec![]);
            assert_eq!((columns(&app), modal_rect(&ctx)), (2, rect));
        }
    }

    /// The lines that open under a row while it is edited make its column
    /// taller than the window has room for: the list scrolls, in the columns
    /// it had, and nothing moves sideways.
    #[test]
    fn the_columns_stay_while_a_key_is_waited_for_or_asked_about() {
        let one = height_in_one_column();
        let (ctx, mut app) = editor_app(test_app());
        settle_on(&ctx, &mut app, at(2000.0, one - 40.0));
        // Two columns with no room to spare, in a window wide enough for
        // three.
        let screen = at(2000.0, modal_rect(&ctx).height() + SCREEN_MARGIN + 1.0);
        let resting = settle_on(&ctx, &mut app, screen);
        assert_eq!(columns(&app), 2);
        assert_whole_and_centred(&ctx, at(2000.0, screen.height() + 2.0));
        let edges = column_edges(&ctx, &app, &resting);
        let rect = modal_rect(&ctx);
        let capped = |ctx: &egui::Context| {
            let now = modal_rect(ctx);
            assert_eq!((now.left(), now.right()), (rect.left(), rect.right()));
            assert!(screen.contains_rect(now), "{now:?} outside {screen:?}");
            now.height() >= screen.height() - SCREEN_MARGIN - 1.0
        };

        // In the taller column, the graph's.
        let graph = Shortcut::editable_graph().next().expect("a graph action");
        waiting_for(&mut app, graph, Place::Add);
        let waiting = settle_on(&ctx, &mut app, screen);
        assert!(matches!(state(&app), Editing::Capturing { .. }));
        assert_eq!(columns(&app), 2, "the wait for a key changed the columns");
        assert_eq!(column_edges(&ctx, &app, &waiting), edges);
        assert!(capped(&ctx), "the line under the row took no room");

        frame_on(&ctx, &mut app, screen, key_tap(Key::Space));
        let asked = settle_on(&ctx, &mut app, screen);
        assert!(matches!(state(&app), Editing::Conflict { .. }));
        assert_eq!(columns(&app), 2, "the question changed the columns");
        assert_eq!(column_edges(&ctx, &app, &asked), edges);
        assert!(capped(&ctx));
        // The question and its answers are in view.
        assert!(modal_rect(&ctx).contains(asked.centre("Replace")));
        assert!(modal_rect(&ctx).contains(asked.centre("Cancel")));

        frame_on(&ctx, &mut app, screen, key_tap(Key::Escape));
        let back = settle_on(&ctx, &mut app, screen);
        assert_eq!(state(&app), Editing::Resting);
        assert_eq!(columns(&app), 2);
        assert_eq!(column_edges(&ctx, &app, &back), edges);
        assert_eq!(modal_rect(&ctx), rect);
    }

    /// Tab runs down the first column before it enters the second.
    #[test]
    fn tab_walks_a_column_before_the_next() {
        let one = height_in_one_column();
        let (ctx, mut app) = editor_app(test_app());
        let screen = at(2000.0, one - 40.0);
        let frame = settle_on(&ctx, &mut app, screen);
        assert_eq!(columns(&app), 2);
        let second = text_rect(&frame, "Graph").left();
        let mut entered = false;
        let mut last = frame.focused().map(str::to_owned);
        for _ in 0..200 {
            frame_on(&ctx, &mut app, screen, key_tap(Key::Tab));
            let frame = frame_on(&ctx, &mut app, screen, vec![]);
            let Some(label) = frame.focused() else { break };
            let x = frame.centre(label).x;
            if label.contains(':') {
                assert!(
                    !(entered && x < second),
                    "Tab went back to the first column, from {last:?} to {label:?}"
                );
                entered |= x >= second;
            }
            last = Some(label.to_owned());
            // The last chip of the last group: Tab wraps to the title row.
            if label == "LIGHT: add a key" {
                break;
            }
        }
        assert!(entered, "Tab never reached the second column");
        assert_eq!(last.as_deref(), Some("LIGHT: add a key"));
    }

    const MARKER_REMOVE: &str = "Add a marker at the reading on screen: remove N";

    /// The pointer's way to remove a key: the "×" joined to it.
    #[test]
    fn the_cross_beside_a_key_removes_it() {
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "add_marker", &["N", "F13"]);
        let before = settle(&ctx, &mut app);
        // Joined to its key, at its right.
        let (key, cross) = (before.centre(MARKER_N), before.centre(MARKER_REMOVE));
        assert!(cross.x > key.x && cross.y == key.y, "{key:?} {cross:?}");
        // Not on the "+".
        assert!(!before.labels().iter().any(|l| l.contains("remove add")));
        assert_eq!(
            before
                .labels()
                .iter()
                .filter(|l| l.starts_with("Add a marker at the reading on screen: remove"))
                .count(),
            2
        );

        let after = click(&ctx, &mut app, MARKER_REMOVE);
        assert_eq!(saved(&app), [("add_marker", vec!["F13"])]);
        assert_eq!(state(&app), Editing::Resting);
        assert!(!after.has(MARKER_REMOVE));
        click(
            &ctx,
            &mut app,
            "Add a marker at the reading on screen: remove F13",
        );
        assert_eq!(saved(&app), [("add_marker", vec![])]);
    }

    /// The "×" is the pointer's: Tab goes from a key to the next key or the
    /// "+", and the chip that waits for its key or its answer has none.
    #[test]
    fn tab_skips_the_cross_and_a_waiting_chip_has_none() {
        let (ctx, mut app) = editor_app(test_app());
        let first = Slot {
            shortcut: Shortcut::AddMarker,
            place: Place::Key(0),
        };
        settle(&ctx, &mut app);
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
        assert_eq!(settle(&ctx, &mut app).focused(), Some(MARKER_N));
        let next = tap(&ctx, &mut app, Key::Tab, Modifiers::NONE);
        assert_eq!(next.focused(), Some(MARKER_ADD));

        waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
        let waiting = settle(&ctx, &mut app);
        assert!(waiting.has(MARKER_WAITING) && !waiting.has(MARKER_REMOVE));
        // Still there on the other rows.
        assert!(waiting.has("Pause / Resume: remove Space"));
        let asked = tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
        assert!(matches!(state(&app), Editing::Conflict { .. }));
        assert!(!asked.has(MARKER_REMOVE));
    }

    /// Delete and Backspace remove the key that has the focus; pressed for
    /// a chip that was clicked, and so waits for its key, they are that key.
    #[test]
    fn delete_pressed_for_a_clicked_key_is_bound() {
        let (ctx, mut app) = editor_app(test_app());
        click(&ctx, &mut app, MARKER_N);
        assert!(matches!(state(&app), Editing::Capturing { .. }));
        tap(&ctx, &mut app, Key::Delete, Modifiers::NONE);
        assert_eq!(saved(&app), [("add_marker", vec!["Delete"])]);
        assert_eq!(state(&app), Editing::Resting);

        waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
        tap(&ctx, &mut app, Key::Backspace, Modifiers::NONE);
        assert_eq!(saved(&app), [("add_marker", vec!["Delete", "Backspace"])]);
    }

    /// The chords that edit text are refused in whichever shape they come:
    /// as keys, or as the clipboard events egui-winit makes of three of
    /// them. Ctrl+V with nothing to paste comes as its release alone.
    #[test]
    fn every_text_editing_chord_is_refused_in_every_shape() {
        let refused = |events: Vec<egui::Event>, key: &str| {
            let (ctx, mut app) = editor_app(test_app());
            settle(&ctx, &mut app);
            let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
            settle(&ctx, &mut app);
            frame(&ctx, &mut app, events);
            let after = settle(&ctx, &mut app);
            let line = format!("Ctrl+{key} edits text in a field and can't be a shortcut.");
            assert!(after.says(&line), "no {line:?}");
            assert!(
                matches!(state(&app), Editing::Capturing { slot: s, refused: Some(_), .. } if s == slot),
                "Ctrl+{key}: {:?}",
                state(&app)
            );
            assert_eq!(saved(&app), [], "Ctrl+{key} was bound");
            assert_eq!(after.focused(), Some(MARKER_WAITING));
        };
        for (key, name) in [
            (Key::C, "C"),
            (Key::X, "X"),
            (Key::V, "V"),
            (Key::Z, "Z"),
            (Key::Y, "Y"),
            (Key::A, "A"),
        ] {
            refused(key_tap_with(key, CTRL), name);
        }
        refused(vec![egui::Event::Copy], "C");
        refused(vec![egui::Event::Cut], "X");
        refused(vec![egui::Event::Paste("text".to_owned())], "V");
        let image = std::sync::Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::WHITE));
        refused(vec![egui::Event::PasteImage(image)], "V");
        // Nothing to paste: egui-winit swallows the press and sends no
        // event for it, so the release is all there is.
        let release = egui::Event::Key {
            key: Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: CTRL,
        };
        refused(vec![release], "V");
    }

    #[test]
    fn the_instructions_name_the_pointer_way() {
        let (ctx, mut app) = editor_app(test_app());
        let frame = settle(&ctx, &mut app);
        assert!(frame.says("Click a key to change it, × to remove it, + to add one."));
    }

    // --- Global keys ---

    use crate::app::global_keys::fake::Handle;
    use crate::app::global_keys::{GlobalKeys, MARK};
    use crate::app::key_layout;

    const RECORD_R: &str =
        "Toggle recording: Ctrl+R. Press Enter to change, Delete or Backspace to remove";
    const RECORD_ADD: &str = "Toggle recording: add a key";
    const RECORD_WAITING: &str = "Toggle recording: press the key to use, Esc cancels";
    const RECORD_F13_GLOBAL: &str = "Toggle recording: F13, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";

    fn record_add() -> Slot {
        Slot {
            shortcut: Shortcut::ToggleRecording,
            place: Place::Add,
        }
    }

    /// The editor where the system holds global keys.
    fn global_editor() -> (egui::Context, App, Handle) {
        let system = Handle::default();
        let mut app = test_app();
        app.global_keys = GlobalKeys::with(system.backend());
        let (ctx, app) = editor_app(app);
        (ctx, app, system)
    }

    fn f(key: Key) -> Chord {
        Chord::new(Modifiers::NONE, key)
    }

    /// Where no key can be global the "+" adds a key as it always did,
    /// with no menu to pass through.
    #[test]
    fn plus_adds_a_key_directly_where_no_key_can_be_global() {
        let (ctx, mut app) = editor_app(test_app());
        let waiting = click(&ctx, &mut app, RECORD_ADD);
        assert_eq!(
            state(&app),
            Editing::Capturing {
                slot: record_add(),
                global: false,
                refused: None
            }
        );
        assert!(!waiting.has("Add a global key…"));
    }

    #[test]
    fn plus_opens_a_menu_and_a_global_key_is_added_from_it() {
        let (ctx, mut app, system) = global_editor();
        let menu = click(&ctx, &mut app, RECORD_ADD);
        assert_eq!(
            state(&app),
            Editing::Choosing {
                shortcut: Shortcut::ToggleRecording
            }
        );
        assert!(menu.has("Add a key") && menu.has("Add a global key…"));
        assert_eq!(menu.focused(), Some("Add a key"), "{:?}", menu.labels());

        let waiting = click(&ctx, &mut app, "Add a global key…");
        assert_eq!(
            state(&app),
            Editing::Capturing {
                slot: record_add(),
                global: true,
                refused: None
            }
        );
        assert!(!waiting.has("Add a global key…"), "the menu stayed open");
        assert_eq!(waiting.focused(), Some(RECORD_WAITING));
        assert!(waiting.says(
            "Press the key to use while another app has the focus. Esc cancels. If nothing happens, the system keeps that key for itself."
        ));

        let done = tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
        );
        assert_eq!(system.held(), [f(Key::F13)]);
        assert!(done.has(RECORD_F13_GLOBAL), "{:?}", done.labels());
        assert_eq!(done.focused(), Some(RECORD_ADD));
        // A function key is nobody's to type: nothing to warn of.
        assert!(
            !done
                .nodes
                .iter()
                .any(|(_, n)| { n.value().is_some_and(|text| text.contains("no other app")) })
        );
    }

    /// The first choice adds a key of the window's own.
    #[test]
    fn the_menus_first_choice_adds_an_ordinary_key() {
        let (ctx, mut app, system) = global_editor();
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a key");
        tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
        assert_eq!(saved(&app), [("toggle_recording", vec!["Ctrl+R", "F13"])]);
        assert_eq!(system.held(), []);
    }

    /// A global key saved for another meter is written as a row's is: its
    /// key under the mark, not the settings' own spelling of it.
    #[test]
    fn a_global_key_saved_for_another_meter_is_marked() {
        let (ctx, mut app) = editor_app(test_app());
        app.settings.shared.device_family = "ut61eplus".to_owned();
        save(&mut app, "meter:save", &["F14", "Global+Ctrl+F15"]);
        let open = click(&ctx, &mut app, "Keys saved for other meters");
        let keys = format!("F14 / {} Ctrl+F15", global_keys::MARK);
        let said: Vec<_> = open.nodes.iter().filter_map(|(_, n)| n.value()).collect();
        assert!(open.says(&keys), "{said:?}");
    }

    /// The menu by keyboard: Enter on "+" opens it with the keyboard on its
    /// first choice, the arrows move between the two and stop at the ends,
    /// Enter picks, and Esc or Tab leaves for the "+".
    #[test]
    fn the_menu_is_used_from_the_keyboard() {
        let (ctx, mut app, _system) = global_editor();
        settle(&ctx, &mut app);
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(record_add()));
        assert_eq!(settle(&ctx, &mut app).focused(), Some(RECORD_ADD));
        let choosing = Editing::Choosing {
            shortcut: Shortcut::ToggleRecording,
        };

        let menu = tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(state(&app), choosing);
        assert_eq!(menu.focused(), Some("Add a key"));
        let down = tap(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(down.focused(), Some("Add a global key…"));
        let end = tap(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(end.focused(), Some("Add a global key…"));
        let up = tap(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(up.focused(), Some("Add a key"));
        let top = tap(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(top.focused(), Some("Add a key"));

        // Esc leaves the menu, and not the editor under it.
        let left = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert_eq!(state(&app), Editing::Resting);
        assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
        assert_eq!(left.focused(), Some(RECORD_ADD));
        assert!(!left.has("Add a global key…"));

        // So does Tab, in either direction, without walking on.
        for held in [Modifiers::NONE, Modifiers::SHIFT] {
            tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
            assert_eq!(state(&app), choosing);
            let left = tap(&ctx, &mut app, Key::Tab, held);
            assert_eq!(state(&app), Editing::Resting);
            assert_eq!(left.focused(), Some(RECORD_ADD));
        }

        // Down and Enter: the second choice.
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        tap(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(
            state(&app),
            Editing::Capturing {
                slot: record_add(),
                global: true,
                refused: None
            }
        );
        tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+F14"])]
        );
        assert!(saved(&app).len() == 1, "nothing saved behind the menu");
    }

    /// A click elsewhere closes the menu, and so does "+" again.
    #[test]
    fn a_click_elsewhere_closes_the_menu() {
        let (ctx, mut app, _system) = global_editor();
        click(&ctx, &mut app, RECORD_ADD);
        assert!(matches!(state(&app), Editing::Choosing { .. }));
        // On the title, which is no control.
        let title = text_rect(&settle(&ctx, &mut app), "Customize shortcuts").center();
        for events in click_frames(title, egui::PointerButton::Primary) {
            frame(&ctx, &mut app, events);
        }
        let closed = settle(&ctx, &mut app);
        assert_eq!(state(&app), Editing::Resting);
        assert!(!closed.has("Add a global key…"));

        click(&ctx, &mut app, RECORD_ADD);
        assert!(matches!(state(&app), Editing::Choosing { .. }));
        click(&ctx, &mut app, RECORD_ADD);
        assert_eq!(state(&app), Editing::Resting);
        assert!(saved(&app).is_empty());
    }

    /// The menu is no stop of its own: Tab from the key before "+" still
    /// lands on "+", and from "+" on the next row.
    #[test]
    fn the_rows_tab_order_is_what_it_was() {
        let walk = |ctx: &egui::Context, app: &mut App| {
            settle(ctx, app);
            let first = Slot {
                shortcut: Shortcut::ToggleRecording,
                place: Place::Key(0),
            };
            app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
            let mut stops = vec![settle(ctx, app).focused().map(str::to_owned)];
            for _ in 0..2 {
                let next = tap(ctx, app, Key::Tab, Modifiers::NONE);
                stops.push(next.focused().map(str::to_owned));
            }
            stops
        };
        let (ctx, mut app) = editor_app(test_app());
        let plain = walk(&ctx, &mut app);
        let (ctx, mut app, _system) = global_editor();
        let with_menu = walk(&ctx, &mut app);
        assert_eq!(plain, with_menu);
        assert_eq!(plain[0].as_deref(), Some(RECORD_R));
        assert_eq!(plain[1].as_deref(), Some(RECORD_ADD));
        assert!(
            plain[2]
                .as_deref()
                .is_some_and(|l| l.starts_with("Export CSV…"))
        );
    }

    /// A side button of the mouse pressed for a global key is refused, and
    /// the wait goes on.
    #[test]
    fn a_side_button_is_refused_as_a_global_key() {
        let (ctx, mut app, _system) = global_editor();
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        let centre = roomy().center();
        frame(
            &ctx,
            &mut app,
            button_tap(centre, egui::PointerButton::Extra1, Modifiers::NONE),
        );
        let refused = settle(&ctx, &mut app);
        assert!(matches!(
            state(&app),
            Editing::Capturing {
                global: true,
                refused: Some((_, Unbindable::SideButtonGlobal)),
                ..
            }
        ));
        assert!(
            refused.says("Mouse back is a mouse button, and only a key can be a global key."),
            "{:?}",
            refused
                .nodes
                .iter()
                .filter_map(|(_, n)| n.value())
                .collect::<Vec<_>>()
        );
        assert!(saved(&app).is_empty());
    }

    /// A global key that is another action's key is asked about like any
    /// other, and Replace moves it with its kind.
    #[test]
    fn a_global_key_in_use_is_asked_about() {
        let (ctx, mut app, system) = global_editor();
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        let asked = tap(&ctx, &mut app, Key::N, Modifiers::NONE);
        assert!(matches!(
            state(&app),
            Editing::Conflict {
                holder: Shortcut::AddMarker,
                ..
            }
        ));
        assert!(asked.says(
            "N is the key for “Add a marker at the reading on screen”. Replace takes it from there."
        ));
        click(&ctx, &mut app, "Replace");
        assert_eq!(
            saved(&app),
            [
                ("add_marker", vec![]),
                ("toggle_recording", vec!["Ctrl+R", "Global+N"])
            ]
        );
        assert_eq!(system.held(), [f(Key::N)]);

        // And the reverse: the global key pressed for another action's
        // ordinary key. The system gave it back for the wait, so the press
        // arrives.
        click(&ctx, &mut app, MARKER_ADD);
        click(&ctx, &mut app, "Add a key");
        assert_eq!(system.held(), [], "held while a key is waited for");
        tap(&ctx, &mut app, Key::N, Modifiers::NONE);
        assert!(matches!(
            state(&app),
            Editing::Conflict {
                holder: Shortcut::ToggleRecording,
                ..
            }
        ));
        click(&ctx, &mut app, "Replace");
        assert_eq!(saved(&app), []);
        settle(&ctx, &mut app);
        assert_eq!(system.held(), []);
    }

    /// While a chip waits the system holds no key, and holds them again
    /// once the wait is over.
    #[test]
    fn the_global_keys_are_given_back_while_a_chip_waits() {
        let (ctx, mut app, system) = global_editor();
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
        settle(&ctx, &mut app);
        assert_eq!(system.held(), [f(Key::F13)]);
        click(&ctx, &mut app, RECORD_F13_GLOBAL);
        assert!(matches!(
            state(&app),
            Editing::Capturing { global: true, .. }
        ));
        assert_eq!(system.held(), []);
        // Its own key pressed again changes nothing, and it is held again.
        tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
        );
        settle(&ctx, &mut app);
        assert_eq!(system.held(), [f(Key::F13)]);
        // A key changed stays the kind it was.
        click(&ctx, &mut app, RECORD_F13_GLOBAL);
        tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+F14"])]
        );
        settle(&ctx, &mut app);
        assert_eq!(system.held(), [f(Key::F14)]);
    }

    /// `key` pressed and released where a US keyboard has `position`: on
    /// AZERTY, `A` at `Q`.
    fn tap_at(ctx: &egui::Context, app: &mut App, key: Key, position: Key) -> TestFrame {
        let events = [true, false].map(|pressed| egui::Event::Key {
            key,
            physical_key: Some(position),
            pressed,
            repeat: false,
            modifiers: CTRL | Modifiers::ALT,
        });
        frame(ctx, app, events.to_vec());
        settle(ctx, app)
    }

    /// A global key remembers where on the keyboard it was pressed, for a
    /// system that holds a key by its place; the chip and the file name
    /// the key by what it types. A key of the window's own remembers it
    /// too, even where a US keyboard has the key there: it answers there.
    #[test]
    fn a_global_key_remembers_where_it_was_pressed() {
        let (ctx, mut app, system) = global_editor();
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        let done = tap_at(&ctx, &mut app, Key::A, Key::Q);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@Q"])]
        );
        let chip = "Toggle recording: Ctrl+Alt+A, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
        assert!(done.has(chip), "{:?}", done.labels());
        let ctrl_alt_a = Chord::new(CTRL | Modifiers::ALT, Key::A);
        assert_eq!(system.held(), [ctrl_alt_a]);
        assert_eq!(system.last_position(), Some(Key::Q));

        // Given again by a press elsewhere, it is held there.
        click(&ctx, &mut app, chip);
        tap_at(&ctx, &mut app, Key::A, Key::W);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@W"])]
        );
        assert_eq!(system.held(), [ctrl_alt_a]);
        assert_eq!(system.last_position(), Some(Key::W));

        // Pressed where a US keyboard has it, there is nothing to keep;
        // nor where the system does not say where.
        click(&ctx, &mut app, chip);
        tap_at(&ctx, &mut app, Key::A, Key::A);
        let plain = [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A"])];
        assert_eq!(saved(&app), plain);
        assert_eq!(system.last_position(), None);
        click(&ctx, &mut app, chip);
        tap_at(&ctx, &mut app, Key::A, Key::Q);
        click(&ctx, &mut app, chip);
        tap(&ctx, &mut app, Key::A, CTRL | Modifiers::ALT);
        assert_eq!(saved(&app), plain);

        // A key of the window's own.
        click(&ctx, &mut app, MARKER_ADD);
        click(&ctx, &mut app, "Add a key");
        tap_at(&ctx, &mut app, Key::B, Key::N);
        assert_eq!(saved(&app)[0], ("add_marker", vec!["N", "Ctrl+Alt+B@N"]));
        click(&ctx, &mut app, MARKER_ADD);
        click(&ctx, &mut app, "Add a key");
        tap_at(&ctx, &mut app, Key::Num0, Key::Num0);
        assert_eq!(
            saved(&app)[0],
            ("add_marker", vec!["N", "Ctrl+Alt+B@N", "Ctrl+Alt+0@0"])
        );
    }

    /// A key of the window's given by a press reads as the keyboard prints
    /// the key at that place, on its chip and in what the editor says of
    /// it: AZERTY's `:` key pressed with Ctrl and Alt is `Period` to egui.
    #[test]
    fn a_window_key_reads_as_the_keyboard_prints_it() {
        let (ctx, mut app, _system) = global_editor();
        let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
        app.key_layout = layout.backend();
        click(&ctx, &mut app, MARKER_ADD);
        click(&ctx, &mut app, "Add a key");
        let done = tap_at(&ctx, &mut app, Key::Period, Key::Period);
        assert_eq!(
            saved(&app)[0],
            ("add_marker", vec!["N", "Ctrl+Alt+.@Period"])
        );
        let chip = "Add a marker at the reading on screen: Ctrl+Alt+:. Press Enter to change, Delete or Backspace to remove";
        assert!(done.has(chip), "{:?}", done.labels());
        // The same key pressed for another action: asked about under the
        // same name.
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a key");
        let asked = tap_at(&ctx, &mut app, Key::Period, Key::Period);
        assert!(matches!(state(&app), Editing::Conflict { .. }));
        let question = "Ctrl+Alt+: is the key for “Add a marker at the reading on screen”. Replace takes it from there.";
        assert!(asked.says(question), "{:?}", values(&asked));
    }

    /// The place goes with the key through the question a key in use
    /// asks, and a reset leaves nothing of it.
    #[test]
    fn a_position_survives_replace_and_not_a_reset() {
        let (ctx, mut app, system) = global_editor();
        save(&mut app, "add_marker", &["Ctrl+Alt+A"]);
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        tap_at(&ctx, &mut app, Key::A, Key::Q);
        assert!(matches!(state(&app), Editing::Conflict { .. }));
        click(&ctx, &mut app, "Replace");
        assert_eq!(
            saved(&app),
            [
                ("add_marker", vec![]),
                ("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@Q"])
            ]
        );
        assert_eq!(system.last_position(), Some(Key::Q));
        shortcuts::reset(
            &mut app.settings.keybindings,
            &app.keymap,
            Shortcut::ToggleRecording,
        );
        assert_eq!(saved(&app), [("add_marker", vec![])]);
        settle(&ctx, &mut app);
        assert_eq!(system.held(), []);
    }

    fn values(frame: &TestFrame) -> Vec<&str> {
        frame.nodes.iter().filter_map(|(_, n)| n.value()).collect()
    }

    /// The notes under a row, for as long as they hold: a held key that
    /// types, a key the system refused, a system with no global keys.
    #[test]
    fn a_rows_global_keys_are_explained_under_it() {
        use crate::app::global_keys::Refusal;
        const TYPING: &str = "While this app runs, no other app receives N: it can't be typed anywhere else. A key pressed with Ctrl or Alt, or a function key, avoids that.";
        const TAKEN: &str = "Another app already holds F13 wherever the focus is, so this app does not receive it. Choose another key.";
        const NO_KEY: &str = "This keyboard has no F14 key the system can hold, so it only works while this window has the focus.";
        const FAILED: &str =
            "The system no longer holds F15, so it only works while this window has the focus.";
        const UNSUPPORTED: &str = "This system gives apps no global keys, so F13 only works while this window has the focus.";

        let (ctx, mut app, system) = global_editor();
        system.refuse(f(Key::F13), Refusal::Taken);
        system.refuse(f(Key::F14), Refusal::NoSuchKey);
        save(
            &mut app,
            "toggle_recording",
            &[
                "Global+N",
                "Global+F13",
                "Global+F14",
                "Global+F15",
                "Global+Ctrl+Alt+R",
            ],
        );
        let shown = settle(&ctx, &mut app);
        for note in [TYPING, TAKEN, NO_KEY] {
            assert!(shown.says(note), "{note:?} missing: {:?}", values(&shown));
        }
        assert!(!shown.says(FAILED));
        system.lose(f(Key::F15), Refusal::Failed);
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.says(FAILED), "{:?}", values(&shown));
        // None for the held key that types nothing.
        assert!(
            !values(&shown)
                .iter()
                .any(|text| text.contains("Ctrl+Alt+R")),
            "{:?}",
            values(&shown)
        );

        // A note leaves with its key.
        save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+R"]);
        let shown = settle(&ctx, &mut app);
        assert!(!shown.says(TYPING) && !shown.says(TAKEN));

        // Without a backend the key is marked and explained all the same:
        // a settings file from another session.
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "toggle_recording", &["Global+F13"]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.says(UNSUPPORTED), "{:?}", values(&shown));
        assert!(shown.has(RECORD_F13_GLOBAL));
    }

    /// On a desktop that decides about global keys itself: the key waits
    /// for its answer under a note, a key granted as another shows on its
    /// chip under the desktop's name with a note, and a key not granted
    /// says so. The settings keep the key that was pressed throughout.
    #[test]
    fn a_desktops_answer_is_waited_for_and_shown() {
        const PENDING: &str = "Waiting for the desktop to confirm F13. It may show a dialog of its own, where it can also be given another key.";
        const GRANTED_AS: &str = "F13 was asked for, and the desktop assigned Super+R instead. The desktop's keyboard settings can change it.";
        const DENIED: &str = "The desktop did not grant F13 as a global key, so it only works while this window has the focus. To ask again, remove it and add it again.";
        const RECORD_SUPER_R: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";

        let (ctx, mut app, system) = global_editor();
        system.ask_the_desktop();
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        assert_eq!(system.asked(), 0, "asked while the chip waits");
        tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
        let shown = settle(&ctx, &mut app);
        assert_eq!(system.waiting().len(), 1);
        assert_eq!(system.sets_sent(), 1);
        assert!(shown.says(PENDING), "{:?}", values(&shown));
        assert!(shown.has(RECORD_F13_GLOBAL), "{:?}", shown.labels());

        system.grant(f(Key::F13), Some("Super+R"));
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert!(!shown.says(PENDING));
        assert!(shown.says(GRANTED_AS), "{:?}", values(&shown));
        assert!(shown.has(RECORD_SUPER_R), "{:?}", shown.labels());
        assert!(!shown.has(RECORD_F13_GLOBAL));
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
        );

        // Granted as asked after all: the chip is the key's own, no note.
        system.grant(f(Key::F13), None);
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.has(RECORD_F13_GLOBAL), "{:?}", shown.labels());
        assert!(!shown.says(GRANTED_AS));

        // Another key, which the desktop does not grant.
        let (ctx, mut app, system) = global_editor();
        system.ask_the_desktop();
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
        settle(&ctx, &mut app);
        system.deny(f(Key::F13));
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.says(DENIED), "{:?}", values(&shown));
        assert!(shown.has(RECORD_F13_GLOBAL));
    }

    /// A key the system holds under another key's name is written as the
    /// keyboard prints it, in the editor and in the help, with no note:
    /// AZERTY's `:` key pressed with Ctrl and Alt, which egui calls `.`.
    /// The settings keep the chord.
    #[test]
    fn a_global_key_is_written_as_the_keyboard_prints_it() {
        const AS_PRINTED: &str = "Toggle recording: Ctrl+Alt+:, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
        const AS_NAMED: &str = "Toggle recording: Ctrl+Alt+., works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
        let colon = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::Period).normalised(false);
        let help_row = |ctx: &egui::Context, app: &App| {
            shortcuts::help_rows(&app.keymap, ctx, &app.l10n, false, false)
                .map(|(key, ..)| key)
                .find(|key| key.contains("Ctrl+Alt"))
        };

        let azerty = || key_layout::fake::Layout::typing(key_layout::fake::AZERTY).backend();
        let (ctx, mut app, system) = global_editor();
        system.hold_by_place();
        app.key_layout = azerty();
        save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.has(AS_PRINTED), "{:?}", shown.labels());
        assert!(!shown.says("instead"), "{:?}", values(&shown));
        assert_eq!(
            help_row(&ctx, &app),
            Some(global_keys::marked("Ctrl+Alt+:"))
        );
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Global+Ctrl+Alt+."])]
        );

        // The same key on a keyboard that prints what egui calls it, and
        // one the system does not hold: the chord's own name.
        let (ctx, mut app, system) = global_editor();
        system.hold_by_place();
        app.key_layout = key_layout::fake::Layout::typing(key_layout::fake::US).backend();
        save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.has(AS_NAMED), "{:?}", shown.labels());
        assert_eq!(
            help_row(&ctx, &app),
            Some(global_keys::marked("Ctrl+Alt+."))
        );
        let (ctx, mut app, system) = global_editor();
        system.hold_by_place();
        app.key_layout = azerty();
        system.refuse(colon, Refusal::Taken);
        save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.has(AS_NAMED), "{:?}", shown.labels());
    }

    /// The user switches keyboard layouts with the window open: the labels
    /// are the new layout's at the next frame, and the system is asked
    /// again for the keys it holds at a place.
    #[test]
    fn a_layout_switch_reaches_the_labels_and_the_global_keys() {
        const MARKER: &str = "Add a marker at the reading on screen";
        let chip = |action: &str, key: &str, global: bool| {
            let global = if global {
                ", works while another app has the focus"
            } else {
                ""
            };
            format!("{action}: {key}{global}. Press Enter to change, Delete or Backspace to remove")
        };
        let (ctx, mut app, system) = global_editor();
        system.hold_by_place();
        let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
        app.key_layout = layout.backend();
        save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
        save(&mut app, "add_marker", &["A@Q", "Shift+1@1"]);
        let shown = settle(&ctx, &mut app);
        for label in [
            chip("Toggle recording", "Ctrl+Alt+:", true),
            chip(MARKER, "A", false),
            chip(MARKER, "1", false),
        ] {
            assert!(shown.has(&label), "{label}: {:?}", shown.labels());
        }
        let asked = system.asked();

        layout.switch_to(key_layout::fake::US);
        let shown = settle(&ctx, &mut app);
        for label in [
            chip("Toggle recording", "Ctrl+Alt+.", true),
            chip(MARKER, "Q", false),
            chip(MARKER, "!", false),
        ] {
            assert!(shown.has(&label), "{label}: {:?}", shown.labels());
        }
        assert_eq!(system.asked(), asked + 1, "asked again at the place");
        settle(&ctx, &mut app);
        assert_eq!(system.asked(), asked + 1);
    }

    /// The keymap is brought in line once a frame: the frame's later calls
    /// leave a layout switch to the next frame, unless the settings changed,
    /// which is taken at once.
    #[test]
    fn the_keymap_is_brought_in_line_once_a_frame() {
        let (ctx, mut app, system) = global_editor();
        system.hold_by_place();
        let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
        app.key_layout = layout.backend();
        save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
        settle(&ctx, &mut app);
        app.sync_keymap(&ctx);
        let asked = system.asked();

        layout.switch_to(key_layout::fake::US);
        app.sync_keymap(&ctx);
        assert_eq!(system.asked(), asked, "the same frame");
        save(&mut app, "add_marker", &["Global+B"]);
        app.sync_keymap(&ctx);
        // The new key, and the key at the place the switch moved.
        assert_eq!(system.asked(), asked + 2, "at once");
        settle(&ctx, &mut app);
        assert_eq!(system.asked(), asked + 2);
    }

    // --- A desktop that picks the key itself ---

    const RECORD_DESKTOPS_SETTINGS: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to change it in the desktop's shortcut settings, Delete or Backspace to remove";
    const RECORD_DESKTOPS_ASK: &str = "Toggle recording: Desktop's choice, works while another app has the focus. Press Enter to have the desktop ask for the key again, Delete or Backspace to remove";
    const DESKTOP_PENDING: &str =
        "Waiting for the desktop, which shows a dialog of its own to choose the key in.";
    const DESKTOP_DENIED: &str =
        "The desktop assigned no key to this action. Click the key to have it ask again.";
    const LEFT: &str = "The desktop may still list the removed global key in its own settings: remove it there as well.";

    fn picking_editor(how: Change) -> (egui::Context, App, Handle) {
        let (ctx, app, system) = global_editor();
        system.pick_the_keys(how);
        (ctx, app, system)
    }

    fn desktops(shortcut: Shortcut) -> Chord {
        BoundKey::desktops(shortcut).chord
    }

    /// The chord of the key of the desktop's choosing `shortcut` has.
    fn added_desktops(app: &App, shortcut: Shortcut) -> Chord {
        let keys = app.keymap.bound_keys(shortcut);
        keys.iter().find(|key| key.is_desktops()).unwrap().chord
    }

    /// Where the desktop picks the key, a global key is added without one
    /// being pressed here: the desktop is asked at once, the chip waits
    /// under a note and then shows the desktop's words for the key.
    #[test]
    fn a_global_key_is_added_without_a_press_where_the_desktop_picks() {
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        let menu = click(&ctx, &mut app, RECORD_ADD);
        assert!(menu.has("Add a global key…"));
        click(&ctx, &mut app, "Add a global key…");
        assert_eq!(state(&app), Editing::Resting, "a key is waited for");
        // Saved with a token of its own.
        let record = added_desktops(&app, Shortcut::ToggleRecording);
        let written = record.written(false);
        assert!(written.starts_with("Global~"), "{written}");
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", written.as_str()])]
        );
        let shown = settle(&ctx, &mut app);
        assert_eq!(system.waiting().len(), 1);
        assert_eq!(system.sets_sent(), 1);
        assert!(shown.says(DESKTOP_PENDING), "{:?}", values(&shown));
        // The chip has the keyboard, and says what a click does meanwhile.
        assert!(shown.has(RECORD_DESKTOPS_ASK), "{:?}", shown.labels());
        assert_eq!(shown.focused(), Some(RECORD_DESKTOPS_ASK));
        assert!(app.toasts.is_empty());

        system.grant(record, Some("Super+R"));
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert!(!shown.says(DESKTOP_PENDING));
        assert!(shown.has(RECORD_DESKTOPS_SETTINGS), "{:?}", shown.labels());
        // No note: not the one of a key the desktop changed, and not the
        // warning of a key that types, which the app cannot know it does.
        assert!(
            !values(&shown)
                .iter()
                .any(|v| v.contains("assigned") || v.contains("typed")),
            "{:?}",
            values(&shown)
        );

        // Asked for again, the action keeps the one it has.
        click(&ctx, &mut app, RECORD_ADD);
        let again = click(&ctx, &mut app, "Add a global key…");
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", written.as_str()])]
        );
        assert_eq!(system.asked(), 1);
        assert_eq!(again.focused(), Some(RECORD_DESKTOPS_SETTINGS));
    }

    const TURNED_DOWN: &str =
        "The desktop assigned no key to “Toggle recording”, so its global key was removed.";

    /// A key of the desktop's choosing the user turns down, by dismissing
    /// the desktop's dialog or leaving the key out of it, is taken from the
    /// settings and said to be: it has no key of its own, and kept it would
    /// only be asked for again at every start. The keyboard stays on the
    /// row, and nothing more is asked of the desktop.
    #[test]
    fn a_desktops_key_turned_down_is_removed() {
        // Right after it was added.
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        settle(&ctx, &mut app);
        let added = added_desktops(&app, Shortcut::ToggleRecording);
        system.deny(added);
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
        assert_eq!(app.toasts.messages(), [TURNED_DOWN]);
        assert!(!shown.says(DESKTOP_DENIED) && !shown.says(DESKTOP_PENDING));
        assert_eq!(shown.focused(), Some(RECORD_ADD));
        assert_eq!(state(&app), Editing::Resting);
        assert_eq!((system.sets_sent(), system.waiting().len()), (1, 0));

        // At the start, from the settings, with the editor shut; a key
        // with a key of its own in the same set stays, refused.
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        app.shortcut_help.editor = None;
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        save(&mut app, "add_marker", &["Global+F13"]);
        frame(&ctx, &mut app, vec![]);
        system.deny(desktops(Shortcut::ToggleRecording));
        system.deny(f(Key::F13));
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(saved(&app), [("add_marker", vec!["Global+F13"])]);
        assert_eq!(app.toasts.messages(), [TURNED_DOWN]);
        assert_eq!(system.sets_sent(), 1);
    }

    /// A key of the desktop's choosing lost any other way stays in the
    /// settings: they may serve a session where the desktop answers.
    #[test]
    fn a_desktops_key_is_kept_when_the_desktop_fails() {
        let record = desktops(Shortcut::ToggleRecording);
        let kept = [("toggle_recording", vec!["Ctrl+R", "Global"])];
        // No portal on this desktop after all.
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        system.vanish();
        frame(&ctx, &mut app, vec![]);
        settle(&ctx, &mut app);
        assert_eq!(saved(&app), kept);
        assert!(app.toasts.is_empty());
        // The desktop stopped answering, before its answer and after.
        for granted in [false, true] {
            let (ctx, mut app, system) = picking_editor(Change::Settings);
            save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
            settle(&ctx, &mut app);
            if granted {
                system.grant(record, Some("Super+R"));
                settle(&ctx, &mut app);
                system.lose(record, Refusal::Failed);
            } else {
                system.fail(record);
            }
            frame(&ctx, &mut app, vec![]);
            settle(&ctx, &mut app);
            assert_eq!(saved(&app), kept, "{granted}");
            assert!(app.toasts.is_empty());
        }
    }

    /// A key of the desktop's choosing removed and added again is another
    /// key: the desktop, which remembers the one it gave the old one and
    /// would give it again without asking, is asked for one it has never
    /// seen. The settings keep which, so the next start asks for the same.
    #[test]
    fn a_desktops_key_added_again_is_asked_for_as_another() {
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        settle(&ctx, &mut app);
        let first = added_desktops(&app, Shortcut::ToggleRecording);
        assert_eq!(system.waiting()[0].0, first);
        system.grant(first, Some("Super+R"));
        settle(&ctx, &mut app);
        click(&ctx, &mut app, "Toggle recording: remove Super+R");
        settle(&ctx, &mut app);
        assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
        // Time passes between a removal and the next click.
        std::thread::sleep(std::time::Duration::from_millis(2));
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        settle(&ctx, &mut app);
        let second = added_desktops(&app, Shortcut::ToggleRecording);
        assert_ne!(second, first);
        assert_ne!(second.desktops_token(), None);
        assert_eq!(system.waiting().len(), 1);
        assert_eq!(system.waiting()[0].0, second);

        // Started again on the settings as saved: the same key.
        let keymap = shortcuts::Keymap::new(&app.settings.keybindings, false);
        let reread = keymap.bound_keys(Shortcut::ToggleRecording);
        assert!(reread.iter().any(|key| key.chord == second));
        // And settings from before there were tokens: the key they had.
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        let old = added_desktops(&app, Shortcut::ToggleRecording);
        assert_eq!(old, desktops(Shortcut::ToggleRecording));
    }

    /// A click on the desktop's key, or Enter, waits for no key: it opens
    /// the desktop's settings where it has them, and has it ask again
    /// where not, or where it assigned none.
    #[test]
    fn a_click_on_the_desktops_key_goes_to_the_desktop() {
        let record = desktops(Shortcut::ToggleRecording);
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        system.grant(record, Some("Super+R"));
        settle(&ctx, &mut app);
        let clicked = click(&ctx, &mut app, RECORD_DESKTOPS_SETTINGS);
        assert_eq!(state(&app), Editing::Resting);
        assert_eq!(system.changes(), [Change::Settings]);
        assert_eq!(clicked.focused(), Some(RECORD_DESKTOPS_SETTINGS));
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!(state(&app), Editing::Resting);
        assert_eq!(system.changes(), [Change::Settings; 2]);
        assert_eq!(system.sets_sent(), 1);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global"])]
        );

        // A key the desktop held, lost to a dialog dismissed since: it
        // stays, and the note says how to ask again.
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        system.grant(record, Some("Super+R"));
        settle(&ctx, &mut app);
        system.lose(record, Refusal::Denied);
        frame(&ctx, &mut app, vec![]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.says(DESKTOP_DENIED), "{:?}", values(&shown));
        click(&ctx, &mut app, RECORD_DESKTOPS_ASK);
        let shown = settle(&ctx, &mut app);
        assert_eq!(system.changes(), [Change::AskAgain]);
        assert_eq!(system.sets_sent(), 2);
        assert!(shown.says(DESKTOP_PENDING), "{:?}", values(&shown));

        // A desktop with no settings to open: its dialog again.
        const HELD_ASK: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to have the desktop ask for the key again, Delete or Backspace to remove";
        let (ctx, mut app, system) = picking_editor(Change::AskAgain);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        system.grant(record, Some("Super+R"));
        settle(&ctx, &mut app);
        click(&ctx, &mut app, HELD_ASK);
        let shown = settle(&ctx, &mut app);
        assert_eq!(system.changes(), [Change::AskAgain]);
        assert!(shown.says(DESKTOP_PENDING), "{:?}", values(&shown));
        assert_eq!(state(&app), Editing::Resting);
    }

    /// Settings that ask for the desktop's key, on a system where the app
    /// names the key or none is held: the entry stays, its chip says what
    /// to do, a click waits for the key to use and × removes it.
    #[test]
    fn the_desktops_key_asks_for_a_key_where_no_desktop_picks() {
        const CHIP: &str = "Toggle recording: Desktop's choice, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
        const NEEDS: &str =
            "On this system a global key is chosen here: click the key, then press the one to use.";
        let (ctx, mut app, system) = global_editor();
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        let shown = settle(&ctx, &mut app);
        assert!(shown.says(NEEDS), "{:?}", values(&shown));
        assert!(shown.has(CHIP), "{:?}", shown.labels());
        assert_eq!(system.asked(), 0);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global"])]
        );
        click(&ctx, &mut app, CHIP);
        assert!(matches!(
            state(&app),
            Editing::Capturing { global: true, .. }
        ));
        tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
        let shown = settle(&ctx, &mut app);
        assert_eq!(
            saved(&app),
            [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
        );
        assert_eq!(system.held(), [f(Key::F13)]);
        assert!(!shown.says(NEEDS));

        // No global keys at all.
        let (ctx, mut app) = editor_app(test_app());
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        let shown = settle(&ctx, &mut app);
        assert!(
            shown.says("This system gives apps no global keys, so this one does nothing here."),
            "{:?}",
            values(&shown)
        );
        click(&ctx, &mut app, "Toggle recording: remove Desktop's choice");
        // Its default key alone is no entry at all.
        assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
        assert!(app.toasts.is_empty());
    }

    /// A key taken back from a desktop that picks its keys may stay on the
    /// desktop's own list: the removal says so, and so does the reset.
    #[test]
    fn a_removed_key_is_said_to_stay_with_the_desktop() {
        let record = desktops(Shortcut::ToggleRecording);
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        system.grant(record, Some("Super+R"));
        settle(&ctx, &mut app);
        click(&ctx, &mut app, "Toggle recording: remove Super+R");
        settle(&ctx, &mut app);
        assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
        assert_eq!(system.held(), []);
        assert_eq!(app.toasts.messages(), [LEFT]);

        // The reset says it in its own message, once.
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        save(&mut app, "add_marker", &["Global+F13"]);
        settle(&ctx, &mut app);
        click(&ctx, &mut app, RESET);
        click(&ctx, &mut app, "Reset every shortcut");
        settle(&ctx, &mut app);
        assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
        assert_eq!(system.waiting().len(), 0);
        assert_eq!(
            app.toasts.messages(),
            [
                "Shortcuts are back to their defaults. The desktop may still list the global keys in its own settings: remove them there as well."
            ]
        );

        // Where the system holds a key only while asked, nothing stays.
        let (ctx, mut app, _system) = global_editor();
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
        settle(&ctx, &mut app);
        click(&ctx, &mut app, RESET);
        click(&ctx, &mut app, "Reset every shortcut");
        settle(&ctx, &mut app);
        assert_eq!(
            app.toasts.messages(),
            ["Shortcuts are back to their defaults"]
        );
    }

    /// The desktop is asked once for a run of edits, each when its key is
    /// in, and never while a chip waits.
    #[test]
    fn the_desktop_is_asked_when_a_capture_completes() {
        let (ctx, mut app, system) = global_editor();
        system.ask_the_desktop();
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
        settle(&ctx, &mut app);
        assert_eq!(system.sets_sent(), 1);
        system.grant(f(Key::F13), None);
        settle(&ctx, &mut app);

        // The chip clicked and the wait given up: nothing is asked.
        click(&ctx, &mut app, RECORD_F13_GLOBAL);
        assert!(matches!(state(&app), Editing::Capturing { .. }));
        assert_eq!(system.held(), [f(Key::F13)], "given back for the wait");
        tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!(system.sets_sent(), 1);
        assert_eq!(system.asked(), 1);

        // A second global key: asked for once its key is pressed.
        click(&ctx, &mut app, RECORD_ADD);
        click(&ctx, &mut app, "Add a global key…");
        settle(&ctx, &mut app);
        assert_eq!(system.asked(), 1);
        tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
        settle(&ctx, &mut app);
        assert_eq!(system.asked(), 2);
        assert_eq!(system.sets_sent(), 2);
    }

    /// The help's tables mark a global key and say what the mark means.
    #[test]
    fn the_help_marks_a_global_key() {
        const LEGEND: &str = "\u{1F310} marks a key that works while another app has the focus.";
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = test_app();
        app.shortcut_help.open = true;
        let plain = settle(&ctx, &mut app);
        assert!(!plain.says(LEGEND));
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
        let help = settle(&ctx, &mut app);
        let keys = format!("Ctrl+R / {MARK} F13");
        assert!(help.says(&keys), "{:?}", values(&help));
        assert!(help.says(LEGEND), "{:?}", values(&help));
    }
}
