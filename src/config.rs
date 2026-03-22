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

fn config_to_mapping(config: &Config) -> serde_yaml::Mapping {
    let mut map = serde_yaml::Mapping::new();
    if let Some(identity) = &config.identity {
        map.insert(
            Value::String("identity".to_string()),
            Value::String(identity.clone()),
        );
    }
    let entries: Vec<Value> = config
        .entries
        .iter()
        .map(|entry| Value::String(entry.clone()))
        .collect();
    map.insert(
        Value::String("entries".to_string()),
        Value::Sequence(entries),
    );
    map
}

pub fn write_config(path: &Path, config: &Config) -> Result<(), Error> {
    let mapping = config_to_mapping(config);
    let content =
        serde_yaml::to_string(&Value::Mapping(mapping)).map_err(|source| Error::Yaml {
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
    use std::io::Write as _;
    use std::path::Path;

    use super::{read_config, write_config};

    #[test]
    fn reads_entries_from_yaml() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "entries:").expect("write");
        writeln!(file, "  - secrets/key.txt").expect("write");
        writeln!(file, "  - config.yaml").expect("write");

        let config = read_config(file.path()).expect("read_config");
        assert_eq!(config.entries, vec!["secrets/key.txt", "config.yaml"]);
        assert!(config.identity.is_none());
    }

    #[test]
    fn reads_identity_from_yaml() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "identity: /path/to/key.txt").expect("write");
        writeln!(file, "entries:").expect("write");
        writeln!(file, "  - secret.txt").expect("write");

        let config = read_config(file.path()).expect("read_config");
        assert_eq!(config.identity.as_deref(), Some("/path/to/key.txt"));
        assert_eq!(config.entries, vec!["secret.txt"]);
    }

    #[test]
    fn reads_empty_config() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "entries: []").expect("write");

        let config = read_config(file.path()).expect("read_config");
        assert!(config.entries.is_empty());
        assert!(config.identity.is_none());
    }

    #[test]
    fn returns_error_for_missing_file() {
        let result = read_config(Path::new("/nonexistent/ager.yaml"));
        result.expect_err("expected error for missing file");
    }

    #[test]
    fn write_and_read_roundtrip() {
        let file = tempfile::NamedTempFile::new().expect("tempfile");
        let config = super::Config {
            identity: Some("/path/to/key.txt".to_string()),
            entries: vec!["a.txt".to_string(), "b.txt".to_string()],
        };
        write_config(file.path(), &config).expect("write_config");
        let loaded = read_config(file.path()).expect("read_config");
        assert_eq!(loaded.identity.as_deref(), Some("/path/to/key.txt"));
        assert_eq!(loaded.entries, vec!["a.txt", "b.txt"]);
    }
}
