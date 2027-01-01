# dmm-gui — GUI Reference

<!-- Keep this file in sync with the GUI. If you add, remove, or change
     features, panels, or controls, update the relevant section here in the
     same commit. -->

## Name

**dmm-gui** — real-time graphing multimeter display for USB and Bluetooth meters

## Synopsis

```
dmm-gui [OPTIONS]
```

## Description

A desktop GUI for live measurement display, time-series graphing, recording,
and remote control of digital multimeters over USB or Bluetooth. An
experimental build runs on [Android](setup.md#android-experimental).

[Connecting](#connecting) · [Top Bar](#top-bar) · [Reading Display](#reading-display) · [Remote Control](#remote-control) · [Graph](#graph) · [Statistics](#statistics) · [Recording](#recording) · [Specifications](#specifications) · [Alarm](#alarm) · [Scale](#scale) · [Layout Modes](#layout-modes) · [Settings](#settings) · [Keyboard Shortcuts](#keyboard-shortcuts) · [Command-Line Options](#command-line-options) · [Accessibility](#accessibility) · [Appendix](#appendix)

![Wide layout on a DC mA session: the live reading, specifications and statistics beside the graph, where the minimap picks out a sensor's boot sequence and two cursors read its duration and charge](../assets/gui-wide-layout.webp)

## Connecting

The Settings panel includes a **Device** list. **Auto-detect**, the
default, works out which meter is connected from its replies
([how](detection-design.md)), shows it in the top bar and saves it as the
**Device**; pick **Auto-detect** again after swapping meters. The probe makes
a UT61+/UT161 beep once.

The other choices are every supported model under its brand's heading, a
meter sold under several brands' names listed under each (see
[supported devices](supported-devices.md)), and under **Simulated**: **Mock
UT61E+**, which generates synthetic measurements without hardware, and
**Mock ZT-5B**, which simulates a ZOTEK meter ([what its keys
do](cli-reference.md#zotek-mock)); picking one skips detection.
When the selected or connected meter is not fully verified, an orange badge
in the top bar says how far it is: **PARTLY VERIFIED** or **EXPERIMENTAL**.
Clicking it opens the device's verification issue on GitHub, where you can
report feedback.

Help is shown automatically when connection fails:

![Connection help in the left column: "No meter found over USB or Bluetooth" above a section of steps for each link](../assets/gui-connection-help.webp)

- **No meter found:** one section per link that was searched, each with its
  steps.
- **No response from meter:** animated "Waiting for meter..." indicator
  during initial timeouts, then what the meter needs switched on.

In big meter and minimal mode only the title is shown; hover it for the
steps.

While a meter is being opened, the status reads **Connecting…** (**Detecting…**
under Auto-detect) and **Cancel** (or `Ctrl+O`) stops the attempt; the
**Device** row waits until it is done.

Auto-reconnection retries after a disconnect, for up to ten minutes, on the same
link: over Bluetooth the same adapter, and a USB cable with a serial number of
its own by that number. Several USB cables the meter can use that their serial numbers
can't tell apart end the session with a notice instead, and stop a running
recording. Click **Disconnect** (or press `Ctrl+O`) while it is retrying to stop
the loop, then **Connect** to look for another adapter or cable.

When a different meter answers, after a reconnect under Auto-detect or a Device
picked in Settings, the graph, history, statistics and alarm counts start
again, and a running recording stops.

## Top Bar

The top bar contains:

- **Device label** (left) — the model picked in Settings, or the one
  Auto-detect found; reads "Auto-detect" until a meter answers.
- **Connect / Disconnect** button, **Cancel** while connecting
- **Pause / Resume** button — stops polling the meter without disconnecting;
  to freeze only the view while data keeps arriving, turn off **LIVE**.
- **Clear** button — resets graph history and statistics (does not affect
  a recording)
- **Connection status** — colored dot (green = connected, orange =
  reconnecting, gray = disconnected), or two orange bars while paused, with the
  device name and the link it is on: `UT61E+ · USB cable` or
  `UT61E+ · Bluetooth`. The link is left out at widths where it would take the
  bar another line; hovering the status names it in full either way
- **Version** (right side) — click it to open the "What's New" changelog,
  this release expanded and earlier ones folded. On release upgrades, it opens
  automatically on first launch.
- **Newer version** link — shown when a newer release is out, such as
  `v0.8.0 available ↗`, or `Newer dev build ↗` on a dev build; opens its
  release page. See [Update checks](#update-checks)
- **Help & Feedback** link — opens the project page on GitHub
- **?** button — opens the [keyboard shortcuts](#keyboard-shortcuts) help
- **Settings gear** — opens the settings panel

Toast notifications (e.g. CSV export success/failure) stack in the top-right
corner and expire on their own, pausing while the pointer is over them.

## Reading Display

![Reading display with the HOLD flag lit beside the mode and range, and the remote-control buttons under it](../assets/gui-reading-controls.webp)

- Primary value in large monospace font, as the meter displays it
- Unit shown adjacent (e.g. "V", "mV", "kΩ")
- The value's size is the layout's **Reading** size, 100% to 300%, as far as
  its column's width allows. See [Layout](#layout).
- Mode and range label right under the value in smaller text, or beside it
  where the reading's column is wide enough for both
- On meters the tool can switch (UT61+/UT161, UT60BT/UT202BT, UT171, UT181A,
  VC-880, VC650BT, VC-890, and the mock), the mode and range labels are
  dropdowns of what the meter offers from the current dial position, with the
  live entry marked `●`. Picking an entry switches the meter. Dial positions
  with a single mode, modes with a fixed range, a replay, a meter being
  reconnected and other meters keep the plain label.
- On ZOTEK meters the mode label is a dropdown of the meter's function keys,
  the key for the function shown marked `●`. Picking one presses that key,
  the marked one too, which switches between °C and °F and, on the ZT-5566SE,
  between diode and continuity.
  A replay, or a meter being reconnected, keeps the plain label.
- Active flags shown as colored badges, in this order:
  - **HV!** — high voltage warning (red)
  - **HOLD** — display frozen on meter
  - **REL** — relative/delta mode
  - **AUTO** — auto-range active
  - **MIN**, **MAX**, **AVG** — min/max/average recording active
  - **LOW BAT** — low battery warning (orange)
  - **P-MAX**, **P-MIN** — peak max/min capture active
  - **LEAD ERR** — lead error (orange)
  - **COMP**, **REC**, **LoZ** — compare mode, the meter's own recording,
    low-impedance voltage input
  - **@load** — V and P are the load's: the meter takes its own voltage drop
    off them (Alientek DM40 on opendm40)
  - **VOID** — reading marked invalid by the meter (orange)
  - **SCALE** — a software [scale](#scale) is applied to the reading
  - **HI LIMIT**, **LO LIMIT** — the reading is past an [alarm limit](#alarm) (red)
- Overload ("OL") rendered in warning red
- Sub-values under these for meters that send them (such as the
  UT181A, the UT171 and the UT61E+'s AC component in AC+DC V): label, value
  and unit. Two or more stand in as many columns as fit, read down each
  column. In AC+DC V the reading itself is captioned **DC**.
- A sub-value's time: `@2m 5s` is when a MIN/MAX value was caught, `48m 37s`
  how long an average or an energy covers. Where several cover the same
  time, it is shown on the first.
- Dashes (`---`) in place of a sub-value the meter has stopped sending
- With many sub-values or little room, only some of them; see
  [Pinned Sub-values](#pinned-sub-values)

### Pinned Sub-values

A meter that sends more than five sub-values shows them all where they fit,
else the first four. **▾ 11 more** shows the others and **▴ Fewer** folds them
again, in that mode until the app closes. A folded value that is over range,
or a COMP that fails, is named on that line: **▾ 11 more · DC V OL**.

**📌**, on that line or at the right edge of the sub-values, lists them all,
each with a tick if it stays in view:

| Button | What shows |
|---|---|
| **Automatic** | All of them if they fit, else the first four; with five or fewer, all |
| **My pins** | The ticked values, whatever the window's size. Ticking or unticking a value picks it. |

The choice is saved for that meter and mode. For an imported file that doesn't
name its meter, it lasts until the app closes. A
[screen reader](#screen-reader) says the pinned values with the reading. The
graph, the recording and exports keep every sub-value.

## Remote Control

A row of buttons shown when connected and receiving data (visible in the
[reading display screenshot above](#reading-display)), except during a replay:

| Button | Description | Name |
|---|---|---|
| **HOLD** | Toggle hold mode. Reads **HOLD/AutoHOLD** on the 121GW, which steps to AutoHOLD too. | `hold` |
| **REL** | Toggle relative mode. On the Voltcraft VC871, VC891, VC915 and VC925 PV, a click zeroes the reading and **x** exits. On the UT171, a click takes the reading as the reference and **x** exits. On the OWON OW18B, OW16B and OW18E, in AC V, AC A and Hz a click steps Hz/Duty. | `rel`, **x** `exit_rel` |
| **RANGE** | Press RANGE on the meter: one step through the manual ranges. On the Alientek DM40 (opendm40), as its AUTO key: in autorange the click fixes the present range. To jump to a range, use the range dropdown under the reading. | `range` |
| **AUTO** | Return to auto-range | `auto` |
| **MAX/MIN** | Click to enter or cycle MAX ↔ MIN. Shows stored value. **x** exits. On the OWON OW65B, OW67B and OW69B, the Voltcraft VC871, VC891 and VC915, and the ZOTEK ZT-300AB and ZT-5566SE, no **x**: leave MAX/MIN on the meter. Reads **MAX/MIN/AVG** on the VC-880, VC650BT and VC-890 and **MIN/MAX/AVG** on the 121GW, which cycle AVG too, as the UT171 does. On the Alientek DM40 (opendm40), a click switches the MIN/MAX/AVG session over. | `minmax`, **x** `exit_minmax` |
| **PEAK** | Click to enter or cycle P-MAX ↔ P-MIN. Shows stored peak. **x** exits. On the OW67B, OW69B, VC871 and VC891, a press of the Peak key only. Reads **1ms PEAK** on the 121GW, AC V only. On the UT171, AC V and AC A only, and a click at P-MIN leaves. | `peak`, **x** `exit_peak` |
| **SELECT** | Cycle sub-modes. Reads **SHIFT** on the VC-880, VC650BT and VC-890 and **MODE** on the 121GW. | `select` |
| **LIGHT** | Toggle backlight, and the flashlight on an OW18. On the OWON CMS101 and CMS061, change the display brightness. | `light` |
| **ZERO** | Zero the reading (shown in capacitance on ZOTEK meters, and in DC A, capacitance and voltage on the OWON CM2100B) | `zero` |
| **1kHz** | Select the 1 kHz low-pass filter (121GW, shown in AC modes only) | `lpf` |
| **Hz/Duty** | Step through frequency and duty (OWON meters and the Voltcraft VC891 with a Hz/Duty key, shown in AC V, AC A, Hz and duty only) | `hz_duty` |
| **Hz/%** | Step through frequency and duty (UT61+ and UT161 series, shown in AC V, AC mV, AC µA, AC mA, AC A, Hz and duty only; UT171, shown in AC and AC+DC V and A, LoZ, VFC and Hz only) | `select2`; `hz` on the UT171 |
| **SAVE** | Save the reading to the meter's memory (UT181A; reads **STORE** on the UT171) | `save` |
| **Inrush** | Measure inrush current (OWON CMS101 and CMS061, UNI-T UT217A and UT217B, shown in AC A only) | `inrush` |
| **AutoHold** | Switch the meter's AutoHold over (Alientek DM40 on opendm40): it holds a reading that stays stable on its screen, while the reading it sends stays live | `ahold` |
| **Clear statistics** | Restart the MIN/MAX/AVG statistics (Alientek DM40 on opendm40) | `stats_clear` |
| **At load** | Switch the meter's At load over (Alientek DM40 on opendm40, shown in power readings only): V and P become the load's, without the meter's own voltage drop. While on, an AC+DC reading leaves out its AC and DC parts. | `atload` |
| **4-20mA** | Read a 4-20 mA loop as a percentage (OWON OW67B and OW69B, shown in DC mA, AC mA and the loop reading; Voltcraft VC871, VC891, VC915 and VC925 PV, shown in DC mA and the loop reading) | `current_loop` |
| **Display** | Change what the displays show (OWON OW67B and Voltcraft VC871, shown in power readings only; Voltcraft VC915, shown in AC V, Hz and duty only; Voltcraft VC925 PV) | `display` |
| **Lo** | Low-pass filter (OWON OW69B, shown in AC V, AC mV and AC+DC V only; Voltcraft VC891, shown in AC V only). Reads **LPF** on the Voltcraft VC915, shown in AC V only. | `lpf` |
| **COMP** | Compare the reading with the limits set on the meter (Voltcraft VC925 PV, and the VC915 outside Motor) | `compare` |
| **AC/DC** | Show VAC or VDC on the second display (Voltcraft VC915, shown in AC+DC V only) | `ac_dc` |
| **MOTOR** | Show 3-phase rotation direction (Voltcraft VC915, shown in AC V and Motor only) | `motor` |

Buttons highlight blue when the corresponding flag is active in the current
measurement. LIGHT and the buttons below it in this table do not highlight. On the
mock, the flag buttons act where a UT61E+'s would, and SELECT or Hz/%, or a pick
in the mode dropdown, moves to the next scenario.

A button can be given a key — see [Changing
shortcuts](#changing-shortcuts). Its **Name** is what `settings.json` calls
it ([Shortcut fields](#shortcut-fields)).

## Graph

![Graph over one refresh cycle of a battery-powered sensor: the mean of the window, and cursors A and B reading the cycle's length, current spread and charge](../assets/gui-graph-overlays.webp)

The toolbar sits above the main plot, and the minimap below it. The
[histogram](#histogram), when on, sits beside the plot, or under the minimap
in a narrow graph.

### Toolbar

| Control | Description |
|---|---|
| **5s, 10s, 30s, 1m, 5m, 10m** | Time window presets |
| **LIVE** | Follow the newest readings (filled when active) |
| **Y:Auto / Y:Fixed** | Fit the Y axis to the data, or hold it at the min/max typed; Fixed holds every axis, the values set the left one |
| **Reset Zoom** | Return to live follow with auto Y |
| **Plot:** | Which series the graph draws; see [Several Series](#several-series) |
| **Show:** | Which sub-values are drawn beside it; see [Several Series](#several-series) |
| **Mean** | Dashed line at the visible window's average, labelled with its value |
| **Min/Max** | Band between the rolling min and max over a set window (default 1 s) |
| **Histogram** | How the visible readings spread; see [Histogram](#histogram) |
| **Ref** | Horizontal lines at the values typed (`3.3, 5 V, 4.7k`); one that draws none is underlined |
| **Triggers** | Diamonds where the trace crosses a reference line (needs Ref) |
| **Cursors** | Click to place cursor A, again for B; reads ΔT and Δ beside the chip, and the rest in [Statistics](#statistics)' **A–B** group, or beside the chip too while Statistics is hidden |

In a graph too narrow for the time windows' chips on one row with the rest,
they become one list.

![The same session with the boot sequence picked off the minimap instead of the live end: a diamond at each crossing of the 1 mA reference line, and a 60 s Min/Max envelope holding the boot's 108 mA peak](../assets/gui-graph-triggers.webp)

### Main Plot

- Time-series line plot with auto-scaling Y axis
- The crosshair follows the pointer and snaps onto a reading near it, its
  height tagged on each axis; its tooltip shows the time and every drawn
  series' value there, each marked by a dot on its line
- No-data gaps (disconnect, pause, slow sample interval) shown as dashed
  vertical line pairs
- Overloads shown as a filled band in the error colour, drawn at their true
  duration; the crosshair reports `overload` inside one
- [Markers](#recording) shown as dotted vertical lines, each with a
  numbered flag on the time axis; click a flag to write its note
- Right-click the plot to mark or copy the reading nearest the click, put or
  move a cursor on it, or draw a reference line or set an [alarm](#alarm)
  limit at the Y value clicked; over the line or the label of a marker, a
  cursor, a reference line or a limit the menu also removes it, and over the
  mean's hides it
- Timeline is continuous across reconnects to the same meter
- History buffer holds up to the configured [buffer size](#settings) (oldest
  dropped). A change of mode or quantity clears the graph; auto-range crossing
  a decade (Ω→kΩ) keeps it, with the fixed Y range, in the unit the meter
  shows last; the reference values keep the units they were typed in, and
  one of another quantity draws no line

Two cases the graph does not draw faithfully: a connection loss entirely
inside a continuing overload is absorbed into the band instead of splitting
it, and several dropouts between the same two readings collapse into one gap.

#### Several Series

![A UT61E+ in AC+DC V across a 1.6 V cell with one lead lifted: the DC reading plotted, its AC component dashed beside it, and the Plot: and Show: chips above](../assets/gui-graph-series.webp)

Meters that send sub-values (such as the UT181A, the UT171 and the UT61E+ in
AC+DC V) get two more toolbar groups:

- **Plot:** picks the series the graph draws: **Main** (the meter's reading,
  under its own name where it has one: **DC** in the UT61E+'s AC+DC V; **T1**
  or **T2**, **Relative** or **Peak Max** on a UT181A) or a sub-value. It
  shows with a software [scale](#scale) too, offering **Raw**. Switching
  keeps the graph: the two series change places with their past, and the
  left Y axis moves to the new series' unit. If the meter stops sending the
  chosen sub-value, the graph returns to **Main**.
- **Show:** has one chip per sub-value, drawing or hiding its trace beside
  the plotted series. Up to four are drawn at once, in up to four units; a
  chip past that is greyed out until another trace or unit is hidden. The
  choice is saved for that meter and mode; before you make one, the first
  four are drawn. A trace switched on is drawn with its past.
- A group whose chips need more than one line is a list. **Plot:** is one
  button that opens it. **Show:** has the chips of the traces drawn, then a
  button such as **+12** that lists every sub-value, ticked while drawn. In a
  low graph one button such as **3/15** stands for them all, with the samples of
  the traces drawn. Both lists give what each series reads.
- The chips are the graph's key: the selected **Plot:** chip, every **Show:**
  chip and the ticked rows of its list carry a sample of their line, and every
  chip names its unit when the series measure more than one quantity.
- Sub-values are drawn as dashed or dotted lines. Each keeps going where the
  plotted series is over range.
- A sub-value of another quantity, such as a UT181A's frequency and period
  beside its AC voltage, gets a Y axis of its own on the right, its labels in
  the unit. Two or more right axes share one column. A window too narrow for
  them greys out the traces that need one.
- The minimap, the cursors, the Mean/Min/Max/Ref overlays, the histogram and
  the visible-window statistics follow the plotted series, on the left axis.

#### Mouse and Keys

| Action | Effect |
|---|---|
| **Ctrl + scroll wheel** or **Ctrl + two-finger scroll** (Cmd on macOS; pinch on a touchscreen or macOS touchpad) | Zoom X axis centered on cursor (2s–3600s range); leaves live mode |
| **Scroll wheel** | Scrolls the panel — the graph ignores it |
| **Click & drag** | Pan left/right through history |
| **Two-finger swipe sideways** (touchpad) | Pan left/right through history; leaves live mode |
| **Shift + click & drag** | Draw a bounding box to zoom both time and value to the selected region, every Y axis included. Release to apply; press Escape to cancel. |
| **Double-click** | Return to live mode with auto Y |
| **Click** (cursors active) | Place cursor A or B, snapping to nearest data point |
| **Right-click**, or a long press on a touchscreen | The menu for the reading and Y value clicked; see [Main Plot](#main-plot) |
| **A finger on the plot** (touchscreen) | Shows the crosshair and its readings above the finger; dragging pans |
| **Tap** (touchscreen) | Keeps the crosshair and its readings on that reading; their **×** removes them |

The graph's keys are listed under [Keyboard Shortcuts](#keyboard-shortcuts).

### Histogram

![A UT61E+ on a mains outlet with the histogram beside the plot: a minute of readings spread over 238–240.5 V, and the cursors' outline over a 20 s sag sitting below the rest](../assets/gui-graph-histogram.webp)

How the plotted series' visible readings spread, turned on by the
**Histogram** chip or `H`.

- A strip right of the plot shares its Y axis; in a graph too narrow for it, a
  band under the minimap has a value axis of its own.
- Each bar's length is its percentage of the readings, on the scale beside it.
- Hover a bar, or touch it, for its readings and count.
- The share of readings beyond the Y axis shows at the end they lie past:
  `↑` and `↓` at the strip's top and bottom, `←` and `→` at the band's ends.
  Over-range readings show as `OL` at the top or right end, as a share of
  every reading.
- The mean, reference, alarm and cursor lines carry across it.
- With both cursors placed, an outline in the cursor colour shows the readings
  from A to B on the same bins, as percentages of its own readings; its shares
  beyond the axis follow `A–B`.
- Drag the edge it shares with the plot or minimap to resize it, or Tab to
  that edge and use the arrow keys.

### Minimap

A thin strip below the main plot showing the full capture history.

- Bracket markers ([ ]) indicate the current viewport
- Markers show as small points along the bottom edge
- Overload bands mirror the main plot
- Spikes stay visible however long the session runs
- Click or drag the interior to jump to a specific time
- Swipe sideways with two fingers on a touchpad to move the viewport
- Drag the bracket edges to resize the viewport to an arbitrary time width
- Clicking near the end re-enables live mode

## Statistics

One table of **Min**, **Max**, **Mean**, **σ** (sample standard deviation)
and **∫** (the time-integral, for current and voltage: charge in Ah, mAh, …
or V·s) for each group:

| Group | Covers |
|---|---|
| **Session** | The meter's main reading since the last Reset, in the ranges the meter showed |
| **Visible** | The readings the graph shows, in the series it plots; while the graph is shown |
| **A–B** | The readings from cursor A to cursor B, with **Δ** between the two; while **Cursors** is on |

Each group's name is followed by how long its readings span and how many
there are (`1m 49s #1103`).

- **↺** (Reset) beside **Session** — clears the session's figures, integral and alarm counts
- **Alarms** — crossings of each [alarm limit](#alarm), while limits are
  set
- Stats persist across reconnects to the same meter (use Clear for full reset)
- Stats and ∫ carry across an auto-range step (Ω→kΩ); turning the dial
  starts them again
- With a software [scale](#scale) active, all of these follow the scaled
  reading, and ∫ its unit: a clamp relabelled to `A` gives charge in Ah

## Recording

- **Import…** button (`Ctrl+I`) — opens an exported CSV, JSON or replay file
  as a session of its own, with its markers: the top bar names the file, and
  the markers, notes, cursors and view can be changed and exported again. It
  replaces the session, asking first about unexported samples and markers;
  Connect leaves it for a meter. A file longer than the
  [buffer size](#settings) keeps its first readings
- **Record (●) / Stop (■)** toggle button — starting replaces the previous
  recording, asking first if it holds samples you haven't exported; the
  graph's readings are kept
- **Export…** button — saves the recording as a CSV, named after the meter,
  the mode it stayed in and the recording's start time; with nothing
  recorded, it saves the readings the graph holds. The arrow beside it
  offers JSON instead, or a replay file that
  [`--replay`](#command-line-options) plays back. A JSON or replay file also
  keeps the graph's view — time window, Y axis, mean, envelope, reference
  lines and cursors — which Import… and `--replay` put back. Under a line,
  **Marked readings, CSV…** and **Marked readings, JSON…** save only the
  readings a marker is on, one row each with its number and note, in a file
  whose name ends in `-marked`; the JSON one keeps no view, and the samples
  between the markers still count as unexported
- **Discard** button — drops a stopped recording; Export… then saves the
  graph's readings, the recording's among them while the graph still holds
  them. It asks first only for unexported samples and markers the graph has
  dropped
- Closing the window (its close button, `Ctrl+Q` or `Ctrl+W`; `Cmd+W` on
  macOS) asks first while the recording holds samples or markers you haven't
  exported; on macOS, `Cmd+Q` quits without asking
- Sample counter and duration shown while recording
- Scrollable log of the whole recording (past about a million samples, the
  latest million; export for the rest) showing timestamp, value, unit, flags
  and any sub-values, with each marker on its reading's row; with nothing
  recorded, it lists the markers alone
- **Markers** — **Mark**, or `N`, marks the reading on screen, `Ctrl+N` marks
  it and puts the cursor in its note, and clicking a marker's flag on the
  graph opens its note. To mark an earlier reading, hover its row and click
  the `+` that appears (by touch, tap the row, then tap it again), right-click
  or long-press the row for **Mark**, or use the plot's right-click menu. A
  marker's row ends with its number, note and `×` to delete it (or right-click
  its line on the plot); `Enter` keeps a note, `Esc` puts back what it said
  before. Pressing the number, or clicking or typing in the note, scrolls the
  graph to the marker
- The graph's readings and a recording each hold up to the configured
  [buffer size](#settings). Recording auto-stops when it is full.

Import… and Export… open in the folder either last picked a file in, kept
across restarts; the first time, in Documents.

A marker lasts as long as its reading is on the graph or in the recording.
With nothing recorded, markers go with the readings the graph drops (a mode
change, Clear); a recording keeps its markers across mode changes. Markers
placed before Record stay on the graph but are not part of the recording or
its export; Export… saves them with the graph's readings once the recording
is discarded. For a marked-readings file of a recording, press Record first,
then Mark each reading; a [global key](#keyboard-shortcuts), such as a foot
pedal's, marks one while another app has the focus. A replay file keeps its
markers: `--replay` puts each one back on its reading as the playback reaches
it.

**CSV format:**

```
# device: UT61E+
timestamp,mode,value,unit,range,flags,aux1_label,aux1_value,aux1_unit
2026-03-19T10:15:30.123+01:00,DC V,3.3042,V,22V,AUTO,,,
```

Meters that report sub-values add `auxN_label,auxN_value,auxN_unit` columns,
and a software [scale](#scale) adds one more such group holding the meter's
own **Raw** reading. When an exported reading carries a marker, `marker,note`
close the header, and the JSON export adds `"marker"` and `"note"` to the
marked readings. Otherwise the column layout is the same as `dmm-cli read`'s
and is described in the [CLI reference](cli-reference.md#dmm-cli-read), as is
the JSON export's one-object-per-line shape.

## Specifications

Shows per-range electrical specifications from the device manual, updated live
as the meter changes mode/range.

- **Resolution** — smallest increment the meter can display in the current range
- **Accuracy** — rated accuracy as ±(% of reading + counts). AC modes show
  separate accuracy for each frequency band (e.g., 40Hz–1kHz and 1kHz–10kHz).
  Temperature shows accuracy per sub-range (e.g., -40–0°C, 0–300°C).
- **Input Z** — input impedance (e.g., About 10MΩ), when applicable
- **Notes** — additional info like "True RMS", accuracy conditions or thermocouple type
- **Manual** — hyperlink to the manufacturer's product page

The **Specifications** checkbox of a [layout](#layout) shows the panel
there, and the **Specifications:** row in [Settings](#settings) picks its
fields. Clicking the **Specifications** heading folds the full panel to one
line and back; each layout keeps its own fold across restarts. Default:
unfolded.

**Layout behavior:**

| Layout | Display style |
|---|---|
| In a column without the graph | Full panel where the column is tall enough, else a single line |
| In the graph's column | Compact single line |
| Big meter | The same line, scaled with the reading |

The one-line forms (big meter, compact, folded) show Resolution and Accuracy
only. A reading the manual gives no range row for shows its mode's Input Z and
notes in the full panel. When no spec data is available (unsupported device or
unrecognized mode), only the Manual link is shown (if configured).

**Coverage:** UT61E+, UT61B+, UT61D+, UT161B/D/E, UT181A, UT803, UT804,
UT71A, UT71B, UT71C/D/E, ZT-5B (ANENG V05B), the Brymen BM820s and BM520s
series (Minipa ET-2517A, ET-2615A), the OWON CM2100B, CMS061 and CMS101
(UNI-T UT217A, UT217B), the Voltcraft VC920, VC940 and VC960, the Alientek
DM40 on opendm40, and Mock (the UT61E+'s figures; none in its temperature
modes).

## Alarm

**Alarm**, next to **Scale**, watches the main reading for unattended runs.
Its **▸** opens three fields:

| Field | Meaning | Left empty |
|---|---|---|
| **Low**, **High** | alarm when the reading crosses this | no limit on that side |
| **±** (Hysteresis) | how far back inside the reading must come before that limit alarms again: a value, in the limits' unit, or a percentage of the limit (`1%`) | a few counts of the meter's last digit |

**Apply**, or Enter in a field, sets the limits; **Off** stops the alarm and
keeps them for the next **Apply**. Clicking **Alarm** itself does the same in
one click, on and off; with no limit typed, it opens the fields. The graph's
right-click menu sets either limit at the Y value clicked, or removes the one
under the pointer, keeping the other. Setting limits restarts the alarm count.

A reading that crosses a limit is marked, with the limit in the marker's
note, and [Statistics](#statistics) counts the alarms. While
the reading is out it turns the error colour with a **HI LIMIT** or
**LO LIMIT** badge. The graph draws the limits as dotted lines. The hysteresis
keeps a reading hovering at a limit to one alarm; overloads don't count.

Limits are in the base unit (V, A, Ω, …), as the [scale](#scale)'s factor is,
or in the scale's unit while one is applied or a scaled file is imported. A
limit may carry a unit (`4980 mV`, `10 kohm`), which the hysteresis may then
share; a prefix alone (`4.7k`) only multiplies. They watch the quantity and
unit of the first reading after they are set, or of the unit typed: on another
quantity, or on a file's rows in another unit, the row reads **idle** until
they come back. They last for the session; an import or another meter whose
readings are in another unit turns the alarm off. Without a recording, a
marker leaves with its reading when the graph clears; the count stays.
[`dmm-cli read`](cli-reference.md#alarms) offers the same alarm as
`--alarm-high`, `--alarm-low` and `--alarm-hysteresis`.

## Scale

**Scale**, next to the remote controls, applies a software transform to the
reading — a current clamp's 10 mV/A, a shunt, a probe divider, °C to °F.
Nothing is sent to the meter. Its **▸** opens three fields:

| Field | Meaning | Left empty |
|---|---|---|
| **×** (Scale factor) | multiply the reading by this | ×1 |
| **+** (Offset) | add this afterwards | +0 |
| **→** (Unit label) | show this unit instead of the base unit, without converting the number | no relabel |

**Apply**, or Enter in a field, commits; **Off** turns scaling off and keeps
the fields for the next **Apply**. Clicking **Scale** itself does the same in
one click, on and off; with nothing typed, it opens the fields.

The reading is converted to its base unit (V, A, Ω, …) before scaling, so a
factor survives auto-ranging: a 10 mV/A clamp is `× 100 → A`. The unit
label doesn't convert the number, so the factor sets the prefix: the same
clamp in mA is `× 100000 → mA`. With no unit label the reading shows in the
base unit. Under REL, and for T1 minus T2 or a Brymen's MAX minus MIN, the
reading is a difference, so it is scaled but takes no offset: a +2.0 °C REL
reading is +3.6 °F.

The meter's own reading is kept as a **Raw** sub-value in the reading
display, the graph's **Plot:** and **Show:** groups, the recording log and
the CSV export; its **Show:** trace starts hidden. Sub-values in the same
unit as the reading (a second thermocouple, a REL reference, MIN/MAX) are
scaled with it; sub-values in another unit are left as sent.

Applying or clearing a scale resets the graph and statistics, like **Clear**,
and turns an [alarm](#alarm) off; a recording in progress continues, with
scaled values while a scale is applied and the meter's own after it is
cleared. The setting is session-only and survives disconnect, a change of
device and `Ctrl+L`.
[`dmm-cli read`](cli-reference.md#scaling-readings-in-software) offers the
same transform as `--scale`, `--offset` and `--unit`.

## Layout Modes

The window has one, two or three columns of panels by its width: two from
700 pt and three from 1300 pt unless [Settings](#layout) says otherwise. Each
number of columns has a layout of its own, so a narrow window and a wide one
can be arranged differently. In a window too small for its content, the
columns scroll and the top bar stays in place.

![One column — reading, controls, compact specifications, statistics, graph and recording stacked](../assets/gui-narrow-layout.webp)

| Layout | As installed |
|---|---|
| 1 column | Reading, specifications, statistics, graph, recording, stacked |
| 2 columns | Reading, specifications and statistics on the left; graph over recording on the right |
| 3 columns | Reading, specifications and statistics on the left; graph in the middle; recording on the right |

The reading, the statistics and the specifications each have a short form
and a full one, and are full where their column is tall enough. In the
graph's or the recording's column the reading is full first, then the
statistics, then the specifications, which stay on one line beside the
graph. In a column without either, the specifications fold first, then the
statistics.

Drag the line between two columns to resize them, and the handle between
graph and recording to share their column.

The window reopens at the size it was left, maximized if it was, and the
columns, the graph/recording divider and the histogram where they were
dragged. A size set in big meter mode or fullscreen is not kept. To start
from the default window again, remove `window_size`, `window_maximized`,
`histogram_width` and `histogram_height` from
[`settings.json`](#settings); **Reset layouts** in Settings puts the panels
and columns back.

### Layout

**Layout** in [Settings](#settings) shows one layout at a time, its
columns side by side where there is room. The tab of the layout the window
is using is marked **●**; changes to it show at once.

![The Layout section of Settings on the two-column layout: the reading, specifications and statistics in the first column's card and the graph and recording in the second's, each row with a tick and a grip](../assets/gui-layout-editor.webp)

| Control | Description |
|---|---|
| **1 column**, **2 columns**, **3 columns** | Show that layout. |
| Grip (six dots) | Drag the panel to its place, in its column or another. With the keyboard focus on it, the arrow keys move the panel. |
| Checkbox | Show or hide the panel in this layout. It keeps its place while hidden. The reading is always shown. |
| **100%** **150%** **200%** **300%** | On the Reading row: how large the reading is drawn in this layout. A narrow column holds it to what fits its width. |
| **Columns at this width:** | Give a window as wide as this one **1**, **2** or **3** columns. |
| **Reset layouts** | Restore the three layouts, the widths at which they take over and the column widths. |

Widths are in points: screen pixels divided by **Zoom** and the display's
scale. A layout showing neither the graph nor the recording is the
[big meter](#big-meter-mode).

### Big Meter Mode

![Big meter mode — a UT181A reading scaled to fill the window, with the mode line under it, its frequency and period, and the remote-control buttons](../assets/gui-big-meter.webp)

Activated when both graph and recording panels are hidden (in the
[layout](#layout) or by the toggle). The reading display scales to fill the available space —
useful as a bench-mount display or for presentations. The mode line and
sub-values move beside the reading or under it, whichever lets it grow larger.
In a window too small for all the sub-values, they scroll: with the wheel, a
finger or, once **Tab** has reached them, the arrow, Page Up, Page Down, Home
and End keys.

Use the **⊞** button (near the remote control buttons) or **Ctrl+B** to
quickly enter big meter mode — this temporarily hides graph, recording,
statistics, and specifications without changing your saved settings.
Press either again to enter **minimal mode**, which also hides the
top bar and command buttons, leaving only the reading and mode line, with
the button, as **⊟**, in the bottom-right corner. Press either a third
time to return to your normal layout. In a window too small to show the
button, **Ctrl+B** is the way out. Minimal mode shows the
[pinned sub-values](#pinned-sub-values) without the controls to change them;
a folded one over range is named in the corner. A connection problem, or a
link being reconnected, shows by the mode or under the reading. **Scale** and
**Alarm** turn on and off there with the values set in the normal layout,
which has their fields.

![Minimal mode in a wide, short window: a UT181A's T1 reading with T2 beside it, then the mode selector](../assets/gui-minimal-meter-wide.webp)

![Minimal mode in a narrow window: the mode and range selectors under the reading](../assets/gui-minimal-meter-narrow.webp)

With the graph and the recording both hidden in Settings, **⊞** and
**Ctrl+B** switch between that layout and minimal mode.

## Settings

Opened and closed with the gear icon or `Ctrl+,`; **Close settings** under the last setting, `Esc` and Android's Back close it too. Saved to `settings.json` in:

- Linux: `~/.config/dmm-tools/` (`$XDG_CONFIG_HOME/dmm-tools/` when that is set)
- macOS: `~/Library/Application Support/dmm-tools/`
- Windows: `%APPDATA%\dmm-tools\config\`
- Android: the app's private storage

[`dmm-cli config`](cli-reference.md#dmm-cli-config) shows the file and sets the settings `dmm-cli` shares: the device, the Bluetooth device, whether Bluetooth is searched, the mock mode and the language.

![The settings panel open above the reading and graph, with the device, Bluetooth device, connection, interval, buffer, layout, specifications, language, zoom, density, window, shortcuts, screen reader, theme, colour and graph-line rows](../assets/gui-settings.webp)

| Setting | Default | Description |
|---|---|---|
| **Device** | Auto-detect | Auto-detect finds the meter and saves it here; the other entries, grouped by brand, pick a model directly. Requires reconnect. |
| **Bluetooth device** | Auto (found by name) | Auto opens the first adapter or meter in range under a name the **Device** is known by. Opening the list scans; a device picked from it is opened by its address instead, after any USB cable. Takes effect on the next connect; a session on another Bluetooth device reconnects. [`dmm-cli` opens it too](cli-reference.md#devices). |
| **Mock mode** | Auto (cycle) | Only shown when Device is Mock. Pins the mock to one of the scenarios listed under [Command-Line Options](#command-line-options), or cycles through all of them but `power`, `minmax` and `autorange`. Requires reconnect. |
| **Auto-connect on start** | on | Connect to meter automatically on startup |
| **Show device name on connect (beeps)** | on | Ask meter for its name on connect. Skipped when Auto-detect already has the name, or a recording being played back names it. |
| **Look for Bluetooth devices** | on | When off, nothing scans for adapters or meters and the connection help offers no Bluetooth steps. An address given to `--adapter` is still opened. Takes effect on the next connect. |
| **Sample interval** | Every reading | **Every reading** the meter produces, at its own pace (on a UT61E+, about 10 a second over USB, 3 over Bluetooth), or at most one reading per 100, 200, 300 or 500 ms, 1 s or 2 s: the one nearest each tick. |
| **Buffer size** | 500K | Samples kept by the graph and for export alike: 100K, 500K, 1M, 2M, 5M. Applies immediately; lowering it drops the oldest points and stops a recording already past the new size. Hover shows the memory and hours each size buys; a stopped recording kept beside the graph's readings can take as much memory again. `settings.json` accepts any size from 1K to 50M. |
| **Layout** | — | Where each panel sits and which show, for one, two and three columns. See [Layout](#layout). |
| **Specifications:** **Resolution**, **Accuracy**, **Input Z**, **Notes** | on | Each shows or hides its field in the [specifications](#specifications). |
| **Language** | System | **System** follows the computer's language ([how it is chosen](setup.md#language)); the other entries name each language in itself. Applies immediately. |
| **Zoom** | 100% | UI scale (30%–300%). |
| **Density** | Touch on Android, Compact elsewhere | **Touch** makes buttons, chips and drag handles finger-sized at any zoom; **Compact** fits more on screen. Text size stays Zoom's. |
| **Full screen** | off | Android only, in place of **Hide window decorations**: hides the status and navigation bars. |
| **Keep the reading on top (picture-in-picture)** | off | Android 8 and later, in place of **Always on top**: [shows the reading over other apps](setup.md#android-experimental). Not on a phone without picture-in-picture. |
| **Hide window decorations** | off | Remove the title bar and window borders. On Linux, Alt+drag moves the window. |
| **Always on top** | off | Keep the window above all other windows. Not available on Wayland (greyed out): right-click the title bar and use the window menu instead. |
| **Shortcuts** | — | Not on Android. **Customize…** opens the [shortcut editor](#changing-shortcuts). |
| **Check for new versions** | on | Only in downloaded builds. See [Update checks](#update-checks). |
| **Screen reader updates** | 5s | How often a [screen reader](#screen-reader) speaks the reading as it changes: **Every reading**, at most once per 2, 5, 10 or 30 s, or **Never**. |
| **Only while the reading has focus** | off | Speak the reading only while the screen reader is on it, at the **Screen reader updates** pace. Makes the reading a Tab stop. |
| **Theme** | Dark | Dark, Light, or System (follows the desktop's light/dark setting, falling back to Dark if it reports none), or a [named theme](#color-customization), which brings its own colors and mode. |
| **Colors** | Default | Color preset for Dark, Light and System: Default, High Contrast, Colorblind. See [Color Customization](#color-customization) below. |
| **Graph lines** | Patterned | How sub-value lines are drawn: **Patterned** dashes and dots them so they can be told apart without colour; **Solid** draws them continuous, told apart by colour (a fourth sub-value, sharing the first one's colour, keeps its dashes). Mean, reference, envelope, cursor, marker and data-loss lines keep their patterns. |

### Update checks

A downloaded build asks GitHub's public releases API once a day whether a newer release is out for your platform, and the top bar links to it. A release hears of later releases; a dev build hears of later dev builds too, and of the release that replaces it. The request carries no information about you or your meter, but GitHub sees your IP address. Untick **Check for new versions** to stop it. Builds from source never check.

### Color Customization

**Presets.** The **Colors** row picks the palette for Dark, Light and
System. Switching presets resets their per-color overrides.

| Preset | Palette |
|---|---|
| **Default** | warm — red/pink graph line, green mean, orange cursors |
| **High Contrast** | bolder, higher-saturation colors |
| **Colorblind** | deuteranopia/protanopia safe — blue/orange/purple, avoids red-green |

| | |
|---|---|
| ![The graph in the Default preset, dark theme](../assets/gui-theme-dark.webp) | ![The graph in the Default preset, light theme](../assets/gui-theme-light.webp) |
| ![The graph in the High Contrast preset](../assets/gui-theme-high-contrast.webp) | ![The graph in the Colorblind preset](../assets/gui-theme-colorblind.webp) |

**Named themes.** Picked on the **Theme** row, each in its own mode.

| Theme | Mode | Palette |
|---|---|---|
| **Bubble Gum** | light | pink, with green text |
| **Desert** | light | sand, indigo text, teal trace |
| **Midnight** | dark | navy and moon-gold |
| **Phosphor** | dark | green-on-black CRT, amber accent |

| | |
|---|---|
| ![The graph in the Bubble Gum theme](../assets/gui-theme-bubble-gum.webp) | ![The graph in the Desert theme](../assets/gui-theme-desert.webp) |
| ![The graph in the Midnight theme](../assets/gui-theme-midnight.webp) | ![The graph in the Phosphor theme](../assets/gui-theme-phosphor.webp) |

**Per-color editing.** Expand **Customize colors** for a swatch per color;
click one for a picker, whose hex field copies or takes a pasted `#RRGGBB`.
The swatches after an arrow follow the color before it, keeping their offset
from it, until you pick one; **↺ relink** makes it follow again. Changes apply
to the theme or mode in use, and **Reset colors** discards them. The same
colors can be set in `settings.json` — see [Color fields](#color-fields).

**Save as theme…** writes the colors on screen to a theme file; one saved in
your themes folder joins the **Theme** row.

![The Customize colors swatch rows with one swatch's picker open, showing its RGB values, saturation square, hue strip and hex field](../assets/gui-color-customization.webp)

### Theme files

A theme is a JSON file in the `themes` folder next to
[`settings.json`](#settings), read each time Settings opens;
delete the file to remove it. One named like a built-in theme replaces it.

```json
{
  "name": "My Theme",
  "mode": "dark",
  "colors": { "background": "#10172E", "text": "#C9D4F2", "accent": "#F2C14E" }
}
```

`colors` takes the [color fields](#color-fields); one left out comes from
`preset` (`Default`, `HighContrast` or `ColorblindSafe`; Default if absent).
The built-in themes in [`crates/dmm-gui/themes`](../crates/dmm-gui/themes) are
examples.

## Keyboard Shortcuts

Press `?` or `F1`, or click the `?` button in the top bar, to open an in-app reference of keyboard shortcuts and graph gestures.

The keys below are the defaults. Those with a **Name** can be changed —
see [Changing shortcuts](#changing-shortcuts) — and the in-app help and the
hovers show the keys in force. An action with no key gets one the same way,
and is listed in the help once it has.

### General

On macOS, `Cmd` replaces `Ctrl` in the shortcuts below, and the in-app help
shows the macOS spelling.

| Shortcut | Action | Name |
|---|---|---|
| `Ctrl+O` | Connect / Disconnect | `connect` |
| `Space` | Pause / Resume (when connected) | `pause` |
| `Ctrl+L` | Clear graph & statistics | `clear` |
| `Ctrl+R` | Toggle recording | `toggle_recording` |
| `Ctrl+B` | Cycle big meter mode (off / full / minimal) | `big_meter` |
| `Ctrl+,` | Show or hide Settings | `settings` |
| `Ctrl+T` | Toggle always on top (not on Android; not available on Wayland — right-click the title bar instead) | `always_on_top` |
| `Ctrl+D` | Toggle window decorations | `decorations` |
| `Ctrl+E` | Export CSV… | `export` |
| none | Export JSON… / replay… | `export_json` / `export_replay` |
| none | Export marked readings, CSV… / JSON… | `export_marked_csv` / `export_marked_json` |
| `Ctrl+I` | Import a file… | `import` |
| `N` | Add a marker at the reading on screen | `add_marker` |
| `Ctrl+N` | Add a marker and write its note | `add_marker_note` |
| `F11` (`Ctrl+Cmd+F` on macOS) | Toggle fullscreen | `fullscreen` |
| `Cmd+M` (macOS) | Minimise window | fixed |
| `Ctrl+Plus` / `Ctrl+Minus` | Zoom in / out | fixed |
| `Ctrl+0` | Reset zoom to 100% | fixed |
| `Ctrl+Q` | Quit | fixed |
| `Ctrl+W` | Close the help overlay, or quit when it is closed | fixed |
| `?` / `F1` | Toggle keyboard & mouse help overlay | `help` |
| `Esc` | Close the help overlay or Settings | fixed |

### Graph navigation

| Shortcut | Action | Name |
|---|---|---|
| `[` / `]` | Cycle to shorter / longer time window preset | `graph_window_shorter` / `graph_window_longer` |
| `Left` / `Right` | Scroll view (exits live mode) | `graph_scroll_back` / `graph_scroll_forward` |
| `Home` | Jump to start of data | `graph_start` |
| `End` | Jump to live mode | `graph_live` |
| `Ctrl+Left` / `Ctrl+Right` | Go to the previous / next event: a marker, a trigger, a gap or an overload, a cursor | `graph_event_previous` / `graph_event_next` |
| `Shift+Left` / `Shift+Right` | Go to the previous / next marker | `graph_marker_previous` / `graph_marker_next` |
| none | Go to the previous / next trigger | `graph_trigger_previous` / `graph_trigger_next` |
| none | Go to the previous / next gap or overload | `graph_break_previous` / `graph_break_next` |
| none | Go to cursor A / B | `graph_cursor_a` / `graph_cursor_b` |

A key that goes somewhere centres the view on it, leaving live mode, and
draws it heavier for a moment. The step is counted from the last place
reached, or from the newest reading in live mode and the middle of the view
once it is scrolled. Triggers and cursors are gone to while they are drawn:
with **Ref** and **Triggers** on, and with **Cursors** on.

### Graph overlays

| Shortcut | Action | Name |
|---|---|---|
| `M` | Toggle the mean line | `graph_mean` |
| `X` | Toggle the min/max band | `graph_min_max` |
| `H` | Toggle the histogram | `graph_histogram` |
| `R` | Toggle reference lines, and put the caret in the values field | `graph_ref` |
| `T` | Toggle trigger markers (needs reference lines on) | `graph_triggers` |
| `C` | Toggle cursors | `graph_cursors` |

A key without `Ctrl` types into a focused text field instead. `Space`, the
arrows, `Home` and `End` also belong to a focused button, slider or list;
with the graph itself focused the arrows, `Home` and `End` act on it. Press
`Escape` to release the focus.

### Changing shortcuts

**Customize…** in the help's title row, or in Settings' **Shortcuts** row,
lists each action with its keys; a change applies at once and is saved with
the settings. It is not offered on Android.

| Control | What it does |
|---|---|
| A key | Click it, or press `Enter` on it, then press the key or mouse side button to use instead, with any of `Ctrl`, `Shift`, `Alt` and the Windows key held; `Esc` cancels. `Delete` or `Backspace` removes it while it has the keyboard focus, reached with `Tab` |
| **×** | Removes the key it is joined to |
| **+** | Adds a key the same way; an action can have several, or none. Where global keys are available it first offers **Add a key** and **Add a global key…** |
| A global key on Wayland | Click it, or press `Enter` on it, to change it in the desktop's shortcut settings, or in the desktop's dialog where it has no such settings |
| **↺** | Puts the action's default keys back; shown on a changed action |
| **Replace** / **Cancel** | Shown when the key pressed is another action's: **Replace** takes it from that action |
| **Keys saved for other meters** | The keys of buttons the current meter does not have, each with **Remove** |
| **Reset shortcuts…** | Puts every action's default keys back, after a confirmation; in the title row here and in the help, while any key is changed |
| **Done** | Returns to the help |

**Meter buttons** lists the buttons of the connected meter, or of the model
picked in **Device**.

Some keys can't be given to an action ([Shortcut fields](#shortcut-fields)).
A mouse's Back and Forward buttons act wherever the pointer is over the
window. Its other buttons can't be given to an action, unless the mouse's
own software makes them send a key.

A **global key** also works while another app has the focus, and no other
app receives it while `dmm-gui` runs. To turn a key into a global key or
back, remove it and add it again. Global keys are available on Windows, on
macOS, and on Linux in a Wayland session on a desktop with the global
shortcuts portal, such as GNOME 48 and later or KDE Plasma 6, or in an X11
session.

A key added by pressing it is the key at that place of the keyboard: after
a change of keyboard layout that key answers, whatever it types. Windows,
macOS and an X11 session hold a global key the same way. Keys are written
as the keyboard layout in use prints them.

On Wayland the desktop picks a global key: **Add a global key…** opens the
desktop's own dialog, where the key is chosen.

## Command-Line Options

All options override saved settings for the current session only.
[Settings](#settings) marks an overridden value with its option, as in
"Auto-detect (--device)"; picking another value there clears the override and
saves the new one.

| Option | Description |
|--------|-------------|
| `--device <ID>` | Meter model to connect to (e.g., `ut61eplus`, `ut181a`, `mock`), or `auto` (default). `--help` lists them. |
| `--adapter <SERIAL_PATH_OR_ADDRESS>` | Select a specific adapter when more than one is reachable. Use the serial number or HID path of a USB cable, or the address of a Bluetooth adapter or meter, from `dmm-cli list` output. |
| `--no-bluetooth` | Turn off Bluetooth scanning for this session, whatever **Look for Bluetooth devices** is set to. |
| `--mock-mode <MODE>` | Pin mock device to a specific mode (only with `--device mock`, or the mock picked in Settings). Modes: dcv, acv, ohm, cap, hz, temp, dcma, ohm-ol, ncv, acv-hz, temp2, temp-diff, temp-diff-rev, noise, power, minmax, autorange. |
| `--replay <FILE>` | Play back a replay file — saved by [Export…](#recording) or `dmm-cli read --format replay` — instead of connecting to a meter. The last reading stays on screen once the recording has ended. |
| `--import <FILE>` | Open an exported CSV, JSON or replay file, with its markers, instead of connecting to a meter. Connect leaves it for a meter. |
| `--theme <THEME>` | Theme override: `dark`, `light`, `system`, or a named theme such as `midnight`. |
| `--renderer <RENDERER>` | Graphics renderer: `wgpu` (default) or `glow` (OpenGL, better compatibility on older GPUs). If wgpu fails at startup, glow is tried automatically. |
| `--completions <SHELL>` | Print a completion script for `bash`, `elvish`, `fish`, `powershell` or `zsh` and exit. Install it as in [dmm-cli completions](cli-reference.md#dmm-cli-completions), naming it after `dmm-gui`. |
| `-V`, `--version` | Print version and exit. |
| `-h`, `--help` | Print help and exit. |

When started from a terminal, dmm-gui logs there as [dmm-cli](cli-reference.md#environment-variables) does, with `RUST_LOG` setting the filter.

## Accessibility

### Visual

- Theme-aware colors with WCAG 2.1 AA contrast ratios (≥4.5:1 text, ≥3:1 graphical elements). Minimum 11 pt font; status flags are bold as well as coloured.
- Secondary text (the mode line under the reading, sub-value labels, toolbar and hint captions) has its own per-preset color that meets the same 4.5:1 bar as the primary text.
- The built-in named themes meet the same bars.
- Every button, link, toggle, and setting has a hover tooltip saying what it does.

### Keyboard

- Every feature is reachable from the keyboard. See [Keyboard Shortcuts](#keyboard-shortcuts) for the full list.
- Tab and Shift+Tab cycle through every control in visual order, with a visible focus outline.
- Custom widgets respond to arrow keys when focused: **Left/Right** pans the graph minimap and moves the line between two columns, **Up/Down** moves the line between graph and recording, and the arrow keys move the histogram's edge and, in the [Layout](#layout) settings, a panel by its grip. Inside the Customize colors popup, the saturation/value square and the hue gradient also accept arrow keys.
- The mode and range dropdowns under the reading, and the Settings **Device**, **Bluetooth device** and **Language** lists, open on Enter or Space; Up/Down move, Enter picks, Esc or Tab closes. In the **Device** list, Left/Right move to the next column. The graph's **Plot:** list works the same. So do the lists under **📌** and the graph's **Show:**, which stay open as Enter or Space ticks a value.
- Text inputs (Y axis min/max, envelope window seconds, reference values) carry hint text that screen readers announce as the field name.
- The `?` help overlay and the **What's New** window keep focus inside while open and return it to the control that opened them when closed.

### Screen reader

Screen reader support is built on [AccessKit](https://accesskit.dev/) and exposed through each platform's native accessibility API: AT-SPI on Linux (used by [Orca](https://orca.gnome.org/)), UI Automation on Windows, and NSAccessibility on macOS. Reports of what does and doesn't come through as expected are welcome.

- Every button, toggle, text field, and custom widget has a spoken name; icon-only buttons, color swatches, the graph minimap and the resize bars announce what they do instead of their glyph or color.
- Toggle buttons like HOLD, REL, RANGE, AUTO, MAX/MIN, PEAK, the graph's LIVE button, **Scale** and **Alarm** announce whether they are on or off. The **▸** beside **Scale** and **Alarm** announces as "Scale settings" or "Alarm settings", expanded or collapsed.
- The **Device** list announces each meter by its full name, brand included (a brand heading shows it once on screen), and a real meter's support level.
- The graph toolbar's **Plot:** chips and list entries announce as "Plot \<name\>" radio buttons and its **Show:** ones as "Show \<name\> trace" toggles.
- The reading is one item for a screen reader, its units said by name (millivolts, kilohms), spoken as it changes, at most once per **Screen reader updates** interval ([Settings](#settings)); a change of mode is spoken at once, except under **Never**, and a lost connection always is. Under **Never**, the reading a screen reader reads on demand is at most 5 s old. With Narrator's cursor left on the reading, each change is read twice, unless **Only while the reading has focus** is on. Active status flags (HOLD, REL, MIN, MAX, AUTO, ...) are spoken alongside the value so toggling them via the on-device buttons gives audible confirmation. A reading passed through a software [scale](#scale) ends with ", software scaled"; one past an [alarm limit](#alarm) with ", above the high limit" or ", below the low limit".
- Sub-values are spoken after the mode, MIN/MAX times included: the [pinned](#pinned-sub-values) ones, whatever the window shows. Under **Automatic** they are the first four, or all with five or fewer. An unpinned value that is over range, or a COMP that fails, is spoken by name while it lasts. The other rows on screen are items to read one by one, each changing at most once per **Screen reader updates** interval; **▾ 11 more** brings up the folded ones.
- The graph announces a one-line summary of what it's showing: which series is plotted, time window, Y-axis range, number of samples, the sub-value traces drawn beside it, whether it's following live, and the most recent reading (using the same digit string the sighted user sees) — or that the meter is currently over range. The summary updates whenever any of those change.
- A key that goes to a place on the graph speaks what is there: a marker's number and note, a gap, an overload, a trigger and its direction, a cursor.
- The window tells the screen reader which language its text is in; the **What's New** window, whose notes are in English, says English. Narrator speaks in the voice chosen in its own settings whatever the window says: pick a voice for the app's language to hear its text in it. Narrator's own words, such as "button" or "checked", follow the Windows display language.
- The top bar, main content area, and connection status region are exposed as Toolbar, Main, and Status landmarks for flat-review navigation (e.g. Orca+Ctrl+Shift+L on Linux).

### Known limitations

- There is no per-sample keyboard navigation inside the graph — you can't step from one data point to the next and hear each value spoken. Use the Statistics panel for min/max/average and the Recording panel's sample list for point-level readings; the sample list is a scrollable text log that screen readers read row by row, for the rows scrolled into view.
- Graph measurement cursors (A/B) can only be placed by clicking on the plot.
- In the **Customize colors** popup, the RGBA fields need Enter to enter edit mode, then Up/Down to change the value; mouse drag remains the fastest way to pick a color.

## Appendix

### Color fields

Colors can be edited directly in `settings.json` using hex strings
(`#RRGGBB` or `#RRGGBBAA`), per theme mode, and per named theme under
`named`:

```json
{
  "color_preset": "Default",
  "color_overrides": {
    "dark": {
      "background": "#1B1B1B",
      "graph_line": "#64C8FF"
    },
    "light": {
      "graph_line": "#0050A0"
    },
    "named": {
      "Midnight": { "accent": "#FFB000" }
    }
  }
}
```

Available color fields, which a [theme file](#theme-files) takes too:

- **UI chrome:** `background`, `frame` (top bar and reading panel), `text`, `reading` (the reading and sub-values), `weak_text`, `heading` (panel headings), `button`, `border`, `accent`
- **Graph:** `graph_line`, `graph_gap`, `graph_mean`, `graph_ref`, `graph_crossing`, `graph_cursor`, `graph_envelope`, `graph_overlay_1`, `graph_overlay_2`, `graph_overlay_3`, `plot_background`, `graph_crosshair`, `graph_marker`
- **Status:** `status_ok`, `status_warning`, `status_error`, `status_inactive`
- **Minimap:** `minimap_viewport`

Derived colors auto-track their base: cursor dim/delta from `graph_cursor`, minimap line from `graph_line`, recording warning from `status_warning`, button hover/active from `button`, plot grid and axis labels from `text`; `frame`, `reading` and `heading` default to `background`, `text` and `weak_text`. `text` also governs button captions and headings, and `accent` selected toggles and chips, links, focus rings and selected text; left unset, both keep egui's defaults. `border` is set by the High Contrast preset and the named themes; left unset, it is egui's.

### Shortcut fields

`keybindings` in `settings.json` is where the editor under [Changing
shortcuts](#changing-shortcuts) saves, and can be written by hand. It gives
an action the keys listed for it, in place of its default keys:

```json
{
  "keybindings": {
    "add_marker": ["N", "F13"],
    "toggle_recording": ["Ctrl+Shift+R", "Global+F16"],
    "graph_histogram": []
  }
}
```

The actions' names are in the **Name** column under [Keyboard
Shortcuts](#keyboard-shortcuts). An empty list leaves the action without a
key, and an action not listed keeps its defaults. The file is read when
`dmm-gui` starts.

A meter button is `meter:` and its **Name** under [Remote
Control](#remote-control), the word [`dmm-cli
command`](cli-reference.md#dmm-cli-command) takes, which also names the keys
of the mode dropdown: `"meter:hold": ["F14"]`. It has no default key. The key
does what a click on the button would on whichever meter is connected; a
meter without that button, or a reading it is not shown for, gets a message
instead.

A key is written as its modifiers, then the key, joined with `+`:
`Ctrl+Shift+N`, `Alt+Left`, `F13`, `[`, `Space`, `Ctrl+Mouse4`.

- **Modifiers:** `Ctrl` and `Cmd` both mean Ctrl on Linux and Windows and
  Cmd on macOS; `Shift`; `Alt`; `MacCtrl` is the Control key of a Mac. `Win`
  and `Super` both mean the Windows key, written first (`Win+Shift+I`), and
  Cmd on macOS.
- **Keys:** a letter, a digit, `F1`–`F35`, a punctuation key as typed (`[`,
  `,`, `?`) or by name (`Plus`, `Minus`, `Backslash`), and `Space`, `Left`,
  `Right`, `Up`, `Down`, `Home`, `End`, `PageUp`, `PageDown`, `Insert`,
  `Delete`, `Backspace`.
- **Global keys:** `Global+` before all of it, as in `Global+F16` or
  `Global+Ctrl+Alt+R`. Where the system holds no such key for `dmm-gui`, it
  works as a key without `Global+`. The editor writes `Global~` and a
  number (`Global~1a2b3c4d`) for a key a Wayland desktop picks, and `Global`
  alone asks for one too; keep it as written. On Wayland a `Global+` key is
  the key the desktop is asked to prefer.
- **Place:** the editor adds `@` and the name of the key a US keyboard has
  where the key was pressed: `A@Q` is `A` pressed where a US keyboard has
  `Q`, as on AZERTY. A global key's place is written where it is not the
  key's own (`Global+Ctrl+A@Q`). A key without a place answers to whichever
  key types it, except a global key on Windows and macOS, held at the key's
  US place. Wayland doesn't use the place.
- **Mouse side buttons:** `Mouse4` is the Back button, shown as **Mouse
  back**, and `Mouse5` the Forward button, in a key's place. No other mouse
  button can be listed.
- **Not available:** `Esc` and `Enter` alone, `Tab` with any modifiers or
  none, `Ctrl` with `C`, `X`, `V`, `Z`, `Y` or `A`, and the keys marked fixed.
- A key listed for an action is taken from the action that has it by
  default. Listed for two actions, it works for one of them.
- A key without `Ctrl`, `Cmd`, the Windows key or, except on macOS, `Alt`
  that is not a function key or a mouse button types into a focused text
  field instead. `Space`, the arrows, `Home`, `End`, `Page Up` and
  `Page Down`, and the keys of `pause`, `help` and the graph actions, are
  left to any focused button or field.

A key that can't be used is skipped; `RUST_LOG=warn dmm-gui`, started from a
terminal, says which.

## See Also

- [CLI reference](cli-reference.md) — command-line tool documentation
- [Setup guide](setup.md) — build prerequisites, udev rules, first-run
  instructions
- [Supported devices](supported-devices.md) — full compatibility list and device families
