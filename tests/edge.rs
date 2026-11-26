mod common;

use common::{PASSWORD, Vault, mode};
use std::fs;
use std::path::Path;
use std::process::Command;

fn command_for(vault: &Vault, path: &Path) -> Command {
    let mut command = vault.bare_command();
    command.arg("--vault").arg(path);
    command
}

#[test]
fn unicode_and_whitespace_roundtrip() {
    let vault = Vault::new("unicode");
    vault.ok(&["init"]);

    let name = "café/网站";
    let notes = "line one\nline two\nline three";
    let password = " p@ss wörd ";

    let output = vault.output_stdin(
        &[
            "add",
            name,
            "--username",
            "Ünicode User",
            "--url",
            "https://example.test/ü",
            "--notes",
            notes,
            "--password-stdin",
        ],
        &format!("{password}\nignored second line\n"),
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert_eq!(
        vault.ok(&["show", name, "--field", "username"]),
        "Ünicode User\n"
    );
    assert_eq!(
        vault.ok(&["show", name, "--field", "password"]),
        " p@ss wörd \n"
    );
    assert_eq!(
        vault.ok(&["show", name, "--field", "notes"]),
        format!("{notes}\n")
    );

    let shown: serde_json::Value =
        serde_json::from_str(&vault.ok(&["show", name, "--json"])).unwrap();
    assert_eq!(shown["name"], name);
    assert_eq!(shown["password"], password);
    assert_eq!(shown["notes"], notes);
    assert!(vault.ok(&["list"]).contains(name));
}

#[test]
fn plaintext_never_reaches_the_file() {
    let vault = Vault::new("secrets");
    vault.ok(&["init"]);
    let output = vault.output_stdin(
        &[
            "add",
            "github",
            "--username",
            "alice@example.com",
            "--notes",
            "recovery codes in the drawer",
            "--password-stdin",
        ],
        "GithubP@ss1\n",
    );
    assert!(output.status.success());
    let output = vault.output_stdin(
        &["add", "bank", "--username", "alice", "--password-stdin"],
        "Tr0ub4dor&3-Unique\n",
    );
    assert!(output.status.success());
    vault.ok(&["edit", "github", "--totp", "JBSWY3DPEHPK3PXP"]);

    let bytes = fs::read(&vault.path).unwrap();
    let haystack = String::from_utf8_lossy(&bytes).to_lowercase();
    for needle in [
        "github",
        "alice@example.com",
        "tr0ub4dor&3-unique",
        "recovery codes",
        "jbswy3dpehpk3pxp",
        "username",
        "password",
    ] {
        assert!(
            !haystack.contains(needle),
            "plaintext {needle:?} leaked into the vault file"
        );
    }

    // 56-byte header + padded JSON + 16-byte tag.
    assert_eq!((bytes.len() - 72) % 4096, 0, "size {}", bytes.len());
}

#[test]
fn read_only_commands_do_not_modify_the_vault() {
    let vault = Vault::new("readonly");
    vault.ok(&["init"]);
    vault.ok(&["add", "one", "--generate"]);

    let before = fs::read(&vault.path).unwrap();
    vault.ok(&["list"]);
    vault.ok(&["list", "--json"]);
    vault.ok(&["show", "one"]);
    vault.ok(&["show", "one", "--json"]);
    assert!(!vault.output(&["totp", "one"]).status.success());
    vault.ok(&["info"]);

    assert_eq!(fs::read(&vault.path).unwrap(), before);
}

#[test]
fn wrong_password_does_not_touch_the_vault() {
    let vault = Vault::new("wrongpw");
    vault.ok(&["init"]);
    vault.ok(&["add", "one", "--generate"]);
    let before = fs::read(&vault.path).unwrap();

    let output = vault.output_env(
        &["list"],
        &[("PVM_MASTER_PASSWORD", Some("definitely wrong"))],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(&vault.path).unwrap(), before);
    assert!(no_temp_files(&vault.dir));
}

#[test]
fn tampered_and_truncated_vaults_fail_cleanly() {
    let vault = Vault::new("tamper");
    vault.ok(&["init"]);
    vault.ok(&["add", "one", "--generate"]);

    let clean = fs::read(&vault.path).unwrap();

    let mut corrupted = clean.clone();
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0xff;
    fs::write(&vault.path, &corrupted).unwrap();
    let message = vault.fail(&["show", "one", "--field", "password"]);
    assert!(
        message.contains("wrong master password or corrupted"),
        "{message}"
    );

    fs::write(&vault.path, &clean[..40]).unwrap();
    let message = vault.fail(&["show", "one"]);
    assert!(message.contains("not a pvm vault"), "{message}");

    fs::write(&vault.path, b"not a vault at all, just some text").unwrap();
    let message = vault.fail(&["list"]);
    assert!(message.contains("not a pvm vault"), "{message}");
}

#[test]
fn permissions_are_private_even_with_a_permissive_umask() {
    let vault = Vault::new("perms");
    let nested = vault.dir.join("a").join("b").join("vault.pvm");

    let output = Command::new("sh")
        .arg("-c")
        .arg("umask 000; exec \"$PVM\" init")
        .env("PVM", env!("CARGO_BIN_EXE_pvm"))
        .env("PVM_VAULT", &nested)
        .env("PVM_MASTER_PASSWORD", PASSWORD)
        .env("PVM_TEST_FAST_KDF", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    #[cfg(unix)]
    {
        assert_eq!(mode(&nested), 0o600);
        assert_eq!(mode(&vault.dir.join("a")), 0o700);
        assert_eq!(mode(&vault.dir.join("a").join("b")), 0o700);
        let mut lock = nested.as_os_str().to_os_string();
        lock.push(".lock");
        assert_eq!(mode(Path::new(&lock)), 0o600);
    }
}

#[test]
fn warns_when_the_vault_is_world_readable() {
    let vault = Vault::new("worldreadable");
    vault.ok(&["init"]);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&vault.path, fs::Permissions::from_mode(0o644)).unwrap();
    }

    let output = vault.output(&["info"]);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    #[cfg(unix)]
    assert!(stderr.contains("accessible by other users"), "{stderr}");
}

#[test]
fn information_commands_leak_no_entry_data() {
    let vault = Vault::new("infoleak");
    vault.ok(&["init"]);
    vault.ok(&["add", "supersecretname", "--generate"]);

    let info = vault.ok(&["info"]);
    assert!(!info.contains("supersecretname"), "{info}");
    assert!(
        info.contains("Argon2id, m="),
        "KDF should be recorded: {info}"
    );
    assert!(info.contains("t=") && info.contains("p="), "{info}");
}

#[test]
fn concurrent_writers_do_not_lose_entries() {
    let vault = Vault::new("concurrent");
    vault.ok(&["init"]);

    let names: Vec<String> = (0..8).map(|index| format!("user{index}")).collect();
    let vault = &vault;
    std::thread::scope(|scope| {
        let handles: Vec<_> = names
            .iter()
            .map(|name| scope.spawn(move || vault.output(&["add", name, "--generate"])))
            .collect();
        for (name, handle) in names.iter().zip(handles) {
            let output = handle.join().unwrap();
            assert!(
                output.status.success(),
                "adding {name} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    });

    let listed: serde_json::Value = serde_json::from_str(&vault.ok(&["list", "--json"])).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), names.len());
    for name in &names {
        assert!(vault.ok(&["show", name, "--field", "password"]).len() > 1);
    }
}

#[test]
fn change_password_does_not_rekey_old_backups() {
    let vault = Vault::new("backup");
    vault.ok(&["init"]);
    let output = vault.output_stdin(&["add", "bank", "--password-stdin"], "old-secret\n");
    assert!(output.status.success());

    let backup = vault.dir.join("vault.backup");
    fs::copy(&vault.path, &backup).unwrap();

    let output = vault.output_env(
        &["passwd"],
        &[("PVM_NEW_MASTER_PASSWORD", Some("new secret phrase"))],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let old_on_backup = command_for(&vault, &backup)
        .env("PVM_MASTER_PASSWORD", PASSWORD)
        .args(["show", "bank", "--field", "password"])
        .output()
        .unwrap();
    assert!(old_on_backup.status.success());

    let new_on_backup = command_for(&vault, &backup)
        .env("PVM_MASTER_PASSWORD", "new secret phrase")
        .args(["show", "bank", "--field", "password"])
        .output()
        .unwrap();
    assert!(!new_on_backup.status.success());

    let new_on_vault = command_for(&vault, &vault.path)
        .env("PVM_MASTER_PASSWORD", "new secret phrase")
        .args(["show", "bank", "--field", "password"])
        .output()
        .unwrap();
    assert!(new_on_vault.status.success());

    let same = vault.output_env(
        &["passwd"],
        &[
            ("PVM_MASTER_PASSWORD", Some("new secret phrase")),
            ("PVM_NEW_MASTER_PASSWORD", Some("new secret phrase")),
        ],
    );
    assert!(!same.status.success());
    assert!(String::from_utf8_lossy(&same.stderr).contains("same as the old one"));
}

#[test]
fn edit_clears_fields_and_rejects_empty_edits() {
    let vault = Vault::new("edit");
    vault.ok(&["init"]);
    vault.ok(&[
        "add",
        "site",
        "--username",
        "someone",
        "--url",
        "https://example.test",
        "--notes",
        "note",
        "--generate",
    ]);

    vault.ok(&["edit", "site", "--url", "", "--notes", "", "--username", ""]);
    vault.fail(&["show", "site", "--field", "url"]);
    vault.fail(&["show", "site", "--field", "notes"]);
    vault.fail(&["show", "site", "--field", "username"]);

    let output = vault.output(&["edit", "site"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("nothing to change"));
}

#[test]
fn edit_password_from_stdin() {
    let vault = Vault::new("edit-stdin");
    vault.ok(&["init"]);
    vault.ok(&["add", "site", "--generate"]);

    let output = vault.output_stdin(&["edit", "site", "--password-stdin"], "new-secret\n");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        vault.ok(&["show", "site", "--field", "password"]),
        "new-secret\n"
    );

    let conflict = vault.output(&["edit", "site", "--password-stdin", "--generate"]);
    assert_eq!(conflict.status.code(), Some(2));
}

#[test]
fn rename_conflicts_keep_the_original_entry() {
    let vault = Vault::new("rename");
    vault.ok(&["init"]);
    let a = vault
        .ok(&["add", "a", "--generate", "--length", "10"])
        .trim()
        .to_string();
    let b = vault
        .ok(&["add", "b", "--generate", "--length", "10"])
        .trim()
        .to_string();

    let message = vault.fail(&["edit", "a", "--rename", "b"]);
    assert!(message.contains("already exists"), "{message}");

    assert_eq!(vault.ok(&["show", "a", "--field", "password"]).trim(), a);
    assert_eq!(vault.ok(&["show", "b", "--field", "password"]).trim(), b);
}

#[test]
fn rejects_duplicate_and_invalid_names() {
    let vault = Vault::new("names");
    vault.ok(&["init"]);
    vault.ok(&["add", "taken", "--generate"]);

    assert!(
        vault
            .fail(&["add", "taken", "--generate"])
            .contains("already exists")
    );
    assert!(
        vault
            .fail(&["add", "", "--generate"])
            .contains("must not be empty")
    );
    assert!(
        vault
            .fail(&["add", "   ", "--generate"])
            .contains("must not be empty")
    );
    assert!(
        vault
            .fail(&["add", "bad\u{7}name", "--generate"])
            .contains("control")
    );
    let long = "x".repeat(201);
    assert!(
        vault
            .fail(&["add", &long, "--generate"])
            .contains("too long")
    );
}

#[test]
fn totp_uri_and_missing_secret_handling() {
    let vault = Vault::new("totp-uri");
    vault.ok(&["init"]);
    vault.ok(&[
        "add",
        "eight",
        "--generate",
        "--totp",
        "otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&digits=8&period=60",
    ]);
    vault.ok(&["add", "plain", "--generate"]);

    let code = vault.ok(&["totp", "eight"]).trim().to_string();
    assert_eq!(code.len(), 8, "{code}");
    assert!(code.chars().all(|c| c.is_ascii_digit()));

    vault.fail(&["totp", "plain"]);
    vault.fail(&["copy", "plain", "--field", "totp"]);
    vault.fail(&["show", "plain", "--field", "totp"]);

    vault.ok(&["edit", "eight", "--totp", ""]);
    vault.fail(&["totp", "eight"]);
}

#[test]
fn totp_digit_limits_are_enforced() {
    let vault = Vault::new("totp-digits");
    vault.ok(&["init"]);

    let message = vault.fail(&[
        "add",
        "too-many",
        "--generate",
        "--totp",
        "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=10",
    ]);
    assert!(message.contains("between 4 and 9"), "{message}");

    let listed: serde_json::Value = serde_json::from_str(&vault.ok(&["list", "--json"])).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 0);

    vault.ok(&[
        "add",
        "nine",
        "--generate",
        "--totp",
        "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=9",
    ]);
    assert_eq!(vault.ok(&["totp", "nine"]).trim().len(), 9);
}

#[test]
fn exit_codes_are_stable() {
    let vault = Vault::new("codes");

    assert_eq!(vault.output(&["show", "x"]).status.code(), Some(1)); // no vault
    assert_eq!(vault.output(&["init"]).status.code(), Some(0));
    assert_eq!(vault.output(&["nonsense"]).status.code(), Some(2));
    assert_eq!(vault.output(&["add"]).status.code(), Some(2));
    assert_eq!(
        vault.output(&["generate", "--length", "4"]).status.code(),
        Some(2)
    );
    assert_eq!(
        vault
            .output(&["edit", "missing", "--notes", "x"])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(
        vault
            .output_env(
                &["list"],
                &[("PVM_MASTER_PASSWORD", Some("wrong password"))]
            )
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn machine_output_is_clean() {
    let vault = Vault::new("machine");
    vault.ok(&["init"]);

    assert_eq!(vault.ok(&["list"]), "");
    assert_eq!(vault.ok(&["list", "--json"]).trim(), "[]");

    let output = vault.output_stdin(&["add", "one", "--password-stdin"], "S3cret!Value\n");
    assert!(output.status.success());
    assert_eq!(
        vault.ok(&["show", "one", "--field", "password"]),
        "S3cret!Value\n"
    );

    let listed = vault.ok(&["list", "--json"]);
    assert!(!listed.contains("S3cret!Value"), "list leaked the password");

    let generated = vault.ok(&["generate", "--count", "3"]);
    assert_eq!(generated.lines().count(), 3);
    for line in generated.lines() {
        assert_eq!(line.len(), 24);
    }
    assert_eq!(
        vault.output(&["generate", "--count", "0"]).status.code(),
        Some(2)
    );
    assert_eq!(
        vault.output(&["generate", "--count", "101"]).status.code(),
        Some(2)
    );
}

#[test]
fn large_notes_roundtrip() {
    let vault = Vault::new("large");
    vault.ok(&["init"]);
    let notes = (0..2_000)
        .map(|index| format!("line {index}: some moderately long note text"))
        .collect::<Vec<_>>()
        .join("\n");
    vault.ok(&["add", "big", "--notes", &notes, "--generate"]);

    assert_eq!(
        vault.ok(&["show", "big", "--field", "notes"]),
        format!("{notes}\n")
    );
}

#[test]
fn clipboard_failure_is_reported_clearly() {
    let vault = Vault::new("clip");
    vault.ok(&["init"]);
    vault.ok(&["add", "one", "--generate"]);

    let output = vault.output_env(
        &["copy", "one", "--field", "password"],
        &[("PATH", Some(""))],
    );
    assert_eq!(output.status.code(), Some(1));
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("clipboard"), "{message}");
}

#[test]
fn tilde_and_xdg_default_paths() {
    let vault = Vault::new("paths");
    let home = vault.dir.join("home");
    fs::create_dir_all(&home).unwrap();

    let output = vault
        .bare_command()
        .env("HOME", &home)
        .args(["--vault", "~/nested/vault.pvm", "init"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(home.join("nested").join("vault.pvm").exists());

    let data = vault.dir.join("xdg");
    fs::create_dir_all(&data).unwrap();
    let output = vault
        .bare_command()
        .env("XDG_DATA_HOME", &data)
        .arg("init")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(data.join("pvm").join("vault.pvm").exists());
}

#[test]
fn master_password_policy_and_noninteractive_errors() {
    let vault = Vault::new("policy");
    let short = vault.output_env(&["init"], &[("PVM_MASTER_PASSWORD", Some("short"))]);
    assert_eq!(short.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&short.stderr).contains("at least 8"));
    assert!(!vault.path.exists());

    vault.ok(&["init"]);
    let no_password = vault.output_env(&["list"], &[("PVM_MASTER_PASSWORD", None)]);
    assert_eq!(no_password.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&no_password.stderr).contains("not a terminal"));
}

#[cfg(unix)]
#[test]
fn writes_through_a_symlinked_vault() {
    let vault = Vault::new("symlink");
    vault.ok(&["init"]);

    let real = vault.dir.join("real.pvm");
    fs::rename(&vault.path, &real).unwrap();
    std::os::unix::fs::symlink(&real, &vault.path).unwrap();

    vault.ok(&["add", "one", "--generate"]);
    assert!(
        fs::symlink_metadata(&vault.path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_link(&vault.path).unwrap(), real);
    assert!(vault.ok(&["list"]).contains("one"));
    assert_eq!(
        vault
            .ok(&["show", "one", "--field", "password"])
            .trim()
            .len(),
        24
    );
}

#[cfg(unix)]
#[test]
fn reads_work_when_the_lock_file_is_read_only() {
    use std::os::unix::fs::PermissionsExt;

    let vault = Vault::new("read-only-lock");
    vault.ok(&["init"]);
    vault.ok(&["add", "one", "--generate"]);

    let mut lock_path = vault.path.as_os_str().to_os_string();
    lock_path.push(".lock");
    let lock_path = std::path::PathBuf::from(lock_path);
    fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o400)).unwrap();

    let listed = vault.ok(&["list"]);
    assert!(listed.contains("one"), "{listed}");
    assert!(vault.ok(&["info"]).contains("PVM1"));
    assert_eq!(
        vault
            .ok(&["show", "one", "--field", "password"])
            .trim()
            .len(),
        24
    );
}

#[cfg(unix)]
#[test]
fn reads_work_from_a_read_only_directory() {
    use std::os::unix::fs::PermissionsExt;

    let vault = Vault::new("read-only-dir");
    vault.ok(&["init"]);
    vault.ok(&["add", "one", "--generate"]);

    let backup = vault.dir.join("backup");
    fs::create_dir(&backup).unwrap();
    let path = backup.join("vault.pvm");
    fs::copy(&vault.path, &path).unwrap();
    fs::set_permissions(&backup, fs::Permissions::from_mode(0o500)).unwrap();

    // Root (or an ACL) can still write despite the mode; skip in that case.
    let probe = backup.join(".probe");
    if fs::write(&probe, b"").is_ok() {
        let _ = fs::remove_file(&probe);
        let _ = fs::set_permissions(&backup, fs::Permissions::from_mode(0o700));
        return;
    }

    let _restore = RestoreMode(&backup);
    let before = fs::read(&path).unwrap();

    let listed = command_for(&vault, &path).arg("list").output().unwrap();
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    assert!(String::from_utf8_lossy(&listed.stdout).contains("one"));

    let info = command_for(&vault, &path).arg("info").output().unwrap();
    assert!(
        info.status.success(),
        "{}",
        String::from_utf8_lossy(&info.stderr)
    );

    let add = command_for(&vault, &path)
        .args(["add", "two", "--generate"])
        .output()
        .unwrap();
    assert_eq!(add.status.code(), Some(1));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn init_refuses_a_directory() {
    let vault = Vault::new("dir");
    fs::create_dir_all(&vault.path).unwrap();
    let message = vault.fail(&["init"]);
    assert!(message.contains("is a directory"), "{message}");
}

/// Restores a directory's mode on drop so `Vault`'s cleanup can run.
#[cfg(unix)]
struct RestoreMode<'a>(&'a Path);

#[cfg(unix)]
impl Drop for RestoreMode<'_> {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(self.0, fs::Permissions::from_mode(0o700));
    }
}

fn no_temp_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .all(|entry| !entry.file_name().to_string_lossy().contains(".tmp."))
}
