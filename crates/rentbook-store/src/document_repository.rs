use std::collections::{BTreeMap, BTreeSet};

use rentbook_core::documents::application::{
    DocumentFilter, DocumentRepository, DocumentRepositoryError, LinkedState,
};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, DocumentsError, EntityKind,
    FileType, ViewableKind,
};
use rentbook_core::shared::DocumentId;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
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

fn document_from(row: DocumentRow, links: Vec<DocumentLink>) -> Result<Document, StoreError> {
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
        links,
        note: row.note,
    }))
}

fn link_from(kind: &str, entity_id: i64) -> Result<DocumentLink, StoreError> {
    Ok(DocumentLink {
        kind: EntityKind::parse(kind)?,
        entity_id: id_from_sql(entity_id)?,
    })
}

/// A WHERE clause over `documents_document d` and its values in placeholder order. Only `?`
/// placeholders are generated; every value, the search text included, is bound.
fn matching_clause(filter: &DocumentFilter) -> Result<(String, Vec<Value>), StoreError> {
    let mut clause = String::from("1");
    let mut values = Vec::new();
    if let Some(search) = &filter.search {
        clause.push_str(
            " AND (d.original_name LIKE '%' || ? || '%' ESCAPE '\\' \
             OR COALESCE(d.note, '') LIKE '%' || ? || '%' ESCAPE '\\')",
        );
        let term = like_literal(search);
        values.push(Value::Text(term.clone()));
        values.push(Value::Text(term));
    }
    match filter.linked {
        LinkedState::All => {}
        LinkedState::Unlinked => clause.push_str(
            " AND NOT EXISTS (SELECT 1 FROM documents_link m WHERE m.document_id = d.id)",
        ),
        LinkedState::Linked => clause
            .push_str(" AND EXISTS (SELECT 1 FROM documents_link m WHERE m.document_id = d.id)"),
    }
    for group in &filter.link_groups {
        clause.push_str(
            " AND EXISTS (SELECT 1 FROM documents_link m WHERE m.document_id = d.id AND (0",
        );
        for link in group {
            clause.push_str(" OR (m.entity_kind = ? AND m.entity_id = ?)");
            values.push(Value::Text(link.kind.as_text().to_owned()));
            values.push(Value::Integer(id_to_sql(link.entity_id)?));
        }
        clause.push_str("))");
    }
    if let Some(types) = &filter.file_types {
        clause.push_str(" AND (0");
        for kind in ViewableKind::ALL {
            if types.contains(&FileType::of(Some(kind))) {
                clause.push_str(" OR d.viewable_kind = ?");
                values.push(Value::Text(viewable_kind_text(kind).to_owned()));
            }
        }
        if types.contains(&FileType::Other) {
            clause.push_str(" OR d.viewable_kind IS NULL");
        }
        clause.push(')');
    }
    Ok((clause, values))
}

fn like_literal(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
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
    note: Option<String>,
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
            note: row.get(7)?,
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
                "SELECT id, blob_address, size, mime, original_name, added_at, viewable_kind, \
                 note FROM documents_document WHERE id = ?1",
            )?
            .query_row([id_to_sql(id.raw())?], DocumentRow::read)
            .optional()?;
        row.map(|row| {
            let links = self.links_of(row.id)?;
            document_from(row, links)
        })
        .transpose()
    }

    fn links_of(&self, document_id: i64) -> Result<Vec<DocumentLink>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT entity_kind, entity_id FROM documents_link \
             WHERE document_id = ?1 ORDER BY rowid",
        )?;
        let rows = stmt
            .query_map([document_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, i64)>>>()?;
        rows.into_iter()
            .map(|(kind, entity_id)| link_from(&kind, entity_id))
            .collect()
    }

    /// Two queries whatever the filter or the number of documents: the rows, then their links.
    fn matching(&self, filter: &DocumentFilter) -> Result<Vec<Document>, StoreError> {
        let (clause, values) = matching_clause(filter)?;
        let mut links: BTreeMap<i64, Vec<DocumentLink>> = BTreeMap::new();
        let mut stmt = self.conn.prepare(
            &[
                "SELECT l.document_id, l.entity_kind, l.entity_id FROM documents_link l \
                 WHERE l.document_id IN (SELECT d.id FROM documents_document d WHERE ",
                &clause,
                ") ORDER BY l.rowid",
            ]
            .concat(),
        )?;
        let rows = stmt
            .query_map(params_from_iter(&values), |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<Vec<(i64, String, i64)>>>()?;
        for (document_id, kind, entity_id) in rows {
            links
                .entry(document_id)
                .or_default()
                .push(link_from(&kind, entity_id)?);
        }

        let mut stmt = self.conn.prepare(
            &[
                "SELECT d.id, d.blob_address, d.size, d.mime, d.original_name, d.added_at, \
                 d.viewable_kind, d.note FROM documents_document d WHERE ",
                &clause,
                " ORDER BY d.id",
            ]
            .concat(),
        )?;
        let rows = stmt
            .query_map(params_from_iter(&values), DocumentRow::read)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|row| {
                let links = links.remove(&row.id).unwrap_or_default();
                document_from(row, links)
            })
            .collect()
    }

    fn every_link(&self) -> Result<Vec<(DocumentId, DocumentLink)>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT document_id, entity_kind, entity_id FROM documents_link \
             ORDER BY document_id, rowid",
        )?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<Vec<(i64, String, i64)>>>()?;
        rows.into_iter()
            .map(|(document_id, kind, entity_id)| {
                Ok((
                    DocumentId::from_raw(id_from_sql(document_id)?),
                    link_from(&kind, entity_id)?,
                ))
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
                 (id, blob_address, size, mime, original_name, added_at, viewable_kind, note) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
                 ON CONFLICT (id) DO UPDATE SET blob_address = excluded.blob_address, \
                 size = excluded.size, mime = excluded.mime, \
                 original_name = excluded.original_name, added_at = excluded.added_at, \
                 viewable_kind = excluded.viewable_kind, note = excluded.note",
            )?
            .execute(params![
                id,
                document.blob_address().as_str(),
                size,
                document.mime(),
                document.original_name(),
                date_to_sql(document.added_at())?,
                document.viewable_kind().map(viewable_kind_text),
                document.note(),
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

    fn stored_at(&self, address: &BlobAddress) -> Result<Option<DocumentId>, StoreError> {
        let id: Option<i64> = self
            .conn
            .prepare_cached("SELECT id FROM documents_document WHERE blob_address = ?1")?
            .query_row([address.as_str()], |row| row.get(0))
            .optional()?;
        Ok(id.map(id_from_sql).transpose()?.map(DocumentId::from_raw))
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
        let filter = DocumentFilter {
            link_groups: vec![BTreeSet::from([DocumentLink { kind, entity_id }])],
            ..DocumentFilter::default()
        };
        Ok(self.matching(&filter)?)
    }

    fn list_matching(
        &self,
        filter: &DocumentFilter,
    ) -> Result<Vec<Document>, DocumentRepositoryError> {
        Ok(self.matching(filter)?)
    }

    fn all_links(&self) -> Result<Vec<(DocumentId, DocumentLink)>, DocumentRepositoryError> {
        Ok(self.every_link()?)
    }

    fn find_by_address(
        &self,
        address: &BlobAddress,
    ) -> Result<Option<DocumentId>, DocumentRepositoryError> {
        Ok(self.stored_at(address)?)
    }

    fn address_in_use(&self, address: &BlobAddress) -> Result<bool, DocumentRepositoryError> {
        Ok(self.uses_address(address)?)
    }
}
