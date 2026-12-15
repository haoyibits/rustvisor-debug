# 调试与交互会话

[English](../en/debugging.md)

本页从已经部署的程序进入调试。先确认[本地镜像与目标内容一致](flashing.md)，并确保 ELF 含调试信息；单纯拥有 `.elf` 后缀不代表其中有源码行号。

## 先选择是否改变目标状态

| 命令 | 行为 |
| --- | --- |
| `rvdbg status` | 查看状态，不自动停核 |
| `rvdbg attach` | 不复位地连接目标，保留原有运行/停止状态 |
| `rvdbg halt` | 停下所选核 |
| `rvdbg go` | 继续所选核；已经在运行的核不动（`already running`） |
| `rvdbg reset` | 复位芯片并停在复位向量，然后把所有镜像的 FDX 链接标成关闭（`--keep-links` 保留；`--go` 复位后直接继续运行） |
| `rvdbg restart` | 快捷连招：`reset --go`（复位、关 FDX 链接并继续运行） |
| `rvdbg run-until <符号或地址>` | 从停核状态运行到临时硬件断点 |
| `rvdbg down` | TRACE32：执行 `SYStem.Down` |

使用 TRACE32 查看或控制目标前，PowerView 必须已经运行。`rvdbg open` 启动或复用 PowerView；需要加载符号时使用 `rvdbg load`，注意它会在目标停着时继续运行。

运行到检查点的示例：

```sh
rvdbg halt
rvdbg run-until rustvisor_boot_main --timeout 30
rvdbg status
```

符号需要在实际镜像中存在，且控制流之后确实能到达。目标原本已经运行时，`run-until` 不会先替你停核。停在其他位置时返回 3；超时不等于目标已经停止。StellarLINK 超时时目标继续运行，工具尽可能移除临时断点；下一步先检查状态。OpenOCD 路径按所在 ELF 函数符号的 Thumb 位（无符号覆盖时按 `CPSR.T`）自动设置 2 字节 Thumb 硬件断点或 4 字节 A32 硬件断点。

## VS Code

```sh
rvdbg vscode
```

命令向项目的 `.vscode/launch.json`、`tasks.json` 合并配置，保留已有条目，修改前备份为 `*.bak.<时间戳>`。在 Run and Debug 中选择相应后端：

| 配置 | 连接方式 | 启动前准备与行为 |
| --- | --- | --- |
| `TRACE32: Attach` | 隐藏任务启动 rvdbg DAP 代理 | PowerView 已运行，符号已加载 |
| `StellarLINK: Attach` | Cortex-Debug 接入 `rvdbg debug` 的 GDB server | 先烧录；SR6P6 板级脚本在 GDB 连接时会复位核 |

因此不能仅凭配置名中的 “Attach” 推断它保留现场。需要保存故障现场时，先用[查看目标](inspection.md)记录状态，再决定是否开启 IDE 会话。

TRACE32 的 Restart 由代理通过 Remote API 复位并继续运行。代理对 Locals 请求返回空列表，以避开部分 `t32debugadapter` 在 FreeRTOS 中断帧上的崩溃；寄存器、调用栈、监视表达式、断点和单步使用对应调试功能。

生成文件包含 rvdbg 和配置文件的绝对路径。项目搬家或工具安装位置改变后，重新执行 `rvdbg vscode`。在零配置模式下（例如 `rvdbg --images tour vscode`），生成的配置指向 `.rvdbg/active.toml`；需要为 IDE 切换另一套镜像包时，带上新的 `--images` 重新执行 `vscode` / `rustrover`（或在会话中切换 `images` 后再运行）。

## RustRover / JetBrains（TRACE32）

安装 LSP4IJ 插件后执行：

```sh
rvdbg rustrover
```

命令生成 `.run/TRACE32 Attach.run.xml`。选择 `TRACE32: Attach` 并启动 Debug，LSP4IJ 启动 DAP 代理并连接。此流程不提供 StellarLINK 配置；StellarLINK 使用 VS Code/Cortex-Debug 或 GDB。

## 直接使用 GDB（StellarLINK）

第一个终端保持服务运行：

```sh
rvdbg --backend openocd debug
```

第二个终端加载实际主镜像并连接，下面的端口采用默认值：

```sh
arm-none-eabi-gdb build/el2.elf -ex 'target extended-remote :3333'
```

默认 GDB 断开后服务结束；`rvdbg debug --keep` 保持运行直到 Ctrl-C。如果复用已有交互会话的 OpenOCD，服务生命周期归原会话管理。额外镜像符号在手工 GDB 会话中需要自行加载；生成的 VS Code 配置会为 `extra_elf` 添加符号加载命令。

`gdb_target` 决定 GDB 调试哪个核；查看命令的 `core` 可以另设，见[配置](configuration.md)。外部命令停核、继续运行会影响同一个核上的 GDB 调试，不要把它们当作彼此隔离的会话。

## 终端界面（TUI）与交互会话

在交互终端里直接运行裸 `rvdbg`，默认进入全屏无闪烁 TUI；需要保留终端原生滚动回溯时用 `rvdbg --inline`（或 `--tui=inline`），会话中按 `Alt+F` 或输入 `/inline`、`/fullscreen` 可在保留完整输出历史的情况下随时切换。在零配置工作区存在多个就绪镜像包时，启动会自动弹出可输入过滤的镜像包选择器（默认选中 `.rvdbg/last-images`）。通过管道、`rvdbg --json` 或 `TERM=dumb` 启动时，自动退回纯文本逐行流模式。

直接输入命令即可弹出实时模糊命令面板、行内暗色提示和空格后的参数/选项联想（子命令 `--flag`、`mem`/`ram`/`run-until` 的 `[镜像:]符号` 含 `SHN_ABS` 符号、`reg` 常用系统寄存器、`@目标` FDX 选择器，以及 `images` 自动发现的镜像包）。无必填参数的命令按一次 `Enter` 直接执行；输入参数时用 `Tab` 或 `↑`/`↓` 选择补全项，`Esc` 关闭建议或清空草稿。斜杠动作 `/images`、`/backend`、`/fdx` 打开交互选择器，`/clear` 清屏，`/copy` 复制最近输出，`/mouse` 切换鼠标捕获。

常用快捷键与交互操作：

- 按 `F1` 查看快捷键浮层。
- 全屏下按住鼠标左键拖选命令区或 FDX 分栏中的可见文字，松开即自动复制（本机 macOS 用 `pbcopy`，SSH 与其他平台用 OSC 52）；需要终端原生选择时输入 `/mouse` 关闭鼠标捕获，再次输入恢复。滚轮可滚动所在分栏或浏览已打开的菜单；单击补全项可填入文字，单击选择器条目后按 `Enter` 确认。
- `Ctrl+R` 检索 `.rvdbg/history`：按 `Tab` 回填到输入框继续编辑，按 `Enter` 直接运行。
- `Ctrl+J` / `Shift+Enter` 或多行粘贴会自动增高输入框。长命令运行期间按 `Enter` 可排队一条后续命令，按 `Ctrl+G` 撤回；`Ctrl+C` 中断运行中的命令（`rtt`、`fdx`、`run-until`）或清空草稿。空行连按两次 `Ctrl+D`（或输入 `quit`/`exit`）退出会话。

会话同时提供 `help [命令]`、`backend trace32|openocd`、`reconnect`（插拔探针后重新检测）和 `quit`/`exit`；命令失败不会结束会话。状态栏/提示符显示后端和核状态（`trace32 running` / `halted` 等；TRACE32 在建立连接后显示）。

一次粘贴多行时，按行依次执行，每行先显示对应命令；某一行失败就停下（`error: line 3 failed; 2 line(s) not run`）。以 `\` 结尾的行和下一行合成一条命令。`;` 不分隔命令：它在 `cmd`/`eval` 的 PRACTICE 文本里是注释。`source <文件>` 按同样的规则执行文件里的行，`#` 开头的是注释，失败时报 `文件:行号`：

```text
# lab-timer.rvdbg：示例；这些包是 SDK lab 固件的命令
reset
go
fdx --send "lab five inject trace" --expect ready --expect "ok lab"
fdx --guest 0 --send "run timer" --expect ready --expect "ok timer"
```

`images <名称|目录|latest>` 把会话换到另一套镜像包（见[项目配置](configuration.md)）；在命令模式下也可以直接输入 `@el2 …`、`@0..2 …` 发送 FDX 包（见[RTT 与 FDX](channels.md)）。以选项开头的行（例如 `--close`）会被拒绝，并提示正确写法（`fdx --close`）。

StellarLINK 会话保持一个 OpenOCD 供命令与 GDB 共用。TRACE32 的查看命令、`ram` 和 `fdx` 共用首次使用时建立的连接；失败后丢弃，下一条命令重新连接，失败命令不会自动重试。`flash`、`load`、`open` 等另行管理连接。

## TRACE32 自定义操作

```sh
rvdbg eval 'Register(PC)'
rvdbg cmd 'Break.Set my_function /Program /Onchip'
rvdbg do scripts/trace_setup.cmm
```

`eval` 求值，`cmd` 执行 PRACTICE 命令，`do` 运行脚本并等待结束（`cmd 'DO …'` 在脚本一开始运行就返回）。`do` 把脚本参数照写的样子交给 `DO`；用 `PARAMETERS` 读字符串的脚本要求参数带双引号：会话里写 `do setup.cmm "/path/a.elf"`，在 shell 里写 `rvdbg do setup.cmm '"/path/a.elf"'`。脚本出错停止时工具会收尾并报告；脚本停在对话框或 `STOP` 时留给操作者处理。命令或脚本能做什么取决于内容，包括改变寄存器、复位和烧录。

Trace 的配置和导出见[查看目标](inspection.md)；IDE 无源码、端口或脚本繁忙问题见[排障](troubleshooting.md)。
