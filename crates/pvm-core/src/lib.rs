//! `pvm-core`: the vault format and everything that must never be duplicated.
//!
//! Cryptography, the PVM1 file format, atomic storage, password generation,
//! TOTP and the platform clipboard helper live here. There is deliberately no
//! UI, no argument parsing, no session and no terminal I/O: the engine crate
//! builds the use cases on top, and the CLI, the desktop app and the C ABI are
//! only shells around that.
//!
//! The crate is `no-unsafe`; unsafe code belongs to the FFI layer alone.

#![forbid(unsafe_code)]

pub mod clipboard;
pub mod error;
pub mod generator;
pub mod paths;
pub mod store;
pub mod totp;
pub mod util;
pub mod vault;
