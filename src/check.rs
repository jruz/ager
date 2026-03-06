use std::fs;

use crate::gitignore;
use crate::manifest;
use crate::repo::Repo;

pub enum CheckFailure {
    InvalidAgeData(String),
    MissingAgeFile,
    NotGitignored,
}

pub struct EntryCheck {
    pub entry: String,
    pub failures: Vec<CheckFailure>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

fn check_entry(repo: &Repo, entry: &str) -> Result<Vec<CheckFailure>, Error> {
    let mut failures = Vec::new();
    let encrypted_path = repo.root.join(format!("{entry}.age"));

    if encrypted_path.exists() {
        let data = fs::read(&encrypted_path)?;
        if let Err(err) = age::Decryptor::new(&*data) {
            failures.push(CheckFailure::InvalidAgeData(err.to_string()));
        }
    } else {
        failures.push(CheckFailure::MissingAgeFile);
    }

    if !gitignore::is_gitignored(&repo.gitignore, entry)? {
        failures.push(CheckFailure::NotGitignored);
    }

    Ok(failures)
}

pub fn check(repo: &Repo) -> Result<Vec<EntryCheck>, Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;

    let results = entries
        .into_iter()
        .map(|entry| {
            let failures = check_entry(repo, &entry)?;
            Ok(EntryCheck { entry, failures })
        })
        .collect::<Result<Vec<_>, Error>>()?;

    Ok(results)
}
