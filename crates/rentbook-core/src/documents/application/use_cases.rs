use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use time::Date;

use crate::application::AppError;
use crate::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentsError, EntityKind, FileType,
};
use crate::expenses::application::ExpenseRepository;
use crate::leasing::application::LeaseRepository;
use crate::properties::application::PropertyRepository;
use crate::properties::domain::Property;
use crate::shared::{DocumentId, PropertyId, UnitId, VendorId};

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
    expenses: &dyn ExpenseRepository,
    query: DocumentQuery,
) -> Result<DocumentBrowse, AppError> {
    if query.linked == LinkedState::Unlinked && !query.records.is_empty() {
        return Err(DocumentsError::UnlinkedWithRecord.into());
    }
    let reach = Reach::new(properties, leases, expenses)?;
    let mut groups: BTreeMap<EntityKind, Records> = BTreeMap::new();
    for record in query.records {
        let rolled = reach.rolled_up(record)?;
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
        counts: count_documents(documents, &reach)?,
    })
}

fn count_documents(
    documents: &dyn DocumentRepository,
    reach: &Reach,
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
    for property in reach.properties.all()? {
        let (tree, branches) = reach.property_tree(&property)?;
        for (unit, branch) in branches {
            per_record.insert(unit, distinct(&branch));
        }
        per_record.insert(
            record(EntityKind::Property, property.id().raw()),
            distinct(&tree),
        );
    }
    let named_vendors = reach.expenses.naming_vendor.keys();
    let vendors = named_vendors.map(|vendor| record(EntityKind::Vendor, vendor.raw()));
    for record in vendors.chain(linked.keys().copied()) {
        if let Entry::Vacant(slot) = per_record.entry(record) {
            slot.insert(distinct(&reach.rolled_up(record)?));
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

type Records = BTreeSet<DocumentLink>;

/// The Expenses on file, read once per browse and indexed by what they are for and who was paid.
#[derive(Default)]
struct ExpenseIndex {
    on_property: BTreeMap<PropertyId, Records>,
    on_unit: BTreeMap<UnitId, Records>,
    naming_vendor: BTreeMap<VendorId, Records>,
}

impl ExpenseIndex {
    fn new(expenses: &dyn ExpenseRepository) -> Result<Self, AppError> {
        let mut index = Self::default();
        for expense in expenses.list()? {
            let entry = record(EntityKind::Expense, expense.id().raw());
            if let Some(property) = expense.property_id() {
                index.on_property.entry(property).or_default().insert(entry);
            }
            if let Some(unit) = expense.unit_id() {
                index.on_unit.entry(unit).or_default().insert(entry);
            }
            if let Some(vendor) = expense.vendor_id() {
                index.naming_vendor.entry(vendor).or_default().insert(entry);
            }
        }
        Ok(index)
    }

    fn of<K: Ord>(map: &BTreeMap<K, Records>, key: K) -> impl Iterator<Item = DocumentLink> + '_ {
        map.get(&key).into_iter().flatten().copied()
    }
}

/// Which records a ticked record reaches, shared by the filter and the counts (INV-D10, INV-D22).
struct Reach<'a> {
    properties: &'a dyn PropertyRepository,
    leases: &'a dyn LeaseRepository,
    expenses: ExpenseIndex,
}

impl<'a> Reach<'a> {
    fn new(
        properties: &'a dyn PropertyRepository,
        leases: &'a dyn LeaseRepository,
        expenses: &dyn ExpenseRepository,
    ) -> Result<Self, AppError> {
        Ok(Self {
            properties,
            leases,
            expenses: ExpenseIndex::new(expenses)?,
        })
    }

    fn rolled_up(&self, target: DocumentLink) -> Result<Records, AppError> {
        let id = target.entity_id;
        match target.kind {
            EntityKind::Property => match self.properties.get(PropertyId::from_raw(id))? {
                Some(property) => Ok(self.property_tree(&property)?.0),
                None => Ok(BTreeSet::from([target])),
            },
            EntityKind::Unit => self.unit_branch(UnitId::from_raw(id)),
            EntityKind::Vendor => {
                let mut reached = BTreeSet::from([target]);
                let paid = &self.expenses.naming_vendor;
                reached.extend(ExpenseIndex::of(paid, VendorId::from_raw(id)));
                Ok(reached)
            }
            EntityKind::Lease | EntityKind::Tenant | EntityKind::Expense => {
                Ok(BTreeSet::from([target]))
            }
        }
    }

    /// The records under a property, and each unit's own branch of them.
    fn property_tree(
        &self,
        property: &Property,
    ) -> Result<(Records, Vec<(DocumentLink, Records)>), AppError> {
        let mut tree = BTreeSet::from([record(EntityKind::Property, property.id().raw())]);
        tree.extend(ExpenseIndex::of(&self.expenses.on_property, property.id()));
        let mut branches = Vec::new();
        for unit in property.units() {
            let branch = self.unit_branch(unit.id())?;
            tree.extend(branch.iter().copied());
            branches.push((record(EntityKind::Unit, unit.id().raw()), branch));
        }
        Ok((tree, branches))
    }

    /// A unit with every lease ever drafted on it, ended and draft ones included, and every
    /// Expense paid for it.
    fn unit_branch(&self, unit: UnitId) -> Result<Records, AppError> {
        let mut branch = BTreeSet::from([record(EntityKind::Unit, unit.raw())]);
        for lease in self.leases.leases_on_unit(unit)? {
            branch.insert(record(EntityKind::Lease, lease.id().raw()));
        }
        branch.extend(ExpenseIndex::of(&self.expenses.on_unit, unit));
        Ok(branch)
    }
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
    use crate::expenses::application::{add_vendor, record_expense, set_vendor_hidden};
    use crate::expenses::domain::{
        seeded_category_id, ExpenseDetails, SeededCategoryKey, VendorDetails,
    };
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
                notice_days: None,
            })?;
            LeaseRepository::insert(tx, lease)?;
            let (expenses, categories, vendors, properties) = tx.expenses();
            let expense = record_expense(
                expenses,
                categories,
                vendors,
                &RepositoryUnitLookup(properties),
                ExpenseDetails {
                    property_id: Some(first),
                    unit_id: Some(unit),
                    category: seeded_category_id(SeededCategoryKey::Repair),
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
            let (documents, properties, leases, _, expenses, _) = tx.document_linking();
            browse_documents(documents, properties, leases, expenses, query)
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
                    notice_days: None,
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

    struct Receipts {
        on_unit_1: DocumentId,
        on_property_1: DocumentId,
        general: DocumentId,
        on_unit_2: DocumentId,
        on_unit_3: DocumentId,
        on_unit_1_and_property_1: DocumentId,
    }

    fn paid(
        tx: &mut dyn UnitOfWorkTransaction,
        on: (Option<u64>, Option<u64>),
        vendor: VendorId,
    ) -> Result<DocumentLink, AppError> {
        let (expenses, categories, vendors, properties) = tx.expenses();
        let ils = Currency::new("ILS").unwrap();
        let id = record_expense(
            expenses,
            categories,
            vendors,
            &RepositoryUnitLookup(properties),
            ExpenseDetails {
                property_id: on.0.map(PropertyId::from_raw),
                unit_id: on.1.map(UnitId::from_raw),
                category: seeded_category_id(SeededCategoryKey::Repair),
                amount: Money::new(12_500, ils, ils).unwrap(),
                paid_on: date!(2026 - 06 - 05),
                note: None,
                vendor_id: Some(vendor),
            },
        )?;
        Ok(link(EntityKind::Expense, id.raw()))
    }

    /// On the tree: Invented Plumbing (vendor 1) is paid for expense 1 on unit 1, general
    /// expense 3 and expense 5 on unit 3; Invented Roofing (vendor 2, hidden) for expense 2 on
    /// property 1 as a whole and expense 4 on unit 2. Each expense has one receipt, and the
    /// receipt of expense 1 is also filed under property 1.
    fn with_receipts(tree: &mut Tree) -> Receipts {
        let receipts = in_run(&mut tree.uow, |tx| {
            let mut vendor = |name: &str| {
                let details = VendorDetails {
                    name: name.into(),
                    ..VendorDetails::default()
                };
                add_vendor(tx.expenses_and_vendors().1, details)
            };
            let (plumbing, roofing) = (vendor("Invented Plumbing")?, vendor("Invented Roofing")?);
            let expenses = [
                paid(tx, (Some(1), Some(1)), plumbing)?,
                paid(tx, (Some(1), None), roofing)?,
                paid(tx, (None, None), plumbing)?,
                paid(tx, (Some(1), Some(2)), roofing)?,
                paid(tx, (Some(2), Some(3)), plumbing)?,
            ];
            set_vendor_hidden(tx.expenses_and_vendors().1, roofing, true)?;
            let mut receipt = |n: u64, on: DocumentLink| attach(tx, named(10 + n, "bill.pdf"), on);
            let [e1, e2, e3, e4, e5] = expenses;
            let receipts = Receipts {
                on_unit_1: receipt(1, e1)?,
                on_property_1: receipt(2, e2)?,
                general: receipt(3, e3)?,
                on_unit_2: receipt(4, e4)?,
                on_unit_3: receipt(5, e5)?,
                on_unit_1_and_property_1: receipt(6, e1)?,
            };
            let (documents, ..) = tx.documents();
            let id = receipts.on_unit_1_and_property_1;
            let mut parts = documents.get(id)?.unwrap().into_parts();
            parts.links.push(link(EntityKind::Property, 1));
            documents.save(&Document::restore(parts))?;
            Ok(receipts)
        })
        .unwrap();
        tree.records
            .extend((1..=5).map(|id| link(EntityKind::Expense, id)));
        tree.records
            .extend((1..=2).map(|id| link(EntityKind::Vendor, id)));
        receipts
    }

    fn browse_records(uow: &mut InMemoryUnitOfWork, records: &[DocumentLink]) -> Vec<DocumentId> {
        let query = DocumentQuery {
            records: records.iter().copied().collect(),
            ..DocumentQuery::default()
        };
        let mut listed = ids(&browse(uow, query).unwrap().documents);
        listed.sort();
        listed
    }

    fn sorted(mut ids: Vec<DocumentId>) -> Vec<DocumentId> {
        ids.sort();
        ids
    }

    #[test]
    fn inv_d22_property_and_unit_reach_the_receipts_of_expenses_on_them() {
        let mut tree = on_tree();
        let r = with_receipts(&mut tree);
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Property, 1)]),
            sorted(vec![
                tree.on_property,
                tree.on_unit_and_its_lease,
                tree.on_sibling_lease,
                r.on_unit_1,
                r.on_property_1,
                r.on_unit_2,
                r.on_unit_1_and_property_1,
            ])
        );
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Unit, 1)]),
            sorted(vec![
                tree.on_unit_and_its_lease,
                r.on_unit_1,
                r.on_unit_1_and_property_1
            ]),
            "not the sibling unit's receipt, nor the one on the whole property"
        );
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Property, 2)]),
            sorted(vec![tree.on_other_property_unit, r.on_unit_3])
        );
    }

    #[test]
    fn inv_d22_a_vendor_reaches_receipts_of_expenses_naming_it_hidden_or_not() {
        let mut tree = on_tree();
        let r = with_receipts(&mut tree);
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Vendor, 1)]),
            sorted(vec![
                r.on_unit_1,
                r.general,
                r.on_unit_3,
                r.on_unit_1_and_property_1
            ])
        );
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Vendor, 2)]),
            vec![r.on_property_1, r.on_unit_2],
            "vendor 2 is hidden and still reaches its receipts"
        );
    }

    #[test]
    fn inv_d22_a_general_expense_receipt_is_in_no_property() {
        let mut tree = on_tree();
        let r = with_receipts(&mut tree);
        for property in [1, 2] {
            let listed = browse_records(&mut tree.uow, &[link(EntityKind::Property, property)]);
            assert!(!listed.contains(&r.general), "property {property}");
        }
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Expense, 3)]),
            vec![r.general]
        );
        assert!(browse_records(&mut tree.uow, &[link(EntityKind::Vendor, 1)]).contains(&r.general));
    }

    #[test]
    fn inv_d22_an_expense_reaches_only_its_own_receipts() {
        let mut tree = on_tree();
        let r = with_receipts(&mut tree);
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Expense, 1)]),
            vec![r.on_unit_1, r.on_unit_1_and_property_1]
        );
        assert_eq!(
            browse_records(&mut tree.uow, &[link(EntityKind::Expense, 2)]),
            vec![r.on_property_1]
        );
    }

    #[test]
    fn inv_d22_property_and_vendor_narrow_and_two_vendors_widen() {
        let mut tree = on_tree();
        let r = with_receipts(&mut tree);
        let property_and_vendor = [link(EntityKind::Property, 1), link(EntityKind::Vendor, 1)];
        assert_eq!(
            browse_records(&mut tree.uow, &property_and_vendor),
            vec![r.on_unit_1, r.on_unit_1_and_property_1]
        );
        let both_vendors = [link(EntityKind::Vendor, 1), link(EntityKind::Vendor, 2)];
        assert_eq!(
            browse_records(&mut tree.uow, &both_vendors),
            sorted(vec![
                r.on_unit_1,
                r.on_property_1,
                r.general,
                r.on_unit_2,
                r.on_unit_3,
                r.on_unit_1_and_property_1
            ])
        );
    }

    #[test]
    fn inv_d22_counts_reach_receipts_once_and_without_a_direct_vendor_link() {
        let mut tree = on_tree();
        with_receipts(&mut tree);
        let counts = browse(&mut tree.uow, DocumentQuery::default())
            .unwrap()
            .counts;
        assert_eq!(counts.of(link(EntityKind::Property, 1)), 7);
        assert_eq!(counts.of(link(EntityKind::Unit, 1)), 3);
        assert_eq!(counts.of(link(EntityKind::Expense, 1)), 2);
        assert_eq!(counts.of(link(EntityKind::Vendor, 1)), 4);
        assert_eq!(
            counts.of(link(EntityKind::Vendor, 2)),
            2,
            "no document is linked to vendor 2 itself"
        );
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
        with_receipts(&mut tree);
        let counts = browse(&mut tree.uow, DocumentQuery::default())
            .unwrap()
            .counts;
        for record in tree.records.clone() {
            let listed = browse_record(&mut tree.uow, record).len();
            assert_eq!(counts.of(record), listed, "{record:?}");
        }
        assert_eq!(counts.of(link(EntityKind::Property, 1)), 7);

        let all = browse(&mut tree.uow, DocumentQuery::default()).unwrap();
        assert_eq!(counts.total, all.documents.len());
        assert_eq!(counts.total, 12);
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
            EntityKind::Expense,
            EntityKind::Vendor,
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
