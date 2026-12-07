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

config-file = Arquivo de configurações: { $path }
# After the path when no settings file is there yet.
config-file-missing = Arquivo de configurações: { $path } (ainda não existe)
# In place of a 'key = value' line, dim, for a setting the file doesn't
# hold. $key is the setting's name; $default is one of the config-default
# messages below, which say what applies then.
config-not-set = # { $key } não tem valor salvo: { $default }
config-default-device-family = o multímetro conectado é detectado
config-default-bluetooth = a procura inclui adaptadores e multímetros Bluetooth
config-default-mock-mode = o dispositivo simulado percorre todos os modos
config-default-language = vale o idioma do sistema
config-default-bluetooth-device = é aberto o primeiro dispositivo Bluetooth encontrado pelo nome
# After the settings, dim, when the file holds settings of dmm-gui's too.
# $count is how many, 1 or more; --all is a command-line option, kept as it
# is.
config-gui-settings-count =
    { $count ->
        [one] # { $count } configuração própria do dmm-gui (use --all para exibi-la)
       *[other] # { $count } configurações próprias do dmm-gui (use --all para exibi-las)
    }
# 'config show --all': before the rest of the file, printed as it is.
config-gui-settings = Configurações próprias do dmm-gui (altere-as no dmm-gui):

## 'config set' and 'config unset', each a line on its own.

# $key is the setting's name and $value what was saved, e.g. device_family
# and ut61eplus.
config-saved = Configuração salva em { $path }: { $key } = { $value }
# 'config unset', and 'config set language system'. $key is the setting's
# name.
config-removed = Configuração { $key } removida de { $path }
# 'config unset' of a setting the file doesn't hold. $key is the setting's
# name.
config-already-unset = A configuração { $key } não está salva em { $path }
# After "Note:", when 'config set bluetooth_device' did not hear the device
# while scanning. $address is the address typed, e.g. AA:BB:CC:DD:EE:FF.
config-bluetooth-not-heard = O dispositivo Bluetooth no endereço { $address } não foi detectado; por isso, foi salvo com o endereço no lugar do nome. Verifique se ele está ligado.

## Why nothing was saved, after "Error:".

# This computer gives no folder to keep a settings file in.
config-no-path = Este sistema não oferece uma pasta para guardar o arquivo de configurações.
# $error is the reason, in English, naming the file, e.g. "cannot parse
# /home/me/.config/dmm-tools/settings.json: EOF while parsing a string at
# line 1 column 22".
config-unreadable = O arquivo de configurações foi mantido como está. Corrija-o ou exclua-o primeiro: { $error }
# $error is the system's reason, or the setting in the file that has a
# value of the wrong kind and what is wrong with it, in English, e.g.
# "bluetooth: invalid type: string "yes", expected a boolean".
config-save-failed = Não foi possível salvar { $path }: { $error }
# 'config set bluetooth_device' in a build that has no Bluetooth support.
config-no-bluetooth-build = Esta versão não tem suporte a Bluetooth e, portanto, não abre nenhum dispositivo Bluetooth.

## Why a value of 'config set bluetooth_device' was refused, in lower case
## and with no full stop, as it follows clap's "invalid value" line.

config-not-an-address = não é um endereço Bluetooth; 'dmm-cli list' exibe os endereços dos dispositivos ao alcance
