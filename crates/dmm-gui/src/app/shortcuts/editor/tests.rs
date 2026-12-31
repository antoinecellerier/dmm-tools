use super::*;
use crate::app::shortcuts::help::{COLUMN_GAP, SCREEN_MARGIN};
use crate::app::test_support::{
    AppRun, a_point_apart, button_tap, connected_to, key_tap, key_tap_with, node_rect, sweep_forms,
    test_app,
};
use eframe::egui::{Rect, Vec2, vec2};

const MARKER_N: &str = "Add a marker at the reading on screen: N. Press Enter to change, Delete or Backspace to remove";
const MARKER_ADD: &str = "Add a marker at the reading on screen: add a key";
const MARKER_WAITING: &str =
    "Add a marker at the reading on screen: press the key to use, Esc cancels";

/// Holds the whole list.
const ROOMY: Vec2 = vec2(1000.0, 2400.0);

/// The help over a widget it covers, on a Linux keyboard (`styled_context`
/// sets `OperatingSystem::Nix`).
fn help_run(app: App) -> AppRun {
    let mut run = AppRun::new(app, ROOMY, |app, ui| {
        let window = ui.ctx().content_rect().size();
        ui.add_space(window.y - 40.0);
        let _ = ui.add_sized(vec2(window.x, 20.0), egui::Button::new("under the modal"));
        app.show_shortcut_help(ui);
    });
    // Long enough for egui's scroll animation to land within a few frames,
    // short enough that a button held for one is a click and not a long press.
    run.step = 0.25;
    run.app.shortcut_help.open = true;
    run.ctx.enable_accesskit();
    run
}

/// The help open on the editor.
fn editor_run(app: App) -> AppRun {
    let mut run = help_run(app);
    run.app.shortcut_help.editor = Some(Editor::opened());
    run
}

fn click(run: &mut AppRun, label: &str) {
    run.settle();
    run.click(run.node_rect(label).center());
    run.settle();
}

fn tap(run: &mut AppRun, key: Key) {
    tap_with(run, key, Modifiers::NONE);
}

fn tap_with(run: &mut AppRun, key: Key, modifiers: Modifiers) {
    run.frame(key_tap_with(key, modifiers));
    run.settle();
}

/// [`tap_with`] Ctrl; whether the window was asked to close.
fn ctrl_closes(run: &mut AppRun, key: Key) -> bool {
    let mut closes = false;
    for events in [key_tap_with(key, CTRL), vec![], vec![], vec![], vec![]] {
        run.frame(events);
        let mut windows = run.out.viewport_output.values();
        closes |= windows.any(|w| w.commands.contains(&egui::ViewportCommand::Close));
    }
    closes
}

fn state(run: &AppRun) -> Editing {
    let editor = &run.app.shortcut_help.editor;
    editor.as_ref().expect("the editor").state
}

/// Put the keyboard on `slot`.
fn focus(run: &mut AppRun, slot: Slot) {
    let editor = &mut run.app.shortcut_help.editor;
    editor.as_mut().expect("the editor").focus = Some(Target::Slot(slot));
    run.settle();
}

fn saved(run: &AppRun) -> Vec<(&str, Vec<&str>)> {
    run.app
        .settings
        .keybindings
        .iter()
        .map(|(id, keys)| (id.as_str(), keys.iter().map(String::as_str).collect()))
        .collect()
}

fn save(run: &mut AppRun, id: &str, keys: &[&str]) {
    let keys = keys.iter().map(|key| key.to_string()).collect();
    run.app.settings.keybindings.insert(id.to_owned(), keys);
}

const CTRL: Modifiers = Modifiers::COMMAND;

#[test]
fn customize_opens_the_editor_and_done_returns() {
    let mut run = help_run(test_app());
    run.settle();
    assert!(run.says("Shortcuts & gestures") && !run.has(MARKER_N));

    click(&mut run, "Customize…");
    assert!(run.says("Customize shortcuts"), "{:?}", run.labels());
    assert!(run.has(MARKER_N));
    assert_eq!(run.focused(), Some("Done"));

    click(&mut run, "Done");
    assert!(run.says("Shortcuts & gestures") && !run.has(MARKER_N));
    assert_eq!(run.focused(), Some("Customize…"));
    assert!(run.app.shortcut_help.open);
}

#[test]
fn a_click_and_a_press_replace_a_key() {
    let mut run = editor_run(test_app());
    click(&mut run, MARKER_N);
    assert!(run.has(MARKER_WAITING), "{:?}", run.labels());
    assert!(run.says(
        "Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself."
    ));
    assert_eq!(run.focused(), Some(MARKER_WAITING));

    tap(&mut run, Key::F13);
    assert_eq!(saved(&run), [("add_marker", vec!["F13"])]);
    assert_eq!(state(&run), Editing::Resting);
    // The keymap has followed, and the keyboard is still on the chip.
    let chip = "Add a marker at the reading on screen: F13. Press Enter to change, Delete or Backspace to remove";
    assert_eq!(run.focused(), Some(chip));
    assert!(
        run.has("Add a marker at the reading on screen: reset to the default keys"),
        "a changed row offers its reset"
    );
}

/// Enter on a chip starts the wait, and is not itself taken for the
/// key; the modifiers held for the key come with it.
#[test]
fn enter_starts_the_wait_and_plus_adds_a_key() {
    let mut run = editor_run(test_app());
    run.settle();
    let add = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Add,
    };
    focus(&mut run, add);
    assert_eq!(run.focused(), Some(MARKER_ADD));
    tap(&mut run, Key::Enter);
    assert_eq!(
        state(&run),
        Editing::Capturing {
            slot: add,
            global: false,
            refused: None
        }
    );
    // As a Linux keyboard reports Ctrl: its own press first.
    run.frame(key_tap(Key::ControlLeft));
    assert!(matches!(state(&run), Editing::Capturing { .. }));
    let held = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
    tap_with(&mut run, Key::M, held);
    assert_eq!(saved(&run), [("add_marker", vec!["N", "Ctrl+Shift+M"])]);
    assert_eq!(run.focused(), Some(MARKER_ADD));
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
    let mut run = editor_run(test_app());
    run.settle();
    let add = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Add,
    };
    focus(&mut run, add);
    tap(&mut run, Key::Enter);
    let mut with_super = key_tap(Key::SuperLeft);
    let released = with_super.split_off(1);
    run.frame(with_super);
    assert!(matches!(state(&run), Editing::Capturing { .. }));
    assert_eq!(saved(&run), []);
    tap_with(&mut run, Key::I, Modifiers::SHIFT);
    let super_shift_i = format!("{name}+Shift+I");
    assert_eq!(saved(&run), [("add_marker", vec!["N", &super_shift_i])]);
    // The chip names the key as this desktop does, and it is no key
    // that types: a global one would need no warning.
    assert!(
        run.has("Add a marker at the reading on screen: Super+Shift+I. Press Enter to change, Delete or Backspace to remove"),
        "{:?}",
        run.labels()
    );
    let chord = Chord::parse(&super_shift_i).unwrap().normalised(false);
    assert!(!chord.types(false));
    assert_eq!(run.app.keymap.holder(chord), Some(Shortcut::AddMarker));
    run.frame(released);

    // Without Super the same key is another one, and free; with it,
    // the key is the marker's, and asked about before it moves.
    let pause = Slot {
        shortcut: Shortcut::TogglePause,
        place: Place::Add,
    };
    focus(&mut run, pause);
    tap(&mut run, Key::Enter);
    // The whole press within one frame, as a macro pad sends it.
    let mut burst = key_tap(Key::SuperRight);
    burst.splice(1..1, key_tap_with(Key::I, Modifiers::SHIFT));
    run.frame(burst);
    run.settle();
    assert!(
        matches!(
            state(&run),
            Editing::Conflict {
                holder: Shortcut::AddMarker,
                ..
            }
        ),
        "{:?}",
        state(&run)
    );
    assert!(run.has("Replace"));
    click(&mut run, "Replace");
    // The marker is back on its default key alone.
    assert_eq!(saved(&run), [("pause", vec!["Space", &super_shift_i])]);
}

#[test]
fn delete_removes_the_focused_key() {
    let mut run = editor_run(test_app());
    save(&mut run, "add_marker", &["N", "F13"]);
    run.settle();
    let first = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Key(0),
    };
    focus(&mut run, first);
    tap(&mut run, Key::Delete);
    assert_eq!(saved(&run), [("add_marker", vec!["F13"])]);
    // The keyboard stays on the row: on the key that moved up.
    let chip = "Add a marker at the reading on screen: F13. Press Enter to change, Delete or Backspace to remove";
    assert_eq!(run.focused(), Some(chip));
    // The last key leaves the action with none, and the focus on "+".
    tap(&mut run, Key::Backspace);
    assert_eq!(saved(&run), [("add_marker", vec![])]);
    assert_eq!(run.focused(), Some(MARKER_ADD));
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
    let mut run = editor_run(test_app());
    run.settle();
    let mean = Shortcut::Graph(crate::graph::GraphAction::Toggle(crate::graph::Tool::Mean));
    waiting_for(&mut run, mean, Place::Add);
    run.settle();

    run.frame(key_event(Key::F13, true, false));
    assert_eq!(saved(&run), [("graph_mean", vec!["M", "F13"])]);
    for _ in 0..3 {
        run.frame(key_event(Key::F13, true, true));
        assert_eq!(run.app.graph.presses().len(), 0, "the held key acted");
    }
    run.frame(key_event(Key::F13, false, false));
    run.frame(key_event(Key::F13, true, false));
    assert_eq!(run.app.graph.presses().len(), 1, "let go, the key is bound");
    run.frame(key_event(Key::F13, true, true));
    assert_eq!(run.app.graph.presses().len(), 1, "and repeats as any other");
    run.frame(key_event(Key::F13, false, false));

    // Held while the window loses the focus, its release never
    // arrives: the next press is a press.
    waiting_for(&mut run, mean, Place::Add);
    run.settle();
    run.frame(key_event(Key::F14, true, false));
    assert_eq!(saved(&run), [("graph_mean", vec!["M", "F13", "F14"])]);
    run.frame(vec![egui::Event::WindowFocused(false)]);
    run.frame(vec![egui::Event::WindowFocused(true)]);
    run.frame(key_event(Key::F14, true, false));
    assert_eq!(run.app.graph.presses().len(), 1, "the key stayed swallowed");
}

/// Esc held past the wait it cancels does not go on to close the modal.
#[test]
fn esc_held_past_a_cancelled_wait_does_not_close_the_modal() {
    let mut run = editor_run(test_app());
    run.settle();
    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    run.settle();
    run.frame(key_event(Key::Escape, true, false));
    assert_eq!(state(&run), Editing::Resting);
    run.frame(key_event(Key::Escape, true, true));
    assert!(run.app.shortcut_help.open, "the held Esc closed the modal");
    run.frame(key_event(Key::Escape, false, false));
    run.frame(key_event(Key::Escape, true, false));
    assert!(!run.app.shortcut_help.open);
}

fn waiting_for(run: &mut AppRun, shortcut: Shortcut, place: Place) -> Slot {
    let slot = Slot { shortcut, place };
    run.app.shortcut_help.editor.as_mut().unwrap().state = Editing::Capturing {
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
    let mut run = editor_run(test_app());
    run.settle();
    let slot = waiting_for(&mut run, Shortcut::AddMarker, Place::Key(0));
    run.settle();

    assert!(
        !ctrl_closes(&mut run, Key::Q),
        "Ctrl+Q quit while a chip waited for a key"
    );
    assert!(run.says("Ctrl+Q quits the app and can't be reassigned."));
    assert!(matches!(state(&run), Editing::Capturing { slot: s, .. } if s == slot));

    assert!(!ctrl_closes(&mut run, Key::W) && run.app.shortcut_help.open);
    assert!(run.says("Ctrl+W closes this dialog or the window and can't be reassigned."));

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
        tap_with(&mut run, key, modifiers);
        assert!(run.says(reason), "{key:?}: no {reason:?}");
        assert_eq!(run.focused(), Some(MARKER_WAITING), "{key:?}");
    }
    // Ctrl+C never arrives as a key.
    run.frame(vec![egui::Event::Copy]);
    run.settle();
    assert!(run.says("Ctrl+C edits text in a field and can't be a shortcut."));
    assert_eq!(saved(&run), [], "a refused key was bound");

    tap(&mut run, Key::Escape);
    assert_eq!(state(&run), Editing::Resting);
    assert!(
        run.app.shortcut_help.open,
        "Esc closed the modal with the wait"
    );
    assert!(run.app.shortcut_help.editor.is_some());
    assert_eq!(run.focused(), Some(MARKER_N));
    assert_eq!(saved(&run), []);

    // With nothing waiting, Esc is the modal's again.
    tap(&mut run, Key::Escape);
    assert!(!run.app.shortcut_help.open);
}

#[test]
fn a_key_in_use_is_asked_about_before_it_moves() {
    let mut run = editor_run(test_app());
    run.settle();
    let slot = waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    tap(&mut run, Key::Space);
    assert!(
        run.says("Space is the key for “Pause / Resume”. Replace takes it from there."),
        "{:?}",
        run.labels()
    );
    // On the answer that changes nothing, which comes first.
    assert_eq!(run.focused(), Some("Cancel"));
    assert!(run.node_rect("Cancel").center().x < run.node_rect("Replace").center().x);
    assert_eq!(saved(&run), [], "the key moved before the answer");

    // Cancel, by its button and by Esc, changes nothing.
    click(&mut run, "Cancel");
    assert_eq!((state(&run), saved(&run)), (Editing::Resting, vec![]));
    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    tap(&mut run, Key::Space);
    tap(&mut run, Key::Escape);
    assert_eq!((state(&run), saved(&run)), (Editing::Resting, vec![]));
    assert!(run.app.shortcut_help.open);
    assert_eq!(run.focused(), Some(MARKER_ADD));

    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    tap(&mut run, Key::Space);
    assert!(matches!(state(&run), Editing::Conflict { slot: s, .. } if s == slot));
    click(&mut run, "Replace");
    assert_eq!(
        saved(&run),
        [("add_marker", vec!["N", "Space"]), ("pause", vec![])]
    );
    assert_eq!(state(&run), Editing::Resting);
}

/// A side button pressed and released while the pointer is over the
/// list, then the frames that settle it.
fn side_tap(run: &mut AppRun, button: egui::PointerButton, modifiers: Modifiers) {
    let at = modal_rect(run).center();
    run.frame(button_tap(at, button, modifiers));
    run.settle();
}

/// A side button is given as a key is: pressed while the chip waits.
/// The press is the key and no click: it neither ends the wait nor
/// fires what the button was just bound to.
#[test]
fn a_side_button_pressed_for_a_waiting_chip_is_bound() {
    let mut run = editor_run(test_app());
    run.settle();
    waiting_for(&mut run, Shortcut::AddMarker, Place::Key(0));
    run.settle();
    assert!(run.says(
        "Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself."
    ));
    side_tap(&mut run, egui::PointerButton::Extra1, Modifiers::NONE);
    assert_eq!(saved(&run), [("add_marker", vec!["Mouse4"])]);
    assert_eq!(state(&run), Editing::Resting);
    assert!(
        run.app.toasts.is_empty(),
        "the press went on to place a marker"
    );
    // The chip and what a screen reader says for it.
    let chip = "Add a marker at the reading on screen: Mouse back. Press Enter to change, Delete or Backspace to remove";
    assert_eq!(run.focused(), Some(chip), "{:?}", run.labels());

    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    run.settle();
    side_tap(&mut run, egui::PointerButton::Extra2, CTRL);
    assert_eq!(saved(&run), [("add_marker", vec!["Mouse4", "Ctrl+Mouse5"])]);
    assert!(run.has(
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
        let mut run = editor_run(test_app());
        run.settle();
        waiting_for(&mut run, Shortcut::AddMarker, Place::Key(0));
        run.settle();
        // On the modal's own margin: nothing there to act on the click.
        let at = modal_rect(&run).left_top() + vec2(3.0, 3.0);
        run.click_with(at, button);
        assert_eq!(state(&run), Editing::Resting, "{button:?}");
        assert_eq!(saved(&run), [], "{button:?}");
        assert!(run.app.shortcut_help.open && run.app.shortcut_help.editor.is_some());
    }
}

/// A side button that is another action's is asked about as a key is,
/// and Replace leaves that action its other key.
#[test]
fn a_side_button_in_use_is_asked_about_before_it_moves() {
    let mut run = editor_run(test_app());
    save(&mut run, "pause", &["Space", "Mouse4"]);
    run.settle();
    let slot = waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    run.settle();
    side_tap(&mut run, egui::PointerButton::Extra1, Modifiers::NONE);
    assert!(
        run.says("Mouse back is the key for “Pause / Resume”. Replace takes it from there."),
        "{:?}",
        run.labels()
    );
    assert!(matches!(state(&run), Editing::Conflict { slot: s, .. } if s == slot));
    assert_eq!(saved(&run), [("pause", vec!["Space", "Mouse4"])]);
    // The same button with Ctrl held is another chord, and free.
    click(&mut run, "Cancel");
    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    run.settle();
    side_tap(&mut run, egui::PointerButton::Extra1, CTRL);
    assert_eq!(state(&run), Editing::Resting);

    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    run.settle();
    side_tap(&mut run, egui::PointerButton::Extra1, Modifiers::NONE);
    click(&mut run, "Replace");
    // Pause is back on its default key alone, which needs no entry.
    assert_eq!(
        saved(&run),
        [("add_marker", vec!["N", "Ctrl+Mouse4", "Mouse4"])]
    );
    assert_eq!(
        run.app.keymap.bound_keys(Shortcut::TogglePause),
        [Chord::new(Modifiers::NONE, Key::Space).into()]
    );
}

#[test]
fn a_row_resets_to_its_defaults() {
    let mut run = editor_run(test_app());
    save(&mut run, "add_marker", &["N", "Space"]);
    save(&mut run, "pause", &[]);
    run.settle();
    assert!(
        !run.has("Toggle recording: reset to the default keys"),
        "a row on its defaults offers a reset"
    );
    // Pause takes Space back from the action that was saved it.
    click(&mut run, "Pause / Resume: reset to the default keys");
    assert_eq!(saved(&run), []);
}

#[test]
fn reset_all_asks_and_keeps_the_ids_it_does_not_know() {
    let mut run = editor_run(test_app());
    save(&mut run, "add_marker", &["F13"]);
    save(&mut run, "meter:hold", &["F14"]);
    save(&mut run, "from_another_build", &["F15"]);
    click(&mut run, RESET);
    assert!(run.says(RESET_ASK));
    assert!(run.says("The keys you set are lost."));
    assert!(run.app.reset_prompt_open());
    assert_eq!(
        run.app.settings.keybindings.len(),
        3,
        "reset before the answer"
    );
    // The keyboard is on the answer that changes nothing, which comes
    // first.
    assert_eq!(run.focused(), Some("Keep my keys"));
    assert!(
        run.node_rect("Keep my keys").center().x < run.node_rect("Reset every shortcut").center().x
    );
    click(&mut run, "Keep my keys");
    assert_eq!(run.app.settings.keybindings.len(), 3);
    assert_eq!(run.focused(), Some(RESET));
    assert!(run.app.toasts.is_empty());

    // Esc answers no too, and so does Ctrl+W: each closes the prompt
    // and leaves the editor under it open.
    click(&mut run, RESET);
    tap(&mut run, Key::Escape);
    assert!(!run.app.reset_prompt_open());
    assert!(run.app.shortcut_help.open && run.app.shortcut_help.editor.is_some());
    click(&mut run, RESET);
    assert!(!ctrl_closes(&mut run, Key::W) && !run.app.reset_prompt_open());
    assert!(run.app.shortcut_help.open && run.app.shortcut_help.editor.is_some());
    assert_eq!(run.focused(), Some(RESET));

    // Under the prompt the editor's keys are out of reach: Delete does
    // not remove the key that had the focus, nor End scroll the list.
    let first = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Key(0),
    };
    focus(&mut run, first);
    run.app.ask_to_reset_shortcuts();
    run.settle();
    tap(&mut run, Key::Delete);
    tap(&mut run, Key::End);
    assert_eq!(run.app.settings.keybindings.len(), 3);
    assert_eq!(run.app.shortcut_help.scroll, crate::app::HelpScroll::None);
    tap(&mut run, Key::Escape);
    assert_eq!(run.app.settings.keybindings.len(), 3);
    assert_eq!(run.focused(), Some(RESET));

    click(&mut run, RESET);
    click(&mut run, "Reset every shortcut");
    assert_eq!(saved(&run), [("from_another_build", vec!["F15"])]);
    assert_eq!(
        run.app.toasts.messages(),
        ["Shortcuts are back to their defaults"]
    );
    // Nothing is left to reset: the button goes, and Done has the
    // keyboard. An id no action answers to does not bring it back.
    assert!(!run.has(RESET), "{:?}", run.labels());
    assert_eq!(run.focused(), Some("Done"));
}

const RESET: &str = "Reset shortcuts…";
const RESET_ASK: &str = "Put every shortcut back to its default?";

/// The reset is offered in the title row of the help and of the editor,
/// while there is something to reset, and asks from either with the
/// one prompt, over the view it was asked from.
#[test]
fn the_reset_is_offered_from_the_help_while_a_key_is_changed() {
    let mut run = help_run(test_app());
    save(&mut run, "from_another_build", &["F15"]);
    run.settle();
    assert!(run.says("Shortcuts & gestures") && !run.has(RESET));
    click(&mut run, "Customize…");
    assert!(!run.has(RESET), "offered with every key a default");

    // A meter button's key counts, whichever meter it is of.
    save(&mut run, "meter:save", &["F14"]);
    run.settle();
    assert!(run.has(RESET));
    click(&mut run, "Done");
    assert!(run.says("Shortcuts & gestures") && run.has(RESET));

    click(&mut run, RESET);
    assert!(run.says(RESET_ASK) && run.app.reset_prompt_open());
    assert!(
        run.app.shortcut_help.editor.is_none(),
        "the help was swapped"
    );
    assert_eq!(run.focused(), Some("Keep my keys"));
    click(&mut run, "Keep my keys");
    assert_eq!(run.app.settings.keybindings.len(), 2);
    assert!(run.says("Shortcuts & gestures") && !run.says(RESET_ASK));
    assert_eq!(run.focused(), Some(RESET));

    // Esc closes the prompt and not the help under it.
    click(&mut run, RESET);
    tap(&mut run, Key::Escape);
    assert!(run.app.shortcut_help.open && !run.app.reset_prompt_open());
    assert_eq!(run.focused(), Some(RESET));

    click(&mut run, RESET);
    click(&mut run, "Reset every shortcut");
    assert_eq!(saved(&run), [("from_another_build", vec!["F15"])]);
    assert_eq!(
        run.app.toasts.messages(),
        ["Shortcuts are back to their defaults"]
    );
    assert!(run.says("Shortcuts & gestures") && !run.has(RESET));
    assert_eq!(run.focused(), Some("Customize…"));
}

/// The help's last note counts the actions that have no key, which its
/// tables leave out, and its link opens the editor that gives them one.
/// With a key for each the note is gone.
#[test]
fn the_keyless_note_counts_and_opens_the_editor() {
    let mut run = editor_run(test_app());
    run.app.shortcut_help.editor = None;
    settle_on(&mut run, vec2(2000.0, 1400.0));
    let count = run.app.keyless_actions();
    assert!(
        count >= 10,
        "four exports and six jumps have no default key: {count}"
    );
    run.text_rect(&format!("{count} more actions have no key yet."));
    let link = node_rect(&run.nodes, |n| {
        n.label() == Some("Customize…") && n.role() == egui::accesskit::Role::Link
    })
    .expect("the note's link");
    run.click(link.center());
    assert!(
        run.app.shortcut_help.editor.is_some(),
        "the link opened nothing"
    );

    run.app.shortcut_help.editor = None;
    let keyless: Vec<_> = Shortcut::all()
        .filter(|s| run.app.keymap.of(*s).next().is_none())
        .collect();
    for (i, shortcut) in keyless.iter().enumerate() {
        save(&mut run, shortcut.id(), &[&format!("F{}", 13 + i)]);
    }
    run.frames(9);
    assert_eq!(run.app.keyless_actions(), 0);
    assert!(
        !run.nodes.iter().any(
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
        let mut run = editor_run(test_app());
        if !editing {
            run.app.shortcut_help.editor = None;
        }
        save(&mut run, "add_marker", &["F13"]);
        settle_on(&mut run, vec2(300.0, 260.0));
        let (rect, screen) = (modal_rect(&run), run.screen());
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        let other = if editing { "Done" } else { "Customize…" };
        for label in [RESET, other, "Close keyboard shortcuts"] {
            // The button, not the link of the same name under the tables.
            let button = node_rect(&run.nodes, |n| {
                n.label() == Some(label) && n.role() == egui::accesskit::Role::Button
            })
            .unwrap_or_else(|| panic!("no {label:?}; {:?}", run.labels()));
            assert!(rect.contains_rect(button), "{label:?} at {button:?}");
        }
        let width = |run: &AppRun| {
            node_rect(&run.nodes, |n| n.label() == Some(RESET))
                .expect("the reset button")
                .width()
        };
        let narrow = width(&run);
        settle_on(&mut run, vec2(1000.0, 700.0));
        let wide = width(&run);
        assert!(narrow < wide, "{narrow} against {wide}");
    }
}

/// Tab walks the title row's buttons as they read, the close button
/// last: it takes widgets in the order they are made.
#[test]
fn tab_walks_the_title_row_left_to_right() {
    for editing in [false, true] {
        let mut run = editor_run(test_app());
        if !editing {
            run.app.shortcut_help.editor = None;
        }
        save(&mut run, "add_marker", &["F13"]);
        run.settle();
        let other = if editing { "Done" } else { "Customize…" };
        let row = [RESET, other, "Close keyboard shortcuts"];
        let mut walked = Vec::new();
        for _ in 0..200 {
            tap(&mut run, Key::Tab);
            let focused = run.focused().map(str::to_owned);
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
    let mut run = editor_run(test_app());
    run.app.shortcut_help.editor = None;
    save(&mut run, "meter:hold", &["F14"]);
    run.settle();
    assert!(run.says("Meter buttons"), "{:?}", run.labels());
    assert!(run.says("Press HOLD on the meter"));
    assert!(run.says("F14"));
}

#[test]
fn the_meter_group_follows_the_meter() {
    let shown = |app: App| {
        let mut run = editor_run(app);
        run.settle();
        run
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
        picked.texts()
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
    let mut run = editor_run(test_app());
    run.app.settings.shared.device_family = "ut61eplus".to_owned();
    save(&mut run, "meter:hold", &["F13"]);
    run.settle();
    assert!(!run.says("Keys saved for other meters"));
    assert!(
        !run.has("Keys saved for other meters"),
        "nothing saved for another meter"
    );

    save(&mut run, "meter:save", &["F14"]);
    save(&mut run, "meter:no_such_button", &["Ctrl+F15"]);
    // Closed until asked for.
    run.settle();
    assert!(!run.has("Remove the keys saved for save"));
    click(&mut run, "Keys saved for other meters");
    assert!(run.says("save") && run.says("F14"));
    assert!(run.says("no_such_button") && run.says("Ctrl+F15"));
    assert!(!run.has("Remove the keys saved for hold"));

    // A key saved for another meter is still an action's.
    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    tap(&mut run, Key::F14);
    assert!(matches!(state(&run), Editing::Conflict { .. }));
    assert!(
        run.says("F14 is the key for “Press STORE on the meter”. Replace takes it from there.")
    );
    tap(&mut run, Key::Escape);

    click(&mut run, "Remove the keys saved for save");
    assert_eq!(
        saved(&run),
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
    let mut run = editor_run(connected_to("ut61eplus"));
    run.size = vec2(600.0, 400.0);
    run.settle();
    waiting_for(&mut run, Shortcut::ConnectToggle, Place::Add);
    run.settle();
    let top = |run: &AppRun| {
        let chip =
            "Connect / Disconnect: Ctrl+O. Press Enter to change, Delete or Backspace to remove";
        run.node_rect(chip).center().y
    };
    let before = top(&run);
    assert_eq!(
        run.focused(),
        Some("Connect / Disconnect: press the key to use, Esc cancels")
    );
    assert!(run.app.toasts.is_empty());

    // N would add a marker; it becomes Connect's second key instead.
    run.frame(key_tap(Key::N));
    // A marker, or the toast that says why there is none.
    assert!(run.app.toasts.is_empty(), "N went on to mark the reading");
    assert!(matches!(state(&run), Editing::Conflict { .. }));
    run.frame(key_tap(Key::Escape));

    // An arrow would scroll the list and move the focus.
    waiting_for(&mut run, Shortcut::ConnectToggle, Place::Add);
    run.frame(vec![]);
    run.frame(key_tap(Key::ArrowDown));
    assert_eq!(run.app.shortcut_help.scroll, crate::app::HelpScroll::None);
    run.frames(6);
    assert_eq!(top(&run), before, "the arrow scrolled the list");
    assert_eq!(
        saved(&run),
        [("connect", vec!["Ctrl+O", "Down"])],
        "the arrow was not taken for the key"
    );
    assert_eq!(run.focused(), Some("Connect / Disconnect: add a key"));
    assert!(run.app.connection.state == crate::app::ConnectionState::Connected);
    assert!(!run.app.connection.paused);
}

/// The line under the list.
const NOTE: &str = "A key without Ctrl types into a note field instead while you are writing one.";

fn modal_rect(run: &AppRun) -> Rect {
    egui::AreaState::load(&run.ctx, egui::Id::unique("shortcut_help_modal"))
        .expect("the modal registers an area")
        .rect()
}

/// With room for every row the list shows whole, short of the height
/// the window caps it at, so nothing scrolls and no bar shows; in a
/// short window it scrolls between the title and the foot, which stay.
#[test]
fn the_list_scrolls_only_when_it_does_not_fit() {
    let last = "LIGHT: add a key";
    let mut run = editor_run(test_app());
    run.settle();
    let rect = modal_rect(&run);
    assert!(run.screen().contains_rect(rect), "{rect:?}");
    assert!(
        rect.height() < run.screen().height() - SCREEN_MARGIN - 1.0,
        "the editor {rect:?} is at the height cap: it scrolls with room to spare"
    );
    assert!(run.has(last) && run.says(NOTE));

    for size in [vec2(600.0, 400.0), vec2(300.0, 260.0)] {
        let mut run = editor_run(test_app());
        run.size = size;
        run.frames(7);
        let screen = run.screen();
        let rect = modal_rect(&run);
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
        // A row scrolled out of view keeps its node, below the modal.
        let shows = |run: &AppRun, label| rect.contains(run.node_rect(label).center());
        let foot = |run: &AppRun| rect.contains_rect(run.text_rect(NOTE));
        assert!(!shows(&run, last), "the whole list fits {screen:?}");
        assert!(foot(&run) && shows(&run, "Done"), "{screen:?}");
        let done = run.node_rect("Done").center();

        run.frame(key_tap(Key::End));
        run.frames(7);
        assert!(
            shows(&run, last),
            "End did not reach the last row at {screen:?}"
        );
        assert!(foot(&run));
        assert_eq!(
            run.node_rect("Done").center(),
            done,
            "the title row scrolled"
        );
    }
}

/// Every chip says which action and which key it is, and each button
/// with a glyph for a caption has a name.
#[test]
fn the_chips_are_named_for_a_screen_reader() {
    let mut run = editor_run(test_app());
    save(&mut run, "toggle_recording", &["Ctrl+Shift+R"]);
    run.settle();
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
        assert!(run.has(label), "no {label:?}; {:?}", run.labels());
    }
    // The fixed actions have no row.
    assert!(!run.labels().iter().any(|l| l.starts_with("Quit")));
    assert!(!run.labels().iter().any(|l| l.starts_with("Zoom")));
}

/// Enough frames in a window of `size` for the columns to be chosen, measured
/// and chosen again.
fn settle_on(run: &mut AppRun, size: Vec2) {
    run.size = size;
    run.frames(9);
}

fn columns(run: &AppRun) -> usize {
    columns_of(&run.ctx).0
}

/// How many columns the editor was laid out in, and whether for a list that
/// scrolls at rest.
fn columns_of(ctx: &egui::Context) -> (usize, bool) {
    let found = crate::layout::found(ctx, EDITOR).expect("the editor was drawn");
    let whole = found.form((EDITOR, "columns")).expect("a form");
    let form = found.form((EDITOR, "scrolls")).unwrap_or(whole);
    let at = ["one", "two", "three"].iter().position(|key| *key == form);
    (at.expect("a number of columns") + 1, whole == "scrolls")
}

const HEADINGS: [&str; 4] = [
    "General",
    "Graph navigation",
    "Graph overlays",
    "Meter buttons",
];

/// The groups run down one column, then the next: each heading under the
/// one before it or at the top of the column to its right.
fn assert_groups_in_order(run: &AppRun) {
    let headings = HEADINGS.map(|heading| run.text_rect(heading));
    for pair in headings.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let under = after.left() == before.left() && after.top() > before.top();
        let next_column = after.left() > before.left() && after.top() == headings[0].top();
        assert!(under || next_column, "{after:?} after {before:?}");
    }
}

/// The left edge of each column that holds a heading, and every group
/// whole under its own: each row starts at its heading's edge, below it.
fn column_edges(run: &AppRun) -> Vec<f32> {
    let mut edges: Vec<f32> = Vec::new();
    for (group, heading) in run.app.editor_groups(&run.ctx).iter().zip(HEADINGS) {
        let heading = run.text_rect(heading);
        for row in &group.rows {
            let label = run.text_rect(&row.label);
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
    let mut run = editor_run(test_app());
    run.settle();
    assert_eq!(columns(&run), 1, "a 2400 pt window split the list");
    modal_rect(&run).height()
}

/// Inside the window, short of the height it is capped at — so nothing
/// scrolls and no bar shows — and centred.
fn assert_whole_and_centred(run: &AppRun, screen: Rect) {
    let rect = modal_rect(run);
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
    for size in [vec2(600.0, 400.0), vec2(900.0, 300.0), vec2(300.0, 260.0)] {
        let mut run = editor_run(test_app());
        settle_on(&mut run, size);
        assert_eq!(columns(&run), 1, "{size:?}");
        assert_eq!(column_edges(&run).len(), 1, "{size:?}");
        let (rect, screen) = (modal_rect(&run), run.screen());
        assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
    }
}

/// A window too short for the list in one column and wide enough for
/// more shows it whole in the fewest columns that fit, the groups in
/// order down each. No group is ever split.
#[test]
fn a_wide_window_shows_the_groups_in_columns() {
    let one = height_in_one_column();
    let mut run = editor_run(test_app());
    settle_on(&mut run, vec2(2000.0, one - 40.0));
    assert_eq!(columns(&run), 2);
    let edges = column_edges(&run);
    assert_eq!(edges.len(), 2, "{edges:?}");
    assert!((edges[1] - edges[0] - COLUMN_WIDTH - COLUMN_GAP - 8.0).abs() < 1.0);
    assert_groups_in_order(&run);
    assert_whole_and_centred(&run, run.screen());
    let two = modal_rect(&run).height();

    settle_on(&mut run, vec2(2000.0, two - 40.0));
    assert_eq!(columns(&run), 3);
    let edges = column_edges(&run);
    assert_eq!(edges.len(), 3, "{edges:?}");
    assert_eq!(edges[2] - edges[1], edges[1] - edges[0], "uneven columns");
    assert_groups_in_order(&run);
    assert_whole_and_centred(&run, run.screen());

    // The same height in a window that holds only two: two, scrolling.
    settle_on(&mut run, vec2(1100.0, two - 40.0));
    assert_eq!(columns(&run), 2);
    assert_eq!(column_edges(&run).len(), 2);
    let (rect, screen) = (modal_rect(&run), run.screen());
    assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
    // And the layout does not flip from frame to frame.
    for _ in 0..5 {
        run.frame(vec![]);
        assert_eq!((columns(&run), modal_rect(&run)), (2, rect));
    }
}

/// The lines that open under a row while it is edited make its column
/// taller than the window has room for: the list scrolls, in the columns
/// it had, and nothing moves sideways.
#[test]
fn the_columns_stay_while_a_key_is_waited_for_or_asked_about() {
    let one = height_in_one_column();
    let mut run = editor_run(test_app());
    settle_on(&mut run, vec2(2000.0, one - 40.0));
    // Two columns with no room to spare, in a window wide enough for
    // three.
    let size = vec2(2000.0, modal_rect(&run).height() + SCREEN_MARGIN + 1.0);
    settle_on(&mut run, size);
    assert_eq!(columns(&run), 2);
    let screen = run.screen();
    let roomier = Rect::from_min_size(screen.min, size + vec2(0.0, 2.0));
    assert_whole_and_centred(&run, roomier);
    let edges = column_edges(&run);
    let rect = modal_rect(&run);
    let capped = |run: &AppRun| {
        let now = modal_rect(run);
        assert_eq!((now.left(), now.right()), (rect.left(), rect.right()));
        assert!(screen.contains_rect(now), "{now:?} outside {screen:?}");
        now.height() >= screen.height() - SCREEN_MARGIN - 1.0
    };

    // In the taller column, the graph's.
    let graph = Shortcut::Graph(crate::graph::GraphAction::WindowShorter);
    waiting_for(&mut run, graph, Place::Add);
    run.frames(9);
    assert!(matches!(state(&run), Editing::Capturing { .. }));
    assert_eq!(columns(&run), 2, "the wait for a key changed the columns");
    assert_eq!(column_edges(&run), edges);
    assert!(capped(&run), "the line under the row took no room");

    run.frame(key_tap(Key::Space));
    run.frames(9);
    assert!(matches!(state(&run), Editing::Conflict { .. }));
    assert_eq!(columns(&run), 2, "the question changed the columns");
    assert_eq!(column_edges(&run), edges);
    assert!(capped(&run));
    // The question and its answers are in view.
    assert!(modal_rect(&run).contains(run.node_rect("Replace").center()));
    assert!(modal_rect(&run).contains(run.node_rect("Cancel").center()));

    run.frame(key_tap(Key::Escape));
    run.frames(9);
    assert_eq!(state(&run), Editing::Resting);
    assert_eq!(columns(&run), 2);
    assert_eq!(column_edges(&run), edges);
    assert_eq!(modal_rect(&run), rect);
}

/// The heights of the lowest windows, all of them wide, that show the list
/// whole in one, two and three columns at the most.
fn column_changes(run: &mut AppRun) -> [f32; 3] {
    [1, 2, 3].map(|most| {
        let (mut low, mut high) = (200.0, 2000.0);
        while high - low > 1.0 {
            run.size = vec2(2000.0, f32::floor((low + high) / 2.0));
            run.frame(vec![]);
            let (columns, scrolls) = columns_of(&run.ctx);
            if columns <= most && !scrolls {
                high = run.size.y;
            } else {
                low = run.size.y;
            }
        }
        high
    })
}

/// By a point at a time, a window that grows folds the editor once at each
/// change and one that shrinks again folds it at the same ones; and all of it
/// is in the window, or scrolls between its title and its note, from the
/// first frame on.
#[test]
fn a_resize_by_a_point_never_turns_the_editor_to_and_fro() {
    let mut run = editor_run(test_app());
    run.settle();
    let [one, two, three] = column_changes(&mut run);
    let column = |n: f32| n * COLUMN_WIDTH + (n - 1.0) * 32.0 + 28.0;
    let mut sweeps = Vec::new();
    for width in [800.0, 1750.0] {
        sweeps.push(a_point_apart([three, two, one], |h| vec2(width, h)));
    }
    for height in [(three + two) / 2.0, one + 20.0] {
        let widths = [270.0, column(1.0), column(2.0), column(3.0)];
        sweeps.push(a_point_apart(widths, |w| vec2(w, height)));
    }
    let mut seen = std::collections::BTreeSet::new();
    for sweep in sweeps {
        seen.extend(sweep_forms(&sweep, |size| {
            run.size = size;
            run.frame(vec![]);
            let (rect, screen) = (modal_rect(&run), run.screen());
            assert!(screen.contains_rect(rect), "{rect:?} is out of {screen:?}");
            let off = rect.center() - screen.center();
            assert!(off.abs().max_elem() <= 1.0, "{rect:?} is off centre");
            for part in [
                run.text_rect(NOTE),
                run.node_rect("Done"),
                run.node_rect("Close keyboard shortcuts"),
            ] {
                assert!(
                    rect.expand(1.0).contains_rect(part),
                    "{part:?} is cut off by {rect:?} in {size}"
                );
            }
            columns_of(&run.ctx)
        }));
    }
    let all = [1, 2, 3].map(|columns| [(columns, false), (columns, true)]);
    assert!(seen.iter().eq(all.iter().flatten()), "only {seen:?}");
}

/// Around a change of columns a question under a row leaves every group in
/// the column it had, and is in view with its answers.
#[test]
fn a_question_near_a_change_of_columns_moves_nothing_sideways() {
    let mut run = editor_run(test_app());
    run.settle();
    let [one, two, _] = column_changes(&mut run);
    let graph = Shortcut::Graph(crate::graph::GraphAction::WindowShorter);
    for change in [one, two] {
        for by in [-12.0, -1.0, 0.0, 1.0, 12.0] {
            settle_on(&mut run, vec2(2000.0, change + by));
            let (shown, edges) = (columns_of(&run.ctx), column_edges(&run));
            let rect = modal_rect(&run);
            waiting_for(&mut run, graph, Place::Add);
            run.frame(key_tap(Key::Space));
            for _ in 0..9 {
                run.frame(vec![]);
                assert_eq!(columns_of(&run.ctx), shown, "{by} from {change}");
                assert_eq!(column_edges(&run), edges, "{by} from {change}");
            }
            assert!(matches!(state(&run), Editing::Conflict { .. }));
            let now = modal_rect(&run);
            assert!(run.screen().contains_rect(now), "{now:?}");
            assert_eq!((now.left(), now.right()), (rect.left(), rect.right()));
            for answer in ["Replace", "Cancel"] {
                let answer = run.node_rect(answer);
                assert!(now.contains_rect(answer), "{answer:?} is out of {now:?}");
            }
            run.frame(key_tap(Key::Escape));
            run.frames(9);
            assert_eq!(modal_rect(&run), rect, "{by} from {change}");
        }
    }
}

/// Tab runs down the first column before it enters the second.
#[test]
fn tab_walks_a_column_before_the_next() {
    let one = height_in_one_column();
    let mut run = editor_run(test_app());
    settle_on(&mut run, vec2(2000.0, one - 40.0));
    assert_eq!(columns(&run), 2);
    // The last group is in the last column, whichever others are.
    let second = run.text_rect("Meter buttons").left();
    let mut entered = false;
    let mut last = run.focused().map(str::to_owned);
    for _ in 0..200 {
        run.frame(key_tap(Key::Tab));
        run.frame(vec![]);
        let Some(label) = run.focused() else { break };
        let x = run.node_rect(label).center().x;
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
    let mut run = editor_run(test_app());
    save(&mut run, "add_marker", &["N", "F13"]);
    run.settle();
    // Joined to its key, at its right.
    let (key, cross) = (
        run.node_rect(MARKER_N).center(),
        run.node_rect(MARKER_REMOVE).center(),
    );
    assert!(cross.x > key.x && cross.y == key.y, "{key:?} {cross:?}");
    // Not on the "+".
    assert!(!run.labels().iter().any(|l| l.contains("remove add")));
    assert_eq!(
        run.labels()
            .iter()
            .filter(|l| l.starts_with("Add a marker at the reading on screen: remove"))
            .count(),
        2
    );

    click(&mut run, MARKER_REMOVE);
    assert_eq!(saved(&run), [("add_marker", vec!["F13"])]);
    assert_eq!(state(&run), Editing::Resting);
    assert!(!run.has(MARKER_REMOVE));
    click(
        &mut run,
        "Add a marker at the reading on screen: remove F13",
    );
    assert_eq!(saved(&run), [("add_marker", vec![])]);
}

/// The "×" is the pointer's: Tab goes from a key to the next key or the
/// "+", and the chip that waits for its key or its answer has none.
#[test]
fn tab_skips_the_cross_and_a_waiting_chip_has_none() {
    let mut run = editor_run(test_app());
    let first = Slot {
        shortcut: Shortcut::AddMarker,
        place: Place::Key(0),
    };
    run.settle();
    focus(&mut run, first);
    assert_eq!(run.focused(), Some(MARKER_N));
    tap(&mut run, Key::Tab);
    assert_eq!(run.focused(), Some(MARKER_ADD));

    waiting_for(&mut run, Shortcut::AddMarker, Place::Key(0));
    run.settle();
    assert!(run.has(MARKER_WAITING) && !run.has(MARKER_REMOVE));
    // Still there on the other rows.
    assert!(run.has("Pause / Resume: remove Space"));
    tap(&mut run, Key::Space);
    assert!(matches!(state(&run), Editing::Conflict { .. }));
    assert!(!run.has(MARKER_REMOVE));
}

/// Delete and Backspace remove the key that has the focus; pressed for
/// a chip that was clicked, and so waits for its key, they are that key.
#[test]
fn delete_pressed_for_a_clicked_key_is_bound() {
    let mut run = editor_run(test_app());
    click(&mut run, MARKER_N);
    assert!(matches!(state(&run), Editing::Capturing { .. }));
    tap(&mut run, Key::Delete);
    assert_eq!(saved(&run), [("add_marker", vec!["Delete"])]);
    assert_eq!(state(&run), Editing::Resting);

    waiting_for(&mut run, Shortcut::AddMarker, Place::Add);
    tap(&mut run, Key::Backspace);
    assert_eq!(saved(&run), [("add_marker", vec!["Delete", "Backspace"])]);
}

/// The chords that edit text are refused in whichever shape they come:
/// as keys, or as the clipboard events egui-winit makes of three of
/// them. Ctrl+V with nothing to paste comes as its release alone.
#[test]
fn every_text_editing_chord_is_refused_in_every_shape() {
    let refused = |events: Vec<egui::Event>, key: &str| {
        let mut run = editor_run(test_app());
        run.settle();
        let slot = waiting_for(&mut run, Shortcut::AddMarker, Place::Key(0));
        run.settle();
        run.frame(events);
        run.settle();
        let line = format!("Ctrl+{key} edits text in a field and can't be a shortcut.");
        assert!(run.says(&line), "no {line:?}");
        assert!(
            matches!(state(&run), Editing::Capturing { slot: s, refused: Some(_), .. } if s == slot),
            "Ctrl+{key}: {:?}",
            state(&run)
        );
        assert_eq!(saved(&run), [], "Ctrl+{key} was bound");
        assert_eq!(run.focused(), Some(MARKER_WAITING));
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
    let mut run = editor_run(test_app());
    run.settle();
    assert!(run.says("Click a key to change it, × to remove it, + to add one."));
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
fn global_editor() -> (AppRun, Handle) {
    let system = Handle::default();
    let mut app = test_app();
    app.global_keys = GlobalKeys::with(system.backend());
    (editor_run(app), system)
}

fn f(key: Key) -> Chord {
    Chord::new(Modifiers::NONE, key)
}

/// Where no key can be global the "+" adds a key as it always did,
/// with no menu to pass through.
#[test]
fn plus_adds_a_key_directly_where_no_key_can_be_global() {
    let mut run = editor_run(test_app());
    click(&mut run, RECORD_ADD);
    assert_eq!(
        state(&run),
        Editing::Capturing {
            slot: record_add(),
            global: false,
            refused: None
        }
    );
    assert!(!run.has("Add a global key…"));
}

#[test]
fn plus_opens_a_menu_and_a_global_key_is_added_from_it() {
    let (mut run, system) = global_editor();
    click(&mut run, RECORD_ADD);
    assert_eq!(
        state(&run),
        Editing::Choosing {
            shortcut: Shortcut::ToggleRecording
        }
    );
    assert!(run.has("Add a key") && run.has("Add a global key…"));
    assert_eq!(run.focused(), Some("Add a key"), "{:?}", run.labels());

    click(&mut run, "Add a global key…");
    assert_eq!(
        state(&run),
        Editing::Capturing {
            slot: record_add(),
            global: true,
            refused: None
        }
    );
    assert!(!run.has("Add a global key…"), "the menu stayed open");
    assert_eq!(run.focused(), Some(RECORD_WAITING));
    assert!(run.says(
        "Press the key to use while another app has the focus. Esc cancels. If nothing happens, the system keeps that key for itself."
    ));

    tap(&mut run, Key::F13);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );
    assert_eq!(system.held(), [f(Key::F13)]);
    assert!(run.has(RECORD_F13_GLOBAL), "{:?}", run.labels());
    assert_eq!(run.focused(), Some(RECORD_ADD));
    // A function key is nobody's to type: nothing to warn of.
    assert!(
        !run.nodes
            .iter()
            .any(|(_, n)| { n.value().is_some_and(|text| text.contains("no other app")) })
    );
}

/// The first choice adds a key of the window's own.
#[test]
fn the_menus_first_choice_adds_an_ordinary_key() {
    let (mut run, system) = global_editor();
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a key");
    tap(&mut run, Key::F13);
    assert_eq!(saved(&run), [("toggle_recording", vec!["Ctrl+R", "F13"])]);
    assert_eq!(system.held(), []);
}

/// A global key saved for another meter is written as a row's is: its
/// key under the mark, not the settings' own spelling of it.
#[test]
fn a_global_key_saved_for_another_meter_is_marked() {
    let mut run = editor_run(test_app());
    run.app.settings.shared.device_family = "ut61eplus".to_owned();
    save(&mut run, "meter:save", &["F14", "Global+Ctrl+F15"]);
    click(&mut run, "Keys saved for other meters");
    let keys = format!("F14 / {} Ctrl+F15", global_keys::MARK);
    let said: Vec<_> = run.nodes.iter().filter_map(|(_, n)| n.value()).collect();
    assert!(run.says(&keys), "{said:?}");
}

/// The menu by keyboard: Enter on "+" opens it with the keyboard on its
/// first choice, the arrows move between the two and stop at the ends,
/// Enter picks, and Esc or Tab leaves for the "+".
#[test]
fn the_menu_is_used_from_the_keyboard() {
    let (mut run, _system) = global_editor();
    run.settle();
    focus(&mut run, record_add());
    assert_eq!(run.focused(), Some(RECORD_ADD));
    let choosing = Editing::Choosing {
        shortcut: Shortcut::ToggleRecording,
    };

    tap(&mut run, Key::Enter);
    assert_eq!(state(&run), choosing);
    assert_eq!(run.focused(), Some("Add a key"));
    tap(&mut run, Key::ArrowDown);
    assert_eq!(run.focused(), Some("Add a global key…"));
    tap(&mut run, Key::ArrowDown);
    assert_eq!(run.focused(), Some("Add a global key…"));
    tap(&mut run, Key::ArrowUp);
    assert_eq!(run.focused(), Some("Add a key"));
    tap(&mut run, Key::ArrowUp);
    assert_eq!(run.focused(), Some("Add a key"));

    // Esc leaves the menu, and not the editor under it.
    tap(&mut run, Key::Escape);
    assert_eq!(state(&run), Editing::Resting);
    assert!(run.app.shortcut_help.open && run.app.shortcut_help.editor.is_some());
    assert_eq!(run.focused(), Some(RECORD_ADD));
    assert!(!run.has("Add a global key…"));

    // So does Tab, in either direction, without walking on.
    for held in [Modifiers::NONE, Modifiers::SHIFT] {
        tap(&mut run, Key::Enter);
        assert_eq!(state(&run), choosing);
        tap_with(&mut run, Key::Tab, held);
        assert_eq!(state(&run), Editing::Resting);
        assert_eq!(run.focused(), Some(RECORD_ADD));
    }

    // Down and Enter: the second choice.
    tap(&mut run, Key::Enter);
    tap(&mut run, Key::ArrowDown);
    tap(&mut run, Key::Enter);
    assert_eq!(
        state(&run),
        Editing::Capturing {
            slot: record_add(),
            global: true,
            refused: None
        }
    );
    tap(&mut run, Key::F14);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+F14"])]
    );
    assert!(saved(&run).len() == 1, "nothing saved behind the menu");
}

/// A click elsewhere closes the menu, and so does "+" again.
#[test]
fn a_click_elsewhere_closes_the_menu() {
    let (mut run, _system) = global_editor();
    click(&mut run, RECORD_ADD);
    assert!(matches!(state(&run), Editing::Choosing { .. }));
    // On the title, which is no control.
    run.click(run.text_rect("Customize shortcuts").center());
    run.settle();
    assert_eq!(state(&run), Editing::Resting);
    assert!(!run.has("Add a global key…"));

    click(&mut run, RECORD_ADD);
    assert!(matches!(state(&run), Editing::Choosing { .. }));
    click(&mut run, RECORD_ADD);
    assert_eq!(state(&run), Editing::Resting);
    assert!(saved(&run).is_empty());
}

/// The menu is no stop of its own: Tab from the key before "+" still
/// lands on "+", and from "+" on the next row.
#[test]
fn the_rows_tab_order_is_what_it_was() {
    let walk = |mut run: AppRun| {
        run.settle();
        let first = Slot {
            shortcut: Shortcut::ToggleRecording,
            place: Place::Key(0),
        };
        focus(&mut run, first);
        let mut stops = vec![run.focused().map(str::to_owned)];
        for _ in 0..2 {
            tap(&mut run, Key::Tab);
            stops.push(run.focused().map(str::to_owned));
        }
        stops
    };
    let plain = walk(editor_run(test_app()));
    let (run, _system) = global_editor();
    let with_menu = walk(run);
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
    let (mut run, _system) = global_editor();
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    side_tap(&mut run, egui::PointerButton::Extra1, Modifiers::NONE);
    assert!(matches!(
        state(&run),
        Editing::Capturing {
            global: true,
            refused: Some((_, Unbindable::SideButtonGlobal)),
            ..
        }
    ));
    assert!(
        run.says("Mouse back is a mouse button, and only a key can be a global key."),
        "{:?}",
        run.texts()
    );
    assert!(saved(&run).is_empty());
}

/// A global key that is another action's key is asked about like any
/// other, and Replace moves it with its kind.
#[test]
fn a_global_key_in_use_is_asked_about() {
    let (mut run, system) = global_editor();
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    tap(&mut run, Key::N);
    assert!(matches!(
        state(&run),
        Editing::Conflict {
            holder: Shortcut::AddMarker,
            ..
        }
    ));
    assert!(run.says(
        "N is the key for “Add a marker at the reading on screen”. Replace takes it from there."
    ));
    click(&mut run, "Replace");
    assert_eq!(
        saved(&run),
        [
            ("add_marker", vec![]),
            ("toggle_recording", vec!["Ctrl+R", "Global+N"])
        ]
    );
    assert_eq!(system.held(), [f(Key::N)]);

    // And the reverse: the global key pressed for another action's
    // ordinary key. The system gave it back for the wait, so the press
    // arrives.
    click(&mut run, MARKER_ADD);
    click(&mut run, "Add a key");
    assert_eq!(system.held(), [], "held while a key is waited for");
    tap(&mut run, Key::N);
    assert!(matches!(
        state(&run),
        Editing::Conflict {
            holder: Shortcut::ToggleRecording,
            ..
        }
    ));
    click(&mut run, "Replace");
    assert_eq!(saved(&run), []);
    run.settle();
    assert_eq!(system.held(), []);
}

/// While a chip waits the system holds no key, and holds them again
/// once the wait is over.
#[test]
fn the_global_keys_are_given_back_while_a_chip_waits() {
    let (mut run, system) = global_editor();
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    run.settle();
    assert_eq!(system.held(), [f(Key::F13)]);
    click(&mut run, RECORD_F13_GLOBAL);
    assert!(matches!(
        state(&run),
        Editing::Capturing { global: true, .. }
    ));
    assert_eq!(system.held(), []);
    // Its own key pressed again changes nothing, and it is held again.
    tap(&mut run, Key::F13);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );
    run.settle();
    assert_eq!(system.held(), [f(Key::F13)]);
    // A key changed stays the kind it was.
    click(&mut run, RECORD_F13_GLOBAL);
    tap(&mut run, Key::F14);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+F14"])]
    );
    run.settle();
    assert_eq!(system.held(), [f(Key::F14)]);
}

/// `key` pressed and released where a US keyboard has `position`: on
/// AZERTY, `A` at `Q`.
fn tap_at(run: &mut AppRun, key: Key, position: Key) {
    let events = [true, false].map(|pressed| egui::Event::Key {
        key,
        physical_key: Some(position),
        pressed,
        repeat: false,
        modifiers: CTRL | Modifiers::ALT,
    });
    run.frame(events.to_vec());
    run.settle();
}

/// A global key remembers where on the keyboard it was pressed, for a
/// system that holds a key by its place; the chip and the file name
/// the key by what it types. A key of the window's own remembers it
/// too, even where a US keyboard has the key there: it answers there.
#[test]
fn a_global_key_remembers_where_it_was_pressed() {
    let (mut run, system) = global_editor();
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    tap_at(&mut run, Key::A, Key::Q);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@Q"])]
    );
    let chip = "Toggle recording: Ctrl+Alt+A, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
    assert!(run.has(chip), "{:?}", run.labels());
    let ctrl_alt_a = Chord::new(CTRL | Modifiers::ALT, Key::A);
    assert_eq!(system.held(), [ctrl_alt_a]);
    assert_eq!(system.last_position(), Some(Key::Q));

    // Given again by a press elsewhere, it is held there.
    click(&mut run, chip);
    tap_at(&mut run, Key::A, Key::W);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@W"])]
    );
    assert_eq!(system.held(), [ctrl_alt_a]);
    assert_eq!(system.last_position(), Some(Key::W));

    // Pressed where a US keyboard has it, there is nothing to keep;
    // nor where the system does not say where.
    click(&mut run, chip);
    tap_at(&mut run, Key::A, Key::A);
    let plain = [("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A"])];
    assert_eq!(saved(&run), plain);
    assert_eq!(system.last_position(), None);
    click(&mut run, chip);
    tap_at(&mut run, Key::A, Key::Q);
    click(&mut run, chip);
    tap_with(&mut run, Key::A, CTRL | Modifiers::ALT);
    assert_eq!(saved(&run), plain);

    // A key of the window's own.
    click(&mut run, MARKER_ADD);
    click(&mut run, "Add a key");
    tap_at(&mut run, Key::B, Key::N);
    assert_eq!(saved(&run)[0], ("add_marker", vec!["N", "Ctrl+Alt+B@N"]));
    click(&mut run, MARKER_ADD);
    click(&mut run, "Add a key");
    tap_at(&mut run, Key::Num0, Key::Num0);
    assert_eq!(
        saved(&run)[0],
        ("add_marker", vec!["N", "Ctrl+Alt+B@N", "Ctrl+Alt+0@0"])
    );
}

/// A key of the window's given by a press reads as the keyboard prints
/// the key at that place, on its chip and in what the editor says of
/// it: AZERTY's `:` key pressed with Ctrl and Alt is `Period` to egui.
#[test]
fn a_window_key_reads_as_the_keyboard_prints_it() {
    let (mut run, _system) = global_editor();
    let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
    run.app.key_layout = layout.backend();
    click(&mut run, MARKER_ADD);
    click(&mut run, "Add a key");
    tap_at(&mut run, Key::Period, Key::Period);
    assert_eq!(
        saved(&run)[0],
        ("add_marker", vec!["N", "Ctrl+Alt+.@Period"])
    );
    let chip = "Add a marker at the reading on screen: Ctrl+Alt+:. Press Enter to change, Delete or Backspace to remove";
    assert!(run.has(chip), "{:?}", run.labels());
    // The same key pressed for another action: asked about under the
    // same name.
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a key");
    tap_at(&mut run, Key::Period, Key::Period);
    assert!(matches!(state(&run), Editing::Conflict { .. }));
    let question = "Ctrl+Alt+: is the key for “Add a marker at the reading on screen”. Replace takes it from there.";
    assert!(run.says(question), "{:?}", run.texts());
}

/// The place goes with the key through the question a key in use
/// asks, and a reset leaves nothing of it.
#[test]
fn a_position_survives_replace_and_not_a_reset() {
    let (mut run, system) = global_editor();
    save(&mut run, "add_marker", &["Ctrl+Alt+A"]);
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    tap_at(&mut run, Key::A, Key::Q);
    assert!(matches!(state(&run), Editing::Conflict { .. }));
    click(&mut run, "Replace");
    assert_eq!(
        saved(&run),
        [
            ("add_marker", vec![]),
            ("toggle_recording", vec!["Ctrl+R", "Global+Ctrl+Alt+A@Q"])
        ]
    );
    assert_eq!(system.last_position(), Some(Key::Q));
    shortcuts::reset(
        &mut run.app.settings.keybindings,
        &run.app.keymap,
        Shortcut::ToggleRecording,
    );
    assert_eq!(saved(&run), [("add_marker", vec![])]);
    run.settle();
    assert_eq!(system.held(), []);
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

    let (mut run, system) = global_editor();
    system.refuse(f(Key::F13), Refusal::Taken);
    system.refuse(f(Key::F14), Refusal::NoSuchKey);
    save(
        &mut run,
        "toggle_recording",
        &[
            "Global+N",
            "Global+F13",
            "Global+F14",
            "Global+F15",
            "Global+Ctrl+Alt+R",
        ],
    );
    run.settle();
    for note in [TYPING, TAKEN, NO_KEY] {
        assert!(run.says(note), "{note:?} missing: {:?}", run.texts());
    }
    assert!(!run.says(FAILED));
    system.lose(f(Key::F15), Refusal::Failed);
    run.frame(vec![]);
    run.settle();
    assert!(run.says(FAILED), "{:?}", run.texts());
    // None for the held key that types nothing.
    assert!(
        !run.texts().iter().any(|text| text.contains("Ctrl+Alt+R")),
        "{:?}",
        run.texts()
    );

    // A note leaves with its key.
    save(&mut run, "toggle_recording", &["Global+Ctrl+Alt+R"]);
    run.settle();
    assert!(!run.says(TYPING) && !run.says(TAKEN));

    // Without a backend the key is marked and explained all the same:
    // a settings file from another session.
    let mut run = editor_run(test_app());
    save(&mut run, "toggle_recording", &["Global+F13"]);
    run.settle();
    assert!(run.says(UNSUPPORTED), "{:?}", run.texts());
    assert!(run.has(RECORD_F13_GLOBAL));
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

    let (mut run, system) = global_editor();
    system.ask_the_desktop();
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    assert_eq!(system.asked(), 0, "asked while the chip waits");
    tap(&mut run, Key::F13);
    run.settle();
    assert_eq!(system.waiting().len(), 1);
    assert_eq!(system.sets_sent(), 1);
    assert!(run.says(PENDING), "{:?}", run.texts());
    assert!(run.has(RECORD_F13_GLOBAL), "{:?}", run.labels());

    system.grant(f(Key::F13), Some("Super+R"));
    run.frame(vec![]);
    run.settle();
    assert!(!run.says(PENDING));
    assert!(run.says(GRANTED_AS), "{:?}", run.texts());
    assert!(run.has(RECORD_SUPER_R), "{:?}", run.labels());
    assert!(!run.has(RECORD_F13_GLOBAL));
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );

    // Granted as asked after all: the chip is the key's own, no note.
    system.grant(f(Key::F13), None);
    run.frame(vec![]);
    run.settle();
    assert!(run.has(RECORD_F13_GLOBAL), "{:?}", run.labels());
    assert!(!run.says(GRANTED_AS));

    // Another key, which the desktop does not grant.
    let (mut run, system) = global_editor();
    system.ask_the_desktop();
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    run.settle();
    system.deny(f(Key::F13));
    run.frame(vec![]);
    run.settle();
    assert!(run.says(DENIED), "{:?}", run.texts());
    assert!(run.has(RECORD_F13_GLOBAL));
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
    let help_row = |run: &AppRun| {
        shortcuts::help_rows(
            &run.app.keymap,
            &run.ctx,
            &run.app.l10n,
            Section::General,
            false,
            false,
        )
        .map(|(key, ..)| key)
        .find(|key| key.contains("Ctrl+Alt"))
    };

    let azerty = || key_layout::fake::Layout::typing(key_layout::fake::AZERTY).backend();
    let (mut run, system) = global_editor();
    system.hold_by_place();
    run.app.key_layout = azerty();
    save(&mut run, "toggle_recording", &["Global+Ctrl+Alt+."]);
    run.settle();
    assert!(run.has(AS_PRINTED), "{:?}", run.labels());
    assert!(!run.says("instead"), "{:?}", run.texts());
    assert_eq!(help_row(&run), Some(global_keys::marked("Ctrl+Alt+:")));
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Global+Ctrl+Alt+."])]
    );

    // The same key on a keyboard that prints what egui calls it, and
    // one the system does not hold: the chord's own name.
    let (mut run, system) = global_editor();
    system.hold_by_place();
    run.app.key_layout = key_layout::fake::Layout::typing(key_layout::fake::US).backend();
    save(&mut run, "toggle_recording", &["Global+Ctrl+Alt+."]);
    run.settle();
    assert!(run.has(AS_NAMED), "{:?}", run.labels());
    assert_eq!(help_row(&run), Some(global_keys::marked("Ctrl+Alt+.")));
    let (mut run, system) = global_editor();
    system.hold_by_place();
    run.app.key_layout = azerty();
    system.refuse(colon, Refusal::Taken);
    save(&mut run, "toggle_recording", &["Global+Ctrl+Alt+."]);
    run.settle();
    assert!(run.has(AS_NAMED), "{:?}", run.labels());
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
    let (mut run, system) = global_editor();
    system.hold_by_place();
    let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
    run.app.key_layout = layout.backend();
    save(&mut run, "toggle_recording", &["Global+Ctrl+Alt+."]);
    save(&mut run, "add_marker", &["A@Q", "Shift+1@1"]);
    run.settle();
    for label in [
        chip("Toggle recording", "Ctrl+Alt+:", true),
        chip(MARKER, "A", false),
        chip(MARKER, "1", false),
    ] {
        assert!(run.has(&label), "{label}: {:?}", run.labels());
    }
    let asked = system.asked();

    layout.switch_to(key_layout::fake::US);
    run.settle();
    for label in [
        chip("Toggle recording", "Ctrl+Alt+.", true),
        chip(MARKER, "Q", false),
        chip(MARKER, "!", false),
    ] {
        assert!(run.has(&label), "{label}: {:?}", run.labels());
    }
    assert_eq!(system.asked(), asked + 1, "asked again at the place");
    run.settle();
    assert_eq!(system.asked(), asked + 1);
}

/// The keymap is brought in line once a frame: the frame's later calls
/// leave a layout switch to the next frame, unless the settings changed,
/// which is taken at once.
#[test]
fn the_keymap_is_brought_in_line_once_a_frame() {
    let (mut run, system) = global_editor();
    system.hold_by_place();
    let layout = key_layout::fake::Layout::typing(key_layout::fake::AZERTY);
    run.app.key_layout = layout.backend();
    save(&mut run, "toggle_recording", &["Global+Ctrl+Alt+."]);
    run.settle();
    run.app.sync_keymap(&run.ctx);
    let asked = system.asked();

    layout.switch_to(key_layout::fake::US);
    run.app.sync_keymap(&run.ctx);
    assert_eq!(system.asked(), asked, "the same frame");
    save(&mut run, "add_marker", &["Global+B"]);
    run.app.sync_keymap(&run.ctx);
    // The new key, and the key at the place the switch moved.
    assert_eq!(system.asked(), asked + 2, "at once");
    run.settle();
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

fn picking_editor(how: Change) -> (AppRun, Handle) {
    let (run, system) = global_editor();
    system.pick_the_keys(how);
    (run, system)
}

fn desktops(shortcut: Shortcut) -> Chord {
    BoundKey::desktops(shortcut).chord
}

/// The chord of the key of the desktop's choosing `shortcut` has.
fn added_desktops(run: &AppRun, shortcut: Shortcut) -> Chord {
    let keys = run.app.keymap.bound_keys(shortcut);
    keys.iter().find(|key| key.is_desktops()).unwrap().chord
}

/// Where the desktop picks the key, a global key is added without one
/// being pressed here: the desktop is asked at once, the chip waits
/// under a note and then shows the desktop's words for the key.
#[test]
fn a_global_key_is_added_without_a_press_where_the_desktop_picks() {
    let (mut run, system) = picking_editor(Change::Settings);
    click(&mut run, RECORD_ADD);
    assert!(run.has("Add a global key…"));
    click(&mut run, "Add a global key…");
    assert_eq!(state(&run), Editing::Resting, "a key is waited for");
    // Saved with a token of its own.
    let record = added_desktops(&run, Shortcut::ToggleRecording);
    let written = record.written(false);
    assert!(written.starts_with("Global~"), "{written}");
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", written.as_str()])]
    );
    run.settle();
    assert_eq!(system.waiting().len(), 1);
    assert_eq!(system.sets_sent(), 1);
    assert!(run.says(DESKTOP_PENDING), "{:?}", run.texts());
    // The chip has the keyboard, and says what a click does meanwhile.
    assert!(run.has(RECORD_DESKTOPS_ASK), "{:?}", run.labels());
    assert_eq!(run.focused(), Some(RECORD_DESKTOPS_ASK));
    assert!(run.app.toasts.is_empty());

    system.grant(record, Some("Super+R"));
    run.frame(vec![]);
    run.settle();
    assert!(!run.says(DESKTOP_PENDING));
    assert!(run.has(RECORD_DESKTOPS_SETTINGS), "{:?}", run.labels());
    // No note: not the one of a key the desktop changed, and not the
    // warning of a key that types, which the app cannot know it does.
    assert!(
        !run.texts()
            .iter()
            .any(|v| v.contains("assigned") || v.contains("typed")),
        "{:?}",
        run.texts()
    );

    // Asked for again, the action keeps the one it has.
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", written.as_str()])]
    );
    assert_eq!(system.asked(), 1);
    assert_eq!(run.focused(), Some(RECORD_DESKTOPS_SETTINGS));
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
    let (mut run, system) = picking_editor(Change::Settings);
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    run.settle();
    let added = added_desktops(&run, Shortcut::ToggleRecording);
    system.deny(added);
    run.frame(vec![]);
    run.settle();
    assert_eq!(saved(&run), [] as [(&str, Vec<&str>); 0]);
    assert_eq!(run.app.toasts.messages(), [TURNED_DOWN]);
    assert!(!run.says(DESKTOP_DENIED) && !run.says(DESKTOP_PENDING));
    assert_eq!(run.focused(), Some(RECORD_ADD));
    assert_eq!(state(&run), Editing::Resting);
    assert_eq!((system.sets_sent(), system.waiting().len()), (1, 0));

    // At the start, from the settings, with the editor shut; a key
    // with a key of its own in the same set stays, refused.
    let (mut run, system) = picking_editor(Change::Settings);
    run.app.shortcut_help.editor = None;
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    save(&mut run, "add_marker", &["Global+F13"]);
    run.frame(vec![]);
    system.deny(desktops(Shortcut::ToggleRecording));
    system.deny(f(Key::F13));
    run.frame(vec![]);
    run.frame(vec![]);
    assert_eq!(saved(&run), [("add_marker", vec!["Global+F13"])]);
    assert_eq!(run.app.toasts.messages(), [TURNED_DOWN]);
    assert_eq!(system.sets_sent(), 1);
}

/// A key of the desktop's choosing lost any other way stays in the
/// settings: they may serve a session where the desktop answers.
#[test]
fn a_desktops_key_is_kept_when_the_desktop_fails() {
    let record = desktops(Shortcut::ToggleRecording);
    let kept = [("toggle_recording", vec!["Ctrl+R", "Global"])];
    // No portal on this desktop after all.
    let (mut run, system) = picking_editor(Change::Settings);
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    system.vanish();
    run.frame(vec![]);
    run.settle();
    assert_eq!(saved(&run), kept);
    assert!(run.app.toasts.is_empty());
    // The desktop stopped answering, before its answer and after.
    for granted in [false, true] {
        let (mut run, system) = picking_editor(Change::Settings);
        save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
        run.settle();
        if granted {
            system.grant(record, Some("Super+R"));
            run.settle();
            system.lose(record, Refusal::Failed);
        } else {
            system.fail(record);
        }
        run.frame(vec![]);
        run.settle();
        assert_eq!(saved(&run), kept, "{granted}");
        assert!(run.app.toasts.is_empty());
    }
}

/// A key of the desktop's choosing removed and added again is another
/// key: the desktop, which remembers the one it gave the old one and
/// would give it again without asking, is asked for one it has never
/// seen. The settings keep which, so the next start asks for the same.
#[test]
fn a_desktops_key_added_again_is_asked_for_as_another() {
    let (mut run, system) = picking_editor(Change::Settings);
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    run.settle();
    let first = added_desktops(&run, Shortcut::ToggleRecording);
    assert_eq!(system.waiting()[0].0, first);
    system.grant(first, Some("Super+R"));
    run.settle();
    click(&mut run, "Toggle recording: remove Super+R");
    run.settle();
    assert_eq!(saved(&run), [] as [(&str, Vec<&str>); 0]);
    // Time passes between a removal and the next click.
    std::thread::sleep(std::time::Duration::from_millis(2));
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    run.settle();
    let second = added_desktops(&run, Shortcut::ToggleRecording);
    assert_ne!(second, first);
    assert_ne!(second.desktops_token(), None);
    assert_eq!(system.waiting().len(), 1);
    assert_eq!(system.waiting()[0].0, second);

    // Started again on the settings as saved: the same key.
    let keymap = shortcuts::Keymap::new(&run.app.settings.keybindings, false);
    let reread = keymap.bound_keys(Shortcut::ToggleRecording);
    assert!(reread.iter().any(|key| key.chord == second));
    // And settings from before there were tokens: the key they had.
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    let old = added_desktops(&run, Shortcut::ToggleRecording);
    assert_eq!(old, desktops(Shortcut::ToggleRecording));
}

/// A click on the desktop's key, or Enter, waits for no key: it opens
/// the desktop's settings where it has them, and has it ask again
/// where not, or where it assigned none.
#[test]
fn a_click_on_the_desktops_key_goes_to_the_desktop() {
    let record = desktops(Shortcut::ToggleRecording);
    let (mut run, system) = picking_editor(Change::Settings);
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    system.grant(record, Some("Super+R"));
    run.settle();
    click(&mut run, RECORD_DESKTOPS_SETTINGS);
    assert_eq!(state(&run), Editing::Resting);
    assert_eq!(system.changes(), [Change::Settings]);
    assert_eq!(run.focused(), Some(RECORD_DESKTOPS_SETTINGS));
    tap(&mut run, Key::Enter);
    run.settle();
    assert_eq!(state(&run), Editing::Resting);
    assert_eq!(system.changes(), [Change::Settings; 2]);
    assert_eq!(system.sets_sent(), 1);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global"])]
    );

    // A key the desktop held, lost to a dialog dismissed since: it
    // stays, and the note says how to ask again.
    let (mut run, system) = picking_editor(Change::Settings);
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    system.grant(record, Some("Super+R"));
    run.settle();
    system.lose(record, Refusal::Denied);
    run.frame(vec![]);
    run.settle();
    assert!(run.says(DESKTOP_DENIED), "{:?}", run.texts());
    click(&mut run, RECORD_DESKTOPS_ASK);
    run.settle();
    assert_eq!(system.changes(), [Change::AskAgain]);
    assert_eq!(system.sets_sent(), 2);
    assert!(run.says(DESKTOP_PENDING), "{:?}", run.texts());

    // A desktop with no settings to open: its dialog again.
    const HELD_ASK: &str = "Toggle recording: Super+R, works while another app has the focus. Press Enter to have the desktop ask for the key again, Delete or Backspace to remove";
    let (mut run, system) = picking_editor(Change::AskAgain);
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    system.grant(record, Some("Super+R"));
    run.settle();
    click(&mut run, HELD_ASK);
    run.settle();
    assert_eq!(system.changes(), [Change::AskAgain]);
    assert!(run.says(DESKTOP_PENDING), "{:?}", run.texts());
    assert_eq!(state(&run), Editing::Resting);
}

/// Settings that ask for the desktop's key, on a system where the app
/// names the key or none is held: the entry stays, its chip says what
/// to do, a click waits for the key to use and × removes it.
#[test]
fn the_desktops_key_asks_for_a_key_where_no_desktop_picks() {
    const CHIP: &str = "Toggle recording: Desktop's choice, works while another app has the focus. Press Enter to change, Delete or Backspace to remove";
    const NEEDS: &str =
        "On this system a global key is chosen here: click the key, then press the one to use.";
    let (mut run, system) = global_editor();
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    assert!(run.says(NEEDS), "{:?}", run.texts());
    assert!(run.has(CHIP), "{:?}", run.labels());
    assert_eq!(system.asked(), 0);
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global"])]
    );
    click(&mut run, CHIP);
    assert!(matches!(
        state(&run),
        Editing::Capturing { global: true, .. }
    ));
    tap(&mut run, Key::F13);
    run.settle();
    assert_eq!(
        saved(&run),
        [("toggle_recording", vec!["Ctrl+R", "Global+F13"])]
    );
    assert_eq!(system.held(), [f(Key::F13)]);
    assert!(!run.says(NEEDS));

    // No global keys at all.
    let mut run = editor_run(test_app());
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    assert!(
        run.says("This system gives apps no global keys, so this one does nothing here."),
        "{:?}",
        run.texts()
    );
    click(&mut run, "Toggle recording: remove Desktop's choice");
    // Its default key alone is no entry at all.
    assert_eq!(saved(&run), [] as [(&str, Vec<&str>); 0]);
    assert!(run.app.toasts.is_empty());
}

/// A key taken back from a desktop that picks its keys may stay on the
/// desktop's own list: the removal says so, and so does the reset.
#[test]
fn a_removed_key_is_said_to_stay_with_the_desktop() {
    let record = desktops(Shortcut::ToggleRecording);
    let (mut run, system) = picking_editor(Change::Settings);
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    run.settle();
    system.grant(record, Some("Super+R"));
    run.settle();
    click(&mut run, "Toggle recording: remove Super+R");
    run.settle();
    assert_eq!(saved(&run), [] as [(&str, Vec<&str>); 0]);
    assert_eq!(system.held(), []);
    assert_eq!(run.app.toasts.messages(), [LEFT]);

    // The reset says it in its own message, once.
    let (mut run, system) = picking_editor(Change::Settings);
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global"]);
    save(&mut run, "add_marker", &["Global+F13"]);
    run.settle();
    click(&mut run, RESET);
    click(&mut run, "Reset every shortcut");
    run.settle();
    assert_eq!(saved(&run), [] as [(&str, Vec<&str>); 0]);
    assert_eq!(system.waiting().len(), 0);
    assert_eq!(
        run.app.toasts.messages(),
        [
            "Shortcuts are back to their defaults. The desktop may still list the global keys in its own settings: remove them there as well."
        ]
    );

    // Where the system holds a key only while asked, nothing stays.
    let (mut run, _system) = global_editor();
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    run.settle();
    click(&mut run, RESET);
    click(&mut run, "Reset every shortcut");
    run.settle();
    assert_eq!(
        run.app.toasts.messages(),
        ["Shortcuts are back to their defaults"]
    );
}

/// The desktop is asked once for a run of edits, each when its key is
/// in, and never while a chip waits.
#[test]
fn the_desktop_is_asked_when_a_capture_completes() {
    let (mut run, system) = global_editor();
    system.ask_the_desktop();
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    run.settle();
    assert_eq!(system.sets_sent(), 1);
    system.grant(f(Key::F13), None);
    run.settle();

    // The chip clicked and the wait given up: nothing is asked.
    click(&mut run, RECORD_F13_GLOBAL);
    assert!(matches!(state(&run), Editing::Capturing { .. }));
    assert_eq!(system.held(), [f(Key::F13)], "given back for the wait");
    tap(&mut run, Key::Escape);
    run.settle();
    assert_eq!(system.sets_sent(), 1);
    assert_eq!(system.asked(), 1);

    // A second global key: asked for once its key is pressed.
    click(&mut run, RECORD_ADD);
    click(&mut run, "Add a global key…");
    run.settle();
    assert_eq!(system.asked(), 1);
    tap(&mut run, Key::F14);
    run.settle();
    assert_eq!(system.asked(), 2);
    assert_eq!(system.sets_sent(), 2);
}

/// The help's tables mark a global key and say what the mark means.
#[test]
fn the_help_marks_a_global_key() {
    const LEGEND: &str = "\u{1F310} marks a key that works while another app has the focus.";
    let mut run = help_run(test_app());
    run.settle();
    assert!(!run.says(LEGEND));
    save(&mut run, "toggle_recording", &["Ctrl+R", "Global+F13"]);
    run.settle();
    let keys = format!("Ctrl+R / {MARK} F13");
    assert!(run.says(&keys), "{:?}", run.texts());
    assert!(run.says(LEGEND), "{:?}", run.texts());
}
