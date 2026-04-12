use std::fs;
use std::process;

use crate::config;
use crate::gitignore;
use crate::lockfile;
use crate::repo::Repo;

#[derive(Debug, Eq, PartialEq)]
pub enum EntryState {
    Conflict,
    Missing,
    NeedsDecrypt,
    NeedsEncrypt,
    NoLockEntry,
    Ok,
}

pub struct EntryStatus {
    pub entry: String,
    pub gitignored: bool,
    pub state: EntryState,
    pub tracked: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error(transparent)]
    Lockfile(#[from] lockfile::Error),
}

fn read_file(root: &std::path::Path, name: &str) -> Result<Vec<u8>, Error> {
    let path = root.join(name);
    fs::read(&path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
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
    let tracked = output.status.success();
    Ok(tracked)
}

fn determine_state(
    repo: &Repo,
    entry: &str,
    lock: &lockfile::Lockfile,
) -> Result<EntryState, Error> {
    let plain_exists = repo.root.join(entry).exists();
    let age_exists = repo.root.join(format!("{entry}.age")).exists();

    match (plain_exists, age_exists) {
        (false, false) => Ok(EntryState::Missing),
        (false, true) => Ok(EntryState::NeedsDecrypt),
        (true, false) => Ok(EntryState::NeedsEncrypt),
        (true, true) => {
            let Some(hashes) = lock.entries.get(entry) else {
                return Ok(EntryState::NoLockEntry);
            };
            let plain_data = read_file(&repo.root, entry)?;
            let age_data = read_file(&repo.root, &format!("{entry}.age"))?;
            let plain_changed = lockfile::compute_hash(&plain_data) != hashes.plain_hash;
            let age_changed = lockfile::compute_hash(&age_data) != hashes.age_hash;

            match (plain_changed, age_changed) {
                (false, false) => Ok(EntryState::Ok),
                (true, false) => Ok(EntryState::NeedsEncrypt),
                (false, true) => Ok(EntryState::NeedsDecrypt),
                (true, true) => Ok(EntryState::Conflict),
            }
        }
    }
}

fn entry_status(repo: &Repo, entry: &str, lock: &lockfile::Lockfile) -> Result<EntryStatus, Error> {
    let state = determine_state(repo, entry, lock)?;
    let gitignored =
        gitignore::is_ignored_by_git(&repo.root, entry).map_err(|source| Error::Io {
            path: "git".to_string(),
            source,
        })?;
    let tracked = is_git_tracked(repo, entry)?;

    Ok(EntryStatus {
        entry: entry.to_string(),
        gitignored,
        state,
        tracked,
    })
}

pub fn status(repo: &Repo) -> Result<Vec<EntryStatus>, Error> {
    let cfg = config::read_config(&repo.manifest)?;
    let lock = lockfile::read_lockfile(&repo.lockfile)?;

    cfg.entries
        .iter()
        .map(|entry| entry_status(repo, entry, &lock))
        .collect()
}
