use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use crate::config;
use crate::repo;
use crate::repo::Repo;

const PRE_COMMIT_HOOK: &str = "#!/bin/sh
ager encrypt && ager status
";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error(transparent)]
    Repo(#[from] repo::Error),
}

fn check_identity() -> Result<String, Error> {
    let path = repo::resolve_identity()?;
    Ok(format!(
        "  \u{2713} valid encryption key: {}",
        path.display()
    ))
}

fn create_manifest(repo: &Repo) -> Result<String, Error> {
    if repo.manifest.exists() {
        return Ok("  \u{2713} ager.yaml (already exists)".to_string());
    }
    let config = config::Config {
        identity: None,
        entries: Vec::new(),
    };
    config::write_config(&repo.manifest, &config)?;
    Ok("  \u{2713} ager.yaml".to_string())
}

fn create_pre_commit_hook(repo: &Repo) -> Result<String, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("pre-commit");
    if hook_path.exists() {
        return Ok("  \u{2713} pre-commit hook (already exists)".to_string());
    }
    fs::create_dir_all(&hooks_dir).map_err(|source| Error::Io {
        path: hooks_dir.display().to_string(),
        source,
    })?;
    fs::write(&hook_path, PRE_COMMIT_HOOK).map_err(|source| Error::Io {
        path: hook_path.display().to_string(),
        source,
    })?;
    fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o755)).map_err(|source| {
        Error::Io {
            path: hook_path.display().to_string(),
            source,
        }
    })?;
    Ok("  \u{2713} pre-commit hook".to_string())
}

pub fn init(repo: &Repo) -> Result<String, Error> {
    let lines = [
        check_identity()?,
        create_manifest(repo)?,
        create_pre_commit_hook(repo)?,
    ];
    Ok(lines.join("\n"))
}
