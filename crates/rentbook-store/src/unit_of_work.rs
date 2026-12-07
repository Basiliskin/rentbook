use rentbook_core::application::{AppError, EventHandler, UnitOfWorkTransaction};
use rentbook_core::billing::application::{LeaseLedgerRepository, LedgerRepositoryError};
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::leasing::application::{LeaseRepository, LeaseRepositoryError};
use rentbook_core::leasing::domain::Lease;
use rentbook_core::shared::{Currency, LeaseId, UnitId};
use rusqlite::Connection;

use crate::{SqliteLeaseLedgerRepository, SqliteLeaseRepository};

/// Runs one command and its event handlers inside a single SQLite transaction on a borrowed
/// vault connection: everything commits together, or the transaction is dropped and rolls back.
pub struct SqliteUnitOfWork<'c> {
    conn: &'c mut Connection,
    installation: Currency,
}

impl<'c> SqliteUnitOfWork<'c> {
    pub fn new(conn: &'c mut Connection, installation: Currency) -> Self {
        Self { conn, installation }
    }

    pub fn run<T, E, C>(
        &mut self,
        command: C,
        handlers: &[&EventHandler<'_, E>],
    ) -> Result<T, AppError>
    where
        C: FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<E>), AppError>,
    {
        let tx = self.conn.transaction().map_err(storage_fault)?;
        let value = {
            let mut views = SqliteTransaction {
                leases: SqliteLeaseRepository::new(&tx, self.installation),
                ledgers: SqliteLeaseLedgerRepository::new(&tx, self.installation),
            };
            let (value, events) = command(&mut views)?;
            for event in &events {
                for handler in handlers {
                    handler(event, &mut views)?;
                }
            }
            value
        };
        tx.commit().map_err(storage_fault)?;
        Ok(value)
    }
}

fn storage_fault(error: rusqlite::Error) -> AppError {
    AppError::Storage(error.to_string())
}

struct SqliteTransaction<'t> {
    leases: SqliteLeaseRepository<'t>,
    ledgers: SqliteLeaseLedgerRepository<'t>,
}

impl UnitOfWorkTransaction for SqliteTransaction<'_> {
    fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository) {
        (&mut self.leases, &mut self.ledgers)
    }
}

impl LeaseRepository for SqliteTransaction<'_> {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        LeaseRepository::get(&self.leases, id)
    }

    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        self.leases.insert(lease)
    }

    fn save(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        LeaseRepository::save(&mut self.leases, lease)
    }

    fn remove(&mut self, id: LeaseId) -> Result<(), LeaseRepositoryError> {
        self.leases.remove(id)
    }

    fn leases_on_unit(&self, unit_id: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError> {
        self.leases.leases_on_unit(unit_id)
    }

    fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError> {
        LeaseRepository::all(&self.leases)
    }
}

impl LeaseLedgerRepository for SqliteTransaction<'_> {
    fn get(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError> {
        LeaseLedgerRepository::get(&self.ledgers, lease_id)
    }

    fn save(&mut self, ledger: LeaseLedger) -> Result<(), LedgerRepositoryError> {
        LeaseLedgerRepository::save(&mut self.ledgers, ledger)
    }

    fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError> {
        LeaseLedgerRepository::all(&self.ledgers)
    }
}
