# opendm40 / Alientek DM40 — open checks

The DM40C running opendm40 0.4.1 is `Verified` over USBTMC on Linux from a
full `capture --unverified` run on 2026-12-24 (PR #1): every capture step,
the driven voltage, current and capacitance ranges, both temperature units,
the MIN/MAX session start and stop, and detection after a restart. No
verification issue was opened. On 2026-12-25 over USB, a `DBG:TAP` function
change to Frequency during a poll produced the `+9.91000000E+37` sentinel and
`-230,"Data stale"`; the driver reported no reading (`----`) and its drain
left the error queue empty. A retest on 2026-12-26 after the review changes
confirmed `dmm-cli read` showing native-range digits rounded to `CONFigure?`'s
resolution, a replay written with its `# query:` line and played back, and
the `dm40` alias refused.

No real-meter or Linux checks remain open.

## Platforms

- Linux: the udev rule and non-root USBTMC open are verified.
- Windows: bind the DM40's USBTMC interface to WinUSB (e.g. Zadig), then
  confirm `nusb` opens it and `dmm-cli list` lists it. Needs a Windows
  machine; untested.
- macOS: confirm IOKit opens the interface with no driver setup. Needs a
  Mac; untested.
- Android is deferred beyond this phase; the USBTMC link is not claimed
  there.

## Out of scope / later

- Fully automatic emulator run for opendm40 support regression testing (a
  harness around the Renode/USB/IP emulator may need to be written). It is
  intended to run unattended, not as the manual secondary check once
  planned, and does not replace real-meter verification.
- Stock DM40 firmware is out of scope: it has no USBTMC/SCPI link.
- Scope, generator, logger and `MMEMory` commands are later phases.
