//! What the keyboard layout in use prints on its keys, for a key's label:
//! the user is shown the key as their keyboard has it.
//!
//! A key is known here by its place: the key a US keyboard has there, which
//! is how egui names where a press was made (`Event::Key::physical_key`).
//! Only the typing block has places, since a layout decides the meaning of
//! no other key.

use eframe::egui::Key;

/// The places of the typing block, row by row as a US keyboard has them.
pub(in crate::app) const PLACES: [Key; 47] = [
    Key::Backtick,
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
    Key::Num0,
    Key::Minus,
    Key::Equals,
    Key::Q,
    Key::W,
    Key::E,
    Key::R,
    Key::T,
    Key::Y,
    Key::U,
    Key::I,
    Key::O,
    Key::P,
    Key::OpenBracket,
    Key::CloseBracket,
    Key::Backslash,
    Key::A,
    Key::S,
    Key::D,
    Key::F,
    Key::G,
    Key::H,
    Key::J,
    Key::K,
    Key::L,
    Key::Semicolon,
    Key::Quote,
    Key::Z,
    Key::X,
    Key::C,
    Key::V,
    Key::B,
    Key::N,
    Key::M,
    Key::Comma,
    Key::Period,
    Key::Slash,
];

/// The scancodes (PC set 1) of the typing block's keys, in the order of
/// [`PLACES`]: Windows names a key's place by it, and Linux numbers the key
/// the same, which an X server and a Wayland compositor give 8 above.
#[cfg(any(test, target_os = "linux", target_os = "windows", target_os = "macos"))]
const SCANCODES: [u8; 47] = [
    0x29, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C,
    0x0D, // ` 1 … 0 - =
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B,
    0x2B, // q … p [ ] \
    0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, // a … l ; '
    0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, // z … m , . /
];

/// The scancode of the key at `place`, a place of the typing block
/// ([`SCANCODES`]); `None` for every other key, which is the same key on
/// any layout.
#[cfg(any(test, target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(in crate::app) fn scancode(place: Key) -> Option<u8> {
    let at = PLACES.iter().position(|p| *p == place)?;
    Some(SCANCODES[at])
}

/// Whether `key` names a place of the typing block.
pub(in crate::app) fn is_place(key: Key) -> bool {
    PLACES.contains(&key)
}

/// Whether `key` is a place whose key types a letter on a US keyboard.
fn is_letter_place(key: Key) -> bool {
    (Key::A..=Key::Z).contains(&key)
}

/// Whether `c` is a letter of another script than the Latin one: Cyrillic,
/// Greek, Hebrew and the rest. An accented Latin letter (`é`, `ö`, `å`) is
/// Latin.
fn is_foreign_letter(c: char) -> bool {
    let latin = c <= '\u{024F}' || ('\u{1E00}'..='\u{1EFF}').contains(&c);
    c.is_alphabetic() && !latin
}

/// What a keyboard layout has on one key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct Printed {
    /// What the key types with nothing held; a dead key's accent.
    pub(in crate::app) plain: char,
    /// What it types with Shift held, where that is known and anything.
    pub(in crate::app) shifted: Option<char>,
}

/// `c` as a capital, where it has one of a single character.
fn capital(c: char) -> char {
    let mut capital = c.to_uppercase();
    match (capital.next(), capital.next()) {
        (Some(capital), None) => capital,
        _ => c,
    }
}

impl Printed {
    /// A key of which only what it types with nothing held is known.
    #[cfg(test)]
    pub(in crate::app) const fn plain(plain: char) -> Self {
        Self {
            plain,
            shifted: None,
        }
    }

    /// The character a label shows for this key pressed with Shift held
    /// (`shift`) or without, and whether the character says Shift already,
    /// so that the label leaves the modifier out. The one place that rule
    /// is.
    ///
    /// - A letter's key is its capital, as keys are written, and Shift
    ///   stays a modifier: `Shift+A`.
    /// - Where Shift makes the key type another character, one that has no
    ///   letter case, the label shows that character and no Shift:
    ///   AZERTY's `&` key with Shift is `1`, a US keyboard's `1` with Ctrl
    ///   and Shift is `Ctrl+!`. It is how `?` and `+` are named already
    ///   (`folds_shift` in `chord.rs`).
    /// - Any other key is what it types with nothing held, in the case the
    ///   keyboard prints it: AZERTY's `é` and `ù`, whose Shift types `2`
    ///   and `%`.
    ///
    /// The third level is not folded: AZERTY's `à` pressed with Ctrl and
    /// Alt, which types `@`, stays `Ctrl+Alt+à`. Ctrl+Alt is a chord of its
    /// own on most systems, and the character is not on every keycap.
    pub(in crate::app) fn label(self, shift: bool) -> (char, bool) {
        let cased = |c: char| c.is_lowercase() || c.is_uppercase();
        let letter = self.plain.is_lowercase() && self.shifted.is_none_or(char::is_uppercase);
        match self.shifted {
            _ if letter => (self.shifted.unwrap_or(capital(self.plain)), false),
            Some(shifted) if shift && shifted != self.plain && !cased(shifted) => (shifted, true),
            _ => (self.plain, false),
        }
    }
}

/// What a keyboard layout prints on the keys of the typing block.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(in crate::app) struct Labels {
    printed: Vec<(Key, Printed)>,
    /// Whether the layout writes another script than the Latin one.
    foreign: bool,
}

impl Labels {
    /// The labels of the layout that `printed` answers for, place by place.
    /// `None` is a key that types nothing, or a layout nothing is known of.
    ///
    /// A layout whose letters are of another script (Russian, Greek) has no
    /// labels: its keys keep their Latin names, which such a keyboard has
    /// printed on them too, and which is how a shortcut is written there
    /// ([`Labels::is_foreign`]).
    pub(in crate::app) fn read(printed: impl Fn(Key) -> Option<Printed>) -> Self {
        let printed: Vec<_> = PLACES
            .iter()
            .filter_map(|place| Some((*place, printed(*place)?)))
            .collect();
        let foreign = printed
            .iter()
            .any(|(place, key)| is_letter_place(*place) && is_foreign_letter(key.plain));
        Self {
            printed: if foreign { Vec::new() } else { printed },
            foreign,
        }
    }

    /// What the layout has on the key at `position`, if that is known.
    pub(in crate::app) fn at(&self, position: Key) -> Option<Printed> {
        let at = self.printed.iter().find(|(place, _)| *place == position);
        at.map(|(_, printed)| *printed)
    }

    /// The place of the key that answers to a chord of `key`, with Shift
    /// held (`shift`) or not, where the chord has no place of its own: a
    /// default, or a key written by hand, which is whichever key types it.
    ///
    /// egui names a press after the character it types where it has a name
    /// for that, and after the place of the key where it has none
    /// (`egui-winit`: the logical key, else the physical one). So the key
    /// that answers is one that types `key`'s character, and else the key
    /// at `key`'s own place if what it types has no name: AZERTY's `^` key
    /// answers to `[`, its `&` key to `1`, and its `-`, on the `6`, to `-`.
    ///
    /// `None` where no key answers at that level, or the layout does not
    /// say: the chord keeps its name. AZERTY types `/` with Shift alone,
    /// which is how `/` is written anyway, and QWERTZ has no key for `]`.
    /// What a key types with Ctrl and Alt held, the third level, is not
    /// known here: such a chord is read as its key alone.
    pub(in crate::app) fn answering(&self, key: Key, shift: bool) -> Option<Key> {
        // What egui calls the character the key at `place` types: `None`
        // within where it has no name for it.
        let named = |place: Key| {
            let there = self.at(place)?;
            let typed = there.shifted.filter(|_| shift).unwrap_or(there.plain);
            Some(Key::from_name(typed.encode_utf8(&mut [0; 4])))
        };
        if !is_place(key) {
            return None;
        }
        let mut places = std::iter::once(key).chain(PLACES);
        let types_it = places.find(|place| named(*place) == Some(Some(key)));
        types_it.or_else(|| (named(key) == Some(None)).then_some(key))
    }

    /// Whether the layout writes another script than the Latin one: a key
    /// is then written under the name of its place, the Latin character a
    /// US keyboard has there.
    pub(in crate::app) fn is_foreign(&self) -> bool {
        self.foreign
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_is_listed_once() {
        for (at, place) in PLACES.iter().enumerate() {
            assert!(!PLACES[..at].contains(place), "{place:?} twice");
        }
        assert!(is_place(Key::Q) && is_place(Key::Slash));
        for key in [Key::F13, Key::Space, Key::Home, Key::Questionmark] {
            assert!(!is_place(key), "{key:?}");
        }
    }

    fn typed(plain: char) -> Option<Printed> {
        Some(Printed::plain(plain))
    }

    #[test]
    fn a_layout_is_read_place_by_place() {
        let azerty = Labels::read(|place| match place {
            Key::Q => typed('a'),
            Key::Period => typed(':'),
            Key::Quote => typed('ù'),
            Key::Slash => None,
            _ => typed('x'),
        });
        assert_eq!(azerty.at(Key::Q), typed('a'));
        assert_eq!(azerty.at(Key::Period), typed(':'));
        assert_eq!(azerty.at(Key::Slash), None);
        assert_eq!(azerty.at(Key::F13), None);
        assert!(!azerty.is_foreign());
        // Nothing is known of a layout nobody answers for.
        assert_eq!(Labels::default().at(Key::Q), None);
        assert!(!Labels::default().is_foreign());
    }

    /// Russian types `й` where a US keyboard has `Q`: no key is labelled in
    /// Cyrillic, not even one that types Latin punctuation there.
    #[test]
    fn a_layout_of_another_script_has_no_labels() {
        let russian = Labels::read(|place| match place {
            Key::Q => typed('й'),
            Key::Slash => typed('.'),
            _ => typed('ф'),
        });
        assert!(russian.is_foreign());
        assert_eq!(russian.at(Key::Q), None);
        assert_eq!(russian.at(Key::Slash), None);
        // Accents are Latin, and so is a layout that has them.
        for c in ['é', 'Ö', 'å', 'ß', 'ñ', 'Ç', 'ẞ'] {
            assert!(!is_foreign_letter(c), "{c}");
        }
        for c in ['й', 'Ω', 'א', 'ب'] {
            assert!(is_foreign_letter(c), "{c}");
        }
        // Only a letter's key says which script a layout writes: Greek has
        // punctuation everywhere a US keyboard does.
        let accented = Labels::read(|place| (place == Key::Semicolon).then(|| Printed::plain('ö')));
        assert!(!accented.is_foreign());
    }

    /// The key that answers to a chord nobody pressed: the one that types
    /// its character, else the one egui names after its place.
    #[test]
    fn the_key_that_answers_a_chord_without_a_place() {
        let key = |plain, shifted| {
            let shifted = Some(shifted);
            Some(Printed { plain, shifted })
        };
        let azerty = Labels::read(|place| match place {
            Key::Num1 => key('&', '1'),
            Key::Num6 => key('-', '6'),
            Key::Minus => key(')', '°'),
            Key::OpenBracket => key('^', '¨'),
            Key::Semicolon => key('m', 'M'),
            Key::M => key(',', '?'),
            Key::Period => key(':', '/'),
            Key::Slash => key('!', '§'),
            _ => None,
        });
        // Typed by a key somewhere else.
        assert_eq!(azerty.answering(Key::M, false), Some(Key::Semicolon));
        assert_eq!(azerty.answering(Key::M, true), Some(Key::Semicolon));
        assert_eq!(azerty.answering(Key::Minus, false), Some(Key::Num6));
        assert_eq!(azerty.answering(Key::Comma, false), Some(Key::M));
        // Typed by no key: the key at its own place, which types a
        // character egui has no name for.
        assert_eq!(
            azerty.answering(Key::OpenBracket, false),
            Some(Key::OpenBracket)
        );
        assert_eq!(azerty.answering(Key::Num1, false), Some(Key::Num1));
        // With Shift the `&` key types the `1` itself.
        assert_eq!(azerty.answering(Key::Num1, true), Some(Key::Num1));
        // No key at that level: `/` takes Shift, and the key at its place
        // is `!`, which egui has a name for.
        assert_eq!(azerty.answering(Key::Slash, false), None);
        assert_eq!(azerty.answering(Key::Slash, true), Some(Key::Period));
        // A place the layout says nothing of, and no place at all.
        assert_eq!(azerty.answering(Key::Q, false), None);
        assert_eq!(azerty.answering(Key::F13, false), None);
        assert_eq!(azerty.answering(Key::Questionmark, false), None);
        assert_eq!(Labels::default().answering(Key::M, false), None);
    }

    /// The rule for Shift, case by case.
    #[test]
    fn shift_is_folded_into_a_character_without_case() {
        let key = |plain, shifted| Printed {
            plain,
            shifted: Some(shifted),
        };
        // AZERTY's `&` key: the keycap's unshifted character, and `1` with
        // Shift, which the label then leaves out.
        assert_eq!(key('&', '1').label(false), ('&', false));
        assert_eq!(key('&', '1').label(true), ('1', true));
        // A US keyboard's `1` and `/`.
        assert_eq!(key('1', '!').label(false), ('1', false));
        assert_eq!(key('1', '!').label(true), ('!', true));
        assert_eq!(key('/', '?').label(true), ('?', true));
        // A letter keeps Shift, and is written as a capital either way:
        // German's `ö` too.
        assert_eq!(key('a', 'A').label(false), ('A', false));
        assert_eq!(key('a', 'A').label(true), ('A', false));
        assert_eq!(key('ö', 'Ö').label(true), ('Ö', false));
        // AZERTY's `é` (`2` with Shift) and `ù` (`%`) are no letters' keys:
        // lower case, as printed, and folded with Shift.
        assert_eq!(key('é', '2').label(false), ('é', false));
        assert_eq!(key('é', '2').label(true), ('2', true));
        assert_eq!(key('ù', '%').label(false), ('ù', false));
        assert_eq!(key('ù', '%').label(true), ('%', true));
        // German's `ß`, whose Shift is `?`.
        assert_eq!(key('ß', '?').label(false), ('ß', false));
        assert_eq!(key('ß', '?').label(true), ('?', true));
        // A dead key's accents.
        assert_eq!(key('^', '¨').label(false), ('^', false));
        assert_eq!(key('^', '¨').label(true), ('¨', true));
        // Shift that changes nothing, or is not known: nothing folded.
        assert_eq!(key('<', '<').label(true), ('<', false));
        assert_eq!(Printed::plain(')').label(true), (')', false));
        assert_eq!(Printed::plain('q').label(true), ('Q', false));
        // Shift that types a letter of another key is no fold.
        assert_eq!(key('1', 'A').label(true), ('1', false));
    }
}
