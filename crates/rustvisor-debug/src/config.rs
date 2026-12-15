//! `rvdbg.toml`: the whole project configuration for both backends.
//!
//! ```toml
//! [project]
//! # backend = "openocd"                # fixes the backend; default: the connected probe
//! program = "boot_diagnostic"          # TRACE32 symbol program; default: the ELF's name
//! elf = "target/thumbv8r-none-eabihf/release/boot_diagnostic"
//! extra_elf = ["target/thumbv8r-none-eabihf/release/scenario-guest"]
//!
//! [clock]                              # board frequencies no register holds
//! XOSC = "40MHz"
//!
//! [rtt]                                # symbol, control_block_address, poll_interval
//!
//! [fdx]                                # the images' FDX link (rvdbg fdx)
//! symbol = "RUSTVISOR_FDX"
//!
//! [trace32]                            # PowerView: the keys of trace32.toml's [trace32]
//! rcl_port = 20000
//! [trace32.target]                     # trace32.toml's [target]
//! cpu = "SR6P6"
//! [trace32.flash]                      # trace32.toml's [flash]
//! [trace32.rtos]                       # trace32.toml's [rtos]
//! [trace32.awareness]                  # trace32.toml's [awareness]; a key left out takes
//!                                      # ~/.config/rvdbg/awareness/rustvisor-setup.cmm,
//!                                      # rustvisor.men or rustvisor-cores.cmm when installed;
//!                                      # no section, no awareness
//! script = "debug/rustvisor-setup.cmm" # after flash, load and reset: DO it "<elf>" "<extra_elf>"... "<args>"...
//! args = []
//! menu = "src/rustvisor.men"           # MENU.ReProgram with rvdbg's toolbar when it starts PowerView
//! after_go = "debug/rustvisor-cores.cmm" # after Go in flash and load: DO it (no arguments)
//!
//! [openocd]
//! executable = "openocd-stellar"
//! config = ["board/sr6p6_evb.cfg"]     # -f, in this order
//! search = []                          # -s, extra script directories
//! commands = []                        # -c, after the config files
//! tcl_port = 6666
//! gdb_port = 3333
//! gdb_target = "sr6p6.k0c0.core"       # the target that serves GDB
//! gdb = "arm-none-eabi-gdb"            # the GDB the IDE runs
//! memory_ap = "sr6p6.axi"              # MEM-AP that reads physical memory
//! timeout = 600                        # seconds for one image
//! otp = [{ start = 0x29F87000, size = 0x1000 }]
//! ```
//!
//! Relative paths are relative to the directory of the file. The TRACE32
//! backend is tracebridge: rvdbg hands it the `[project]`, `[clock]`,
//! `[rtt]` and `[trace32...]` tables in trace32.toml's shape, so the keys,
//! defaults and environment overrides are tracebridge's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use toml::{Table, Value};

pub const FILE_NAME: &str = "rvdbg.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Trace32,
    OpenOcd,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Trace32 => "trace32",
            Backend::OpenOcd => "openocd",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenOcd {
    pub executable: PathBuf,
    pub config: Vec<String>,
    pub search: Vec<PathBuf>,
    pub commands: Vec<String>,
    pub tcl_port: u16,
    pub gdb_port: u16,
    /// The OpenOCD target that serves GDB on `gdb_port`; `None`: every
    /// target gets a port, numbered from `gdb_port` in creation order.
    pub gdb_target: Option<String>,
    /// The core that halt, go, fault and check use; default `gdb_target`.
    pub core: Option<String>,
    pub gdb: String,
    pub memory_ap: Option<String>,
    pub timeout: u64,
    /// `(start, size)` of one-time-programmable areas.
    pub otp: Vec<(u64, u64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub file: PathBuf,
    /// `false` when using built-in zero-config defaults without an `rvdbg.toml` on disk.
    pub has_file: bool,
    pub root: PathBuf,
    /// `project.backend`: a fixed choice; `None` means detect the probe.
    pub backend: Option<Backend>,
    pub program: String,
    pub elf: PathBuf,
    pub extra_elf: Vec<PathBuf>,
    pub openocd: Option<OpenOcd>,
    /// `fdx.symbol`: the FDX link's symbol in the images.
    pub fdx_symbol: String,
    /// The tables for tracebridge, in trace32.toml's shape.
    pub trace32: Table,
    /// Where `elf` and `extra_elf` come from.
    pub images_from: ImagesFrom,
}

/// Where a configuration's images come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImagesFrom {
    /// Built-in zero-config fallback before a bundle is selected.
    Default,
    /// `project.elf` and `project.extra_elf`.
    Config,
    /// `ELF`, `EXTRA_ELF` or `PROJECT_ROOT`.
    Environment,
    /// `--elf` / `--extra` on the command line.
    Explicit,
    /// `--images` (or the session's `images`): a directory of images.
    Directory(PathBuf),
    /// A discovered or selected bundle (`deployment*.toml`, subproject, or build directory).
    Bundle { id: String, source: PathBuf },
}

impl std::fmt::Display for ImagesFrom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImagesFrom::Default => f.write_str("default (unselected)"),
            ImagesFrom::Config => f.write_str("rvdbg.toml"),
            ImagesFrom::Environment => f.write_str("ELF/EXTRA_ELF"),
            ImagesFrom::Explicit => f.write_str("--elf/--extra"),
            ImagesFrom::Directory(dir) => write!(f, "--images {}", dir.display()),
            ImagesFrom::Bundle { id, source } => write!(f, "--images {id} ({})", source.display()),
        }
    }
}

/// The images of a directory such as a board-tests case's: the EL2 ELF
/// (`hypervisor`, else the only ELF not named `guest<n>.elf`) and
/// `guest<n>.elf` in ascending slot order (multi-core VMs may leave slot gaps,
/// e.g. `guest0.elf`, `guest2.elf`).
pub fn images_in(dir: &Path) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    let mut guests = BTreeMap::new();
    let mut others = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| format!("cannot read {}: {error}", dir.display()))?
            .path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(number) = name
            .strip_prefix("guest")
            .and_then(|rest| rest.strip_suffix(".elf"))
            .and_then(|number| number.parse::<usize>().ok())
        {
            guests.insert(number, path);
        } else if is_elf(&path) {
            others.push(path);
        }
    }
    let elf = match others
        .iter()
        .find(|path| path.file_name().is_some_and(|name| name == "hypervisor"))
    {
        Some(path) => path.clone(),
        None => match others.as_slice() {
            [only] => only.clone(),
            [] => return Err(format!("{} has no EL2 ELF (hypervisor)", dir.display())),
            _ => {
                return Err(format!(
                    "{} has several ELFs and none is named hypervisor",
                    dir.display()
                ));
            }
        },
    };
    let extra: Vec<PathBuf> = guests.into_values().collect();
    Ok((elf, extra))
}

fn is_elf(path: &Path) -> bool {
    use std::io::Read;
    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "o" | "a" | "rlib" | "so" | "dylib" | "d" | "bin" | "hex" | "srec" | "map" | "ld"
        )
    {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 20];
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    if n < 4 || header[..4] != *b"\x7FELF" {
        return false;
    }
    // Reject relocatable object files (ET_REL = 1) and core dumps (ET_CORE = 4)
    // while keeping tiny synthetic test fixtures (< 18 bytes) valid.
    if n >= 18 {
        let e_type = match header[5] {
            1 => u16::from_le_bytes([header[16], header[17]]),
            2 => u16::from_be_bytes([header[16], header[17]]),
            _ => 0,
        };
        if matches!(e_type, 1 | 4) {
            return false;
        }
    }
    true
}

/// Category of an auto-discovered flashable image bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BundleKind {
    /// `deployment*.toml` (+ `guest.toml`), e.g. `examples/tour/deployment.toml`.
    Deployment,
    /// Subproject `rvdbg.toml`.
    Project,
    /// Active built or manual image bundle (`target/board-tests/build/**`, `manual/**`, `can-gw/**`).
    Build,
    /// Historical timestamped run snapshot (`target/board-tests/run/**`, `latency/<ts>/**`, etc.).
    Run,
}

impl BundleKind {
    pub fn name(self) -> &'static str {
        match self {
            BundleKind::Deployment => "deployment",
            BundleKind::Project => "project",
            BundleKind::Build => "build",
            BundleKind::Run => "run",
        }
    }
}

/// A discovered bundle of flashable images (EL2 + Guests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageBundle {
    /// Short identifier usable with `--images <id>` (e.g. `tour`, `minimal-c`, `can-gw/images-9-wire`).
    pub id: String,
    pub kind: BundleKind,
    /// Defining manifest (`deployment*.toml`, `rvdbg.toml`) or image directory.
    pub source: PathBuf,
    /// Project directory owning this bundle (for `cwd` affinity).
    pub project_dir: PathBuf,
    pub elf: PathBuf,
    pub extra_elf: Vec<PathBuf>,
    pub program: String,
    pub modified: Option<SystemTime>,
    pub missing: Vec<PathBuf>,
    pub note: Option<String>,
}

impl ImageBundle {
    pub fn is_ready(&self) -> bool {
        self.missing.is_empty()
    }

    pub fn count(&self) -> usize {
        1 + self.extra_elf.len()
    }

    pub fn images(&self) -> Vec<PathBuf> {
        std::iter::once(self.elf.clone())
            .chain(self.extra_elf.iter().cloned())
            .collect()
    }

    /// Compact summary of EL2 + Guest ELF names for CLI/TUI display.
    pub fn elf_summary(&self) -> String {
        let el2 = self
            .elf
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.program.clone());
        let base = if self.extra_elf.is_empty() {
            el2
        } else {
            let names: Vec<String> = self
                .extra_elf
                .iter()
                .map(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.display().to_string())
                })
                .collect();
            let numbered = names.len() >= 3
                && names
                    .iter()
                    .enumerate()
                    .all(|(i, name)| *name == format!("guest{i}.elf"));
            if numbered {
                format!(
                    "{el2} + guest0..guest{} ({} ELFs)",
                    names.len() - 1,
                    1 + names.len()
                )
            } else {
                format!("{el2} + {}", names.join(", "))
            }
        };
        if self.missing.is_empty() {
            base
        } else {
            let missing_names: Vec<String> = self
                .missing
                .iter()
                .map(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.display().to_string())
                })
                .collect();
            format!("{base} [missing: {}]", missing_names.join(", "))
        }
    }
}

/// Optional `images.toml` metadata inside a build directory.
fn read_dir_note(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("images.toml")).ok()?;
    let doc: Table = text.parse().ok()?;
    doc.get("note")
        .or_else(|| doc.get("description"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn compute_bundle_stats(
    elf: &Path,
    extra_elf: &[PathBuf],
    fallback_path: &Path,
) -> (Option<SystemTime>, Vec<PathBuf>) {
    let mut modified = None;
    let mut missing = Vec::new();
    for file in std::iter::once(elf).chain(extra_elf.iter().map(PathBuf::as_path)) {
        if file.is_file() {
            if let Ok(mtime) = std::fs::metadata(file).and_then(|m| m.modified()) {
                modified = Some(modified.map_or(mtime, |cur: SystemTime| cur.max(mtime)));
            }
        } else {
            missing.push(file.to_path_buf());
        }
    }
    if modified.is_none() {
        modified = std::fs::metadata(fallback_path)
            .and_then(|m| m.modified())
            .ok();
    }
    (modified, missing)
}

fn parse_deployment_bundle(file: &Path, root: &Path) -> Option<ImageBundle> {
    let text = std::fs::read_to_string(file).ok()?;
    let doc: Table = text.parse().ok()?;
    let deployment = doc.get("deployment")?.as_table()?;
    let guests = deployment.get("guests")?.as_array()?;
    let proj_dir = file.parent()?;
    let id = deployment
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            proj_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "deployment".into())
        });

    let local_hyp = proj_dir.join("target/thumbv8r-none-eabihf/release/hypervisor");
    let root_hyp = root.join("target/thumbv8r-none-eabihf/release/hypervisor");
    let elf = if local_hyp.is_file() || proj_dir.join("Cargo.toml").is_file() {
        local_hyp
    } else {
        root_hyp
    };

    let mut extra_elf = Vec::with_capacity(guests.len());
    for item in guests {
        let rel = item.as_str()?;
        let guest_toml = proj_dir.join(rel);
        let guest_dir = guest_toml.parent().unwrap_or(proj_dir);
        let guest_doc: Option<Table> = std::fs::read_to_string(&guest_toml)
            .ok()
            .and_then(|s| s.parse().ok());
        let guest_name = guest_doc
            .as_ref()
            .and_then(|d| d.get("guest"))
            .and_then(Value::as_table)
            .and_then(|g| g.get("name"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                guest_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "guest".into())
            });
        let explicit_img = guest_doc
            .as_ref()
            .and_then(|d| d.get("image"))
            .and_then(Value::as_table)
            .and_then(|img| img.get("path").or_else(|| img.get("elf")))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| guest_dir.join(s));

        let candidates = [
            explicit_img.clone(),
            Some(proj_dir.join(format!("target/thumbv8r-none-eabihf/release/{guest_name}"))),
            Some(proj_dir.join(format!(
                "target/thumbv8r-none-eabihf/release/{guest_name}.elf"
            ))),
            Some(guest_dir.join(format!("build/{guest_name}.elf"))),
            Some(guest_dir.join(format!("{guest_name}.elf"))),
            Some(root.join(format!("target/thumbv8r-none-eabihf/release/{guest_name}"))),
        ];
        let chosen = candidates
            .iter()
            .flatten()
            .find(|p| p.is_file())
            .cloned()
            .unwrap_or_else(|| {
                if let Some(exp) = explicit_img {
                    exp
                } else if guest_dir.join("Makefile").is_file() {
                    guest_dir.join(format!("build/{guest_name}.elf"))
                } else {
                    proj_dir.join(format!("target/thumbv8r-none-eabihf/release/{guest_name}"))
                }
            });
        extra_elf.push(chosen);
    }

    let (modified, missing) = compute_bundle_stats(&elf, &extra_elf, file);
    Some(ImageBundle {
        id,
        kind: BundleKind::Deployment,
        source: file.to_path_buf(),
        project_dir: proj_dir.to_path_buf(),
        elf,
        extra_elf,
        program: "hypervisor".into(),
        modified,
        missing,
        note: None,
    })
}

fn parse_rvdbg_project_bundle(file: &Path, root: &Path) -> Option<ImageBundle> {
    let proj_dir = file.parent()?;
    let text = std::fs::read_to_string(file).ok()?;
    let cfg = parse(&text, file, proj_dir).ok()?;
    let id = if proj_dir == root {
        "project".to_string()
    } else {
        proj_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format_relative(proj_dir, root))
    };
    let (modified, missing) = compute_bundle_stats(&cfg.elf, &cfg.extra_elf, file);
    Some(ImageBundle {
        id,
        kind: BundleKind::Project,
        source: file.to_path_buf(),
        project_dir: proj_dir.to_path_buf(),
        elf: cfg.elf,
        extra_elf: cfg.extra_elf,
        program: cfg.program,
        modified,
        missing,
        note: None,
    })
}

fn scan_manifests(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    root: &Path,
    visited: &mut BTreeSet<PathBuf>,
    deployments: &mut Vec<ImageBundle>,
    projects: &mut Vec<ImageBundle>,
) {
    if depth > max_depth || !visited.insert(dir.to_path_buf()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files = Vec::new();
    let mut subdirs = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_file() {
            files.push((name.to_string(), path));
        } else if path.is_dir() {
            if name.starts_with('.')
                || matches!(
                    name,
                    "target"
                        | "node_modules"
                        | "docs"
                        | "tools"
                        | "tests"
                        | "templates"
                        | "el1"
                        | "el2"
                        | "abi"
                        | "debug"
                        | "tmp"
                )
            {
                continue;
            }
            subdirs.push(path);
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    subdirs.sort();
    for (name, path) in files {
        let is_deploy = name == "deployment.toml"
            || (name.starts_with("deployment.")
                && name.ends_with(".toml")
                && !name.ends_with(".lock.toml"));
        if is_deploy {
            if let Some(bundle) = parse_deployment_bundle(&path, root) {
                deployments.push(bundle);
            }
        } else if name == FILE_NAME
            && let Some(bundle) = parse_rvdbg_project_bundle(&path, root)
        {
            projects.push(bundle);
        }
    }
    for sub in subdirs {
        scan_manifests(
            &sub,
            depth + 1,
            max_depth,
            root,
            visited,
            deployments,
            projects,
        );
    }
}

/// Whether `rel` (relative to `<root>/target`) belongs to a historical timestamped
/// run archive rather than an active build/manual directory.
fn is_run_archive_rel(rel: &Path) -> bool {
    let comps: Vec<&str> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();
    match comps.as_slice() {
        [
            "worktree-archive" | "s4-acceptance" | "s5-acceptance" | "acceptance" | "readability"
            | "irq-latency" | "irq-latency-trace",
            ..,
        ] => true,
        ["board-tests", "build", "acceptance", ..] => true,
        ["board-tests", second, ..] => {
            matches!(
                *second,
                "run" | "latency" | "acceptance" | "command" | "passes"
            ) || second.contains("-202")
        }
        ["can-gw", second, ..] => second.starts_with("run"),
        _ => comps
            .iter()
            .any(|seg| seg.len() >= 15 && seg.starts_with("202") && seg.as_bytes()[8] == b'T'),
    }
}

fn is_guest_only_elf_name(elf: &Path) -> bool {
    let Some(stem) = elf.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = stem.to_ascii_lowercase();
    lower == "guest"
        || lower.starts_with("guest-")
        || lower.starts_with("guest_")
        || lower.ends_with("-guest")
        || lower.ends_with("_guest")
        || lower.starts_with("hello-")
}

fn clean_target_bundle_id(dir: &Path, root: &Path) -> String {
    let target = root.join("target");
    if let Ok(rel) = dir.strip_prefix(&target) {
        if let Ok(board_build) = rel.strip_prefix("board-tests/build") {
            return board_build.display().to_string();
        }
        if let Ok(board_manual) = rel.strip_prefix("board-tests") {
            return board_manual.display().to_string();
        }
        return rel.display().to_string();
    }
    format_relative(dir, root)
}

fn bundle_from_image_dir(dir: &Path, root: &Path) -> Option<ImageBundle> {
    let (elf, extra_elf) = images_in(dir).ok()?;
    if is_guest_only_elf_name(&elf) {
        return None;
    }
    let target = root.join("target");
    let kind = match dir.strip_prefix(&target) {
        Ok(rel) if is_run_archive_rel(rel) => BundleKind::Run,
        _ => BundleKind::Build,
    };
    let program = elf
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "hypervisor".into());
    let (modified, missing) = compute_bundle_stats(&elf, &extra_elf, dir);
    Some(ImageBundle {
        id: clean_target_bundle_id(dir, root),
        kind,
        source: dir.to_path_buf(),
        project_dir: root.to_path_buf(),
        elf,
        extra_elf,
        program,
        modified,
        missing,
        note: read_dir_note(dir),
    })
}

fn standalone_elf_bundles(dir: &Path, root: &Path) -> Vec<ImageBundle> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut elfs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_elf(p) && !is_guest_only_elf_name(p))
        .collect();
    elfs.sort();
    elfs.into_iter()
        .map(|elf| {
            let stem = elf
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "firmware".into());
            let (modified, missing) = compute_bundle_stats(&elf, &[], &elf);
            ImageBundle {
                id: stem.clone(),
                kind: BundleKind::Build,
                source: elf.clone(),
                project_dir: root.to_path_buf(),
                elf,
                extra_elf: Vec::new(),
                program: stem,
                modified,
                missing,
                note: read_dir_note(dir),
            }
        })
        .collect()
}

struct DirScan<'a> {
    in_target: bool,
    in_build: bool,
    include_runs: bool,
    root: &'a Path,
    visited: BTreeSet<PathBuf>,
    found: Vec<ImageBundle>,
}

impl DirScan<'_> {
    fn walk(&mut self, dir: &Path, depth: usize, max_depth: usize) {
        if depth > max_depth || !self.visited.insert(dir.to_path_buf()) {
            return;
        }
        if self.in_target
            && !self.include_runs
            && let Ok(rel) = dir.strip_prefix(self.root.join("target"))
            && !rel.as_os_str().is_empty()
            && is_run_archive_rel(rel)
        {
            return;
        }
        if depth >= 1 {
            if let Some(bundle) = bundle_from_image_dir(dir, self.root) {
                if self.include_runs || bundle.kind != BundleKind::Run {
                    self.found.push(bundle);
                }
                return;
            }
            if self.in_build {
                let standalone = standalone_elf_bundles(dir, self.root);
                if !standalone.is_empty() {
                    self.found.extend(standalone);
                    return;
                }
            }
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let parent_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let mut subdirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                if !path.is_dir() {
                    return false;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    return false;
                };
                if name.starts_with('.') || name == "node_modules" {
                    return false;
                }
                if !self.in_target && name == "target" {
                    return false;
                }
                if !self.in_build && name == "build" && depth == 0 {
                    return false;
                }
                if self.in_build
                    && matches!(
                        name,
                        "CMakeFiles" | "obj" | "objs" | "deps" | "incremental" | "include"
                    )
                {
                    return false;
                }
                if self.in_target {
                    if matches!(
                        name,
                        "deps" | "incremental" | "examples" | "doc" | "package" | "tmp"
                    ) {
                        return false;
                    }
                    if depth == 1 && matches!(name, "debug" | "thumbv8r-none-eabihf") {
                        return false;
                    }
                    if name == "build" && matches!(parent_name, "debug" | "release") {
                        return false;
                    }
                }
                true
            })
            .collect();
        subdirs.sort();
        for sub in subdirs {
            self.walk(&sub, depth + 1, max_depth);
        }
    }
}

/// Discover all flashable image bundles (`deployment*.toml`, subproject `rvdbg.toml`,
/// diagnostic release binaries, and built image directories). When `include_runs` is
/// `false`, historical timestamped run archives under `target/board-tests/run/...` are
/// excluded so active projects and builds stay clean and fast.
pub fn discover_bundles(root: &Path, cwd: &Path, include_runs: bool) -> Vec<ImageBundle> {
    let mut manifest_visited = BTreeSet::new();
    let mut deployments = Vec::new();
    let mut projects = Vec::new();
    scan_manifests(
        root,
        0,
        3,
        root,
        &mut manifest_visited,
        &mut deployments,
        &mut projects,
    );
    if cwd != root {
        scan_manifests(
            cwd,
            0,
            2,
            root,
            &mut manifest_visited,
            &mut deployments,
            &mut projects,
        );
    }

    let mut bundles = deployments;
    for proj in projects {
        let dup = bundles
            .iter()
            .any(|b| b.elf == proj.elf && b.extra_elf == proj.extra_elf);
        if !dup {
            bundles.push(proj);
        }
    }

    // Check root `target/thumbv8r-none-eabihf/release/` for standalone diagnostic or hypervisor builds.
    let release_dir = root.join("target/thumbv8r-none-eabihf/release");
    let boot_diag = release_dir.join("boot_diagnostic");
    if boot_diag.is_file() && is_elf(&boot_diag) {
        let scenario = release_dir.join("scenario-guest");
        let extra_elf = if scenario.is_file() && is_elf(&scenario) {
            vec![scenario]
        } else {
            Vec::new()
        };
        let dup = bundles
            .iter()
            .any(|b| b.elf == boot_diag && b.extra_elf == extra_elf);
        if !dup {
            let (modified, missing) = compute_bundle_stats(&boot_diag, &extra_elf, &boot_diag);
            bundles.push(ImageBundle {
                id: "boot-diagnostic".into(),
                kind: BundleKind::Build,
                source: release_dir.clone(),
                project_dir: root.to_path_buf(),
                elf: boot_diag,
                extra_elf,
                program: "boot_diagnostic".into(),
                modified,
                missing,
                note: Some("Diagnostic EL2 + scenario-guest".into()),
            });
        }
    }
    let root_hyp = release_dir.join("hypervisor");
    if root_hyp.is_file() && is_elf(&root_hyp) && !bundles.iter().any(|b| b.elf == root_hyp) {
        let (modified, missing) = compute_bundle_stats(&root_hyp, &[], &root_hyp);
        bundles.push(ImageBundle {
            id: "hypervisor".into(),
            kind: BundleKind::Build,
            source: release_dir,
            project_dir: root.to_path_buf(),
            elf: root_hyp,
            extra_elf: Vec::new(),
            program: "hypervisor".into(),
            modified,
            missing,
            note: None,
        });
    }

    let mut scan = DirScan {
        in_target: true,
        in_build: false,
        include_runs,
        root,
        visited: BTreeSet::new(),
        found: Vec::new(),
    };
    let target_dir = root.join("target");
    if target_dir.is_dir() {
        scan.walk(&target_dir, 1, 5);
    }
    scan.in_target = false;
    scan.in_build = true;
    let build_dir = root.join("build");
    if build_dir.is_dir() {
        scan.walk(&build_dir, 1, 8);
    }
    if cwd != root {
        let cwd_build = cwd.join("build");
        if cwd_build.is_dir() {
            scan.walk(&cwd_build, 1, 8);
        }
    }
    scan.in_build = false;
    scan.walk(root, 0, 4);
    if cwd != root {
        scan.walk(cwd, 0, 4);
    }
    for item in scan.found {
        let dup = bundles
            .iter()
            .any(|b| b.elf == item.elf && b.extra_elf == item.extra_elf);
        if !dup {
            bundles.push(item);
        }
    }

    // Sort: ready bundles before incomplete ones, then Deployment/Project before Build before Run,
    // then newest mtime first.
    let group_rank = |k: BundleKind| match k {
        BundleKind::Deployment | BundleKind::Project => 0u8,
        BundleKind::Build => 1,
        BundleKind::Run => 2,
    };
    bundles.sort_by(|a, b| {
        b.is_ready()
            .cmp(&a.is_ready())
            .then_with(|| group_rank(a.kind).cmp(&group_rank(b.kind)))
            .then_with(|| match (b.modified, a.modified) {
                (Some(bm), Some(am)) => bm.cmp(&am),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    bundles
}

fn pick_bundle(
    matches: &[ImageBundle],
    query: &str,
    allow_same_leaf: bool,
) -> Result<ImageBundle, String> {
    if matches.len() == 1 {
        return Ok(matches[0].clone());
    }
    let ready: Vec<&ImageBundle> = matches.iter().filter(|b| b.is_ready()).collect();
    if ready.len() == 1 {
        return Ok(ready[0].clone());
    }
    let non_run: Vec<ImageBundle> = matches
        .iter()
        .filter(|b| b.kind != BundleKind::Run)
        .cloned()
        .collect();
    if non_run.len() == 1 {
        return Ok(non_run[0].clone());
    }
    let built: Vec<&ImageBundle> = matches
        .iter()
        .filter(|m| has_build_component(&m.source))
        .collect();
    if built.len() == 1 {
        return Ok(built[0].clone());
    }
    if allow_same_leaf {
        let first_leaf = matches[0].source.file_name();
        if first_leaf.is_some() && matches.iter().all(|m| m.source.file_name() == first_leaf) {
            return Ok(matches[0].clone());
        }
    }
    let listed: Vec<&str> = matches.iter().take(6).map(|m| m.id.as_str()).collect();
    let suffix = if matches.len() > 6 {
        format!(" (and {} more)", matches.len() - 6)
    } else {
        String::new()
    };
    Err(format!(
        "'{query}' matches multiple image bundles: {}{suffix}",
        listed.join(", ")
    ))
}

fn bundle_from_direct_path(path: &Path, root: &Path) -> Option<ImageBundle> {
    if path.is_file() {
        let name = path.file_name()?.to_str()?;
        if name == FILE_NAME {
            return parse_rvdbg_project_bundle(path, root);
        }
        if name.ends_with(".toml") {
            return parse_deployment_bundle(path, root);
        }
        if is_elf(path) {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "firmware".into());
            let (modified, missing) = compute_bundle_stats(path, &[], path);
            return Some(ImageBundle {
                id: stem.clone(),
                kind: BundleKind::Build,
                source: path.to_path_buf(),
                project_dir: root.to_path_buf(),
                elf: path.to_path_buf(),
                extra_elf: Vec::new(),
                program: stem,
                modified,
                missing,
                note: path.parent().and_then(read_dir_note),
            });
        }
        return None;
    }
    if path.is_dir() {
        if let Some(bundle) = bundle_from_image_dir(path, root) {
            return Some(bundle);
        }
        let deploy = path.join("deployment.toml");
        if deploy.is_file()
            && let Some(bundle) = parse_deployment_bundle(&deploy, root)
        {
            return Some(bundle);
        }
        let rv = path.join(FILE_NAME);
        if rv.is_file()
            && let Some(bundle) = parse_rvdbg_project_bundle(&rv, root)
        {
            return Some(bundle);
        }
    }
    None
}

/// Resolve an `--images` / `images` specifier into an [`ImageBundle`]:
/// accepts a directory or manifest path, `"latest"`, a bundle short ID (`tour`, `minimal-c`,
/// `diag`), a path suffix (`latency/inject-five`, `inject-five`), or a unique substring (`9-wire`).
pub fn resolve_bundle(spec: &Path, cwd: &Path, root: &Path) -> Result<ImageBundle, String> {
    for base in [cwd, root] {
        let candidate = base.join(spec);
        if candidate.exists() {
            if let Some(bundle) = bundle_from_direct_path(&candidate, root) {
                return Ok(bundle);
            }
            if candidate.is_dir() {
                // Keep images_in's specific diagnostic message for malformed image dirs.
                let (elf, extra_elf) = images_in(&candidate)?;
                let (modified, missing) = compute_bundle_stats(&elf, &extra_elf, &candidate);
                let program = elf
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "hypervisor".into());
                return Ok(ImageBundle {
                    id: clean_target_bundle_id(&candidate, root),
                    kind: BundleKind::Build,
                    source: candidate.clone(),
                    project_dir: root.to_path_buf(),
                    elf,
                    extra_elf,
                    program,
                    modified,
                    missing,
                    note: read_dir_note(&candidate),
                });
            }
        }
    }

    let query = spec.to_string_lossy();
    let mut found = discover_bundles(root, cwd, false);
    if query == "latest" {
        let newest = found
            .iter()
            .filter(|b| b.is_ready())
            .max_by_key(|b| b.modified)
            .cloned()
            .or_else(|| found.first().cloned());
        return newest.ok_or_else(|| {
            format!(
                "no built image bundles found under {}; build images first (e.g. cargo board build)",
                root.display()
            )
        });
    }

    // Alias "diag" -> "boot-diagnostic".
    if query == "diag"
        && let Some(b) = found.iter().find(|b| b.id == "boot-diagnostic")
    {
        return Ok(b.clone());
    }

    if let Some(exact) = found.iter().find(|b| b.id == query.as_ref()) {
        return Ok(exact.clone());
    }

    for include_runs in [false, true] {
        if include_runs {
            found = discover_bundles(root, cwd, true);
        }
        let suffix_matches: Vec<ImageBundle> = found
            .iter()
            .filter(|b| Path::new(&b.id).ends_with(spec) || b.source.ends_with(spec))
            .cloned()
            .collect();
        if !suffix_matches.is_empty() {
            return pick_bundle(&suffix_matches, &query, false);
        }
        let substr_matches: Vec<ImageBundle> = found
            .iter()
            .filter(|b| {
                b.id.contains(query.as_ref())
                    || format_relative(&b.source, root).contains(query.as_ref())
            })
            .cloned()
            .collect();
        if !substr_matches.is_empty() {
            return pick_bundle(&substr_matches, &query, true);
        }
    }

    Err(format!(
        "no image bundle matching '{query}' under {}; run 'rvdbg images --list' to see available images",
        root.display()
    ))
}

/// A discovered bundle of images (`hypervisor` + `guest*.elf`) on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredImages {
    pub dir: PathBuf,
    pub count: usize,
    pub modified: Option<SystemTime>,
}

const DISCOVERY_LIMIT: usize = 48;

/// Discover image directories under `root` and `cwd`, sorted newest first.
pub fn discover_image_dirs(root: &Path, cwd: &Path) -> Vec<DiscoveredImages> {
    let mut list: Vec<DiscoveredImages> = discover_bundles(root, cwd, false)
        .into_iter()
        .filter(|b| b.source.is_dir())
        .map(|b| {
            let count = b.count();
            DiscoveredImages {
                dir: b.source,
                count,
                modified: b.modified,
            }
        })
        .collect();
    list.sort_by(|a, b| match (b.modified, a.modified) {
        (Some(bm), Some(am)) => bm.cmp(&am).then_with(|| a.dir.cmp(&b.dir)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.dir.cmp(&b.dir),
    });
    list.truncate(DISCOVERY_LIMIT);
    list
}

fn has_build_component(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, Component::Normal(name) if name == "build"))
}

fn format_relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn pick_discovered(
    matches: &[DiscoveredImages],
    query: &str,
    root: &Path,
    allow_same_leaf: bool,
) -> Result<PathBuf, String> {
    if matches.len() == 1 {
        return Ok(matches[0].dir.clone());
    }
    let built: Vec<&DiscoveredImages> = matches
        .iter()
        .filter(|m| has_build_component(&m.dir))
        .collect();
    if built.len() == 1 {
        return Ok(built[0].dir.clone());
    }
    if allow_same_leaf {
        let first_leaf = matches[0].dir.file_name();
        if first_leaf.is_some() && matches.iter().all(|m| m.dir.file_name() == first_leaf) {
            return Ok(matches[0].dir.clone());
        }
    }
    let listed: Vec<String> = matches
        .iter()
        .take(5)
        .map(|m| format_relative(&m.dir, root))
        .collect();
    let suffix = if matches.len() > 5 {
        format!(" (and {} more)", matches.len() - 5)
    } else {
        String::new()
    };
    Err(format!(
        "'{query}' matches multiple image directories: {}{suffix}",
        listed.join(", ")
    ))
}

/// Resolve an `--images` / `images` argument: an explicit directory path, `"latest"`,
/// a component suffix (`latency/inject-five`, `inject-five`), or a unique substring.
pub fn resolve_images_dir(spec: &Path, cwd: &Path, root: &Path) -> Result<PathBuf, String> {
    let direct_cwd = cwd.join(spec);
    if direct_cwd.is_dir() {
        return Ok(direct_cwd);
    }
    if cwd != root {
        let direct_root = root.join(spec);
        if direct_root.is_dir() {
            return Ok(direct_root);
        }
    }
    let found = discover_image_dirs(root, cwd);
    let query = spec.to_string_lossy();
    if query == "latest" {
        return found.into_iter().next().map(|d| d.dir).ok_or_else(|| {
            format!(
                "no built image directories found under {}; build images first (e.g. cargo board build)",
                root.display()
            )
        });
    }
    let suffix_matches: Vec<DiscoveredImages> = found
        .iter()
        .filter(|d| d.dir.ends_with(spec))
        .cloned()
        .collect();
    if !suffix_matches.is_empty() {
        return pick_discovered(&suffix_matches, &query, root, false);
    }
    let substr_matches: Vec<DiscoveredImages> = found
        .iter()
        .filter(|d| format_relative(&d.dir, root).contains(query.as_ref()))
        .cloned()
        .collect();
    if !substr_matches.is_empty() {
        return pick_discovered(&substr_matches, &query, root, true);
    }
    if spec.components().count() == 1 {
        return Err(format!(
            "no image directory matching '{query}' under {}",
            root.display()
        ));
    }
    Ok(direct_cwd)
}

impl Config {
    /// `ELF`, `EXTRA_ELF` and `PROJECT_ROOT` from `env` replace the images,
    /// for both backends and with tracebridge's rules (`EXTRA_ELF` split like
    /// a shell line, set and empty meaning none). Unset, nothing changes.
    pub fn with_environment(mut self, env: &BTreeMap<String, String>) -> Result<Config, String> {
        if !IMAGE_VARIABLES.iter().any(|name| env.contains_key(*name)) {
            return Ok(self);
        }
        let project =
            tracebridge::backend::Project::from_document_with_env(&self.trace32, &self.file, env)
                .map_err(|error| error.to_string())?;
        let mut images = project.image_paths().into_iter();
        if let Some(elf) = images.next() {
            self.elf = elf;
        }
        self.extra_elf = images.collect();
        self.images_from = ImagesFrom::Environment;
        Ok(self)
    }

    /// Apply a resolved [`ImageBundle`] to this configuration.
    pub fn with_bundle(mut self, bundle: &ImageBundle) -> Config {
        self.program = bundle.program.clone();
        self.elf = bundle.elf.clone();
        self.extra_elf = bundle.extra_elf.clone();
        self.images_from = ImagesFrom::Bundle {
            id: bundle.id.clone(),
            source: bundle.source.clone(),
        };
        self
    }

    /// Override images explicitly from CLI `--elf` / `--extra`.
    pub fn with_explicit_images(mut self, elf: PathBuf, extra_elf: Vec<PathBuf>) -> Config {
        self.program = elf
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "hypervisor".into());
        self.elf = elf;
        self.extra_elf = extra_elf;
        self.images_from = ImagesFrom::Explicit;
        self
    }

    /// In zero-config mode (`!self.has_file`), materialize `<root>/.rvdbg/active.toml`
    /// with the active images so TRACE32's PowerView toolbar (`--config <file> flash`)
    /// and IDE launch files (`vscode`, `rustrover`) have a concrete file on disk.
    pub fn materialize_active_file(&mut self) -> Result<(), String> {
        if self.has_file {
            return Ok(());
        }
        let dir = self.run_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
        let gitignore = dir.join(".gitignore");
        if !gitignore.exists() {
            let _ = std::fs::write(&gitignore, "*\n");
        }
        let active_path = dir.join("active.toml");
        let text = render_default_toml(
            &self.program,
            &self.elf.to_string_lossy(),
            &self
                .extra_elf
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
        );
        std::fs::write(&active_path, text)
            .map_err(|error| format!("cannot write {}: {error}", active_path.display()))?;
        self.file = active_path;
        Ok(())
    }

    /// The images of `dir` ([`images_in`]) instead of any other, for both
    /// backends; the symbol program is the ELF's file name.
    pub fn with_images(mut self, dir: &Path) -> Result<Config, String> {
        let (elf, extra) = images_in(dir)?;
        self.program = elf
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.elf = elf;
        self.extra_elf = extra;
        self.images_from = ImagesFrom::Directory(dir.to_path_buf());
        Ok(self)
    }

    /// With a `[trace32.awareness]` section, the keys it leaves out take
    /// the installed awareness from `directory` (`~/.config/rvdbg/awareness`)
    /// when its file is there. A key that is set, even to "", stays. Without
    /// the section (commented out) there is no awareness.
    pub fn with_default_awareness(mut self, directory: &Path) -> Config {
        let Some(Value::Table(awareness)) = self.trace32.get_mut("awareness") else {
            return self;
        };
        for (key, file) in AWARENESS_DEFAULTS {
            let path = directory.join(file);
            if !awareness.contains_key(key) && path.is_file() {
                awareness.insert(
                    key.into(),
                    Value::String(path.to_string_lossy().into_owned()),
                );
            }
        }
        self
    }

    /// The tracebridge project of the TRACE32 tables, with overridden images
    /// (`--images`, `--elf`, or a discovered bundle) when given.
    pub fn trace32_project(&self) -> Result<tracebridge::backend::Project, String> {
        let mut project = tracebridge::backend::Project::from_document(&self.trace32, &self.file)
            .map_err(|error| error.to_string())?;
        if matches!(
            self.images_from,
            ImagesFrom::Directory(_) | ImagesFrom::Bundle { .. } | ImagesFrom::Explicit
        ) {
            project.images(
                self.elf.clone(),
                self.extra_elf.clone(),
                self.program.clone(),
            );
        }
        Ok(project)
    }

    /// `<project>/.rvdbg`, for logs.
    pub fn run_dir(&self) -> PathBuf {
        self.root.join(".rvdbg")
    }

    /// The ELF and the extra images, in flashing order.
    pub fn images(&self) -> Vec<PathBuf> {
        std::iter::once(self.elf.clone())
            .chain(self.extra_elf.iter().cloned())
            .collect()
    }

    pub fn openocd(&self) -> Result<&OpenOcd, String> {
        self.openocd
            .as_ref()
            .ok_or_else(|| format!("{} has no [openocd] section", self.file.display()))
    }
}

impl OpenOcd {
    /// The core's OpenOCD target name: `core`, else `gdb_target`.
    pub fn core(&self) -> Result<&str, String> {
        self.core
            .as_deref()
            .or(self.gdb_target.as_deref())
            .ok_or_else(|| {
                "set openocd.core (or openocd.gdb_target) to the core's OpenOCD target name, \
                 e.g. sr6p6.k0c0.core"
                    .to_string()
            })
    }
}

/// `--config`, or the nearest `rvdbg.toml` in `cwd` or a parent.
pub fn find(explicit: Option<&Path>, cwd: &Path) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return Ok(cwd.join(path));
    }
    let mut directory = Some(cwd);
    while let Some(dir) = directory {
        let candidate = dir.join(FILE_NAME);
        if candidate.is_file() {
            return Ok(candidate);
        }
        directory = dir.parent();
    }
    Err(format!(
        "no {FILE_NAME} found in {} or any parent directory; run 'rvdbg init' or pass --config",
        cwd.display()
    ))
}

/// Locate the workspace/repository root upwards from `cwd` when no `rvdbg.toml` exists.
pub fn find_project_root(cwd: &Path) -> PathBuf {
    let mut git_root = None;
    let mut outermost_cargo = None;
    let mut nearest_manifest = None;
    let mut directory = Some(cwd);
    while let Some(dir) = directory {
        if nearest_manifest.is_none()
            && (dir.join("deployment.toml").is_file() || dir.join("Cargo.toml").is_file())
        {
            nearest_manifest = Some(dir.to_path_buf());
        }
        if dir.join("Cargo.toml").is_file() {
            outermost_cargo = Some(dir.to_path_buf());
        }
        if dir.join(".git").exists() {
            git_root = Some(dir.to_path_buf());
            break;
        }
        directory = dir.parent();
    }
    git_root
        .or(outermost_cargo)
        .or(nearest_manifest)
        .unwrap_or_else(|| cwd.to_path_buf())
}

/// Built-in SR6P6 default `rvdbg.toml` template.
pub fn default_toml() -> String {
    render_default_toml(
        "boot_diagnostic",
        "target/thumbv8r-none-eabihf/release/boot_diagnostic",
        &["target/thumbv8r-none-eabihf/release/scenario-guest".to_string()],
    )
}

fn render_default_toml(program: &str, elf: &str, extra_elf: &[String]) -> String {
    let program_val = Value::String(program.into());
    let elf_val = Value::String(elf.into());
    let extra_val = Value::Array(extra_elf.iter().cloned().map(Value::String).collect());
    format!(
        "# rvdbg project configuration, written by 'rvdbg init'.\n\
         # Relative paths are relative to this file. 'rvdbg flash' flashes the images,\n\
         # 'rvdbg debug' starts the debug server, 'rvdbg vscode' writes the IDE files.\n\
         \n[project]\n\
         # The backend follows the connected probe: a Lauterbach probe or a running\n\
         # PowerView means trace32 (TRACE32), a StellarLINK means openocd; with both,\n\
         # trace32. 'rvdbg --backend <name>' or this key fixes it.\n\
         # backend = \"openocd\"\n\
         program = {program_val}\n\
         elf = {elf_val}\n\
         extra_elf = {extra_val}\n\
         \n# Frequencies only the board knows (debug clock, check files).\n[clock]\n\
         XOSC = \"40MHz\"\n\
         \n# SEGGER RTT.\n[rtt]\n\
         symbol = \"_SEGGER_RTT\"\n\
         control_block_address = \"\"\n\
         poll_interval = 0.02\n\
         \n# The images' FDX link ('rvdbg fdx', the board runner): two FDX channels\n\
         # (BufferE) back to back in one static.\n[fdx]\n\
         symbol = \"{fdx_symbol}\"\n\
         \n# TRACE32 (tracebridge). Empty paths are derived from sys (default ~/t32).\n[trace32]\n\
         sys = \"\"\n\
         host = \"\"\n\
         executable = \"t32marm-qt\"\n\
         binary = \"\"\n\
         config = \"\"\n\
         debug_adapter = \"\"\n\
         rcl_port = 20000\n\
         dap_port = 58870\n\
         dap_backend_port = 58871\n\
         dap_backend_timeout = 30\n\
         operation_timeout = 600\n\
         \n[trace32.target]\n\
         cpu = \"SR6P6\"\n\
         cores = \"1.\"\n\
         mem_access = \"AXI\"\n\
         jtag_clock = \"10MHz\"\n\
         dual_port = \"ON\"\n\
         \n# Empty script: chosen by chip (flash.chip, else target.cpu) from\n\
         # ~/.config/rvdbg/flash and the TRACE32 installation.\n[trace32.flash]\n\
         chip = \"\"\n\
         script = \"\"\n\
         args = []\n\
         \n# Hypervisor awareness (TRACE32): rvdbg runs script after flash, load and\n\
         # reset with the images as arguments, after_go after Go in flash and load\n\
         # (assigns the cores the hypervisor started), and loads menu with its own\n\
         # toolbar when it starts PowerView. Left out, they are the installed\n\
         # ~/.config/rvdbg/awareness/rustvisor-setup.cmm, rustvisor-cores.cmm and\n\
         # rustvisor.men\n\
         # (lauterbach_edk: debug/install-awareness.sh); not installed, nothing\n\
         # happens. Comment this section out to turn the awareness off.\n\
         [trace32.awareness]\n\
         args = []  # [\"SPLIT\"]: cluster 2 split (C2C1 a core of its own); default lockstep\n\
         # script = \"~/.config/rvdbg/awareness/rustvisor-setup.cmm\"\n\
         # menu = \"~/.config/rvdbg/awareness/rustvisor.men\"\n\
         # after_go = \"~/.config/rvdbg/awareness/rustvisor-cores.cmm\"\n\
         \n# StellarLINK through OpenOCD: brew install haoyibits/tap/openocd-stellar, or\n\
         # curl -fsSL https://github.com/haoyibits/OpenOCD/releases/latest/download/install.sh | sh\n\
         [openocd]\n\
         executable = \"openocd-stellar\"\n\
         config = [\"board/sr6p6_evb.cfg\"]\n\
         search = []\n\
         commands = []\n\
         tcl_port = 6666\n\
         gdb_port = 3333\n\
         # The core GDB debugs; only it gets a GDB server. halt, go, fault and\n\
         # check use it too (set core = \"...\" for another one).\n\
         gdb_target = \"sr6p6.k0c0.core\"\n\
         gdb = \"arm-none-eabi-gdb\"\n\
         # Reads physical memory: the comparison after flashing and the OTP check.\n\
         memory_ap = \"sr6p6.axi\"\n\
         timeout = 600\n\
         # One-time-programmable flash: UTEST with the boot record. Flashing stops\n\
         # when an image would change it (rvdbg flash --write-otp allows it).\n\
         otp = [{{ start = 0x29F87000, size = 0x1000 }}]\n",
        fdx_symbol = crate::fdx::SYMBOL
    )
}

/// Built-in zero-config [`Config`] for `root` (SR6P6 defaults + installed awareness + env overrides).
pub fn default_for_root(root: &Path) -> Result<Config, String> {
    let virtual_file = root.join(FILE_NAME);
    let env = tracebridge::backend::process_env();
    let mut config = parse(&default_toml(), &virtual_file, root)?;
    config.has_file = false;
    config.images_from = ImagesFrom::Default;
    config = config
        .with_default_awareness(&tracebridge::backend::config_dir(&env).join("awareness"))
        .with_environment(&env)?;
    Ok(config)
}

/// Load `explicit` `--config` if given, else nearest `rvdbg.toml` upwards from `cwd`,
/// else built-in zero-config SR6P6 defaults rooted at the workspace/repository root.
pub fn load_or_default(explicit: Option<&Path>, cwd: &Path) -> Result<Config, String> {
    if let Some(path) = explicit {
        return load(&cwd.join(path));
    }
    if let Ok(found) = find(None, cwd) {
        return load(&found);
    }
    let root = find_project_root(cwd);
    default_for_root(&root)
}

/// Record the last user-selected bundle ID in `<root>/.rvdbg/last-images`.
pub fn save_last_bundle(root: &Path, id: &str) {
    let dir = root.join(".rvdbg");
    if std::fs::create_dir_all(&dir).is_ok() {
        let gitignore = dir.join(".gitignore");
        if !gitignore.exists() {
            let _ = std::fs::write(&gitignore, "*\n");
        }
        let _ = std::fs::write(dir.join("last-images"), format!("{id}\n"));
    }
}

/// Read the last user-selected bundle ID from `<root>/.rvdbg/last-images`.
pub fn load_last_bundle(root: &Path) -> Option<String> {
    std::fs::read_to_string(root.join(".rvdbg/last-images"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let root = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let env = tracebridge::backend::process_env();
    parse(&text, path, &root)
        .map(|config| {
            config.with_default_awareness(&tracebridge::backend::config_dir(&env).join("awareness"))
        })
        .and_then(|config| config.with_environment(&env))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The rustvisor awareness that `install-awareness.sh` of the TRACE32
/// extension (lauterbach_edk) puts into `~/.config/rvdbg/awareness`:
/// `[trace32.awareness]` key and file name.
pub const AWARENESS_DEFAULTS: [(&str, &str); 3] = [
    ("script", "rustvisor-setup.cmm"),
    ("menu", "rustvisor.men"),
    ("after_go", "rustvisor-cores.cmm"),
];

/// The variables that choose other images: `rustvisor images --env` sets them.
const IMAGE_VARIABLES: [&str; 3] = ["ELF", "EXTRA_ELF", "PROJECT_ROOT"];

fn table<'a>(document: &'a Table, key: &str) -> Result<Option<&'a Table>, String> {
    match document.get(key) {
        None => Ok(None),
        Some(Value::Table(table)) => Ok(Some(table)),
        Some(_) => Err(format!("[{key}] must be a table")),
    }
}

fn string(table: &Table, section: &str, key: &str) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{section}.{key} must be a string")),
    }
}

fn strings(table: &Table, section: &str, key: &str) -> Result<Vec<String>, String> {
    match table.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => Ok(text.clone()),
                _ => Err(format!("{section}.{key} must be an array of strings")),
            })
            .collect(),
        Some(_) => Err(format!("{section}.{key} must be an array of strings")),
    }
}

fn integer(table: &Table, section: &str, key: &str) -> Result<Option<i64>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::Integer(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{section}.{key} must be an integer")),
    }
}

fn check_keys(table: &Table, section: &str, known: &[&str]) -> Result<(), String> {
    for key in table.keys() {
        if !known.contains(&key.as_str()) {
            return Err(format!(
                "unknown key {section}.{key} (expected {})",
                known.join(", ")
            ));
        }
    }
    Ok(())
}

fn port(table: &Table, section: &str, key: &str, default: u16) -> Result<u16, String> {
    let value = integer(table, section, key)?.unwrap_or(i64::from(default));
    u16::try_from(value)
        .ok()
        .filter(|port| *port > 0)
        .ok_or_else(|| format!("{section}.{key} must be a port number"))
}

/// The keys tracebridge reads, per trace32.toml section.
pub const TRACE32_KEYS: &[&str] = &[
    "sys",
    "host",
    "executable",
    "binary",
    "config",
    "debug_adapter",
    "rcl_port",
    "dap_port",
    "dap_backend_port",
    "dap_backend_timeout",
    "operation_timeout",
];
pub const TARGET_KEYS: &[&str] = &["cpu", "cores", "mem_access", "jtag_clock", "dual_port"];
pub const FLASH_KEYS: &[&str] = &["chip", "script", "args"];
pub const RTOS_KEYS: &[&str] = &["config", "menu", "show_tasks"];
pub const AWARENESS_KEYS: &[&str] = &["script", "args", "menu", "after_go"];
pub const RTT_KEYS: &[&str] = &["symbol", "control_block_address", "poll_interval"];
pub const OPENOCD_KEYS: &[&str] = &[
    "executable",
    "config",
    "search",
    "commands",
    "tcl_port",
    "gdb_port",
    "gdb_target",
    "core",
    "gdb",
    "memory_ap",
    "timeout",
    "otp",
];

/// `otp = [{ start = 0x..., size = 0x... }, ...]`.
fn otp_ranges(section: &Table) -> Result<Vec<(u64, u64)>, String> {
    let shape =
        || "openocd.otp must be an array of { start = <address>, size = <bytes> }".to_string();
    let items = match section.get("otp") {
        None => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(shape()),
    };
    items
        .iter()
        .map(|item| {
            let Value::Table(range) = item else {
                return Err(shape());
            };
            if range.len() != 2 {
                return Err(shape());
            }
            let number = |key: &str| match range.get(key) {
                Some(Value::Integer(value)) => u64::try_from(*value).ok(),
                _ => None,
            };
            match (number("start"), number("size")) {
                (Some(start), Some(size)) if size > 0 => Ok((start, size)),
                _ => Err(shape()),
            }
        })
        .collect()
}

fn parse_openocd(section: &Table, root: &Path) -> Result<OpenOcd, String> {
    check_keys(section, "openocd", OPENOCD_KEYS)?;
    let timeout = integer(section, "openocd", "timeout")?.unwrap_or(600);
    let timeout = u64::try_from(timeout)
        .ok()
        .filter(|seconds| *seconds > 0)
        .ok_or("openocd.timeout must be a positive number of seconds")?;
    let config = strings(section, "openocd", "config")?;
    if config.is_empty() {
        return Err("openocd.config must name at least one configuration file".into());
    }
    let tcl_port = port(section, "openocd", "tcl_port", 6666)?;
    let gdb_port = port(section, "openocd", "gdb_port", 3333)?;
    if tcl_port == gdb_port {
        return Err("openocd.tcl_port and openocd.gdb_port must be different".into());
    }
    Ok(OpenOcd {
        executable: PathBuf::from(
            string(section, "openocd", "executable")?.unwrap_or_else(|| "openocd-stellar".into()),
        ),
        config,
        search: strings(section, "openocd", "search")?
            .iter()
            .map(|text| root.join(text))
            .collect(),
        commands: strings(section, "openocd", "commands")?,
        tcl_port,
        gdb_port,
        gdb_target: string(section, "openocd", "gdb_target")?.filter(|name| !name.is_empty()),
        core: string(section, "openocd", "core")?.filter(|name| !name.is_empty()),
        gdb: string(section, "openocd", "gdb")?
            .filter(|gdb| !gdb.is_empty())
            .unwrap_or_else(|| "arm-none-eabi-gdb".into()),
        memory_ap: string(section, "openocd", "memory_ap")?.filter(|ap| !ap.is_empty()),
        timeout,
        otp: otp_ranges(section)?,
    })
}

/// The document tracebridge reads, from rvdbg.toml's tables.
fn trace32_document(document: &Table, project: &Table, program: &str) -> Result<Table, String> {
    let mut shaped = Table::new();
    let mut tracebridge_project = Table::new();
    tracebridge_project.insert("program".into(), Value::String(program.to_string()));
    for key in ["elf", "extra_elf"] {
        if let Some(value) = project.get(key) {
            tracebridge_project.insert(key.into(), value.clone());
        }
    }
    shaped.insert("project".into(), Value::Table(tracebridge_project));
    if let Some(rtt) = table(document, "rtt")? {
        check_keys(rtt, "rtt", RTT_KEYS)?;
        shaped.insert("rtt".into(), Value::Table(rtt.clone()));
    }
    if let Some(clock) = table(document, "clock")? {
        shaped.insert("clock".into(), Value::Table(clock.clone()));
    }
    let mut powerview = Table::new();
    if let Some(trace32) = table(document, "trace32")? {
        for (key, value) in trace32 {
            let sub = |name: &str, keys: &[&str]| -> Result<Value, String> {
                let Value::Table(sub) = value else {
                    return Err(format!("[trace32.{name}] must be a table"));
                };
                check_keys(sub, &format!("trace32.{name}"), keys)?;
                Ok(value.clone())
            };
            match key.as_str() {
                "target" => {
                    shaped.insert("target".into(), sub("target", TARGET_KEYS)?);
                }
                "flash" => {
                    shaped.insert("flash".into(), sub("flash", FLASH_KEYS)?);
                }
                "rtos" => {
                    shaped.insert("rtos".into(), sub("rtos", RTOS_KEYS)?);
                }
                "awareness" => {
                    shaped.insert("awareness".into(), sub("awareness", AWARENESS_KEYS)?);
                }
                other if TRACE32_KEYS.contains(&other) => {
                    powerview.insert(key.clone(), value.clone());
                }
                other => {
                    return Err(format!(
                        "unknown key trace32.{other} (expected {}, or the tables \
                         [trace32.target], [trace32.flash], [trace32.rtos], [trace32.awareness])",
                        TRACE32_KEYS.join(", ")
                    ));
                }
            }
        }
    }
    shaped.insert("trace32".into(), Value::Table(powerview));
    Ok(shaped)
}

pub fn parse(text: &str, file: &Path, root: &Path) -> Result<Config, String> {
    let document: Table = text
        .parse()
        .map_err(|error: toml::de::Error| error.message().trim_end().to_string())?;
    for key in document.keys() {
        if !matches!(
            key.as_str(),
            "project" | "clock" | "rtt" | "fdx" | "trace32" | "openocd"
        ) {
            return Err(format!(
                "unknown section [{key}] (expected [project], [clock], [rtt], [fdx], [trace32], \
                 [openocd])"
            ));
        }
    }
    let project = table(&document, "project")?.ok_or("[project] is missing")?;
    check_keys(
        project,
        "project",
        &["backend", "program", "elf", "extra_elf"],
    )?;
    let backend = match string(project, "project", "backend")?.as_deref() {
        Some("openocd") => Some(Backend::OpenOcd),
        Some("trace32") => Some(Backend::Trace32),
        Some("") | None => None,
        Some(other) => {
            return Err(format!(
                "project.backend {other:?} must be \"openocd\" or \"trace32\""
            ));
        }
    };
    let elf_text = match string(project, "project", "elf")? {
        Some(elf) if !elf.is_empty() => elf,
        _ => return Err("project.elf is missing".into()),
    };
    let elf = root.join(&elf_text);
    let extra_elf = strings(project, "project", "extra_elf")?
        .iter()
        .map(|text| root.join(text))
        .collect();
    let program = match string(project, "project", "program")? {
        Some(program) if !program.is_empty() => program,
        _ => Path::new(&elf_text)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let openocd = table(&document, "openocd")?
        .map(|section| parse_openocd(section, root))
        .transpose()?;
    if backend == Some(Backend::OpenOcd) && openocd.is_none() {
        return Err("project.backend is \"openocd\" but there is no [openocd] section".into());
    }
    let fdx_symbol = match table(&document, "fdx")? {
        Some(fdx) => {
            check_keys(fdx, "fdx", &["symbol"])?;
            string(fdx, "fdx", "symbol")?.filter(|symbol| !symbol.is_empty())
        }
        None => None,
    }
    .unwrap_or_else(|| crate::fdx::SYMBOL.to_string());
    let trace32 = trace32_document(&document, project, &program)?;
    Ok(Config {
        file: file.to_path_buf(),
        has_file: true,
        root: root.to_path_buf(),
        backend,
        program,
        elf,
        extra_elf,
        openocd,
        fdx_symbol,
        trace32,
        images_from: ImagesFrom::Config,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_text(text: &str) -> Result<Config, String> {
        parse(text, Path::new("/p/rvdbg.toml"), Path::new("/p"))
    }

    const FULL: &str = r#"
        [project]
        backend = "openocd"
        elf = "build/app.elf"
        extra_elf = ["build/guest.elf"]
        [clock]
        XOSC = "40MHz"
        [rtt]
        symbol = "_SEGGER_RTT"
        [fdx]
        symbol = "APP_FDX"
        [trace32]
        rcl_port = 20001
        [trace32.target]
        cpu = "SR6P6"
        [trace32.flash]
        args = []
        [trace32.awareness]
        script = "debug/setup.cmm"
        args = ["SPLIT"]
        [openocd]
        executable = "/opt/bin/openocd-stellar"
        config = ["board/sr6p6_evb.cfg"]
        search = ["scripts"]
        commands = ["adapter speed 4000"]
        tcl_port = 7777
        gdb_port = 4444
        gdb_target = "sr6p6.k0c0.core"
        gdb = "/opt/bin/arm-none-eabi-gdb"
        memory_ap = "sr6p6.axi"
        timeout = 120
        otp = [{ start = 0x29F87000, size = 0x1000 }]
    "#;

    #[test]
    fn full_configuration() {
        let config = parse_text(FULL).unwrap();
        assert_eq!(config.backend, Some(Backend::OpenOcd));
        assert_eq!(config.program, "app");
        assert_eq!(
            config.images(),
            [
                PathBuf::from("/p/build/app.elf"),
                PathBuf::from("/p/build/guest.elf")
            ]
        );
        assert_eq!(config.run_dir(), PathBuf::from("/p/.rvdbg"));
        assert_eq!(config.fdx_symbol, "APP_FDX");
        let openocd = config.openocd.unwrap();
        assert_eq!(openocd.search, [PathBuf::from("/p/scripts")]);
        assert_eq!((openocd.tcl_port, openocd.gdb_port), (7777, 4444));
        assert_eq!(openocd.gdb, "/opt/bin/arm-none-eabi-gdb");
        assert_eq!(openocd.gdb_target.as_deref(), Some("sr6p6.k0c0.core"));
        assert_eq!(openocd.memory_ap.as_deref(), Some("sr6p6.axi"));
        assert_eq!(openocd.otp, [(0x29F8_7000, 0x1000)]);
    }

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn image_variables_replace_the_images() {
        let config = parse_text(FULL)
            .unwrap()
            .with_environment(&env(&[
                ("ELF", "out/hypervisor"),
                ("EXTRA_ELF", "out/guest0.elf '/abs/guest 1.elf'"),
            ]))
            .unwrap();
        assert_eq!(config.elf, PathBuf::from("/p/out/hypervisor"));
        assert_eq!(
            config.extra_elf,
            [
                PathBuf::from("/p/out/guest0.elf"),
                PathBuf::from("/abs/guest 1.elf")
            ]
        );
        assert_eq!(config.images().len(), 3);
    }

    #[test]
    fn empty_extra_elf_means_no_extra_image_and_elf_stays() {
        let config = parse_text(FULL)
            .unwrap()
            .with_environment(&env(&[("EXTRA_ELF", "")]))
            .unwrap();
        assert_eq!(config.elf, PathBuf::from("/p/build/app.elf"));
        assert!(config.extra_elf.is_empty());
    }

    #[test]
    fn without_image_variables_the_file_decides() {
        let file = parse_text(FULL).unwrap();
        let config = file
            .clone()
            .with_environment(&env(&[("T32_RCL_PORT", "x")]))
            .unwrap();
        assert_eq!(config, file);
    }

    #[test]
    fn tracebridge_gets_trace32_toml_shape() {
        let config = parse_text(FULL).unwrap();
        let expected: Table = r#"
            [project]
            program = "app"
            elf = "build/app.elf"
            extra_elf = ["build/guest.elf"]
            [rtt]
            symbol = "_SEGGER_RTT"
            [clock]
            XOSC = "40MHz"
            [target]
            cpu = "SR6P6"
            [flash]
            args = []
            [awareness]
            script = "debug/setup.cmm"
            args = ["SPLIT"]
            [trace32]
            rcl_port = 20001
        "#
        .parse()
        .unwrap();
        assert_eq!(config.trace32, expected);
    }

    #[test]
    fn installed_awareness_fills_the_keys_rvdbg_toml_leaves_out() {
        let dir = tempfile::tempdir().unwrap();
        let installed = |file: &str| dir.path().join(file).to_string_lossy().into_owned();
        let awareness = |config: &Config| config.trace32.get("awareness").cloned();
        let minimal = "[project]\nelf = \"a.elf\"\n";
        let section = format!("{minimal}[trace32.awareness]\n");
        // Nothing installed: the section stays empty, no awareness.
        let config = parse_text(&section)
            .unwrap()
            .with_default_awareness(dir.path());
        assert_eq!(awareness(&config), Some(Value::Table(Table::new())));
        std::fs::write(dir.path().join("rustvisor-setup.cmm"), "").unwrap();
        std::fs::write(dir.path().join("rustvisor.men"), "").unwrap();
        std::fs::write(dir.path().join("rustvisor-cores.cmm"), "").unwrap();
        // Installed, but no section (commented out): no awareness.
        let config = parse_text(minimal)
            .unwrap()
            .with_default_awareness(dir.path());
        assert_eq!(awareness(&config), None);
        let config = parse_text(&section)
            .unwrap()
            .with_default_awareness(dir.path());
        let expected: Table = toml::toml! {
            script = (installed("rustvisor-setup.cmm"))
            menu = (installed("rustvisor.men"))
            after_go = (installed("rustvisor-cores.cmm"))
        };
        assert_eq!(awareness(&config), Some(Value::Table(expected)));
        // Set keys win; "" turns the default off.
        let config = parse_text(&format!(
            "{minimal}[trace32.awareness]\nscript = \"own.cmm\"\nmenu = \"\"\nafter_go = \"\"\nargs = [\"SPLIT\"]\n"
        ))
        .unwrap()
        .with_default_awareness(dir.path());
        let expected: Table =
            toml::toml! { script = "own.cmm" menu = "" after_go = "" args = ["SPLIT"] };
        assert_eq!(awareness(&config), Some(Value::Table(expected)));
    }

    #[test]
    fn defaults() {
        let config = parse_text(
            "[project]\nbackend = \"openocd\"\nprogram = \"p\"\nelf = \"a.elf\"\n[openocd]\nconfig = [\"x.cfg\"]\n",
        )
        .unwrap();
        assert_eq!(config.program, "p");
        assert_eq!(config.fdx_symbol, "RUSTVISOR_FDX");
        let openocd = config.openocd.unwrap();
        assert_eq!(openocd.executable, PathBuf::from("openocd-stellar"));
        assert_eq!((openocd.tcl_port, openocd.gdb_port), (6666, 3333));
        assert_eq!(
            (openocd.gdb.as_str(), openocd.timeout),
            ("arm-none-eabi-gdb", 600)
        );
        assert_eq!(openocd.memory_ap, None);
        assert_eq!(openocd.gdb_target, None);
        assert!(openocd.otp.is_empty());
        // TRACE32 without a [trace32] section: tracebridge's defaults.
        let config = parse_text("[project]\nbackend = \"trace32\"\nelf = \"a.elf\"\n").unwrap();
        assert_eq!(config.backend, Some(Backend::Trace32));
        assert!(config.openocd.is_none());
        // Without project.backend the probe decides.
        let config = parse_text("[project]\nelf = \"a.elf\"\n").unwrap();
        assert_eq!(config.backend, None);
    }

    #[test]
    fn errors_name_the_key() {
        let error = |text: &str| parse_text(text).unwrap_err();
        assert_eq!(
            error("[target]\n"),
            "unknown section [target] (expected [project], [clock], [rtt], [fdx], [trace32], [openocd])"
        );
        assert_eq!(error("[openocd]\n"), "[project] is missing");
        assert_eq!(
            error("[project]\nbackend = \"jlink\"\nelf = \"a\""),
            "project.backend \"jlink\" must be \"openocd\" or \"trace32\""
        );
        assert_eq!(
            error("[project]\nbackend = \"openocd\"\nelf = \"a\""),
            "project.backend is \"openocd\" but there is no [openocd] section"
        );
        let openocd = |rest: &str| {
            error(&format!(
                "[project]\nbackend = \"openocd\"\nelf = \"a\"\n[openocd]\nconfig = [\"c\"]\n{rest}"
            ))
        };
        assert_eq!(
            openocd("tcl_port = 70000"),
            "openocd.tcl_port must be a port number"
        );
        assert_eq!(
            openocd("gdb_port = 6666"),
            "openocd.tcl_port and openocd.gdb_port must be different"
        );
        let shape = "openocd.otp must be an array of { start = <address>, size = <bytes> }";
        assert_eq!(openocd("otp = 1"), shape);
        assert_eq!(openocd("otp = [{ start = 1 }]"), shape);
        assert_eq!(openocd("otp = [{ start = 1, size = 0 }]"), shape);
        let trace32 = |rest: &str| {
            error(&format!(
                "[project]\nbackend = \"trace32\"\nelf = \"a\"\n{rest}"
            ))
        };
        assert!(
            trace32("[trace32]\nrcl = 1").starts_with("unknown key trace32.rcl (expected sys,")
        );
        assert!(
            trace32("[trace32.target]\ncpus = \"x\"")
                .starts_with("unknown key trace32.target.cpus (expected cpu,")
        );
        assert_eq!(
            trace32("[trace32]\ntarget = 1"),
            "[trace32.target] must be a table"
        );
        assert!(trace32("[rtt]\nsym = 1").starts_with("unknown key rtt.sym"));
        assert_eq!(
            trace32("[fdx]\nlink = \"L\""),
            "unknown key fdx.link (expected symbol)"
        );
        assert_eq!(trace32("[fdx]\nsymbol = 1"), "fdx.symbol must be a string");
        assert!(
            error("[project]\nbackend = \"openocd\"\nelf = \"a\"\ntypo = 1")
                .starts_with("unknown key project.typo")
        );
    }

    #[test]
    fn the_file_is_found_upwards() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a/b");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(dir.path().join(FILE_NAME), "").unwrap();
        assert_eq!(find(None, &nested).unwrap(), dir.path().join(FILE_NAME));
        assert_eq!(
            find(Some(Path::new("x.toml")), &nested).unwrap(),
            nested.join("x.toml")
        );
        let empty = tempfile::tempdir().unwrap();
        assert!(
            find(None, empty.path())
                .unwrap_err()
                .starts_with("no rvdbg.toml found")
        );
    }

    #[test]
    fn image_discovery_finds_board_tests_under_target_and_resolves_short_names() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let case_a = root.join("target/board-tests/build/latency/inject-five");
        let case_b = root.join("target/board-tests/build/smoke/ipc-poll");
        let cargo_build = root.join("target/release/build/foo-1234/out");
        for path in [&case_a, &case_b, &cargo_build] {
            std::fs::create_dir_all(path).unwrap();
        }
        for name in ["hypervisor", "guest0.elf"] {
            std::fs::write(case_a.join(name), b"\x7FELF").unwrap();
            std::fs::write(case_b.join(name), b"\x7FELF").unwrap();
        }
        // Cargo's release/build/... should be pruned even if it contains an ELF.
        std::fs::write(cargo_build.join("hypervisor"), b"\x7FELF").unwrap();

        let found = discover_image_dirs(root, root);
        let dirs: Vec<&Path> = found.iter().map(|d| d.dir.as_path()).collect();
        assert!(dirs.contains(&case_a.as_path()), "{dirs:?}");
        assert!(dirs.contains(&case_b.as_path()), "{dirs:?}");
        assert!(!dirs.contains(&cargo_build.as_path()), "{dirs:?}");

        assert_eq!(
            resolve_images_dir(Path::new("inject-five"), root, root).unwrap(),
            case_a
        );
        assert_eq!(
            resolve_images_dir(Path::new("smoke/ipc-poll"), root, root).unwrap(),
            case_b
        );
        assert!(resolve_images_dir(Path::new("latest"), root, root).is_ok());

        // Ambiguous substring reports candidates.
        let err = resolve_images_dir(Path::new("board-tests"), root, root).unwrap_err();
        assert!(err.contains("multiple image directories"), "{err}");
    }

    #[test]
    fn zero_config_and_bundle_discovery_cover_deployments_and_prune_run_archives() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // Built-in zero-config defaults work without an rvdbg.toml on disk.
        let cfg = load_or_default(None, root).unwrap();
        assert!(!cfg.has_file);
        assert_eq!(cfg.images_from, ImagesFrom::Default);
        assert!(cfg.openocd.is_some());

        // Set up two deployment*.toml variants in examples/minimal (Rust + C Guest).
        let ex = root.join("examples/minimal");
        let rust_rel = ex.join("target/thumbv8r-none-eabihf/release");
        let c_dir = ex.join("guests/hello-c/build");
        let r_guest_dir = ex.join("guests/hello-rust");
        std::fs::create_dir_all(&rust_rel).unwrap();
        std::fs::create_dir_all(&c_dir).unwrap();
        std::fs::create_dir_all(&r_guest_dir).unwrap();
        std::fs::write(ex.join("Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(rust_rel.join("hypervisor"), b"\x7FELF").unwrap();
        std::fs::write(rust_rel.join("hello-rust"), b"\x7FELF").unwrap();
        std::fs::write(c_dir.join("hello-c.elf"), b"\x7FELF").unwrap();
        std::fs::write(
            r_guest_dir.join("guest.toml"),
            "[guest]\nname = \"hello-rust\"\n",
        )
        .unwrap();
        std::fs::write(
            ex.join("guests/hello-c/guest.toml"),
            "[guest]\nname = \"hello-c\"\n",
        )
        .unwrap();
        std::fs::write(
            ex.join("deployment.toml"),
            "[deployment]\nname = \"minimal\"\nguests = [\"guests/hello-rust/guest.toml\"]\n",
        )
        .unwrap();
        std::fs::write(
            ex.join("deployment.hello-c.toml"),
            "[deployment]\nname = \"minimal-c\"\nguests = [\"guests/hello-c/guest.toml\"]\n",
        )
        .unwrap();

        // Active build dir vs historical timestamped run archive.
        let active_can = root.join("target/can-gw/images-9-wire");
        let run_snap = root.join("target/board-tests/run/20261214T110028.354Z-87532/01-case");
        std::fs::create_dir_all(&active_can).unwrap();
        std::fs::create_dir_all(&run_snap).unwrap();
        for d in [&active_can, &run_snap] {
            std::fs::write(d.join("hypervisor"), b"\x7FELF").unwrap();
            std::fs::write(d.join("guest0.elf"), b"\x7FELF").unwrap();
        }

        let found = discover_bundles(root, root, false);
        let ids: Vec<&str> = found.iter().map(|b| b.id.as_str()).collect();
        assert!(ids.contains(&"minimal"), "{ids:?}");
        assert!(ids.contains(&"minimal-c"), "{ids:?}");
        assert!(ids.contains(&"can-gw/images-9-wire"), "{ids:?}");
        assert!(
            !found.iter().any(|b| b.kind == BundleKind::Run),
            "run archives should be excluded by default: {ids:?}"
        );

        let with_runs = discover_bundles(root, root, true);
        assert!(with_runs.iter().any(|b| b.kind == BundleKind::Run));

        let min_c = resolve_bundle(Path::new("minimal-c"), root, root).unwrap();
        assert_eq!(min_c.extra_elf, vec![c_dir.join("hello-c.elf")]);
        assert!(min_c.is_ready());

        let wire = resolve_bundle(Path::new("9-wire"), root, root).unwrap();
        assert_eq!(wire.id, "can-gw/images-9-wire");
    }

    #[test]
    fn deep_build_tree_discovers_standalone_elfs_and_ignores_relocatable_objects() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let deep = root.join("build/sr6p6/sr6px_evbc8000p_b/cluster0/core0/bare/Debug");
        let obj_dir = deep.join("src");
        std::fs::create_dir_all(&obj_dir).unwrap();

        // Real-sized minimal ELF headers: ET_EXEC (2) vs ET_REL (1).
        let mut exec_hdr = [0u8; 20];
        exec_hdr[0..4].copy_from_slice(b"\x7FELF");
        exec_hdr[5] = 1; // little-endian
        exec_hdr[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        let mut rel_hdr = exec_hdr;
        rel_hdr[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL

        std::fs::write(deep.join("sr6_freertos.elf"), exec_hdr).unwrap();
        std::fs::write(deep.join("sr6_freertos_alt.elf"), exec_hdr).unwrap();
        std::fs::write(obj_dir.join("main.o"), rel_hdr).unwrap();
        std::fs::write(obj_dir.join("reloc_no_ext"), rel_hdr).unwrap();

        let found = discover_bundles(root, root, false);
        let ids: Vec<&str> = found.iter().map(|b| b.id.as_str()).collect();
        assert!(ids.contains(&"sr6_freertos"), "{ids:?}");
        assert!(ids.contains(&"sr6_freertos_alt"), "{ids:?}");
        assert!(
            !ids.iter()
                .any(|id| id.contains("main") || id.contains("reloc")),
            "{ids:?}"
        );

        let resolved = resolve_bundle(Path::new("sr6_freertos"), root, root).unwrap();
        assert_eq!(resolved.elf, deep.join("sr6_freertos.elf"));
    }
}
