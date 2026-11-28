//! CLI presentation over the shared engine.
//!
//! Every read, mutation and seal goes through [`VaultService`]; this file only
//! prompts, parses flags and formats output. The machine-readable formats
//! (`--json`, `--field`) are frozen contracts, so the rows are built here in
//! snake_case rather than reusing the engine's `camelCase` UI DTOs.

use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use pvm_core::error::Result as CoreResult;
use pvm_core::vault::{self, Entry};
use pvm_core::{clipboard, generator, paths, store, totp, util};
use pvm_engine::validate::{clean, normalize_name};
use pvm_engine::{Error, GenerateOptions, Result, VaultService, mutate};

use crate::cli::{
    AddArgs, Cli, Command, CopyArgs, EditArgs, Field, GenerateArgs, GenerateOpts, ListArgs,
    RemoveArgs, ShowArgs, TotpArgs,
};
use crate::pass;

pub fn run(cli: Cli) -> Result<()> {
    let path = paths::vault_path(cli.vault.as_deref());
    match cli.command {
        Command::Init => cmd_init(&path),
        Command::Add(args) => cmd_add(&path, args),
        Command::List(args) => cmd_list(&path, args),
        Command::Show(args) => cmd_show(&path, args),
        Command::Copy(args) => cmd_copy(&path, args),
        Command::Edit(args) => cmd_edit(&path, args),
        Command::Remove(args) => cmd_remove(&path, args),
        Command::Passwd => cmd_passwd(&path),
        Command::Generate(args) => cmd_generate(args),
        Command::Totp(args) => cmd_totp(&path, args),
        Command::Info => cmd_info(&path),
        Command::Gui => {
            crate::gui::launch();
            Ok(())
        }
    }
}

// ---------------------------------------------------------------- resolution

fn gen_options(opts: &GenerateOpts) -> GenerateOptions {
    GenerateOptions {
        length: opts.length,
        symbols: !opts.no_symbols,
        avoid_ambiguous: opts.no_ambiguous,
    }
}

fn missing_vault(path: &Path) -> Error {
    Error::other(format!(
        "no vault at {} — run 'pvm init' first",
        path.display()
    ))
}

fn ensure_vault(path: &Path) -> Result<()> {
    if path.exists() {
        Ok(())
    } else {
        Err(missing_vault(path))
    }
}

fn read_password_stdin() -> Result<String> {
    let mut buffer = String::new();
    io::stdin().read_to_string(&mut buffer)?;
    let line = buffer.lines().next().unwrap_or("").to_string();
    if line.is_empty() {
        return Err(Error::other("no password received on stdin"));
    }
    Ok(line)
}

fn field_value(entry: &Entry, field: Field) -> CoreResult<String> {
    let value = match field {
        Field::Username => entry.username.clone(),
        Field::Password => entry.password.clone(),
        Field::Url => entry.url.clone(),
        Field::Notes => entry.notes.clone(),
        Field::Totp => entry.totp.clone(),
    };
    value.ok_or_else(|| {
        pvm_core::error::Error::run(format!("entry has no {} field", field.as_str()))
    })
}

/// The entry name resolved from a possibly abbreviated query.
fn resolve_key(vault: &pvm_core::vault::Vault, query: &str) -> CoreResult<String> {
    util::resolve(&vault.entries, query)
}

// ------------------------------------------------------------------ commands

fn cmd_init(path: &Path) -> Result<()> {
    if path.exists() {
        if path.is_dir() {
            return Err(Error::other(format!(
                "{} is a directory, not a vault file",
                path.display()
            )));
        }
        return Err(Error::conflict(format!(
            "vault already exists at {}\nrefusing to overwrite it",
            path.display()
        )));
    }

    let password = pass::new_master_password()?;
    VaultService::new().create(path, &password)?;

    eprintln!("Created vault at {}", path.display());
    eprintln!("Back up that file: the vault plus your master password is all you need.");
    Ok(())
}

fn cmd_add(path: &Path, args: AddArgs) -> Result<()> {
    ensure_vault(path)?;
    let name = normalize_name(&args.name)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);

    let AddArgs {
        username,
        url,
        notes,
        totp,
        generate,
        password_stdin,
        generate_opts,
        ..
    } = args;

    let generated = VaultService::new().write(path, &master, |vault| {
        if vault.entries.contains_key(&name) {
            return Err(Error::conflict(format!(
                "an entry named '{name}' already exists; use 'pvm edit {name}'"
            )));
        }

        let mut generated_password = None;
        let password = if generate {
            let generated = generator::generate(&core_options(&gen_options(&generate_opts)))?;
            generated_password = Some(generated.clone());
            Some(generated)
        } else if password_stdin {
            Some(read_password_stdin()?)
        } else {
            Some(pass::new_entry_password(&name)?)
        };

        let totp = totp.map(|secret| totp::normalize(&secret)).transpose()?;
        let entry = mutate::new_entry(clean(username), password, clean(url), clean(notes), totp);
        mutate::insert(vault, &name, entry)?;
        Ok(generated_password)
    })?;

    eprintln!("Added '{name}'.");
    if let Some(password) = generated {
        println!("{password}");
    }
    Ok(())
}

fn cmd_list(path: &Path, args: ListArgs) -> Result<()> {
    ensure_vault(path)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);

    let rows = VaultService::new().read(path, &master, |vault| {
        Ok(vault
            .entries
            .iter()
            .map(|(name, entry)| Row {
                name: name.clone(),
                username: entry.username.clone(),
                url: entry.url.clone(),
                totp: entry.totp.is_some(),
                created_at: entry.created_at,
                updated_at: entry.updated_at,
            })
            .collect::<Vec<_>>())
    })?;

    if args.json {
        let rows: Vec<serde_json::Value> = rows
            .iter()
            .map(|row| {
                serde_json::json!({
                    "name": row.name,
                    "username": row.username,
                    "url": row.url,
                    "totp": row.totp,
                    "created_at": row.created_at,
                    "updated_at": row.updated_at,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }

    if rows.is_empty() {
        eprintln!("Vault is empty. Add an entry with: pvm add <name>");
        return Ok(());
    }

    let table: Vec<[String; 4]> = rows
        .iter()
        .map(|row| {
            [
                row.name.clone(),
                row.username.clone().unwrap_or_default(),
                row.url.clone().unwrap_or_default(),
                if row.totp {
                    "yes".to_string()
                } else {
                    String::new()
                },
            ]
        })
        .collect();
    print_table(&table);

    eprintln!(
        "{} {}",
        rows.len(),
        if rows.len() == 1 { "entry" } else { "entries" }
    );
    Ok(())
}

fn print_table(rows: &[[String; 4]]) {
    let headers: [String; 4] = ["NAME", "USERNAME", "URL", "TOTP"].map(str::to_string);
    let mut widths = [0usize; 4];

    for (index, header) in headers.iter().enumerate() {
        widths[index] = header.chars().count();
    }
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }

    print_row(&headers, &widths);
    for row in rows {
        print_row(row, &widths);
    }
}

fn print_row(cells: &[String; 4], widths: &[usize; 4]) {
    println!(
        "{:<w0$}  {:<w1$}  {:<w2$}  {:<w3$}",
        cells[0],
        cells[1],
        cells[2],
        cells[3],
        w0 = widths[0],
        w1 = widths[1],
        w2 = widths[2],
        w3 = widths[3]
    );
}

fn cmd_show(path: &Path, args: ShowArgs) -> Result<()> {
    ensure_vault(path)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);

    let (name, entry) = VaultService::new().read(path, &master, |vault| {
        let key = resolve_key(vault, &args.name)?;
        Ok((key.clone(), vault.entries[&key].clone()))
    })?;

    if let Some(field) = args.field {
        println!("{}", field_value(&entry, field)?);
        return Ok(());
    }

    if args.json {
        let object = serde_json::json!({
            "name": name,
            "username": entry.username,
            "password": entry.password,
            "url": entry.url,
            "notes": entry.notes,
            "totp": entry.totp,
            "created_at": entry.created_at,
            "updated_at": entry.updated_at,
        });
        println!("{}", serde_json::to_string_pretty(&object)?);
        return Ok(());
    }

    print_value("name:", &name);
    for (label, value) in [
        ("username:", &entry.username),
        ("password:", &entry.password),
        ("url:", &entry.url),
        ("totp:", &entry.totp),
        ("notes:", &entry.notes),
    ] {
        if let Some(value) = value {
            print_value(label, value);
        }
    }
    print_value("created:", &util::format_unix(entry.created_at));
    print_value("updated:", &util::format_unix(entry.updated_at));
    Ok(())
}

fn print_value(label: &str, value: &str) {
    let mut lines = value.lines();
    if let Some(first) = lines.next() {
        println!("{label:<10}{first}");
    }
    for line in lines {
        println!("{:<10}{line}", "");
    }
}

fn cmd_copy(path: &Path, args: CopyArgs) -> Result<()> {
    ensure_vault(path)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);
    let clear_after = (args.clear_after > 0).then_some(args.clear_after);

    let name = VaultService::new().read(path, &master, |vault| {
        let key = resolve_key(vault, &args.name)?;
        let entry = &vault.entries[&key];
        let value = if args.field == Field::Totp {
            totp::from_entry(entry)?.0
        } else {
            field_value(entry, args.field)?
        };
        clipboard::copy(&value, clear_after)?;
        Ok(key)
    })?;

    match args.clear_after {
        0 => eprintln!(
            "Copied {} for '{name}' to the clipboard.",
            args.field.as_str()
        ),
        seconds => eprintln!(
            "Copied {} for '{name}' to the clipboard (cleared in {seconds}s).",
            args.field.as_str()
        ),
    }
    Ok(())
}

fn cmd_edit(path: &Path, args: EditArgs) -> Result<()> {
    ensure_vault(path)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);

    let EditArgs {
        name: query,
        rename,
        username,
        url,
        notes,
        totp,
        password,
        password_stdin,
        generate,
        generate_opts,
    } = args;

    let (final_name, generated) = VaultService::new().write(path, &master, |vault| {
        let key = resolve_key(vault, &query)?;
        let mut entry = vault.entries[&key].clone();
        let new_name = match &rename {
            Some(raw) => Some(normalize_name(raw)?),
            None => None,
        };

        let mut changed = false;

        if let Some(username) = username {
            entry.username = clean(Some(username));
            changed = true;
        }
        if let Some(url) = url {
            entry.url = clean(Some(url));
            changed = true;
        }
        if let Some(notes) = notes {
            entry.notes = clean(Some(notes));
            changed = true;
        }
        if let Some(secret) = totp {
            entry.totp = if secret.trim().is_empty() {
                None
            } else {
                Some(totp::normalize(&secret)?)
            };
            changed = true;
        }

        let mut generated_password = None;
        if password || generate || password_stdin {
            let password = if generate {
                let generated = generator::generate(&core_options(&gen_options(&generate_opts)))?;
                generated_password = Some(generated.clone());
                generated
            } else if password_stdin {
                read_password_stdin()?
            } else {
                pass::new_entry_password(&key)?
            };
            entry.password = Some(password);
            changed = true;
        }

        if new_name.as_deref().is_some_and(|new| new != key) {
            changed = true;
        }

        if !changed {
            return Err(Error::usage(
                "nothing to change; pass at least one option (see 'pvm edit --help')",
            ));
        }

        entry.updated_at = util::now();
        let final_name = new_name.unwrap_or_else(|| key.clone());
        mutate::replace(vault, &key, &final_name, entry)?;
        Ok((final_name, generated_password))
    })?;

    eprintln!("Updated '{final_name}'.");
    if let Some(password) = generated {
        println!("{password}");
    }
    Ok(())
}

fn cmd_remove(path: &Path, args: RemoveArgs) -> Result<()> {
    ensure_vault(path)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);

    let result = VaultService::new().write(path, &master, |vault| {
        let key = resolve_key(vault, &args.name)?;

        if !args.yes {
            if !io::stdin().is_terminal() {
                return Err(Error::usage(
                    "stdin is not a terminal; pass --yes to delete without confirmation",
                ));
            }
            eprint!("Delete '{key}'? [y/N] ");
            io::stderr().flush()?;
            let mut answer = String::new();
            io::stdin().read_line(&mut answer)?;
            if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                return Err(Error::Cancelled);
            }
        }

        vault.entries.remove(&key);
        Ok(key)
    });

    match result {
        Ok(name) => {
            eprintln!("Deleted '{name}'.");
            Ok(())
        }
        Err(Error::Cancelled) => {
            eprintln!("Aborted.");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn cmd_passwd(path: &Path) -> Result<()> {
    ensure_vault(path)?;
    store::warn_if_permissive(path);

    let old_password = pass::master_password()?;
    let new_password = pass::new_master_password()?;
    if *new_password == *old_password {
        return Err(Error::other("new password is the same as the old one"));
    }

    VaultService::new().rewrite(path, &old_password, |file| {
        file.rotate_key(&new_password)?;
        Ok(())
    })?;

    eprintln!("Master password changed.");
    eprintln!("Backups made before now still require the old password.");
    Ok(())
}

fn cmd_generate(args: GenerateArgs) -> Result<()> {
    if args.count == 0 || args.count > 100 {
        return Err(Error::usage("--count must be between 1 and 100"));
    }
    let options = gen_options(&args.generate_opts);
    let bits = generator::entropy_bits(&core_options(&options)).round() as u64;

    for _ in 0..args.count {
        println!("{}", generator::generate(&core_options(&options))?);
    }
    eprintln!("~{bits} bits of entropy per password");
    Ok(())
}

fn cmd_totp(path: &Path, args: TotpArgs) -> Result<()> {
    ensure_vault(path)?;
    let master = pass::master_password()?;
    store::warn_if_permissive(path);

    let (code, remaining) = VaultService::new().read(path, &master, |vault| {
        let key = resolve_key(vault, &args.name)?;
        Ok(totp::from_entry(&vault.entries[&key])?)
    })?;

    println!("{code}");
    eprintln!("{remaining}s until the code rotates");
    Ok(())
}

fn cmd_info(path: &Path) -> Result<()> {
    ensure_vault(path)?;
    store::warn_if_permissive(path);

    let _lock = store::lock(path, false)?;
    let bytes = store::read(path)?;
    let meta = vault::inspect(&bytes)?;
    let file_meta = std::fs::metadata(path)?;

    println!("{:<11}{}", "vault:", path.display());
    println!("{:<11}PVM{}", "format:", meta.format_version);
    println!("{:<11}{}", "size:", format_bytes(file_meta.len()));
    println!("{:<11}{}", "kdf:", meta.kdf.describe());
    if let Some(mode) = store::mode(path) {
        println!("{:<11}{mode:04o}", "mode:");
    }
    if let Some(modified) = file_meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
    {
        println!(
            "{:<11}{}",
            "modified:",
            util::format_unix(modified.as_secs() as i64)
        );
    }
    println!(
        "{:<11}locked (run 'pvm list' to see the entries)",
        "entries:"
    );
    Ok(())
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else {
        format!("{:.1} KiB ({bytes} bytes)", bytes as f64 / 1024.0)
    }
}

/// Bridge the CLI's generator flags to the engine's options.
fn core_options(options: &GenerateOptions) -> generator::Options {
    generator::Options {
        length: options.length,
        symbols: options.symbols,
        avoid_ambiguous: options.avoid_ambiguous,
    }
}

struct Row {
    name: String,
    username: Option<String>,
    url: Option<String>,
    totp: bool,
    created_at: i64,
    updated_at: i64,
}
