use std::collections::BTreeSet;

use thiserror::Error;

use crate::documents::domain::{BlobAddress, Document, DocumentLink, EntityKind};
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

/// Which documents to list. Every condition that is set must hold; the default lists them all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentFilter {
    /// Matched against the original file name anywhere in it, ignoring ASCII case.
    pub search: Option<String>,
    pub unlinked_only: bool,
    /// Keeps documents linked to at least one of these records.
    pub links: Option<BTreeSet<DocumentLink>>,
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
    /// Matching documents in id order, each with all of its links.
    fn list_matching(
        &self,
        filter: &DocumentFilter,
    ) -> Result<Vec<Document>, DocumentRepositoryError>;
    fn all_links(&self) -> Result<Vec<(DocumentId, DocumentLink)>, DocumentRepositoryError>;
    /// The oldest document stored at `address` (earliest added, then lowest id), if any.
    fn find_by_address(
        &self,
        address: &BlobAddress,
    ) -> Result<Option<DocumentId>, DocumentRepositoryError>;
    fn address_in_use(&self, address: &BlobAddress) -> Result<bool, DocumentRepositoryError>;
}
