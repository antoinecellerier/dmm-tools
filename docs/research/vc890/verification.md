# VC-890 verification

Open checks for the Voltcraft VC-890, issue
[#14](https://github.com/antoinecellerier/dmm-tools/issues/14).
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). No VC-890 has been read
yet: every item waits on a first report.

## First report

- `dmm-cli --device vc890 capture --unverified` — one polled frame confirms
  the [polled model](reverse-engineered-protocol.md#communication-model----vendor)
  and settles most items below. Needs any VC-890 on its USB interface
  adaptor. (#14)
- A settings sub-step with `status: error`, or the `remote control unreliable
  on this meter` line, in that run — names a command the meter refused.
  Needs the gate steps passed. (#14)

## Frames

- The 66-byte frame's offsets, and what Displays 4-6 and the second frequency
  unit hold outside COMP ([Live Data Frame](reverse-engineered-protocol.md#live-data-frame-66-bytes----vendor))
  — decides the offsets and any aux values. Needs the mode steps, LCD noted. (#14)
- What an overload or a blank reading sends: the [VC-880's item](../vc880/verification.md), which the shared `parse_value` follows.
- What the frame sends in the SETUP menu, whose status bytes name no Setup bit
  — decides whether a menu number needs an arm in `parse_value`, where it now
  reads as a measurement. Needs the menu open, LCD noted. (#14)
- The inbound checksum's byte order, which Rev 1.3 omits ([Frame Format](reverse-engineered-protocol.md#frame-format----vendor))
  — every frame failing BE16 means another order or scheme. Needs any
  capture. (#14)
- The remapped function codes and the 6/60/600 ranges ([Function Codes](reverse-engineered-protocol.md#function-codes----vendor))
  — decides `FUNCTION_TABLE` and `range_table`, and so which bytes read with no
  unit. Needs every mode step. (#14)
- The range byte in ACV LPF, which the vendor never reads and the manual gives
  four ranges ([Range Tables](reverse-engineered-protocol.md#range-tables----vendor))
  — decides whether `lookup_range` keeps 1000 V fixed. Needs `lpf` at two voltages a decade apart. (#14)
- Display 1's digits at capacitance range `0x32` (6 µF; Rev 1.3's "6000 nF"),
  `6.0000` or `6000.0`, which our µF reads 1000× high — decides `range_table`'s
  unit there. Needs `cap` on a 1-6 µF capacitor, LCD noted. (#14)
- Whether frequency ever sends range `0x37` (600 MHz, the vendor software's
  alone) — decides `range_table`'s top rung. Needs `hz` and `set range 600MHz`. (#14)

## Status bytes

- Every bit of bytes 56-61 and their `0x30` prefix, both Rev 1.3's
  ([Live Data Frame](reverse-engineered-protocol.md#live-data-frame-66-bytes----vendor))
  — decides the bits read and reported. Needs the mode steps. (#14)
- Sign1 (byte 56 bit 2) against the display's `-` — decides whether the sign
  comes from the bit or the text. Needs `dcv_negative`. (#14)
- Which battery gear, `0x30`-`0x33` (byte 62), goes with the meter's
  low-battery symbol — decides `low_battery`, set on gear 0 alone. Needs the
  `battery` step with a fresh pack and with one the meter flags as low. (#14)
- Byte 63's misplug values, and whether each names the jack or the dial —
  decides the misplug mask. Needs the `misplug*` steps. (#14)
- Whether byte 63's Memory_Overwrite (bit 2) follows the memory-type setting or
  a full memory — decides an overwrite flag. Needs memory set to overwrite,
  before and after it fills. (#14)
- Comp (byte 60 bit 2) while the meter compares — confirms the `comp` flag.
  Needs `comp`. (#14)

## VOID with a live reading

- Whether Void (byte 59 bit 3; the manual's "data memory contains no values")
  ever accompanies a live reading — decides whether `flags.void` stays a
  reading flag and the VOID badge's wording. Needs VIEW on an empty memory. (#14)

## Exchanges

- Whether the meter answers a poll only after REL/PC is held, as the VC-880
  streams only then — decides the setup text. Needs any VC-890. (#14)
- Whether the meter needs the ack burst or only takes it ([Communication Model](reverse-engineered-protocol.md#communication-model----vendor))
  — decides whether every exchange keeps it. Needs a hidapi script or dev
  build without it. (#14)
- What answers a button command, a Result (`0xFF`) as Voltsoft waits for or a frame
  of its own type, and any frame ahead of the poll's live frame — decides
  `ECHOED_COMMANDS` and whether `write_button` waits. Needs a raw trace around a press. (#14)
- One GetDeviceID exchange returning the name, where the vendor tries up to
  10 times — decides whether `get_name` retries. Needs a connect under
  `RUST_LOG=dmm_lib=debug`, its `device name` line. (#14)

## Mode switching

- `dmm-cli --device vc890 get mode` on every position against the
  [dial table](reverse-engineered-protocol.md#rotary-positions-and-shiftsetup-sub-functions----manual),
  V~'s LPF included — decides `DIAL`. Report symbol and list if they differ. (#14)
- The press order the manual never gives: `set mode "<label>"` per entry
  under `RUST_LOG=dmm_lib=debug` (its `cycle:` lines), or `command select`
  then `read --count 3` round each position. Settles the table's order. (#14)
- `SHIFT did nothing` while the display did change — decides `SETTLE`
  (no delay, two reads, untuned). Needs the mode and the meter's delay. (#14)

## Ranges

- Whether 0x46 steps one rung at a time: `set range <label>` per rung under
  `RUST_LOG=dmm_lib=debug`, then `set range auto`; the `cycle:` lines give
  the press count, and `<label> never appeared` means it does not. Decides
  the range walk. (#14)
- A rung the RANGE button reaches that `get range` omits, or `the mode
  changed to <mode>` (0x46 moving the function byte) — decides
  `range_table`. Needs a stable input. (#14)

## HOLD, REL and MAX/MIN/AVG

- The order 0x49 walks MAX, MIN and AVG, and whether AVG (byte 57 bit 1)
  lights on its step alone: `set minmax max`, `min`, `avg`, `off`, each with
  the LCD's badge — decides `flag_states` and the `avg` flag. (#14)
- Whether every mode takes HOLD, and REL outside the five the manual
  excludes ([Rotary positions](reverse-engineered-protocol.md#rotary-positions-and-shiftsetup-sub-functions----manual))
  — decides where they are offered. Needs `set hold on`/`off`, `set rel
  on`/`off` on two or three positions. (#14)
- Whether the capture's sweeps, which press REL in those five modes, spend
  their three-refusal budget there: `cont` and `diode` sweep before REL has
  worked once — decides whether those modes offer REL. Needs any capture;
  `drive: disabled` in its report means they did. (#14)
- Which buttons a held meter drops — decides whether a walk needs its
  HOLD-off retry here. Needs `set hold on`, then `set mode` or `set range`. (#14)

## Commands

- What `light` (0x4B, the VC-880's backlight toggle) does on the VC-890's
  OLED, whose H/LIGHT held about 2 s steps three brightness levels (manual
  §22) — decides whether it offers `light`. Needs `command light`. (#14)
- Whether `command range`, `auto`, `minmax` and `exit_minmax` (dmm-gui's RANGE,
  AUTO, MAX/MIN/AVG and ×) act as the meter's own keys do — decides those
  buttons and the CLI reference's `range` row. Needs the LCD noted. (#14)
- What the AUTO flag says in a function with one range — decides which of RANGE
  and AUTO lights there. Needs that function and `read --count 1`. (#14)

## Detection

- Whether a VC-890 answers `0x5E` on the first attempt: the vendor software
  retries up to 10 times, flushing between — decides whether detection's one
  poll is enough. Needs a VC-890 under `auto`. (#14)
- What detection's probes do to a VC-890:
  [Device auto-detection](../../verification-backlog.md#device-auto-detection).
  Its detection row:
  [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with).
