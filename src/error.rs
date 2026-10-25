use crate::add;
use crate::decrypt;
use crate::encrypt;
use crate::init;
use crate::repo;
use crate::status;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Add(#[from] add::Error),

    #[error(transparent)]
    Decrypt(#[from] decrypt::Error),

    #[error(transparent)]
    Encrypt(#[from] encrypt::Error),

    #[error(transparent)]
    Init(#[from] init::Error),

    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error(transparent)]
    Repo(#[from] repo::Error),

    #[error(transparent)]
    Status(#[from] status::Error),
}
