use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EntryHashes {
    pub age_hash: String,
    pub plain_hash: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Lockfile {
    pub entries: BTreeMap<String, EntryHashes>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error("{path}: {source}")]
    Yaml {
        path: String,
        source: serde_yaml::Error,
    },
}

pub fn compute_hash(data: &[u8]) -> String {
    use std::fmt::Write as _;

    let hash = sha2::Sha256::digest(data);
    let digest = hash.iter();
    let initial = String::new();
    digest.fold(initial, |mut acc, byte| {
        let _infallible = write!(acc, "{byte:02x}");
        acc
    })
}

pub fn hashes(plaintext: &[u8], ciphertext: &[u8]) -> EntryHashes {
    EntryHashes {
        age_hash: compute_hash(ciphertext),
        plain_hash: compute_hash(plaintext),
    }
}

pub fn read(path: &Path) -> Result<Lockfile, Error> {
    if !path.exists() {
        let empty = Lockfile::default();
        return Ok(empty);
    }
    let content = fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    serde_yaml::from_str(&content).map_err(|source| Error::Yaml {
        path: path.display().to_string(),
        source,
    })
}

pub fn write(path: &Path, lockfile: &Lockfile) -> Result<(), Error> {
    let content = serde_yaml::to_string(lockfile).map_err(|source| Error::Yaml {
        path: path.display().to_string(),
        source,
    })?;
    fs::write(path, content).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::{EntryHashes, Lockfile, compute_hash, hashes, read, write};

    #[test]
    fn compute_hash_is_deterministic() {
        let hash1 = compute_hash(b"hello world");
        let hash2 = compute_hash(b"hello world");
        assert_eq!(hash1, hash2);
        assert_eq!(hash1.len(), 64);
    }

    #[test]
    fn compute_hash_differs_for_different_data() {
        let hash1 = compute_hash(b"hello");
        let hash2 = compute_hash(b"world");
        assert_ne!(hash1, hash2);
    }

    #[test]
    fn hashes_preserve_both_input_buffers() {
        let saved = hashes(b"plaintext", b"ciphertext");
        assert_eq!(saved.plain_hash, compute_hash(b"plaintext"));
        assert_eq!(saved.age_hash, compute_hash(b"ciphertext"));
    }

    #[test]
    fn read_missing_lockfile_returns_empty() {
        let path = std::path::Path::new("/nonexistent/ager-lock.yaml");
        let lockfile = read(path).expect("read");
        assert!(lockfile.entries.is_empty());
    }

    #[test]
    fn write_and_read_roundtrip() {
        let file = tempfile::NamedTempFile::new().expect("tempfile");
        let mut lockfile = Lockfile::default();
        let age_hash = compute_hash(b"age data");
        let plain_hash = compute_hash(b"plain data");
        let hashes = EntryHashes {
            age_hash,
            plain_hash,
        };
        let key = "secret.txt".to_string();
        lockfile.entries.insert(key, hashes);
        let path = file.path();
        write(path, &lockfile).expect("write");
        let loaded = read(path).expect("read");
        assert_eq!(
            loaded.entries.get("secret.txt"),
            lockfile.entries.get("secret.txt")
        );
    }
}
