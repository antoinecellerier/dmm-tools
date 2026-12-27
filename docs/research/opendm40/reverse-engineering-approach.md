# opendm40 / Alientek DM40 — sources

The Alientek DM40 running the open-source **opendm40** firmware exposes its
DMM functions over SCPI on a USBTMC (USB488) USB interface and over its
Bluetooth module's Bluetooth LE GATT profile (and classic SPP). This is the
first family reached over USBTMC rather than a HID cable or Bluetooth.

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
  setting, and the USB Connect activation path. Facts taken from it are
  tagged `[KNOWN]`.
- **opendm40 firmware USBTMC implementation** (`firmware/src/usbtmc.rs`) —
  the device side of the USB link: the exact 12-byte headers, padding, EOM,
  bulk-transfer and abort/clear semantics the host has to speak. Recorded as
  the host-framing cross-reference; the SCPI reference alone describes the
  command layer.
- **opendm40 SCPI over Bluetooth notes** (`firmware/docs/bt-scpi.md`) — the
  Bluetooth module's UART framing and SCPI limits, shared by classic SPP and
  BLE, and the commands refused on an untrusted Bluetooth link. Recorded as
  the cross-reference for the Bluetooth transport.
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
  and Bluetooth LE on Linux, 2026-12-24 onwards (USBTMC: #80, Bluetooth LE: #81) — a full `capture --unverified` report
  covering every function, the driven voltage, current and capacitance
  ranges, temperature units, the MIN/MAX session and detection after a
  restart. On 2026-12-25 over USB, a `DBG:TAP` function change to Frequency
  while a reading was pending returned the `+9.91E37` sentinel and queued
  `-230,"Data stale"`; the driver reported no reading and drained the queue.
  A full `capture` rerun on 2026-12-26 covered all 96 steps with the gate
  leads in place (96 captured, no errors, timeouts or skips, 73 sub-steps;
  one `ohm_body` take retaken after drift), refreshed the golden fixtures
  from its confirmed samples, and checked `DBG:READout?` against the native
  range units and digits. `DBG:READout?` also reported the power meter's auto
  display as `F,mW,...` while `POW:VOLT:RANG?` and `POW:CURR:RANG?` named its
  current 6 V and 600 µA rungs under `AUTO,AUTO`; the capture's power step
  read `0.0000 mW [AUTO]`, and auto-detection after a restart and replug
  matched the Ω read-back. It also confirmed the 50 ms
  USBTMC read timeout keeping a pending IN for a slow AUTO V reply, the
  settling budget (3.37 s longest), a refused `CONFigure` range, all eight
  manual resistance rungs, and `--device auto` detection after `DBG:RESET`.
  A replay with its `# query:` header played back and the `dm40` alias was
  refused. Over Bluetooth LE on 2026-12-26, our DM40C advertised as `DM40C`
  with services FFF0, FFF1 (notify), FFF2 (read, `DM40C`) and FFF3 (write);
  `dmm-cli` listed it, read the joined poll and detected opendm40 by `*IDN?`.
  A full `capture` over Bluetooth LE on the same day ran all 94 steps (94
  captured, no errors, timeouts or skips) and detected the meter again after
  a power cycle, reading `OL MΩ`.

Sources avoided: Alientek's stock PC software and phone app (not needed; the
stock firmware has no SCPI link and is out of scope), and any other community
implementation of opendm40's SCPI.

The opendm40 Renode emulator (`emu/`) was read for its USB/IP export steps;
a fully automatic run for opendm40 support regression testing is future work
(verification.md, "Out of scope / later"), not a source of recorded fixtures.

## What the sources give

- USB identity: VID `0x1209`, PID `0xD040`; USBTMC interface class `0xFE`,
  subclass `0x03` (USB488), protocol `0x01`, beside a USB-disk (MSC)
  interface. The USB serial number is the meter's chip UID, the same 24 hex
  digits as field 3 of `*IDN?`.
- `*IDN?`: `Alientek,DM40C,<serial>,opendm40 <version>`; with
  `SYSTem:IDN:EMULation 34401A`, `HEWLETT-PACKARD,34401A,0,opendm40 <version>`.
- One USBTMC message carries one or more SCPI commands separated by `;`;
  joined query replies come back in order, separated by `;`. Replies end in a
  newline.
- A poll built from `CONFigure?`, `UNIT:TEMPerature?`, the five auto-range
  queries, `CALCulate:AVERage:STATe?` and `READ?` tells the host the meter's
  function, range, auto-range state, temperature unit, statistics state and
  reading. For a manual power range `CONFigure?` returns the V and I ranges
  (`"POW +V,+I"`), which pick the meter's displayed power unit and digits. The SCPI reference states that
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
| Real DM40 functions, ranges, temperature units, MIN/MAX and detection after a restart over USBTMC on Linux | `[HARDWARE]` |
| Bluetooth LE GATT profile (FFF0, FFF1 notify, FFF2 info, FFF3 write), advertised name `DM40C` | `[HARDWARE]` |
| SCPI over Bluetooth LE: listing, joined poll readings and detection by `*IDN?` on Linux | `[HARDWARE]` |
| Native range units/digits against `DBG:READout?`, including 6000 µA in µA and manual and auto power mW/W/kW | `[HARDWARE]` |
| `POW:VOLT:RANG?` / `POW:CURR:RANG?` `AUTO|MAN,<range>` replies naming the present rungs in autorange | `[HARDWARE]` |
| Sentinel/`Data stale` error-queue drain (`DBG:TAP` function change to Frequency over USB) | `[HARDWARE]` |
| USBTMC pending IN across a short timeout, settling budget, refused range, auto-detect after `DBG:RESET`, all manual resistance rungs | `[HARDWARE]` |
| Windows WinUSB (Zadig) binding of the interface, macOS IOKit | `[UNVERIFIED]` |

## Domain terms

- **opendm40** — the firmware and the device id.
- **DM40** — the Alientek hardware model; appears in the model label and in
  the meter's own `*IDN?` reply. DM40A, DM40B and DM40C share one entry
  because opendm40 exposes the same functions and ranges on all three.
- **scpi** — the protocol family (`protocol/scpi`): generic SCPI helpers
  plus the opendm40 protocol and entry in `protocol/scpi/opendm40/`.
- **link** — the existing `SelectableDevice::links` and
  `Transport::transport_name` concept. `USBTMC` is a self-speaking USB
  device link, not a bridge cable; Bluetooth LE uses the existing `Bluetooth`
  transport and GATT profile (`transport/ble/opendm40.rs`).
- **mode / range / function** — `Measurement::mode` and `range_label`, from
  the SCPI function (`CONF?`) and range. The mode labels reuse the existing
  family vocabulary (`DC V`, `AC V`, `Ω`, …).

## Open checks

The real-meter checks are in [verification.md](verification.md). The spec is
in [reverse-engineered-protocol.md](reverse-engineered-protocol.md).
