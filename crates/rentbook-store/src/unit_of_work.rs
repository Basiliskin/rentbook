use rentbook_core::application::{
    AppError, DepositSettlement, DocumentLinking, EventHandler, ExpenseStores,
    UnitOfWorkTransaction,
};
use rentbook_core::billing::application::{
    DepositAccountRepository, LeaseLedgerRepository, LeaseTrackingRepository, LedgerRepositoryError,
};
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::documents::application::DocumentRepository;
use rentbook_core::expenses::application::{
    ExpenseCategoryRepository, ExpenseRepository, VendorRepository,
};
use rentbook_core::leasing::application::{
    LeaseRepository, LeaseRepositoryError, TenantRepository, TenantRepositoryError,
};
use rentbook_core::leasing::domain::{Lease, Tenant};
use rentbook_core::properties::application::{PropertyRepository, PropertyRepositoryError};
use rentbook_core::properties::domain::Property;
use rentbook_core::shared::{Currency, LeaseId, PropertyId, TenantId, UnitId};
use rusqlite::Connection;

use crate::{
    SqliteDepositAccountRepository, SqliteDocumentRepository, SqliteExpenseCategoryRepository,
    SqliteExpenseRepository, SqliteLeaseLedgerRepository, SqliteLeaseRepository,
    SqliteLeaseTrackingRepository, SqlitePropertyRepository, SqliteTenantRepository,
    SqliteVendorRepository,
};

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

    pub fn installation(&self) -> Currency {
        self.installation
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
                tracking: SqliteLeaseTrackingRepository::new(&tx, self.installation),
                properties: SqlitePropertyRepository::new(&tx),
                tenants: SqliteTenantRepository::new(&tx),
                documents: SqliteDocumentRepository::new(&tx),
                expenses: SqliteExpenseRepository::new(&tx, self.installation),
                vendors: SqliteVendorRepository::new(&tx),
                expense_categories: SqliteExpenseCategoryRepository::new(&tx),
                deposits: SqliteDepositAccountRepository::new(&tx, self.installation),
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
    tracking: SqliteLeaseTrackingRepository<'t>,
    properties: SqlitePropertyRepository<'t>,
    tenants: SqliteTenantRepository<'t>,
    documents: SqliteDocumentRepository<'t>,
    expenses: SqliteExpenseRepository<'t>,
    vendors: SqliteVendorRepository<'t>,
    expense_categories: SqliteExpenseCategoryRepository<'t>,
    deposits: SqliteDepositAccountRepository<'t>,
}

impl UnitOfWorkTransaction for SqliteTransaction<'_> {
    fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository) {
        (&mut self.leases, &mut self.ledgers)
    }

    fn properties(&mut self) -> &mut dyn PropertyRepository {
        &mut self.properties
    }

    fn tenants(&mut self) -> &mut dyn TenantRepository {
        &mut self.tenants
    }

    fn lease_drafting(
        &mut self,
    ) -> (
        &mut dyn LeaseRepository,
        &dyn PropertyRepository,
        &dyn TenantRepository,
    ) {
        (&mut self.leases, &self.properties, &self.tenants)
    }

    fn rent_posting(
        &mut self,
    ) -> (
        &mut dyn LeaseRepository,
        &mut dyn LeaseLedgerRepository,
        &mut dyn LeaseTrackingRepository,
    ) {
        (&mut self.leases, &mut self.ledgers, &mut self.tracking)
    }

    fn documents(
        &mut self,
    ) -> (
        &mut dyn DocumentRepository,
        &dyn PropertyRepository,
        &dyn LeaseRepository,
        &dyn TenantRepository,
    ) {
        (
            &mut self.documents,
            &self.properties,
            &self.leases,
            &self.tenants,
        )
    }

    fn expenses(&mut self) -> ExpenseStores<'_> {
        (
            &mut self.expenses,
            &self.expense_categories,
            &self.vendors,
            &self.properties,
        )
    }

    fn expense_categories(&mut self) -> &mut dyn ExpenseCategoryRepository {
        &mut self.expense_categories
    }

    fn expense_categories_and_expenses(
        &mut self,
    ) -> (&mut dyn ExpenseCategoryRepository, &dyn ExpenseRepository) {
        (&mut self.expense_categories, &self.expenses)
    }

    fn expenses_and_vendors(
        &mut self,
    ) -> (
        &mut dyn ExpenseRepository,
        &mut dyn VendorRepository,
        &dyn PropertyRepository,
    ) {
        (&mut self.expenses, &mut self.vendors, &self.properties)
    }

    fn document_linking(&mut self) -> DocumentLinking<'_> {
        (
            &mut self.documents,
            &self.properties,
            &self.leases,
            &self.tenants,
            &self.expenses,
            &self.vendors,
        )
    }

    fn deposits(&mut self) -> (&mut dyn DepositAccountRepository, &dyn LeaseRepository) {
        (&mut self.deposits, &self.leases)
    }

    fn deposit_settlement(&mut self) -> DepositSettlement<'_> {
        (
            &mut self.deposits,
            &mut self.ledgers,
            &mut self.tracking,
            &self.leases,
            &self.documents,
        )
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

    fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError> {
        LeaseRepository::next_id(&self.leases)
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

impl PropertyRepository for SqliteTransaction<'_> {
    fn get(&self, id: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        PropertyRepository::get(&self.properties, id)
    }

    fn insert(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        PropertyRepository::insert(&mut self.properties, property)
    }

    fn save(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        PropertyRepository::save(&mut self.properties, property)
    }

    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        PropertyRepository::all(&self.properties)
    }

    fn property_with_unit(
        &self,
        unit_id: UnitId,
    ) -> Result<Option<Property>, PropertyRepositoryError> {
        self.properties.property_with_unit(unit_id)
    }

    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        self.properties.next_property_id()
    }

    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        self.properties.next_unit_id()
    }
}

impl TenantRepository for SqliteTransaction<'_> {
    fn get(&self, id: TenantId) -> Result<Option<Tenant>, TenantRepositoryError> {
        TenantRepository::get(&self.tenants, id)
    }

    fn insert(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        TenantRepository::insert(&mut self.tenants, tenant)
    }

    fn save(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        TenantRepository::save(&mut self.tenants, tenant)
    }

    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError> {
        TenantRepository::all(&self.tenants)
    }

    fn next_id(&self) -> Result<TenantId, TenantRepositoryError> {
        TenantRepository::next_id(&self.tenants)
    }
}
