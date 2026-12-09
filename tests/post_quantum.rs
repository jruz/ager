use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use age::secrecy::ExposeSecret as _;
use assert_cmd::assert::OutputAssertExt as _;
use sha2::Digest as _;

const EXIT_ERROR: i32 = 1;
const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
const LEGACY_KEY: &str = include_str!("fixtures/public-test-legacy-identity.txt");
const LEGACY_CIPHERTEXT: &[u8] = include_bytes!("fixtures/public-test-legacy.txt.age");
const LEGACY_PLAINTEXT: &[u8] = b"Public legacy migration test plaintext.\n";
const REPOSITORY_FILES: [&str; 8] = [
    "ager.yaml",
    "ager-lock.yaml",
    ".gitignore",
    "secret.txt",
    "secret.txt.age",
    "other.txt",
    "other.txt.age",
    "unmanaged.txt.age",
];

struct Fixture {
    directory: tempfile::TempDir,
    identity: age::pq::Identity,
}

#[derive(serde::Serialize)]
struct Manifest<'config> {
    entries: &'config [&'config str],
    identity: &'config Path,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
struct EntryHashes {
    age_hash: String,
    plain_hash: String,
}

#[derive(serde::Deserialize)]
struct Lockfile {
    entries: BTreeMap<String, EntryHashes>,
}

#[derive(Clone, Copy, Debug)]
enum Conflict {
    BothChanged,
    CiphertextChanged,
    MissingLock,
    MissingSource,
}

fn fixture(entries: &[&str]) -> Fixture {
    let directory = tempfile::tempdir().expect("temporary repository");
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
    let identity = age::pq::Identity::generate();
    let identity_path = root.join("identity.txt");
    let encoded = identity.to_string();
    let secret = encoded.expose_secret();
    fs::write(&identity_path, secret).expect("generated PQ test identity");
    let manifest = Manifest {
        entries,
        identity: &identity_path,
    };
    let manifest = serde_yaml::to_string(&manifest).expect("serialize manifest");
    let manifest_path = root.join("ager.yaml");
    fs::write(manifest_path, manifest).expect("write manifest");
    Fixture {
        directory,
        identity,
    }
}

fn ager(fixture: &Fixture) -> Command {
    let root = fixture.directory.path();
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("ager"));
    let config = root.join("absent-config");
    command.current_dir(root).env("XDG_CONFIG_HOME", config);
    command
}

fn write(fixture: &Fixture, name: &str, bytes: &[u8]) {
    let path = fixture.directory.path().join(name);
    fs::write(path, bytes).expect("write test file");
}

fn read(fixture: &Fixture, name: &str) -> Vec<u8> {
    let path = fixture.directory.path().join(name);
    fs::read(path).expect("read test file")
}

fn remove(fixture: &Fixture, name: &str) {
    let path = fixture.directory.path().join(name);
    fs::remove_file(path).expect("remove test file");
}

fn mixed_identity(fixture: &Fixture, legacy_first: bool) {
    let encoded = fixture.identity.to_string();
    let pq = encoded.expose_secret();
    let combined = if legacy_first {
        format!("{LEGACY_KEY}\n{pq}\n")
    } else {
        format!("{pq}\n{LEGACY_KEY}\n")
    };
    let bytes = combined.as_bytes();
    write(fixture, "identity.txt", bytes);
}

fn legacy_identity() -> age::x25519::Identity {
    LEGACY_KEY
        .lines()
        .find(|line| line.starts_with("AGE-SECRET-KEY-1"))
        .expect("public legacy test key")
        .parse()
        .expect("parse public legacy identity")
}

fn snapshot(fixture: &Fixture) -> BTreeMap<String, Option<Vec<u8>>> {
    REPOSITORY_FILES
        .iter()
        .map(|name| {
            let path = fixture.directory.path().join(name);
            let name = (*name).to_string();
            match fs::read(path) {
                Ok(bytes) => {
                    let bytes = Some(bytes);
                    Ok((name, bytes))
                }
                Err(error) => {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        return Ok((name, None));
                    }
                    Err(error)
                }
            }
        })
        .collect::<Result<BTreeMap<_, _>, std::io::Error>>()
        .expect("snapshot repository bytes")
}

fn hashes(fixture: &Fixture, name: &str) -> EntryHashes {
    let bytes = read(fixture, "ager-lock.yaml");
    let lock: Lockfile = serde_yaml::from_slice(&bytes).expect("parse lockfile");
    lock.entries.get(name).expect("entry hashes").clone()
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

fn assert_hashes(fixture: &Fixture, name: &str) {
    let recorded = hashes(fixture, name);
    assert_eq!(
        recorded.plain_hash,
        hash(&read(fixture, name)),
        "plaintext hash"
    );
    let ciphertext = read(fixture, &format!("{name}.age"));
    assert_eq!(recorded.age_hash, hash(&ciphertext), "ciphertext hash");
}

fn assert_pq_only(fixture: &Fixture, name: &str, expected: &[u8]) {
    let ciphertext = read(fixture, &format!("{name}.age"));
    let decrypted =
        age::decrypt(&fixture.identity, &ciphertext).expect("independent PQ decryption");
    assert_eq!(
        decrypted, expected,
        "PQ recipient decrypts the source bytes"
    );
    let legacy = legacy_identity();
    assert!(
        matches!(
            age::decrypt(&legacy, &ciphertext),
            Err(age::DecryptError::NoMatchingKeys)
        ),
        "legacy recipient is excluded from new ciphertext"
    );
    assert_hashes(fixture, name);
}

fn migration_fixture() -> Fixture {
    let fixture = fixture(&["secret.txt", "other.txt"]);
    write(&fixture, "other.txt", b"unrelated plaintext");
    ager(&fixture)
        .args(["encrypt", "other.txt"])
        .assert()
        .code(EXIT_OK);
    mixed_identity(&fixture, true);
    write(&fixture, "secret.txt.age", LEGACY_CIPHERTEXT);
    ager(&fixture)
        .args(["decrypt", "secret.txt"])
        .assert()
        .code(EXIT_OK);
    assert_eq!(
        read(&fixture, "secret.txt"),
        LEGACY_PLAINTEXT,
        "legacy ciphertext is ready for migration"
    );
    fixture
}

#[test]
fn legacy_ciphertext_decrypts_with_legacy_only_and_mixed_identity_files() {
    for mixed in [false, true] {
        let fixture = fixture(&["secret.txt"]);
        if mixed {
            mixed_identity(&fixture, false);
        } else {
            let legacy_key = LEGACY_KEY.as_bytes();
            write(&fixture, "identity.txt", legacy_key);
        }
        write(&fixture, "secret.txt.age", LEGACY_CIPHERTEXT);
        ager(&fixture)
            .args(["decrypt", "secret.txt.age"])
            .assert()
            .code(EXIT_OK);
        assert_eq!(read(&fixture, "secret.txt"), LEGACY_PLAINTEXT);
        assert_eq!(read(&fixture, "secret.txt.age"), LEGACY_CIPHERTEXT);
        assert_hashes(&fixture, "secret.txt");
    }
}

#[test]
fn pq_add_and_encrypt_roundtrip_through_cli_and_independent_decryption() {
    for operation in ["add", "encrypt"] {
        let entries: &[&str] = if operation == "add" {
            &[]
        } else {
            &["secret.txt"]
        };
        let fixture = fixture(entries);
        write(&fixture, "secret.txt", b"PQ plaintext\0\xff\n");
        ager(&fixture)
            .args([operation, "secret.txt"])
            .assert()
            .code(EXIT_OK);
        assert_pq_only(&fixture, "secret.txt", b"PQ plaintext\0\xff\n");
        remove(&fixture, "secret.txt");
        ager(&fixture)
            .args(["decrypt", "secret.txt"])
            .assert()
            .code(EXIT_OK);
        assert_eq!(read(&fixture, "secret.txt"), b"PQ plaintext\0\xff\n");
        assert_hashes(&fixture, "secret.txt");
    }
}

#[test]
fn mixed_identity_add_and_encrypt_warn_and_exclude_legacy_recipients() {
    for operation in ["add", "encrypt"] {
        for legacy_first in [false, true] {
            let entries: &[&str] = if operation == "add" {
                &[]
            } else {
                &["secret.txt"]
            };
            let fixture = fixture(entries);
            mixed_identity(&fixture, legacy_first);
            write(&fixture, "secret.txt", b"PQ only");
            let warning = predicates::str::contains("warning:");
            let decrypt_only = predicates::str::contains("decrypt-only");
            let pq = predicates::str::contains("post-quantum");
            ager(&fixture)
                .args([operation, "secret.txt"])
                .assert()
                .code(EXIT_OK)
                .stderr(warning)
                .stderr(decrypt_only)
                .stderr(pq);
            assert_pq_only(&fixture, "secret.txt", b"PQ only");
        }
    }
}

#[test]
fn legacy_only_add_and_encrypt_fail_before_any_repository_writes() {
    for args in [
        vec!["add", "unmanaged.txt"],
        vec!["encrypt"],
        vec!["encrypt", "secret.txt"],
        vec!["encrypt", "--reencrypt", "secret.txt", "--force"],
    ] {
        let fixture = migration_fixture();
        let legacy_key = LEGACY_KEY.as_bytes();
        write(&fixture, "identity.txt", legacy_key);
        write(&fixture, "secret.txt", LEGACY_PLAINTEXT);
        write(&fixture, "other.txt", b"other plaintext");
        write(&fixture, "unmanaged.txt", b"unmanaged plaintext");
        let before = snapshot(&fixture);
        let pq = predicates::str::contains("post-quantum");
        let generate = predicates::str::contains("age-keygen -pq");
        ager(&fixture)
            .args(&args)
            .assert()
            .code(EXIT_ERROR)
            .stderr(pq)
            .stderr(generate);
        assert_eq!(snapshot(&fixture), before, "args: {args:?}");
        assert_eq!(read(&fixture, "unmanaged.txt"), b"unmanaged plaintext");
    }
}

#[test]
fn malformed_identity_errors_do_not_echo_secret_material_or_write_files() {
    for operation in ["add", "encrypt", "decrypt"] {
        for malformed in [
            "AGE-SECRET-KEY-PQ-1PUBLIC-TEST-INVALID-CHECKSUM",
            "AGE-SECRET-KEY-1PUBLIC-TEST-INVALID-CHECKSUM",
        ] {
            let fixture = fixture(&["secret.txt"]);
            let encoded = fixture.identity.to_string();
            let valid = encoded.expose_secret();
            let combined = format!("{valid}\n{malformed}\n");
            let bytes = combined.as_bytes();
            write(&fixture, "identity.txt", bytes);
            write(&fixture, "secret.txt", b"plaintext");
            write(&fixture, "unmanaged.txt", b"unmanaged plaintext");
            write(&fixture, "secret.txt.age", LEGACY_CIPHERTEXT);
            let before = snapshot(&fixture);
            let name = if operation == "add" {
                "unmanaged.txt"
            } else {
                "secret.txt"
            };
            let assertion = ager(&fixture)
                .args([operation, name])
                .assert()
                .code(EXIT_ERROR);
            let output = assertion.get_output();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            for secret in [valid, malformed] {
                assert!(!stdout.contains(secret));
                assert!(!stderr.contains(secret));
            }
            assert_eq!(snapshot(&fixture), before);
        }
    }
}

#[test]
fn targeted_reencryption_migrates_legacy_and_preserves_unselected_files_and_hashes() {
    let fixture = migration_fixture();
    let other_plain = read(&fixture, "other.txt");
    let other_cipher = read(&fixture, "other.txt.age");
    let other_hashes = hashes(&fixture, "other.txt");
    let manifest = read(&fixture, "ager.yaml");
    ager(&fixture)
        .args(["encrypt", "secret.txt"])
        .assert()
        .code(EXIT_OK);
    assert_eq!(read(&fixture, "secret.txt.age"), LEGACY_CIPHERTEXT);
    for _ in [false, true] {
        let previous = read(&fixture, "secret.txt.age");
        let overwritten =
            predicates::str::contains("reencrypted: secret.txt.age (plaintext kept: secret.txt)");
        ager(&fixture)
            .args(["encrypt", "--reencrypt", "secret.txt"])
            .assert()
            .code(EXIT_OK)
            .stdout(overwritten);
        assert_ne!(read(&fixture, "secret.txt.age"), previous);
        assert_pq_only(&fixture, "secret.txt", LEGACY_PLAINTEXT);
        assert_eq!(read(&fixture, "secret.txt"), LEGACY_PLAINTEXT);
        assert_eq!(read(&fixture, "other.txt"), other_plain);
        assert_eq!(read(&fixture, "other.txt.age"), other_cipher);
        assert_eq!(hashes(&fixture, "other.txt"), other_hashes);
        assert_eq!(read(&fixture, "ager.yaml"), manifest);
    }
}

#[test]
fn batch_reencryption_replaces_every_unchanged_ciphertext() {
    let fixture = migration_fixture();
    let previous = read(&fixture, "other.txt.age");
    ager(&fixture)
        .args(["encrypt", "--reencrypt"])
        .assert()
        .code(EXIT_OK);
    assert_ne!(read(&fixture, "other.txt.age"), previous);
    assert_pq_only(&fixture, "secret.txt", LEGACY_PLAINTEXT);
    assert_pq_only(&fixture, "other.txt", b"unrelated plaintext");
}

fn remote_ciphertext(recipient: &age::pq::Recipient) -> Vec<u8> {
    age::encrypt(recipient, b"remote plaintext").expect("independent PQ encryption")
}

fn apply_conflict(fixture: &Fixture, conflict: Conflict) {
    match conflict {
        Conflict::BothChanged | Conflict::CiphertextChanged => {
            let recipient = fixture.identity.to_public();
            let ciphertext = remote_ciphertext(&recipient);
            write(fixture, "secret.txt.age", &ciphertext);
            if matches!(conflict, Conflict::BothChanged) {
                write(fixture, "secret.txt", b"local plaintext");
            }
        }
        Conflict::MissingLock => remove(fixture, "ager-lock.yaml"),
        Conflict::MissingSource => remove(fixture, "secret.txt"),
    }
}

#[test]
fn reencryption_keeps_migration_conflict_rules_even_with_force() {
    for conflict in [
        Conflict::BothChanged,
        Conflict::CiphertextChanged,
        Conflict::MissingLock,
        Conflict::MissingSource,
    ] {
        for force in [false, true] {
            let fixture = migration_fixture();
            apply_conflict(&fixture, conflict);
            let mut before = snapshot(&fixture);
            let allowed =
                force && matches!(conflict, Conflict::BothChanged | Conflict::MissingLock);
            let mut command = ager(&fixture);
            command.args(["encrypt", "--reencrypt", "secret.txt"]);
            if force {
                command.arg("--force");
            }
            if allowed {
                command.assert().code(EXIT_OK);
                let expected = read(&fixture, "secret.txt");
                assert_pq_only(&fixture, "secret.txt", &expected);
            } else {
                command.assert().code(EXIT_ERROR);
                let mut after = snapshot(&fixture);
                if matches!(conflict, Conflict::MissingLock) {
                    let bytes = read(&fixture, "ager-lock.yaml");
                    let lock: Lockfile = serde_yaml::from_slice(&bytes).expect("empty local lock");
                    assert!(lock.entries.is_empty());
                    before.remove("ager-lock.yaml");
                    after.remove("ager-lock.yaml");
                }
                assert_eq!(after, before, "{conflict:?}, force: {force}");
            }
        }
    }
}

#[test]
fn reencrypt_help_describes_ciphertext_replacement_and_is_encrypt_only() {
    let fixture = fixture(&[]);
    let flag = predicates::str::contains("--reencrypt");
    let ciphertext = predicates::str::contains("PATH.age");
    let unchanged = predicates::str::contains("unchanged");
    let conflicts = predicates::str::contains("conflict checks");
    let path = predicates::str::contains("[PATH]");
    let history = predicates::str::contains("Git history");
    let rotation = predicates::str::contains("Rotate long-lived credentials");
    ager(&fixture)
        .args(["encrypt", "--help"])
        .assert()
        .code(EXIT_OK)
        .stdout(flag)
        .stdout(ciphertext)
        .stdout(unchanged)
        .stdout(conflicts)
        .stdout(path)
        .stdout(history)
        .stdout(rotation);
    for operation in ["add", "decrypt", "status"] {
        ager(&fixture)
            .args([operation, "--reencrypt"])
            .assert()
            .code(EXIT_USAGE);
    }
}
