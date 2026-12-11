# Architecture

How the crates fit together and why. Each section names the files to open next; the mechanism,
edge cases and constants live in their doc comments.

## Overview

The layering is `dmm-lib` ← `dmm-shared` ← `dmm-cli`, `dmm-gui`: each crate depends only on the
ones to its left. `dmm-android`, an experimental Android build, wraps `dmm-gui` as a shared library
(`docs/development.md`, "Building for Android").

**`dmm-lib`** talks to meters. It owns the transports, the protocol families, the device registry,
detection, the acquisition loop and the session clock. It has no UI code and no opinion about
config files or export names. It stays self-contained: only `hidapi` (on Android, where it
does not build, `nusb` in its place), `thiserror`, `log`, and, behind the `bluetooth` feature,
`btleplug` with the `tokio` and `futures` its API needs, plus on Windows the `windows` crate for the
one WinRT call btleplug cannot make. No external utility crates.
Protocol internals are `pub(crate)`: consumers use `Dmm`, the registry and the shared command names.

**`dmm-shared`** holds what the two binaries must agree on and `dmm-lib` must not carry: the
settings file, durable writes, what an export holds and is called, what `--replay` opens, the help
text and which help a failure gets, the translations and the default log levels. Device, protocol and transport code stays in `dmm-lib`. Anything
one binary alone needs stays in that binary.

**`dmm-cli`** is a `clap` binary, and **`dmm-gui`** an `eframe`/`egui` one. Neither holds protocol
logic or knows a device by name, except the mock: both get their devices from the registry.

## Core concepts

- **Transport and link.** `Transport` is a link's byte I/O: a USB-HID bridge, a Bluetooth LE peer,
  or a mock. `Transport::link()` says what the meter is on (`Link::UsbCable`, `Link::Bluetooth`).
  Behaviour and user-facing wording key on the link, never on the bridge chip.
- **Protocol and delivery.** `Protocol` is one family's framing, parsing and commands. Every family
  produces the same `Measurement`. `Protocol::delivery()` says whether the meter answers requests
  (`Delivery::Polled`) or sends readings on its own (`Delivery::Streamed`).
- **Measurement.** One reading, protocol-agnostic: mode, value, unit, range, flags, and sub-values
  (`AuxValue`) for meters with more than one display. When a meter sends the parts of one reading
  in separate frames, they are not paired up: a frame without the main reading carries
  `MeasuredValue::Absent` and its part as a sub-value, so every frame keeps its own timestamp and
  wire bytes: a replay stays complete, and an export row is one frame.
- **Units.** A reading's unit is a string and its value is in the prefix the meter showed, so a
  meter auto-ranging moves one quantity from mV to V. `transform.rs` holds the grammar that splits a
  unit into base and prefix, which is how its consumers tell a range step from a new quantity.
  Scaling and alarm limits work in base units, or in the unit a scaled reading shows, which its Raw
  sub-value marks, in a file as live. Statistics accumulate in a series' first prefix and are read
  in the latest, so a step changes nothing held and they depend on the order of steps only by float
  rounding; the graph holds values in the latest prefix and re-expresses them at a step. A test
  walks every unit each family's tables can produce against the grammar.
- **Registry entry.** A `SelectableDevice`: one selectable model with its id, names, activation
  help, links, protocol factory and fingerprint. Each family keeps its entries in its `devices.rs`,
  and `DEVICES` orders them.
- **Fingerprint.** A family's part in auto-detection: the probe it sends, the families whose probes
  must go out first, and the rule that recognises its frames, built from the constants it already
  puts on the wire.
- **`Dmm`.** The handle a binary holds: a transport and a `Box<dyn Protocol>`. Every reading,
  command and name request goes through it ([Acquisition and timing](#acquisition-and-timing)).
- **`MeasurementStream`.** The acquisition loop around a `Dmm`: the sample interval and the count of
  consecutive timeouts. The CLI and the GUI share it.
- **`Clock`.** The session's time base: real, scaled (optionally with an instant pre-seed burst), or
  manual for tests.

## Data flow

Connecting, from what the user picked to an initialised meter:

```mermaid
flowchart TD
    pick["--device, settings or picker"] --> resolve["registry::resolve_selection()"]
    resolve --> named["Selection::Device"]
    resolve --> auto["Selection::Auto"]
    named --> openNamed["open_device_transport()"]
    openNamed --> radio["built-in radio"]
    openNamed --> usb["USB cables"]
    usb --> adapter["Bluetooth adapter"]
    radio --> new["Dmm::new()"]
    usb --> new
    adapter --> new
    auto --> openAny["open_transport()"]
    openAny --> anyUsb["any USB cable"]
    anyUsb --> anyPeer["any Bluetooth peer"]
    anyUsb --> detect["detect::detect_device()"]
    anyPeer --> detect
    detect --> fromdet["Dmm::from_detected()"]
    new --> init["Protocol::init()"]
    fromdet --> init
```

A named meter is opened on its own links; `auto` takes the first cable, or else any adapter or meter
in range, and detection picks the entry (see [Opening a meter](#opening-a-meter)). Either way `Dmm`
asks the meter's name first when the protocol wants it, then runs `Protocol::init`. The binaries
enter through `open_device()` and `open_auto()`, or through `open_transport()` and
`open_device_transport()` when they wrap the transport first.

Reading, from one tick to every output:

```mermaid
flowchart TD
    tick["MeasurementStream::tick()"] --> request["Dmm::request_measurement()"]
    subgraph CLI["dmm-cli read loop"]
        cliT["Transform::apply()"] --> cliS["SeriesStats"] --> cliOut["format.rs, output.rs"]
    end
    subgraph GUI["dmm-gui"]
        chan["channel from the acquisition thread"]
        subgraph ingest["Capture::ingest()"]
            guiT["Transform::apply()"] --> guiS["SeriesStats"] --> plot["the graph's points"] --> store["sample store"]
        end
        chan --> guiT
        store --> export["Export"]
        ingest --> held["held reading"] --> display["reading display"]
    end
    request --> cliT
    request --> chan
```

Three things the diagram does not show. A streaming meter's every frame is read, and the one
nearest the tick is kept. Stamping and spec data happen in one place, `Dmm::request_measurement`
([Acquisition and timing](#acquisition-and-timing)). In the GUI the display comes last: it shows
the reading `Capture::ingest` returns, after the graph and the store have taken it.

## Subsystems

### Opening a meter

`OpenOptions` carries the `--adapter` selector, whether Bluetooth may be scanned, and a stop flag.
Raising the flag calls a Bluetooth search or connect off part-way and takes down whatever link it
had started, so the GUI's Disconnect and quit don't wait out a scan or a connect. An open for a
named entry tries the cables listed in its `links` first, then falls back to the other bridges, so an
unusual cable pairing still connects. The fallback reaches only cables that relay the meter's UART
bytes. A cable that speaks its meters' protocol itself is opened only for an entry that lists it,
or last for `auto`. The same rule vets an `--adapter` link before its bridge is initialised: a
link the entry cannot be on fails with `Error::WrongCable`.

USB comes first. If nothing answers there, the radio gets a turn, provided the entry lists
Bluetooth and scanning is allowed. The caller names the peers it takes by advertised name: an entry
behind an adapter takes adapters; a meter with a built-in radio takes the peers its
`bluetooth_names` match; `auto` and `list` take all of them. So an open for one meter never lands on
another. An entry with `bluetooth_names` is looked for over Bluetooth alone, and says why it was
not found with `Error::BluetoothOnly`. `list_devices()` stays instant because it backs a GUI control;
`list_bluetooth_devices()` scans, and returns beside the peers it takes the other named devices it
heard: a meter under a name no entry lists is among them, and opens by address. An open by name
hands the same devices to a caller that asks through `OpenOptions::heard`, so one that found no
meter can offer them without a second scan. A caller can name the one device the radio's turn
opens instead (`OpenOptions::bluetooth_peer`); unlike an address given as the adapter, that leaves
the USB search in place.

For `auto`, the opener takes the first bridge that answers and `detect.rs` identifies the meter on
it. Each family exports a `Fingerprint`, and `detect.rs` is the engine that runs them. Which ones
run comes from the registry entries that list that link. On a Bluetooth peer whose advertised name
(`Transport::advertised_name()`) belongs to registry entries, only those entries' fingerprints run.
A peer's GATT profile may also read one characteristic at bring-up, whose value
(`Transport::info_characteristic()`) is the protocol's to read; a link that read one runs only the
fingerprints of the family whose profile reads it. Either way the transport reports
what the link carries and knows no model. The cascade and its failure modes are in
[detection-design.md](detection-design.md).

Code: `transport/open.rs`, the open and list functions in `lib.rs`, `protocol/registry.rs`,
`transport/ble/`, `detect.rs`.

### Remote control

There are two paths. `send_command()` sends a named button press and reads nothing back.
`choices(Setting, &Measurement)` lists the values a setting can take from where the meter sits, and
`select(Setting, id)` switches to one and confirms it from the stream. A family whose meter takes an
absolute command sends it. A family that can only press buttons goes through the cycle driver
(`protocol/cycle.rs`), which presses and reads back until the target shows. The mock does too, so a
choice list that works on it works on hardware. `choices` and `select` default to unsupported, and
the CLI and GUI hide a setting whose list has fewer than two entries.

A profile can also list what a GUI draws by data rather than by command name
(`DeviceProfile::meter_keys`): function keys that pick a function, context keys offered while they
apply to the reading, and what the model shows on a shared button where the generic word would
mislead. Each names one of the profile's commands, sent through `send_command()`.

Code: `protocol/mod.rs` (`Setting`, `Choice`, `MeterKeys`), `protocol/cycle.rs`.

### Acquisition and timing

`MeasurementStream` is the loop the CLI's `read` and `debug` and the GUI's thread share. It asks a
polled meter on absolute ticks. It reads a streaming meter continuously and keeps the frame nearest
each tick, so every frame is read, and stamped, as it arrives. It also spots a link that hands a
streaming meter's readings over two at a time, and passes on the link's own notice about it
(`Transport::late_readings`) for the binary to show. Each binary owns its own stop signal and hands
it to the stream, which cuts its wait short on it. A caller with work between readings, such as a
command to send, also hands over a wake signal: the wait then ends without a reading, and the next
tick stays on the schedule.

`Dmm::request_measurement` stamps every reading with the session `Clock` and its `wall_time`, and
attaches the spec data. Stamping in one place means the statistics, the graph, the recording and
the exports follow the clock without knowing it exists. Each reading carries both times, and each
output uses one: the graph's time axis, the integral and a replay file's offsets measure session
time, while CSV and JSON rows, file names and a replay's `# recorded:` line carry wall time. A CSV
or JSON import rebuilds session time from the gaps between its rows' wall times, a clock set back
adding none, and a replay import from its offsets. Hardware timeouts, settle delays and bring-up
sleeps stay on real time: they pace physical USB.

Before a read, a command or a switch that must see the meter as it is now, `Dmm` drops what the
meter sent that nobody read (`Protocol::discard_input()`). A streaming meter queues frames the whole
time it goes unread: a pause, a reconnect, detection. A polled meter queues only a reply that came
after its request timed out.

Code: `stream.rs`, `clock.rs`, `Dmm` in `lib.rs`, `discard_queued()` in `protocol/framing.rs`.

### Replay and mock

A `Replay` is a recorded session opened as a device. It plays each payload back through the
family's own `Protocol::parse_payload`, as a streaming meter would send it, so a replayed reading
decodes exactly as the live one did. Read-only calls delegate to the family's protocol, and commands
are refused. The clock's wall origin is pinned to the recording's time and each reading keeps the
session time it was recorded at, so exports of a replay carry the recording's own timestamps. Past
the last payload the session has ended (`Protocol::ended`, `StreamEvent::Ended`). The line writers
live beside the parser, so a recorder cannot drift from it, and one `dmm_shared::replay::Writer`
puts a file together for both binaries.

`MockProtocol` is the hardware-free meter the GUI, the CLI demos and the screenshots run against. It
reaches its settings through the same cycle driver as the button-cycling families, and takes which
flags each mode reacts to from the UT61+ driver's own rule. A simulated meter wraps the family's
unchanged driver around an in-memory transport that streams the family's own packets and takes the
key frames the driver writes. `mock::open_simulated` opens either by its registry entry.

Code: `replay.rs`, `mock/`.

### Exports and settings

`dmm-shared` holds the cells and lines of each export format, one reader per format, and the default
file name that the GUI's Export… and `dmm-cli read -o` given no file name both use. Each binary
assembles a CSV or JSON file from them, the CLI a reading at a time as it streams and the GUI from
its whole buffer; a replay file goes through one shared writer. So the two binaries write the same
files, and a field added to a reading reaches both at once. The settings file is shared the same way
(see **One settings type for both binaries**).

Code: `crates/dmm-shared/src/lib.rs`, `export/`, `replay.rs`.

### Translation

Each binary builds a `Localizer` from the Fluent files compiled into it: the GUI holds it in its app
state and replaces it on a language switch, and the CLI sets one for the whole run. Text is
translated where it is shown: exports, settings and logs stay English, and so do the library's
strings, which the apps look up by kind and English text in `lib.ftl` and `lib-specs.ftl`, generated
from the library, as they draw them (see [localization-design.md](localization-design.md)). Library
errors are worded by variant from `lib-errors.ftl`. A connection notice keeps the failure and is
worded on every frame, so it follows a language switch; a toast is worded when it is raised and
keeps its language. clap has no translation hook, so
each binary walks its command tree at start-up and swaps each command's and option's help for its
message in `cli-help.ftl` or `gui-help.ftl`, generated from the doc comments; the GUI chooses its
language before parsing, as its window will. clap's own words around that help (headings,
defaults, its built-in flags) and its command-line errors are worded in `dmm-shared`, from
`shared.ftl`, alike in both binaries; only the shell completion scripts stay English. A message a
language lacks falls back to English alone, and `LC_ALL=C` means English unless `--lang` or the
saved Language setting names another.

Code: `crates/dmm-shared/src/l10n/`, `i18n/`.

### CLI

One module per subcommand under `cmd/`, except `capture`, which has a module of its own,
`capture/`. All of them open the meter through `open.rs`. `read` formats
each reading (`format.rs`) and writes it where the run says (`output.rs`). `capture` is the guided
run that walks a meter through its protocol's steps and writes a YAML report with the raw bytes; its
design is in [capture-design.md](capture-design.md). User-facing behaviour is in
[cli-reference.md](cli-reference.md).

### GUI

Device I/O runs on a background `std::thread`. Three `mpsc` channels connect it to the UI: messages
out (readings, connection events), `ThreadControl` in (pause, sample interval), and remote commands
in. The UI stops the thread by dropping its sender. Pause halts acquisition in the thread; it is not
a display freeze. Global keys on Wayland talk to the desktop portal over D-Bus from a thread of
their own (`serve` in `app/shortcuts/global_keys/portal.rs`), so the window never waits for the bus.

`App` is declared once in `app/mod.rs`. Every module under `app/` adds `impl App` methods to it, so
no panel owns state of its own. Each reading goes through `Capture::ingest()`, then the reading
display.

The graph draws in two tiers (see **Graph two-tier rendering** below). Behind the graph's points,
the full readings live in one sample store (`Recording`); a recording is a slice of it. Markers are
kept apart from the graph and the store, pinned to a reading: the graph restarts on a mode change
while a recording carries on, so neither outlives the other.

The daily update check is the only network access in the workspace. It runs only in published
builds, and sits behind the default `update-check` feature: without it no HTTP or TLS crate is
built in. User-facing behaviour is in [gui-reference.md](gui-reference.md).

Code: `app/connection.rs` and `app/messages.rs` (thread and channel), `app/capture.rs`,
`recording.rs`, `markers.rs`, `graph/`, `app/update_check.rs`.

## Design decisions

**Sync, not async.** A session drives one meter over a slow, byte-paced link, and blocking calls
keep the stack simple. Bluetooth's async stack is kept inside its transport (see below).

**Direct hidapi, no `cp211x_uart`.** That crate has been unmaintained since 2017, and the CP2110
layer we need is small.

**hidapi's hidraw backend on Linux.** It talks through the kernel's HID driver instead of detaching
it, and the udev rule in [setup.md](setup.md) grants access to the `/dev/hidraw` node.

**Traits at the two seams.** `Transport` lets tests run on `MockTransport` without hardware.
`Protocol` is object-safe and `Send`, so `Dmm` dispatches through `Box<dyn Protocol>` and no caller
knows the family at compile time.

**The registry is the only device list.** Names, aliases, activation help, links, manual URLs and
protocol factories live in `SelectableDevice` entries beside each family's code. The binaries
consume the registry and match on no family, so a new device needs no app code. An entry is one
meter the tool can open and tell apart; the same meter sold under another brand's name is a
`SoldAs` on it, a row of its own under that brand in the device lists that opens the entry, so
each brand lists the names on its own meters. A session calls its meter by the row it was picked
by, the one whose tables decode it (`registry::connected_listing`).

**One settings type for both binaries.** `SharedSettings` is one Rust type: the GUI flattens it into
its own `Settings`, so the file stays flat, and the CLI reads the same file into it and ignores the
GUI's fields. Renaming or retyping a shared field breaks both builds at once, rather than one
binary silently losing the setting.

**Per-model tables.** Where a family's models share one driver, what differs sits in one per-model
place: a static table (`ModelTable`) where it is only data, a trait (`Vc8x0Model`) where it carries
code. A model is that one table or implementation plus its spec tables.

**No parser combinators.** Frames are short and positional, so direct indexing reads more clearly
than `nom`, and `dmm-lib` stays within its dependency rule.

**Static strings in readings.** `mode`, `unit` and `range_label` are `Cow<'static, str>`: a live
reading borrows table data and allocates nothing for them.

**Static spec data.** Resolution, accuracy and per-mode notes are `&'static` tables in each family,
transcribed from the manuals. `Protocol::spec_info` takes the whole reading, so a family can pick
the table by more than mode and range.

**Derived series model.** A frame is named series (`Main` and each sub-value); a derived series is a
(label, unit, op) triple over them, and a re-expression replaces `Main`, keeping the meter's value
as `Raw`. Transforms run at one point per binary, before any fan-out, so every output agrees.

**Name the target, confirm from the stream.** `select()` never trusts a press: only the meter's
reading confirms it. An undrivable setting fails before any I/O, an unperformed switch after it;
both are configuration errors, so the GUI reports them and keeps streaming.

**Session clock.** One `Clock` is shared by `Dmm`, the mock's waveform and the pacing loop. So a
scaled, pre-seeded or manual session stays consistent with its own timestamps, and screenshots and
tests need not wait.

**Readings start at once.** An open never waits to tidy the first seconds of the stream. A link
still settling may bunch its first few readings, which costs a user less than a slower connect.

**Unrecognised data asks for a report, once.** Data outside a parser's spec goes through
`report_unknown()`, which keeps its first call of the process (`first_unrecognised()`) and logs it;
later calls log at DEBUG. Each binary asks for the report once, in its own terms: dmm-cli with the
command whose output to attach, dmm-gui with a toast pointing at Help & Feedback, since a desktop
user never sees the log. A meter parked on an unknown value would otherwise repeat it every frame.

**Bluetooth runs only inside its own calls.** Behind the default-on `bluetooth` feature, the
transport runs each `btleplug` call in `block_on` on the caller's thread: no thread, no channel, as
with HID. So the stream reads streaming meters continuously, and `Dmm` drops what queued unread.

**One login reaches into its family.** Transports use no protocol family's code, except a GATT
profile whose bring-up is a login: it builds its family's packets, and `BluetoothIssue` carries its
refusals. A second login would make that exchange data the profile carries.

**Graph two-tier rendering.** The minimap keeps an incremental min/max level in session-time
buckets, so its cost follows its width rather than the history. The main plot and every per-frame
helper work on the visible slice only, so frame cost does not grow with the session.

**Bounded buffers.** The graph's points, the sample store and a recording share one user-set bound
(`max_samples`). The GUI's measurement channel is an unbounded `mpsc`, which is safe because the UI
drains it every frame, and `App::logic` drains it while the window is hidden and draws no frames.

## Module map

Protocol families are in [protocol.md](protocol.md); each family's internals are its `mod.rs` docs.

### dmm-lib

| Module | Responsibility |
|---|---|
| `lib.rs` | `Dmm`, the public open and list functions, `OpenOptions` |
| `transport/mod.rs` | `Transport`, `Link`, `Box<dyn Transport>` delegation, `MockTransport` |
| `transport/open.rs` | Which link an open goes through: `KNOWN_TRANSPORTS`, cable order, Bluetooth fallback |
| `transport/cp2110.rs` | CP2110 bridge: open, UART setup, interrupt reports |
| `transport/ch9329.rs` | CH9329 bridge |
| `transport/ch9325.rs` | CH9325 bridge, with its baud probing |
| `transport/bu86x.rs` | BU-86X cable, which speaks its meters' protocol itself |
| `transport/ble/mod.rs` | Bluetooth LE transport: connect, pick a profile, run its bring-up, subscribe |
| `transport/ble/search.rs` | Finding a peer by name or address |
| `transport/ble/profile.rs` | GATT profiles and picking one from a peer's services |
| `transport/ble/{issc,fff0,eevblog121gw,brymen,owon}.rs` | One GATT profile each |
| `transport/ble/winrt.rs` | The one WinRT connection-parameter call btleplug cannot keep |
| `transport/ble_disabled.rs` | Stand-in when the `bluetooth` feature is off |
| `transport/hid_android.rs` | Stand-in for hidapi on Android: the cables the application's `UsbManager` opens, over `nusb` |
| `transport/hid_wire.rs` | How a HID report in hidapi's form goes over plain USB transfers |
| `protocol/mod.rs` | `Protocol`, `Delivery`, `DeviceProfile`, `Setting`/`Choice`, `MeterKeys`, `Fingerprint` |
| `protocol/registry.rs` | `SelectableDevice`, `DEVICES`, device lookup |
| `protocol/<family>/` | One family each: see [protocol.md](protocol.md) and its `mod.rs` |
| `protocol/framing.rs` | The shared read loop and the frame shapes several families send |
| `protocol/cycle.rs` | Reaching a mode, range or flag by pressing a button and reading back |
| `protocol/unrecognised.rs` | `report_unknown()` and the first report it keeps, once per process |
| `protocol/capture_step.rs` | `CaptureStep` and `Need`: what a capture step asks the user to set up |
| `protocol/expect.rs` | `Expect`: what a correct reading looks like after a capture step |
| `protocol/steps.rs` | The gate capture steps every family starts with |
| `detect.rs` | The detection engine behind `auto` |
| `measurement.rs` | `Measurement`, `MeasuredValue`, `AuxValue` |
| `flags.rs` | `StatusFlags` |
| `specs.rs` | Spec metadata types |
| `transform.rs` | `Transform`: software scale, offset and unit over the main reading; the unit grammar |
| `stats.rs` | `RunningStats`, `Integrator`, `SeriesStats` |
| `alarm.rs` | `Alarm`, `Limits`: threshold alarms on the main reading |
| `stream.rs` | `MeasurementStream` |
| `clock.rs` | `Clock` |
| `text.rs` | The library's words by kind, for apps that translate them |
| `replay.rs` | `Replay`: the file format, its reader and writer, playback |
| `mock/` | `MockProtocol`, its scenarios and button state, its registry entry |
| `error.rs`, `error/` | `Error` and `ErrorKind`; `Unsupported` and `Rejected`, the reasons a refused command gives; `BluetoothIssue`, why the Bluetooth stack could not do what was asked; `WrongMeter`, why the meter on the link is not one the chosen entry reads |

### dmm-shared

| Module | Responsibility |
|---|---|
| `lib.rs` | `SharedSettings`, `config_path()`, `write_atomic()`; `load_raw()` and `save_raw()`, the whole file for `dmm-cli config` |
| `session.rs` | `resolve_device`: the meter `--device` and the settings file name |
| `export/mod.rs` | The default file name and the JSON both binaries write |
| `export/csv_layout.rs` | `CsvLayout`: the CSV header and row cells |
| `export/read.rs` | Reading an export back |
| `export/read_error.rs` | Why an export or a recording's header did not read |
| `replay.rs` | What `--replay` opens |
| `wall_time.rs` | A reading's wall time as both binaries show it in local time, write it and read it back |
| `help.rs` | Help and version text both binaries print; `Diagnosis`, which help a failed open or command gets |
| `reopen.rs` | What a lost link may come back on |
| `input.rs` | Why a typed number was refused, worded once for both binaries |
| `l10n/` | `Localizer`, the `tr!` macro, which language to speak, the pseudo-locale, the library-text lookup and the generator of `lib.ftl` and `lib-specs.ftl`, the `--help` walker, clap's help layout and command-line errors in the user's language |
| `logging.rs` | The logger both binaries install |

### dmm-cli

| Module | Responsibility |
|---|---|
| `main.rs` | Resolves the device, dispatches the subcommand, prints a refusal or the help for a failed run; the only place a run exits |
| `cli.rs` | The clap types, value parsers and runtime help text |
| `l10n.rs` | The CLI's message catalogs and the language it speaks |
| `cmd/` | One module per subcommand, and the Ctrl+C flag |
| `open.rs` | Opening the meter a command runs against, and the setup help |
| `choice.rs` | Reading the choice `set` was given |
| `format.rs` | What a run writes per reading |
| `output.rs` | Where a run writes it |
| `capture/` | The guided capture run (steps, watch, drive, plan, report, recording, the closing detection check) and `triage` of a capture report |
| `test_fixtures.rs` | Test helpers shared across modules |

### dmm-gui

| Module | Responsibility |
|---|---|
| `lib.rs` | Parses the command line, builds the first localizer, opens the window; `main.rs` only calls it |
| `file_dialog.rs` | The system's open and save dialogs, with a stand-in on Android |
| `app/mod.rs` | `App`, `ConnectionState`, the per-frame `ui` |
| `app/connection.rs` | The acquisition thread and its channel types |
| `app/messages.rs` | The UI side of the channel: connect, disconnect, drain |
| `app/task.rs` | One-shot work off the UI thread: file dialogs, import and export file reads and writes, the theme and font checks, the update check |
| `app/connection_issue.rs` | Why there is nothing to read, as text |
| `app/capture.rs` | The reading pipeline and the stores it fills |
| `app/plot_input.rs` | What the graph plots from one reading |
| `app/held_reading.rs` | Keeping a split reading whole on screen |
| `app/top_bar.rs` | The top bar |
| `app/toast.rs` | The status toasts and their stack |
| `app/controls/` | The settings panel and its rows, the Device list, the layout editor, the colour rows with Save as theme, and the remote-command buttons with what a press of one sends |
| `app/layout.rs` | The panels, the columns that stack them and the big meter toggle |
| `app/meter_fit.rs` | Big-meter sizing arithmetic |
| `app/stats_panel.rs` | The statistics panel |
| `app/recording_panel.rs` | The Record / Export / Discard row and the sample log |
| `app/marker_list.rs` | Placing markers and the recording log |
| `app/export.rs` | Export… |
| `app/import.rs` | Import… |
| `app/transform_ui.rs` | The **Scale** row |
| `app/alarm.rs` | The **Alarm** chip and row, the alarm behind them and the markers it places |
| `app/shortcuts.rs` | The default key bindings, the keymap built from them and the saved keys, and the handler that walks it |
| `app/shortcuts/help.rs` | The keyboard and mouse help modal |
| `app/shortcuts/editor.rs` | The editor the help modal swaps to: the keys as chips, and the press that sets one |
| `app/shortcuts/global_keys.rs` | Global keys as the system holds them; one backend per system in `global_keys/` |
| `app/shortcuts/key_layout.rs` | The keyboard layout keys are labelled from; one backend per system in `key_layout/`, Windows' in `global_keys/hotkey.rs` |
| `app/whats_new.rs` | The release-notes viewport |
| `app/update_check.rs` | The daily update check |
| `app/appearance.rs` | Fonts, theme, zoom, window commands; reading the themes folder |
| `app/language.rs` | The language the window speaks, the Settings **Language** switch and what follows it |
| `app/system_fonts.rs` | System fonts for the characters the bundled fonts lack |
| `app/test_support.rs` | Test helpers shared across modules |
| `graph/` | The graph's points, the main plot (`egui_plot`) with a right Y axis per sub-value unit, the painted minimap and histogram |
| `display/` | The reading in its three sizes |
| `listbox.rs` | The keyboard-driven choice list the readout selectors, the language and Device lists and the menus share |
| `recording.rs` | The sample store and its CSV, JSON and replay rendering |
| `markers.rs` | The markers on readings |
| `settings.rs` | Persisted settings and colour presets |
| `specs.rs` | Specification rendering |
| `theme/` | The palette: preset colour tables (`presets.rs`), named themes and the themes folder (`named.rs`), linked colours (`links.rs`) |
| `a11y.rs` | AccessKit helpers |
| `changelog.rs` | The embedded changelog |
| `l10n.rs` | The resources dmm-gui shows, the localizers built from them, and key names in the window's language |
| `desktop_entry.rs` | The Linux desktop entry dmm-gui installs for itself |
