use std::collections::BTreeSet;

use time::Date;

use crate::application::AppError;
use crate::documents::domain::{BlobAddress, Document, DocumentFile, DocumentLink, EntityKind};
use crate::shared::{DocumentId, LeaseId};

use super::linked_entities::LinkedEntityLookup;
use super::ports::DocumentRepository;

pub fn attach_document(
    documents: &mut dyn DocumentRepository,
    linked: &dyn LinkedEntityLookup,
    file: DocumentFile,
    link: DocumentLink,
    today: Date,
) -> Result<DocumentId, AppError> {
    if !linked.exists(link)? {
        return Err(AppError::UnknownLinkedEntity(link));
    }
    let document = Document::attach(documents.next_id()?, file, today, link)?;
    documents.save(&document)?;
    Ok(document.id())
}

pub fn list_documents(
    documents: &dyn DocumentRepository,
    kind: EntityKind,
    entity_id: u64,
) -> Result<Vec<Document>, AppError> {
    Ok(documents.list_for(kind, entity_id)?)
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

/// Run beside discarding a draft lease: documents also filed elsewhere keep their other links,
/// the rest are deleted, and the blob addresses nothing uses any more are returned.
pub fn remove_lease_documents(
    documents: &mut dyn DocumentRepository,
    lease_id: LeaseId,
) -> Result<Vec<BlobAddress>, AppError> {
    let lease = lease_id.raw();
    let mut orphaned = BTreeSet::new();
    for mut document in documents.list_for(EntityKind::Lease, lease)? {
        document.remove_links_to(EntityKind::Lease, lease);
        if document.has_links() {
            documents.save(&document)?;
        } else {
            documents.delete(document.id())?;
            orphaned.insert(document.blob_address().clone());
        }
    }
    let mut released = Vec::new();
    for address in orphaned {
        if !documents.address_in_use(&address)? {
            released.push(address);
        }
    }
    Ok(released)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::application::{InMemoryUnitOfWork, UnitOfWorkTransaction};
    use crate::documents::application::RepositoryLinkedEntities;
    use crate::documents::domain::{DocumentsError, ViewableKind};
    use crate::leasing::application::{add_tenant, LeaseRepository};
    use crate::leasing::domain::{Lease, NewLease, TenantDetails};
    use crate::properties::application::{add_property, add_unit};
    use crate::properties::domain::{PropertyAddress, UnitSpecs};
    use crate::shared::{Currency, DateRange, Money, TenantId, UnitId};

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
        let (documents, properties, leases, tenants) = tx.documents();
        let linked = RepositoryLinkedEntities {
            properties,
            leases,
            tenants,
        };
        attach_document(documents, &linked, file, link, TODAY)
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

    /// Property 1 holds unit 1, property 2 has no units, tenant 1 rents unit 1 on draft lease 1.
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
            assert_eq!((unit, tenant), (UnitId::from_raw(1), TenantId::from_raw(1)));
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
            EntityKind::parse("vendor"),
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

        let released = in_run(&mut uow, |tx| delete_document(tx.documents().0, first));
        assert_eq!(released, Ok(None));
        let released = in_run(&mut uow, |tx| delete_document(tx.documents().0, second));
        assert_eq!(released, Ok(Some(BlobAddress::parse(SHARED).unwrap())));
        assert!(listed(&mut uow, EntityKind::Property, 1).is_empty());

        assert_eq!(
            in_run(&mut uow, |tx| delete_document(tx.documents().0, second)),
            Err(AppError::DocumentNotFound(second))
        );
    }

    #[test]
    fn inv_d5_discarded_lease_leaves_no_dangling_document() {
        let mut uow = on_record();
        let lease = LeaseId::from_raw(1);
        let (shared, lease_only) = in_run(&mut uow, |tx| {
            let shared = attach(tx, file(SHARED, 10), link(EntityKind::Lease, 1))?;
            let (documents, ..) = tx.documents();
            let mut document = documents.get(shared)?.unwrap().into_parts();
            document.links.push(link(EntityKind::Tenant, 1));
            documents.save(&Document::restore(document))?;
            let lease_only = attach(tx, file(OTHER, 10), link(EntityKind::Lease, 1))?;
            Ok((shared, lease_only))
        })
        .unwrap();

        let released = in_run(&mut uow, |tx| {
            LeaseRepository::remove(tx, lease)?;
            remove_lease_documents(tx.documents().0, lease)
        })
        .unwrap();

        assert_eq!(released, vec![BlobAddress::parse(OTHER).unwrap()]);
        let kept = listed(&mut uow, EntityKind::Tenant, 1);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id(), shared);
        assert_eq!(kept[0].links(), &[link(EntityKind::Tenant, 1)]);
        assert!(in_run(&mut uow, |tx| Ok(tx.documents().0.get(lease_only)?))
            .unwrap()
            .is_none());
        assert!(listed(&mut uow, EntityKind::Lease, 1).is_empty());
    }

    #[test]
    fn inv_d5_lease_documents_sharing_one_blob_release_it_once() {
        let mut uow = on_record();
        in_run(&mut uow, |tx| {
            attach(tx, file(SHARED, 10), link(EntityKind::Lease, 1))?;
            attach(tx, file(SHARED, 10), link(EntityKind::Lease, 1))
        })
        .unwrap();
        let released = in_run(&mut uow, |tx| {
            remove_lease_documents(tx.documents().0, LeaseId::from_raw(1))
        });
        assert_eq!(released, Ok(vec![BlobAddress::parse(SHARED).unwrap()]));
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
