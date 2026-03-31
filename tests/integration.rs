use std::fs;
use std::process::Command;

use age::secrecy::ExposeSecret as _;
use assert_cmd::assert::OutputAssertExt as _;
use predicates::prelude::PredicateBooleanExt as _;
use predicates::str::contains;

fn ager() -> Command {
    Command::new(assert_cmd::cargo::cargo_bin!("ager"))
}

fn ager_with_identity(config_dir: &std::path::Path) -> Command {
    let mut cmd = ager();
    cmd.env("XDG_CONFIG_HOME", config_dir);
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
    let config_dir = dir.join(".config");
    let sops_dir = config_dir.join("sops/age");
    fs::create_dir_all(&sops_dir).expect("mkdir sops/age");
    fs::write(sops_dir.join("keys.txt"), line).expect("write identity");
    config_dir
}

fn write_manifest(dir: &std::path::Path, entries: &[&str]) {
    let yaml_entries: Vec<String> = entries.iter().map(|entry| format!("  - {entry}")).collect();
    let content = if entries.is_empty() {
        "entries: []\n".to_string()
    } else {
        format!("entries:\n{}\n", yaml_entries.join("\n"))
    };
    fs::write(dir.join("ager.yaml"), content).expect("write manifest");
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
                .and(contains("\u{2713} ager.yaml"))
                .and(contains("\u{2713} pre-commit"))
                .and(contains("\u{2713} post-merge")),
        );

    assert!(dir.path().join("ager.yaml").exists());
    assert!(dir.path().join(".git/hooks/pre-commit").exists());
    assert!(dir.path().join(".git/hooks/post-merge").exists());

    let pre_commit = fs::read_to_string(dir.path().join(".git/hooks/pre-commit")).expect("read");
    assert!(pre_commit.contains("ager status"));
    assert!(!pre_commit.contains("ager encrypt"));

    let post_merge = fs::read_to_string(dir.path().join(".git/hooks/post-merge")).expect("read");
    assert!(post_merge.contains("ager status"));
}

#[test]
fn init_writes_canonical_identity_to_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let config_dir = write_identity(dir.path());
    let canonical_key = config_dir
        .join("sops/age/keys.txt")
        .canonicalize()
        .expect("canonicalize");
    let dirty_config = config_dir.join("sops").join("..").join("sops").join("..");

    ager_with_identity(&dirty_config)
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success();

    let config_content = fs::read_to_string(dir.path().join("ager.yaml")).expect("read config");
    assert!(
        config_content.contains(&canonical_key.display().to_string()),
        "expected canonical identity path in ager.yaml, got: {config_content}"
    );
}

#[test]
fn init_fails_when_project_identity_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());

    let config = "identity: /nonexistent/keys.txt\nentries: []\n";
    fs::write(dir.path().join("ager.yaml"), config).expect("write config");

    ager()
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(contains("identity file not found").and(contains("ager.yaml")));
}

#[test]
fn init_fails_when_no_identity_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());

    ager()
        .env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(contains("no age identity file found"));
}

#[test]
fn init_writes_tilde_identity_to_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let sops_dir = dir.path().join(".config/sops/age");
    fs::create_dir_all(&sops_dir).expect("mkdir");
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    fs::write(sops_dir.join("keys.txt"), line).expect("write");

    ager()
        .env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success();

    let config_content = fs::read_to_string(dir.path().join("ager.yaml")).expect("read config");
    assert!(
        config_content.contains("~/.config/sops/age/keys.txt"),
        "expected tilde identity path in ager.yaml, got: {config_content}"
    );
}

#[test]
fn init_discovers_identity_from_default_sops_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let sops_dir = dir.path().join(".config/sops/age");
    fs::create_dir_all(&sops_dir).expect("mkdir");
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    fs::write(sops_dir.join("keys.txt"), line).expect("write");

    ager()
        .env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("valid encryption key").and(contains("sops/age/keys.txt")));
}

#[test]
fn init_discovers_identity_from_xdg_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let xdg_dir = dir.path().join("custom-config/sops/age");
    fs::create_dir_all(&xdg_dir).expect("mkdir");
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    fs::write(xdg_dir.join("keys.txt"), line).expect("write");

    ager()
        .env("XDG_CONFIG_HOME", dir.path().join("custom-config"))
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("valid encryption key").and(contains("custom-config/sops/age/keys.txt")));
}

#[test]
fn init_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    fs::write(dir.path().join("ager.yaml"), "entries: []\n").expect("write");
    let hooks_dir = dir.path().join(".git/hooks");
    fs::create_dir_all(&hooks_dir).expect("mkdir");
    fs::write(hooks_dir.join("pre-commit"), "#!/bin/sh\necho existing\n").expect("write");

    ager_with_identity(&identity)
        .arg("init")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(
            contains("\u{2713} ager.yaml (already exists)")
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
        .failure()
        .stdout(contains(
            "error: missing.txt not found, remove from ager.yaml",
        ));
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
        .failure()
        .stdout(contains(
            "error: missing.txt not encrypted, run ager encrypt",
        ));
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
fn status_all_good() {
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
        .stdout(
            contains("secret.txt")
                .and(contains("ok"))
                .and(contains("gitignored")),
        );
}

#[test]
fn status_missing_encrypted() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("needs encrypt"));
}

#[test]
fn status_not_gitignored() {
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
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("secret.txt"));
}

#[test]
fn status_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");
    fs::write(dir.path().join("secret.txt.age"), "age data").expect("write");
    fs::write(dir.path().join(".gitignore"), "secret.txt\n").expect("write");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("no lock entry"));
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
        .success();
}

#[test]
fn status_tracked_file_shows_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");

    Command::new("git")
        .args(["add", "secret.txt"])
        .current_dir(dir.path())
        .output()
        .expect("git add");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("error: secret.txt: tracked by git"));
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

#[test]
fn encrypt_decrypt_with_project_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let config_dir = write_identity(dir.path());
    let key_path = config_dir.join("sops/age/keys.txt");

    let config = format!(
        "identity: {}\nentries:\n  - secret.txt\n",
        key_path.display()
    );
    fs::write(dir.path().join("ager.yaml"), config).expect("write config");
    fs::write(dir.path().join("secret.txt"), "project identity data").expect("write");

    ager()
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));

    fs::remove_file(dir.path().join("secret.txt")).expect("remove plaintext");

    ager()
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "project identity data");
}

#[test]
fn encrypt_decrypt_with_tilde_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let config_dir = write_identity(dir.path());
    let key_path = config_dir.join("sops/age/keys.txt");

    let relative = key_path.strip_prefix(dir.path()).expect("strip prefix");
    let tilde_path = format!("~/{}", relative.display());

    let config = format!("identity: {tilde_path}\nentries:\n  - secret.txt\n",);
    fs::write(dir.path().join("ager.yaml"), config).expect("write config");
    fs::write(dir.path().join("secret.txt"), "tilde identity data").expect("write");

    ager()
        .env("HOME", dir.path())
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));

    fs::remove_file(dir.path().join("secret.txt")).expect("remove plaintext");

    ager()
        .env("HOME", dir.path())
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "tilde identity data");
}

#[test]
fn encrypt_creates_lockfile_with_hashes() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "lockfile data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let lockfile = fs::read_to_string(dir.path().join("ager-lock.yaml")).expect("read lockfile");
    assert!(lockfile.contains("secret.txt"));
    assert!(lockfile.len() > 70);
}

#[test]
fn decrypt_creates_lockfile_with_hashes() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "lockfile data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::remove_file(dir.path().join("ager-lock.yaml")).expect("remove lockfile");
    fs::remove_file(dir.path().join("secret.txt")).expect("remove plaintext");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let lockfile = fs::read_to_string(dir.path().join("ager-lock.yaml")).expect("read lockfile");
    assert!(lockfile.contains("secret.txt"));
}

#[test]
fn encrypt_lockfile_hash_changes_with_content() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "version1").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let lock1 = fs::read_to_string(dir.path().join("ager-lock.yaml")).expect("read");

    fs::write(dir.path().join("secret.txt"), "version2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let lock2 = fs::read_to_string(dir.path().join("ager-lock.yaml")).expect("read");
    assert_ne!(lock1, lock2);
}

#[test]
fn encrypt_errors_when_age_exists_but_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "data").expect("write");
    fs::write(dir.path().join("secret.txt.age"), "fake age data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains(
            "error: secret.txt no lock entry, run ager decrypt",
        ));
}

#[test]
fn encrypt_errors_when_age_changed_externally() {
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

    fs::write(dir.path().join("secret.txt.age"), "tampered age data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains(
            "error: secret.txt.age changed externally, run ager decrypt",
        ));
}

#[test]
fn encrypt_force_resolves_both_changed() {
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

    fs::write(dir.path().join("secret.txt"), "modified plain").expect("write");
    fs::write(dir.path().join("secret.txt.age"), "tampered age").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("error: secret.txt both changed, use --force"));

    ager_with_identity(&identity)
        .args(["encrypt", "--force"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));
}

#[test]
fn decrypt_errors_when_no_lock_entry() {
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

    fs::remove_file(dir.path().join("ager-lock.yaml")).expect("remove lockfile");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains(
            "error: secret.txt no lock entry, run ager encrypt",
        ));
}

#[test]
fn decrypt_skips_when_both_unchanged() {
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

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("unchanged: secret.txt"));
}

#[test]
fn decrypt_errors_when_plain_changed() {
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

    fs::write(dir.path().join("secret.txt"), "modified locally").expect("write");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains(
            "error: secret.txt plain changed, run ager encrypt",
        ));
}

#[test]
fn decrypt_force_resolves_plain_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "original").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::write(dir.path().join("secret.txt"), "modified locally").expect("write");

    ager_with_identity(&identity)
        .args(["decrypt", "--force"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "original");
}

#[test]
fn decrypt_force_resolves_both_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "version1").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let old_age = fs::read(dir.path().join("secret.txt.age")).expect("read");

    fs::write(dir.path().join("secret.txt"), "version2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::write(dir.path().join("secret.txt.age"), &old_age).expect("restore old age");
    fs::write(dir.path().join("secret.txt"), "version3").expect("write");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("error: secret.txt both changed, use --force"));

    ager_with_identity(&identity)
        .args(["decrypt", "--force"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "version1");
}

#[test]
fn status_gitignored_by_folder_pattern() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    fs::create_dir_all(dir.path().join("secrets")).expect("mkdir");
    write_manifest(dir.path(), &["secrets/key.txt"]);
    fs::write(dir.path().join("secrets/key.txt"), "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::write(dir.path().join(".gitignore"), "secrets/\n").expect("write gitignore");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("secrets/key.txt").and(contains("gitignored")));
}

#[test]
fn status_gitignored_by_glob_pattern() {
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

    fs::write(dir.path().join(".gitignore"), "*.txt\n").expect("write gitignore");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("secret.txt").and(contains("gitignored")));
}

#[test]
fn status_needs_encrypt_when_plain_changed() {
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

    fs::write(dir.path().join("secret.txt"), "modified data").expect("write");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("needs encrypt"));
}

#[test]
fn status_needs_decrypt_when_age_changed() {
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

    fs::write(dir.path().join("secret.txt"), "other data").expect("write plain");

    ager_with_identity(&identity)
        .arg("encrypt")
        .args(["--force"])
        .current_dir(dir.path())
        .assert()
        .success();

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::write(dir.path().join("secret.txt.age"), "different age bytes").expect("write age");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("needs decrypt"));
}

#[test]
fn status_conflict_when_both_changed() {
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

    fs::write(dir.path().join("secret.txt"), "modified plain").expect("write plain");
    fs::write(dir.path().join("secret.txt.age"), "modified age").expect("write age");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("conflict"));
}

#[test]
fn encrypt_force_resolves_no_lock_entry() {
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

    fs::remove_file(dir.path().join("ager-lock.yaml")).expect("remove lockfile");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains(
            "error: secret.txt no lock entry, run ager decrypt",
        ));

    ager_with_identity(&identity)
        .args(["encrypt", "--force"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("encrypted: secret.txt"));
}

#[test]
fn decrypt_force_resolves_no_lock_entry() {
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

    fs::remove_file(dir.path().join("ager-lock.yaml")).expect("remove lockfile");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains(
            "error: secret.txt no lock entry, run ager encrypt",
        ));

    ager_with_identity(&identity)
        .args(["decrypt", "--force"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));
}

#[test]
fn decrypt_re_decrypts_when_age_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);
    fs::write(dir.path().join("secret.txt"), "version1").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let age_v1 = fs::read(dir.path().join("secret.txt.age")).expect("read");

    fs::write(dir.path().join("secret.txt"), "version2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    fs::write(dir.path().join("secret.txt.age"), &age_v1).expect("restore old age");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "version1");
}

#[test]
fn status_needs_decrypt_when_plain_missing() {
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

    fs::remove_file(dir.path().join("secret.txt")).expect("remove plaintext");

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("needs decrypt"));
}

#[test]
fn decrypt_force_does_not_modify_age_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    let identity = write_identity(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);

    fs::write(dir.path().join("secret.txt"), "original").expect("write");
    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let lockfile_v1 = fs::read(dir.path().join("ager-lock.yaml")).expect("read lockfile");

    fs::write(dir.path().join("secret.txt"), "remote version").expect("write");
    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success();

    let age_v2 = fs::read(dir.path().join("secret.txt.age")).expect("read age v2");

    fs::write(dir.path().join("ager-lock.yaml"), &lockfile_v1).expect("restore lockfile");
    fs::write(dir.path().join("secret.txt"), "local edit").expect("local modification");
    fs::write(dir.path().join("secret.txt.age"), &age_v2).expect("simulate pull");

    let age_before = fs::read(dir.path().join("secret.txt.age")).expect("read age before");

    ager_with_identity(&identity)
        .args(["decrypt", "--force"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("decrypted: secret.txt"));

    let age_after = fs::read(dir.path().join("secret.txt.age")).expect("read age after");
    assert_eq!(
        age_before, age_after,
        ".age file should not be modified by decrypt"
    );

    let content = fs::read_to_string(dir.path().join("secret.txt")).expect("read");
    assert_eq!(content, "remote version");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(contains("unchanged: secret.txt"));

    let age_after_encrypt =
        fs::read(dir.path().join("secret.txt.age")).expect("read age after encrypt");
    assert_eq!(
        age_before, age_after_encrypt,
        ".age file should not change after encrypt either"
    );
}

#[test]
fn status_missing_when_neither_file_exists() {
    let dir = tempfile::tempdir().expect("tempdir");
    git_init(dir.path());
    write_manifest(dir.path(), &["secret.txt"]);

    ager()
        .arg("status")
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(contains("missing"));
}
