# pvm desktop

A Tauri v2 window around the `pvm-engine` crate. Each Rust command is a thin
adapter: the engine owns accounts, sessions, locking, validation and entry
mutations, so this crate contains no vault logic. The UI is plain HTML/CSS/JS
with no Node build step.

```sh
cargo tauri dev     # development window
cargo tauri build   # bundled app
cargo test --manifest-path src-tauri/Cargo.toml   # compiles the adapters
```

`cargo tauri` comes from `cargo install tauri-cli --locked`. Without it you can
run the binary directly:

```sh
cargo run --manifest-path src-tauri/Cargo.toml
```

## Layout

- `src-tauri/src/lib.rs` — one Tauri command per engine use case (accounts,
  unlock, lock, list, get, save, delete, rekey, generate, TOTP, clipboard, open
  URL). Decrypted vaults live only in this process while unlocked.
- `src-tauri/tauri.conf.json` — window, CSP, bundle metadata.
- `web/` — interface, bundled fonts and icons.

## Profiles

The desktop app supports several local accounts. Each is identified by an email
address or username and has its own vault and master password.

- `$XDG_DATA_HOME/pvm/accounts/<id>/vault.pvm` — one encrypted vault per account.
- `$XDG_DATA_HOME/pvm/accounts.json` — account names, ids and vault paths. This
  metadata is plaintext so the picker can render before unlock; vault contents
  are encrypted.
- An existing `$XDG_DATA_HOME/pvm/vault.pvm` is registered as **Local vault** on
  first launch and is not moved or rewritten.
- If `PVM_VAULT` is set, profiles are disabled and the app opens exactly that
  file, matching the CLI's single-vault behavior.

The CLI has no account picker; use `pvm --vault <path>` with a profile path copied
from the app's settings.

The engine remembers the vault's fingerprint at unlock and refuses to save if
another process replaced the file in the meantime.

## Reusing this backend elsewhere

The same engine is available over a C ABI (`crates/pvm-ffi`), so a Flutter or C#
interface can be built against the identical behaviour instead of reimplementing
the vault.
