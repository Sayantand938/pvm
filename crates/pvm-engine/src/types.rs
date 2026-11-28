//! Data shapes exchanged with interfaces.
//!
//! These types are the contract for the Tauri commands and the C ABI, so they
//! serialize as camelCase and carry no behaviour beyond construction.

use pvm_core::vault::Entry;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Everything an interface needs to draw the start screen.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub profiles_enabled: bool,
    pub account_id: Option<String>,
    pub account_identifier: Option<String>,
    pub vault_path: String,
    pub vault_name: String,
    pub exists: bool,
    pub size: Option<u64>,
    pub mode: Option<String>,
    pub modified: Option<i64>,
    pub kdf: Option<String>,
    pub format: Option<u8>,
    pub unlocked: bool,
    pub entry_count: Option<usize>,
    pub version: String,
}

/// One account as stored in `accounts.json` (snake_case on disk).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AccountRecord {
    pub id: String,
    pub identifier: String,
    pub vault: String,
    pub created_at: i64,
    pub last_used_at: i64,
}

/// The account list persisted next to the vaults.
#[derive(Serialize, Deserialize, Debug)]
pub struct Registry {
    pub version: u32,
    pub accounts: Vec<AccountRecord>,
}

impl Registry {
    pub fn empty() -> Self {
        Self {
            version: 1,
            accounts: Vec::new(),
        }
    }
}

/// One account as shown in the account picker.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    pub id: String,
    pub identifier: String,
    pub vault_path: String,
    pub exists: bool,
    pub size: Option<u64>,
    pub created_at: i64,
    pub last_used_at: i64,
}

/// A row in the entry list; never carries a password.
#[derive(Serialize, Zeroize, ZeroizeOnDrop, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EntrySummary {
    pub name: String,
    pub username: Option<String>,
    pub url: Option<String>,
    pub has_totp: bool,
    pub has_password: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One decrypted entry, for the editor.
#[derive(Serialize, Zeroize, ZeroizeOnDrop, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EntryDto {
    pub name: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    pub totp: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl EntryDto {
    pub fn new(name: String, entry: &Entry) -> Self {
        Self {
            name,
            username: entry.username.clone(),
            password: entry.password.clone(),
            url: entry.url.clone(),
            notes: entry.notes.clone(),
            totp: entry.totp.clone(),
            created_at: entry.created_at,
            updated_at: entry.updated_at,
        }
    }
}

/// A create-or-update request from an editor.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EntryInput {
    pub original_name: Option<String>,
    pub name: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    pub totp: Option<String>,
}

/// Password generator options.
#[derive(Deserialize, Serialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct GenerateOptions {
    pub length: usize,
    pub symbols: bool,
    pub avoid_ambiguous: bool,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            length: 24,
            symbols: true,
            avoid_ambiguous: false,
        }
    }
}

/// A freshly generated password and its estimated strength.
#[derive(Serialize, Zeroize, ZeroizeOnDrop, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedPassword {
    pub password: String,
    pub entropy_bits: f64,
}

/// A live TOTP code.
#[derive(Serialize, Zeroize, ZeroizeOnDrop, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TotpCode {
    pub code: String,
    pub remaining: u64,
    pub period: u64,
    pub digits: u32,
}

/// How long a copied value will stay on the clipboard.
#[derive(Serialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    pub seconds: u64,
}
