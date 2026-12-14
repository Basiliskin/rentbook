use rentbook_core::documents::application::{DocumentFilter, DocumentRepository};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind,
};
use rentbook_core::shared::{Currency, DocumentId};
use rentbook_store::{migrations, SqliteDocumentRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, unlock_with_password_with,
    Argon2Params, Migration, UnlockedVault,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;
use time::macros::date;
use time::Date;

const PASSWORD: &str = "invented-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const BEFORE_MERGE_MIGRATION: usize = 8;
const MERGE_VERSION: i64 = 10;
const EARLY: Date = date!(2026 - 05 - 14);
const LATE: Date = date!(2026 - 05 - 20);

fn new_vault(profile: &TempDir, migrations: &[Migration]) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, migrations).unwrap()
}

fn vault_at_0009(profile: &TempDir) -> UnlockedVault {
    let vault = new_vault(profile, &migrations()[..BEFORE_MERGE_MIGRATION]);
    assert_eq!(times_recorded(vault.connection(), MERGE_VERSION - 1), 1);
    assert_eq!(times_recorded(vault.connection(), MERGE_VERSION), 0);
    vault
}

fn upgraded(vault: UnlockedVault) -> UnlockedVault {
    unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap()
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn times_recorded(conn: &Connection, version: i64) -> i64 {
    count(
        conn,
        &format!("SELECT COUNT(*) FROM schema_migrations WHERE version = {version}"),
    )
}

fn link(kind: EntityKind, entity_id: u64) -> DocumentLink {
    DocumentLink { kind, entity_id }
}

fn invented_address(fill: char) -> BlobAddress {
    BlobAddress::parse(&fill.to_string().repeat(64)).unwrap()
}

fn document(
    id: u64,
    blob_address: &BlobAddress,
    added_at: Date,
    links: &[DocumentLink],
) -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(id),
        file: DocumentFile {
            blob_address: blob_address.clone(),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: format!("invented-{id}.pdf"),
            viewable_kind: None,
        },
        added_at,
        links: links.to_vec(),
        note: None,
    })
}

fn with_links(document: &Document, links: &[DocumentLink]) -> Document {
    let mut parts = document.clone().into_parts();
    parts.links = links.to_vec();
    Document::restore(parts)
}

/// Raw SQL in the pre-0010 columns: the repository writes columns a schema this old lacks.
fn store(vault: &UnlockedVault, documents: &[Document]) {
    let conn = vault.connection();
    for document in documents {
        let id = document.id().raw() as i64;
        conn.execute(
            "INSERT INTO documents_document \
             (id, blob_address, size, mime, original_name, added_at, viewable_kind) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                id,
                document.blob_address().as_str(),
                document.size() as i64,
                document.mime(),
                document.original_name(),
                document.added_at().to_string(),
            ],
        )
        .unwrap();
        for link in document.links() {
            conn.execute(
                "INSERT INTO documents_link (document_id, entity_kind, entity_id) \
                 VALUES (?1, ?2, ?3)",
                params![id, link.kind.as_text(), link.entity_id as i64],
            )
            .unwrap();
        }
    }
}

fn stored(vault: &UnlockedVault) -> Vec<Document> {
    SqliteDocumentRepository::new(vault.connection())
        .list_matching(&DocumentFilter::default())
        .unwrap()
}

fn assert_merged_schema(conn: &Connection) {
    assert_eq!(times_recorded(conn, MERGE_VERSION), 1);
    let mut indexes = conn
        .prepare("SELECT name, \"unique\" FROM pragma_index_list('documents_document')")
        .unwrap();
    let indexes: Vec<(String, bool)> = indexes
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(indexes, [("documents_one_document_per_blob".into(), true)]);
    assert_eq!(
        count(
            conn,
            "SELECT COUNT(*) FROM pragma_index_info('documents_one_document_per_blob') \
             WHERE name = 'blob_address'"
        ),
        1
    );
    assert_eq!(
        count(
            conn,
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'documents_merge'"
        ),
        0
    );
    assert_eq!(
        count(
            conn,
            "SELECT COUNT(*) FROM documents_link \
             WHERE document_id NOT IN (SELECT id FROM documents_document)"
        ),
        0
    );
}

struct Copies {
    before: Vec<Document>,
    merged: Vec<Document>,
}

/// Three groups of copies between documents that have none. `real` is the address of the first
/// group.
fn copies(real: &BlobAddress) -> Copies {
    let property = link(EntityKind::Property, 1);
    let unit = link(EntityKind::Unit, 1);
    let lease = link(EntityKind::Lease, 3);
    let tenant = link(EntityKind::Tenant, 2);
    let other_tenant = link(EntityKind::Tenant, 1);

    let late_lowest_id = document(1, real, LATE, &[tenant, unit]);
    let alone = document(2, &invented_address('a'), LATE, &[tenant, lease]);
    let same_day_higher_id = document(5, real, EARLY, &[unit, lease, tenant]);
    let oldest = document(4, real, EARLY, &[lease, property]);
    let late_other = document(6, real, LATE, &[other_tenant, property]);

    let unlinked_oldest = document(8, &invented_address('b'), EARLY, &[]);
    let linked_newer = document(3, &invented_address('b'), LATE, &[unit]);
    let linked_newest = document(9, &invented_address('b'), LATE, &[unit, tenant]);

    let never_linked = document(10, &invented_address('c'), EARLY, &[]);
    let never_linked_copy = document(11, &invented_address('c'), EARLY, &[]);
    let alone_unlinked = document(12, &invented_address('d'), EARLY, &[]);

    Copies {
        merged: vec![
            alone.clone(),
            with_links(&oldest, &[lease, property, other_tenant, tenant, unit]),
            with_links(&unlinked_oldest, &[tenant, unit]),
            never_linked.clone(),
            alone_unlinked.clone(),
        ],
        before: vec![
            late_lowest_id,
            alone,
            same_day_higher_id,
            oldest,
            late_other,
            unlinked_oldest,
            linked_newer,
            linked_newest,
            never_linked,
            never_linked_copy,
            alone_unlinked,
        ],
    }
}

#[test]
fn inv_d13_copies_merge_into_the_oldest_document_with_every_link_once() {
    let profile = TempDir::new().unwrap();
    let mut old = vault_at_0009(&profile);
    let content = b"invented scan";
    let real = old.store_parts().1.put(content).unwrap();
    let Copies { before, merged } = copies(&real);
    store(&old, &before);
    assert_eq!(
        count(old.connection(), "SELECT COUNT(*) FROM documents_document"),
        before.len() as i64
    );

    let mut vault = upgraded(old);
    assert_eq!(stored(&vault), merged);
    assert_merged_schema(vault.connection());
    let kept = SqliteDocumentRepository::new(vault.connection())
        .find_by_address(&real)
        .unwrap();
    assert_eq!(kept, Some(DocumentId::from_raw(4)));
    assert_eq!(vault.store_parts().1.read(&real).unwrap(), content);

    let vault = upgraded(vault);
    assert_eq!(stored(&vault), merged);
    assert_merged_schema(vault.connection());
}

#[test]
fn a_vault_without_copies_keeps_its_documents_unchanged() {
    let profile = TempDir::new().unwrap();
    let old = vault_at_0009(&profile);
    let documents = [
        document(
            1,
            &invented_address('a'),
            LATE,
            &[link(EntityKind::Unit, 4), link(EntityKind::Lease, 2)],
        ),
        document(2, &invented_address('b'), EARLY, &[]),
    ];
    store(&old, &documents);

    let vault = upgraded(old);
    assert_eq!(stored(&vault), documents);
    assert_merged_schema(vault.connection());
}

#[test]
fn a_vault_without_documents_and_a_new_vault_get_the_unique_address() {
    let profile = TempDir::new().unwrap();
    let vault = upgraded(vault_at_0009(&profile));
    assert_eq!(stored(&vault), []);
    assert_merged_schema(vault.connection());

    let profile = TempDir::new().unwrap();
    let vault = upgraded(new_vault(&profile, migrations()));
    assert_eq!(stored(&vault), []);
    assert_merged_schema(vault.connection());
}

#[test]
fn an_older_export_with_copies_is_merged_when_the_import_is_unlocked() {
    let source_profile = TempDir::new().unwrap();
    let source = vault_at_0009(&source_profile);
    let Copies { before, merged } = copies(&invented_address('e'));
    store(&source, &before);
    let out = TempDir::new().unwrap();
    let file = out.path().join("rentbook.export");
    let addresses: Vec<BlobAddress> = before
        .into_iter()
        .map(|document| document.into_parts().file.blob_address)
        .collect();
    let outcome = source.export_to(&file, CREATED_AT, &addresses).unwrap();
    assert_eq!(
        outcome.left_out,
        ['e', 'a', 'b', 'c', 'd'].map(invented_address)
    );

    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &file, PASSWORD, migrations()).unwrap();
    let imported = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();
    assert_eq!(stored(&imported), merged);
    assert_merged_schema(imported.connection());
}
