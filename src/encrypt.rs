use std::fs;
use std::io::Read as _;
use std::io::Write as _;
use std::path::Path;

use crate::config;
use crate::identity;
use crate::lockfile;
use crate::repo::Repo;

pub enum EntryResult {
    Encrypted(String),
    Skipped(String),
    Unchanged(String),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Decrypt(#[from] age::DecryptError),

    #[error(transparent)]
    Encrypt(#[from] age::EncryptError),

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

fn as_recipient(recipient: &age::x25519::Recipient) -> &dyn age::Recipient {
    recipient
}

fn as_identity(identity: &age::x25519::Identity) -> &dyn age::Identity {
    identity
}

fn decrypt_to_bytes(
    encrypted_path: &Path,
    identities: &[age::x25519::Identity],
) -> Result<Vec<u8>, Error> {
    let encrypted = fs::read(encrypted_path).map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    let decryptor = age::Decryptor::new(&*encrypted)?;
    let mut reader = decryptor.decrypt(identities.iter().map(as_identity))?;
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    Ok(buf)
}

fn is_unchanged(
    plain_path: &Path,
    encrypted_path: &Path,
    identities: &[age::x25519::Identity],
) -> Result<bool, Error> {
    if !encrypted_path.exists() {
        return Ok(false);
    }
    let plaintext = fs::read(plain_path).map_err(|source| Error::Io {
        path: plain_path.display().to_string(),
        source,
    })?;
    let decrypted = decrypt_to_bytes(encrypted_path, identities)?;
    Ok(plaintext == decrypted)
}

fn encrypt_file(
    plain_path: &Path,
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
) -> Result<(), Error> {
    let plaintext = fs::read(plain_path).map_err(|source| Error::Io {
        path: plain_path.display().to_string(),
        source,
    })?;
    let encryptor = age::Encryptor::with_recipients(recipients.iter().map(as_recipient))?;
    let mut buf = Vec::new();
    let mut writer = encryptor
        .wrap_output(&mut buf)
        .map_err(|source| Error::Io {
            path: encrypted_path.display().to_string(),
            source,
        })?;
    writer.write_all(&plaintext).map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    writer.finish().map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    fs::write(encrypted_path, &buf).map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    Ok(())
}

pub fn encrypt(repo: &Repo) -> Result<Vec<EntryResult>, Error> {
    let cfg = config::read_config(&repo.manifest)?;
    let entries = cfg.entries;
    let identity_path = crate::repo::resolve_identity(cfg.identity.as_deref())?;
    let identities = identity::load_identities(&identity_path)?;
    let recipients: Vec<age::x25519::Recipient> =
        identities.iter().map(identity::recipient).collect();
    let mut lock = lockfile::read_lockfile(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in &entries {
        let plain_path = repo.root.join(entry);
        if !plain_path.exists() {
            results.push(EntryResult::Skipped(entry.clone()));
            continue;
        }

        let encrypted_path = repo.root.join(format!("{entry}.age"));
        if is_unchanged(&plain_path, &encrypted_path, &identities)? {
            results.push(EntryResult::Unchanged(entry.clone()));
        } else {
            encrypt_file(&plain_path, &encrypted_path, &recipients)?;
            results.push(EntryResult::Encrypted(entry.clone()));
        }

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
    }

    lockfile::write_lockfile(&repo.lockfile, &lock)?;
    Ok(results)
}
