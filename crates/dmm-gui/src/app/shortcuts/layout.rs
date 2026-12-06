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

/// Whether `key` names a place of the typing block.
pub(in crate::app) fn is_place(key: Key) -> bool {
    PLACES.contains(&key)
}

/// Whether `key` is a place whose key types a letter on a US keyboard.
#[cfg_attr(
    not(any(test, target_os = "windows")),
    expect(dead_code, reason = "only Windows' layout is read so far")
)]
fn is_letter_place(key: Key) -> bool {
    (Key::A..=Key::Z).contains(&key)
}

/// Whether `c` is a letter of another script than the Latin one: Cyrillic,
/// Greek, Hebrew and the rest. An accented Latin letter (`é`, `ö`, `å`) is
/// Latin.
#[cfg_attr(
    not(any(test, target_os = "windows")),
    expect(dead_code, reason = "only Windows' layout is read so far")
)]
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
    #[cfg_attr(
        not(any(test, target_os = "windows")),
        expect(dead_code, reason = "only Windows' layout is read so far")
    )]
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

    /// The owner's rule for Shift, case by case.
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
