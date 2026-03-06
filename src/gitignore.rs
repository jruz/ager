use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::error;

fn read_lines(path: &Path) -> Result<Vec<String>, error::Error> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(content.lines().map(String::from).collect()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err.into()),
    }
}

fn contains_entry(lines: &[String], entry: &str) -> bool {
    lines.iter().any(|line| line == entry)
}

pub fn ensure_gitignored(gitignore: &Path, entry: &str) -> Result<bool, error::Error> {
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

pub fn is_gitignored(gitignore: &Path, entry: &str) -> Result<bool, error::Error> {
    let lines = read_lines(gitignore)?;
    Ok(contains_entry(&lines, entry))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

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
    fn ensure_skips_existing_entry() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "secrets.txt").expect("write");
        writeln!(file, "config.yaml").expect("write");

        let added = ensure_gitignored(file.path(), "secrets.txt").expect("ensure_gitignored");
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

    #[test]
    fn is_gitignored_returns_true_when_present() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "secrets.txt").expect("write");

        let result = is_gitignored(file.path(), "secrets.txt").expect("is_gitignored");
        assert!(result);
    }

    #[test]
    fn is_gitignored_returns_false_when_absent() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "other.txt").expect("write");

        let result = is_gitignored(file.path(), "secrets.txt").expect("is_gitignored");
        assert!(!result);
    }

    #[test]
    fn is_gitignored_returns_false_for_missing_file() {
        let result = is_gitignored(Path::new("/nonexistent/.gitignore"), "secrets.txt")
            .expect("is_gitignored");
        assert!(!result);
    }
}
