# opendm40 / Alientek DM40 — open checks

The DM40C running opendm40 0.4.1 is verified over USBTMC on Linux; what was
run is recorded in the [spec](reverse-engineered-protocol.md). No
verification issue was opened.

## Bluetooth LE

- A capture report whose auto-detection check runs over Bluetooth LE, with
  the meter power-cycled: it is what adds `Bluetooth` to the entry's
  `detection_verified` in the registry. Takes the DM40C on Bluetooth and
  `dmm-cli --device opendm40 capture --adapter <BLE address>`.

## Models not yet run

- DM40A and DM40B, which share the DM40C's registry entry: connect one over
  USB or Bluetooth and run `dmm-cli --device opendm40 capture`. The DM40B is
  the same hardware as the DM40C and the DM40A almost
  ([opendm40 discussion #339](https://github.com/opendm40/opendm40/discussions/339)),
  ([opendm40 discussion #339](https://github.com/opendm40/opendm40/discussions/339)),
  but neither has been read here; a pass flips its row in
  `docs/supported-devices.md`.

## Platforms

- Windows: bind the DM40's USBTMC interface to WinUSB (e.g. Zadig), then
  confirm `nusb` opens it and `dmm-cli list` lists it; confirm Bluetooth LE
  opens the DM40 too. Needs a Windows machine; untested.
- macOS: confirm IOKit opens the interface with no driver setup. Needs a
  Mac; untested.
- Android: the USBTMC link is a stand-in there that finds nothing (see
  [future-improvements](../../future-improvements.md)); a USBTMC device
  would need routing through `UsbManager` first.
