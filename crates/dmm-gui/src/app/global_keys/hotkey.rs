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
//!   a Mac (`docs/verification-backlog.md`, "GUI global keys").
//! - Windows knows a hot key by its virtual key, which the layout in use
//!   gives each place, and the crate names a key by the virtual key a US
//!   keyboard gives it (`key_to_vk` in its `platform_impl/windows`, one
//!   fixed table). So the place is turned into its scancode
//!   ([`scancode`]), Windows is asked which virtual key the layout has
//!   there ([`Layout`]), and the crate is given the name its table turns
//!   into that virtual key ([`code_of_vk`]). The chord's name for a
//!   punctuation key may be that of another key, so Windows is asked what
//!   the key held types as well, alone and with Shift, for its label
//!   ([`printed`]); and
//!   what every key of the layout types, for the labels of the window's own
//!   keys ([`layout_labels`]). The layout asked about is the window's
//!   thread's, asked for again every time: a layout switch changes which
//!   key a place has.
//!   Hot keys register and act on a real machine (#7, a French keyboard);
//!   that the key held is the one pressed on a layout that is not US is
//!   untested there (`docs/verification-backlog.md`, "GUI global keys").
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
#[cfg(any(test, target_os = "windows"))]
use super::Labels;
use super::Printed;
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

/// The scancode (PC set 1, what Windows calls a key's place by) of the
/// place `key` has on a US keyboard, for the keys of the typing block: the
/// ones a layout decides the meaning of. `None` for every other key, which
/// is the same key on any layout.
fn scancode(key: Key) -> Option<u32> {
    Some(match key {
        Key::Backtick => 0x29,
        Key::Num1 => 0x02,
        Key::Num2 => 0x03,
        Key::Num3 => 0x04,
        Key::Num4 => 0x05,
        Key::Num5 => 0x06,
        Key::Num6 => 0x07,
        Key::Num7 => 0x08,
        Key::Num8 => 0x09,
        Key::Num9 => 0x0A,
        Key::Num0 => 0x0B,
        Key::Minus => 0x0C,
        Key::Equals => 0x0D,
        Key::Q => 0x10,
        Key::W => 0x11,
        Key::E => 0x12,
        Key::R => 0x13,
        Key::T => 0x14,
        Key::Y => 0x15,
        Key::U => 0x16,
        Key::I => 0x17,
        Key::O => 0x18,
        Key::P => 0x19,
        Key::OpenBracket => 0x1A,
        Key::CloseBracket => 0x1B,
        Key::A => 0x1E,
        Key::S => 0x1F,
        Key::D => 0x20,
        Key::F => 0x21,
        Key::G => 0x22,
        Key::H => 0x23,
        Key::J => 0x24,
        Key::K => 0x25,
        Key::L => 0x26,
        Key::Semicolon => 0x27,
        Key::Quote => 0x28,
        Key::Backslash => 0x2B,
        Key::Z => 0x2C,
        Key::X => 0x2D,
        Key::C => 0x2E,
        Key::V => 0x2F,
        Key::B => 0x30,
        Key::N => 0x31,
        Key::M => 0x32,
        Key::Comma => 0x33,
        Key::Period => 0x34,
        Key::Slash => 0x35,
        _ => return None,
    })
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
    Typed { vk: u32, shift: bool },
}

/// Set in what a dead key types ([`Lookup::Typed`]): an accent that waits
/// for its letter.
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

/// What the keyboard has on the key Windows holds for `chord`
/// ([`shown_on`]): its label shows that in the name's place, since egui
/// called the key after its place on a US keyboard where it has no name
/// for what the key types (AZERTY's `)` key is `Minus`, its `&` key `1`,
/// and its `:` key pressed with Ctrl and Alt is `Period`).
///
/// `None` wherever Windows has nothing to show: the chord's own name stays.
fn printed(chord: Chord, position: Option<Key>, layout: Layout<'_>) -> Option<Printed> {
    let layout = layout?;
    shown_on(vk_at(chord.key()?, position, layout)?, layout)
}

/// What `layout` has on every key of the typing block ([`shown_on`]),
/// for the labels of the keys the window reads itself.
#[cfg(any(test, target_os = "windows"))]
fn labels(layout: &dyn Fn(Lookup) -> u32) -> Labels {
    Labels::read(|place| shown_on(layout(Lookup::KeyAt(scancode(place)?)), layout))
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

/// What the keyboard layout in use prints on its keys, if it is another
/// layout than `seen`, which then becomes it: asked every frame, answered
/// when the user switches layouts, and the first time.
#[cfg(target_os = "windows")]
pub(super) fn layout_labels(seen: &mut Option<usize>) -> Option<Labels> {
    let now = layout_in_use();
    if *seen == Some(now) {
        return None;
    }
    *seen = Some(now);
    Some(labels(&|what| ask_layout(what, now)))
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
        let printed = printed(key.chord, key.position, layout);
        let hotkey = HotKey::new(Some(modifiers), code);
        match self.manager.register(hotkey) {
            Ok(()) => {
                self.held.push((id, hotkey));
                Ok(printed.map_or(Answer::Held, Answer::HeldPrinting))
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
    /// US keyboard has `Q`. Without a layout to ask, the chord's key is the
    /// one asked for.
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

    /// The Windows key is asked for as the crate's Meta, which it holds as
    /// `MOD_WIN` on Windows; on a Mac the same entry is the command key's.
    #[test]
    fn the_windows_key_is_the_crates_meta() {
        let win_shift = Held::MAC_CMD | Held::SHIFT;
        assert_eq!(
            asked(win_shift, Key::I, false),
            Some((Modifiers::META | Modifiers::SHIFT, Code::KeyI))
        );
        assert_eq!(
            asked(Held::MAC_CMD | Held::COMMAND, Key::F13, false),
            Some((Modifiers::META | Modifiers::CONTROL, Code::F13))
        );
        assert_eq!(
            asked(win_shift, Key::I, true),
            Some((Modifiers::META | Modifiers::SHIFT, Code::KeyI))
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

    // --- Windows: the virtual key the layout has at a place ---

    /// Every place of the typing block and the virtual key a US keyboard
    /// has there.
    const US: [(Key, u32, u8); 47] = [
        (Key::Backtick, 0x29, vk::OEM_3),
        (Key::Num1, 0x02, b'1'),
        (Key::Num2, 0x03, b'2'),
        (Key::Num3, 0x04, b'3'),
        (Key::Num4, 0x05, b'4'),
        (Key::Num5, 0x06, b'5'),
        (Key::Num6, 0x07, b'6'),
        (Key::Num7, 0x08, b'7'),
        (Key::Num8, 0x09, b'8'),
        (Key::Num9, 0x0A, b'9'),
        (Key::Num0, 0x0B, b'0'),
        (Key::Minus, 0x0C, vk::OEM_MINUS),
        (Key::Equals, 0x0D, vk::OEM_PLUS),
        (Key::Q, 0x10, b'Q'),
        (Key::W, 0x11, b'W'),
        (Key::E, 0x12, b'E'),
        (Key::R, 0x13, b'R'),
        (Key::T, 0x14, b'T'),
        (Key::Y, 0x15, b'Y'),
        (Key::U, 0x16, b'U'),
        (Key::I, 0x17, b'I'),
        (Key::O, 0x18, b'O'),
        (Key::P, 0x19, b'P'),
        (Key::OpenBracket, 0x1A, vk::OEM_4),
        (Key::CloseBracket, 0x1B, vk::OEM_6),
        (Key::A, 0x1E, b'A'),
        (Key::S, 0x1F, b'S'),
        (Key::D, 0x20, b'D'),
        (Key::F, 0x21, b'F'),
        (Key::G, 0x22, b'G'),
        (Key::H, 0x23, b'H'),
        (Key::J, 0x24, b'J'),
        (Key::K, 0x25, b'K'),
        (Key::L, 0x26, b'L'),
        (Key::Semicolon, 0x27, vk::OEM_1),
        (Key::Quote, 0x28, vk::OEM_7),
        (Key::Backslash, 0x2B, vk::OEM_5),
        (Key::Z, 0x2C, b'Z'),
        (Key::X, 0x2D, b'X'),
        (Key::C, 0x2E, b'C'),
        (Key::V, 0x2F, b'V'),
        (Key::B, 0x30, b'B'),
        (Key::N, 0x31, b'N'),
        (Key::M, 0x32, b'M'),
        (Key::Comma, 0x33, vk::OEM_COMMA),
        (Key::Period, 0x34, vk::OEM_PERIOD),
        (Key::Slash, 0x35, vk::OEM_2),
    ];

    /// `VK_OEM_8`, which the crate has no name for.
    const OEM_8: u8 = 0xDF;

    /// What each punctuation key of a US keyboard types, alone and with
    /// Shift.
    const US_TYPED: [(u8, char, char); 11] = [
        (vk::OEM_1, ';', ':'),
        (vk::OEM_PLUS, '=', '+'),
        (vk::OEM_COMMA, ',', '<'),
        (vk::OEM_MINUS, '-', '_'),
        (vk::OEM_PERIOD, '.', '>'),
        (vk::OEM_2, '/', '?'),
        (vk::OEM_3, '`', '~'),
        (vk::OEM_4, '[', '{'),
        (vk::OEM_5, '\\', '|'),
        (vk::OEM_6, ']', '}'),
        (vk::OEM_7, '\'', '"'),
    ];

    /// What the digits' keys of a US keyboard type with Shift, from `0`.
    const US_SHIFTED_DIGITS: [char; 10] = [')', '!', '@', '#', '$', '%', '^', '&', '*', '('];
    /// What the digits' keys of a French keyboard type alone, from `0`.
    const FR_DIGITS: [char; 10] = ['à', '&', 'é', '"', '\'', '(', '-', 'è', '_', 'ç'];

    /// A US keyboard, as Windows answers for one.
    fn us(what: Lookup) -> u32 {
        let (vk, shift) = match what {
            Lookup::KeyAt(scancode) => {
                let at = US.iter().find(|(_, place, _)| *place == scancode);
                return at.map_or(0, |(_, _, vk)| u32::from(*vk));
            }
            Lookup::Typed { vk, shift } => (u8::try_from(vk).unwrap_or(0), shift),
        };
        let typed = match vk {
            b'0'..=b'9' if shift => US_SHIFTED_DIGITS[usize::from(vk - b'0')],
            b'0'..=b'9' => char::from(vk),
            b'A'..=b'Z' if shift => char::from(vk),
            b'A'..=b'Z' => char::from(vk).to_ascii_lowercase(),
            _ => match US_TYPED.iter().find(|(key, ..)| *key == vk) {
                Some((_, _, shifted)) if shift => *shifted,
                Some((_, plain, _)) => *plain,
                None => return 0,
            },
        };
        u32::from(typed)
    }

    /// A French (AZERTY) keyboard: the US one with its letters, and all of
    /// its punctuation but `=`, somewhere else, and the digits under Shift.
    /// Its `^` is a dead key.
    fn azerty(what: Lookup) -> u32 {
        let vk = |vk: u8| u32::from(vk);
        let (key, shift) = match what {
            Lookup::KeyAt(0x10) => return vk(b'A'),
            Lookup::KeyAt(0x11) => return vk(b'Z'),
            Lookup::KeyAt(0x1E) => return vk(b'Q'),
            Lookup::KeyAt(0x2C) => return vk(b'W'),
            Lookup::KeyAt(0x27) => return vk(b'M'),
            // `²`, `)`, `^`, `$`, `ù`, `*`.
            Lookup::KeyAt(0x29) => return vk(vk::OEM_7),
            Lookup::KeyAt(0x0C) => return vk(vk::OEM_4),
            Lookup::KeyAt(0x1A) => return vk(vk::OEM_6),
            Lookup::KeyAt(0x1B) => return vk(vk::OEM_1),
            Lookup::KeyAt(0x28) => return vk(vk::OEM_3),
            Lookup::KeyAt(0x2B) => return vk(vk::OEM_5),
            // `,`, `;`, `:`, `!`.
            Lookup::KeyAt(0x32) => return vk(vk::OEM_COMMA),
            Lookup::KeyAt(0x33) => return vk(vk::OEM_PERIOD),
            Lookup::KeyAt(0x34) => return vk(vk::OEM_2),
            Lookup::KeyAt(0x35) => return vk(OEM_8),
            Lookup::KeyAt(_) => return us(what),
            Lookup::Typed { vk, shift } => (u8::try_from(vk).unwrap_or(0), shift),
        };
        let (plain, shifted) = match key {
            b'0'..=b'9' => (FR_DIGITS[usize::from(key - b'0')], char::from(key)),
            // `²` types nothing with Shift.
            vk::OEM_7 if shift => return 0,
            vk::OEM_7 => ('²', '²'),
            vk::OEM_4 => (')', '°'),
            vk::OEM_6 => return u32::from(if shift { '¨' } else { '^' }) | DEAD,
            vk::OEM_1 => ('$', '£'),
            vk::OEM_3 => ('ù', '%'),
            vk::OEM_5 => ('*', 'µ'),
            vk::OEM_COMMA => (',', '?'),
            vk::OEM_PERIOD => (';', '.'),
            vk::OEM_2 => (':', '/'),
            OEM_8 => ('!', '§'),
            _ => return us(what),
        };
        u32::from(if shift { shifted } else { plain })
    }

    /// What Windows is asked to hold for `key` pressed at `position`.
    fn held(layout: fn(Lookup) -> u32, key: Key, position: Option<Key>) -> Option<Code> {
        let chord = Chord::new(Held::NONE, key);
        hotkey_of(chord, position, false, Some(&layout)).map(|(_, code)| code)
    }

    /// On a US layout every key is asked for as it is without a layout: the
    /// places, and the crate's table read backwards, agree with [`code`].
    #[test]
    fn a_us_layout_gives_every_key_its_own_name() {
        for (key, place, vk) in US {
            let name = code(key, false);
            assert!(name.is_some(), "{key:?}");
            assert_eq!(scancode(key), Some(place), "{key:?}");
            assert_eq!(code_of_vk(u32::from(vk)), name, "{key:?}");
            assert_eq!(held(us, key, None), name, "{key:?}");
        }
        // No two keys share a place.
        let mut places: Vec<_> = US.iter().map(|(_, place, _)| *place).collect();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), US.len());
        // A key outside the typing block has no place to ask about.
        let never = |_: Lookup| panic!("asked about a key every layout has alike");
        for key in [Key::F13, Key::Space, Key::ArrowLeft, Key::Enter, Key::Plus] {
            assert_eq!(scancode(key), None);
            assert_eq!(
                printed(Chord::new(Held::NONE, key), None, Some(&never)),
                None
            );
            assert_eq!(
                hotkey_of(Chord::new(Held::NONE, key), None, false, Some(&never)),
                hotkey_of(Chord::new(Held::NONE, key), None, false, None),
            );
        }
    }

    /// The key held is the one that was pressed, whatever egui called it:
    /// after the character where it has a name for it, after the US place
    /// where it has none.
    #[test]
    fn windows_is_asked_for_the_key_at_the_place_it_was_pressed() {
        // AZERTY's `)` key has no name, so it arrives as the `-` of its US
        // place; its own `-`, on the `6`, arrives as `-` as well.
        assert_eq!(held(azerty, Key::Minus, None), Some(Code::BracketLeft));
        assert_eq!(
            held(azerty, Key::Minus, Some(Key::Num6)),
            Some(Code::Digit6)
        );
        // Letters: `A` where a US keyboard has `Q`, `M` where it has `;`.
        assert_eq!(held(azerty, Key::A, Some(Key::Q)), Some(Code::KeyA));
        assert_eq!(held(azerty, Key::M, Some(Key::Semicolon)), Some(Code::KeyM));
        assert_eq!(held(azerty, Key::Q, Some(Key::A)), Some(Code::KeyQ));
        // Punctuation egui names by character: `,` at `M`, `;` at `,`.
        assert_eq!(held(azerty, Key::Comma, Some(Key::M)), Some(Code::Comma));
        assert_eq!(
            held(azerty, Key::Semicolon, Some(Key::Comma)),
            Some(Code::Period)
        );
        // And by place: `ù`, `²`, `^`, `$`, `*`.
        assert_eq!(held(azerty, Key::Quote, None), Some(Code::Backquote));
        assert_eq!(held(azerty, Key::Backtick, None), Some(Code::Quote));
        assert_eq!(
            held(azerty, Key::OpenBracket, None),
            Some(Code::BracketRight)
        );
        assert_eq!(held(azerty, Key::CloseBracket, None), Some(Code::Semicolon));
        assert_eq!(held(azerty, Key::Backslash, None), Some(Code::Backslash));
        // The same presses on a US keyboard are the keys they name.
        assert_eq!(held(us, Key::Minus, None), Some(Code::Minus));
        assert_eq!(held(us, Key::A, None), Some(Code::KeyA));
    }

    /// With Ctrl+Alt held (AltGr, to Windows) a key types nothing, so the
    /// `:` key of AZERTY arrives as the `.` of its US place, where AZERTY
    /// has `VK_OEM_2`. Reported on a French keyboard (#7).
    #[test]
    fn a_key_pressed_with_ctrl_and_alt_is_held_where_it_was_pressed() {
        let chord = Chord::new(Held::CTRL | Held::ALT, Key::Period).normalised(false);
        let ctrl_alt = Modifiers::CONTROL | Modifiers::ALT;
        for position in [None, Some(Key::Period)] {
            assert_eq!(
                hotkey_of(chord, position, false, Some(&azerty)),
                Some((ctrl_alt, Code::Slash))
            );
            let on = |layout| printed(chord, position, Some(layout)).map(|key| key.plain);
            assert_eq!(on(&azerty), Some(':'));
            assert_eq!(on(&us), Some('.'));
            assert_eq!(
                hotkey_of(chord, position, false, Some(&us)),
                Some((ctrl_alt, Code::Period))
            );
        }
    }

    /// Refused as a key the keyboard has not: a place the layout has no key
    /// at, or a key the crate cannot name there (AZERTY's `!`, `VK_OEM_8`,
    /// which arrives as `/` with Ctrl+Alt held).
    #[test]
    fn a_key_the_crate_cannot_name_on_the_layout_is_refused() {
        assert_eq!(held(azerty, Key::Slash, None), None);
        assert_eq!(held(azerty, Key::A, Some(Key::Slash)), None);
        assert_eq!(held(|_| 0, Key::A, None), None);
        // A numeric keypad's key, a function key, more than a byte.
        for vk in [u32::from(OEM_8), 0x6D, 0x70, 0x00, 0xFF, 0x141] {
            assert_eq!(code_of_vk(vk), None, "{vk:#x}");
        }
        // A key that folds Shift into itself stays refused at any place:
        // AZERTY types `:` and `!` without Shift.
        assert_eq!(held(azerty, Key::Colon, Some(Key::Period)), None);
        assert_eq!(held(azerty, Key::Exclamationmark, Some(Key::Slash)), None);
    }

    /// A place outside the typing block says nothing of a key inside it,
    /// nor one inside of a key outside: the chord's own key is asked for.
    #[test]
    fn a_place_that_fits_no_key_is_not_used() {
        assert_eq!(held(azerty, Key::W, Some(Key::F21)), Some(Code::KeyZ));
        assert_eq!(held(azerty, Key::F13, Some(Key::Q)), Some(Code::F13));
    }

    /// What the keyboard has on the key held for `key` pressed at
    /// `position`: what it types alone, and with Shift.
    fn shown(
        layout: fn(Lookup) -> u32,
        key: Key,
        position: Option<Key>,
    ) -> Option<(char, Option<char>)> {
        let printed = printed(Chord::new(Held::NONE, key), position, Some(&layout));
        printed.map(|key| (key.plain, key.shifted))
    }

    /// A US keyboard has on every key what the chord calls it.
    #[test]
    fn a_us_keyboard_has_every_key_under_its_own_name() {
        for (key, ..) in US {
            let (plain, shifted) = shown(us, key, None).unwrap();
            let own = Key::from_name(plain.encode_utf8(&mut [0; 4]));
            assert_eq!(own, Some(key), "{key:?}");
            assert_eq!(shown(us, key, Some(key)), Some((plain, shifted)));
            assert!(shifted.is_some_and(|shifted| shifted != plain), "{key:?}");
        }
        assert_eq!(shown(us, Key::Num1, None), Some(('1', Some('!'))));
        assert_eq!(shown(us, Key::A, None), Some(('a', Some('A'))));
        // No layout to ask, as on a Mac, and no key to ask about.
        let minus = Chord::new(Held::NONE, Key::Minus);
        assert_eq!(printed(minus, None, None), None);
        assert_eq!(shown(us, Key::F13, None), None);
    }

    /// AZERTY's keys are what they type there, not what the name of their
    /// US place says: the digits' keys too, whose digits take Shift.
    #[test]
    fn a_key_named_after_its_us_place_has_what_it_types() {
        assert_eq!(shown(azerty, Key::Minus, None), Some((')', Some('°'))));
        assert_eq!(
            shown(azerty, Key::CloseBracket, None),
            Some(('$', Some('£')))
        );
        assert_eq!(shown(azerty, Key::Backslash, None), Some(('*', Some('µ'))));
        assert_eq!(shown(azerty, Key::Backtick, None), Some(('²', None)));
        // A dead key's accents.
        assert_eq!(
            shown(azerty, Key::OpenBracket, None),
            Some(('^', Some('¨')))
        );
        assert_eq!(shown(azerty, Key::Quote, None), Some(('ù', Some('%'))));
        assert_eq!(shown(azerty, Key::Num1, None), Some(('&', Some('1'))));
        assert_eq!(shown(azerty, Key::Num2, None), Some(('é', Some('2'))));
        assert_eq!(shown(azerty, Key::Num0, None), Some(('à', Some('0'))));
        assert_eq!(shown(azerty, Key::A, Some(Key::Q)), Some(('a', Some('A'))));
        assert_eq!(
            shown(azerty, Key::Minus, Some(Key::Num6)),
            Some(('-', Some('6')))
        );
        assert_eq!(shown(azerty, Key::Equals, None), Some(('=', Some('+'))));
        // A letter written by hand without its place, or kept from another
        // layout: the key held is the one a US keyboard has there.
        assert_eq!(held(azerty, Key::A, None), Some(Code::KeyQ));
        assert_eq!(shown(azerty, Key::A, None), Some(('q', Some('Q'))));
    }

    /// Nothing to show where Windows names no character: the chord's own
    /// name stays.
    #[test]
    fn a_key_that_types_nothing_keeps_its_name() {
        for typed in [0, 0x1B, u32::from(' '), 0xD800] {
            let layout = move |what: Lookup| match what {
                Lookup::KeyAt(_) => u32::from(vk::OEM_4),
                Lookup::Typed { .. } => typed,
            };
            let minus = Chord::new(Held::NONE, Key::Minus);
            assert_eq!(printed(minus, None, Some(&layout)), None, "{typed:#x}");
        }
    }

    /// The labels of the window's own keys: what each key of the layout
    /// has, by its place.
    #[test]
    fn a_layout_is_read_for_the_labels_of_every_place() {
        let french = labels(&azerty);
        assert!(!french.is_foreign());
        for (place, plain, shifted) in [
            (Key::Q, 'a', 'A'),
            (Key::A, 'q', 'Q'),
            (Key::Semicolon, 'm', 'M'),
            (Key::M, ',', '?'),
            (Key::Period, ':', '/'),
            (Key::Slash, '!', '§'),
            (Key::Minus, ')', '°'),
            (Key::OpenBracket, '^', '¨'),
            (Key::Quote, 'ù', '%'),
            (Key::Equals, '=', '+'),
            (Key::Num1, '&', '1'),
            (Key::Num0, 'à', '0'),
        ] {
            let shifted = Some(shifted);
            assert_eq!(
                french.at(place),
                Some(Printed { plain, shifted }),
                "{place:?}"
            );
        }
        let american = labels(&us);
        for (key, ..) in US {
            let plain = american.at(key).unwrap().plain;
            let own = Key::from_name(plain.encode_utf8(&mut [0; 4]));
            assert_eq!(own, Some(key), "{key:?}");
        }
    }

    /// A Russian keyboard has the virtual keys of a US one, and types
    /// Cyrillic with them: none of it reaches a label.
    #[test]
    fn a_layout_of_another_script_gives_no_labels() {
        let russian = |what: Lookup| match what {
            Lookup::Typed { vk, .. } if vk == u32::from(b'Q') => u32::from('й'),
            Lookup::Typed { vk, .. } if vk == u32::from(vk::OEM_2) => u32::from('.'),
            _ => us(what),
        };
        let labels = labels(&russian);
        assert!(labels.is_foreign());
        assert_eq!(labels.at(Key::Q), None);
        assert_eq!(labels.at(Key::Slash), None);
    }

    /// A German keyboard has `VK_OEM_102` beside its left Shift, a place
    /// egui has no key for; the crate can name it.
    #[test]
    fn the_key_beside_left_shift_has_a_name() {
        assert_eq!(
            code_of_vk(u32::from(vk::OEM_102)),
            Some(Code::IntlBackslash)
        );
    }

    /// A Mac's hot keys are places: no layout is asked.
    #[test]
    fn a_mac_is_never_asked_which_key_a_place_has() {
        let never = |_: Lookup| panic!("asked on a Mac");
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
