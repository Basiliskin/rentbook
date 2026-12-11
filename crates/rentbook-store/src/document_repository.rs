use rentbook_core::documents::application::{DocumentRepository, DocumentRepositoryError};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, DocumentsError, EntityKind,
    ViewableKind,
};
use rentbook_core::shared::DocumentId;
use rusqlite::{params, Connection, OptionalExtension, Row};
use thiserror::Error;

use crate::mapping::{
    count_from_sql, date_from_sql, date_to_sql, id_from_sql, id_to_sql, MappingError,
};

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored document value is invalid: {0}")]
    Invalid(#[from] DocumentsError),
    #[error("unknown viewable kind {0:?}")]
    UnknownViewableKind(String),
    #[error("document size {0} does not fit in a database integer")]
    SizeTooLarge(u64),
    #[error("document {0:?} was not found")]
    NotFound(DocumentId),
}

impl From<StoreError> for DocumentRepositoryError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NotFound(id) => DocumentRepositoryError::NotFound(id),
            other => DocumentRepositoryError::Storage(other.to_string()),
        }
    }
}

fn viewable_kind_text(kind: ViewableKind) -> &'static str {
    match kind {
        ViewableKind::Png => "png",
        ViewableKind::Jpeg => "jpeg",
        ViewableKind::Gif => "gif",
        ViewableKind::Webp => "webp",
        ViewableKind::Pdf => "pdf",
    }
}

fn viewable_kind_from_text(text: &str) -> Result<ViewableKind, StoreError> {
    match text {
        "png" => Ok(ViewableKind::Png),
        "jpeg" => Ok(ViewableKind::Jpeg),
        "gif" => Ok(ViewableKind::Gif),
        "webp" => Ok(ViewableKind::Webp),
        "pdf" => Ok(ViewableKind::Pdf),
        other => Err(StoreError::UnknownViewableKind(other.to_owned())),
    }
}

/// Documents and their links in `documents_document` / `documents_link` of a borrowed
/// connection. Writes run inside a savepoint and never open a transaction of their own.
pub struct SqliteDocumentRepository<'c> {
    conn: &'c Connection,
}

struct DocumentRow {
    id: i64,
    blob_address: String,
    size: i64,
    mime: String,
    original_name: String,
    added_at: String,
    viewable_kind: Option<String>,
}

impl DocumentRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            blob_address: row.get(1)?,
            size: row.get(2)?,
            mime: row.get(3)?,
            original_name: row.get(4)?,
            added_at: row.get(5)?,
            viewable_kind: row.get(6)?,
        })
    }
}

impl<'c> SqliteDocumentRepository<'c> {
    pub fn new(conn: &'c Connection) -> Self {
        Self { conn }
    }

    fn load(&self, id: DocumentId) -> Result<Option<Document>, StoreError> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT id, blob_address, size, mime, original_name, added_at, viewable_kind \
                 FROM documents_document WHERE id = ?1",
            )?
            .query_row([id_to_sql(id.raw())?], DocumentRow::read)
            .optional()?;
        row.map(|row| self.document_from(row)).transpose()
    }

    fn document_from(&self, row: DocumentRow) -> Result<Document, StoreError> {
        let viewable_kind = row
            .viewable_kind
            .as_deref()
            .map(viewable_kind_from_text)
            .transpose()?;
        Ok(Document::restore(DocumentParts {
            id: DocumentId::from_raw(id_from_sql(row.id)?),
            file: DocumentFile {
                blob_address: BlobAddress::parse(&row.blob_address)?,
                size: count_from_sql("size", row.size)?,
                mime: row.mime,
                original_name: row.original_name,
                viewable_kind,
            },
            added_at: date_from_sql(&row.added_at)?,
            links: self.links_of(row.id)?,
        }))
    }

    fn links_of(&self, document_id: i64) -> Result<Vec<DocumentLink>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT entity_kind, entity_id FROM documents_link \
             WHERE document_id = ?1 ORDER BY rowid",
        )?;
        let rows = stmt
            .query_map([document_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(kind, entity_id)| {
                Ok(DocumentLink {
                    kind: EntityKind::parse(&kind)?,
                    entity_id: id_from_sql(entity_id)?,
                })
            })
            .collect()
    }

    fn write(&self, document: &Document) -> Result<(), StoreError> {
        let id = id_to_sql(document.id().raw())?;
        let size = i64::try_from(document.size())
            .map_err(|_| StoreError::SizeTooLarge(document.size()))?;
        self.conn
            .prepare_cached(
                "INSERT INTO documents_document \
                 (id, blob_address, size, mime, original_name, added_at, viewable_kind) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                 ON CONFLICT (id) DO UPDATE SET blob_address = excluded.blob_address, \
                 size = excluded.size, mime = excluded.mime, \
                 original_name = excluded.original_name, added_at = excluded.added_at, \
                 viewable_kind = excluded.viewable_kind",
            )?
            .execute(params![
                id,
                document.blob_address().as_str(),
                size,
                document.mime(),
                document.original_name(),
                date_to_sql(document.added_at())?,
                document.viewable_kind().map(viewable_kind_text),
            ])?;
        self.remove_links(id)?;
        let mut insert = self.conn.prepare_cached(
            "INSERT INTO documents_link (document_id, entity_kind, entity_id) VALUES (?1, ?2, ?3)",
        )?;
        for link in document.links() {
            insert.execute(params![id, link.kind.as_text(), id_to_sql(link.entity_id)?])?;
        }
        Ok(())
    }

    fn remove_links(&self, document_id: i64) -> Result<(), StoreError> {
        self.conn
            .prepare_cached("DELETE FROM documents_link WHERE document_id = ?1")?
            .execute([document_id])?;
        Ok(())
    }

    fn remove(&self, id: DocumentId) -> Result<(), StoreError> {
        let raw = id_to_sql(id.raw())?;
        self.remove_links(raw)?;
        let deleted = self
            .conn
            .prepare_cached("DELETE FROM documents_document WHERE id = ?1")?
            .execute([raw])?;
        if deleted == 0 {
            return Err(StoreError::NotFound(id));
        }
        Ok(())
    }

    fn linked_to(&self, kind: EntityKind, entity_id: u64) -> Result<Vec<Document>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT DISTINCT document_id FROM documents_link \
             WHERE entity_kind = ?1 AND entity_id = ?2 ORDER BY document_id",
        )?;
        let ids = stmt
            .query_map(params![kind.as_text(), id_to_sql(entity_id)?], |row| {
                row.get::<_, i64>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut documents = Vec::with_capacity(ids.len());
        for id in ids {
            let id = DocumentId::from_raw(id_from_sql(id)?);
            if let Some(document) = self.load(id)? {
                documents.push(document);
            }
        }
        Ok(documents)
    }

    fn uses_address(&self, address: &BlobAddress) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM documents_document WHERE blob_address = ?1)",
            )?
            .query_row([address.as_str()], |row| row.get(0))?)
    }

    /// Groups one document's statements so a failure leaves none of them behind.
    fn in_savepoint(
        &self,
        work: impl FnOnce() -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        self.conn.execute_batch("SAVEPOINT documents_write")?;
        match work() {
            Ok(()) => Ok(self.conn.execute_batch("RELEASE documents_write")?),
            Err(error) => {
                // The original failure is what the caller needs; a failed rollback here
                // surfaces on the caller's next statement or commit.
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO documents_write; RELEASE documents_write");
                Err(error)
            }
        }
    }
}

impl DocumentRepository for SqliteDocumentRepository<'_> {
    fn next_id(&self) -> Result<DocumentId, DocumentRepositoryError> {
        let highest: Option<i64> = self
            .conn
            .query_row("SELECT MAX(id) FROM documents_document", [], |row| {
                row.get(0)
            })
            .map_err(StoreError::from)?;
        let highest = highest
            .map(id_from_sql)
            .transpose()
            .map_err(StoreError::from)?;
        Ok(DocumentId::from_raw(highest.map_or(1, |id| id + 1)))
    }

    fn get(&self, id: DocumentId) -> Result<Option<Document>, DocumentRepositoryError> {
        Ok(self.load(id)?)
    }

    fn save(&mut self, document: &Document) -> Result<(), DocumentRepositoryError> {
        Ok(self.in_savepoint(|| self.write(document))?)
    }

    fn delete(&mut self, id: DocumentId) -> Result<(), DocumentRepositoryError> {
        Ok(self.in_savepoint(|| self.remove(id))?)
    }

    fn list_for(
        &self,
        kind: EntityKind,
        entity_id: u64,
    ) -> Result<Vec<Document>, DocumentRepositoryError> {
        Ok(self.linked_to(kind, entity_id)?)
    }

    fn address_in_use(&self, address: &BlobAddress) -> Result<bool, DocumentRepositoryError> {
        Ok(self.uses_address(address)?)
    }
}
