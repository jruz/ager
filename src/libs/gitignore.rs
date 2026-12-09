use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("git {operation} failed: {stderr}")]
    Git { operation: String, stderr: String },

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(
        "{path}: could not protect ager-lock.yaml: {source}; earlier writes may remain. Fix .gitignore and run ager init"
    )]
    Protection {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
}

fn read_content(path: &Path) -> Result<String, std::io::Error> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(content),
        Err(source) => {
            if source.kind() == std::io::ErrorKind::NotFound {
                let empty = String::new();
                Ok(empty)
            } else {
                Err(source)
            }
        }
    }
}

pub fn ensure_gitignored(gitignore: &Path, entry: &str) -> Result<bool, std::io::Error> {
    let entry = entry.trim_start_matches("./");
    let content = read_content(gitignore)?;
    if content.lines().any(|line| line == entry) {
        return Ok(false);
    }
    append_rule(gitignore, &content, entry)?;
    Ok(true)
}

fn append_rule(gitignore: &Path, content: &str, entry: &str) -> Result<(), std::io::Error> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(gitignore)?;
    if !content.is_empty() && !content.ends_with('\n') {
        writeln!(file)?;
    }
    writeln!(file, "{entry}")?;
    Ok(())
}

fn git_match(repo_root: &Path, args: &[&str]) -> Result<bool, Error> {
    let output = process::Command::new("git")
        .args(args)
        .current_dir(repo_root)
        .output()?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        Some(_) | None => {
            let operation = args.join(" ");
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(Error::Git { operation, stderr })
        }
    }
}

pub fn is_ignored_by_git(repo_root: &Path, entry: &str) -> Result<bool, Error> {
    git_match(repo_root, &["check-ignore", "--quiet", "--", entry])
}

pub fn is_tracked_by_git(repo_root: &Path, entry: &str) -> Result<bool, Error> {
    git_match(repo_root, &["ls-files", "--error-unmatch", "--", entry])
}

pub fn is_lock_ignored(repo_root: &Path) -> Result<bool, Error> {
    git_match(
        repo_root,
        &[
            "check-ignore",
            "--quiet",
            "--no-index",
            "--",
            "ager-lock.yaml",
        ],
    )
}

pub fn ensure_lock_ignored(repo_root: &Path) -> Result<(), Error> {
    if !is_lock_ignored(repo_root)? {
        let gitignore = repo_root.join(".gitignore");
        if let Err(source) = append_lock_rule(&gitignore) {
            return Err(Error::Protection {
                path: gitignore,
                source,
            });
        }
    }
    Ok(())
}

fn append_lock_rule(gitignore: &Path) -> Result<(), std::io::Error> {
    let content = read_content(gitignore)?;
    append_rule(gitignore, &content, "/ager-lock.yaml")
}

#[cfg(test)]
mod tests {
    use super::ensure_gitignored;
    use std::fs;
    use std::io::Write as _;

    #[test]
    fn git_failures_are_not_negative_matches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let ignored = super::is_ignored_by_git(root, "secret.txt");
        let lock_ignored = super::is_lock_ignored(root);
        let tracked = super::is_tracked_by_git(root, "ager-lock.yaml");
        for result in [ignored, lock_ignored, tracked] {
            assert!(matches!(
                result,
                Err(super::Error::Git { operation, stderr })
                    if !operation.is_empty() && !stderr.is_empty()
            ));
        }
    }

    #[test]
    fn ensure_appends_missing_entry() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gitignore = dir.path().join(".gitignore");

        let added = ensure_gitignored(&gitignore, "secrets.txt").expect("ensure_gitignored");
        assert!(added);

        let content = fs::read_to_string(&gitignore).expect("read");
        assert_eq!(content, "secrets.txt\n");
    }

    #[test]
    fn ensure_normalizes_current_directory_prefix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gitignore = dir.path().join(".gitignore");
        ensure_gitignored(&gitignore, "./secret.txt").expect("ensure ignore");
        let added = ensure_gitignored(&gitignore, "secret.txt").expect("already ignored");
        assert!(!added);
        let content = fs::read_to_string(&gitignore).expect("read");
        assert_eq!(content, "secret.txt\n");
    }

    #[test]
    fn ensure_skips_existing_entry() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "secrets.txt").expect("write");
        writeln!(file, "config.yaml").expect("write");

        let path = file.path();
        let added = ensure_gitignored(path, "secrets.txt").expect("ensure_gitignored");
        assert!(!added);
    }

    #[test]
    fn ensure_separates_unterminated_ignore_rules() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gitignore = dir.path().join(".gitignore");
        fs::write(&gitignore, "existing.txt").expect("write unterminated rule");
        ensure_gitignored(&gitignore, "new.txt").expect("ensure ignore");
        let content = fs::read_to_string(gitignore).expect("read ignore");
        assert_eq!(content, "existing.txt\nnew.txt\n");
    }

    #[test]
    fn ensure_appends_to_existing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gitignore = dir.path().join(".gitignore");
        fs::write(&gitignore, "existing.txt\n").expect("write");

        let added = ensure_gitignored(&gitignore, "new.txt").expect("ensure_gitignored");
        assert!(added);

        let content = fs::read_to_string(&gitignore).expect("read");
        assert_eq!(content, "existing.txt\nnew.txt\n");
    }
}
