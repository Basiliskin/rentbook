use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DocumentsError {
    #[error("a document can be at most 25 MB")]
    TooLarge,
    #[error("a document needs a file name")]
    EmptyName,
    #[error("that kind of record cannot hold documents")]
    UnknownEntityKind,
    #[error("a stored document address is malformed")]
    InvalidBlobAddress,
}
