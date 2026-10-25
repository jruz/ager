#[derive(clap::Subcommand)]
pub enum Command {
    #[command(about = "Add a file to ager and encrypt it")]
    Add {
        #[arg(help = "File to add, relative to the current directory")]
        path: std::path::PathBuf,
    },
    #[command(about = "Decrypt .age files back to plaintext")]
    Decrypt {
        #[arg(help = "Monitored plaintext path or .age alias, relative to the current directory")]
        path: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Overwrite local changes when both plain and .age have changed"
        )]
        force: bool,
    },
    #[command(about = "Encrypt plaintext files listed in ager.yaml")]
    Encrypt {
        #[arg(help = "Monitored plaintext path, relative to the current directory")]
        path: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Overwrite .age file when both plain and .age have changed"
        )]
        force: bool,
    },
    #[command(about = "Initialize ager in the current git repo")]
    Init,
    #[command(about = "Show encryption status of all entries")]
    Status,
}

#[derive(clap::Parser)]
#[command(about = "Manage age-encrypted files in a git repo", version = crate::version::clap_version())]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}
