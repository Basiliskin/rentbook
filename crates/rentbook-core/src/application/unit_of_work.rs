use std::collections::BTreeMap;

use crate::billing::application::{LeaseLedgerRepository, LedgerRepositoryError};
use crate::billing::domain::LeaseLedger;
use crate::leasing::application::{LeaseRepository, LeaseRepositoryError};
use crate::leasing::domain::Lease;
use crate::shared::{LeaseId, UnitId};

use super::error::AppError;

pub type EventHandler<'h, E> = dyn Fn(&E, &mut Transaction<'_>) -> Result<(), AppError> + 'h;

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
        C: FnOnce(&mut Transaction<'_>) -> Result<(T, Vec<E>), AppError>,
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
    use crate::leasing::domain::{LeaseStatus, NewLease};
    use crate::shared::{Currency, DateRange, Money, RentPeriod, TenantId};
    use time::macros::date;

    struct Touched(LeaseId);

    const UNIT: u64 = 10;
    const OTHER_UNIT: u64 = 20;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn lease(id: u64, unit: u64) -> Lease {
        Lease::draft(NewLease {
            id: LeaseId::from_raw(id),
            unit_id: UnitId::from_raw(unit),
            tenant_ids: vec![TenantId::from_raw(100)],
            term: DateRange::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).unwrap(),
            rent: shekels(450_000),
            due_day: 1,
            deposit: shekels(900_000),
        })
        .unwrap()
    }

    fn ledger_with_rent(id: u64) -> LeaseLedger {
        let mut ledger = LeaseLedger::new(LeaseId::from_raw(id), ils());
        ledger
            .post_rent_charge(
                RentPeriod::parse("2026-04").unwrap(),
                date!(2026 - 04 - 01),
                shekels(450_000),
            )
            .unwrap();
        ledger
    }

    fn no_events() -> Vec<Touched> {
        Vec::new()
    }

    fn seeded(leases: Vec<Lease>, ledgers: Vec<LeaseLedger>) -> InMemoryUnitOfWork {
        let mut uow = InMemoryUnitOfWork::new();
        uow.run(
            |tx| {
                let (lease_repo, ledger_repo) = tx.parts();
                for lease in leases {
                    lease_repo.insert(lease)?;
                }
                for ledger in ledgers {
                    ledger_repo.save(ledger)?;
                }
                Ok(((), no_events()))
            },
            &[],
        )
        .unwrap();
        uow
    }

    fn id(raw: u64) -> LeaseId {
        LeaseId::from_raw(raw)
    }

    #[test]
    fn commit_stores_lease_and_ledger_written_through_parts() {
        let mut uow = InMemoryUnitOfWork::new();

        uow.run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                leases.insert(lease(1, UNIT))?;
                ledgers.save(ledger_with_rent(1))?;
                Ok(((), no_events()))
            },
            &[],
        )
        .unwrap();

        assert_eq!(uow.lease(id(1)), Some(&lease(1, UNIT)));
        assert_eq!(uow.ledger(id(1)), Some(&ledger_with_rent(1)));
    }

    #[test]
    fn failing_command_leaves_both_stores_unchanged_including_a_staged_remove() {
        let mut uow = seeded(vec![lease(1, UNIT), lease(2, UNIT)], vec![]);
        let leases_before = uow.leases.clone();
        let ledgers_before = uow.ledgers.clone();

        let result: Result<(), AppError> = uow.run(
            |tx| {
                let mut signed = LeaseRepository::get(tx, id(1))?.unwrap();
                signed.sign()?;
                LeaseRepository::save(tx, signed)?;
                LeaseLedgerRepository::save(tx, ledger_with_rent(1))?;
                LeaseRepository::remove(tx, id(2))?;
                Err(AppError::LeaseNotFound(id(99)))
            },
            &[] as &[&EventHandler<'_, Touched>],
        );

        assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
        assert_eq!(uow.leases, leases_before);
        assert_eq!(uow.ledgers, ledgers_before);
        assert!(uow.lease(id(2)).is_some());
        assert_eq!(uow.lease(id(1)).unwrap().status(), LeaseStatus::Draft);
    }

    #[test]
    fn handler_failure_discards_the_command_and_earlier_handler_writes() {
        let mut uow = seeded(vec![lease(1, UNIT)], vec![]);
        let leases_before = uow.leases.clone();
        let ledgers_before = uow.ledgers.clone();
        let open_ledger = |event: &Touched, tx: &mut Transaction<'_>| {
            LeaseLedgerRepository::save(tx, ledger_with_rent(event.0.raw()))?;
            Ok(())
        };
        let fail =
            |_: &Touched, _: &mut Transaction<'_>| Err(AppError::HandlerFailed("boom".into()));

        let result = uow.run(
            |tx| {
                let mut signed = LeaseRepository::get(tx, id(1))?.unwrap();
                signed.sign()?;
                LeaseRepository::save(tx, signed)?;
                LeaseRepository::insert(tx, lease(2, UNIT))?;
                Ok(((), vec![Touched(id(1))]))
            },
            &[&open_ledger, &fail],
        );

        assert_eq!(result, Err(AppError::HandlerFailed("boom".into())));
        assert_eq!(uow.leases, leases_before);
        assert_eq!(uow.ledgers, ledgers_before);
    }

    #[test]
    fn successful_handler_write_is_committed_with_the_command() {
        let mut uow = seeded(vec![lease(1, UNIT)], vec![]);
        let open_ledger = |event: &Touched, tx: &mut Transaction<'_>| {
            let staged =
                LeaseRepository::get(tx, event.0)?.ok_or(AppError::LeaseNotFound(event.0))?;
            assert_eq!(staged.status(), LeaseStatus::Signed);
            LeaseLedgerRepository::save(tx, ledger_with_rent(event.0.raw()))?;
            Ok(())
        };

        uow.run(
            |tx| {
                let mut signed = LeaseRepository::get(tx, id(1))?.unwrap();
                signed.sign()?;
                LeaseRepository::save(tx, signed)?;
                Ok(((), vec![Touched(id(1))]))
            },
            &[&open_ledger],
        )
        .unwrap();

        assert_eq!(uow.lease(id(1)).unwrap().status(), LeaseStatus::Signed);
        assert_eq!(uow.ledger(id(1)), Some(&ledger_with_rent(1)));
    }

    #[test]
    fn inserting_a_committed_id_is_rejected_and_changes_nothing() {
        let mut uow = seeded(vec![lease(1, UNIT)], vec![ledger_with_rent(1)]);
        let leases_before = uow.leases.clone();
        let ledgers_before = uow.ledgers.clone();

        let result = uow.run(
            |tx| {
                LeaseLedgerRepository::save(tx, LeaseLedger::new(id(1), ils()))?;
                LeaseRepository::insert(tx, lease(1, OTHER_UNIT))?;
                Ok(((), no_events()))
            },
            &[],
        );

        assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
        assert_eq!(uow.leases, leases_before);
        assert_eq!(uow.ledgers, ledgers_before);
    }

    #[test]
    fn inserting_an_id_staged_in_the_same_command_is_rejected() {
        let mut uow = InMemoryUnitOfWork::new();

        let result = uow.run(
            |tx| {
                LeaseRepository::insert(tx, lease(1, UNIT))?;
                assert_eq!(
                    LeaseRepository::insert(tx, lease(1, OTHER_UNIT)),
                    Err(LeaseRepositoryError::AlreadyExists(id(1)))
                );
                LeaseRepository::insert(tx, lease(1, OTHER_UNIT))?;
                Ok(((), no_events()))
            },
            &[],
        );

        assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
        assert!(uow.leases.is_empty());
    }

    #[test]
    fn reads_inside_a_command_see_staged_writes_and_removals() {
        let mut uow = seeded(vec![lease(1, UNIT), lease(2, UNIT)], vec![]);

        uow.run(
            |tx| {
                let mut signed = LeaseRepository::get(tx, id(1))?.unwrap();
                signed.sign()?;
                LeaseRepository::save(tx, signed.clone())?;
                assert_eq!(LeaseRepository::get(tx, id(1)), Ok(Some(signed)));

                LeaseRepository::remove(tx, id(2))?;
                assert_eq!(LeaseRepository::get(tx, id(2)), Ok(None));

                LeaseLedgerRepository::save(tx, ledger_with_rent(1))?;
                assert_eq!(
                    LeaseLedgerRepository::get(tx, id(1)),
                    Ok(Some(ledger_with_rent(1)))
                );
                Ok(((), no_events()))
            },
            &[],
        )
        .unwrap();

        assert_eq!(uow.lease(id(1)).unwrap().status(), LeaseStatus::Signed);
        assert_eq!(uow.lease(id(2)), None);
    }

    #[test]
    fn leases_on_unit_includes_staged_leases_and_excludes_staged_removals() {
        let mut uow = seeded(
            vec![lease(1, UNIT), lease(2, UNIT), lease(3, OTHER_UNIT)],
            vec![],
        );

        uow.run(
            |tx| {
                LeaseRepository::insert(tx, lease(4, UNIT))?;
                LeaseRepository::remove(tx, id(2))?;

                let on_unit: Vec<LeaseId> = tx
                    .leases_on_unit(UnitId::from_raw(UNIT))?
                    .iter()
                    .map(Lease::id)
                    .collect();
                assert_eq!(on_unit, vec![id(1), id(4)]);

                let all: Vec<LeaseId> = LeaseRepository::all(tx)?.iter().map(Lease::id).collect();
                assert_eq!(all, vec![id(1), id(3), id(4)]);
                Ok(((), no_events()))
            },
            &[],
        )
        .unwrap();
    }

    #[test]
    fn all_ledgers_include_staged_saves_in_lease_id_order() {
        let committed_three = LeaseLedger::new(id(3), ils());
        let mut uow = seeded(
            vec![],
            vec![LeaseLedger::new(id(1), ils()), committed_three.clone()],
        );

        uow.run(
            |tx| {
                LeaseLedgerRepository::save(tx, ledger_with_rent(2))?;
                LeaseLedgerRepository::save(tx, ledger_with_rent(3))?;

                let all = LeaseLedgerRepository::all(tx)?;
                let ids: Vec<LeaseId> = all.iter().map(LeaseLedger::lease_id).collect();
                assert_eq!(ids, vec![id(1), id(2), id(3)]);
                assert_eq!(all[2], ledger_with_rent(3));
                assert_ne!(all[2].entries().len(), committed_three.entries().len());
                Ok(((), no_events()))
            },
            &[],
        )
        .unwrap();
    }

    #[test]
    fn all_ledgers_exclude_saves_from_a_failed_command() {
        let mut uow = seeded(vec![], vec![LeaseLedger::new(id(1), ils())]);

        let result: Result<(), AppError> = uow.run(
            |tx| {
                LeaseLedgerRepository::save(tx, ledger_with_rent(2))?;
                Err(AppError::LeaseNotFound(id(99)))
            },
            &[] as &[&EventHandler<'_, Touched>],
        );
        assert!(result.is_err());

        uow.run(
            |tx| {
                let ids: Vec<LeaseId> = LeaseLedgerRepository::all(tx)?
                    .iter()
                    .map(LeaseLedger::lease_id)
                    .collect();
                assert_eq!(ids, vec![id(1)]);
                Ok(((), no_events()))
            },
            &[],
        )
        .unwrap();
    }
}
