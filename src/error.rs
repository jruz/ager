#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("encrypt: {0}")]
    Encrypt(String),

    #[error("git: {0}")]
    Git(String),

    #[error("identity: {0}")]
    Identity(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
