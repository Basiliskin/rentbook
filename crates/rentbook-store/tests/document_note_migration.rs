use rentbook_core::documents::application::{DocumentFilter, DocumentRepository};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind,
};
use rentbook_core::shared::{Currency, DocumentId};
use rentbook_store::{migrations, SqliteDocumentRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, unlock_with_password_with,
    Argon2Params, Migration, UnlockedVault, VaultError,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const BEFORE_NOTE_MIGRATION: usize = 9;
const NOTE_VERSION: i64 = 11;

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

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn times_recorded(conn: &Connection, version: i64) -> i64 {
    count(
        conn,
        &format!("SELECT COUNT(*) FROM schema_migrations WHERE version = {version}"),
    )
}

fn invented_address(fill: char) -> BlobAddress {
    BlobAddress::parse(&fill.to_string().repeat(64)).unwrap()
}

fn document(id: u64, fill: char, links: &[DocumentLink], note: Option<&str>) -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(id),
        file: DocumentFile {
            blob_address: invented_address(fill),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: format!("invented-{id}.pdf"),
            viewable_kind: None,
        },
        added_at: date!(2026 - 06 - 01),
        links: links.to_vec(),
        note: note.map(str::to_owned),
    })
}

fn insert_raw(conn: &Connection, document: &Document) {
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
            "INSERT INTO documents_link (document_id, entity_kind, entity_id) VALUES (?1, ?2, ?3)",
            params![id, link.kind.as_text(), link.entity_id as i64],
        )
        .unwrap();
    }
}

fn stored(vault: &UnlockedVault) -> Vec<Document> {
    SqliteDocumentRepository::new(vault.connection())
        .list_matching(&DocumentFilter::default())
        .unwrap()
}

#[test]
fn inv_d19_an_old_vault_upgrades_with_every_note_none() {
    let profile = TempDir::new().unwrap();
    let old = new_vault(&profile, &migrations()[..BEFORE_NOTE_MIGRATION]);
    assert_eq!(times_recorded(old.connection(), NOTE_VERSION - 1), 1);
    assert_eq!(times_recorded(old.connection(), NOTE_VERSION), 0);
    let lease = DocumentLink {
        kind: EntityKind::Lease,
        entity_id: 2,
    };
    let documents = [
        document(1, 'a', &[lease], None),
        document(2, 'b', &[], None),
    ];
    for document in &documents {
        insert_raw(old.connection(), document);
    }

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();

    assert_eq!(times_recorded(vault.connection(), NOTE_VERSION), 1);
    let upgraded = stored(&vault);
    assert_eq!(upgraded, documents);
    assert!(upgraded.iter().all(|document| document.note().is_none()));
    let repo = SqliteDocumentRepository::new(vault.connection());
    for document in &documents {
        assert_eq!(repo.get(document.id()).unwrap().unwrap().note(), None);
    }
}

#[test]
fn inv_d19_a_note_is_saved_changed_and_cleared() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let mut repo = SqliteDocumentRepository::new(vault.connection());
    let id = DocumentId::from_raw(1);

    repo.save(&document(1, 'a', &[], Some("invented note")))
        .unwrap();
    assert_eq!(repo.get(id).unwrap().unwrap().note(), Some("invented note"));

    repo.save(&document(1, 'a', &[], Some("invented second note")))
        .unwrap();
    assert_eq!(
        repo.get(id).unwrap().unwrap().note(),
        Some("invented second note")
    );
    assert_eq!(stored(&vault)[0].note(), Some("invented second note"));

    let mut repo = SqliteDocumentRepository::new(vault.connection());
    repo.save(&document(1, 'a', &[], None)).unwrap();
    assert_eq!(repo.get(id).unwrap().unwrap().note(), None);
    assert_eq!(stored(&vault)[0].note(), None);
}

#[test]
fn inv_d19_an_export_with_notes_is_refused_by_an_older_schema() {
    let source_profile = TempDir::new().unwrap();
    let source = new_vault(&source_profile, migrations());
    SqliteDocumentRepository::new(source.connection())
        .save(&document(1, 'a', &[], Some("invented note")))
        .unwrap();
    let out = TempDir::new().unwrap();
    let file = out.path().join("rentbook.export");
    let outcome = source
        .export_to(&file, CREATED_AT, &[invented_address('a')])
        .unwrap();
    assert_eq!(outcome.left_out, [invented_address('a')]);
    let target = out.path().join("restored");

    let refused = import_with_password_with(
        &target,
        &file,
        PASSWORD,
        &migrations()[..BEFORE_NOTE_MIGRATION],
    );

    assert!(matches!(
        refused,
        Err(VaultError::SchemaTooNew {
            found,
            supported: 10
        }) if found >= NOTE_VERSION
    ));
    assert!(!target.join("rentbook.db").exists());
}
