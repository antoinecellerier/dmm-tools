# dmm-cli(1) — CLI Reference

<!-- Keep this file in sync with the CLI. If you add, remove, or change
     commands or options, update the relevant section here in the same commit. -->

## Name

**dmm-cli** — command-line tool for USB and Bluetooth multimeters

## Synopsis

```
dmm-cli <COMMAND> [OPTIONS]
```

## Description

Communicates with digital multimeters over USB or Bluetooth. Supports
[listing](#dmm-cli-list) and [inspecting](#dmm-cli-info) connected meters, live
[measurement reading](#dmm-cli-read), [reading](#dmm-cli-get) and
[switching](#dmm-cli-set) settings, [button commands](#dmm-cli-command),
[saved settings](#dmm-cli-config), [protocol debugging](#dmm-cli-debug), guided [data capture](#dmm-cli-capture)
for verification, and [shell completions](#dmm-cli-completions). See
[supported devices](supported-devices.md) for the full compatibility list.

## Global Options

| Option | Default | Description |
|---|---|---|
| `--device <DEVICE>` | `auto` | Meter model to connect to, or `auto` to work out which meter is connected. See [Devices](#devices) below. |
| `--adapter <SERIAL_PATH_OR_ADDRESS>` | | Select a specific adapter when more than one is reachable. Use the serial number or HID path of a USB cable, or the address of a Bluetooth adapter or meter, from `list` output. |
| `--no-bluetooth` | | Turn off Bluetooth scanning for this run. Overrides the `bluetooth` setting in the settings file; an address given to `--adapter` is still opened. |
| `--bluetooth` | | Scan for Bluetooth adapters and meters on this run. Overrides the `bluetooth` setting in the settings file. |
| `--lang <LANG>` | | Language of messages and help: an id from the list `--help` shows, or `system` for the system's. Overrides the `language` setting in the settings file; see [Language](setup.md#language). A script that matches output text passes `--lang en-US`. |
| `-h, --help` | | Print help |
| `-V, --version` | | Print version |

### Devices

The `--device` flag selects the meter model. `auto` (the default) works out
which meter is connected from its replies ([how](detection-design.md));
naming a model skips the probe. The probe makes a UT61+/UT161 beep once. If
nothing answers, the CLI lists what each meter needs switched on.

**Device resolution precedence** (highest to lowest):

1. `--device <DEVICE>` on the command line
2. `device_family` in the settings file, which [`dmm-cli config`](#dmm-cli-config) sets and `dmm-gui` writes when you pick a device or Auto-detect finds one.
3. `auto` as a final fallback

A detected run prints one dim stderr line naming the meter and the `--device <id>` that pins it.

The CLI also opens the saved Bluetooth device (`bluetooth_device` in the settings file) in place of the first one found by name, after any USB cable. `--adapter` opens another for one run.

<!-- devices:start -->
| Value | Aliases | Description |
|---|---|---|
| `auto` |  | [Detect the connected meter](detection-design.md) (default) |
| **Alientek** |  |  |
| `opendm40` |  | DM40 (opendm40) (verified) |
| **ANENG** |  |  |
| `an999s` | `an-999s` | AN999S (experimental) |
| `an9002` | `an-9002` | AN9002 (experimental) |
| `st207` |  | ST207 (experimental) |
| `v05b` |  | V05B (verified) |
| **Brymen** |  |  |
| `bm52x` | `bm525s`, `bm521s`, `brymen-bm525s`, `brymen-bm521s` | BM525s/BM521s (partly verified) |
| `bm78xbt` | `bm788bt`, `bm787bt`, `brymen-bm788bt`, `brymen-bm787bt` | BM788BT/BM787BT (verified) |
| `bm82x` | `bm829s`, `bm827s`, `bm822s`, `bm821s`, `brymen-bm829s`, `brymen-bm827s`, `brymen-bm822s`, `brymen-bm821s` | BM829s/BM827s/BM822s/BM821s (partly verified) |
| `bm86x` | `bm869s`, `bm867s`, `brymen-bm869s`, `brymen-bm867s` | BM869s/BM867s (experimental) |
| **BSIDE** |  |  |
| `bside-zt5b` |  | ZT-5B (verified) |
| `bside-zt5bq` |  | ZT-5BQ (experimental) |
| `bside-zt300ab` |  | ZT-300AB (experimental) |
| **EEVblog** |  |  |
| `121gw` | `eevblog121gw`, `eevblog-121gw` | 121GW (experimental) |
| **Minipa** |  |  |
| `et2517a` | `et-2517a` | ET-2517A (partly verified) |
| `et2615a` | `et-2615a` | ET-2615A (partly verified) |
| **OWON** |  |  |
| `b33` | `b33t`, `b33+`, `b33t+`, `owon-b33` | B33 (experimental) |
| `b35t+` | `b35+`, `owon-b35t+` | B35T+ (experimental) |
| `b41t+` | `b41t`, `owon-b41t+` | B41T+ (experimental) |
| `cm2100b` | `owon-cm2100b` | CM2100B (verified) |
| `cms061` | `owon-cms061` | CMS061 (verified) |
| `cms101` | `owon-cms101` | CMS101 (partly verified) |
| `ow18b` | `ow16b`, `owon-ow18b`, `owon-ow16b` | OW18B/OW16B (experimental) |
| `ow18e` | `owon-ow18e` | OW18E (experimental) |
| `ow65b` | `owon-ow65b` | OW65B (experimental) |
| `ow67b` | `owon-ow67b` | OW67B (experimental) |
| `ow69b` | `owon-ow69b` | OW69B (experimental) |
| **UNI-T** |  |  |
| `ut60bt` |  | UT60BT (verified) |
| `ut61b+` | `ut61bplus`, `ut61b` | UT61B+ (verified) |
| `ut61d+` | `ut61dplus`, `ut61d` | UT61D+ (experimental) |
| `ut61eplus` | `ut61e+`, `ut61e` | UT61E+ (verified) |
| `ut71a` |  | UT71A (experimental) |
| `ut71b` |  | UT71B (experimental) |
| `ut71cde` | `ut71c`, `ut71d`, `ut71e` | UT71C/D/E (verified) |
| `ut161b` |  | UT161B (experimental) |
| `ut161d` |  | UT161D (verified) |
| `ut161e` | `ut161` | UT161E (verified) |
| `ut171` | `ut171a`, `ut171b`, `ut171c` | UT171A/B/C (experimental) |
| `ut181a` | `ut181` | UT181A (partly verified) |
| `ut202bt` |  | UT202BT (experimental) |
| `ut217a` |  | UT217A (verified) |
| `ut217b` |  | UT217B (partly verified) |
| `ut803` |  | UT803 (experimental) |
| `ut804` |  | UT804 (verified) |
| `ut8802` | `ut8802n` | UT8802 (experimental) |
| `ut8803` | `ut8803e`, `ut8803n` | UT8803 (experimental) |
| **Voltcraft** |  |  |
| `vc650bt` | `vc-650bt` | VC650BT (experimental) |
| `vc871` | `vc-871` | VC871 (experimental) |
| `vc880` | `vc-880` | VC-880 (experimental) |
| `vc890` | `vc-890` | VC-890 (experimental) |
| `vc891` | `vc-891` | VC891 (experimental) |
| `vc915` | `vc-915` | VC915 (experimental) |
| `vc920` | `vc-920`, `vc940`, `vc-940`, `vc960`, `vc-960` | VC920/VC940/VC960 (experimental) |
| `vc925pv` | `vc-925pv` | VC925 PV (experimental) |
| **ZOYI / ZOTEK** |  |  |
| `zt5b` | `zt-5b` | ZT-5B (verified) |
| `zt5bq` | `zt-5bq` | ZT-5BQ (experimental) |
| `zt300ab` | `zt-300ab` | ZT-300AB (experimental) |
| `zt5566se` | `zt-5566se`, `zt5566s`, `zt-5566s` | ZT-5566SE (experimental) |
| **Simulated** |  |  |
| `mock` |  | Mock UT61E+ (no hardware required) |
| `mock-zt5b` |  | Mock ZT-5B (no hardware required) |
<!-- devices:end -->

**Experimental** families were reverse-engineered from vendor software and
manuals, not yet run on real hardware; a **partly verified** one has run for
its main modes. [Supported devices](supported-devices.md) lists what each has
confirmed, along with display counts, form factor and cable. Short of
verified, the CLI prints a yellow warning with a link to the device's
verification issue on GitHub. Please report findings there.

The `mock` device generates synthetic measurements without hardware, cycling
through the scenarios listed under [Mock modes](#mock-modes); `--mock-mode`
pins one. It supports `read`, `command`, `get` and `set`.

The `mock-zt5b` device simulates a ZOTEK ZT-5B, to try the ZOTEK remote keys
without a meter. It supports `read` and `command`; [ZOTEK mock](#zotek-mock)
lists what its keys do.

**Examples:**

```bash
# Detect the meter on the cable
dmm-cli read

# Connect as UT8803
dmm-cli --device ut8803 read

# Connect as UT181A
dmm-cli --device ut181a info

# Use simulated device (no hardware)
dmm-cli --device mock read
```

## Commands

### dmm-cli list

List the connected USB cables, and the Bluetooth adapters and meters in range:
the ones connected to this computer or heard advertising. A paired adapter the
scan did not hear is listed dim as "paired but not heard": check it is switched
on.

```
dmm-cli list
```

Prints each device with an index number and transport type. The Bluetooth
scan takes a few seconds; `--no-bluetooth` skips it and lists cables only. If
nothing is found, prints troubleshooting steps for each link that was
searched (udev rule install on Linux, driver install on Windows, Input
Monitoring permission on macOS). When the scan hears no adapter or meter it
knows by name, it lists the other named Bluetooth devices it heard: a meter
among them opens with `--device <id>` and `--adapter` followed by its address.

When more than one device is reachable, use `--adapter` with a serial number,
HID path or Bluetooth address from the `list` output to select one:

```
dmm-cli list
# [0] /dev/hidraw3 [CP2110] — CP2110 HID UART Bridge (S/N: 00C5B27A)
# [1] 12:34:56:78:9A:BC [Bluetooth] — UT-D07B

dmm-cli --adapter 12:34:56:78:9A:BC read
```

### dmm-cli info

Connect to the meter and print device info: the meter it was opened as
(picked, and where, or detected), the name it reports, transport type, and
transport-specific diagnostics (CP2110 firmware version and UART error flags
over USB; over Bluetooth, the services and data the device advertises, by
their identifiers, the services it offers, MTU, adapter heartbeats and an
OWON meter's device information).

```
$ dmm-cli --adapter 12:34:56:78:9A:BC info
Detected: UNI-T UT61E+
Reported name: UT61E+
Transport: Bluetooth
  UT-D07B (12:34:56:78:9A:BC)
  Advertised: services 0000d0ff-3c17-d293-8e48-14fe2e4da212 1800 1801 180a 49535343-fe7d-4ae5-8fa9-9fafd205e455 ff12, manufacturer data its own address
  On connect: services 0000d0ff-3c17-d293-8e48-14fe2e4da212 1800 1801 180a 49535343-fe7d-4ae5-8fa9-9fafd205e455
  Status: MTU: 247 bytes, adapter heartbeats: 1
```

### dmm-cli read

Continuously read measurements from the meter.

```
dmm-cli read [OPTIONS]
```

| Option | Default | Description |
|---|---|---|
| `--interval-ms <MS>` | `0` | At most one reading per interval, in milliseconds: the one nearest each tick, at the time the meter sent it. 0 = every reading the meter produces, at its own pace (on a UT61E+, about 10 a second over USB, 3 over Bluetooth). |
| `--format <FORMAT>` | `text`, or what `-o`'s extension names | Output format: `text`, `csv`, `json` or `replay`. |
| `-o, --output [<FILE>]` | stdout | Write to FILE; with no FILE, to `measurements-<meter>-<mode>-<start>.<ext>`. |
| `--marked-only` | off | Write only the readings that carry a marker: an `--import` or `--replay` file's, or an alarm breach's (text leaves the number and note out). `--count` still counts every reading. A run that marks none writes nothing and leaves FILE as it was; with no FILE, the name ends in `-marked`. |
| `--count <N>` | `0` | Number of readings to take. 0 = unlimited: Ctrl+C stops it, or the end of a `--replay` file. |
| `--no-reconnect` | off | End the run, with its summary and an error, when the link to the meter drops. |
| `--replay <FILE>` | | Play back a `--format replay` file at its recorded pace instead of opening a meter. |
| `--import <FILE>` | | Read an exported CSV, JSON or replay file instead of opening a meter, without waiting: to convert it (`--format`, `-o`) or print its summary. Its markers come through; a CSV or JSON file refuses `--format replay` and `--interval-ms`. |
| `--mock-mode <MODE>` | `mock_mode` in `settings.json` | Pin mock device to a specific mode (only with `--device mock`, or the mock saved in the settings file). See [Mock modes](#mock-modes). |
| `--integrate` | off | Show the cumulative time-integral: charge (Ah, mAh, …) in current modes, V·s (mV·s, …) in voltage modes. Adds `integral` and `integral_unit` columns to CSV/JSON output. |
| `--scale <FACTOR>` | `1` | Multiply the reading, taken in base units, by FACTOR. See [Scaling readings in software](#scaling-readings-in-software). |
| `--offset <VALUE>` | `0` | Add VALUE after scaling. |
| `--unit <LABEL>` | | Label the scaled reading with LABEL instead of the meter's base unit, without converting the number. |
| `--alarm-high <VALUE>` | | Alarm when the reading rises above VALUE. See [Alarms](#alarms). |
| `--alarm-low <VALUE>` | | Alarm when the reading falls below VALUE. |
| `--alarm-hysteresis <BAND>` | a few counts of the meter's last digit | How far back inside the reading must come before that limit alarms again: a value, or a percentage of the limit (`1%`). |
| `--alarm-bell` | off | Ring the terminal bell with each alarm. |

CSV output begins with a `# device:` comment line identifying the meter model,
followed by the column header. JSON output begins with a `_metadata` line
containing the device model, followed by one measurement object per line.
Replay output is the meter's frames themselves, for playing a whole session
back; to document what each mode shows instead, use
[`capture`](#dmm-cli-capture).

`--format replay` needs a real meter and refuses `--scale`, `--offset`,
`--unit` and `--integrate`; pass those when playing the file back. Writing one
asks the meter its name unless detection already has it (a UT61+/UT161 beeps
once). `--replay` takes the meter
and its link from the file and refuses `--device` and `--mock-mode`. A
recording's markers (a GUI export keeps them) come through in the CSV and
JSON marker fields and a replay copy, each on the first reading played at or
after it.

Meters with more than one display (the UT181A's thermocouples, frequency and
period, AC and DC parts, dB's voltage, REL, MIN/MAX, Peak and COMP; the UT171's
frequency, duty, period, REL reference, AC and DC parts) report those **sub-values** indented under the reading in text
output and in an `aux` array in JSON. CSV adds one
`auxN_label,auxN_value,auxN_unit` group per sub-value the meter family can
send (five for the UT181A, two for the UT171, one for the UT61E+), left empty when
a reading uses fewer. The time a sub-value carries is in text and JSON only.
In text, `@2m 5s` is when the value was caught (a UT181A's Max and Min), and
`(2m 5s)` how long it covers (its Average, an opendm40 DM40's Energy). JSON has
both as `elapsed_secs`, the second with `"elapsed_kind":"over"` beside it.
Single-display meters keep the six base columns. With `--integrate`, the
`integral` columns come before the aux groups.

<!-- snippet via=ut181a-vac-hz.replay
dmm-cli read --format csv --count 1
-->
```
$ dmm-cli read --format csv --count 1
# device: UNI-T UT181A
timestamp,mode,value,unit,range,flags,aux1_label,aux1_value,aux1_unit,aux2_label,aux2_value,aux2_unit,aux3_label,aux3_value,aux3_unit,aux4_label,aux4_value,aux4_unit,aux5_label,aux5_value,aux5_unit
2026-09-02T00:00:00+00:00,V AC Hz,239.22,V,600V,AUTO HV!,Frequency,50.01,Hz,Period,20.00,ms,,,,,,,,,

--- 1 reading | Min: 239.22 V | Max: 239.22 V | Mean: 239.22 V
```
<!-- /snippet -->

A UT61E+ in AC+DC V sends its DC and AC components in turn, each in a frame of
its own. A DC frame is the reading, printed as `DC 1.6112 V`; an AC frame
carries only the `AC` sub-value, printed where the reading goes, with an empty CSV value cell and a
`null` JSON value. `--count` counts frames, while the summary covers the DC
readings.

<!-- snippet via=acdcv-cell.replay
dmm-cli read --count 6
-->
```
$ dmm-cli read --count 6
DC 1.6112 V [AUTO]
AC 0.0000 V [AUTO]
DC 0.2045 V [AUTO]
AC 0.4406 V [AUTO]
DC 0.0264 V [AUTO]
AC 0.3376 V [AUTO]

--- 3 readings | Min: 0.0264 V | Max: 1.6112 V | Mean: 0.6140 V | σ: 0.8682 V
```
<!-- /snippet -->

When the session ends, a summary line (number of readings, min, max, average and,
from two samples, standard deviation σ, each with its unit) is printed to
stderr. When `--integrate` is active, the total
integral is also shown.

Statistics and the integral cover a single mode and quantity: turning the dial
resets both and prints a note to stderr. Auto-range crossing a decade (mV → V,
Ω → kΩ) carries them on, each figure in one of the ranges the meter showed.

When the link to a meter drops — a cable pulled, a Bluetooth adapter switched
off — the run waits up to ten minutes for it and reopens the meter it first
opened on the same link, even under auto-detect, carrying on into the same
output; the integral leaves the gap out, and Ctrl+C ends the run meanwhile. A
USB cable with a serial number of its own comes back by it, so using a different
cable takes a new run. `--no-reconnect` ends the run at once instead, as do
several USB cables the meter can use that their serial numbers can't tell apart.

**Examples:**

```bash
# Stream readings to the terminal
dmm-cli read

# Record 100 CSV samples to a file
dmm-cli read --format csv --count 100 -o measurements.csv

# JSON output at 1-second intervals
dmm-cli read --format json --interval-ms 1000

# Measure battery discharge capacity (coulomb counter)
dmm-cli read --integrate --format csv -o discharge.csv

# Let the run name the file after the meter, the mode and the start time
dmm-cli read --format csv -o

# Keep a session to replay later
dmm-cli read --format replay -o bench.replay --count 600
```

#### Alarms

`--alarm-high` and `--alarm-low` watch the reading through an unattended run.
A reading that crosses a limit prints an `Alarm:` line on stderr and is
marked, with the limit in its note, in the CSV and JSON marker fields and a
replay copy; the summary counts the alarms. That limit alarms again once the
reading has come back inside by `--alarm-hysteresis`, so a reading hovering
at a limit raises one alarm. Overloads don't count.

Limits are in the base unit (V, A, Ω, …), as `--scale`'s factor is, or in
`--unit` for a scaled reading, an imported scaled file's included. A limit
may carry a unit (`4980mV`, `10kohm`), which `--alarm-hysteresis` may then
share; a prefix alone (`4.7k`) only multiplies. They watch the quantity and
unit of the first reading, or of the unit typed: on another quantity, or on
a file's rows in another unit, the alarm is idle until they come back, and a
stderr note says so.

```bash
dmm-cli read --alarm-low 3.0 --format csv -o discharge.csv   # cell run down
dmm-cli read --alarm-high 5.25V --alarm-bell                 # 5 V rail out of tolerance
```

#### Scaling readings in software

`--scale`, `--offset` and `--unit` re-express the reading on the PC for
sensors the meter knows nothing about — a current clamp's mV/A, a shunt, a
probe divider, °C to °F. Nothing is sent to the meter.

The reading is converted to its base unit (V, A, Ω, …) before scaling, so a
factor survives auto-ranging between mV and V: a 10 mV/A clamp is
`--scale 100`. Then `--offset` is added, in the same unit, and `--unit`
relabels the result without converting it: the factor sets the prefix, so
the same clamp in mA is `--scale 100000 --unit mA`. Without `--unit` the
reading is shown in the base unit. Under REL, and for T1 minus T2 or a
Brymen's MAX minus MIN, the reading is a difference, so it is scaled but
takes no offset: a +2.0 °C REL reading is +3.6 °F.

The meter's own reading is kept as a `Raw` sub-value: indented in text, in
the JSON `aux` array, and in one extra CSV aux group, always the last.
Sub-values in the same unit as the reading (a second thermocouple, a REL
reference, MIN/MAX) are scaled with it; sub-values in another unit are left as
sent. Statistics and `--integrate` use the scaled reading, so a clamp
relabelled to `A` integrates to Ah. A dim stderr note marks a scaled run.

```bash
dmm-cli read --scale 100 --unit A                 # 10 mV/A clamp → amps
dmm-cli read --scale 100                          # 100:1 HV probe, stays in V
dmm-cli read --scale 1.8 --offset 32 --unit °F    # °C → °F
```

### dmm-cli get

List what the meter's settings can be switched to from the current dial
position: mode, range, HOLD, REL, MIN/MAX and Peak (UT61+/UT161,
UT60BT/UT202BT, UT171, UT181A, VC-880/VC650BT, VC-890 and mock).

```
dmm-cli get                  # one row per setting, * = the live value
dmm-cli get <SETTING>        # that setting alone, with what to type for each value
```

| Argument | Default | Description |
|---|---|---|
| `<SETTING>` | all of them | `mode`, `range`, `hold`, `rel`, `minmax` or `peak`. |

| Option | Default | Description |
|---|---|---|
| `--format <FORMAT>` | `text` | Output format: `text` or `json`. |
| `--mock-mode <MODE>` | `mock_mode` in `settings.json` | Pin mock device to a specific mode (only with `--device mock`, or the mock saved in the settings file). See [Mock modes](#mock-modes). |

A setting with no choice from the current position (Peak on a meter without
it, a dial position with one function) is left out of the whole-meter listing;
asked for alone, it prints a note and exits 0.

<!-- snippet via=mock:acv
dmm-cli get
-->
```
$ dmm-cli get
Settings for Mock UT61E+ (AC V):
  mode    * AC V  AC V Hz
  range   * Auto  2.2V  22V  220V  1000V  (auto-ranging in 220V)
  hold    * off   on
  rel     * off   on
  minmax  * off   MAX  MIN
  peak    * off   P-MAX  P-MIN

Tip: switch one by name, e.g. dmm-cli set mode hz
```
<!-- /snippet -->

`--format json` prints one object per invocation. `get <SETTING>` gives one
block; `get` alone nests one such block per setting under `settings`.
`current` is `null` when the meter sits on none of the listed values.

<!-- snippet via=mock:acv
dmm-cli get mode --format json
-->
```
$ dmm-cli get mode --format json
{
  "device": "Mock UT61E+",
  "mode": "AC V",
  "range": "220V",
  "setting": "mode",
  "current": "AC V",
  "choices": [
    {
      "label": "AC V",
      "current": true
    },
    {
      "label": "AC V Hz",
      "current": false
    }
  ]
}
```
<!-- /snippet -->

**Example:**

```bash
dmm-cli get                        # everything switchable from where it sits
dmm-cli get range                  # the ranges the current mode offers
dmm-cli get --format json          # one object, for scripts
dmm-cli --device ut181a get mode
```

### dmm-cli set

Switch one of the meter's settings by name.

```
dmm-cli set <SETTING>            # list the values (* = live) and what to type for each
dmm-cli set <SETTING> <CHOICE>   # switch, by label
```

| Argument | Default | Description |
|---|---|---|
| `<SETTING>` | | `mode`, `range`, `hold`, `rel`, `minmax` or `peak`. |
| `<CHOICE>` | list them | Label to switch to, case-insensitive, or a unique fragment of one (`on`, `off`, `auto` included). |

| Option | Default | Description |
|---|---|---|
| `--mock-mode <MODE>` | `mock_mode` in `settings.json` | Pin mock device to a specific mode (only with `--device mock`, or the mock saved in the settings file). See [Mock modes](#mock-modes). |

After switching, `dmm-cli` waits for the meter to report the new value and
prints it (`Meter now in AC+DC V`). A refused or unconfirmed switch exits
non-zero: check the dial position, and for a range that the input is within it.

On the UT61+/UT161 and the VC-880, VC650BT and VC-890 a switch is a burst
of button presses (SELECT, Hz/% or RANGE; SHIFT), each read back until the target
shows, so it is slower than a single command and audible on the meter. A
switch on a UT61+/UT161 in HOLD turns HOLD off.

While a UT61+/UT161 shows Hz or Duty %, `get mode` lists only those two.
Press Hz/% (`dmm-cli command select2`) until the position's voltage or current
function shows and the full list is back.

**Example:**

```bash
dmm-cli set mode                   # a UT61E+ on the V⎓ dial: DC V, AC+DC V
dmm-cli set mode "AC+DC V"
dmm-cli set range 22V              # pin the range
dmm-cli set range auto
dmm-cli set hold on
dmm-cli --device ut181a set mode "V AC Hz"
```

### dmm-cli command

Press one of the meter's buttons. Available commands depend on the device
family; run with no arguments to list them. To switch to a mode, range or
flag value by name instead of stepping to it with button presses, use
[`dmm-cli set`](#dmm-cli-set).

```
dmm-cli command                   # list commands for the connected device
dmm-cli --device ut181a command   # list commands for UT181A
dmm-cli command <ACTION>          # send a command
```

#### UT61E+ commands

| Command | Description |
|---|---|
| `hold` | Toggle Hold mode |
| `minmax` | Enter Min/Max recording |
| `exit_minmax` | Exit Min/Max recording |
| `rel` | Toggle Relative mode |
| `range` | Cycle manual range |
| `auto` | Return to auto-range |
| `select` | Select button: steps to the dial position's next function |
| `select2` | Select2 / Hz button: steps to the dial position's next function |
| `light` | Toggle backlight |
| `peak` | Enter Peak Min/Max mode (not on the UT61B+ and UT161B) |
| `exit_peak` | Exit Peak Min/Max mode (not on the UT61B+ and UT161B) |

#### UT181A commands

| Command | Description |
|---|---|
| `hold` | Toggle Hold mode |
| `range` | Step to the next manual range for the current dial position |
| `auto` | Return to auto-range |
| `rel` | Toggle relative (REL) mode |
| `minmax` | Enable Min/Max recording |
| `exit_minmax` | Disable Min/Max recording |
| `monitor` | Enable streaming |
| `save` | Save current measurement to device memory |

#### UT171 commands

| Command | Description |
|---|---|
| `hold` | Toggle Hold mode |
| `range` | Manual range: the current range from auto, then the next one |
| `auto` | Return to auto-range |
| `rel` | Take the reading as the REL reference |
| `exit_rel` | Leave REL |
| `minmax` | Enter Max/Min, then step MAX, AVG, MIN |
| `exit_minmax` | Exit Max/Min |
| `peak` | Enter Peak hold, step to P-MIN, then leave (AC V and AC A) |
| `exit_peak` | Exit Peak hold |
| `hz` | Hz% button: step the second display through frequency and duty |
| `save` | Save the reading to the meter's memory |
| `connect` | Start measurement streaming |
| `pause` | Stop measurement streaming |

#### VC-880 / VC650BT / VC-890 commands

| Command | Description |
|---|---|
| `hold` | Toggle Hold mode |
| `rel` | Toggle relative (REL) mode |
| `minmax` | Cycle Max/Min/Avg recording; also `max_min_avg` |
| `exit_minmax` | Exit Max/Min/Avg recording; also `exit_max_min_avg` |
| `auto` | Return to auto-range; also `range_auto` |
| `range` | Switch to manual ranging; also `range_manual` |
| `light` | Toggle backlight |
| `select` | Short press of SHIFT/SETUP, or SHIFT/SLEEP on the VC650BT: steps to the dial position's next function |

#### ZOTEK commands

The keys of ZOTEK's app; watch the reading for what a key did. The ZT-300AB
offers no `hold`, `auto_function`, `capacitance`, `hz` or `ncv`; the ZT-5B no
`volts`, `millivolts`, `ohms` or `current`; only the ZT-5566SE offers `minmax`.

| Command | Description |
|---|---|
| `hold` | HOLD key |
| `minmax` | MAX/MIN key |
| `auto_function` | AUTO key: the meter picks the function |
| `volts` | V key |
| `millivolts` | mV key |
| `ohms` | Ω key |
| `capacitance` | Capacitance key |
| `hz` | Hz key |
| `diode_continuity` | Diode/continuity key |
| `ncv` | NCV key |
| `current` | Current key |
| `temp_unit` | °C/°F key |
| `zero` | ZERO key; capacitance only |

#### EEVblog 121GW commands

The keys of EEVblog's and UEi's apps; on this
[experimental](supported-devices.md#eevblog) meter, watch the reading for
what a key did.

| Command | Description |
|---|---|
| `range` | RANGE button |
| `hold` | HOLD button: HOLD, then A-HOLD |
| `rel` | REL button |
| `select` | MODE button: steps to the dial position's next function |
| `minmax` | MIN/MAX button: cycles MIN, MAX and AVG |
| `exit_minmax` | Long MIN/MAX: leaves MIN/MAX |
| `peak` | 1ms PEAK button; AC V only |
| `light` | Long MODE: toggle backlight |
| `lpf` | Long REL: 1 kHz low-pass filter; AC modes only |

#### OWON and Voltcraft VC871 / VC891 / VC915 / VC925 PV commands

The keys of OWON's and Voltcraft's apps and OWON's PC software; on a model
[short of verified](supported-devices.md#owon--voltcraft-vc871--vc891--vc915--vc925-pv),
watch the reading for what a key did. Each model offers only its own keys.

| Command | Description |
|---|---|
| `select` | Select key: steps to the dial position's next function |
| `range` | Range key: steps to the next manual range |
| `auto` | Long Range: returns to auto-range |
| `hold` | Hold key |
| `light` | Long Hold: backlight, and the OW18B's and OW18E's flashlight; on the CMS101 and CMS061, the display brightness |
| `rel` | △ or REL key; on the OW16B, OW18B and OW18E, the same press as `hz_duty` |
| `exit_rel` | Long REL: leaves REL |
| `hz_duty` | Hz/Duty key: steps through frequency and duty; AC V, AC A, Hz and duty |
| `minmax` | Max/Min key: cycles MAX and MIN |
| `exit_minmax` | Long Max/Min: leaves Max/Min |
| `zero` | ZERO key: zeroes DC A, relative in capacitance and voltage |
| `peak` | Peak key |
| `lpf` | LPF or Lo key: low-pass filter |
| `inrush` | Inrush key; AC A |
| `current_loop` | 4~20mA key: a 4-20 mA loop as a percentage |
| `display` | Display key: changes what the main and second displays show |
| `compare` | Compare key: limit test |
| `ac_dc` | AC/DC key |
| `motor` | Motor key: motor rotation |

#### opendm40 commands

The Alientek DM40 running opendm40 takes these remote commands; modes and
ranges are driven through [`dmm-cli set`](#dmm-cli-set). The power meter's
coupling is three modes — `dmm-cli set mode "dc power"`, `"ac power"` or
`"ac+dc power"` (`set mode power` matches all three, so name one).

| Command | Description |
|---|---|
| `minmax` | Toggle the MIN/MAX/AVG statistics session |
| `exit_minmax` | Stops the MIN/MAX/AVG statistics session; no change when it is off |
| `range` | AUTO key: in autorange, fixes the present range; otherwise steps to the next range up |
| `auto` | Returns the present function to autorange |
| `ahold` | Switches AutoHold over: the meter holds a reading that stays stable |
| `stats_clear` | Restarts the MIN/MAX/AVG statistics |
| `atload_on` | Turns the power meter's At load on: V and P become the load's, the burden drop subtracted (accepted in any function; only a power reading changes) |
| `atload_off` | Turns At load off; the AC+DC parts show only with it off (accepted in any function; only a power reading changes) |

#### UT8802 / UT8803 / UT803 / UT804 / UT71 / VC920 / VC940 / VC960 / Brymen

No remote commands: these meters only send readings
([supported devices](supported-devices.md)).

**Example:**

```bash
dmm-cli command hold
dmm-cli --device ut181a command hold
```

### dmm-cli config

Show or change the settings file that `dmm-cli` and `dmm-gui` share: what a
run falls back to when the matching option is not given.

```
dmm-cli config show [--all]          # the file's path and the settings below
dmm-cli config get <KEY>             # one saved value alone, for a script
dmm-cli config set <KEY> <VALUE>
dmm-cli config unset <KEY>           # back to the default
```

| Key | Value | Default | Overridden for one run by |
|---|---|---|---|
| `device_family` | A [device](#devices) id or alias, or `auto`. | `auto` | `--device` |
| `bluetooth` | `on` or `off`: whether Bluetooth adapters and meters are looked for. | `on` | `--bluetooth`, `--no-bluetooth` |
| `mock_mode` | A [mock mode](#mock-modes). | cycle through them all | `--mock-mode` |
| `language` | A language id, or `system`. | `system` | `--lang` |
| `bluetooth_device` | The address of a Bluetooth adapter or meter, from `list` output. | the first one found by name | `--adapter` |

`config set <KEY> --help` lists the values a key takes, and the bash and zsh
[completions](#dmm-cli-completions) offer them.

`get` exits with status 1 and prints nothing when the key is not saved, and
with status 2 when the file can't be read.
`show --all` also prints `dmm-gui`'s own settings, which only `dmm-gui` changes.
Close `dmm-gui` before `set` or `unset`: it saves its own copy over the file.
Where the file lives on each platform is under
[Settings](gui-reference.md#settings) in the GUI reference.

```bash
# A logger with no display: pin the meter and its Bluetooth adapter once
dmm-cli list
dmm-cli config set device_family ut61eplus
dmm-cli config set bluetooth_device 12:34:56:78:9A:BC
dmm-cli read --format csv -o

# Use the saved meter's id in a script
dmm-cli --device "$(dmm-cli config get device_family || echo auto)" info
```

### dmm-cli debug

Raw hex dump mode for protocol debugging. Prints transport info (bridge type and
version) on startup, then shows decoded fields alongside each parsed measurement,
with any sub-values on an indented `sub-values:` line. It is a live dump: for
bytes worth keeping, use [`capture`](#dmm-cli-capture) per mode or
[`read --format replay`](#dmm-cli-read) for a whole session.

```
dmm-cli debug [OPTIONS]
```

| Option | Default | Description |
|---|---|---|
| `--count <N>` | `1` | Number of requests to send. 0 = unlimited. |
| `--interval-ms <MS>` | `500` | At most one reading per interval, in milliseconds. 0 = every reading. |

For full wire-level tracing, combine with the `RUST_LOG` environment variable:

```bash
RUST_LOG=dmm_lib=trace dmm-cli debug --count 0
```

### dmm-cli capture

Guided protocol capture tool for bug reports and verification. Walks you
through measuring known values in each mode and records the raw protocol data
to a YAML report ([format](capture-design.md)). For a continuous session
rather than per-mode evidence, use [`read --format replay`](#dmm-cli-read).

```
dmm-cli capture [OPTIONS]
```

| Option | Default | Description |
|---|---|---|
| `-o, --output <FILE>` | `capture-<device>.yaml` | Output file path. |
| `--steps <IDS>` | all | Only run specific steps (comma-separated, e.g. `dcmv,temp,duty`); `extra` is the freeform pass, `detect` the auto-detection check. An ID no step matches is an error. |
| `--unverified` | | Only run the steps no hardware report has confirmed yet, plus the freeform pass; the auto-detection check is left out on a link where it is already confirmed. |
| `--plan <FILE>` | | Run the steps in a [plan file](#capture-plan-files) instead of the device's own list. Conflicts with `--steps`, `--unverified` and `--list-steps`. |
| `--sniff` | | Trust nothing the parser says: detect every step by raw byte changes and confirm each one by hand. |
| `--no-drive` | | Don't let the tool set ranges and flags itself after each mode step. |
| `--settle <MS>` | `0` | Wait this long before every sample, for readings that settle slowly. Costs that much per step, so pair it with `--steps`. |
| `--list-steps` | | List the selected device's step IDs and exit. `✓` marks a step confirmed on hardware, `gate` a step that checks the decoder. |
| `--format <FORMAT>` | `text` | With `--list-steps`: `text` for the terminal, `md` for the checklist the verification issues use. |
| `--export-instructions <FILE>` | | Write the step instructions (the device's, or the `--plan` file's) to FILE to translate, and exit. An existing FILE is kept: the new one gets a number. Conflicts with `--instructions`, `--steps`, `--unverified` and `--list-steps`. |
| `--instructions <FILE>` | | Show the step instructions from FILE, translated from what `--export-instructions` wrote; a step it leaves out shows in English. |

The steps come from the selected device's protocol; `--list-steps` shows what
will run for it (pass `--device` for another).

The run opens with a numbered list of what it needs on the bench (shorted
leads, a DC source, a thermocouple). Give the numbers of anything you don't
have; those steps are skipped and stay runnable later with `--steps`.

Steps advance on the meter, not on a keypress: the tool captures once the
meter settles into the state the instruction asks for; a step the readings
cannot tell from the one before waits for Enter. Enter captures now, `s`
skips, `q` finishes and saves. A meter settled in something else is
reported once and the step keeps waiting. A step that sends a key by remote
control may hold it until the meter is set up as its instruction says; Enter
sends it now. Leave the meter in the step's mode
until the samples are printed: leaving it retakes the step. Each sample is
then read back for you to check against the screen: Enter accepts it, `n`
asks what the meter showed instead, `r` retakes the step.

The steps marked `gate` (DC V and Ω open and shorted, a negative reading)
check the decoder's digits, decimal point, OL and sign. Once all of them are
confirmed, later steps capture without stopping and are listed once at the
end for review, where a step taken before the meter was set up as it asked
can be retaken by number; if any gate step is corrected or skipped, every
later step keeps asking.

On the meters [`get`](#dmm-cli-get) serves, each mode step is followed by an
automatic walk through the flags and ranges the meter offers, and the meter is
left on auto range (or its starting range, where the mode has no auto, as a
UT181A's Peak) with its flags off. `--no-drive` turns this off.

After the device's own steps, capture offers **freeform captures**: describe
any mode the list doesn't cover and the tool records the samples with your
confirmation, asked the same way. `q` on its own finishes the pass.
`--steps extra` runs just this pass.

Last, the run checks that auto-detection finds the meter: it asks you to
restart the meter, unplugging its USB cable if it has one, then detects it as
`--device auto` would and reads it at Ω. The result goes in the report. A
`--plan` run skips the check.

The run ends with how many unverified steps the report covers and the issue
to attach it to.

The run speaks the language `--lang` picks, but the step instructions are in
English. To read them in your language, export them with
`--export-instructions`, replace the text after each `=` with your
translation, by hand or with a translation tool, and run with
`--instructions`. The report keeps the English beside the text you read.

**Examples:**

```bash
# Run all capture steps
dmm-cli capture

# Run only DC millivolt and temperature steps
dmm-cli capture --steps dcmv,temp

# Run only the range/auto command steps
dmm-cli capture --steps range,auto

# List the steps available for the selected device
dmm-cli capture --list-steps

# Run only the steps still lacking hardware evidence
dmm-cli --device vc890 capture --unverified

# Print the verification issue's checklist
dmm-cli --device vc890 capture --list-steps --format md

# Check every step by hand, ignoring what the decoder says
dmm-cli --device vc890 capture --sniff

# Wait three seconds before each Ω sample
dmm-cli capture --steps ohm --settle 3000

# Run a step list posted in an issue
dmm-cli --device vc890 capture --plan edge.yaml

# Read the step instructions in your own translation
dmm-cli --device bm82x capture --export-instructions bm82x-pt.ftl
dmm-cli --device bm82x capture --instructions bm82x-pt.ftl
```

### dmm-cli completions

Generate shell completion scripts.

```
dmm-cli completions [SHELL]
```

Supported shells: `bash`, `elvish`, `fish`, `powershell`, `zsh`.

Running without a shell argument prints install instructions.

For the GUI, [`dmm-gui --completions <SHELL>`](gui-reference.md#command-line-options) prints its own script.

**Install completions:**

```bash
# Bash
dmm-cli completions bash > ~/.local/share/bash-completion/completions/dmm-cli

# Zsh (ensure ~/.zfunc is in fpath and compinit is called)
dmm-cli completions zsh > ~/.zfunc/_dmm-cli

# Fish
dmm-cli completions fish > ~/.config/fish/completions/dmm-cli.fish

# Elvish (a line for ~/.config/elvish/rc.elv)
eval (dmm-cli completions elvish | slurp)

# PowerShell
dmm-cli completions powershell >> $PROFILE
```

## Environment Variables

| Variable | Description |
|---|---|
| `RUST_LOG` | Log filter. Unset, warnings from the meter library and errors from everything else are shown. Use `dmm_lib=trace` for wire-level debugging. |
| `NO_COLOR` | Set to `1` to disable colored terminal output. |
| `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG` | Language of messages and help on Linux when neither `--lang` nor the settings file names one, read in that order as gettext does: Debian and Ubuntu desktops set `LANGUAGE`, which wins over `LANG`. On macOS and Windows, the system's language applies. `C` or `POSIX` in the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set means English, whatever `LANGUAGE` says. |

## Appendix

### Mock modes

`--device mock` cycles through these scenarios, except `power`, `minmax` and
`autorange`, which only show when pinned. `--mock-mode <MODE>` on `read`,
`get` or `set` pins one, and without it the saved `mock_mode` does, which is
`dmm-gui`'s Mock mode setting. `--mock-mode` is refused unless the mock is the
run's device, typed or saved:

| Mode | Description |
|---|---|
| `dcv` | DC Voltage (sine wave around 5V) |
| `acv` | AC Voltage (sine wave around 120V) |
| `ohm` | Resistance (step 1-10 kΩ) |
| `cap` | Capacitance (ramp 1-20 µF) |
| `hz` | Frequency (sine wave around 60Hz) |
| `temp` | Temperature (ramp 20-30°C) |
| `dcma` | DC mA (sine wave around 50mA) |
| `ohm-ol` | Resistance overload (OL) |
| `ncv` | NCV (cycling levels 0-4) |
| `acv-hz` | AC Voltage with frequency and period sub-displays |
| `temp2` | Temperature with a second thermocouple (T2) |
| `temp-diff` | Temperature difference T1-T2 |
| `temp-diff-rev` | Temperature difference T2-T1 |
| `noise` | DC mV, noisy with spikes (for graph and minimap checks) |
| `power` | AC+DC power of a mains load, with 15 sub-displays |
| `minmax` | DC Voltage with maximum, average and minimum sub-displays |
| `autorange` | AC Voltage, current and frequency, each changing unit on its own |

```bash
dmm-cli --device mock read --mock-mode dcv
```

### ZOTEK mock

What each key does on `--device mock-zt5b`. The keys do what ZOTEK's app
intends.

| Key | The simulated meter shows |
|---|---|
| `auto_function` | The `Auto` word, then a 9 V battery (DC V), a 4.7 kΩ resistor, open (OL) now and then, and the mains (AC V, `[HV!]`), the word between each; where it starts |
| `capacitance` | The open leads' stray capacitance, then a 100 nF capacitor |
| `zero` | In capacitance, the reading taken as zero |
| `hz` | The mains frequency |
| `diode_continuity` | A diode, reversed (OL) now and then; pressed again, swaps diode and continuity |
| `ncv` | `EF`, then one to four dashes as a live wire nears, and back |
| `temp_unit` | °C; pressed again, °F |
| `hold` | The display frozen until pressed again or a function key |

```bash
dmm-cli --device mock-zt5b read
```

### Capture plan files

`dmm-cli capture --plan <FILE>` runs a step list written for one
investigation, typically attached to a GitHub issue, in place of the device's
own steps. Plan steps never act as gate steps, and the report goes to
`capture-<device>-<plan file stem>.yaml` by default.

| Key | Required | Meaning |
|---|---|---|
| `id` | yes | Step ID, unique in the file. `extra` is reserved. |
| `instruction` | yes | What to do on the bench. |
| `command` | | A button to press first, as `dmm-cli command` names it. |
| `samples` | | Readings to record (default 5). |
| `needs` | | Bench items the step needs: `shorted_leads`, `dc_source`, `ac_source`, `thermocouple`, `live_wire`, `power_adapter`, `transistor`, `scr`. |
| `expect.mode` | | Mode name as the family's mode table spells it. |
| `expect.flags` | | Flags by report name (`hold`, `rel`, `auto_range`, …), each `true` or `false`. |
| `expect.range` | | `auto` or `manual`. |
| `expect.value` | | `overload`, `negative`, `finite`, `ncv` or `zero`. |
| `expect.at_least` | | Magnitude a numeric reading must reach, sign aside, in the mode's base unit (V, A, Ω, …). |

Any other key, unknown name or repeated id is an error naming the file and
step.

```yaml
steps:
  - id: dcv_open
    instruction: Set the meter to DC V with the probes open
    expect:
      mode: DC V
      value: finite
  - id: dcv_hold
    instruction: Leave it there
    command: hold
    samples: 3
    expect:
      flags:
        hold: true
  - id: dcv_release
    instruction: Press HOLD again on the meter itself
```

## See Also

- [GUI reference](gui-reference.md) — real-time graphing interface
- [Setup guide](setup.md) — build prerequisites, udev rules, first-run instructions
- [Supported devices](supported-devices.md) — full compatibility list and device families
