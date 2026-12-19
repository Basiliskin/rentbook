use rentbook_core::application::AppError;
use std::collections::BTreeSet;

use rentbook_core::documents::application::{
    attach_document, DocumentFilter, DocumentRepository, DocumentRepositoryError, LinkedState,
    RepositoryLinkedEntities,
};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, EntityKind, ViewableKind,
};
use rentbook_core::leasing::domain::{Tenant, TenantDetails};
use rentbook_core::shared::{Currency, DocumentId, TenantId};
use rentbook_store::{migrations, SqliteDocumentRepository, SqliteUnitOfWork};
use rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params, UnlockedVault};
use rusqlite::{params, Connection};
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn open_vault() -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let pending = begin_setup(
        dir.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, migrations()).unwrap();
    (dir, vault)
}

fn address(fill: char) -> BlobAddress {
    BlobAddress::parse(&fill.to_string().repeat(64)).unwrap()
}

fn link(kind: EntityKind, entity_id: u64) -> DocumentLink {
    DocumentLink { kind, entity_id }
}

fn file(blob: BlobAddress, name: &str, viewable_kind: Option<ViewableKind>) -> DocumentFile {
    DocumentFile {
        blob_address: blob,
        size: 2_048,
        mime: viewable_kind
            .map_or("application/octet-stream", ViewableKind::mime)
            .into(),
        original_name: name.into(),
        viewable_kind,
    }
}

fn document(raw: u64, blob: BlobAddress, first: DocumentLink) -> Document {
    Document::attach(
        DocumentId::from_raw(raw),
        file(blob, "invented-lease-scan.pdf", Some(ViewableKind::Pdf)),
        date!(2026 - 05 - 14),
        first,
    )
    .unwrap()
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn ids(documents: &[Document]) -> Vec<u64> {
    documents.iter().map(|d| d.id().raw()).collect()
}

#[test]
fn saved_documents_read_back_equal_with_and_without_a_viewable_kind() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteDocumentRepository::new(vault.connection());
    assert_eq!(repo.next_id(), Ok(DocumentId::from_raw(1)));

    let pdf = document(1, address('a'), link(EntityKind::Lease, 7));
    let notes = Document::attach(
        DocumentId::from_raw(2),
        file(address('b'), "invented-notes.txt", None),
        date!(2024 - 02 - 29),
        link(EntityKind::Lease, 7),
    )
    .unwrap();
    repo.save(&pdf).unwrap();
    repo.save(&notes).unwrap();

    assert_eq!(repo.get(pdf.id()), Ok(Some(pdf.clone())));
    let read_notes = repo.get(notes.id()).unwrap().unwrap();
    assert_eq!(read_notes, notes);
    assert_eq!(read_notes.viewable_kind(), None);
    assert_eq!(read_notes.added_at(), date!(2024 - 02 - 29));
    assert_eq!(repo.next_id(), Ok(DocumentId::from_raw(3)));

    assert_eq!(
        repo.list_for(EntityKind::Lease, 7),
        Ok(vec![pdf.clone(), notes.clone()])
    );
    assert_eq!(repo.list_for(EntityKind::Tenant, 7), Ok(vec![]));
    assert_eq!(repo.list_for(EntityKind::Lease, 8), Ok(vec![]));

    repo.delete(pdf.id()).unwrap();
    assert_eq!(repo.get(pdf.id()), Ok(None));
    assert_eq!(repo.list_for(EntityKind::Lease, 7), Ok(vec![notes]));
    assert_eq!(
        repo.delete(pdf.id()),
        Err(DocumentRepositoryError::NotFound(pdf.id()))
    );
}

#[test]
fn stored_text_is_fixed_and_dates_are_iso() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = SqliteDocumentRepository::new(conn);
    repo.save(&document(1, address('c'), link(EntityKind::Property, 3)))
        .unwrap();

    let (added_at, viewable): (String, String) = conn
        .query_row(
            "SELECT added_at, viewable_kind FROM documents_document WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let kind: String = conn
        .query_row(
            "SELECT entity_kind FROM documents_link WHERE document_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        (added_at.as_str(), viewable.as_str(), kind.as_str()),
        ("2026-05-14", "pdf", "property")
    );
}

#[test]
fn resaving_after_removing_a_link_keeps_exactly_the_remaining_links() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = SqliteDocumentRepository::new(conn);
    let mut doc = document(1, address('d'), link(EntityKind::Lease, 4));
    let mut both = doc.clone().into_parts();
    both.links.push(link(EntityKind::Tenant, 9));
    doc = Document::restore(both);
    repo.save(&doc).unwrap();
    assert_eq!(count(conn, "documents_link"), 2);

    doc.remove_links_to(EntityKind::Lease, 4);
    repo.save(&doc).unwrap();

    assert_eq!(repo.list_for(EntityKind::Lease, 4), Ok(vec![]));
    let listed = repo.list_for(EntityKind::Tenant, 9).unwrap();
    assert_eq!(ids(&listed), [1]);
    assert_eq!(listed[0].links(), [link(EntityKind::Tenant, 9)]);
    assert_eq!(count(conn, "documents_link"), 1);
    assert_eq!(count(conn, "documents_document"), 1);
}

#[test]
fn delete_removes_the_links_with_the_document() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = SqliteDocumentRepository::new(conn);
    repo.save(&document(1, address('e'), link(EntityKind::Unit, 2)))
        .unwrap();
    repo.delete(DocumentId::from_raw(1)).unwrap();
    assert_eq!(count(conn, "documents_link"), 0);
    assert_eq!(count(conn, "documents_document"), 0);
}

#[test]
fn an_address_is_in_use_until_its_one_document_is_deleted() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteDocumentRepository::new(vault.connection());
    let held = address('f');
    repo.save(&document(1, held.clone(), link(EntityKind::Lease, 1)))
        .unwrap();
    let second = document(2, held.clone(), link(EntityKind::Tenant, 2));
    assert!(is_storage(repo.save(&second)));
    assert_eq!(repo.list_for(EntityKind::Tenant, 2), Ok(vec![]));

    assert_eq!(repo.address_in_use(&held), Ok(true));
    assert_eq!(repo.address_in_use(&address('0')), Ok(false));
    repo.delete(DocumentId::from_raw(1)).unwrap();
    assert_eq!(repo.address_in_use(&held), Ok(false));
    repo.save(&second).unwrap();
    assert_eq!(repo.address_in_use(&held), Ok(true));
}

fn is_storage<T: std::fmt::Debug>(result: Result<T, DocumentRepositoryError>) -> bool {
    matches!(result, Err(DocumentRepositoryError::Storage(_)))
}

#[test]
fn an_unknown_entity_kind_in_a_row_is_a_storage_error() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let repo = SqliteDocumentRepository::new(conn);
    SqliteDocumentRepository::new(conn)
        .save(&document(1, address('1'), link(EntityKind::Lease, 5)))
        .unwrap();
    conn.execute(
        "INSERT INTO documents_link (document_id, entity_kind, entity_id) VALUES (1, 'boiler', 5)",
        [],
    )
    .unwrap();

    assert!(is_storage(repo.get(DocumentId::from_raw(1))));
    assert!(is_storage(repo.list_for(EntityKind::Lease, 5)));
}

#[test]
fn a_malformed_address_or_viewable_kind_in_a_row_is_a_storage_error() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let repo = SqliteDocumentRepository::new(conn);
    conn.execute(
        "INSERT INTO documents_document \
         (id, blob_address, size, mime, original_name, added_at, viewable_kind) \
         VALUES (1, ?1, 10, 'image/png', 'scan.png', '2026-05-14', 'png'), \
                (2, ?2, 10, 'image/png', 'scan.png', '2026-05-14', 'tiff')",
        params!["A".repeat(64), "2".repeat(64)],
    )
    .unwrap();

    assert!(is_storage(repo.get(DocumentId::from_raw(1))));
    assert!(is_storage(repo.get(DocumentId::from_raw(2))));
}

fn invented_tenant(raw: u64) -> Tenant {
    let details = TenantDetails {
        display_name: "Invented Tenant".into(),
        ..TenantDetails::default()
    };
    Tenant::new(TenantId::from_raw(raw), details).unwrap()
}

fn attach_to_new_tenant(
    vault: &mut UnlockedVault,
    then: Result<(), AppError>,
) -> Result<DocumentId, AppError> {
    let installation = vault.installation_currency();
    SqliteUnitOfWork::new(vault.connection_mut(), installation).run(
        |tx| {
            tx.tenants().insert(invented_tenant(1))?;
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            let attached = attach_document(
                documents,
                &linked,
                file(
                    address('3'),
                    "invented-id-card.png",
                    Some(ViewableKind::Png),
                ),
                Some(link(EntityKind::Tenant, 1)),
                date!(2026 - 06 - 01),
            )?;
            then?;
            Ok((attached.id, Vec::<()>::new()))
        },
        &[],
    )
}

#[test]
fn a_failed_unit_of_work_leaves_no_document_rows() {
    let (_dir, mut vault) = open_vault();
    let failed = attach_to_new_tenant(&mut vault, Err(AppError::Storage("invented".into())));
    assert!(failed.is_err());
    assert_eq!(count(vault.connection(), "documents_document"), 0);
    assert_eq!(count(vault.connection(), "documents_link"), 0);
}

#[test]
fn a_committed_unit_of_work_stores_the_attached_document() {
    let (_dir, mut vault) = open_vault();
    let id = attach_to_new_tenant(&mut vault, Ok(())).unwrap();
    let repo = SqliteDocumentRepository::new(vault.connection());
    let listed = repo.list_for(EntityKind::Tenant, 1).unwrap();
    assert_eq!(ids(&listed), [id.raw()]);
    assert_eq!(listed[0].original_name(), "invented-id-card.png");
}

fn unlinked(raw: u64, blob: BlobAddress, name: &str, added_at: time::Date) -> Document {
    Document::unlinked(DocumentId::from_raw(raw), file(blob, name, None), added_at).unwrap()
}

fn search(repo: &SqliteDocumentRepository<'_>, text: &str) -> Vec<u64> {
    let filter = DocumentFilter {
        search: Some(text.into()),
        ..DocumentFilter::default()
    };
    ids(&repo.list_matching(&filter).unwrap())
}

#[test]
fn filtered_lists_match_names_literally_unlinked_and_link_sets() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteDocumentRepository::new(vault.connection());
    let day = date!(2026 - 05 - 14);
    let mut parts = unlinked(1, address('1'), "lease-2025.pdf", day).into_parts();
    parts.links = vec![link(EntityKind::Unit, 1), link(EntityKind::Lease, 4)];
    let shared = Document::restore(parts);
    let on_tenant = Document::attach(
        DocumentId::from_raw(2),
        file(address('2'), "500.pdf", None),
        day,
        link(EntityKind::Tenant, 1),
    )
    .unwrap();
    for document in [
        shared.clone(),
        on_tenant.clone(),
        unlinked(3, address('3'), "axb.png", day),
        unlinked(4, address('4'), "Notes_100%.txt", day),
    ] {
        repo.save(&document).unwrap();
    }

    assert_eq!(search(&repo, "LEASE"), vec![1]);
    assert_eq!(search(&repo, "50%"), Vec::<u64>::new());
    assert_eq!(search(&repo, "a_b"), Vec::<u64>::new());
    assert_eq!(search(&repo, "_100%"), vec![4]);
    assert_eq!(search(&repo, "pdf"), vec![1, 2]);

    let unlinked_only = DocumentFilter {
        linked: LinkedState::Unlinked,
        ..DocumentFilter::default()
    };
    assert_eq!(
        ids(&repo.list_matching(&unlinked_only).unwrap()),
        vec![3, 4]
    );

    let tree = DocumentFilter {
        link_groups: vec![BTreeSet::from([
            link(EntityKind::Unit, 1),
            link(EntityKind::Lease, 4),
            link(EntityKind::Tenant, 9),
        ])],
        ..DocumentFilter::default()
    };
    assert_eq!(repo.list_matching(&tree), Ok(vec![shared.clone()]));
    let nothing = DocumentFilter {
        link_groups: vec![BTreeSet::new()],
        ..DocumentFilter::default()
    };
    assert_eq!(repo.list_matching(&nothing), Ok(vec![]));
    assert_eq!(
        repo.list_matching(&DocumentFilter::default())
            .unwrap()
            .len(),
        4
    );

    assert_eq!(
        repo.all_links(),
        Ok(vec![
            (shared.id(), link(EntityKind::Unit, 1)),
            (shared.id(), link(EntityKind::Lease, 4)),
            (on_tenant.id(), link(EntityKind::Tenant, 1)),
        ])
    );
}

#[test]
fn find_by_address_names_the_one_document_holding_it() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteDocumentRepository::new(vault.connection());
    let held = unlinked(2, address('e'), "held.pdf", date!(2026 - 05 - 20));
    repo.save(&held).unwrap();
    repo.save(&unlinked(
        3,
        address('d'),
        "other.pdf",
        date!(2026 - 05 - 14),
    ))
    .unwrap();

    let older_copy = unlinked(1, address('e'), "copy.pdf", date!(2026 - 05 - 14));
    assert!(is_storage(repo.save(&older_copy)));
    assert_eq!(repo.find_by_address(&address('e')), Ok(Some(held.id())));
    assert_eq!(repo.find_by_address(&address('f')), Ok(None));
}
