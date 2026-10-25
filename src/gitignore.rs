use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process;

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
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(gitignore)?;
    if !content.is_empty() && !content.ends_with('\n') {
        writeln!(file)?;
    }
    writeln!(file, "{entry}")?;
    Ok(true)
}

pub fn is_ignored_by_git(repo_root: &Path, entry: &str) -> Result<bool, std::io::Error> {
    let output = process::Command::new("git")
        .args(["check-ignore", "--quiet", entry])
        .current_dir(repo_root)
        .output()?;
    let ignored = output.status.success();
    Ok(ignored)
}

#[cfg(test)]
mod tests {
    use super::ensure_gitignored;
    use std::fs;
    use std::io::Write as _;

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
