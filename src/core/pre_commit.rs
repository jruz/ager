use crate::core::repo;
use crate::core::status;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Status(#[from] status::Error),
}

#[derive(Debug, Eq, PartialEq)]
pub enum Finding {
    Conflict(String),
    LockTracked,
    LockUnignored,
    Missing(String),
    NeedsDecrypt(String),
    NeedsEncrypt(String),
    NoLockEntry(String),
    PlaintextTracked(String),
    Unignored(String),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Report {
    pub blocked: bool,
    pub findings: Vec<Finding>,
}

fn entry_finding(name: String, state: &status::EntryState) -> Option<Finding> {
    let finding = match state {
        status::EntryState::Ok => return None,
        status::EntryState::NeedsEncrypt => Finding::NeedsEncrypt(name),
        status::EntryState::Conflict => Finding::Conflict(name),
        status::EntryState::NeedsDecrypt => Finding::NeedsDecrypt(name),
        status::EntryState::NoLockEntry => Finding::NoLockEntry(name),
        status::EntryState::Missing => Finding::Missing(name),
    };
    Some(finding)
}

fn blocks_commit(finding: &Finding) -> bool {
    matches!(
        finding,
        Finding::LockTracked
            | Finding::PlaintextTracked(_)
            | Finding::NeedsEncrypt(_)
            | Finding::Conflict(_)
    )
}

pub fn evaluate(report: status::Report) -> Report {
    let mut findings = Vec::new();
    match report.lock_protection {
        status::LockProtection::Protected => {}
        status::LockProtection::Tracked => findings.push(Finding::LockTracked),
        status::LockProtection::Unignored => findings.push(Finding::LockUnignored),
    }
    for entry in report.entries {
        if entry.tracked {
            let name = entry.name.clone();
            let finding = Finding::PlaintextTracked(name);
            findings.push(finding);
        }
        if !entry.gitignored && !entry.tracked {
            let name = entry.name.clone();
            let finding = Finding::Unignored(name);
            findings.push(finding);
        }
        if report.lock_protection != status::LockProtection::Tracked
            && let Some(finding) = entry_finding(entry.name, &entry.state)
        {
            findings.push(finding);
        }
    }
    let blocked = findings.iter().any(blocks_commit);
    Report { blocked, findings }
}

pub fn check(repo: &repo::Repo) -> Result<Report, Error> {
    let report = status::status(repo)?;
    let evaluated = evaluate(report);
    Ok(evaluated)
}

#[cfg(test)]
mod tests {
    use crate::core::pre_commit;
    use crate::core::status;

    #[test]
    fn state_findings_preserve_commit_policy() {
        let encrypt_name = "entry".to_string();
        let needs_encrypt = pre_commit::Finding::NeedsEncrypt(encrypt_name);
        let conflict_name = "entry".to_string();
        let conflict = pre_commit::Finding::Conflict(conflict_name);
        let decrypt_name = "entry".to_string();
        let needs_decrypt = pre_commit::Finding::NeedsDecrypt(decrypt_name);
        let unrecorded_name = "entry".to_string();
        let no_lock_entry = pre_commit::Finding::NoLockEntry(unrecorded_name);
        let missing_name = "entry".to_string();
        let missing = pre_commit::Finding::Missing(missing_name);
        let cases = [
            (status::EntryState::Ok, None, false),
            (status::EntryState::NeedsEncrypt, Some(needs_encrypt), true),
            (status::EntryState::Conflict, Some(conflict), true),
            (status::EntryState::NeedsDecrypt, Some(needs_decrypt), false),
            (status::EntryState::NoLockEntry, Some(no_lock_entry), false),
            (status::EntryState::Missing, Some(missing), false),
        ];
        for (state, finding, blocked) in cases {
            let report = pre_commit::evaluate(status::Report {
                entries: vec![status::Entry {
                    gitignored: true,
                    name: "entry".to_string(),
                    state,
                    tracked: false,
                }],
                identity: None,
                lock_protection: status::LockProtection::Protected,
            });
            assert_eq!(report.findings, finding.into_iter().collect::<Vec<_>>());
            assert_eq!(report.blocked, blocked);
        }
    }

    #[test]
    fn tracked_lock_suppresses_state_findings_but_not_index_findings() {
        let report = pre_commit::evaluate(status::Report {
            entries: vec![
                status::Entry {
                    gitignored: false,
                    name: "tracked".to_string(),
                    state: status::EntryState::Conflict,
                    tracked: true,
                },
                status::Entry {
                    gitignored: false,
                    name: "unignored".to_string(),
                    state: status::EntryState::NeedsEncrypt,
                    tracked: false,
                },
            ],
            identity: None,
            lock_protection: status::LockProtection::Tracked,
        });
        assert_eq!(
            report.findings,
            vec![
                pre_commit::Finding::LockTracked,
                pre_commit::Finding::PlaintextTracked("tracked".to_string()),
                pre_commit::Finding::Unignored("unignored".to_string()),
            ]
        );
        assert!(report.blocked);
    }

    #[test]
    fn unignored_lock_warns_without_blocking() {
        let report = pre_commit::evaluate(status::Report {
            entries: Vec::new(),
            identity: None,
            lock_protection: status::LockProtection::Unignored,
        });
        assert_eq!(report.findings, vec![pre_commit::Finding::LockUnignored]);
        assert!(!report.blocked);
    }
}
