use std::fs;
use std::path::PathBuf;

use rentbook_core::billing::application::LeaseLedgerRepository;
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::documents::application::{DocumentFilter, DocumentRepository};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind,
};
use rentbook_core::leasing::application::{LeaseRepository, TenantRepository};
use rentbook_core::leasing::domain::{Lease, NewLease, Tenant, TenantDetails};
use rentbook_core::properties::application::PropertyRepository;
use rentbook_core::properties::domain::{
    Property, PropertyAddressParts, PropertyParts, UnitParts, UnitSpecs,
};
use rentbook_core::shared::{
    Currency, DateRange, DocumentId, LeaseId, Money, PropertyId, RentPeriod, TenantId, UnitId,
};
use rentbook_store::{
    migrations, SqliteDocumentRepository, SqliteLeaseLedgerRepository, SqliteLeaseRepository,
    SqlitePropertyRepository, SqliteTenantRepository,
};
use rentbook_vault::{
    import_with_password_with, import_with_recovery_words_with, unlock_with_password_with,
    unlock_with_recovery_words_with, UnlockedVault, VaultError,
};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-password-for-tests";
const WORDS: &str = "foot foil cook few noise ship endorse oyster other squirrel expand use solar scrap silver early cruise receive jacket multiply impact resemble open ritual";

/// Written by the version 1 exporter from an invented vault at schema 9, the last schema that
/// allowed two documents to share one stored file. Never regenerate it: it stands for the exports
/// people already have.
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/export_v1/invented-schema-9.rentbook")
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn property() -> Property {
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(1),
        address: PropertyAddressParts {
            street: "Maple Court".into(),
            house_number: Some("17".into()),
            city: "Exampleville".into(),
            postal_code: Some("0000000".into()),
            country: "IL".into(),
            needs_review: false,
            preserved_lines: Vec::new(),
        },
        units: vec![UnitParts {
            id: UnitId::from_raw(10),
            label: "Flat 4".into(),
            specs: UnitSpecs::default(),
        }],
    })
    .unwrap()
}

fn tenant() -> Tenant {
    Tenant::new(
        TenantId::from_raw(100),
        TenantDetails {
            display_name: "Example Tenant".into(),
            phone: None,
            email: Some("tenant@example.invalid".into()),
            notes: Some("Invented for tests".into()),
        },
    )
    .unwrap()
}

fn lease() -> Lease {
    Lease::draft(NewLease {
        id: LeaseId::from_raw(1),
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(day(2026, Month::March, 15), day(2027, Month::March, 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days: None,
    })
    .unwrap()
}

fn ledger() -> LeaseLedger {
    let mut ledger = LeaseLedger::new(LeaseId::from_raw(1), ils());
    ledger
        .post_rent_charge(
            RentPeriod::parse("2026-04").unwrap(),
            day(2026, Month::April, 1),
            shekels(450_000),
        )
        .unwrap();
    ledger
        .record_payment(
            day(2026, Month::April, 3),
            shekels(300_000),
            Some("invented transfer".into()),
        )
        .unwrap();
    ledger
}

fn document(id: u64, links: &[DocumentLink]) -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(id),
        file: DocumentFile {
            blob_address: BlobAddress::parse(&"a".repeat(64)).unwrap(),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: "invented-lease.pdf".into(),
            viewable_kind: None,
        },
        added_at: day(2026, Month::May, 14),
        links: links.to_vec(),
        note: None,
    })
}

fn lease_link() -> DocumentLink {
    DocumentLink {
        kind: EntityKind::Lease,
        entity_id: 1,
    }
}

fn tenant_link() -> DocumentLink {
    DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 100,
    }
}

fn assert_holds_the_invented_records(vault: &UnlockedVault) {
    let conn = vault.connection();
    assert_eq!(vault.installation_currency(), ils());
    assert_eq!(
        SqlitePropertyRepository::new(conn).all(),
        Ok(vec![property()])
    );
    assert_eq!(SqliteTenantRepository::new(conn).all(), Ok(vec![tenant()]));
    assert_eq!(
        SqliteLeaseRepository::new(conn, ils()).all(),
        Ok(vec![lease()])
    );
    assert_eq!(
        SqliteLeaseLedgerRepository::new(conn, ils()).all(),
        Ok(vec![ledger()])
    );
    let documents = SqliteDocumentRepository::new(conn)
        .list_matching(&DocumentFilter::default())
        .unwrap();
    assert_eq!(documents, [document(1, &[lease_link(), tenant_link()])]);
    assert!(documents.iter().all(|document| document.note().is_none()));
}

#[test]
fn the_fixture_is_a_version_1_export() {
    let bytes = fs::read(fixture()).unwrap();
    assert_eq!(&bytes[..4], b"RBSN");
    assert_eq!(&bytes[4..6], &1u16.to_le_bytes());
}

#[test]
fn the_fixture_predates_the_migration_that_merges_copies() {
    let target = TempDir::new().unwrap();
    let up_to_schema_8 = &migrations()[..7];
    assert!(matches!(
        import_with_password_with(target.path(), &fixture(), PASSWORD, up_to_schema_8),
        Err(VaultError::SchemaTooNew {
            found: 9,
            supported: 8
        })
    ));
}

#[test]
fn inv_s14_a_version_1_export_imports_by_password_and_migrates() {
    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &fixture(), PASSWORD, migrations()).unwrap();
    let vault = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();
    assert_holds_the_invented_records(&vault);
}

#[test]
fn inv_s14_a_version_1_export_imports_by_recovery_words_and_migrates() {
    let target = TempDir::new().unwrap();
    import_with_recovery_words_with(target.path(), &fixture(), WORDS, migrations()).unwrap();
    let vault = unlock_with_recovery_words_with(target.path(), WORDS, migrations()).unwrap();
    assert_holds_the_invented_records(&vault);
}
