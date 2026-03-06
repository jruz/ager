use std::io::{BufRead as _, BufReader};
use std::path::Path;

use crate::error;

pub fn load_identities(path: &Path) -> Result<Vec<age::x25519::Identity>, error::Error> {
    let file = std::fs::File::open(path)?;
    let reader = BufReader::new(file);

    reader
        .lines()
        .filter_map(|line| {
            let line = match line {
                Ok(text) => text,
                Err(err) => return Some(Err(error::Error::Io(err))),
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            Some(
                trimmed
                    .parse::<age::x25519::Identity>()
                    .map_err(|err| error::Error::Identity(err.to_string())),
            )
        })
        .collect()
}

pub fn recipient(identity: &age::x25519::Identity) -> age::x25519::Recipient {
    identity.to_public()
}
