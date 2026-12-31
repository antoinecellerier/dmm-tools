# Future Improvements

Ideas for features that would add meaningful value to the tool. Organized by category with rough complexity estimates. None of these are committed — they're here to capture intent and help prioritize. Ideas looked into and set aside, with the reasons, are in [future-improvements-ruled-out.md](future-improvements-ruled-out.md).

Contributions and feedback welcome via [GitHub Issues](https://github.com/antoinecellerier/dmm-tools/issues).

---

## Monitoring & Alerts

### Pass/fail testing mode

**Complexity:** Medium

Define a nominal value and tolerance (e.g., `5.0V +/-2%` or `4.9V..5.1V`), display live pass/fail status with color coding. Log results to CSV with timestamps. The alarm limits (`dmm-cli read --alarm-*`, the GUI's Alarm) already judge readings against a range and mark the breaches; this would add the tolerance form and a verdict per test.

Use cases: production testing, incoming inspection, calibration verification.

### A sound on an alarm

**Complexity:** Low-medium

The GUI's Alarm marks each crossing and shows a badge but makes no sound; the CLI has `--alarm-bell`. A short tone needs an audio crate in the GUI (`cpal` reuses crates already in the lock), which brings the ALSA headers into the Linux build and `libasound.so.2` into its runtime.

Use cases: an unattended run where nobody is watching the screen.

---

## Multi-Meter Support

### Simultaneous dual-channel display

**Complexity:** High

Connect two meters and display both with a synchronized timeline — overlaid or stacked graphs. Derived math channels (e.g., V \* A = W for power measurement).

- CLI: multiple `--device` / `--adapter` pairs
- GUI: split or overlaid graph view with per-channel controls

Use cases: power measurement (voltage + current simultaneously), differential measurements, comparison testing.

### Detection on every cable plugged in

**Complexity:** Medium

Under `auto`, detection probes the first adapter found. Probing each one would find a second meter without `--adapter` ([detection design](detection-design.md)).

### Power meter's per-axis ranges (Alientek DM40)

**Complexity:** Medium

The DM40's power meter autoranges its V and I channels separately, and the meter's Power Settings menu sets each one — V 6V/60V/600V/1000V, A 600µA to 10A, each with AUTO. The SCPI is there on both links: `POWer:VOLTage:RANGe` and `POWer:CURRent:RANGe` take a rung or `AUTO`, the poll already reads both replies every cycle (for the reading's unit), and `CONFigure:POWer` takes the pair. dmm-tools offers no control: `Setting::Range` is single-axis by design, and both consumers assume one live choice per list (the CLI prints the first current choice as live; the GUI readout picks the marked one), so the two axes cannot share the range dropdown.

The shape that fits: two settings, `vrange` and `irange`, with the poll's `AUTO/MAN, value` pair carried on the reading (a code in `range_raw`, the pair named in `range_label`), so the GUI's re-listing key sees a change made on the meter. The GUI hides the range readout outside the power meter; there, two readouts (`V [Auto ▾]`, `A [Auto ▾]`) take its place. A cheaper stopgap is four context-key commands that step each axis like the AUTO key and return it to autorange; the remote row draws those for free, but they cannot pick a rung directly. Today `range` and `auto` are refused in the power meter (`NoRanges`).

Staged, the lib and CLI half is a day's work and hardware-verifiable on its own; the GUI readouts are the larger half.

### Reconnects that try the detected meter first

**Complexity:** Low

A GUI session that detected its meter runs the whole cascade again on every reconnect. Trying the entry it found first, then falling back to the cascade, would bring a dropped link back sooner.

---

## Data Analysis

### What REL, HOLD and MAX/MIN do to the statistics

**Complexity:** Low, once decided

The session figures and the integral restart when the mode or the quantity changes, and never look at the meter's flags. On most meters REL, HOLD and MAX/MIN are only flags, so a difference under REL, the frozen value under HOLD and the stored extreme a UT61+ sends under MAX/MIN or Peak ([UT61E+ spec](research/ut61eplus/reverse-engineered-protocol.md)) all count as fresh readings. A UT181A restarts on REL, but only because it sends REL as a mode of its own.

Needs a decision on each:

- REL: restart the figures when it is turned on or off, which clears the run so far, skip its readings, which leaves no statistics under REL, or keep counting them.
- HOLD: skip the readings until it is released, or keep counting them.
- MAX/MIN and Peak: the same choice, for the meters that send the stored value in place of the live one.

Use cases: a charge total or a mean that stays right when someone presses a key on the meter mid-run.

### Allan deviation

**Complexity:** Low-medium

Compute and display Allan deviation (ADEV) — the standard metric for measurement stability vs. averaging time. Shows how long to average for a given precision. Open question: whether it docks beside the trace as the histogram does (`graph/histogram.rs`), with its result cached on the readings as the histogram's is (`graph/figures.rs`).

Use cases: precision measurement, oscillator characterization, sensor evaluation.

---

## Software transforms

Software-side transforms re-express or derive readings on the PC rather than in
the meter. The entries below are candidates from a 2026-09 survey of bench DMM
math menus, community loggers' math channels and handheld conventions
([Sources](#sources)). The one single-channel transform every source shares and no supported
meter does for itself, a linear scale with a unit relabel (clamp mV/A, shunt,
probe divider, sensor maps), is in place: the CLI's `--scale --offset --unit`
and the GUI's Scale row; see
[Scaling readings in software](cli-reference.md#scaling-readings-in-software)
and [Scale](gui-reference.md#scale). A software REL is
[ruled out](future-improvements-ruled-out.md#a-software-rel).

The planned transforms fit "Derived series model" in
[architecture.md](architecture.md#design-decisions). One that produces a new
quantity is appended as a sub-value, which the graph's Plot: / Show: chips and
the CSV aux columns already handle. Where it goes is chosen explicitly (a
future `--as LABEL` flag / "as" combo box), never inferred.

### Moving average / smoothing

**Complexity:** Low

Window-N average of the main reading, exposed as a derived series (Keysight
"Smoothing", SmuView "Moving average", TestController Average/FilterLP). The
graph already offers a mean line and a min/max envelope, so this is only worth
building if users want the smoothed value itself in the statistics panel and
the CSV.

Use cases: noisy sensors, slow thermal drift.

### dBV / dBm

**Complexity:** Low-medium

20·log10(V) and 10·log10(V² / R / 1 mW), the latter against a configurable
reference impedance (UT181A presets 4–1200 Ω, Fluke defaults to 600 Ω).
Offered only in voltage modes.

Use cases: audio and RF level checks on meters without a dB function (UT61E+).

### Percent deviation

**Complexity:** Low

(x − nominal) / nominal × 100 (Fluke REL %, Keysight %, Keithley percent).
Overlaps the Pass/fail testing mode item above; worth considering as part of
that item rather than a separate control.

Use cases: tolerance checks.

### Formula transform

**Complexity:** Medium

A free-form expression as a second mode of the same Scale control
(`--formula '20*log10(x)' --unit dBV`, a (Linear)(Formula) chip pair in the
GUI). Variables are named from series labels: `x` for the main reading in base
units, then `frequency`, `t2`, …, with a second meter's series prefixed `m2_`.

The evaluator must live outside `dmm-lib`, which stays self-contained. Checked
2026-09: exmex (MIT OR Apache-2.0, maintained) is the candidate.
evalexpr is AGPL-3.0-only after 11.3.1, which this GPL-3.0-or-later workspace
can't take; fasteval is unmaintained since 2020 and meval calls itself a toy.

Use cases: thermistor β equations, dB, anything non-linear.

### Two-channel math

**Complexity:** High

V × I, A − B and similar across two meters. Depends on
[Simultaneous dual-channel display](#simultaneous-dual-channel-display) for
timestamp-aligned frames; given those, "Derived series model" in
[architecture.md](architecture.md#design-decisions) needs no new concept to
express it.

Use cases: power, differential temperature with two single-input meters.

### Per-mode transforms

**Complexity:** Medium

A transform is applied to every reading regardless of what the dial is on,
so a clamp factor set up for mV DC also scales the ohms reading after a
dial turn, and a `--unit` relabel hides the unit change that would otherwise
reset the statistics. Binding a transform to the mode and base unit it was
defined for — applying it only while the meter is in that mode, and showing
it as armed but idle otherwise — is the prerequisite for any persistence or
preset, since a stored factor is only safe once it cannot fire on the wrong
quantity.

Use cases: leaving a clamp factor configured while using the meter for other
checks; presets that survive a dial turn.

### Named transform presets

**Complexity:** Low

Explicitly applied presets (`--preset clamp10`, a preset combo box in the GUI)
rather than persisting the last transform, so a stale factor is never silently
applied at startup.

Use cases: recurring bench setups.

### Sources

The survey's sources, cited for the transforms and math channels each offers.

Handhelds:
- [Issue #5 comment with the UT181A vendor-app screenshots](https://github.com/antoinecellerier/dmm-tools/issues/5#issuecomment-5507498410)
- [UT181A operating manual](https://www.batronix.com/pdf/uni-t/UT181A-Manual-English.pdf)
- [Fluke 287/289 users manual](https://assets.fluke.com/manuals/287_289_umeng0100.pdf)
- [Fluke 52 II dual thermometer](https://www.fluke.com/en-us/product/temperature-measurement/ir-thermometers/fluke-52-ii)
- [Fluke: using accessory current clamps with DMMs](https://www.fluke.com/en-us/learn/blog/clamps/using-accessory-current-clamps-with-fluke-dmms)

Bench meters:
- [Keysight Truevolt math scaling](https://rfmw.em.keysight.com/bihelpfiles/Truevolt/WebHelp/US/Content/__E_Features%20and%20Functions/Math-Scaling.htm)
- [Keysight 34401A math functions KB](https://docs.keysight.com/kkbopen/can-i-have-multiple-math-functions-null-min-max-db-dbm-limit-on-at-the-same-time-on-the-34401a-588262739.html)
- [Keithley DMM6500 review (lygte-info)](https://lygte-info.dk/review/DMMKeithley%20DMM6500%20UK.html)

Logging software:
- [TestController math channels](https://lygte-info.dk/project/TestControllerMath%20UK.html)
- [TestController EEVblog thread](https://www.eevblog.com/forum/testgear/program-that-can-log-from-many-multimeters/)
- [SmuView manual](https://knarfs.github.io/doc/smuview/0.0.4/manual.html)
- [PicoLog 6 math channels](https://www.picotech.com/library/knowledge-bases/data-loggers/picolog-6-math-channels)
- [FlukeView Forms](https://www.fluke.com/en-us/product/fluke-software/fluke-fvf-sc2-flukeview-forms-software)
- [UNI-T UT61E software (lygte-info review)](https://lygte-info.dk/review/DMMUNI-T%20UT61E%20UK.html)
- [curioustech UT181A Windows app](https://www.curioustech.net/ut181a.html)
- [QtDMM](https://github.com/qtdmm/qtdmm)
- [UT61E-Toolkit](https://github.com/Jakeler/UT61E-Toolkit)
- [ut61e_plus_logger](https://github.com/kevontheweb/ut61e_plus_logger)

---

## Lab Integration & Automation

### Network measurement server

**Complexity:** Medium-high

Expose live measurements over TCP as newline-delimited JSON (e.g., `dmm-cli serve --port 5025`). Clients connect and receive a stream of measurement objects.

Use cases: LabVIEW/Python script integration, Grafana dashboards, headless Raspberry Pi monitoring setups, custom test automation.

### MQTT publishing

**Complexity:** Low-medium

Publish measurements to an MQTT broker for integration with IoT and lab automation ecosystems.

Use cases: Home Assistant, Node-RED, InfluxDB/Grafana pipelines, multi-meter aggregation.

---

## Data Replay & Export

### Compare against an imported run

**Complexity:** Medium

An import replaces the session. Overlaying a saved run on the live graph instead — a reference boot sequence against today's, say — needs a second trace with its own time alignment (start, a marker, a threshold crossing) and its own chip in the toolbar, and leaves the live session's statistics and recording alone.

Use cases: checking a board's power-up against a known-good capture; regression testing a firmware change.

### Graph image export

**Complexity:** Medium

Export the current graph view as PNG or SVG for reports and documentation.

Use cases: test reports, lab notebooks, sharing results.

### Export without the save dialog

**Complexity:** Low-medium

Every export asks where to save. A second set of export actions could write the file under its default name straight away, in the last folder used, as the Android app already does in a folder of its own; the toast would name the folder. Open points: where the first file goes before any folder was picked, and a name already taken, since the default name carries the first reading's time and a second export of the same recording would replace the first.

Use cases: a foot switch or a global key that saves without leaving the app in front.

### Export without freezing the window

**Complexity:** Medium

The GUI renders an export on the UI thread once its save dialog returns (`app/export.rs`), so the window stops for as long as the render takes: a fraction of a second at the default Buffer size, seconds at a few million samples. Moving the render off the UI thread needs the pinned samples shared with that thread rather than borrowed from the store.

---

## Graph Enhancements

### Placing markers in the CLI

**Complexity:** Low

The GUI marks readings (`N`, `Ctrl+N`) and exports the markers as `marker,note` CSV columns and JSON keys. `dmm-cli read` writes the markers a played-back file carries and one at each alarm breach, but has no way for the user to place one. Pressing Enter, with optional typed text, would mark the latest reading through the same writers in `dmm_shared::export`.

### The graph's readings in the recording log

**Complexity:** Low

With nothing recorded the log lists only markers, though the graph's full readings are kept for Export…. A toggle showing them there would let the log's `+` mark any of them, as it does a recording's.

### Touchpad gestures on Linux and Windows

**Complexity:** Low

A pinch on a Linux touchpad never reaches the app: winit 0.30 delivers no gesture events there. winit 0.31 adds them on Wayland, so once eframe moves to it a pinch could zoom the graph through the handler a touchscreen pinch already uses. X11 stays without.

On Windows winit has no touchpad gesture events, in 0.30 or so far in 0.31 ([winit#4602](https://github.com/rust-windowing/winit/issues/4602)). A precision touchpad is expected to send a pinch as Ctrl+wheel, which zooms the graph, and a sideways swipe as horizontal scroll, which pans it; native gestures matter only if the [check on a Windows laptop](verification-backlog.md#input-across-platforms) finds otherwise.

### More entries in the plot's right-click menu

**Complexity:** Low

The plot's right-click menu (`graph/menu.rs`) works on the point clicked and on the marker, reference line or limit line under it, and opens scoped on the value axis, the time axis and a marker's flag. Candidates: Back to live / Reset zoom, which repeat the double-click and `End`, and the right axes, where only hiding that series (the Show: chips) would apply.

The menu searches only the plotted series, so where only sub-values are drawn it has no reading to offer. Searching the drawn sub-values too would give it one.

Neither the menu nor the log row's `+` is reachable from the keyboard, so only `N` and `Ctrl+N` mark readings without a pointer. Opening the menu with `Shift+F10` or the Menu key on the focused plot would give the keyboard a way to earlier readings.

### Rendering the meter's other reported conditions

**Complexity:** Medium

Overloads are drawn as a filled band, distinct from the dashed edges used for
data loss (see [Main Plot](gui-reference.md#main-plot)). Several other states
the meter reports are still drawn as ordinary readings:

- NCV — the level plots as steps on its own whole-number axis. It could be
  drawn as a band instead.
- HOLD — the display is frozen, so the same value repeats and draws as a
  flat live trace.
- MIN / MAX / peak — the meter is showing a stored extreme, not the
  present reading.
- REL — values are deltas from a reference rather than absolutes.
- `lead_error` — lead placement is wrong, but the reading still plots.

Splitting data loss by cause would help too: pause, connection loss and a
sample interval longer than the gap threshold all render identically today,
though the App knows which occurred when it calls `Graph::push_data_loss`.

Once several *filled* kinds coexist, hue stops being enough to tell them
apart. Hatched fills are the non-colour answer; `egui_plot` fills only in a
flat colour, so the stripes would be hand-painted.

Use cases: telling "the meter said something unusual" apart from "the meter
said nothing", without having to cross-check the recording.

### Cursor readouts clear of lines and the trace

**Complexity:** Low

A cursor readout can land on the trace: it takes a corner the trace crosses before a row further out, and it ignores marker and cursor lines (`graph/labels.rs`). Next to a marker at a step in the trace, it sits on the step with the marker's line through it. Weighing a row further out against a crossed corner, and stepping along the row past the lines as the mean and reference labels do, would keep it clear.

Use cases: reading a cursor at a marked event.

### Steadier dense traces in live view

**Complexity:** Medium

Zoomed out to many samples per pixel, a noisy trace's edges shimmer slightly as live view scrolls: each new reading moves the view by a fraction of a pixel and changes which samples land in each column. It shows most at 100 % display scale. Drawing every sample shimmers too, and re-cutting the thinning spans (`graph/traces.rs`), by session time or by the screen's pixel columns, doesn't help. Candidates: advance the live view in whole-pixel steps rather than by each reading's fraction, or cut the drawn line down to the minimap's per-bucket extents (`graph/level.rs`), which don't move within a bucket.

### One axis for two prefixes of a unit

**Complexity:** Medium

A scaled reading's Raw in mV gets an axis apart from a V reading: each trace is drawn in the prefix the meter last showed it in, and an auto-range step re-expresses the whole trace. Keeping each trace in its base unit and choosing the axis prefix from the range shown would share the axis.

Use case: Raw beside its scaled reading.

### Fixed bounds for a right axis

**Complexity:** Low

Y:Fixed holds every axis where it is, and a box zoom pins each to its share of the box, but the min/max fields set the plotted unit's axis only. Typing a right axis's bounds would need a pair of fields per unit in the toolbar, or a menu on the axis; its range is otherwise reached by switching Plot: to it.

Use cases: a frequency held at 49.5–50.5 Hz while the voltage beside it auto-scales.

### XY plot of two series

**Complexity:** Medium

The graph draws every series against time. Plotting one recorded series against another — V against Hz, or the two thermocouples of a UT181A against each other — shows how one quantity follows the other rather than how each varies. Open questions: pairing samples that arrive at different times (nearest frame, as the hover does), showing time on the trace, with a colour ramp or markers along it, and whether it docks under the minimap beside the trace, as the histogram can, or replaces it.

Use cases: a supply's output voltage against its load current; a sensor's reading against temperature.

### Measurement rate display

**Complexity:** Low

Show actual samples/second in the status bar or connection info area.

Use cases: verifying the meter is communicating at the expected rate, detecting connection degradation early.

---

## Specifications Panel

### Overload protection

**Complexity:** Low

Most families' spec data carries each mode's overload protection (`ModeSpecInfo`: "1000V", "Fuse 1A 240V"); the OWON and ZOTEK tables have none. The panel shows only resolution, accuracy, input impedance and notes. Show it as a line of its own, with the fuse's full printed text (designator, size, type), kept in the spec tables' `// Printed` comments, as a tooltip or in `dump_specs`. Where it goes in the one-line layouts is open: they already leave out the impedance.

Use cases: knowing what an input survives before probing, and which fuse to buy after one blows.

### Notes for one range

**Complexity:** Medium

Notes belong to a table part, which covers several ranges, so a note the manual gives for one range shows on all of them, prefixed with the range it means: the UT803 shows "600Ω: accuracy + test-lead short-circuit resistance" on every Ω range, and a Brymen BM820s shows the 60.00MΩ temperature coefficient on 6.000MΩ. Give `SpecInfo` notes of its own, shown under the range's accuracy, move every family's range-prefixed notes onto their rows without the prefix, and teach `dump_specs`, `specs_tool.py compare` and the `/spec-data` notes step where a note lives.

Use cases: a panel that shows only the remarks that apply to the reading.

### Frequency and duty specs from the dial position

**Complexity:** Medium

On the UT61+, Hz and Duty % read the same from every dial position, so a reading taken with Hz/% on the V~, mV, µA, mA or A position shows the Hz/% position's Frequency/Duty Ratio row, though the manual's AC V and AC current remarks give those readings terms of their own (`protocol/ut61eplus/specs/` records both). Showing them means inferring the dial position from the reading history, as `DialState` in `protocol/cycle.rs` does for mode selection.

---

## Device-Specific

### UT181A stored data retrieval

**Complexity:** Medium-high

The UT181A has built-in recording and saved measurement features (protocol commands 0x07-0x0F) that aren't implemented yet. Download stored recordings and saved measurements from the meter, display in the GUI graph view, and export to CSV. It also needs response types 0x03-0x05 and 0x72, the packed timestamps they carry (spec §9), and SET_REFERENCE (0x03) to type a REL reference; what a meter still has to answer is in the family's [verification list](research/ut181/verification.md#commands).

Use cases: retrieving field measurements logged by the meter itself, longer recording sessions than USB-tethered capture allows.

### 121GW SD-card log import

**Complexity:** Medium

The 121GW logs to its micro SD card as CSV: sample, then the main and the secondary function, value and unit (manual p.54). Importing such a file would open it as a session, as `--replay` opens a recording.

Use cases: reviewing a field log taken without Bluetooth, on the same graph and statistics as a live session.

### OWON offline-record read-back

**Complexity:** Medium

OWON's "+" B-series meters, the OW16B, OW18B, OW18E, CM2100B, OW65B, OW67B and OW69B, and the Voltcraft VC871 and VC891 log readings while disconnected (owon spec §8; the 15-byte meters' words are in §10.9). FFF1 commands start a recording and read it back as a dump on FFF4 (§7.2, §8). Read it into the GUI graph and the CSV/JSON export; what a meter still has to answer is in the family's [verification list](research/owon/verification.md#offline-records).

Use cases: a log taken away from the computer, on the same graph and statistics as a live session.

### BM520s logged-memory download

**Complexity:** Medium

The BM521s and BM525s log up to 10800 and 87000 readings, which Brymen's memory commands (`00 52 88`, `…89`, `…8A`) page out in 24-byte blocks (bm86x spec §10). Download them into the GUI graph and the CSV/JSON export; what a meter still has to answer is in the family's [verification list](research/bm86x/verification.md#logging-models).

Use cases: logging sessions recorded in the field and retrieved later, as with the UT181A.

### Where Bluetooth streaming is decided

**Complexity:** Low

The UT61+ protocol sends the UT-D07B's start command on every Bluetooth link, adapter or built-in radio (`init` in `protocol/ut61eplus/mod.rs`), so the family and the link decide streaming today. Whether it belongs to the link, the peer or the family is settled when a meter needs otherwise: the UT117C/UT197/UT219PV group ([candidates](research/new-device-candidates.md)), or a UT171 or UT181A behind a UT-D07A ([UT-D07B checks](research/ut-d07b/verification.md#meters-behind-the-adapter)).

### opendm40 emulator regression run

opendm40 ships a Renode emulator with a USB/IP export. A harness that starts it, points a USBTMC open at the exported device and runs `dmm-cli --device opendm40 capture` unattended would catch parser and transport regressions between runs on the meter. It is a secondary check: it does not replace a capture on real hardware, and nothing of it exists yet.

### opendm40 auxiliary controls and sub-values

**Complexity:** Medium

The Alientek DM40 on opendm40 reads DMM functions and selects modes and ranges. Remotely it switches the MIN/MAX/AVG statistics session and stops it, restarts the statistics, steps ranges and returns to autorange, switches AutoHold, reads burden voltage as a sub-value and selects the power meter's coupling as a mode; the power meter's reading carries V, I, Energy (with its timer), PF, S, Q, f, VAh and the drop in the meter as sub-values — the AC quantities in AC and AC+DC coupling only — and in AC+DC coupling the DC and AC parts of V, I and the power, the AC parts derived from the totals and the DC parts. AutoHold lights no flag and marks no reading: `CALCulate:AHOLd?` says only whether it is on, not whether it is waiting or has captured a value, and `READ?` stays live while it holds one.

A later slice depends on upstream opendm40 SCPI additions, because the firmware has no command or query for them today: an AutoHold state that tells waiting from captured, so the captured reading can be marked; manual HOLD and REL; the AC and DC parts of the DMM's AC+DC and AUTO coupling readings (the power meter's parts derive from its reply; the DMM's `READ?` carries only the total); secondary frequency and duty cycle in AC V, AC A and Frequency; the resistance shown in Diode; the 4–20 mA loop percentage in DC mA; the bargraph level; a low-battery status bit; and the power meter's mean power (AVG). The statistics (`CALCulate:AVERage:MINimum?`, `:MAXimum?`, `:AVERage?`, `:SDEViation?`, `:COUNt?`) are not read as sub-values on purpose: the host tracks MIN, MAX, mean and σ over the readings it took, and the meter's cover every sample of its own, so the two would not agree. The power meter also exposes a display-format gap: `CONFigure?` answers `POW AUTO,AUTO` without the current V and I rungs, and the mW/W/kW unit and decimal rule exists only in the firmware UI, so the poll asks `POW:VOLT:RANG?;POW:CURR:RANG?` for the rungs and the driver reproduces that table; including the active ranges in `CONFigure?` and documenting the rule, or making the drawn readout queryable over all links by promoting the debug-only, USB-only `DBG:READout?`, would remove that duplication and give HOLD/REL state at the same time. All of these fit dmm-tools' existing sub-value, flag and generic command/setting models without extending the GUI or CLI concepts.

Use cases: controlling the DM40's DMM helpers remotely and graphing/exporting its secondary readings like other supported meters.

### opendm40 Inrush current flow

**Complexity:** Medium-high

opendm40 exposes its Inrush Current page over SCPI (`INRush[:STATe]`, `INRush:ARM`, `INRush:THReshold`, `INRush:CONDition?` and `INRush:FETCh?` returning `Irms(100 ms),Ipeak,Iidle,lost` in A; `INRush:PREAMble?` and `INRush:DATA?` carry the recorded trace), but the opendm40 driver covers only the DMM functions. A first slice would arm and set the trigger threshold, show the armed and captured states, and report `Irms(100 ms)` as the main reading with `Ipeak` and `Iidle` as sub-values; the trace can feed the graph later. It needs hardware-captured fixtures, capture steps, a protocol section and verification checks (the capture state timings and field limits still need hardware confirmation). Saving the `LOGS/FASTnnn` file through `MMEMory` is later work.

Use cases: diagnosing motor, lamp and capacitive-supply switch-on currents with the same recordings and exports as other readings.

### SCPI meter profiles

**Complexity:** Medium-high

SCPI meters share the wire-level helpers in `protocol/scpi/` (line queries, the error queue, `*IDN?`, reply fields and numbers), and each meter has its own protocol implementation, as `protocol/scpi/opendm40/` does for the DM40. A SCPI bench DMM such as the UT8805/UT8806 ([candidates](research/new-device-candidates.md)) would otherwise copy that protocol and change its poll query, function and range tables, commands and fingerprint. A descriptor-driven driver would keep those pieces as data on the registry entry, with one `Protocol` implementation reading the descriptor.

Use cases: adding a SCPI DMM without writing a new protocol module.

### Known adapters first in the Bluetooth fallback

**Complexity:** Low

With no meter named, the Bluetooth search falls back to peers the platform knows (paired or cached) when the scan misses. It tries whichever the platform lists first, so a cached built-in meter that is asleep costs a full connect timeout and "not found" before a known UT-D07B is tried. Trying known adapters ahead of known built-in meters fixes that, once a report shows it matters ([the check](verification-backlog.md#bluetooth)).

### Bluetooth meters matched on more than the name

**Complexity:** Medium

A meter with the radio built in is found by the name it advertises, so one that goes by a name no entry lists is not found until its owner chooses it by hand ([#44](https://github.com/antoinecellerier/dmm-tools/issues/44)). An advertisement also carries service UUIDs and manufacturer data, and the services a device offers are known once connected: any of them could find a renamed meter. It needs each meter's advertisement on record first: `dmm-cli info`, a capture report and the scan's debug lines carry the identifiers, without the data's bytes, so new reports add to that record.

Use cases: a meter renamed in its vendor's app, or a model sold under a name we have not seen, found without a trip to Settings.

### Cables grouped by the meters they serve

**Complexity:** Medium

A named meter falls back to any cable that relays UART bytes ([Opening a meter](architecture.md#opening-a-meter)), even one our bridge setup cannot run at the meter's rate: a UT-D09 meter on the CH9325 or a UT-D04 meter on the CP2110. That open times out on the meter instead of finding no cable, and keeps a meter with a Bluetooth adapter off the radio. Tagging each of `KNOWN_TRANSPORTS` (`transport/open.rs`) with the cable it ships in (UT-D09: CP2110, CH9329; UT-D04: CH9325) and falling back only within that group fixes both, with `--adapter` still taking any relaying cable.

Every reported pairing stays in its group, as do UNI-T's cable pages and vendor library (ut8803 spec §1.3). The UT-D04 side rests on the UT804 alone ([#16](https://github.com/antoinecellerier/dmm-tools/issues/16)), though, and the narrowing would lose a UT-D04 meter on a CH9329 that stores the meter's rate. Worth doing once a report shows the timeout, or a second meter is confirmed on a UT-D04.

### Bluetooth notifications read in the background

**Complexity:** Medium

Under "Bluetooth runs only inside its own calls" in [architecture.md](architecture.md#design-decisions), a streaming meter's notification is read and stamped as it arrives, except while the caller does something else between two reads: a remote-control walk, a slow terminal. If a reading ever shows a stamp late enough to matter for that reason, revisit the decision: a task that stamps each notification on arrival and keeps a bounded buffer would date every frame correctly, at the cost of the thread and channel the decision avoids.

---

## Usability

### Configurable CSV columns

**Complexity:** Low

Let users choose which columns appear in CSV export (e.g., drop flags, include raw hex, reorder columns). Different workflows need different formats.

Use cases: spreadsheet import, database ingestion, test report generation.

### Log file rotation

**Complexity:** Low-medium

Auto-rotate log files by size or time (e.g., new file every hour or every 100 MB) for long-term unattended monitoring.

Use cases: multi-day environmental monitoring, production line logging.

### The caret's colour, and links with no Accent

**Complexity:** Low

The text caret stays on egui's shipped colour on purpose, as egui's own idiom
rather than the app's. Links follow Accent once one is set, by the user or a
named theme, as the selection does (`app/appearance.rs`); with Accent unset
they keep egui's blue, tuned for egui's own panels rather than the app's. The
caret could follow Accent too, and links could take a palette colour that
clears AA on the panel when Accent is unset. Measured 2026-09 in the Default
preset: the light hyperlink colour 2.77:1 on the panel, the selection 7.80:1
dark and 5.41:1 light.

Use cases: matching a bench's colour conventions, high-contrast setups, colour-vision needs beyond the two stock themes.

### Localization follow-ups

**Complexity:** Low-medium each

The apps ship translated ([localization-design.md](localization-design.md)); what is left:

- Partial languages for testers. A language reaches users only once it clears the bar in CONTRIBUTING, and a translator tries one through `DMM_TOOLS_L10N_DIR`. Should translations start arriving in pieces rather than machine-drafted and then reviewed, dev builds could offer unlisted languages, marked as in progress.
- Units and durations in the user's language. Sizes (`≈194 MB`), counts (`500K`) and the graph's time axis (`1m 5s`) are formatted in English inside translated sentences. The decimal point stays English by design ("Pre-formatted numbers" in [localization-design.md](localization-design.md#fluent-in-the-apps)).
- Why a typed number was refused. dmm-cli's command-line errors are translated, but the reason after them is Rust's own English (`invalid digit found in string`).
- Back to egui's own system fonts. `app/system_fonts.rs` stands in for `egui_system_font_provider`, which in 0.38 still asks the generic sans-serif list before the language's font; the file's header says what that breaks. On an egui update, switch back in a trial build and look at Japanese on the private display ([Headless GUI checks](development.md#headless-gui-checks)) with fonts-nanum installed. Also open upstream: Chinese draws with the Japanese face of Noto Sans CJK on Debian (fontique takes `zh-CN` for its default Han locale, fontconfig maps no `zh-SG`), and «ー» or a small kana can start a wrapped line.
- One word for on and off in `get` and `set`. In Chinese `get` lists `on` and `off`, the tokens `set` takes, while `set` confirms the change in Chinese (开, 关); the two could agree.
- The user docs beyond the README, in the order [User documentation](localization-design.md#user-documentation) gives.
- Weblate, once translators who aren't developers turn up. It has supported Fluent since 4.8 and opens pull requests for review, but has no plural editor for Fluent, so translators edit select expressions as text.
- Translated aliases for `set` arguments, beside the English tokens that scripts keep using.

Use cases: users who don't read English comfortably, meters sold under local brands in non-English markets.

### Session notes in exports

**Complexity:** Low

A `--note "Battery discharge test, cell #47"` option that embeds user-provided context in CSV/JSON file headers.

Use cases: organizing and identifying captures, adding test context without external documentation.

### A newer release's notes in the app

**Complexity:** Low-medium

The top bar links to a newer release's page on GitHub. The What's New window could show that release's notes instead, from the same response the update check already reads — at the cost of rendering Markdown fetched from the network.

### A reporter's say on a key the capture judged dead

**Complexity:** Low

A `capture` key step with no expectation passes only when the parse shows a new mode, range, flag, kind of value or sub-value. A key whose effect is a bit the decoder does not map (a backlight, a display toggle) is filed as "did nothing", with its frames but no samples, and the reporter is never asked. On that timeout the step could ask whether the meter did anything, and on a yes file the readings after the key as its samples with the answer beside them.

Use cases: unverified families, where a key's effect is often in a byte the decoder does not read yet.

### A macOS app bundle

**Complexity:** Medium

The macOS archive holds bare binaries, so Finder shows dmm-gui with the generic executable icon and opens a Terminal window before the GUI; the Dock icon only appears once it runs. Shipping `dmm-gui.app` (an `Info.plist`, an `.icns` built from `assets/icon.svg`, the whole bundle re-signed ad hoc so Apple Silicon will run it) would fix both, and the first-launch steps in [setup.md](setup.md#macos-wont-open-dmm-cli-or-dmm-gui) would change with it. dmm-cli stays a bare binary, as command-line tools are on macOS. Needs someone with a Mac to try a dev build before it ships.

Use cases: launching dmm-gui from Finder, Launchpad or the Dock like any other Mac app.

### Folding a panel from its heading

**Complexity:** Low-medium

Making room means opening Settings and unticking Statistics, Recording or Specifications in the layout, which hides the whole panel. A fold control on each panel's heading, as Specifications already has, would fold it to that one line and back with a tap, remembered across launches, per layout, like the Specifications fold. The graph's toolbar could fold the same way, to its first row. On a phone, where the Touch density makes every row taller, this is the quickest way to give the plot more height.

Use cases: a phone in landscape, a small window beside other apps, hiding the statistics while watching the trace.

### A table of AC, DC and AC+DC values

**Complexity:** Medium

A power meter in AC+DC sends the same quantity three times: the power, voltage and current of the whole, of the DC part and of the AC part. The reading lists them as sub-values in columns like any others, so comparing the parts means finding them by name. A small table, one row per quantity and one column each for AC+DC, DC and AC, would put them side by side; what has no parts (power factor, frequency, energy) stays in the list. It needs the driver to say which part of which quantity a sub-value is, rather than the app reading it from names, and a form for windows too narrow for the columns.

Use cases: ripple on a supply, telling a load's DC draw from its AC draw at a glance.

### A narrower window on a computer

**Complexity:** Low

The window can't be made narrower than the top bar's first row, with the status beside the connection's buttons, though nothing under the bar needs that width. A phone's window is narrower, and there the status takes a row of its own. Letting a computer's window go as narrow needs no setting: the bar already breaks its rows by the room it has. The cost is one row of height in a window that narrow.

Use cases: a slim strip beside another window that still shows the graph.

### Less processor time per frame

**Complexity:** Low to high, by idea

Checked 2027-01, with ten simulated readings a second, as the share of one processor core the app's main thread takes:

| | Before the layout engine | With it |
|---|---|---|
| Computer, default window | 1.7% | 2.2% |
| Computer, big meter with 15 sub-values | 1.3% | 1.6% |
| Computer, large window with power readings | 2.8% | 3.3% |
| Computer, resizing the window | 4.8% | 3.4% |
| Phone, readings coming in | 26% | 36% |
| Phone, dragging the graph | 51% | 66% |
| Phone, frames a second while dragging | 58 | 57 |

The computer is a laptop with a Core i7-1270P, the phone a Galaxy S8+ from 2017. Between readings the phone keeps the app on its small cores at a low clock, with and without the engine, so its shares are of a slow core. The app holds some 50 MB on the computer and 105 MB on the phone, no more than before. Two runs minutes apart can differ by a tenth on the phone: compare run time multiplied by the clock speed, which varies less.

None of this is worth more code. Revisit if a slower device, a phone first, drops frames or drains its battery noticeably, and measure there before picking one:

- Reusing a layout from one frame to the next (high). Between most readings only digits change, which are all as wide, so the window's layout comes out the same and could be used again. Tried 2027-01, with everything a layout goes by compared first: about a twentieth less processor time in the default window, an eighth in the big meter and a tenth on the phone, as every text still has to be measured to tell, for an eighth more engine code and the risk of a layout that is out of date.
- Allocating less (low to medium). Describing and solving the window makes about three times the allocations a frame took before the engine, a seventh of the work on the computer. Another memory allocator on the phone (mimalloc) saved 6% there, for a dependency. The lists the solver makes anew for each part could be kept and used again, which is not tried.
- Keeping the graph's triangles (medium). Turning the shapes into triangles is about a sixth of a frame, and nothing the layout engine does changes it. The parts of the graph that stay the same between two readings could keep theirs. Not estimated.
- Building the graph's toolbar once a frame (low). It is built once to know its height and again to draw it. Once would save up to 7% of a frame in a large window, but a key or a click in a panel above would reach the toolbar a frame late.
- Dropping forms early (high). The engine weighs every combination of the choices in a place. Passing on only the forms of a part that no better one beats in both width and height would do less, and allow far more choices in one place. It pays only once a place has many.

### Settings in a window of its own

**Complexity:** Medium-high

Settings unfolds under the top bar, capped short of the window's height, so a short window scrolls it. A separate window, as What's New has, could sit beside the main one or on a second monitor, with every row in view and the reading and graph changing as a setting does. A dialog over the main window is not the answer: it covers what Theme, Zoom, Density, the layout and the colours change.

It waits on egui: a window other than the main one is empty to a screen reader ([egui-upstream-opportunities.md](egui-upstream-opportunities.md#24-child-viewports-get-no-accesskit-adapter)), and What's New has that gap today. Past that, the work is:

- The app's keys from that window. Each window has its own input, so pause, zoom, theme and help need handling there, and its close keys must leave Escape to an open list or colour picker.
- No raising. A window cannot be brought to the front on Wayland, so the gear and its key stay a plain show and hide.
- Questions in the main window. The rows wait while the main window asks whether to discard a recording.
- Following the main window: its zoom and its always-on-top level, but not its hidden decorations.
- A page inside the app where the platform has one window (Android).
- The private-display script, which finds, clicks and crops one window.

The shortcut help stays a dialog either way: it is a quick look, and its editor captures key presses.

Use cases: tuning colours or zoom with the whole graph in view, a second monitor, short windows.

### Readings while the Android app is in the background

**Complexity:** Medium

A desktop window drains the acquisition thread's unbounded message channel even while hidden ("Bounded buffers" in [architecture.md](architecture.md#design-decisions)). With the Android activity in the background or the screen off, eframe runs none of the app's logic, so the readings wait in that channel: the graph and recording fill in with their own timestamps on return, and alarms are judged only then. What bounds that queue today is Android freezing or killing an app left in the background with no foreground service; a phone that does neither lets it grow, and what phones do is an [open check](verification-backlog.md#android-build). Logging with the screen off needs a foreground service with its notification (the connected-device type on Android 14), a partial wake lock, and a way to drain the channel without a window. Pausing acquisition instead is [ruled out](future-improvements-ruled-out.md#pausing-acquisition-in-the-android-background).

Use cases: a long unattended log on a phone with its screen off.
