use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Error, Result};
use crate::vault::Entry;

/// Seconds since the Unix epoch.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Format a Unix timestamp as `YYYY-MM-DD HH:MM:SS UTC`.
pub fn format_unix(timestamp: i64) -> String {
    let days = timestamp.div_euclid(86_400);
    let seconds = timestamp.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    )
}

/// Howard Hinnant's `civil_from_days`, valid for the whole proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    if month <= 2 {
        year += 1;
    }
    (year, month as u32, day as u32)
}

/// Turn a user-supplied name into the canonical key stored in the vault.
///
/// Matches, in order of preference: exact name, case-insensitive name, unique
/// case-insensitive prefix.
pub fn resolve(entries: &BTreeMap<String, Entry>, query: &str) -> Result<String> {
    if entries.contains_key(query) {
        return Ok(query.to_string());
    }

    let needle = query.to_lowercase();
    let exact: Vec<&String> = entries
        .keys()
        .filter(|name| name.to_lowercase() == needle)
        .collect();
    if exact.len() == 1 {
        return Ok(exact[0].clone());
    }

    let prefixed: Vec<&String> = entries
        .keys()
        .filter(|name| name.to_lowercase().starts_with(&needle))
        .collect();
    match prefixed.len() {
        1 => Ok(prefixed[0].clone()),
        0 => {
            let mut message = format!("no entry named '{query}'");
            let similar: Vec<&str> = entries
                .keys()
                .filter(|name| name.to_lowercase().contains(&needle))
                .take(5)
                .map(String::as_str)
                .collect();
            if entries.is_empty() {
                message.push_str(" (the vault is empty)");
            } else if !similar.is_empty() {
                message.push_str(&format!("; did you mean: {}", similar.join(", ")));
            }
            Err(Error::run(message))
        }
        _ => {
            let names: Vec<&str> = prefixed.iter().map(|name| name.as_str()).collect();
            Err(Error::run(format!(
                "name '{query}' is ambiguous; it matches: {}",
                names.join(", ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{Entry, Vault};

    fn entry() -> Entry {
        Entry {
            username: None,
            password: Some("secret".into()),
            url: None,
            notes: None,
            totp: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn vault_with(names: &[&str]) -> BTreeMap<String, Entry> {
        let mut vault = Vault::new();
        for name in names {
            vault.entries.insert((*name).to_string(), entry());
        }
        std::mem::take(&mut vault.entries)
    }

    #[test]
    fn formats_epoch() {
        assert_eq!(format_unix(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_unix(1_700_000_000), "2023-11-14 22:13:20 UTC");
    }

    #[test]
    fn formats_leap_day() {
        assert_eq!(format_unix(1_709_164_800), "2024-02-29 00:00:00 UTC");
        assert_eq!(format_unix(951_782_400), "2000-02-29 00:00:00 UTC");
    }

    #[test]
    fn exact_match_wins_over_prefix() {
        let entries = vault_with(&["git", "github"]);
        assert_eq!(resolve(&entries, "git").unwrap(), "git");
    }

    #[test]
    fn resolves_exact_case_insensitive_and_prefix() {
        let entries = vault_with(&["GitHub", "mail"]);
        assert_eq!(resolve(&entries, "GitHub").unwrap(), "GitHub");
        assert_eq!(resolve(&entries, "github").unwrap(), "GitHub");
        assert_eq!(resolve(&entries, "git").unwrap(), "GitHub");
    }

    #[test]
    fn reports_ambiguity() {
        let entries = vault_with(&["gitlab", "github"]);
        let err = resolve(&entries, "git").unwrap_err().to_string();
        assert!(err.contains("ambiguous"), "{err}");
    }

    #[test]
    fn suggests_names() {
        let entries = vault_with(&["github"]);
        let err = resolve(&entries, "hub").unwrap_err().to_string();
        assert!(err.contains("did you mean: github"), "{err}");
    }
}
