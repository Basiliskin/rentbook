use std::path::PathBuf;

use rentbook_core::billing::application::LeaseLedgerRepository;
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::leasing::application::LeaseRepository;
use rentbook_core::leasing::domain::{Lease, NewLease};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use rentbook_store::{
    migrations, SqliteLeaseLedgerRepository, SqliteLeaseRepository, SqliteUnitOfWork,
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
    _profile: TempDir,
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
            _profile: profile,
            words,
        }
    }
}

struct Seeded {
    lease_id: LeaseId,
    lease: Lease,
    ledger: LeaseLedger,
}

fn seed(vault: &mut UnlockedVault) -> Seeded {
    let lease_id = LeaseId::from_raw(1);
    let lease = Lease::draft(NewLease {
        id: lease_id,
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(day(2026, Month::March, 15), day(2027, Month::March, 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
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
        lease_id,
        lease,
        ledger,
    }
}

fn export(vault: &UnlockedVault, out: &TempDir) -> PathBuf {
    let file = out.path().join("rentbook.export");
    vault.export_to(&file, CREATED_AT).unwrap();
    file
}

fn assert_reproduces(vault: &UnlockedVault, seeded: &Seeded, currency: &Currency) {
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
}

#[test]
fn inv_s14_store_state_reproduced_after_import() {
    let out = TempDir::new().unwrap();
    let mut source = Source::set_up();
    let seeded = seed(&mut source.vault);
    let currency = source.vault.installation_currency();
    let file = export(&source.vault, &out);
    source.vault.lock();
    drop(source._profile);

    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &file, PASSWORD, migrations()).unwrap();
    let imported = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();

    assert_reproduces(&imported, &seeded, &currency);
}

#[test]
fn inv_s14_store_state_reproduced_via_recovery_key_after_password_change() {
    let out = TempDir::new().unwrap();
    let mut source = Source::set_up();
    let seeded = seed(&mut source.vault);
    let currency = source.vault.installation_currency();
    let file = export(&source.vault, &out);
    source
        .vault
        .change_password(PASSWORD, NEW_PASSWORD, Argon2Params::insecure_for_tests())
        .unwrap();
    let words = source.words.clone();
    source.vault.lock();
    drop(source._profile);

    let target = TempDir::new().unwrap();
    import_with_recovery_words_with(target.path(), &file, &words, migrations()).unwrap();

    let by_password = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();
    assert_reproduces(&by_password, &seeded, &currency);
    by_password.lock();

    let by_words = unlock_with_recovery_words_with(target.path(), &words, migrations()).unwrap();
    assert_reproduces(&by_words, &seeded, &currency);
    by_words.lock();

    assert!(matches!(
        unlock_with_password_with(target.path(), NEW_PASSWORD, migrations()),
        Err(VaultError::WrongPassword)
    ));
}
