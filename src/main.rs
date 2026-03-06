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

fn run() -> Result<(String, i32), error::Error> {
    let cli = Cli::parse();
    let repo = repo::discover()?;

    let (msg, code) = match cli.command {
        Command::Check => {
            let (messages, all_passed) = check::check(&repo)?;
            let code = i32::from(!all_passed);
            (messages.join("\n"), code)
        }
        Command::Decrypt => (decrypt::decrypt(&repo)?.join("\n"), 0_i32),
        Command::Encrypt => (encrypt::encrypt(&repo)?.join("\n"), 0_i32),
        Command::Init => (format!("init: {}", repo.root.display()), 0_i32),
        Command::Status => (status::status(&repo)?.join("\n"), 0_i32),
    };

    Ok((msg, code))
}

fn main() {
    match run() {
        Ok((msg, code)) => {
            println!("{msg}");
            if code != 0_i32 {
                std::process::exit(code);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
