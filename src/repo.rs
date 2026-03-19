use std::env;
use std::path::PathBuf;
use std::process;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Git(String),

    #[error("HOME not set: {0}")]
    HomeNotSet(#[from] std::env::VarError),

    #[error(
        "no age identity file found (set SOPS_AGE_KEY_FILE or AGE_KEY_FILE, or create ~/.config/sops/age/keys.txt or ~/.config/age/keys.txt)"
    )]
    IdentityNotFound,

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

pub struct Repo {
    pub gitignore: PathBuf,
    pub manifest: PathBuf,
    pub root: PathBuf,
}

fn from_env_vars() -> Option<PathBuf> {
    env::var_os("SOPS_AGE_KEY_FILE")
        .or_else(|| env::var_os("AGE_KEY_FILE"))
        .map(PathBuf::from)
}

fn from_default_paths() -> Result<PathBuf, Error> {
    let home = env::var("HOME")?;
    let config = PathBuf::from(&home).join(".config");

    let sops_default = config.join("sops/age/keys.txt");
    if sops_default.exists() {
        return Ok(sops_default);
    }

    let age_default = config.join("age/keys.txt");
    if age_default.exists() {
        return Ok(age_default);
    }

    Err(Error::IdentityNotFound)
}

pub fn resolve_identity() -> Result<PathBuf, Error> {
    match from_env_vars() {
        Some(path) => Ok(path),
        None => from_default_paths(),
    }
}

pub fn discover() -> Result<Repo, Error> {
    let output = process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|source| Error::Io {
            path: "git".to_string(),
            source,
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Git(stderr.trim().to_string()));
    }

    let root = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let gitignore = root.join(".gitignore");
    let manifest = root.join("ager.yaml");

    Ok(Repo {
        gitignore,
        manifest,
        root,
    })
}
