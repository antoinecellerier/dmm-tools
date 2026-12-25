# opendm40 / Alientek DM40 — open checks

The DM40C running opendm40 0.4.1 is `Verified` over USBTMC and classic
Bluetooth SPP on Linux from full `capture --unverified` runs on 2026-12-24
(PR #1): every capture step, the driven voltage, current and capacitance
ranges, both temperature units, the MIN/MAX session start and stop, and
detection after a restart on both links. No verification issue was opened.

## Real meter

- Refused-range error path: send a `CONFigure` range the meter refuses and
  confirm `SYSTem:ERRor?` queues the error while `select` surfaces it.
  Needs a way past `dmm-cli`'s local ladder check (a temporary in-crate
  harness); decides the set-command error check.
- Sentinel and `Data stale`: force `+9.91E37` with `-230,"Data stale"` and
  confirm the parser reports no reading and the following drain leaves the
  error queue empty. Open leads already produce `+9.9E37` (overload).
- Five-second settling budget: time `READ?` after switching to resistance and
  AUTO coupling and confirm the longest wait stays inside the 5 s host
  budget. The captures completed within it but did not time it.
- Touch-screen function change: change function on the meter and confirm the
  next poll reports the new function.
- Resistance manual rungs: the gate steps only ever ran in autorange; its
  60Ω, 6MΩ, 60MΩ (USB) and 600kΩ (SPP) rungs were seen, not every manual rung
  driven by `select`.

## Bluetooth SPP (Linux)

- Phone-app-held error path: close `dmm-cli`, hold the meter link with the
  phone app, and run `dmm-cli --device opendm40 --adapter <address>`: it
  should fail promptly with a stack error rather than hang. The
  Bluetooth-off error path was verified on 2026-12-24.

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
