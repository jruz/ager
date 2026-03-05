use clap::{Parser, Subcommand};

#[derive(Subcommand)]
pub enum Command {
    Check,
    Decrypt,
    Encrypt,
    Init,
    Status,
}

#[derive(Parser)]
#[command(about = "Manage age-encrypted files in a git repo")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}
