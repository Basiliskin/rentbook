use thiserror::Error;

use crate::shared::DocumentId;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DocumentsError {
    #[error("a document can be at most 25 MB")]
    TooLarge,
    #[error("a document needs a file name")]
    EmptyName,
    #[error("a document name can be at most 255 characters")]
    NameTooLong,
    #[error("a document note can be at most 2000 characters")]
    NoteTooLong,
    #[error("that kind of record cannot hold documents")]
    UnknownEntityKind,
    #[error("a stored document address is malformed")]
    InvalidBlobAddress,
    #[error("this file is already stored as a document")]
    AlreadyStored(DocumentId),
    #[error("unlinked documents cannot be filtered by a record")]
    UnlinkedWithRecord,
}
