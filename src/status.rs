use crate::error;
use crate::manifest;
use crate::repo::Repo;

pub fn status(repo: &Repo) -> Result<Vec<String>, error::Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;

    let messages = entries
        .iter()
        .map(|entry| {
            let plain = if repo.root.join(entry).exists() {
                "yes"
            } else {
                "no"
            };
            let encrypted = if repo.root.join(format!("{entry}.age")).exists() {
                "yes"
            } else {
                "no"
            };
            format!("{entry} plain:{plain} encrypted:{encrypted}")
        })
        .collect();

    Ok(messages)
}
