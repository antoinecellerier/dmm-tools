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

/// What a keyboard layout prints on the keys of the typing block: what
/// each types with nothing held, a letter in capitals, as keys are written.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(in crate::app) struct Labels {
    printed: Vec<(Key, char)>,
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
    pub(in crate::app) fn read(printed: impl Fn(Key) -> Option<char>) -> Self {
        let printed: Vec<_> = PLACES
            .iter()
            .filter_map(|place| Some((*place, printed(*place)?)))
            .collect();
        let foreign = printed
            .iter()
            .any(|(place, c)| is_letter_place(*place) && is_foreign_letter(*c));
        Self {
            printed: if foreign { Vec::new() } else { printed },
            foreign,
        }
    }

    /// What the layout prints on the key at `position`, if that is known.
    pub(in crate::app) fn at(&self, position: Key) -> Option<char> {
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

    #[test]
    fn a_layout_is_read_place_by_place() {
        let azerty = Labels::read(|place| match place {
            Key::Q => Some('A'),
            Key::Period => Some(':'),
            Key::Quote => Some('Ù'),
            Key::Slash => None,
            _ => Some('x'),
        });
        assert_eq!(azerty.at(Key::Q), Some('A'));
        assert_eq!(azerty.at(Key::Period), Some(':'));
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
            Key::Q => Some('Й'),
            Key::Slash => Some('.'),
            _ => Some('Ф'),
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
        let accented = Labels::read(|place| (place == Key::Semicolon).then_some('Ö'));
        assert!(!accented.is_foreign());
    }
}
