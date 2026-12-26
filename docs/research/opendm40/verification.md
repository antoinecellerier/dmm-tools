# opendm40 / Alientek DM40 — open checks

The DM40C running opendm40 0.4.1 is `Verified` over USBTMC on Linux from a
full `capture --unverified` run on 2026-12-24 (PR #1): every capture step,
the driven voltage, current and capacitance ranges, both temperature units,
the MIN/MAX session start and stop, and detection after a restart. No
verification issue was opened. On 2026-12-25 over USB, a `DBG:TAP` function
change to Frequency during a poll produced the `+9.91000000E+37` sentinel and
`-230,"Data stale"`; the driver reported no reading (`----`) and its drain
left the error queue empty.

A full retest on 2026-12-26 after the review changes, over USBTMC on the same
DM40C: a full interactive `capture` run after the extended power poll covered
all 96 steps (96 captured, no errors, timeouts or skips, including 73
sub-steps) with the gate leads in place: DC V open, shorted, and reversed on a
1.5 V cell; Ω open, body 2.1 MΩ on 6 MΩ, and shorted 0.023 Ω on 60 Ω. The
first `ohm_body` take drifted to `----` and was retaken. The power step read
`0.0000 mW [AUTO]` on the 6 V × 600 µA ranges, and the golden fixtures were
refreshed from the confirmed samples (manual power from a 600 V × 600 µA SCPI
probe). Auto-detection after a power cycle and cable replug found the meter as
opendm40 over USBTMC and matched the Ω read-back (`OL MΩ`). `DBG:READout?`
confirmed the native display units and digits across voltage, current,
resistance, capacitance, frequency, temperature, diode, continuity and manual
power ranges; it caught the 6000 µA range displaying in µA and manual power
using the firmware's mW/W/kW decimals, both fixed. On 2026-12-26 over USB,
with the power meter autoranging on 6 V × 600 µA, `DBG:READout?` reported
`F,mW,+1.730243E-09,0,AUTO` and `POW:VOLT:RANG?` / `POW:CURR:RANG?` reported
`AUTO,+6.000000E+00` / `AUTO,+6.000000E-04`; the driver now uses those rungs
so auto power shows mW to four decimals as on the meter. A 50 ms USBTMC read timeout
kept the pending IN and the next read received the slow AUTO V reply 1.53 s
later; settling reads took 0.63 s (resistance), 3.37 s (AUTO V) and 2.02 s
(AUTO A); `CONFigure` with 2000 V queued `-222,"Data out of range"`; a
`DBG:TAP` function change was picked up by the next poll; all eight manual
resistance rungs passed; and `--device auto --no-bluetooth read` detected the
meter after `DBG:RESET`. The capture log drained 28 `-230,"Data stale"`
entries.

Over Bluetooth LE on 2026-12-26, the same DM40C listed as `DM40C` and a
supported device, `info` on its Bluetooth address showed the opendm40 GATT
profile (MTU 512), `read --count 5` returned live readings from the joined
poll, and `--device auto --adapter <BLE address> info` detected opendm40 from
`*IDN?`. A full `capture` over Bluetooth LE then ran all 94 steps (94 captured,
no errors, timeouts or skips), and its auto-detection check after power-cycling
the meter found opendm40 and read `OL MΩ`. That run exposed two capture-flow
bugs: the `minmax` step waited for DC V after `power` instead of switching to
it, and the detection read-back asked for Ω instead of switching when the
family's mode choices reached it. Both were fixed and re-verified over
Bluetooth LE: `minmax`/`minmax_off` auto-switched to DC V and captured
REC on/off, and the detection check auto-switched to Ω and read `OL MΩ`.
`detection_verified` now lists USBTMC and Bluetooth.

No real-meter or Linux checks remain open.

## Platforms

- Linux: the udev rule and non-root USBTMC open are verified. Bluetooth LE
  listing, open by address, full capture and detection after a restart are
  verified.
- Windows: bind the DM40's USBTMC interface to WinUSB (e.g. Zadig), then
  confirm `nusb` opens it and `dmm-cli list` lists it; confirm Bluetooth LE
  opens the DM40 too. Needs a Windows machine; untested.
- macOS: confirm IOKit opens the interface with no driver setup, and confirm
  Bluetooth LE opens the DM40. Needs a Mac; untested.
- Android: Bluetooth LE is verified on an Android 14 phone (2026-12-26):
  detection and auto-detection as opendm40, live DC V and Continuity readings,
  mode change, and reconnection after a power cycle. USBTMC is not claimed
  there.

## Out of scope / later

- Fully automatic emulator run for opendm40 support regression testing (a
  harness around the Renode/USB/IP emulator may need to be written). It is
  intended to run unattended, not as the manual secondary check once
  planned, and does not replace real-meter verification.
- Stock DM40 firmware is out of scope: it has no SCPI link.
- Classic Bluetooth SPP is out of scope for this phase; the BLE GATT profile
  is the Bluetooth link.
- Scope, generator, logger and `MMEMory` commands are later phases.
