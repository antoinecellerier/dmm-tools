### The recording panel under the graph (assets/gui-wide-layout.webp): its
### Record, Stop and Discard buttons beside Import… and Export…, the count
### of samples recorded, the line saying what Export… saves while nothing
### is recorded, and the messages its buttons show when they are done; the
### dividers dragged to resize it and the reading panel; and the big meter
### toggle at the right end of the reading's buttons, which hides every
### panel but the reading.
###
### A sample is one reading the meter sent. The buttons sit in one row with
### Import… and Export…, so keep them short. $keys is a keyboard shortcut as
### this computer writes it, e.g. Ctrl+R or ⌘R.
### A message ending in -no-key is the one above it as shown when the user
### has left the action without a shortcut: the same sentence, with no key
### to name.

## The row of buttons under the graph, after Import….

# A button; ● is part of it.
recording-record = ● Record
    .hover = Start recording ({ $keys })
    .hover-no-key = Start recording
# The Record button while recording; ■ is part of it.
recording-stop = ■ Stop
    .hover = Stop recording ({ $keys })
    .hover-no-key = Stop recording
# A button: puts a numbered marker on the reading the meter shows now. The
# graph's menu has an entry of the same name; keep the two alike.
recording-mark = Mark
    .hover = Mark the reading on screen ({ $keys })
    .hover-no-key = Mark the reading on screen
# Shown after Export… once a recording has stopped. Export… is the button
# beside it, which saves the samples to a file.
recording-discard = Discard
    .hover = Discard the recording; "Export…" then saves samples from the graph
# After the buttons: $count is how many samples the recording holds. While
# it runs, followed by " | " and how long it has run, e.g. 152 samples | 12s.
recording-count =
    { $count ->
        [one] { $count } sample
       *[other] { $count } samples
    }
# After the recording's count and time, the whole line in a warning colour,
# once the recording holds as many samples as the Buffer size setting
# allows and takes no more.
recording-buffer-full = (buffer full)
# A small line under the buttons while nothing is recorded: Export… then
# saves the samples the graph holds, which a mode change restarts, where a
# recording keeps them. Export and Record are the buttons' names. $count is
# how many samples the graph holds.
recording-history-hint =
    { $count ->
        [one] No recording. "Export…" saves { $count } sample from the graph. "Record" captures across mode changes.
       *[other] No recording. "Export…" saves { $count } samples from the graph. "Record" captures across mode changes.
    }

## Messages that show for a few seconds at the top right.

# After Discard, when the graph holds none of the recording's samples.
recording-discarded = Recording discarded
# After Discard, when the graph still holds samples. Export… is the button
# that saves them. $count is how many it holds.
recording-discarded-graph-keeps =
    { $count ->
        [one] Recording discarded. "Export…" saves the graph's { $count } sample.
       *[other] Recording discarded. "Export…" saves the graph's { $count } samples.
    }
# After Copy in the graph's right-click menu. $digits is the reading as the
# meter showed it, with its unit, e.g. 1.6109 V, which is now on the clipboard.
recording-copied = Copied { $digits }

## The dividers dragged to resize the panels. Read by screen readers only:
## a divider has no text.

# Between the graph and the recording panel. Up and Down are the arrow
# keys.
recording-resize =
    .a11y = Resize recording panel (Up/Down to adjust)
# At the right edge of the reading panel, on a wide window. Left and Right
# are the arrow keys.
recording-reading-resize =
    .a11y = Resize reading panel (Left/Right to adjust)

## The big meter toggle: a ⊞ or ⊟ button at the right end of the reading's
## last row of buttons. Its hover is also what screen readers read.

recording-big-meter-on =
    .hover = Hide side panels and show the meter reading full-screen ({ $keys })
    .hover-no-key = Hide side panels and show the meter reading full-screen
# While the reading is full-screen with its buttons under it.
recording-big-meter-minimal =
    .hover = Show the reading alone, without its buttons ({ $keys })
    .hover-no-key = Show the reading alone, without its buttons
# While the reading alone is full-screen.
recording-big-meter-off =
    .hover = Return to the normal multi-panel layout ({ $keys })
    .hover-no-key = Return to the normal multi-panel layout
