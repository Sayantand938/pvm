mod common;

use common::{Vault, mode};
use std::process::Command;

#[test]
fn lifecycle() {
    let vault = Vault::new("lifecycle");
    vault.ok(&["init"]);
    assert!(vault.path.exists());
    #[cfg(unix)]
    assert_eq!(mode(&vault.path), 0o600);

    let message = vault.fail(&["init"]);
    assert!(message.contains("already exists"), "{message}");

    let generated = vault
        .ok(&[
            "add",
            "github",
            "--username",
            "octocat",
            "--url",
            "https://github.com",
            "--generate",
            "--length",
            "20",
        ])
        .trim()
        .to_string();
    assert_eq!(generated.chars().count(), 20);

    assert_eq!(
        vault.ok(&["show", "github", "--field", "password"]).trim(),
        generated
    );
    assert_eq!(
        vault.ok(&["show", "github", "--field", "username"]).trim(),
        "octocat"
    );

    let list = vault.ok(&["list"]);
    assert!(list.contains("github"), "{list}");
    assert!(list.contains("octocat"), "{list}");

    let shown: serde_json::Value =
        serde_json::from_str(&vault.ok(&["show", "github", "--json"])).unwrap();
    assert_eq!(shown["name"], "github");
    assert_eq!(shown["password"], generated);
    assert_eq!(shown["url"], "https://github.com");

    let listed: serde_json::Value = serde_json::from_str(&vault.ok(&["list", "--json"])).unwrap();
    assert_eq!(listed[0]["name"], "github");
    assert_eq!(listed[0]["totp"], false);

    vault.ok(&[
        "edit",
        "github",
        "--notes",
        "two factor enabled",
        "--rename",
        "gh",
    ]);
    assert_eq!(
        vault.ok(&["show", "gh", "--field", "notes"]).trim(),
        "two factor enabled"
    );
    assert_eq!(
        vault.ok(&["show", "gh", "--field", "password"]).trim(),
        generated
    );

    vault.ok(&["remove", "gh", "--yes"]);
    assert!(vault.ok(&["list"]).trim().is_empty());
    let message = vault.fail(&["show", "gh"]);
    assert!(message.contains("no entry"), "{message}");
}

#[test]
fn names_resolve_case_insensitively() {
    let vault = Vault::new("resolve");
    vault.ok(&["init"]);
    vault.ok(&["add", "GitHub", "--generate", "--length", "12"]);
    vault.ok(&["add", "gitlab", "--generate", "--length", "12"]);

    assert_eq!(
        vault
            .ok(&["show", "github", "--field", "password"])
            .trim()
            .len(),
        12
    );
    let message = vault.fail(&["show", "git", "--field", "password"]);
    assert!(message.contains("ambiguous"), "{message}");
    assert!(message.contains("GitHub"), "{message}");
}

#[test]
fn password_from_stdin_and_wrong_master_password() {
    let vault = Vault::new("stdin");
    vault.ok(&["init"]);

    let output = vault.output_stdin(
        &[
            "add",
            "mail",
            "--username",
            "me@example.com",
            "--password-stdin",
        ],
        "hunter2\n",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        vault.ok(&["show", "mail", "--field", "password"]).trim(),
        "hunter2"
    );

    let output = vault.output_stdin(&["add", "empty", "--password-stdin"], "\n");
    assert!(!output.status.success());

    let output = vault.output_env(
        &["show", "mail", "--field", "password"],
        &[("PVM_MASTER_PASSWORD", Some("not the password"))],
    );
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("wrong master password"), "{message}");
}

#[test]
fn totp_codes() {
    let vault = Vault::new("totp");
    vault.ok(&["init"]);
    vault.ok(&["add", "example", "--generate", "--totp", "JBSWY3DPEHPK3PXP"]);

    let code = vault.ok(&["totp", "example"]).trim().to_string();
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()), "{code}");
    assert_eq!(
        vault.ok(&["show", "example", "--field", "totp"]).trim(),
        "JBSWY3DPEHPK3PXP"
    );

    let listed: serde_json::Value = serde_json::from_str(&vault.ok(&["list", "--json"])).unwrap();
    assert_eq!(listed[0]["totp"], true);

    let message = vault.fail(&["add", "bad", "--generate", "--totp", "not-base32!"]);
    assert!(message.contains("invalid base32"), "{message}");
}

#[test]
fn change_master_password() {
    let vault = Vault::new("passwd");
    vault.ok(&["init"]);
    vault.ok(&["add", "bank", "--generate", "--length", "16"]);

    let password = vault
        .ok(&["show", "bank", "--field", "password"])
        .trim()
        .to_string();

    let output = vault.output_env(
        &["passwd"],
        &[("PVM_NEW_MASTER_PASSWORD", Some("an even better passphrase"))],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stale = vault.output_env(
        &["show", "bank", "--field", "password"],
        &[("PVM_MASTER_PASSWORD", Some(common::PASSWORD))],
    );
    assert!(!stale.status.success());

    let fresh = vault.output_env(
        &["show", "bank", "--field", "password"],
        &[("PVM_MASTER_PASSWORD", Some("an even better passphrase"))],
    );
    assert!(fresh.status.success());
    assert_eq!(String::from_utf8_lossy(&fresh.stdout).trim(), password);
}

#[test]
fn info_needs_no_password_and_init_creates_private_directory() {
    let vault = Vault::new("info");
    let nested = vault.dir.join("private").join("vault.pvm");
    let output = Command::new(env!("CARGO_BIN_EXE_pvm"))
        .arg("--vault")
        .arg(&nested)
        .arg("init")
        .env("PVM_MASTER_PASSWORD", common::PASSWORD)
        .env("PVM_TEST_FAST_KDF", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    #[cfg(unix)]
    assert_eq!(mode(&vault.dir.join("private")), 0o700);

    let output = Command::new(env!("CARGO_BIN_EXE_pvm"))
        .arg("--vault")
        .arg(&nested)
        .arg("info")
        .env_remove("PVM_MASTER_PASSWORD")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("PVM1"), "{text}");
    assert!(text.contains("Argon2id"), "{text}");
    assert!(text.contains("0600"), "{text}");
}

#[test]
fn vault_path_from_environment() {
    let vault = Vault::new("env");
    let output = vault
        .bare_command()
        .arg("init")
        .env("PVM_VAULT", &vault.path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(vault.path.exists());

    let output = vault
        .bare_command()
        .arg("list")
        .env("PVM_VAULT", &vault.path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn remove_without_confirmation_fails_when_not_a_tty() {
    let vault = Vault::new("confirm");
    vault.ok(&["init"]);
    vault.ok(&["add", "temp", "--generate"]);

    let output = vault.output(&["remove", "temp"]);
    assert_eq!(output.status.code(), Some(2));
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("--yes"), "{message}");
}

#[test]
fn generated_passwords_obey_flags() {
    let password = String::from_utf8(
        Command::new(env!("CARGO_BIN_EXE_pvm"))
            .args([
                "generate",
                "--length",
                "32",
                "--no-symbols",
                "--no-ambiguous",
            ])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let password = password.trim();
    assert_eq!(password.len(), 32);
    assert!(password.chars().all(|c| c.is_ascii_alphanumeric()));
    assert!(!password.chars().any(|c| "Il1O0o".contains(c)));
}
