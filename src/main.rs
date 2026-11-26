#![forbid(unsafe_code)]

use clap::Parser;

fn main() {
    let cli = pvm::cli::Cli::parse();
    if let Err(error) = pvm::commands::run(cli) {
        eprintln!("pvm: {error}");
        std::process::exit(error.code());
    }
}
