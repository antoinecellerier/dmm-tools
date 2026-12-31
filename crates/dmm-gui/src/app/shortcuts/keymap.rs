//! The bindings in force: the default keys of this machine (`table.rs`), with
//! the keys the user saved for an action in place of that action's defaults.
//!
//! The settings name an action by its id and a key by its chord string
//! ([`Chord::parse`]); both are a file format.

use std::borrow::Cow;
use std::collections::BTreeMap;

use eframe::egui::Key;

use super::global_keys::Picked;
use super::places::is_place;
use super::{Binding, BoundKey, Chord, Labels, Shortcut, Unbindable};

/// Why `chord` was refused, as a log line ends.
fn refusal(why: Unbindable) -> Cow<'static, str> {
    match why {
        Unbindable::Navigation => "is kept for dialogs and for moving the focus".into(),
        Unbindable::TextEditing => "is kept for text fields".into(),
        Unbindable::Fixed(shortcut) => {
            format!("is the key of `{}`, which is fixed", shortcut.id()).into()
        }
        Unbindable::SideButtonGlobal => "is no key, and only a key can be global".into(),
    }
}

/// The key bindings in force on this machine.
pub(in crate::app) struct Keymap {
    is_mac: bool,
    /// The settings' `keybindings` this was built from, to tell when they
    /// have changed.
    saved: BTreeMap<String, Vec<String>>,
    /// In table order: an action's first row is the key its label names.
    bindings: Vec<Binding>,
    /// [`Keymap::bindings`] in the order the handler tries them.
    match_order: Vec<Binding>,
    /// The chords of [`Keymap::bindings`] that are global keys, each in its
    /// one form ([`Chord::normalised`]).
    global: Vec<Chord>,
    /// The chords of [`Keymap::bindings`] whose settings say where the key
    /// was pressed ([`BoundKey::position`]), each in its one form.
    positions: Vec<(Chord, Key)>,
    /// What the keyboard layout in use prints on its keys
    /// ([`Keymap::show_layout`]). Only how a key is written.
    layout: Labels,
    /// The global keys the system holds at a place of the keyboard
    /// ([`Keymap::show_held_at_place`]). Only how a key is written: no
    /// part of which key it is.
    at_place: Vec<Chord>,
    /// The global keys a desktop that picks its keys itself holds
    /// ([`Keymap::show_held_by_desktop`]), with the key it picked where that
    /// is another than the one asked for. Only how a key is written.
    by_desktop: Vec<(Chord, Option<Picked>)>,
}

impl Keymap {
    /// The default keys of this kind of machine with `saved` over them.
    ///
    /// An action with an entry in `saved` has the keys listed there and
    /// none of its defaults — none at all for an empty list. An entry
    /// under an id that is no action of ours is left alone: another
    /// build's, or a meter button no model in this one has. What can't be
    /// honoured is skipped and logged, never an error: the rest of a
    /// hand-edited file still applies.
    pub(in crate::app) fn new(saved: &BTreeMap<String, Vec<String>>, is_mac: bool) -> Self {
        let mut keymap = Self {
            is_mac,
            saved: saved.clone(),
            bindings: Vec::new(),
            match_order: Vec::new(),
            global: Vec::new(),
            positions: Vec::new(),
            layout: Labels::default(),
            at_place: Vec::new(),
            by_desktop: Vec::new(),
        };
        // The saved keys first, so that one of them beats another action's
        // default on the same chord wherever the two sit in the table: the
        // user moved that key. Among themselves they are settled in the
        // table's order.
        let entry = |shortcut: Shortcut| saved.get(shortcut.id());
        for shortcut in Shortcut::all() {
            let Some(chords) = entry(shortcut) else {
                continue;
            };
            if shortcut.is_fixed() {
                let id = shortcut.id();
                log::warn!("keybindings: the keys of `{id}` are fixed; its entry is ignored");
                continue;
            }
            for text in chords {
                keymap.bind_saved(shortcut, text);
            }
        }
        // Then the table as it reads: an action's saved keys in its place,
        // and the defaults nobody saved over.
        let saved_keys = std::mem::take(&mut keymap.bindings);
        for shortcut in Shortcut::all() {
            if entry(shortcut).is_some() && !shortcut.is_fixed() {
                let own = saved_keys.iter().filter(|b| b.shortcut == shortcut);
                keymap.bindings.extend(own);
            } else {
                for chord in shortcut.default_chords(is_mac) {
                    keymap.claim(chord, shortcut, &saved_keys);
                }
            }
        }
        // `consume_key` matches modifiers *logically*: an extra Shift or
        // Alt on the pressed key is ignored, so Shift+Space would satisfy a
        // bare Space pattern, and Ctrl+Shift+R a Ctrl+R one. Trying the
        // binding that asks for more first is what keeps the lesser one
        // from taking its press. Stable: bindings that ask for as much keep
        // the table's order.
        keymap.match_order = keymap.bindings.clone();
        keymap
            .match_order
            .sort_by_key(|b| std::cmp::Reverse(b.chord().specificity()));
        keymap
    }

    /// The default keys alone.
    #[cfg(test)]
    pub(in crate::app) fn defaults(is_mac: bool) -> Self {
        Self::new(&BTreeMap::new(), is_mac)
    }

    /// Whether this is what [`Keymap::new`] makes of `saved` and `is_mac`.
    pub(super) fn is_built_from(
        &self,
        saved: &BTreeMap<String, Vec<String>>,
        is_mac: bool,
    ) -> bool {
        self.is_mac == is_mac && self.saved == *saved
    }

    /// Give `shortcut` the key a settings entry names as `text`, if it
    /// names one that may be bound.
    fn bind_saved(&mut self, shortcut: Shortcut, text: &str) {
        let id = shortcut.id();
        let Some(key) = BoundKey::parse_for(shortcut, text) else {
            log::warn!("keybindings: `{id}`: {text:?} names no key; skipped");
            return;
        };
        if key.misplaced(text) {
            log::warn!(
                "keybindings: `{id}`: what follows the `@` in {text:?} is no place this key can be known by; ignored"
            );
        }
        // As the file means it on this machine: the pattern a press is
        // matched against, and what a later entry is compared with.
        let key = BoundKey {
            chord: key.chord.normalised(self.is_mac),
            ..key
        };
        let chord = key.chord;
        if let Some(why) = self.unbindable(key) {
            let written = key.written(self.is_mac);
            log::warn!("keybindings: `{id}`: {written} {}; skipped", refusal(why));
            return;
        }
        match self.holder(chord) {
            Some(holder) if holder == shortcut => {}
            Some(holder) => log::warn!(
                "keybindings: {} is saved for `{}` too, which keeps it; `{id}` is left without it",
                chord.written(self.is_mac),
                holder.id()
            ),
            None => {
                self.bindings.push(Binding::new(chord, shortcut));
                if key.global {
                    self.global.push(chord);
                }
                if let Some(position) = key.position {
                    self.positions.push((chord, position));
                }
            }
        }
    }

    /// Bind a default key unless one of `saved_keys` is the same press: a
    /// default that gives way to a saved key is the user moving that key,
    /// not a mistake in the file.
    fn claim(&mut self, chord: Chord, shortcut: Shortcut, saved_keys: &[Binding]) {
        match self.same_press(saved_keys, chord) {
            Some(by) => log::info!(
                "keybindings: {} is saved for `{}`; `{}` is left without it",
                chord.written(self.is_mac),
                by.shortcut.id(),
                shortcut.id()
            ),
            None => self.bindings.push(Binding::new(chord, shortcut)),
        }
    }

    /// The action `chord` triggers, if any: the same press under another
    /// spelling counts ([`Chord::normalised`]).
    pub(in crate::app) fn holder(&self, chord: Chord) -> Option<Shortcut> {
        self.same_press(&self.bindings, chord).map(|b| b.shortcut)
    }

    /// The first of `bindings` that is the same press as `chord`, under
    /// whichever spelling ([`Chord::normalised`]).
    fn same_press<'a>(
        &self,
        bindings: impl IntoIterator<Item = &'a Binding>,
        chord: Chord,
    ) -> Option<&'a Binding> {
        let chord = chord.normalised(self.is_mac);
        bindings
            .into_iter()
            .find(|b| b.chord().normalised(self.is_mac) == chord)
    }

    /// Why `key` may not be bound to any action, or `None` if it may: the
    /// reserved keys, and those of the fixed actions on this machine.
    pub(in crate::app) fn unbindable(&self, key: BoundKey) -> Option<Unbindable> {
        key.reserved(self.is_mac).or_else(|| {
            let chord = key.chord.normalised(self.is_mac);
            Shortcut::all()
                .filter(|shortcut| shortcut.is_fixed())
                .find(|fixed| self.default_keys(*fixed).iter().any(|k| k.chord == chord))
                .map(Unbindable::Fixed)
        })
    }

    pub(in crate::app) fn is_mac(&self) -> bool {
        self.is_mac
    }

    /// `shortcut`'s keys in force, each chord in its one form
    /// ([`Chord::normalised`]), the one its label names first.
    pub(in crate::app) fn bound_keys(&self, shortcut: Shortcut) -> Vec<BoundKey> {
        self.of(shortcut)
            .map(|b| self.bound(b.chord().normalised(self.is_mac)))
            .collect()
    }

    /// `chord` as the key of the keymap it is: global or the window's, and
    /// where it was pressed, if the settings say. A chord the keymap has no
    /// key for is a key of the window's.
    pub(in crate::app) fn bound(&self, chord: Chord) -> BoundKey {
        BoundKey {
            chord,
            global: self.is_global(chord),
            position: self.position(chord),
        }
    }

    /// The keys `shortcut` has on this machine while nothing is saved, in
    /// the form [`Keymap::bound_keys`] gives them. None is global.
    pub(in crate::app) fn default_keys(&self, shortcut: Shortcut) -> Vec<BoundKey> {
        shortcut
            .default_chords(self.is_mac)
            .map(|chord| chord.normalised(self.is_mac).into())
            .collect()
    }

    /// Whether `chord` is a global key: one the system is asked to send
    /// while another app has the focus.
    pub(in crate::app) fn is_global(&self, chord: Chord) -> bool {
        let chord = chord.normalised(self.is_mac);
        self.global.contains(&chord)
    }

    /// Write each global key of `held` as the keyboard prints the key at
    /// the place the system holds it at: what
    /// [`GlobalKeys::held_at_place`] says after each round.
    ///
    /// [`GlobalKeys::held_at_place`]: crate::app::shortcuts::global_keys::GlobalKeys::held_at_place
    pub(in crate::app) fn show_held_at_place(&mut self, held: Vec<Chord>) {
        self.at_place = held;
    }

    /// Write each global key of `held` by its name alone, whatever the
    /// keyboard layout: what [`GlobalKeys::held_by_desktop`] says after
    /// each round, or as the key the desktop picked, if it has said
    /// ([`Keymap::written`]). The desktop holds the key it picked, which
    /// only it can name, and a key the layout has where the saved one was
    /// is none it was asked for.
    ///
    /// [`GlobalKeys::held_by_desktop`]: crate::app::shortcuts::global_keys::GlobalKeys::held_by_desktop
    pub(in crate::app) fn show_held_by_desktop(&mut self, held: Vec<(Chord, Option<Picked>)>) {
        self.by_desktop = held;
    }

    /// The key the desktop holds in the place of `key`, if it picked
    /// another.
    pub(super) fn picked_by_desktop(&self, key: BoundKey) -> Option<&Picked> {
        let chord = key.chord.normalised(self.is_mac);
        let mut held = self.by_desktop.iter().filter(|_| key.global);
        let (_, picked) = held.find(|(held, _)| *held == chord)?;
        picked.as_ref()
    }

    /// The place of the keyboard whose key `key` is, for its label: where
    /// it was pressed when it was given, and, for a global key the system
    /// holds at a place, else where a US keyboard has its key. Any other
    /// key is whichever key types it: the place of the key that answers
    /// to it on the layout in use ([`Labels::answering`]).
    ///
    /// `None` where no key is known to answer, and for a global key the
    /// desktop picked ([`Keymap::show_held_by_desktop`]): the key keeps
    /// its name.
    pub(super) fn place(&self, key: BoundKey) -> Option<Key> {
        let chord = key.chord.normalised(self.is_mac);
        if key.global && self.by_desktop.iter().any(|(held, _)| *held == chord) {
            return None;
        }
        let own = chord.key().filter(|_| self.at_place.contains(&chord));
        let known = key.position.or(own).filter(|place| is_place(*place));
        known.or_else(|| self.layout.answering(chord.key()?, chord.modifiers.shift))
    }

    /// Where the key `chord` was pressed when it was given
    /// ([`BoundKey::position`]), if the settings say.
    pub(in crate::app) fn position(&self, chord: Chord) -> Option<Key> {
        let chord = chord.normalised(self.is_mac);
        let placed = self.positions.iter().find(|(placed, _)| *placed == chord);
        placed.map(|(_, position)| *position)
    }

    /// Write the keys as the layout of `labels` prints them: the keyboard
    /// layout in use, read again whenever it changes.
    pub(in crate::app) fn show_layout(&mut self, labels: Labels) {
        self.layout = labels;
    }

    /// What the keyboard layout in use prints on its keys.
    pub(super) fn layout(&self) -> &Labels {
        &self.layout
    }

    /// Every global key and the action it triggers, in the table's order.
    pub(in crate::app) fn global_keys(&self) -> impl Iterator<Item = (Shortcut, Chord)> {
        self.bindings
            .iter()
            .map(|b| (b.shortcut, b.chord().normalised(self.is_mac)))
            .filter(|(_, chord)| self.is_global(*chord))
    }

    /// `shortcut`'s bindings, the one its label names first.
    pub(super) fn of(&self, shortcut: Shortcut) -> impl Iterator<Item = &Binding> {
        self.bindings.iter().filter(move |b| b.shortcut == shortcut)
    }

    /// The binding the handler tries in `place`: most specific first, table
    /// order otherwise.
    pub(super) fn tried(&self, place: usize) -> Option<Binding> {
        self.match_order.get(place).copied()
    }
}

#[cfg(test)]
mod tests;
