#![forbid(unsafe_code)]

mod cli;
mod commands;
mod pass;

use clap::Parser;

fn main() {
    let cli = cli::Cli::parse();
    if let Err(error) = commands::run(cli) {
        eprintln!("pvm: {error}");
        std::process::exit(error.code());
    }
}
