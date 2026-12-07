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

config-file = Archivo de configuración: { $path }
# After the path when no settings file is there yet.
config-file-missing = Archivo de configuración: { $path } (aún no existe)
# In place of a 'key = value' line, dim, for a setting the file doesn't
# hold. $key is the setting's name; $default is one of the config-default
# messages below, which say what applies then.
config-not-set = # { $key } sin definir: { $default }
config-default-device-family = se detecta el multímetro conectado
config-default-bluetooth = se buscan adaptadores y multímetros Bluetooth
config-default-mock-mode = el dispositivo simulado recorre todos los modos
config-default-language = se usa el idioma del sistema
config-default-bluetooth-device = se abre el primer dispositivo Bluetooth que se reconozca por su nombre
# After the settings, dim, when the file holds settings of dmm-gui's too.
# $count is how many, 1 or more; --all is a command-line option, kept as it
# is.
config-gui-settings-count =
    { $count ->
        [one] # Ajustes propios de dmm-gui: { $count } (--all lo muestra)
       *[other] # Ajustes propios de dmm-gui: { $count } (--all los muestra)
    }
# 'config show --all': before the rest of the file, printed as it is.
config-gui-settings = Ajustes propios de dmm-gui (cámbialos en dmm-gui):

## 'config set' and 'config unset', each a line on its own.

# $key is the setting's name and $value what was saved, e.g. device_family
# and ut61eplus.
config-saved = Se guardó { $key } = { $value } en { $path }
# 'config unset', and 'config set language system'. $key is the setting's
# name.
config-removed = Se quitó { $key } de { $path }
# 'config unset' of a setting the file doesn't hold. $key is the setting's
# name.
config-already-unset = No hay ningún valor de { $key } en { $path }
# After "Note:", when 'config set bluetooth_device' did not hear the device
# while scanning. $address is the address typed, e.g. AA:BB:CC:DD:EE:FF.
config-bluetooth-not-heard = No se detectó el dispositivo Bluetooth { $address }, así que se guarda con su dirección como nombre. Comprueba que esté encendido.

## Why nothing was saved, after "Error:".

# This computer gives no folder to keep a settings file in.
config-no-path = Este sistema no ofrece ninguna carpeta donde guardar el archivo de configuración.
# $error is the reason, in English, naming the file, e.g. "cannot parse
# /home/me/.config/dmm-tools/settings.json: EOF while parsing a string at
# line 1 column 22".
config-unreadable = El archivo de configuración no se modificó. Corrígelo o elimínalo primero: { $error }
# $error is the system's reason, or the setting in the file that has a
# value of the wrong kind and what is wrong with it, in English, e.g.
# "bluetooth: invalid type: string "yes", expected a boolean".
config-save-failed = No se pudo guardar { $path }: { $error }
# 'config set bluetooth_device' in a build that has no Bluetooth support.
config-no-bluetooth-build = Esta compilación no admite Bluetooth, así que no abre ningún dispositivo Bluetooth.

## Why a value of 'config set bluetooth_device' was refused, in lower case
## and with no full stop, as it follows clap's "invalid value" line.

config-not-an-address = no es una dirección Bluetooth; 'dmm-cli list' muestra las de los dispositivos al alcance
