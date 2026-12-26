//! Documents application layer: the store port, the existence check for linked records and the
//! use cases that attach, link, list, browse, rename, annotate, unlink and delete documents.

mod linked_entities;
mod ports;
mod use_cases;

pub use linked_entities::{LinkedEntityLookup, RepositoryLinkedEntities};
pub use ports::{DocumentFilter, DocumentRepository, DocumentRepositoryError, LinkedState};
pub use use_cases::{
    attach_document, browse_documents, bulk_link_documents, link_document, list_documents,
    remove_record_documents, rename_document, set_document_note, unlink_document, AttachOutcome,
    AttachedDocument, DocumentBrowse, DocumentCounts, DocumentQuery, LinkChange,
};
/// These do not check a Deduction's evidence: outside the core, delete through `application`.
pub(crate) use use_cases::{bulk_delete_documents, delete_document};
