mod add;
mod cli;
mod config;
mod decrypt;
mod encrypt;
mod env;
mod error;
mod gitignore;
mod identity;
mod init;
mod lockfile;
mod repo;
mod selection;
mod status;
mod version;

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

fn format_status_table(results: &[status::EntryStatus]) -> String {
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

        table.add_row(vec![Cell::new(&es.entry), state_cell, gitignored_cell]);
    }

    table.to_string()
}

fn format_status_report(report: &status::StatusReport) -> String {
    let table = format_status_table(&report.entries);
    let Some(identity) = &report.identity else {
        return table;
    };
    let lines = [format!("identity: {identity}"), table];
    lines.join("\n")
}

fn error_messages(results: &[status::EntryStatus]) -> Vec<String> {
    let mut messages = Vec::new();
    for es in results {
        match es.state {
            status::EntryState::NeedsEncrypt => {
                messages.push(format!(
                    "{}: encrypt this file to update its .age copy",
                    es.entry
                ));
            }
            status::EntryState::NeedsDecrypt => {
                messages.push(format!(
                    "{}: decrypt this file to update the local copy",
                    es.entry
                ));
            }
            status::EntryState::Conflict => {
                messages.push(format!(
                    "{}: both files changed; {OVERWRITE_CHOICES}",
                    es.entry
                ));
            }
            status::EntryState::NoLockEntry => {
                messages.push(format!("{}: no saved state; {OVERWRITE_CHOICES}", es.entry));
            }
            status::EntryState::Missing => {
                messages.push(format!("{}: neither the local file nor its .age copy was found; restore a copy before continuing", es.entry));
            }
            status::EntryState::Ok => {}
        }
    }
    for es in results {
        if es.tracked {
            messages.push(format!(
                "{}: already tracked by Git; .gitignore does not protect tracked files",
                es.entry
            ));
        }
    }
    messages
}

fn has_failure(results: &[status::EntryStatus]) -> bool {
    results
        .iter()
        .any(|es| es.state != status::EntryState::Ok || !es.gitignored || es.tracked)
}

fn status_output(report: &status::StatusReport) -> (String, i32) {
    let errors = error_messages(&report.entries);
    let status_output = format_status_report(report);
    let mut lines = vec![status_output];
    for msg in &errors {
        lines.push(format!("\x1b[31merror: {msg}\x1b[0m"));
    }
    let failed = has_failure(&report.entries);
    let code = i32::from(failed);
    let output = lines.join("\n");
    (output, code)
}

fn run() -> Result<(String, i32), error::Error> {
    let cli: cli::Cli = clap::Parser::parse();
    let repo = repo::discover()?;

    let (msg, code) = match cli.command {
        cli::Command::Add { path } => {
            let entry = add::add(&repo, &path)?;
            (format!("added: {entry}"), EXIT_OK)
        }
        cli::Command::Decrypt { force, path } => {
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
        cli::Command::Encrypt { force, path } => {
            let path = path.as_deref();
            let results = encrypt::encrypt(&repo, force, path)?;
            let has_errors = results.iter().any(|result| {
                matches!(
                    result,
                    encrypt::EntryResult::PlainNotFound(_)
                        | encrypt::EntryResult::NoLockEntry(_)
                        | encrypt::EntryResult::AgeChangedExternally(_)
                        | encrypt::EntryResult::BothChanged(_)
                )
            });
            let mut lines: Vec<String> = results
                .iter()
                .map(|result| match result {
                    encrypt::EntryResult::Encrypted(entry) => format!("encrypted: {entry}"),
                    encrypt::EntryResult::Unchanged(entry) => format!("unchanged: {entry}"),
                    encrypt::EntryResult::PlainNotFound(entry) => {
                        format!("error: {entry}: local file not found; restore it before encrypting")
                    }
                    encrypt::EntryResult::NoLockEntry(entry) => {
                        format!("error: {entry}: no saved state; {OVERWRITE_CHOICES}")
                    }
                    encrypt::EntryResult::AgeChangedExternally(entry) => {
                        format!("error: {entry}: encrypted file changed; decrypt it before encrypting again")
                    }
                    encrypt::EntryResult::BothChanged(entry) => {
                        format!("error: {entry}: both files changed; {OVERWRITE_CHOICES}")
                    }
                })
                .collect();

            for result in &results {
                if let encrypt::EntryResult::Encrypted(entry) = result
                    && gitignore::ensure_gitignored(&repo.gitignore, entry).map_err(|source| {
                        error::Error::Io {
                            path: repo.gitignore.display().to_string(),
                            source,
                        }
                    })?
                {
                    lines.push(format!("gitignore: {entry}"));
                }
            }

            let code = i32::from(has_errors);
            (lines.join("\n"), code)
        }
        cli::Command::Init => (init::init(&repo)?, EXIT_OK),
        cli::Command::Status => {
            let report = status::status(&repo)?;
            status_output(&report)
        }
    };

    Ok((msg, code))
}

fn main() {
    match run() {
        Ok((msg, code)) => {
            println!("{msg}");
            if code != EXIT_OK {
                std::process::exit(code);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
