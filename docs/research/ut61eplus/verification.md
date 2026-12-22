# UT61E+ verification

Open checks for the UT61E+'s frames and flags and its CP2110 cable, run on
our UT61E+; no issue tracks them. What real meters have confirmed is tagged
`[VERIFIED]` in the [spec](reverse-engineered-protocol.md). The family's
commands, dials, range tables and other models are in
[ut61-family](../ut61-family/verification.md); checks that span families are
in the [verification backlog](../../verification-backlog.md).

## Auto power-off

- Why the meter stays on when polled ([§2.7][s27]): USB turns APO off, each
  request restarts its timer, or APO was off — settles §2.7's [UNVERIFIED].
  Needs the APO symbol at power-on, in `debug`, 15 min after it stops, cable in.
- Flag byte 15 bit 3 in a frame taken with the APO symbol lit — confirms the
  deck's `APO_flag` and decides whether `parse_flags` carries it. Needs the
  first `dmm-cli debug` frame from a meter showing the symbol.

## Low battery

- Flag byte 15 bit 1 in a frame taken with the battery symbol lit
  ([§2.7][s27]) — confirms the deck's `Bat_flag`, which `parse_flags` reads.
  Needs `dmm-cli debug` on a meter whose battery is low.

## AC+DC V

- DC and AC components on different rungs ([§2.7][s27]) — decides whether
  the AC sub-value needs its own range; the display keeps the DC frame's
  (`held_reading.rs`). Needs AC+DC V on an AC signal riding a DC offset.

## Display field

- Whether the LCD too shows the old digits under the new unit when
  auto-ranging steps ([family spec §5.10][f510]) — decides whether `held.rs`
  hides something the meter shows. Needs Ω through a range change, LCD filmed.
- A slow poll across a range change: `held.rs` stops every old reading in the
  captures at their full rate, but not all once a second — decides polling
  faster than asked. Needs `read --interval-ms 1000`, a changing resistance.
- hFE with a transistor fitted ([§2.5][s25]) — only the mode byte has come
  from the meter; decides whether `parse_measurement` reads the display as a
  plain number. Needs step `hfe`, a transistor in the socket.

## Power cycle

- The meter switched off and on at another dial position mid-session — the
  checksum error the [backlog's defect](../../verification-backlog.md#connection)
  records should be gone since `Dmm` drops input after a timeout; a rerun under
  `dmm-gui` on the CP2110 cable decides whether it closes.

[s25]: reverse-engineered-protocol.md#25-mode-byte-values--vendor
[s27]: reverse-engineered-protocol.md#27-flag-bytes--vendor
[f510]: ../ut61-family/reverse-engineered-protocol.md#510-digits-kept-while-ranging--verified-ut61e-and-ut161e
