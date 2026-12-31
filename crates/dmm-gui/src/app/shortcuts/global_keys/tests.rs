use super::fake::{Handle, words};
use super::*;
use crate::app::ConnectionState;
use crate::app::test_support::{connected_app, headless_frame, key_tap, test_app};
use crate::app::test_support::{keymap_of, saved_keys};
use eframe::egui::{Key, Modifiers};

/// An action named by its id, where the test is not about the name.
fn by_id(shortcut: Shortcut) -> String {
    shortcut.id().to_owned()
}

fn bare(key: Key) -> Chord {
    Chord::new(Modifiers::NONE, key)
}

const RECORD_F13: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", "Global+F13"])];

#[test]
fn the_keymaps_global_keys_are_registered_and_given_back() {
    let system = Handle::default();
    let mut keys = GlobalKeys::with(system.backend());
    assert!(keys.supported());
    keys.reconcile(&keymap_of(&[]), false, &by_id);
    assert_eq!(system.held(), []);

    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    assert_eq!(system.held(), [bare(Key::F13)]);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
    assert!(keys.holds(bare(Key::F13)));
    // The window's own key is nothing of the system's.
    let ctrl_r = Chord::new(Modifiers::COMMAND, Key::R);
    assert_eq!(keys.state(ctrl_r), None);
    assert!(!keys.holds(ctrl_r));

    // Another key beside it, then the first one removed.
    let two = keymap_of(&[
        ("toggle_recording", &["Global+F13"]),
        ("add_marker", &["Global+Ctrl+Alt+M"]),
    ]);
    keys.reconcile(&two, false, &by_id);
    let ctrl_alt_m = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::M);
    assert_eq!(system.held(), [bare(Key::F13), ctrl_alt_m]);
    keys.reconcile(
        &keymap_of(&[("add_marker", &["Global+Ctrl+Alt+M"])]),
        false,
        &by_id,
    );
    assert_eq!(system.held(), [ctrl_alt_m]);
    assert_eq!(keys.state(bare(Key::F13)), None);

    // A reset leaves none.
    keys.reconcile(&keymap_of(&[]), false, &by_id);
    assert_eq!(system.held(), []);
    assert_eq!(system.asked(), 2, "a key held is not asked for again");
}

/// A key is asked for under its action, so one moved to another action
/// is given back and asked for again.
#[test]
fn a_key_moved_to_another_action_is_asked_for_under_it() {
    let system = Handle::default();
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    keys.reconcile(
        &keymap_of(&[("add_marker", &["Global+F13"])]),
        false,
        &by_id,
    );
    assert_eq!(system.asked(), 2);
    assert_eq!(system.held(), [bare(Key::F13)]);
    assert!(system.press(bare(Key::F13)));
    assert_eq!(keys.pressed(), [Shortcut::AddMarker]);
    assert_eq!(keys.pressed(), []);
}

/// After a layout switch a system that holds a key by what the layout
/// has at its place is asked for every key again, a refused one too;
/// a desktop that would show its dialog again is not.
#[test]
fn a_layout_switch_asks_for_the_keys_again() {
    let system = Handle::default();
    system.refuse(bare(Key::F14), Refusal::NoSuchKey);
    let mut keys = GlobalKeys::with(system.backend());
    let both = keymap_of(&[("toggle_recording", &["Global+F13", "Global+F14"])]);
    keys.reconcile(&both, false, &by_id);
    assert_eq!(system.asked(), 2);
    keys.layout_changed();
    assert_eq!(system.held(), [], "given back");
    keys.reconcile(&both, false, &by_id);
    assert_eq!(system.asked(), 4);
    assert_eq!(system.held(), [bare(Key::F13)]);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
    keys.reconcile(&both, false, &by_id);
    assert_eq!(system.asked(), 4);

    let desktop = Handle::default();
    desktop.ask_the_desktop();
    let mut keys = GlobalKeys::with(desktop.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    let asked = desktop.asked();
    keys.layout_changed();
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    assert_eq!(desktop.asked(), asked);
}

/// The system is told where a key was pressed when it was given, and
/// asked again when the same key is given by a press elsewhere.
#[test]
fn a_key_is_asked_for_at_the_place_it_was_pressed() {
    let system = Handle::default();
    let mut keys = GlobalKeys::with(system.backend());
    let at = |text: &'static str| keymap_of(&[("toggle_recording", &[text])]);
    let a = bare(Key::A);
    for _ in 0..2 {
        keys.reconcile(&at("Global+A@Q"), false, &by_id);
    }
    assert_eq!(system.asked(), 1);
    assert_eq!(system.last_position(), Some(Key::Q));
    keys.reconcile(&at("Global+A@W"), false, &by_id);
    assert_eq!(system.asked(), 2);
    assert_eq!(system.last_position(), Some(Key::W));
    assert_eq!(system.held(), [a], "the first asking is given back");
    keys.reconcile(&at("Global+A"), false, &by_id);
    assert_eq!(system.asked(), 3);
    assert_eq!(system.last_position(), None);
    assert_eq!(system.held(), [a]);
    assert_eq!(keys.state(a), Some(KeyState::Held));
}

#[test]
fn a_refused_key_says_why_and_is_not_asked_for_every_frame() {
    let system = Handle::default();
    system.refuse(bare(Key::F13), Refusal::Taken);
    let mut keys = GlobalKeys::with(system.backend());
    for _ in 0..3 {
        keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    }
    assert_eq!(
        keys.state(bare(Key::F13)),
        Some(KeyState::Refused(Refusal::Taken))
    );
    assert!(!keys.holds(bare(Key::F13)));
    assert_eq!(system.asked(), 1);
}

#[test]
fn a_key_the_system_takes_back_is_refused_from_then_on() {
    let system = Handle::default();
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    system.lose(bare(Key::F13), Refusal::Failed);
    assert_eq!(keys.pressed(), []);
    assert_eq!(
        keys.state(bare(Key::F13)),
        Some(KeyState::Refused(Refusal::Failed))
    );
    assert!(!keys.holds(bare(Key::F13)));
}

/// While the editor waits for a key the system holds none, and says
/// what it said of each; then they are asked for again, a refused one
/// too.
#[test]
fn the_keys_are_given_back_while_suspended() {
    let system = Handle::default();
    let f14 = bare(Key::F14);
    system.refuse(f14, Refusal::Taken);
    let mut keys = GlobalKeys::with(system.backend());
    let both = keymap_of(&[("toggle_recording", &["Global+F13", "Global+F14"])]);
    keys.reconcile(&both, false, &by_id);
    assert_eq!(system.asked(), 2);

    assert!(system.press(bare(Key::F13)));
    keys.reconcile(&both, true, &by_id);
    assert_eq!(system.held(), []);
    assert!(!keys.holds(bare(Key::F13)));
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
    assert_eq!(keys.pressed(), [], "a press from before the suspension");

    keys.reconcile(&both, false, &by_id);
    assert_eq!(system.held(), [bare(Key::F13)]);
    assert!(keys.holds(bare(Key::F13)));
    assert_eq!(system.asked(), 4);
}

#[test]
fn without_a_backend_every_global_key_is_unsupported() {
    let mut keys = GlobalKeys::default();
    assert!(!keys.supported());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Unsupported));
    assert!(!keys.holds(bare(Key::F13)));
    assert_eq!(keys.pressed(), []);
}

fn app_with(system: &Handle, keys: &[(&str, &[&str])]) -> App {
    let mut app = connected_app(&[], "V");
    app.global_keys = GlobalKeys::with(system.backend());
    app.settings.keybindings.extend(saved_keys(keys));
    app
}

/// One frame as `App::logic` and `App::ui` read the keys.
fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
    headless_frame(ctx, None, None, events, |ui| {
        let ctx = ui.ctx().clone();
        app.handle_global_keys(&ctx);
        app.handle_shortcut_editor_keys(&ctx);
        app.handle_keyboard_shortcuts(&ctx);
    });
}

/// The system's press runs the action, as its key in the window does,
/// and the key pressed in the window as well acts once.
#[test]
fn a_global_press_runs_the_action_once() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    let mut app = app_with(&system, RECORD_F13);
    assert_eq!(app.connection.state, ConnectionState::Connected);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(system.held(), [bare(Key::F13)]);
    assert!(!app.capture.recording.is_active());

    assert!(system.press(bare(Key::F13)));
    frame(&ctx, &mut app, vec![]);
    assert!(app.capture.recording.is_active(), "the press was lost");

    // As a system that sends the key to the focused window too.
    assert!(system.press(bare(Key::F13)));
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(!app.capture.recording.is_active(), "one press acted twice");

    // The key in the window alone is not ours to read while the system
    // holds it.
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(!app.capture.recording.is_active());
    // The action's other key works as ever.
    frame(
        &ctx,
        &mut app,
        crate::app::test_support::key_tap_with(Key::R, Modifiers::COMMAND),
    );
    assert!(app.capture.recording.is_active());
}

/// A global key the system does not hold is a key of the window's.
#[test]
fn a_refused_or_unsupported_key_works_in_the_window() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    system.refuse(bare(Key::F13), Refusal::Taken);
    let mut app = app_with(&system, RECORD_F13);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(app.capture.recording.is_active());

    let mut app = app_with(&system, RECORD_F13);
    app.global_keys = GlobalKeys::default();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(app.capture.recording.is_active());
}

/// A global key's press that reaches the window as well is the
/// system's to report, and not the press of a key of the window's that
/// asks for fewer modifiers.
#[test]
fn a_held_keys_press_in_the_window_is_no_lesser_bindings() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    let mut app = app_with(&system, &[("add_marker", &["Global+Ctrl+Shift+R"])]);
    frame(&ctx, &mut app, vec![]);
    let held = Modifiers::COMMAND | Modifiers::SHIFT;
    assert_eq!(system.held(), [Chord::new(held, Key::R)]);
    let tap = crate::app::test_support::key_tap_with;
    frame(&ctx, &mut app, tap(Key::R, held));
    assert!(!app.capture.recording.is_active(), "Ctrl+R took the press");
    frame(&ctx, &mut app, tap(Key::R, Modifiers::COMMAND));
    assert!(app.capture.recording.is_active());
}

/// A global key exports what its action names, from another app's
/// window. With no marker there is nothing to save and no dialog opens.
#[test]
fn a_global_key_exports_the_marked_readings() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    let mut app = app_with(&system, &[("export_marked_csv", &["Global+F13"])]);
    let reading = app.last_measurement.clone().expect("a reading");
    app.capture.recording.push(&reading, 0);
    frame(&ctx, &mut app, vec![]);
    app.toasts.clear();
    assert!(system.press(bare(Key::F13)));
    frame(&ctx, &mut app, vec![]);
    assert_eq!(
        app.toasts.messages(),
        ["No marked readings to export; mark a reading first"]
    );
}

/// One frame of the whole window, as `App::logic` and `App::ui` order
/// it: the global keys, the window's keys, then the panels.
fn window_frame(ctx: &egui::Context, app: &mut App) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
    headless_frame(ctx, Some(screen), None, vec![], |ui| {
        let ctx = ui.ctx().clone();
        app.handle_global_keys(&ctx);
        app.handle_keyboard_shortcuts(&ctx);
        app.show_window(ui, &ctx);
    });
}

/// A global key of a graph action reaches the graph drawn in the frame
/// its press arrives in. As with the window's keys, a graph that is not
/// drawn has none: the press does not wait for it.
#[test]
fn a_global_press_reaches_the_graph_on_screen() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    let mut app = app_with(&system, &[("graph_mean", &["M", "Global+F13"])]);
    window_frame(&ctx, &mut app);
    assert!(system.press(bare(Key::F13)));
    window_frame(&ctx, &mut app);
    assert!(app.graph.show_mean, "the press never reached the graph");

    app.settings.set_shown(crate::settings::Panel::Graph, false);
    assert!(system.press(bare(Key::F13)));
    window_frame(&ctx, &mut app);
    app.settings.set_shown(crate::settings::Panel::Graph, true);
    window_frame(&ctx, &mut app);
    assert!(app.graph.show_mean, "the press waited for the graph");

    // The window covered: eframe calls `App::logic` alone.
    assert!(system.press(bare(Key::F13)));
    app.handle_global_keys(&ctx);
    window_frame(&ctx, &mut app);
    assert!(app.graph.show_mean, "the press waited for the window");
}

/// A global press is refused where the key would be: a meter button
/// with no meter says so, and nothing reaches past a modal.
#[test]
fn a_global_press_meets_the_refusals_a_key_meets() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    let mut app = test_app();
    app.global_keys = GlobalKeys::with(system.backend());
    app.settings
        .keybindings
        .insert("meter:hold".to_owned(), vec!["Global+F13".to_owned()]);
    frame(&ctx, &mut app, vec![]);
    assert!(system.press(bare(Key::F13)));
    frame(&ctx, &mut app, vec![]);
    assert_eq!(
        app.toasts.messages(),
        ["Connect to the meter to press HOLD"]
    );

    // Behind the help, a meter button's key does nothing.
    let mut app = app_with(&system, &[("meter:hold", &["Global+F14"])]);
    app.shortcut_help.open = true;
    frame(&ctx, &mut app, vec![]);
    assert!(system.press(bare(Key::F14)));
    frame(&ctx, &mut app, vec![]);
    assert!(app.toasts.is_empty());
}

// --- A desktop that asks the user, and answers later ---

const RECORD_AND_MARK: &[(&str, &[&str])] = &[
    ("toggle_recording", &["Ctrl+R", "Global+F13"]),
    ("add_marker", &["Global+Ctrl+Alt+M"]),
];

/// The keys of a round are one set, each under its action's id and the
/// editor's name for it; each waits for the desktop's answer.
#[test]
fn a_desktops_keys_wait_for_its_answer() {
    let system = Handle::default();
    system.ask_the_desktop();
    let mut keys = GlobalKeys::with(system.backend());
    let describe = |shortcut: Shortcut| format!("Do {}", shortcut.id());
    for _ in 0..3 {
        keys.reconcile(&keymap_of(RECORD_AND_MARK), false, &describe);
    }
    let ctrl_alt_m = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::M);
    assert_eq!(
        system.waiting(),
        [
            (
                bare(Key::F13),
                "toggle_recording: Do toggle_recording".to_owned()
            ),
            (ctrl_alt_m, "add_marker: Do add_marker".to_owned()),
        ]
    );
    assert_eq!(system.asked(), 2);
    assert_eq!(system.sets_sent(), 1);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Pending));
    assert!(!keys.holds(bare(Key::F13)));

    // Granted as asked, and granted as a key of the desktop's choosing.
    system.grant(bare(Key::F13), None);
    system.grant(ctrl_alt_m, Some("Super+M"));
    assert_eq!(keys.pressed(), []);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
    assert_eq!(keys.granted_as(bare(Key::F13)), None);
    assert_eq!(keys.state(ctrl_alt_m), Some(KeyState::Held));
    assert_eq!(keys.granted_as(ctrl_alt_m), Some(&words("Super+M")));
    assert!(keys.holds(ctrl_alt_m));
    assert!(system.press(ctrl_alt_m));
    assert_eq!(keys.pressed(), [Shortcut::AddMarker]);

    // The user gives it another key in the desktop's settings, then
    // the one that was asked for.
    system.grant(ctrl_alt_m, Some("Super+N"));
    keys.pressed();
    assert_eq!(keys.granted_as(ctrl_alt_m), Some(&words("Super+N")));
    system.grant(ctrl_alt_m, None);
    keys.pressed();
    assert_eq!(keys.granted_as(ctrl_alt_m), None);
    assert_eq!(keys.state(ctrl_alt_m), Some(KeyState::Held));
}

#[test]
fn a_key_the_desktop_denies_is_refused_and_given_back_when_removed() {
    let system = Handle::default();
    system.ask_the_desktop();
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    system.deny(bare(Key::F13));
    assert_eq!(keys.pressed(), []);
    assert_eq!(
        keys.state(bare(Key::F13)),
        Some(KeyState::Refused(Refusal::Denied))
    );
    assert!(!keys.holds(bare(Key::F13)));
    // Not asked for again, frame after frame.
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    assert_eq!(system.asked(), 1);
}

/// The desktop's keys are not given back while the editor waits for a
/// key, which would be its dialog again: their presses are dropped,
/// and a key added meanwhile is asked for when the wait is over.
#[test]
fn a_desktops_keys_stay_while_suspended_and_their_presses_are_dropped() {
    let system = Handle::default();
    system.ask_the_desktop();
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    system.grant(bare(Key::F13), None);
    keys.pressed();

    keys.reconcile(&keymap_of(RECORD_F13), true, &by_id);
    assert_eq!(system.held(), [bare(Key::F13)]);
    assert!(system.press(bare(Key::F13)));
    assert_eq!(keys.pressed(), [], "a press while the editor waits");

    let two = keymap_of(&[("toggle_recording", &["Global+F13", "Global+F14"])]);
    keys.reconcile(&two, true, &by_id);
    assert_eq!(system.asked(), 1, "asked while the editor waits");
    keys.reconcile(&two, false, &by_id);
    assert_eq!(system.asked(), 2);
    assert_eq!(system.sets_sent(), 2);
    assert_eq!(keys.state(bare(Key::F14)), Some(KeyState::Pending));
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
    assert!(system.press(bare(Key::F13)));
    assert_eq!(keys.pressed(), [Shortcut::ToggleRecording]);
}

/// A session that turns out to have no global keys is one without a
/// backend from then on.
#[test]
fn a_backend_that_finds_nothing_to_ask_is_dropped() {
    let system = Handle::default();
    system.ask_the_desktop();
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    assert!(keys.supported());
    system.vanish();
    assert_eq!(keys.pressed(), []);
    assert!(!keys.supported());
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Unsupported));
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Unsupported));
}

/// A global key the desktop granted comes from the desktop alone,
/// under whichever key: the one saved for it does not act in the
/// window as well. Waiting or denied, it is a key of the window's.
#[test]
fn a_granted_key_never_acts_in_the_window_and_a_denied_one_does() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    system.ask_the_desktop();
    let mut app = app_with(&system, RECORD_F13);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(system.waiting().len(), 1);
    // Waiting for the answer, the key works in the window.
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(app.capture.recording.is_active());

    // Granted as another key: F13 in the window does nothing, the
    // desktop's press does.
    system.grant(bare(Key::F13), Some("Super+R"));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(app.capture.recording.is_active(), "the saved key acted");
    assert!(system.press(bare(Key::F13)));
    frame(&ctx, &mut app, vec![]);
    assert!(!app.capture.recording.is_active(), "the press was lost");

    // Granted as asked: the same.
    system.grant(bare(Key::F13), None);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(!app.capture.recording.is_active(), "the saved key acted");

    // Denied: a key of the window's.
    let system = Handle::default();
    system.ask_the_desktop();
    let mut app = app_with(&system, RECORD_F13);
    frame(&ctx, &mut app, vec![]);
    system.deny(bare(Key::F13));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, key_tap(Key::F13));
    assert!(app.capture.recording.is_active());
}

// --- A desktop that picks the key itself ---

const RECORD_DESKTOPS: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", "Global"])];

fn desktops(shortcut: Shortcut) -> Chord {
    crate::app::shortcuts::BoundKey::desktops(shortcut).chord
}

/// A key of the desktop's choosing is asked for like any other, waits
/// for the answer and is held under the desktop's words for it; each
/// action's is a key of its own.
#[test]
fn a_key_of_the_desktops_choosing_is_asked_for_and_held() {
    let system = Handle::default();
    system.pick_the_keys(Change::Settings);
    let mut keys = GlobalKeys::with(system.backend());
    assert!(keys.desktop_picks());
    let both = keymap_of(&[
        ("toggle_recording", &["Ctrl+R", "Global"]),
        ("add_marker", &["Global"]),
    ]);
    keys.reconcile(&both, false, &by_id);
    let record = desktops(Shortcut::ToggleRecording);
    let mark = desktops(Shortcut::AddMarker);
    assert_eq!(system.waiting().len(), 2);
    assert_eq!(system.sets_sent(), 1);
    assert_eq!(keys.state(record), Some(KeyState::Pending));

    system.grant(record, Some("Super+R"));
    system.grant(mark, Some("Super+M"));
    assert_eq!(keys.pressed(), []);
    assert_eq!(keys.granted_as(record), Some(&words("Super+R")));
    assert_eq!(keys.granted_as(mark), Some(&words("Super+M")));
    assert!(system.press(mark));
    assert_eq!(keys.pressed(), [Shortcut::AddMarker]);
}

/// The help and the hovers name the key the desktop picked in the
/// desktop's words, as the editor does, from the frame its answer comes
/// in; until then the key is the desktop's to choose.
#[test]
fn the_help_names_the_key_the_desktop_picked() {
    let ctx = crate::app::styled_context();
    let l10n = crate::l10n::english();
    let system = Handle::default();
    system.pick_the_keys(Change::Settings);
    let mut app = app_with(
        &system,
        &[
            ("toggle_recording", &["Ctrl+R", "Global"]),
            ("add_marker", &["Global"]),
        ],
    );
    frame(&ctx, &mut app, vec![]);
    let shown = |app: &App| {
        let help = app
            .keymap
            .help_keys_of(Shortcut::ToggleRecording, &ctx, &l10n);
        (help, app.keymap.keys(Shortcut::AddMarker, &ctx, &l10n))
    };
    let choice = marked("Desktop's choice");
    assert_eq!(
        shown(&app),
        (format!("Ctrl+R / {choice}"), "Desktop's choice".to_owned())
    );

    system.grant(desktops(Shortcut::ToggleRecording), Some("Super+R"));
    system.grant(desktops(Shortcut::AddMarker), Some("Super+M"));
    app.handle_global_keys(&ctx);
    let picked = marked("Super+R");
    assert_eq!(
        shown(&app),
        (format!("Ctrl+R / {picked}"), "Super+M".to_owned())
    );

    // Where the key was read in those words, in the window's language
    // as any other key, on the editor's chip too.
    let key = Chord::parse("Super+Shift+E").expect("a chord");
    system.grant_picked(desktops(Shortcut::AddMarker), Some(Picked::Key(key)));
    app.handle_global_keys(&ctx);
    assert_eq!(shown(&app).1, "Super+Shift+E");
    let french = dmm_shared::l10n::Localizer::new(
        dmm_shared::l10n::resolve_from_env(None, "fr"),
        &crate::l10n::resources(),
        &dmm_shared::l10n::Options::default(),
    );
    let key = app.keymap.keys(Shortcut::AddMarker, &ctx, &french);
    assert_eq!(key, "Super+Maj+E");
}

/// A click on a key the desktop holds opens the desktop's settings
/// where it has such; on one it does not hold, or on an older desktop,
/// the desktop is asked again and every key waits once more.
#[test]
fn the_desktops_key_is_changed_by_the_desktop() {
    let record = desktops(Shortcut::ToggleRecording);
    let system = Handle::default();
    system.pick_the_keys(Change::Settings);
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    // Not held yet: its dialog again.
    assert_eq!(keys.change_of(record), Some(Change::AskAgain));
    system.grant(record, Some("Super+R"));
    keys.pressed();
    assert_eq!(keys.change_of(record), Some(Change::Settings));
    keys.change(record);
    assert_eq!(system.changes(), [Change::Settings]);
    assert_eq!(keys.state(record), Some(KeyState::Held));
    assert_eq!(system.sets_sent(), 1);

    // Left out of the desktop's dialog: asked again.
    let system = Handle::default();
    system.pick_the_keys(Change::Settings);
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    system.deny(record);
    keys.pressed();
    assert_eq!(keys.change_of(record), Some(Change::AskAgain));
    keys.change(record);
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    assert_eq!(system.changes(), [Change::AskAgain]);
    assert_eq!(keys.state(record), Some(KeyState::Pending));
    assert_eq!(system.sets_sent(), 2);
    system.grant(record, Some("F13"));
    keys.pressed();
    assert_eq!(keys.granted_as(record), Some(&words("F13")));

    // A desktop without settings to open: asked again, held or not.
    let system = Handle::default();
    system.pick_the_keys(Change::AskAgain);
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    system.grant(record, Some("Super+R"));
    keys.pressed();
    assert_eq!(keys.change_of(record), Some(Change::AskAgain));
    keys.change(record);
    assert_eq!(keys.state(record), Some(KeyState::Pending));
    assert!(!keys.holds(record));
}

/// Where the app names the key to hold, or nothing holds one, a key of
/// the desktop's choosing is no key: never asked for, and nothing a
/// click could have a desktop change.
#[test]
fn a_key_of_the_desktops_choosing_is_none_where_no_desktop_picks() {
    let record = desktops(Shortcut::ToggleRecording);
    let system = Handle::default();
    let mut keys = GlobalKeys::with(system.backend());
    assert!(!keys.desktop_picks());
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), true, &by_id);
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    assert_eq!(system.asked(), 0);
    assert_eq!(
        keys.state(record),
        Some(KeyState::Refused(Refusal::NoSuchKey))
    );
    assert_eq!(keys.change_of(record), None);
    keys.change(record);
    assert_eq!(system.changes(), []);

    let mut keys = GlobalKeys::default();
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    assert_eq!(keys.state(record), Some(KeyState::Unsupported));
}

/// A key given back to a desktop that picks its keys is said to be
/// left with it, once; one given back to a system that holds a key
/// only while asked is not.
#[test]
fn a_key_given_back_may_stay_on_the_desktops_list() {
    let system = Handle::default();
    system.pick_the_keys(Change::Settings);
    let mut keys = GlobalKeys::with(system.backend());
    // A key the app named counts too: the desktop was asked for it.
    let both = keymap_of(&[("toggle_recording", &["Global", "Global+F13"])]);
    keys.reconcile(&both, false, &by_id);
    assert!(!keys.take_left_with_desktop());
    keys.reconcile(&keymap_of(RECORD_DESKTOPS), false, &by_id);
    assert!(keys.take_left_with_desktop());
    assert!(!keys.take_left_with_desktop());
    keys.reconcile(&keymap_of(&[]), false, &by_id);
    assert!(keys.take_left_with_desktop());

    let system = Handle::default();
    let mut keys = GlobalKeys::with(system.backend());
    keys.reconcile(&keymap_of(RECORD_F13), false, &by_id);
    keys.reconcile(&keymap_of(&[]), false, &by_id);
    assert!(!keys.take_left_with_desktop());
}

/// Nothing pressed in the window is the desktop's key, held or not,
/// and the action's other key works as ever.
#[test]
fn the_desktops_key_is_no_key_of_the_windows() {
    let ctx = crate::app::styled_context();
    let system = Handle::default();
    system.pick_the_keys(Change::Settings);
    let mut app = app_with(&system, RECORD_DESKTOPS);
    frame(&ctx, &mut app, vec![]);
    let record = desktops(Shortcut::ToggleRecording);
    system.grant(record, Some("Super+N"));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, key_tap(Key::N));
    assert!(!app.capture.recording.is_active());
    assert!(system.press(record));
    frame(&ctx, &mut app, vec![]);
    assert!(app.capture.recording.is_active(), "the press was lost");
    frame(
        &ctx,
        &mut app,
        crate::app::test_support::key_tap_with(Key::R, Modifiers::COMMAND),
    );
    assert!(!app.capture.recording.is_active());
}

/// The mark is drawn from the bundled fonts, not as a box.
#[test]
fn the_mark_has_a_font() {
    for style in [egui::TextStyle::Monospace, egui::TextStyle::Body] {
        crate::app::test_support::assert_glyphs_drawn(style, &[MARK]);
    }
}
