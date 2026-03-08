mod check;
mod cli;
mod decrypt;
mod encrypt;
mod error;
mod gitignore;
mod identity;
mod init;
mod manifest;
mod repo;
mod status;

const EXIT_OK: i32 = 0;

fn format_check_failure(failure: &check::CheckFailure) -> String {
    match failure {
        check::CheckFailure::InvalidAgeData(err) => format!("invalid .age data ({err})"),
        check::CheckFailure::MissingAgeFile => "no .age file".to_string(),
        check::CheckFailure::NotGitignored => "not gitignored".to_string(),
    }
}

fn run() -> Result<(String, i32), error::Error> {
    let cli: cli::Cli = clap::Parser::parse();
    let repo = repo::discover()?;

    let (msg, code) = match cli.command {
        cli::Command::Check => {
            let results = check::check(&repo)?;
            let all_passed = results.iter().all(|ec| ec.failures.is_empty());
            let msg = results
                .iter()
                .map(|ec| {
                    if ec.failures.is_empty() {
                        format!("OK: {}", ec.entry)
                    } else {
                        let reasons = ec
                            .failures
                            .iter()
                            .map(format_check_failure)
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("FAIL: {} ({reasons})", ec.entry)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let code = i32::from(!all_passed);
            (msg, code)
        }
        cli::Command::Decrypt => {
            let results = decrypt::decrypt(&repo)?;
            let msg = results
                .iter()
                .map(|result| match result {
                    decrypt::EntryResult::Decrypted(entry) => format!("decrypted: {entry}"),
                    decrypt::EntryResult::Skipped(entry) => format!("skip: {entry}"),
                })
                .collect::<Vec<_>>()
                .join("\n");
            (msg, EXIT_OK)
        }
        cli::Command::Encrypt => {
            let results = encrypt::encrypt(&repo)?;
            let mut lines: Vec<String> = results
                .iter()
                .map(|result| match result {
                    encrypt::EntryResult::Encrypted(entry) => format!("encrypted: {entry}"),
                    encrypt::EntryResult::Skipped(entry) => format!("skip: {entry}"),
                    encrypt::EntryResult::Unchanged(entry) => format!("unchanged: {entry}"),
                })
                .collect();

            for result in &results {
                if let encrypt::EntryResult::Encrypted(entry) = result
                    && gitignore::ensure_gitignored(&repo.gitignore, entry)?
                {
                    lines.push(format!("gitignore: {entry}"));
                }
            }

            (lines.join("\n"), EXIT_OK)
        }
        cli::Command::Init => (init::init(&repo)?, EXIT_OK),
        cli::Command::Status => {
            let results = status::status(&repo)?;
            let msg = results
                .iter()
                .map(|es| {
                    let plain = if es.plain_exists { "yes" } else { "no" };
                    let encrypted = if es.encrypted_exists { "yes" } else { "no" };
                    format!("{} plain:{plain} encrypted:{encrypted}", es.entry)
                })
                .collect::<Vec<_>>()
                .join("\n");
            (msg, EXIT_OK)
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
