# Development

## Setup

After cloning, turn on the git hooks:

```sh
git config core.hooksPath git-hooks
```

`pre-commit` runs `cargo fmt --check`, `cargo clippy`, and `cargo test` before each commit, except one that only changes the assistant's instructions (`.claude/`, `CLAUDE.md`). `commit-msg` rejects a `Claude-Session:` trailer in the message; `Co-Authored-By` trailers are fine.

On Linux the build needs `libudev-dev` for hidapi and `libdbus-1-dev` for the Bluetooth transport (`systemd-devel` and `dbus-devel` on Fedora); see [`setup.md`](setup.md) for the full list. A Claude Code cloud session does both steps itself, through `.claude/hooks/session-start.sh`. `cargo check -p dmm-lib --no-default-features` builds the library without Bluetooth, and `cargo check -p dmm-gui --no-default-features` the GUI without its update check; CI runs both.

Shell completions are in the [CLI reference](cli-reference.md#dmm-cli-completions) and the [GUI reference](gui-reference.md#command-line-options).

## Running tests

```sh
cargo test --workspace
```

No test needs a meter connected. A few are `#[ignore]`d: the timing-sensitive
ones, which measure that a cost does not grow with the session and are meant
for a release build, and one that reaches api.github.com, whose comment says
how to run it alone. `cargo test --release -p dmm-gui -- --ignored` runs them
all.

Tests that would otherwise wait drive session time instead of elapsing it:
build a `Clock::manual()`, hand it to the `Dmm` (and to `MockProtocol` where
the mock's waveform matters), then call `clock.advance(d)` and assert on
`clock.now()`. That is how the stream's pacing tests and the mock's
time-travel tests stay deterministic and finish instantly.

## Linting

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

The lints every crate shares (warnings are errors in every build, no
`unsafe`, no `unwrap()` outside tests, a reason on every `allow`) are in the
root `Cargo.toml`'s `[workspace.lints]` and in `clippy.toml`. Keep them out
of rustflags in a `.cargo/config.toml`: rustflags change every
dependency's build too, and a worktree inside the checkout would read the
flags twice.

## Build speed & disk usage

Dependencies build without debuginfo and at `opt-level = 1`
(`[profile.dev.package."*"]` in the root `Cargo.toml`): that takes about a
third off `target/` and takes the test run from about 20 s to under 10 s,
mostly in the GUI tests, for about 4 more minutes whenever the dependencies
rebuild. Our own crates keep debuginfo and stay unoptimised. A local
`--release` build is incremental, so after a change to `dmm-lib` it
rebuilds `dmm-cli` in about 5 s instead of about 60 s, for slightly slower
code. CI's Build step in `build-matrix.yml` overrides that profile through
`CARGO_PROFILE_RELEASE_*` variables: every CI binary is built without
incremental, and releases and dev builds also get fat LTO and have their
symbols stripped, which makes them about a third smaller at the same
`opt-level`. A panic backtrace from a published binary therefore shows
addresses, not function names; set the same variables locally to reproduce
one.
Comparing behaviour across commits needs no optimisation; a debug build
gives the same output.

Dependencies only rebuild when `Cargo.lock`, a feature or the toolchain
changes, but cargo keeps a separate build of them per profile and per
feature set. `-p dmm-cli` and `--workspace` turn on different features of
shared crates, so each command shape builds its own copy once. A new
checkout, such as a git worktree, starts with an empty `target/` and would
pay every copy again (about 15 minutes of builds for one agent's usual
commands). Start it from the main checkout's build instead:

```sh
git worktree add --detach worktrees/<name> main
mkdir -p worktrees/<name>/target
cp -a target/CACHEDIR.TAG target/debug worktrees/<name>/target/
cd worktrees/<name>
cargo clean --workspace
```

The dependencies are reused as they are, and our four crates rebuild from
the new checkout's own sources, about a minute in all. Keep the worktree
for the next task rather than making a new one: `git checkout --detach
<base>` in it rebuilds only what changed. Builds with changed flags
(`RUSTFLAGS`, `cargo fix`) belong in a worktree of their own, as they
rebuild everything in place. Claude Code's own worktrees (`--worktree`,
`EnterWorktree`, isolated subagents) are seeded the same way by
`.claude/hooks/worktree-create.sh`, one at a time, so a large fan-out
leaves the later ones unseeded; it also drops any crate only the main
checkout has.

The `cargo clean` matters: don't point two checkouts of this repo at the
same target or build directory, or copy our crates' builds between them.
Cargo names our crates by their path inside the workspace and judges them
fresh by file times, so one checkout can silently link the other's code.
[Sharing one build directory between
checkouts](future-improvements-ruled-out.md#sharing-one-build-directory-between-checkouts)
has the measurements.

Cargo does not garbage-collect `target/` — old hash-suffixed artifacts in
`target/debug/deps` accumulate indefinitely. To reclaim space, run:

```sh
cargo clean                 # nuke target/ entirely (forces a full rebuild)
# or, to keep recent/live artifacts:
cargo install cargo-sweep   # one-time
cargo sweep --installed     # drop artifacts from old toolchains
cargo sweep --time 7        # drop artifacts not used in 7 days
```

The embedded git hash (`GIT_HASH`, shown in the GUI about line, `dmm-cli
--version`, and capture `tool_version`) is only baked in for **release** builds.
Debug builds use the constant `dev` so the binary's compile-time identity stays
fixed across commits — otherwise every commit would mint a fresh `*-<hash>`
binary in `target/debug/deps` and balloon disk usage. The release pipeline always
builds `--release`, so distributed binaries still carry the real commit hash. See
`crates/dmm-gui/build.rs` / `crates/dmm-cli/build.rs`.

## Adding device support

[`adding-devices.md`](adding-devices.md) is the end-to-end guide, from discovery and reverse engineering through the code steps to hardware verification. Assistants run it through the `add-device` skill (`.claude/skills/add-device/SKILL.md`).

## Verifying specification data

The `dump_specs` example prints each device's `Protocol::spec_sheet`
(resolution, accuracy, input impedance, notes) for side-by-side comparison
with the PDF manuals in `references/`. Devices without spec data are skipped
unless named.

```sh
# Dump all devices
cargo run -p dmm-lib --example dump_specs

# Dump a specific device
cargo run -p dmm-lib --example dump_specs -- ut61b+

# Multiple devices
cargo run -p dmm-lib --example dump_specs -- ut61eplus ut61d+
```

The default text output lists every mode and range, as the GUI's
Specifications panel shows them; pipe it to `less` or a file.

`--format json <id>` prints one device's tables in the shape of a manual
transcription, to diff against a verified transcription.

`--format html <id>` prints a review sheet: each table laid out as the manual
prints it, beside the render of its manual page. Render the pages first and
point `--pages-dir` at them. The page paths are written as given, so give
them relative to where the sheet is saved:

```sh
# PDF pages FIRST to LAST become pages/p-NN.png
pdftoppm -r 200 -png -f FIRST -l LAST manual.pdf pages/p
cargo run -p dmm-lib --example dump_specs -- --format html \
  --pages-dir pages --marks marks.json <id> > sheet.html
```

`--marks` is optional: a JSON file of notes that highlights the cells it
names, such as a transcription's `provenance.json`. `--general-pages 19` is
optional too: it shows those pages once at the top, for the general
specifications the tables draw on, such as an overload list. The marks
format and the JSON shape are in the header of
`crates/dmm-lib/examples/dump_specs.rs`.

## Triaging a capture report

`dmm-cli triage <report>` reads a report a `capture` run wrote, with this
build's parser and no meter. It takes the meter from the report's
`device_id`; a v0.6.0 report has none, and a meter run under another
model's entry has the wrong one (the header names the entry the meter's own
name points to), so name it, as in `dmm-cli --device <id> triage <report>`.
A plan run's expectations need its plan file, passed as `--plan`.

Each step's recorded frames are played back to the device's own protocol
(`capture/triage/replay.rs`), so the decode is the driver's, not a script's.
A request the protocol writes releases the reply recorded after it, the
keys the capture pressed stay in place, and the device information the
link read at connect (`device_information`, or the note in an older report's
`transport_info`) is read again.

It prints four sections:
- a header: the build and platform that ran, the run's tier, sessions, truncation and diagnostics;
- findings, one per line, tagged by kind;
- each step's distinct samples, and the states its frames went through;
- the stats: flags never or always set, the modes, units and ranges seen,
  payload lengths, reading intervals, and how soon keys and requests were
  answered.

`--fixtures` adds each distinct sample as a golden fixture, for picking
(see [Golden file tests](#golden-file-tests)). `--timeline` adds each
step's frames in order, and `--timeline=<step>,<step>` only those steps'. It shows each reading with its payload, the keys and the
bytes back, and what the library logged at each frame. Identical readings
fold into one line. The full timeline starts with the connect, decoded
as the run's open and its check made it: what was sent, and the name or
reading that came back.

The kinds of finding:
- `[error]`, `[timeout]` and `[attention]` repeat what the capture filed.
- `[lcd]` sets the operator's text beside this build's reading, and tags a
  difference in the unit alone.
- `[stale]` is a step whose first sample shows the state the step before
  it ended in.
- `[command]` is a captured step whose key left no new state, judged as
  this build's capture judges a key.
- `[expect]` is a captured step whose sample this build's step, or the
  setting a sub-step names, would not accept, or a step this build no
  longer has.
- `[wire]` is a frame that did not decode, or a request nothing answered.
- `[reparse]` counts samples this build reads differently from the build
  that wrote the report. The details follow the findings.
- `[unrecognised]` is data the parser reported as unknown.

A hardware address is masked wherever it appears, and control characters
from the report print escaped (`\u{1b}`). The step summary carries
no times, so diffing two reports' output compares the same steps across
runs.

## Golden file tests

Golden file tests verify measurement parsing against known-good byte sequences.
Each subdirectory of `crates/dmm-lib/tests/golden/` is named after a registry
device id (`ut61eplus`, `ut804`, …), and its `.yaml` files are parsed by that
device's `Protocol::parse_payload`. A fixture is a capture report's sample,
copied in unchanged, plus the `resolution` of the reading's spec row. The test
compares every key, the meter's digits (`display_raw`) and the bar graph
included, refuses a key it doesn't know, and lists every fixture that fails;
`golden_tests.rs` says what an omitted key means. A test in
`crates/dmm-lib/src/text.rs` also checks that every label a fixture decodes to
is one its family's `all_labels` lists ([Translations](#translations)).

To add a golden test:

1. Run `dmm-cli --device <id> capture` and complete the steps
2. Run `dmm-cli triage <report> --fixtures` and pick a sample whose values
   the meter's screen confirms
3. Save it as a new `.yaml` file in `tests/golden/<id>/`, its comment
   lines saying what the frame shows and where it was captured
4. Run `cargo test --workspace` to verify

Golden tests run as part of the standard test suite. They are the primary
regression safety net for protocol parsing — add them whenever you verify
a new mode/range/flag combination against real hardware. Fixtures come
only from captures: a hand-built payload belongs in the parser's unit
tests, so a family has no golden directory until its first hardware run.

To see how the apps show a fixture's frame, open it as a recording:
`dmm-gui --replay crates/dmm-lib/tests/golden/<id>/<case>.yaml` (or
`dmm-cli read --replay …`) plays that one frame from the meter the directory
names, so a meter nobody here owns can still be looked at. For its buttons and
dropdowns, add [`--replay-draws-keys`](#hidden-flags).

## Generated doc tables

Both device tables sit between `<!-- devices:start -->` and `<!-- devices:end -->`
markers, and a `dmm-cli` test guards each. The one in `docs/cli-reference.md` is
rendered from the registry: after changing an entry or the `DEVICES` order run
`UPDATE_DOCS=1 cargo test -p dmm-cli` to rewrite it rather than editing it by
hand, or the test fails with a diff. The one in `README.md` is hand-written on
purpose: the test checks that every protocol family and verification issue
appears in it, each row linking the issue of the model it names.

## Doc screenshots and snippets

Both come from the same recorded meter sessions, so a reader sees one bench
run rather than a simulation. Record a session once with
`dmm-cli read --format replay -o <name>.replay`, commit it under
`assets/replays/`, and point a snippet or a scene at it.

A sample has to look measured. Choose the recording and the pacing so the
readings are not round set-points, and so they change across a block that
shows several. In a picture, a marker, cursor or reference level sits where
someone measuring at the bench would put it.

The command-output blocks in `README.md` and `docs/cli-reference.md` sit
between `<!-- snippet via=… -->` and `<!-- /snippet -->`, with the commands
themselves in the opening marker. A `dmm-cli` test runs each one and compares
what it prints with the block. `via=mock[:<mode>]` runs the command against
the mock device, and `via=<name>.replay` against
`assets/replays/<name>.replay`. The block shows the command as a user would
type it, without either flag. A plain `cargo test -p dmm-cli` fails with a
diff; `UPDATE_DOCS=1 cargo test -p dmm-cli` rewrites it.

The GUI pictures come from `scripts/doc-screenshots.sh all`, which stages one
scene per picture on the [headless display](#headless-gui-checks): a
recording, the settings the picture needs, and the keys, clicks and window
size it is taken at. `list` prints the pictures, and naming one takes only its
scene. A rerun stages the same frame, and each capture prints how many pixels
it differs from the committed file. On a `-dev` version a picture whose only
change is the top bar's version label is left alone, so the bump after a
release flags nothing; the release run, on the release version, refreshes the
pictures that show it. Pictures are written as lossless WebP. X rendering is not identical
across driver versions, so look at each changed picture before committing it.
The two settings
pictures and the connection-help one need the USB cable out; with a cable
plugged in they skip themselves with a message. The script's header and scene
comments carry the rest.

`cargo test -p dmm-gui --test doc_screenshots` fails when a doc shows a
picture no scene writes, or a scene writes one no doc shows.

What each recording in `assets/replays/` holds is listed beside `REPLAYS` in
`scripts/doc-screenshots.sh`; a snippet names its own in its `via=` marker.

## Headless GUI checks

`.claude/skills/verify-gui/scripts/gui-display.sh` runs `dmm-gui` against the
mock device on a private Xvfb display. Screenshots, contrast measurements and
keyboard or click tests never touch your live desktop session or your
`settings.json`. It needs `xvfb`, `xdotool` and `imagemagick` (plus
`python3-pil` for pixel measurement). Check the setup with:

```sh
.claude/skills/verify-gui/scripts/gui-display.sh selftest
```

The subcommands and what each one waits for are in the `verify-gui` skill
(`.claude/skills/verify-gui/SKILL.md`). Always finish with `stop`.

## Building for Android (experimental)

An experimental build of `dmm-gui` runs on Android, over Bluetooth and the
USB cables; [`docs/research/android-port.md`](research/android-port.md) has
the reasoning and what a phone has shown so far. `crates/dmm-android` is
the shared library, empty on every other target, and `android/` the Gradle
project that packages it with btleplug's Java classes and two small
activities, one of which lists and opens the cables for the library.

```sh
scripts/android-build.sh            # the debug APK, for arm64
scripts/android-build.sh --release  # the optimised one, a third of the size
scripts/android-build.sh --install  # with either: installs it on the phone adb sees and starts it
```

Either APK is signed with this machine's debug key. The script names what
is missing of:

| Needed | From |
|---|---|
| rustup with the `aarch64-linux-android` target | [rustup.rs](https://rustup.rs), installed without changing `PATH`; a distribution's `rustc` has no Android target |
| `cargo-ndk` | `cargo install cargo-ndk` |
| Android SDK platform 34, build-tools 34.0.0 and an NDK | `sdkmanager`, from Google's command-line tools, into `~/Android/Sdk` |
| JDK 17 | the distribution |

The script takes rustup's `cargo` from `~/.cargo/bin` for itself alone, so
the desktop builds keep the system's toolchain. Where that is a
distribution's `cargo`, delete the `cargo-fmt`, `cargo-clippy` and
`cargo-miri` links rustup puts in `~/.cargo/bin`: cargo looks there for a
subcommand before `PATH`, and `cargo fmt` would end in a rustup error.

The pre-commit hook does not compile the Android-only code. CI does, in
`build-matrix.yml`'s `android` job, which lints it and builds the release
APK on every push; after touching anything under
`cfg(target_os = "android")`, run the script before committing.

A dev build or a release publishes that APK signed with the project's key,
by `scripts/android-sign.sh` in the `android-sign` job. Android installs an
update only over a copy signed with the same key, so the script refuses a
result whose certificate is not the one in `android/signing-cert.sha256`,
and a copy built locally has to be uninstalled before a published one goes
on. The key is a secret of the repository's `android-signing` environment,
which only runs on `main` and on `v*` tags can use; the maintainer keeps a
copy offline. A key that is lost or leaked cannot be revoked: a new one
takes its place, with its fingerprint in that file, and everyone installs
the application afresh.

On the phone, system properties stand in for the command line. They are
read at each launch and cleared by a reboot, so restart the application
after setting one:

```sh
adb shell setprop debug.dmm.log dmm_lib=debug
adb shell am start -S -n io.github.antoinecellerier.dmmtools/.PermissionActivity
adb logcat -s dmm
```

- `debug.dmm.log` takes what `RUST_LOG` takes.
- `debug.dmm.mock 1` opens the simulated meter.
- `debug.dmm.corner_px` gives the radius of the screen's rounded corners,
  in pixels, on a phone whose system reports none.
- `debug.dmm.ble_short_interval 1` does what `DMM_BLE_SHORT_INTERVAL=1`
  does on a desktop.
- `debug.dmm.replay <name>` plays a replay file back as `--replay` does, to
  reproduce a session on a phone. The name is the file's in the
  application's own folder, where
  `adb push <file> /sdcard/Android/data/io.github.antoinecellerier.dmmtools/files/`
  puts it. A golden fixture takes its meter from its folder's name, so it
  goes in a subfolder named after the device id: `ut61eplus/acv.yaml`. A
  file that won't load is logged and the application starts without it;
  `adb shell "setprop debug.dmm.replay ''"` clears the property.
- `debug.dmm.replay_draws_keys 1` does what `--replay-draws-keys` does,
  keeping the replayed meter's buttons and dropdowns on screen.

## Translations

The apps' words live in Fluent files under `i18n/<locale>/`, with `en-US`
as the reference; [localization-design.md](localization-design.md) explains
what is translated and what stays English. Two environment variables help
while working on them:

- `DMM_TOOLS_PSEUDO_LOCALE=1` turns every message into an accented,
  ~40% longer, bracketed version of itself, numbers and the units after
  them kept as written. Layouts that can't take a longer language show
  up, and text without brackets never went through the translations.
- `DMM_TOOLS_L10N_DIR=<dir>` loads `<dir>/<locale>/…` over the built-in
  files, message by message, so a translation can be tried without
  rebuilding; mistakes in those files are logged as errors, which show
  without `RUST_LOG`. A folder for a locale the apps don't ship makes that
  language selectable.

`cargo test -p dmm-shared translations` checks every language against
en-US: messages and variables, plural forms, and the `code`, `--options`
and spec-note numbers that stay as written, with none added. A message a
language lacks shows in English, so new or reworded English never waits on
its translations. They are filled before each release, and before a
language ships: `cargo test -p dmm-shared shipped_languages_are_complete -- --ignored`
lists what each shipped language lacks, the specification text
(`lib-specs.ftl`, `lib-spec-templates.ftl`) and `capture`'s text
(`cli/capture.ftl`) aside, which may stay English.
`cargo test -p dmm-shared long_labels -- --ignored --nocapture` lists short
labels that grew past one and a half times their English, for a look in
the window.

`LC_ALL=C` means English, whatever `LANGUAGE` says, when neither `--lang`
nor the settings file names a language; the test helpers rely on it, with
a settings folder of their own. A script that must read English whatever
the settings say passes `--lang en-US`, as the screenshot script does.

`i18n/en-US/lib.ftl` and `lib-specs.ftl` are generated from the library's
text: the first holds its labels, meter keys and activation steps, the
second the spec tables' notes, inputs and bands. After changing any of
those, run `UPDATE_L10N=1 cargo test -p dmm-shared lib_ftl` and commit the
files; the test fails until then. It only adds messages. One whose English
the library no longer shows fails the test by name: correct its English to
the new text to keep its ID and translations, or delete it. A new spec text
worded close to a template (`lib-spec-templates.ftl`) is named once: worded
the template's way, it needs no translation.

`i18n/en-US/cli-help.ftl` is generated from the doc comments in
`crates/dmm-cli/src/cli.rs` that `dmm-cli --help` shows. After changing one,
run `UPDATE_L10N=1 cargo test -p dmm-cli cli_help_ftl` and commit the file;
the test fails until then. The run lists the IDs whose English changed:
where the meaning changed too, delete those messages from the other
languages' `cli-help.ftl`, so they show in English until translated again.
The help the CLI builds as it runs, such as the device list and the notes
after the options, is in `cli/help.ftl`. `i18n/en-US/gui-help.ftl` is
generated the same way from the doc comments in `crates/dmm-gui/src/lib.rs`,
by `UPDATE_L10N=1 cargo test -p dmm-gui gui_help_ftl`; the help dmm-gui
builds as it runs is in `gui/command-line.ftl`.

## Hidden flags

These contributor flags are left out of `--help`.

**Report triage.** `dmm-cli triage <report>`; see [Triaging a capture
report](#triaging-a-capture-report).

**Session clock.** `--mock-clock-preseed <SECS>` hands out that many seconds
of session time instantly, and `--mock-clock-scale <FACTOR>` runs what follows
at `FACTOR` times real speed. They let a run start with history rather than
wait for it. Both apply only to a simulated meter, named with `--device` or
saved in Settings, and to a replay; a meter on a cable, Auto-detect and
`--import` refuse them, as anything but the mock refuses `--mock-mode`.

```sh
.claude/skills/verify-gui/scripts/gui-display.sh run --mock-mode dcv --mock-clock-preseed 90
```

The first `shot` then shows 90 s of readings. Pin a mock mode as above: the
auto-cycling mock changes scenario on its own, and the graph restarts on each
change. The burst is spent once per process, so a reconnect does not replay
it (the script adds `--device mock` when no device is named). `dmm-cli read`
takes the same two flags, with `--device mock` or a saved mock. `--replay
<FILE>` takes them in place of `--mock-mode`, and opens the recording at the
instant the preseed names.

**A portal for global keys.** `DMM_TOOLS_PORTAL_BUS=<D-Bus address>` in the
environment of `dmm-gui` makes it ask the desktop portal on that bus for its
global keys, on an X11 session too. Point it at a private `dbus-daemon` that
serves `org.freedesktop.portal.GlobalShortcuts` to exercise
`app/shortcuts/global_keys/portal.rs` without a desktop that has the real one.

**Buttons during a replay.** A `dmm-gui --replay` session draws no remote row,
and its mode and range stay plain labels, as a click would only be refused. `--replay-draws-keys`
keeps them, for the doc screenshots and for a look at the buttons of a meter
nobody here owns, from a golden fixture.

**Replay without waiting.** `dmm-cli read --replay <FILE> --mock-clock-scale
max` plays every frame at its recorded timestamp as fast as it decodes, and
ends with the file: a day-long recording converts in seconds. The public
`--import` ([CLI reference](cli-reference.md#dmm-cli-read)) is this for a
replay file, and also reads CSV and JSON exports. `max` needs `--replay` and
refuses `--mock-clock-preseed`, and the GUI refuses `max`, since a session
would race through the whole file.

**Capture ask.** The note that asks for a capture of an experimental meter
counts only a meter on the bench. `dmm-gui --replay <FILE>
--replay-capture-ask` counts the recording's meter too: its first reading is
noted under `capture_asks` in `settings.json`, and the note shows once that
`first_used` is three days old, so set it back by hand. Point
`XDG_CONFIG_HOME` at a scratch folder to keep the real settings out of it.

**Bluetooth device choice.** `dmm-gui --bluetooth-scenario <COUNT>` opens no
hardware and searches no radio: unless the Device is a simulated meter, every
Connect finds no meter, or does not hear
the device chosen as **Bluetooth device**, and that list's scan hears `COUNT`
made-up devices. It is how the list and its notices are drawn without a
second Bluetooth device on the bench.

**Update notice.** A local build never checks GitHub (see [Shared build
matrix](#shared-build-matrix)). `dmm-gui --update-notice <TAG>` shows the top
bar's link and the **Check for new versions** row for a tag such as `v0.8.0`
or `dev-f5ff045`, without a request and without writing the cache. The link
follows that row, which is saved to the real `settings.json` like any other
setting: untick it and the link goes, in this build and in a downloaded one
reading the same file.

## AI-assisted development

`CLAUDE.md` holds the project context and rules an assistant works by.
`.claude/rules/` holds the path-scoped rules that load when their files are
touched, and `.claude/skills/` the on-demand workflows; `CLAUDE.md` lists
both. Before changing a family's protocol code, read its
`docs/research/<family>/reverse-engineered-protocol.md`.

## Maintaining

### Release process

1. Reread `## Unreleased` in `CHANGELOG.md` against `.claude/rules/changelog.md` and reorder it: entries by importance, sections in the rule's order
2. Rename the heading to the version. If the release has a theme, add a short tagline stating what it changes in scope or intent: `## v0.2.0 — Multi-Device Protocol Support`. Open the section with a one- or two-sentence summary of the intent and the main areas touched. Close it with the `**Full Changelog**` compare link, as the existing entries do
3. Set the release version in root `Cargo.toml` (workspace inherits it), e.g. `version = "0.3.0"`
4. Update `Cargo.lock`: `cargo update --workspace`
5. Fill the translations: `scripts/l10n-reworded.py` lists the English reworded under the same ID since the last release; give a new ID to any whose meaning changed. `cargo test -p dmm-shared shipped_languages_are_complete -- --ignored` lists the messages each shipped language lacks. Translate them following the language's `i18n/<locale>/glossary.tsv` and `STYLE.md`, check them with `cargo test -p dmm-shared translations`, and commit. Then bring the README's translations up to date: `cargo test -p dmm-shared readme_translations_are_current -- --ignored` lists each `README.<lang>.md` whose English has changed since it was translated, and each shipped language without one. `git cat-file blob <hash>`, the hash on a copy's first line, gives the English it was translated from, to diff against the current README. Update the copy and its hash, then run `UPDATE_DOCS=1 cargo test -p dmm-cli --test docs_snippets`
6. Regenerate the GUI pictures with `scripts/doc-screenshots.sh all`, review the deltas and the pictures, and commit the ones whose changelog entry changed what they show, and those whose top bar now reads the release version. Three scenes need no meter attached: the script checks with `dmm-cli list` and names any it skipped. If it skips any, unplug the cable and run those scenes again
7. Run `scripts/package-docs.py <dir>` (needs `pandoc`): a dead relative link in a shipped doc fails the tagged build. Then run `cargo test -p dmm-gui -- --ignored the_real_api`, the only test that reaches GitHub: on the release version it asks what a release build's update check asks (on a `-dev` version, what a nightly's asks)
8. Commit: `git commit -am "Release v0.3.0"`
9. Push the release commit and wait for CI to go green: `git push`
10. Tag and push the tag, which publishes the release: `git tag v0.3.0 && git push origin v0.3.0`
11. The `release.yml` workflow takes over from the tag:
    - It builds binaries for all supported platforms: Linux x86_64/ARM, Windows x86_64/ARM, macOS ARM/Intel.
    - It creates a GitHub Release titled `v0.3.0 — <tagline>`, or just `v0.3.0` without one, with the changelog entry as the body. A `[@user](https://github.com/user)` credit becomes an `@user` mention there, and only there.
    - It fails before building anything if the tag does not match the workspace `version` in `Cargo.toml`, and fails if `CHANGELOG.md` has no `## v0.3.0` heading.
12. Bump to the next dev version: set `version = "0.4.0-dev"` in `Cargo.toml`, run `cargo update --workspace`, put an empty `## Unreleased` back above the released heading (the nightly notes append that section), commit, and push

### GitHub Actions workflows

Four workflows in `.github/workflows/`. None of them need touching to work on
the crates:

- `ci.yml` — fmt, clippy, tests and the dependency policy on every push and pull
  request, plus a three-target build so platform-specific breakage shows up
  early.
- `build-matrix.yml` — the six-target release build and the Android APK,
  called by the three others.
- `release.yml` — runs on a `v*` tag, see [Release process](#release-process).
  Dispatched by hand against a branch it builds all six targets and publishes
  nothing; against a tag it overwrites that release's assets and notes.
- `dev-build.yml` — the nightly prerelease.

#### Linting the workflows

`ci.yml` runs [actionlint](https://github.com/rhysd/actionlint) over
`.github/workflows/`. To run it locally, install `actionlint` and `shellcheck` —
without shellcheck it silently skips the bash inside `run:` blocks:

```sh
actionlint
```

#### Dependency policy

`ci.yml` runs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) over the
dependency graph: RustSec advisories, the licence allow-list in `deny.toml`,
wildcard version requirements and unknown registries. Locally:

```sh
cargo install --locked cargo-deny
cargo deny check
```

The allow-list holds exactly the SPDX ids the graph needs today, so a new
dependency on an unlisted licence fails the check — read the licence, decide
whether it belongs in a GPL-3.0-or-later binary, and only then add the id,
both there and in `scripts/third-party-licenses.toml`'s `accepted` list. The
check covers the six targets the release ships and the Android one; a new target in
`build-matrix.yml` goes into the `targets` lists of both files too.

Every release archive, and the Android APK among its assets, carries `THIRD-PARTY-LICENSES.html`, the licence texts
and copyright notices of the code compiled into the binaries. `build-matrix.yml`
generates its body with [cargo-about](https://github.com/EmbarkStudios/cargo-about)
from `scripts/third-party-licenses.toml` and the `.hbs` template beside it, and
`scripts/package-docs.py` renders it in the user docs' style. A crate's
declared licence can leave out what it compiles in (vendored C, fonts,
generated tables), so the `.toml` clarifies those crates with checksummed
licence files. A crate update that changes one of those files fails the build:
re-read it, then update the entry. Locally, with a cargo-about binary from its
releases:

```sh
cargo about generate --workspace --locked --fail -c scripts/third-party-licenses.toml \
    scripts/third-party-licenses.hbs -o /tmp/third-party.html
scripts/package-docs.py /tmp/package-docs /tmp/third-party.html
```

`.github/dependabot.yml` opens weekly update pull requests for the Cargo and
Actions dependencies, with minor and patch bumps grouped into one PR per
ecosystem and majors left on their own. The egui crates come in one PR of
their own, and fontique and skrifa only take patch bumps there: dmm-gui
shares eframe's copies, so they move by hand with an egui update.

#### Shared build matrix

`ci.yml`, `release.yml` and `dev-build.yml` all call `build-matrix.yml`, so a
nightly dev build exercises the same packaging path a release does, and the
targets CI builds cannot drift from the ones a release ships. Its inputs are
described at the top of the file. CI builds the three-target `subset: ci`
without uploading, and is the only caller setting `cache: true`: the 10 GB
repository cache is worth more to pull-request turnaround than to unattended
builds.

The Linux targets build on pinned Ubuntu runners rather than `ubuntu-latest`:
the runner's glibc is the oldest the binaries run on. A step after the build
fails if either binary needs a newer glibc than the floor set there, so a
runner or dependency change cannot raise it unnoticed.

`dev-build.yml` and a tagged `release.yml` run pass `published: true`, which
builds with `DMM_PUBLISHED_BUILD=1`. Only those binaries check GitHub for a
newer release: any other build's commit matches no published one, so it would
read every nightly as newer. To try the real request locally, build with
`DMM_PUBLISHED_BUILD=1`. It caches its answer in `update-check.json` beside
`settings.json`; delete that file to ask again within the day.

The archives carry only the user docs, as Markdown and as HTML, with LICENSE,
THIRD-PARTY-LICENSES.html and the images the docs show. `scripts/package-docs.py` assembles them once per run for
every archive. Relative links to any other doc become GitHub links at the built
commit, and a link to a missing file fails the build. A new user doc goes into
its `DOCS` list; the README's translations are picked up by name. To look at the result locally (needs `pandoc`):

```sh
scripts/package-docs.py /tmp/package-docs
```

#### Dev builds

`dev-build.yml` publishes a prerelease from `main` every night, skipping the run
when `main` has not moved. Each build gets its own immutable `dev-<short sha>`
tag — tags are never moved — and all but the newest few dev releases
(`KEEP_DEV_RELEASES` in `dev-build.yml`) are deleted automatically, tag
included. Nothing here needs doing by hand; do not
create or edit `dev-*` tags yourself. Trigger one early with
`gh workflow run dev-build.yml` (add `-f force=true` to rebuild a commit that
already has a dev release).

The prerelease body comes from `.github/dev-release-notes.md` with the
`## Unreleased` changelog section appended, which is another reason to keep that
section current as changes land. Keep each paragraph in that template on a
single line, however long: GitHub renders a single newline in a release body as
a hard line break, so wrapped prose comes out broken mid-sentence. `CHANGELOG.md`
is written the same way for the same reason.
