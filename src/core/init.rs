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

fn create_manifest(repo: &Repo, identity_path: &std::path::Path) -> Result<String, Error> {
    if repo.manifest.exists() {
        let msg = "  \u{2713} ager.yaml (already exists)".to_string();
        return Ok(msg);
    }
    let display_path = repo::collapse_tilde(identity_path)?;
    let config = config::Config {
        identity: Some(display_path),
        entries: Vec::new(),
    };
    config::write(&repo.manifest, &config)?;
    let msg = "  \u{2713} ager.yaml".to_string();
    Ok(msg)
}

fn create_pre_commit_hook(repo: &Repo) -> Result<String, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("pre-commit");
    if hook_path.exists() {
        let msg = "  \u{2713} pre-commit hook (already exists)".to_string();
        return Ok(msg);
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
    let msg = "  \u{2713} pre-commit hook".to_string();
    Ok(msg)
}

fn create_post_merge_hook(repo: &Repo) -> Result<String, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("post-merge");
    if hook_path.exists() {
        let msg = "  \u{2713} post-merge hook (already exists)".to_string();
        return Ok(msg);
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
    let msg = "  \u{2713} post-merge hook".to_string();
    Ok(msg)
}

fn create_post_rewrite_hook(repo: &Repo) -> Result<String, Error> {
    let hooks_dir = repo.root.join(".git/hooks");
    let hook_path = hooks_dir.join("post-rewrite");
    if hook_path.exists() {
        let msg = "  \u{2713} post-rewrite hook (already exists)".to_string();
        return Ok(msg);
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
    let msg = "  \u{2713} post-rewrite hook".to_string();
    Ok(msg)
}

fn read_project_identity(repo: &Repo) -> Result<Option<String>, Error> {
    if !repo.manifest.exists() {
        return Ok(None);
    }
    let cfg = config::read(&repo.manifest)?;
    Ok(cfg.identity)
}

fn protect_lock(repo: &Repo) -> Result<String, Error> {
    gitignore::ensure_lock_ignored(&repo.root)?;
    let message = "  \u{2713} ager-lock.yaml ignored (local state only)".to_string();
    Ok(message)
}

pub fn init(repo: &Repo) -> Result<String, Error> {
    let project_identity = read_project_identity(repo)?;
    let identity_ref = project_identity.as_deref();
    let identity_path = resolve_identity(identity_ref)?;
    let lines = [
        format!(
            "  \u{2713} valid encryption key: {}",
            identity_path.display()
        ),
        create_manifest(repo, &identity_path)?,
        create_pre_commit_hook(repo)?,
        create_post_merge_hook(repo)?,
        create_post_rewrite_hook(repo)?,
        protect_lock(repo)?,
    ];
    let result = lines.join("\n");
    Ok(result)
}
