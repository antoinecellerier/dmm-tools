### Text both dmm-cli and dmm-gui show: the shared parts of their --help
### and the words clap puts around it, their command-line errors, the
### setup help when no meter is found, and the notices both print.
###
### Command lines, file paths and web addresses are never part of a message.
### Words in --flag form, and 'dmm-cli list', are typed by the user and stay
### as they are.

## The project page link: the last line of both binaries' --help, and the
## link in the GUI's top bar.

project-link = ヘルプとフィードバック
# $url is the project page's address.
project-link-line = { project-link }: { $url }

## The --device flag's long help, after the binary's own first line. The
## device list between the heading and the aliases is generated.

device-list-heading = デバイス:
# What the "auto" device does. Also its hover in the GUI's device list.
device-auto = 接続されているマルチメーターを検出する
# The "auto" row of the list: what the flag does when it isn't given.
device-auto-default = { device-auto } (既定)
device-aliases =
    別名も使用できる: ut61e+, ut61b, ut171a, ut181 など
    特殊文字を含む名前は引用符で囲む: --device 'ut61e+'
# Beside the simulated meters, in device lists.
device-no-hardware = ハードウェア不要

## How far a meter's support is verified, beside it in device lists.

stability-verified = 検証済み
stability-partly-verified = 一部検証済み
stability-experimental = 試験的
# Both binaries show it for a meter short of verified, each followed by its
# own way to help verify it.
# $model is the meter's name, e.g. "UNI-T UT8803".
# $stability is verified, partly-verified or experimental.
stability-warning =
    { $stability ->
        [verified] マルチメーター { $model } への対応は実機で検証済みです。
        [partly-verified] マルチメーター { $model } への対応は一部検証済みで、実機で確認されていないモードやコマンドがあります。
       *[experimental] マルチメーター { $model } への対応は試験的なもので、実機では検証されていません。
    }

## The help of options both binaries take, after the option in --help, as
## clap shows it: no full stop. Command lines ('dmm-cli list') and options
## (--adapter) stay as they are. Mock mode is the setting's name in
## dmm-gui's Settings, mock_mode its name in the settings file.

flag-adapter = 複数のアダプターに接続できるとき、特定のアダプターを選択する。'dmm-cli list' が表示する USB ケーブルのシリアル番号か HID パス、または Bluetooth アダプターかマルチメーターのアドレスを指定する
# dmm-cli's, on read, get and set: the mock dmm-gui saved counts too.
flag-mock-mode-cli = すべての測定モードを巡回する代わりに、シミュレーションのマルチメーターを 1 つのモードに固定する。--device mock、または設定に保存したシミュレーションのマルチメーターに適用される。指定しない場合は、設定ファイルの mock_mode (dmm-gui の [シミュレーション モード]) で固定される
# dmm-gui's: the mock picked in Settings counts too.
flag-mock-mode-gui = すべての測定モードを巡回する代わりに、シミュレーションのマルチメーターを 1 つのモードに固定する。--device mock、または [設定] で選択したシミュレーションのマルチメーターに適用される。今回の実行に限り、保存された [シミュレーション モード] 設定より優先される
# dmm-cli's: its 'list' command shows what is plugged in.
flag-no-bluetooth-cli = 今回の実行に限り Bluetooth スキャンをオフにする ('list' はケーブルのみを表示する)。保存済みの bluetooth 設定 (dmm-gui の [{ bluetooth-setting }]) より優先される。--adapter に指定したアドレスには通常どおり接続する
flag-no-bluetooth-gui = 今回の実行に限り Bluetooth スキャンをオフにする。[{ bluetooth-setting }] 設定より優先される。--adapter に指定したアドレスには通常どおり接続する
# dmm-cli's, beside --no-bluetooth.
flag-bluetooth-cli = 保存済みの bluetooth 設定 (dmm-gui の [{ bluetooth-setting }]) にかかわらず、今回の実行では Bluetooth アダプターとマルチメーターをスキャンする

## The rest of --mock-mode's long help, after flag-mock-mode-cli or
## flag-mock-mode-gui.

# $modes lists the mock's modes, separated by commas.
mock-mode-list = モード: { $modes }
# $example is a command line.
mock-mode-example = 例: { $example }

## Why a mock-only option was refused, after the option and the value as
## typed.

# The session's device, typed with --device or saved by dmm-gui, is not the
# mock.
mock-mode-mock-only = --mock-mode はシミュレーションのマルチメーターにのみ適用されます。--device mock を指定するか、--mock-mode を外して、もう一度実行してください。
mock-clock-mock-only = --mock-clock-scale と --mock-clock-preseed は、シミュレーションのマルチメーターとリプレイにのみ適用されます。--device mock または --replay を指定するか、クロックのオプションを外して、もう一度実行してください。

## A link's short name, where the meter is already named: the GUI's
## status line, the setup help's section labels.

link-usb-cable = USB ケーブル
link-bluetooth = Bluetooth

## The help shown when no meter was found: a title, then one section per
## link searched — a label line, then steps. The CLI prints them in a
## terminal, the GUI in a notice.

# No full stop: the CLI adds one, the GUI's notice titles carry none.
not-found-usb = USB ケーブルが見つかりません
not-found-usb-or-bluetooth = USB でも Bluetooth でもマルチメーターが見つかりません
# $address is a Bluetooth address or peripheral id.
not-found-bluetooth-at = { $address } の Bluetooth デバイスが見つかりません
# $model is the meter's name, e.g. "UNI-T UT60BT".
not-found-bluetooth-only = Bluetooth でマルチメーター { $model } が見つかりません
# A section's label line.
# $link is link-usb-cable or link-bluetooth.
# $check is setup-usb-check or setup-bluetooth-check.
setup-label = { $link }: { $check }
setup-usb-check = ケーブルが接続され、マルチメーターの電源が入っていることをご確認ください。
setup-bluetooth-check =
    { $host ->
        [phone] このスマートフォンの Bluetooth と、マルチメーターのデータ転送をオンにしてください。
       *[computer] このコンピューターの Bluetooth と、マルチメーターのデータ転送をオンにしてください。
    }
# After "Bluetooth:", when the search was switched off; how to switch it on
# follows as a step of its own.
setup-bluetooth-off-check = 検索されませんでした。
# Linux. Two command lines follow.
setup-usb-linux-rule = udev ルールがインストールされていることをご確認ください:
# Linux. The setup guide's address follows.
setup-usb-linux-replug = その後、ケーブルを接続し直してください。ディスプレイのないマシンでは、ルールにグループを指定してください:
# Windows. The quoted names are what Device Manager shows; use the names
# Windows shows in your language.
setup-usb-windows-open = ケーブルを接続した状態でデバイス マネージャーを開いてください:
setup-usb-windows-cp2110 = - [ヒューマン インターフェイス デバイス] の下に 'CP2110 USB to UART Bridge' が表示されている場合は、操作は必要ありません。
# UNVERIFIED Windows name
setup-usb-windows-input = - [ヒューマン インターフェイス デバイス] の下に 'USB 入力デバイス' が表示されている場合は、操作は必要ありません。
# The driver's download address follows.
setup-usb-windows-warning = - [ほかのデバイス] の下に黄色の警告アイコンが表示されている場合は、次の場所からドライバーをインストールしてください:
setup-usb-windows-nothing = - 何も表示されない場合は、別の USB ポートをお試しください。
# macOS. Name the settings as macOS shows them in your language.
setup-usb-macos-auto = ケーブルは自動的に認識されます (ドライバーは不要です)。
setup-usb-macos-privacy = デバイスが見つからない場合は、[システム設定] > [プライバシーとセキュリティ] > [入力監視] をご確認ください。
setup-bluetooth-adapter =
    { $host ->
        [phone] 両方ともオンになっている場合は、このスマートフォンの Bluetooth をオフにしてからもう一度オンにしてください。
       *[computer] 両方ともオンになっている場合は、アダプターをオフにしてからもう一度オンにしてください。
    }
setup-bluetooth-macos-privacy = [システム設定] > [プライバシーとセキュリティ] > [Bluetooth] で Bluetooth の使用を許可してください。
# The device catalog's address follows.
setup-bluetooth-catalog = 対応しているアダプターとマルチメーターの一覧は、デバイス カタログをご覧ください:
setup-bluetooth-scan = 'dmm-cli list' を実行すると、通信範囲内のアダプターとマルチメーターをスキャンできます。

## Notices both binaries show.

# The settings file names a meter this version has no entry for: a file a
# newer version wrote, or one edited by hand. $device is the id as the file
# holds it, e.g. ut62; $path is the file. dmm-gui shows it in a toast,
# dmm-cli after "Warning:" and before what to do.
saved-device-unknown = 設定ファイル { $path } で指定されているデバイス「{ $device }」は、このバージョンでは認識できないため、代わりにマルチメーターを検出します。
# The settings file's mock_mode (the setting's name in the file, kept as it
# is) names no scenario of the simulated meter. $given is the name as the
# file holds it. Each app follows it with what to do.
saved-mock-mode-unknown = 設定ファイルの mock_mode の値「{ $given }」はシミュレーション モードではないため、すべてのモードを巡回します。
# When the meter opened, other cables were there to open and the session
# took the first, with --adapter a command-line option kept as it is. $count
# is 2 or more. dmm-gui shows it in a toast, dmm-cli after "Warning:".
cables-at-open =
    { $host ->
        [phone] 使用できる USB ケーブルが { $count } 本接続されています。最初に見つかったケーブルを使用しています。
       *[computer] 使用できる USB ケーブルが { $count } 本接続されています。最初に見つかったケーブルを使用しています。別のケーブルを選択するには、--adapter を指定してください。
    }
# When the meter opened over Bluetooth, other adapters or meters matched as
# well and the session took the first, with --adapter a command-line option
# kept as it is. $count is 2 or more. $host as in cables-at-open.
bluetooth-tied =
    { $host ->
        [phone] 同程度に一致する Bluetooth アダプターまたはマルチメーターが { $count } 個あります。最初に見つかったものを使用しています。
       *[computer] 同程度に一致する Bluetooth アダプターまたはマルチメーターが { $count } 個あります。最初に見つかったものを使用しています。別のものを選択するには、'dmm-cli list' が表示するいずれかを --adapter に指定してください。
    }
# Follows cables-at-open when nothing tells those cables apart.
cables-no-reconnect =
    { $host ->
        [phone] これらのケーブルは区別できません。リンクが切断されるとそのまま接続が終了します。
       *[computer] これらのケーブルは区別できません。--adapter でケーブルのパスを指定しない限り、リンクが切断されるとそのまま接続が終了します。
    }
# A fact, then what to do about it, on one line: $first and $second are
# whole sentences from other messages. A language that writes no space
# between two sentences leaves it out.
sentence-pair = { $first }{ $second }
# The meter named another model than the one picked. $reported is the name
# it gave, e.g. UT161E; $picked the model picked, e.g. UNI-T UT61E+. Each
# app follows it with what to pick (choose-meter-gui, choose-meter-cli).
other-model = マルチメーターは選択した { $picked } ではなく「{ $reported }」と報告しています。
# The same when detection opened the meter, without hearing its name in
# time, as $picked; $reported as above.
other-model-detected = マルチメーターは「{ $reported }」と報告していますが、自動検出では { $picked } として接続されました。
# The meter's packets are another model's than the one it was opened as:
# $named is that model, e.g. ZOYI / ZOTEK ZT-5566SE; $opened the one opened,
# e.g. ZOYI / ZOTEK ZT-300AB. Each app follows it with what to pick.
other-data = マルチメーターから届いているのは、接続時の { $opened } ではなく { $named } のデータです。
# A meter with Bluetooth built in is open and reading, under a Bluetooth
# name this tool does not look for, said once. $meter is the meter, e.g.
# OWON CM2100B; $name the name it advertises. Each app follows it with how
# to report it.
unlisted-bluetooth-name = { $meter } の Bluetooth 名「{ $name }」は、このツールの検索対象に含まれていません。
# The meter sent data this tool doesn't read yet, said once per run. $meter
# is the meter, e.g. UNI-T UT61E+; $detail what it sent, in English, e.g.
# mode byte: 0x7f. Each app follows it with how to report it.
unrecognised-data = { $meter } から、このツールがまだ認識できないデータが届きました ({ $detail })。
# A cable or Bluetooth link is open but no meter on it identified itself.
# A notice title in the GUI; dmm-cli starts a sentence with it, naming the
# link after it (cli/connect.ftl).
no-meter-answered = 応答したマルチメーターはありません
# The meter picked or found has stopped answering. A notice title in the
# GUI; dmm-cli starts a sentence with it (cli/connect.ftl).
no-response = マルチメーターから応答がありません
# Why a dropped link is not reconnected. $count (2 or more) USB cables the
# open could take are plugged in, with no serial number of their own to tell
# them apart. Each binary follows it with what to do.
several-cables = 使用できる USB ケーブルが { $count } 本接続されていますが、区別できません。再接続すると、別のマルチメーターに接続してしまうおそれがあります。
# Why a dropped link is no longer being reopened: it stayed down for
# $minutes minutes, and the session has ended. A notice or the error that
# ended the run says what the last attempt found.
reconnect-gave-up = マルチメーターへのリンクが { $minutes } 分間切断されたままだったため、再接続を中止しました。
# While a dropped link is being reopened: its cable has gone and another is
# plugged in. Each binary follows it with how to use that other cable.
waiting-for-own-cable = 別の USB ケーブルが接続されていますが、元のケーブルが接続されるのを待っています。
# Under a reading the meter shows on its own screen only, its frames carrying
# none: a CMS or UT217's oscilloscope mode.
screen-only-reading = オシロスコープの測定値はマルチメーターのディスプレイでご確認ください。
# The GUI checkbox that lets a connection search over Bluetooth. The CLI
# reads the same setting, so its help names the checkbox too.
bluetooth-setting = Bluetooth デバイスを探す
# How dmm-cli switches the search on: after --no-bluetooth, and when the
# saved setting is off. The quoted command is typed, kept as it is.
bluetooth-off-cli-instead = --no-bluetooth の代わりに --bluetooth を指定してください。
bluetooth-off-cli-config = --bluetooth を指定するか、'dmm-cli config set bluetooth on' を実行して毎回探すようにしてください。
bluetooth-off-gui = [設定] (⚙) で [{ bluetooth-setting }] チェック ボックスをオンにしてください。
# What to check after the meter refused a mode or range switch, or did not
# take it. $setting is range (the input must be within the range too) or
# another setting.
switch-check-dial =
    { $setting ->
        [range] ファンクションスイッチの位置と、入力がレンジ内にあることをご確認ください。
       *[other] ファンクションスイッチの位置をご確認ください。
    }
# How to open the meter as the model it is, after a message saying it is
# another, in dmm-gui. $choice is entry ($model the meter to pick, e.g.
# OWON CMS061), entry-only (the same, when Auto-detect is what opened it),
# auto-detect, or own-model (nothing says which model: the user has to pick
# it). "Auto-detect" is the Device choice that finds the meter itself.
choose-meter-gui =
    { $choice ->
        [entry] [設定] (⚙) で { $model } または [自動検出] を選択してください。
        [entry-only] [設定] (⚙) で { $model } を選択してください。
        [auto-detect] [設定] (⚙) で [自動検出] を選択してください。
       *[own-model] [設定] (⚙) でマルチメーターの実際の機種を選択してください。
    }
# The same in dmm-cli: $choice as above, $id the --device value of the
# meter to pick, e.g. cms061; --device auto detects the meter.
choose-meter-cli =
    { $choice ->
        [entry] --device { $id } または --device auto を指定してください。
        [entry-only] --device { $id } を指定してください。
        [auto-detect] --device auto を指定してください。
       *[own-model] --device でマルチメーターの実際の機種を指定してください。機種の一覧は --help で確認できます。
    }

## What is connected, when an --adapter value matched nothing.

adapters-none = 現在接続されているデバイスはありません。
adapters-heading = 接続されているデバイス:
adapters-unavailable = 接続されているデバイスを確認するには、'dmm-cli list' を実行してください。
# $address is the value the user typed, written with colons, e.g. 12:34:56:78:9A:BC.
colonless-address-hint = Bluetooth アドレスの場合は、{ $address } のように記述してください。

## Why a number typed for a scale, an offset or an alarm was refused: the
## reason alone, in lower case and with no full stop. dmm-gui puts it after
## the field's name in a toast ("Invalid scale: …"); dmm-cli after the
## option and the value, at the end of a line from its command-line parser,
## which stays English ("error: invalid value '0' for '--scale <FACTOR>': …").

# $text is what was typed, as it was typed.
input-not-a-number = 「{ $text }」は数値ではありません
# Infinity or "not a number" (NaN).
input-not-finite = 有限の数値である必要があります
# A scale factor of 0 would turn every reading into the offset.
input-zero-scale = 倍率を 0 にすると測定値が消えます
# The alarm's low limit and its high limit.
input-low-not-below-high = 下限は上限より小さくする必要があります
# An alarm limit: a number, or a number with a unit or a prefix such as
# 4980 mV, 10 kohm or 4.7k (kept as they are). $text is what was typed.
input-not-a-quantity = 「{ $text }」は数値でも、4980 mV や 4.7k のような単位付きの数値でもありません
# The alarm's two limits were typed with units of different quantities,
# such as volts and amps.
input-limit-units-differ = 下限と上限は同じ単位で指定する必要があります
# The alarm's hysteresis band: a number in the limits' unit, or a percentage
# of the limit. $text is what was typed, as it was typed.
input-band-not-a-number = 「{ $text }」は数値でも、1% のようなパーセンテージでもありません
# A hysteresis band below zero.
input-band-negative = 0 以上である必要があります
# A hysteresis band typed with a unit, while the limits were typed in
# another unit or with none.
input-band-not-the-limits-unit = 単位を付けられるのは、上限と下限をその単位で入力した場合だけです
# A percentage band with a limit of 0, of which every percentage is 0.
input-percent-of-zero = 制限値が 0 のときはパーセンテージも常に 0 になるため、数値で指定してください

## Why an exported file or a recording did not read: in dmm-gui's toast
## after "Import failed:" and the file, in dmm-cli after "Error:" and the
## file. Lower case, with no full stop. The backquotes (`) set off text
## from the file, or a name it must have, which stays as it is: keep them.
## A parser's own words ($detail) arrive in English.

# Where the file stopped: $line is a line number, $reason one of the
# reasons below.
read-error-at-line = { $line } 行目: { $reason }
read-error-empty = ファイルが空です
# A CSV export without its first row naming the columns.
read-error-no-header-row = ヘッダー行がありません ({ $detail })
# $column is the name of a column every CSV export has, e.g. timestamp.
read-error-no-column = `{ $column }` 列がありません
# A JSON export whose first line is not the one starting {"_metadata":.
read-error-no-metadata = `_metadata` 行がありません ({ $detail })
# $text is what the file has where a reading's value should be.
read-error-not-a-value = `{ $text }` は値ではありません
# $text is a cell starting NCV: whose level is no number. NCV is
# non-contact voltage detection, as the meter prints it.
read-error-not-an-ncv-level = `{ $text }` は NCV レベルではありません
# $text is the part of a flags cell that names no status flag.
read-error-not-a-flag = `{ $text }` はステータス フラグではありません
# $text is what the file has where a marker's number should be.
read-error-not-a-marker-number = `{ $text }` はマーカー番号ではありません
# $text is a timestamp from the file, or a recording's "# recorded:" line;
# RFC 3339 is the standard date format the files use.
read-error-not-a-date = `{ $text }` は RFC 3339 形式の日付ではありません: { $detail }

## The words clap puts around every page of dmm-cli's and dmm-gui's --help:
## its headings, what follows an option, and the help of the built-in -h,
## -V and help. They are the same on every page.

# The headings, each before its list.
help-usage = 使用法:
help-commands = コマンド:
help-arguments = 引数:
help-options = オプション:
# After an option's help, in brackets. $value is what the option is when not
# given, e.g. 500.
help-default = [既定値: { $value }]
# After an option's help, in brackets. $values is the values it takes,
# separated by commas.
help-possible-values = [指定可能な値: { $values }]
# Before the list of values an option takes, each with what it does.
help-possible-values-heading = 指定可能な値:
# What -h and --help do: on a command with more detail under --help, the two
# notes say how to see more or less.
help-flag = ヘルプを表示する
help-flag-short = ヘルプを表示する (詳しくは '--help')
help-flag-long = ヘルプを表示する (概要は '-h')
# What -V and --version do.
help-version-flag = バージョンを表示する
# The help command, listed among the commands, and its argument.
help-command = このメッセージ、または指定したサブコマンドのヘルプを表示する
help-command-subcommand = 指定したサブコマンドのヘルプを表示する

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
args-error = エラー:

# An option that takes no value after "=" was given without one.
args-equals-needed = '{ $arg }' に値を指定するには等号が必要です
# An option was given without its value.
args-value-required = '{ $arg }' には値が必要ですが、指定されていません
# A value the option doesn't take. A list of the ones it takes may follow
# on the next line (args-possible-values).
args-invalid-value = '{ $arg }' には値 '{ $value }' を使用できません
# The same, with the reason the value was refused. $reason may be English.
args-invalid-value-because = '{ $arg }' には値 '{ $value }' を使用できません: { $reason }
# Why a --device value was refused, as $reason above: no meter has that
# name.
device-unknown = 不明なデバイスです。--help で一覧を確認できます
# The values an option takes, on a line of their own under the error. $values
# is the list, separated by commas.
args-possible-values = [指定可能な値: { $values }]
# A command the program doesn't have, e.g. 'lst'.
args-unrecognized-subcommand = サブコマンド '{ $command }' は認識されません
# Options that must be given, listed one per line under this.
args-missing-required = 次の必須の引数が指定されていません:
# The program was run without a command. $command is the program, e.g.
# dmm-cli. The commands follow on the next line (args-subcommands).
args-missing-subcommand = '{ $command }' にはサブコマンドが必要ですが、指定されていません
# The commands, on a line of their own under the error. $values is the list,
# separated by commas.
args-subcommands = [サブコマンド: { $values }]
# A value after an option that takes no more.
args-unexpected-value = '{ $arg }' に予期しない値 '{ $value }' があります (これ以上の値は指定できません)
# Too few values after an option. $needed and $given are numbers; $count is
# $given, for choosing the verb's form ([0] and [one]: one value or none).
args-too-few-values = '{ $arg }' には { $needed } 個の値が必要ですが、{ $given } 個しか指定されていません
# The wrong number of values after an option. $needed and $given are
# numbers; $count is $given, for choosing the verb's form.
args-wrong-number-of-values = '{ $arg }' には { $needed } 個の値が必要ですが、{ $given } 個指定されています
# An option the program doesn't have, or one this command doesn't take.
args-unexpected-argument = 予期しない引数 '{ $arg }' があります
# An option given twice that can only be given once.
args-repeated = 引数 '{ $arg }' は複数回指定できません
# Two options, or an option and a command, that can't go together. $what is
# argument or subcommand; $name and $other are what the user typed.
args-conflict-with =
    { $what ->
        [subcommand] サブコマンド '{ $name }' は '{ $other }' と同時に使用できません
       *[argument] 引数 '{ $name }' は '{ $other }' と同時に使用できません
    }
# Two options, or an option and a command, that can't go together, with
# the others listed one per line under this. $what is argument or
# subcommand; $name is what the user typed.
args-conflict-with-list =
    { $what ->
        [subcommand] サブコマンド '{ $name }' は次のものと同時に使用できません:
       *[argument] 引数 '{ $name }' は次のものと同時に使用できません:
    }
# The same, when the others aren't named. $what is argument or
# subcommand; $name is what the user typed.
args-conflict-with-others =
    { $what ->
        [subcommand] サブコマンド '{ $name }' は、指定されたほかの引数のいずれかと同時に使用できません
       *[argument] 引数 '{ $name }' は、指定されたほかの引数のいずれかと同時に使用できません
    }

## Hints after the error.

# Before a hint, indented on its own line.
args-tip = ヒント:
# clap's hints that are whole sentences, after args-tip. A value that
# looks like an option, on a command that takes values: $value is what was
# typed, e.g. --x; $command is how to pass it, e.g. -- --x.
args-tip-pass-as-value = '{ $value }' を値として渡すには '{ $command }' と指定してください
# An option of a subcommand, typed before it: $command is the subcommand
# and the option, e.g. read --count.
args-tip-exists = '{ $command }' があります
# A subcommand typed after --, which makes it a value: $command is the
# subcommand; $dashes is --.
args-tip-remove-dashes = サブコマンド '{ $command }' があります。使用するには、前にある '{ $dashes }' を削除してください
# A name close to what was typed. $what is subcommand, argument or value;
# $names is one or more quoted names, separated by commas; $count is how
# many.
args-similar =
    { $what ->
        [subcommand] 似たサブコマンドがあります: { $names }
        [argument] 似た引数があります: { $names }
       *[value] 似た値があります: { $names }
    }
# The last line. $help is --help.
args-more-info = 詳しくは '{ $help }' をお試しください。
