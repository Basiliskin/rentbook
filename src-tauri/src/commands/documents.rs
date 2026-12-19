use std::sync::Arc;

use std::cmp::Reverse;
use std::collections::BTreeMap;

use rentbook_core::application::{address_label, AppError, UnitOfWorkTransaction};
use rentbook_core::documents::application::{
    self as use_cases, AttachOutcome, AttachedDocument, DocumentBrowse, DocumentQuery, LinkChange,
    LinkedEntityLookup, LinkedState, RepositoryLinkedEntities,
};
use rentbook_core::documents::domain::{
    Document, DocumentFile, DocumentLink, DocumentsError, EntityKind, FileType, ViewableKind,
    MAX_DOCUMENT_BYTES,
};
use rentbook_core::expenses::application::{ExpenseRepository, VendorRepository};
use rentbook_core::expenses::domain::{Expense, Vendor};
use rentbook_core::leasing::application::{LeaseRepository, TenantRepository};
use rentbook_core::leasing::domain::{Lease, Tenant};
use rentbook_core::properties::application::PropertyRepository;
use rentbook_core::properties::domain::Property;
use rentbook_core::shared::{DocumentId, PropertyId, TenantId, UnitId};
use rentbook_store::SqliteUnitOfWork;
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::http::HeaderMap;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::State;

use super::expenses::expense_label;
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
    /// `image`, `pdf` or `other`, from the kind sniffed when the file was attached.
    pub file_type: &'static str,
    pub links: Vec<DocumentLinkDto>,
    pub note: Option<String>,
}

/// One record a document is linked to. `label` names the record on its own, so a unit or lease
/// starts with its property's address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentLinkDto {
    pub kind: &'static str,
    pub id: u64,
    pub label: String,
}

/// `original_name` is the stored document's name, not necessarily the uploaded file's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachedDocumentDto {
    pub document_id: u64,
    pub original_name: String,
    pub outcome: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseDocumentsDto {
    pub documents: Vec<DocumentDto>,
    pub records: Vec<RecordRowDto>,
    pub unlinked_count: usize,
    pub total_count: usize,
    pub type_counts: TypeCountsDto,
}

/// How many documents there are of each type, ignoring the search and every filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeCountsDto {
    pub image: usize,
    pub pdf: usize,
    pub other: usize,
}

/// One row of the record filter. `depth` nests units under their property and leases under
/// their unit; `count` is how many documents choosing this row lists. `parent_label` names the
/// property a unit is in, the unit a lease is on, and the property an expense is on ('General'
/// for an expense on none). `hidden` is true only for a hidden vendor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordRowDto {
    pub kind: &'static str,
    pub id: u64,
    pub label: String,
    pub depth: u8,
    pub count: usize,
    pub parent_label: Option<String>,
    pub hidden: bool,
}

/// Which documents the Documents page lists. Ticked records of one kind widen the list and
/// different kinds narrow it; no file type ticked lists every type. `linked_state` is `all`,
/// `linked` or `unlinked`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseFilterInput {
    pub search: Option<String>,
    pub linked_state: String,
    pub records: Vec<RecordInput>,
    pub file_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordInput {
    pub kind: String,
    pub id: i64,
}

/// Puts the documents on the record (`link`) or takes them off it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkChangeInput {
    pub kind: String,
    pub entity_id: u64,
    pub link: bool,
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
) -> Result<AttachedDocumentDto, CommandError> {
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
    filter: BrowseFilterInput,
) -> Result<BrowseDocumentsDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || browse_documents_in(&session, filter))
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
pub async fn link_document(
    session: State<'_, Arc<Session>>,
    document_id: u64,
    kind: String,
    entity_id: u64,
) -> Result<DocumentDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || link_document_in(&session, document_id, &kind, entity_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn bulk_link_documents(
    session: State<'_, Arc<Session>>,
    document_ids: Vec<u64>,
    changes: Vec<LinkChangeInput>,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || bulk_link_documents_in(&session, &document_ids, &changes))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn unlink_document(
    session: State<'_, Arc<Session>>,
    document_id: u64,
    kind: String,
    entity_id: u64,
) -> Result<DocumentDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || unlink_document_in(&session, document_id, &kind, entity_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn rename_document(
    session: State<'_, Arc<Session>>,
    id: u64,
    name: String,
) -> Result<DocumentDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || rename_document_in(&session, id, &name))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn set_document_note(
    session: State<'_, Arc<Session>>,
    id: u64,
    note: Option<String>,
) -> Result<DocumentDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || set_document_note_in(&session, id, note.as_deref()))
        .await
        .map_err(join_failed)?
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

#[tauri::command]
pub async fn delete_documents(
    session: State<'_, Arc<Session>>,
    document_ids: Vec<u64>,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || delete_documents_in(&session, &document_ids))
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
/// Bytes that are already stored are only recognised after: putting them again writes nothing, and
/// the stored file still belongs to the existing document, so it is never removed here.
pub fn attach_document_in(
    session: &Session,
    upload: Upload,
) -> Result<AttachedDocumentDto, CommandError> {
    if upload.bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err(AppError::Documents(DocumentsError::TooLarge).into());
    }
    session.with_store_and_blobs(|store, blobs, today| {
        if let Some(link) = upload.link {
            on_documents(store, |tx| {
                let (_, properties, leases, tenants, expenses, vendors) = tx.document_linking();
                let linked = RepositoryLinkedEntities {
                    properties,
                    leases,
                    tenants,
                    expenses,
                    vendors,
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
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            use_cases::attach_document(documents, &linked, file, upload.link, today)
        })
        .map(attached_row)
    })
}

fn attached_row(attached: AttachedDocument) -> AttachedDocumentDto {
    AttachedDocumentDto {
        document_id: attached.id.raw(),
        original_name: attached.original_name,
        outcome: match attached.outcome {
            AttachOutcome::Saved => "saved",
            AttachOutcome::Linked => "linked",
            AttachOutcome::AlreadyOnRecord => "alreadyOnRecord",
        },
    }
}

pub fn list_documents_in(
    session: &Session,
    kind: &str,
    entity_id: u64,
) -> Result<Vec<DocumentDto>, CommandError> {
    let kind = EntityKind::parse(kind).map_err(AppError::from)?;
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let listed = use_cases::list_documents(documents, kind, entity_id)?;
            let labels =
                Records::load(properties, leases, tenants, expenses, vendors)?.link_labels();
            Ok(listed
                .iter()
                .map(|document| document_row(document, &labels))
                .collect())
        })
    })
}

pub fn browse_documents_in(
    session: &Session,
    filter: BrowseFilterInput,
) -> Result<BrowseDocumentsDto, CommandError> {
    let query = document_query(filter)?;
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let browse =
                use_cases::browse_documents(documents, properties, leases, expenses, query)?;
            let records = Records::load(properties, leases, tenants, expenses, vendors)?;
            let labels = records.link_labels();
            Ok(BrowseDocumentsDto {
                documents: browse
                    .documents
                    .iter()
                    .map(|document| document_row(document, &labels))
                    .collect(),
                records: record_rows(&browse, &records),
                unlinked_count: browse.counts.unlinked,
                total_count: browse.counts.total,
                type_counts: TypeCountsDto {
                    image: browse.counts.of_type(FileType::Image),
                    pdf: browse.counts.of_type(FileType::Pdf),
                    other: browse.counts.of_type(FileType::Other),
                },
            })
        })
    })
}

fn document_query(filter: BrowseFilterInput) -> Result<DocumentQuery, CommandError> {
    Ok(DocumentQuery {
        search: filter.search,
        linked: linked_state(&filter.linked_state)?,
        records: filter
            .records
            .iter()
            .map(record_link)
            .collect::<Result<_, _>>()?,
        file_types: filter
            .file_types
            .iter()
            .map(|text| file_type(text))
            .collect::<Result<_, _>>()?,
    })
}

fn linked_state(text: &str) -> Result<LinkedState, CommandError> {
    match text {
        "all" => Ok(LinkedState::All),
        "linked" => Ok(LinkedState::Linked),
        "unlinked" => Ok(LinkedState::Unlinked),
        _ => Err(CommandError::validation(
            "choose all, linked or unlinked files",
        )),
    }
}

fn file_type(text: &str) -> Result<FileType, CommandError> {
    match text {
        "image" => Ok(FileType::Image),
        "pdf" => Ok(FileType::Pdf),
        "other" => Ok(FileType::Other),
        _ => Err(CommandError::validation(
            "that file type is not one the app knows",
        )),
    }
}

fn file_type_text(file_type: FileType) -> &'static str {
    match file_type {
        FileType::Image => "image",
        FileType::Pdf => "pdf",
        FileType::Other => "other",
    }
}

fn record_link(record: &RecordInput) -> Result<DocumentLink, CommandError> {
    Ok(DocumentLink {
        kind: EntityKind::parse(&record.kind).map_err(AppError::from)?,
        entity_id: u64::try_from(record.id)
            .map_err(|_| CommandError::validation("that record id is not valid"))?,
    })
}

/// Every record a document can be filed against, in display order: properties by id, leases
/// oldest first, tenants by name, expenses and vendors by id.
struct Records {
    properties: Vec<Property>,
    leases: Vec<Lease>,
    tenants: Vec<Tenant>,
    expenses: Vec<Expense>,
    vendors: Vec<Vendor>,
}

impl Records {
    fn load(
        properties: &dyn PropertyRepository,
        leases: &dyn LeaseRepository,
        tenants: &dyn TenantRepository,
        expenses: &dyn ExpenseRepository,
        vendors: &dyn VendorRepository,
    ) -> Result<Self, AppError> {
        let mut records = Self {
            properties: properties.all()?,
            leases: leases.all()?,
            tenants: tenants.all()?,
            expenses: expenses.list()?,
            vendors: vendors.list()?,
        };
        records
            .properties
            .sort_by_key(|property| property.id().raw());
        records
            .leases
            .sort_by_key(|lease| (lease.term().start(), lease.id().raw()));
        records.tenants.sort_by(|a, b| {
            (a.display_name(), a.id().raw()).cmp(&(b.display_name(), b.id().raw()))
        });
        Ok(records)
    }

    fn leases_on(&self, unit: UnitId) -> impl Iterator<Item = &Lease> {
        self.leases
            .iter()
            .filter(move |lease| lease.unit_id() == unit)
    }

    fn tenant_names(&self) -> BTreeMap<TenantId, &str> {
        self.tenants
            .iter()
            .map(|tenant| (tenant.id(), tenant.display_name()))
            .collect()
    }

    /// Names that identify each record outside the record tree.
    fn link_labels(&self) -> BTreeMap<DocumentLink, String> {
        let names = self.tenant_names();
        let mut labels = BTreeMap::new();
        let mut name = |kind: EntityKind, entity_id: u64, label: String| {
            labels.insert(DocumentLink { kind, entity_id }, label);
        };
        for property in &self.properties {
            let address = address_label(property.address());
            for unit in property.units() {
                for lease in self.leases_on(unit.id()) {
                    let label = format!("{address} — {}", lease_label(unit.label(), lease, &names));
                    name(EntityKind::Lease, lease.id().raw(), label);
                }
                let label = format!("{address} — {}", unit.label());
                name(EntityKind::Unit, unit.id().raw(), label);
            }
            name(EntityKind::Property, property.id().raw(), address);
        }
        for tenant in &self.tenants {
            let label = tenant.display_name().to_owned();
            name(EntityKind::Tenant, tenant.id().raw(), label);
        }
        for expense in &self.expenses {
            name(
                EntityKind::Expense,
                expense.id().raw(),
                expense_label(expense),
            );
        }
        for vendor in &self.vendors {
            name(
                EntityKind::Vendor,
                vendor.id().raw(),
                vendor.name().to_owned(),
            );
        }
        labels
    }
}

/// Each property, then its units, each followed by every lease ever drafted on it; then every
/// tenant; then every expense, newest paid first; then every vendor, hidden ones included.
fn record_rows(browse: &DocumentBrowse, records: &Records) -> Vec<RecordRowDto> {
    let names = records.tenant_names();
    let row = |kind: EntityKind, id: u64, label: String, depth: u8, parent_label: Option<&str>| {
        RecordRowDto {
            kind: kind.as_text(),
            id,
            label,
            depth,
            count: browse.counts.of(DocumentLink {
                kind,
                entity_id: id,
            }),
            parent_label: parent_label.map(str::to_owned),
            hidden: false,
        }
    };

    let mut rows = Vec::new();
    for property in &records.properties {
        let address = address_label(property.address());
        rows.push(row(
            EntityKind::Property,
            property.id().raw(),
            address.clone(),
            0,
            None,
        ));
        for unit in property.units() {
            rows.push(row(
                EntityKind::Unit,
                unit.id().raw(),
                unit.label().to_owned(),
                1,
                Some(&address),
            ));
            for lease in records.leases_on(unit.id()) {
                let label = lease_label(unit.label(), lease, &names);
                rows.push(row(
                    EntityKind::Lease,
                    lease.id().raw(),
                    label,
                    2,
                    Some(unit.label()),
                ));
            }
        }
    }
    for tenant in &records.tenants {
        let label = tenant.display_name().to_owned();
        rows.push(row(EntityKind::Tenant, tenant.id().raw(), label, 0, None));
    }
    let addresses: BTreeMap<PropertyId, String> = records
        .properties
        .iter()
        .map(|property| (property.id(), address_label(property.address())))
        .collect();
    let mut expenses: Vec<&Expense> = records.expenses.iter().collect();
    expenses.sort_by_key(|expense| Reverse((expense.paid_on(), expense.id().raw())));
    for expense in expenses {
        let detail = match expense.property_id() {
            Some(property) => addresses.get(&property).map(String::as_str),
            None => Some("General"),
        };
        let label = expense_label(expense);
        rows.push(row(
            EntityKind::Expense,
            expense.id().raw(),
            label,
            0,
            detail,
        ));
    }
    for vendor in &records.vendors {
        let label = vendor.name().to_owned();
        rows.push(RecordRowDto {
            hidden: vendor.is_hidden(),
            ..row(EntityKind::Vendor, vendor.id().raw(), label, 0, None)
        });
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

pub fn link_document_in(
    session: &Session,
    document_id: u64,
    kind: &str,
    entity_id: u64,
) -> Result<DocumentDto, CommandError> {
    let id = DocumentId::from_raw(document_id);
    let link = DocumentLink {
        kind: EntityKind::parse(kind).map_err(AppError::from)?,
        entity_id,
    };
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            let document = use_cases::link_document(documents, &linked, id, link)?;
            let labels =
                Records::load(properties, leases, tenants, expenses, vendors)?.link_labels();
            Ok(document_row(&document, &labels))
        })
    })
}

/// Either every change lands or, on the first refusal, none does.
pub fn bulk_link_documents_in(
    session: &Session,
    document_ids: &[u64],
    changes: &[LinkChangeInput],
) -> Result<(), CommandError> {
    let ids: Vec<_> = document_ids
        .iter()
        .copied()
        .map(DocumentId::from_raw)
        .collect();
    let changes = changes
        .iter()
        .map(|change| {
            Ok(LinkChange {
                link: DocumentLink {
                    kind: EntityKind::parse(&change.kind)?,
                    entity_id: change.entity_id,
                },
                linked: change.link,
            })
        })
        .collect::<Result<Vec<_>, DocumentsError>>()
        .map_err(AppError::from)?;
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            use_cases::bulk_link_documents(documents, &linked, &ids, &changes)
        })
    })
}

pub fn unlink_document_in(
    session: &Session,
    document_id: u64,
    kind: &str,
    entity_id: u64,
) -> Result<DocumentDto, CommandError> {
    let id = DocumentId::from_raw(document_id);
    let link = DocumentLink {
        kind: EntityKind::parse(kind).map_err(AppError::from)?,
        entity_id,
    };
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let document = use_cases::unlink_document(documents, id, link)?;
            let labels =
                Records::load(properties, leases, tenants, expenses, vendors)?.link_labels();
            Ok(document_row(&document, &labels))
        })
    })
}

pub fn rename_document_in(
    session: &Session,
    id: u64,
    name: &str,
) -> Result<DocumentDto, CommandError> {
    let id = DocumentId::from_raw(id);
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let document = use_cases::rename_document(documents, id, name)?;
            let labels =
                Records::load(properties, leases, tenants, expenses, vendors)?.link_labels();
            Ok(document_row(&document, &labels))
        })
    })
}

pub fn set_document_note_in(
    session: &Session,
    id: u64,
    note: Option<&str>,
) -> Result<DocumentDto, CommandError> {
    let id = DocumentId::from_raw(id);
    session.with_store(|store, _| {
        on_documents(store, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let document = use_cases::set_document_note(documents, id, note)?;
            let labels =
                Records::load(properties, leases, tenants, expenses, vendors)?.link_labels();
            Ok(document_row(&document, &labels))
        })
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

/// Every document goes, or on an unknown id none does; files are removed only after the commit,
/// best-effort, as in `delete_document_in`.
pub fn delete_documents_in(session: &Session, document_ids: &[u64]) -> Result<(), CommandError> {
    let ids: Vec<_> = document_ids
        .iter()
        .copied()
        .map(DocumentId::from_raw)
        .collect();
    session.with_store_and_blobs(|store, blobs, _| {
        let released = on_documents(store, |tx| {
            use_cases::bulk_delete_documents(tx.documents().0, &ids)
        })?;
        for address in released {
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

fn document_row(document: &Document, labels: &BTreeMap<DocumentLink, String>) -> DocumentDto {
    let mut links = document.links().to_vec();
    links.sort_unstable();
    DocumentDto {
        id: document.id().raw(),
        original_name: document.original_name().to_owned(),
        size: document.size(),
        added_at: iso_date(document.added_at()),
        viewable_mime: document.viewable_kind().map(ViewableKind::mime),
        file_type: file_type_text(document.file_type()),
        links: links
            .into_iter()
            .map(|link| DocumentLinkDto {
                kind: link.kind.as_text(),
                id: link.entity_id,
                label: labels
                    .get(&link)
                    .cloned()
                    .unwrap_or_else(|| missing_record_label(link.kind).to_owned()),
            })
            .collect(),
        note: document.note().map(str::to_owned),
    }
}

fn missing_record_label(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Property => "A property no longer on file",
        EntityKind::Unit => "A unit no longer on file",
        EntityKind::Lease => "A lease no longer on file",
        EntityKind::Tenant => "A tenant no longer on file",
        EntityKind::Expense => "An expense no longer on file",
        EntityKind::Vendor => "A vendor no longer on file",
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
