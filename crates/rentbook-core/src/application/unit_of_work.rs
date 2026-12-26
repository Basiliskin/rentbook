use std::collections::{BTreeMap, BTreeSet};

use time::Date;

use crate::billing::application::{
    DepositAccountRepository, DepositAccountRepositoryError, LeaseLedgerRepository,
    LeaseTrackingRepository, LeaseTrackingRepositoryError, LedgerRepositoryError,
};
use crate::billing::domain::{DepositAccount, DepositEntryId, LeaseLedger, LeaseTracking};
use crate::documents::application::{DocumentFilter, DocumentRepository, DocumentRepositoryError};
use crate::documents::domain::{BlobAddress, Document, DocumentLink, EntityKind};
use crate::expenses::application::{
    ExpenseCategoryRepository, ExpenseCategoryRepositoryError, ExpenseRepository,
    ExpenseRepositoryError, VendorRepository, VendorRepositoryError,
};
use crate::expenses::domain::{
    seeded_expense_categories, CategoryName, Expense, ExpenseCategory, ExpenseCategoryParts,
    SeededCategoryKey, Vendor,
};
use crate::leasing::application::{
    LeaseRepository, LeaseRepositoryError, TenantRepository, TenantRepositoryError,
};
use crate::leasing::domain::{Lease, Tenant};
use crate::properties::application::{PropertyRepository, PropertyRepositoryError};
use crate::properties::domain::Property;
use crate::shared::{
    DocumentId, ExpenseCategoryId, ExpenseId, LeaseId, Money, PropertyId, TenantId, UnitId,
    VendorId,
};

use super::error::AppError;

pub type EventHandler<'h, E> =
    dyn Fn(&E, &mut dyn UnitOfWorkTransaction) -> Result<(), AppError> + 'h;

/// The staged repositories one command and its event handlers write through, whatever stores
/// them. Every unit of work exposes its own generic `run`, since a generic method would make this
/// trait unusable as `dyn`.
///
/// ```
/// use rentbook_core::application::{AppError, InMemoryUnitOfWork, UnitOfWorkTransaction};
///
/// fn count_leases(tx: &mut dyn UnitOfWorkTransaction) -> Result<usize, AppError> {
///     let (leases, _ledgers) = tx.parts();
///     Ok(leases.all()?.len())
/// }
///
/// let mut uow = InMemoryUnitOfWork::new();
/// let count = uow.run(|tx| Ok((count_leases(tx)?, Vec::<()>::new())), &[])?;
/// assert_eq!(count, 0);
/// # Ok::<(), AppError>(())
/// ```
pub trait UnitOfWorkTransaction:
    LeaseRepository + LeaseLedgerRepository + PropertyRepository + TenantRepository
{
    fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository);

    fn properties(&mut self) -> &mut dyn PropertyRepository;

    fn tenants(&mut self) -> &mut dyn TenantRepository;

    /// The lease store for writing beside the property and tenant stores for reading, so
    /// `draft_lease` can check a unit and tenants staged earlier in the same run.
    fn lease_drafting(
        &mut self,
    ) -> (
        &mut dyn LeaseRepository,
        &dyn PropertyRepository,
        &dyn TenantRepository,
    );

    /// The lease, ledger and tracking stores rent posting and payments change together.
    fn rent_posting(
        &mut self,
    ) -> (
        &mut dyn LeaseRepository,
        &mut dyn LeaseLedgerRepository,
        &mut dyn LeaseTrackingRepository,
    );

    /// The document store beside the stores that answer whether a linked record exists.
    fn documents(
        &mut self,
    ) -> (
        &mut dyn DocumentRepository,
        &dyn PropertyRepository,
        &dyn LeaseRepository,
        &dyn TenantRepository,
    );

    /// The expense store for writing beside the stores recording an expense checks, so a
    /// category, vendor, property or unit staged earlier in the same run counts (INV-E1, INV-E4).
    fn expenses(&mut self) -> ExpenseStores<'_>;

    /// The category store for writing, so a name is checked against every category in the run
    /// (INV-E6).
    fn expense_categories(&mut self) -> &mut dyn ExpenseCategoryRepository;

    /// The category store for writing beside the expense store for reading, so deleting a
    /// category checks every expense in the same run (INV-E5).
    fn expense_categories_and_expenses(
        &mut self,
    ) -> (&mut dyn ExpenseCategoryRepository, &dyn ExpenseRepository);

    /// The expense and vendor stores written together, so naming a vendor on an expense and
    /// deleting a vendor no expense names are checked in one run, beside the property store.
    fn expenses_and_vendors(
        &mut self,
    ) -> (
        &mut dyn ExpenseRepository,
        &mut dyn VendorRepository,
        &dyn PropertyRepository,
    );

    /// The document store beside every store a document link can name, for reading, so linking
    /// can check a record staged earlier in the same run.
    fn document_linking(&mut self) -> DocumentLinking<'_>;

    /// The deposit store for writing beside the lease store for reading, so recording a Hold can
    /// check the lease's agreed deposit and status.
    fn deposits(&mut self) -> (&mut dyn DepositAccountRepository, &dyn LeaseRepository);

    /// The deposit, ledger and tracking stores for writing beside the lease and document stores
    /// for reading, so a Deduction, its Deposit Transfer and its evidence change together
    /// (INV-B7, INV-B8).
    fn deposit_settlement(&mut self) -> DepositSettlement<'_>;
}

/// What [`UnitOfWorkTransaction::expenses`] lends out.
pub type ExpenseStores<'a> = (
    &'a mut dyn ExpenseRepository,
    &'a dyn ExpenseCategoryRepository,
    &'a dyn VendorRepository,
    &'a dyn PropertyRepository,
);

/// What [`UnitOfWorkTransaction::document_linking`] lends out.
pub type DocumentLinking<'a> = (
    &'a mut dyn DocumentRepository,
    &'a dyn PropertyRepository,
    &'a dyn LeaseRepository,
    &'a dyn TenantRepository,
    &'a dyn ExpenseRepository,
    &'a dyn VendorRepository,
);

/// What [`UnitOfWorkTransaction::deposit_settlement`] lends out.
pub type DepositSettlement<'a> = (
    &'a mut dyn DepositAccountRepository,
    &'a mut dyn LeaseLedgerRepository,
    &'a mut dyn LeaseTrackingRepository,
    &'a dyn LeaseRepository,
    &'a dyn DocumentRepository,
);

/// One Document proving one Deduction.
type EvidenceKey = (LeaseId, DepositEntryId, DocumentId);

/// Holds the committed stores. Each `run` stages changes on top of them and swaps them in only
/// when the command and every handler succeed, so it maps onto one database transaction.
#[derive(Debug, Default)]
pub struct InMemoryUnitOfWork {
    leases: BTreeMap<LeaseId, Lease>,
    ledgers: BTreeMap<LeaseId, LeaseLedger>,
    tracking: BTreeMap<LeaseId, LeaseTracking>,
    properties: BTreeMap<PropertyId, Property>,
    tenants: BTreeMap<TenantId, Tenant>,
    documents: BTreeMap<DocumentId, Document>,
    expenses: BTreeMap<ExpenseId, Expense>,
    vendors: BTreeMap<VendorId, Vendor>,
    expense_categories: SeededCategories,
    deposits: BTreeMap<LeaseId, DepositAccount>,
    deposit_evidence: BTreeMap<EvidenceKey, ()>,
}

/// The categories, starting with the ones a new vault is seeded with.
#[derive(Debug)]
struct SeededCategories(BTreeMap<ExpenseCategoryId, ExpenseCategory>);

impl Default for SeededCategories {
    fn default() -> Self {
        Self(
            seeded_expense_categories()
                .into_iter()
                .map(|category| (category.id(), category))
                .collect(),
        )
    }
}

impl InMemoryUnitOfWork {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn run<T, E, C>(
        &mut self,
        command: C,
        handlers: &[&EventHandler<'_, E>],
    ) -> Result<T, AppError>
    where
        C: FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<E>), AppError>,
    {
        let mut transaction = Transaction {
            leases: Stage::over(&self.leases),
            ledgers: Stage::over(&self.ledgers),
            tracking: Stage::over(&self.tracking),
            properties: Stage::over(&self.properties),
            tenants: Stage::over(&self.tenants),
            documents: Stage::over(&self.documents),
            expenses: Stage::over(&self.expenses),
            vendors: Stage::over(&self.vendors),
            expense_categories: Stage::over(&self.expense_categories.0),
            deposits: DepositStage {
                accounts: Stage::over(&self.deposits),
                evidence: Stage::over(&self.deposit_evidence),
            },
        };
        let (value, events) = command(&mut transaction)?;
        for event in &events {
            for handler in handlers {
                handler(event, &mut transaction)?;
            }
        }
        let leases = transaction.leases.changes;
        let ledgers = transaction.ledgers.changes;
        let tracking = transaction.tracking.changes;
        let properties = transaction.properties.changes;
        let tenants = transaction.tenants.changes;
        let documents = transaction.documents.changes;
        let expenses = transaction.expenses.changes;
        let vendors = transaction.vendors.changes;
        let expense_categories = transaction.expense_categories.changes;
        let deposits = transaction.deposits.accounts.changes;
        let deposit_evidence = transaction.deposits.evidence.changes;
        apply(&mut self.leases, leases);
        apply(&mut self.ledgers, ledgers);
        apply(&mut self.tracking, tracking);
        apply(&mut self.properties, properties);
        apply(&mut self.tenants, tenants);
        apply(&mut self.documents, documents);
        apply(&mut self.expenses, expenses);
        apply(&mut self.vendors, vendors);
        apply(&mut self.expense_categories.0, expense_categories);
        apply(&mut self.deposits, deposits);
        apply(&mut self.deposit_evidence, deposit_evidence);
        Ok(value)
    }

    pub fn lease(&self, id: LeaseId) -> Option<&Lease> {
        self.leases.get(&id)
    }

    pub fn ledger(&self, lease_id: LeaseId) -> Option<&LeaseLedger> {
        self.ledgers.get(&lease_id)
    }
}

fn apply<K: Ord, V>(committed: &mut BTreeMap<K, V>, changes: BTreeMap<K, Option<V>>) {
    for (id, change) in changes {
        match change {
            Some(value) => committed.insert(id, value),
            None => committed.remove(&id),
        };
    }
}

/// The staged view one command works on: reads fall through to the committed stores, writes and
/// removals stay here until commit.
pub struct Transaction<'a> {
    leases: Stage<'a, LeaseId, Lease>,
    ledgers: Stage<'a, LeaseId, LeaseLedger>,
    tracking: Stage<'a, LeaseId, LeaseTracking>,
    properties: Stage<'a, PropertyId, Property>,
    tenants: Stage<'a, TenantId, Tenant>,
    documents: Stage<'a, DocumentId, Document>,
    expenses: Stage<'a, ExpenseId, Expense>,
    vendors: Stage<'a, VendorId, Vendor>,
    expense_categories: Stage<'a, ExpenseCategoryId, ExpenseCategory>,
    deposits: DepositStage<'a>,
}

impl Transaction<'_> {
    pub fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository) {
        (&mut self.leases, &mut self.ledgers)
    }
}

impl UnitOfWorkTransaction for Transaction<'_> {
    fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository) {
        Transaction::parts(self)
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

impl LeaseRepository for Transaction<'_> {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        LeaseRepository::get(&self.leases, id)
    }

    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        LeaseRepository::insert(&mut self.leases, lease)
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

impl LeaseLedgerRepository for Transaction<'_> {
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

impl PropertyRepository for Transaction<'_> {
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

impl TenantRepository for Transaction<'_> {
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

/// `None` in `changes` is a staged removal.
struct Stage<'a, K, V> {
    committed: &'a BTreeMap<K, V>,
    changes: BTreeMap<K, Option<V>>,
}

impl<'a, K: Ord + Copy, V: Clone> Stage<'a, K, V> {
    fn over(committed: &'a BTreeMap<K, V>) -> Self {
        Self {
            committed,
            changes: BTreeMap::new(),
        }
    }

    fn get(&self, id: K) -> Option<V> {
        match self.changes.get(&id) {
            Some(change) => change.clone(),
            None => self.committed.get(&id).cloned(),
        }
    }

    fn contains(&self, id: K) -> bool {
        match self.changes.get(&id) {
            Some(change) => change.is_some(),
            None => self.committed.contains_key(&id),
        }
    }

    fn put(&mut self, id: K, value: V) {
        self.changes.insert(id, Some(value));
    }

    fn merged(&self) -> BTreeMap<K, &V> {
        let mut merged: BTreeMap<K, &V> = self.committed.iter().map(|(id, v)| (*id, v)).collect();
        for (id, change) in &self.changes {
            match change {
                Some(value) => merged.insert(*id, value),
                None => merged.remove(id),
            };
        }
        merged
    }

    fn values(&self) -> Vec<V> {
        self.merged().into_values().cloned().collect()
    }

    /// Counts staged removals too, so an id removed in this run is not handed out again.
    fn highest_key(&self) -> Option<K> {
        let committed = self.committed.keys().next_back().copied();
        let staged = self.changes.keys().next_back().copied();
        committed.max(staged)
    }
}

fn after(highest: Option<u64>) -> u64 {
    highest.map_or(1, |raw| raw + 1)
}

impl LeaseRepository for Stage<'_, LeaseId, Lease> {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        if self.contains(lease.id()) {
            return Err(LeaseRepositoryError::AlreadyExists(lease.id()));
        }
        self.put(lease.id(), lease);
        Ok(())
    }

    fn save(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        self.put(lease.id(), lease);
        Ok(())
    }

    fn remove(&mut self, id: LeaseId) -> Result<(), LeaseRepositoryError> {
        self.changes.insert(id, None);
        Ok(())
    }

    fn leases_on_unit(&self, unit_id: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Ok(self
            .values()
            .into_iter()
            .filter(|lease| lease.unit_id() == unit_id)
            .collect())
    }

    fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Ok(self.values())
    }

    fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError> {
        Ok(LeaseId::from_raw(after(
            self.highest_key().map(|id| id.raw()),
        )))
    }
}

impl LeaseLedgerRepository for Stage<'_, LeaseId, LeaseLedger> {
    fn get(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError> {
        Ok(Stage::get(self, lease_id))
    }

    fn save(&mut self, ledger: LeaseLedger) -> Result<(), LedgerRepositoryError> {
        self.put(ledger.lease_id(), ledger);
        Ok(())
    }

    fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError> {
        Ok(self.values())
    }
}

struct DepositStage<'a> {
    accounts: Stage<'a, LeaseId, DepositAccount>,
    evidence: Stage<'a, EvidenceKey, ()>,
}

impl DepositStage<'_> {
    fn evidence_keys(&self) -> impl Iterator<Item = EvidenceKey> + '_ {
        self.evidence.merged().into_keys()
    }
}

/// Refuses a save whose entries do not start with the ones already staged or committed, as the
/// SQLite store does, so the contract suite holds both to append-only saves.
impl DepositAccountRepository for DepositStage<'_> {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<DepositAccount>, DepositAccountRepositoryError> {
        Ok(self.accounts.get(lease_id))
    }

    fn save(&mut self, account: DepositAccount) -> Result<(), DepositAccountRepositoryError> {
        if let Some(stored) = self.accounts.get(account.lease_id()) {
            if stored.currency() != account.currency()
                || !account.entries().starts_with(stored.entries())
            {
                return Err(DepositAccountRepositoryError::Storage(
                    "deposit account differs from its stored history".into(),
                ));
            }
        }
        if !account.entries().is_empty() {
            self.accounts.put(account.lease_id(), account);
        }
        Ok(())
    }

    fn add_evidence(
        &mut self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
        documents: &[DocumentId],
    ) -> Result<(), DepositAccountRepositoryError> {
        for &document in documents {
            self.evidence.put((lease_id, deduction, document), ());
        }
        Ok(())
    }

    fn evidence_of(
        &self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
    ) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        Ok(self
            .evidence_keys()
            .filter(|(lease, entry, _)| (*lease, *entry) == (lease_id, deduction))
            .map(|(_, _, document)| document)
            .collect())
    }

    fn deductions_proved_by(
        &self,
        document: DocumentId,
    ) -> Result<Vec<(LeaseId, DepositEntryId)>, DepositAccountRepositoryError> {
        Ok(self
            .evidence_keys()
            .filter(|(_, _, proof)| *proof == document)
            .map(|(lease, entry, _)| (lease, entry))
            .collect())
    }

    fn live_evidence(&self) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        let live: BTreeSet<DocumentId> = self
            .evidence_keys()
            .filter(|(lease, entry, _)| {
                self.accounts
                    .get(*lease)
                    .is_some_and(|account| !account.is_reversed(*entry))
            })
            .map(|(_, _, document)| document)
            .collect();
        Ok(live.into_iter().collect())
    }

    fn remove_evidence(
        &mut self,
        document: DocumentId,
    ) -> Result<(), DepositAccountRepositoryError> {
        let gone: Vec<EvidenceKey> = self
            .evidence_keys()
            .filter(|(_, _, proof)| *proof == document)
            .collect();
        for key in gone {
            self.evidence.changes.insert(key, None);
        }
        Ok(())
    }
}

impl LeaseTrackingRepository for Stage<'_, LeaseId, LeaseTracking> {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError> {
        Ok(Stage::get(self, lease_id))
    }

    fn put(
        &mut self,
        lease_id: LeaseId,
        tracking: LeaseTracking,
    ) -> Result<(), LeaseTrackingRepositoryError> {
        Stage::put(self, lease_id, tracking);
        Ok(())
    }

    fn remove(&mut self, lease_id: LeaseId) -> Result<(), LeaseTrackingRepositoryError> {
        self.changes.insert(lease_id, None);
        Ok(())
    }

    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError> {
        Ok(self
            .merged()
            .into_iter()
            .filter(|(_, tracking)| **tracking == LeaseTracking::Held)
            .map(|(id, _)| id)
            .collect())
    }

    fn pending_opening_balances(
        &self,
    ) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError> {
        Ok(self
            .merged()
            .into_iter()
            .filter_map(|(id, tracking)| match *tracking {
                LeaseTracking::Pending {
                    tracking_start,
                    opening_balance,
                } => Some((id, tracking_start, opening_balance)),
                LeaseTracking::Held => None,
            })
            .collect())
    }
}

impl PropertyRepository for Stage<'_, PropertyId, Property> {
    fn get(&self, id: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn insert(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        if self.contains(property.id()) {
            return Err(PropertyRepositoryError::AlreadyExists(property.id()));
        }
        self.put(property.id(), property);
        Ok(())
    }

    fn save(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        if !self.contains(property.id()) {
            return Err(PropertyRepositoryError::NotFound(property.id()));
        }
        self.put(property.id(), property);
        Ok(())
    }

    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        Ok(self.values())
    }

    fn property_with_unit(
        &self,
        unit_id: UnitId,
    ) -> Result<Option<Property>, PropertyRepositoryError> {
        Ok(self
            .values()
            .into_iter()
            .find(|property| property.unit(unit_id).is_some()))
    }

    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        Ok(PropertyId::from_raw(after(
            self.highest_key().map(|id| id.raw()),
        )))
    }

    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        let highest = self
            .values()
            .iter()
            .flat_map(Property::units)
            .map(|unit| unit.id().raw())
            .max();
        Ok(UnitId::from_raw(after(highest)))
    }
}

impl TenantRepository for Stage<'_, TenantId, Tenant> {
    fn get(&self, id: TenantId) -> Result<Option<Tenant>, TenantRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn insert(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        if self.contains(tenant.id()) {
            return Err(TenantRepositoryError::AlreadyExists(tenant.id()));
        }
        self.put(tenant.id(), tenant);
        Ok(())
    }

    fn save(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        if !self.contains(tenant.id()) {
            return Err(TenantRepositoryError::NotFound(tenant.id()));
        }
        self.put(tenant.id(), tenant);
        Ok(())
    }

    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError> {
        Ok(self.values())
    }

    fn next_id(&self) -> Result<TenantId, TenantRepositoryError> {
        Ok(TenantId::from_raw(after(
            self.highest_key().map(|id| id.raw()),
        )))
    }
}

impl DocumentRepository for Stage<'_, DocumentId, Document> {
    fn next_id(&self) -> Result<DocumentId, DocumentRepositoryError> {
        Ok(DocumentId::from_raw(after(
            self.highest_key().map(|id| id.raw()),
        )))
    }

    fn get(&self, id: DocumentId) -> Result<Option<Document>, DocumentRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn save(&mut self, document: &Document) -> Result<(), DocumentRepositoryError> {
        let holder = self.find_by_address(document.blob_address())?;
        if holder.is_some_and(|id| id != document.id()) {
            return Err(DocumentRepositoryError::Storage(
                "another document already holds this blob address".into(),
            ));
        }
        self.put(document.id(), document.clone());
        Ok(())
    }

    fn delete(&mut self, id: DocumentId) -> Result<(), DocumentRepositoryError> {
        if !self.contains(id) {
            return Err(DocumentRepositoryError::NotFound(id));
        }
        self.changes.insert(id, None);
        Ok(())
    }

    fn list_for(
        &self,
        kind: EntityKind,
        entity_id: u64,
    ) -> Result<Vec<Document>, DocumentRepositoryError> {
        Ok(self
            .values()
            .into_iter()
            .filter(|document| document.is_linked_to(kind, entity_id))
            .collect())
    }

    fn list_matching(
        &self,
        filter: &DocumentFilter,
    ) -> Result<Vec<Document>, DocumentRepositoryError> {
        Ok(self
            .values()
            .into_iter()
            .filter(|document| filter.matches(document))
            .collect())
    }

    fn all_links(&self) -> Result<Vec<(DocumentId, DocumentLink)>, DocumentRepositoryError> {
        Ok(self
            .merged()
            .into_values()
            .flat_map(|document| document.links().iter().map(|link| (document.id(), *link)))
            .collect())
    }

    fn find_by_address(
        &self,
        address: &BlobAddress,
    ) -> Result<Option<DocumentId>, DocumentRepositoryError> {
        Ok(self
            .merged()
            .values()
            .find(|document| document.blob_address() == address)
            .map(|document| document.id()))
    }

    fn address_in_use(&self, address: &BlobAddress) -> Result<bool, DocumentRepositoryError> {
        Ok(self
            .merged()
            .values()
            .any(|document| document.blob_address() == address))
    }
}

impl ExpenseRepository for Stage<'_, ExpenseId, Expense> {
    fn next_id(&self) -> Result<ExpenseId, ExpenseRepositoryError> {
        Ok(ExpenseId::from_raw(after(
            self.highest_key().map(|id| id.raw()),
        )))
    }

    fn get(&self, id: ExpenseId) -> Result<Option<Expense>, ExpenseRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn save(&mut self, expense: &Expense) -> Result<(), ExpenseRepositoryError> {
        self.put(expense.id(), expense.clone());
        Ok(())
    }

    fn remove(&mut self, id: ExpenseId) -> Result<(), ExpenseRepositoryError> {
        self.changes.insert(id, None);
        Ok(())
    }

    fn list(&self) -> Result<Vec<Expense>, ExpenseRepositoryError> {
        Ok(self.values())
    }

    fn names_vendor(&self, vendor: VendorId) -> Result<bool, ExpenseRepositoryError> {
        Ok(self
            .merged()
            .values()
            .any(|expense| expense.vendor_id() == Some(vendor)))
    }

    fn names_category(&self, category: ExpenseCategoryId) -> Result<bool, ExpenseRepositoryError> {
        Ok(self
            .merged()
            .values()
            .any(|expense| expense.category() == category))
    }
}

impl ExpenseCategoryRepository for Stage<'_, ExpenseCategoryId, ExpenseCategory> {
    fn list(&self) -> Result<Vec<ExpenseCategory>, ExpenseCategoryRepositoryError> {
        Ok(self.values())
    }

    fn get(
        &self,
        id: ExpenseCategoryId,
    ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn find_by_key(
        &self,
        key: SeededCategoryKey,
    ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
        Ok(self
            .values()
            .into_iter()
            .find(|category| category.seed_key() == Some(key)))
    }

    fn insert(
        &mut self,
        name: &CategoryName,
    ) -> Result<ExpenseCategoryId, ExpenseCategoryRepositoryError> {
        let id = ExpenseCategoryId::from_raw(after(self.highest_key().map(|id| id.raw())));
        self.put(
            id,
            ExpenseCategory::restore(ExpenseCategoryParts {
                id,
                name: name.as_str().to_owned(),
                seed_key: None,
            }),
        );
        Ok(id)
    }

    fn rename(
        &mut self,
        id: ExpenseCategoryId,
        name: &CategoryName,
    ) -> Result<(), ExpenseCategoryRepositoryError> {
        if let Some(category) = Stage::get(self, id) {
            self.put(
                id,
                ExpenseCategory::restore(ExpenseCategoryParts {
                    id,
                    name: name.as_str().to_owned(),
                    seed_key: category.seed_key(),
                }),
            );
        }
        Ok(())
    }

    fn delete(&mut self, id: ExpenseCategoryId) -> Result<(), ExpenseCategoryRepositoryError> {
        self.changes.insert(id, None);
        Ok(())
    }
}

impl VendorRepository for Stage<'_, VendorId, Vendor> {
    fn next_id(&self) -> Result<VendorId, VendorRepositoryError> {
        Ok(VendorId::from_raw(after(
            self.highest_key().map(|id| id.raw()),
        )))
    }

    fn get(&self, id: VendorId) -> Result<Option<Vendor>, VendorRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn save(&mut self, vendor: &Vendor) -> Result<(), VendorRepositoryError> {
        self.put(vendor.id(), vendor.clone());
        Ok(())
    }

    fn remove(&mut self, id: VendorId) -> Result<(), VendorRepositoryError> {
        self.changes.insert(id, None);
        Ok(())
    }

    fn list(&self) -> Result<Vec<Vendor>, VendorRepositoryError> {
        Ok(self.values())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::contract::UnitOfWorkHarness;

    impl UnitOfWorkHarness for InMemoryUnitOfWork {
        fn empty() -> Self {
            Self::new()
        }

        fn run<T, E, C>(
            &mut self,
            command: C,
            handlers: &[&EventHandler<'_, E>],
        ) -> Result<T, AppError>
        where
            C: FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<E>), AppError>,
        {
            InMemoryUnitOfWork::run(self, command, handlers)
        }

        fn committed_leases(&self) -> Vec<Lease> {
            self.leases.values().cloned().collect()
        }

        fn committed_ledgers(&self) -> Vec<LeaseLedger> {
            self.ledgers.values().cloned().collect()
        }

        fn committed_tracking(&self) -> Vec<(LeaseId, LeaseTracking)> {
            self.tracking.iter().map(|(id, t)| (*id, *t)).collect()
        }

        fn committed_properties(&self) -> Vec<Property> {
            self.properties.values().cloned().collect()
        }

        fn committed_tenants(&self) -> Vec<Tenant> {
            self.tenants.values().cloned().collect()
        }
    }

    mod in_memory_contract {
        crate::unit_of_work_contract!(crate::application::InMemoryUnitOfWork);
    }
}
