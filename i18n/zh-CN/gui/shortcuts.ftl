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
shortcuts-title = 快捷键和手势
# The × button at the right end of the title row, which closes the dialog:
# its name for a screen reader.
shortcuts-close =
    .a11y = 关闭快捷键帮助

# The button left of the ×, which swaps the tables for the editor below,
# where the keys are changed. Not shown on a phone.
shortcuts-customize = 自定义…
    .hover = 更改各项操作的快捷键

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
shortcuts-edit-title = 自定义快捷键
# The button that returns to the tables.
shortcuts-edit-done = 完成
    .hover = 返回快捷键列表
# Under the title: what the pointer does. × and + are the small buttons
# beside each key and after an action's keys; write them as they are.
shortcuts-edit-intro = 单击快捷键可更改，单击 × 可移除，单击 + 可添加。
# The second and third groups' headings: the keys that move the graph's
# view, then the keys that show or hide what is drawn over its line.
shortcuts-edit-graph-navigation = 图表导航
shortcuts-edit-graph-overlays = 图表叠加内容
# Rows the tables above fold into one ("Shorter / longer time window",
# "Scroll view") or leave out (the key that opens this dialog).
shortcuts-edit-help = 打开快捷键和手势帮助
shortcuts-edit-graph-shorter = 缩短时间窗口
shortcuts-edit-graph-longer = 延长时间窗口
shortcuts-edit-graph-back = 向左滚动视图
shortcuts-edit-graph-forward = 向右滚动视图
# One of an action's keys, a small button showing $key: what a screen
# reader says for it. Enter, Delete and Backspace are key names.
shortcuts-edit-key =
    .a11y = { $action }: { $key }。按 Enter 可更改，按 Delete 或 Backspace 可移除
    .hover = 单击后按下要改用的键。按 Delete 或 Backspace 可移除。
# The × joined to the right of each key's button: a click takes that key
# from the action.
shortcuts-edit-remove =
    .a11y = { $action }: 移除 { $key }
    .hover = 移除此快捷键
# The + button at the end of an action's keys.
shortcuts-edit-add =
    .a11y = { $action }: 添加快捷键
    .hover = 为此操作再添加一个快捷键
# The menu the + button opens on a system that has global keys: its two
# choices, with the hover of each. After either, the row waits for the key.
shortcuts-edit-add-key = 添加快捷键
    .hover = 仅在此窗口获得焦点时有效的快捷键
shortcuts-edit-add-global = 添加全局快捷键…
    .hover = 在其他应用中也有效的快捷键
# The second choice's hover on a desktop that picks global keys itself
# (Wayland): the row waits for nothing, the desktop shows a dialog of its
# own in which the user chooses the key.
shortcuts-edit-add-desktop =
    .hover = 在其他应用中也有效的快捷键。桌面环境会询问使用哪个键。
# A key's button, as shortcuts-edit-key, for a global key, which shows a
# small globe before $key.
shortcuts-edit-global-key =
    .a11y = { $action }: { $key }，在其他应用中也有效。按 Enter 可更改，按 Delete 或 Backspace 可移除
    .hover = 在其他应用中也有效。单击后按下要改用的键。按 Delete 或 Backspace 可移除。
# The same for a global key the desktop picked (Wayland): $key is that key,
# e.g. Super+Shift+E, or in the desktop's own words where the app can't read
# them, or shortcuts-key-desktop until it has said. The
# app cannot change this key itself; a click opens the desktop's own
# settings for the app's shortcuts.
shortcuts-edit-desktop-key =
    .a11y = { $action }: { $key }，在其他应用中也有效。按 Enter 可在系统的快捷键设置中更改，按 Delete 或 Backspace 可移除
    .hover = 在其他应用中也有效。单击可在系统的快捷键设置中更改。按 Delete 或 Backspace 可移除。
# The same on a desktop that has no such settings to open, or for a key the
# desktop has not assigned: a click makes the desktop show its dialog again.
shortcuts-edit-desktop-key-ask =
    .a11y = { $action }: { $key }，在其他应用中也有效。按 Enter 可让桌面环境重新询问使用哪个键，按 Delete 或 Backspace 可移除
    .hover = 在其他应用中也有效。单击可让桌面环境重新询问使用哪个键。按 Delete 或 Backspace 可移除。
# The ↺ button at the end of a changed row.
shortcuts-edit-reset =
    .a11y = { $action }: 恢复默认快捷键
    .hover = 恢复此操作的默认快捷键
# What a key's button, or the +, reads while the editor waits for the key
# to use. Keep it short: it is a button's caption.
shortcuts-edit-press = 按下一个键…
    .a11y = { $action }: 按下要使用的键，按 Esc 取消
# Under the row while it waits. A mouse's side buttons are the two under
# the thumb. Esc is a key name.
shortcuts-edit-capture = 按下要使用的键或鼠标侧键。按 Esc 取消。如果没有反应，说明该键已被系统占用。
# The same while the row waits for a global key.
shortcuts-edit-capture-global = 按下一个键，设为在其他应用中也有效的快捷键。按 Esc 取消。如果没有反应，说明该键已被系统占用。
# Under the row, when the key pressed can't be anyone's shortcut. $key is
# the key pressed. Tab and Enter are key names.
shortcuts-edit-refused-tab = { $key } 用于在控件之间移动，不能用作快捷键。
shortcuts-edit-refused-enter = { $key } 用于激活获得焦点的控件，不能用作快捷键。
# Copy, paste, undo and the like.
shortcuts-edit-refused-text = { $key } 用于在输入框中编辑文本，不能用作快捷键。
shortcuts-edit-refused-zoom = { $key } 用于缩放，不能重新分配。
shortcuts-edit-refused-close = { $key } 用于关闭此对话框或窗口，不能重新分配。
shortcuts-edit-refused-quit = { $key } 用于退出应用，不能重新分配。
shortcuts-edit-refused-minimize = { $key } 用于最小化窗口，不能重新分配。
# A side button of the mouse pressed for a global key. $key is the button,
# e.g. Mouse back.
shortcuts-edit-refused-global = { $key } 是鼠标按钮，只有键盘上的键才能设为全局快捷键。
# Notes in a frame under a row that has a global key, shown for as long as
# they are true. $key is the global key. The first: the key works, and since
# it is one that types (a letter, Space, an arrow) no other app gets it any
# more. Ctrl and Alt are key names.
shortcuts-edit-global-typing = 此应用运行期间，其他应用都收不到 { $key }，在别处也就无法输入这个键。改用带 Ctrl 或 Alt 的组合键，或改用功能键，可避免这种情况。
# The second: another app has made the key its own global key first, so
# pressing it does nothing in this app, focused or not.
shortcuts-edit-global-taken = { $key } 已被另一个应用设为全局快捷键，此应用收不到这个键。请另选一个键。
# The others: the system does not send the key to the app from elsewhere,
# and why. The key still works as an ordinary key of this window.
shortcuts-edit-global-no-key = 系统在此键盘上找不到可注册的 { $key }，因此该快捷键仅在此窗口获得焦点时有效。
shortcuts-edit-global-failed = { $key } 在系统中的注册已失效，因此该快捷键仅在此窗口获得焦点时有效。
shortcuts-edit-global-unsupported = 此系统不为应用提供全局快捷键，因此 { $key } 仅在此窗口获得焦点时有效。
# On a desktop that decides about global keys itself (Wayland): it was asked
# for the key and has not answered yet. It usually shows the user a dialog
# of its own, which lists the keys the app asks for.
shortcuts-edit-global-pending = 正在等待桌面环境确认 { $key }。桌面环境可能会弹出对话框，也可以在对话框中改用其他键。
# The desktop, or the user in its dialog, gave the action another key than
# the one pressed here. $key is the key that was asked for and $granted the
# key that works, e.g. Ctrl+Alt+T, or in the desktop's own words where the
# app can't read them; the key's button shows $granted.
shortcuts-edit-global-granted-as = 申请的是 { $key }，但桌面环境分配了 { $granted }。可在系统的快捷键设置中更改。
# The desktop's dialog was dismissed, or the key was left out in it.
shortcuts-edit-global-denied = 桌面环境未批准将 { $key } 设为全局快捷键，因此该快捷键仅在此窗口获得焦点时有效。如需再次申请，请移除后重新添加。
# The same notes for a global key the desktop picks, which has no key to
# name here. The first: the desktop was asked and has not answered.
shortcuts-edit-desktop-pending = 正在等待桌面环境响应，请在弹出的对话框中选择要使用的键。
# Its dialog was dismissed, or the action was given no key in it.
shortcuts-edit-desktop-denied = 桌面环境没有为此操作分配快捷键。单击该快捷键可让桌面环境重新询问。
shortcuts-edit-desktop-failed = 桌面环境已停止响应，因此该操作没有全局快捷键。
# The settings ask for a key the desktop picks, and this system has global
# keys but no desktop that picks them: the user chooses the key in this
# dialog instead.
shortcuts-edit-desktop-needs-key = 此系统的全局快捷键在这里选择: 单击该快捷键，然后按下要使用的键。
shortcuts-edit-desktop-unsupported = 此系统不为应用提供全局快捷键，因此这个快捷键在这里不起作用。
# A message that pops up briefly after a global key was removed on a desktop
# that picks global keys itself (Wayland): the app has let go of the key,
# but the desktop keeps a list of its own that the app cannot change.
shortcuts-edit-global-left = 已移除的全局快捷键可能仍列在系统的快捷键设置中，请到那里一并删除。
# A message that pops up briefly when the desktop's own dialog for a new
# global key was cancelled, or closed without a key for it (Wayland): the
# app takes the key off the action again. $action is the action's name,
# e.g. "Toggle recording".
shortcuts-edit-desktop-turned-down = 桌面环境没有为“{ $action }”分配快捷键，因此已移除该操作的全局快捷键。
# Under the row, when the key pressed is another action's: $action is that
# other action's name. A question in a frame, with two buttons under it:
# first the one that changes nothing, then Replace; keep its name the same
# as shortcuts-edit-replace.
shortcuts-edit-conflict = { $key } 已分配给“{ $action }”。单击“替换”将改为分配给此操作。
shortcuts-edit-replace = 替换
shortcuts-edit-cancel = 取消
# The third group's heading, for the buttons on the meter itself. $model is
# the meter's name, e.g. UNI-T UT61E+.
shortcuts-edit-meter = 万用表按键 ({ $model })
# The same heading while no meter is connected or picked.
shortcuts-edit-meter-any = 万用表按键
# Small grey text under that heading. Device is the setting where the
# meter's model is picked: write it as settings-device does.
shortcuts-edit-meter-caption = 此万用表的按键。为其他型号设置的快捷键会保留。
shortcuts-edit-meter-any-caption = 连接万用表，或在“设备”中选择型号，即可一并列出该型号的按键。
# A list under the groups that opens when clicked: keys saved for buttons
# the meter above does not have.
shortcuts-edit-others = 为其他万用表保存的快捷键
# The button on each of its rows. $button is the button's name in the
# settings file, a lower-case word such as hold or select2.
shortcuts-edit-others-remove = 移除
    .a11y = 移除为 { $button } 保存的快捷键
# Small grey text under the list. Ctrl is a key name.
shortcuts-edit-note = 编辑备注时，不带 Ctrl 的快捷键会改为在备注框中输入文字。
# A button in the title row of this dialog, on the tables and on the
# editor, shown while any action's keys are not the defaults. The … says
# that a question follows. .short is the caption where the row has no room
# for the whole one.
shortcuts-reset = 重置快捷键…
    .short = 重置…
    .hover = 将所有操作恢复为默认快捷键 (会先确认)
# The prompt that button opens before anything changes: its title, its
# text, and its two buttons, first the one that changes nothing, which has
# the focus, then the one that goes ahead. Name the two differently from the
# button above and from each other.
shortcuts-reset-heading = 将所有快捷键恢复为默认值?
shortcuts-reset-text = 自定义的快捷键将会丢失。
shortcuts-reset-keep = 保留现有快捷键
shortcuts-reset-confirm = 全部恢复默认
# The message that confirms it was done.
shortcuts-reset-done = 快捷键已恢复为默认值
# The same where a global key went with them on a desktop that picks global
# keys itself (Wayland), which keeps a list of its own.
shortcuts-reset-done-desktop = 快捷键已恢复为默认值。系统的快捷键设置中可能仍列有这些全局快捷键，请到那里一并删除。

# In a table's key column, for an action the user left without a key. Words,
# and in brackets: a dash or any other sign there reads as the name of a key.
shortcuts-no-key = (未设置)
# A button's hover with the keys that do the same: $text is the hover's
# sentence, e.g. Start recording, and $keys the keys as this computer writes
# them, e.g. Ctrl+R or ⌘R, or two as [ / ].
shortcuts-key-hint = { $text } ({ $keys })

## The General table: the app's own shortcuts, shown in the left column of
## the dialog when it is wide.

# The table's heading.
shortcuts-general = 常规
# Ctrl+O: connects to the meter, or disconnects while connected.
shortcuts-connect = 连接/断开连接
# Space: pauses reading the meter, or resumes while paused.
shortcuts-pause = 暂停/继续
# Ctrl+L: clears the graph and the Statistics panel.
shortcuts-clear = 清除图表和统计
# Ctrl+R: starts or stops recording.
shortcuts-record = 开始/停止记录
# Ctrl+E: opens the dialog that saves the recording as a CSV file.
shortcuts-export = 导出 CSV…
# The next four have no key until the user gives them one, and are listed
# here once they have: each opens the same dialog for another file, as the
# entries of the menu on the Export… button's arrow do (export-json and the
# messages after it). JSON and CSV are the file types' names.
shortcuts-export-json = 导出 JSON…
shortcuts-export-replay = 导出回放文件…
# Only the readings the user put a marker on.
shortcuts-export-marked-csv = 导出带标记的读数 (CSV)…
shortcuts-export-marked-json = 导出带标记的读数 (JSON)…
# Ctrl+I: opens the dialog that picks a file to open.
shortcuts-import = 导入文件…
# N: puts a numbered marker on the reading the meter shows now.
shortcuts-add-marker = 在当前读数处添加标记
# Ctrl+N: the same, then puts the caret in the marker's note.
shortcuts-add-marker-note = 添加标记并填写备注
# Ctrl+B: steps the big meter (the reading drawn large) through off, full
# window and a minimal strip.
shortcuts-big-meter = 循环切换大字显示 (关/全窗口/极简)
# Ctrl+, (⌘, on macOS): opens the settings panel under the top bar, or
# closes it.
shortcuts-settings = 显示/隐藏设置
# Ctrl+T: keeps the window above other windows, or stops doing so.
shortcuts-always-on-top = 切换窗口置顶
# The same row on Wayland, where the window can't do it and the row is
# greyed. Keep the part after the colon the same as
# settings-always-on-top.wayland and shortcuts-always-on-top-toast.
shortcuts-always-on-top-wayland = 窗口置顶: Wayland 下无法使用，右键单击标题栏可让窗口保持在其他窗口之上
# Ctrl+D: hides or shows the window's title bar and border.
shortcuts-decorations = 切换标题栏和边框
# F11 (Ctrl+⌘+F on macOS): fills the screen with the window, or returns.
shortcuts-fullscreen = 切换全屏
# ⌘M, on macOS only: minimises the window.
shortcuts-minimize = 最小化窗口
# Ctrl+Plus/Minus: makes everything in the window larger or smaller.
shortcuts-zoom = 放大/缩小
# Ctrl+0: returns everything to its normal size.
shortcuts-zoom-reset = 将缩放重置为 100%
# Esc or Ctrl+W: closes this dialog.
shortcuts-close-help = 关闭此帮助
# Ctrl+Q or Ctrl+W: closes the app.
shortcuts-quit = 退出
# After the app's own rows, one for each button of the meter the user gave
# a key to, in the editor below: the key presses that button, as a click on it
# under the reading does. $button is the button's name as the meter prints
# it (HOLD, MAX/MIN, Hz/%), never translated; the × that leaves a mode is
# named after its button, e.g. REL ×.
shortcuts-meter-press = 按万用表上的 { $button } 键

## The two tables of keys that act on the graph, while no button or field
## has the keyboard: the keys that move its view, then, lower down, the keys
## that show or hide what is drawn over its line.

# The first table's heading.
shortcuts-graph-navigation = 图表导航 (键盘)
# [ and ]: pick the next shorter or longer span of time the graph shows.
shortcuts-graph-window = 缩短/延长时间窗口
# The Left and Right arrow keys: move the graph back or forward in time.
shortcuts-graph-scroll = 滚动视图
# Home: shows the start of the readings.
shortcuts-graph-start = 跳到开头
# End: shows the newest readings and follows them again.
shortcuts-graph-live = 跳到实时数据
# Ctrl+Left and Ctrl+Right: show whatever the graph draws before or after
# the place it is at along the time axis, and pick it out for a moment: a
# marker, a trigger marker, a gap or an overload, a cursor.
shortcuts-graph-event-previous = 上一个事件
shortcuts-graph-event-next = 下一个事件
# Shift+Left and Shift+Right: the same for markers alone.
shortcuts-graph-marker-previous = 上一个标记
shortcuts-graph-marker-next = 下一个标记
# The next six have no key until the user gives them one, and are listed
# here once they have. A trigger: the mark where the line goes through a
# reference line, the "trigger markers" of the T key below.
shortcuts-graph-trigger-previous = 上一个触发标记
shortcuts-graph-trigger-next = 下一个触发标记
# A gap: a stretch with no readings. An overload: one where the meter read
# over its range.
shortcuts-graph-break-previous = 上一处间断或超量程
shortcuts-graph-break-next = 下一处间断或超量程
# The two measurement cursors, named A and B on the graph.
shortcuts-graph-cursor-a = 跳到光标 A
shortcuts-graph-cursor-b = 跳到光标 B
# The second table's heading.
shortcuts-graph-overlays = 图表叠加内容 (键盘)
# M: shows or hides the line drawn at the mean of the readings.
shortcuts-graph-mean = 显示/隐藏平均值线
# X: shows or hides the band between the lowest and highest readings.
shortcuts-graph-band = 显示/隐藏包络线
# H: shows or hides the histogram beside the graph.
shortcuts-graph-histogram = 显示/隐藏直方图
# R: shows or hides the reference lines, and puts the caret in the field
# where their values are typed.
shortcuts-graph-reference = 显示/隐藏参考线，并输入参考值
# T: shows or hides marks where the readings cross a reference line; Ref is
# the graph's chip that shows the reference lines.
shortcuts-graph-triggers = 显示/隐藏触发标记 (需开启“参考”)
# C: shows or hides the two cursors that measure between points.
shortcuts-graph-cursors = 显示/隐藏光标

## The Graph (mouse and touch) table: what the mouse, or a finger on a
## touchscreen, does on the graph. Each message is what the gesture does;
## its .gesture is the mouse's gesture, in the left column, and its .touch
## the finger's, on a second line under it, where both do the same. Shift and Ctrl are key names: keep them as they are, the
## way the key column spells them.

# The table's heading.
shortcuts-graph-mouse = 图表 (鼠标和触摸)
# .swipe is the same on a laptop touchpad: two fingers moved left or right
# together.
shortcuts-mouse-drag = 在历史数据中向左/向右平移
    .gesture = 拖动
    .swipe = 双指滑动
# The box dragged out sets both the span of time and the range of values
# shown. $shift is the Shift key's name, or ⇧ on a Mac.
shortcuts-mouse-box-zoom = 框选缩放 (时间和数值)
    .gesture = { $shift } + 拖动
# X axis: the time axis. Zooms around the mouse pointer; a pinch is two
# fingers moved apart or together on a touchscreen. $ctrl is the key's
# name: Ctrl, or Cmd or ⌘ on a Mac.
shortcuts-mouse-zoom = 以鼠标指针为中心缩放 X 轴
    .gesture = { $ctrl } + 滚轮
    .touch = 双指张合
# The wheel alone scrolls the window's panels, not the graph.
shortcuts-mouse-scroll = 滚动面板
    .gesture = 滚轮
# Follows the newest readings again and fits the value axis to them.
shortcuts-mouse-reset = 重置为实时跟随和自动 Y 轴
    .gesture = 双击
    .touch = 点按两次
# While the cursors are shown (C), a click or a tap places cursor A or B on the
# reading nearest to it.
shortcuts-mouse-cursor = 将光标 A/B 放到最近的点
    .gesture = 单击 (光标开启时)
    .touch = 点按 (光标开启时)
# A long press is a finger held on a touchscreen. Opens a menu to add a marker, copy the reading, place the cursors, set
# reference lines or set an alarm.
shortcuts-mouse-menu = 标记、复制、光标、参考线、报警
    .gesture = 右键单击
    .touch = 长按
# On a touchscreen only: a tap leaves the crosshair, the two lines that
# cross on a reading, and the readings shown beside it, where the finger
# was; the × beside the readings takes it away.
shortcuts-touch-pin = 在点按处保留十字线和读数，点按 × 可移除
    .gesture = 点按
# The minimap is the strip under the graph showing all the readings:
# dragging in it moves the view, dragging its edges resizes it.
shortcuts-mouse-minimap = 跳到某个时间/调整视区大小
    .gesture = 拖动缩略图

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
shortcuts-key-space = 空格键
shortcuts-key-escape = Esc
# The left and right arrow keys.
shortcuts-key-left = 向左键
shortcuts-key-right = 向右键
shortcuts-key-home = Home
shortcuts-key-end = End
# The + and - keys, named together for zooming in and out: Ctrl+Plus/Minus.
shortcuts-key-plus = 加号
shortcuts-key-minus = 减号
# The two thumb buttons on a mouse's side, which browsers use for Back and
# Forward, written where a key's name would be: Ctrl+Mouse back.
shortcuts-key-mouse-back = 鼠标后退键
shortcuts-key-mouse-forward = 鼠标前进键
# In a key's place, for a global key that the desktop picks (Wayland) and
# has not named yet. Keep it short: it is a button's caption.
shortcuts-key-desktop = 由系统指定

## The notes in small grey text: one after the last table, one under the
## tables.

# Space, Escape, Up/Down, PgUp/PgDn and Home/End are key names: write them
# the way the key names above do.
shortcuts-note-focused = 焦点在按钮或列表上时，空格键、方向键和 Home/End 只对该控件起作用，按 Esc 可取消焦点。
# After it, while a table lists a global key: $mark is the small globe drawn
# before such a key.
shortcuts-note-global = { $mark } 表示在其他应用中也有效的快捷键。
# Last, while some actions have no key: the tables above leave those out.
# $count is how many. The word that follows it, a link that opens the
# editor, is shortcuts-customize.
shortcuts-note-keyless = 另有 { $count } 个操作尚未设置快捷键。
# Shown under the tables, and only while they are too tall for the
# dialog and scroll.
shortcuts-note-scroll = 按向上键/向下键、Page Up/Page Down 或 Home/End 可滚动此帮助。

## Ctrl+T on Wayland, where a window can't put itself above the others.

# A message that pops up briefly over the window. Keep it the same as
# settings-always-on-top.wayland.
shortcuts-always-on-top-toast = Wayland 下无法使用，右键单击标题栏可让窗口保持在其他窗口之上

## A key the user gave to one of the meter's buttons, pressed while there
## is no such button to press: messages that pop up briefly over the window.
## $button is the button's name as the meter prints it (HOLD, MAX/MIN, Hz/%),
## never translated; the × that leaves a mode is named after its button,
## e.g. REL ×.

# No meter is connected.
shortcuts-meter-not-connected = 请先连接万用表，再按 { $button }
# The window is playing back a replay file, which no key press reaches.
shortcuts-meter-replay = 回放时不接受按键，{ $button } 无效
# Connected, but the meter has not sent its first reading yet.
shortcuts-meter-no-reading = 请等万用表发来第一个读数后再按 { $button }
# The connected meter has no button of that name.
shortcuts-meter-no-button = 此万用表没有 { $button } 键
# The meter has the button, but only for other readings: a key offered in
# some functions only, or the × of a mode that is off.
shortcuts-meter-not-now = { $button } 不适用于当前显示的读数
