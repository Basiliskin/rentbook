use time::Date;

use crate::application::AppError;
use crate::billing::domain::LeaseLedger;
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::{Clock, LeaseId, LedgerEntryId, Money, RentPeriod};

use super::ports::LeaseLedgerRepository;

/// One lease that still owes money past a due date. Credit is shown beside the overdue
/// charges and never netted against them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrearsRow {
    pub lease_id: LeaseId,
    pub overdue: Vec<OverdueCharge>,
    pub credit: Money,
}

/// A Charge still owed after its due date; `aging_days` counts the days since that date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueCharge {
    pub charge_id: LedgerEntryId,
    pub period: RentPeriod,
    pub outstanding: Money,
    pub aging_days: i64,
}

/// Every lease with a Charge still owed after its due date, as of today: rows in LeaseId
/// order, charges oldest first. A ledger whose lease Leasing does not know fails the whole
/// view, so a debtor is never silently dropped.
pub fn arrears(
    terms: &dyn LeaseTermsQuery,
    ledgers: &dyn LeaseLedgerRepository,
    clock: &dyn Clock,
) -> Result<Vec<ArrearsRow>, AppError> {
    let today = clock.today();
    let mut rows = Vec::new();
    for ledger in ledgers.all()? {
        let lease_id = ledger.lease_id();
        let standing = terms
            .lease_standing(lease_id)?
            .ok_or(AppError::LeaseNotFound(lease_id))?;
        let overdue = overdue_charges(&ledger, standing.due_day, today)?;
        if !overdue.is_empty() {
            rows.push(ArrearsRow {
                lease_id,
                overdue,
                credit: ledger.credit()?,
            });
        }
    }
    Ok(rows)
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
                charge_id: charge.charge_id(),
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
    use crate::billing::application::LedgerRepositoryError;
    use crate::leasing::application::RepositoryLeaseTerms;
    use crate::leasing::application::{LeaseStanding, LeaseToPost};
    use crate::shared::{Currency, FixedClock};

    struct Terms(Vec<LeaseStanding>);

    impl LeaseTermsQuery for Terms {
        fn leases_to_post(&self, _today: Date) -> Result<Vec<LeaseToPost>, AppError> {
            Ok(Vec::new())
        }

        fn lease_standing(&self, lease_id: LeaseId) -> Result<Option<LeaseStanding>, AppError> {
            Ok(self
                .0
                .iter()
                .find(|standing| standing.lease_id == lease_id)
                .cloned())
        }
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

    fn entry(raw: u64) -> LedgerEntryId {
        LedgerEntryId::from_raw(raw)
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

    fn arrears_on(
        terms: &Terms,
        ledgers: &Ledgers,
        today: Date,
    ) -> Result<Vec<ArrearsRow>, AppError> {
        arrears(terms, ledgers, &FixedClock::new(today))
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

    #[test]
    fn ledger_of_a_lease_leasing_does_not_know_fails_the_whole_view() {
        let known = ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]);
        let orphan = ledger_with_rent(2, &[("2026-03", date!(2026 - 03 - 05))]);

        let result = arrears_on(
            &Terms(vec![standing(1, 5)]),
            &ledgers(vec![known, orphan]),
            date!(2026 - 03 - 10),
        );

        assert_eq!(result, Err(AppError::LeaseNotFound(lease(2))));
    }

    #[test]
    fn charge_due_today_is_not_overdue_and_charge_due_yesterday_is_one_day_old() {
        let terms = Terms(vec![standing(1, 5), standing(2, 6)]);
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
                credit: shekels(0),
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
            &Terms(vec![standing(1, 5)]),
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
                credit: shekels(0),
            }]
        );
    }

    #[test]
    fn overpaid_lease_with_nothing_overdue_is_not_listed() {
        let mut ledger = ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]);
        ledger
            .record_payment(date!(2026 - 03 - 02), shekels(500_000), None)
            .unwrap();
        assert_eq!(ledger.credit(), Ok(shekels(100_000)));

        let rows = arrears_on(
            &Terms(vec![standing(1, 5)]),
            &ledgers(vec![ledger]),
            date!(2026 - 03 - 10),
        )
        .unwrap();

        assert_eq!(rows, vec![]);
    }

    #[test]
    fn rows_are_in_lease_id_order_and_skip_leases_with_nothing_overdue() {
        let terms = Terms(vec![standing(1, 5), standing(2, 5), standing(3, 5)]);
        let mut paid = ledger_with_rent(2, &[("2026-03", date!(2026 - 03 - 05))]);
        paid.record_payment(date!(2026 - 03 - 05), shekels(400_000), None)
            .unwrap();
        let ledgers = ledgers(vec![
            ledger_with_rent(3, &[("2026-03", date!(2026 - 03 - 05))]),
            paid,
            ledger_with_rent(1, &[("2026-03", date!(2026 - 03 - 05))]),
        ]);

        let rows = arrears_on(&terms, &ledgers, date!(2026 - 03 - 10)).unwrap();

        let listed: Vec<LeaseId> = rows.iter().map(|row| row.lease_id).collect();
        assert_eq!(listed, vec![lease(1), lease(3)]);
    }

    #[test]
    fn unreadable_ledgers_fail_the_view_instead_of_showing_no_debtors() {
        let result = arrears(
            &Terms(vec![standing(1, 5)]),
            &BrokenLedgers,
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
            &FixedClock::new(date!(2026 - 03 - 10)),
        );

        assert_eq!(result, Err(storage_fault()));
    }
}
