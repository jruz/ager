use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use assert_cmd::assert::OutputAssertExt as _;
use sha2::Digest as _;

const EXIT_ERROR: i32 = 1;
const EXIT_OK: i32 = 0;

fn git(root: &Path, args: &[&str]) {
    Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .current_dir(root)
        .assert()
        .success();
}

fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    fs::write(path, content).expect("write fixture");
}

fn remove(root: &Path, name: &str) {
    let path = root.join(name);
    fs::remove_file(path).expect("remove fixture");
}

fn hash(data: &[u8]) -> String {
    let digest = sha2::Sha256::digest(data);
    let initial = String::new();
    digest.iter().fold(initial, |mut output, byte| {
        write!(output, "{byte:02x}").expect("format hash");
        output
    })
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    git(root, &["init"]);
    write(root, "ager.yaml", "entries:\n  - example.txt\n");
    write(root, ".gitignore", "/ager-lock.yaml\n/example.txt\n");
    write(root, "example.txt", "plain");
    write(root, "example.txt.age", "encrypted");
    let plain_hash = hash(b"plain");
    let age_hash = hash(b"encrypted");
    let lock = format!(
        "entries:\n  example.txt:\n    plain_hash: {plain_hash}\n    age_hash: {age_hash}\n"
    );
    write(root, "ager-lock.yaml", &lock);
    dir
}

fn check(root: &Path, code: i32, message: &str) {
    let binary = assert_cmd::cargo::cargo_bin!("ager");
    let expected = predicates::str::contains(message);
    Command::new(binary)
        .arg("pre-commit")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(root)
        .assert()
        .code(code)
        .stdout(expected)
        .stderr("");
}

#[test]
fn healthy_pre_commit_is_silent() {
    let dir = fixture();
    let root = dir.path();
    let binary = assert_cmd::cargo::cargo_bin!("ager");
    Command::new(binary)
        .arg("pre-commit")
        .current_dir(root)
        .assert()
        .success()
        .stdout("")
        .stderr("");
}

#[test]
fn ignored_plaintext_changes_block_unrelated_commits() {
    let dir = fixture();
    let root = dir.path();
    write(root, "example.txt", "changed plain");
    write(root, "unrelated.txt", "unrelated");
    git(root, &["add", "unrelated.txt"]);
    check(
        root,
        EXIT_ERROR,
        "local changes are not encrypted; run ager encrypt before committing",
    );
}

#[test]
fn conflicts_block_commits() {
    let dir = fixture();
    let root = dir.path();
    write(root, "example.txt", "changed plain");
    write(root, "example.txt.age", "changed encrypted");
    check(root, EXIT_ERROR, "both copies changed");
}

#[test]
fn decryption_only_warns() {
    let dir = fixture();
    let root = dir.path();
    write(root, "example.txt.age", "changed encrypted");
    check(
        root,
        EXIT_OK,
        "warning: example.txt: encrypted copy changed; run ager decrypt",
    );
    remove(root, "example.txt");
    check(
        root,
        EXIT_OK,
        "warning: example.txt: encrypted copy changed; run ager decrypt",
    );
}

#[test]
fn staged_plaintext_blocks_even_when_copies_are_current() {
    let dir = fixture();
    let root = dir.path();
    git(root, &["add", "--force", "example.txt"]);
    check(
        root,
        EXIT_ERROR,
        "example.txt is plaintext in the Git index",
    );
}

#[test]
fn staged_lock_blocks_commits() {
    let dir = fixture();
    let root = dir.path();
    git(root, &["add", "--force", "ager-lock.yaml"]);
    check(root, EXIT_ERROR, "ager-lock.yaml is in the Git index");
}

#[test]
fn missing_ciphertext_blocks_commits() {
    let dir = fixture();
    let root = dir.path();
    remove(root, "example.txt.age");
    check(root, EXIT_ERROR, "local changes are not encrypted");
}

#[test]
fn unknown_or_missing_state_warns_without_blocking() {
    let dir = fixture();
    let root = dir.path();
    remove(root, "ager-lock.yaml");
    check(root, EXIT_OK, "warning: example.txt: no saved state");
    remove(root, "example.txt");
    remove(root, "example.txt.age");
    check(root, EXIT_OK, "warning: example.txt: neither copy exists");
}

#[test]
fn unignored_local_files_warn_without_blocking() {
    let dir = fixture();
    let root = dir.path();
    write(root, ".gitignore", "");
    check(root, EXIT_OK, "warning: ager-lock.yaml is not ignored");
    check(root, EXIT_OK, "warning: example.txt is not ignored");
}
