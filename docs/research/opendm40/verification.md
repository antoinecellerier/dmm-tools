# opendm40 / Alientek DM40 — open checks

The DM40C running opendm40 0.4.1 is `Verified` over USBTMC and classic
Bluetooth SPP on Linux from full `capture --unverified` runs on 2026-12-24
(PR #1): every capture step, the driven voltage, current and capacitance
ranges, both temperature units, the MIN/MAX session start and stop, and
detection after a restart on both links. No verification issue was opened.
On 2026-12-25 over SPP, the same DM40C also confirmed every manual resistance
rung through `select`, a touch-screen function change, an out-of-range
`CONFigure` refusal (`-222,"Data out of range"`) surfaced as a rejected
command, and settling reads inside the 5 s budget (longest 3.4 s). Over USB
the same day, a `DBG:TAP` function change to Frequency during a poll produced
the `+9.91000000E+37` sentinel and `-230,"Data stale"`; the driver reported no
reading (`----`) and its drain left the error queue empty.

No real-meter or Linux SPP checks remain open.

## Platforms

- Linux: the udev rule and non-root USBTMC open are verified. Bluetooth SPP
  discovery, explicit-address connect and detection after a restart are
  verified on Linux.
- Windows: bind the DM40's USBTMC interface to WinUSB (e.g. Zadig), then
  confirm `nusb` opens it and `dmm-cli list` lists it. Needs a Windows
  machine; untested.
- Windows 10 1803+ classic SPP: unpaired discovery/list, open by name and
  address, detection after restart, phone-app-held error path and
  Bluetooth-off error path (`NoAdapter`/`PoweredOff`). Needs a Windows
  machine with Bluetooth and the DM40; untested.
- macOS: confirm IOKit opens the interface with no driver setup. Needs a
  Mac; untested. Classic Bluetooth SPP is not implemented on macOS
  ([planned](../../future-improvements.md#classic-bluetooth-spp-on-macos)).
- Android 11 and older classic SPP: Location off falls back to bonded peers
  and reports why when none match; other Android versions beyond Android 14
  are unrun. Needs an Android phone with Bluetooth and the DM40. The USBTMC
  link is not claimed on Android.

## Out of scope / later

- Fully automatic emulator run for opendm40 support regression testing (a
  harness around the Renode/USB/IP emulator may need to be written). It is
  intended to run unattended, not as the manual secondary check once
  planned, and does not replace real-meter verification.
- Stock DM40 firmware is out of scope: it has no USBTMC/SCPI link.
- Scope, generator, logger and `MMEMory` commands are later phases.
