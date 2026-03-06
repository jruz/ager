use std::path::PathBuf;
use std::process;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Git(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub struct Repo {
    pub gitignore: PathBuf,
    pub identity: PathBuf,
    pub manifest: PathBuf,
    pub root: PathBuf,
}

pub fn discover() -> Result<Repo, Error> {
    let output = process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Git(stderr.trim().to_string()));
    }

    let root = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let manifest = root.join(".ager");
    let gitignore = root.join(".gitignore");
    let identity = root.join(".age-identity");

    Ok(Repo {
        gitignore,
        identity,
        manifest,
        root,
    })
}
