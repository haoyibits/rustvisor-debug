//! `rvdbg init`: write an explicit `rvdbg.toml` for custom overrides on SR6P6.

use std::path::{Path, PathBuf};

use crate::config::{self, FILE_NAME};

/// The text of `rvdbg.toml`.
pub fn render() -> String {
    config::default_toml()
}

/// Write `rvdbg.toml` into `directory`; never overwrites.
pub fn init(directory: &Path) -> Result<PathBuf, String> {
    let path = directory.join(FILE_NAME);
    if path.exists() {
        return Err(format!(
            "{} already exists; edit it, or remove it to start over",
            path.display()
        ));
    }
    let text = render();
    // What is written must load.
    config::parse(&text, &path, directory).map_err(|error| {
        format!("internal error: the generated {FILE_NAME} is invalid: {error}")
    })?;
    std::fs::write(&path, text)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_load_for_both_backends() {
        {
            let text = render();
            let config = config::parse(&text, Path::new("/p/rvdbg.toml"), Path::new("/p")).unwrap();
            assert_eq!(config.backend, None);
            assert_eq!(config.program, "boot_diagnostic");
            assert_eq!(config.extra_elf.len(), 1);
            let openocd = config.openocd.unwrap();
            assert_eq!(openocd.otp, [(0x29F8_7000, 0x1000)]);
            assert_eq!(openocd.memory_ap.as_deref(), Some("sr6p6.axi"));
            assert_eq!(openocd.gdb_target.as_deref(), Some("sr6p6.k0c0.core"));
            assert_eq!(config.trace32["target"]["cpu"].as_str(), Some("SR6P6"));
            assert_eq!(config.trace32["clock"]["XOSC"].as_str(), Some("40MHz"));
            assert_eq!(
                config.trace32["awareness"]["args"].as_array().map(Vec::len),
                Some(0)
            );
        }
    }

    #[test]
    fn init_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = init(dir.path()).unwrap();
        assert!(path.is_file());
        let error = init(dir.path()).unwrap_err();
        assert!(error.contains("already exists"), "{error}");
    }
}
