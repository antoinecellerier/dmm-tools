# opendm40 / Alientek DM40 — sources

The Alientek DM40 running the open-source **opendm40** firmware exposes its
DMM functions over SCPI on a USBTMC (USB488) USB interface and on the
module's classic Bluetooth serial port (SPP, RFCOMM channel 1).

## Sources

Source boundary opened 2026-12-23.

- **Alientek DM40 Multimeter User Manual V1.4** (2025/01/18; the V1.5
  table cited by opendm40's `firmware/docs/dmm-accuracy.md` has the same
  figures) — "Multimeter Technical Parameters", PDF page 4 (printed page 2):
  the three model range columns, one shared accuracy column, the operating
  conditions and the AC response row. The measurement-port figure (PDF page 9,
  printed 7) carries the VΩ jack's CAT IV 600V / CAT III 1000V marking and
  the A jack's 10 A ceramic fuse; the frequency note (PDF page 10, printed 8)
  gives the 20 Vrms recommended and 250 Vrms maximum input. Facts taken from
  it are tagged `[KNOWN]`.
- **opendm40 SCPI reference** (`docs/manual/scpi-reference.md` in the
  opendm40 repository) — authoritative firmware documentation for every
  command, message rule, number format, sentinel, error code and settling
  rule. Facts taken from it are tagged `[KNOWN]`.
- **opendm40 user manual** (`docs/manual/README.md`) — the multimeter page's
  function buttons and sub-modes, the range page, the temperature unit
  setting, the USB Connect activation path, and the Bluetooth SPP port
  (`C-1-ATK-DM40-CALI` in the manual; the DM40C unit checked reports
  `C-0-ATK-DM40-CALI`; RFCOMM channel 1). Facts taken from it are tagged
  `[KNOWN]`.
- **opendm40 SCPI over Bluetooth notes** (`firmware/docs/bt-scpi.md`) — the
  line framing, reply termination, one-line-at-a-time handling, throughput
  and refused commands on the classic SPP link. Recorded as the cross
  reference for the SPP transport; the SCPI reference alone describes the
  command layer.
- **opendm40 firmware USBTMC implementation** (`firmware/src/usbtmc.rs`) —
  the device side of the USB link: the exact 12-byte headers, padding, EOM,
  bulk-transfer and abort/clear semantics the host has to speak. Recorded as
  the host-framing cross-reference; the SCPI reference alone describes the
  command layer.
- **opendm40 firmware display, rate and accuracy notes**
  (`firmware/src/dmm.rs`, `firmware/src/scpi.rs`,
  `firmware/docs/dmm-accuracy.md`) — the per-range display formats and
  resolutions, the MED/SLOW extra digit ranges, the merged 6 nF/60 nF
  capacitance range, the absence of an accuracy row for AC+DC, 60 mV, 60 Ω,
  600 MΩ and non-K temperature sensors, and the 10 A shunt overload. Facts
  taken from them are tagged `[KNOWN]`; where they extend or differ from the
  stock manual they are opendm40 behaviour.
- **opendm40 hardware README** (`hw/README.md`) — the 10 M voltage divider
  behind the V/Ω input (10 MΩ), the 10 A ceramic fuse and the shunt chain.
  Recorded as the source of the input impedance shown by the app.
- **Hardware captures from our DM40C running opendm40 0.4.1** over USBTMC
  and classic Bluetooth SPP on Linux, 2026-12-24 (PR #1) — full
  `capture --unverified` reports covering every function, the driven
  voltage, current and capacitance ranges, temperature units, the MIN/MAX
  session and detection after a restart. On 2026-12-25 the same DM40C
  connected over classic SPP on an Android 14 phone (paired; listing, open
  by name and chosen address, readings, restart reconnect, Bluetooth-off
  reconnect and permission-denied error). On 2026-12-25 over SPP on Linux
  the same DM40C confirmed every manual resistance rung, a touch-screen
  function change, an out-of-range `CONFigure` refusal, settling reads inside
  the 5 s budget (longest 3.4 s), and that a host SPP connection while the
  Alientek phone app was connected streamed readings while the phone app
  hung. On 2026-12-25 over USB, a `DBG:TAP` function change to Frequency
  while a reading was pending returned the `+9.91E37` sentinel and queued
  `-230,"Data stale"`; the driver reported no reading and drained the queue.

Sources avoided: Alientek's stock PC software and phone app (not needed; the
stock firmware has no USBTMC/SCPI link and is out of scope), and any other
community implementation of opendm40's SCPI.

The opendm40 Renode emulator (`emu/`) was read for its USB/IP export steps;
a fully automatic run for opendm40 support regression testing is future work
(verification.md, "Out of scope / later"), not a source of recorded fixtures.

## What the sources give

- USB identity: VID `0x1209`, PID `0xD040`; USBTMC interface class `0xFE`,
  subclass `0x03` (USB488), protocol `0x01`, beside a USB-disk (MSC)
  interface. The USB serial number is the meter's chip UID, the same 24 hex
  digits as field 3 of `*IDN?`.
- Classic Bluetooth serial (SPP): module classic name `C-0-ATK-DM40-CALI` on
  the DM40C unit checked (the manual says `C-1-ATK-DM40-CALI`), RFCOMM
  channel 1, one connection at a time; the dual-mode module also advertises a
  BLE name for the phone app. Over SPP a SCPI message is a line ending in
  `\n` or `\r`, replies end in `\n`, and lines are handled one at a time.
- `*IDN?`: `Alientek,DM40C,<serial>,opendm40 <version>`; with
  `SYSTem:IDN:EMULation 34401A`, `HEWLETT-PACKARD,34401A,0,opendm40 <version>`.
- One USBTMC message carries one or more SCPI commands separated by `;`;
  joined query replies come back in order, separated by `;`. Replies end in a
  newline.
- A poll built from `CONFigure?`, `UNIT:TEMPerature?`, the five auto-range
  queries and `READ?` tells the host the meter's function, range, auto-range
  state, temperature unit and reading. The SCPI reference states that
  querying a function that is not selected is no error: `:RANGe:AUTO?`
  answers `1`; the selected function's answer is `0` or `1`.
- Readings are SCPI NR3, SI units, 7 significant digits; `+9.90000000E+37`
  is overload and `+9.91000000E+37` is no value.
- A set command with a bad value changes nothing and queues an error;
  `SYSTem:ERRor?` returns the oldest `code,"text"`, `0,"No error"` when empty.
  `-230 Data stale` accompanies sentinel replies.
- The meter measures continuously; `init` only clears the error queue with
  `*CLS`.
- Specification data: the official manual's Table 1.1 gives the DM40C ranges
  and accuracy; opendm40 uses those ranges and 60000 counts on all three
  models, adds 60 mV, 60 Ω, 600 MΩ, AC+DC and AUTO coupling, merges 6 nF and
  60 nF into one 60 nF capacitance range, and shows the display resolution
  and MED/SLOW extra digit described in its manual. Accuracy is shown only
  where the manual prints a row; AC+DC, 60 mV, 60 Ω, 600 MΩ and the resistive
  temperature sensors have no accuracy figure.

## Confidence

| Fact | Tag |
|---|---|
| USB identity, interface class, serial = `*IDN?` field 3 | `[KNOWN]` |
| USBTMC header layout, padding, EOM, abort/clear semantics | `[KNOWN]` |
| SCPI message rules, sizes, NR3 format, sentinels | `[KNOWN]` |
| Function headers, fixed range values and resolution rules | `[KNOWN]` |
| Joined poll query and non-selected auto-range queries answering `1` | `[KNOWN]` |
| Settling times (up to ~3.9 s; 5 s host budget) | `[KNOWN]` |
| Error queue format, codes, `-230 Data stale` | `[KNOWN]` |
| `SYSTem:IDN:EMULation` changing `*IDN?` | `[KNOWN]` |
| Real DM40 functions, ranges, temperature units, MIN/MAX and detection after a restart over USBTMC and SPP on Linux | `[HARDWARE]` |
| 5 s settling budget in practice (longest 3.4 s), refused-range error path (`-222` surfaced as rejected), all manual resistance rungs, touch-screen function change, phone-app SPP preemption on Linux | `[HARDWARE]` |
| Sentinel/`Data stale` error-queue drain (`DBG:TAP` function change to Frequency over USB) | `[HARDWARE]` |
| Windows WinUSB (Zadig) binding of the interface, macOS IOKit | `[UNVERIFIED]` |
| Bluetooth SPP on Linux (BlueZ), discovery, connect by address, reconnect | `[HARDWARE]` |
| Bluetooth SPP on Windows 10 1803+ (WinRT), discovery, connect by name and address, reconnect | `[UNVERIFIED]` |
| Bluetooth SPP on Android (Java Bluetooth API), discovery, connect by name and address, reconnect on Android 14 (paired) | `[HARDWARE]` |

## Domain terms

- **opendm40** — the firmware and the device id. The Bluetooth SPP transport
  has its own transport name (`Bluetooth SPP`) and reports the Bluetooth
  link.
- **DM40** — the Alientek hardware model; appears in the model label and in
  the meter's own `*IDN?` reply. DM40A, DM40B and DM40C share one entry
  because opendm40 exposes the same functions and ranges on all three.
- **scpi** — the protocol family (`protocol/scpi`): generic SCPI helpers
  plus the opendm40 protocol and entry in `protocol/scpi/opendm40/`.
- **link** — the existing `SelectableDevice::links` and
  `Transport::transport_name` concept. `USBTMC` is a self-speaking USB
  device link, not a bridge cable.
- **mode / range / function** — `Measurement::mode` and `range_label`, from
  the SCPI function (`CONF?`) and range. The mode labels reuse the existing
  family vocabulary (`DC V`, `AC V`, `Ω`, …).

## Open checks

The real-meter checks are in [verification.md](verification.md). The spec is
in [protocol.md](protocol.md).
