use std::fs;
use std::path::PathBuf;

use rentbook_core::billing::application::LeaseLedgerRepository;
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::documents::application::{DocumentFilter, DocumentRepository};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind, ViewableKind,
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
    SqlitePropertyRepository, SqliteTenantRepository, SqliteUnitOfWork,
};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, import_with_recovery_words_with,
    unlock_with_password_with, unlock_with_recovery_words_with, Argon2Params, UnlockedVault,
    VaultError,
};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-password-for-tests";
const NEW_PASSWORD: &str = "invented-new-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const PDF: &[u8] = b"%PDF-1.7\n% invented lease for 17 Maple Court\n%%EOF\n";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n invented photo of the meter";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

/// Field order matters: the vault's connection closes before its directory is deleted.
struct Source {
    vault: UnlockedVault,
    profile: TempDir,
    words: String,
}

impl Source {
    fn set_up() -> Self {
        let profile = TempDir::new().unwrap();
        let pending = begin_setup(
            profile.path(),
            ils(),
            PASSWORD,
            Argon2Params::insecure_for_tests(),
        )
        .unwrap();
        let words = pending.recovery_words().join(" ");
        let vault = confirm_setup_with(&pending, &words, migrations()).unwrap();
        Self {
            vault,
            profile,
            words,
        }
    }
}

struct Seeded {
    property: Property,
    tenant: Tenant,
    lease_id: LeaseId,
    lease: Lease,
    ledger: LeaseLedger,
    documents: Vec<Document>,
}

impl Seeded {
    fn addresses(&self) -> Vec<BlobAddress> {
        self.documents.iter().map(address_of).collect()
    }
}

fn address_of(document: &Document) -> BlobAddress {
    document.clone().into_parts().file.blob_address
}

fn property() -> Property {
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(1),
        address: PropertyAddressParts {
            street: "Maple Court".into(),
            house_number: Some("17".into()),
            city: "Exampleville".into(),
            postal_code: None,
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
    let details = TenantDetails {
        display_name: "Invented Tenant".into(),
        ..TenantDetails::default()
    };
    Tenant::new(TenantId::from_raw(100), details).unwrap()
}

/// A lease PDF linked to every kind of record and a photo linked to one.
fn store_documents(vault: &mut UnlockedVault) -> Vec<Document> {
    let link = |kind, entity_id| DocumentLink { kind, entity_id };
    let every_kind = vec![
        link(EntityKind::Property, 1),
        link(EntityKind::Unit, 10),
        link(EntityKind::Lease, 1),
        link(EntityKind::Tenant, 100),
    ];
    let photo_links = vec![link(EntityKind::Unit, 10)];
    let files = [
        (
            PDF,
            "lease.pdf",
            ViewableKind::Pdf,
            every_kind,
            Some("invented note: signed copy"),
        ),
        (PNG, "meter.png", ViewableKind::Png, photo_links, None),
    ];
    files
        .into_iter()
        .zip(1..)
        .map(|((content, name, kind, links, note), id)| {
            let document = Document::restore(DocumentParts {
                id: DocumentId::from_raw(id),
                file: DocumentFile {
                    blob_address: vault.store_parts().1.put(content).unwrap(),
                    size: content.len() as u64,
                    mime: kind.mime().into(),
                    original_name: name.into(),
                    viewable_kind: Some(kind),
                },
                added_at: day(2026, Month::April, 2),
                links,
                note: note.map(str::to_owned),
            });
            SqliteDocumentRepository::new(vault.connection())
                .save(&document)
                .unwrap();
            document
        })
        .collect()
}

fn seed(vault: &mut UnlockedVault) -> Seeded {
    PropertyRepository::insert(
        &mut SqlitePropertyRepository::new(vault.connection_mut()),
        property(),
    )
    .unwrap();
    TenantRepository::insert(
        &mut SqliteTenantRepository::new(vault.connection_mut()),
        tenant(),
    )
    .unwrap();
    let lease_id = LeaseId::from_raw(1);
    let lease = Lease::draft(NewLease {
        id: lease_id,
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(day(2026, Month::March, 15), day(2027, Month::March, 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days: None,
    })
    .unwrap();
    let mut ledger = LeaseLedger::new(lease_id, ils());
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
            Some("Dana".into()),
        )
        .unwrap();
    assert!(!ledger.allocations().is_empty());

    let installation = vault.installation_currency();
    SqliteUnitOfWork::new(vault.connection_mut(), installation)
        .run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                leases.insert(lease.clone())?;
                ledgers.save(ledger.clone())?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    Seeded {
        property: property(),
        tenant: tenant(),
        lease_id,
        lease,
        ledger,
        documents: store_documents(vault),
    }
}

fn export(vault: &UnlockedVault, seeded: &Seeded, out: &TempDir) -> PathBuf {
    let file = out.path().join("rentbook.export");
    let outcome = vault
        .export_to(&file, CREATED_AT, &seeded.addresses())
        .unwrap();
    assert!(outcome.left_out.is_empty());
    file
}

fn assert_documents(vault: &UnlockedVault, seeded: &Seeded) {
    let repo = SqliteDocumentRepository::new(vault.connection());
    let documents = repo.list_matching(&DocumentFilter::default()).unwrap();
    assert_eq!(documents, seeded.documents);
    assert_eq!(documents[0].note(), Some("invented note: signed copy"));
}

fn assert_reproduces(vault: &mut UnlockedVault, seeded: &Seeded, currency: &Currency) {
    assert_eq!(&vault.installation_currency(), currency);
    let leases = SqliteLeaseRepository::new(vault.connection(), ils());
    let ledgers = SqliteLeaseLedgerRepository::new(vault.connection(), ils());
    assert_eq!(
        LeaseRepository::get(&leases, seeded.lease_id),
        Ok(Some(seeded.lease.clone()))
    );
    assert_eq!(
        LeaseLedgerRepository::get(&ledgers, seeded.lease_id),
        Ok(Some(seeded.ledger.clone()))
    );
    assert_eq!(LeaseRepository::all(&leases).unwrap().len(), 1);
    assert_eq!(LeaseLedgerRepository::all(&ledgers).unwrap().len(), 1);
    assert_eq!(
        SqlitePropertyRepository::new(vault.connection()).all(),
        Ok(vec![seeded.property.clone()])
    );
    assert_eq!(
        SqliteTenantRepository::new(vault.connection()).all(),
        Ok(vec![seeded.tenant.clone()])
    );
    assert_documents(vault, seeded);
    let (_, blobs) = vault.store_parts();
    for (address, content) in seeded.addresses().iter().zip([PDF, PNG]) {
        assert_eq!(blobs.read(address).unwrap(), content);
    }
}

#[test]
fn inv_s14_store_state_reproduced_after_import() {
    let out = TempDir::new().unwrap();
    let mut source = Source::set_up();
    let seeded = seed(&mut source.vault);
    let currency = source.vault.installation_currency();
    let file = export(&source.vault, &seeded, &out);
    source.vault.lock();
    drop(source.profile);

    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &file, PASSWORD, migrations()).unwrap();
    let mut imported = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();

    assert_reproduces(&mut imported, &seeded, &currency);
}

#[test]
fn inv_s14_store_state_reproduced_via_recovery_key_after_password_change() {
    let out = TempDir::new().unwrap();
    let mut source = Source::set_up();
    let seeded = seed(&mut source.vault);
    let currency = source.vault.installation_currency();
    let file = export(&source.vault, &seeded, &out);
    source
        .vault
        .change_password(PASSWORD, NEW_PASSWORD, Argon2Params::insecure_for_tests())
        .unwrap();
    let words = source.words.clone();
    source.vault.lock();
    drop(source.profile);

    let target = TempDir::new().unwrap();
    import_with_recovery_words_with(target.path(), &file, &words, migrations()).unwrap();

    let mut by_password = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();
    assert_reproduces(&mut by_password, &seeded, &currency);
    by_password.lock();

    let mut by_words =
        unlock_with_recovery_words_with(target.path(), &words, migrations()).unwrap();
    assert_reproduces(&mut by_words, &seeded, &currency);
    by_words.lock();

    assert!(matches!(
        unlock_with_password_with(target.path(), NEW_PASSWORD, migrations()),
        Err(VaultError::WrongPassword)
    ));
}

#[test]
fn inv_s22_a_left_out_document_keeps_its_entry_and_links_after_import() {
    let out = TempDir::new().unwrap();
    let mut source = Source::set_up();
    let seeded = seed(&mut source.vault);
    let addresses = seeded.addresses();
    let stored = source.profile.path().join("blobs");
    fs::remove_file(stored.join(addresses[0].as_str())).unwrap();
    let file = out.path().join("rentbook.export");

    let outcome = source
        .vault
        .export_to(&file, CREATED_AT, &addresses)
        .unwrap();

    assert_eq!(outcome.left_out, addresses[..1]);
    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &file, PASSWORD, migrations()).unwrap();
    let mut imported = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();
    assert_documents(&imported, &seeded);
    let (_, blobs) = imported.store_parts();
    assert!(matches!(
        blobs.read(&addresses[0]),
        Err(VaultError::BlobMissing)
    ));
    assert_eq!(blobs.read(&addresses[1]).unwrap(), PNG);
}
