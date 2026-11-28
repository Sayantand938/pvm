//! Mutations shared by every interface.
//!
//! The rules are small but they are the ones that must never diverge: duplicate
//! detection, rename-as-move, and the "did you mean" resolution error.

use pvm_core::util;
use pvm_core::vault::{Entry, Vault};

use crate::error::{Error, Result};
use crate::validate::normalize_name;

/// Insert a brand-new entry, rejecting an existing name.
pub fn insert(vault: &mut Vault, name: &str, entry: Entry) -> Result<()> {
    let name = normalize_name(name)?;
    if vault.entries.contains_key(&name) {
        return Err(Error::conflict(format!(
            "an entry named '{name}' already exists"
        )));
    }
    vault.entries.insert(name, entry);
    Ok(())
}

/// Replace `key` with `entry`, renaming it to `name` when they differ.
///
/// Renaming onto a taken name is a conflict and leaves the vault untouched.
pub fn replace(vault: &mut Vault, key: &str, name: &str, entry: Entry) -> Result<()> {
    let name = normalize_name(name)?;
    if name != key && vault.entries.contains_key(&name) {
        return Err(Error::conflict(format!(
            "an entry named '{name}' already exists"
        )));
    }
    vault.entries.remove(key);
    vault.entries.insert(name, entry);
    Ok(())
}

/// Remove an entry selected by a (possibly abbreviated) name.
pub fn remove(vault: &mut Vault, query: &str) -> Result<String> {
    let key = util::resolve(&vault.entries, query)?;
    vault.entries.remove(&key);
    Ok(key)
}

/// A new entry with no timestamps filled in yet.
pub fn new_entry(
    username: Option<String>,
    password: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    totp: Option<String>,
) -> Entry {
    let now = util::now();
    Entry {
        username,
        password,
        url,
        notes,
        totp,
        created_at: now,
        updated_at: now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        new_entry(None, Some("pw".into()), None, None, None)
    }

    fn vault() -> Vault {
        let mut vault = Vault::new();
        vault.entries.insert("a".into(), entry());
        vault.entries.insert("b".into(), entry());
        vault
    }

    #[test]
    fn insert_rejects_duplicates() {
        let mut vault = vault();
        assert!(insert(&mut vault, "a", entry()).is_err());
        insert(&mut vault, "c", entry()).unwrap();
        assert_eq!(vault.entries.len(), 3);
    }

    #[test]
    fn replace_moves_the_entry() {
        let mut vault = vault();
        replace(&mut vault, "a", "c", entry()).unwrap();
        assert!(!vault.entries.contains_key("a"));
        assert!(vault.entries.contains_key("c"));

        assert!(replace(&mut vault, "c", "b", entry()).is_err());
        assert!(vault.entries.contains_key("c"));
        assert!(vault.entries.contains_key("b"));
    }

    #[test]
    fn remove_resolves_abbreviations() {
        let mut vault = vault();
        assert_eq!(remove(&mut vault, "b").unwrap(), "b");
        assert!(vault.entries.contains_key("a"));
        assert!(remove(&mut vault, "zzz").is_err());
    }
}
