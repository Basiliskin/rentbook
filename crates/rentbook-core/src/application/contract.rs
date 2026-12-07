//! Run-semantics checks every unit of work must pass. Implement [`UnitOfWorkHarness`] for a unit
//! of work and invoke [`unit_of_work_contract!`](crate::unit_of_work_contract) to get one `#[test]`
//! per case.

use time::{Date, Month};

use crate::billing::application::LeaseLedgerRepository;
use crate::billing::domain::LeaseLedger;
use crate::leasing::application::{LeaseRepository, LeaseRepositoryError};
use crate::leasing::domain::{Lease, LeaseStatus, NewLease};
use crate::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};

use super::{AppError, EventHandler, UnitOfWorkTransaction};

/// A fresh unit of work plus read access to what it has committed.
pub trait UnitOfWorkHarness: Sized {
    fn empty() -> Self;

    fn run<T, E, C>(
        &mut self,
        command: C,
        handlers: &[&EventHandler<'_, E>],
    ) -> Result<T, AppError>
    where
        C: FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<E>), AppError>;

    /// Every committed lease, in `LeaseId` order.
    fn committed_leases(&self) -> Vec<Lease>;

    /// Every committed ledger, in `LeaseId` order.
    fn committed_ledgers(&self) -> Vec<LeaseLedger>;

    fn seeded(leases: Vec<Lease>, ledgers: Vec<LeaseLedger>) -> Self {
        let mut harness = Self::empty();
        harness
            .run(
                |tx| {
                    let (lease_repo, ledger_repo) = tx.parts();
                    for lease in leases {
                        lease_repo.insert(lease)?;
                    }
                    for ledger in ledgers {
                        ledger_repo.save(ledger)?;
                    }
                    Ok(((), Vec::<()>::new()))
                },
                &[],
            )
            .expect("seeding a fresh unit of work");
        harness
    }
}

/// Expands to one `#[test]` per contract case, run against the given harness type.
#[macro_export]
macro_rules! unit_of_work_contract {
    ($harness:ty) => {
        $crate::unit_of_work_contract!(@cases $harness;
            commit_stores_lease_and_ledger_written_through_parts,
            failing_command_leaves_both_stores_unchanged_including_a_staged_remove,
            handler_failure_discards_the_command_and_earlier_handler_writes,
            successful_handler_write_is_committed_with_the_command,
            handler_reads_the_ledger_the_command_saved,
            inserting_a_committed_id_is_rejected_and_changes_nothing,
            inserting_an_id_staged_in_the_same_command_is_rejected,
            reads_inside_a_command_see_staged_writes_and_removals,
            removing_a_lease_inserted_in_the_same_run_leaves_no_trace,
            leases_on_unit_includes_staged_leases_and_excludes_staged_removals,
            all_ledgers_include_staged_saves_in_lease_id_order,
            all_ledgers_exclude_saves_from_a_failed_command,
        );
    };
    (@cases $harness:ty; $($case:ident),+ $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::application::contract::$case::<$harness>();
            }
        )+
    };
}

struct Touched(LeaseId);

const UNIT: u64 = 10;
const OTHER_UNIT: u64 = 20;

type Snapshot = (Vec<Lease>, Vec<LeaseLedger>);

fn snapshot<H: UnitOfWorkHarness>(harness: &H) -> Snapshot {
    (harness.committed_leases(), harness.committed_ledgers())
}

fn committed_lease<H: UnitOfWorkHarness>(harness: &H, lease_id: LeaseId) -> Option<Lease> {
    harness
        .committed_leases()
        .into_iter()
        .find(|lease| lease.id() == lease_id)
}

fn id(raw: u64) -> LeaseId {
    LeaseId::from_raw(raw)
}

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn lease(raw: u64, unit: u64) -> Lease {
    Lease::draft(NewLease {
        id: id(raw),
        unit_id: UnitId::from_raw(unit),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(day(2026, Month::March, 15), day(2027, Month::March, 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
    })
    .unwrap()
}

fn with_rent_for(mut ledger: LeaseLedger, period: &str, due: Date) -> LeaseLedger {
    ledger
        .post_rent_charge(RentPeriod::parse(period).unwrap(), due, shekels(450_000))
        .unwrap();
    ledger
}

fn ledger_with_rent(raw: u64) -> LeaseLedger {
    with_rent_for(
        LeaseLedger::new(id(raw), ils()),
        "2026-04",
        day(2026, Month::April, 1),
    )
}

fn with_may_rent(ledger: LeaseLedger) -> LeaseLedger {
    with_rent_for(ledger, "2026-05", day(2026, Month::May, 1))
}

fn no_events() -> Vec<Touched> {
    Vec::new()
}

fn no_handlers<'h>() -> &'h [&'h EventHandler<'h, Touched>] {
    &[]
}

fn sign_lease(tx: &mut dyn UnitOfWorkTransaction, lease_id: LeaseId) -> Result<(), AppError> {
    let mut signed =
        LeaseRepository::get(tx, lease_id)?.ok_or(AppError::LeaseNotFound(lease_id))?;
    signed.sign()?;
    LeaseRepository::save(tx, signed)?;
    Ok(())
}

pub fn commit_stores_lease_and_ledger_written_through_parts<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    harness
        .run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                leases.insert(lease(1, UNIT))?;
                ledgers.save(ledger_with_rent(1))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(
        snapshot(&harness),
        (vec![lease(1, UNIT)], vec![ledger_with_rent(1)])
    );
}

pub fn failing_command_leaves_both_stores_unchanged_including_a_staged_remove<
    H: UnitOfWorkHarness,
>() {
    let mut harness = H::seeded(
        vec![lease(1, UNIT), lease(2, UNIT)],
        vec![ledger_with_rent(1)],
    );
    let before = snapshot(&harness);

    let result: Result<(), AppError> = harness.run(
        |tx| {
            sign_lease(tx, id(1))?;
            LeaseLedgerRepository::save(tx, with_may_rent(ledger_with_rent(1)))?;
            LeaseRepository::remove(tx, id(2))?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
    assert_eq!(snapshot(&harness), before);
    assert_eq!(
        committed_lease(&harness, id(1)).unwrap().status(),
        LeaseStatus::Draft
    );
}

pub fn handler_failure_discards_the_command_and_earlier_handler_writes<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![ledger_with_rent(3)]);
    let before = snapshot(&harness);
    let open_ledger = |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| {
        LeaseLedgerRepository::save(tx, ledger_with_rent(event.0.raw()))?;
        Ok(())
    };
    let fail = |_: &Touched, _: &mut dyn UnitOfWorkTransaction| {
        Err(AppError::HandlerFailed("boom".into()))
    };

    let result = harness.run(
        |tx| {
            sign_lease(tx, id(1))?;
            LeaseRepository::insert(tx, lease(2, UNIT))?;
            Ok(((), vec![Touched(id(1))]))
        },
        &[&open_ledger, &fail],
    );

    assert_eq!(result, Err(AppError::HandlerFailed("boom".into())));
    assert_eq!(snapshot(&harness), before);
}

pub fn successful_handler_write_is_committed_with_the_command<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![]);
    let open_ledger = |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| {
        let staged = LeaseRepository::get(tx, event.0)?.ok_or(AppError::LeaseNotFound(event.0))?;
        if staged.status() != LeaseStatus::Signed {
            return Err(AppError::HandlerFailed(
                "handler saw the committed lease".into(),
            ));
        }
        LeaseLedgerRepository::save(tx, ledger_with_rent(event.0.raw()))?;
        Ok(())
    };

    harness
        .run(
            |tx| {
                sign_lease(tx, id(1))?;
                Ok(((), vec![Touched(id(1))]))
            },
            &[&open_ledger],
        )
        .unwrap();

    assert_eq!(
        committed_lease(&harness, id(1)).unwrap().status(),
        LeaseStatus::Signed
    );
    assert_eq!(harness.committed_ledgers(), vec![ledger_with_rent(1)]);
}

pub fn handler_reads_the_ledger_the_command_saved<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![]);
    let extend_ledger = |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| {
        let staged = LeaseLedgerRepository::get(tx, event.0)?
            .ok_or_else(|| AppError::HandlerFailed("staged ledger not visible".into()))?;
        LeaseLedgerRepository::save(tx, with_may_rent(staged))?;
        Ok(())
    };

    harness
        .run(
            |tx| {
                LeaseLedgerRepository::save(tx, ledger_with_rent(1))?;
                Ok(((), vec![Touched(id(1))]))
            },
            &[&extend_ledger],
        )
        .unwrap();

    assert_eq!(
        harness.committed_ledgers(),
        vec![with_may_rent(ledger_with_rent(1))]
    );
}

pub fn inserting_a_committed_id_is_rejected_and_changes_nothing<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![ledger_with_rent(1)]);
    let before = snapshot(&harness);

    let result = harness.run(
        |tx| {
            let stored = LeaseLedgerRepository::get(tx, id(1))?.unwrap();
            LeaseLedgerRepository::save(tx, with_may_rent(stored))?;
            LeaseRepository::insert(tx, lease(1, OTHER_UNIT))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
    assert_eq!(snapshot(&harness), before);
}

pub fn inserting_an_id_staged_in_the_same_command_is_rejected<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    let result = harness.run(
        |tx| {
            LeaseRepository::insert(tx, lease(1, UNIT))?;
            assert_eq!(
                LeaseRepository::insert(tx, lease(1, OTHER_UNIT)),
                Err(LeaseRepositoryError::AlreadyExists(id(1)))
            );
            LeaseRepository::insert(tx, lease(1, OTHER_UNIT))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
    assert_eq!(snapshot(&harness), (vec![], vec![]));
}

pub fn reads_inside_a_command_see_staged_writes_and_removals<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT), lease(2, UNIT)], vec![]);

    harness
        .run(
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
            no_handlers(),
        )
        .unwrap();

    let leases = harness.committed_leases();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].id(), id(1));
    assert_eq!(leases[0].status(), LeaseStatus::Signed);
}

pub fn removing_a_lease_inserted_in_the_same_run_leaves_no_trace<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![]);
    let before = snapshot(&harness);
    let still_gone =
        |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| match LeaseRepository::get(
            tx, event.0,
        )? {
            Some(_) => Err(AppError::HandlerFailed("removed lease came back".into())),
            None => Ok(()),
        };

    harness
        .run(
            |tx| {
                LeaseRepository::insert(tx, lease(2, UNIT))?;
                LeaseRepository::remove(tx, id(2))?;
                assert_eq!(LeaseRepository::get(tx, id(2)), Ok(None));
                let on_unit: Vec<LeaseId> = tx
                    .leases_on_unit(UnitId::from_raw(UNIT))?
                    .iter()
                    .map(Lease::id)
                    .collect();
                assert_eq!(on_unit, vec![id(1)]);
                Ok(((), vec![Touched(id(2))]))
            },
            &[&still_gone],
        )
        .unwrap();

    assert_eq!(snapshot(&harness), before);
}

pub fn leases_on_unit_includes_staged_leases_and_excludes_staged_removals<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(
        vec![lease(1, UNIT), lease(2, UNIT), lease(3, OTHER_UNIT)],
        vec![],
    );

    harness
        .run(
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
            no_handlers(),
        )
        .unwrap();
}

pub fn all_ledgers_include_staged_saves_in_lease_id_order<H: UnitOfWorkHarness>() {
    let committed_three = LeaseLedger::new(id(3), ils());
    let mut harness = H::seeded(
        vec![],
        vec![LeaseLedger::new(id(1), ils()), committed_three.clone()],
    );

    harness
        .run(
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
            no_handlers(),
        )
        .unwrap();
}

pub fn all_ledgers_exclude_saves_from_a_failed_command<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![], vec![LeaseLedger::new(id(1), ils())]);
    let before = snapshot(&harness);

    let result: Result<(), AppError> = harness.run(
        |tx| {
            LeaseLedgerRepository::save(tx, ledger_with_rent(2))?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );
    assert!(result.is_err());
    assert_eq!(snapshot(&harness), before);

    harness
        .run(
            |tx| {
                let ids: Vec<LeaseId> = LeaseLedgerRepository::all(tx)?
                    .iter()
                    .map(LeaseLedger::lease_id)
                    .collect();
                assert_eq!(ids, vec![id(1)]);
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}
