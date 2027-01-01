use super::places::Printed;
use super::table::MAC_FULLSCREEN;
use super::*;
use crate::app::test_support::headless_frame;
use crate::graph::Tool;

/// Rows are rendered per OS, so the tests that pin their text say which
/// OS they are pinning. `Nix` is the `Ctrl` rendering — the one the docs
/// and the literal list below describe.
/// The default keys of the machines [`crate::app::styled_context`] stands
/// for: it sets `OperatingSystem::Nix`.
fn nix_keys() -> &'static Keymap {
    static KEYS: std::sync::LazyLock<Keymap> = std::sync::LazyLock::new(|| Keymap::defaults(false));
    &KEYS
}

/// The "General" grid of the help.
pub(super) fn general_rows<'a>(
    keymap: &'a Keymap,
    ctx: &'a egui::Context,
    l10n: &'a Localizer,
    on_wayland: bool,
    android: bool,
) -> impl Iterator<Item = (String, Cow<'a, str>, bool)> + 'a {
    help_rows(keymap, ctx, l10n, Section::General, on_wayland, android)
}

/// Every graph row of the help, grid after grid.
pub(super) fn graph_help_rows<'a>(
    keymap: &'a Keymap,
    ctx: &'a egui::Context,
    l10n: &'a Localizer,
) -> impl Iterator<Item = (String, Cow<'a, str>, bool)> + 'a {
    [Section::GraphNavigation, Section::GraphOverlays]
        .into_iter()
        .flat_map(move |section| help_rows(keymap, ctx, l10n, section, false, false))
}

/// A tool that `view_state.rs` leaves out would be lost with every export.
#[test]
fn an_export_brings_every_tool_back() {
    let tools = Shortcut::all().filter_map(|shortcut| match shortcut {
        Shortcut::Graph(GraphAction::Toggle(tool)) => Some(tool),
        _ => None,
    });
    let start = std::time::Instant::now();
    let graph = || {
        let mut graph = crate::graph::Graph::new();
        graph.push(1.0, start, "DC V", "V", None);
        graph
    };
    // The Triggers' key acts only with the reference lines, which come
    // before it.
    let (mut saved, fresh) = (graph(), graph());
    let tools: Vec<Tool> = tools.collect();
    for tool in &tools {
        saved.switch(*tool);
        assert_ne!(saved.has_on(*tool), fresh.has_on(*tool), "{tool:?}");
    }
    let mut back = graph();
    back.apply_view_state(&saved.view_state(start), start);
    for tool in tools {
        assert_eq!(back.has_on(tool), saved.has_on(tool), "{tool:?}");
    }
}

/// The table is walked in order and the first match wins, so a key bound
/// twice on one machine gives the second binding no way to fire. The two
/// fullscreen bindings are the case this has to allow: same key combo is
/// what is forbidden, and those two differ in both.
#[test]
fn no_key_is_bound_twice_on_one_os() {
    for is_mac in [false, true] {
        let mut seen = Vec::new();
        for chord in Shortcut::all().flat_map(|s| s.default_chords(is_mac)) {
            assert!(
                !seen.contains(&chord),
                "{chord:?} is bound twice with is_mac = {is_mac}"
            );
            seen.push(chord);
        }
    }
}

/// Pinned literally: the grid is user-facing text, and it used to be a
/// literal list in `show_shortcut_help`.
#[test]
fn help_rows_are_the_documented_general_rows() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let rows: Vec<_> = general_rows(nix_keys(), &ctx, &l10n, false, false).collect();
    assert_eq!(
        rows.iter()
            .map(|(key, action, _)| (key.as_str(), action.as_ref()))
            .collect::<Vec<_>>(),
        vec![
            ("Ctrl+O", "Connect / Disconnect"),
            ("Space", "Pause / Resume"),
            ("Ctrl+L", "Clear graph & statistics"),
            ("Ctrl+R", "Toggle recording"),
            ("Ctrl+E", "Export CSV\u{2026}"),
            ("Ctrl+I", "Import a file\u{2026}"),
            ("N", "Add a marker at the reading on screen"),
            ("Ctrl+N", "Add a marker and write its note"),
            ("Ctrl+B", "Cycle big meter (off / full / minimal)"),
            ("Ctrl+,", "Show or hide settings"),
            ("Ctrl+T", "Toggle always on top"),
            ("Ctrl+D", "Toggle window decorations"),
            ("F11", "Toggle fullscreen"),
            ("Ctrl+Plus/Minus", "Zoom in / out"),
            ("Ctrl+0", "Reset zoom to 100%"),
            ("Esc / Ctrl+W", "Close this help"),
            ("Ctrl+Q / Ctrl+W", "Quit"),
        ]
    );
}

/// An export with no default key is listed once it has a key, beside the
/// CSV's; the CSV's row stays when its key is taken away, and says so.
#[test]
fn the_help_lists_an_export_once_it_has_a_key() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let saved = [
        ("export", vec![]),
        ("export_marked_csv", vec!["Ctrl+M".into()]),
    ]
    .map(|(id, keys): (&str, Vec<String>)| (id.to_owned(), keys))
    .into();
    let keymap = Keymap::new(&saved, false);
    let rows: Vec<_> = general_rows(&keymap, &ctx, &l10n, false, false)
        .filter(|(_, action, _)| action.starts_with("Export"))
        .map(|(key, action, _)| (key, action.into_owned()))
        .collect();
    assert_eq!(
        rows,
        [
            ("(no key)", "Export CSV\u{2026}"),
            ("Ctrl+M", "Export marked readings, CSV\u{2026}"),
        ]
        .map(|(key, action)| (key.to_owned(), action.to_owned()))
    );
}

/// The Graph grid, pinned as the General one is: these rows were
/// literals in `shortcuts/help.rs`.
#[test]
fn graph_help_rows_are_the_documented_graph_rows() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let rows: Vec<_> = graph_help_rows(nix_keys(), &ctx, &l10n).collect();
    assert!(rows.iter().all(|(_, _, inert)| !inert));
    assert_eq!(
        rows.iter()
            .map(|(key, action, _)| (key.as_str(), action.as_ref()))
            .collect::<Vec<_>>(),
        vec![
            ("[ / ]", "Shorter / longer time window"),
            ("Left / Right", "Scroll view"),
            ("Home", "Jump to start"),
            ("End", "Jump to live"),
            ("Ctrl+Left", "Previous event"),
            ("Ctrl+Right", "Next event"),
            ("Shift+Left", "Previous marker"),
            ("Shift+Right", "Next marker"),
            ("M", "Toggle the mean line"),
            ("X", "Toggle the min/max band"),
            ("H", "Toggle the histogram"),
            ("R", "Toggle reference lines, and type the values"),
            ("T", "Toggle trigger markers (with Ref on)"),
            ("C", "Toggle cursors"),
        ]
    );
}

/// The keys a graph hover names keep their symbols — `[`, not
/// "OpenBracket" — and are the table's.
#[test]
fn graph_hovers_write_keys_as_symbols() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let keys = graph_key_text(nix_keys(), &ctx, &l10n);
    let cycle = keys.pair(GraphAction::WindowShorter, GraphAction::WindowLonger);
    let window = dmm_shared::tr_keys!(l10n, "graph-window.hover", keys = &cycle, window = "10s");
    assert_eq!(window, "Show the last 10s of samples ([ / ])");
    let live = dmm_shared::tr_keys!(
        l10n,
        "graph-live.hover",
        keys = keys.of(GraphAction::JumpToLive)
    );
    assert_eq!(
        live,
        "Auto-follow the newest samples — off while panning (End)"
    );
    let mean = dmm_shared::tr_keys!(
        l10n,
        "graph-mean.hover",
        keys = keys.of(GraphAction::Toggle(Tool::Mean))
    );
    assert_eq!(
        mean,
        "Draw a horizontal line at the mean of visible samples (M)"
    );
}

/// On macOS egui draws a bare arrow as a glyph; the graph's rows name
/// it, as they always have.
#[test]
fn graph_keys_read_the_same_on_macos() {
    let l10n = crate::l10n::english();
    let ctx = crate::app::styled_context();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let mut rows = Vec::new();
    headless_frame(&ctx, None, None, vec![], |ui| {
        rows = graph_help_rows(&Keymap::defaults(true), ui.ctx(), &l10n)
            .map(|(key, _, _)| key)
            .collect();
    });
    assert_eq!(
        rows,
        [
            "[ / ]",
            "Left / Right",
            "Home",
            "End",
            "Cmd+Left",
            "Cmd+Right",
            "Shift+Left",
            "Shift+Right",
            "M",
            "X",
            "H",
            "R",
            "T",
            "C"
        ]
    );
}

/// `consume_key` lets a press with more held satisfy a pattern asking
/// for less, so the handler has to try the binding that asks for more
/// first, wherever the table has it.
#[test]
fn the_more_specific_binding_is_tried_first() {
    let specificity = |modifiers| Chord::new(modifiers, Key::R).specificity();
    let ctrl = specificity(Modifiers::COMMAND);
    assert!(specificity(Modifiers::NONE) < specificity(Modifiers::SHIFT));
    assert!(specificity(Modifiers::NONE) < ctrl);
    assert!(ctrl < specificity(Modifiers::COMMAND | Modifiers::SHIFT));
    assert!(ctrl < specificity(Modifiers::COMMAND | Modifiers::ALT));
    // A ⌘ press satisfies both: the pattern that pins Ctrl goes first.
    assert!(ctrl < specificity(Modifiers::MAC_CMD));
    assert!(specificity(Modifiers::MAC_CMD) < specificity(MAC_FULLSCREEN));
}

/// A press the binding it belongs to leaves alone — its key is the
/// focused widget's, or its action is not ours behind a modal — is not
/// taken by a binding of the same key that asks for fewer modifiers,
/// and stays in the input for the handler it was left to.
#[test]
fn a_press_left_alone_is_no_lesser_bindings() {
    let pressed = |saved: (&str, &str), help_open, focused, key, modifiers| {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        let keys = &mut app.settings.keybindings;
        keys.insert(saved.0.to_owned(), vec![saved.1.to_owned()]);
        app.shortcut_help.open = help_open;
        let mut left = false;
        let tap = crate::app::test_support::key_tap_with(key, modifiers);
        for events in [vec![], vec![], tap] {
            headless_frame(&ctx, None, None, events, |ui| {
                app.handle_keyboard_shortcuts(ui.ctx());
                left = ui.input(|i| {
                    i.events
                        .iter()
                        .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                });
                let button = ui.button("a button");
                if focused == Focused::Button {
                    button.request_focus();
                }
            });
        }
        let did = (
            app.shortcut_help.open != help_open,
            app.graph.presses().len(),
            app.toasts.latest().is_some(),
        );
        (did, left)
    };
    // The marker's key does nothing behind the help, and does not
    // press M, the graph's, which acts there.
    let marker = ("add_marker", "Shift+M");
    let behind_help = |modifiers| pressed(marker, true, Focused::Nothing, Key::M, modifiers);
    assert_eq!(behind_help(Modifiers::SHIFT), (NOTHING, true));
    assert_eq!(behind_help(Modifiers::NONE), (GRAPH, false));
    assert_eq!(
        pressed(marker, false, Focused::Nothing, Key::M, Modifiers::SHIFT),
        (MARKER, false)
    );
    // A key of Pause's is a focused button's, and does not press N,
    // the marker's, which a button has no use for.
    let pause = ("pause", "Shift+N");
    let on_a_button = |modifiers| pressed(pause, false, Focused::Button, Key::N, modifiers);
    assert_eq!(on_a_button(Modifiers::SHIFT), (NOTHING, true));
    assert_eq!(on_a_button(Modifiers::NONE), (MARKER, false));
    assert_eq!(
        pressed(pause, false, Focused::Nothing, Key::N, Modifiers::SHIFT),
        (NOTHING, false),
        "taken, as Pause's"
    );
}

/// What holds the keyboard while a key is pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Focused {
    Nothing,
    Button,
    TextField,
}

/// What the app did with a press: `(help toggled, graph actions taken,
/// marker asked for)`.
fn pressed_with(focused: Focused, key: Key, modifiers: Modifiers) -> (bool, usize, bool) {
    pressed_with_saved(&[], focused, key, modifiers)
}

/// [`pressed_with`] with `saved` for the keys of the actions it names.
fn pressed_with_saved(
    saved: &[(&str, &str)],
    focused: Focused,
    key: Key,
    modifiers: Modifiers,
) -> (bool, usize, bool) {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    for (id, key) in saved {
        let keys = &mut app.settings.keybindings;
        keys.entry((*id).to_owned())
            .or_default()
            .push((*key).to_owned());
    }
    let mut text = String::new();
    let tap = crate::app::test_support::key_tap_with(key, modifiers);
    // Two frames for the focus to settle, then the press.
    for events in [vec![], vec![], tap] {
        headless_frame(&ctx, None, None, events, |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
            let button = ui.button("a button");
            let field = ui.add(
                egui::TextEdit::singleline(&mut text).id(egui::Id::unique("yield_test_field")),
            );
            match focused {
                Focused::Nothing => {}
                Focused::Button => button.request_focus(),
                Focused::TextField => field.request_focus(),
            }
        });
    }
    (
        app.shortcut_help.open,
        app.graph.presses().len(),
        // With no reading to mark, the marker keys answer with a toast.
        app.toasts.latest().is_some(),
    )
}

const HELP: (bool, usize, bool) = (true, 0, false);
const GRAPH: (bool, usize, bool) = (false, 1, false);
const MARKER: (bool, usize, bool) = (false, 0, true);
const NOTHING: (bool, usize, bool) = (false, 0, false);

/// With nothing focused every bare key is the app's.
#[test]
fn bare_keys_fire_while_nothing_has_focus() {
    let bare = |key| pressed_with(Focused::Nothing, key, Modifiers::NONE);
    assert_eq!(bare(Key::Questionmark), HELP);
    assert_eq!(bare(Key::F1), HELP);
    assert_eq!(bare(Key::M), GRAPH);
    assert_eq!(bare(Key::ArrowLeft), GRAPH);
    assert_eq!(bare(Key::N), MARKER);
}

/// Whether a press of `key` at the place `at`, with `modifiers` held,
/// places a marker while the marker's keys are `saved`.
fn marks(saved: &[&str], key: Key, at: Option<Key>, modifiers: Modifiers) -> bool {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    let saved = saved.iter().map(|key| (*key).to_owned()).collect();
    app.settings
        .keybindings
        .insert("add_marker".to_owned(), saved);
    let press = egui::Event::Key {
        key,
        physical_key: at,
        pressed: true,
        repeat: false,
        modifiers,
    };
    headless_frame(&ctx, None, None, vec![press], |ui| {
        app.handle_keyboard_shortcuts(ui.ctx());
    });
    // With no reading to mark, the marker keys answer with a toast.
    app.toasts.latest().is_some()
}

/// A key given by a press is the key at that place, whatever it types:
/// AZERTY's `A`, pressed where a US keyboard has `Q`, stays that key
/// when the layout changes, and the key that types `A` then is not it.
#[test]
fn a_key_given_by_a_press_answers_at_its_place() {
    let none = Modifiers::NONE;
    let azerty_a = ["A@Q"];
    assert!(marks(&azerty_a, Key::A, Some(Key::Q), none));
    assert!(
        marks(&azerty_a, Key::Q, Some(Key::Q), none),
        "on a US layout"
    );
    assert!(!marks(&azerty_a, Key::A, Some(Key::A), none));
    // A press that does not say where is known by what it types.
    assert!(marks(&azerty_a, Key::A, None, none));
    assert!(!marks(&azerty_a, Key::Q, None, none));
    // AZERTY's `à` and `ç` with Ctrl and Alt are egui's `0` and `9`.
    let held = Modifiers::COMMAND | Modifiers::ALT;
    assert!(marks(&["Ctrl+Alt+0@0"], Key::Num0, Some(Key::Num0), held));
    assert!(!marks(&["Ctrl+Alt+0@0"], Key::Num9, Some(Key::Num9), held));
    // A key nobody pressed, a default or one written by hand, is
    // whichever key types it.
    assert!(marks(&["A"], Key::A, Some(Key::Q), none));
    assert!(!marks(&["A"], Key::Q, Some(Key::A), none));
}

/// The place decides for the keys of the typing block alone: the
/// keypad's keys are reported at the main block's digits, and a key
/// named for a character typed with Shift is another key.
#[test]
fn a_place_is_not_the_key_for_a_press_outside_the_typing_block() {
    let none = Modifiers::NONE;
    // The keypad's 7 with NumLock off is Home, where the `7` is.
    assert!(!marks(&["7@7"], Key::Home, Some(Key::Num7), none));
    assert!(marks(&["7@7"], Key::Num7, Some(Key::Num7), none));
    // A US keyboard's `!` is typed at the place of `1`.
    let shift = Modifiers::SHIFT;
    assert!(!marks(
        &["1@1"],
        Key::Exclamationmark,
        Some(Key::Num1),
        shift
    ));
    assert!(marks(&["!"], Key::Exclamationmark, Some(Key::Num1), shift));
    assert!(!marks(&["!"], Key::Num1, Some(Key::Num1), none));
    assert!(is_press_of(Key::A, Some(Key::Q), Key::A, Some(Key::Q)));
    assert!(is_press_of(Key::F13, Some(Key::F13), Key::F13, None));
}

/// A French keyboard, the keys the tests press: what each types alone
/// and with Shift.
fn azerty() -> Labels {
    let key = |plain, shifted| {
        let shifted = Some(shifted);
        Some(Printed { plain, shifted })
    };
    Labels::read(|place| match place {
        Key::Q => key('a', 'A'),
        Key::A => key('q', 'Q'),
        Key::Period => key(':', '/'),
        Key::Minus => key(')', '°'),
        Key::OpenBracket => key('^', '¨'),
        Key::Quote => key('ù', '%'),
        Key::Num1 => key('&', '1'),
        Key::Num2 => key('é', '2'),
        Key::Num6 => key('-', '6'),
        Key::Num0 => key('à', '0'),
        Key::Equals => key('=', '+'),
        _ => None,
    })
}

/// `text`, a settings entry, as `keymap` writes its key.
fn shown(keymap: &Keymap, text: &str) -> String {
    let ctx = crate::app::styled_context();
    ctx.set_os(egui::os::OperatingSystem::Windows);
    let key = BoundKey::parse(text).unwrap();
    let chord = key.chord.normalised(false);
    keymap.render(&ctx, &crate::l10n::english(), BoundKey { chord, ..key })
}

/// A key of the window's given by a press is written as the keyboard
/// layout in use prints the key at its place; a key nobody pressed
/// keeps its name.
#[test]
fn a_window_key_is_written_as_the_layout_prints_its_place() {
    let mut keymap = Keymap::defaults(false);
    // Nothing known of the layout: egui's names, as before.
    assert_eq!(shown(&keymap, "Ctrl+Alt+.@."), "Ctrl+Alt+.");
    assert_eq!(shown(&keymap, "Ctrl+Shift+1@1"), "Ctrl+Shift+1");
    keymap.show_layout(azerty());
    assert_eq!(shown(&keymap, "Ctrl+Alt+.@."), "Ctrl+Alt+:");
    assert_eq!(shown(&keymap, "-@-"), ")");
    assert_eq!(shown(&keymap, "[@["), "^");
    // A letter is its capital, by egui's name for it, where it is:
    // given on another layout, it is the key at that place now.
    assert_eq!(shown(&keymap, "A@Q"), "A");
    assert_eq!(shown(&keymap, "Q@Q"), "A");
    assert_eq!(shown(&keymap, "Ctrl+Shift+A@Q"), "Ctrl+Shift+A");
    // A character that is a key's own is written as that key is.
    assert_eq!(shown(&keymap, "-@6"), "Minus");
    // A place the layout says nothing of, and a key without a place.
    assert_eq!(shown(&keymap, "Ctrl+,@M"), "Ctrl+,");
    assert_eq!(shown(&keymap, "Ctrl+Alt+."), "Ctrl+Alt+.");
    assert_eq!(shown(&keymap, "-"), "Minus");
    assert_eq!(shown(&keymap, "Space"), "Space");
    assert_eq!(shown(&keymap, "Mouse4"), "Mouse back");

    // A layout of another script: the Latin name of the place.
    keymap.show_layout(Labels::read(|place| {
        let plain = if place == Key::Slash { '.' } else { 'й' };
        Some(Printed::plain(plain))
    }));
    assert_eq!(shown(&keymap, "Ctrl+.@/"), "Ctrl+/");
    assert_eq!(shown(&keymap, "Ctrl+.@."), "Ctrl+.");
    assert_eq!(shown(&keymap, "Q@Q"), "Q");
    assert_eq!(shown(&keymap, "Ctrl+."), "Ctrl+.");
}

/// The digits' row of AZERTY reads as its keycaps do without Shift,
/// and Shift is said by the character it makes of a key, where that is
/// no letter: the examples of #7.
#[test]
fn shift_is_written_as_the_character_it_types() {
    let mut keymap = Keymap::defaults(false);
    keymap.show_layout(azerty());
    assert_eq!(shown(&keymap, "1@1"), "&");
    assert_eq!(shown(&keymap, "2@2"), "é");
    assert_eq!(shown(&keymap, "Shift+1@1"), "1");
    assert_eq!(shown(&keymap, "Ctrl+Shift+1@1"), "Ctrl+1");
    assert_eq!(shown(&keymap, "Ctrl+1@1"), "Ctrl+&");
    // The third level is spelled out.
    assert_eq!(shown(&keymap, "Ctrl+Alt+0@0"), "Ctrl+Alt+à");
    assert_eq!(shown(&keymap, "Ctrl+Alt+Shift+0@0"), "Ctrl+Alt+0");
    // Shift on other keys: a dead key's second accent, `+` by name.
    assert_eq!(shown(&keymap, "Shift+[@["), "¨");
    assert_eq!(shown(&keymap, "Ctrl+Shift+'@'"), "Ctrl+%");
    assert_eq!(shown(&keymap, "Ctrl+Shift+=@="), "Ctrl+Plus");
    assert_eq!(shown(&keymap, "Ctrl+Shift+.@."), "Ctrl+/");
    // A letter keeps its Shift.
    assert_eq!(shown(&keymap, "Shift+A@Q"), "Shift+A");

    // A US keyboard.
    let key = |plain, shifted| {
        let shifted = Some(shifted);
        Some(Printed { plain, shifted })
    };
    keymap.show_layout(Labels::read(|place| match place {
        Key::Num1 => key('1', '!'),
        Key::Minus => key('-', '_'),
        Key::R => key('r', 'R'),
        _ => None,
    }));
    assert_eq!(shown(&keymap, "Ctrl+Shift+1@1"), "Ctrl+!");
    assert_eq!(shown(&keymap, "Ctrl+1@1"), "Ctrl+1");
    assert_eq!(shown(&keymap, "Ctrl+Shift+-@-"), "Ctrl+_");
    assert_eq!(shown(&keymap, "Ctrl+Shift+R@R"), "Ctrl+Shift+R");
    // No key of the layout types `1` with Shift: the name stays.
    assert_eq!(shown(&keymap, "Ctrl+Shift+1"), "Ctrl+Shift+1");
}

/// A global key the system holds at a place is written by the same
/// rule, off the layout: at the place it was pressed, and else where a
/// US keyboard has its key. One the system does not hold there is a
/// key like any other.
#[test]
fn a_global_key_held_at_a_place_is_written_as_the_layout_prints_it() {
    let saved = [(
        "pause".to_owned(),
        vec![
            "Global+Ctrl+Shift+1".to_owned(),
            "Global+Ctrl+2".to_owned(),
            "Global+Ctrl+A@Q".to_owned(),
            "Global+F13".to_owned(),
        ],
    )];
    let mut keymap = Keymap::new(&saved.into_iter().collect(), false);
    keymap.show_layout(azerty());
    let chord = |text| Chord::parse(text).unwrap().normalised(false);
    // Not held: `Alt+A`, written without a place, is the key that
    // types `A`.
    assert_eq!(shown(&keymap, "Global+Alt+A"), "Alt+A");
    assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+A");
    keymap.show_held_at_place(vec![
        chord("Ctrl+Shift+1"),
        chord("Ctrl+2"),
        chord("Ctrl+A"),
        chord("Alt+A"),
        chord("F13"),
    ]);
    assert_eq!(shown(&keymap, "Global+Ctrl+Shift+1"), "Ctrl+1");
    assert_eq!(shown(&keymap, "Global+Ctrl+2"), "Ctrl+é");
    assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+A");
    // Held where a US keyboard has `A`, which AZERTY's `Q` key is.
    assert_eq!(shown(&keymap, "Global+Alt+A"), "Alt+Q");
    assert_eq!(shown(&keymap, "Global+F13"), "F13");
    // On a layout of another script: the Latin name of the place.
    keymap.show_layout(Labels::read(|_| Some(Printed::plain('й'))));
    assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+Q");
    assert_eq!(shown(&keymap, "Global+Ctrl+2"), "Ctrl+2");
}

/// A global key the desktop picked keeps its name, whatever the
/// layout has where a key of that name would be: the desktop holds a
/// key of its own choosing, and says which in its own words. One it
/// does not hold works in the window, and is written like any key
/// there.
#[test]
fn a_global_key_the_desktop_holds_keeps_its_name() {
    let keys = vec!["Global+Ctrl+0".to_owned(), "Global+Ctrl+A@Q".to_owned()];
    let saved = [("pause".to_owned(), keys)];
    let mut keymap = Keymap::new(&saved.into_iter().collect(), false);
    keymap.show_layout(azerty());
    let chord = |text| Chord::parse(text).unwrap().normalised(false);
    assert_eq!(shown(&keymap, "Global+Ctrl+0"), "Ctrl+à");
    keymap.show_held_by_desktop(vec![(chord("Ctrl+0"), None), (chord("Ctrl+A"), None)]);
    assert_eq!(shown(&keymap, "Global+Ctrl+0"), "Ctrl+0");
    assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+A");
    // Not the key of the window that shares its name.
    assert_eq!(shown(&keymap, "Ctrl+0"), "Ctrl+à");
    keymap.show_held_by_desktop(Vec::new());
    assert_eq!(shown(&keymap, "Global+Ctrl+0"), "Ctrl+à");
}

/// The keys nobody pressed, the defaults and those written by hand, on
/// the layouts users have: each is written as the key that answers to
/// it there, and by its name where none does or the layout is of
/// another script.
#[test]
fn a_key_without_a_place_is_written_as_the_key_that_answers() {
    use crate::app::shortcuts::key_layout::fake::{AZERTY, Layout, NORDIC, QWERTZ, RUSSIAN, US};
    let layouts = [US, AZERTY, QWERTZ, NORDIC, RUSSIAN];
    // Each key as US, AZERTY, QWERTZ, Nordic and Russian write it.
    let table: [(&str, [&str; 5]); 22] = [
        // The graph's window keys, typed by no key off a US keyboard:
        // the key at their place answers, unless egui names what it
        // types after another key (QWERTZ's `+`, which leaves `]`
        // without a key at all).
        ("[", ["[", "^", "Ü", "Å", "["]),
        ("]", ["]", "$", "]", "¨", "]"]),
        // Letters are where the layout has them, under their names.
        ("M", ["M", "M", "M", "M", "M"]),
        ("Ctrl+Q", ["Ctrl+Q", "Ctrl+Q", "Ctrl+Q", "Ctrl+Q", "Ctrl+Q"]),
        ("Y", ["Y", "Y", "Y", "Y", "Y"]),
        (
            "Shift+N",
            ["Shift+N", "Shift+N", "Shift+N", "Shift+N", "Shift+N"],
        ),
        // AZERTY's digits take Shift: without it the key is its
        // unshifted keycap, with it the digit.
        ("Ctrl+0", ["Ctrl+0", "Ctrl+à", "Ctrl+0", "Ctrl+0", "Ctrl+0"]),
        ("1", ["1", "&", "1", "1", "1"]),
        ("2", ["2", "é", "2", "2", "2"]),
        ("Shift+1", ["Shift+1", "1", "Shift+1", "Shift+1", "Shift+1"]),
        // Shift on a US `1` types `!`, a key of its own to egui, so
        // nothing answers to `Shift+1` there; on its `2` it types `@`,
        // which egui has no name for.
        (
            "Ctrl+Shift+2",
            ["Ctrl+@", "Ctrl+2", "Ctrl+\"", "Ctrl+\"", "Ctrl+Shift+2"],
        ),
        // Punctuation: typed elsewhere, at its own place under
        // another character, or with Shift alone.
        ("-", ["Minus", "Minus", "Minus", "Minus", "Minus"]),
        ("=", ["=", "=", "´", "´", "="]),
        (";", [";", ";", "Ö", "Ö", ";"]),
        ("'", ["Quote", "Quote", "Ä", "Quote", "Quote"]),
        (",", [",", ",", ",", ",", ","]),
        ("/", ["/", "/", "/", "/", "/"]),
        ("`", ["`", "²", "^", "§", "`"]),
        // Keys named for a shifted character, and keys every layout
        // has alike.
        ("?", ["?", "?", "?", "?", "?"]),
        ("Space", ["Space", "Space", "Space", "Space", "Space"]),
        (
            "Alt+Left",
            ["Alt+Left", "Alt+Left", "Alt+Left", "Alt+Left", "Alt+Left"],
        ),
        ("F13", ["F13", "F13", "F13", "F13", "F13"]),
    ];
    let mut keymap = Keymap::defaults(false);
    for (place, rows) in layouts.into_iter().enumerate() {
        let layout = Layout::typing(rows).backend();
        keymap.show_layout(Labels::read(|position| layout.printed(position)));
        for (text, written) in table {
            assert_eq!(
                shown(&keymap, text),
                written[place],
                "{text} on layout {place}"
            );
        }
    }
    // The help's rows and the hovers say the same: AZERTY's graph keys.
    let ctx = crate::app::styled_context();
    ctx.set_os(egui::os::OperatingSystem::Windows);
    let l10n = crate::l10n::english();
    let azerty = Layout::typing(AZERTY).backend();
    keymap.show_layout(Labels::read(|position| azerty.printed(position)));
    let graph: Vec<_> = graph_help_rows(&keymap, &ctx, &l10n).collect();
    assert_eq!(graph[0].0, "^ / $");
    let hover = keymap.keys(Shortcut::Graph(GraphAction::WindowShorter), &ctx, &l10n);
    assert_eq!(hover, "^");
    assert_eq!(keymap.keys(Shortcut::ZoomReset, &ctx, &l10n), "Ctrl+à");
    // Nothing known of the layout: every key by its name, as on a
    // layout of another script.
    keymap.show_layout(Labels::default());
    for (text, written) in table {
        assert_eq!(shown(&keymap, text), written[4], "{text}");
    }
}

/// A key pressed with Super held is not the plain key: egui names no
/// Super among the modifiers off a Mac, so Super+N would place a
/// marker. On a Mac Super is the command key, which the bindings know.
#[test]
fn a_key_pressed_with_super_is_not_the_plain_key() {
    let key = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let tap = |k| vec![key(k, true), key(k, false)];
    for (os, acts) in [
        (egui::os::OperatingSystem::Nix, false),
        (egui::os::OperatingSystem::Windows, false),
        (egui::os::OperatingSystem::Mac, true),
    ] {
        for held in [Key::SuperLeft, Key::SuperRight] {
            let ctx = crate::app::styled_context();
            ctx.set_os(os);
            let mut app = crate::app::test_support::test_app();
            let mut run = |events: Vec<egui::Event>| {
                headless_frame(&ctx, None, None, events, |ui| {
                    app.handle_keyboard_shortcuts(ui.ctx());
                });
                app.toasts.take_latest().is_some()
            };
            // Pressed in the frame Super goes down, and in a later one.
            let mut together = vec![key(held, true)];
            together.extend(tap(Key::N));
            assert_eq!(run(together), acts, "{os:?} {held:?}");
            assert_eq!(run(tap(Key::N)), acts, "{os:?} {held:?}");
            // Super let go: N is N again.
            assert!(!run(vec![key(held, false)]));
            assert!(run(tap(Key::N)), "{os:?} {held:?}");
            // The window loses the focus with Super held, as when the
            // desktop takes the combination: nothing stays held.
            assert!(!run(vec![key(held, true)]));
            assert!(!run(vec![egui::Event::WindowFocused(false)]));
            assert!(!run(vec![egui::Event::WindowFocused(true)]));
            assert!(run(tap(Key::N)), "{os:?} {held:?}");
        }
    }
}

/// The Super key by the name its system gives it, ahead of the other
/// modifiers.
#[test]
fn the_super_key_is_written_as_its_system_names_it() {
    let l10n = crate::l10n::english();
    let ctx = crate::app::styled_context();
    let shown = |text: &str| {
        let chord = Chord::parse(text).unwrap().normalised(ctx.os().is_mac());
        named(&ctx, &l10n, chord)
    };
    ctx.set_os(egui::os::OperatingSystem::Windows);
    assert_eq!(shown("Super+Shift+I"), "Win+Shift+I");
    assert_eq!(shown("Ctrl+Alt+Win+F13"), "Win+Ctrl+Alt+F13");
    assert_eq!(shown("Win+Mouse4"), "Win+Mouse back");
    ctx.set_os(egui::os::OperatingSystem::Nix);
    assert_eq!(shown("Win+Shift+I"), "Super+Shift+I");
    assert_eq!(shown("Super+Left"), "Super+Left");
}

/// A key saved with Super answers to its press with Super held and to
/// no other, followed event by event: a macro pad sends the whole of
/// Super+Shift+N within one frame. On a Mac the same entry is Cmd's.
#[test]
fn a_key_saved_with_super_answers_only_with_super_held() {
    let key = |key, pressed, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    let tap = |k, held| vec![key(k, true, held), key(k, false, held)];
    let (shift, none) = (Modifiers::SHIFT, Modifiers::NONE);
    let app_with = |keys: &[&str]| {
        let mut app = crate::app::test_support::test_app();
        let keys = keys.iter().map(|key| (*key).to_owned()).collect();
        app.settings
            .keybindings
            .insert("add_marker".to_owned(), keys);
        app
    };
    for os in [
        egui::os::OperatingSystem::Nix,
        egui::os::OperatingSystem::Windows,
    ] {
        for held in [Key::SuperLeft, Key::SuperRight] {
            let ctx = crate::app::styled_context();
            ctx.set_os(os);
            let mut app = app_with(&["Win+Shift+N"]);
            let mut run = |events: Vec<egui::Event>| {
                headless_frame(&ctx, None, None, events, |ui| {
                    app.handle_keyboard_shortcuts(ui.ctx());
                });
                app.toasts.take_latest().is_some()
            };
            let what = format!("{os:?} {held:?}");
            // Without Super the key is nobody's, Shift held or not.
            assert!(!run(tap(Key::N, shift)), "{what}");
            assert!(!run(tap(Key::N, none)), "{what}");
            // Super down in one frame, the key in the next; and not
            // without the Shift the key asks for.
            assert!(!run(vec![key(held, true, none)]), "{what}");
            assert!(run(tap(Key::N, shift)), "{what}");
            assert!(!run(tap(Key::N, none)), "{what}");
            assert!(!run(vec![key(held, false, none)]), "{what}");
            assert!(!run(tap(Key::N, shift)), "{what}");
            // The whole press in one frame, and the same key after
            // Super was let go in it.
            let mut burst = vec![key(held, true, none)];
            burst.extend(tap(Key::N, shift));
            burst.push(key(held, false, none));
            assert!(run(burst), "{what}");
            let mut after = vec![key(held, true, none), key(held, false, none)];
            after.extend(tap(Key::N, shift));
            assert!(!run(after), "{what}");
            // Let go while another window had the focus: not held on.
            assert!(!run(vec![key(held, true, none)]), "{what}");
            assert!(!run(vec![egui::Event::WindowFocused(false)]), "{what}");
            assert!(!run(vec![egui::Event::WindowFocused(true)]), "{what}");
            assert!(!run(tap(Key::N, shift)), "{what}");
            // And pressed in the frame the focus goes.
            let mut leaving = vec![key(held, true, none)];
            leaving.push(egui::Event::WindowFocused(false));
            leaving.extend(tap(Key::N, shift));
            assert!(!run(leaving), "{what}");
        }
        // Beside the key without it, each press is its own key's:
        // Super+N is not N's, and N is not Super+N's.
        let ctx = crate::app::styled_context();
        ctx.set_os(os);
        let mut app = app_with(&["Super+N"]);
        app.settings
            .keybindings
            .insert("big_meter".to_owned(), vec!["N".to_owned()]);
        let mut run = |events: Vec<egui::Event>| {
            headless_frame(&ctx, None, None, events, |ui| {
                app.handle_keyboard_shortcuts(ui.ctx());
            });
            (app.toasts.take_latest().is_some(), app.big_meter_mode)
        };
        let (_, small) = run(vec![]);
        let (marked, big) = run(tap(Key::N, none));
        assert!(!marked && big != small, "{os:?}");
        let mut with_super = vec![key(Key::SuperLeft, true, none)];
        with_super.extend(tap(Key::N, none));
        assert_eq!(run(with_super), (true, big), "{os:?}");
    }
    // A Mac names its command key among the modifiers, and the entry
    // is that key's.
    let ctx = crate::app::styled_context();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    let mut app = app_with(&["Win+Shift+N"]);
    let mut run = |events: Vec<egui::Event>| {
        headless_frame(&ctx, None, None, events, |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
        });
        app.toasts.take_latest().is_some()
    };
    assert!(!run(tap(Key::N, shift)));
    let cmd_shift = Modifiers::COMMAND | Modifiers::MAC_CMD | Modifiers::SHIFT;
    assert!(run(tap(Key::N, cmd_shift)));
}

/// Super held with Backspace in a focused text field deletes one
/// character off a Mac: the mark the shortcuts read is gone by the time
/// the field reads the press, which egui would take for Cmd's and so
/// delete the whole paragraph before the cursor.
#[test]
fn super_held_leaves_a_text_fields_keys_as_they_were() {
    let key = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for os in [
        egui::os::OperatingSystem::Nix,
        egui::os::OperatingSystem::Windows,
    ] {
        let ctx = crate::app::styled_context();
        ctx.set_os(os);
        let mut app = crate::app::test_support::test_app();
        let mut text = String::from("one two");
        let press = vec![
            key(Key::SuperLeft, true),
            key(Key::Backspace, true),
            key(Key::Backspace, false),
        ];
        for events in [vec![], vec![], press] {
            headless_frame(&ctx, None, None, events, |ui| {
                app.handle_keys(ui.ctx());
                let id = egui::Id::unique("super_test_field");
                ui.add(egui::TextEdit::singleline(&mut text).id(id))
                    .request_focus();
            });
        }
        assert_eq!(text, "one tw", "{os:?}");
    }
}

/// A focused button keeps the keys that could be meant for it — `?`
/// and the arrows — but has no use for a letter, the graph's or N.
#[test]
fn a_focused_button_keeps_the_keys_that_yield_to_any_widget() {
    let bare = |key| pressed_with(Focused::Button, key, Modifiers::NONE);
    assert_eq!(bare(Key::Questionmark), NOTHING);
    assert_eq!(bare(Key::M), GRAPH);
    assert_eq!(bare(Key::ArrowLeft), NOTHING);
    assert_eq!(bare(Key::N), MARKER);
    assert_eq!(bare(Key::F1), HELP);
}

/// A key widgets use is left to a focused button whatever it is bound
/// to: Space rebound to the marker must still press the button, and an
/// arrow must still drive the widget. A letter is the action's.
#[test]
fn a_focused_button_keeps_the_keys_widgets_use_whatever_they_are_bound_to() {
    let saved = [
        ("add_marker", "Space"),
        ("add_marker", "ArrowUp"),
        ("add_marker", "PageDown"),
        ("add_marker", "B"),
    ];
    let on = |focused, key| pressed_with_saved(&saved, focused, key, Modifiers::NONE);
    for key in [Key::Space, Key::ArrowUp, Key::PageDown] {
        assert_eq!(on(Focused::Button, key), NOTHING, "{key:?}");
        assert_eq!(on(Focused::Nothing, key), MARKER, "{key:?}");
    }
    assert_eq!(on(Focused::Button, Key::B), MARKER);
}

/// A text field keeps every key that types; a function key and a Ctrl
/// chord are still the app's.
#[test]
fn a_focused_text_field_keeps_every_typing_key() {
    let bare = |key| pressed_with(Focused::TextField, key, Modifiers::NONE);
    assert_eq!(bare(Key::Questionmark), NOTHING);
    assert_eq!(bare(Key::M), NOTHING);
    assert_eq!(bare(Key::Home), NOTHING);
    assert_eq!(bare(Key::N), NOTHING);
    assert_eq!(bare(Key::F1), HELP);
    assert_eq!(
        pressed_with(Focused::TextField, Key::N, Modifiers::COMMAND),
        MARKER
    );
}

/// What the app did with a press of a mouse button over a focused note
/// field, with `saved` for its keys: [`pressed_with`]'s three, and
/// whether the press was left in the frame's input.
fn clicked_with(
    saved: &[(&str, &str)],
    button: egui::PointerButton,
    modifiers: Modifiers,
    help_open: bool,
) -> ((bool, usize, bool), bool) {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    for (id, key) in saved {
        let keys = &mut app.settings.keybindings;
        keys.entry((*id).to_owned())
            .or_default()
            .push((*key).to_owned());
    }
    app.shortcut_help.open = help_open;
    let mut text = String::new();
    let mut left = false;
    let at = egui::pos2(300.0, 200.0);
    let tap = crate::app::test_support::button_tap(at, button, modifiers);
    for events in [vec![], vec![], tap] {
        headless_frame(&ctx, None, None, events, |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
            left = ui.input(|i| {
                i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::PointerButton { pressed: true, .. }))
            });
            ui.add(egui::TextEdit::singleline(&mut text).id(egui::Id::unique("yield_test_field")))
                .request_focus();
        });
    }
    (
        (
            app.shortcut_help.open != help_open,
            app.graph.presses().len(),
            app.toasts.latest().is_some(),
        ),
        left,
    )
}

/// A side button the user bound fires its action, over a text field
/// too, and its press goes no further; the button with Ctrl held is
/// another binding, tried first.
#[test]
fn a_bound_side_button_fires_its_action() {
    use egui::PointerButton::{Extra1, Extra2, Primary};
    let saved = [("add_marker", "Mouse4"), ("graph_mean", "Ctrl+Mouse4")];
    let pressed = |button, modifiers| clicked_with(&saved, button, modifiers, false);
    assert_eq!(pressed(Extra1, Modifiers::NONE), (MARKER, false));
    assert_eq!(pressed(Extra1, Modifiers::COMMAND), (GRAPH, false));
    // Shift is no part of either binding, and is not in their way.
    assert_eq!(pressed(Extra1, Modifiers::SHIFT), (MARKER, false));
    // The other button is bound to nothing, and a click is a click.
    assert_eq!(pressed(Extra2, Modifiers::NONE), (NOTHING, true));
    assert_eq!(pressed(Primary, Modifiers::NONE), (NOTHING, true));
    // As with a key, Ctrl held is another chord than the bare button.
    let bare = [("add_marker", "Mouse4")];
    assert_eq!(
        clicked_with(&bare, Extra1, Modifiers::COMMAND, false),
        (NOTHING, true)
    );
}

/// The guards are the action's, whatever triggers it: no marker is
/// placed behind a modal, and the press is left alone.
#[test]
fn a_side_button_does_not_reach_past_a_modal() {
    use egui::PointerButton::Extra1;
    let saved = [("add_marker", "Mouse4"), ("graph_mean", "Mouse5")];
    assert_eq!(
        clicked_with(&saved, Extra1, Modifiers::NONE, true),
        (NOTHING, true)
    );
    // As the keys do, the graph's toggles still fire behind the help.
    assert_eq!(
        clicked_with(&saved, egui::PointerButton::Extra2, Modifiers::NONE, true),
        (GRAPH, false)
    );
}

/// A side button's press that its binding leaves alone is not the
/// press of the same button bound with fewer modifiers.
#[test]
fn a_side_button_left_alone_is_no_lesser_bindings() {
    use egui::PointerButton::Extra1;
    let saved = [("add_marker", "Shift+Mouse4"), ("graph_mean", "Mouse4")];
    assert_eq!(
        clicked_with(&saved, Extra1, Modifiers::SHIFT, true),
        (NOTHING, true)
    );
    assert_eq!(
        clicked_with(&saved, Extra1, Modifiers::NONE, true),
        (GRAPH, false)
    );
}

/// With nothing saved the side buttons do nothing at all.
#[test]
fn an_unbound_side_button_does_nothing() {
    for button in [egui::PointerButton::Extra1, egui::PointerButton::Extra2] {
        for modifiers in [Modifiers::NONE, Modifiers::COMMAND, Modifiers::ALT] {
            assert_eq!(
                clicked_with(&[], button, modifiers, false),
                (NOTHING, true),
                "{button:?} with {modifiers:?}"
            );
        }
    }
}

/// A side button is written in the help and the hovers as in the
/// editor: by its name, after the modifiers held for it.
#[test]
fn a_side_button_is_named_in_the_help_and_the_hovers() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let saved = [
        ("pause", vec!["Space", "Mouse5"]),
        ("graph_mean", vec!["Ctrl+Shift+Mouse4"]),
    ];
    let saved = saved
        .into_iter()
        .map(|(id, keys)| (id.to_owned(), keys.into_iter().map(str::to_owned).collect()))
        .collect();
    let keymap = Keymap::new(&saved, false);
    let rows: Vec<_> = general_rows(&keymap, &ctx, &l10n, false, false).collect();
    assert_eq!(rows[1].0, "Space / Mouse forward");
    let mean = Shortcut::Graph(GraphAction::Toggle(Tool::Mean));
    assert_eq!(keymap.keys(mean, &ctx, &l10n), "Ctrl+Shift+Mouse back");
    assert!(
        graph_help_rows(&keymap, &ctx, &l10n).any(|(key, _, _)| key == "Ctrl+Shift+Mouse back")
    );
}

/// One frame as `App::logic` and `App::ui` order it: the global keys,
/// the keys, the help's keys, then the window. The help modal itself is
/// not drawn, so nothing holds the keyboard while it is open — the state
/// a click on its frame leaves.
fn window_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
    headless_frame(ctx, Some(screen), None, events, |ui| {
        let ctx = ui.ctx().clone();
        app.handle_global_keys(&ctx);
        app.handle_keyboard_shortcuts(&ctx);
        app.handle_shortcut_help_keys(&ctx);
        app.show_window(ui, &ctx);
    });
}

fn tap(key: Key) -> Vec<egui::Event> {
    crate::app::test_support::key_tap(key)
}

/// Ctrl+, shows and hides Settings, but not from behind the help, nor
/// in the minimal big meter, which draws no top bar to show it in.
#[test]
fn ctrl_comma_toggles_settings_where_they_can_show() {
    let ctx = crate::app::styled_context();
    let ctrl_comma = || crate::app::test_support::key_tap_with(Key::Comma, Modifiers::COMMAND);
    let mut app = crate::app::test_support::test_app();
    window_frame(&ctx, &mut app, ctrl_comma());
    assert!(app.settings_open, "Ctrl+, did not open Settings");
    window_frame(&ctx, &mut app, ctrl_comma());
    assert!(!app.settings_open, "Ctrl+, did not close Settings");

    app.shortcut_help.open = true;
    window_frame(&ctx, &mut app, ctrl_comma());
    assert!(!app.settings_open, "Ctrl+, reached past the help");
    app.shortcut_help.open = false;

    app.big_meter_mode = BigMeterMode::Minimal;
    window_frame(&ctx, &mut app, ctrl_comma());
    assert!(!app.settings_open, "Ctrl+, opened Settings out of sight");
}

/// The graph's keys are the graph's while it is on screen: hidden, a
/// press does nothing, then or when the graph comes back.
#[test]
fn a_graph_key_does_nothing_while_the_graph_is_not_drawn() {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    app.settings.set_shown(crate::settings::Panel::Graph, false);
    window_frame(&ctx, &mut app, tap(Key::M));
    assert!(!app.graph.show_mean, "M reached a hidden graph");
    app.settings.set_shown(crate::settings::Panel::Graph, true);
    window_frame(&ctx, &mut app, vec![]);
    assert!(!app.graph.show_mean, "the press waited for the graph");
    window_frame(&ctx, &mut app, tap(Key::M));
    assert!(app.graph.show_mean, "M did not reach the graph on screen");
}

/// A marker key with no marker that way says so, once however long the
/// key is held, and leaves the view where it was.
#[test]
fn a_marker_key_with_nowhere_to_go_says_so() {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    let shift_right = || crate::app::test_support::key_tap_with(Key::ArrowRight, Modifiers::SHIFT);
    window_frame(&ctx, &mut app, shift_right());
    assert!(app.toasts.is_empty(), "an empty graph has no keys");

    app.graph
        .push(1.0, std::time::Instant::now(), "DC V", "V", None);
    for _ in 0..2 {
        window_frame(&ctx, &mut app, shift_right());
    }
    assert_eq!(app.toasts.messages(), ["No marker after this point"]);
}

/// The plot reached with Tab keeps the graph's keys: it has no other
/// use for the keyboard, and Left scrolls the view without also moving
/// the focus off it.
#[test]
fn the_focused_plot_keeps_the_graph_keys() {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    let t0 = std::time::Instant::now();
    for secs in 0..120 {
        let at = t0 + std::time::Duration::from_secs(secs);
        app.graph.push(1.0, at, "DC V", "V", None);
    }
    window_frame(&ctx, &mut app, vec![]);
    let plot = app.graph.plot_id().expect("the plot was drawn");
    ctx.memory_mut(|memory| memory.request_focus(plot));
    window_frame(&ctx, &mut app, vec![]);
    assert!(app.graph.has_keyboard(&ctx, false));

    window_frame(&ctx, &mut app, tap(Key::M));
    assert!(app.graph.show_mean, "M did nothing with the plot focused");
    for _ in 0..2 {
        window_frame(&ctx, &mut app, tap(Key::ArrowLeft));
    }
    assert!(!app.graph.live, "Left did not scroll the view");
    assert!(
        app.graph.has_keyboard(&ctx, false),
        "Left moved the focus away"
    );
}

/// The focused minimap pans on the bare arrows itself; with Shift they
/// are the marker keys, as everywhere else on the graph.
#[test]
fn the_focused_minimap_leaves_the_modified_arrows_to_the_graph() {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    let t0 = std::time::Instant::now();
    for secs in 0..120 {
        let at = t0 + std::time::Duration::from_secs(secs);
        app.graph.push(1.0, at, "DC V", "V", None);
    }
    window_frame(&ctx, &mut app, vec![]);
    let minimap = app.graph.minimap_id().expect("the minimap was drawn");
    ctx.memory_mut(|memory| memory.request_focus(minimap));
    window_frame(&ctx, &mut app, vec![]);

    let shift_left = crate::app::test_support::key_tap_with(Key::ArrowLeft, Modifiers::SHIFT);
    for _ in 0..2 {
        window_frame(&ctx, &mut app, shift_left.clone());
    }
    assert_eq!(app.toasts.messages(), ["No marker before this point"]);
    assert!(app.graph.live, "Shift+Left panned the view");
    assert!(
        ctx.memory(|memory| memory.has_focus(minimap)),
        "Shift+Left moved the focus off the minimap"
    );
    for _ in 0..2 {
        window_frame(&ctx, &mut app, tap(Key::ArrowLeft));
    }
    assert!(!app.graph.live, "the bare arrow no longer pans");
}

/// The keys belong to whatever holds the keyboard, so the caret `R`
/// just placed in the values field types there instead.
#[test]
fn a_focused_field_keeps_the_overlay_keys() {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    window_frame(&ctx, &mut app, tap(Key::R));
    assert!(
        app.graph.show_ref_line,
        "R did not switch the reference lines on"
    );
    assert!(ctx.text_edit_focused(), "the caret is not in a text field");
    window_frame(&ctx, &mut app, tap(Key::M));
    assert!(
        !app.graph.show_mean,
        "M drew the mean line from inside the field"
    );
    window_frame(&ctx, &mut app, tap(Key::R));
    assert!(
        app.graph.show_ref_line,
        "R switched the lines off from their own field"
    );
}

/// While the help is open Home and End scroll it and never reach the
/// graph behind; the graph's other keys still do.
#[test]
fn home_scrolls_the_open_help_and_leaves_the_graph_alone() {
    let ctx = crate::app::styled_context();
    let mut app = crate::app::test_support::test_app();
    window_frame(&ctx, &mut app, tap(Key::Home));
    assert!(!app.graph.live, "Home did not take the graph to its start");
    window_frame(&ctx, &mut app, tap(Key::End));
    assert!(app.graph.live, "End did not take the graph back to live");

    app.shortcut_help.open = true;
    window_frame(&ctx, &mut app, tap(Key::Home));
    assert!(app.graph.live, "Home moved the graph behind the help");
    assert_eq!(app.shortcut_help.scroll, crate::app::HelpScroll::Top);
    window_frame(&ctx, &mut app, tap(Key::M));
    assert!(app.graph.show_mean, "M no longer fires behind the help");
}

/// A phone has no window to raise, undress, close or quit by key: those
/// rows are left out there, and the rest stand as on a desktop.
#[test]
fn android_leaves_out_the_window_rows() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let desktop: Vec<_> = general_rows(nix_keys(), &ctx, &l10n, false, false).collect();
    let android: Vec<_> = general_rows(nix_keys(), &ctx, &l10n, false, true).collect();
    let gone: Vec<_> = desktop
        .iter()
        .filter(|row| !android.contains(row))
        .map(|(_, action, _)| action.as_ref())
        .collect();
    assert_eq!(
        gone,
        [
            "Toggle always on top",
            "Toggle window decorations",
            "Close this help",
            "Quit"
        ]
    );
    assert_eq!(android.len() + gone.len(), desktop.len());
}

/// On Wayland the grid explains the one key the compositor ignores, greys
/// it, and changes nothing else, so the modal doesn't quietly diverge per
/// session. The explanation is the settings caption's, word for word.
#[test]
fn wayland_annotates_only_the_always_on_top_row() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let annotated = "Always on top: not available on Wayland — right-click the title bar to keep the window above others";
    // The toast's explanation, minus its capital first letter, and the
    // settings' word for word.
    let toast = tr!(l10n, "shortcuts-always-on-top-toast");
    assert!(
        annotated.ends_with(&toast[1..]),
        "the Ctrl+T row has drifted from the toast"
    );
    assert_eq!(tr!(l10n, "settings-always-on-top.wayland"), toast);
    assert_eq!(
        tr!(l10n, "settings-always-on-top-wayland"),
        format!("({toast})")
    );
    let expected: Vec<_> = general_rows(nix_keys(), &ctx, &l10n, false, false)
        .map(|(key, action, inert)| {
            assert!(!inert, "{key} is inert off Wayland");
            if key == "Ctrl+T" {
                (key, Cow::Borrowed(annotated), true)
            } else {
                (key, action, false)
            }
        })
        .collect();
    assert_eq!(
        general_rows(nix_keys(), &ctx, &l10n, true, false).collect::<Vec<_>>(),
        expected
    );
}

/// The help's hover names its keys as the keyboard prints them.
#[test]
fn the_help_keys_are_printed_as_on_the_keyboard() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let mut keys = (String::new(), String::new());
    headless_frame(&ctx, None, None, vec![], |ui| {
        keys = Keymap::defaults(false).help_keys(ui.ctx(), &l10n);
    });
    assert_eq!(keys, ("?".to_string(), "F1".to_string()));
}

/// A key is written the same wherever it is named: the hover, the
/// help's row and the editor's label all come from [`Keymap::render`].
#[test]
fn a_key_reads_the_same_in_a_hover_and_in_the_help() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let saved = [("pause".to_owned(), vec!["Global+Ctrl+Alt+.".to_owned()])];
    let mut keymap = Keymap::new(&saved.into_iter().collect(), false);
    let chord = Chord::parse("Ctrl+Alt+.").unwrap().normalised(false);
    keymap.show_held_at_place(vec![chord]);
    keymap.show_layout(azerty());
    assert_eq!(
        keymap.keys(Shortcut::TogglePause, &ctx, &l10n),
        "Ctrl+Alt+:"
    );
    assert_eq!(
        keymap.help_keys_of(Shortcut::TogglePause, &ctx, &l10n),
        global_keys::marked("Ctrl+Alt+:")
    );
    let key = keymap.bound_keys(Shortcut::TogglePause)[0];
    assert_eq!(keymap.render(&ctx, &l10n, key), "Ctrl+Alt+:");
}

/// A mouse gesture's label names the modifier the graph reads: the
/// command modifier is Ctrl here and Cmd on a Mac, where "Ctrl + scroll
/// wheel" would name a key that doesn't zoom.
#[test]
fn a_modifier_alone_is_named_as_the_machine_writes_it() {
    let l10n = crate::l10n::english();
    let mut names = Vec::new();
    for os in [
        egui::os::OperatingSystem::Nix,
        egui::os::OperatingSystem::Mac,
    ] {
        let ctx = crate::app::styled_context();
        ctx.set_os(os);
        headless_frame(&ctx, None, None, vec![], |ui| {
            names.push((
                modifier_text(ui.ctx(), &l10n, Modifiers::COMMAND),
                modifier_text(ui.ctx(), &l10n, Modifiers::SHIFT),
            ));
        });
    }
    assert_eq!(names[0], ("Ctrl".to_owned(), "Shift".to_owned()));
    let (cmd, shift) = &names[1];
    assert!(cmd == "⌘" || cmd == "Cmd", "command reads {cmd:?} on macOS");
    assert!(
        shift == "⇧" || shift == "Shift",
        "shift reads {shift:?} on macOS"
    );
}

/// The bindings are `Modifiers::COMMAND`, so on macOS they are Cmd —
/// the grid has to say so, and it has to swap the rows macOS does
/// differently. Which of the two macOS renderings egui picks depends on
/// whether the body font carries `⌘`, so accept either, but no row may
/// still claim a bare Ctrl.
#[test]
fn mac_rows_use_cmd() {
    let ctx = crate::app::styled_context();
    ctx.set_os(egui::os::OperatingSystem::Mac);
    // egui asks the fonts whether they can draw `⌘`, and fonts only
    // exist inside a pass.
    let l10n = crate::l10n::english();
    let mut rows = Vec::new();
    headless_frame(&ctx, None, None, vec![], |ui| {
        rows = general_rows(&Keymap::defaults(true), ui.ctx(), &l10n, false, false)
            .map(|(key, action, inert)| (key, action.into_owned(), inert))
            .collect::<Vec<_>>();
    });

    let (connect, _, _) = &rows[0];
    assert!(
        connect == "⌘O" || connect == "Cmd+O",
        "Connect row reads {connect:?} on macOS"
    );
    for (key, _, _) in &rows {
        // Macs do have a Control key, and the fullscreen chord uses it —
        // but only ever alongside ⌘. Ctrl on its own means a COMMAND
        // binding was rendered the Linux way.
        assert!(
            !key.contains("Ctrl") || key.contains("Cmd"),
            "{key:?} still names Ctrl on macOS"
        );
        assert!(!key.contains("F11"), "{key:?} is Show Desktop on macOS");
    }
    let minimise = rows
        .iter()
        .find(|(_, action, _)| *action == "Minimise window");
    let Some((key, _, _)) = minimise else {
        panic!("macOS has no Window menu, so the grid has to carry the minimise key");
    };
    assert!(
        key == "⌘M" || key == "Cmd+M",
        "Minimise row reads {key:?} on macOS"
    );
}

/// Ctrl+O while the meter opens cancels it, as the Cancel button in
/// Connect's place does, rather than starting a second open.
#[test]
fn ctrl_o_cancels_a_connect() {
    let mut settings = crate::settings::Settings::default();
    // The mock: a real open would probe the machine's USB and Bluetooth
    // from a thread that outlives the test.
    settings.shared.device_family = "mock".to_string();
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let ctx = crate::app::styled_context();
    app.connect(&ctx);
    assert_eq!(app.connection.state, ConnectionState::Connecting);
    headless_frame(
        &ctx,
        None,
        None,
        crate::app::test_support::key_tap_with(Key::O, Modifiers::COMMAND),
        |ui| app.handle_keyboard_shortcuts(ui.ctx()),
    );
    assert_eq!(app.connection.state, ConnectionState::Disconnected);
    assert!(app.connection.worker.is_none(), "no second open");
}
