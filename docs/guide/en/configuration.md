# Configure a project and select a backend

[中文](../cn/configuration.md)

Configuration determines the images, backend and core an operation uses. After changes, run `rvdbg config` before commands that change target state.

## Configuration discovery and paths

rvdbg resolves configuration and the project root in this order:

1. Explicit `--config <path>` on the command line.
2. The nearest `rvdbg.toml` upward from the current directory (its directory is the project root).
3. When no `rvdbg.toml` exists, built-in zero-config SR6P6 defaults (including installed `~/.config/rvdbg/awareness/` defaults and environment overrides), rooted at the workspace root found upward by `.git`, outermost `Cargo.toml` or `deployment.toml`, falling back to the current directory.

```sh
rvdbg --config /work/firmware/rvdbg.toml config
```

In zero-config mode, commands that pass a configuration file path to the PowerView toolbar or an IDE (`open`, `flash`, `load`, `debug`, `vscode`, `rustrover`) automatically write the active images and defaults to `<project>/.rvdbg/active.toml`. Run `rvdbg init` only when you need a persistent `rvdbg.toml` for custom overrides or another board.

Project-relative paths, including image paths, are based on the configuration directory. OpenOCD `config` entries are script names resolved by OpenOCD, such as `board/sr6p6_evb.cfg`; add script directories through `search`. Bare executable names in `executable`/`gdb` are searched on `PATH`.

Use `rvdbg init` for the full commented template. Unknown sections and keys are rejected; remove obsolete fields.

## Backend selection

The first explicit choice wins:

1. `--backend trace32` or `--backend openocd` on the command line.
2. `[project] backend = "trace32"` or `"openocd"`.
3. Probe discovery: Lauterbach or a running PowerView selects TRACE32; StellarLINK selects OpenOCD; both selects TRACE32.

```sh
rvdbg --backend openocd status
rvdbg --backend trace32 status
```

An explicit backend does not make a disconnected probe or unavailable server usable. TRACE32 inspection needs PowerView already running. OpenOCD inspection reuses an existing Tcl service or starts an instance without resetting the target. See [debugging](debugging.md) for session lifetimes.

## Fields to check first

| Section | Fields | Purpose |
| --- | --- | --- |
| `[project]` | `elf`, `extra_elf`, `program`, `backend` | Images, TRACE32 symbol program and backend |
| `[trace32]` | `sys`, `config`, `host`, `rcl_port` | Installation, startup configuration and Remote API |
| `[trace32.target]` | `cpu`, `cores`, `mem_access`, `jtag_clock`, `dual_port` | Target and runtime access |
| `[trace32.flash]` | `chip`, `script`, `args` | Flash script selection and arguments |
| `[trace32.rtos]` | `config`, `menu`, `show_tasks` | Optional RTOS awareness |
| `[trace32.awareness]` | `script`, `args`, `menu`, `after_go` | Script run after flash, load and reset; menu file installed with rvdbg's toolbar (e.g. hypervisor awareness); script run after Go in flash and load |
| `[openocd]` | `executable`, `config`, `search`, `commands` | OpenOCD and board initialization |
| `[openocd]` | `tcl_port`, `gdb_port`, `gdb_target`, `core` | Control connection, GDB core and inspection core |
| `[openocd]` | `memory_ap`, `timeout`, `otp` | Physical memory access, operation timeout, OTP ranges |
| `[rtt]` | `symbol`, `control_block_address`, `poll_interval` | Control block and polling |
| `[fdx]` | `symbol` | Link symbol, default `RUSTVISOR_FDX` |
| `[clock]` | e.g. `XOSC = "40MHz"` | Board frequencies not encoded in registers |

An absent/empty `program` is derived from the primary ELF filename. It identifies a TRACE32 symbol program, not an image path. `trace32.host` is a host platform directory within the TRACE32 installation, not a Remote API network address; normally leave it empty for platform detection.

## StellarLINK cores and memory ports

The generated SR6P6 defaults include:

```toml
[openocd]
executable = "openocd-stellar"
config = ["board/sr6p6_evb.cfg"]
search = []
commands = []
tcl_port = 6666
gdb_port = 3333
gdb_target = "sr6p6.k0c0.core"
gdb = "arm-none-eabi-gdb"
memory_ap = "sr6p6.axi"
timeout = 600
otp = [{ start = 0x29F87000, size = 0x1000 }]
```

`gdb_target` selects the GDB core. When `core` is unset, inspection/control commands such as `halt`, `go`, `fault` and `check` use that core too. A different `core` does not move the IDE's GDB connection. `memory_ap` names the physical-memory MEM-AP and cannot be replaced with a core name. Names come from the board script.

Tcl and GDB ports must differ. Use separate ports for simultaneous projects to avoid reusing another project's service.

## Environment overrides

Image overrides apply to both backends; TRACE32 overrides follow backend configuration rules. Environment values take precedence over TOML and defaults:

```sh
ELF=build/el2.elf EXTRA_ELF="build/guest.elf" rvdbg config
```

Apply the same prefix to the actual operation or export it in the shell. An override on `config` alone does not persist to the next command.

| Variable | Effect and empty values |
| --- | --- |
| `ELF`, `PROJECT_ROOT` | Primary image or image-resolution root; empty ignored; the latter does not select a config file |
| `EXTRA_ELF` | Shell-style image list; empty explicitly clears it |
| `PROGRAM_NAME` | TRACE32 symbol program; empty applies |
| `T32_SYS`, then `T32SYS` | Installation directory; empty ignored |
| `T32_HOST`, `T32_EXE`, `T32_BIN`, `T32_CONFIG`, `T32_DEBUG_ADAPTER` | Host platform directory and executable paths; empty ignored |
| `T32_CPU`, `T32_CORES`, `T32_MEMACCESS`, `T32_JTAG_CLOCK`, `T32_DUALPORT` | Target settings; empty applies |
| `T32_FLASH_CHIP` | Script matching chip; empty ignored |
| `T32_FLASH_SCRIPT`, `T32_FLASH_ARGS` | Explicit script and shell-style arguments; empty clears |
| `T32_RCL_PORT`, `T32_DAP_PORT`, `T32_DAP_BACKEND_PORT` | Remote API and frontend/backend DAP ports |
| `T32_DAP_BACKEND_TIMEOUT`, `T32_TIMEOUT` | Adapter and TRACE32 operation timeouts |
| `RTT_SYMBOL` | RTT symbol; empty ignored |

Clearing `EXTRA_ELF` changes the [flash/verification image set](flashing.md). TRACE32 erase ranges come from the script and do not shrink automatically with that list.

## Image bundle discovery and selection: `images --list`, `--images`, `--pick`, `--elf`

```sh
rvdbg images --list
rvdbg --images tour flash
rvdbg --images inject-five flash
rvdbg -p flash
rvdbg --elf build/el2.elf --extra build/guest0.elf flash
rvdbg images
```

`rvdbg images --list` (add `--runs` to include historical timestamped archives under `target/board-tests/run/`, and `--json` for structured output) discovers flashable bundles across the workspace:

- `deployment*.toml` manifests (such as `tour`, `minimal-c`) and subproject `rvdbg.toml` files;
- build bundles under `target/` and workspace subdirectories: `hypervisor` (or the sole non-guest ELF) as the primary image, plus `guest<n>.elf` in ascending slot order (multi-core VMs may leave slot gaps such as `guest0.elf`, `guest2.elf`), as well as `boot_diagnostic` (alias `diag`) and standalone `hypervisor` in `target/thumbv8r-none-eabihf/release/`.

Ways to choose images on the command line (both backends, taking precedence over `rvdbg.toml` and `ELF`/`EXTRA_ELF`):

- `--images <name|dir|manifest|latest>`: accepts a bundle short ID (`tour`, `minimal-c`, `diag`), a path suffix or unique substring (`inject-five`, `latency/inject-five`, `9-wire`), `latest` (newest ready bundle), or an explicit directory / `deployment*.toml` / `rvdbg.toml` path.
- `-p` / `--pick`: opens a filterable terminal picker (type to filter, `↑`/`↓` to move, `Enter` to confirm) and records the choice in `.rvdbg/last-images`.
- `--elf <primary> [--extra <guest>…]`: specifies arbitrary primary and repeatable Guest ELFs directly without a manifest or bundle directory.

### Which bundle wins?

Check `ELF`, `EXTRA_ELF` and `PROJECT_ROOT` first. The presence of any of these variables, even with an empty value, disables zero-config auto-selection. Run `unset ELF EXTRA_ELF PROJECT_ROOT` in the current shell to clear them. An existing `rvdbg.toml` supplies the default images.

Without those overrides, rvdbg first looks for exactly one ready project matching the **current subdirectory**. This step excludes the workspace root. Otherwise it selects the only ready bundle in the workspace, if there is just one. When several remain, the startup mode matters.

| Invocation | Multiple ready bundles with no selection |
| --- | --- |
| One-shot command | `flash`, `load`, `cores`, `debug`, `vscode`, `rustrover`, `verify` without a file and `fdx` without `--address` require a choice. Use `--images`, `-p` or `--elf`. |
| Interactive terminal running `rvdbg` | The picker opens with the previous choice preferred if still ready. |
| Pipe or plain text session | Uses the previous choice if still ready, otherwise the first ready entry. Pin the images at startup in [automation](automation.md). |

`--images latest` ranks ready bundles by the most recently modified ELF in each. If none are ready, it can return the first entry, so check for missing files. `--elf` replaces the entire set. Omitting `--extra` selects only the primary image. Relative paths for both ELF options start at the current working directory.

### Confirm the active images

`rvdbg images --list` lists local candidates. Run `rvdbg --images tour images` to see the selected source, paths and FDX states. A dash (`-`) means the link state was unavailable. `no RUSTVISOR_FDX` means the default link symbol was absent. In zero-config mode with no selection, one-shot `rvdbg images` falls back to listing candidates.

In a session, switch with `images tour`, then check with `images`. The TUI also offers the `/images` picker and live suggestions after `images `. Switching changes the local files used by subsequent commands. The board keeps its existing program.

## Local files

| Location | Contents |
| --- | --- |
| `<project>/.rvdbg/` | `history`, `fdx-history`, `last-images` (last chosen bundle ID), `active.toml` (generated zero-config file for PowerView toolbar and IDEs), `openocd.log` |
| `<project>/.tracebridge/` | PowerView logs, toolbar scripts, clock HTML and trace exports |
| `~/.config/rvdbg/flash/` | Local flash scripts |
| `~/.config/rvdbg/clock/` | Local clock descriptions |
| `~/.config/rvdbg/awareness/` | Local TRACE32 awareness defaults (`rustvisor-setup.cmm`, `rustvisor.men`, `rustvisor-cores.cmm`) |

With `XDG_CONFIG_HOME`, libraries live under `$XDG_CONFIG_HOME/rvdbg/`. Keep licensed or confidential board material in local libraries. Public examples use fictional registers and are not working board configurations.
