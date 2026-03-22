use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::config;
use crate::identity;
use crate::lockfile;
use crate::repo::Repo;

pub enum EntryResult {
    AgeChangedExternally(String),
    BothChanged(String),
    Encrypted(String),
    NoLockEntry(String),
    PlainNotFound(String),
    Unchanged(String),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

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

fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

fn encrypt_file(
    plain_path: &Path,
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
) -> Result<(), Error> {
    let plaintext = read_file(plain_path)?;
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

fn encrypt_and_update_lock(
    entry: &str,
    plain_path: &Path,
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
    lock: &mut lockfile::Lockfile,
) -> Result<EntryResult, Error> {
    encrypt_file(plain_path, encrypted_path, recipients)?;
    let plain_data = read_file(plain_path)?;
    let age_data = read_file(encrypted_path)?;
    lock.entries.insert(
        entry.to_string(),
        lockfile::EntryHashes {
            plain_hash: lockfile::compute_hash(&plain_data),
            age_hash: lockfile::compute_hash(&age_data),
        },
    );
    Ok(EntryResult::Encrypted(entry.to_string()))
}

fn process_entry(
    entry: &str,
    repo: &Repo,
    recipients: &[age::x25519::Recipient],
    lock: &mut lockfile::Lockfile,
    force: bool,
) -> Result<EntryResult, Error> {
    let plain_path = repo.root.join(entry);
    if !plain_path.exists() {
        return Ok(EntryResult::PlainNotFound(entry.to_string()));
    }

    let encrypted_path = repo.root.join(format!("{entry}.age"));
    if !encrypted_path.exists() {
        return encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock);
    }

    let lock_entry = match lock.entries.get(entry) {
        Some(hashes) => hashes.clone(),
        None if force => {
            return encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock);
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
        (true, false) => {
            encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock)
        }
        (false, true) => Ok(EntryResult::AgeChangedExternally(entry.to_string())),
        (true, true) if force => {
            encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock)
        }
        (true, true) => Ok(EntryResult::BothChanged(entry.to_string())),
    }
}

pub fn encrypt(repo: &Repo, force: bool) -> Result<Vec<EntryResult>, Error> {
    let cfg = config::read_config(&repo.manifest)?;
    let identity_path = crate::repo::resolve_identity(cfg.identity.as_deref())?;
    let identities = identity::load_identities(&identity_path)?;
    let recipients: Vec<age::x25519::Recipient> =
        identities.iter().map(identity::recipient).collect();
    let mut lock = lockfile::read_lockfile(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in &cfg.entries {
        results.push(process_entry(entry, repo, &recipients, &mut lock, force)?);
    }

    lockfile::write_lockfile(&repo.lockfile, &lock)?;
    Ok(results)
}
