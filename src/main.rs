mod cli;

use clap::Parser as _;

use crate::cli::{Cli, Command};

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Command::Check => println!("check"),
        Command::Decrypt => println!("decrypt"),
        Command::Encrypt => println!("encrypt"),
        Command::Init => println!("init"),
        Command::Status => println!("status"),
    }
}
