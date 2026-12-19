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

use crate::a11y::ResponseA11yExt;
use crate::app::App;
use crate::app::controls::meter_buttons::{Buttons, MeterAction, is_shared};
use crate::app::controls::remote::{split_corners, split_gap};
use crate::app::shortcuts::global_keys::{self, Change, KeyState, Refusal};
use crate::app::shortcuts::help::{
    COLUMN_GAP, Heights, MOST_COLUMNS, SCREEN_MARGIN, SECTIONS, TitleAction, column_sections,
    columns_for, reset_action, scroll_by, title_row,
};
use crate::app::shortcuts::{self, BoundKey, Chord, GraphKeys, Shortcut, SideButton, Unbindable};
use crate::app::toast::ERROR_GLYPH;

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
pub(in crate::app) enum Place {
    Key(usize),
    Add,
}

/// One chip of the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct Slot {
    pub(in crate::app) shortcut: Shortcut,
    pub(in crate::app) place: Place,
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
pub(in crate::app) enum Editing {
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
pub(in crate::app) enum Target {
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
pub(in crate::app) struct EditorLayout {
    /// Each group as tall as it was drawn. Zero until measured.
    group_heights: Heights,
    /// What the modal is taller than its list by — the title, the
    /// instructions and the foot — in one, two and three columns: their
    /// text wraps less in a wider modal. Zero until measured in `room`.
    /// With the latest alone, a list that fits one column only under the
    /// shorter head of two would change columns every frame.
    chrome: [f32; 3],
    /// The room `chrome` was measured in.
    room: egui::Vec2,
    /// How many columns last frame was drawn in, and which groups each
    /// held ([`column_sections`]).
    columns: usize,
    split: Vec<(usize, usize)>,
}

impl Default for EditorLayout {
    fn default() -> Self {
        Self {
            group_heights: [0.0; SECTIONS],
            chrome: [0.0; 3],
            room: egui::Vec2::ZERO,
            columns: 1,
            split: Vec::new(),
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
        let most = MOST_COLUMNS;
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
pub(in crate::app) struct Editor {
    pub(in crate::app) state: Editing,
    pub(in crate::app) focus: Option<Target>,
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
    pub(in crate::app) fn opened() -> Self {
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
    /// The key the desktop holds in this one's place, as written, which the
    /// chip then shows: the key that works.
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
    pub(in crate::app) fn shortcut_editor_waits(&self) -> bool {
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
    pub(in crate::app) fn handle_shortcut_editor_keys(&mut self, ctx: &egui::Context) {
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
    pub(in crate::app) fn drop_turned_down_key(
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
    pub(in crate::app) fn shortcuts_changed(&self) -> bool {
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
                        .map(|picked| picked.text(ctx, &self.l10n)),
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
                let granted = granted.map(|picked| picked.text(ctx, l10n));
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
    pub(super) fn editor_meter_actions(&self) -> Vec<MeterAction> {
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
    pub(in crate::app) fn meter_heading(&self) -> String {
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
                heading: tr!(l10n, "shortcuts-edit-graph-navigation").into_owned(),
                caption: None,
                rows: rows(&mut Shortcut::editable_graph_of(GraphKeys::Navigation)),
            },
            Group {
                heading: tr!(l10n, "shortcuts-edit-graph-overlays").into_owned(),
                caption: None,
                rows: rows(&mut Shortcut::editable_graph_of(GraphKeys::Overlays)),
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
    pub(in crate::app) fn show_shortcut_editor(&mut self, ctx: &egui::Context) {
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
        let split = column_sections(layout.group_heights, columns, gap.y);
        if columns != layout.columns || split != layout.split {
            layout.columns = columns;
            layout.split.clone_from(&split);
            // The modal widens from last frame's left edge, off centre, and
            // a group moved to another column is laid out anew: not a frame
            // to show, as in the help.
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
                    // whole groups, split as the help's sections are.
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
                self.shortcut_help.scroll = crate::app::HelpScroll::Top;
            }
            Some(Act::Close) => self.close_shortcut_help(),
        }
        if closing && self.shortcut_help.open {
            self.close_shortcut_help();
        }
    }
}

#[cfg(test)]
mod tests;
