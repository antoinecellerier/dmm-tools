//! The changes the shortcut editor makes to the settings' `keybindings`:
//! each one reads the keys in force from the [`Keymap`] and writes whole
//! lists back, so the file never holds half of a move.

use std::collections::BTreeMap;

use super::{BoundKey, Chord, Keymap, Shortcut};

/// The settings' `keybindings`: an action's id to its chord strings.
pub(in crate::app) type Saved = BTreeMap<String, Vec<String>>;

/// Save `keys` as `shortcut`'s. A list that is its defaults is no entry at
/// all, so that a default changed in a later release still reaches it.
fn write(saved: &mut Saved, keymap: &Keymap, shortcut: Shortcut, keys: &[BoundKey]) {
    if keys == keymap.default_keys(shortcut) {
        saved.remove(shortcut.id());
    } else {
        let written = keys.iter().map(|k| k.written(keymap.is_mac())).collect();
        saved.insert(shortcut.id().to_owned(), written);
    }
}

/// Take `chords` from every action but `keep`, global keys or not. An
/// action that loses one gets its shorter list saved, a default it gave up
/// included: it would have the key back otherwise, the moment `keep` let go
/// of it.
fn take_from_others(saved: &mut Saved, keymap: &Keymap, keep: Shortcut, chords: &[Chord]) {
    for other in Shortcut::all().filter(|other| *other != keep) {
        let held = keymap.bound_keys(other);
        let rest: Vec<_> = held
            .iter()
            .copied()
            .filter(|key| !chords.contains(&key.chord))
            .collect();
        if rest.len() != held.len() {
            write(saved, keymap, other, &rest);
        }
    }
}

/// Give `shortcut` the key `key`, in the place of its key number `index`
/// or as one more. Whichever action had its chord loses it, as a global key
/// or as the window's own: a chord is one action's.
pub(in crate::app) fn assign(
    saved: &mut Saved,
    keymap: &Keymap,
    shortcut: Shortcut,
    index: Option<usize>,
    key: BoundKey,
) {
    let key = BoundKey {
        chord: key.chord.normalised(keymap.is_mac()),
        ..key
    };
    let mut own = keymap.bound_keys(shortcut);
    // An action has one key of the desktop's choosing at most: the one
    // it has stays, with the token the desktop knows it by.
    if key.is_desktops() && own.iter().any(|own| own.is_desktops()) {
        return;
    }
    // Already one of its keys: listing it twice would say nothing more.
    // Asked for as the other kind, or pressed at another place than the one
    // it was saved with, it is that now, where it is. One saved with no
    // place (a default, or written by hand) answers to what a key types,
    // which the key just pressed does: it stays as it is, so a default
    // pressed again is no change saved.
    if let Some(same) = own.iter_mut().find(|own| own.chord == key.chord) {
        let as_it_was = same.global == key.global && same.position.is_none();
        if *same != key && !as_it_was {
            *same = key;
            write(saved, keymap, shortcut, &own);
        }
        return;
    }
    take_from_others(saved, keymap, shortcut, &[key.chord]);
    match index.and_then(|index| own.get_mut(index)) {
        Some(slot) => *slot = key,
        None => own.push(key),
    }
    write(saved, keymap, shortcut, &own);
}

/// Take key number `index` from `shortcut`; the last one leaves it without
/// a key.
pub(in crate::app) fn remove(saved: &mut Saved, keymap: &Keymap, shortcut: Shortcut, index: usize) {
    let mut own = keymap.bound_keys(shortcut);
    if index < own.len() {
        own.remove(index);
        write(saved, keymap, shortcut, &own);
    }
}

/// Give `shortcut` its default keys back, from whichever actions were
/// saved one of them since.
pub(in crate::app) fn reset(saved: &mut Saved, keymap: &Keymap, shortcut: Shortcut) {
    let defaults: Vec<_> = keymap
        .default_keys(shortcut)
        .iter()
        .map(|k| k.chord)
        .collect();
    take_from_others(saved, keymap, shortcut, &defaults);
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

    /// A key an action has already, pressed again in the editor, leaves
    /// its list as it was: a default pressed is still the default, not a
    /// change saved with the place it was pressed at.
    #[test]
    fn a_default_pressed_again_is_no_change() {
        let pressed = |key| BoundKey::window_at(Chord::new(Modifiers::NONE, key), Some(key));
        let map = saved(&[]);
        let keymap = Keymap::new(&map, false);
        let mut after = map.clone();
        let index = Some(0);
        assign(
            &mut after,
            &keymap,
            Shortcut::AddMarker,
            index,
            pressed(Key::N),
        );
        assert_eq!(after, saved(&[]));
        // As a global key it is another kind of key, and saved as one.
        let global_n = BoundKey::global_at(Chord::new(Modifiers::NONE, Key::N), Some(Key::N));
        assign(&mut after, &keymap, Shortcut::AddMarker, index, global_n);
        assert_eq!(after, saved(&[("add_marker", &["Global+N"])]));
    }

    fn bare(key: Key) -> BoundKey {
        Chord::new(Modifiers::NONE, key).into()
    }

    fn global(key: Key) -> BoundKey {
        BoundKey::global_at(Chord::new(Modifiers::NONE, key), None)
    }

    /// `key` as a global key pressed where a US keyboard has `position`.
    fn global_at(key: Key, position: Key) -> BoundKey {
        BoundKey::global_at(Chord::new(Modifiers::NONE, key), Some(position))
    }

    /// One change on top of `before`, as the editor makes it.
    fn after(before: &[(&str, &[&str])], change: impl FnOnce(&mut Saved, &Keymap)) -> Saved {
        let mut map = saved(before);
        let keymap = Keymap::new(&map, false);
        change(&mut map, &keymap);
        map
    }

    /// A key of the desktop's choosing is saved as `Global`, once for an
    /// action however often it is asked for, and for each action that
    /// wants one: no two of them are one key.
    #[test]
    fn a_key_of_the_desktops_choosing_is_saved_once_per_action() {
        let add = |map: &mut Saved, keymap: &Keymap, shortcut| {
            assign(map, keymap, shortcut, None, BoundKey::desktops(shortcut));
        };
        let once = after(&[], |map, keymap| {
            add(map, keymap, Shortcut::ToggleRecording);
        });
        let record: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", "Global"])];
        assert_eq!(once, saved(record));
        let twice = after(record, |map, keymap| {
            add(map, keymap, Shortcut::ToggleRecording);
        });
        assert_eq!(twice, saved(record));
        let both = after(record, |map, keymap| {
            add(map, keymap, Shortcut::AddMarker);
        });
        assert_eq!(
            both,
            saved(&[
                ("add_marker", &["N", "Global"]),
                ("toggle_recording", &["Ctrl+R", "Global"]),
            ])
        );
        // One added in the editor is saved with its token, and stays the
        // action's one however often another is asked for.
        let added = BoundKey::desktops_added(Shortcut::ToggleRecording);
        let written = added.written(false);
        let tokened: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", &written])];
        let new = after(&[], |map, keymap| {
            assign(map, keymap, Shortcut::ToggleRecording, None, added);
        });
        assert_eq!(new, saved(tokened));
        for kept in [record, tokened] {
            let again = after(kept, |map, keymap| {
                let another = BoundKey::desktops_added(Shortcut::ToggleRecording);
                assign(map, keymap, Shortcut::ToggleRecording, None, another);
            });
            assert_eq!(again, saved(kept));
        }
        // Removed and reset like any key.
        let removed = after(record, |map, keymap| {
            remove(map, keymap, Shortcut::ToggleRecording, 1);
        });
        assert_eq!(removed, saved(&[]));
        let mut all = saved(record);
        reset_all(&mut all);
        assert_eq!(all, saved(&[]));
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

    /// A global key is saved as one, moves as any key does, and one asked
    /// for as the other kind changes kind where it is.
    #[test]
    fn a_global_keys_position_follows_the_last_press() {
        let record = Shortcut::ToggleRecording;
        let added = after(&[], |map, keymap| {
            assign(map, keymap, record, None, global_at(Key::A, Key::Q));
        });
        let at_q: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", "Global+A@Q"])];
        assert_eq!(added, saved(at_q));
        // The same key pressed again elsewhere on the keyboard, on its own
        // chip or as one more key: the one entry, at the new place.
        for index in [Some(1), None] {
            let moved = after(at_q, |map, keymap| {
                assign(map, keymap, record, index, global_at(Key::A, Key::W));
            });
            let at_w: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", "Global+A@W"])];
            assert_eq!(moved, saved(at_w));
        }
        // Pressed again where nothing says where, or as a key of the
        // window's own: no place is kept.
        let unplaced = after(at_q, |map, keymap| {
            assign(map, keymap, record, Some(1), global(Key::A));
        });
        assert_eq!(
            unplaced,
            saved(&[("toggle_recording", &["Ctrl+R", "Global+A"])])
        );
        let own = after(at_q, |map, keymap| {
            assign(map, keymap, record, Some(1), bare(Key::A));
        });
        assert_eq!(own, saved(&[("toggle_recording", &["Ctrl+R", "A"])]));
        // Pressed the same way again, nothing is written.
        let same = after(at_q, |map, keymap| {
            assign(map, keymap, record, Some(1), global_at(Key::A, Key::Q));
        });
        assert_eq!(same, saved(at_q));
        // Another key in its place leaves nothing of it, and neither does
        // a reset. Another action takes the key with the place of its own
        // press.
        let replaced = after(at_q, |map, keymap| {
            assign(map, keymap, record, Some(1), global(Key::F13));
        });
        assert_eq!(
            replaced,
            saved(&[("toggle_recording", &["Ctrl+R", "Global+F13"])])
        );
        let reset_to = after(at_q, |map, keymap| reset(map, keymap, record));
        assert_eq!(reset_to, saved(&[]));
        let taken = after(at_q, |map, keymap| {
            assign(
                map,
                keymap,
                Shortcut::AddMarker,
                None,
                global_at(Key::A, Key::Z),
            );
        });
        assert_eq!(
            taken,
            saved(&[("add_marker", &["N", "Global+A@Z"])]),
            "the first action is back on its default alone"
        );
    }

    #[test]
    fn a_global_key_is_saved_with_its_kind() {
        let added = after(&[], |map, keymap| {
            assign(
                map,
                keymap,
                Shortcut::ToggleRecording,
                None,
                global(Key::F13),
            );
        });
        let both: &[(&str, &[&str])] = &[("toggle_recording", &["Ctrl+R", "Global+F13"])];
        assert_eq!(added, saved(both));

        // The window's own key of another action takes it, and the reverse.
        let taken = after(both, |map, keymap| {
            assign(map, keymap, Shortcut::AddMarker, None, bare(Key::F13));
        });
        assert_eq!(taken, saved(&[("add_marker", &["N", "F13"])]));
        let taken = after(&[("add_marker", &["N", "F13"])], |map, keymap| {
            assign(
                map,
                keymap,
                Shortcut::ToggleRecording,
                None,
                global(Key::F13),
            );
        });
        assert_eq!(taken, saved(both));

        let other_kind = after(both, |map, keymap| {
            assign(map, keymap, Shortcut::ToggleRecording, None, bare(Key::F13));
        });
        assert_eq!(
            other_kind,
            saved(&[("toggle_recording", &["Ctrl+R", "F13"])])
        );
        let removed = after(both, |map, keymap| {
            remove(map, keymap, Shortcut::ToggleRecording, 1);
        });
        assert_eq!(removed, Saved::new());
        // A default asked for as a global key is no default any more.
        let default = after(&[], |map, keymap| {
            assign(map, keymap, Shortcut::AddMarker, Some(0), global(Key::N));
        });
        assert_eq!(default, saved(&[("add_marker", &["Global+N"])]));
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
