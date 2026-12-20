use std::collections::{BTreeMap, HashSet};

use time::Date;

use crate::application::AppError;
use crate::billing::domain::{opening_balance_period, LeaseLedger};
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::{Clock, LeaseId, LedgerEntryId, Money, RentPeriod};

use super::ports::{LeaseLedgerRepository, LeaseTrackingRepository};

/// What the Arrears screen shows: leases owing money past a due date, and, apart from them,
/// leases holding credit with nothing overdue. Credit is never netted against overdue charges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrearsView {
    pub arrears: Vec<ArrearsRow>,
    pub in_credit: Vec<InCreditRow>,
}

/// One lease that still owes money past a due date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrearsRow {
    pub lease_id: LeaseId,
    pub overdue: Vec<OverdueCharge>,
}

/// A Charge still owed after its due date; `aging_days` counts the days since that date.
/// `charge_id` is None for a Pending opening balance, which has no ledger entry yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueCharge {
    pub charge_id: Option<LedgerEntryId>,
    pub period: RentPeriod,
    pub outstanding: Money,
    pub aging_days: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InCreditRow {
    pub lease_id: LeaseId,
    pub credit: Money,
}

/// The Arrears view as of today: rows in LeaseId order, charges oldest first, a lease's Pending
/// opening balance before its ledger charges. A Pending opening balance counts only when it is
/// positive and its lease is billed. A ledger or Pending record whose lease Leasing does not
/// know fails the whole view, so a debtor is never silently dropped. Reading writes nothing.
pub fn arrears(
    terms: &dyn LeaseTermsQuery,
    ledgers: &dyn LeaseLedgerRepository,
    tracking: &dyn LeaseTrackingRepository,
    clock: &dyn Clock,
) -> Result<ArrearsView, AppError> {
    let today = clock.today();
    let mut overdue_by_lease = pending_overdue_charges(terms, tracking, today)?;
    let mut in_credit = Vec::new();
    for ledger in ledgers.all()? {
        let lease_id = ledger.lease_id();
        let standing = terms
            .lease_standing(lease_id)?
            .ok_or(AppError::LeaseNotFound(lease_id))?;
        let overdue = overdue_charges(&ledger, standing.due_day, today)?;
        if !overdue.is_empty() {
            overdue_by_lease
                .entry(lease_id)
                .or_default()
                .extend(overdue);
        } else if !overdue_by_lease.contains_key(&lease_id) {
            let credit = ledger.credit()?;
            if credit.is_positive() {
                in_credit.push(InCreditRow { lease_id, credit });
            }
        }
    }
    Ok(ArrearsView {
        arrears: overdue_by_lease
            .into_iter()
            .map(|(lease_id, overdue)| ArrearsRow { lease_id, overdue })
            .collect(),
        in_credit,
    })
}

fn pending_overdue_charges(
    terms: &dyn LeaseTermsQuery,
    tracking: &dyn LeaseTrackingRepository,
    today: Date,
) -> Result<BTreeMap<LeaseId, Vec<OverdueCharge>>, AppError> {
    let mut overdue = BTreeMap::new();
    let pending = tracking.pending_opening_balances()?;
    if pending.is_empty() {
        return Ok(overdue);
    }
    let billed: HashSet<LeaseId> = terms
        .leases_to_post(today)?
        .into_iter()
        .map(|lease| lease.lease_id)
        .collect();
    for (lease_id, tracking_start, opening_balance) in pending {
        let standing = terms
            .lease_standing(lease_id)?
            .ok_or(AppError::LeaseNotFound(lease_id))?;
        if !billed.contains(&lease_id) || !opening_balance.is_positive() {
            continue;
        }
        let period = opening_balance_period(tracking_start)?;
        let due = period.due_date(standing.due_day)?;
        if today > due {
            overdue.insert(
                lease_id,
                vec![OverdueCharge {
                    charge_id: None,
                    period,
                    outstanding: opening_balance,
                    aging_days: (today - due).whole_days(),
                }],
            );
        }
    }
    Ok(overdue)
}

fn overdue_charges(
    ledger: &LeaseLedger,
    due_day: u8,
    today: Date,
) -> Result<Vec<OverdueCharge>, AppError> {
    let mut overdue = Vec::new();
    for charge in ledger.open_charges()? {
        let due = charge.period().due_date(due_day)?;
        if today > due {
            overdue.push(OverdueCharge {
                charge_id: Some(charge.charge_id()),
                period: charge.period(),
                outstanding: charge.outstanding(),
                aging_days: (today - due).whole_days(),
            });
        }
    }
    Ok(overdue)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::macros::date;

    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenLeases, BrokenLedgers};
    use crate::billing::application::fake_tracking::FakeLeaseTracking;
    use crate::billing::application::LedgerRepositoryError;
    use crate::billing::domain::LeaseTracking;
    use crate::leasing::application::RepositoryLeaseTerms;
    use crate::leasing::application::{DepositTerms, LeaseStanding, LeaseToPost};
    use crate::shared::{Currency, FixedClock};

    /// Leasing as Billing sees it: every known lease and the leases billed today.
    struct Terms {
        known: Vec<LeaseStanding>,
        billed: Vec<LeaseId>,
    }

    impl LeaseTermsQuery for Terms {
        fn leases_to_post(&self, _today: Date) -> Result<Vec<LeaseToPost>, AppError> {
            Ok(self
                .known
                .iter()
                .filter(|standing| self.billed.contains(&standing.lease_id))
                .map(|standing| LeaseToPost {
                    lease_id: standing.lease_id,
                    currency: ils(),
                    due_day: standing.due_day,
                    rents: Vec::new(),
                })
                .collect())
        }

        fn lease_standing(&self, lease_id: LeaseId) -> Result<Option<LeaseStanding>, AppError> {
            Ok(self
                .known
                .iter()
                .find(|standing| standing.lease_id == lease_id)
                .cloned())
        }
        fn deposit_terms(&self, _lease_id: LeaseId) -> Result<Option<DepositTerms>, AppError> {
            Ok(None)
        }
    }

    /// Every lease known and billed.
    fn billed(known: Vec<LeaseStanding>) -> Terms {
        let billed = known.iter().map(|standing| standing.lease_id).collect();
        Terms { known, billed }
    }

    #[derive(Default)]
    struct Ledgers(BTreeMap<LeaseId, LeaseLedger>);

    impl LeaseLedgerRepository for Ledgers {
        fn get(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError> {
            Ok(self.0.get(&lease_id).cloned())
        }

        fn save(&mut self, ledger: LeaseLedger) -> Result<(), LedgerRepositoryError> {
            self.0.insert(ledger.lease_id(), ledger);
            Ok(())
        }

        fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError> {
            Ok(self.0.values().cloned().collect())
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

    fn entry(raw: u64) -> Option<LedgerEntryId> {
        Some(LedgerEntryId::from_raw(raw))
    }

    fn lease(raw: u64) -> LeaseId {
        LeaseId::from_raw(raw)
    }

    fn standing(raw: u64, due_day: u8) -> LeaseStanding {
        LeaseStanding {
            lease_id: lease(raw),
            due_day,
            ended: false,
        }
    }

    fn ledgers(list: Vec<LeaseLedger>) -> Ledgers {
        Ledgers(
            list.into_iter()
                .map(|ledger| (ledger.lease_id(), ledger))
                .collect(),
        )
    }

    fn pending(records: &[(u64, Date, i64)]) -> FakeLeaseTracking {
        FakeLeaseTracking(
            records
                .iter()
                .map(|(raw, tracking_start, minor)| {
                    (
                        lease(*raw),
                        LeaseTracking::Pending {
                            tracking_start: *tracking_start,
                            opening_balance: shekels(*minor),
                        },
                    )
                })
                .collect(),
        )
    }

    fn view_on(
        terms: &Terms,
        ledgers: &Ledgers,
        tracking: &FakeLeaseTracking,
        today: Date,
    ) -> Result<ArrearsView, AppError> {
        arrears(terms, ledgers, tracking, &FixedClock::new(today))
    }

    fn arrears_on(
        terms: &Terms,
        ledgers: &Ledgers,
        today: Date,
    ) -> Result<Vec<ArrearsRow>, AppError> {
        view_on(terms, ledgers, &FakeLeaseTracking::default(), today).map(|view| view.arrears)
    }

    fn ledger_with_rent(raw: u64, periods: &[(&str, Date)]) -> LeaseLedger {
        let mut ledger = LeaseLedger::new(lease(raw), ils());
        for (month, due) in periods {
            ledger
                .post_rent_charge(period(month), *due, shekels(400_000))
                .unwrap();
        }
        ledger
    }

    fn in_credit(rows: &[(u64, i64)]) -> Vec<InCreditRow> {
        rows.iter()
            .map(|(raw, minor)| InCreditRow {
                lease_id: lease(*raw),
                credit: shekels(*minor),
            })
            .collect()
    }

    #[test]
    fn ledger_of_a_lease_leasing_does_not_know_fails_the_whole_view() {
        let known = ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]);
        let orphan = ledger_with_rent(2, &[("2026-03", date!(2026 - 03 - 05))]);

        let result = arrears_on(
            &billed(vec![standing(1, 5)]),
            &ledgers(vec![known, orphan]),
            date!(2026 - 03 - 10),
        );

        assert_eq!(result, Err(AppError::LeaseNotFound(lease(2))));
    }

    #[test]
    fn charge_due_today_is_not_overdue_and_charge_due_yesterday_is_one_day_old() {
        let terms = billed(vec![standing(1, 5), standing(2, 6)]);
        let ledgers = ledgers(vec![
            ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]),
            ledger_with_rent(2, &[("2026-03", date!(2026 - 03 - 06))]),
        ]);

        let rows = arrears_on(&terms, &ledgers, date!(2026 - 03 - 06)).unwrap();

        assert_eq!(
            rows,
            vec![ArrearsRow {
                lease_id: lease(1),
                overdue: vec![OverdueCharge {
                    charge_id: entry(1),
                    period: period("2026-03"),
                    outstanding: shekels(400_000),
                    aging_days: 1,
                }],
            }]
        );
    }

    #[test]
    fn opening_balance_ages_from_the_month_before_tracking_and_adjustment_from_its_own_month() {
        let mut ledger = LeaseLedger::new(lease(1), ils());
        ledger
            .post_opening_balance(date!(2026 - 03 - 01), shekels(300_000), None)
            .unwrap();
        ledger
            .add_adjustment(date!(2026 - 03 - 08), shekels(25_000), "broken boiler")
            .unwrap();

        let rows = arrears_on(
            &billed(vec![standing(1, 5)]),
            &ledgers(vec![ledger]),
            date!(2026 - 03 - 10),
        )
        .unwrap();

        assert_eq!(
            rows,
            vec![ArrearsRow {
                lease_id: lease(1),
                overdue: vec![
                    OverdueCharge {
                        charge_id: entry(1),
                        period: period("2026-02"),
                        outstanding: shekels(300_000),
                        // due 2026-02-05; 2026-03-10 - 2026-02-05 = 23 + 10 = 33
                        aging_days: 33,
                    },
                    OverdueCharge {
                        charge_id: entry(2),
                        period: period("2026-03"),
                        outstanding: shekels(25_000),
                        // due 2026-03-05, not the entry date 2026-03-08; 10 - 5 = 5
                        aging_days: 5,
                    },
                ],
            }]
        );
    }

    #[test]
    fn overpaid_lease_with_nothing_overdue_is_in_credit_not_in_arrears() {
        let mut ledger = ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]);
        ledger
            .record_payment(date!(2026 - 03 - 02), shekels(500_000), None)
            .unwrap();
        assert_eq!(ledger.credit(), Ok(shekels(100_000)));

        let view = view_on(
            &billed(vec![standing(1, 5)]),
            &ledgers(vec![ledger]),
            &FakeLeaseTracking::default(),
            date!(2026 - 03 - 10),
        )
        .unwrap();

        assert_eq!(
            view,
            ArrearsView {
                arrears: vec![],
                // ₪5,000 paid - ₪4,000 March rent = ₪1,000
                in_credit: in_credit(&[(1, 100_000)]),
            }
        );
    }

    #[test]
    fn rows_are_in_lease_id_order_and_skip_leases_with_nothing_overdue() {
        let terms = billed(vec![standing(1, 5), standing(2, 5), standing(3, 5)]);
        let mut paid = ledger_with_rent(2, &[("2026-03", date!(2026 - 03 - 05))]);
        paid.record_payment(date!(2026 - 03 - 05), shekels(400_000), None)
            .unwrap();
        let ledgers = ledgers(vec![
            ledger_with_rent(3, &[("2026-03", date!(2026 - 03 - 05))]),
            paid,
            ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]),
        ]);

        let view = view_on(
            &terms,
            &ledgers,
            &FakeLeaseTracking::default(),
            date!(2026 - 03 - 10),
        )
        .unwrap();

        let listed: Vec<LeaseId> = view.arrears.iter().map(|row| row.lease_id).collect();
        assert_eq!(listed, vec![lease(1), lease(3)]);
        assert_eq!(view.in_credit, vec![]);
    }

    #[test]
    fn unreadable_ledgers_fail_the_view_instead_of_showing_no_debtors() {
        let result = arrears(
            &billed(vec![standing(1, 5)]),
            &BrokenLedgers,
            &FakeLeaseTracking::default(),
            &FixedClock::new(date!(2026 - 03 - 10)),
        );

        assert_eq!(result, Err(storage_fault()));
    }

    #[test]
    fn unreadable_lease_terms_fail_the_view_as_a_storage_fault_not_an_unknown_lease() {
        let owing = ledgers(vec![ledger_with_rent(
            1,
            &[("2026-03", date!(2026 - 03 - 05))],
        )]);

        let result = arrears(
            &RepositoryLeaseTerms(&BrokenLeases),
            &owing,
            &FakeLeaseTracking::default(),
            &FixedClock::new(date!(2026 - 03 - 10)),
        );

        assert_eq!(result, Err(storage_fault()));
    }

    #[test]
    fn past_due_positive_pending_balance_is_an_overdue_charge_with_no_entry_id_before_ledger_charges(
    ) {
        let tracking = pending(&[(1, date!(2026 - 03 - 01), 300_000)]);
        let ledgers = ledgers(vec![ledger_with_rent(
            1,
            &[("2026-03", date!(2026 - 03 - 05))],
        )]);

        let rows = view_on(
            &billed(vec![standing(1, 5)]),
            &ledgers,
            &tracking,
            date!(2026 - 03 - 10),
        )
        .unwrap()
        .arrears;

        assert_eq!(
            rows,
            vec![ArrearsRow {
                lease_id: lease(1),
                overdue: vec![
                    OverdueCharge {
                        charge_id: None,
                        // tracking start 2026-03-01 - 1 day = 2026-02-28, so February
                        period: period("2026-02"),
                        outstanding: shekels(300_000),
                        // due 2026-02-05; 23 + 10 = 33
                        aging_days: 33,
                    },
                    OverdueCharge {
                        charge_id: entry(1),
                        period: period("2026-03"),
                        outstanding: shekels(400_000),
                        // due 2026-03-05; 10 - 5 = 5
                        aging_days: 5,
                    },
                ],
            }]
        );
    }

    #[test]
    fn pending_balance_due_today_is_not_overdue_and_due_yesterday_is_one_day_old() {
        // Both cover February (tracking starts 2026-03-01); due on the 5th and the 6th.
        let terms = billed(vec![standing(1, 5), standing(2, 6)]);
        let tracking = pending(&[
            (1, date!(2026 - 03 - 01), 300_000),
            (2, date!(2026 - 03 - 01), 300_000),
        ]);

        let rows = view_on(
            &terms,
            &Ledgers::default(),
            &tracking,
            date!(2026 - 02 - 06),
        )
        .unwrap()
        .arrears;

        assert_eq!(
            rows,
            vec![ArrearsRow {
                lease_id: lease(1),
                overdue: vec![OverdueCharge {
                    charge_id: None,
                    period: period("2026-02"),
                    outstanding: shekels(300_000),
                    aging_days: 1,
                }],
            }]
        );
    }

    #[test]
    fn zero_or_negative_pending_balance_is_neither_overdue_nor_in_credit() {
        let tracking = pending(&[
            (1, date!(2026 - 03 - 01), 0),
            (2, date!(2026 - 03 - 01), -150_000),
        ]);

        let view = view_on(
            &billed(vec![standing(1, 5), standing(2, 5)]),
            &Ledgers::default(),
            &tracking,
            date!(2026 - 03 - 10),
        )
        .unwrap();

        assert_eq!(
            view,
            ArrearsView {
                arrears: vec![],
                in_credit: vec![],
            }
        );
    }

    #[test]
    fn draft_and_cancelled_leases_with_a_past_due_pending_balance_are_not_listed() {
        // Lease 1 is billed; lease 2 (Draft) and lease 3 (Cancelled) are known but never billed.
        let terms = Terms {
            known: vec![standing(1, 5), standing(2, 5), standing(3, 5)],
            billed: vec![lease(1)],
        };
        let tracking = pending(&[
            (1, date!(2026 - 03 - 01), 300_000),
            (2, date!(2026 - 03 - 01), 300_000),
            (3, date!(2026 - 03 - 01), 300_000),
        ]);

        let rows = view_on(
            &terms,
            &Ledgers::default(),
            &tracking,
            date!(2026 - 03 - 10),
        )
        .unwrap()
        .arrears;

        let listed: Vec<LeaseId> = rows.iter().map(|row| row.lease_id).collect();
        assert_eq!(listed, vec![lease(1)]);
    }

    #[test]
    fn pending_record_of_a_lease_leasing_does_not_know_fails_the_whole_view() {
        let tracking = pending(&[(9, date!(2026 - 03 - 01), 300_000)]);

        let result = view_on(
            &billed(vec![standing(1, 5)]),
            &Ledgers::default(),
            &tracking,
            date!(2026 - 03 - 10),
        );

        assert_eq!(result, Err(AppError::LeaseNotFound(lease(9))));
    }

    #[test]
    fn pending_balance_and_the_same_balance_once_posted_get_the_same_period_and_aging() {
        let tracking_start = date!(2027 - 01 - 01);
        let mut posted = LeaseLedger::new(lease(2), ils());
        posted
            .post_opening_balance(tracking_start, shekels(300_000), None)
            .unwrap();
        let tracking = pending(&[(1, tracking_start, 300_000)]);

        let rows = view_on(
            &billed(vec![standing(1, 5), standing(2, 5)]),
            &ledgers(vec![posted]),
            &tracking,
            date!(2027 - 01 - 10),
        )
        .unwrap()
        .arrears;

        let [pending_row, posted_row] = rows.as_slice() else {
            panic!("expected two rows, got {rows:?}");
        };
        let (pending, posted) = (&pending_row.overdue[0], &posted_row.overdue[0]);
        assert_eq!(pending.charge_id, None);
        assert_eq!(posted.charge_id, entry(1));
        // tracking start 2027-01-01 - 1 day = 2026-12-31, so December 2026
        assert_eq!(
            (pending.period, posted.period),
            (period("2026-12"), period("2026-12"))
        );
        // due 2026-12-05; 26 (rest of December) + 10 = 36
        assert_eq!((pending.aging_days, posted.aging_days), (36, 36));
        assert_eq!(pending.outstanding, posted.outstanding);
    }

    #[test]
    fn in_credit_lists_credit_only_leases_in_lease_id_order() {
        let terms = billed(vec![standing(1, 5), standing(2, 5), standing(3, 5)]);
        let overpaid = |raw: u64, paid: i64| {
            let mut ledger = ledger_with_rent(raw, &[("2026-03", date!(2026 - 03 - 05))]);
            ledger
                .record_payment(date!(2026 - 03 - 02), shekels(paid), None)
                .unwrap();
            ledger
        };
        let ledgers = ledgers(vec![
            overpaid(3, 450_000),
            overpaid(2, 400_000),
            overpaid(1, 600_000),
        ]);

        let view = view_on(
            &terms,
            &ledgers,
            &FakeLeaseTracking::default(),
            date!(2026 - 03 - 10),
        )
        .unwrap();

        assert_eq!(
            view,
            ArrearsView {
                arrears: vec![],
                // ₪6,000 - ₪4,000 = ₪2,000; lease 2 paid exactly ₪4,000 and holds no credit;
                // ₪4,500 - ₪4,000 = ₪500
                in_credit: in_credit(&[(1, 200_000), (3, 50_000)]),
            }
        );
    }

    #[test]
    fn inv_b14_reading_arrears_writes_nothing() {
        let terms = billed(vec![standing(1, 5), standing(2, 5)]);
        let tracking = pending(&[(1, date!(2026 - 03 - 01), 300_000)]);
        let ledgers = ledgers(vec![ledger_with_rent(
            2,
            &[("2026-03", date!(2026 - 03 - 05))],
        )]);
        let ledgers_before = ledgers.all().unwrap();
        let tracking_before = tracking.0.clone();

        let view = view_on(&terms, &ledgers, &tracking, date!(2026 - 03 - 10)).unwrap();

        let listed: Vec<LeaseId> = view.arrears.iter().map(|row| row.lease_id).collect();
        assert_eq!(listed, vec![lease(1), lease(2)]);
        assert_eq!(ledgers.all().unwrap(), ledgers_before);
        assert_eq!(tracking.0, tracking_before);
        assert_eq!(
            tracking.pending_opening_balances().unwrap(),
            vec![(lease(1), date!(2026 - 03 - 01), shekels(300_000))]
        );
    }
}
