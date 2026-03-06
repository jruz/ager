use std::fs;

use crate::error;
use crate::repo::Repo;

pub fn init(repo: &Repo) -> Result<String, error::Error> {
    if repo.manifest.exists() {
        return Err(error::Error::Init(format!(
            "{} already exists",
            repo.manifest.display()
        )));
    }

    fs::write(&repo.manifest, "")?;

    Ok(format!("created: {}", repo.manifest.display()))
}
