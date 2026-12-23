### The settings panel, which the ⚙ button at the top bar's right end opens
### under the bar (assets/gui-settings.webp): rows of checkboxes and of
### chips, each row led by its caption, in groups a rule apart. The colour
### and theme rows have a file of their own.
###
### Rows wrap on a narrow window, so keep the chips short. Text in parentheses
### starting with -- names a command-line option, kept as it is, that set the
### row for this session only.

## The meter: which one, how the mock runs, and how a connection is made.

# The Device row's caption; .a11y names its dropdown for a screen reader.
settings-device = デバイス:
    .a11y = デバイス
# The Device dropdown, and its first entry, when no particular meter is
# picked: each kind of meter is tried in turn.
settings-auto-detect = 自動検出
# The Device dropdown while --device picked the meter for this session.
# $name is the meter, e.g. UNI-T UT61E+, or Auto-detect.
settings-device-pinned = { $name } (--device)
# Beside the greyed Device dropdown while a recording is played back:
# --replay is the command-line option that opened it.
settings-device-replay = (マルチメーターを選択するには --replay なしで再起動してください)
# Beside the greyed Device dropdown while the session runs on a simulated
# clock, set by command-line options for testing.
settings-device-clock = (マルチメーターを選択するにはクロックのオプションなしで再起動してください)

## The Bluetooth device row: which Bluetooth adapter or meter is opened.

# The row's caption; .a11y names its dropdown for a screen reader.
# .hover-chosen is the hover while a device is chosen; $address is its
# Bluetooth address, e.g. 12:34:56:78:9A:BC.
settings-bluetooth-device = Bluetooth デバイス:
    .a11y = Bluetooth デバイス
    .hover = 接続する Bluetooth アダプターまたはマルチメーター
    .hover-chosen = 接続する Bluetooth アダプターまたはマルチメーター (アドレス: { $address })
# A device in the open list, and under a "no meter found" notice, when
# another in range has the same name. $name is its name, e.g. UT-D07B;
# $address its Bluetooth address.
settings-bluetooth-device-entry = { $name } ({ $address })
# The dropdown and its first entry while no device is chosen: the first one
# in range whose name the meter is known by is opened.
settings-bluetooth-device-auto = 自動 (名前で検索)
# In the open list, while it looks for devices in range.
settings-bluetooth-device-scanning = スキャン中…
# In the open list, when the scan heard no device; one that gives no name
# is never listed.
settings-bluetooth-device-none = 通信範囲内で応答したデバイスはありません
# Beside the greyed dropdown while --adapter, a command-line option, names
# the device this session opens.
settings-bluetooth-device-adapter = (選択するには --adapter なしで再起動してください)
# Beside the greyed dropdown while the meter picked on the Device row is one
# that only connects through a USB cable.
settings-bluetooth-device-no-link = ([デバイス] で選択したマルチメーターは Bluetooth に対応していません)
# Beside the greyed dropdown while Bluetooth is not searched. $setting is
# that checkbox's label, e.g. Look for Bluetooth devices.
settings-bluetooth-device-off = (選択するには [{ $setting }] チェック ボックスをオンにしてください)

## The open Device dropdown: Auto-detect, then every meter under its brand.

# An entry's hover and screen-reader name. $name is the meter, e.g. UNI-T
# UT61E+; $tag how far its support is verified, e.g. partly verified.
settings-device-entry = { $name } ({ $tag })

## The Mock mode row, shown while a simulated meter is picked. Its other
## chips are the simulated modes' names, kept as they are.

# The first chip: the simulated meter steps through every mode. $pinned is
# yes when --mock-mode picked it for this session, no otherwise.
settings-mock-auto =
    { $pinned ->
        [yes] 自動 (巡回) (--mock-mode)
       *[no] 自動 (巡回)
    }
    .hover = すべてのシミュレーション モードを順に切り替える
# The chip for the mode --mock-mode picked for this session. $mode is its
# name, e.g. dcv.
settings-mock-mode-pinned = { $mode } (--mock-mode)
settings-mock-mode = シミュレーション モード:

## How a connection is made: checkboxes on one row.

settings-auto-connect = 起動時に自動接続する
    .hover = アプリの起動時にマルチメーターに接続する
# Asking the meter its name makes it beep.
settings-device-name = 接続時にデバイス名を表示する (ビープ音あり)
    .hover = 接続後にマルチメーターに名前を問い合わせる
# The Bluetooth checkbox while --no-bluetooth switched the search off for
# this session. $setting is the checkbox's own label, e.g. Look for
# Bluetooth devices.
settings-bluetooth-pinned = { $setting } (--no-bluetooth)
settings-bluetooth =
    .hover = USB ケーブルが応答しないときに、通信範囲内の Bluetooth アダプターやマルチメーターを探します。次回の接続から有効になります。

## What is kept of the readings.

settings-sample-interval = サンプリング間隔:
# The first Sample interval chip; the others are durations, e.g. 300ms or 2s.
settings-interval-every-reading = すべての測定値
    .hover = マルチメーターが送るすべての測定値を、そのペースのまま保持する
# The other Sample interval chips' hover. $unit is second for exactly one
# second, seconds for a whole number of seconds and ms otherwise; $n is how
# many seconds or milliseconds. s and ms are unit symbols.
settings-interval-chip =
    .hover =
        { $unit ->
            [second] 1 秒ごとに、その時点に最も近い測定値を最大 1 件保持する
            [seconds] { $n } s ごとに、その時点に最も近い測定値を最大 1 件保持する
           *[ms] { $n } ms ごとに、その時点に最も近い測定値を最大 1 件保持する
        }

settings-buffer-size = バッファー サイズ:
# A Buffer size chip's hover; the chips are sample counts written short,
# e.g. 500K. $count is the chip's number of samples and $samples the same
# number written short. $memory is what they take, e.g. ≈194 MB, and $span
# how long they last, e.g. 14 h. $pace is every-reading when the Sample
# interval keeps every reading, whose pace the estimate can't know, and
# interval otherwise.
settings-buffer-size-chip =
    .hover =
        { $pace ->
            [every-reading] グラフとエクスポート用にサンプルを最大 { $samples } 件保持します ({ $memory }、毎秒 10 件の測定値で約 { $span })。停止した記録も保持している場合は、メモリをさらに同じ量だけ使用することがあります。
           *[interval] グラフとエクスポート用にサンプルを最大 { $samples } 件保持します ({ $memory }、現在のサンプリング間隔で約 { $span })。停止した記録も保持している場合は、メモリをさらに同じ量だけ使用することがあります。
        }
# After the Buffer size chips: what the picked size costs. $memory is the
# memory it takes, e.g. ≈194 MB; $span how long it lasts, e.g. 14 h.
settings-buffer-cost = ({ $memory }、約 { $span })

## The Layout section: the window has one, two or three columns by its
## width, and each number of columns has a layout of its own, a list of the
## panels by column. A panel's row has an up and a down arrow, which move
## it, and a checkbox with its name, which shows or hides it.

# The section's heading, which opens it.
layout-heading = レイアウト
# After the heading while the section is closed. $count is how many
# columns the window has now, 1 to 3; $panels lists the panels shown, a
# " | " between columns, e.g. Reading · Statistics | Graph · Recording.
layout-heading-caption = この幅では { $count } 列: { $panels }
# Under the three layouts' tabs. $window is the window's width, $two and
# $three the widths from which it has two and three columns, all in
# points, e.g. 812.
layout-widths = このウィンドウの幅は { $window } pt です。{ $two } pt 以上で 2 列、{ $three } pt 以上で 3 列になります。
# A layout's tab, which shows its panels. $count is its number of
# columns, 1 to 3.
layout-columns = { $count } 列
# What a screen reader says of the tab of the layout the window is drawn
# with now, which shows a dot after its name. $count as in layout-columns.
layout-columns-in-use = { $count } 列、使用中
# The hover of that tab.
layout-in-use =
    .hover = 現在のウィンドウの幅で使われるレイアウト
# Over a column's panels in a layout of two or three columns. $number
# counts from the left, from 1.
layout-column = { $number } 列目
# Under the heading of a column no panel is in. An arrow on a
# neighbouring column's panel moves it here.
layout-column-empty = パネルなし
# The reading panel's name, and the hover of its checkbox, which is ticked
# and cannot be changed.
layout-reading = 測定値
    .hover = 測定値は常に表示されます。
settings-graph = グラフ
    .hover = 流れる時系列グラフを表示する
# σ is the standard deviation, as the Statistics panel writes it.
settings-statistics = 統計
    .hover = 最小値/最大値/平均値/σ/積分を表示する
settings-recording = 記録
    .hover = 記録の操作とサンプル ログを表示する
# $fields is hidden for the Specifications panel's name in a layout's
# list, shown for the caption of the row of checkboxes for its fields,
# which follow it.
settings-specs =
    { $fields ->
        [shown] 仕様:
       *[hidden] 仕様
    }
    .hover = 現在のモードの確度と分解能を表示する
# The six-dot handle at the end of a panel's row: dragged to move the
# panel, or moved by the arrow keys while it has the focus. What a screen
# reader says of it names the panel and its place: $panel is the panel's
# name, e.g. Statistics, $column counts the columns from the left, $row
# the panels down the column and $rows is how many the column holds.
layout-move =
    .hover = ドラッグまたは方向キーで移動する
    .a11y = { $panel } を方向キーで移動: { $column } 列目、{ $rows } 行中 { $row } 行目
# The sizes on the Reading row, 100% to 300%: how large the reading is
# drawn in this layout. $pct is the size in percent, e.g. 150.
layout-reading-size =
    .hover = 測定値の表示サイズ (列の幅に収まる大きさまで)
    .a11y = 測定値の表示サイズ { $pct }%
# What a screen reader says after a panel is moved. $panel, $column, $row
# and $rows as in layout-move.
layout-moved = { $panel }: { $column } 列目、{ $rows } 行中 { $row } 行目
# Under a layout that shows neither the graph nor the recording.
layout-big-meter = グラフと記録のどちらも表示しない場合は、測定値がウィンドウいっぱいに表示され、その下に仕様と統計が表示されます。
# Before three buttons, 1, 2 and 3: how many columns a window as wide as
# this one has. $count is the button's number.
layout-use-here = この幅での列数:
    .hover = ウィンドウがこの幅のときは { $count } 列で表示する
# At the foot of the section.
layout-reset = レイアウトのリセット
    .hover = すべてのレイアウトのパネル、列、幅を既定に戻す
layout-reset-toast = すべてのレイアウトをリセットしました。

## What the Specifications panel shows: a row of checkboxes after the
## Layout section.

# The Specifications fields, as that panel names them.
settings-specs-resolution = 分解能
    .hover = 仕様に分解能を表示する
settings-specs-accuracy = 確度
    .hover = 仕様に確度を表示する
# Input Z is the input impedance.
settings-specs-input-z = 入力インピーダンス
    .hover = 仕様パネルを展開したときに入力インピーダンスを表示する
settings-specs-notes = 注記
    .hover = 仕様パネルを展開したときに取扱説明書の注記を表示する

## The window.

# The Language row's caption, shown once the app speaks more than one
# language. In every language but English, keep the English word in
# parentheses after yours, e.g. Langue (Language):, so someone who can't
# read the window can still find the row. .a11y names its dropdown for a
# screen reader, in your word alone.
settings-language = 言語 (Language):
    .a11y = 言語
    .hover = ウィンドウの表示言語
# The dropdown's first entry: the window speaks the system's language.
# $language is the language that is, by its name in itself, e.g. Français
# or 简体中文. The other entries are each language's name in itself, kept
# as they are.
settings-language-system = システム ({ $language })
    .hover = システムの言語に従う
# Weak text after your language's name in the dropdown while no native
# speaker has reviewed it yet. Shown only next to your own language's name,
# whatever language the window speaks, so its speakers can read it: e.g.
# Português (Brasil)  tradução automática.
settings-language-machine-translated = 自動翻訳
# A screen reader's name for that entry, also in your language whatever the
# window speaks. $language is your language's name in itself, e.g.
# Português (Brasil).
settings-language-machine-translated-entry = { $language }、自動翻訳
# The weak line under the Language row while such a language is spoken,
# then a link that opens the translators' guide on GitHub in the web
# browser; ↗ marks a link.
settings-language-unreviewed = 自動翻訳です。まだ確認されていません。
settings-language-review-link = 確認に協力する ↗
    .hover = GitHub で翻訳者向けガイドを開く
# A toast when Chinese is picked and the computer has no font for it. It
# is always shown in English, which the app's own fonts draw: no need to
# translate it.
settings-language-no-chinese-font = No font for Chinese characters was found. Install a Simplified Chinese font, such as Noto Sans CJK SC, then restart dmm-gui.
# The same toast when Japanese is picked. Always shown in English too: no
# need to translate it.
settings-language-no-japanese-font = No font for Japanese characters was found. Install a Japanese font, such as Noto Sans CJK JP, then restart dmm-gui.

# The Zoom chips are percentages, e.g. 150%.
settings-zoom = ズーム:
# A Zoom chip's hover. $level is its scale in percent, e.g. 150; $step the
# keys that step the zoom.
settings-zoom-chip =
    .hover = GUI の表示倍率を { $level }% にする ({ $step } で段階的に変更)
# The 100% chip's hover. $reset is the keys that go back to 100%, $step
# those that step the zoom.
settings-zoom-reset-chip =
    .hover = GUI の表示倍率を 100% にする ({ $reset }、または { $step } で段階的に変更)
# How roomy the buttons are, after Firefox's Density setting: Compact fits
# more on screen, Touch makes every button a finger-sized target. Neither
# changes the text size, which is Zoom's.
settings-density = 表示密度:
    .hover = [コンパクト] は画面に多く表示し、[タッチ] は指で押しやすいようにボタンを大きくする
settings-density-compact = コンパクト
settings-density-touch = タッチ
# On Android only, in place of the two checkboxes below: hides the bars
# Android draws at the screen's edges, with the clock and the navigation
# buttons.
settings-full-screen = 全画面表示にする
    .hover = ステータス バーとナビゲーション バーを隠す (画面の端からスワイプすると表示される)
# Window decorations are the title bar and border.
settings-hide-decorations = ウィンドウ枠を非表示にする
    .hover = 枠なしウィンドウ
# On Wayland the checkbox is greyed: .wayland is its hover there, and
# settings-always-on-top-wayland the note beside it. Keep both the same as
# shortcuts-always-on-top-toast, which Ctrl+T shows there.
settings-always-on-top = 常に手前に表示する
    .hover = ウィンドウをほかのデスクトップ ウィンドウより手前に表示する
    .wayland = Wayland では使用できません。ウィンドウを常に手前に表示するには、タイトル バーを右クリックしてください。
# The note after the greyed checkbox on Wayland, in small grey text.
settings-always-on-top-wayland = (Wayland では使用できません。ウィンドウを常に手前に表示するには、タイトル バーを右クリックしてください)
# The row that opens the keyboard shortcut editor, the shortcut help's
# Customize… view. Not shown on Android. .a11y names its button for a
# screen reader, which hears it without the caption.
settings-shortcuts = ショートカット:
settings-shortcuts-customize = カスタマイズ…
    .hover = キーの割り当てを変更する
    .a11y = キーボード ショートカットのカスタマイズ

## The update check, in builds downloaded from GitHub.

settings-check-updates = 新しいバージョンを確認する
    .hover = 1 日に 1 回、新しいリリースが公開されているかを GitHub に問い合わせます。GitHub には IP アドレスが伝わりますが、マルチメーターに関する情報は送信されません。
# The link the top bar shows when a newer release is out; ↗ marks a link.
# $version is the release, e.g. v0.10.0.
settings-update-release = { $version } 公開中 ↗
# The same for a newer nightly build, which has no version number.
settings-update-dev = 新しい開発ビルド ↗
# Its shorter form, when the top bar is short of room.
settings-update-dev-short = 更新 ↗

## How a screen reader hears the reading change.

# A screen reader speaks the reading each time it changes; this row sets how
# often at most. Its chips are durations like the Sample interval row's,
# Every reading taking that row's first chip's label, then Never.
settings-announce = スクリーン リーダーの読み上げ:
settings-announce-every-reading =
    .hover = 新しい測定値をすべて読み上げます。測定値の更新が読み上げより速いと、スクリーン リーダーが途中で読み上げを打ち切る場合があります。
# The duration chips' hover. $n is a whole number of seconds.
settings-announce-chip =
    .hover = 測定値の読み上げは最大で { $n } 秒に 1 回です。モードの変更はすぐに読み上げられます。
settings-announce-never = 読み上げない
    .hover = 測定値が変わっても読み上げません。接続が切れたときは読み上げられます。
# A checkbox at the end of the same row, or under it when the row wraps.
# Focus is keyboard focus, or where the screen reader's cursor is.
settings-announce-focused = 測定値にフォーカスがあるときだけ読み上げる
    .hover = スクリーン リーダーのカーソルが測定値にあるときだけ、選択したペースで読み上げます。測定値には Tab キーで移動できます。

## How the graph's lines look, the last row.

settings-graph-lines = グラフの線:
# Sub-value lines are the extra traces a meter that shows several values
# at once draws beside the main one.
settings-graph-lines-patterned = パターン
    .hover = サブ表示値の線を破線と点線にして、色に頼らずに区別する
settings-graph-lines-solid = 実線
    .hover = サブ表示値の線を実線にして、色と凡例で区別する

## A toast at launch, when the settings file was there but could not be
## loaded: the window opens with the default settings.

# The file could not be understood, so a copy of it was kept before it is
# written over. $path is the copy's full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.bad.
settings-load-failed-kept = 設定ファイルを読み取れなかったため、既定の設定を使用しています。元のファイルのコピーは { $path } に保存されています。
# The file could not be opened at all. $path is its full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.
settings-load-failed = 設定ファイル { $path } を読み取れなかったため、既定の設定を使用しています。
