# Device Detection Design

`dmm-lib` identifies the meter on an already-open transport from the bytes it sends, so the
user need not name the family before connecting (issue #9). Nothing in USB says which meter is
on the cable — every CP2110 adapter enumerates as `10C4:EA80` — and the wrong family fails as a
parse error rather than a hint: PR #8 recorded `checksum mismatch: expected 0x0075, got 0x07ed`
from a UT181A read as a UT61+.

Detection lives in `crates/dmm-lib/src/detect.rs`. `detect_device(transport)` walks a probe
cascade over the bridge the transport names and returns the registry entry it settled on, plus
the name the meter reported if it gave one; `Dmm::from_detected` opens the session with both, so
the name is not asked again. Each family declares its `Fingerprint` in its own module, next to
the constants it already puts on the wire; `detect.rs` is the engine that runs them.

This document is the algorithm and the reasons behind its shape. The CLI and GUI surface
(`--device auto`, the Auto-detect entry) is in [cli-reference.md](cli-reference.md) and
[gui-reference.md](gui-reference.md); what each family is sent, and which of those probes
hardware has confirmed, is in [What each family is probed with](#what-each-family-is-probed-with).

## Evidence

- A UT61+ never sends a byte unsolicited. `0x5F` gets the ack `AB CD 04 FF 00 02 7B` in
  36–83 ms and the ASCII name frame in 144–191 ms, on both bridges (our UT61E+ on CP2110; a
  UT61B+ on CH9329, issue #19). The name picks the exact registry entry: `UT61E+` and `UT61B+`
  are the entries' `model`s.
- CP2110 can deliver one UART byte per HID report: a probe must accumulate bytes rather than
  expect a whole frame per read.
- A UT181A is silent until SET_MONITOR, then streams 2-byte-LE frames of type `0x02`, and
  beeps once on the command (PR #8).
- The UT171 connect frame `AB CD 04 00 0A 01 0F 00` is opcode `0x0A` — UT181A *start
  recording* ([ut181 §10.1](research/ut181/reverse-engineered-protocol.md)). A UT181A with
  Communication OFF ignores it, as it ignores everything; [the cascade](#the-cascade) says how
  the probe order keeps it off one with Communication ON.
- UT181A and UT171 payload lengths may overlap: by its layout a UT181A normal frame without aux or
  bargraph is 19 bytes, and UT171 measurements are 11 to 23. No such frame has been captured; the
  shortest in the two UT181A captures (issue #5) is 31 bytes.

## The cascade

Each step is an optional transmission followed by a listen window. The whole buffer is
re-classified after every read, so a meter that streams on its own is identified in whichever
window it first speaks — the unprompted families need no step of their own. The CP2110 carries
every AB CD family, so the table is its cascade:

| Step | TX | Identifies |
|---|---|---|
| 1 | `AB CD 03 5F 01 DA` (UT61+ Get Name) | UT61+/UT161 model, by name |
| 2 | `AB CD 04 00 05 01 0A 00` (UT181A SET_MONITOR) | UT181A |
| 3 | `AB CD 04 00 0A 01 0F 00` (UT171 connect) | UT171 |
| 4 | 3× `AB CD 04 FF 00 02 7B` then `AB CD 03 5E 01 D9` (VC-890 poll) | VC-890 |
| any | — (nothing sent) | UT8803, UT8802, VC-880; on Bluetooth, the ZOTEK meters, the 121GW, the BM78xBT and the OWON meters |

The CH9329 and the UT-D07B carry only the UT61+, UT171 and UT181A, so they run steps 1–3; on
Bluetooth, the meters with the radio built in are heard in those windows. The BU-86X gets three
steps of its own: `00 86 66`, `00 82 66` and `00 52 66`, the reading requests of the BM86x,
BM82x and BM52x in registry order, whose reply names the series in its model bytes.

The order is load-bearing, and it is derived rather than written down. Registry order is the
preference — `DEVICES` lists the most common meters first, which is what puts `0x5F` at the head,
the best-verified probe and the fastest to answer. The one hard constraint is the UT171
fingerprint's own `send_after: &[Ut181a]`, which holds the connect frame back until the UT181A
trigger has gone out, so that a UT181A with Communication ON is already identified when the `0x0A`
opcode that would start a recording on it arrives. `probe_order` in `detect.rs` derives the
order; its comments cover the cases where a constraint cannot be met.

Each step logs at DEBUG — the probe sent, and what a rule identified — and the result is
one INFO line, so `RUST_LOG=dmm_lib=debug` is the whole story when a reporter's meter is not
recognised.

## Evidence strength

A family's `Fingerprint` (`protocol/mod.rs`, whose doc comments say what each field holds) pairs
an optional trigger — bytes the family already sends in normal use (its init, name query or
reading request) — with a rule that classifies the whole receive buffer with that family's
constants. Which of them run is the registry's call: every `DEVICES` entry points at its family's
fingerprint, and detection runs the ones the bridge carries, in table order.

A rule answers `Evidence::Model` (the registry entry, plus the name where the meter sent one) or
`Evidence::FamilyOnly` (the family is settled, no model named, and the entry to fall back to).
Every carried rule runs after every read, against every candidate offset in the buffer, and the
strongest answer wins:

| Rank | Evidence | For example |
|---|---|---|
| 4 | a model the meter named itself | the UT61+ name frame; an OWON model code read from FFF2 |
| 3 | a model from a frame whose 16-bit checksum held | a UT8803 or UT181A frame |
| 2 | `FamilyOnly` — a checksummed frame naming no model | a bare 14-byte UT61+ reading |
| 1 | a model from a rule with no checksum, or an 8-bit XOR | two UT8802 `0xAC` frames, a 121GW packet |

Below rank 4, a fingerprint's `checksummed` field puts its model claims at rank 3 or 1;
`Strength` in `detect.rs` names the families at ranks 4, 2 and 1.

A `FamilyOnly` at the top is remembered rather than acted on: the window keeps listening, and a
name frame arriving in it outranks the fallback (see
[Names and the registry](#names-and-the-registry)). When the window ends with nothing stronger,
that fallback is what detection returns rather than the next probe going out — the family is
settled, and every trigger left in the cascade belongs to another one. Two *different* families
tied at the top identify nothing: a WARN, once per detection, names both and the window keeps
listening, because a tie is a 2^-16 checksum collision or a rule claiming too much, not a meter.

The overlaps the ranking arbitrates, each rule declining what is not its own:

- `ut8803` — a measurement frame whose checksum holds. A UT61+ DC V frame has the UT8803's type
  byte in the same place, but it is shorter, so the UT8803 checksum fails on it.
- `ut181a` and `ut171` — the 2-byte-LE pair: identical framing and measurement type byte, and
  payload lengths that may overlap. The UT181A takes a payload only it can send and anything its own
  trigger elicited. The UT171 declines exactly those two: such a payload is longer than its own
  longest measurement ([ut171 §3.4](research/ut171/reverse-engineered-protocol.md#34-valid-frame-sizes----vendor)), and a frame
  arriving right after SET_MONITOR is the one that command asked for. It takes the rest, with a
  WARN when the frame came before its connect frame went out. OK/ER replies are ignored. Neither
  rule can fire on the other families: a UT61+ name frame reads a length of `0x5508`, a VC-880
  frame `0x0124`.
- `vc880`, `vc890` and `ut61eplus` — the 1-byte BE16 families. A UT8803 frame's mode byte reads
  as a plausible length here, which is what the checksum settles. The VC-880 and VC-890 share a
  type byte and differ in payload length. Acks are skipped. A name frame picks a UT61+ model; a
  bare reading settles the family only (`FamilyOnly`, fallback `ut61eplus`).
- `ut8802` — two consecutive `0xAC` frames. That format's validation passes roughly 1% of random
  bytes and UT181A frames carry arbitrary float32 payload, which is why an unchecksummed claim
  ranks below even a settled family.
- `121gw` — an 8-bit XOR, which passes one window in 256, so the rule ranks with the
  unchecksummed ones; its mode and range tables and its reserved bits keep a chance match rare.
- `bm78xbt` — one CRC-checked reading packet. None of the AB CD, 121GW or ZOTEK frames starts the
  way it does.
- `bm86x`, `bm82x`, `bm52x` — four model bytes of the series in a row, whichever request drew
  them: Brymen's programs expect a BM52x to answer the BM82x's request. One meter sends one
  series' code, so no two of the rules match.
- `owon` — no checksum. A model code the link read at connect names the entry, at rank 4;
  without one, two plausible 6-byte frames with the marker at every later 6-byte step claim at
  rank 1 (`recognise` in `protocol/owon/mod.rs` has the cases, the 15-byte models' included).

The bytes each rule expects are in
[What each family is probed with](#what-each-family-is-probed-with) and in each family's
`recognise`.

## Names and the registry

A name frame resolves among the UT61+/UT161 entries by their `model` (`recognise` in
`protocol/ut61eplus/mod.rs`). An unrecognised name falls back to `ut61eplus`, keeps the reported
name on `Detected`, and goes through `report_unknown`: a meter of the family still reads, with
UT61E+ tables, and the app asks the user to report the name.

A meter with Bluetooth built in names itself before any frame: `Ble` reports the name the peer
advertised (`Transport::advertised_name()`), and the registry looks it up in each entry's
`bluetooth_names`, by the prefix rule the Bluetooth search takes the peer with
(`registry::advertising`).

When entries match, detection runs only their fingerprints: a UT60BT gets Get Name and never the
UT181A's or the UT171's probes. An adapter's name, or a peer opened by address with no name heard,
matches none and gets the bridge's whole cascade. A link that read a characteristic at bring-up
runs only the fingerprints that declare `claims_info_links` (OWON's, whose profile is the only one
that reads one) whatever its name, so a renamed OWON meter gets no UNI-T probe on its key
characteristic.

When exactly one entry matches, a `FamilyOnly` fallback opens that entry rather than
`ut61eplus`, and so does an unrecognised name frame. The tables differ: a UT60BT's V range starts
at 999.9mV, a UT61E+'s at 2.2V. The fallback's WARN, or the unrecognised name's report, says the
tables came from the advertised name. A name several entries share narrows the probes to theirs
but picks no model: the frames decide, and a frame naming none gets the fingerprint's own
fallback.

A name frame that resolves still outranks the advertised name. If the two disagree, a WARN names
both and the name frame's entry opens.

With nothing identified, `detect_device` returns `Error::DeviceNotIdentified`, whose
`kind()` is `ErrorKind::Timeout` — reconnecting after enabling transmission on the meter does
help. Its `Display` names the link the probe ran over — the USB cable, the Bluetooth adapter or
the meter's own radio — never the bridge chip.

## Bridges and adapters

Which rules a bridge gets is the registry's call, not `detect.rs`'s. Each entry's `links` list
the cables its meter is found on, and detection runs only the fingerprints of the families whose
entries list the bridge it opened — the same list the "no meter answered" help draws on. A family
seen on a new cable joins detection there by being listed on it.

- **CP2110 and CH9329** share the AB CD probes ([the cascade](#the-cascade)). The shortcut
  issue #9 assumed (CH9329 means UT181A) does not hold: a UT61B+ is verified over CH9329 and
  older UT181A units ship the CP2110.
- **CH9325** carries the UT80x family alone: the UT803/UT804, and the UT71 and Voltcraft
  VC920/VC940/VC960, which send the UT804's packets. It is receive-only past its init, which
  already sends `0x5A`, so detection there is a single listen window, and `ut80x` the only rule
  consulted: it takes any whole CR LF packet as a UT804. A packet names no model, so a UT71 or
  VC9x0 is claimed as a UT804; and the CH9325 starts at 2400 baud, where a UT803, which talks at
  19200, is not heard. Both have to be named ([supported-devices.md](supported-devices.md) says
  how).
- **UT-D07B** is a transparent UART bridge like the cables, so the UT61+, UT171 and UT181A
  fingerprints listed on it run unchanged. It is opened after the USB bus, so a cable with a
  silent meter on it wins over a live meter on the adapter.
- **ZOTEK meters, the 121GW, the BM78xBT and OWON meters** have the radio built in and stream on
  their own (the BM78xBT once the transport has logged in, before detection starts), so their
  rules send nothing and read whatever window is open. Under a name their entries list, or for
  OWON with FFF2 read at connect, their rule is the only one that runs; behind an unnamed link
  they ride the UNI-T probe windows. A ZOTEK meter never names its model, so its packet's type
  byte picks the entry for that layout; an OWON model code picks its model's entry.
- **BU-86X** carries Brymen's three series alone, so detection there sends each series' reading
  request, the one a named meter sends for every reading. A meter in capacitance, or a BM86x at
  500000 counts, can answer after the windows close; the activation steps say to set a voltage
  function. `auto` tries the BU-86X after every other cable, so with any other cable plugged in
  too it is never probed. A BU-86X whose meter is off stops `auto` there, before Bluetooth: name
  the meter, or pass `--adapter`.
- **opendm40** is the DM40's own USBTMC USB device and its classic Bluetooth SPP link, not a cable.
  Only its rule runs on either: it sends `*IDN?` and recognises the fourth field's firmware name
  `opendm40` (also under IDN emulation). On SPP the classic name `C-0-ATK-DM40-CALI` or
  `C-1-ATK-DM40-CALI` narrows the
  entry further; the advertised BLE name is the phone app and is not searched. `auto` tries the HID
  cables first, then the USBTMC link, then Bluetooth LE, then classic SPP.

Only the first adapter found is probed. With several plugged in, the multiple-adapter warning
applies and `--adapter` selects one.

## What each family is probed with

What detection sends each meter, what its family's rule recognises, and whether hardware has
confirmed it. A row is confirmed by a capture report whose `detection` section found the meter
with `power_cycled: true`, and the link it ran over joins the entry's `detection_verified` in the
registry. The checks still open, the probes' effect on the wrong meter among them, are in the
backlog's [Device auto-detection](verification-backlog.md#device-auto-detection) section.

| Family | Detection sends | Expects back | Hardware status |
|---|---|---|---|
| UT61E+ | `AB CD 03 5F 01 DA` (Get Name) | ack `AB CD 04 FF 00 02 7B`, then an ASCII name frame | Verified on CP2110 and Bluetooth (UT-D07B), our UT61E+ |
| UT61B+ | same | same, the name being `UT61B+` | Verified on CH9329, [#19][i19] |
| UT161E | same | same, the name being `UT161E` | Verified on CP2110 and CH9329, [#7][i7] |
| UT161D | same | same, the name being `UT161D` | Verified on CH9329, [#7][i7] |
| UT61D+, UT161B | same | same, the name being the model | Unverified |
| UT60BT | same, over its built-in Bluetooth | the name frame alone, `UT60BT` | Verified on Bluetooth by @lorf, by `info` under `auto` on a meter just switched on, [#26][i26] |
| UT202BT | same, over its built-in Bluetooth | same, the name being `UT202BT` | Unverified ([ut61-family approach doc][ut61-approach]) |
| UT181A | `AB CD 04 00 05 01 0A 00` (SET_MONITOR) | a 2-byte-LE frame of type `0x02`: payload ≥ 31 bytes, or any while SET_MONITOR is the last probe out | Reply verified, [PR #8][pr8], [#5][i5]; detection unrun |
| UT171 | `AB CD 04 00 0A 01 0F 00` (connect) | a 2-byte-LE frame of type `0x02`, payload 11 to 23 bytes (from 4 in NCV), unless SET_MONITOR is the last probe out | Unverified |
| UT8802 | nothing — the meter streams | two `0xAC` frames exactly 8 bytes apart | Unverified |
| UT8803 | nothing — the meter streams | `AB CD` frame, byte 3 `0x02`, 21-byte checksum | Unverified |
| UT804 | nothing beyond the CH9325 init's `0x5A` | any 11-byte CR LF packet, taken as a UT804 | Verified on CH9325 by @clazie, [#16][i16] |
| UT803 | nothing beyond the CH9325 init's `0x5A` | nothing: at 19200 baud it is not detected | Undetectable by design |
| UT71C, UT71D, UT71E | nothing beyond the CH9325 init's `0x5A` | any 11-byte CR LF packet, claimed as a UT804 | Verified on CH9325 by @wanthalf (a UT71D), [#22][i22] ([ut71 §4.1][ut71-41]) |
| UT71A, UT71B | same | same | Unverified |
| VC920, VC940, VC960 | same | same | Unverified, [#23][i23] |
| VC-880 | nothing — the meter streams once PC is pressed | `AB CD` BE16 frame, payload `[0] == 0x01`, 34 bytes | Unverified |
| VC650BT | same | same, reported as a VC-880: the protocol is byte-identical | Unverified |
| VC-890 | 3× `AB CD 04 FF 00 02 7B`, then `AB CD 03 5E 01 D9` | `AB CD` BE16 frame, payload `[0] == 0x01`, 61 bytes | Unverified |
| ZOTEK ZT-5B / V05B | nothing — the meter streams over its built-in Bluetooth | one whole packet: on-air `1B 84`, a type byte with a layout, that type's length, every digit a listed glyph | Verified on Bluetooth by @whymzml (a ZOYI ZT-5B), [#31][i31] |
| ZOTEK ZT-300AB / AN9002, ZT-5566SE / AN999S, ZT-5BQ / ST207 | same | same | Unverified ([ZOTEK §11][zotek-11]) |
| EEVblog 121GW | nothing — the meter streams over its built-in Bluetooth | 18 bytes whose XOR is `F2`, with or without the `F2` before them, a mode and range in the tables, no reserved bit set | Unverified ([121GW §15.5][121gw-155]) |
| Brymen BM788BT | nothing — the meter streams over its built-in Bluetooth once the transport has logged in | one 32-byte reading packet: `FF 02 20 05`, a CRC-16/MODBUS over bytes 2-27, `FF 03`, device type `01` | Verified on Bluetooth by @AlexGT, [#33][i33] |
| Brymen BM787BT | same | same | Unverified ([bm78xbt §1][bm78-1]) |
| Brymen BM869s, BM867s | `00 86 66`, the reading request, on the BU-86X | a reply whose model bytes 20-23 are four `86` | Unverified ([bm86x §13.3][bm86-133]) |
| Brymen BM829s, BM827s, BM822s, BM821s | `00 82 66`, after `00 86 66`, on the BU-86X | a reply whose model bytes 20-23 are four `82`, whichever request drew it | Reply verified, [#35][i35] ([bm86x §3.1][bm86-31], [§4.2][bm86-42]); detection unrun |
| Brymen BM525s, BM521s | `00 52 66`, after `00 86 66` and `00 82 66`, on the BU-86X | a reply whose model bytes 20-23 are four `52`, whichever request drew it | Reply verified, [#36][i36] ([bm86x §3.1][bm86-31], [§4.2][bm86-42]); detection unrun |
| OWON CM2100B | nothing — the meter streams over its built-in Bluetooth; the model code is read from FFF2 at connect | with the model code, one 6-byte frame whose function-word bits 10-15 are `111100` | Verified on Bluetooth by @Nuqvxz, [#44][i44] |
| OWON OW18B/OW16B, OW18E, B33, B35T+, B41T+ | same | same | Unverified ([OWON §14.5][owon-145]) |
| OWON 6-byte models, no model code read | nothing — the meter streams over its built-in Bluetooth | two 6-byte frames in a row, each with the `111100` marker and status bits 6 and 8-15 clear, and the marker every 6 bytes after them to the buffer's end | Unverified |
| OWON CMS061 (UNI-T UT217A) | nothing — the meter streams over its built-in Bluetooth; the model code is read from FFF2 at connect | any 15 bytes with the model code, or under an advertised name that one 15-byte entry alone lists; otherwise nothing | Verified on Bluetooth by @jkay-png, [#45][i45] |
| OWON CMS101, OW65B, OW67B, OW69B; Voltcraft VC871, VC891, VC915, VC925 PV | same | same | Unverified ([OWON §14.5][owon-145]) |
| Alientek DM40 (opendm40) | `*IDN?` on its own USBTMC or classic SPP link | four comma-separated fields whose fourth starts with `opendm40` (maker and model may be HP 34401A under IDN emulation) | Verified on USBTMC and Bluetooth SPP on Linux (PR #1, 2026-12-24) and on Android 14 over SPP (2026-12-25); Windows SPP untested |

[i5]: https://github.com/antoinecellerier/dmm-tools/issues/5
[i7]: https://github.com/antoinecellerier/dmm-tools/issues/7
[i16]: https://github.com/antoinecellerier/dmm-tools/issues/16
[i19]: https://github.com/antoinecellerier/dmm-tools/issues/19
[i22]: https://github.com/antoinecellerier/dmm-tools/issues/22
[i23]: https://github.com/antoinecellerier/dmm-tools/issues/23
[i26]: https://github.com/antoinecellerier/dmm-tools/issues/26
[i31]: https://github.com/antoinecellerier/dmm-tools/issues/31
[i33]: https://github.com/antoinecellerier/dmm-tools/issues/33
[i35]: https://github.com/antoinecellerier/dmm-tools/issues/35
[i36]: https://github.com/antoinecellerier/dmm-tools/issues/36
[i44]: https://github.com/antoinecellerier/dmm-tools/issues/44
[i45]: https://github.com/antoinecellerier/dmm-tools/issues/45
[pr8]: https://github.com/antoinecellerier/dmm-tools/pull/8
[ut61-approach]: research/ut61-family/reverse-engineering-approach.md
[ut71-41]: research/ut71/reverse-engineered-protocol.md#41-ut71a-e--known
[zotek-11]: research/zotek/reverse-engineered-protocol.md#11-cross-reference-with-community-sources-community
[121gw-155]: research/121gw/reverse-engineered-protocol.md#155-captured-packets
[bm78-1]: research/bm78xbt/reverse-engineered-protocol.md#1-models-and-identification
[bm86-31]: research/bm86x/reverse-engineered-protocol.md#31-requests
[bm86-42]: research/bm86x/reverse-engineered-protocol.md#42-model-bytes
[bm86-133]: research/bm86x/reverse-engineered-protocol.md#133-requests-and-model-bytes
[owon-145]: research/owon/reverse-engineered-protocol.md#145-captured-vectors

## Timing

A listen window is bounded twice: a deadline (`WINDOW` in `detect.rs`, whose doc comment gives
the replies it is sized for) **and** the empty-read cap the reading path uses too
(`framing::MAX_EMPTY_READS`), so a transport that returns empty without blocking cannot spin
until the deadline. The walk to "not identified" takes one window per trigger the bridge
carries; a UT61+ answers inside the first one, so an auto open normally costs one name reply.

A window that follows no probe lasts `LISTEN_ONLY_WINDOW` instead, because the meter sets the
pace there (issue #16's UT804): the CH9325's only window, and one per family on a Bluetooth link
whose advertised name narrowed detection to meters that stream on their own.

The buffer persists across steps, capped, with the oldest bytes dropped. That is what lets bytes
arriving one per HID report assemble into a frame across a window boundary, and what gives a
slow streamer (the UT8803) the whole walk instead of one window.

## Failure modes and mitigations

| Failure mode | Cause | What the user sees | Mitigation |
|---|---|---|---|
| Nothing answers | Meter off or not transmitting; wrong cable or baud | `DeviceNotIdentified` after the last window | Activation help for the bridge; `--device <id>` skips probing |
| Misidentification from junk | Random bytes passing a lax extractor | Wrong parser, later parse errors | The [evidence ranking](#evidence-strength); the "Detected X" notice |
| Stale frame from an earlier session | CH9329 does not purge RX on open | Family evidence before the probe reply | A name frame outranks a reading; a lone reading falls back |
| UT181A vs UT171 ambiguity | Same framing and type byte, lengths that may overlap | Wrong one of the two | Each rule declines the other's frames ([overlaps](#evidence-strength)) |
| VC650BT reported as VC-880 | Byte-identical protocol | The wrong name, and mode switches planned over the VC-880's dial | Its Device ID names it: once it has been asked for, both apps say to pick the VC650BT |
| UT71 or VC9x0 reported as UT804 | They send the UT804's packets | The wrong name, specs and range labels | Pick the model in the GUI once, or `--device` |
| Unknown UT61+ name | A name not seen yet, or a future model | Reading works, tables may be off | Fallback tables, `reported_name` kept, the name to report |
| Probe side effect on the wrong meter | The UT171 connect is UT181A start recording | A recording started, a beep, or nothing | [Probe order](#the-cascade) (`send_after`); `--device` skips probing |
| Probe changes meter state | SET_MONITOR left on; the VC-890 ack burst | None expected | Both are sent in normal use anyway |
| Slow or sparse replies | Slow streamers; late Brymen answers | A missed frame in a short window | The window lengths ([Timing](#timing)); the buffer persists across steps |
| Byte-at-a-time delivery | CP2110 sends one UART byte per HID report | Partial frames | Re-classify after every read; keep the buffer across steps |
| Garbage flood | Wrong baud, noisy line | Unbounded buffer | A buffer cap, oldest bytes dropped |
| Several adapters plugged in | Only the first bridge found is probed | The other meter is never seen | The multiple-adapter warning; `--adapter` selects one |
| Reconnect churn in the GUI | Every reconnect attempt re-probes | Repeated beeps, slower recovery | The GUI saves the meter it detected and opens it pinned |
| Older binary reads `"auto"` | A newer settings file opened by an older binary | `unknown device: auto` | Pass `--device`, or pick any model in the GUI |
| Saved id this build doesn't know | A newer build's id, or a hand edit | A warning naming the id and the file | Detected as under Auto; the GUI saves the meter it finds |
| Name probe beeps the UT61+ | `0x5F` beeps (confirmed on our UT61E+) | A beep per connect | The GUI saves the meter it detected; `--device` pins from the start |

In the GUI, a first failure shows the help and waits for Connect, while a drop mid-session
reconnects and re-probes on its own: the session that detected keeps re-probing on every
reconnect, since its opener was built before the meter answered. `dmm-cli read` reopens the entry
it first opened, detected or named, so a drop never re-probes and the output's layout still fits.

After an unknown name, the GUI saves the fallback entry, and its toast names the model the meter
reported, which is what the user has to quote. Auto-detect sends `0x5F`, and so beeps, whatever
**Show device name on connect (beeps)** says. A settings file needs no change on upgrade.

The probe order protects a UT181A only when its reply arrives inside its own window: one that
finishes arriving after the deadline is classified once `0x0A` has gone out. The backlog carries
that gap under [Replies and names](verification-backlog.md#replies-and-names), and every other
probe's effect on the wrong meter under
[Probes on the wrong meter](verification-backlog.md#probes-on-the-wrong-meter).

## Adding a family

The steps are in [adding-devices.md](adding-devices.md#phase-4-implementation). Two things are
the family's own to answer. A family that needs a trigger owns the question of what that trigger
does to every other meter on the same bridge — the `0x0A` collision between the UT171 connect and
UT181A start recording is why `send_after` is a field on the fingerprint rather than a comment. A
rule that another family's frames could satisfy is the rule's own problem too: it declines what
its spec cannot produce rather than relying on being asked second.
