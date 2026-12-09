use std::fs;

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

#[derive(Eq, PartialEq)]
pub enum LockProtection {
    Protected,
    Tracked,
    Unignored,
}

pub struct StatusReport {
    pub entries: Vec<EntryStatus>,
    pub identity: Option<String>,
    pub lock_protection: LockProtection,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Gitignore(#[from] gitignore::Error),

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error(transparent)]
    Lockfile(#[from] lockfile::Error),

    #[error(transparent)]
    Repo(#[from] crate::repo::Error),
}

fn read_file(root: &std::path::Path, name: &str) -> Result<Vec<u8>, Error> {
    let path = root.join(name);
    fs::read(&path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

fn lock_protection(repo: &Repo) -> Result<LockProtection, Error> {
    if gitignore::is_tracked_by_git(&repo.root, "ager-lock.yaml")? {
        return Ok(LockProtection::Tracked);
    }
    if gitignore::is_lock_ignored(&repo.root)? {
        return Ok(LockProtection::Protected);
    }
    Ok(LockProtection::Unignored)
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
    let gitignored = gitignore::is_ignored_by_git(&repo.root, entry)?;
    let tracked = gitignore::is_tracked_by_git(&repo.root, entry)?;

    Ok(EntryStatus {
        entry: entry.to_string(),
        gitignored,
        state,
        tracked,
    })
}

fn identity_display(identity: Option<&str>) -> Result<Option<String>, Error> {
    let Some(identity_value) = identity else {
        return Ok(None);
    };
    let identity_option = Some(identity_value);
    let path = crate::repo::resolve_identity(identity_option)?;
    let canonical = crate::repo::canonicalize(&path)?;
    let display = canonical.display().to_string();
    let result = Some(display);
    Ok(result)
}

pub fn status(repo: &Repo) -> Result<StatusReport, Error> {
    let cfg = config::read_operational_config(&repo.manifest)?;
    let identity_ref = cfg.identity.as_deref();
    let identity = identity_display(identity_ref)?;
    let lock_protection = lock_protection(repo)?;
    let lock = lockfile::read_lockfile(&repo.lockfile)?;

    let entries = cfg
        .entries
        .iter()
        .map(|entry| entry_status(repo, entry, &lock))
        .collect::<Result<Vec<EntryStatus>, Error>>()?;

    Ok(StatusReport {
        entries,
        identity,
        lock_protection,
    })
}
