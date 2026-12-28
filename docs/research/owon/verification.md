# OWON verification

Open checks for OWON's Bluetooth meters — the B33(T)(+), B35(T)(+),
B41T(+), OW16B, OW18B, OW18E and CM2100B, issues
[#39](https://github.com/antoinecellerier/dmm-tools/issues/39) (OW18B/OW16B),
[#40](https://github.com/antoinecellerier/dmm-tools/issues/40) (OW18E),
[#41](https://github.com/antoinecellerier/dmm-tools/issues/41) (B33),
[#42](https://github.com/antoinecellerier/dmm-tools/issues/42) (B35T+),
[#43](https://github.com/antoinecellerier/dmm-tools/issues/43) (B41T+) and
[#44](https://github.com/antoinecellerier/dmm-tools/issues/44) (CM2100B) — and
the 15-byte meters (§10), issues
[#45](https://github.com/antoinecellerier/dmm-tools/issues/45) (CMS101/CMS061, UNI-T UT217B/UT217A),
[#46](https://github.com/antoinecellerier/dmm-tools/issues/46) (OW65B),
[#47](https://github.com/antoinecellerier/dmm-tools/issues/47) (Voltcraft VC871/OW67B),
[#48](https://github.com/antoinecellerier/dmm-tools/issues/48) (Voltcraft VC891/OW69B) and
[#49](https://github.com/antoinecellerier/dmm-tools/issues/49) (Voltcraft VC915/VC925 PV). Step ids are the `capture` steps of each meter's entry.
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). Community captures
(spec §14) bear on many of these and are noted per item; they close none,
and each still wants a capture of our own.

## First report

- The advertised name, a GATT discovery, the FFF2 value and a few seconds of
  raw FFF4 notifications in DC V with the LCD noted — settles most items
  below at once. Needs each 6-byte model but the CM2100B (#44); the 15-byte
  models' trace is under [15-byte frame](#15-byte-frame).
- A first confirmed report per model but the CMS061, CMS101 and CM2100B —
  gates its spec tables (range, resolution, accuracy); the manuals and
  product pages disagree in places (approach doc, "Source disagreements").
  Needs each model.

## Bring-up

- The challenge reply: 16 raw MD5 bytes on FFF1 10 ms after the write (§3.4;
  OWON's 2018 app read 16 bytes back, lengths only, §14.4) — settles §3.4.
  Needs a trace of OWON's app, or a dev build that sends it.
- Whether notifications flow with FFF4's CCCD unset, the PC writing none
  ([§2](reverse-engineered-protocol.md#2-advertising-and-gatt); raw-HCI and
  gatttool clients get them, §14.4) — settles §2's row. Needs a host that
  skips the subscribe.

## Advertising and GATT

- The default name "BDM", the FFF0 UUID in the advertisement (the app's
  optional filter; absent on a B35T+ and a B41T+, §14.3 D1; a CM2100B's and a
  CMS101's are in §2) and a public address (the PC's assumption; public on a
  B35T+) (§2) — decides what a search can match. Needs a passive scan per model.
- Which models advertise their model name out of the box, as a CM2100B
  does (§2) — decides the names the entries list (`owon/devices.rs`).
  Needs a scan log per model.
- Whether a rename (`40` + name) changes the advertised name, and keeps it
  across a power cycle (§2, §7.2; changed on a B41T+, §14.4) — settles §2's
  row. Needs a meter renamed by OWON's app.
- Notify or indicate on FFF4, the full 128-bit UUIDs, and write without
  response on FFF1 and FFF3 (§2; FFF3 only on a B41T+, §14.4) — settles
  §2's rows, and whether OWON's profile is chosen over FFF0 (only where FFF4
  takes no write). Needs GATT discovery per model, OW-handle models first.
- The GATT handle layouts, BT (0x25…) and OW (0x15…), per model (§2; BT on the
  B35T, B35T+, B41T+, OW on the OW18B, OW18E, CM2100B, §14.4) — settles which
  models share a GATT table. Needs a discovery on a B33 and an OW16B.
- Advertising while connected, and a second central (§2; one client at a
  time on a B35T+, §14.4) — decides whether a connected meter shows in a
  search. Needs two hosts.
- What FFF5 holds, read-only behind authentication on a B41T+ (§14.4) —
  decides whether it matters to a decoder. Needs a bonded host.
- Whether any model asks for pairing or bonding before it streams or takes
  key presses (§2; FFF5 needs authentication on a B41T+, §14.4) — decides
  setup's "no pairing". Needs a first connection from a host never paired.
- Whether a host that has cached the GAP Device Name lists "LILLIPUT" rather
  than "BDM" (a B41T+'s name; Windows showed "Lilliput" for a B35T+, §14.4)
  — decides the entries' second Bluetooth name. Needs `dmm-cli list` per OS.

## Models and device information

- FFF2 byte 0 per model: 33, 35, 41, 18, 20 and 21 by the app's names; what
  the T and "+" variants and the OW16B send; which product sends 55
  ([§1](reverse-engineered-protocol.md#1-models-and-identification); 41 on a
  B41T+, §14.5; 21 on a CM2100B, §12.2) — decides the model table. Needs
  each model.
- FFF2 byte 1 as battery percent (PC) and byte 5's `FF` on a meter without
  offline record ([§4](reverse-engineered-protocol.md#4-device-information-fff2);
  byte 1 `FF` on a B41T+, §14.4) — settles §4. Needs a B35 without "+", or a
  low battery.
- Firmware versions per model, and whether any is below 12 (§4; 0.1.2 on a
  B41T+, 3.3.3 on a CM2100B) — decides which offline header a meter sends.
  Needs the FFF2 value per model.
- Which B35 units send the 14-byte ASCII frames
  ([§11](reverse-engineered-protocol.md#11-an-earlier-format-14-byte-ascii-pc-source-commented-out);
  FS9922 B35T over BLE and the Bluetooth 2.0 B35T over SPP, §14.4) — decides
  whether that format needs a decoder. Needs an older B35 or B35T.

## Live frame

- Frames per notification, and notifications per second against the
  manuals' 3/s (B41T 2/s; its page "BLE link 2 times/s")
  ([§5](reverse-engineered-protocol.md#5-live-frame-framing); one per
  notification, about 1.7/s on a B35T+ and 2/s on a B41T+, §14.4; a
  CM2100B's rate is in §5) — settles §5. Needs a trace log
  (`RUST_LOG=dmm_lib=trace`): a capture report joins reads under 50 ms apart.
- Whether another 6-byte model sends some readings close behind the one
  before, as a CM2100B does (§5) — decides which models skip the "Some
  Bluetooth readings arrive late" notice (`groups_readings` in
  `owon/model.rs`). Needs a capture per model, the OW18B and OW18E first
  (the CM2100B's GATT layout).
- Function-word bits 10-15: always `111100` in live frames, as in OWON's
  example ([§6.1](reverse-engineered-protocol.md#61-functionrange-word); so
  in every community capture) — decides whether they can confirm alignment.
  Needs captures across modes.
- The prefix sent with duty, ℃, ℉, hFE and NCV
  ([§6.3](reverse-engineered-protocol.md#63-prefix); 4 in the B35T+, B41T+
  and OW18B data, §14.4) — settles §6.3. Needs those functions.
- Decimal code 5, and the magnitude and sign sent with UL and OL; what UL
  means ([§6.4](reverse-engineered-protocol.md#64-decimal-point-ul-ol); OL
  sends magnitude 0 on a B35T+ and B41T+ and 0x7FFF on a CM2100B, sign clear
  on all three; UL and code 5 unseen, §14.4) — settles §6.4. Needs Ω with
  open leads, and a reversed diode.
- The 0x6FFF magnitude as a no-reading marker
  ([§6.5](reverse-engineered-protocol.md#65-reading-word); unseen in 840
  B35T+ frames, §14.4) — settles §6.5. Needs a function change and power-up
  traced.
- A 5-digit count above 9999 on the B41T, OW18E and CM2100B, with its
  decimal code (§6.5; seen with code 4 on all three, §14.5; none above 16383,
  §14.3 D4) — settles §6.5 for those models. Needs a reading near full scale.

## Functions and flags

- Status bits 6-15: the app's names (AVG, RMR, Loz, …) or the PC's (OL,
  RMR, PMIN, …) ([§6.6](reverse-engineered-protocol.md#66-status-word); none
  set in any 6-byte capture, bit 6 clear at OL, §14.3 D2) — decides which
  bits are named. Needs captures across modes and keys, OL among them.
- RMR, bit 7, "Current value (only B41 model)" in the manuals (§6.6) —
  settles its meaning. Needs a B41T.
- Function 13 on a B-series meter (NCV, or "ADP", a PC word no manual uses), and
  functions 14-15 (Power W/VA or nothing) ([§6.2](reverse-engineered-protocol.md#62-function-codes);
  the app's full-scale tables prove neither; W and VA on a VC871, §14.5) —
  decides those codes' names. Needs a B35 or B41T in every position.
- NCV levels 3 and 4 on a 6-byte meter, and the decimal code on the
  OW16B and OW18B/E ([§6.7](reverse-engineered-protocol.md#67-ncv); OW18B
  word 0xF360, values 0-4, §14.2; 0, 1 and 2 on a CM2100B) — settles §6.7.
  Needs NCV at several distances from a live conductor.
- Function 9 on an OW18E: whether the count is in ℉, as every vendor source
  takes it, or, as one project says, in ℃ (§6.2, §14.3 D10) — decides the ℉
  decode. Needs `temp` or `temp_unit` on an OW18E with ℉ on its LCD.

## Commands and keys

- Short `[code, 01]` and long `[code, 00]` per key and model, and key 7
  ([§7.1](reverse-engineered-protocol.md#71-key-presses-fff3); community
  long presses: auto range, backlight, Bluetooth off, leave MIN/MAX, §14.4)
  — settles §7.1. Needs the `key_*` steps, the LCD noted; key 7 and the
  long presses no entry offers need a dev build that sends them.
- Whether a remote long press of key 4 (B-series △/ᛒ, CM2100 ZERO/ᛒ) or
  key 5 (OW16/OW18 Hz/Duty△/ᛒ) turns Bluetooth off (§7.1; `04 00` does on
  a B35T+ per DeanCording, §14.4) — decides whether those long presses may
  be offered. Needs a dev build that sends `04 00` or `05 00`, on each.
- Hz/Duty on an OW18B/E: key 5, as both OWON programs send, or 4, as
  MartMet sends ([§7.3](reverse-engineered-protocol.md#73-key-sets-per-model),
  §14.3 D6) — decides the OW key table. Needs `key_hz_duty`, which sends
  `05 01`; `04 01`, which no OW entry offers, needs a dev build.
- `rel` on an OW16B, OW18B or OW18E in AC V, AC A or Hz: the same `05 01`
  as `hz_duty`, so it steps Hz/Duty instead (§7.3). Needs `key_hz_duty`,
  which sends those bytes in AC V.
- Max/Min (key 6) on a B33, which has no such key (§7.3) — settles §7.3.
  Needs a B33 and a dev build that sends `06 01`: the `b33` entry offers no
  Max/Min.
- The first Max/Min press on a B35T+, B41T+, VC871, VC891, VC915 and VC925 PV,
  whose manuals give no order: MAX or MIN — decides whether the GUI's MAX/MIN
  fits them. Needs one press from off, reading the screen.
- Whether the FFF2 read fails on any model or host (`dmm-cli info`: "device
  information: not read"), keys then going out unchecked — decides whether
  they stay on without a model code. Needs `dmm-cli info` per model and OS.
- The `*READlen?` reply: 2 bytes (app) or 4 (PC), and what it counts
  ([§7.2](reverse-engineered-protocol.md#72-fff1-commands); the payload's
  byte count on a B41T+, §14.4) — settles §7.2. Needs a "+" meter with a
  recording, and a trace of OWON's app or a dev build that sends it.
- Any reply to `*DATe`, `*RECOrd,`, `*STOP` and the rename, and whether
  `*STOP` ends a recording (§7.2; `*RECOrd,` disconnects, §14.2) — settles
  §7.2. Needs a "+" meter, and a trace of OWON's app or a dev build.

## Offline records

- The dump: exactly 20 `FF` on each side, and the u32 at bytes 12-15 (0-3
  before firmware 12) as the record count
  ([§8](reverse-engineered-protocol.md#8-offline-records); both sides and a
  byte count on a B35T+ and B41T+, §14.3 D7-D8) — settles §8.2 and §8.3.
  Needs a short recording read back by OWON's app, traced, or a dev build.
- Whether a range word takes a time slot, the apps disagreeing (§8.3; a new
  range word comes at each change, §14.2) — decides the readings' times.
  Needs a recording across a range change, read back as above.

## Meter behaviour

- Bluetooth idle-off (10 min; 5 on the CM2100B) while connected and
  streaming ([§9.1](reverse-engineered-protocol.md#91-per-model)) — decides
  whether a long session ends by itself. Needs a connected meter left idle.
- Whether Bluetooth suspends auto power-off on the CM2100B, which its manual
  does not state (§9.1) — same. Needs a CM2100B.
- Whether VFC showed on a CM2100B's LCD in its second `vfc` and `vfc_a`
  steps, the AC V frames on a fixed 200.00 V range, the AC A ones on 20A≃
  unchanged (§9.2) — decides whether VFC can be told apart. Needs the
  reporter's answer, or `vfc` and `vfc_a` with VFC on the LCD noted (#44).
- Whether the CM2100B's long HOLD, `03 00`, switches its backlight (§7.1;
  no frame shows it) — decides whether the backlight key stays offered.
  Needs `key_light` with the backlight noted (#44).
- Whether a long press of the Bluetooth key turns Bluetooth off on the B35,
  B41T, OW16B and OW18B/E, which their manuals do not describe (§9.1) —
  settles §9.1. Needs each.
- B41T(+) capacitance: its own ⊣⊢ position or the Ω position, the manual
  saying both ([§9.2](reverse-engineered-protocol.md#92-functions-per-model))
  — settles §9.2. Needs a B41T.
- Which OW16B and OW18B/E units carry hFE, and the OW16's µA top range, 600
  (dial table) or 6000 µA (spec table) (§9.2) — settles §9.2 and the spec
  tables. Needs units of each variant.
- A dropped link (out of range, idle-off, power-off): whether the meter
  advertises again without the ᛒ key held (B35-UM p.33/28: reconnect after a
  restart) — decides the reconnect steps. Needs a meter walked out of range.

## Detection

- Two frames in one `LISTEN_ONLY_WINDOW` (1.5 s) with no model code read, at
  about 1.7 frames a second (B35T+, §14.4) — decides that window, or one
  frame on a "BDM" link. Needs a `RUST_LOG=dmm_lib=debug` detection, timed.
- What the UT61+, UT181A and UT171 probes do to an OWON meter and the OWON
  detection row: [Device auto-detection](../../verification-backlog.md#device-auto-detection) and
  [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with);
  a chance OWON claim on a UT-D07B link: [Bluetooth](../../verification-backlog.md#bluetooth).

## 15-byte frame

- A first trace per 15-byte model in DC V but the CMS061 and CMS101 — settles [§10.2](reverse-engineered-protocol.md#102-framing)'s
  frames per notification and `FF` skip, G24 bits 11 and 13-23 and V24 bit 19
  (as on a VC871, §14.2, §14.4) for that model. With no model code read, a
  read waits for three 6-byte or two 15-byte frames before it trusts either
  frame kind. Needs the gate steps on each.
- FFF2 byte 0 per 15-byte model: 65, 67, 69, 87, 89, 91, 92 by the app's
  names ([§10.1](reverse-engineered-protocol.md#101-models); 61 on a UT217A,
  101 on a CMS101, §12.2), and whether a UT217B sends 101 (§9.4) — decides which
  entry detection opens. Needs `dmm-cli info` on each.
- The advertised name of a Voltcraft meter out of the box: "BDM", "VC871",
  "VC891", "VCxxx" or "VC8xx_1" (§2; Windows listed a VC871 as "VC871",
  §14.4) — decides the entries' names, "BDM", "VC8" and "VC9" today. Needs
  a passive scan of each.
- FFF4's properties on each 15-byte model: notify only, or also write
  (notify only on two VC871s, §14.2) — decides whether OWON's profile is
  chosen over the FFF0 one. Needs GATT discovery per model.
- Byte 8 as `F0` whenever main G24 bit 12 is set, and the sub-display words
  with bit 12 clear (§10.3; `F0` in every VC871 frame, stale words with bit
  12 clear, §14.4) — decides the framer's sync and the sub-display report.
  Needs `hz`, `acv` and `temp_c` on any 15-byte model.
- V24 status 5, which the app logs as large error data
  ([§10.4](reverse-engineered-protocol.md#104-reading-word-v24)) — settles
  what makes a meter send it. Needs a reading near a range's limit.
- A count longer than the model's digits, which OWON's app shows as no
  reading and we show as the number (§10.4) — decides whether the decoder
  follows the app. Needs a frame with such a count on any 15-byte model.
- The sub-display per mode, and the VC871's under REL, MAX and MIN
  ([§10.7](reverse-engineered-protocol.md#107-vc871-code-87)) — settles
  §10.3 bit 12 and §10.7. Needs `rel`, `max`, `min`, `hz`, `acv_freq` and
  the power steps on a VC871 and an OW67B.
- Status bits 6-18 per mode on a 15-byte meter (§6.6, §10.6; AC and DC
  bits seen on a VC871, §14.4; Inrush on a UT217A, §10.6): LoZ, LPF and
  Peak — decides their names and the mode names they add, and whether the
  PEAK button can light on the OW67B, OW69B, VC871 and VC891, whose frames may
  carry MAX or MIN with it. Needs `loz`, `acv_lpf`, `acv_peak` and `minmax_hold`.
- Status bit 16 as the wrong-socket warning (§10.6; set after a VC871's
  dial moved from mA to A, §14.4) — settles the lead-error flag. Needs
  `check_input` on a VC871 or VC891.
- Functions 16, 17, 19 and 23-29 as sent, Motor's 0 and 1 as its lock sequence
  (§10.4, §10.5) — settles their rules. Needs `power_usb_module`, `usb_timer`, `power_ac_pf`,
  `motor`, `loop`, `loop_live`, `acdcv`, `hv_dc`, `hv_ac` and `pv` where the model has them.
- Hz/Duty `05 01` on an OW65B or OW67B, whose app lists lack it while their
  manuals' screenshots show it ([§10.8](reverse-engineered-protocol.md#108-commands))
  — decides those key sets. Needs a dev build that sends `05 01`.
- The 15-byte keys' taps and Voltcraft long presses (§10.8) — decides the
  key tables and whether a long REL is safe to send. Needs `key_*` per
  model, and `key_exit_rel` with FFF2 read on a VC871/891/915/925 PV.
- Where each 15-byte softkey acts (§9.4): 4-20mA, Display, Lo or LPF, AC/DC,
  MOTOR and Inrush outside the functions their manuals name — decides each key's
  `applies` in `owon/keys.rs`. Needs `key_*` per model, noting any no-effect press.
- Whether a second press leaves what a key entered: Inrush, Lo, MOTOR, 4-20mA, the
  VC915's Hz/% — decides whether each stays offered in the function it lands on.
  Needs the key sent twice, per key, on a meter that has it.
- Where COMP greys out on a VC915 or VC925 PV (§9.4) — decides its `applies`,
  every function today. Needs `dmm-cli command compare` in several functions.
- The OW67B's and OW69B's long F2 leaving PEAK (OW67-UM p.32/27; OW69-UM p.29/24),
  which the app's list doesn't send — decides whether `exit_peak`, `08 00`, is
  offered there. Needs a dev build.
- Which code the 15-byte meters' BLE key is, and what its long press does
  sent remotely (§10.8) — decides whether any further long press may be
  offered. Needs a dev build that holds each key code, the ᛒ icon noted.
- Light, `09 01`: whether it leaves DC A alone, where HOLD held zeroes it, and whether
  it is the light on a CMS101 too (§10.8) — decides whether `light` stays offered.
  Needs `dmm-cli command light` in DC A reading other than 0; `key_light` on a CMS101. (#45)
- Hold/Light long `09 01` on the other 15-byte meters: whether it is the light
  (§10.8) — decides whether they offer `light`. Needs a dev build that sends it,
  on each.
- Whether a meter streams and keeps its clock with no `#TIMEsync` written
  (§10.8) — decides whether a client may skip it. Needs a capture, which
  writes none, on an OW67B/69B or a VC871/891/915/925 PV, its clock checked
  afterwards.
- The CMS's MaxMin sub-value against the LCD's Max and Min, and what sets MAX
  or MIN: F1 set either (§9.4) — settles the sub-value's label, "Max" under MAX
  and "Min" under MIN. Needs `maxmin` twice, the LCD's three values noted. (#45)
- A CMS101's readings against its LCD (§9.4) — decides which of its steps count
  as confirmed. Needs its unverified `capture` steps, the screen read. (#45)
- Auto-detection of a CMS101 after a restart: in the one run the link did not
  reopen — decides its `detection_verified` and whether it is Verified. Needs
  `capture --steps detect`. (#45)
- The point a CMS061 sends on its top current range and over 200 µF: 600A
  and 2000µF by its manual, 600.0A and 2.000mF by UT217's — decides those
  rows' keys (`owon/specs.rs`). Needs `dca` over 200 A, `cap` over 200 µF. (#45)
- Bluetooth off and idle-off on each model (OW67B 5 min; the others not
  stated, §9.4) — decides whether a long session ends by itself. Needs a
  connected meter left idle.
- The VC925 PV's phone link while it talks to its LX-925 adapter (§9.4) —
  decides the PV steps. Needs `pv_link` on a VC925 PV with its adapter.
- "In this mode the function dial is not active", in Bluetooth (VC915-UM
  p.88, VC925-UM p.94) — decides whether their dial steps can run over
  Bluetooth. Needs the first dial step on a VC915 and a VC925 PV.
