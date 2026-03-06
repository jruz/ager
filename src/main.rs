mod cli;
mod encrypt;
mod error;
mod gitignore;
mod identity;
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
            let mut ignored_count = 0_u64;
            for entry in &entries {
                if gitignore::is_gitignored(&repo.gitignore, entry)? {
                    ignored_count += 1;
                }
            }
            format!(
                "check: {} entries, {ignored_count} gitignored",
                entries.len(),
            )
        }
        Command::Decrypt => {
            let identities = identity::load_identities(&repo.identity)?;
            format!(
                "decrypt: {} entries, {} identities",
                entries.len(),
                identities.len()
            )
        }
        Command::Encrypt => encrypt::encrypt(&repo)?.join("\n"),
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
