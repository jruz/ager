mod cli;
mod error;
mod gitignore;
mod manifest;
mod repo;

use clap::Parser as _;

use crate::cli::{Cli, Command};

fn run() -> Result<String, error::Error> {
    let cli = Cli::parse();
    let repo = repo::discover()?;

    let entries = manifest::read_manifest(&repo.manifest)?;

    let msg = match cli.command {
        Command::Check => {
            let ignored_count = entries
                .iter()
                .filter(|entry| gitignore::is_gitignored(&repo.gitignore, entry).unwrap_or(false))
                .count();
            format!(
                "check: {} entries, {} gitignored",
                entries.len(),
                ignored_count
            )
        }
        Command::Decrypt => format!(
            "decrypt: {} entries, identity: {}",
            entries.len(),
            repo.identity.display()
        ),
        Command::Encrypt => {
            for entry in &entries {
                gitignore::ensure_gitignored(&repo.gitignore, entry)?;
            }
            format!(
                "encrypt: {} entries, identity: {}",
                entries.len(),
                repo.identity.display()
            )
        }
        Command::Init => format!("init: {}", repo.root.display()),
        Command::Status => format!(
            "status: {} entries, gitignore: {}",
            entries.len(),
            repo.gitignore.display()
        ),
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
