#[derive(clap::Subcommand)]
pub enum Command {
    #[command(about = "Add a file to ager and encrypt it")]
    Add {
        #[arg(help = "File to add, relative to the current directory")]
        path: std::path::PathBuf,
    },
    #[command(about = "Decrypt all added files, or one selected file")]
    Decrypt {
        #[arg(help = "File to restore, or its .age file, relative to the current directory")]
        path: Option<std::path::PathBuf>,
        #[arg(long, help = "Overwrite the local file, discarding local changes")]
        force: bool,
    },
    #[command(about = "Encrypt all added files, or one selected file")]
    Encrypt {
        #[arg(help = "File to encrypt, relative to the current directory (must already be added)")]
        path: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Overwrite the .age file if both copies changed or no previous state is recorded"
        )]
        force: bool,
    },
    #[command(about = "Set up ager in this Git repository")]
    Init,
    #[command(about = "Show file encryption status")]
    Status,
}

#[derive(clap::Parser)]
#[command(about = "Manage age-encrypted files in a Git repository", version = crate::version::clap_version())]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}
