use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::config;
use crate::identity;
use crate::lockfile;
use crate::repo::Repo;
use crate::selection;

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

    #[error(transparent)]
    Selection(#[from] selection::Error),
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

pub fn encrypt_bytes(
    plaintext: &[u8],
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
) -> Result<Vec<u8>, Error> {
    let mapped = recipients.iter().map(as_recipient);
    let encryptor = age::Encryptor::with_recipients(mapped)?;
    let mut buf = Vec::new();
    let mut writer = encryptor
        .wrap_output(&mut buf)
        .map_err(|source| Error::Io {
            path: encrypted_path.display().to_string(),
            source,
        })?;
    writer.write_all(plaintext).map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    writer.finish().map_err(|source| Error::Io {
        path: encrypted_path.display().to_string(),
        source,
    })?;
    Ok(buf)
}

fn encrypt_file(
    plain_path: &Path,
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
) -> Result<(), Error> {
    let plaintext = read_file(plain_path)?;
    let buf = encrypt_bytes(&plaintext, encrypted_path, recipients)?;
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
    let result = EntryResult::Encrypted(name);
    Ok(result)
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
        let name = entry.to_string();
        let result = EntryResult::PlainNotFound(name);
        return Ok(result);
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
        (true, false) => {
            encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock)
        }
        (false, true) => {
            let name = entry.to_string();
            let result = EntryResult::AgeChangedExternally(name);
            Ok(result)
        }
        (true, true) if force => {
            encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock)
        }
        (true, true) => {
            let name = entry.to_string();
            let result = EntryResult::BothChanged(name);
            Ok(result)
        }
    }
}

pub fn encrypt(repo: &Repo, force: bool, path: Option<&Path>) -> Result<Vec<EntryResult>, Error> {
    let cfg = config::read_operational_config(&repo.manifest)?;
    let entries = selection::select(&repo.root, &cfg.entries, path, false)?;
    let identity_opt = cfg.identity.as_deref();
    let identity_path = crate::repo::resolve_identity(identity_opt)?;
    let identities = identity::load_identities(&identity_path)?;
    let recipients: Vec<age::x25519::Recipient> =
        identities.iter().map(identity::recipient).collect();
    let mut lock = lockfile::read_lockfile(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in entries {
        let result = process_entry(entry, repo, &recipients, &mut lock, force)?;
        results.push(result);
    }

    lockfile::write_lockfile(&repo.lockfile, &lock)?;
    Ok(results)
}
