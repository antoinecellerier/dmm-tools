### The connection notices drawn in the reading column under the reading
### (or, in the big-meter modes, its title in place of the reading and the
### rest in a tooltip), and the toasts: the short messages that float under
### the top bar's right end for a few seconds.
###
### ⚙ is the settings button's icon, which the notices point at. The
### notices are hard-wrapped to fit a narrow column: keep their line breaks
### where a line would otherwise run long.

## While there is nothing to show yet, or no more to come.

# The meter is being identified: each kind of meter gets a turn to answer.
connection-detecting = 正在检测万用表…
# A recording being played back reached its last reading.
connection-ended = 回放已结束
# A stretch of a recording being played back that has no readings in it.
connection-no-frames = 回放文件的这一段没有帧
# The meter has gone quiet for a moment. $dots is one to four dots, padded
# with spaces to four characters, that grow while the wait lasts: keep it
# at the end, with nothing after it.
connection-waiting = 正在等待万用表{ $dots }
# Under the waiting title, when a meter is picked in Settings.
connection-waiting-check-selection = 在“设置”(⚙) 中确认所选设备是否正确，或改选“自动检测”
# Under the waiting title, when Settings is on Auto-detect.
connection-waiting-switch-on = 打开万用表的数据传输，或在“设置”(⚙) 中选择型号

## A failed connection: a title naming the problem, the steps to try, and a
## closing line.

# Under a failed connection's steps when a meter is picked in Settings,
# which a detected connect may have saved. $model is that meter, e.g.
# UNI-T UT61E+.
connection-selected-meter = “设置”(⚙) 中选择的是 { $model }。如果万用表不是这个型号，请改选正确的型号或“自动检测”。
# The same when the title above already names the meter picked.
connection-selected-meter-named = 如果万用表不是这个型号，请在“设置”(⚙) 中改选正确的型号或“自动检测”。
# After shared.ftl's unrecognised-data, in a toast: where to report it.
# { project-link } is the top bar's Help & Feedback link.
connection-unrecognised-report = 请通过顶栏中的“{ project-link }”报告此问题。
# After shared.ftl's unlisted-bluetooth-name, in a toast: where to report
# the name, unless its owner chose it. { project-link } as above.
connection-unlisted-name-report = 如果万用表出厂时就是这个名称，请通过顶栏中的“{ project-link }”报告该名称。
# The closing line under the steps. "Connect" is the top bar's button.
connection-click-connect = 解决问题后，再次选择“连接”。
# The notice's title when the device chosen on Settings' Bluetooth device
# row did not answer. $name is that device's name, e.g. CM2100B.
connection-chosen-not-heard = 蓝牙未检测到 { $name }
# A button under a notice about the chosen Bluetooth device. "Bluetooth
# device" and "Auto" are the Settings row and its first entry.
connection-chosen-auto = 将“蓝牙设备”设为“自动”
    .hover = 改为按名称查找万用表
# Under a notice that no meter was found: a line that unfolds into the other
# Bluetooth devices in range, each a button. $count is 1 or more.
connection-others-heard =
    { $count ->
       *[other] 另外检测到 { $count } 个蓝牙设备
    }
# Under that line, above the devices. $meter is the meter picked on the
# Device row, e.g. UNI-T UT61E+. The .hover is each device button's.
connection-others-pick = 如果其中有你的万用表，选择该设备即可作为 { $meter } 打开。
    .hover = 打开此设备，并在“蓝牙设备”中选定
# The same while the Device row is on Auto-detect. "Settings" and "Device"
# are the panel and its row.
connection-others-pick-auto = 如果其中有你的万用表，请选择该设备，型号会自动检测。如果读数不对，请在“设置”→“设备”中选择型号。
# The closing line after the Bluetooth steps when nothing answered at the
# address given with --adapter, a command-line option kept as it is. "It"
# is the scan command the steps above name.
connection-restart-with-address = 将 --adapter 设为该命令输出的地址，然后重新启动。

# A meter that connects over Bluetooth only, and Bluetooth was not looked at.
connection-bluetooth-not-searched = 未查找蓝牙设备
# Under that title when Bluetooth is switched off. $error is the sentence
# saying why it was not searched; $hint says how to switch it
# on.
connection-bluetooth-not-searched-off = { $error }。{ $hint }
# Under that title otherwise. $error is the sentence saying why.
connection-bluetooth-not-searched-why = { $error }。

# --adapter, a command-line option, named a USB device that isn't there.
connection-adapter-not-found = 找不到适配器
# $selector is the value given with --adapter.
connection-adapter-not-matched = 没有设备与 --adapter '{ $selector }' 匹配。
# After the list of what is plugged in.
connection-adapter-restart = 使用正确的 --adapter 值重新启动。

# The cable or Bluetooth link is up but no meter answered. $link is usb (a
# USB cable), adapter (a Bluetooth adapter plugged into the meter) or radio
# (the meter's own Bluetooth). A list of meters and their steps follows the
# colon.
connection-not-identified =
    { $link ->
        [adapter] 蓝牙适配器已连接，但没有识别到万用表。
        [radio] 蓝牙链路已建立，但没有识别到万用表。
       *[usb] USB 连接线已插入，但没有识别到万用表。
    }

    打开万用表的数据传输，或在“设置”(⚙) 中选择型号:
# After that list.
connection-not-identified-report = 万用表已在传输数据但仍无法识别? 请在“设置”(⚙) 中选择型号，并报告此问题。

# The meter stopped answering. $link is usb (a USB cable), adapter (a
# Bluetooth adapter plugged into the meter), radio (the meter's own
# Bluetooth) or none (a simulated meter, on no link). $model is the meter
# picked, e.g. UNI-T UT61E+; $steps are its own steps for switching data
# transmission on, several lines.
connection-no-response =
    { $link ->
        [usb]
            USB 连接线已插入，但万用表
            没有响应 (已选择 { $model })。
        [adapter]
            蓝牙适配器已连接，但万用表
            没有响应 (已选择 { $model })。
        [radio]
            蓝牙链路已建立，但万用表
            没有响应 (已选择 { $model })。
       *[none]
            连接已建立，但万用表
            没有响应 (已选择 { $model })。
    }

    如果设备选错了，请在“设置”(⚙) 中更改，或改选“自动检测”。
    否则，开启数据传输:
    { $steps }
# The same, on Auto-detect: no meter is picked to name.
connection-no-response-auto =
    打开万用表的数据传输，
    或在“设置”(⚙) 中选择型号。

# The meter answered, but with data that could not be read: a corrupt
# frame, or a mode this tool does not know. The error itself follows.
connection-bad-data = 万用表发送的数据无法读取
# A dropped link that was not reconnected. shared.ftl's several-cables
# follows, then connection-several-cables-action. "Connect" is the top bar's
# button.
connection-several-cables = 连接已断开
connection-several-cables-action = 只保留这台万用表的连接线，拔下其他连接线，然后单击“连接”。
# A toast, when that notice ends a running recording. What it holds can still
# be exported.
connection-several-cables-recording = 记录已停止: 连接已断开，且无法将这台万用表的 USB 连接线与其他连接线区分开
# A toast, when a different meter answers the session during a recording,
# as after a reconnect under Auto-detect or a device picked in Settings.
# $meter is the meter that answered, a model name. What was recorded can
# still be exported.
connection-other-meter-recording = 记录已停止: 响应的是 { $meter }，而不是开始记录时的万用表。已记录的数据仍可导出。
# Any other failure to connect or to keep reading. The error itself
# follows, then connection-click-connect.
connection-failed = 连接失败
# The reading thread crashed, or the system refused to start it. $detail is
# the crash's or the system's own text, which stays English. Followed by
# connection-click-connect.
connection-internal-error = 内部错误: { $detail }
# A meter that stopped answering in the middle of a session. $title is the
# shared notice title, "No response from meter".
connection-no-response-check = { $title }，请检查所选设备和数据传输
# The reading thread stopped by itself: it crashed, or gave up connecting.
connection-acquisition-stopped = 采集意外停止，请重新连接以继续

# The last line of a notice for a meter whose support isn't fully verified;
# a link. $warning is the sentence saying how far it is verified.
connection-feedback = { $warning }提供反馈。
    .hover = 打开 GitHub 议题页面

## The notice under the reading when the Bluetooth link delivers readings
## two at a time, which can end with a command that fixes it.

# Copies the command to the clipboard.
connection-late-copy = 复制
# A toast, once the command is copied.
connection-late-copied = 命令已复制
# The notice's last line, on a link the tool has no fix for yet.
# { project-link } is the top bar's Help & Feedback link.
connection-late-report = 请通过顶栏中的“{ project-link }”报告此问题，并注明万用表型号和操作系统。

## The note under the reading that asks, once, for a capture of a meter whose
## support is experimental. A capture is a guided run of the dmm-cli tool
## that records what the meter sends in each of its modes.

connection-capture-ask-title = 帮助验证这款万用表
# $warning is the sentence saying how far the meter's support is verified,
# which names the meter. "yours" is the reader's own meter.
connection-capture-ask-body = { $warning }用你手上的这台万用表进行一次引导式捕获，是对本项目最有价值的贡献: 既能确认哪些功能正常，也能让发现的问题得到修复。
# The same on a phone, which has no dmm-cli to run the capture with;
# $warning as above.
connection-capture-ask-body-computer = { $warning }在此应用断开连接后，用电脑上的 dmm-cli 对你手上的这台万用表进行一次引导式捕获，这是对本项目最有价值的贡献: 既能确认哪些功能正常，也能让发现的问题得到修复。
# Above the command that runs the capture: this window has the meter, and
# the command needs it. Copy is the button after the command, and the note
# goes when the top bar's Disconnect is pressed, so the copy comes first.
connection-capture-ask-disconnect = 复制此命令，断开连接后再运行:
# A link to the contributors' guide on GitHub; ↗ marks a link.
connection-capture-ask-link = 如何捕获 ↗
    .hover = 打开 GitHub 上的捕获指南

## Toasts.

# After shared.ftl's saved-mock-mode-unknown. Mock mode is the setting's
# name in Settings.
connection-saved-mock-mode-unknown-action = 在“设置”(⚙) 中为“仿真模式”选择一项。
# A meter identified itself while Settings was on Auto-detect. $meter is
# its name, e.g. UNI-T UT61E+. $saved is yes when Settings now names it, no
# for a session that detects every time.
connection-detected =
    { $saved ->
        [yes] 已检测到 { $meter }，并保存为当前设备。在“设置”中选择“自动检测”可重新探测。
       *[no] 已检测到 { $meter }
    }
# The same, when the name the meter gave for itself differs; $meter and
# $saved as there. $reported is that name, e.g. UT216XD.
connection-detected-reports =
    { $saved ->
        [yes] 已检测到 { $meter } (万用表报告的名称为“{ $reported }”)，并保存为当前设备。在“设置”中选择“自动检测”可重新探测。
       *[no] 已检测到 { $meter } (万用表报告的名称为“{ $reported }”)
    }
# Detection settled on a meter, then the meter named another. $reported is
# the name it gave, $named the model it belongs to. $saved is yes when
# Settings now names that model.
connection-named-after-detection =
    { $saved ->
        [yes] 万用表报告的名称为“{ $reported }”，已保存为当前设备: 请重新连接，以便按 { $named } 读取。
       *[no] 万用表报告的名称为“{ $reported }”: 请重新连接，以便按 { $named } 读取。
    }

# The recording stopped because Buffer size, in Settings, was lowered below
# what it held. $count is how many samples it took, $kept the same number
# written short, e.g. 1.2K. Export… is a button.
connection-buffer-shrunk =
    { $count ->
       *[other] 记录已停止，已保留 { $kept } 个样本，单击“导出…”可保存
    }
# The recording filled the buffer. $count is its size in samples, $kept the
# same number written short, e.g. 500K.
connection-buffer-full =
    { $count ->
       *[other] 记录已停止: 缓冲区已满 ({ $kept } 个样本)
    }

# A button command sent to the meter failed. $command is its name as the
# meter's protocol knows it, e.g. hold; $error says why.
connection-command-failed = 命令 '{ $command }' 失败: { $error }
# Switching a meter setting failed. $setting is mode, range or the
# setting's lowercase name as the command line takes it (hold, rel, minmax,
# peak); $error says why.
connection-switch-failed =
    { $setting ->
        [mode] 切换模式失败: { $error }
        [range] 切换量程失败: { $error }
       *[other] 切换 { $setting } 失败: { $error }
    }
# One of the two messages above ($failed), then what to do about it, a
# sentence of its own ($remedy): what to pick when the meter is another
# model (shared.ftl's choose-meter-gui), or what to check after a refused
# switch (switch-check-dial).
connection-failed-then = { $failed }。{ $remedy }

# The × that closes a toast or a notice.
connection-dismiss =
    .hover = 关闭
    .a11y = 关闭通知
