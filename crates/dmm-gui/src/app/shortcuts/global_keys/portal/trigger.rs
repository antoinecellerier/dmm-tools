//! A chord in the words of the desktop portal: the trigger it is asked to
//! prefer, and whether the key it says it granted is that one.
//!
//! The trigger is written as the XDG "shortcuts" specification has it:
//! the modifiers `CTRL`, `ALT`, `SHIFT`, `NUM` and `LOGO`, then the key by
//! its xkbcommon keysym name, joined with `+` (`CTRL+SHIFT+a`, `F13`).

use eframe::egui::{Key, Modifiers};

use super::Chord;
use crate::app::shortcuts::chord::folds_shift;

/// The xkbcommon keysym name of `key`, for the keys a keyboard has under one
/// name everywhere. A letter is its lower case: the unshifted level of its
/// key. `None` for the keys this has no certain name for, the multimedia
/// keys among them.
fn keysym_name(key: Key) -> Option<String> {
    let name = match key {
        Key::ArrowLeft => "Left",
        Key::ArrowUp => "Up",
        Key::ArrowRight => "Right",
        Key::ArrowDown => "Down",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        Key::Backspace => "BackSpace",
        Key::Enter => "Return",
        Key::Space => "space",
        Key::Insert => "Insert",
        Key::Delete => "Delete",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "Page_Up",
        Key::PageDown => "Page_Down",
        Key::Colon => "colon",
        Key::Comma => "comma",
        Key::Backslash => "backslash",
        Key::Slash => "slash",
        Key::Pipe => "bar",
        Key::Questionmark => "question",
        Key::Exclamationmark => "exclam",
        Key::OpenBracket => "bracketleft",
        Key::CloseBracket => "bracketright",
        Key::OpenCurlyBracket => "braceleft",
        Key::CloseCurlyBracket => "braceright",
        Key::Backtick => "grave",
        Key::Minus => "minus",
        Key::Period => "period",
        Key::Plus => "plus",
        Key::Equals => "equal",
        Key::Semicolon => "semicolon",
        Key::Quote => "apostrophe",
        // F1 to F35 are named as egui names them.
        key if (Key::F1..=Key::F35).contains(&key) => key.name(),
        // The letters and the digits: the keysym of each is its character.
        key => {
            return match *key.symbol_or_name().as_bytes() {
                [c] if c.is_ascii_alphanumeric() => {
                    Some(char::from(c.to_ascii_lowercase()).to_string())
                }
                _ => None,
            };
        }
    };
    Some(name.to_owned())
}

/// The trigger to tell the desktop `chord` would be liked as, or `None`
/// where the syntax has no name for its key: the desktop then chooses one.
pub(super) fn preferred(chord: Chord) -> Option<String> {
    let key = keysym_name(chord.key()?)?;
    let m = chord.modifiers;
    let mut trigger = String::new();
    for (held, name) in [
        // The Super key, off a Mac, which is where a portal is.
        (m.mac_cmd, "LOGO+"),
        (m.ctrl || m.command, "CTRL+"),
        (m.alt, "ALT+"),
        (m.shift, "SHIFT+"),
    ] {
        if held {
            trigger.push_str(name);
        }
    }
    trigger.push_str(&key);
    Some(trigger)
}

/// A key's or modifier's name without what desktops write differently:
/// case, and the `_` or the space inside `Page_Up`.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `token` as a chord where it is written as GTK writes one, the modifiers
/// in angle brackets and then the key's keysym: `<Shift><Super>e`. `None`
/// for Shift with a key whose chord drops it ([`folds_shift`]): on a layout
/// that types `+` without Shift, the two are different keys.
fn accelerator(token: &str) -> Option<Chord> {
    let mut modifiers = Modifiers::NONE;
    let mut rest = token;
    while let Some(opened) = rest.strip_prefix('<') {
        let (name, after) = opened.split_once('>')?;
        match plain(name).as_str() {
            "ctrl" | "control" | "primary" => modifiers.ctrl = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "super" => modifiers.mac_cmd = true,
            _ => return None,
        }
        rest = after;
    }
    let is_rest = |key: &Key| keysym_name(*key).is_some_and(|n| n.eq_ignore_ascii_case(rest));
    let key = Key::ALL.iter().copied().find(is_rest)?;
    let certain = !modifiers.is_none() && !(modifiers.shift && folds_shift(key));
    certain.then(|| Chord::new(modifiers, key).normalised(false))
}

/// The key `description` names, where it is one in GTK's writing, alone or
/// in a sentence such as GNOME 51's "Press <Shift><Super>e". `None` for
/// anything not read for certain: the desktop's words are then shown as
/// they are.
pub(super) fn accelerator_in(description: &str) -> Option<Chord> {
    accelerator(sole_key(description, |word| word.contains('<'))?)
}

/// The word of `description` that `is_key`, where the words around it leave
/// no room for a second key. They are then as GNOME 51's translations of
/// "Press %s" have them, and none of "Press %s or %s": up to two before the
/// key, or only words of another script after it ("%s を押す").
fn sole_key(description: &str, is_key: impl Fn(&str) -> bool) -> Option<&str> {
    let words: Vec<&str> = description.split_whitespace().collect();
    let at = words.iter().position(|word| is_key(word))?;
    let alone = match (&words[..at], &words[at + 1..]) {
        (before, []) => before.len() <= 2 && !before.iter().any(|word| may_be_a_key(word)),
        ([], after) => !after.concat().contains(|c: char| c.is_ascii_alphanumeric()),
        _ => false,
    };
    alone.then(|| words[at])
}

/// Whether `word` may be a key or a modifier rather than a word of a
/// sentence: named as one, or with a character of `Ctrl+A,` or
/// `XF86AudioPlay` that no word has.
fn may_be_a_key(word: &str) -> bool {
    let word = word.trim_end_matches(':');
    let odd = |c: char| c.is_ascii() && !c.is_ascii_alphabetic();
    let is_word = |key: &Key| keysym_name(*key).is_some_and(|name| name == word);
    word.contains(odd) || modifier(&plain(word)).is_some() || Key::ALL.iter().any(is_word)
}

/// The place of the modifier `name` in [`names`]' list.
fn modifier(name: &str) -> Option<usize> {
    Some(match name {
        "ctrl" | "control" | "primary" => 0,
        "alt" => 1,
        "shift" => 2,
        "super" | "logo" | "meta" | "win" => 3,
        _ => return None,
    })
}

/// Whether `description`, a desktop's words for the key it granted, names
/// `chord`. The portal promises text for the user to read and no format,
/// so this knows the common ones (`Ctrl+Shift+A`, `<Control><Shift>a`,
/// `CTRL+SHIFT+a`, `Super+R`, GNOME's "Press <Control><Shift>a") and takes
/// anything else for another key: the editor then shows the desktop's
/// words, which is never wrong.
pub(super) fn names(description: &str, chord: Chord) -> bool {
    let Some(key) = chord.key() else {
        return false;
    };
    // A function key is one word that is no other key's half, as `Up` is
    // of `Page Up`: "Press F16".
    let function_key = chord.modifiers.is_none() && (Key::F1..=Key::F35).contains(&key);
    if accelerator_in(description) == Some(chord.normalised(false))
        || function_key && sole_key(description, |word| word == key.name()).is_some()
    {
        return true;
    }
    // `<Control><Shift>a` as `Control+Shift+a`.
    let spelled = description.replace('<', "").replace('>', "+");
    let mut parts: Vec<String> = spelled
        .split('+')
        .map(plain)
        .filter(|p| !p.is_empty())
        .collect();
    // The key itself where it is `+`, which the split ate.
    let last = if spelled.trim_end().ends_with('+') && key == Key::Plus {
        "+".to_owned()
    } else {
        match parts.pop() {
            Some(last) => last,
            None => return false,
        }
    };
    let ours = [
        keysym_name(key),
        Some(key.name().to_owned()),
        Some(key.symbol_or_name().to_owned()),
    ];
    if !ours.iter().flatten().any(|name| plain(name) == last) {
        return false;
    }
    let m = chord.modifiers;
    let mut wanted = [m.ctrl || m.command, m.alt, m.shift, m.mac_cmd];
    for part in parts {
        let Some(at) = modifier(&part) else {
            return false;
        };
        if !std::mem::take(&mut wanted[at]) {
            return false;
        }
    }
    wanted == [false; 4]
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn chord(text: &str) -> Chord {
        Chord::parse(text)
            .unwrap_or_else(|| panic!("{text} is no chord"))
            .normalised(false)
    }

    fn trigger(text: &str) -> Option<String> {
        preferred(chord(text))
    }

    #[test]
    fn modifiers_come_first_in_one_order() {
        assert_eq!(trigger("Ctrl+R").as_deref(), Some("CTRL+r"));
        assert_eq!(trigger("Ctrl+Shift+A").as_deref(), Some("CTRL+SHIFT+a"));
        assert_eq!(
            trigger("Shift+Alt+Ctrl+M").as_deref(),
            Some("CTRL+ALT+SHIFT+m")
        );
        assert_eq!(trigger("Alt+F4").as_deref(), Some("ALT+F4"));
        assert_eq!(trigger("R").as_deref(), Some("r"));
        // The Super key by the syntax's name for it.
        assert_eq!(trigger("Win+Shift+I").as_deref(), Some("LOGO+SHIFT+i"));
        assert_eq!(
            trigger("Super+Ctrl+Alt+F13").as_deref(),
            Some("LOGO+CTRL+ALT+F13")
        );
    }

    #[test]
    fn letters_digits_and_function_keys_are_their_keysyms() {
        for (key, name) in [
            (Key::A, "a"),
            (Key::Z, "z"),
            (Key::Num0, "0"),
            (Key::Num9, "9"),
            (Key::F1, "F1"),
            (Key::F12, "F12"),
            (Key::F13, "F13"),
            (Key::F24, "F24"),
            (Key::F35, "F35"),
        ] {
            let chord = Chord::new(Modifiers::NONE, key);
            assert_eq!(preferred(chord).as_deref(), Some(name), "{key:?}");
        }
        // F13 to F24, each by its own number.
        let named: Vec<_> = (13..=24).map(|n| format!("F{n}")).collect();
        let keys = [
            Key::F13,
            Key::F14,
            Key::F15,
            Key::F16,
            Key::F17,
            Key::F18,
            Key::F19,
            Key::F20,
            Key::F21,
            Key::F22,
            Key::F23,
            Key::F24,
        ];
        for (key, name) in keys.into_iter().zip(named) {
            let chord = Chord::new(Modifiers::CTRL, key);
            assert_eq!(preferred(chord), Some(format!("CTRL+{name}")));
        }
    }

    #[test]
    fn navigation_keys_and_punctuation_are_named_as_xkb_names_them() {
        for (key, name) in [
            (Key::ArrowLeft, "Left"),
            (Key::ArrowRight, "Right"),
            (Key::ArrowUp, "Up"),
            (Key::ArrowDown, "Down"),
            (Key::Home, "Home"),
            (Key::End, "End"),
            (Key::PageUp, "Page_Up"),
            (Key::PageDown, "Page_Down"),
            (Key::Insert, "Insert"),
            (Key::Delete, "Delete"),
            (Key::Backspace, "BackSpace"),
            (Key::Space, "space"),
            (Key::Enter, "Return"),
            (Key::Escape, "Escape"),
            (Key::Tab, "Tab"),
            (Key::Minus, "minus"),
            (Key::Plus, "plus"),
            (Key::Equals, "equal"),
            (Key::Comma, "comma"),
            (Key::Period, "period"),
            (Key::Slash, "slash"),
            (Key::Backslash, "backslash"),
            (Key::Semicolon, "semicolon"),
            (Key::Colon, "colon"),
            (Key::Quote, "apostrophe"),
            (Key::Backtick, "grave"),
            (Key::OpenBracket, "bracketleft"),
            (Key::CloseBracket, "bracketright"),
            (Key::OpenCurlyBracket, "braceleft"),
            (Key::CloseCurlyBracket, "braceright"),
            (Key::Pipe, "bar"),
            (Key::Questionmark, "question"),
            (Key::Exclamationmark, "exclam"),
        ] {
            let chord = Chord::new(Modifiers::ALT, key);
            assert_eq!(preferred(chord), Some(format!("ALT+{name}")), "{key:?}");
        }
    }

    /// The desktop is left to choose where the key has no certain name.
    #[test]
    fn a_key_the_syntax_cannot_name_has_no_trigger() {
        for key in [
            Key::MediaPlayPause,
            Key::AudioVolumeUp,
            Key::BrowserBack,
            Key::Copy,
            Key::Paste,
            Key::LaunchMail,
        ] {
            assert_eq!(preferred(Chord::new(Modifiers::NONE, key)), None, "{key:?}");
        }
        // A side button of the mouse is no key at all.
        assert_eq!(trigger("Mouse4"), None);
    }

    #[test]
    fn a_description_of_the_same_key_is_known_in_its_common_spellings() {
        let ctrl_shift_a = chord("Ctrl+Shift+A");
        for description in [
            "CTRL+SHIFT+a",
            "Ctrl+Shift+A",
            "Shift+Ctrl+A",
            "Control + Shift + A",
            "<Control><Shift>a",
            "<Primary><Shift>a",
        ] {
            assert!(names(description, ctrl_shift_a), "{description}");
        }
        assert!(names("F13", chord("F13")));
        assert!(names("Ctrl+Page Up", chord("Ctrl+PageUp")));
        assert!(names("Ctrl+Page_Up", chord("Ctrl+PageUp")));
        assert!(names("Alt+,", chord("Alt+Comma")));
        assert!(names("Alt+comma", chord("Alt+Comma")));
        assert!(names("Ctrl++", Chord::new(Modifiers::CTRL, Key::Plus)));
        assert!(names("Ctrl+Left", chord("Ctrl+ArrowLeft")));
        for description in [
            "Super+Shift+I",
            "Shift+Super+I",
            "<Super><Shift>i",
            "<Shift><Super>i",
            "LOGO+SHIFT+i",
            "Meta+Shift+I",
            "Win+Shift+I",
        ] {
            assert!(names(description, chord("Super+Shift+I")), "{description}");
        }
    }

    /// GNOME's sentence around a key, in its translations; whatever is not
    /// read for certain is left in the desktop's words.
    #[test]
    fn the_key_in_gnomes_sentence_is_read() {
        let read = |words| accelerator_in(words).map(|chord| chord.written(false));
        for (words, key) in [
            ("Press <Shift><Super>e", "Super+Shift+E"),
            ("<Control><Alt>Page_Up", "Ctrl+Alt+PageUp"),
            ("<Super>bracketleft を押す", "Super+["),
            ("<Super>e 키를 누르십시오", "Super+E"),
            ("Appuyer sur <Primary>F16", "Ctrl+F16"),
            ("Bas: <Super>plus", "Super+Plus"),
        ] {
            assert_eq!(read(words), Some(key.to_owned()), "{words}");
        }
        for words in [
            "",
            "Press F16",
            "Super+E",
            "Press <Super>e or <Super>r",
            "Press <Super>e or F16",
            "Press <Super>e or XF86AudioPlay",
            "Press <Super>e or r",
            "Press XF86AudioPlay or <Super>e",
            "Print または <Super>e を押す",
            "<Super>e または Print を押す",
            "<Super>e またはPrintを押す",
            "Ctrl+R, <Super>e",
            // Super+Plus would be another key on a German keyboard.
            "Press <Shift><Super>plus",
            "Press <Super>XF86AudioPlay",
            "Press <Hyper>e",
            "Press <Super",
            "Press <Super>",
        ] {
            assert_eq!(read(words), None, "{words}");
        }

        assert!(names("Press <Shift><Super>e", chord("Super+Shift+E")));
        assert!(!names("Press <Shift><Super>e", chord("Super+E")));
        assert!(!names("Press <Shift><Super>plus", chord("Super+Plus")));
        for words in ["Press F16", "F16 を押す"] {
            assert!(names(words, chord("F16")), "{words}");
            assert!(!names(words, chord("F15")), "{words}");
            assert!(!names(words, chord("Ctrl+F16")), "{words}");
        }
        for words in [
            "Press F15 or F16",
            "Press F16 or XF86AudioPlay",
            "Press <Super>F16",
            "Shift F16",
            "Meta+R, F16",
        ] {
            assert!(!names(words, chord("F16")), "{words}");
        }
        // Half of another key's name.
        assert!(!names("Page Up", chord("Up")));
    }

    #[test]
    fn a_description_of_another_key_is_not_taken_for_ours() {
        let ctrl_shift_a = chord("Ctrl+Shift+A");
        for description in [
            "",
            "Ctrl+A",
            "Ctrl+Shift+B",
            "Ctrl+Alt+Shift+A",
            "Super+Shift+A",
            "Ctrl+Ctrl+Shift+A",
            "Press Ctrl+Shift+A",
            "Strg+Umschalt+A",
            "F13",
        ] {
            assert!(!names(description, ctrl_shift_a), "{description}");
        }
        assert!(!names("F14", chord("F13")));
        assert!(!names("Ctrl+F13", chord("F13")));
        assert!(!names("Ctrl+A", chord("Mouse4")));
        for description in ["Shift+I", "Ctrl+Shift+I", "Super+I", "Super+Super+Shift+I"] {
            assert!(!names(description, chord("Super+Shift+I")), "{description}");
        }
    }
}
