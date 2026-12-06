//! A key combination: how the settings file writes one, when two are the
//! same, and which may not be bound at all.
//!
//! Everything that depends on what a chord *is* lives here, so an input that
//! is no key — a mouse's side button — is a [`Trigger`] of its own and
//! nothing else has to know.

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{Key, Modifiers, PointerButton};

use super::Shortcut;
use super::layout::is_place;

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
mod tests {
    use super::*;

    fn parse(text: &str) -> Chord {
        Chord::parse(text).unwrap_or_else(|| panic!("{text:?} names no chord"))
    }

    /// The forms the reference documents, pinned: they are a file format.
    #[test]
    fn chords_are_written_as_documented() {
        let written = |modifiers, key| Chord::new(modifiers, key).written(false);
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(written(ctrl_shift, Key::N), "Ctrl+Shift+N");
        assert_eq!(written(Modifiers::NONE, Key::F13), "F13");
        assert_eq!(written(Modifiers::NONE, Key::OpenBracket), "[");
        assert_eq!(written(Modifiers::NONE, Key::Space), "Space");
        assert_eq!(written(Modifiers::NONE, Key::Questionmark), "?");
        assert_eq!(written(Modifiers::ALT, Key::ArrowLeft), "Alt+Left");
        assert_eq!(written(Modifiers::COMMAND, Key::Plus), "Ctrl+Plus");
        assert_eq!(written(Modifiers::COMMAND, Key::Minus), "Ctrl+Minus");
        assert_eq!(written(Modifiers::COMMAND, Key::Num0), "Ctrl+0");
        assert_eq!(written(Modifiers::NONE, Key::Backslash), "Backslash");
        // The command key takes the machine's name, and only a Mac has a
        // Control key beside it.
        let mac = |modifiers, key| Chord::new(modifiers, key).written(true);
        assert_eq!(mac(Modifiers::COMMAND, Key::O), "Cmd+O");
        assert_eq!(mac(Modifiers::MAC_CMD, Key::M), "Cmd+M");
        assert_eq!(
            mac(Modifiers::CTRL | Modifiers::MAC_CMD, Key::F),
            "MacCtrl+Cmd+F"
        );
        assert_eq!(written(Modifiers::CTRL, Key::F), "Ctrl+F");
    }

    /// Every key, bare and with every modifier, reads back as written, on
    /// both kinds of machine.
    #[test]
    fn every_chord_reads_back_as_written() {
        let held = [
            Modifiers::NONE,
            Modifiers::COMMAND,
            Modifiers::SHIFT,
            Modifiers::ALT,
            Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
            Modifiers::MAC_CMD | Modifiers::SHIFT,
            Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::ALT,
        ];
        for is_mac in [false, true] {
            for &key in Key::ALL {
                for modifiers in held {
                    let chord = Chord::new(modifiers, key).normalised(is_mac);
                    let text = chord.written(is_mac);
                    assert_eq!(
                        Chord::parse(&text).map(|c| c.normalised(is_mac)),
                        Some(chord),
                        "{text:?} does not read back"
                    );
                }
            }
            let mac_ctrl = Chord::new(Modifiers::CTRL | Modifiers::COMMAND, Key::F);
            assert_eq!(
                parse(&mac_ctrl.written(true)).normalised(true),
                mac_ctrl.normalised(true)
            );
        }
    }

    /// A hand-edited file is read generously: case, spaces, either name of
    /// the command key, a key by its symbol or its name.
    #[test]
    fn parsing_is_tolerant() {
        let ctrl_shift_n = Chord::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::N);
        for text in [
            "Ctrl+Shift+N",
            "ctrl+shift+n",
            " Shift + Cmd + N ",
            "CMD+SHIFT+KeyN",
        ] {
            assert_eq!(parse(text), ctrl_shift_n, "{text:?}");
        }
        assert_eq!(parse("MacCtrl+f").modifiers, Modifiers::CTRL);
        assert_eq!(parse("space").key(), Some(Key::Space));
        assert_eq!(parse("OpenBracket").key(), Some(Key::OpenBracket));
        assert_eq!(parse("-").key(), Some(Key::Minus));
        assert_eq!(parse("Ctrl+-"), Chord::new(Modifiers::COMMAND, Key::Minus));
        assert_eq!(parse("+").key(), Some(Key::Plus));
        assert_eq!(parse("Ctrl++"), Chord::new(Modifiers::COMMAND, Key::Plus));
        assert_eq!(parse("Ctrl + +"), Chord::new(Modifiers::COMMAND, Key::Plus));
        assert_eq!(parse("pagedown").key(), Some(Key::PageDown));
        assert_eq!(
            parse(" ctrl + mouse4 "),
            Chord::side(Modifiers::COMMAND, SideButton::Back)
        );
    }

    /// The Super key, pinned: it is a file format. `Win` in the settings a
    /// Windows machine writes and `Super` elsewhere, ahead of the other
    /// modifiers; either name, and `Meta`, is read on every machine.
    #[test]
    fn the_super_key_reads_back_as_written() {
        assert_eq!((super_name(true), super_name(false)), ("Win", "Super"));
        let name = super_name(cfg!(target_os = "windows"));
        let win_shift_i = Chord::new(Modifiers::MAC_CMD | Modifiers::SHIFT, Key::I);
        assert_eq!(win_shift_i.written(false), format!("{name}+Shift+I"));
        let all = Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT;
        assert_eq!(
            Chord::new(all, Key::I).written(false),
            format!("{name}+Ctrl+Alt+Shift+I")
        );
        for text in [
            "Win+Shift+I",
            "Super+Shift+I",
            "Meta+Shift+I",
            " shift + WIN + i ",
            "super+shift+KeyI",
        ] {
            assert_eq!(parse(text).normalised(false), win_shift_i, "{text:?}");
        }
        // A key of its own: not the bare key's chord, nor Ctrl's.
        let win_i = parse("Win+I").normalised(false);
        assert_ne!(win_i, parse("I").normalised(false));
        assert_ne!(win_i, parse("Ctrl+I").normalised(false));
        assert_ne!(win_i, parse("Ctrl+Win+I").normalised(false));
        // It types nothing, with Shift or without, is tried ahead of the
        // key without it, and takes no key from a text field: Win+C is no
        // copy.
        assert!(!win_i.types(false) && !win_shift_i.types(false));
        assert!(win_i.specificity() > parse("I").specificity());
        assert!(win_shift_i.specificity() > parse("Shift+I").specificity());
        assert_eq!(parse("Win+C").reserved(false), None);
        assert_eq!(parse("Win+Enter").reserved(false), None);
        assert_eq!(
            parse("Win+Tab").reserved(false),
            Some(Unbindable::Navigation)
        );
        // A global key keeps it, and the place it was pressed at.
        let global = BoundKey::global_at(win_shift_i, Some(Key::O));
        assert_eq!(global.written(false), format!("Global+{name}+Shift+I@O"));
        for text in ["Global+Win+Shift+I@O", "global+super+shift+i@o"] {
            let read = BoundKey::parse(text).unwrap();
            assert_eq!(read.chord.normalised(false), win_shift_i, "{text:?}");
            assert!(read.global && read.position == Some(Key::O), "{text:?}");
        }
        // On a Mac the key is the command key: the chord is Cmd's, and
        // written so.
        let cmd_shift_i = Chord::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
        for text in ["Win+Shift+I", "Super+Shift+I", "Cmd+Shift+I"] {
            assert_eq!(parse(text).normalised(true), cmd_shift_i, "{text:?}");
        }
        assert_eq!(parse("Win+Shift+I").written(true), "Cmd+Shift+I");
        assert_eq!(parse("Win+C").reserved(true), Some(Unbindable::TextEditing));
        // No key is named as the modifier is.
        for word in SUPER_NAMES {
            assert_eq!(key_named(word), None, "{word}");
        }
    }

    /// The side buttons by the names the reference gives them, with the
    /// modifiers a key takes, on both kinds of machine.
    #[test]
    fn a_side_button_reads_back_as_written() {
        let bare = |button| Chord::side(Modifiers::NONE, button);
        assert_eq!(bare(SideButton::Back).written(false), "Mouse4");
        assert_eq!(bare(SideButton::Forward).written(false), "Mouse5");
        let held = Chord::side(Modifiers::COMMAND | Modifiers::SHIFT, SideButton::Back);
        assert_eq!(held.written(false), "Ctrl+Shift+Mouse4");
        assert_eq!(held.written(true), "Cmd+Shift+Mouse4");
        for is_mac in [false, true] {
            for button in SideButton::ALL {
                for modifiers in [Modifiers::NONE, Modifiers::ALT, Modifiers::COMMAND] {
                    let chord = Chord::side(modifiers, button).normalised(is_mac);
                    assert_eq!(
                        Chord::parse(&chord.written(is_mac)).map(|c| c.normalised(is_mac)),
                        Some(chord)
                    );
                }
                // egui's button and back.
                assert_eq!(SideButton::of(button.button()), Some(button));
            }
        }
        // The buttons everything on screen is used with are no trigger.
        for button in [
            PointerButton::Primary,
            PointerButton::Secondary,
            PointerButton::Middle,
        ] {
            assert_eq!(SideButton::of(button), None);
        }
        for text in ["Mouse1", "Mouse3", "Mouse6", "Mouse"] {
            assert_eq!(Chord::parse(text), None, "{text:?}");
        }
    }

    /// A side button is ours whatever has focus, as a function key is, with
    /// Shift held or not; none is reserved; and one with a modifier is
    /// tried ahead of the bare button.
    #[test]
    fn a_side_button_types_nothing_and_is_never_reserved() {
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND] {
            let chord = Chord::side(modifiers, SideButton::Back);
            assert!(!chord.types(false) && !chord.types(true));
            assert_eq!(chord.reserved(false), None);
            // Shift stays: it is folded into the key only where the key
            // is typed with it.
            assert_eq!(chord.normalised(false).modifiers, modifiers);
        }
        let bare = Chord::side(Modifiers::NONE, SideButton::Back);
        let ctrl = Chord::side(Modifiers::COMMAND, SideButton::Back);
        assert!(ctrl.specificity() > bare.specificity());
        assert_ne!(bare, Chord::side(Modifiers::NONE, SideButton::Forward));
    }

    /// `Global+` ahead of a chord, pinned: it is a file format. A chord
    /// without it reads as it always did.
    #[test]
    fn a_global_key_reads_back_as_written() {
        let f13 = Chord::new(Modifiers::NONE, Key::F13);
        let global = BoundKey::global_at(f13, None);
        assert_eq!(global.written(false), "Global+F13");
        assert_eq!(BoundKey::from(f13).written(false), "F13");
        assert_eq!(BoundKey::parse("F13"), Some(BoundKey::from(f13)));
        for text in ["Global+F13", "global+f13", " GLOBAL + F13 "] {
            assert_eq!(BoundKey::parse(text), Some(global), "{text:?}");
        }
        for is_mac in [false, true] {
            for &key in Key::ALL {
                for modifiers in [Modifiers::NONE, Modifiers::COMMAND | Modifiers::SHIFT] {
                    let chord = Chord::new(modifiers, key).normalised(is_mac);
                    let key = BoundKey::global_at(chord, None);
                    let text = key.written(is_mac);
                    let read = BoundKey::parse(&text).map(|read| BoundKey {
                        chord: read.chord.normalised(is_mac),
                        ..read
                    });
                    assert_eq!(read, Some(key), "{text:?} does not read back");
                }
            }
        }
        // `Global` is no modifier of a chord, and names no key alone.
        for text in ["Global", "Global+", "Ctrl+Global+R", "Global+Global+R"] {
            assert_eq!(BoundKey::parse(text), None, "{text:?}");
        }
        assert_eq!(Chord::parse("Global+F13"), None);
    }

    /// `Global` alone, pinned: it is a file format. The global key the
    /// desktop picks for the action it is listed under, which has no chord
    /// to write; `Global+` and a chord reads as it did.
    #[test]
    fn a_key_of_the_desktops_choosing_reads_back_as_written() {
        let record = BoundKey::desktops(Shortcut::ToggleRecording);
        assert!(record.global && record.is_desktops());
        for is_mac in [false, true] {
            assert_eq!(record.written(is_mac), "Global");
            assert_eq!(record.chord.written(is_mac), "Global");
            assert_eq!(record.chord.normalised(is_mac), record.chord);
            assert!(!record.chord.types(is_mac));
            assert_eq!(record.reserved(is_mac), None);
        }
        for text in ["Global", "global", " GLOBAL "] {
            assert_eq!(
                BoundKey::parse_for(Shortcut::ToggleRecording, text),
                Some(record),
                "{text:?}"
            );
            assert!(BoundKey::names_the_desktops(text));
        }
        assert_eq!(record.chord.key(), None);
        // Each action's is a key of its own.
        let mark = BoundKey::desktops(Shortcut::AddMarker);
        assert_ne!(record, mark);
        assert_eq!(mark.written(false), "Global");
        // Every other entry is read as it was, whose-ever it is.
        let f13 = Chord::new(Modifiers::NONE, Key::F13);
        for (text, key) in [
            ("Global+F13", Some(BoundKey::global_at(f13, None))),
            ("Global+F13@Q", Some(BoundKey::global_at(f13, Some(Key::Q)))),
            ("F13", Some(BoundKey::from(f13))),
            ("Global+", None),
            ("Global@Q", None),
            ("Globals", None),
        ] {
            let read = BoundKey::parse_for(Shortcut::ToggleRecording, text);
            assert_eq!(read, key, "{text:?}");
            assert!(!BoundKey::names_the_desktops(text), "{text:?}");
        }
    }

    /// `Global~` and a token, pinned: it is a file format. The key of the
    /// desktop's choosing as the editor adds it, another key than `Global`
    /// alone and than one with another token; it reads back as the same.
    #[test]
    fn a_key_of_the_desktops_choosing_keeps_its_token() {
        let shortcut = Shortcut::ToggleRecording;
        let old = BoundKey::desktops(shortcut);
        let token = Token(0x01a2_b3c4);
        let added = BoundKey::desktops_with(shortcut, Some(token));
        assert!(added.global && added.is_desktops());
        assert_eq!(added.chord.desktops_token(), Some(token));
        assert_eq!(old.chord.desktops_token(), None);
        assert_ne!(added, old);
        assert_ne!(added, BoundKey::desktops_with(shortcut, Some(Token(1))));
        for is_mac in [false, true] {
            assert_eq!(added.written(is_mac), "Global~01a2b3c4");
            assert_eq!(added.chord.normalised(is_mac), added.chord);
            assert_eq!(added.reserved(is_mac), None);
        }
        for text in ["Global~01a2b3c4", "global~01A2B3C4", " GLOBAL ~ 1a2b3c4 "] {
            assert_eq!(BoundKey::parse_for(shortcut, text), Some(added), "{text:?}");
            assert!(BoundKey::names_the_desktops(text));
        }
        // No token, or none that is one: no key.
        for text in [
            "Global~",
            "Global~xyz",
            "Global~123456789",
            "Global~1~2",
            "F13~1",
        ] {
            assert_eq!(BoundKey::parse_for(shortcut, text), None, "{text:?}");
            assert!(!BoundKey::names_the_desktops(text), "{text:?}");
        }
        // One made now reads back, and is not the one made a moment later.
        let now = BoundKey::desktops_added(shortcut);
        assert_eq!(
            BoundKey::parse_for(shortcut, &now.written(false)),
            Some(now)
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_ne!(BoundKey::desktops_added(shortcut), now);
        // No key is named so: the word is free.
        assert!(Key::ALL.iter().all(|key| {
            !key.name().eq_ignore_ascii_case(GLOBAL)
                && !key.symbol_or_name().eq_ignore_ascii_case(GLOBAL)
        }));
    }

    /// `@` and a key's name after a global key, pinned: it is a file
    /// format. The name is egui's own for the key, never its symbol.
    #[test]
    fn a_global_keys_position_reads_back_as_written() {
        let ctrl_a = Chord::new(Modifiers::COMMAND, Key::A);
        let at_q = BoundKey::global_at(ctrl_a, Some(Key::Q));
        assert_eq!(at_q.position, Some(Key::Q));
        assert_eq!(at_q.written(false), "Global+Ctrl+A@Q");
        assert_eq!(at_q.written(true), "Global+Cmd+A@Q");
        let bracket = BoundKey::global_at(ctrl_a, Some(Key::OpenBracket));
        assert_eq!(bracket.written(false), "Global+Ctrl+A@OpenBracket");
        for text in [
            "Global+Ctrl+A@Q",
            "global+ctrl+a@q",
            " Global + Ctrl + A @ KeyQ ",
        ] {
            assert_eq!(BoundKey::parse(text), Some(at_q), "{text:?}");
            assert!(!at_q.misplaced(text));
        }
        // Every key at every place, on both kinds of machine.
        for is_mac in [false, true] {
            for &key in Key::ALL {
                for &position in Key::ALL {
                    let chord = Chord::new(Modifiers::ALT, key).normalised(is_mac);
                    let key = BoundKey {
                        chord,
                        global: true,
                        position: Some(position),
                    };
                    let text = key.written(is_mac);
                    let read = BoundKey::parse(&text).map(|read| BoundKey {
                        chord: read.chord.normalised(is_mac),
                        ..read
                    });
                    assert_eq!(read, Some(key), "{text:?} does not read back");
                }
            }
        }
    }

    /// A key pressed where a US keyboard has it has nothing to remember,
    /// and neither has a side button.
    #[test]
    fn a_position_is_kept_only_where_it_says_something() {
        let a = Chord::new(Modifiers::NONE, Key::A);
        let same = BoundKey::global_at(a, Some(Key::A));
        assert_eq!(same.position, None);
        assert_eq!(same.written(false), "Global+A");
        assert_eq!(BoundKey::global_at(a, None).position, None);
        let side = Chord::side(Modifiers::NONE, SideButton::Back);
        assert_eq!(BoundKey::global_at(side, Some(Key::Q)).position, None);
    }

    /// `@` and a place after a key of the window's own, pinned: it is a
    /// file format. Kept even where it is the key's own place, which says
    /// that the key was pressed there: AZERTY's `à` pressed with Ctrl and
    /// Alt is `Ctrl+Alt+0` at `0`.
    #[test]
    fn a_window_keys_position_reads_back_as_written() {
        let ctrl_alt_0 = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::Num0);
        let pressed = BoundKey::window_at(ctrl_alt_0, Some(Key::Num0));
        assert_eq!(pressed.position, Some(Key::Num0));
        assert!(!pressed.global);
        assert_eq!(pressed.written(false), "Ctrl+Alt+0@0");
        assert_eq!(pressed.written(true), "Cmd+Alt+0@0");
        for text in ["Ctrl+Alt+0@0", "ctrl+alt+0@0", " Ctrl + Alt + 0 @ 0 "] {
            assert_eq!(BoundKey::parse(text), Some(pressed), "{text:?}");
            assert!(!pressed.misplaced(text));
        }
        let a = Chord::new(Modifiers::NONE, Key::A);
        let at_q = BoundKey::window_at(a, Some(Key::Q));
        assert_eq!(at_q.written(false), "A@Q");
        assert_eq!(BoundKey::parse("A@Q"), Some(at_q));
        let at_semicolon = BoundKey::window_at(a, Some(Key::Semicolon));
        assert_eq!(at_semicolon.written(false), "A@Semicolon");
        assert_eq!(BoundKey::parse("A@;"), Some(at_semicolon));
        // Nobody pressed a key that has no place: it reads as before.
        assert_eq!(BoundKey::parse("A"), Some(BoundKey::from(a)));
        assert_eq!(BoundKey::window_at(a, None), BoundKey::from(a));
        // Every key of the typing block at every place of it.
        for &key in &super::super::layout::PLACES {
            for &position in &super::super::layout::PLACES {
                let chord = Chord::new(Modifiers::SHIFT, key);
                let key = BoundKey::window_at(chord, Some(position));
                assert_eq!(key.position, Some(position));
                let text = key.written(false);
                assert_eq!(BoundKey::parse(&text), Some(key), "{text:?}");
            }
        }
    }

    /// A key of the window's own has a place only where the place says
    /// which key it is.
    #[test]
    fn a_window_key_outside_the_typing_block_has_no_position() {
        let none = Modifiers::NONE;
        // The keypad's 7 without NumLock is Home, reported where the main
        // block has its 7; and a function key is no key of the block.
        for (key, at) in [
            (Key::Home, Key::Num7),
            (Key::F13, Key::F13),
            (Key::Space, Key::Q),
        ] {
            let chord = Chord::new(none, key);
            assert_eq!(
                BoundKey::window_at(chord, Some(at)),
                chord.into(),
                "{key:?}"
            );
        }
        // A place outside the block is none.
        let a = Chord::new(none, Key::A);
        assert_eq!(BoundKey::window_at(a, Some(Key::F13)), a.into());
        // `?` says Shift already: at its place alone it would be `/` too.
        let question = Chord::new(none, Key::Questionmark);
        assert_eq!(
            BoundKey::window_at(question, Some(Key::Slash)),
            question.into()
        );
        assert_eq!(BoundKey::parse("?@/"), Some(question.into()));
        assert!(BoundKey::from(question).misplaced("?@/"));
        let side = Chord::side(none, SideButton::Back);
        assert_eq!(BoundKey::window_at(side, Some(Key::Q)), side.into());
    }

    /// What follows an `@` and means nothing is dropped, and the key
    /// before it is read as it would be without: a hand-edited file loses
    /// no key to it.
    #[test]
    fn a_position_that_means_nothing_is_dropped() {
        let f13 = Chord::new(Modifiers::NONE, Key::F13);
        let global = BoundKey::global_at(f13, None);
        for text in [
            "Global+F13@",
            "Global+F13@NoSuchKey",
            "Global+F13@Ctrl+Q",
            "Global+F13@Mouse4",
        ] {
            assert_eq!(BoundKey::parse(text), Some(global), "{text:?}");
            assert!(global.misplaced(text), "{text:?}");
        }
        // Only the last `@` starts the position.
        for text in ["Global+F13@Q@W", "Global+F13@@"] {
            assert_eq!(BoundKey::parse(text), None, "{text:?}");
        }
        // A key outside the typing block is the same key at every place.
        assert_eq!(BoundKey::parse("F13@Q"), Some(BoundKey::from(f13)));
        assert!(BoundKey::from(f13).misplaced("F13@Q"));
        assert!(!BoundKey::from(f13).misplaced("F13"));
        for text in ["@", "@Q", "Global+@Q", "Global@Q"] {
            assert_eq!(BoundKey::parse(text), None, "{text:?}");
        }
        assert_eq!(Chord::parse("F13@Q"), None);
    }

    /// The mark is free: no key's name or symbol has it, so cutting a
    /// chord string at it never cuts a key in two.
    #[test]
    fn no_key_is_named_with_the_position_mark() {
        for key in Key::ALL {
            for mark in [AT, TOKEN_MARK] {
                assert!(!key.name().contains(mark), "{key:?}");
                assert!(!key.symbol_or_name().contains(mark), "{key:?}");
            }
        }
        assert_eq!(key_named("@"), None);
        assert_eq!(key_named("~"), None);
    }

    /// A system holds keys, not a mouse's buttons.
    #[test]
    fn a_side_button_is_no_global_key() {
        let side = Chord::side(Modifiers::NONE, SideButton::Back);
        let global = BoundKey::parse("Global+Mouse4").unwrap();
        assert_eq!(global, BoundKey::global_at(side, None));
        assert_eq!(global.reserved(false), Some(Unbindable::SideButtonGlobal));
        assert_eq!(BoundKey::from(side).reserved(false), None);
        // What no key may be, no global key may be.
        assert_eq!(
            BoundKey::parse("Global+Tab").unwrap().reserved(false),
            Some(Unbindable::Navigation)
        );
        assert_eq!(BoundKey::parse("Global+F13").unwrap().reserved(false), None);
    }

    #[test]
    fn what_names_no_chord_is_refused() {
        for text in [
            "",
            "Ctrl",
            "Ctrl+",
            "Hyper+N",
            "Ctrl++N",
            "Ctrl+Shift",
            "NoSuchKey",
            "+N",
        ] {
            assert_eq!(Chord::parse(text), None, "{text:?}");
        }
    }

    /// Chords that are one press on this machine are one chord.
    #[test]
    fn the_same_press_is_the_same_chord() {
        let same = |a: &str, b: &str, is_mac| {
            assert_eq!(
                parse(a).normalised(is_mac),
                parse(b).normalised(is_mac),
                "{a} and {b}"
            );
        };
        same("Shift+?", "?", false);
        same("Ctrl+Shift+Plus", "Ctrl+Plus", false);
        // Away from a Mac the Control key is the command key.
        same("MacCtrl+R", "Ctrl+R", false);
        assert_ne!(
            parse("MacCtrl+R").normalised(true),
            parse("Cmd+R").normalised(true)
        );
        assert_eq!(
            Chord::new(Modifiers::MAC_CMD, Key::M).normalised(true),
            parse("Cmd+M").normalised(true)
        );
        // Shift on a letter is a chord of its own.
        assert_ne!(
            parse("Shift+N").normalised(false),
            parse("N").normalised(false)
        );
    }

    /// Which chords a focused widget may be owed: those that could type
    /// into it or move within it.
    #[test]
    fn a_chord_types_unless_it_has_a_command_modifier_or_is_a_function_key() {
        let types = |modifiers, key| Chord::new(modifiers, key).types(false);
        assert!(types(Modifiers::NONE, Key::N));
        assert!(types(Modifiers::SHIFT, Key::N));
        assert!(types(Modifiers::NONE, Key::Space));
        assert!(types(Modifiers::NONE, Key::ArrowLeft));
        assert!(types(Modifiers::NONE, Key::Home));
        assert!(!types(Modifiers::COMMAND, Key::N));
        assert!(!types(Modifiers::CTRL, Key::N));
        assert!(!types(Modifiers::MAC_CMD, Key::M));
        assert!(!types(Modifiers::ALT, Key::N));
        assert!(!types(Modifiers::NONE, Key::F1));
        assert!(!types(Modifiers::SHIFT, Key::F11));
        assert!(!types(Modifiers::NONE, Key::F35));
        // Option+N types `˜` on a Mac.
        assert!(Chord::new(Modifiers::ALT, Key::N).types(true));
        assert!(!Chord::new(Modifiers::ALT | Modifiers::COMMAND, Key::N).types(true));
    }

    #[test]
    fn the_reserved_chords_are_refused_with_their_reason() {
        let reserved = |text: &str| parse(text).reserved(false);
        for text in [
            "Esc",
            "Enter",
            "Tab",
            "Shift+Tab",
            "Ctrl+Tab",
            "Ctrl+Alt+Tab",
        ] {
            assert_eq!(reserved(text), Some(Unbindable::Navigation), "{text}");
        }
        for text in [
            "Ctrl+C",
            "Ctrl+X",
            "Ctrl+V",
            "Ctrl+Z",
            "Ctrl+Y",
            "Ctrl+A",
            "Ctrl+Shift+Z",
            "Cmd+c",
            "MacCtrl+C",
        ] {
            assert_eq!(reserved(text), Some(Unbindable::TextEditing), "{text}");
        }
        for text in [
            "C",
            "Shift+A",
            "Ctrl+Alt+C",
            "Ctrl+Enter",
            "Alt+Enter",
            "Space",
            "Home",
            "Left",
            "Ctrl+B",
            "F13",
        ] {
            assert_eq!(reserved(text), None, "{text}");
        }
        // A Mac's Control key is not its command key: Control+A is free.
        assert_eq!(parse("MacCtrl+A").reserved(true), None);
        assert_eq!(parse("Cmd+A").reserved(true), Some(Unbindable::TextEditing));
    }
}
