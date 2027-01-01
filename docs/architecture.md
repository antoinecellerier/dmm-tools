# Architecture

How the crates fit together and why. Each section names the files to open next; the mechanism,
edge cases and constants live in their doc comments.

## Overview

The layering is `dmm-lib` ← `dmm-shared` ← `dmm-cli`, `dmm-gui`: each crate depends only on the
ones to its left. `dmm-android`, an experimental Android build, wraps `dmm-gui` as a shared library
(`docs/development.md`, "Building for Android").

**`dmm-lib`** talks to meters. It owns the transports, the protocol families, the device registry,
detection, the acquisition loop and the session clock. It has no UI code and no opinion about
config files or export names. It stays self-contained: the USB and Bluetooth crates its transports
need, `thiserror` and `log`, and no external utility crates; `crates/dmm-lib/Cargo.toml` lists
them, with why each optional or per-platform one is there. Protocol internals are `pub(crate)`:
consumers use `Dmm`, the registry and the shared command names (`protocol/command.rs`).

**`dmm-shared`** holds what the two binaries must agree on and `dmm-lib` must not carry: the
settings file, durable writes, what an export holds and is called, what `--replay` opens, the help
text and which help a failure gets, the translations and the default log levels. Device, protocol
and transport code stays in `dmm-lib`. Anything one binary alone needs stays in that binary.

**`dmm-cli`** is a `clap` binary, and **`dmm-gui`** an `eframe`/`egui` one. Neither holds protocol
logic or knows a device by name, except the mock: both get their devices from the registry.

**`dmm-layout`** stands apart: a layout engine with no dependencies, that knows of neither meters
nor egui. [layout-design.md](layout-design.md) has its concepts.

## Core concepts

- **Transport and link.** `Transport` is a link's byte I/O: a USB-HID bridge, a USBTMC device, a
  Bluetooth LE peer, or a mock. `Transport::link()` says what the meter is on (`Link::UsbCable`,
  `Link::Bluetooth`). Behaviour and user-facing wording key on the link, never on the bridge chip.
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
  unit into base and prefix. Scaling and alarms (`alarm.rs`) work in base units, so a range step
  cannot move them, and statistics (`SeriesStats`) and the graph (`graph/ingest.rs` in `dmm-gui`)
  carry on across a step and start again on a new quantity. A test walks every unit each family's
  tables can produce against the grammar.
- **Registry entry.** A `SelectableDevice`: one selectable model with its id, names, activation
  help, links, protocol factory and fingerprint. Each family keeps its entries in its `devices.rs`,
  and `DEVICES` orders them. A `Listing` is one row of the device lists: an entry under its maker's
  name, or under a name another brand sells it as (`SoldAs`); either opens the entry.
- **Fingerprint.** A family's part in auto-detection: the probe it sends, the families whose probes
  must go out first, and the rule that recognises its frames, built from the constants it already
  puts on the wire.
- **`Dmm`.** The handle a binary holds: a transport and a `Box<dyn Protocol>`. Every reading,
  command and name request goes through it ([Acquisition and timing](#acquisition-and-timing)).
- **`MeasurementStream`.** The acquisition loop around a `Dmm`: the sample interval and the count of
  consecutive timeouts. The CLI and the GUI share it.
- **`Clock`.** The session's time base: real, scaled (optionally with an instant pre-seed burst), or
  manual, for tests and for converting a replay without waiting.

## Data flow

Connecting, from what the user picked to an initialised meter:

```mermaid
flowchart TD
    pick["--device, settings or picker"] --> resolve["resolved to a Selection (dmm_shared::session at start-up, protocol::registry for the picker)"]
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

In the GUI the display comes last: it shows the reading `Capture::ingest` returns, after the graph
and the store have taken it. How a tick paces the meter, and where a reading is stamped and given
its spec data, are in [Acquisition and timing](#acquisition-and-timing).

## Subsystems

### Opening a meter

`OpenOptions` carries what a caller asks of an open besides the meter: the `--adapter` selector,
whether Bluetooth may be scanned, the device the radio's turn opens, where to leave the devices a
scan heard, and a stop flag. Raising the flag calls a Bluetooth search or connect off part-way, so
the GUI's Disconnect and quit never wait one out. An open for a named entry tries the cables its
`links` list first, then the other cables that relay the meter's UART bytes, so an unusual pairing
still connects; a cable that speaks its meters' protocol itself carries no other meter. A link
`--adapter` names that the entry cannot be on fails with `Error::WrongCable` before anything is
sent on it.

USB comes first: the HID cables, then a USBTMC device on its own interface (claimed through
`nusb`, detaching the kernel `usbtmc` driver on Linux; on Android the application opens the
device in Java and hands the library its descriptor, through `transport/usb_host.rs`; Windows
needs WinUSB on the interface; macOS needs no driver, though no USBTMC meter has run there
yet). If nothing answers there, the radio gets a turn, provided the entry lists
Bluetooth and scanning is allowed. The caller names the peers it takes by advertised name, so an
open for one meter never lands on another, and a meter with the radio built in and no other link
is looked for over Bluetooth alone (`Error::BluetoothOnly` says why it was not found).
`list_devices()` is USB only and instant, because it backs a GUI control;
`list_bluetooth_devices()` scans, and also lists the
named devices it heard that no entry takes, which is where a meter under an unexpected name shows.
Once nothing was found, `list_unsupported_instruments()` names the USBTMC instruments no entry
takes, for their owners to report.

For `auto`, the opener takes the first bridge that answers, and `detect.rs`, the engine every
family's `Fingerprint` plugs into, runs the fingerprints of the registry entries that list that
link. The transport reports what the link carries, such as a peer's advertised name or a
characteristic its GATT profile read at bring-up, and knows no model. How those narrow the
fingerprints, the cascade and its failure modes are in [detection-design.md](detection-design.md).

Code: `transport/open.rs`, `transport/usbtmc.rs`, the open and list functions in `lib.rs`,
`protocol/registry.rs`, `transport/ble/`, `detect.rs`.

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

Code: `protocol/mod.rs` (`Setting`, `Choice`, `MeterKeys`), `protocol/command.rs`,
`protocol/cycle.rs`.

### Acquisition and timing

`MeasurementStream` is the loop the CLI's `read` and `debug` and the GUI's thread share. It asks a
polled meter on absolute ticks, and reads a streaming meter continuously, keeping the frame nearest
each tick, so every frame is read, and stamped, as it arrives. Each binary hands it its own stop
signal, and a caller with work between readings a wake signal; how the wait honours them, and the
notice a link gives when it hands readings over two at a time, are in `stream.rs`.

`Dmm::request_measurement` stamps every reading with the session `Clock` and its `wall_time`, and
attaches the spec data. Stamping in one place means the statistics, the graph, the recording and
the exports follow the clock without knowing it exists. Each reading carries both times, and each
output uses one: the graph's time axis, the integral and a replay file's offsets measure session
time, while CSV and JSON rows, file names and a replay's `# recorded:` line carry wall time. An
import rebuilds session time from a replay's offsets, or from the wall times of a CSV or JSON
file's rows (`export/read.rs` in `dmm-shared`). Hardware timeouts, settle delays and bring-up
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
puts a file together for both binaries. A polled family whose query changes over time records that
query in the optional `# query:` header, and a capture report or golden fixture keeps it beside
each sample as `query`; the replay and the report's re-reading (`dmm-cli triage`) pass it to
`Protocol::parse_recorded` so an older recording keeps decoding after the live poll changes. A file
or sample without it reads as answering today's poll. A family whose payloads are text
(`Protocol::text_payloads`, the opendm40 DM40) has its samples written as what the meter
sent: a replay line `<ms> | …` with only its line breaks, carriage returns and backslashes
escaped, and a report or fixture `raw_text` as a YAML literal block only `|` and `|-` can
end; any other family writes hex (`<ms> HH HH …`, `raw_hex`), and so does a text family
for the one reply that a line or a block cannot hold. Every reader takes either form.

`MockProtocol` is the hardware-free meter the GUI, the CLI demos and the screenshots run against. It
reuses the tables and rules of the driver it imitates rather than copying them, so it cannot drift
from that driver, and reaches its settings through the same cycle driver as the button-cycling
families. A simulated meter, in its family's `sim.rs`, wraps the family's unchanged driver around an
in-memory transport that streams the family's own packets and takes the key frames the driver
writes. `mock::open_simulated` opens either by its registry entry.

Code: `replay.rs`, `mock/`, a family's `sim.rs`.

### Exports and settings

`dmm-shared` holds the cells and lines of each export format, one reader per format, and the default
file name that the GUI's Export… and `dmm-cli read -o` given no file name both use. Each binary
assembles a CSV or JSON file from them, the CLI a reading at a time as it streams and the GUI from
its whole buffer, and a replay file through the shared writer ([Replay and mock](#replay-and-mock)).
So the two binaries write the same files, and a field added to a reading reaches both at once. The
settings file is shared the same way (see **One settings type for both binaries**).

Code: `crates/dmm-shared/src/lib.rs`, `export/`, `replay.rs`.

### Translation

Each binary builds a `Localizer` from the Fluent files compiled into it: the GUI holds it in its app
state and replaces it on a language switch, and the CLI sets one for the whole run. Text is
translated where it is shown: exports, settings and logs stay English, and so do the library's
strings, which the apps look up by kind and English text in the generated `lib.ftl` and
`lib-specs.ftl` as they draw them. clap has no translation hook, so each binary swaps its command
tree's help at start-up for messages generated from its doc comments (`cli-help.ftl`,
`gui-help.ftl`), and `dmm-shared` words clap's own text and its command-line errors alike in both.
What is translated, the fallback to English and how the language is chosen are in
[localization-design.md](localization-design.md).

Code: `crates/dmm-shared/src/l10n/`, `i18n/`.

### CLI

The subcommands live under `cmd/`, one module each, with `get` and `set` sharing `settings.rs`;
`capture` and `triage` live in `capture/`, and `completions` is answered in `main.rs`. Those that
talk to a meter open it through `open.rs`. `read` formats each reading (`format.rs`) and writes it
where the run says (`output.rs`). `capture` is the guided run that walks a meter through its
protocol's steps and writes a YAML report with the raw bytes; its design is in
[capture-design.md](capture-design.md). User-facing behaviour is in
[cli-reference.md](cli-reference.md).

### GUI

Device I/O runs on a background `std::thread`. Three `mpsc` channels connect it to the UI: messages
out (readings, connection events), `ThreadControl` in (pause, sample interval), and remote commands
in. The UI stops the thread by raising its stop flag, which the pacing sleep and an open in progress
see, and dropping its control sender (`Worker` in `app/connection/mod.rs`). Pause halts acquisition
in the thread; it is not a display freeze. Global keys on Wayland talk to the desktop portal over
D-Bus from a thread of their own (`app/shortcuts/global_keys/portal.rs`), so the window never waits
for the bus.

`App` is declared once in `app/mod.rs`. The panels under `app/` add `impl App` methods to it rather
than owning state of their own; the reading pipeline is a type of its own, `Capture`
(`app/capture.rs`), which `App` holds.

The graph draws in two tiers (see **Graph two-tier rendering** below). Behind the graph's points,
the full readings live in one sample store (`Recording`); a recording is a slice of it. Markers are
kept apart from the graph and the store, pinned to a reading: the graph restarts on a mode change
while a recording carries on, so neither outlives the other.

The daily update check is the only network access in the workspace. It runs only in published
builds, and sits behind the default `update-check` feature: without it no HTTP or TLS crate is
built in. User-facing behaviour is in [gui-reference.md](gui-reference.md).

Code: `app/connection/` (thread and channel), `app/session.rs`, `app/capture.rs`,
`recording.rs`, `markers.rs`, `graph/`, `app/update_check.rs`.

## Design decisions

**Sync, not async.** A session drives one meter over a slow, byte-paced link, and blocking calls
keep the stack simple. Bluetooth's async stack is kept inside its transport (see **Bluetooth runs
only inside its own calls**).

**Direct hidapi, no `cp211x_uart`.** That crate has been unmaintained since 2017, and the CP2110
layer we need is small.

**hidapi's hidraw backend on Linux.** It talks through the kernel's HID driver instead of detaching
it, and the udev rule in [setup.md](setup.md) grants access to the `/dev/hidraw` node.

**Traits at the two seams.** `Transport` lets tests run on `MockTransport` without hardware.
`Protocol` is object-safe and `Send`, so `Dmm` dispatches through `Box<dyn Protocol>` and no caller
knows the family at compile time.

**The registry is the only device list.** Every model's names, links, help, manual URL and protocol
factory live in its `SelectableDevice` entry beside the family's code, and the binaries match on no
family, so a new device needs no app code. An entry is one meter the tool can open and tell apart:
the same meter under another brand's name is a `SoldAs` row that opens the entry, not an entry of
its own, so each brand lists the names on its own meters.

**One settings type for both binaries.** The GUI flattens `SharedSettings` into its own `Settings`,
so the file stays flat, and the CLI reads the same file into it, ignoring the GUI's fields.
Renaming or retyping a shared field breaks both builds at once, rather than one binary silently
losing the setting.

**Per-model tables.** Where a family's models share one driver, what differs sits in one per-model
place: a static table where it is only data (`ModelTable`, in `protocol/ut61eplus/tables/`), a
trait where it carries code (`Vc8x0Model`, in `protocol/vc8x0/`). A model is that one place plus
its spec tables.

**No parser combinators.** Frames are short and positional, so direct indexing reads more clearly
than `nom`, and `dmm-lib` stays within its dependency rule.

**Static strings in readings.** `mode`, `unit` and `range_label` are `Cow<'static, str>`: a live
reading borrows table data and allocates nothing for them.

**Static spec data.** Resolution, accuracy and per-mode notes are `&'static` tables in each family,
transcribed from the manuals. `Protocol::spec_info` takes the whole reading, so a family can pick
the table by more than mode and range.

**Derived series model.** A frame is named series (`Main` and each sub-value). A `Transform` (an
`Op` and an optional unit) re-expresses `Main`, keeping the meter's value as `Raw`; an op that makes
a new quantity would append a sub-value instead. Transforms run at one point per binary, before any
fan-out, so every output agrees.

**Name the target, confirm from the stream.** `select()` never trusts a press: only the meter's
reading confirms it. An undrivable setting fails before any I/O, an unperformed switch after it;
both are configuration errors, so the GUI reports them and keeps streaming.

**Session clock.** One `Clock` is shared by `Dmm`, the mock's waveform and the pacing loop. So a
scaled, pre-seeded or manual session stays consistent with its own timestamps, and screenshots and
tests need not wait.

**Readings start at once.** An open never waits to tidy the first seconds of the stream. A link
still settling may bunch its first few readings, which costs a user less than a slower connect.

**Unrecognised data asks for a report, once.** Data outside a parser's spec goes through
`report_unknown()` (`protocol/unrecognised.rs`), which keeps the first report of the process for
each binary to ask about in its own terms, since a desktop user never sees the log. A meter parked
on an unknown value would otherwise repeat it every frame.

**Bluetooth runs only inside its own calls.** Behind the default-on `bluetooth` feature, the
transport runs each `btleplug` call in `block_on` on the caller's thread: no thread, no channel, as
with HID. So the stream reads streaming meters continuously, and `Dmm` drops what queued unread.

**One login reaches into its family.** Transports use no protocol family's code, except a GATT
profile whose bring-up is a login (`transport/ble/brymen.rs`): it builds its family's packets, and
`BluetoothIssue` carries its refusals. A second login would make that exchange data the profile
carries.

**Graph two-tier rendering.** The minimap keeps an incremental min/max level in session-time
buckets, so its cost follows its width rather than the history. The main plot and every per-frame
helper work on the visible slice only, so frame cost does not grow with the session. The slice can be
the whole session, as after an import, so the plot keeps its lines between frames and works them out
again only when a reading comes or the view moves (`graph/traces.rs`).

**Bounded buffers.** The graph's points, the sample store and a recording share one user-set bound
(`max_samples`). The GUI's measurement channel is unbounded because the UI drains it every frame,
and while a desktop window is hidden; on Android nothing drains it while the app has no window
([future-improvements](future-improvements.md#readings-while-the-android-app-is-in-the-background)).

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
| `transport/usbtmc.rs` | USBTMC host transport over `nusb`; on Android through the descriptor the application opens |
| `transport/usb_host.rs` | On Android, the application's side of USB: listing devices and opening one, which only its Java code can do |
| `transport/ble/mod.rs` | Bluetooth LE transport: connect, pick a profile, run its bring-up, subscribe |
| `transport/ble/search.rs` | Finding a peer by name or address |
| `transport/ble/profile.rs` | GATT profiles and picking one from a peer's services |
| `transport/ble/{issc,fff0,eevblog121gw,brymen,owon,opendm40}.rs` | One GATT profile each |
| `transport/ble/winrt.rs` | The one WinRT connection-parameter call btleplug cannot keep |
| `transport/ble_disabled.rs` | Stand-in when the `bluetooth` feature is off |
| `transport/hid_android.rs` | Stand-in for hidapi on Android: the cables the application's `UsbManager` opens, over `nusb` |
| `transport/hid_wire.rs` | How a HID report in hidapi's form goes over plain USB transfers |
| `protocol/mod.rs` | `Protocol`, `Delivery`, `DeviceProfile`, `Setting`/`Choice`, `MeterKeys`, `Fingerprint` |
| `protocol/registry.rs` | `SelectableDevice`, `Listing`, `DEVICES`, device lookup |
| `protocol/command.rs` | The shared command names the GUI's remote row draws and `dmm-cli command` takes |
| `protocol/<family>/` | One family each: see [protocol.md](protocol.md) and its `mod.rs` |
| `protocol/framing.rs` | The shared read loop and the frame shapes several families send |
| `protocol/cycle.rs` | Reaching a mode, range or flag by pressing a button and reading back |
| `protocol/held.rs` | Skipping the last range's digits sent under a new range's unit |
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
| `error.rs`, `error/` | `Error`, `ErrorKind`, and in `error/` the reasons an error carries |

### dmm-shared

| Module | Responsibility |
|---|---|
| `lib.rs` | The settings file (`SharedSettings`, where it lives, its raw form for `dmm-cli config`) and atomic writes |
| `session.rs` | `resolve_device`: the meter `--device` and the settings file name |
| `export/mod.rs` | The default file name and the JSON both binaries write |
| `export/csv_layout.rs` | `CsvLayout`: the CSV header and row cells |
| `export/read.rs` | Reading an export back |
| `export/read_error.rs` | Why an export or a recording's header did not read |
| `replay.rs` | What `--replay` opens, and the `Writer` both binaries record with |
| `wall_time.rs` | A reading's wall time as both binaries show it in local time, write it and read it back |
| `help.rs` | Help and version text both binaries print, and which help a failure gets (`Diagnosis`) |
| `reopen.rs` | What a lost link may come back on |
| `input.rs` | Why a typed number was refused, worded once for both binaries |
| `l10n/` | `Localizer` and `tr!`, the language choice, the library-text lookup and its generator, clap's help and errors |
| `logging.rs` | The logger both binaries install |

### dmm-cli

| Module | Responsibility |
|---|---|
| `main.rs` | A run from start to exit: the device it resolves, the subcommand it runs, the help a failure gets |
| `cli.rs` | The clap types, value parsers and runtime help text |
| `l10n.rs` | The CLI's message catalogs and the language it speaks |
| `cmd/` | The subcommands but `capture`, `triage` and `completions`, and the Ctrl+C flag |
| `open.rs` | Opening the meter a command runs against, and the setup help |
| `choice.rs` | Reading the choice `set` was given |
| `format.rs` | What a run writes per reading |
| `output.rs` | Where a run writes it |
| `capture/` | The guided capture run, and `triage` of the report it writes |
| `test_fixtures.rs` | Test helpers shared across modules |

### dmm-layout

| Module | Responsibility |
|---|---|
| `lib.rs` | What a caller uses |
| `tree.rs` | `Node` and the functions that build one |
| `measure.rs` | `Host`, which measures leaves, and the engine's own lengths |
| `kept.rs` | `Kept`: the forms on screen and the room held between frames |
| `solve.rs` | `solve` and `least`: reading a tree in, and the way through it |
| `choose.rs` | Which form each choice has |
| `size.rs`, `lines.rs`, `table.rs`, `text.rs` | What things take: sizes, broken lines and columns, a table's cells, text fitted to a place |
| `place.rs` | `Layout`: where everything goes, and the check that it fits |

### dmm-gui

| Module | Responsibility |
|---|---|
| `lib.rs` | Builds the first localizer, opens the window; `main.rs` only calls it |
| `cli.rs` | The command line: its flags, their help, and what they override for the session |
| `android.rs` | `run_android`, the Android build's entry, and what passes between the window and the activity |
| `file_dialog.rs` | The system's open and save dialogs, with a stand-in on Android |
| `app/mod.rs` | `App`, the per-frame `ui` |
| `app/connection/mod.rs` | The link to the meter as the app holds it: `Connection`, `ConnectionState`, `Worker` |
| `app/connection/channel.rs` | What passes between the app and the acquisition thread |
| `app/connection/thread.rs` | The acquisition thread |
| `app/connection/open.rs` | Connect, Disconnect and the wait on quitting |
| `app/connection/drain.rs` | Acting on what the acquisition thread sent |
| `app/connection/detected.rs` | Saving the meter Auto-detect found, and saying which model answered |
| `app/device.rs` | The choice of device: which meter Settings names and which the session is about |
| `app/session.rs` | What starts the readings held again or breaks them: Clear, another meter, a gap |
| `app/task.rs` | One-shot work on a thread of its own, so the window never waits on it |
| `app/connection_issue.rs` | Why there is nothing to read, as text |
| `app/bluetooth_device.rs` | The **Bluetooth device** setting: which device the radio's turn opens |
| `app/capture.rs` | The reading pipeline and the stores it fills |
| `app/plot_input.rs` | What the graph plots from one reading |
| `app/held_reading.rs` | Keeping a split reading, and the rows of its sub-values, whole on screen |
| `app/pins.rs` | Which sub-values stay in view and are spoken, and the list that chooses them |
| `app/top_bar.rs` | The top bar |
| `app/status.rs` | What the top bar says of the session: the meter, the status and its hover |
| `app/commands.rs` | The top bar's commands: what each button says, and its shortcut |
| `app/settings_focus.rs` | Opening and closing Settings: where the focus goes, and the keys that close it |
| `app/toast.rs` | The status toasts and their stack |
| `app/controls/` | The settings panel, its rows and the meter's remote buttons |
| `app/layout.rs` | The panels, the columns that stack them and the big meter toggle |
| `app/big_meter.rs` | The big meter and the minimal mode: what stands around their reading |
| `app/notices.rs` | The notices under the reading: the help while there is nothing to read, and what is asked or offered |
| `app/floating.rs` | The reading over other applications: Android's picture-in-picture |
| `app/window_size.rs` | The smallest window that holds what it shows |
| `app/stats_panel.rs` | The statistics panel |
| `app/recording_panel.rs` | The Record / Export / Discard row above the log, and the split with the graph |
| `app/recording_log.rs` | The recording log: scrolling, following the newest row, writing a note |
| `app/recording_log/rows.rs` | The log's rows: where they sit and how each is drawn |
| `app/marking.rs` | Placing markers and how long they last |
| `app/export.rs` | Export… |
| `app/import.rs` | Import… |
| `app/transform_ui.rs` | The **Scale** row |
| `app/alarm.rs` | The **Alarm** chip and row, the alarm behind them and the markers it places |
| `app/shortcuts.rs` | The handler that dispatches a press, what each shortcut does, and the help modal's rows |
| `app/shortcuts/table.rs` | A row for each shortcut: its id, default keys and words |
| `app/shortcuts/keymap.rs` | The bindings in force: the defaults, with the keys the user saved in place of them |
| `app/shortcuts/chord.rs` | A key combination: how the settings file writes one, and which may not be bound |
| `app/shortcuts/edit.rs` | The changes the shortcut editor writes to the saved key bindings |
| `app/shortcuts/help.rs` | The keyboard and mouse help modal |
| `app/shortcuts/editor.rs` | The editor the help modal swaps to: the keys as chips, and the press that sets one |
| `app/shortcuts/global_keys.rs` | Global keys as the system holds them; one backend per system in `global_keys/` |
| `app/shortcuts/key_layout.rs` | The keyboard layout keys are labelled from; one backend per system in `key_layout/`, Windows' in `global_keys/hotkey.rs` |
| `app/shortcuts/places.rs` | What the layout in use prints on each key of the typing block, for a key's label |
| `app/whats_new.rs` | The release-notes viewport |
| `app/update_check.rs` | The daily update check |
| `app/appearance.rs` | Fonts, theme, zoom, window commands; reading the themes folder |
| `app/language.rs` | The language the window speaks, the Settings **Language** switch and what follows it |
| `app/system_fonts.rs` | System fonts for the characters the bundled fonts lack |
| `app/test_support.rs` | Test helpers shared across modules |
| `graph/` | The graph's points and its drawing: the main plot (`egui_plot`), the minimap and the histogram |
| `display/` | The reading in its three sizes |
| `layout/` | The words a surface is written in, the pieces a `dmm-layout` tree is made of here, and drawing a solved one with egui |
| `listbox.rs` | The keyboard-driven lists: the choice list of the readout selectors, the language and the device, the menus, and the lists of values to tick, for the pins and the graph's lines |
| `divider.rs` | The line that is dragged, or moved with the arrow keys, to resize a column, the recording or the histogram |
| `text_marks.rs` | The marks under a text field's entry that won't be used as typed |
| `recording.rs` | The sample store and its CSV, JSON and replay rendering |
| `markers.rs` | The markers on readings |
| `settings.rs`, `settings/` | Persisted settings, colour presets, the window's layouts and the choices kept per meter and mode |
| `specs.rs` | Specification rendering |
| `theme/` | The palette: preset colours, named themes and the themes folder, linked colours |
| `a11y.rs` | AccessKit helpers |
| `changelog.rs` | The embedded changelog |
| `l10n.rs` | The resources dmm-gui shows, the localizers built from them, and key names in the window's language |
| `desktop_entry.rs` | The Linux desktop entry and icons dmm-gui installs for itself |

### dmm-android

| Module | Responsibility |
|---|---|
| `lib.rs` | The shared library the Android activity loads: logs, settings and btleplug set up, then the window |
