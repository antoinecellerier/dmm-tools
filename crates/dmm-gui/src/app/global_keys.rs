//! Global keys: the keys of the [`Keymap`] the system is asked to send to
//! the app while another has the focus.
//!
//! [`GlobalKeys`] keeps what the system holds in step with the keymap and
//! turns the system's presses back into shortcuts, which
//! [`App::handle_global_keys`] runs down the path a key pressed in the
//! window takes. How a system is asked is a [`Backend`]; where there is
//! none, or it refuses a key, that key stays a key of the window's own.

#[cfg(target_os = "linux")]
mod x11;

use eframe::egui;

use super::App;
use super::shortcuts::{Chord, Keymap, Shortcut};

/// Drawn before a global key's name, in the editor and in the help. A
/// glyph of the bundled emoji font (`the_mark_has_a_font`).
pub(super) const MARK: &str = "\u{1F310}";

/// `key`, a key's name as the window writes it, marked as a global key.
pub(super) fn marked(key: &str) -> String {
    format!("{MARK} {key}")
}

/// What a backend and [`GlobalKeys`] call one key between them.
pub(super) type KeyId = u32;

/// Why the system does not hold a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "made by a backend, which this system has none of yet"
    )
)]
pub(super) enum Refusal {
    /// Another app holds it.
    Taken,
    /// The keyboard, as the system maps it, has no such key.
    NoSuchKey,
    /// The system stopped answering.
    Failed,
}

/// What became of a global key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum KeyState {
    /// The system sends it to the app wherever the focus is, and to no
    /// other app.
    Held,
    Refused(Refusal),
    /// This system gives an app no global keys, or none in a way the app
    /// knows.
    Unsupported,
}

/// What a backend has to tell since it was last asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "made by a backend, which this system has none of yet"
    )
)]
pub(super) enum Event {
    /// The key was pressed: once for a press, however long it is held.
    Pressed(KeyId),
    /// A key that was held is not any more.
    Lost(KeyId, Refusal),
}

/// One way of asking a system for global keys.
///
/// A backend that listens on a thread of its own wakes the window when a
/// press arrives, since the window may be drawing nothing while another app
/// has the focus, and keeps what it has to tell in a bounded queue.
///
/// Shaped by the X11 backend, the only one so far, which holds one key at a
/// time and knows at once. The desktop portal's will not fit as it stands:
/// there the desktop asks the user about the whole set in a dialog of its
/// own, answers later, and may grant another key than the one asked for,
/// named in its own words. For it, `register` gains an answer that says
/// "wait", and [`Event`] the late answer with the key as granted, which
/// [`KeyState`] then has to show.
pub(super) trait Backend {
    /// Ask the system to hold `chord`, a key's chord in its one form
    /// ([`Chord::normalised`]), and to report its presses as `id`.
    fn register(&mut self, id: KeyId, chord: Chord) -> Result<(), Refusal>;
    /// Give `id`'s key back.
    fn unregister(&mut self, id: KeyId);
    /// What happened since the last call, oldest first.
    fn poll(&mut self) -> Vec<Event>;
}

/// One global key of the keymap.
struct Wanted {
    id: KeyId,
    shortcut: Shortcut,
    chord: Chord,
    /// `None` until the system has been asked.
    state: Option<KeyState>,
    /// Whether the backend holds it right now: `state` stays what it was
    /// while the keys are given back for the editor.
    live: bool,
}

/// The global keys of the keymap in force, and what the system made of
/// each.
#[derive(Default)]
pub(super) struct GlobalKeys {
    backend: Option<Box<dyn Backend>>,
    keys: Vec<Wanted>,
    next_id: KeyId,
    /// Whether the keys are given back for now.
    suspended: bool,
    /// Whether the session's backend is still to be looked for
    /// ([`GlobalKeys::start`]).
    unstarted: bool,
}

impl GlobalKeys {
    /// The keys as `backend` holds them.
    #[cfg_attr(
        not(any(test, target_os = "linux")),
        expect(
            dead_code,
            reason = "made by a backend, which this system has none of yet"
        )
    )]
    pub(super) fn with(backend: Box<dyn Backend>) -> Self {
        Self {
            backend: Some(backend),
            ..Self::default()
        }
    }

    /// The keys of a window on screen, which looks for its session's
    /// backend at its first frame. Every other [`GlobalKeys`] has the
    /// backend it was made with, or none: a test never reaches the desktop
    /// it runs on.
    pub(super) fn for_window() -> Self {
        Self {
            unstarted: true,
            ..Self::default()
        }
    }

    /// Look for the backend of the session the window is in, once. From a
    /// frame and not from `App::new`: eframe's fallback from one renderer
    /// to the other builds the app twice, and two of them would refuse
    /// each other's keys.
    ///
    /// Only an X11 session has one so far. Under Wayland the X server that
    /// may be there too is not asked: it sees the keys of X11 windows
    /// alone.
    pub(super) fn start(&mut self, ctx: &egui::Context, on_wayland: bool) {
        if !std::mem::take(&mut self.unstarted) {
            return;
        }
        #[cfg(target_os = "linux")]
        if !on_wayland {
            match x11::X11Keys::connect(ctx.clone()) {
                Ok(backend) => *self = Self::with(Box::new(backend)),
                Err(error) => log::info!("global keys: no X server to ask: {error}"),
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (ctx, on_wayland);
    }

    /// Whether this session can hold a global key at all: where it cannot,
    /// none is offered.
    pub(super) fn supported(&self) -> bool {
        self.backend.is_some()
    }

    /// Bring what the system holds in line with `keymap`'s global keys.
    /// While `suspended` it holds none of them: the editor is waiting for a
    /// key, which may be one of these.
    ///
    /// A key the system refused is asked for again only when the keys come
    /// back from a suspension, not on every call.
    pub(super) fn reconcile(&mut self, keymap: &Keymap, suspended: bool) {
        let Self {
            backend,
            keys,
            next_id,
            suspended: was_suspended,
            unstarted: _,
        } = self;
        let wanted: Vec<_> = keymap.global_keys().collect();
        keys.retain(|key| {
            let keep = wanted.iter().any(|(_, chord)| *chord == key.chord);
            if !keep
                && key.live
                && let Some(backend) = backend
            {
                backend.unregister(key.id);
            }
            keep
        });
        for (shortcut, chord) in wanted {
            match keys.iter_mut().find(|key| key.chord == chord) {
                // Moved to another action, the system's hold on it stands.
                Some(key) => key.shortcut = shortcut,
                None => {
                    keys.push(Wanted {
                        id: *next_id,
                        shortcut,
                        chord,
                        state: None,
                        live: false,
                    });
                    *next_id = next_id.wrapping_add(1);
                }
            }
        }
        let resumed = *was_suspended && !suspended;
        *was_suspended = suspended;
        for key in keys {
            let Some(backend) = backend else {
                key.state = Some(KeyState::Unsupported);
                continue;
            };
            if suspended {
                if std::mem::take(&mut key.live) {
                    backend.unregister(key.id);
                }
            } else if !key.live && (key.state.is_none() || resumed) {
                let state = match backend.register(key.id, key.chord) {
                    Ok(()) => KeyState::Held,
                    Err(refusal) => KeyState::Refused(refusal),
                };
                key.live = state == KeyState::Held;
                key.state = Some(state);
            }
        }
    }

    /// What became of the global key `chord`, once the system was asked.
    pub(super) fn state(&self, chord: Chord) -> Option<KeyState> {
        self.keys
            .iter()
            .find(|key| key.chord == chord)
            .and_then(|key| key.state)
    }

    /// Whether the system holds `chord` for us right now: its presses then
    /// come from [`GlobalKeys::pressed`] and from nowhere else.
    pub(super) fn holds(&self, chord: Chord) -> bool {
        self.keys.iter().any(|key| key.live && key.chord == chord)
    }

    /// The shortcuts whose global keys were pressed since the last call,
    /// oldest first.
    pub(super) fn pressed(&mut self) -> Vec<Shortcut> {
        let Some(backend) = &mut self.backend else {
            return Vec::new();
        };
        let mut pressed = Vec::new();
        for event in backend.poll() {
            match event {
                Event::Pressed(id) => {
                    // Not one given back since: its press is the window's.
                    let live = self.keys.iter().find(|key| key.id == id && key.live);
                    pressed.extend(live.map(|key| key.shortcut));
                }
                Event::Lost(id, refusal) => {
                    if let Some(key) = self.keys.iter_mut().find(|key| key.id == id) {
                        key.live = false;
                        key.state = Some(KeyState::Refused(refusal));
                    }
                }
            }
        }
        pressed
    }
}

impl App {
    /// Run the shortcuts whose global keys were pressed, wherever the
    /// focus is: from `App::logic`, which eframe also calls while the
    /// window is covered or minimized and nothing is drawn.
    ///
    /// A press does what the same action's key does in the window, and is
    /// held back by the same states of the app ([`App::acts_now`]). It is
    /// not held back by a focused widget: the system took the key, so
    /// nothing was typed with it.
    ///
    /// The first reader of a frame's keys, so the graph's presses that no
    /// frame drew the graph for are dropped here: the ones taken here wait,
    /// as the window's do, for the graph this frame draws.
    pub(super) fn handle_global_keys(&mut self, ctx: &egui::Context) {
        self.sync_keymap(ctx);
        self.graph.forget_presses();
        for shortcut in self.global_keys.pressed() {
            if self.acts_now(ctx, shortcut) {
                self.run_shortcut(ctx, shortcut);
            }
        }
    }
}

/// A backend for tests: it holds what it is asked for unless told to
/// refuse it, and reports the presses a test makes.
#[cfg(test)]
pub(super) mod fake {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::{Backend, Chord, Event, KeyId, Refusal};

    #[derive(Default)]
    struct State {
        held: Vec<(KeyId, Chord)>,
        refuse: Vec<(Chord, Refusal)>,
        events: Vec<Event>,
        /// Every `register` call, refused ones included.
        asked: usize,
    }

    /// The test's end of a [`FakeBackend`].
    #[derive(Clone, Default)]
    pub(in crate::app) struct Handle(Rc<RefCell<State>>);

    pub(in crate::app) struct FakeBackend(Rc<RefCell<State>>);

    impl Handle {
        pub(in crate::app) fn backend(&self) -> Box<dyn Backend> {
            Box::new(FakeBackend(Rc::clone(&self.0)))
        }

        /// Refuse `chord` from now on.
        pub(in crate::app) fn refuse(&self, chord: Chord, why: Refusal) {
            self.0.borrow_mut().refuse.push((chord, why));
        }

        /// The chords held, in the order they were asked for.
        pub(in crate::app) fn held(&self) -> Vec<Chord> {
            self.0.borrow().held.iter().map(|(_, c)| *c).collect()
        }

        pub(in crate::app) fn asked(&self) -> usize {
            self.0.borrow().asked
        }

        /// The system reports a press of `chord`, if it holds it.
        pub(in crate::app) fn press(&self, chord: Chord) -> bool {
            let mut state = self.0.borrow_mut();
            let id = state.held.iter().find(|(_, c)| *c == chord).map(|k| k.0);
            state.events.extend(id.map(Event::Pressed));
            id.is_some()
        }

        /// The system takes `chord` back.
        pub(in crate::app) fn lose(&self, chord: Chord, why: Refusal) {
            let mut state = self.0.borrow_mut();
            if let Some(at) = state.held.iter().position(|(_, c)| *c == chord) {
                let (id, _) = state.held.remove(at);
                state.events.push(Event::Lost(id, why));
            }
        }
    }

    impl Backend for FakeBackend {
        fn register(&mut self, id: KeyId, chord: Chord) -> Result<(), Refusal> {
            let mut state = self.0.borrow_mut();
            state.asked += 1;
            match state.refuse.iter().find(|(c, _)| *c == chord) {
                Some((_, why)) => Err(*why),
                None => {
                    state.held.push((id, chord));
                    Ok(())
                }
            }
        }

        fn unregister(&mut self, id: KeyId) {
            self.0.borrow_mut().held.retain(|(held, _)| *held != id);
        }

        fn poll(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.0.borrow_mut().events)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Handle;
    use super::*;
    use crate::app::ConnectionState;
    use crate::app::test_support::{connected_app, headless_frame, key_tap, test_app};
    use eframe::egui::{Key, Modifiers};
    use std::collections::BTreeMap;

    fn keymap(entries: &[(&str, &[&str])]) -> Keymap {
        let saved: BTreeMap<_, _> = entries
            .iter()
            .map(|(id, keys)| {
                (
                    id.to_string(),
                    keys.iter().map(|key| key.to_string()).collect(),
                )
            })
            .collect();
        Keymap::new(&saved, false)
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
        keys.reconcile(&keymap(&[]), false);
        assert_eq!(system.held(), []);

        keys.reconcile(&keymap(RECORD_F13), false);
        assert_eq!(system.held(), [bare(Key::F13)]);
        assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
        assert!(keys.holds(bare(Key::F13)));
        // The window's own key is nothing of the system's.
        let ctrl_r = Chord::new(Modifiers::COMMAND, Key::R);
        assert_eq!(keys.state(ctrl_r), None);
        assert!(!keys.holds(ctrl_r));

        // Another key beside it, then the first one removed.
        let two = keymap(&[
            ("toggle_recording", &["Global+F13"]),
            ("add_marker", &["Global+Ctrl+Alt+M"]),
        ]);
        keys.reconcile(&two, false);
        let ctrl_alt_m = Chord::new(Modifiers::COMMAND | Modifiers::ALT, Key::M);
        assert_eq!(system.held(), [bare(Key::F13), ctrl_alt_m]);
        keys.reconcile(&keymap(&[("add_marker", &["Global+Ctrl+Alt+M"])]), false);
        assert_eq!(system.held(), [ctrl_alt_m]);
        assert_eq!(keys.state(bare(Key::F13)), None);

        // A reset leaves none.
        keys.reconcile(&keymap(&[]), false);
        assert_eq!(system.held(), []);
        assert_eq!(system.asked(), 2, "a key held is not asked for again");
    }

    /// The system's hold is on the key, whichever action it triggers.
    #[test]
    fn a_key_moved_to_another_action_stays_held() {
        let system = Handle::default();
        let mut keys = GlobalKeys::with(system.backend());
        keys.reconcile(&keymap(RECORD_F13), false);
        keys.reconcile(&keymap(&[("add_marker", &["Global+F13"])]), false);
        assert_eq!(system.asked(), 1);
        assert!(system.press(bare(Key::F13)));
        assert_eq!(keys.pressed(), [Shortcut::AddMarker]);
        assert_eq!(keys.pressed(), []);
    }

    #[test]
    fn a_refused_key_says_why_and_is_not_asked_for_every_frame() {
        let system = Handle::default();
        system.refuse(bare(Key::F13), Refusal::Taken);
        let mut keys = GlobalKeys::with(system.backend());
        for _ in 0..3 {
            keys.reconcile(&keymap(RECORD_F13), false);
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
        keys.reconcile(&keymap(RECORD_F13), false);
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
        let both = keymap(&[("toggle_recording", &["Global+F13", "Global+F14"])]);
        keys.reconcile(&both, false);
        assert_eq!(system.asked(), 2);

        assert!(system.press(bare(Key::F13)));
        keys.reconcile(&both, true);
        assert_eq!(system.held(), []);
        assert!(!keys.holds(bare(Key::F13)));
        assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
        assert_eq!(keys.pressed(), [], "a press from before the suspension");

        keys.reconcile(&both, false);
        assert_eq!(system.held(), [bare(Key::F13)]);
        assert!(keys.holds(bare(Key::F13)));
        assert_eq!(system.asked(), 4);
    }

    #[test]
    fn without_a_backend_every_global_key_is_unsupported() {
        let mut keys = GlobalKeys::default();
        assert!(!keys.supported());
        keys.reconcile(&keymap(RECORD_F13), false);
        assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Unsupported));
        assert!(!keys.holds(bare(Key::F13)));
        assert_eq!(keys.pressed(), []);
    }

    fn app_with(system: &Handle, keys: &[(&str, &[&str])]) -> App {
        let mut app = connected_app(&[], "V");
        app.global_keys = GlobalKeys::with(system.backend());
        for (id, keys) in keys {
            let keys = keys.iter().map(|key| key.to_string()).collect();
            app.settings.keybindings.insert(id.to_string(), keys);
        }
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

        app.settings.show_graph = false;
        assert!(system.press(bare(Key::F13)));
        window_frame(&ctx, &mut app);
        app.settings.show_graph = true;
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

    /// The mark is drawn, not a box: `Fonts::has_glyph` cannot say
    /// (`.claude/rules/gui.md`), the atlas can.
    #[test]
    fn the_mark_has_a_font() {
        let ctx = crate::app::styled_context();
        ctx.set_fonts(crate::app::appearance::font_definitions());
        headless_frame(&ctx, None, None, vec![], |ui| {
            for style in [egui::TextStyle::Monospace, egui::TextStyle::Body] {
                let font = style.resolve(ui.style());
                let atlas_rect = |text: &str| {
                    let galley = ui.painter().layout_no_wrap(
                        text.to_owned(),
                        font.clone(),
                        egui::Color32::PLACEHOLDER,
                    );
                    galley.rows[0].row.glyphs[0].uv_rect
                };
                assert_ne!(
                    atlas_rect(MARK),
                    atlas_rect("\u{25FB}"),
                    "{MARK:?} draws as the replacement box in {style:?}"
                );
            }
        });
    }
}
