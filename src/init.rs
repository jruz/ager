use std::fs;
use std::path::PathBuf;

use crate::repo::Repo;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} already exists")]
    AlreadyExists(PathBuf),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub fn init(repo: &Repo) -> Result<String, Error> {
    if repo.manifest.exists() {
        return Err(Error::AlreadyExists(repo.manifest.clone()));
    }

    fs::write(&repo.manifest, "")?;

    Ok(format!("created: {}", repo.manifest.display()))
}
