//! A chord in the words of the desktop portal: the trigger it is asked to
//! prefer, and whether the key it says it granted is that one.
//!
//! The trigger is written as the XDG "shortcuts" specification has it:
//! the modifiers `CTRL`, `ALT`, `SHIFT`, `NUM` and `LOGO`, then the key by
//! its xkbcommon keysym name, joined with `+` (`CTRL+SHIFT+a`, `F13`).

use eframe::egui::Key;

use super::Chord;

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

/// Whether `description`, a desktop's words for the key it granted, names
/// `chord`. The portal promises text for the user to read and no format,
/// so this knows the common ones (`Ctrl+Shift+A`, `<Control><Shift>a`,
/// `CTRL+SHIFT+a`, `Super+R`) and takes anything else for another key: the editor
/// then shows the desktop's words, which is never wrong.
pub(super) fn names(description: &str, chord: Chord) -> bool {
    let Some(key) = chord.key() else {
        return false;
    };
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
        let at = match part.as_str() {
            "ctrl" | "control" | "primary" => 0,
            "alt" => 1,
            "shift" => 2,
            "super" | "logo" | "meta" | "win" => 3,
            _ => return false,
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
