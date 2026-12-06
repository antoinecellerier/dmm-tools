//! The keyboard layout in use, as the system says it: what each key of
//! the typing block types, by its place on the keyboard.
//!
//! A [`KeyLayout`] is one way of asking a system. The app polls it every
//! frame and reads it into the keymap's [`Labels`] when it changed, so a
//! key's label follows the keyboard the user types on
//! ([`Keymap::render`]). Where no system is asked the layout is
//! [`Unknown`], and a key keeps the name egui gives it.
//!
//! [`Labels`]: crate::app::shortcuts::places::Labels
//! [`Keymap::render`]: crate::app::shortcuts::Keymap::render

use eframe::egui::Key;
use raw_window_handle::RawDisplayHandle;

use crate::app::shortcuts::places::Printed;

#[cfg(any(test, target_os = "macos"))]
mod macos;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub(in crate::app) mod xkb;

/// One way of asking a system which keyboard layout is in use.
pub(in crate::app) trait KeyLayout {
    /// Look at the layout in use, and say whether it is another than at
    /// the last call: the user switched layouts, or this is the first call
    /// and there is a layout to read. Cheap enough for every frame.
    fn poll(&mut self) -> bool;
    /// What the layout seen by the last [`KeyLayout::poll`] has on the key
    /// at `position`, a place of the typing block named as the key a US
    /// keyboard has there. `None` where that is not known, or the key
    /// types nothing.
    fn printed(&self, position: Key) -> Option<Printed>;
}

/// The layout of a system that is not asked: nothing is known of it.
pub(in crate::app) struct Unknown;

impl KeyLayout for Unknown {
    fn poll(&mut self) -> bool {
        false
    }

    fn printed(&self, _position: Key) -> Option<Printed> {
        None
    }
}

/// The way this system is asked, on the display the window is on:
/// Windows' and a Mac's own, an X11 session's server, a Wayland session's
/// compositor.
#[cfg(target_os = "windows")]
pub(in crate::app) fn of_this_system(_display: Option<RawDisplayHandle>) -> Box<dyn KeyLayout> {
    Box::new(crate::app::shortcuts::global_keys::WindowsLayout::default())
}

#[cfg(target_os = "linux")]
pub(in crate::app) fn of_this_system(display: Option<RawDisplayHandle>) -> Box<dyn KeyLayout> {
    match display {
        Some(RawDisplayHandle::Wayland(handle)) => {
            Box::new(wayland::WaylandLayout::of_window(handle.display))
        }
        Some(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) => {
            match x11::X11Layout::connect() {
                Ok(layout) => Box::new(layout),
                Err(error) => {
                    log::info!("keyboard layout: the X server is not asked: {error}");
                    Box::new(Unknown)
                }
            }
        }
        _ => Box::new(Unknown),
    }
}

#[cfg(target_os = "macos")]
pub(in crate::app) fn of_this_system(_display: Option<RawDisplayHandle>) -> Box<dyn KeyLayout> {
    Box::new(macos::MacLayout::default())
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(in crate::app) fn of_this_system(_display: Option<RawDisplayHandle>) -> Box<dyn KeyLayout> {
    Box::new(Unknown)
}

/// A layout for tests: the keys a test gives it, and a switch to others
/// when the test says.
#[cfg(test)]
pub(in crate::app) mod fake {
    use std::cell::RefCell;
    use std::rc::Rc;

    use eframe::egui::Key;

    use super::{KeyLayout, Printed};
    use crate::app::shortcuts::places::PLACES;

    #[derive(Default)]
    struct State {
        keys: Vec<(Key, Printed)>,
        switched: bool,
    }

    /// The test's hold on the layout it gave the app.
    #[derive(Clone, Default)]
    pub(in crate::app) struct Layout(Rc<RefCell<State>>);

    struct Backend(Rc<RefCell<State>>);

    /// What a US keyboard types on the typing block, row by row, alone and
    /// with Shift ([`Layout::typing`]).
    pub(in crate::app) const US: [&str; 2] = [
        "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./",
        "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?",
    ];
    /// A French keyboard (AZERTY). `²` types nothing with Shift.
    pub(in crate::app) const AZERTY: [&str; 2] = [
        "²&é\"'(-è_çà)=azertyuiop^$*qsdfghjklmùwxcvbn,;:!",
        " 1234567890°+AZERTYUIOP¨£µQSDFGHJKLM%WXCVBN?./§",
    ];
    /// A German keyboard (QWERTZ). `^`, `´` and their Shift are dead keys.
    pub(in crate::app) const QWERTZ: [&str; 2] = [
        "^1234567890ß´qwertzuiopü+#asdfghjklöäyxcvbnm,.-",
        "°!\"§$%&/()=?`QWERTZUIOPÜ*'ASDFGHJKLÖÄYXCVBNM;:_",
    ];
    /// A Swedish keyboard, the Nordic shape.
    pub(in crate::app) const NORDIC: [&str; 2] = [
        "§1234567890+´qwertyuiopå¨'asdfghjklöäzxcvbnm,.-",
        "½!\"#¤%&/()=?`QWERTYUIOPÅ^*ASDFGHJKLÖÄZXCVBNM;:_",
    ];
    /// A Russian keyboard.
    pub(in crate::app) const RUSSIAN: [&str; 2] = [
        "ё1234567890-=йцукенгшщзхъ\\фывапролджэячсмитьбю.",
        "Ё!\"№;%:?*()_+ЙЦУКЕНГШЩЗХЪ/ФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,",
    ];

    impl Layout {
        /// A layout that types `rows[0]` on the typing block, place by
        /// place in the order of [`PLACES`], and `rows[1]` with Shift; a
        /// space is a key that types nothing.
        pub(in crate::app) fn typing(rows: [&str; 2]) -> Self {
            let layout = Self::default();
            layout.0.borrow_mut().keys = keys(rows);
            layout.0.borrow_mut().switched = true;
            layout
        }

        /// The user switches to the layout that types `rows`.
        pub(in crate::app) fn switch_to(&self, rows: [&str; 2]) {
            let mut state = self.0.borrow_mut();
            state.keys = keys(rows);
            state.switched = true;
        }

        /// The layout as the app asks it.
        pub(in crate::app) fn backend(&self) -> Box<dyn KeyLayout> {
            Box::new(Backend(self.0.clone()))
        }
    }

    fn keys(rows: [&str; 2]) -> Vec<(Key, Printed)> {
        let [plain, shifted] = rows.map(|row| row.chars().collect::<Vec<_>>());
        assert_eq!(plain.len(), PLACES.len(), "a key per place");
        assert_eq!(shifted.len(), PLACES.len(), "a key per place");
        let typed = |c: char| (c != ' ').then_some(c);
        PLACES
            .iter()
            .zip(plain.into_iter().zip(shifted))
            .filter_map(|(place, (plain, shifted))| {
                let key = Printed {
                    plain: typed(plain)?,
                    shifted: typed(shifted),
                };
                Some((*place, key))
            })
            .collect()
    }

    impl KeyLayout for Backend {
        fn poll(&mut self) -> bool {
            std::mem::take(&mut self.0.borrow_mut().switched)
        }

        fn printed(&self, position: Key) -> Option<Printed> {
            let state = self.0.borrow();
            let at = state.keys.iter().find(|(place, _)| *place == position);
            at.map(|(_, key)| *key)
        }
    }

    #[test]
    fn a_fake_layout_answers_place_by_place_and_says_when_it_is_switched() {
        let layout = Layout::typing(AZERTY);
        let mut asked = layout.backend();
        assert!(asked.poll());
        assert!(!asked.poll());
        let key = |plain, shifted| Some(Printed { plain, shifted });
        assert_eq!(asked.printed(Key::Q), key('a', Some('A')));
        assert_eq!(asked.printed(Key::Num1), key('&', Some('1')));
        assert_eq!(asked.printed(Key::Backtick), key('²', None));
        assert_eq!(asked.printed(Key::Slash), key('!', Some('§')));
        assert_eq!(asked.printed(Key::F13), None);
        layout.switch_to(US);
        assert!(asked.poll());
        assert_eq!(asked.printed(Key::Q), key('q', Some('Q')));
        assert_eq!(asked.printed(Key::Slash), key('/', Some('?')));
        for rows in [QWERTZ, NORDIC, RUSSIAN] {
            layout.switch_to(rows);
            assert!(asked.printed(Key::Slash).is_some());
        }
        let mut unknown = super::Unknown;
        assert!(!unknown.poll());
        assert_eq!(unknown.printed(Key::Q), None);
    }
}
