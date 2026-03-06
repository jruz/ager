use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::error;
use crate::gitignore;
use crate::identity;
use crate::manifest;
use crate::repo::Repo;

fn as_recipient(recipient: &age::x25519::Recipient) -> &dyn age::Recipient {
    recipient
}

fn encrypt_file(
    plain_path: &Path,
    encrypted_path: &Path,
    recipients: &[age::x25519::Recipient],
) -> Result<(), error::Error> {
    let plaintext = fs::read(plain_path)?;
    let encryptor = age::Encryptor::with_recipients(recipients.iter().map(as_recipient))
        .map_err(|err| error::Error::Encrypt(err.to_string()))?;
    let mut buf = Vec::new();
    let mut writer = encryptor.wrap_output(&mut buf)?;
    writer.write_all(&plaintext)?;
    writer.finish()?;
    fs::write(encrypted_path, &buf)?;
    Ok(())
}

pub fn encrypt(repo: &Repo) -> Result<Vec<String>, error::Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;
    let identities = identity::load_identities(&repo.identity)?;
    let recipients: Vec<age::x25519::Recipient> =
        identities.iter().map(identity::recipient).collect();
    let mut messages = Vec::new();

    for entry in &entries {
        let plain_path = repo.root.join(entry);
        if !plain_path.exists() {
            messages.push(format!("skip: {entry}"));
            continue;
        }

        let encrypted_path = repo.root.join(format!("{entry}.age"));
        encrypt_file(&plain_path, &encrypted_path, &recipients)?;
        messages.push(format!("encrypted: {entry}"));

        if gitignore::ensure_gitignored(&repo.gitignore, entry)? {
            messages.push(format!("gitignore: {entry}"));
        }
    }

    Ok(messages)
}
