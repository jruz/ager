mod cli;
mod config;
mod decrypt;
mod encrypt;
mod error;
mod gitignore;
mod identity;
mod init;
mod lockfile;
mod repo;
mod status;

const EXIT_OK: i32 = 0;

fn format_bool(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn format_status_table(results: &[status::EntryStatus]) -> String {
    use comfy_table::presets::ASCII_MARKDOWN;
    use comfy_table::{Cell, Color, ContentArrangement, Table};

    let mut table = Table::new();
    table.load_preset(ASCII_MARKDOWN);
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["entry", "decrypted", "encrypted", "gitignored"]);

    for es in results {
        let gitignored_cell = if es.tracked {
            Cell::new(format_bool(es.gitignored)).fg(Color::Red)
        } else {
            Cell::new(format_bool(es.gitignored))
        };

        table.add_row(vec![
            Cell::new(&es.entry),
            Cell::new(format_bool(es.decrypted)),
            Cell::new(format_bool(es.encrypted)),
            gitignored_cell,
        ]);
    }

    table.to_string()
}

fn tracked_entries(results: &[status::EntryStatus]) -> Vec<&str> {
    results
        .iter()
        .filter(|es| es.tracked)
        .map(|es| es.entry.as_str())
        .collect()
}

fn has_failure(results: &[status::EntryStatus]) -> bool {
    results
        .iter()
        .any(|es| !es.encrypted || !es.gitignored || es.tracked)
}

fn run() -> Result<(String, i32), error::Error> {
    let cli: cli::Cli = clap::Parser::parse();
    let repo = repo::discover()?;

    let (msg, code) = match cli.command {
        cli::Command::Decrypt { force } => {
            let results = decrypt::decrypt(&repo, force)?;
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
                        format!("error: {entry} not encrypted, run ager encrypt")
                    }
                    decrypt::EntryResult::NoLockEntry(entry) => {
                        format!("error: {entry} no lock entry, run ager encrypt")
                    }
                    decrypt::EntryResult::PlainChanged(entry) => {
                        format!("error: {entry} plain changed, run ager encrypt")
                    }
                    decrypt::EntryResult::BothChanged(entry) => {
                        format!("error: {entry} both changed, use --force")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let code = i32::from(has_errors);
            (msg, code)
        }
        cli::Command::Encrypt { force } => {
            let results = encrypt::encrypt(&repo, force)?;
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
                        format!("error: {entry} not found, remove from ager.yaml")
                    }
                    encrypt::EntryResult::NoLockEntry(entry) => {
                        format!("error: {entry} no lock entry, run ager decrypt")
                    }
                    encrypt::EntryResult::AgeChangedExternally(entry) => {
                        format!("error: {entry}.age changed externally, run ager decrypt")
                    }
                    encrypt::EntryResult::BothChanged(entry) => {
                        format!("error: {entry} both changed, use --force")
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
            let results = status::status(&repo)?;
            let table = format_status_table(&results);
            let tracked = tracked_entries(&results);
            let mut lines = vec![table];
            for entry in &tracked {
                lines.push(format!("\x1b[31merror: {entry} is tracked by git\x1b[0m"));
            }
            let code = i32::from(has_failure(&results));
            (lines.join("\n"), code)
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
