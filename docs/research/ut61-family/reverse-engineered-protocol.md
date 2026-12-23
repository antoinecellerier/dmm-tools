# UT61+/UT161 Protocol Family: Reverse-Engineered Specification

Covers: **UT61B+**, **UT61D+**, **UT61E+**, **UT161B**, **UT161D**, **UT161E**,
and the **UT60BT** and **UT202BT**, which have Bluetooth built in

UNI-T's protocol deck (below) also covers the **UT202S** clamp meter, which
dmm-tools does not support.

Based on:
- UT61+ Series User Manual (UNI-T, covers UT61B+/UT61D+/UT61E+)
- UT161 Series User Manual (UNI-T, covers UT161B/UT161D/UT161E)
- CP2110 Datasheet and AN434 (Silicon Labs)
- UNI-T Software V2.02 (decompiled with Ghidra)
- UNI-T protocol deck "UT61+系列通讯协议" (UT161/UT61+/UT202S), published on
  the UT61E+ product page of meters.uni-trend.com.cn — see
  `reverse-engineering-approach.md`
- UNI-T's iDMM2.0 Android app, its UT60BT and UT202BT range assets, and the
  UT60BT and UT202T/UT202BT manuals (§9)

Confidence levels:
- **[KNOWN]** — from official Silicon Labs documentation
- **[VENDOR]** — confirmed by decompiling UNI-T's official software
- **[VENDOR-DOC]** — stated in UNI-T's published protocol deck
- **[MANUAL]** — stated in UNI-T's official user manual
- **[COMMUNITY]** — reported by a community source; the sources are in
  §10 and UT61E+ spec §7
- **[DEDUCED]** — logical inferences not yet verified against hardware
- **[UNVERIFIED]** — requires real device testing

For full protocol details (transport, framing, commands, response
parsing, flag byte layout), see:
`docs/research/ut61eplus/reverse-engineered-protocol.md`

This document focuses on the **per-model differences** and the evidence
that all six models share a single protocol.

---

## 1. Protocol is Identical Across All Models — [VENDOR + VENDOR-DOC]

The vendor software has **no model-specific framing or command logic**.
All transport, framing, command, and response formats are shared; its one
model check that touches readings picks which of two range lists (6,000 or
22,000 counts) it reads frames against (§3). See
`reverse-engineering-approach.md` for evidence.

The protocol deck says the same outright: it is one "Bluetooth
communication protocol" for the UT161 series, the UT61+ series and the
UT202S, with one mode table spanning meters and clamps (§3) and a range
table per model (§5). The same bytes travel over the USB cable.

The UT60BT and UT202BT send the same frames with the radio built in, over
the ISSC service the UT-D07B carries (`docs/research/ut-d07b/`). UNI-T's
iDMM2.0 app decodes them with the parser it uses for the UT61+ behind a
UT-D07B, after the same 0x5F then 0x5D handshake (§6.4), and a range table
each (§9) [VENDOR]. Over a UT60BT's own radio each frame arrives whole in one
notification, and no adapter heartbeat appears [COMMUNITY] (§10).

| Aspect | Value | All 6 models |
|--------|-------|:------------:|
| USB VID/PID | 0x10C4 / 0xEA80 | Same |
| Baud rate | 9600 bps, 8N1 | Same |
| Frame header | 0xAB 0xCD | Same |
| Length byte | payload + 2 | Same |
| Checksum | 16-bit BE sum | Same |
| Command format | AB CD 03 cmd chk_hi chk_lo | Same |
| GetMeasurement | 0x5E | Same |
| Response | 19 bytes total | Same |
| Mode byte | offset 3, raw | Same |
| Range byte | offset 4, 0x30 prefix | Same |
| Display | offsets 5-11, 7 ASCII | Same |
| Bar graph | offsets 12-13, raw | Same |
| Flag bytes | offsets 14-16, 0x30 prefix (not the UT60BT, §4) | Same |
| Communication model | Polled (request/response) | Same |

---

## 2. Model Comparison

### 2.1 Hardware Differences — [MANUAL]

| Feature | UT61B+ / UT161B | UT61D+ / UT161D | UT61E+ / UT161E |
|---------|:-:|:-:|:-:|
| Display count | 6,000 (3¾ digits) | 6,000 (3¾ digits) | 22,000 (4¼ digits) |
| Bar graph | 31 segments | 31 segments | 46 segments |
| Bar graph rate | 30 Hz | 30 Hz | 30 Hz |
| Numeric refresh | 2-3 Hz | 2-3 Hz | 2-3 Hz |
| AC bandwidth (V) | 40-500 Hz | 40 Hz-1 kHz | 40 Hz-10 kHz |
| Max current | 10A | 20A | 20A |
| Max resistance | 60 MΩ | 60 MΩ | 220 MΩ |
| Max capacitance | 60 mF | 60 mF | 220 mF |
| Frequency range | 10 MHz | 10 MHz | 220 MHz |
| Temperature | No | Yes (K-type) | No |
| LoZ ACV | No | Yes | No |
| hFE | No | No | Yes |
| AC+DC V | No | No | Yes |
| LPF V | No | No | Yes |
| Peak (P-MAX/P-MIN) | No | Yes | Yes |

The UT161 series mirrors the UT61+ series exactly in capability:
UT161B = UT61B+, UT161D = UT61D+, UT161E = UT61E+ (confirmed by
identical binaries in vendor software). Their manuals' specifications
differ only in the input fuses: 600mA 1000V Φ6x32mm and 11A 1000V
Φ10x38mm on the UT161, 1A 240V and 10A 240V, both Φ6x25mm, on the UT61+.

### 2.2 UT61+ vs UT161 — [VENDOR]

Binary comparison of the UT161E installer vs UT61E+ Software V2.02:

- 67/69 files byte-identical (including all protocol binaries)
- DMM.exe: 8 bytes differ, four of them in the model name string
  (`UT161E` for `UT61E+`), four elsewhere not inspected
- options.xml: `<Model>` tag differs (the software never reads it back)
- No functional difference found: both names contain "e", the letter that
  picks the 22,000-count list (approach doc)

On the wire the UT161E matches the UT61E+ [VERIFIED] (issue #7, CP2110,
@frixit, two runs on 2026-10-21): Get Name answers `UT161E`, and its frames
in 20 modes (0x00-0x09, 0x0C-0x12, 0x14, 0x18, 0x19) carry only mode, range
and flag bytes our UT61E+ has sent, including LPF V's high open-lead entry
on the 1000V rung. HOLD, REL, MIN/MAX, Peak, RANGE, AUTO, SELECT and Hz/%
moved their flags or mode as on the E+, and the backlight key toggles.

Polled every ~47 ms, the UT161E's digits change on the UT61E+'s 300 ms
beat ([UT61E+ spec §2.8](../ut61eplus/reverse-engineered-protocol.md#28-sampling-rate--verified))
in AC V, AC mV, DC V and DC mV: fitted to the change times by mode
byte, 299.5–300.5 ms with every change within 30 ms of the beat (both
issue #7 runs, 12–35 changes per mode). Other modes changed too rarely
to fit [UNVERIFIED].

One press differed on that unit. In AC+DC V on manual 2.2V, RANGE took the
display to the 22V rung's three decimals while the range byte stayed 0x30,
on all three frames before auto came back:

```
19 30 20 20 30 2E 30 31 33 00 00 30 34 31   DC "  0.013"
19 30 20 20 30 2E 31 33 30 00 00 30 34 39   AC "  0.130"
```

The DC reading jumped about tenfold, as on our UT61E+, so the meter did
change range; our UT61E+ sent 0x31 there on all four of its runs. Whether
that unit's byte follows later is [UNVERIFIED].

A second UT161E answers Get Name with `UT161E` over a CH9329, and with 9 V
on the leads in AC+DC V its range byte followed the decimals [VERIFIED]
(issue #7, CH9329, @thomschlie, 2026-11-08): 0x30 to 0x31 on auto from 2.2V
to 22V, 0x31 on the press that only cleared auto, and 0x32 with two decimals
on the next. For two frames after each range change the meter set the HV
bit and sent unsettled digits against the 9.32 V battery: `OL` then DC
9.590 V coming up from 2.2V, AC 53.52 V then DC 9.44 V on reaching 220V.

With the leads open, the key from manual 2.2V took this unit to 0x31 and
three decimals on the first frame after it, and the byte held for the 12
readings that followed; the 12 readings taken after the same press on the
meter's own button also read 0x31, the frames right after that press going
unrecorded [VERIFIED] (issue #7, CH9329, @thomschlie, 2026-11-08). The 0x30
above has been seen on one unit only, in one run.

### 2.3 Secondary-display frame — [VENDOR + VENDOR-DOC + MANUAL]

A clamp meter with a second display sends it in a frame of its own: the
19-byte measurement frame (UT61E+ spec §2.4) with bit 7 of the mode byte
set. [VENDOR] from iDMM2.0's parser, which reads it from any model:

| Offset | Field | In a secondary frame |
|--------|-------|----------------------|
| 3 | Mode | bit 7 set; bits 0-6 are the function, numbered as a main frame's mode byte (UT61E+ spec §2.5) |
| 4 | Range | as a main frame, an index into that function's range table |
| 5-11 | Display | 7 ASCII characters, as a main frame |
| 12-16 | Bar graph, flags | not read by the app; content unknown |

The app shows the value beside the main reading and blanks it 500 ms after
a main frame when no new secondary has come.

Which meters send it:

- **UT202S** — [VENDOR-DOC] the protocol deck's UT202S slide: in ACV, ACA,
  LPF ACV, LPF ACA and °C/°F the meter sends a main and a secondary display,
  and the phone shows both. The deck does not give the encoding.
- **UT202BT** — [MANUAL] the auxiliary display shows frequency in AC V
  (P8/14) and AC A (P11/20), °F beside °C (P11/19), and "CUT" in AC A when
  the clamp overheats (P12/21). The specifications give a minimum input for
  a frequency auxiliary display after the AC V LPF table (P15/27) and after
  the AC A inrush one (P15/28). Those notes may be for the whole of AC
  voltage and AC current, so whether LPF and inrush show a frequency is
  [UNVERIFIED]. The manual says nothing of the display in DC V, peak, Ω or
  capacitance.
- **UT60BT** — no second display in its manual.

[UNVERIFIED]: no capture from any meter holds a secondary frame. How often
one comes and where it falls against the main frames, what the bar graph and
flag bytes hold, and how "CUT" is sent are unknown.

---

## 3. Available Modes Per Model — [MANUAL + VENDOR + VENDOR-DOC]

The meter firmware determines which modes are accessible via the physical
dial. The protocol deck's mode table runs to 0x1E and names 0x16, 0x17 and
0x1A-0x1E as clamp functions and current variants, none of them on a
UT61+ dial (UT61E+ spec §2.5); iDMM2.0 names two more, 0x1F and 0x20.

What UNI-T's software does with a byte its tables lack — [VENDOR]:

- **Software V2.02** holds two mode/range lists, a 6,000-count one
  (0x00-0x17) and a 22,000-count one (0x00-0x19), picked by model name
  (approach doc). It looks the frame's mode and raw range byte up in the
  active list and drops the frame, with no reading and no error, when the
  pair is not there; the 22,000-count list, for one, lacks the 6,000-count
  models' second mV rung. Its lists also give rows to modes no dial of a
  model has (temperature, LoZ and hFE are in both), so a row is no sign
  that a model has the function.
- **iDMM2.0** drops nothing. A function its model's asset has no row for
  keeps the name its list gives (`dBV`, `dBm`, or empty past 0x20) and
  shows the value with the unit and range label the previous frame left.
  A range byte the row lacks falls back to the row's key one below its
  count — the top rung of a contiguous row — and where that key is missing
  too, as on the UT61E+'s A rows (key 1 only) and the UT202BT's LPF rows
  (key 2 only), only the value updates.

| Byte | Mode | B+/161B | D+/161D | E+/161E |
|------|------|:-------:|:-------:|:-------:|
| 0x00 | ACV | Yes | Yes | Yes |
| 0x01 | AC mV | Yes | Yes | Yes |
| 0x02 | DCV | Yes | Yes | Yes |
| 0x03 | DC mV | Yes | Yes | Yes |
| 0x04 | Hz | Yes | Yes | Yes |
| 0x05 | Duty % | Yes | Yes | Yes |
| 0x06 | Resistance | Yes | Yes | Yes |
| 0x07 | Continuity | Yes | Yes | Yes |
| 0x08 | Diode | Yes | Yes | Yes |
| 0x09 | Capacitance | Yes | Yes | Yes |
| 0x0A | Temp °C | — | **Yes** | — |
| 0x0B | Temp °F | — | **Yes** | — |
| 0x0C | DC µA | Yes | Yes | Yes |
| 0x0D | AC µA | Yes | Yes | Yes |
| 0x0E | DC mA | Yes | Yes | Yes |
| 0x0F | AC mA | Yes | Yes | Yes |
| 0x10 | DC A | Yes | Yes | Yes |
| 0x11 | AC A | Yes | Yes | Yes |
| 0x12 | hFE | — | — | **Yes** |
| 0x13 | Live | — | — | — |
| 0x14 | NCV | Yes | Yes | Yes |
| 0x15 | LoZ V | — | **Yes** | — |
| 0x16 | Clamp AC A | — | — | — |
| 0x17 | Clamp DC A | — | — | — |
| 0x18 | LPF V | — | — | **Yes** |
| 0x19 | AC+DC V | — | — | **Yes** |

"—" for Live (0x13) is the manual's dial, which lists no such function on
any of the three models; no capture has shown the byte.

**LoZ is 0x15** — [VERIFIED] on a UT161D (issue #7, CH9329, @Brachyurus):
the LoZ position sent `15 30 20 20 20 20 30 2E 30 00 00 30 30 30`, as
V2.02's lists (`LozV`, 600 and 1000 V), the protocol deck and iDMM2.0 have
it. Its Hz/% sends the family's 0x04 and 0x05, as every other position does
[VERIFIED]: one press of Hz%/USB on the meter brought `04 30 …` and a second
`05 30 …`. 0x16 and 0x17, FREQ and Duty Cycle in V2.02's lists and a clamp
meter's AC A and DC A in the deck and iDMM2.0 (UT61E+ spec §2.5), came from
no position.

**The UT61D+ / UT161D column** — [VERIFIED] on a UT161D (issue #7, CH9329,
@Brachyurus, 2026-12-04): every byte it marks came from the meter and
decoded to what its screen showed. No UT61D+ has been connected.

**The UT61B+ column** — [VERIFIED]: every byte it marks has come from a
UT61B+ and decoded correctly (issue #19, CH9329, @ChrisTheExpie, 2026-09-09
to 2026-09-11).

**NCV (0x14) on the UT61B+** — [VERIFIED] (issue #19, CH9329,
@ChrisTheExpie): the dash count is the level, as on the UT61E+ (UT61E+ spec
§2.4). `   ----` came with all four bars lit on the LCD, and one dash beside
a weaker field. On 2026-09-10 it idled at `   EF  `, as the E+ does. A UT161D
idles at `   EF  ` and sent `     - ` too (issue #7, CH9329, @Brachyurus).

---

### 3.1 Function dial positions and cycle rings — [MANUAL]

Source: UT61+ Series User Manual §VII "Function Dial" (printed page 9), read
from the PDF rendering; §11 for the UT61D+ temperature pair. The tables below
say **which modes a dial position reaches with which button** — membership
only. The order a button walks its ring in is *not* claimed: it differs
between models and was never captured for most positions.

The two buttons are the orange **SELECT** (command 0x4C) and **Hz/%**
(0x49, `Select2`). A position with both rings joins them at exactly one mode:
crossing rings means walking to that mode with the first button and away with
the second.

**Hz (0x04) and Duty % (0x05) carry no dial information** — [VERIFIED]: the
meter sends the same two bytes from every position that offers them, so a
reading in Hz cannot say which position produced it. Nor can the rest of the
frame, at least with the leads open: a UT61E+ Hz frame from V~ (2026-09-14)
matches the one from the Hz/% position (2026-09-07) byte for byte,
`04 30 20 20 20 30 2E 30 30 00 00 30 30 30`. History is what disambiguates: a
meter last seen in AC mV is on the mV position.

#### UT61E+ / UT161E

| Dial position | SELECT ring | Hz/% ring |
|---|---|---|
| Hz/% | — | Hz, Duty % |
| V~ | AC V, LPF V | AC V, Hz, Duty % |
| V⎓ | DC V, AC+DC V | — |
| mV | DC mV, AC mV | AC mV, Hz, Duty % |
| Ω | Ω, Continuity, Diode, Capacitance | — |
| hFE | hFE | — |
| µA | DC µA, AC µA | AC µA, Hz, Duty % |
| mA | DC mA, AC mA | AC mA, Hz, Duty % |
| A | DC A, AC A | AC A, Hz, Duty % |
| NCV | NCV | — |

Every row of this table, ring orders included, was walked on a real UT61E+ on
2026-09-07 with `dmm-cli set mode` (leads open, `RUST_LOG=dmm_lib=debug`) —
**[VERIFIED]**:

- SELECT (0x4C): DC V ↔ AC+DC V on V⎓; AC V ↔ LPF V on V~; DC ↔ AC on mV, µA,
  mA and A; Ω → Continuity → Diode → Capacitance → Ω (that order).
- Hz/% (0x49): AC V/mV/µA/mA/A → Hz → Duty % → back, and Hz ↔ Duty % on the
  Hz/% position. It does nothing on V⎓ or in DC mV, and neither button does
  anything on hFE or NCV.
- Every leg needed one press. The meter reported the new mode on the first
  read ~300 ms after the press in all but one case (one extra ~100 ms read on
  the Ω ring).
- One walk takes two presses in a row: Hz → Duty % → AC V. It went through on
  2026-09-13 **[VERIFIED]**, the new mode showing ~0.3 s after the press into
  Duty % and ~0.6 s after the press into AC V. On a UT61B+ over a CH9329
  the Hz → AC V and Hz → AC mV switches stopped at Duty % with a timeout
  (issue #20, @ChrisTheExpie), which fits the lost read in its capture
  (section 6.1); the capture's other 21 presses all took effect.
- Pressing SELECT while the meter is in Hz or Duty % leaves the Hz/% ring for
  the *other* member of the position's SELECT ring — LPF V on V~, DC mV, DC µA,
  DC mA, DC A — not the junction mode. On the Hz/% position SELECT toggles
  Hz ↔ Duty % like Hz/% does.
- A switch goes through under MIN/MAX. Under HOLD a SELECT switch goes
  through and the press clears HOLD, but a Hz/% press does nothing
  (section 6.3). AUTO is back once the target mode shows. LPF V always
  reports manual range (flag byte 15 bit 2 set), on the 1000V rung (range
  byte 3) on 2026-09-07, and the AUTO button does not change that — a
  property of the meter, not of the switch. The manual's AC V table lists
  LPF on every range [MANUAL]; whether a signal brings another rung is
  [UNVERIFIED]. Entering LPF V
  on open leads reads high at first: on 2026-09-14 three entries opened at
  361.1 V, 164.8 V and 35.5 V with the HV warning lit, the last decaying
  through 5.1 V to 0.0 V over three reads 300 ms apart, with or without HOLD.
- Modes 0x15 (LoZ V), 0x16 and 0x17 (clamp AC A and DC A) are reachable
  from no position of this model, which is why the table above lists none
  of them.

#### UT61D+ / UT161D

| Dial position | SELECT ring | Hz/% ring |
|---|---|---|
| Hz/% | — | Hz, Duty % |
| V≂ | AC V, DC V | AC V, Hz, Duty % |
| mV | DC mV, AC mV | AC mV, Hz, Duty % |
| Ω | Ω, Continuity, Diode, Capacitance | — |
| °C/°F | °C, °F | — |
| LoZ | LoZ V | LoZ V, Hz, Duty % |
| µA | DC µA, AC µA | AC µA, Hz, Duty % |
| mA | DC mA, AC mA | AC mA, Hz, Duty % |
| A | DC A, AC A | AC A, Hz, Duty % |
| NCV | NCV | — |

This model combines AC and DC volts on one position (§2.1) and has no hFE,
no LPF and no AC+DC. On a UT161D (issue #7, CH9329, @Brachyurus, 2026-12-04)
these legs are **[VERIFIED]**, each reached in one press by the driver:
SELECT took Ω → Continuity → Diode → Capacitance, DC V → AC V on V≂, DC → AC
on mV, µA, mA and A, and °C → °F; Hz/% took AC mV → Hz → Duty %. On LoZ the
owner pressed Hz%/USB on the meter: LoZ V → Hz → Duty % (manual printed
p.14). The new mode showed 0.3–0.6 s after a driver's press, 1.3 s for °F.
**[UNVERIFIED]**: the Hz/% rings on V≂, µA, mA, A and the Hz/% position, the
way back to the first member of each ring, and a 0x49 sent on LoZ. No UT61D+
has been connected.

#### UT61B+ / UT161B

| Dial position | SELECT ring | Hz/% ring |
|---|---|---|
| Hz/% | — | Hz, Duty % |
| V~ | — | AC V, Hz, Duty % |
| V⎓ | DC V | — |
| mV | DC mV, AC mV | AC mV, Hz, Duty % |
| Ω/Continuity | Ω, Continuity | — |
| Diode/Capacitance | Diode, Capacitance | — |
| µA | DC µA, AC µA | AC µA, Hz, Duty % |
| mA | DC mA, AC mA | AC mA, Hz, Duty % |
| A | DC A, AC A | AC A, Hz, Duty % |
| NCV | NCV | — |

This model has no AC+DC and no LPF, so its V~ position has no SELECT ring at
all, and it splits the E+'s single Ω position in two. No temperature, no hFE,
no LoZ. Ring contents are **[VERIFIED]** for six legs, each reached in one press by
the driver in the 2026-09-10 capture (issue #19): SELECT took Ω → Continuity,
Diode → Capacitance, and DC → AC on µA, mA and A, and Hz/% took Hz → Duty %
on the Hz/% position. The V~ Hz/% ring is **[VERIFIED]** in the table's order,
AC V → Hz → Duty % → AC V, one press per step (2026-09-14 capture, issue #20).
**[UNVERIFIED]**: the mV position's SELECT leg (DC mV ↔ AC mV), which the
operator pressed rather than the driver, and the other three-member Hz/% rings
(AC mV/AC µA/AC mA/AC A → Hz → Duty %) — the only rings on this model where
order could differ from the table. The checks are in
[verification.md](verification.md#dial-rings) (issue #7).

---

## 4. Flag Byte Differences — [MANUAL + VENDOR]

The flag byte layout is identical across all models. The meter firmware
simply never sets certain flag bits on models that lack the feature.

| Feature | Flag | B+/161B | D+/161D | E+/161E |
|---------|------|:-------:|:-------:|:-------:|
| HOLD | byte 14 bit 1 | Yes | Yes | Yes |
| REL | byte 14 bit 0 | Yes | Yes | Yes |
| MAX | byte 14 bit 3 | Yes | Yes | Yes |
| MIN | byte 14 bit 2 | Yes | Yes | Yes |
| AUTO (inverted) | byte 15 bit 2 | Yes | Yes | Yes |
| HV warning | byte 15 bit 0 | Yes | Yes | Yes |
| Low Battery | byte 15 bit 1 | Yes | Yes | Yes |
| Peak MAX | byte 16 bit 2 | — | **Yes** | **Yes** |
| Peak MIN | byte 16 bit 1 | — | **Yes** | **Yes** |
| AC/DC (set on the AC component of AC+DC) | byte 16 bit 3 | — | — | **Yes** |
| Bar polarity | byte 16 bit 0 | Yes | Yes | Yes |

The protocol deck also names byte 15 bit 3 APO (auto power-off); no
capture from either meter has set it.

A UT61B+ sets the bits the UT61E+ does — [VERIFIED] (issue #19, CH9329,
@ChrisTheExpie): HOLD, REL, MIN and MAX in DC V and HOLD, MIN and MAX in Ω,
the MIN/MAX ring MAX then MIN, AUTO under RANGE and AUTO, and the HV
warning on 236.6 V of mains in AC V.

A UT161D sets them too, and the Peak bits — [VERIFIED] (issue #7, CH9329,
@Brachyurus): HOLD, REL, MIN and MAX wherever §6.2 has the command, AUTO
under RANGE and AUTO, and P-MAX (`30 34 34`) then P-MIN (`30 34 32`) in AC
V, AC mV, AC µA, AC mA and AC A. Its bar reads 30 at OL in Ω.

A UT60BT sends the same bits with no 0x30 prefix — [VERIFIED] (issue #26,
Bluetooth, @lorf): `00 04 00` in manual DC V, `02 00 08` under HOLD in AC V;
its range byte keeps the prefix. HOLD, REL and AUTO follow their buttons. Bit
3 of byte 16 is set in AC V, AC mV, AC µA, AC mA, Hz, Duty % and NCV. The bar
graph bytes and the polarity bit stay 0, at `-1.503` V too.

**Bar graph on the 6,000-count models** — 31 segments by the manual. A
UT61B+ sends the bar in the UT61E+'s bytes and encoding (UT61E+ spec §2.6),
and it tops out at 30 — [VERIFIED] (issue #19, CH9329, @ChrisTheExpie): 30
at O.L in Ω, 4 for −9.33 V on 60V, 5 for 11.72 mV on 60mV, 1 at 4% of
range, which is 31 segments counted 0-30. Never walked against a moving
input [UNVERIFIED].

---

## 5. Range Tables — [MANUAL]

6,000-count models (UT61B+/D+, UT161B/D) and 22,000-count models
(UT61E+, UT161E) have different range tables. The range byte encoding
is the same: 0x30 prefix, mask with `& 0x0F` to get index.

A UT61B+ capture reported 2026-09-09 (issue #19) confirmed that the
6,000-count ladders ascend and that index 0 is the bottom rung in Ω,
capacitance, µA, mA and A — auto-ranging sat there with the leads open or
shorted, and the display's decimal count matches each bottom rung's full
scale. Voltage is the exception, below. A third capture on 2026-09-11 walked
the whole Ω and DC V ladders with RANGE, one rung per press.

### 5.1 DC Voltage

| Range | 6,000-count (B+/D+) | 22,000-count (E+) |
|-------|-------|-------|
| 0 | 60.00 mV (0.01 mV) | 220.00 mV (0.01 mV) |
| 1 | 600.0 mV (0.1 mV) | 2.2000 V (0.1 mV) |
| 2 | 6.000 V (1 mV) | 22.000 V (1 mV) |
| 3 | 60.00 V (10 mV) | 220.00 V (10 mV) |
| 4 | 600.0 V (0.1 V) | 1000.0 V (0.1 V) |
| 5 | 1000 V (1 V) | — |

The *index* column is the manual's own row order, not the wire encoding. On
the UT61E+ the wire indices for DC V are 0=2.2V, 1=22V, 2=220V, 3=1000V —
[VERIFIED] 2026-03-21 and re-walked 2026-09-07 (section 6.1). Its 220 mV
full scale belongs to the separate DC mV mode, not to a DC V range index:
auto-ranging stays in DC V (0x02) even at 100 mV. In DC V, auto-ranging put
1 V on 2.2V, 5 V on 22V and 25 V on 220V (bench supply) [VERIFIED]. AC+DC V
shares the DC V table, all four rungs [VERIFIED] by one RANGE press each on
2026-09-10.

The UT61B+ works the same way. Its wire indices are 0=6V, 1=60V, 2=600V,
3=1000V, all four [VERIFIED] for DC V by the 2026-09-11 RANGE walk, which
loses one decimal per rung (`  0.001`, `   0.00`, `    0.0`, `     0 `). In
AC V, index 0 is [VERIFIED] by the 2026-09-09 capture (`  0.037` with the
screen reading volts), index 2 by 236.6 V of mains on 2026-09-11, and indices
1 and 3 by the 2026-09-14 capture (issue #20), where RANGE walked 1, 2 and 3
with the leads open: `   0.00`, `    0.0`, `     0 `. 60 mV and 600 mV are the
mV modes on their own dial position; rung 0 of both is [VERIFIED] at 60.00
mV full scale (`1.43` in DC mV, `11.72` in AC mV, two decimals each; issue
#19, CH9329, @ChrisTheExpie). Rung 1 is [VERIFIED] in AC mV, up to `  470.9`
in the 2026-09-10 capture, and [DEDUCED] in DC mV. A UT161D has the same
indices — [VERIFIED] (issue #7, CH9329, @Brachyurus): RANGE walked all four
rungs in DC V and in AC V, losing one decimal per rung (`0.016`, `0.00`,
`0.0`, `0` in AC V), and both mV rungs in DC mV and AC mV (`17.79` then
`0.0`). 8.33 V DC auto-ranged onto 60V.

### 5.2 AC Voltage

Same structure as DC voltage. AC bandwidth: 40-500 Hz (B+),
40 Hz-1 kHz (D+), 40 Hz-10 kHz (E+).

On the UT61E+ all four AC V rungs are [VERIFIED] by the 2026-09-07 RANGE
walk: the decimal count runs 4, 3, 2, 1 over indices 0-3 (`0.0647`, `0.395`,
`0.35`, `0.0`), the manual's resolutions for 2.2000 V, 22.000 V, 220.00 V
and 1000.0 V. The top rung is 1000 V in the manual's AC table (printed page
27) for all three models, with no 750 V row. The walk cannot tell rung 3
from a 750.0 V one, which would carry the same 0.1 V; its label is the
manual's.

LoZ ACV ranges (UT61D+ only): 600.0 V at range byte 0 and 1000 V at byte 1 —
[VERIFIED] on a UT161D by one RANGE press (`0.0`, then `0`; issue #7,
CH9329, @Brachyurus).

### 5.3 Resistance

| Range | 6,000-count | 22,000-count |
|-------|-------------|--------------|
| 0 | 600.0 Ω (0.1 Ω) | 220.00 Ω (0.01 Ω) |
| 1 | 6.000 kΩ (1 Ω) | 2.2000 kΩ (0.1 Ω) |
| 2 | 60.00 kΩ (10 Ω) | 22.000 kΩ (1 Ω) |
| 3 | 600.0 kΩ (100 Ω) | 220.00 kΩ (10 Ω) |
| 4 | 6.000 MΩ (1 kΩ) | 2.2000 MΩ (100 Ω) |
| 5 | 60.00 MΩ (10 kΩ) | 22.000 MΩ (1 kΩ) |
| 6 | — | 220.00 MΩ (10 kΩ) |

All six 6,000-count rungs are [VERIFIED] on a UT61B+ by the 2026-09-11 RANGE
walk, each identified by the decimal its overload dump lights (section 5.8),
and on a UT161D the same way (issue #7, CH9329, @Brachyurus).

All seven 22,000-count rungs are [VERIFIED] on our UT61E+ (2026-09-10), one
per RANGE press, each named by the decimal count the meter sent there. An
82 kΩ resistor reads the same on every rung it fits — 80.46 kΩ at 220kΩ,
0.0804 MΩ at 2.2MΩ and 0.08 MΩ at 220MΩ, against 80.45 kΩ on auto — and
overloads the three below it in the three shapes of section 5.8. The body
across the leads read 2.3–3.4 MΩ on the 22MΩ rung (2026-09-07).

The top rungs settle slowly: with the probes shorted, 22MΩ first read
0.081 MΩ and 220MΩ 0.18 MΩ, both falling back over several seconds; across
the 82 kΩ resistor 220MΩ first read 4.38 MΩ, and 220kΩ sent two OL frames
before its reading came into range.

### 5.4 Capacitance

| Range | 6,000-count | 22,000-count |
|-------|-------------|--------------|
| 0 | 60.00 nF (10 pF) | 22.000 nF (1 pF) |
| 1 | 600.0 nF (100 pF) | 220.00 nF (10 pF) |
| 2 | 6.000 µF (1 nF) | 2.2000 µF (100 pF) |
| 3 | 60.00 µF (10 nF) | 22.000 µF (1 nF) |
| 4 | 600.0 µF (100 nF) | 220.00 µF (10 nF) |
| 5 | 6.000 mF (1 µF) | 2.2000 mF (100 nF) |
| 6 | 60.00 mF (10 µF) | 22.000 mF (1 µF) |
| 7 | — | 220.00 mF (10 µF) |

Rung 5 is [VERIFIED] on a UT61B+ at 4.514 mF on 2026-09-11; with rung 0 above,
that leaves 1-4 and 6 unseen on a meter, in the order V2.02's 6,000-count
list, the deck and iDMM2.0's UT61B+ asset all give [VENDOR]. A UT161D sent
rung 0 only, `0.02` with the leads open (issue #7, CH9329, @Brachyurus).
In the 22,000-count column rung 0 is [VERIFIED], with the leads open on our
UT61E+ (2026-09-07) and a UT161E (issue #7, CP2110, @frixit).

A second UT161E sent every range byte from 0x31 to 0x37 (issue #7, CH9329,
@thomschlie, 2026-12-04), and the decimal point it lit follows the table
[VERIFIED]: `  9.040` at 0x33, ` 148.12` at 0x34, ` 1.2663` at 0x35 and
`  23.64` at 0x37, and the overload shapes of section 5.8, `  OL.  ` at 0x31,
` .OL   ` at 0x32 and `  O.L  ` at 0x36. The leads were moving and nothing was
checked on the LCD, so the values, and with them the units, are
[UNVERIFIED].

On the way up to rung 7 the same meter once sent nothing for 11.5 s: five
polls 2 s apart went unanswered, and a frame followed the sixth [VERIFIED].

### 5.5 Current

**µA ranges:**

| Range | 6,000-count | 22,000-count |
|-------|-------------|--------------|
| 0 | 600.0 µA (0.1 µA) | 220.00 µA (0.01 µA) |
| 1 | 6000 µA (1 µA) | 2200.0 µA (0.1 µA) |

**mA ranges:**

| Range | 6,000-count | 22,000-count |
|-------|-------------|--------------|
| 0 | 60.00 mA (10 µA) | 22.000 mA (1 µA) |
| 1 | 600.0 mA (0.1 mA) | 220.00 mA (10 µA) |

**A ranges:**

| Range | UT61B+ | UT61D+ | UT61E+ |
|-------|--------|--------|--------|
| 0 | 6.000 A (1 mA) | 6.000 A (1 mA) [VERIFIED] on a UT161D | [UNVERIFIED] |
| 1 | 10.00 A (10 mA) | 20.00 A (10 mA) [UNVERIFIED] | 20.000 A (1 mA) |

The UT61E+ manual prints one A range, and the captures show range 1 — the
only byte the protocol deck's UT61E+ table gives (as "10A"); byte 0 has not
been seen. No source gives the UT61E+ a 20A rung at byte 0: V2.02's
22,000-count list has 2 A there (and 22 A at byte 1), the deck nothing, and
iDMM2.0's UT61E+ asset lists its A rows at byte 1 only [VENDOR]. The UT61D+
order follows the UT61B+'s, which issue #19 verified; V2.02's 6,000-count
list, the deck's joint UT61B+/UT61D+ table and iDMM2.0's UT61D+ asset all
put 6A at byte 0. The sources split on byte 1: 10A in V2.02's 6,000-count
list and the deck, both shared by the two models; 20A in the manual and in
iDMM2.0's per-model UT61D+ asset, whose UT61B+ asset has 10A. A UT161D sent
both bytes in DC A and AC A, `0.000` at byte 0 and `0.00` at byte 1 after
one RANGE press (issue #7, CH9329, @Brachyurus): three decimals fit 6.000 A,
and two fit 10.00 A as well as 20.00 A, so byte 1's full scale stays
[UNVERIFIED]. RANGE reached both rungs of its µA and mA ladders too
[VERIFIED].

[VERIFIED] values: in DC µA our UT61E+ read 59 µA through 56 kΩ where a
PPK2 read about 61 µA, and in DC mA it auto-ranged 10 mA onto 22mA and
100 mA onto 220mA (bench supply). No AC current value has been checked. A UT61B+ reached both rungs of µA, mA and A, RANGE driving each of
its six current ladders to both (2026-09-10, issue #19, CH9329,
@ChrisTheExpie).

### 5.6 Temperature (UT61D+ / UT161D only) — [MANUAL]

| Range | Resolution | Accuracy |
|-------|-----------|----------|
| -40 to 0 °C | 0.1 °C | ±(1.0%+3 °C) |
| 0 to 300 °C | 0.1 °C | ±(1.0%+2 °C) |
| 300 to 1000 °C | 1 °C | ±(1.0%+3 °C) |
| -40 to 32 °F | 0.2 °F | ±(1.0%+6 °F) |
| 32 to 572 °F | 0.2 °F | ±(1.0%+4 °F) |
| 572 to 1832 °F | 2 °F | ±(1.0%+6 °F) |

K-type thermocouple only. Uses mode bytes 0x0A (°C) and 0x0B (°F), each
with two range bytes in the protocol deck [VENDOR-DOC], V2.02's lists and
iDMM2.0's UT61D+ asset [VENDOR]: 0 for -40~300 °C (-40~572 °F) and 1 for
300~1000 °C (572~1832 °F), the split where the resolution changes.

[VERIFIED] on a UT161D with a K-type thermocouple at room temperature (issue
#7, CH9329, @Brachyurus): the field carries the number alone, right-aligned
as any other reading, `   19.7` at byte 0 and `    20 ` at byte 1 after one
RANGE press, `   68.0` and `    68 ` in °F. With no reading it sent
`   OL  ` at °F byte 1, auto-ranged there, with no decimal point.

### 5.7 Other Modes

Except on NCV, the manual gives one figure for all models:
- **Continuity**: 0.1 Ω resolution, beep < 50 Ω, no range printed (printed
  page 30). The UT61E+ and UT161E send one digit more, `   0.13`; the UT61B+
  and UT161D send 0.1 Ω, `    0.1` and `  125.5` [VERIFIED]
- **Diode**: ~3 V open circuit, 0.001 V resolution. The UT61E+ and UT161E
  send four decimals, ` 0.1968`; the UT61B+ sends three, `  0.516`
  [VERIFIED]. A UT60BT sends three, `  0.580`, at range byte 1, at OL too;
  for a frame or two after SELECT from Ω, the byte is still the Ω range's
  [VERIFIED] (issue #26, Bluetooth, @lorf)
- **Duty cycle**: 0.1%-99.9%, 0.1% resolution
- **NCV** (0x14): no rungs in the manual or the deck. V2.02 lists it at
  range bytes 0 and 1, with no unit, in both lists [VENDOR]; what byte 1
  stands for is [UNVERIFIED]: the UT61E+, UT161E and UT61B+ NCV frames
  captured, the B+'s at level 4 included, and a UT161D's all carry
  byte 0. The UT60BT's manual calls its two sensitivities `HFLo` and
  `HFHi` (§IX.10; Figure 5 draws `HFLo`), and `EFLo` and `EFHi` in §II
  [MANUAL]. It sends `  EFLO ` for the first, then `     - `
  and `    -- ` near a wire [VERIFIED] (issue #26, Bluetooth, @lorf). SELECT
  takes it to the second, `EFHI` on the LCD [VERIFIED] (same report); no
  frame of it was captured.

---

### 5.8 Overload display — [VERIFIED] (UT61E+ and UT61B+)

The 7-character display field is a segment dump, not a formatted number: the
meter lights the decimal point belonging to the rung it is on and writes `O`
and `L` into the digit slots either side of it. Where the range has a decimal
point, overload therefore reaches the wire in three shapes, and which one
depends on the range rather than the model:

| UT61E+ | UT61B+ | Seen on |
|--------|--------|---------|
| ` .OL   ` | `  .OL  ` | E+ Ω 2.2kΩ and 2.2MΩ, E+ diode, B+ diode, B+ Ω 6kΩ and 6MΩ |
| `  O.L  ` | `   O.L ` | E+ Ω 22kΩ and 22MΩ, B+ Ω 60kΩ and 60MΩ |
| `  OL.  ` | `   OL. ` | E+ Ω 220Ω, 220kΩ and 220MΩ, E+ DC mV 220mV, E+ continuity, B+ Ω 600Ω and 600kΩ, B+ continuity, B+ AC mV 600mV |

The 6,000-count models send each shape one slot to the right of the
22,000-count ones: the UT61B+ and UT161D as in the second column, the UT61E+
and UT161E as in the first.

All three UT61B+ reports agree with each other and all five of our UT61E+
captures show the same pattern; the 2026-09-11 Ω walk showed all three shapes
on one meter in one run, as the E+'s 82 kΩ run did. The point's place in the
OL string is not fixed.

The point's position is also a second reading of the range byte: the B+'s
`   O.L ` in Ω sits where a 60.00 MΩ rung puts its decimal, which is range
byte 5, exactly as section 9 has it. A UT161D's six Ω rungs show the same
three shapes in the same order (issue #7, CH9329, @Brachyurus), and so do a
UT60BT's (issue #26, Bluetooth, @lorf), whose °C reads `   OL  ` with no
thermocouple.

**Blank display** — [VERIFIED] on a UT161D (issue #7, CH9329, @Brachyurus):
while it has nothing to show the meter sends `  ---- `, four dashes in slots
2-5, under whatever mode byte the frame carries: briefly after a dial turn,
on entering Peak and on leaving it, 31 frames in one run and in NCV too. No
NCV level reaches slot 2: our UT61E+ and a UT61B+ send `     - `, `    -- `
and, on the E+, `   --- ` for levels 1 to 3, and the UT61B+ `   ----` for
level 4 (§3). One such frame, the first after the dial reached LoZ and
2.4 s after the last reply, was
`00 00 20 20 2D 2D 2D 2D 20 00 00 30 30 30`: a zero mode byte and a range
byte without its 0x30 prefix.

A UT61E+ blanks with five dashes, ` ----- `, slots 1-5 — [VERIFIED] on ours
(CP2110, `ut61eplus-verify4.yaml` and `ut61eplus-verify5.yaml`). In each run
the first reading after Peak was pressed in AC A was
`11 31 20 2D 2D 2D 2D 2D 20 00 00 30 34 30`, and the next, 0.9 s later, had
digits and the P-MAX bit. No UT61B+ or UT161E capture holds a blank frame.

### 5.9 Frequency — [VENDOR-DOC]

The manual gives only a span (10.00 Hz–10.00 MHz on the 6,000-count
models, 10 Hz–220 MHz on the UT61E+); the protocol deck gives the rungs:

| Range | UT61B+/UT61D+ | UT61E+ |
|-------|---------------|--------|
| 0 | 99.99 Hz | 22 Hz |
| 1 | 999.9 Hz | 220 Hz |
| 2 | 9.999 kHz | 2.2 kHz |
| 3 | 99.99 kHz | 22 kHz |
| 4 | 999.9 kHz | 220 kHz |
| 5 | 9.999 MHz | 2.2 MHz |
| 6 | — | 22 MHz |
| 7 | — | 220 MHz |

The 6,000-count ladder counts to 9,999, and its top rung (9.999 MHz) stops
short of the manual's 10.00 MHz. Rung 0 fits both UT61B+ Hz/%-position
frames (`0.00`, `49.98`) and the UT61E+'s (`0.00`). Rung 1 is 220 Hz on the
22,000-count models [VERIFIED]: `49.9` on our UT61E+ (2026-10-08) and `50.0`
on a UT161E (issue #7), one decimal each. No other rung has been seen on a
meter. From the UT61B+'s V~ position the same index 0 came with `0.0`, one
decimal, on 2026-09-09; the manual's AC remarks give the 6,000-count models
0.1 Hz resolution on the AC positions, which fits, and whether the range
byte leaves 0 there above 99.99 Hz is [UNVERIFIED]. A UT161D does the same
(issue #7, CH9329, @Brachyurus): index 0 with one decimal from AC mV (`1.4`)
and from LoZ (`0.0`), and with two (`0.00`, `49.98`) in a step its owner
added, whose dial position the report does not name.

### 5.10 Digits kept while ranging — [VERIFIED] (UT61E+ and UT161E)

On its way down through the ranges the meter can go on sending the digits it
had, with each new range's byte. A UT161E whose leads had just been shorted in
Ω sent ` 14.264` at `0x35` (22MΩ), then the same seven characters at `0x34`,
`0x33`, `0x32` and `0x31`, about 107 ms each, before ` 142.90` at `0x30`
(issue #7, CP2110, @frixit). Our UT61E+ did the same within half a second in
Ω; in capacitance a UT161E took up to 2.9 s from the first wrong range to
the last, on one range for 0.36-0.96 s (issue #7, CH9329, @thomschlie).

- No flag marks these frames. The digits belong to the range they first came
  with: read against the later ones, 14.264 MΩ becomes 14.264 kΩ.
- The decimal point does not tell them apart: some fit the new range's.
- HOLD pressed on the way freezes the digits while the range byte goes on
  changing, so the wrong pair stays until HOLD is released (our UT61E+).
- No UT61B+ or UT161D capture holds such a walk across a unit.

## 6. Commands — [VENDOR]

All models accept the same command set (same `CustomDmm.dll`), and every
byte below is in the protocol deck's command table [VENDOR-DOC]; the deck's
clamp-only commands are listed in the UT61E+ spec §2.3. Some commands have
no effect on models lacking the corresponding feature:

| Command | Byte | B+/161B | D+/161D | E+/161E |
|---------|------|:-------:|:-------:|:-------:|
| GetMeasurement | 0x5E | Yes | Yes | Yes |
| Hold | 0x4A | Yes | Yes | Yes |
| Range | 0x46 | Yes | Yes | Yes |
| Auto | 0x47 | [VERIFIED]* | [VERIFIED]‡ | Yes (§6.1) |
| Rel | 0x48 | [VERIFIED]* | [VERIFIED]‡ | [VERIFIED]† |
| MinMax | 0x41 | [VERIFIED]* | [VERIFIED]‡ | [VERIFIED]† |
| ExitMinMax | 0x42 | [VERIFIED]* | [VERIFIED]‡ | [VERIFIED]† |
| Select | 0x4C | [VERIFIED] (§3.1) | [VERIFIED]‡ | [VERIFIED] (§3.1) |
| Select2 | 0x49 | [VERIFIED] (§3.1) | [VERIFIED]‡ | [VERIFIED] (§3.1) |
| Light | 0x4B | [DEDUCED] | [DEDUCED] | [VERIFIED]† |
| PeakMinMax | 0x4D | No effect | [VERIFIED]‡ | [VERIFIED]† |
| ExitPeak | 0x4E | No effect | [VERIFIED]‡ | [VERIFIED]† |
| GetName | 0x5F | [VERIFIED]* | [VERIFIED]‡ | [VERIFIED]† |

\* UT61B+ capture, 2026-09-09 (issue #19): each command moved the flag the
tool expected on the next frame, and GetName answered `UT61B+`. Hold and
Range were already [VENDOR]-confirmed and behaved the same way there, and
MinMax walked MAX then MIN, as on the E+.

‡ UT161D capture, 2026-12-04 (issue #7, CH9329, @Brachyurus): each command
moved its flag, range byte or mode, Hold and Range too, MinMax walked MAX
then MIN, and GetName answered `UT161D`. Every press was acked with `FF 00`
28–152 ms later.

† Our UT61E+, the UT61E+ spec §2.3 table. It beeps on every GetName
(2026-09-11).

The UT61B+'s "No effect" on 0x4D and 0x4E is the manual's, which gives it
no Peak; whether the meter ignores the byte or answers with an error is
[UNVERIFIED].

"Yes" in this table means the model has the command at all. Which *modes*
accept it is section 6.2 — several accept it nowhere useful.

### 6.1 Range and Auto semantics — [VERIFIED] (UT61E+, 2026-09-07)

Walked on our UT61E+ with `dmm-cli set range`, which presses the command and
re-reads the range byte (leads open and with 1.5 V DC applied, V⎓ and V~ dial
positions):

- **Range (0x46)** steps the ladder. From auto-range the first press engages
  *manual* ranging on the rung the meter is already showing — it does not
  step — and every press after that moves exactly one rung up. The top rung
  wraps to the bottom (DC V: 2.2V → 22V → 220V → 1000V → 2.2V). The mode
  byte never changed under a press, so 0x46 does not touch the function.
  With 1.5 V DC applied the walk read 1.5023 V (2.2V), 1.502 V (22V),
  1.51 V (220V) and 1.5 V (1000V): the resolution follows the rung. The
  2026-03-21 notes add that a press skips rungs the reading on screen
  would overflow [UNVERIFIED].
- **Auto (0x47)** puts the meter back in auto-range from any manual rung,
  in one command.
- A manual rung holds over OL: a UT61B+ set to 600Ω by its own RANGE
  button sent five identical frames there with the leads open (issue #19,
  CH9329, @ChrisTheExpie), and our UT61E+ held 220Ω across an 82 kΩ
  resistor.
- The meter answers each command with a 2-byte `FF 00` ack frame, and its
  first measurement frame after a press may still carry the pre-press state:
  a reader that presses again on seeing the old value will overshoot. The
  ack comes 39–415 ms after a press on our UT61E+, and 216–217 ms on a
  UT61B+ in Hz with the leads open (issue #20, CH9329, @ChrisTheExpie),
  where one poll sent 14 ms before a late ack was never answered. Every
  other poll sent ahead of its ack was answered, on both meters, and the
  bytes cannot say whether the meter or the CH9329 dropped the lost one.
- A capture of 2026-07-29 read six presses as indices 0, 2, 0, 0, 0, 0,
  the mode byte flipping DC V ↔ AC+DC V at presses 4 and 6: it took frames
  sent before each press landed. Whatever flipped the mode there, the walk
  above never saw 0x46 do it.
- Modes whose range is fixed ignore 0x46 entirely — on the E+ that is DC mV
  and AC mV (section 9), where neither the range byte nor the AUTO
  annunciator moves. A UT161D's two-rung mV ladders step (issue #7, CH9329,
  @Brachyurus).

**MIN/MAX and Peak rings — [VERIFIED]** on the same meter: MinMax (0x41)
walks off → MAX → MIN, one press per step; the ring never comes back to off
(2-state cycle, section 4 notes and 2026-03-21 device testing), so
ExitMinMax (0x42) is what leaves. MIN/MAX locks the range, as recording
does, and ExitMinMax leaves it locked: a 2026-09-10 `ohm_ranges` capture on
our UT61E+ entered MIN/MAX on auto and ended manually ranged. PeakMinMax
(0x4D) walks P-MAX → P-MIN the same way in AC V, AC mV, AC µA, AC mA and AC
A, and ExitPeak (0x4E) leaves. A UT161E (issue #7) and a UT161D (issue #7,
CH9329, @Brachyurus) take both in the same five modes.
Hold (0x4A) and Rel (0x48) each toggle on one press.

One UT161E sometimes changes function after one of these keys, as if SELECT
had been pressed too (issue #7, CH9329, @thomschlie): 6 of 229 keys were
followed, up to 1.4 s later, by the other mode of the dial's SELECT ring.
Four followed MIN/MAX, one HOLD and one REL, and in four the key's own flag
showed first: in AC mV, MIN came up, then the next reply took 773 ms and read
DC mV. The cause is unknown. 927 such keys in the captures of another UT161E,
a UT161D, a UT61B+ and our UT61E+ show none; the 2026-07-29 presses above are
the only other sighting.

### 6.2 Which modes take which command — [VERIFIED] (UT61E+ and UT61B+)

The command table above is per model. It is also per *mode*: a press in the
wrong mode is accepted on the wire and changes nothing on screen. Section 6
used to say the vendor command matrix listed no mode restriction on 0x4A,
0x48 or 0x41; two meters have since contradicted that, refusing the same
commands in the same modes — a UT61E+ over CP2110 (2026-09-07,
`ut61eplus-verify4.yaml`) and a UT61B+ over CH9329 (2026-09-10, issue #19).
Each row below is a press whose flag did not move on the next frame. The
manual (§VII) gives each button one line and no list of functions, so the
meters are the only record.

| Mode | Hold 0x4A | Rel 0x48 | MinMax 0x41 | Range 0x46 |
|------|:---------:|:--------:|:-----------:|:----------:|
| Continuity (0x07) | Yes | **No effect** | **No effect** | fixed range |
| Diode (0x08) | Yes | **No effect** | **No effect** | fixed range |
| Capacitance (0x09) | Yes | Yes | **No effect** | **No effect** |
| Hz (0x04) | Yes | **No effect** | **No effect** | **No effect** |
| Duty % (0x05) | Yes | **No effect** | **No effect** | fixed range |
| NCV (0x14) | **No effect** | **No effect** | **No effect** | no table |
| AC+DC V (0x19) | Yes | **No effect** | Yes | Yes |
| °C, °F (0x0A, 0x0B) | Yes | **No effect** | Yes | Yes |
| LoZ V (0x15) | Yes | **No effect** | Yes | Yes |
| Every other mode | Yes | Yes | Yes | Yes (section 6.1) |

"Fixed range" means the mode has one rung, so there is nothing for 0x46 to
step; "No effect" in that column means the mode has several rungs and the
button still does not move between them — auto-ranging is the only way there.

**A refusal of Rel only counts when a real reading was on screen.** The meter
refuses Rel whenever the display shows OL, whatever the mode: `dcmv/rel:on`
was refused over OL in the 2026-03 run and taken in all three later runs where
DC mV had a value. Hold and MinMax are not affected — diode's Hold frames
carry the flag over OL, and `dcmv/minmax` was taken twice over OL.

**Diode** refused both Rel and MinMax on both meters, each asked with a diode
fitted — the only evidence there not confounded by OL, since open leads in
that mode read OL. Our UT61E+ on 2026-09-10 with a Schottky forward-biased at
0.1968 V, and a UT61B+ on 2026-09-11 at 0.515 V (issue #19), where Hold was
taken in the same step. MinMax was settled first: the UT61B+ had already
refused it five times and OL is no confound for that button.

**AC+DC V** refused Rel on all three runs that reached it — 2026-09-07 twice
at 0.07 V and 0.08 V, and 2026-09-10 again — which is every meter that has
the mode, the UT61B+ having no such dial position. Hold and MinMax both work
there, so it is Rel specifically: `acdcv/minmax:min` read 0.0652 V back with
the MIN flag set.

**A UT60BT** took Hold in every mode it was sent in: Ω, continuity, diode,
capacitance, DC V, AC V, Hz, Duty %, µA, mA, °C and °F, and Rel in DC V, AC V,
capacitance, µA and mA (issue #26, Bluetooth, @lorf). Rel leaves auto range in
all of them but capacitance; µA has the one range.

**Temperature and LoZ V** refused Rel on a UT161D (issue #7, CH9329,
@Brachyurus, 2026-12-04), the one meter with either asked so far: the flag
stayed off over 19.9 °C, 68.0 °F and 0.0 V of LoZ, each press acked, where
Hold and MinMax were taken in the same steps and Rel was taken over 0.000 V
of DC V.

The rows in bold are the ones the code acts on (`HOLD_DEAD`, `REL_DEAD`,
`MINMAX_DEAD` in `ut61eplus/mod.rs`, `FAMILY_FIXED_RANGE_MODES` in
`tables/mod.rs`); the rest stay offered. The UT161D took every press it
was sent outside those rows and the two above; the presses the rows rule
out were not sent to it. The UT61D+ and UT161B are [DEDUCED] to match:
section 1 establishes that all six run the same command code.

### 6.3 Commands under HOLD — [VERIFIED] (UT61E+, 2026-09-14)

Our UT61E+ over CP2110, leads open: `dmm-cli set hold on`, one raw
`dmm-cli command` press, then `debug` frames read back and the LCD watched.

| Command | Pressed from | Under HOLD |
|---------|--------------|------------|
| Select 0x4C | AC V, Hz | Switches (to LPF V) and clears HOLD |
| Select2 0x49 | AC V, Hz | **No effect** — the meter beeps, HOLD stays lit |
| Range 0x46 | DC V and AC V on auto | Goes manual on the rung showing and clears HOLD |
| Auto 0x47 | DC V and AC V on a manual rung | Back to auto and clears HOLD |
| Rel 0x48 | AC V | **No effect** — HOLD stays lit |

- **An ignored press is dropped, not deferred**: after HOLD was released the
  meter stayed in Hz for the next five frames over 2.5 s, and REL was still
  off.
- The front-panel SELECT and Hz/% buttons behave the same way by hand.
- A UT61B+ drops Hz/% under HOLD too. In Hz on the V~ position (issue #20
  capture, 2026-09-14) a 0x49 was acked and the following frames stayed in Hz
  with HOLD lit, and the owner found the buttons ignored by hand. Section 3.1
  gives that position a Hz/% ring and no SELECT ring. Range and Auto under
  HOLD are unasked on the B+.

### 6.4 Start order over Bluetooth — [VENDOR]

UNI-T's iDMM2.0 app opens every Bluetooth link to the family the same way:
Get Name (0x5F), then, once the name frame is back, 0x5D once. It never
polls with 0x5E. That holds for the UT60BT and UT202BT and for the UT61+ and
UT161 behind a UT-D07B.

- **A UT60BT ignores 0x5D until it has answered 0x5F** — [COMMUNITY], a live
  capture (UT61E+ spec §7). In that order an idle one starts: silent until the
  name frame, then readings after a single 0x5D, no 0x5E sent — [VERIFIED]
  (issue #26, Bluetooth, @lorf). 0x5D alone is [UNVERIFIED] here.
- **A UT60BT answers 0x5F with the name frame alone**, no ack before it:
  `AB CD 08 55 54 36 30 42 54 03 25`, `UT60BT` — [VERIFIED] (issue #26,
  Bluetooth, @lorf).
- **Behind a UT-D07B the order does not matter** — [VERIFIED] on our UT61E+:
  0x5D alone starts the readings, the adapter acting on it itself
  (`../ut-d07b/reverse-engineered-protocol.md` §3).
- **A UT60BT answers the 0x5E poll all the same**, one frame per request —
  [COMMUNITY] (§10).
- **The app also takes a name frame whose length byte is one short**: 12
  bytes with length byte 8, where seven characters and the checksum make 9.
  It reads the seven characters as the name and checks no checksum. Which
  meter sends it is [UNVERIFIED]; `UT202BT` has seven characters.

### 6.5 UT60BT and UT202BT buttons — [VENDOR]

The bytes iDMM2.0's button pages send to the two meters, and no others; the
button names are the manuals'. What each does on the meter is [UNVERIFIED],
save the four below the table.

| Byte | UT60BT | UT202BT |
|------|--------|---------|
| 0x31 | — | A~ (yellow), short press |
| 0x32 | — | A~, long press (inrush) |
| 0x33 | — | V~ (red) |
| 0x35 | — | Ω (blue) |
| 0x36 | — | NCV/PEAK, short press |
| 0x37 | — | NCV/PEAK, long press (peak capture) |
| 0x46 | RANGE | RANGE |
| 0x47 | RANGE, long press (auto) | — |
| 0x48 | REL | — |
| 0x4A | HOLD | HOLD |
| 0x4C | SELECT | — |

On a UT60BT 0x46, 0x47, 0x48 and 0x4A do what the table says, and the meter
answers each with the family's `FF 00` ack, 93 presses of 93 — [VERIFIED]
(issue #26, Bluetooth, @lorf). Its own SELECT button steps the Ω position from
continuity to Ω, diode, capacitance and round again, and the mV position from
DC mV to AC mV.

0x31-0x37 are in neither the protocol deck nor Software V2.02. The app
disables MAX/MIN on the UT60BT, which has no such button. Community clients
send further bytes to a UT60BT (§10).

On the UT202BT a short press of RANGE switches between auto and manual range
and between manual ranges, by its manual (P8/13) [MANUAL]; whether 0x46 does
the same is [UNVERIFIED]. The manual has no REL key (P8/13), and gives peak
capture to AC V and AC A only at their top range, with no decimal shown
(P8/14, P11/20) [MANUAL].

---

## 7. What Requires Real Device Verification

The open checks are in [verification.md](verification.md); what real meters
have confirmed is tagged [VERIFIED] where sections 3-6 and 9 state it.

---

## 8. Summary of Confidence Levels

| Aspect | Status | Source |
|--------|--------|--------|
| Identical protocol across all 6 models | **VENDOR** | No model conditionals in framing or commands; the model name picks one of two range lists (§3) |
| UT161 = UT61+ (binary-identical software) | **VENDOR** | 67/69 files match |
| UT161E frames = UT61E+ frames | **VERIFIED** | Issue #7 captures, 20 modes; one AC+DC V range byte differed on one unit (§2.2) |
| Shared VID/PID/baud/framing | **VENDOR** | Shared CP2110.dll |
| Shared command set | **VENDOR** | Shared CustomDmm.dll |
| 6,000 vs 22,000 count displays | **MANUAL** | UT61+ Series manual |
| 31 vs 46 bar graph segments | **MANUAL** | UT61+ Series manual |
| Mode availability per model | **MANUAL** | Function dial tables |
| Range tables per count type | **MANUAL** | Specifications pages |
| Modes 0x16, 0x17 | **VENDOR** FREQ, Duty Cycle; **VENDOR-DOC** clamp AC A, DC A | V2.02 table builder; deck and iDMM2.0 (UT61E+ spec §2.5) |
| LoZ mode byte sent by UT61D+ | **VERIFIED** on a UT161D (0x15) | Issue #7 capture (§3); no UT61D+ capture |
| Temperature mode bytes (0x0A, 0x0B) and range bytes | **VERIFIED** on a UT161D | Issue #7 capture (§5.6) |
| Range index → full-scale mapping | **DEDUCED** (E+ V, AC+DC V and Ω, B+ Ω, DC V and AC V **VERIFIED**) | Ascending order; the ladders walked with RANGE on the device (section 5), the rest pinned between measured rungs or assumed |
| Commands beyond 0x5E/0x4A/0x46 | **VENDOR** (all but 0x5F), **VENDOR-DOC** | Protocol deck; per-model effects in §6 |

---

## 9. Per-Range Full-Scale Limits

**MANUAL** — transcribed from the UT61+ Series specification tables
(`references/ut61eplus/ut61e_manual.pdf`, "IX. Specifications", 2. Electrical
Specifications). The Hz rungs and the UT61D+ temperature split are the
protocol deck's (§5.9, §5.6) [VENDOR-DOC]. Which range *index* maps to which
row is [DEDUCED] except where section 5 says otherwise.

Columns: `Table` is the range table name in the source file; `Modes` lists
the `Mode` variants that share it (derived modes reuse their base mode's
table); `Idx` is the range byte (`payload[1] & 0x0F`); `Full scale (−)` of
`—` means the quantity has no negative range, `0` means the lower limit is
zero (duty cycle, diode, hFE).

### UT61E+ (22,000 counts)

Source: `ut61e_plus.rs` (51 ranges).

| Table | Modes | Idx | Label | Unit | Full scale (+) | Full scale (−) |
|---|---|---|---|---|---|---|
| `dc_v` | DcV, AcDcV, LpfV, LozV | 0 | 2.2V | V | 2.2 | -2.2 |
| `dc_v` | DcV, AcDcV, LpfV, LozV | 1 | 22V | V | 22 | -22 |
| `dc_v` | DcV, AcDcV, LpfV, LozV | 2 | 220V | V | 220 | -220 |
| `dc_v` | DcV, AcDcV, LpfV, LozV | 3 | 1000V | V | 1000 | -1000 |
| `ac_v` | AcV | 0 | 2.2V | V | 2.2 | -2.2 |
| `ac_v` | AcV | 1 | 22V | V | 22 | -22 |
| `ac_v` | AcV | 2 | 220V | V | 220 | -220 |
| `ac_v` | AcV | 3 | 1000V | V | 1000 | -1000 |
| `dc_mv` | DcMv | 0 | 220mV | mV | 220 | -220 |
| `ac_mv` | AcMv | 0 | 220mV | mV | 220 | -220 |
| `ohm` | Ohm | 0 | 220Ω | Ω | 220 | — |
| `ohm` | Ohm | 1 | 2.2kΩ | kΩ | 2.2 | — |
| `ohm` | Ohm | 2 | 22kΩ | kΩ | 22 | — |
| `ohm` | Ohm | 3 | 220kΩ | kΩ | 220 | — |
| `ohm` | Ohm | 4 | 2.2MΩ | MΩ | 2.2 | — |
| `ohm` | Ohm | 5 | 22MΩ | MΩ | 22 | — |
| `ohm` | Ohm | 6 | 220MΩ | MΩ | 220 | — |
| `capacitance` | Capacitance | 0 | 22nF | nF | 22 | — |
| `capacitance` | Capacitance | 1 | 220nF | nF | 220 | — |
| `capacitance` | Capacitance | 2 | 2.2µF | µF | 2.2 | — |
| `capacitance` | Capacitance | 3 | 22µF | µF | 22 | — |
| `capacitance` | Capacitance | 4 | 220µF | µF | 220 | — |
| `capacitance` | Capacitance | 5 | 2.2mF | mF | 2.2 | — |
| `capacitance` | Capacitance | 6 | 22mF | mF | 22 | — |
| `capacitance` | Capacitance | 7 | 220mF | mF | 220 | — |
| `hz` | Hz | 0 | 22Hz | Hz | 22 | — |
| `hz` | Hz | 1 | 220Hz | Hz | 220 | — |
| `hz` | Hz | 2 | 2.2kHz | kHz | 2.2 | — |
| `hz` | Hz | 3 | 22kHz | kHz | 22 | — |
| `hz` | Hz | 4 | 220kHz | kHz | 220 | — |
| `hz` | Hz | 5 | 2.2MHz | MHz | 2.2 | — |
| `hz` | Hz | 6 | 22MHz | MHz | 22 | — |
| `hz` | Hz | 7 | 220MHz | MHz | 220 | — |
| `duty_cycle` | DutyCycle | 0 | Duty | % | 100 | 0 |
| `temp_c` | TempC | 0 | Temp | °C | 1200 | -40 |
| `temp_f` | TempF | 0 | Temp | °F | 2192 | -40 |
| `diode` | Diode | 0 | Diode | V | 2.2 | 0 |
| `continuity` | Continuity | 0 | Cont | Ω | 220 | — |
| `dc_ua` | DcUa | 0 | 220µA | µA | 220 | -220 |
| `dc_ua` | DcUa | 1 | 2200µA | µA | 2200 | -2200 |
| `ac_ua` | AcUa | 0 | 220µA | µA | 220 | -220 |
| `ac_ua` | AcUa | 1 | 2200µA | µA | 2200 | -2200 |
| `dc_ma` | DcMa | 0 | 22mA | mA | 22 | -22 |
| `dc_ma` | DcMa | 1 | 220mA | mA | 220 | -220 |
| `ac_ma` | AcMa | 0 | 22mA | mA | 22 | -22 |
| `ac_ma` | AcMa | 1 | 220mA | mA | 220 | -220 |
| `dc_a` | DcA | 0 | 20A | A | [UNVERIFIED] | [UNVERIFIED] |
| `dc_a` | DcA | 1 | 20A | A | 20 | -20 |
| `ac_a` | AcA | 0 | 20A | A | [UNVERIFIED] | [UNVERIFIED] |
| `ac_a` | AcA | 1 | 20A | A | 20 | -20 |
| `hfe` | Hfe | 0 | 1000β | β | 1000 | 0 |

On the UT61E+ the mV dial is fixed-range in **both** of its modes — DC mV
[VERIFIED] 2026-03-21, AC mV [VERIFIED] 2026-09-07 (three RANGE presses moved
neither the range byte nor the AUTO annunciator). Only index 0 (220mV) has
ever been seen there, and the protocol deck's UT61E+ table has that rung
alone.

Index 0 of `dc_a`/`ac_a` has not been seen on the UT61E+, and no source
gives it 20A (§5.5).

`temp_c`/`temp_f` follow no source [UNVERIFIED]: the UT61E+ has no
temperature function, V2.02 and iDMM2.0's UT61E+ asset give °C and °F the
UT61D+'s two rungs each, the deck has no temperature column for the E+,
and the 1200 and 2192 bounds appear in none of them. The `hfe` label is the
manual's alone (1000β): V2.02's hFE row carries 6000 with no unit, the
figure it gives hFE, Live and NCV alike, and iDMM2.0's asset has no hFE
row.

### UT61B+ (6,000 counts)

Source: `ut61b_plus.rs` (46 ranges).

| Table | Modes | Idx | Label | Unit | Full scale (+) | Full scale (−) |
|---|---|---|---|---|---|---|
| `dc_v` | DcV | 0 | 6V | V | 6 | -6 |
| `dc_v` | DcV | 1 | 60V | V | 60 | -60 |
| `dc_v` | DcV | 2 | 600V | V | 600 | -600 |
| `dc_v` | DcV | 3 | 1000V | V | 1000 | -1000 |
| `ac_v` | AcV | 0 | 6V | V | 6 | -6 |
| `ac_v` | AcV | 1 | 60V | V | 60 | -60 |
| `ac_v` | AcV | 2 | 600V | V | 600 | -600 |
| `ac_v` | AcV | 3 | 1000V | V | 1000 | -1000 |
| `dc_mv` | DcMv | 0 | 60mV | mV | 60 | -60 |
| `dc_mv` | DcMv | 1 | 600mV | mV | 600 | -600 |
| `ac_mv` | AcMv | 0 | 60mV | mV | 60 | -60 |
| `ac_mv` | AcMv | 1 | 600mV | mV | 600 | -600 |
| `ohm` | Ohm | 0 | 600Ω | Ω | 600 | — |
| `ohm` | Ohm | 1 | 6kΩ | kΩ | 6 | — |
| `ohm` | Ohm | 2 | 60kΩ | kΩ | 60 | — |
| `ohm` | Ohm | 3 | 600kΩ | kΩ | 600 | — |
| `ohm` | Ohm | 4 | 6MΩ | MΩ | 6 | — |
| `ohm` | Ohm | 5 | 60MΩ | MΩ | 60 | — |
| `capacitance` | Capacitance | 0 | 60nF | nF | 60 | — |
| `capacitance` | Capacitance | 1 | 600nF | nF | 600 | — |
| `capacitance` | Capacitance | 2 | 6µF | µF | 6 | — |
| `capacitance` | Capacitance | 3 | 60µF | µF | 60 | — |
| `capacitance` | Capacitance | 4 | 600µF | µF | 600 | — |
| `capacitance` | Capacitance | 5 | 6mF | mF | 6 | — |
| `capacitance` | Capacitance | 6 | 60mF | mF | 60 | — |
| `hz` | Hz | 0 | 99.99Hz | Hz | 99.99 | — |
| `hz` | Hz | 1 | 999.9Hz | Hz | 999.9 | — |
| `hz` | Hz | 2 | 9.999kHz | kHz | 9.999 | — |
| `hz` | Hz | 3 | 99.99kHz | kHz | 99.99 | — |
| `hz` | Hz | 4 | 999.9kHz | kHz | 999.9 | — |
| `hz` | Hz | 5 | 9.999MHz | MHz | 9.999 | — |
| `duty_cycle` | DutyCycle | 0 | Duty | % | 100 | 0 |
| `diode` | Diode | 0 | Diode | V | 3 | 0 |
| `continuity` | Continuity | 0 | Cont | Ω | 600 | — |
| `dc_ua` | DcUa | 0 | 600µA | µA | 600 | -600 |
| `dc_ua` | DcUa | 1 | 6000µA | µA | 6000 | -6000 |
| `ac_ua` | AcUa | 0 | 600µA | µA | 600 | -600 |
| `ac_ua` | AcUa | 1 | 6000µA | µA | 6000 | -6000 |
| `dc_ma` | DcMa | 0 | 60mA | mA | 60 | -60 |
| `dc_ma` | DcMa | 1 | 600mA | mA | 600 | -600 |
| `ac_ma` | AcMa | 0 | 60mA | mA | 60 | -60 |
| `ac_ma` | AcMa | 1 | 600mA | mA | 600 | -600 |
| `dc_a` | DcA | 0 | 6A | A | 6 | -6 |
| `dc_a` | DcA | 1 | 10A | A | 10 | -10 |
| `ac_a` | AcA | 0 | 6A | A | 6 | -6 |
| `ac_a` | AcA | 1 | 10A | A | 10 | -10 |

### UT61D+ (6,000 counts)

Source: `ut61d_plus.rs` (52 ranges).

| Table | Modes | Idx | Label | Unit | Full scale (+) | Full scale (−) |
|---|---|---|---|---|---|---|
| `dc_v` | DcV | 0 | 6V | V | 6 | -6 |
| `dc_v` | DcV | 1 | 60V | V | 60 | -60 |
| `dc_v` | DcV | 2 | 600V | V | 600 | -600 |
| `dc_v` | DcV | 3 | 1000V | V | 1000 | -1000 |
| `ac_v` | AcV | 0 | 6V | V | 6 | -6 |
| `ac_v` | AcV | 1 | 60V | V | 60 | -60 |
| `ac_v` | AcV | 2 | 600V | V | 600 | -600 |
| `ac_v` | AcV | 3 | 1000V | V | 1000 | -1000 |
| `dc_mv` | DcMv | 0 | 60mV | mV | 60 | -60 |
| `dc_mv` | DcMv | 1 | 600mV | mV | 600 | -600 |
| `ac_mv` | AcMv | 0 | 60mV | mV | 60 | -60 |
| `ac_mv` | AcMv | 1 | 600mV | mV | 600 | -600 |
| `ohm` | Ohm | 0 | 600Ω | Ω | 600 | — |
| `ohm` | Ohm | 1 | 6kΩ | kΩ | 6 | — |
| `ohm` | Ohm | 2 | 60kΩ | kΩ | 60 | — |
| `ohm` | Ohm | 3 | 600kΩ | kΩ | 600 | — |
| `ohm` | Ohm | 4 | 6MΩ | MΩ | 6 | — |
| `ohm` | Ohm | 5 | 60MΩ | MΩ | 60 | — |
| `capacitance` | Capacitance | 0 | 60nF | nF | 60 | — |
| `capacitance` | Capacitance | 1 | 600nF | nF | 600 | — |
| `capacitance` | Capacitance | 2 | 6µF | µF | 6 | — |
| `capacitance` | Capacitance | 3 | 60µF | µF | 60 | — |
| `capacitance` | Capacitance | 4 | 600µF | µF | 600 | — |
| `capacitance` | Capacitance | 5 | 6mF | mF | 6 | — |
| `capacitance` | Capacitance | 6 | 60mF | mF | 60 | — |
| `hz` | Hz | 0 | 99.99Hz | Hz | 99.99 | — |
| `hz` | Hz | 1 | 999.9Hz | Hz | 999.9 | — |
| `hz` | Hz | 2 | 9.999kHz | kHz | 9.999 | — |
| `hz` | Hz | 3 | 99.99kHz | kHz | 99.99 | — |
| `hz` | Hz | 4 | 999.9kHz | kHz | 999.9 | — |
| `hz` | Hz | 5 | 9.999MHz | MHz | 9.999 | — |
| `duty_cycle` | DutyCycle | 0 | Duty | % | 100 | 0 |
| `temp_c` | TempC | 0 | -40~300°C | °C | 300 | -40 |
| `temp_c` | TempC | 1 | 300~1000°C | °C | 1000 | 300 |
| `temp_f` | TempF | 0 | -40~572°F | °F | 572 | -40 |
| `temp_f` | TempF | 1 | 572~1832°F | °F | 1832 | 572 |
| `diode` | Diode | 0 | Diode | V | 3 | 0 |
| `continuity` | Continuity | 0 | Cont | Ω | 600 | — |
| `dc_ua` | DcUa | 0 | 600µA | µA | 600 | -600 |
| `dc_ua` | DcUa | 1 | 6000µA | µA | 6000 | -6000 |
| `ac_ua` | AcUa | 0 | 600µA | µA | 600 | -600 |
| `ac_ua` | AcUa | 1 | 6000µA | µA | 6000 | -6000 |
| `dc_ma` | DcMa | 0 | 60mA | mA | 60 | -60 |
| `dc_ma` | DcMa | 1 | 600mA | mA | 600 | -600 |
| `ac_ma` | AcMa | 0 | 60mA | mA | 60 | -60 |
| `ac_ma` | AcMa | 1 | 600mA | mA | 600 | -600 |
| `dc_a` | DcA | 0 | 6A | A | 6 [UNVERIFIED] | -6 [UNVERIFIED] |
| `dc_a` | DcA | 1 | 20A | A | 20 [UNVERIFIED] | -20 [UNVERIFIED] |
| `ac_a` | AcA | 0 | 6A | A | 6 [UNVERIFIED] | -6 [UNVERIFIED] |
| `ac_a` | AcA | 1 | 20A | A | 20 [UNVERIFIED] | -20 [UNVERIFIED] |
| `loz_v` | LozV | 0 | 600V | V | 600 | -600 |
| `loz_v` | LozV | 1 | 1000V | V | 1000 | -1000 |

The `dc_a`/`ac_a` rows are the manual's values in the UT61B+'s order, with
iDMM2.0's UT61D+ asset; the deck and V2.02 give 10A at index 1, and a
UT161D's frames fit both (§5.5). Every other table but `capacitance` and
`hz`, which sent index 0 alone, had each index sent by a UT161D (issue #7).

### UT60BT (9,999 counts)

Source: `ut60bt.rs` (50 ranges).

**VENDOR + MANUAL**. A UT60BT has sent every DC V, AC V, Ω, µA and mA rung,
DC mV 0, AC mV 1, capacitance 0, Hz 0 and 3, and the one-range modes with the
decimals and units below — [VERIFIED] (issue #26, Bluetooth, @lorf); the other
rungs are [UNVERIFIED]. Which modes and rungs exist, their order and units are
the iDMM2.0 asset `funOl1_UT60BT.json`; the labels are the UT60BT manual's printed ranges (§X, P2) where it prints the rung, the
asset's otherwise. `Duty`, `Diode` and `Cont` are neither: they name the
function, as in the other tables, where the asset has "100%", "3.3V" and
"419.9Ω". The full-scale columns are the asset's bounds as it gives them.

| Table | Modes | Idx | Label | Unit | Full scale (+) | Full scale (−) |
|---|---|---|---|---|---|---|
| `dc_v` | DcV | 0 | 999.9mV | mV | 999.9 | -999.9 |
| `dc_v` | DcV | 1 | 9.999V | V | 9.999 | -9.999 |
| `dc_v` | DcV | 2 | 99.99V | V | 99.99 | -99.99 |
| `dc_v` | DcV | 3 | 999.9V | V | 999.9 | -999.9 |
| `ac_v` | AcV | 0 | 999.9mV | mV | 999.9 | — |
| `ac_v` | AcV | 1 | 9.999V | V | 9.999 | — |
| `ac_v` | AcV | 2 | 99.99V | V | 99.99 | — |
| `ac_v` | AcV | 3 | 999.9V | V | 999.9 | — |
| `dc_mv` | DcMv | 0 | 9.999mV | mV | 9.999 | -9.999 |
| `dc_mv` | DcMv | 1 | 99.99mV | mV | 99.99 | -99.99 |
| `ac_mv` | AcMv | 0 | 9.999mV | mV | 9.999 | — |
| `ac_mv` | AcMv | 1 | 99.99mV | mV | 99.99 | — |
| `ohm` | Ohm | 0 | 999.9Ω | Ω | 999.9 | — |
| `ohm` | Ohm | 1 | 9.999kΩ | kΩ | 9.999 | — |
| `ohm` | Ohm | 2 | 99.99kΩ | kΩ | 99.99 | — |
| `ohm` | Ohm | 3 | 999.9kΩ | kΩ | 999.9 | — |
| `ohm` | Ohm | 4 | 9.999MΩ | MΩ | 9.999 | — |
| `ohm` | Ohm | 5 | 99.99MΩ | MΩ | 99.99 | — |
| `capacitance` | Capacitance | 0 | 9.999nF | nF | 9.999 | — |
| `capacitance` | Capacitance | 1 | 99.99nF | nF | 99.99 | — |
| `capacitance` | Capacitance | 2 | 999.9nF | nF | 999.9 | — |
| `capacitance` | Capacitance | 3 | 9.999µF | µF | 9.999 | — |
| `capacitance` | Capacitance | 4 | 99.99µF | µF | 99.99 | — |
| `capacitance` | Capacitance | 5 | 999.9µF | µF | 999.9 | — |
| `capacitance` | Capacitance | 6 | 9.999mF | mF | 9.999 | — |
| `capacitance` | Capacitance | 7 | 99.99mF | mF | 99.99 | — |
| `hz` | Hz | 0 | 9.999Hz | Hz | 9.999 | — |
| `hz` | Hz | 1 | 99.99Hz | Hz | 99.99 | — |
| `hz` | Hz | 2 | 999.9Hz | Hz | 999.9 | — |
| `hz` | Hz | 3 | 9.999kHz | kHz | 9.999 | — |
| `hz` | Hz | 4 | 99.99kHz | kHz | 99.99 | — |
| `hz` | Hz | 5 | 999.9kHz | kHz | 999.9 | — |
| `hz` | Hz | 6 | 9.999MHz | MHz | 9.999 | — |
| `hz` | Hz | 7 | 99.99MHz | MHz | 99.99 | — |
| `duty_cycle` | DutyCycle | 0 | Duty | % | 99.9 | 0 |
| `temp_c` | TempC | 0 | -40~1000°C | °C | 1000 | -40 |
| `temp_f` | TempF | 0 | -40~1832°F | °F | 1832 | -40 |
| `diode` | Diode | 0 | Diode | V | 9.999 | 0 |
| `diode` | Diode | 1 | Diode | V | 9.999 | 0 |
| `diode` | Diode | 2 | Diode | V | 9.999 | 0 |
| `diode` | Diode | 3 | Diode | V | 9.999 | 0 |
| `diode` | Diode | 4 | Diode | V | 9.999 | 0 |
| `diode` | Diode | 5 | Diode | V | 9.999 | 0 |
| `continuity` | Continuity | 0 | Cont | Ω | 999.9 | — |
| `dc_ua` | DcUa | 0 | 999.9µA | µA | 999.9 | -999.9 |
| `ac_ua` | AcUa | 0 | 999.9µA | µA | 999.9 | — |
| `dc_ma` | DcMa | 0 | 999.9mA | mA | 999.9 | -999.9 |
| `dc_ma` | DcMa | 1 | 9.999A | A | 9.999 | -9.999 |
| `ac_ma` | AcMa | 0 | 999.9mA | mA | 999.9 | — |
| `ac_ma` | AcMa | 1 | 9.999A | A | 9.999 | — |

Capacitance rung 7 and Hz rungs 0 and 7 are the asset's alone: the manual
stops at 9.999mF and prints frequency as one "99.99Hz~9.999MHz" row. The
asset labels its Hz rungs with a fifth digit ("9.9990Hz") and MHz as "mHz";
the labels above follow its bounds. The asset has diode at byte 0 alone;
bytes 1 to 5 are what the meter can send for its one range (§5.7). Ω rung 4
is "9.99MΩ" in the asset, over a 9.999 bound. The A rung is range byte 1 of
the mA modes: the manual's A mA position reads past 999.9mA on the same
terminal. `funOl1_UT60BT.json` has no DC A or AC A row; the app's button
config, `anjian_config.json`, lists both for the UT60BT (`range: true`). The
meter's A mA position sends
0x0E and 0x0F on both rungs, `  0.000` at byte 1 — [VERIFIED] (issue #26).

### UT202BT (9,999 counts)

Source: `ut202bt.rs` (38 ranges).

**VENDOR + MANUAL**, unconfirmed on hardware: the asset
is `funOl1_UT202BT.json`, the labels are the UT202T/UT202BT manual's (spec
tables, P14/26 to P17/31) where it prints the rung.

| Table | Modes | Idx | Label | Unit | Full scale (+) | Full scale (−) |
|---|---|---|---|---|---|---|
| `dc_v` | DcV | 0 | 9.999V | V | 9.999 | -9.999 |
| `dc_v` | DcV | 1 | 99.99V | V | 99.99 | -99.99 |
| `dc_v` | DcV | 2 | 600.0V | V | 610 | -610 |
| `ac_v` | AcV | 0 | 9.999V | V | 9.999 | -9.999 |
| `ac_v` | AcV | 1 | 99.99V | V | 99.99 | -99.99 |
| `ac_v` | AcV | 2 | 600.0V | V | 610 | -610 |
| `lpf_v` | LpfV | 2 | 600.0V | V | 610 | -610 |
| `ac_a` | AcA, ClampAcA | 0 | 9.999A | A | 9.999 | -9.999 |
| `ac_a` | AcA, ClampAcA | 1 | 99.99A | A | 99.99 | -99.99 |
| `ac_a` | AcA, ClampAcA | 2 | 600.0A | A | 610 | -610 |
| `lpf_a` | ClampLpfA | 2 | 600.0A | A | 610 | -610 |
| `inrush` | Inrush | 0 | 9.999A | A | 9.999 | -9.999 |
| `inrush` | Inrush | 1 | 99.99A | A | 99.99 | -99.99 |
| `inrush` | Inrush | 2 | 600.0A | A | 610 | -610 |
| `ohm` | Ohm | 0 | 99.99Ω | Ω | 99.99 | — |
| `ohm` | Ohm | 1 | 999.9Ω | Ω | 999.9 | — |
| `ohm` | Ohm | 2 | 9.999kΩ | kΩ | 9.999 | — |
| `ohm` | Ohm | 3 | 99.99kΩ | kΩ | 99.99 | — |
| `ohm` | Ohm | 4 | 999.9kΩ | kΩ | 999.9 | — |
| `ohm` | Ohm | 5 | 9.999MΩ | MΩ | 9.999 | — |
| `ohm` | Ohm | 6 | 99.99MΩ | MΩ | 99.99 | — |
| `capacitance` | Capacitance | 0 | 99.99nF | nF | 99.99 | — |
| `capacitance` | Capacitance | 1 | 999.9nF | nF | 999.9 | — |
| `capacitance` | Capacitance | 2 | 9.999µF | µF | 9.999 | — |
| `capacitance` | Capacitance | 3 | 99.99µF | µF | 99.99 | — |
| `capacitance` | Capacitance | 4 | 999.9µF | µF | 999.9 | — |
| `capacitance` | Capacitance | 5 | 9.999mF | mF | 9.999 | — |
| `capacitance` | Capacitance | 6 | 99.9mF | mF | 105 | — |
| `hz` | Hz | 0 | 99.99Hz | Hz | 100 | -100 |
| `hz` | Hz | 1 | 999.9Hz | Hz | 1000 | -1000 |
| `hz` | Hz | 2 | 9.999kHz | kHz | 10 | -10 |
| `hz` | Hz | 3 | 99.99kHz | kHz | 100 | -100 |
| `hz` | Hz | 4 | 999.9kHz | kHz | 1000 | -1000 |
| `hz` | Hz | 5 | 9.999MHz | MHz | 10 | -10 |
| `continuity` | Continuity | 0 | 999.9Ω | Ω | 999.9 | — |
| `continuity` | Continuity | 1 | 999.9Ω | Ω | 999.9 | — |
| `temp_c` | TempC | 1 | -40~1000°C | °C | 1010 | -50 |
| `temp_f` | TempF | 0 | -40~1832°F | °F | 590 | -58 |

LPF V, LPF A and °C are listed at the range bytes shown and no others. AC A
is under both 0x11 and 0x16, the two codes the app names "ACA"; which one the
meter sends is unknown. The deck calls 0x11 a multimeter's 10 A AC range
and 0x16 a clamp's AC current, and the asset's other UT202BT clamp rows
sit on clamp codes (LPF A 0x1C, inrush 0x1E), which points to 0x16
[DEDUCED]. Inrush rung 0 and continuity rung 1 are the asset's
alone. The capacitance top rung is printed "99.9mF" in the manual and "105mF"
in the asset. The manual has no frequency table: frequency shows on the
auxiliary display in AC V and AC A.

Against the protocol deck's UT202S table [VENDOR-DOC] (slide 7, compared
2026-11-06 and 2026-11-07), the asset agrees on DC V, AC V, LPF V (byte 2
only), AC A, LPF A byte 2, capacitance bytes 0-5 and Hz bytes 0-2. It
differs on:

- LPF A bytes 0 and 1: 9.999A and 99.99A in the deck, none in the asset
  or the manual.
- Ω: the deck starts at 999.9Ω with 6 rungs, the manual and the asset at
  99.99Ω with 7.
- The capacitance top rung: 99.99mF in the deck.
- °C and °F: the deck splits each at bytes 0 and 1 (-40~300 °C,
  300~1000 °C; -40~572 °F, 572~1832 °F), the asset has one °C row at
  byte 1 and one °F row at byte 0.

Hz bytes 3-5, inrush and continuity are the asset's alone. The deck's
table is not the UT202S manual's either: the Chinese UT202S/UT202BT manual
(P15/27-28) ends the UT202S's Ω at 6.000MΩ and tags LPF A as UT202BT-only, so
the deck does not overrule the UT202BT manual. The asset's °F bounds (590,
−58) do not match its own label; they are the UT61 assets' °F byte-0
bounds, and its °C bounds (1010, −50) sit beside their °C byte-1 ones
(1020, −50), which fits a row cut down from a split table [DEDUCED].

---

## 10. Cross-reference with Community Sources [COMMUNITY]

Read 2026-09-25 for the UT60BT and UT202BT, after the iDMM2.0 read. The
sources, their commits and the boundary are in `reverse-engineering-approach.md`
("2026-09-25: UT60BT and UT202BT"); the 2026-09-22 read on reading the family
over Bluetooth is UT61E+ spec §7. Only the UT60BT has been run by a community
source; no UT202BT capture exists anywhere.

- **Framing over the meter's own radio.** On a live UT60BT each 19-byte frame
  arrives whole in one notification, never split, its checksum valid, and
  neither the UT-D07B's `AB CD 06 AA AA …` heartbeat nor any other adapter
  frame appears ([libreble/multimeter](https://github.com/libreble/multimeter),
  `docs/protocols/uni-t.md`).
- **The 0x5E poll is answered.** iDMM2.0 never sends it (§6.4), but
  [QtDMM](https://github.com/qtdmm/QtDMM) and
  [olegv142/ut61xpy](https://github.com/olegv142/ut61xpy) poll a UT60BT with
  `AB CD 03 5E 01 D9` and get one 19-byte frame per request; QtDMM's dial walk
  of 2026-09-24 was read that way.
- **Buttons.** libreble's UT60BT client sends 0x41 MAX/MIN, 0x46, 0x47,
  0x48, 0x49 Hz/duty, 0x4A, 0x4B backlight and 0x4C, and says they all take
  effect. 0x49 and 0x4B are beyond the app's set (§6.5); 0x41 is one the app
  never sends. Its UT202BT client, unrun on a meter, sends 0x31, 0x33, 0x35,
  0x36, 0x46 and 0x4A, all in the app's set.
- **Secondary display.** Every community decoder masks bit 7 of the mode
  byte (§2.3); libreble finds it always clear on a UT60BT.
