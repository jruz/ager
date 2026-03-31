use std::fs;
use std::io::Read as _;
use std::path::Path;

use crate::config;
use crate::identity;
use crate::lockfile;
use crate::repo::Repo;

pub enum EntryResult {
    BothChanged(String),
    Decrypted(String),
    NoLockEntry(String),
    NotEncrypted(String),
    PlainChanged(String),
    Unchanged(String),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Decrypt(#[from] age::DecryptError),

    #[error(transparent)]
    Identity(#[from] identity::Error),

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

fn as_identity(identity: &age::x25519::Identity) -> &dyn age::Identity {
    identity
}

fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

fn decrypt_file(
    encrypted_path: &Path,
    plain_path: &Path,
    identities: &[age::x25519::Identity],
) -> Result<(), Error> {
    let encrypted = read_file(encrypted_path)?;
    let decryptor = age::Decryptor::new(&*encrypted)?;
    let mut reader = decryptor.decrypt(identities.iter().map(as_identity))?;
    let mut decrypted = Vec::new();
    reader
        .read_to_end(&mut decrypted)
        .map_err(|source| Error::Io {
            path: encrypted_path.display().to_string(),
            source,
        })?;
    fs::write(plain_path, &decrypted).map_err(|source| Error::Io {
        path: plain_path.display().to_string(),
        source,
    })?;
    Ok(())
}

fn decrypt_and_update_lock(
    entry: &str,
    encrypted_path: &Path,
    plain_path: &Path,
    identities: &[age::x25519::Identity],
    lock: &mut lockfile::Lockfile,
) -> Result<EntryResult, Error> {
    decrypt_file(encrypted_path, plain_path, identities)?;
    let plain_data = read_file(plain_path)?;
    let age_data = read_file(encrypted_path)?;
    lock.entries.insert(
        entry.to_string(),
        lockfile::EntryHashes {
            plain_hash: lockfile::compute_hash(&plain_data),
            age_hash: lockfile::compute_hash(&age_data),
        },
    );
    Ok(EntryResult::Decrypted(entry.to_string()))
}

fn process_entry(
    entry: &str,
    repo: &Repo,
    identities: &[age::x25519::Identity],
    lock: &mut lockfile::Lockfile,
    force: bool,
) -> Result<EntryResult, Error> {
    let encrypted_path = repo.root.join(format!("{entry}.age"));
    if !encrypted_path.exists() {
        return Ok(EntryResult::NotEncrypted(entry.to_string()));
    }

    let plain_path = repo.root.join(entry);
    if !plain_path.exists() {
        return decrypt_and_update_lock(entry, &encrypted_path, &plain_path, identities, lock);
    }

    let lock_entry = match lock.entries.get(entry) {
        Some(hashes) => hashes.clone(),
        None if force => {
            return decrypt_and_update_lock(entry, &encrypted_path, &plain_path, identities, lock);
        }
        None => return Ok(EntryResult::NoLockEntry(entry.to_string())),
    };

    let plain_data = read_file(&plain_path)?;
    let age_data = read_file(&encrypted_path)?;
    let current_plain_hash = lockfile::compute_hash(&plain_data);
    let current_age_hash = lockfile::compute_hash(&age_data);
    let plain_changed = current_plain_hash != lock_entry.plain_hash;
    let age_changed = current_age_hash != lock_entry.age_hash;

    match (plain_changed, age_changed) {
        (false, false) => Ok(EntryResult::Unchanged(entry.to_string())),
        (false, true) => {
            decrypt_and_update_lock(entry, &encrypted_path, &plain_path, identities, lock)
        }
        (true, false | true) if force => {
            decrypt_and_update_lock(entry, &encrypted_path, &plain_path, identities, lock)
        }
        (true, false) => Ok(EntryResult::PlainChanged(entry.to_string())),
        (true, true) => Ok(EntryResult::BothChanged(entry.to_string())),
    }
}

pub fn decrypt(repo: &Repo, force: bool) -> Result<Vec<EntryResult>, Error> {
    let cfg = config::read_config(&repo.manifest)?;
    let identity_path = crate::repo::resolve_identity(cfg.identity.as_deref())?;
    let identities = identity::load_identities(&identity_path)?;
    let mut lock = lockfile::read_lockfile(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in &cfg.entries {
        results.push(process_entry(entry, repo, &identities, &mut lock, force)?);
    }

    lockfile::write_lockfile(&repo.lockfile, &lock)?;
    Ok(results)
}
