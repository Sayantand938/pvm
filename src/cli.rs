use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser, Debug)]
#[command(
    name = "pvm",
    version,
    about = "Encrypted, local-first password manager",
    long_about = "pvm keeps your logins in one file encrypted with XChaCha20-Poly1305.\n\
                  The key is derived from your master password with Argon2id.",
    propagate_version = true
)]
pub struct Cli {
    /// Vault file to use [default: $XDG_DATA_HOME/pvm/vault.pvm]
    #[arg(long, global = true, env = "PVM_VAULT", value_name = "PATH")]
    pub vault: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Create a new, empty vault
    Init,
    /// Add an entry
    Add(AddArgs),
    /// List entries
    #[command(alias = "ls")]
    List(ListArgs),
    /// Show an entry
    #[command(alias = "get")]
    Show(ShowArgs),
    /// Copy a field to the clipboard
    #[command(alias = "cp")]
    Copy(CopyArgs),
    /// Modify an entry
    Edit(EditArgs),
    /// Delete an entry
    #[command(alias = "rm")]
    Remove(RemoveArgs),
    /// Change the master password
    #[command(alias = "pass")]
    Passwd,
    /// Generate a random password
    #[command(alias = "gen")]
    Generate(GenerateArgs),
    /// Print a TOTP code for an entry
    Totp(TotpArgs),
    /// Show vault metadata without unlocking it
    Info,
    /// Open the desktop window
    Gui,
}

/// A field of an entry.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum Field {
    Username,
    Password,
    Url,
    Notes,
    Totp,
}

impl Field {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Password => "password",
            Self::Url => "url",
            Self::Notes => "notes",
            Self::Totp => "totp",
        }
    }
}

#[derive(Args, Debug, Clone)]
pub struct GenerateOpts {
    /// Password length
    #[arg(short = 'l', long, default_value_t = 24, value_name = "N")]
    pub length: usize,

    /// Exclude symbols
    #[arg(long)]
    pub no_symbols: bool,

    /// Exclude look-alike characters (I l 1 O 0 o)
    #[arg(long)]
    pub no_ambiguous: bool,
}

#[derive(Args, Debug)]
pub struct AddArgs {
    /// Name of the entry, e.g. "github"
    pub name: String,

    /// Username or e-mail
    #[arg(short, long)]
    pub username: Option<String>,

    /// Website URL
    #[arg(long)]
    pub url: Option<String>,

    /// Free-form notes
    #[arg(long)]
    pub notes: Option<String>,

    /// TOTP secret (base32) or otpauth:// URI
    #[arg(long)]
    pub totp: Option<String>,

    /// Generate a random password instead of prompting
    #[arg(short, long, conflicts_with = "password_stdin")]
    pub generate: bool,

    /// Read the password from the first line of stdin
    #[arg(long, conflicts_with = "generate")]
    pub password_stdin: bool,

    #[command(flatten)]
    pub generate_opts: GenerateOpts,
}

#[derive(Args, Debug)]
pub struct ListArgs {
    /// Machine-readable output
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShowArgs {
    /// Name of the entry
    pub name: String,

    /// Print only this field (no formatting)
    #[arg(short, long, value_enum, conflicts_with = "json")]
    pub field: Option<Field>,

    /// Machine-readable output including the password
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct CopyArgs {
    /// Name of the entry
    pub name: String,

    /// Field to copy
    #[arg(short, long, value_enum, default_value_t = Field::Password)]
    pub field: Field,

    /// Clear the clipboard after this many seconds (0 = keep)
    #[arg(long, default_value_t = 30, value_name = "SECS")]
    pub clear_after: u64,
}

#[derive(Args, Debug)]
pub struct EditArgs {
    /// Name of the entry
    pub name: String,

    /// Rename the entry
    #[arg(long, value_name = "NEW")]
    pub rename: Option<String>,

    /// Username or e-mail (empty string clears it)
    #[arg(short, long)]
    pub username: Option<String>,

    /// Website URL (empty string clears it)
    #[arg(long)]
    pub url: Option<String>,

    /// Free-form notes (empty string clears them)
    #[arg(long)]
    pub notes: Option<String>,

    /// TOTP secret or otpauth:// URI (empty string clears it)
    #[arg(long)]
    pub totp: Option<String>,

    /// Prompt for a new password
    #[arg(long, conflicts_with_all = ["generate", "password_stdin"])]
    pub password: bool,

    /// Read the new password from the first line of stdin
    #[arg(long, conflicts_with_all = ["password", "generate"])]
    pub password_stdin: bool,

    /// Replace the password with a generated one
    #[arg(short, long, conflicts_with_all = ["password", "password_stdin"])]
    pub generate: bool,

    #[command(flatten)]
    pub generate_opts: GenerateOpts,
}

#[derive(Args, Debug)]
pub struct RemoveArgs {
    /// Name of the entry
    pub name: String,

    /// Do not ask for confirmation
    #[arg(short = 'y', long)]
    pub yes: bool,
}

#[derive(Args, Debug)]
pub struct GenerateArgs {
    #[command(flatten)]
    pub generate_opts: GenerateOpts,

    /// How many passwords to print
    #[arg(short = 'n', long, default_value_t = 1, value_name = "N")]
    pub count: usize,
}

#[derive(Args, Debug)]
pub struct TotpArgs {
    /// Name of the entry
    pub name: String,
}
