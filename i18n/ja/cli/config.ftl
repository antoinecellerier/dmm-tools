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

config-file = 設定ファイル: { $path }
# After the path when no settings file is there yet.
config-file-missing = 設定ファイル: { $path } (まだ作成されていません)
# In place of a 'key = value' line, dim, for a setting the file doesn't
# hold. $key is the setting's name; $default is one of the config-default
# messages below, which say what applies then.
config-not-set = # { $key } は設定されていません: { $default }
config-default-device-family = 接続されたマルチメーターを検出します
config-default-bluetooth = Bluetooth アダプターとマルチメーターを探します
config-default-mock-mode = シミュレーションのマルチメーターがすべてのモードを巡回します
config-default-language = システムの言語を使用します
config-default-bluetooth-device = 名前で最初に見つかった Bluetooth デバイスに接続します
# After the settings, dim, when the file holds settings of dmm-gui's too.
# $count is how many, 1 or more; --all is a command-line option, kept as it
# is.
config-gui-settings-count = # dmm-gui 独自の設定: { $count } 件 (--all で表示されます)
# 'config show --all': before the rest of the file, printed as it is.
config-gui-settings = dmm-gui 独自の設定 (変更は dmm-gui で行ってください):

## 'config set' and 'config unset', each a line on its own.

# $key is the setting's name and $value what was saved, e.g. device_family
# and ut61eplus.
config-saved = { $key } = { $value } を { $path } に保存しました
# 'config unset', and 'config set language system'. $key is the setting's
# name.
config-removed = { $path } から { $key } を削除しました
# 'config unset' of a setting the file doesn't hold. $key is the setting's
# name.
config-already-unset = { $path } には { $key } が設定されていません
# After "Note:", when 'config set bluetooth_device' did not hear the device
# while scanning. $address is the address typed, e.g. AA:BB:CC:DD:EE:FF.
config-bluetooth-not-heard = { $address } の Bluetooth デバイスが検出されなかったため、アドレスのまま保存します。デバイスの電源が入っていることをご確認ください。

## Why nothing was saved, after "Error:".

# This computer gives no folder to keep a settings file in.
config-no-path = このシステムには、設定ファイルを保存するフォルダーがありません。
# $error is the reason, in English, naming the file, e.g. "cannot parse
# /home/me/.config/dmm-tools/settings.json: EOF while parsing a string at
# line 1 column 22".
config-unreadable = 設定ファイルは変更されていません。先にファイルを修正するか削除してください: { $error }
# $error is the system's reason, or the setting in the file that has a
# value of the wrong kind and what is wrong with it, in English, e.g.
# "bluetooth: invalid type: string "yes", expected a boolean".
config-save-failed = { $path } を保存できませんでした: { $error }
# 'config set bluetooth_device' in a build that has no Bluetooth support.
config-no-bluetooth-build = このビルドは Bluetooth に対応していないため、Bluetooth デバイスに接続できません。

## Why a value of 'config set bluetooth_device' was refused, in lower case
## and with no full stop, as it follows clap's "invalid value" line.

config-not-an-address = Bluetooth アドレスではありません。通信範囲内のデバイスのアドレスは 'dmm-cli list' で確認できます
