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

    let digest = sha2::Sha256::digest(data);
    digest.iter().fold(String::new(), |mut acc, byte| {
        let _infallible = write!(acc, "{byte:02x}");
        acc
    })
}

pub fn read_lockfile(path: &Path) -> Result<Lockfile, Error> {
    if !path.exists() {
        return Ok(Lockfile::default());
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

pub fn write_lockfile(path: &Path, lockfile: &Lockfile) -> Result<(), Error> {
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
    use super::{EntryHashes, Lockfile, compute_hash, read_lockfile, write_lockfile};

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
    fn read_missing_lockfile_returns_empty() {
        let lockfile =
            read_lockfile(std::path::Path::new("/nonexistent/ager-lock.yaml")).expect("read");
        assert!(lockfile.entries.is_empty());
    }

    #[test]
    fn write_and_read_roundtrip() {
        let file = tempfile::NamedTempFile::new().expect("tempfile");
        let mut lockfile = Lockfile::default();
        let hashes = EntryHashes {
            plain_hash: compute_hash(b"plain data"),
            age_hash: compute_hash(b"age data"),
        };
        lockfile.entries.insert("secret.txt".to_string(), hashes);
        write_lockfile(file.path(), &lockfile).expect("write");
        let loaded = read_lockfile(file.path()).expect("read");
        assert_eq!(
            loaded.entries.get("secret.txt"),
            lockfile.entries.get("secret.txt")
        );
    }
}
