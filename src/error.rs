#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("git: {0}")]
    Git(String),

    #[error("identity: {0}")]
    Identity(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
