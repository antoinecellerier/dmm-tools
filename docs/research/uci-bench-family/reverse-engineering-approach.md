# Reverse Engineering Approach: UCI Bench DMM Family

## Objective

Extend the UT8803 reverse engineering to cover the remaining UCI bench
models: UT8802/UT8802N, UT632/UT632N (an AC millivoltmeter),
UT803/UT803N, UT804/UT804N, and UT805A/UT805N. These models all share the UCI (United Communication
Interface) protocol layer but differ in transport (CP2110 vs QinHeng HID
vs serial), wire format (0xAC 8-byte vs 0xABCD 21-byte), and
measurement capabilities.

## Sources

Sources 1-3 were already obtained during the UT8803 RE:

1. **UT8803E Programming Manual V1.0/V1.1** (UNI-T) -- official
   document specifying the UCI API, DMFRM struct, all coding tables, and
   per-model support information
2. **UNI-T SDK V2.3** -- `uci.dll` library (protocol implementation)
3. **uci.dll Ghidra decompilation** (451K lines at
   `references/ut8803/vendor-software/uci_dll_decompiled.txt`) -- the
   primary source for wire-level protocol details

Added since:

4. **UT803.exe V1.01 and UT804.exe V2.00** (UNI-T standalone PC
   software) -- Ghidra decompilation 2026-04-10, USB and RS232 handlers
   2026-09-16: the CH9325 feature report layout and receive framing.
   Analysis in `../ut803/reverse-engineering-approach.md`
5. **万用表、毫伏表编程手册 V1.1** (UNI-T,
   `UCI_Programming_Manual_V1.1_zh.pdf`, added 2026-09-18) -- the
   programming manual's Chinese original: field names the English
   translation gets wrong
6. **Issue #16** -- a UT804's CH9325 reports and range nibbles (dated in
   `../ut803/reverse-engineered-protocol.md` §9)
7. **UT805A user manual** (UNI-T, `references/ut800/ut805a/`, added
   2026-04-10) -- the UT805A's ASCII serial protocol (spec §5.4)
8. **Other uci.dll builds in the SDK** (added 2026-11-06), read with
   `objdump`: the 2020-12-14 debug build under
   `examples/UCI/VC/UCIDEMO/Unicode/`, the 2018-12-28 ASCII and x64
   builds and the 2018-08-06 build. They settle the UT8802's flag byte
   ("Byte 6 or byte 7" below)

9. **UT8802N user manual** (Chinese, 24 pages) and **UT8802E user manual**
   (English, 25 pages), with both datasheets (UNI-T's download centre and
   the UT8802E product page, `references/ut8802/manuals/`, added and read
   2026-12-11 from page renders, one read): the dial, keys, jacks, range
   tables, display legend and USB socket in spec §3.3. A manual for a
   plain "UT8802": none found on instruments.uni-trend.com,
   instruments.uni-trend.com.cn, meters.uni-trend.com or
   meters.uni-trend.com.cn, 2026-12-11; uni-trendus.com refused every
   request and was not searched. The UT8803E software's `User Manual.pdf`
   (6 pages) names no model.

Checked 2026-09-19, nothing new: the UT8802N and UT8803N programming
manuals (编程手册 REV.2) and every other bench programming manual on
UNI-T's Chinese, US and global sites are byte-identical to the UCI manual
V1.1 above, Chinese or English
([candidates](../new-device-candidates.md#uni-t-chinese-sites)).

### Avoided (clean-room boundary)

- No community implementations were consulted during the uci.dll
  analysis
- Opened for the CH9325, after that analysis: 2026-04-09 (approval
  not recorded) and 2026-09-16 (with approval) -- see
  [Cross-Reference with Community Sources](#cross-reference-with-community-sources)
- Opened for the UT8802's flag byte on 2026-11-06, with approval, after
  the first read of the disassembly: spec §9

## What Each Source Provides for New Models

### UT8803E Programming Manual

The programming manual explicitly covers all UCI bench models:

| Model | Transport | VID:PID | Instrument Address |
|-------|-----------|---------|-------------------|
| UT632/UT632N | USB HID | 0x1A86:0xE008 | `[C:DM][D:T632][T:HID]...` |
| UT803/UT803N | USB HID | 0x1A86:0xE008 | `[C:DM][D:T803][T:HID]...` |
| UT804/UT804N | USB HID | 0x1A86:0xE008 | `[C:DM][D:T804][T:HID]...` |
| UT805A/UT805N | USB COM | Serial | `[C:DM][D:T805A][T:COM][PORT:8][BAUD:9600][PARITY:N][STOP:1][DATA:7]` |
| UT8802/UT8802N | USB HID | 0x10C4:0xEA80 | `[C:DM][D:T8802][T:HID]...` |
| UT8803/UT8803N | USB HID | 0x10C4:0xEA80 | `[C:DM][D:T8803][T:HID]...` |

The manual provides:
- **UT8802 position coding table** (page 10): 30+ position codes
  (0x01-0x2D) encoding both function and range
- **UT805A/UT805N range coding table** (page 12): range codes 0-9 for
  DCV, ACV+DCV, DCI, ACI+DCI, OHM, CAP, FREQ
- **UT804/UT804N range coding table** (page 12): range codes 0-8 for
  ACV, DCV, OHM, CAP, degC, uA, mA, 10A, Diode, FREQ, degF
- **Common status bit list** (page 6): 32-bit flags applicable to all
  models
- **High 32-bit status list** (page 7): UT8802/UT8803-specific flags
- **Note**: "query currently only support the device based on HID
  communication, COM communication does not yet add in query system" --
  the device query does not list the UT805A (spec §5.2)

### uci.dll Ghidra Decompilation (Targeted Analysis)

The existing 451K-line decompilation was analyzed for specific functions
relevant to the new models:

**UT8802 parser (FUN_1001e0a0, line 24660)**:
- Complete 8-byte frame layout with 0xAC header
- BCD digit encoding (5 nibbles from bytes 2-4)
- Decimal point, sign, flag and error-flag extraction from bytes 5-7
- No checksum -- only header and position code validation

**Position-to-function lookup (FUN_1001c7b0, line 23234)**:
- Switch statement mapping 30 position codes (0x01-0x2D) to 13
  functional codes
- Cross-referenced against programming manual table

**QinHeng HID init (FUN_1001d360, line 23979)**:
- Primary init: 10-byte feature report + 0x5A trigger byte
- Fallback init (FUN_1001d270): different feature report, no trigger
- Buffer size 512 bytes, 64 HID input buffers

**Connection dispatch (FUN_1001ef50, line 25322)**:
- CP2110 path: tries UT8802 (300ms timeout) then UT8803 (2000ms)
- QinHeng path: tries primary init then fallback
- CP2110 auto-detect: scans for 0xAC or 0xAB+0xCD headers in incoming data

**QinHeng receive routine (FUN_1001d6b0, line 24139)**, read 2026-12-22 in
the decompile and with `objdump`:
- Never calls the header scan for QinHeng data; hands it to
  FUN_1001d960 (UT632), FUN_1001db70 (UT803) or FUN_1001de60 (UT804)
- Model indexes from the table at 0x10222058 and FUN_10001ed0 (spec §2.2)

**Serial transport classes (line 48010+)**:
- CSerialPort wraps Win32 serial API (CreateFile, BuildCommDCB)
- Default 9600/8N1 configuration

**Helper functions**:
- FUN_1001ca30: ACDC coupling lookup per position code
- FUN_1001cd30: unit prefix/scale lookup per position code
- FUN_1001cf30: unit category lookup per position code
- FUN_1001b9b0: `std::bitset<8>` constructor, which builds the status
  flags from byte 6 (see "Byte 6 or byte 7" below)

## Analysis Techniques Used

### 1. Targeted Function Analysis

Rather than a full re-decompilation, we performed targeted reads of
specific function addresses already identified during the UT8803 RE:

```sh
# Read UT8802 parser (around line 24660)
# Read position-to-function-code lookup (around line 23234)
# Read QinHeng init functions (around line 23926-24050)
# Read connection dispatch (around line 25320-25450)
```

### 2. Pattern Search in Decompilation

Grep searches for specific patterns in the decompiled output:

```sh
grep -n "0xac\|0xAC\|-0x54" uci_dll_decompiled.txt    # UT8802 header
grep -n "QinHeng\|1A86\|E008" uci_dll_decompiled.txt    # QinHeng refs
grep -n "CSerialPort\|SyncCOM\|COM" uci_dll_decompiled.txt  # Serial
grep -n "0x5a\|0x5A" uci_dll_decompiled.txt              # Trigger byte
grep -n "local_54" uci_dll_decompiled.txt                 # Device type
```

### 3. Cross-Reference with Programming Manual

All decompilation findings were cross-referenced against the programming
manual tables:
- UT8802 position codes: decompiled switch statement matches page 10
  table exactly
- Functional coding: decompiled function codes 0-13 match page 7-8
  common table
- Status bit layout: decompiled format string matches page 6 bit list

## What Was Determined

### From the Programming Manual (highest confidence)

| Finding | Confidence | Source |
|---------|------------|--------|
| UT632/803/804 use QinHeng HID (1A86:E008) | **[KNOWN]** | Programming manual support table |
| UT805A uses serial port (9600 baud) | **[KNOWN]** | Programming manual support table |
| UT805A address string specifies DATA:7 | **[KNOWN]** | Programming manual address format |
| UT804 range coding table (page 12) | **[KNOWN]** | Programming manual |
| UT805A range coding table (page 12) | **[KNOWN]** | Programming manual |
| UT8802 position coding table (page 10) | **[KNOWN]** | Programming manual |
| Common functional coding (14 functions) | **[KNOWN]** | Programming manual |
| Common status bits (low 32) for all models | **[KNOWN]** | Programming manual |
| High 32-bit status for UT8802/UT8803 only | **[KNOWN]** | Programming manual |
| UCI device query lists HID devices only | **[KNOWN]** | Programming manual note |

### From uci.dll Decompilation

| Finding | Confidence | Source |
|---------|------------|--------|
| UT8802: 0xAC header, fixed 8-byte frame | **[VENDOR]** | Ghidra: FUN_1001e0a0 |
| UT8802: BCD nibble encoding (5 digits) | **[VENDOR]** | Ghidra: digit extraction code |
| UT8802: no checksum validation | **[VENDOR]** | Ghidra: no checksum code in parser |
| UT8802: position code → function via switch | **[VENDOR]** | Ghidra: FUN_1001c7b0 |
| UT8802: byte 6 carries sign + status flags; byte 7 bit 7 the error flag | **[VENDOR]** | Disassembly of four builds (2026-11-06, -07) |
| UT8802: AUTO flag has inverted logic | **[VENDOR]** | Disassembly: byte 6 bit 2, inverted |
| QinHeng primary init: feature report + 0x5A | **[VENDOR]** | Ghidra: FUN_1001d360 |
| QinHeng fallback init: different report, no trigger | **[VENDOR]** | Ghidra: FUN_1001d270 |
| CP2110 init: enable + config, no UART write | **[VENDOR]** | Ghidra: FUN_1001d460 (0x5A misattributed until 2026-06) |
| CP2110 init: no purge report (unlike UT61E+) | **[VENDOR]** | Ghidra: absence of [0x43,0x02] |
| CP2110 auto-detect: scans for 0xAC or 0xABCD headers | **[VENDOR]** | Ghidra: FUN_1001eb30 |
| QinHeng: UT632, UT803 or UT804 parser, by the shape of the data | **[VENDOR]** | FUN_1001d6b0, FUN_1001c0d0 |
| Frame dispatch: type 4=UT8802, type 5=UT8803 | **[VENDOR]** | Ghidra: connection dispatch |
| Serial default: 9600/8N1 (not 7 data bits) | **[VENDOR]** | Ghidra: CSerialPort defaults |

### Deduced (logical inferences)

| Finding | Confidence | Source |
|---------|------------|--------|
| ~~UT632/803/804 use same wire format as UT8802 or UT8803~~ | superseded | The UT803/UT804 send neither header (spec §2.3) |
| QinHeng feature reports: primary=2400, fallback=19200 baud | **[VENDOR]** | Disassembly: little-endian rate word at bytes 1-2 (VA 0x1001D38F-0x1001D3AD, 0x1001D2B2-0x1001D2CD) |
| ~~UT805A serial likely uses same measurement frame format~~ | superseded | Its manual documents an ASCII protocol (spec §5.4) |
| ~~Byte 6 in UT8802 frame is bargraph/progress indicator~~ | superseded | It carries the status flags (spec §3.5) |

### Byte 6 or byte 7

Until 2026-11-07 the spec read the UT8802's flags and sign from byte 7
and called byte 6 a bar graph. The decompile showed
`FUN_1001b9b0(local_18[6],0)` followed by shifts of `local_18`, which read
as arithmetic on the frame pointer. The disassembly settles it:
`FUN_1001b9b0` is `std::bitset<8>`'s constructor, called with `this`
pointing at the slot that held the frame pointer, so it overwrites that
slot with byte 6's bits, and every flag is then read from it. The only
use of byte 7 is `byte7 >> 7`, which goes to the high word's D0, the
error flag; the 2020 debug build also stores `byte7 & 0x7F` in a local it
never reads, a read the 2018 build drops. Two reads of the disassembly
agree, over the 2018 x86 (Unicode, ASCII, August) and x64 builds and the
unoptimised 2020 debug build, which builds the bitset as a named local
and tests each bit: one on 2026-11-06, before community sources were
opened for it, and one on 2026-11-07 by a reader given neither the first
read nor those sources. The programming manual's 50.23 Hz example fits
but cannot tell byte 6 from byte 7: its flags are all clear but AUTO.
No frame from a meter tests it ([verification](verification.md#flags)).

The same parser compares byte 5 bits 4-5 against 0x10 and 0x11, in the
2018 build and in the unoptimised 2020 build alike. Those comparisons
can never match a 2-bit value, so the direction table in spec §3.4 is
what the vendor does, whatever was meant; earlier revisions called them
a decompiler artifact.

### What Still Requires Device Verification

Listed in [verification.md](verification.md).

## Cross-Reference with Community Sources

Consulted for the CH9325, after the vendor analysis above, for
validation (2026-04-09, again 2026-09-16), and for the UT8802's flag byte
(2026-11-06, spec §9). The finding-by-finding table
is in `reverse-engineered-protocol.md` §9. In short: the sigrok wiki and
code, Lukas Schwarz and `he2325u.cpp` agree with the DLL on the rate
encoding and the `0xF0` + length receive framing, and all send `0x03` in
byte 5, as the UT803/UT804 apps do, rather than in byte 3 as the DLL
does.

Reference implementations:

- [sigrok wiki, WCH CH9325](https://sigrok.org/wiki/WCH_CH9325)
- [sigrok libsigrok](https://github.com/sigrokproject/libsigrok) — C
- [Lukas Schwarz, UT61B analysis](https://lukasschwarz.de/ut61b)
- [thomasf/uni-trend-ut61d](https://github.com/thomasf/uni-trend-ut61d) — C++, HE2325U reader

## File Inventory

From the UT8803 RE unless dated. The UT803/UT804 binaries are
listed in `../ut803/reverse-engineering-approach.md`, Sources Used.

| Source | File | What it provides for this analysis |
|--------|------|-----------------------------------|
| UNI-T | `references/ut8803/UT8803E_Programming_Manual.pdf` | UT8802 position codes, UT804/UT805A range tables, model support table |
| UNI-T | `references/ut8803/UCI_Programming_Manual_V1.1_zh.pdf` | The same manual's Chinese original (added 2026-09-18): field names the English translation gets wrong |
| Analysis | `references/ut8803/vendor-software/uci_dll_decompiled.txt` | UT8802 parser, QinHeng init, serial transport, connection dispatch |
| UNI-T | `references/ut8803/UT8803E_User_Manual.pdf` | UT8803 measurement ranges (reference) |
| UNI-T | `references/ut8803/UNI-T_SDK_V2.3.zip` | UCI SDK headers, examples, uci.dll binary |
| Silicon Labs | (same as UT61E+/UT8803 analysis) | CP2110 datasheet, AN434 |
| UNI-T | `references/ut800/ut805a/ut805a-manual.pdf` | The UT805A's ASCII serial protocol and line settings (added 2026-04-10; scanned, no text layer) |

Per-model user manuals for UT8802, UT632, UT803 and UT804 would provide measurement ranges and specifications but are not needed
for protocol understanding.
