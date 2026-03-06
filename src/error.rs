use crate::decrypt;
use crate::encrypt;
use crate::repo;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Decrypt(#[from] decrypt::Error),

    #[error(transparent)]
    Encrypt(#[from] encrypt::Error),

    #[error("init: {0}")]
    Init(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Repo(#[from] repo::Error),
}
