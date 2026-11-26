//! TOTP (RFC 6238) code generation, SHA-1 based, with `otpauth://` support.

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{Error, Result};
use crate::vault::Entry;

type HmacSha1 = Hmac<Sha1>;

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Spec {
    secret: Vec<u8>,
    digits: u32,
    period: u64,
}

impl Spec {
    pub fn digits(&self) -> u32 {
        self.digits
    }

    pub fn period(&self) -> u64 {
        self.period
    }
}

/// Validate a base32 secret or `otpauth://` URI before it is stored.
pub fn normalize(input: &str) -> Result<String> {
    parse(input)?;
    Ok(input.trim().to_string())
}

pub fn parse(input: &str) -> Result<Spec> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(Error::run("empty TOTP secret"));
    }

    let mut digits = 6u32;
    let mut period = 30u64;

    let secret_text = if trimmed.to_ascii_lowercase().starts_with("otpauth://") {
        let query = trimmed
            .split_once('?')
            .map(|(_, query)| query)
            .ok_or_else(|| Error::run("otpauth URI has no query string"))?;
        let mut secret = None;
        for pair in query.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            match key.to_ascii_lowercase().as_str() {
                "secret" => secret = Some(value.to_string()),
                "digits" => {
                    digits = value
                        .parse()
                        .map_err(|_| Error::run("otpauth URI has invalid digits"))?;
                }
                "period" => {
                    period = value
                        .parse()
                        .map_err(|_| Error::run("otpauth URI has invalid period"))?;
                }
                _ => {}
            }
        }
        secret.ok_or_else(|| Error::run("otpauth URI is missing the secret parameter"))?
    } else {
        trimmed.to_string()
    };

    if !(4..=10).contains(&digits) {
        return Err(Error::run("TOTP digits must be between 4 and 10"));
    }
    if !(1..=3_600).contains(&period) {
        return Err(Error::run("TOTP period must be between 1 and 3600 seconds"));
    }

    let secret = base32_decode(&secret_text)?;
    if secret.is_empty() {
        return Err(Error::run("TOTP secret is empty"));
    }

    Ok(Spec {
        secret,
        digits,
        period,
    })
}

/// Return the current code and the seconds until it rotates.
pub fn code(spec: &Spec, unix_time: u64) -> Result<(String, u64)> {
    let counter = unix_time / spec.period;
    let mut mac = <HmacSha1 as KeyInit>::new_from_slice(&spec.secret)
        .map_err(|_| Error::run("invalid TOTP secret"))?;
    mac.update(&counter.to_be_bytes());
    let tag = mac.finalize().into_bytes();

    let offset = (tag[19] & 0x0f) as usize;
    let binary = ((u32::from(tag[offset]) & 0x7f) << 24)
        | (u32::from(tag[offset + 1]) << 16)
        | (u32::from(tag[offset + 2]) << 8)
        | u32::from(tag[offset + 3]);
    let value = binary % 10u32.pow(spec.digits);
    let remaining = spec.period - unix_time % spec.period;

    Ok((
        format!("{value:0width$}", width = spec.digits as usize),
        remaining,
    ))
}

pub fn from_entry(entry: &Entry) -> Result<(String, u64)> {
    let raw = entry.totp.as_deref().ok_or_else(|| {
        Error::run("entry has no TOTP secret; add one with 'pvm edit <name> --totp <secret>'")
    })?;
    let spec = parse(raw)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    code(&spec, now)
}

/// RFC 4648 base32, case-insensitive, tolerating spaces, dashes and padding.
fn base32_decode(input: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;

    for character in input.chars() {
        if character.is_whitespace() || character == '-' || character == '=' {
            continue;
        }
        let value = match character.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            other => {
                return Err(Error::run(format!(
                    "invalid base32 character '{other}' in TOTP secret"
                )));
            }
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
            buffer &= (1 << bits) - 1;
        }
    }

    if bits >= 5 || buffer != 0 {
        return Err(Error::run("TOTP secret has truncated base32 padding"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238 SHA-1 test secret, ASCII "12345678901234567890".
    const SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    #[test]
    fn rfc6238_vectors_8_digits() {
        let mut spec = parse(SECRET).unwrap();
        spec.digits = 8;
        assert_eq!(code(&spec, 59).unwrap().0, "94287082");
        assert_eq!(code(&spec, 1_111_111_109).unwrap().0, "07081804");
        assert_eq!(code(&spec, 1_111_111_111).unwrap().0, "14050471");
        assert_eq!(code(&spec, 2_000_000_000).unwrap().0, "69279037");
        assert_eq!(code(&spec, 20_000_000_000).unwrap().0, "65353130");
    }

    #[test]
    fn six_digit_code_and_rotation() {
        let spec = parse(SECRET).unwrap();
        assert_eq!(code(&spec, 59).unwrap(), ("287082".to_string(), 1));
        assert_eq!(code(&spec, 60).unwrap().1, 30);
    }

    #[test]
    fn accepts_otpauth_uri() {
        let spec =
            parse("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&digits=8&period=60").unwrap();
        assert_eq!(spec.digits, 8);
        assert_eq!(spec.period, 60);
        assert_eq!(spec.secret.len(), 10);
    }

    #[test]
    fn base32_ignores_formatting() {
        let compact = base32_decode("JBSWY3DP").unwrap();
        let spaced = base32_decode("jbsw y3dp====").unwrap();
        assert_eq!(compact, spaced);
        assert_eq!(compact, b"Hello");
    }

    #[test]
    fn rejects_bad_secrets() {
        assert!(parse("").is_err());
        assert!(parse("not base32!").is_err());
        assert!(parse("otpauth://totp/x?digits=6").is_err());
        assert!(parse("JBSWZ").is_err()); // non-zero padding bits
    }

    #[test]
    fn normalize_keeps_input_but_validates() {
        assert_eq!(normalize(" jbswy3dpehpk3pxp ").unwrap(), "jbswy3dpehpk3pxp");
        assert!(normalize("!!!!").is_err());
    }
}
