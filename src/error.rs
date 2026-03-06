#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("decrypt: {0}")]
    Decrypt(String),

    #[error("encrypt: {0}")]
    Encrypt(String),

    #[error("git: {0}")]
    Git(String),

    #[error("identity: {0}")]
    Identity(String),

    #[error("init: {0}")]
    Init(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
