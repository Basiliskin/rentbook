use std::collections::{BTreeMap, BTreeSet};

use time::Date;

use crate::application::AppError;
use crate::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentsError, EntityKind, FileType,
};
use crate::leasing::application::LeaseRepository;
use crate::properties::application::PropertyRepository;
use crate::properties::domain::Property;
use crate::shared::{DocumentId, PropertyId, UnitId};

use super::linked_entities::LinkedEntityLookup;
use super::ports::{DocumentFilter, DocumentRepository, LinkedState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachOutcome {
    Saved,
    /// The file was already stored, and its document is now filed under the record too.
    Linked,
    AlreadyOnRecord,
}

/// The document now holding an attached file. `original_name` is the stored document's own name,
/// which differs from the attached file's when the same bytes were stored under another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedDocument {
    pub id: DocumentId,
    pub original_name: String,
    pub outcome: AttachOutcome,
}

impl AttachedDocument {
    fn new(document: &Document, outcome: AttachOutcome) -> Self {
        Self {
            id: document.id(),
            original_name: document.original_name().to_owned(),
            outcome,
        }
    }
}

/// One stored file is one document. A file filed under a record links the document already holding
/// its bytes, if there is one; an Unlinked file whose bytes are already stored is refused, naming
/// that document.
pub fn attach_document(
    documents: &mut dyn DocumentRepository,
    linked: &dyn LinkedEntityLookup,
    file: DocumentFile,
    link: Option<DocumentLink>,
    today: Date,
) -> Result<AttachedDocument, AppError> {
    let id = documents.next_id()?;
    let document = match link {
        Some(link) => {
            if !linked.exists(link)? {
                return Err(AppError::UnknownLinkedEntity(link));
            }
            let document = Document::attach(id, file, today, link)?;
            if let Some(existing) = documents.find_by_address(document.blob_address())? {
                let (document, added) = add_link(documents, existing, link)?;
                let outcome = if added {
                    AttachOutcome::Linked
                } else {
                    AttachOutcome::AlreadyOnRecord
                };
                return Ok(AttachedDocument::new(&document, outcome));
            }
            document
        }
        None => {
            if let Some(existing) = documents.find_by_address(&file.blob_address)? {
                return Err(DocumentsError::AlreadyStored(existing).into());
            }
            Document::unlinked(id, file, today)?
        }
    };
    documents.save(&document)?;
    Ok(AttachedDocument::new(&document, AttachOutcome::Saved))
}

/// Files a stored document under one more record. A document already on it is left as it is.
pub fn link_document(
    documents: &mut dyn DocumentRepository,
    linked: &dyn LinkedEntityLookup,
    id: DocumentId,
    link: DocumentLink,
) -> Result<Document, AppError> {
    if !linked.exists(link)? {
        return Err(AppError::UnknownLinkedEntity(link));
    }
    let (document, _) = add_link(documents, id, link)?;
    Ok(document)
}

/// Also returns whether the link is new.
fn add_link(
    documents: &mut dyn DocumentRepository,
    id: DocumentId,
    link: DocumentLink,
) -> Result<(Document, bool), AppError> {
    let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
    let added = document.link_to(link);
    if added {
        documents.save(&document)?;
    }
    Ok((document, added))
}

pub fn list_documents(
    documents: &dyn DocumentRepository,
    kind: EntityKind,
    entity_id: u64,
) -> Result<Vec<Document>, AppError> {
    Ok(documents.list_for(kind, entity_id)?)
}

/// A search over file names, narrowed by linked state, file type and ticked records. Records of one
/// kind widen the list and different kinds narrow it. A property record also covers its units and
/// every lease on them, a unit its leases; a lease or tenant covers only what is linked to it
/// directly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentQuery {
    pub search: Option<String>,
    pub linked: LinkedState,
    pub records: BTreeSet<DocumentLink>,
    /// No type ticked lists every type.
    pub file_types: BTreeSet<FileType>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentBrowse {
    pub documents: Vec<Document>,
    pub counts: DocumentCounts,
}

/// Counts ignore the search and every filter: a record's count is how many documents ticking only
/// that record lists, a type's how many documents of that type there are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentCounts {
    pub total: usize,
    pub unlinked: usize,
    per_record: BTreeMap<DocumentLink, usize>,
    per_type: BTreeMap<FileType, usize>,
}

impl DocumentCounts {
    pub fn of(&self, record: DocumentLink) -> usize {
        self.per_record.get(&record).copied().unwrap_or(0)
    }

    pub fn of_type(&self, file_type: FileType) -> usize {
        self.per_type.get(&file_type).copied().unwrap_or(0)
    }
}

pub fn browse_documents(
    documents: &dyn DocumentRepository,
    properties: &dyn PropertyRepository,
    leases: &dyn LeaseRepository,
    query: DocumentQuery,
) -> Result<DocumentBrowse, AppError> {
    if query.linked == LinkedState::Unlinked && !query.records.is_empty() {
        return Err(DocumentsError::UnlinkedWithRecord.into());
    }
    let mut groups: BTreeMap<EntityKind, Records> = BTreeMap::new();
    for record in query.records {
        let rolled = rolled_up(record, properties, leases)?;
        groups.entry(record.kind).or_default().extend(rolled);
    }
    let filter = DocumentFilter {
        search: query.search,
        linked: query.linked,
        link_groups: groups.into_values().collect(),
        file_types: (!query.file_types.is_empty()).then_some(query.file_types),
    };
    Ok(DocumentBrowse {
        documents: documents.list_matching(&filter)?,
        counts: count_documents(documents, properties, leases)?,
    })
}

fn count_documents(
    documents: &dyn DocumentRepository,
    properties: &dyn PropertyRepository,
    leases: &dyn LeaseRepository,
) -> Result<DocumentCounts, AppError> {
    let mut linked: BTreeMap<DocumentLink, BTreeSet<DocumentId>> = BTreeMap::new();
    for (id, link) in documents.all_links()? {
        linked.entry(link).or_default().insert(id);
    }
    let distinct = |records: &Records| {
        records
            .iter()
            .filter_map(|record| linked.get(record))
            .flatten()
            .collect::<BTreeSet<_>>()
            .len()
    };

    let mut per_record = BTreeMap::new();
    for property in properties.all()? {
        let (tree, branches) = property_tree(&property, leases)?;
        for (unit, branch) in branches {
            per_record.insert(unit, distinct(&branch));
        }
        per_record.insert(
            record(EntityKind::Property, property.id().raw()),
            distinct(&tree),
        );
    }
    for record in linked.keys() {
        if !per_record.contains_key(record) {
            let count = distinct(&rolled_up(*record, properties, leases)?);
            per_record.insert(*record, count);
        }
    }

    let every = documents.list_matching(&DocumentFilter::default())?;
    let mut per_type = BTreeMap::new();
    for document in &every {
        *per_type.entry(document.file_type()).or_default() += 1;
    }
    Ok(DocumentCounts {
        total: every.len(),
        unlinked: every.iter().filter(|d| !d.has_links()).count(),
        per_record,
        per_type,
    })
}

fn rolled_up(
    target: DocumentLink,
    properties: &dyn PropertyRepository,
    leases: &dyn LeaseRepository,
) -> Result<Records, AppError> {
    match target.kind {
        EntityKind::Property => match properties.get(PropertyId::from_raw(target.entity_id))? {
            Some(property) => Ok(property_tree(&property, leases)?.0),
            None => Ok(BTreeSet::from([target])),
        },
        EntityKind::Unit => unit_branch(UnitId::from_raw(target.entity_id), leases),
        EntityKind::Lease | EntityKind::Tenant | EntityKind::Expense | EntityKind::Vendor => {
            Ok(BTreeSet::from([target]))
        }
    }
}

type Records = BTreeSet<DocumentLink>;

/// The records under a property, and each unit's own branch of them.
fn property_tree(
    property: &Property,
    leases: &dyn LeaseRepository,
) -> Result<(Records, Vec<(DocumentLink, Records)>), AppError> {
    let mut tree = BTreeSet::from([record(EntityKind::Property, property.id().raw())]);
    let mut branches = Vec::new();
    for unit in property.units() {
        let branch = unit_branch(unit.id(), leases)?;
        tree.extend(branch.iter().copied());
        branches.push((record(EntityKind::Unit, unit.id().raw()), branch));
    }
    Ok((tree, branches))
}

/// A unit with every lease ever drafted on it, ended and draft ones included.
fn unit_branch(unit: UnitId, leases: &dyn LeaseRepository) -> Result<Records, AppError> {
    let mut branch = BTreeSet::from([record(EntityKind::Unit, unit.raw())]);
    for lease in leases.leases_on_unit(unit)? {
        branch.insert(record(EntityKind::Lease, lease.id().raw()));
    }
    Ok(branch)
}

fn record(kind: EntityKind, entity_id: u64) -> DocumentLink {
    DocumentLink { kind, entity_id }
}

/// Takes a document off one record. The record need not still exist, and a document already off it
/// is left as it is.
pub fn unlink_document(
    documents: &mut dyn DocumentRepository,
    id: DocumentId,
    link: DocumentLink,
) -> Result<Document, AppError> {
    let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
    document.remove_links_to(link.kind, link.entity_id);
    documents.save(&document)?;
    Ok(document)
}

pub fn rename_document(
    documents: &mut dyn DocumentRepository,
    id: DocumentId,
    name: &str,
) -> Result<Document, AppError> {
    let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
    document.rename(name)?;
    documents.save(&document)?;
    Ok(document)
}

pub fn set_document_note(
    documents: &mut dyn DocumentRepository,
    id: DocumentId,
    note: Option<&str>,
) -> Result<Document, AppError> {
    let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
    document.set_note(note)?;
    documents.save(&document)?;
    Ok(document)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkChange {
    pub link: DocumentLink,
    pub linked: bool,
}

/// Puts every document on, or takes it off, each record named in `changes`, applied in order. Any
/// error leaves the run's earlier changes to the caller's transaction to roll back.
pub fn bulk_link_documents(
    documents: &mut dyn DocumentRepository,
    linked: &dyn LinkedEntityLookup,
    ids: &[DocumentId],
    changes: &[LinkChange],
) -> Result<(), AppError> {
    for change in changes.iter().filter(|change| change.linked) {
        if !linked.exists(change.link)? {
            return Err(AppError::UnknownLinkedEntity(change.link));
        }
    }
    for &id in ids {
        let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
        let mut changed = false;
        for change in changes {
            let link = change.link;
            if change.linked {
                changed |= document.link_to(link);
            } else if document.is_linked_to(link.kind, link.entity_id) {
                document.remove_links_to(link.kind, link.entity_id);
                changed = true;
            }
        }
        if changed {
            documents.save(&document)?;
        }
    }
    Ok(())
}

/// Returns the blob address once no remaining document uses it, so the caller can remove the
/// file after the transaction commits.
pub fn delete_document(
    documents: &mut dyn DocumentRepository,
    id: DocumentId,
) -> Result<Option<BlobAddress>, AppError> {
    let document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
    documents.delete(id)?;
    let address = document.blob_address().clone();
    Ok((!documents.address_in_use(&address)?).then_some(address))
}

/// Deletes each listed document once, ignoring repeated ids. An unknown id is refused, leaving
/// the earlier deletes to the caller's transaction to roll back.
pub fn bulk_delete_documents(
    documents: &mut dyn DocumentRepository,
    ids: &[DocumentId],
) -> Result<Vec<BlobAddress>, AppError> {
    let mut seen = BTreeSet::new();
    let mut released = Vec::new();
    for &id in ids.iter().filter(|&&id| seen.insert(id)) {
        released.extend(delete_document(documents, id)?);
    }
    Ok(released)
}

/// Run beside removing a record (discarding a draft lease, deleting an expense): every document
/// filed under it is kept and only its links to that record are removed, so one filed nowhere else
/// becomes Unlinked.
pub fn remove_record_documents(
    documents: &mut dyn DocumentRepository,
    kind: EntityKind,
    entity_id: u64,
) -> Result<(), AppError> {
    for mut document in documents.list_for(kind, entity_id)? {
        document.remove_links_to(kind, entity_id);
        documents.save(&document)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::application::{InMemoryUnitOfWork, UnitOfWorkTransaction};
    use crate::documents::application::RepositoryLinkedEntities;
    use crate::documents::domain::ViewableKind;
    use crate::expenses::application::{add_vendor, record_expense};
    use crate::expenses::domain::{ExpenseCategory, ExpenseDetails, VendorDetails};
    use crate::leasing::application::{add_tenant, LeaseRepository};
    use crate::leasing::domain::{Lease, NewLease, TenantDetails};
    use crate::properties::application::{add_property, add_unit, RepositoryUnitLookup};
    use crate::properties::domain::{PropertyAddress, UnitSpecs};
    use crate::shared::{
        Currency, DateRange, ExpenseId, LeaseId, Money, TenantId, UnitId, VendorId,
    };

    const TODAY: Date = date!(2026 - 05 - 04);
    const SHARED: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn link(kind: EntityKind, entity_id: u64) -> DocumentLink {
        DocumentLink { kind, entity_id }
    }

    fn file(address: &str, size: u64) -> DocumentFile {
        DocumentFile {
            blob_address: BlobAddress::parse(address).unwrap(),
            size,
            mime: "image/png".into(),
            original_name: "scan.png".into(),
            viewable_kind: Some(ViewableKind::Png),
        }
    }

    fn attach(
        tx: &mut dyn UnitOfWorkTransaction,
        file: DocumentFile,
        link: DocumentLink,
    ) -> Result<DocumentId, AppError> {
        store(tx, file, Some(link))
    }

    fn attach_unlinked(
        tx: &mut dyn UnitOfWorkTransaction,
        file: DocumentFile,
    ) -> Result<DocumentId, AppError> {
        store(tx, file, None)
    }

    fn store(
        tx: &mut dyn UnitOfWorkTransaction,
        file: DocumentFile,
        link: Option<DocumentLink>,
    ) -> Result<DocumentId, AppError> {
        let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
        let linked = RepositoryLinkedEntities {
            properties,
            leases,
            tenants,
            expenses,
            vendors,
        };
        attach_document(documents, &linked, file, link, TODAY).map(|attached| attached.id)
    }

    fn listed(uow: &mut InMemoryUnitOfWork, kind: EntityKind, id: u64) -> Vec<Document> {
        uow.run(
            |tx| {
                Ok((
                    list_documents(tx.documents().0, kind, id)?,
                    Vec::<()>::new(),
                ))
            },
            &[],
        )
        .unwrap()
    }

    fn in_run<T>(
        uow: &mut InMemoryUnitOfWork,
        command: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        uow.run(|tx| Ok((command(tx)?, Vec::<()>::new())), &[])
    }

    /// Property 1 holds unit 1, property 2 has no units, tenant 1 rents unit 1 on draft lease 1,
    /// and expense 1 was paid for unit 1.
    fn on_record() -> InMemoryUnitOfWork {
        let mut uow = InMemoryUnitOfWork::new();
        in_run(&mut uow, |tx| {
            let address =
                PropertyAddress::new("Invented Street", Some("12"), "Springfield", None, "ZZ")
                    .unwrap();
            let first = add_property(tx.properties(), address.clone())?;
            add_property(tx.properties(), address)?;
            let unit = add_unit(tx.properties(), first, "Flat 1", UnitSpecs::default())?;
            let tenant = add_tenant(
                tx.tenants(),
                TenantDetails {
                    display_name: "Invented Tenant".into(),
                    ..TenantDetails::default()
                },
            )?;
            let ils = Currency::new("ILS").unwrap();
            let lease = Lease::draft(NewLease {
                id: LeaseId::from_raw(1),
                unit_id: unit,
                tenant_ids: vec![tenant],
                term: DateRange::new(date!(2026 - 06 - 01), date!(2027 - 05 - 31)).unwrap(),
                rent: Money::new(450_000, ils, ils).unwrap(),
                due_day: 1,
                deposit: Money::new(0, ils, ils).unwrap(),
            })?;
            LeaseRepository::insert(tx, lease)?;
            let (expenses, vendors, properties) = tx.expenses_and_vendors();
            let expense = record_expense(
                expenses,
                vendors,
                &RepositoryUnitLookup(properties),
                ExpenseDetails {
                    property_id: Some(first),
                    unit_id: Some(unit),
                    category: ExpenseCategory::Repair,
                    amount: Money::new(12_500, ils, ils).unwrap(),
                    paid_on: date!(2026 - 06 - 05),
                    note: None,
                    vendor_id: None,
                },
            )?;
            let vendor = add_vendor(
                tx.expenses_and_vendors().1,
                VendorDetails {
                    name: "Invented Plumbing".into(),
                    ..VendorDetails::default()
                },
            )?;
            assert_eq!((unit, tenant), (UnitId::from_raw(1), TenantId::from_raw(1)));
            assert_eq!(expense, ExpenseId::from_raw(1));
            assert_eq!(vendor, VendorId::from_raw(1));
            Ok(())
        })
        .unwrap();
        uow
    }

    #[test]
    fn inv_d2_link_requires_existing_entity_of_known_kind() {
        let mut uow = on_record();
        for kind in [
            EntityKind::Property,
            EntityKind::Unit,
            EntityKind::Lease,
            EntityKind::Tenant,
            EntityKind::Expense,
            EntityKind::Vendor,
        ] {
            let missing = link(kind, 9);
            let refused = in_run(&mut uow, |tx| attach(tx, file(SHARED, 10), missing));
            assert_eq!(refused, Err(AppError::UnknownLinkedEntity(missing)));
            assert!(listed(&mut uow, kind, 9).is_empty());

            in_run(&mut uow, |tx| attach(tx, file(SHARED, 10), link(kind, 1))).unwrap();
            assert_eq!(listed(&mut uow, kind, 1).len(), 1);
        }

        let unit_numbered_like_a_property = link(EntityKind::Unit, 2);
        assert_eq!(
            in_run(&mut uow, |tx| attach(
                tx,
                file(SHARED, 10),
                unit_numbered_like_a_property
            )),
            Err(AppError::UnknownLinkedEntity(unit_numbered_like_a_property))
        );
        assert!(listed(&mut uow, EntityKind::Unit, 2).is_empty());
        assert_eq!(
            EntityKind::parse("boiler"),
            Err(DocumentsError::UnknownEntityKind)
        );
    }

    #[test]
    fn inv_d3_oversize_attach_is_refused_before_anything_is_saved() {
        let mut uow = on_record();
        let refused = in_run(&mut uow, |tx| {
            attach(tx, file(SHARED, 26_214_401), link(EntityKind::Tenant, 1))
        });
        assert_eq!(refused, Err(AppError::Documents(DocumentsError::TooLarge)));
        assert!(listed(&mut uow, EntityKind::Tenant, 1).is_empty());
    }

    #[test]
    fn inv_d4_blob_released_only_when_unreferenced() {
        let mut uow = on_record();
        let (first, second) = in_run(&mut uow, |tx| {
            Ok((
                attach(tx, file(SHARED, 10), link(EntityKind::Tenant, 1))?,
                attach(tx, file(SHARED, 10), link(EntityKind::Property, 1))?,
            ))
        })
        .unwrap();
        assert_eq!(first, second);
        let address = BlobAddress::parse(SHARED).unwrap();

        in_run(&mut uow, |tx| {
            unlink_document(tx.documents().0, first, link(EntityKind::Tenant, 1))
        })
        .unwrap();
        assert_eq!(
            in_run(&mut uow, |tx| Ok(tx
                .documents()
                .0
                .address_in_use(&address)?)),
            Ok(true)
        );

        let released = in_run(&mut uow, |tx| delete_document(tx.documents().0, first));
        assert_eq!(released, Ok(Some(address)));
        assert!(listed(&mut uow, EntityKind::Property, 1).is_empty());

        assert_eq!(
            in_run(&mut uow, |tx| delete_document(tx.documents().0, first)),
            Err(AppError::DocumentNotFound(first))
        );
    }

    fn stored(uow: &mut InMemoryUnitOfWork, id: DocumentId) -> Document {
        in_run(uow, |tx| Ok(tx.documents().0.get(id)?))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn inv_d5_discarded_lease_leaves_no_dangling_document() {
        let mut uow = on_record();
        let lease = LeaseId::from_raw(1);
        let (shared, lease_only) = in_run(&mut uow, |tx| {
            let shared = attach(tx, file(SHARED, 10), link(EntityKind::Lease, 1))?;
            let (documents, ..) = tx.documents();
            let mut document = documents.get(shared)?.unwrap();
            document.link_to(link(EntityKind::Tenant, 1));
            documents.save(&document)?;
            let lease_only = attach(tx, file(OTHER, 10), link(EntityKind::Lease, 1))?;
            Ok((shared, lease_only))
        })
        .unwrap();

        in_run(&mut uow, |tx| {
            LeaseRepository::remove(tx, lease)?;
            remove_record_documents(tx.documents().0, EntityKind::Lease, lease.raw())
        })
        .unwrap();

        assert!(listed(&mut uow, EntityKind::Lease, 1).is_empty());
        assert_eq!(
            stored(&mut uow, shared).links(),
            &[link(EntityKind::Tenant, 1)]
        );
        let kept = stored(&mut uow, lease_only);
        assert!(kept.links().is_empty());
        assert_eq!(kept.blob_address(), &BlobAddress::parse(OTHER).unwrap());
    }

    #[test]
    fn inv_d5_discarded_lease_removes_no_other_link() {
        let mut uow = on_record();
        let others = [
            link(EntityKind::Property, 1),
            link(EntityKind::Unit, 1),
            link(EntityKind::Lease, 2),
            link(EntityKind::Tenant, 1),
        ];
        let (filed_everywhere, on_other_lease) = in_run(&mut uow, |tx| {
            let everywhere = attach(tx, file(SHARED, 10), link(EntityKind::Lease, 1))?;
            let elsewhere = attach(tx, file(OTHER, 10), link(EntityKind::Tenant, 1))?;
            let (documents, ..) = tx.documents();
            let mut parts = documents.get(everywhere)?.unwrap().into_parts();
            parts.links.extend(others);
            documents.save(&Document::restore(parts))?;
            let mut parts = documents.get(elsewhere)?.unwrap().into_parts();
            parts.links = vec![link(EntityKind::Lease, 2)];
            documents.save(&Document::restore(parts))?;
            Ok((everywhere, elsewhere))
        })
        .unwrap();
        let before = stored(&mut uow, filed_everywhere).into_parts();
        let untouched = stored(&mut uow, on_other_lease);

        in_run(&mut uow, |tx| {
            remove_record_documents(tx.documents().0, EntityKind::Lease, 1)
        })
        .unwrap();

        let after = stored(&mut uow, filed_everywhere).into_parts();
        assert_eq!(after.links, others);
        assert_eq!(after.file, before.file);
        assert_eq!(after.added_at, before.added_at);
        assert_eq!(stored(&mut uow, on_other_lease), untouched);
    }

    #[test]
    fn inv_d7_unlinked_upload_of_a_stored_file_is_refused() {
        let mut uow = on_record();
        let first = in_run(&mut uow, |tx| attach_unlinked(tx, file(SHARED, 10))).unwrap();
        assert!(in_run(&mut uow, |tx| Ok(tx.documents().0.get(first)?))
            .unwrap()
            .unwrap()
            .links()
            .is_empty());

        let refused = in_run(&mut uow, |tx| attach_unlinked(tx, file(SHARED, 10)));
        assert_eq!(
            refused,
            Err(AppError::Documents(DocumentsError::AlreadyStored(first)))
        );
        assert_eq!(
            in_run(&mut uow, |tx| Ok(tx.documents().0.next_id()?)),
            Ok(DocumentId::from_raw(first.raw() + 1))
        );

        let staged_in_same_run = in_run(&mut uow, |tx| {
            let other = attach_unlinked(tx, file(OTHER, 10))?;
            Ok((other, attach_unlinked(tx, file(OTHER, 10))))
        })
        .unwrap();
        assert_eq!(
            staged_in_same_run.1,
            Err(AppError::Documents(DocumentsError::AlreadyStored(
                staged_in_same_run.0
            )))
        );
    }

    #[test]
    fn inv_d7_refusal_names_the_stored_document() {
        let mut uow = on_record();
        let (stored, linked) = in_run(&mut uow, |tx| {
            Ok((
                attach(tx, file(SHARED, 10), link(EntityKind::Tenant, 1))?,
                attach(tx, file(SHARED, 10), link(EntityKind::Property, 1))?,
            ))
        })
        .unwrap();
        assert_eq!(linked, stored);
        assert_eq!(
            in_run(&mut uow, |tx| attach_unlinked(tx, file(SHARED, 10))),
            Err(AppError::Documents(DocumentsError::AlreadyStored(stored)))
        );
        assert_eq!(all_documents(&mut uow).len(), 1);
    }

    #[test]
    fn a_record_upload_of_stored_bytes_is_still_accepted() {
        let mut uow = on_record();
        let unlinked = in_run(&mut uow, |tx| attach_unlinked(tx, file(SHARED, 10))).unwrap();
        let filed = in_run(&mut uow, |tx| {
            attach(tx, file(SHARED, 10), link(EntityKind::Tenant, 1))
        })
        .unwrap();
        assert_eq!(filed, unlinked);
        assert_eq!(
            listed(&mut uow, EntityKind::Tenant, 1),
            all_documents(&mut uow)
        );
    }

    fn all_documents(uow: &mut InMemoryUnitOfWork) -> Vec<Document> {
        in_run(uow, |tx| {
            Ok(tx.documents().0.list_matching(&DocumentFilter::default())?)
        })
        .unwrap()
    }

    fn attach_named(
        uow: &mut InMemoryUnitOfWork,
        name: &str,
        link: DocumentLink,
        today: Date,
    ) -> Result<AttachedDocument, AppError> {
        let file = DocumentFile {
            original_name: name.into(),
            ..file(SHARED, 10)
        };
        in_run(uow, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            attach_document(documents, &linked, file, Some(link), today)
        })
    }

    #[test]
    fn inv_d13_a_record_upload_of_stored_bytes_creates_no_second_document() {
        let mut uow = on_record();
        let tenant = link(EntityKind::Tenant, 1);
        let property = link(EntityKind::Property, 1);
        let later = date!(2026 - 06 - 20);

        let saved = attach_named(&mut uow, "scan.pdf", tenant, TODAY).unwrap();
        let reported = |outcome| AttachedDocument {
            id: saved.id,
            original_name: "scan.pdf".into(),
            outcome,
        };
        assert_eq!(saved, reported(AttachOutcome::Saved));
        assert_eq!(
            attach_named(&mut uow, "deed copy.pdf", property, later),
            Ok(reported(AttachOutcome::Linked))
        );
        assert_eq!(
            attach_named(&mut uow, "deed again.pdf", property, later),
            Ok(reported(AttachOutcome::AlreadyOnRecord))
        );

        let documents = all_documents(&mut uow);
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id(), saved.id);
        assert_eq!(documents[0].original_name(), "scan.pdf");
        assert_eq!(documents[0].added_at(), TODAY);
        assert_eq!(documents[0].links(), &[tenant, property]);
        assert_eq!(
            in_run(&mut uow, |tx| Ok(tx.documents().0.next_id()?)),
            Ok(DocumentId::from_raw(saved.id.raw() + 1))
        );
    }

    #[test]
    fn a_refused_record_upload_of_stored_bytes_links_nothing() {
        let mut uow = on_record();
        let tenant = link(EntityKind::Tenant, 1);
        attach_named(&mut uow, "scan.pdf", tenant, TODAY).unwrap();
        let before = all_documents(&mut uow);

        let missing = link(EntityKind::Lease, 9);
        assert_eq!(
            attach_named(&mut uow, "scan.pdf", missing, TODAY),
            Err(AppError::UnknownLinkedEntity(missing))
        );
        assert_eq!(
            attach_named(&mut uow, "  ", link(EntityKind::Property, 1), TODAY),
            Err(AppError::Documents(DocumentsError::EmptyName))
        );
        assert_eq!(all_documents(&mut uow), before);
    }

    fn link_stored(
        uow: &mut InMemoryUnitOfWork,
        id: DocumentId,
        link: DocumentLink,
    ) -> Result<Document, AppError> {
        in_run(uow, |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            link_document(documents, &linked, id, link)
        })
    }

    #[test]
    fn inv_d12_linking_adds_one_link_per_record_to_the_same_document() {
        let mut uow = on_record();
        let id = in_run(&mut uow, |tx| attach_unlinked(tx, file(SHARED, 10))).unwrap();
        let records = [
            link(EntityKind::Property, 1),
            link(EntityKind::Unit, 1),
            link(EntityKind::Lease, 1),
            link(EntityKind::Tenant, 1),
        ];

        for record in records {
            let first = link_stored(&mut uow, id, record).unwrap();
            assert_eq!(link_stored(&mut uow, id, record), Ok(first));
        }

        let documents = all_documents(&mut uow);
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id(), id);
        assert_eq!(documents[0].links(), &records);
    }

    #[test]
    fn inv_d2_a_refused_link_leaves_every_document_as_it_was() {
        let mut uow = on_record();
        let tenant = link(EntityKind::Tenant, 1);
        let id = in_run(&mut uow, |tx| attach(tx, file(SHARED, 10), tenant)).unwrap();
        let before = all_documents(&mut uow);

        // Property 2 is on file, unit 2 is not.
        for missing in [
            link(EntityKind::Property, 9),
            link(EntityKind::Unit, 2),
            link(EntityKind::Lease, 9),
            link(EntityKind::Tenant, 9),
        ] {
            assert_eq!(
                link_stored(&mut uow, id, missing),
                Err(AppError::UnknownLinkedEntity(missing))
            );
        }
        let unknown = DocumentId::from_raw(id.raw() + 1);
        assert_eq!(
            link_stored(&mut uow, unknown, tenant),
            Err(AppError::DocumentNotFound(unknown))
        );
        assert_eq!(all_documents(&mut uow), before);
    }

    fn named(n: u64, name: &str) -> DocumentFile {
        DocumentFile {
            blob_address: BlobAddress::parse(&format!("{n:064x}")).unwrap(),
            original_name: name.into(),
            ..file(SHARED, 10)
        }
    }

    fn browse(
        uow: &mut InMemoryUnitOfWork,
        query: DocumentQuery,
    ) -> Result<DocumentBrowse, AppError> {
        in_run(uow, |tx| {
            let (documents, properties, leases, _) = tx.documents();
            browse_documents(documents, properties, leases, query)
        })
    }

    fn browse_record(uow: &mut InMemoryUnitOfWork, record: DocumentLink) -> Vec<DocumentId> {
        let query = DocumentQuery {
            records: BTreeSet::from([record]),
            ..DocumentQuery::default()
        };
        ids(&browse(uow, query).unwrap().documents)
    }

    fn ids(documents: &[Document]) -> Vec<DocumentId> {
        documents.iter().map(Document::id).collect()
    }

    struct Tree {
        uow: InMemoryUnitOfWork,
        on_property: DocumentId,
        on_unit_and_its_lease: DocumentId,
        on_sibling_lease: DocumentId,
        on_other_property_unit: DocumentId,
        on_tenant: DocumentId,
        unlinked: DocumentId,
        records: Vec<DocumentLink>,
    }

    /// Property 1 holds units 1 and 2, property 2 holds unit 3. Draft lease 1 (tenant 1) is on
    /// unit 1, draft lease 2 (tenant 2) on unit 2, draft lease 3 (tenant 1) on unit 3. Drafts are
    /// never active, so they stand in for every lease that is not running.
    fn on_tree() -> Tree {
        let mut uow = InMemoryUnitOfWork::new();
        in_run(&mut uow, |tx| {
            let address =
                PropertyAddress::new("Invented Road", Some("3"), "Shelbyville", None, "ZZ")
                    .unwrap();
            let first = add_property(tx.properties(), address.clone())?;
            let second = add_property(tx.properties(), address)?;
            let units = [
                add_unit(tx.properties(), first, "Flat 1", UnitSpecs::default())?,
                add_unit(tx.properties(), first, "Flat 2", UnitSpecs::default())?,
                add_unit(tx.properties(), second, "Flat 3", UnitSpecs::default())?,
            ];
            let mut tenants = Vec::new();
            for name in ["Invented One", "Invented Two"] {
                let details = TenantDetails {
                    display_name: name.into(),
                    ..TenantDetails::default()
                };
                tenants.push(add_tenant(tx.tenants(), details)?);
            }
            let ils = Currency::new("ILS").unwrap();
            for (n, (unit, tenant)) in units
                .into_iter()
                .zip([tenants[0], tenants[1], tenants[0]])
                .enumerate()
            {
                let lease = Lease::draft(NewLease {
                    id: LeaseId::from_raw(n as u64 + 1),
                    unit_id: unit,
                    tenant_ids: vec![tenant],
                    term: DateRange::new(date!(2026 - 06 - 01), date!(2027 - 05 - 31)).unwrap(),
                    rent: Money::new(450_000, ils, ils).unwrap(),
                    due_day: 1,
                    deposit: Money::new(0, ils, ils).unwrap(),
                })?;
                LeaseRepository::insert(tx, lease)?;
            }
            Ok(())
        })
        .unwrap();

        let (on_property, on_unit_and_its_lease, on_sibling_lease) = in_run(&mut uow, |tx| {
            let on_property = attach(tx, named(1, "deed.pdf"), link(EntityKind::Property, 1))?;
            let shared = attach(tx, named(2, "keys.png"), link(EntityKind::Unit, 1))?;
            let (documents, ..) = tx.documents();
            let mut parts = documents.get(shared)?.unwrap().into_parts();
            parts.links.push(link(EntityKind::Lease, 1));
            documents.save(&Document::restore(parts))?;
            let sibling = attach(tx, named(3, "lease-2.pdf"), link(EntityKind::Lease, 2))?;
            Ok((on_property, shared, sibling))
        })
        .unwrap();
        let (on_other_property_unit, on_tenant, unlinked) = in_run(&mut uow, |tx| {
            Ok((
                attach(tx, named(4, "meter.jpg"), link(EntityKind::Unit, 3))?,
                attach(tx, named(5, "id-card.png"), link(EntityKind::Tenant, 1))?,
                attach_unlinked(tx, named(6, "receipt.pdf"))?,
            ))
        })
        .unwrap();

        let records = [
            (EntityKind::Property, 2),
            (EntityKind::Unit, 3),
            (EntityKind::Lease, 3),
            (EntityKind::Tenant, 2),
        ]
        .into_iter()
        .flat_map(|(kind, last)| (1..=last).map(move |id| link(kind, id)))
        .collect();
        Tree {
            uow,
            on_property,
            on_unit_and_its_lease,
            on_sibling_lease,
            on_other_property_unit,
            on_tenant,
            unlinked,
            records,
        }
    }

    #[test]
    fn inv_d8_property_filter_rolls_up_units_and_leases() {
        let mut tree = on_tree();
        assert_eq!(
            browse_record(&mut tree.uow, link(EntityKind::Property, 1)),
            vec![
                tree.on_property,
                tree.on_unit_and_its_lease,
                tree.on_sibling_lease
            ]
        );
        assert_eq!(
            browse_record(&mut tree.uow, link(EntityKind::Property, 2)),
            vec![tree.on_other_property_unit]
        );
    }

    #[test]
    fn property_filter_does_not_roll_up_to_an_expense_on_that_property() {
        let mut uow = on_record();
        let receipt = in_run(&mut uow, |tx| {
            attach(tx, file(SHARED, 10), link(EntityKind::Expense, 1))
        })
        .unwrap();

        assert!(browse_record(&mut uow, link(EntityKind::Property, 1)).is_empty());
        assert!(browse_record(&mut uow, link(EntityKind::Unit, 1)).is_empty());
        assert_eq!(
            browse_record(&mut uow, link(EntityKind::Expense, 1)),
            vec![receipt]
        );
    }

    #[test]
    fn inv_d9_unit_filter_rolls_up_leases_and_tenant_is_direct() {
        let mut tree = on_tree();
        assert_eq!(
            browse_record(&mut tree.uow, link(EntityKind::Unit, 1)),
            vec![tree.on_unit_and_its_lease]
        );
        assert_eq!(
            browse_record(&mut tree.uow, link(EntityKind::Unit, 2)),
            vec![tree.on_sibling_lease]
        );
        assert_eq!(
            browse_record(&mut tree.uow, link(EntityKind::Lease, 1)),
            vec![tree.on_unit_and_its_lease]
        );
        assert_eq!(
            browse_record(&mut tree.uow, link(EntityKind::Tenant, 1)),
            vec![tree.on_tenant]
        );
        assert!(browse_record(&mut tree.uow, link(EntityKind::Tenant, 2)).is_empty());
    }

    #[test]
    fn inv_d10_counts_match_filter_results() {
        let mut tree = on_tree();
        let counts = browse(&mut tree.uow, DocumentQuery::default())
            .unwrap()
            .counts;
        for record in tree.records.clone() {
            let listed = browse_record(&mut tree.uow, record).len();
            assert_eq!(counts.of(record), listed, "{record:?}");
        }
        assert_eq!(counts.of(link(EntityKind::Property, 1)), 3);

        let all = browse(&mut tree.uow, DocumentQuery::default()).unwrap();
        assert_eq!(counts.total, all.documents.len());
        assert_eq!(counts.total, 6);
        let unlinked = browse(
            &mut tree.uow,
            DocumentQuery {
                linked: LinkedState::Unlinked,
                ..DocumentQuery::default()
            },
        )
        .unwrap();
        assert_eq!(ids(&unlinked.documents), vec![tree.unlinked]);
        assert_eq!(
            counts.unlinked,
            all.documents.iter().filter(|d| !d.has_links()).count()
        );
        assert_eq!(counts.unlinked, 1);

        let searched = browse(
            &mut tree.uow,
            DocumentQuery {
                search: Some("PDF".into()),
                ..DocumentQuery::default()
            },
        )
        .unwrap();
        assert_eq!(searched.counts, counts);
    }

    #[test]
    fn search_ignores_case_and_matches_wildcards_literally() {
        let mut tree = on_tree();
        let searched = |uow: &mut InMemoryUnitOfWork, text: &str, record: Option<DocumentLink>| {
            let query = DocumentQuery {
                search: Some(text.into()),
                records: record.into_iter().collect(),
                ..DocumentQuery::default()
            };
            ids(&browse(uow, query).unwrap().documents)
        };
        assert_eq!(
            searched(&mut tree.uow, "LEASE", None),
            vec![tree.on_sibling_lease]
        );
        assert_eq!(
            searched(&mut tree.uow, ".pdf", Some(link(EntityKind::Unit, 1))),
            Vec::<DocumentId>::new()
        );
        assert_eq!(
            searched(&mut tree.uow, ".PDF", Some(link(EntityKind::Property, 1))),
            vec![tree.on_property, tree.on_sibling_lease]
        );
        in_run(&mut tree.uow, |tx| {
            attach_unlinked(tx, named(7, "500.pdf"))?;
            attach_unlinked(tx, named(8, "axb.png"))
        })
        .unwrap();
        assert!(searched(&mut tree.uow, "50%", None).is_empty());
        assert!(searched(&mut tree.uow, "a_b", None).is_empty());
    }

    #[test]
    fn inv_d16_unlinked_with_a_record_of_any_kind_is_refused() {
        let mut tree = on_tree();
        for kind in [
            EntityKind::Property,
            EntityKind::Unit,
            EntityKind::Lease,
            EntityKind::Tenant,
        ] {
            let refused = browse(
                &mut tree.uow,
                DocumentQuery {
                    linked: LinkedState::Unlinked,
                    records: BTreeSet::from([link(kind, 1)]),
                    ..DocumentQuery::default()
                },
            );
            assert_eq!(
                refused,
                Err(AppError::Documents(DocumentsError::UnlinkedWithRecord)),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_failed_run_leaves_no_attached_document() {
        let mut uow = on_record();
        let failing_handler = |_: &(), _: &mut dyn UnitOfWorkTransaction| {
            Err(AppError::HandlerFailed("disk gone".into()))
        };
        let outcome = uow.run(
            |tx| {
                attach(tx, file(SHARED, 10), link(EntityKind::Tenant, 1))?;
                Ok(((), vec![()]))
            },
            &[&failing_handler],
        );
        assert!(outcome.is_err());
        assert!(listed(&mut uow, EntityKind::Tenant, 1).is_empty());
        assert_eq!(
            in_run(&mut uow, |tx| Ok(tx.documents().0.next_id()?)),
            Ok(DocumentId::from_raw(1))
        );
    }
}
