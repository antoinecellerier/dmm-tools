# Development

Building, testing and releasing the workspace, and the tools contributors
use along the way. How the crates fit together is in
[architecture.md](architecture.md).

## Setup

After cloning, turn on the git hooks:

```sh
git config core.hooksPath git-hooks
```

`pre-commit` runs `cargo fmt --check`, `cargo clippy`, and `cargo test` before each commit, except one that only changes the assistant's instructions (`.claude/`, `CLAUDE.md`). `commit-msg` rejects a `Claude-Session:` trailer in the message; `Co-Authored-By` trailers are fine.

On Linux the build needs two system libraries, listed under [Build from source](setup.md#build-from-source). A Claude Code cloud session installs the git hooks and both libraries itself, through `.claude/hooks/session-start.sh`. `cargo check -p dmm-lib --no-default-features` builds the library without Bluetooth, and `cargo check -p dmm-gui --no-default-features` the GUI without its update check; CI runs both.

Shell completions are in the [CLI reference](cli-reference.md#dmm-cli-completions) and the [GUI reference](gui-reference.md#command-line-options).

## Running tests

```sh
cargo test --workspace
```

No test needs a meter connected. A few are `#[ignore]`d, each with its
reason in the attribute. The timing-sensitive ones bound a cost, most of them
that it does not grow with the session, and are meant for a release build:
`cargo test --release -p dmm-gui -- --ignored cost` runs them. The others in
`dmm-gui` reach api.github.com, need a particular X server or Wayland
compositor, or depend on this machine's fonts, and the comment above each
says how to run it alone. The one in `dmm-layout`
lays out every small tree, for a change to the layout engine. Never run
`--ignored` without a filter on your desktop: the X11 keyboard test switches
the X server's keyboard layout. The ignored tests in `dmm-shared` are
translation reports ([Translations](#translations)).

Tests that would otherwise wait drive session time instead of elapsing it:
build a `Clock::manual()`, hand it to what keeps session time, then call
`clock.advance(d)` and assert on `clock.now()`. In `dmm-lib` that is the
`Dmm` and, where the mock's waveform matters, `MockProtocol`: `with_clock`
on each, or `mock::open_mock_clocked` for both. In `dmm-gui` it is
`App::from_settings`. That is how the stream's pacing tests and the mock's
time-travel tests stay deterministic and finish instantly.

## Linting

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

The lints every crate shares (warnings are errors in every build, no
`unsafe`, no `unwrap()` outside tests, a reason on every `allow`) are in the
root `Cargo.toml`'s `[workspace.lints]` and in `clippy.toml`; the comment
there says why they are not rustflags in a `.cargo/config.toml`.

## Build speed & disk usage

Dependencies build without debuginfo and at `opt-level = 1`, while our own
crates keep debuginfo and stay unoptimised, and a local `--release` build is
incremental. What each setting saves and costs is in the comments on
`[profile.dev.package."*"]` and `[profile.release]` in the root
`Cargo.toml`. CI's Build step in `build-matrix.yml` overrides the release
profile through `CARGO_PROFILE_RELEASE_*` variables, and published binaries
come out with their symbols stripped: a panic backtrace from one shows
addresses, not function names, so set the same variables locally to
reproduce one.

Comparing behaviour across commits needs no optimisation: a debug build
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

The dependencies are reused as they are, and our own crates rebuild from
the new checkout's own sources, about a minute in all. Keep the worktree
for the next task rather than making a new one: `git checkout --detach
<base>` in it rebuilds only what changed. Builds with changed flags
(`RUSTFLAGS`, `cargo fix`) belong in a worktree of their own, as they
rebuild everything in place. Claude Code's own worktrees (`--worktree`,
`EnterWorktree`, isolated subagents) are seeded the same way by
`.claude/hooks/worktree-create.sh`, one at a time, so a large fan-out
leaves the later ones unseeded; the hook's comments say when it gives up.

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

Only a release build embeds the commit hash (`GIT_HASH`, shown by
`--version`, the GUI's version label and a capture's `tool_version`); a
debug build embeds `dev`, so a new commit does not leave another binary in
`target/debug/deps` (`crates/dmm-cli/build.rs`, `crates/dmm-gui/build.rs`).

## Adding device support

[`adding-devices.md`](adding-devices.md) is the end-to-end guide, from discovery and reverse engineering through the code steps to hardware verification.

## Verifying specification data

The `dump_specs` example (`crates/dmm-lib/examples/dump_specs.rs`) prints
each device's `Protocol::spec_sheet` for comparison with the meter's
manual. The repository holds no manuals; the registry entry's `manual_url`,
the **Manual** link in the GUI's Specifications panel, leads to one. The
example prints text by default, every mode and range as that panel shows
them; `--format json <id>` prints one device's tables in the shape of a manual
transcription, to diff against a verified one; `--format html <id>` prints
a review sheet that lays each table beside the render of its manual page.
The example's header has the usage, the `--marks` and `--general-pages`
options, the marks format and the JSON shape.

```sh
cargo run -p dmm-lib --example dump_specs -- ut61eplus ut61d+
# PDF pages FIRST to LAST become pages/p-NN.png
pdftoppm -r 200 -png -f FIRST -l LAST manual.pdf pages/p
cargo run -p dmm-lib --example dump_specs -- --format html \
  --pages-dir pages --marks marks.json <id> > sheet.html
```

The page paths are written into the sheet as given, so give `--pages-dir`
relative to where the sheet is saved.

## Triaging a capture report

`dmm-cli triage <report>` reads a report a `capture` run wrote, with this
build's parser and no meter. It takes the meter from the report's
`device_id`; a v0.6.0 report has none, and a meter run under another
model's entry has the wrong one (the header names the entry the meter's own
name points to), so name it, as in `dmm-cli --device <id> triage <report>`.
A plan run's expectations need its plan file, passed as `--plan`.

Each step's recorded frames are played back to the device's own protocol
(`crates/dmm-cli/src/capture/triage/replay.rs`, whose header says how
requests and keys are served), so the decode is the driver's, not a
script's.

It prints, in order:
- a header: the build and platform that ran, the run's tier, sessions,
  truncation and diagnostics;
- findings, one per line, tagged by kind;
- each step's distinct samples, and the states its frames went through;
- the stats: flags never or always set, the modes, units and ranges seen,
  payload lengths, reading intervals, and how soon keys and requests were
  answered.

`--fixtures` adds each distinct sample as a golden fixture, for picking
(see [Golden file tests](#golden-file-tests)). `--timeline` adds each
step's frames in order, the full one opening with the connect: each
reading with its payload, the keys and the bytes back, and what the library
logged at each frame. `--timeline=<step>,<step>` shows only those steps
(`crates/dmm-cli/src/capture/triage/timeline.rs`).

The kinds of finding:
- `[warn]` is a run that had no terminal for all or part of it: check
  which readings were confirmed at the meter.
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
- `[reparse]` counts samples this build reads differently from the build
  that wrote the report. The details follow the findings.
- `[wire]` is a frame that did not decode, a request nothing answered, or
  a streaming meter's gap with no reading.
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
copied in unchanged, plus the `resolution` of the reading's spec row. For a
family that polls, such as the opendm40 DM40, the sample's `query` line names
the poll its reply answers, so the fixture keeps parsing after that poll
changes. A family whose payloads are text (the opendm40 DM40) holds its reply as
`raw_text`, every other family as `raw_hex`. `golden_tests.rs` says which keys are
compared and what an omitted one means. A test in `crates/dmm-lib/src/text.rs` also checks that every label
a fixture decodes to is one its family's `all_labels` lists
([Translations](#translations)).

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

Both device tables sit between `<!-- devices:start -->` and
`<!-- devices:end -->` markers, guarded by
`crates/dmm-cli/tests/docs_tables.rs`. The one in `docs/cli-reference.md` is
rendered from the registry: after changing an entry or the `DEVICES` order
run `UPDATE_DOCS=1 cargo test -p dmm-cli` to rewrite it rather than editing
it by hand, or the test fails with a diff. The one in `README.md` is
hand-written on purpose: the test checks that every protocol family and
verification issue appears in it, each row linking the issue of the model it
names.

## Doc screenshots and snippets

Both come from the same recorded meter sessions, so a reader sees one bench
run rather than a simulation. Record a session once with
`dmm-cli read --format replay -o <name>.replay`, commit it under
`assets/replays/`, and point a snippet or a scene at it.

A sample has to look measured. Choose the recording and the pacing so the
readings are not round set-points, and so they change across a block that
shows several. In a picture, a marker, cursor or reference level sits where
someone measuring at the bench would put it.

The command-output blocks in `README.md`, its translations and
`docs/cli-reference.md` sit between `<!-- snippet via=… -->` and
`<!-- /snippet -->`, with the commands themselves in the opening marker.
`crates/dmm-cli/tests/docs_snippets.rs` runs each one and compares what it
prints with the block; a translation runs the same commands in its own
language. `via=mock[:<mode>]` runs the command against the mock device, and
`via=<name>.replay` against `assets/replays/<name>.replay`. The block shows
the command as a user would type it, without either flag. A plain
`cargo test -p dmm-cli` fails with a diff;
`UPDATE_DOCS=1 cargo test -p dmm-cli` rewrites it.

The GUI pictures come from `scripts/doc-screenshots.sh all`, which stages one
scene per picture on the [headless display](#headless-gui-checks): a
recording, the settings the picture needs, and the keys, clicks and window
size it is taken at. `list` prints the pictures, and naming one takes only its
scene. Each capture prints how many pixels it differs from the committed
file; look at each changed picture before committing it, as X rendering
differs across driver versions. The two settings pictures and the
connection-help one need the USB cable out, and skip themselves with a
message while one is plugged in. The script's header and scene comments carry
the rest, the rule for the version label on a `-dev` version included.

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

Run without a subcommand, the script lists its subcommands. Always finish
with `stop`, which ends the app and the display.

## Building for Android

`dmm-gui` runs on Android, over Bluetooth and USB;
[`docs/android-design.md`](android-design.md) has its design and the reasons
for it, and [`docs/research/android-port.md`](research/android-port.md) the
feasibility study and what a phone has shown so far. `crates/dmm-android` is
the shared library, empty on every other target, and `android/` the Gradle
project that packages it with btleplug's Java classes and two small
activities, one of which lists and opens the cables for the library.

```sh
scripts/android-build.sh            # the debug APK, for arm64
scripts/android-build.sh --release  # the optimised one, a third of the size
scripts/android-build.sh --install  # with either: installs it on the phone adb sees and starts it
scripts/android-build.sh --lint     # clippy on the Android code, as CI runs it; builds nothing
```

Either APK is signed with this machine's debug key. The script names what
is missing of:

| Needed | From |
|---|---|
| rustup with the `aarch64-linux-android` target | [rustup.rs](https://rustup.rs), installed without changing `PATH` |
| `cargo-ndk` | `cargo install cargo-ndk` |
| Android SDK platform 34, build-tools 34.0.0 and an NDK | `sdkmanager`, from Google's command-line tools, into `~/Android/Sdk` |
| JDK 17 | the distribution |

A distribution's `rustc` has no Android target, so the script takes
rustup's `cargo` from `~/.cargo/bin` for itself alone, and the desktop
builds keep the system's toolchain. Where that is a distribution's `cargo`,
delete the `cargo-fmt`, `cargo-clippy` and `cargo-miri` links rustup puts
in `~/.cargo/bin`: cargo looks there for a subcommand before `PATH`, and
`cargo fmt` would end in a rustup error.

The pre-commit hook does not compile the Android-only code. CI does, in
`build-matrix.yml`'s `android` job, which lints it and builds the release
APK on every push; after touching anything under
`cfg(target_os = "android")`, run the script with `--lint` before
committing. Don't put `~/.cargo/bin` on `PATH` by hand for it: desktop
builds run after that in the same shell would use rustup's compiler too.

A dev build or a release publishes that APK signed with the project's key,
by `scripts/android-sign.sh` in the `android-sign` job. Android installs an
update only over a copy signed with the same key, so the script refuses a
result whose certificate is not the one in `android/signing-cert.sha256`,
and a copy built locally has to be uninstalled before a published one goes
on. The key is a secret of the repository's `android-signing` environment,
which admits only runs on `main` and on `v*` tags: that rule, not the
`android-sign` job's `if:`, keeps it from a pull request, as the comment
above the job explains. A copy is kept offline. A key that is lost or
leaked cannot be revoked: a new one takes its place, with its fingerprint
in that file, and everyone installs the application afresh.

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

- `DMM_TOOLS_PSEUDO_LOCALE=1` turns every message into a padded, accented
  and bracketed version of itself, numbers and the units after them kept
  as written. Layouts that can't take a longer language show up, and text
  without brackets never went through the translations
  ([Scripts, fonts and layout](localization-design.md#scripts-fonts-and-layout)
  has the reasoning).
- `DMM_TOOLS_L10N_DIR=<dir>` loads `<dir>/<locale>/…` over the built-in
  files, message by message, so a translation can be tried without
  rebuilding; mistakes in those files are logged as errors, which show
  without `RUST_LOG`. A folder for a locale the apps don't ship makes that
  language selectable.

`cargo test -p dmm-shared translations` checks every language against
en-US: messages and variables, plural forms, and the `code`, `--options`
and spec-note numbers that stay as written, with none added. A message a
language lacks [falls back to English](localization-design.md#translations),
and the gaps are filled before each release and before a language ships:
`cargo test -p dmm-shared shipped_languages_are_complete -- --ignored`
lists what each shipped language lacks, the specification text
(`lib-specs.ftl`, `lib-spec-templates.ftl`) and `capture`'s text
(`cli/capture.ftl`) aside, which may stay English.
`cargo test -p dmm-shared long_labels -- --ignored --nocapture` lists short
labels that grew past one and a half times their English, for a look in
the window.

A script that must read `dmm-cli` in English whatever the settings say
passes it `--lang en-US`, as the screenshot script does: `LC_ALL=C` gives
English only when neither `--lang` nor the settings file names a language
([Choosing the language](localization-design.md#choosing-the-language)).
`dmm-gui` has no `--lang`, so the screenshot scenes give it `LC_ALL=C` and
a settings folder of their own, as the `dmm-cli` test helpers do.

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
generated the same way from the doc comments in `crates/dmm-gui/src/cli.rs`,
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
and its mode and range stay plain labels, as a click would only be refused.
`--replay-draws-keys` keeps them, for the doc screenshots and for a look at
the buttons of a meter nobody here owns, from a golden fixture.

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
noted under `capture_asks` in `settings.json`, and the note shows once
`first_used` is older than `CaptureAsk::AFTER`
(`crates/dmm-gui/src/settings.rs`), so set it back by hand. Point
`XDG_CONFIG_HOME` at a scratch folder to keep the real settings out of it.

**Bluetooth device choice.** `dmm-gui --bluetooth-scenario <COUNT>` opens no
hardware and searches no radio: unless the Device is a simulated meter, every
Connect finds no meter, or does not hear the device chosen as **Bluetooth
device**, and that list's scan hears `COUNT` made-up devices. It is how the
list and its notices are drawn without a second Bluetooth device on the
bench.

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
touched, listed in `CLAUDE.md`, and `.claude/skills/` the on-demand
workflows, such as `add-device`, which runs
[adding-devices.md](adding-devices.md). Before changing a family's protocol
code, read its `docs/research/<family>/reverse-engineered-protocol.md`.

## Maintaining

### Release process

1. **Tidy the changelog.** Reread `## Unreleased` in `CHANGELOG.md` and reorder it: the sections in the order recent releases use, the entries in each by importance
2. **Name the release.** Rename the heading to the version, with a short tagline when the release has a theme, saying what it changes in scope or intent (`## v0.2.0 — Multi-Device Protocol Support`); under it, a one- or two-sentence summary of the intent and the main areas touched; at the end, the `**Full Changelog**` compare link, as the earlier entries have
3. **Set the version.** Set the release version in root `Cargo.toml` (workspace inherits it), e.g. `version = "0.3.0"`
4. **Update the lockfile.** `cargo update --workspace`
5. **Fill the translations**, and commit:
    - `scripts/l10n-reworded.py` lists the English reworded under the same ID since the last release; give a new ID to any whose meaning changed.
    - `cargo test -p dmm-shared shipped_languages_are_complete -- --ignored` lists the messages each shipped language lacks. Translate them following the language's `i18n/<locale>/glossary.tsv` and `STYLE.md`, and check them with `cargo test -p dmm-shared translations`.
    - `cargo test -p dmm-shared readme_translations_are_current -- --ignored` lists each `README.<lang>.md` whose English changed since it was translated, and each shipped language without one. `git cat-file blob <hash>`, the hash on a copy's first line, gives the English it was translated from, to diff against the current README. Update the copy and its hash, then run `UPDATE_DOCS=1 cargo test -p dmm-cli --test docs_snippets`.
6. **Refresh the pictures.** Regenerate them with `scripts/doc-screenshots.sh all`, review the deltas and the pictures, and commit the ones whose changelog entry changed what they show, and those whose top bar now reads the release version. Rerun any scene it skipped with the cable unplugged ([Doc screenshots and snippets](#doc-screenshots-and-snippets))
7. **Run the release-only checks.** `scripts/package-docs.py <dir>` (needs `pandoc`): a dead relative link in a shipped doc fails the tagged build. Then `cargo test -p dmm-gui -- --ignored the_real_api`, the only test that reaches GitHub: on the release version it asks what a release build's update check asks (on a `-dev` version, what a nightly's asks)
8. **Commit.** `git commit -am "Release v0.3.0"`
9. **Push and wait for CI.** `git push`, then wait for CI to go green on the release commit
10. **Tag.** Tag and push the tag, which publishes the release: `git tag v0.3.0 && git push origin v0.3.0`
11. **Let `release.yml` publish.** The workflow takes over from the tag:
    - It builds binaries for all supported platforms: Linux x86_64/ARM, Windows x86_64/ARM, macOS ARM/Intel.
    - It creates a GitHub Release titled `v0.3.0 — <tagline>`, or just `v0.3.0` without one, with the changelog entry as the body.
    - It fails before building anything if the tag does not match the workspace `version` in `Cargo.toml`, and fails if `CHANGELOG.md` has no `## v0.3.0` heading.
12. **Bump to the next dev version.** Set `version = "0.4.0-dev"` in `Cargo.toml`, run `cargo update --workspace`, put an empty `## Unreleased` back above the released heading (the nightly notes append that section), commit, and push

### GitHub Actions workflows

The workflows live in `.github/workflows/`; none of them need touching to
work on the crates:

- `ci.yml` — on every push and pull request: fmt, clippy and the tests on
  Linux, clippy and the tests on Windows and macOS, actionlint, the
  dependency policy, and a smoke build of some release targets through
  `build-matrix.yml`.
- `build-matrix.yml` — the release build for every shipped target and the
  Android APK, called by the other workflows.
- `release.yml` — runs on a `v*` tag, see [Release process](#release-process).
  Dispatched by hand against a branch it builds every target and publishes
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
check covers the targets the release ships and the Android one; a new target
in `build-matrix.yml` goes into the `targets` lists of both files too.

Every release archive, and the Android APK among the assets, carries
`THIRD-PARTY-LICENSES.html`, the licence texts and copyright notices of the
code compiled into the binaries. `build-matrix.yml` generates its body with
[cargo-about](https://github.com/EmbarkStudios/cargo-about) from
`scripts/third-party-licenses.toml` and the `.hbs` template beside it, and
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
described at the top of the file. CI builds `subset: ci`, uploading only
when a manual dispatch asks, and is the only caller setting `cache: true`:
the 10 GB repository cache is worth more to pull-request turnaround than to
unattended builds.

The macOS job of that subset also runs clippy and the tests, which Windows has
a job of its own for: GitHub's macOS runners are scarce, and a job that gets
none fails the run.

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
THIRD-PARTY-LICENSES.html and the images the docs show.
`scripts/package-docs.py` assembles them once per run for every archive.
Relative links to any other doc become GitHub links at the built commit, and
a link to a missing file fails the build. A new user doc goes into its `DOCS`
list; the README's translations are picked up by name. To look at the result
locally (needs `pandoc`):

```sh
scripts/package-docs.py /tmp/package-docs
```

#### Dev builds

`dev-build.yml` publishes a prerelease from `main` every night, skipping the run
when `main` has not moved. Each build gets its own immutable `dev-<short sha>`
tag — tags are never moved. The newest few dev releases (`KEEP_DEV_RELEASES` in
`dev-build.yml`) and the newest with macOS archives are kept; the rest are
deleted automatically, tag included. Nothing here needs doing by hand; do not
create or edit `dev-*` tags yourself. Trigger one early with
`gh workflow run dev-build.yml` (add
`-f force=true` to rebuild a commit that already has a dev release).

When GitHub has no macOS runner free, the dev build goes out without its macOS
archives and its notes say so; any other failed build, the APK's and its
signing included, holds it back (`scripts/dev-build-gate.sh`). The next night
skips that commit too, so to add the archives, rerun the failed jobs of that
run while its release is still the newest: `gh run rerun <run-id> --failed`.
They land on the same release and the notice goes. A tagged release never goes
out without a desktop target or the APK; rerun its failed jobs the same way.

The prerelease body comes from `.github/dev-release-notes.md` with the
`## Unreleased` changelog section appended, which is another reason to keep that
section current as changes land. GitHub renders a single newline in a
release body as a line break, so each paragraph in the template and in
`CHANGELOG.md` stays on one line, however long.
