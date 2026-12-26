//! Browsing Documents has to know which of them are Evidence, so it touches Documents and Billing
//! and lives here, beside document removal.

use std::collections::BTreeSet;

use crate::documents::application::{
    browse_documents, DocumentBrowse, DocumentQuery, DocumentRepository, LinkedState,
};
use crate::shared::DocumentId;

use super::{AppError, UnitOfWorkTransaction};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDocumentBrowse {
    pub browse: DocumentBrowse,
    /// The listed Documents that prove a Deduction not undone, in the order they are listed.
    pub evidence: Vec<DocumentId>,
}

/// INV-D23: a Document proving a Deduction not undone is listed as Linked, even with no Links,
/// and is never listed or counted as Unlinked.
pub fn browse_stored_documents(
    tx: &mut dyn UnitOfWorkTransaction,
    query: DocumentQuery,
) -> Result<StoredDocumentBrowse, AppError> {
    let live: BTreeSet<DocumentId> = tx.deposits().0.live_evidence()?.into_iter().collect();
    let asked = query.linked;
    let query = DocumentQuery {
        linked: match asked {
            // The Documents context would leave out evidence that has no Links.
            LinkedState::Linked => LinkedState::All,
            LinkedState::All | LinkedState::Unlinked => asked,
        },
        ..query
    };

    let (documents, properties, leases, _, expenses, _) = tx.document_linking();
    let mut browse = browse_documents(documents, properties, leases, expenses, query)?;
    browse.documents.retain(|document| {
        let is_evidence = live.contains(&document.id());
        match asked {
            LinkedState::All => true,
            LinkedState::Linked => document.has_links() || is_evidence,
            LinkedState::Unlinked => !is_evidence,
        }
    });
    browse.counts.unlinked -= without_links(documents, &live)?;

    let evidence = browse
        .documents
        .iter()
        .map(|document| document.id())
        .filter(|id| live.contains(id))
        .collect();
    Ok(StoredDocumentBrowse { browse, evidence })
}

fn without_links(
    documents: &dyn DocumentRepository,
    ids: &BTreeSet<DocumentId>,
) -> Result<usize, AppError> {
    let linked: BTreeSet<DocumentId> = documents
        .all_links()?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    Ok(ids.difference(&linked).count())
}
