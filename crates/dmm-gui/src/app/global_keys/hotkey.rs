//! Global keys on Windows and macOS: hot keys the system holds for the app,
//! asked for through the `global-hotkey` crate (`RegisterHotKey` on
//! Windows, Carbon's `RegisterEventHotKey` on macOS, which asks the user
//! for no permission).
//!
//! The system reports a press on the thread the window runs on, from the
//! event loop winit already turns: the crate's one handler per process
//! ([`forward`]) puts it in a bounded queue and wakes the window, which may
//! be drawing nothing while another app has the focus.
//!
//! How a chord is named to the crate ([`hotkey_of`]) is built and tested on
//! every system; the rest only where the crate is.
//!
//! What the two systems make of a key differs:
//!
//! - Windows takes a letter or a digit as the key that types it on the
//!   layout in use. The crate names a punctuation key by the place it has
//!   on a US keyboard, so Windows is asked which key types the character on
//!   the layout in use ([`Layout`]) and the crate is given the name it
//!   turns into that key ([`code_of_vk`]). Untested on a layout that is not
//!   US (`docs/verification-backlog.md`, "GUI global keys").
//! - macOS knows a hot key by its place on the keyboard alone, so it is
//!   asked for the place the key was pressed at when it was given
//!   ([`Ask::position`]), which the settings keep; a key they name without
//!   one is asked for at the place it has on a US keyboard. Untested on a
//!   Mac (`docs/verification-backlog.md`, "GUI global keys").
//! - Windows keeps F12 alone for a debugger and the Windows key's
//!   combinations for itself; a chord has no Windows key to ask with.

#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::sync::Mutex;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

#[cfg(any(target_os = "windows", target_os = "macos"))]
use eframe::egui;
use eframe::egui::Key;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
// The crate's own key names, for the test of the table where the crate is
// not built.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
use keyboard_types::{Code, Modifiers};

use super::Chord;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use super::{Answer, Ask, Backend, Event, KeyId, Refusal};

/// The crate's name for `key`: the key that has it unshifted on a US
/// keyboard, which is how egui names a place on the keyboard too. `None`
/// for a key the crate cannot ask the system for: one typed with Shift on
/// that keyboard (`?`, `+`), whose place another layout moves, the function
/// keys past F24, and on a Mac (`mac`) past F20.
fn code(key: Key, mac: bool) -> Option<Code> {
    Some(match key {
        Key::ArrowDown => Code::ArrowDown,
        Key::ArrowLeft => Code::ArrowLeft,
        Key::ArrowRight => Code::ArrowRight,
        Key::ArrowUp => Code::ArrowUp,
        Key::Escape => Code::Escape,
        Key::Tab => Code::Tab,
        Key::Backspace => Code::Backspace,
        Key::Enter => Code::Enter,
        Key::Space => Code::Space,
        Key::Insert => Code::Insert,
        Key::Delete => Code::Delete,
        Key::Home => Code::Home,
        Key::End => Code::End,
        Key::PageUp => Code::PageUp,
        Key::PageDown => Code::PageDown,
        Key::Comma => Code::Comma,
        Key::Backslash => Code::Backslash,
        Key::Slash => Code::Slash,
        Key::OpenBracket => Code::BracketLeft,
        Key::CloseBracket => Code::BracketRight,
        Key::Backtick => Code::Backquote,
        Key::Minus => Code::Minus,
        Key::Period => Code::Period,
        Key::Equals => Code::Equal,
        Key::Semicolon => Code::Semicolon,
        Key::Quote => Code::Quote,
        Key::Num0 => Code::Digit0,
        Key::Num1 => Code::Digit1,
        Key::Num2 => Code::Digit2,
        Key::Num3 => Code::Digit3,
        Key::Num4 => Code::Digit4,
        Key::Num5 => Code::Digit5,
        Key::Num6 => Code::Digit6,
        Key::Num7 => Code::Digit7,
        Key::Num8 => Code::Digit8,
        Key::Num9 => Code::Digit9,
        Key::A => Code::KeyA,
        Key::B => Code::KeyB,
        Key::C => Code::KeyC,
        Key::D => Code::KeyD,
        Key::E => Code::KeyE,
        Key::F => Code::KeyF,
        Key::G => Code::KeyG,
        Key::H => Code::KeyH,
        Key::I => Code::KeyI,
        Key::J => Code::KeyJ,
        Key::K => Code::KeyK,
        Key::L => Code::KeyL,
        Key::M => Code::KeyM,
        Key::N => Code::KeyN,
        Key::O => Code::KeyO,
        Key::P => Code::KeyP,
        Key::Q => Code::KeyQ,
        Key::R => Code::KeyR,
        Key::S => Code::KeyS,
        Key::T => Code::KeyT,
        Key::U => Code::KeyU,
        Key::V => Code::KeyV,
        Key::W => Code::KeyW,
        Key::X => Code::KeyX,
        Key::Y => Code::KeyY,
        Key::Z => Code::KeyZ,
        Key::F1 => Code::F1,
        Key::F2 => Code::F2,
        Key::F3 => Code::F3,
        Key::F4 => Code::F4,
        Key::F5 => Code::F5,
        Key::F6 => Code::F6,
        Key::F7 => Code::F7,
        Key::F8 => Code::F8,
        Key::F9 => Code::F9,
        Key::F10 => Code::F10,
        Key::F11 => Code::F11,
        Key::F12 => Code::F12,
        Key::F13 => Code::F13,
        Key::F14 => Code::F14,
        Key::F15 => Code::F15,
        Key::F16 => Code::F16,
        Key::F17 => Code::F17,
        Key::F18 => Code::F18,
        Key::F19 => Code::F19,
        Key::F20 => Code::F20,
        // The crate has no place on a Mac's keyboard for these four.
        Key::F21 | Key::F22 | Key::F23 | Key::F24 if mac => return None,
        Key::F21 => Code::F21,
        Key::F22 => Code::F22,
        Key::F23 => Code::F23,
        Key::F24 => Code::F24,
        _ => return None,
    })
}

/// The character a punctuation key types without Shift, for the keys the
/// crate names by their place on a US keyboard: the ones another layout
/// has elsewhere.
fn punctuation(key: Key) -> Option<char> {
    Some(match key {
        Key::Comma => ',',
        Key::Backslash => '\\',
        Key::Slash => '/',
        Key::OpenBracket => '[',
        Key::CloseBracket => ']',
        Key::Backtick => '`',
        Key::Minus => '-',
        Key::Period => '.',
        Key::Equals => '=',
        Key::Semicolon => ';',
        Key::Quote => '\'',
        _ => return None,
    })
}

/// The crate's name for the key Windows knows by the virtual-key code `vk`:
/// the crate's own table (`key_to_vk` in its `platform_impl/windows`) read
/// backwards, for the keys a character can be on. `None` for a key that
/// table has no name for, `VK_OEM_8` among them (the `!` of a French
/// keyboard).
fn code_of_vk(vk: u8) -> Option<Code> {
    const LETTERS: [Code; 26] = [
        Code::KeyA,
        Code::KeyB,
        Code::KeyC,
        Code::KeyD,
        Code::KeyE,
        Code::KeyF,
        Code::KeyG,
        Code::KeyH,
        Code::KeyI,
        Code::KeyJ,
        Code::KeyK,
        Code::KeyL,
        Code::KeyM,
        Code::KeyN,
        Code::KeyO,
        Code::KeyP,
        Code::KeyQ,
        Code::KeyR,
        Code::KeyS,
        Code::KeyT,
        Code::KeyU,
        Code::KeyV,
        Code::KeyW,
        Code::KeyX,
        Code::KeyY,
        Code::KeyZ,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit0,
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
    ];
    Some(match vk {
        // `VK_0` to `VK_9` and `VK_A` to `VK_Z` are the characters' codes.
        b'0'..=b'9' => DIGITS[usize::from(vk - b'0')],
        b'A'..=b'Z' => LETTERS[usize::from(vk - b'A')],
        vk::OEM_1 => Code::Semicolon,
        vk::OEM_PLUS => Code::Equal,
        vk::OEM_COMMA => Code::Comma,
        vk::OEM_MINUS => Code::Minus,
        vk::OEM_PERIOD => Code::Period,
        vk::OEM_2 => Code::Slash,
        vk::OEM_3 => Code::Backquote,
        vk::OEM_4 => Code::BracketLeft,
        vk::OEM_5 => Code::Backslash,
        vk::OEM_6 => Code::BracketRight,
        vk::OEM_7 => Code::Quote,
        vk::OEM_102 => Code::IntlBackslash,
        _ => return None,
    })
}

/// Windows' virtual-key codes for the keys whose character depends on the
/// layout (`the_virtual_keys_are_windows_own` holds them to `windows-sys`).
mod vk {
    pub(super) const OEM_1: u8 = 0xBA;
    pub(super) const OEM_PLUS: u8 = 0xBB;
    pub(super) const OEM_COMMA: u8 = 0xBC;
    pub(super) const OEM_MINUS: u8 = 0xBD;
    pub(super) const OEM_PERIOD: u8 = 0xBE;
    pub(super) const OEM_2: u8 = 0xBF;
    pub(super) const OEM_3: u8 = 0xC0;
    pub(super) const OEM_4: u8 = 0xDB;
    pub(super) const OEM_5: u8 = 0xDC;
    pub(super) const OEM_6: u8 = 0xDD;
    pub(super) const OEM_7: u8 = 0xDE;
    pub(super) const OEM_102: u8 = 0xE2;
}

/// The crate's name for the key that types a character, from what Windows'
/// `VkKeyScanW` said of it (`scan`): the key's virtual-key code in the low
/// byte and the modifiers to hold in the high one, or -1 where the layout
/// has no key for it. `None` unless the key types it with nothing held: a
/// character behind Shift or AltGr is another chord than the one asked for,
/// and is refused, not guessed at.
fn code_of_scan(scan: i16) -> Option<Code> {
    let [vk, held] = scan.to_le_bytes();
    (scan != -1 && held == 0).then(|| code_of_vk(vk)).flatten()
}

/// Which key types a character on the keyboard layout in use, as Windows'
/// `VkKeyScanW` answers. `None` on a system whose hot keys are not asked
/// for by what they type.
type Layout<'a> = Option<&'a dyn Fn(char) -> i16>;

/// `chord`, in its one form ([`Chord::normalised`]), as the crate is asked
/// for it, or `None` if it cannot be. The command key is ⌘ on a Mac
/// (`mac`), whose Control key is a modifier of its own, and Ctrl elsewhere.
///
/// A Mac is asked for the key at `position`, where the chord's was pressed
/// when it was given, if that is known. Which chords can be asked for stays
/// the chord's to say: one whose key folds Shift into itself (`?`) is none
/// at any place, since the chord no longer says whether Shift was held.
/// Elsewhere the place is not used: Windows finds a letter or a digit on
/// the layout in use by itself, and is asked through `layout` where a
/// punctuation key is.
fn hotkey_of(
    chord: Chord,
    position: Option<Key>,
    mac: bool,
    layout: Layout<'_>,
) -> Option<(Modifiers, Code)> {
    let key = chord.key()?;
    let named = code(key, mac)?;
    let code = match (position, layout, punctuation(key)) {
        (Some(position), _, _) if mac => code(position, mac)?,
        (_, Some(layout), Some(typed)) if !mac => code_of_scan(layout(typed))?,
        _ => named,
    };
    let m = chord.modifiers;
    let command = m.command || m.mac_cmd;
    let mut modifiers = Modifiers::empty();
    for (held, modifier) in [
        (m.shift, Modifiers::SHIFT),
        (m.alt, Modifiers::ALT),
        (m.ctrl || (command && !mac), Modifiers::CONTROL),
        (command && mac, Modifiers::META),
    ] {
        if held {
            modifiers |= modifier;
        }
    }
    Some((modifiers, code))
}

/// What is waiting for the window at most: more presses than that is a
/// window that is not reading, and they are dropped.
#[cfg(any(target_os = "windows", target_os = "macos"))]
const QUEUE: usize = 64;

/// Where the crate's handler puts a press: the queue of the backend made
/// last, and the window to wake.
#[cfg(any(target_os = "windows", target_os = "macos"))]
struct Listener {
    presses: SyncSender<u32>,
    ctx: egui::Context,
    /// Which backend made it ([`HotKeys::owner`]).
    owner: u64,
}

/// The crate takes one handler for the life of the process and ignores
/// every later one, so the handler is [`forward`] and what changes is whom
/// it forwards to: a second window's backend takes over from the first.
#[cfg(any(target_os = "windows", target_os = "macos"))]
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);

/// The owner the next backend made takes.
#[cfg(any(target_os = "windows", target_os = "macos"))]
static NEXT_OWNER: AtomicU64 = AtomicU64::new(0);

/// The crate's handler. A press acts and a release does not; the crate
/// reports a key held down once, as it is asked to (`HotKey::new` does not
/// repeat).
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn forward(event: GlobalHotKeyEvent) {
    if event.state != HotKeyState::Pressed {
        return;
    }
    let Ok(listener) = LISTENER.lock() else {
        return;
    };
    if let Some(listener) = listener.as_ref() {
        // A full queue drops the press: one read a minute late is worse
        // than one lost. A closed one is a window that is gone.
        let _ = listener.presses.try_send(event.id);
        listener.ctx.request_repaint();
    }
}

/// Which key types `typed` on the keyboard layout of the thread that asks,
/// the window's: Windows' answer, for [`code_of_scan`] to read. -1 for a
/// character outside the Basic Multilingual Plane, which no key is asked
/// for.
#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "one Win32 call: nothing safe says which key types a character"
)]
fn key_typing(typed: char) -> i16 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;
    let mut units = [0u16; 2];
    let [unit] = typed.encode_utf16(&mut units) else {
        return -1;
    };
    // SAFETY: `VkKeyScanW` takes a UTF-16 code unit by value and returns an
    // integer; it reads no memory of ours and has no precondition. It is
    // the only way to learn which key types a character on the layout in
    // use: the `global-hotkey` crate asks for a punctuation key by its US
    // place, which is another key on most other layouts.
    unsafe { VkKeyScanW(*unit) }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(super) struct HotKeys {
    manager: GlobalHotKeyManager,
    /// The keys the system holds for us, each as the crate knows it: it
    /// reports a press by an id of its own making.
    held: Vec<(KeyId, HotKey)>,
    presses: Receiver<u32>,
    /// What its [`Listener`] is known by, to be taken back when it goes.
    owner: u64,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl HotKeys {
    /// Ask the system for its hot keys. From the thread the window runs
    /// on: Windows reports a press to the thread that asked, macOS to the
    /// main thread. `ctx` is woken when a press arrives.
    pub(super) fn start(ctx: egui::Context) -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let (sender, presses) = sync_channel(QUEUE);
        let owner = NEXT_OWNER.fetch_add(1, Ordering::Relaxed);
        let listener = Listener {
            presses: sender,
            ctx,
            owner,
        };
        *LISTENER.lock().map_err(|e| e.to_string())? = Some(listener);
        GlobalHotKeyEvent::set_event_handler(Some(forward));
        Ok(Self {
            manager,
            held: Vec::new(),
            presses,
            owner,
        })
    }
}

/// A backend that goes takes its listener with it, unless a later one has
/// taken over: a press is then no longer handed to a window that is gone.
#[cfg(any(target_os = "windows", target_os = "macos"))]
impl Drop for HotKeys {
    fn drop(&mut self) {
        if let Ok(mut listener) = LISTENER.lock()
            && listener.as_ref().is_some_and(|l| l.owner == self.owner)
        {
            *listener = None;
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl Backend for HotKeys {
    fn register(&mut self, id: KeyId, key: &Ask<'_>) -> Result<Answer, Refusal> {
        #[cfg(target_os = "windows")]
        let layout: Layout<'_> = Some(&key_typing);
        #[cfg(not(target_os = "windows"))]
        let layout: Layout<'_> = None;
        let mac = cfg!(target_os = "macos");
        let (modifiers, code) =
            hotkey_of(key.chord, key.position, mac, layout).ok_or(Refusal::NoSuchKey)?;
        let hotkey = HotKey::new(Some(modifiers), code);
        match self.manager.register(hotkey) {
            Ok(()) => {
                self.held.push((id, hotkey));
                Ok(Answer::Held)
            }
            Err(global_hotkey::Error::AlreadyRegistered(_)) => Err(Refusal::Taken),
            Err(error) => {
                log::warn!("global keys: the system refused a key: {error}");
                Err(Refusal::Failed)
            }
        }
    }

    fn unregister(&mut self, id: KeyId) {
        if let Some(at) = self.held.iter().position(|(held, _)| *held == id) {
            let (_, hotkey) = self.held.remove(at);
            if let Err(error) = self.manager.unregister(hotkey) {
                log::warn!("global keys: the system kept a key: {error}");
            }
        }
    }

    fn poll(&mut self) -> Vec<Event> {
        // What is queued now: a key pressed over and over must not keep
        // this going.
        let queued: Vec<_> = self.presses.try_iter().take(QUEUE).collect();
        queued
            .into_iter()
            .filter_map(|pressed| {
                let held = self.held.iter().find(|(_, hotkey)| hotkey.id() == pressed);
                held.map(|(id, _)| Event::Pressed(*id))
            })
            .collect()
    }
}

// The keys are given back when the backend goes: the crate's manager
// unregisters what it holds as it is dropped (macOS) or destroys the window
// the system holds them for (Windows).

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers as Held;

    fn asked(held: Held, key: Key, mac: bool) -> Option<(Modifiers, Code)> {
        hotkey_of(Chord::new(held, key).normalised(mac), None, mac, None)
    }

    /// A Mac holds the key that was pressed: on AZERTY the `A` is where a
    /// US keyboard has `Q`. Windows is asked for the letter, as before.
    #[test]
    fn a_mac_is_asked_for_the_place_the_key_was_pressed_at() {
        let cmd_a = |mac| Chord::new(Held::COMMAND, Key::A).normalised(mac);
        assert_eq!(
            hotkey_of(cmd_a(true), Some(Key::Q), true, None),
            Some((Modifiers::META, Code::KeyQ))
        );
        assert_eq!(
            hotkey_of(cmd_a(false), Some(Key::Q), false, None),
            Some((Modifiers::CONTROL, Code::KeyA))
        );
        // No place known: the one the key has on a US keyboard.
        assert_eq!(
            hotkey_of(cmd_a(true), None, true, None),
            Some((Modifiers::META, Code::KeyA))
        );
        // AZERTY's digits are typed with Shift, at the US digits' places;
        // its `M` is where a US keyboard has `;`.
        let shift_1 = Chord::new(Held::SHIFT, Key::Num1);
        assert_eq!(
            hotkey_of(shift_1, Some(Key::Num1), true, None),
            Some((Modifiers::SHIFT, Code::Digit1))
        );
        let m = Chord::new(Held::NONE, Key::M);
        assert_eq!(
            hotkey_of(m, Some(Key::Semicolon), true, None),
            Some((Modifiers::empty(), Code::Semicolon))
        );
    }

    /// A place decides which key is held, never whether one can be: what
    /// the crate has no name for stays refused.
    #[test]
    fn a_place_makes_no_key_askable() {
        let plain = |key| Chord::new(Held::NONE, key);
        // `?` says nothing of Shift any more.
        assert_eq!(
            hotkey_of(plain(Key::Questionmark), Some(Key::Slash), true, None),
            None
        );
        // A place the crate has no name for: the numeric keypad's `+`, as
        // egui names it, and F21 on a Mac.
        assert_eq!(hotkey_of(plain(Key::A), Some(Key::Plus), true, None), None);
        assert_eq!(hotkey_of(plain(Key::A), Some(Key::F21), true, None), None);
        assert_eq!(
            hotkey_of(plain(Key::A), Some(Key::F21), false, None),
            Some((Modifiers::empty(), Code::KeyA))
        );
    }

    #[test]
    fn a_key_is_asked_for_by_the_crates_name() {
        for mac in [false, true] {
            let plain = |key| asked(Held::NONE, key, mac);
            assert_eq!(plain(Key::A), Some((Modifiers::empty(), Code::KeyA)));
            assert_eq!(plain(Key::Num7), Some((Modifiers::empty(), Code::Digit7)));
            assert_eq!(plain(Key::Space), Some((Modifiers::empty(), Code::Space)));
            assert_eq!(
                plain(Key::OpenBracket),
                Some((Modifiers::empty(), Code::BracketLeft))
            );
            assert_eq!(
                plain(Key::ArrowLeft),
                Some((Modifiers::empty(), Code::ArrowLeft))
            );
        }
    }

    #[test]
    fn every_letter_digit_and_function_key_has_a_name() {
        let named = |key: Key, mac| code(key, mac).map(|code| code.to_string());
        for mac in [false, true] {
            for letter in 'A'..='Z' {
                let key = Key::from_name(&letter.to_string()).unwrap();
                assert_eq!(named(key, mac), Some(format!("Key{letter}")));
            }
            for digit in 0..=9 {
                let key = Key::from_name(&digit.to_string()).unwrap();
                assert_eq!(named(key, mac), Some(format!("Digit{digit}")));
            }
            // F13 to F24 are the keys nothing else uses; a Mac has them to
            // F20.
            for number in 1..=35 {
                let name = format!("F{number}");
                let key = Key::from_name(&name).unwrap();
                let last = if mac { 20 } else { 24 };
                assert_eq!(named(key, mac), (number <= last).then_some(name));
            }
        }
    }

    #[test]
    fn the_command_key_is_ctrl_or_cmd() {
        let n = Code::KeyN;
        assert_eq!(
            asked(Held::COMMAND, Key::N, false),
            Some((Modifiers::CONTROL, n))
        );
        assert_eq!(
            asked(Held::CTRL, Key::N, false),
            Some((Modifiers::CONTROL, n))
        );
        assert_eq!(
            asked(Held::COMMAND, Key::N, true),
            Some((Modifiers::META, n))
        );
        assert_eq!(
            asked(Held::MAC_CMD, Key::N, true),
            Some((Modifiers::META, n))
        );
        // A Mac's Control key is no command key.
        assert_eq!(
            asked(Held::CTRL, Key::N, true),
            Some((Modifiers::CONTROL, n))
        );
        assert_eq!(
            asked(Held::CTRL | Held::COMMAND, Key::N, true),
            Some((Modifiers::CONTROL | Modifiers::META, n))
        );
    }

    #[test]
    fn shift_and_alt_are_asked_for_as_held() {
        for mac in [false, true] {
            assert_eq!(
                asked(Held::SHIFT | Held::ALT, Key::F13, mac),
                Some((Modifiers::SHIFT | Modifiers::ALT, Code::F13))
            );
        }
    }

    #[test]
    fn a_key_the_crate_cannot_ask_for_has_no_name() {
        for mac in [false, true] {
            // Typed with Shift on one layout and without on another.
            for key in [Key::Questionmark, Key::Plus, Key::Colon, Key::Pipe] {
                assert_eq!(asked(Held::NONE, key, mac), None, "{key:?}");
            }
            assert_eq!(asked(Held::NONE, Key::BrowserBack, mac), None);
        }
        let side = Chord::side(Held::NONE, crate::app::shortcuts::SideButton::Back);
        assert_eq!(hotkey_of(side, None, false, None), None);
    }

    // --- Windows: the key that types a punctuation character ---

    /// `VkKeyScanW`'s answer: the key `vk` with the modifiers `held`.
    fn scan(vk: u8, held: u8) -> i16 {
        i16::from_le_bytes([vk, held])
    }

    /// What a US keyboard answers for each punctuation key.
    const US: [(Key, u8, Code); 11] = [
        (Key::Semicolon, vk::OEM_1, Code::Semicolon),
        (Key::Equals, vk::OEM_PLUS, Code::Equal),
        (Key::Comma, vk::OEM_COMMA, Code::Comma),
        (Key::Minus, vk::OEM_MINUS, Code::Minus),
        (Key::Period, vk::OEM_PERIOD, Code::Period),
        (Key::Slash, vk::OEM_2, Code::Slash),
        (Key::Backtick, vk::OEM_3, Code::Backquote),
        (Key::OpenBracket, vk::OEM_4, Code::BracketLeft),
        (Key::Backslash, vk::OEM_5, Code::Backslash),
        (Key::CloseBracket, vk::OEM_6, Code::BracketRight),
        (Key::Quote, vk::OEM_7, Code::Quote),
    ];

    /// On a US layout every punctuation key is asked for as it was before
    /// Windows was asked: the table read backwards agrees with [`code`].
    #[test]
    fn a_us_layout_gives_every_punctuation_key_its_own_name() {
        for (key, vk, name) in US {
            assert_eq!(code(key, false), Some(name), "{key:?}");
            assert_eq!(code_of_vk(vk), Some(name), "{key:?}");
            let typed = punctuation(key).unwrap();
            let layout = |asked: char| {
                assert_eq!(asked, typed);
                scan(vk, 0)
            };
            assert_eq!(
                hotkey_of(Chord::new(Held::ALT, key), None, false, Some(&layout)),
                Some((Modifiers::ALT, name))
            );
        }
        // The keys that are no punctuation are never asked about.
        let never = |_: char| panic!("asked about a key Windows finds itself");
        for key in [Key::A, Key::Num7, Key::F13, Key::Space, Key::ArrowLeft] {
            assert_eq!(
                hotkey_of(Chord::new(Held::NONE, key), None, false, Some(&never)),
                hotkey_of(Chord::new(Held::NONE, key), None, false, None),
            );
            assert_eq!(punctuation(key), None);
        }
    }

    /// Another layout has the character on another key: a French keyboard
    /// types `;` where a US one has `.`, `-` on the `6` and `,` where a US
    /// one has `m`; a German one has `-` where a US one has `/`.
    #[test]
    fn a_punctuation_key_is_asked_for_where_the_layout_has_it() {
        let asked = |key, answer: i16| {
            let layout = move |_: char| answer;
            hotkey_of(Chord::new(Held::NONE, key), None, false, Some(&layout)).map(|(_, c)| c)
        };
        let at = |vk| scan(vk, 0);
        assert_eq!(
            asked(Key::Semicolon, at(vk::OEM_PERIOD)),
            Some(Code::Period)
        );
        assert_eq!(asked(Key::Minus, at(b'6')), Some(Code::Digit6));
        assert_eq!(asked(Key::Comma, at(b'M')), Some(Code::KeyM));
        assert_eq!(asked(Key::Minus, at(vk::OEM_2)), Some(Code::Slash));
        assert_eq!(
            asked(Key::Backslash, at(vk::OEM_102)),
            Some(Code::IntlBackslash)
        );
    }

    /// Refused as a key the keyboard has not: a character the layout types
    /// with Shift, Ctrl+Alt (AltGr) or not at all, and one on a key the
    /// crate cannot name.
    #[test]
    fn a_character_behind_a_modifier_or_on_no_key_is_refused() {
        let asked = |answer: i16| {
            let layout = move |_: char| answer;
            hotkey_of(
                Chord::new(Held::NONE, Key::Slash),
                None,
                false,
                Some(&layout),
            )
        };
        // German: `/` is Shift+7, `\` is AltGr+ß.
        assert_eq!(asked(scan(b'7', 1)), None);
        assert_eq!(asked(scan(vk::OEM_4, 6)), None);
        assert_eq!(asked(-1), None);
        // `VK_OEM_8`, a numeric keypad's key, a function key.
        for vk in [0xDF, 0x6D, 0x70, 0x00, 0xFF] {
            assert_eq!(asked(scan(vk, 0)), None, "{vk:#x}");
        }
        assert_eq!(code_of_scan(scan(vk::OEM_1, 0)), Some(Code::Semicolon));
    }

    /// A Mac's hot keys are places: no layout is asked.
    #[test]
    fn a_mac_is_never_asked_which_key_types_a_character() {
        let never = |_: char| panic!("asked on a Mac");
        assert_eq!(
            hotkey_of(Chord::new(Held::NONE, Key::Slash), None, true, Some(&never)),
            Some((Modifiers::empty(), Code::Slash))
        );
    }

    /// The codes this file writes out are the ones Windows names.
    #[cfg(target_os = "windows")]
    #[test]
    fn the_virtual_keys_are_windows_own() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse as win;
        for (ours, theirs) in [
            (vk::OEM_1, win::VK_OEM_1),
            (vk::OEM_PLUS, win::VK_OEM_PLUS),
            (vk::OEM_COMMA, win::VK_OEM_COMMA),
            (vk::OEM_MINUS, win::VK_OEM_MINUS),
            (vk::OEM_PERIOD, win::VK_OEM_PERIOD),
            (vk::OEM_2, win::VK_OEM_2),
            (vk::OEM_3, win::VK_OEM_3),
            (vk::OEM_4, win::VK_OEM_4),
            (vk::OEM_5, win::VK_OEM_5),
            (vk::OEM_6, win::VK_OEM_6),
            (vk::OEM_7, win::VK_OEM_7),
            (vk::OEM_102, win::VK_OEM_102),
            (b'0', win::VK_0),
            (b'A', win::VK_A),
        ] {
            assert_eq!(u16::from(ours), theirs);
        }
    }
}
