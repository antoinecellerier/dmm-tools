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

config-file = Fichier de paramètres : { $path }
# After the path when no settings file is there yet.
config-file-missing = Fichier de paramètres : { $path } (pas encore créé)
# In place of a 'key = value' line, dim, for a setting the file doesn't
# hold. $key is the setting's name; $default is one of the config-default
# messages below, which say what applies then.
config-not-set = # { $key } n’est pas défini : { $default }
config-default-device-family = le multimètre connecté est détecté automatiquement
config-default-bluetooth = les adaptateurs et les multimètres Bluetooth sont recherchés
config-default-mock-mode = l’appareil simulé parcourt tous les modes
config-default-language = la langue du système est utilisée
config-default-bluetooth-device = le premier appareil Bluetooth reconnu à son nom est ouvert
# After the settings, dim, when the file holds settings of dmm-gui's too.
# $count is how many, 1 or more; --all is a command-line option, kept as it
# is.
config-gui-settings-count =
    { $count ->
        [one] # Paramètre propre à dmm-gui : { $count } (affiché avec --all)
       *[other] # Paramètres propres à dmm-gui : { $count } (affichés avec --all)
    }
# 'config show --all': before the rest of the file, printed as it is.
config-gui-settings = Paramètres propres à dmm-gui (modifiez-les dans dmm-gui) :

## 'config set' and 'config unset', each a line on its own.

# $key is the setting's name and $value what was saved, e.g. device_family
# and ut61eplus.
config-saved = Paramètre enregistré dans { $path } : { $key } = { $value }
# 'config unset', and 'config set language system'. $key is the setting's
# name.
config-removed = Paramètre { $key } supprimé de { $path }
# 'config unset' of a setting the file doesn't hold. $key is the setting's
# name.
config-already-unset = Le paramètre { $key } n’est pas défini dans { $path }
# After "Note:", when 'config set bluetooth_device' did not hear the device
# while scanning. $address is the address typed, e.g. AA:BB:CC:DD:EE:FF.
config-bluetooth-not-heard = L’appareil Bluetooth { $address } n’a pas été détecté, il est donc enregistré sous son adresse. Vérifiez qu’il est allumé.

## Why nothing was saved, after "Error:".

# This computer gives no folder to keep a settings file in.
config-no-path = Ce système ne fournit aucun dossier où enregistrer un fichier de paramètres.
# $error is the reason, in English, naming the file, e.g. "cannot parse
# /home/me/.config/dmm-tools/settings.json: EOF while parsing a string at
# line 1 column 22".
config-unreadable = Le fichier de paramètres n’a pas été modifié. Corrigez-le ou supprimez-le d’abord : { $error }
# $error is the system's reason, or the setting in the file that has a
# value of the wrong kind and what is wrong with it, in English, e.g.
# "bluetooth: invalid type: string "yes", expected a boolean".
config-save-failed = Impossible d’enregistrer le fichier { $path } : { $error }
# 'config set bluetooth_device' in a build that has no Bluetooth support.
config-no-bluetooth-build = Cette version n’intègre pas la prise en charge du Bluetooth et ne peut donc ouvrir aucun appareil Bluetooth.

## Why a value of 'config set bluetooth_device' was refused, in lower case
## and with no full stop, as it follows clap's "invalid value" line.

config-not-an-address = ce n’est pas une adresse Bluetooth (exécutez 'dmm-cli list' pour voir celles des appareils à portée)
