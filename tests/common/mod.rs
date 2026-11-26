//! Shared helpers for the integration tests.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PASSWORD: &str = "correct horse battery staple";

pub struct Vault {
    pub dir: PathBuf,
    pub path: PathBuf,
}

impl Vault {
    pub fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pvm-test-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self {
            path: dir.join("vault.pvm"),
            dir,
        }
    }

    /// A command pointed at this vault, with a master password and cheap KDF.
    pub fn command(&self) -> Command {
        let mut command = self.bare_command();
        command.arg("--vault").arg(&self.path);
        command
    }

    /// Like [`command`](Self::command), but with no `--vault` argument, so the
    /// `PVM_VAULT` environment variable is exercised.
    pub fn bare_command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pvm"));
        command.env("PVM_MASTER_PASSWORD", PASSWORD);
        command.env("PVM_TEST_FAST_KDF", "1");
        command.env_remove("PVM_NEW_MASTER_PASSWORD");
        command.env_remove("PVM_VAULT");
        command
    }

    pub fn output(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    /// Run with overrides; `None` removes the variable.
    pub fn output_env(&self, args: &[&str], env: &[(&str, Option<&str>)]) -> Output {
        let mut command = self.command();
        for (key, value) in env {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
        command.args(args).output().unwrap()
    }

    pub fn output_stdin(&self, args: &[&str], input: &str) -> Output {
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    pub fn ok(&self, args: &[&str]) -> String {
        let output = self.output(args);
        assert!(
            output.status.success(),
            "pvm {args:?} failed with {}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    pub fn fail(&self, args: &[&str]) -> String {
        let output = self.output(args);
        assert!(
            !output.status.success(),
            "pvm {args:?} unexpectedly succeeded:\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
        String::from_utf8(output.stderr).unwrap()
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(unix)]
pub fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}
