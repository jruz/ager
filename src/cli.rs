#[derive(clap::Subcommand)]
pub enum Command {
    Decrypt {
        #[arg(long)]
        force: bool,
    },
    Encrypt {
        #[arg(long)]
        force: bool,
    },
    Init,
    Status,
}

#[derive(clap::Parser)]
#[command(about = "Manage age-encrypted files in a git repo")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}
