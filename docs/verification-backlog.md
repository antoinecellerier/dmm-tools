# Verification backlog

Open checks that span families — detection, the capture tool, the transports
and streaming, the GUI — and the known defects. Each family's own checks are
in its `verification.md`; what hardware has confirmed is tagged in its spec.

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
| UT632 (not implemented) | [ut632](research/ut632/verification.md) | — |
| UT8805, UT8806 (not implemented) | [ut8805](research/ut8805/verification.md) | — |

## Device auto-detection

Detection identifies the meter from the bytes it sends
(`crates/dmm-lib/src/detect.rs`; the algorithm and its failure modes are in
[detection-design.md](detection-design.md)). A capture report's `detection`
section holds a run through the detector on the reporter's meter: the probes,
the replies, what was picked and a reading taken through the pick. A section
with `power_cycled: true` settles a row below; its `read_back` shows whether
the other families' probes left the meter working, which the items under it
ask about, though not whether it beeped. What each family is probed
with, and how well that probe is backed:

| Family | Detection sends | Expects back | Hardware status |
|---|---|---|---|
| UT61E+ | `AB CD 03 5F 01 DA` (Get Name) | ack `AB CD 04 FF 00 02 7B`, then an ASCII name frame | Verified through the detector on our UT61E+ (CP2110, and Bluetooth through a UT-D07B) |
| UT61B+ | same | same, the name being `UT61B+` | Verified over CH9329 ([#19](https://github.com/antoinecellerier/dmm-tools/issues/19)) |
| UT161E | same | same, the name being `UT161E` | Verified over CP2110 and CH9329 ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) |
| UT161D | same | same, the name being `UT161D` | Verified over CH9329 ([#7](https://github.com/antoinecellerier/dmm-tools/issues/7)) |
| UT61D+, UT161B | same | same, the name being the model | Unverified; no report has named one of these meters |
| UT60BT, UT202BT | same, over their built-in Bluetooth | same, the name being `UT60BT` or `UT202BT` | Unverified; a community UT60BT's `UT60BT` reply is on record (ut61-family approach doc), nothing for the UT202BT |
| UT181A | `AB CD 04 00 05 01 0A 00` (SET_MONITOR) | 2-byte-LE frames, type `0x02`, payload ≥ 31 bytes | Reply verified on hardware ([PR #8](https://github.com/antoinecellerier/dmm-tools/pull/8), [#5](https://github.com/antoinecellerier/dmm-tools/issues/5)), never through the detector |
| UT171 | `AB CD 04 00 0A 01 0F 00` (connect) | 2-byte-LE frames, type `0x02`, 11- to 23-byte payload | Deduced from the vendor traces, unverified |
| UT8802 | nothing — the meter streams | two `0xAC` frames exactly 8 bytes apart | Deduced from the vendor traces, unverified |
| UT8803 | nothing — the meter streams | `AB CD` frame, byte 3 `0x02`, 21-byte checksum | Deduced from the vendor traces, unverified |
| UT803, UT804 | nothing beyond the CH9325 init's `0x5A` | any 11-byte CR LF packet, taken as a UT804; a UT803 (19200 baud) is not detected | Verified by @clazie on a UT804 over the UT-D04 (CH9325, [#16](https://github.com/antoinecellerier/dmm-tools/issues/16)); the UT803 is undetectable by design |
| UT71A–E, VC920/VC940/VC960 | nothing beyond the CH9325 init's `0x5A` | any 11-byte CR LF packet, claimed as a UT804: the packet names no model, so the user names the meter | Verified by @wanthalf on a UT71D over CH9325, claimed as a UT804, its packets the UT804's byte for byte ([#22](https://github.com/antoinecellerier/dmm-tools/issues/22), ut71 spec §4.1); no VC9x0 seen ([#23](https://github.com/antoinecellerier/dmm-tools/issues/23)) |
| VC-880, VC650BT | nothing — the meter streams once PC is pressed; a VC650BT is reported as a VC-880, the protocol being byte-identical | `AB CD` BE16 frame, payload `[0] == 0x01`, 34 bytes | Deduced from the vendor traces, unverified |
| VC-890 | 3× `AB CD 04 FF 00 02 7B`, then `AB CD 03 5E 01 D9` | `AB CD` BE16 frame, payload `[0] == 0x01`, 61 bytes | Deduced from the vendor traces, unverified |
| ZOTEK ZT-300AB / AN9002, ZT-5566SE / AN999S, ZT-5BQ / ST207, ZT-5B / V05B | nothing — the meter streams over its built-in Bluetooth | one whole packet: on-air `1B 84`, a type byte with a layout, that type's length, every digit a listed glyph; the type byte picks the entry | Verified by @whymzml on a ZOYI ZT-5B over Bluetooth ([#31](https://github.com/antoinecellerier/dmm-tools/issues/31)); the other layouts deduced from ZOTEK's apps, community captures showing their packets (ZOTEK spec §11) |
| EEVblog 121GW | nothing — the meter streams over its built-in Bluetooth | one packet: 18 bytes whose XOR is `F2`, with or without the `F2` before them, a mode and range in the tables, no reserved bit set | Deduced from EEVblog's documents and apps, unverified; both community-captured packets pass (121GW spec §15.5) |
| Brymen BM788BT, BM787BT | nothing — the meter streams over its built-in Bluetooth once the transport has logged in | one 32-byte reading packet: `FF 02 20 05`, a CRC-16/MODBUS over bytes 2-27, `FF 03`, device type `01` | Deduced from Brymen's protocol document and app, unverified; no packet a meter sent is on record (bm78xbt spec §12) |
| Brymen BM869s, BM867s | `00 86 66`, the reading request, on the BU-86X alone | a reply whose model bytes 20-23 are four `86` | Deduced from Brymen's sheet and programs, unverified; community captures show the four `86` (bm86x spec §13.3) |
| Brymen BM829s, BM827s, BM822s, BM821s | `00 82 66`, after `00 86 66`, on the BU-86X alone | a reply whose model bytes 20-23 are four `82`, whichever request drew it | A BM827s answers `00 82 66` with four `82` ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)); detection itself unrun (bm86x spec §3.1, §4.2) |
| Brymen BM525s, BM521s | `00 52 66`, after `00 86 66` and `00 82 66`, on the BU-86X alone | a reply whose model bytes 20-23 are four `52`, whichever request drew it: Brymen's programs expect one to answer `82 66` | A BM525s answers `00 52 66` with four `52` ([#36](https://github.com/antoinecellerier/dmm-tools/issues/36)); detection itself unrun (bm86x spec §3.1, §4.2) |
| OWON OW18B/OW16B, OW18E, B33, B35T+, B41T+, CM2100B | nothing — the meter streams over its built-in Bluetooth; the model code is read from FFF2 at connect | with a model code, one 6-byte frame whose function-word bits 10-15 are `111100`; without, two such frames 6 bytes apart with status bits 6 and 8-15 clear (bit 7 is the B41T+'s RMR), and the marker every 6 bytes after them to the buffer's end, in whole steps | Verified by @Nuqvxz on a CM2100B over Bluetooth, found after a restart with its model code read ([#44](https://github.com/antoinecellerier/dmm-tools/issues/44)); the other models deduced from OWON's app and PC software, community captures showing frames from five of them and a B41T+'s code (OWON spec §14.5) |
| OWON CMS101, CMS061, OW65B, OW67B, OW69B; Voltcraft VC871, VC891, VC915, VC925 PV | nothing — the meter streams over its built-in Bluetooth; the model code is read from FFF2 at connect | with the model code, any 15 bytes; without it, nothing: no entry can be told from the frames | Verified by @jkay-png on a UNI-T UT217A (the CMS061) over Bluetooth ([#45](https://github.com/antoinecellerier/dmm-tools/issues/45)); the other models deduced from OWON's and Voltcraft's apps, community VC871 captures fitting the 15-byte frame and failing the 6-byte rule (OWON spec §14.5) |

### Probes on the wrong meter

- What step 1's bare `0x5F` (the UT61E+'s Get Name; the VC-890's Set Time
  VALUE, sent with data) does to a VC-880, VC-890, UT171 or UT181A, and what
  a UT181A answers to `0x5E` (ut181 spec §11.1). Needs each meter under `auto`.
- What SET_MONITOR (`0x05`) does to a UT171, which receives it before its own
  connect frame. Needs a UT171 watched under `auto`. (#4)
- The UT61+, UT181A and UT171 probes on a ZOTEK meter: they go out before its
  listen-only rule hears a packet, FFF4 takes writes, and none is a frame its
  command format (ZOTEK spec §8) accepts. Needs one watched. (#28–#31)
- The same probes on a 121GW opened by address with no name heard: firmware
  1.02 drops frames not led by `F4` or `F8` (121GW spec §15.4); current
  firmware is unwatched. Needs `auto --adapter` on a current 121GW. (#32)
- The same probes on a BM78xBT opened by address with no name heard (renamed,
  or `auto --adapter`): 6- and 8-byte writes to CDD4, where r4 knows only
  32-byte commands (bm78xbt spec §5). Needs one watched. (#33)
- The same probes on an OWON meter opened by address with no name heard
  and no model code read (renamed, or `auto --adapter`): 6- and 8-byte
  writes to FFF3, which takes 2-byte key presses (OWON spec §7.1). Needs one
  watched.
- The family's `init` run again on the open after detection: a UT181A gets
  SET_MONITOR twice, a UT171 its connect frame twice — both already sent, but
  no meter has been watched. Needs either under `auto`. (#4, #5)

### Replies and names

- The UT181A/UT171 payload overlap (19 bytes without aux or bargraph, against
  11 to 23): a short frame goes to whichever probe went out last. Splitting them
  by parse needs UT171 hardware. (#4)
- A UT181A reply after its ~600 ms window, read as a UT171 once `0x0A` (UT181A
  start recording) is out, and whether a UT181A ever starts recording under `auto`
  (reasoned, not observed; likelier behind a UT-D07B, see
  [Connection](#connection)) — decides the probe order. Needs a reply timed. (#5)
- The UT61D+ and UT161B reported names: an unrecognised one falls back to
  the UT61E+ tables and is logged; a reporter's `RUST_LOG=dmm_lib=debug`
  output shows whether `device_for_reported_name` needs more than the model. (#7)
- Whether a VC-890 answers `0x5E` on the first attempt: the vendor software
  retries up to 10 times, flushing between — decides whether one poll is
  enough. Needs a VC-890 under `auto`. (#14)
- A Brymen meter answering after the three BU-86X windows (a BM86x at 500000
  counts, any of them in capacitance): in the
  [BM86x checks](research/bm86x/verification.md#timing-and-replies).

## Capture tool

A family's first report is `dmm-cli --device <id> capture --unverified`
([capture design](capture-design.md#e-per-step-verification-status)); what
each step settles is in the family's file.

- The VC-880, VC650BT and VC-890 lists run `acv`, `acdcv`, `dcmv`, `dcua`,
  `acua`, `dcma`, `acma`, `dca`, `aca` before their gate closes, so none is
  swept. Needs each dial order and a run; a fix deletes its `SPLIT_GATE` entry.
- A sweep re-clearing an operator-set `rel` or `peak` flag: in the
  [UT181A checks](research/ut181/verification.md#capture).
- Sub-values end to end — the reading panel, log, graph and both CSV exports
  read `aux_values`, which a capture checks only in the parser. Needs UT181A
  `read --format csv` in V AC and dual thermocouple and a MIN/MAX screenshot. (#5)

## Transport and streaming

### Bluetooth

- A cached built-in meter against a known UT-D07B: the fallback tries the platform's
  first, so an asleep 121GW, BM78xBT or ZOTEK meter costs a ~10 s connect — decides
  [known adapters first](future-improvements.md#known-adapters-first-in-the-bluetooth-fallback). Needs a report that shows it.
- A chance 121GW, BM78xBT or OWON claim on a UT-D07B link: the three rules
  decline AB CD frames, each other's and ZOTEK packets and the adapter
  heartbeat in tests ([detection design](detection-design.md)). Watch UT-D07B
  reports. (#25)

### USB bridges

- The CP2110, CH9325 and BU-86X on macOS: only the CH9329 has run there (a
  UT181A on its UT-D09, [PR #8](https://github.com/antoinecellerier/dmm-tools/pull/8), [#2](https://github.com/antoinecellerier/dmm-tools/issues/2)).
  Plain HID or not decides `docs/setup.md`. Needs any meter on one of them.
- Cable serial numbers, which decide whether a reopen can pin to one
  (`dmm_shared::reopen`). Open: whether CP2110 cables differ (our one has a serial a
  replug on another port keeps; the datasheet's default is unique, and a vendor can
  reprogram it); whether more CH9329s differ (two reporters' did, in 4 of 12
  characters, [#5](https://github.com/antoinecellerier/dmm-tools/issues/5), [#17](https://github.com/antoinecellerier/dmm-tools/issues/17)); whether other CH9325s also have none
  ([#16](https://github.com/antoinecellerier/dmm-tools/issues/16)'s lists none, which falls back to the count); what a BU-86X has. Needs `dmm-cli list`, per cable.
- Whether a cable lists one path per HID collection on Windows, and so looks like
  two to the several-cables check. Needs `dmm-cli list` with one cable, on Windows.
- The byte order of CP2110 report 0x42's FIFO counts: SLABHIDtoUART.dll reads
  them big-endian, `Cp2110::uart_status` little-endian (UT171 spec §8); idle
  reads give 0. Decides `uart_status`. Needs a read with bytes queued.

### Reading and streaming

- Ctrl-C mid-sleep in a paced `read`, untimed — decides whether the
  cancellable sleep needs a shorter slice. Needs any polled meter at
  `read --interval-ms` 2000 or more.
- Ctrl+C during `read`'s or `debug`'s detection with the meter silent, on Windows and
  macOS: on Linux the signal cuts the read short, 0.7 s at most, but neither may
  interrupt it, which would leave up to the full detection (2.7 s). Decides whether
  a second press should exit. Needs any cable with its meter off.
- A UT181A regression read under the continuous stream, and `set hold` /
  `set rel` after a GUI Pause — confirms the resync, whose other checks ran on
  our UT61E+ behind a UT-D07B. Needs the UT181A. (#5)
- A HID streaming meter against its LCD on Linux, whose hidraw keeps the
  oldest queued reports: decides whether the 250 ms resync covers it. Needs a
  UT8803 or UT8802 at `--interval-ms 2000`. (#3, #12)
- Wall times across a suspend, each the system time its reading was taken at —
  confirms `Clock::wall_time_for`. Suspend mid-session with the mock and with
  our UT61E+, then compare the exported rows with the wall clock.
- A polled reply later than the 2 s deadline is dropped, not taken for the
  next request's: does a UT61E+ reply ever take that long, capacitance
  included? Needs our UT61E+ on its cable.

## Vendor sources

- UNI-T's PC software ("优利德上位机软件", `1.10.zip`, `Setup.zip`, ~150 MB each,
  [candidates](research/new-device-candidates.md#uni-t-chinese-sites)): whether it drives
  the UT632, UT8802 or other bench meters. Needs the downloads unpacked; no meter.

## GUI accessibility

The keyboard half is in the [GUI reference](gui-reference.md#keyboard).
Narrator has walked the reading (its pace, focus mode and sub-values); no
screen reader has walked the rest.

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

## GUI global keys

- GNOME on Wayland, a global key added with **Add a global key…**: the
  dialog lets a key be chosen for a shortcut asked for without one, and the
  chip shows it. Decides the no-key bind in `portal.rs`; no meter (#7).
- GNOME on Wayland, a click on that key: which portal version the log names,
  whether its settings open (`ConfigureShortcuts`), and whether a key
  removed there or in `dmm-gui` leaves its list. Decides `Change` (#7).
- GNOME on Wayland: whether the dialog shows again for a set it has
  answered, how it words a key (`trigger.rs`), and whether a held key
  repeats its press. Decides `portal.rs`; no meter (#7).
- GNOME on Wayland, unconfirmed: a key the desktop picked, removed and
  added again, should show the dialog, and not after a restart. The owner's
  run still rebound it unasked, on a build not known to have the token:
  compare the name in the debug log and the settings. Decides `Token` (#7).
- GNOME on Wayland: **Add a global key…**, cancel the dialog: the chip
  goes, a toast says so, the settings lose the entry and the next start
  shows no dialog. Decides `take_turned_down` in `global_keys.rs` and the
  answer code read as a cancel in `portal.rs` (#7).
- KDE Plasma and Hyprland global keys are untested: the same three runs.
  Decides `portal.rs` and the reference's "experimental"; no meter (#7).
- macOS global keys are untested on a real machine: add one, press it from
  another app and with the window minimized, hold it, restart. Decides
  `app/global_keys/hotkey.rs` and the reference's "experimental"; no meter (#7).
- A Mac, where the layout backend has never run: on AZERTY the help reads
  `^ / $` and `Ctrl+à` and those keys act; keys added by a press read as
  the keycap; a switch of input source shows. Decides `key_layout/macos.rs` (#7).
- A Mac, a dead key (`^` then `e`) in a text field with the editor open
  still types `ê`; an input method (Pinyin, Kotoeri) and a Russian layout
  give Latin names. An ISO keyboard: the key left of `1` and the one beside
  the left Shift read right. Decides `macos.rs` (#7).
- A Mac on a layout that is not US (AZERTY, QWERTZ): add a letter and a
  punctuation key as global keys; the key pressed is the key held, and the
  settings have its `@` place. Decides whether winit's physical key is the
  place the hot-key API takes (`hotkey.rs`, `hotkey_of`); no meter (#7).
- Windows on a layout that is not US, fix untested on a real machine: the key
  pressed is the key held and reads as its keyboard prints it (AZERTY `)`,
  `Ctrl+Alt+:`). Decides `vk_at` and `printed` in `hotkey.rs`; no meter (#7).
- Windows on AZERTY, keys added by pressing them, global and not: `&`,
  `Shift+&` (`1`), `Ctrl+Alt+à`, `Ctrl+Alt+:`, `)`, `^` read as written here
  and answer. Decides `ask_layout` in `hotkey.rs`, `is_press_of`; no meter (#7).
- Windows, a layout switch (French to US and back) with the window open:
  labels follow, the same physical keys answer, a global key too. Decides
  the poll in `sync_keymap` and `GlobalKeys::layout_changed`; no meter (#7).
- Windows on AZERTY, the defaults: the help reads `^ / $` for the time
  window and `Ctrl+à` for the zoom reset, and those keys act. Decides
  `Labels::answering` in `app/shortcuts/layout.rs`; no meter (#7).
- Windows on QWERTZ: which key, if any, fires the default `]` (AltGr+9
  types it). Decides whether `Labels::answering` reads the third level (#7).
- Windows on a Russian layout: a key added by pressing it reads under its
  Latin name. Decides `Labels::read` in `app/shortcuts/layout.rs`; no meter (#7).
- Windows, a dead key pressed after opening the editor (`^` then `e`) still
  types `ê` in a text field. Decides `KEEP_STATE` in `ask_layout`; no meter (#7).
- Windows with F12 alone, which it reserves for a debugger: refused, held, or
  held and silent. Decides whether `hotkey.rs` refuses it itself (#7).
- The Win/Super modifier is untested on real Windows and on a real Linux
  desktop: capture `Win+Shift+I`, press it in the window and as a global
  key, try a combination the system keeps, restart. Decides
  `mark_presses_with_super` in `app/shortcuts.rs`; no meter (#7).
- X11 global keys beside a window manager with grabs of its own, and under
  XWayland; decides `app/global_keys/x11.rs`. Needs an X11 desktop, no
  meter (#7).
- KDE Plasma on Wayland, an AZERTY keyboard and a second layout: labels
  read as the keyboard prints them and follow a switch, as on GNOME. On
  either, a switch made in another app shows once the window has the focus
  again. Decides `app/key_layout/wayland.rs`; no meter (#7).
- GNOME on Wayland on AZERTY: a global key the desktop holds reads as the
  desktop names it, never as the layout's key. Decides
  `Keymap::show_held_by_desktop`; no meter (#7).
- An X11 session on a real AZERTY keyboard: the help reads `^ / $` and
  `Ctrl+à` and those keys act; `&`, `Shift+&` (`1`), `Ctrl+Alt+:` added by
  a press read so. Decides `key_layout/x11.rs` (#7).
- An X11 session on AZERTY: `Ctrl+Alt+)` added as a global key is held on
  the `)` key, not on `6`, and still after a switch to a US layout and
  back. Decides `Mapping::at_place` in `global_keys/x11.rs`; no meter (#7).

## Translations

Checked on Linux and Windows; macOS takes its fonts, console and screen
reader from the system.

- macOS: in `dmm-gui --device mock`, Settings, **Language**, pick 简体中文,
  then Français and Português. Chinese must draw without boxes or the
  missing-font notice; this decides whether the CJK font lookup needs a fix.
- macOS: VoiceOver with a voice in the language reads the French and the
  Chinese window right.
- macOS: `dmm-cli --lang zh-CN --help` in Terminal.
- macOS: with no `language` setting, an English macOS starts both apps in
  English.

## Known defects

Bugs a reader can reproduce: symptom, cause, and the fix where known.

### Readings and flags

- **VOID is described as an invalid reading.** `StatusFlags::void`'s doc, the
  GUI reference's flag list and the JSON flags comment call it a reading the
  meter marked invalid, but the VC-890 manual and Conrad's document define
  the VOID symbol as empty memory (vc890 spec, byte 59). Fix: describe it as
  the meter's VOID symbol; the [VC-890 check](research/vc890/verification.md#void-with-a-live-reading) decides the rest.
- **The `dc` flag has no definition.** `StatusFlags::dc` carries no doc, and
  families set it differently on AC+DC: the UT804 from coupling 3, the BM86x
  and BM78xBT clear it, ZOTEK from its DC annunciator, the UT61E+ within its
  AC+DC modes. Fix: define it in `flags.rs` and align the families.
- **HOLD on the AC component of AC+DC V blanks the reading.** Held there, a
  UT61E+ sends only AC frames (ut61eplus spec §2.7), which carry no main
  reading: blank digits beside the AC row, and the Main view's minimap,
  cursors and statistics stay empty; **Plot:** AC draws it. Fix, untried:
  show the held component as the reading.
- **A software offset shifts the AC component of AC+DC V.** It applies to
  the AC sub-value like any same-unit sub-value, which means nothing for an
  RMS value. Fix, untried: exempt AC sub-values from offsets.

- **A meter silent under HOLD reads as lost.** A CM2100B (OWON spec §5),
  a UT804 and a UT71D send nothing while HOLD shows, so after
  `NO_RESPONSE_TIMEOUTS` reads `dmm-cli read` prints its no-response help
  and records gaps, and the GUI marks lost data. Fix, untried: after a HOLD
  reading, take silence from such a meter as the hold.

### Connection

- **A switched-off paired Bluetooth peer is listed as heard.** BlueZ shows a paired
  UT-D07B as heard in `dmm-cli list`, the doc-screenshot guard refuses to run, and an
  open with no address tries it first, failing with a Bluetooth error, not "No meter
  found". Cause: BlueZ keeps its last RSSI (UT-D07B spec §4), which `standing()`
  (`ble/search.rs`) takes as heard. Fix, untried: count only RSSI changes in our scan.
- **A meter power cycle surfaces a checksum error.** `read_frame` (`framing.rs`) keeps
  a partial frame across a timeout: our UT61E+ on CP2110 showed `checksum mismatch:
  expected 0x3534, got 0x055a`. Since `Dmm` drops a polled meter's input after a
  timeout, the CP2110 case should be gone (not retried on our UT61E+); UT803/UT804 and
  the UT61+ over the UT-D07B, streamed and propagating frame errors, still keep it.
  Fix, untried: clear `rx_buf` on the timeout, as no frame takes 2 s.
- **`auto` misses a BU-86X beside another cable, and Bluetooth behind a
  silent one.** It tries the BU-86X after every other cable and stops at the
  first bridge found ([detection design](detection-design.md#bridges-and-adapters)).
  Workaround: name the meter, or pass `--adapter`. (#34–#36)
- **Over the UT-D07B, detection sends a UT61+ meter the UT181A probe.** Our
  UT61E+ answered Get Name after 617 ms over the adapter, past the 600 ms
  `WINDOW` (`detect.rs`), so SET_MONITOR went out before the name arrived; the
  name still won and the meter ignored the probe. A UT181A as slow behind the
  adapter would get the UT171's `0x0A` (start recording) too, the UT181A item
  under [Replies and names](#replies-and-names). Fix, untried: a longer window
  on Bluetooth links. (#25)

### Capture runs

- **A run ends manually ranged.** The next run then skips the rung it opens on
  (a UT61E+ `ohm_ranges` lost `22MΩ`). Cause: the MIN/MAX walk after the range
  walk locks the range, and 0x42 leaves it locked. Fix: re-assert Auto after
  the flag sweeps.
- **HOLD, REL and MIN/MAX sweeps can freeze a settling reading.**
  `ohm_ranges/hold:on` held 12.59 kΩ of an 82 kΩ resistor on our UT61E+. Cause:
  `--settle` waits after the press, and these act on the live reading. Fix,
  untried: settle before those presses; a rerun of `ohm_ranges/hold:on` confirms.

### GUI and mock

- **A flat trace labels its y-axis with six decimals.** A constant 118.3 V
  trace labels two grid lines "118.300000 V", a zero current "-0.000000 A":
  the y-axis formatter (`graph/render.rs`) takes its decimals from the grid
  step, up to six, and the auto range presumably collapses around a constant.
  Replay one frame of `crates/dmm-lib/tests/golden/ut61eplus/lpfv.yaml`.
- **A settings file this build can't parse is replaced by defaults.**
  `Settings::load` (`dmm-gui/src/settings.rs`) falls back to the defaults,
  keeps a copy as `settings.json.bad` and says so; the next save writes the
  defaults over the file — likely after a downgrade, meeting a theme or colour
  preset only a newer build knows. A file it cannot read at all gets no copy.
  Fix, untried: deserialize field by field from a `serde_json::Value`,
  defaulting only those that fail.
- **A narrow window shows ∫ twice in the statistics.** At quarter width the
  Visible row's ∫ wraps onto a line of its own, just above the session's ∫
  line. Fix, untried: keep that ∫ with its row, or draw the session's ∫
  first. Any live mock at a quarter of a 1600 px screen.
- **A small window with both panels hidden loses statistics under the
  connection help.** At 420 x 240 "No response from meter" leaves the σ row
  below the edge: the help is drawn at its normal size, while the fit
  (`show_meter_only`) and the window's minimum size (`min_window_size`) count
  it as shrinking with the reading. Fix, untried: measure the help apart from
  the scaled content. A cable whose meter is switched off.
- **The big meter's notice line can be pushed out of the smallest window.**
  Under a reading, a notice's title wider than the panel or at the smallest
  font stops shrinking with the reading, and at that font wraps
  (`show_under_reading`), while the fit and the window's minimum size count it
  as one line that shrinks. Read from the code, not seen. Fix, untried: the
  one above's. A meter that stops answering in the big-meter view, at the
  smallest window.
- **A numeric keypad key is the main block's key of its name.** A window
  key added by pressing keypad `1` is stored at the place of the top row's
  `1` and answers to both; on AZERTY it then reads `&`. Cause: egui gives the
  two one physical key. An accepted limit (`docs/ux-design.md`); no fix planned.
- **A narrow plot drops its extra lines while their Show: chips stay lit.**
  At 396 wide with `--mock-mode acv-hz` the Frequency and Period traces are
  not drawn, yet their chips look selected and carry their samples. Cause not
  traced. Fix, untried: draw such a chip as it draws one whose axis is refused.
- **Some one-point resizes leave the layout a frame behind.** After the
  window changes size by a point the content can be laid out for the previous
  size until the next repaint. Cause not traced; a panel's content rect is the
  last frame's (`.claude/rules/gui.md`). Any live mock, resized point by point.
