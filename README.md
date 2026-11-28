# pvm — a small, encrypted password manager

`pvm` — short for *password vault manager* — keeps every login in one file,
encrypted with XChaCha20-Poly1305. The key
is derived from your master password with Argon2id. There is no daemon, no
database, no network access, and no plaintext on disk. It is one program with two
surfaces: run `pvm` for the desktop window, or `pvm <command>` for the CLI. Both
drive the same engine.

```
$ pvm add github --username you --url https://github.com --generate
Added 'github'.
kR7#vQ2m!wZ9pLx4tN8bY6sD

$ pvm list
NAME    USERNAME  URL                   TOTP
github  you       https://github.com

$ pvm copy github
Copied password for 'github' to the clipboard (cleared in 30s).
```

## Releases

Release builds run in GitHub Actions, not on a workstation. Push a `v*` tag (or
run the **Release** workflow manually with a tag) and CI produces the lean CLI
tarball plus the `.deb`, `.rpm` and `.AppImage`, as a draft release:

```sh
git tag v0.2.0 && git push origin v0.2.0
gh workflow run release.yml -f tag=v0.2.0
```

Artifacts are unsigned for now. See [`docs/releasing.md`](docs/releasing.md) for
the artifact list, signing secrets and the Android plan.

## Features

- Argon2id key derivation, XChaCha20-Poly1305 authenticated encryption
- Whole-vault encryption: entry names and usernames are secret too
- Password generator with ambiguity/symbol controls
- TOTP codes (RFC 6238), including `otpauth://` URIs
- Clipboard copy with automatic clearing
- Atomic writes, `0600` files, `0700` data directory, advisory locking
- Desktop UI (Tauri) with multiple local accounts, each with its own vault
- One binary for both surfaces: no arguments opens the window, subcommands are the
  CLI; `--no-default-features` drops the GUI and its toolchain entirely
- No runtime dependencies (clipboard uses `wl-copy`, `xclip`, `xsel`, `pbcopy` or
  `clip.exe` if present)


## Install

```sh
cd ~/Projects/pvm
cargo install --path .                        # CLI + desktop window
cargo install --path . --no-default-features  # CLI only, no GTK/WebKit
```

The binary is `pvm`. On Linux the default build needs the Tauri toolchain
(`webkit2gtk-4.1`, `gtk3`, `libsoup3`, `librsvg`); the `--no-default-features`
build does not link any of it. Both keep the vault at
`$XDG_DATA_HOME/pvm/vault.pvm` (`~/.local/share/pvm/vault.pvm` by default)
unless `--vault` or `PVM_VAULT` says otherwise.

## Desktop window

`pvm` with no arguments opens the desktop window; `pvm gui` does the same
explicitly. It is the same binary and the same engine as the CLI — the Tauri
commands in `src/gui.rs` only marshal arguments — so a vault written by one
surface is read by the other with no import step.

```sh
cargo run                       # development window
cargo tauri dev                 # same, with Tauri's dev tooling
cargo tauri build               # bundled app (deb/rpm/AppImage)
cargo install --path . --no-default-features   # build without the window
```

`cargo tauri` comes from `cargo install tauri-cli --locked`. The interface is
plain HTML/CSS/JS in `web/`; fonts are bundled and there is no Node build step.
The Tauri configuration is `tauri.conf.json` at the repository root.

If you would rather build the interface in another stack, `pvm-ffi` exposes the
same engine over a small C ABI (see `crates/pvm-ffi/README.md`).

The desktop app:

- supports several local accounts on one device, each identified by an email
  address or username and protected by its own master password
- keeps each account in its own vault file, with an account picker and switching
  from the unlock screen or settings
- holds the decrypted vault in memory only while unlocked, and locks after five
  minutes of inactivity (or with `Ctrl/Cmd+L`)
- copies fields to the clipboard with a 30-second clear
- shows live TOTP codes and a password generator
- notices when another process has replaced the vault file and refuses to
  overwrite it instead of silently clobbering the newer version

### Accounts

Profiles are local: there is no server, no email verification and no sync. Each
account is a separate vault with its own master password.

- New accounts live in `$XDG_DATA_HOME/pvm/accounts/<id>/vault.pvm`.
- `$XDG_DATA_HOME/pvm/accounts.json` maps account names to vault paths.
- On first launch, an existing `$XDG_DATA_HOME/pvm/vault.pvm` is registered as
  the **Local vault** account without moving or rewriting it.
- Setting `PVM_VAULT` disables profiles and opens exactly that one file, as
  before.
- The CLI does not have an account picker. To use a profile from the CLI, copy
  its path from the app's settings and run `pvm --vault <path> ...`:

  ```sh
  pvm --vault ~/.local/share/pvm/accounts/<id>/vault.pvm list
  ```

Account names and vault paths in `accounts.json` are stored in plaintext so the
picker can show them before anything is unlocked. The vault contents and master
passwords remain encrypted. The file is written `0600` in a `0700` directory.

![pvm account picker](docs/accounts.png)

The webview keeps the entry it is showing in memory so it can display and copy
it, and the Rust side keeps the unlocked vault until you lock. Nothing is written
to browser storage, and there is no network access.

Keyboard: `Ctrl/Cmd+K` search, `Ctrl/Cmd+N` new entry, `Ctrl/Cmd+L` lock,
`Esc` close a dialog or cancel an edit.

![pvm unlock screen](docs/unlock.png)

![pvm vault view with a live TOTP code](docs/vault.png)

Linux builds need `webkit2gtk-4.1`, `gtk3`, `libsoup3` and `librsvg`.
The hardened permissions, locking and atomic-write behavior is implemented and
tested on Unix; treat Windows/macOS builds as less tested.


## Quick start

```sh
pvm init
pvm add github --username you --url https://github.com --generate -l 24
pvm show github                 # full entry, password included
pvm copy github                 # password to the clipboard
pvm copy github --field username
pvm totp github                 # current 6-digit code
pvm ls
pvm edit github --notes "2FA enabled" --generate
pvm rm github                   # asks for confirmation
pvm passwd                      # re-encrypt under a new master password
```

Use `pvm <command> --help` for every option.

## Commands

| Command | Purpose |
| --- | --- |
| `init` | Create a new vault (refuses to overwrite an existing one) |
| `add <name>` | Add an entry; prompts for a password unless `--generate` or `--password-stdin` |
| `list` / `ls` | Aligned table, or `--json` for scripts |
| `show <name>` / `get` | Full entry; `--field` for one raw value, `--json` for the whole entry |
| `copy <name>` / `cp` | Copy a field (default: password), `--clear-after SECS` (default 30, `0` = keep) |
| `edit <name>` | Change fields, rename, or replace the password (`--password`, `--generate`, `--password-stdin`) |
| `remove <name>` / `rm` | Delete an entry; `--yes` skips confirmation |
| `passwd` | Change the master password (fresh salt and key) |
| `generate` / `gen` | Standalone generator; `-n` count, `-l` length, `--no-symbols`, `--no-ambiguous` |
| `totp <name>` | Print the current TOTP code |
| `info` | Show format, KDF parameters, size, mode and mtime **without** unlocking |

Names are unique. `show`, `edit`, `remove`, `copy` and `totp` accept an exact
name, a case-insensitive name, or an unambiguous case-insensitive prefix.
`--field` accepts `username`, `password`, `url`, `notes`, `totp`.

Data goes to stdout, status messages to stderr, so this works:

```sh
export PVM_MASTER_PASSWORD='…'        # see the warning below
token=$(pvm show github --field password)
pvm generate -n 5 -l 32 --no-ambiguous
```

## Environment

| Variable | Meaning |
| --- | --- |
| `PVM_VAULT` | Vault path (same as `--vault`); in the desktop app this disables local profiles and opens only that file |
| `PVM_MASTER_PASSWORD` | Master password, for non-interactive use |
| `PVM_NEW_MASTER_PASSWORD` | New password for `pvm passwd` only |

`PVM_MASTER_PASSWORD` is convenient for scripts and CI, but environment
variables are readable by other processes of the same user (and may be logged).
Prefer the interactive prompt on a machine you actually use.

Exit codes: `0` success, `1` runtime/decryption error, `2` usage error.

## Security design

### Threat model

An attacker who obtains the vault file learns nothing without guessing the
master password. The file contains no names, usernames, passwords, notes or TOTP
secrets in plaintext.

In the desktop app, `accounts.json` reveals the account names and vault paths
(not their contents) so the picker can work before unlock. Treat that file as
metadata, not as part of the encrypted payload.

### Cryptography

- **KDF:** Argon2id, 64 MiB memory, 3 iterations, 1 lane, 16-byte random salt.
  Parameters are stored in the header so vaults stay readable if defaults
  change. Header-supplied parameters are bounded (≤ 256 MiB) before use.
- **Encryption:** XChaCha20-Poly1305 with a 24-byte random nonce per write. The
  entire clear-text header (magic, KDF parameters, salt, nonce) is passed as
  associated data, so tampering with it — including downgrading the KDF — is
  detected.
- **Integrity:** Any modification, truncation or corruption of the file causes
  a hard authentication failure. There is no "best effort" decryption.
- **Padding:** the JSON payload is padded with spaces to a multiple of 4 KiB, so
  the file size reveals only a size bucket, not the exact entry count.
- **Nonces:** fresh random nonce on every write; the salt is rotated on
  `pvm passwd`.

### File format (PVM1)

```
offset  size  field
     0     4  magic "PVM1"
     4     4  Argon2 memory cost, KiB (LE u32)
     8     4  Argon2 iterations (LE u32)
    12     4  Argon2 parallelism (LE u32)
    16    16  salt
    32    24  nonce
    56     …  XChaCha20-Poly1305 ciphertext || 16-byte tag
```

The plaintext is `{"version":1,"entries":{"<name>":{...}}}` as JSON. Contents are
not part of the security boundary — they are only ever decrypted in memory.

### Operational hardening

- Vault written `0600`; data directory created `0700` (each missing component).
- Atomic save: write a `0600` temp file in the same directory, `fsync`, rename,
  then `fsync` the directory. A crash leaves the old or new vault, never half a
  file.
- An advisory `flock` (`<vault>.lock`) serializes read-modify-write cycles, so
  parallel `pvm add` calls cannot silently overwrite each other. Read commands
  work from read-only media (a backup on a read-only mount, a `chmod 500`
  directory): the lock file is opened read-only when it cannot be created, or
  skipped when it is absent. Writes still require a writable directory.
- A warning is printed if the vault is readable by other users.
- Secrets are zeroized on drop (`zeroize`), but memory is **not** `mlock`ed:
  swap, hibernation, a core dump, or a compromised host can still expose them.

### Not protected against

- A weak master password. Argon2id raises the cost of each guess; it cannot make
  `password123` safe. Use a long passphrase (a password manager for the password
  manager is fine).
- A compromised machine: a keylogger, malicious `pvm` binary, root, or
  instrumented process can read the password and the decrypted vault.
- Rollback: an attacker with write access can restore an older copy of the
  vault. There is no monotonic counter or remote state.
- Clipboard snooping during the copy window (mitigated by auto-clearing after
  30 s), including clipboard history managers.
- Memory images: secrets are zeroized after use but not `mlock`ed. Swap,
  hibernation, or a core dump can capture them.
- A hung or compromised webview: the five-minute auto-lock runs in the webview.
  If the renderer stops responding, the Rust session remains until the process
  exits. Lock explicitly with `Ctrl/Cmd+L`.
- Secure deletion: atomic replacement leaves old ciphertext blocks on disk;
  backups and filesystem snapshots may retain them.
- TOTP compatibility: codes are HMAC-SHA-1 and `digits` must be 4–9. The
  `algorithm` parameter in `otpauth://` URIs is ignored, so SHA-256/512 TOTP
  secrets will not produce the expected code.

### Backups

For a single-vault setup, the vault file plus the master password is the whole
state. With desktop profiles, back up `accounts.json` together with the
`accounts/` directory: each vault still decrypts with its own master password,
but the registry holds the name-to-path mapping. `pvm passwd` rekeys only the
current vault: backup copies keep working with the old password.

### Why not SQLite?

SQLite is the right tool when you need random-access updates over many records.
For a personal credential store it adds risk without benefit:

| | Encrypted JSON blob | SQLite / SQLCipher |
| --- | --- | --- |
| Protection | Whole-file AEAD; plaintext never touches disk | Page-level encryption; stock SQLite would store secrets in clear |
| Metadata | Only total size (padded) | Page count, freelist, schema; WAL/SHM files |
| Integrity | Single tag over everything | Per-page tags; truncation/rollback remain |
| Audit surface | Argon2id + one AEAD call | C library + SQLCipher configuration |
| Cost | Full re-encrypt per write (≈1 ms here) | Random access |

The vault is a few kilobytes, writes are rare, and one process at a time is the
norm — a single authenticated blob is simpler and easier to verify.

## Development

```sh
cargo test --workspace                      # core + engine + CLI + FFI
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The repository is a workspace:

| crate | contents |
| --- | --- |
| `crates/pvm-core` | PVM1 format, Argon2id/XChaCha20-Poly1305, atomic storage, generator, TOTP, clipboard |
| `crates/pvm-engine` | accounts, unlocked session, validation, entry mutations, use cases and DTOs |
| `crates/pvm-ffi` | C ABI (JSON in/out) for non-Rust interfaces, with C and Python smoke tests |
| `.` (`src/`) | the `pvm` CLI: clap, prompts, tables, machine output |
| `web/`, `tauri.conf.json`, `capabilities/`, `icons/` | the desktop window bundled into the same binary |

Interfaces own presentation only. Anything that touches the vault — locking,
sealing, name resolution, duplicate detection, account bookkeeping — must go
through `pvm-engine`; `pvm-core` holds the cryptographic primitives underneath
it.

The suite covers the file format, tamper detection, KDF parameter validation,
RFC 6238 TOTP vectors, generator properties, exit codes, permissions, umask
handling, interrupted/tampered vaults, concurrent writers, and the full CLI
lifecycle (67 tests in `pvm-core` + the CLI), plus 16 engine tests for accounts,
sessions, change detection and entry CRUD, and 4 tests for the FFI dispatcher.

The desktop surface has no logic of its own: `src/gui.rs` (compiled under the
default `gui` feature) holds one adapter per command, so its behaviour is
covered by the engine suite. Its interface is plain HTML/CSS/JS in `web/` and
its Tauri configuration is `tauri.conf.json` at the root. Build the lean CLI
with `cargo test --workspace --no-default-features` when GTK/WebKit is not
available.

`crates/pvm-ffi/smoke/run.sh` builds the C library and drives it from C and
Python as an end-to-end check of the ABI.

For UI inspection, debug builds register `tauri-plugin-mcp-bridge` on
`127.0.0.1:9223` for the
[Tauri MCP server](https://github.com/hypothesi/mcp-server-tauri). The dev CSP
allows the bridge's injected helper scripts; release builds keep the strict CSP
and never register the plugin.


Debug builds honor `PVM_TEST_FAST_KDF=1` to use 8 MiB / 1 iteration so the
integration suite runs in seconds. Release builds ignore it and always create
vaults with the production parameters.
