use crate::core::add;
use crate::core::decrypt;
use crate::core::encrypt;
use crate::core::hooks;
use crate::core::init;
use crate::core::pre_commit;
use crate::core::repo;
use crate::core::status;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Add(#[from] add::Error),

    #[error(transparent)]
    Decrypt(#[from] decrypt::Error),

    #[error(transparent)]
    Encrypt(#[from] encrypt::Error),

    #[error(transparent)]
    Hooks(#[from] hooks::Error),

    #[error(transparent)]
    Init(#[from] init::Error),

    #[error(transparent)]
    PreCommit(#[from] pre_commit::Error),

    #[error(transparent)]
    Repo(#[from] repo::Error),

    #[error(transparent)]
    Status(#[from] status::Error),
}
