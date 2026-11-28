//! Vault file format and encryption.
//!
//! ```text
//! offset  size   contents
//!      0     4   magic "PVM1"
//!      4     4   Argon2 memory cost (KiB, little endian)
//!      8     4   Argon2 time cost (iterations, little endian)
//!     12     4   Argon2 parallelism (lanes, little endian)
//!     16    16   salt
//!     32    24   XChaCha20-Poly1305 nonce
//!     56     ..  ciphertext || 16-byte Poly1305 tag
//! ```
//!
//! The header is passed to the AEAD as associated data, so it cannot be
//! modified without invalidating the authentication tag (no KDF downgrade).
//! The plaintext is the JSON-encoded [`Vault`], padded with spaces to a
//! multiple of 4 KiB so the file size does not reveal the exact entry count.

use std::collections::BTreeMap;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::{Error, Result};

const MAGIC: [u8; 4] = *b"PVM1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const HEADER_LEN: usize = 4 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;
const PAD_TO: usize = 4096;

// Upper bounds accepted from a vault header. A malicious file must not be able
// to make us allocate an arbitrary amount of memory before authentication.
const MAX_M_COST_KIB: u32 = 256 * 1024;
const MAX_T_COST: u32 = 64;
const MAX_P_COST: u32 = 64;

/// Argon2id parameters, stored in the header so the file stays portable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_cost: 64 * 1024, // 64 MiB
            t_cost: 3,
            p_cost: 1,
        }
    }
}

impl KdfParams {
    pub fn describe(&self) -> String {
        format!(
            "Argon2id, m={} MiB, t={}, p={}",
            self.m_cost / 1024,
            self.t_cost,
            self.p_cost
        )
    }

    fn validate(&self) -> Result<()> {
        if !(1..=MAX_P_COST).contains(&self.p_cost) {
            return Err(Error::run("vault header has an invalid Argon2 parallelism"));
        }
        if self.m_cost < 8 * self.p_cost || self.m_cost > MAX_M_COST_KIB {
            return Err(Error::run("vault header has an invalid Argon2 memory cost"));
        }
        if !(1..=MAX_T_COST).contains(&self.t_cost) {
            return Err(Error::run("vault header has an invalid Argon2 time cost"));
        }
        Ok(())
    }
}

/// One stored credential. Secrets are zeroized when the entry is dropped.
#[derive(Serialize, Deserialize, Clone, Zeroize, ZeroizeOnDrop)]
pub struct Entry {
    pub username: Option<String>,
    pub password: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    /// Base32 secret or `otpauth://` URI.
    pub totp: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// The decrypted contents of a vault.
#[derive(Serialize, Deserialize)]
pub struct Vault {
    pub version: u32,
    pub entries: BTreeMap<String, Entry>,
}

impl Vault {
    pub fn new() -> Self {
        Self {
            version: 1,
            entries: BTreeMap::new(),
        }
    }
}

impl Default for Vault {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        // Entry values zeroize themselves; entry names live in the map's keys,
        // which BTreeMap cannot expose mutably, so drain and wipe them here.
        let entries = std::mem::take(&mut self.entries);
        for (mut name, mut entry) in entries {
            name.zeroize();
            entry.zeroize();
        }
    }
}

struct Header {
    kdf: KdfParams,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
}

impl Header {
    fn generate(kdf: KdfParams) -> Self {
        Self {
            kdf,
            salt: random(),
            nonce: random(),
        }
    }

    fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0..4].copy_from_slice(&MAGIC);
        out[4..8].copy_from_slice(&self.kdf.m_cost.to_le_bytes());
        out[8..12].copy_from_slice(&self.kdf.t_cost.to_le_bytes());
        out[12..16].copy_from_slice(&self.kdf.p_cost.to_le_bytes());
        out[16..32].copy_from_slice(&self.salt);
        out[32..56].copy_from_slice(&self.nonce);
        out
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_LEN {
            return Err(Error::run("not a pvm vault (file is too small)"));
        }
        if &bytes[0..4] != MAGIC.as_slice() {
            if &bytes[0..3] == b"PVM" {
                return Err(Error::run(format!(
                    "unsupported vault format '{}' (this build understands PVM1)",
                    bytes[3] as char
                )));
            }
            return Err(Error::run("not a pvm vault (bad magic bytes)"));
        }
        let kdf = KdfParams {
            m_cost: u32::from_le_bytes(bytes[4..8].try_into().expect("fixed width")),
            t_cost: u32::from_le_bytes(bytes[8..12].try_into().expect("fixed width")),
            p_cost: u32::from_le_bytes(bytes[12..16].try_into().expect("fixed width")),
        };
        kdf.validate()?;
        let mut salt = [0u8; SALT_LEN];
        salt.copy_from_slice(&bytes[16..32]);
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(&bytes[32..56]);
        Ok(Self { kdf, salt, nonce })
    }
}

/// An unlocked vault: plaintext entries plus the derived key.
pub struct VaultFile {
    pub vault: Vault,
    header: Header,
    key: Zeroizing<[u8; KEY_LEN]>,
}

impl VaultFile {
    /// Create an empty vault protected by `password`, with fresh salt and nonce.
    pub fn create(password: &str) -> Result<Self> {
        let header = Header::generate(initial_kdf());
        let key = derive_key(password, &header.salt, &header.kdf)?;
        Ok(Self {
            vault: Vault::new(),
            header,
            key,
        })
    }

    /// Decrypt and parse an existing vault.
    pub fn open(bytes: &[u8], password: &str) -> Result<Self> {
        let header = Header::decode(bytes)?;
        let key = derive_key(password, &header.salt, &header.kdf)?;
        let cipher = cipher(&key[..])?;
        let nonce = XNonce::from(header.nonce);
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    &nonce,
                    Payload {
                        msg: &bytes[HEADER_LEN..],
                        aad: &header.encode(),
                    },
                )
                .map_err(|_| {
                    Error::auth("could not decrypt vault: wrong master password or corrupted file")
                })?,
        );
        let vault = serde_json::from_slice(plaintext.as_slice())
            .map_err(|err| Error::run(format!("vault payload is corrupt: {err}")))?;
        Ok(Self { vault, header, key })
    }

    /// Re-encrypt the vault with a fresh nonce. The KDF salt is kept.
    pub fn seal(&mut self) -> Result<Vec<u8>> {
        self.header.nonce = random();
        let header_bytes = self.header.encode();

        let mut plaintext = serde_json::to_vec(&self.vault)?;
        pad(&mut plaintext);

        let cipher = cipher(&self.key[..])?;
        let nonce = XNonce::from(self.header.nonce);
        let result = cipher.encrypt(
            &nonce,
            Payload {
                msg: &plaintext,
                aad: &header_bytes,
            },
        );
        plaintext.zeroize();
        let ciphertext = result.map_err(|_| Error::run("encryption failed"))?;

        let mut out = Vec::with_capacity(header_bytes.len() + ciphertext.len());
        out.extend_from_slice(&header_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Derive a new key from `password` with a fresh salt.
    pub fn rotate_key(&mut self, password: &str) -> Result<()> {
        self.header.salt = random();
        self.key = derive_key(password, &self.header.salt, &self.header.kdf)?;
        Ok(())
    }
}

/// Metadata readable without the master password.
pub struct VaultMeta {
    pub format_version: u8,
    pub kdf: KdfParams,
}

pub fn inspect(bytes: &[u8]) -> Result<VaultMeta> {
    let header = Header::decode(bytes)?;
    Ok(VaultMeta {
        format_version: bytes[3] - b'0',
        kdf: header.kdf,
    })
}

/// KDF parameters for a new vault.
///
/// Test builds may opt into a cheap KDF with `PVM_TEST_FAST_KDF=1` so the
/// integration suite is not dominated by key derivation. Release builds always
/// use the full parameters; the choice is recorded in the vault header.
fn initial_kdf() -> KdfParams {
    #[cfg(debug_assertions)]
    if std::env::var_os("PVM_TEST_FAST_KDF").is_some() {
        return KdfParams {
            m_cost: 8 * 1024,
            t_cost: 1,
            p_cost: 1,
        };
    }
    KdfParams::default()
}

fn derive_key(password: &str, salt: &[u8], kdf: &KdfParams) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let params = Params::new(kdf.m_cost, kdf.t_cost, kdf.p_cost, Some(KEY_LEN))
        .map_err(|err| Error::run(format!("invalid Argon2 parameters: {err}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut key[..])
        .map_err(|err| Error::run(format!("key derivation failed: {err}")))?;
    Ok(key)
}

fn cipher(key: &[u8]) -> Result<XChaCha20Poly1305> {
    XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| Error::run("internal error: invalid key length"))
}

fn random<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    rand::rng().fill(&mut buf[..]);
    buf
}

fn pad(plaintext: &mut Vec<u8>) {
    let remainder = plaintext.len() % PAD_TO;
    if remainder != 0 {
        plaintext.resize(plaintext.len() + (PAD_TO - remainder), b' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now;

    const PASSWORD: &str = "correct horse battery staple";

    /// Cheap KDF so the unit suite stays fast; production uses `initial_kdf`.
    fn cheap_vault(password: &str) -> VaultFile {
        let header = Header::generate(KdfParams {
            m_cost: 8 * 1024,
            t_cost: 1,
            p_cost: 1,
        });
        let key = derive_key(password, &header.salt, &header.kdf).unwrap();
        VaultFile {
            vault: Vault::new(),
            header,
            key,
        }
    }

    fn sample() -> VaultFile {
        let mut file = cheap_vault(PASSWORD);
        file.vault.entries.insert(
            "github".into(),
            Entry {
                username: Some("octocat".into()),
                password: Some("hunter2".into()),
                url: Some("https://github.com".into()),
                notes: Some("work account".into()),
                totp: None,
                created_at: now(),
                updated_at: now(),
            },
        );
        file
    }

    #[test]
    fn roundtrip() {
        let mut file = sample();
        let sealed = file.seal().unwrap();
        let opened = VaultFile::open(&sealed, PASSWORD).unwrap();
        let entry = &opened.vault.entries["github"];
        assert_eq!(entry.username.as_deref(), Some("octocat"));
        assert_eq!(entry.password.as_deref(), Some("hunter2"));
        assert_eq!(entry.notes.as_deref(), Some("work account"));
    }

    #[test]
    fn ciphertext_hides_names_and_values() {
        let sealed = sample().seal().unwrap();
        for needle in [
            b"github".as_slice(),
            b"octocat",
            b"hunter2",
            b"work account",
        ] {
            assert!(
                !sealed.windows(needle.len()).any(|window| window == needle),
                "plaintext leaked into the vault file"
            );
        }
    }

    #[test]
    fn payload_is_padded_to_4kib() {
        let mut file = sample();
        let sealed = file.seal().unwrap();
        assert_eq!((sealed.len() - HEADER_LEN) % PAD_TO, 16); // 4 KiB + tag
    }

    #[test]
    fn wrong_password_is_rejected() {
        let sealed = sample().seal().unwrap();
        let err = match VaultFile::open(&sealed, "wrong password") {
            Ok(_) => panic!("vault decrypted with the wrong password"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("wrong master password"), "{err}");
    }

    #[test]
    fn tampering_is_detected() {
        let sealed = sample().seal().unwrap();

        let mut body = sealed.clone();
        let last = body.len() - 1;
        body[last] ^= 0x01;
        assert!(VaultFile::open(&body, PASSWORD).is_err());

        let mut header = sealed.clone();
        header[4] ^= 0x40; // memory cost -> different KDF, tag mismatch
        assert!(VaultFile::open(&header, PASSWORD).is_err());

        let truncated = &sealed[..HEADER_LEN];
        assert!(VaultFile::open(truncated, PASSWORD).is_err());
    }

    #[test]
    fn each_seal_uses_a_fresh_nonce() {
        let mut file = sample();
        let first = file.seal().unwrap();
        let second = file.seal().unwrap();
        assert_ne!(&first[32..56], &second[32..56]);
        assert_ne!(first, second);
    }

    #[test]
    fn rotation_changes_the_password() {
        let mut file = sample();
        file.rotate_key("a brand new passphrase").unwrap();
        let sealed = file.seal().unwrap();
        assert!(VaultFile::open(&sealed, PASSWORD).is_err());
        assert!(VaultFile::open(&sealed, "a brand new passphrase").is_ok());
    }

    #[test]
    fn inspect_needs_no_password() {
        let sealed = sample().seal().unwrap();
        let meta = inspect(&sealed).unwrap();
        assert_eq!(meta.format_version, 1);
        assert_eq!(meta.kdf.m_cost, 8 * 1024);
    }

    #[test]
    fn rejects_absurd_kdf_parameters() {
        let sealed = sample().seal().unwrap();

        let mut bytes = sealed.clone();
        bytes[4..8].copy_from_slice(&(4 * 1024 * 1024u32).to_le_bytes()); // 4 GiB
        assert!(inspect(&bytes).is_err());

        let mut bytes = sealed.clone();
        bytes[8..12].copy_from_slice(&0u32.to_le_bytes()); // zero iterations
        assert!(inspect(&bytes).is_err());

        let mut bytes = sealed.clone();
        bytes[12..16].copy_from_slice(&0u32.to_le_bytes()); // zero lanes
        assert!(inspect(&bytes).is_err());
    }

    #[test]
    fn rejects_a_short_header() {
        let sealed = sample().seal().unwrap();
        assert!(inspect(&sealed[..HEADER_LEN - 1]).is_err());
    }

    #[test]
    fn large_payload_roundtrip() {
        let mut file = cheap_vault(PASSWORD);
        let notes = "note text ".repeat(10_000);
        file.vault.entries.insert(
            "big".into(),
            Entry {
                username: None,
                password: Some("pw".into()),
                url: None,
                notes: Some(notes.clone()),
                totp: None,
                created_at: 0,
                updated_at: 0,
            },
        );
        let sealed = file.seal().unwrap();
        assert_eq!((sealed.len() - 72) % PAD_TO, 0);

        let opened = VaultFile::open(&sealed, PASSWORD).unwrap();
        assert_eq!(
            opened.vault.entries["big"].notes.as_deref(),
            Some(notes.as_str())
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(inspect(b"definitely not a vault").is_err());
        assert!(inspect(b"PVM2").is_err());
    }
}
