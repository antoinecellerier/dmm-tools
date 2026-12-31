# Android Build Design

`dmm-gui` runs on Android as an experimental build: the same window, library and transports as
on a desktop, inside an Android application that reaches meters over Bluetooth and, on a phone
that can host USB, over their cables. This document is how its pieces fit and why, for a
contributor about to change the Android code. Building and installing it are in
[development.md](development.md#building-for-android-experimental), a user's setup in
[setup.md](setup.md#android-experimental), what a phone still has to answer under
[Android build](verification-backlog.md#android-build) in the backlog, and the options compared,
the crates surveyed and what the first experiment showed in the
[feasibility study](research/android-port.md).

## The pieces

| Piece | Role |
|---|---|
| `android/` | The Gradle project that packages the APK: the manifest and the activities, with btleplug's and AccessKit's Java compiled in |
| `PermissionActivity.java` | The launcher: asks for the Bluetooth permissions, then starts `MainActivity` |
| `MainActivity.java` | A `NativeActivity` that loads the library, plus the methods only Java can do |
| `crates/dmm-android` | The shared library: `android_main` sets the process up and calls `dmm_gui::run_android` |
| `crates/dmm-gui/src/lib.rs` | `run_android` and `AndroidStart`, the Android entry beside the desktop's `run` |
| `crates/dmm-gui/src/talkback.rs` | The egui plugin that passes the accessibility tree out and a screen reader's requests in |
| `transport/usb_host.rs` | `dmm-lib`'s way to the USB devices: listing them and opening one, which only the application's Java can do |
| `transport/hid_android.rs` | `dmm-lib`'s stand-in for hidapi: the cables `UsbManager` opened, driven with `nusb` |
| `scripts/android-build.sh` | Cross-compiles the library with `cargo-ndk` and runs Gradle |

`android_main` (`crates/dmm-android/src/lib.rs`) does what a desktop `main` finds already done:
it routes the log to logcat, names the settings folder, reads the application's language, starts
btleplug's Java half, gives the library its way to the USB devices, and turns the `debug.dmm.*`
system properties into an `AndroidStart`, which stands in for the command line. Then the window
runs as it does everywhere. Every call into `MainActivity` goes through `with_activity` in that
file, which attaches the calling thread and borrows the activity; `MainActivity`'s public
methods are the whole of that interface.

**A native activity, with Java beside it.** eframe supports Android through `winit`'s
`android-activity` backend, so the app is `dmm-gui` itself rather than a port to a second
toolkit, and `dmm-gui` is a library so that `crates/dmm-android` can call it. A
`NativeActivity` cannot do everything, though: listing and opening USB devices, the document
picker, the system's bars and per-app languages are Java APIs, so `MainActivity` extends it with
small methods the Rust side calls.

**Glow alone.** The desktop starts on wgpu and, when wgpu fails to start, runs the window again
on glow. winit builds one event loop per process on Android, so there is no second run there,
and the Android build of eframe carries glow only (`FIRST_RENDERER` in
`crates/dmm-gui/src/lib.rs`).

**One process, one activity.** winit's event loop is built once per process and does not end
with the activity. The manifest therefore keeps `MainActivity` alive across rotations and
resizes (`configChanges`) and single (`singleTask`), and `MainActivity.onDestroy` ends the
process when the activity finishes, or the next launch could not start. A recording not exported
goes with it, without the question a desktop asks before closing.

**Back is Esc.** winit passes Android's Back on as a browser's Back key and reports it as handled,
so the system does nothing with it itself. `App::raw_input_hook` turns its release into Esc
(`back_as_escape` in `crates/dmm-gui/src/app/top_bar.rs`), and whatever Esc closes on a desktop,
a dialog, a list or Settings, Back closes on a phone. With nothing left to close it sends the app
to the background, as Home does (`MainActivity.leave`). Android does that itself for a
launcher activity, from Android 12; `MainActivity` is not one, and left to the system Back would
finish it, which ends the process.

## USB devices

The library lists and opens USB devices through `UsbHost` (`usb_host.rs`), which `android_main`
registers with `dmm_lib::set_usb_host`. Its implementation, `Usb` in `crates/dmm-android`, calls
`MainActivity.usbCables` and `MainActivity.openUsb`: the latter asks the user where Android
wants it, opens the device and hands back a duplicate of its descriptor for Rust to own.

For a cable, `hid_android.rs` wraps that descriptor in `nusb`, takes the HID interface from the
kernel's driver, and answers the calls the bridges make of hidapi with the bytes hidraw would
give, so `cp2110.rs`, `ch9329.rs`, `ch9325.rs`, `bu86x.rs` and `open.rs` run unchanged; the `hid`
module in `transport/mod.rs` keeps one path on every platform. For a USBTMC meter, `usbtmc.rs`
wraps it the same way and claims the interface as it does on a desktop.

**hidapi's calls over `nusb`.** hidapi does not build for Android
([the study](research/android-port.md#hidapi-v26) has why), and a regular application cannot
open a USB node itself: only `UsbManager` hands it a descriptor. `nusb` is pure Rust, takes such
a descriptor, and lists no devices on Android, which is why listing is the Java side's. Standing
in for hidapi's few calls, rather than for each bridge, keeps each bridge one code path on every
platform.

**JNI stays in `crates/dmm-android`.** `UsbHost` is a trait so that `dmm-lib` takes no `jni`
dependency of its own: the JNI calls, btleplug's initialisation and the system properties live
in `crates/dmm-android`, and the library sees a list of cables and a descriptor. Bluetooth's
Android setting is a plain call too, `dmm_lib::set_short_interval_for_every_peer`, in place of
an environment variable an Android application does not have.

**The system's offer at plug-in.** A permission asked for at run time, or an offer answered for
one plug only, lasts until the device is unplugged. The manifest names the devices
(`res/xml/usb_cables.xml`, which a test in `transport/open.rs` holds to `KNOWN_TRANSPORTS` and
the registry's USBTMC meters), so Android offers the app when one is plugged in, and an offer
taken for good opens it with the permission given. A running app leaves a device just plugged in
to that offer rather than putting its own dialog over it (`usbNotAsked` in `MainActivity`).

The answer to an offer reaches the window by polling: `MainActivity.takeCableOffered`, asked by
the `watch_the_activity` thread in `crates/dmm-gui/src/lib.rs`, and acted on by
`App::connect_to_offered_cable` in `app/mod.rs`, which connects when no session runs. Android
says nothing of an offer turned down; `MainActivity.onWindowFocusChanged` infers it from the
focus coming back with the cable still not allowed, and the failed open then says why.

A cable has no serial number on Android until the user allows it, so a session there is never
tied to one (`HidApi::open_serial`). The input queue holds a fixed number of reports like
hidraw's, but holds the cable back when full instead of dropping the oldest (`QUEUED_REPORTS`).

## Bluetooth

The transport is the desktop's (`transport/ble/`), on btleplug's Android backend, which is half
Java. `android_main` initialises it on its own thread, whose class loader sees the application's
classes, so the acquisition thread later finds it ready; a failure there opens the session with
Bluetooth off rather than letting a later open panic.

**btleplug's Java from the locked crate.** `android/app/build.gradle` compiles the Java sources
of the btleplug that `Cargo.lock` holds into the APK, where btleplug's own advice is an AAR in
the project. The classes then always match the Rust that calls them, and nothing of btleplug is
copied into the repository.

**A Java activity asks the permissions.** A `NativeActivity` is handed no permission result, so
`PermissionActivity` asks before the native side starts and then starts it, granted or not; a
refusal is reported by what Bluetooth then says. Android 12 and later ask for
`BLUETOOTH_SCAN`, declared `neverForLocation`, and `BLUETOOTH_CONNECT`; older versions for the
location permission their scans need.

Android-specific behaviour in the transport sits beside the code it changes: every open forgets
the peers of earlier sessions, since Android's backend can keep one marked connected after the
radio went off (`connect` in `ble/mod.rs`), so every open scans, close to Android's limit on
scans; a scan that finds no adapter means the radio is off (`scan_error` in `ble/search.rs`);
a subscribe that is never answered is given up (`subscribe_until` in `ble/mod.rs`); and the
request for a shorter interval on the UT-D07B's link is made from the reading path
(`Ble::request_short_interval_once`).

## Screen readers

TalkBack reads the tree of names and roles the desktop's screen readers do. eframe passes that
tree on by itself only from a `GameActivity`: beside `android-native-activity` it refuses its
`accesskit` feature (`crates/dmm-gui/Cargo.toml`). So `talkback.rs`, an egui plugin, takes each
frame's tree and gives it to `accesskit_android`'s `InjectingAdapter`, which `screen_reader` in
`crates/dmm-android` makes, and a request coming back, such as a double tap, is an event of the
next frame. No tree is built until a screen reader asks for one.

**The adapter's Java is built into the APK.** Like btleplug's, it comes from the crate's source at
build time. The copy the crate embeds, and loads at run time, does not load on Android 8 and 9
([AccessKit #880](https://github.com/AccessKit/accesskit/issues/880)), and the application ended
as it started. The adapter finds its class by JNI's `FindClass`, which on a native thread does not
see the APK's: `MainActivity.attachScreenReader` calls the native side back to make it, and under
that call it does (`adapter.rs`).

**On the window's own view.** The adapter places controls from the corner of its view and egui
from the corner of the window. `MainActivity.attachScreenReader` therefore gives the decor view,
and hides the empty content view, which starts below the status bar.

**Swiping scrolls the page.** A screen reader at the last control in view asks its container for
the next page, and egui describes no container. `a11y::show_scrolling` describes Settings and each
column of the window as one. The recording's log, inside a column, is not one: a swipe would walk
through every row recorded before it reached what follows, so two fingers scroll it. A scroll bar
is hidden from the tree: it has no name, and as the last control in its container it kept the
swipe from the next page.

**Exploring by touch, past winit.** A finger exploring the screen under TalkBack arrives as hover
events, which a `NativeActivity` offers its native side first. winit 0.30 does nothing with them
but reports them handled, so the views never got them, and TalkBack could follow a swipe from
control to control but not a finger. The linker sends that report through `hover.rs`, which
corrects it, rather than the repository carrying a copy of winit. It goes once a winit release
reports them unhandled.

**A switched control says its new state.** The adapter tells TalkBack nothing when a checkbox
changes, and TalkBack said nothing
([AccessKit #861](https://github.com/AccessKit/accesskit/issues/861)). `AdapterGaps` stands before
the adapter's delegate, gives each such control its state in words, and once `talkback.rs` finds
one changed in a frame, sends the event for the one that was pressed. Both take Android 11; before
it, TalkBack goes by the press.

**On Android 8 the application tells of scrolling.** The adapter does it by a method Android 9
brought, and the first page to scroll ended the application. `scrolls.rs` takes the offsets from
the tree there, which keeps the adapter from it, and `AdapterGaps` sends the event in its place:
without one, TalkBack does not go on to the next control.

Smaller choices:

- **Text runs in text fields alone.** The adapter reports every change in a node that has text runs
  as an edit, and TalkBack read out the characters replaced each time a count went up
  ([AccessKit #844](https://github.com/AccessKit/accesskit/issues/844)).
- **No tree from a pass drawn again.** egui draws a frame twice after a change of zoom, the first
  time almost empty: controls went and came back, and one switched was not seen to change.
- **Android 7 stays unread.** Nobody has tried it there.

## Files, settings and logs

| What | Where |
|---|---|
| Settings and the themes folder | The application's internal folder (`dmm_shared::set_config_dir`) |
| Exports | `Documents/dmm-tools` on shared storage, else the app's external folder (`dmm-gui/src/lib.rs`) |
| Imports | A copy of the picked document in the cache (`MainActivity.pickFile`) |
| Log | logcat, tag `dmm`, the desktop's default filter unless `debug.dmm.log` names one |

**No save dialog.** rfd has no Android backend, so `crates/dmm-gui/src/file_dialog.rs` stands in
with the same calls: an export goes unasked where a file manager looks, under the name offered,
a theme goes to the app's own `themes` folder, and an open asks the system's document picker,
whose document has no path Rust could open, hence the copy. A caller that must not replace a
file offers a free name (`file_dialog::unused`), and the app remembers no folder there
(`App::remember_folder` in `app/import.rs`).

**The app's own language.** Android 13 and later offer, per application, the languages
`res/xml/locales_config.xml` lists. `sys_locale` cannot read that pick, so
`MainActivity.appLanguages` reads it and `android_main` passes it to
`dmm_shared::l10n::set_system_languages` before the window reads its language; a new pick
applies at the next start.

**The update check carries its CA list.** The desktop trusts the operating system's store; on
Android that is reached only through a Kotlin component Gradle would fetch, so the Android build
uses Mozilla's list (`webpki-roots`, `ROOTS` in `app/update_check.rs`). The check is the reason
for the manifest's `INTERNET` permission.

## On a phone's screen

The layout adapts to the room it has, not to the platform ("One behaviour everywhere" in
[ux-design.md](ux-design.md#design-principles)): what the phone changes is the room. The
`cfg(target_os = "android")` checks in `dmm-gui` cover what really differs:

- the Touch density as the default (`Settings::density`);
- a Full screen setting and key, in place of the window rows (`app/controls/settings_panel.rs`,
  `app/shortcuts.rs`), which `MainActivity.setFullScreen` applies;
- no saved window size (`App::track_layout` in `app/layout.rs`);
- no shortcut editor, as no attached keyboard can be told apart yet (`can_customize` in
  `app/shortcuts/help.rs`);
- text that names the phone, not a computer, and leaves out command-line advice (`host` in
  `dmm_shared::help`, the capture ask in `app/messages.rs`).

**Insets from the content rectangle.** eframe reports no safe area on Android (egui #7748), but
the activity reports the part of the window its bars and the soft keyboard leave free. winit
drops the event that says it changed, so `App::raw_input_hook` (`app/mod.rs`) reads it every
frame through `content_rect_px`, and `App::safe_insets` turns it into egui's insets, with a
margin clear of the screen's rounded corners (`MainActivity.screenCornerRadius`). The
`watch_the_activity` thread asks for a frame when the rectangle changes, as an idle window draws
none.

**Not a full-screen window.** The manifest gives `MainActivity` an ordinary theme because a
full-screen window is not resized for the soft keyboard, which would cover the field being typed
in, and `targetSdk` stays at 34 because an application targeting Android 15 draws under the
bars (`android/app/build.gradle`). Hiding the bars is the Full screen setting's job.

In `app/mod.rs`, `App::keep_the_keyboard_as_it_is` keeps the soft keyboard steady while a
change of height scrolls the focused field out of view and back, and `App::settle_after_resize`
brings the field back into view once the keyboard is up.

## Build and packaging

`scripts/android-build.sh` builds `crates/dmm-android` for `arm64-v8a` with `cargo-ndk` into the
Gradle project's `jniLibs`, then runs Gradle, which compiles the activities, btleplug's Java and
AccessKit's, and packages them with the library the manifest names (`android.app.lib_name`). The
NDK version is named in both the script and `build.gradle`. `build.gradle` takes the version name
from `cargo metadata`, as the desktop binaries print it, and the launcher icon from `assets/`.
`minSdk` is 24, btleplug's Android floor.

**Gradle around `cargo-ndk`.** The APK needs Java classes, the crates' and the activities, and
Gradle is the route btleplug and `android-activity` document; `cargo-apk` documents no way to
add them.

**A version code from the commit's time.** Android installs a package over another only when
its version code is not lower. The commit's time, in minutes, rises from one published build to
the next and is the same wherever the commit is built (`appVersionCode` in `build.gradle`).

**Built by CI, not by the hook.** The pre-commit hook builds for desktops only, so CI's `android`
job in `build-matrix.yml` is the one place the Android-only code is compiled and linted. A dev
build or a release whose APK fails goes out without it, the port being experimental. Signing
for publication is `scripts/android-sign.sh`'s
([development.md](development.md#building-for-android-experimental)).

## Why not

The [feasibility study](research/android-port.md#option-comparison) has the detail.

- hidapi on libusb, opened from the descriptor: a libusb cross-build for the NDK, and LGPL code
  in the APK.
- `rusb` with a vendored libusb: the same C build and licence, for what `nusb` does in Rust.
- A rooted, USB-only build: cabled meters only, on rooted phones, and Bluetooth still needs Java.
- `cargo-apk`: no way to add Java classes.
- `android-ble` or `blec`'s embedded classes: code loaded at run time, which a device may block,
  and Java all the same.
- Pausing acquisition in the background:
  [ruled out](future-improvements-ruled-out.md#pausing-acquisition-in-the-android-background).
