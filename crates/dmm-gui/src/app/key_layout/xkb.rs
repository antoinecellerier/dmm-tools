//! What X11 and Wayland share of a keyboard as XKB describes it: the
//! number of a place's key, and the character a keysym stands for.

use std::ffi::CStr;

use eframe::egui::Key;

use crate::app::shortcuts::{PLACES, Printed};

/// The kernel's numbers of the typing block's keys, in the order of
/// [`PLACES`]: an X server and a Wayland compositor number a key 8 above
/// its kernel number ([`keycode`]).
const EVDEV: [u8; 47] = [
    41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, // ` 1 … 0 - =
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 43, // q … p [ ] \
    30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, // a … l ; '
    44, 45, 46, 47, 48, 49, 50, 51, 52, 53, // z … m , . /
];

/// The XKB keycode of the key at `position`, a place of the typing block.
pub(in crate::app) fn keycode(position: Key) -> Option<u8> {
    let at = PLACES.iter().position(|place| *place == position)?;
    Some(EVDEV[at] + 8)
}

/// The spacing accent a dead key's keysym is shown as, for the dead keys
/// stock layouts have on the typing block: `dead_grave` (0xfe50) and the
/// ones after it.
const DEAD_KEYS: [char; 13] = [
    '`', '´', '^', '~', '¯', '˘', '˙', '¨', '°', '˝', 'ˇ', '¸', '˛',
];
const DEAD_GRAVE: u32 = 0xfe50;

/// The character the key with `keysym` on it types, or the accent it puts
/// on the next one. `None` for a key that types nothing: no symbol, or a
/// function.
pub(super) fn keysym_char(keysym: u32) -> Option<char> {
    let dead = keysym
        .checked_sub(DEAD_GRAVE)
        .and_then(|at| DEAD_KEYS.get(usize::try_from(at).ok()?));
    if let Some(accent) = dead {
        return Some(*accent);
    }
    let typed = match xkbcommon_dl::xkbcommon_option() {
        Some(xkb) => to_utf32(xkb, keysym),
        // Without the library, the keysyms that are their character: Latin-1
        // and the ones made from a Unicode code point.
        None => match keysym {
            0x20..=0x7e | 0xa0..=0xff => keysym,
            0x0100_0100..=0x0110_ffff => keysym - 0x0100_0000,
            _ => 0,
        },
    };
    char::from_u32(typed).filter(|c| !c.is_control() && *c != ' ')
}

#[expect(
    unsafe_code,
    reason = "xkbcommon-dl gives the library's functions as they are"
)]
fn to_utf32(xkb: &xkbcommon_dl::XkbCommon, keysym: u32) -> u32 {
    // SAFETY: a function of a number, with no state and no pointer.
    unsafe { (xkb.xkb_keysym_to_utf32)(keysym) }
}

/// What the typing block's keys have on them in every layout of `keymap`,
/// a keyboard as a Wayland compositor hands it out: XKB's text. A layout
/// is a list of places and their keys, the plain level and Shift's, which
/// is the second on every type of key the typing block has.
///
/// `None` without the library, or for a text it does not take.
#[expect(
    unsafe_code,
    reason = "xkbcommon-dl gives the library's functions as they are"
)]
pub(super) fn layouts_of(keymap: &CStr) -> Option<Vec<Vec<(Key, Printed)>>> {
    use xkbcommon_dl::{xkb_context_flags, xkb_keymap_compile_flags, xkb_keymap_format};

    let xkb = xkbcommon_dl::xkbcommon_option()?;
    // SAFETY: the context and the keymap are the library's own objects,
    // checked for null, used on this thread alone and given back before
    // the return; `keymap` is a C string that outlives the call reading
    // it. A key's symbols are read at once, while the keymap they belong
    // to lives, and only where the library says there is exactly one.
    unsafe {
        // Nothing is included: a compositor's keymap is whole.
        let context = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_DEFAULT_INCLUDES);
        if context.is_null() {
            return None;
        }
        let map = (xkb.xkb_keymap_new_from_string)(
            context,
            keymap.as_ptr(),
            xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
            xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
        );
        (xkb.xkb_context_unref)(context);
        if map.is_null() {
            return None;
        }
        let typed = |keycode: u8, layout: u32, level: u32| {
            let mut symbols = std::ptr::null();
            let get = &xkb.xkb_keymap_key_get_syms_by_level;
            let count = get(map, u32::from(keycode), layout, level, &raw mut symbols);
            let one = count == 1 && !symbols.is_null();
            one.then(|| *symbols).and_then(keysym_char)
        };
        let layouts = (0..(xkb.xkb_keymap_num_layouts)(map))
            .map(|layout| {
                let key = |place: Key| {
                    let keycode = keycode(place)?;
                    Some(Printed {
                        plain: typed(keycode, layout, 0)?,
                        shifted: typed(keycode, layout, 1),
                    })
                };
                let places = PLACES.iter();
                places.filter_map(|p| Some((*p, key(*p)?))).collect()
            })
            .collect();
        (xkb.xkb_keymap_unref)(map);
        Some(layouts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_has_a_keycode_of_its_own() {
        let mut keycodes: Vec<_> = PLACES.iter().filter_map(|p| keycode(*p)).collect();
        assert_eq!(keycodes.len(), PLACES.len());
        keycodes.sort_unstable();
        keycodes.dedup();
        assert_eq!(keycodes.len(), PLACES.len());
        assert_eq!(keycode(Key::Q), Some(24));
        assert_eq!(keycode(Key::Backtick), Some(49));
        assert_eq!(keycode(Key::Slash), Some(61));
        assert_eq!(keycode(Key::Backslash), Some(51));
        assert_eq!(keycode(Key::F13), None);
    }

    #[test]
    fn a_keysym_is_the_character_it_types() {
        assert_eq!(keysym_char(0x61), Some('a'));
        assert_eq!(keysym_char(0xe9), Some('é'));
        assert_eq!(keysym_char(0x0100_20ac), Some('€'));
        // A dead key is its accent.
        assert_eq!(keysym_char(0xfe52), Some('^'));
        assert_eq!(keysym_char(0xfe57), Some('¨'));
        // Nothing typed: no symbol, Shift, F1, Escape.
        assert_eq!(keysym_char(0), None);
        assert_eq!(keysym_char(0xffe1), None);
        assert_eq!(keysym_char(0xffbe), None);
        assert_eq!(keysym_char(0xff1b), None);
        // With the library, the keysyms older than Unicode's too.
        if xkbcommon_dl::xkbcommon_option().is_some() {
            assert_eq!(keysym_char(0x6ca), Some('й'));
            assert_eq!(keysym_char(0x13bd), Some('œ'));
        }
    }

    /// A keyboard of two layouts, US and French, cut down to three keys.
    const KEYMAP: &CStr = c"xkb_keymap {
        xkb_keycodes { <AE01> = 10; <AD01> = 24; <AD11> = 34; <TLDE> = 49; };
        xkb_types {
            type \"ONE_LEVEL\" { modifiers = none; };
            type \"TWO_LEVEL\" { modifiers = Shift; map[Shift] = Level2; };
        };
        xkb_compatibility { };
        xkb_symbols {
            key <AE01> { type = \"TWO_LEVEL\", [ 1, exclam ], [ ampersand, 1 ] };
            key <AD01> { type = \"TWO_LEVEL\", [ q, Q ], [ a, A ] };
            key <AD11> { type = \"TWO_LEVEL\",
                [ bracketleft, braceleft ], [ dead_circumflex, dead_diaeresis ] };
            key <TLDE> { type[Group1] = \"TWO_LEVEL\", type[Group2] = \"ONE_LEVEL\",
                [ grave, asciitilde ], [ twosuperior ] };
        };
    };";

    #[test]
    fn a_keymap_text_is_read_layout_by_layout() {
        if xkbcommon_dl::xkbcommon_option().is_none() {
            return;
        }
        let layouts = layouts_of(KEYMAP).unwrap();
        let key = |plain, shifted| Printed { plain, shifted };
        let us = vec![
            (Key::Backtick, key('`', Some('~'))),
            (Key::Num1, key('1', Some('!'))),
            (Key::Q, key('q', Some('Q'))),
            (Key::OpenBracket, key('[', Some('{'))),
        ];
        let french = vec![
            (Key::Backtick, key('²', None)),
            (Key::Num1, key('&', Some('1'))),
            (Key::Q, key('a', Some('A'))),
            (Key::OpenBracket, key('^', Some('¨'))),
        ];
        assert_eq!(layouts, [us, french]);
        assert_eq!(layouts_of(c"not a keymap"), None);
    }
}
