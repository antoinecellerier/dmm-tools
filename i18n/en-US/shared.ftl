### Text both dmm-cli and dmm-gui show: the shared parts of their --help
### and the words clap puts around it, their command-line errors, the
### setup help when no meter is found, and the notices both print.
###
### Command lines, file paths and web addresses are never part of a message.
### Words in --flag form, and 'dmm-cli list', are typed by the user and stay
### as they are.

## The project page link: the last line of both binaries' --help, and the
## link in the GUI's top bar.

project-link = Help & Feedback
# $url is the project page's address.
project-link-line = { project-link }: { $url }

## The --device flag's long help, after the binary's own first line. The
## device list between the heading and the aliases is generated.

device-list-heading = Devices:
# What the "auto" device does. Also its hover in the GUI's device list.
device-auto = Detect the connected meter
# The "auto" row of the list: what the flag does when it isn't given.
device-auto-default = { device-auto } (default)
device-aliases =
    Also accepts aliases: ut61e+, ut61b, ut171a, ut181, etc.
    Quote names with special characters: --device 'ut61e+'
# Beside the simulated meters, in device lists.
device-no-hardware = no hardware required

## How far a meter's support is verified, beside it in device lists.

stability-verified = verified
stability-partly-verified = partly verified
stability-experimental = experimental
# Both binaries show it for a meter short of verified, each followed by its
# own way to help verify it.
# $model is the meter's name, e.g. "UNI-T UT8803".
# $stability is verified, partly-verified or experimental.
stability-warning =
    { $stability ->
        [verified] { $model } support is verified (verified against real hardware).
        [partly-verified] { $model } support is partly verified (some modes and commands unconfirmed on real hardware).
       *[experimental] { $model } support is experimental (unverified against real hardware).
    }

## The help of options both binaries take, after the option in --help, as
## clap shows it: no full stop. Command lines ('dmm-cli list') and options
## (--adapter) stay as they are. Mock mode is the setting's name in
## dmm-gui's Settings, mock_mode its name in the settings file; bluetooth
## is the name of the Bluetooth search in the settings file.

flag-adapter = Select a specific adapter when more than one is reachable. Use the serial number or HID path of a USB cable, or the address of a Bluetooth adapter or meter, as 'dmm-cli list' prints them
# dmm-cli's, on read, get and set: the mock dmm-gui saved counts too.
flag-mock-mode-cli = Pin the mock device to one measurement mode instead of cycling through them all, with --device mock or the mock saved in the settings. Without it, the settings file's mock_mode (dmm-gui's Mock mode) pins it
# dmm-gui's: the mock picked in Settings counts too.
flag-mock-mode-gui = Pin the mock device to one measurement mode instead of cycling through them all, with --device mock or the mock picked in Settings. Overrides the saved Mock mode setting for this session
# dmm-cli's: its 'list' command shows what is plugged in.
flag-no-bluetooth-cli = Turn off Bluetooth scanning for this run: 'list' shows cables only. Overrides the saved bluetooth setting (dmm-gui's "{ bluetooth-setting }"). An address given to --adapter is still opened
flag-no-bluetooth-gui = Turn off Bluetooth scanning for this session. Overrides the "{ bluetooth-setting }" setting. An address given to --adapter is still opened
# dmm-cli's, beside --no-bluetooth.
flag-bluetooth-cli = Scan for Bluetooth adapters and meters on this run, whatever the saved bluetooth setting says (dmm-gui's "{ bluetooth-setting }")

## The rest of --mock-mode's long help, after flag-mock-mode-cli or
## flag-mock-mode-gui.

# $modes lists the mock's modes, separated by commas.
mock-mode-list = Modes: { $modes }
# $example is a command line.
mock-mode-example = Example: { $example }

## Why a mock-only option was refused, after the option and the value as
## typed.

# The session's device, typed with --device or saved by dmm-gui, is not the
# mock.
mock-mode-mock-only = --mock-mode only applies to the mock device. Re-run with --device mock, or without --mock-mode.
mock-clock-mock-only = --mock-clock-scale and --mock-clock-preseed only apply to a simulated meter and to a replay. Re-run with --device mock or --replay, or without the clock flags.

## A link's short name, where the meter is already named: the GUI's
## status line, the setup help's section labels.

link-usb-cable = USB cable
link-bluetooth = Bluetooth

## Shown when no meter was found but USB holds test instruments this tool
## doesn't support: multimeters, oscilloscopes, power supplies. The heading,
## one line per instrument (its USB ID, maker and product, as the system
## reports them), the question, how to report one (connect.ftl,
## connection.ftl), then the last line.

unsupported-heading = Found on USB, not supported:
# "One" is one of the instruments listed.
unsupported-question = Is one a multimeter?
# What comes after the report, not needed for it. "Coding" is writing the
# program code for the meter.
unsupported-help = With your help testing, capturing data or coding, we may be able to support it.

## The help shown when no meter was found: a title, then one section per
## link searched — a label line, then steps. The CLI prints them in a
## terminal, the GUI in a notice.

# No full stop: the CLI adds one, the GUI's notice titles carry none.
not-found-usb = No USB cable found
not-found-usb-or-bluetooth = No meter found over USB or Bluetooth
# $address is a Bluetooth address or peripheral id.
not-found-bluetooth-at = No Bluetooth device found at { $address }
# $model is the meter's name, e.g. "UNI-T UT60BT".
not-found-bluetooth-only = No { $model } found over Bluetooth
# A section's label line.
# $link is link-usb-cable or link-bluetooth.
# $check is setup-usb-check or setup-bluetooth-check.
setup-label = { $link }: { $check }
setup-usb-check = check it is plugged in and the meter is powered on.
# $host is phone where the app runs on one (Android), else computer.
setup-bluetooth-check =
    { $host ->
        [phone] turn on Bluetooth on this phone and data transmission on the meter.
       *[computer] turn on Bluetooth on this computer and data transmission on the meter.
    }
# After "Bluetooth:", when the search was switched off; how to switch it on
# follows as a step of its own.
setup-bluetooth-off-check = not searched.
# Linux. Two command lines follow.
setup-usb-linux-rule = Ensure the udev rule is installed:
# Linux. The setup guide's address follows.
setup-usb-linux-replug = Then replug the cable. On a headless machine, add a group to the rule:
# Windows. The quoted names are what Device Manager shows; use the names
# Windows shows in your language.
setup-usb-windows-open = Open Device Manager with the cable plugged in:
setup-usb-windows-cp2110 = - 'CP2110 USB to UART Bridge' under HID devices: no action needed.
setup-usb-windows-input = - 'USB Input Device' under HID devices: no action needed.
# The driver's download address follows.
setup-usb-windows-warning = - Yellow warning icon under 'Other devices': install the driver from
setup-usb-windows-nothing = - Nothing appears: try a different USB port.
# macOS. Name the settings as macOS shows them in your language.
setup-usb-macos-auto = The cable should be recognized automatically (no driver needed).
setup-usb-macos-privacy = If the device is not found, check System Settings > Privacy & Security > Input Monitoring.
# $host as in setup-bluetooth-check. The adapter is the computer's
# Bluetooth adapter.
setup-bluetooth-adapter =
    { $host ->
        [phone] If both are on, switch this phone's Bluetooth off and on.
       *[computer] If both are on, switch the adapter off and on.
    }
setup-bluetooth-macos-privacy = Allow Bluetooth in System Settings > Privacy & Security.
# The device catalog's address follows.
setup-bluetooth-catalog = Check that your adapter and meter are in the device catalog:
setup-bluetooth-scan = Run 'dmm-cli list' to scan for adapters and meters in range.

## Notices both binaries show.

# The settings file names a meter this version has no entry for: a file a
# newer version wrote, or one edited by hand. $device is the id as the file
# holds it, e.g. ut62; $path is the file. dmm-gui shows it in a toast,
# dmm-cli after "Warning:" and before what to do.
saved-device-unknown = The settings file { $path } names the device "{ $device }", which this version doesn't know, so the meter is detected instead.
# The settings file's mock_mode (the setting's name in the file, kept as it
# is) names no scenario of the simulated meter. $given is the name as the
# file holds it. Each app follows it with what to do.
saved-mock-mode-unknown = The settings file's mock_mode "{ $given }" is not a mock mode, so the mock cycles through them all.
# When the meter opened, other cables were there to open and the session
# took the first, with --adapter a command-line option kept as it is. $count
# is 2 or more. dmm-gui shows it in a toast, dmm-cli after "Warning:".
# $host is phone where the app runs on one (Android), which has no command
# line to pass --adapter on, else computer.
cables-at-open =
    { $host ->
        [phone] { $count } USB cables this session could open are plugged in. It took the first it found.
       *[computer] { $count } USB cables this session could open are plugged in. It took the first it found. Pass --adapter to pick another.
    }
# When the meter opened over Bluetooth, other adapters or meters matched as
# well and the session took the first, with --adapter a command-line option
# kept as it is. $count is 2 or more. $host as in cables-at-open.
bluetooth-tied =
    { $host ->
        [phone] { $count } Bluetooth adapters or meters match equally well. This session took the first it found.
       *[computer] { $count } Bluetooth adapters or meters match equally well. This session took the first it found. Pass --adapter with one that 'dmm-cli list' prints to pick another.
    }
# Follows cables-at-open when nothing tells those cables apart. $host as
# there.
cables-no-reconnect =
    { $host ->
        [phone] These cables can't be told apart, so a dropped link will end this session.
       *[computer] These cables can't be told apart, so a dropped link will end this session unless --adapter names a cable's path.
    }
# A fact, then what to do about it, on one line: $first and $second are
# whole sentences from other messages. A language that writes no space
# between two sentences leaves it out.
sentence-pair = { $first } { $second }
# The meter named another model than the one picked. $reported is the name
# it gave, e.g. UT161E; $picked the model picked, e.g. UNI-T UT61E+. Each
# app follows it with what to pick (choose-meter-gui, choose-meter-cli).
other-model = The meter reports "{ $reported }", not the { $picked } selected.
# The same when detection opened the meter, without hearing its name in
# time, as $picked; $reported as above.
other-model-detected = The meter reports "{ $reported }"; detection opened it as the { $picked }.
# The meter's packets are another model's than the one it was opened as:
# $named is that model, e.g. ZOYI / ZOTEK ZT-5566SE; $opened the one opened,
# e.g. ZOYI / ZOTEK ZT-300AB. Each app follows it with what to pick.
other-data = The meter sends { $named } data, not the { $opened } it was opened as.
# A meter with Bluetooth built in is open and reading, under a Bluetooth
# name this tool does not look for, said once. $meter is the meter, e.g.
# OWON CM2100B; $name the name it advertises. Each app follows it with how
# to report it.
unlisted-bluetooth-name = The { $meter } goes by the Bluetooth name "{ $name }", which this tool doesn't look for.
# The meter sent data this tool doesn't read yet, said once per run. $meter
# is the meter, e.g. UNI-T UT61E+; $detail what it sent, in English, e.g.
# mode byte: 0x7f. Each app follows it with how to report it.
unrecognised-data = The { $meter } sent data this tool doesn't know ({ $detail }).
# A cable or Bluetooth link is open but no meter on it identified itself.
# A notice title in the GUI; dmm-cli starts a sentence with it, naming the
# link after it (cli/connect.ftl).
no-meter-answered = No meter answered
# The meter picked or found has stopped answering. A notice title in the
# GUI; dmm-cli starts a sentence with it (cli/connect.ftl).
no-response = No response from meter
# Why a dropped link is not reconnected. $count (2 or more) USB cables the
# open could take are plugged in, with no serial number of their own to tell
# them apart. Each binary follows it with what to do.
several-cables =
    { $count ->
       *[other] { $count } USB cables this session could open are plugged in and can't be told apart. A reconnect could open another meter's.
    }
# Why a dropped link is no longer being reopened: it stayed down for
# $minutes minutes, and the session has ended. A notice or the error that
# ended the run says what the last attempt found.
reconnect-gave-up =
    { $minutes ->
        [one] Stopped reconnecting: the link to the meter was down for { $minutes } minute.
       *[other] Stopped reconnecting: the link to the meter was down for { $minutes } minutes.
    }
# While a dropped link is being reopened: its cable has gone and another is
# plugged in. Each binary follows it with how to use that other cable.
waiting-for-own-cable = Another USB cable is plugged in, but this session is waiting for the one it opened.
# Under a reading the meter shows on its own screen only, its frames carrying
# none: a CMS or UT217's oscilloscope mode.
screen-only-reading = See the meter's screen for oscilloscope readings
# The GUI checkbox that lets a connection search over Bluetooth. The CLI
# reads the same setting, so its help names the checkbox too.
bluetooth-setting = Look for Bluetooth devices
# How dmm-cli switches the search on: after --no-bluetooth, and when the
# saved setting is off. The quoted command is typed, kept as it is.
bluetooth-off-cli-instead = Pass --bluetooth in place of --no-bluetooth.
bluetooth-off-cli-config = Pass --bluetooth, or run 'dmm-cli config set bluetooth on' to search on every run.
bluetooth-off-gui = Tick "{ bluetooth-setting }" in Settings (⚙).
# What to check after the meter refused a mode or range switch, or did not
# take it. $setting is range (the input must be within the range too) or
# another setting.
switch-check-dial =
    { $setting ->
        [range] Check the dial position and that the input is within the range.
       *[other] Check the dial position.
    }
# How to open the meter as the model it is, after a message saying it is
# another, in dmm-gui. $choice is entry ($model the meter to pick, e.g.
# OWON CMS061), entry-only (the same, when Auto-detect is what opened it),
# auto-detect, or own-model (nothing says which model: the user has to pick
# it). "Auto-detect" is the Device choice that finds the meter itself.
choose-meter-gui =
    { $choice ->
        [entry] Pick { $model } or Auto-detect in Settings (⚙).
        [entry-only] Pick { $model } in Settings (⚙).
        [auto-detect] Pick Auto-detect in Settings (⚙).
       *[own-model] Pick the meter's own model in Settings (⚙).
    }
# The same in dmm-cli: $choice as above, $id the --device value of the
# meter to pick, e.g. cms061; --device auto detects the meter.
choose-meter-cli =
    { $choice ->
        [entry] Pass --device { $id }, or --device auto.
        [entry-only] Pass --device { $id }.
        [auto-detect] Pass --device auto.
       *[own-model] Pass --device with the meter's own model; --help lists them.
    }

## What is connected, when an --adapter value matched nothing.

adapters-none = No devices currently connected.
adapters-heading = Connected devices:
adapters-unavailable = Run 'dmm-cli list' to see connected devices.
# $address is the value the user typed, written with colons, e.g. 12:34:56:78:9A:BC.
colonless-address-hint = If that is a Bluetooth address, write it { $address }.

## Why a number typed for a scale, an offset or an alarm was refused: the
## reason alone, in lower case and with no full stop. dmm-gui puts it after
## the field's name in a toast ("Invalid scale: …"); dmm-cli after the
## option and the value, at the end of a line from its command-line parser,
## which stays English ("error: invalid value '0' for '--scale <FACTOR>': …").

# $text is what was typed, as it was typed.
input-not-a-number = “{ $text }” is not a number
# Infinity or "not a number" (NaN).
input-not-finite = must be a finite number
# A scale factor of 0 would turn every reading into the offset.
input-zero-scale = a scale of zero would erase the reading
# The alarm's low limit and its high limit.
input-low-not-below-high = the low limit must be below the high one
# An alarm limit: a number, or a number with a unit or a prefix such as
# 4980 mV, 10 kohm or 4.7k (kept as they are). $text is what was typed.
input-not-a-quantity = “{ $text }” is not a number, or a number with a unit such as 4980 mV or 4.7k
# The alarm's two limits were typed with units of different quantities,
# such as volts and amps.
input-limit-units-differ = the low and high limits must be in one unit
# The alarm's hysteresis band: a number in the limits' unit, or a percentage
# of the limit. $text is what was typed, as it was typed.
input-band-not-a-number = “{ $text }” is not a number or a percentage such as 1%
# A hysteresis band below zero.
input-band-negative = must be zero or more
# A hysteresis band typed with a unit, while the limits were typed in
# another unit or with none.
input-band-not-the-limits-unit = a band takes a unit only when the limits are typed in it
# A percentage band with a limit of 0, of which every percentage is 0.
input-percent-of-zero = a percentage of a limit of 0 is 0; give a value instead

## Why an exported file or a recording did not read: in dmm-gui's toast
## after "Import failed:" and the file, in dmm-cli after "Error:" and the
## file. Lower case, with no full stop. The backquotes (`) set off text
## from the file, or a name it must have, which stays as it is: keep them.
## A parser's own words ($detail) arrive in English.

# Where the file stopped: $line is a line number, $reason one of the
# reasons below.
read-error-at-line = line { $line }: { $reason }
read-error-empty = the file is empty
# A CSV export without its first row naming the columns.
read-error-no-header-row = no header row ({ $detail })
# $column is the name of a column every CSV export has, e.g. timestamp.
read-error-no-column = no `{ $column }` column
# A JSON export whose first line is not the one starting {"_metadata":.
read-error-no-metadata = no `_metadata` line ({ $detail })
# $text is what the file has where a reading's value should be.
read-error-not-a-value = `{ $text }` is not a value
# $text is a cell starting NCV: whose level is no number. NCV is
# non-contact voltage detection, as the meter prints it.
read-error-not-an-ncv-level = `{ $text }` is not an NCV level
# $text is the part of a flags cell that names no status flag.
read-error-not-a-flag = `{ $text }` is not a flag
# $text is what the file has where a marker's number should be.
read-error-not-a-marker-number = `{ $text }` is not a marker number
# $text is a timestamp from the file, or a recording's "# recorded:" line;
# RFC 3339 is the standard date format the files use.
read-error-not-a-date = `{ $text }` is not an RFC 3339 date: { $detail }

## The words clap puts around every page of dmm-cli's and dmm-gui's --help:
## its headings, what follows an option, and the help of the built-in -h,
## -V and help. They are the same on every page.

# The headings, each before its list.
help-usage = Usage:
help-commands = Commands:
help-arguments = Arguments:
help-options = Options:
# After an option's help, in brackets. $value is what the option is when not
# given, e.g. 500.
help-default = [default: { $value }]
# After an option's help, in brackets. $values is the values it takes,
# separated by commas.
help-possible-values = [possible values: { $values }]
# Before the list of values an option takes, each with what it does.
help-possible-values-heading = Possible values:
# What -h and --help do: on a command with more detail under --help, the two
# notes say how to see more or less.
help-flag = Print help
help-flag-short = Print help (see more with '--help')
help-flag-long = Print help (see a summary with '-h')
# What -V and --version do.
help-version-flag = Print version
# The help command, listed among the commands, and its argument.
help-command = Print this message or the help of the given subcommand(s)
help-command-subcommand = Print help for the subcommand(s)

## Mistakes on dmm-cli's and dmm-gui's command line: an unknown option, a
## missing command, a value the program doesn't take. Printed on the
## terminal as
##
##     error: invalid value 'xml' for '--format <FORMAT>'
##       [possible values: csv, json, replay]
##
##     Usage: dmm-cli read [OPTIONS]
##
##     For more information, try '--help'.
##
## The usage line's syntax stays English after its heading. Names in quotes
## ($arg, $value, $command, $names) are what the user typed or must type:
## they arrive as they are, sometimes coloured, and stay in the quotes. $arg
## is an option, often with its value's name, e.g. --format <FORMAT>.

# At the start of every message, as the terminal shows errors.
args-error = error:

# An option that takes no value after "=" was given without one.
args-equals-needed = equal sign is needed when assigning values to '{ $arg }'
# An option was given without its value.
args-value-required = a value is required for '{ $arg }' but none was supplied
# A value the option doesn't take. A list of the ones it takes may follow
# on the next line (args-possible-values).
args-invalid-value = invalid value '{ $value }' for '{ $arg }'
# The same, with the reason the value was refused. $reason may be English.
args-invalid-value-because = invalid value '{ $value }' for '{ $arg }': { $reason }
# Why a --device value was refused, as $reason above: no meter has that
# name.
device-unknown = no such device; --help lists them
# The values an option takes, on a line of their own under the error. $values
# is the list, separated by commas.
args-possible-values = [possible values: { $values }]
# A command the program doesn't have, e.g. 'lst'.
args-unrecognized-subcommand = unrecognized subcommand '{ $command }'
# Options that must be given, listed one per line under this.
args-missing-required = the following required arguments were not provided:
# The program was run without a command. $command is the program, e.g.
# dmm-cli. The commands follow on the next line (args-subcommands).
args-missing-subcommand = '{ $command }' requires a subcommand but one was not provided
# The commands, on a line of their own under the error. $values is the list,
# separated by commas.
args-subcommands = [subcommands: { $values }]
# A value after an option that takes no more.
args-unexpected-value = unexpected value '{ $value }' for '{ $arg }' found; no more were expected
# Too few values after an option. $needed and $given are numbers; $count is
# $given, for choosing the verb's form ([0] and [one]: one value or none).
args-too-few-values =
    { $count ->
        [0] { $needed } values required by '{ $arg }'; only { $given } was provided
        [one] { $needed } values required by '{ $arg }'; only { $given } was provided
       *[other] { $needed } values required by '{ $arg }'; only { $given } were provided
    }
# The wrong number of values after an option. $needed and $given are
# numbers; $count is $given, for choosing the verb's form.
args-wrong-number-of-values =
    { $count ->
        [0] { $needed } values required for '{ $arg }' but { $given } was provided
        [one] { $needed } values required for '{ $arg }' but { $given } was provided
       *[other] { $needed } values required for '{ $arg }' but { $given } were provided
    }
# An option the program doesn't have, or one this command doesn't take.
args-unexpected-argument = unexpected argument '{ $arg }' found
# An option given twice that can only be given once.
args-repeated = the argument '{ $arg }' cannot be used multiple times
# Two options, or an option and a command, that can't go together. $what is
# argument or subcommand; $name and $other are what the user typed.
args-conflict-with =
    { $what ->
        [subcommand] the subcommand '{ $name }' cannot be used with '{ $other }'
       *[argument] the argument '{ $name }' cannot be used with '{ $other }'
    }
# Two options, or an option and a command, that can't go together, with
# the others listed one per line under this. $what is argument or
# subcommand; $name is what the user typed.
args-conflict-with-list =
    { $what ->
        [subcommand] the subcommand '{ $name }' cannot be used with:
       *[argument] the argument '{ $name }' cannot be used with:
    }
# The same, when the others aren't named. $what is argument or
# subcommand; $name is what the user typed.
args-conflict-with-others =
    { $what ->
        [subcommand] the subcommand '{ $name }' cannot be used with one or more of the other specified arguments
       *[argument] the argument '{ $name }' cannot be used with one or more of the other specified arguments
    }

## Hints after the error.

# Before a hint, indented on its own line.
args-tip = tip:
# clap's hints that are whole sentences, after args-tip. A value that
# looks like an option, on a command that takes values: $value is what was
# typed, e.g. --x; $command is how to pass it, e.g. -- --x.
args-tip-pass-as-value = to pass '{ $value }' as a value, use '{ $command }'
# An option of a subcommand, typed before it: $command is the subcommand
# and the option, e.g. read --count.
args-tip-exists = '{ $command }' exists
# A subcommand typed after --, which makes it a value: $command is the
# subcommand; $dashes is --.
args-tip-remove-dashes = subcommand '{ $command }' exists; to use it, remove the '{ $dashes }' before it
# A name close to what was typed. $what is subcommand, argument or value;
# $names is one or more quoted names, separated by commas; $count is how
# many.
args-similar =
    { $what ->
        [subcommand]
            { $count ->
                [one] a similar subcommand exists: { $names }
               *[other] some similar subcommands exist: { $names }
            }
        [argument]
            { $count ->
                [one] a similar argument exists: { $names }
               *[other] some similar arguments exist: { $names }
            }
       *[value]
            { $count ->
                [one] a similar value exists: { $names }
               *[other] some similar values exist: { $names }
            }
    }
# The last line. $help is --help.
args-more-info = For more information, try '{ $help }'.
