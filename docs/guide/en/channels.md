# RTT logs and FDX communication

[中文](../cn/channels.md)

RTT and FDX exchange data through target RAM while firmware runs. TRACE32 uses runtime access, usually requiring `dual_port = "ON"`; StellarLINK uses the configured MEM-AP. Firmware must implement and initialize its buffers; host commands do not create a firmware protocol.

| Need | Use |
| --- | --- |
| Continuous character logs or terminal input | RTT channel 0 |
| Send a packet and wait for an agreed reply | FDX |
| Inspect ordinary RAM directly | [mem / ram](inspection.md) |

## RTT: locate the control block

```sh
rvdbg rtt
rvdbg rtt --output-only
rvdbg rtt --replay
```

The default symbol is `_SEGGER_RTT`. `--output-only` disables keyboard forwarding. `--replay` resets the up-channel read offset to zero to display buffered contents; it is not a full historical log replay. Ctrl-C exits and restores terminal settings.

Configuration and temporary overrides:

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

Replace the example address with the actual control-block address. `--cb` bypasses symbol lookup, not missing firmware initialization, unreadable memory or cache coherency issues. TRACE32 also needs the correct `project.program`. See [troubleshooting](troubleshooting.md) if it keeps waiting.

## FDX: each link belongs to an image

rustvisor uses FDX BufferE links, normally named `RUSTVISOR_FDX`. Two adjacent channels in a static region carry traffic to the target and to the host. Both backends can access them through RAM.

```sh
rvdbg fdx
rvdbg fdx --guest 0
rvdbg fdx --all
```

The primary image is `el2`. Extra images are numbered consecutively from zero in `deployment.guests` order for a deployment, in `extra_elf` or `--extra` order for explicit lists, or by ascending file slot for a scanned build directory.

For example, consider a directory containing only `hypervisor`, `guest0.elf` and `guest2.elf`. Check names and paths with `rvdbg --images tour images` before using the selectors below. The numbers are independent of VMIDs and physical cores.

| File | FDX selection | TUI command mode |
| --- | --- | --- |
| `hypervisor` | `fdx` | `@el2` |
| `guest0.elf` | `fdx --guest 0` | `@0` |
| `guest2.elf` | `fdx --guest 1` | `@1` |

`--all` watches every image's link at once. In interactive mode each input line is one packet, and received packets print one per line. On a terminal the input line has history and Tab completion (the words of the target's reply to `help`), received packets start with `< ` and are printed above the line being typed; through a pipe the lines are the bare packets. The terminal follows a link reopened after target reset.

In the interactive `rvdbg` TUI, you can send FDX packets directly from command mode via `@el2 …`, `@0 …`, `@0..2 …`, or `@3,4 …` (auto-opening the FDX pane without stealing command focus), or open/focus it via `fdx` / `fdx --all` / `Shift+Tab` (`F6`). The monitor (right-hand split pane on wide fullscreen terminals, or collapsible `Ctrl+O` drawer; both transcript and FDX logs stay visible on short terminals) polls `RUSTVISOR_STOP_RECORDS` every 250 ms for live `[stop]` alerts, highlights errors, crashes and `[stop]` alerts in red and warnings, wait notices and unsent/guard hints in yellow (`NO_COLOR` keeps plain text), supports independent drag-to-copy in fullscreen, guards against mis-typed `rvdbg` commands (`!cmd` runs a debugger command; `:send <text>` sends literally), pauses during `run-until`, discards queued packets and closes open links on `reset`/`restart`, and resumes when firmware reopens them.

With `--all` (or `@` in a multi-image session), each packet carries its link's name (`[guest0] < ready`) and the prompt names the link input goes to (`el2 ›`). `@guest1 run timer`, `@0..2 …`, or `@3,4 …` send to one or more links; `:to guest1` switches.

Lines that are not packets:

| Input | Effect |
| --- | --- |
| `:q`, `exit`, `quit`, Ctrl-C | Back to rvdbg |
| `:last` | What this session received on the link |
| `:help` | These commands |
| `:send text`, `::text`, `@@text` | Sends `text`, `:text`, `@text` literally |
| `--…`, `!…`, known `rvdbg` commands | Not sent: guarded to avoid stuffing target buffers |

The terminal also says what it sees: a packet the target has not read after 1 s (it may no longer serve that link), a packet read but not answered after 2 s, and, when a link is entered again in the same session, the packets received on it before, e.g. `< ready (35 s ago); the target may be waiting for a command`. A link that stays closed for 3 s gets a diagnosis read without halting: the other links' state and the hypervisor's stop records (see [`rvdbg cores`](inspection.md)).

`--symbol` selects another symbol; `--address` bypasses symbol lookup. See [configuration](configuration.md) for image selection. A supplied address must identify a valid FDX link.

## Scripted packets and timeouts

These messages are examples for firmware implementing that protocol:

```sh
rvdbg fdx --send "boot single" --expect "ok boot" --timeout 10 --json
```

All `--send` packets are sent in order, followed by all `--expect` waits in order. Repeat either option for multiple packets. A packet sent before the link opens waits in the ring, so `rvdbg fdx --guest 0 --send "run timer" --expect ready --expect "ok timer"` also works while the Guest is still starting. `--timeout` applies separately to link opening, send space and each expected packet; it is not a total command deadline. Missing an expected packet returns 3. A link that does not open within the timeout fails with the same diagnosis as above in the error.

FDX transports messages; firmware defines their effects, which may include booting, measurement or state changes. `--json` only changes output formatting. See [automation](automation.md) for result handling.

## Buffer ownership

Only one host program may drive an FDX link at a time. Do not share it concurrently among a board runner, `rvdbg fdx` and PowerView `FDX.*` windows. Avoid competing RTT readers updating the same channel read offset too.

`rvdbg reset` marks every image's link closed after the reset, while the chip is held, so that `fdx` waits for this run's links instead of reading the last run's (`reset --keep-links` leaves them). `rvdbg fdx --close` (one link) and `rvdbg fdx --close --all` do the same without a reset: they modify RAM, for a board held in reset whose RAM retains an old open link, not as a general host-disconnect button. Do not use them while firmware or a runner owns the link.
