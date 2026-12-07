use std::collections::BTreeMap;

use crate::billing::application::{LeaseLedgerRepository, LedgerRepositoryError};
use crate::billing::domain::LeaseLedger;
use crate::leasing::application::{LeaseRepository, LeaseRepositoryError};
use crate::leasing::domain::Lease;
use crate::shared::{LeaseId, UnitId};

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
pub trait UnitOfWorkTransaction: LeaseRepository + LeaseLedgerRepository {
    fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository);
}

/// Holds the committed Lease and LeaseLedger stores. Each `run` stages changes on clones and
/// swaps them in only when the command and every handler succeed, so it maps onto one database
/// transaction later.
#[derive(Debug, Default)]
pub struct InMemoryUnitOfWork {
    leases: BTreeMap<LeaseId, Lease>,
    ledgers: BTreeMap<LeaseId, LeaseLedger>,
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
        };
        let (value, events) = command(&mut transaction)?;
        for event in &events {
            for handler in handlers {
                handler(event, &mut transaction)?;
            }
        }
        let lease_changes = transaction.leases.changes;
        let ledger_changes = transaction.ledgers.changes;
        apply(&mut self.leases, lease_changes);
        apply(&mut self.ledgers, ledger_changes);
        Ok(value)
    }

    pub fn lease(&self, id: LeaseId) -> Option<&Lease> {
        self.leases.get(&id)
    }

    pub fn ledger(&self, lease_id: LeaseId) -> Option<&LeaseLedger> {
        self.ledgers.get(&lease_id)
    }
}

fn apply<V>(committed: &mut BTreeMap<LeaseId, V>, changes: BTreeMap<LeaseId, Option<V>>) {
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
    leases: Stage<'a, Lease>,
    ledgers: Stage<'a, LeaseLedger>,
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
}

impl LeaseRepository for Transaction<'_> {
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

/// `None` in `changes` is a staged removal.
struct Stage<'a, V> {
    committed: &'a BTreeMap<LeaseId, V>,
    changes: BTreeMap<LeaseId, Option<V>>,
}

impl<'a, V: Clone> Stage<'a, V> {
    fn over(committed: &'a BTreeMap<LeaseId, V>) -> Self {
        Self {
            committed,
            changes: BTreeMap::new(),
        }
    }

    fn get(&self, id: LeaseId) -> Option<V> {
        match self.changes.get(&id) {
            Some(change) => change.clone(),
            None => self.committed.get(&id).cloned(),
        }
    }

    fn put(&mut self, id: LeaseId, value: V) {
        self.changes.insert(id, Some(value));
    }

    fn values(&self) -> Vec<V> {
        let mut merged: BTreeMap<LeaseId, &V> =
            self.committed.iter().map(|(id, v)| (*id, v)).collect();
        for (id, change) in &self.changes {
            match change {
                Some(value) => merged.insert(*id, value),
                None => merged.remove(id),
            };
        }
        merged.into_values().cloned().collect()
    }
}

impl LeaseRepository for Stage<'_, Lease> {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        Ok(Stage::get(self, id))
    }

    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        if Stage::get(self, lease.id()).is_some() {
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
}

impl LeaseLedgerRepository for Stage<'_, LeaseLedger> {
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
    }

    mod in_memory_contract {
        crate::unit_of_work_contract!(crate::application::InMemoryUnitOfWork);
    }
}
