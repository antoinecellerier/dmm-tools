> [!WARNING]
> **This is an automated development build, not a release.** It is built from the latest commit on `main`, and may be broken. For normal use, download the [latest stable release](__REPO__/releases/latest).

<!-- no-macos -->
> [!IMPORTANT]
> **This build has no macOS download.** GitHub had no macOS machine available to build it. On a Mac, use the newest [earlier dev build](__REPO__/releases?q=prerelease%3Atrue) that has one.

<!-- /no-macos -->
Built from commit [`__SHA__`](__REPO__/commit/__SHA__) on __DATE__.

[All changes since __PREV__](__REPO__/compare/__PREV__...__SHA__)

## Reporting a problem

Please include the output of `dmm-cli --version` — on this build it ends with `(__SHA__)` — so the report points at the exact commit it came from. [Open an issue](__REPO__/issues/new).

## Before you run it

- **macOS** — the binaries are unsigned, so Gatekeeper blocks the first launch. Choose *Open Anyway* under System Settings > Privacy & Security, or run `xattr -d com.apple.quarantine dmm-cli dmm-gui`.
- **Windows** — SmartScreen warns about unsigned binaries. Choose *More info*, then *Run anyway*.
- **Linux** — needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12 and later). On an older distribution they may refuse to start; build from source there.
- **Android** — the `.apk` is experimental. Installing it takes a few taps through Android's warnings: see [Setup](__REPO__/blob/main/docs/setup.md#android-experimental).

## Changes since the last release

