### dmm-cli's --help: what each command and option does.
###
### Generated from the doc comments in crates/dmm-cli/src/cli.rs by
### `UPDATE_L10N=1 cargo test -p dmm-cli cli_help_ftl`: edit those, not this
### file. The run names each ID whose English changed. When the meaning changed
### too, delete that message from every language's cli-help.ftl, so it shows in
### English until it is translated again.
###
### IDs follow the command tree: read.about is what the read command does,
### read--interval-ms.help what its --interval-ms option does. clap wraps each
### paragraph to the terminal's width: keep a paragraph on one line. Option
### names (--device), values (auto, mock) and command lines ('dmm-cli list')
### stay as they are. clap's own words around these texts (Usage:, Options:,
### [default: …], [possible values: …]) are in shared.ftl.

# dmm-cli
dmm-cli =
    .about = USB または Bluetooth で接続するデジタル マルチメーター用の CLI ツール
# dmm-cli --lang
dmm-cli--lang =
    .help = メッセージとヘルプの言語。システムの言語を使うには `system` を指定する。省略すると設定ファイルの `language` ('dmm-cli config' または dmm-gui の [言語] 行で設定)、次にシステムの言語を使用する
# dmm-cli list
list =
    .about = 接続されている USB ケーブルと、通信範囲内の Bluetooth アダプターおよびマルチメーターを一覧表示する
# dmm-cli info
info =
    .about = 接続してデバイス情報を表示する
# dmm-cli read
read =
    .about = 測定値を連続して読み取る
# dmm-cli read --interval-ms
read--interval-ms =
    .help = 指定した間隔 (ミリ秒) ごとに最大 1 件の測定値を保持する (0 = マルチメーターが送るすべての測定値)
# dmm-cli read --format
# .value-… says what that value does, in --help's list of values.
read--format =
    .help = 出力形式 [既定値: text、または -o の拡張子が示す形式]
    .value-replay = マルチメーターが送ったフレームそのもの (--replay で再生できる)
# dmm-cli read --output
read--output =
    .help = 出力ファイル (指定しない場合は標準出力)。名前なしで指定すると、マルチメーター、モード、実行開始時刻からファイル名を付ける
# dmm-cli read --marked-only
read--marked-only =
    .help = マーカーの付いた測定値だけを書き出す。対象は、--import や --replay のファイルにあるマーカーと、--alarm-high/-low のアラームで付いたマーカー。マーカーの付いた測定値がなければ何も書き出さない
# dmm-cli read --count
read--count =
    .help = 測定値の件数 (0 = 無制限。Ctrl+C か --replay ファイルの終わりで停止する)
# dmm-cli read --no-reconnect
read--no-reconnect =
    .help = マルチメーターとのリンクが切断されたら、再接続せずに実行を終了する
# dmm-cli read --integrate
read--integrate =
    .help = 時間積分の累計を表示する (電流モードでは電荷、電圧では V·s)
# dmm-cli read --scale
read--scale =
    .help = 基本単位 (V, A, Ω, …) で取得した測定値に FACTOR を掛ける。10 mV/A のクランプは --scale 100、100:1 のプローブは --scale 100
# dmm-cli read --offset
read--offset =
    .help = スケーリング後に VALUE を加える (--scale 1.8 と組み合わせて 32 を加えると、°C が °F になる)
# dmm-cli read --unit
read--unit =
    .help = スケーリングした測定値に、マルチメーターの基本単位の代わりにこの単位を付ける。数値は換算されないため、接頭辞は --scale で合わせる。10 mV/A のクランプを mA で表示する場合は --scale 100000 --unit mA
# dmm-cli read --alarm-high
read--alarm-high =
    .help = 測定値が VALUE を上回ったときに警告する。VALUE は基本単位 (V, A, Ω, …) で指定し、スケーリングした測定値では --unit の単位で指定する。4980mV や 10kohm のように単位を付けると、その物理量の測定値だけがアラームの対象になる。4.7k のように接頭辞だけを付けた場合は、値に倍率が掛かるだけになる
# dmm-cli read --alarm-low
read--alarm-low =
    .help = 測定値が VALUE を下回ったときに警告する (--alarm-high と同様)
# dmm-cli read --alarm-hysteresis
read--alarm-hysteresis =
    .help = 同じ制限値で再びアラームが鳴るまでに、測定値が内側へ戻る必要のある幅。制限値と同じ単位の値、または制限値に対する割合 (`1%`) で指定する [既定値: マルチメーターの最終桁の数カウント]
# dmm-cli read --alarm-bell
read--alarm-bell =
    .help = アラームのたびに端末のベルを鳴らす
# dmm-cli read --replay
read--replay =
    .help = マルチメーターを開く代わりに、--format replay で書き出したファイルを再生する。ファイルの終わりで終了する
# dmm-cli read --import
read--import =
    .help = マルチメーターを開く代わりに、エクスポートした CSV, JSON またはリプレイ ファイルを待たずに読み込む。変換や概要の表示に使う
# dmm-cli command
command =
    .about = マルチメーターにボタン操作のコマンドを送信する。引数なしで実行すると、選択したデバイスで使用できるコマンドを一覧表示する
# dmm-cli command <ACTION>
command--action =
    .help = コマンド名 (引数なしで実行すると、使用できるコマンドを表示する)
# dmm-cli get
get =
    .about = マルチメーターの各設定について、現在の状態から切り替えられる値を一覧表示する。引数なしで実行すると、選択肢のあるすべての設定を表示する
# dmm-cli get <SETTING>
get--setting =
    .help = 一覧表示する設定 (省略するとすべて)
# dmm-cli get --format
get--format =
    .help = 出力形式
# dmm-cli set
set =
    .about = マルチメーターに触れずに設定を 1 つ切り替える。値を指定せずに実行すると、その設定で現在の状態から選べる値を一覧表示する
# dmm-cli set <SETTING>
set--setting =
    .help = 切り替える設定
# dmm-cli set <CHOICE>
set--choice =
    .help = 一覧に表示される値のラベル、またはそれを一意に特定できる一部 (指定せずに実行すると一覧を表示する)
# dmm-cli debug
debug =
    .about = プロトコルのデバッグ用に、生の 16 進ダンプを表示する
# dmm-cli debug --count
debug--count =
    .help = 送信する要求の数 (0 = 無制限)
# dmm-cli debug --interval-ms
debug--interval-ms =
    .help = 指定した間隔 (ミリ秒) ごとに最大 1 件の測定値を保持する (0 = すべての測定値)
# dmm-cli config
config =
    .about = dmm-gui と共有する保存済みの設定を表示または変更する
# dmm-cli config show
config-show =
    .about = 保存済みの設定と設定ファイルの場所を表示する
# dmm-cli config show --all
config-show--all =
    .help = dmm-gui 独自の設定も、ファイルに書かれているとおりに表示する
# dmm-cli config get
config-get =
    .about = スクリプト向けに、指定した設定に保存されている値だけを表示する。設定が保存されていない場合は、何も表示せずに終了ステータス 1 を返す。設定ファイルを読み取れない場合は終了ステータス 2 を返す
# dmm-cli config get <KEY>
config-get--key =
    .help = 表示する設定
# dmm-cli config set
config-set =
    .about = 設定を保存する。dmm-gui は保持している設定でファイルを上書きするため、先に dmm-gui を終了しておくこと
# dmm-cli config set device_family
config-set-device_family =
    .about = --device を指定しない場合に接続するマルチメーター
# dmm-cli config set device_family <DEVICE>
config-set-device_family--device =
    .help = --device に指定できるデバイス ID、または接続されたマルチメーターを検出する `auto`
# dmm-cli config set bluetooth
config-set-bluetooth =
    .about = Bluetooth アダプターとマルチメーターを探すかどうか
# dmm-cli config set bluetooth <SEARCH>
config-set-bluetooth--search =
    .help = 探す場合は `on`、ケーブルのみを使う場合は `off`
# dmm-cli config set mock_mode
config-set-mock_mode =
    .about = シミュレーションのマルチメーターが固定される測定モード
# dmm-cli config set mock_mode <MOCK_MODE>
config-set-mock_mode--mock-mode =
    .help = --mock-mode に指定できるシミュレーション モード
# dmm-cli config set language
config-set-language =
    .about = メッセージとヘルプの言語
# dmm-cli config set language <LANG>
config-set-language--language =
    .help = --lang に指定できる言語、またはシステムの言語を使う `system`
# dmm-cli config set bluetooth_device
config-set-bluetooth_device =
    .about = 名前で最初に見つかったデバイスの代わりに接続する Bluetooth デバイス
# dmm-cli config set bluetooth_device <ADDRESS>
config-set-bluetooth_device--address =
    .help = `dmm-cli list` が表示する、そのデバイスのアドレス
# dmm-cli config unset
config-unset =
    .about = 保存済みの設定を削除して、既定値に戻す
# dmm-cli config unset <KEY>
config-unset--key =
    .help = 削除する設定
# dmm-cli completions
completions =
    .about = シェル補完を生成する
# dmm-cli completions <SHELL>
completions--shell =
    .help = 補完を生成するシェル
# dmm-cli capture
capture =
    .about = バグ報告と検証のために、ガイドに沿ってプロトコルをキャプチャする
# dmm-cli capture --output
capture--output =
    .help = 出力ファイル (既定値: capture-<device>.yaml)
# dmm-cli capture --steps
capture--steps =
    .help = 特定のステップのみ実行する (カンマ区切りの ID。例: 「dcmv,temp,duty」)
# dmm-cli capture --unverified
capture--unverified =
    .help = 実機でまだ確認されていないステップと、最後の自由操作のステップのみ実行する
# dmm-cli capture --plan
capture--plan =
    .help = 機種ごとの標準ステップの代わりに、そのマルチメーターの Issue にあるプラン ファイルのステップを実行する
# dmm-cli capture --sniff
capture--sniff =
    .help = パーサーの結果を一切信用せず、生のバイトの変化でステップを検出して 1 つずつ確認する
# dmm-cli capture --no-drive
capture--no-drive =
    .help = 各モード ステップの後に、ツールがレンジやフラグを自動で設定しないようにする
# dmm-cli capture --settle
capture--settle =
    .help = 各ステップのサンプリング前に MS ミリ秒待つ (測定値の安定が遅い場合)
# dmm-cli capture --list-steps
capture--list-steps =
    .help = 使用できるすべてのステップ ID を一覧表示して終了する
# dmm-cli capture --format
capture--format =
    .help = --list-steps の一覧の出力形式 (md は Issue のチェックリスト)
# dmm-cli capture --export-instructions
capture--export-instructions =
    .help = ステップの説明を FILE に書き出して終了する (翻訳して --instructions で使うため)
# dmm-cli capture --instructions
capture--instructions =
    .help = --export-instructions で書き出したものを翻訳した FILE から、ステップの説明を表示する
