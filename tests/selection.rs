use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use age::secrecy::ExposeSecret as _;
use assert_cmd::assert::OutputAssertExt as _;
use sha2::Digest as _;

const EXIT_ERROR: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_OK: i32 = 0;

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
struct EntryHashes {
    age_hash: String,
    plain_hash: String,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct Lockfile {
    entries: BTreeMap<String, EntryHashes>,
}

struct Fixture {
    directory: tempfile::TempDir,
    identity: PathBuf,
}

#[derive(serde::Serialize)]
struct Manifest<'config> {
    entries: &'config [&'config str],
    identity: &'config Path,
}

#[derive(Clone, Copy, Debug)]
enum State {
    BothChanged,
    CiphertextChanged,
    MissingDestination,
    MissingSource,
    NoLockFile,
    NoLockRecord,
    PlaintextChanged,
    Unchanged,
}

fn fixture(entries: &[&str]) -> Fixture {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    let output = Command::new("git")
        .arg("init")
        .current_dir(root)
        .output()
        .expect("git init");
    assert!(
        output.status.success(),
        "initialize disposable git repository"
    );
    let identity = root.join("identity.txt");
    let generated = age::pq::Identity::generate();
    let secret = generated.to_string();
    let secret = secret.expose_secret();
    fs::write(&identity, secret).expect("write generated identity");
    let config = Manifest {
        entries,
        identity: &identity,
    };
    let manifest = serde_yaml::to_string(&config).expect("serialize manifest");
    let manifest_path = root.join("ager.yaml");
    fs::write(manifest_path, manifest).expect("write manifest");
    let work = root.join("work");
    fs::create_dir_all(work).expect("mkdir");
    Fixture {
        directory,
        identity,
    }
}

fn ager(fixture: &Fixture) -> Command {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("ager"));
    let root = fixture.directory.path();
    let config = root.join("absent-config");
    command.current_dir(root).env("XDG_CONFIG_HOME", config);
    command
}

fn write(fixture: &Fixture, name: &str, bytes: &[u8]) {
    let path = fixture.directory.path().join(name);
    let parent = path.parent().expect("parent");
    fs::create_dir_all(parent).expect("mkdir");
    fs::write(path, bytes).expect("write fixture file");
}

fn read(fixture: &Fixture, name: &str) -> Vec<u8> {
    let path = fixture.directory.path().join(name);
    fs::read(path).expect("read fixture file")
}

fn remove(fixture: &Fixture, name: &str) {
    let path = fixture.directory.path().join(name);
    fs::remove_file(path).expect("remove fixture file");
}

fn snapshot(fixture: &Fixture, names: &[&str]) -> Vec<Option<Vec<u8>>> {
    names
        .iter()
        .map(|name| {
            let path = fixture.directory.path().join(name);
            match fs::read(path) {
                Ok(bytes) => {
                    let bytes = Some(bytes);
                    Ok(bytes)
                }
                Err(error) => {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        return Ok(None);
                    }
                    Err(error)
                }
            }
        })
        .collect::<Result<Vec<_>, std::io::Error>>()
        .expect("snapshot fixture files")
}

fn tracked_files() -> [&'static str; 8] {
    [
        "ager.yaml",
        "ager-lock.yaml",
        ".gitignore",
        "secret.txt",
        "secret.txt.age",
        "other.txt",
        "other.txt.age",
        "unmanaged.txt.age",
    ]
}

fn lock(fixture: &Fixture) -> Lockfile {
    let bytes = read(fixture, "ager-lock.yaml");
    serde_yaml::from_slice(&bytes).expect("parse lock")
}

fn entry_hashes(fixture: &Fixture, entry: &str) -> EntryHashes {
    lock(fixture)
        .entries
        .get(entry)
        .expect("lock entry")
        .clone()
}

fn hash(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let initial = String::new();
    sha2::Sha256::digest(bytes)
        .iter()
        .fold(initial, |mut hex, byte| {
            write!(hex, "{byte:02x}").expect("format hash");
            hex
        })
}

fn assert_selected_hashes(fixture: &Fixture, entry: &str) {
    let hashes = entry_hashes(fixture, entry);
    assert_eq!(
        hashes.plain_hash,
        hash(&read(fixture, entry)),
        "plaintext hash"
    );
    assert_eq!(
        hashes.age_hash,
        hash(&read(fixture, &format!("{entry}.age"))),
        "ciphertext hash"
    );
}

fn encrypted_fixture() -> Fixture {
    let fixture = fixture(&["secret.txt", "other.txt"]);
    write(&fixture, "secret.txt", b"original\0\xff\n");
    write(&fixture, "other.txt", b"unrelated");
    ager(&fixture).arg("encrypt").assert().code(EXIT_OK);
    fixture
}

fn remote_ciphertext() -> Vec<u8> {
    let fixture = fixture(&["secret.txt"]);
    write(&fixture, "secret.txt", b"remote");
    ager(&fixture).arg("encrypt").assert().code(EXIT_OK);
    read(&fixture, "secret.txt.age")
}

fn changed_ciphertext(source: &Fixture) -> Vec<u8> {
    let other = fixture(&["secret.txt"]);
    fs::copy(&source.identity, &other.identity).expect("copy generated test identity");
    write(&other, "secret.txt", b"remote");
    ager(&other).arg("encrypt").assert().code(EXIT_OK);
    read(&other, "secret.txt.age")
}

fn apply_state(fixture: &Fixture, operation: &str, state: State) {
    match state {
        State::BothChanged | State::CiphertextChanged => {
            let ciphertext = changed_ciphertext(fixture);
            write(fixture, "secret.txt.age", &ciphertext);
            if matches!(state, State::BothChanged) {
                write(fixture, "secret.txt", b"local");
            }
        }
        State::PlaintextChanged => write(fixture, "secret.txt", b"local"),
        State::MissingSource | State::MissingDestination => {
            let source = matches!(state, State::MissingSource);
            let name = if (operation == "encrypt") == source {
                "secret.txt"
            } else {
                "secret.txt.age"
            };
            remove(fixture, name);
        }
        State::NoLockFile => {
            remove(fixture, "ager-lock.yaml");
        }
        State::NoLockRecord => {
            let mut value = lock(fixture);
            value.entries.remove("secret.txt");
            let yaml = serde_yaml::to_string(&value).expect("serialize lock");
            let bytes = yaml.as_bytes();
            write(fixture, "ager-lock.yaml", bytes);
        }
        State::Unchanged => {}
    }
}

fn succeeds(operation: &str, state: State, force: bool) -> bool {
    match state {
        State::BothChanged | State::NoLockFile | State::NoLockRecord => force,
        State::CiphertextChanged => operation == "decrypt",
        State::MissingDestination | State::Unchanged => true,
        State::MissingSource => false,
        State::PlaintextChanged => operation == "encrypt" || force,
    }
}

fn assert_encryption_roundtrip(fixture: &Fixture) {
    let expected = read(fixture, "secret.txt");
    let ciphertext = read(fixture, "secret.txt.age");
    remove(fixture, "secret.txt");
    ager(fixture)
        .args(["decrypt", "secret.txt.age"])
        .assert()
        .code(EXIT_OK);
    assert_eq!(
        read(fixture, "secret.txt"),
        expected,
        "encrypted source bytes restored"
    );
    assert_eq!(
        read(fixture, "secret.txt.age"),
        ciphertext,
        "ciphertext preserved"
    );
}

fn assert_successful_result(fixture: &Fixture, operation: &str, state: State) {
    assert_selected_hashes(fixture, "secret.txt");
    if operation == "encrypt" {
        assert_encryption_roundtrip(fixture);
        return;
    }
    if matches!(state, State::Unchanged) {
        return;
    }
    let expected: &[u8] = if matches!(state, State::BothChanged | State::CiphertextChanged) {
        b"remote"
    } else {
        b"original\0\xff\n"
    };
    assert_eq!(
        read(fixture, "secret.txt"),
        expected,
        "decrypted source bytes"
    );
}

fn assert_matrix_case(operation: &str, state: State, force: bool, reencrypt: bool) {
    let fixture = encrypted_fixture();
    apply_state(&fixture, operation, state);
    write(&fixture, "other.txt", b"unrelated local edits");
    write(&fixture, "other.txt.age", b"unrelated conflict");
    let protected = ["ager.yaml", "other.txt", "other.txt.age"];
    let before = snapshot(&fixture, &protected);
    let plain = snapshot(&fixture, &["secret.txt"]);
    let ciphertext = snapshot(&fixture, &["secret.txt.age"]);
    let ignore = read(&fixture, ".gitignore");
    let previous_lock = if matches!(state, State::NoLockFile) {
        None
    } else {
        let lock = lock(&fixture);
        Some(lock)
    };
    let mut command = ager(&fixture);
    command.args([operation, "secret.txt"]);
    if force {
        command.arg("--force");
    }
    if reencrypt {
        command.arg("--reencrypt");
    }
    let assertion = command.assert();
    let output = String::from_utf8_lossy(&assertion.get_output().stdout);
    assert!(
        !output.contains("other.txt"),
        "only selected entry is reported"
    );
    if matches!(state, State::Unchanged) && !reencrypt {
        assert_eq!(
            output.trim(),
            "unchanged: secret.txt",
            "force does not rewrite unchanged files"
        );
    }
    assert_eq!(assertion.get_output().stderr, b"", "no fatal error");
    let success = succeeds(operation, state, force);
    let exit_code = i32::from(!success);
    assertion.code(exit_code);
    assert_eq!(
        snapshot(&fixture, &protected),
        before,
        "unrelated files preserved"
    );
    assert_eq!(
        read(&fixture, ".gitignore"),
        ignore,
        "ignore rules preserved"
    );
    if let Some(previous) = previous_lock {
        assert_eq!(
            lock(&fixture).entries.get("other.txt"),
            previous.entries.get("other.txt"),
            "unrelated hashes preserved"
        );
        if !success {
            assert_eq!(
                lock(&fixture).entries,
                previous.entries,
                "refusal preserves all hashes"
            );
        }
    }
    if operation == "encrypt" || !success || matches!(state, State::Unchanged) {
        assert_eq!(
            snapshot(&fixture, &["secret.txt"]),
            plain,
            "plaintext preserved"
        );
    }
    if operation == "decrypt" || !success || matches!(state, State::Unchanged) && !reencrypt {
        assert_eq!(
            snapshot(&fixture, &["secret.txt.age"]),
            ciphertext,
            "ciphertext preserved"
        );
    }
    if success {
        assert_successful_result(&fixture, operation, state);
    }
}

#[test]
fn selected_operations_preserve_force_matrix_and_unrelated_conflicts() {
    let states = [
        State::BothChanged,
        State::CiphertextChanged,
        State::MissingDestination,
        State::MissingSource,
        State::NoLockFile,
        State::NoLockRecord,
        State::PlaintextChanged,
        State::Unchanged,
    ];
    for operation in ["encrypt", "decrypt"] {
        for state in states {
            for force in [false, true] {
                assert_matrix_case(operation, state, force, false);
                if operation == "encrypt" {
                    assert_matrix_case(operation, state, force, true);
                }
            }
        }
    }
}

#[test]
fn root_nested_absolute_and_alias_paths_roundtrip_binary_content() {
    for selector in ["secrets/key.txt", "./secrets/../secrets/key.txt"] {
        let fixture = fixture(&["secrets/key.txt", "missing.txt"]);
        let bytes = b"binary\0\xff\n";
        write(&fixture, "secrets/key.txt", bytes);
        ager(&fixture)
            .args(["encrypt", selector])
            .assert()
            .code(EXIT_OK);
        assert_selected_hashes(&fixture, "secrets/key.txt");
        let ciphertext = read(&fixture, "secrets/key.txt.age");
        for alias in [false, true] {
            remove(&fixture, "secrets/key.txt");
            let path = if alias { "key.txt.age" } else { "key.txt" };
            let secrets = fixture.directory.path().join("secrets");
            ager(&fixture)
                .args(["decrypt", path])
                .current_dir(secrets)
                .assert()
                .code(EXIT_OK);
            assert_eq!(read(&fixture, "secrets/key.txt"), bytes);
            assert_eq!(read(&fixture, "secrets/key.txt.age"), ciphertext);
        }
        write(&fixture, "secrets/key.txt", b"changed");
        let work = fixture.directory.path().join("work");
        ager(&fixture)
            .args(["encrypt", "../secrets/key.txt"])
            .current_dir(&work)
            .assert()
            .code(EXIT_OK);
        let absolute = fixture.directory.path().join("secrets/key.txt.age");
        ager(&fixture)
            .arg("decrypt")
            .arg(absolute)
            .current_dir(&work)
            .assert()
            .code(EXIT_OK);
    }
}

#[test]
fn selection_preserves_original_manifest_key_and_ignore_scope() {
    let fixture = fixture(&["./secret.txt", "missing.txt"]);
    write(&fixture, "secret.txt", b"plain");
    for _attempt in [false, true] {
        let expected = predicates::str::contains("./secret.txt");
        ager(&fixture)
            .args(["encrypt", "secret.txt"])
            .assert()
            .code(EXIT_OK)
            .stdout(expected);
    }
    assert_selected_hashes(&fixture, "./secret.txt");
    assert!(!lock(&fixture).entries.contains_key("secret.txt"));
    assert!(!lock(&fixture).entries.contains_key("missing.txt"));
    assert_eq!(
        read(&fixture, ".gitignore"),
        b"secret.txt\n/ager-lock.yaml\n"
    );
    let root = fixture.directory.path();
    let ignored = Command::new("git")
        .args(["check-ignore", "--quiet", "--", "secret.txt"])
        .current_dir(root)
        .status()
        .expect("git check-ignore");
    assert!(ignored.success());
}

#[test]
fn spaces_leading_hyphens_force_argument_orders_and_help() {
    for entry in ["my key.txt", "-key.txt"] {
        let fixture = fixture(&[entry]);
        write(&fixture, entry, b"plain");
        for operation in ["encrypt", "decrypt"] {
            for force_first in [false, true] {
                let mut command = ager(&fixture);
                command.arg(operation);
                if force_first {
                    command.args(["--force", "--", entry]);
                } else {
                    let spelling = format!("./{entry}");
                    command.args([&spelling, "--force"]);
                }
                command.assert().code(EXIT_OK);
            }
            let expected = predicates::str::contains("[PATH]");
            ager(&fixture)
                .args([operation, "--help"])
                .assert()
                .code(EXIT_OK)
                .stdout(expected);
        }
        assert_selected_hashes(&fixture, entry);
    }
}

fn assert_refused_without_writes(fixture: &Fixture, operation: &str, selector: &Path) {
    let files = tracked_files();
    let before = snapshot(fixture, &files);
    let expected = predicates::str::contains("error:");
    ager(fixture)
        .arg(operation)
        .arg("--force")
        .arg("--")
        .arg(selector)
        .assert()
        .code(EXIT_ERROR)
        .stdout("")
        .stderr(expected);
    assert_eq!(
        snapshot(fixture, &files),
        before,
        "refusal must not write files"
    );
}

#[test]
fn invalid_selectors_preserve_existing_files_and_absent_metadata() {
    for initialized in [false, true] {
        let fixture = if initialized {
            encrypted_fixture()
        } else {
            fixture(&["secret.txt"])
        };
        write(&fixture, "secret.txt", b"plain");
        write(&fixture, "unmanaged.txt", b"unmanaged");
        let outside = tempfile::NamedTempFile::new().expect("outside");
        for operation in ["encrypt", "decrypt"] {
            for selector in ["unmanaged.txt", "../outside.txt", "../repo/secret.txt"] {
                let path = Path::new(selector);
                assert_refused_without_writes(&fixture, operation, path);
            }
            let outside_path = outside.path();
            assert_refused_without_writes(&fixture, operation, outside_path);
            let files = tracked_files();
            let before = snapshot(&fixture, &files);
            let work = fixture.directory.path().join("work");
            ager(&fixture)
                .args([operation, "../../outside.txt"])
                .current_dir(work)
                .assert()
                .code(EXIT_ERROR);
            assert_eq!(snapshot(&fixture, &tracked_files()), before);
        }
        let path = Path::new("secret.txt.age");
        assert_refused_without_writes(&fixture, "encrypt", path);
        assert_eq!(fs::read(outside.path()).expect("outside unchanged"), b"");
    }
}

#[test]
fn normalized_duplicate_matches_refuse_before_writes() {
    let fixture = fixture(&["secret.txt", "./secret.txt"]);
    write(&fixture, "secret.txt", b"plain");
    let path = Path::new("secret.txt");
    for operation in ["encrypt", "decrypt"] {
        assert_refused_without_writes(&fixture, operation, path);
    }
}

#[test]
fn manually_configured_age_entries_fail_before_operational_processing() {
    for entry in ["legacy.age", ".age", "nested/legacy.age"] {
        let fixture = fixture(&["secret.txt", entry]);
        write(&fixture, "secret.txt", b"plain");
        write(&fixture, entry, b"legacy source");
        let legacy = read(&fixture, entry);
        fs::remove_file(&fixture.identity).expect("no identity required to validate config");
        for operation in ["encrypt", "decrypt", "status"] {
            let files = tracked_files();
            let before = snapshot(&fixture, &files);
            let mut command = ager(&fixture);
            command.arg(operation);
            if operation != "status" {
                command.arg("secret.txt");
            }
            let expected = predicates::str::contains("files ending in .age cannot be added");
            command
                .assert()
                .code(EXIT_ERROR)
                .stdout("")
                .stderr(expected);
            assert_eq!(snapshot(&fixture, &tracked_files()), before);
            assert_eq!(read(&fixture, entry), legacy);
            assert!(
                !fixture
                    .directory
                    .path()
                    .join(format!("{entry}.age"))
                    .exists()
            );
        }
    }
}

#[test]
fn symlink_pairs_are_rejected_even_with_missing_plaintext() {
    for linked in ["secret.txt", "secret.txt.age"] {
        let fixture = fixture(&["secret.txt"]);
        let outside = tempfile::NamedTempFile::new().expect("outside");
        let outside_path = outside.path();
        fs::write(outside_path, b"external bytes").expect("write external fixture");
        let linked = fixture.directory.path().join(linked);
        unix_fs::symlink(outside_path, linked).expect("symlink");
        let plain = Path::new("secret.txt");
        for operation in ["encrypt", "decrypt"] {
            assert_refused_without_writes(&fixture, operation, plain);
        }
        let alias = Path::new("secret.txt.age");
        assert_refused_without_writes(&fixture, "decrypt", alias);
        assert_eq!(
            fs::read(outside.path()).expect("external bytes"),
            b"external bytes"
        );
    }
}

#[test]
fn symlink_parents_and_traversal_cannot_be_hidden_by_normalization() {
    let fixture = fixture(&["secret.txt", "link/key.txt"]);
    let outside = tempfile::tempdir().expect("outside");
    let outside_path = outside.path();
    let external_cipher = outside_path.join("key.txt.age");
    let ciphertext = remote_ciphertext();
    fs::write(&external_cipher, ciphertext).expect("external cipher");
    let link = fixture.directory.path().join("link");
    unix_fs::symlink(outside_path, link).expect("symlink");
    write(&fixture, "secret.txt", b"plain");
    let external = fs::read(&external_cipher).expect("read external");
    for operation in ["encrypt", "decrypt"] {
        for selector in ["link/key.txt", "link/../secret.txt"] {
            let path = Path::new(selector);
            assert_refused_without_writes(&fixture, operation, path);
        }
    }
    let alias = Path::new("link/key.txt.age");
    assert_refused_without_writes(&fixture, "decrypt", alias);
    assert_eq!(
        fs::read(outside.path().join("key.txt.age")).expect("external unchanged"),
        external
    );
    assert!(!outside.path().join("key.txt").exists());
}

#[test]
fn no_path_batches_keep_successes_and_report_refusals() {
    for operation in ["encrypt", "decrypt"] {
        let fixture = encrypted_fixture();
        let other_hashes = entry_hashes(&fixture, "other.txt");
        if operation == "encrypt" {
            write(&fixture, "secret.txt", b"updated");
            remove(&fixture, "other.txt");
        } else {
            remove(&fixture, "secret.txt");
            remove(&fixture, "other.txt.age");
        }
        let other_before = snapshot(&fixture, &["other.txt", "other.txt.age"]);
        let assertion = ager(&fixture).arg(operation).assert().code(EXIT_ERROR);
        assert_eq!(assertion.get_output().stderr, b"");
        let output = String::from_utf8_lossy(&assertion.get_output().stdout);
        assert!(output.contains("secret.txt"));
        assert!(output.contains("error: other.txt"));
        assert_eq!(
            snapshot(&fixture, &["other.txt", "other.txt.age"]),
            other_before
        );
        assert_eq!(entry_hashes(&fixture, "other.txt"), other_hashes);
        assert_selected_hashes(&fixture, "secret.txt");
    }
}

#[test]
fn missing_destinations_do_not_require_force_or_lock_records() {
    for operation in ["encrypt", "decrypt"] {
        for force in [false, true] {
            let fixture = encrypted_fixture();
            apply_state(&fixture, operation, State::MissingDestination);
            apply_state(&fixture, operation, State::NoLockFile);
            let mut command = ager(&fixture);
            command.args([operation, "secret.txt"]);
            if force {
                command.arg("--force");
            }
            command.assert().code(EXIT_OK);
            assert_selected_hashes(&fixture, "secret.txt");
        }
    }
}

#[test]
fn only_successful_selected_encryption_adds_ignore_rules() {
    let fixture = encrypted_fixture();
    remove(&fixture, ".gitignore");
    for operation in ["encrypt", "decrypt"] {
        ager(&fixture)
            .args([operation, "secret.txt"])
            .assert()
            .code(EXIT_OK);
        assert!(!fixture.directory.path().join(".gitignore").exists());
    }
    write(&fixture, "secret.txt.age", b"conflicting ciphertext");
    ager(&fixture)
        .args(["encrypt", "secret.txt", "--force"])
        .assert()
        .code(EXIT_ERROR);
    assert!(!fixture.directory.path().join(".gitignore").exists());
    write(&fixture, "secret.txt", b"selected update");
    ager(&fixture)
        .args(["encrypt", "--force", "secret.txt"])
        .assert()
        .code(EXIT_OK);
    assert_eq!(
        read(&fixture, ".gitignore"),
        b"secret.txt\n/ager-lock.yaml\n"
    );
    let root = fixture.directory.path();
    let output = Command::new("git")
        .args(["check-ignore", "--quiet", "--", "secret.txt"])
        .current_dir(root)
        .output()
        .expect("git check-ignore");
    assert!(output.status.success());
    remove(&fixture, ".gitignore");
    remove(&fixture, "secret.txt");
    ager(&fixture)
        .args(["decrypt", "secret.txt.age"])
        .assert()
        .code(EXIT_OK);
    assert!(!fixture.directory.path().join(".gitignore").exists());
}

#[test]
fn add_registers_only_selected_file_and_roundtrips_from_nested_directory() {
    let fixture = encrypted_fixture();
    apply_state(&fixture, "encrypt", State::BothChanged);
    let names = ["secret.txt", "secret.txt.age", "other.txt", "other.txt.age"];
    let before = snapshot(&fixture, &names);
    let old_lock = lock(&fixture).entries;
    let root = fixture.directory.path();
    let original_bytes = read(&fixture, "ager.yaml");
    let original: serde_yaml::Value =
        serde_yaml::from_slice(&original_bytes).expect("parse manifest");
    write(&fixture, ".gitignore", b"secret.txt\nother.txt");
    write(&fixture, "secrets/my key.txt", b"new\0\xff\n");
    let work = root.join("work");
    ager(&fixture)
        .current_dir(work)
        .args(["add", "../secrets/../secrets/my key.txt"])
        .assert()
        .code(EXIT_OK)
        .stdout("added: secrets/my key.txt\n");
    assert_eq!(snapshot(&fixture, &names), before);
    let updated_bytes = read(&fixture, "ager.yaml");
    let updated: serde_yaml::Value =
        serde_yaml::from_slice(&updated_bytes).expect("parse updated manifest");
    assert_eq!(updated.get("identity"), original.get("identity"));
    let entries = updated
        .get("entries")
        .expect("entries")
        .as_sequence()
        .expect("sequence");
    assert_eq!(entries.len(), 3);
    for (key, hashes) in old_lock {
        assert_eq!(lock(&fixture).entries.get(&key), Some(&hashes));
    }
    assert_selected_hashes(&fixture, "secrets/my key.txt");
    assert_eq!(
        read(&fixture, ".gitignore"),
        b"secret.txt\nother.txt\nsecrets/my key.txt\n/ager-lock.yaml\n"
    );
    let output = Command::new("git")
        .args(["check-ignore", "--quiet", "--", "secrets/my key.txt"])
        .current_dir(root)
        .output()
        .expect("git check-ignore");
    assert!(output.status.success());
    let ciphertext = read(&fixture, "secrets/my key.txt.age");
    remove(&fixture, "secrets/my key.txt");
    let secrets = root.join("secrets");
    ager(&fixture)
        .current_dir(secrets)
        .args(["decrypt", "my key.txt.age"])
        .assert()
        .code(EXIT_OK);
    assert_eq!(read(&fixture, "secrets/my key.txt"), b"new\0\xff\n");
    assert_eq!(read(&fixture, "secrets/my key.txt.age"), ciphertext);
    ager(&fixture)
        .args(["encrypt", "secrets/my key.txt"])
        .assert()
        .code(EXIT_OK);
}

#[test]
fn add_refusals_preserve_repository_bytes() {
    let absent = fixture(&[]);
    let fixture = encrypted_fixture();
    write(&fixture, "unmanaged.txt", b"unmanaged");
    write(&fixture, "unmanaged.txt.age", b"existing ciphertext");
    let names = tracked_files();
    let before = snapshot(&fixture, &names);
    for selector in [
        "./secret.txt",
        "missing.txt",
        "unmanaged.txt",
        "secret.txt.age",
        "../outside.txt",
    ] {
        ager(&fixture)
            .args(["add", selector])
            .assert()
            .code(EXIT_ERROR);
        assert_eq!(snapshot(&fixture, &names), before, "selector: {selector}");
    }
    write(&absent, "secret.txt", b"plain");
    remove(&absent, "ager.yaml");
    let absent_before = snapshot(&absent, &names);
    let guidance = predicates::str::contains("run ager init");
    ager(&absent)
        .args(["add", "secret.txt"])
        .assert()
        .code(EXIT_ERROR)
        .stderr(guidance);
    assert_eq!(snapshot(&absent, &names), absent_before);
}

#[test]
fn add_accepts_absolute_and_leading_hyphen_paths_and_rejects_age_sources() {
    for selector in ["./secret.txt", "-key.txt", "absolute"] {
        let fixture = fixture(&[]);
        let root = fixture.directory.path();
        let name = if selector == "absolute" {
            "secret.txt"
        } else {
            selector
        };
        write(&fixture, name, b"new file");
        let path = if selector == "absolute" {
            root.join(name)
        } else {
            PathBuf::from(name)
        };
        ager(&fixture)
            .args(["add", "--"])
            .arg(path)
            .assert()
            .code(EXIT_OK);
        let key = name.trim_start_matches("./");
        assert_selected_hashes(&fixture, key);
        ager(&fixture)
            .args(["add", "--", name])
            .assert()
            .code(EXIT_ERROR);
    }
    let fixture = fixture(&[]);
    write(&fixture, "secret.txt.age", b"not a source");
    let names = tracked_files();
    let before = snapshot(&fixture, &names);
    let guidance = predicates::str::contains("ending in .age");
    ager(&fixture)
        .args(["add", "secret.txt.age"])
        .assert()
        .code(EXIT_ERROR)
        .stderr(guidance);
    assert_eq!(snapshot(&fixture, &names), before);
}

#[test]
fn add_rejects_source_ciphertext_and_parent_symlinks_before_writes() {
    for name in ["secret.txt", "secret.txt.age", "linked"] {
        let fixture = fixture(&[]);
        write(&fixture, "secret.txt", b"plain");
        let root = fixture.directory.path();
        let external = tempfile::tempdir().expect("external directory");
        let target = external.path().join("target");
        fs::write(&target, b"external").expect("external file");
        let link = root.join(name);
        let external_root = external.path();
        let selector = if name == "linked" {
            unix_fs::symlink(external_root, &link).expect("parent symlink");
            "linked/../secret.txt"
        } else {
            if name == "secret.txt" {
                remove(&fixture, name);
            }
            unix_fs::symlink(&target, &link).expect("file symlink");
            "secret.txt"
        };
        let names = tracked_files();
        let before = snapshot(&fixture, &names);
        let guidance = predicates::str::contains("symbolic links");
        ager(&fixture)
            .args(["add", selector])
            .assert()
            .code(EXIT_ERROR)
            .stderr(guidance);
        assert_eq!(snapshot(&fixture, &names), before);
        assert_eq!(fs::read(&target).expect("external bytes"), b"external");
    }
}

#[test]
fn add_write_failure_reports_partial_state_and_can_be_retried() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = fixture(&[]);
    write(&fixture, "secret.txt", b"retained plaintext");
    let root = fixture.directory.path();
    let manifest = root.join("ager.yaml");
    let before = read(&fixture, "ager.yaml");
    let readonly = fs::Permissions::from_mode(0o444);
    fs::set_permissions(&manifest, readonly).expect("make manifest readonly");
    let incomplete = predicates::str::contains("could not finish adding the file");
    let retained = predicates::str::contains("Your original file is unchanged");
    let retry = predicates::str::contains("Otherwise, retry ager add");
    ager(&fixture)
        .args(["add", "secret.txt"])
        .assert()
        .code(EXIT_ERROR)
        .stderr(incomplete)
        .stderr(retained)
        .stderr(retry);
    assert_eq!(read(&fixture, "ager.yaml"), before);
    assert_eq!(read(&fixture, "secret.txt"), b"retained plaintext");
    assert_eq!(
        read(&fixture, ".gitignore"),
        b"secret.txt\n/ager-lock.yaml\n"
    );
    assert!(!root.join("secret.txt.age").exists());
    assert!(!root.join("ager-lock.yaml").exists());
    let writable = fs::Permissions::from_mode(0o644);
    fs::set_permissions(manifest, writable).expect("repair permissions");
    ager(&fixture)
        .args(["add", "secret.txt"])
        .assert()
        .code(EXIT_OK);
    assert_selected_hashes(&fixture, "secret.txt");
    assert_eq!(
        read(&fixture, ".gitignore"),
        b"secret.txt\n/ager-lock.yaml\n"
    );
}

#[test]
fn add_lock_write_failure_retains_registered_ciphertext_and_supports_recovery() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = encrypted_fixture();
    write(&fixture, "unmanaged.txt", b"new plaintext");
    let root = fixture.directory.path();
    let lock_path = root.join("ager-lock.yaml");
    let old_lock = read(&fixture, "ager-lock.yaml");
    let readonly = fs::Permissions::from_mode(0o444);
    fs::set_permissions(&lock_path, readonly).expect("make lock readonly");
    let incomplete = predicates::str::contains("could not finish adding the file");
    let recovery = predicates::str::contains("delete only its newly created .age file");
    ager(&fixture)
        .args(["add", "unmanaged.txt"])
        .assert()
        .code(EXIT_ERROR)
        .stderr(incomplete)
        .stderr(recovery);
    assert_eq!(read(&fixture, "unmanaged.txt"), b"new plaintext");
    assert!(root.join("unmanaged.txt.age").is_file());
    assert_eq!(read(&fixture, "ager-lock.yaml"), old_lock);
    let writable = fs::Permissions::from_mode(0o644);
    fs::set_permissions(lock_path, writable).expect("repair lock");
    remove(&fixture, "unmanaged.txt.age");
    ager(&fixture)
        .args(["encrypt", "unmanaged.txt"])
        .assert()
        .code(EXIT_OK);
    assert_selected_hashes(&fixture, "unmanaged.txt");
    let old: Lockfile = serde_yaml::from_slice(&old_lock).expect("old lock");
    for (key, hashes) in old.entries {
        assert_eq!(lock(&fixture).entries.get(&key), Some(&hashes));
    }
}

#[test]
fn add_preflight_errors_and_help() {
    for broken in ["identity.txt", "ager-lock.yaml"] {
        let fixture = fixture(&[]);
        write(&fixture, "secret.txt", b"plaintext");
        write(&fixture, broken, b"invalid: [");
        let names = tracked_files();
        let before = snapshot(&fixture, &names);
        ager(&fixture)
            .args(["add", "secret.txt"])
            .assert()
            .code(EXIT_ERROR);
        assert_eq!(snapshot(&fixture, &names), before);
    }
    let fixture = fixture(&[]);
    let description = predicates::str::contains("Add a file to ager and encrypt it");
    let usage = predicates::str::contains("<PATH>");
    ager(&fixture)
        .args(["add", "--help"])
        .assert()
        .code(EXIT_OK)
        .stdout(description)
        .stdout(usage);
    ager(&fixture)
        .args(["add", "--force", "secret.txt"])
        .assert()
        .code(EXIT_USAGE);
}

#[test]
fn command_help_uses_plain_language_and_explains_overwrites() {
    let fixture = fixture(&[]);
    let cases = [
        ("add", "File to add, relative to the current directory"),
        (
            "encrypt",
            "Overwrite the .age file if both copies changed or no previous state is recorded",
        ),
        (
            "decrypt",
            "Overwrite the local file, discarding local changes",
        ),
        ("init", "Set up ager in this Git repository"),
        ("status", "Show file encryption status"),
    ];
    for (command, expected) in cases {
        let description = predicates::str::contains(expected);
        ager(&fixture)
            .args([command, "--help"])
            .assert()
            .code(EXIT_OK)
            .stdout(description);
    }
}

#[test]
fn no_path_batch_roundtrip_restores_every_entry() {
    let fixture = encrypted_fixture();
    for name in ["secret.txt", "other.txt"] {
        remove(&fixture, name);
    }
    ager(&fixture).arg("decrypt").assert().code(EXIT_OK);
    assert_eq!(read(&fixture, "secret.txt"), b"original\0\xff\n");
    assert_eq!(read(&fixture, "other.txt"), b"unrelated");
    for name in ["secret.txt", "other.txt"] {
        assert_selected_hashes(&fixture, name);
    }
}
