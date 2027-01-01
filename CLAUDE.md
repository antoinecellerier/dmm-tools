# dmm-tools

Rust workspace for communicating with digital multimeters via USB (CP2110, CH9329, CH9325 and BU-86X HID cables) and Bluetooth LE. Supports UNI-T, Voltcraft, ZOTEK, EEVblog, Brymen and OWON meters.

## Project structure

- `crates/dmm-lib/` — library: the USB HID and Bluetooth LE transports, framing, measurement parsing, device tables, and one module per protocol family (listed in `docs/protocol.md`). Consumers use the `Dmm` API: protocol internals are `pub(crate)`, and only `protocol::registry` and `protocol::command` are `pub` for the CLI/GUI, plus the fixtures their tests take behind the `test-support` feature.
- `crates/dmm-shared/` — app-only things the CLI and GUI must agree on that `dmm-lib` has no business carrying, compile-enforced: the settings schema, atomic writes, log levels, help text, localization, replay, export formats and wall time (module map in `docs/architecture.md`).
- `crates/dmm-cli/` — CLI binary `dmm-cli`.
- `crates/dmm-layout/` — layout engine for `dmm-gui`: no dependencies, knows of neither egui nor meters (`docs/layout-design.md`).
- `crates/dmm-gui/` — GUI binary `dmm-gui` (eframe/egui), a library plus the `main.rs` that calls it.
- `crates/dmm-android/` and `android/` — experimental Android build of `dmm-gui`: the shared library an activity loads (empty on other targets) and the Gradle project that packages it. Built by `scripts/android-build.sh`, and by CI's `android` job, not by the hook ("Building for Android" in `docs/development.md`).

## Build & test

- `cargo build --workspace`
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings` (must pass clean)
- `cargo fmt --check`
- Outside the main checkout, build only in a seeded worktree kept for reuse (`worktrees/lane-N`, one agent each) or one Claude Code creates (seeded by a hook), each with its own `target/`: one shared by two checkouts can silently link the other's code. Compare behaviour across commits with debug builds. How and why: "Build speed & disk usage" in `docs/development.md`.

A pre-commit hook (`git-hooks/pre-commit`) runs fmt, clippy, and the test suite on every commit that stages anything outside `.claude/` and `CLAUDE.md`; a commit-msg hook (`git-hooks/commit-msg`) rejects a `Claude-Session:` trailer. Fix failures; never bypass with `--no-verify`.

## Working with the user

### Physical device interaction
- When testing requires physical device interaction (dial position, lead placement, connections), describe the setup and wait for user confirmation before each step. Never assume the device is in the right state.
- What a check can answer, check yourself before asking: `dmm-cli list` shows any attached cable or meter. When a step needs a cable out and the check finds one (e.g. `scripts/doc-screenshots.sh` names skipped scenes), ask the user to unplug it, wait for confirmation, then rerun the skipped part.

### Specification data
- Never fabricate specification data. If a value cannot be directly read from the source document, mark it unknown rather than guessing.
- Verify PDF-sourced specs against the actual PDF rendering, not text-extracted versions — PDF-to-text conversion corrupts multi-column and merged-cell tables.

### Simplicity and scope
- Default to the simplest approach that meets the requirement. No speculative abstractions or "just in case" configurability.
- When told "keep it simple", revert anything that adds complexity without clear value.
- When a request is ambiguous about scope, ask before implementing.
- A refactor done for legibility (a function split, an extracted helper) stays only if a fresh reader finds the result clearer; otherwise revert it, or ask when unsure.
- For multi-step work, persist progress in durable files (an untracked `<NAME>_PROGRESS.md`, excluded via `.git/info/exclude`) — sessions can run out of context.

### Plans and background agents
- Before presenting a plan, have a subagent critique it and fold in the fixes.
- A plan says which model each agent runs on, how the work resumes if the session ends (the PROGRESS file) and which steps wait for the user. For a new or changed GUI surface it carries mock-ups (ASCII previews do), shown before anything is built.
- Subagents and workflow agents default to Opus, named in the call: left out, an agent inherits the session's model, and a fan-out on the top model burns the usage limit. Give the session's model to an agent that carries the hard judgement with no reader behind it (a clean-room analysis, a root-cause hunt, the closing review of a protocol change). Sonnet or Haiku only where a skill names it or the user asks.
- While background agents run, end the turn; their notification wakes you. Don't poll.
- A timing counts only when nothing else runs. While several agents work, each runs its builds and tests through `scripts/quiet.sh busy <cmd>` and its timings through `scripts/quiet.sh time <cmd>`, which waits its turn. Build before timing.

### Tool usage
- Run git commands directly — cwd is the repo. Don't use `git -C`.
- With Edit's `replace_all`: check the pattern doesn't match unintended locations (e.g. replacing `AcDcA` also catches `AcDcA2`). Prefer targeted single replacements.
- A change to anything that runs without a permission prompt (a hook, a skill's `allowed-tools`, a script a skill runs) gets a read-only security-review subagent before its commit; its fixes land in that commit.

## Engineering standards

Subsystem rules live in path-scoped files under `.claude/rules/`. One loads only when a file it covers goes through the file tools, and a compaction drops it: before working in an area, Read its rule file, and again after a compaction. `protocol.md` covers `crates/dmm-lib/`; `gui.md`, `crates/dmm-gui/`; `changelog.md`, `CHANGELOG.md`; `research-docs.md`, `docs/research/`; `verification-docs.md`, `docs/verification-backlog.md` and `docs/research/*/verification.md`; `developer-docs.md`, `docs/architecture.md`, the design docs, `docs/development.md`, `docs/adding-devices.md`, `docs/protocol.md`, the future-improvements docs, `docs/README.md` and `docs/egui-upstream-opportunities.md`; `docs-user-facing.md`, `README.md`, the references, the device catalog, `docs/setup.md` and `CONTRIBUTING.md`, with `reference-docs.md` (the CLI and GUI references), `device-catalog.md` (`docs/supported-devices.md`) and `readme.md` (`README.md` and its translations) beside it.

### Code quality
- All code must pass `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check`.
- Write tests alongside non-trivial logic, especially protocol parsing and byte manipulation.
- `unwrap()` only in tests and examples; return `Result` elsewhere.
- Default new items to `pub(crate)`; widen to `pub` only for a concrete external consumer.
- Prefer `&'static str` over `String` for static lookup values — avoids allocation in measurement-parsing hot paths.
- Prefer enums over string-typed status/state values — lets the compiler catch typos and missing match arms.
- Add `#[serde(default)]` on all optional/new fields in serialized structs. Forgetting this breaks deserialization of existing user config files. GUI-only settings fields (colors, panel visibility, theme) live in `dmm-gui` and merge into the shared schema via `#[serde(flatten)]`.
- Deduplicate user-facing error/help strings via helper functions — duplicated strings drift.
- Export formats stay identical in both binaries: a new format or field lands in `dmm-shared` and in both in one change.
- Avoid `unsafe` unless absolutely necessary.
- A real bug a review or a test pass turns up is fixed in the same work, as its own commit, whether or not this work introduced it.
- Before deleting code or data, `git log -S` it and read the commit that added it: orphaned by a refactor, or kept for something that never landed? Reverse-engineered or manual-derived values go to `docs/research/` before the code copy goes.

### Robustness
- Use `checked_duration_since()` instead of `duration_since()` — the latter panics on backward clock jumps (VM suspend, NTP correction).
- Background threads must propagate errors to the main thread via channel; wrap bodies in `catch_unwind` rather than silently failing.
- Write data files atomically: write to `.tmp`, then `fs::rename`. Protects user data (settings, captures, CSV exports) against kill signals and disk-full mid-write.
- Bound buffer growth. The graph history and the recording share one user-configurable bound (`max_samples`, default 500K samples). New buffers need an explicit bound too.

### Commit discipline
- **Never push without explicit per-push permission.** One "commit and push" authorizes that push only — re-ask for the next. Same for `--force`, tags, and opening or merging PRs. A plan that mentions pushing is not the permission; ask when the commits are ready.
- **Posting or editing a GitHub issue, PR or comment is an outward-facing action** — draft it, show it, and apply only when told to.
- Commit logical units of work — one concept per commit, each compiling and passing tests.
- Where to commit depends on `origin` (`git remote get-url origin`). In a fork, work on a branch for the pull request. In a checkout of `antoinecellerier/dmm-tools` itself, commit on `main`, in the main checkout, unless a branch is asked for. There, a lane (`worktrees/lane-N`) is for when the user says another session is working in the main checkout: work there, push `<branch>:main` on the OK, and leave local `main` alone (no rebase, no checkout). Changes in the tree this session didn't make are a reason to ask, not to move. A cloud session may push its own working branch as items finish, never `main`, a force-push or a PR.
- A fix to an unpushed commit is folded into it, not added on top: `git commit --fixup=<sha>` with explicit file lists, then `git rebase --autosquash`. Rebasing unpushed commits needs no ask, onto `origin/main` after a rejected push included; re-read `git log` and `git status` first, as the checkout is shared.
- Include tests alongside new non-trivial code.
- Commit messages: imperative mood, explain the *why*. Prefix with the affected component (`lib:`, `shared:`, `gui:`, `cli:`, `android:`, `docs:`, `claude:` for assistant config) — not conventional-commits types.
- **Keep messages short.** Subject ≤72 chars; body normally ≤10 lines, and only where the *why* isn't evident from the diff. State the reason and any non-obvious consequence — not the investigation that produced it. Rejected alternatives, per-test rationale, and known limitations belong in code comments, `docs/`, or the backlog, where they stay findable; a commit body is read once.
- Never commit `references/` — gitignored; holds vendor software, decompilations, and manuals that must not live in the repo.
- Never commit device addresses or personal data — Bluetooth/MAC addresses, serial numbers, names, emails, locations (photo EXIF included) — from a reporter's file or this machine. Code, tests and docs use placeholders (`12:34:56:78:9A:BC`); swap them in before turning a capture, log or trace into a fixture or example, and grep the diff for `([0-9A-F]{2}:){5}` before committing. Reporters are credited by GitHub handle only; untracked `references/` keeps the originals.
- Commit messages, comments and docs label no one by role. A result from our own hardware is "our UT61E+" or the setup it ran on ("a Windows machine with a French keyboard, #7"), never "the owner's run"; a decision is stated as the rule itself, never as someone's ruling; whose meter a capture came from is never "in-house" or "third-party". Code is no person either: "an action's key", not "someone's".
- Code, comments and commit messages carry no ids from untracked reviews (`D-6`, `CR-381`): state the rule itself.
- Before asking to push more than a trivial change, unprompted: run `/code-review medium` over `origin/main..main` and fold its fixes in; re-read the changed docs and changelog entries against their rule files; name the translation gaps left for the release fill; draft the update to any issue body the work changes; remove this task's PROGRESS file and worktrees. Then ask.

### Dependencies
- `dmm-lib` stays self-contained (see `.claude/rules/protocol.md`).
- CLI and GUI crates: prefer well-maintained community crates over hand-rolled equivalents (markdown rendering, UI widgets, date handling).
- Evaluate new dependencies on maintenance health, transitive footprint, and whether they solve a real problem vs. something achievable in a few lines.

### Clean-room reverse engineering
- Only consume sources the user has explicitly approved (manuals, vendor software, public datasheets). Do not read external implementations or community code until the clean-room analysis is complete and the user approves cross-referencing.
- Document sources used and avoided so the clean-room boundary is auditable.
- Material a community author deleted from their repository is never copied, cited or mentioned here; cite only what its tip commit holds.

## Documentation

Documentation is part of the deliverable — update affected docs in the same commit as the change, not after.

Before committing a doc change, read the rule file that covers the doc (listed under Engineering standards) and re-read the whole changed section.

- `docs/architecture.md` — crate layering, core concepts, the connect and reading paths, subsystems, design decisions by label, module map.
- `docs/README.md` — index of the docs: one line per doc; a new doc gets its line there.
- `docs/layout-design.md` — how a window chooses the form of each part and where it goes, and why.
- `docs/keybindings-design.md` — dmm-gui's global keys and keyboard-layout handling, and why.
- `docs/android-design.md` — the experimental Android build: how the activities, the shared library, the USB cables and Bluetooth fit, and why.
- `docs/protocol.md` — index of per-family specs. Authoritative content lives in `docs/research/<family>/reverse-engineered-protocol.md`.
- `docs/setup.md`, `docs/development.md`, `docs/cli-reference.md`, `docs/gui-reference.md` — user and contributor references; update when their subject changes. `docs/ux-design.md` holds the design principles and the reasons behind UX decisions.
- `docs/adding-devices.md` — end-to-end guide for new device support. Read it before starting work on any new device.
- `docs/research/<family>/` — per-family RE methodology and wire-protocol spec.
- `docs/research/<family>/verification.md` — each family's open hardware checks; `docs/verification-backlog.md` — checks that span families, and known defects. Update them whenever items are verified or new unknowns surface: a verified item leaves the list and its result goes to the spec or the code (`.claude/rules/verification-docs.md`).
- Escape angle brackets in markdown (`\<foo\>` or `` `<foo>` ``) — bare `<tags>` render as invisible HTML on GitHub.
- Anything GitHub renders (release bodies, issue/PR comments) is GFM, not plain text: bare `@name` mentions a real account, and a single newline becomes `<br>`, so keep each paragraph on one line. Check the render, not the source: `jq -n --rawfile t F.md '{text:$t,mode:"gfm"}' | gh api /markdown --input -`.

### Changelog
- Add entries to `## Unreleased` in the same commit as user-visible changes. The release workflow extracts the entry for the tagged version — don't defer.
- **Scope is strictly user-visible impact.** Someone running a prebuilt binary must be able to notice the difference; if you can't say the "before/after a user would observe" sentence out loud, don't add an entry. No entries for refactors, code reorganization, new public API, extracted helpers, added tests, dependency bumps, or CI tweaks — however large the diff.
- Entry format and section order: `.claude/rules/changelog.md`.
