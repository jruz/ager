use std::fs;
use std::io::Read as _;
use std::path::Path;

use crate::error;
use crate::identity;
use crate::manifest;
use crate::repo::Repo;

fn as_identity(identity: &age::x25519::Identity) -> &dyn age::Identity {
    identity
}

fn decrypt_file(
    encrypted_path: &Path,
    plain_path: &Path,
    identities: &[age::x25519::Identity],
) -> Result<(), error::Error> {
    let encrypted = fs::read(encrypted_path)?;
    let decryptor =
        age::Decryptor::new(&*encrypted).map_err(|err| error::Error::Decrypt(err.to_string()))?;
    let mut reader = decryptor
        .decrypt(identities.iter().map(as_identity))
        .map_err(|err| error::Error::Decrypt(err.to_string()))?;
    let mut decrypted = Vec::new();
    reader.read_to_end(&mut decrypted)?;
    fs::write(plain_path, &decrypted)?;
    Ok(())
}

pub fn decrypt(repo: &Repo) -> Result<Vec<String>, error::Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;
    let identities = identity::load_identities(&repo.identity)?;
    let mut messages = Vec::new();

    for entry in &entries {
        let encrypted_path = repo.root.join(format!("{entry}.age"));
        if !encrypted_path.exists() {
            messages.push(format!("skip: {entry}"));
            continue;
        }

        let plain_path = repo.root.join(entry);
        decrypt_file(&encrypted_path, &plain_path, &identities)?;
        messages.push(format!("decrypted: {entry}"));
    }

    Ok(messages)
}
