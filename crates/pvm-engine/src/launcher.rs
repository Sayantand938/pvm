//! Opening links in the user's browser.
//!
//! Validation lives in [`crate::validate::validate_url`]; this module only does
//! the platform-specific spawn, so an interface that cannot shell out (a mobile
//! app) can skip it and still share the policy.

use std::process::{Command, Stdio};

use crate::error::{Error, Result};
use crate::validate::validate_url;

pub fn open(url: &str) -> Result<()> {
    let url = url.trim();
    validate_url(url)?;

    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    };

    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| Error::other(format!("could not open the link: {error}")))?;
    Ok(())
}
