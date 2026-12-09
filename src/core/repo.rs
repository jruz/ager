use std::path::{Path, PathBuf};
use std::process;

use crate::utils::env as app_env;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Git(String),

    #[error("HOME not set: {0}")]
    HomeNotSet(#[from] crate::utils::env::Error),

    #[error(
        "no age identity file found (create $XDG_CONFIG_HOME/sops/age/keys.txt or ~/.config/sops/age/keys.txt or ~/.config/age/keys.txt)"
    )]
    IdentityNotFound,

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error("{0} is a relative path; use ~/... or $HOME/... for home-relative identity paths")]
    RelativeHomePath(String),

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
    if let Some(xdg) = app_env::xdg_config_home() {
        let path = PathBuf::from(xdg);
        return canonicalize(&path);
    }
    let home = app_env::home_path()?;
    let config = home.join(".config");
    Ok(config)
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
    let home_raw = app_env::home_path()?;
    let display = home_raw.display().to_string();
    let home = home_raw.canonicalize().map_err(|source| Error::Io {
        path: display,
        source,
    })?;
    if !path.starts_with(&home) {
        let path_display = path.display().to_string();
        return Ok(path_display);
    }
    let rest = path.strip_prefix(&home)?;
    Ok(format!("~/{}", rest.display()))
}

fn expand_home(path_str: &str) -> Result<PathBuf, Error> {
    if let Some(rest) = path_str.strip_prefix("~/") {
        let home = app_env::home_path()?;
        let expanded = home.join(rest);
        return Ok(expanded);
    }
    if let Some(rest) = path_str.strip_prefix("$HOME/") {
        let home = app_env::home_path()?;
        let expanded = home.join(rest);
        return Ok(expanded);
    }
    if path_str.starts_with("home/") {
        let path = path_str.to_string();
        let error = Error::RelativeHomePath(path);
        return Err(error);
    }
    let path = PathBuf::from(path_str);
    Ok(path)
}

pub fn resolve_identity(project_identity: Option<&str>) -> Result<PathBuf, Error> {
    if let Some(path_str) = project_identity {
        let path = expand_home(path_str)?;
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
        let trimmed = stderr.trim().to_string();
        let err = Error::Git(trimmed);
        return Err(err);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    let root = PathBuf::from(trimmed);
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
