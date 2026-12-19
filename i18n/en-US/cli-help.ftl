### dmm-cli's --help: what each command and option does.
###
### Generated from the doc comments in crates/dmm-cli/src/cli.rs by
### `UPDATE_L10N=1 cargo test -p dmm-cli cli_help_ftl`: edit those, not this
### file. The run names each ID whose English changed. When the meaning changed
### too, delete that message from every language's cli-help.ftl, so it shows in
### English until it is translated again.
###
### IDs follow the command tree: read.about is what the read command does,
### read--interval-ms.help what its --interval-ms option does. clap wraps each
### paragraph to the terminal's width: keep a paragraph on one line. Option
### names (--device), values (auto, mock) and command lines ('dmm-cli list')
### stay as they are. clap's own words around these texts (Usage:, Options:,
### [default: …], [possible values: …]) are in shared.ftl.

# dmm-cli
dmm-cli =
    .about = CLI tool for USB and Bluetooth digital multimeters
# dmm-cli --lang
dmm-cli--lang =
    .help = Language of messages and help, or `system` for the system's. If omitted, falls back to `language` in the settings file (set by 'dmm-cli config' or dmm-gui's Language row), then to the system's
# dmm-cli list
list =
    .about = List connected USB cables, and Bluetooth adapters and meters in range
# dmm-cli info
info =
    .about = Connect and print device info
# dmm-cli read
read =
    .about = Continuously read measurements
# dmm-cli read --interval-ms
read--interval-ms =
    .help = Keep at most one reading per interval, in milliseconds (0 = every reading the meter produces)
# dmm-cli read --format
# .value-… says what that value does, in --help's list of values.
read--format =
    .help = Output format [default: text, or what -o's extension names]
    .value-replay = The meter's own frames, for --replay to play back
# dmm-cli read --output
read--output =
    .help = Output file (stdout if not specified). Given without a name, the file is named after the meter, its mode and the run's start
# dmm-cli read --marked-only
read--marked-only =
    .help = Write only the readings that carry a marker: an --import or --replay file's, or an --alarm-high/-low breach's. A run that marks none writes nothing
# dmm-cli read --count
read--count =
    .help = Number of readings (0 = unlimited: Ctrl+C stops it, or the end of a --replay file)
# dmm-cli read --no-reconnect
read--no-reconnect =
    .help = End the run when the link to the meter drops, instead of reconnecting
# dmm-cli read --integrate
read--integrate =
    .help = Show cumulative time-integral (charge for current modes, V·s for voltage)
# dmm-cli read --scale
read--scale =
    .help = Multiply the reading, taken in base units (V, A, Ω, …), by FACTOR. A 10 mV/A clamp is --scale 100; a 100:1 probe is --scale 100
# dmm-cli read --offset
read--offset =
    .help = Add VALUE after scaling (32 with --scale 1.8 turns °C into °F)
# dmm-cli read --unit
read--unit =
    .help = Label the scaled reading with this unit instead of the meter's base unit. The number is not converted: --scale sets the prefix, so a 10 mV/A clamp in mA is --scale 100000 --unit mA
# dmm-cli read --alarm-high
read--alarm-high =
    .help = Warn when the reading rises above VALUE, in base units (V, A, Ω, …), or in the --unit of a scaled reading. A unit (4980mV, 10kohm) also limits the alarm to readings of that quantity; a prefix alone (4.7k) only multiplies
# dmm-cli read --alarm-low
read--alarm-low =
    .help = Warn when the reading falls below VALUE, as --alarm-high
# dmm-cli read --alarm-hysteresis
read--alarm-hysteresis =
    .help = How far back inside a reading must come before the same limit alarms again: a value in the limits' unit, or a percentage of the limit (`1%`) [default: a few counts of the meter's last digit]
# dmm-cli read --alarm-bell
read--alarm-bell =
    .help = Ring the terminal bell on each alarm
# dmm-cli read --replay
read--replay =
    .help = Play back a file written by --format replay instead of opening a meter; ends with the file
# dmm-cli read --import
read--import =
    .help = Read an exported CSV, JSON or replay file instead of opening a meter, without waiting: to convert it or print its summary
# dmm-cli command
command =
    .about = Send a button press command to the meter. Run with no arguments to list available commands for the selected device
# dmm-cli command <ACTION>
command--action =
    .help = Command name (run without arguments to see available commands)
# dmm-cli get
get =
    .about = List what the meter's settings can be switched to from where it sits now. Run with no argument for every setting that offers a choice
# dmm-cli get <SETTING>
get--setting =
    .help = Setting to list (omit for all of them)
# dmm-cli get --format
get--format =
    .help = Output format
# dmm-cli set
set =
    .about = Switch one of the meter's settings without touching the meter. Run without a choice to list what that setting reaches from here
# dmm-cli set <SETTING>
set--setting =
    .help = Setting to switch
# dmm-cli set <CHOICE>
set--choice =
    .help = Value label, or a unique fragment of one, from the listing (run without it to see them)
# dmm-cli debug
debug =
    .about = Raw hex dump mode for protocol debugging
# dmm-cli debug --count
debug--count =
    .help = Number of requests to send (0 = unlimited)
# dmm-cli debug --interval-ms
debug--interval-ms =
    .help = Keep at most one reading per interval, in milliseconds (0 = every reading the meter produces)
# dmm-cli config
config =
    .about = Show or change the saved settings, which dmm-gui shares
# dmm-cli config show
config-show =
    .about = Print the saved settings and where the file is
# dmm-cli config show --all
config-show--all =
    .help = Also print dmm-gui's own settings, as the file holds them
# dmm-cli config get
config-get =
    .about = Print one setting's saved value alone, for a script. Prints nothing and exits with status 1 when the setting is not saved, and with status 2 when the settings file can't be read
# dmm-cli config get <KEY>
config-get--key =
    .help = Setting to print
# dmm-cli config set
config-set =
    .about = Save a setting. Close dmm-gui first: it saves its own copy over the file
# dmm-cli config set device_family
config-set-device_family =
    .about = The meter to open when --device is not given
# dmm-cli config set device_family <DEVICE>
config-set-device_family--device =
    .help = A device id as --device takes it, or `auto` to detect the connected meter
# dmm-cli config set bluetooth
config-set-bluetooth =
    .about = Whether to look for Bluetooth adapters and meters
# dmm-cli config set bluetooth <SEARCH>
config-set-bluetooth--search =
    .help = `on` to look for them, `off` to use cables only
# dmm-cli config set mock_mode
config-set-mock_mode =
    .about = The measurement mode the mock device is pinned to
# dmm-cli config set mock_mode <MOCK_MODE>
config-set-mock_mode--mock-mode =
    .help = A mock mode as --mock-mode takes it
# dmm-cli config set language
config-set-language =
    .about = The language of messages and help
# dmm-cli config set language <LANG>
config-set-language--language =
    .help = A language as --lang takes it, or `system` for the system's
# dmm-cli config set bluetooth_device
config-set-bluetooth_device =
    .about = The Bluetooth device to open in place of the first one found by name
# dmm-cli config set bluetooth_device <ADDRESS>
config-set-bluetooth_device--address =
    .help = Its address, as `dmm-cli list` prints it
# dmm-cli config unset
config-unset =
    .about = Remove a saved setting, going back to its default
# dmm-cli config unset <KEY>
config-unset--key =
    .help = Setting to remove
# dmm-cli completions
completions =
    .about = Generate shell completions
# dmm-cli completions <SHELL>
completions--shell =
    .help = Shell to generate completions for
# dmm-cli capture
capture =
    .about = Guided protocol capture for bug reports and verification
# dmm-cli capture --output
capture--output =
    .help = Output file (default: capture-<device>.yaml)
# dmm-cli capture --steps
capture--steps =
    .help = Only run specific steps (comma-separated IDs, e.g. "dcmv,temp,duty")
# dmm-cli capture --unverified
capture--unverified =
    .help = Only run steps not yet confirmed on real hardware, plus the freeform pass
# dmm-cli capture --plan
capture--plan =
    .help = Run the steps in a plan file from the meter's issue instead of the device's own list
# dmm-cli capture --sniff
capture--sniff =
    .help = Trust nothing the parser says: detect steps by raw byte changes and confirm each one
# dmm-cli capture --no-drive
capture--no-drive =
    .help = Don't let the tool set ranges and flags itself after each mode step
# dmm-cli capture --settle
capture--settle =
    .help = Wait MS before sampling any step, for readings that settle slowly
# dmm-cli capture --list-steps
capture--list-steps =
    .help = List all available step IDs and exit
# dmm-cli capture --format
capture--format =
    .help = How --list-steps prints the list (md is the issue checklist)
# dmm-cli capture --export-instructions
capture--export-instructions =
    .help = Write the step instructions to FILE, to translate for --instructions, and exit
# dmm-cli capture --instructions
capture--instructions =
    .help = Show the step instructions from FILE, translated from what --export-instructions wrote
