# pvm fix plan and status

Status: **proposed — not started**
Date: 2026-11-26
Baseline: `fb9292b` (initial commit), working tree clean

> Layout note (engine split): the core moved to `crates/pvm-core/` and the
> CLI's vault plumbing to `crates/pvm-engine/`. Line references below predate
> that move; the defects themselves are still open. `src/commands.rs` is now
> presentation over `VaultService`.

## Status snapshot

The code compiles, is clean under clippy/fmt, and its test suites pass:

- Core + CLI + edge: **67 tests pass** (`PVM_TEST_FAST_KDF=1 cargo test`)
- GUI backend: **7 tests pass** (`cargo test --manifest-path gui/src-tauri/Cargo.toml`)
- `cargo clippy --all-targets -- -D warnings` (both crates): clean
- `cargo fmt --check` (both crates): clean
- Manual CLI/clipboard/permission checks behaved as documented.

Two confirmed defects and two small consistency issues remain.

## Checklist

- [x] **A** — TOTP `digits=10` overflow (panic / wrong code)
- [x] **B** — read-only vault locations are unreadable
- [ ] **C** — `pvm passwd` reuses the old master password from the environment
- [ ] **D** — names that differ only by case can be added
- [ ] **E** — optional hardening (exact clobber check, bounded reads, clipboard docs)

---

## A. TOTP `digits` overflow — `src/totp.rs`

**Status: done.** `digits` is capped at 4–9 and the modulus is computed in
`u64`, with unit and CLI regression tests.

**Root cause:** `parse()` accepts `digits` up to 10, `code()` computes
`10u32.pow(digits)`; `10^10` overflows `u32` (panic in debug, wrap to
`1410065408` in release).

Reproduction:

```sh
pvm add ten --totp 'otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=10' --generate
pvm totp ten   # thread 'main' panicked: attempt to exponentiate with overflow (exit 101)
```

**Change 1 — validate to a safe range** (`src/totp.rs:76`):

```rust
/// RFC 4226 truncates to 31 bits, so 9 digits is the practical maximum.
const MAX_DIGITS: u32 = 9;

if !(4..=MAX_DIGITS).contains(&digits) {
    return Err(Error::run(format!(
        "TOTP digits must be between 4 and {MAX_DIGITS}"
    )));
}
```

**Change 2 — remove the overflow class entirely** (`src/totp.rs:108`):

```rust
let modulus = 10u64.pow(spec.digits);
let value = u64::from(binary) % modulus;
```

`format!("{value:0width$}")` is unchanged.

**Tests** (`src/totp.rs` tests):

- `parse(...digits=10)` is `Err`; `digits=0`, `3`, `11` are `Err`.
- For every `d in 4..=9`, `parse` accepts and `code(&spec, 59).0` has length `d`,
  all ASCII digits.
- Keep the RFC 6238 vectors untouched.

**CLI regression test** (`tests/cli.rs` or `tests/edge.rs`):

- `add bad --totp '...&digits=10' --generate` exits `1` with the new message and
  `list --json` is still `[]`.

**Docs:** `README.md:251-253` — add that `digits` must be 4–9 next to the
existing `algorithm` caveat.

**Behavior change:** an already-stored 10-digit secret now fails cleanly at
`pvm totp` / the GUI code display instead of panicking. No format change.

---

## B. Reads from read-only locations — `src/store.rs`

**Status: done.** Shared locks fall back to a read-only open, then to an
unlocked read when no lock file exists; regression tests cover both cases.

**Root cause:** `lock()` always opens `<vault>.lock` with `read+write+create`.
In a read-only directory with no pre-existing lock file, even `pvm info` fails
with `EACCES`.

Reproduction:

```sh
cp vault.pvm /mnt/backup/
chmod 500 /mnt/backup
PVM_VAULT=/mnt/backup/vault.pvm pvm info
# pvm: could not open lock file: Permission denied (os error 13)
```

With a `.lock` file already present it works (verified).

**Design:** keep the current path for normal locations; for **shared** locks
only, degrade in this order:

1. open lock file rw/create (current behavior);
2. on `PermissionDenied` / `ReadOnlyFilesystem`, open an existing lock file
   read-only;
3. if that also fails, read without a lock.

Exclusive locks keep failing loudly — a writer cannot work there anyway.
Reads are snapshot-safe because writes only ever replace the file by atomic
rename.

**Code shape**:

```rust
pub struct VaultLock {
    _file: Option<File>, // None: read-only fallback without a lock
}

fn is_read_only_location(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
    )
}

pub fn lock(path: &Path, exclusive: bool) -> Result<VaultLock> {
    // ... existing_target + ensure_dir unchanged ...

    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".lock");
    let lock_path = Path::new(&lock_path);

    let opened = match open_lock_file(lock_path, /*create=*/ true) {
        Ok(file) => (Some(file), /*best_effort=*/ false),
        Err(err) if !exclusive && is_read_only_location(&err) => {
            match open_lock_file(lock_path, /*create=*/ false) {
                Ok(file) => (Some(file), true),
                Err(_) => (None, true),
            }
        }
        Err(err) => return Err(Error::run(format!("could not open lock file: {err}"))),
    };
    // Lock; on failure, error unless best_effort (then proceed lockless).
}
```

`open_lock_file` extracts the existing `OpenOptions` block so the rw and ro
variants share the `0600` mode setup. `File::lock_shared()` on an `O_RDONLY`
fd works on Unix, and `ErrorKind::ReadOnlyFilesystem` is stable in this
toolchain.

**Tests** (`tests/edge.rs`, `#[cfg(unix)]`):

1. *Lock file is read-only, directory writable*: create `vault.pvm.lock` as
   `0400`, run `list`; must succeed via the ro fallback.
2. *Directory read-only, no lock file*: copy **only** `vault.pvm` into
   `backup/`, `chmod 0500`:
   - `list`, `show`, `info` succeed and show the entry;
   - `add` exits `1` and the vault bytes are unchanged;
   - probe with `fs::write(ro.join(".probe"))` first; if it succeeds
     (root/ACL), skip;
   - use an RAII guard that restores `0700` in `Drop`, declared *after*
     `Vault`, so it runs before `Vault::drop`’s `remove_dir_all`.

**Docs:** README Operational hardening / Backups — read commands work on
read-only media; writes require a writable directory.

**Related, out of scope:** the GUI registry (`open_registry`) also opens
`accounts.json.lock` rw for list/info. Only matters if `$XDG_DATA_HOME` is
read-only; leave it and note it.

---

## C. `pvm passwd` env fallback — `src/pass.rs` + `src/commands.rs`

**Root cause:** `new_master_password()` falls back to `PVM_MASTER_PASSWORD`, so
`passwd` without `PVM_NEW_MASTER_PASSWORD` tries to use the old password as the
new one and errors “same as the old one”.

**Change:** split the two use cases.

```rust
/// For `init`: PVM_MASTER_PASSWORD, else the normal new-password path.
pub fn initial_master_password() -> Result<Zeroizing<String>> {
    if let Some(password) = env_password(ENV_PASSWORD)? {
        validate_master(&password)?;
        return Ok(password);
    }
    new_master_password()
}

/// For `passwd`: PVM_NEW_MASTER_PASSWORD or an interactive prompt.
pub fn new_master_password() -> Result<Zeroizing<String>> {
    if let Some(password) = env_password(ENV_NEW_PASSWORD)? {
        validate_master(&password)?;
        return Ok(password);
    }
    require_terminal("set PVM_NEW_MASTER_PASSWORD or run pvm from a terminal")?;
    // existing double prompt ...
}
```

- `cmd_init` (`src/commands.rs:142`) uses `initial_master_password()`.
- `cmd_passwd` (`src/commands.rs:479`) keeps `new_master_password()`.
- `master_password()` (unlock/old password) unchanged.

**Tests:** extend `tests/edge.rs:571` — `passwd` with only
`PVM_MASTER_PASSWORD` and non-tty stdin exits `1`, stderr mentions
`PVM_NEW_MASTER_PASSWORD`, and the vault bytes are unchanged. Existing
`PVM_NEW_MASTER_PASSWORD` tests continue to pass.

**Docs:** clarify the environment table (`README.md:165-170`):
`PVM_MASTER_PASSWORD` unlocks/initialises; `PVM_NEW_MASTER_PASSWORD` is only
for `passwd`.

---

## D. Case-insensitive name uniqueness — `src/util.rs`, commands, GUI

**Root cause:** duplicate checks are exact-key, so `GitHub` and `github` can
coexist; then `show GITHUB` is ambiguous. Tests currently only cover exact
duplicates.

Reproduction (verified):

```sh
pvm add GitHub --generate
pvm add github --generate   # succeeds today
pvm show GITHUB             # ambiguous; it matches: GitHub, github
```

**Change:** one shared helper in `src/util.rs`:

```rust
/// An existing entry whose name equals `name` case-insensitively,
/// ignoring `except` (the entry currently being renamed).
pub fn ci_conflict<'a>(
    entries: &'a BTreeMap<String, Entry>,
    name: &str,
    except: Option<&str>,
) -> Option<&'a String> {
    let needle = name.to_lowercase();
    entries.keys().find(|key| {
        Some(key.as_str()) != except && key.to_lowercase() == needle
    })
}
```

- `cmd_add` (`src/commands.rs:162`): replace `contains_key` with `ci_conflict`;
  keep the message pointing at the existing name.
- `cmd_edit` rename (`src/commands.rs:424`): replace `contains_key(&final_name)`
  with `ci_conflict(..., &final_name, Some(&name))`. This also handles legacy
  vaults that already contain case variants.
- GUI `save_entry` (`gui/src-tauri/src/lib.rs:772-777`): replace both exact
  checks with one `ci_conflict(&entries, &name, Some(&key))`.
- Leave `util::resolve` as is — existing vaults with variants remain readable;
  only creating new collisions is blocked.
- Update README: names are unique (case-insensitively).

**Tests:** unit tests for `ci_conflict` (match, no match, self-exclusion,
legacy duplicate); CLI test (add `GitHub` then `github` fails; rename onto an
existing case variant fails; rename to a case variant of itself succeeds).

---

## E. Optional hardening

1. **Exact clobber detection in the GUI** — replace `Fingerprint { len,
   modified }` with the last sealed bytes:
   - `Session` gains `last_bytes: Vec<u8>`;
   - fill it in `unlock_vault` (bytes read), `create_account` / `init_vault`
     (bytes written), and `save_session`;
   - in `save_entry` / `delete_entry`, after taking the exclusive lock, compare
     `fs::read(&path)` to `session.last_bytes`; mismatch →
     `changed_on_disk()`. Remove the pre-lock fingerprint check;
   - `change_master_password` updates `last_bytes` after writing.
   - Makes the README’s “refuses to overwrite” claim exact, removes the
     mtime-resolution caveat, costs one small file read. Unit-test the
     comparison with two same-length, different contents.
2. **Bound the reads** — `store::read` rejects files above a generous cap
   (e.g. 64 MiB) using `metadata().len()` before `fs::read`;
   `read_password_stdin` reads at most ~1 MiB. Optional.
3. **Clipboard** — document that auto-clear is best-effort (the detached `sh`
   cannot report failure), or that a later copy within the window is cleared by
   the earlier timer. Code change not recommended.

---

## Sequence and verification

One commit per item, in this order: **A → B → C → D → E (optional)**; fold docs
into the relevant commit. Run focused tests after each, full matrix at the end.

```sh
PVM_TEST_FAST_KDF=1 cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check

cargo test --manifest-path gui/src-tauri/Cargo.toml
cargo clippy --manifest-path gui/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path gui/src-tauri/Cargo.toml --check
```

Create a throwaway vault for each manual check, e.g.:

```sh
export PVM_TEST_FAST_KDF=1 PVM_MASTER_PASSWORD='correct horse battery staple'
export PVM_VAULT="$(mktemp -d)/vault.pvm"
```

Manual acceptance:

```sh
# A: clean failure, no panic
pvm add ten --totp 'otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=10' --generate   # exit 1

# B: read-only media
cp vault.pvm /mnt/ro/ && chmod 500 /mnt/ro
PVM_VAULT=/mnt/ro/vault.pvm pvm list
PVM_VAULT=/mnt/ro/vault.pvm pvm info

# C: no silent old-as-new
PVM_MASTER_PASSWORD='...' pvm passwd   # exit 1, mentions PVM_NEW_MASTER_PASSWORD

# D: case collision
pvm add GitHub --generate && pvm add github --generate   # second exits 1
```

Update the “62 tests” / “seven tests” counts in `README.md:288-293` after adding
new cases.

## Risks

- **A:** rejects `digits=10` at input time; an existing such entry fails cleanly
  at code generation. No format change.
- **B:** no on-disk behavior change; locking is only degraded where the medium
  cannot be written.
- **C:** CLI-only UX change; scripts using `PVM_MASTER_PASSWORD` for `passwd`
  must set `PVM_NEW_MASTER_PASSWORD`.
- **D:** blocks new case-variant duplicates; existing vaults remain readable.
- **E:** GUI-only, in-memory change; no format or IPC contract change.
