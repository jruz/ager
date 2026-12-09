use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::core::config;
use crate::core::encrypt;
use crate::core::repo;
use crate::core::selection;
use crate::libs::gitignore;
use crate::libs::identity;
use crate::libs::lockfile;

pub struct Report {
    pub entry: String,
    pub legacy_keys: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: encrypted file already exists; move it aside before adding the original file")]
    Collision(String),

    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Encrypt(#[from] encrypt::Error),

    #[error(transparent)]
    Gitignore(#[from] gitignore::Error),

    #[error(transparent)]
    Identity(#[from] identity::Error),

    #[error("{path}: {source}")]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },

    #[error(transparent)]
    Lockfile(#[from] lockfile::Error),

    #[error("ager.yaml not found; run ager init first")]
    MissingManifest(#[source] std::io::Error),

    #[error("{0}: not a regular file; choose a file, not a folder")]
    NotFile(String),

    #[error(
        "could not finish adding the file: {source}\nYour original file is unchanged, but some changes may have been saved.\nFix the error above. If the file is listed in ager.yaml, delete only its newly created .age file and run ager encrypt for that file. Otherwise, retry ager add."
    )]
    Partial { source: Box<Self> },

    #[error(transparent)]
    Repo(#[from] repo::Error),

    #[error(transparent)]
    Selection(#[from] selection::Error),
}

fn io_result<T>(result: Result<T, std::io::Error>, path: &Path) -> Result<T, Error> {
    match result {
        Ok(value) => Ok(value),
        Err(source) => {
            let path = path.to_path_buf();
            let error = Error::Io { path, source };
            Err(error)
        }
    }
}

fn require_manifest(path: &Path) -> Result<(), Error> {
    match fs::metadata(path) {
        Ok(_) => Ok(()),
        Err(source) => {
            let error = if source.kind() == std::io::ErrorKind::NotFound {
                Error::MissingManifest(source)
            } else {
                let path = path.to_path_buf();
                Error::Io { path, source }
            };
            Err(error)
        }
    }
}

fn require_absent(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            let name = path.display().to_string();
            let error = Error::Collision(name);
            Err(error)
        }
        Err(source) => {
            if source.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                let path = path.to_path_buf();
                let error = Error::Io { path, source };
                Err(error)
            }
        }
    }
}

fn persist(
    repo: &repo::Repo,
    cfg: &config::Config,
    lock: &lockfile::Lockfile,
    entry: &str,
    ciphertext: &[u8],
) -> Result<(), Error> {
    let ignored = gitignore::ensure_gitignored(&repo.gitignore, entry);
    io_result(ignored, &repo.gitignore)?;
    gitignore::ensure_lock_ignored(&repo.root)?;
    config::write(&repo.manifest, cfg)?;
    let encrypted_name = format!("{entry}.age");
    let encrypted_path = repo.root.join(encrypted_name);
    let opened = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&encrypted_path);
    let mut file = io_result(opened, &encrypted_path)?;
    let written = file.write_all(ciphertext);
    io_result(written, &encrypted_path)?;
    lockfile::write(&repo.lockfile, lock)?;
    Ok(())
}

pub fn add(repo: &repo::Repo, path: &Path) -> Result<Report, Error> {
    require_manifest(&repo.manifest)?;
    let mut cfg = config::read_operational(&repo.manifest)?;
    let entry = selection::unmonitored(&repo.root, &cfg.entries, path)?;
    let registered = entry.clone();
    cfg.entries.push(registered);
    config::validate_entries(&cfg)?;
    let plain_path = repo.root.join(&entry);
    let metadata_result = fs::metadata(&plain_path);
    let metadata = io_result(metadata_result, &plain_path)?;
    if !metadata.is_file() {
        let error = Error::NotFile(entry);
        return Err(error);
    }
    let encrypted_name = format!("{entry}.age");
    let encrypted_path = repo.root.join(encrypted_name);
    require_absent(&encrypted_path)?;
    let plain_result = fs::read(&plain_path);
    let plaintext = io_result(plain_result, &plain_path)?;
    let mut lock = lockfile::read(&repo.lockfile)?;
    let configured_identity = cfg.identity.as_deref();
    let identity_path = repo::resolve_identity(configured_identity)?;
    let identities = identity::load_identities(&identity_path)?;
    let recipients = identity::recipients(&identities)?;
    let ciphertext = encrypt::bytes(&plaintext, &encrypted_path, &recipients.keys)?;
    let hashes = lockfile::EntryHashes {
        age_hash: lockfile::compute_hash(&ciphertext),
        plain_hash: lockfile::compute_hash(&plaintext),
    };
    let key = entry.clone();
    lock.entries.insert(key, hashes);
    if let Err(source) = persist(repo, &cfg, &lock, &entry, &ciphertext) {
        let source = Box::new(source);
        return Err(Error::Partial { source });
    }
    Ok(Report {
        entry,
        legacy_keys: recipients.legacy,
    })
}
