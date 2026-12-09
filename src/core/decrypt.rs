use std::fs;
use std::io::Read as _;
use std::path::Path;

use crate::core::config;
use crate::core::repo::Repo;
use crate::core::selection;
use crate::libs::identity;
use crate::libs::lockfile;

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
    Repo(#[from] crate::core::repo::Error),

    #[error(transparent)]
    Selection(#[from] selection::Error),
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
    let identity_refs = identities.iter().map(as_identity);
    let mut reader = decryptor.decrypt(identity_refs)?;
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
    let entry_key = entry.to_string();
    let age_hash = lockfile::compute_hash(&age_data);
    let plain_hash = lockfile::compute_hash(&plain_data);
    lock.entries.insert(
        entry_key,
        lockfile::EntryHashes {
            age_hash,
            plain_hash,
        },
    );
    let name = entry.to_string();
    let result = EntryResult::Decrypted(name);
    Ok(result)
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
        let name = entry.to_string();
        let result = EntryResult::NotEncrypted(name);
        return Ok(result);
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
        None => {
            let name = entry.to_string();
            let result = EntryResult::NoLockEntry(name);
            return Ok(result);
        }
    };

    let plain_data = read_file(&plain_path)?;
    let age_data = read_file(&encrypted_path)?;
    let current_plain_hash = lockfile::compute_hash(&plain_data);
    let current_age_hash = lockfile::compute_hash(&age_data);
    let plain_changed = current_plain_hash != lock_entry.plain_hash;
    let age_changed = current_age_hash != lock_entry.age_hash;

    match (plain_changed, age_changed) {
        (false, false) => {
            let name = entry.to_string();
            let result = EntryResult::Unchanged(name);
            Ok(result)
        }
        (false, true) => {
            decrypt_and_update_lock(entry, &encrypted_path, &plain_path, identities, lock)
        }
        (true, false | true) if force => {
            decrypt_and_update_lock(entry, &encrypted_path, &plain_path, identities, lock)
        }
        (true, false) => {
            let name = entry.to_string();
            let result = EntryResult::PlainChanged(name);
            Ok(result)
        }
        (true, true) => {
            let name = entry.to_string();
            let result = EntryResult::BothChanged(name);
            Ok(result)
        }
    }
}

pub fn decrypt(repo: &Repo, force: bool, path: Option<&Path>) -> Result<Vec<EntryResult>, Error> {
    let cfg = config::read_operational(&repo.manifest)?;
    let entries = selection::select(&repo.root, &cfg.entries, path, true)?;
    let identity_ref = cfg.identity.as_deref();
    let identity_path = crate::core::repo::resolve_identity(identity_ref)?;
    let identities = identity::load_identities(&identity_path)?;
    let mut lock = lockfile::read(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in entries {
        let result = process_entry(entry, repo, &identities, &mut lock, force)?;
        results.push(result);
    }

    lockfile::write(&repo.lockfile, &lock)?;
    Ok(results)
}
