# UX Design

The principles behind the CLI and the GUI, and the reasons for the choices a
user meets. What each command and control does is in the
[CLI reference](cli-reference.md) and the [GUI reference](gui-reference.md).
Code paths below are under `crates/dmm-gui/src/`.

## Design Principles

1. **Clean and modern** — minimal chrome, subtle separators, generous but efficient use of space
2. **High information density** — no wasted space; every pixel earns its place
3. **Readable** — large primary reading, clear hierarchy, good contrast in both themes
4. **Configurable** — users choose which panels are visible via a settings gear menu
5. **Responsive** — adapts between wide (side-by-side) and narrow (stacked) layouts
6. **One behaviour everywhere** — the layout adapts to the room it has, from the window's size and the Density setting, never to the platform it runs on; per-platform layouts drift apart over time

## Command line

**Command-line values last one session.** GUI options (parsed with `clap`, as
in the CLI) never reach `settings.json`: `--device auto` detects without
saving, where Auto-detect in the panel saves what it finds.

**Overrides are marked.** A session-only value has to be told from a saved
one.

**The console stays for terminal launches.** On Windows dmm-gui is a console
program, so `--help`, `--completions`, redirection and logs work from a
shell as they do elsewhere; started from Explorer, it lets go of the console
Windows made for it, whose closing would end the app (`free_own_console` in
`lib.rs`). A GUI-subsystem build would print after the prompt returns.

## GUI layout

**One width decides the layout.** The reading column sits beside the graph in
a wide window and stacks above it in a narrow one (Responsive). The
threshold is `WIDE_LAYOUT_MIN_WIDTH` in `app/meter_fit.rs`.

**Columns scroll like a page.** A short window scrolls each column rather than
cropping it; the top bar stays pinned; the wheel scrolls and Ctrl+wheel zooms
the graph. Users know these gestures from other apps, unlike nested scrollers.
A two-finger swipe sideways is free, the columns scrolling only vertically, so
it pans the graph. Under natural scrolling what is under the fingers follows
them: the trace on the plot, the bracket on the minimap, so the same swipe goes
opposite ways in time. The system's scroll direction setting flips both.

**News floats as a toast.** A transient message sits over the top-right
corner, so every layout shows it, minimal mode included, and a narrow top bar
neither clips it nor grows to hold it.

**Toasts stack, within bounds.** Each message is a card with its own clock
and close button, the newest on top where the eye already goes, so news
arriving a second after a failure covers neither. What a card would only
repeat or contradict replaces it: the same message again, or the next word
from the alarm, the scale or an import. The stack floats over the reading,
so older news makes room once it would take more than half the height under
the top bar, rather than waiting its turn and showing up late. A caution or a
failure stays, up to the four cards the stack holds: many are said once. A
ring around each × runs out with the card's time, so a card is seen to be
leaving rather than vanishing mid-read. Under the pointer the stack holds
still, clocks included, so a click lands on the card it was aimed at; a
message arriving then goes under the others rather than waiting unseen.

**A capture is asked for once per meter.** A note under the reading, for an
experimental meter in use a few days: by then its user knows what works, and
a first session is no time to ask. Closing it ends it for that meter. The
date of the first reading stays in the settings file and goes nowhere
(`App::show_capture_ask` in `app/messages.rs`).

**The window's position is left to the OS.** Wayland ignores it, and a monitor
unplugged since would leave the window off-screen. Fullscreen isn't restored
either: it is a mode the user steps into.

**Big-meter sizes are not kept.** The mode itself isn't, and a small readout
window would cramp the next launch's full layout (`App::track_layout` in
`app/layout.rs`).

**The Bluetooth device is a setting, and Auto comes first.** A meter under a
name no entry lists, or one adapter among several, is chosen from what a scan
hears and kept, so a phone, which has no command line, connects to it at every
start. It sits under Device with Auto first, as Auto-detect is there: finding
the device by name is right for nearly everyone. Opening the list is what
scans, so nothing searches the radio unasked. The choice covers the radio
alone, a USB cable still being tried first, and no other device is opened
when the chosen one is silent: its readings would pass for the chosen one's
(`app/bluetooth_device.rs`).

**A Connect that finds no meter offers what it heard, folded.** The other
named devices its own scan heard sit under the notice as one line that
unfolds into buttons, and picking one sets Bluetooth device and connects.
That is where a meter under an unexpected name is first missed, and the
Connect's scan is reused because a phone allows few of them. Folded, since a
meter that is merely switched off is the common case and the list is then
the neighbours' devices.

**Settings run meter first, appearance last.** Groups a rule apart, in the
order a first run needs them: the meter, what is kept, the panels, the window,
then the look, set once, whose expanding Customize colors grows the panel at
its foot (`show_settings_rows` in `app/controls/settings_panel.rs`).

**The Language caption keeps the English word.** Outside English it reads
"Langue (Language):", so someone left in a language they can't read still
finds the row, first of the window group (`app/controls/language.rs`).

**Languages are listed in themselves.** Their speakers know their names
whatever the window speaks; **System** names the language it resolves to.

**Machine translation says so.** A weak mark beside the name, in that
language like the name, so its speakers read it whatever the window speaks;
and while it is spoken, a weak line under the row linking to the
translators' guide: the wording may be off, and a native speaker is the
review it needs.

**One language, no Language row.** There would be nothing to pick.

**A language switch redraws; built text stays.** Every label follows on the
next frame, while a toast or notice on screen and a marker's recorded reading
keep their language. The system fonts follow it, so Chinese gets simplified
shapes on a Japanese desktop, and a missing Chinese or Japanese font is
reported in English, which the window can still draw (`app/language.rs`).

**Zoom steps like a browser's.** Ctrl+Plus, Ctrl+Minus and Ctrl+0 walk
non-linear levels (`ZOOM_LEVELS` in `app/appearance.rs`); 100% is the scale
of the monitor the window is on, so a window dragged between monitors follows
each one's.

**Big meter and minimal modes.** With the graph and recording hidden the
reading fills the window, for a bench display or a presentation; minimal mode
drops the top bar and buttons too. **⊞** and Ctrl+B leave saved panels alone,
so closing the app keeps the configured layout.

**The reading's layout is whichever gives the biggest value.** Value over mode
line, value │ mode with the sub-values under it, or value │ sub-values │ mode:
there is no width breakpoint (`pick_layout` in `display/fit.rs`). Beside the
value, the sub-values come before the mode. They are readings and the mode is a
control.

**Under a window-sized reading, one line at most.** In big meter and minimal
mode a connection problem shows its title, with the steps in its hover text:
in place of a missing reading, or under one still on screen, which would
otherwise pass for live. The reading keeps the line's room once it has shown,
so a notice that comes and goes resizes it once.

**Statistics is one table that takes the shape its width allows.** Each
caption is written once over every group, so a figure is read across
groups, not hunted for in two blocks. A row per group where it fits,
else a column per group, else stacked. Over a narrow window's graph, where
height counts, it becomes a line of figures per group (`app/stats_panel.rs`).

**Statistics columns only widen until Reset.** They are as wide as the
widest figure since then, so a figure ticking from 9.99 to 10.00 never
moves a column or flips the table's shape. The shape is picked at the
tightest spacing; room the panel has to spare then spreads the columns, up
to a limit, so a narrow panel stays compact and a wide one is airy.

**Headers centre on their figures, spans and counts follow their edges.**
A group's name or a statistic's caption is centred over its numbers and
units, so a longer translation has room either side; the span ends on the
numbers' edge and the count starts on the units', so the line under a
group's name reads as part of the table rather than a caption beside it.

**The cursors' figures are a group of the table, in their colour.** While
Cursors is on, an A–B group follows Visible, so it moves nothing before it,
drawn as one block in the colour of the cursor lines (its name, span,
count, figures, and any caption that heads its figures alone, Δ's
included); the toolbar keeps ΔT and Δ, and
writes every figure only while Statistics is hidden.

**Reset sits beside Session's name.** It starts Session's figures over and
nothing else, so it stands by them in every shape, as a small ↺ that fits
the line at any width the table takes.

**The shortcut editor is the help's other body.** Keys are looked up and
changed in one place, so **Customize…** swaps the help's tables for the
editor in the same dialog, and the help stays the read-only reference (#7).

**A key is set by pressing it, and applies at once.** A key can come from a
device whose owner does not know its name, so nothing is typed; with no Save
step, the press that was just bound can be tried behind the dialog.

**A row's question is asked in place, a view's in a prompt.** A key that is
another action's is asked about under its row, beside the key it would take,
in a warning-coloured frame with a ⚠; the reset, which undoes the whole view,
gets the discard's prompt. The answer that changes nothing comes first.

**A key's × is for the pointer.** A click on a key starts the wait for its
replacement, so Delete then is a key to use; the × removes it, outside the
Tab order, and Delete on a focused key stays the keyboard's way.

**"No key" is written out.** A dash in a key column reads as the dash key,
so the words stand there, in the weak colour and not in the key face.

**Global is a property of a key, not of an action.** An action keeps its
key for work in the window and gains one that reaches it from another app;
the system holds or refuses a key, so the mark and the notes are a key's (#7).

**A key's kind is chosen when it is added.** **+** offers both kinds where
the system has global keys. A click on a key already replaces it, and a
toggle would be one more target on every key; changing kind is remove and add.

**A global key that types is warned of, not refused.** No other app can type
it, which a note under its row says; a programmable key that sends a letter
and nothing else is the user's to judge. A key the system does not hold gets
a note too: its mark would promise what it can't do.

**On Wayland the desktop captures a global key, not the editor.** The portal
has the user confirm or choose every key in the desktop's own dialog, so a
key pressed in the editor first was pressed twice (#7). **Add a global
key…** asks the desktop at once, with no key to prefer; the settings hold
`Global` and no chord, and the chip shows the desktop's words for what it
picked.

**A desktop's key added again is asked for under a new name.** The desktop
remembers the key it gave a shortcut by the shortcut's name, past its
removal here, and answers from memory without a dialog: an action's key
removed and added came back as the old one, unasked (#7). So each added
key has a token of its own, saved with it (`Global~1a2b3c4d`) and part of
the name the desktop is told, which stays the same from start to start.
`Global` alone, from before, keeps the action's bare name (`Token` in
`app/shortcuts/chord.rs`).

**A click on the desktop's key goes to the desktop.** The app cannot change
that key, so the click opens the desktop's shortcut settings where the
portal has them, and its dialog again otherwise or for a key it left
unassigned; hover and accessible name say which.

**A `Global+` key is a wish on Wayland.** One written in the settings, as an
X11 session saves it, is sent as the key to prefer: the chip shows what the
desktop granted, in its words, and a note says so. The settings keep the
wish, which the next session asks for again and an X11 session can hold.

**A removed global key is said to stay with the desktop.** Closing the
portal's session stops the key, and the desktop may go on listing it with
no call to clear it: the message after a removal or a reset says to remove
it there too. The untested part is in the
[backlog](verification-backlog.md#gui-global-keys).

**`Global` alone is no key where no desktop picks one.** On X11, Windows and
macOS the entry stays in the settings, and its chip asks for a key under a
note: a click waits for it, as on any key.

**A granted global key acts through the desktop alone.** The key the desktop
holds may be another than the one saved, and the app cannot tell which, so
the saved key does nothing in the window once granted; waiting for the
answer, refused or left out, it works in the window like any key.

**The desktop is asked once per change, never while a key is waited for.**
Every set of global keys is one dialog of the desktop's: the keys of the
settings are one set at startup, an edit is sent when its key is in, and a
key the desktop left out is not asked for again until it is removed and
added.

**A desktop's key the user turns down is removed.** It has no key of its
own, so kept it does nothing and the desktop asks for it again at every
start (#7). Dismissing the dialog, or leaving the key out of it, takes it
from the settings with a toast, in the editor or at startup. Not a key the
desktop held before, which a dismissed dialog for another key refuses with
the rest of the set, nor one lost to a desktop that fails: the settings may
serve a session where it works. Nothing is asked again for the keys that
remain; they wait for a click or the next start
(`GlobalKeys::take_turned_down`).

**A key remembers the place it was pressed at.** The settings keep it
beside the key (`A@Q`, `Global+Ctrl+A@Q`). What egui calls a key can't say
which one it was: it names a key after its character where it has a name
for it and after its US place where it has none, so AZERTY's `)` key and the
`-` on its `6` are both `-`. Windows, macOS and X11 hold a global key at
its place, on any layout: an X11 grab is of a keycode, which is the place.
Untested on a Mac ([backlog](verification-backlog.md#gui-global-keys)).

**A key of the window's given by a press answers at its place.** It is the
key the user pressed and sees named, on the layout it was given on and
after a switch to another; a default, or a key written by hand, has no
place and answers to whichever key types it. Only the typing block has
places: the keypad's keys are reported at the main block's digits, an
accepted limit, and a key named for a shifted character (`?`) keeps none,
since its place alone would also be the key without Shift
(`BoundKey::window_at`, `is_press_of` in `app/shortcuts.rs`).

**The place is no part of which key it is.** Two keys are the same by their
chords: one press can't be given to two actions by its place alone, and two
keys egui names alike replace each other in the editor.

**A global key without a place is asked for as a US keyboard has it.** A
hand-written one, or one pressed where a US keyboard has it too; a key
named for a character typed with Shift there (`?`, `:`, `+`) is refused, not
guessed at, on any layout: the chord no longer says whether Shift was held.

**Windows is asked which key its layout has at the place.** Its hot keys
are virtual keys, which the layout gives each place, and the hot-key crate
can name most of them; one it can't (AZERTY's `!` key) is refused as a key
the keyboard lacks. Asking which key types the chord's character held the
wrong key, the `6` for AZERTY's `)` (#7).

**A key is written as the keyboard in use prints it.** A punctuation key
egui named after its US place would read as another key (`Ctrl+Alt+.` for
AZERTY's `:` key), so a key known by its place, one given by a press or a
global key the system holds there, shows what the layout in use has at the
place. Only the writing changes: the settings keep the chord. The layout
is asked through `KeyLayout` (`app/key_layout.rs`), polled every frame:
after a switch the labels are read again and the global keys asked for
again, since a Windows hot key is a virtual key the layout gives the
place. Windows, a Mac, an X server and a Wayland compositor are asked
(`app/key_layout/`); where the layout is unknown, on Android or with an
input source that has no table of keys, a key keeps egui's name.

**A Mac's layout is read without touching its dead keys.** The input
source in use is asked what each key shows (`UCKeyTranslate`) with dead
keys off and a state of our own, so an accent the user has begun in a text
field is still theirs. Carbon has no binding in the tree, so the four
functions are declared as winit declares them for itself, the only
`unsafe` there. Never run on a Mac
([backlog](verification-backlog.md#gui-global-keys);
`app/key_layout/macos.rs`).

**A Wayland layout is read on the window's own connection.** A compositor
tells the layout in use only to the client whose window has the focus, and
winit shows neither it nor the keymap, so the seat is asked for a second
keyboard on a queue of our own beside winit's, as egui's clipboard does:
one `unsafe`, to adopt the display pointer. Nothing is known before the
window first has the focus, and the last answer stays while it has not
(`app/key_layout/wayland.rs`).

**What XKB says is read with libxkbcommon.** An X server names a key's
levels by keysyms and a compositor hands out a keymap as text; the table
from keysyms to characters and the keymap compiler are the library's,
loaded at run time through `xkbcommon-dl` as winit loads it, so the build
gains no crate. A dead key's accent is a table of our own
(`app/key_layout/xkb.rs`).

**A global key the desktop picked keeps its name.** On Wayland the desktop
holds a key of its own choosing and says which in its own words; a label
read off the layout would name a key nobody asked it for. One it does not
hold works in the window and is written like any key there
(`Keymap::show_held_by_desktop`).

**A key without a place is written as the key that answers.** A default
or a hand-written key answers to whichever key types its name, so its label
is what the layout prints on that key: AZERTY's `[` is the `^` key, its
`Ctrl+0` is `Ctrl+à`. Where no key of the layout types it the name stays,
and the third level is not searched (`Labels::answering` in
`app/shortcuts/layout.rs`).

**Shift is written as the character it types.** Where Shift makes a key
type another character that has no letter case, the label shows it and
leaves Shift out: AZERTY's `Shift+&` is `1`, a US `Ctrl+Shift+1` is
`Ctrl+!`, as `?` and `+` were named already. A letter keeps `Shift+A`, and
the third level is spelled out (`Ctrl+Alt+à`): Ctrl+Alt is a chord of its
own, and its character is not on every keycap. The rule is one function,
`Printed::label` in `app/shortcuts/layout.rs`.

**A layout that is not Latin keeps the Latin names.** A Russian or Greek
keyboard has the Latin letters printed on its keys too, and shortcuts are
written with them there, so a key is labelled with the name of its place
and never in the layout's script (`Labels::read` in
`app/shortcuts/layout.rs`).

**One function writes a key.** The editor's chips and messages, the help's
rows and every hover take a key's label from `Keymap::render`, so a key
reads the same wherever it is named; two keys are told apart by their
chords, never by their labels, which two keys may share.

**The Windows key is a modifier the app follows itself.** egui names no
Super among the modifiers on Linux and Windows, so the app reads the key's
own press and release and marks the presses made between them: `Win+N` is
never `N`. The cost is a press made as the window gets the focus with the
key already down, read without it. Untested on real machines
([backlog](verification-backlog.md#gui-global-keys)).

**Reset shortcuts… shows only while a key is changed.** In the title row of
the help and of the editor, seen without scrolling; with every key a default
it would do nothing.

**The editor's groups take columns as the help's tables do.** The fewest
whole-group columns that fit, chosen from the list at rest: a line opening
under a row being edited scrolls its column and moves nothing sideways.

## Reading display

**The meter's own digits.** The reading is the meter's display string in
monospace at a fixed width, so digits and a minus sign coming and going never
shift it (`format_display_raw` in `display/text.rs`).

**Only a working control looks like one.** The mode and range labels become
dropdowns only where the meter can be switched and offers a choice; elsewhere
they stay plain labels.

**A key list is a list of presses.** A meter that lists function keys (ZOTEK)
gets a **Meter keys** dropdown captioned as presses. Every pick presses, the
marked key too, since a key can cycle within its function.

**A button promises a press.** The remote buttons mirror the meter's front
panel and send a raw press, so their labels and tooltips promise no more;
naming a destination is the readout dropdowns' job. A model whose key goes by
another name, or does more than the generic word says, shows that instead: an
AVG state can't be found behind a button that says MAX/MIN. A label names only
what the remote can send: SHIFT, not the printed SHIFT/SETUP, when no command
reaches the long press.

**Keys that come and go sit after the ones that stay.** A key offered in some
modes only follows SELECT and LIGHT, so a SELECT press that brings one in leaves
SELECT where it was.

**SCALE comes last.** Its badge follows the meter's own: it is the app's
state, not the meter's, and among the reported flags it would be misattributed.

## Scale

**Scale is set apart from the meter's buttons.** A vertical rule separates it:
they drive the meter, and Scale changes nothing on it. Without the boundary it
would suggest the meter knows the factor; a line break serves when it wraps.

**Scale is always on screen.** While disconnected it keeps a line of its own,
so an active scale can always be turned off.

**Scale commits on Apply.** Apply or Enter commits, never a keystroke: a
half-typed number would clear the graph and statistics on every character.

**Applying a scale resets the graph.** The graph, statistics and integral no
longer describe the same quantity, so they restart. The recording carries on,
as it does on **Clear**.

## Graph

**The toolbar reads view, series, overlays.** The boxed **Plot:** and
**Show:** groups get a row between the time window and the analysis toggles:
inline, nothing told the controls apart (`show_toolbar` in `graph/toolbar.rs`).

**Only the time windows fold.** Where the first row would wrap, its six
window chips become one list: the windows are a pick-one choice the keys
also step through. Overlays keep their chips and wrap, each one tap from on
or off with its field beside it: folding them into a menu hid their state or
listed them twice. **Plot:** wraps too: it rarely has more than three
choices, and its chips are the graph's key, as **Show:**'s are. Rows that fit
side by side stay apart, as chips under a finger would move with every
toggle.

**Each unit gets its own axis.** A sub-value in another unit is drawn
against a Y axis of its own on the right, up to four units; a fifth's chip
waits for one to be hidden. The right axes label the plotted unit's
gridlines in round steps of their own, since egui_plot gives every axis one
transform and one grid (`graph/axes.rs`); a 2.5 step labels every other
gridline, which gives a trace the height between a 2 and a 5 step. Aligned
by construction, several share one column, each gridline's values stacked:
one label's width rather than one per unit, so they fit far narrower
windows before the column is dropped.
Where lines of two units cross means nothing, so the analysis tools and the
minimap stay on the plotted series, which **Plot:** picks. The hover keeps
readings and heights apart: its tooltip lists every series at a reading's
time, and the crosshair's height is tagged on each axis, against its scale,
so no number leaves you guessing which it is. Stacked lanes, one per unit,
were the alternative: no false crossings, but every lane
shorter ([issue #5](https://github.com/antoinecellerier/dmm-tools/issues/5)).
A change of mode or quantity clears the graph: the old and new scales are
incompatible. An auto-range step (Ω→kΩ) keeps the quantity, so the trace,
the fixed Y range and the reference lines are re-expressed in the new prefix:
a sweep across a decade stays one trace, and the axis reads in the unit the
meter shows. A copied reading carries its own unit, since the trace it sits on
may be in another prefix by then.

**A short plot takes round steps.** Decades are ten times apart, so a short
plot's range can fall between two and show no value label. Where two decade
lines can't carry readable labels the plot takes the right axes' round steps,
fainter unlabelled lines between, and keeps that grid near the switch so a live
trace's labels hold still (`graph/axes.rs`).

**The histogram shares the plot's Y axis.** Each bar sits at the height of
the readings it counts, so a second level or an outlier lines up with the
stretch of trace that made it, and the view picks what is binned. Under a
plot too narrow to give up the strip's width it moves under the minimap, on
an axis of its own (`graph/histogram.rs`). The cursors' period is outlined
on the same bins, each bar its share of its own readings rather than a
count: a period shorter than the view would draw as a sliver, and one longer
or apart from it would overflow.

**The chips are the key.** The selected **Plot:** chip and each **Show:**
chip carry their line's sample, so the control that hides a line is what
names it, and nothing is painted over the traces. egui_plot's legend can't
be that control: it loses its show/hide state while the view is pinned every
frame (`graph/key.rs`).

**Under a finger, readouts and menus go above it.** A touch has no hover, and
the hand covers what a mouse pointer leaves in view: the crosshair's readings,
the histogram's and the menu a long press opens sit above the finger, not
below it as for a pointer. A tap leaves the crosshair on its reading, as a
lifted finger would otherwise take the readings with it; a mouse pins
nothing, having a hover. A finger never brings up the marker log's `+` tag
by hovering, so Touch density shows it on every row.

**Density sizes targets, Zoom sizes text.** Touch sizes controls in dp,
whatever the zoom, as a finger does not grow with the text, and pads them
rather than raising egui's row height, which would space out every line of
figures; a small control among text keeps its place and takes taps from an
invisible reach around it (`Sizing` in `app/appearance.rs`). A setting with a
platform default, not switched by the input seen: Firefox's and Office's
automatic touch modes flip at the wrong moments.

**Session choices are never saved, hidden traces are.** A scale or plotted
series restored silently at the next launch would corrupt readings or plot a
sub-value the user doesn't suspect; a plotted series lasts while the meter
sends it. Hiding a trace loses no reading and its chip still lists it, unlit,
so a **Show:** click is remembered by label (`Settings::hidden_series`) — but
not the main reading's own chip, which would hide it on the next meter.

## Recording and export

**Import… comes first.** Placed before Record, it leaves Record, Export…,
Discard and the sample count together as the recording's controls. An import
replaces the session, so it asks through Record's discard prompt.

**Export… saves the graph when nothing is recorded.** The graph and a
recording share one store, so a reading both hold is paid for once (`Recording`
in `recording.rs`), and the samples on screen can be saved without Record.

**The format is picked before the dialog.** The dialog returns a path but not
the file type picked, and GTK keeps the name's extension when the filter
changes (`ExportFormat` in `app/export.rs`).

## Accessibility

**Never colour alone.** Flag badges are bold, the status dot has its text, an
imported session's ring shape says no meter is attached, a toast carries a
glyph, overlay traces differ by dash pattern, and with a right axis the plot
key and every tick name their unit. **Graph lines: Solid** gives up the dash
patterns for those who don't need them, on data lines only: the mean,
reference, envelope, cursor, marker and data-loss lines keep theirs, which
are what tell them from data and from each other.

**Readings are paced.** A screen reader speaks the live reading each time
it changes, and Narrator cuts itself off to do so, so a new value waits out
the **Screen reader updates** interval; a new mode or the connection state is
news the user acts on and is spoken at once (`Announcer` in `a11y.rs`).

**Focus mode turns the live region off.** A screen reader reads the item its
cursor is on again whenever its text changes, so the paced text alone speaks
the reading there; a live region on top would have each change read twice.

**11 pt floor.** egui's small text style ships at 9 pt, so it is raised to
11 pt once at startup rather than avoided per call site (`SMALL_TEXT_SIZE` in
`app/appearance.rs`).

## Colour and contrast

**WCAG 2.1 AA in every preset and built-in theme.** Text clears 4.5:1 and
graphical elements 3:1 in both modes, checked by tests in `theme/`. A shared
theme file is its author's, held only to 3:1 for text on the background and
the frame and for button captions, so the chips that switch it off stay
readable.

**A named theme fixes its mode.** Midnight has no light form worth having, so
a theme is one palette in one mode, beside Dark, Light and System rather than
layered on them. It is an override set on a preset, in the colour fields
`settings.json` takes, so a file needs only what it changes.

**Related colours move together.** A follower keeps its OKLCH offset from its
anchor, so a tinted frame stays a step off a new background in its hue, and
moves only its lightness to stay over its floor. A surface never moves for
what is drawn on it; the text warns instead. Accent, status and the other
graph colours, whose hues mean something, follow nothing; graph colours under
ΔE 30 apart are flagged.

**Secondary text has its own colour.** egui's 60% dimming falls under 4.5:1,
so secondary text takes a per-preset colour clearing it on the panel, the frame
fill and the text-edit background. A user's own pick is theirs to keep above it.

**Dark text is lifted.** Dark primary text is gray(180), not egui's gray(140):
beside 140 no dimmer tone clears 4.5:1, and 180 keeps two distinct tiers
(ratios beside `PRESET_DEFAULT` in `theme/presets.rs`).

**The stock presets stay egui's own.** Text and Accent reach egui's own
painting only once customized, and only High Contrast pins Border (3:1), so the
presets follow egui's defaults as egui changes them.

**Density beats egui's new geometry.** Button padding, row height and widget
corners stay as egui drew them before 0.37, and so do dark button captions
(gray(180), matching the labels): 0.37's roomier buttons rewrapped the reading
controls and clipped the graph toolbar at narrow widths.
