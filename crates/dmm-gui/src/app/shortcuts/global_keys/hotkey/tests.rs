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
        assert_eq!(printed_at(key, &never), None);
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
        assert_eq!(
            hotkey_of(chord, position, false, Some(&us)),
            Some((ctrl_alt, Code::Period))
        );
    }
    // And its label reads off the place: `:` there, `.` on a US one.
    assert_eq!(shown(azerty, Key::Period), Some((':', Some('/'))));
    assert_eq!(shown(us, Key::Period), Some(('.', Some('>'))));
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

/// What `layout` has on the key at `position`: what it types alone,
/// and with Shift.
fn shown(layout: fn(Lookup) -> u32, position: Key) -> Option<(char, Option<char>)> {
    printed_at(position, &layout).map(|key| (key.plain, key.shifted))
}

/// A US keyboard has on every key what egui calls its place.
#[test]
fn a_us_keyboard_has_every_key_under_its_own_name() {
    for (key, ..) in US {
        let (plain, shifted) = shown(us, key).unwrap();
        let own = Key::from_name(plain.encode_utf8(&mut [0; 4]));
        assert_eq!(own, Some(key), "{key:?}");
        assert!(shifted.is_some_and(|shifted| shifted != plain), "{key:?}");
    }
    assert_eq!(shown(us, Key::Num1), Some(('1', Some('!'))));
    assert_eq!(shown(us, Key::A), Some(('a', Some('A'))));
    // No place of the typing block: nothing to ask about.
    assert_eq!(shown(us, Key::F13), None);
}

/// AZERTY's keys are what they type there, not what the name of their
/// US place says: the digits' keys too, whose digits take Shift.
#[test]
fn a_place_has_what_the_layout_types_there() {
    for (place, plain, shifted) in [
        (Key::Q, 'a', 'A'),
        (Key::A, 'q', 'Q'),
        (Key::Semicolon, 'm', 'M'),
        (Key::M, ',', '?'),
        (Key::Period, ':', '/'),
        (Key::Slash, '!', '§'),
        (Key::Minus, ')', '°'),
        (Key::CloseBracket, '$', '£'),
        (Key::Backslash, '*', 'µ'),
        // A dead key's accents.
        (Key::OpenBracket, '^', '¨'),
        (Key::Quote, 'ù', '%'),
        (Key::Equals, '=', '+'),
        (Key::Num1, '&', '1'),
        (Key::Num2, 'é', '2'),
        (Key::Num6, '-', '6'),
        (Key::Num0, 'à', '0'),
    ] {
        let typed = Some((plain, Some(shifted)));
        assert_eq!(shown(azerty, place), typed, "{place:?}");
    }
    assert_eq!(shown(azerty, Key::Backtick), Some(('²', None)));
}

/// Nothing to show where Windows names no character.
#[test]
fn a_key_that_types_nothing_has_nothing_on_it() {
    for typed in [0, 0x1B, u32::from(' '), 0xD800] {
        let layout = move |what: Lookup| match what {
            Lookup::KeyAt(_) => u32::from(vk::OEM_4),
            Lookup::Typed { .. } => typed,
        };
        assert_eq!(printed_at(Key::Minus, &layout), None, "{typed:#x}");
    }
}

/// A Russian keyboard has the virtual keys of a US one, and types
/// Cyrillic with them, which is what the labels are then told.
#[test]
fn a_layout_of_another_script_is_read_as_it_types() {
    let russian = |what: Lookup| match what {
        Lookup::Typed { vk, .. } if vk == u32::from(b'Q') => u32::from('й'),
        _ => us(what),
    };
    assert_eq!(printed_at(Key::Q, &russian).map(|key| key.plain), Some('й'));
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
