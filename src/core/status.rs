use crate::core::repo::Repo;
use crate::core::{config, entry, snapshot};
use crate::libs::gitignore;
use crate::libs::lockfile;

#[derive(Debug, Eq, PartialEq)]
pub enum EntryState {
    Conflict,
    Missing,
    NeedsDecrypt,
    NeedsEncrypt,
    NoLockEntry,
    Ok,
}

pub struct Entry {
    pub gitignored: bool,
    pub name: String,
    pub state: EntryState,
    pub tracked: bool,
}

#[derive(Eq, PartialEq)]
pub enum LockProtection {
    Protected,
    Tracked,
    Unignored,
}

pub struct Report {
    pub entries: Vec<Entry>,
    pub identity: Option<String>,
    pub lock_protection: LockProtection,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Gitignore(#[from] gitignore::Error),

    #[error(transparent)]
    Lockfile(#[from] lockfile::Error),

    #[error(transparent)]
    Repo(#[from] crate::core::repo::Error),

    #[error(transparent)]
    Snapshot(#[from] snapshot::Error),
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

fn state(snapshot: entry::State) -> EntryState {
    match snapshot {
        entry::State::Missing => EntryState::Missing,
        entry::State::CiphertextOnly | entry::State::Pair(entry::Changes::Ciphertext) => {
            EntryState::NeedsDecrypt
        }
        entry::State::PlaintextOnly | entry::State::Pair(entry::Changes::Plaintext) => {
            EntryState::NeedsEncrypt
        }
        entry::State::Pair(entry::Changes::Unrecorded) => EntryState::NoLockEntry,
        entry::State::Pair(entry::Changes::Unchanged) => EntryState::Ok,
        entry::State::Pair(entry::Changes::Both) => EntryState::Conflict,
    }
}

fn entry_status(repo: &Repo, entry: &str, lock: &lockfile::Lockfile) -> Result<Entry, Error> {
    let plain_path = repo.root.join(entry);
    let encrypted_path = repo.root.join(format!("{entry}.age"));
    let saved = lock.entries.get(entry);
    let loaded = snapshot::load(&plain_path, &encrypted_path, saved)?;
    let state = state(loaded.state);
    let gitignored = gitignore::is_ignored_by_git(&repo.root, entry)?;
    let tracked = gitignore::is_tracked_by_git(&repo.root, entry)?;

    Ok(Entry {
        gitignored,
        name: entry.to_string(),
        state,
        tracked,
    })
}

fn identity_display(identity: Option<&str>) -> Result<Option<String>, Error> {
    let Some(identity_value) = identity else {
        return Ok(None);
    };
    let identity_option = Some(identity_value);
    let path = crate::core::repo::resolve_identity(identity_option)?;
    let canonical = crate::core::repo::canonicalize(&path)?;
    let display = canonical.display().to_string();
    let result = Some(display);
    Ok(result)
}

pub fn status(repo: &Repo) -> Result<Report, Error> {
    let cfg = config::read_operational(&repo.manifest)?;
    let identity_ref = cfg.identity.as_deref();
    let identity = identity_display(identity_ref)?;
    let lock_protection = lock_protection(repo)?;
    let lock = lockfile::read(&repo.lockfile)?;

    let entries = cfg
        .entries
        .iter()
        .map(|entry| entry_status(repo, entry, &lock))
        .collect::<Result<Vec<Entry>, Error>>()?;

    Ok(Report {
        entries,
        identity,
        lock_protection,
    })
}
