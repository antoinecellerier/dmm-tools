# Brymen BM78xBT verification

Open checks for the BM788BT and BM787BT, issue
[#33](https://github.com/antoinecellerier/dmm-tools/issues/33).
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md), a BM788BT's packets in its §13;
checks that span families are in the
[verification backlog](../../verification-backlog.md). The community SDK
(spec §12) narrows several of these; each still wants a reporter's trace.

## First report

- A first report from a BM787BT — gates its spec tables: its AC V and AC+DC V
  accuracy is lower outside 50-60 Hz (BM787BT manual p.23-24), and nothing
  on the wire picks a table (§1). (#33)

## Capture steps

- `autov_ac` with the screen confirmed — the last unverified step
  (`capture::UNCONFIRMED`). Needs `capture --unverified` and an AC source
  above 1 V. (#33)

## Login

- Whether the meter streams with notifications on before 0x0151, or with no
  login (§3; r4's order works, §13.1) — decides the bring-up order in
  `transport/ble/`. Needs a dev build that subscribes first. (#33)
- What CDD4 holds when read at once after 0x0151 — the reply, or the command
  still in place (reported) — and whether replies also come on CDD5 (§3.2):
  decides a pause before `brymen::log_in`'s read. Needs a trace. (#33)
- Whether the meter checks the address in [5..10] (§5; its own, low byte
  first, works, §13.1) — decides whether the login with zeros, sent when no
  address is known, works. Needs a dev build that sends zeros. (#33)
- The digit order of a non-zero password in 0x0151 (§7.2, §12.3 D3) —
  decides whether a password other than 0000 can be offered
  (`login::PASSWORD`). Needs a meter with a changed password. (#33)
- Error codes 3 and 4, both "invalid password" in r4, and any above 6 (§8)
  — decides the refused-login messages (`login::refused`). Needs a login
  with a wrong password. (#33)
- The reset gesture and its "Org" (§9.2) — decides the refused-login error
  and the activation text. Needs either model. (#33)
- The BM787BT's defaults 0000 and "BM78xBT", not printed in its manual
  (§9.2) — decides the same texts for it. Needs a BM787BT. (#33)
- Password Identification [13] = `00`, sent by four of the app's commands
  (§5; `01` works, §13.1) — settles §5's row. Needs a dev build. (#33)
- How the meter answers 0x0106, 0x0021 and 0x0005, and whether it sends
  0x8000 (§7.3, §8; none needed to stream, §13.1) — settles those rows; the
  driver sends none. Needs a dev build. (#33)

## Advertising and GATT

- The Status byte, the scan response, the OTA-mode advertisement, a service
  UUID, and advertising while connected (§2; §12.3 D4, §12.4) — decides
  whether the search can match more than the name. Needs a passive scan. (#33)
- The device name: 12 characters (r4) or 11 (the app), and a short name's
  padding (§2, §7.1) — settles those rows. Needs a meter renamed by
  Brymen's app, and a scan. (#33)
- Write without response on CDD4 (§2) — settles §2's write-type row; every
  write the driver sends is acknowledged. Needs GATT discovery. (#33)

## Framing

- What the meter sends at an MTU under 155, where 152 bytes do not fit one
  notification (§4, §12.3 D1) — decides whether the open, which requests
  none and warns, must request 185. Needs a host with a small MTU. (#33)

## Readings

- AutoHold with a signal applied: which of the HOLD and AUTO-HOLD bits are set
  while the digits follow it and once one is held (§6.6) — decides whether
  `hold` is right for both, as on the 121GW. Needs AutoHold on a DC source. (#33)
- The minus bit beside an overload, on DC V past the range with the leads
  reversed — decides whether it shows as `-OL`. Needs a DC source above a
  manual range's limit. (#33)
- [27], [24] and [25] on the ranges above each function's lowest (§13.3 has
  the lowest), against §9.6's labels, and any [27] of 3 or 6 (§6.3) —
  decides `decode::scaling`'s reports and unit. Needs a source per range. (#33)
- LoZ AC V, AutoCheck sub `00`, and whether any meter sends the app's sub
  `02` (§6.5) — decides whether `tables::MAINS` keeps `02`. Needs
  `autov_ac`. (#33)
- Line frequency from µA and mA: main `23`, as from ACV and A (§13.3), or
  the struck `03` subs (§6.5) — decides whether `tables::MAINS` keeps
  them. Needs ~Hz pressed in µA and mA. (#33)
- What sets Flag2 `04`, seen in one packet at a HOLD press (§13.2), and
  Flag1 bit 7, the app's TestLead, clear under "InEr" (§6.6) — decides
  whether they stay silent. Needs HOLD pressed several times, traced. (#33)
- The information packet: battery values other than `00`, the Power Source
  Flag, [16..18] as one count, [19] (§6.1, §6.9) — decides which fields are
  reported. Needs a capture at low battery. (#33)
- The RTC once 0x0010 has set it: whether it then survives power-off, and
  binary or BCD in 0x0010 (§6.8, §7.1; §12.2, §12.4) — settles them; the
  driver ignores it and never sets it. Needs a trace. (#33)

## Rate and gaps

- The spacing in capacitance with a large capacitor and in REC's DC+AC, 1/s
  in the manual (§9.4): AC+DC current already comes 1.6 s apart and Ω paused
  4 s (§13.4), against a read's 2 s wait — decides whether a slow function
  ends a read in a timeout. Needs `cap` with a large capacitor. (#33)
- How long notifications stop on a function or range change (§12.4) —
  decides the same. Needs a trace across a SELECT press and
  `manual_range`. (#33)

## Meter behaviour

- Auto power-off after 30 or 15 minutes, what a connection does to it, and
  whether Bluetooth stays on across power-off (§9.1, §9.3) — decides the
  activation text. Needs a connected meter left idle. (#33)
- Any field that differs between a BM788BT and a BM787BT (§1) — decides
  whether both keep one entry, `bm78xbt`. Needs a trace from a BM787BT. (#33)

## Detection

- What the UT61+, UT181A and UT171 probes do to a BM78xBT:
  [Device auto-detection](../../verification-backlog.md#device-auto-detection);
  a cached BM78xBT against a known UT-D07B: [Bluetooth](../../verification-backlog.md#bluetooth).
