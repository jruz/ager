use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::core::repo::Repo;
use crate::core::selection;
use crate::core::{config, entry, snapshot};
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
    pub ignored_entries: Vec<String>,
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

    #[error(transparent)]
    Snapshot(#[from] snapshot::Error),
}

fn protect_encrypted_entries(repo: &Repo, results: &[EntryResult]) -> Result<Vec<String>, Error> {
    let mut ignored_entries = Vec::new();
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
                let name = entry.clone();
                ignored_entries.push(name);
            }
            gitignore::ensure_lock_ignored(&repo.root)?;
        }
    }
    Ok(ignored_entries)
}

fn as_recipient(recipient: &age::pq::Recipient) -> &dyn age::Recipient {
    recipient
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

fn encrypt_and_update_lock(
    name: &str,
    plaintext: &[u8],
    encrypted_path: &Path,
    recipients: &[age::pq::Recipient],
    lock: &mut lockfile::Lockfile,
) -> Result<EntryResult, Error> {
    let ciphertext = bytes(plaintext, encrypted_path, recipients)?;
    match fs::write(encrypted_path, &ciphertext) {
        Ok(()) => {}
        Err(source) => {
            let path = encrypted_path.display().to_string();
            return Err(Error::Io { path, source });
        }
    }
    let hashes = lockfile::hashes(plaintext, &ciphertext);
    let key = name.to_string();
    lock.entries.insert(key, hashes);
    let name = name.to_string();
    let result = EntryResult::Encrypted(name);
    Ok(result)
}

fn process_entry(
    name: &str,
    repo: &Repo,
    recipients: &[age::pq::Recipient],
    lock: &mut lockfile::Lockfile,
    force: bool,
    reencrypt: bool,
) -> Result<EntryResult, Error> {
    let plain_path = repo.root.join(name);
    let encrypted_name = format!("{name}.age");
    let encrypted_path = repo.root.join(encrypted_name);
    let saved = lock.entries.get(name);
    let loaded = snapshot::load(&plain_path, &encrypted_path, saved)?;
    let decision = entry::decide_encrypt(loaded.state, force, reencrypt);
    let result_name = name.to_string();
    let result = match decision {
        entry::EncryptDecision::Encrypt => {
            let plaintext = snapshot::read(&plain_path, loaded.plaintext)?;
            return encrypt_and_update_lock(name, &plaintext, &encrypted_path, recipients, lock);
        }
        entry::EncryptDecision::BothChanged => EntryResult::BothChanged(result_name),
        entry::EncryptDecision::CiphertextChanged => EntryResult::AgeChangedExternally(result_name),
        entry::EncryptDecision::MissingPlaintext => EntryResult::PlainNotFound(result_name),
        entry::EncryptDecision::Unchanged => EntryResult::Unchanged(result_name),
        entry::EncryptDecision::Unrecorded => EntryResult::NoLockEntry(result_name),
    };
    Ok(result)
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
    let ignored_entries = protect_encrypted_entries(repo, &results)?;
    Ok(Report {
        ignored_entries,
        results,
        legacy_keys: recipients.legacy,
    })
}
