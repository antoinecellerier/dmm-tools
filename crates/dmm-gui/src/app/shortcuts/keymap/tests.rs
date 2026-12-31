use super::*;
use crate::app::App;
use crate::app::export::ExportFormat;
use crate::app::shortcuts::graph_key_text;
use crate::app::shortcuts::tests::{general_rows, graph_help_rows};
use crate::app::test_support::{headless_frame, key_tap_with};
use crate::app::test_support::{keymap_of, saved_keys};
use crate::graph::{GraphAction, Tool};
use crate::settings::Settings;
use dmm_shared::tr_keys;
use eframe::egui::{self, Key, Modifiers};

/// `shortcut`'s keys in `keymap`, as the settings would write them.
fn keys_of(keymap: &Keymap, shortcut: Shortcut) -> Vec<String> {
    keymap
        .of(shortcut)
        .map(|b| b.chord().written(false))
        .collect()
}

/// Pinned literally: the ids are a file format, and one renamed would
/// drop a user's key without a word.
#[test]
fn action_ids_are_stable_and_unique() {
    // The meter's buttons follow, from the registry
    // (`the_shared_buttons_come_first_under_stable_ids`).
    let ids: Vec<_> = Shortcut::all()
        .filter(|shortcut| !matches!(shortcut, Shortcut::Meter(_)))
        .map(Shortcut::id)
        .collect();
    assert_eq!(
        ids,
        [
            "connect",
            "pause",
            "clear",
            "toggle_recording",
            "export",
            "export_json",
            "export_replay",
            "export_marked_csv",
            "export_marked_json",
            "import",
            "add_marker",
            "add_marker_note",
            "big_meter",
            "settings",
            "always_on_top",
            "decorations",
            "fullscreen",
            "help",
            "minimize",
            "zoom_in",
            "zoom_out",
            "zoom_reset",
            "close",
            "quit",
            "graph_window_shorter",
            "graph_window_longer",
            "graph_scroll_back",
            "graph_scroll_forward",
            "graph_start",
            "graph_live",
            "graph_event_previous",
            "graph_event_next",
            "graph_marker_previous",
            "graph_marker_next",
            "graph_trigger_previous",
            "graph_trigger_next",
            "graph_break_previous",
            "graph_break_next",
            "graph_cursor_a",
            "graph_cursor_b",
            "graph_mean",
            "graph_min_max",
            "graph_histogram",
            "graph_ref",
            "graph_triggers",
            "graph_cursors",
        ]
    );
    for (i, id) in ids.iter().enumerate() {
        assert!(!ids[..i].contains(id), "{id} names two actions");
        assert!(
            id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{id} is not snake_case"
        );
    }
    for shortcut in Shortcut::all() {
        assert_eq!(Shortcut::from_id(shortcut.id()), Some(shortcut));
    }
    assert_eq!(Shortcut::from_id("Connect"), None);
    assert_eq!(Shortcut::from_id("hold"), None);
    assert_eq!(
        Shortcut::from_id("meter:hold").map(Shortcut::id),
        Some("meter:hold")
    );
}

/// `consume_key` lets a press with more held satisfy a pattern asking
/// for less, so the handler tries the binding that asks for more first,
/// and otherwise in table order: the app's bare keys before the graph's.
#[test]
fn the_handler_tries_the_most_specific_binding_first() {
    for keymap in [
        Keymap::defaults(false),
        Keymap::defaults(true),
        keymap_of(&[("clear", &["Ctrl+Shift+R", "Alt+Shift+F13", "P"])]),
    ] {
        assert_eq!(keymap.match_order.len(), keymap.bindings.len());
        let place = |b: &Binding| {
            keymap
                .bindings
                .iter()
                .position(|t| (t.modifiers, t.key) == (b.modifiers, b.key))
        };
        for pair in keymap.match_order.windows(2) {
            let (first, second) = (pair[0].chord(), pair[1].chord());
            assert!(
                first.specificity() >= second.specificity(),
                "{first:?} is tried before {second:?}"
            );
            if first.specificity() == second.specificity() {
                assert!(place(&pair[0]) < place(&pair[1]), "the sort is not stable");
            }
        }
    }
}

/// `Global+` marks a key as global and changes nothing else about it:
/// it is that action's key, and nobody else's.
#[test]
fn a_global_key_is_one_of_the_actions_keys() {
    let keymap = keymap_of(&[
        ("toggle_recording", &["Ctrl+R", "Global+F13"]),
        ("add_marker", &["Global+F13", "Global+Mouse4", "N"]),
    ]);
    let f13 = Chord::new(Modifiers::NONE, Key::F13);
    assert_eq!(
        keys_of(&keymap, Shortcut::ToggleRecording),
        ["Ctrl+R", "F13"]
    );
    assert_eq!(keymap.holder(f13), Some(Shortcut::ToggleRecording));
    assert!(keymap.is_global(f13));
    assert!(!keymap.is_global(Chord::new(Modifiers::COMMAND, Key::R)));
    assert_eq!(
        keymap.global_keys().collect::<Vec<_>>(),
        [(Shortcut::ToggleRecording, f13)]
    );
    let written: Vec<_> = keymap
        .bound_keys(Shortcut::ToggleRecording)
        .iter()
        .map(|key| key.written(false))
        .collect();
    assert_eq!(written, ["Ctrl+R", "Global+F13"]);
    // The second action is left without the key the first has, and
    // without the side button, which is no key to hold.
    assert_eq!(keys_of(&keymap, Shortcut::AddMarker), ["N"]);
    assert!(Keymap::defaults(false).global_keys().next().is_none());
}

/// The place after `@` is kept with its global key and is no part of
/// which key that is: the chord alone says whose it is.
#[test]
fn a_global_keys_position_is_kept_beside_its_chord() {
    let keymap = keymap_of(&[
        ("toggle_recording", &["Global+Ctrl+Alt+A@Q", "Global+F13"]),
        (
            "add_marker",
            &["Global+Ctrl+Alt+A@W", "N@Q", "Global+F14@Nowhere"],
        ),
    ]);
    let a = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::A);
    let f13 = Chord::new(Modifiers::NONE, Key::F13);
    let f14 = Chord::new(Modifiers::NONE, Key::F14);
    let n = Chord::new(Modifiers::NONE, Key::N);
    assert_eq!(keymap.holder(a), Some(Shortcut::ToggleRecording));
    assert_eq!(keymap.position(a), Some(Key::Q));
    assert_eq!(keymap.position(f13), None);
    let written = |shortcut| -> Vec<_> {
        let keys = keymap.bound_keys(shortcut);
        keys.iter().map(|key| key.written(false)).collect()
    };
    assert_eq!(
        written(Shortcut::ToggleRecording),
        ["Global+Ctrl+Alt+A@Q", "Global+F13"]
    );
    // The same chord at another place is the same key, and stays the
    // first action's. A key of the window's keeps its place too. What
    // follows an `@` and means nothing costs no key: it is dropped and
    // the key is read without it.
    assert_eq!(written(Shortcut::AddMarker), ["N@Q", "Global+F14"]);
    assert!(!keymap.is_global(n) && keymap.is_global(f14));
    assert_eq!(keymap.position(n), Some(Key::Q));
    assert_eq!(keymap.bound(n), BoundKey::window_at(n, Some(Key::Q)));
    assert_eq!(keymap.position(f14), None);
    assert_eq!(
        keymap.global_keys().collect::<Vec<_>>(),
        [
            (Shortcut::ToggleRecording, a),
            (Shortcut::ToggleRecording, f13),
            (Shortcut::AddMarker, f14)
        ]
    );
}

#[test]
fn a_saved_entry_replaces_the_default_keys() {
    let keymap = keymap_of(&[("add_marker", &["F13", "Ctrl+Shift+M"])]);
    assert_eq!(
        keys_of(&keymap, Shortcut::AddMarker),
        ["F13", "Ctrl+Shift+M"]
    );
    // N is nobody's now, and the other actions keep their defaults.
    assert_eq!(
        keymap.holder(Chord::new(Modifiers::NONE, Key::N)),
        None,
        "the default key outlived its replacement"
    );
    assert_eq!(keys_of(&keymap, Shortcut::AddMarkerAndNote), ["Ctrl+N"]);
    assert_eq!(keys_of(&keymap, Shortcut::ToggleHelp), ["?", "F1"]);
    assert_eq!(
        keymap.holder(Chord::new(Modifiers::NONE, Key::F13)),
        Some(Shortcut::AddMarker)
    );
}

/// An empty list leaves the action without a key: its hover drops the
/// key, and its row of the help shows a dash.
#[test]
fn an_empty_list_unbinds_the_action() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let keymap = keymap_of(&[("connect", &[]), ("graph_mean", &[]), ("graph_start", &[])]);
    assert_eq!(keys_of(&keymap, Shortcut::ConnectToggle), [""; 0]);
    assert_eq!(keymap.holder(Chord::new(Modifiers::COMMAND, Key::O)), None);

    let keys = keymap.keys(Shortcut::ConnectToggle, &ctx, &l10n);
    assert_eq!(keys, "");
    assert_eq!(
        tr_keys!(l10n, "top-bar-connect.hover", keys = &keys),
        "Connect to the meter"
    );
    let general: Vec<_> = general_rows(&keymap, &ctx, &l10n, false, false)
        .map(|(key, action, _)| (key, action.into_owned()))
        .collect();
    assert_eq!(
        general[0],
        ("(no key)".to_owned(), "Connect / Disconnect".to_owned())
    );
    assert_eq!(general[1].0, "Space");

    let graph: Vec<_> = graph_help_rows(&keymap, &ctx, &l10n)
        .map(|(key, _, _)| key)
        .collect();
    assert_eq!(
        graph[..9],
        [
            "[ / ]",
            "Left / Right",
            "(no key)",
            "End",
            "Ctrl+Left",
            "Ctrl+Right",
            "Shift+Left",
            "Shift+Right",
            "(no key)"
        ]
    );
    let text = graph_key_text(&keymap, &ctx, &l10n);
    assert_eq!(
        tr_keys!(
            l10n,
            "graph-mean.hover",
            keys = text.of(GraphAction::Toggle(Tool::Mean))
        ),
        "Draw a horizontal line at the mean of visible samples"
    );
}

/// The help lists every key of an action; a hover names the first.
#[test]
fn the_help_lists_every_key_and_a_hover_the_first() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let keymap = keymap_of(&[
        ("pause", &["Space", "F14", "Ctrl+["]),
        ("graph_window_shorter", &["[", ","]),
        ("graph_window_longer", &[]),
    ]);
    assert_eq!(keymap.keys(Shortcut::TogglePause, &ctx, &l10n), "Space");
    let general: Vec<_> = general_rows(&keymap, &ctx, &l10n, false, false)
        .map(|(key, _, _)| key)
        .collect();
    // A key with a modifier is printed as the keyboard prints it too.
    assert_eq!(general[1], "Space / F14 / Ctrl+[");
    let graph: Vec<_> = graph_help_rows(&keymap, &ctx, &l10n)
        .map(|(key, _, _)| key)
        .collect();
    assert_eq!(graph[0], "[ / , / (no key)");
    // The pair's hover names the keys there are.
    let text = graph_key_text(&keymap, &ctx, &l10n);
    assert_eq!(
        text.pair(GraphAction::WindowShorter, GraphAction::WindowLonger),
        "["
    );
}

/// The keys of zoom, close, quit and minimise are not the file's to
/// change, and nobody else's to take.
#[test]
fn an_entry_for_a_fixed_action_is_ignored() {
    let keymap = keymap_of(&[
        ("quit", &["F12"]),
        ("zoom_in", &[]),
        ("close", &["Ctrl+K"]),
        (
            "pause",
            &[
                "Ctrl+W",
                "Ctrl+Q",
                "Ctrl+=",
                "Ctrl+Shift+Plus",
                "Ctrl+0",
                "F9",
            ],
        ),
    ]);
    assert_eq!(keys_of(&keymap, Shortcut::Quit), ["Ctrl+Q"]);
    assert_eq!(keys_of(&keymap, Shortcut::ZoomIn), ["Ctrl+Plus", "Ctrl+="]);
    assert_eq!(keys_of(&keymap, Shortcut::Close), ["Ctrl+W"]);
    assert_eq!(keys_of(&keymap, Shortcut::TogglePause), ["F9"]);
    assert_eq!(
        keymap.unbindable(Chord::new(Modifiers::COMMAND, Key::W).into()),
        Some(Unbindable::Fixed(Shortcut::Close))
    );
    assert_eq!(
        keymap.unbindable(Chord::new(Modifiers::COMMAND, Key::Minus).into()),
        Some(Unbindable::Fixed(Shortcut::ZoomOut))
    );
    // Minimise has its key on a Mac only.
    let cmd_m = Chord::new(Modifiers::COMMAND, Key::M);
    assert_eq!(keymap.unbindable(cmd_m.into()), None);
    assert_eq!(
        Keymap::defaults(true).unbindable(cmd_m.into()),
        Some(Unbindable::Fixed(Shortcut::Minimize))
    );
    for shortcut in Shortcut::all() {
        assert_eq!(
            shortcut.is_fixed(),
            [
                "zoom_in",
                "zoom_out",
                "zoom_reset",
                "close",
                "quit",
                "minimize"
            ]
            .contains(&shortcut.id())
        );
    }
}

/// A reserved key, or text that names none, is skipped; the entry's
/// other keys still apply.
#[test]
fn a_reserved_or_unreadable_key_is_skipped() {
    let keymap = keymap_of(&[(
        "add_marker",
        &[
            "Esc",
            "Shift+Tab",
            "Enter",
            "Ctrl+C",
            "Ctrl+Shift+Z",
            "Hyper+N",
            "",
            "F13",
        ],
    )]);
    assert_eq!(keys_of(&keymap, Shortcut::AddMarker), ["F13"]);
    assert_eq!(
        keymap.unbindable(Chord::new(Modifiers::SHIFT, Key::Tab).into()),
        Some(Unbindable::Navigation)
    );
    assert_eq!(
        keymap.unbindable(Chord::new(Modifiers::COMMAND, Key::V).into()),
        Some(Unbindable::TextEditing)
    );
    assert_eq!(
        keymap.unbindable(Chord::new(Modifiers::NONE, Key::F13).into()),
        None,
        "a key an action already has may still be bound: it moves"
    );
}

/// Settings' key is Ctrl+, until the file gives it others, a comma
/// included: the last `+` is the one between modifiers and key.
#[test]
fn the_settings_key_is_ctrl_comma_and_can_move() {
    assert_eq!(
        keys_of(&Keymap::defaults(false), Shortcut::ToggleSettings),
        ["Ctrl+,"]
    );
    let moved = keymap_of(&[("settings", &["F7", "Ctrl+Shift+,"])]);
    assert_eq!(
        keys_of(&moved, Shortcut::ToggleSettings),
        ["F7", "Ctrl+Shift+,"]
    );
}

/// A key saved for an action is that action's, whichever action had it
/// by default and wherever the two sit in the table: the user moved it.
#[test]
fn a_saved_key_beats_another_actions_default() {
    // Pause's row comes before Add marker's, the mean line's after:
    // either takes N from the marker.
    for (id, shortcut) in [
        ("pause", Shortcut::TogglePause),
        (
            "graph_mean",
            Shortcut::Graph(GraphAction::Toggle(Tool::Mean)),
        ),
    ] {
        let moved = keymap_of(&[(id, &["N", "F7"])]);
        assert_eq!(keys_of(&moved, shortcut), ["N", "F7"], "{id}");
        assert_eq!(keys_of(&moved, Shortcut::AddMarker), [""; 0], "{id}");
        assert_eq!(
            moved.holder(Chord::new(Modifiers::NONE, Key::N)),
            Some(shortcut)
        );
    }
    // Under another spelling of the same press too.
    let spelled = keymap_of(&[("graph_cursors", &["Shift+?"])]);
    assert_eq!(keys_of(&spelled, Shortcut::ToggleHelp), ["F1"]);
    // The rows keep the table's order: labels and ties depend on it.
    let moved = keymap_of(&[("graph_mean", &["Ctrl+O"])]);
    let order: Vec<_> = moved.bindings.iter().map(|b| b.shortcut).collect();
    let defaults: Vec<_> = Keymap::defaults(false)
        .bindings
        .iter()
        .map(|b| b.shortcut)
        .filter(|s| *s != Shortcut::ConnectToggle)
        .collect();
    assert_eq!(order, defaults);
}

/// A key saved for two actions goes to the one the table has first,
/// under whatever spelling the second asks for it.
#[test]
fn a_key_saved_twice_goes_to_the_first_in_table_order() {
    let both = keymap_of(&[
        ("clear", &["Shift+?", "F8", "f8"]),
        ("help", &["?", "F1"]),
        ("import", &["MacCtrl+L", "F8"]),
    ]);
    assert_eq!(keys_of(&both, Shortcut::ClearSession), ["?", "F8"]);
    assert_eq!(keys_of(&both, Shortcut::ToggleHelp), ["F1"]);
    // Ctrl+L was Clear's default, which its entry gave up.
    assert_eq!(keys_of(&both, Shortcut::ImportFile), ["Ctrl+L"]);
}

/// An entry under an id that names no action here stays in the file as
/// it was — a later build's, or a button no meter of this one has — and
/// changes no key.
#[test]
fn an_unknown_action_is_kept_and_ignored() {
    let json = r#"{"keybindings":{"meter:no_such_key":["F13"],"no_such_action":["Ctrl+O","junk"],"pause":["F14"]}}"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    let keymap = Keymap::new(&settings.keybindings, false);
    assert_eq!(keys_of(&keymap, Shortcut::TogglePause), ["F14"]);
    assert_eq!(keys_of(&keymap, Shortcut::ConnectToggle), ["Ctrl+O"]);
    assert_eq!(keymap.holder(Chord::new(Modifiers::NONE, Key::F13)), None);

    let written = serde_json::to_string(&settings).unwrap();
    let back: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        back["keybindings"],
        serde_json::json!({
            "meter:no_such_key": ["F13"],
            "no_such_action": ["Ctrl+O", "junk"],
            "pause": ["F14"],
        })
    );
}

/// A meter button's keys are read from the file and written back as
/// they were, under `meter:` and the command; with no default row,
/// they follow the table's.
#[test]
fn a_meter_buttons_keys_round_trip_through_the_settings() {
    let json = r#"{"keybindings":{"meter:hold":["F13","Ctrl+Shift+H"],"meter:save":["F14"],"meter:rel":[]}}"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    let keymap = Keymap::new(&settings.keybindings, false);
    let meter = |id| Shortcut::from_id(id).unwrap();
    assert_eq!(
        keys_of(&keymap, meter("meter:hold")),
        ["F13", "Ctrl+Shift+H"]
    );
    assert_eq!(keys_of(&keymap, meter("meter:save")), ["F14"]);
    assert_eq!(keys_of(&keymap, meter("meter:rel")), [""; 0]);
    assert_eq!(
        keymap.holder(Chord::new(Modifiers::NONE, Key::F13)),
        Some(meter("meter:hold"))
    );
    // After every default row, and tried as its chord asks.
    let defaults = Keymap::defaults(false).bindings.len();
    assert_eq!(keymap.bindings.len(), defaults + 3);
    assert!(
        keymap.bindings[defaults..]
            .iter()
            .all(|b| matches!(b.shortcut, Shortcut::Meter(_)))
    );
    assert_eq!(keymap.match_order.len(), keymap.bindings.len());

    let written = serde_json::to_string(&settings).unwrap();
    let back: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        back["keybindings"],
        serde_json::json!({
            "meter:hold": ["F13", "Ctrl+Shift+H"],
            "meter:rel": [],
            "meter:save": ["F14"],
        })
    );
}

/// A meter button's key follows the rules of any saved key: it takes a
/// default from the action that had it, gives way to an action of the
/// table's saved on the same key, and may not be a reserved or fixed
/// one.
#[test]
fn a_meter_buttons_key_follows_the_saved_key_rules() {
    let hold = Shortcut::from_id("meter:hold").unwrap();
    let rel = Shortcut::from_id("meter:rel").unwrap();
    let keymap = keymap_of(&[
        ("meter:hold", &["N", "F13", "Ctrl+Q", "Esc", "F15"]),
        ("meter:rel", &["F15", "F16"]),
        ("pause", &["F13"]),
    ]);
    assert_eq!(keys_of(&keymap, Shortcut::AddMarker), [""; 0]);
    assert_eq!(keys_of(&keymap, Shortcut::TogglePause), ["F13"]);
    assert_eq!(keys_of(&keymap, hold), ["N", "F15"]);
    // Between two buttons, the one the row draws first.
    assert_eq!(keys_of(&keymap, rel), ["F16"]);
}

/// What holds the keyboard while a key is pressed.
#[derive(Clone, Copy)]
enum Focused {
    Nothing,
    Button,
    TextField,
}

/// An app with `entries` saved, connected so that pause and the
/// recording answer their keys.
fn app_with(entries: &[(&str, &[&str])]) -> App {
    let mut app = crate::app::test_support::connected_app(&[], "V");
    app.settings.keybindings = saved_keys(entries);
    app
}

/// Press `key` in `app` with `focused` holding the keyboard: two frames
/// for the focus to settle, then the press.
fn press(app: &mut App, focused: Focused, modifiers: Modifiers, key: Key) {
    let ctx = crate::app::styled_context();
    let mut text = String::new();
    for events in [vec![], vec![], key_tap_with(key, modifiers)] {
        headless_frame(&ctx, None, None, events, |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
            let button = ui.button("a button");
            let field = ui.add(
                egui::TextEdit::singleline(&mut text).id(egui::Id::unique("keymap_test_field")),
            );
            match focused {
                Focused::Nothing => {}
                Focused::Button => button.request_focus(),
                Focused::TextField => field.request_focus(),
            }
        });
    }
}

/// With Shift held an arrow steps through the markers and scrolls
/// nothing; the bare arrow still scrolls, and a focused widget keeps
/// both.
#[test]
fn shift_and_an_arrow_is_the_marker_keys_press() {
    let mut app = app_with(&[]);
    let mut presses = |focused, modifiers| {
        app.graph.forget_presses();
        press(&mut app, focused, modifiers, Key::ArrowLeft);
        app.graph.presses().to_vec()
    };
    assert_eq!(
        presses(Focused::Nothing, Modifiers::SHIFT),
        [GraphAction::PreviousMarker]
    );
    assert_eq!(
        presses(Focused::Nothing, Modifiers::NONE),
        [GraphAction::ScrollBack]
    );
    assert_eq!(presses(Focused::Button, Modifiers::SHIFT), []);
}

/// With Ctrl held an arrow steps to the next thing the graph draws.
/// A text field keeps the chord, which moves its caret by a word; a
/// focused button has no use for it.
#[test]
fn ctrl_and_an_arrow_is_the_event_keys_press_outside_a_text_field() {
    let mut app = app_with(&[]);
    let mut presses = |focused| {
        app.graph.forget_presses();
        press(&mut app, focused, Modifiers::COMMAND, Key::ArrowRight);
        app.graph.presses().to_vec()
    };
    assert_eq!(presses(Focused::Nothing), [GraphAction::NextEvent]);
    assert_eq!(presses(Focused::Button), [GraphAction::NextEvent]);
    assert_eq!(presses(Focused::TextField), []);
}

/// A prompt's focused button holds no letter back, so the graph's keys
/// are kept from the graph under it by the prompt itself.
#[test]
fn a_graph_key_does_not_reach_past_a_prompt() {
    let mut app = app_with(&[]);
    let ctx = crate::app::styled_context();
    for events in [vec![], vec![], key_tap_with(Key::M, Modifiers::NONE)] {
        headless_frame(&ctx, None, None, events, |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
            egui::Modal::new(egui::Id::unique("keymap_test_prompt")).show(ui.ctx(), |ui| {
                ui.button("a prompt's button").request_focus();
            });
        });
    }
    assert_eq!(app.graph.presses(), []);
    press(&mut app, Focused::Button, Modifiers::NONE, Key::M);
    assert_eq!(app.graph.presses(), [GraphAction::Toggle(Tool::Mean)]);
}

/// A graph action with no default key takes the key the settings give
/// it, and none before.
#[test]
fn a_keyless_graph_action_takes_a_saved_key() {
    let mut app = app_with(&[]);
    assert!(
        app.keymap
            .of(Shortcut::Graph(GraphAction::NextTrigger))
            .next()
            .is_none()
    );
    app.settings.keybindings = saved_keys(&[("graph_trigger_next", &["J"])]);
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::J);
    assert_eq!(app.graph.presses(), [GraphAction::NextTrigger]);
}

/// One press saves one file: the repeats of a held key ask for no
/// second export. With nothing buffered no save dialog opens, and the
/// toast that says so is what a press leaves.
#[test]
fn a_held_export_key_exports_once() {
    let ctx = crate::app::styled_context();
    let mut app = app_with(&[]);
    // The key goes down and stays down: egui calls a press of a key
    // that is down already a repeat.
    let down: Vec<_> = key_tap_with(Key::E, Modifiers::COMMAND)
        .into_iter()
        .filter(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
        .collect();
    let toasts = [(), ()].map(|()| {
        app.toasts.clear();
        headless_frame(&ctx, None, None, down.clone(), |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
        });
        app.toasts.messages().join("|")
    });
    assert_eq!(toasts[0], "Nothing to export — no readings yet");
    assert_eq!(toasts[1], "", "the repeat exported");
}

/// Each export answers the key the settings give it.
#[test]
fn every_export_takes_a_key_of_its_own() {
    let ids = [
        "export",
        "export_json",
        "export_replay",
        "export_marked_csv",
        "export_marked_json",
    ];
    let saved: BTreeMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.to_string(), vec![format!("F{}", 13 + i)]))
        .collect();
    let keymap = Keymap::new(&saved, false);
    let keys = [Key::F13, Key::F14, Key::F15, Key::F16, Key::F17];
    for (key, format) in keys.into_iter().zip(ExportFormat::ALL) {
        assert_eq!(
            keymap.holder(Chord::new(Modifiers::NONE, key)),
            Some(Shortcut::Export(format))
        );
    }
}

/// A press exports what its action names. With a reading of the mock's
/// buffered and no marker, the replay and the marked readings each say
/// why there is nothing to save, so no save dialog opens.
#[test]
fn an_export_key_asks_for_its_own_file() {
    let mut app = app_with(&[
        ("export_replay", &["F13"]),
        ("export_marked_csv", &["F14"]),
        ("export_marked_json", &["F15"]),
    ]);
    let reading = app.last_measurement.clone().expect("a reading");
    app.capture.recording.push(&reading, 0);
    for (key, why) in [
        (
            Key::F13,
            "The mock has no wire format to export; connect a real meter",
        ),
        (
            Key::F14,
            "No marked readings to export; mark a reading first",
        ),
        (
            Key::F15,
            "No marked readings to export; mark a reading first",
        ),
    ] {
        app.toasts.clear();
        press(&mut app, Focused::Nothing, Modifiers::NONE, key);
        assert_eq!(app.toasts.messages(), [why], "{key:?}");
    }
}

/// The table follows the settings from the next key on, with no call
/// but the change itself.
#[test]
fn a_change_to_the_settings_is_in_force_at_the_next_key() {
    let mut app = app_with(&[]);
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::P);
    assert!(!app.connection.paused);
    app.settings.keybindings = saved_keys(&[("pause", &["P"])]);
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::P);
    assert!(app.connection.paused, "P did not pause once bound");
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::Space);
    assert!(app.connection.paused, "Space still answers for pause");
    app.settings.keybindings.clear();
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::Space);
    assert!(!app.connection.paused, "the default did not come back");
}

/// A user's `Ctrl+Shift+R` on one action and the default `Ctrl+R` on
/// another: each press reaches its own, as the lesser pattern would
/// match both.
#[test]
fn a_saved_chord_with_more_modifiers_wins_its_press() {
    let mut app = app_with(&[("pause", &["Ctrl+Shift+R"])]);
    let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    press(&mut app, Focused::Nothing, ctrl_shift, Key::R);
    assert!(app.connection.paused, "Ctrl+Shift+R did not pause");
    assert!(
        !app.capture.recording.is_active(),
        "Ctrl+Shift+R also recorded"
    );
    press(&mut app, Focused::Nothing, Modifiers::COMMAND, Key::R);
    assert!(app.connection.paused, "Ctrl+R reached pause");
}

/// A bare letter a user binds types into a text field as any letter
/// does, and fires everywhere else.
#[test]
fn a_saved_bare_letter_stays_out_of_a_text_field() {
    let bound: &[(&str, &[&str])] = &[("toggle_recording", &["P"]), ("pause", &["Shift+P"])];
    let mut app = app_with(bound);
    press(&mut app, Focused::TextField, Modifiers::NONE, Key::P);
    assert!(
        !app.capture.recording.is_active(),
        "P recorded from a text field"
    );
    press(&mut app, Focused::TextField, Modifiers::SHIFT, Key::P);
    assert!(!app.connection.paused, "Shift+P paused from a text field");
    // A button has no use for a letter.
    press(&mut app, Focused::Button, Modifiers::NONE, Key::P);
    assert!(app.capture.recording.is_active(), "P did not record");
    // A meter button's letter is a text field's too: nothing is said
    // of a press that was typing.
    let mut app = app_with(&[("meter:hold", &["H"])]);
    press(&mut app, Focused::TextField, Modifiers::NONE, Key::H);
    assert!(app.toasts.latest().is_none(), "H pressed HOLD from a field");
    press(&mut app, Focused::Button, Modifiers::NONE, Key::H);
    assert!(app.toasts.latest().is_some(), "H did not reach HOLD");
    let mut app = app_with(bound);
    press(&mut app, Focused::Button, Modifiers::NONE, Key::P);
    // Pause is the focused widget's while it types, as Space is.
    press(&mut app, Focused::Button, Modifiers::SHIFT, Key::P);
    assert!(!app.connection.paused, "Shift+P took a button's key");
    press(&mut app, Focused::Nothing, Modifiers::SHIFT, Key::P);
    assert!(app.connection.paused, "Shift+P did not pause");
}

/// A function key types nothing, so a pedal on F13 marks whatever has
/// the keyboard — but still not past a modal.
#[test]
fn a_saved_function_key_fires_whatever_has_focus_but_not_past_a_modal() {
    let bound: &[(&str, &[&str])] = &[("add_marker", &["F13"])];
    // With no reading the graph holds, the marker key answers with a
    // toast.
    let asked = |app: &App| app.toasts.latest().is_some();
    for focused in [Focused::Nothing, Focused::Button, Focused::TextField] {
        let mut app = app_with(bound);
        press(&mut app, focused, Modifiers::NONE, Key::F13);
        assert!(asked(&app), "F13 placed no marker");
    }
    // The key it replaced is no longer the marker's.
    let mut app = app_with(bound);
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::N);
    assert!(!asked(&app), "N still places a marker");

    app.shortcut_help.open = true;
    press(&mut app, Focused::Nothing, Modifiers::NONE, Key::F13);
    assert!(!asked(&app), "F13 reached past the help");
}

/// While the help is open its scroll keys are its own, whichever
/// action a user gave them to and with Shift held or not; with Ctrl
/// the press was never the help's.
#[test]
fn the_open_help_keeps_its_scroll_keys_from_saved_bindings() {
    let bound: &[(&str, &[&str])] = &[
        ("pause", &["PageDown", "Shift+Home"]),
        ("toggle_recording", &["Ctrl+End"]),
    ];
    let frame = |app: &mut App, modifiers, key| {
        let ctx = crate::app::styled_context();
        headless_frame(&ctx, None, None, key_tap_with(key, modifiers), |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
            app.handle_shortcut_help_keys(ui.ctx());
        });
    };
    let mut app = app_with(bound);
    frame(&mut app, Modifiers::NONE, Key::PageDown);
    assert!(app.connection.paused, "PageDown did not pause");
    frame(&mut app, Modifiers::SHIFT, Key::Home);
    assert!(!app.connection.paused, "Shift+Home did not resume");

    app.shortcut_help.open = true;
    frame(&mut app, Modifiers::NONE, Key::PageDown);
    assert!(!app.connection.paused, "PageDown paused behind the help");
    assert_eq!(app.shortcut_help.scroll, crate::app::HelpScroll::Page(1.0));
    frame(&mut app, Modifiers::SHIFT, Key::Home);
    assert!(!app.connection.paused, "Shift+Home paused behind the help");
    assert_eq!(app.shortcut_help.scroll, crate::app::HelpScroll::Top);
    frame(&mut app, Modifiers::COMMAND, Key::End);
    assert!(
        app.capture.recording.is_active(),
        "Ctrl+End is not the help's"
    );
}
