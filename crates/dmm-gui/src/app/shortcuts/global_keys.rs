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
mod tests {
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
}
