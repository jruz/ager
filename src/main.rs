mod cli;
mod error;
mod repo;

use clap::Parser as _;

use crate::cli::{Cli, Command};

fn run() -> Result<(), error::Error> {
    let cli = Cli::parse();
    let repo = repo::discover()?;

    match cli.command {
        Command::Check => println!("check: {}", repo.manifest.display()),
        Command::Decrypt => println!("decrypt: {}", repo.identity.display()),
        Command::Encrypt => println!("encrypt: {}", repo.identity.display()),
        Command::Init => println!("init: {}", repo.root.display()),
        Command::Status => println!("status: {}", repo.gitignore.display()),
    }

    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
