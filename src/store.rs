//! Filesystem access: atomic writes, permissions, advisory locking.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Error, Result};

/// Held for the lifetime of a command so concurrent `pvm` processes serialize.
pub struct VaultLock {
    _file: File,
}

/// Follow a symlink so writes land in the target file rather than replacing
/// the link itself. Missing paths are returned unchanged.
fn existing_target(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Take a shared (read) or exclusive (write) lock next to the vault file.
pub fn lock(path: &Path, exclusive: bool) -> Result<VaultLock> {
    let path = &existing_target(path);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure_dir(parent)?;
    }

    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".lock");

    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(Path::new(&lock_path))
        .map_err(|err| Error::run(format!("could not open lock file: {err}")))?;

    let result = if exclusive {
        file.lock()
    } else {
        file.lock_shared()
    };
    result.map_err(|err| Error::run(format!("could not lock vault: {err}")))?;

    Ok(VaultLock { _file: file })
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            Error::run(format!(
                "no vault at {} — run 'pvm init' first",
                path.display()
            ))
        } else {
            Error::Io(err)
        }
    })
}

/// Write `data` to a temporary file, fsync it, then rename over the target.
///
/// A crash at any point leaves either the old or the new vault, never a torn
/// file. The temporary file is created `0600` before any secret is written.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let path = &existing_target(path);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() {
        ensure_dir(parent)?;
    }

    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "vault".into());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let temp = parent.join(format!(".{file_name}.tmp.{}.{nanos}", std::process::id()));

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options.open(&temp)?;
    let written = file.write_all(data).and_then(|()| file.sync_all());
    drop(file);

    if let Err(err) = written {
        let _ = fs::remove_file(&temp);
        return Err(Error::Io(err));
    }

    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(Error::Io(err));
    }

    #[cfg(unix)]
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }

    Ok(())
}

fn ensure_dir(path: &Path) -> Result<()> {
    if path.exists() {
        return Ok(());
    }

    // Create each missing component itself so intermediate directories are not
    // left group/world-writable under a permissive umask.
    let mut missing = Vec::new();
    let mut current = path.to_path_buf();
    while !current.exists() {
        missing.push(current.clone());
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => current = parent.to_path_buf(),
            _ => break,
        }
    }

    for directory in missing.iter().rev() {
        match fs::create_dir(directory) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(Error::Io(err)),
        }
    }
    Ok(())
}

/// Warn on stderr if the vault is readable by other users.
pub fn warn_if_permissive(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::metadata(path) {
            let mode = metadata.permissions().mode() & 0o777;
            if mode & 0o077 != 0 {
                eprintln!(
                    "pvm: warning: {} is accessible by other users (mode {:04o}); run: chmod 600 {}",
                    path.display(),
                    mode,
                    path.display()
                );
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(unix)]
pub fn mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
pub fn mode(_path: &Path) -> Option<u32> {
    None
}
