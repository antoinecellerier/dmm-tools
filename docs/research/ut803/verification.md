# UT803 / UT804 verification

Open checks for the UT803 and UT804, issues
[#15](https://github.com/antoinecellerier/dmm-tools/issues/15) and
[#16](https://github.com/antoinecellerier/dmm-tools/issues/16).
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). The UT804 has run
every capture step but AC+DC current; no UT803 has been read.

## First UT803 report

- `dmm-cli --device ut803 capture --unverified` — one packet confirms the
  UT803 layout ([§7.4][s74] item 4) and settles most items below. Needs a
  UT803 on the UT-D04 cable, RS232 on. (#15)
- The line, 19200 7O1 by the manual ([§1.2][s12]) — decides the UT803
  `init`'s 19200 report. Needs that capture's report: the baud it records
  and the bytes' bit 7. (#15)
- Its packet rate, where the UT804 sends one about every 656 ms, or 1.63 s
  on frequency and duty cycle ([§4.2][s42]). Needs that capture's report: its
  frames' times. (#15)

## UT803 payload

- The sign (position 8 bit 2), overload (8 bit 0), HOLD (9 bit 3) and
  AUTO, AC and DC (10) ([§7.4][s74] items 2 and 4) — decides `Ut803Fields`.
  Needs `dcv_negative`, `ohm_ol`, `hold`, `acv`, `manual_range`. (#15)
- The AC and DC bits (10) on µA, mA and A — decides naming those modes
  from `coupling()` as "DC mA"/"AC mA", where today both share one trace
  and mode name. Needs `dcua`, `acua`, `dcma`, `acma`, `dca`, `aca`. (#15)
- The mode codes and range tables ([§3.4][s34], [§7.4][s74] item 4), µA as `D`
  (the app) or `C` (the SDK DLL) among them — decides `ut803_mode_info`, and
  whether it gets the UT804's range labels. Needs every mode step. (#15)
- Frequency range 0 as whole hertz, as UT803.exe draws it, and whether
  position 8 bit 3 ever sets on frequency, which the app shows as Hz
  ([§3.4][s34]) — decide that row and the bit's report. Needs `hz`. (#15)
- Whether nibble 9 bits 2-1 set for MAX and MIN, which the manual keeps off
  the wire, and nibble 8 bit 1 on a low battery ([§7.4][s74] item 2) —
  decides those flags. Needs `max_min`, and a low battery. (#15)
- Both coupling bits (AC+DC), which the manual keeps off the wire ([§5][s5]),
  or neither, read as AC — decides the `ac/dc bits` report and that name.
  Needs `acdcv`, `acv`. (#15)
- AC+DC on the µA, mA and A positions, which the manual gives with the
  AC/AC+DC key (PDF p.19) — decides the `ac/dc bits` report there and AC+DC
  current steps. Needs each with the key pressed; no step asks. (#15)
- Whether hFE reaches the wire as code E, which the manual says it doesn't
  ([§3.4][s34]) — decides that row's `hFE`, β. Needs `hfe`. (#15)
- Continuity's digit 4, which the app hides while its record keeps it
  ([§3.4][s34]) — confirms `ut803_mode_info` reading it as tenths; whole ohms
  would make readings ten times too low. Needs `cont` across a known resistor, LCD noted. (#15)

## UT804 functions

- The °F packets, code D, where sheet, manual and app agree ([§3.4][s34]) —
  decides `ut804_mode_info`'s 0xD row. Needs the °C °F position with SELECT
  for °F; no step asks. (#16)
- Whether AC/AC+DC, an AC-mode button by the manual, acts on mV: coupling 1
  or 3 on code 3 ([§3.5][s35]), or code 0, `AC_mV`, whose point only `uci.dll`
  gives ([§3.4][s34]) — decides both. Needs mV with it pressed. (#16)
- AC+DC on the µA, mA and A positions, which the manual's AC current
  procedures give with the AC/AC+DC button — decides the steps' `AC+DC µA`,
  `AC+DC mA` and `AC+DC A`. Needs `acdcua`, `acdcma`, `acdca`. (#16)

## UT804 status and digits

- Where low battery shows, if at all — status bit 3, the sheet's sign, was
  never set ([§3.6][s36]); decides a `low_battery` flag. Needs a UT804 with
  its battery symbol lit and a `debug` trace. The last item on #16. (#16)
- Digits `B`, `D`-`F` ([§3.2][s32]): the vendor zeroes `B` in nibble 4, `F` is
  in the "HI" pattern ([§8][s8]), the manual names only HI, LO. Decides
  `parse_ut804_layout`. Needs `ma_percent` above 20 mA, LCD noted. (#16)

## CH9325 bridge

- Which feature-report layout the bridge reads, the apps' or the SDK DLL's
  ([§1.2][s12]) — 2400 may be its default, so only another rate settles it;
  decides `baud_report`. Needs a UT803 streaming at 19200. (#15)
- Whether a meter needs the `0x5A` trigger start-up sends — the apps send
  nothing ([§4.2][s42]); decides whether `Ch9325::start_up` keeps it. Needs
  a dev build without it on a UT804. (#16)
- The first packet after a pause on Linux, stale or spliced — `Dmm` drops
  the queue after 250 ms unread (`Ut80xProtocol::discard_input`); confirms
  that covers it. Needs a UT804 on Linux, `capture` under a trace. (#16)
- A CH9325 on macOS, where only the CH9329 has run
  ([#2](https://github.com/antoinecellerier/dmm-tools/issues/2)): in the
  [verification backlog](../../verification-backlog.md#usb-bridges).

## Spec data

- UT803 hFE: "bo ≈10µA" is kept as printed; the manual does not define `bo`.
  Decides the note in `specs_ut803.rs`. Needs a later manual or UNI-T's word.

## Detection

- The UT803/UT804 detection row, and the CH9325's rate during detection (a
  UT803 at 19200 is not found):
  [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with).

[s12]: reverse-engineered-protocol.md#12-uart-parameters--vendor
[s32]: reverse-engineered-protocol.md#32-digit-encoding--vendor
[s34]: reverse-engineered-protocol.md#34-mode-codes-nibble-7--vendor
[s35]: reverse-engineered-protocol.md#35-acdc-indicator-nibble-8--vendor
[s36]: reverse-engineered-protocol.md#36-status-flags-nibble-9--vendor
[s42]: reverse-engineered-protocol.md#42-data-streaming
[s5]: reverse-engineered-protocol.md#5-differences-between-ut803-and-ut804
[s74]: reverse-engineered-protocol.md#74-sign-nibbles-12-14-and-the-two-model-split--vendor
[s8]: reverse-engineered-protocol.md#8-cross-reference-with-community-sources
