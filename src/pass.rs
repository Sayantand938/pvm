//! Master-password and entry-password prompting.

use std::io::{self, IsTerminal};

use zeroize::Zeroizing;

use crate::error::{Error, Result};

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
        return Err(Error::run("passwords do not match"));
    }
    validate_master(&first)?;
    Ok(first)
}

/// Prompt twice for a new entry password; empty passwords are rejected.
pub fn new_entry_password(name: &str) -> Result<String> {
    let first = prompt(&format!("Password for '{name}': "))?;
    let second = prompt("Repeat password: ")?;
    if *first != *second {
        return Err(Error::run("passwords do not match"));
    }
    if first.is_empty() {
        return Err(Error::run(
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
            Err(Error::run(format!("{variable} contains invalid UTF-8")))
        }
    }
}

fn validate_master(password: &str) -> Result<()> {
    if password.chars().count() < 8 {
        return Err(Error::run(
            "master password must be at least 8 characters (a long passphrase is much better)",
        ));
    }
    Ok(())
}

fn require_terminal(hint: &str) -> Result<()> {
    if io::stdin().is_terminal() {
        Ok(())
    } else {
        Err(Error::run(format!(
            "no master password available: stdin is not a terminal; {hint}"
        )))
    }
}

fn prompt(message: &str) -> Result<Zeroizing<String>> {
    let password = rpassword::prompt_password(message)
        .map_err(|err| Error::run(format!("could not read password: {err}")))?;
    Ok(Zeroizing::new(password))
}
