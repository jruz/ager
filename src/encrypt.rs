use std::fs;
use std::io::Read as _;
use std::io::Write as _;
use std::path::Path;

use crate::identity;
use crate::manifest;
use crate::repo::Repo;

pub enum EntryResult {
    Encrypted(String),
    Skipped(String),
    Unchanged(String),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Decrypt(#[from] age::DecryptError),

    #[error(transparent)]
    Encrypt(#[from] age::EncryptError),

    #[error(transparent)]
    Identity(#[from] identity::Error),

    #[error(transparent)]
    Io(#[from] std::io::Error),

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
    let encrypted = fs::read(encrypted_path)?;
    let decryptor = age::Decryptor::new(&*encrypted)?;
    let mut reader = decryptor.decrypt(identities.iter().map(as_identity))?;
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf)?;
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
    let plaintext = fs::read(plain_path)?;
    let decrypted = decrypt_to_bytes(encrypted_path, identities)?;
    Ok(plaintext == decrypted)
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
    let identity_path = crate::repo::resolve_identity()?;
    let identities = identity::load_identities(&identity_path)?;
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
        if is_unchanged(&plain_path, &encrypted_path, &identities)? {
            results.push(EntryResult::Unchanged(entry.clone()));
            continue;
        }

        encrypt_file(&plain_path, &encrypted_path, &recipients)?;
        results.push(EntryResult::Encrypted(entry.clone()));
    }

    Ok(results)
}
