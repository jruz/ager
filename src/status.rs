use crate::manifest;
use crate::repo::Repo;

pub struct EntryStatus {
    pub encrypted_exists: bool,
    pub entry: String,
    pub plain_exists: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub fn status(repo: &Repo) -> Result<Vec<EntryStatus>, Error> {
    let entries = manifest::read_manifest(&repo.manifest)?;

    let results = entries
        .into_iter()
        .map(|entry| {
            let plain_exists = repo.root.join(&entry).exists();
            let encrypted_exists = repo.root.join(format!("{entry}.age")).exists();
            EntryStatus {
                encrypted_exists,
                entry,
                plain_exists,
            }
        })
        .collect();

    Ok(results)
}
