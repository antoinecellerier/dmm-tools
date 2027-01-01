# UX Design

The principles behind the CLI and the GUI, and the reasons for the choices a
user meets. What each command and control does is in the
[CLI reference](cli-reference.md) and the [GUI reference](gui-reference.md).
Code paths below are under `crates/dmm-gui/src/`.

Each section opens with what its part of the app is for and where the
reference describes it. The decisions that shape the part follow, one
paragraph each under a bold label, and a closing list holds the smaller
choices. A sketch shows a decision's shape, not what the window looks like:
the reference has the screenshots.

## Design Principles

- **Clean and modern** — minimal chrome, subtle separators, generous but efficient use of space
- **High information density** — no wasted space; every pixel earns its place
- **Readable** — large primary reading, clear hierarchy, good contrast in both themes
- **Configurable** — users choose which panels show and where, in Settings
- **Responsive** — one, two or three columns by the window's width, each with an arrangement of its own
- **One behaviour everywhere** — the layout adapts to the room it has, from the window's size and the Density setting, never to the platform it runs on; per-platform layouts drift apart over time

## Command line

dmm-gui takes [options](gui-reference.md#command-line-options) for a
session: a device, a theme, a file to open. They never change what is saved.

**Command-line values last one session.** GUI options (parsed with `clap`, as
in the CLI) never reach `settings.json`: `--device auto` detects without
saving, where Auto-detect in the panel saves what it finds.

**Overrides are marked.** A session-only value has to be told from a saved
one, so its Settings row names the option that set it, as in `(--device)`
(`Overrides` in `settings.rs`).

**The console stays for terminal launches.** On Windows dmm-gui is a console
program, so `--help`, `--completions`, redirection and logs work from a
shell as they do elsewhere; started from Explorer, it lets go of the console
Windows made for it, whose closing would end the app (`free_own_console` in
`lib.rs`). A GUI-subsystem build would print after the prompt returns.

## GUI layout

The window is a top bar over one, two or three columns of panels: the
reading, the specifications, the statistics, the graph and the recording
([Layout modes](gui-reference.md#layout-modes)).

![The three layouts: one column stacking the five panels, two columns with the graph and the recording beside the rest, three columns with the recording in a column of its own](sketches/layout-by-width.svg)

The arrangements a new install has. Each is the user's to change.

### Columns and panels

**One width decides the layout.** The window has one, two or three columns
by its width (Responsive), and nothing else picks: not the height, not the
platform. Side by side wins as soon as the graph beside the reading fits,
the plot being about twice as tall as in the stack, so a phone held sideways
shows the reading and the graph at once (`settings/layouts.rs`).

**A layout per number of columns.** Each is a whole arrangement: the panels'
order and columns, which show, the column widths, the Specifications fold
and the recording's height. What suits a phone upright rarely suits it
sideways, and a shared arrangement would make every change a compromise
between them. Three is fixed: a fourth column leaves each too narrow on any
screen the app has been seen on.

**Only choices are kept.** The layouts are saved as what differs from the
defaults and nothing else, part by part, so a release that improves a default
layout reaches everyone who had not changed that part. Hiding a panel is kept
apart from the order, or one tick would hold a whole arrangement back
(`RawLayouts` in `settings/layouts.rs`).

**A panel's form follows its column's room.** The reading, the statistics and
the specifications take their full forms in that order while the graph or the
log keeps a comfortable height, so the space is used without a setting per
panel. A form changes when the window or the mode does, not as the readings
do: a figure keeps the room it has needed. Beside the graph the specifications
stay a line, since their height changes with the range and the plot would jump
at every auto-range step (`app/layout.rs`, on the [layout
engine](layout-design.md)).

**Columns scroll like a page.** A short window first takes from the
recording's height, then scrolls each column rather than cropping it; the top
bar stays pinned; the wheel scrolls and Ctrl+wheel zooms the graph. Users know
these gestures from other apps, unlike nested scrollers. A two-finger swipe
sideways is free, the columns scrolling only vertically, so it pans the graph
(`SwipeLatch` in `graph/view.rs`). Under natural scrolling what is under the
fingers follows them: the trace on the plot, the bracket on the minimap, so
the same swipe goes opposite ways in time. The system's scroll direction
setting flips both.

### The layout editor

The [Layout section](gui-reference.md#layout) of Settings is where panels
are ordered, hidden and moved between columns
(`app/controls/layout_editor.rs`).

**Layouts are arranged in Settings, in the window's shape.** One layout
shows at a time, its columns side by side in the proportions the window
gives them, so the editor looks like what it arranges; settings too narrow
for that stack them.

**No edit mode, no Apply.** The window under the drawer shows each change at
once; rearranging on the live panels would put handles on every panel for a
task done once. One **Reset layouts** is the way back to a known state.

**The reading's size is a step the column's width caps.** The Reading row,
which has no tick, offers fixed steps named in percent as Zoom's are, so the
size follows what the user sets, the step and the column's divider, and
never what the other panels or the meter do. A size taking the room nothing
else wanted would come out as the width's cap almost everywhere, and move
when the statistics do.

Smaller choices:

- **A grip moves a panel, by drag or arrow keys.** It sits at the far end of
  its row, where a finger leaves the name in view: one motion in both forms,
  and no row of buttons per panel.
- **The three layouts are tabs, the one in use marked.** That is where a
  user learns the window rearranges with its width. The number of columns is
  picked for the window's own width, the one width a user can see, in place
  of a number to type. An unticked panel keeps its row, so hiding is undone
  where it was done.

### Window, zoom and density

Two settings size the window's contents: Zoom for text, Density for what a
pointer or a finger aims at (`app/appearance.rs`).

**Density sizes targets, Zoom sizes text.** Touch sizes controls in dp,
whatever the zoom, as a finger does not grow with the text (`Sizing`). It is
a setting with a platform default, not switched by the input seen: Firefox's
and Office's automatic touch modes flip at the wrong moments.

**egui's tighter geometry is kept.** Button padding, row height, the gap
between rows and widget corners stay as egui drew them before its later
releases made them roomier, which rewrapped the reading controls, clipped
the graph toolbar at narrow widths and added up to lines in the reading
column; Touch only ever pads controls past them (`BUTTON_PADDING` and its
neighbours).

Smaller choices:

- **The window's position is left to the OS.** Wayland ignores it, and a
  monitor unplugged since would leave the window off-screen. Fullscreen
  isn't restored either: it is a mode the user steps into.
- **Zoom steps like a browser's.** Ctrl+Plus, Ctrl+Minus and Ctrl+0 walk
  non-linear levels (`ZOOM_LEVELS`); 100% is the scale of the monitor the
  window is on, so a window dragged between monitors follows each one's.
- **Pausing moves nothing.** The button keeps the room of the longer of Pause
  and Resume, so Pause never pushes the readings down (`app/top_bar.rs`). The
  status shows it by two bars in place of its dot and says it in its hover and
  to a screen reader, as the room for the word would cost narrower windows a
  second row all the time.

## Messages

What the app has to say outside a panel: a failure, a finished export, a
warning from the alarm. It says it in toasts over the window's top-right
corner (`app/toast.rs`).

**News floats as a toast.** A transient message sits over the top-right
corner, so every layout shows it, minimal mode included, and a narrow top bar
neither clips it nor grows to hold it.

**Toasts stack, within bounds.** Each message is a card with its own clock
and close button, the newest on top where the eye already goes, so news
arriving a second after a failure covers neither. A repeat, or the next word
from the alarm, the scale or an import, replaces its card. Past a count, or
the share of the window the stack may cover, older news makes room rather
than showing up late; a caution or a failure goes last, as many are said
once.

**A capture is asked for once per meter.** A note under the reading, for an
experimental meter in use a few days: by then its user knows what works, and
a first session is no time to ask. Closing it ends it for that meter. The
date of the first reading stays in the settings file and goes nowhere
(`app/notices.rs`).

Smaller choices:

- **A toast is seen to leave, and holds still to be clicked.** A ring around
  each × runs out with the card's time, so a card does not vanish mid-read.
  Under the pointer the stack holds still, clocks included, so a click lands
  on the card it was aimed at; a message arriving then goes under the others
  rather than waiting unseen.

## Connecting

Which meter the app opens, and what it offers when it finds none
([Connecting](gui-reference.md#connecting)). The decisions here are about
Bluetooth, where a meter is found by the name it advertises
(`app/bluetooth_device.rs`).

**The Bluetooth device is a setting, and Auto comes first.** A meter under a
name no entry lists (#44), or one adapter among several, is chosen from what
a scan hears and kept, so a phone, which has no command line, connects to it
at every start. It sits under Device with Auto first, as Auto-detect is
there: finding the device by name is right for nearly everyone. Opening the
list is what scans, so nothing searches the radio unasked. No other device
is opened when the chosen one is silent: its readings would pass for the
chosen one's.

**A Connect that finds no meter offers what it heard, folded.** The other
named devices its own scan heard sit under the notice as one line that
unfolds into buttons, and picking one sets Bluetooth device and connects.
That is where a meter under an unexpected name is first missed, and the
Connect's scan is reused because a phone allows few of them. Folded, since a
meter that is merely switched off is the common case and the list is then
the neighbours' devices (`Heard`).

**A Connect that finds no meter names the unsupported instruments on USB.**
Someone with a bench meter we don't read would otherwise see only cable
steps, and their meter's USB ID, captures and testing are what support
starts from. The section asks rather than tells, since a scope answers to the
same USB class. It leads under Auto-detect; with a meter picked, that meter is
probably just off, so its steps come first. The link fills the issue in, to
leave the model as the one thing to type, and the heavier asks come after it
(`Unsupported`).

## Settings and language

One panel holds every setting, opened from the top bar
([Settings](gui-reference.md#settings)). Language is one of its rows, with
rules of its own because a wrong pick leaves the user unable to read the way
back.

**Settings run meter first, appearance last.** Groups a rule apart, in the
order a first run needs them: the meter, what is kept, the panels, the
window, the screen reader, then the look, set once, whose expanding
Customize colors grows the panel at its foot (`show_settings_rows` in
`app/controls/settings_panel.rs`).

**A language switch redraws; built text stays.** Every label follows on the
next frame, a connection notice too, being worded each frame from the
failure it holds; a toast already on screen and a marker's recorded reading
keep their language ([localization
design](localization-design.md#choosing-the-language)). The system fonts
follow it, so Chinese gets simplified shapes on a Japanese desktop, and a
missing Chinese or Japanese font is reported in English, which the window
can still draw (`app/language.rs`).

Smaller choices, all in the Language row (`app/controls/language.rs`):

- **The Language caption keeps the English word.** Outside English it reads
  "Langue (Language) :", so someone left in a language they can't read still
  finds the row, first of the window group.
- **Languages are listed in themselves.** Their speakers know their names
  whatever the window speaks; **System** names the language it resolves to.
- **Machine translation says so.** A weak mark beside the name, in that
  language like the name, so its speakers read it whatever the window
  speaks; and while it is spoken, a weak line under the row linking to the
  translators' guide: the wording may be off, and a native speaker is the
  review it needs.
- **One language, no Language row.** There would be nothing to pick.

## Reading display

The reading panel shows what the meter's own display shows, with its mode,
range and flags, and under it the buttons that press the meter's keys
([Reading display](gui-reference.md#reading-display),
[Remote control](gui-reference.md#remote-control)).

![The controls under the reading, in order: the meter's keys every mode has, the keys only some modes offer, then a rule and the app's own Scale and Alarm](sketches/reading-controls.svg)

**The meter's own digits.** The reading is the meter's display string in
monospace at a fixed width, so digits and a minus sign coming and going never
shift it (`format_display_raw` in `display/text.rs`). Its unit keeps the width
of the longest one shown in the mode: what stands beside the reading, and the
big meter's size, change once, when a longer unit first shows, not at each
step between mV and V, and a reading that never changes its unit stays compact
(`display/mod.rs`).

**Data outranks chrome.** Near the reading, headings and labels take the weak
text colour, a control lines up on the edge its neighbours use, a row says no
word twice, and a heading adds no gap of its own: emphasis and stray spacing
pull the eye from the measurement.

**The mode stands right under the value, above the sub-values.** It says what
the number is, and up to fifteen rows between the two would part them. A
badge can wrap the mode line onto a second row, and the line then keeps that
row until the mode or the width changes: the sub-values move once, not each
time the badge comes and goes. The big meter's value changes size once in the
same way (`display/column.rs`).

**The mode line shrinks before it folds.** A second row takes height from what
is under it, and smaller text takes nothing away: the mode, the range and every
badge are still there to read. It folds once its text is the smallest that is
legible.

**Several sub-values stand in columns, at every size.** Two or more fill as
many columns as fit, a name at the left and digits right-aligned, where a
run-on line would shift each value whenever one before it changed length.
The columns are sized by the room a value may need, not by its text of the
moment: digits and signs move nothing, and a longer unit or time widens its
row once, for good (`display/column.rs`). A time stands by the name, in
the weak colour, as it qualifies the value rather than being one.

**A value that stops coming keeps its row.** It shows dashes, so the rows
under it hold still while someone reads them. The rows are forgotten with
the reading they belong to: another mode, HOLD, REL, MIN/MAX, COMP or a
recording (`app/held_reading.rs`). A lone sub-value just goes, having
nothing under it to hold in place.

**Many sub-values fold when they don't fit.** Fifteen rows push the
statistics and the graph away. Until the user chooses, all show where there is
room, else the first ones the meter sends. What fits is worked out from the
room the rows may need, never from the values of the moment, and with a margin
before they show again, so nothing flickers in and out (`app/pins.rs`).

**A choice of pins holds in every window.** The ticked values show and nothing
else: a set that changed with the window would be no choice. It is saved per
meter and mode, the values left out as well as the ones kept, as one mode name
can cover a comparison and MIN/MAX, and a choice made for one says nothing of
the other (`settings/meters.rs`).

**Unfolding is a look, not a setting.** It lasts for the session, and the
panels keep their forms while the column scrolls, so folding again puts
everything back. An over range or a failed comparison among the folded values
is named on their line: folding must not hide a warning. That is why the line
is not shared with the last values, where one coming up would have no room or
move what is under it. It keeps its size however large the reading is, as
nobody needs its buttons from afar.

**The pin belongs to the section, not to a value.** With nothing folded it
stands at the right edge, in line with **⊞** and the Specifications triangle,
and takes no line of its own. Beside **▾ more** it has its words, as that is
where the question of what stays comes up. Its list holds still while the
reading behind it changes size.

**A button promises a press.** The remote buttons mirror the meter's front
panel and send a raw press, so their labels and tooltips promise no more;
naming a destination is the readout dropdowns' job. A model whose key goes by
another name, or does more than the generic word says, shows that instead: an
AVG state can't be found behind a button that says MAX/MIN. A label names only
what the remote can send: SHIFT, not the printed SHIFT/SETUP, when no command
reaches the long press.

Smaller choices:

- **Only a working control looks like one.** The mode and range labels
  become dropdowns only where the meter can be switched and offers a choice;
  elsewhere they stay plain labels.
- **A key list is a list of presses.** A meter that lists function keys
  (ZOTEK) gets a **Meter keys** dropdown captioned as presses. Every pick
  presses, the marked key too, since a key can cycle within its function.
- **Keys that come and go sit after the ones that stay.** A key offered in
  some modes only follows SELECT and LIGHT, so a SELECT press that brings
  one in leaves SELECT where it was.
- **SCALE comes last.** Its badge follows the meter's own: it is the app's
  state, not the meter's, and among the reported flags it would be
  misattributed.

## Big meter

A session-only view for a bench display or a presentation: the reading fills
the window ([Big meter mode](gui-reference.md#big-meter-mode)).

**Big meter leaves the saved layout alone.** **⊞** and its key hide panels
for the session only: neither the mode they enter nor its window size is
kept, as a small readout window would cramp the next launch's full layout
(`App::track_layout` in `app/layout.rs`).

**In big meter, the reading's layout is whichever gives the biggest value.**
Value over mode line over sub-values, value │ mode with the sub-values under
both, or value │ sub-values │ mode: there is no width breakpoint
(`display/big.rs`). With all three side by side the sub-values come before
the mode: they are readings, the mode is a control, and it is still on the
value's own line.

**In big meter, all the sub-values show while the reading stays large.** The
limit is the reading's size with every row drawn, still larger than it is
beside the graph. A limit on what the rows cost it, as a share of its size
with a few, would fold, show and fold them again as a window grows
(`display/big.rs`).

**In big meter, the reading shrinks with the window, then its sub-values
scroll.** Shrinking alone would take them under the smallest readable text,
and cutting them off would hide some with no sign of it. So once they are that
small only they scroll: the reading, the mode line and the buttons are what a
glance is for, and stay. They stand beside the value or under it, whichever
has more of them in view. The scroll bar shows without a pointer, as the rows
can end at a whole one. Whether they scroll follows from the window and the
room their widest values take, never from the current ones, which would turn
it to and fro (`display/big.rs`). A lone sub-value has nothing to scroll and
shrinks on with the rest.

**Minimal mode has no controls for the sub-values.** It shows as little as it
can: the pinned ones, chosen in the other layouts. A folded value over range
is named by the button that leaves the mode, in small text whose room is
always kept: one that flickers must not resize the reading.

![The big meter's three forms: the value over the mode line over the sub-values, the sub-values under the value and the mode, and all three side by side](sketches/big-meter-forms.svg)

**With a window-sized reading, one line at most.** In big meter and minimal
mode a connection problem shows its title, with the steps in its hover text:
in place of a missing reading, or with one still on screen, which would
otherwise pass for live. It stands with the mode line, after it or under it,
or on a line of its own, whichever leaves the reading larger: that line costs
height, and there is often room by the mode. The room is kept once the title
has shown, so one that comes and goes resizes the reading once at most.

**On a phone, the reading stays on top as a small window of its own.** Off
until asked for, as leaving an app on a phone usually means being done with
it. It is the minimal mode with nothing to press, as the system takes every
touch there, and comes up for a live meter only: a paused reading over another
app would pass for live. The user can't correct its shape, so it follows what
is drawn: wide for a reading alone, taller with sub-values (`app/floating.rs`).

## Statistics

Minimum, maximum, mean and the rest, for the session, for what the graph
shows and for the span between the cursors
([Statistics](gui-reference.md#statistics); `app/stats_panel.rs`).

![The statistics table's shapes: a row per group, a column per group, the groups stacked, and a line of figures per group](sketches/statistics-shapes.svg)

**Statistics is one table that takes the shape its width allows.** Each
caption is written once over every group, so a figure is read across groups,
not hunted for in two blocks. Too narrow for that, the groups stand under each
other, and where a column is short of height a group takes lines of figures.
Both are harder to scan, and are there because every figure is: a small window
costs the arrangement, never the number.

**Statistics columns only widen until Reset.** They are as wide as the
widest figure since then, so a figure ticking from 9.99 to 10.00 never
moves a column or flips the table's shape.

Smaller choices:

- **Headers centre on their figures, spans and counts follow their edges.**
  A group's name or a statistic's caption is centred over its numbers and
  units, so a longer translation has room either side; the span ends on the
  numbers' edge and the count starts on the units', so the line under a
  group's name reads as part of the table rather than a caption beside it.
- **The cursors' figures are a group of the table, in their colour.** While
  Cursors is on, an A–B group follows Visible, so it moves nothing before
  it, and what is the group's alone is drawn in the cursor lines' colour, so
  it reads as one block.
- **Reset sits beside Session's name.** It starts Session's figures over and
  nothing else, so it stands by them in every shape, as a small ↺ that fits
  the line at any width the table takes.

## Scale

A transform the app applies to the reading, for a current clamp, a shunt or
a probe ([Scale](gui-reference.md#scale)). The meter knows nothing of it,
and the decisions below keep that plain.

**Scale is set apart from the meter's buttons.** A vertical rule separates
it, with Alarm, from them: they drive the meter, and Scale changes nothing on
it. Without the boundary it would suggest the meter knows the factor; a line
break serves when it wraps (`app/controls/remote.rs`).

**Applying a scale resets the graph.** The graph, statistics and integral no
longer describe the same quantity, so they restart. The recording carries on,
as it does on **Clear**.

Smaller choices:

- **Scale is always on screen.** While disconnected it keeps a line of its
  own, so an active scale can always be turned off.
- **Scale commits on Apply.** Apply or Enter commits, never a keystroke: a
  half-typed number would clear the graph and statistics on every character.

## Graph

The reading over time, with a toolbar that picks the time window, the series
and the overlays, and a minimap of the whole session
([Graph](gui-reference.md#graph)). A meter can send several values at once,
in different units, and most decisions here are about showing them together
without misleading.

![Left, one plot with the plotted series' axis on its left and the other units' axes sharing a column on its right; right, the alternative of one short lane per unit](sketches/graph-axes.svg)

**Each quantity gets its own axis.** A sub-value of another quantity is drawn
against a Y axis of its own on the right, up to a fixed number of them, as
more axes would squeeze the plot; a further one waits for one to be hidden
(`MAX_AXES` in `graph/plot_axes.rs`). Millivolts beside volts share an axis, in
one prefix. The right axes label the plotted unit's gridlines in round steps of
their own, stacked in one column, so they fit far narrower windows
(`graph/axes.rs`). Stacked lanes, one per unit, were the alternative: no false
crossings, but every lane shorter ([issue
#5](https://github.com/antoinecellerier/dmm-tools/issues/5)).

**Analysis stays on the plotted series.** Where lines of two units cross
means nothing, so the analysis tools and the minimap follow the series
**Plot:** picks. The hover keeps readings and heights apart: its tooltip
lists every series at a reading's time, and the crosshair's height is tagged
on each axis, against its scale, so no number leaves you guessing which it
is (`graph/hover.rs`).

**The chips are the key.** The selected **Plot:** chip and each **Show:** chip
carry their line's sample, so the control that hides a line is what names it,
and nothing is painted over the traces. A line keeps its colour and dash as
others come and go, until one the user picks needs its place
(`graph/choice.rs`). egui_plot's legend can't be that control: it loses its
show/hide state while the view is pinned every frame (`graph/key.rs`).

**A line picked has its past.** The graph records only the lines that have a
place, but a line switched on or plotted later is no different from one
recorded all along: it is filled in from the full readings kept for export.
That costs one pass at the click, where recording every sub-value a meter
sends would cost memory with each reading (`graph/past.rs`).

**A change of mode or quantity clears the graph, an auto-range step does
not.** The old and new scales are incompatible. An auto-range step (Ω→kΩ)
keeps the quantity, so the trace, the fixed Y range and the reference lines
are re-expressed in the new prefix: a sweep across a decade stays one trace,
and the axis reads in the unit the meter shows (`graph/ingest.rs`).

**The plotted series is never saved, the lines beside it are.** A scale or
plotted series restored silently at the next launch would corrupt readings or
plot a sub-value the user doesn't suspect; a plotted series lasts while the
meter sends it. A line left out loses no reading and is still on offer, so
which ones are drawn is kept per meter and mode, those left out included, as
the pins are (`settings/meters.rs`). Until the user picks, they are the first
the meter sends. The main reading's own line isn't kept: hidden, it would be
missing beside the next sub-value plotted.

Smaller choices:

![The graph toolbar's three rows, a narrow window where the time windows and the plotted series fold into lists while the other chips stay, and a low one where both groups of series share a row](sketches/graph-toolbar.svg)

- **The toolbar reads view, series, overlays.** The boxed **Plot:** and
  **Show:** groups get a row between the time window and the analysis
  toggles: inline, nothing told the controls apart (`graph/toolbar.rs`).
- **Pick-one chips fold, toggles stay.** Where the first row would wrap, its
  time windows become one list: they are a pick-one choice the keys also step
  through. **Plot:** folds the same way once its chips need a second line,
  into a button with the plotted line's sample. **Show:**, past a line of its
  own, keeps a chip for each line drawn, the graph's key and one tap from off,
  and lists them all behind a button, with what each reads and why some can't
  be drawn (`graph/series.rs`). In a low graph that row would be taken from the
  plot: both groups are a button each on one row, **Show:**'s with the samples
  of the lines drawn, which the list names. Overlays wrap, each with its field beside it:
  a menu hid their state or listed them twice. Rows that fit side by side stay
  apart, as chips under a finger would move with every toggle.
- **The graph holds still as units change.** Its chips and the columns of its
  axis labels keep the widest they have needed until the mode or the meter
  changes. An auto-range step then moves no edge, and flips no group between
  chips and a list (`graph/series.rs`). The cursors' readout keeps its room
  as one: its figures move as a cursor is dragged, the toolbar's rows don't.
- **A short plot takes round steps.** Decades are ten times apart, so a
  short plot's range can fall between two and show no value label. Where two
  decade lines can't carry readable labels the plot takes the right axes'
  round steps, fainter unlabelled lines between, and keeps that grid near
  the switch so a live trace's labels hold still (`graph/axes.rs`).
- **The histogram shares the plot's Y axis.** Each bar sits at the height of
  the readings it counts, so a second level or an outlier lines up with the
  stretch of trace that made it (`graph/histogram.rs`). The cursors' period
  is outlined as each bar's share of its own readings, not a count: a period
  shorter than the view would draw as a sliver, and one longer or apart from
  it would overflow.
- **A jump emphasises what is already drawn.** What a key lands on (a
  marker, a gap's edges, an overload band, a trigger's mark, a cursor) is
  drawn heavier, with a halo that closes in on it, then is as before: a
  readout or a pinned crosshair would add to the plot, and a message names
  a target without showing where it is. The movement is what finds it on a
  large plot, where a halo at rest is small; the emphasis is weight and
  outline, never colour alone, and a screen reader hears what it is
  (`graph/jump.rs`).
- **A jump is counted from where the user is, and stays there.** From the
  last landing while the view is where that jump left it, so a target too
  near the data's start to be centred on is still stepped past; otherwise
  from the newest reading in live mode and from the middle of the view. A
  landing never returns to live, where the view would walk off the target.
- **A jump goes only to what is drawn.** Triggers count while their marks
  show and cursors while they are on, so a key never lands on a place with
  nothing to emphasise; a stretch with no readings still open at the newest
  one has no edges yet, while an overload still running has its band. A key for a kind that is switched off does nothing, like
  the key that would draw it.
- **Two pairs of jump keys, the rest unbound.** `Shift` and an arrow for
  markers, the targets a user places, and `Ctrl` and an arrow for
  everything in time order. A key pair per kind would spend chords few
  users want; those actions wait in the editor.
- **Under a finger, readouts and menus go above it.** A touch has no hover,
  and the hand covers what a mouse pointer leaves in view, so the
  crosshair's readings, the histogram's and the long-press menu sit above
  the finger. A tap leaves the crosshair on its reading, which a lifted
  finger would otherwise take away; a mouse, having a hover, pins nothing
  (`graph/hover.rs`).

## Recording and export

The row that records readings, marks moments and writes or reads a file
([Recording](gui-reference.md#recording)).

- **Import… comes first.** Placed before Record, it leaves Record, Mark,
  Export…, Discard and the sample count together as the recording's
  controls. An import replaces the session, so it asks through Record's
  discard prompt.
- **Export… saves the graph when nothing is recorded.** The graph and a
  recording share one store, so a reading both hold is paid for once
  (`Recording` in `recording.rs`), and the samples on screen can be saved
  without Record.
- **The format is picked before the dialog.** The dialog returns a path but
  not the file type picked, and GTK keeps the name's extension when the
  filter changes (`ExportFormat` in `app/export.rs`).
- **Notes line up, and stay readable.** They start after the room a usual
  reading takes, HOLD and AUTO included, so marking one more moves none. A
  note short of room comes first: the readings then get only what they need
  (`app/recording_log/rows.rs`).

## Key bindings

Every action's keys can be changed, in an editor the help dialog turns into
([Changing shortcuts](gui-reference.md#changing-shortcuts);
`app/shortcuts/editor.rs`). This section is about that editor. How a key
reaches the app from another program, and how it stays the same key on
another keyboard layout, is in the [key bindings
design](keybindings-design.md).

**The shortcut editor is the help's other body.** Keys are looked up and
changed in one place: **Customize…** swaps the help's tables for the editor
in the same dialog, the help stays the read-only reference, and Settings'
**Shortcuts** row opens that dialog on the editor for whoever looks for keys
among the settings (#7).

**A key is set by pressing it, and applies at once.** A key can come with
no printed name, so nothing is typed; with no Save step, the press that was
just bound can be tried behind the dialog.

**A row's question is asked in place, a view's in a prompt.** A key that is
another action's is asked about under its row, in a warning-coloured frame;
the reset, which undoes the whole view, gets the discard's prompt. The
answer that changes nothing comes first.

Smaller choices:

- **Settings opens with the platform's key.** `Cmd+,` is the Mac's settings
  key and `Ctrl+,` many desktop apps', so the panel's key is the one users
  try first; as an action, it is listed in the help and can move.
- **A key's × is for the pointer.** A click on a key starts the wait for its
  replacement, so Delete then is a key to use; the × removes it, outside the
  Tab order, and Delete on a focused key stays the keyboard's way.
- **"No key" is written out.** A dash in a key column reads as the dash key,
  so the words stand there, in the weak colour and not in the key face.
- **Reset shortcuts… shows only while a key is changed.** In the title row
  of the help and of the editor, seen without scrolling; with every key a
  default it would do nothing.
- **The graph's keys are two lists.** The keys that move the view and the
  keys that switch an overlay are listed apart, in the help and in the
  editor, so that neither list outgrows a glance as actions are added.
- **Columns are split where the tallest is shortest.** The lists keep their
  order and go into columns whole, a short one under the neighbour with
  room for it: left over a long one, it made that column scroll beside
  empty space (`column_sections` in `app/shortcuts/help.rs`).
- **The editor's groups take columns as the help's tables do.** The fewest
  whole-group columns that fit, chosen from the list at rest: a line opening
  under a row being edited scrolls its column and moves nothing sideways.

## Accessibility

What the app does for a user who can't tell its colours apart, reads it
through a screen reader or works it from the keyboard
([Accessibility](gui-reference.md#accessibility)). Contrast has the next
section.

**Never colour alone.** Flag badges are bold, the status dot has its text, two
bars stand in its place while paused and a ring when no meter is attached to an
imported session, a toast carries a glyph, overlay traces differ by dash pattern, and
with a right axis the plot key and every tick name their unit. **Graph lines:
Solid** gives up the dash patterns for those who don't need them, on data lines
only: the mean, reference, envelope, cursor, marker and data-loss lines keep
theirs, which are what tell them from data and from each other.

**Readings are paced.** A screen reader speaks the live reading each time
it changes, and Narrator cuts itself off to do so, so a new value waits out
the **Screen reader updates** interval; a new mode or the connection state is
news the user acts on and is spoken at once (`Announcer` in `a11y.rs`).

**Speech follows the pins, not the window.** Fifteen sub-values take longer
to say than the usual interval, so only the pinned ones are said with the
reading, or the first few until the user pins some. A set that grew with the
window would change what is heard for a reason the listener can't see. An
unpinned value over range is said by name while it lasts, as the fold line
names it. The other rows drawn are items to read one by one, so no value is
read twice and none is out of reach (`app/pins.rs`).

Smaller choices:

- **A row read on its own is paced too.** A screen reader starts over on the
  item its cursor is on whenever the text changes, and at the meter's rate
  would never get to the value (`speak_item` in `a11y.rs`).
- **A tick is heard before what it changes.** Pinning a value holds the
  reading back a whole interval, or the new sentence would cut off the word
  that says the value is ticked (`hold_reading` in `a11y.rs`).
- **The focus-only reading is no live region.** With **Only while the
  reading has focus** on, a screen reader reads the item its cursor is on
  again whenever its text changes, so the paced text alone speaks the
  reading there; a live region on top would have each change read twice
  (`AnnouncePolicy` in `a11y.rs`).
- **Focus comes back from a view that closes.** The help and Settings closed
  by its key give the focus back to what had it when they opened, or to
  their button: egui drops the focus with a widget no longer drawn, and the
  next Tab would start over at the top bar (`App::return_settings_focus` in
  `app/settings_focus.rs`).
- **Settings has a way out where its rows end.** The gear alone closed it, and
  a screen reader's user at the last row had the whole panel between them and
  the gear (#45). **Close settings** has a line of its own under the rows, or
  is the last of them where the window is too short to spare one
  (`CLOSE_PINNED_MIN_ROWS` in `app/controls/settings_panel.rs`). On its line,
  "Scroll for more settings" shows while rows are hidden: the scroller only
  fades what it cuts, so a fold between two rows looked like the panel's end.
- **11 pt floor.** No text is drawn smaller, egui's small style included
  (`SMALL_TEXT_SIZE` in `app/appearance.rs`).

## Colour and contrast

A look is a preset in a light or a dark mode, or a named theme, with any
colour the user changes on top ([Color
customization](gui-reference.md#color-customization); `theme/`).

**WCAG 2.1 AA in every preset and built-in theme.** Text clears 4.5:1 and
graphical elements 3:1 in both modes, checked by tests in `theme/`. A shared
theme file is its author's, held only to 3:1 for text on the background and
the frame and for button captions, so the chips that switch it off stay
readable.

**A named theme fixes its mode.** Midnight has no light form worth having, so
a theme is one palette in one mode, beside Dark, Light and System rather than
layered on them. It is an override set on a preset, in the colour fields
`settings.json` takes, so a file needs only what it changes (`theme/named.rs`).

**Related colours move together.** A follower keeps its OKLCH offset from its
anchor, so a tinted frame stays a step off a new background in its hue, and
moves only its lightness to stay over its floor (`theme/links.rs`). A surface
never moves for what is drawn on it; the text warns instead. Accent, status
and the other graph colours, whose hues mean something, follow nothing;
graph colours too close to tell apart are flagged (`distinct_floor` in the
same file).

Smaller choices:

- **Secondary text has its own colour.** egui's 60% dimming falls under
  4.5:1, so secondary text takes a per-preset colour clearing it on the
  panel, the frame fill and the text-edit background. A user's own pick is
  theirs to keep above it.
- **Dark text is lifted.** Dark primary text is brighter than egui's: beside
  egui's no dimmer tone clears 4.5:1, and ours keeps two distinct tiers
  (ratios beside `PRESET_DEFAULT` in `theme/presets.rs`).
- **The stock presets stay egui's own.** Text and Accent reach egui's own
  painting only once customized, and only High Contrast pins Border (3:1),
  so the presets follow egui's defaults as egui changes them.
