//! The changes the shortcut editor makes to the settings' `keybindings`:
//! each one reads the keys in force from the [`Keymap`] and writes whole
//! lists back, so the file never holds half of a move.

use std::collections::BTreeMap;

use super::{Chord, Keymap, Shortcut};

/// The settings' `keybindings`: an action's id to its chord strings.
pub(in crate::app) type Saved = BTreeMap<String, Vec<String>>;

/// Save `chords` as `shortcut`'s keys. A list that is its defaults is no
/// entry at all, so that a default changed in a later release still
/// reaches it.
fn write(saved: &mut Saved, keymap: &Keymap, shortcut: Shortcut, chords: &[Chord]) {
    if chords == keymap.default_chords(shortcut) {
        saved.remove(shortcut.id());
    } else {
        let written = chords.iter().map(|c| c.written(keymap.is_mac())).collect();
        saved.insert(shortcut.id().to_owned(), written);
    }
}

/// Take `chords` from every action but `keep`. An action that loses one
/// gets its shorter list saved, a default it gave up included: it would
/// have the key back otherwise, the moment `keep` let go of it.
fn take_from_others(saved: &mut Saved, keymap: &Keymap, keep: Shortcut, chords: &[Chord]) {
    for other in Shortcut::all().filter(|other| *other != keep) {
        let held = keymap.chords(other);
        let rest: Vec<_> = held
            .iter()
            .copied()
            .filter(|chord| !chords.contains(chord))
            .collect();
        if rest.len() != held.len() {
            write(saved, keymap, other, &rest);
        }
    }
}

/// Give `shortcut` the key `chord`, in the place of its key number `index`
/// or as one more. Whichever action had it loses it.
pub(in crate::app) fn assign(
    saved: &mut Saved,
    keymap: &Keymap,
    shortcut: Shortcut,
    index: Option<usize>,
    chord: Chord,
) {
    let chord = chord.normalised(keymap.is_mac());
    let mut own = keymap.chords(shortcut);
    // Already one of its keys: listing it twice would say nothing more.
    if own.contains(&chord) {
        return;
    }
    take_from_others(saved, keymap, shortcut, &[chord]);
    match index.and_then(|index| own.get_mut(index)) {
        Some(slot) => *slot = chord,
        None => own.push(chord),
    }
    write(saved, keymap, shortcut, &own);
}

/// Take key number `index` from `shortcut`; the last one leaves it without
/// a key.
pub(in crate::app) fn remove(saved: &mut Saved, keymap: &Keymap, shortcut: Shortcut, index: usize) {
    let mut own = keymap.chords(shortcut);
    if index < own.len() {
        own.remove(index);
        write(saved, keymap, shortcut, &own);
    }
}

/// Give `shortcut` its default keys back, from whichever actions were
/// saved one of them since.
pub(in crate::app) fn reset(saved: &mut Saved, keymap: &Keymap, shortcut: Shortcut) {
    take_from_others(saved, keymap, shortcut, &keymap.default_chords(shortcut));
    saved.remove(shortcut.id());
}

/// Every action back on its defaults. An entry under an id that is no
/// action of this build stays: it is another build's to read.
pub(in crate::app) fn reset_all(saved: &mut Saved) {
    saved.retain(|id, _| Shortcut::from_id(id).is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Key, Modifiers};

    fn saved(entries: &[(&str, &[&str])]) -> Saved {
        entries
            .iter()
            .map(|(id, chords)| {
                (
                    id.to_string(),
                    chords.iter().map(|c| c.to_string()).collect(),
                )
            })
            .collect()
    }

    fn bare(key: Key) -> Chord {
        Chord::new(Modifiers::NONE, key)
    }

    /// One change on top of `before`, as the editor makes it.
    fn after(before: &[(&str, &[&str])], change: impl FnOnce(&mut Saved, &Keymap)) -> Saved {
        let mut map = saved(before);
        let keymap = Keymap::new(&map, false);
        change(&mut map, &keymap);
        map
    }

    #[test]
    fn a_key_is_replaced_added_and_removed() {
        let replaced = after(&[], |map, keymap| {
            assign(map, keymap, Shortcut::AddMarker, Some(0), bare(Key::F13));
        });
        assert_eq!(replaced, saved(&[("add_marker", &["F13"])]));

        let added = after(&[], |map, keymap| {
            assign(map, keymap, Shortcut::AddMarker, None, bare(Key::F13));
        });
        assert_eq!(added, saved(&[("add_marker", &["N", "F13"])]));

        let removed = after(&[("add_marker", &["N", "F13"])], |map, keymap| {
            remove(map, keymap, Shortcut::AddMarker, 0);
        });
        assert_eq!(removed, saved(&[("add_marker", &["F13"])]));

        let unbound = after(&[], |map, keymap| {
            remove(map, keymap, Shortcut::AddMarker, 0);
        });
        assert_eq!(unbound, saved(&[("add_marker", &[])]));
    }

    /// A list that is the defaults again leaves no entry behind.
    #[test]
    fn the_defaults_are_no_entry() {
        let back = after(&[("add_marker", &["N", "F13"])], |map, keymap| {
            remove(map, keymap, Shortcut::AddMarker, 1);
        });
        assert_eq!(back, Saved::new());
    }

    /// The action a key is taken from is saved without it, so it does not
    /// take the key back when the new owner lets go.
    #[test]
    fn a_key_given_away_is_saved_on_both_sides() {
        let moved = after(&[], |map, keymap| {
            assign(map, keymap, Shortcut::TogglePause, None, bare(Key::N));
        });
        assert_eq!(
            moved,
            saved(&[("add_marker", &[]), ("pause", &["Space", "N"])])
        );
    }

    #[test]
    fn a_reset_takes_the_defaults_back() {
        let before: &[(&str, &[&str])] = &[("add_marker", &[]), ("pause", &["Space", "N"])];
        let reset_marker = after(before, |map, keymap| {
            reset(map, keymap, Shortcut::AddMarker);
        });
        assert_eq!(reset_marker, Saved::new(), "pause is on its default again");

        let reset_pause = after(before, |map, keymap| {
            reset(map, keymap, Shortcut::TogglePause);
        });
        assert_eq!(reset_pause, saved(&[("add_marker", &[])]));
    }

    #[test]
    fn reset_all_keeps_what_it_does_not_know() {
        let mut map = saved(&[
            ("add_marker", &["F13"]),
            ("meter:hold", &["F14"]),
            ("meter:no_such_button", &["F15"]),
            ("from_another_build", &["F16"]),
        ]);
        reset_all(&mut map);
        assert_eq!(
            map,
            saved(&[
                ("from_another_build", &["F16"]),
                ("meter:no_such_button", &["F15"]),
            ])
        );
    }
}
