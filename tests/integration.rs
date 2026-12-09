use std::fs;
use std::os::unix::fs::PermissionsExt as _;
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
    let keys_path = sops_dir.join("keys.txt");
    fs::write(&keys_path, line).expect("write identity");
    config_dir
}

fn write_manifest(dir: &std::path::Path, entries: &[&str]) {
    let yaml_entries: Vec<String> = entries.iter().map(|entry| format!("  - {entry}")).collect();
    let content = if entries.is_empty() {
        "entries: []\n".to_string()
    } else {
        format!("entries:\n{}\n", yaml_entries.join("\n"))
    };
    let manifest_path = dir.join("ager.yaml");
    fs::write(&manifest_path, content).expect("write manifest");
}

#[test]
fn version_flags_work_outside_git_and_preserve_build_metadata() {
    let dir = tempfile::tempdir().expect("tempdir");
    let expected = concat!(
        "ager \nversion: ",
        env!("CARGO_PKG_VERSION"),
        "\nrevision: ",
        env!("REVISION"),
        "\nbuild-time: ",
        env!("BUILD_TIME"),
        "\n",
    );
    let directory = dir.path();
    for flag in ["--version", "-V"] {
        ager()
            .arg(flag)
            .current_dir(directory)
            .assert()
            .success()
            .stdout(expected)
            .stderr("");
    }
}

#[test]
fn init_creates_manifest_and_hooks() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);

    let has_key = contains("\u{2713} valid encryption key");
    let has_yaml = contains("\u{2713} ager.yaml");
    let has_pre_commit = contains("\u{2713} pre-commit");
    let has_post_merge = contains("\u{2713} post-merge");
    let has_post_rewrite = contains("\u{2713} post-rewrite");
    let pred = has_key
        .and(has_yaml)
        .and(has_pre_commit)
        .and(has_post_merge)
        .and(has_post_rewrite);
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("init")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let manifest_path = dir_path.join("ager.yaml");
    let pre_commit_path = dir_path.join(".git/hooks/pre-commit");
    let post_merge_path = dir_path.join(".git/hooks/post-merge");

    assert!(manifest_path.exists());
    assert!(pre_commit_path.exists());
    assert!(post_merge_path.exists());

    let pre_commit = fs::read_to_string(&pre_commit_path).expect("read");
    assert!(pre_commit.contains("ager pre-commit"));
    assert!(!pre_commit.contains("ager encrypt"));

    let post_merge = fs::read_to_string(&post_merge_path).expect("read");
    assert!(post_merge.contains("ager hook-status"));

    let post_rewrite_path = dir_path.join(".git/hooks/post-rewrite");
    let post_rewrite = fs::read_to_string(&post_rewrite_path).expect("read");
    assert!(post_rewrite.contains("ager hook-status"));
    let permissions = fs::metadata(&post_rewrite_path)
        .expect("metadata")
        .permissions();
    assert_eq!(permissions.mode() & 0o777, 0o755);
}

#[test]
fn post_rewrite_reports_status_only_after_rebase() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    git_init(root);
    let identity = write_identity(root);
    ager_with_identity(&identity)
        .arg("init")
        .current_dir(root)
        .assert()
        .success();

    let stub = root.join("ager");
    fs::write(&stub, "#!/bin/sh\nprintf '%s\\n' \"$*\"\n").expect("write stub");
    let permissions = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&stub, permissions).expect("chmod stub");
    let hook = root.join(".git/hooks/post-rewrite");

    Command::new(&hook)
        .arg("rebase")
        .env("PATH", root)
        .current_dir(root)
        .assert()
        .success()
        .stdout("hook-status\n");
    Command::new(&hook)
        .arg("amend")
        .env("PATH", root)
        .current_dir(root)
        .assert()
        .success()
        .stdout("");
}

#[test]
fn init_writes_canonical_identity_to_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let config_dir = write_identity(dir_path);
    let keys_path = config_dir.join("sops/age/keys.txt");
    let canonical_key = keys_path.canonicalize().expect("canonicalize");
    let dirty_config = config_dir.join("sops").join("..").join("sops").join("..");

    ager_with_identity(&dirty_config)
        .arg("init")
        .current_dir(dir_path)
        .assert()
        .success();

    let manifest_path = dir_path.join("ager.yaml");
    let config_content = fs::read_to_string(&manifest_path).expect("read config");
    let canonical_str = canonical_key.display().to_string();
    assert!(
        config_content.contains(&canonical_str),
        "expected canonical identity path in ager.yaml, got: {config_content}"
    );
}

#[test]
fn init_fails_when_project_identity_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);

    let config = "identity: /nonexistent/keys.txt\nentries: []\n";
    let manifest_path = dir_path.join("ager.yaml");
    fs::write(&manifest_path, config).expect("write config");

    let has_not_found = contains("identity file not found");
    let has_yaml = contains("ager.yaml");
    let pred = has_not_found.and(has_yaml);
    let mut cmd = ager();
    cmd.arg("init")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stderr(pred);
}

#[test]
fn init_fails_when_no_identity_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);

    let pred = contains("no age identity file found");
    let mut cmd = ager();
    cmd.env("HOME", dir_path)
        .env_remove("XDG_CONFIG_HOME")
        .arg("init")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stderr(pred);
}

#[test]
fn init_writes_tilde_identity_to_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let sops_dir = dir_path.join(".config/sops/age");
    fs::create_dir_all(&sops_dir).expect("mkdir");
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    let keys_path = sops_dir.join("keys.txt");
    fs::write(&keys_path, line).expect("write");

    ager()
        .env("HOME", dir_path)
        .env_remove("XDG_CONFIG_HOME")
        .arg("init")
        .current_dir(dir_path)
        .assert()
        .success();

    let manifest_path = dir_path.join("ager.yaml");
    let config_content = fs::read_to_string(&manifest_path).expect("read config");
    assert!(
        config_content.contains("~/.config/sops/age/keys.txt"),
        "expected tilde identity path in ager.yaml, got: {config_content}"
    );
}

#[test]
fn init_discovers_identity_from_default_sops_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let sops_dir = dir_path.join(".config/sops/age");
    fs::create_dir_all(&sops_dir).expect("mkdir");
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    let keys_path = sops_dir.join("keys.txt");
    fs::write(&keys_path, line).expect("write");

    let has_key = contains("valid encryption key");
    let has_path = contains("sops/age/keys.txt");
    let pred = has_key.and(has_path);
    let mut cmd = ager();
    cmd.env("HOME", dir_path)
        .env_remove("XDG_CONFIG_HOME")
        .arg("init")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn init_discovers_identity_from_xdg_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let xdg_dir = dir_path.join("custom-config/sops/age");
    fs::create_dir_all(&xdg_dir).expect("mkdir");
    let identity = age::x25519::Identity::generate();
    let secret = identity.to_string();
    let line = format!("{}\n", secret.expose_secret());
    let keys_path = xdg_dir.join("keys.txt");
    fs::write(&keys_path, line).expect("write");

    let xdg_config = dir_path.join("custom-config");
    let has_key = contains("valid encryption key");
    let has_path = contains("custom-config/sops/age/keys.txt");
    let pred = has_key.and(has_path);
    let mut cmd = ager();
    cmd.env("XDG_CONFIG_HOME", xdg_config)
        .arg("init")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn init_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    let manifest_path = dir_path.join("ager.yaml");
    fs::write(&manifest_path, "entries: []\n").expect("write");
    let hooks_dir = dir_path.join(".git/hooks");
    fs::create_dir_all(&hooks_dir).expect("mkdir");
    let pre_commit_path = hooks_dir.join("pre-commit");
    fs::write(&pre_commit_path, "#!/bin/sh\necho existing\n").expect("write");
    let post_rewrite_path = hooks_dir.join("post-rewrite");
    fs::write(&post_rewrite_path, "#!/bin/sh\necho existing rewrite\n").expect("write");

    let has_yaml = contains("\u{2713} ager.yaml (already exists)");
    let has_hook = contains("\u{2713} pre-commit hook (already exists)");
    let has_rewrite = contains("\u{2713} post-rewrite hook (already exists)");
    let pred = has_yaml.and(has_hook).and(has_rewrite);
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("init")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let hook = fs::read_to_string(&pre_commit_path).expect("read");
    assert!(hook.contains("existing"));
    let rewrite_hook = fs::read_to_string(&post_rewrite_path).expect("read");
    assert_eq!(rewrite_hook, "#!/bin/sh\necho existing rewrite\n");
}

#[test]
fn encrypt_and_decrypt_roundtrip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "hello world").expect("write");

    let pred = contains("encrypted: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    assert!(secret_age_path.exists());

    fs::remove_file(&secret_path).expect("remove plaintext");

    let decrypt_pred = contains("decrypted: secret.txt");
    let mut decrypt_cmd = ager_with_identity(&identity);
    decrypt_cmd
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(decrypt_pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "hello world");
}

#[test]
fn encrypt_adds_to_gitignore() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    let pred = contains("gitignore: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let gitignore_path = dir_path.join(".gitignore");
    let gitignore = fs::read_to_string(&gitignore_path).expect("read");
    assert!(gitignore.contains("secret.txt"));
}

#[test]
fn encrypt_skips_missing_plaintext() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["missing.txt"]);

    let pred = contains("error: missing.txt: local file not found; restore it before encrypting");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn decrypt_skips_missing_encrypted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["missing.txt"]);

    let pred = contains(
        "error: missing.txt: encrypted file not found; restore its .age copy, or encrypt the local file if it exists",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn encrypt_multiple_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["a.txt", "b.txt"]);
    let a_path = dir_path.join("a.txt");
    let b_path = dir_path.join("b.txt");
    fs::write(&a_path, "aaa").expect("write");
    fs::write(&b_path, "bbb").expect("write");

    let has_a = contains("encrypted: a.txt");
    let has_b = contains("encrypted: b.txt");
    let pred = has_a.and(has_b);
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let a_age_path = dir_path.join("a.txt.age");
    let b_age_path = dir_path.join("b.txt.age");
    assert!(a_age_path.exists());
    assert!(b_age_path.exists());
}

#[test]
fn status_all_good() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let has_name = contains("secret.txt");
    let has_ok = contains("ok");
    let has_ignored = contains("gitignored");
    let pred = has_name.and(has_ok).and(has_ignored);
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn status_missing_encrypted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    let pred = contains("needs encrypt");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn status_not_gitignored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let gitignore_path = dir_path.join(".gitignore");
    fs::write(&gitignore_path, "").expect("clear gitignore");

    let pred = contains("secret.txt");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn status_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    let gitignore_path = dir_path.join(".gitignore");
    fs::write(&secret_path, "data").expect("write");
    fs::write(&secret_age_path, "age data").expect("write");
    fs::write(&gitignore_path, "secret.txt\n").expect("write");

    let pred = contains("no saved state");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn status_empty_manifest() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    write_manifest(dir_path, &[]);
    let gitignore_path = dir_path.join(".gitignore");
    fs::write(gitignore_path, "/ager-lock.yaml\n").expect("ignore local lock");

    ager()
        .arg("status")
        .current_dir(dir_path)
        .assert()
        .success();
}

#[test]
fn status_resolves_home_env_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let config_dir = write_identity(dir_path);
    let key_path = config_dir.join("sops/age/keys.txt");
    let relative = key_path.strip_prefix(dir_path).expect("strip prefix");
    let home_path = format!("$HOME/{}", relative.display());
    let config = format!("identity: {home_path}\nentries: []\n");
    let manifest_path = dir_path.join("ager.yaml");
    fs::write(&manifest_path, config).expect("write config");

    let gitignore_path = dir_path.join(".gitignore");
    fs::write(gitignore_path, "/ager-lock.yaml\n").expect("ignore local lock");
    let pred = contains(format!("identity: {}", key_path.display()));
    ager()
        .env("HOME", dir_path)
        .arg("status")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn status_fails_for_relative_home_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);

    let config = "identity: home/.config/sops/age/keys.txt\nentries: []\n";
    let manifest_path = dir_path.join("ager.yaml");
    fs::write(&manifest_path, config).expect("write config");

    let has_relative_path = contains("home/.config/sops/age/keys.txt is a relative path");
    let has_hint = contains("use ~/... or $HOME/...");
    let pred = has_relative_path.and(has_hint);
    ager()
        .env("HOME", dir_path)
        .arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stderr(pred);
}

#[test]
fn status_tracked_file_shows_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    Command::new("git")
        .args(["add", "secret.txt"])
        .current_dir(dir_path)
        .output()
        .expect("git add");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let pred = contains(
        "error: secret.txt: already tracked by Git; .gitignore does not protect tracked files",
    );
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn fails_outside_git_repo() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();

    let pred = contains("error:");
    let mut cmd = ager();
    cmd.arg("init")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stderr(pred);
}

#[test]
fn no_subcommand_shows_help() {
    ager().assert().failure();
}

#[test]
fn decrypt_roundtrip_preserves_binary_content() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["data.bin"]);

    let binary_data: Vec<u8> = (0..=255).collect();
    let bin_path = dir_path.join("data.bin");
    fs::write(&bin_path, &binary_data).expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::remove_file(&bin_path).expect("remove");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let restored = fs::read(&bin_path).expect("read");
    assert_eq!(restored, binary_data);
}

#[test]
fn encrypt_skips_unchanged_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "data").expect("write");

    let pred = contains("encrypted: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let age_before = fs::read(&secret_age_path).expect("read");

    let re_encrypt_pred = contains("unchanged: secret.txt");
    let mut re_encrypt_cmd = ager_with_identity(&identity);
    re_encrypt_cmd
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(re_encrypt_pred);

    let age_after = fs::read(&secret_age_path).expect("read");
    assert_eq!(age_before, age_after);
}

#[test]
fn encrypt_re_encrypts_changed_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    let pred = contains("encrypted: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    fs::write(&secret_path, "modified").expect("write");

    let re_encrypt_pred = contains("encrypted: secret.txt");
    let mut re_encrypt_cmd = ager_with_identity(&identity);
    re_encrypt_cmd
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(re_encrypt_pred);
}

#[test]
fn encrypt_does_not_duplicate_gitignore_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    let pred = contains("gitignore: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    fs::write(&secret_path, "data2").expect("write");

    let has_encrypted = contains("encrypted: secret.txt");
    let no_gitignore = contains("gitignore:").not();
    let re_encrypt_pred = has_encrypted.and(no_gitignore);
    let mut re_encrypt_cmd = ager_with_identity(&identity);
    re_encrypt_cmd
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(re_encrypt_pred);

    let gitignore_path = dir_path.join(".gitignore");
    let gitignore = fs::read_to_string(&gitignore_path).expect("read");
    assert_eq!(gitignore.matches("secret.txt").count(), 1);
}

#[test]
fn encrypt_decrypt_with_project_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let config_dir = write_identity(dir_path);
    let key_path = config_dir.join("sops/age/keys.txt");

    let config = format!(
        "identity: {}\nentries:\n  - secret.txt\n",
        key_path.display()
    );
    let manifest_path = dir_path.join("ager.yaml");
    let secret_path = dir_path.join("secret.txt");
    fs::write(&manifest_path, config).expect("write config");
    fs::write(&secret_path, "project identity data").expect("write");

    let pred = contains("encrypted: secret.txt");
    let mut cmd = ager();
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    fs::remove_file(&secret_path).expect("remove plaintext");

    let decrypt_pred = contains("decrypted: secret.txt");
    let mut decrypt_cmd = ager();
    decrypt_cmd
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(decrypt_pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "project identity data");
}

#[test]
fn encrypt_decrypt_with_tilde_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let config_dir = write_identity(dir_path);
    let key_path = config_dir.join("sops/age/keys.txt");

    let relative = key_path.strip_prefix(dir_path).expect("strip prefix");
    let tilde_path = format!("~/{}", relative.display());

    let config = format!("identity: {tilde_path}\nentries:\n  - secret.txt\n");
    let manifest_path = dir_path.join("ager.yaml");
    let secret_path = dir_path.join("secret.txt");
    fs::write(&manifest_path, config).expect("write config");
    fs::write(&secret_path, "tilde identity data").expect("write");

    let pred = contains("encrypted: secret.txt");
    let mut cmd = ager();
    cmd.env("HOME", dir_path)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    fs::remove_file(&secret_path).expect("remove plaintext");

    let decrypt_pred = contains("decrypted: secret.txt");
    let mut decrypt_cmd = ager();
    decrypt_cmd
        .env("HOME", dir_path)
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(decrypt_pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "tilde identity data");
}

#[test]
fn encrypt_decrypt_with_home_env_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let config_dir = write_identity(dir_path);
    let key_path = config_dir.join("sops/age/keys.txt");

    let relative = key_path.strip_prefix(dir_path).expect("strip prefix");
    let home_path = format!("$HOME/{}", relative.display());

    let config = format!("identity: {home_path}\nentries:\n  - secret.txt\n");
    let manifest_path = dir_path.join("ager.yaml");
    let secret_path = dir_path.join("secret.txt");
    fs::write(&manifest_path, config).expect("write config");
    fs::write(&secret_path, "home env identity data").expect("write");

    let pred = contains("encrypted: secret.txt");
    let mut cmd = ager();
    cmd.env("HOME", dir_path)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    fs::remove_file(&secret_path).expect("remove plaintext");

    let decrypt_pred = contains("decrypted: secret.txt");
    let mut decrypt_cmd = ager();
    decrypt_cmd
        .env("HOME", dir_path)
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(decrypt_pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "home env identity data");
}

#[test]
fn encrypt_fails_for_relative_home_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);

    let config = "identity: home/.config/sops/age/keys.txt\nentries:\n  - secret.txt\n";
    let manifest_path = dir_path.join("ager.yaml");
    fs::write(&manifest_path, config).expect("write config");

    let has_relative_path = contains("home/.config/sops/age/keys.txt is a relative path");
    let has_hint = contains("use ~/... or $HOME/...");
    let pred = has_relative_path.and(has_hint);
    let mut cmd = ager();
    cmd.env("HOME", dir_path)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stderr(pred);
}

#[test]
fn encrypt_creates_lockfile_with_hashes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "lockfile data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let lockfile_path = dir_path.join("ager-lock.yaml");
    let lockfile = fs::read_to_string(&lockfile_path).expect("read lockfile");
    assert!(lockfile.contains("secret.txt"));
    assert!(lockfile.len() > 70);
}

#[test]
fn decrypt_creates_lockfile_with_hashes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let lockfile_path = dir_path.join("ager-lock.yaml");
    fs::write(&secret_path, "lockfile data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::remove_file(&lockfile_path).expect("remove lockfile");
    fs::remove_file(&secret_path).expect("remove plaintext");

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let lockfile = fs::read_to_string(&lockfile_path).expect("read lockfile");
    assert!(lockfile.contains("secret.txt"));
}

#[test]
fn encrypt_lockfile_hash_changes_with_content() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let lockfile_path = dir_path.join("ager-lock.yaml");
    fs::write(&secret_path, "version1").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let lock1 = fs::read_to_string(&lockfile_path).expect("read");

    fs::write(&secret_path, "version2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let lock2 = fs::read_to_string(&lockfile_path).expect("read");
    assert_ne!(lock1, lock2);
}

#[test]
fn encrypt_errors_when_age_exists_but_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "data").expect("write");
    fs::write(&secret_age_path, "fake age data").expect("write");

    let pred = contains(
        "error: secret.txt: no saved state; encrypt with --force to replace the .age file, or decrypt with --force to replace the local file",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn encrypt_errors_when_age_changed_externally() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_age_path, "tampered age data").expect("write");

    let pred =
        contains("error: secret.txt: encrypted file changed; decrypt it before encrypting again");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn encrypt_force_resolves_both_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_path, "modified plain").expect("write");
    fs::write(&secret_age_path, "tampered age").expect("write");

    let pred = contains(
        "error: secret.txt: both files changed; encrypt with --force to replace the .age file, or decrypt with --force to replace the local file",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);

    let force_pred = contains("encrypted: secret.txt");
    let mut force_cmd = ager_with_identity(&identity);
    force_cmd
        .args(["encrypt", "--force"])
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(force_pred);
}

#[test]
fn decrypt_errors_when_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let lockfile_path = dir_path.join("ager-lock.yaml");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::remove_file(&lockfile_path).expect("remove lockfile");

    let pred = contains(
        "error: secret.txt: no saved state; encrypt with --force to replace the .age file, or decrypt with --force to replace the local file",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn decrypt_skips_when_both_unchanged() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let pred = contains("unchanged: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn decrypt_errors_when_plain_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_path, "modified locally").expect("write");

    let pred = contains(
        "error: secret.txt: local file changed; encrypt it to keep your edits, or decrypt with --force to discard them",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn decrypt_force_resolves_plain_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "original").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_path, "modified locally").expect("write");

    let pred = contains("decrypted: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.args(["decrypt", "--force"])
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "original");
}

#[test]
fn decrypt_force_resolves_both_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "version1").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let old_age = fs::read(&secret_age_path).expect("read");

    fs::write(&secret_path, "version2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_age_path, &old_age).expect("restore old age");
    fs::write(&secret_path, "version3").expect("write");

    let pred = contains(
        "error: secret.txt: both files changed; encrypt with --force to replace the .age file, or decrypt with --force to replace the local file",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);

    let force_pred = contains("decrypted: secret.txt");
    let mut force_cmd = ager_with_identity(&identity);
    force_cmd
        .args(["decrypt", "--force"])
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(force_pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "version1");
}

#[test]
fn status_gitignored_by_folder_pattern() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    let secrets_dir = dir_path.join("secrets");
    fs::create_dir_all(&secrets_dir).expect("mkdir");
    write_manifest(dir_path, &["secrets/key.txt"]);
    let key_path = dir_path.join("secrets/key.txt");
    fs::write(&key_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let gitignore_path = dir_path.join(".gitignore");
    fs::write(&gitignore_path, "secrets/\n/ager-lock.yaml\n").expect("write gitignore");

    let has_name = contains("secrets/key.txt");
    let has_ignored = contains("gitignored");
    let pred = has_name.and(has_ignored);
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn status_gitignored_by_glob_pattern() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let gitignore_path = dir_path.join(".gitignore");
    fs::write(&gitignore_path, "*.txt\n/ager-lock.yaml\n").expect("write gitignore");

    let has_name = contains("secret.txt");
    let has_ignored = contains("gitignored");
    let pred = has_name.and(has_ignored);
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);
}

#[test]
fn status_needs_encrypt_when_plain_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_path, "modified data").expect("write");

    let pred = contains("needs encrypt");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn status_needs_decrypt_when_age_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_path, "other data").expect("write plain");

    ager_with_identity(&identity)
        .arg("encrypt")
        .args(["--force"])
        .current_dir(dir_path)
        .assert()
        .success();

    ager_with_identity(&identity)
        .arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_age_path, "different age bytes").expect("write age");

    let pred = contains("needs decrypt");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn status_conflict_when_both_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_path, "modified plain").expect("write plain");
    fs::write(&secret_age_path, "modified age").expect("write age");

    let pred = contains("conflict");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn encrypt_force_resolves_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let lockfile_path = dir_path.join("ager-lock.yaml");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::remove_file(&lockfile_path).expect("remove lockfile");

    let pred = contains(
        "error: secret.txt: no saved state; encrypt with --force to replace the .age file, or decrypt with --force to replace the local file",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);

    let force_pred = contains("encrypted: secret.txt");
    let mut force_cmd = ager_with_identity(&identity);
    force_cmd
        .args(["encrypt", "--force"])
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(force_pred);
}

#[test]
fn decrypt_force_resolves_no_lock_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let lockfile_path = dir_path.join("ager-lock.yaml");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::remove_file(&lockfile_path).expect("remove lockfile");

    let pred = contains(
        "error: secret.txt: no saved state; encrypt with --force to replace the .age file, or decrypt with --force to replace the local file",
    );
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);

    let force_pred = contains("decrypted: secret.txt");
    let mut force_cmd = ager_with_identity(&identity);
    force_cmd
        .args(["decrypt", "--force"])
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(force_pred);
}

#[test]
fn decrypt_re_decrypts_when_age_changed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    fs::write(&secret_path, "version1").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let age_v1 = fs::read(&secret_age_path).expect("read");

    fs::write(&secret_path, "version2").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::write(&secret_age_path, &age_v1).expect("restore old age");

    let pred = contains("decrypted: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.arg("decrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "version1");
}

#[test]
fn status_needs_decrypt_when_plain_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);
    let secret_path = dir_path.join("secret.txt");
    fs::write(&secret_path, "data").expect("write");

    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    fs::remove_file(&secret_path).expect("remove plaintext");

    let pred = contains("needs decrypt");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}

#[test]
fn decrypt_force_does_not_modify_age_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    let identity = write_identity(dir_path);
    write_manifest(dir_path, &["secret.txt"]);

    let secret_path = dir_path.join("secret.txt");
    let secret_age_path = dir_path.join("secret.txt.age");
    let lockfile_path = dir_path.join("ager-lock.yaml");

    fs::write(&secret_path, "original").expect("write");
    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let lockfile_v1 = fs::read(&lockfile_path).expect("read lockfile");

    fs::write(&secret_path, "remote version").expect("write");
    ager_with_identity(&identity)
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success();

    let age_v2 = fs::read(&secret_age_path).expect("read age v2");

    fs::write(&lockfile_path, &lockfile_v1).expect("restore lockfile");
    fs::write(&secret_path, "local edit").expect("local modification");
    fs::write(&secret_age_path, &age_v2).expect("simulate pull");

    let age_before = fs::read(&secret_age_path).expect("read age before");

    let pred = contains("decrypted: secret.txt");
    let mut cmd = ager_with_identity(&identity);
    cmd.args(["decrypt", "--force"])
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(pred);

    let age_after = fs::read(&secret_age_path).expect("read age after");
    assert_eq!(
        age_before, age_after,
        ".age file should not be modified by decrypt"
    );

    let content = fs::read_to_string(&secret_path).expect("read");
    assert_eq!(content, "remote version");

    let encrypt_pred = contains("unchanged: secret.txt");
    let mut encrypt_cmd = ager_with_identity(&identity);
    encrypt_cmd
        .arg("encrypt")
        .current_dir(dir_path)
        .assert()
        .success()
        .stdout(encrypt_pred);

    let age_after_encrypt = fs::read(&secret_age_path).expect("read age after encrypt");
    assert_eq!(
        age_before, age_after_encrypt,
        ".age file should not change after encrypt either"
    );
}

#[test]
fn status_missing_when_neither_file_exists() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir_path = dir.path();
    git_init(dir_path);
    write_manifest(dir_path, &["secret.txt"]);

    let pred = contains("missing");
    let mut cmd = ager();
    cmd.arg("status")
        .current_dir(dir_path)
        .assert()
        .failure()
        .stdout(pred);
}
