### The shortcuts and gestures help, a dialog opened with ? or F1 or the ?
### button in the top bar (no screenshot in the docs): a title row, then
### four tables (General, Graph navigation (keys), Graph overlays (keys),
### Graph (mouse and touch)) and a note.
###
### Each table row has two columns: the keys or the gesture on the
### left, in a monospace font, and what they do on the right. The key
### column is written by the app as this computer spells the keys, e.g.
### Ctrl+O or ⌘O, and is not translated; these messages are the right-hand
### column, which wraps when the dialog is narrow. Then the message shown
### when Ctrl+T can't keep the window on top.

## The title row.

# The dialog's title.
shortcuts-title = ショートカットとジェスチャ
# The × button at the right end of the title row, which closes the dialog:
# its name for a screen reader.
shortcuts-close =
    .a11y = キーボード ショートカットの一覧を閉じる

# The button left of the ×, which swaps the tables for the editor below,
# where the keys are changed. Not shown on a phone.
shortcuts-customize = カスタマイズ…
    .hover = キーの割り当てを変更する

## The editor, in the same dialog once Customize… is clicked (no screenshot
## in the docs): a title row, one line of instruction, then a list of the
## actions in groups (General, Graph, Meter buttons). Each row is an action's
## name, as the tables above call it, then one small button per key it has,
## a + button that adds a key, and a ↺ button that puts the default keys
## back, shown only on a row that was changed. A key can be a "global key":
## one the system sends to the app while the user is working in another
## app's window; the others work only while this window has the focus. Under the list, a note and
## the Reset all button. $action is always the row's name, e.g. "Toggle
## recording", and $key a key as the tables write it, e.g. Ctrl+R or F13.

# The dialog's title while the editor shows.
shortcuts-edit-title = ショートカットのカスタマイズ
# The button that returns to the tables.
shortcuts-edit-done = 完了
    .hover = ショートカットの一覧に戻る
# Under the title: what the pointer does. × and + are the small buttons
# beside each key and after an action's keys; write them as they are.
shortcuts-edit-intro = 変更するにはキーを、削除するには × を、追加するには + をクリックします。
# The second and third groups' headings: the keys that move the graph's
# view, then the keys that show or hide what is drawn over its line.
shortcuts-edit-graph-navigation = グラフ内の移動
shortcuts-edit-graph-overlays = グラフの重ね表示
# Rows the tables above fold into one ("Shorter / longer time window",
# "Scroll view") or leave out (the key that opens this dialog).
shortcuts-edit-help = ショートカットとジェスチャの表示
shortcuts-edit-graph-shorter = 時間幅の短縮
shortcuts-edit-graph-longer = 時間幅の延長
shortcuts-edit-graph-back = 表示を過去方向へスクロール
shortcuts-edit-graph-forward = 表示を最新方向へスクロール
# One of an action's keys, a small button showing $key: what a screen
# reader says for it. Enter, Delete and Backspace are key names.
shortcuts-edit-key =
    .a11y = { $action }: { $key }。Enter キーで変更、Delete キーまたは Backspace キーで削除
    .hover = クリックしてから、代わりに使うキーを押してください。Delete キーまたは Backspace キーで削除できます。
# The × joined to the right of each key's button: a click takes that key
# from the action.
shortcuts-edit-remove =
    .a11y = { $action }: { $key } を削除
    .hover = このキーを削除する
# The + button at the end of an action's keys.
shortcuts-edit-add =
    .a11y = { $action }: キーを追加
    .hover = この操作に別のキーを追加する
# The menu the + button opens on a system that has global keys: its two
# choices, with the hover of each. After either, the row waits for the key.
shortcuts-edit-add-key = キーを追加
    .hover = このウィンドウにフォーカスがあるときに使えるキー
shortcuts-edit-add-global = グローバル キーを追加…
    .hover = ほかのアプリにフォーカスがあっても使えるキー
# The second choice's hover on a desktop that picks global keys itself
# (Wayland): the row waits for nothing, the desktop shows a dialog of its
# own in which the user chooses the key.
shortcuts-edit-add-desktop =
    .hover = ほかのアプリにフォーカスがあっても使えるキーです。使うキーはデスクトップ環境のダイアログで選択します。
# A key's button, as shortcuts-edit-key, for a global key, which shows a
# small globe before $key.
shortcuts-edit-global-key =
    .a11y = { $action }: { $key }、ほかのアプリにフォーカスがあっても有効。Enter キーで変更、Delete キーまたは Backspace キーで削除
    .hover = ほかのアプリにフォーカスがあっても使えます。クリックしてから、代わりに使うキーを押してください。Delete キーまたは Backspace キーで削除できます。
# The same for a global key the desktop picked (Wayland): $key is that key,
# e.g. Super+Shift+E, or in the desktop's own words where the app can't read
# them, or shortcuts-key-desktop until it has said. The
# app cannot change this key itself; a click opens the desktop's own
# settings for the app's shortcuts.
shortcuts-edit-desktop-key =
    .a11y = { $action }: { $key }、ほかのアプリにフォーカスがあっても有効。Enter キーでシステムのキーボード ショートカット設定を開いて変更、Delete キーまたは Backspace キーで削除
    .hover = ほかのアプリにフォーカスがあっても使えます。クリックすると、システムのキーボード ショートカット設定で変更できます。Delete キーまたは Backspace キーで削除できます。
# The same on a desktop that has no such settings to open, or for a key the
# desktop has not assigned: a click makes the desktop show its dialog again.
shortcuts-edit-desktop-key-ask =
    .a11y = { $action }: { $key }、ほかのアプリにフォーカスがあっても有効。Enter キーでデスクトップ環境のダイアログからキーを選び直し、Delete キーまたは Backspace キーで削除
    .hover = ほかのアプリにフォーカスがあっても使えます。クリックすると、デスクトップ環境のダイアログでキーを選び直せます。Delete キーまたは Backspace キーで削除できます。
# The ↺ button at the end of a changed row.
shortcuts-edit-reset =
    .a11y = { $action }: 既定のキーに戻す
    .hover = この操作のキーを既定に戻す
# What a key's button, or the +, reads while the editor waits for the key
# to use. Keep it short: it is a button's caption.
shortcuts-edit-press = キー入力待ち…
    .a11y = { $action }: 使うキーを押してください。Esc キーでキャンセル
# Under the row while it waits. A mouse's side buttons are the two under
# the thumb. Esc is a key name.
shortcuts-edit-capture = 使うキーまたはマウスのサイド ボタンを押してください。Esc キーでキャンセルします。何も起こらない場合、そのキーはシステムで予約されています。
# The same while the row waits for a global key.
shortcuts-edit-capture-global = ほかのアプリにフォーカスがあるときに使うキーを押してください。Esc キーでキャンセルします。何も起こらない場合、そのキーはシステムで予約されています。
# Under the row, when the key pressed can't be anyone's shortcut. $key is
# the key pressed. Tab and Enter are key names.
shortcuts-edit-refused-tab = { $key } はコントロール間の移動に使うキーのため、ショートカットにはできません。
shortcuts-edit-refused-enter = { $key } はフォーカスのあるコントロールを実行するキーのため、ショートカットにはできません。
# Copy, paste, undo and the like.
shortcuts-edit-refused-text = { $key } は入力欄でテキストを編集するキーのため、ショートカットにはできません。
shortcuts-edit-refused-zoom = { $key } はズームのキーのため、割り当てを変更できません。
shortcuts-edit-refused-close = { $key } はこのダイアログやウィンドウを閉じるキーのため、割り当てを変更できません。
shortcuts-edit-refused-quit = { $key } はアプリを終了するキーのため、割り当てを変更できません。
shortcuts-edit-refused-minimize = { $key } はウィンドウを最小化するキーのため、割り当てを変更できません。
# A side button of the mouse pressed for a global key. $key is the button,
# e.g. Mouse back.
shortcuts-edit-refused-global = { $key } はマウスのボタンです。グローバル キーにできるのはキーボードのキーだけです。
# Notes in a frame under a row that has a global key, shown for as long as
# they are true. $key is the global key. The first: the key works, and since
# it is one that types (a letter, Space, an arrow) no other app gets it any
# more. Ctrl and Alt are key names.
shortcuts-edit-global-typing = このアプリの実行中は { $key } がほかのアプリに届かないため、ほかの場所ではこのキーで入力できません。Ctrl キーや Alt キーと組み合わせたキー、またはファンクション キーを使うと、この問題を避けられます。
# The second: another app has made the key its own global key first, so
# pressing it does nothing in this app, focused or not.
shortcuts-edit-global-taken = { $key } はほかのアプリがすでにグローバル キーとして登録しているため、フォーカスがどこにあってもこのアプリには届きません。別のキーを選んでください。
# The others: the system does not send the key to the app from elsewhere,
# and why. The key still works as an ordinary key of this window.
shortcuts-edit-global-no-key = このキーボードには、システムがグローバル キーとして登録できる { $key } キーがないため、このウィンドウにフォーカスがあるときだけ使えます。
shortcuts-edit-global-failed = { $key } はシステムに登録されなくなったため、このウィンドウにフォーカスがあるときだけ使えます。
shortcuts-edit-global-unsupported = このシステムではアプリがグローバル キーを使えないため、{ $key } はこのウィンドウにフォーカスがあるときだけ使えます。
# On a desktop that decides about global keys itself (Wayland): it was asked
# for the key and has not answered yet. It usually shows the user a dialog
# of its own, which lists the keys the app asks for.
shortcuts-edit-global-pending = デスクトップ環境による { $key } の確認を待っています。デスクトップ環境のダイアログが表示される場合があり、そこで別のキーを指定することもできます。
# The desktop, or the user in its dialog, gave the action another key than
# the one pressed here. $key is the key that was asked for and $granted the
# key that works, e.g. Ctrl+Alt+T, or in the desktop's own words where the
# app can't read them; the key's button shows $granted.
shortcuts-edit-global-granted-as = { $key } を要求しましたが、デスクトップ環境は代わりに { $granted } を割り当てました。システムのキーボード ショートカット設定で変更できます。
# The desktop's dialog was dismissed, or the key was left out in it.
shortcuts-edit-global-denied = デスクトップ環境が { $key } をグローバル キーとして許可しなかったため、このウィンドウにフォーカスがあるときだけ使えます。もう一度要求するには、キーを削除してから追加し直してください。
# The same notes for a global key the desktop picks, which has no key to
# name here. The first: the desktop was asked and has not answered.
shortcuts-edit-desktop-pending = デスクトップ環境の応答を待っています。キーはデスクトップ環境のダイアログで選択します。
# Its dialog was dismissed, or the action was given no key in it.
shortcuts-edit-desktop-denied = デスクトップ環境はこの操作にキーを割り当てませんでした。キーをクリックすると、もう一度選択できます。
shortcuts-edit-desktop-failed = デスクトップ環境が応答しなくなったため、この操作にはグローバル キーが割り当てられていません。
# The settings ask for a key the desktop picks, and this system has global
# keys but no desktop that picks them: the user chooses the key in this
# dialog instead.
shortcuts-edit-desktop-needs-key = このシステムでは、グローバル キーをここで選択します。キーをクリックしてから、使うキーを押してください。
shortcuts-edit-desktop-unsupported = このシステムではアプリがグローバル キーを使えないため、このキーはここでは機能しません。
# A message that pops up briefly after a global key was removed on a desktop
# that picks global keys itself (Wayland): the app has let go of the key,
# but the desktop keeps a list of its own that the app cannot change.
shortcuts-edit-global-left = 削除したグローバル キーが、システムのキーボード ショートカット設定にまだ表示されている場合があります。その場合は、そちらでも削除してください。
# A message that pops up briefly when the desktop's own dialog for a new
# global key was cancelled, or closed without a key for it (Wayland): the
# app takes the key off the action again. $action is the action's name,
# e.g. "Toggle recording".
shortcuts-edit-desktop-turned-down = デスクトップ環境が「{ $action }」にキーを割り当てなかったため、この操作のグローバル キーは削除されました。
# Under the row, when the key pressed is another action's: $action is that
# other action's name. A question in a frame, with two buttons under it:
# first the one that changes nothing, then Replace; keep its name the same
# as shortcuts-edit-replace.
shortcuts-edit-conflict = { $key } はすでに「{ $action }」に割り当てられています。[置き換え] をクリックすると、そちらの割り当ては解除されます。
shortcuts-edit-replace = 置き換え
shortcuts-edit-cancel = キャンセル
# The third group's heading, for the buttons on the meter itself. $model is
# the meter's name, e.g. UNI-T UT61E+.
shortcuts-edit-meter = マルチメーターのボタン: { $model }
# The same heading while no meter is connected or picked.
shortcuts-edit-meter-any = マルチメーターのボタン
# Small grey text under that heading. Device is the setting where the
# meter's model is picked: write it as settings-device does.
shortcuts-edit-meter-caption = このマルチメーターのボタンです。ほかの機種用に設定したキーは保持されます。
shortcuts-edit-meter-any-caption = マルチメーターを接続するか [デバイス] で選択すると、その機種のキーも一覧に表示されます。
# A list under the groups that opens when clicked: keys saved for buttons
# the meter above does not have.
shortcuts-edit-others = ほかのマルチメーター用に保存されたキー
# The button on each of its rows. $button is the button's name in the
# settings file, a lower-case word such as hold or select2.
shortcuts-edit-others-remove = 削除
    .a11y = { $button } 用に保存されたキーを削除
# Small grey text under the list. Ctrl is a key name.
shortcuts-edit-note = メモの入力中は、Ctrl キーと組み合わせないキーはショートカットとして機能せず、メモに入力されます。
# A button in the title row of this dialog, on the tables and on the
# editor, shown while any action's keys are not the defaults. The … says
# that a question follows. .short is the caption where the row has no room
# for the whole one.
shortcuts-reset = ショートカットのリセット…
    .short = リセット…
    .hover = すべての操作のキーを既定に戻す (実行前に確認)
# The prompt that button opens before anything changes: its title, its
# text, and its two buttons, first the one that changes nothing, which has
# the focus, then the one that goes ahead. Name the two differently from the
# button above and from each other.
shortcuts-reset-heading = すべてのショートカットを既定に戻しますか?
shortcuts-reset-text = 設定したキーは失われます。
shortcuts-reset-keep = 現在のキーを保持
shortcuts-reset-confirm = すべてのショートカットをリセット
# The message that confirms it was done.
shortcuts-reset-done = ショートカットを既定に戻しました。
# The same where a global key went with them on a desktop that picks global
# keys itself (Wayland), which keeps a list of its own.
shortcuts-reset-done-desktop = ショートカットを既定に戻しました。グローバル キーが、システムのキーボード ショートカット設定にまだ表示されている場合があります。その場合は、そちらでも削除してください。

# In a table's key column, for an action the user left without a key. Words,
# and in brackets: a dash or any other sign there reads as the name of a key.
shortcuts-no-key = (キーなし)
# A button's hover with the keys that do the same: $text is the hover's
# sentence, e.g. Start recording, and $keys the keys as this computer writes
# them, e.g. Ctrl+R or ⌘R, or two as [ / ].
shortcuts-key-hint = { $text } ({ $keys })

## The General table: the app's own shortcuts, shown in the left column of
## the dialog when it is wide.

# The table's heading.
shortcuts-general = 全般
# Ctrl+O: connects to the meter, or disconnects while connected.
shortcuts-connect = 接続/切断
# Space: pauses reading the meter, or resumes while paused.
shortcuts-pause = 一時停止/再開
# Ctrl+L: clears the graph and the Statistics panel.
shortcuts-clear = グラフと統計のクリア
# Ctrl+R: starts or stops recording.
shortcuts-record = 記録の切り替え
# Ctrl+E: opens the dialog that saves the recording as a CSV file.
shortcuts-export = CSV のエクスポート…
# The next four have no key until the user gives them one, and are listed
# here once they have: each opens the same dialog for another file, as the
# entries of the menu on the Export… button's arrow do (export-json and the
# messages after it). JSON and CSV are the file types' names.
shortcuts-export-json = JSON のエクスポート…
shortcuts-export-replay = リプレイのエクスポート…
# Only the readings the user put a marker on.
shortcuts-export-marked-csv = マーカー付き測定値のエクスポート (CSV)…
shortcuts-export-marked-json = マーカー付き測定値のエクスポート (JSON)…
# Ctrl+I: opens the dialog that picks a file to open.
shortcuts-import = ファイルのインポート…
# N: puts a numbered marker on the reading the meter shows now.
shortcuts-add-marker = 表示中の測定値にマーカーを追加
# Ctrl+N: the same, then puts the caret in the marker's note.
shortcuts-add-marker-note = マーカーを追加してメモを入力
# Ctrl+B: steps the big meter (the reading drawn large) through off, full
# window and a minimal strip.
shortcuts-big-meter = 大型表示の切り替え (オフ/全体/最小)
# Ctrl+, (⌘, on macOS): opens the settings panel under the top bar, or
# closes it.
shortcuts-settings = 設定の表示/非表示
# Ctrl+T: keeps the window above other windows, or stops doing so.
shortcuts-always-on-top = 常に手前に表示の切り替え
# The same row on Wayland, where the window can't do it and the row is
# greyed. Keep the part after the colon the same as
# settings-always-on-top.wayland and shortcuts-always-on-top-toast.
shortcuts-always-on-top-wayland = 常に手前に表示: Wayland では使用できません。ウィンドウを常に手前に表示するには、タイトル バーを右クリックしてください。
# Ctrl+D: hides or shows the window's title bar and border.
shortcuts-decorations = ウィンドウ枠の切り替え
# F11 (Ctrl+⌘+F on macOS): fills the screen with the window, or returns.
shortcuts-fullscreen = 全画面表示の切り替え
# ⌘M, on macOS only: minimises the window.
shortcuts-minimize = ウィンドウの最小化
# Ctrl+Plus/Minus: makes everything in the window larger or smaller.
shortcuts-zoom = 拡大/縮小
# Ctrl+0: returns everything to its normal size.
shortcuts-zoom-reset = ズームのリセット (100%)
# Esc or Ctrl+W: closes this dialog.
shortcuts-close-help = このヘルプを閉じる
# Ctrl+Q or Ctrl+W: closes the app.
shortcuts-quit = 終了
# After the app's own rows, one for each button of the meter the user gave
# a key to, in the editor below: the key presses that button, as a click on it
# under the reading does. $button is the button's name as the meter prints
# it (HOLD, MAX/MIN, Hz/%), never translated; the × that leaves a mode is
# named after its button, e.g. REL ×.
shortcuts-meter-press = マルチメーターの { $button } を押す

## The two tables of keys that act on the graph, while no button or field
## has the keyboard: the keys that move its view, then, lower down, the keys
## that show or hide what is drawn over its line.

# The first table's heading.
shortcuts-graph-navigation = グラフ内の移動 (キー)
# [ and ]: pick the next shorter or longer span of time the graph shows.
shortcuts-graph-window = 時間幅の短縮/延長
# The Left and Right arrow keys: move the graph back or forward in time.
shortcuts-graph-scroll = 表示のスクロール
# Home: shows the start of the readings.
shortcuts-graph-start = 先頭へ移動
# End: shows the newest readings and follows them again.
shortcuts-graph-live = ライブへ移動
# Ctrl+Left and Ctrl+Right: show whatever the graph draws before or after
# the place it is at along the time axis, and pick it out for a moment: a
# marker, a trigger marker, a gap or an overload, a cursor.
shortcuts-graph-event-previous = 前のイベントへ移動
shortcuts-graph-event-next = 次のイベントへ移動
# Shift+Left and Shift+Right: the same for markers alone.
shortcuts-graph-marker-previous = 前のマーカーへ移動
shortcuts-graph-marker-next = 次のマーカーへ移動
# The next six have no key until the user gives them one, and are listed
# here once they have. A trigger: the mark where the line goes through a
# reference line, the "trigger markers" of the T key below.
shortcuts-graph-trigger-previous = 前のトリガーへ移動
shortcuts-graph-trigger-next = 次のトリガーへ移動
# A gap: a stretch with no readings. An overload: one where the meter read
# over its range.
shortcuts-graph-break-previous = 前の欠落/オーバーレンジへ移動
shortcuts-graph-break-next = 次の欠落/オーバーレンジへ移動
# The two measurement cursors, named A and B on the graph.
shortcuts-graph-cursor-a = カーソル A へ移動
shortcuts-graph-cursor-b = カーソル B へ移動
# The second table's heading.
shortcuts-graph-overlays = グラフの重ね表示 (キー)
# M: shows or hides the line drawn at the mean of the readings.
shortcuts-graph-mean = 平均値の線の切り替え
# X: shows or hides the band between the lowest and highest readings.
shortcuts-graph-band = 最小/最大エンベロープの切り替え
# H: shows or hides the histogram beside the graph.
shortcuts-graph-histogram = ヒストグラムの切り替え
# R: shows or hides the reference lines, and puts the caret in the field
# where their values are typed.
shortcuts-graph-reference = 基準線の切り替えと値の入力
# T: shows or hides marks where the readings cross a reference line; Ref is
# the graph's chip that shows the reference lines.
shortcuts-graph-triggers = トリガー マーカーの切り替え ([基準] オン時)
# C: shows or hides the two cursors that measure between points.
shortcuts-graph-cursors = カーソルの切り替え

## The Graph (mouse and touch) table: what the mouse, or a finger on a
## touchscreen, does on the graph. Each message is what the gesture does;
## its .gesture is the mouse's gesture, in the left column, and its .touch
## the finger's, on a second line under it, where both do the same. Shift and Ctrl are key names: keep them as they are, the
## way the key column spells them.

# The table's heading.
shortcuts-graph-mouse = グラフ (マウスとタッチ)
# .swipe is the same on a laptop touchpad: two fingers moved left or right
# together.
shortcuts-mouse-drag = 履歴を左右にスクロール
    .gesture = ドラッグ
    .swipe = 2 本指でスワイプ
# The box dragged out sets both the span of time and the range of values
# shown. $shift is the Shift key's name, or ⇧ on a Mac.
shortcuts-mouse-box-zoom = 境界ボックスにズーム (時間と値)
    .gesture = { $shift } + ドラッグ
# X axis: the time axis. Zooms around the mouse pointer; a pinch is two
# fingers moved apart or together on a touchscreen. $ctrl is the key's
# name: Ctrl, or Cmd or ⌘ on a Mac.
shortcuts-mouse-zoom = マウス ポインターを中心に X 軸をズーム
    .gesture = { $ctrl } + マウス ホイール
    .touch = ピンチ
# The wheel alone scrolls the window's panels, not the graph.
shortcuts-mouse-scroll = パネルのスクロール
    .gesture = マウス ホイール
# Follows the newest readings again and fits the value axis to them.
shortcuts-mouse-reset = ライブ追従と Y 軸の自動調整に戻す
    .gesture = ダブルクリック
    .touch = ダブルタップ
# While the cursors are shown (C), a click or a tap places cursor A or B on the
# reading nearest to it.
shortcuts-mouse-cursor = 最も近い点にカーソル A/B を配置
    .gesture = クリック (カーソル オン時)
    .touch = タップ (カーソル オン時)
# A long press is a finger held on a touchscreen. Opens a menu to add a marker, copy the reading, place the cursors, set
# reference lines or set an alarm.
shortcuts-mouse-menu = マーカー、コピー、カーソル、基準線、アラーム
    .gesture = 右クリック
    .touch = 長押し
# On a touchscreen only: a tap leaves the crosshair, the two lines that
# cross on a reading, and the readings shown beside it, where the finger
# was; the × beside the readings takes it away.
shortcuts-touch-pin = 十字線と測定値をその位置に固定 (× で削除)
    .gesture = タップ
# The minimap is the strip under the graph showing all the readings:
# dragging in it moves the view, dragging its edges resizes it.
shortcuts-mouse-minimap = 時刻へ移動/ビューポートのサイズ変更
    .gesture = ミニマップ上でドラッグ

## Key names, as the key column above and every hover that names a
## shortcut write them, e.g. Ctrl+O, Esc / Ctrl+W. Use the names printed on
## keyboards in your language. On a Mac the modifiers show as ⌘ ⇧ ⌥ symbols
## where the font has them, and these names aren't used.

shortcuts-key-ctrl = Ctrl
shortcuts-key-shift = Shift
shortcuts-key-alt = Alt
# The key with the Windows logo, as Windows names it in a shortcut
# (Win+Shift+S). Shown on Windows only.
shortcuts-key-win = Win
# The same key as Linux desktops name it (Super+Shift+S). Shown on Linux
# only.
shortcuts-key-super = Super
shortcuts-key-space = Space
shortcuts-key-escape = Esc
# The left and right arrow keys.
shortcuts-key-left = ←
shortcuts-key-right = →
shortcuts-key-home = Home
shortcuts-key-end = End
# The + and - keys, named together for zooming in and out: Ctrl+Plus/Minus.
shortcuts-key-plus = プラス
shortcuts-key-minus = マイナス
# The two thumb buttons on a mouse's side, which browsers use for Back and
# Forward, written where a key's name would be: Ctrl+Mouse back.
shortcuts-key-mouse-back = 戻るボタン
shortcuts-key-mouse-forward = 進むボタン
# In a key's place, for a global key that the desktop picks (Wayland) and
# has not named yet. Keep it short: it is a button's caption.
shortcuts-key-desktop = システムで選択

## The notes in small grey text: one after the last table, one under the
## tables.

# Space, Escape, Up/Down, PgUp/PgDn and Home/End are key names: write them
# the way the key names above do.
shortcuts-note-focused = ボタンやリストにフォーカスがある間、Space キー、方向キー、Home/End キーは、ショートカットではなくそのボタンやリストの操作に使われます。Esc キーを押すと、フォーカスが外れます。
# After it, while a table lists a global key: $mark is the small globe drawn
# before such a key.
shortcuts-note-global = { $mark } は、ほかのアプリにフォーカスがあっても使えるキーを示します。
# Last, while some actions have no key: the tables above leave those out.
# $count is how many. The word that follows it, a link that opens the
# editor, is shortcuts-customize.
shortcuts-note-keyless = まだキーが割り当てられていない操作が、ほかに { $count } 個あります。
# Shown under the tables, and only while they are too tall for the
# dialog and scroll.
shortcuts-note-scroll = ↑/↓キー、PageUp/PageDown キー、Home/End キーでこのヘルプをスクロールできます。

## Ctrl+T on Wayland, where a window can't put itself above the others.

# A message that pops up briefly over the window. Keep it the same as
# settings-always-on-top.wayland.
shortcuts-always-on-top-toast = Wayland では使用できません。ウィンドウを常に手前に表示するには、タイトル バーを右クリックしてください。

## A key the user gave to one of the meter's buttons, pressed while there
## is no such button to press: messages that pop up briefly over the window.
## $button is the button's name as the meter prints it (HOLD, MAX/MIN, Hz/%),
## never translated; the × that leaves a mode is named after its button,
## e.g. REL ×.

# No meter is connected.
shortcuts-meter-not-connected = { $button } を押すには、マルチメーターに接続してください。
# The window is playing back a replay file, which no key press reaches.
shortcuts-meter-replay = リプレイ中はキー入力を受け付けないため、{ $button } は機能しません。
# Connected, but the meter has not sent its first reading yet.
shortcuts-meter-no-reading = { $button } を押すには、マルチメーターから最初の測定値が届くまでお待ちください。
# The connected meter has no button of that name.
shortcuts-meter-no-button = このマルチメーターには { $button } ボタンがありません。
# The meter has the button, but only for other readings: a key offered in
# some functions only, or the × of a mode that is off.
shortcuts-meter-not-now = { $button } は表示中の測定値には使用できません。
