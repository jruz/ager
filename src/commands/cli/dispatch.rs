use crate::commands::cli::arguments;
use crate::commands::cli::error;
use crate::core::{add, decrypt, encrypt, hooks, init, pre_commit, repo, status};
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

fn status_output(report: &status::Report) -> (String, i32) {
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

fn hook_status_output(repo: &repo::Repo) -> Result<(String, i32), error::Error> {
    let count = hooks::changed_count(repo)?;
    if count == 0 {
        return Ok((String::new(), EXIT_OK));
    }
    let noun = if count == 1 { "file" } else { "files" };
    let notice = format!("{count} ager-tracked {noun} changed; running ager status");
    let report = status::status(repo)?;
    let (output, code) = status_output(&report);
    Ok((format!("{notice}\n{output}"), code))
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

pub fn run(cli: arguments::Cli) -> Result<output::Output, error::Error> {
    let repo = repo::discover()?;

    let mut warnings = Vec::new();
    let (msg, code) = match cli.command {
        arguments::Command::Add { path } => {
            let report = add::add(&repo, &path)?;
            warnings = legacy_warnings(report.legacy_keys);
            (format!("added: {}", report.entry), EXIT_OK)
        }
        arguments::Command::Decrypt { force, path } => {
            let path = path.as_deref();
            let results = decrypt::decrypt(&repo, force, path)?;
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
        arguments::Command::Encrypt {
            force,
            path,
            reencrypt,
        } => {
            let path = path.as_deref();
            let report = encrypt::encrypt(&repo, force, reencrypt, path)?;
            warnings = legacy_warnings(report.legacy_keys);
            let results = report.results;
            let (mut lines, code) = encryption_output(&results, reencrypt);

            let ignored = encrypt::protect_files(&repo, &results)?;
            lines.extend(ignored);
            (lines.join("\n"), code)
        }
        arguments::Command::Init => (init::init(&repo)?, EXIT_OK),
        arguments::Command::HookStatus => hook_status_output(&repo)?,
        arguments::Command::PreCommit => {
            let (output, blocked) = pre_commit::check(&repo)?;
            (output, i32::from(blocked))
        }
        arguments::Command::Status => {
            let report = status::status(&repo)?;
            status_output(&report)
        }
    };

    let text = if msg.is_empty() {
        msg
    } else {
        format!("{msg}\n")
    };
    let output = output::Output {
        success: code == EXIT_OK,
        text,
        warnings,
    };
    Ok(output)
}
