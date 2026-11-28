//! The account list (`accounts.json`) that sits next to the vaults.
//!
//! Accounts are a UI concept — the CLI always targets one vault path — but they
//! are still business logic: which vault belongs to which person, when it was
//! last used, and the one-time migration of a pre-accounts `vault.pvm`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use pvm_core::store::{self, VaultLock};
use pvm_core::util;

use crate::error::{Error, Result};
use crate::types::{AccountRecord, AccountSummary, Registry};

pub fn summary(record: &AccountRecord) -> AccountSummary {
    let path = PathBuf::from(&record.vault);
    let exists = path.is_file();
    let size = if exists {
        fs::metadata(&path).ok().map(|meta| meta.len())
    } else {
        None
    };

    AccountSummary {
        id: record.id.clone(),
        identifier: record.identifier.clone(),
        vault_path: record.vault.clone(),
        exists,
        size,
        created_at: record.created_at,
        last_used_at: record.last_used_at,
    }
}

pub fn write(registry_path: &Path, registry: &Registry) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(registry)?;
    store::write_atomic(registry_path, &bytes)?;
    Ok(())
}

/// Open (and migrate, if this is the first run) the account list. The returned
/// lock is held until it is dropped, so callers that mutate the list are
/// serialized with other pvm processes.
pub fn open(registry_path: &Path, base_dir: &Path) -> Result<(VaultLock, Registry)> {
    let lock = store::lock(registry_path, true)?;

    if registry_path.exists() {
        let bytes = store::read(registry_path)?;
        let registry: Registry = serde_json::from_slice(&bytes)
            .map_err(|error| Error::other(format!("the account list is corrupt: {error}")))?;
        if registry.version != 1 {
            return Err(Error::other(format!(
                "this build does not understand account list version {}",
                registry.version
            )));
        }
        return Ok((lock, registry));
    }

    let mut registry = Registry::empty();

    // Existing single-file users keep their vault; register it as one profile
    // without moving or rewriting the file.
    let legacy = base_dir.join("vault.pvm");
    if legacy.is_file() {
        let path = fs::canonicalize(&legacy).unwrap_or(legacy);
        let timestamp = modified_secs(&path);
        registry.accounts.push(AccountRecord {
            id: "default".into(),
            identifier: "Local vault".into(),
            vault: path.display().to_string(),
            created_at: timestamp,
            last_used_at: timestamp,
        });
        write(registry_path, &registry)?;
    }

    Ok((lock, registry))
}

pub fn new_account_id(registry: &Registry) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut suffix = 0u32;
    loop {
        let id = format!("{nanos:x}-{suffix:x}");
        if !registry.accounts.iter().any(|account| account.id == id) {
            return id;
        }
        suffix = suffix.wrapping_add(1);
    }
}

pub fn new_account_vault(base_dir: &Path, id: &str) -> PathBuf {
    base_dir.join("accounts").join(id).join("vault.pvm")
}

/// Best-effort "last used" update. A failure here must not block unlocking.
pub fn touch(registry_path: &Path, base_dir: &Path, id: &str) {
    let Ok((_lock, mut registry)) = open(registry_path, base_dir) else {
        return;
    };
    if let Some(record) = registry
        .accounts
        .iter_mut()
        .find(|account| account.id == id)
    {
        record.last_used_at = util::now();
        let _ = write(registry_path, &registry);
    }
}

fn modified_secs(path: &Path) -> i64 {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_else(util::now)
}
