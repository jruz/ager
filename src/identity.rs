use std::io;
use std::io::BufRead as _;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Parse(&'static str),
}

pub fn load_identities(path: &Path) -> Result<Vec<age::x25519::Identity>, Error> {
    let file = std::fs::File::open(path)?;
    let reader = io::BufReader::new(file);

    reader
        .lines()
        .filter_map(|line| {
            let line = match line {
                Ok(text) => text,
                Err(err) => return Some(Err(Error::Io(err))),
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            Some(
                trimmed
                    .parse::<age::x25519::Identity>()
                    .map_err(Error::Parse),
            )
        })
        .collect()
}

pub fn recipient(identity: &age::x25519::Identity) -> age::x25519::Recipient {
    identity.to_public()
}
