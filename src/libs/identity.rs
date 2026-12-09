use std::io;
use std::io::BufRead as _;
use std::path::Path;

pub enum Identity {
    Legacy(age::x25519::Identity),
    PostQuantum(age::pq::Identity),
}

pub struct Recipients {
    pub keys: Vec<age::pq::Recipient>,
    pub legacy: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error(
        "no post-quantum identity found; generate a key with age-keygen -pq -o NEW_KEY_FILE and configure its path in ager.yaml; keep legacy keys for decryption"
    )]
    NoPostQuantumIdentity,

    #[error(
        "invalid age identity: {0}; use an AGE-SECRET-KEY-PQ-1 key for encryption or an AGE-SECRET-KEY-1 key for legacy decryption"
    )]
    Parse(&'static str),
}

fn parse(line: &str) -> Result<Identity, Error> {
    let parsed = if line.starts_with("AGE-SECRET-KEY-PQ-1") {
        let identity = match line.parse::<age::pq::Identity>() {
            Ok(identity) => identity,
            Err(source) => {
                let error = Error::Parse(source);
                return Err(error);
            }
        };
        Identity::PostQuantum(identity)
    } else {
        let identity = match line.parse::<age::x25519::Identity>() {
            Ok(identity) => identity,
            Err(source) => {
                let error = Error::Parse(source);
                return Err(error);
            }
        };
        Identity::Legacy(identity)
    };
    Ok(parsed)
}

pub fn load_identities(path: &Path) -> Result<Vec<Identity>, Error> {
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
            let parsed = parse(trimmed);
            Some(parsed)
        })
        .collect()
}

pub fn recipients(identities: &[Identity]) -> Result<Recipients, Error> {
    let recipients: Vec<_> = identities
        .iter()
        .filter_map(|identity| match identity {
            Identity::PostQuantum(identity) => {
                let recipient = identity.to_public();
                Some(recipient)
            }
            Identity::Legacy(_) => None,
        })
        .collect();
    if recipients.is_empty() {
        return Err(Error::NoPostQuantumIdentity);
    }
    let legacy = identities
        .iter()
        .any(|identity| matches!(identity, Identity::Legacy(_)));
    Ok(Recipients {
        keys: recipients,
        legacy,
    })
}

pub fn as_identity(identity: &Identity) -> &dyn age::Identity {
    match identity {
        Identity::Legacy(identity) => identity,
        Identity::PostQuantum(identity) => identity,
    }
}
