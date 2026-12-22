# UT71 / Voltcraft VC9x0 verification

Open checks for the UT71A–E and the Voltcraft VC920, VC940 and VC960,
issues [#22](https://github.com/antoinecellerier/dmm-tools/issues/22) and
[#23](https://github.com/antoinecellerier/dmm-tools/issues/23).
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). A UT71D has run
every capture step it has but AC+DC current (#22); no UT71A/B/C/E or
VC9x0 has been read.

## Cables

- The bridge in Voltcraft's USB adapter 120317, CH9325 (`1A86:E008`) as in
  a UT71D's cable, or HE2325U (`04FA:2490`) (§1.1) — the HE2325U has no
  transport match and no udev rule. Needs `lsusb` with the adapter. (#23)
- A UT71 over the UT-D07A Bluetooth adapter: in the [UT-D07B verification
  list](../ut-d07b/verification.md#meters-behind-the-adapter).

## Functions

- Code E packets from a UT71E or VC940: their point, after digit 4 in the app
  (§3.2; community sources differ, [§7][xref]), VA and cos φ (§3.1), the blue
  key's frequency view on W (§3.2) — decides the Power mode. Needs `power`. (#22, #23)
- That a VC9x0 never sends code 0 (AC mV), as a UT71D does not (§3.2) —
  decides whether it stays an unknown mode in `ut804_mode_info`. Needs every
  function swept on a VC9x0. (#23)
- How a VC920/960 sends duty cycle: Voltcraft's 2005 app has no duty case, its
  V3.00 app reads Hz with the sign bit (§4.3), as a UT71D sends it (§3.4) —
  decides the override per model. Needs `duty` on a VC920/960. (#23)
- A VC9x0's sign, in status bit 2 by Voltcraft's V3.00 app and in bit 3 by
  the Conrad sheets (§3.4, §4.3) — decides the sign read for the VC920 family.
  Needs a negative DC V reading on a VC9x0. (#23)

## Ranges

- AC V range 4, 1000 V on a UT71 and 750 V on a VC9x0 (§3.5) — decides
  `range_label`'s VC920 case. Needs `acv` with RANGE stepped to the top range,
  leads open, on each brand. (#22, #23)
- The UT71A/B's range codes, at half the C/D/E's full scales (§3.5) — decides
  `ut71ab_range_label`. Needs the function steps on a UT71A/B. (#22)
- The codes sent at 4000 counts with RANGE held at power-on, and on a VC9x0's
  Ω (§3.1, §3.5; the blue key's are seen) — decides their labels. Needs `ohm`
  after RANGE at power-on, and `ohm` on a VC9x0. (#22, #23)

## Digits and overload

- A last reading under a new function's unit: a UT71D put from DC mV to Hz sent
  `36551` as mV, then `36565` once as Hz — decides whether this layout needs a
  filter. Needs `debug`, blue key pressed on mV with a signal applied. (#22)
- Digits `B`, `D`-`F`, overload patterns other than `A A 0 C A`, and HI,
  against the LCD (§3.1; Voltcraft's 2005 app has no LO, §4.3) — decides the
  overload read. Needs `ma_percent` above 20 mA. (#22, #23)

## Buttons

- PEAK HOLD on the wire (§3.4) — decides its flag, if any. Needs PEAK HOLD
  pressed on a ranged function and a trace; no step asks for it. (#22, #23)

## Capture steps

- AC+DC on the µA, mA and A positions, which the UT71 manual's ACA procedure
  gives with the yellow button (§3.3; µA sent coupling 3, its LCD not noted) —
  decides those steps' mode names. Needs `acdcua`, `acdcma`, `acdca`. (#22)
- Whether a VC9x0 of the 2009 manual ranges manually on RANGE/SETUP, as the
  2005-2006 manuals say; the 2007 calibration calls it RANGE (§4.2) — decides
  the VC920's `manual_range`, `max_min`, `auto_range` steps. Needs a VC9x0. (#23)

## Detection

- The CH9325 detection row, which claims a UT71 or VC9x0 as a UT804:
  [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with).

[xref]: reverse-engineered-protocol.md#7-cross-reference-with-community-sources
