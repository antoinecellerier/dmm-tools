# UT8802 verification

Open checks for the UT8802 and UT8802N, issue
[#12](https://github.com/antoinecellerier/dmm-tools/issues/12). No UT8802 has
been captured: every entry below rests on uci.dll and UNI-T's programming
manual. What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). The UT8803 has its own
spec, [`../ut8803/`](../ut8803/reverse-engineered-protocol.md).

## Stream

- Whether the meter sends before its front USB key is pressed, which no
  manual says — decides step 3 of the UT8802's switch-on text. Needs the
  display's USB mark noted before and after the key. (#12)
- Streaming with no 0x5A sent ([§7.1](reverse-engineered-protocol.md#71-multi-transport-support))
  — decides whether `Ut8802Protocol::init` must send a trigger. Needs the
  CP2110 cable and `dmm-cli --device ut8802 capture`, which keeps every frame. (#12)
- Frames of exactly 8 bytes, back to back ([§3.1](reverse-engineered-protocol.md#31-frame-format))
  — decides the extractor and detection's two-adjacent-frames rule. Needs
  that capture. (#12)
- The frame rate, which no source gives — decides whether one LCD update is
  one frame. Needs that capture's frame times. (#12)
- Whether a stray `0x5A` changes the stream: uci.dll sends it only on the
  QinHeng path ([§4.3](reverse-engineered-protocol.md#43-primary-init-fun_1001d360)),
  and the driver sends none — settles whether it is harmless. Needs a hidapi
  script or a dev build. (#12)

## Positions and units

- Whether the meter sends a position outside the table during a dial turn,
  power-up or power-down — decides whether two in a row is enough for
  `request_measurement`'s report. Needs a trace across a dial turn. (#12)
- Each dial position's code against the 35 in [§3.3](reverse-engineered-protocol.md#33-position-code-table----known--vendor)
  — decides `POSITION_TABLE` and the extractor's valid codes. Needs every
  capture step, and each dial position of the V, A and Ω groups under
  `extra`. (#12)
- Position 0x16: the programming manual's "DC 2A" against the dial's DC
  20 A (§3.3) — decides `POSITION_TABLE`'s `2A` label. Needs `dca`. (#12)
- A UT8802E's frames, its manual printing the UT8802N's dial, keys and
  ranges — decides whether it is listed beside the UT8802N. Needs a UT8802E
  and the same capture. (#12)
- Range-relative digits: a 200 mV reading arriving as "123.45" mV, 1.234 kΩ
  on the 2 kΩ range as "1.234" (§3.3) — decides the prefixes in
  `POSITION_TABLE`'s units. Needs `dcv` on 200 mV and a known resistor. (#12)

## Digits

- Digit order, MSD in byte 4's low nibble, and the point in byte 5's ([§3.2](reverse-engineered-protocol.md#32-display-encoding----vendor))
  — decides `parse_measurement`'s nibble order. Needs any reading with
  distinct digits, noting the LCD. (#12)
- Overload: byte 6 bit 6, 0x0C nibbles, both or neither, and when bit 5
  (over-range) sets (§3.2, [§3.5](reverse-engineered-protocol.md#35-byte-6-status-flags----vendor))
  — decides whether a 0x0C nibble means OL. Needs `ohm` with leads open. (#12)
- Which nibble a blank leading digit sends, 0x0 or another (§3.2) — decides
  `bcd_to_char` and the extractor's valid nibbles. Needs a reading under
  10000 counts. (#12)
- Byte 6 bit 7 on a negative reading, byte 7 bit 7 clear (§3.2) — confirms
  the sign comes from byte 6, as uci.dll reads it. Needs `dcv_negative`. (#12)

## Flags

- HOLD, REL, MAX, MIN at byte 6 bits 4, 3, 1, 0, AUTO on bit 2 clear (§3.5)
  — decides the byte `parse_measurement` reads. Needs `hold`, `rel`,
  `max_min`; for AUTO on a dial-ranged meter, `dcv_200`, `cap` and `hz`. (#12)

## Other bytes

- What byte 4's high nibble carries, which uci.dll never reads ([§3.2](reverse-engineered-protocol.md#32-display-encoding----vendor));
  a `frame byte 4` report says it is set — decides whether a field there
  gets documented and its report silenced. Needs any capture. (#12)
- What byte 7 bits 0-6 carry, which uci.dll never uses ([§3.6](reverse-engineered-protocol.md#36-byte-7-error-flag----vendor));
  a `frame byte 7` report says they are set — decides whether a field there
  gets documented and its report silenced. Needs a capture across modes. (#12)
- When byte 7 bit 7, the error flag, sets, and what digits come with it
  (§3.6; the manuals show `ERR` for a bad thyristor) — decides whether it
  becomes a reading state. Needs an SCR trace with the gate lead off, which
  the `scr` step doesn't ask for. (#12)
- Byte 5 bits 4-5: the diode and SCR direction values, and anything outside
  them ([§3.4](reverse-engineered-protocol.md#34-byte-5-flags-bits-4-5----vendor))
  — decides whether they stay unread elsewhere. Needs `diode`, `scr`. (#12)

## Detection

- The UT8802 detection row, and whether a streaming meter on Linux HID reads
  behind the LCD: [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with)
  and the verification backlog's [streaming](../../verification-backlog.md#reading-and-streaming) section.

## Vendor sources

- Whether UNI-T's general-purpose PC software ([backlog](../../verification-backlog.md#vendor-sources)),
  listed among the UT88 results, drives a UT8802 and how it decodes it —
  could settle several items before a capture. Needs the download unpacked;
  no meter. (#12)
