mod cli;
mod error;
mod repo;

use clap::Parser as _;

use crate::cli::{Cli, Command};

fn run() -> Result<String, error::Error> {
    let cli = Cli::parse();
    let repo = repo::discover()?;

    let msg = match cli.command {
        Command::Check => format!("check: {}", repo.manifest.display()),
        Command::Decrypt => format!("decrypt: {}", repo.identity.display()),
        Command::Encrypt => format!("encrypt: {}", repo.identity.display()),
        Command::Init => format!("init: {}", repo.root.display()),
        Command::Status => format!("status: {}", repo.gitignore.display()),
    };

    Ok(msg)
}

fn main() {
    match run() {
        Ok(msg) => println!("{msg}"),
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
