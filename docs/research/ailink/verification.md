# AiLink verification

Open checks for AiLink's Bluetooth clamp-meter type: the Holdpeak HP-7200-APP and HP-770HC-APP; no issue is open. What real meters have confirmed is tagged `[HARDWARE]` in the [spec](reverse-engineered-protocol.md); checks that span families are in the [verification backlog](../../verification-backlog.md).

## Frame

- **Icon 2.** B14 bit 0 never lit on the HP-7200-APP or the HP-770HC-APP; by elimination it is the auto power-off sign ([§4.2](reverse-engineered-protocol.md#42-layout)). The HP-770HC-APP turns auto power-off off while it streams (its manual, 5-7), so it cannot show it.
  - Decides: whether `protocol/ailink/decode.rs` names icon 2 as auto power-off and stops asking for a report. Needs: a model that streams with auto power-off on, or Holdpeak naming the sign.

## HP-770HC-APP

- **Plain HP-770HC-APP.** Run the capture list on an HP-770HC-APP without the -C suffix ([§1](reverse-engineered-protocol.md#1-models-and-identification)): check that NCV lights no annunciator, MAX-MIN lights icon 1, B0 bit 3 is the Bluetooth sign, and REL▲ held for over 2 s starts the stream, as on the -C.
  - Decides: whether the -C's results, and the steps they verified in `protocol/ailink/capture.rs`, hold for the HP-770HC-APP. Needs: the meter, the whole run.
