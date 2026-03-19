use std::fs;
use std::process;

use crate::config;
use crate::gitignore;
use crate::repo::Repo;

pub struct EntryStatus {
    pub decrypted: bool,
    pub encrypted: bool,
    pub entry: String,
    pub gitignored: bool,
    pub tracked: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error("invalid age data in {entry}.age: {reason}")]
    InvalidAge { entry: String, reason: String },

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

fn is_valid_age(repo: &Repo, entry: &str) -> Result<bool, Error> {
    let path = repo.root.join(format!("{entry}.age"));
    if !path.exists() {
        return Ok(false);
    }
    let data = fs::read(&path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    age::Decryptor::new(&*data).map_err(|err| Error::InvalidAge {
        entry: entry.to_string(),
        reason: err.to_string(),
    })?;
    Ok(true)
}

fn is_git_tracked(repo: &Repo, entry: &str) -> Result<bool, Error> {
    let output = process::Command::new("git")
        .args(["ls-files", "--error-unmatch", entry])
        .current_dir(&repo.root)
        .output()
        .map_err(|source| Error::Io {
            path: "git".to_string(),
            source,
        })?;
    Ok(output.status.success())
}

fn entry_status(repo: &Repo, entry: &str) -> Result<EntryStatus, Error> {
    let decrypted = repo.root.join(entry).exists();
    let encrypted = is_valid_age(repo, entry)?;
    let gitignored =
        gitignore::is_gitignored(&repo.gitignore, entry).map_err(|source| Error::Io {
            path: repo.gitignore.display().to_string(),
            source,
        })?;
    let tracked = is_git_tracked(repo, entry)?;

    Ok(EntryStatus {
        decrypted,
        encrypted,
        entry: entry.to_string(),
        gitignored,
        tracked,
    })
}

pub fn status(repo: &Repo) -> Result<Vec<EntryStatus>, Error> {
    let cfg = config::read_config(&repo.manifest)?;
    let entries = cfg.entries;

    entries
        .iter()
        .map(|entry| entry_status(repo, entry))
        .collect()
}
