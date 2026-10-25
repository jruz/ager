use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process;

fn read_lines(path: &Path) -> Result<Vec<String>, std::io::Error> {
    if !path.exists() {
        let empty = Vec::new();
        return Ok(empty);
    }
    let content = fs::read_to_string(path)?;
    let lines = content.lines().map(String::from).collect();
    Ok(lines)
}

fn contains_entry(lines: &[String], entry: &str) -> bool {
    lines.iter().any(|line| line == entry)
}

pub fn ensure_gitignored(gitignore: &Path, entry: &str) -> Result<bool, std::io::Error> {
    let entry = entry.trim_start_matches("./");
    let lines = read_lines(gitignore)?;
    if contains_entry(&lines, entry) {
        return Ok(false);
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(gitignore)?;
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
