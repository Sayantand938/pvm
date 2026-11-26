//! Clipboard integration through the platform's clipboard daemon.
//!
//! Using `wl-copy` / `xclip` / `xsel` instead of linking a GUI toolkit keeps the
//! binary headless and lets the selection survive after `pvm` exits.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::error::{Error, Result};

pub fn copy(text: &str, clear_after: Option<u64>) -> Result<()> {
    let (program, args) = detect()?;

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| Error::run(format!("could not run {program}: {err}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|err| Error::run(format!("could not write to {program}: {err}")))?;
    }

    let status = child
        .wait()
        .map_err(|err| Error::run(format!("{program} failed: {err}")))?;
    if !status.success() {
        return Err(Error::run(format!("{program} exited with {status}")));
    }

    if let Some(seconds) = clear_after {
        schedule_clear(program, seconds);
    }
    Ok(())
}

fn detect() -> Result<(&'static str, &'static [&'static str])> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();

    if wayland && which("wl-copy") {
        return Ok(("wl-copy", &[]));
    }
    if which("xclip") {
        return Ok(("xclip", &["-selection", "clipboard"]));
    }
    if which("xsel") {
        return Ok(("xsel", &["--clipboard", "--input"]));
    }
    if which("pbcopy") {
        return Ok(("pbcopy", &[]));
    }
    if which("clip.exe") {
        return Ok(("clip.exe", &[]));
    }
    Err(Error::run(
        "no clipboard tool found; install wl-clipboard, xclip or xsel (or use 'pvm show --field password')",
    ))
}

/// Spawn a detached shell that empties the clipboard later.
fn schedule_clear(program: &str, seconds: u64) {
    let command = match program {
        "wl-copy" => format!("sleep {seconds}; wl-copy --clear"),
        "xclip" => format!("sleep {seconds}; printf '' | xclip -selection clipboard"),
        "xsel" => format!("sleep {seconds}; xsel --clipboard --clear"),
        "pbcopy" => format!("sleep {seconds}; printf '' | pbcopy"),
        _ => return,
    };
    let _ = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn which(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|directory| {
        let candidate = directory.join(program);
        match std::fs::metadata(&candidate) {
            Ok(metadata) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
                }
                #[cfg(not(unix))]
                {
                    metadata.is_file()
                }
            }
            Err(_) => false,
        }
    })
}
