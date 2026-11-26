# AGENTS.md

Guidance for AI coding agents working in this repository.

## What this is

`pvm` is a local-first, encrypted password manager. One Rust library holds the
vault format, cryptography, storage, generator, TOTP and clipboard code. Two
front ends build on it:

- `pvm` — a clap CLI (`src/main.rs` + `src/commands.rs`)
- `pvm-gui` — a Tauri v2 desktop app (`gui/src-tauri`, UI in `gui/web`)

There is no daemon, no database, no network access, and no plaintext on disk.

## Layout

```
src/
  lib.rs          crate root; only module wiring
  main.rs         CLI entry point (parse -> commands::run -> exit code)
  cli.rs          clap definitions
  commands.rs     CLI command implementations
  vault.rs        PVM1 format, Argon2id, XChaCha20-Poly1305, padding
  store.rs        atomic writes, permissions, advisory flock
  pass.rs         master/entry password prompting and env overrides
  generator.rs    password generator
  totp.rs         RFC 6238 TOTP + otpauth:// parsing + base32
  clipboard.rs    wl-copy/xclip/xsel/pbcopy/clip.exe integration
  paths.rs        XDG/tilde path resolution
  util.rs         time formatting, entry-name resolution
tests/
  cli.rs          CLI lifecycle/integration tests
  edge.rs         tamper, permissions, concurrency, symlinks, unicode
  common/         shared test harness
gui/src-tauri/    Tauri backend (commands in src/lib.rs)
gui/web/          plain HTML/CSS/JS front end (no Node build step)
docs/             screenshots referenced by README
```

## Build, test, lint

From the repository root:

```sh
PVM_TEST_FAST_KDF=1 cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Debug builds honor `PVM_TEST_FAST_KDF=1` (8 MiB / 1 iteration) so integration
tests run in seconds. Release builds ignore it and always use production KDF
parameters.

GUI backend:

```sh
cargo test --manifest-path gui/src-tauri/Cargo.toml
cargo clippy --manifest-path gui/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path gui/src-tauri/Cargo.toml --check
```

Running the desktop app needs `cargo tauri` (from `cargo install tauri-cli
--locked`) and, on Linux, `webkit2gtk-4.1`, `gtk3`, `libsoup3`, `librsvg`.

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

- **One implementation.** The CLI and GUI must call the `pvm` library. Never
  duplicate crypto, KDF, file-format, generator or TOTP logic in
  `gui/src-tauri`.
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
- Keep validation in shared helpers (`normalize_name`, `clean`,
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
