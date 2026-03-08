use std::fs;
use std::process::Command;

use age::secrecy::ExposeSecret as _;
use assert_cmd::assert::OutputAssertExt as _;
use predicates::prelude::PredicateBooleanExt as _;
use predicates::str::contains;

fn ager() -> Command {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("ager"));
    cmd.env_remove("SOPS_AGE_KEY_FILE");
    cmd.env_remove("AGE_KEY_FILE");
    cmd
}

fn ager_with_identity(identity_path: &std::path::Path) -> Command {
    let mut cmd = ager();
    cmd.env("AGE_KEY_FILE", identity_path);
    cmd
}

fn git_init(dir: &std::path::Path) {
    Command::new("git")
        .args(["init"])
        .current_dir(dir)
        .output()
        .expect("git init");

    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(dir)
        .output()
        .expect("git config email");

    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(dir)
        .output()
        .expect("git config name");
}

fn write_identity(dir: &std::path::Path) -> std::path::PathBuf {
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    let path = dir.join("keys.txt");
    fs::write(&path, line).expect("write identity");
    path
}

fn write_manifest(dir: &std::path::Path, entries: &[&str]) {
    fs::write(dir.join(".ager"), entries.join("\n")).expect("write manifest");
}

#[test]
fn init_creates_manifest_and_hook() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());

    ager_with_identity(&identity)
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(
            contains("\u{2713} valid encryption key")
                .and(contains("\u{2713} .ager"))
                .and(contains("\u{2713} pre-commit")),
        );

    assert!(dir.path().join(".ager").exists());
    assert!(dir.path().join(".git/hooks/pre-commit").exists());

    let hook = fs::read_to_string(dir.path().join(".git/hooks/pre-commit")).expect("read");
    assert!(hook.contains("ager encrypt"));
    assert!(hook.contains("ager status"));
}

#[test]
fn init_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    fs::write(dir.path().join(".ager"), "").expect("write");
    let hooks_dir = dir.path().join(".git/hooks");
    fs::create_dir_all(&hooks_dir).expect("mkdir");
    fs::write(hooks_dir.join("pre-commit"), "#!/bin/sh\necho existing\n").expect("write");

    ager_with_identity(&identity)
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(
            contains("\u{2713} .ager (already exists)")
                .and(contains("\u{2713} pre-commit hook (already exists)")),
        );

    let hook = fs::read_to_string(hooks_dir.join("pre-commit")).expect("read");
    assert!(hook.contains("existing"));
}

#[test]
fn encrypt_and_decrypt_roundtrip() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "hello world").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));

    assert!(dir.path().join("secret.txt.age").exists());

    fs::remove_file(dir.path().join("secret.txt")).expect("remove plaintext");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "hello world");
}

#[test]
fn encrypt_adds_to_gitignore() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("gitignore: secret.txt"));

    let gitignore = fs::read_to_string(dir.path().join(".gitignore")).expect("read");
    assert!(gitignore.contains("secret.txt"));
}

#[test]
fn encrypt_skips_missing_plaintext() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["missing.txt"]);

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("skip: missing.txt"));
}

#[test]
fn decrypt_skips_missing_encrypted() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["missing.txt"]);

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("skip: missing.txt"));
}

#[test]
fn encrypt_multiple_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["a.txt", "b.txt"]);
    fs::write(dir.path().join("a.txt"), "aaa").expect("write");
    fs::write(dir.path().join("b.txt"), "bbb").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: a.txt").and(contains("encrypted: b.txt")));

    assert!(dir.path().join("a.txt.age").exists());
    assert!(dir.path().join("b.txt.age").exists());
}

#[test]
fn status_shows_plain_and_encrypted() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("secret.txt plain:yes encrypted:yes"));
}

#[test]
fn status_plain_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("secret.txt plain:yes encrypted:no"));
}

#[test]
fn status_encrypted_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::remove_file(dir.path().join("secret.txt")).expect("remove");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("secret.txt plain:no encrypted:yes"));
}

#[test]
fn status_empty_manifest() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &[]);

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout("\n");
}

#[test]
fn check_passes_when_encrypted_and_gitignored() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    ager()
        .arg("check")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("OK: secret.txt"));
}

#[test]
fn check_fails_missing_age_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager()
        .arg("check")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("FAIL: secret.txt").and(contains("no .age file")));
}

#[test]
fn check_fails_not_gitignored() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::write(dir.path().join(".gitignore"), "").expect("clear gitignore");

    ager()
        .arg("check")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("FAIL: secret.txt").and(contains("not gitignored")));
}

#[test]
fn check_fails_invalid_age_data() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");
    fs::write(dir.path().join("secret.txt.age"), "not valid age data").expect("write");
    fs::write(dir.path().join(".gitignore"), "secret.txt\n").expect("write");

    ager()
        .arg("check")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("FAIL: secret.txt").and(contains("invalid .age data")));
}

#[test]
fn fails_outside_git_repo() {
    let dir = tempfile::tempdir().expect("tempdir");

    ager()
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(contains("error:"));
}

#[test]
fn no_subcommand_shows_help() {
    ager().assert().failure();
}

#[test]
fn decrypt_roundtrip_preserves_binary_content() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["data.bin"]);

    let binary_data: Vec<u8> = (0..=255).collect();
    fs::write(dir.path().join("data.bin"), &binary_data).expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::remove_file(dir.path().join("data.bin")).expect("remove");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let restored = fs::read(dir.path().join("data.bin")).expect("read");
    assert_eq!(restored, binary_data);
}

#[test]
fn encrypt_skips_unchanged_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));

    let age_before = fs::read(dir.path().join("secret.txt.age")).expect("read");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("unchanged: secret.txt"));

    let age_after = fs::read(dir.path().join("secret.txt.age")).expect("read");
    assert_eq!(age_before, age_after);
}

#[test]
fn encrypt_re_encrypts_changed_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));

    fs::write(dir.path().join("secret.txt"), "modified").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));
}

#[test]
fn encrypt_does_not_duplicate_gitignore_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("gitignore: secret.txt"));

    fs::write(dir.path().join("secret.txt"), "data2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt").and(contains("gitignore:").not()));

    let gitignore = fs::read_to_string(dir.path().join(".gitignore")).expect("read");
    assert_eq!(gitignore.matches("secret.txt").count(), 1);
}
