#![forbid(unsafe_code)]

mod cli;
mod commands;
mod gui;
mod pass;

use clap::Parser;

fn main() {
    // `pvm` on its own is the desktop app; every subcommand is the CLI. The
    // argument scan happens before clap so that no-argument invocation is not a
    // usage error.
    let mut args = std::env::args_os();
    let _program = args.next();
    if args.next().is_none() {
        gui::launch();
        return;
    }

    let cli = cli::Cli::parse();
    if let Err(error) = commands::run(cli) {
        eprintln!("pvm: {error}");
        std::process::exit(error.code());
    }
}
