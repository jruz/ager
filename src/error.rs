use crate::encrypt;
use crate::identity;
use crate::repo;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("decrypt: {0}")]
    Decrypt(String),

    #[error(transparent)]
    Encrypt(#[from] encrypt::Error),

    #[error(transparent)]
    Identity(#[from] identity::Error),

    #[error("init: {0}")]
    Init(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Repo(#[from] repo::Error),
}
