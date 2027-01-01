# Layout engine design

How a window decides what to draw where. What the user sees, and why a panel
folds the way it does, is in the [UX design](ux-design.md); this is about the
machinery that carries those decisions out. It is the crate
`crates/dmm-layout`, which knows nothing of egui or meters.

A surface does not draw itself. It returns a description: a small tree of what
it is made of and of the ways it can be shown, best first. The window's
description is its surfaces' put together. The engine measures the tree, makes
every choice in it for the room there is, and lists what goes where. Then that
is drawn.

```rust
fn reading_line(&self) -> Node {
    choice("reading line", forms![
        form("beside", row![self.value(), self.mode()]),
        form("under", column![self.value(), self.mode()]),
    ])
    .rank(Rank::ReadingLine)
}
```

Nothing here says at which width the mode moves under the value, what else
gives way before it does, or how the change is kept from flickering. That is
the engine's part:

![A choice between the value and the mode in a row and the two in a column goes through the engine, which measures, chooses and places: a wide window gets the row, a narrow one the column](sketches/layout-passes.svg)

## Principles

**Everything is measured before anything is drawn.** egui lays out as it
draws, so a panel that wants to know what is below it has to guess, remember
the last frame or draw twice. The engine measures and places everything first,
and only then is it drawn, so a layout is right on the first frame it is shown.

**A surface says what it can be, the engine which.** The order of the forms,
the smallest text and what may be cut are judgements about content, and stay
with it. Which one is shown depends on everything that shares the room, so it
is the engine that decides, for all of them at once.

**Data goes last.** What gives way first is set by rank, whatever the order in
the window and however deep in the tree. A choice gets a better form only once
every more important one it shares the room with has its best, or the best
there is for that width. It never takes height that a more important one was
refused.

**What ticks moves nothing.** Room is held by what a thing has needed, not by
what it holds now: digits, units and badges come and go inside it. It is let
go when the mode or the meter changes, never because a value got shorter. A
width is held for any window, as a unit needs the same room in all of them,
and the height of lines for the width they had.

**A form changes once.** Between two forms there is a band in which either
stays: a better one comes back only with height to spare. Width has such a band
too, where a place has just widened. Solving the same window twice gives the
same layout, so nothing flips by itself.

![Two forms over the height of their place: the better one stays until it no longer fits, the lower one until the better fits with height to spare, and in the band between the two either stays](sketches/form-band.svg)

**What comes and goes costs a form once.** A badge that makes a part higher can
cost another part its form. The height is held from then on, so the form does
not come back when the badge goes, only to be lost to the next one. Another mode
or meter is laid out as if it were the first.

![A badge over time: it makes A higher and B changes to its lower form; the badge goes, its room is held and B stays; it is back and nothing moves; in another mode the room is let go and B has its better form again](sketches/held-room.svg)

**The same input gives the same picture on every device.** The engine sees
points, not platforms. A phone and a narrow window are the same case.

## The vocabulary

A `Node` is one of these; `tree.rs` has the exact rules.

| Node | What it says |
|---|---|
| `leaf` | something that is drawn: a text, a button, the graph |
| `row`, `column` | things beside or under each other, and which grow or give way |
| `wrap`, `wrap_led` | things on as many lines as they take, each with what separates it from the one before; the last can have the rest of its line, and so stand at the end of it |
| `flow` | rows of aligned cells, in as few rows as the width allows columns |
| `table` | rows of cells on the same columns, each as wide as what is in it |
| `choice` | the ways to show one thing, best first |
| `by_width` | the same where only the width matters: the first that fits it |
| `fit_width` | text that shrinks before anything else is changed |
| `fill` | text as large as the place allows, over several arrangements, and then the most of what scrolls in view |
| `scroll`, `page` | a part, or the whole, that scrolls once it can't be whole |

![Five nodes in a wide and in a narrow place: one part of a row grows, a wrap breaks into more lines, a flow has fewer columns that stay aligned, a table keeps its width, and a fill puts its texts under each other to keep them large](sketches/node-kinds.svg)

And these are said of a node:

| Said | Meaning |
|---|---|
| `hold` | its room only grows: the width of a text or a row of them, the height of a `wrap` or a `column` |
| `epoch` | what the held room below belongs to, such as the meter and its mode |
| `room_for` | the room of another text is kept from the start |
| `weighed_as` | the choices go by the height of something else in its stead |
| `within` | something is drawn round it, or it is a part of something |

**A length is points or a part of the text size.** `em` follows the size in
force and stops at a floor, which is how a label is a part of the reading's
size and never under the smallest legible one.

**A stand-in is for what the user did.** Unfolding a list or a notice that
shows for a moment must not cost another panel its form, so `weighed_as`
counts it as folded or absent, and the column scrolls.

**A held column is drawn as high as it is.** Only the choices count it as the
highest it has been, so it leaves no gap under it and still costs no form twice.

**A name is the same thing everywhere.** Forms, held room and places go by
names given in the tree. One name in two forms of something is one choice, so
folding a panel does not reset what is in it.

## Choices

A place is a part with a size of its own, which its choices have to share: a
column of the window, or a panel with a dragged height. The choices of one place
have no say in those of another.

**A place is decided as a whole.** Every way its choices can be, together, is
weighed as a layout of its own, and the best that fits is taken: the one with
the best form for the most important choice, then for the next. A choice that
only some forms of another have never counts before that one, whatever its rank:
how good it is says nothing while it is hidden.

**Refused room is not passed on.** Once a choice is refused a form for want of
height, those after it are as low as they can be, even where a better form of
theirs would fit. A form that is too wide is no such refusal: no height would
make it fit.

![A place at three heights, where A matters more than B: at 80 A's better form is too high, and B's is refused although it would fit; at 100 A has its better form; at 110 both have](sketches/choices-by-rank.svg)

**An example.** A column 720 points high has a reading with many sub-values,
its statistics and the graph. Each line is a choice, the most important first.
The form it has is in brackets, and after each form stands what the whole column
would need with it, the other choices being as they are:

```text
in 446 x 720: [all] 446 x 667 folded 446 x 613
in 446 x 720: full 446 x 723 [short] 446 x 667
in 446 x 720: transposed 471 x 689 columns 446 x 746 stacked 446 x 846 [lines] 446 x 667
```

The sub-values all fit with the rest at its lowest, so they show. The reading
in full is then 3 points too high, and has its short form; the first form of
the statistics is too wide, the next two too high. At 740 the reading is in
full as well. At 660 the sub-values fold:

```text
in 446 x 660: all 446 x 667 [folded] 446 x 613
in 446 x 660: full 446 x 630 [short] 446 x 613
in 446 x 660: transposed 471 x 635 columns 446 x 692 stacked 446 x 792 [lines] 446 x 613
```

The reading in full would now fit, but it stays short: that room was refused to
what matters more.

**A place has few choices.** The ways multiply with each one, so a part with
many forms of its own is better a place of its own: a column, or a panel with a
size. Past a limit far above what the app has, the least important choices keep
their narrowest form, and the smallest window is still one that fits.

**What grows is left its comfort.** A part that grows, such as the graph, has a
least, the height it can still be used at, and a comfort, the height the others
leave it before they take better forms. With a least of 100 and a comfort of
200, say, they have better forms only while it is left 200. Where even their
lowest forms leave it less, they all have those, as a better one would take from
what is short already.

**Some choices add no line.** Some things are worth showing only where there is
room anyway, such as the cable's name in the top bar. Such a choice, marked
`adds_no_line`, takes a better form only where nothing gets higher by it. It is
made after all the others, whatever its rank. So it can show in a narrow window
and not in a wider one, once the line has broken without it:

![An extra after A, B and C in three widths: in a wide place it stands on their line, in a narrower one it is left out as it would add a line, and in one narrower still C is on a second line anyway and it stands beside it](sketches/adds-no-line.svg)

**What can give way does so before a page scrolls.** A part can be asked for at
a size, such as a panel's dragged height, with a least it goes down to. The
page counts it at that least before it scrolls, and the choices at the size
asked for: a better form elsewhere is not to be paid for by it.

**What scrolls has no choices in it.** What is around a `scroll` counts only
the lines it always shows, and a form chosen inside would have no height to go
by. A `page` is the whole of its place and can have them. A scrolling part
takes the height that is left over, up to its content's and before anything
else that grows, from inside a row too: the values can scroll while the button
beside them stays.

**The smallest window is asked of the engine.** `least` is what the tree needs
at its cheapest with the room held in it, so it follows every change to a
surface by itself, and not a value that gets shorter.

## Writing a surface

A surface is a method that returns a `Node` and reads as a list of what is on
screen. What it takes to get there (looking up a message, a colour, a font, an
id) is behind the words it is written in, which are in
`crates/dmm-gui/src/layout/build.rs`.

```rust
fn bar(&self, ui: &Ui) -> Node {
    let cx = &self.cx(ui);
    row![
        cx.text(self.bar_meter_name()).strong(),
        self.connected().then(|| self.command(cx, Command::Pause)),
        cx.link(said!(cx, "top-bar-project-link"), PROJECT_URL),
        filler(),
        cx.glyph(said!(cx, "top-bar-settings")).does(App::open_settings),
    ]
    .gap(cx.gap())
}
```

**A list takes whatever can stand in it.** `row!`, `column!` and `wrap!` take a
text, a button, a node, one that may not be there (an `Option`) and several (a
`Vec`), with nothing to convert. `parts!` is such a list on its own, to put
into another, and `forms!` the same for a choice's forms. `filler()` takes the
room that is left, so what follows it stands at the end.

**The context has what every part needs.** `Cx` holds the language, the theme
and the sizes in force. `cx.text`, `cx.small` and `cx.note` are the window's
three kinds of words, and `cx.gap()` its spacing: a surface names what a text
is, not its size and colour.

**A table is a list of its lines.** A `line` is what a screen reader says of it
and its `cells!`, each in the next column, which starts where it does; one can
be told to end with it, or to stand over the middle of several. A column is as
wide as its widest cell. A heading or a note that is not to widen it is
`loose`: it reaches into what room its own row has, and moves the columns after
it only where that is not enough. The cells of a line stand on one baseline,
each by the text it starts with; one with lines of its own, such as a `wrap`,
has none and stands on its bottom edge. The shapes of the statistics in
`app/stats_panel.rs` are all written this way.

**A control is its message.** `said!` looks up a message with its hover and its
spoken name, and `cx.button`, `cx.chip`, `cx.glyph` or `cx.link` makes the
control of it. Its id is the message's, unless several share one, which are
`named` apart.

**A surface says where an action stands, not what it is.** What a button and a
key both do is in `app/commands.rs` for the top bar and `graph/tools.rs` for
the graph's tools: the words, whether it is on and what it does. Its key is a
row of `app/shortcuts/table.rs`. A new action is a variant there, and the
compiler asks for the rest.

**The reading has a scale.** Its texts and gaps are parts of the value's size,
all in `display/scale.rs`. A panel's figures and its small print have one size
each, in `app/appearance.rs`.

## Pieces

The GUI's side is `crates/dmm-gui/src/layout/`: what a leaf is there, and how a
layout is drawn with egui.

**What has nothing to choose stays out.** The engine lays out the top bar, the
notices, the panels with their rows of buttons, the big meter, the graph's
toolbar, and the shortcut help with its editor. egui lays out the settings and
What's New, which are one list that scrolls, and the menus, lists, colour
picker and toasts, which are as large as what is in them. The rows of the
recording's log and the inside of the plot place themselves, by what is in view.

**A piece measures and draws itself.** It implements `Draw`: a text, a button,
or anything with code of its own to paint, such as the graph. The two have to
agree, and in tests every piece drawn is compared with what it measured.

**A piece owns what it shows.** The tree is built from the app, and then drawn
with the app free to change, so a click is handled by the piece that was
clicked and needs no list of actions to go through afterwards.

**A name is an id.** What can have the focus or scrolls takes its egui id from
its name alone. egui counts what was drawn before a widget, and that changes
with the form of anything above it, which would lose the focus.

**Groups are pieces too.** What stands `within` one is drawn in the same ui
right after it: a landmark for screen readers, or a frame. A panel stands
within one of its own, so that what comes and goes in it leaves the egui ids of
the texts in the others alone. A group a screen reader hears as one, such as the
reading or a line of a table, silences the texts in it by itself.

**A piece can lay out its own inside.** A solved place is a rectangle, and
what is in it is the piece's own affair. The columns stand in a row, each a
piece that solves a page of its own: they share the window's width and nothing
else. The graph is one piece as well: its plot, minimap and histogram line up
by their axes, whose labels are known once they are drawn.

**A dialog asks for its place first.** egui centres a modal by the size it had
in the last frame. The shortcut help and its editor are laid out for the whole
window instead, between two fillers, and the modal opened where that puts them
(`place_of`). They are whole in one, two or three columns, or scroll: the forms
of one choice, which goes by the window and what is listed, as nothing in them
changes by itself (`app/shortcuts/help.rs`).

**Rows that egui lays out are drawn before their height is known.** The shortcut
editor's wrap their keys and open questions under them. Each group is a piece as
high as it was last drawn, and a frame in which that changes is drawn again
before it is shown. The columns go by the heights at rest (`weighed_as`), so a
question scrolls its column and moves nothing sideways
(`app/shortcuts/editor.rs`).

**Scrolling is drawn in one place.** Every part that scrolls brings the control
that gets the focus into view, and a piece given to `scrolled_by` can draw it
another way, with a bar or keys of its own.

## Why it can be trusted

**Lengths are whole numbers inside.** They count a small part of a point, and
are rounded once, as they come in. A place that was found to fit is exactly as
large when it is given out, with no tolerance to choose.

**One promise, checked at every node.** A node that gets the room it measured
gives each of its parts the room that part measured. So where the whole fits,
everything in it does. It is checked as things are placed (`Layout::fault`), so
a mistake names the node rather than only showing up as two texts drawn over
each other: a test fails on it, and the app logs a warning. A release build
checks only what is drawn, which costs nothing.

**Choices settle.** What is on screen is one of the ways, and is left only for
one that comes before it in the order, or that is lower where neither fits. No
two are each better than the other, so the next frame with the same content is
the same.

**Tested on every small tree.** What is true of all trees two kinds deep is
true of the kinds two by two. `tests/small.rs` goes through some of them each
time, and through all when asked, as after a change to the engine.
`tests/random.rs` makes larger ones, and `tests/kinds.rs` says what each kind
does on the smallest tree that shows it. Trees with clones in them are compared
with the same ones made without. They found faults no window had shown
yet. What is promised of the meter's window, such as which part gives way first
or that a resize by a point changes nothing twice, is tested in dmm-gui on the
window itself, in `app/layout/tests.rs`, `app/pins/tests.rs` and
`display/tests.rs`.

## Changing a window

**Another form.** Give the choice one more `form`, in its place from best to
last. One that has nothing to show this time is left out of the list: an empty
one always fits, so the forms after it would never be taken, and a debug build
stops at it. The last is
the one a window too small for anything gets, so it takes the least; the others
need not get smaller one by one. A lower last form does not wait for the
smallest window: every window that can't leave the graph its comfort takes it,
and the height it saves can go to a better form of a part that ranks higher.
Try the heights in between. What only some windows have room for is a choice
that `adds_no_line`.

**Something that comes and goes.** A badge or a warning goes into the `wrap` or
the row it is read with. A row of texts or a `wrap` that is held keeps its
room. Where that room should be there from the start, as for a longer number,
it is `room_for` the longest.

**Something only where there is room anyway.** At the end of a line, such as a
unit or a cable's name: a choice between it and `nothing()` that
`adds_no_line`. No text shrinks for it either. Of two in one place the one of
the lower `rank` gets the room, and of two with the same rank the first in the
tree.

**What to hold.** What changes while readings tick, and would move or resize
something else each time: a figure, its unit, a badge that comes and goes. Not
what only the user changes. The name is for one thing: where two forms of a
choice break the same words another way, each holds its own, or one would be
counted as high as the other: a debug build stops at it.

**What belongs in an epoch.** What makes it another reading: the meter, the mode
and whether there are sub-values. Not a range or a badge, or the room would be
let go each time it changes. What only the user changes and takes room in a held
part (the language, an alarm, a row of the specifications) is in the list
`show_window` gives to `room_is_for`, which lets all the room go at once.

**Why a form is there.** `WHY=1 cargo test -p dmm-gui -- <test> --nocapture`
prints each choice a test lays out, in the order they are made, with the width
and height the whole place would need in each form, and the one it has in
brackets:

```text
in 520 x 300: transposed 559 x 47 [columns] 520 x 115 stacked 520 x 220
```

**Another panel.** It returns a `Node` and gets a place in the column's tree in
`app/layout.rs`. If it has forms it needs a `Rank` in `layout/mod.rs`: how soon
it gives way to the others. If its height is open it `grow`s, with the least it
can be used at and a `comfort`, the height the others leave it before they take
more themselves. The panel itself is a variant of `Panel` in `settings.rs`; add
it to the list of all of them in `settings/layouts.rs` too. The compiler asks
for its key and its names.

**Another button of the top bar.** A variant of `Command` in `app/commands.rs`,
for which the compiler asks what it says and its shortcut, and a place in
`app/top_bar.rs`. The shortcut is a variant of its own with a row in
`app/shortcuts/table.rs`, and `run_shortcut` in `app/shortcuts.rs` does what
both are for.

**Another tool of the graph.** A variant of `Tool` in `graph/tools.rs`, for which
the compiler asks what its chip says, whether it is on, what switches it and
its key, and a place in the row of `graph/toolbar.rs`. What it needs to know is
a field of `Graph`, which `graph/main_plot.rs` draws from. An export saves it in
`graph/view_state.rs`, and a value in the plotted unit follows a step of that in
`graph/ingest.rs`: a test fails for either that was left out.

Both take their words from `i18n/en-US/gui/`, and their key goes into the
[GUI reference](gui-reference.md#keyboard-shortcuts).

**Something new to draw.** A text, a button or a link is there already. Anything
else implements `Draw`, or is a `custom` piece where its size is known. In
what it measures, only what follows the text size grows with it; padding is
apart.

## Smaller choices

- **Text is measured once.** Widths grow with the text size and heights are
  whole pixels, so one measure of a text gives its room at every size. Digits
  are all as wide, so a value that changes needs no new one. Fitting never asks
  for sizes that are not drawn, whose glyphs would fill the atlas.
- **A clone is the same thing.** The parts of a reading stand in most of its
  arrangements. Build a part once and clone it into each: however many it is in,
  it is measured, and its sizes are worked out, once a frame.
- **Text sizes go in steps.** A window resized slowly would otherwise need a
  new size of every glyph each frame.
- **Another arrangement needs noticeably larger text.** Or, with text as large,
  noticeably more in view of a part that scrolls. Otherwise two that are about
  as good would take turns while a window is resized.
- **`by_width` keeps no form.** It goes by the width alone, which only the user
  changes, so nothing can flip and it can stand where a `choice` can't, in a
  `fill`.
- **A held height is for one width and one text size.** In others the same words
  break elsewhere, and nothing is worked out from one for another. A search for
  the text size tries the same ones each time, so it comes to the same one.
- **A width that stays has no band.** A place that keeps its width while the
  window changes, such as a column, takes a better form as soon as that is wide
  enough. Otherwise its forms would go by the sizes the window had before.
- **The lines of a held `wrap` have a band.** The top bar is as high as it
  takes, so what is under it moves with the lines. They go back to fewer only
  once the window is a little wider than those need.
- **What grows does not press its neighbours.** It asks a row for its least and
  takes what is left, so a column keeps the width it was dragged to.
- **A text that folds is laid out at each size tried.** How it folds can't be
  told from one measure.
- **Text shrinks before it folds or is cut.** `fit_width` goes by the whole
  text on one line; only at its smallest does it give way another way. Where a
  part has a way of its own to fit, `fitting` names what the size goes by.
- **No `choice` inside a `fill`.** Its arrangements are its choices. Two
  searches for one place would each need the other's answer.
