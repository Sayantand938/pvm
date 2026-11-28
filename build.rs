//! Generate the Tauri context only when the desktop interface is compiled in,
//! so `--no-default-features` stays a plain CLI build.

fn main() {
    if std::env::var_os("CARGO_FEATURE_GUI").is_some() {
        tauri_build::build();
    }
}
