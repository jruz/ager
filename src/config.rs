use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_yaml::Value;

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub entries: Vec<String>,
    #[serde(default)]
    pub identity: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: files ending in .age cannot be added; choose the original file instead")]
    EncryptedEntry(String),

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

pub fn read_config(path: &Path) -> Result<Config, Error> {
    let content = fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    serde_yaml::from_str(&content).map_err(|source| Error::Yaml {
        path: path.display().to_string(),
        source,
    })
}

pub fn read_operational_config(path: &Path) -> Result<Config, Error> {
    let config = read_config(path)?;
    validate_entries(&config)?;
    Ok(config)
}

pub fn validate_entries(config: &Config) -> Result<(), Error> {
    for entry in &config.entries {
        if Path::new(entry)
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().ends_with(b".age"))
        {
            let entry = entry.clone();
            let error = Error::EncryptedEntry(entry);
            return Err(error);
        }
    }
    Ok(())
}

fn config_to_mapping(config: &Config) -> serde_yaml::Mapping {
    let mut map = serde_yaml::Mapping::new();
    if let Some(identity) = &config.identity {
        let key = "identity".to_string();
        let val = identity.clone();
        let identity_key = Value::String(key);
        let identity_val = Value::String(val);
        map.insert(identity_key, identity_val);
    }
    let entries: Vec<Value> = config
        .entries
        .iter()
        .map(|entry| {
            let val = entry.clone();
            Value::String(val)
        })
        .collect();
    let key = "entries".to_string();
    let entries_key = Value::String(key);
    let entries_val = Value::Sequence(entries);
    map.insert(entries_key, entries_val);
    map
}

pub fn write_config(path: &Path, config: &Config) -> Result<(), Error> {
    let mapping = config_to_mapping(config);
    let value = Value::Mapping(mapping);
    let path_str = path.display().to_string();
    let content = serde_yaml::to_string(&value).map_err(|source| Error::Yaml {
        path: path_str.clone(),
        source,
    })?;
    fs::write(path, content).map_err(|source| Error::Io {
        path: path_str,
        source,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::path::Path;

    use super::{read_config, write_config};

    #[test]
    fn parsing_allows_legacy_entries_for_cleanup() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "entries: [legacy.age]").expect("write");
        let path = file.path();
        let config = read_config(path).expect("parse legacy entry");
        assert_eq!(config.entries, vec!["legacy.age"]);
        super::read_operational_config(path).expect_err("reject legacy entry");
    }

    #[test]
    fn operational_validation_rejects_age_filenames() {
        for entry in ["key.age", "nested/key.age", "./key.age/", ".age"] {
            let config = super::Config {
                entries: vec![entry.to_string()],
                identity: None,
            };
            let error = super::validate_entries(&config).expect_err("reject age source");
            assert!(matches!(error, super::Error::EncryptedEntry(_)));
        }
    }

    #[test]
    fn operational_validation_accepts_plaintext_entries() {
        let config = super::Config {
            entries: vec!["key.txt".to_string(), "nested.age/key".to_string()],
            identity: None,
        };
        super::validate_entries(&config).expect("valid plaintext entries");
    }

    #[test]
    fn reads_entries_from_yaml() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "entries:").expect("write");
        writeln!(file, "  - secrets/key.txt").expect("write");
        writeln!(file, "  - config.yaml").expect("write");

        let path = file.path().to_path_buf();
        let config = read_config(&path).expect("read_config");
        assert_eq!(config.entries, vec!["secrets/key.txt", "config.yaml"]);
        assert!(config.identity.is_none());
    }

    #[test]
    fn reads_identity_from_yaml() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "identity: /path/to/key.txt").expect("write");
        writeln!(file, "entries:").expect("write");
        writeln!(file, "  - secret.txt").expect("write");

        let path = file.path().to_path_buf();
        let config = read_config(&path).expect("read_config");
        assert_eq!(config.identity.as_deref(), Some("/path/to/key.txt"));
        assert_eq!(config.entries, vec!["secret.txt"]);
    }

    #[test]
    fn reads_empty_config() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "entries: []").expect("write");

        let path = file.path().to_path_buf();
        let config = read_config(&path).expect("read_config");
        assert_eq!(config.entries, Vec::<String>::new());
        assert!(config.identity.is_none());
    }

    #[test]
    fn returns_error_for_missing_file() {
        let path = Path::new("/nonexistent/ager.yaml");
        let result = read_config(path);
        result.expect_err("expected error for missing file");
    }

    #[test]
    fn write_and_read_roundtrip() {
        let file = tempfile::NamedTempFile::new().expect("tempfile");
        let identity = "/path/to/key.txt".to_string();
        let entry_a = "a.txt".to_string();
        let entry_b = "b.txt".to_string();
        let config = super::Config {
            identity: Some(identity),
            entries: vec![entry_a, entry_b],
        };
        let path = file.path().to_path_buf();
        write_config(&path, &config).expect("write_config");
        let loaded = read_config(&path).expect("read_config");
        assert_eq!(loaded.identity.as_deref(), Some("/path/to/key.txt"));
        assert_eq!(loaded.entries, vec!["a.txt", "b.txt"]);
    }
}
