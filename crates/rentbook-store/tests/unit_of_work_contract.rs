use rentbook_core::application::contract::UnitOfWorkHarness;
use rentbook_core::application::{AppError, EventHandler, UnitOfWorkTransaction};
use rentbook_core::billing::application::{LeaseLedgerRepository, LeaseTrackingRepository};
use rentbook_core::billing::domain::{LeaseLedger, LeaseTracking};
use rentbook_core::leasing::application::{LeaseRepository, TenantRepository};
use rentbook_core::leasing::domain::{Lease, NewLease, Tenant};
use rentbook_core::properties::application::PropertyRepository;
use rentbook_core::properties::domain::Property;
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use rentbook_store::{
    migrations, SqliteLeaseLedgerRepository, SqliteLeaseRepository, SqliteLeaseTrackingRepository,
    SqlitePropertyRepository, SqliteTenantRepository, SqliteUnitOfWork,
};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, UnlockedVault,
};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "correct horse battery staple";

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

/// Field order matters: the vault's connection closes before its directory is deleted.
struct SqliteHarness {
    vault: UnlockedVault,
    _dir: TempDir,
}

impl UnitOfWorkHarness for SqliteHarness {
    fn empty() -> Self {
        let (dir, vault) = open_vault();
        Self { vault, _dir: dir }
    }

    fn run<T, E, C>(&mut self, command: C, handlers: &[&EventHandler<'_, E>]) -> Result<T, AppError>
    where
        C: FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<E>), AppError>,
    {
        let installation = self.vault.installation_currency();
        SqliteUnitOfWork::new(self.vault.connection_mut(), installation).run(command, handlers)
    }

    fn committed_leases(&self) -> Vec<Lease> {
        let repo = SqliteLeaseRepository::new(self.vault.connection(), ils());
        LeaseRepository::all(&repo).unwrap()
    }

    fn committed_ledgers(&self) -> Vec<LeaseLedger> {
        let repo = SqliteLeaseLedgerRepository::new(self.vault.connection(), ils());
        LeaseLedgerRepository::all(&repo).unwrap()
    }

    fn committed_tracking(&self) -> Vec<(LeaseId, LeaseTracking)> {
        let repo = SqliteLeaseTrackingRepository::new(self.vault.connection(), ils());
        let ids: Vec<i64> = self
            .vault
            .connection()
            .prepare("SELECT lease_id FROM billing_lease_tracking ORDER BY lease_id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        ids.into_iter()
            .map(|raw| {
                let lease_id = LeaseId::from_raw(raw as u64);
                (lease_id, repo.get(lease_id).unwrap().unwrap())
            })
            .collect()
    }

    fn committed_properties(&self) -> Vec<Property> {
        PropertyRepository::all(&SqlitePropertyRepository::new(self.vault.connection())).unwrap()
    }

    fn committed_tenants(&self) -> Vec<Tenant> {
        TenantRepository::all(&SqliteTenantRepository::new(self.vault.connection())).unwrap()
    }
}

rentbook_core::unit_of_work_contract!(SqliteHarness);

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

#[test]
fn lease_and_ledger_written_in_one_run_survive_lock_and_password_unlock() {
    let (_dir, mut vault) = open_vault();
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

    let locked = vault.lock();
    let vault = unlock_with_password_with(locked.dir(), PASSWORD, migrations()).unwrap();

    let leases = SqliteLeaseRepository::new(vault.connection(), ils());
    let ledgers = SqliteLeaseLedgerRepository::new(vault.connection(), ils());
    assert_eq!(LeaseRepository::get(&leases, lease_id), Ok(Some(lease)));
    assert_eq!(
        LeaseLedgerRepository::get(&ledgers, lease_id),
        Ok(Some(ledger))
    );
}
