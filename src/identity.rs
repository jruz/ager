use std::io;
use std::io::BufRead as _;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error("{0}")]
    Parse(&'static str),
}

pub fn load_identities(path: &Path) -> Result<Vec<age::x25519::Identity>, Error> {
    let file = std::fs::File::open(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    let reader = io::BufReader::new(file);
    let path_str = path.display().to_string();

    reader
        .lines()
        .filter_map(|line| {
            let line = match line {
                Ok(text) => text,
                Err(source) => {
                    let err = Err(Error::Io {
                        path: path_str.clone(),
                        source,
                    });
                    return Some(err);
                }
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            let parsed = trimmed
                .parse::<age::x25519::Identity>()
                .map_err(Error::Parse);
            Some(parsed)
        })
        .collect()
}

pub fn recipient(identity: &age::x25519::Identity) -> age::x25519::Recipient {
    identity.to_public()
}
