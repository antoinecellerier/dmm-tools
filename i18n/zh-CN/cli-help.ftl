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
    .about = 适用于 USB 和蓝牙数字万用表的命令行工具
# dmm-cli --lang
dmm-cli--lang =
    .help = 消息和帮助的语言，或用 `system` 采用系统语言。省略时，依次采用设置文件中的 `language` (由 'dmm-cli config' 或 dmm-gui 的“语言”一行设置)，再采用系统语言
# dmm-cli list
list =
    .about = 列出已连接的 USB 连接线，以及蓝牙范围内的适配器和万用表
# dmm-cli info
info =
    .about = 连接并打印设备信息
# dmm-cli read
read =
    .about = 持续读取测量值
# dmm-cli read --interval-ms
read--interval-ms =
    .help = 每隔指定的毫秒数最多保留一个读数 (0 = 保留万用表产生的每个读数)
# dmm-cli read --format
# .value-… says what that value does, in --help's list of values.
read--format =
    .help = 输出格式 [默认值: text，或由 -o 的扩展名决定]
    .value-replay = 万用表发出的原始帧，供 --replay 回放
# dmm-cli read --output
read--output =
    .help = 输出文件 (未指定时输出到 stdout)。省略文件名时，按万用表、模式和运行开始时间命名文件
# dmm-cli read --marked-only
read--marked-only =
    .help = 只写入带标记的读数。标记来自 --import 或 --replay 的文件，或在 --alarm-high/-low 报警时添加。没有带标记的读数时，不写入任何内容
# dmm-cli read --count
read--count =
    .help = 读数个数 (0 = 不限: 按 Ctrl+C 停止，或到 --replay 文件结束)
# dmm-cli read --no-reconnect
read--no-reconnect =
    .help = 与万用表的连接断开时结束运行，不重新连接
# dmm-cli read --integrate
read--integrate =
    .help = 显示累积的时间积分 (电流模式为电荷量，电压模式为 V·s)
# dmm-cli read --scale
read--scale =
    .help = 将以基本单位 (V, A, Ω, …) 表示的读数乘以 FACTOR。10 mV/A 的电流钳用 --scale 100；100:1 的探头也用 --scale 100
# dmm-cli read --offset
read--offset =
    .help = 换算后加上 VALUE (--scale 1.8 配合 32 可将 °C 转换为 °F)
# dmm-cli read --unit
read--unit =
    .help = 不使用万用表的基本单位，改用此单位标注换算后的读数。数值不做转换，前缀由 --scale 决定: 例如要以 mA 显示 10 mV/A 电流钳的读数，应使用 --scale 100000 --unit mA
# dmm-cli read --alarm-high
read--alarm-high =
    .help = 读数升到 VALUE 以上时报警。VALUE 使用基本单位 (V, A, Ω, …)，换算后的读数则使用 --unit 指定的单位。带单位的值 (4980mV, 10kohm) 还会将报警限定于该物理量的读数，只带前缀的值 (4.7k) 则只起倍乘作用
# dmm-cli read --alarm-low
read--alarm-low =
    .help = 读数降到 VALUE 以下时报警，写法同 --alarm-high
# dmm-cli read --alarm-hysteresis
read--alarm-hysteresis =
    .help = 读数须从限值回退多少，才会再次触发同一限值的报警: 以限值的单位给出的数值，或限值的百分比 (`1%`) [默认值: 万用表末位的几个字]
# dmm-cli read --alarm-bell
read--alarm-bell =
    .help = 每次报警时让终端响铃
# dmm-cli read --replay
read--replay =
    .help = 回放由 --format replay 写入的文件，不打开万用表，文件回放完即结束
# dmm-cli read --import
read--import =
    .help = 读取导出的 CSV、JSON 或回放文件，不打开万用表，也不等待: 用于转换文件或打印文件摘要
# dmm-cli command
command =
    .about = 向万用表发送按键命令。不带参数运行可列出所选设备的可用命令
# dmm-cli command <ACTION>
command--action =
    .help = 命令名 (不带参数运行可查看可用命令)
# dmm-cli get
get =
    .about = 列出万用表某项设置当前可切换的值。不带参数运行则列出所有可切换的设置
# dmm-cli get <SETTING>
get--setting =
    .help = 要列出的设置 (省略则列出全部)
# dmm-cli get --format
get--format =
    .help = 输出格式
# dmm-cli set
set =
    .about = 直接切换万用表的某项设置，无需在万用表上操作。不指定 CHOICE 运行可列出该设置当前可切换的值
# dmm-cli set <SETTING>
set--setting =
    .help = 要切换的设置
# dmm-cli set <CHOICE>
set--choice =
    .help = 列表中的值标签，或能唯一匹配的部分文字 (省略此参数运行可查看列表)
# dmm-cli debug
debug =
    .about = 用于协议调试的原始十六进制转储模式
# dmm-cli debug --count
debug--count =
    .help = 要发送的请求个数 (0 = 不限)
# dmm-cli debug --interval-ms
debug--interval-ms =
    .help = 每隔指定的毫秒数最多保留一个读数 (0 = 保留每个读数)
# dmm-cli config
config =
    .about = 查看或更改已保存的设置 (与 dmm-gui 共用)
# dmm-cli config show
config-show =
    .about = 打印已保存的设置和设置文件的位置
# dmm-cli config show --all
config-show--all =
    .help = 同时原样打印文件中的 dmm-gui 专用设置
# dmm-cli config get
config-get =
    .about = 只打印一项设置的已保存值，供脚本使用。该设置未保存时不打印任何内容，退出代码为 1；无法读取设置文件时退出代码为 2
# dmm-cli config get <KEY>
config-get--key =
    .help = 要打印的设置
# dmm-cli config set
config-set =
    .about = 保存一项设置。请先关闭 dmm-gui，否则 dmm-gui 会用内存中的设置覆盖该文件
# dmm-cli config set device_family
config-set-device_family =
    .about = 未指定 --device 时要打开的万用表
# dmm-cli config set device_family <DEVICE>
config-set-device_family--device =
    .help = --device 所接受的设备 id，或用 `auto` 检测已连接的万用表
# dmm-cli config set bluetooth
config-set-bluetooth =
    .about = 是否查找蓝牙适配器和万用表
# dmm-cli config set bluetooth <SEARCH>
config-set-bluetooth--search =
    .help = `on` 表示查找，`off` 表示只使用连接线
# dmm-cli config set mock_mode
config-set-mock_mode =
    .about = 仿真设备固定使用的测量模式
# dmm-cli config set mock_mode <MOCK_MODE>
config-set-mock_mode--mock-mode =
    .help = --mock-mode 所接受的仿真模式
# dmm-cli config set language
config-set-language =
    .about = 消息和帮助的语言
# dmm-cli config set language <LANG>
config-set-language--language =
    .help = --lang 所接受的语言，或用 `system` 采用系统语言
# dmm-cli config set bluetooth_device
config-set-bluetooth_device =
    .about = 要打开的蓝牙设备 (代替按名称找到的第一个设备)
# dmm-cli config set bluetooth_device <ADDRESS>
config-set-bluetooth_device--address =
    .help = 设备地址，写法同 `dmm-cli list` 的输出
# dmm-cli config unset
config-unset =
    .about = 删除一项已保存的设置，恢复为默认值
# dmm-cli config unset <KEY>
config-unset--key =
    .help = 要删除的设置
# dmm-cli completions
completions =
    .about = 生成 shell 补全脚本
# dmm-cli completions <SHELL>
completions--shell =
    .help = 要生成补全的 shell
# dmm-cli capture
capture =
    .about = 用于错误报告和验证的引导式协议捕获
# dmm-cli capture --output
capture--output =
    .help = 输出文件 (默认值: capture-<device>.yaml)
# dmm-cli capture --steps
capture--steps =
    .help = 只运行指定的步骤 (以逗号分隔的 ID，例如 "dcmv,temp,duty")
# dmm-cli capture --unverified
capture--unverified =
    .help = 只运行尚未在真实硬件上确认的步骤，外加自由测试环节
# dmm-cli capture --plan
capture--plan =
    .help = 运行万用表议题中提供的计划文件所列的步骤，代替设备自身的步骤列表
# dmm-cli capture --sniff
capture--sniff =
    .help = 不信任解析器的任何结论: 根据原始字节的变化检测步骤，并逐一确认
# dmm-cli capture --no-drive
capture--no-drive =
    .help = 每个模式步骤之后，不让工具自行设置量程和标志
# dmm-cli capture --settle
capture--settle =
    .help = 每个步骤采样前等待 MS，适用于读数稳定较慢的情况
# dmm-cli capture --list-steps
capture--list-steps =
    .help = 列出所有可用的步骤 ID 并退出
# dmm-cli capture --format
capture--format =
    .help = --list-steps 打印列表的格式 (md 为议题检查清单)
# dmm-cli capture --export-instructions
capture--export-instructions =
    .help = 将步骤说明写入 FILE 后退出，翻译后的文件供 --instructions 使用
# dmm-cli capture --instructions
capture--instructions =
    .help = 显示 FILE 中的步骤说明，即 --export-instructions 所写内容的译文
