use super::*;

fn parse(text: &str) -> Chord {
    Chord::parse(text).unwrap_or_else(|| panic!("{text:?} names no chord"))
}

/// The forms the reference documents, pinned: they are a file format.
#[test]
fn chords_are_written_as_documented() {
    let written = |modifiers, key| Chord::new(modifiers, key).written(false);
    let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    assert_eq!(written(ctrl_shift, Key::N), "Ctrl+Shift+N");
    assert_eq!(written(Modifiers::NONE, Key::F13), "F13");
    assert_eq!(written(Modifiers::NONE, Key::OpenBracket), "[");
    assert_eq!(written(Modifiers::NONE, Key::Space), "Space");
    assert_eq!(written(Modifiers::NONE, Key::Questionmark), "?");
    assert_eq!(written(Modifiers::ALT, Key::ArrowLeft), "Alt+Left");
    assert_eq!(written(Modifiers::COMMAND, Key::Plus), "Ctrl+Plus");
    assert_eq!(written(Modifiers::COMMAND, Key::Minus), "Ctrl+Minus");
    assert_eq!(written(Modifiers::COMMAND, Key::Num0), "Ctrl+0");
    assert_eq!(written(Modifiers::NONE, Key::Backslash), "Backslash");
    // The command key takes the machine's name, and only a Mac has a
    // Control key beside it.
    let mac = |modifiers, key| Chord::new(modifiers, key).written(true);
    assert_eq!(mac(Modifiers::COMMAND, Key::O), "Cmd+O");
    assert_eq!(mac(Modifiers::MAC_CMD, Key::M), "Cmd+M");
    assert_eq!(
        mac(Modifiers::CTRL | Modifiers::MAC_CMD, Key::F),
        "MacCtrl+Cmd+F"
    );
    assert_eq!(written(Modifiers::CTRL, Key::F), "Ctrl+F");
}

/// Every key, bare and with every modifier, reads back as written, on
/// both kinds of machine.
#[test]
fn every_chord_reads_back_as_written() {
    let held = [
        Modifiers::NONE,
        Modifiers::COMMAND,
        Modifiers::SHIFT,
        Modifiers::ALT,
        Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
        Modifiers::MAC_CMD | Modifiers::SHIFT,
        Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::ALT,
    ];
    for is_mac in [false, true] {
        for &key in Key::ALL {
            for modifiers in held {
                let chord = Chord::new(modifiers, key).normalised(is_mac);
                let text = chord.written(is_mac);
                assert_eq!(
                    Chord::parse(&text).map(|c| c.normalised(is_mac)),
                    Some(chord),
                    "{text:?} does not read back"
                );
            }
        }
        let mac_ctrl = Chord::new(Modifiers::CTRL | Modifiers::COMMAND, Key::F);
        assert_eq!(
            parse(&mac_ctrl.written(true)).normalised(true),
            mac_ctrl.normalised(true)
        );
    }
}

/// A hand-edited file is read generously: case, spaces, either name of
/// the command key, a key by its symbol or its name.
#[test]
fn parsing_is_tolerant() {
    let ctrl_shift_n = Chord::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::N);
    for text in [
        "Ctrl+Shift+N",
        "ctrl+shift+n",
        " Shift + Cmd + N ",
        "CMD+SHIFT+KeyN",
    ] {
        assert_eq!(parse(text), ctrl_shift_n, "{text:?}");
    }
    assert_eq!(parse("MacCtrl+f").modifiers, Modifiers::CTRL);
    assert_eq!(parse("space").key(), Some(Key::Space));
    assert_eq!(parse("OpenBracket").key(), Some(Key::OpenBracket));
    assert_eq!(parse("-").key(), Some(Key::Minus));
    assert_eq!(parse("Ctrl+-"), Chord::new(Modifiers::COMMAND, Key::Minus));
    assert_eq!(parse("+").key(), Some(Key::Plus));
    assert_eq!(parse("Ctrl++"), Chord::new(Modifiers::COMMAND, Key::Plus));
    assert_eq!(parse("Ctrl + +"), Chord::new(Modifiers::COMMAND, Key::Plus));
    assert_eq!(parse("pagedown").key(), Some(Key::PageDown));
    assert_eq!(
        parse(" ctrl + mouse4 "),
        Chord::side(Modifiers::COMMAND, SideButton::Back)
    );
}

/// The Super key, pinned: it is a file format. `Win` in the settings a
/// Windows machine writes and `Super` elsewhere, ahead of the other
/// modifiers; either name, and `Meta`, is read on every machine.
#[test]
fn the_super_key_reads_back_as_written() {
    assert_eq!((super_name(true), super_name(false)), ("Win", "Super"));
    let name = super_name(cfg!(target_os = "windows"));
    let win_shift_i = Chord::new(Modifiers::MAC_CMD | Modifiers::SHIFT, Key::I);
    assert_eq!(win_shift_i.written(false), format!("{name}+Shift+I"));
    let all = Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT;
    assert_eq!(
        Chord::new(all, Key::I).written(false),
        format!("{name}+Ctrl+Alt+Shift+I")
    );
    for text in [
        "Win+Shift+I",
        "Super+Shift+I",
        "Meta+Shift+I",
        " shift + WIN + i ",
        "super+shift+KeyI",
    ] {
        assert_eq!(parse(text).normalised(false), win_shift_i, "{text:?}");
    }
    // A key of its own: not the bare key's chord, nor Ctrl's.
    let win_i = parse("Win+I").normalised(false);
    assert_ne!(win_i, parse("I").normalised(false));
    assert_ne!(win_i, parse("Ctrl+I").normalised(false));
    assert_ne!(win_i, parse("Ctrl+Win+I").normalised(false));
    // It types nothing, with Shift or without, is tried ahead of the
    // key without it, and takes no key from a text field: Win+C is no
    // copy.
    assert!(!win_i.types(false) && !win_shift_i.types(false));
    assert!(win_i.specificity() > parse("I").specificity());
    assert!(win_shift_i.specificity() > parse("Shift+I").specificity());
    assert_eq!(parse("Win+C").reserved(false), None);
    assert_eq!(parse("Win+Enter").reserved(false), None);
    assert_eq!(
        parse("Win+Tab").reserved(false),
        Some(Unbindable::Navigation)
    );
    // A global key keeps it, and the place it was pressed at.
    let global = BoundKey::global_at(win_shift_i, Some(Key::O));
    assert_eq!(global.written(false), format!("Global+{name}+Shift+I@O"));
    for text in ["Global+Win+Shift+I@O", "global+super+shift+i@o"] {
        let read = BoundKey::parse(text).unwrap();
        assert_eq!(read.chord.normalised(false), win_shift_i, "{text:?}");
        assert!(read.global && read.position == Some(Key::O), "{text:?}");
    }
    // On a Mac the key is the command key: the chord is Cmd's, and
    // written so.
    let cmd_shift_i = Chord::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    for text in ["Win+Shift+I", "Super+Shift+I", "Cmd+Shift+I"] {
        assert_eq!(parse(text).normalised(true), cmd_shift_i, "{text:?}");
    }
    assert_eq!(parse("Win+Shift+I").written(true), "Cmd+Shift+I");
    assert_eq!(parse("Win+C").reserved(true), Some(Unbindable::TextEditing));
    // No key is named as the modifier is.
    for word in SUPER_NAMES {
        assert_eq!(key_named(word), None, "{word}");
    }
}

/// The side buttons by the names the reference gives them, with the
/// modifiers a key takes, on both kinds of machine.
#[test]
fn a_side_button_reads_back_as_written() {
    let bare = |button| Chord::side(Modifiers::NONE, button);
    assert_eq!(bare(SideButton::Back).written(false), "Mouse4");
    assert_eq!(bare(SideButton::Forward).written(false), "Mouse5");
    let held = Chord::side(Modifiers::COMMAND | Modifiers::SHIFT, SideButton::Back);
    assert_eq!(held.written(false), "Ctrl+Shift+Mouse4");
    assert_eq!(held.written(true), "Cmd+Shift+Mouse4");
    for is_mac in [false, true] {
        for button in SideButton::ALL {
            for modifiers in [Modifiers::NONE, Modifiers::ALT, Modifiers::COMMAND] {
                let chord = Chord::side(modifiers, button).normalised(is_mac);
                assert_eq!(
                    Chord::parse(&chord.written(is_mac)).map(|c| c.normalised(is_mac)),
                    Some(chord)
                );
            }
            // egui's button and back.
            assert_eq!(SideButton::of(button.button()), Some(button));
        }
    }
    // The buttons everything on screen is used with are no trigger.
    for button in [
        PointerButton::Primary,
        PointerButton::Secondary,
        PointerButton::Middle,
    ] {
        assert_eq!(SideButton::of(button), None);
    }
    for text in ["Mouse1", "Mouse3", "Mouse6", "Mouse"] {
        assert_eq!(Chord::parse(text), None, "{text:?}");
    }
}

/// A side button is ours whatever has focus, as a function key is, with
/// Shift held or not; none is reserved; and one with a modifier is
/// tried ahead of the bare button.
#[test]
fn a_side_button_types_nothing_and_is_never_reserved() {
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND] {
        let chord = Chord::side(modifiers, SideButton::Back);
        assert!(!chord.types(false) && !chord.types(true));
        assert_eq!(chord.reserved(false), None);
        // Shift stays: it is folded into the key only where the key
        // is typed with it.
        assert_eq!(chord.normalised(false).modifiers, modifiers);
    }
    let bare = Chord::side(Modifiers::NONE, SideButton::Back);
    let ctrl = Chord::side(Modifiers::COMMAND, SideButton::Back);
    assert!(ctrl.specificity() > bare.specificity());
    assert_ne!(bare, Chord::side(Modifiers::NONE, SideButton::Forward));
}

/// `Global+` ahead of a chord, pinned: it is a file format. A chord
/// without it reads as it always did.
#[test]
fn a_global_key_reads_back_as_written() {
    let f13 = Chord::new(Modifiers::NONE, Key::F13);
    let global = BoundKey::global_at(f13, None);
    assert_eq!(global.written(false), "Global+F13");
    assert_eq!(BoundKey::from(f13).written(false), "F13");
    assert_eq!(BoundKey::parse("F13"), Some(BoundKey::from(f13)));
    for text in ["Global+F13", "global+f13", " GLOBAL + F13 "] {
        assert_eq!(BoundKey::parse(text), Some(global), "{text:?}");
    }
    for is_mac in [false, true] {
        for &key in Key::ALL {
            for modifiers in [Modifiers::NONE, Modifiers::COMMAND | Modifiers::SHIFT] {
                let chord = Chord::new(modifiers, key).normalised(is_mac);
                let key = BoundKey::global_at(chord, None);
                let text = key.written(is_mac);
                let read = BoundKey::parse(&text).map(|read| BoundKey {
                    chord: read.chord.normalised(is_mac),
                    ..read
                });
                assert_eq!(read, Some(key), "{text:?} does not read back");
            }
        }
    }
    // `Global` is no modifier of a chord, and names no key alone.
    for text in ["Global", "Global+", "Ctrl+Global+R", "Global+Global+R"] {
        assert_eq!(BoundKey::parse(text), None, "{text:?}");
    }
    assert_eq!(Chord::parse("Global+F13"), None);
}

/// `Global` alone, pinned: it is a file format. The global key the
/// desktop picks for the action it is listed under, which has no chord
/// to write; `Global+` and a chord reads as it did.
#[test]
fn a_key_of_the_desktops_choosing_reads_back_as_written() {
    let record = BoundKey::desktops(Shortcut::ToggleRecording);
    assert!(record.global && record.is_desktops());
    for is_mac in [false, true] {
        assert_eq!(record.written(is_mac), "Global");
        assert_eq!(record.chord.written(is_mac), "Global");
        assert_eq!(record.chord.normalised(is_mac), record.chord);
        assert!(!record.chord.types(is_mac));
        assert_eq!(record.reserved(is_mac), None);
    }
    for text in ["Global", "global", " GLOBAL "] {
        assert_eq!(
            BoundKey::parse_for(Shortcut::ToggleRecording, text),
            Some(record),
            "{text:?}"
        );
        assert!(BoundKey::names_the_desktops(text));
    }
    assert_eq!(record.chord.key(), None);
    // Each action's is a key of its own.
    let mark = BoundKey::desktops(Shortcut::AddMarker);
    assert_ne!(record, mark);
    assert_eq!(mark.written(false), "Global");
    // Every other entry is read as it was, whose-ever it is.
    let f13 = Chord::new(Modifiers::NONE, Key::F13);
    for (text, key) in [
        ("Global+F13", Some(BoundKey::global_at(f13, None))),
        ("Global+F13@Q", Some(BoundKey::global_at(f13, Some(Key::Q)))),
        ("F13", Some(BoundKey::from(f13))),
        ("Global+", None),
        ("Global@Q", None),
        ("Globals", None),
    ] {
        let read = BoundKey::parse_for(Shortcut::ToggleRecording, text);
        assert_eq!(read, key, "{text:?}");
        assert!(!BoundKey::names_the_desktops(text), "{text:?}");
    }
}

/// `Global~` and a token, pinned: it is a file format. The key of the
/// desktop's choosing as the editor adds it, another key than `Global`
/// alone and than one with another token; it reads back as the same.
#[test]
fn a_key_of_the_desktops_choosing_keeps_its_token() {
    let shortcut = Shortcut::ToggleRecording;
    let old = BoundKey::desktops(shortcut);
    let token = Token(0x01a2_b3c4);
    let added = BoundKey::desktops_with(shortcut, Some(token));
    assert!(added.global && added.is_desktops());
    assert_eq!(added.chord.desktops_token(), Some(token));
    assert_eq!(old.chord.desktops_token(), None);
    assert_ne!(added, old);
    assert_ne!(added, BoundKey::desktops_with(shortcut, Some(Token(1))));
    for is_mac in [false, true] {
        assert_eq!(added.written(is_mac), "Global~01a2b3c4");
        assert_eq!(added.chord.normalised(is_mac), added.chord);
        assert_eq!(added.reserved(is_mac), None);
    }
    for text in ["Global~01a2b3c4", "global~01A2B3C4", " GLOBAL ~ 1a2b3c4 "] {
        assert_eq!(BoundKey::parse_for(shortcut, text), Some(added), "{text:?}");
        assert!(BoundKey::names_the_desktops(text));
    }
    // No token, or none that is one: no key.
    for text in [
        "Global~",
        "Global~xyz",
        "Global~123456789",
        "Global~1~2",
        "F13~1",
    ] {
        assert_eq!(BoundKey::parse_for(shortcut, text), None, "{text:?}");
        assert!(!BoundKey::names_the_desktops(text), "{text:?}");
    }
    // One made now reads back, and is not the one made a moment later.
    let now = BoundKey::desktops_added(shortcut);
    assert_eq!(
        BoundKey::parse_for(shortcut, &now.written(false)),
        Some(now)
    );
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert_ne!(BoundKey::desktops_added(shortcut), now);
    // No key is named so: the word is free.
    assert!(Key::ALL.iter().all(|key| {
        !key.name().eq_ignore_ascii_case(GLOBAL)
            && !key.symbol_or_name().eq_ignore_ascii_case(GLOBAL)
    }));
}

/// `@` and a key's name after a global key, pinned: it is a file
/// format. The name is egui's own for the key, never its symbol.
#[test]
fn a_global_keys_position_reads_back_as_written() {
    let ctrl_a = Chord::new(Modifiers::COMMAND, Key::A);
    let at_q = BoundKey::global_at(ctrl_a, Some(Key::Q));
    assert_eq!(at_q.position, Some(Key::Q));
    assert_eq!(at_q.written(false), "Global+Ctrl+A@Q");
    assert_eq!(at_q.written(true), "Global+Cmd+A@Q");
    let bracket = BoundKey::global_at(ctrl_a, Some(Key::OpenBracket));
    assert_eq!(bracket.written(false), "Global+Ctrl+A@OpenBracket");
    for text in [
        "Global+Ctrl+A@Q",
        "global+ctrl+a@q",
        " Global + Ctrl + A @ KeyQ ",
    ] {
        assert_eq!(BoundKey::parse(text), Some(at_q), "{text:?}");
        assert!(!at_q.misplaced(text));
    }
    // Every key at every place, on both kinds of machine.
    for is_mac in [false, true] {
        for &key in Key::ALL {
            for &position in Key::ALL {
                let chord = Chord::new(Modifiers::ALT, key).normalised(is_mac);
                let key = BoundKey {
                    chord,
                    global: true,
                    position: Some(position),
                };
                let text = key.written(is_mac);
                let read = BoundKey::parse(&text).map(|read| BoundKey {
                    chord: read.chord.normalised(is_mac),
                    ..read
                });
                assert_eq!(read, Some(key), "{text:?} does not read back");
            }
        }
    }
}

/// A key pressed where a US keyboard has it has nothing to remember,
/// and neither has a side button.
#[test]
fn a_position_is_kept_only_where_it_says_something() {
    let a = Chord::new(Modifiers::NONE, Key::A);
    let same = BoundKey::global_at(a, Some(Key::A));
    assert_eq!(same.position, None);
    assert_eq!(same.written(false), "Global+A");
    assert_eq!(BoundKey::global_at(a, None).position, None);
    let side = Chord::side(Modifiers::NONE, SideButton::Back);
    assert_eq!(BoundKey::global_at(side, Some(Key::Q)).position, None);
}

/// `@` and a place after a key of the window's own, pinned: it is a
/// file format. Kept even where it is the key's own place, which says
/// that the key was pressed there: AZERTY's `à` pressed with Ctrl and
/// Alt is `Ctrl+Alt+0` at `0`.
#[test]
fn a_window_keys_position_reads_back_as_written() {
    let ctrl_alt_0 = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::Num0);
    let pressed = BoundKey::window_at(ctrl_alt_0, Some(Key::Num0));
    assert_eq!(pressed.position, Some(Key::Num0));
    assert!(!pressed.global);
    assert_eq!(pressed.written(false), "Ctrl+Alt+0@0");
    assert_eq!(pressed.written(true), "Cmd+Alt+0@0");
    for text in ["Ctrl+Alt+0@0", "ctrl+alt+0@0", " Ctrl + Alt + 0 @ 0 "] {
        assert_eq!(BoundKey::parse(text), Some(pressed), "{text:?}");
        assert!(!pressed.misplaced(text));
    }
    let a = Chord::new(Modifiers::NONE, Key::A);
    let at_q = BoundKey::window_at(a, Some(Key::Q));
    assert_eq!(at_q.written(false), "A@Q");
    assert_eq!(BoundKey::parse("A@Q"), Some(at_q));
    let at_semicolon = BoundKey::window_at(a, Some(Key::Semicolon));
    assert_eq!(at_semicolon.written(false), "A@Semicolon");
    assert_eq!(BoundKey::parse("A@;"), Some(at_semicolon));
    // Nobody pressed a key that has no place: it reads as before.
    assert_eq!(BoundKey::parse("A"), Some(BoundKey::from(a)));
    assert_eq!(BoundKey::window_at(a, None), BoundKey::from(a));
    // Every key of the typing block at every place of it.
    for &key in &super::super::places::PLACES {
        for &position in &super::super::places::PLACES {
            let chord = Chord::new(Modifiers::SHIFT, key);
            let key = BoundKey::window_at(chord, Some(position));
            assert_eq!(key.position, Some(position));
            let text = key.written(false);
            assert_eq!(BoundKey::parse(&text), Some(key), "{text:?}");
        }
    }
}

/// A key of the window's own has a place only where the place says
/// which key it is.
#[test]
fn a_window_key_outside_the_typing_block_has_no_position() {
    let none = Modifiers::NONE;
    // The keypad's 7 without NumLock is Home, reported where the main
    // block has its 7; and a function key is no key of the block.
    for (key, at) in [
        (Key::Home, Key::Num7),
        (Key::F13, Key::F13),
        (Key::Space, Key::Q),
    ] {
        let chord = Chord::new(none, key);
        assert_eq!(
            BoundKey::window_at(chord, Some(at)),
            chord.into(),
            "{key:?}"
        );
    }
    // A place outside the block is none.
    let a = Chord::new(none, Key::A);
    assert_eq!(BoundKey::window_at(a, Some(Key::F13)), a.into());
    // `?` says Shift already: at its place alone it would be `/` too.
    let question = Chord::new(none, Key::Questionmark);
    assert_eq!(
        BoundKey::window_at(question, Some(Key::Slash)),
        question.into()
    );
    assert_eq!(BoundKey::parse("?@/"), Some(question.into()));
    assert!(BoundKey::from(question).misplaced("?@/"));
    let side = Chord::side(none, SideButton::Back);
    assert_eq!(BoundKey::window_at(side, Some(Key::Q)), side.into());
}

/// What follows an `@` and means nothing is dropped, and the key
/// before it is read as it would be without: a hand-edited file loses
/// no key to it.
#[test]
fn a_position_that_means_nothing_is_dropped() {
    let f13 = Chord::new(Modifiers::NONE, Key::F13);
    let global = BoundKey::global_at(f13, None);
    for text in [
        "Global+F13@",
        "Global+F13@NoSuchKey",
        "Global+F13@Ctrl+Q",
        "Global+F13@Mouse4",
    ] {
        assert_eq!(BoundKey::parse(text), Some(global), "{text:?}");
        assert!(global.misplaced(text), "{text:?}");
    }
    // Only the last `@` starts the position.
    for text in ["Global+F13@Q@W", "Global+F13@@"] {
        assert_eq!(BoundKey::parse(text), None, "{text:?}");
    }
    // A key outside the typing block is the same key at every place.
    assert_eq!(BoundKey::parse("F13@Q"), Some(BoundKey::from(f13)));
    assert!(BoundKey::from(f13).misplaced("F13@Q"));
    assert!(!BoundKey::from(f13).misplaced("F13"));
    for text in ["@", "@Q", "Global+@Q", "Global@Q"] {
        assert_eq!(BoundKey::parse(text), None, "{text:?}");
    }
    assert_eq!(Chord::parse("F13@Q"), None);
}

/// The mark is free: no key's name or symbol has it, so cutting a
/// chord string at it never cuts a key in two.
#[test]
fn no_key_is_named_with_the_position_mark() {
    for key in Key::ALL {
        for mark in [AT, TOKEN_MARK] {
            assert!(!key.name().contains(mark), "{key:?}");
            assert!(!key.symbol_or_name().contains(mark), "{key:?}");
        }
    }
    assert_eq!(key_named("@"), None);
    assert_eq!(key_named("~"), None);
}

/// A system holds keys, not a mouse's buttons.
#[test]
fn a_side_button_is_no_global_key() {
    let side = Chord::side(Modifiers::NONE, SideButton::Back);
    let global = BoundKey::parse("Global+Mouse4").unwrap();
    assert_eq!(global, BoundKey::global_at(side, None));
    assert_eq!(global.reserved(false), Some(Unbindable::SideButtonGlobal));
    assert_eq!(BoundKey::from(side).reserved(false), None);
    // What no key may be, no global key may be.
    assert_eq!(
        BoundKey::parse("Global+Tab").unwrap().reserved(false),
        Some(Unbindable::Navigation)
    );
    assert_eq!(BoundKey::parse("Global+F13").unwrap().reserved(false), None);
}

#[test]
fn what_names_no_chord_is_refused() {
    for text in [
        "",
        "Ctrl",
        "Ctrl+",
        "Hyper+N",
        "Ctrl++N",
        "Ctrl+Shift",
        "NoSuchKey",
        "+N",
    ] {
        assert_eq!(Chord::parse(text), None, "{text:?}");
    }
}

/// Chords that are one press on this machine are one chord.
#[test]
fn the_same_press_is_the_same_chord() {
    let same = |a: &str, b: &str, is_mac| {
        assert_eq!(
            parse(a).normalised(is_mac),
            parse(b).normalised(is_mac),
            "{a} and {b}"
        );
    };
    same("Shift+?", "?", false);
    same("Ctrl+Shift+Plus", "Ctrl+Plus", false);
    // Away from a Mac the Control key is the command key.
    same("MacCtrl+R", "Ctrl+R", false);
    assert_ne!(
        parse("MacCtrl+R").normalised(true),
        parse("Cmd+R").normalised(true)
    );
    assert_eq!(
        Chord::new(Modifiers::MAC_CMD, Key::M).normalised(true),
        parse("Cmd+M").normalised(true)
    );
    // Shift on a letter is a chord of its own.
    assert_ne!(
        parse("Shift+N").normalised(false),
        parse("N").normalised(false)
    );
}

/// Which chords a focused widget may be owed: those that could type
/// into it or move within it.
#[test]
fn a_chord_types_unless_it_has_a_command_modifier_or_is_a_function_key() {
    let types = |modifiers, key| Chord::new(modifiers, key).types(false);
    assert!(types(Modifiers::NONE, Key::N));
    assert!(types(Modifiers::SHIFT, Key::N));
    assert!(types(Modifiers::NONE, Key::Space));
    assert!(types(Modifiers::NONE, Key::ArrowLeft));
    assert!(types(Modifiers::NONE, Key::Home));
    assert!(!types(Modifiers::COMMAND, Key::N));
    assert!(!types(Modifiers::CTRL, Key::N));
    assert!(!types(Modifiers::MAC_CMD, Key::M));
    assert!(!types(Modifiers::ALT, Key::N));
    assert!(!types(Modifiers::NONE, Key::F1));
    assert!(!types(Modifiers::SHIFT, Key::F11));
    assert!(!types(Modifiers::NONE, Key::F35));
    // Option+N types `˜` on a Mac.
    assert!(Chord::new(Modifiers::ALT, Key::N).types(true));
    assert!(!Chord::new(Modifiers::ALT | Modifiers::COMMAND, Key::N).types(true));
}

#[test]
fn the_reserved_chords_are_refused_with_their_reason() {
    let reserved = |text: &str| parse(text).reserved(false);
    for text in [
        "Esc",
        "Enter",
        "Tab",
        "Shift+Tab",
        "Ctrl+Tab",
        "Ctrl+Alt+Tab",
    ] {
        assert_eq!(reserved(text), Some(Unbindable::Navigation), "{text}");
    }
    for text in [
        "Ctrl+C",
        "Ctrl+X",
        "Ctrl+V",
        "Ctrl+Z",
        "Ctrl+Y",
        "Ctrl+A",
        "Ctrl+Shift+Z",
        "Cmd+c",
        "MacCtrl+C",
    ] {
        assert_eq!(reserved(text), Some(Unbindable::TextEditing), "{text}");
    }
    for text in [
        "C",
        "Shift+A",
        "Ctrl+Alt+C",
        "Ctrl+Enter",
        "Alt+Enter",
        "Space",
        "Home",
        "Left",
        "Ctrl+B",
        "F13",
    ] {
        assert_eq!(reserved(text), None, "{text}");
    }
    // A Mac's Control key is not its command key: Control+A is free.
    assert_eq!(parse("MacCtrl+A").reserved(true), None);
    assert_eq!(parse("Cmd+A").reserved(true), Some(Unbindable::TextEditing));
}
