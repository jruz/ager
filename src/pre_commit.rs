use crate::repo;
use crate::status;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Status(#[from] status::Error),
}

fn entry_message(entry: &status::EntryStatus) -> Option<(String, bool)> {
    let name = &entry.entry;
    let (message, blocked) = match entry.state {
        status::EntryState::Ok => return None,
        status::EntryState::NeedsEncrypt => (
            format!("{name}: local changes are not encrypted; run ager encrypt before committing"),
            true,
        ),
        status::EntryState::Conflict => (
            format!(
                "{name}: both copies changed; ager encrypt --force overwrites {name}.age, or ager decrypt --force overwrites {name}; choose which copy to keep"
            ),
            true,
        ),
        status::EntryState::NeedsDecrypt => (
            format!("{name}: encrypted copy changed; run ager decrypt to update the local copy"),
            false,
        ),
        status::EntryState::NoLockEntry => (
            format!("{name}: no saved state; run ager status and choose which copy to keep"),
            false,
        ),
        status::EntryState::Missing => (
            format!(
                "{name}: neither copy exists; restore a copy or remove the entry from ager.yaml"
            ),
            false,
        ),
    };
    let level = if blocked { "error" } else { "warning" };
    let message = format!("{level}: {message}");
    Some((message, blocked))
}

fn report_output(report: &status::StatusReport) -> (String, bool) {
    let mut messages = Vec::new();
    let mut blocked = false;
    match report.lock_protection {
        status::LockProtection::Protected => {}
        status::LockProtection::Tracked => {
            let message = "error: ager-lock.yaml is in the Git index; run git rm --cached -- ager-lock.yaml from the repository root to keep it local, then run ager init".to_string();
            messages.push(message);
            blocked = true;
        }
        status::LockProtection::Unignored => {
            let message =
                "warning: ager-lock.yaml is not ignored; run ager init before staging files"
                    .to_string();
            messages.push(message);
        }
    }
    for entry in &report.entries {
        if entry.tracked {
            messages.push(format!("error: {} is plaintext in the Git index; run git rm --cached -- {:?} from the repository root to keep it local, then ignore it", entry.entry, entry.entry));
            blocked = true;
        }
        if !entry.gitignored && !entry.tracked {
            messages.push(format!(
                "warning: {} is not ignored; add it to .gitignore before staging files",
                entry.entry
            ));
        }
        if report.lock_protection != status::LockProtection::Tracked
            && let Some((message, entry_blocked)) = entry_message(entry)
        {
            messages.push(message);
            blocked |= entry_blocked;
        }
    }
    (messages.join("\n"), blocked)
}

pub fn check(repo: &repo::Repo) -> Result<(String, bool), Error> {
    let report = status::status(repo)?;
    let output = report_output(&report);
    Ok(output)
}
