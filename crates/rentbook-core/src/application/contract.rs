//! Run-semantics checks every unit of work must pass. Implement [`UnitOfWorkHarness`] for a unit
//! of work and invoke [`unit_of_work_contract!`](crate::unit_of_work_contract) to get one `#[test]`
//! per case.

use time::{Date, Month};

use crate::billing::application::LeaseLedgerRepository;
use crate::billing::domain::{LeaseLedger, LeaseTracking};
use std::collections::{BTreeMap, BTreeSet};

use crate::documents::application::{unlink_document, DocumentFilter, DocumentRepositoryError};
use crate::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind,
};
use crate::leasing::application::{
    add_tenant, draft_lease, LeaseRepository, LeaseRepositoryError, TenantRepository,
    TenantRepositoryError,
};
use crate::leasing::domain::{Lease, LeaseStatus, NewLease, Tenant, TenantDetails};
use crate::properties::application::{
    add_property, add_unit, PropertyRepositoryError, RepositoryUnitLookup, UnitLookup,
    UnitLookupError,
};
use crate::properties::domain::{
    Property, PropertyAddress, PropertyAddressParts, PropertyParts, UnitParts, UnitSpecs,
};
use crate::shared::{
    Currency, DateRange, DocumentId, LeaseId, Money, PropertyId, RentPeriod, TenantId, UnitId,
};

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

    /// Every committed lease tracking record, in `LeaseId` order.
    fn committed_tracking(&self) -> Vec<(LeaseId, LeaseTracking)>;

    /// Every committed property, in `PropertyId` order.
    fn committed_properties(&self) -> Vec<Property>;

    /// Every committed tenant, in `TenantId` order.
    fn committed_tenants(&self) -> Vec<Tenant>;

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
            staged_properties_and_tenants_are_read_inside_the_run_and_committed_with_it,
            failing_command_leaves_properties_and_tenants_unchanged,
            inserting_an_existing_property_or_tenant_id_is_rejected_and_changes_nothing,
            saving_a_property_or_tenant_never_inserted_is_not_found,
            next_ids_count_committed_and_staged_rows_including_staged_removals,
            draft_lease_sees_a_unit_and_tenant_added_earlier_in_the_same_run,
            tracking_put_is_read_back_in_the_same_run_and_committed_with_it,
            failing_run_leaves_committed_tracking_unchanged,
            removing_tracking_hides_a_committed_record,
            pending_opening_balances_list_only_pending_in_lease_id_order,
            inv_d11_unlinking_removes_only_the_chosen_link,
            inv_d12_linking_again_leaves_one_link_per_record,
            inv_d13_a_second_document_at_one_address_is_refused,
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

/// Odd ids carry an address awaiting review with old lines kept; even ids a complete one.
fn property(raw: u64, units: &[(u64, &str)]) -> Property {
    let address = if raw % 2 == 1 {
        PropertyAddressParts {
            street: format!("{raw} Herzl St"),
            house_number: None,
            city: String::new(),
            postal_code: None,
            country: String::new(),
            needs_review: true,
            preserved_lines: vec!["Flat 4".into(), "Haifa".into()],
        }
    } else {
        PropertyAddressParts {
            street: "Herzl St".into(),
            house_number: Some(raw.to_string()),
            city: "Haifa".into(),
            postal_code: Some("3100000".into()),
            country: "IL".into(),
            needs_review: false,
            preserved_lines: Vec::new(),
        }
    };
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(raw),
        address,
        units: units
            .iter()
            .map(|&(unit, label)| UnitParts {
                id: UnitId::from_raw(unit),
                label: label.into(),
                specs: UnitSpecs::default(),
            })
            .collect(),
    })
    .unwrap()
}

fn tenant(raw: u64, name: &str) -> Tenant {
    let details = TenantDetails {
        display_name: name.into(),
        ..TenantDetails::default()
    };
    Tenant::new(TenantId::from_raw(raw), details).unwrap()
}

type PeopleSnapshot = (Vec<Property>, Vec<Tenant>);

fn people<H: UnitOfWorkHarness>(harness: &H) -> PeopleSnapshot {
    (harness.committed_properties(), harness.committed_tenants())
}

fn seeded_with_people<H: UnitOfWorkHarness>(properties: Vec<Property>, tenants: Vec<Tenant>) -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                for property in properties {
                    tx.properties().insert(property)?;
                }
                for tenant in tenants {
                    tx.tenants().insert(tenant)?;
                }
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .expect("seeding properties and tenants");
    harness
}

pub fn staged_properties_and_tenants_are_read_inside_the_run_and_committed_with_it<
    H: UnitOfWorkHarness,
>() {
    let mut harness: H = seeded_with_people(vec![property(1, &[(10, "A")])], vec![]);

    harness
        .run(
            |tx| {
                tx.properties().insert(property(2, &[(20, "Ground")]))?;
                tx.tenants().insert(tenant(5, "Dana"))?;

                assert_eq!(
                    tx.properties().get(PropertyId::from_raw(2)),
                    Ok(Some(property(2, &[(20, "Ground")])))
                );
                assert_eq!(
                    tx.properties().property_with_unit(UnitId::from_raw(20)),
                    Ok(Some(property(2, &[(20, "Ground")])))
                );
                let ids: Vec<PropertyId> =
                    tx.properties().all()?.iter().map(Property::id).collect();
                assert_eq!(ids, vec![PropertyId::from_raw(1), PropertyId::from_raw(2)]);
                assert_eq!(
                    tx.tenants().get(TenantId::from_raw(5)),
                    Ok(Some(tenant(5, "Dana")))
                );
                assert_eq!(tx.tenants().all(), Ok(vec![tenant(5, "Dana")]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(
        people(&harness),
        (
            vec![property(1, &[(10, "A")]), property(2, &[(20, "Ground")])],
            vec![tenant(5, "Dana")]
        )
    );
}

pub fn failing_command_leaves_properties_and_tenants_unchanged<H: UnitOfWorkHarness>() {
    let mut harness: H =
        seeded_with_people(vec![property(1, &[(10, "A")])], vec![tenant(5, "Dana")]);
    let before = people(&harness);

    let result: Result<(), AppError> = harness.run(
        |tx| {
            add_unit(
                tx.properties(),
                PropertyId::from_raw(1),
                "B",
                UnitSpecs::default(),
            )?;
            tx.properties().insert(property(2, &[(20, "Ground")]))?;
            tx.tenants().save(tenant(5, "Dana Levi"))?;
            tx.tenants().insert(tenant(6, "Yossi"))?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
    assert_eq!(people(&harness), before);
}

pub fn inserting_an_existing_property_or_tenant_id_is_rejected_and_changes_nothing<
    H: UnitOfWorkHarness,
>() {
    let mut harness: H =
        seeded_with_people(vec![property(1, &[(10, "A")])], vec![tenant(5, "Dana")]);
    let before = people(&harness);

    let committed_property = harness.run(
        |tx| {
            tx.tenants().insert(tenant(6, "Yossi"))?;
            tx.properties().insert(property(1, &[(30, "C")]))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );
    assert_eq!(
        committed_property,
        Err(AppError::PropertyAlreadyExists(PropertyId::from_raw(1)))
    );

    let committed_tenant = harness.run(
        |tx| {
            tx.tenants().insert(tenant(5, "Other Dana"))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );
    assert_eq!(
        committed_tenant,
        Err(AppError::TenantAlreadyExists(TenantId::from_raw(5)))
    );

    let staged = harness.run(
        |tx| {
            tx.properties().insert(property(2, &[(20, "Ground")]))?;
            assert_eq!(
                tx.properties().insert(property(2, &[(21, "First")])),
                Err(PropertyRepositoryError::AlreadyExists(
                    PropertyId::from_raw(2)
                ))
            );
            tx.tenants().insert(tenant(7, "Noa"))?;
            assert_eq!(
                tx.tenants().insert(tenant(7, "Noa")),
                Err(TenantRepositoryError::AlreadyExists(TenantId::from_raw(7)))
            );
            tx.tenants().insert(tenant(7, "Noa"))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );
    assert_eq!(
        staged,
        Err(AppError::TenantAlreadyExists(TenantId::from_raw(7)))
    );
    assert_eq!(people(&harness), before);
}

pub fn saving_a_property_or_tenant_never_inserted_is_not_found<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    harness
        .run(
            |tx| {
                assert_eq!(
                    tx.properties().save(property(3, &[])),
                    Err(PropertyRepositoryError::NotFound(PropertyId::from_raw(3)))
                );
                assert_eq!(
                    tx.tenants().save(tenant(4, "Dana")),
                    Err(TenantRepositoryError::NotFound(TenantId::from_raw(4)))
                );
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(people(&harness), (vec![], vec![]));
}

pub fn next_ids_count_committed_and_staged_rows_including_staged_removals<H: UnitOfWorkHarness>() {
    let mut harness: H = seeded_with_people(
        vec![property(2, &[(7, "A")]), property(1, &[(3, "B")])],
        vec![tenant(4, "Dana")],
    );
    harness
        .run(
            |tx| {
                LeaseRepository::insert(tx, lease(3, 7))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    harness
        .run(
            |tx| {
                assert_eq!(LeaseRepository::next_id(tx), Ok(id(4)));
                assert_eq!(
                    tx.properties().next_property_id(),
                    Ok(PropertyId::from_raw(3))
                );
                assert_eq!(tx.properties().next_unit_id(), Ok(UnitId::from_raw(8)));
                assert_eq!(TenantRepository::next_id(tx), Ok(TenantId::from_raw(5)));

                LeaseRepository::insert(tx, lease(4, 7))?;
                tx.properties().insert(property(3, &[(8, "C")]))?;
                tx.tenants().insert(tenant(5, "Yossi"))?;
                assert_eq!(LeaseRepository::next_id(tx), Ok(id(5)));
                assert_eq!(
                    tx.properties().next_property_id(),
                    Ok(PropertyId::from_raw(4))
                );
                assert_eq!(tx.properties().next_unit_id(), Ok(UnitId::from_raw(9)));
                assert_eq!(TenantRepository::next_id(tx), Ok(TenantId::from_raw(6)));

                LeaseRepository::insert(tx, lease(5, 7))?;
                LeaseRepository::remove(tx, id(5))?;
                assert_eq!(LeaseRepository::next_id(tx), Ok(id(6)));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

pub fn draft_lease_sees_a_unit_and_tenant_added_earlier_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    let lease_id = harness
        .run(
            |tx| {
                let address = PropertyAddress::new("Herzl St", Some("1"), "Haifa", None, "IL")?;
                let property_id = add_property(tx.properties(), address)?;
                let unit_id = add_unit(tx.properties(), property_id, "A", UnitSpecs::default())?;
                let details = TenantDetails {
                    display_name: "Dana".into(),
                    ..TenantDetails::default()
                };
                let tenant_id = add_tenant(tx.tenants(), details)?;
                let lease_id = LeaseRepository::next_id(tx)?;

                let (leases, properties, tenants) = tx.lease_drafting();
                let events = draft_lease(
                    leases,
                    &RepositoryUnitLookup(properties),
                    tenants,
                    NewLease {
                        id: lease_id,
                        unit_id,
                        tenant_ids: vec![tenant_id],
                        term: DateRange::new(
                            day(2026, Month::March, 15),
                            day(2027, Month::March, 14),
                        )
                        .unwrap(),
                        rent: shekels(450_000),
                        due_day: 1,
                        deposit: shekels(900_000),
                    },
                )?;
                Ok((lease_id, events))
            },
            &[],
        )
        .unwrap();

    let leases = harness.committed_leases();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].id(), lease_id);
    assert_eq!(leases[0].status(), LeaseStatus::Draft);
    assert_eq!(harness.committed_properties().len(), 1);
    assert_eq!(harness.committed_tenants().len(), 1);
}

fn pending(start: Date, opening_minor: i64) -> LeaseTracking {
    LeaseTracking::Pending {
        tracking_start: start,
        opening_balance: shekels(opening_minor),
    }
}

fn seeded_with_tracking<H: UnitOfWorkHarness>(records: Vec<(LeaseId, LeaseTracking)>) -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                for (lease_id, record) in records {
                    tracking.put(lease_id, record)?;
                }
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .expect("seeding tracking records");
    harness
}

pub fn tracking_put_is_read_back_in_the_same_run_and_committed_with_it<H: UnitOfWorkHarness>() {
    let mut harness: H = seeded_with_tracking(vec![(id(1), LeaseTracking::Held)]);
    let april = pending(day(2026, Month::April, 1), -50_000);

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                tracking.put(id(1), april)?;
                tracking.put(id(2), LeaseTracking::Held)?;
                assert_eq!(tracking.get(id(1)), Ok(Some(april)));
                assert_eq!(tracking.held_lease_ids(), Ok(vec![id(2)]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(
        harness.committed_tracking(),
        vec![(id(1), april), (id(2), LeaseTracking::Held)]
    );
}

pub fn failing_run_leaves_committed_tracking_unchanged<H: UnitOfWorkHarness>() {
    let mut harness: H = seeded_with_tracking(vec![
        (id(1), LeaseTracking::Held),
        (id(2), pending(day(2026, Month::April, 1), 120_000)),
    ]);
    let before = harness.committed_tracking();

    let result: Result<(), AppError> = harness.run(
        |tx| {
            let (_, _, tracking) = tx.rent_posting();
            tracking.put(id(1), pending(day(2026, Month::May, 1), 0))?;
            tracking.remove(id(2))?;
            tracking.put(id(3), LeaseTracking::Held)?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
    assert_eq!(harness.committed_tracking(), before);
}

pub fn removing_tracking_hides_a_committed_record<H: UnitOfWorkHarness>() {
    let may = pending(day(2026, Month::May, 1), 0);
    let mut harness: H = seeded_with_tracking(vec![(id(1), LeaseTracking::Held), (id(2), may)]);

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                tracking.remove(id(1))?;
                assert_eq!(tracking.get(id(1)), Ok(None));
                assert_eq!(tracking.held_lease_ids(), Ok(vec![]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(harness.committed_tracking(), vec![(id(2), may)]);
}

pub fn pending_opening_balances_list_only_pending_in_lease_id_order<H: UnitOfWorkHarness>() {
    let april = day(2026, Month::April, 1);
    let may = day(2026, Month::May, 1);
    let mut harness: H = seeded_with_tracking(vec![
        (id(7), pending(april, 120_000)),
        (id(2), LeaseTracking::Held),
        (id(5), pending(may, -30_000)),
    ]);

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                assert_eq!(
                    tracking.pending_opening_balances(),
                    Ok(vec![
                        (id(5), may, shekels(-30_000)),
                        (id(7), april, shekels(120_000)),
                    ])
                );
                tracking.put(id(3), pending(may, 0))?;
                tracking.put(id(9), pending(april, 45_000))?;
                tracking.put(id(1), pending(april, 10_000))?;
                tracking.remove(id(7))?;
                tracking.put(id(5), LeaseTracking::Held)?;
                assert_eq!(
                    tracking.pending_opening_balances(),
                    Ok(vec![
                        (id(1), april, shekels(10_000)),
                        (id(3), may, shekels(0)),
                        (id(9), april, shekels(45_000)),
                    ])
                );
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                assert_eq!(
                    tracking.pending_opening_balances(),
                    Ok(vec![
                        (id(1), april, shekels(10_000)),
                        (id(3), may, shekels(0)),
                        (id(9), april, shekels(45_000)),
                    ])
                );
                tracking.remove(id(1))?;
                tracking.remove(id(3))?;
                tracking.put(id(9), LeaseTracking::Held)?;
                assert_eq!(tracking.pending_opening_balances(), Ok(vec![]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

/// A unit lookup that knows exactly the given unit ids.
pub struct KnownUnits(BTreeSet<UnitId>);

impl KnownUnits {
    pub fn new(ids: impl IntoIterator<Item = UnitId>) -> Self {
        Self(ids.into_iter().collect())
    }
}

impl UnitLookup for KnownUnits {
    fn unit_exists(&self, unit_id: UnitId) -> Result<bool, UnitLookupError> {
        Ok(self.0.contains(&unit_id))
    }
}

/// A tenant repository held in memory, without a unit of work.
#[derive(Default)]
pub struct InMemoryTenants(BTreeMap<TenantId, Tenant>);

impl InMemoryTenants {
    /// Holds one tenant per id, each named after its id.
    pub fn with_ids(ids: impl IntoIterator<Item = TenantId>) -> Self {
        Self(
            ids.into_iter()
                .map(|id| {
                    let details = TenantDetails {
                        display_name: format!("Tenant {}", id.raw()),
                        ..TenantDetails::default()
                    };
                    (id, Tenant::new(id, details).expect("a non-blank name"))
                })
                .collect(),
        )
    }
}

impl TenantRepository for InMemoryTenants {
    fn get(&self, id: TenantId) -> Result<Option<Tenant>, TenantRepositoryError> {
        Ok(self.0.get(&id).cloned())
    }

    fn insert(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        if self.0.contains_key(&tenant.id()) {
            return Err(TenantRepositoryError::AlreadyExists(tenant.id()));
        }
        self.0.insert(tenant.id(), tenant);
        Ok(())
    }

    fn save(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        match self.0.get_mut(&tenant.id()) {
            Some(stored) => {
                *stored = tenant;
                Ok(())
            }
            None => Err(TenantRepositoryError::NotFound(tenant.id())),
        }
    }

    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError> {
        Ok(self.0.values().cloned().collect())
    }

    fn next_id(&self) -> Result<TenantId, TenantRepositoryError> {
        let highest = self.0.keys().map(|id| id.raw()).max();
        Ok(TenantId::from_raw(highest.unwrap_or(0) + 1))
    }
}

fn document_on(raw: u64, links: Vec<DocumentLink>) -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(raw),
        file: DocumentFile {
            blob_address: BlobAddress::parse(&format!("{raw:064x}")).unwrap(),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: "invented contract.pdf".into(),
            viewable_kind: None,
        },
        added_at: day(2026, Month::March, 15),
        links,
    })
}

fn unlinked_in_a_run<H: UnitOfWorkHarness>(
    harness: &mut H,
    document: DocumentId,
    link: DocumentLink,
) {
    harness
        .run(
            |tx| {
                unlink_document(tx.documents().0, document, link)?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

/// The document as committed, and the ids of every Unlinked document.
fn committed_document<H: UnitOfWorkHarness>(
    harness: &mut H,
    document: DocumentId,
) -> (Option<Document>, Vec<DocumentId>) {
    harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                let unlinked = documents
                    .list_matching(&DocumentFilter {
                        unlinked_only: true,
                        ..DocumentFilter::default()
                    })?
                    .iter()
                    .map(Document::id)
                    .collect();
                Ok(((documents.get(document)?, unlinked), no_events()))
            },
            no_handlers(),
        )
        .unwrap()
}

pub fn inv_d11_unlinking_removes_only_the_chosen_link<H: UnitOfWorkHarness>() {
    let unit = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 7,
    };
    let tenant = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 7,
    };
    let shared = DocumentId::from_raw(1);
    let bystander = document_on(2, vec![unit]);
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                documents.save(&document_on(1, vec![unit, tenant]))?;
                documents.save(&bystander)?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    unlinked_in_a_run(&mut harness, shared, unit);
    assert_eq!(
        committed_document(&mut harness, shared),
        (Some(document_on(1, vec![tenant])), vec![])
    );

    unlinked_in_a_run(&mut harness, shared, tenant);
    assert_eq!(
        committed_document(&mut harness, shared),
        (Some(document_on(1, vec![])), vec![shared])
    );
    assert_eq!(
        committed_document(&mut harness, bystander.id()).0,
        Some(bystander)
    );
}

fn linked_in_a_run<H: UnitOfWorkHarness>(
    harness: &mut H,
    id: DocumentId,
    link: DocumentLink,
) -> bool {
    harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
                let changed = document.link_to(link);
                documents.save(&document)?;
                Ok((changed, no_events()))
            },
            no_handlers(),
        )
        .unwrap()
}

pub fn inv_d12_linking_again_leaves_one_link_per_record<H: UnitOfWorkHarness>() {
    let unit = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 7,
    };
    let tenant = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 7,
    };
    let filed = DocumentId::from_raw(1);
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                tx.documents().0.save(&document_on(1, vec![]))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert!(linked_in_a_run(&mut harness, filed, unit));
    assert!(!linked_in_a_run(&mut harness, filed, unit));
    assert!(linked_in_a_run(&mut harness, filed, tenant));
    assert!(!linked_in_a_run(&mut harness, filed, tenant));
    assert_eq!(
        committed_document(&mut harness, filed),
        (Some(document_on(1, vec![unit, tenant])), vec![])
    );
}

fn saved_in_a_run<H: UnitOfWorkHarness>(
    harness: &mut H,
    document: &Document,
) -> Result<(), DocumentRepositoryError> {
    harness
        .run(
            |tx| Ok((tx.documents().0.save(document), no_events())),
            no_handlers(),
        )
        .unwrap()
}

pub fn inv_d13_a_second_document_at_one_address_is_refused<H: UnitOfWorkHarness>() {
    let unit = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 7,
    };
    let tenant = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 7,
    };
    let first = document_on(1, vec![unit]);
    let mut parts = document_on(1, vec![tenant]).into_parts();
    parts.id = DocumentId::from_raw(2);
    let second = Document::restore(parts);
    let refused = |result: &Result<(), DocumentRepositoryError>| {
        matches!(result, Err(DocumentRepositoryError::Storage(_)))
    };
    let mut harness = H::empty();

    let staged = harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                documents.save(&first)?;
                Ok((documents.save(&second), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    assert!(refused(&staged), "{staged:?}");

    let committed = saved_in_a_run(&mut harness, &second);
    assert!(refused(&committed), "{committed:?}");
    assert_eq!(
        committed_document(&mut harness, first.id()).0,
        Some(first.clone())
    );
    assert_eq!(committed_document(&mut harness, second.id()).0, None);

    let relinked = document_on(1, vec![tenant]);
    assert_eq!(saved_in_a_run(&mut harness, &relinked), Ok(()));
    assert_eq!(
        committed_document(&mut harness, first.id()).0,
        Some(relinked)
    );

    harness
        .run(
            |tx| {
                tx.documents().0.delete(first.id())?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    assert_eq!(saved_in_a_run(&mut harness, &second), Ok(()));
    assert_eq!(
        committed_document(&mut harness, second.id()).0,
        Some(second)
    );
}
