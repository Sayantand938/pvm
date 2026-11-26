//! Tauri backend for pvm.
//!
//! The GUI never touches the file format directly: every operation goes through
//! the `pvm` library, so the desktop app and the CLI share one implementation of
//! the encryption, atomic writes and locking.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::State;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use pvm::clipboard;
use pvm::error::{Error, Result};
use pvm::generator;
use pvm::paths;
use pvm::store;
use pvm::totp;
use pvm::util;
use pvm::vault::{self, Entry, VaultFile};

type CmdResult<T> = std::result::Result<T, String>;

fn fail(error: Error) -> String {
    error.to_string()
}

// ---------------------------------------------------------------- app state

struct Session {
    account_id: Option<String>,
    identifier: Option<String>,
    path: PathBuf,
    file: VaultFile,
    fingerprint: Fingerprint,
}

/// Enough metadata to notice that another process replaced the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

struct AppState {
    base_dir: PathBuf,
    registry_path: PathBuf,
    explicit_vault: Option<PathBuf>,
    session: Mutex<Option<Session>>,
}

impl AppState {
    fn new() -> Self {
        let base_dir = paths::data_dir();
        let explicit_vault = std::env::var_os("PVM_VAULT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .map(|path| paths::expand_tilde(&path));

        Self {
            registry_path: base_dir.join("accounts.json"),
            base_dir,
            explicit_vault,
            session: Mutex::new(None),
        }
    }

    fn profiles_enabled(&self) -> bool {
        self.explicit_vault.is_none()
    }
}

fn session_guard(state: &AppState) -> CmdResult<MutexGuard<'_, Option<Session>>> {
    state
        .session
        .lock()
        .map_err(|_| "The vault session is unavailable. Restart pvm.".to_string())
}

fn fingerprint(path: &Path) -> Result<Fingerprint> {
    let metadata = fs::metadata(path)?;
    Ok(Fingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

fn changed_on_disk() -> String {
    "The vault file changed on disk. Lock and unlock to reload it.".to_string()
}

// ---------------------------------------------------------------- data shapes

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    profiles_enabled: bool,
    account_id: Option<String>,
    account_identifier: Option<String>,
    vault_path: String,
    vault_name: String,
    exists: bool,
    size: Option<u64>,
    mode: Option<String>,
    modified: Option<i64>,
    kdf: Option<String>,
    format: Option<u8>,
    unlocked: bool,
    entry_count: Option<usize>,
    version: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct AccountRecord {
    id: String,
    identifier: String,
    vault: String,
    created_at: i64,
    last_used_at: i64,
}

#[derive(Serialize, Deserialize)]
struct Registry {
    version: u32,
    accounts: Vec<AccountRecord>,
}

impl Registry {
    fn empty() -> Self {
        Self {
            version: 1,
            accounts: Vec::new(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountSummary {
    id: String,
    identifier: String,
    vault_path: String,
    exists: bool,
    size: Option<u64>,
    created_at: i64,
    last_used_at: i64,
}

#[derive(Serialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct EntrySummary {
    name: String,
    username: Option<String>,
    url: Option<String>,
    has_totp: bool,
    has_password: bool,
    updated_at: i64,
}

#[derive(Serialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct EntryDto {
    name: String,
    username: Option<String>,
    password: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    totp: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl EntryDto {
    fn new(name: String, entry: &Entry) -> Self {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntryInput {
    original_name: Option<String>,
    name: String,
    username: Option<String>,
    password: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    totp: Option<String>,
}

#[derive(Serialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct GeneratedPassword {
    password: String,
    entropy_bits: f64,
}

#[derive(Serialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct TotpCode {
    code: String,
    remaining: u64,
    period: u64,
    digits: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyResult {
    seconds: u64,
}

// ---------------------------------------------------------------- helpers

fn normalize_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(Error::usage("Entry name can't be empty."));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::usage("Entry name can't contain control characters."));
    }
    if name.chars().count() > 200 {
        return Err(Error::usage("Entry name is too long (max 200 characters)."));
    }
    Ok(name.to_string())
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn normalize_identifier(raw: &str) -> Result<String> {
    let identifier = raw.trim();
    if identifier.is_empty() {
        return Err(Error::usage("Enter an email address or username."));
    }
    if identifier.chars().any(char::is_control) {
        return Err(Error::usage(
            "An account name can't contain control characters.",
        ));
    }
    if identifier.chars().count() > 200 {
        return Err(Error::usage(
            "Account name is too long (max 200 characters).",
        ));
    }
    Ok(identifier.to_string())
}

fn modified_secs(path: &Path) -> i64 {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_else(util::now)
}

fn account_summary(record: &AccountRecord) -> AccountSummary {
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

fn write_registry(state: &AppState, registry: &Registry) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(registry)?;
    store::write_atomic(&state.registry_path, &bytes)
}

/// Open (and migrate, if this is the first run) the account list. The returned
/// lock is held until it is dropped, so callers that mutate the list are
/// serialized with other pvm processes.
fn open_registry(state: &AppState) -> CmdResult<(store::VaultLock, Registry)> {
    if !state.profiles_enabled() {
        return Err("Account profiles are disabled because PVM_VAULT is set.".into());
    }

    let lock = store::lock(&state.registry_path, true).map_err(fail)?;

    if state.registry_path.exists() {
        let bytes = store::read(&state.registry_path).map_err(fail)?;
        let registry: Registry = serde_json::from_slice(&bytes)
            .map_err(|error| format!("The account list is corrupt: {error}"))?;
        if registry.version != 1 {
            return Err(format!(
                "This build does not understand account list version {}.",
                registry.version
            ));
        }
        return Ok((lock, registry));
    }

    let mut registry = Registry::empty();

    // Existing single-file users keep their vault; register it as one profile
    // without moving or rewriting the file.
    let legacy = state.base_dir.join("vault.pvm");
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
        write_registry(state, &registry).map_err(fail)?;
    }

    Ok((lock, registry))
}

fn new_account_id(registry: &Registry) -> String {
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

fn new_account_vault(state: &AppState, id: &str) -> PathBuf {
    state.base_dir.join("accounts").join(id).join("vault.pvm")
}

/// Best-effort "last used" update. A failure here must not block unlocking.
fn touch_account(state: &AppState, id: &str) {
    let Ok((_lock, mut registry)) = open_registry(state) else {
        return;
    };
    if let Some(record) = registry
        .accounts
        .iter_mut()
        .find(|account| account.id == id)
    {
        record.last_used_at = util::now();
        let _ = write_registry(state, &registry);
    }
}

fn summaries(file: &VaultFile) -> Vec<EntrySummary> {
    file.vault
        .entries
        .iter()
        .map(|(name, entry)| EntrySummary {
            name: name.clone(),
            username: entry.username.clone(),
            url: entry.url.clone(),
            has_totp: entry.totp.is_some(),
            has_password: entry.password.is_some(),
            updated_at: entry.updated_at,
        })
        .collect()
}

fn build_info(state: &AppState, requested: Option<&str>) -> CmdResult<AppInfo> {
    let profiles_enabled = state.profiles_enabled();
    let (session_path, session_account, session_identifier, session_entries) = {
        let guard = session_guard(state)?;
        match guard.as_ref() {
            Some(session) => (
                Some(session.path.clone()),
                session.account_id.clone(),
                session.identifier.clone(),
                Some(session.file.vault.entries.len()),
            ),
            None => (None, None, None, None),
        }
    };
    let unlocked = session_path.is_some();

    let (path, account_id, account_identifier) = if let Some(path) = session_path {
        (path, session_account, session_identifier)
    } else if profiles_enabled {
        let (_lock, registry) = open_registry(state)?;
        let record = match requested {
            Some(id) => registry.accounts.iter().find(|account| account.id == id),
            None => registry
                .accounts
                .iter()
                .max_by_key(|account| account.last_used_at),
        };

        match record {
            Some(record) => (
                PathBuf::from(&record.vault),
                Some(record.id.clone()),
                Some(record.identifier.clone()),
            ),
            None if requested.is_some() => return Err("That account no longer exists.".into()),
            None => (state.base_dir.join("vault.pvm"), None, None),
        }
    } else {
        (
            state
                .explicit_vault
                .clone()
                .unwrap_or_else(|| state.base_dir.join("vault.pvm")),
            None,
            None,
        )
    };

    let exists = path.is_file();
    let metadata = fs::metadata(&path).ok();
    let size = metadata.as_ref().map(|meta| meta.len());
    let mode = store::mode(&path).map(|mode| format!("{mode:04o}"));
    let modified = metadata
        .as_ref()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64);

    let (kdf, format) = if exists {
        match fs::read(&path)
            .map_err(Error::from)
            .and_then(|bytes| vault::inspect(&bytes))
        {
            Ok(meta) => (Some(meta.kdf.describe()), Some(meta.format_version)),
            Err(_) => (None, None),
        }
    } else {
        (None, None)
    };

    Ok(AppInfo {
        profiles_enabled,
        account_id,
        account_identifier,
        vault_path: path.display().to_string(),
        vault_name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "vault.pvm".into()),
        exists,
        size,
        mode,
        modified,
        kdf,
        format,
        unlocked,
        entry_count: session_entries,
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

fn save_session(session: &mut Session) -> Result<()> {
    let bytes = session.file.seal()?;
    store::write_atomic(&session.path, &bytes)?;
    session.fingerprint = fingerprint(&session.path)?;
    Ok(())
}

fn require_session<T>(
    state: &AppState,
    action: impl FnOnce(&Session) -> CmdResult<T>,
) -> CmdResult<T> {
    let guard = session_guard(state)?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "The vault is locked.".to_string())?;
    action(session)
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn app_info(account_id: Option<String>, state: State<'_, AppState>) -> CmdResult<AppInfo> {
    build_info(&state, account_id.as_deref())
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> CmdResult<Vec<AccountSummary>> {
    if !state.profiles_enabled() {
        return Ok(Vec::new());
    }

    let (_lock, registry) = open_registry(&state)?;
    let mut accounts: Vec<AccountSummary> = registry.accounts.iter().map(account_summary).collect();
    accounts.sort_by(|a, b| {
        b.last_used_at.cmp(&a.last_used_at).then_with(|| {
            a.identifier
                .to_lowercase()
                .cmp(&b.identifier.to_lowercase())
        })
    });
    Ok(accounts)
}

#[tauri::command]
fn create_account(
    identifier: String,
    password: String,
    state: State<'_, AppState>,
) -> CmdResult<AppInfo> {
    if !state.profiles_enabled() {
        return Err("Account profiles are disabled because PVM_VAULT is set.".into());
    }
    let identifier = normalize_identifier(&identifier).map_err(fail)?;
    let password = Zeroizing::new(password);
    if password.as_str().chars().count() < 8 {
        return Err("Use at least 8 characters for the master password.".into());
    }

    let (lock, mut registry) = open_registry(&state)?;
    if registry
        .accounts
        .iter()
        .any(|account| account.identifier.to_lowercase() == identifier.to_lowercase())
    {
        return Err(format!("An account named '{identifier}' already exists."));
    }

    let id = new_account_id(&registry);
    let path = new_account_vault(&state, &id);
    let mut file = VaultFile::create(password.as_str()).map_err(fail)?;
    let bytes = file.seal().map_err(fail)?;
    store::write_atomic(&path, &bytes).map_err(fail)?;

    let now = util::now();
    registry.accounts.push(AccountRecord {
        id: id.clone(),
        identifier: identifier.clone(),
        vault: path.display().to_string(),
        created_at: now,
        last_used_at: now,
    });
    if let Err(error) = write_registry(&state, &registry) {
        let _ = fs::remove_dir_all(path.parent().unwrap_or_else(|| Path::new(".")));
        return Err(fail(error));
    }
    drop(lock);

    let fingerprint = fingerprint(&path).map_err(fail)?;
    *session_guard(&state)? = Some(Session {
        account_id: Some(id),
        identifier: Some(identifier),
        path,
        file,
        fingerprint,
    });

    build_info(&state, None)
}

#[tauri::command]
fn init_vault(
    password: String,
    account_id: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<AppInfo> {
    let password = Zeroizing::new(password);
    if password.as_str().chars().count() < 8 {
        return Err("Use at least 8 characters for the master password.".into());
    }

    let (path, account_id, identifier) = if state.profiles_enabled() {
        let account_id = account_id.ok_or_else(|| "Choose an account first.".to_string())?;
        let (lock, registry) = open_registry(&state)?;
        let record = registry
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned()
            .ok_or_else(|| "That account no longer exists.".to_string())?;
        drop(lock);
        (
            PathBuf::from(&record.vault),
            Some(record.id),
            Some(record.identifier),
        )
    } else {
        (
            state
                .explicit_vault
                .clone()
                .unwrap_or_else(|| paths::vault_path(None)),
            None,
            None,
        )
    };

    let lock = store::lock(&path, true).map_err(fail)?;
    if path.exists() {
        if path.is_dir() {
            return Err(format!(
                "{} is a directory, not a vault file.",
                path.display()
            ));
        }
        return Err("A vault already exists at this path.".into());
    }

    let mut file = VaultFile::create(password.as_str()).map_err(fail)?;
    let bytes = file.seal().map_err(fail)?;
    store::write_atomic(&path, &bytes).map_err(fail)?;
    let fingerprint = fingerprint(&path).map_err(fail)?;
    drop(lock);
    let touch_id = account_id.clone();
    *session_guard(&state)? = Some(Session {
        account_id,
        identifier,
        path,
        file,
        fingerprint,
    });

    if let Some(id) = touch_id {
        touch_account(&state, &id);
    }

    build_info(&state, None)
}

#[tauri::command]
fn unlock_vault(
    password: String,
    account_id: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<Vec<EntrySummary>> {
    let password = Zeroizing::new(password);
    let (path, account_id, identifier) = if state.profiles_enabled() {
        let account_id = account_id.ok_or_else(|| "Choose an account first.".to_string())?;
        let (lock, registry) = open_registry(&state)?;
        let record = registry
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .cloned()
            .ok_or_else(|| "That account no longer exists.".to_string())?;
        drop(lock);
        (
            PathBuf::from(&record.vault),
            Some(record.id),
            Some(record.identifier),
        )
    } else {
        (
            state
                .explicit_vault
                .clone()
                .unwrap_or_else(|| paths::vault_path(None)),
            None,
            None,
        )
    };

    if !path.exists() {
        return Err("This account's vault file is missing.".into());
    }
    if !path.is_file() {
        return Err(format!("{} is not a vault file.", path.display()));
    }

    let lock = store::lock(&path, false).map_err(fail)?;
    let bytes = store::read(&path).map_err(fail)?;
    let file = VaultFile::open(&bytes, password.as_str())
        .map_err(|_| "Wrong master password, or the vault file is damaged.".to_string())?;
    let fingerprint = fingerprint(&path).map_err(fail)?;
    let entries = summaries(&file);
    drop(lock);

    let touch_id = account_id.clone();
    *session_guard(&state)? = Some(Session {
        account_id,
        identifier,
        path,
        file,
        fingerprint,
    });

    if let Some(id) = touch_id {
        touch_account(&state, &id);
    }

    Ok(entries)
}

#[tauri::command]
fn lock_vault(state: State<'_, AppState>) -> CmdResult<()> {
    *session_guard(&state)? = None;
    Ok(())
}

#[tauri::command]
fn list_entries(state: State<'_, AppState>) -> CmdResult<Vec<EntrySummary>> {
    require_session(&state, |session| Ok(summaries(&session.file)))
}

#[tauri::command]
fn get_entry(name: String, state: State<'_, AppState>) -> CmdResult<EntryDto> {
    require_session(&state, |session| {
        let key = util::resolve(&session.file.vault.entries, &name).map_err(fail)?;
        let entry = &session.file.vault.entries[&key];
        Ok(EntryDto::new(key, entry))
    })
}

#[tauri::command]
fn save_entry(input: EntryInput, state: State<'_, AppState>) -> CmdResult<EntryDto> {
    let name = normalize_name(&input.name).map_err(fail)?;
    let username = clean(input.username);
    let password = input.password.filter(|password| !password.is_empty());
    let url = clean(input.url);
    let notes = clean(input.notes);
    let totp = match clean(input.totp) {
        Some(secret) => Some(totp::normalize(&secret).map_err(fail)?),
        None => None,
    };

    let mut guard = session_guard(&state)?;
    let session = guard
        .as_mut()
        .ok_or_else(|| "The vault is locked.".to_string())?;

    if fingerprint(&session.path).map_err(fail)? != session.fingerprint {
        return Err(changed_on_disk());
    }

    let _lock = store::lock(&session.path, true).map_err(fail)?;
    if fingerprint(&session.path).map_err(fail)? != session.fingerprint {
        return Err(changed_on_disk());
    }

    let original = input
        .original_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let key = match original {
        Some(original) => util::resolve(&session.file.vault.entries, original).map_err(fail)?,
        None => name.clone(),
    };

    if key != name && session.file.vault.entries.contains_key(&name) {
        return Err(format!("An entry named '{name}' already exists."));
    }
    if original.is_none() && session.file.vault.entries.contains_key(&name) {
        return Err(format!("An entry named '{name}' already exists."));
    }

    let now = util::now();
    let created_at = session
        .file
        .vault
        .entries
        .get(&key)
        .map(|entry| entry.created_at)
        .unwrap_or(now);
    let entry = Entry {
        username,
        password,
        url,
        notes,
        totp,
        created_at,
        updated_at: now,
    };
    let dto = EntryDto::new(name.clone(), &entry);

    let previous = session.file.vault.entries.get(&key).cloned();
    session.file.vault.entries.remove(&key);
    session.file.vault.entries.insert(name.clone(), entry);

    if let Err(error) = save_session(session) {
        session.file.vault.entries.remove(&name);
        if let Some(entry) = previous {
            session.file.vault.entries.insert(key, entry);
        }
        return Err(fail(error));
    }

    Ok(dto)
}

#[tauri::command]
fn delete_entry(name: String, state: State<'_, AppState>) -> CmdResult<()> {
    let mut guard = session_guard(&state)?;
    let session = guard
        .as_mut()
        .ok_or_else(|| "The vault is locked.".to_string())?;

    if fingerprint(&session.path).map_err(fail)? != session.fingerprint {
        return Err(changed_on_disk());
    }

    let _lock = store::lock(&session.path, true).map_err(fail)?;
    if fingerprint(&session.path).map_err(fail)? != session.fingerprint {
        return Err(changed_on_disk());
    }

    let key = util::resolve(&session.file.vault.entries, &name).map_err(fail)?;
    let previous = session.file.vault.entries.remove(&key);

    if let Err(error) = save_session(session) {
        if let Some(entry) = previous {
            session.file.vault.entries.insert(key, entry);
        }
        return Err(fail(error));
    }

    Ok(())
}

#[tauri::command]
fn change_master_password(
    current: String,
    new: String,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let current = Zeroizing::new(current);
    let new = Zeroizing::new(new);
    if new.as_str().chars().count() < 8 {
        return Err("Use at least 8 characters for the new master password.".into());
    }

    let mut guard = session_guard(&state)?;
    let session = guard
        .as_mut()
        .ok_or_else(|| "The vault is locked.".to_string())?;
    let path = session.path.clone();

    let _lock = store::lock(&path, true).map_err(fail)?;
    let bytes = store::read(&path).map_err(fail)?;
    let mut file = VaultFile::open(&bytes, current.as_str())
        .map_err(|_| "The current master password is incorrect.".to_string())?;

    file.rotate_key(new.as_str()).map_err(fail)?;
    let sealed = file.seal().map_err(fail)?;
    store::write_atomic(&path, &sealed).map_err(fail)?;
    let fingerprint = fingerprint(&path).map_err(fail)?;

    session.file = file;
    session.fingerprint = fingerprint;
    Ok(())
}

#[tauri::command]
fn generate_password(
    length: usize,
    symbols: bool,
    avoid_ambiguous: bool,
) -> CmdResult<GeneratedPassword> {
    let options = generator::Options {
        length,
        symbols,
        avoid_ambiguous,
    };
    let password = generator::generate(&options).map_err(fail)?;
    Ok(GeneratedPassword {
        password,
        entropy_bits: generator::entropy_bits(&options),
    })
}

#[tauri::command]
fn totp_for(name: String, state: State<'_, AppState>) -> CmdResult<TotpCode> {
    require_session(&state, |session| {
        let key = util::resolve(&session.file.vault.entries, &name).map_err(fail)?;
        let entry = &session.file.vault.entries[&key];
        let raw = entry
            .totp
            .as_deref()
            .ok_or_else(|| "This entry has no one-time code.".to_string())?;
        let spec = totp::parse(raw).map_err(fail)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let (code, remaining) = totp::code(&spec, now).map_err(fail)?;
        Ok(TotpCode {
            code,
            remaining,
            period: spec.period(),
            digits: spec.digits(),
        })
    })
}

#[tauri::command]
fn copy_field(
    name: String,
    field: String,
    clear_after: Option<u64>,
    state: State<'_, AppState>,
) -> CmdResult<CopyResult> {
    let value = require_session(&state, |session| {
        let key = util::resolve(&session.file.vault.entries, &name).map_err(fail)?;
        let entry = &session.file.vault.entries[&key];

        let value = match field.as_str() {
            "username" => entry.username.clone(),
            "password" => entry.password.clone(),
            "url" => entry.url.clone(),
            "notes" => entry.notes.clone(),
            "totp" => {
                let raw = entry
                    .totp
                    .as_deref()
                    .ok_or_else(|| "This entry has no one-time code.".to_string())?;
                let spec = totp::parse(raw).map_err(fail)?;
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_secs())
                    .unwrap_or(0);
                Some(totp::code(&spec, now).map_err(fail)?.0)
            }
            _ => None,
        };

        value.ok_or_else(|| format!("This entry has no {field} field."))
    })?;

    let value = Zeroizing::new(value);
    let seconds = clear_after.unwrap_or(30).min(600);
    clipboard::copy(value.as_str(), (seconds > 0).then_some(seconds)).map_err(fail)?;
    Ok(CopyResult { seconds })
}

#[tauri::command]
fn copy_text(text: String, clear_after: Option<u64>) -> CmdResult<CopyResult> {
    let text = Zeroizing::new(text);
    let seconds = clear_after.unwrap_or(30).min(600);
    clipboard::copy(text.as_str(), (seconds > 0).then_some(seconds)).map_err(fail)?;
    Ok(CopyResult { seconds })
}

#[tauri::command]
fn open_url(url: String) -> CmdResult<()> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("Only http and https links can be opened.".into());
    }

    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    };

    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not open the link: {error}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().manage(AppState::new());

    // Development-only bridge for the Tauri MCP server. Localhost only, and
    // never registered in release builds.
    #[cfg(debug_assertions)]
    let builder = builder.plugin(
        tauri_plugin_mcp_bridge::Builder::new()
            .bind_address("127.0.0.1")
            .build(),
    );

    builder
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_accounts,
            create_account,
            init_vault,
            unlock_vault,
            lock_vault,
            list_entries,
            get_entry,
            save_entry,
            delete_entry,
            change_master_password,
            generate_password,
            totp_for,
            copy_field,
            copy_text,
            open_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running pvm");
}

#[cfg(test)]
mod tests {
    use super::*;

    impl AppState {
        fn at(base_dir: PathBuf) -> Self {
            Self {
                registry_path: base_dir.join("accounts.json"),
                base_dir,
                explicit_vault: None,
                session: Mutex::new(None),
            }
        }
    }

    fn temp_state(label: &str) -> (AppState, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("pvm-gui-{label}-{}-{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        (AppState::at(dir.clone()), dir)
    }

    #[test]
    fn names_are_trimmed_and_validated() {
        assert_eq!(normalize_name("  github  ").unwrap(), "github");
        assert!(normalize_name("   ").is_err());
        assert!(normalize_name("bad\nname").is_err());
        assert!(normalize_name(&"x".repeat(201)).is_err());
    }

    #[test]
    fn account_identifiers_are_validated() {
        assert_eq!(
            normalize_identifier("  ada@example.com ").unwrap(),
            "ada@example.com"
        );
        assert!(normalize_identifier("   ").is_err());
        assert!(normalize_identifier("bad\nname").is_err());
        assert!(normalize_identifier(&"x".repeat(201)).is_err());
    }

    #[test]
    fn blank_optional_fields_become_none() {
        assert_eq!(clean(Some("  ".into())), None);
        assert_eq!(
            clean(Some(" https://example.com ".into())),
            Some("https://example.com".into())
        );
        assert_eq!(clean(None), None);
    }

    #[test]
    fn rejects_non_web_links() {
        assert!(open_url("file:///etc/passwd".into()).is_err());
        assert!(open_url("javascript:alert(1)".into()).is_err());
        assert!(open_url("mailto:someone@example.com".into()).is_err());
    }

    #[test]
    fn fingerprint_tracks_file_changes() {
        let dir = std::env::temp_dir().join(format!("pvm-gui-fingerprint-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.pvm");

        fs::write(&path, b"first").unwrap();
        let before = fingerprint(&path).unwrap();
        fs::write(&path, b"second, longer").unwrap();
        let after = fingerprint(&path).unwrap();

        assert_ne!(before, after);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_vault_becomes_a_local_profile() {
        let (state, dir) = temp_state("legacy");
        fs::write(dir.join("vault.pvm"), b"existing vault").unwrap();

        let (lock, registry) = open_registry(&state).unwrap();
        assert_eq!(registry.accounts.len(), 1);
        assert_eq!(registry.accounts[0].id, "default");
        assert_eq!(registry.accounts[0].identifier, "Local vault");
        assert_eq!(
            PathBuf::from(&registry.accounts[0].vault),
            fs::canonicalize(dir.join("vault.pvm")).unwrap()
        );
        drop(lock);

        assert!(state.registry_path.exists());
        let (lock, again) = open_registry(&state).unwrap();
        assert_eq!(again.accounts.len(), 1);
        drop(lock);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn account_registry_roundtrips() {
        let (state, dir) = temp_state("registry");

        let (lock, mut registry) = open_registry(&state).unwrap();
        assert!(registry.accounts.is_empty());
        registry.accounts.push(AccountRecord {
            id: "account-1".into(),
            identifier: "ada@example.com".into(),
            vault: dir
                .join("accounts/account-1/vault.pvm")
                .display()
                .to_string(),
            created_at: 1,
            last_used_at: 2,
        });
        write_registry(&state, &registry).unwrap();
        drop(lock);

        let (lock, again) = open_registry(&state).unwrap();
        assert_eq!(again.accounts.len(), 1);
        assert_eq!(again.accounts[0].identifier, "ada@example.com");
        let summary = account_summary(&again.accounts[0]);
        assert_eq!(summary.id, "account-1");
        assert!(!summary.exists);
        assert_eq!(summary.size, None);
        drop(lock);

        let _ = fs::remove_dir_all(&dir);
    }
}
