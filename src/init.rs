use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use crate::config;
use crate::repo;
use crate::repo::Repo;

const PRE_COMMIT_HOOK: &str = "#!/bin/sh
ager status
";

const POST_MERGE_HOOK: &str = "#!/bin/sh
ager status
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

fn resolve_identity(project_identity: Option<&str>) -> Result<std::path::PathBuf, Error> {
    let path = repo::resolve_identity(project_identity)?;
    Ok(repo::canonicalize(&path)?)
}

fn create_manifest(repo: &Repo, identity_path: &std::path::Path) -> Result<String, Error> {
    if repo.manifest.exists() {
        return Ok("  \u{2713} ager.yaml (already exists)".to_string());
    }
    let display_path = repo::collapse_tilde(identity_path)?;
    let config = config::Config {
        identity: Some(display_path),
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

fn create_post_merge_hook(repo: &Repo) -> Result<String, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("post-merge");
    if hook_path.exists() {
        return Ok("  \u{2713} post-merge hook (already exists)".to_string());
    }
    fs::create_dir_all(&hooks_dir).map_err(|source| Error::Io {
        path: hooks_dir.display().to_string(),
        source,
    })?;
    fs::write(&hook_path, POST_MERGE_HOOK).map_err(|source| Error::Io {
        path: hook_path.display().to_string(),
        source,
    })?;
    fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o755)).map_err(|source| {
        Error::Io {
            path: hook_path.display().to_string(),
            source,
        }
    })?;
    Ok("  \u{2713} post-merge hook".to_string())
}

fn read_project_identity(repo: &Repo) -> Result<Option<String>, Error> {
    if !repo.manifest.exists() {
        return Ok(None);
    }
    let cfg = config::read_config(&repo.manifest)?;
    Ok(cfg.identity)
}

pub fn init(repo: &Repo) -> Result<String, Error> {
    let project_identity = read_project_identity(repo)?;
    let identity_path = resolve_identity(project_identity.as_deref())?;
    let lines = [
        format!(
            "  \u{2713} valid encryption key: {}",
            identity_path.display()
        ),
        create_manifest(repo, &identity_path)?,
        create_pre_commit_hook(repo)?,
        create_post_merge_hook(repo)?,
    ];
    Ok(lines.join("\n"))
}
