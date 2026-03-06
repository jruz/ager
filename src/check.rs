use std::fs;

use crate::error;
use crate::gitignore;
use crate::manifest;
use crate::repo::Repo;

fn check_entry(repo: &Repo, entry: &str) -> Result<Vec<String>, error::Error> {
    let mut failures = Vec::new();
    let encrypted_path = repo.root.join(format!("{entry}.age"));

    if encrypted_path.exists() {
        let data = fs::read(&encrypted_path)?;
        if age::Decryptor::new(&*data).is_err() {
            failures.push("invalid .age data".to_string());
        }
    } else {
        failures.push("no .age file".to_string());
    }

    if !gitignore::is_gitignored(&repo.gitignore, entry)? {
        failures.push("not gitignored".to_string());
    }

    Ok(failures)
}

pub fn check(repo: &Repo) -> Result<Vec<String>, error::Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;
    let mut messages = Vec::new();
    let mut all_passed = true;

    for entry in &entries {
        let failures = check_entry(repo, entry)?;
        if failures.is_empty() {
            messages.push(format!("OK: {entry}"));
        } else {
            all_passed = false;
            messages.push(format!("FAIL: {entry} ({})", failures.join(", ")));
        }
    }

    if all_passed {
        Ok(messages)
    } else {
        Err(error::Error::CheckFailed(messages.join("\n")))
    }
}
