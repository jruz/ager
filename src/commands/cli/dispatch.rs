use crate::commands::cli::{arguments, error, render};
use crate::core::{add, decrypt, encrypt, hooks, init, pre_commit, repo, status};
use crate::utils::output;

const EXIT_OK: i32 = 0;

fn hook_status_output(repo: &repo::Repo) -> Result<(String, i32), error::Error> {
    let count = hooks::changed_count(repo)?;
    if count == 0 {
        return Ok((String::new(), EXIT_OK));
    }
    let report = status::status(repo)?;
    let output = render::hook_status_output(count, &report);
    Ok(output)
}

pub fn run(cli: arguments::Cli) -> Result<output::Output, error::Error> {
    let repo = repo::discover()?;
    let (msg, code) = match cli.command {
        arguments::Command::Add { path } => {
            let report = add::add(&repo, &path)?;
            let output = render::add_output(&report);
            return Ok(output);
        }
        arguments::Command::Decrypt { force, path } => {
            let selected_path = path.as_deref();
            let results = decrypt::decrypt(&repo, force, selected_path)?;
            render::decryption_output(&results)
        }
        arguments::Command::Encrypt {
            force,
            path,
            reencrypt,
        } => {
            let selected_path = path.as_deref();
            let report = encrypt::encrypt(&repo, force, reencrypt, selected_path)?;
            let output = render::encrypt_output(&report, reencrypt);
            return Ok(output);
        }
        arguments::Command::Init => {
            let report = init::init(&repo)?;
            (render::init_output(&report), EXIT_OK)
        }
        arguments::Command::HookStatus => hook_status_output(&repo)?,
        arguments::Command::PreCommit => {
            let report = pre_commit::check(&repo)?;
            render::pre_commit_output(&report)
        }
        arguments::Command::Status => {
            let report = status::status(&repo)?;
            render::status_output(&report)
        }
    };
    let warnings = Vec::new();
    let output = render::command_output(msg, code, warnings);
    Ok(output)
}
