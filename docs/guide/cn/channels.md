# RTT 日志与 FDX 通信

[English](../en/channels.md)

RTT 和 FDX 都通过目标 RAM 与运行中的固件交换数据，不要求先停核。TRACE32 使用运行中内存访问，通常需要 `dual_port = "ON"`；StellarLINK 使用配置中的 MEM-AP。二者都要求固件实现并初始化相应缓冲区，主机命令不会替固件创建协议。

| 需求 | 使用什么 |
| --- | --- |
| 连续查看字符日志，或终端输入 | RTT 通道 0 |
| 向镜像发送一个包并等待约定回答 | FDX |
| 直接检查普通 RAM | [mem / ram](inspection.md) |

## RTT：先找到控制块

```sh
rvdbg rtt
rvdbg rtt --output-only
rvdbg rtt --replay
```

默认按 `_SEGGER_RTT` 符号找到控制块。`--output-only` 不转发键盘输入；`--replay` 先将上行通道读偏移设为零，以便显示缓冲区中已有内容，不能理解为回放全部历史日志。退出用 Ctrl-C，终端设置会恢复。

配置与临时覆盖示例：

```toml
[rtt]
symbol = "_SEGGER_RTT"
control_block_address = ""
poll_interval = 0.02
```

```sh
rvdbg rtt --symbol _SEGGER_RTT --poll 0.02
rvdbg rtt --cb 0x60000000 --output-only
```

最后一条的地址只是语法示例，必须替换成项目真实控制块地址。`--cb` 绕过符号查找，不能绕过固件尚未初始化、地址不可读或缓存一致性问题。TRACE32 还需正确的符号程序名 `project.program`。持续等待时按[排障](troubleshooting.md)逐项确认。

## FDX：链接属于一个镜像

rustvisor 使用 FDX BufferE 链接，默认符号是 `RUSTVISOR_FDX`。同一静态区域内相邻存放发往目标和发往主机的两个通道。主机通过 RAM 读写它们，因此两种后端都能使用。

```sh
rvdbg fdx
rvdbg fdx --guest 0
rvdbg fdx --all
```

主镜像名为 `el2`。额外镜像按选定列表从 0 连续编号。部署清单按 `deployment.guests` 顺序，手工指定时按 `extra_elf` 或 `--extra` 顺序，扫描构建目录时按文件槽号升序。

例如，目录中只有 `hypervisor`、`guest0.elf` 和 `guest2.elf`。先用 `rvdbg --images tour images` 核对名称和文件路径，再按下表选择。编号与 VMID、物理核号无关。

| 文件 | FDX 选择 | TUI 命令模式 |
| --- | --- | --- |
| `hypervisor` | `fdx` | `@el2` |
| `guest0.elf` | `fdx --guest 0` | `@0` |
| `guest2.elf` | `fdx --guest 1` | `@1` |

`--all` 同时看所有镜像的链接。交互终端把输入的每一行当作一个包，收到的包逐行显示。在终端里输入行有历史记录和 Tab 补全（补全词来自目标对 `help` 的回复），收到的包以 `< ` 开头，打印在正在输入的那一行上方；通过管道时每行就是包本身。目标复位后重新打开链接时终端会重新跟上。

在交互式 `rvdbg` TUI 中，可以在命令模式下直接输入 `@el2 …`、`@0 …`、`@0..2 …` 或 `@3,4 …` 发送 FDX 包（未开面板时自动打开右侧分栏且不抢命令焦点），也可以通过 `fdx` / `fdx --all` / `Shift+Tab`（`F6`）切入 FDX 通道模式。面板（全屏宽屏下显示为右侧分栏，窄屏或内联模式下为上方 `Ctrl+O` 折叠抽屉；矮终端上仍会同时保留命令区和 FDX 日志可见）每 250 ms 顺带检查 `RUSTVISOR_STOP_RECORDS`，出现故障时在面板和状态栏主动提示 `[stop]` 告警；错误、崩溃与 `[stop]` 记录以红色显示，警告、等待和未发送提示以黄色显示（`NO_COLOR` 保持纯文本），全屏下可在 FDX 分栏内直接拖选复制。FDX 模式下还会拦截误敲的 `rvdbg` 命令（可用 `!halt` 等 `!` 前缀直接执行，或 `:send <文本>` 强制原样发送）。轮询和调试命令共用同一个探头会话。`run-until` 等长命令期间面板显示暂停，命令结束后恢复。`reset` / `restart`、`flash` 等操作会清掉尚未写入目标的包并标记记录分界。常规 `reset` / `restart` 也会将已确认打开的链接标记为关闭，固件重新打开后即可收发。

用 `--all`（或从多镜像会话的命令模式用 `@`）时，每个包前面带链接名（`[guest0] < ready`），提示符写着输入发往哪条链接（`el2 ›`）。`@guest1 run timer`、`@0..2 …`、`@3,4 …` 可发往指定或一组链接，`:to guest1` 切换。

不当作包发送的输入：

| 输入 | 作用 |
| --- | --- |
| `:q`、`exit`、`quit`、Ctrl-C | 回到 rvdbg |
| `:last` | 本次会话在这条链接上收到过的包 |
| `:help` | 列出这些命令 |
| `:send text`、`::text`、`@@text` | 原样发送 `text`、`:text`、`@text` |
| `--…`、`!…`、已知 `rvdbg` 命令 | 不发送：拦截提示，避免误塞进目标缓冲区 |

终端还会说明它看到的情况：发出的包 1 秒还没被目标读走（目标可能已经不服务这条链接），被读走后 2 秒没有回复；同一会话里再次进入一条链接时，先列出之前收到的包，例如 `< ready (35 s ago); the target may be waiting for a command`。链接 3 秒还没打开时，不停核地读出诊断：其他链接的状态，以及 hypervisor 的停止记录（见 [`rvdbg cores`](inspection.md)）。

`--symbol` 可选择其他符号；`--address` 直接给地址，跳过 ELF 符号查找。符号和镜像选择规则与[项目配置](configuration.md)一致，地址必须指向实际有效的 FDX 链接。

## 脚本收发与超时

下面的消息是协议示例，仅适用于实现了这些消息的镜像：

```sh
rvdbg fdx --send "boot single" --expect "ok boot" --timeout 10 --json
```

工具先按顺序发送全部 `--send` 包，再按顺序等待 `--expect` 包。重复选项可以发送或等待多个包。链接打开前发出的包会留在 ring 里，所以 Guest 还在启动时，`rvdbg fdx --guest 0 --send "run timer" --expect ready --expect "ok timer"` 也能用。`--timeout` 分别约束等待链接打开、发送空间及每个期望包的等待，不能理解为整条命令的总时间上限。期望包没有按时到达时返回 3。链接在超时内没有打开时，错误信息里带上面那样的诊断。

FDX 只提供传输，消息的含义由固件定义；一个字符串可能触发启动、测量或状态修改。`--json` 只改变输出形式，不改变这些作用。脚本怎样判断结果见[自动化](automation.md)。

## 谁拥有缓冲区？

同一 FDX 链接同一时刻只能由一个主机程序驱动。不要同时让板级 runner、`rvdbg fdx` 和 PowerView `FDX.*` 窗口使用它。RTT 也应避免多个读者竞争同一个通道的读偏移。

`rvdbg reset` 复位后、芯片还停着时，把所有镜像的链接标成关闭，这样 `fdx` 等的是这次运行的链接，而不是读到上次运行留下的（`reset --keep-links` 保留它们）。`rvdbg fdx --close`（一条链接）和 `rvdbg fdx --close --all` 不复位、只做这件事：它们会修改 RAM，用于板子保持复位、RAM 还残留上次打开状态的场景，不是通用的“断开主机连接”按钮。不要在固件或 runner 正在使用链接时执行。
