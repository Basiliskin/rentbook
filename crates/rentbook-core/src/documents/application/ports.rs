use thiserror::Error;

use crate::documents::domain::{BlobAddress, Document, EntityKind};
use crate::shared::DocumentId;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DocumentRepositoryError {
    #[error("document {0:?} was not found")]
    NotFound(DocumentId),
    #[error("document {0:?} already exists")]
    AlreadyExists(DocumentId),
    #[error("document storage failed: {0}")]
    Storage(String),
}

pub trait DocumentRepository {
    /// The highest document id committed or staged in this transaction, plus one.
    fn next_id(&self) -> Result<DocumentId, DocumentRepositoryError>;
    fn get(&self, id: DocumentId) -> Result<Option<Document>, DocumentRepositoryError>;
    /// Inserts a new document or replaces the stored one, links included.
    fn save(&mut self, document: &Document) -> Result<(), DocumentRepositoryError>;
    fn delete(&mut self, id: DocumentId) -> Result<(), DocumentRepositoryError>;
    fn list_for(
        &self,
        kind: EntityKind,
        entity_id: u64,
    ) -> Result<Vec<Document>, DocumentRepositoryError>;
    fn address_in_use(&self, address: &BlobAddress) -> Result<bool, DocumentRepositoryError>;
}
