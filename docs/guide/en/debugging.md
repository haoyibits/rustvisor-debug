# Debugging and interactive sessions

[中文](../cn/debugging.md)

Start with a deployed program. Confirm [local and target contents match](flashing.md) and the ELF contains debug information; an ELF suffix alone does not imply source line tables.

## Choose the target state change

| Command | Behavior |
| --- | --- |
| `rvdbg status` | Inspect state without automatically halting |
| `rvdbg attach` | Connect without reset, preserving running/halted state |
| `rvdbg halt` | Halt the selected core |
| `rvdbg go` | Resume the selected core; a running core is left alone (`already running`) |
| `rvdbg reset` | Reset the chip and halt at the reset vector, then mark every image's FDX link closed (`--keep-links` leaves them; `--go` resumes immediately) |
| `rvdbg restart` | Shortcut for `reset --go` (reset, close FDX links, and start running) |
| `rvdbg run-until <symbol-or-address>` | Run a halted core to a temporary hardware breakpoint |
| `rvdbg down` | TRACE32 `SYStem.Down` |

TRACE32 inspection/control needs PowerView already running. `rvdbg open` starts or reuses it. `rvdbg load` loads symbols but also resumes a halted target.

For example:

```sh
rvdbg halt
rvdbg run-until rustvisor_boot_main --timeout 30
rvdbg status
```

The symbol must exist and remain reachable. `run-until` does not first halt a running core. Stopping elsewhere returns 3. Timeout does not mean the target is halted: on StellarLINK it keeps running while the tool attempts to remove the breakpoint. Check status next. OpenOCD selects a 2-byte hardware breakpoint for Thumb code and a 4-byte hardware breakpoint for A32 code (using bit 0 of the containing ELF function symbol, or `CPSR.T` when no function symbol covers the address).

## VS Code

```sh
rvdbg vscode
```

Configurations are merged into `.vscode/launch.json` and `tasks.json`, preserving existing entries and backing up modified files as `*.bak.<timestamp>`. Select the matching configuration in Run and Debug:

| Configuration | Connection | Preparation and effects |
| --- | --- | --- |
| `TRACE32: Attach` | Hidden task starts rvdbg's DAP proxy | PowerView running, symbols loaded |
| `StellarLINK: Attach` | Cortex-Debug connects to `rvdbg debug` | Flash first; SR6P6's board script resets the core when GDB connects |

The name “Attach” does not guarantee preservation of the current fault scene. Record [inspection results](inspection.md) before opening an IDE if necessary.

The TRACE32 proxy handles Restart by resetting through Remote API and resuming. It returns empty Locals lists to avoid crashes in some `t32debugadapter` versions on FreeRTOS interrupt frames; registers, stack, watch expressions, breakpoints and stepping remain available.

Generated files contain absolute rvdbg/config paths. Regenerate after moving the project or executable. In zero-config mode (for example `rvdbg --images tour vscode`), generated IDE files reference `.rvdbg/active.toml`; rerun `vscode` / `rustrover` with the new `--images` (or run `vscode` inside the session after switching `images`) whenever you change the bundle used for IDE debugging.

## RustRover / JetBrains (TRACE32)

Install LSP4IJ, then run:

```sh
rvdbg rustrover
```

This creates `.run/TRACE32 Attach.run.xml`. Select `TRACE32: Attach` and Debug; LSP4IJ starts and connects to the DAP proxy. For StellarLINK use VS Code/Cortex-Debug or GDB.

## Direct GDB (StellarLINK)

Keep the service running in one terminal:

```sh
rvdbg --backend openocd debug
```

In another, load the actual primary image and connect on the default port:

```sh
arm-none-eabi-gdb build/el2.elf -ex 'target extended-remote :3333'
```

The service normally stops when GDB detaches; `rvdbg debug --keep` runs until Ctrl-C. Reusing a session's OpenOCD leaves its lifetime under that session's control. Load extra image symbols yourself in a manual GDB session; generated VS Code configuration does this for `extra_elf`.

`gdb_target` selects the debug core; inspection `core` can differ, as explained in [configuration](configuration.md). External halt/resume commands affect the same core GDB is debugging; these are not isolated sessions.

## Terminal interface (TUI) and interactive sessions

Running bare `rvdbg` on an interactive terminal starts the flicker-free fullscreen TUI by default. Use `rvdbg --inline` (or `--tui=inline`) for inline scrollback mode, or press `Alt+F` / run `/inline` and `/fullscreen` to switch at any time without losing session output. In a zero-config workspace with multiple ready bundles and no unique subdirectory match, startup opens the filterable bundle picker automatically (preferring the previous choice if still ready). In pipes, `rvdbg --json` or `TERM=dumb`, `rvdbg` falls back to the plain line-by-line stream session.

Typing directly opens a live fuzzy command palette, inline ghost hints and post-space argument/flag suggestions (subcommand `--flags`, `[image:]symbol` including linker `SHN_ABS` symbols for `mem`/`ram`/`run-until`, common R52/EL2 registers for `reg`, `@target` FDX selectors and discovered bundles for `images`). Zero-argument commands execute on a single `Enter`; while typing arguments, use `Tab` or `↑`/`↓` to choose suggestions and `Esc` to dismiss them or clear the draft. Slash actions `/images`, `/backend` and `/fdx` open pickers; `/clear`, `/copy` and `/mouse` control the UI.

Shortcuts and interaction:

- Press `F1` to toggle the keyboard shortcut overlay.
- In fullscreen, left-drag selects and copies visible text independently from the command transcript or the FDX split pane (`pbcopy` on local macOS, OSC 52 over SSH and other platforms); run `/mouse` to toggle mouse capture off for native terminal selection and back on. Scroll the wheel to scroll the pane under the cursor or navigate open menus; click a suggestion to fill it, or click a picker row and press `Enter` to confirm.
- Press `Ctrl+R` to search `.rvdbg/history`: `Tab` puts the match into the composer to edit, while `Enter` runs it directly.
- Multiline drafts grow with `Ctrl+J` / `Shift+Enter` or multiline paste. While a long command runs, `Enter` queues one follow-up command and `Ctrl+G` withdraws it; `Ctrl+C` interrupts a waiting command (`rtt`, `fdx`, `run-until`) or clears the draft. Press `Ctrl+D` twice on an empty line (or run `quit`/`exit`) to leave.

The session also provides `help [command]`, `backend trace32|openocd`, `reconnect` (re-detect probes after plugging/unplugging) and `quit`/`exit`; command failures leave the session open. The status bar/prompt shows the backend and core state (for TRACE32 once the session has its connection).

Several lines pasted at once run one after the other and stop at the first that fails (`error: line 3 failed; 2 line(s) not run`). A line ending in `\` continues on the next. `;` does not separate commands: it is a comment in `cmd`/`eval` PRACTICE text. `source <file>` runs a file's lines the same way, with `#` comments, and names the failing line as `file:line`:

```text
# lab-timer.rvdbg: illustrative; the packets are the SDK lab firmware's
reset
go
fdx --send "lab five inject trace" --expect ready --expect "ok lab"
fdx --guest 0 --send "run timer" --expect ready --expect "ok timer"
```

`images <name|dir|latest>` switches the session to another image bundle (see [configuration](configuration.md)), and `@el2 …` / `@0..2 …` send FDX packets directly from command mode (see [RTT and FDX](channels.md)). A line that starts with an option, such as `--close`, is refused with a hint (`fdx --close`).

A StellarLINK session keeps one OpenOCD shared by commands and GDB. TRACE32 inspection, `ram` and `fdx` share a lazily established connection. Failure drops it; the next command reconnects, without replaying the failed command. `flash`, `load` and `open` manage connections separately.

## Custom TRACE32 operations

```sh
rvdbg eval 'Register(PC)'
rvdbg cmd 'Break.Set my_function /Program /Onchip'
rvdbg do scripts/trace_setup.cmm
```

`eval` evaluates expressions, `cmd` executes PRACTICE commands and `do` runs a script and waits (`cmd 'DO …'` returns as soon as the script starts). `do` passes the script's arguments to `DO` as they are written; a script that reads strings with `PARAMETERS` needs them in double quotes: `do setup.cmm "/path/a.elf"` in the session, `rvdbg do setup.cmm '"/path/a.elf"'` from a shell. Scripts stopped by errors are cleaned up and reported; dialogs and `STOP` remain for the operator. Effects depend on content and may include register writes, reset and flashing.

See [inspection](inspection.md) for trace setup/export and [troubleshooting](troubleshooting.md) for missing sources, ports and busy scripts.
