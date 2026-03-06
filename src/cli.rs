#[derive(clap::Subcommand)]
pub enum Command {
    Check,
    Decrypt,
    Encrypt,
    Init,
    Status,
}

#[derive(clap::Parser)]
#[command(about = "Manage age-encrypted files in a git repo")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}
