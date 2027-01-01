# Changelog

## Unreleased

### Devices

- **The Alientek DM40 on opendm40 is read over USB and Bluetooth LE** — advertised as `DM40A`, `DM40B` or `DM40C` on Bluetooth, with remote controls and the power meter's readings. Thanks to [@lorf](https://github.com/lorf) ([#80](https://github.com/antoinecellerier/dmm-tools/pull/80), [#81](https://github.com/antoinecellerier/dmm-tools/pull/81), [#82](https://github.com/antoinecellerier/dmm-tools/pull/82), [#83](https://github.com/antoinecellerier/dmm-tools/pull/83), [#85](https://github.com/antoinecellerier/dmm-tools/pull/85)).
- **The OWON CMS101 is partly verified** — thanks to [@valiant8086](https://github.com/valiant8086) for the captures ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)).

### GUI

- **The Android app is no longer experimental** — on phones and tablets with Android 7 or later and a 64-bit ARM processor.
- **Unsupported USB test instruments (USBTMC) are named when no meter is found** — with a link that starts a GitHub issue to ask for support.
- **Choose which sub-values stay in view, per meter and mode** — a pin beside them opens the list, the rest fold into one line, and a screen reader says the pinned ones with the reading.
- **Any sub-value can be drawn on the graph, up to four at once** — its past included; only the first four could. **Plot:** and **Show:** become lists in a narrow or low graph.
- **LIGHT changes the display brightness on an OWON CMS101 or CMS061, or a UNI-T UT217A** — offered on the UT217B too, untested there. Thanks to [@juliofernandesfreitas](https://github.com/juliofernandesfreitas) and [@valiant8086](https://github.com/valiant8086) ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)).
- **Picture-in-picture on Android keeps the reading over other apps** — turn on **Keep the reading on top** in Settings.
- **Every panel shows as much as the window has room for** — the short forms took over while there was still room.
- **Minimal mode stays readable in its smallest window** — its mode line shrank to an unreadable size, and sub-values kept the window wider.
- **Several sub-values stand in columns that hold still as they change** — with dashes for one the meter stops sending, and times in minutes and hours (`@2m 5s`, not `@125s`).
- **Traces hidden on the graph are remembered for each meter and mode** — hiding one hid it on every meter. Those already hidden start hidden, until you change a trace there.
- **The Specifications panel covers the Alientek DM40 on opendm40** — accuracy from the DM40 manual, with opendm40's ranges, resolutions and overload notes. Thanks to [@lorf](https://github.com/lorf) ([#80](https://github.com/antoinecellerier/dmm-tools/pull/80)).
- **The mode and range sit right under the reading, above its sub-values** — in a narrow column or window they came last.
- **The reading and the graph hold still when autoranging changes the unit** — between mV and V the mode moved, the big meter could change size, and sub-value lines changed axis.
- **A Close settings button and `Esc` close the Settings panel** — only the gear and `Ctrl+,` did. A screen reader now says whether the gear's panel is open.
- **Two bars in place of the status dot show a paused meter** — "(paused)" followed its name.
- **A connection problem leaves the big reading its size where there is room** — its message always took a line under the reading.

### CLI

- **Unsupported USB test instruments (USBTMC) are named when no meter is found** — with where to report one that is a multimeter.
- **A capture report's text leaves the Bluetooth address out** — the transport's info and error texts named the meter by it, and a report is written to be shared. Thanks to [@lorf](https://github.com/lorf) ([#81](https://github.com/antoinecellerier/dmm-tools/pull/81)).
- **`command light` changes the display brightness on an OWON CMS101 or CMS061, or a UNI-T UT217A** — offered on the UT217B too, untested there. Thanks to [@juliofernandesfreitas](https://github.com/juliofernandesfreitas) and [@valiant8086](https://github.com/valiant8086) ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)).
- **Mock modes with many sub-values** — `--mock-mode power` has 15, `minmax` Max, Average and Min with their times, `autorange` values that each change unit on their own.
- **A UT181A's MIN/MAX times read in minutes and hours** — `@2m 5s`, not `@125s`; Average's reads `(2m 5s)`, the time it covers, marked in JSON by `elapsed_kind`.

### Bug fixes

- **Bluetooth meters are found more reliably on Linux** — a scan could miss an adapter that was on. Thanks to [btleplug](https://github.com/deviceplug/btleplug) 0.13.7.
- **`capture` tries again when its auto-detection check can't reach a Bluetooth meter** — it gave up after one try, and a resumed run never offered the check again.
- **An OWON CMS101 or CMS061 in mV has DC mV or AC mV as its mode** — it had DC V or AC V, as in volts, on screen and in exports. Thanks to [@valiant8086](https://github.com/valiant8086) ([#86](https://github.com/antoinecellerier/dmm-tools/pull/86)).
- **Minimal mode says when the connection dropped and is being retried** — the last reading stayed up as if it were live.
- **Android's Back closes Settings, lists and dialogs, then leaves the app** — it did nothing.
- **A trace that can't be drawn in a narrow graph has its Show: chip greyed out** — the chip stayed lit.
- **Flat dashed lines on the graph keep all their dashes** — some were missing in a narrow graph or over a long time window.

## v0.13.0 — Configurable Layout, Marked-Reading Export

The UNI-T UT60BT is verified. The GUI's layout can be customized, and marked readings can be exported on their own. Fixes make USB connections, auto-detect and units more dependable.

### Devices

- **The UNI-T UT60BT is verified** — thanks to [@lorf](https://github.com/lorf) for the captures ([#26](https://github.com/antoinecellerier/dmm-tools/issues/26)).
- **The UNI-T UT8803N opens as a UT8803** — `--device ut8803n`; experimental like the UT8803.

### GUI

- **Panels can be rearranged** — drag them into one, two or three columns under **Layout** in Settings, with a layout for each number of columns.
- **Export… can also save only the marked readings, as CSV or JSON** — one row per marker, from the arrow's menu. Thanks to [@thomschlie](https://github.com/thomschlie) ([#76](https://github.com/antoinecellerier/dmm-tools/pull/76)).
- **The reading can be drawn larger** — 100% to 300% on the Reading row of **Layout** in Settings, for each layout, as far as its column's width allows.
- **Keys go to the previous and next marker, trigger, gap or cursor** — `Shift+Left`/`Right` for markers, `Ctrl+Left`/`Right` for all.
- **Every export can have a key** — JSON, replay and the marked readings, set under **Customize…** in the shortcut help; only CSV had one.
- **A UT181A in COMP shows PASS or FAIL beside its limits** — with the type of comparison, and in exports too.
- **Right-clicking a graph line's label offers to remove the line** — only the line itself did, and the mean's offered nothing.
- **Panels make better use of wide, narrow, short and tall windows** — reading beside the graph on a phone held sideways, large reading and statistics table on one upright, mode and range beside a wide column's reading.
- **The window responds faster with hours of readings or hundreds of markers** — most of all a paused session or an imported file.
- **⊞ shows the reading alone when graph and recording are hidden** — with every panel hidden, it turned them all back on.

### CLI

- **`read --marked-only` writes only the readings that carry a marker** — an `--import` or `--replay` file's, or an alarm breach's; one row per marker. Thanks to [@thomschlie](https://github.com/thomschlie) ([#76](https://github.com/antoinecellerier/dmm-tools/pull/76)).
- **`read` gives a UT181A's COMP result, PASS or FAIL** — CSV files from a UT181A have a fifth sub-value group for it.
- **`capture` covers more of seven meters** — UT181A, UT171, UT803, 121GW, VC-880, VC650BT and VC-890: recording, COMP, the lowest Peak, VA under load, continuity across a resistor, misplugged leads.
- **`capture` steps name the dial position, key and resulting display** — where the meter's manual gives them; the Voltcraft VC-880, VC650BT and VC-890 each get their own list.
- **`capture` asks up front for a low-voltage AC source** — on the ZOTEK and Brymen steps that need one, which it then skips for whoever has none.
- **`capture` says when a step needs Enter, and waits for it** — `r` read again at once, and the UT61+ and UT161 diode step was read before a diode could be fitted.
- **`capture` says when the meter reaches what a step waits for** — the last line could still name the wrong function.

### Bug fixes

- **Connecting tries the next USB cable when one will not open** — it tried only the first of each kind; `--adapter` now says why a cable will not open, not that it is missing.
- **Auto-detect finds a UT804 or UT71 measuring frequency or duty cycle** — it could stop listening before the next reading came.
- **Auto-ranging no longer gives a reading the wrong unit** — on UT61+, UT161 and OWON meters, 14.264 MΩ could show as 14.264 kΩ for a moment, and stay there under HOLD.
- **The graph's letter keys work while a button has the focus** — a click or `Tab` left them dead until `Escape`, as it did every graph key with the graph itself focused.
- **The 121GW's VA modes show the current in the right unit** — it read 1000 times too low in the 50 VA and 500 VA ranges and in µVA.
- **UT803 continuity reads in ohms, not ten times too high**
- **T1 minus T2 and MAX minus MIN leave out the scale's offset** — on UT181A and Brymen meters, a 2.0 °C difference showed as 35.6 °F, not 3.6 °F.
- **A UT60BT's diode and NCV readings are right** — diode had no unit, NCV showed `?` with no field near, and every reading raised an unrecognised-data warning.
- **A negative overload shows as `-OL`** — on screen and in exports; it lost its minus.
- **The last reading before a silence or a lost link is kept** — on a meter that sends on its own, up to one sample interval went missing.
- **A UT202BT's second display is kept in a replay file** — only CSV and JSON had it.
- **The weakest field on a Brymen EF display reads as level 1** — it showed as `?`.
- **A UT181A that is recording shows only its reading** — the recording's times could show as sub-values.
- **A paused session stays paused when Settings changes the device** — it could take one reading first.
- **A BM78xBT's slowest readings no longer count as a silence** — each pause was reported as a timeout.
- **An export by global key is saved while the window is minimized** — the file was written once the window came back.
- **The UT171 names MAX and AVG the right way round**
- **The Voltcraft VC-880, VC650BT and VC-890 show LEAD ERR and COMP** — a lead in the wrong input went unmentioned.
- **A Voltcraft VC650BT is offered the modes of its own dial** — the low-pass filter from V~, °C and °F from mV; it got the VC-880's modes and low-pass ranges.
- **A VC650BT that Auto-detect opens as a VC-880 is recognised** — asking for its name says to pick the VC650BT.
- **A UT61E+ or UT161E in LPF V offers no range** — AUTO does nothing there, so a picked range had no way back.
- **Setting a mode follows a dial turned since the last reading** — it pressed the old position's keys.
- **`command` fails when a UT61+ or UT161 meter does not answer** — it said the key was sent.
- **PEAK on a UT171 steps from P-MAX to P-MIN** — the second press left Peak hold; `exit_peak` and **×** leave it.
- **REL and RANGE on a UT181A follow a quick second press** — it was worked out from the mode before the first.
- **The switch-on steps follow each meter's manual** — for the UT171, UT8802, UT8803, VC-880, VC650BT and VC-890; the UT171's gave the UT181A's menu path.
- **The shortcut help names the global key a Wayland desktop granted** — it and the hovers said "Desktop's choice", and on GNOME the editor spelled it `Press <Shift><Super>e`.
- **A UT61E+ blanks to `----` on entering Peak** — it showed `?` for a moment.
- **A byte lost from a UT8802 gives no wrong reading**

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.12.0...v0.13.0

## v0.12.0 — Touch Density, Custom Shortcuts, Bluetooth Device Choice

Four more meters are verified: the UNI-T UT71D and UT161D, the OWON CM2100B and the Brymen BM788BT. Bluetooth is confirmed on macOS. A Bluetooth device setting opens a meter or adapter picked from a scan, keyboard shortcuts can be changed, and a Density setting sizes the controls for a finger. Fixes end needless report requests and make narrow windows and short graphs more dependable.

### Devices

- **The UNI-T UT71D is verified** — thanks to [@wanthalf](https://github.com/wanthalf) for the retake and the recall trace ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)).
- **The UNI-T UT161D is verified** — thanks to [@Brachyurus](https://github.com/Brachyurus) for the capture ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)).
- **The OWON CM2100B is verified** — thanks to [@Nuqvxz](https://github.com/Nuqvxz) for the capture ([#44](https://github.com/antoinecellerier/dmm-tools/issues/44)).
- **The Brymen BM788BT is verified, and Bluetooth works on macOS** — thanks to [@AlexGT](https://github.com/AlexGT) for the capture ([#33](https://github.com/antoinecellerier/dmm-tools/issues/33)).

### GUI

- **A Bluetooth device setting picks the adapter or meter to open from a scan** — for a meter under an unexpected name, or one adapter among several; a Connect that finds no meter offers the devices it heard.
- **Keyboard shortcuts can be changed** — any number of keys or mouse side buttons per action, meter buttons included, and global keys that work while another app has the focus.
- **A Density setting gives buttons finger-sized targets** — Touch, the default on Android; Compact keeps the desktop's sizes.
- **A finger can mark a row of the recording log** — tap it twice, or long-press it for **Mark**; a right-click opens the same menu.
- **The big meter names a connection problem under the reading** — a reading on screen stayed when the link failed, with nothing to say so.
- **A note asks for an experimental meter's capture after three days**
- **A meter opened under an unlisted Bluetooth name asks for a report** — meters with Bluetooth built in.
- **The Specifications panel covers the OWON CM2100B**
- **`Ctrl+,` shows or hides Settings** — `Cmd+,` on macOS.
- **A narrow graph puts its time windows in a list** — their chips wrapped the toolbar onto another row.
- **The graph's Plot: and Show: chips carry a sample of each line** — they replace the key over the plot, which covered the traces and lost entries in a short plot.
- **An empty plot says what brings readings** — to connect a meter, or that the first reading is awaited.

### CLI

- **`dmm-cli` opens the Bluetooth device chosen in `dmm-gui`'s Settings** — `--adapter` opens another for one run.
- **`dmm-cli list` names the other Bluetooth devices it heard when it knows none** — a meter under an unexpected name opens with `--device` and `--adapter`, by the address shown.
- **`dmm-cli config` shows and saves the settings shared with `dmm-gui`** — the device, Bluetooth device, Bluetooth search, mock mode and language, on a machine with no display.
- **`dmm-cli capture` retakes a step taken before the meter was set up** — by number in its closing review; a step whose samples stop matching what it expects asks at the step.
- **`dmm-cli capture` asks the UT804, UT71 and VC920 for AC+DC current**
- **`dmm-cli info` and capture reports list the services a Bluetooth device advertises and offers**
- **A meter opened under an unlisted Bluetooth name asks for a report** — meters with Bluetooth built in.

### Bug fixes

- **An OWON CM2100B is found under its own Bluetooth name** — it advertises "CM2100B", which the search didn't look for.
- **A UT61+ or UT161 meter's blank display reads as no reading** — the dashes after a dial turn raised a notice about unknown data, and in NCV counted as level 4.
- **A Brymen BM788BT showing InEr reads as an input warning** — it raised a notice about data the tool didn't know.
- **An OWON CM2100B gets no notice about readings arriving in pairs** — it asked for a report every session.
- **`dmm-cli capture` lists a battery up front for ZOTEK meters** — eight steps asked for one that the checklist left out.
- **`dmm-cli set rel` offers nothing in temperature or LoZ V on UT61+ and UT161 meters** — the meter ignores REL there.
- **A key pressed with Super is not taken for the plain key** — Super+N placed a marker.
- **The recording log holds still during a note edit, then follows again** — it scrolled on under the note, and stopped following a few seconds after.
- **Scale's and Alarm's fields keep the soft keyboard open on Android in full screen** — it closed as soon as it opened.
- **A note being written stays in view above the Android keyboard** — the keyboard left the recording log a sliver too short to show it.
- **The recording panel's buttons wrap in a narrow window** — on a phone they ran past the screen's edge.
- **The big meter keeps its buttons in the window on HOLD** — a badge, a longer unit or a longer range arriving in a tight window pushed them or the reading past the edge.
- **The reading alone shrinks to fit connection help under it** — with both panels hidden, the help pushed the statistics below the window.
- **The big meter's reading holds one size in a still window** — with sub-values, it kept changing size at some window sizes and kept the processor busy.
- **A marker's row in the log takes the lines a narrow panel needs** — a "not in the recording" note cut its reading short or put its number over the next row.
- **A narrow window's log fills a recording panel dragged taller** — it stayed five rows high over an empty panel.
- **A narrow window shows `OL` in the error colour** — and keeps the unit plain when a reading passes an alarm limit, as wider windows do.
- **A short plot keeps labels on its value axis** — between two round values it showed no scale at all.
- **A short histogram keeps a label on its count axis** — about half the peak heights left it with none.
- **A short graph gives its plot twice the minimap's height** — the minimap kept its full height and stood taller than the plot.
- **A histogram under the graph fits the window** — with the recording panel hidden, its value labels were cut off and the window scrolled a few points.
- **The recording panel keeps its place as a graph gets its first readings** — it sat higher on connect and after Clear, then dropped.
- **Time labels are no longer cut at the plot's or the minimap's edge** — "1 m" read "1 n".
- **`dmm-cli`'s usage tips come in the chosen language** — they stayed English.
- **Japanese and Chinese notices join their sentences without a space**
- **Chinese commas and semicolons match the font of the text around them** — with a Korean font installed, they came from it.
- **An empty CSV import says it is empty** — it was refused at "line 0".

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.11.0...v0.12.0

## v0.11.0 — Android Support

dmm-gui runs on Android, over Bluetooth and USB cables. Reference values and alarm limits take a unit. The UNI-T UT71D is partly verified. Fixes make the graph, imported and replayed recordings, and reconnecting more dependable.

### Devices

- **The UNI-T UT71D is partly verified** — thanks to [@wanthalf](https://github.com/wanthalf) for the capture ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)).
- **The UNI-T UT71A and UT71B are separate devices** — pick `ut71a` or `ut71b` where you used `ut71ab`.

### GUI

- **dmm-gui runs on Android, as an experimental APK** — over Bluetooth and USB cables; `docs/setup.md` says how to install it.
- **Reference values take a unit, kept through auto-range steps and exports** — `1 Ω`, `4.7k` or `10 mohm`; a bare number takes the plotted unit.
- **Alarm limits take a unit, and then watch only that quantity** — `4980 mV` or `10 kohm`; a bare number stays in the base unit.
- **Quitting asks first when a recording or its markers aren't exported** — the close button, `Ctrl+Q` and `Ctrl+W` dropped them unasked.
- **Statistics is one table shaped to the panel, the cursors' figures included** — a narrow window put the session's ∫ after the visible window's line.
- **Toasts stack, each with a close button and a time-left ring** — a newer message replaced the one on screen.
- **An imported file that starts past an alarm limit says so** — as a meter's first reading does.
- **The Specifications panel covers more meters** — the OWON CMS061 and CMS101 (UNI-T UT217A and UT217B), UNI-T UT71, and Voltcraft VC920, VC940 and VC960.
- **The ⊞ button steps through big meter and minimal mode** — minimal mode needed `Ctrl+B`.
- **A Mark button marks the reading on screen** — only the `N` key and the plot's right-click menu did.
- **Graph and histogram readouts work on a touchscreen** — a tap keeps the graph's crosshair and readings; the histogram showed none, and the hand covered the graph's readout.
- **dmm-gui stops reconnecting after ten minutes** — it retried a lost link for as long as it ran.
- **Ref, Alarm, Scale and Y-range fields underline values they won't use** — the hover says why.
- **Failure notices name the meter picked in Settings and point to Auto-detect** — "No USB cable found" after a meter swap sent you to drivers.
- **"No USB cable found" says when Bluetooth wasn't searched** — and how to switch the search on.
- **A refused mode or range switch says to check the dial**
- **Meter data this tool doesn't know asks for a report** — the request only reached the log.
- **Bluetooth readings arriving in pairs ask for a report** — on any meter.
- **A notice about another model's data names the model to pick** — a ZOTEK meter's only reached the log; an OWON or Brymen meter's said to pass `--device`.
- **dmm-gui says when it took the first of several Bluetooth devices** — unless `--adapter` named it.
- **dmm-gui says when the settings file names a device it doesn't know** — it detected the meter without saying why.
- **`--mock-mode` needs `--device mock` or the mock picked in Settings** — it switched to the mock on its own.

### CLI

- **`--bluetooth` scans Bluetooth for one run, whatever the saved setting**
- **`--alarm-high` and `--alarm-low` take a unit, and then watch only that quantity** — `4980mV` or `10kohm`; a bare number stays in the base unit.
- **`read` ends with an error after ten minutes without its meter** — it waited for a lost link until Ctrl+C.
- **An unknown `--device` value points to `--help`, which lists the devices**
- **A mistyped `command` name is answered with the meter's commands**
- **dmm-cli's connection warnings come in the chosen language** — several USB cables or Bluetooth adapters, a meter naming or sending another model, unknown data, late Bluetooth readings.
- **dmm-cli says which meter is picked when its data won't read**
- **Bluetooth readings arriving in pairs ask for a report** — on any meter.
- **"No USB cable found" says when Bluetooth wasn't searched** — and how to switch the search on.
- **`--mock-mode` with a real meter or Auto-detect is refused** — it was ignored.

### Bug fixes

- **The graph shows readings before an auto-range step as the meter did** — 0.07 Ω read 0.0000 MΩ, and the axis 12000000 Ω.
- **The graph shades OL that opens a session or dial turn** — it stayed blank, and Export… dropped those readings.
- **dmm-gui starts afresh and stops a recording when a different meter answers** — the new meter's readings joined the first one's graph, statistics and recording.
- **Alarms judge an imported scaled file in its own unit** — a limit of 5 on a kV file meant 5 V.
- **Alarms turn off when an import or another meter changes the unit** — the same numbers judged the new unit.
- **A file's Y range and reference lines stay on their trace** — an export after a mode change put them on another.
- **`--replay` integrates across readings logged over a second apart** — the integral skipped every interval, and dmm-gui's graph broke between readings over 5 s apart.
- **dmm-gui's graph breaks its trace where the integral stops counting** — under a 0.4 s **Sample interval**, a silence shorter than 2 s broke the graph but was integrated across.
- **A recording made in pairs plays back in dmm-gui as one line** — played with `--replay`, readings handed over two at a time more than a second apart broke the graph at every pair.
- **An imported file keeps its spacing after a clock set back** — the readings piled onto one instant until the clock caught up.
- **A capture plan's `at_least` is always in the mode's base unit** — lead noise shown in mV passed a floor of 1.
- **dmm-gui names the meter of a played-back recording** — with **Show device name on connect (beeps)** off, it showed none.
- **dmm-gui's replay files name the meter as dmm-cli's do** — they gave the menu's name, such as "UNI-T UT61E+".
- **A rebranded Bluetooth meter keeps its picked name when Bluetooth isn't searched** — the UNI-T UT217A was called the OWON CMS061.
- **Markers start at 1 when dmm-gui connects after an import** — the first one took the number after the imported file's last marker.
- **dmm-gui's remote buttons, dropdown picks, Pause and Sample interval act at once** — they waited for the next sample.
- **dmm-gui's mode and range readouts switch only a connected meter** — a pick made while reconnecting went to whichever meter answered next.
- **A ZOTEK meter's current, °C/°F and zero keys follow its screen now** — paused or at a slow sample interval, they followed an older screen.
- **dmm-gui stays paused when a Settings change reconnects it** — it started reading again.
- **A Y bound or reference value being typed survives an auto-range step** — the graph rewrote it under the caret.
- **A right axis keeps its fixed range when the plotted reading auto-ranges**
- **Clicking the colour preset already in use keeps your custom colours** — it cleared them in both dark and light.
- **`Ctrl+R`, `Ctrl+L`, `Ctrl+O` and `Ctrl+I` wait while the discard prompt is open** — they changed its question or acted behind it.
- **"Waiting for meter…" no longer stays frozen while dmm-gui reconnects**
- **dmm-gui keeps the settings a newer version saved** — an older version run in between deleted them at its next save.
- **dmm-cli detects the meter when the settings name an unknown device** — every command stopped, `list` and `completions` too.
- **dmm-gui's Linux launcher and icon work from a path containing a space**
- **A failed dmm-cli command prints its error once** — it printed it twice.
- **`dmm-cli debug` stops when the link to the meter is lost** — it filled the terminal with errors until Ctrl+C.
- **`dmm-cli read` and `debug` piped into `head` end cleanly** — `read` ended with "Broken pipe" and no summary, and `debug` crashed.
- **A cable pulled at `capture`'s meter check asks for no report** — it saved a no-response report and asked you to attach it.
- **Turning a UT71C/D/E from AC mA to 4-20 mA % asks for no report** — dmm-cli took it for unknown meter data.
- **The mock ignores HOLD, REL, MIN/MAX and Peak where a UT61E+ does**

### Internal

- **dmm-gui and dmm-cli are smaller** — a third on Linux and macOS, a tenth on Windows.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.10.0...v0.11.0

## v0.10.0 — Translations

dmm-gui and dmm-cli come in Brazilian Portuguese, French, Japanese, Simplified Chinese and Spanish. The OWON CMS061, sold as the UNI-T UT217A, is verified, and the Brymen BM827s and BM525s are partly verified. More meters get remote buttons. Fixes make connections sturdier and reach every supported meter family.

### Devices

- **The OWON CMS061, sold as the UNI-T UT217A, is verified** — thanks to [@jkay-png](https://github.com/jkay-png) for the captures ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)).
- **The Brymen BM827s (Minipa ET-2517A) and BM525s (Minipa ET-2615A) are partly verified** — thanks to [@SidineiSantosSousa](https://github.com/SidineiSantosSousa) for the captures ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35), [#36](https://github.com/antoinecellerier/dmm-tools/issues/36)).
- **The UNI-T UT217B is supported experimentally, as the OWON CMS101**

### GUI

- **Brazilian Portuguese, French, Japanese, Simplified Chinese and Spanish translations available** — pick one in Settings, **Language**, or let it follow the system's language; Portuguese, Japanese, Chinese and Spanish are machine-translated until reviewed.
- **More remote buttons on Voltcraft, OWON, UT217, UT61+, UT161 and UT181A meters** — such as RANGE and AUTO on the VC-880, VC650BT and VC-890, Hz/% on the UT61+ and UT161, and Inrush on the UT217.
- **Choose how often a screen reader announces the reading** — every 5s by default, or only while the reading has focus.
- **The UT171 gets remote buttons and function and range dropdowns** — HOLD, REL, RANGE, AUTO, MAX/MIN, PEAK, Hz/% and STORE.
- **The graph, statistics and integral carry on when the meter auto-ranges** — they restarted at each decade step; figures keep the meter's ranges, as 31.300 MΩ beside 0.04 Ω.
- **Pan the graph with a two-finger sideways swipe on a touchpad** — over the plot or the minimap.
- **The graph hover lists every series and tags the height per axis** — it showed one value without a right axis, and no height with one.
- **Screen readers say units by name, such as millivolts for mV** — they spelled the symbols out letter by letter.
- **The Specifications panel covers the Brymen BM820s and BM520s series** — the Minipa ET-2517A and ET-2615A, which share their entries, show the same figures.
- **dmm-gui says when it took the first of several USB cables** — unless `--adapter` named it.
- **The Device list shows each brand's own model names, in name order** — the UNI-T UT217A, Minipa, ANENG and BSIDE meters under their brand; ANENG's were listed beside ZOTEK's.
- **A meter picked by another brand's name keeps that name** — a UT217A shows as the UNI-T UT217A, in the top bar, messages and exports.
- **The integral takes a readable prefix** — `12.340 nAh`, not `0.0000 mAh`.
- **The graph menu's Copy includes the unit** — such as `1.0000 V`.
- **dmm-gui.exe shows its icon in Windows Explorer and shortcuts**
- **Default export file names carry the model alone** — such as `measurements-B41T+-…`, without `OWON`.

### CLI

- **Brazilian Portuguese, French, Japanese, Simplified Chinese and Spanish translations available** — chosen by `--lang`, dmm-gui's Language setting or the system's language.
- **`read` reconnects to a meter whose link drops** — a pulled cable or lost Bluetooth link ended the run; `--no-reconnect` keeps that.
- **`capture` shows its step instructions in your own translation** — export them with `--export-instructions`, translate the file, and pass it back with `--instructions`.
- **`dmm-cli command` and `set` drive the UT171's keys, function and range**
- **`read` statistics and `--integrate` carry on when the meter auto-ranges** — they restarted at each decade step; figures keep the meter's ranges, as 31.300 MΩ beside 0.04 Ω.
- **`dmm-cli command` on the VC-880, VC650BT and VC-890 takes the common names** — `range`, `auto`, `minmax`, `exit_minmax`; the old names still work.
- **`info`, `capture` and connection errors name the selected meter, and whether dmm-gui saved it** — a wrong saved device showed only as a meter that never answered.
- **`capture` asks before running on a meter that reports another model** — such as a UT217A opened as the UT217B, which only a warning flagged.
- **`capture` holds each remote key until the meter is ready** — they went out at once, whatever the meter showed.
- **`capture` asks a UT803 only for positions its dial has, hFE included** — it asked for tachometer, duty, 4-20 mA and ADP.
- **`capture` shows a live status line while it reads the meter** — slow modes went quiet for many seconds.
- **`capture`'s report shows where each sweep left the meter** — a HOLD or manual range it couldn't undo showed only on the terminal.
- **The integral takes a readable prefix** — `12.340 nAh`, not `0.0000 mAh`.
- **`--help` lists each brand's own model names, in name order** — such as `ut217a` under UNI-T.
- **A meter picked by another brand's name keeps that name** — `--device ut217a` shows the UNI-T UT217A in messages and exports.
- **Default export file names carry the model alone** — such as `measurements-B41T+-…`, without `OWON`.
- **dmm-cli.exe shows its icon in Windows Explorer**
- **`capture` warns when its output is piped or redirected** — such a run can't confirm readings, and it didn't say so.

### Bug fixes

- **dmm-gui started from Explorer on Windows opens no console window** — closing that window closed the app too.
- **dmm-gui takes readings in while its window is minimized or hidden** — they queued in memory, and restoring the window stalled it while they all came in.
- **dmm-gui shows Connecting… and a Cancel button while it opens a meter** — Connect stayed clickable, and a second click opened the meter twice.
- **dmm-gui reconnects to the same USB cable** — with several plugged in, a dropped link could carry on with another meter's readings; cables it can't tell apart end the session.
- **dmm-gui keeps a cable session on the cable** — a reconnect could come back over Bluetooth.
- **dmm-gui keeps a Bluetooth link opened right after Disconnect or Cancel** — the abandoned attempt, still opening, cut the new link when it finished.
- **dmm-gui rescales when dragged to a monitor with another display scale** — it kept the scale of the monitor it opened on.
- **dmm-gui keeps its Light or Dark theme when the system's theme changes** — it switched with the system's and lost its custom colours.
- **The UT181A and UT171 keep reading after joining the stream mid-frame** — readings could stop for tens of seconds, and a refused UT181A command look accepted.
- **OWON's and Voltcraft's 15-byte meters read when their model code went unread** — a backlog of readings could get the meter refused as sending 6-byte frames.
- **`capture` stops on a pulled cable or lost link, saying how to resume** — it spun at full CPU and filed empty steps.
- **Negative UT8803 readings keep their minus sign** — the reading and exports showed them positive.
- **The UT8803 reads its lowest inductance range in µH** — it showed mH, a thousand times too large.
- **UT171 readings, modes and flags follow UNI-T's software** — the earlier decoding misread most of each frame.
- **UT8802 sign, OL, HOLD, REL, MAX, MIN and AUTO follow UNI-T's software**
- **A REL reading under a scale with an offset takes the scale alone** — ×1.8 + 32 turned a +2.0 °C REL difference into 35.6 °F instead of 3.6 °F.
- **Alarms and scaling use base units on every prefixed reading** — on H, Wh, Ah, W/m² and °, a range step idled the alarm and put a scale 1000× off.
- **4-20 mA LO and HI read as no reading** — on the UT804, UT71 and VC920/VC940/VC960, LO counted as 0 % in the graph, statistics and exports, and HI on the UT804 as OL.
- **CMS and UT217 oscilloscope mode points to the meter's screen for readings** — it showed `0.00 W` or `0.00 VA`, whatever the screen read.
- **Dashes or a lone decimal point on a Brymen read as no reading** — a BM82x showed an EF level after a range or function change, and other models showed a warning.
- **Dashes on the VC-880, VC650BT and VC-890 read as no reading** — they showed OL, and a number on a VC-880 or VC650BT setup screen counted as a measurement.
- **Display text that can't be read shows `?` instead of OL** — on UT61+, UT8802, UT8803, VC-880, VC650BT, VC-890 and ZOTEK meters.
- **NCV on the UT217A and UT217B (CMS061, CMS101) reads as EF and dashes** — four dashes read as 0.4, with a warning ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)).
- **UT8802 and UT8803 overloads read OL in `capture` and JSON exports** — they showed stray digits, such as `0 Ω`.
- **UT61+, UT161, UT60BT and UT202BT readings show in an unknown mode** — an error replaced them.
- **A reading with an unrecognised scale shows no unit** — the VC-880, VC650BT, VC-890, UT8803, BM788BT and BM787BT showed a unit far off.
- **A scaled CSV imported and exported again keeps Raw in its own column** — dmm-cli and dmm-gui moved it into the meter's sub-value columns.
- **UT181A and UT171 JSON exports write values in the meter's digits** — one read 12.345000267028809 where the CSV said 12.345.
- **dmm-cli and dmm-gui exports name the meter the same way** — such as `UNI-T UT61E+`, which dmm-gui wrote as `UT61E+`.
- **dmm-gui says why a connection failed, or which data was unreadable** — a wrong cable, Bluetooth switched off or a garbled frame showed as "No response from meter".
- **dmm-gui names and saves the meter swapped in during an Auto-detect session** — it kept the first meter's name, specifications and saved device.
- **Screen readers speak the whole reading, mode and flags included** — Narrator cut itself off at each new value.
- **The UT803 shows hFE, low battery, MAX, MIN and frequency in Hz** — it showed ADP and RPM, and a low battery raised an unrecognised-data warning.
- **The UT8803 and UT8802 show hFE with its unit, β**
- **CMS and UT217 MaxMin labels its second reading Max or Min** — it carried the mode's name, such as `DC V`.
- **The unrecognised-data warning's report command names the selected meter** — a UT60BT, UT202BT or UT61B+ was told to rerun as a UT61E+.
- **The VC-890 reads without a warning when its memory-overwrite flag is set** — it asked for a bug report.
- **`capture` says why it refused a meter's answer, such as the `--device` to choose** — it said to enable data transmission.
- **`dmm-cli` reports a UT8802 position outside the manual's table** — reads only timed out.
- **A retried Connect in dmm-gui shows its own progress** — the previous failure stayed on screen, so the click looked like it did nothing.
- **Turning LIVE off in dmm-gui freezes the graph where it was** — it jumped to the session's start, or to an earlier view.
- **The Scale and Alarm carets put the cursor in the row's first field** — Alarm's flashed there and went back to the caret; Scale's stayed on the caret.
- **A dmm-gui replay shows no remote buttons or dropdowns** — every click was refused.
- **The EEVblog 121GW's min/max button stays lit in AVG, with its ×** — it went dark, and leaving meant going to the meter.
- **`capture` asks before replacing a report it can't read** — one an editor re-saved as UTF-16 was overwritten without a prompt.
- **`dmm-cli debug` calls off a Bluetooth search on Ctrl+C at once** — it waited for the search to end.
- **dmm-gui stays responsive when a dashed or dotted line runs far off the graph** — a spike just out of view could stall it with Min/Max or sub-values shown.
- **dmm-gui opens a file whose saved view lies far past its readings** — importing or replaying it crashed.
- **dmm-gui refuses a theme file with unreadable top-bar text, and says why** — its Theme chips in Settings were unreadable.
- **Control characters in a replay file or capture report print as text** — in errors and `triage` output, where they could rewrite the screen or clipboard.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.9.0...v0.10.0

## v0.9.0 — Graph Analysis and Alarms

Alarms flag readings that leave set limits, in the GUI and `dmm-cli read`. The graph gains a histogram, standard deviation and a right-click menu for reference lines, cursors and alarm limits. The UT161E is verified.

### Devices

- **The UT161E is verified** — thanks to [@frixit](https://github.com/frixit) for the captures ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)).

### GUI

- **An alarm marks each reading that crosses a low or high limit**
- **A histogram shows how the visible readings spread** — `H` toggles it.
- **The graph's right-click menu sets reference lines, cursors and alarm limits** — and copies a reading or deletes a marker.
- **Statistics show the standard deviation (σ)** — for the session and the visible window.
- **Cursors read the average, σ and count of the readings between them** — and the histogram outlines how they spread.
- **A meter naming another model than the one picked gets a warning** — on a UT61+ or OWON.
- **Clicking Scale turns scaling on and off, keeping the factor** — it opened the fields, and Off cleared them.
- **The time axis is labelled in clock steps, such as 15 s** — its steps jumped from 10 s to 100 s, leaving a narrow graph one label.
- **Tab skips the graph's axes, and dragging one leaves the view alone** — they were Tab stops without a focus ring, and a drag jittered the view.

### CLI

- **`read --alarm-high` and `--alarm-low` warn when a reading crosses a limit** — and mark it in CSV, JSON and replay output.
- **`read`'s summary line adds the standard deviation (σ)**
- **A UT61+ meter naming another model than `--device` gets a warning** — from `info`, `capture` and `read --format replay`.
- **The mock follows `dmm-gui`'s Mock mode setting** — without `--mock-mode`, `dmm-cli` cycled through every scenario.

### Bug fixes

- **Bluetooth no longer crashes Windows scans or hangs macOS connects** — the crash came near some devices.
- **The mock's readings carry only the digits its display shows** — statistics and exports showed digits the simulated meter never displayed.
- **Import… clears the help left by a failed Connect**
- **Clicking a marker's flag lets you type its note at once**
- **The graph's line keeps its width over a long window** — where a reading repeats between display updates, stretches of it drew as a hairline.
- **Dashed and dotted graph lines move with the data** — their pattern crawled along the curve as readings arrived or the view was dragged.

### Internal

- **Release and dev build downloads carry the version in their name** — such as `dmm-tools-v0.9.0-linux-x86_64.tar.gz`; every release used the same names.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.8.0...v0.9.0

## v0.8.0 — Bluetooth and Four New Meter Brands

Bluetooth arrives, through UNI-T's UT-D07B adapter (verified on a UT61E+) and with new meters from ZOTEK, OWON, Brymen and EEVblog, the ZOYI ZT-5B verified. The GUI gains markers and opens exported files; sub-values get their own graph axes and names.

### Devices

- **The UT61E+ connects over Bluetooth through the UT-D07B adapter** — untested on the other meters UNI-T lists for it ([#25](https://github.com/antoinecellerier/dmm-tools/issues/25)); `--no-bluetooth` or a Settings checkbox turns scanning off.
- **The ZOYI ZT-5B Bluetooth meter is verified, remote keys included** — the ANENG V05B sends the same packets; a simulated ZT-5B lets you try the keys ([#31](https://github.com/antoinecellerier/dmm-tools/issues/31)). Thanks to [@whymzml](https://github.com/whymzml) for the captures.
- **More of the UT181A is confirmed on a real meter** — every dial position, MIN/MAX, REL, Peak, COMP and remote control ([#5](https://github.com/antoinecellerier/dmm-tools/issues/5)); thanks to [@diego351](https://github.com/diego351) for the capture.
- **The UT-D07A Bluetooth adapter is supported experimentally** — untested; UNI-T lists it for the UT171 and UT181A, and a UT71 needs both `--device` and `--adapter` ([#25](https://github.com/antoinecellerier/dmm-tools/issues/25)).
- **UNI-T's UT60BT ([#26](https://github.com/antoinecellerier/dmm-tools/issues/26)) and UT202BT ([#27](https://github.com/antoinecellerier/dmm-tools/issues/27)) Bluetooth meters are supported experimentally**
- **The UT71A–E ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22)) and Voltcraft VC920/VC940/VC960 ([#23](https://github.com/antoinecellerier/dmm-tools/issues/23)) can be picked as experimental models** — auto-detection reports them as a UT804, so name the meter.
- **More ZOTEK Bluetooth meters are supported experimentally, with remote keys** — sold as ZOYI, BSIDE and ANENG: the ZT-300AB / AN9002 ([#28](https://github.com/antoinecellerier/dmm-tools/issues/28)), ZT-5566SE / AN999S ([#29](https://github.com/antoinecellerier/dmm-tools/issues/29)) and ZT-5BQ / ST207 ([#30](https://github.com/antoinecellerier/dmm-tools/issues/30)).
- **OWON's Bluetooth meters and Voltcraft's VC871/VC891/VC915/VC925 PV are supported experimentally** — with remote keys: the OW18B and OW16B ([#39](https://github.com/antoinecellerier/dmm-tools/issues/39)), OW18E ([#40](https://github.com/antoinecellerier/dmm-tools/issues/40)), B33 ([#41](https://github.com/antoinecellerier/dmm-tools/issues/41)), B35T+ ([#42](https://github.com/antoinecellerier/dmm-tools/issues/42)), B41T+ ([#43](https://github.com/antoinecellerier/dmm-tools/issues/43)), CM2100B ([#44](https://github.com/antoinecellerier/dmm-tools/issues/44)), CMS101 and CMS061 ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)), OW65B ([#46](https://github.com/antoinecellerier/dmm-tools/issues/46)), VC871 and OW67B ([#47](https://github.com/antoinecellerier/dmm-tools/issues/47)), VC891 and OW69B ([#48](https://github.com/antoinecellerier/dmm-tools/issues/48)), and VC915 and VC925 PV ([#49](https://github.com/antoinecellerier/dmm-tools/issues/49)).
- **Brymen's BM869s/BM867s ([#34](https://github.com/antoinecellerier/dmm-tools/issues/34)), BM829s/BM827s/BM822s/BM821s ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)) and BM525s/BM521s ([#36](https://github.com/antoinecellerier/dmm-tools/issues/36)) are supported experimentally on the BU-86X cable** — on Linux, reinstall `udev/70-dmm-tools.rules` and replug the cable; on a headless machine, keep a group on the rule — see `docs/setup.md`.
- **Brymen's BM788BT and BM787BT Bluetooth meters are supported experimentally** ([#33](https://github.com/antoinecellerier/dmm-tools/issues/33)).
- **The EEVblog 121GW Bluetooth meter is supported experimentally** — with remote keys ([#32](https://github.com/antoinecellerier/dmm-tools/issues/32)).

### GUI

- **Markers flag moments on the graph, with notes** — `N`, `Ctrl+N`, a log row's `+` or the graph's right-click menu; CSV, JSON and replay exports keep them.
- **Import… opens an exported CSV, JSON or replay file** — with its markers, and a JSON or replay file's graph view; `Ctrl+I`, or `--import FILE` at launch.
- **Sub-values in other units get Y axes of their own** — such as a UT181A's frequency and period beside its voltage; hidden traces stay hidden at the next launch.
- **Named themes: Bubble Gum, Desert, Midnight and Phosphor** — each sets its own light or dark mode; `--theme midnight` picks one at launch.
- **Theme files in the `themes` folder join the Theme row** — Save as theme… writes the colors on screen to one, to keep or share.
- **The top bar links to a newer release when one is out** — downloaded builds check GitHub once a day; Settings turns it off ([#37](https://github.com/antoinecellerier/dmm-tools/issues/37)).
- **`dmm-gui --completions <SHELL>` prints a shell completion script**
- **The recording log scrolls back through the whole recording** — it showed only the last 500 samples.
- **Record keeps the graph's readings** — after a Discard, Export… saves what the graph shows; Record cleared them.
- **Switching Plot: keeps the graph** — such as T1 and T2, or a UT181A's voltage and its frequency; it restarted empty.
- **The graph plots NCV levels** — turning to NCV left the previous mode's trace on screen.
- **More of a UT181A's values are named, such as T1 or AC** — the graph called them Main, Aux1 and Aux2.
- **The Specifications panel covers the ZOYI ZT-5B** — the ANENG V05B, which shares its entry, shows the same figures.
- **A new Sample interval takes effect at once** — it waited for a reconnect.
- **The GUI uses less CPU, and none while paused**
- **Import… and Export… open in the folder last used** — or in Documents, the first time.
- **The window and its panels reopen at the size they were left**
- **Customize colors moves related colors together, and adds Reading, Heading and Frame** — recoloring Background, Text or Data line carries its family, saved changes included; the picker takes pasted hex.
- **A wide big meter puts sub-values beside the reading** — rows under it shrank the reading in a short window.
- **Graph lines can be drawn solid** — a setting for those who don't need sub-values told apart without colour.
- **The graph's mean, reference and cursor labels stay readable when crowded** — they drew over each other and the plot key.
- **The top bar names the link the meter is on** — `UT61E+ · USB cable` or `UT61E+ · Bluetooth`.
- **Settings groups its rows by topic and lists the meters by brand** — the Device row filled several lines of chips.
- **What's New opens on this release, with earlier ones folded**

### CLI

- **`read --import` converts or summarises an exported CSV, JSON or replay file** — with its markers, at once.
- **`read --replay` keeps a recording's markers** — in its CSV, JSON and replay output.
- **Text output names more UT181A values, such as T1 or AC**
- **`capture` ends by checking that auto-detection finds the meter** — after you restart it; the result goes in the report.
- **Shell completions offer `--device` meter ids and `--mock-mode` modes** — regenerate the script to get them.

### Bug fixes

- **A VC-890 on its USB cable reads without timing out**
- **Readings stay current at a sample interval and after Pause** — on Linux, a UT181A, UT171, UT8802, UT8803, UT803/UT804 or VC-880 on USB showed old readings stamped as new.
- **UT61E+ AC+DC V keeps its DC and AC components apart** — the graph, statistics and exports mixed them; UT61E+ CSV exports gain `aux1` columns carrying AC.
- **The integral covers what the graph draws unbroken** — at a 1 s or 2 s sample interval it skipped many readings, and bridged pauses under 2 s.
- **Exported times stay right after the computer sleeps** — every later CSV and JSON time was early by the sleep's length.
- **A replay ends with its recording** — `read --replay` repeated the last reading until Ctrl+C, and the GUI for ever, adding rows the file never had to exports.
- **`read --format replay` dates the file from its first reading** — it was dated from the start of the run, so converted times came out early.
- **A UT181A no longer shows OL, or warns, after each switch** — it shows `----` until the new reading arrives.
- **The graph restarts when the dial turns to a mode showing OL** — it carried on the previous mode's trace.
- **A UT181A shows Ω, kΩ, MΩ and µ like other meters** — it showed `~`, `k~`, `M~` and `u`, and volts and amps carried AC/DC suffixes.
- **`dmm-cli` reports a pulled cable as an error, not a silent meter** — it said to switch data transmission on, also for any argument containing "timeout".
- **A UT181A no longer warns in AC+DC, dB, T1-T2 or MIN/MAX**
- **`dmm-cli capture` shows OL for an over-range reading** — the line to confirm showed only the unit, so a correct "no" stopped the run driving the meter.
- **A UT181A in Peak no longer sends Auto range or MIN/MAX** — the meter refused both, and `dmm-cli capture` gave up sweeping after three Peak modes.
- **Disconnect after a reconnect releases the meter at once** — with a sample interval set, it held the link until the next sample.
- **`dmm-cli capture` no longer passes a key step whose key did nothing** — a flickering last digit counted as the key's effect.
- **Big meter mode no longer cuts off buttons after a resize**
- **Exporting a long recording as JSON no longer freezes the GUI**
- **The GUI stops redrawing nonstop when tiled smaller than it fits** — it redrew at the screen's refresh rate on tiling window managers.

### Documentation

- **Downloads include the licences of the third-party code they contain** — open `THIRD-PARTY-LICENSES.html`.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.7.0...v0.8.0

## v0.7.0 — Auto-Detection, Meter Control and Newly Verified Models

The GUI and CLI auto-detect the connected meter and switch mode and range on meters that take commands, the graph keeps hours of readings instead of minutes, and usability fixes land throughout. The UT804 now decodes readings and the UT61B+ reads volts correctly, both verified through the redesigned `capture` workflow; the UT181A is partly verified and shows its sub-values.

### Devices

- **The UT804 is a verified model** — it connected but no reading ever decoded; thanks to [@clazie](https://github.com/clazie) for testing on a real meter.
- **The UT61B+ is a verified model** — thanks to [@ChrisTheExpie](https://github.com/ChrisTheExpie) for the captures.
- **The UT181A is listed as partly verified** — thanks to [@alexander-magon](https://github.com/alexander-magon) and [@diego351](https://github.com/diego351) for running it on real meters.

### GUI

- **Auto-detect is the default device** — the meter on the cable is identified and remembered, so later sessions open it directly.
- **Switch the meter's function and range from the readout** — the mode and range labels are dropdowns on the UT61+/UT161, UT181A, VC-880 and VC-890.
- **Scale button converts readings from probes and sensors the meter doesn't know** — a factor, offset and unit label turn the reading into what the sensor measures; the meter's value stays alongside as `Raw`.
- **A recording exports as JSON or a replay file** — `--replay` plays back the GUI's replay file or `dmm-cli read --format replay`'s.
- **Export… works without pressing Record** — with nothing recorded, it saves the readings the graph holds.
- **Discard drops a stopped recording** — a recording stayed until the next one replaced it.
- **REL button on the UT181A**
- **Exports are named after the meter, mode and recording start** — every save opened on `measurements.csv`.
- **The graph and timeline keep the whole session** — up to 500K samples (~14 h at 10 Hz) instead of ~17 minutes; a **Buffer size** setting moves the bound.
- **Ctrl + wheel zooms the graph, a plain wheel scrolls** — any wheel tick used to zoom the graph and leave live mode; a pinch zooms too.
- **`Ctrl+O` connects, `Ctrl+W` quits, `F1` opens help, `F11` toggles fullscreen** — the documented `Ctrl+Shift+C` never fired, `Ctrl+W` only closed the help and `?` was the only help key.
- **macOS shortcuts use `Cmd`, and `Cmd+M` minimises** — the shortcut help said `Ctrl` on every row.
- **Graph overlays toggle from the keyboard** — `M` mean, `X` min/max, `R` reference values, `T` triggers, `C` cursors.
- **Sub-values in the reading display and recording log** — a UT181A's second thermocouple, frequency and period, REL reference or MIN/MAX extremes were never shown; screen readers read them too.
- **Graph plots sub-values** — **Plot:** picks the series; **Show:** overlays same-unit ones such as T2 or a REL reference, dashed.
- **CSV export carries sub-values** — `auxN_label`/`auxN_value`/`auxN_unit` columns for the UT181A and UT171, or any meter with a scale set.
- **The Specifications panel covers the UT181A, UT803 and UT804**
- **The Specifications panel folds to one line, and Settings picks its fields**
- **Border and Weak text colours in Customize colors** — separators, panel edges, hints and captions were fixed per preset.
- **Every panel scrolls when the window is too short** — the shortcut help, the settings rows and the stats, graph and recording below the reading were cut off.
- **Toasts show in every layout** — minimal mode never showed them and a narrow top bar cut them off.
- **Big meter modes name the connection problem** — the help steps were pushed off screen below the reading; hover the line for them.
- **The meter's toggle buttons fill in when their mode is on**
- **Custom Accent and Text colours reach the toggles and headings** — toggles that are on kept a fixed blue; a saturated Text colour washed out in bold headings.
- **Side-column headings are muted, so the readings stand out**
- **Secondary text meets AA contrast** — the mode line, sub-value labels, hint captions and the gaps warning were too faint.
- **The status line, hints and toolbar captions are larger**
- **Always on top says it is unavailable on Wayland** — the checkbox and `Ctrl+T` toggled a setting that did nothing there.
- **Cable-not-found help suggests another USB port** — on Windows the steps stopped at the driver download.
- **Meter and cable warnings print to the terminal without setting `RUST_LOG`** — data the app doesn't recognise says so once, with where to report it.

### CLI

- **The meter on the cable is identified for you** — `--device` only pins a model; when nothing answers, the steps that switch each meter's output on are printed.
- **`get` and `set` read and switch the meter's mode, range and toggles** — on the UT61+/UT161, UT181A, VC-880/VC650BT and VC-890; `get --format json` for scripts.
- **`read` converts readings from probes and sensors the meter doesn't know** — `--scale`, `--offset` and `--unit` turn the reading into what the sensor measures; the meter's value stays alongside as `Raw`.
- **`read --format replay` saves a session and `read --replay` plays it back** — the CLI runs a recording with no meter attached.
- **Capture drives the meter and waits for readings itself** — every step stopped for an Enter and filed whatever was on screen; on meters that take commands it sets each range, flag and sub-mode.
- **Capture covers every sub-mode and lists the equipment up front** — AC current, AC+DC, LPF, AC mV and the UT181A's Hz, Peak and dB had no step; a thermocouple or battery turned up mid-run.
- **Capture reports carry every wire byte, parse error and sub-value** — a step the tool couldn't decode was saved empty; a meter that never answered left nothing; confirmations and `debug` showed only the main reading.
- **`capture --unverified` runs only the steps no report has confirmed** — `--list-steps --format md` prints that checklist for an issue; `--plan` runs a maintainer-written step file.
- **A capture report is named after the meter you chose** — every meter that reports no name of its own wrote `capture-unknown.yaml`.
- **Capture asks whether the reading matched and says how to resume** — answering the old prompt "correct" filed a mismatch; a run with steps left signed off as complete.
- **REL on the UT181A** — `set rel on`, or `command rel` to toggle it.
- **`read -o` picks the format from the file name** — `-o readings.json` writes JSON; `-o` alone names the file after the meter and the run.
- **Sub-values in CSV output** — `read --format csv` gains `auxN_label`/`auxN_value`/`auxN_unit` columns for the UT181A and UT171, or any meter with a scale set.
- **UT181A sub-values say what they are** — a second thermocouple, a frequency and its period all read "Aux1" or "Aux2".
- **Mock modes with sub-values and noise** — `--mock-mode acv-hz`, `temp2`, `temp-diff` and `temp-diff-rev` stand in for a UT181A; `noise` is a spiky DC signal for the graph.
- **Meter and cable warnings print without setting `RUST_LOG`** — data the tool doesn't recognise says so once, with where to report it.

### Bug fixes

- **The udev rule works on Fedora and other distributions without `plugdev`** — install `70-dmm-tools.rules` and replug the cable; delete `/etc/udev/rules.d/99-dmm-tools.rules` if you installed a previous release. Headless machines keep a group on the rule: see `docs/setup.md`.
- **UT61B+ and UT61D+ read DC V and AC V in volts** — readings under 60 V came out in mV, and higher ones named the wrong range.
- **UT61E+ frequencies above 220 kHz show their unit** — the reading came with no unit; likewise above 1 MHz on the UT61B+ and UT61D+.
- **UT61E+ AC+DC V readings flag the DC component in JSON output** — the `dc` flag was set on the AC component's readings instead.
- **UT61+/UT161 NCV shows the detected level**
- **UT8802 negative readings show their sign**
- **`read --integrate` keeps CSV columns aligned for units it cannot integrate** — with a unit like W or Ω the rows lacked two cells, shifting the sub-value columns.
- **UT61+/UT161 meters name the top AC V range 1000V** — it read 750V.
- **The UT61+/UT161 Specifications panel matches the manual** — the UT61B+/UT61D+ 600mV DC accuracy and the UT61E+ resistance open-circuit voltage were wrong.
- **A lone accuracy figure keeps its frequency range in the Specifications panel** — UT61E+ AC+DC V and LPF V showed the figure without it.
- **VC-880 and VC-890 report the AVG flag**
- **Capture reports' confirmation line names every flag** — HV, LOW BAT, LEAD ERR, COMP and REC were left out.
- **The graph's time axis keeps its seconds past the first hour** — a zoomed-in window then labelled every grid mark alike.
- **Record asks before discarding a recording started during an export** — started while a save dialog was open, the next Record discarded it without asking.
- **UT61+/UT161 meters offer HOLD, REL, MIN/MAX and RANGE only where they work** — continuity, diode, capacitance, Hz, duty, NCV and AC+DC V offered controls that did nothing.
- **RANGE steps through the UT181A's manual ranges** — every press jumped back to the first range.
- **A UT181A command the meter refuses is reported as an error**
- **Resuming a capture keeps its freeform steps**
- **Minimap trace stays smooth as the session grows** — past about one sample per pixel it broke into beads and dashes.
- **Peak MIN/MAX badges show in the reading display**
- **Colour swatches wrap in a narrow settings panel** — the Graph row ran off the right edge with **Customize colors** open.
- **Clicking a theme chip keeps keyboard focus on it** — the focus ring landed on the next chip.
- **Cursor readouts stay inside the graph and off the trace** — near the right edge they ran off the plot.

### Documentation

- **Downloads carry the user docs as web pages** — open `README.html`; its screenshots and command output are generated from the release they ship with.

### Internal

- **Nightly dev builds for all six platforms** — try unreleased changes without installing a Rust toolchain and building from source.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.6.0...v0.7.0

## v0.6.0 — Display Fidelity and Connection Fixes

Overloads are shaded instead of breaking the graph line, and readings show what the meter shows (OL, digits, unit magnitudes, HV, model names). Pause, reconnect and corrupted-frame handling are fixed; CLI output carries every sub-value and flag.

### GUI

- **Overload shading on the graph and minimap** — an over-range stretch was drawn through or shown as a dropout; it is now a filled band the crosshair and screen reader report.
- **Record confirms before discarding an unexported capture** — pressing Record again used to clear the buffer silently; the prompt only appears for samples never written to a CSV.
- **System theme** — `--theme system` always rendered Dark and Settings had no System option; it now tracks the desktop (Dark when no preference is reported).
- **High-voltage warning badge** — the HV indicator showed only in the recording panel and CSV; it now leads the live status badges and is announced to screen readers.
- **`sample_interval_ms` is capped at 60 s** — a value hand-edited to minutes in `settings.json` made the GUI look hung; the clamp logs a warning.

### CLI

- **Meter sub-values in text, JSON and capture output** — the UT181A's REL, MIN/MAX and Peak values and the UT171's frequency were parsed then dropped; JSON carries them in `aux` and CSV is unchanged.
- **JSON output reports the LoZ and VOID flags** — both were missing from `flags`, so a script could not tell a VC-890 had voided a reading.
- **Capture reports record every status flag** — `lead_error`, `comp`, `record`, `loz` and `void` were dropped, so a capture showing VOID or a lead error arrived looking clean.

### Bug fixes

- **The help overlay says when bare-key shortcuts are disabled** — whenever any widget has keyboard focus, not only a text field; `Escape` releases it.
- **Device aliases work everywhere in the GUI** — an alias in `settings.json` (`"ut61e+"`) connected, but the Manual link, the top-bar model name ("DMM") and the mock-mode selector didn't recognise it.
- **The GUI starts faster on Linux** — every launch rewrote the icon files and desktop entry, then waited for the icon cache to rebuild.
- **The Specifications panel works with the mock device** — it was always empty in mock mode.
- **"Waiting for meter…" no longer lingers after disconnecting** — it stayed up if the meter went quiet before you clicked Disconnect.
- **Reference-line markers no longer bury a steady trace** — a reading sitting exactly on the reference value (open leads against Ref 0) counted as a crossing on every sample.
- **The minimap keeps showing full history while the graph is zoomed** — a box zoom or fixed Y range rescaled it too, flattening the trace against the strip's edges until Reset Zoom.
- **Exporting a long recording no longer doubles memory use** — a full 500K-sample capture could be OOM-killed at the moment of saving; recordings also hold ~20% less memory.
- **Disconnect and Ctrl-C take effect immediately at slow sample intervals** — the GUI held the meter open for up to 4 s after Disconnect, and `dmm-cli read --interval-ms` sat out the full interval before honouring Ctrl-C.
- **Exported CSVs name the meter the samples came from** — the `# device:` header used the current Settings selection, so switching meters after recording mislabelled the file.
- **Pause actually stops talking to the meter** — it was a display-only freeze, so unplugging while paused triggered the reconnect loop; device buttons still work while paused.
- **Graph and session statistics reset when the mode or unit changes** — a dial turn relabelled stale Min/Max/Avg with the new unit; auto-ranging a decade (219 Ω → 0.22 kΩ) collapsed the trace and mixed scales.
- **UT171 readings no longer print 17 digits** — 12.345 V was reported as `12.345000267028809` by `dmm-cli read`, in CSV and in the GUI.
- **UT8802 and UT8803 overloads read "OL" instead of a plausible number** — open leads in resistance mode read `0` in the GUI and recording panel; the CSV column was already right.
- **The GUI no longer crashes in Continuity or Diode mode** — modes with no published accuracy figure panicked the compact and big-meter spec lines.
- **A malformed colour in `settings.json` no longer stops the GUI from starting** — it crashed on load instead of falling back to the default palette.
- **Meters on a CH9325 or CH9329 cable now deliver readings** — an idle poll was treated as a lost connection, so UT803/UT804 timed out on every measurement.
- **UT8802 readings carry the right unit magnitude** — the range prefix was dropped, so 10 nF logged as "10.00 F" and 1.5 MHz as "1.500 Hz"; kΩ/MΩ and mV likewise.
- **Export CSV says so when there is nothing to export** — clicking it or pressing Ctrl+E before recording did nothing at all.
- **The reconnect loop can be cancelled** — the tooltip said "click Disconnect to stop", but no Disconnect button was shown and `Ctrl+Shift+C` did nothing.
- **The graph no longer goes blank after a mode change while zoomed** — a box-zoomed Y range stayed pinned when the dial moved; changing mode now releases the zoom, like Clear and Reset Zoom.
- **The right USB cable is picked when several are plugged in** — a UT803 beside a UT61E+ opened the wrong cable ("No response from meter"); the selected meter's cable is now tried first.
- **Meters that share a protocol report their own model** — UT161B/D/E and the Voltcraft VC650BT reported the model whose tables they reuse (UT161E as "UNI-T UT61E+") and passed as hardware-verified, with no EXPERIMENTAL badge.
- **CSV exports are numeric again for negative readings** — the UT61E+'s detached minus sign put a space in the `value` column, so spreadsheets typed it as text; GUI and CLI alike.
- **The GUI no longer claims to be connected after acquisition dies** — the status stayed green and the controls enabled although no reading would ever arrive.
- **A single corrupted reading no longer drops the GUI connection** — one bad frame forced a full reconnect (a two-second gap and a beep); an unrecognised dial position no longer loops on reconnect either.
- **`dmm-cli read --format csv` can no longer be corrupted by meter text** — a comma, quote or newline in a device-derived field shifted every later column; ordinary rows are byte-identical, quoting appears only when needed.
- **`capture` offers the freeform pass again** — the pass had stopped running; `--list-steps` now lists the device's step IDs, and an unknown `--steps` ID is an error, not an empty report.
- **`read`'s closing summary no longer mixes units** — Min/Max/Avg accumulated across a unit change and printed without a unit; they now reset and the summary names the unit.
- **`read` survives an unreadable frame instead of exiting** — one bad checksum ended an overnight `--count 0` run; bad frames are now skipped, warned about and counted in the summary.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.5.0...v0.6.0

## v0.5.0 — Accessibility Pass and Protocol Corrections

The GUI is fully keyboard- and screen-reader-operable, with tooltips throughout and graph box zoom. Five protocol decoders (UT803/UT804, UT181A, UT171, UT8802, UT8803) are corrected against real frame formats, and timestamps follow acquisition time.

### GUI

- **Full keyboard and screen-reader accessibility pass** — every interactive widget (icon buttons, color swatches, minimap, split bars, version label) now has an accessible name and visible focus ring; toggle buttons (HOLD, REL, LIVE, …) announce on/off state; the main reading is a polite live region with active status flags spoken alongside the value; the graph exposes a one-line text summary; top bar / main / status are marked as landmarks; arrow keys drive custom widgets (minimap pan, split-bar resize, color sliders); the `?` overlay traps focus.
- **Hover tooltips on every control** — every button, toggle, link, and setting shows a descriptive tooltip with its keyboard shortcut. Device-command tooltips (HOLD, REL, RANGE, …) use device-agnostic wording so they stay accurate across meter families.
- **Graph box zoom** — Shift-drag to draw a rectangle; on release the view zooms to that time and value range. Escape cancels mid-drag. A new **Reset Zoom** toolbar button (also bound to double-click on the plot) returns the graph to live follow with auto Y.
- **Help overlay covers mouse gestures** — the `?` popup (renamed "Keyboard & Mouse") documents drag pan, Shift-drag zoom, wheel zoom, double-click reset, cursor placement, and minimap drag.
- **Reconnect progress is visible** — the connection-status button shows the current attempt counter ("Reconnecting (attempt 3)…") with the latest failure reason in its tooltip, and a Disconnect click is picked up immediately instead of after the next retry interval (up to 2 s).
- **VC-890 LoZ and VOID badges** — the GUI and CLI now surface the meter's low-impedance measurement indicator and the "reading voided" marker alongside the other status flags, and the screen-reader live region announces them when they toggle.

### Bug fixes

- **Status text colors now meet WCAG AA contrast in every theme/preset combination** — six status colors fell short on one background (e.g. success toasts and the LIVE indicator in light mode, error toasts in dark mode); a new automated check verifies every text color numerically in both themes.
- **Settings and CSV exports can no longer be corrupted by a crash mid-write** — both are written to a temporary file and atomically renamed into place, so a kill or full disk leaves the previous file intact instead of a truncated one.
- **UT803/UT804 protocol overhaul** — negative readings now show as negative (the sign bit was previously misread as HOLD), values get the right decimal point (the position tables were inverted), most UT804 mode names and units are corrected (e.g. the µA/mA/A and temperature dial positions were mislabeled), overload displays as OL instead of a bogus number, and the UT803 — which speaks a different frame layout than the UT804 — gets its own parser instead of one that rejected every frame.
- **UT181A mode names and temperature units fixed** — AC+DC current modes are no longer mislabeled "Hz", mV DC Peak / continuity-open / diode-alarm modes are named correctly, the temperature display arrangements (T1/T2 and differentials) are distinguished, and °C/°F unit strings display properly instead of "�C"/"�F". COMP mode limits now show the right number of decimal places, and the HOLD command uses the button-code form expected by the meter.
- **UT171 frame decoding fixed** — the frame length and checksum were computed with an off-by-one model, so a real UT171 could never deliver a valid reading; framing now matches the meter's actual format (identical to UT181A). Resistance readings now carry the right magnitude (kΩ/MΩ on upper ranges), and the second display on AC voltage modes is labeled as a frequency in kHz.
- **UT61E+ recovers from a corrupted frame on the next reading** — corrupt data is discarded after a checksum error (matching the vendor software); previously the bad frame stayed buffered and every subsequent reading failed until reconnect.
- **UT8802/UT8803 connections no longer stall on unexpected frames** — a non-measurement or corrupt-length frame is now skipped immediately instead of blocking measurement extraction until an internal buffer filled (~65 s of lost readings).
- **UT8803 readings now show the correct unit magnitude** — the displayed unit carries the range's prefix (mV, kΩ, MΩ, mH, nF/µF/mF, kHz/MHz) as the meter's value is range-relative; previously a 5.999 kΩ reading showed as "5.999 Ω". The ESR sub-modes (Inductance R, Capacitance R) now report Ω instead of H/F, the Q/D factor sub-modes are unitless, and the DC indicator follows the dial mode.
- **UT8802 and UT8803 no longer send a spurious 0x5A byte on connect** — the vendor software never sends it to these meters (it belongs to a different meter family's init); they stream unprompted.
- **UT8802 readings no longer have their digits reversed** — the display digits were decoded in the opposite order from the meter's wire format (e.g. a reading of 1234.5 displayed as 5432.1). Overload is now detected from the meter's overload flag instead of a display-digit heuristic, and the AC/DC indicator now follows the dial position (the byte previously read as "AC/DC coupling" is actually the diode/SCR probe-direction indicator).
- **VC-890 low-pass (ACV LPF) mode now reports its fixed 1000V range** — the vendor protocol ignores the range byte in LPF mode, so the range label no longer depends on an undefined byte (previously it could show 6V–1000V or nothing).
- **Graph frame rate no longer degrades as history grows** — per-frame work now scales with the visible window instead of the full 10 000-point buffer, and the minimap keeps a steady frame rate at full history.
- **Graph drag-to-pan works in live mode** — starting a drag in live mode snaps the view to the current end of data and drops out of live, matching the scroll-wheel behaviour. Previously drag was silently inert while following live data.
- **Graph X-axis labels gain sub-second precision** — tight zooms (e.g. a 0.5 s span) no longer produce duplicate "9 s" labels; labels now use the grid step to add decimals when it's sub-second (e.g. "9.25 s", "1m 30.5s").
- **Graph X axis reflects acquisition time, not UI drain time** — each point carries the timestamp captured at the device read, so UI work or CPU load no longer warps the X axis during drag/zoom/toasts.
- **Measurement pacing no longer drifts** — the GUI acquisition thread and the CLI `read`/`debug` loops sleep until the next tick boundary instead of adding a fixed delay after each read, so sample cadence stays on schedule under load.
- **Recorded and exported timestamps reflect acquisition time** — recorded samples and CLI CSV/JSON rows now use each measurement's acquisition time instead of the moment the row was formatted, so exported timestamps line up with when the device produced each reading.
- **Integrator flags skipped intervals** — intervals longer than the 2 s limit are still skipped (to avoid post-disconnect spikes), but the CLI `read --integrate` summary and the GUI stats panel now show the skipped count instead of silently reporting `0`, and the first skip logs a warning.
- **Mock meter no longer shows impossible states** — Peak and MIN/MAX can't be active at once (each ends the other, as on the real meter), and Peak presses are ignored in DC modes like the real UT61E+.
- **Mock waveforms are smoother and loop seamlessly** — scenario waveforms are now driven by elapsed time and are periodic over their duration, so scheduling jitter no longer shows as visible noise and pinned mock modes no longer snap at the loop point. The capacitance and temperature sawtooths became triangles for the same reason.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.4.0...v0.5.0

## v0.4.0 — Renamed to dmm-tools, Seven Device Families

The project is renamed from its UT61E+ origin to dmm-tools (breaking, see below). Support widens to seven device families over three USB cable types, the GUI gains themes, big-meter mode and time integrals, and macOS/ARM binaries ship.

### Breaking changes

- **Renamed crates and binaries** to remove the UT61E+-specific naming now that the project supports seven device families. The CLI binary is now `dmm-cli` (was `ut61eplus`), the GUI binary is now `dmm-gui` (was `ut61eplus-gui`), and the library crate is now `dmm-lib` (was `ut61eplus-lib`). Workspace directories moved to `crates/dmm-{lib,cli,gui}/`. Update any scripts, install commands, or `RUST_LOG` filters accordingly:

  ```sh
  cargo install --git <url> dmm-cli dmm-gui       # was: ut61eplus-cli / ut61eplus-gui
  RUST_LOG=dmm_lib=trace dmm-cli debug             # was: ut61eplus_lib / ut61eplus
  ```

  The GUI settings file also moves, from `~/.config/ut61eplus/settings.json` to `~/.config/dmm-tools/settings.json` (and equivalent on other platforms). **Existing settings will not be migrated automatically** — copy the old file manually or re-configure from scratch. Device IDs (`--device ut61eplus`) and protocol module names (`dmm_lib::protocol::ut61eplus::*`) are unchanged — they refer to the UT61-plus device protocol family, not the tool.

- **CLI `--device` default changed.** The CLI no longer silently defaults to `ut61eplus`. New resolution order: explicit `--device` flag → `device_family` in the shared `settings.json` (written by `dmm-gui`) → registry default (currently `ut61eplus`). When the final fallback is used, the CLI prints a dim one-line notice on stderr suggesting the user either pass `--device` or set it in the GUI settings. Scripts that relied on the implicit default still work but will print the notice; add `--device ut61eplus` to silence it.

### New device support

| Family | Models | Transport | Status |
|--------|--------|-----------|--------|
| **UT8802** | UT8802 | CP2110 | Experimental |
| **UT803/UT804** | UT803, UT804 | CH9325 | Experimental |
| **VC-880** | VC-880, VC650BT | CP2110 | Experimental |
| **VC-890** | VC-890 | CP2110 | Experimental |

**UT181A**: now **partially verified on real hardware** — init handshake, frame extraction, and VDC float32 parsing confirmed on a real UT181A (CH9329 cable) by [@alexander-magon](https://github.com/alexander-magon) ([issue #5](https://github.com/antoinecellerier/dmm-tools/issues/5), [PR #8](https://github.com/antoinecellerier/dmm-tools/pull/8)). Other modes, format variants (Relative, Min/Max, Peak, COMP), and recording features still need testing.

### GUI

- **Configurable color theme** — presets (Default, Colorblind, High Contrast, Monochrome) and per-color overrides in the settings panel. All choices respect light/dark mode.
- **Big meter mode** — `Ctrl+B` cycles off / full / minimal, with a matching toolbar toggle button. Minimal mode inlines mode and flags on the same line as the value. Font scaling and layout adapt to small window sizes.
- **Time-integral cursor readout** — when both cursors are placed on a current or voltage graph, the readout adds ∫ alongside ΔT and the value delta. Current modes display charge (Ah/mAh/µAh); voltage modes display V·s / mV·s.
- **Running integral in statistics** — cumulative ∫ row in the statistics panel for current and voltage modes. Resets with the Reset button or `Ctrl+L`.
- **MIN/MAX and Peak buttons now cycle without exiting** — clicking cycles MAX ↔ MIN (or P-MAX ↔ P-MIN), matching the meter's short-press behavior. A separate "x" button exits the mode.
- **Minimap bracket resize handles** — drag a bracket edge to resize the viewport to an arbitrary time width. The opposite edge stays anchored; the cursor changes to a resize icon on hover.
- **"What's New" changelog popup** — shown automatically on first launch after a release upgrade, and reopenable by clicking the version label in the top bar. Renders the embedded `CHANGELOG.md` with full markdown formatting.
- **Experimental device feedback links** — the EXPERIMENTAL badge is now a clickable link to the per-device GitHub verification issue, with a model-specific tooltip. The cable-not-found help panel includes the same link.
- **GUI command-line arguments** — the GUI binary now accepts `--device`, `--theme`, `--mock-mode`, `--renderer`, and `--adapter`. Overrides are session-only and don't overwrite saved settings; `--mock-mode` implies `--device mock`.
- **`--renderer` flag** — select `wgpu` or `glow` backend. Defaults to `wgpu` with automatic fallback to `glow` if GPU init fails (e.g. OpenGL 2.1-only GPUs like the Raspberry Pi 3).
- **`--adapter` flag** — select a specific USB adapter (by serial number or HID device path) when multiple are connected. Available on both the GUI and CLI; mismatch errors enumerate connected adapters inline.
- **Always-on-top and hide-decorations settings** — pin the window above others or remove the title bar and window borders.
- **App icon and Linux desktop integration** — embedded SVG/PNG icon used as the window icon on all platforms, plus auto-installed `.desktop` entry and GNOME `app_id` so Wayland compositors and alt-tab show the correct app name and icon.
- Auto-stop recording when the buffer is full (500K samples) instead of silently dropping new samples — a toast announces the stop.
- Show the saved filename in the CSV export toast.
- Clear cursors on graph reset and on mode change.

### CLI

- **`--integrate` flag** on the `read` command — adds cumulative time-integral columns (`integral`, `integral_unit`) to CSV and JSON output, appends `[∫ value unit]` in text format, and prints the total integral and elapsed time in the session summary. Useful for coulomb counting (e.g. battery capacity).
- **`--adapter` flag** — select a specific USB adapter when multiple are connected. See the GUI section above for details (same flag, same precedence).
- **Device model metadata** in exports — `device_model` and `device_serial` columns/fields in CSV and JSON output.
- Show device-specific activation instructions after repeated timeouts.
- Handle `EINTR` in the read loop so Ctrl-C prints the session summary cleanly.

### Library

- **CH9329 transport** — UT-D09 USB cable support (used by UT171, UT181A, and others).
- **CH9325 transport** — WCH/QinHeng HID bridge used by the UT803/UT804.
- **FS9721 frame extractor** — LCD-segment protocol decoder used by the UT803/UT804.
- **`Measurement::aux_values`** with new `AuxValue` type, for secondary readings (e.g. UT181A's frequency/duty alongside primary value).
- **`StatusFlags`** gains `lead_error`, `comp`, and `record` fields.
- **`Integrator`** in `stats.rs` — trapezoidal-rule time integrator with gap detection, overload handling, and clock-backward safety via `checked_duration_since()`. Powers both the GUI and CLI integral features.
- **`integral_unit_info()`** maps measurement units to display units for integrals (A→Ah, mA→mAh, µA→µAh, V→V·s, mV→mV·s).
- UT181A: range labels, precision-byte display formatting, and capture steps for format verification.
- Mock MIN/MAX and Peak behavior updated to match the real device.

### Bug fixes

- Fix UT181A device init commands (thanks to [@alexander-magon](https://github.com/alexander-magon), [PR #8](https://github.com/antoinecellerier/dmm-tools/pull/8)).
- Fix UT181A measurement format parsing for all variants.
- Fix UT61E+ bar graph byte decoding — bytes 9–10 are decimal digits (`tens*10 + ones`), not a nibble shift.
- Fix GUI cable-not-found detection so the help panel actually appears.
- Fix big meter scaling: hash-based cache key, no more wrap oscillation at threshold widths.

### Build

- macOS builds (ARM + Intel) in CI and release workflows.
- Linux ARM and Windows ARM release builds.
- Treat compiler warnings as errors across all builds.

### Internal

- **Dependency updates** — eframe/egui 0.31→0.34 (new Panel API, font hinting, viewport improvements), egui_plot 0.31→0.35 (per-axis bounds, filled areas, grid styling), egui_commonmark 0.20→0.23, rfd 0.15→0.17, console 0.15→0.16. Replaced deprecated `serde_yaml` with `serde_yaml_ng` (drop-in, addresses RUSTSEC-2025-0068).
- **New `dmm-settings` crate** owns the config-file schema that both the CLI and GUI agree on (currently just `device_family`). The GUI's full `Settings` struct flattens `SharedSettings` via `#[serde(flatten)]` so the on-disk JSON shape is unchanged, but the contract between the two binaries is now compile-enforced by a single Rust type rather than a string literal in two places. GUI-only settings (color overrides, panel visibility, theme, zoom) stay in `dmm-gui`.

### Documentation

- Verified MIN/MAX, Peak, and SELECT2 protocol behavior against real UT61E+ hardware.
- Verified HV flag, DC V range table, and DC mV mode.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.3.0...v0.4.0

## v0.3.0 — Specifications, Keyboard Shortcuts & Mock Device

This release adds live per-range specification display from device manuals, full keyboard navigation, screen reader support, and a simulated mock device for testing without hardware. Under the hood, a central device registry simplifies adding new meters, and a large refactoring improves code organization with 282 tests (up from 209).

### GUI

- **Specifications panel** — shows per-range resolution, accuracy (with frequency bands for AC), input impedance, and notes from the device manual. Updates live as the meter changes mode/range. Covers UT61E+, UT61B+, UT61D+, UT161 family, and Mock. Includes "Manual" hyperlink when a URL is configured.
- **Keyboard shortcuts** — `Ctrl+Shift+C` connect, `Space` pause, `Ctrl+L` clear, `Ctrl+R` record, `Ctrl+E` export, `Ctrl+±/0` zoom, `[`/`]` time window, arrows/Home/End graph navigation. Press `?` for in-app reference.
- **Accessibility** — AccessKit labels on icon-only buttons (`?`, gear) and the minimap for screen reader support.
- **Responsive top bar** — wraps to two rows when the window is too narrow.
- **Mock device** — simulated device in the device selector for testing and demos. Cycles through DC V, AC V, Ohms, Capacitance, Hz, Temperature, DC mA, Overload, and NCV. Configurable via "Mock mode" setting. Remote control buttons toggle flags, SELECT advances mode.
- **Device registry** — device selector populated from a central registry. Adding a new device requires zero GUI code changes.
- Display unit now uses the same font size as the measurement value.
- Recording sample values use `display_raw` for stable formatting.

### CLI

- **Mock device** (`--device mock`) — simulated measurements without hardware. Supports `read` (with `--mock-mode` to pin a specific mode) and `command`. Useful for testing output formats and scripting.
- **Device registry** — `--device` flag resolved through central registry. Adding a new device requires zero CLI code changes.
- Validation messaging now directs users to `capture` instead of `debug` for device verification.

### Library

- **Device registry** (`protocol/registry.rs`) — single source of truth for all selectable devices with IDs, aliases, display names, activation instructions, and protocol factory functions.
- **Specification data** — per-range accuracy, resolution, input impedance, and notes for UT61E+, UT61B+, UT61D+, and UT161 family, transcribed from device manuals. Accessible via `lookup_spec()` and `lookup_mode_spec()`.
- **Mock protocol** — `MockProtocol` implementing the `Protocol` trait with configurable scenarios, flag toggling, and mode cycling.
- `Measurement` string fields use `Cow<'static, str>` to avoid heap allocation for static table data.
- `RunningStats` moved to lib crate for reuse across CLI and GUI.
- Shared `read_frame()` helper in framing module.
- Golden tests switched from JSON to capture-compatible YAML format.

### Bug fixes

- Use `checked_duration_since()` instead of `duration_since()` in graph gap detection — prevents panic on backward clock jumps (VM suspend, NTP correction).
- Fix tab order for top bar right-side items (settings gear, help link).
- Fix angle brackets in docs rendered as invisible HTML on GitHub.

### Internal

- Large-scale refactoring: split `app.rs` into focused modules (graph, recording, display, settings, theme, controls), extracted shared helpers, deduplicated test utilities, replaced magic numbers with named constants.
- 282 tests (up from 209 in v0.2.0).

### Documentation

- End-to-end guide for adding device support (`docs/adding-devices.md`).
- Non-UNI-T device candidate research and VC880/VC650BT implementation plan.
- GUI reference, CLI reference, UX design, and architecture docs updated for all new features.
- `dump_specs` example for verifying specification data against manuals.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.2.0...v0.3.0

## v0.2.0 — Multi-Device Protocol Support

Rearchitects the library to support multiple UNI-T multimeter families behind a common Protocol trait.

### New device support

| Family | Models | Status |
|--------|--------|--------|
| **UT61+/UT161** | UT61E+, UT61B+, UT61D+, UT161B/D/E | Verified (UT61E+), device tables for all |
| **UT8803** | UT8803, UT8803E | Experimental — streaming protocol, 21-byte frames |
| **UT171** | UT171A/B/C | Experimental — streaming, float32 values, 26 modes |
| **UT181A** | UT181A | Experimental — streaming, float32 + unit strings, 97 modes |

### CLI

- `--device` flag for selecting device family.
- `command` subcommand accepts free-form command names; run with no args to list available commands per device.
- JSON output includes `"experimental": true/false` field.
- Experimental warning on connect for unverified protocols.
- Device-specific activation instructions shown after 5 consecutive timeouts.

### GUI

- Device selector in settings panel.
- EXPERIMENTAL badge in top bar for unverified protocols.
- Device-dependent remote controls — buttons only shown for supported commands.
- Device name shown in top bar.
- Float value display fallback for protocols without ASCII display strings.

### Library

- `Protocol` trait: `init`, `request_measurement`, `send_command`, `get_name`, `profile`, `capture_steps`.
- Unified `Measurement` type with string-based mode/unit/range fields.
- Shared framing functions for BE16, alternating-byte, 1-byte LE16, and 2-byte LE16 checksums.
- Golden file test infrastructure.
- 209 tests passing.

**Full Changelog**: https://github.com/antoinecellerier/dmm-tools/compare/v0.1.0...v0.2.0

## v0.1.0 — First Release

First release of dmm-tools — CLI and GUI for the UNI-T UT61E+ multimeter over USB.

### CLI

- Live measurement streaming with text, CSV, and JSON output.
- Remote control — send button presses (hold, rel, range, min/max, peak, light, select).
- Shell completions for bash, zsh, fish, and PowerShell.
- Raw hex dump mode for protocol debugging.
- Guided protocol capture wizard for bug reports and verification.

### GUI

- Real-time value display with large monospace readout and flag badges.
- Time-series graph with 10K-point scrollable history and minimap.
- Graph overlays: mean line, min/max envelope, reference lines with trigger markers, measurement cursors.
- Statistics (min/max/avg) for all data and visible window.
- Recording with CSV export (up to 500K samples).
- Remote control buttons with live state highlighting.
- Big meter mode, responsive layout, light/dark themes, UI zoom, persistent settings.
- Auto-connect and auto-reconnect.
