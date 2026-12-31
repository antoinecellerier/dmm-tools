//! A key combination: how the settings file writes one, when two are the
//! same, and which may not be bound at all.
//!
//! Everything that depends on what a chord *is* lives here, so an input that
//! is no key — a mouse's side button — is a [`Trigger`] of its own and
//! nothing else has to know.

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{Key, Modifiers, PointerButton};

use super::Shortcut;
use super::places::is_place;

/// One of the two thumb buttons on a mouse's side. The only buttons that
/// can be bound: the other three are how everything on screen is used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum SideButton {
    Back,
    Forward,
}

impl SideButton {
    const ALL: [Self; 2] = [Self::Back, Self::Forward];

    /// The side button `button` is, if it is one.
    pub(in crate::app) const fn of(button: PointerButton) -> Option<Self> {
        match button {
            PointerButton::Extra1 => Some(Self::Back),
            PointerButton::Extra2 => Some(Self::Forward),
            PointerButton::Primary | PointerButton::Secondary | PointerButton::Middle => None,
        }
    }

    pub(in crate::app) const fn button(self) -> PointerButton {
        match self {
            Self::Back => PointerButton::Extra1,
            Self::Forward => PointerButton::Extra2,
        }
    }

    /// The name the settings file knows this button by: the fourth and
    /// fifth buttons, as mouse software and Windows number them.
    const fn written(self) -> &'static str {
        match self {
            Self::Back => "Mouse4",
            Self::Forward => "Mouse5",
        }
    }
}

/// What is pressed for a binding: a key, or a mouse's side button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Trigger {
    Key(Key),
    Side(SideButton),
    /// The key the desktop picks for that action's global key, where the
    /// desktop is the one to pick (a Wayland session's portal): the app is
    /// never told which, so nothing pressed in the window is it. It names
    /// its action because that is all there is to tell two of them apart:
    /// each action has at most one, and no two are the same key.
    ///
    /// One added in the editor has a [`Token`] too, which makes it another
    /// key than the one the action had before: the desktop is asked for it
    /// under a name it has never seen. One the settings write without is
    /// from before there were tokens.
    Desktop(Shortcut, Option<Token>),
}

/// What tells a global key of the desktop's choosing from the one its
/// action had before: fixed when the key is added and saved with it
/// (`Global~1a2b3c4d`).
///
/// A desktop remembers the key it gave a shortcut by the shortcut's name,
/// past the app's run and past the key's removal, and answers from that
/// memory without asking the user. A key added anew has to be asked for
/// under a new name for the user to be asked at all, and under the same one
/// at every start after, to be answered from memory then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct Token(u32);

impl Token {
    /// A token no key of this machine's settings has had: the time, to
    /// the millisecond, as much of it as fits. Keys are added by hand.
    pub(in crate::app) fn now() -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let millis = since.map_or(0, |since| since.as_millis());
        // The low half: it comes around after seven weeks.
        Self((millis & u128::from(u32::MAX)) as u32)
    }

    /// As the settings write it, and the desktop is told it.
    pub(in crate::app) fn written(self) -> String {
        format!("{:08x}", self.0)
    }

    /// The token `text` writes: hexadecimal digits, eight at most.
    fn parse(text: &str) -> Option<Self> {
        let digits = !text.is_empty() && text.len() <= 8;
        let hex = digits && text.bytes().all(|b| b.is_ascii_hexdigit());
        hex.then(|| u32::from_str_radix(text, 16).ok().map(Self))?
    }
}

/// One key or side button with the modifiers held for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct Chord {
    pub(in crate::app) modifiers: Modifiers,
    pub(in crate::app) trigger: Trigger,
}

/// Why a chord may not be bound to an action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Unbindable {
    /// Esc, Enter or Tab: they close, confirm and move the focus in every
    /// dialog and list, and a binding would take them from there.
    Navigation,
    /// Ctrl/Cmd with C, X, V, Z, Y or A: a text field's own, and the
    /// clipboard three never reach the app as keys at all.
    TextEditing,
    /// A key of an action whose keys are fixed.
    Fixed(Shortcut),
    /// A mouse's side button asked for as a global key: a system holds
    /// keys for an app, and no button of the mouse.
    SideButtonGlobal,
}

/// One of an action's keys: the chord, and whether the system is asked to
/// send it to the app while another has the focus (a global key).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct BoundKey {
    pub(in crate::app) chord: Chord,
    pub(in crate::app) global: bool,
    /// Where on the keyboard the key was pressed when it was given, as the
    /// key that has that place on a US keyboard: on AZERTY the key that
    /// types `A` is at `Q`. No part of which key this is: two keys are the
    /// same by their chords.
    ///
    /// A global key's is for a system that holds a key by its place, and
    /// `None` is the place the chord's own key has on a US keyboard
    /// ([`BoundKey::global_at`]). A key of the window's with one answers to
    /// the key at that place, whatever it types, and is labelled as the
    /// keyboard prints that key; `None` is a key nobody pressed, a default
    /// or one written by hand, which answers to what a key types
    /// ([`BoundKey::window_at`]).
    pub(in crate::app) position: Option<Key>,
}

/// What a global key's chord string starts with, before a `+`; alone, the
/// global key the desktop picks ([`Trigger::Desktop`]).
const GLOBAL: &str = "Global";

/// What a global key's chord string has between the chord and the place it
/// was pressed at: no key has it in a name or for a symbol
/// (`no_key_is_named_with_the_position_mark`).
const AT: char = '@';

/// What a key of the desktop's choosing has between `Global` and its
/// [`Token`]: no key has it in a name or for a symbol either.
const TOKEN_MARK: char = '~';

/// The key egui knows as `name`, in any case: `[` and `OpenBracket`, `Left`
/// and `ArrowLeft`, and a hand-typed `space`.
fn key_named(name: &str) -> Option<Key> {
    Key::from_name(name).or_else(|| {
        Key::ALL
            .iter()
            .copied()
            .find(|k| k.name().eq_ignore_ascii_case(name))
    })
}

impl From<Chord> for BoundKey {
    /// `chord` as a key of the window's own.
    fn from(chord: Chord) -> Self {
        Self {
            chord,
            global: false,
            position: None,
        }
    }
}

impl BoundKey {
    /// `chord` as a global key given by a press at `position`, which is
    /// kept where it says more than the chord does: a side button has no
    /// place on a keyboard, and a key pressed at its own place on a US
    /// keyboard is held there anyway.
    pub(in crate::app) fn global_at(chord: Chord, position: Option<Key>) -> Self {
        Self {
            chord,
            global: true,
            position: position.filter(|at| chord.key().is_some_and(|key| key != *at)),
        }
    }

    /// `chord` as a key of the window's own given by a press at `position`,
    /// which is kept, even where it is the chord's own key, for a key of the
    /// typing block pressed at a place of it ([`BoundKey::places`]).
    pub(in crate::app) fn window_at(chord: Chord, position: Option<Key>) -> Self {
        Self {
            chord,
            global: false,
            position: position.filter(|at| Self::places(chord, *at)),
        }
    }

    /// Whether a key of the window's with `chord` can be known by the
    /// place `at`.
    ///
    /// Not a key outside the typing block, which is the same key on every
    /// layout: the keypad's keys are reported at the places of the main
    /// block's digits, whatever they do. And not a key that says Shift
    /// already ([`folds_shift`]): its chord no longer tells whether Shift
    /// was held, so the place alone would also be the key without Shift,
    /// `/` for `?`.
    fn places(chord: Chord, at: Key) -> bool {
        let block = |key| is_place(key) && !folds_shift(key);
        chord.key().is_some_and(block) && is_place(at)
    }

    /// `shortcut`'s global key of the desktop's choosing as settings from
    /// before there were tokens have it, `Global` alone.
    #[cfg(test)]
    pub(in crate::app) const fn desktops(shortcut: Shortcut) -> Self {
        Self::desktops_with(shortcut, None)
    }

    /// A global key of the desktop's choosing added to `shortcut` now:
    /// another key than any it had before ([`Token`]).
    pub(in crate::app) fn desktops_added(shortcut: Shortcut) -> Self {
        Self::desktops_with(shortcut, Some(Token::now()))
    }

    const fn desktops_with(shortcut: Shortcut, token: Option<Token>) -> Self {
        Self {
            chord: Chord {
                modifiers: Modifiers::NONE,
                trigger: Trigger::Desktop(shortcut, token),
            },
            global: true,
            position: None,
        }
    }

    /// Whether this is a global key of the desktop's choosing.
    pub(in crate::app) const fn is_desktops(self) -> bool {
        self.chord.is_desktops()
    }

    /// One of `shortcut`'s keys as a settings entry names it: `Global`
    /// for the key the desktop picks, alone or with the key's token
    /// (`Global~1a2b3c4d`), anything else as [`BoundKey::parse`] reads it.
    pub(in crate::app) fn parse_for(shortcut: Shortcut, text: &str) -> Option<Self> {
        match Self::desktops_token(text) {
            Some(token) => Some(Self::desktops_with(shortcut, token)),
            None => Self::parse(text),
        }
    }

    /// Whether `text` is how the settings write a global key of the
    /// desktop's choosing.
    pub(in crate::app) fn names_the_desktops(text: &str) -> bool {
        Self::desktops_token(text).is_some()
    }

    /// The token of the key of the desktop's choosing `text` writes, if it
    /// writes one: `Some(None)` for `Global` alone.
    fn desktops_token(text: &str) -> Option<Option<Token>> {
        let (global, token) = match text.split_once(TOKEN_MARK) {
            Some((global, token)) => (global, Some(Token::parse(token.trim())?)),
            None => (text, None),
        };
        global.trim().eq_ignore_ascii_case(GLOBAL).then_some(token)
    }

    /// The key `text` names: a chord as [`Chord::parse`] reads it, after
    /// `Global+` for a global key, and it may end in `@` and the key whose
    /// place on a US keyboard it was pressed at (`Global+Ctrl+A@Q`,
    /// `Ctrl+Alt+0@0`).
    ///
    /// What follows an `@` is cut off and no part of the chord. It is kept
    /// only where it has a meaning: a key's name after a global key, a
    /// place a key of the window's can be known by ([`BoundKey::places`])
    /// after one of those ([`BoundKey::misplaced`] is whether `text` has
    /// one that is not).
    pub(in crate::app) fn parse(text: &str) -> Option<Self> {
        let (text, position) = match text.rsplit_once(AT) {
            Some((text, position)) => (text, key_named(position.trim())),
            None => (text, None),
        };
        let global = text
            .split_once('+')
            .filter(|(first, _)| first.trim().eq_ignore_ascii_case(GLOBAL))
            .map(|(_, rest)| rest);
        let chord = Chord::parse(global.unwrap_or(text))?;
        Some(Self {
            chord,
            global: global.is_some(),
            position: position.filter(|at| global.is_some() || Self::places(chord, *at)),
        })
    }

    /// Whether `text`, which [`BoundKey::parse`] read as this key, has an
    /// `@` with nothing behind it that was kept: no key's name, or no place
    /// a key of the window's can be known by.
    pub(super) fn misplaced(self, text: &str) -> bool {
        text.contains(AT) && self.position.is_none()
    }

    /// This key as the settings file writes it on this machine, which
    /// [`BoundKey::parse`] reads back.
    pub(in crate::app) fn written(self, is_mac: bool) -> String {
        let chord = self.chord.written(is_mac);
        if self.is_desktops() {
            return chord;
        }
        match (self.global, self.position) {
            (true, Some(position)) => format!("{GLOBAL}+{chord}{AT}{}", position.name()),
            (true, None) => format!("{GLOBAL}+{chord}"),
            (false, Some(position)) => format!("{chord}{AT}{}", position.name()),
            (false, None) => chord,
        }
    }

    /// Why this may not be bound whatever the table holds, if so.
    pub(super) fn reserved(self, is_mac: bool) -> Option<Unbindable> {
        if self.global && matches!(self.chord.trigger, Trigger::Side(_)) {
            return Some(Unbindable::SideButtonGlobal);
        }
        self.chord.reserved(is_mac)
    }
}

/// The modifiers as the settings file names them. `Ctrl` and `Cmd` are one
/// modifier, the platform's command key, so a file carried from one machine
/// to another keeps working; the Control key of a Mac is `MacCtrl`.
const COMMAND_NAMES: [&str; 2] = ["Ctrl", "Cmd"];
const MAC_CTRL: &str = "MacCtrl";
/// The Super key off a Mac, carried in a chord as `mac_cmd`, which nothing
/// else sets there: `Win` as Windows calls it, `Super` as a Linux desktop
/// does. Read under either name, and as `Meta`, on every machine; on a Mac
/// the key is the command key, and the chord its `Cmd` one
/// ([`Chord::normalised`]).
const SUPER_NAMES: [&str; 3] = ["Super", "Win", "Meta"];

/// The Super key's name in the settings a Windows machine writes, or
/// another's.
const fn super_name(windows: bool) -> &'static str {
    SUPER_NAMES[windows as usize]
}
const ALT: &str = "Alt";

/// Whether `key` is named for a character typed with Shift on a US
/// keyboard, so that its chord says Shift already and drops the modifier
/// ([`Chord::normalised`]).
pub(in crate::app) const fn folds_shift(key: Key) -> bool {
    matches!(
        key,
        Key::Questionmark
            | Key::Exclamationmark
            | Key::Plus
            | Key::Colon
            | Key::Pipe
            | Key::OpenCurlyBracket
            | Key::CloseCurlyBracket
    )
}
const SHIFT: &str = "Shift";

impl Chord {
    pub(in crate::app) const fn new(modifiers: Modifiers, key: Key) -> Self {
        Self {
            modifiers,
            trigger: Trigger::Key(key),
        }
    }

    /// A side button of the mouse with `modifiers` held.
    pub(in crate::app) const fn side(modifiers: Modifiers, button: SideButton) -> Self {
        Self {
            modifiers,
            trigger: Trigger::Side(button),
        }
    }

    /// The key, if this is a key's chord.
    pub(in crate::app) const fn key(self) -> Option<Key> {
        match self.trigger {
            Trigger::Key(key) => Some(key),
            Trigger::Side(_) | Trigger::Desktop(..) => None,
        }
    }

    /// Whether this stands for the key the desktop picks
    /// ([`Trigger::Desktop`]).
    pub(in crate::app) const fn is_desktops(self) -> bool {
        matches!(self.trigger, Trigger::Desktop(..))
    }

    /// The token of the key the desktop picks this stands for, if it has
    /// one ([`Token`]).
    #[cfg_attr(
        not(any(test, target_os = "linux")),
        expect(dead_code, reason = "read by the portal's backend, which is Linux's")
    )]
    pub(in crate::app) const fn desktops_token(self) -> Option<Token> {
        match self.trigger {
            Trigger::Desktop(_, token) => token,
            Trigger::Key(_) | Trigger::Side(_) => None,
        }
    }

    /// The chord `text` names — `Ctrl+Shift+N`, `F13`, `[`, `Mouse4` — or
    /// `None` if it names none. Modifiers in any case and order, spaces
    /// anywhere, and a key by any name egui knows it by (`-` and `Minus`,
    /// `Left` and `ArrowLeft`).
    pub(in crate::app) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // The key is what follows the last `+`, unless it is that `+`:
        // `Ctrl++`, or `+` alone.
        let (held, key) = match text.strip_suffix('+') {
            Some("") => (None, "+"),
            Some(rest) => (Some(rest.trim_end().strip_suffix('+')?), "+"),
            None => match text.rsplit_once('+') {
                Some((held, key)) => (Some(held), key),
                None => (None, text),
            },
        };
        let mut modifiers = Modifiers::NONE;
        for name in held.into_iter().flat_map(|h| h.split('+')).map(str::trim) {
            let named = |candidate: &str| name.eq_ignore_ascii_case(candidate);
            modifiers |= if COMMAND_NAMES.iter().any(|c| named(c)) {
                Modifiers::COMMAND
            } else if named(MAC_CTRL) {
                Modifiers::CTRL
            } else if SUPER_NAMES.iter().any(|s| named(s)) {
                Modifiers::MAC_CMD
            } else if named(ALT) {
                Modifiers::ALT
            } else if named(SHIFT) {
                Modifiers::SHIFT
            } else {
                return None;
            };
        }
        let key = key.trim();
        let side = SideButton::ALL
            .into_iter()
            .find(|button| button.written().eq_ignore_ascii_case(key));
        let trigger = match side {
            Some(button) => Trigger::Side(button),
            None => Trigger::Key(key_named(key)?),
        };
        Some(Self { modifiers, trigger })
    }

    /// This chord as the settings file writes it on this machine, which
    /// [`Chord::parse`] reads back.
    pub(in crate::app) fn written(self, is_mac: bool) -> String {
        let Self { modifiers, trigger } = self.normalised(is_mac);
        let mut text = String::new();
        let held = [
            // Only off a Mac, where it is the Super key: a Mac's is folded
            // into `command`.
            (modifiers.mac_cmd, super_name(cfg!(target_os = "windows"))),
            (modifiers.ctrl, MAC_CTRL),
            (modifiers.command, COMMAND_NAMES[usize::from(is_mac)]),
            (modifiers.alt, ALT),
            (modifiers.shift, SHIFT),
        ];
        for (_, name) in held.into_iter().filter(|(held, _)| *held) {
            text.push_str(name);
            text.push('+');
        }
        if let Trigger::Desktop(_, Some(token)) = trigger {
            return format!("{text}{GLOBAL}{TOKEN_MARK}{}", token.written());
        }
        text.push_str(match trigger {
            Trigger::Side(button) => button.written(),
            Trigger::Desktop(..) => GLOBAL,
            // By name where the symbol would be misread: egui's arrows are
            // glyphs few fonts have, its minus is U+2212, a `+` after the
            // joining `+` reads as a typo, and JSON doubles a backslash.
            Trigger::Key(
                key @ (Key::ArrowDown
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::ArrowUp
                | Key::Minus
                | Key::Plus
                | Key::Backslash),
            ) => key.name(),
            Trigger::Key(key) => key.symbol_or_name(),
        });
        text
    }

    /// The one form of the chords that are the same press on this machine,
    /// so that two of them compare equal.
    ///
    /// - The command key is `command` alone: ⌘ on a Mac, where a binding may
    ///   also ask for it as `mac_cmd`, and Ctrl elsewhere, where `ctrl` is
    ///   that same key and `mac_cmd` stays, as the Super key.
    /// - Shift goes where the key says it already: `?` and `+` are typed
    ///   with it on most layouts and without on some, and a pattern without
    ///   Shift matches both, so `Shift+?` and `?` are one chord.
    pub(in crate::app) fn normalised(self, is_mac: bool) -> Self {
        let Self {
            mut modifiers,
            trigger,
        } = self;
        if is_mac && modifiers.mac_cmd {
            modifiers.command = true;
            modifiers.mac_cmd = false;
        } else if !is_mac && modifiers.ctrl {
            modifiers.command = true;
            modifiers.ctrl = false;
        }
        if matches!(trigger, Trigger::Key(key) if folds_shift(key)) {
            modifiers.shift = false;
        }
        Self { modifiers, trigger }
    }

    /// Whether pressing this could type into a focused widget or move
    /// within it: a key, with no Ctrl or Cmd held, and not a function key —
    /// a mouse's side button types nothing, and nothing held with Super
    /// does. Such a chord
    /// is the widget's first ([`super::Yield`]); any other is ours whatever
    /// has focus, as F1 and Ctrl+N are. Alt is a way out everywhere but on
    /// a Mac, where Option types the keyboard's third level.
    pub(in crate::app) fn types(self, is_mac: bool) -> bool {
        let m = self.modifiers;
        self.key().is_some_and(|key| {
            !(m.ctrl || m.command || m.mac_cmd || (m.alt && !is_mac))
                && !(Key::F1..=Key::F35).contains(&key)
        })
    }

    /// How much this asks of the modifiers held: the binding that asks for
    /// more is tried first. `mac_cmd` counts twice, as a pattern with it
    /// also pins Ctrl (see `MAC_FULLSCREEN`) — which puts it ahead of a
    /// `COMMAND` binding on its key, whose pattern a ⌘ press satisfies too.
    /// Off a Mac it is Super, where the order against a chord without it
    /// decides nothing: no press answers to both.
    pub(in crate::app) fn specificity(self) -> u8 {
        let m = self.modifiers;
        u8::from(m.alt)
            + u8::from(m.ctrl)
            + u8::from(m.shift)
            + u8::from(m.command)
            + 2 * u8::from(m.mac_cmd)
    }

    /// Why no action may have this chord whatever the table holds, if so.
    /// The fixed actions' keys are the table's to name:
    /// [`super::Keymap::unbindable`] is the whole answer.
    pub(super) fn reserved(self, is_mac: bool) -> Option<Unbindable> {
        let m = self.normalised(is_mac).modifiers;
        // No side button is reserved: nothing of ours or egui's reads one.
        match self.key()? {
            Key::Tab => Some(Unbindable::Navigation),
            Key::Escape | Key::Enter if m.is_none() => Some(Unbindable::Navigation),
            // With Shift or without: Ctrl+Shift+Z is redo, and Ctrl+Shift+C
            // is still turned into a copy.
            Key::C | Key::X | Key::V | Key::Z | Key::Y | Key::A
                if m.command && !m.alt && !m.ctrl =>
            {
                Some(Unbindable::TextEditing)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
