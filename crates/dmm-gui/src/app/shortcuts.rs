//! Application keyboard shortcuts: what each does, the handler that
//! dispatches a press, and the rows the help modal shows.
//!
//! `table.rs` has a row for each action, and says how to add one. The
//! [`Keymap`] built from it and from the keys the user saved is the single
//! source of truth: `handle_keyboard_shortcuts` walks it to dispatch key
//! presses, `help_rows` renders the same shortcuts into the help modal's
//! grids, and every hover that names a key reads it here.
//!
//! The graph's keys are rows like any other: a press becomes a
//! [`GraphAction`] the graph acts on when it is drawn, and the graph is
//! handed the keys' text for its hovers ([`graph_key_text`]).

mod chord;
mod edit;
pub(super) mod editor;
pub(super) mod global_keys;
pub(super) mod help;
pub(super) mod key_layout;
mod keymap;
mod places;
mod table;

use std::borrow::Cow;

pub(super) use chord::{BoundKey, Chord, SideButton, Trigger, Unbindable};
pub(super) use edit::{assign, remove, reset, reset_all};
use global_keys::Picked;
pub(super) use keymap::Keymap;

use places::Labels;
use table::Section;

use crate::graph::{GraphAction, KeyText};
use crate::l10n::key_name;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Key, Modifiers};

use super::controls::meter_buttons::{Buttons, MeterAction, is_shared};
use super::export::ExportFormat;
use super::toast::Toast;
use super::{App, BigMeterMode, ConnectionState};

/// What a key press does, independent of the keys bound to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shortcut {
    ConnectToggle,
    Quit,
    ClearSession,
    ToggleRecording,
    CycleBigMeter,
    ToggleSettings,
    ToggleAlwaysOnTop,
    ToggleDecorations,
    /// One of the files Export… writes. All but the CSV have no key until
    /// the user gives them one.
    Export(ExportFormat),
    ImportFile,
    ToggleFullscreen,
    Minimize,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Close,
    TogglePause,
    ToggleHelp,
    AddMarker,
    AddMarkerAndNote,
    /// One of the graph's keys: the graph acts on it when it is drawn.
    Graph(GraphAction),
    /// One of the meter's buttons, which has no key until the user gives it
    /// one.
    Meter(MeterAction),
}

/// What a focused widget keeps of a shortcut's typing chords
/// ([`Chord::types`]). A chord that types nothing is never yielded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Yield {
    /// The key belongs to whatever holds the keyboard: Space has to press
    /// the focused button rather than also toggling pause, and the arrows
    /// have to drive the focused widget rather than panning the graph.
    AnyWidget,
    /// Only a text field would type the key. A focused button has no use for
    /// a letter: blocking N there would swallow the press after Tab moved
    /// on from a note, and blocking the graph's letters would silence them
    /// after a click on a toolbar chip, which leaves the focus on it.
    TextField,
}

/// One key combination and the shortcut it triggers in the [`Keymap`] in
/// force. `key` is what is pressed, which may be a side button of the mouse.
#[derive(Clone, Copy)]
struct Binding {
    modifiers: Modifiers,
    key: Trigger,
    shortcut: Shortcut,
}

impl Binding {
    const fn new(chord: Chord, shortcut: Shortcut) -> Self {
        Self {
            modifiers: chord.modifiers,
            key: chord.trigger,
            shortcut,
        }
    }

    const fn chord(&self) -> Chord {
        Chord {
            modifiers: self.modifiers,
            trigger: self.key,
        }
    }
}

impl Shortcut {
    /// Who a typing chord of `key` bound to this is left to while a widget
    /// has focus. A key widgets use (Space presses a button, the arrows and
    /// the page keys drive a slider, a list or a scroller) is any widget's,
    /// whatever it is bound to; otherwise only a text field's by default,
    /// so that no bare key ever both types into a note and fires.
    fn yields_to(self, key: Option<Key>) -> Yield {
        let widgets_use = key.is_some_and(|key| {
            matches!(
                key,
                Key::Space
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::Home
                    | Key::End
                    | Key::PageUp
                    | Key::PageDown
            )
        });
        match self {
            _ if widgets_use => Yield::AnyWidget,
            Self::TogglePause | Self::ToggleHelp => Yield::AnyWidget,
            _ => Yield::TextField,
        }
    }
}

impl Keymap {
    /// Whether the help has a row for `shortcut`: an action with no default
    /// key on this machine has one once the user gives it a key. Unbound it
    /// is the editor's to offer, not the help's to list. An action whose
    /// default key the user took away keeps its row, which says so.
    fn lists(&self, shortcut: Shortcut) -> bool {
        !self.default_keys(shortcut).is_empty() || self.of(shortcut).next().is_some()
    }

    /// The key that triggers `shortcut`, as this machine renders it — for
    /// every tooltip that names a shortcut. The first of its keys; empty
    /// when the user left it none, and `tr_keys!` then adds no hint.
    ///
    /// Rendered from the bindings by [`shortcut_text`], not spelled out: a
    /// rebinding reaches the labels, and the bindings use
    /// `Modifiers::COMMAND`, which is Cmd on macOS, so a literal "Ctrl+O"
    /// would name a key macOS users don't have.
    pub(super) fn keys(&self, shortcut: Shortcut, ctx: &egui::Context, l10n: &Localizer) -> String {
        // The first this machine has: F11 or the macOS chord for fullscreen,
        // `?` before F1.
        let first = |shortcut: Shortcut| {
            self.of(shortcut).next().map_or_else(String::new, |b| {
                self.written(ctx, l10n, self.bound(b.chord()))
            })
        };
        match shortcut {
            // One pair, named together.
            Shortcut::ZoomIn | Shortcut::ZoomOut => format!(
                "{}{}/{}",
                command_prefix(ctx, l10n),
                tr!(l10n, "shortcuts-key-plus"),
                tr!(l10n, "shortcuts-key-minus")
            ),
            // Escape is egui's own (`Modal::should_close`), so it has no
            // binding to render — only the Ctrl+W half comes from the table.
            Shortcut::Close => format!(
                "{} / {}",
                tr!(l10n, "shortcuts-key-escape"),
                first(Shortcut::Close)
            ),
            // Ctrl+W with the help closed quits too.
            Shortcut::Quit => format!("{} / {}", first(Shortcut::Quit), first(Shortcut::Close)),
            _ => first(shortcut),
        }
    }

    /// Every key of `shortcut` joined with ` / `, for its row of the help,
    /// which is where a second key is found, a global key under its mark; `shortcuts-no-key`, in words,
    /// when it has none: a dash there read as the dash key. The help draws
    /// those words apart from the keys (`key_row`).
    /// The rows composed by hand ([`Keymap::keys`]) are of fixed keys.
    fn help_keys_of(&self, shortcut: Shortcut, ctx: &egui::Context, l10n: &Localizer) -> String {
        if shortcut.is_fixed() {
            return self.keys(shortcut, ctx, l10n);
        }
        let keys: Vec<_> = self
            .of(shortcut)
            .map(|b| {
                let key = self.written(ctx, l10n, self.bound(b.chord()));
                if self.is_global(b.chord()) {
                    global_keys::marked(&key)
                } else {
                    key
                }
            })
            .collect();
        if keys.is_empty() {
            tr!(l10n, "shortcuts-no-key").into_owned()
        } else {
            keys.join(" / ")
        }
    }

    /// The key that works in the place of `key`, for the help and the
    /// hovers: the desktop's where it picked another ([`Picked::text`]),
    /// else by [`Keymap::render`]. The editor shows the two apart.
    fn written(&self, ctx: &egui::Context, l10n: &Localizer, key: BoundKey) -> String {
        self.picked_by_desktop(key)
            .map_or_else(|| self.render(ctx, l10n, key), |key| key.text(ctx, l10n))
    }

    /// `key` as this machine writes it: the one place a key becomes a
    /// label, for the editor's chips and what it says about a key, the
    /// help's rows and every hover that names a shortcut. Two keys are told
    /// apart by their chords, never by what this returns.
    ///
    /// By [`named`], but a key whose place on the keyboard is known
    /// ([`Keymap::place`]) as the layout in use prints the key there
    /// ([`Keymap::show_layout`]). AZERTY's `:` key pressed with Ctrl and
    /// Alt is `Ctrl+Alt+.` to egui, and `Ctrl+Alt+:` here; its `&` key is
    /// egui's `1`, `&` here, and `1` with Shift
    /// ([`places::Printed::label`]); and the default `[`, which nobody
    /// pressed, is the `^` key that answers to it. On a layout of another
    /// script a key keeps its Latin name.
    pub(super) fn render(&self, ctx: &egui::Context, l10n: &Localizer, key: BoundKey) -> String {
        let chord = key.chord;
        let Some(place) = self.place(key) else {
            return named(ctx, l10n, chord);
        };
        if self.layout().is_foreign() {
            return named(ctx, l10n, Chord::new(chord.modifiers, place));
        }
        let Some(there) = self.layout().at(place) else {
            return named(ctx, l10n, chord);
        };
        let (printed, folded) = there.label(chord.modifiers.shift);
        let modifiers = Modifiers {
            shift: chord.modifiers.shift && !folded,
            ..chord.modifiers
        };
        // By its name where the character is a key's own: a named key is
        // written in the window's language, and `-` as a word.
        match Key::from_name(printed.encode_utf8(&mut [0; 4])) {
            Some(key) => named(ctx, l10n, Chord::new(modifiers, key)),
            None => {
                let (mut text, _) = held_text(ctx, l10n, modifiers);
                text.push(printed);
                text
            }
        }
    }

    /// The help's first two keys, `?` and F1 until the user changes them,
    /// for the hover that names them both; either is empty when the help
    /// has fewer.
    pub(super) fn help_keys(&self, ctx: &egui::Context, l10n: &Localizer) -> (String, String) {
        let mut keys = self
            .of(Shortcut::ToggleHelp)
            .map(|b| self.written(ctx, l10n, self.bound(b.chord())));
        (
            keys.next().unwrap_or_default(),
            keys.next().unwrap_or_default(),
        )
    }
}

/// `chord` by the names of its keys, as [`shortcut_text`] writes them; a
/// side button of the mouse by its name, after the modifiers as that writes
/// them. What [`Keymap::render`] falls back on, and how a key the desktop
/// picked is written ([`Picked::text`]); nothing else calls it.
fn named(ctx: &egui::Context, l10n: &Localizer, chord: Chord) -> String {
    match chord.trigger {
        // A bare key is written as the keyboard prints it, and not by
        // `shortcut_text`: on macOS that draws an arrow as a glyph.
        Trigger::Key(key) if chord.modifiers.is_none() => printed_key(l10n, key).into_owned(),
        Trigger::Key(key) => shortcut_text(ctx, l10n, chord.modifiers, key),
        Trigger::Side(button) => {
            let (mut text, _) = held_text(ctx, l10n, chord.modifiers);
            text.push_str(&match button {
                SideButton::Back => tr!(l10n, "shortcuts-key-mouse-back"),
                SideButton::Forward => tr!(l10n, "shortcuts-key-mouse-forward"),
            });
            text
        }
        Trigger::Desktop(..) => tr!(l10n, "shortcuts-key-desktop").into_owned(),
    }
}

impl Picked {
    /// This key as the chips, the help and the hovers write it. By its name
    /// on any layout: the desktop names the key by what it types.
    pub(in crate::app) fn text(&self, ctx: &egui::Context, l10n: &Localizer) -> String {
        match self {
            Self::Key(chord) => named(ctx, l10n, *chord),
            Self::Words(words) => words.clone(),
        }
    }
}

/// `key` as the keyboard prints it: a named key in the window's language,
/// else its symbol — `[`, where egui's name is "OpenBracket" — else egui's
/// name for it. Never egui's arrow glyphs, which few fonts have.
fn printed_key(l10n: &Localizer, key: Key) -> Cow<'_, str> {
    key_name(l10n, key).unwrap_or(Cow::Borrowed(match key {
        Key::ArrowUp | Key::ArrowDown => key.name(),
        _ => key.symbol_or_name(),
    }))
}

/// The key of every graph action, for the graph's hovers.
pub(super) fn graph_key_text(keymap: &Keymap, ctx: &egui::Context, l10n: &Localizer) -> KeyText {
    KeyText::new(Shortcut::all().filter_map(|shortcut| match shortcut {
        Shortcut::Graph(action) => Some((action, keymap.keys(shortcut, ctx, l10n))),
        _ => None,
    }))
}

/// `modifiers`+`key` as this machine writes a shortcut, in the window's
/// language: egui's own rendering (`Context::format_shortcut`), with the
/// modifier and key names it spells out in English looked up instead —
/// Ctrl, Shift, Alt, and the named keys of [`key_name`]. Where egui draws
/// symbols (`⌘`, `⇧` on a macOS whose font has them), the symbols stay.
pub(crate) fn shortcut_text(
    ctx: &egui::Context,
    l10n: &Localizer,
    modifiers: Modifiers,
    key: Key,
) -> String {
    let (mut text, symbols) = held_text(ctx, l10n, modifiers);
    let symbol = (key.symbol_or_name() != key.name()).then(|| key.symbol_or_name());
    match symbol.filter(|_| symbols) {
        Some(symbol) => text.push_str(symbol),
        None => text.push_str(&printed_key(l10n, key)),
    }
    text
}

/// `modifiers` as [`shortcut_text`] writes them ahead of a key, with what
/// joins them to it, and whether this machine draws symbols for them.
fn held_text(ctx: &egui::Context, l10n: &Localizer, modifiers: Modifiers) -> (String, bool) {
    let is_mac = ctx.os().is_mac();
    // egui draws symbols only on a macOS whose font has them: ask it how it
    // writes one shortcut, rather than guessing the font.
    let probe = egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
    let symbols =
        ctx.format_shortcut(&probe) == probe.format(&egui::ModifierNames::SYMBOLS, is_mac);
    let (ctrl, shift, alt) = (
        tr!(l10n, "shortcuts-key-ctrl"),
        tr!(l10n, "shortcuts-key-shift"),
        tr!(l10n, "shortcuts-key-alt"),
    );
    let names = if symbols {
        egui::ModifierNames::SYMBOLS
    } else {
        egui::ModifierNames {
            ctrl: &ctrl,
            shift: &shift,
            alt: &alt,
            ..egui::ModifierNames::NAMES
        }
    };
    let mut text = names.format(&modifiers, is_mac);
    if !text.is_empty() {
        text.push_str(names.concat);
    }
    // The Super key, which egui has no name for off a Mac: ahead of the
    // rest, as Windows writes its own `Win+Shift+S`.
    if !is_mac && modifiers.mac_cmd {
        let name = if ctx.os() == egui::os::OperatingSystem::Windows {
            tr!(l10n, "shortcuts-key-win")
        } else {
            tr!(l10n, "shortcuts-key-super")
        };
        text.insert_str(0, names.concat);
        text.insert_str(0, &name);
    }
    (text, symbols)
}

/// `modifiers` alone, as this machine writes them in a shortcut: `Ctrl`,
/// `Cmd` or `⌘` for the command modifier, `Shift` or `⇧`. For a mouse
/// gesture's label, which names its modifier beside a word, not a key.
pub(crate) fn modifier_text(ctx: &egui::Context, l10n: &Localizer, modifiers: Modifiers) -> String {
    // `Key::Num0` renders as "0" both ways: trimming it, and the `+` that
    // joins spelled-out names, leaves the modifier.
    let mut formatted = shortcut_text(ctx, l10n, modifiers, Key::Num0);
    let len = formatted
        .trim_end_matches(Key::Num0.name())
        .trim_end_matches('+')
        .len();
    formatted.truncate(len);
    formatted
}

/// The command modifier as this machine renders it, followed by whatever
/// goes between it and the key: `+` where the modifier is spelled out
/// (`Ctrl+`, or `Cmd+` on a macOS whose body font has no `⌘`), nothing where
/// it is drawn as a symbol (`⌘`). A row that folds two keys into one label
/// has to join them the way the single-key rows above it do.
fn command_prefix(ctx: &egui::Context, l10n: &Localizer) -> String {
    // `Key::Num0` renders as "0" both ways, so trimming it off a formatted
    // Ctrl+0 leaves exactly the modifier and the separator.
    let mut formatted = shortcut_text(ctx, l10n, Modifiers::COMMAND, Key::Num0);
    let prefix_len = formatted.trim_end_matches(Key::Num0.name()).len();
    formatted.truncate(prefix_len);
    formatted
}

/// What `event` presses, with the modifiers held for it, and where on the
/// keyboard, if it says; `None` for an event that presses nothing a binding
/// can have.
pub(super) fn press_of(event: &egui::Event) -> Option<(Chord, Option<Key>)> {
    match event {
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            modifiers,
            ..
        } => Some((Chord::new(*modifiers, *key), *physical_key)),
        egui::Event::PointerButton {
            button,
            pressed: true,
            modifiers,
            ..
        } => SideButton::of(*button).map(|side| (Chord::side(*modifiers, side), None)),
        _ => None,
    }
}

/// Whether a press of `pressed`, made at the place `at` of the keyboard if
/// the event says, is a press of a binding's `key`, which was given by a
/// press at `position` if the settings say.
///
/// A key given by a press is the key at that place, whatever it types: the
/// one the user pressed and sees named, on the layout it was given on and
/// on any other. Every other key, a default or one written by hand, is
/// whichever key types it.
///
/// The place decides only for a press that is a key of the typing block's
/// itself. The keypad's keys are reported at the places of the main block's
/// digits (Home, with NumLock off, where the `7` is), and a key named for
/// a character typed with Shift (`!`, at the place of `1`) is another key
/// than the one without.
fn is_press_of(pressed: Key, at: Option<Key>, key: Key, position: Option<Key>) -> bool {
    match (at, position) {
        (Some(at), Some(position)) if places::is_place(pressed) => at == position,
        _ => pressed == key,
    }
}

/// Whether the binding tried in `place` would take a press that a binding
/// tried before it answers to as well, and left in the input.
///
/// A binding that reads its presses takes every one of them, so one still
/// there was left on purpose: for the focused widget to type, for the help
/// to scroll with, because its action is not ours in this state of the
/// app, or because the system reports it as a global key's. It is that
/// binding's press still, and a binding of the same key that asks for
/// fewer modifiers, which `consume_key` would give it to, leaves it too,
/// where it was, for the handler it was left to.
fn left_by_an_earlier_binding(keymap: &Keymap, ctx: &egui::Context, place: usize) -> bool {
    let is_mac = ctx.os().is_mac();
    // As a press is consumed: the same key, with at least the modifiers
    // the binding asks for.
    let answers = |binding: Binding, (press, at): (Chord, Option<Key>)| {
        let same = match (press.trigger, binding.key) {
            (Trigger::Key(pressed), Trigger::Key(key)) => {
                is_press_of(pressed, at, key, keymap.position(binding.chord()))
            }
            (pressed, key) => pressed == key,
        };
        same && held_for(press.modifiers, binding.modifiers, is_mac)
    };
    let Some(binding) = keymap.tried(place) else {
        return false;
    };
    ctx.input(|i| {
        i.events.iter().filter_map(press_of).any(|press| {
            answers(binding, press)
                && (0..place)
                    .filter_map(|earlier| keymap.tried(earlier))
                    .any(|earlier| answers(earlier, press))
        })
    })
}

/// Mark the presses made with the Super key (the Windows key) held, off a
/// Mac, with `mac_cmd`, which nothing else sets there: on a Mac the key is
/// the command key, which egui-winit names among the modifiers itself.
///
/// Elsewhere it names only Ctrl, Shift and Alt, so Super+N arrives as N.
/// Super's own press and release do arrive, as a key's, which is all there
/// is to tell by, and they are followed here event by event: a macro pad
/// sends the whole of Super+Shift+I within one frame. A Super pressed
/// while another window had the focus is not seen, and egui forgets the
/// keys held when the window loses the focus, so one let go elsewhere does
/// not stay held here.
///
/// It reads nothing but the frame's input, so marking twice changes
/// nothing: every reader of key presses calls it first. The mark is the
/// key passes' alone: egui's text field reads `mac_cmd` as the Mac's Cmd
/// whatever the system, so Super+Backspace would delete a paragraph, and
/// [`App::handle_keys`] takes it off again before anything is drawn.
pub(super) fn mark_presses_with_super(ctx: &egui::Context) {
    const SUPER: [Key; 2] = [Key::SuperLeft, Key::SuperRight];
    if ctx.os().is_mac() {
        return;
    }
    ctx.input_mut(|i| {
        // Whether each was down before the frame's first event: as its
        // first event of the frame says, a fresh press being of a key that
        // was up, else as it is now.
        let mut down = SUPER.map(|side| {
            let first = i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    ..
                } if *key == side => Some(!*pressed || *repeat),
                egui::Event::WindowFocused(false) => Some(false),
                _ => None,
            });
            first.unwrap_or_else(|| i.keys_down.contains(&side))
        });
        for event in &mut i.events {
            match event {
                egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    if let Some(side) = SUPER.iter().position(|side| side == key) {
                        down[side] = *pressed;
                    }
                    modifiers.mac_cmd = down != [false; 2];
                }
                egui::Event::PointerButton { modifiers, .. } => {
                    modifiers.mac_cmd = down != [false; 2];
                }
                egui::Event::WindowFocused(false) => down = [false; 2],
                _ => {}
            }
        }
    });
}

/// Take [`mark_presses_with_super`]'s mark off the frame's events again,
/// off a Mac, where egui-winit never sets `mac_cmd` itself.
fn unmark_presses_with_super(ctx: &egui::Context) {
    if ctx.os().is_mac() {
        return;
    }
    ctx.input_mut(|i| {
        for event in &mut i.events {
            if let egui::Event::Key { modifiers, .. }
            | egui::Event::PointerButton { modifiers, .. } = event
            {
                modifiers.mac_cmd = false;
            }
        }
    });
}

/// Whether a press with `held` answers to a binding that asks for `asked`:
/// as `consume_key` matches, by `Modifiers::matches_logically`, and off a
/// Mac with Super ([`mark_presses_with_super`]) held for the binding that
/// asks for it and for no other. Super+N is not N.
fn held_for(held: Modifiers, asked: Modifiers, is_mac: bool) -> bool {
    if is_mac {
        return held.matches_logically(asked);
    }
    let rest = Modifiers {
        mac_cmd: false,
        ..asked
    };
    held.mac_cmd == asked.mac_cmd && held.matches_logically(rest)
}

/// Consume the presses of `modifiers`+`key`, as `consume_key` does but for
/// Super ([`held_for`]) and for a key given by a press at `position`
/// ([`is_press_of`]), and say whether there was one, and whether one of
/// them was a fresh press rather than the key repeating while held.
pub(super) fn consume_presses(
    ctx: &egui::Context,
    modifiers: Modifiers,
    key: Key,
    position: Option<Key>,
) -> (bool, bool) {
    let is_mac = ctx.os().is_mac();
    ctx.input_mut(|i| {
        let (mut any, mut fresh) = (false, false);
        i.events.retain(|event| match event {
            egui::Event::Key {
                key: k,
                physical_key: at,
                pressed: true,
                repeat,
                modifiers: held,
            } if is_press_of(*k, *at, key, position) && held_for(*held, modifiers, is_mac) => {
                any = true;
                fresh |= !repeat;
                false
            }
            _ => true,
        });
        (any, fresh)
    })
}

/// Consume the presses of `button` with `modifiers` held, matched as a
/// key's are, and say whether there was one. A button does not repeat:
/// every press is a fresh one.
fn consume_side_button(ctx: &egui::Context, modifiers: Modifiers, button: SideButton) -> bool {
    let is_mac = ctx.os().is_mac();
    ctx.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|event| {
            !matches!(
                event,
                egui::Event::PointerButton {
                    button: b,
                    pressed: true,
                    modifiers: held,
                    ..
                } if *b == button.button() && held_for(*held, modifiers, is_mac)
            )
        });
        i.events.len() != before
    })
}

/// The grid of `section` in the shortcut help modal, in display order:
/// `(keys, action, inert)`, without the actions that have no key yet
/// ([`Keymap::lists`]). `inert` marks a key that does nothing in this
/// session, so the modal can grey the row as well as say so.
///
/// `on_wayland` marks the one key the compositor makes inert. `android`
/// leaves out the keys with nothing to act on there.
fn help_rows<'a>(
    keymap: &'a Keymap,
    ctx: &'a egui::Context,
    l10n: &'a Localizer,
    section: Section,
    on_wayland: bool,
    android: bool,
) -> impl Iterator<Item = (String, Cow<'a, str>, bool)> + 'a {
    Shortcut::in_help(section, android).filter_map(move |(shortcut, row)| {
        let other = row.with.map(|(other, _)| other);
        let actions: Vec<_> = [Some(shortcut), other].into_iter().flatten().collect();
        if !actions.iter().any(|action| keymap.lists(*action)) {
            return None;
        }
        let keys: Vec<_> = actions
            .into_iter()
            .map(|action| keymap.help_keys_of(action, ctx, l10n))
            .collect();
        let inert = on_wayland && shortcut == Shortcut::ToggleAlwaysOnTop;
        let words = if inert {
            // Same explanation as the settings caption and the toast, so
            // the three surfaces read alike — a test pins the English tail
            // to the toast's.
            tr!(l10n, "shortcuts-always-on-top-wayland")
        } else {
            row.with.map_or(row.words, |(_, words)| words)(l10n)
        };
        Some((keys.join(" / "), words, inert))
    })
}

impl App {
    /// The help's rows for the meter buttons that have a key, after the
    /// "General" ones: the buttons of the meter the session is about
    /// ([`App::named_meter`]) under its labels, or the shared buttons while
    /// no meter is known. A button without a key is not listed: there are
    /// dozens, and none has a key until the user gives it one.
    pub(super) fn meter_help_rows(
        &self,
        ctx: &egui::Context,
    ) -> Vec<(String, Cow<'static, str>, bool)> {
        let l10n = &self.l10n;
        let meter = self.named_meter();
        MeterAction::all()
            .iter()
            .filter(|action| self.keymap.of(Shortcut::Meter(**action)).next().is_some())
            .filter(|action| match &meter {
                Some(buttons) => buttons.find(action.command()).is_some(),
                None => is_shared(action.command()),
            })
            .map(|action| {
                let button = meter
                    .unwrap_or(Buttons::GENERIC)
                    .name(l10n, action.command());
                (
                    self.keymap
                        .help_keys_of(Shortcut::Meter(*action), ctx, l10n),
                    Cow::Owned(tr!(l10n, "shortcuts-meter-press", button = &*button).into_owned()),
                    false,
                )
            })
            .collect()
    }

    /// What the editor calls `shortcut`, and what it says a key is taken
    /// from: the app's own by their rows of the help, a meter button as the
    /// help's row for it reads, by the label of the meter the session is
    /// about ([`App::named_meter`]).
    pub(super) fn shortcut_label(&self, shortcut: Shortcut) -> String {
        let l10n = &self.l10n;
        match shortcut {
            Shortcut::Meter(action) => {
                let button = self
                    .named_meter()
                    .unwrap_or(Buttons::GENERIC)
                    .name(l10n, action.command());
                tr!(l10n, "shortcuts-meter-press", button = &*button).into_owned()
            }
            _ => shortcut
                .row()
                .map_or_else(String::new, |row| (row.words)(l10n).into_owned()),
        }
    }

    /// Whether no modal is up or about to be: egui's modal layer is last
    /// frame's, so a discard prompt asked for earlier in this frame — Ctrl+R
    /// and N in one batch of keys — is checked for too.
    pub(super) fn no_modal(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.top_modal_layer()).is_none()
            && self.recording_panel_idle()
            && !self.shortcut_help.open
    }

    /// Bring the keymap in line with the keys the settings hold, and with
    /// the machine `ctx` says this is. The one place the table is rebuilt:
    /// whatever changes `settings.keybindings` is in force from the next
    /// key on, and has only the settings to change.
    pub(super) fn sync_keymap(&mut self, ctx: &egui::Context) {
        let is_mac = ctx.os().is_mac();
        let rebuilt = !self
            .keymap
            .is_built_from(&self.settings.keybindings, is_mac);
        // The system's hold on the global keys is suspended while the
        // editor waits for a key: the one pressed may be one of them.
        let waiting = self.shortcut_editor_waits();
        let synced = Some((ctx.cumulative_frame_nr(), waiting));
        if !rebuilt && self.keymap_synced == synced {
            return;
        }
        self.keymap_synced = synced;
        if rebuilt {
            self.keymap = Keymap::new(&self.settings.keybindings, is_mac);
        }
        // The labels follow the keyboard layout in use, and the system's
        // hold on a global key may: a layout switch is seen here, at the
        // next frame.
        let switched = self.key_layout.poll();
        if switched {
            let q = self.key_layout.printed(egui::Key::Q).map(|key| key.plain);
            log::debug!("keyboard layout: another is in use, its Q key types {q:?}");
            self.global_keys.layout_changed();
        }
        if rebuilt || switched {
            let layout = &self.key_layout;
            self.keymap
                .show_layout(Labels::read(|place| layout.printed(place)));
        }
        // And the system's hold on the global keys in line with the
        // keymap.
        // Out of the app for the call: what an action is called is the
        // app's to say.
        let mut global_keys = std::mem::take(&mut self.global_keys);
        global_keys.reconcile(&self.keymap, waiting, &|shortcut| {
            self.shortcut_label(shortcut)
        });
        self.keymap.show_held_at_place(global_keys.held_at_place());
        self.keymap
            .show_held_by_desktop(global_keys.held_by_desktop());
        self.global_keys = global_keys;
    }

    /// The frame's key passes, before anything is drawn. The editor first:
    /// while it waits for a key, that press is no shortcut's and scrolls
    /// nothing. Then the Super mark comes off the events
    /// ([`unmark_presses_with_super`]), so the widgets drawn after see them
    /// as egui-winit gave them.
    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) {
        self.handle_shortcut_editor_keys(ctx);
        if self.handle_escape(ctx) {
            // The system may end the app while it is out of sight.
            self.save_settings_now();
            crate::leave_app();
        }
        self.handle_keyboard_shortcuts(ctx);
        self.handle_shortcut_help_keys(ctx);
        unmark_presses_with_super(ctx);
    }

    pub(super) fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        self.sync_keymap(ctx);
        // `egui_wants_keyboard_input()` is any focused widget, not just a
        // TextEdit; `text_edit_focused()` is the narrower test. Which of the
        // two a typing chord is held back by is its shortcut's `yields_to`.
        let wants_keyboard_input = ctx.egui_wants_keyboard_input();
        let is_mac = ctx.os().is_mac();
        mark_presses_with_super(ctx);

        // By place, not by borrowing the table: what a key does needs the
        // whole app.
        let mut place = 0;
        while let Some(binding) = self.keymap.tried(place) {
            place += 1;
            let chord = binding.chord();
            // Not a press that a more specific binding was tried for and
            // left alone: `Ctrl+Shift+R` held back behind a modal is not
            // `Ctrl+R` pressed.
            if left_by_an_earlier_binding(&self.keymap, ctx, place - 1) {
                continue;
            }
            // Guards that decide whether the key press is *consumed* at all.
            // A key that types has to stay available to the focused widget.
            if chord.types(is_mac) {
                let theirs = match binding.shortcut.yields_to(chord.key()) {
                    // The plot is the one widget the graph's keys do not
                    // wait for: they are what it does with the keyboard.
                    Yield::AnyWidget => {
                        let modified = chord.modifiers != Modifiers::NONE;
                        wants_keyboard_input
                            && !(matches!(binding.shortcut, Shortcut::Graph(_))
                                && self.graph.has_keyboard(ctx, modified))
                    }
                    Yield::TextField => ctx.text_edit_focused(),
                };
                if theirs {
                    continue;
                }
            }
            // And some shortcuts are ours only in some states of the app.
            // The open help scrolls with Home and End, whichever action
            // holds them otherwise: left for `handle_shortcut_help_keys`,
            // which runs next.
            if !self.acts_now(ctx, binding.shortcut) || self.help_scrolls_with(chord) {
                continue;
            }
            // A global key the system holds for us comes from there
            // (`App::handle_global_keys`), this window focused or not: read
            // here as well, one press would act twice. One the system does
            // not hold is a key of the window's like any other.
            if self.global_keys.holds(chord) {
                continue;
            }
            let position = self.keymap.position(chord);
            let pressed = match (binding.key, binding.shortcut) {
                // Wherever the pointer is: the button is a key that happens
                // to sit on the mouse.
                (Trigger::Side(button), _) => consume_side_button(ctx, binding.modifiers, button),
                // A held key repeats; one press places one marker, saves
                // one file, and a pedal held down presses HOLD once.
                (
                    Trigger::Key(key),
                    Shortcut::AddMarker
                    | Shortcut::AddMarkerAndNote
                    | Shortcut::Export(_)
                    | Shortcut::Meter(_),
                ) => consume_presses(ctx, binding.modifiers, key, position).1,
                (Trigger::Key(key), _) => consume_presses(ctx, binding.modifiers, key, position).0,
                // Nothing pressed in the window is the desktop's key.
                (Trigger::Desktop(..), _) => false,
            };
            if pressed {
                self.run_shortcut(ctx, binding.shortcut);
            }
        }
    }

    /// Whether `shortcut` is ours in the state the app is in: where it is
    /// not, its key is left alone, and a global key's press does nothing.
    pub(super) fn acts_now(&self, ctx: &egui::Context, shortcut: Shortcut) -> bool {
        match shortcut {
            // Only a text field owns Ctrl+W, where it deletes the
            // previous word. A focused button must not block the window
            // from closing — so this is `text_edit_focused()`, not the
            // any-widget `egui_wants_keyboard_input()`.
            Shortcut::Close => self.shortcut_help.open || !ctx.text_edit_focused(),
            // Neither key reaches past a modal: a marker placed under
            // the discard prompt would change what the prompt is asking
            // about.
            Shortcut::AddMarker | Shortcut::AddMarkerAndNote => self.no_modal(ctx),
            // Nor does a press of the meter's buttons: it would change
            // the reading a prompt asks about, behind it.
            Shortcut::Meter(_) => self.no_modal(ctx),
            // Settings opens in the top bar, under a modal and absent from
            // the minimal big meter: there it would change nothing to see.
            Shortcut::ToggleSettings => {
                self.no_modal(ctx) && self.big_meter_shown() != BigMeterMode::Minimal
            }
            // Nor do the keys that act on the session reach past the
            // discard prompt: they would swap its question for their
            // own, or stop, clear or disconnect behind it. Export stays,
            // as saving the recording answers the prompt; a file of the
            // marked readings answers it for the markers.
            Shortcut::ToggleRecording
            | Shortcut::ClearSession
            | Shortcut::ConnectToggle
            | Shortcut::ImportFile => self.recording_panel_idle(),
            // A jump's key is Ctrl and an arrow, or whatever chord the user
            // gives it: in a text field those move the caret by a word, and
            // a chord with Ctrl is not one the field is yielded as a typed
            // key is (`Shortcut::yields_to`). No graph key reaches past a
            // prompt, whose focused button no longer holds a letter back:
            // R would put the caret in a field under it. The help and the
            // editor are the exception, where a key can be tried as it is
            // read.
            Shortcut::Graph(_)
                if !(self.no_modal(ctx)
                    || self.shortcut_help.open
                        && !self.reset_prompt_open()
                        && self.recording_panel_idle()) =>
            {
                false
            }
            Shortcut::Graph(
                GraphAction::PreviousMarker
                | GraphAction::NextMarker
                | GraphAction::PreviousEvent
                | GraphAction::NextEvent
                | GraphAction::PreviousTrigger
                | GraphAction::NextTrigger
                | GraphAction::PreviousBreak
                | GraphAction::NextBreak
                | GraphAction::GoToCursorA
                | GraphAction::GoToCursorB,
            ) => !ctx.text_edit_focused(),
            _ => true,
        }
    }

    /// Do what `shortcut` does: the one path a press takes, of a key in the
    /// window or of a global key.
    pub(super) fn run_shortcut(&mut self, ctx: &egui::Context, shortcut: Shortcut) {
        // The shortcut is ours either way, it just does nothing while
        // disconnected.
        let connected = self.connection.state == ConnectionState::Connected;

        match shortcut {
            Shortcut::ConnectToggle => match self.connection.state {
                ConnectionState::Disconnected => self.request_connect(ctx),
                // Connecting cancels the open and Reconnecting the retry
                // loop, matching the Cancel and Disconnect buttons shown
                // in those states.
                ConnectionState::Connecting
                | ConnectionState::Connected
                | ConnectionState::Reconnecting => self.disconnect(),
            },
            // A close request like the window's own, which `hold_close`
            // holds while a recording isn't exported. macOS never gets
            // here: Cmd+Q is the Quit item of winit's default menu,
            // which calls AppKit's `terminate:` (winit-0.30.13
            // `src/platform_impl/macos/menu.rs`) without the app ever
            // seeing the key, so it quits without asking.
            Shortcut::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Shortcut::ClearSession => {
                if connected {
                    self.clear_session();
                }
            }
            Shortcut::ToggleRecording => {
                if connected {
                    self.toggle_recording();
                }
            }
            Shortcut::CycleBigMeter => self.cycle_big_meter(),
            // On Android the setting is Keep the reading on top, which shows
            // nothing until the app is left: Settings is where it is changed.
            Shortcut::ToggleAlwaysOnTop if cfg!(target_os = "android") => {}
            Shortcut::ToggleAlwaysOnTop => {
                if self.on_wayland {
                    // Flipping the setting there moved a checkbox and
                    // nothing else; say so instead.
                    self.toasts
                        .push(Toast::info(tr!(self.l10n, "shortcuts-always-on-top-toast")));
                } else {
                    self.settings.always_on_top = !self.settings.always_on_top;
                    self.apply_always_on_top(ctx);
                }
            }
            Shortcut::ToggleDecorations => {
                self.settings.hide_decorations = !self.settings.hide_decorations;
                self.apply_decorations(ctx);
            }
            Shortcut::Export(format) => self.export_recording(ctx, format),
            Shortcut::ImportFile => self.begin_import(ctx),
            Shortcut::AddMarker => self.add_marker(false),
            Shortcut::AddMarkerAndNote => self.add_marker(true),
            Shortcut::ToggleSettings => self.toggle_settings(ctx, None),
            // Transient window state, deliberately not saved in settings:
            // a session that ended fullscreen should not reopen that way.
            // On Android the window is the screen already: the key is
            // the Full screen setting, which hides the system's bars.
            Shortcut::ToggleFullscreen if cfg!(target_os = "android") => {
                self.settings.full_screen = !self.settings.full_screen;
                crate::set_full_screen(self.settings.full_screen);
            }
            Shortcut::ToggleFullscreen => {
                let on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
            }
            // One-way: the window manager restores the window, so there
            // is no un-minimise key to pair with this.
            Shortcut::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            Shortcut::ZoomIn => self.zoom_in(),
            Shortcut::ZoomOut => self.zoom_out(),
            Shortcut::ZoomReset => self.zoom_reset(),
            Shortcut::Close => {
                // The topmost first: the reset prompt, then the help
                // under it.
                if self.reset_prompt_open() {
                    self.close_reset_prompt();
                } else if self.shortcut_help.open {
                    self.shortcut_help.open = false;
                    // Defer focus restoration until after top_modal_layer
                    // clears — same reason as the in-modal close path in
                    // `show_shortcut_help`.
                    self.shortcut_help.restore_focus = self.shortcut_help.opener.take();
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Shortcut::TogglePause => {
                if connected {
                    self.set_paused(!self.connection.paused);
                }
            }
            // Acted on when the graph is drawn, and dropped at the start
            // of the next frame's keys (`App::handle_global_keys`) if it
            // is not: a hidden graph has no keys.
            Shortcut::Graph(action) => self.graph.press(action),
            Shortcut::Meter(action) => self.press_meter_button(action.command()),
            Shortcut::ToggleHelp => {
                let will_open = !self.shortcut_help.open;
                self.shortcut_help.open = will_open;
                if will_open {
                    // Capture whatever widget currently has focus so we
                    // can restore to it when the modal closes. Can't rely
                    // on "egui will retain focus" — Focus::begin_pass
                    // clears focused_widget unconditionally when it sees
                    // Escape, so without an explicit opener the next Tab
                    // lands on the first widget in the top bar instead of
                    // the one the user was on.
                    self.shortcut_help.opener = ctx.memory(|m| m.focused());
                    self.shortcut_help.focus_pending = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
