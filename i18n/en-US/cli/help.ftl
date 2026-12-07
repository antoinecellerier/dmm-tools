### The parts of dmm-cli's --help built as it runs: the first line of the
### help of --device, which goes on with a list made from the meters, and
### the notes after the options. What each command and option
### does is in cli-help.ftl.
###
### Words in --flag form, setting names (device_family, mock_mode) and
### environment variables (RUST_LOG, LANG) are typed by the user and stay as
### they are. Command lines, file paths and values arrive as variables.

## --device's help: what -h shows, and the first line of what --help
## shows, before the list of devices.

# $path is where the settings file is on this computer, e.g.
# /home/me/.config/dmm-tools/settings.json; completion scripts get the
# words "the settings file" instead.
help-device = Device to connect to [auto, ut61eplus, ut8803, ut171, ut181a, mock, ...]. If omitted, falls back to `device_family` in { $path } (set by 'dmm-cli config' or dmm-gui), then to `auto`, which detects the connected meter
# Before the list of devices.
help-device-intro = Device to connect to.

## 'dmm-cli config set device_family --help' and 'config set mock_mode
## --help': the line before the list of devices, and before the list of mock
## modes. --device and --mock-mode are command-line options, kept as they
## are.

help-config-device-intro = A device id as --device takes it, or `auto` to detect the connected meter.
help-config-mock-mode-intro = A mock mode as --mock-mode takes it.

## After the options of dmm-cli -h.

help-see-long-help = Run with --help for the full list of supported devices and the shared-settings file path.
# $setting is NO_COLOR=1.
help-no-color = Set { $setting } to disable colored output.

## After the options of dmm-cli --help: two sections, each a heading in
## capitals and indented lines. clap doesn't wrap these lines: keep them
## short.

help-configuration = CONFIGURATION:
# The settings file's path follows on the next line.
help-settings-file = Settings file (shared with dmm-gui):
# Where --device comes from when the command line doesn't give it: three
# numbered lines in order.
help-device-precedence = --device precedence:
help-precedence-flag = Command-line flag
help-precedence-settings = device_family from the settings file above
help-precedence-auto = auto — detect the connected meter
help-environment = ENVIRONMENT:
# Beside RUST_LOG; each line of the message is a line of the help. $filter
# is the filter that shows everything the library sends and receives.
help-env-rust-log =
    Log filter. Unset, dmm_lib warnings and all errors are shown.
    Use `{ $filter }` for wire-level debugging.
# Beside NO_COLOR.
help-env-no-color = Set to 1 to disable colored terminal output.
# Beside LANGUAGE; each line of the message is a line of the help. The
# variable names stay as they are. On macOS and Windows the system's
# language applies instead.
help-env-language =
    Language of messages and help on Linux, as gettext reads it:
    LANGUAGE, then LC_ALL, LC_MESSAGES, LANG. Debian and Ubuntu
    desktops set LANGUAGE, which wins over LANG.
# Beside LC_ALL; each line of the message is a line of the help. C and
# POSIX are the locale names that mean English, on every system.
help-env-lc-all =
    C or POSIX in the first set of LC_ALL, LC_MESSAGES and LANG
    means English, whatever LANGUAGE says.

## After the options of dmm-cli completions --help. The command line for
## each shell follows.

help-completions-install = Install completions for your shell:
