#[derive(clap::Subcommand)]
pub enum Command {
    #[command(about = "Add a file to ager and encrypt it using post-quantum keys")]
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
    #[command(
        about = "Encrypt all added files, or one selected file, using post-quantum keys",
        after_help = "Requires an AGE-SECRET-KEY-PQ-1 identity. Legacy keys remain usable for decryption.\nUse --reencrypt after configuring PQ keys to replace existing ciphertext.\nOld ciphertext in Git history or copied elsewhere remains vulnerable to future quantum decryption.\nRotate long-lived credentials exposed in those copies separately."
    )]
    Encrypt {
        #[arg(help = "File to encrypt, relative to the current directory (must already be added)")]
        path: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Overwrite the .age file if both copies changed or no previous state is recorded"
        )]
        force: bool,
        #[arg(
            long,
            help = "Replace each selected PATH.age file even when unchanged; keep plaintext and existing conflict checks"
        )]
        reencrypt: bool,
    },
    #[command(hide = true)]
    HookStatus,
    #[command(
        about = "Set up ager in this Git repository",
        after_help = "Also ignores ager-lock.yaml. Safe to rerun; existing files are preserved."
    )]
    Init,
    #[command(hide = true)]
    PreCommit,
    #[command(
        about = "Show file encryption status",
        after_help = "Read-only. Returns 1 if files need attention or local lock state is not protected."
    )]
    Status,
}

#[derive(clap::Parser)]
#[command(
    about = "Manage age-encrypted files in a Git repository",
    after_help = "Commit .age files and ager.yaml, not plaintext or ager-lock.yaml.\nThe lockfile records local state; sharing it can misidentify changes after a pull."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

pub enum Action {
    Run(Cli),
    Version,
}

pub fn parse(version: &'static str) -> Action {
    use clap::CommandFactory as _;
    use clap::FromArgMatches as _;

    let matches = match Cli::command().version(version).try_get_matches() {
        Ok(matches) => matches,
        Err(error) => {
            if error.kind() != clap::error::ErrorKind::DisplayVersion {
                error.exit();
            }
            return Action::Version;
        }
    };
    match Cli::from_arg_matches(&matches) {
        Ok(cli) => Action::Run(cli),
        Err(error) => error.exit(),
    }
}
