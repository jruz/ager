use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: already added; use ager encrypt to save changes")]
    AlreadyMonitored(PathBuf),

    #[error("{0}: listed more than once in ager.yaml; remove the duplicate")]
    Ambiguous(PathBuf),

    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("{0}: filename must be valid UTF-8")]
    NonUnicode(PathBuf),

    #[error("{0}: not added to ager; check the path or add the original file with ager add")]
    NotMonitored(PathBuf),

    #[error("{0}: file must be inside this Git repository")]
    OutsideRepository(PathBuf),

    #[error("{path}: file must be inside this Git repository ({source})")]
    RootMismatch {
        path: PathBuf,
        source: std::path::StripPrefixError,
    },

    #[error("{0}: symbolic links are not supported")]
    Symlink(PathBuf),
}

fn relative_path(root: &Path, cwd: &Path, path: &Path) -> Result<PathBuf, Error> {
    let absolute = cwd.join(path);
    match absolute.strip_prefix(root) {
        Ok(relative) => {
            let relative = relative.to_path_buf();
            Ok(relative)
        }
        Err(source) => {
            let error = Error::RootMismatch {
                path: absolute,
                source,
            };
            Err(error)
        }
    }
}

fn step(path: &Path, component: Component<'_>) -> Result<PathBuf, Error> {
    match component {
        Component::CurDir => {
            let current = path.to_path_buf();
            Ok(current)
        }
        Component::Normal(name) => {
            let next = path.join(name);
            Ok(next)
        }
        Component::ParentDir => {
            let Some(parent) = path.parent() else {
                let outside = path.join("..");
                let error = Error::OutsideRepository(outside);
                return Err(error);
            };
            let parent = parent.to_path_buf();
            Ok(parent)
        }
        Component::Prefix(_) | Component::RootDir => {
            let outside = path.to_path_buf();
            let error = Error::OutsideRepository(outside);
            Err(error)
        }
    }
}

fn normalize(path: &Path) -> Result<PathBuf, Error> {
    let initial = PathBuf::new();
    path.components()
        .try_fold(initial, |current, part| step(&current, part))
}

fn reject_symlink(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let path = path.to_path_buf();
            let error = Error::Symlink(path);
            Err(error)
        }
        Ok(_) => Ok(()),
        Err(source) => {
            if source.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                let error = Error::Io {
                    path: path.to_path_buf(),
                    source,
                };
                Err(error)
            }
        }
    }
}

fn validate_path(root: &Path, relative: &Path) -> Result<PathBuf, Error> {
    let initial = PathBuf::new();
    let normalized = relative.components().try_fold(initial, |current, part| {
        let next = step(&current, part)?;
        let absolute = root.join(&next);
        reject_symlink(&absolute)?;
        Ok(next)
    })?;
    Ok(normalized)
}

fn matching_entries<'entries>(
    root: &Path,
    entries: &'entries [String],
    selected: &Path,
    ciphertext_alias: bool,
) -> Result<Vec<&'entries str>, Error> {
    let mut matches = Vec::new();
    for entry in entries {
        let path = Path::new(entry);
        let relative = relative_path(root, root, path)?;
        let normalized = normalize(&relative)?;
        let mut encrypted = normalized.as_os_str().to_os_string();
        encrypted.push(".age");
        let encrypted = PathBuf::from(encrypted);
        if normalized == selected || (ciphertext_alias && encrypted == selected) {
            let entry = entry.as_str();
            matches.push(entry);
        }
    }
    Ok(matches)
}

fn select_entry<'entries>(
    root: &Path,
    cwd: &Path,
    entries: &'entries [String],
    path: &Path,
    ciphertext_alias: bool,
) -> Result<&'entries str, Error> {
    let relative = relative_path(root, cwd, path)?;
    let selected = validate_path(root, &relative)?;
    let matches = matching_entries(root, entries, &selected, ciphertext_alias)?;
    let entry = match matches.as_slice() {
        [] => {
            let path = path.to_path_buf();
            let error = Error::NotMonitored(path);
            return Err(error);
        }
        [entry] => *entry,
        [_, _, ..] => {
            let path = path.to_path_buf();
            let error = Error::Ambiguous(path);
            return Err(error);
        }
    };
    let plain_path = Path::new(entry);
    let plain = relative_path(root, root, plain_path)?;
    validate_path(root, &plain)?;
    let encrypted_name = format!("{entry}.age");
    let encrypted_path = Path::new(&encrypted_name);
    let encrypted = relative_path(root, root, encrypted_path)?;
    validate_path(root, &encrypted)?;
    Ok(entry)
}

pub fn unmonitored(root: &Path, entries: &[String], path: &Path) -> Result<String, Error> {
    let cwd = current_directory()?;
    let relative = relative_path(root, &cwd, path)?;
    let selected = validate_path(root, &relative)?;
    let matches = matching_entries(root, entries, &selected, false)?;
    if !matches.is_empty() {
        let error = Error::AlreadyMonitored(selected);
        return Err(error);
    }
    let Some(entry) = selected.to_str() else {
        let error = Error::NonUnicode(selected);
        return Err(error);
    };
    let encrypted = format!("{entry}.age");
    let encrypted = Path::new(&encrypted);
    validate_path(root, encrypted)?;
    let entry = entry.to_string();
    Ok(entry)
}

fn current_directory() -> Result<PathBuf, Error> {
    match std::env::current_dir() {
        Ok(cwd) => Ok(cwd),
        Err(source) => {
            let error = Error::Io {
                path: PathBuf::from("."),
                source,
            };
            Err(error)
        }
    }
}

pub fn select<'entries>(
    root: &Path,
    entries: &'entries [String],
    path: Option<&Path>,
    ciphertext_alias: bool,
) -> Result<Vec<&'entries str>, Error> {
    let Some(path) = path else {
        let all = entries.iter().map(String::as_str).collect();
        return Ok(all);
    };
    let cwd = current_directory()?;
    let entry = select_entry(root, &cwd, entries, path, ciphertext_alias)?;
    Ok(vec![entry])
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs as unix_fs;
    use std::path::Path;

    use super::{Error, select_entry};

    #[test]
    fn resolves_root_nested_and_absolute_paths_without_plaintext() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let secrets = root.join("secrets");
        let work = root.join("work");
        fs::create_dir_all(secrets).expect("mkdir");
        fs::create_dir_all(work).expect("mkdir");
        let entries = vec!["secrets/key.txt".to_string()];
        let cases = [
            (root.to_path_buf(), "secrets/key.txt".to_string()),
            (
                root.to_path_buf(),
                "./secrets/../secrets/key.txt".to_string(),
            ),
            (root.join("work"), "../secrets/key.txt".to_string()),
            (root.join("secrets"), "key.txt.age".to_string()),
            (
                root.join("work"),
                root.join("secrets/key.txt.age").display().to_string(),
            ),
        ];
        for (cwd, path) in cases {
            let path = Path::new(&path);
            let entry =
                select_entry(root, &cwd, &entries, path, true).expect("select absent plaintext");
            assert_eq!(entry, "secrets/key.txt");
        }
    }

    #[test]
    fn preserves_original_key_and_argument_characters() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let entries = vec!["./my key.txt".to_string(), "-key.txt".to_string()];
        for (path, expected) in [("my key.txt", "./my key.txt"), ("-key.txt", "-key.txt")] {
            let path = Path::new(path);
            let entry =
                select_entry(root, root, &entries, path, false).expect("select original key");
            assert_eq!(entry, expected);
        }
    }

    #[test]
    fn rejects_unmonitored_aliases_for_encrypt_and_duplicate_matches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let entries = vec!["key.txt".to_string()];
        for path in ["unmanaged.txt", "key.txt.age"] {
            let path = Path::new(path);
            let error = select_entry(root, root, &entries, path, false).expect_err("not monitored");
            assert!(matches!(error, Error::NotMonitored(_)));
        }
        let duplicates = vec!["key.txt".to_string(), "./key.txt".to_string()];
        let path = Path::new("key.txt");
        let error =
            select_entry(root, root, &duplicates, path, false).expect_err("ambiguous selection");
        assert!(matches!(error, Error::Ambiguous(_)));
    }

    #[test]
    fn rejects_boundary_crossing_even_when_path_returns_inside() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("mkdir");
        let entries = vec!["key.txt".to_string()];
        for path in ["../outside.txt", "../repo/key.txt", "/outside.txt"] {
            let path = Path::new(path);
            let error =
                select_entry(&root, &root, &entries, path, false).expect_err("outside repository");
            let message = error.to_string();
            assert!(message.contains("file must be inside this Git repository"));
        }
    }

    #[test]
    fn rejects_symlink_traversal_before_normalizing_parent_components() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside");
        let root = dir.path();
        let outside = outside.path();
        let link = root.join("link");
        unix_fs::symlink(outside, link).expect("symlink");
        let entries = vec!["key.txt".to_string()];
        let path = Path::new("link/../key.txt");
        let error = select_entry(root, root, &entries, path, false).expect_err("symlink traversal");
        assert!(matches!(error, Error::Symlink(_)));
    }

    #[test]
    fn checks_plaintext_and_ciphertext_for_both_selector_spellings() {
        for linked in ["key.txt", "key.txt.age"] {
            let dir = tempfile::tempdir().expect("tempdir");
            let outside = tempfile::NamedTempFile::new().expect("outside");
            let root = dir.path();
            let outside = outside.path();
            let linked = root.join(linked);
            unix_fs::symlink(outside, linked).expect("symlink");
            let entries = vec!["key.txt".to_string()];
            for selector in ["key.txt", "key.txt.age"] {
                let path = Path::new(selector);
                let error =
                    select_entry(root, root, &entries, path, true).expect_err("symlink pair");
                assert!(matches!(error, Error::Symlink(_)));
            }
        }
    }

    #[test]
    fn batch_selection_preserves_manifest_order() {
        let entries = vec!["b.txt".to_string(), "a.txt".to_string()];
        let root = Path::new("/repo");
        let selected = super::select(root, &entries, None, false).expect("select batch");
        assert_eq!(selected, vec!["b.txt", "a.txt"]);
    }
}
