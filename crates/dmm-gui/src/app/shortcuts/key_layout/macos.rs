//! The keyboard layout of a Mac: the keyboard input source in use, asked
//! what each key types through `UCKeyTranslate`.
//!
//! A Mac numbers a key by its place, the same on every layout (its virtual
//! key codes are those of a US keyboard), so a place is asked for by a
//! number of this file's table. The layout is a table of the system's, read
//! whole whenever another input source is in use and never kept: nothing
//! of the system's outlives a poll. An input source without such a table
//! (some input methods) leaves the layout unknown.
//!
//! Nothing here has run on a Mac: it is checked by the compiler alone
//! (`docs/verification-backlog.md`).

use eframe::egui::Key;

use super::Printed;
use crate::app::shortcuts::places::PLACES;

/// The virtual key codes of the typing block's keys (`kVK_ANSI_Grave` and
/// the rest), in the order of [`PLACES`].
const KEYCODES: [u16; 47] = [
    0x32, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1a, 0x1c, 0x19, 0x1d, 0x1b,
    0x18, // ` 1 … 0 - =
    0x0c, 0x0d, 0x0e, 0x0f, 0x11, 0x10, 0x20, 0x22, 0x1f, 0x23, 0x21, 0x1e,
    0x2a, // q … p [ ] \
    0x00, 0x01, 0x02, 0x03, 0x05, 0x04, 0x26, 0x28, 0x25, 0x29, 0x27, // a … l ; '
    0x06, 0x07, 0x08, 0x09, 0x0b, 0x2d, 0x2e, 0x2b, 0x2f, 0x2c, // z … m , . /
];

/// The virtual key code of the key at `position`, a place of the typing
/// block.
fn keycode(position: Key) -> Option<u16> {
    let at = PLACES.iter().position(|place| *place == position)?;
    Some(KEYCODES[at])
}

/// The character a key types, from the UTF-16 the system wrote for it: the
/// first one, where it wrote any that shows. A dead key's is its accent.
fn typed(units: &[u16]) -> Option<char> {
    let first = char::decode_utf16(units.iter().copied()).next()?.ok()?;
    Some(first).filter(|c| !c.is_control() && !c.is_whitespace())
}

/// What every place of the typing block has on it, where `translate` says
/// what the key with a virtual key code types, alone and with Shift held.
fn read(translate: &dyn Fn(u16, bool) -> Option<char>) -> Vec<(Key, Printed)> {
    let key = |place: Key| {
        let keycode = keycode(place)?;
        Some(Printed {
            plain: translate(keycode, false)?,
            shifted: translate(keycode, true),
        })
    };
    let places = PLACES.iter();
    places.filter_map(|p| Some((*p, key(*p)?))).collect()
}

#[cfg(target_os = "macos")]
pub(super) use system::MacLayout;

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_void;

    use core_foundation_sys::base::CFRelease;
    use core_foundation_sys::data::{CFDataGetBytePtr, CFDataGetLength, CFDataRef};
    use core_foundation_sys::string::CFStringRef;
    use eframe::egui::Key;

    use super::{read, typed};
    use crate::app::shortcuts::key_layout::{KeyLayout, Printed};

    /// `kUCKeyActionDisplay`: what the key shows, with no key going down.
    const DISPLAY: u16 = 3;
    /// `kUCKeyTranslateNoDeadKeysMask`: a dead key gives its accent at
    /// once, and nothing waits for the next key.
    const NO_DEAD_KEYS: u32 = 1;
    /// Shift in the modifier state `UCKeyTranslate` takes: `shiftKey`
    /// shifted down by eight.
    const SHIFT: u32 = 2;

    #[expect(
        unsafe_code,
        reason = "Carbon has no binding in the tree: winit declares the same for itself"
    )]
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
        fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
        fn TISGetInputSourceProperty(source: *mut c_void, key: CFStringRef) -> *mut c_void;
        fn LMGetKbdType() -> u8;
        fn UCKeyTranslate(
            layout: *const u8,
            keycode: u16,
            action: u16,
            modifiers: u32,
            keyboard_type: u32,
            options: u32,
            dead_key_state: *mut u32,
            max_length: std::ffi::c_ulong,
            length: *mut std::ffi::c_ulong,
            text: *mut u16,
        ) -> i32;
    }

    /// What the key with `keycode` types on `layout`, the bytes of a
    /// keyboard layout the caller keeps alive.
    #[expect(unsafe_code, reason = "Carbon's UCKeyTranslate")]
    fn translate(layout: *const u8, keycode: u16, shift: bool) -> Option<char> {
        let mut text = [0u16; 8];
        let mut length = 0;
        // A state of our own, and left alone by the option: the dead key
        // the user may have typed in a text field is the system's.
        let mut dead_keys = 0;
        let modifiers = if shift { SHIFT } else { 0 };
        // SAFETY: `layout` points at the layout data of an input source
        // the caller holds; the other pointers are to this frame's own
        // variables, the buffer with the length it is given.
        let status = unsafe {
            UCKeyTranslate(
                layout,
                keycode,
                DISPLAY,
                modifiers,
                u32::from(LMGetKbdType()),
                NO_DEAD_KEYS,
                &raw mut dead_keys,
                text.len() as std::ffi::c_ulong,
                &raw mut length,
                text.as_mut_ptr(),
            )
        };
        let length = usize::try_from(length).ok()?;
        typed(text.get(..length).filter(|_| status == 0)?)
    }

    /// The keyboard layout of the input source in use, read on the main
    /// thread, which the window's is.
    #[derive(Default)]
    pub(in crate::app::shortcuts::key_layout) struct MacLayout {
        /// Which layout the last poll saw, by where the system keeps its
        /// data and how long that is: `None` before the first, and for an
        /// input source without one.
        in_use: Option<(usize, isize)>,
        /// The keys of that layout.
        keys: Vec<(Key, Printed)>,
    }

    impl KeyLayout for MacLayout {
        #[expect(unsafe_code, reason = "Carbon's Text Input Sources")]
        fn poll(&mut self) -> bool {
            // SAFETY: the source is ours from the copy to the release
            // below, and the layout data is its own: read while it is
            // held, and not kept. Each pointer is checked before use.
            unsafe {
                let source = TISCopyCurrentKeyboardLayoutInputSource();
                if source.is_null() {
                    return false;
                }
                let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
                let data = data as CFDataRef;
                let layout = if data.is_null() {
                    std::ptr::null()
                } else {
                    CFDataGetBytePtr(data)
                };
                let now = (!layout.is_null()).then(|| (layout as usize, CFDataGetLength(data)));
                let switched = now != self.in_use;
                if switched {
                    self.in_use = now;
                    self.keys = match now {
                        Some(_) => read(&|keycode, shift| translate(layout, keycode, shift)),
                        None => Vec::new(),
                    };
                }
                CFRelease(source.cast_const());
                switched
            }
        }

        fn printed(&self, position: Key) -> Option<Printed> {
            let at = self.keys.iter().find(|(place, _)| *place == position);
            at.map(|(_, key)| *key)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_has_a_virtual_key_code_of_its_own() {
        let mut keycodes: Vec<_> = PLACES.iter().filter_map(|p| keycode(*p)).collect();
        assert_eq!(keycodes.len(), PLACES.len());
        keycodes.sort_unstable();
        keycodes.dedup();
        assert_eq!(keycodes.len(), PLACES.len());
        // `kVK_ANSI_A`, `Q`, `1`, `Grave`, `Slash`, `LeftBracket`.
        for (place, code) in [
            (Key::A, 0x00),
            (Key::Q, 0x0c),
            (Key::Num1, 0x12),
            (Key::Num5, 0x17),
            (Key::Num6, 0x16),
            (Key::Backtick, 0x32),
            (Key::Slash, 0x2c),
            (Key::OpenBracket, 0x21),
            (Key::Backslash, 0x2a),
        ] {
            assert_eq!(keycode(place), Some(code), "{place:?}");
        }
        assert_eq!(keycode(Key::F13), None);
    }

    #[test]
    fn a_key_is_the_first_character_the_system_wrote() {
        assert_eq!(typed(&[0x61]), Some('a'));
        assert_eq!(typed(&[0xe9, 0x21]), Some('é'));
        // A dead key's accent, as the system gives it without dead keys.
        assert_eq!(typed(&[0x5e]), Some('^'));
        assert_eq!(typed(&[0x2c6]), Some('ˆ'));
        // Outside the first plane: a pair of units.
        assert_eq!(typed(&[0xd83d, 0xde00]), Some('😀'));
        // Nothing, half a pair, or nothing that shows.
        assert_eq!(typed(&[]), None);
        assert_eq!(typed(&[0xd83d]), None);
        assert_eq!(typed(&[0x0d]), None);
        assert_eq!(typed(&[0x20]), None);
    }

    /// The table read through an AZERTY keyboard's answers: each place
    /// asked by its own code, alone and with Shift, and a key that types
    /// nothing left out.
    #[test]
    fn a_layout_is_read_place_by_place() {
        let french = |keycode: u16, shift: bool| match (keycode, shift) {
            (0x0c, false) => Some('a'),
            (0x0c, true) => Some('A'),
            (0x12, false) => Some('&'),
            (0x12, true) => Some('1'),
            (0x21, false) => Some('^'),
            (0x21, true) => Some('¨'),
            (0x32, false) => Some('@'),
            (0x1b, true) => Some('°'),
            _ => None,
        };
        let key = |plain, shifted| Printed { plain, shifted };
        assert_eq!(
            read(&french),
            [
                (Key::Backtick, key('@', None)),
                (Key::Num1, key('&', Some('1'))),
                (Key::Q, key('a', Some('A'))),
                (Key::OpenBracket, key('^', Some('¨'))),
            ]
        );
        assert_eq!(read(&|_, _| None), []);
    }
}
