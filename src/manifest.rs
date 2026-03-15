use std::fs;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

pub fn read_manifest(path: &Path) -> Result<Vec<String>, Error> {
    let content = fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })?;
    let entries = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(String::from)
        .collect();
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::path::Path;

    use super::read_manifest;

    #[test]
    fn reads_entries_skipping_blanks_and_comments() {
        let mut file = tempfile::NamedTempFile::new().expect("tempfile");
        writeln!(file, "# comment").expect("write");
        writeln!(file).expect("write");
        writeln!(file, "  secrets/key.txt  ").expect("write");
        writeln!(file, "config.yaml").expect("write");

        let entries = read_manifest(file.path()).expect("read_manifest");
        assert_eq!(entries, vec!["secrets/key.txt", "config.yaml"]);
    }

    #[test]
    fn returns_empty_vec_for_empty_file() {
        let file = tempfile::NamedTempFile::new().expect("tempfile");
        let entries = read_manifest(file.path()).expect("read_manifest");
        assert!(entries.is_empty());
    }

    #[test]
    fn returns_error_for_missing_file() {
        let result = read_manifest(Path::new("/nonexistent/.ager"));
        result.expect_err("expected error for missing file");
    }
}
