# Capture Design

`dmm-cli capture` is the verification path for every model short of `Stability::Verified`: a
guided run that walks the meter through its family's steps and writes one YAML report with the
raw bytes. It rests on three properties. A step advances on what the meter shows rather than on
a keypress. Every byte on the wire reaches the report, even when the parser rejects it. And the
tool's autonomy scales with how much of the family's protocol is already trusted.

The code is in `crates/dmm-cli/src/capture/`, and each section names the file to open. The step
definitions, `CaptureStep` and `Expect`, are in `dmm-lib`'s `protocol` module, because each
family declares its own.

## Auto-advance on observed state

Capture watches the meter instead of asking. After printing an instruction it polls
continuously and captures on its own once the meter reaches a new, stable state. Keys stay
as overrides: Enter captures now, `s` skips, `q` finishes the run. A dial-only step needs no
keypress at all: read the instruction, turn the dial, and the samples appear.

The watcher is `StateWatcher` in `watch.rs`, pure decision logic over readings. A step the
operator sets up gets one of two detectors, by whether it carries an `expect`; a command step
has a third, under [Command steps](#command-steps):

- **Semantic** (step has `expect`): advance when a few consecutive frames satisfy the
  predicate — mode, flags, range auto/manual, value class. A stable state that does not
  match is reported once, and the tool keeps waiting rather than filing the wrong mode.
- **Raw-diff** (no `expect`): advance when the payload bytes the previous step's samples held
  constant change, and then hold. This works even when the parser is wrong about everything.
  The first step of a run has no baseline, so only Enter ends its wait, and is offered at once.

Stability is the state holding still, not the value: the signature leaves the digits out, so a
reading still on its way satisfies it. After a while with nothing new, the step offers Enter
and keeps watching, so an operator fetching a thermocouple is never stranded.

**Enter-only and gated steps.** Some changes cannot be seen arriving. At the dial position the
previous reading was already in, only the leads move, and open probes wander enough to satisfy
an expectation on their own, so the step waits for Enter. A step with `needs` is usually
reached dial first, and open leads pass "DC V, finite" before the battery is on, so it captures
on its own only after a reading in its mode has failed first. Both still report a wrong mode,
and say when the meter has left it, since no capture follows to show it (issue #7).
The exceptions, and a meter that alternates two states by design, are in `watch.rs`.

### Command steps

Command steps (`hold`, `minmax`, …) run the same watcher once the command has gone out, against
the frames read just before it, and expect the flag to flip within a short timeout. If it does
not, the step files the error and no samples: pre-command frames filed as the result are what
made a dead command look like a captured state. A command whose flag flipped proves that setting
for the sweeps ([Autonomous sub-steps](#autonomous-sub-steps-through-select)). A command step
with no `expect`, or with one the frames before already met, waits instead for a state none of
those frames showed, digits aside (with no frames before, as under `--sniff`, for any change),
so a flicker cannot pass for the key's effect (issue #31). A command whose only effect is the
number, such as ZERO, therefore says so in its `expect`. The cases are
`StateWatcher::for_command`.

A command step whose instruction asks the operator to set the meter up, or to undo the step
before, declares `starts_from`: the command goes out once the meter shows that state, with no
keypress, so a healthy run loses only the frames that show it. A passing step cannot stand in
for this: it says the last key worked, not that the meter is ready for the next one (#45).
Enter sends anyway, since our reading of the state may be what is wrong. The state's flags are
the opposite of those the key sets, so neither the state before nor a cleanup still under way
passes for the key's effect. Which state each kind of key declares is on
`CaptureStep::starts_from`; the wait is `wait_for_start` in `step.rs`.

### What a step samples

`--settle MS` waits before every sample, for readings that take seconds to come down after a
change, such as a UT61E+'s top two Ω rungs after a RANGE press. It is off by default. Waiting
for the digits themselves to hold still would never finish on leads with nothing stable across
them, and `r` at the confirmation prompt is the operator's guard when nobody asked for a delay.

A display with no reading is not a state worth sampling either. After a step's wait, and after
every switch the tool makes, `read_past_blank` in `step.rs` reads past a no-reading frame for a
bounded number of readings. A UT181A sends no value for a while after any change, and every
range sub-step of one run held only that frame (issue #5).

A step whose samples start in its expected mode and then leave it is retaken, with a line
saying so: the operator moved on before sampling was done, and a UT804 run filed Diode and Ω
samples under `cont` that way (issue #16). Only the mode is compared, so a wandering value never
retakes (`left_mode` in `step.rs`).

## Full wire trace and parse diagnostics

`RecordingTransport` in `recording.rs` wraps the transport and logs every read and write with a
timestamp and the active step id. `open_recording_with_help` in `crates/dmm-cli/src/open.rs`
wraps it before detection and before the `Dmm` is built, so the detection probe and the init
handshake are in the trace too. The wrapper lives in the CLI: `Transport` is a public trait, so
it needs no library support.

Per step the report carries a bounded `frames` list beside `samples`. Received bytes that arrive
close together are one event, because the CP2110 hands up one byte per HID report. The per-step
cap keeps the newest events and counts the rest in `frames_dropped`. That count does not flag
the step: a step that waits on the operator passes the cap as a matter of course.

Sampling records parse rejections into the step's `diagnostics` and keeps going instead of
breaking out: on an unproven protocol those are the most interesting frames. A step with an
unknown mode, a rejection or too few samples is flagged `needs_attention`, so whoever
scans the YAML finds it without grepping.

A lost link — a pulled cable, a dropped Bluetooth connection — is no rejection: every later read
fails at once, so polling on would spin in a step's wait and file empty steps. The run ends on it
instead, saving the steps it finished and saying how to resume.

A meter that never answers the check before the first step, or answers what the parser refuses,
still leaves a report, the case bring-up hits most: `no_response: true` with the error it ended
on, no steps, and the bytes received in `init_frames` (`write_no_response_report` in `mod.rs`).
It goes to a file of its own beside the report, so it never replaces a report in progress or an
earlier failure. A link that fails, or a setting to change, leaves no report: the wire holds
nothing about the meter.

A run without a terminal still leaves a report, whose frames stay useful, but nobody was there to
confirm its readings or restart the meter (#7, #35, #36). It warns at both ends and sets
`no_terminal: true`, which `triage` flags.

One file to attach stays the rule: no sidecar trace.

### The auto-detection check

Reporters name their meter with `--device`, which skips detection, so without a check of their
own the meters we don't own would never go through it. `detection.rs` runs one at the end of the
run and files it in the report's `detection` section; `--steps` selects it as `detect`, the way
`extra` selects the freeform pass, and a plan run leaves it out.

- **Last.** Protocol data comes first: a probe from another family that upsets the meter can no
  longer cost any.
- **On a restarted meter.** A meter the capture left mid-stream answers differently from one just
  switched on (a streaming UT181A is taken for a UT171), and a USB bridge can keep the capture's
  frames across an open, so a cable is unplugged too.
- **On the capture's own bridge.** `auto` alone could open another cable, or USB before a meter's
  radio, and a miss would be about the link rather than the meter.
- **A Bluetooth link gets several tries.** A search can miss a meter that is on, and one just
  switched on can refuse its first connect, which would cost the reporter another restart (#45).
  No try turns to the address the capture ran on: an open by address may bring no name, which
  detection picks its probes by. The report keeps why each try failed.
- **Read back through the pick.** The meter is opened as an `auto` session opens it and read at the
  family's Ω gate step, away from the DC V it was detected at: a reading that follows the dial is
  live, and a probe that switched the function or stopped the stream shows. Beeps go unseen.
- **Never fails the run.** What went wrong is the finding.

## Trust tiers

| Tier | When | Detector | Confirmation | Remote driving |
|---|---|---|---|---|
| 0 Sniff | `--sniff` | raw-diff | every step, inline | none |
| 1 Gate | short of `Stability::Verified` | semantic where the step declares an expectation | every step, inline | after the gate passes |
| 2 Trusted | `Stability::Verified`, or gate passed | semantic where the step declares an expectation | gate steps inline; deferred batch review for the rest | yes |

The **gate** is the block of steps `gate_steps` in `dmm-lib`'s `protocol/steps.rs` builds: DC V
open, shorted and reversed on a DC source, then Ω open (OL), across the operator's body and
shorted. A family whose meter lacks one of them, or needs another, changes the block in its own
step list. Together they establish mode byte, digits, decimal point, OL and sign. Open and
shorted leads repeat one digit value, which hides a digit-order bug, so the body reading is
there to spread the digits out. Gate steps are tagged `(gate)` as they run and confirm inline.
The question is yes-or-no everywhere, and the meter's text is asked for only after a no, so
nothing compares typed digits and a word typed at the prompt is never filed as the screen. A
mismatch on a gate step is a failure whether or not the operator said what the screen held.

`r` at the inline prompt retakes the step, so one captured before the leads were in place is
redone rather than corrected. It waits for Enter, as the meter is already in the step's mode and
would be read before they are. The attempt it drops is filed as `<step>~take1`, as the
end-of-run review's retakes are. That review
([Lower-friction confirmation](#lower-friction-confirmation)) retakes by number instead, because
by then the dial has moved on. A trusted run asks inline too when a step's later samples stop
showing the kind of value it expects (`strayed_value` in `step.rs`, issue #7): the leads are
still at hand there.

Once every gate step has a result, `Trust::update` in `report/trust.rs` rules on it once and says
so. All confirmed: the report records `core_semantics: confirmed` and the run moves to tier 2.
Anything else: `core_semantics: failed`, the step ids under `gate_failures`, and the run stays
at tier 1.

Remote driving ([Autonomous sub-steps](#autonomous-sub-steps-through-select)) runs only at tier
2, which the run reaches only when the *last* gate step reports, and a gate step is never swept
itself. Where a family puts its gate steps is therefore load-bearing (issue #19); the ordering
rules are in [adding-devices.md](adding-devices.md#writing-capture-steps), and a test in
`crates/dmm-cli/src/capture/step.rs` holds every family to them.

`--sniff` is the tier for a parser nobody trusts yet: `expect` is ignored, so every step
advances on the payload bytes changing, and a passed gate does not promote the run.

## Autonomous sub-steps through `select`

For families implementing `choices`/`select`, the mock included, each mode step is followed,
without a prompt, by a walk of the Range ladder and every Hold, Rel, MinMax and Peak choice the
family offers (`sweep_step` in `drive.rs`). Each sub-step captures the step's own sample count
and checks that the meter reports the target. Sub-steps are filed as `<mode>/hold:on`,
`<mode>/range:60V` and so on, which turns "one range per mode" into "every range per mode" at no
coordination cost. Mode is never swept: the dial is the operator's. Sub-steps are protocol
evidence, not screen checks, so they are neither confirmed inline nor listed in the end-of-run
review, and they do not count toward coverage.

Driving relies on reading mode, range and flags back correctly, so:

- It runs only at tier 2, and only after a non-gate step the operator set by hand. A step whose
  state a key press would end, such as a recording, is marked `unswept`.
- It is fail-soft. A refusal is filed as the sub-step's error and never retried. A setting that
  already worked this run is refused because the mode lacks it (MIN/MAX in continuity), so that
  refusal is neither counted nor flagged. A few counted failures disable the sweeps for the rest
  of the run, and a cap bounds the sub-steps of one mode step.
- Each swept setting goes back to the baseline (auto range, flags off) with a read-back before
  the next one, even once the budget is spent: a meter left latched in HOLD is worse than one more
  command. A range with no auto — a UT181A's in Peak — goes back to the rung the sweep started on.
  The restore is a sub-step of its own, `<step>/<setting>~restore`, flagged when the meter would
  not go back, so a HOLD left latched explains the steps after it (issue #20).
- Range sweeps go through `choices(Range)` only, which cycles to target with read-back and stops
  when the read-back stops moving. No blind repeated presses.

A step whose `expect.mode` a button reaches from the current dial position — duty from Hz,
continuity from Ω — is switched to by the tool before the step is watched (`switch_mode` in
`drive.rs`), so the operator turns the dial and nothing else. The switch is filed as its own
sub-step, `<step>/mode:<label>`, so its frames survive the step's wait for a hand switch, which
would trim them off the step's cap (issue #20, a UT61B+ timing out partway through a two-press
walk). A plan naming several modes on one dial position reproduces such a bug without the GUI:
each switch starts from the mode the previous step left, which a one-off `dmm-cli set` does not.

`--no-drive` opts out, for a cable that carries no commands or a cautious reporter. The report's
`drive` says whether the sweeps ran, so a report with no sub-steps says why.

## Per-step verification status

Each `CaptureStep` says whether hardware has confirmed it (`verified`), beside `gate`, `expect`,
`needs`, `wait_for_enter`, `starts_from` and `unswept`. Around that flag:

- `dmm-cli capture --unverified` runs only unverified steps, the freeform pass and the detection
  check, which it leaves out once the entry's `detection_verified` lists the run's link. This is
  the one-line ask in every device verification issue. With `--steps` the two intersect.
- `--list-steps` marks each verified step (`listing.rs`), so the reporter and the issue show the
  same list, and `--list-steps --format md` emits the checklist the issues use, so the issue and
  the code cannot drift.
- The epilogue prints how many unverified steps the report covers, and the issue to attach it
  to, from `DeviceProfile::feedback_url()`.
- Tests keep the flags honest: a family short of Verified declares at least one unverified step,
  and every gate step has an `expect`.

The family's `docs/research/<family>/verification.md` lists what a step would settle; what a
settling report changes is in [adding-devices.md](adding-devices.md#verification-sign-off).
Unknowns that are not modes (the VC-890's battery nibble) get a step of their own, answered at
its confirmation: a "no", then what the meter showed. The step stays the unit of verification.

## Lower-friction confirmation

After the protocol steps and before the freeform pass, every reading captured without a
confirmation is printed as a numbered table (`batch_review` in `session.rs`), and the user gives
the indices that were wrong; LCD text is typed only for those. The inline prompt
([Trust tiers](#trust-tiers)) and the freeform pass ask the same way, a closed question first
and the text after it, so no answer to one is a valid answer to the other. A run with nobody
to ask — stderr is not a terminal — skips the review and leaves those steps unconfirmed rather
than recording agreement nobody gave.

A second question takes the indices of the steps to run again, mismatched or not, for a
reading taken before the meter was set up (issue #7). Each runs as a step of its own
(`retake_step` in `step.rs`) and, once it has captured, is filed after the rest with its
sweep run again. The earlier take and its sweep stay in the report as `<step>~take1`, since
what the operator saw fit to redo may be the meter's doing; triage names them and holds
only the retake to the step's expectation. A step that sends a key is refused: a second press
would undo the first.

The answers are structured fields on `StepResult` in `report/mod.rs`.

## Preparation up front

Before the first step, capture lists what the run needs, from the `needs` tag on steps (`Need`
in `dmm-lib`'s `protocol/capture_step.rs`), each line naming the steps waiting on it. The user
gives the numbers of anything they haven't got, and those steps are marked `skipped` before the
run starts, so the bench is set up once instead of a thermocouple turning up mid-run. A later run
asks again. The checklist covers only the steps the run selected, and a run with nobody to ask
prints the list and attempts everything (`ask_missing_needs` in `session.rs`).

The step-order rules are in
[adding-devices.md](adding-devices.md#writing-capture-steps).

## Plans written for one issue

`--plan file.yaml` runs a list of steps pasted into an issue, so a nitpicky
sequence that does not belong in the family's shipped list is captured without waiting for a
release. A plan step sets the `CaptureStep` fields a plan may set. The keys and the errors are
in [the CLI reference](cli-reference.md#capture-plan-files), and the parser is `plan.rs`.

The plan replaces the device's list for that run and everything else stays: watcher, tiers,
needs checklist, sweeps and the freeform pass. Plan steps are never `gate`, so a Verified
family starts Trusted and reviews them in one pass while an Experimental one stays at Gate
and confirms each inline. The report records `plan: <file>`, and the epilogue counts the plan's
steps, since the device's unverified coverage says nothing about steps that are not in its
list. The default output file is named after the plan, so a plan run never resumes into the
full report.

## Instructions in the user's words

A user who doesn't read English well can read the step instructions in their own
translation ([#35](https://github.com/antoinecellerier/dmm-tools/issues/35)): the rest of the
run already speaks their language, and the instructions are the user's to translate, not ours
([localization design](localization-design.md#ruled-out)). `--export-instructions FILE` writes the
run's steps, the device's or a plan's, as a Fluent file that keeps each step's English beside it.
Its header lists the words the steps quote from the meter, its key labels and what its screen
shows (HOLD, AC+DC), so a translator, or a machine given nothing but the file, leaves them as the
meter prints them. Fluent keeps the file in the format the apps' own translations use, and is
read back with the same parser and escaping. `--instructions FILE` shows the file's text in the
step header and in the detection check's read-back; a step the file leaves out shows in English.

A file exported for another meter, or naming ids neither the device nor the plan has, stops the
run before its first step: a machine translator turning `hold` into `retenção` is caught there.
A device's file also serves a plan run on it. A step whose English changed since the export is
named before the first step and shows the old translation. The report keeps the English
`instruction` and adds `instruction_shown` with the text the operator read. The file format is
`capture/instructions/file_format.rs`; the run's side is `capture/instructions.rs`.

## Report format

The schema is `CaptureReport`, `StepResult` and `SampleData` in `report/mod.rs`, with each field
documented there. The report level holds the run's context: the device, `init_frames`, `tier`,
`core_semantics`, `drive`, `plan` and `detection`. Each step holds its `samples`, `frames`,
`diagnostics`, the operator's confirmation, `needs_attention` and any `instruction_shown`;
sub-steps, mode switches included, are steps of their own. A rejected transfer is visible as a
frame with no matching sample and a line under `diagnostics`. Every field added since the first
report format is optional on read, so older reports still resume.

As a privacy rule, the report records no cable serial number, nor a Bluetooth
address: reports are attached to public issues, and either would be published
with them. The transport's info text and the error texts a report
carries name a Bluetooth meter by its address, and both are scrubbed.

An excerpt of one step, its samples' `progress` and `flags` left out. A meter whose
replies are text (the Alientek DM40) holds each sample's payload as `raw_text`, the
reply as the meter sent it, beside the `query` it answers; any other meter holds it as
`raw_hex`. One of the two, never both:

```yaml
steps:
  - id: dcv
    instruction: "Set meter to DC V (V⎓). Leave leads open."
    status: captured
    samples:
      - raw_hex: "02 30 20 30 2E 30 30 30 30 00 00 30 30 30"
        mode_byte: "0x02"
        mode: "DC V"
        display_raw: "0.0000"
        value: "0.0"
        unit: "V"
        range_label: "2.2V"
    confirmed: true
    confirmed_by: inline
    frames:
      - at_ms: 0
        dir: tx
        hex: "AB CD 03 5E 01 D9"
      - at_ms: 41
        dir: rx
        hex: "AB CD 10 02 30 20 30 2E 30 30 30 30 00 00 30 30 30 03 88"
      - at_ms: 128
        dir: rx
        hex: "AB CD 10 02 30 20 30 2E 30 30 30 30 00 00 30 30 30 03 89"
    diagnostics:
      - "checksum mismatch: expected 0x0389, got 0x0388"
    needs_attention: true
```
