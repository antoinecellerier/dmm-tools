---
name: release
description: >-
  Cuts a dmm-tools release around the documented process: the changelog tidy
  with its fact-check, the stops before anything outward-facing, the order
  that keeps What's New out of the pictures, and the release-day traps. Use
  when the user asks to prepare, cut, tag or publish a release, or to tidy
  the changelog for one.
---

# Cutting a release

The steps are `docs/development.md`, "Release process"; the heading, tagline and summary rules are `.claude/rules/changelog.md`. Read both first. This skill is what they leave to the assistant: the order, the checks and where to stop.

## Stops

- After the changelog tidy is committed: show the section and wait. The release commit, the tag and every push each need their own go-ahead (`CLAUDE.md`, Commit discipline).
- A tag push publishes the release and cannot be taken back. Before asking for it, say what CI showed on the release commit.

## Order

1. Preflight on the `-dev` version: `cargo deny check` (a new advisory fails CI on the release commit), a clean tree, `origin/main..main` empty or known.
2. Pull request credits: each pull request merged since the last stable release, bots aside, credits its author in its change's entries (`.claude/rules/changelog.md`), unless it changed nothing a user would see.
3. Changelog tidy: reread and reorder `## Unreleased`, write the heading, tagline and summary. Then a fresh-context Opus subagent fact-checks every reworded or merged entry against its original and the commit behind it, and the step 2 credits against their pull requests, given the entries, the commits and the pull requests, not the reasoning. Fold its fixes in, commit, stop.
4. Translations ("Fill the translations"), before the version changes.
5. The version and `Cargo.lock`, then the whole test suite at once, with stdin closed: `cargo test --workspace < /dev/null`.
6. Pictures ("Refresh the pictures"). Look at every regenerated picture, not only its pixel count: a regression shows here first.
7. "Run the release-only checks" through "Bump to the next dev version" as written, with the stops above.

## Traps

- On a release version, What's New opens for a fresh settings file. A headless click test built on `Settings::default()` then clicks the overlay and fails: fix the test's settings, not the app. Before `verify-gui` shots on a release version, write `last_seen_version` into the private `settings.json`.
- A test that reads the real stdin stalls a backgrounded run; step 5's redirect turns the stall into a failure.
- A gap-fill translation carries the meaning, not the English word: check what the meter feature is before translating its label.

## Heading and summary

Beyond the rule file:

- The tagline may be a plain list of the two or three headline features; no umbrella phrase.
- The summary names the newly verified and partly verified meters, a rebadged meter by its maker's name first ("The OWON CMS061, sold as the UNI-T UT217A"), and the fixes in one sentence that reads naturally ("Fixes make X, Y and Z more dependable"). It leaves out single CLI features, what the tagline already implies, and "experimental" for a feature that works.
- A redesign the reader sees at once ranks high in its section.
