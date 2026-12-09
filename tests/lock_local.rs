use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Output};

use age::secrecy::ExposeSecret as _;
use assert_cmd::assert::OutputAssertExt as _;
use predicates::prelude::PredicateBooleanExt as _;

const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;

fn git(root: &Path, args: &[&str]) -> Output {
    let output = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run Git");
    assert!(output.status.success(), "Git failed: {output:?}");
    output
}

fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    fs::write(path, content).expect("write fixture file");
}

fn read(root: &Path, name: &str) -> Vec<u8> {
    let path = root.join(name);
    fs::read(path).expect("read fixture file")
}

fn fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    git(root, &["init"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test"]);
    let identity = age::x25519::Identity::generate().to_string();
    let keys = root.join("config/sops/age");
    fs::create_dir_all(&keys).expect("create identity directory");
    let secret = identity.expose_secret();
    write(&keys, "keys.txt", secret);
    write(root, "ager.yaml", "entries: []\n");
    directory
}

fn ager(root: &Path) -> Command {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("ager"));
    let config = root.join("config");
    command
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("XDG_CONFIG_HOME", config);
    command
}

fn run(root: &Path, args: &[&str], code: i32, messages: &[&str]) {
    let assertion = ager(root).args(args).assert().code(code).stderr("");
    messages.iter().fold(assertion, |assertion, message| {
        let expected = predicates::str::contains(*message);
        assertion.stdout(expected)
    });
}

fn assert_ignored(root: &Path) {
    git(
        root,
        &[
            "check-ignore",
            "--quiet",
            "--no-index",
            "--",
            "ager-lock.yaml",
        ],
    );
}

#[test]
fn init_protects_local_state_idempotently_with_effective_rules() {
    let cases = [
        (None, "/ager-lock.yaml\n"),
        (Some("existing.txt"), "existing.txt\n/ager-lock.yaml\n"),
        (Some("/ager-lock.yaml\n"), "/ager-lock.yaml\n"),
        (Some("ager-lock.yaml\n"), "ager-lock.yaml\n"),
        (Some("*.yaml\n"), "*.yaml\n"),
        (
            Some("/ager-lock.yaml\n!ager-lock.yaml\n"),
            "/ager-lock.yaml\n!ager-lock.yaml\n/ager-lock.yaml\n",
        ),
    ];
    for (initial, expected) in cases {
        for existing_lock in [false, true] {
            let directory = fixture();
            let root = directory.path();
            if let Some(content) = initial {
                write(root, ".gitignore", content);
            }
            if existing_lock {
                write(root, "ager-lock.yaml", "entries: {}\n");
            }
            let manifest = read(root, "ager.yaml");
            run(root, &["init"], EXIT_OK, &[]);
            let pre_commit = read(root, ".git/hooks/pre-commit");
            let post_merge = read(root, ".git/hooks/post-merge");
            run(root, &["init"], EXIT_OK, &[]);
            assert_eq!(read(root, "ager.yaml"), manifest);
            assert_eq!(read(root, ".git/hooks/pre-commit"), pre_commit);
            assert_eq!(read(root, ".git/hooks/post-merge"), post_merge);
            assert_eq!(read(root, ".gitignore"), expected.as_bytes());
            assert_ignored(root);
            if existing_lock {
                assert_eq!(read(root, "ager-lock.yaml"), b"entries: {}\n");
            } else {
                assert!(!root.join("ager-lock.yaml").exists());
            }
        }
    }
}

#[test]
fn fresh_init_creates_manifest_and_protects_absent_lock() {
    let directory = fixture();
    let root = directory.path();
    let manifest = root.join("ager.yaml");
    fs::remove_file(manifest).expect("remove manifest");
    run(root, &["init"], EXIT_OK, &[]);
    assert_ignored(root);
    assert!(!root.join("ager-lock.yaml").exists());
    run(root, &["status"], EXIT_OK, &[]);
}

#[test]
fn status_checks_lock_protection_even_without_entries_or_lockfile() {
    for existing_lock in [false, true] {
        let directory = fixture();
        let root = directory.path();
        if existing_lock {
            write(root, "ager-lock.yaml", "entries: {}\n");
        }
        let manifest = read(root, "ager.yaml");
        for rules in [None, Some("/ager-lock.yaml\n!ager-lock.yaml\n")] {
            if let Some(content) = rules {
                write(root, ".gitignore", content);
            }
            run(
                root,
                &["status"],
                EXIT_ERROR,
                &["ager-lock.yaml: not ignored by Git"],
            );
            assert_eq!(read(root, "ager.yaml"), manifest);
            if let Some(content) = rules {
                assert_eq!(read(root, ".gitignore"), content.as_bytes());
            } else {
                assert!(!root.join(".gitignore").exists());
            }
        }
        assert_eq!(root.join("ager-lock.yaml").exists(), existing_lock);
    }
}

#[test]
fn tracked_lock_diagnostic_prioritizes_baseline_safety_and_untracks_without_deletion() {
    let directory = fixture();
    let root = directory.path();
    write(root, "ager-lock.yaml", "entries: {}\n");
    git(root, &["add", "--", "ager-lock.yaml"]);
    write(root, ".gitignore", "/ager-lock.yaml\n");
    let index = read(root, ".git/index");
    let state = read(root, "ager-lock.yaml");
    run(
        root,
        &["status"],
        EXIT_ERROR,
        &[
            "ager-lock.yaml: tracked by Git",
            "pulled hashes are not repaired",
            "git rm --cached -- ager-lock.yaml",
        ],
    );
    assert_eq!(read(root, ".git/index"), index);
    assert_eq!(read(root, "ager-lock.yaml"), state);
    git(root, &["rm", "--cached", "--", "ager-lock.yaml"]);
    assert_eq!(read(root, "ager-lock.yaml"), state);
    let tracked = git(root, &["ls-files", "--", "ager-lock.yaml"]);
    assert_eq!(tracked.stdout, b"");
    run(root, &["status"], EXIT_OK, &[]);
}

#[test]
fn successful_add_and_encrypt_override_lock_negation_without_untracking() {
    for operation in ["add", "encrypt"] {
        let directory = fixture();
        let root = directory.path();
        write(root, "secret.txt", "synthetic content");
        if operation == "encrypt" {
            write(root, "ager.yaml", "entries:\n  - secret.txt\n");
        }
        write(root, "ager-lock.yaml", "entries: {}\n");
        git(root, &["add", "--", "ager-lock.yaml"]);
        write(root, ".gitignore", "/ager-lock.yaml\n!ager-lock.yaml\n");
        run(root, &[operation, "secret.txt"], EXIT_OK, &[]);
        assert_ignored(root);
        git(
            root,
            &["ls-files", "--error-unmatch", "--", "ager-lock.yaml"],
        );
        let rules = read(root, ".gitignore");
        assert_eq!(
            rules,
            b"/ager-lock.yaml\n!ager-lock.yaml\nsecret.txt\n/ager-lock.yaml\n"
        );
    }
}

fn ignore_permissions(root: &Path, mode: u32) {
    let path = root.join(".gitignore");
    let permissions = fs::Permissions::from_mode(mode);
    fs::set_permissions(path, permissions).expect("set ignore permissions");
}

#[test]
fn ignore_write_failures_report_actual_partial_state() {
    for operation in ["init", "add", "encrypt"] {
        let directory = fixture();
        let root = directory.path();
        write(root, "secret.txt", "retained plaintext");
        if operation == "init" {
            write(root, ".gitignore", "existing.txt\n");
        } else {
            write(root, ".gitignore", "secret.txt\n");
        }
        if operation == "encrypt" {
            write(root, "ager.yaml", "entries:\n  - secret.txt\n");
        }
        let manifest = read(root, "ager.yaml");
        let ignores = read(root, ".gitignore");
        ignore_permissions(root, 0o444);
        let mut command = ager(root);
        command.arg(operation);
        if operation != "init" {
            command.arg("secret.txt");
        }
        let protection = predicates::str::contains("could not protect ager-lock.yaml");
        let recovery = predicates::str::contains("run ager init");
        command
            .assert()
            .code(EXIT_ERROR)
            .stderr(protection)
            .stderr(recovery);
        assert_eq!(read(root, "secret.txt"), b"retained plaintext");
        assert_eq!(read(root, "ager.yaml"), manifest);
        assert_eq!(read(root, ".gitignore"), ignores);
        assert_eq!(root.join("secret.txt.age").exists(), operation == "encrypt");
        assert_eq!(root.join("ager-lock.yaml").exists(), operation == "encrypt");
        if operation == "init" {
            assert!(root.join(".git/hooks/pre-commit").exists());
            assert!(root.join(".git/hooks/post-merge").exists());
        }
        ignore_permissions(root, 0o644);
        run(root, &["init"], EXIT_OK, &[]);
        assert_ignored(root);
    }
}

#[test]
fn status_surfaces_git_index_failures() {
    let directory = fixture();
    let root = directory.path();
    write(root, ".git/index", "invalid index");
    let error = predicates::str::contains("git ls-files --error-unmatch -- ager-lock.yaml failed");
    ager(root)
        .arg("status")
        .assert()
        .code(EXIT_ERROR)
        .stderr(error)
        .stdout("");
}

#[test]
fn help_explains_local_baselines_and_git_contents() {
    let directory = fixture();
    let root = directory.path();
    run(
        root,
        &["--help"],
        EXIT_OK,
        &[
            "Commit .age files and ager.yaml, not plaintext or ager-lock.yaml",
            "sharing it can misidentify changes after a pull",
        ],
    );
    run(root, &["init", "--help"], EXIT_OK, &["Safe to rerun"]);
    run(
        root,
        &["status", "--help"],
        EXIT_OK,
        &["Read-only", "local lock state"],
    );
}

fn commit(root: &Path, message: &str) {
    git(
        root,
        &[
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "--message",
            message,
        ],
    );
}

#[test]
fn pulled_ciphertext_uses_local_baseline_and_tracked_misuse_suppresses_recommendations() {
    for track_lock in [false, true] {
        let directory = fixture();
        let root = directory.path();
        write(root, "secret.txt", "first synthetic content");
        run(root, &["add", "secret.txt"], EXIT_OK, &[]);
        git(
            root,
            &["add", "--", "ager.yaml", "secret.txt.age", ".gitignore"],
        );
        if track_lock {
            git(root, &["add", "--force", "--", "ager-lock.yaml"]);
        }
        commit(root, "initial ciphertext");
        let clone = tempfile::tempdir().expect("clone directory");
        let clone_root = clone.path();
        let remote = root.to_str().expect("UTF-8 fixture path");
        git(clone_root, &["clone", remote, "."]);
        let mut decrypt = ager(clone_root);
        let config = root.join("config");
        decrypt.env("XDG_CONFIG_HOME", &config);
        decrypt.arg("decrypt").assert().code(EXIT_OK);
        let baseline = read(clone_root, "ager-lock.yaml");
        write(root, "secret.txt", "remote synthetic update");
        run(root, &["encrypt", "secret.txt"], EXIT_OK, &[]);
        git(root, &["add", "--", "secret.txt.age"]);
        if track_lock {
            git(root, &["add", "--force", "--", "ager-lock.yaml"]);
        }
        commit(root, "updated ciphertext");
        git(clone_root, &["pull", "--ff-only"]);
        let ciphertext = read(clone_root, "secret.txt.age");
        if track_lock {
            run(
                clone_root,
                &["status"],
                EXIT_ERROR,
                &["needs encryption", "change directions may be unreliable"],
            );
            let advice = predicates::str::contains("secret.txt: encrypt this file").not();
            ager(clone_root)
                .arg("status")
                .assert()
                .code(EXIT_ERROR)
                .stdout(advice);
            assert_ne!(read(clone_root, "ager-lock.yaml"), baseline);
        } else {
            run(clone_root, &["status"], EXIT_ERROR, &["needs decryption"]);
            assert_eq!(read(clone_root, "ager-lock.yaml"), baseline);
            let mut restore = ager(clone_root);
            restore.env("XDG_CONFIG_HOME", &config);
            restore.arg("decrypt").assert().code(EXIT_OK);
            assert_eq!(read(clone_root, "secret.txt"), b"remote synthetic update");
            assert_eq!(read(clone_root, "secret.txt.age"), ciphertext);
            let files = git(root, &["ls-files"]);
            assert_eq!(files.stdout, b".gitignore\nager.yaml\nsecret.txt.age\n");
        }
    }
}
