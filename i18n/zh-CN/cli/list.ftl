### What 'dmm-cli list' prints around the devices it finds. Each device line
### (its path or address, chip, product and serial number, as the system
### reports them) is on the standard output and stays as it is; --adapter
### takes those values. The rest goes to the terminal's error stream.

## While listing.

# Dim, before the radio scan, which takes a few seconds.
list-scanning = 正在扫描蓝牙设备…
# A Bluetooth adapter the system has paired that the scan didn't hear, dim,
# after the line's number in brackets. $device is the device as listed, e.g.
# "AA:BB:CC:DD:EE:FF [Bluetooth] — UT-D07B"; keep it first.
list-not-heard = { $device }，已配对但未检测到信号: 请确认已开机

## Nothing was found: one of these, in yellow, then the setup steps for each
## link searched (shared.ftl).

list-none-found = 找不到设备。
# Paired Bluetooth adapters are listed above, but the scan heard none.
list-none-heard = 蓝牙范围内没有检测到设备。

## The radio scan found no adapter or meter this tool knows by name, but
## heard other named devices: this heading, one line per device (what
## --adapter takes, then its name, as the system reports them), then how to
## open one. A meter that goes by an unexpected name is among them.

list-unrecognised-heading = 扫描到的其他蓝牙设备:
# --device <id> and --adapter are command-line options, kept as they are;
# each device's line starts with its address. $url is the issue tracker.
list-unrecognised-open = 如果其中有你的万用表，请传入 --device <id> (--help 会列出所有 id)，并在 --adapter 后加上该设备的地址来打开。另请在 { $url } 报告设备名称，以便本工具今后能找到这台万用表。

## Dim, under a listing of more than one device.

# $selector is the option as typed, --adapter <serial-path-or-address>.
list-select-tip = 提示: 使用 { $selector } 选择特定设备
