# Key bindings design

How dmm-gui's keys work beyond the window: keys the system sends while
another app has the focus, and keys that mean the same press on any keyboard
layout. What a user does with them is in the [GUI
reference](gui-reference.md#changing-shortcuts); why the editor looks the
way it does is in the [UX design](ux-design.md#key-bindings). Code paths
below are under `crates/dmm-gui/src/`.

Every shortcut is a row of one table (`app/shortcuts/table.rs`): its id in the
settings, its default keys and its words, in the order the help and the editor
show them. To add one, give `Shortcut` or `GraphAction` a variant, add its row
with its words in `i18n/en-US/gui/shortcuts.ftl`, and say what it does in
`App::run_shortcut` or `Graph::perform`; the build or a test fails until all are there.

The keys in force are the `Keymap` (`app/shortcuts/keymap.rs`): the defaults
with the keys the user saved in place of them. The handler, the help, the
editor and every hover that names a key read it. A key is a chord
(`app/shortcuts/chord.rs`), which may carry the place it was pressed at and
may be global. `GlobalKeys` (`app/shortcuts/global_keys.rs`) keeps what the
system holds in step with the keymap, through one backend per system in
`global_keys/`, and a key the system refuses stays a key of the window's own.

## Global keys

Global keys are untested on Hyprland and a real Mac, and in parts on GNOME,
KDE Plasma, X11 and Windows: the runs are in the
[backlog](verification-backlog.md#gui-key-bindings).

**Global is a property of a key, not of an action.** An action keeps its
key for work in the window and gains one that reaches it from another app;
the system holds or refuses a key, so the mark and the notes are a key's (#7).

**A granted global key acts through the desktop alone.** The desktop may
hold another key than the one saved, and the app cannot tell which, so the
saved key does nothing in the window once granted; waiting, refused or left
out, it works there like any key.

**A global key that types is warned of, not refused.** No other app can type
it, which a note under its row says; a programmable key that sends a letter
is the user's to judge. A key the system does not hold gets a note too:
its mark would promise what it can't do.

**A key's kind is chosen when it is added.** **+** offers both kinds where
the system has global keys. A click on a key already replaces it, and a
toggle would be one more target on every key; changing kind is remove and add.

**`Global` alone is no key where no desktop picks one.** On X11, Windows and
macOS the entry stays in the settings, and its chip asks for a key under a
note: a click waits for it, as on any key.

### On Wayland

There the desktop owns the keys, through its portal
(`app/shortcuts/global_keys/portal.rs`), and the app can only ask.

**On Wayland the desktop captures a global key, not the editor.** The portal
has the user confirm or choose every key in its own dialog, so a key pressed
in the editor first was pressed twice (#7); the chip shows the desktop's
words for what it picked, or the key alone where the app can read it in them.

**A `Global+` key is a wish on Wayland.** It is sent as the key to prefer,
and the chip shows what the desktop granted. The settings keep the wish,
which the next session asks for again and an X11 session can hold.

**The desktop is asked once per change, never while a key is waited for.**
Every set of global keys is one dialog: the settings' keys at startup, an
edit once its key is in; a key left out is not asked for again until re-added.

Smaller choices:

- **A desktop's key added again is asked for under a new name.** The desktop
  answers a known shortcut name from memory, without a dialog, past the
  key's removal (#7), so each added key's name carries a token of its own
  ([Shortcut fields](gui-reference.md#shortcut-fields)).
- **A click on the desktop's key goes to the desktop.** The app cannot
  change that key, so the click opens the desktop's shortcut settings where
  the portal has them, and its dialog otherwise or for a key it left
  unassigned; hover and accessible name say which.
- **A removed global key is said to stay with the desktop.** The desktop may
  go on listing it with no call to clear it, so the message after a removal
  or a reset says to remove it there too.
- **A desktop's key the user turns down is removed.** Kept, it does nothing
  and is asked for at every start (#7), so it leaves the settings with a
  toast; the keys that remain wait for a click or the next start.

## Places and names

A key has a place (where it sits, named as a US keyboard has it) and a name
(what the layout in use prints there). The settings keep both, so a key
pressed on one layout is the same key on another.

Layouts are untested on a real Mac, on a real AZERTY keyboard under X11 and
KDE Plasma, and on Windows with a Russian or QWERTZ layout
([backlog](verification-backlog.md#gui-key-bindings)).

**A key remembers the place it was pressed at.** egui names some keys after
their character and others after their US place, so two keys of one layout
can share a name; the settings keep the place beside the key
([Shortcut fields](gui-reference.md#shortcut-fields)). Windows, macOS and
X11 hold a global key at its place, on any layout, though macOS and X11 are
untested on a real AZERTY keyboard.

**A key of the window's given by a press answers at its place.** It is the
key the user pressed and sees named, on any layout; a default, or a key
written by hand, answers to whichever key types it. The keypad's keys, which
are reported at the main block's digits, have no place: an accepted limit
(`app/shortcuts/chord.rs`, `app/shortcuts.rs`).

**The place is no part of which key it is.** Two keys are the same by their
chords: one press can't be given to two actions by its place alone, and two
keys egui names alike replace each other in the editor.

**A key is written as the keyboard in use prints it.** A key named after its
US place would read as another key on another layout (`Ctrl+Alt+.` for
AZERTY's `:` key), so a label shows what the layout in use has there, a key
without a place shows the key that types it, a layout of another script
keeps the Latin names its keys carry too, and a key the desktop picked keeps
the name the desktop gives it. Only the writing changes: the settings keep the chord,
and two keys are told apart by their chords, never by their labels
(`Keymap::render` in `app/shortcuts.rs`, `app/shortcuts/places.rs`).

Smaller choices:

- **A global key without a place is asked for as a US keyboard has it.** A
  hand-written one, or one pressed where a US keyboard has it too. On
  Windows and macOS a key named for a character typed with Shift there (`?`,
  `:`, `+`) is refused, not guessed at, on any layout: the chord no longer
  says whether Shift was held.
- **The Windows key is a modifier the app follows itself.** egui names no
  Super among the modifiers on Linux and Windows, so the app marks the
  presses made while the key is down: `Win+N` is never `N`. A press made as
  the window gets the focus with the key down is read without it. On a real
  Linux desktop this is untested
  ([backlog](verification-backlog.md#gui-key-bindings)).
