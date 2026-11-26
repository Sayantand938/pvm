use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::cli::{
    AddArgs, Cli, Command, CopyArgs, EditArgs, Field, GenerateArgs, GenerateOpts, ListArgs,
    RemoveArgs, ShowArgs, TotpArgs,
};
use crate::error::{Error, Result};
use crate::generator;
use crate::pass;
use crate::paths::vault_path;
use crate::store;
use crate::totp;
use crate::util;
use crate::vault::{self, Entry, VaultFile};

pub fn run(cli: Cli) -> Result<()> {
    let path = vault_path(cli.vault.as_deref());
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
    }
}

// ---------------------------------------------------------------- resolution

fn gen_options(opts: &GenerateOpts) -> generator::Options {
    generator::Options {
        length: opts.length,
        symbols: !opts.no_symbols,
        avoid_ambiguous: opts.no_ambiguous,
    }
}

fn missing_vault(path: &Path) -> Error {
    Error::run(format!(
        "no vault at {} — run 'pvm init' first",
        path.display()
    ))
}

fn normalize_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(Error::usage("entry name must not be empty"));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::usage(
            "entry name must not contain control characters",
        ));
    }
    if name.chars().count() > 200 {
        return Err(Error::usage("entry name is too long (max 200 characters)"));
    }
    Ok(name.to_string())
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn read_password_stdin() -> Result<String> {
    let mut buffer = String::new();
    io::stdin().read_to_string(&mut buffer)?;
    let line = buffer.lines().next().unwrap_or("").to_string();
    if line.is_empty() {
        return Err(Error::run("no password received on stdin"));
    }
    Ok(line)
}

fn field_value(entry: &Entry, field: Field) -> Result<String> {
    let value = match field {
        Field::Username => entry.username.clone(),
        Field::Password => entry.password.clone(),
        Field::Url => entry.url.clone(),
        Field::Notes => entry.notes.clone(),
        Field::Totp => entry.totp.clone(),
    };
    value.ok_or_else(|| Error::run(format!("entry has no {} field", field.as_str())))
}

// ------------------------------------------------------------------ plumbing

fn open_vault(path: &Path) -> Result<(VaultFile, store::VaultLock)> {
    if !path.exists() {
        return Err(missing_vault(path));
    }
    let lock = store::lock(path, false)?;
    let bytes = store::read(path)?;
    store::warn_if_permissive(path);
    let password = pass::master_password()?;
    let file = VaultFile::open(&bytes, &password)?;
    Ok((file, lock))
}

fn open_vault_mut(path: &Path) -> Result<(VaultFile, store::VaultLock)> {
    if !path.exists() {
        return Err(missing_vault(path));
    }
    let lock = store::lock(path, true)?;
    let bytes = store::read(path)?;
    store::warn_if_permissive(path);
    let password = pass::master_password()?;
    let file = VaultFile::open(&bytes, &password)?;
    Ok((file, lock))
}

fn save_vault(file: &mut VaultFile, path: &Path) -> Result<()> {
    let bytes = file.seal()?;
    store::write_atomic(path, &bytes)
}

// ------------------------------------------------------------------ commands

fn cmd_init(path: &Path) -> Result<()> {
    if path.exists() {
        if path.is_dir() {
            return Err(Error::run(format!(
                "{} is a directory, not a vault file",
                path.display()
            )));
        }
        return Err(Error::run(format!(
            "vault already exists at {}\nrefusing to overwrite it",
            path.display()
        )));
    }

    let password = pass::new_master_password()?;
    let _lock = store::lock(path, true)?;
    if path.exists() {
        return Err(Error::run(format!(
            "vault already exists at {}",
            path.display()
        )));
    }

    let mut file = VaultFile::create(&password)?;
    save_vault(&mut file, path)?;

    eprintln!("Created vault at {}", path.display());
    eprintln!("Back up that file: the vault plus your master password is all you need.");
    Ok(())
}

fn cmd_add(path: &Path, args: AddArgs) -> Result<()> {
    let name = normalize_name(&args.name)?;
    let (mut file, _lock) = open_vault_mut(path)?;
    if file.vault.entries.contains_key(&name) {
        return Err(Error::run(format!(
            "an entry named '{name}' already exists; use 'pvm edit {name}'"
        )));
    }

    let mut generated_password = None;
    let password = if args.generate {
        let generated = generator::generate(&gen_options(&args.generate_opts))?;
        generated_password = Some(generated.clone());
        Some(generated)
    } else if args.password_stdin {
        Some(read_password_stdin()?)
    } else {
        Some(pass::new_entry_password(&name)?)
    };

    let now = util::now();
    let entry = Entry {
        username: clean(args.username),
        password,
        url: clean(args.url),
        notes: clean(args.notes),
        totp: args
            .totp
            .map(|secret| totp::normalize(&secret))
            .transpose()?,
        created_at: now,
        updated_at: now,
    };

    file.vault.entries.insert(name.clone(), entry);
    save_vault(&mut file, path)?;

    eprintln!("Added '{name}'.");
    if let Some(password) = generated_password {
        println!("{password}");
    }
    Ok(())
}

fn cmd_list(path: &Path, args: ListArgs) -> Result<()> {
    let (file, _lock) = open_vault(path)?;
    let entries = &file.vault.entries;

    if args.json {
        let rows: Vec<serde_json::Value> = entries
            .iter()
            .map(|(name, entry)| {
                serde_json::json!({
                    "name": name,
                    "username": entry.username,
                    "url": entry.url,
                    "totp": entry.totp.is_some(),
                    "created_at": entry.created_at,
                    "updated_at": entry.updated_at,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }

    if entries.is_empty() {
        eprintln!("Vault is empty. Add an entry with: pvm add <name>");
        return Ok(());
    }

    let rows: Vec<[String; 4]> = entries
        .iter()
        .map(|(name, entry)| {
            [
                name.clone(),
                entry.username.clone().unwrap_or_default(),
                entry.url.clone().unwrap_or_default(),
                if entry.totp.is_some() {
                    "yes".to_string()
                } else {
                    String::new()
                },
            ]
        })
        .collect();
    print_table(&rows);

    eprintln!(
        "{} {}",
        entries.len(),
        if entries.len() == 1 {
            "entry"
        } else {
            "entries"
        }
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
    let (file, _lock) = open_vault(path)?;
    let name = util::resolve(&file.vault.entries, &args.name)?;
    let entry = &file.vault.entries[&name];

    if let Some(field) = args.field {
        println!("{}", field_value(entry, field)?);
        return Ok(());
    }

    if args.json {
        let mut object = serde_json::to_value(entry)?;
        if let Some(map) = object.as_object_mut() {
            map.insert("name".to_string(), serde_json::Value::String(name));
        }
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
    let (file, _lock) = open_vault(path)?;
    let name = util::resolve(&file.vault.entries, &args.name)?;
    let entry = &file.vault.entries[&name];

    let value = if args.field == Field::Totp {
        totp::from_entry(entry)?.0
    } else {
        field_value(entry, args.field)?
    };

    let clear_after = (args.clear_after > 0).then_some(args.clear_after);
    crate::clipboard::copy(&value, clear_after)?;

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
    let (mut file, _lock) = open_vault_mut(path)?;
    let name = util::resolve(&file.vault.entries, &args.name)?;
    let mut entry = file.vault.entries[&name].clone();
    let new_name = match &args.rename {
        Some(raw) => Some(normalize_name(raw)?),
        None => None,
    };

    let mut changed = false;

    if let Some(username) = args.username {
        entry.username = clean(Some(username));
        changed = true;
    }
    if let Some(url) = args.url {
        entry.url = clean(Some(url));
        changed = true;
    }
    if let Some(notes) = args.notes {
        entry.notes = clean(Some(notes));
        changed = true;
    }
    if let Some(secret) = args.totp {
        entry.totp = if secret.trim().is_empty() {
            None
        } else {
            Some(totp::normalize(&secret)?)
        };
        changed = true;
    }

    let mut generated_password = None;
    if args.password || args.generate || args.password_stdin {
        let password = if args.generate {
            let generated = generator::generate(&gen_options(&args.generate_opts))?;
            generated_password = Some(generated.clone());
            generated
        } else if args.password_stdin {
            read_password_stdin()?
        } else {
            pass::new_entry_password(&name)?
        };
        entry.password = Some(password);
        changed = true;
    }

    if new_name.as_deref().is_some_and(|new| new != name) {
        changed = true;
    }

    if !changed {
        return Err(Error::usage(
            "nothing to change; pass at least one option (see 'pvm edit --help')",
        ));
    }

    entry.updated_at = util::now();
    let final_name = new_name.unwrap_or_else(|| name.clone());
    if final_name != name {
        if file.vault.entries.contains_key(&final_name) {
            return Err(Error::run(format!(
                "an entry named '{final_name}' already exists"
            )));
        }
        file.vault.entries.remove(&name);
    }
    file.vault.entries.insert(final_name.clone(), entry);
    save_vault(&mut file, path)?;

    eprintln!("Updated '{final_name}'.");
    if let Some(password) = generated_password {
        println!("{password}");
    }
    Ok(())
}

fn cmd_remove(path: &Path, args: RemoveArgs) -> Result<()> {
    let (mut file, _lock) = open_vault_mut(path)?;
    let name = util::resolve(&file.vault.entries, &args.name)?;

    if !args.yes {
        if !io::stdin().is_terminal() {
            return Err(Error::usage(
                "stdin is not a terminal; pass --yes to delete without confirmation",
            ));
        }
        eprint!("Delete '{name}'? [y/N] ");
        io::stderr().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            eprintln!("Aborted.");
            return Ok(());
        }
    }

    file.vault.entries.remove(&name);
    save_vault(&mut file, path)?;
    eprintln!("Deleted '{name}'.");
    Ok(())
}

fn cmd_passwd(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(missing_vault(path));
    }
    let _lock = store::lock(path, true)?;
    store::warn_if_permissive(path);
    let bytes = store::read(path)?;

    let old_password = pass::master_password()?;
    let mut file = VaultFile::open(&bytes, &old_password)?;

    let new_password = pass::new_master_password()?;
    if *new_password == *old_password {
        return Err(Error::run("new password is the same as the old one"));
    }

    file.rotate_key(&new_password)?;
    save_vault(&mut file, path)?;

    eprintln!("Master password changed.");
    eprintln!("Backups made before now still require the old password.");
    Ok(())
}

fn cmd_generate(args: GenerateArgs) -> Result<()> {
    if args.count == 0 || args.count > 100 {
        return Err(Error::usage("--count must be between 1 and 100"));
    }
    let options = gen_options(&args.generate_opts);
    let bits = generator::entropy_bits(&options).round() as u64;

    for _ in 0..args.count {
        println!("{}", generator::generate(&options)?);
    }
    eprintln!("~{bits} bits of entropy per password");
    Ok(())
}

fn cmd_totp(path: &Path, args: TotpArgs) -> Result<()> {
    let (file, _lock) = open_vault(path)?;
    let name = util::resolve(&file.vault.entries, &args.name)?;
    let (code, remaining) = totp::from_entry(&file.vault.entries[&name])?;

    println!("{code}");
    eprintln!("{remaining}s until the code rotates");
    Ok(())
}

fn cmd_info(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(missing_vault(path));
    }
    let _lock = store::lock(path, false)?;
    let bytes = store::read(path)?;
    store::warn_if_permissive(path);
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
