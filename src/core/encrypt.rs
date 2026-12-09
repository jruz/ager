use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::core::config;
use crate::core::repo::Repo;
use crate::core::selection;
use crate::libs::gitignore;
use crate::libs::identity;
use crate::libs::lockfile;

pub enum EntryResult {
    AgeChangedExternally(String),
    BothChanged(String),
    Encrypted(String),
    NoLockEntry(String),
    PlainNotFound(String),
    Unchanged(String),
}

pub struct Report {
    pub legacy_keys: bool,
    pub results: Vec<EntryResult>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Encrypt(#[from] age::EncryptError),

    #[error(transparent)]
    Gitignore(#[from] gitignore::Error),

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

pub fn protect_files(repo: &Repo, results: &[EntryResult]) -> Result<Vec<String>, Error> {
    let mut messages = Vec::new();
    for result in results {
        if let EntryResult::Encrypted(entry) = result {
            let added = match gitignore::ensure_gitignored(&repo.gitignore, entry) {
                Ok(added) => added,
                Err(source) => {
                    let path = repo.gitignore.display().to_string();
                    return Err(Error::Io { path, source });
                }
            };
            if added {
                messages.push(format!("gitignore: {entry}"));
            }
            gitignore::ensure_lock_ignored(&repo.root)?;
        }
    }
    Ok(messages)
}

fn as_recipient(recipient: &age::pq::Recipient) -> &dyn age::Recipient {
    recipient
}

fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

pub fn bytes(
    plaintext: &[u8],
    encrypted_path: &Path,
    recipients: &[age::pq::Recipient],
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
    recipients: &[age::pq::Recipient],
) -> Result<(), Error> {
    let plaintext = read_file(plain_path)?;
    let buf = bytes(&plaintext, encrypted_path, recipients)?;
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
    recipients: &[age::pq::Recipient],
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
    recipients: &[age::pq::Recipient],
    lock: &mut lockfile::Lockfile,
    force: bool,
    reencrypt: bool,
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
        (false, false) if reencrypt => {
            encrypt_and_update_lock(entry, &plain_path, &encrypted_path, recipients, lock)
        }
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

pub fn encrypt(
    repo: &Repo,
    force: bool,
    reencrypt: bool,
    path: Option<&Path>,
) -> Result<Report, Error> {
    let cfg = config::read_operational(&repo.manifest)?;
    let entries = selection::select(&repo.root, &cfg.entries, path, false)?;
    let identity_opt = cfg.identity.as_deref();
    let identity_path = crate::core::repo::resolve_identity(identity_opt)?;
    let identities = identity::load_identities(&identity_path)?;
    let recipients = identity::recipients(&identities)?;
    let mut lock = lockfile::read(&repo.lockfile)?;
    let mut results = Vec::new();

    for entry in entries {
        let result = process_entry(entry, repo, &recipients.keys, &mut lock, force, reencrypt)?;
        results.push(result);
    }

    lockfile::write(&repo.lockfile, &lock)?;
    Ok(Report {
        results,
        legacy_keys: recipients.legacy,
    })
}
