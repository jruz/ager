mod check;
mod cli;
mod decrypt;
mod encrypt;
mod error;
mod gitignore;
mod identity;
mod manifest;
mod repo;
mod status;

use clap::Parser as _;

use crate::cli::{Cli, Command};

fn run() -> Result<String, error::Error> {
    let cli = Cli::parse();
    let repo = repo::discover()?;

    let msg = match cli.command {
        Command::Check => check::check(&repo)?.join("\n"),
        Command::Decrypt => decrypt::decrypt(&repo)?.join("\n"),
        Command::Encrypt => encrypt::encrypt(&repo)?.join("\n"),
        Command::Init => format!("init: {}", repo.root.display()),
        Command::Status => status::status(&repo)?.join("\n"),
    };

    Ok(msg)
}

fn main() {
    match run() {
        Ok(msg) => println!("{msg}"),
        Err(error::Error::CheckFailed(msg)) => {
            println!("{msg}");
            std::process::exit(1);
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
