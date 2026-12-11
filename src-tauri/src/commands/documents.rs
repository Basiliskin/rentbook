use std::sync::Arc;

use std::collections::BTreeMap;

use rentbook_core::application::{address_label, AppError, UnitOfWorkTransaction};
use rentbook_core::documents::application::{
    self as use_cases, DocumentBrowse, DocumentQuery, LinkedEntityLookup, RepositoryLinkedEntities,
};
use rentbook_core::documents::domain::{
    Document, DocumentFile, DocumentLink, DocumentsError, EntityKind, ViewableKind,
    MAX_DOCUMENT_BYTES,
};
use rentbook_core::leasing::domain::{Lease, Tenant};
use rentbook_core::properties::domain::Property;
use rentbook_core::shared::{DocumentId, TenantId};
use rentbook_store::SqliteUnitOfWork;
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::http::HeaderMap;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::State;

use super::join_failed;
use super::leases::iso_date;
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDto {
    pub id: u64,
    pub original_name: String,
    pub size: u64,
    pub added_at: String,
    pub viewable_mime: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseDocumentsDto {
    pub documents: Vec<DocumentDto>,
    pub records: Vec<RecordRowDto>,
    pub unlinked_count: usize,
    pub total_count: usize,
}

/// One row of the record filter. `depth` nests units under their property and leases under
/// their unit; `count` is how many documents choosing this row lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordRowDto {
    pub kind: &'static str,
    pub id: u64,
    pub label: String,
    pub depth: u8,
    pub count: usize,
}

/// A file as it arrived over IPC: the raw bytes and the headers describing them. Without a
/// record to file it under, the file is saved as an Unlinked document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub link: Option<DocumentLink>,
    pub file_name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[tauri::command]
pub async fn attach_document(
    session: State<'_, Arc<Session>>,
    request: Request<'_>,
) -> Result<u64, CommandError> {
    let upload = read_upload(request.headers(), request.body())?;
    let session = Arc::clone(&session);
    spawn_blocking(move || attach_document_in(&session, upload))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn list_documents(
    session: State<'_, Arc<Session>>,
    kind: String,
    entity_id: u64,
) -> Result<Vec<DocumentDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_documents_in(&session, &kind, entity_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn browse_documents(
    session: State<'_, Arc<Session>>,
    search: Option<String>,
    unlinked_only: bool,
    record_kind: Option<String>,
    record_id: Option<i64>,
) -> Result<BrowseDocumentsDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || {
        browse_documents_in(&session, search, unlinked_only, record_kind, record_id)
    })
    .await
    .map_err(join_failed)?
}

#[tauri::command]
pub async fn view_document(
    session: State<'_, Arc<Session>>,
    document_id: u64,
) -> Result<Response, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || view_document_in(&session, document_id))
        .await
        .map_err(join_failed)?
        .map(Response::new)
}

#[tauri::command]
pub async fn delete_document(
    session: State<'_, Arc<Session>>,
    document_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || delete_document_in(&session, document_id))
        .await
        .map_err(join_failed)?
}

/// Checks the raw body against its headers. A body whose length differs from `byteLength` was
/// cut short or padded on the way and is never stored.
pub fn read_upload(headers: &HeaderMap, body: &InvokeBody) -> Result<Upload, CommandError> {
    let InvokeBody::Raw(bytes) = body else {
        return Err(CommandError::validation(
            "the file must be sent as raw bytes",
        ));
    };
    let link = match (
        headers.contains_key("entityKind"),
        headers.contains_key("entityId"),
    ) {
        (false, false) => None,
        (true, true) => Some(DocumentLink {
            kind: EntityKind::parse(header(headers, "entityKind")?).map_err(AppError::from)?,
            entity_id: number(headers, "entityId")?,
        }),
        _ => return Err(missing_details()),
    };
    let file_name = percent_decode(header(headers, "fileName")?)?;
    let mime = header(headers, "mime")?.to_owned();
    if number(headers, "byteLength")? != bytes.len() as u64 {
        return Err(CommandError::validation(
            "the file did not arrive whole; attach it again",
        ));
    }
    Ok(Upload {
        link,
        file_name,
        mime,
        bytes: bytes.clone(),
    })
}

/// Refusals come before the file is encrypted, so a refused upload leaves nothing in the vault.
/// An already-stored refusal comes after: putting bytes that are already stored writes nothing,
/// and the stored file still belongs to the existing document, so it is never removed here.
pub fn attach_document_in(session: &Session, upload: Upload) -> Result<u64, CommandError> {
    if upload.bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err(AppError::Documents(DocumentsError::TooLarge).into());
    }
    session.with_store_and_blobs(|store, blobs, today| {
        if let Some(link) = upload.link {
            on_documents(store, |tx| {
                let (_, properties, leases, tenants) = tx.documents();
                let linked = RepositoryLinkedEntities {
                    properties,
                    leases,
                    tenants,
                };
                if linked.exists(link)? {
                    Ok(())
                } else {
                    Err(AppError::UnknownLinkedEntity(link))
                }
            })?;
        }
        let file = DocumentFile {
            blob_address: blobs.put(&upload.bytes)?,
            size: upload.bytes.len() as u64,
            mime: upload.mime,
            original_name: upload.file_name,
            viewable_kind: ViewableKind::sniff(&upload.bytes),
        };
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants) = tx.documents();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
            };
            use_cases::attach_document(documents, &linked, file, upload.link, today)
        })
        .map(|id| id.raw())
    })
}

pub fn list_documents_in(
    session: &Session,
    kind: &str,
    entity_id: u64,
) -> Result<Vec<DocumentDto>, CommandError> {
    let kind = EntityKind::parse(kind).map_err(AppError::from)?;
    session.with_store(|store, _| {
        let documents = on_documents(store, |tx| {
            use_cases::list_documents(tx.documents().0, kind, entity_id)
        })?;
        Ok(documents.iter().map(document_row).collect())
    })
}

pub fn browse_documents_in(
    session: &Session,
    search: Option<String>,
    unlinked_only: bool,
    record_kind: Option<String>,
    record_id: Option<i64>,
) -> Result<BrowseDocumentsDto, CommandError> {
    let query = DocumentQuery {
        search,
        unlinked_only,
        record: record_filter(record_kind.as_deref(), record_id)?,
    };
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants) = tx.documents();
            let browse = use_cases::browse_documents(documents, properties, leases, query)?;
            let mut properties = properties.all()?;
            properties.sort_by_key(|property| property.id().raw());
            let records = record_rows(&browse, &properties, leases.all()?, tenants.all()?);
            Ok(BrowseDocumentsDto {
                documents: browse.documents.iter().map(document_row).collect(),
                records,
                unlinked_count: browse.counts.unlinked,
                total_count: browse.counts.total,
            })
        })
    })
}

fn record_filter(
    kind: Option<&str>,
    id: Option<i64>,
) -> Result<Option<DocumentLink>, CommandError> {
    match (kind, id) {
        (None, None) => Ok(None),
        (Some(kind), Some(id)) => Ok(Some(DocumentLink {
            kind: EntityKind::parse(kind).map_err(AppError::from)?,
            entity_id: u64::try_from(id)
                .map_err(|_| CommandError::validation("that record id is not valid"))?,
        })),
        _ => Err(CommandError::validation(
            "a record filter needs both its kind and its id",
        )),
    }
}

/// Each property, then its units, each followed by every lease ever drafted on it, oldest
/// first; then every tenant by name.
fn record_rows(
    browse: &DocumentBrowse,
    properties: &[Property],
    mut leases: Vec<Lease>,
    mut tenants: Vec<Tenant>,
) -> Vec<RecordRowDto> {
    leases.sort_by_key(|lease| (lease.term().start(), lease.id().raw()));
    tenants.sort_by(|a, b| (a.display_name(), a.id().raw()).cmp(&(b.display_name(), b.id().raw())));
    let names: BTreeMap<TenantId, &str> = tenants
        .iter()
        .map(|tenant| (tenant.id(), tenant.display_name()))
        .collect();
    let row = |kind: EntityKind, id: u64, label: String, depth: u8| RecordRowDto {
        kind: kind.as_text(),
        id,
        label,
        depth,
        count: browse.counts.of(DocumentLink {
            kind,
            entity_id: id,
        }),
    };

    let mut rows = Vec::new();
    for property in properties {
        let address = address_label(property.address());
        rows.push(row(EntityKind::Property, property.id().raw(), address, 0));
        for unit in property.units() {
            rows.push(row(
                EntityKind::Unit,
                unit.id().raw(),
                unit.label().to_owned(),
                1,
            ));
            for lease in leases.iter().filter(|lease| lease.unit_id() == unit.id()) {
                let label = lease_label(unit.label(), lease, &names);
                rows.push(row(EntityKind::Lease, lease.id().raw(), label, 2));
            }
        }
    }
    for tenant in &tenants {
        let label = tenant.display_name().to_owned();
        rows.push(row(EntityKind::Tenant, tenant.id().raw(), label, 0));
    }
    rows
}

/// The start date tells a lease apart from its renewal with the same tenants.
fn lease_label(unit: &str, lease: &Lease, names: &BTreeMap<TenantId, &str>) -> String {
    let tenants = lease
        .tenant_ids()
        .iter()
        .filter_map(|id| names.get(id).copied())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{unit} — {tenants} — from {}",
        iso_date(lease.term().start())
    )
}

/// Only files recognised as images or PDFs when they were attached are handed back.
pub fn view_document_in(session: &Session, document_id: u64) -> Result<Vec<u8>, CommandError> {
    let id = DocumentId::from_raw(document_id);
    session.with_store_and_blobs(|store, blobs, _| {
        let document = on_documents(store, |tx| {
            tx.documents()
                .0
                .get(id)?
                .ok_or(AppError::DocumentNotFound(id))
        })?;
        if document.viewable_kind().is_none() {
            return Err(CommandError::document_not_viewable());
        }
        Ok(blobs.read(document.blob_address())?)
    })
}

/// The file is removed only after the record is gone, and a failed removal is ignored: an
/// unreferenced encrypted file is harmless, a record without its file is not.
pub fn delete_document_in(session: &Session, document_id: u64) -> Result<(), CommandError> {
    let id = DocumentId::from_raw(document_id);
    session.with_store_and_blobs(|store, blobs, _| {
        let released = on_documents(store, |tx| use_cases::delete_document(tx.documents().0, id))?;
        if let Some(address) = released {
            let _ = blobs.remove(&address);
        }
        Ok(())
    })
}

fn on_documents<T>(
    store: &mut SqliteUnitOfWork<'_>,
    work: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<T, AppError>,
) -> Result<T, CommandError> {
    store
        .run(|tx| Ok((work(tx)?, Vec::<()>::new())), &[])
        .map_err(CommandError::from)
}

fn document_row(document: &Document) -> DocumentDto {
    DocumentDto {
        id: document.id().raw(),
        original_name: document.original_name().to_owned(),
        size: document.size(),
        added_at: iso_date(document.added_at()),
        viewable_mime: document.viewable_kind().map(ViewableKind::mime),
    }
}

fn missing_details() -> CommandError {
    CommandError::validation("the file arrived without its details")
}

fn header<'h>(headers: &'h HeaderMap, name: &str) -> Result<&'h str, CommandError> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(missing_details)
}

fn number(headers: &HeaderMap, name: &str) -> Result<u64, CommandError> {
    header(headers, name)?
        .parse()
        .map_err(|_| missing_details())
}

fn percent_decode(text: &str) -> Result<String, CommandError> {
    let bad_name = || CommandError::validation("the file name could not be read");
    let mut decoded = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let high = bytes.next().and_then(hex_value).ok_or_else(bad_name)?;
        let low = bytes.next().and_then(hex_value).ok_or_else(bad_name)?;
        decoded.push((high << 4) | low);
    }
    String::from_utf8(decoded).map_err(|_| bad_name())
}

fn hex_value(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).map(|value| value as u8)
}
