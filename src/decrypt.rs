use std::fs;
use std::io::Read as _;
use std::path::Path;

use crate::config;
use crate::identity;
use crate::lockfile;
use crate::repo::Repo;

pub enum EntryResult {
    Decrypted(String),
    Skipped(String),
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

fn decrypt_file(
    encrypted_path: &Path,
    plain_path: &Path,
    identities: &[age::x25519::Identity],
) -> Result<(), Error> {
    let encrypted = fs::read(encrypted_path).map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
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

pub fn decrypt(repo: &Repo) -> Result<Vec<EntryResult>, Error> {
    let cfg = config::read_config(&repo.manifest)?;
    let entries = cfg.entries;
    let identity_path = crate::repo::resolve_identity(cfg.identity.as_deref())?;
    let identities = identity::load_identities(&identity_path)?;
    let mut lock = lockfile::read_lockfile(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in &entries {
        let encrypted_path = repo.root.join(format!("{entry}.age"));
        if !encrypted_path.exists() {
            results.push(EntryResult::Skipped(entry.clone()));
            continue;
        }

        let plain_path = repo.root.join(entry);
        decrypt_file(&encrypted_path, &plain_path, &identities)?;

        let plaintext = fs::read(&plain_path).map_err(|source| Error::Io {
            path: plain_path.display().to_string(),
            source,
        })?;
        let age_data = fs::read(&encrypted_path).map_err(|source| Error::Io {
            path: encrypted_path.display().to_string(),
            source,
        })?;
        lock.entries.insert(
            entry.clone(),
            lockfile::EntryHashes {
                plain_hash: lockfile::compute_hash(&plaintext),
                age_hash: lockfile::compute_hash(&age_data),
            },
        );

        results.push(EntryResult::Decrypted(entry.clone()));
    }

    lockfile::write_lockfile(&repo.lockfile, &lock)?;
    Ok(results)
}
