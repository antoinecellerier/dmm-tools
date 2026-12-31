//! Global keys: the keys of the [`Keymap`] the system is asked to send to
//! the app while another has the focus.
//!
//! [`GlobalKeys`] keeps what the system holds in step with the keymap and
//! turns the system's presses back into shortcuts, which
//! [`App::handle_global_keys`] runs down the path a key pressed in the
//! window takes. How a system is asked is a [`Backend`]; where there is
//! none, or it refuses a key, that key stays a key of the window's own.

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
mod hotkey;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
mod x11;

use dmm_shared::tr;
use eframe::egui;

use crate::app::App;
use crate::app::shortcuts::{Chord, Keymap, Shortcut};
use crate::app::toast::Toast;

/// Drawn before a global key's name, in the editor and in the help. A
/// glyph of the bundled emoji font (`the_mark_has_a_font`).
pub(in crate::app) const MARK: &str = "\u{1F310}";

/// `key`, a key's name as the window writes it, marked as a global key.
pub(in crate::app) fn marked(key: &str) -> String {
    format!("{MARK} {key}")
}

#[cfg(target_os = "windows")]
pub(in crate::app) use hotkey::WindowsLayout;

#[cfg(target_os = "linux")]
const PORTAL_BUS_VAR: &str = "DMM_TOOLS_PORTAL_BUS";

/// What a backend and [`GlobalKeys`] call one key between them.
pub(in crate::app) type KeyId = u32;

/// Why the system does not hold a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(test, target_os = "linux", target_os = "windows", target_os = "macos")),
    expect(
        dead_code,
        reason = "made by a backend, and not by this system's, if it has one"
    )
)]
pub(in crate::app) enum Refusal {
    /// Another app holds it.
    Taken,
    /// The keyboard, as the system maps it, has no such key.
    NoSuchKey,
    /// The system stopped answering.
    Failed,
    /// The desktop, or the user in the dialog it showed, did not grant it.
    Denied,
}

/// What became of a global key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum KeyState {
    /// The system sends it to the app wherever the focus is, and to no
    /// other app.
    Held,
    /// The desktop was asked and has not answered: it may be showing the
    /// user a dialog of its own.
    Pending,
    Refused(Refusal),
    /// This system gives an app no global keys, or none in a way the app
    /// knows.
    Unsupported,
}

/// The key a desktop holds in the place of the one asked for.
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "made by a backend, and not by this system's, if it has one"
    )
)]
pub(in crate::app) enum Picked {
    /// Read in the desktop's words, to be written as any key of the app's.
    Key(Chord),
    /// The desktop's own words, where no key was read in them for certain.
    Words(String),
}

/// What a backend has to tell since it was last asked.
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "made by a backend, and not by this system's, if it has one"
    )
)]
pub(in crate::app) enum Event {
    /// The key was pressed: once for a press, however long it is held.
    Pressed(KeyId),
    /// A key that was held is not any more, or the late answer to a
    /// [`Answer::Wait`] is a refusal.
    Lost(KeyId, Refusal),
    /// The late answer to an [`Answer::Wait`], and again whenever the
    /// desktop changes the key: it is held. With the key the desktop holds
    /// where it is another than the one asked for.
    Granted(KeyId, Option<Picked>),
    /// The backend found nothing to ask after all: this session has no
    /// global keys.
    Gone,
}

/// One key as a backend is asked for it.
#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "read by a backend, and not by this system's, if it has one"
    )
)]
pub(in crate::app) struct Ask<'a> {
    /// The key's chord in its one form ([`Chord::normalised`]).
    pub(in crate::app) chord: Chord,
    /// Where on the keyboard the key was pressed when it was given, if the
    /// settings say (`BoundKey::position`): for a system that holds a key
    /// by its place.
    pub(in crate::app) position: Option<egui::Key>,
    /// The id of the action the key triggers ([`Shortcut::id`]), and what
    /// the editor calls that action: a desktop that asks the user shows
    /// them, and remembers its answer by the id.
    pub(in crate::app) action: &'static str,
    pub(in crate::app) description: &'a str,
}

/// What a backend says to a key it does not refuse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "said by a backend, and not by this system's, if it has one"
    )
)]
pub(in crate::app) enum Answer {
    Held,
    /// Held, at a place of the keyboard: the key where the chord's was
    /// pressed, if the settings say ([`Ask::position`]), and else where a
    /// US keyboard has the chord's key, whatever the layout in use types
    /// there. Its label is what that layout has at the place.
    HeldAtPlace,
    /// The answer comes later, as [`Event::Granted`] or [`Event::Lost`].
    Wait,
}

/// What a click does on the key of a desktop that picks its global keys
/// itself, which is the only way the app has to change one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Change {
    /// The desktop opens its own settings for the app's shortcuts.
    Settings,
    /// The desktop is asked for the keys again, and shows its dialog.
    AskAgain,
}

/// One way of asking a system for global keys.
///
/// A backend that listens on a thread of its own wakes the window when a
/// press arrives, since the window may be drawing nothing while another app
/// has the focus, and keeps what it has to tell in a bounded queue.
///
/// Two shapes of system fit it. X11 holds one key at a time and knows at
/// once: `register` answers [`Answer::Held`] or refuses. The desktop portal
/// asks the user about the whole set in a dialog of the desktop's own,
/// answers later and may grant another key than the one asked for:
/// `register` answers [`Answer::Wait`], [`Backend::settle`] sends the set,
/// and the answer arrives as an [`Event`].
pub(in crate::app) trait Backend {
    /// Ask the system to hold `key` and to report its presses as `id`.
    fn register(&mut self, id: KeyId, key: &Ask<'_>) -> Result<Answer, Refusal>;
    /// Give `id`'s key back: every key `register` did not refuse, held
    /// still or lost since.
    fn unregister(&mut self, id: KeyId);
    /// What happened since the last call, oldest first.
    fn poll(&mut self) -> Vec<Event>;
    /// Whether the keys have to be given back while the editor waits for a
    /// key, for the press to reach the window. Not where giving back and
    /// asking again is a dialog shown to the user: there a key held cannot
    /// be pressed for the editor, and its presses are dropped meanwhile.
    fn lends(&self) -> bool {
        true
    }
    /// The calls of one round are made, and the editor is not waiting for a
    /// key: a backend that asks for its keys as one set sends it now, if
    /// it changed.
    fn settle(&mut self) {}
    /// Whether the desktop picks the key, in a dialog of its own, and how
    /// one it holds is changed then. `None` where the key to hold is the
    /// app's to name: the editor waits for it to be pressed.
    fn picks(&self) -> Option<Change> {
        None
    }
    /// Carry out a [`Change`]: have the desktop show its settings for the
    /// app's shortcuts, or ask it for the whole set again.
    fn change(&mut self, _how: Change) {}
}

/// One global key of the keymap.
struct Wanted {
    id: KeyId,
    shortcut: Shortcut,
    chord: Chord,
    /// Where the key was pressed when it was given ([`Ask::position`]).
    position: Option<egui::Key>,
    /// `None` until the system has been asked.
    state: Option<KeyState>,
    /// Whether the backend has it to give back: asked for, not refused on
    /// the spot, and not given back since. `state` stays what it was while
    /// the keys are given back for the editor.
    asked: bool,
    /// The key the desktop holds instead of `chord`.
    granted_as: Option<Picked>,
    /// Whether the system holds it at a place ([`Answer::HeldAtPlace`]).
    at_place: bool,
    /// Whether the user turned it down ([`GlobalKeys::take_turned_down`]):
    /// the desktop has no record of it to be left with.
    turned_down: bool,
}

impl Wanted {
    /// Whether its presses come from the backend right now.
    fn held(&self) -> bool {
        self.asked && self.state == Some(KeyState::Held)
    }
}

/// The global keys of the keymap in force, and what the system made of
/// each.
#[derive(Default)]
pub(in crate::app) struct GlobalKeys {
    backend: Option<Box<dyn Backend>>,
    keys: Vec<Wanted>,
    next_id: KeyId,
    /// Whether the keys are given back for now.
    suspended: bool,
    /// Whether the session's backend is still to be looked for
    /// ([`GlobalKeys::start`]).
    unstarted: bool,
    /// Whether a key was given back to a desktop that picks its keys
    /// since [`GlobalKeys::take_left_with_desktop`] last asked: the desktop
    /// may go on listing it.
    left_with_desktop: bool,
    /// The keys turned down since [`GlobalKeys::take_turned_down`] last
    /// asked.
    turned_down: Vec<(Shortcut, Chord)>,
}

impl GlobalKeys {
    /// The keys as `backend` holds them.
    #[cfg_attr(
        not(any(test, target_os = "linux", target_os = "windows", target_os = "macos")),
        expect(dead_code, reason = "made by a backend, which this system has none of")
    )]
    pub(in crate::app) fn with(backend: Box<dyn Backend>) -> Self {
        Self {
            backend: Some(backend),
            ..Self::default()
        }
    }

    /// The keys of a window on screen, which looks for its session's
    /// backend at its first frame. Every other [`GlobalKeys`] has the
    /// backend it was made with, or none: a test never reaches the desktop
    /// it runs on.
    pub(in crate::app) fn for_window() -> Self {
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
    /// Windows' and macOS's is the system's hot keys. An X11 session's is
    /// its X server. A Wayland session's is the
    /// desktop portal, which is looked for on a thread of its own and says
    /// later if it is not there ([`Event::Gone`]); the X server that may be
    /// there too is not asked: it sees the keys of X11 windows alone.
    pub(in crate::app) fn start(&mut self, ctx: &egui::Context, on_wayland: bool) {
        if !std::mem::take(&mut self.unstarted) {
            return;
        }
        // For a test of the portal's backend where there is no such
        // desktop: the address of a bus that has a portal on it, asked on
        // any session (`docs/development.md`, Hidden flags).
        #[cfg(target_os = "linux")]
        let portal_bus = std::env::var(PORTAL_BUS_VAR).ok();
        #[cfg(target_os = "linux")]
        if on_wayland || portal_bus.is_some() {
            match portal::PortalKeys::start(ctx.clone(), portal_bus) {
                Ok(backend) => *self = Self::with(Box::new(backend)),
                Err(error) => log::warn!("global keys: no thread to ask the desktop on: {error}"),
            }
        } else {
            match x11::X11Keys::connect(ctx.clone()) {
                Ok(backend) => *self = Self::with(Box::new(backend)),
                Err(error) => log::info!("global keys: no X server to ask: {error}"),
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        match hotkey::HotKeys::start(ctx.clone()) {
            Ok(backend) => *self = Self::with(Box::new(backend)),
            Err(error) => log::warn!("global keys: the system gives no hot keys: {error}"),
        }
        #[cfg(not(target_os = "linux"))]
        let _ = on_wayland;
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        let _ = ctx;
    }

    /// Whether this session can hold a global key at all: where it cannot,
    /// none is offered.
    pub(in crate::app) fn supported(&self) -> bool {
        self.backend.is_some()
    }

    /// Bring what the system holds in line with `keymap`'s global keys.
    /// While `suspended` the editor is waiting for a key, which may be one
    /// of these: the system holds none of them, or ([`Backend::lends`])
    /// their presses are dropped. `describe` is what the editor calls an
    /// action.
    ///
    /// A key the system refused is asked for again only when the keys come
    /// back from a suspension, not on every call.
    pub(in crate::app) fn reconcile(
        &mut self,
        keymap: &Keymap,
        suspended: bool,
        describe: &dyn Fn(Shortcut) -> String,
    ) {
        let Self {
            backend,
            keys,
            next_id,
            suspended: was_suspended,
            unstarted: _,
            left_with_desktop,
            turned_down: _,
        } = self;
        let wanted: Vec<_> = keymap.global_keys().collect();
        // A key moved to another action is another key to the system: a
        // desktop that asks the user names it by its action. So is one
        // given again by a press elsewhere on the keyboard, where the
        // system holds a key by its place.
        keys.retain(|key| {
            let keep = wanted.contains(&(key.shortcut, key.chord))
                && keymap.position(key.chord) == key.position;
            if !keep
                && key.asked
                && let Some(backend) = backend
            {
                backend.unregister(key.id);
                *left_with_desktop |= backend.picks().is_some() && !key.turned_down;
            }
            keep
        });
        for (shortcut, chord) in wanted {
            if !keys.iter().any(|key| key.chord == chord) {
                keys.push(Wanted {
                    id: *next_id,
                    shortcut,
                    chord,
                    position: keymap.position(chord),
                    state: None,
                    asked: false,
                    granted_as: None,
                    at_place: false,
                    turned_down: false,
                });
                *next_id = next_id.wrapping_add(1);
            }
        }
        let resumed = *was_suspended && !suspended;
        *was_suspended = suspended;
        let Some(backend) = backend else {
            for key in keys {
                key.state = Some(KeyState::Unsupported);
            }
            return;
        };
        let lends = backend.lends();
        let picks = backend.picks().is_some();
        for key in keys {
            // The desktop's key where no desktop picks one: there is no
            // key to ask this system for.
            if key.chord.is_desktops() && !picks {
                key.state = Some(KeyState::Refused(Refusal::NoSuchKey));
                continue;
            }
            if suspended {
                if lends && std::mem::take(&mut key.asked) {
                    backend.unregister(key.id);
                }
            } else if !key.asked && (key.state.is_none() || (resumed && lends)) {
                let ask = Ask {
                    chord: key.chord,
                    position: key.position,
                    action: key.shortcut.id(),
                    description: &describe(key.shortcut),
                };
                let answer = backend.register(key.id, &ask);
                key.asked = answer.is_ok();
                key.granted_as = None;
                key.at_place = answer == Ok(Answer::HeldAtPlace);
                key.state = Some(match answer {
                    Ok(Answer::Held | Answer::HeldAtPlace) => KeyState::Held,
                    Ok(Answer::Wait) => KeyState::Pending,
                    Err(refusal) => KeyState::Refused(refusal),
                });
            }
        }
        if !suspended {
            backend.settle();
        }
    }

    /// The keyboard layout changed. A system that holds a key by what the
    /// layout has at its place holds another key now: every key is given
    /// back, for the next [`GlobalKeys::reconcile`] to ask for again, the
    /// refused ones too, which the new layout may have a key for. Not where
    /// asking again is a dialog shown to the user ([`Backend::lends`]).
    pub(in crate::app) fn layout_changed(&mut self) {
        let Some(backend) = &mut self.backend else {
            return;
        };
        if !backend.lends() {
            return;
        }
        for key in &mut self.keys {
            if std::mem::take(&mut key.asked) {
                backend.unregister(key.id);
            }
            key.state = None;
            key.at_place = false;
        }
    }

    /// What became of the global key `chord`, once the system was asked.
    pub(in crate::app) fn state(&self, chord: Chord) -> Option<KeyState> {
        self.keys
            .iter()
            .find(|key| key.chord == chord)
            .and_then(|key| key.state)
    }

    /// The key the desktop holds where `chord` was asked for, if it holds
    /// another.
    pub(in crate::app) fn granted_as(&self, chord: Chord) -> Option<&Picked> {
        let key = self.keys.iter().find(|key| key.chord == chord)?;
        key.granted_as.as_ref().filter(|_| key.held())
    }

    /// The global keys the system holds at a place of the keyboard
    /// ([`Answer::HeldAtPlace`]).
    pub(in crate::app) fn held_at_place(&self) -> Vec<Chord> {
        let held = self.keys.iter().filter(|key| key.held() && key.at_place);
        held.map(|key| key.chord).collect()
    }

    /// The global keys a desktop that picks its keys itself holds, each
    /// with the key it chose, if that is another than the chord
    /// ([`GlobalKeys::granted_as`]).
    pub(in crate::app) fn held_by_desktop(&self) -> Vec<(Chord, Option<Picked>)> {
        let held = self.keys.iter().filter(|key| key.held());
        let held = held.filter(|_| self.desktop_picks());
        held.map(|key| (key.chord, key.granted_as.clone()))
            .collect()
    }

    /// Whether the desktop picks this session's global keys itself: one is
    /// then added without a key being pressed for it.
    pub(in crate::app) fn desktop_picks(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.picks().is_some())
    }

    /// What a click on the desktop's key `chord` does, where the desktop
    /// picks the keys: its settings for one it holds, where it has such
    /// settings to open, and its dialog again otherwise.
    pub(in crate::app) fn change_of(&self, chord: Chord) -> Option<Change> {
        let how = self.backend.as_ref()?.picks()?;
        let held = self.keys.iter().any(|key| key.chord == chord && key.held());
        Some(if held { how } else { Change::AskAgain })
    }

    /// Do what [`GlobalKeys::change_of`] says a click on `chord` does. Asked
    /// again, every key waits for the desktop's answer once more.
    pub(in crate::app) fn change(&mut self, chord: Chord) {
        let Some(how) = self.change_of(chord) else {
            return;
        };
        if let Some(backend) = &mut self.backend {
            backend.change(how);
        }
        if how == Change::AskAgain {
            for key in self.keys.iter_mut().filter(|key| key.asked) {
                key.state = Some(KeyState::Pending);
                key.granted_as = None;
            }
        }
    }

    /// Whether a key was given back to a desktop that picks its keys since
    /// this was last asked. Such a desktop keeps a record of its own, which
    /// the app has no way to clear.
    pub(in crate::app) fn take_left_with_desktop(&mut self) -> bool {
        std::mem::take(&mut self.left_with_desktop)
    }

    /// The keys of the desktop's choosing the user turned down since this
    /// was last asked, each with its action: the desktop's dialog was
    /// dismissed, or its answer left the key out, before the desktop ever
    /// held it. Such a key has no key of its own and does nothing without
    /// the desktop, so it is the caller's to remove: kept, the desktop
    /// would ask for it again at every start.
    ///
    /// Not one the desktop held before the answer: dismissing the dialog
    /// another key was asked in refuses the whole set, and that key is
    /// still the one the desktop remembers. And not a key lost any other
    /// way: the settings may serve a session where it works.
    pub(in crate::app) fn take_turned_down(&mut self) -> Vec<(Shortcut, Chord)> {
        std::mem::take(&mut self.turned_down)
    }

    /// Whether the system holds `chord`'s key for us right now, under that
    /// chord or one of the desktop's choosing: its presses then come from
    /// [`GlobalKeys::pressed`] and from nowhere else.
    pub(in crate::app) fn holds(&self, chord: Chord) -> bool {
        self.keys.iter().any(|key| key.held() && key.chord == chord)
    }

    /// The shortcuts whose global keys were pressed since the last call,
    /// oldest first, and the system's late answers taken in.
    pub(in crate::app) fn pressed(&mut self) -> Vec<Shortcut> {
        let Some(backend) = &mut self.backend else {
            return Vec::new();
        };
        let mut pressed = Vec::new();
        for event in backend.poll() {
            let key = match event {
                Event::Pressed(id) | Event::Lost(id, _) | Event::Granted(id, _) => {
                    self.keys.iter_mut().find(|key| key.id == id)
                }
                Event::Gone => None,
            };
            match event {
                Event::Pressed(_) => {
                    // Not one given back since, and not while the editor
                    // waits for a key: that press is the window's, or
                    // nobody's.
                    let held = key.filter(|key| key.held() && !self.suspended);
                    pressed.extend(held.map(|key| key.shortcut));
                }
                Event::Lost(_, refusal) => {
                    if let Some(key) = key {
                        let never_held = key.state != Some(KeyState::Held);
                        if refusal == Refusal::Denied && key.chord.is_desktops() && never_held {
                            key.turned_down = true;
                            self.turned_down.push((key.shortcut, key.chord));
                        }
                        key.state = Some(KeyState::Refused(refusal));
                        key.granted_as = None;
                    }
                }
                Event::Granted(_, granted_as) => {
                    if let Some(key) = key {
                        key.state = Some(KeyState::Held);
                        key.granted_as = granted_as;
                    }
                }
                Event::Gone => {
                    self.backend = None;
                    for key in &mut self.keys {
                        key.state = Some(KeyState::Unsupported);
                        key.asked = false;
                        key.granted_as = None;
                    }
                    break;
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
    pub(in crate::app) fn handle_global_keys(&mut self, ctx: &egui::Context) {
        self.sync_keymap(ctx);
        // A removed key the desktop may go on listing: said once, here, for
        // whichever edit removed it. A reset says it in its own message.
        if self.global_keys.take_left_with_desktop() {
            let left = tr!(self.l10n, "shortcuts-edit-global-left");
            self.toasts.push(Toast::info(left));
        }
        self.graph.forget_presses();
        let pressed = self.global_keys.pressed();
        // The desktop's answers came in with the presses: the frame that
        // follows names the keys by them.
        self.keymap
            .show_held_by_desktop(self.global_keys.held_by_desktop());
        for shortcut in pressed {
            if self.acts_now(ctx, shortcut) {
                self.run_shortcut(ctx, shortcut);
            }
        }
        for (shortcut, chord) in self.global_keys.take_turned_down() {
            self.drop_turned_down_key(ctx, shortcut, chord);
        }
    }
}

/// A backend for tests: it holds what it is asked for unless told to
/// refuse it, and reports the presses a test makes. Told to
/// ([`fake::Handle::ask_the_desktop`]), it answers as a desktop that asks
/// the user does: later, when the test says what the user chose.
#[cfg(test)]
pub(in crate::app) mod fake {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::{Answer, Ask, Backend, Change, Chord, Event, KeyId, Picked, Refusal};

    /// A key in a desktop's own words.
    pub(in crate::app) fn words(text: &str) -> Picked {
        Picked::Words(text.to_owned())
    }

    #[derive(Default)]
    struct State {
        held: Vec<(KeyId, Chord)>,
        refuse: Vec<(Chord, Refusal)>,
        /// Whether it holds a key at a place of the keyboard, as Windows
        /// and macOS do.
        by_place: bool,
        events: Vec<Event>,
        /// Every `register` call, refused ones included.
        asked: usize,
        /// The place the key of the last `register` call was pressed at.
        last_position: Option<eframe::egui::Key>,
        /// Whether it answers later, as a desktop that asks the user.
        desktop: bool,
        /// The keys asked for and not answered yet, with what each was
        /// called.
        waiting: Vec<(KeyId, Chord, String)>,
        /// The keys the desktop was asked for and did not grant.
        denied: Vec<(KeyId, Chord, String)>,
        /// The `settle` calls that found a key asked for since the one
        /// before.
        sets_sent: usize,
        unsent: bool,
        /// How a desktop that picks its keys has one changed, if this is
        /// such a desktop.
        picks: Option<Change>,
        /// The changes it was asked to carry out.
        changes: Vec<Change>,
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

        /// Hold every key at a place of the keyboard from now on, as
        /// Windows and macOS do.
        pub(in crate::app) fn hold_by_place(&self) {
            self.0.borrow_mut().by_place = true;
        }

        /// The chords held, in the order they were asked for.
        pub(in crate::app) fn held(&self) -> Vec<Chord> {
            self.0.borrow().held.iter().map(|(_, c)| *c).collect()
        }

        pub(in crate::app) fn asked(&self) -> usize {
            self.0.borrow().asked
        }

        /// Where the key asked for last was pressed when it was given.
        pub(in crate::app) fn last_position(&self) -> Option<eframe::egui::Key> {
            self.0.borrow().last_position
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

        /// Answer later from now on, and keep the keys while the editor
        /// waits for one.
        pub(in crate::app) fn ask_the_desktop(&self) {
            self.0.borrow_mut().desktop = true;
        }

        /// A desktop that asks the user and picks the keys itself, whose
        /// key a click changes as `how` says.
        pub(in crate::app) fn pick_the_keys(&self, how: Change) {
            self.ask_the_desktop();
            self.0.borrow_mut().picks = Some(how);
        }

        /// The changes the desktop was asked to carry out, oldest first.
        pub(in crate::app) fn changes(&self) -> Vec<Change> {
            self.0.borrow().changes.clone()
        }

        /// The chords the desktop has not answered about, each with the
        /// action it was asked for: `id: description`.
        pub(in crate::app) fn waiting(&self) -> Vec<(Chord, String)> {
            let state = self.0.borrow();
            state
                .waiting
                .iter()
                .map(|(_, chord, name)| (*chord, name.clone()))
                .collect()
        }

        pub(in crate::app) fn sets_sent(&self) -> usize {
            self.0.borrow().sets_sent
        }

        /// The desktop's answer about `chord`: held, as the key it names
        /// if it chose another. Said again of a key it holds, the desktop
        /// has changed the key.
        pub(in crate::app) fn grant(&self, chord: Chord, granted_as: Option<&str>) {
            self.grant_picked(chord, granted_as.map(words));
        }

        pub(in crate::app) fn grant_picked(&self, chord: Chord, granted_as: Option<Picked>) {
            let mut state = self.0.borrow_mut();
            let waiting = state.waiting.iter().position(|(_, c, _)| *c == chord);
            let id = match waiting {
                Some(at) => {
                    let (id, chord, _) = state.waiting.remove(at);
                    state.held.push((id, chord));
                    Some(id)
                }
                None => state.held.iter().find(|(_, c)| *c == chord).map(|k| k.0),
            };
            state
                .events
                .extend(id.map(|id| Event::Granted(id, granted_as)));
        }

        /// The desktop's answer about `chord`: not granted.
        pub(in crate::app) fn deny(&self, chord: Chord) {
            let mut state = self.0.borrow_mut();
            if let Some(at) = state.waiting.iter().position(|(_, c, _)| *c == chord) {
                let denied = state.waiting.remove(at);
                state.events.push(Event::Lost(denied.0, Refusal::Denied));
                state.denied.push(denied);
            }
        }

        /// The desktop stops answering before its answer about `chord`.
        pub(in crate::app) fn fail(&self, chord: Chord) {
            let mut state = self.0.borrow_mut();
            if let Some(at) = state.waiting.iter().position(|(_, c, _)| *c == chord) {
                let (id, ..) = state.waiting.remove(at);
                state.events.push(Event::Lost(id, Refusal::Failed));
            }
        }

        /// The desktop turns out to give no global keys.
        pub(in crate::app) fn vanish(&self) {
            self.0.borrow_mut().events.push(Event::Gone);
        }
    }

    impl Backend for FakeBackend {
        fn register(&mut self, id: KeyId, key: &Ask<'_>) -> Result<Answer, Refusal> {
            let mut state = self.0.borrow_mut();
            state.asked += 1;
            state.last_position = key.position;
            let chord = key.chord;
            match state.refuse.iter().find(|(c, _)| *c == chord) {
                Some((_, why)) => Err(*why),
                None if state.desktop => {
                    let name = format!("{}: {}", key.action, key.description);
                    state.waiting.push((id, chord, name));
                    state.unsent = true;
                    Ok(Answer::Wait)
                }
                None => {
                    state.held.push((id, chord));
                    Ok(if state.by_place {
                        Answer::HeldAtPlace
                    } else {
                        Answer::Held
                    })
                }
            }
        }

        fn unregister(&mut self, id: KeyId) {
            let mut state = self.0.borrow_mut();
            state.held.retain(|(held, _)| *held != id);
            state.waiting.retain(|(waiting, ..)| *waiting != id);
            state.denied.retain(|(denied, ..)| *denied != id);
        }

        fn poll(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.0.borrow_mut().events)
        }

        fn lends(&self) -> bool {
            !self.0.borrow().desktop
        }

        fn settle(&mut self) {
            let mut state = self.0.borrow_mut();
            if std::mem::take(&mut state.unsent) {
                state.sets_sent += 1;
            }
        }

        fn picks(&self) -> Option<Change> {
            self.0.borrow().picks
        }

        /// Asked again, the keys it holds or denied wait for its answer
        /// once more.
        fn change(&mut self, how: Change) {
            let mut state = self.0.borrow_mut();
            state.changes.push(how);
            if how == Change::AskAgain {
                let held = std::mem::take(&mut state.held);
                let denied = std::mem::take(&mut state.denied);
                let again = held
                    .into_iter()
                    .map(|(id, chord)| (id, chord, String::new()));
                state.waiting.extend(again.chain(denied));
                state.unsent = true;
            }
        }
    }
}

#[cfg(test)]
mod tests;
