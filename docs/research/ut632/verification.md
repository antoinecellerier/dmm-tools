# UT632 verification

Open checks for the UT632 and UT632N, researched from UNI-T's software but not
implemented; no UT632 has been captured and no issue is open yet.
Checks that span families are in the [verification backlog](../../verification-backlog.md).

## Wire format

Each capture: the UT632 on its CH9325 cable, running
`RUST_LOG=dmm_lib=trace dmm-cli --device ut804 debug --count 0` for a few
seconds with a reading on the LCD; attach that log. The UT804 path leaves the
bridge at 2400 baud and logs every UART byte as `CH9325 RX` before parsing;
its start-up sends one 0x5A trigger byte, whose effect on a UT632 is unknown.

- The payload against uci.dll's eight bytes ([§4](reverse-engineered-protocol.md#4-wire-format-as-far-as-it-follows)),
  and what the unit code `;` means on the LCD — decides the parser. Needs that
  capture on several ranges, noting the LCD.
- The frame length, at least nine data bytes and CR LF [DEDUCED] (§4), and what
  the ninth byte carries — decides the extractor. Needs that capture.
- Whether every frame carries `q` in byte 7: uci.dll passes over a frame
  without one (§4) — decides how the extractor tells a UT632 from a UT804.
  Needs that capture.
- How a negative value is sent, if the meter shows any: uci.dll reads no sign
  (§4) — decides the parser. Needs that capture.
- The line format, data bits and parity ([§1.2](reverse-engineered-protocol.md#12-uart-parameters--vendor))
  — the app's 8N1 port settings do not show it. Decides the transport's UART
  setup. Needs that capture.
- Whether the meter sends unprompted or needs a button press first — decides
  whether connecting needs a step from the user. Needs that capture, with and
  without the send button.
- Whether the UT632N sends what the UT632 does — decides one entry or two.
  Needs that capture on a UT632N beside a UT632.

## Vendor sources

- Whether UNI-T's general-purpose PC software ([backlog](../../verification-backlog.md#vendor-sources))
  drives a UT632 and how it decodes it — a second vendor source for §4.
