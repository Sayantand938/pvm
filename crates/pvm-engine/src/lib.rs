//! `pvm-engine`: every use case, with no idea what draws the screen.
//!
//! The engine owns accounts, the unlocked session, validation and the error
//! taxonomy. The CLI, the Tauri desktop app and the C ABI in `pvm-ffi` are thin
//! shells: they parse input, call a method here and render the result.
//!
//! ```no_run
//! use pvm_engine::{Engine, EngineConfig};
//!
//! let engine = Engine::new(EngineConfig::new("/tmp/pvm-example"));
//! let info = engine.create_account("ada@example.com", "correct horse battery staple")?;
//! println!("{}", info.vault_path);
//! # Ok::<(), pvm_engine::Error>(())
//! ```

#![deny(unsafe_code)]

pub mod accounts;
pub mod engine;
pub mod error;
pub mod launcher;
pub mod mutate;
pub mod service;
pub mod session;
pub mod types;
pub mod validate;

pub use engine::{Engine, EngineConfig, copy_text, generate_password};
pub use error::{Error, Result};
pub use service::VaultService;
pub use types::{
    AccountSummary, AppInfo, CopyResult, EntryDto, EntryInput, EntrySummary, GenerateOptions,
    GeneratedPassword, TotpCode,
};
