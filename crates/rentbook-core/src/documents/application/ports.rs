use std::collections::BTreeSet;

use thiserror::Error;

use crate::documents::domain::{BlobAddress, Document, DocumentLink, EntityKind, FileType};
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LinkedState {
    #[default]
    All,
    Unlinked,
    Linked,
}

/// Which documents to list. Every condition that is set must hold; the default lists them all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentFilter {
    /// Matched anywhere in the original file name or the note, ignoring ASCII case.
    pub search: Option<String>,
    pub linked: LinkedState,
    /// A document must be linked to at least one record of every group. Its links may meet the
    /// groups through different records, and an empty group matches nothing.
    pub link_groups: Vec<BTreeSet<DocumentLink>>,
    pub file_types: Option<BTreeSet<FileType>>,
}

impl DocumentFilter {
    pub fn matches(&self, document: &Document) -> bool {
        let named = self.search.as_deref().is_none_or(|search| {
            let search = search.to_ascii_lowercase();
            let holds = |text: &str| text.to_ascii_lowercase().contains(&search);
            holds(document.original_name()) || document.note().is_some_and(holds)
        });
        let in_state = match self.linked {
            LinkedState::All => true,
            LinkedState::Unlinked => !document.has_links(),
            LinkedState::Linked => document.has_links(),
        };
        let in_groups = self
            .link_groups
            .iter()
            .all(|group| document.links().iter().any(|link| group.contains(link)));
        let of_type = self
            .file_types
            .as_ref()
            .is_none_or(|types| types.contains(&document.file_type()));
        named && in_state && in_groups && of_type
    }
}

pub trait DocumentRepository {
    /// The highest document id committed or staged in this transaction, plus one.
    fn next_id(&self) -> Result<DocumentId, DocumentRepositoryError>;
    fn get(&self, id: DocumentId) -> Result<Option<Document>, DocumentRepositoryError>;
    /// Inserts a new document or replaces the stored one, links included. Fails with `Storage`
    /// when another document already holds the same blob address.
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
    /// The one document stored at `address`, if any.
    fn find_by_address(
        &self,
        address: &BlobAddress,
    ) -> Result<Option<DocumentId>, DocumentRepositoryError>;
    fn address_in_use(&self, address: &BlobAddress) -> Result<bool, DocumentRepositoryError>;
}
