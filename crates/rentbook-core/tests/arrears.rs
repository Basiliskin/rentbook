use rentbook_core::application::contract::{InMemoryTenants, KnownUnits};
use rentbook_core::application::{AppError, InMemoryUnitOfWork};
use rentbook_core::billing::application::{
    arrears, post_due_rent, write_off, ArrearsRow, ArrearsView, InCreditRow,
    LeaseTrackingRepository, LeaseTrackingRepositoryError, OverdueCharge,
};
use rentbook_core::billing::domain::{BillingError, EntryKind, LeaseLedger, LeaseTracking};
use rentbook_core::leasing::application::{
    activate_due_leases, draft_lease, end_lease, sign_lease, RepositoryLeaseTerms,
};
use rentbook_core::leasing::domain::NewLease;
use rentbook_core::shared::{
    Currency, DateRange, FixedClock, LeaseId, LedgerEntryId, Money, RentPeriod, TenantId, UnitId,
};
use time::macros::date;
use time::Date;

const TODAY: Date = date!(2026 - 06 - 10);

/// No lease has a tracking record, so every lease bills from its term start.
struct NoTracking;

impl LeaseTrackingRepository for NoTracking {
    fn get(&self, _: LeaseId) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError> {
        Ok(None)
    }

    fn put(&mut self, _: LeaseId, _: LeaseTracking) -> Result<(), LeaseTrackingRepositoryError> {
        Ok(())
    }

    fn remove(&mut self, _: LeaseId) -> Result<(), LeaseTrackingRepositoryError> {
        Ok(())
    }

    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError> {
        Ok(Vec::new())
    }

    fn pending_opening_balances(
        &self,
    ) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError> {
        Ok(Vec::new())
    }
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn period(text: &str) -> RentPeriod {
    RentPeriod::parse(text).unwrap()
}

fn lease(raw: u64) -> LeaseId {
    LeaseId::from_raw(raw)
}

fn entry(raw: u64) -> LedgerEntryId {
    LedgerEntryId::from_raw(raw)
}

fn overdue(raw: u64, month: &str, outstanding: i64, aging_days: i64) -> OverdueCharge {
    OverdueCharge {
        charge_id: Some(entry(raw)),
        period: period(month),
        outstanding: shekels(outstanding),
        aging_days,
    }
}

struct LeaseSpec {
    id: u64,
    start: Date,
    end: Date,
    due_day: u8,
    rent: i64,
}

fn add_active_lease(uow: &mut InMemoryUnitOfWork, spec: LeaseSpec) {
    uow.run(
        |tx| {
            let (leases, _) = tx.parts();
            let unit_id = UnitId::from_raw(spec.id * 10);
            let tenant_id = TenantId::from_raw(spec.id * 100);
            draft_lease(
                leases,
                &KnownUnits::new([unit_id]),
                &InMemoryTenants::with_ids([tenant_id]),
                NewLease {
                    id: lease(spec.id),
                    unit_id,
                    tenant_ids: vec![tenant_id],
                    term: DateRange::new(spec.start, spec.end).unwrap(),
                    rent: shekels(spec.rent),
                    due_day: spec.due_day,
                    deposit: shekels(spec.rent),
                    notice_days: None,
                },
            )?;
            sign_lease(leases, lease(spec.id), spec.start)?;
            let events = activate_due_leases(leases, &FixedClock::new(spec.start))?.events;
            Ok(((), events))
        },
        &[],
    )
    .unwrap();
}

fn post_rent(uow: &mut InMemoryUnitOfWork, today: Date) -> usize {
    uow.run(
        |tx| {
            let (leases, ledgers) = tx.parts();
            let posted = post_due_rent(
                &RepositoryLeaseTerms(&*leases),
                ledgers,
                &mut NoTracking,
                &FixedClock::new(today),
            )?;
            Ok((posted, Vec::<()>::new()))
        },
        &[],
    )
    .unwrap()
}

fn on_ledger<T>(
    uow: &mut InMemoryUnitOfWork,
    lease_id: LeaseId,
    change: impl FnOnce(&mut LeaseLedger) -> Result<T, BillingError>,
) -> Result<T, AppError> {
    uow.run(
        |tx| {
            let (_, ledgers) = tx.parts();
            let mut ledger = ledgers
                .get(lease_id)?
                .unwrap_or_else(|| LeaseLedger::new(lease_id, ils()));
            let value = change(&mut ledger)?;
            ledgers.save(ledger)?;
            Ok((value, Vec::<()>::new()))
        },
        &[],
    )
}

fn arrears_on(uow: &mut InMemoryUnitOfWork, today: Date) -> ArrearsView {
    uow.run(
        |tx| {
            let (leases, ledgers, tracking) = tx.rent_posting();
            let view = arrears(
                &RepositoryLeaseTerms(&*leases),
                &*ledgers,
                &*tracking,
                &FixedClock::new(today),
            )?;
            Ok((view, Vec::<()>::new()))
        },
        &[],
    )
    .unwrap()
}

fn write_off_on(
    uow: &mut InMemoryUnitOfWork,
    lease_id: LeaseId,
    amount: Money,
) -> Result<LedgerEntryId, AppError> {
    uow.run(
        |tx| {
            let (leases, ledgers) = tx.parts();
            let id = write_off(
                &RepositoryLeaseTerms(&*leases),
                ledgers,
                &FixedClock::new(TODAY),
                lease_id,
                amount,
                "tenant left the country",
            )?;
            Ok((id, Vec::<()>::new()))
        },
        &[],
    )
}

fn seed_pending(uow: &mut InMemoryUnitOfWork, lease_id: LeaseId, start: Date, balance: Money) {
    uow.run(
        |tx| {
            let (_, _, tracking) = tx.rent_posting();
            tracking.put(
                lease_id,
                LeaseTracking::Pending {
                    tracking_start: start,
                    opening_balance: balance,
                },
            )?;
            Ok(((), Vec::<()>::new()))
        },
        &[],
    )
    .unwrap();
}

fn listed(rows: &[ArrearsRow]) -> Vec<LeaseId> {
    rows.iter().map(|row| row.lease_id).collect()
}

/// One lease, due on the 1st, billed 2026-03..2026-06 at ₪4,000: charges 1..=4.
fn lease_owing_four_months() -> InMemoryUnitOfWork {
    let mut uow = InMemoryUnitOfWork::new();
    add_active_lease(
        &mut uow,
        LeaseSpec {
            id: 1,
            start: date!(2026 - 03 - 01),
            end: date!(2027 - 02 - 28),
            due_day: 1,
            rent: 400_000,
        },
    );
    assert_eq!(post_rent(&mut uow, TODAY), 4);
    uow
}

#[test]
fn arrears_view_matches_hand_computed_fixture_ledger() {
    let mut uow = InMemoryUnitOfWork::new();
    for spec in [
        LeaseSpec {
            id: 1,
            start: date!(2026 - 03 - 01),
            end: date!(2027 - 02 - 28),
            due_day: 1,
            rent: 400_000,
        },
        LeaseSpec {
            id: 2,
            start: date!(2026 - 05 - 01),
            end: date!(2027 - 04 - 30),
            due_day: 15,
            rent: 300_000,
        },
        LeaseSpec {
            id: 3,
            start: date!(2026 - 04 - 01),
            end: date!(2027 - 03 - 31),
            due_day: 1,
            rent: 250_000,
        },
        LeaseSpec {
            id: 4,
            start: date!(2026 - 01 - 01),
            end: date!(2026 - 12 - 31),
            due_day: 1,
            rent: 300_000,
        },
    ] {
        add_active_lease(&mut uow, spec);
    }
    // Lease 4 tracks from 2026-04-01 with ₪5,000 owed for March: entry 1.
    on_ledger(&mut uow, lease(4), |ledger| {
        ledger.post_opening_balance(date!(2026 - 04 - 01), shekels(500_000), None)
    })
    .unwrap();
    // Lease 1: 2026-03..06 = charges 1..4; lease 2: 2026-05..06 = charges 1..2;
    // lease 3: 2026-04..06 = charges 1..3; lease 4: 2026-04..06 = charges 2..4.
    assert_eq!(post_rent(&mut uow, TODAY), 12);

    // Lease 1: ₪6,000 pays March (₪4,000) and ₪2,000 of April; then a ₪500 repair charge.
    on_ledger(&mut uow, lease(1), |ledger| {
        ledger.record_payment(date!(2026 - 04 - 03), shekels(600_000), None)?;
        ledger.add_adjustment(date!(2026 - 05 - 15), shekels(50_000), "broken boiler")
    })
    .unwrap();
    // Lease 2: May paid, the payment reversed (bounced), then ₪1,000 paid on May.
    on_ledger(&mut uow, lease(2), |ledger| {
        let paid = ledger.record_payment(date!(2026 - 05 - 14), shekels(300_000), None)?;
        ledger.reverse(paid, date!(2026 - 05 - 20), Some("bounced".to_owned()))?;
        ledger.record_payment(date!(2026 - 06 - 01), shekels(100_000), None)
    })
    .unwrap();
    // Lease 3: ₪10,000 against ₪7,500 owed leaves ₪2,500 Credit and nothing open.
    on_ledger(&mut uow, lease(3), |ledger| {
        ledger.record_payment(date!(2026 - 06 - 02), shekels(1_000_000), None)
    })
    .unwrap();
    // Lease 4: payment 5 (₪2,000) reversed by entry 6, then payment 7 (₪4,000) pays ₪4,000 of
    // the ₪5,000 opening balance, leaving ₪1,000 of it and all three rents open.
    on_ledger(&mut uow, lease(4), |ledger| {
        let paid = ledger.record_payment(date!(2026 - 04 - 10), shekels(200_000), None)?;
        ledger.reverse(paid, date!(2026 - 04 - 20), Some("bounced".to_owned()))?;
        ledger.record_payment(date!(2026 - 05 - 05), shekels(400_000), None)
    })
    .unwrap();
    // Lease 5 starts after rent was posted: its ₪4,200 opening balance for April is still only
    // Pending, with no ledger.
    add_active_lease(
        &mut uow,
        LeaseSpec {
            id: 5,
            start: date!(2026 - 02 - 01),
            end: date!(2027 - 01 - 31),
            due_day: 10,
            rent: 350_000,
        },
    );
    seed_pending(&mut uow, lease(5), date!(2026 - 05 - 01), shekels(420_000));

    let expected_arrears = vec![
        ArrearsRow {
            lease_id: lease(1),
            overdue: vec![
                // April rent, due 2026-04-01: 30 (Apr) + 31 (May) + 9 = 70
                overdue(2, "2026-04", 200_000, 70),
                // May rent, due 2026-05-01: 31 (May) + 9 = 40
                overdue(3, "2026-05", 400_000, 40),
                // repair Adjustment dated 2026-05-15 sorts under May, due 2026-05-01: 40
                overdue(6, "2026-05", 50_000, 40),
                // June rent, due 2026-06-01: 10 - 1 = 9
                overdue(4, "2026-06", 400_000, 9),
            ],
        },
        ArrearsRow {
            lease_id: lease(2),
            overdue: vec![
                // May rent, due 2026-05-15: 16 (rest of May) + 10 = 26;
                // June rent is due 2026-06-15, after today, so it is not listed
                overdue(1, "2026-05", 200_000, 26),
            ],
        },
        ArrearsRow {
            lease_id: lease(4),
            overdue: vec![
                // opening balance covers March (2026-04-01 - 1 day), due 2026-03-01:
                // ₪5,000 - ₪4,000 = ₪1,000 left; 31 (Mar) + 30 (Apr) + 31 (May) + 9 = 101
                overdue(1, "2026-03", 100_000, 101),
                // April rent, due 2026-04-01: 30 + 31 + 9 = 70
                overdue(2, "2026-04", 300_000, 70),
                // May rent, due 2026-05-01: 31 + 9 = 40
                overdue(3, "2026-05", 300_000, 40),
                // June rent, due 2026-06-01: 9
                overdue(4, "2026-06", 300_000, 9),
            ],
        },
        ArrearsRow {
            lease_id: lease(5),
            overdue: vec![OverdueCharge {
                charge_id: None,
                // tracking start 2026-05-01 - 1 day = 2026-04-30, so April, due 2026-04-10:
                // 20 (rest of April) + 31 (May) + 10 = 61
                period: period("2026-04"),
                outstanding: shekels(420_000),
                aging_days: 61,
            }],
        },
    ];
    assert_eq!(
        arrears_on(&mut uow, TODAY),
        ArrearsView {
            arrears: expected_arrears,
            in_credit: vec![InCreditRow {
                lease_id: lease(3),
                credit: shekels(250_000),
            }],
        }
    );
}

#[test]
fn lease_started_two_years_ago_with_opening_balance_zero_shows_no_arrears() {
    let mut uow = InMemoryUnitOfWork::new();
    add_active_lease(
        &mut uow,
        LeaseSpec {
            id: 7,
            start: date!(2024 - 12 - 01),
            end: date!(2027 - 11 - 30),
            due_day: 10,
            rent: 450_000,
        },
    );
    // Tracking starts today, the 1st, so only 2026-12 is billed; it is due on the 10th, so
    // nothing posted on or after tracking start is overdue yet.
    let today = date!(2026 - 12 - 01);
    on_ledger(&mut uow, lease(7), |ledger| {
        ledger.post_opening_balance(today, shekels(0), None)
    })
    .unwrap();

    assert_eq!(post_rent(&mut uow, today), 1);

    let ledger = uow.ledger(lease(7)).unwrap();
    let past_rent = ledger
        .entries()
        .iter()
        .filter(|entry| entry.kind() == EntryKind::RentCharge)
        .filter(|entry| entry.period().is_some_and(|p| p.first_day() < today))
        .count();
    assert_eq!(past_rent, 0);
    assert_eq!(arrears_on(&mut uow, today).arrears, vec![]);
}

#[test]
fn inv_b9_full_write_off_removes_lease_from_arrears() {
    let mut uow = lease_owing_four_months();

    assert_eq!(
        write_off_on(&mut uow, lease(1), shekels(1_600_000)),
        Err(AppError::Billing(BillingError::LeaseNotEnded))
    );
    assert_eq!(listed(&arrears_on(&mut uow, TODAY).arrears), vec![lease(1)]);

    uow.run(
        |tx| {
            let (leases, _) = tx.parts();
            Ok(((), end_lease(leases, lease(1), TODAY)?))
        },
        &[],
    )
    .unwrap();
    // Four months at ₪4,000 = ₪16,000, the whole Outstanding.
    write_off_on(&mut uow, lease(1), shekels(1_600_000)).unwrap();

    assert_eq!(arrears_on(&mut uow, TODAY).arrears, vec![]);
    assert_eq!(uow.ledger(lease(1)).unwrap().credit(), Ok(shekels(0)));
}

#[test]
fn deposit_transfer_pays_only_open_charges_oldest_first_and_is_capped_at_outstanding() {
    let mut uow = InMemoryUnitOfWork::new();
    add_active_lease(
        &mut uow,
        LeaseSpec {
            id: 1,
            start: date!(2026 - 04 - 01),
            end: date!(2027 - 03 - 31),
            due_day: 1,
            rent: 400_000,
        },
    );
    // Charges 1..3 = 2026-04..06; payment 4 pays April in full.
    assert_eq!(post_rent(&mut uow, TODAY), 3);
    on_ledger(&mut uow, lease(1), |ledger| {
        ledger.record_payment(date!(2026 - 04 - 01), shekels(400_000), None)
    })
    .unwrap();
    let allocations_to_april = |uow: &InMemoryUnitOfWork| {
        uow.ledger(lease(1))
            .unwrap()
            .allocations()
            .iter()
            .filter(|allocation| allocation.charge_entry() == entry(1))
            .count()
    };
    let april_before = allocations_to_april(&uow);

    on_ledger(&mut uow, lease(1), |ledger| {
        ledger.post_deposit_transfer(shekels(150_000), TODAY)
    })
    .unwrap();

    assert_eq!(allocations_to_april(&uow), april_before);
    let expected = vec![ArrearsRow {
        lease_id: lease(1),
        overdue: vec![
            // May: ₪4,000 - ₪1,500 transferred; due 2026-05-01: 31 + 9 = 40
            overdue(2, "2026-05", 250_000, 40),
            // June untouched; due 2026-06-01: 9
            overdue(3, "2026-06", 400_000, 9),
        ],
    }];
    assert_eq!(arrears_on(&mut uow, TODAY).arrears, expected);

    assert_eq!(
        on_ledger(&mut uow, lease(1), |ledger| {
            ledger.post_deposit_transfer(shekels(650_001), TODAY)
        }),
        Err(AppError::Billing(BillingError::ExceedsOutstanding {
            amount: shekels(650_001),
            outstanding: shekels(650_000),
        }))
    );
    assert_eq!(arrears_on(&mut uow, TODAY).arrears, expected);
}
