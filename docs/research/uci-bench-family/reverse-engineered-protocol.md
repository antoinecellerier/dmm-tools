# UCI Bench DMM Family: Reverse-Engineered Protocol Specification

Extension of the [UT8803 protocol specification](../ut8803/reverse-engineered-protocol.md)
to cover the remaining UCI bench DMM models.

Based on:
- UT8803E Programming Manual V1.1 (UNI-T), and its Chinese original
  (万用表、毫伏表编程手册 V1.1, which UNI-T's Chinese site files as "UT804编程手册
  REV.2")
- UNI-T SDK V2.3 (uci.dll)
- Ghidra decompilation of uci.dll (451K lines)
- Ghidra decompilation of UNI-T's standalone UT803.exe and UT804.exe
  (2026-04-10; USB and RS232 handlers 2026-09-16) — CH9325 report layout
  and receive framing (§2.3, §4); analysis in
  `../ut803/reverse-engineered-protocol.md`
- Issue #16 — a UT804's CH9325 reports and range nibbles (§4.2, §6.2;
  dated in `../ut803/reverse-engineered-protocol.md` §9)

Community sources appear only in §9.

Confidence levels:
- **[KNOWN]** -- documented in official UNI-T programming manual
- **[VENDOR]** -- confirmed by analyzing UNI-T's official SDK/software
- **[DEDUCED]** -- logical inferences from available evidence
- **[UNVERIFIED]** -- requires real device testing to confirm
- **[MANUAL]** -- from per-model user manual or datasheet

---

## 1. UCI Protocol Layer (Shared)

All models in this family share the UCI (United Communication Interface)
protocol layer. The shared protocol details -- DMFRM struct, `data?;`
and `disp?;` commands, 64-bit flags word, functional/position coding,
and unit tables -- are fully documented in
[docs/research/ut8803/reverse-engineered-protocol.md](../ut8803/reverse-engineered-protocol.md).

This document covers only what differs from or extends the UT8803 spec:
- Transport variants (CP2110 vs QinHeng HID vs serial)
- UT8802 wire protocol (0xAC 8-byte BCD frames)
- QinHeng HID initialization
- Serial transport (UT805A)
- Per-model coding and range tables

---

## 2. Transport Variants

### 2.1 Overview -- [KNOWN]

The UCI bench DMMs use three different USB-to-serial transports:

| Transport | USB VID:PID | Models | Init in uci.dll |
|-----------|-------------|--------|-----------------|
| CP2110 (Silicon Labs) | 0x10C4:0xEA80 | UT8802, UT8803 | FUN_1001d460 |
| QinHeng HID (CH9325) | 0x1A86:0xE008 | UT632, UT803, UT804 | FUN_1001d360 / FUN_1001d270 |
| Serial (USB-to-COM) | N/A (COM port) | UT805A | CSerialPort class |

For these HID cables the programming manual gives the USB IDs only. The
CP2110 name comes from
the feature reports the DLL sends (§4.6), the CH9325 name from community
sources (§4.5).

### 2.2 Connection Dispatch -- [VENDOR]

From `FUN_1001ef50` (line 25322) in uci.dll:

```
1. Read USB VID/PID from device info struct
2. If VID=0x10C4, PID=0xEA80 (CP2110):
   a. Run CP2110 init (FUN_1001d460)
   b. Sleep 500ms
   c. Set device_type = 4 (UT8802)
   d. Probe: try 2 reads within 300ms
   e. If probe fails:
      - Re-init CP2110
      - Set device_type = 5 (UT8803)
      - Probe with 2000ms timeout
   f. If still fails: abort
3. If VID=0x1A86, PID=0xE008 (QinHeng):
   a. Run primary QinHeng init (FUN_1001d360, with 0x5A trigger)
   b. Sleep 500ms
   c. Set device_type = 0 (UT632)
   d. Probe: try 2 reads within 300ms
   e. If probe fails:
      - Run fallback QinHeng init (FUN_1001d270, no trigger)
      - Sleep 500ms
      - Set device_type = 1 (UT803)
      - Probe with 300ms timeout
   f. If still fails: abort
4. Any other VID/PID: reject
```

**Device type values** (stored at offset 0x10 from connection context):

The values are the indexes of the DLL's model table (0x10222058), and
`FUN_1001d200` picks the init from them.

| Value | Model | Init | Frame parser |
|-------|-------|------|--------------|
| 0 | T632 | QinHeng primary (2400 baud, trigger) | FUN_1001d960 |
| 1 | T803 | QinHeng fallback (19200 baud) | FUN_1001db70 |
| 2 | T804 | QinHeng primary | FUN_1001de60 |
| 3 | T805A | none in `FUN_1001d200` | — |
| 4 | T8802 | CP2110 | 0xAC 8-byte, FUN_1001e0a0 |
| 5 | T8803 | CP2110 | 0xABCD 21-byte, FUN_1001e5f0 |

### 2.3 Frame Auto-Detection -- [VENDOR]

All CP2110 data goes through one frame discriminator (`FUN_1001eb30`, line
25103). While probing, it detects the wire format from the frame header, as
below; afterwards it takes only the header of the type it found:

```
Scan incoming HID data for header bytes:
  - If first byte == 0xAC:
      → UT8802 format (8-byte frame)
      → Log: "[UT880X] Parse is UT8802"
  - If first byte == 0xAB AND second byte == 0xCD:
      → UT8803 format (21-byte frame)
      → Log: "[UT880X] Parse is UT8803"
  - Otherwise: unknown (-1)
```

QinHeng data never reaches that discriminator. The receive routine
`FUN_1001d6b0` (VA 0x1001D6E6-0x1001D6FC) calls it only for types 4 and 5
or when a flag is set that only the CP2110 path sets (`FUN_1001ef50`,
`FUN_1001f4f0`). For the QinHeng cable it takes the UART bytes out of the
`0xF0`+length reports and picks the parser by the shape of the data, not
by the stored type (VA 0x1001D8BA-0x1001D8FD):

| Shape | Parser |
|-------|--------|
| A report with 7 or more payload bytes | UT803, `FUN_1001db70` |
| One-byte reports up to CR, at least ten with a `q` among them: exactly four leading bytes with bits 4 and 5 set (an ASCII digit has them), byte 4 `A`, `B` or `C`, byte 7 `q` or `;` | UT632, `FUN_1001d960` ([ut632 spec §4](../ut632/reverse-engineered-protocol.md#4-wire-format-as-far-as-it-follows)) |
| One-byte reports up to CR with no `q`: more than four such leading bytes, or nine bytes | UT804, `FUN_1001de60` |

`FUN_1001c0d0` makes the second and third choices. **The UT803 and UT804
meters do NOT use 0xAC or 0xABCD format.**

Ghidra decompilation of the standalone UT803.exe and UT804.exe PC
software (2026-04-10) was first read as a **14-byte LCD segment
protocol** (FS9721/FS9922 family), from two `CMP EBX, 14` loops in a HID
data handler (UT803: VA 0x55D0C1/0x55D0F0; UT804: VA 0x560BC1/0x560BF0),
the string `"123456789ABCDE"` (UT804: VA 0x560CC0; UT803.exe has none,
and its VA 0x55F091 lies inside the runtime's hex-digit table) and
UT804.exe's 7-segment table. **Corrected 2026-09-16:** those handlers
belong to a `Read` button the user cannot reach. The apps'
`USB Connect` and RS232 handlers take **11-byte packets ending CR LF**
with structured data, and UT803.exe has no 7-segment decoder
(`../ut803/reverse-engineered-protocol.md` §2). The UT803 manual
documents RS-232 at 19200/7/Odd [MANUAL].

---

## 3. UT8802 Wire Protocol -- [VENDOR]

### 3.1 Frame Format

The UT8802 uses a simpler wire format than the UT8803:

```
+------+------+------+------+------+------+------+------+
| 0xAC | pos  | d4d5 | d2d3 | x d1 | dirdp| stat | err  |
+------+------+------+------+------+------+------+------+
 byte 0 byte 1 byte 2 byte 3 byte 4 byte 5 byte 6 byte 7
```

| Byte | Field | Extraction | Purpose |
|------|-------|------------|---------|
| 0 | Header | Must equal `0xAC` | Frame sync |
| 1 | Position | Raw byte | Rotary switch position code (0x01-0x2D) |
| 2 | Digits 4-5 | High nibble (`>>4`): digit 4; Low nibble (`&0xF`): digit 5 (LSD) | Display digits |
| 3 | Digits 2-3 | High nibble (`>>4`): digit 2; Low nibble (`&0xF`): digit 3 | Display digits |
| 4 | Digit 1 | Low nibble (`&0xF`): digit 1 (MSD); High nibble: unused | Most significant digit |
| 5 | DP + Flags | Low nibble (`&0xF`): decimal point position (0-4); Bits 4-5 (`>>4 & 3`): diode/SCR probe direction; Bits 6-7: never read [VENDOR] | Decimal placement + probe direction |
| 6 | Status + Sign | Each bit read separately (§3.5) | MIN, MAX, AUTO (inverted), REL, HOLD, over-range, OL; bit 7 polarity (1=negative) |
| 7 | Error | Bit 7 (`>>7`) only (§3.6) | Error flag; bits 0-6 never used [VENDOR] |

**Frame size**: Fixed 8 bytes. No length byte, no checksum. [VENDOR]

**Validation**: The vendor parser checks: non-null buffer, length >= 8,
header byte 0xAC, position code valid in FUN_1001c7b0, and decimal point
position < 5 (uci_dll_decompiled.txt:24709-24726). A frame failing any of
these is not skipped silently: the parser returns -1116 (`0xFFFFFBA4`),
which its caller passes up as a failed read. There is no checksum
verification and no per-nibble digit validation. [VENDOR]

### 3.2 Display Encoding -- [VENDOR]

The 5 display nibbles are extracted MSD-first (vendor stack slots at
uci_dll_decompiled.txt:24714-24719):
1. Byte 4 low nibble → digit 1 (most significant)
2. Byte 3 high nibble → digit 2
3. Byte 3 low nibble → digit 3
4. Byte 2 high nibble → digit 4
5. Byte 2 low nibble → digit 5 (least significant)

Byte 4's high nibble is never read.

**Nibble-to-ASCII conversion**: the vendor blindly adds 0x30 to every
nibble (uci_dll_decompiled.txt:24753-24760); only the *first* character
is blanked to space when its nibble is 0. Earlier claims that 0x0A maps
to `'0'` and 0x0C to `'L'` are not supported by the vendor code — the
`'L'` in overload displays comes from a literal string (see below).
What non-decimal nibble values the device actually sends (blank digits,
overload) is [UNVERIFIED].

**Decimal point insertion**: The decimal point position from byte 5 low
nibble determines where `'.'` is inserted: position 1 = one digit after
the point, and so on up to 4. The `'.'` character is inserted at
`(end_of_digits - decimal_position)` whatever the position, so at 0 the
vendor's display string ends in `'.'`; the value is an integer. [VENDOR]

**Overload detection**: Byte 6 bit 6 is the sole overload mechanism:
when set, the vendor skips the atof, stores a sentinel value, and
replaces the display with the literal `"  0L "`
(uci_dll_decompiled.txt:24806-24821). Digit nibbles are not involved.
[VENDOR]

**Sign**: Byte 6 bit 7 determines polarity. When set, the parsed
numeric value is negated (multiplied by -1.0). The digit string never
carries a sign: the vendor passes the bit to its string builder as a
separate argument (`FUN_1001c950`, line 24813). [VENDOR]

### 3.3 Position Code Table -- [KNOWN] + [VENDOR]

The UT8802 uses combined function+range position codes, unlike the
UT8803 which separates mode and range bytes.

**From the programming manual** (page 10, `DMFR.Flags` high 32-bit
D8-D15 for `disp?;` command):

| Code | Position | Category |
|------|----------|----------|
| 0x01 | DC voltage 200mV | Voltage |
| 0x03 | DC voltage 2V | Voltage |
| 0x04 | DC voltage 20V | Voltage |
| 0x05 | DC voltage 200V | Voltage |
| 0x06 | DC voltage 1000V | Voltage |
| 0x09 | AC voltage 2V | Voltage |
| 0x0A | AC voltage 20V | Voltage |
| 0x0B | AC voltage 200V | Voltage |
| 0x0C | AC voltage 750V | Voltage |
| 0x0D | DC current 200uA | Current |
| 0x0E | DC current 2mA | Current |
| 0x10 | AC current 2mA | Current |
| 0x11 | DC current 20mA | Current |
| 0x12 | DC current 200mA | Current |
| 0x13 | AC current 20mA | Current |
| 0x14 | AC current 200mA | Current |
| 0x16 | DC current 2A | Current |
| 0x18 | AC current 20A | Current |
| 0x19 | Resistance 200 ohm | Resistance |
| 0x1A | Resistance 2k ohm | Resistance |
| 0x1B | Resistance 20k ohm | Resistance |
| 0x1C | Resistance 200k ohm | Resistance |
| 0x1D | Resistance 2M ohm | Resistance |
| 0x1F | Resistance 200M ohm | Resistance |
| 0x22 | Duty ratio | Duty |
| 0x23 | Diode | Diode |
| 0x24 | Continuity | Continuity |
| 0x25 | hFE | hFE |
| 0x27 | Capacitance nF | Capacitance |
| 0x28 | Capacitance uF | Capacitance |
| 0x29 | Capacitance mF | Capacitance |
| 0x2A | SCR (thyristor) | SCR |
| 0x2B | Frequency Hz | Frequency |
| 0x2C | Frequency kHz | Frequency |
| 0x2D | Frequency MHz | Frequency |

**Gaps in the position code space** (unmapped, return 0xFF = invalid):
0x02, 0x07, 0x08, 0x0F, 0x15, 0x17, 0x1E, 0x20, 0x21, 0x26.

**Against the dial** [MANUAL]. The UT8802N and UT8802E user manuals print
one dial of 30 positions, one per range and labelled with the range alone:
hFE; SCR; V⎓ 200m, 2, 20, 200, 1000; V~ 750, 200, 20, 2; A~ 2m, 20m, 200m,
20; A⎓ 20, 200m, 20m, 2m, 200µ; F; Hz %; diode; continuity; Ω 200M, 2M,
200k, 20k, 2k, 200. They account for all 35 codes: the single F position
for the three capacitance codes, the single Hz % position for the three
frequency codes and, with SELECT, duty; so none of the gaps above is a dial
position on those two models. The keys are HOLD, SELECT, MAX/MIN, REL,
backlight and USB; there is no RANGE key.

**0x16 conflicts with the dial.** The programming manual, English and
Chinese, calls it "DC 2A". Neither user manual has a 2 A range: the A⎓
group and the DC current table run 200 µA, 2 mA, 20 mA, 200 mA, 20 A, as
0x18 is "AC 20A". Which the meter means by 0x16 is [UNVERIFIED]; the digits
and the point are the meter's either way
([verification](verification.md#positions-and-units)).

**Cross-reference with decompilation** (FUN_1001c7b0, line 23234):

The switch statement maps position codes to abstract functional codes:

| Position Codes | Functional Code | Function |
|----------------|-----------------|----------|
| 0x01,0x03-0x06 | 0 (Voltage) | DC Voltage ranges |
| 0x09-0x0C | 0 (Voltage) | AC Voltage ranges |
| 0x0D,0x0E,0x10-0x14,0x16,0x18 | 9 (Current) | DC/AC Current ranges |
| 0x19-0x1D,0x1F | 1 (Resistance) | Resistance ranges |
| 0x22 | 11 (Duty) | Duty ratio |
| 0x23 | 2 (Diode) | Diode test |
| 0x24 | 3 (Continuity) | Continuity test |
| 0x25 | 8 (hFE) | Transistor hFE |
| 0x27-0x29 | 4 (Capacitance) | Capacitance ranges |
| 0x2A | 12 (SCR) | Thyristor test |
| 0x2B-0x2D | 5 (Frequency) | Frequency ranges |

Note: The decompiled switch statement matches the programming manual
exactly, confirming the position code assignments. [VENDOR]

**Unit magnitude per position** -- **Resolved from vendor [VENDOR]**
(2026-07 review):

The five display digits are **range-relative**, not absolute. With a
decimal-point position of 0-4 the smallest magnitude the frame can carry
is 0.0001, so 10 nF (1e-8 F) or 1.5 MHz cannot be expressed in the base
unit at all — the position code supplies the SI prefix.

`FUN_1001cd30` (uci_dll_decompiled.txt:23603) maps the position code to a
UnitMag index, which the vendor renders through `FUN_1001cec0`
(line 23704). Index semantics are the same `n/u/m/std/K/M/G` scale the
UT8803 uses for its D12-D14 field:

| UnitMag | Prefix | Position codes |
|---------|--------|----------------|
| 0 | n | 0x27 |
| 1 | µ | 0x0D, 0x28 |
| 2 | m | 0x01, 0x0E, 0x10-0x14, 0x29 |
| 3 | (none) | all others (default) |
| 4 | k | 0x1A-0x1C, 0x2C |
| 5 | M | 0x1D, 0x1F, 0x2D |

Base units come from `FUN_1001cf30` (line 23729): 0=V (0x01, 0x03-0x06,
0x09-0x0C, 0x23, 0x2A), 1=A (0x0D, 0x0E, 0x10-0x14, 0x16, 0x18),
2=Ω (0x19-0x1D, 0x1F, 0x24), 3=Hz (0x2B-0x2D), 7=F (0x27-0x29),
8=hFE (0x25; the programming manual: "unit is β"), 9=% (0x22).

So "1.234" on the 2 kΩ position is 1.234 kΩ, and a 200 mV reading is in
millivolts. The vendor's UT8803 parser resolves its units the same way
(`FUN_1001cdc0` + `FUN_1001cff0`). Not yet seen on a meter
([verification](verification.md#positions-and-units)).

### 3.4 Byte 5 Flags (Bits 4-5) -- [VENDOR]

Byte 5 bits 4-5 (`>>4 & 3`, `local_2d` at uci_dll_decompiled.txt:24728)
are consumed **only** as diode/SCR probe-direction indicators
(uci_dll_decompiled.txt:24777-24800, printed as `diodeDirectio` in the
debug format at line 24865-24868). They are **not** AC/DC coupling — an
earlier reading of the decompile conflated them with the status word's
ACDC field, which actually comes from a position-code lookup
(`FUN_1001ca30`, lines 23411-23445):

| FUN_1001ca30 result | Meaning | Position codes |
|---------------------|---------|----------------|
| 2 | DC | 0x01, 0x03-0x06, 0x0D, 0x0E, 0x11, 0x12, 0x16 |
| 1 | AC | 0x09-0x0C, 0x10, 0x13, 0x14, 0x18 |
| 0 | neither | everything else |

What byte 5 bits 4-5 contain outside diode/SCR positions is
[UNVERIFIED] — the vendor never reads them there.

What they set in the high status word, which the programming manual
names D2 "from right to left" and D3 "from left to right" [KNOWN]:

| Position | Value 0 | Value 1 | Values 2, 3 |
|----------|---------|---------|-------------|
| 0x23 Diode | D2 and D3 | D2 | neither |
| 0x2A SCR | neither | D2 | neither |

Every other position clears both. [VENDOR]

### 3.5 Byte 6 Status Flags -- [VENDOR]

Byte 6 carries the sign bit and the status flags. The parser turns it
into a bitset and takes each flag from it; the debug format string names
the fields:

```
"ACDC:%s,dotpos:%d,fun:%d,isauto:%d,ismax:%d,ismin:%d,ishold:%d,isrel:%d,isOL:%d,diodeDirectio:0x%x"
```

Bit assignments, from `FUN_1001e0a0`'s status-word construction and the
debug format (how they were read: approach doc, "Byte 6 or byte 7"):

- **Bit 0**: MIN → D29
- **Bit 1**: MAX → D28
- **Bit 2**: AUTO, **inverted logic** (bit clear = auto ON) → D6
- **Bit 3**: REL → D30
- **Bit 4**: HOLD → D31
- **Bit 5**: Over-range → D18
- **Bit 6**: OL → D7
- **Bit 7**: Sign/polarity (1 = negative) → D19. Vendor multiplies the
  parsed float by -1 when set.

The programming manual's 50.23 Hz example (`flags = 0x2013345`) has D6
set, auto range, and every other flag clear [KNOWN]. [VENDOR]. Not yet
seen on a meter ([verification](verification.md#flags)).

### 3.6 Byte 7 Error Flag -- [VENDOR]

Byte 7 bit 7 goes to the high status word's D0, the programming manual's
"Error flag: 1: the current data error or the current display Err". Bits
0-6 are never used. [VENDOR] What the meter sends there is
[UNVERIFIED].

### 3.7 Status Word Construction -- [VENDOR]

The parser builds a 32-bit status word at `param_4 + 0x14` matching the
common status bit layout from the programming manual (section 3.2 of
the UT8803 protocol doc). The flag format string confirms:

| Bits | Field | Extraction |
|------|-------|------------|
| D0-D3 | FuncCode | From FUN_1001c7b0 (position → function lookup) |
| D4-D5 | ACDC | From `FUN_1001ca30(position)` — see §3.4 |
| D6 | AutoRange | From byte 6 bit 2 (**inverted**) |
| D7 | OverLoad | From byte 6 bit 6 — see §3.2 |
| D8-D11 | UnitType | From FUN_1001cf30 (position → unit lookup) |
| D12-D14 | UnitMag | From FUN_1001cd30 (position → prefix lookup) |
| D18 | Over-range | From byte 6 bit 5 — see §3.5 |
| D19 | Minus | From byte 6 bit 7 (sign/polarity) — see §3.5 |
| D24-D27 | DotPos | From byte 5 low nibble (decimal position) |
| D28 | MAX | From byte 6 bit 1 — see §3.5 |
| D29 | MIN | From byte 6 bit 0 — see §3.5 |
| D30 | REL | From byte 6 bit 3 — see §3.5 |
| D31 | HOLD | From byte 6 bit 4 — see §3.5 |

D16 is always set; D20-D23 are left as the caller zeroed them. The high
32-bit status word (at `param_4 + 0x18`) carries the error flag from byte
7 bit 7 in D0 (§3.6), D2-D3 from byte 5 bits 4-5 (§3.4) and the position
code in D8-D15.

---

## 4. QinHeng HID Init -- [VENDOR]

### 4.1 CH9325 Feature Report Format

The DLL configures the bridge with one 10-byte feature report (§4.3,
§4.4): report ID `0x00`, the baud rate as a little-endian word in bytes
1-2, `0x03` in byte 3, zeros after. The UT803/UT804 standalone apps send
the rate the same way with `0x03` in byte 5 instead
(`../ut803/reverse-engineered-protocol.md` §1.2). The meaning of `0x03`
and of the other bytes is not determined from the binaries [UNVERIFIED].
The DLL uses two rates, 2400 and 19200.

*The byte table that stood here until 2026-09-16 came from community
sources; it is compared in §9.*

### 4.2 CH9325 HID Data Framing

**Different from CP2110 and CH9329.** All HID reports are **8 bytes**.

**RX (device→host)**: first byte = `0xF0 + payload_length`, then up to
7 payload bytes, zero-padded to 8 bytes total.
Example: `F2 35 41 00 00 00 00 00` = 2 bytes of UART data (0x35, 0x41).

Vendor evidence: the UT803/UT804 apps' USB data handlers read the
payload length from the low hex digit of each report's first byte and
end a packet at the first report without payload
(`../ut803/reverse-engineered-protocol.md` §2.2); the DLL
tests bytes for a high nibble of 0xF with a nonzero low nibble
(FUN_1001fcc0, FUN_1001b970, called from the receive routine of §2.3). Issue #16's cable
returned 8-byte reports.

**TX (host→device)**: no vendor code builds a CH9325 transmit report —
the DLL writes its 0x5A byte raw (§4.3). The TX framing is
community-sourced (§9).

**Max 7 UART bytes per HID report** (vs 63 for CP2110/CH9329). This
means protocol frames span multiple HID reports and must be reassembled.

### 4.3 Primary Init (FUN_1001d360)

Used as the first attempt for QinHeng devices (VID 0x1A86, PID 0xE008):

```
1. Send 10-byte feature report via HidD_SetFeature:
   [0x00, 0x60, 0x09, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
   → Baud rate: 0x0960 = 2400 baud, config byte: 0x03

2. Send 0x5A trigger byte (1000ms timeout) — FUN_1002a4d0 hands the
   single byte to WriteFile on the HID handle (FUN_1002a500), with no
   CH9325 length header

3. Set HID input buffer count to 64 (HidD_SetNumInputBuffers)

4. Set application buffer size to 512 bytes
```

**Feature report encoding**: The 10-byte buffer is constructed from
`local_20 = 0x3096000` (LE qword) + `local_18 = 0` (16 bits). Byte
layout: `00 60 09 03 00 00 00 00 00 00`. Bytes 1-2 = 0x0960 =
**2400 baud**. The disassembly agrees (VA 0x1001D38F-0x1001D3AD): the
word 0x0960 lands at byte 1 and `0x03` at byte 3. The fallback report
is built the same way with 0x4B00 (VA 0x1001D2B2-0x1001D2CD).

The UT803/UT804 standalone apps send the same rate with `0x03` two bytes
further on, `xx 60 09 00 00 03 00 00 00 00` — see
`../ut803/reverse-engineered-protocol.md` §1.2. Which layout the CH9325
reads is [UNVERIFIED].

### 4.4 Fallback Init (FUN_1001d270)

Used when primary init fails to receive data within 300ms:

```
1. Send 10-byte feature report via HidD_SetFeature:
   [0x00, 0x00, 0x4B, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
   → Baud rate: 0x4B00 = 19200 baud, config byte: 0x03

2. No trigger byte sent

3. Set HID input buffer count to 64

4. Set application buffer size to 512 bytes
```

**Key differences from primary**:
- **19200 baud** instead of 2400 baud
- No 0x5A trigger byte -- the device may stream automatically at this
  baud rate

The vendor DLL probes two baud rates: 2400 first (common for older
UNI-T meters like UT61B/UT61E), then 19200 as fallback. The UCI bench
meters (UT632, UT803, UT804) respond at whichever rate they support.
The standalone apps each set one rate: 19200 for the UT803, 2400 for the
UT804 (`../ut803/reverse-engineered-protocol.md` §1.2).
This differs from the CP2110 path which hard-codes 9600 baud.

### 4.5 QinHeng Chip Identity

The chip is identified by VID 0x1A86 (QinHeng/WCH), PID 0xE008 [KNOWN].
No chip model string was found in the decompilation; the CH9325 /
HE2325U model name comes from community sources (§9).

### 4.6 Comparison: CP2110 vs QinHeng Init

| Aspect | CP2110 (UT8802/UT8803) | QinHeng (UT632/803/804) |
|--------|------------------------|------------------------|
| Feature reports | 0x41 enable + 0x50 config (AN434 format) | 10-byte: report_id + baud_16LE + config |
| Baud rate | 9600 (hard-coded) | 2400 (primary), 19200 (fallback) |
| Data framing | [length, payload...] 64 bytes | [0xF0+len, payload...] 8 bytes, max 7 UART bytes |
| Trigger | None — FUN_1001d460 performs no UART write (corrected 2026-06; 0x5A was misattributed) | 0x5A byte (primary) or none (fallback) |
| Purge | Not sent (unlike UT61E+) | Not applicable |
| Buffer size | 3072 bytes (0xC00) | 512 bytes (0x200) |
| HID input buffers | 64 | 64 |
| Probe timeout | 300ms (UT8802) / 2000ms (UT8803) | 300ms (both primary and fallback) |

---

## 5. Serial Transport (UT805A/UT805N) -- [KNOWN] + [UNVERIFIED]

### 5.1 Configuration -- [KNOWN]

From the programming manual address string:

```
[C:DM][D:T805A][T:COM][PORT:8][BAUD:9600][PARITY:N][STOP:1][DATA:7]
```

| Parameter | Value | Notes |
|-----------|-------|-------|
| Baud rate | 9600 | Same as CP2110 models |
| Data bits | **7** | Unusual -- most serial DMMs use 8 |
| Parity | None | |
| Stop bits | 1 | |

### 5.2 Implementation Status -- [KNOWN]

The programming manual notes, under "Query Instrument" (printed page 2):
"query currently only support the device based on HID communication, COM
communication does not yet add in query system." The query is
`uci_QueryNodes`, which lists connected devices, so the UT805A is not
listed. The same page documents `data?;` for the UT805A (§5.5).

### 5.3 Serial Classes in uci.dll -- [VENDOR]

The DLL contains a `CSerialPort` class (line 48010) wrapping Win32
serial APIs:
- `CreateFileW` to open COM port
- `BuildCommDCBW` with format string `"baud=%d parity=%c data=%d stop=%d"`
- `SetCommState` to apply configuration
- DTR control enabled (DTR_CONTROL_ENABLE)

The default serial configuration in the DLL is **9600/8N1** (not 7 data
bits). The 7-bit data mode from the programming manual may be
configured dynamically via the address string parameters. [VENDOR]

### 5.4 Serial Frame Format -- [UNVERIFIED]

No UT805A has been captured.

The UT805A's own user manual (`references/ut800/ut805a/`, read 2026-04-10)
documents an ASCII text protocol: 10-byte frames ending CR LF,
single-letter commands, 9600/8N1 on a USB virtual COM port, not HID
[MANUAL]. The UT805A is not supported
([candidates](../new-device-candidates.md#not-yet-investigated)).

### 5.5 UT805A Dual Display -- [KNOWN]

The programming manual notes that the UT805A/UT805N buffer area for
`data?;` "can set to 8Bytes or 16Bytes, that is the main display and
secondary display." When set to 16 bytes, it returns two consecutive
doubles (main + secondary display values). Other models return only
one 8-byte double. [KNOWN]

---

## 6. Per-Model Tables

### 6.1 UT8802/UT8802N Position Coding -- [KNOWN]

See section 3.3 above. The UT8802 uses combined function+range position
codes (0x01-0x2D), documented in the programming manual page 10.

### 6.2 UT804/UT804N Range Coding -- [KNOWN]

From the programming manual (page 12). Range coding is by index
(0-8), with each column representing a measurement function:

| Code | ACV | DCV | OHM | CAP | degC | uA | mA | 10A | Diode | FREQ | degF |
|------|-----|-----|-----|-----|------|----|----|-----|-------|------|------|
| 0 | 400mV | 400mV | 400 | -- | 1000 | 400u | 40mA | 10A | | 40 | 1832 |
| 1 | 4V | 4V | 4K | 40nF | | 4000u | 400mA | | | 400 | |
| 2 | 40V | 40V | 40K | 400nF | | | | | | 4K | |
| 3 | 400V | 400V | 400K | 4uF | | | | | | 40K | |
| 4 | 1000V | 1000V | 4M | 40uF | | | | | | 400K | |
| 5 | | | 40M | 400uF | | | | | | 4M | |
| 6 | | | | 4mF | | | | | | 40M | |
| 7 | | | | 40mF | | | | | | 400M | |
| 8 | | | | | | | | | | | |

Notes:
- Temperature and 10A are single-range
- Diode is fixed range (no coding needed)
- Frequency has 8 ranges (40Hz to 400MHz)
- Capacitance has 8 ranges (40nF to 40mF)
- Not every code here is what a UT804 sends in its range nibble: it
  sends 1-6 for 400 Ω to 40 MΩ and 1 for 10 A (issue #16). The wire table
  is `../ut803/reverse-engineered-protocol.md` §3.7.

### 6.3 UT805A/UT805N Range Coding -- [KNOWN]

From the programming manual (page 12):

| Code | DCV | ACV&ACV+DCV | DCI | ACI&ACI+DCI | OHM | CAP | FREQ | Others |
|------|-----|-------------|-----|-------------|-----|-----|------|--------|
| 0 | 200mV | 200mV | 2mA | 2mA | 200 | 6nF | 6KHz | |
| 1 | 2V | 2V | 200mA | 200mA | 2K | 60nF | 60KHz | |
| 2 | 20V | 20V | 10A | 10A | 20K | 600nF | 600KHz | All range |
| 3 | 200V | 200V | | | 200K | 6uF | 6MHz | |
| 4 | 1000V | 750V | | | 2M | 60uF | 60MHz | |
| 5 | | | | | 20M | 600uF | | |
| 6 | | | | | | 6mF | | |

Notes:
- DCV has 5 ranges, ACV/ACV+DCV has 5 ranges (750V max for AC)
- DCI/ACI have 3 ranges each (2mA, 200mA, 10A)
- The "Others" column with "All range" at code 2 suggests temperature,
  diode, and continuity are single-range modes
- UT805A supports ACV+DCV and ACI+DCI combined measurements

### 6.4 UT632/UT632N and UT803/UT803N -- [KNOWN]

The programming manual lists these models in the support table with
QinHeng HID transport but does not provide model-specific position or
range coding tables.

uci.dll has a parser for each (§2.3). The UT632's frame carries no range
code, only a decimal point and a unit
([ut632 spec §4](../ut632/reverse-engineered-protocol.md#4-wire-format-as-far-as-it-follows)).
The UT803's range codes, which `uci.dll` decodes in `FUN_1001cbb0`, are not
tabulated in its spec; §3.7 there is the UT804's.

### 6.5 Functional Coding (Common to All Models) -- [KNOWN]

All UCI bench models share the same 14 functional codes:

| Code | Function |
|------|----------|
| 0 | Voltage |
| 1 | Resistance (OHM) |
| 2 | Diode |
| 3 | Continuity |
| 4 | Capacitance |
| 5 | Frequency |
| 6 | Temperature Fahrenheit |
| 7 | Temperature Centigrade |
| 8 | Triode hFE |
| 9 | Current |
| 10 | % (4-20mA) |
| 11 | Duty ratio |
| 12 | Thyristor (SCR) |
| 13 | Inductance (incl. Q and R) |

Note: Inductance (code 13) is only available on UT8803. The UT8802 and
QinHeng models do not have inductance capability.

---

## 7. Implementation Considerations

### 7.1 Multi-Transport Support

The family reaches the host over three transport paths:

1. **CP2110 HID** (UT8802, UT8803): Same transport as UT61E+.
   Feature reports 0x41 + 0x50 set it up (same as UT61E+, minus the
   purge). No trigger byte (corrected 2026-06): uci.dll sends nothing;
   streaming unprompted is not yet seen on a meter [UNVERIFIED]
   ([verification](verification.md#stream)).

2. **QinHeng HID** (UT632, UT803, UT804): Different chip, different
   feature report format. uci.dll runs the primary init with trigger,
   then the no-trigger one if no data arrives within 300ms (§2.2), and
   takes the parser from the shape of the data (§2.3).

3. **Serial** (UT805A): Standard COM port at 9600 baud. Data bits may
   be 7 (per the programming manual) or 8 (per DLL default); the UT805A
   manual's ASCII protocol is in §5.4.

### 7.2 Wire Format Detection

uci.dll's CP2110 path uses a heuristic: UT8802 parser first (shorter
timeout), then UT8803 parser (§2.2). Its QinHeng path tells the UT632,
UT803 and UT804 apart by the shape of the data (§2.3). On the wire:

1. VID:PID 10C4:EA80 carries either 0xAC or 0xABCD frames
2. VID:PID 1A86:E008: the UT803 and UT804 send neither header (§2.3)
3. A meter sends one format only

### 7.3 UT8802 vs UT8803 Key Differences

| Aspect | UT8802 (0xAC) | UT8803 (0xABCD) |
|--------|---------------|-----------------|
| Header | 1 byte: 0xAC | 2 bytes: 0xAB 0xCD |
| Frame size | Fixed 8 bytes | Fixed 21 bytes |
| Display encoding | BCD nibbles (5 digits) | Raw bytes (5 bytes) |
| Mode/range | Combined in position code | Separate mode + range bytes |
| Checksum | None | Sum of bytes 0-18, 16-bit BE |
| Decimal point | Byte 5 low nibble | Byte 16 bits 2-3 |
| Sign | Byte 6 bit 7 | Flag byte bit |
| Inductance support | No | Yes (L/Q/R sub-measurements) |
| Display count [MANUAL] | 19999 | 5999 |

### 7.4 Device Discrimination

All CP2110-based meters (UT61E+, UT61B+, UT61D+, UT161x, UT8802,
UT8803) share VID 0x10C4, PID 0xEA80. Only the application layer
tells them apart:

- UT61E+/B+/D+/UT161x: polled protocol (send request, get response)
- UT8802: 0xAC frames, uci.dll sending nothing; streaming unprompted is
  not yet seen on a meter [UNVERIFIED] ([verification](verification.md#stream))
- UT8803: 0xABCD frames, uci.dll sending nothing

What separates them:
1. The UT61E+ measurement request is `AB CD 03 5E 01 D9`
2. A valid response to it means a UT61E+ family device
3. uci.dll sends the UT8802 and UT8803 no request
4. Their first frame header is 0xAC or 0xABCD

The UT61E+ family also answers Get Name (`0x5F`), and the reply names the
exact model; detection is written up in
[docs/detection-design.md](../../detection-design.md).

---

## 8. Confidence Summary

### Fully Confirmed ([KNOWN] or [VENDOR])

| Finding | Level | Source |
|---------|-------|--------|
| UT8802: 0xAC header, 8-byte fixed frame | [VENDOR] | Ghidra parser FUN_1001e0a0 |
| UT8802: BCD nibble display encoding | [VENDOR] | Ghidra digit extraction |
| UT8802: no checksum | [VENDOR] | Ghidra: no checksum code |
| UT8802: position codes 0x01-0x2D | [KNOWN] | Programming manual page 10 |
| UT8802: position-to-function mapping | [VENDOR] | Ghidra FUN_1001c7b0 matches manual |
| UT8802: AUTO flag inverted logic | [VENDOR] | uci.dll: byte 6 bit 2, inverted, to D6 |
| QinHeng: primary init = 2400 baud + 0x5A trigger | [VENDOR] | Ghidra FUN_1001d360 + disassembly |
| QinHeng: fallback init = 19200 baud, no trigger | [VENDOR] | Ghidra FUN_1001d270 + disassembly |
| QinHeng: VID 0x1A86, PID 0xE008 | [KNOWN] | Programming manual |
| CH9325 HID data framing: 8-byte reports, 0xF0+len RX | [VENDOR] | UT803.exe/UT804.exe USB handlers, uci.dll FUN_1001fcc0; 8-byte reports on issue #16's cable (§4.2) |
| CH9325 feature report baud encoding: uint16 LE at bytes 1-2 | [VENDOR] | uci.dll and UT803/UT804.exe disassembly (§4.1) |
| QinHeng wire format in UCI SDK: UT632, UT803 or UT804 parser, by the shape of the data | [VENDOR] | uci.dll FUN_1001d6b0, FUN_1001c0d0 (§2.3) |
| UT803/UT804 wire format: 11-byte packets ending CR LF, structured data (NOT LCD segments) | [VENDOR] | UT803.exe/UT804.exe `USB Connect` and RS232 handlers (2026-09-16). The 2026-04-10 reading of 14-byte FS9721 frames came from an unused path — `../ut803/reverse-engineered-protocol.md` §2 |
| UT803/UT804 init: CH9325 feature report, 19200 baud (UT803) or 2400 baud (UT804) | [VENDOR] | UT803.exe and UT804.exe `SetFeatureClick` (`../ut803/reverse-engineered-protocol.md` §1.2) |
| UT804 range coding table | [KNOWN] | Programming manual page 12 |
| UT805A range coding table | [KNOWN] | Programming manual page 12 |
| UT805A: serial port, 9600 baud | [KNOWN] | Programming manual |
| UT805A: 7 data bits (per address string) | [KNOWN] | Programming manual |
| UT805A: dual display (2x double) | [KNOWN] | Programming manual |
| UCI device query lists HID devices only, not the UT805A | [KNOWN] | Programming manual note (§5.2) |
| CP2110 init: same as UT61E+ minus purge | [VENDOR] | Ghidra FUN_1001d460 |
| Common functional coding (14 codes) | [KNOWN] | Programming manual |

### Requires Verification ([UNVERIFIED])

Open UT8802 checks are in [verification.md](verification.md); the UT803's
are with its [spec](../ut803/reverse-engineered-protocol.md), and the
UT805A, unsupported, is in [candidates](../new-device-candidates.md#not-yet-investigated).

---

## 9. Cross-Reference with Community Sources

Consulted for the CH9325 on 2026-04-09 and again on 2026-09-16, and for
the UT8802's flag byte on 2026-11-06, after the vendor analysis above, for
validation only. The UT803/UT804 comparison
is in `../ut803/reverse-engineered-protocol.md` §8.

| Finding | Our RE | sigrok (wiki and libsigrok) | Lukas Schwarz | `he2325u.cpp` | Agreement |
|---------|--------|-----------------------------|---------------|---------------|:---------:|
| Rate encoding | Little-endian word at bytes 1-2 (§4.1) | Wiki: bytes 1-2 little-endian; code: `[lo, hi, …]` | `60 09` | Rate as 32 bits, bytes 1-4 | ✓ |
| Bytes 3-4 | DLL `03 00`, UT803/UT804 apps `00 00` | Wiki: probably parity and stop bits, often omitted or `00`; code: `00 00` | `00 00` | Upper bytes of the rate | Apps ✓ |
| Byte 5 | DLL `00`, apps `03` | Wiki: data-bit count, 0-3 = 5-8 bits; code: `03`, "unknown, always 0x03" | `03` | `03` ("3 = enable?") | Apps ✓¹ |
| Rates | 2400 and 19200 (DLL) | Wiki: 2400, 4800, 9600, 19200; others fall back to 2400, yet the rate must be set | 2400 | 19230 | ✓ |
| RX framing | `0xF0` + length, 8-byte reports (§4.2) | Same; wiki: an `F0` report at least every 12 ms while the UART is silent | `f1 XX …` per byte, `f0 …` when idle | Length in the low 3 bits | ✓ |
| TX framing | — | Wiki: first byte = payload count, up to 7 bytes, 8-byte block | — | — | New |
| Chip | VID 0x1A86, PID 0xE008 (§4.5) | WCH CH9325, in the UNI-T UT-D04 cable | HE2325U | HE2325U | ✓ |
| Parity bit | — | Code: cleared (bit 7) for its 7O1 parsers (ES51922, UT71x) | — | Mask removed for the UT61B/C/D, "which use all eight bits" | New |

¹ By the wiki's reading, the DLL's layout asks for 5 data bits. The byte
table that §4.1 carried from 2026-04-09 to 2026-09-16 was built from
these sources and read bytes 3-4 as "often 0x03/0x00", which none of
them says.

**UT8802 flag byte (§3.5), 2026-11-06.** Among the community sources
fetched then (philpagel/ut8803e, hskim7639/UNI-T, gulux/Uni-T-CP2110,
pyLabLib, libreble/multimeter, olegv142/ut61xpy, QtDMM), none was found
decoding the UT8802's flags independently. QtDMM's UT8802 decoder was
written from this spec (its PR #394), so it says nothing for or against
byte 6.

Reference implementations:

- [sigrok wiki, WCH CH9325](https://sigrok.org/wiki/WCH_CH9325) — configuration bytes and report framing
- [sigrok libsigrok](https://github.com/sigrokproject/libsigrok) — C; CH9325 set-up and read loop in `src/hardware/uni-t-dmm/protocol.c`
- [Lukas Schwarz, UT61B analysis](https://lukasschwarz.de/ut61b) — protocol analysis and libusb driver
- [thomasf/uni-trend-ut61d](https://github.com/thomasf/uni-trend-ut61d) — C++, `he2325u/he2325u.cpp`
