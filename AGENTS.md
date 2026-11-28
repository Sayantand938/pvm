# AGENTS.md

Guidance for AI coding agents working in this repository.

## What this is

`pvm` is a local-first, encrypted password manager. A workspace of Rust crates
holds all behaviour, and every interface is a shell around it:

- `pvm-core` — vault format, cryptography, storage, generator, TOTP, clipboard
- `pvm-engine` — accounts, unlocked session, validation, entry mutations, use
  cases and DTOs (the crate a new UI should target)
- `pvm-ffi` — stable C ABI (JSON in/out) for C#, Dart/Flutter, Python, C, ...
- `.` (`pvm`) — one binary with two surfaces: the Tauri window (`src/gui.rs`,
  compiled under the default `gui` feature) and the clap CLI (`src/commands.rs`)

There is no daemon, no database, no network access, and no plaintext on disk.

## Layout

```
Cargo.toml        workspace + the `pvm` package (CLI + window)
build.rs          runs `tauri_build` only when the `gui` feature is on
tauri.conf.json   window, CSP, bundle metadata
capabilities/     Tauri permissions (core:default + debug MCP bridge)
icons/            bundle icons
web/              plain HTML/CSS/JS interface (no Node build step)
crates/pvm-core/
  vault.rs        PVM1 format, Argon2id, XChaCha20-Poly1305, padding
  store.rs        atomic writes, permissions, advisory flock
  generator.rs    password generator
  totp.rs         RFC 6238 TOTP + otpauth:// parsing + base32
  clipboard.rs    wl-copy/xclip/xsel/pbcopy/clip.exe integration
  paths.rs        XDG/tilde path resolution
  util.rs         time formatting, entry-name resolution
  error.rs        error taxonomy (Usage / Auth / Run)
crates/pvm-engine/
  engine.rs       Engine: accounts, session, every use case
  service.rs      VaultService: transactional read/write for stateless CLIs
  accounts.rs     accounts.json, profile migration
  session.rs      unlocked vault + fingerprint (change detection)
  mutate.rs       insert / replace / remove rules
  validate.rs     names, identifiers, master passwords, URLs
  types.rs        camelCase DTOs shared by Tauri and the C ABI
  launcher.rs     opening http/https links
crates/pvm-ffi/   C ABI (cdylib + staticlib), include/pvm.h, smoke tests
src/
  main.rs         no arguments -> window, otherwise clap -> commands::run
  cli.rs          clap definitions (includes `gui`)
  commands.rs     CLI presentation over VaultService
  gui.rs          Tauri adapters behind `#[cfg(feature = "gui")]`
  pass.rs         password prompting and env overrides
tests/            CLI integration tests (same package as the binary)
docs/             screenshots referenced by README
```

## Build, test, lint

From the repository root:

```sh
PVM_TEST_FAST_KDF=1 cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

C ABI smoke tests (C and Python, against the real shared library):

```sh
crates/pvm-ffi/smoke/run.sh
```

Debug builds honor `PVM_TEST_FAST_KDF=1` (8 MiB / 1 iteration) so integration
tests run in seconds. Release builds ignore it and always use production KDF
parameters.

The desktop window is part of the same package, so the commands above cover it.
On a machine without GTK/WebKit, build and test the lean CLI instead:

```sh
cargo check --no-default-features
PVM_TEST_FAST_KDF=1 cargo test --workspace --no-default-features
cargo clippy --no-default-features --all-targets -- -D warnings
```

Running the window needs `cargo tauri` (from `cargo install tauri-cli --locked`)
and, on Linux, `webkit2gtk-4.1`, `gtk3`, `libsoup3`, `librsvg`.

Debug builds also register `tauri-plugin-mcp-bridge` on `127.0.0.1:9223` for
the [Tauri MCP server](https://github.com/hypothesi/mcp-server-tauri), used for
AI-assisted UI inspection and DOM snapshots. It is never registered in release
builds (`#[cfg(debug_assertions)]`), and it must stay bound to localhost. The
`devCsp` allows inline scripts and `dangerousDisableAssetCspModification` stops
Tauri from adding a script nonce, because the bridge injects helper scripts as
inline DOM script elements. The release `csp` must stay strict.

For manual checks, use a throwaway vault:

```sh
export PVM_TEST_FAST_KDF=1 PVM_MASTER_PASSWORD='correct horse battery staple'
export PVM_VAULT="$(mktemp -d)/vault.pvm"
```

## Invariants — do not break these

- **One implementation.** Crypto, KDF, file format, generator and TOTP live in
  `pvm-core`; accounts, sessions, locking policy, validation and entry mutation
  live in `pvm-engine`. Never duplicate either in `src/` or `pvm-ffi`: those are
  presentation and marshalling only.
- **Engine is the product boundary.** A new interface (C#, Flutter, web) must be
  able to use `pvm-engine` or the `pvm-ffi` C ABI without reading `src/`. If a
  use case needs logic that is not in the engine yet, add it there first.
- **FFI stability.** `pvm_call` request/response JSON and the `pvm.h` symbols are
  a public contract. Bump `ABI_VERSION` for incompatible changes and keep replies
  free of secrets that the operation does not need. `pvm_call` must never return
  NULL, including on panic.
- **One binary.** The GUI must stay behind the default-on `gui` feature so
  `--no-default-features` remains a headless CLI with no GTK/WebKit link. Do not
  split the desktop app into a second crate or binary.
- **Releases are built in CI.** `.github/workflows/release.yml` builds the CLI
  tarball and the Linux bundles on tag pushes and manual dispatch, and opens a
  draft release. Never add release-only build steps that only work on a
  workstation. The version comes from the tag (rewritten into
  `[workspace.package]` and `tauri.conf.json`), so keep those two in sync and
  documented in `docs/releasing.md`. Artifacts are unsigned; Android signing is
  a documented TODO, not a hidden switch.
- **CLI is transactional, GUI is session-based.** The CLI uses
  `VaultService::{read,write,rewrite}` so read-modify-write happens under one
  exclusive lock; the desktop app uses `Engine`'s in-memory session and its
  fingerprint check. Do not move one model into the other.
- **Format.** PVM1 is: magic `PVM1`; Argon2 m/t/p costs (LE u32); 16-byte salt;
  24-byte nonce; ciphertext + 16-byte tag. The whole clear-text header is AEAD
  associated data. The JSON payload is padded with spaces to a 4 KiB multiple.
  Any layout change requires a version bump and a migration story.
- **Bounded header input.** KDF parameters read from a vault header are
  untrusted; keep the `MAX_*` bounds in `vault.rs` before allocating/deriving.
- **Fresh nonces.** Every seal uses a new random nonce; `passwd` rotates the
  salt. Do not reuse a nonce with the same key.
- **Atomic writes only.** Temp file `0600` in the same directory, `fsync`,
  `rename`, then `fsync` the directory. Never truncate or rewrite the vault in
  place. Keep vault files `0600` and created directories `0700`.
- **Serialize read-modify-write.** Writers hold `store::lock(path, true)` across
  read → modify → save. Do not add a write path that bypasses it.
- **Secrets.** Entry values and derived keys use `Zeroize`/`Zeroizing`; keep
  that discipline for new secret-holding types. Do not log or include secrets
  in error messages.
- **CLI contract.** Data goes to stdout, status/warnings to stderr. Exit codes:
  `0` success, `1` runtime/decryption error, `2` usage error. Machine output
  (`--json`, `--field`) must stay clean.
- **GUI security.** Keep the Tauri capability list to `core:default` plus
  `mcp-bridge:default` for the debug-only MCP bridge; do not add other
  permissions without justification. Keep the restrictive CSP and
  `withGlobalTauri`. No remote origins, no browser storage, no `innerHTML` with
  user data (the `html:` helper is for static markup only), and `open_url`
  stays restricted to `http`/`https`.
- **Webview data flow.** Passwords necessarily cross the IPC boundary and live
  in the webview while unlocked; do not persist them to disk or browser
  storage.

## Conventions

- Rust edition 2024; rustfmt defaults; clippy must stay clean with
  `-D warnings`.
- User-facing errors are lowercase sentence fragments in the CLI
  (`Error::usage` / `Error::run`) and capitalized sentences in the GUI.
- Keep validation in shared helpers (`pvm_engine::validate::{normalize_name,
  clean, normalize_identifier, validate_master_password, validate_url}`,
  `totp::normalize`) instead of re-implementing it per command. If PLAN.md's
  case-insensitive uniqueness fix lands, use the shared `ci_conflict` helper.
- Prefer adding regression tests with every bug fix. Unix-only tests use
  `#[cfg(unix)]`; tests that depend on permissions must skip when running as
  root or where ACLs bypass the mode bits.
- Update `README.md` together with behavior changes, including the test counts
  in the Development section.
- `PLAN.md` tracks open work and known defects; update its checklist when a fix
  lands.

## Known defects / current work

See `PLAN.md`. The open items are the TOTP `digits` overflow, read-only vault
locations, the `passwd` env fallback, case-insensitive name uniqueness, and
optional GUI hardening.
