use rentbook_core::documents::application::DocumentRepository;
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, EntityKind, ViewableKind,
};
use rentbook_core::leasing::application::TenantRepository;
use rentbook_core::leasing::domain::{Tenant, TenantDetails};
use rentbook_core::properties::application::PropertyRepository;
use rentbook_core::properties::domain::{Property, PropertyAddressParts, PropertyParts};
use rentbook_core::shared::{Currency, DocumentId, PropertyId, TenantId};
use rentbook_store::{
    migrations, SqliteDocumentRepository, SqlitePropertyRepository, SqliteTenantRepository,
};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, unlock_with_password_with,
    Argon2Params, UnlockedVault,
};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const BEFORE_DOCUMENTS_MIGRATION: usize = 6;
const DOCUMENTS_VERSION: i64 = 8;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn vault_at_0007(profile: &TempDir) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(
        &pending,
        &words,
        &migrations()[..BEFORE_DOCUMENTS_MIGRATION],
    )
    .unwrap()
}

fn invented_tenant() -> Tenant {
    let details = TenantDetails {
        display_name: "Invented Tenant".into(),
        ..TenantDetails::default()
    };
    Tenant::new(TenantId::from_raw(1), details).unwrap()
}

fn invented_property() -> Property {
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(4),
        address: PropertyAddressParts {
            street: "Invented St".into(),
            house_number: Some("12".into()),
            city: "Haifa".into(),
            postal_code: None,
            country: "IL".into(),
            needs_review: false,
            preserved_lines: Vec::new(),
        },
        units: Vec::new(),
    })
    .unwrap()
}

fn invented_document() -> Document {
    let mut parts = Document::attach(
        DocumentId::from_raw(1),
        DocumentFile {
            blob_address: BlobAddress::parse(&"9".repeat(64)).unwrap(),
            size: 4_096,
            mime: "application/pdf".into(),
            original_name: "invented-lease.pdf".into(),
            viewable_kind: Some(ViewableKind::Pdf),
        },
        date!(2026 - 07 - 01),
        DocumentLink {
            kind: EntityKind::Tenant,
            entity_id: 1,
        },
    )
    .unwrap()
    .into_parts();
    parts.links.push(DocumentLink {
        kind: EntityKind::Property,
        entity_id: 4,
    });
    Document::restore(parts)
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .unwrap()
        == 1
}

fn times_recorded(conn: &Connection, version: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
        [version],
        |row| row.get(0),
    )
    .unwrap()
}

fn upgraded(vault: UnlockedVault) -> UnlockedVault {
    unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap()
}

#[test]
fn a_0007_vault_gains_the_document_tables_and_keeps_its_records() {
    let profile = TempDir::new().unwrap();
    let mut old = vault_at_0007(&profile);
    TenantRepository::insert(
        &mut SqliteTenantRepository::new(old.connection_mut()),
        invented_tenant(),
    )
    .unwrap();
    PropertyRepository::insert(
        &mut SqlitePropertyRepository::new(old.connection_mut()),
        invented_property(),
    )
    .unwrap();
    assert!(!has_table(old.connection(), "documents_document"));
    assert_eq!(times_recorded(old.connection(), DOCUMENTS_VERSION), 0);

    let vault = upgraded(old);
    let conn = vault.connection();
    assert_eq!(times_recorded(conn, DOCUMENTS_VERSION), 1);
    assert!(has_table(conn, "documents_document"));
    assert!(has_table(conn, "documents_link"));
    assert_eq!(
        TenantRepository::get(&SqliteTenantRepository::new(conn), TenantId::from_raw(1)),
        Ok(Some(invented_tenant()))
    );
    assert_eq!(
        PropertyRepository::get(
            &SqlitePropertyRepository::new(conn),
            PropertyId::from_raw(4)
        ),
        Ok(Some(invented_property()))
    );

    let vault = upgraded(vault);
    assert_eq!(times_recorded(vault.connection(), DOCUMENTS_VERSION), 1);
}

#[test]
fn documents_of_an_upgraded_vault_survive_export_and_import() {
    let source_profile = TempDir::new().unwrap();
    let old = vault_at_0007(&source_profile);
    let source = upgraded(old);
    let document = invented_document();
    SqliteDocumentRepository::new(source.connection())
        .save(&document)
        .unwrap();

    let out = TempDir::new().unwrap();
    let file = out.path().join("rentbook.export");
    let address = document.clone().into_parts().file.blob_address;
    let outcome = source
        .export_to(&file, CREATED_AT, std::slice::from_ref(&address))
        .unwrap();
    assert_eq!(outcome.left_out, [address]);

    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &file, PASSWORD, migrations()).unwrap();
    let imported = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();

    let repo = SqliteDocumentRepository::new(imported.connection());
    assert_eq!(repo.get(document.id()), Ok(Some(document.clone())));
    assert_eq!(
        repo.list_for(EntityKind::Property, 4),
        Ok(vec![document.clone()])
    );
    assert_eq!(repo.list_for(EntityKind::Tenant, 1), Ok(vec![document]));
}
