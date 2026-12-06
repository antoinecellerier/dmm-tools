//! What X11 and Wayland share of a keyboard as XKB describes it: the
//! number of a place's key, and the character a keysym stands for.

use eframe::egui::Key;

use crate::app::shortcuts::PLACES;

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
}
