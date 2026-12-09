use std::fs;
use std::process::Command;

use assert_cmd::assert::OutputAssertExt as _;
use predicates::str::contains;

fn git(root: &std::path::Path, args: &[&str]) {
    Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .assert()
        .success();
}

fn write(root: &std::path::Path, name: &str, content: &str) {
    let path = root.join(name);
    fs::write(path, content).expect("write file");
}

fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    git(root, &["init"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test"]);
    write(
        root,
        "ager.yaml",
        "entries:\n  - first secret\n  - second\n",
    );
    write(root, ".gitignore", "/ager-lock.yaml\n");
    write(root, "first secret.age", "first");
    write(root, "second.age", "second");
    git(root, &["add", "."]);
    git(root, &["commit", "--message", "before"]);
    git(root, &["update-ref", "ORIG_HEAD", "HEAD"]);
    dir
}

fn commit(root: &std::path::Path) {
    git(root, &["add", "--all"]);
    git(root, &["commit", "--allow-empty", "--message", "after"]);
}

fn hook(root: &std::path::Path) -> Command {
    let binary = assert_cmd::cargo::cargo_bin!("ager");
    let mut command = Command::new(binary);
    command.arg("hook-status").current_dir(root);
    command
}

#[test]
fn unchanged_and_unmanaged_files_are_silent() {
    let dir = setup();
    let root = dir.path();
    hook(root).assert().success().stdout("");
    write(root, "unmanaged.age", "unmanaged");
    write(root, "readme", "changed");
    commit(root);
    hook(root).assert().success().stdout("");
}

#[test]
fn changed_ciphertext_announces_count_and_runs_status() {
    let dir = setup();
    let root = dir.path();
    write(root, "first secret.age", "changed");
    commit(root);
    let notice = contains("1 ager-tracked file changed; running ager status");
    let status = contains("needs decryption");
    let code: i32 = 1;
    hook(root).assert().code(code).stdout(notice).stdout(status);
}

#[test]
fn deleted_and_added_ciphertext_are_counted() {
    let dir = setup();
    let root = dir.path();
    let removed = root.join("first secret.age");
    fs::remove_file(removed).expect("remove ciphertext");
    write(root, "third.age", "third");
    write(
        root,
        "ager.yaml",
        "entries:\n  - first secret\n  - second\n  - third\n",
    );
    commit(root);
    let notice = contains("2 ager-tracked files changed; running ager status");
    let code: i32 = 1;
    hook(root).assert().code(code).stdout(notice);
}

#[test]
fn comparison_errors_are_reported() {
    let dir = setup();
    let root = dir.path();
    git(root, &["update-ref", "-d", "ORIG_HEAD"]);
    let error = contains("could not compare pulled files");
    hook(root).assert().failure().stderr(error);
}
