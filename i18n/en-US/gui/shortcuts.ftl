### The shortcuts and gestures help, a dialog opened with ? or F1 or the ?
### button in the top bar (no screenshot in the docs): a title row, then
### four tables (General, Graph navigation (keys), Graph overlays (keys),
### Graph (mouse and touch)) and a note.
###
### Each table row has two columns: the keys or the gesture on the
### left, in a monospace font, and what they do on the right. The key
### column is written by the app as this computer spells the keys, e.g.
### Ctrl+O or ⌘O, and is not translated; these messages are the right-hand
### column, which wraps when the dialog is narrow. Then the message shown
### when Ctrl+T can't keep the window on top.

## The title row.

# The dialog's title.
shortcuts-title = Shortcuts & gestures
# The × button at the right end of the title row, which closes the dialog:
# its name for a screen reader.
shortcuts-close =
    .a11y = Close keyboard shortcuts

# The button left of the ×, which swaps the tables for the editor below,
# where the keys are changed. Not shown on a phone.
shortcuts-customize = Customize…
    .hover = Change which key does what

## The editor, in the same dialog once Customize… is clicked (no screenshot
## in the docs): a title row, one line of instruction, then a list of the
## actions in groups (General, Graph, Meter buttons). Each row is an action's
## name, as the tables above call it, then one small button per key it has,
## a + button that adds a key, and a ↺ button that puts the default keys
## back, shown only on a row that was changed. A key can be a "global key":
## one the system sends to the app while the user is working in another
## app's window; the others work only while this window has the focus. Under the list, a note and
## the Reset all button. $action is always the row's name, e.g. "Toggle
## recording", and $key a key as the tables write it, e.g. Ctrl+R or F13.

# The dialog's title while the editor shows.
shortcuts-edit-title = Customize shortcuts
# The button that returns to the tables.
shortcuts-edit-done = Done
    .hover = Back to the list of shortcuts
# Under the title: what the pointer does. × and + are the small buttons
# beside each key and after an action's keys; write them as they are.
shortcuts-edit-intro = Click a key to change it, × to remove it, + to add one.
# The second and third groups' headings: the keys that move the graph's
# view, then the keys that show or hide what is drawn over its line.
shortcuts-edit-graph-navigation = Graph navigation
shortcuts-edit-graph-overlays = Graph overlays
# Rows the tables above fold into one ("Shorter / longer time window",
# "Scroll view") or leave out (the key that opens this dialog).
shortcuts-edit-help = Open shortcuts & gestures
shortcuts-edit-graph-shorter = Shorter time window
shortcuts-edit-graph-longer = Longer time window
shortcuts-edit-graph-back = Scroll view back
shortcuts-edit-graph-forward = Scroll view forward
# One of an action's keys, a small button showing $key: what a screen
# reader says for it. Enter, Delete and Backspace are key names.
shortcuts-edit-key =
    .a11y = { $action }: { $key }. Press Enter to change, Delete or Backspace to remove
    .hover = Click, then press the key to use instead. Delete or Backspace removes it.
# The × joined to the right of each key's button: a click takes that key
# from the action.
shortcuts-edit-remove =
    .a11y = { $action }: remove { $key }
    .hover = Remove this key
# The + button at the end of an action's keys.
shortcuts-edit-add =
    .a11y = { $action }: add a key
    .hover = Add another key for this action
# The menu the + button opens on a system that has global keys: its two
# choices, with the hover of each. After either, the row waits for the key.
shortcuts-edit-add-key = Add a key
    .hover = A key that works while this window has the focus
shortcuts-edit-add-global = Add a global key…
    .hover = A key that works while another app has the focus
# The second choice's hover on a desktop that picks global keys itself
# (Wayland): the row waits for nothing, the desktop shows a dialog of its
# own in which the user chooses the key.
shortcuts-edit-add-desktop =
    .hover = A key that works while another app has the focus. The desktop asks which key to use.
# A key's button, as shortcuts-edit-key, for a global key, which shows a
# small globe before $key.
shortcuts-edit-global-key =
    .a11y = { $action }: { $key }, works while another app has the focus. Press Enter to change, Delete or Backspace to remove
    .hover = Works while another app has the focus. Click, then press the key to use instead. Delete or Backspace removes it.
# The same for a global key the desktop picked (Wayland): $key is that key,
# e.g. Super+Shift+E, or in the desktop's own words where the app can't read
# them, or shortcuts-key-desktop until it has said. The
# app cannot change this key itself; a click opens the desktop's own
# settings for the app's shortcuts.
shortcuts-edit-desktop-key =
    .a11y = { $action }: { $key }, works while another app has the focus. Press Enter to change it in the desktop's shortcut settings, Delete or Backspace to remove
    .hover = Works while another app has the focus. Click to change it in the desktop's shortcut settings. Delete or Backspace removes it.
# The same on a desktop that has no such settings to open, or for a key the
# desktop has not assigned: a click makes the desktop show its dialog again.
shortcuts-edit-desktop-key-ask =
    .a11y = { $action }: { $key }, works while another app has the focus. Press Enter to have the desktop ask for the key again, Delete or Backspace to remove
    .hover = Works while another app has the focus. Click to have the desktop ask for the key again. Delete or Backspace removes it.
# The ↺ button at the end of a changed row.
shortcuts-edit-reset =
    .a11y = { $action }: reset to the default keys
    .hover = Put this action's default keys back
# What a key's button, or the +, reads while the editor waits for the key
# to use. Keep it short: it is a button's caption.
shortcuts-edit-press = Press a key…
    .a11y = { $action }: press the key to use, Esc cancels
# Under the row while it waits. A mouse's side buttons are the two under
# the thumb. Esc is a key name.
shortcuts-edit-capture = Press the key or mouse side button to use. Esc cancels. If nothing happens, the system keeps that key for itself.
# The same while the row waits for a global key.
shortcuts-edit-capture-global = Press the key to use while another app has the focus. Esc cancels. If nothing happens, the system keeps that key for itself.
# Under the row, when the key pressed can't be anyone's shortcut. $key is
# the key pressed. Tab and Enter are key names.
shortcuts-edit-refused-tab = { $key } moves between controls and can't be a shortcut.
shortcuts-edit-refused-enter = { $key } presses the control that has the focus and can't be a shortcut.
# Copy, paste, undo and the like.
shortcuts-edit-refused-text = { $key } edits text in a field and can't be a shortcut.
shortcuts-edit-refused-zoom = { $key } is zoom and can't be reassigned.
shortcuts-edit-refused-close = { $key } closes this dialog or the window and can't be reassigned.
shortcuts-edit-refused-quit = { $key } quits the app and can't be reassigned.
shortcuts-edit-refused-minimize = { $key } minimises the window and can't be reassigned.
# A side button of the mouse pressed for a global key. $key is the button,
# e.g. Mouse back.
shortcuts-edit-refused-global = { $key } is a mouse button, and only a key can be a global key.
# Notes in a frame under a row that has a global key, shown for as long as
# they are true. $key is the global key. The first: the key works, and since
# it is one that types (a letter, Space, an arrow) no other app gets it any
# more. Ctrl and Alt are key names.
shortcuts-edit-global-typing = While this app runs, no other app receives { $key }: it can't be typed anywhere else. A key pressed with Ctrl or Alt, or a function key, avoids that.
# The second: another app has made the key its own global key first, so
# pressing it does nothing in this app, focused or not.
shortcuts-edit-global-taken = Another app already holds { $key } wherever the focus is, so this app does not receive it. Choose another key.
# The others: the system does not send the key to the app from elsewhere,
# and why. The key still works as an ordinary key of this window.
shortcuts-edit-global-no-key = This keyboard has no { $key } key the system can hold, so it only works while this window has the focus.
shortcuts-edit-global-failed = The system no longer holds { $key }, so it only works while this window has the focus.
shortcuts-edit-global-unsupported = This system gives apps no global keys, so { $key } only works while this window has the focus.
# On a desktop that decides about global keys itself (Wayland): it was asked
# for the key and has not answered yet. It usually shows the user a dialog
# of its own, which lists the keys the app asks for.
shortcuts-edit-global-pending = Waiting for the desktop to confirm { $key }. It may show a dialog of its own, where it can also be given another key.
# The desktop, or the user in its dialog, gave the action another key than
# the one pressed here. $key is the key that was asked for and $granted the
# key that works, e.g. Ctrl+Alt+T, or in the desktop's own words where the
# app can't read them; the key's button shows $granted.
shortcuts-edit-global-granted-as = { $key } was asked for, and the desktop assigned { $granted } instead. The desktop's keyboard settings can change it.
# The desktop's dialog was dismissed, or the key was left out in it.
shortcuts-edit-global-denied = The desktop did not grant { $key } as a global key, so it only works while this window has the focus. To ask again, remove it and add it again.
# The same notes for a global key the desktop picks, which has no key to
# name here. The first: the desktop was asked and has not answered.
shortcuts-edit-desktop-pending = Waiting for the desktop, which shows a dialog of its own to choose the key in.
# Its dialog was dismissed, or the action was given no key in it.
shortcuts-edit-desktop-denied = The desktop assigned no key to this action. Click the key to have it ask again.
shortcuts-edit-desktop-failed = The desktop no longer answers, so this action has no global key.
# The settings ask for a key the desktop picks, and this system has global
# keys but no desktop that picks them: the user chooses the key in this
# dialog instead.
shortcuts-edit-desktop-needs-key = On this system a global key is chosen here: click the key, then press the one to use.
shortcuts-edit-desktop-unsupported = This system gives apps no global keys, so this one does nothing here.
# A message that pops up briefly after a global key was removed on a desktop
# that picks global keys itself (Wayland): the app has let go of the key,
# but the desktop keeps a list of its own that the app cannot change.
shortcuts-edit-global-left = The desktop may still list the removed global key in its own settings: remove it there as well.
# A message that pops up briefly when the desktop's own dialog for a new
# global key was cancelled, or closed without a key for it (Wayland): the
# app takes the key off the action again. $action is the action's name,
# e.g. "Toggle recording".
shortcuts-edit-desktop-turned-down = The desktop assigned no key to “{ $action }”, so its global key was removed.
# Under the row, when the key pressed is another action's: $action is that
# other action's name. A question in a frame, with two buttons under it:
# first the one that changes nothing, then Replace; keep its name the same
# as shortcuts-edit-replace.
shortcuts-edit-conflict = { $key } is the key for “{ $action }”. Replace takes it from there.
shortcuts-edit-replace = Replace
shortcuts-edit-cancel = Cancel
# The third group's heading, for the buttons on the meter itself. $model is
# the meter's name, e.g. UNI-T UT61E+.
shortcuts-edit-meter = Meter buttons — { $model }
# The same heading while no meter is connected or picked.
shortcuts-edit-meter-any = Meter buttons
# Small grey text under that heading. Device is the setting where the
# meter's model is picked: write it as settings-device does.
shortcuts-edit-meter-caption = The buttons of this meter. Keys set for other models are kept.
shortcuts-edit-meter-any-caption = Connect a meter, or pick one in Device, to list the keys of that model too.
# A list under the groups that opens when clicked: keys saved for buttons
# the meter above does not have.
shortcuts-edit-others = Keys saved for other meters
# The button on each of its rows. $button is the button's name in the
# settings file, a lower-case word such as hold or select2.
shortcuts-edit-others-remove = Remove
    .a11y = Remove the keys saved for { $button }
# Small grey text under the list. Ctrl is a key name.
shortcuts-edit-note = A key without Ctrl types into a note field instead while you are writing one.
# A button in the title row of this dialog, on the tables and on the
# editor, shown while any action's keys are not the defaults. The … says
# that a question follows. .short is the caption where the row has no room
# for the whole one.
shortcuts-reset = Reset shortcuts…
    .short = Reset…
    .hover = Put every action's default keys back. Asks first.
# The prompt that button opens before anything changes: its title, its
# text, and its two buttons, first the one that changes nothing, which has
# the focus, then the one that goes ahead. Name the two differently from the
# button above and from each other.
shortcuts-reset-heading = Put every shortcut back to its default?
shortcuts-reset-text = The keys you set are lost.
shortcuts-reset-keep = Keep my keys
shortcuts-reset-confirm = Reset every shortcut
# The message that confirms it was done.
shortcuts-reset-done = Shortcuts are back to their defaults
# The same where a global key went with them on a desktop that picks global
# keys itself (Wayland), which keeps a list of its own.
shortcuts-reset-done-desktop = Shortcuts are back to their defaults. The desktop may still list the global keys in its own settings: remove them there as well.

# In a table's key column, for an action the user left without a key. Words,
# and in brackets: a dash or any other sign there reads as the name of a key.
shortcuts-no-key = (no key)
# A button's hover with the keys that do the same: $text is the hover's
# sentence, e.g. Start recording, and $keys the keys as this computer writes
# them, e.g. Ctrl+R or ⌘R, or two as [ / ].
shortcuts-key-hint = { $text } ({ $keys })

## The General table: the app's own shortcuts, shown in the left column of
## the dialog when it is wide.

# The table's heading.
shortcuts-general = General
# Ctrl+O: connects to the meter, or disconnects while connected.
shortcuts-connect = Connect / Disconnect
# Space: pauses reading the meter, or resumes while paused.
shortcuts-pause = Pause / Resume
# Ctrl+L: clears the graph and the Statistics panel.
shortcuts-clear = Clear graph & statistics
# Ctrl+R: starts or stops recording.
shortcuts-record = Toggle recording
# Ctrl+E: opens the dialog that saves the recording as a CSV file.
shortcuts-export = Export CSV…
# The next four have no key until the user gives them one, and are listed
# here once they have: each opens the same dialog for another file, as the
# entries of the menu on the Export… button's arrow do (export-json and the
# messages after it). JSON and CSV are the file types' names.
shortcuts-export-json = Export JSON…
shortcuts-export-replay = Export replay…
# Only the readings the user put a marker on.
shortcuts-export-marked-csv = Export marked readings, CSV…
shortcuts-export-marked-json = Export marked readings, JSON…
# Ctrl+I: opens the dialog that picks a file to open.
shortcuts-import = Import a file…
# N: puts a numbered marker on the reading the meter shows now.
shortcuts-add-marker = Add a marker at the reading on screen
# Ctrl+N: the same, then puts the caret in the marker's note.
shortcuts-add-marker-note = Add a marker and write its note
# Ctrl+B: steps the big meter (the reading drawn large) through off, full
# window and a minimal strip.
shortcuts-big-meter = Cycle big meter (off / full / minimal)
# Ctrl+, (⌘, on macOS): opens the settings panel under the top bar, or
# closes it.
shortcuts-settings = Show or hide settings
# Ctrl+T: keeps the window above other windows, or stops doing so.
shortcuts-always-on-top = Toggle always on top
# The same row on Wayland, where the window can't do it and the row is
# greyed. Keep the part after the colon the same as
# settings-always-on-top.wayland and shortcuts-always-on-top-toast.
shortcuts-always-on-top-wayland = Always on top: not available on Wayland — right-click the title bar to keep the window above others
# Ctrl+D: hides or shows the window's title bar and border.
shortcuts-decorations = Toggle window decorations
# F11 (Ctrl+⌘+F on macOS): fills the screen with the window, or returns.
shortcuts-fullscreen = Toggle fullscreen
# ⌘M, on macOS only: minimises the window.
shortcuts-minimize = Minimise window
# Ctrl+Plus/Minus: makes everything in the window larger or smaller.
shortcuts-zoom = Zoom in / out
# Ctrl+0: returns everything to its normal size.
shortcuts-zoom-reset = Reset zoom to 100%
# Esc or Ctrl+W: closes this dialog.
shortcuts-close-help = Close this help
# Ctrl+Q or Ctrl+W: closes the app.
shortcuts-quit = Quit
# After the app's own rows, one for each button of the meter the user gave
# a key to, in the editor below: the key presses that button, as a click on it
# under the reading does. $button is the button's name as the meter prints
# it (HOLD, MAX/MIN, Hz/%), never translated; the × that leaves a mode is
# named after its button, e.g. REL ×.
shortcuts-meter-press = Press { $button } on the meter

## The two tables of keys that act on the graph, while no button or field
## has the keyboard: the keys that move its view, then, lower down, the keys
## that show or hide what is drawn over its line.

# The first table's heading.
shortcuts-graph-navigation = Graph navigation (keys)
# [ and ]: pick the next shorter or longer span of time the graph shows.
shortcuts-graph-window = Shorter / longer time window
# The Left and Right arrow keys: move the graph back or forward in time.
shortcuts-graph-scroll = Scroll view
# Home: shows the start of the readings.
shortcuts-graph-start = Jump to start
# End: shows the newest readings and follows them again.
shortcuts-graph-live = Jump to live
# Ctrl+Left and Ctrl+Right: show whatever the graph draws before or after
# the place it is at along the time axis, and pick it out for a moment: a
# marker, a trigger marker, a gap or an overload, a cursor.
shortcuts-graph-event-previous = Previous event
shortcuts-graph-event-next = Next event
# Shift+Left and Shift+Right: the same for markers alone.
shortcuts-graph-marker-previous = Previous marker
shortcuts-graph-marker-next = Next marker
# The next six have no key until the user gives them one, and are listed
# here once they have. A trigger: the mark where the line goes through a
# reference line, the "trigger markers" of the T key below.
shortcuts-graph-trigger-previous = Previous trigger
shortcuts-graph-trigger-next = Next trigger
# A gap: a stretch with no readings. An overload: one where the meter read
# over its range.
shortcuts-graph-break-previous = Previous gap or overload
shortcuts-graph-break-next = Next gap or overload
# The two measurement cursors, named A and B on the graph.
shortcuts-graph-cursor-a = Go to cursor A
shortcuts-graph-cursor-b = Go to cursor B
# The second table's heading.
shortcuts-graph-overlays = Graph overlays (keys)
# M: shows or hides the line drawn at the mean of the readings.
shortcuts-graph-mean = Toggle the mean line
# X: shows or hides the band between the lowest and highest readings.
shortcuts-graph-band = Toggle the min/max band
# H: shows or hides the histogram beside the graph.
shortcuts-graph-histogram = Toggle the histogram
# R: shows or hides the reference lines, and puts the caret in the field
# where their values are typed.
shortcuts-graph-reference = Toggle reference lines, and type the values
# T: shows or hides marks where the readings cross a reference line; Ref is
# the graph's chip that shows the reference lines.
shortcuts-graph-triggers = Toggle trigger markers (with Ref on)
# C: shows or hides the two cursors that measure between points.
shortcuts-graph-cursors = Toggle cursors

## The Graph (mouse and touch) table: what the mouse, or a finger on a
## touchscreen, does on the graph. Each message is what the gesture does;
## its .gesture is the mouse's gesture, in the left column, and its .touch
## the finger's, on a second line under it, where both do the same. Shift and Ctrl are key names: keep them as they are, the
## way the key column spells them.

# The table's heading.
shortcuts-graph-mouse = Graph (mouse and touch)
# .swipe is the same on a laptop touchpad: two fingers moved left or right
# together.
shortcuts-mouse-drag = Pan left / right through history
    .gesture = Drag
    .swipe = Two-finger swipe
# The box dragged out sets both the span of time and the range of values
# shown. $shift is the Shift key's name, or ⇧ on a Mac.
shortcuts-mouse-box-zoom = Zoom to bounding box (time & value)
    .gesture = { $shift } + drag
# X axis: the time axis. Zooms around the mouse pointer; a pinch is two
# fingers moved apart or together on a touchscreen. $ctrl is the key's
# name: Ctrl, or Cmd or ⌘ on a Mac.
shortcuts-mouse-zoom = Zoom X axis centered on cursor
    .gesture = { $ctrl } + scroll wheel
    .touch = Pinch
# The wheel alone scrolls the window's panels, not the graph.
shortcuts-mouse-scroll = Scroll the panel
    .gesture = Scroll wheel
# Follows the newest readings again and fits the value axis to them.
shortcuts-mouse-reset = Reset to live follow + auto Y
    .gesture = Double-click
    .touch = Double-tap
# While the cursors are shown (C), a click or a tap places cursor A or B on the
# reading nearest to it.
shortcuts-mouse-cursor = Place cursor A / B at nearest point
    .gesture = Click (cursors on)
    .touch = Tap (cursors on)
# A long press is a finger held on a touchscreen. Opens a menu to add a marker, copy the reading, place the cursors, set
# reference lines or set an alarm.
shortcuts-mouse-menu = Mark, copy, cursors, reference lines, alarm
    .gesture = Right-click
    .touch = Long press
# On a touchscreen only: a tap leaves the crosshair, the two lines that
# cross on a reading, and the readings shown beside it, where the finger
# was; the × beside the readings takes it away.
shortcuts-touch-pin = Keep the crosshair and its readings there; × removes them
    .gesture = Tap
# The minimap is the strip under the graph showing all the readings:
# dragging in it moves the view, dragging its edges resizes it.
shortcuts-mouse-minimap = Jump to time / resize viewport
    .gesture = Minimap drag

## Key names, as the key column above and every hover that names a
## shortcut write them, e.g. Ctrl+O, Esc / Ctrl+W. Use the names printed on
## keyboards in your language. On a Mac the modifiers show as ⌘ ⇧ ⌥ symbols
## where the font has them, and these names aren't used.

shortcuts-key-ctrl = Ctrl
shortcuts-key-shift = Shift
shortcuts-key-alt = Alt
# The key with the Windows logo, as Windows names it in a shortcut
# (Win+Shift+S). Shown on Windows only.
shortcuts-key-win = Win
# The same key as Linux desktops name it (Super+Shift+S). Shown on Linux
# only.
shortcuts-key-super = Super
shortcuts-key-space = Space
shortcuts-key-escape = Esc
# The left and right arrow keys.
shortcuts-key-left = Left
shortcuts-key-right = Right
shortcuts-key-home = Home
shortcuts-key-end = End
# The + and - keys, named together for zooming in and out: Ctrl+Plus/Minus.
shortcuts-key-plus = Plus
shortcuts-key-minus = Minus
# The two thumb buttons on a mouse's side, which browsers use for Back and
# Forward, written where a key's name would be: Ctrl+Mouse back.
shortcuts-key-mouse-back = Mouse back
shortcuts-key-mouse-forward = Mouse forward
# In a key's place, for a global key that the desktop picks (Wayland) and
# has not named yet. Keep it short: it is a button's caption.
shortcuts-key-desktop = Desktop's choice

## The notes in small grey text: one after the last table, one under the
## tables.

# Space, Escape, Up/Down, PgUp/PgDn and Home/End are key names: write them
# the way the key names above do.
shortcuts-note-focused = Space, the arrows and Home/End act on a focused button or list instead — press Escape to release it.
# After it, while a table lists a global key: $mark is the small globe drawn
# before such a key.
shortcuts-note-global = { $mark } marks a key that works while another app has the focus.
# Last, while some actions have no key: the tables above leave those out.
# $count is how many. The word that follows it, a link that opens the
# editor, is shortcuts-customize.
shortcuts-note-keyless =
    { $count ->
        [one] { $count } more action has no key yet.
       *[other] { $count } more actions have no key yet.
    }
# Shown under the tables, and only while they are too tall for the
# dialog and scroll.
shortcuts-note-scroll = Up/Down, PgUp/PgDn and Home/End scroll this help.

## Ctrl+T on Wayland, where a window can't put itself above the others.

# A message that pops up briefly over the window. Keep it the same as
# settings-always-on-top.wayland.
shortcuts-always-on-top-toast = Not available on Wayland — right-click the title bar to keep the window above others

## A key the user gave to one of the meter's buttons, pressed while there
## is no such button to press: messages that pop up briefly over the window.
## $button is the button's name as the meter prints it (HOLD, MAX/MIN, Hz/%),
## never translated; the × that leaves a mode is named after its button,
## e.g. REL ×.

# No meter is connected.
shortcuts-meter-not-connected = Connect to the meter to press { $button }
# The window is playing back a replay file, which no key press reaches.
shortcuts-meter-replay = A replay takes no key presses: { $button } does nothing
# Connected, but the meter has not sent its first reading yet.
shortcuts-meter-no-reading = Wait for the meter's first reading to press { $button }
# The connected meter has no button of that name.
shortcuts-meter-no-button = This meter has no { $button } button
# The meter has the button, but only for other readings: a key offered in
# some functions only, or the × of a mode that is off.
shortcuts-meter-not-now = { $button } does not apply to the reading on screen
