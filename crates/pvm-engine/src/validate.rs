//! Validation shared by every interface.
//!
//! Keeping these in the engine means the CLI, the desktop app and the C ABI
//! accept exactly the same names, identifiers and master passwords.

use pvm_core::error::{Error, Result};

/// Maximum length of an entry name or account identifier, in characters.
pub const MAX_NAME_CHARS: usize = 200;

/// Minimum master-password length, in characters.
pub const MIN_MASTER_CHARS: usize = 8;

/// Trim an entry name and reject empty, control-character or oversized values.
pub fn normalize_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(Error::usage("entry name must not be empty"));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::usage(
            "entry name must not contain control characters",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(Error::usage("entry name is too long (max 200 characters)"));
    }
    Ok(name.to_string())
}

/// Trim an optional field; blank values become `None`.
pub fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Trim an account identifier (the name shown in the account picker).
pub fn normalize_identifier(raw: &str) -> Result<String> {
    let identifier = raw.trim();
    if identifier.is_empty() {
        return Err(Error::usage("account name must not be empty"));
    }
    if identifier.chars().any(char::is_control) {
        return Err(Error::usage(
            "account name must not contain control characters",
        ));
    }
    if identifier.chars().count() > MAX_NAME_CHARS {
        return Err(Error::usage(
            "account name is too long (max 200 characters)",
        ));
    }
    Ok(identifier.to_string())
}

/// Reject master passwords that are too short to be worth deriving a key from.
pub fn validate_master_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_MASTER_CHARS {
        return Err(Error::usage(
            "master password must be at least 8 characters (a long passphrase is much better)",
        ));
    }
    Ok(())
}

/// Only plain web links may be handed to the desktop opener.
pub fn validate_url(url: &str) -> Result<()> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(())
    } else {
        Err(Error::usage("only http and https links can be opened"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn only_web_links_are_allowed() {
        assert!(validate_url("https://example.com").is_ok());
        assert!(validate_url(" file:///etc/passwd").is_err());
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("mailto:someone@example.com").is_err());
    }

    #[test]
    fn master_passwords_have_a_minimum_length() {
        assert!(validate_master_password("1234567").is_err());
        assert!(validate_master_password("12345678").is_ok());
    }
}
