### What 'dmm-cli config' prints: the settings file both dmm-cli and
### dmm-gui read, shown, and one of its settings saved or removed.
###
### The settings' names (device_family, bluetooth, mock_mode, language,
### bluetooth_device) and their values are typed by the user and stay as
### they are, as do the 'key = value' lines of 'config show' and what
### 'config get' prints. Words in --flag form and command lines are kept
### too. $path is where the settings file is on this computer, e.g.
### /home/me/.config/dmm-tools/settings.json.

## 'config show'.

config-file = Settings file: { $path }
# After the path when no settings file is there yet.
config-file-missing = Settings file: { $path } (not there yet)
# In place of a 'key = value' line, dim, for a setting the file doesn't
# hold. $key is the setting's name; $default is one of the config-default
# messages below, which say what applies then.
config-not-set = # { $key } is not set: { $default }
config-default-device-family = the connected meter is detected
config-default-bluetooth = Bluetooth adapters and meters are looked for
config-default-mock-mode = the mock device cycles through every mode
config-default-language = the system's language
config-default-bluetooth-device = the first Bluetooth device found by name is opened
# After the settings, dim, when the file holds settings of dmm-gui's too.
# $count is how many, 1 or more; --all is a command-line option, kept as it
# is.
config-gui-settings-count =
    { $count ->
        [one] # dmm-gui's own settings: { $count } (--all shows it)
       *[other] # dmm-gui's own settings: { $count } (--all shows them)
    }
# 'config show --all': before the rest of the file, printed as it is.
config-gui-settings = dmm-gui's own settings (change them in dmm-gui):

## 'config set' and 'config unset', each a line on its own.

# $key is the setting's name and $value what was saved, e.g. device_family
# and ut61eplus.
config-saved = Saved { $key } = { $value } in { $path }
# 'config unset', and 'config set language system'. $key is the setting's
# name.
config-removed = Removed { $key } from { $path }
# 'config unset' of a setting the file doesn't hold. $key is the setting's
# name.
config-already-unset = { $key } is not set in { $path }
# After "Note:", when 'config set bluetooth_device' did not hear the device
# while scanning. $address is the address typed, e.g. AA:BB:CC:DD:EE:FF.
config-bluetooth-not-heard = No Bluetooth device was heard at { $address }, so it is saved under its address. Check it is switched on.

## Why nothing was saved, after "Error:".

# This computer gives no folder to keep a settings file in.
config-no-path = There is no folder for a settings file on this system.
# $error is the reason, in English, naming the file, e.g. "cannot parse
# /home/me/.config/dmm-tools/settings.json: EOF while parsing a string at
# line 1 column 22".
config-unreadable = The settings file was left as it is. Fix it or delete it first: { $error }
# $error is the system's reason, or the setting in the file that has a
# value of the wrong kind and what is wrong with it, in English, e.g.
# "bluetooth: invalid type: string "yes", expected a boolean".
config-save-failed = Could not save { $path }: { $error }
# 'config set bluetooth_device' in a build that has no Bluetooth support.
config-no-bluetooth-build = This build has no Bluetooth support, so it opens no Bluetooth device.

## Why a value of 'config set bluetooth_device' was refused, in lower case
## and with no full stop, as it follows clap's "invalid value" line.

config-not-an-address = not a Bluetooth address; 'dmm-cli list' prints the ones in range
