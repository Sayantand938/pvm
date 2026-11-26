//! `pvm` core: vault format, cryptography, storage, generator and TOTP.
//!
//! The CLI and the Tauri GUI both build on this crate so there is exactly one
//! implementation of the file format and its security properties.

#![forbid(unsafe_code)]

pub mod cli;
pub mod clipboard;
pub mod commands;
pub mod error;
pub mod generator;
pub mod pass;
pub mod paths;
pub mod store;
pub mod totp;
pub mod util;
pub mod vault;
