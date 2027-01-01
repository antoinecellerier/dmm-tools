### The settings panel, which the ⚙ button at the top bar's right end opens
### under the bar (assets/gui-settings.webp): rows of checkboxes and of
### chips, each row led by its caption, in groups a rule apart. The colour
### and theme rows have a file of their own.
###
### Rows wrap on a narrow window, so keep the chips short. Text in parentheses
### starting with -- names a command-line option, kept as it is, that set the
### row for this session only.

## The meter: which one, how the mock runs, and how a connection is made.

# The Device row's caption; .a11y names its dropdown for a screen reader.
settings-device = Device:
    .a11y = Device
# The Device dropdown, and its first entry, when no particular meter is
# picked: each kind of meter is tried in turn.
settings-auto-detect = Auto-detect
# The Device dropdown while --device picked the meter for this session.
# $name is the meter, e.g. UNI-T UT61E+, or Auto-detect.
settings-device-pinned = { $name } (--device)
# Beside the greyed Device dropdown while a recording is played back:
# --replay is the command-line option that opened it.
settings-device-replay = (restart without --replay to pick a meter)
# Beside the greyed Device dropdown while the session runs on a simulated
# clock, set by command-line options for testing.
settings-device-clock = (restart without the clock flags to pick a meter)

## The Bluetooth device row: which Bluetooth adapter or meter is opened.

# The row's caption; .a11y names its dropdown for a screen reader.
# .hover-chosen is the hover while a device is chosen; $address is its
# Bluetooth address, e.g. 12:34:56:78:9A:BC.
settings-bluetooth-device = Bluetooth device:
    .a11y = Bluetooth device
    .hover = The Bluetooth adapter or meter to open
    .hover-chosen = The Bluetooth adapter or meter to open, at { $address }
# A device in the open list, and under a "no meter found" notice, when
# another in range has the same name. $name is its name, e.g. UT-D07B;
# $address its Bluetooth address.
settings-bluetooth-device-entry = { $name } ({ $address })
# The dropdown and its first entry while no device is chosen: the first one
# in range whose name the meter is known by is opened.
settings-bluetooth-device-auto = Auto (found by name)
# In the open list, while it looks for devices in range.
settings-bluetooth-device-scanning = Scanning…
# In the open list, when the scan heard no device; one that gives no name
# is never listed.
settings-bluetooth-device-none = No device heard in range
# Beside the greyed dropdown while --adapter, a command-line option, names
# the device this session opens.
settings-bluetooth-device-adapter = (restart without --adapter to choose one)
# Beside the greyed dropdown while the meter picked on the Device row is one
# that only connects through a USB cable.
settings-bluetooth-device-no-link = (the meter on the Device row has no Bluetooth link)
# Beside the greyed dropdown while Bluetooth is not searched. $setting is
# that checkbox's label, e.g. Look for Bluetooth devices.
settings-bluetooth-device-off = (switch on "{ $setting }" to choose one)

## The open Device dropdown: Auto-detect, then every meter under its brand.

# An entry's hover and screen-reader name. $name is the meter, e.g. UNI-T
# UT61E+; $tag how far its support is verified, e.g. partly verified.
settings-device-entry = { $name } ({ $tag })

## The Mock mode row, shown while a simulated meter is picked. Its other
## chips are the simulated modes' names, kept as they are.

# The first chip: the simulated meter steps through every mode. $pinned is
# yes when --mock-mode picked it for this session, no otherwise.
settings-mock-auto =
    { $pinned ->
        [yes] Auto (cycle) (--mock-mode)
       *[no] Auto (cycle)
    }
    .hover = Cycle through all mock modes
# The chip for the mode --mock-mode picked for this session. $mode is its
# name, e.g. dcv.
settings-mock-mode-pinned = { $mode } (--mock-mode)
settings-mock-mode = Mock mode:

## How a connection is made: checkboxes on one row.

settings-auto-connect = Auto-connect on start
    .hover = Connect to the meter when the app starts
# Asking the meter its name makes it beep.
settings-device-name = Show device name on connect (beeps)
    .hover = Ask the meter its name after connecting
# The Bluetooth checkbox while --no-bluetooth switched the search off for
# this session. $setting is the checkbox's own label, e.g. Look for
# Bluetooth devices.
settings-bluetooth-pinned = { $setting } (--no-bluetooth)
settings-bluetooth =
    .hover = Look for a Bluetooth adapter or meter in range when no USB cable answers. Takes effect on the next connect.

## What is kept of the readings.

settings-sample-interval = Sample interval:
# The first Sample interval chip; the others are durations, e.g. 300ms or 2s.
settings-interval-every-reading = Every reading
    .hover = Keep every reading the meter produces, at its own pace
# The other Sample interval chips' hover. $unit is second for exactly one
# second, seconds for a whole number of seconds and ms otherwise; $n is how
# many seconds or milliseconds. s and ms are unit symbols.
settings-interval-chip =
    .hover =
        { $unit ->
            [second] At most one reading a second: the one nearest each tick
            [seconds] At most one reading every { $n } s: the one nearest each tick
           *[ms] At most one reading every { $n } ms: the one nearest each tick
        }

settings-buffer-size = Buffer size:
# A Buffer size chip's hover; the chips are sample counts written short,
# e.g. 500K. $count is the chip's number of samples and $samples the same
# number written short. $memory is what they take, e.g. ≈194 MB, and $span
# how long they last, e.g. 14 h. $pace is every-reading when the Sample
# interval keeps every reading, whose pace the estimate can't know, and
# interval otherwise.
settings-buffer-size-chip =
    .hover =
        { $pace ->
            [every-reading]
                { $count ->
                    [one] Keep up to { $samples } sample in the graph and for export — { $memory }, about { $span } at 10 readings a second. A stopped recording kept beside them can take as much again
                   *[other] Keep up to { $samples } samples in the graph and for export — { $memory }, about { $span } at 10 readings a second. A stopped recording kept beside them can take as much again
                }
           *[interval]
                { $count ->
                    [one] Keep up to { $samples } sample in the graph and for export — { $memory }, about { $span } at the current sample interval. A stopped recording kept beside them can take as much again
                   *[other] Keep up to { $samples } samples in the graph and for export — { $memory }, about { $span } at the current sample interval. A stopped recording kept beside them can take as much again
                }
        }
# After the Buffer size chips: what the picked size costs. $memory is the
# memory it takes, e.g. ≈194 MB; $span how long it lasts, e.g. 14 h.
settings-buffer-cost = ({ $memory }, about { $span })

## The Layout section: the window has one, two or three columns by its
## width, and each number of columns has a layout of its own, a list of the
## panels by column. A panel's row has an up and a down arrow, which move
## it, and a checkbox with its name, which shows or hides it.

# The section's heading, which opens it.
layout-heading = Layout
# After the heading while the section is closed. $count is how many
# columns the window has now, 1 to 3; $panels lists the panels shown, a
# " | " between columns, e.g. Reading · Statistics | Graph · Recording.
layout-heading-caption =
    { $count ->
        [one] { $count } column at this width: { $panels }
       *[other] { $count } columns at this width: { $panels }
    }
# Under the three layouts' tabs. $window is the window's width, $two and
# $three the widths from which it has two and three columns, all in
# points, e.g. 812.
layout-widths = This window is { $window } pt wide: 2 columns from { $two } pt, 3 from { $three } pt.
# A layout's tab, which shows its panels. $count is its number of
# columns, 1 to 3.
layout-columns =
    { $count ->
        [one] { $count } column
       *[other] { $count } columns
    }
# What a screen reader says of the tab of the layout the window is drawn
# with now, which shows a dot after its name. $count as in layout-columns.
layout-columns-in-use =
    { $count ->
        [one] { $count } column, in use
       *[other] { $count } columns, in use
    }
# The hover of that tab.
layout-in-use =
    .hover = The window is this wide now
# Over a column's panels in a layout of two or three columns. $number
# counts from the left, from 1.
layout-column = Column { $number }
# Under the heading of a column no panel is in. An arrow on a
# neighbouring column's panel moves it here.
layout-column-empty = Empty
# The reading panel's name, and the hover of its checkbox, which is ticked
# and cannot be changed.
layout-reading = Reading
    .hover = The reading is always shown
settings-graph = Graph
    .hover = Show the rolling time-series plot
# σ is the standard deviation, as the Statistics panel writes it.
settings-statistics = Statistics
    .hover = Show Min / Max / Mean / σ / integral
settings-recording = Recording
    .hover = Show the recording controls and sample log
# $fields is hidden for the Specifications panel's name in a layout's
# list, shown for the caption of the row of checkboxes for its fields,
# which follow it.
settings-specs =
    { $fields ->
        [shown] Specifications:
       *[hidden] Specifications
    }
    .hover = Show accuracy and resolution for the current mode
# The six-dot handle at the end of a panel's row: dragged to move the
# panel, or moved by the arrow keys while it has the focus. What a screen
# reader says of it names the panel and its place: $panel is the panel's
# name, e.g. Statistics, $column counts the columns from the left, $row
# the panels down the column and $rows is how many the column holds.
layout-move =
    .hover = Drag to move, or use the arrow keys
    .a11y = Move { $panel } using arrow keys: column { $column }, row { $row } of { $rows }
# The sizes on the Reading row, 100% to 300%: how large the reading is
# drawn in this layout. $pct is the size in percent, e.g. 150.
layout-reading-size =
    .hover = The reading's size, as far as its column's width allows
    .a11y = Reading size { $pct }%
# What a screen reader says after a panel is moved. $panel, $column, $row
# and $rows as in layout-move.
layout-moved = { $panel }: column { $column }, row { $row } of { $rows }
# Under a layout that shows neither the graph nor the recording.
layout-big-meter = Without the graph and the recording, the reading fills the window, with the specifications and the statistics under it.
# Before three buttons, 1, 2 and 3: how many columns a window as wide as
# this one has. $count is the button's number.
layout-use-here = Columns at this width:
    .hover =
        { $count ->
            [one] { $count } column in a window this wide
           *[other] { $count } columns in a window this wide
        }
# At the foot of the section.
layout-reset = Reset layouts
    .hover = Put back the default panels, columns and widths
layout-reset-toast = Layouts reset

## What the Specifications panel shows: a row of checkboxes after the
## Layout section.

# The Specifications fields, as that panel names them.
settings-specs-resolution = Resolution
    .hover = Show the resolution in the specifications
settings-specs-accuracy = Accuracy
    .hover = Show the accuracy in the specifications
# Input Z is the input impedance.
settings-specs-input-z = Input Z
    .hover = Show the input impedance in the full Specifications panel
settings-specs-notes = Notes
    .hover = Show the manual's notes in the full Specifications panel

## The window.

# The Language row's caption, shown once the app speaks more than one
# language. In every language but English, keep the English word in
# parentheses after yours, e.g. Langue (Language):, so someone who can't
# read the window can still find the row. .a11y names its dropdown for a
# screen reader, in your word alone.
settings-language = Language:
    .a11y = Language
    .hover = The language the window speaks
# The dropdown's first entry: the window speaks the system's language.
# $language is the language that is, by its name in itself, e.g. Français
# or 简体中文. The other entries are each language's name in itself, kept
# as they are.
settings-language-system = System ({ $language })
    .hover = Follow the system's language
# Weak text after your language's name in the dropdown while no native
# speaker has reviewed it yet. Shown only next to your own language's name,
# whatever language the window speaks, so its speakers can read it: e.g.
# Português (Brasil)  tradução automática.
settings-language-machine-translated = machine-translated
# A screen reader's name for that entry, also in your language whatever the
# window speaks. $language is your language's name in itself, e.g.
# Português (Brasil).
settings-language-machine-translated-entry = { $language }, machine-translated
# The weak line under the Language row while such a language is spoken,
# then a link that opens the translators' guide on GitHub in the web
# browser; ↗ marks a link.
settings-language-unreviewed = Machine-translated, not yet reviewed.
settings-language-review-link = Help review it ↗
    .hover = Open the translators' guide on GitHub
# A toast when Chinese is picked and the computer has no font for it. It
# is always shown in English, which the app's own fonts draw: no need to
# translate it.
settings-language-no-chinese-font = No font for Chinese characters was found. Install a Simplified Chinese font, such as Noto Sans CJK SC, then restart dmm-gui.
# The same toast when Japanese is picked. Always shown in English too: no
# need to translate it.
settings-language-no-japanese-font = No font for Japanese characters was found. Install a Japanese font, such as Noto Sans CJK JP, then restart dmm-gui.

# The Zoom chips are percentages, e.g. 150%.
settings-zoom = Zoom:
# A Zoom chip's hover. $level is its scale in percent, e.g. 150; $step the
# keys that step the zoom.
settings-zoom-chip =
    .hover = Scale the GUI to { $level }% ({ $step } to step)
# The 100% chip's hover. $reset is the keys that go back to 100%, $step
# those that step the zoom.
settings-zoom-reset-chip =
    .hover = Scale the GUI to 100% ({ $reset }, or { $step } to step)
# How roomy the buttons are, after Firefox's Density setting: Compact fits
# more on screen, Touch makes every button a finger-sized target. Neither
# changes the text size, which is Zoom's.
settings-density = Density:
    .hover = Compact fits more on screen; Touch gives bigger targets for fingers
settings-density-compact = Compact
settings-density-touch = Touch
# On Android only, in place of the two checkboxes below: hides the bars
# Android draws at the screen's edges, with the clock and the navigation
# buttons.
settings-full-screen = Full screen
    .hover = Hide the status and navigation bars; a swipe from the screen's edge shows them
# Android only, in place of settings-always-on-top: when the user leaves the
# app, it shrinks to a small window with the reading, over the other apps.
# In the brackets, Android's own name for that in your language, as its
# settings show it.
settings-keep-on-top = Keep the reading on top (picture-in-picture)
    .hover = Show the reading in a small window over other apps
# Under settings-keep-on-top while it is on and Android's own settings forbid
# the small window; settings-keep-on-top-allow opens the page that allows it.
# Name picture-in-picture as in settings-keep-on-top.
settings-keep-on-top-refused = Android's settings don't allow picture-in-picture for dmm-tools
settings-keep-on-top-allow = Allow in Android settings
# Window decorations are the title bar and border.
settings-hide-decorations = Hide window decorations
    .hover = Borderless window
# On Wayland the checkbox is greyed: .wayland is its hover there, and
# settings-always-on-top-wayland the note beside it. Keep both the same as
# shortcuts-always-on-top-toast, which Ctrl+T shows there.
settings-always-on-top = Always on top
    .hover = Keep the window above other desktop windows
    .wayland = Not available on Wayland — right-click the title bar to keep the window above others
# The note after the greyed checkbox on Wayland, in small grey text.
settings-always-on-top-wayland = (Not available on Wayland — right-click the title bar to keep the window above others)
# The row that opens the keyboard shortcut editor, the shortcut help's
# Customize… view. Not shown on Android. .a11y names its button for a
# screen reader, which hears it without the caption.
settings-shortcuts = Shortcuts:
settings-shortcuts-customize = Customize…
    .hover = Change which key does what
    .a11y = Customize keyboard shortcuts

## The update check, in builds downloaded from GitHub.

settings-check-updates = Check for new versions
    .hover = Once a day, ask GitHub whether a newer release is out. GitHub sees your IP address; nothing about your meter is sent.
# The link the top bar shows when a newer release is out; ↗ marks a link.
# $version is the release, e.g. v0.10.0.
settings-update-release = { $version } available ↗
# The same for a newer nightly build, which has no version number.
settings-update-dev = Newer dev build ↗
# Its shorter form, when the top bar is short of room.
settings-update-dev-short = Update ↗

## How a screen reader hears the reading change.

# A screen reader speaks the reading each time it changes; this row sets how
# often at most. Its chips are durations like the Sample interval row's,
# Every reading taking that row's first chip's label, then Never.
settings-announce = Screen reader updates:
settings-announce-every-reading =
    .hover = Speak every new reading. A screen reader may cut itself off when readings come faster than it speaks.
# The duration chips' hover. $n is a whole number of seconds.
settings-announce-chip =
    .hover =
        { $n ->
            [one] Speak the reading at most once a second. A change of mode is spoken at once.
           *[other] Speak the reading at most once every { $n } seconds. A change of mode is spoken at once.
        }
settings-announce-never = Never
    .hover = Don't speak readings as they change. A lost connection is still spoken.
# A checkbox at the end of the same row, or under it when the row wraps.
# Focus is keyboard focus, or where the screen reader's cursor is.
settings-announce-focused = Only while the reading has focus
    .hover = Speak the reading only while the screen reader is on it, at the chosen pace; Tab reaches it.

## How the graph's lines look, the last row.

settings-graph-lines = Graph lines:
# Sub-value lines are the extra traces a meter that shows several values
# at once draws beside the main one.
settings-graph-lines-patterned = Patterned
    .hover = Dashed and dotted sub-value lines, told apart without colour
settings-graph-lines-solid = Solid
    .hover = Continuous lines, told apart by colour and the key

## The line under the rows, whose button is at the panel's right end.

# At the line's left end while some rows are out of sight further down.
settings-more-below = Scroll for more settings
settings-close = Close settings
    .hover = Hide the settings panel

## A toast at launch, when the settings file was there but could not be
## loaded: the window opens with the default settings.

# The file could not be understood, so a copy of it was kept before it is
# written over. $path is the copy's full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.bad.
settings-load-failed-kept = Your settings file could not be read, so the defaults are in use. A copy of it is kept as { $path }.
# The file could not be opened at all. $path is its full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.
settings-load-failed = Your settings file { $path } could not be read, so the defaults are in use.
