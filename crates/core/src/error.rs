use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("platform error: {0}")]
    PlatformError(String),
    #[error("ambiguous: {0}")]
    Ambiguous(String),
}
