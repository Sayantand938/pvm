//! An unlocked vault and the guard that notices a concurrent replacement.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pvm_core::store;
use pvm_core::vault::VaultFile;

use crate::error::{Error, Result};

pub struct Session {
    pub account_id: Option<String>,
    pub identifier: Option<String>,
    pub path: PathBuf,
    pub file: VaultFile,
    pub fingerprint: Fingerprint,
}

/// Enough metadata to notice that another process replaced the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

impl Fingerprint {
    pub fn of(path: &Path) -> Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

impl Session {
    /// Reject a write when the file was replaced under us by another process.
    pub fn check_unchanged(&self) -> Result<()> {
        if Fingerprint::of(&self.path)? != self.fingerprint {
            return Err(Error::Changed);
        }
        Ok(())
    }

    /// Seal the in-memory vault and write it atomically.
    pub fn save(&mut self) -> Result<()> {
        let bytes = self.file.seal()?;
        store::write_atomic(&self.path, &bytes)?;
        self.fingerprint = Fingerprint::of(&self.path)?;
        Ok(())
    }
}
