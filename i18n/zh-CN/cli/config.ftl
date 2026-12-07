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

config-file = 设置文件: { $path }
# After the path when no settings file is there yet.
config-file-missing = 设置文件: { $path } (尚未创建)
# In place of a 'key = value' line, dim, for a setting the file doesn't
# hold. $key is the setting's name; $default is one of the config-default
# messages below, which say what applies then.
config-not-set = # { $key } 未设置: { $default }
config-default-device-family = 自动检测已连接的万用表
config-default-bluetooth = 查找蓝牙适配器和万用表
config-default-mock-mode = 仿真设备循环切换所有模式
config-default-language = 采用系统语言
config-default-bluetooth-device = 打开按名称找到的第一个蓝牙设备
# After the settings, dim, when the file holds settings of dmm-gui's too.
# $count is how many, 1 or more; --all is a command-line option, kept as it
# is.
config-gui-settings-count = # dmm-gui 专用设置: { $count } 项 (使用 --all 显示)
# 'config show --all': before the rest of the file, printed as it is.
config-gui-settings = dmm-gui 专用设置 (请在 dmm-gui 中更改):

## 'config set' and 'config unset', each a line on its own.

# $key is the setting's name and $value what was saved, e.g. device_family
# and ut61eplus.
config-saved = 已将 { $key } = { $value } 保存到 { $path }
# 'config unset', and 'config set language system'. $key is the setting's
# name.
config-removed = 已从 { $path } 中删除 { $key }
# 'config unset' of a setting the file doesn't hold. $key is the setting's
# name.
config-already-unset = { $path } 中未设置 { $key }
# After "Note:", when 'config set bluetooth_device' did not hear the device
# while scanning. $address is the address typed, e.g. AA:BB:CC:DD:EE:FF.
config-bluetooth-not-heard = 扫描时没有检测到地址为 { $address } 的蓝牙设备，因此以地址作为名称保存。请确认该设备已开机。

## Why nothing was saved, after "Error:".

# This computer gives no folder to keep a settings file in.
config-no-path = 此系统上没有可存放设置文件的文件夹。
# $error is the reason, in English, naming the file, e.g. "cannot parse
# /home/me/.config/dmm-tools/settings.json: EOF while parsing a string at
# line 1 column 22".
config-unreadable = 设置文件未作改动。请先修复或删除该文件: { $error }
# $error is the system's reason, or the setting in the file that has a
# value of the wrong kind and what is wrong with it, in English, e.g.
# "bluetooth: invalid type: string "yes", expected a boolean".
config-save-failed = 无法保存 { $path }: { $error }
# 'config set bluetooth_device' in a build that has no Bluetooth support.
config-no-bluetooth-build = 此版本不支持蓝牙，无法打开蓝牙设备。

## Why a value of 'config set bluetooth_device' was refused, in lower case
## and with no full stop, as it follows clap's "invalid value" line.

config-not-an-address = 不是蓝牙地址，'dmm-cli list' 会列出蓝牙范围内设备的地址
