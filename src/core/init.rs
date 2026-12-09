use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use crate::core::config;
use crate::core::repo;
use crate::core::repo::Repo;
use crate::libs::gitignore;

const PRE_COMMIT_HOOK: &str = "#!/bin/sh
ager pre-commit
";

const POST_MERGE_HOOK: &str = "#!/bin/sh
ager hook-status
";

const POST_REWRITE_HOOK: &str = "#!/bin/sh
if [ \"$1\" = rebase ]; then
    ager hook-status
fi
";

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Outcome {
    AlreadyExists,
    Created,
}

#[derive(Debug)]
pub struct Report {
    pub identity: std::path::PathBuf,
    pub manifest: Outcome,
    pub post_merge_hook: Outcome,
    pub post_rewrite_hook: Outcome,
    pub pre_commit_hook: Outcome,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] config::Error),

    #[error(transparent)]
    Gitignore(#[from] gitignore::Error),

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
    let canonical = repo::canonicalize(&path)?;
    Ok(canonical)
}

fn create_manifest(repo: &Repo, identity_path: &std::path::Path) -> Result<Outcome, Error> {
    if repo.manifest.exists() {
        return Ok(Outcome::AlreadyExists);
    }
    let display_path = repo::collapse_tilde(identity_path)?;
    let config = config::Config {
        identity: Some(display_path),
        entries: Vec::new(),
    };
    config::write(&repo.manifest, &config)?;
    Ok(Outcome::Created)
}

fn create_pre_commit_hook(repo: &Repo) -> Result<Outcome, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("pre-commit");
    if hook_path.exists() {
        return Ok(Outcome::AlreadyExists);
    }
    let dir_display = hooks_dir.display().to_string();
    fs::create_dir_all(&hooks_dir).map_err(|source| Error::Io {
        path: dir_display,
        source,
    })?;
    let write_display = hook_path.display().to_string();
    fs::write(&hook_path, PRE_COMMIT_HOOK).map_err(|source| Error::Io {
        path: write_display,
        source,
    })?;
    let perms_display = hook_path.display().to_string();
    let perms = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&hook_path, perms).map_err(|source| Error::Io {
        path: perms_display,
        source,
    })?;
    Ok(Outcome::Created)
}

fn create_post_merge_hook(repo: &Repo) -> Result<Outcome, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("post-merge");
    if hook_path.exists() {
        return Ok(Outcome::AlreadyExists);
    }
    let dir_display = hooks_dir.display().to_string();
    fs::create_dir_all(&hooks_dir).map_err(|source| Error::Io {
        path: dir_display,
        source,
    })?;
    let write_display = hook_path.display().to_string();
    fs::write(&hook_path, POST_MERGE_HOOK).map_err(|source| Error::Io {
        path: write_display,
        source,
    })?;
    let perms_display = hook_path.display().to_string();
    let perms = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&hook_path, perms).map_err(|source| Error::Io {
        path: perms_display,
        source,
    })?;
    Ok(Outcome::Created)
}

fn create_post_rewrite_hook(repo: &Repo) -> Result<Outcome, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("post-rewrite");
    if hook_path.exists() {
        return Ok(Outcome::AlreadyExists);
    }
    let dir_display = hooks_dir.display().to_string();
    fs::create_dir_all(&hooks_dir).map_err(|source| Error::Io {
        path: dir_display,
        source,
    })?;
    let write_display = hook_path.display().to_string();
    fs::write(&hook_path, POST_REWRITE_HOOK).map_err(|source| Error::Io {
        path: write_display,
        source,
    })?;
    let perms_display = hook_path.display().to_string();
    let perms = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&hook_path, perms).map_err(|source| Error::Io {
        path: perms_display,
        source,
    })?;
    Ok(Outcome::Created)
}

fn read_project_identity(repo: &Repo) -> Result<Option<String>, Error> {
    if !repo.manifest.exists() {
        return Ok(None);
    }
    let cfg = config::read(&repo.manifest)?;
    Ok(cfg.identity)
}

pub fn init(repo: &Repo) -> Result<Report, Error> {
    let project_identity = read_project_identity(repo)?;
    let identity_ref = project_identity.as_deref();
    let identity = resolve_identity(identity_ref)?;
    let manifest = create_manifest(repo, &identity)?;
    let pre_commit_hook = create_pre_commit_hook(repo)?;
    let post_merge_hook = create_post_merge_hook(repo)?;
    let post_rewrite_hook = create_post_rewrite_hook(repo)?;
    gitignore::ensure_lock_ignored(&repo.root)?;
    let report = Report {
        identity,
        manifest,
        post_merge_hook,
        post_rewrite_hook,
        pre_commit_hook,
    };
    Ok(report)
}
