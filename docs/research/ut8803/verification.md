# UT8803 verification

Open checks for the UT8803 and UT8803E, issue
[#3](https://github.com/antoinecellerier/dmm-tools/issues/3).
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). No UT8803 has been
read yet: everything below comes from UNI-T's uci.dll and manuals.

## First report

- `dmm-cli --device ut8803 capture --unverified` — its report keeps every
  frame the meter sent, with its time, and settles most items below. (#3)

## Framing and stream

- A real frame through `frame::extract_frame_ut8803`: 21 bytes, `AB CD`, type
  `02`, the sum of bytes 0-18 big-endian ([§2.3](reverse-engineered-protocol.md#frame-format))
  — decides the extractor. Needs the first report. (#3)
- That the meter streams with nothing sent (§2.4, §2.5) — decides `init`
  sending nothing. Needs the first report. (#3)
- What frame byte 2 carries: zero, a length, a sequence ([§2.3](reverse-engineered-protocol.md#payload-layout))
  — decides whether the parser reads it. Needs the first report's frames in several modes. (#3)
- Frames per second against the manual's 2-3 LCD updates (§2.5) — settles
  §8's sampling-rate row. Needs the first report's frame times. (#3)
- Whether a stray `0x5A` changes the stream (§1.3) — settles §1.3's last
  sentence; the driver sends none. Needs a hidapi script or a dev build. (#3)
- Whether the UT8803E sends before REL/USB is pressed, and a short or a long
  press: its manual names the key "Relative value/USB connection" (printed
  p. 7) and gives no steps — decides step 3 of `activation-ut8803`. Needs the meter. (#3)

## Modes and ranges

- Each dial position's mode byte against the 23 codes of
  [§4.2](reverse-engineered-protocol.md#42-ut8803ut8803n-position-coding-high-d8-d15)
  — decides `POSITION_TABLE`. Needs every capture step. (#3)
- The range byte, `0x30`-`0x36`, per mode and range (§2.3, §5), inductance's µH
  at range 0 first — decides `display_unit`'s prefixes. Needs readings on
  several ranges of each function, noting the LCD's unit. (#3)
- The range byte on each equivalent-resistance row, 60 Ω to 2 MΩ, in L-R and C-R
  (§5) — decides `display_unit`'s Ω arm for 0x0D/0x10, k from range 1. Needs
  `ind_r` and `cap_r` on each range, noting the LCD's unit. (#3)
- Which dial position, µA or mA, reads the 6 mA row, and in what unit (§5) —
  decides the current modes' fixed prefixes. Needs `dcua`/`dcma` (or AC) near
  6 mA. (#3)

## Display

- What the five display bytes hold: ASCII digits, point, spaces, NULs, `OL`,
  or binary (§2.3, payload layout) — decides the parser's display check and float parse.
  Needs the first report and `ohm` (OL). (#3)
- Whether a negative reading spells `-` in the display field too — settles
  the spec's display bytes (§2.3); the parser signs the value and digits from
  bit 3 either way. Needs `dcv_negative`. (#3)
- How SCR's `ERR` arrives: spelled in the display bytes, or digits with the
  error flag (§2.3) — decides the display check, which refuses `E`/`R` as an
  invalid frame, and the flag, not surfaced. Needs `scr`, gate lead off. (#3)

## Flags

- HOLD, REL, MIN, MAX, AUTO (inverted), OL and sign against §2.3's bit table —
  decides the bits `parse_measurement` reads. Needs `dcv_negative`, `ohm`, and
  HOLD, REL, MAX/MIN and RANGE pressed: no capture step covers them. (#3)
- Whether flag bytes 14-18 carry a `0x30` prefix, as the range byte does —
  decides `POSSIBLE_ASCII_PREFIX`, which keeps bits 4-5 unreported. Needs any
  capture. (#3)

## Detection

- The UT8803 detection row, and the Linux HID check at `--interval-ms 2000`:
  [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with)
  and the backlog's [streaming section](../../verification-backlog.md#reading-and-streaming).

## Vendor sources

- UT8803E Software V1.1's `UT8803.msi`, inside an InstallShield `Setup.exe`
  we could not unpack (approach doc) — hash-compare any uci.dll in it with SDK
  V2.3's; decides whether the spec covers the shipping app. Needs an
  InstallShield extractor.
