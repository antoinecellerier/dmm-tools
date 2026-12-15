use super::*;
use crate::app::test_support::{
    a11y, button_tap, click_frames, connected_to, headless_frame, key_tap, key_tap_with, node_rect,
    test_app,
};
use eframe::egui::accesskit::{Node, NodeId};
use eframe::egui::{Pos2, Rect, vec2};

const MARKER_N: &str = "Add a marker at the reading on screen: N. Press Enter to change, Delete or Backspace to remove";
const MARKER_ADD: &str = "Add a marker at the reading on screen: add a key";
const MARKER_WAITING: &str =
    "Add a marker at the reading on screen: press the key to use, Esc cancels";

fn roomy() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 2400.0))
}

/// The help open on the editor, on a Linux keyboard (`styled_context` sets
/// `OperatingSystem::Nix`).
fn editor_app(mut app: App) -> (egui::Context, App) {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    app.shortcut_help.open = true;
    app.shortcut_help.editor = Some(Editor::opened());
    (ctx, app)
}

struct TestFrame {
    nodes: Vec<(NodeId, Node)>,
    focus: Option<NodeId>,
    /// Whether the frame asked for the window to close.
    closes: bool,
}

impl TestFrame {
    fn has(&self, label: &str) -> bool {
        self.nodes.iter().any(|(_, n)| n.label() == Some(label))
    }

    /// A label's text is its node's value.
    fn says(&self, text: &str) -> bool {
        self.nodes.iter().any(|(_, n)| n.value() == Some(text))
    }

    fn centre(&self, label: &str) -> Pos2 {
        node_rect(&self.nodes, |n| n.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label:?} on screen; {:?}", self.labels()))
            .center()
    }

    fn labels(&self) -> Vec<&str> {
        self.nodes.iter().filter_map(|(_, n)| n.label()).collect()
    }

    fn focused(&self) -> Option<&str> {
        let focus = self.focus?;
        let (_, node) = self.nodes.iter().find(|(id, _)| *id == focus)?;
        node.label()
    }
}

/// One frame in `App::logic`'s and `App::ui`'s order: the global keys,
/// the editor's keys, the shortcuts, the help's scroll keys, a widget
/// under the modal, the modal.
fn frame_on(
    ctx: &egui::Context,
    app: &mut App,
    screen: Rect,
    events: Vec<egui::Event>,
) -> TestFrame {
    // A quarter of a second a frame: long enough for egui's scroll
    // animation to land within a few, short enough that a button held
    // for one frame is a click and not a long press. Each test's own
    // clock: one shared with the tests running beside it would jump.
    thread_local!(static FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
    let time = f64::from(FRAMES.replace(FRAMES.get() + 1)) / 4.0;
    let out = headless_frame(ctx, Some(screen), Some(time), events, |ui| {
        let ctx = ui.ctx().clone();
        app.handle_global_keys(&ctx);
        app.handle_shortcut_editor_keys(&ctx);
        app.handle_keyboard_shortcuts(&ctx);
        app.handle_shortcut_help_keys(&ctx);
        ui.add_space(screen.height() - 40.0);
        let _ = ui.add_sized(
            vec2(screen.width(), 20.0),
            egui::Button::new("under the modal"),
        );
        app.show_shortcut_help(&ctx);
    });
    let closes = out.viewport_output.values().any(|viewport| {
        viewport
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Close))
    });
    let (nodes, focus) = a11y(&out);
    TestFrame {
        nodes,
        focus,
        closes,
    }
}

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> TestFrame {
    frame_on(ctx, app, roomy(), events)
}

/// A few frames with no input: the modal sized and the focus settled.
fn settle(ctx: &egui::Context, app: &mut App) -> TestFrame {
    for _ in 0..3 {
        frame(ctx, app, vec![]);
    }
    frame(ctx, app, vec![])
}

fn click(ctx: &egui::Context, app: &mut App, label: &str) -> TestFrame {
    let at = settle(ctx, app).centre(label);
    for events in click_frames(at, egui::PointerButton::Primary) {
        frame(ctx, app, events);
    }
    settle(ctx, app)
}

fn tap(ctx: &egui::Context, app: &mut App, key: Key, modifiers: Modifiers) -> TestFrame {
    let pressed = frame(ctx, app, key_tap_with(key, modifiers));
    let after = settle(ctx, app);
    TestFrame {
        closes: pressed.closes || after.closes,
        ..after
    }
}

fn state(app: &App) -> Editing {
    app.shortcut_help.editor.as_ref().expect("the editor").state
}

fn saved(app: &App) -> Vec<(&str, Vec<&str>)> {
    app.settings
        .keybindings
        .iter()
        .map(|(id, keys)| (id.as_str(), keys.iter().map(String::as_str).collect()))
        .collect()
}

fn save(app: &mut App, id: &str, keys: &[&str]) {
    let keys = keys.iter().map(|key| key.to_string()).collect();
    app.settings.keybindings.insert(id.to_owned(), keys);
}

const CTRL: Modifiers = Modifiers::COMMAND;

#[test]
fn customize_opens_the_editor_and_done_returns() {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut app = test_app();
    app.shortcut_help.open = true;
    let help = settle(&ctx, &mut app);
    assert!(help.says("Shortcuts & gestures") && !help.has(MARKER_N));

    let editor = click(&ctx, &mut app, "Customize…");
    assert!(editor.says("Customize shortcuts"), "{:?}", editor.labels());
    assert!(editor.has(MARKER_N));
    assert_eq!(editor.focused(), Some("Done"));

    let help = click(&ctx, &mut app, "Done");
    assert!(help.says("Shortcuts & gestures") && !help.has(MARKER_N));
    assert_eq!(help.focused(), Some("Customize…"));
    assert!(app.shortcut_help.open);
}

#[test]
fn a_click_and_a_press_replace_a_key() {
    let (ctx, mut app) = editor_app(test_app());
    let waiting = click(&ctx, &mut app, MARKER_N);
    assert!(waiting.has(MARKER_WAITING), "{:?}", waiting.labels());
    assert!(waiting.says(
        "Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself."
    ));
    assert_eq!(waiting.focused(), Some(MARKER_WAITING));

    let done = tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
    assert_eq!(saved(&app), [("add_marker", vec!["F13"])]);
    assert_eq!(state(&app), Editing::Resting);
    // The keymap has followed, and the keyboard is still on the chip.
    let chip = "Add a marker at the reading on screen: F13. Press Enter to change, Delete or Backspace to remove";
    assert_eq!(done.focused(), Some(chip));
    assert!(
        done.has("Add a marker at the reading on screen: reset to the default keys"),
        "a changed row offers its reset"
    );
}

/// Enter on a chip starts the wait, and is not itself taken for the
/// key; the modifiers held for the key come with it.
#[test]
fn enter_starts_the_wait_and_plus_adds_a_key() {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    let add = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Add,
    };
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(add));
    assert_eq!(settle(&ctx, &mut app).focused(), Some(MARKER_ADD));
    tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(
        state(&app),
        Editing::Capturing {
            slot: add,
            global: false,
            refused: None
        }
    );
    // As a Linux keyboard reports Ctrl: its own press first.
    frame(&ctx, &mut app, key_tap(Key::ControlLeft));
    assert!(matches!(state(&app), Editing::Capturing { .. }));
    let held = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
    let done = tap(&ctx, &mut app, Key::M, held);
    assert_eq!(saved(&app), [("add_marker", vec!["N", "Ctrl+Shift+M"])]);
    assert_eq!(done.focused(), Some(MARKER_ADD));
}

/// A key pressed with Super held is given with it, as with any
/// modifier; Super's own press is no key, and the wait goes on.
#[test]
fn a_key_pressed_with_super_is_captured_with_it() {
    let name = if cfg!(target_os = "windows") {
        "Win"
    } else {
        "Super"
    };
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    let add = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Add,
    };
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(add));
    settle(&ctx, &mut app);
    tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    let mut with_super = key_tap(Key::SuperLeft);
    let released = with_super.split_off(1);
    frame(&ctx, &mut app, with_super);
    assert!(matches!(state(&app), Editing::Capturing { .. }));
    assert_eq!(saved(&app), []);
    let done = tap(&ctx, &mut app, Key::I, Modifiers::SHIFT);
    let super_shift_i = format!("{name}+Shift+I");
    assert_eq!(saved(&app), [("add_marker", vec!["N", &super_shift_i])]);
    // The chip names the key as this desktop does, and it is no key
    // that types: a global one would need no warning.
    assert!(
        done.has("Add a marker at the reading on screen: Super+Shift+I. Press Enter to change, Delete or Backspace to remove"),
        "{:?}",
        done.labels()
    );
    let chord = Chord::parse(&super_shift_i).unwrap().normalised(false);
    assert!(!chord.types(false));
    assert_eq!(app.keymap.holder(chord), Some(Shortcut::AddMarker));
    frame(&ctx, &mut app, released);

    // Without Super the same key is another one, and free; with it,
    // the key is the marker's, and asked about before it moves.
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(Slot {
        shortcut: Shortcut::TogglePause,
        place: Place::Add,
    }));
    settle(&ctx, &mut app);
    tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    // The whole press within one frame, as a macro pad sends it.
    let mut burst = key_tap(Key::SuperRight);
    burst.splice(1..1, key_tap_with(Key::I, Modifiers::SHIFT));
    frame(&ctx, &mut app, burst);
    let asked = settle(&ctx, &mut app);
    assert!(
        matches!(
            state(&app),
            Editing::Conflict {
                holder: Shortcut::AddMarker,
                ..
            }
        ),
        "{:?}",
        state(&app)
    );
    assert!(asked.has("Replace"));
    click(&ctx, &mut app, "Replace");
    // The marker is back on its default key alone.
    assert_eq!(saved(&app), [("pause", vec!["Space", &super_shift_i])]);
}

#[test]
fn delete_removes_the_focused_key() {
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "add_marker", &["N", "F13"]);
    settle(&ctx, &mut app);
    let first = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Key(0),
    };
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
    settle(&ctx, &mut app);
    let left = tap(&ctx, &mut app, Key::Delete, Modifiers::NONE);
    assert_eq!(saved(&app), [("add_marker", vec!["F13"])]);
    // The keyboard stays on the row: on the key that moved up.
    let chip = "Add a marker at the reading on screen: F13. Press Enter to change, Delete or Backspace to remove";
    assert_eq!(left.focused(), Some(chip));
    // The last key leaves the action with none, and the focus on "+".
    let none = tap(&ctx, &mut app, Key::Backspace, Modifiers::NONE);
    assert_eq!(saved(&app), [("add_marker", vec![])]);
    assert_eq!(none.focused(), Some(MARKER_ADD));
}

/// `key` going down, repeating while held, or coming up.
fn key_event(key: Key, pressed: bool, repeat: bool) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    }]
}

/// The press that gives an action its key is not a press of that
/// action, however long it is held: the key acts from its next press.
#[test]
fn a_key_held_past_its_capture_does_not_act() {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    let mean = Shortcut::Graph(crate::graph::GraphAction::ToggleMean);
    waiting_for(&mut app, mean, Place::Add);
    settle(&ctx, &mut app);

    frame(&ctx, &mut app, key_event(Key::F13, true, false));
    assert_eq!(saved(&app), [("graph_mean", vec!["M", "F13"])]);
    for _ in 0..3 {
        frame(&ctx, &mut app, key_event(Key::F13, true, true));
        assert_eq!(app.graph.presses().len(), 0, "the held key acted");
    }
    frame(&ctx, &mut app, key_event(Key::F13, false, false));
    frame(&ctx, &mut app, key_event(Key::F13, true, false));
    assert_eq!(app.graph.presses().len(), 1, "let go, the key is bound");
    frame(&ctx, &mut app, key_event(Key::F13, true, true));
    assert_eq!(app.graph.presses().len(), 1, "and repeats as any other");
    frame(&ctx, &mut app, key_event(Key::F13, false, false));

    // Held while the window loses the focus, its release never
    // arrives: the next press is a press.
    waiting_for(&mut app, mean, Place::Add);
    settle(&ctx, &mut app);
    frame(&ctx, &mut app, key_event(Key::F14, true, false));
    assert_eq!(saved(&app), [("graph_mean", vec!["M", "F13", "F14"])]);
    frame(&ctx, &mut app, vec![egui::Event::WindowFocused(false)]);
    frame(&ctx, &mut app, vec![egui::Event::WindowFocused(true)]);
    frame(&ctx, &mut app, key_event(Key::F14, true, false));
    assert_eq!(app.graph.presses().len(), 1, "the key stayed swallowed");
}

/// Esc held past the wait it cancels does not go on to close the modal.
#[test]
fn esc_held_past_a_cancelled_wait_does_not_close_the_modal() {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    settle(&ctx, &mut app);
    frame(&ctx, &mut app, key_event(Key::Escape, true, false));
    assert_eq!(state(&app), Editing::Resting);
    frame(&ctx, &mut app, key_event(Key::Escape, true, true));
    assert!(app.shortcut_help.open, "the held Esc closed the modal");
    frame(&ctx, &mut app, key_event(Key::Escape, false, false));
    frame(&ctx, &mut app, key_event(Key::Escape, true, false));
    assert!(!app.shortcut_help.open);
}

fn waiting_for(app: &mut App, shortcut: Shortcut, place: Place) -> Slot {
    let slot = Slot { shortcut, place };
    app.shortcut_help.editor.as_mut().unwrap().state = Editing::Capturing {
        slot,
        global: false,
        refused: None,
    };
    slot
}

/// The keys that are an action's while nothing waits are the waiting
/// chip's: quit is refused without quitting, and Esc ends the wait
/// without closing the modal.
#[test]
fn the_fixed_keys_neither_act_nor_bind_and_esc_cancels() {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
    settle(&ctx, &mut app);

    let quit = tap(&ctx, &mut app, Key::Q, CTRL);
    assert!(!quit.closes, "Ctrl+Q quit while a chip waited for a key");
    assert!(quit.says("Ctrl+Q quits the app and can't be reassigned."));
    assert!(matches!(state(&app), Editing::Capturing { slot: s, .. } if s == slot));

    let close = tap(&ctx, &mut app, Key::W, CTRL);
    assert!(!close.closes && app.shortcut_help.open);
    assert!(close.says("Ctrl+W closes this dialog or the window and can't be reassigned."));

    for (key, modifiers, reason) in [
        (
            Key::Tab,
            Modifiers::NONE,
            "Tab moves between controls and can't be a shortcut.",
        ),
        (
            Key::Enter,
            Modifiers::NONE,
            "Enter presses the control that has the focus and can't be a shortcut.",
        ),
        (
            Key::Z,
            CTRL,
            "Ctrl+Z edits text in a field and can't be a shortcut.",
        ),
        (
            Key::Plus,
            CTRL,
            "Ctrl+Plus is zoom and can't be reassigned.",
        ),
    ] {
        let refused = tap(&ctx, &mut app, key, modifiers);
        assert!(refused.says(reason), "{key:?}: no {reason:?}");
        assert_eq!(refused.focused(), Some(MARKER_WAITING), "{key:?}");
    }
    // Ctrl+C never arrives as a key.
    frame(&ctx, &mut app, vec![egui::Event::Copy]);
    assert!(settle(&ctx, &mut app).says("Ctrl+C edits text in a field and can't be a shortcut."));
    assert_eq!(saved(&app), [], "a refused key was bound");

    let cancelled = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(state(&app), Editing::Resting);
    assert!(app.shortcut_help.open, "Esc closed the modal with the wait");
    assert!(app.shortcut_help.editor.is_some());
    assert_eq!(cancelled.focused(), Some(MARKER_N));
    assert_eq!(saved(&app), []);

    // With nothing waiting, Esc is the modal's again.
    tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.shortcut_help.open);
}

#[test]
fn a_key_in_use_is_asked_about_before_it_moves() {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    let asked = tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
    assert!(
        asked.says("Space is the key for “Pause / Resume”. Replace takes it from there."),
        "{:?}",
        asked.labels()
    );
    // On the answer that changes nothing, which comes first.
    assert_eq!(asked.focused(), Some("Cancel"));
    assert!(asked.centre("Cancel").x < asked.centre("Replace").x);
    assert_eq!(saved(&app), [], "the key moved before the answer");

    // Cancel, by its button and by Esc, changes nothing.
    click(&ctx, &mut app, "Cancel");
    assert_eq!((state(&app), saved(&app)), (Editing::Resting, vec![]));
    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
    let back = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!((state(&app), saved(&app)), (Editing::Resting, vec![]));
    assert!(app.shortcut_help.open);
    assert_eq!(back.focused(), Some(MARKER_ADD));

    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
    assert!(matches!(state(&app), Editing::Conflict { slot: s, .. } if s == slot));
    click(&ctx, &mut app, "Replace");
    assert_eq!(
        saved(&app),
        [("add_marker", vec!["N", "Space"]), ("pause", vec![])]
    );
    assert_eq!(state(&app), Editing::Resting);
}

/// A side button pressed and released while the pointer is over the
/// list, then the frames that settle it.
fn side_tap(
    ctx: &egui::Context,
    app: &mut App,
    button: egui::PointerButton,
    modifiers: Modifiers,
) -> TestFrame {
    let at = modal_rect(ctx).center();
    frame(ctx, app, button_tap(at, button, modifiers));
    settle(ctx, app)
}

/// A side button is given as a key is: pressed while the chip waits.
/// The press is the key and no click: it neither ends the wait nor
/// fires what the button was just bound to.
#[test]
fn a_side_button_pressed_for_a_waiting_chip_is_bound() {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
    let waiting = settle(&ctx, &mut app);
    assert!(waiting.says(
        "Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself."
    ));
    let back = side_tap(&ctx, &mut app, egui::PointerButton::Extra1, Modifiers::NONE);
    assert_eq!(saved(&app), [("add_marker", vec!["Mouse4"])]);
    assert_eq!(state(&app), Editing::Resting);
    assert!(app.toasts.is_empty(), "the press went on to place a marker");
    // The chip and what a screen reader says for it.
    let chip = "Add a marker at the reading on screen: Mouse back. Press Enter to change, Delete or Backspace to remove";
    assert_eq!(back.focused(), Some(chip), "{:?}", back.labels());

    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    settle(&ctx, &mut app);
    let forward = side_tap(&ctx, &mut app, egui::PointerButton::Extra2, CTRL);
    assert_eq!(saved(&app), [("add_marker", vec!["Mouse4", "Ctrl+Mouse5"])]);
    assert!(forward.has(
        "Add a marker at the reading on screen: Ctrl+Mouse forward. Press Enter to change, Delete or Backspace to remove"
    ));
}

/// The buttons that click still end the wait, and bind nothing.
#[test]
fn a_click_still_cancels_the_wait() {
    for button in [
        egui::PointerButton::Primary,
        egui::PointerButton::Secondary,
        egui::PointerButton::Middle,
    ] {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
        settle(&ctx, &mut app);
        // On the modal's own margin: nothing there to act on the click.
        let at = modal_rect(&ctx).left_top() + vec2(3.0, 3.0);
        for events in click_frames(at, button) {
            frame(&ctx, &mut app, events);
        }
        assert_eq!(state(&app), Editing::Resting, "{button:?}");
        assert_eq!(saved(&app), [], "{button:?}");
        assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
    }
}

/// A side button that is another action's is asked about as a key is,
/// and Replace leaves that action its other key.
#[test]
fn a_side_button_in_use_is_asked_about_before_it_moves() {
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "pause", &["Space", "Mouse4"]);
    settle(&ctx, &mut app);
    let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    settle(&ctx, &mut app);
    let asked = side_tap(&ctx, &mut app, egui::PointerButton::Extra1, Modifiers::NONE);
    assert!(
        asked.says("Mouse back is the key for “Pause / Resume”. Replace takes it from there."),
        "{:?}",
        asked.labels()
    );
    assert!(matches!(state(&app), Editing::Conflict { slot: s, .. } if s == slot));
    assert_eq!(saved(&app), [("pause", vec!["Space", "Mouse4"])]);
    // The same button with Ctrl held is another chord, and free.
    click(&ctx, &mut app, "Cancel");
    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    settle(&ctx, &mut app);
    side_tap(&ctx, &mut app, egui::PointerButton::Extra1, CTRL);
    assert_eq!(state(&app), Editing::Resting);

    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    settle(&ctx, &mut app);
    side_tap(&ctx, &mut app, egui::PointerButton::Extra1, Modifiers::NONE);
    click(&ctx, &mut app, "Replace");
    // Pause is back on its default key alone, which needs no entry.
    assert_eq!(
        saved(&app),
        [("add_marker", vec!["N", "Ctrl+Mouse4", "Mouse4"])]
    );
    assert_eq!(
        app.keymap.bound_keys(Shortcut::TogglePause),
        [Chord::new(Modifiers::NONE, Key::Space).into()]
    );
}

#[test]
fn a_row_resets_to_its_defaults() {
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "add_marker", &["N", "Space"]);
    save(&mut app, "pause", &[]);
    let before = settle(&ctx, &mut app);
    assert!(
        !before.has("Toggle recording: reset to the default keys"),
        "a row on its defaults offers a reset"
    );
    // Pause takes Space back from the action that was saved it.
    click(&ctx, &mut app, "Pause / Resume: reset to the default keys");
    assert_eq!(saved(&app), []);
}

#[test]
fn reset_all_asks_and_keeps_the_ids_it_does_not_know() {
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "add_marker", &["F13"]);
    save(&mut app, "meter:hold", &["F14"]);
    save(&mut app, "from_another_build", &["F15"]);
    let asked = click(&ctx, &mut app, RESET);
    assert!(asked.says(RESET_ASK));
    assert!(asked.says("The keys you set are lost."));
    assert!(app.reset_prompt_open());
    assert_eq!(app.settings.keybindings.len(), 3, "reset before the answer");
    // The keyboard is on the answer that changes nothing, which comes
    // first.
    assert_eq!(asked.focused(), Some("Keep my keys"));
    assert!(asked.centre("Keep my keys").x < asked.centre("Reset every shortcut").x);
    let kept = click(&ctx, &mut app, "Keep my keys");
    assert_eq!(app.settings.keybindings.len(), 3);
    assert_eq!(kept.focused(), Some(RESET));
    assert!(app.toasts.is_empty());

    // Esc answers no too, and so does Ctrl+W: each closes the prompt
    // and leaves the editor under it open.
    click(&ctx, &mut app, RESET);
    let back = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.reset_prompt_open());
    assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
    click(&ctx, &mut app, RESET);
    let closed = tap(&ctx, &mut app, Key::W, CTRL);
    assert!(!closed.closes && !app.reset_prompt_open());
    assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
    assert_eq!(closed.focused(), Some(RESET));

    // Under the prompt the editor's keys are out of reach: Delete does
    // not remove the key that had the focus, nor End scroll the list.
    let first = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Key(0),
    };
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
    settle(&ctx, &mut app);
    app.ask_to_reset_shortcuts();
    settle(&ctx, &mut app);
    tap(&ctx, &mut app, Key::Delete, Modifiers::NONE);
    tap(&ctx, &mut app, Key::End, Modifiers::NONE);
    assert_eq!(app.settings.keybindings.len(), 3);
    assert_eq!(app.shortcut_help.scroll, crate::app::HelpScroll::None);
    tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(app.settings.keybindings.len(), 3);
    assert_eq!(back.focused(), Some(RESET));

    click(&ctx, &mut app, RESET);
    let done = click(&ctx, &mut app, "Reset every shortcut");
    assert_eq!(saved(&app), [("from_another_build", vec!["F15"])]);
    assert_eq!(
        app.toasts.messages(),
        ["Shortcuts are back to their defaults"]
    );
    // Nothing is left to reset: the button goes, and Done has the
    // keyboard. An id no action answers to does not bring it back.
    assert!(!done.has(RESET), "{:?}", done.labels());
    assert_eq!(done.focused(), Some("Done"));
}

const RESET: &str = "Reset shortcuts…";
const RESET_ASK: &str = "Put every shortcut back to its default?";

/// The reset is offered in the title row of the help and of the editor,
/// while there is something to reset, and asks from either with the
/// one prompt, over the view it was asked from.
#[test]
fn the_reset_is_offered_from_the_help_while_a_key_is_changed() {
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut app = test_app();
    app.shortcut_help.open = true;
    save(&mut app, "from_another_build", &["F15"]);
    let help = settle(&ctx, &mut app);
    assert!(help.says("Shortcuts & gestures") && !help.has(RESET));
    let editor = click(&ctx, &mut app, "Customize…");
    assert!(!editor.has(RESET), "offered with every key a default");

    // A meter button's key counts, whichever meter it is of.
    save(&mut app, "meter:save", &["F14"]);
    assert!(settle(&ctx, &mut app).has(RESET));
    let help = click(&ctx, &mut app, "Done");
    assert!(help.says("Shortcuts & gestures") && help.has(RESET));

    let asked = click(&ctx, &mut app, RESET);
    assert!(asked.says(RESET_ASK) && app.reset_prompt_open());
    assert!(app.shortcut_help.editor.is_none(), "the help was swapped");
    assert_eq!(asked.focused(), Some("Keep my keys"));
    let kept = click(&ctx, &mut app, "Keep my keys");
    assert_eq!(app.settings.keybindings.len(), 2);
    assert!(kept.says("Shortcuts & gestures") && !kept.says(RESET_ASK));
    assert_eq!(kept.focused(), Some(RESET));

    // Esc closes the prompt and not the help under it.
    click(&ctx, &mut app, RESET);
    let back = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(app.shortcut_help.open && !app.reset_prompt_open());
    assert_eq!(back.focused(), Some(RESET));

    click(&ctx, &mut app, RESET);
    let help = click(&ctx, &mut app, "Reset every shortcut");
    assert_eq!(saved(&app), [("from_another_build", vec!["F15"])]);
    assert_eq!(
        app.toasts.messages(),
        ["Shortcuts are back to their defaults"]
    );
    assert!(help.says("Shortcuts & gestures") && !help.has(RESET));
    assert_eq!(help.focused(), Some("Customize…"));
}

/// The help's last note counts the actions that have no key, which its
/// tables leave out, and its link opens the editor that gives them one.
/// With a key for each the note is gone.
#[test]
fn the_keyless_note_counts_and_opens_the_editor() {
    let (ctx, mut app) = editor_app(test_app());
    app.shortcut_help.editor = None;
    let screen = at(2000.0, 1400.0);
    let help = settle_on(&ctx, &mut app, screen);
    let count = app.keyless_actions();
    assert!(count >= 6, "the six jumps with no default key: {count}");
    text_rect(&help, &format!("{count} more actions have no key yet."));
    let link = node_rect(&help.nodes, |n| {
        n.label() == Some("Customize…") && n.role() == egui::accesskit::Role::Link
    })
    .expect("the note's link");
    for events in click_frames(link.center(), egui::PointerButton::Primary) {
        frame_on(&ctx, &mut app, screen, events);
    }
    assert!(
        app.shortcut_help.editor.is_some(),
        "the link opened nothing"
    );

    app.shortcut_help.editor = None;
    let keyless: Vec<_> = Shortcut::all()
        .filter(|s| app.keymap.of(*s).next().is_none())
        .collect();
    for (i, shortcut) in keyless.iter().enumerate() {
        save(&mut app, shortcut.id(), &[&format!("F{}", 13 + i)]);
    }
    let help = settle_on(&ctx, &mut app, screen);
    assert_eq!(app.keyless_actions(), 0);
    assert!(
        !help.nodes.iter().any(
            |(_, n)| n.label() == Some("Customize…") && n.role() == egui::accesskit::Role::Link
        ),
        "the note stays with nothing to offer"
    );
}

/// A title row too narrow for the title beside the whole caption takes
/// the short one, by the room and not by the platform; the button keeps
/// its name and the row stays inside the window.
#[test]
fn a_narrow_title_row_shortens_the_reset_button() {
    for editing in [false, true] {
        let (ctx, mut app) = editor_app(test_app());
        if !editing {
            app.shortcut_help.editor = None;
        }
        save(&mut app, "add_marker", &["F13"]);
        let screen = at(300.0, 260.0);
        let frame = settle_on(&ctx, &mut app, screen);
        let rect = modal_rect(&ctx);
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        let other = if editing { "Done" } else { "Customize…" };
        for label in [RESET, other, "Close keyboard shortcuts"] {
            // The button, not the link of the same name under the tables.
            let button = node_rect(&frame.nodes, |n| {
                n.label() == Some(label) && n.role() == egui::accesskit::Role::Button
            })
            .unwrap_or_else(|| panic!("no {label:?}; {:?}", frame.labels()));
            assert!(rect.contains_rect(button), "{label:?} at {button:?}");
        }
        let width = |frame: &TestFrame| {
            node_rect(&frame.nodes, |n| n.label() == Some(RESET))
                .expect("the reset button")
                .width()
        };
        let narrow = width(&frame);
        let wide = width(&settle_on(&ctx, &mut app, at(1000.0, 700.0)));
        assert!(narrow < wide, "{narrow} against {wide}");
    }
}

/// Tab walks the title row's buttons as they read, the close button
/// last: it takes widgets in the order they are made.
#[test]
fn tab_walks_the_title_row_left_to_right() {
    for editing in [false, true] {
        let (ctx, mut app) = editor_app(test_app());
        if !editing {
            app.shortcut_help.editor = None;
        }
        save(&mut app, "add_marker", &["F13"]);
        settle(&ctx, &mut app);
        let other = if editing { "Done" } else { "Customize…" };
        let row = [RESET, other, "Close keyboard shortcuts"];
        let mut walked = Vec::new();
        for _ in 0..200 {
            let frame = tap(&ctx, &mut app, Key::Tab, Modifiers::NONE);
            let focused = frame.focused().map(str::to_owned);
            if let Some(label) = focused.filter(|l| row.contains(&l.as_str())) {
                if walked.contains(&label) {
                    break;
                }
                walked.push(label);
            }
        }
        // The walk starts wherever the focus was: it is a ring.
        let start = walked.iter().position(|l| l == RESET).expect("the reset");
        walked.rotate_left(start);
        assert_eq!(walked, row);
    }
}

/// A key given to a meter button is listed in the help too, under the
/// editor's heading for them.
#[test]
fn the_help_lists_a_meter_buttons_key() {
    let (ctx, mut app) = editor_app(test_app());
    app.shortcut_help.editor = None;
    save(&mut app, "meter:hold", &["F14"]);
    let help = settle(&ctx, &mut app);
    assert!(help.says("Meter buttons"), "{:?}", help.labels());
    assert!(help.says("Press HOLD on the meter"));
    assert!(help.says("F14"));
}

#[test]
fn the_meter_group_follows_the_meter() {
    let shown = |mut app: App| {
        app.shortcut_help.open = true;
        let (ctx, mut app) = editor_app(app);
        settle(&ctx, &mut app)
    };
    // Auto-detect, nothing connected: the shared buttons.
    let none = shown(test_app());
    assert!(none.says("Meter buttons"));
    assert!(
        none.says("Connect a meter, or pick one in Device, to list the keys of that model too.")
    );
    assert!(none.has("HOLD: add a key") && none.has("MAX/MIN \u{00D7}: add a key"));
    assert!(!none.has("Hz/%: add a key"));

    // The model picked in Device: its buttons, as it prints them.
    let mut picked = test_app();
    picked.settings.shared.device_family = "121gw".to_owned();
    let picked = shown(picked);
    assert!(
        picked.says("Meter buttons — EEVblog 121GW"),
        "{:?}",
        picked
            .nodes
            .iter()
            .filter_map(|(_, n)| n.value())
            .collect::<Vec<_>>()
    );
    assert!(picked.says("The buttons of this meter. Keys set for other models are kept."));
    assert!(picked.has("HOLD/AutoHOLD: add a key"));

    // A connected meter: its own keys with the shared ones.
    let mut connected = connected_to("ut61eplus");
    connected.settings.shared.device_family = "ut61eplus".to_owned();
    let connected = shown(connected);
    assert!(connected.says("Meter buttons — UNI-T UT61E+"));
    assert!(connected.has("HOLD: add a key") && connected.has("Hz/%: add a key"));
}

#[test]
fn keys_saved_for_other_meters_are_listed_and_removed() {
    let (ctx, mut app) = editor_app(test_app());
    app.settings.shared.device_family = "ut61eplus".to_owned();
    save(&mut app, "meter:hold", &["F13"]);
    assert!(!settle(&ctx, &mut app).says("Keys saved for other meters"));
    assert!(
        !settle(&ctx, &mut app).has("Keys saved for other meters"),
        "nothing saved for another meter"
    );

    save(&mut app, "meter:save", &["F14"]);
    save(&mut app, "meter:no_such_button", &["Ctrl+F15"]);
    // Closed until asked for.
    let closed = settle(&ctx, &mut app);
    assert!(!closed.has("Remove the keys saved for save"));
    let open = click(&ctx, &mut app, "Keys saved for other meters");
    assert!(open.says("save") && open.says("F14"));
    assert!(open.says("no_such_button") && open.says("Ctrl+F15"));
    assert!(!open.has("Remove the keys saved for hold"));

    // A key saved for another meter is still an action's.
    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    let asked = tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
    assert!(matches!(state(&app), Editing::Conflict { .. }));
    let line = asked
        .nodes
        .iter()
        .filter_map(|(_, n)| n.value())
        .find(|value| value.starts_with("F14 is the key for"));
    assert_eq!(
        line,
        Some("F14 is the key for “Press STORE on the meter”. Replace takes it from there.")
    );
    tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);

    click(&ctx, &mut app, "Remove the keys saved for save");
    assert_eq!(
        saved(&app),
        [
            ("meter:hold", vec!["F13"]),
            ("meter:no_such_button", vec!["Ctrl+F15"])
        ]
    );
}

/// A press that is taken for the waiting chip is nobody else's: no
/// shortcut fires on it, the list does not scroll and the focus stays.
#[test]
fn nothing_else_acts_on_a_key_while_a_chip_waits() {
    let (ctx, mut app) = editor_app(connected_to("ut61eplus"));
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
    for _ in 0..4 {
        frame_on(&ctx, &mut app, screen, vec![]);
    }
    waiting_for(&mut app, Shortcut::ConnectToggle, Place::Add);
    for _ in 0..3 {
        frame_on(&ctx, &mut app, screen, vec![]);
    }
    let top = |frame: &TestFrame| {
        let chip =
            "Connect / Disconnect: Ctrl+O. Press Enter to change, Delete or Backspace to remove";
        frame.centre(chip).y
    };
    let before = frame_on(&ctx, &mut app, screen, vec![]);
    assert_eq!(
        before.focused(),
        Some("Connect / Disconnect: press the key to use, Esc cancels")
    );
    assert!(app.toasts.is_empty());

    // N would add a marker; it becomes Connect's second key instead.
    frame_on(&ctx, &mut app, screen, key_tap(Key::N));
    // A marker, or the toast that says why there is none.
    assert!(app.toasts.is_empty(), "N went on to mark the reading");
    assert!(matches!(state(&app), Editing::Conflict { .. }));
    frame_on(&ctx, &mut app, screen, key_tap(Key::Escape));

    // An arrow would scroll the list and move the focus.
    waiting_for(&mut app, Shortcut::ConnectToggle, Place::Add);
    frame_on(&ctx, &mut app, screen, vec![]);
    frame_on(&ctx, &mut app, screen, key_tap(Key::ArrowDown));
    assert_eq!(app.shortcut_help.scroll, crate::app::HelpScroll::None);
    for _ in 0..5 {
        frame_on(&ctx, &mut app, screen, vec![]);
    }
    let after = frame_on(&ctx, &mut app, screen, vec![]);
    assert_eq!(top(&after), top(&before), "the arrow scrolled the list");
    assert_eq!(
        saved(&app),
        [("connect", vec!["Ctrl+O", "Down"])],
        "the arrow was not taken for the key"
    );
    assert_eq!(after.focused(), Some("Connect / Disconnect: add a key"));
    assert!(app.connection.state == crate::app::ConnectionState::Connected);
    assert!(!app.connection.paused);
}

/// The line under the list.
const NOTE: &str = "A key without Ctrl types into a note field instead while you are writing one.";

fn modal_rect(ctx: &egui::Context) -> Rect {
    egui::AreaState::load(ctx, egui::Id::unique("shortcut_help_modal"))
        .expect("the modal registers an area")
        .rect()
}

/// With room for every row the list shows whole, short of the height
/// the window caps it at, so nothing scrolls and no bar shows; in a
/// short window it scrolls between the title and the foot, which stay.
#[test]
fn the_list_scrolls_only_when_it_does_not_fit() {
    let last = "LIGHT: add a key";
    let (ctx, mut app) = editor_app(test_app());
    let whole = settle(&ctx, &mut app);
    let rect = modal_rect(&ctx);
    assert!(roomy().contains_rect(rect), "{rect:?}");
    assert!(
        rect.height() < roomy().height() - SCREEN_MARGIN - 1.0,
        "the editor {rect:?} is at the height cap: it scrolls with room to spare"
    );
    assert!(whole.has(last) && whole.says(NOTE));

    for screen in [vec2(600.0, 400.0), vec2(300.0, 260.0)] {
        let screen = Rect::from_min_size(Pos2::ZERO, screen);
        let (ctx, mut app) = editor_app(test_app());
        for _ in 0..6 {
            frame_on(&ctx, &mut app, screen, vec![]);
        }
        let top = frame_on(&ctx, &mut app, screen, vec![]);
        let rect = modal_rect(&ctx);
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        // A row scrolled out of view keeps its node, below the modal.
        let shows = |frame: &TestFrame, label| rect.contains(frame.centre(label));
        let foot = |frame: &TestFrame| rect.contains_rect(text_rect(frame, NOTE));
        assert!(!shows(&top, last), "the whole list fits {screen:?}");
        assert!(foot(&top) && shows(&top, "Done"), "{screen:?}");
        let done = top.centre("Done");

        frame_on(&ctx, &mut app, screen, key_tap(Key::End));
        for _ in 0..6 {
            frame_on(&ctx, &mut app, screen, vec![]);
        }
        let end = frame_on(&ctx, &mut app, screen, vec![]);
        assert!(
            shows(&end, last),
            "End did not reach the last row at {screen:?}"
        );
        assert!(foot(&end));
        assert_eq!(end.centre("Done"), done, "the title row scrolled");
    }
}

/// Every chip says which action and which key it is, and each button
/// with a glyph for a caption has a name.
#[test]
fn the_chips_are_named_for_a_screen_reader() {
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "toggle_recording", &["Ctrl+Shift+R"]);
    let frame = settle(&ctx, &mut app);
    for label in [
        MARKER_N,
        MARKER_ADD,
        "Connect / Disconnect: Ctrl+O. Press Enter to change, Delete or Backspace to remove",
        "Open shortcuts & gestures: F1. Press Enter to change, Delete or Backspace to remove",
        "Shorter time window: [. Press Enter to change, Delete or Backspace to remove",
        "Toggle recording: Ctrl+Shift+R. Press Enter to change, Delete or Backspace to remove",
        "Toggle recording: reset to the default keys",
        "HOLD: add a key",
        "Close keyboard shortcuts",
    ] {
        assert!(frame.has(label), "no {label:?}; {:?}", frame.labels());
    }
    // The fixed actions have no row.
    assert!(!frame.labels().iter().any(|l| l.starts_with("Quit")));
    assert!(!frame.labels().iter().any(|l| l.starts_with("Zoom")));
}

fn at(width: f32, height: f32) -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(width, height))
}

/// Enough frames on `screen` for the columns to be chosen, measured and
/// chosen again; the last one's tree.
fn settle_on(ctx: &egui::Context, app: &mut App, screen: Rect) -> TestFrame {
    for _ in 0..8 {
        frame_on(ctx, app, screen, vec![]);
    }
    frame_on(ctx, app, screen, vec![])
}

fn columns(app: &App) -> usize {
    app.shortcut_help.editor_layout.columns
}

/// Where the label reading `text` was drawn.
fn text_rect(frame: &TestFrame, text: &str) -> Rect {
    node_rect(&frame.nodes, |n| n.value() == Some(text))
        .unwrap_or_else(|| panic!("no {text:?} on screen"))
}

const HEADINGS: [&str; 4] = [
    "General",
    "Graph navigation",
    "Graph overlays",
    "Meter buttons",
];

/// The groups run down one column, then the next: each heading under the
/// one before it or at the top of the column to its right.
fn assert_groups_in_order(frame: &TestFrame) {
    let headings = HEADINGS.map(|heading| text_rect(frame, heading));
    for pair in headings.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let under = after.left() == before.left() && after.top() > before.top();
        let next_column = after.left() > before.left() && after.top() == headings[0].top();
        assert!(under || next_column, "{after:?} after {before:?}");
    }
}

/// The left edge of each column that holds a heading, and every group
/// whole under its own: each row starts at its heading's edge, below it.
fn column_edges(ctx: &egui::Context, app: &App, frame: &TestFrame) -> Vec<f32> {
    let mut edges: Vec<f32> = Vec::new();
    for (group, heading) in app.editor_groups(ctx).iter().zip(HEADINGS) {
        let heading = text_rect(frame, heading);
        for row in &group.rows {
            let label = text_rect(frame, &row.label);
            assert_eq!(
                label.left(),
                heading.left(),
                "{:?} left its group's column",
                row.label
            );
            assert!(label.top() > heading.top(), "{:?}", row.label);
        }
        if !edges.contains(&heading.left()) {
            edges.push(heading.left());
        }
    }
    edges
}

/// The height of the editor's modal in one column, where a window has
/// the room for that.
fn height_in_one_column() -> f32 {
    let (ctx, mut app) = editor_app(test_app());
    settle(&ctx, &mut app);
    assert_eq!(columns(&app), 1, "a 2400 pt window split the list");
    modal_rect(&ctx).height()
}

/// Inside the window, short of the height it is capped at — so nothing
/// scrolls and no bar shows — and centred.
fn assert_whole_and_centred(ctx: &egui::Context, screen: Rect) {
    let rect = modal_rect(ctx);
    assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
    assert!(
        rect.height() < screen.height() - SCREEN_MARGIN - 1.0,
        "the editor {rect:?} is at the height cap of {screen:?}: it scrolls"
    );
    assert!(
        (rect.center().x - screen.center().x).abs() < 1.0,
        "the editor {rect:?} is off centre"
    );
}

/// A window too narrow for two columns keeps the one that scrolls,
/// however short it is.
#[test]
fn a_narrow_window_keeps_one_column() {
    for screen in [at(600.0, 400.0), at(900.0, 300.0), at(300.0, 260.0)] {
        let (ctx, mut app) = editor_app(test_app());
        let frame = settle_on(&ctx, &mut app, screen);
        assert_eq!(columns(&app), 1, "{screen:?}");
        assert_eq!(column_edges(&ctx, &app, &frame).len(), 1, "{screen:?}");
        let rect = modal_rect(&ctx);
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
    }
}

/// A window too short for the list in one column and wide enough for
/// more shows it whole in the fewest columns that fit, the groups in
/// order down each. No group is ever split.
#[test]
fn a_wide_window_shows_the_groups_in_columns() {
    let one = height_in_one_column();
    let (ctx, mut app) = editor_app(test_app());
    let screen = at(2000.0, one - 40.0);
    let frame = settle_on(&ctx, &mut app, screen);
    assert_eq!(columns(&app), 2);
    let edges = column_edges(&ctx, &app, &frame);
    assert_eq!(edges.len(), 2, "{edges:?}");
    assert!((edges[1] - edges[0] - COLUMN_WIDTH - COLUMN_GAP - 8.0).abs() < 1.0);
    assert_groups_in_order(&frame);
    assert_whole_and_centred(&ctx, screen);
    let two = modal_rect(&ctx).height();

    let screen = at(2000.0, two - 40.0);
    let frame = settle_on(&ctx, &mut app, screen);
    assert_eq!(columns(&app), 3);
    let edges = column_edges(&ctx, &app, &frame);
    assert_eq!(edges.len(), 3, "{edges:?}");
    assert_eq!(edges[2] - edges[1], edges[1] - edges[0], "uneven columns");
    assert_groups_in_order(&frame);
    assert_whole_and_centred(&ctx, screen);

    // The same height in a window that holds only two: two, scrolling.
    let screen = at(1100.0, two - 40.0);
    let frame = settle_on(&ctx, &mut app, screen);
    assert_eq!(columns(&app), 2);
    assert_eq!(column_edges(&ctx, &app, &frame).len(), 2);
    let rect = modal_rect(&ctx);
    assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
    // And the layout does not flip from frame to frame.
    for _ in 0..5 {
        frame_on(&ctx, &mut app, screen, vec![]);
        assert_eq!((columns(&app), modal_rect(&ctx)), (2, rect));
    }
}

/// The lines that open under a row while it is edited make its column
/// taller than the window has room for: the list scrolls, in the columns
/// it had, and nothing moves sideways.
#[test]
fn the_columns_stay_while_a_key_is_waited_for_or_asked_about() {
    let one = height_in_one_column();
    let (ctx, mut app) = editor_app(test_app());
    settle_on(&ctx, &mut app, at(2000.0, one - 40.0));
    // Two columns with no room to spare, in a window wide enough for
    // three.
    let screen = at(2000.0, modal_rect(&ctx).height() + SCREEN_MARGIN + 1.0);
    let resting = settle_on(&ctx, &mut app, screen);
    assert_eq!(columns(&app), 2);
    assert_whole_and_centred(&ctx, at(2000.0, screen.height() + 2.0));
    let edges = column_edges(&ctx, &app, &resting);
    let rect = modal_rect(&ctx);
    let capped = |ctx: &egui::Context| {
        let now = modal_rect(ctx);
        assert_eq!((now.left(), now.right()), (rect.left(), rect.right()));
        assert!(screen.contains_rect(now), "{now:?} outside {screen:?}");
        now.height() >= screen.height() - SCREEN_MARGIN - 1.0
    };

    // In the taller column, the graph's.
    let graph = Shortcut::editable_graph().next().expect("a graph action");
    waiting_for(&mut app, graph, Place::Add);
    let waiting = settle_on(&ctx, &mut app, screen);
    assert!(matches!(state(&app), Editing::Capturing { .. }));
    assert_eq!(columns(&app), 2, "the wait for a key changed the columns");
    assert_eq!(column_edges(&ctx, &app, &waiting), edges);
    assert!(capped(&ctx), "the line under the row took no room");

    frame_on(&ctx, &mut app, screen, key_tap(Key::Space));
    let asked = settle_on(&ctx, &mut app, screen);
    assert!(matches!(state(&app), Editing::Conflict { .. }));
    assert_eq!(columns(&app), 2, "the question changed the columns");
    assert_eq!(column_edges(&ctx, &app, &asked), edges);
    assert!(capped(&ctx));
    // The question and its answers are in view.
    assert!(modal_rect(&ctx).contains(asked.centre("Replace")));
    assert!(modal_rect(&ctx).contains(asked.centre("Cancel")));

    frame_on(&ctx, &mut app, screen, key_tap(Key::Escape));
    let back = settle_on(&ctx, &mut app, screen);
    assert_eq!(state(&app), Editing::Resting);
    assert_eq!(columns(&app), 2);
    assert_eq!(column_edges(&ctx, &app, &back), edges);
    assert_eq!(modal_rect(&ctx), rect);
}

/// Tab runs down the first column before it enters the second.
#[test]
fn tab_walks_a_column_before_the_next() {
    let one = height_in_one_column();
    let (ctx, mut app) = editor_app(test_app());
    let screen = at(2000.0, one - 40.0);
    let frame = settle_on(&ctx, &mut app, screen);
    assert_eq!(columns(&app), 2);
    // The last group is in the last column, whichever others are.
    let second = text_rect(&frame, "Meter buttons").left();
    let mut entered = false;
    let mut last = frame.focused().map(str::to_owned);
    for _ in 0..200 {
        frame_on(&ctx, &mut app, screen, key_tap(Key::Tab));
        let frame = frame_on(&ctx, &mut app, screen, vec![]);
        let Some(label) = frame.focused() else { break };
        let x = frame.centre(label).x;
        if label.contains(':') {
            assert!(
                !(entered && x < second),
                "Tab went back to the first column, from {last:?} to {label:?}"
            );
            entered |= x >= second;
        }
        last = Some(label.to_owned());
        // The last chip of the last group: Tab wraps to the title row.
        if label == "LIGHT: add a key" {
            break;
        }
    }
    assert!(entered, "Tab never reached the second column");
    assert_eq!(last.as_deref(), Some("LIGHT: add a key"));
}

const MARKER_REMOVE: &str = "Add a marker at the reading on screen: remove N";

/// The pointer's way to remove a key: the "×" joined to it.
#[test]
fn the_cross_beside_a_key_removes_it() {
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "add_marker", &["N", "F13"]);
    let before = settle(&ctx, &mut app);
    // Joined to its key, at its right.
    let (key, cross) = (before.centre(MARKER_N), before.centre(MARKER_REMOVE));
    assert!(cross.x > key.x && cross.y == key.y, "{key:?} {cross:?}");
    // Not on the "+".
    assert!(!before.labels().iter().any(|l| l.contains("remove add")));
    assert_eq!(
        before
            .labels()
            .iter()
            .filter(|l| l.starts_with("Add a marker at the reading on screen: remove"))
            .count(),
        2
    );

    let after = click(&ctx, &mut app, MARKER_REMOVE);
    assert_eq!(saved(&app), [("add_marker", vec!["F13"])]);
    assert_eq!(state(&app), Editing::Resting);
    assert!(!after.has(MARKER_REMOVE));
    click(
        &ctx,
        &mut app,
        "Add a marker at the reading on screen: remove F13",
    );
    assert_eq!(saved(&app), [("add_marker", vec![])]);
}

/// The "×" is the pointer's: Tab goes from a key to the next key or the
/// "+", and the chip that waits for its key or its answer has none.
#[test]
fn tab_skips_the_cross_and_a_waiting_chip_has_none() {
    let (ctx, mut app) = editor_app(test_app());
    let first = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Key(0),
    };
    settle(&ctx, &mut app);
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
    assert_eq!(settle(&ctx, &mut app).focused(), Some(MARKER_N));
    let next = tap(&ctx, &mut app, Key::Tab, Modifiers::NONE);
    assert_eq!(next.focused(), Some(MARKER_ADD));

    waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
    let waiting = settle(&ctx, &mut app);
    assert!(waiting.has(MARKER_WAITING) && !waiting.has(MARKER_REMOVE));
    // Still there on the other rows.
    assert!(waiting.has("Pause / Resume: remove Space"));
    let asked = tap(&ctx, &mut app, Key::Space, Modifiers::NONE);
    assert!(matches!(state(&app), Editing::Conflict { .. }));
    assert!(!asked.has(MARKER_REMOVE));
}

/// Delete and Backspace remove the key that has the focus; pressed for
/// a chip that was clicked, and so waits for its key, they are that key.
#[test]
fn delete_pressed_for_a_clicked_key_is_bound() {
    let (ctx, mut app) = editor_app(test_app());
    click(&ctx, &mut app, MARKER_N);
    assert!(matches!(state(&app), Editing::Capturing { .. }));
    tap(&ctx, &mut app, Key::Delete, Modifiers::NONE);
    assert_eq!(saved(&app), [("add_marker", vec!["Delete"])]);
    assert_eq!(state(&app), Editing::Resting);

    waiting_for(&mut app, Shortcut::AddMarker, Place::Add);
    tap(&ctx, &mut app, Key::Backspace, Modifiers::NONE);
    assert_eq!(saved(&app), [("add_marker", vec!["Delete", "Backspace"])]);
}

/// The chords that edit text are refused in whichever shape they come:
/// as keys, or as the clipboard events egui-winit makes of three of
/// them. Ctrl+V with nothing to paste comes as its release alone.
#[test]
fn every_text_editing_chord_is_refused_in_every_shape() {
    let refused = |events: Vec<egui::Event>, key: &str| {
        let (ctx, mut app) = editor_app(test_app());
        settle(&ctx, &mut app);
        let slot = waiting_for(&mut app, Shortcut::AddMarker, Place::Key(0));
        settle(&ctx, &mut app);
        frame(&ctx, &mut app, events);
        let after = settle(&ctx, &mut app);
        let line = format!("Ctrl+{key} edits text in a field and can't be a shortcut.");
        assert!(after.says(&line), "no {line:?}");
        assert!(
            matches!(state(&app), Editing::Capturing { slot: s, refused: Some(_), .. } if s == slot),
            "Ctrl+{key}: {:?}",
            state(&app)
        );
        assert_eq!(saved(&app), [], "Ctrl+{key} was bound");
        assert_eq!(after.focused(), Some(MARKER_WAITING));
    };
    for (key, name) in [
        (Key::C, "C"),
        (Key::X, "X"),
        (Key::V, "V"),
        (Key::Z, "Z"),
        (Key::Y, "Y"),
        (Key::A, "A"),
    ] {
        refused(key_tap_with(key, CTRL), name);
    }
    refused(vec![egui::Event::Copy], "C");
    refused(vec![egui::Event::Cut], "X");
    refused(vec![egui::Event::Paste("text".to_owned())], "V");
    let image = std::sync::Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::WHITE));
    refused(vec![egui::Event::PasteImage(image)], "V");
    // Nothing to paste: egui-winit swallows the press and sends no
    // event for it, so the release is all there is.
    let release = egui::Event::Key {
        key: Key::V,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: CTRL,
    };
    refused(vec![release], "V");
}

#[test]
fn the_instructions_name_the_pointer_way() {
    let (ctx, mut app) = editor_app(test_app());
    let frame = settle(&ctx, &mut app);
    assert!(frame.says("Click a key to change it, × to remove it, + to add one."));
}

// --- Global keys ---

use crate::app::shortcuts::global_keys::fake::Handle;
use crate::app::shortcuts::global_keys::{GlobalKeys, MARK};
use crate::app::shortcuts::key_layout;

const RECORD_R: &str =
    "Toggle recording: Ctrl+R. Press Enter to change, Delete or Backspace to remove";
const RECORD_ADD: &str = "Toggle recording: add a key";
const RECORD_WAITING: &str = "Toggle recording: press the key to use, Esc cancels";
const RECORD_F13_GLOBAL: &str = "Toggle recording: F13, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";

fn record_add() -> Slot {
    Slot {
        shortcut: Shortcut::ToggleRecording,
        place: Place::Add,
    }
}

/// The editor where the system holds global keys.
fn global_editor() -> (egui::Context, App, Handle) {
    let system = Handle::default();
    let mut app = test_app();
    app.global_keys = GlobalKeys::with(system.backend());
    let (ctx, app) = editor_app(app);
    (ctx, app, system)
}

fn f(key: Key) -> Chord {
    Chord::new(Modifiers::NONE, key)
}

/// Where no key can be global the "+" adds a key as it always did,
/// with no menu to pass through.
#[test]
fn plus_adds_a_key_directly_where_no_key_can_be_global() {
    let (ctx, mut app) = editor_app(test_app());
    let waiting = click(&ctx, &mut app, RECORD_ADD);
    assert_eq!(
        state(&app),
        Editing::Capturing {
            slot: record_add(),
            global: false,
            refused: None
        }
    );
    assert!(!waiting.has("Add a global key…"));
}

#[test]
fn plus_opens_a_menu_and_a_global_key_is_added_from_it() {
    let (ctx, mut app, system) = global_editor();
    let menu = click(&ctx, &mut app, RECORD_ADD);
    assert_eq!(
        state(&app),
        Editing::Choosing {
            shortcut: Shortcut::ToggleRecording
        }
    );
    assert!(menu.has("Add a key") && menu.has("Add a global key…"));
    assert_eq!(menu.focused(), Some("Add a key"), "{:?}", menu.labels());

    let waiting = click(&ctx, &mut app, "Add a global key…");
    assert_eq!(
        state(&app),
        Editing::Capturing {
            slot: record_add(),
            global: true,
            refused: None
        }
    );
    assert!(!waiting.has("Add a global key…"), "the menu stayed open");
    assert_eq!(waiting.focused(), Some(RECORD_WAITING));
    assert!(waiting.says(
        "Press the key to use while another app has the focus. Esc cancels. If nothing happens, the system keeps that key for itself."
    ));

    let done = tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );
    assert_eq!(system.held(), [f(Key::F13)]);
    assert!(done.has(RECORD_F13_GLOBAL), "{:?}", done.labels());
    assert_eq!(done.focused(), Some(RECORD_ADD));
    // A function key is nobody's to type: nothing to warn of.
    assert!(
        !done
            .nodes
            .iter()
            .any(|(_, n)| { n.value().is_some_and(|text| text.contains("no other app")) })
    );
}

/// The first choice adds a key of the window's own.
#[test]
fn the_menus_first_choice_adds_an_ordinary_key() {
    let (ctx, mut app, system) = global_editor();
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a key");
    tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
    assert_eq!(saved(&app), [("toggle_recording", vec!["Ctrl+R", "F13"])]);
    assert_eq!(system.held(), []);
}

/// A global key saved for another meter is written as a row's is: its
/// key under the mark, not the settings' own spelling of it.
#[test]
fn a_global_key_saved_for_another_meter_is_marked() {
    let (ctx, mut app) = editor_app(test_app());
    app.settings.shared.device_family = "ut61eplus".to_owned();
    save(&mut app, "meter:save", &["F14", "Global+Ctrl+F15"]);
    let open = click(&ctx, &mut app, "Keys saved for other meters");
    let keys = format!("F14 / {} Ctrl+F15", global_keys::MARK);
    let said: Vec<_> = open.nodes.iter().filter_map(|(_, n)| n.value()).collect();
    assert!(open.says(&keys), "{said:?}");
}

/// The menu by keyboard: Enter on "+" opens it with the keyboard on its
/// first choice, the arrows move between the two and stop at the ends,
/// Enter picks, and Esc or Tab leaves for the "+".
#[test]
fn the_menu_is_used_from_the_keyboard() {
    let (ctx, mut app, _system) = global_editor();
    settle(&ctx, &mut app);
    app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(record_add()));
    assert_eq!(settle(&ctx, &mut app).focused(), Some(RECORD_ADD));
    let choosing = Editing::Choosing {
        shortcut: Shortcut::ToggleRecording,
    };

    let menu = tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(state(&app), choosing);
    assert_eq!(menu.focused(), Some("Add a key"));
    let down = tap(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(down.focused(), Some("Add a global key…"));
    let end = tap(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(end.focused(), Some("Add a global key…"));
    let up = tap(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(up.focused(), Some("Add a key"));
    let top = tap(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(top.focused(), Some("Add a key"));

    // Esc leaves the menu, and not the editor under it.
    let left = tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(state(&app), Editing::Resting);
    assert!(app.shortcut_help.open && app.shortcut_help.editor.is_some());
    assert_eq!(left.focused(), Some(RECORD_ADD));
    assert!(!left.has("Add a global key…"));

    // So does Tab, in either direction, without walking on.
    for held in [Modifiers::NONE, Modifiers::SHIFT] {
        tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(state(&app), choosing);
        let left = tap(&ctx, &mut app, Key::Tab, held);
        assert_eq!(state(&app), Editing::Resting);
        assert_eq!(left.focused(), Some(RECORD_ADD));
    }

    // Down and Enter: the second choice.
    tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    tap(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
    tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(
        state(&app),
        Editing::Capturing {
            slot: record_add(),
            global: true,
            refused: None
        }
    );
    tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+F14"])]
    );
    assert!(saved(&app).len() == 1, "nothing saved behind the menu");
}

/// A click elsewhere closes the menu, and so does "+" again.
#[test]
fn a_click_elsewhere_closes_the_menu() {
    let (ctx, mut app, _system) = global_editor();
    click(&ctx, &mut app, RECORD_ADD);
    assert!(matches!(state(&app), Editing::Choosing { .. }));
    // On the title, which is no control.
    let title = text_rect(&settle(&ctx, &mut app), "Customize shortcuts").center();
    for events in click_frames(title, egui::PointerButton::Primary) {
        frame(&ctx, &mut app, events);
    }
    let closed = settle(&ctx, &mut app);
    assert_eq!(state(&app), Editing::Resting);
    assert!(!closed.has("Add a global key…"));

    click(&ctx, &mut app, RECORD_ADD);
    assert!(matches!(state(&app), Editing::Choosing { .. }));
    click(&ctx, &mut app, RECORD_ADD);
    assert_eq!(state(&app), Editing::Resting);
    assert!(saved(&app).is_empty());
}

/// The menu is no stop of its own: Tab from the key before "+" still
/// lands on "+", and from "+" on the next row.
#[test]
fn the_rows_tab_order_is_what_it_was() {
    let walk = |ctx: &egui::Context, app: &mut App| {
        settle(ctx, app);
        let first = Slot {
            shortcut: Shortcut::ToggleRecording,
            place: Place::Key(0),
        };
        app.shortcut_help.editor.as_mut().unwrap().focus = Some(Target::Slot(first));
        let mut stops = vec![settle(ctx, app).focused().map(str::to_owned)];
        for _ in 0..2 {
            let next = tap(ctx, app, Key::Tab, Modifiers::NONE);
            stops.push(next.focused().map(str::to_owned));
        }
        stops
    };
    let (ctx, mut app) = editor_app(test_app());
    let plain = walk(&ctx, &mut app);
    let (ctx, mut app, _system) = global_editor();
    let with_menu = walk(&ctx, &mut app);
    assert_eq!(plain, with_menu);
    assert_eq!(plain[0].as_deref(), Some(RECORD_R));
    assert_eq!(plain[1].as_deref(), Some(RECORD_ADD));
    assert!(
        plain[2]
            .as_deref()
            .is_some_and(|l| l.starts_with("Export CSV…"))
    );
}

/// A side button of the mouse pressed for a global key is refused, and
/// the wait goes on.
#[test]
fn a_side_button_is_refused_as_a_global_key() {
    let (ctx, mut app, _system) = global_editor();
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    let centre = roomy().center();
    frame(
        &ctx,
        &mut app,
        button_tap(centre, egui::PointerButton::Extra1, Modifiers::NONE),
    );
    let refused = settle(&ctx, &mut app);
    assert!(matches!(
        state(&app),
        Editing::Capturing {
            global: true,
            refused: Some((_, Unbindable::SideButtonGlobal)),
            ..
        }
    ));
    assert!(
        refused.says("Mouse back is a mouse button, and only a key can be a global key."),
        "{:?}",
        refused
            .nodes
            .iter()
            .filter_map(|(_, n)| n.value())
            .collect::<Vec<_>>()
    );
    assert!(saved(&app).is_empty());
}

/// A global key that is another action's key is asked about like any
/// other, and Replace moves it with its kind.
#[test]
fn a_global_key_in_use_is_asked_about() {
    let (ctx, mut app, system) = global_editor();
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    let asked = tap(&ctx, &mut app, Key::N, Modifiers::NONE);
    assert!(matches!(
        state(&app),
        Editing::Conflict {
            holder: Shortcut::AddMarker,
            ..
        }
    ));
    assert!(asked.says(
        "N is the key for “Add a marker at the reading on screen”. Replace takes it from there."
    ));
    click(&ctx, &mut app, "Replace");
    assert_eq!(
        saved(&app),
        [
            ("add_marker", vec![]),
            ("toggle_recording", vec!["Ctrl+R", "Global+N"])
        ]
    );
    assert_eq!(system.held(), [f(Key::N)]);

    // And the reverse: the global key pressed for another action's
    // ordinary key. The system gave it back for the wait, so the press
    // arrives.
    click(&ctx, &mut app, MARKER_ADD);
    click(&ctx, &mut app, "Add a key");
    assert_eq!(system.held(), [], "held while a key is waited for");
    tap(&ctx, &mut app, Key::N, Modifiers::NONE);
    assert!(matches!(
        state(&app),
        Editing::Conflict {
            holder: Shortcut::ToggleRecording,
            ..
        }
    ));
    click(&ctx, &mut app, "Replace");
    assert_eq!(saved(&app), []);
    settle(&ctx, &mut app);
    assert_eq!(system.held(), []);
}

/// While a chip waits the system holds no key, and holds them again
/// once the wait is over.
#[test]
fn the_global_keys_are_given_back_while_a_chip_waits() {
    let (ctx, mut app, system) = global_editor();
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    settle(&ctx, &mut app);
    assert_eq!(system.held(), [f(Key::F13)]);
    click(&ctx, &mut app, RECORD_F13_GLOBAL);
    assert!(matches!(
        state(&app),
        Editing::Capturing { global: true, .. }
    ));
    assert_eq!(system.held(), []);
    // Its own key pressed again changes nothing, and it is held again.
    tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );
    settle(&ctx, &mut app);
    assert_eq!(system.held(), [f(Key::F13)]);
    // A key changed stays the kind it was.
    click(&ctx, &mut app, RECORD_F13_GLOBAL);
    tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+F14"])]
    );
    settle(&ctx, &mut app);
    assert_eq!(system.held(), [f(Key::F14)]);
}

/// `key` pressed and released where a US keyboard has `position`: on
/// AZERTY, `A` at `Q`.
fn tap_at(ctx: &egui::Context, app: &mut App, key: Key, position: Key) -> TestFrame {
    let events = [true, false].map(|pressed| egui::Event::Key {
        key,
        physical_key: Some(position),
        pressed,
        repeat: false,
        modifiers: CTRL | Modifiers::ALT,
    });
    frame(ctx, app, events.to_vec());
    settle(ctx, app)
}

/// A global key remembers where on the keyboard it was pressed, for a
/// system that holds a key by its place; the chip and the file name
/// the key by what it types. A key of the window's own remembers it
/// too, even where a US keyboard has the key there: it answers there.
#[test]
fn a_global_key_remembers_where_it_was_pressed() {
    let (ctx, mut app, system) = global_editor();
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    let done = tap_at(&ctx, &mut app, Key::A, Key::Q);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@Q"])]
    );
    let chip = "Toggle recording: Ctrl+Alt+A, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
    assert!(done.has(chip), "{:?}", done.labels());
    let ctrl_alt_a = Chord::new(CTRL | Modifiers::ALT, Key::A);
    assert_eq!(system.held(), [ctrl_alt_a]);
    assert_eq!(system.last_position(), Some(Key::Q));

    // Given again by a press elsewhere, it is held there.
    click(&ctx, &mut app, chip);
    tap_at(&ctx, &mut app, Key::A, Key::W);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@W"])]
    );
    assert_eq!(system.held(), [ctrl_alt_a]);
    assert_eq!(system.last_position(), Some(Key::W));

    // Pressed where a US keyboard has it, there is nothing to keep;
    // nor where the system does not say where.
    click(&ctx, &mut app, chip);
    tap_at(&ctx, &mut app, Key::A, Key::A);
    let plain = [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A"])];
    assert_eq!(saved(&app), plain);
    assert_eq!(system.last_position(), None);
    click(&ctx, &mut app, chip);
    tap_at(&ctx, &mut app, Key::A, Key::Q);
    click(&ctx, &mut app, chip);
    tap(&ctx, &mut app, Key::A, CTRL | Modifiers::ALT);
    assert_eq!(saved(&app), plain);

    // A key of the window's own.
    click(&ctx, &mut app, MARKER_ADD);
    click(&ctx, &mut app, "Add a key");
    tap_at(&ctx, &mut app, Key::B, Key::N);
    assert_eq!(saved(&app)[0], ("add_marker", vec!["N", "Ctrl+Alt+B@N"]));
    click(&ctx, &mut app, MARKER_ADD);
    click(&ctx, &mut app, "Add a key");
    tap_at(&ctx, &mut app, Key::Num0, Key::Num0);
    assert_eq!(
        saved(&app)[0],
        ("add_marker", vec!["N", "Ctrl+Alt+B@N", "Ctrl+Alt+0@0"])
    );
}

/// A key of the window's given by a press reads as the keyboard prints
/// the key at that place, on its chip and in what the editor says of
/// it: AZERTY's `:` key pressed with Ctrl and Alt is `Period` to egui.
#[test]
fn a_window_key_reads_as_the_keyboard_prints_it() {
    let (ctx, mut app, _system) = global_editor();
    let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
    app.key_layout = layout.backend();
    click(&ctx, &mut app, MARKER_ADD);
    click(&ctx, &mut app, "Add a key");
    let done = tap_at(&ctx, &mut app, Key::Period, Key::Period);
    assert_eq!(
        saved(&app)[0],
        ("add_marker", vec!["N", "Ctrl+Alt+.@Period"])
    );
    let chip = "Add a marker at the reading on screen: Ctrl+Alt+:. Press Enter to change, Delete or Backspace to remove";
    assert!(done.has(chip), "{:?}", done.labels());
    // The same key pressed for another action: asked about under the
    // same name.
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a key");
    let asked = tap_at(&ctx, &mut app, Key::Period, Key::Period);
    assert!(matches!(state(&app), Editing::Conflict { .. }));
    let question = "Ctrl+Alt+: is the key for “Add a marker at the reading on screen”. Replace takes it from there.";
    assert!(asked.says(question), "{:?}", values(&asked));
}

/// The place goes with the key through the question a key in use
/// asks, and a reset leaves nothing of it.
#[test]
fn a_position_survives_replace_and_not_a_reset() {
    let (ctx, mut app, system) = global_editor();
    save(&mut app, "add_marker", &["Ctrl+Alt+A"]);
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    tap_at(&ctx, &mut app, Key::A, Key::Q);
    assert!(matches!(state(&app), Editing::Conflict { .. }));
    click(&ctx, &mut app, "Replace");
    assert_eq!(
        saved(&app),
        [
            ("add_marker", vec![]),
            ("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@Q"])
        ]
    );
    assert_eq!(system.last_position(), Some(Key::Q));
    shortcuts::reset(
        &mut app.settings.keybindings,
        &app.keymap,
        Shortcut::ToggleRecording,
    );
    assert_eq!(saved(&app), [("add_marker", vec![])]);
    settle(&ctx, &mut app);
    assert_eq!(system.held(), []);
}

fn values(frame: &TestFrame) -> Vec<&str> {
    frame.nodes.iter().filter_map(|(_, n)| n.value()).collect()
}

/// The notes under a row, for as long as they hold: a held key that
/// types, a key the system refused, a system with no global keys.
#[test]
fn a_rows_global_keys_are_explained_under_it() {
    use crate::app::shortcuts::global_keys::Refusal;
    const TYPING: &str = "While this app runs, no other app receives N: it can't be typed anywhere else. A key pressed with Ctrl or Alt, or a function key, avoids that.";
    const TAKEN: &str = "Another app already holds F13 wherever the focus is, so this app does not receive it. Choose another key.";
    const NO_KEY: &str = "This keyboard has no F14 key the system can hold, so it only works while this window has the focus.";
    const FAILED: &str =
        "The system no longer holds F15, so it only works while this window has the focus.";
    const UNSUPPORTED: &str =
        "This system gives apps no global keys, so F13 only works while this window has the focus.";

    let (ctx, mut app, system) = global_editor();
    system.refuse(f(Key::F13), Refusal::Taken);
    system.refuse(f(Key::F14), Refusal::NoSuchKey);
    save(
        &mut app,
        "toggle_recording",
        &[
            "Global+N",
            "Global+F13",
            "Global+F14",
            "Global+F15",
            "Global+Ctrl+Alt+R",
        ],
    );
    let shown = settle(&ctx, &mut app);
    for note in [TYPING, TAKEN, NO_KEY] {
        assert!(shown.says(note), "{note:?} missing: {:?}", values(&shown));
    }
    assert!(!shown.says(FAILED));
    system.lose(f(Key::F15), Refusal::Failed);
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.says(FAILED), "{:?}", values(&shown));
    // None for the held key that types nothing.
    assert!(
        !values(&shown)
            .iter()
            .any(|text| text.contains("Ctrl+Alt+R")),
        "{:?}",
        values(&shown)
    );

    // A note leaves with its key.
    save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+R"]);
    let shown = settle(&ctx, &mut app);
    assert!(!shown.says(TYPING) && !shown.says(TAKEN));

    // Without a backend the key is marked and explained all the same:
    // a settings file from another session.
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "toggle_recording", &["Global+F13"]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.says(UNSUPPORTED), "{:?}", values(&shown));
    assert!(shown.has(RECORD_F13_GLOBAL));
}

/// On a desktop that decides about global keys itself: the key waits
/// for its answer under a note, a key granted as another shows on its
/// chip under the desktop's name with a note, and a key not granted
/// says so. The settings keep the key that was pressed throughout.
#[test]
fn a_desktops_answer_is_waited_for_and_shown() {
    const PENDING: &str = "Waiting for the desktop to confirm F13. It may show a dialog of its own, where it can also be given another key.";
    const GRANTED_AS: &str = "F13 was asked for, and the desktop assigned Super+R instead. The desktop's keyboard settings can change it.";
    const DENIED: &str = "The desktop did not grant F13 as a global key, so it only works while this window has the focus. To ask again, remove it and add it again.";
    const RECORD_SUPER_R: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";

    let (ctx, mut app, system) = global_editor();
    system.ask_the_desktop();
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    assert_eq!(system.asked(), 0, "asked while the chip waits");
    tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
    let shown = settle(&ctx, &mut app);
    assert_eq!(system.waiting().len(), 1);
    assert_eq!(system.sets_sent(), 1);
    assert!(shown.says(PENDING), "{:?}", values(&shown));
    assert!(shown.has(RECORD_F13_GLOBAL), "{:?}", shown.labels());

    system.grant(f(Key::F13), Some("Super+R"));
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert!(!shown.says(PENDING));
    assert!(shown.says(GRANTED_AS), "{:?}", values(&shown));
    assert!(shown.has(RECORD_SUPER_R), "{:?}", shown.labels());
    assert!(!shown.has(RECORD_F13_GLOBAL));
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );

    // Granted as asked after all: the chip is the key's own, no note.
    system.grant(f(Key::F13), None);
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.has(RECORD_F13_GLOBAL), "{:?}", shown.labels());
    assert!(!shown.says(GRANTED_AS));

    // Another key, which the desktop does not grant.
    let (ctx, mut app, system) = global_editor();
    system.ask_the_desktop();
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    settle(&ctx, &mut app);
    system.deny(f(Key::F13));
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.says(DENIED), "{:?}", values(&shown));
    assert!(shown.has(RECORD_F13_GLOBAL));
}

/// A key the system holds under another key's name is written as the
/// keyboard prints it, in the editor and in the help, with no note:
/// AZERTY's `:` key pressed with Ctrl and Alt, which egui calls `.`.
/// The settings keep the chord.
#[test]
fn a_global_key_is_written_as_the_keyboard_prints_it() {
    const AS_PRINTED: &str = "Toggle recording: Ctrl+Alt+:, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
    const AS_NAMED: &str = "Toggle recording: Ctrl+Alt+., works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
    let colon = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::Period).normalised(false);
    let help_row = |ctx: &egui::Context, app: &App| {
        shortcuts::help_rows(&app.keymap, ctx, &app.l10n, false, false)
            .map(|(key, ..)| key)
            .find(|key| key.contains("Ctrl+Alt"))
    };

    let azerty = || key_layout::fake::Layout::typing(key_layout::fake::AZERTY).backend();
    let (ctx, mut app, system) = global_editor();
    system.hold_by_place();
    app.key_layout = azerty();
    save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.has(AS_PRINTED), "{:?}", shown.labels());
    assert!(!shown.says("instead"), "{:?}", values(&shown));
    assert_eq!(
        help_row(&ctx, &app),
        Some(global_keys::marked("Ctrl+Alt+:"))
    );
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Global+Ctrl+Alt+."])]
    );

    // The same key on a keyboard that prints what egui calls it, and
    // one the system does not hold: the chord's own name.
    let (ctx, mut app, system) = global_editor();
    system.hold_by_place();
    app.key_layout = key_layout::fake::Layout::typing(key_layout::fake::US).backend();
    save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.has(AS_NAMED), "{:?}", shown.labels());
    assert_eq!(
        help_row(&ctx, &app),
        Some(global_keys::marked("Ctrl+Alt+."))
    );
    let (ctx, mut app, system) = global_editor();
    system.hold_by_place();
    app.key_layout = azerty();
    system.refuse(colon, Refusal::Taken);
    save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.has(AS_NAMED), "{:?}", shown.labels());
}

/// The user switches keyboard layouts with the window open: the labels
/// are the new layout's at the next frame, and the system is asked
/// again for the keys it holds at a place.
#[test]
fn a_layout_switch_reaches_the_labels_and_the_global_keys() {
    const MARKER: &str = "Add a marker at the reading on screen";
    let chip = |action: &str, key: &str, global: bool| {
        let global = if global {
            ", works while another app has the focus"
        } else {
            ""
        };
        format!("{action}: {key}{global}. Press Enter to change, Delete or Backspace to remove")
    };
    let (ctx, mut app, system) = global_editor();
    system.hold_by_place();
    let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
    app.key_layout = layout.backend();
    save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
    save(&mut app, "add_marker", &["A@Q", "Shift+1@1"]);
    let shown = settle(&ctx, &mut app);
    for label in [
        chip("Toggle recording", "Ctrl+Alt+:", true),
        chip(MARKER, "A", false),
        chip(MARKER, "1", false),
    ] {
        assert!(shown.has(&label), "{label}: {:?}", shown.labels());
    }
    let asked = system.asked();

    layout.switch_to(key_layout::fake::US);
    let shown = settle(&ctx, &mut app);
    for label in [
        chip("Toggle recording", "Ctrl+Alt+.", true),
        chip(MARKER, "Q", false),
        chip(MARKER, "!", false),
    ] {
        assert!(shown.has(&label), "{label}: {:?}", shown.labels());
    }
    assert_eq!(system.asked(), asked + 1, "asked again at the place");
    settle(&ctx, &mut app);
    assert_eq!(system.asked(), asked + 1);
}

/// The keymap is brought in line once a frame: the frame's later calls
/// leave a layout switch to the next frame, unless the settings changed,
/// which is taken at once.
#[test]
fn the_keymap_is_brought_in_line_once_a_frame() {
    let (ctx, mut app, system) = global_editor();
    system.hold_by_place();
    let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
    app.key_layout = layout.backend();
    save(&mut app, "toggle_recording", &["Global+Ctrl+Alt+."]);
    settle(&ctx, &mut app);
    app.sync_keymap(&ctx);
    let asked = system.asked();

    layout.switch_to(key_layout::fake::US);
    app.sync_keymap(&ctx);
    assert_eq!(system.asked(), asked, "the same frame");
    save(&mut app, "add_marker", &["Global+B"]);
    app.sync_keymap(&ctx);
    // The new key, and the key at the place the switch moved.
    assert_eq!(system.asked(), asked + 2, "at once");
    settle(&ctx, &mut app);
    assert_eq!(system.asked(), asked + 2);
}

// --- A desktop that picks the key itself ---

const RECORD_DESKTOPS_SETTINGS: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to change it in the desktop's shortcut settings, Delete or Backspace to remove";
const RECORD_DESKTOPS_ASK: &str = "Toggle recording: Desktop's choice, works while another app has the focus. Press Enter to have the desktop ask for the key again, Delete or Backspace to remove";
const DESKTOP_PENDING: &str =
    "Waiting for the desktop, which shows a dialog of its own to choose the key in.";
const DESKTOP_DENIED: &str =
    "The desktop assigned no key to this action. Click the key to have it ask again.";
const LEFT: &str = "The desktop may still list the removed global key in its own settings: remove it there as well.";

fn picking_editor(how: Change) -> (egui::Context, App, Handle) {
    let (ctx, app, system) = global_editor();
    system.pick_the_keys(how);
    (ctx, app, system)
}

fn desktops(shortcut: Shortcut) -> Chord {
    BoundKey::desktops(shortcut).chord
}

/// The chord of the key of the desktop's choosing `shortcut` has.
fn added_desktops(app: &App, shortcut: Shortcut) -> Chord {
    let keys = app.keymap.bound_keys(shortcut);
    keys.iter().find(|key| key.is_desktops()).unwrap().chord
}

/// Where the desktop picks the key, a global key is added without one
/// being pressed here: the desktop is asked at once, the chip waits
/// under a note and then shows the desktop's words for the key.
#[test]
fn a_global_key_is_added_without_a_press_where_the_desktop_picks() {
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    let menu = click(&ctx, &mut app, RECORD_ADD);
    assert!(menu.has("Add a global key…"));
    click(&ctx, &mut app, "Add a global key…");
    assert_eq!(state(&app), Editing::Resting, "a key is waited for");
    // Saved with a token of its own.
    let record = added_desktops(&app, Shortcut::ToggleRecording);
    let written = record.written(false);
    assert!(written.starts_with("Global~"), "{written}");
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", written.as_str()])]
    );
    let shown = settle(&ctx, &mut app);
    assert_eq!(system.waiting().len(), 1);
    assert_eq!(system.sets_sent(), 1);
    assert!(shown.says(DESKTOP_PENDING), "{:?}", values(&shown));
    // The chip has the keyboard, and says what a click does meanwhile.
    assert!(shown.has(RECORD_DESKTOPS_ASK), "{:?}", shown.labels());
    assert_eq!(shown.focused(), Some(RECORD_DESKTOPS_ASK));
    assert!(app.toasts.is_empty());

    system.grant(record, Some("Super+R"));
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert!(!shown.says(DESKTOP_PENDING));
    assert!(shown.has(RECORD_DESKTOPS_SETTINGS), "{:?}", shown.labels());
    // No note: not the one of a key the desktop changed, and not the
    // warning of a key that types, which the app cannot know it does.
    assert!(
        !values(&shown)
            .iter()
            .any(|v| v.contains("assigned") || v.contains("typed")),
        "{:?}",
        values(&shown)
    );

    // Asked for again, the action keeps the one it has.
    click(&ctx, &mut app, RECORD_ADD);
    let again = click(&ctx, &mut app, "Add a global key…");
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", written.as_str()])]
    );
    assert_eq!(system.asked(), 1);
    assert_eq!(again.focused(), Some(RECORD_DESKTOPS_SETTINGS));
}

const TURNED_DOWN: &str =
    "The desktop assigned no key to “Toggle recording”, so its global key was removed.";

/// A key of the desktop's choosing the user turns down, by dismissing
/// the desktop's dialog or leaving the key out of it, is taken from the
/// settings and said to be: it has no key of its own, and kept it would
/// only be asked for again at every start. The keyboard stays on the
/// row, and nothing more is asked of the desktop.
#[test]
fn a_desktops_key_turned_down_is_removed() {
    // Right after it was added.
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    settle(&ctx, &mut app);
    let added = added_desktops(&app, Shortcut::ToggleRecording);
    system.deny(added);
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
    assert_eq!(app.toasts.messages(), [TURNED_DOWN]);
    assert!(!shown.says(DESKTOP_DENIED) && !shown.says(DESKTOP_PENDING));
    assert_eq!(shown.focused(), Some(RECORD_ADD));
    assert_eq!(state(&app), Editing::Resting);
    assert_eq!((system.sets_sent(), system.waiting().len()), (1, 0));

    // At the start, from the settings, with the editor shut; a key
    // with a key of its own in the same set stays, refused.
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    app.shortcut_help.editor = None;
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    save(&mut app, "add_marker", &["Global+F13"]);
    frame(&ctx, &mut app, vec![]);
    system.deny(desktops(Shortcut::ToggleRecording));
    system.deny(f(Key::F13));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(saved(&app), [("add_marker", vec!["Global+F13"])]);
    assert_eq!(app.toasts.messages(), [TURNED_DOWN]);
    assert_eq!(system.sets_sent(), 1);
}

/// A key of the desktop's choosing lost any other way stays in the
/// settings: they may serve a session where the desktop answers.
#[test]
fn a_desktops_key_is_kept_when_the_desktop_fails() {
    let record = desktops(Shortcut::ToggleRecording);
    let kept = [("toggle_recording", vec!["Ctrl+R", "Global"])];
    // No portal on this desktop after all.
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    settle(&ctx, &mut app);
    system.vanish();
    frame(&ctx, &mut app, vec![]);
    settle(&ctx, &mut app);
    assert_eq!(saved(&app), kept);
    assert!(app.toasts.is_empty());
    // The desktop stopped answering, before its answer and after.
    for granted in [false, true] {
        let (ctx, mut app, system) = picking_editor(Change::Settings);
        save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
        settle(&ctx, &mut app);
        if granted {
            system.grant(record, Some("Super+R"));
            settle(&ctx, &mut app);
            system.lose(record, Refusal::Failed);
        } else {
            system.fail(record);
        }
        frame(&ctx, &mut app, vec![]);
        settle(&ctx, &mut app);
        assert_eq!(saved(&app), kept, "{granted}");
        assert!(app.toasts.is_empty());
    }
}

/// A key of the desktop's choosing removed and added again is another
/// key: the desktop, which remembers the one it gave the old one and
/// would give it again without asking, is asked for one it has never
/// seen. The settings keep which, so the next start asks for the same.
#[test]
fn a_desktops_key_added_again_is_asked_for_as_another() {
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    settle(&ctx, &mut app);
    let first = added_desktops(&app, Shortcut::ToggleRecording);
    assert_eq!(system.waiting()[0].0, first);
    system.grant(first, Some("Super+R"));
    settle(&ctx, &mut app);
    click(&ctx, &mut app, "Toggle recording: remove Super+R");
    settle(&ctx, &mut app);
    assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
    // Time passes between a removal and the next click.
    std::thread::sleep(std::time::Duration::from_millis(2));
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    settle(&ctx, &mut app);
    let second = added_desktops(&app, Shortcut::ToggleRecording);
    assert_ne!(second, first);
    assert_ne!(second.desktops_token(), None);
    assert_eq!(system.waiting().len(), 1);
    assert_eq!(system.waiting()[0].0, second);

    // Started again on the settings as saved: the same key.
    let keymap = shortcuts::Keymap::new(&app.settings.keybindings, false);
    let reread = keymap.bound_keys(Shortcut::ToggleRecording);
    assert!(reread.iter().any(|key| key.chord == second));
    // And settings from before there were tokens: the key they had.
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    settle(&ctx, &mut app);
    let old = added_desktops(&app, Shortcut::ToggleRecording);
    assert_eq!(old, desktops(Shortcut::ToggleRecording));
}

/// A click on the desktop's key, or Enter, waits for no key: it opens
/// the desktop's settings where it has them, and has it ask again
/// where not, or where it assigned none.
#[test]
fn a_click_on_the_desktops_key_goes_to_the_desktop() {
    let record = desktops(Shortcut::ToggleRecording);
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    settle(&ctx, &mut app);
    system.grant(record, Some("Super+R"));
    settle(&ctx, &mut app);
    let clicked = click(&ctx, &mut app, RECORD_DESKTOPS_SETTINGS);
    assert_eq!(state(&app), Editing::Resting);
    assert_eq!(system.changes(), [Change::Settings]);
    assert_eq!(clicked.focused(), Some(RECORD_DESKTOPS_SETTINGS));
    tap(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    settle(&ctx, &mut app);
    assert_eq!(state(&app), Editing::Resting);
    assert_eq!(system.changes(), [Change::Settings; 2]);
    assert_eq!(system.sets_sent(), 1);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global"])]
    );

    // A key the desktop held, lost to a dialog dismissed since: it
    // stays, and the note says how to ask again.
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    settle(&ctx, &mut app);
    system.grant(record, Some("Super+R"));
    settle(&ctx, &mut app);
    system.lose(record, Refusal::Denied);
    frame(&ctx, &mut app, vec![]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.says(DESKTOP_DENIED), "{:?}", values(&shown));
    click(&ctx, &mut app, RECORD_DESKTOPS_ASK);
    let shown = settle(&ctx, &mut app);
    assert_eq!(system.changes(), [Change::AskAgain]);
    assert_eq!(system.sets_sent(), 2);
    assert!(shown.says(DESKTOP_PENDING), "{:?}", values(&shown));

    // A desktop with no settings to open: its dialog again.
    const HELD_ASK: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to have the desktop ask for the key again, Delete or Backspace to remove";
    let (ctx, mut app, system) = picking_editor(Change::AskAgain);
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    settle(&ctx, &mut app);
    system.grant(record, Some("Super+R"));
    settle(&ctx, &mut app);
    click(&ctx, &mut app, HELD_ASK);
    let shown = settle(&ctx, &mut app);
    assert_eq!(system.changes(), [Change::AskAgain]);
    assert!(shown.says(DESKTOP_PENDING), "{:?}", values(&shown));
    assert_eq!(state(&app), Editing::Resting);
}

/// Settings that ask for the desktop's key, on a system where the app
/// names the key or none is held: the entry stays, its chip says what
/// to do, a click waits for the key to use and × removes it.
#[test]
fn the_desktops_key_asks_for_a_key_where_no_desktop_picks() {
    const CHIP: &str = "Toggle recording: Desktop's choice, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
    const NEEDS: &str =
        "On this system a global key is chosen here: click the key, then press the one to use.";
    let (ctx, mut app, system) = global_editor();
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    let shown = settle(&ctx, &mut app);
    assert!(shown.says(NEEDS), "{:?}", values(&shown));
    assert!(shown.has(CHIP), "{:?}", shown.labels());
    assert_eq!(system.asked(), 0);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global"])]
    );
    click(&ctx, &mut app, CHIP);
    assert!(matches!(
        state(&app),
        Editing::Capturing { global: true, .. }
    ));
    tap(&ctx, &mut app, Key::F13, Modifiers::NONE);
    let shown = settle(&ctx, &mut app);
    assert_eq!(
        saved(&app),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );
    assert_eq!(system.held(), [f(Key::F13)]);
    assert!(!shown.says(NEEDS));

    // No global keys at all.
    let (ctx, mut app) = editor_app(test_app());
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    let shown = settle(&ctx, &mut app);
    assert!(
        shown.says("This system gives apps no global keys, so this one does nothing here."),
        "{:?}",
        values(&shown)
    );
    click(&ctx, &mut app, "Toggle recording: remove Desktop's choice");
    // Its default key alone is no entry at all.
    assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
    assert!(app.toasts.is_empty());
}

/// A key taken back from a desktop that picks its keys may stay on the
/// desktop's own list: the removal says so, and so does the reset.
#[test]
fn a_removed_key_is_said_to_stay_with_the_desktop() {
    let record = desktops(Shortcut::ToggleRecording);
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    settle(&ctx, &mut app);
    system.grant(record, Some("Super+R"));
    settle(&ctx, &mut app);
    click(&ctx, &mut app, "Toggle recording: remove Super+R");
    settle(&ctx, &mut app);
    assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
    assert_eq!(system.held(), []);
    assert_eq!(app.toasts.messages(), [LEFT]);

    // The reset says it in its own message, once.
    let (ctx, mut app, system) = picking_editor(Change::Settings);
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global"]);
    save(&mut app, "add_marker", &["Global+F13"]);
    settle(&ctx, &mut app);
    click(&ctx, &mut app, RESET);
    click(&ctx, &mut app, "Reset every shortcut");
    settle(&ctx, &mut app);
    assert_eq!(saved(&app), [] as [(&str, Vec<&str>); 0]);
    assert_eq!(system.waiting().len(), 0);
    assert_eq!(
        app.toasts.messages(),
        [
            "Shortcuts are back to their defaults. The desktop may still list the global keys in its own settings: remove them there as well."
        ]
    );

    // Where the system holds a key only while asked, nothing stays.
    let (ctx, mut app, _system) = global_editor();
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    settle(&ctx, &mut app);
    click(&ctx, &mut app, RESET);
    click(&ctx, &mut app, "Reset every shortcut");
    settle(&ctx, &mut app);
    assert_eq!(
        app.toasts.messages(),
        ["Shortcuts are back to their defaults"]
    );
}

/// The desktop is asked once for a run of edits, each when its key is
/// in, and never while a chip waits.
#[test]
fn the_desktop_is_asked_when_a_capture_completes() {
    let (ctx, mut app, system) = global_editor();
    system.ask_the_desktop();
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    settle(&ctx, &mut app);
    assert_eq!(system.sets_sent(), 1);
    system.grant(f(Key::F13), None);
    settle(&ctx, &mut app);

    // The chip clicked and the wait given up: nothing is asked.
    click(&ctx, &mut app, RECORD_F13_GLOBAL);
    assert!(matches!(state(&app), Editing::Capturing { .. }));
    assert_eq!(system.held(), [f(Key::F13)], "given back for the wait");
    tap(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    settle(&ctx, &mut app);
    assert_eq!(system.sets_sent(), 1);
    assert_eq!(system.asked(), 1);

    // A second global key: asked for once its key is pressed.
    click(&ctx, &mut app, RECORD_ADD);
    click(&ctx, &mut app, "Add a global key…");
    settle(&ctx, &mut app);
    assert_eq!(system.asked(), 1);
    tap(&ctx, &mut app, Key::F14, Modifiers::NONE);
    settle(&ctx, &mut app);
    assert_eq!(system.asked(), 2);
    assert_eq!(system.sets_sent(), 2);
}

/// The help's tables mark a global key and say what the mark means.
#[test]
fn the_help_marks_a_global_key() {
    const LEGEND: &str = "\u{1F310} marks a key that works while another app has the focus.";
    let ctx = crate::app::styled_context();
    ctx.enable_accesskit();
    let mut app = test_app();
    app.shortcut_help.open = true;
    let plain = settle(&ctx, &mut app);
    assert!(!plain.says(LEGEND));
    save(&mut app, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    let help = settle(&ctx, &mut app);
    let keys = format!("Ctrl+R / {MARK} F13");
    assert!(help.says(&keys), "{:?}", values(&help));
    assert!(help.says(LEGEND), "{:?}", values(&help));
}
