# opendm40 / Alientek DM40 — open checks

No verification issue has been opened yet for this family. The driver is
`Experimental` until a real DM40 with opendm40 signs off the checks below.

## Real meter

- Run `dmm-cli --device opendm40 capture --unverified` on a DM40 with
  opendm40 installed: every DMM function in the list and its `select`
  ranges. Confirms the joined poll, units, range labels and the mode labels.
- Power-cycle the meter and run `dmm-cli auto`: detection should find it
  over the USBTMC link and the entry's `detection_verified` gains its link.
- Drive `select` for a function and range and `command minmax`; confirm the
  meter's screen follows and a refused range reports the queued error
  (`SYSTem:ERRor?`). Decides whether the set-command error check surfaces
  as intended.
- Time a `READ?` after a function change (resistance and AUTO coupling are
  the long ones) and confirm the 5 s host budget holds; check the sentinel
  `+9.91E37` / `Data stale` path and that the error queue drains after it.
- Confirm `CONF?` + the auto-range queries report the selected function's
  auto flag while the other functions' queries answer `1`; confirm a
  touch-screen function change is picked up by the next poll.
- Add spec tables from the manual after the first hardware capture
  (accuracy, resolution, input impedance), following the spec-data process.

## Bluetooth SPP (Linux)

- With Bluetooth on in the meter's settings and the phone app closed, run
  `dmm-cli list`: the classic peer should appear as
  `[Bluetooth SPP] — C-0-ATK-DM40-CALI` (or `C-1-ATK-DM40-CALI`) with its
address. Confirms BlueZ
  discovery and the name filter.
- Unplug the USB cable and run `dmm-cli --device opendm40` (and `auto` after
  a power cycle): it should find the meter by classic name, connect on
  RFCOMM channel 1, and answer the joined poll. Confirms the SPP transport,
  detection on the link and the classic name.
- Run `dmm-cli --device opendm40 --adapter <classic address>`: it should
  connect by address without a scan, and pin that address on reconnect.
  Confirms the selector path and `bluetooth_selector` reopen.
- Exercise `list`, `read`, `set mode/range` and `command minmax` over SPP:
  same readings and screen changes as USB, with the 5 s settle budget.
  Confirms the newline framing, line-at-a-time replies and the shared SCPI
  behavior on the classic link.
- Turn Bluetooth off in the meter, or hold the connection with the phone
  app, and run `dmm-cli --device opendm40 --adapter <address>`: it should
  report the Bluetooth stack error (typically `Host is down`), not hang.
  Confirms the connect timeout/error path.
- Other platforms: Windows, macOS and Android have no classic SPP transport
  yet; the link is not claimed there.

## Platforms

- Linux: install `udev/70-dmm-tools.rules`, replug the meter and confirm
  `dmm-cli list` shows it with its serial and opens non-root after the
  kernel `usbtmc` driver is detached from the USBTMC interface. Needs a
  Linux seat with logind.
- Windows: bind the DM40's USBTMC interface to WinUSB (e.g. Zadig), then
  confirm `nusb` opens it and `dmm-cli list` lists it. Needs a Windows
  machine; untested.
- macOS: confirm IOKit opens the interface with no driver setup. Needs a
  Mac; untested.
- Android is deferred beyond this phase; the USBTMC link is not claimed
  there.

## Emulator (secondary evidence)

The opendm40 Renode emulator (`emu/`) runs the firmware and exports the USB
device over USB/IP. It needs a private opendm40 checkout with flash dumps,
Renode and root `usbip attach`, so it is a manual step only:

1. Start `emu/run.py fwrs --usbip 0.01` and let the USB/IP server listen on
   TCP 3240 (`busid 1-0`).
2. On a Linux host, `sudo usbip attach -r 127.0.0.1 -b 1-0` (or use the
   emulator's `usbip_client.py` for a single exchange).
3. Run `dmm-cli --device opendm40 debug` / `capture` against the attached
   device: `*IDN?`, one joined poll per function, `select` mode/range and
   `command minmax`.
4. Record the outcome below; the emulator is not a substitute for the real
   meter above.

_No emulator run logged yet._

## Out of scope / later

- Stock DM40 firmware is out of scope: it has no USBTMC/SCPI link.
- Scope, generator, logger, `MMEMory` commands and spec tables are later
  phases.
