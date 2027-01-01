---
name: verify-gui
description: >-
  Runs dmm-gui headless on a private Xvfb display against the mock device to
  take screenshots, do visual checks, measure contrast, and exercise keyboard
  shortcuts, clicks, wheel ticks and window resizes — without ever opening a
  window on the live desktop. Use for any GUI change that needs to be seen or
  driven: a screenshot, a theme or contrast check, a layout check at any window
  size, or a shortcut/click/scroll test.
when_to_use: >-
  Before the first `gui-display.sh` command of a session, before showing or
  committing any change to what dmm-gui draws, and before driving the Android
  build on a phone over adb.
allowed-tools: Bash(${CLAUDE_SKILL_DIR}/scripts/gui-display.sh *)
---

# Headless dmm-gui verification

## Safety

- Launch dmm-gui only through `scripts/gui-display.sh`. Never `cargo run -p dmm-gui`, never `target/debug/dmm-gui` directly: winit 0.30 ignores `WINIT_UNIX_BACKEND` and opens on Wayland whenever `WAYLAND_DISPLAY` is set, putting the window on the user's screen.
- Never run `xdotool`, `import`, or any other input or capture tool against the user's display (`:0`, `:1`). On GNOME this raises a "Remote Desktop — Allow Remote Interaction" prompt.
- Run `stop` when finished, including after a failure: a display left up keeps dmm-gui running.
- Hyperlinks in the app (Help & Feedback, Manual, Report feedback) never reach the user's browser: `run` points `BROWSER` at `scripts/blocked-browser.sh`, which appends `blocked browser open: <url>` to the log instead. Grep the log for that line to check a link was activated; do not press Enter on a focused link expecting anything else.
- The CSV save dialog (Ctrl+E, Export CSV) cannot reach the user's desktop either: `run` gives the app a dead session-bus address and `GDK_BACKEND=x11`, so the desktop-portal dialog is replaced by rfd's zenity fallback on the private display, or by nothing if zenity is absent.

## Workflow

1. `start` — bring up the private display.
2. `run [dmm-gui args…]` — build and launch; prints `WID=<window id>` and the log path.
3. `key <chord>` / `type <text>` / `click <x> <y> [left|right]` / `wheel <x> <y> [up|down] [ctrl]` — drive the window; `resize <width> <height>` to check a layout at another size.
4. `settle`, then `shot <out.png>` — capture the app's window once it has stopped changing; `shot <out.png> --root` captures the whole private display.
5. View the PNG with the Read tool, or sample pixels with python3 + PIL to compute contrast numerically. Write screenshots to the session scratchpad directory.
6. `stop` — kill dmm-gui and the display.

## Commands

Run the script rather than reading it:

```sh
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh start
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh run --device mock
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh run --mock-mode ohms
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh run --mock-mode dcv --mock-clock-preseed 90
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh run --replay <repo>/assets/replays/<file>.replay --mock-clock-preseed 120
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh key ctrl+o
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh type "wifi off"
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh click 125 12
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh wheel 400 300 down
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh wheel 400 300 up ctrl
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh resize 420 300
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh settle
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh shot <dir>/before.png
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh wait-log "UI: error:" 60
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh status
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh stop
${CLAUDE_SKILL_DIR}/scripts/gui-display.sh selftest
```

`run` defaults to `--device mock`, takes the other simulated meters (`--device mock-zt5b`), takes any `--device` or none with `--bluetooth-scenario <COUNT>` (hidden; it opens no hardware and searches no radio, so every Connect finds no meter unless a simulated `--device` is named, and the Settings **Bluetooth device** list hears `COUNT` made-up devices), refuses any other `--device` unless the user has approved real hardware (`VERIFY_GUI_ALLOW_HW=1`; with it and no `--device`, the app opens what `settings.json` names, and refuses the mock-only flags unless that is a simulated meter), uses a private `XDG_CONFIG_HOME` and `XDG_DATA_HOME` so the user's `settings.json` and desktop entries are untouched, and waits for the window, then for the log's connect or error line (3 s at most) and half a second of samples. `settle` captures the display until two captures in a row match (5 s at most, or `settle <seconds>`), so a shot after it shows the last key or click drawn; it fails on a screen that keeps changing, such as a live mock redrawing every sample. `wait-log <text> [seconds]` waits for a line in the app's log, such as `UI: connected to` or `UI: error:`. `resize` reshapes the window for small-window checks: there is no window manager on the private display, so the app's `MinInnerSize` hint is not enforced, but the app re-grows a window below its own computed minimum — the command prints the size it settled on. The app keeps its window size and panel sizes in the private `settings.json`, so the next `run` in the same state directory opens at them; for the defaults, delete `config/dmm-tools/settings.json` under the state directory (`$XDG_RUNTIME_DIR/verify-gui`, or `VERIFY_GUI_STATE`). `VERIFY_GUI_GEOMETRY=WxHxDEPTH` (default `1600x1000x24`) sets the root window; `start` reuses a running Xvfb, so `stop` before changing it, and note that an env-var prefix falls outside this skill's allowed-tools pattern and will prompt. `shot` writes plain `.png` paths only, cropped to the app's window (dialogs drawn over it included); pass `--root` for anything outside it, such as the What's New viewport or a save dialog placed beside the app. Every subcommand exits non-zero with a message naming the log when something fails — a missing window means the app died or drew elsewhere, so read the log before retrying.

## Comparing with a release

- Check its tag out in a worktree (`docs/development.md`, Build speed & disk usage) and, from there, `run` it with this script and a `VERIFY_GUI_STATE` of its own. Never start a downloaded binary: it opens on the user's desktop with the user's settings.
- A release opens its What's New window over the app on first start, which spoils pictures and timings: put `"last_seen_version": "<its version>"` in the private `settings.json` first.

## Input behaviour

- `key` takes xdotool keysym names joined by `+`: `ctrl+o`, `space`, `question`, `bracketleft`, `Home`. `click` and `wheel` coordinates are window-relative pixels at 1×.
- `run` parks the pointer in the display's bottom-right corner, so nothing is hovered at launch; a `click` or `wheel` leaves it where it acted, and a hover there can draw a tooltip into later shots.
- `key` holds each modifier down across a frame and releases it after; a bare key is sent at once: egui reads its modifier snapshot when the frame runs, so a chord released within a millisecond can arrive with no modifiers.
- `type <text>` types one quoted argument into the window: 1–200 letters, digits, spaces and `.,:;()%+=_-`, not starting with `-`. Use it for a note or a field value; `key` for everything else.
- `click` holds the button down across a frame too: a press and release inside one frame count as a click but never as a held button, which is what the graph minimap pans on.
- `wheel <x> <y> [up|down] [ctrl]` sends one wheel tick at that point (default `down`): plain wheel scrolls the panels, `ctrl` zooms the graph. With `ctrl` it holds Ctrl across a frame the same way `key` does.
- The zoom-in chord is `key ctrl+equal`, not `ctrl+plus`: xdotool's `plus` keysym needs Shift, and the app binds `Key::Equals` alongside `Plus`.
- Ctrl+C, Ctrl+X and Ctrl+V (with or without Shift) become clipboard events in egui-winit before egui sees a key, so no app binding on them can fire — do not test one.

## Measuring CPU cost

- Compare instructions, not time: heat and clock speed swung the same build's time up to 2×, while its instruction count held. `perf stat -e instructions:u -t <tid> -- sleep 5`, with the app pinned to fixed cores (`taskset -acp <cores> <pid>`; on a processor with two kinds of core, to one kind), needs `kernel.perf_event_paranoid` at 2 or lower. Run it through `scripts/quiet.sh time`.
- On a phone without `perf` events, estimate cycles: the process's run time multiplied by the clock speed over the same span. Read the clock from the kernel's `time_in_state` before and after, since polling it raises it. The kernel counts per group of cores and for the whole system, so this is a rough figure.
- `run` draws with the software rasteriser (`LIBGL_ALWAYS_SOFTWARE=1`), so most of the process's CPU time is the `llvmpipe-N` threads painting each frame, about 30–50 ms a frame at the default window size whatever the app did. For the app's own cost, read the `dmm-gui` thread alone (`utime`+`stime` in `/proc/<pid>/task/*/stat`, pid in `$XDG_RUNTIME_DIR/verify-gui/gui.pid`) and count the frames drawn: one input draws several, a Ctrl+wheel step 20 to 30.

## Languages

- `run` sets `LC_ALL=C`, so the app follows the system into English. To run in another language, set `"language": "<id>"` (e.g. `"fr"`, `"zh-CN"`) in the private `config/dmm-tools/settings.json` under the state directory before `run`, or pick it in the Settings **Language** row, which shows once the build has more than one language. Back that file up first and put it back after.
- `DMM_TOOLS_PSEUDO_LOCALE=1` in the environment of `run` shows every message accented, padded and bracketed, to find layouts that can't take a longer language and text that skips the translations. `DMM_TOOLS_L10N_DIR=<dir>` loads `<dir>/<locale>/…` over the built-in files; a folder for a locale the build doesn't ship adds that language to the row. Both are environment variables: export them in a script that calls this one, as a prefix on the command falls outside this skill's allowed-tools pattern.
- Chinese draws only with a CJK system font (`fc-list :lang=zh` lists them).

## On a phone

The Android build has no private display: it is driven over `adb` on a phone the user has plugged in and unlocked. Ask before each session, and before `svc power stayon usb` (put it back with `svc power stayon false`). The build, install and `debug.dmm.*` properties are in `docs/development.md`, Building for Android.

- Readings without a meter: `adb shell setprop debug.dmm.mock 1`, then restart the application; clear the properties afterwards (`setprop <name> ''`).
- Input: `adb shell input tap <x> <y>`, `input swipe`, `input text`, `input keyevent 4` for Back; a long press is a swipe from a point to itself over 1300 ms.
- Pictures: `adb exec-out screencap -p > <scratchpad>/shot.png`. They show the status bar, so they stay in the scratchpad; halve one before reading it, and double its coordinates for a tap.
- Settings: `adb shell run-as io.github.antoinecellerier.dmmtools cat files/settings.json`, on a debug build only: Android refuses `run-as` for a `--release` one, so to keep or restore settings install the debug build over it first. That works over a local build, not over a published APK, which has another key: never uninstall to get round it, as that erases the settings. Change one through the app's Settings and put it back.
- With live readings the phone draws about one frame per reading, so a quick tap's press and release can land in one frame: a headless test reproduces it only by sending a reading in the frame before the tap. Find such timing with temporary `log::debug!` lines and `adb logcat -s dmm`.

## Dependencies

`xvfb`, `xdotool`, `imagemagick` (for `import`); `python3-pil` optional, for pixel measurement. The script names them if any are missing.

## References

- WCAG contrast thresholds and the rest of the visual bar: `.claude/rules/gui.md`.
- Scenario flags: `dmm-gui --help` lists the flags; the `--mock-mode` values come from `MockMode::ALL` in `crates/dmm-lib/src/mock/mod.rs`, and passing an invalid one makes dmm-gui print the valid list. Two mock-only flags hidden from `--help`, `--mock-clock-preseed <SECS>` and `--mock-clock-scale <FACTOR>`, start a run with history instead of waiting for it, on a simulated meter or a replay; pin `--mock-mode` alongside. `--replay <FILE>` plays a recorded meter session back in place of the mock default and takes those clock flags too; a golden fixture (`crates/dmm-lib/tests/golden/<id>/<case>.yaml`) opens as that meter's one frame, for a look at a meter nobody here owns; a replay draws none of the meter's buttons or dropdowns unless `--replay-draws-keys`, hidden too, is passed — `run` launches the app from your current directory, so pass an absolute path unless you are at the repo root. Details: `docs/development.md`, Hidden flags.
