//! Master-password and entry-password prompting for the CLI.
//!
//! Terminal I/O deliberately lives here and not in the engine: the desktop app
//! passes passwords in over IPC, and the C ABI receives them in JSON.

use std::io::{self, IsTerminal};

use pvm_engine::validate::validate_master_password;
use pvm_engine::{Error, Result};
use zeroize::Zeroizing;

/// Environment variable holding the master password, for scripting and tests.
const ENV_PASSWORD: &str = "PVM_MASTER_PASSWORD";
/// Environment variable for the *new* password when running `pvm passwd`.
const ENV_NEW_PASSWORD: &str = "PVM_NEW_MASTER_PASSWORD";

pub fn master_password() -> Result<Zeroizing<String>> {
    if let Some(password) = env_password(ENV_PASSWORD)? {
        return Ok(password);
    }
    require_terminal("set PVM_MASTER_PASSWORD or run pvm from a terminal")?;
    prompt("Master password: ")
}

pub fn new_master_password() -> Result<Zeroizing<String>> {
    if let Some(password) = env_password(ENV_NEW_PASSWORD)? {
        validate_master(&password)?;
        return Ok(password);
    }
    if let Some(password) = env_password(ENV_PASSWORD)? {
        validate_master(&password)?;
        return Ok(password);
    }
    require_terminal("set PVM_MASTER_PASSWORD or run pvm from a terminal")?;

    let first = prompt("New master password: ")?;
    let second = prompt("Repeat master password: ")?;
    if *first != *second {
        return Err(Error::other("passwords do not match"));
    }
    validate_master(&first)?;
    Ok(first)
}

/// Prompt twice for a new entry password; empty passwords are rejected.
pub fn new_entry_password(name: &str) -> Result<String> {
    let first = prompt(&format!("Password for '{name}': "))?;
    let second = prompt("Repeat password: ")?;
    if *first != *second {
        return Err(Error::other("passwords do not match"));
    }
    if first.is_empty() {
        return Err(Error::other(
            "password must not be empty (use --generate for a random one)",
        ));
    }
    Ok(first.to_string())
}

fn env_password(variable: &str) -> Result<Option<Zeroizing<String>>> {
    match std::env::var(variable) {
        Ok(value) if value.is_empty() => Ok(None),
        Ok(value) => Ok(Some(Zeroizing::new(value))),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(Error::other(format!("{variable} contains invalid UTF-8")))
        }
    }
}

/// Shared policy, but a bad master password is a runtime error (exit 1) in the
/// CLI rather than a usage error, matching the historical contract.
fn validate_master(password: &str) -> Result<()> {
    validate_master_password(password).map_err(|error| Error::other(error.to_string()))
}

fn require_terminal(hint: &str) -> Result<()> {
    if io::stdin().is_terminal() {
        Ok(())
    } else {
        Err(Error::other(format!(
            "no master password available: stdin is not a terminal; {hint}"
        )))
    }
}

fn prompt(message: &str) -> Result<Zeroizing<String>> {
    let password = rpassword::prompt_password(message)
        .map_err(|err| Error::other(format!("could not read password: {err}")))?;
    Ok(Zeroizing::new(password))
}
