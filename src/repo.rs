use std::env;
use std::path::{Path, PathBuf};
use std::process;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Git(String),

    #[error("HOME not set: {0}")]
    HomeNotSet(#[from] std::env::VarError),

    #[error(
        "no age identity file found (create $XDG_CONFIG_HOME/sops/age/keys.txt or ~/.config/sops/age/keys.txt or ~/.config/age/keys.txt)"
    )]
    IdentityNotFound,

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error(transparent)]
    StripPrefix(#[from] std::path::StripPrefixError),
}

pub struct Repo {
    pub gitignore: PathBuf,
    pub lockfile: PathBuf,
    pub manifest: PathBuf,
    pub root: PathBuf,
}

fn config_dir() -> Result<PathBuf, Error> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        return canonicalize(&PathBuf::from(xdg));
    }
    let home = env::var("HOME")?;
    Ok(PathBuf::from(home).join(".config"))
}

fn from_default_paths() -> Result<PathBuf, Error> {
    let config = config_dir()?;

    let candidates = [
        config.join("sops/age/keys.txt"),
        config.join("age/keys.txt"),
    ];

    candidates
        .into_iter()
        .find(|path| path.exists())
        .ok_or(Error::IdentityNotFound)
}

pub fn canonicalize(path: &Path) -> Result<PathBuf, Error> {
    path.canonicalize().map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

pub fn collapse_tilde(path: &Path) -> Result<String, Error> {
    let home_raw = PathBuf::from(env::var("HOME")?);
    let home = home_raw.canonicalize().map_err(|source| Error::Io {
        path: home_raw.display().to_string(),
        source,
    })?;
    if !path.starts_with(&home) {
        return Ok(path.display().to_string());
    }
    let rest = path.strip_prefix(&home)?;
    Ok(format!("~/{}", rest.display()))
}

fn expand_tilde(path_str: &str) -> Result<PathBuf, Error> {
    if let Some(rest) = path_str.strip_prefix("~/") {
        let home = env::var("HOME")?;
        return Ok(PathBuf::from(home).join(rest));
    }
    Ok(PathBuf::from(path_str))
}

pub fn resolve_identity(project_identity: Option<&str>) -> Result<PathBuf, Error> {
    if let Some(path_str) = project_identity {
        let path = expand_tilde(path_str)?;
        if !path.exists() {
            return Err(Error::Io {
                path: path.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "identity file not found (from ager.yaml)",
                ),
            });
        }
        return Ok(path);
    }
    from_default_paths()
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
    let lockfile = root.join("ager-lock.yaml");
    let manifest = root.join("ager.yaml");

    Ok(Repo {
        gitignore,
        lockfile,
        manifest,
        root,
    })
}
