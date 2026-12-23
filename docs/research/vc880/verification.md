# VC-880 verification

Open checks for the Voltcraft VC-880 and VC650BT, issue
[#13](https://github.com/antoinecellerier/dmm-tools/issues/13).
What real meters have confirmed is tagged `[HARDWARE]` in the
[spec](reverse-engineered-protocol.md); checks that span families are in the
[verification backlog](../../verification-backlog.md). No VC-880 or VC650BT
has been read yet: every item waits on a first report.

## First report

- `dmm-cli --device vc880 capture --unverified`, REL/PC held first — settles
  most items below; report sub-steps with `status: error` and any `remote
  control unreliable` line. Needs a VC-880 on its CP2110 cable. (#13)

## The VC650BT

- A VC650BT's capture, Voltsoft treating it as a VC-880 ([approach doc §1](reverse-engineering-approach.md#1-voltsoft-installer-conrad-item-124609124411))
  — decides whether it stays on the VC-880 parser. Needs a VC650BT and
  `dmm-cli --device vc650bt capture --unverified`. (#13)
- Its top ranges: what 0x33 means on its 600 V voltage functions and
  low-pass, and whether capacitance ever sends 0x36 ([§4.2](reverse-engineered-protocol.md#42-range-tables-byte-5----vendor--known))
  — decides its range labels and ladder. Needs `set range` on V⎓ and ⊣⊢. (#13)
- Its Device ID starting `0010`, the VC-880's `0009` ([§5](reverse-engineered-protocol.md#5-commands-host--meter----vendor))
  — confirms `entry_for_device_id`, which tells an auto-detected VC650BT to
  pick its own entry. Needs `dmm-cli info`, the ID's first four digits only. (#13)
- Its dial: Lo under V~, °C/°F under mV, Hz % its own position ([§4.4](reverse-engineered-protocol.md#44-rotary-positions-and-shiftsetup-sub-functions----manual))
  — confirms `VC650BT_DIAL`, which is its manual's. Needs `--device vc650bt
  get mode` on each position; report any mismatch. (#13)

## Link and streaming

- Whether it streams unasked, only once REL/PC is held ([§6](reverse-engineered-protocol.md#6-communication-model----vendor))
  — decides `init`'s no-trigger path. Needs `dmm-cli --device vc880 debug`
  before and after holding REL/PC. (#13)
- Frames per second against the manual's 2-3 ([§4](reverse-engineered-protocol.md#4-live-data-payload-type-0x01-39-bytes----vendor))
  — decides the settle budget, which counts reads (`SETTLE` in `vc880.rs`).
  Needs a few seconds of `debug`. (#13)

## Frames and display

- 39-byte LiveData frames, AB CD and a BE16 sum, read at Rev 2.4's 8N1 ([§1](reverse-engineered-protocol.md#1-transport-layer----vendor)-[§3](reverse-engineered-protocol.md#3-message-types----vendor))
  — decides the frame reader and `Cp2110::open`'s 8N1 against Voltsoft's
  parity 2. Needs any capture. (#13)
- The function byte per mode, 0x00-0x12 ([§4.1](reverse-engineered-protocol.md#41-function-codes-byte-4----vendor))
  — decides `FUNCTION_TABLE`'s labels against the LCD. Needs every mode
  step. (#13)
- The range byte per function, 0x30 plus an index ([§4.2](reverse-engineered-protocol.md#42-range-tables-byte-5----vendor--known))
  — decides the range tables, and so which bytes read with no unit. Needs the
  mode steps' range sub-steps. (#13)
- The range byte in ACV low-pass, which no source gives and the vendor never
  reads (§4.2) — decides whether the voltage table labels it on a VC-880
  (`LOW_PASS`), and a VC650BT's one range. Needs `lpf_range`. (#13)
- Display 1's digits on capacitance 0x32, Rev 2.4's "4000 nF" (§4.2):
  `4000.0` would read 1000× high under the table's µF — decides that row's
  unit. Needs `cap` on a 1-4 µF capacitor, LCD noted. (#13)
- The main display against the LCD, and what an overload or a blank reading
  sends: `OL`, dashes, OL1 ([§4](reverse-engineered-protocol.md#4-live-data-payload-type-0x01-39-bytes----vendor))
  — decides `parse_value`'s OL and dashes arms. Needs `ohm` with the leads open. (#13)
- What the main display sends while Setup (status byte 6 bit 1, §4.3) is set
  — decides `parse_value`'s setup arm, which shows no reading. Needs the setup
  screen open, LCD noted. (#13)
- What a VC650BT sends while mF capacitance shows `dsc`, as its manual says it
  sometimes does — decides whether the word gets its own arm; until then it is
  reported and shows `?`. Needs a VC650BT and a mF capacitor. (#13)
- Displays 2 and 3 and the bar, Display 4 (§4): format and content, a guess
  in the [cross-reference](reverse-engineered-protocol.md#8-cross-reference-with-community-sources-community)
  — decides whether they become sub-values. Needs MAX/MIN, REL. (#13)
- Which display holds the held value in MAX, MIN, AVG and REL: Display 2 by
  Rev 2.4, the main display by the manual (§4.3) — decides whether Display 1
  is the reading there. Needs `set minmax max` and `set rel on`, LCD noted. (#13)

## Flags

- Every named bit of status bytes 30-36 ([§4.3](reverse-engineered-protocol.md#43-status-flag-bytes----vendor))
  — decides the flags reported. Needs HOLD, REL, MAX/MIN/AVG, manual range
  and low battery. (#13)
- Bytes 30-35's 0x30 prefix, which Rev 2.4 documents (§4.3), in real
  frames — decides `POSSIBLE_ASCII_PREFIX` and which bits report as
  unrecognised. Needs any capture's raw frames. (#13)
- Comp and MisplugWarn, byte 34 bits 2 and 3 (§4.3) — confirms the `comp` and
  `lead_error` flags. Needs `comp`, `misplug`. (#13)
- Sign1, byte 30 bit 2, against the display's `-` (§4.3) — decides where the
  sign comes from; a mismatch is reported. Needs `dcv_negative`. (#13)
- AVG, byte 31 bit 1, lit only on the AVG step (§4.3) — decides the AVG
  flag. Needs `set minmax avg`, which reads the bit back. (#13)

## Dial and modes

- Each position's functions ([§4.4](reverse-engineered-protocol.md#44-rotary-positions-and-shiftsetup-sub-functions----manual))
  — decides `DIAL` and `VC650BT_DIAL`. Needs `get mode` on every position (V~, Lo and
  capacitance print "no switchable modes"); report any mismatch. (#13)
- The order SHIFT/SETUP walks a position's functions (§4.4) — decides the
  table's order. Needs `set mode` under `RUST_LOG=dmm_lib=debug` (its
  `cycle: pressing` lines), or `command select` then `read --count 3`. (#13)
- What SHIFT/SETUP reaches on V⎓ (AC+DC by the figure, AC V by the §8b
  text) and whether it switches anything on V~ (§4.4) — decides those two
  positions in `DIAL`. Needs `get mode` on both. (#13)
- Whether V⎓ below 400 mV reports 0x02, DC mV, which no source says (§4.4)
  — decides the 0x02 overlap between two positions. Needs V⎓ with a small DC input and
  `read --count 1` or `debug`. (#13)
- The settle budget, untuned: `SHIFT did nothing in <mode>` while the
  display did change means it is too tight — decides `SETTLE`. Needs
  `set mode`; report the mode. (#13)

## Range

- Whether one RANGE press (0x46) steps one rung, 0x47 back to auto ([§5](reverse-engineered-protocol.md#5-commands-host--meter----vendor))
  — decides whether presses could be counted. Needs `set range` per rung
  under `RUST_LOG=dmm_lib=debug`, then `set range auto`. (#13)
- A rung the meter's own RANGE button reaches that `get range` leaves out,
  or a press that changes the function — decides the range tables. Needs
  `get range` and `set range` with a stable input. (#13)

## HOLD, REL and MAX/MIN/AVG

- The order 0x49 walks MAX, MIN and AVG, and 0x43 leaving them (§5) —
  decides `flag_states`' order. Needs `set minmax max`, `min`, `avg` and
  `off`, each with the LCD's badge. (#13)
- Which bits the first press sets (manuals: MINMAX over the live value, before
  MAX) — decides whether dmm-gui's MAX/MIN/AVG lights there and offers its ×.
  Needs `command minmax` from off, with the LCD noted. (#13)
- Whether every mode takes HOLD, and REL outside the five the manuals
  exclude (§4.4) — decides which modes offer them. Needs `set hold on`/`off` and `set rel
  on`/`off` on two or three positions, under `RUST_LOG=dmm_lib=debug`. (#13)
- Whether the capture's sweeps, which press REL in those five modes, spend
  their three-refusal budget there: `cont` and `diode` sweep before REL has
  worked once — decides whether those modes offer REL. Needs any capture;
  `drive: disabled` in its report means they did. (#13)
- Which buttons a held meter drops: a mode or range walk presses HOLD off
  and resends — decides that path. Needs `set hold on`, then `set mode` or
  `set range`. (#13)

## Commands

- When a command gets Result 1 (resend) or 2 (do nothing) ([§5](reverse-engineered-protocol.md#5-commands-host--meter----vendor))
  — decides resending on 1 and saying the meter refused on 2, both silent
  today. Needs a key it refuses, such as REL in Hz, under a trace. (#13)
- Whether `light` (0x4B) toggles the backlight (§5), on a VC650BT too, whose
  manual says the light stays on under mains power — decides the command.
  Needs `dmm-cli --device vc880 command light`. (#13)
- Whether `command range`, `auto`, `minmax` and `exit_minmax` (dmm-gui's RANGE,
  AUTO, MAX/MIN/AVG and ×) act as the meter's own keys do — decides those
  buttons and the CLI reference's `range` row. Needs the LCD noted. (#13)
- Whether a reading follows `command range` as promptly as `set range`: unlike
  a walk, a command neither drains the queue nor checks the Result frame —
  decides whether commands go through `write_button`. Needs both. (#13)
- What the AUTO flag says in a function with one range — decides which of RANGE
  and AUTO lights there. Needs that function and `read --count 1`. (#13)

## Detection and the capture list

- What detection's `0x5F` probe does to a VC-880, and the VC-880 detection
  row: [Device auto-detection](../../verification-backlog.md#device-auto-detection) and
  [What each family is probed with](../../detection-design.md#what-each-family-is-probed-with).
- The VC-880 capture list's gate steps, still split by other steps:
  [Capture tool](../../verification-backlog.md#capture-tool).
