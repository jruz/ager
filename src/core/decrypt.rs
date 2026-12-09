use std::fs;
use std::io::Read as _;
use std::path::Path;

use crate::core::repo::Repo;
use crate::core::selection;
use crate::core::{config, entry, snapshot};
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

    #[error(transparent)]
    Snapshot(#[from] snapshot::Error),
}

fn bytes(
    ciphertext: &[u8],
    encrypted_path: &Path,
    identities: &[identity::Identity],
) -> Result<Vec<u8>, Error> {
    let decryptor = age::Decryptor::new(ciphertext)?;
    let identity_refs = identities.iter().map(identity::as_identity);
    let mut reader = decryptor.decrypt(identity_refs)?;
    let mut plaintext = Vec::new();
    match reader.read_to_end(&mut plaintext) {
        Ok(_) => Ok(plaintext),
        Err(source) => {
            let path = encrypted_path.display().to_string();
            Err(Error::Io { path, source })
        }
    }
}

fn decrypt_and_update_lock(
    name: &str,
    ciphertext: &[u8],
    encrypted_path: &Path,
    plain_path: &Path,
    identities: &[identity::Identity],
    lock: &mut lockfile::Lockfile,
) -> Result<EntryResult, Error> {
    let plaintext = bytes(ciphertext, encrypted_path, identities)?;
    match fs::write(plain_path, &plaintext) {
        Ok(()) => {}
        Err(source) => {
            let path = plain_path.display().to_string();
            return Err(Error::Io { path, source });
        }
    }
    let hashes = lockfile::hashes(&plaintext, ciphertext);
    let key = name.to_string();
    lock.entries.insert(key, hashes);
    let name = name.to_string();
    let result = EntryResult::Decrypted(name);
    Ok(result)
}

fn process_entry(
    name: &str,
    repo: &Repo,
    identities: &[identity::Identity],
    lock: &mut lockfile::Lockfile,
    force: bool,
) -> Result<EntryResult, Error> {
    let plain_path = repo.root.join(name);
    let encrypted_name = format!("{name}.age");
    let encrypted_path = repo.root.join(encrypted_name);
    let saved = lock.entries.get(name);
    let loaded = snapshot::load(&plain_path, &encrypted_path, saved)?;
    let decision = entry::decide_decrypt(loaded.state, force);
    let result_name = name.to_string();
    let result = match decision {
        entry::DecryptDecision::Decrypt => {
            let ciphertext = snapshot::read(&encrypted_path, loaded.ciphertext)?;
            return decrypt_and_update_lock(
                name,
                &ciphertext,
                &encrypted_path,
                &plain_path,
                identities,
                lock,
            );
        }
        entry::DecryptDecision::BothChanged => EntryResult::BothChanged(result_name),
        entry::DecryptDecision::MissingCiphertext => EntryResult::NotEncrypted(result_name),
        entry::DecryptDecision::PlaintextChanged => EntryResult::PlainChanged(result_name),
        entry::DecryptDecision::Unchanged => EntryResult::Unchanged(result_name),
        entry::DecryptDecision::Unrecorded => EntryResult::NoLockEntry(result_name),
    };
    Ok(result)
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
