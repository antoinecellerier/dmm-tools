# Adding Device Support: End-to-End Guide

This guide covers the complete lifecycle for adding a new multimeter, from initial discovery through verified support. It captures methodology and lessons learned from every family added so far, and applies to any DMM reached over USB or Bluetooth — including non-UNI-T devices.

## Phase 1: Discovery and Candidate Assessment

**Goal:** Determine if a device is a viable candidate for support.

**Minimum requirements:**
- USB or Bluetooth connectivity with a documented or discoverable transport (HID, CDC/ACM serial, vendor-specific, Bluetooth LE)
- Vendor software or SDK available (needed for protocol reverse engineering)
- User manual with measurement mode and range details

**Ideal candidates:**
- Uses a cable an existing transport already handles ([cable table](supported-devices.md#cables-and-adapters)); the CP2110 HID-to-UART bridge (VID `0x10C4`, PID `0xEA80`) is the best-tested
- Uses a protocol similar to an already-supported family — reduces implementation effort
- Community implementations exist for cross-referencing (sigrok, GitHub projects)

**Steps:**
1. Check `docs/supported-devices.md` and `docs/research/new-device-candidates.md` — the device may already be supported, researched as a candidate or ruled out
2. Identify the transport. For a USB cable, `lsusb` gives the VID:PID; then search for the chip datasheet. For a meter with Bluetooth built in, note the name it advertises (when `dmm-cli list` hears no device it knows, it lists the names it heard) and find the vendor's phone app: decompiling it gives the GATT services it uses (Phase 2)
3. Find the vendor software — manufacturer website, product CD, or community mirrors. Take phone apps from the vendor or Google Play, and a mirror only when neither has them.
   - **UNI-T:** start at the model's page on the Chinese sites, whose downloads carry protocol documents, per-model PC software and the phone app the global site lacks. `/search?keyword=<model>` on the handheld site and `/download?keyword=<model>` on the bench site give each file's link. Both match titles only, so also search the family prefix (`UT61`, not `UT61E+`) and 协议 (protocol); protocol documents come as .pptx, .xls or .doc as well as PDF. The sites' addresses and traps are in [new-device-candidates.md](research/new-device-candidates.md#uni-t-chinese-sites).
   - UNI-T's US site, uni-trendus.com, is fast for manuals and datasheets. The global uni-trend.com is slow, so note its links rather than download from it.
   - **Voltcraft:** Conrad's file server holds the protocol documents ([new-device-candidates.md](research/new-device-candidates.md#conrad-voltcraft)).
4. Download the user manual
5. Store all assets in `references/<device>/` (manual PDF, installer ZIP, extracted binaries), noting the page each file came from. Git ignores that folder: vendor software and manuals are never committed

**Quick triage from vendor software contents:**
- `SLABHIDtoUART.dll` or `CP2110.dll` → Silicon Labs CP2110 HID-to-UART bridge
- `uci.dll` → UNI-T UCI SDK (bench DMM protocol, e.g., UT8803). It whitelists the USB-to-serial bridges bench meters use (Owon/Hoitek, WCH CH341 and QinHeng HID among them), which helps identify the bridge a new bench DMM uses
- `CH9329DLL.dll` → WCH CH9329 HID bridge (different transport than CP2110)
- QinHeng HID (VID `0x1A86`, PID `0xE008`) → WCH CH9325/CH9102 bridge, used by UT632/UT803/UT804; different from both CP2110 and CH9329, handled by the `Ch9325` transport
- Only `hid.dll` imports and a fixed VID:PID, with requests carrying no baud or UART setup → a cable that speaks the meter's protocol itself, like Brymen's BU-86X (`0x0820:0x0001`, the `Bu86x` transport); it relays no UART bytes (`relays_uart: false`), so only meters that list it are opened on it
- Direct serial port usage (`Qt5SerialPort.dll`, COM port references) → CDC/ACM or RS-232 adapter
- If none of the above match, the vendor software itself becomes the primary source for understanding the transport. A bridge no existing transport handles means a new one (Phase 4)

## Phase 2: Clean-Room Reverse Engineering

**Goal:** Reconstruct the wire protocol using only official, publicly available sources.

**Principle:** Use official sources first (manuals, datasheets, vendor software). Only cross-reference community implementations *after* completing independent analysis. This ensures our understanding is independently derived, so discrepancies between our analysis and community work can be identified in either direction.

### Source hierarchy

| Priority | Source | What it provides |
|----------|--------|------------------|
| 1 | User manual | Application semantics: modes, ranges, features, display format |
| 2 | USB bridge datasheet (CP2110, CH9329, etc.) | Transport layer: HID reports, feature reports, UART/bridge config |
| 3 | Programming manual, SDK docs or vendor protocol document (if exists) | Wire protocol; rare but invaluable (the UT8803, UT61+ and UT804 have one) |
| 4 | Vendor software binaries | Protocol implementation: commands, framing, byte layouts |
| 5 | SDK examples/headers (if exists) | API definitions, struct layouts, flag constants |

### Binary analysis workflow

**Extraction:**
```sh
# NSIS installers (common for UNI-T and many Chinese manufacturers)
7z x Setup.exe -o./extracted

# InstallShield installers
# May require Wine: wine "Setup.exe" to extract, or use innoextract/unshield

# macOS .dmg or .pkg
# Mount and copy, or use pkgutil --expand
```

**String extraction** (quick triage — works on any binary):
```sh
strings -a app.exe | grep -i "baud\|uart\|9600\|115200\|COM\|HID\|frame\|checksum"
strings -el app.exe | grep -i "baud\|uart"  # wide (UTF-16LE) strings
```

**Ghidra decompilation** (for deep analysis of Windows/Linux/macOS binaries):
```sh
# Headless decompilation — produces C pseudocode for all functions
# GhidraDecompile.java script source is in
# docs/research/ut61eplus/reverse-engineering-approach.md
$GHIDRA/support/analyzeHeadless /tmp/ghidra_project project_name \
  -import app.exe \
  -postScript GhidraDecompile.java \
  -deleteProject \
  -scriptPath /tmp \
  > references/<device>/vendor-software/<name>_decompiled.txt 2>&1
```

**If analysis hangs** (100% CPU, never completes): the most likely cause
is a **symlink loop** under the `-scriptPath` directory. Ghidra's
`GhidraSourceBundle.findPackageDirs()` recursively walks the script path
without cycle detection. Wine prefixes under `/tmp` are a common culprit
(Wine creates `z: -> /` which makes `/tmp` contain a path back to itself).

Diagnosis: run `jstack <java-pid>` while Ghidra is stuck. If the thread
dump shows `findPackageDirs` in deep recursion, check for symlink loops:
```sh
find /tmp -maxdepth 3 -type l -exec test -d {} \; -print
```
Fix: remove the loop source, or use a dedicated script directory.

**What to look for in decompiled code:**
- Baud rate constants (`9600`, `115200`, `0x2580` = 9600 in big-endian)
- Frame header/magic bytes (e.g., `0xAB`, `0xCD`)
- Command byte tables or switch statements dispatching on command IDs
- Mode/range enum definitions
- Checksum calculation functions (sum, CRC, XOR)
- Struct definitions for measurement data (look for float/double fields, flag bitmasks)
- USB initialization sequences (VID/PID matching, interface claiming, endpoint selection)

**Binary comparison** (to identify shared protocols across device variants):
```sh
# Compare two extracted installers file-by-file
diff <(cd references/device-a/extracted && find . -type f | sort) \
     <(cd references/device-b/extracted && find . -type f | sort)

# Check if protocol-critical DLLs are identical
md5sum references/device-a/extracted/Lib/CustomDmm.dll \
       references/device-b/extracted/Lib/CustomDmm.dll
```

**Android apps:** `jadx -d <out> app.apk` decompiles to Java; an exit code of 3 only means some classes failed, and the tree is complete. `jadx` can mis-decompile, so check a decode that matters against the smali.

**Minified JavaScript** (uni-app or webpack bundles, often one line of several MB): beautify it first (`jsbeautifier`, `prettier`), prefixing each output line with its byte offset in the original so citations stay offsets into the file as shipped. Record the command in the approach doc.

If the protocol libraries are byte-identical across device variants, they share the same wire protocol and differ only in mode/range tables. This is how we confirmed UT61B+/D+/E+ and UT161B/D/E all use one protocol.

### Documentation deliverables

Create two files in `docs/research/<family>/`:

1. **`reverse-engineering-approach.md`** — Methodology: the sources used and the sources avoided, with the date a boundary was opened, so the clean-room line can be audited; analysis steps taken, specific commands run, what each source revealed. Tag findings with confidence levels:
   - `[KNOWN]` — directly stated in official documentation (or agreed by community implementations, under the Phase 3 exception)
   - `[VENDOR]` — derived from vendor software decompilation
   - `[INFERRED]` — logically deduced from other findings
   - `[UNVERIFIED]` — requires real device testing to confirm
   - `[HARDWARE]` — seen on a real meter; names the issue, the cable and the reporter
   - `[COMMUNITY]` — from a community source, only in the labelled cross-reference section (Phase 3)

   Older specs use synonyms, listed in each spec's own legend: `[MANUAL]` and `[VENDOR-DOC]` split `[KNOWN]` by document, `[DEDUCED]` means `[INFERRED]`, and the UT61 specs use `[VERIFIED]` for `[HARDWARE]`.

2. **`reverse-engineered-protocol.md`** — Protocol specification: frame format, byte layouts, mode tables, command encoding, flag bits, checksum algorithm. This becomes the authoritative reference for implementation.

## Phase 3: Cross-Reference

**Goal:** Validate independent findings against community implementations.

**Only after completing Phase 2.** Look for:
- [sigrok](https://sigrok.org/) drivers — broad device coverage, well-tested
- GitHub projects for the specific device (search by model number)
- Community projects already cited in the cross-reference sections of the family's research docs, or of a related family's
- Forum posts with protocol traces (EEVBlog, etc.)

Document discrepancies in the spec's cross-reference section, the only place community sources are cited. When our independent analysis disagrees with community work, list the check in the family's `verification.md`, linking that section, rather than assuming either is correct.

**Exception:** a family with no vendor software to analyse (the UT181A) may tag a fact `[KNOWN]` where several independent community implementations agree; the spec's header names them.

## Phase 4: Implementation

**Goal:** Working protocol support with tests.

The protocol code lives in `crates/dmm-lib/src/protocol/<family>/`. The CLI and GUI pick new devices up from the registry, so no app code changes are needed.

**A new UT61+ model** (the same protocol, its own dial and ranges):

1. Add `protocol/ut61eplus/tables/<model>.rs` with its `static` `ModelTable`: its model name, an `entry` function matching each mode to its range rows, and whatever it does differently from `BASE` (dial, Peak modes, commands). Declare it in `tables/mod.rs`.
2. In `ut61eplus/devices.rs`, add its `SelectableDevice` entry and a function that builds its protocol with `Ut61PlusProtocol::model`: the entry, its table, its `Stability`, its `SpecModel` (`SpecModel::Untranscribed` until its spec tables exist) and its verification issue. The entry's `new_protocol` calls that function. List the entry in `DEVICES` (`registry.rs`) and in `MODELS`, in the same order, and add its issue at the same place in the test in `ut61eplus/mod.rs` that lists each model's issue.

`ModelTable` and `SpecModel` belong to the UT61+ family alone. Other families lay out their models their own way, such as `Vc8x0Model` in `vc8x0/` or the per-model parsers in `ut80x/`; a new model there follows its family's `mod.rs`.

**A new family** gets its own module, `protocol/<family>/`:

1. Implement the `Protocol` trait in its `mod.rs`. The trait, in `crates/dmm-lib/src/protocol/mod.rs`, says which methods are required and which have a default.
2. In `protocol/mod.rs`, declare the module and add a `DeviceFamily` variant, one per fingerprint, with its `name` arm.
3. Add its `SelectableDevice` entries in `protocol/<family>/devices.rs` and list them in `DEVICES`. Their `links` name the links the family is seen on: its USB cables by their transport's `NAME` (the transports themselves are in `KNOWN_TRANSPORTS`), and `BLUETOOTH` if a UT-D07B carries it. A meter with the radio built in and no cable sets the `bluetooth_names` it advertises and `BLUETOOTH` alone. `detection_verified` stays empty until a report's detection check finds the meter after a restart (Phase 6 sign-off).
4. Add the family to the families the `detect.rs` and `lib.rs` tests expect on each link it is on, and any probe it sends to the probe lists in the `detect.rs` tests. A meter with the radio built in that advertises a name no entry has yet adds it to the peers test in `transport/open.rs`.
5. Keep its research docs in `docs/research/<family>/` (Phase 2).

**A new transport**, only when no existing link carries the meter: the [cable table](supported-devices.md#cables-and-adapters) lists the cables and adapters handled today. The protocol layer above is transport-agnostic.

- A USB-HID bridge or cable implements the `Transport` trait in `crates/dmm-lib/src/transport/`, taking `Cp2110`, `Ch9329`, `Ch9325`, `Bu86x` and `MockTransport` as models. It takes an entry in `KNOWN_TRANSPORTS` (`transport/open.rs`) and a line in `udev/70-dmm-tools.rules`; a test in `transport/open.rs` checks that the two list the same VID:PIDs.
- `transport/ble/` is not HID: it owns its async runtime and hands the layer above the same byte stream, for the UT-D07B and for meters with the radio built in. A Bluetooth meter on a GATT layout no profile covers takes a `GattProfile` in a file of its own under `transport/ble/`, listed in `PROFILES` (`profile.rs`).
- A meter that is a USB device of its own speaking USBTMC uses `transport/usbtmc.rs` (`nusb`, the USBTMC interface matched by class); its entry names the link in `links`, its USB identity is listed in `USBTMC_IDS` in `protocol/registry.rs`, and a `SUBSYSTEM=="usb"` rule in `udev/70-dmm-tools.rules` grants access.
- A meter that also speaks SCPI over classic Bluetooth SPP uses `transport/spp/` (`linux.rs` with BlueZ on Linux, `windows.rs` with WinRT on Windows, `android.rs` with the application's Java SPP bridge on Android, RFCOMM channel 1; macOS has no backend yet, [planned](future-improvements.md#classic-bluetooth-spp-on-macos)): its entry names the link in `links` and the meter's classic name in `bluetooth_names`.

**Key rules:**
- Set `Stability::Experimental` in `DeviceProfile` until verified against real hardware. The CLI prints a warning for every model short of `Stability::Verified`
- Set `id` in `DeviceProfile` to the entry's registry id: the binaries name the meter from the registry by it, so the profile carries no name of its own
- Set `max_aux_values` in `DeviceProfile` to the most sub-values one frame can carry (0 for single-display meters) — the CLI and GUI size their fixed sub-value columns from it
- In `DeviceProfile.supported_commands`, a button the GUI's remote row draws takes its name from `protocol::command`: the row finds them by name, so a spelling of the family's own gets no button. Where the generic word or tooltip would mislead, `MeterKeys::button_labels` says what the key does on that model, in the manual's words. A meter that prints or steps MIN first names its own, as the generic word is MAX/MIN
- `DEVICES` in `protocol/registry.rs` sets the detection order, and each brand's order in the device lists
- An entry's `brand` is the name on the meter's case, not its protocol family (a new one takes a `Brand` variant in its alphabetical place); its `model` leaves the brand out; its `manual_url` points at a manufacturer-owned page, not a file-sharing mirror
- A rebrand that sends the same packets and takes the same steps is a `SoldAs` on the maker's entry; one the meter tells apart on the wire, or with its own manual and steps, is its own entry. A distributor's house brand (Tenma, Multicomp Pro, Elma) found only by research stays an "also sold as" note in [supported-devices.md](supported-devices.md) and the verification issue until someone reports owning one ([rebrands](research/new-device-candidates.md#rebrands-of-supported-meters))
- Set `DeviceProfile.verification_issue` to the model's verification issue (see Phase 7). The issue is posted once the code has been reviewed, so until then leave the field `None` and have `only_hardware_backed_models_are_verified` in `protocol/registry.rs` skip the new ids through an `ISSUE_TO_OPEN` list; the commit that links the issue deletes the list. Never put in a number that isn't a real issue
- Export a `Fingerprint` from the family module and point every one of the family's registry entries at it; its doc comment says what it holds. Test its rule beside it over the bytes it accepts: real ones where hardware exists, the vendor trace otherwise. `detect.rs` needs no change; [detection-design.md](detection-design.md) has the evidence ranking the rule has to hold its own in
- Implement `Protocol::capture_steps()`, the device's guided verification workflow: a `CaptureStep` per mode, flag state and remote command the device supports ([Writing capture steps](#writing-capture-steps)). Someone without the device can then define exactly what needs verifying, and someone with it can run `capture` without understanding the protocol
- Where the parser meets data its spec doesn't cover — display text, a mode or range code, an undefined bit, a frame type — call `protocol::unrecognised::report_unknown` with the registry id of the entry being read; each app asks the user to report the first one of a run. Documented values, benign or not, stay silent, or every owner of that meter would see the warning each session. Where such a code decides the reading's scale, as a range or a metric prefix can, go through `protocol::unknown_scale` instead, which reports it and gives the reading no unit: the base unit would pass for a reading off by powers of a thousand
- Write unit tests using `MockTransport` with byte sequences from the RE phase, with the helpers in `protocol::test_support`: test each status bit alone against the whole flag set, so a bit wired to the wrong flag, or to a second one, fails; run the read path through a pause with `assert_driver_contract`, which also checks that a replay reads each payload as the stream did; and feed the frame extractor arbitrary bytes with `assert_extractor_survives`. Golden files wait for a hardware capture ([Golden file tests](development.md#golden-file-tests))
- List every label the parser can build in the family's `all_labels`, a word it puts around other modes as one qualifier pattern (`crates/dmm-lib/src/text.rs` says what goes there), then regenerate `i18n/en-US/lib.ftl` with `UPDATE_L10N=1 cargo test -p dmm-shared lib_ftl` and commit it ([Translations](development.md#translations))
- List every unit the parser can emit in the family's `all_units`. A prefixed unit's base goes in `BASE_UNITS` (`crates/dmm-lib/src/transform.rs`), so a range step stays one quantity; a unit that takes no prefix goes on `NO_PREFIX` beside it, and a test holds both lists to the parsers

### Specification data

Add spec tables once a first hardware capture has confirmed the model; until then the Specifications panel shows the manual link, and the family's `verification.md` carries the task. If the device manual includes accuracy/resolution tables per mode and range:
1. Add the spec tables in the family module, following `ut61eplus/specs/`, `ut80x/specs_ut804.rs` or `ut181a/specs.rs`. How a manual table maps onto rows is in `crates/dmm-lib/src/specs.rs` and those files' module docs; a meter whose frames carry no range byte keys its rows on what its display shows (`zotek/specs.rs`).
2. **Never fabricate values.** If a cell in the manual is ambiguous or you can't read it, give the row an empty accuracy list or omit the entry. Wrong specs are worse than missing specs.
3. Watch for common manual pitfalls:
   - **Merged cells** — one accuracy value spanning multiple ranges
   - **Frequency-dependent bands** — AC modes often have different accuracy for different frequency ranges (e.g., 40Hz-1kHz vs 1kHz-10kHz)
   - **LPF modes** — separate accuracy specs when Low Pass Filter is enabled
   - **Footnotes** — temperature coefficients, overrange conditions
   - **Model variants** — same manual covering multiple models with small spec differences (e.g., AC current frequency response differs between UT61B+ and UT61D+)
4. Transcribe from the rendered pages (`pdftoppm`), never extracted text, which loses merged cells, band sub-rows and footnotes. Make two blind transcriptions, settle each disagreement against the zoomed page, diff `dump_specs --format json` against the result, and read the `--format html` review sheet beside the manual. [development.md](development.md#verifying-specification-data) has the `dump_specs` recipe, and the header of `crates/dmm-lib/examples/dump_specs.rs` its options
5. Regenerate `i18n/en-US/lib-specs.ftl` for the new tables' bands, inputs and notes ([Translations](development.md#translations))
6. Test that every reading the parser accepts resolves a spec or sits on an explicit list, with its reason, of readings that take only their table's mode data or have no spec at all, and that every table row is reached. The UT804's coverage test in `ut80x/mod.rs` is the model

## Phase 5: Testing Without Hardware

**Goal:** Verify correctness to the extent possible without a physical device.

1. **Unit tests** — parse known byte sequences from vendor software analysis
2. **Simulated meter** — only when the generic `mock` can't show what the meter adds (its own remote keys, a layout's display words): a `mock-<model>` entry like `protocol/zotek/sim.rs`, an arm in `mock::open_simulated`, and the mock list in the registry's tests. It offers only the keys the meter has, so a key that does nothing on the mock is a key the meter lacks
3. **Smoke test the CLI/GUI** — build and launch to confirm the new device appears in the device selector and the app doesn't crash.
4. **`cargo clippy --workspace --all-targets -- -D warnings`** and **`cargo test --workspace`** must pass

## Phase 6: Real Device Verification

**Goal:** Confirm the implementation against actual hardware. This is mandatory for removing the `Experimental` flag.

### Preparation
- List what to verify for this device in `docs/research/<family>/verification.md`
- Ensure `RUST_LOG=dmm_lib=trace` logging captures raw bytes

### Testing protocol (needs someone with the meter)
1. **Start with basic connectivity:** `cargo run --bin dmm-cli -- --device <id> debug` to confirm frames are received and parseable
2. **Use the guided capture tool:** `cargo run --bin dmm-cli -- --device <id> capture` walks the user through each step and writes a YAML report of the raw bytes and parsed results, which can be shared in bug reports. It is the primary verification workflow; its design is [capture-design.md](capture-design.md). After the device's own steps ([Writing capture steps](#writing-capture-steps)), a freeform pass runs for every device and needs no declaration.
3. **Test remote commands** (if supported): the capture tool covers these, but ad-hoc testing via `cargo run --bin dmm-cli -- --device <id> command <cmd>` is useful for debugging

### Writing capture steps
The steps are whatever the device's `Protocol::capture_steps()` returns; there is no separate table in the CLI. Take the gate steps from `protocol::steps::gate_steps` and add the family's own:

- **Cover every mode the dial or buttons reach, including AUTO** where the meter selects the function itself, plus every flag and remote command. A step waits for a reading whose mode equals its `Expect::mode` exactly, so name the label as the parser builds it. Registry tests in `protocol/mod.rs` hold the steps to the labels the family's `all_labels` lists for the device both ways: each mode a step waits for is one the parser builds, and each mode the parser builds has a step or a reasoned entry in `modes_without_a_step`.
- **Word each instruction from this model's manual** — its dial labels, button names and symbols (⎓ for DC). A step copied from a sibling carries the sibling's wording and its `.verified()`; reset both. Say "if the meter has it" for a feature only some models of the entry have, and never guess a threshold the manual doesn't give.
- **Never direct anyone to touch mains** with the leads or probe an outlet. NCV held near a live wire is fine.
- **Never have a key held that turns the meter's Bluetooth off** — the run would lose the meter. Say "briefly" beside each mention of it, and run the steps through `protocol::test_support::assert_pressed_briefly` in the family's tests.
- **Range button:** declare a step for it plus one that restores auto-ranging. Declare a *sweep* of successive presses only once you know what the range command does on that meter: a sweep that doesn't sweep files data that reads as authoritative range coverage but isn't. The UT61E+ shows why: its first press only goes manual on the rung showing, and the frame after a press can still show the old rung ([ut61-family spec](research/ut61-family/reverse-engineered-protocol.md) §6.1).
- **Declare only what the user must do by hand.** Once the gate passes, capture walks the ranges and flags `select()` reaches, and switches to a mode a button reaches from the current dial position ([capture-design.md](capture-design.md#autonomous-sub-steps-through-select)). Word such an instruction for a family without `choices`, where the operator still presses the button.
- **Remote keys:** a key step whose instruction sets the meter up declares that state with `.starts_from(…)`, its flags the opposite of what the key sets ([capture-design.md](capture-design.md#command-steps)). A step whose state a key press would end, such as a recording, is marked `.unswept()`.
- **Tag equipment** with `.needs(&[Need::…])` when an instruction asks for something beyond the meter and its leads — shorted probes, a DC source, a thermocouple — so the run can list it up front ([capture-design.md](capture-design.md#preparation-up-front)). The `Need`'s label has to fit the step. A registry test in `protocol/mod.rs` holds tags and wording to each other both ways: a tagged step names its equipment, and a step that names equipment tags it.
- **Order:** the gate steps come first, as one block, and every list declares one: capture sweeps nothing until the last gate step has reported. A mode the gate sits on gets a plain step after the block for its ranges to be walked. [capture-design.md](capture-design.md#trust-tiers) says why, and a test in `crates/dmm-cli/src/capture/step.rs` enforces both rules. After the gate, the dial turns one way through the run and lead changes are grouped.

`--list-steps --format md` prints the checklist the device's verification issue carries; regenerate it, don't hand-edit it, whenever the steps change.

### Common issues found during hardware verification
These are real bugs we discovered only through device testing — expect similar issues with any new device:
- **Frame length off-by-one** — length byte may count payload+checksum, not just payload
- **Mode byte encoding** — may be raw or have a prefix byte (e.g., 0x30) depending on the device
- **Flag bit positions** — bit assignments in vendor software may not match community documentation
- **Inverted flag logic** — some flags use inverted logic (bit clear = feature ON)
- **Bridge byte-at-a-time delivery** — USB HID bridges like CP2110 may deliver UART data one byte per interrupt report; frame assembly must keep reading until the frame completes (`protocol/framing.rs`)
- **Command ACK frames** — device may send short ACK responses that must be drained before the next measurement read
- **Display string encoding** — internal spaces for alignment (e.g., `"- 55.79"` for -55.79), trailing spaces, or device-specific overload strings

### Verification sign-off
Once verified:
1. Change `Stability::Experimental` to `Stability::Verified` in the device profile, and add the id to the `VERIFIED` list of `only_hardware_backed_models_are_verified` (`protocol/registry.rs`), once a real meter has run the entry's main use — every mode family with its flags, and its commands — and detection has found it after a restart. `Stability::PartlyVerified`, on that test's `PARTLY_VERIFIED` list, is for connection and the main modes confirmed with a whole mode family, command set or format still unrun; it behaves as Experimental and only changes the label
   - Verified may leave localized gaps open, each one function, range, flag or command and each listed in the family's `verification.md`: typically something that takes mains, high current or equipment an owner rarely has (an AC current load, a signal generator), a state a meter rarely enters (low battery), or a function the reporter's bench did not cover
   - A rebrand on the entry shares its status when a capture — a reporter's, or a community one the spec cites — shows it sending the same packets
2. Delete each confirmed item from the family's `verification.md` and record its result: a spec fact tagged `[HARDWARE]` (`[VERIFIED]` in the UT61 specs) with the issue, the cable and the reporter, or a code comment for what the driver does. In the same commit mark the capture steps they cover `.verified()`, and a detection check that found the meter after a restart in the entry's `detection_verified` for its link, so `--unverified` stops asking for them
3. Add golden files from the capture report ([Golden file tests](development.md#golden-file-tests))
4. Update `docs/supported-devices.md` with verification status

## Phase 7: Documentation

Update these in the same commit as the code:

- The verification issue — the exception to "same commit": it is posted after the code and linked in a commit of its own (Phase 4). Its checklist is the `--list-steps --format md` output; `DeviceProfile.verification_issue`, the README row and the catalog's Status link it
- One issue per meter: models that share a name prefix share one (UT71A–E); a rebrand that is the same device joins the maker's issue, which names it in its title; a meter that reports only its packet layout gets one per layout entry, shared by the brands that send it
- `README.md` — hand-edit the supported-devices table: a row per verified model, close siblings not yet verified sharing one with abbreviated model runs, a USB and a Bluetooth status. What its test checks is in [Generated doc tables](development.md#generated-doc-tables). The translated `README.<lang>.md` copies take the row by the release step ([User documentation](localization-design.md#user-documentation))
- `docs/cli-reference.md` — regenerate the `--device` table ([Generated doc tables](development.md#generated-doc-tables)), and hand-edit the surrounding prose and anything the device adds to the CLI
- `docs/supported-devices.md` — add or update the device entry. Counts, form factor, cable and VID:PID live here; the generated `--device` table links here rather than repeating them
- `docs/protocol.md` — index entry pointing at the new family's spec
- `docs/detection-design.md` — a row in the cascade table for the probe the family answers to, or in its unprompted line if the meter streams by itself; its rows in [What each family is probed with](detection-design.md#what-each-family-is-probed-with), for what detection sends it, what its rule expects back and whether hardware has confirmed it; and a line in the overlaps under "Evidence strength" when its rule can claim bytes another family sends
- `docs/research/<family>/verification.md` — the open checks, one bullet of up to three lines each: what to check, the code or spec it would change, what running it takes (meter, cable, mode or capture step id) and its issue; a first line linking the family's issues; and a row in `docs/verification-backlog.md`'s family index
- `docs/gui-reference.md` — if the device adds new GUI behavior
- `docs/architecture.md` — for a new transport or GATT profile (its module map), or a new concept
- `docs/setup.md` — if the meter needs a new link or activation step (a Bluetooth adapter, a pairing quirk)
- `docs/research/new-device-candidates.md` — remove the model's entries, after moving anything the family docs lack
- `CHANGELOG.md` — one `## Unreleased` entry, in user-visible phrasing

## Quick Reference: File Locations

| What | Where |
|------|-------|
| Reference materials (manuals, binaries) | `references/<device>/` |
| RE methodology and findings | `docs/research/<family>/` |
| Protocol implementation | `crates/dmm-lib/src/protocol/<family>/` |
| Device tables (mode/range) | the family module; UT61+ models in `crates/dmm-lib/src/protocol/ut61eplus/tables/` |
| Spec data (accuracy/resolution) | `crates/dmm-lib/src/protocol/<family>/`: `specs/`, `specs_<model>.rs` or `specs.rs` |
| Device registry entry | `crates/dmm-lib/src/protocol/<family>/devices.rs`, ordered in `protocol/registry.rs` |
| Detection fingerprint | the family module, referenced from its registry entry |
| Golden test files | `crates/dmm-lib/tests/golden/<device id>/` |
| Open checks | `docs/research/<family>/verification.md`; cross-family ones in `docs/verification-backlog.md` |
| Device catalog | `docs/supported-devices.md` |
