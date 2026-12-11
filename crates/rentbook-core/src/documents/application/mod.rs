//! Documents application layer: the store port, the existence check for linked records and the
//! use cases that attach, list, browse and delete documents.

mod linked_entities;
mod ports;
mod use_cases;

pub use linked_entities::{LinkedEntityLookup, RepositoryLinkedEntities};
pub use ports::{DocumentFilter, DocumentRepository, DocumentRepositoryError};
pub use use_cases::{
    attach_document, browse_documents, delete_document, list_documents, remove_lease_documents,
    DocumentBrowse, DocumentCounts, DocumentQuery,
};
