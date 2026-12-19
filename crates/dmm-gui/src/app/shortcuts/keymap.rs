//! The bindings in force: the default table for this machine, with the keys
//! the user saved for an action in place of that action's defaults.
//!
//! The settings name an action by its id and a key by its chord string
//! ([`Chord::parse`]); both are a file format.

use std::borrow::Cow;
use std::collections::BTreeMap;

use dmm_shared::export::Rows;
use eframe::egui::Key;

use crate::app::export::ExportFormat;
use crate::graph::GraphAction;

use super::global_keys::Picked;
use super::places::is_place;
use super::{BINDINGS, Binding, BoundKey, Chord, Labels, MeterAction, Shortcut, Unbindable};

impl Shortcut {
    /// Every shortcut that is not one of the graph's.
    const APP: [Self; 24] = [
        Self::ConnectToggle,
        Self::TogglePause,
        Self::ClearSession,
        Self::ToggleRecording,
        Self::Export(ExportFormat::Csv(Rows::All)),
        Self::Export(ExportFormat::Json(Rows::All)),
        Self::Export(ExportFormat::Replay),
        Self::Export(ExportFormat::Csv(Rows::Marked)),
        Self::Export(ExportFormat::Json(Rows::Marked)),
        Self::ImportFile,
        Self::AddMarker,
        Self::AddMarkerAndNote,
        Self::CycleBigMeter,
        Self::ToggleSettings,
        Self::ToggleAlwaysOnTop,
        Self::ToggleDecorations,
        Self::ToggleFullscreen,
        Self::ToggleHelp,
        Self::Minimize,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomReset,
        Self::Close,
        Self::Quit,
    ];

    /// Every shortcut there is: the app's, the graph's, then the meter's
    /// buttons.
    pub(in crate::app) fn all() -> impl Iterator<Item = Self> {
        Self::APP
            .into_iter()
            .chain(GraphAction::ALL.map(Self::Graph))
            .chain(MeterAction::all().iter().copied().map(Self::Meter))
    }

    /// The actions with no default key, in the order they follow the
    /// table's rows in: the app's and the graph's that have no row there,
    /// then the meter's buttons.
    pub(super) fn keyless() -> impl Iterator<Item = Self> {
        Self::all().filter(|shortcut| !shortcut.has_default())
    }

    /// Whether the default table has a row for this action, on any system.
    pub(super) fn has_default(self) -> bool {
        BINDINGS.iter().any(|row| row.shortcut == self)
    }

    /// The name the settings file knows this action by. Never renamed: a
    /// saved binding would silently fall back to the default key.
    ///
    /// No id of the table's has a `:` in it: `meter:<command>` is a button
    /// of the meter's.
    pub(in crate::app) const fn id(self) -> &'static str {
        match self {
            Self::ConnectToggle => "connect",
            Self::TogglePause => "pause",
            Self::ClearSession => "clear",
            Self::ToggleRecording => "toggle_recording",
            Self::Export(format) => match format {
                ExportFormat::Csv(Rows::All) => "export",
                ExportFormat::Json(Rows::All) => "export_json",
                ExportFormat::Replay => "export_replay",
                ExportFormat::Csv(Rows::Marked) => "export_marked_csv",
                ExportFormat::Json(Rows::Marked) => "export_marked_json",
            },
            Self::ImportFile => "import",
            Self::AddMarker => "add_marker",
            Self::AddMarkerAndNote => "add_marker_note",
            Self::CycleBigMeter => "big_meter",
            Self::ToggleSettings => "settings",
            Self::ToggleAlwaysOnTop => "always_on_top",
            Self::ToggleDecorations => "decorations",
            Self::ToggleFullscreen => "fullscreen",
            Self::ToggleHelp => "help",
            Self::Minimize => "minimize",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::ZoomReset => "zoom_reset",
            Self::Close => "close",
            Self::Quit => "quit",
            Self::Graph(action) => match action {
                GraphAction::WindowShorter => "graph_window_shorter",
                GraphAction::WindowLonger => "graph_window_longer",
                GraphAction::ScrollBack => "graph_scroll_back",
                GraphAction::ScrollForward => "graph_scroll_forward",
                GraphAction::JumpToStart => "graph_start",
                GraphAction::JumpToLive => "graph_live",
                GraphAction::ToggleMean => "graph_mean",
                GraphAction::ToggleEnvelope => "graph_min_max",
                GraphAction::ToggleHistogram => "graph_histogram",
                GraphAction::ToggleRefLines => "graph_ref",
                GraphAction::ToggleTriggers => "graph_triggers",
                GraphAction::ToggleCursors => "graph_cursors",
                GraphAction::PreviousMarker => "graph_marker_previous",
                GraphAction::NextMarker => "graph_marker_next",
                GraphAction::PreviousEvent => "graph_event_previous",
                GraphAction::NextEvent => "graph_event_next",
                GraphAction::PreviousTrigger => "graph_trigger_previous",
                GraphAction::NextTrigger => "graph_trigger_next",
                GraphAction::PreviousBreak => "graph_break_previous",
                GraphAction::NextBreak => "graph_break_next",
                GraphAction::GoToCursorA => "graph_cursor_a",
                GraphAction::GoToCursorB => "graph_cursor_b",
            },
            Self::Meter(action) => action.id(),
        }
    }

    /// The action the settings file calls `id`, if it is one of these.
    pub(in crate::app) fn from_id(id: &str) -> Option<Self> {
        Self::all().find(|shortcut| shortcut.id() == id)
    }

    /// Whether this action's keys are fixed: the settings can't change
    /// them, and no other action may have them. Zoom has to stay where
    /// egui's own zoom keys are, and the ways out of the help and of the
    /// app have to be where every user expects them, whatever a settings
    /// file did.
    pub(in crate::app) const fn is_fixed(self) -> bool {
        matches!(
            self,
            Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
                | Self::Close
                | Self::Quit
                | Self::Minimize
        )
    }
}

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
        let mut overrides = Vec::new();
        for (id, chords) in saved {
            match Shortcut::from_id(id) {
                None => {}
                Some(shortcut) if shortcut.is_fixed() => {
                    log::warn!("keybindings: the keys of `{id}` are fixed; its entry is ignored");
                }
                Some(shortcut) => overrides.push((shortcut, chords)),
            }
        }
        // The saved keys first, so that one of them beats another action's
        // default on the same chord wherever the two sit in the table: the
        // user moved that key. Among themselves they are settled in the
        // table's order, the actions with no row there after it.
        let overridden = |shortcut| overrides.iter().any(|(s, _)| *s == shortcut);
        let mut placed = Vec::new();
        for shortcut in BINDINGS
            .iter()
            .map(|row| row.shortcut)
            .chain(Shortcut::keyless())
        {
            if let Some(&(shortcut, chords)) = overrides.iter().find(|(s, _)| *s == shortcut)
                && !placed.contains(&shortcut)
            {
                placed.push(shortcut);
                for text in chords {
                    keymap.bind_saved(shortcut, text);
                }
            }
        }
        // Then the table as it reads: an action's saved keys in the place
        // of its first default row, and the defaults nobody saved over.
        let saved_keys = std::mem::take(&mut keymap.bindings);
        placed.clear();
        for row in BINDINGS {
            if !overridden(row.shortcut) {
                if row.os.applies(is_mac) {
                    keymap.claim(row.chord(), row.shortcut, &saved_keys);
                }
            } else if !placed.contains(&row.shortcut) {
                placed.push(row.shortcut);
                let own = saved_keys.iter().filter(|b| b.shortcut == row.shortcut);
                keymap.bindings.extend(own);
            }
        }
        // And the keys of the actions the table has no row for, which have
        // only saved ones.
        for shortcut in Shortcut::keyless() {
            let own = saved_keys.iter().filter(|b| b.shortcut == shortcut);
            keymap.bindings.extend(own);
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
                self.bindings.push(Binding::any(chord, shortcut));
                if key.global {
                    self.global.push(chord);
                }
                if let Some(position) = key.position {
                    self.positions.push((chord, position));
                }
            }
        }
    }

    /// Bind a default row unless one of `saved_keys` is the same press: a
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
            None => self.bindings.push(Binding::any(chord, shortcut)),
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
            let fixed = BINDINGS
                .iter()
                .filter(|b| b.shortcut.is_fixed() && b.os.applies(self.is_mac));
            let holder = self.same_press(fixed, key.chord)?;
            Some(Unbindable::Fixed(holder.shortcut))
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
        BINDINGS
            .iter()
            .filter(|b| b.shortcut == shortcut && b.os.applies(self.is_mac))
            .map(|b| b.chord().normalised(self.is_mac).into())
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
mod tests {
    use super::*;
    use crate::app::App;
    use crate::app::test_support::{headless_frame, key_tap_with};
    use crate::app::test_support::{keymap_of, saved_keys};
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
                "graph_mean",
                "graph_min_max",
                "graph_histogram",
                "graph_ref",
                "graph_triggers",
                "graph_cursors",
                "graph_marker_previous",
                "graph_marker_next",
                "graph_event_previous",
                "graph_event_next",
                "graph_trigger_previous",
                "graph_trigger_next",
                "graph_break_previous",
                "graph_break_next",
                "graph_cursor_a",
                "graph_cursor_b",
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

    /// Every row of the table is of a listed shortcut, so each has an id
    /// the settings can name.
    #[test]
    fn every_bound_shortcut_is_listed() {
        for row in BINDINGS {
            assert!(
                Shortcut::all().any(|s| s == row.shortcut),
                "{:?} is missing from `Shortcut::all`",
                row.shortcut
            );
        }
    }

    /// With nothing saved the table in force is the default one, row for
    /// row, on either kind of machine.
    #[test]
    fn nothing_saved_leaves_the_defaults() {
        for is_mac in [false, true] {
            let keymap = Keymap::defaults(is_mac);
            let defaults: Vec<_> = BINDINGS.iter().filter(|b| b.os.applies(is_mac)).collect();
            assert_eq!(keymap.bindings.len(), defaults.len());
            for (bound, default) in keymap.bindings.iter().zip(defaults) {
                assert_eq!(
                    (bound.modifiers, bound.key, bound.shortcut),
                    (default.modifiers, default.key, default.shortcut)
                );
            }
        }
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
        let general: Vec<_> = super::super::help_rows(&keymap, &ctx, &l10n, false, false)
            .map(|(key, action, _)| (key, action.into_owned()))
            .collect();
        assert_eq!(
            general[0],
            ("(no key)".to_owned(), "Connect / Disconnect".to_owned())
        );
        assert_eq!(general[1].0, "Space");

        let graph: Vec<_> = super::super::graph_help_rows(&keymap, &ctx, &l10n)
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
        let text = super::super::graph_key_text(&keymap, &ctx, &l10n);
        assert_eq!(
            tr_keys!(
                l10n,
                "graph-mean.hover",
                keys = text.of(GraphAction::ToggleMean)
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
        let general: Vec<_> = super::super::help_rows(&keymap, &ctx, &l10n, false, false)
            .map(|(key, _, _)| key)
            .collect();
        // A key with a modifier is printed as the keyboard prints it too.
        assert_eq!(general[1], "Space / F14 / Ctrl+[");
        let graph: Vec<_> = super::super::graph_help_rows(&keymap, &ctx, &l10n)
            .map(|(key, _, _)| key)
            .collect();
        assert_eq!(graph[0], "[ / , / (no key)");
        // The pair's hover names the keys there are.
        let text = super::super::graph_key_text(&keymap, &ctx, &l10n);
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
            ("graph_mean", Shortcut::Graph(GraphAction::ToggleMean)),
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
        assert_eq!(app.graph.presses(), [GraphAction::ToggleMean]);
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
}
