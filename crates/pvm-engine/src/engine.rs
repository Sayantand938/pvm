//! The engine: accounts, the unlocked session and every use case.
//!
//! Nothing here knows about clap, Tauri, prompts, terminals or raw pointers.
//! An interface supplies a [`EngineConfig`], a password and argument values; the
//! engine owns the file format, locking, validation and error taxonomy.
//!
//! Methods take `&self` and use interior mutability for the session, so a single
//! engine can be shared the way Tauri state or a C handle needs it.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use pvm_core::paths;
use pvm_core::store;
use pvm_core::vault::{self, Entry, VaultFile};
use pvm_core::{clipboard, generator, totp, util};
use zeroize::Zeroizing;

use crate::accounts;
use crate::error::{Error, Result};
use crate::mutate;
use crate::session::{Fingerprint, Session};
use crate::types::{
    AccountSummary, AppInfo, CopyResult, EntryDto, EntryInput, EntrySummary, GenerateOptions,
    GeneratedPassword, TotpCode,
};
use crate::validate::{self, clean, normalize_identifier, normalize_name};

/// Where the engine keeps its files.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Directory holding `vault.pvm` and `accounts/`.
    pub base_dir: PathBuf,
    /// A single explicit vault path; disables account profiles when set.
    pub explicit_vault: Option<PathBuf>,
}

impl EngineConfig {
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
            explicit_vault: None,
        }
    }

    pub fn with_explicit_vault(mut self, path: impl Into<PathBuf>) -> Self {
        self.explicit_vault = Some(path.into());
        self
    }

    /// The platform data directory: `$XDG_DATA_HOME/pvm` (or `~/.local/share/pvm`).
    pub fn default_base_dir() -> PathBuf {
        paths::data_dir()
    }

    /// `$XDG_DATA_HOME/pvm`, plus `PVM_VAULT` if it is set.
    pub fn from_environment() -> Self {
        let explicit_vault = std::env::var_os("PVM_VAULT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .map(|path| paths::expand_tilde(&path));
        Self {
            base_dir: paths::data_dir(),
            explicit_vault,
        }
    }
}

pub struct Engine {
    config: EngineConfig,
    registry_path: PathBuf,
    session: Mutex<Option<Session>>,
}

impl Engine {
    pub fn new(config: EngineConfig) -> Self {
        let registry_path = config.base_dir.join("accounts.json");
        Self {
            config,
            registry_path,
            session: Mutex::new(None),
        }
    }

    /// The default engine, configured from the environment.
    pub fn from_environment() -> Self {
        Self::new(EngineConfig::from_environment())
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn is_unlocked(&self) -> bool {
        self.session
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    fn profiles_enabled(&self) -> bool {
        self.config.explicit_vault.is_none()
    }

    fn session_guard(&self) -> Result<MutexGuard<'_, Option<Session>>> {
        self.session
            .lock()
            .map_err(|_| Error::other("the vault session is unavailable; restart pvm"))
    }

    fn require_session<T>(&self, action: impl FnOnce(&Session) -> Result<T>) -> Result<T> {
        let guard = self.session_guard()?;
        let session = guard.as_ref().ok_or(Error::Locked)?;
        action(session)
    }

    // ------------------------------------------------------------ app info

    pub fn app_info(&self, account_id: Option<&str>) -> Result<AppInfo> {
        let profiles_enabled = self.profiles_enabled();
        let (session_path, session_account, session_identifier, session_entries) = {
            let guard = self.session_guard()?;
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
            let (_lock, registry) = accounts::open(&self.registry_path, &self.config.base_dir)?;
            let record = match account_id {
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
                None if account_id.is_some() => {
                    return Err(Error::not_found("that account no longer exists"));
                }
                None => (self.config.base_dir.join("vault.pvm"), None, None),
            }
        } else {
            (self.vault_path(None)?, None, None)
        };

        let exists = path.is_file();
        let metadata = std::fs::metadata(&path).ok();
        let size = metadata.as_ref().map(|meta| meta.len());
        let mode = store::mode(&path).map(|mode| format!("{mode:04o}"));
        let modified = metadata
            .as_ref()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64);

        let (kdf, format) = if exists {
            match std::fs::read(&path)
                .map_err(pvm_core::error::Error::from)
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

    // ------------------------------------------------------------- accounts

    pub fn list_accounts(&self) -> Result<Vec<AccountSummary>> {
        if !self.profiles_enabled() {
            return Ok(Vec::new());
        }

        let (_lock, registry) = accounts::open(&self.registry_path, &self.config.base_dir)?;
        let mut summaries: Vec<AccountSummary> =
            registry.accounts.iter().map(accounts::summary).collect();
        summaries.sort_by(|a, b| {
            b.last_used_at.cmp(&a.last_used_at).then_with(|| {
                a.identifier
                    .to_lowercase()
                    .cmp(&b.identifier.to_lowercase())
            })
        });
        Ok(summaries)
    }

    pub fn create_account(&self, identifier: &str, password: &str) -> Result<AppInfo> {
        if !self.profiles_enabled() {
            return Err(Error::other(
                "account profiles are disabled because PVM_VAULT is set",
            ));
        }
        let identifier = normalize_identifier(identifier)?;
        validate::validate_master_password(password)?;
        let password = Zeroizing::new(password.to_string());

        let (lock, mut registry) = accounts::open(&self.registry_path, &self.config.base_dir)?;
        if registry
            .accounts
            .iter()
            .any(|account| account.identifier.to_lowercase() == identifier.to_lowercase())
        {
            return Err(Error::conflict(format!(
                "an account named '{identifier}' already exists"
            )));
        }

        let id = accounts::new_account_id(&registry);
        let path = accounts::new_account_vault(&self.config.base_dir, &id);
        let mut file = VaultFile::create(password.as_str())?;
        let bytes = file.seal()?;
        store::write_atomic(&path, &bytes)?;

        let now = util::now();
        registry.accounts.push(crate::types::AccountRecord {
            id: id.clone(),
            identifier: identifier.clone(),
            vault: path.display().to_string(),
            created_at: now,
            last_used_at: now,
        });
        if let Err(error) = accounts::write(&self.registry_path, &registry) {
            let _ =
                std::fs::remove_dir_all(path.parent().unwrap_or_else(|| std::path::Path::new(".")));
            return Err(error);
        }
        drop(lock);

        let fingerprint = Fingerprint::of(&path)?;
        *self.session_guard()? = Some(Session {
            account_id: Some(id),
            identifier: Some(identifier),
            path,
            file,
            fingerprint,
        });

        self.app_info(None)
    }

    /// Create a vault for the selected account, or for the explicit vault path.
    pub fn init_vault(&self, password: &str, account_id: Option<&str>) -> Result<AppInfo> {
        validate::validate_master_password(password)?;
        let password = Zeroizing::new(password.to_string());

        let (path, account_id, identifier) = if self.profiles_enabled() {
            let account_id = account_id.ok_or_else(|| Error::usage("choose an account first"))?;
            let (lock, registry) = accounts::open(&self.registry_path, &self.config.base_dir)?;
            let record = registry
                .accounts
                .iter()
                .find(|account| account.id == account_id)
                .cloned()
                .ok_or_else(|| Error::not_found("that account no longer exists"))?;
            drop(lock);
            (
                PathBuf::from(&record.vault),
                Some(record.id),
                Some(record.identifier),
            )
        } else {
            (self.vault_path(None)?, None, None)
        };

        let lock = store::lock(&path, true)?;
        if path.exists() {
            if path.is_dir() {
                return Err(Error::other(format!(
                    "{} is a directory, not a vault file",
                    path.display()
                )));
            }
            return Err(Error::conflict("a vault already exists at this path"));
        }

        let mut file = VaultFile::create(password.as_str())?;
        let bytes = file.seal()?;
        store::write_atomic(&path, &bytes)?;
        let fingerprint = Fingerprint::of(&path)?;
        drop(lock);
        let touch_id = account_id.clone();
        *self.session_guard()? = Some(Session {
            account_id,
            identifier,
            path,
            file,
            fingerprint,
        });

        if let Some(id) = touch_id {
            accounts::touch(&self.registry_path, &self.config.base_dir, &id);
        }

        self.app_info(None)
    }

    // -------------------------------------------------------------- session

    pub fn unlock(&self, password: &str, account_id: Option<&str>) -> Result<Vec<EntrySummary>> {
        let password = Zeroizing::new(password.to_string());
        let (path, account_id, identifier) = if self.profiles_enabled() {
            let account_id = account_id.ok_or_else(|| Error::usage("choose an account first"))?;
            let (lock, registry) = accounts::open(&self.registry_path, &self.config.base_dir)?;
            let record = registry
                .accounts
                .iter()
                .find(|account| account.id == account_id)
                .cloned()
                .ok_or_else(|| Error::not_found("that account no longer exists"))?;
            drop(lock);
            (
                PathBuf::from(&record.vault),
                Some(record.id),
                Some(record.identifier),
            )
        } else {
            (self.vault_path(None)?, None, None)
        };

        if !path.exists() {
            return Err(Error::not_found("this account's vault file is missing"));
        }
        if !path.is_file() {
            return Err(Error::other(format!(
                "{} is not a vault file",
                path.display()
            )));
        }

        let lock = store::lock(&path, false)?;
        let bytes = store::read(&path)?;
        let file = VaultFile::open(&bytes, password.as_str()).map_err(|error| match error {
            pvm_core::error::Error::Auth(_) => {
                Error::auth("wrong master password or corrupted vault file")
            }
            other => Error::Core(other),
        })?;
        let fingerprint = Fingerprint::of(&path)?;
        let entries = summaries(&file);
        drop(lock);

        let touch_id = account_id.clone();
        *self.session_guard()? = Some(Session {
            account_id,
            identifier,
            path,
            file,
            fingerprint,
        });

        if let Some(id) = touch_id {
            accounts::touch(&self.registry_path, &self.config.base_dir, &id);
        }

        Ok(entries)
    }

    pub fn lock(&self) -> Result<()> {
        *self.session_guard()? = None;
        Ok(())
    }

    // -------------------------------------------------------------- entries

    pub fn list_entries(&self) -> Result<Vec<EntrySummary>> {
        self.require_session(|session| Ok(summaries(&session.file)))
    }

    pub fn get_entry(&self, name: &str) -> Result<EntryDto> {
        self.require_session(|session| {
            let key = util::resolve(&session.file.vault.entries, name)?;
            let entry = &session.file.vault.entries[&key];
            Ok(EntryDto::new(key, entry))
        })
    }

    /// Create or replace an entry. `input.original_name` identifies the entry
    /// being edited, so a rename is a move rather than a second entry.
    pub fn save_entry(&self, input: EntryInput) -> Result<EntryDto> {
        let name = normalize_name(&input.name)?;
        let username = clean(input.username);
        let password = input.password.filter(|password| !password.is_empty());
        let url = clean(input.url);
        let notes = clean(input.notes);
        let totp = match clean(input.totp) {
            Some(secret) => Some(totp::normalize(&secret)?),
            None => None,
        };

        let mut guard = self.session_guard()?;
        let session = guard.as_mut().ok_or(Error::Locked)?;

        session.check_unchanged()?;
        let _lock = store::lock(&session.path, true)?;
        session.check_unchanged()?;

        let original = input
            .original_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let key = match original {
            Some(original) => util::resolve(&session.file.vault.entries, original)?,
            None => name.clone(),
        };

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

        // `insert` for a new entry (conflict on an existing name) and
        // `replace` for an edit (a rename is a move, never a second entry).
        let previous = session.file.vault.entries.get(&key).cloned();
        let result = match original {
            None => mutate::insert(&mut session.file.vault, &name, entry),
            Some(_) => mutate::replace(&mut session.file.vault, &key, &name, entry),
        };
        result?;

        if let Err(error) = session.save() {
            session.file.vault.entries.remove(&name);
            if let Some(entry) = previous {
                session.file.vault.entries.insert(key, entry);
            }
            return Err(error);
        }

        Ok(dto)
    }

    pub fn delete_entry(&self, name: &str) -> Result<()> {
        let mut guard = self.session_guard()?;
        let session = guard.as_mut().ok_or(Error::Locked)?;

        session.check_unchanged()?;
        let _lock = store::lock(&session.path, true)?;
        session.check_unchanged()?;

        let key = util::resolve(&session.file.vault.entries, name)?;
        let previous = session.file.vault.entries.remove(&key);

        if let Err(error) = session.save() {
            if let Some(entry) = previous {
                session.file.vault.entries.insert(key, entry);
            }
            return Err(error);
        }

        Ok(())
    }

    pub fn change_master_password(&self, current: &str, new: &str) -> Result<()> {
        validate::validate_master_password(new)?;
        let current = Zeroizing::new(current.to_string());
        let new = Zeroizing::new(new.to_string());

        let mut guard = self.session_guard()?;
        let session = guard.as_mut().ok_or(Error::Locked)?;
        let path = session.path.clone();

        let _lock = store::lock(&path, true)?;
        let bytes = store::read(&path)?;
        let mut file = VaultFile::open(&bytes, current.as_str()).map_err(|error| match error {
            pvm_core::error::Error::Auth(_) => {
                Error::auth("the current master password is incorrect")
            }
            other => Error::Core(other),
        })?;

        file.rotate_key(new.as_str())?;
        let sealed = file.seal()?;
        store::write_atomic(&path, &sealed)?;
        let fingerprint = Fingerprint::of(&path)?;

        session.file = file;
        session.fingerprint = fingerprint;
        Ok(())
    }

    // ------------------------------------------------------------ utilities

    pub fn generate_password(&self, options: GenerateOptions) -> Result<GeneratedPassword> {
        generate_password(options)
    }

    pub fn totp_for(&self, name: &str) -> Result<TotpCode> {
        self.require_session(|session| {
            let key = util::resolve(&session.file.vault.entries, name)?;
            let entry = &session.file.vault.entries[&key];
            let raw = entry
                .totp
                .as_deref()
                .ok_or_else(|| Error::not_found("this entry has no one-time code"))?;
            let spec = totp::parse(raw)?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or(0);
            let (code, remaining) = totp::code(&spec, now)?;
            Ok(TotpCode {
                code,
                remaining,
                period: spec.period(),
                digits: spec.digits(),
            })
        })
    }

    pub fn copy_field(
        &self,
        name: &str,
        field: &str,
        clear_after: Option<u64>,
    ) -> Result<CopyResult> {
        let value = self.require_session(|session| {
            let key = util::resolve(&session.file.vault.entries, name)?;
            let entry = &session.file.vault.entries[&key];

            let value = match field {
                "username" => entry.username.clone(),
                "password" => entry.password.clone(),
                "url" => entry.url.clone(),
                "notes" => entry.notes.clone(),
                "totp" => {
                    let raw = entry
                        .totp
                        .as_deref()
                        .ok_or_else(|| Error::not_found("this entry has no one-time code"))?;
                    let spec = totp::parse(raw)?;
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|duration| duration.as_secs())
                        .unwrap_or(0);
                    Some(totp::code(&spec, now)?.0)
                }
                _ => None,
            };

            value.ok_or_else(|| Error::not_found(format!("this entry has no {field} field")))
        })?;

        copy_seconds(&value, clear_after)
    }

    pub fn copy_text(&self, text: &str, clear_after: Option<u64>) -> Result<CopyResult> {
        copy_text(text, clear_after)
    }

    pub fn open_url(&self, url: &str) -> Result<()> {
        crate::launcher::open(url)
    }

    // -------------------------------------------------------------- internal

    fn vault_path(&self, explicit: Option<&std::path::Path>) -> Result<PathBuf> {
        if let Some(path) = explicit {
            return Ok(paths::expand_tilde(path));
        }
        Ok(self
            .config
            .explicit_vault
            .clone()
            .unwrap_or_else(|| self.config.base_dir.join("vault.pvm")))
    }
}

/// Generate a password. Stateless, so it needs no engine handle.
pub fn generate_password(options: GenerateOptions) -> Result<GeneratedPassword> {
    let options = generator::Options {
        length: options.length,
        symbols: options.symbols,
        avoid_ambiguous: options.avoid_ambiguous,
    };
    let password = generator::generate(&options)?;
    Ok(GeneratedPassword {
        password,
        entropy_bits: generator::entropy_bits(&options),
    })
}

/// Copy arbitrary text (a generated password, say) with the same auto-clear
/// policy as an entry field.
pub fn copy_text(value: &str, clear_after: Option<u64>) -> Result<CopyResult> {
    copy_seconds(value, clear_after)
}

fn copy_seconds(value: &str, clear_after: Option<u64>) -> Result<CopyResult> {
    let value = Zeroizing::new(value.to_string());
    let seconds = clear_after.unwrap_or(30).min(600);
    clipboard::copy(value.as_str(), (seconds > 0).then_some(seconds))?;
    Ok(CopyResult { seconds })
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
            created_at: entry.created_at,
            updated_at: entry.updated_at,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    const PASSWORD: &str = "correct horse battery staple";

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pvm-engine-{label}-{nanos}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn engine(dir: &std::path::Path) -> Engine {
        Engine::new(EngineConfig::new(dir))
    }

    fn seed_account(engine: &Engine) -> AppInfo {
        engine.create_account("ada@example.com", PASSWORD).unwrap()
    }

    #[test]
    fn legacy_vault_becomes_a_local_profile() {
        let dir = temp_dir("legacy");
        fs::write(dir.join("vault.pvm"), b"existing vault").unwrap();

        let (lock, registry) = accounts::open(&dir.join("accounts.json"), &dir).unwrap();
        assert_eq!(registry.accounts.len(), 1);
        assert_eq!(registry.accounts[0].id, "default");
        assert_eq!(registry.accounts[0].identifier, "Local vault");
        drop(lock);

        let (lock, again) = accounts::open(&dir.join("accounts.json"), &dir).unwrap();
        assert_eq!(again.accounts.len(), 1);
        drop(lock);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn account_lifecycle_and_entry_crud() {
        let dir = temp_dir("crud");
        let engine = engine(&dir);

        let info = seed_account(&engine);
        assert_eq!(info.account_identifier.as_deref(), Some("ada@example.com"));
        assert!(info.exists);

        let accounts = engine.list_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        assert!(accounts[0].exists);

        let saved = engine
            .save_entry(EntryInput {
                original_name: None,
                name: " github ".into(),
                username: Some(" octocat ".into()),
                password: Some("hunter2".into()),
                url: Some("https://github.com".into()),
                notes: Some("  ".into()),
                totp: None,
            })
            .unwrap();
        assert_eq!(saved.name, "github");
        assert_eq!(saved.username.as_deref(), Some("octocat"));
        assert_eq!(saved.notes, None);

        assert_eq!(engine.list_entries().unwrap().len(), 1);
        assert_eq!(
            engine.get_entry("GitHub").unwrap().password.as_deref(),
            Some("hunter2")
        );

        // A rename moves the entry instead of creating a second one.
        let renamed = engine
            .save_entry(EntryInput {
                original_name: Some("github".into()),
                name: "work".into(),
                username: Some("octocat".into()),
                password: Some("hunter2".into()),
                url: None,
                notes: None,
                totp: None,
            })
            .unwrap();
        assert_eq!(renamed.name, "work");
        assert_eq!(engine.list_entries().unwrap().len(), 1);

        engine.delete_entry("work").unwrap();
        assert!(engine.list_entries().unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let dir = temp_dir("dupes");
        let engine = engine(&dir);
        seed_account(&engine);

        let input = EntryInput {
            original_name: None,
            name: "github".into(),
            username: None,
            password: Some("pw".into()),
            url: None,
            notes: None,
            totp: None,
        };
        engine.save_entry(input.clone()).unwrap();
        let error = engine.save_entry(input).unwrap_err();
        assert_eq!(error.kind(), "conflict");
        assert!(error.to_string().contains("already exists"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_operations_are_reported() {
        let dir = temp_dir("locked");
        let engine = engine(&dir);
        seed_account(&engine);
        engine.lock().unwrap();

        assert_eq!(engine.list_entries().unwrap_err().kind(), "locked");
        assert_eq!(engine.get_entry("x").unwrap_err().kind(), "locked");
        assert!(!engine.is_unlocked());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unlock_roundtrips_and_rejects_a_wrong_password() {
        let dir = temp_dir("unlock");
        let engine = engine(&dir);
        let info = seed_account(&engine);
        let id = info.account_id.clone().unwrap();
        engine
            .save_entry(EntryInput {
                original_name: None,
                name: "mail".into(),
                username: Some("ada".into()),
                password: Some("pw".into()),
                url: None,
                notes: None,
                totp: None,
            })
            .unwrap();
        engine.lock().unwrap();

        assert_eq!(
            engine
                .unlock("wrong password", Some(&id))
                .unwrap_err()
                .kind(),
            "auth"
        );

        let entries = engine.unlock(PASSWORD, Some(&id)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "mail");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn change_master_password_rekeys_the_vault() {
        let dir = temp_dir("passwd");
        let engine = engine(&dir);
        let info = seed_account(&engine);
        let id = info.account_id.clone().unwrap();

        assert_eq!(
            engine
                .change_master_password("not the password", "a brand new passphrase")
                .unwrap_err()
                .kind(),
            "auth"
        );
        engine
            .change_master_password(PASSWORD, "a brand new passphrase")
            .unwrap();
        engine.lock().unwrap();

        assert!(engine.unlock(PASSWORD, Some(&id)).is_err());
        assert!(engine.unlock("a brand new passphrase", Some(&id)).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_replaced_vault_file_is_detected() {
        let dir = temp_dir("replaced");
        let engine = engine(&dir);
        let info = seed_account(&engine);
        let path = PathBuf::from(&info.vault_path);

        let mut bytes = fs::read(&path).unwrap();
        bytes.push(0);
        fs::write(&path, bytes).unwrap();

        // Reads still serve the in-memory copy; only writes are refused, so a
        // stale UI can never overwrite another process's work.
        assert!(engine.list_entries().is_ok());
        assert_eq!(
            engine.delete_entry("anything").unwrap_err().kind(),
            "changed"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn generated_passwords_have_the_requested_shape() {
        let dir = temp_dir("generate");
        let engine = engine(&dir);
        let generated = engine
            .generate_password(GenerateOptions {
                length: 32,
                symbols: false,
                avoid_ambiguous: true,
            })
            .unwrap();
        assert_eq!(generated.password.chars().count(), 32);
        assert!(
            generated
                .password
                .chars()
                .all(|c| c.is_ascii_alphanumeric())
        );
        assert!(generated.entropy_bits > 0.0);

        let _ = fs::remove_dir_all(&dir);
    }
}
