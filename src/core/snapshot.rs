use std::fs;
use std::path::Path;

use crate::core::entry;
use crate::libs::lockfile;

pub struct Snapshot {
    pub ciphertext: Option<Vec<u8>>,
    pub plaintext: Option<Vec<u8>>,
    pub state: entry::State,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
}

fn io_result<T>(result: Result<T, std::io::Error>, path: &Path) -> Result<T, Error> {
    match result {
        Ok(value) => Ok(value),
        Err(source) => {
            let path = path.to_path_buf();
            Err(Error::Io { path, source })
        }
    }
}

pub fn read(path: &Path, cached: Option<Vec<u8>>) -> Result<Vec<u8>, Error> {
    if let Some(bytes) = cached {
        return Ok(bytes);
    }
    let result = fs::read(path);
    io_result(result, path)
}

pub fn load(
    plain_path: &Path,
    encrypted_path: &Path,
    saved: Option<&lockfile::EntryHashes>,
) -> Result<Snapshot, Error> {
    let plain_result = plain_path.try_exists();
    let plaintext_exists = io_result(plain_result, plain_path)?;
    let encrypted_result = encrypted_path.try_exists();
    let ciphertext_exists = io_result(encrypted_result, encrypted_path)?;
    let state = entry::presence(plaintext_exists, ciphertext_exists);
    if let (entry::State::Pair(_), Some(saved)) = (state, saved) {
        let plaintext = read(plain_path, None)?;
        let ciphertext = read(encrypted_path, None)?;
        let changes = entry::changes(&plaintext, &ciphertext, saved);
        return Ok(Snapshot {
            state: entry::State::Pair(changes),
            plaintext: Some(plaintext),
            ciphertext: Some(ciphertext),
        });
    }
    Ok(Snapshot {
        state,
        plaintext: None,
        ciphertext: None,
    })
}

#[cfg(test)]
mod tests {
    use crate::core::{entry, snapshot};
    use crate::libs::lockfile;

    #[test]
    fn load_classifies_and_caches_the_exact_buffers() {
        let root = tempfile::tempdir().expect("tempdir");
        let plain_path = root.path().join("file");
        let encrypted_path = root.path().join("file.age");
        std::fs::write(&plain_path, b"plain").expect("plaintext");
        std::fs::write(&encrypted_path, b"cipher").expect("ciphertext");
        let saved = lockfile::EntryHashes {
            plain_hash: lockfile::compute_hash(b"plain"),
            age_hash: lockfile::compute_hash(b"cipher"),
        };
        let baseline = Some(&saved);
        let loaded = snapshot::load(&plain_path, &encrypted_path, baseline).expect("load");
        assert_eq!(loaded.state, entry::State::Pair(entry::Changes::Unchanged));
        std::fs::write(&plain_path, b"changed plain").expect("plaintext");
        std::fs::write(&encrypted_path, b"changed cipher").expect("ciphertext");
        assert_eq!(
            snapshot::read(&plain_path, loaded.plaintext).expect("cached plaintext"),
            b"plain"
        );
        assert_eq!(
            snapshot::read(&encrypted_path, loaded.ciphertext).expect("cached ciphertext"),
            b"cipher"
        );
    }

    #[test]
    fn load_does_not_read_contents_without_a_baseline() {
        let root = tempfile::tempdir().expect("tempdir");
        let plain_path = root.path().join("file");
        let encrypted_path = root.path().join("file.age");
        std::fs::create_dir_all(&plain_path).expect("plaintext directory");
        std::fs::create_dir_all(&encrypted_path).expect("ciphertext directory");
        let loaded = snapshot::load(&plain_path, &encrypted_path, None).expect("load");
        assert_eq!(loaded.state, entry::State::Pair(entry::Changes::Unrecorded));
        assert_eq!(loaded.plaintext, None);
        assert_eq!(loaded.ciphertext, None);
    }

    #[test]
    fn load_distinguishes_absence_from_read_failure() {
        let root = tempfile::tempdir().expect("tempdir");
        let plain_path = root.path().join("file");
        let encrypted_path = root.path().join("file.age");
        let loaded = snapshot::load(&plain_path, &encrypted_path, None).expect("load");
        assert_eq!(loaded.state, entry::State::Missing);
        std::fs::create_dir_all(&plain_path).expect("plaintext directory");
        std::fs::write(&encrypted_path, b"cipher").expect("ciphertext");
        let saved = lockfile::EntryHashes {
            plain_hash: lockfile::compute_hash(b"plain"),
            age_hash: lockfile::compute_hash(b"cipher"),
        };
        let baseline = Some(&saved);
        let result = snapshot::load(&plain_path, &encrypted_path, baseline);
        assert!(matches!(result, Err(snapshot::Error::Io { path, .. }) if path == plain_path));
    }
}
