use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::gitignore;
use crate::identity;
use crate::manifest;
use crate::repo::Repo;

pub enum EntryResult {
    Encrypted(String),
    Gitignored(String),
    Skipped(String),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Encrypt(#[from] age::EncryptError),

    #[error(transparent)]
    Identity(#[from] identity::Error),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

fn as_recipient(recipient: &age::x25519::Recipient) -> &dyn age::Recipient {
    recipient
}

fn encrypt_file(
    plain_path: &Path,
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
) -> Result<(), Error> {
    let plaintext = fs::read(plain_path)?;
    let encryptor = age::Encryptor::with_recipients(recipients.iter().map(as_recipient))?;
    let mut buf = Vec::new();
    let mut writer = encryptor.wrap_output(&mut buf)?;
    writer.write_all(&plaintext)?;
    writer.finish()?;
    fs::write(encrypted_path, &buf)?;
    Ok(())
}

pub fn encrypt(repo: &Repo) -> Result<Vec<EntryResult>, Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;
    let identities = identity::load_identities(&repo.identity)?;
    let recipients: Vec<age::x25519::Recipient> =
        identities.iter().map(identity::recipient).collect();
    let mut results = Vec::new();

    for entry in &entries {
        let plain_path = repo.root.join(entry);
        if !plain_path.exists() {
            results.push(EntryResult::Skipped(entry.clone()));
            continue;
        }

        let encrypted_path = repo.root.join(format!("{entry}.age"));
        encrypt_file(&plain_path, &encrypted_path, &recipients)?;
        results.push(EntryResult::Encrypted(entry.clone()));

        if gitignore::ensure_gitignored(&repo.gitignore, entry)? {
            results.push(EntryResult::Gitignored(entry.clone()));
        }
    }

    Ok(results)
}
