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
//! - Both hold the key that was pressed when the chord was given
//!   ([`Ask::position`]), which the settings keep; a key they name without
//!   a place is asked for at the place it has on a US keyboard. What the
//!   chord's key is called is no guide to which key that was: egui names a
//!   key after the character it types where it has a name for it, and
//!   after its place on a US keyboard where it has none, and does not say
//!   which (`docs/egui-upstream-opportunities.md`, #22). On AZERTY both the
//!   `)` key and the `-` on the `6` arrive as `Minus`.
//! - macOS knows a hot key by its place on the keyboard alone. Untested on
//!   a Mac (`docs/verification-backlog.md`, "GUI key bindings").
//! - Windows knows a hot key by its virtual key, which the layout in use
//!   gives each place, and the crate names a key by the virtual key a US
//!   keyboard gives it (`key_to_vk` in its `platform_impl/windows`, one
//!   fixed table). So the place is turned into its scancode
//!   ([`scancode`]), Windows is asked which virtual key the layout has
//!   there ([`Layout`]), and the crate is given the name its table turns
//!   into that virtual key ([`code_of_vk`]). The layout asked about is
//!   the window's thread's, asked for again every time: a layout switch
//!   changes which key a place has. What each key of that layout types is
//!   asked here too, for the labels of the keys (`WindowsLayout`, the
//!   [`KeyLayout`](crate::app::shortcuts::key_layout::KeyLayout) of Windows).
//!   On a real Windows machine with a French keyboard (#7) hot
//!   keys register and act, the key held is the one pressed, keys and the
//!   defaults read as AZERTY prints them, the labels follow a layout
//!   switch, and the Windows key is taken as a modifier. What is left is
//!   in `docs/verification-backlog.md`, "GUI key bindings".
//! - Windows keeps F12 alone for a debugger, and some of the Windows key's
//!   combinations (Win+L) for itself.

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
#[cfg(target_os = "windows")]
use crate::app::shortcuts::key_layout::KeyLayout;
use crate::app::shortcuts::places;
#[cfg(any(test, target_os = "windows"))]
use crate::app::shortcuts::places::Printed;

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

/// The scancode of the place `key` has on a US keyboard, for the keys of
/// the typing block ([`places::scancode`]): the ones a layout decides the
/// meaning of. `None` for every other key, which is the same key on any
/// layout.
fn scancode(key: Key) -> Option<u32> {
    places::scancode(key).map(u32::from)
}

/// The crate's name for the key Windows knows by the virtual-key code `vk`:
/// the crate's own table (`key_to_vk` in its `platform_impl/windows`) read
/// backwards, for the keys of the typing block. The crate asks Windows for
/// nothing here: its table is fixed, so a name is one virtual key on every
/// layout. `None` for a key that table has no name for, `VK_OEM_8` among
/// them (the `!` of a French keyboard), and for 0, Windows' answer where
/// the layout has no key.
fn code_of_vk(vk: u32) -> Option<Code> {
    let vk = u8::try_from(vk).ok()?;
    Some(match vk {
        // `VK_0` to `VK_9` and `VK_A` to `VK_Z` are the characters' codes.
        b'0'..=b'9' | b'A'..=b'Z' => {
            return Key::from_name(char::from(vk).encode_utf8(&mut [0; 4]))
                .and_then(|key| code(key, false));
        }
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

/// What Windows is asked about the keyboard layout in use.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lookup {
    /// Which virtual key the layout has at this scancode: 0 where it has
    /// none.
    KeyAt(u32),
    /// Which character this virtual key types, with Shift held (`shift`)
    /// or nothing: 0 where it types none or more than one, with [`DEAD`]
    /// set where it is a dead key's.
    #[cfg(any(test, target_os = "windows"))]
    Typed { vk: u32, shift: bool },
}

/// Set in what a dead key types ([`Lookup::Typed`]): an accent that waits
/// for its letter.
#[cfg(any(test, target_os = "windows"))]
const DEAD: u32 = 1 << 31;

/// The keyboard layout in use, as Windows answers for it. `None` on a
/// system whose hot keys are not virtual keys.
type Layout<'a> = Option<&'a dyn Fn(Lookup) -> u32>;

/// The virtual key `layout` has where `key` was pressed: at `position` if
/// that is known and a place of the typing block, and else where a US
/// keyboard has `key`. `None` for a key outside the typing block, which is
/// the same key on every layout.
fn vk_at(key: Key, position: Option<Key>, layout: &dyn Fn(Lookup) -> u32) -> Option<u32> {
    let own = scancode(key)?;
    let at = position.and_then(scancode).unwrap_or(own);
    Some(layout(Lookup::KeyAt(at)))
}

/// What the keyboard has on the key Windows knows by the virtual key `vk`:
/// what it types with nothing held and with Shift, a dead key's accent
/// included. `None` wherever Windows names no character for the key alone.
#[cfg(any(test, target_os = "windows"))]
fn shown_on(vk: u32, layout: &dyn Fn(Lookup) -> u32) -> Option<Printed> {
    let typed = |shift| {
        char::from_u32(layout(Lookup::Typed { vk, shift }) & !DEAD)
            .filter(|typed| !typed.is_control() && !typed.is_whitespace())
    };
    Some(Printed {
        plain: typed(false)?,
        shifted: typed(true),
    })
}

/// What `layout` has on the key at `position`, a place of the typing block
/// ([`shown_on`]): AZERTY has `)` where egui says `Minus`, `&` at `1`, and
/// `:` at `Period`.
#[cfg(any(test, target_os = "windows"))]
fn printed_at(position: Key, layout: &dyn Fn(Lookup) -> u32) -> Option<Printed> {
    shown_on(layout(Lookup::KeyAt(scancode(position)?)), layout)
}

/// `chord`, in its one form ([`Chord::normalised`]), as the crate is asked
/// for it, or `None` if it cannot be. The command key is ⌘ on a Mac
/// (`mac`), whose Control key is a modifier of its own, and Ctrl elsewhere,
/// where `mac_cmd` is the Windows key.
///
/// The key asked for is the one at `position`, where the chord's was
/// pressed when it was given, if that is known, and else where a US
/// keyboard has the chord's key. Which chords can be asked for stays the
/// chord's to say: one whose key folds Shift into itself (`?`) is none at
/// any place, since the chord no longer says whether Shift was held.
///
/// A Mac takes the place itself. Windows is asked through `layout` which
/// virtual key the place has, for a key of the typing block; a key outside
/// it (F13, Space, an arrow) is the same on every layout, and so is every
/// key where there is no `layout` to ask.
fn hotkey_of(
    chord: Chord,
    position: Option<Key>,
    mac: bool,
    layout: Layout<'_>,
) -> Option<(Modifiers, Code)> {
    let key = chord.key()?;
    let named = code(key, mac)?;
    let code = match (position, layout) {
        (Some(position), _) if mac => code(position, mac)?,
        (_, Some(layout)) if !mac => match vk_at(key, position, layout) {
            Some(vk) => code_of_vk(vk)?,
            None => named,
        },
        _ => named,
    };
    let m = chord.modifiers;
    let command = m.command || (m.mac_cmd && mac);
    let mut modifiers = Modifiers::empty();
    for (held, modifier) in [
        (m.shift, Modifiers::SHIFT),
        (m.alt, Modifiers::ALT),
        (m.ctrl || (command && !mac), Modifiers::CONTROL),
        // ⌘ on a Mac and the Windows key elsewhere: the crate holds its
        // Meta as `MOD_WIN` on Windows.
        (m.mac_cmd || (command && mac), Modifiers::META),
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

/// The keyboard layout of the thread that asks, the window's, as Windows
/// knows it: its `HKL`, which is only compared and handed back.
#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "one Win32 call: nothing safe says which layout the window types with"
)]
fn layout_in_use() -> usize {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    // SAFETY: `GetKeyboardLayout` takes a thread id by value, 0 for the
    // calling thread, and returns a handle; it reads no memory of ours and
    // has no precondition. The handle is never dereferenced here.
    unsafe { GetKeyboardLayout(0) as usize }
}

/// Windows' answer about the keyboard layout `layout`
/// ([`layout_in_use`]).
#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "Win32 calls: nothing safe says which key a layout has at a place, or what it types"
)]
fn ask_layout(what: Lookup, layout: usize) -> u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        HKL, MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK, MapVirtualKeyExW, ToUnicodeEx, VK_SHIFT,
    };
    /// `ToUnicodeEx`: leave the keyboard's state as it is, a pending dead
    /// key included (Windows 10 1607 and later; ignored before).
    const KEEP_STATE: u32 = 1 << 2;
    let layout = layout as HKL;
    // SAFETY: `MapVirtualKeyExW` takes two integers and a layout handle by
    // value and returns an integer; it reads no memory of ours, and a
    // handle that is no layout's makes it answer for the layout in use. It
    // is the only way to learn which virtual key a layout has at a place:
    // the `global-hotkey` crate asks for a key by the virtual key a US
    // keyboard has there, which is another key on most other layouts.
    let map = |code, how| unsafe { MapVirtualKeyExW(code, how, layout) };
    let (vk, shift) = match what {
        Lookup::KeyAt(scancode) => return map(scancode, MAPVK_VSC_TO_VK),
        Lookup::Typed { vk, shift } => (vk, shift),
    };
    // The keys held, as `ToUnicodeEx` reads them: Shift or none. Not the
    // keys held now, which have nothing to do with the question.
    let mut held = [0u8; 256];
    held[usize::from(VK_SHIFT)] = if shift { 0x80 } else { 0 };
    let mut typed = [0u16; 8];
    // SAFETY: `ToUnicodeEx` reads the 256 bytes `held` points at, which is
    // the size it documents, and writes at most the `typed.len()` code
    // units it is told `typed` has room for; both arrays outlive the call,
    // and the other arguments are integers and a layout handle by value.
    // With `KEEP_STATE` it changes nothing the user types with. Nothing
    // safe says what a key types under Shift, which the label of a key
    // pressed with Shift needs.
    let count = unsafe {
        ToUnicodeEx(
            vk,
            map(vk, MAPVK_VK_TO_VSC),
            held.as_ptr(),
            typed.as_mut_ptr(),
            typed.len() as i32,
            KEEP_STATE,
            layout,
        )
    };
    match count {
        // A dead key: its accent, as a character of its own.
        ..=-1 => u32::from(typed[0]) | DEAD,
        1 => u32::from(typed[0]),
        // Nothing (0), or a ligature of several characters.
        _ => 0,
    }
}

/// The keyboard layout Windows has in use on the window's thread.
#[cfg(target_os = "windows")]
#[derive(Default)]
pub(in crate::app) struct WindowsLayout {
    /// The layout the last poll saw ([`layout_in_use`]).
    in_use: Option<usize>,
}

#[cfg(target_os = "windows")]
impl KeyLayout for WindowsLayout {
    fn poll(&mut self) -> bool {
        let now = Some(layout_in_use());
        let switched = self.in_use != now;
        self.in_use = now;
        switched
    }

    fn printed(&self, position: Key) -> Option<Printed> {
        let in_use = self.in_use?;
        printed_at(position, &|what| ask_layout(what, in_use))
    }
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
        let in_use = layout_in_use();
        #[cfg(target_os = "windows")]
        let ask = move |what| ask_layout(what, in_use);
        #[cfg(target_os = "windows")]
        let layout: Layout<'_> = Some(&ask);
        #[cfg(not(target_os = "windows"))]
        let layout: Layout<'_> = None;
        let mac = cfg!(target_os = "macos");
        let (modifiers, code) =
            hotkey_of(key.chord, key.position, mac, layout).ok_or(Refusal::NoSuchKey)?;
        let hotkey = HotKey::new(Some(modifiers), code);
        match self.manager.register(hotkey) {
            Ok(()) => {
                self.held.push((id, hotkey));
                // Both systems hold a key of the typing block at a place.
                let placed = key.chord.key().and_then(scancode).is_some();
                Ok(if placed {
                    Answer::HeldAtPlace
                } else {
                    Answer::Held
                })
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
mod tests;
