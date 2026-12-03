### What 'dmm-cli list' prints around the devices it finds. Each device line
### (its path or address, chip, product and serial number, as the system
### reports them) is on the standard output and stays as it is; --adapter
### takes those values. The rest goes to the terminal's error stream.

## While listing.

# Dim, before the radio scan, which takes a few seconds.
list-scanning = Bluetooth でスキャン中…
# A Bluetooth adapter the system has paired that the scan didn't hear, dim,
# after the line's number in brackets. $device is the device as listed, e.g.
# "AA:BB:CC:DD:EE:FF [Bluetooth] — UT-D07B"; keep it first.
list-not-heard = { $device }: ペアリング済みですが、スキャンで検出されません。電源が入っているかご確認ください。

## Nothing was found: one of these, in yellow, then the setup steps for each
## link searched (shared.ftl).

list-none-found = デバイスが見つかりません。
# Paired Bluetooth adapters are listed above, but the scan heard none.
list-none-heard = 通信範囲内で応答したデバイスはありません。

## The radio scan found no adapter or meter this tool knows by name, but
## heard other named devices: this heading, one line per device (what
## --adapter takes, then its name, as the system reports them), then how to
## open one. A meter that goes by an unexpected name is among them.

list-unrecognised-heading = スキャンで検出されたほかの Bluetooth デバイス:
# --device <id> and --adapter are command-line options, kept as they are;
# each device's line starts with its address. $url is the issue tracker.
list-unrecognised-open = この中に使用するマルチメーターがあれば、--device <id> に加えて、--adapter にそのアドレスを指定して接続してください (ID の一覧は --help で確認できます)。また、このツールの検索対象に追加できるよう、その名前を { $url } で報告してください。

## Dim, under a listing of more than one device.

# $selector is the option as typed, --adapter <serial-path-or-address>.
list-select-tip = ヒント: 特定のデバイスを選択するには { $selector } を使用してください
