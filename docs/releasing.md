# Releasing pvm

Release builds run on GitHub Actions, never on a workstation. The workflow is
`.github/workflows/release.yml`; this file explains what it produces and how to
extend it.

## Triggering a release

| trigger | build | publish |
| --- | --- | --- |
| push a `v*` tag | CLI + desktop bundles | draft GitHub release |
| Actions → **Release** → *Run workflow* with a tag | same | draft GitHub release |
| pull request | same | nothing |

```sh
git tag v0.2.0
git push origin v0.2.0
```

or, without tagging first:

```sh
gh workflow run release.yml -f tag=v0.2.0
```

The tag is authoritative for the version: the build step rewrites the version in
`Cargo.toml` (`[workspace.package]`) and `tauri.conf.json` before compiling, so a
`v0.2.0` tag produces `0.2.0` artifacts, packages and window title.

The release is created as a **draft** with generated notes. Check the assets,
then publish:

```sh
gh release edit v0.2.0 --draft=false
```

## Artifacts

Per run, `x86_64-unknown-linux-gnu`:

| artifact | contents |
| --- | --- |
| `pvm-cli` | `pvm-<version>-x86_64-unknown-linux-gnu.tar.gz` — the lean CLI, no GUI linked |
| `pvm-desktop` | `.deb`, `.rpm`, `.AppImage` bundles from `cargo tauri build` |
| `SHA256SUMS` | checksums, generated at publish time |

The CLI job builds with `--no-default-features`, which is also the quickest way
to reproduce a release locally:

```sh
cargo build --release --no-default-features
```

## Signing (not enabled yet)

Everything currently ships unsigned. That is normal on Linux; Windows shows a
SmartScreen warning and macOS refuses unsigned apps unless the user overrides
Gatekeeper, which is why those platforms are not in the matrix yet.

When signing lands, it goes in two places:

1. A step in the `build` job **before** the artifact upload (see the comment in
   the workflow): decode the keystore/certificate, run `apksigner`, `signtool`
   or `codesign`, then let the upload pick up the signed file.
2. `tauri.conf.json` settings for updater signatures (`bundle.createUpdaterArtifacts`)
   and the platform certificate variables Tauri expects.

Secrets belong in the repository settings, never in the workflow file:

| secret | purpose |
| --- | --- |
| `ANDROID_KEY_BASE64` | base64 keystore for APK signing |
| `ANDROID_KEY_ALIAS` | keystore alias |
| `ANDROID_KEY_PASSWORD` | key password |
| `TAURI_SIGNING_PRIVATE_KEY` | updater signature (later) |

## Adding Android

The Android target is not wired yet. The pieces it needs:

1. `cargo tauri android init` once, committed under `gen/android` (currently
   generated files are ignored by `.gitignore`, so the project has to be
   generated in CI or the ignore rule narrowed for `gen/android`).
2. An `android` job on `ubuntu-22.04` with `android-actions/setup-android`, the
   NDK and the Rust Android targets (`aarch64-linux-android`,
   `armv7-linux-androideabi`, `i686-linux-android`, `x86_64-linux-android`).
3. `cargo tauri android build --apk`. Without signing keys this produces a
   debug-signed APK that installs with "unknown sources"; with the keystore
   secrets above, add a release signing config first.

The engine needs no changes for Android: `pvm-engine` is UI- and
platform-agnostic, and `pvm-ffi` already hides the platform-specific clipboard
and link opening behind the engine's launcher module.

## Cost

The repository is private, so runs use the account's Actions minutes: roughly
6–10 minutes for a CLI build and 12–20 for the desktop bundle on a cold cache,
less once `Swatinem/rust-cache` and the Tauri CLI cache are warm. PR builds run
the same jobs without publishing, which is the cheapest way to check a packaging
change.

## Notes

- Do not run `cargo tauri build` locally to produce a release; use the workflow
  so the artifact matches what CI can reproduce.
- `build.rs` only runs `tauri_build` when the `gui` feature is on, so the CLI job
  needs no GTK/WebKit packages on the runner.
- If a tag run produces artifacts with the old version, the sed step did not
  match: check that `[workspace.package]` still holds `version = "..."`.
