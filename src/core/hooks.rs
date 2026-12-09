use std::process;

use crate::core::config;
use crate::core::repo;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error("could not compare pulled files: {0}")]
    Git(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub fn changed_count(repo: &repo::Repo) -> Result<usize, Error> {
    let config = config::read_operational(&repo.manifest)?;
    let output = process::Command::new("git")
        .args([
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            "ORIG_HEAD",
            "HEAD",
            "--",
        ])
        .current_dir(&repo.root)
        .output()?;
    if !output.status.success() {
        let stderr = &output.stderr;
        let message = String::from_utf8_lossy(stderr).trim().to_string();
        let error = Error::Git(message);
        return Err(error);
    }
    let changed = output.stdout.split(|byte| *byte == 0);
    let count = config
        .entries
        .iter()
        .filter(|entry| {
            let entry = entry.trim_start_matches("./");
            let encrypted = format!("{entry}.age");
            changed.clone().any(|path| path == encrypted.as_bytes())
        })
        .count();
    Ok(count)
}
