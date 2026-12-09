use crate::core::{add, decrypt, encrypt, init, pre_commit, status};
use crate::utils::output;

const EXIT_OK: i32 = 0;
const OVERWRITE_CHOICES: &str = "encrypt with --force to replace the .age file, or decrypt with --force to replace the local file";

fn format_bool(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn state_label(state: &status::EntryState) -> &'static str {
    match state {
        status::EntryState::Ok => "ok",
        status::EntryState::NeedsEncrypt => "needs encryption",
        status::EntryState::NeedsDecrypt => "needs decryption",
        status::EntryState::Conflict => "conflict",
        status::EntryState::NoLockEntry => "no saved state",
        status::EntryState::Missing => "missing",
    }
}

fn format_status_table(results: &[status::Entry]) -> String {
    use comfy_table::presets::ASCII_MARKDOWN;
    use comfy_table::{Cell, Color, ContentArrangement, Table};

    let mut table = Table::new();
    table.load_style(ASCII_MARKDOWN);
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["entry", "state", "gitignored"]);

    for es in results {
        let label = state_label(&es.state);
        let state_cell = match es.state {
            status::EntryState::Ok => Cell::new(label),
            status::EntryState::NeedsEncrypt | status::EntryState::NeedsDecrypt => {
                Cell::new(label).fg(Color::Yellow)
            }
            status::EntryState::Conflict
            | status::EntryState::NoLockEntry
            | status::EntryState::Missing => Cell::new(label).fg(Color::Red),
        };

        let ignored = format_bool(es.gitignored);
        let gitignored_cell = if es.tracked {
            Cell::new(ignored).fg(Color::Red)
        } else {
            Cell::new(ignored)
        };

        table.add_row(vec![Cell::new(&es.name), state_cell, gitignored_cell]);
    }

    table.to_string()
}

fn format_status_report(report: &status::Report) -> String {
    let table = format_status_table(&report.entries);
    let Some(identity) = &report.identity else {
        return table;
    };
    let lines = [format!("identity: {identity}"), table];
    lines.join("\n")
}

fn error_messages(results: &[status::Entry], reliable: bool) -> Vec<String> {
    let mut messages = Vec::new();
    for es in results.iter().filter(|_| reliable) {
        match es.state {
            status::EntryState::NeedsEncrypt => {
                messages.push(format!(
                    "{}: encrypt this file to update its .age copy",
                    es.name
                ));
            }
            status::EntryState::NeedsDecrypt => {
                messages.push(format!(
                    "{}: decrypt this file to update the local copy",
                    es.name
                ));
            }
            status::EntryState::Conflict => {
                messages.push(format!(
                    "{}: both files changed; {OVERWRITE_CHOICES}",
                    es.name
                ));
            }
            status::EntryState::NoLockEntry => {
                messages.push(format!("{}: no saved state; {OVERWRITE_CHOICES}", es.name));
            }
            status::EntryState::Missing => {
                messages.push(format!("{}: neither the local file nor its .age copy was found; restore a copy before continuing", es.name));
            }
            status::EntryState::Ok => {}
        }
    }
    for es in results {
        if es.tracked {
            messages.push(format!(
                "{}: already tracked by Git; .gitignore does not protect tracked files",
                es.name
            ));
        }
    }
    messages
}

fn has_failure(results: &[status::Entry]) -> bool {
    results
        .iter()
        .any(|es| es.state != status::EntryState::Ok || !es.gitignored || es.tracked)
}

pub fn status_output(report: &status::Report) -> (String, i32) {
    let reliable = report.lock_protection != status::LockProtection::Tracked;
    let errors = error_messages(&report.entries, reliable);
    let status_output = format_status_report(report);
    let mut lines = vec![status_output];
    for msg in &errors {
        lines.push(format!("\x1b[31merror: {msg}\x1b[0m"));
    }
    match report.lock_protection {
        status::LockProtection::Protected => {}
        status::LockProtection::Tracked => {
            let message = "error: ager-lock.yaml: tracked by Git; change directions may be unreliable.\nFrom the repository root, append /ager-lock.yaml to .gitignore, then run:\n  git rm --cached -- ager-lock.yaml\nCommit both changes. The local file stays, but pulled hashes are not repaired.\nRestore known local state or choose a copy: forced encryption overwrites .age; forced decryption overwrites plaintext.".to_string();
            lines.push(message);
        }
        status::LockProtection::Unignored => {
            let message = "error: ager-lock.yaml: not ignored by Git; append /ager-lock.yaml to the root .gitignore and commit that change.".to_string();
            lines.push(message);
        }
    }
    let failed =
        has_failure(&report.entries) || report.lock_protection != status::LockProtection::Protected;
    let code = i32::from(failed);
    let output = lines.join("\n");
    (output, code)
}

fn encryption_output(results: &[encrypt::EntryResult], reencrypt: bool) -> (Vec<String>, i32) {
    let has_errors = results.iter().any(|result| {
        matches!(
            result,
            encrypt::EntryResult::PlainNotFound(_)
                | encrypt::EntryResult::NoLockEntry(_)
                | encrypt::EntryResult::AgeChangedExternally(_)
                | encrypt::EntryResult::BothChanged(_)
        )
    });
    let lines: Vec<String> = results
        .iter()
        .map(|result| match result {
            encrypt::EntryResult::Encrypted(entry) if reencrypt => {
                format!("reencrypted: {entry}.age (plaintext kept: {entry})")
            }
            encrypt::EntryResult::Encrypted(entry) => format!("encrypted: {entry}"),
            encrypt::EntryResult::Unchanged(entry) => format!("unchanged: {entry}"),
            encrypt::EntryResult::PlainNotFound(entry) => {
                format!("error: {entry}: local file not found; restore it before encrypting")
            }
            encrypt::EntryResult::NoLockEntry(entry) => {
                format!("error: {entry}: no saved state; {OVERWRITE_CHOICES}")
            }
            encrypt::EntryResult::AgeChangedExternally(entry) => {
                format!(
                    "error: {entry}: encrypted file changed; decrypt it before encrypting again"
                )
            }
            encrypt::EntryResult::BothChanged(entry) => {
                format!("error: {entry}: both files changed; {OVERWRITE_CHOICES}")
            }
        })
        .collect();

    let code = i32::from(has_errors);
    (lines, code)
}

fn legacy_warnings(legacy_keys: bool) -> Vec<String> {
    if !legacy_keys {
        return Vec::new();
    }
    vec!["legacy age keys are decrypt-only; encrypting only to post-quantum keys".to_string()]
}

pub fn decryption_output(results: &[decrypt::EntryResult]) -> (String, i32) {
    let has_errors = results.iter().any(|result| {
        matches!(
            result,
            decrypt::EntryResult::NotEncrypted(_)
                | decrypt::EntryResult::NoLockEntry(_)
                | decrypt::EntryResult::PlainChanged(_)
                | decrypt::EntryResult::BothChanged(_)
        )
    });
    let msg = results
        .iter()
        .map(|result| match result {
            decrypt::EntryResult::Decrypted(entry) => format!("decrypted: {entry}"),
            decrypt::EntryResult::Unchanged(entry) => format!("unchanged: {entry}"),
            decrypt::EntryResult::NotEncrypted(entry) => {
                format!("error: {entry}: encrypted file not found; restore its .age copy, or encrypt the local file if it exists")
            }
            decrypt::EntryResult::NoLockEntry(entry) => {
                format!("error: {entry}: no saved state; {OVERWRITE_CHOICES}")
            }
            decrypt::EntryResult::PlainChanged(entry) => {
                format!("error: {entry}: local file changed; encrypt it to keep your edits, or decrypt with --force to discard them")
            }
            decrypt::EntryResult::BothChanged(entry) => {
                format!("error: {entry}: both files changed; {OVERWRITE_CHOICES}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let code = i32::from(has_errors);
    (msg, code)
}

pub fn add_output(report: &add::Report) -> output::Output {
    let message = format!("added: {}", report.entry);
    let warnings = legacy_warnings(report.legacy_keys);
    command_output(message, EXIT_OK, warnings)
}

pub fn encrypt_output(report: &encrypt::Report, reencrypt: bool) -> output::Output {
    let (mut lines, code) = encryption_output(&report.results, reencrypt);
    let ignored_lines = report
        .ignored_entries
        .iter()
        .map(|entry| format!("gitignore: {entry}"));
    lines.extend(ignored_lines);
    let message = lines.join("\n");
    let warnings = legacy_warnings(report.legacy_keys);
    command_output(message, code, warnings)
}

pub fn hook_status_output(count: usize, report: &status::Report) -> (String, i32) {
    let noun = if count == 1 { "file" } else { "files" };
    let notice = format!("{count} ager-tracked {noun} changed; running ager status");
    let (output, code) = status_output(report);
    (format!("{notice}\n{output}"), code)
}

fn init_outcome(label: &str, outcome: init::Outcome) -> String {
    let suffix = match outcome {
        init::Outcome::Created => "",
        init::Outcome::AlreadyExists => " (already exists)",
    };
    format!("  \u{2713} {label}{suffix}")
}

pub fn init_output(report: &init::Report) -> String {
    let lines = [
        format!(
            "  \u{2713} valid encryption key: {}",
            report.identity.display()
        ),
        init_outcome("ager.yaml", report.manifest),
        init_outcome("pre-commit hook", report.pre_commit_hook),
        init_outcome("post-merge hook", report.post_merge_hook),
        init_outcome("post-rewrite hook", report.post_rewrite_hook),
        "  \u{2713} ager-lock.yaml ignored (local state only)".to_string(),
    ];
    lines.join("\n")
}

fn pre_commit_finding(finding: &pre_commit::Finding) -> String {
    match finding {
        pre_commit::Finding::LockTracked => "error: ager-lock.yaml is in the Git index; run git rm --cached -- ager-lock.yaml from the repository root to keep it local, then run ager init".to_string(),
        pre_commit::Finding::LockUnignored => "warning: ager-lock.yaml is not ignored; run ager init before staging files".to_string(),
        pre_commit::Finding::PlaintextTracked(name) => format!("error: {name} is plaintext in the Git index; run git rm --cached -- {name:?} from the repository root to keep it local, then ignore it"),
        pre_commit::Finding::Unignored(name) => format!("warning: {name} is not ignored; add it to .gitignore before staging files"),
        pre_commit::Finding::NeedsEncrypt(name) => format!("error: {name}: local changes are not encrypted; run ager encrypt before committing"),
        pre_commit::Finding::Conflict(name) => format!("error: {name}: both copies changed; ager encrypt --force overwrites {name}.age, or ager decrypt --force overwrites {name}; choose which copy to keep"),
        pre_commit::Finding::NeedsDecrypt(name) => format!("warning: {name}: encrypted copy changed; run ager decrypt to update the local copy"),
        pre_commit::Finding::NoLockEntry(name) => format!("warning: {name}: no saved state; run ager status and choose which copy to keep"),
        pre_commit::Finding::Missing(name) => format!("warning: {name}: neither copy exists; restore a copy or remove the entry from ager.yaml"),
    }
}

pub fn pre_commit_output(report: &pre_commit::Report) -> (String, i32) {
    let text = report
        .findings
        .iter()
        .map(pre_commit_finding)
        .collect::<Vec<_>>()
        .join("\n");
    (text, i32::from(report.blocked))
}

pub fn command_output(msg: String, code: i32, warnings: Vec<String>) -> output::Output {
    let text = if msg.is_empty() {
        msg
    } else {
        format!("{msg}\n")
    };
    output::Output {
        success: code == EXIT_OK,
        text,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use crate::commands::cli::render;
    use crate::core::{init, pre_commit};

    #[test]
    fn init_reports_created_and_existing_files() {
        let report = init::Report {
            identity: std::path::PathBuf::from("/keys/identity"),
            manifest: init::Outcome::AlreadyExists,
            pre_commit_hook: init::Outcome::Created,
            post_merge_hook: init::Outcome::AlreadyExists,
            post_rewrite_hook: init::Outcome::Created,
        };
        assert_eq!(
            render::init_output(&report),
            "  \u{2713} valid encryption key: /keys/identity\n  \u{2713} ager.yaml (already exists)\n  \u{2713} pre-commit hook\n  \u{2713} post-merge hook (already exists)\n  \u{2713} post-rewrite hook\n  \u{2713} ager-lock.yaml ignored (local state only)"
        );
    }

    #[test]
    fn pre_commit_preserves_debug_quoted_index_paths() {
        let expected_code: i32 = 1;
        let report = pre_commit::Report {
            findings: vec![pre_commit::Finding::PlaintextTracked(
                "file \"quoted\"\n".to_string(),
            )],
            blocked: true,
        };
        assert_eq!(
            render::pre_commit_output(&report),
            (
                "error: file \"quoted\"\n is plaintext in the Git index; run git rm --cached -- \"file \\\"quoted\\\"\\n\" from the repository root to keep it local, then ignore it".to_string(),
                expected_code,
            )
        );
    }

    #[test]
    fn command_output_preserves_empty_text_and_warnings() {
        let message = String::new();
        let warnings = vec!["warning".to_string()];
        let output = render::command_output(message, 0, warnings);
        assert!(output.success);
        assert_eq!(output.text, "");
        assert_eq!(output.warnings, vec!["warning"]);

        let error_message = "error".to_string();
        let no_warnings = Vec::new();
        let failed = render::command_output(error_message, 1, no_warnings);
        assert!(!failed.success);
        assert_eq!(failed.text, "error\n");
    }
}
