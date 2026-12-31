# opendm40 SCPI over USBTMC and Bluetooth LE — protocol

The Alientek DM40 running opendm40 firmware (target version 0.4.1; the stock
firmware has no SCPI link). Sources: the opendm40 SCPI reference and user
manual, the firmware's USBTMC implementation for the host framing, and its
Bluetooth SCPI notes; see
[reverse-engineering-approach.md](reverse-engineering-approach.md).
`[HARDWARE]` Our DM40C running opendm40 0.4.1 over USBTMC on Linux,
2026-12-24 (#80): the joined poll, every function, the driven
voltage/current/capacitance ranges, temperature unit changes, the MIN/MAX
session and detection after a restart all match this spec. On 2026-12-25
over USB, a `DBG:TAP` function change to Frequency produced the sentinel and
`-230,"Data stale"`, drained cleanly. A full USB `capture` rerun on
2026-12-26 after the power-range poll extended covered all 96 steps (96
captured, no errors, timeouts or skips; `ohm_body` retaken once after its
first take drifted to `----`), refreshed the fixtures and confirmed the
power meter's `0.0000 mW` autorange display; auto-detection after a power
cycle and cable replug found opendm40 over USBTMC and its Ω read-back
matched `OL MΩ`. It also verified the native unit/digit table below with
`DBG:READout?`, the settling budget (3.37 s longest), a refused `CONFigure`
range (`-222,"Data out of range"`), all eight manual resistance rungs, and
auto-detection after `DBG:RESET`. On 2026-12-27, a full `capture` over USB
after the host's USBTMC tags, aborts and pending transfers were brought in
line with the spec ran all 94 steps with no error, timeout or skip, and its
auto-detection check found the meter again after a restart and cable replug,
reading `OL MΩ`. Over Bluetooth LE on 2026-12-26 (#81), the DM40C
advertised as `DM40C`, listed as a supported meter, answered the joined poll
for live readings and was detected by `*IDN?` through its FFF0 service. A
full `capture` over Bluetooth LE ran all 94 steps (94 captured, no errors,
timeouts or skips) and its auto-detection check found the meter again after
a power cycle, reading `OL MΩ`. On an Android 14 phone on 2026-12-26, the
DM40C connected over Bluetooth LE to `dmm-gui`, read live DC V and
Continuity, changed mode, was detected as opendm40, and reconnected after a
power cycle. On 2026-12-27 over USB, with about 10 mA from a 1.5 V cell
through 150 Ω on DC A, the poll led by `*CLS;` and ending in `FETCh:BURDen?`
ran for minutes with the error queue empty and answered a burden voltage of
4.99 mV on the 60 mA range; `CALC:AVER:STAT OFF` off already queued nothing,
`CALC:AVER:CLEar` took the count to 0, `VOLT:RANG:AUTO` for a function that
was not selected was refused (`-221`), AutoHold on and off left `READ?` live,
and a `capture` of the session stop, range step, AUTO and burden steps read
as this spec says. Section numbers are cited from the code.

## 1. Transports

The meter has a USBTMC interface on USB and a dual-mode Bluetooth module that
carries the same SCPI command set over Bluetooth LE and classic serial (SPP).
Only the USBTMC interface and the module's Bluetooth LE GATT profile are
covered here; both carry the same messages and joined replies, each reply
ending in `\n`.

### 1.1 USBTMC interface

The USBTMC interface enumerates on VID `0x1209`, PID `0xD040`, in a composite
configuration beside a mass-storage interface: class `0xFE`, subclass `0x03`
(USB488), protocol `0x01`, alternate setting 0, with one bulk-OUT and one
bulk-IN endpoint. On Linux the kernel `usbtmc`
driver may hold it; a host driving it through usbfs detaches that driver from
the interface first. On Windows the interface must be bound to WinUSB.

`[HARDWARE]` The interface has no setting on the meter: it is up whenever the
meter is on and a USB host configures it (opendm40 0.4.1, #85). The USB
Connect row belongs to the stock firmware.

### 1.2 USBTMC message OUT (bulk OUT)

A host command is one `DEV_DEP_MSG_OUT` transfer:

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | 1 | message type `1` |
| 1 | 1 | `bTag`, cycles 0..=255 |
| 2 | 1 | `!bTag` |
| 3 | 1 | 0 |
| 4 | 4 | payload length, little-endian u32 |
| 8 | 1 | bit 0 EOM (`1` on a complete message) |
| 9 | 3 | 0 |
| 12 | n | payload |
| 12+n | 0..3 | zero padding to a multiple of 4 |

The device drops a message whose tag pair is wrong. A new `DEV_DEP_MSG_OUT`
drops a response queued for an earlier query and forgets any pending
`REQUEST_DEV_DEP_MSG_IN` (query interrupted).

### 1.3 USBTMC message IN (bulk IN)

The host asks for the reply with one `REQUEST_DEV_DEP_MSG_IN` transfer:

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | 1 | message type `2` |
| 1 | 1 | `bTag` |
| 2 | 1 | `!bTag` |
| 3 | 1 | 0 |
| 4 | 4 | maximum payload bytes, little-endian u32 |
| 8 | 4 | 0 |

The device answers with `DEV_DEP_MSG_IN` transfers:

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | 1 | message type `2` |
| 1 | 1 | the request's `bTag` |
| 2 | 1 | `!bTag` |
| 3 | 1 | 0 |
| 4 | 4 | payload length, little-endian u32 |
| 8 | 1 | bit 0 EOM (`1` on the final transfer) |
| 9 | 3 | 0 |
| 12 | n | payload |
| 12+n | 0..3 | zero padding to a multiple of 4 |

The transfer length `12 + n + padding` is sent in 64-byte packets, with a
zero-length packet when it is a multiple of 64. A reply longer than one
`REQUEST_DEV_DEP_MSG_IN` maximum arrives over further transfers (EOM `0`
until the last). The device does not start an IN transfer until a response
is queued, so an IN read with no reply pending times out.

### 1.4 USBTMC class requests

| `bRequest` | Name | Recipient | `wValue` | Data |
|---|---|---|---|---|
| 7 | `GET_CAPABILITIES` | interface | 0 | 24-byte capability block, status `0x01` |
| 1 | `INITIATE_ABORT_BULK_OUT` | bulk-OUT endpoint | `bTag` | `[status, tag]` |
| 2 | `CHECK_ABORT_BULK_OUT_STATUS` | bulk-OUT endpoint | 0 | `[status, 0, 0, 0, count u32 LE]` |
| 3 | `INITIATE_ABORT_BULK_IN` | bulk-IN endpoint | `bTag` | `[status, tag]` |
| 4 | `CHECK_ABORT_BULK_IN_STATUS` | bulk-IN endpoint | 0 | `[status, bmAbortBulkIn, 0, 0, count u32 LE]` |
| 5 | `INITIATE_CLEAR` | interface | 0 | status `0x01` |
| 6 | `CHECK_CLEAR_STATUS` | interface | 0 | `[status, drain]` |

`INITIATE_ABORT_BULK_IN` forgets the pending request and marks any reply the
application was preparing as cleared, so a late reply cannot be read as the
next query's. `INITIATE_ABORT_BULK_OUT` drops a partial OUT message. Every
abort reply starts with the status byte — `0x01` success, `0x02` pending,
`0x80` nothing buffered to abort, `0x81` a transfer under another tag in
flight — and the host sends the status check only after a success, repeating
it while it answers `0x02`. `bmAbortBulkIn` bit 0 says a queued transfer is
waiting, which the host reads one packet at a time until the bit stays clear.
The count is the payload bytes, header left out, that the meter had moved to
its endpoint; for bulk-OUT it is always 0, and the meter never answers
pending. After a bulk-OUT abort the host clears the halt on the bulk-OUT
endpoint.

`[HARDWARE]` On 2026-12-27 over USB, sending a `READ?` and its
`REQUEST_DEV_DEP_MSG_IN` (tag 2) and aborting without reading: the initiate
answered `01 02` — success, naming the transfer's tag — the first check
`02 01 00 00 10 00 00 00` (pending, a packet queued, 16 payload bytes), and
after the 28-byte reply was read and dropped the second check
`01 00 00 00 00 00 00 00`; the next `*IDN?` read back whole. An abort when
nothing is buffered answers `80 <tag>` and reaches no check.

### 1.5 Bluetooth LE

The meter advertises as `DM40A`, `DM40B` or `DM40C` according to its model
(the DM40C unit checked advertises `DM40C`) and carries the FFF0 service with
three characteristics:

| Characteristic | UUID | Use |
|---|---|---|
| notify | `0000fff1-0000-1000-8000-00805f9b34fb` | meter → host: replies, notified |
| info | `0000fff2-0000-1000-8000-00805f9b34fb` | meter → host: model name (`DM40C`), readable |
| write | `0000fff3-0000-1000-8000-00805f9b34fb` | host → meter: commands, written without response |

The host subscribes to FFF1, writes one `\n`-terminated SCPI line to FFF3,
and collects notifications until a `\n`. A reply may arrive over several
notifications. The module takes one Bluetooth connection at a time; USB and
Bluetooth can be used at the same time, each with its own SCPI session.
Bluetooth is on by default; `Settings > Other > Bluetooth` switches it off
(user manual). Bluetooth refuses `DBG:*` and `DIAG*`.

## 2. SCPI message rules

- One USBTMC message carries one or more commands separated by `;`. Each
  command is a full header from the root. Query replies come back in order
  in one response, separated by `;`. A trailing newline on a command is
  optional; every response ends in `\n`.
- A message is at most 256 bytes; one command at most 64 characters; a
  joined text response at most 512 bytes.
- Commands and headers are case-insensitive; short forms are the capital
  letters (`CONF`, `READ?`), long forms the full word (`CONFigure`).
- IEEE 488.2 binary blocks (`#N<len><data>`, then `\n`) exist for waveform,
  logger and file queries; they are not part of the DMM slice.
- Numbers in replies are SCPI NR3 with 7 significant digits in SI units
  (`+1.234567E-03`, V, A, Ω, F, Hz, °C, °F, W). Special values:
  - `+9.90000000E+37` — overload (`OL`).
  - `+9.91000000E+37` — no value (no reading yet, stale, or not measured).

## 3. Functions and ranges

| Function | Header | Mode label | Unit | Fixed ranges |
|---|---|---|---|---|
| DC voltage | `VOLTage[:DC]` | `DC V` | V | 0.06, 0.6, 6, 60, 600, 1000 V |
| AC voltage | `VOLTage:AC` | `AC V` | V | as DC voltage |
| AC+DC voltage | `VOLTage:ACDC` | `AC+DC V` | V | as DC voltage |
| AUTO coupling voltage | `VOLTage:AUTO` | `AUTO V` | V | as DC voltage |
| DC current | `CURRent[:DC]` | `DC A` | A | 0.0006, 0.006, 0.06, 0.6, 6, 10 A |
| AC current | `CURRent:AC` | `AC A` | A | as DC current |
| AC+DC current | `CURRent:ACDC` | `AC+DC A` | A | as DC current |
| AUTO coupling current | `CURRent:AUTO` | `AUTO A` | A | as DC current |
| Resistance | `RESistance` (`FRESistance` is the same) | `Ω` | Ω | 60, 600, 6k, 60k, 600k, 6M, 60M Ω; above 60 MΩ selects the experimental 600 MΩ |
| Continuity | `CONTinuity` | `Continuity` | Ω | none |
| Diode | `DIODe` | `Diode` | V | none |
| Capacitance | `CAPacitance` | `Capacitance` | F | 60 nF .. 60 mF (6e-8 .. 6e-2 F); the 6 nF range is the same range and `CONFigure?` can report it as `6e-9` |
| Frequency | `FREQuency` | `Frequency` | Hz | autorange only (60 Hz .. 60 MHz) |
| Temperature | `TEMPerature` | `°C` or `°F` | °C or °F | none |
| Power meter | `POWer` | `DC Power`, `AC Power` or `AC+DC Power` | W | two axes (V and I); P in W is the reading |

The power meter is an opendm40 addition: the DM40 manual has no row for it.
Its accuracy is stated only as opendm40's own inference
(power-meter-and-misconnect §3.5, marked INFERRED there: V and I as the
stock AC functions, P within about 1 % at PF 0.5 or better after a
reactive phase calibration). The display resolution follows the V and I
range pair (§4), and the overload is the A input's, whose OVLD/10A table
covers the A functions and the power meter alike (opendm40 manual, hints
table).

`CONFigure?` replies with a quoted string:
`"VOLT +6.000000E+00,+1.000000E-04"` (function, range, resolution),
`"CONT"`, `"DIOD"`, or the power meter `"POW AUTO,AUTO"` (V and I axis
state or range). The range is the present rung even while autoranging.

`UNIT:TEMPerature?` answers `C` or `F`. The temperature reading is in that
unit; `Settings > Multimeter > Temp unit` and the temperature page switch it.

## 4. Polling and readings

The reading poll is one joined query:

```
CONF?;UNIT:TEMP?;VOLT:RANG:AUTO?;CURR:RANG:AUTO?;RES:RANG:AUTO?;CAP:RANG:AUTO?;FREQ:RANG:AUTO?;CALC:AVER:STAT?;READ?;POW:VOLT:RANG?;POW:CURR:RANG?;FETC:BURDen?;FETC:POW:ALL?;POW:COUP?;POW:BURDen:STATe?
```

The host sends it as one message behind `*CLS;`, which clears the error
queue: outside the current functions `FETCh:BURDen?` queues `-230,"Data
stale"` on every poll, and the queue holds eight entries; outside the power
meter the firmware queues `-221,"Settings conflict"` for `FETCh:POWer:ALL?`
and leaves its field out of the reply. `[HARDWARE]` On
2026-12-27 over USB, five such polls in a row left `SYST:ERR?` answering
`0,"No error"`; a statistics session and AutoHold stayed on across such
polls over USB and Bluetooth LE. A recording stores the queries without the
`*CLS;`.

The reply is the fifteen replies in order, fourteen outside the power
meter, separated by `;`; `CONFigure?` is quoted and may contain commas
inside its quotes. `CALC:AVER:STAT?` answers `1` while the MIN/MAX/AVG
statistics session is on and `0` while off. The
auto-range query for the selected rangeable function answers `1` (autorange)
or `0` (fixed range). `FETCh:BURDen?` answers the burden voltage in V of
the latest reading of a current function (§10). `FETCh:POWer:ALL?` answers
thirteen comma-separated numbers (§10) and `POWer:COUPling?` the power
meter's coupling, `DC`, `AC` or `ACDC`. `POWer:BURDen:STATe?`
answers `1` while At load is on and `0` while off. On, the meter reports
the load's V and P, and the reply's DC parts of V and I stay the raw
readings (§10).
`[HARDWARE]` 2026-12-31 over Bluetooth LE: it answered in DC V too, and
with it on the thirteen values kept coming, V and P shifted and the DC
parts did not.
Querying a function that is not selected is no error and answers `1`
(`:RANGe:AUTO?`); `:RANGe?` and `:RESolution?` on another function answer
`+9.91E37`. Continuity, diode and temperature have no range; frequency's
range is autorange only; the power meter's `VOLT:RANG:AUTO?` and
`CURR:RANG:AUTO?` report its V and I channels.

`POW:VOLT:RANG?` and `POW:CURR:RANG?` answer `AUTO,<range>` or
`MAN,<range>` (for example `AUTO,+6.000000E+00`), naming the present rung
even while autoranging. Outside the power meter they still answer without an
error, repeating the power meter's last reported or current ranges.

`READ?` returns a fresh reading of the present function. After a function or
range change it waits for the input to settle: a fraction of a second for
DC V and DC A, about 2 s for resistance, up to about 3.9 s for AUTO coupling.
`+9.91000000E+37` with `Data stale` is the reply when no reading comes within
1.9 s after settling, or when the function changed on the meter while the
read waited or between `CONFigure?` and `READ?` (so a reading is never filed
under the wrong function). Once a function is running, `READ?` returns the
next reading or the latest one if none arrives within 0.85 s. The first
reading on the 60 MΩ and 600 MΩ ranges can take up to 8 s after a switch
(user manual). `[HARDWARE]` Over USB, the first reading after a
switch took up to 3.37 s (AUTO V), 2.02 s (AUTO A) and 0.63 s (resistance) on
2026-12-26; on 600 MΩ with the leads open the first poll, about 1 s after the
switch, got the no-reading sentinel and `OL MΩ` came about 1 s later
(2026-12-27).

`FETCh?` returns the displayed reading without waiting for a new one;
`MEASure:<FUNC>?` selects and reads in one step. Neither is in the poll.

The meter displays each reading in the unit and digits of the range it is
on, as `DBG:READout?` reports (USB only). The range rung picks the display
prefix: voltage `mV` below 1 V and `V` from the 6 V rung up; current `µA`
(both the 600 µA and 6000 µA ranges), `mA` or `A`; resistance `Ω`, `kΩ` or
`MΩ`; capacitance `nF` or `µF` (the 6 mF and 60 mF ranges display in `µF`).
The `CONFigure?` resolution field (in SI units) is the displayed step,
including the RATE extra digit; temperature keeps `0.1` °C or °F, continuity
0.01 Ω and diode 0.0001 V, which carry no resolution in `CONFigure?`. A
value that rounds to zero from below shows without its sign. The power meter's
`CONFigure?` carries its V and I ranges instead of a resolution, and reports
`AUTO,AUTO` when both autorange; `POW:VOLT:RANG?` and `POW:CURR:RANG?` then
name the present V and I rungs. `[HARDWARE]` On 2026-12-26 over USB, with the
meter autoranging on 6 V × 600 µA and P showing 0.0000 mW, `DBG:READout?`
answered `F,mW,+1.730243E-09,0,AUTO` and the two range queries answered
`AUTO,+6.000000E+00` and `AUTO,+6.000000E-04`. The displayed unit and
decimals follow the product of the two rungs: below 1 W full scale mW, below
9 kW W, from 9 kW kW; the decimal count falls as the full-scale product in
the displayed unit rises (3.6 mW shows 4 decimals, 360 W shows 2).

## 5. Selecting a function or range

- `CONFigure:<FUNC>` with no range selects the function in autorange.
- `CONFigure:<FUNC> <range>` selects function and range: a number picks the
  smallest range that holds it (`CONF:VOLT 10` = 60 V); `AUTO`, `DEF` or no
  range is autorange; `MIN`/`MAX` the smallest/largest; a value above the
  largest is `Data out of range`.
- `SENSe:<FUNC>:RANGe` (or the `CONFigure:<FUNC>` second parameter) takes
  the same range values. `:RANGe:AUTO` takes `ON`, `OFF` or `ONCE`.
- Continuity, diode and temperature take no range (`Undefined header`).
- The SCPI reference says a range or resolution change is refused
  (`Settings conflict`) while a logger session runs or the Wave view is
  open, with `CONFigure` then only selecting the function. On our DM40C with
  the Wave view open, `CONFigure:VOLT:DC 60` left the range at 6 V and queued
  no error. A range value above the largest instead queues
  `-222,"Data out of range"`.
- Setting a range turns REL off. Changes take effect on the meter's screen
  as well as over SCPI.
- `[SENSe:]<f>:RANGe:AUTO OFF` in autorange keeps the present rung, as the
  AUTO key's first press does; `ON` returns to autorange. A set naming a
  function that is not the selected one is refused (`-221,"Settings
  conflict"`), so the host asks `CONFigure?` for the selected function
  before a range command rather than trusting its last reading, which can
  lag a dial turn. `[HARDWARE]` On
  2026-12-27 over USB, `VOLT:RANG:AUTO OFF` in DC V autoranging on the 6 V
  rung left the reading fixed on 6 V, and `CONFigure:VOLT:DC AUTO` returned
  it to autorange. The bare `VOLT:RANG:AUTO OFF` was accepted in AC V and
  AC+DC V and the bare `CURR:RANG:AUTO OFF` in AC A and AC+DC A too, each
  leaving a fixed range that `CONFigure:<f> AUTO` released.
- A manual range below the current through the meter does not read `OL`:
  `CONFigure?` keeps the range while `READ?` answers the current as the
  10 A shunt measures it, and `FETCh:BURDen?` that shunt's drop. `[HARDWARE]`
  On 2026-12-27 over USB, with about 10 mA flowing and the 6000 µA range
  selected, the reply was `"CURR +6.000000E-03,…"…-9.877402E-03 … -9.877402E-05`;
  the 600 µA range answered no value, then reported the 10 A range.
- The temperature unit is global, not per function: `UNIT:TEMPerature C` or
  `F` sets it. `CONFigure:TEMPerature` selects the function and keeps the
  present unit, so reading in a given unit takes both commands.
- The power meter's coupling is `POWer:COUPling DC|AC|ACDC` — the same
  switch as the page's W button (`AUTO` is accepted for `ACDC`, deprecated).
  It applies at once and answers nothing. Entering the function from another
  starts in DC, so the coupling goes out after `CONFigure:POWer`; when the
  meter is already in the power meter the `CONFigure:POWer` is skipped — a
  bare one resets both axes to AUTO and aborts a running job. As with the
  temperature unit, the host sends both commands to land in a given
  coupling from another function. `[HARDWARE]` 2026-12-29 over Bluetooth
  LE, the meter's page confirming each coupling: from DC V, switching to
  AC+DC Power landed in the power meter in AC+DC; in the power meter on
  the AUTO pair, switching to AC Power changed only the coupling, both
  axes staying autoranging; the page's W taps AC → AC+DC → DC were each
  followed by the mode list marking the same coupling; and a repeat from
  DC V landed in DC.
- The power meter's At load is `POWer:BURDen:STATe ON|OFF` — the page's
  `@load`, taking the meter's own voltage drop off V and P so they are the
  load's (§10). It applies at once and answers nothing, and defaults to OFF;
  the poll asks its state (§4); its effect on a reading is the
  `[HARDWARE]` 2026-12-31 record in §10.

## 6. Error queue

Each link has an 8-entry error queue. `SYSTem:ERRor?` removes and returns
the oldest entry as `<code>,"<text>"`, or `0,"No error"` when empty.
`SYSTem:ERRor:COUNt?` answers the count; `*CLS` clears the queue. Set
commands have no reply; a bad value queues one of `Missing parameter` (-109),
`Illegal parameter value` (-224) or `Data out of range` (-222). Other codes
used here: -100 `Command error`, -113 `Undefined header`, -221 `Settings
conflict`, -230 `Data stale` (the reply is a sentinel or an old value, e.g.
`+9.91E37` / `+9.9E37`), -350 `Queue overflow`. When the queue is full, the
newest entry becomes `-350,"Queue overflow"` and further errors are lost
until it is read.

## 7. Identification and detection

`*IDN?` replies with four comma-separated fields:
`Alientek,DM40C,<serial>,opendm40 <version>`. The third field is the 24-hex
chip UID, the same as the USB serial number. With
`SYSTem:IDN:EMULation 34401A` the first two fields become
`HEWLETT-PACKARD,34401A` and the serial field `0`, while the firmware field
stays `opendm40 <version>`.

Detection sends `*IDN?` and recognises the fourth field's firmware name
`opendm40`. The stock firmware has no USBTMC interface and no SCPI link over
Bluetooth, and answers none of these commands.

## 8. Statistics (MIN/MAX/AVG)

`CALCulate:AVERage:STATe ON` starts the statistics session: the statistics
restart, the timer turns orange `REC`, and the meter does not power off while
it runs; the statistics are otherwise computed and shown all the time.
`CALCulate:AVERage:STATe OFF` stops it, and queues nothing when it is off
already; `CALCulate:AVERage:STATe?` answers `1` or `0`. `CALCulate:AVERage:CLEar`
restarts the statistics (`[HARDWARE]` 2026-12-27 over USB: the count read 0
at once and about 4 a second later); `CALCulate:AVERage:MINimum?` and `:MAXimum?` read
the extremes; `CALCulate:AVERage[:AVERage]?` the mean, `CALCulate:AVERage:COUNt?`
the number of samples and `CALCulate:AVERage:SDEViation?` the sample standard
deviation. The host reads none of the statistics: it tracks MIN, MAX, mean
and σ over the readings it took itself, and the meter's cover every sample of
its own. `CALCulate:AHOLd` is AutoHold (§10), a different function. There is
no SCPI command for manual HOLD or REL.

## 9. Implementation notes

- A reply line can contain `;` only as the field separator outside double
  quotes; `CONFigure?` quotes its whole field. Split on `;` outside quotes.
- The sentinels compare as floats (`|v| >= 9.905e37` for no value,
  `|v| >= 9.895e37` for overload): the reference writes them with different
  digit counts (`+9.9E37` and `+9.90000000E+37` both appear for overload).
- Ranges in `CONFigure?` match a rung within 0.1 % of its value; the meter
  prints 7 significant digits.
- A joined text reply does not fit the 512-byte limit if many long queries
  are added, and a message is at most 256 bytes; the poll above stays under
  both.
- `*CLS` before any set is queue hygiene only; `*RST` changes nothing.

## 10. Values and controls without SCPI

Several opendm40 DMM values and controls have no SCPI query or command in
the firmware's DMM slice:

- Manual HOLD and REL: neither can be set or queried, and their state is not
  in the joined poll. `DBG:READout?` reports HOLD, but `DBG:*` is refused
  over Bluetooth.
- AutoHold (`CALCulate:AHOLd ON|OFF / ?`): the enabled state is available,
  but not whether it is waiting or has captured a reading, so a reading
  cannot be marked as the one AutoHold captured. `READ?` stays live while it
  holds one: `[HARDWARE]` on 2026-12-27 over USB, with AutoHold on and a
  stable 10 mA, 25 polls over 13 s each answered a fresh reading.
- The burden voltage (`FETCh:BURDen?`) is a sub-value of the current
  functions, in mV below 1 V with three significant digits (two below
  10 mV), as the meter's page showed it: `[HARDWARE]` 2026-12-27, a 1.5 V
  cell through 150 Ω, 10 kΩ and 82 kΩ, the page showed `-4.99`, `-7.17` and
  `-0.88 mV` and the sub-value the same, over USB and Bluetooth LE (the user
  manual's example writes `5.9 mV` where this gives `5.90`). Its no-reading
  reply is the overload number
  `+9.9E37`, outside the current functions and when there is no reading, so
  that value gives no sub-value. `[HARDWARE]` On 2026-12-27 over USB, 9.99 mA
  on the 60 mA range answered `-4.994167E-03` V (the 0.5 Ω shunt) and the
  same current on the 10 A range `-1.065858E-04` V (10 mΩ); open leads
  answered a few hundred nV of noise.
- AC+DC and AUTO coupling: `READ?` gives the combined total (AC+DC) or the
  part AUTO picked. The separate AC and DC parts shown on the meter have no
  query; `VOLTage:COUPling?`/`CURRent:COUPling?` only names the part AUTO
  shows.
- AC V, AC A and Frequency: the secondary frequency and duty cycle shown
  above the reading have no query; Frequency's `READ?` is frequency only.
- DC mA: the 4–20 mA loop percentage has no query.
- The bargraph level, the five-box history row and the low-battery state
  have no query.
- Power meter: `FETCh:POWer:ALL?` answers, as plain numbers, P, S, Q, PF,
  Vrms, Irms, F, the energy in Wh, the energy timer in seconds, the DC parts
  of V and I, VAh and the voltage drop in the meter (Vb), in that order; a
  value not measured is `+9.91E37`. `MEASure:POWer:APParent?`, `:PFACtor?`,
  `:ENERgy?`, `:REACtive?`, `:VOLTage?` and `:CURRent?` read one each. One
  timer runs for Wh and VAh alike: the reply's seconds count both.
  Not reported: the mean power (AVG), and the AC parts of V, I and P. The
  reply composes as V = hypot(V_ac, V_dc), I = hypot(I_ac, I_dc) and
  P = P_ac + V_dc·I_dc (the firmware's `totals`). With At load on the
  reported V and P are the load's: P_L = P − I²·R and
  V_L² = V² − 2·R·P + R²·I² for the current path's resistance R
  (power-meter-and-misconnect §3.6), which is V − I·R for DC,
  while the DC parts stay the raw readings, so the parts no longer compose. Every value on
  the page carries the firmware's formatters' unit and digits:
  V and I and their parts in their rung's decimals (6 V four
  down to 1000 V one; I in µA, mA or A by pairs of rungs, 6 mA as
  6000.0 µA), the P parts in the main reading's format, PF three decimals,
  S and Q in the unit and digits S's size picks (below 1 VA mVA and mvar,
  three digits; else four), f three digits with kHz from 1000 Hz and no
  MHz step, Energy in mWh, Wh or kWh on the firmware's fixed decimals, VAh
  five digits and the burden voltage four, none past four decimals. The energy box drops a decimal when its unit is too
  wide for the pixels. `[HARDWARE]`
  2026-12-30 over Bluetooth LE, the mains SMPS load in AC and AC+DC
  coupling on the 600 V × 600 mA autoranging pair: every sub-value's digits
  matched the page, and the derived parts its part lines (DC 1.42 V,
  4.18 mA and 0.01 W beside the AC ones, 13.94 W of 13.95 W). Captured as
  the verified `power_ac` and `power_acdc` steps. `[HARDWARE]` 2026-12-30
  over Bluetooth LE, a DC supply into a DC load (3.92 V, 18 mA, 72 mW), At
  load off: in DC coupling the digits matched the page on the 6 V and 60 mA
  rungs, with PF, S, Q and f `--` there; in AC+DC coupling
  the DC parts equal the totals and every derived AC part reads zero, the
  page's showing no noise either. `[HARDWARE]` 2026-12-27 with the
  leads open, DC coupling: PF read 1 and F `+9.91E37`; AC+DC coupling: PF
  and F read 0. `[HARDWARE]` 2026-12-29, a mains SMPS load of about 15 W
  and PF 0.43 over Bluetooth LE, compared with the meter's page: AC
  coupling every field carries the load (P 13.6–16.2 W, S 31–36 VA, Q
  28–32 var, F 49.99 Hz) and Energy and VAh accumulate; DC coupling P, V
  and I are noise-level DC parts matching the page (`-0.39 mW`, `0.1193 V`,
  mA), Energy and VAh showed no change over the comparison, PF read `-1`,
  the sign of the negative P (the page `--`), with S and Q near zero and F
  `+9.91E37`; AC+DC coupling reports the DC parts beside the AC ones, V DC
  digit-exact against the page (`1.42973 V` against `1.43`) and I DC
  noise-level mA; the side column carries no VAh in this coupling, and the
  reply's VAh still accumulated. The page's `Vb` is the burden sub-value,
  matching it in all three couplings
  (`0.067` V in AC+DC, `0.001` V in DC, `0.066` V in AC). In the DC method
  the page blanks PF, S, Q and f (`ui_power`: "DC method: no phase
  relation, no AC"), but the reply carries PF, S and Q as numbers there —
  PF the sign of P, S and Q at the noise level — and f as a no-value. The
  side column shows VAh in DC and AC; in AC+DC it carries none, and a tap
  on the main value shows it (the firmware's `side_geom`). `[HARDWARE]`
  2026-12-31 over Bluetooth LE, a source with a real AC part (V 1.6265 V of
  DC 0.9892 and AC 1.2911, I 10.755 mA of DC 9.306 and AC 5.391), AC+DC
  coupling: the six parts composed to their totals; with At load on the
  reply kept all thirteen values with V and P shifted — the reported V fell
  3.8 mV (1.6265 → 1.6227 V), what the formula above gives for the 0.5 Ω
  shunt, less than the 5.37 mV burden as I is not in phase with V — and Energy
  read in mWh below 1 Wh (0.29 mWh, 83 s of a 12.3 mW load).
- The Inrush page is outside the DMM slice but does have SCPI:
  `INRush[:STATe]`, `INRush:ARM`, `INRush:THReshold`,
  `INRush:CONDition?`, `INRush:FETCh?`, `INRush:FILE?`, `INRush:PREamble?`
  and `INRush:DATA?` (see [reverse-engineering-approach.md](reverse-engineering-approach.md)).
