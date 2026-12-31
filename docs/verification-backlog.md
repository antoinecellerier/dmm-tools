# Verification backlog

Open checks that span families — detection, the capture tool, the transports and
streaming, the GUI, the Android build, input across platforms — and the known
defects. Each family's own checks are in its `verification.md`; what hardware has
confirmed is tagged in its spec.

| Family | Open checks | Issues |
|---|---|---|
| UT61E+ frames, flags and CP2110 | [ut61eplus](research/ut61eplus/verification.md) | — (our meter) |
| UT61+ family: UT61B+/D+, UT161, UT60BT, UT202BT, commands | [ut61-family](research/ut61-family/verification.md) | [#6](https://github.com/antoinecellerier/dmm-tools/issues/6), [#7](https://github.com/antoinecellerier/dmm-tools/issues/7), [#19](https://github.com/antoinecellerier/dmm-tools/issues/19), [#20](https://github.com/antoinecellerier/dmm-tools/issues/20), [#26](https://github.com/antoinecellerier/dmm-tools/issues/26), [#27](https://github.com/antoinecellerier/dmm-tools/issues/27) |
| UT181A | [ut181](research/ut181/verification.md) | [#5](https://github.com/antoinecellerier/dmm-tools/issues/5) |
| UT171 | [ut171](research/ut171/verification.md) | [#4](https://github.com/antoinecellerier/dmm-tools/issues/4) |
| UT8803 | [ut8803](research/ut8803/verification.md) | [#3](https://github.com/antoinecellerier/dmm-tools/issues/3) |
| UT8802 | [uci-bench-family](research/uci-bench-family/verification.md) | [#12](https://github.com/antoinecellerier/dmm-tools/issues/12) |
| UT803, UT804 | [ut803](research/ut803/verification.md) | [#15](https://github.com/antoinecellerier/dmm-tools/issues/15), [#16](https://github.com/antoinecellerier/dmm-tools/issues/16) |
| UT71, Voltcraft VC920/VC940/VC960 | [ut71](research/ut71/verification.md) | [#22](https://github.com/antoinecellerier/dmm-tools/issues/22), [#23](https://github.com/antoinecellerier/dmm-tools/issues/23) |
| VC-880, VC650BT | [vc880](research/vc880/verification.md) | [#13](https://github.com/antoinecellerier/dmm-tools/issues/13) |
| VC-890 | [vc890](research/vc890/verification.md) | [#14](https://github.com/antoinecellerier/dmm-tools/issues/14) |
| UT-D07A, UT-D07B adapters | [ut-d07b](research/ut-d07b/verification.md) | [#25](https://github.com/antoinecellerier/dmm-tools/issues/25) |
| ZOTEK | [zotek](research/zotek/verification.md) | [#28](https://github.com/antoinecellerier/dmm-tools/issues/28)–[#31](https://github.com/antoinecellerier/dmm-tools/issues/31) |
| EEVblog 121GW | [121gw](research/121gw/verification.md) | [#32](https://github.com/antoinecellerier/dmm-tools/issues/32) |
| Brymen BM78xBT | [bm78xbt](research/bm78xbt/verification.md) | [#33](https://github.com/antoinecellerier/dmm-tools/issues/33) |
| Brymen BU-86X: BM86x, BM82x, BM52x | [bm86x](research/bm86x/verification.md) | [#34](https://github.com/antoinecellerier/dmm-tools/issues/34)–[#36](https://github.com/antoinecellerier/dmm-tools/issues/36) |
| OWON | [owon](research/owon/verification.md) | [#39](https://github.com/antoinecellerier/dmm-tools/issues/39)–[#49](https://github.com/antoinecellerier/dmm-tools/issues/49) |
| opendm40 on Alientek DM40 | [opendm40](research/opendm40/verification.md) | — |
| UT632 (not implemented) | [ut632](research/ut632/verification.md) | — |
| UT8805, UT8806 (not implemented) | [ut8805](research/ut8805/verification.md) | — |

## Device auto-detection

Detection identifies the meter from the bytes it sends
([detection-design.md](detection-design.md)). A capture report's `detection`
section is a run through the detector on the reporter's meter: with
`power_cycled: true` it confirms that meter's row in
[What each family is probed with](detection-design.md#what-each-family-is-probed-with),
which gives what each family is sent and which rows are unconfirmed. Its
`read_back` shows whether the other families' probes left the meter working,
which the items below ask about, though not whether it beeped.

### Probes on the wrong meter

A probe item's answer decides the probe order (a `Fingerprint`'s
`send_after`) or whether a peer with no name heard gets the other families'
probes (`fingerprints_on`, `detect.rs`).

- What the UT61+ Get Name (`0x5F`; the VC-890's Set Time VALUE, sent with
  data) does to a VC-880, VC-890, UT171 or UT181A, and what a UT181A answers
  to `0x5E` (ut181 spec §11.1). Needs each meter under `auto`. (#4, #5, #13, #14)
- What the UT181A's SET_MONITOR (`05 01`) does to a UT171, whose own MAX/MIN
  command it is (ut171 spec §4.7) and which gets it before its connect frame —
  decides sending `05 00` after a UT171 is found. Needs one watched under `auto`. (#4)
- The UT61+, UT181A and UT171 probes on a ZOTEK meter opened by address with
  no name heard (renamed, or `auto --adapter`): FFF4 takes writes, and none is
  a frame its command format (ZOTEK spec §8) accepts. Needs one watched. (#28–#31)
- The same probes on a 121GW opened by address with no name heard: firmware
  1.02 drops frames not led by `F4` or `F8` (121GW spec §15.4); current
  firmware is unwatched. Needs `auto --adapter` on a current 121GW. (#32)
- The same probes on a BM78xBT opened by address with no name heard (renamed,
  or `auto --adapter`): 6- and 8-byte writes to CDD4, where r4 knows only
  32-byte commands (bm78xbt spec §5). Needs one watched. (#33)
- The same probes on an OWON meter opened by address, no name heard and no
  model code read: 6- and 8-byte writes to FFF3, which takes 2-byte key
  presses (OWON spec §7.1). Needs one watched. (#39–#49)
- The family's `init` run again after detection: a UT181A gets SET_MONITOR
  twice, a UT171 its connect frame twice — decides whether `Dmm::from_detected`
  skips the `init` its trigger already sent. Needs either under `auto`. (#4, #5)

### Replies and names

- Whether a UT181A ever sends a reading under 24 bytes (19 by its layout; 31 is
  the shortest captured), which a UT171's 11 to 23 would overlap — decides
  whether detection must split the two by parse. Needs a UT181A. (#5)
- Whether a UT181A's reply ends after `WINDOW` (`detect.rs`), likelier behind a
  UT-D07B (#25), so it reads as a UT171 and gets `0x0A` (start recording) —
  decides the probe order or a longer Bluetooth window. Needs the reply timed. (#5)
- A Brymen meter answering after the three BU-86X windows (a BM86x at 500000
  counts, any of them in capacitance): in the
  [BM86x checks](research/bm86x/verification.md#timing-and-replies).

## Capture tool

A family's first report is `dmm-cli --device <id> capture --unverified`
([capture design](capture-design.md#per-step-verification-status)); what
each step settles is in the family's file.

- The VC-880, VC650BT and VC-890 lists (`vc8x0/mod.rs`) run their AC V, AC+DC V,
  DC mV and current steps before the gate closes, so none is swept — decides their
  order and `SPLIT_GATE` (`capture/step.rs`). Needs each dial order and a run.
  (#13, #14)
- Whether a sweep after an operator step that sets `rel` or `peak` clears the
  flag, so the next `rel_off` / `peak_off` step asks for what is done — decides
  a fix in `capture/drive.rs`. Needs a UT181A and `capture --steps rel,rel_off`. (#5)
- Sub-values end to end — the reading panel, log, graph and both CSV exports
  read `aux_values`, which a capture checks only in the parser. Needs UT181A
  `read --format csv` in V AC and dual thermocouple and a MIN/MAX screenshot. (#5)

## Transport and streaming

### Bluetooth

- A cached built-in meter, asleep, tried ahead of a known UT-D07B — decides
  [known adapters first](future-improvements.md#known-adapters-first-in-the-bluetooth-fallback).
  Needs a 121GW, BM78xBT or ZOTEK meter asleep beside a known UT-D07B. (#25)
- A chance claim on a UT-D07B link by the 121GW, BM78xBT or OWON rule, which in
  tests decline AB CD frames, ZOTEK packets, each other's and the adapter heartbeat
  ([overlaps](detection-design.md#evidence-strength)) — decides a stricter rule. Needs UT-D07B reports read. (#25)

### USB bridges

- The CP2110, CH9325 and BU-86X on macOS: only the CH9329 has run there (a
  UT181A on its UT-D09, [PR #8](https://github.com/antoinecellerier/dmm-tools/pull/8), [#2](https://github.com/antoinecellerier/dmm-tools/issues/2)).
  Plain HID or not decides `docs/setup.md`. Needs any meter on one of them.
- The macOS x86_64 build on an Intel Mac: only Apple Silicon has run it.
  Decides `docs/setup.md`'s Intel note. Needs any meter, over a cable or
  Bluetooth. (#2)
- Whether CP2110 cables differ in serial: ours keeps one across ports, the
  datasheet's default is unique and a vendor can reprogram it — decides whether a
  reopen pins one (`dmm_shared::reopen`). Needs `dmm-cli list` on another CP2110
  cable.
- More CH9329 serials (two reporters' differed in 4 of 12 characters, #5, #17),
  other CH9325s' (#16's lists none, so it falls back to the count) and a
  BU-86X's — the same decision. Needs `dmm-cli list`, per cable.
- Whether a cable lists one path per HID collection on Windows, and so looks like
  two to the several-cables check (`SeveralCables`, `dmm_shared::reopen`) —
  decides whether that count merges a cable's paths. Needs `dmm-cli list` with one
  cable, on Windows.
- The byte order of CP2110 report 0x42's FIFO counts: SLABHIDtoUART.dll reads
  them big-endian, `Cp2110::uart_status` little-endian (UT171 spec §8); idle
  reads give 0. Decides `uart_status`. Needs a read with bytes queued.
- A real unsupported USBTMC instrument named when no meter is found, on Linux,
  Windows and macOS: whether its interfaces and names are listed with no driver
  set up — decides `list_unsupported` (`transport/usbtmc.rs`). Needs any one.

### Reading and streaming

- Ctrl-C mid-sleep in a paced `read`, untimed — decides whether the
  cancellable sleep needs a shorter slice. Needs any polled meter at
  `read --interval-ms` 2000 or more.
- Ctrl+C in `read`'s or `debug`'s detection, meter silent, on Windows and macOS:
  whether the signal cuts the read short, as on Linux, or the whole detection runs
  out — decides whether a second press exits (`unless_stopped`,
  `crates/dmm-cli/src/open.rs`). Needs any cable, meter off.
- A UT181A regression read under the continuous stream, and `set hold` /
  `set rel` after a GUI Pause — confirms the resync, whose other checks ran on
  our UT61E+ behind a UT-D07B. Needs the UT181A. (#5)
- A HID streaming meter against its LCD on Linux, whose hidraw keeps the
  oldest queued reports: decides whether `RESYNC_AFTER` (`lib.rs`) covers it.
  Needs a UT8803 or UT8802 at `--interval-ms 2000`. (#3, #12)
- Wall times across a suspend, each the system time its reading was taken at —
  confirms `Clock::wall_time_for`. Suspend mid-session with the mock and with
  our UT61E+, then compare the exported rows with the wall clock.
- Whether a UT61+ reply ever comes after `READ_TIMEOUT` (`framing.rs`), where it is
  dropped — decides that timeout. A UT161E's gaps on [capacitance](research/ut61-family/reverse-engineered-protocol.md#54-capacitance)
  leave it open. Needs a UT61+ on its cable, a capacitor in the mF range
  and one poll left waiting. (#7)

## Vendor sources

- UNI-T's PC software (`1.10.zip`, `Setup.zip`, [candidates](research/new-device-candidates.md#uni-t-chinese-sites)):
  which bench meters it drives. One unpacking serves the UT8802, UT632 and
  UT8805/UT8806 items in their files. Needs the downloads unpacked; no meter.

## GUI accessibility

The keyboard half is in the [GUI reference](gui-reference.md#keyboard).
Narrator has walked the reading (its pace, focus mode and sub-values); no
screen reader has walked the rest. Each item decides the names, roles and
live-region text set through `crates/dmm-gui/src/a11y.rs`, and needs only
`dmm-gui --device mock`, no meter.

- Orca (AT-SPI): each interactive widget announces a sensible name on Tab,
  and HOLD, REL, RANGE, AUTO, MIN/MAX, PEAK and LIVE say "pressed" / "not
  pressed" when toggled.
- Orca: the plot's summary is read when focused, the reading is spoken at
  most once per **Screen reader updates** interval, and Orca+Ctrl+Shift+L lists
  Toolbar, Main and Status.
- Orca with sub-values (a UT181A or the mock): "Plot \<name\>" radios and "Show
  \<name\> trace" toggles with their state; the live region speaks sub-values and
  "at N seconds" without flooding; "Also showing …" names the drawn traces.
- Orca with a software scale: the live region ends with ", software scaled"
  and drops it when scaling is off, **Scale** announces on/off, and its fields
  read "Scale factor", "Offset" and "Unit label" from their hints.
- The same checks under Narrator, NVDA or JAWS (UI Automation) and VoiceOver
  (NSAccessibility), AccessKit's other two backends.

## GUI key bindings

None needs a meter; all belong to
[#7](https://github.com/antoinecellerier/dmm-tools/issues/7).

### Linux on Wayland

- GNOME, a click on a key from **Add a global key…**: the portal version in
  the log, whether its settings open (`ConfigureShortcuts`), and whether a key
  removed there or in `dmm-gui` leaves its list. Decides `Change` (`portal.rs`).
- GNOME: whether the dialog shows again for a set it has answered, and
  whether a held key repeats its press. Decides `portal.rs`.
- KDE Plasma, where a global key works (#76), and Hyprland, untested: a key
  can be chosen for **Add a global key…**, how the chip words it, then the two
  GNOME runs above. Decides `portal.rs` and `trigger.rs`.
- KDE Plasma, an AZERTY keyboard and a second layout: labels read as the
  keyboard prints them and follow a switch, as on GNOME. Decides
  `app/shortcuts/key_layout/wayland.rs`.
- GNOME or KDE Plasma: a layout switch made in another app shows once the
  window has the focus again. Decides `app/shortcuts/key_layout/wayland.rs`.
- GNOME on AZERTY: a global key the desktop holds reads as the desktop names
  it, never as the layout's key. Decides `Keymap::show_held_by_desktop`.

### Linux on X11

- Global keys beside a window manager with grabs of its own, and under
  XWayland. Decides `app/shortcuts/global_keys/x11.rs`.
- A real AZERTY keyboard: the help reads `^ / $` and `Ctrl+à` and those keys
  act; `&`, `Shift+&` (`1`), `Ctrl+Alt+:` added by a press read so. Decides
  `key_layout/x11.rs`.
- AZERTY: `Ctrl+Alt+)` added as a global key is held on the `)` key, not on
  `6`, and still after a switch to a US layout and back. Decides
  `Mapping::at_place` in `global_keys/x11.rs`.

### Linux, either session

- The Super modifier is untested on a real desktop: capture `Super+Shift+I`,
  press it in the window and as a global key, restart. Decides
  `mark_presses_with_super` in `app/shortcuts.rs`.

### macOS

- `Cmd+Left` / `Cmd+Right` go to the previous / next event on the graph, and
  move the caret to the line's ends in a note field. Decides the keys of
  `graph_event_previous` and `graph_event_next` in `app/shortcuts/table.rs`.
- Global keys are untested on a real machine: add one, press it from another
  app and with the window minimized, hold it, restart. Decides
  `app/shortcuts/global_keys/hotkey.rs`.
- The layout backend has never run: on AZERTY the help reads `^ / $` and
  `Ctrl+à` and those keys act; keys added by a press read as the keycap; a
  switch of input source shows. Decides `key_layout/macos.rs`.
- A dead key (`^` then `e`) in a text field with the editor open still types
  `ê`. Decides the dead-key state in `macos.rs`.
- An input method (Pinyin, Kotoeri) and a Russian layout: keys read under
  Latin names. Decides `macos.rs`.
- An ISO keyboard: the key left of `1` and the one beside the left Shift read
  right. Decides `macos.rs`' place table.
- AZERTY or QWERTZ: a letter and a punctuation key added as global keys hold
  the key pressed, saved with its `@` place. Decides whether winit's physical
  key is the hot key's place (`hotkey_of`, `hotkey.rs`).

### Windows

- After a layout switch (French to US and back) with the window open: the
  same physical keys answer, a global key too. Decides
  `GlobalKeys::layout_changed`.
- QWERTZ: which key, if any, fires the default `]` (AltGr+9 types it).
  Decides whether `Labels::answering` (`places.rs`) reads the third level.
- A Russian layout: a key added by pressing it reads under its Latin name.
  Decides `Labels::read` in `app/shortcuts/places.rs`.
- A dead key pressed after opening the editor (`^` then `e`) still types `ê`
  in a text field. Decides `KEEP_STATE` in `ask_layout` (`hotkey.rs`).
- F12 alone, which Windows reserves for a debugger: refused, held, or held
  and silent. Decides whether `hotkey.rs` refuses it itself.

## Translations

Checked on Linux and Windows; macOS takes its fonts, console and screen
reader from the system.

- macOS: in `dmm-gui --device mock`, Settings, **Language**, pick 简体中文,
  then Français and Português. Chinese must draw without boxes or the
  missing-font notice; decides `crates/dmm-gui/src/app/system_fonts.rs`.
- macOS: VoiceOver with a voice in the language reads the French and the
  Chinese window right; decides the window's AccessKit language (`app/language.rs`).
- macOS: `dmm-cli --lang zh-CN --help` in Terminal draws the Chinese;
  decides whether the CLI needs a console fix there.
- macOS: with no `language` setting, an English macOS starts both apps in
  English; decides the system-language walk in `crates/dmm-shared/src/l10n/lang.rs`.

## Android build

Each item needs the Android build on a phone ("Building for Android" in
[development.md](development.md#building-for-android-experimental)).

- The CH9329, CH9325 and BU-86X, where only the CP2110 has run: one with no
  interrupt OUT endpoint writes its reports on the control endpoint, unrun
  there. Decides `crates/dmm-lib/src/transport/hid_android.rs`. Needs one and its meter.
- A meter that streams on a cable, back from a pause: whether old readings
  arrive after the resync, the queue in `hid_android.rs` having held the cable
  back — decides `framing::discard_queued` there. Needs such a meter on its cable.
- A lost Bluetooth peer opened by its address (`by_address`, `ble/search.rs`,
  Windows only today): whether it spares the reconnect loop the scan Android
  drops one time in six. Needs a UT-D07B or Bluetooth meter switched off and on.
- The first link after a UT-D07B was powered back on carried no data, once,
  unexplained: whether it recurs, and on a desktop too, decides a fix in
  `crates/dmm-lib/src/transport/ble/`. Needs the adapter switched off and on.
- The USBTMC abort of a pending IN (`abort_in` in `usbtmc.rs`) on a phone:
  whether its endpoint requests pass Android's descriptor. Needs a wedged
  read, which nothing on a meter running opendm40 0.4.1 can cause.
- A cable and a USBTMC meter attached together: whether trying the cable
  first, and the meter only if no cable opens, is what the user expects.
  Decides the order in `open_links` (`transport/open.rs`). Needs both.
- A longer stay in the background with the screen off, after the 3 min 29 s
  that left the process unfrozen and its readings queue growing: whether
  Android freezes or ends it — decides
  [readings in the background](future-improvements.md#readings-while-the-android-app-is-in-the-background). Needs any meter.
- A phone on Android 11 or older: the location permission asked for and a
  Bluetooth meter found — decides `PermissionActivity`'s pre-12 branch and the
  manifest's pre-12 permissions. Needs a UT-D07B or Bluetooth meter.

## Input across platforms

- A Windows laptop's precision touchpad on the graph: a pinch zooms it (sent
  as Ctrl+wheel) and a two-finger swipe sideways pans it — decides
  [touchpad gestures](future-improvements.md#touchpad-gestures-on-linux-and-windows) (`graph/view.rs`). Needs `dmm-gui --device mock`, no meter.

## Known defects

Bugs a reader can reproduce: symptom, cause, and the fix where known.

### Readings and flags

- **VOID is described as an invalid reading.** So say `StatusFlags::void`
  (`flags.rs`), `JsonFlags` (`export/mod.rs`) and the GUI reference's flag list,
  but the VC-890 manual and Conrad's document make it empty memory (vc890 spec,
  byte 59). Fix: call it the meter's VOID symbol; the [VC-890 check](research/vc890/verification.md#void-with-a-live-reading) decides the rest.
- **The `dc` flag has no definition.** `StatusFlags::dc` (`flags.rs`) has no doc,
  and on AC+DC the UT804 sets it from coupling 3, ZOTEK from its DC annunciator and
  the UT61E+ within its AC+DC modes, while the BM86x and BM78xBT clear it. Fix:
  define it and align the families.
- **HOLD on the AC component of AC+DC V blanks the reading.** A UT61E+ then sends
  only AC frames (ut61eplus spec §2.7), with no main reading: blank digits, and an
  empty minimap, cursors and statistics in Main; **Plot:** AC draws it. Fix,
  untried: show the held component as the reading.
- **A software offset shifts the AC component of AC+DC V.** It applies to
  the AC sub-value like any same-unit sub-value, which means nothing for an
  RMS value. Fix, untried: exempt AC sub-values from offsets.
- **A meter silent under HOLD reads as lost.** A CM2100B (OWON spec §5), a UT804
  and a UT71D send nothing while HOLD shows, so `dmm-cli read` prints its
  no-response help and records gaps, and the GUI marks lost data. Fix, untried:
  after a HOLD reading, take silence from such a meter as the hold.
- **An imported MAX minus MIN takes a scale's offset.** CSV and JSON files name a
  T1 minus T2 by its mode, but nothing marks a Brymen's MAX minus MIN
  (`export/read.rs`). Fix: carry `Measurement::difference` in both formats.

### Connection

- **A UT61+ whose name comes late stays a UT61E+.** When a reading arrives but
  no name does in detection's window, `detect.rs` opens the UT61E+ entry, and
  `report_unknown_frame` (`protocol/ut61eplus/mod.rs`) drops the late name: wrong
  range labels, dial and specs, right values. Fix, untried: ask the name again.
- **A switched-off paired Bluetooth peer is listed as heard.** A paired UT-D07B
  shows as heard in `dmm-cli list`, stops the doc-screenshot guard, and is tried
  first by an open with no address, which fails with a Bluetooth error, not "No
  meter found". Cause: `standing()` (`ble/search.rs`) takes BlueZ's kept RSSI
  (UT-D07B spec §4) as heard. Fix, untried: count only RSSI changes in our scan.
- **A meter power cycle surfaces a checksum error.** `read_frame` (`framing.rs`)
  keeps a partial frame across a timeout, as our UT61E+ on CP2110 showed
  (`checksum mismatch: expected 0x3534, got 0x055a`); `Dmm`'s drop of a polled
  meter's late input should close that case ([its
  check](research/ut61eplus/verification.md#power-cycle)). Fix if it does not,
  untried: clear `rx_buf` on the timeout, which outlasts any frame.
- **`auto` misses a BU-86X beside another cable, and Bluetooth behind a
  silent one.** It tries the BU-86X after every other cable and stops at the
  first bridge found ([detection design](detection-design.md#bridges-and-adapters)).
  Workaround: name the meter, or pass `--adapter`. (#34–#36)

### Capture runs

- **A run ends manually ranged.** The next run then skips the rung it opens on (a
  UT61E+ `ohm_ranges` lost `22MΩ`): the MIN/MAX walk after the range walk locks the
  range, and Exit MIN/MAX (`0x42`, ut61-family spec §6.1) leaves it locked. Fix:
  re-assert Auto after the flag sweeps (`crates/dmm-cli/src/capture/drive.rs`).
- **HOLD, REL and MIN/MAX sweeps can freeze a settling reading.**
  `ohm_ranges/hold:on` held 12.59 kΩ of an 82 kΩ resistor on our UT61E+: `--settle`
  waits after the press (`CaptureRun::drive_choice`), and these act on the live
  reading. Fix, untried: settle first; a rerun of `ohm_ranges/hold:on` confirms.
- **The VC-890 `battery` step asks for a description no prompt takes.** Its
  instruction (`vc8x0/vc890.rs`) says to describe the battery symbol when
  prompted, but text is asked for only after a "no" (`capture/step.rs`,
  `capture/session.rs`), so a run that confirms the reading files none. Fix:
  reword the instruction, or give the step a prompt of its own. (#14)

### GUI and mock

- **A window by an edge can still change to and fro.** In about 1 of 250 random
  windows a part changes form again and again as the window is resized by a point.
  `SEED=243 WINDOWS=1 cargo test -p dmm-gui any_window` shows one, SEED 181 the other
  cause: `leave` (`dmm-layout/src/choose.rs`) drops at once a form that runs off its
  place, and `arrange` (`text.rs`) keeps width to spare but no height.
- **The top bar's Clear button is clipped on a narrow phone.** With the long
  `Alientek DM40 (opendm40)` device label in portrait, the left group runs past
  the right edge and Clear is off-screen. The left group does not wrap like the
  right group. Fix, untried: let the left group wrap or keep Clear reachable.
  Any Android phone in portrait with a long device label.
- **A flat trace labels its y-axis with six decimals.** A constant 118.3 V reads
  "118.300000 V", a zero current "-0.000000 A": the y-axis formatter
  (`graph/plot_axes.rs`) takes its decimals from the grid step, presumably collapsed
  around a constant. Replay one frame of `crates/dmm-lib/tests/golden/ut61eplus/lpfv.yaml`.
- **A settings file this build can't parse is replaced by defaults.** One bad value
  fails the whole file (`Settings::read`, `dmm-gui/src/settings.rs`), likely a theme
  or colour preset only a newer build knows, after a downgrade. Fix, untried: parse
  field by field from a `serde_json::Value`, defaulting only those that fail.
- **A narrow window shows ∫ twice in the statistics.** At a quarter of a 1600 px
  screen (any live mock) the Visible row's ∫ wraps onto its own line, above the
  session's ∫. Fix, untried: keep that ∫ with its row, or draw the session's first.
- **A small window with both panels hidden loses statistics under the connection
  help.** At 420 x 240, a cable's meter switched off, the σ row falls below the
  edge: the help is drawn full size, while the fit (`show_meter_only`) and
  `min_window_size` shrink it with the reading. Fix, untried: measure the help apart
  from the scaled content.
- **The big meter's notice line can be pushed out of the smallest window.** A
  notice title wider than the panel, or at the smallest font, stops shrinking and
  wraps there (`show_under_reading`), while the fit and `min_window_size` count one
  shrinking line. Read from the code, not seen. Fix, untried: the one above's. A
  meter that stops answering in the big-meter view, at the smallest window.
- **Some one-point resizes leave the layout a frame behind.** Resized by a point,
  the window can be laid out for the previous size until the next repaint. Cause
  not traced; a lead: egui gives a panel's content the last frame's rect. Any
  live mock, resized point by point.
- **AC+DC V keeps the graph about twice as long as History.** The graph bounds
  the main trace and each sub-value separately (`graph/ingest.rs`), bending the one
  shared `max_samples` bound. Fix, untried: count both components against one
  bound. A UT61E+ in AC+DC V past `max_samples`.
- **A graph axis takes the last reading's prefix, whatever its range.** A
  current back in µA after readings in mA labels its axis up to "300000 µA": an
  axis follows the meter's steps (`graph/ingest.rs`), not what is in view. Fix,
  untried: take the prefix from the range drawn. `--mock-mode autorange`, Current.
- **A noisy sub-value at wide zoom is told apart by colour alone.** Its dashes
  merge into a solid band. Dashes laid along time were tried and drop a one-sample
  spike or a Min/Max step that falls in a gap. Fix, untried: a lighter fill or an
  outline for a dense band; **Graph lines: Solid** sidesteps it.
- **Translated top bars and statistics wrap at 700 px.** With a live meter the
  Portuguese, Spanish and Japanese top bars wrap where English, French and Chinese
  fit (Portuguese and Japanese fit from 740 px), and the Portuguese statistics row
  pushes ∫ onto a line of its own. Any live mock at 700 px in those languages.
- **Sliding off Android's Back button sideways still goes back.** With
  three-button navigation other apps take it as a change of mind; sliding up does
  cancel (Android 12, Galaxy S8+). Cause: winit 0.30 drops the mark Android puts on
  a cancelled release. Fix: winit's to make, by passing `FLAG_CANCELED` on.
- **The Chinese shortcut list leaves wide gaps around keys.** The key column is
  monospace, so the half-width parentheses around a key leave gaps beside the
  Chinese text. The shortcut help in 简体中文.
