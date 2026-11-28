//! Transactional vault access for stateless interfaces.
//!
//! A graphical app unlocks once and keeps the vault in memory (see
//! [`crate::Engine`]). A command-line tool instead runs, reads, mutates and
//! exits, so it needs the read-modify-write to happen under one lock. Both paths
//! go through this crate, so the lock, the seal and the write are only
//! implemented once.
//!
//! ```no_run
//! use pvm_engine::VaultService;
//!
//! let service = VaultService::new();
//! service.write(std::path::Path::new("vault.pvm"), "password", |vault| {
//!     println!("{} entries", vault.entries.len());
//!     Ok(())
//! })?;
//! # Ok::<(), pvm_engine::Error>(())
//! ```

use std::path::Path;

use pvm_core::store::{self, VaultLock};
use pvm_core::vault::{Vault, VaultFile};

use crate::error::{Error, Result};

#[derive(Debug, Default, Clone, Copy)]
pub struct VaultService;

impl VaultService {
    pub fn new() -> Self {
        Self
    }

    /// Run `action` against a read-only vault under a shared lock.
    pub fn read<T>(
        &self,
        path: &Path,
        password: &str,
        action: impl FnOnce(&Vault) -> Result<T>,
    ) -> Result<T> {
        let (_lock, file) = self.open(path, password, false)?;
        action(&file.vault)
    }

    /// Run `action` against the decrypted vault and write the result back, all
    /// under one exclusive lock. A failing action leaves the file untouched.
    pub fn write<T>(
        &self,
        path: &Path,
        password: &str,
        action: impl FnOnce(&mut Vault) -> Result<T>,
    ) -> Result<T> {
        self.rewrite(path, password, |file| action(&mut file.vault))
    }

    /// Like [`write`](Self::write), but with the whole [`VaultFile`] so callers
    /// can rotate the key as well as edit entries.
    pub fn rewrite<T>(
        &self,
        path: &Path,
        password: &str,
        action: impl FnOnce(&mut VaultFile) -> Result<T>,
    ) -> Result<T> {
        let (lock, mut file) = self.open(path, password, true)?;
        let result = action(&mut file)?;
        let bytes = file.seal()?;
        store::write_atomic(path, &bytes)?;
        drop(lock);
        Ok(result)
    }

    /// Create a new empty vault. Refuses to overwrite anything.
    pub fn create(&self, path: &Path, password: &str) -> Result<()> {
        let lock = store::lock(path, true)?;
        if path.exists() {
            return Err(Error::conflict(format!(
                "a vault already exists at {}",
                path.display()
            )));
        }
        let mut file = VaultFile::create(password)?;
        let bytes = file.seal()?;
        store::write_atomic(path, &bytes)?;
        drop(lock);
        Ok(())
    }

    /// The KDF parameters and format version, readable without the password.
    pub fn inspect(&self, path: &Path) -> Result<pvm_core::vault::VaultMeta> {
        let _lock = store::lock(path, false)?;
        let bytes = store::read(path)?;
        Ok(pvm_core::vault::inspect(&bytes)?)
    }

    fn open(&self, path: &Path, password: &str, exclusive: bool) -> Result<(VaultLock, VaultFile)> {
        let lock = store::lock(path, exclusive)?;
        let bytes = store::read(path)?;
        let file = VaultFile::open(&bytes, password).map_err(|error| match error {
            pvm_core::error::Error::Auth(_) => {
                Error::auth("wrong master password or corrupted vault file")
            }
            other => Error::Core(other),
        })?;
        Ok((lock, file))
    }
}
