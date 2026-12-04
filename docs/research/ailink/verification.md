# AiLink verification

Open checks for AiLink's Bluetooth clamp-meter type: the Holdpeak HP-7200-APP and HP-770HC-APP; no issue is open. What real meters have confirmed is tagged `[HARDWARE]` in the [spec](reverse-engineered-protocol.md); checks that span families are in the [verification backlog](../../verification-backlog.md).

## HP-770HC-APP

- **Plain HP-770HC-APP.** Our meter is the HP-770HC-APP-C, the same meter with an inverted LCD that shows a Bluetooth sign where the plain model's shows "RS232" ([§1](reverse-engineered-protocol.md#1-models-and-identification)). On a plain one, check that the RS232 sign is B0 bit 3, as the -C's Bluetooth sign is.
  - Decides: the spec's B0 bit 3 for that model; the decoder reads the bit as nothing, and another bit would ask for a report. Needs: a plain HP-770HC-APP, step `dcv`.
