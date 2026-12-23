# opendm40 / Alientek DM40 — sources

The Alientek DM40 running the open-source **opendm40** firmware exposes its
DMM functions over SCPI on a USBTMC (USB488) USB interface and on the
module's classic Bluetooth serial port (SPP, RFCOMM channel 1).

## Sources

Source boundary opened 2026-12-23.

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

Sources avoided: Alientek's stock PC software and phone app (not needed; the
stock firmware has no USBTMC/SCPI link and is out of scope), and any other
community implementation of opendm40's SCPI. No hardware capture yet.

The opendm40 Renode emulator (`emu/`) was read for its USB/IP export steps;
its run needs a private checkout with flash dumps, so it is a manual
secondary check, not a source of recorded fixtures.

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
| Behaviour on a real DM40, detection after a restart, 5 s budget in practice | `[UNVERIFIED]` |
| Windows WinUSB (Zadig) binding of the interface, macOS IOKit | `[UNVERIFIED]` |
| Bluetooth SPP on Linux (BlueZ), discovery by name or address, reconnect | `[UNVERIFIED]` |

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
