//! Vault path resolution shared by the CLI and the GUI.

use std::path::{Path, PathBuf};

/// The per-user pvm directory (`$XDG_DATA_HOME/pvm`).
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("pvm")
}

/// Resolve the vault path from an explicit argument, `PVM_VAULT`, or the XDG
/// data directory.
pub fn vault_path(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return expand_tilde(path);
    }
    if let Some(path) = std::env::var_os("PVM_VAULT") {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() {
            return expand_tilde(&path);
        }
    }

    data_dir().join("vault.pvm")
}

/// Expand a leading `~/` using `HOME`.
pub fn expand_tilde(path: &Path) -> PathBuf {
    if let Some(text) = path.to_str()
        && let Some(rest) = text.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    path.to_path_buf()
}
