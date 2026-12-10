use time::Date;

use crate::application::AppError;
use crate::billing::domain::{AllocationKind, BillingError, LeaseLedger, LeaseTracking};
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::{LeaseId, LedgerEntryId, Money, RentPeriod};

use super::ports::{LeaseLedgerRepository, LeaseTrackingRepository, LeaseTrackingRepositoryError};
use super::tracking_start::apply_pending_opening_balance;

/// Money received for a lease, as the landlord enters it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub date: Date,
    pub amount: Money,
    pub payer: Option<String>,
}

/// The part of a payment applied to one charge. `period` is `None` for an opening balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaymentAllocation {
    pub charge_id: LedgerEntryId,
    pub period: Option<RentPeriod>,
    pub amount: Money,
}

/// How a payment settles a lease's open charges, oldest first, and what is left as Credit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentSplit {
    pub allocations: Vec<PaymentAllocation>,
    pub credit: Money,
}

/// What recording `payment` would do, computed by the same path `record_lease_payment` takes;
/// nothing is stored (INV-B12: refused on a Held or not yet billed lease).
pub fn preview_payment(
    terms: &dyn LeaseTermsQuery,
    ledgers: &dyn LeaseLedgerRepository,
    tracking: &dyn LeaseTrackingRepository,
    lease_id: LeaseId,
    payment: Payment,
    today: Date,
) -> Result<PaymentSplit, AppError> {
    let mut scratch = ScratchTracking(tracking.get(lease_id)?);
    let ledger = open_ledger(terms, ledgers, &mut scratch, lease_id, &payment, today)?;
    let (_, split) = pay(&ledger, payment)?;
    Ok(split)
}

/// Records `payment` against the lease's oldest open charges and returns how it was split
/// (INV-B12: refused on a Held or not yet billed lease). A Pending opening balance is written
/// first and its record removed, in the same unit of work.
pub fn record_lease_payment(
    terms: &dyn LeaseTermsQuery,
    ledgers: &mut dyn LeaseLedgerRepository,
    tracking: &mut dyn LeaseTrackingRepository,
    lease_id: LeaseId,
    payment: Payment,
    today: Date,
) -> Result<PaymentSplit, AppError> {
    let ledger = open_ledger(terms, &*ledgers, tracking, lease_id, &payment, today)?;
    let (paid, split) = pay(&ledger, payment)?;
    ledgers.save(paid)?;
    Ok(split)
}

fn open_ledger(
    terms: &dyn LeaseTermsQuery,
    ledgers: &dyn LeaseLedgerRepository,
    tracking: &mut dyn LeaseTrackingRepository,
    lease_id: LeaseId,
    payment: &Payment,
    today: Date,
) -> Result<LeaseLedger, AppError> {
    if tracking.get(lease_id)? == Some(LeaseTracking::Held) {
        return Err(BillingError::LeaseNeedsTrackingStart.into());
    }
    let billed = terms
        .leases_to_post(today)?
        .iter()
        .any(|lease| lease.lease_id == lease_id);
    if !billed {
        return Err(BillingError::LeaseNotBilledYet.into());
    }
    let mut ledger = ledgers
        .get(lease_id)?
        .unwrap_or_else(|| LeaseLedger::new(lease_id, payment.amount.currency()));
    apply_pending_opening_balance(&mut ledger, tracking, lease_id)?;
    Ok(ledger)
}

fn pay(ledger: &LeaseLedger, payment: Payment) -> Result<(LeaseLedger, PaymentSplit), AppError> {
    let mut paid = ledger.clone();
    let payment_id = paid.record_payment(payment.date, payment.amount, payment.payer)?;
    let allocations = paid.allocations()[ledger.allocations().len()..]
        .iter()
        .filter(|record| record.kind() == AllocationKind::Applied)
        .map(|record| PaymentAllocation {
            charge_id: record.charge_entry(),
            period: period_of(&paid, record.charge_entry()),
            amount: record.amount(),
        })
        .collect();
    let credit = paid.unallocated(payment_id)?;
    Ok((
        paid,
        PaymentSplit {
            allocations,
            credit,
        },
    ))
}

fn period_of(ledger: &LeaseLedger, entry_id: LedgerEntryId) -> Option<RentPeriod> {
    ledger
        .entries()
        .iter()
        .find(|entry| entry.id() == entry_id)
        .and_then(|entry| entry.period())
}

/// A copy of one lease's tracking record, so a preview can apply a Pending opening balance
/// without removing the stored record.
struct ScratchTracking(Option<LeaseTracking>);

impl LeaseTrackingRepository for ScratchTracking {
    fn get(&self, _: LeaseId) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError> {
        Ok(self.0)
    }

    fn put(
        &mut self,
        _: LeaseId,
        tracking: LeaseTracking,
    ) -> Result<(), LeaseTrackingRepositoryError> {
        self.0 = Some(tracking);
        Ok(())
    }

    fn remove(&mut self, _: LeaseId) -> Result<(), LeaseTrackingRepositoryError> {
        self.0 = None;
        Ok(())
    }

    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::application::contract::{InMemoryTenants, KnownUnits};
    use crate::application::InMemoryUnitOfWork;
    use crate::billing::application::fake_tracking::FakeLeaseTracking;
    use crate::billing::domain::EntryKind;
    use crate::leasing::application::{
        activate_due_leases, draft_lease, sign_lease, RepositoryLeaseTerms,
    };
    use crate::leasing::domain::NewLease;
    use crate::shared::{Currency, DateRange, FixedClock, MoneyError, TenantId, UnitId};

    const TERM_START: Date = date!(2026 - 01 - 01);
    const TODAY: Date = date!(2026 - 03 - 10);

    fn lease_id() -> LeaseId {
        LeaseId::from_raw(1)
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

    fn paying(minor: i64) -> Payment {
        Payment {
            date: TODAY,
            amount: shekels(minor),
            payer: Some("Invented Payer".into()),
        }
    }

    fn draft(uow: &mut InMemoryUnitOfWork, active: bool) {
        uow.run(
            |tx| {
                let (leases, _) = tx.parts();
                let (unit_id, tenant_id) = (UnitId::from_raw(10), TenantId::from_raw(100));
                draft_lease(
                    leases,
                    &KnownUnits::new([unit_id]),
                    &InMemoryTenants::with_ids([tenant_id]),
                    NewLease {
                        id: lease_id(),
                        unit_id,
                        tenant_ids: vec![tenant_id],
                        term: DateRange::new(TERM_START, date!(2026 - 12 - 31)).unwrap(),
                        rent: shekels(450_000),
                        due_day: 1,
                        deposit: shekels(0),
                    },
                )?;
                let mut events = Vec::new();
                if active {
                    sign_lease(leases, lease_id(), TERM_START)?;
                    events = activate_due_leases(leases, &FixedClock::new(TERM_START))?.events;
                }
                Ok(((), events))
            },
            &[],
        )
        .unwrap();
    }

    fn active_with(build: impl FnOnce(&mut LeaseLedger)) -> InMemoryUnitOfWork {
        let mut uow = InMemoryUnitOfWork::new();
        draft(&mut uow, true);
        let mut ledger = LeaseLedger::new(lease_id(), ils());
        build(&mut ledger);
        uow.run(
            |tx| {
                tx.parts().1.save(ledger)?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();
        uow
    }

    fn preview(
        uow: &mut InMemoryUnitOfWork,
        tracking: &FakeLeaseTracking,
        payment: Payment,
    ) -> Result<PaymentSplit, AppError> {
        uow.run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                let split = preview_payment(
                    &RepositoryLeaseTerms(leases),
                    &*ledgers,
                    tracking,
                    lease_id(),
                    payment,
                    TODAY,
                )?;
                Ok((split, Vec::<()>::new()))
            },
            &[],
        )
    }

    fn record(
        uow: &mut InMemoryUnitOfWork,
        tracking: &mut FakeLeaseTracking,
        payment: Payment,
    ) -> Result<PaymentSplit, AppError> {
        uow.run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                let split = record_lease_payment(
                    &RepositoryLeaseTerms(leases),
                    ledgers,
                    tracking,
                    lease_id(),
                    payment,
                    TODAY,
                )?;
                Ok((split, Vec::<()>::new()))
            },
            &[],
        )
    }

    fn kinds(uow: &InMemoryUnitOfWork) -> Vec<EntryKind> {
        uow.ledger(lease_id())
            .map(|ledger| ledger.entries().iter().map(|entry| entry.kind()).collect())
            .unwrap_or_default()
    }

    fn entry(id: u64) -> LedgerEntryId {
        LedgerEntryId::from_raw(id)
    }

    #[test]
    fn preview_equals_what_is_saved_on_a_part_paid_ledger() {
        let mut uow = active_with(|ledger| {
            ledger
                .post_opening_balance(TERM_START, shekels(100_000), None)
                .unwrap();
            ledger
                .post_rent_charge(period("2026-01"), TERM_START, shekels(450_000))
                .unwrap();
            ledger
                .post_rent_charge(period("2026-02"), date!(2026 - 02 - 01), shekels(450_000))
                .unwrap();
            ledger
                .record_payment(date!(2026 - 02 - 05), shekels(200_000), None)
                .unwrap();
        });
        let before = uow.ledger(lease_id()).cloned();
        let mut tracking = FakeLeaseTracking::default();

        let previewed = preview(&mut uow, &tracking, paying(600_000)).unwrap();
        assert_eq!(uow.ledger(lease_id()).cloned(), before);
        let saved = record(&mut uow, &mut tracking, paying(600_000)).unwrap();

        assert_eq!(previewed, saved);
        assert_eq!(
            saved.allocations,
            [
                PaymentAllocation {
                    charge_id: entry(2),
                    period: Some(period("2026-01")),
                    amount: shekels(350_000),
                },
                PaymentAllocation {
                    charge_id: entry(3),
                    period: Some(period("2026-02")),
                    amount: shekels(250_000),
                },
            ]
        );
        assert_eq!(saved.credit, shekels(0));
        assert_eq!(kinds(&uow).last(), Some(&EntryKind::Payment));
    }

    #[test]
    fn a_positive_opening_balance_is_settled_without_a_period_and_the_rest_is_credit() {
        let mut uow = active_with(|ledger| {
            ledger
                .post_opening_balance(TERM_START, shekels(100_000), None)
                .unwrap();
        });

        let split = record(&mut uow, &mut FakeLeaseTracking::default(), paying(150_000)).unwrap();

        assert_eq!(
            split.allocations,
            [PaymentAllocation {
                charge_id: entry(1),
                period: None,
                amount: shekels(100_000),
            }]
        );
        let saved = uow.ledger(lease_id()).unwrap();
        assert_eq!(split.credit, saved.unallocated(entry(2)).unwrap());
        assert_eq!(split.credit, shekels(50_000));
    }

    #[test]
    fn earlier_payments_allocations_are_not_part_of_the_split() {
        let mut uow = active_with(|ledger| {
            ledger
                .post_rent_charge(period("2026-01"), TERM_START, shekels(450_000))
                .unwrap();
            ledger
                .record_payment(date!(2026 - 01 - 05), shekels(100_000), None)
                .unwrap();
        });

        let split = record(&mut uow, &mut FakeLeaseTracking::default(), paying(50_000)).unwrap();

        assert_eq!(
            split.allocations,
            [PaymentAllocation {
                charge_id: entry(1),
                period: Some(period("2026-01")),
                amount: shekels(50_000),
            }]
        );
    }

    #[test]
    fn a_payment_on_a_pending_lease_writes_the_opening_balance_first_and_drops_the_record() {
        let mut uow = InMemoryUnitOfWork::new();
        draft(&mut uow, true);
        let mut tracking = FakeLeaseTracking::default();
        let pending = LeaseTracking::Pending {
            tracking_start: date!(2026 - 03 - 01),
            opening_balance: shekels(80_000),
        };
        tracking.put(lease_id(), pending).unwrap();

        let previewed = preview(&mut uow, &tracking, paying(50_000)).unwrap();
        assert_eq!(tracking.get(lease_id()), Ok(Some(pending)));
        assert_eq!(uow.ledger(lease_id()), None);

        let saved = record(&mut uow, &mut tracking, paying(50_000)).unwrap();

        assert_eq!(previewed, saved);
        assert_eq!(kinds(&uow), [EntryKind::OpeningBalance, EntryKind::Payment]);
        assert_eq!(tracking.get(lease_id()), Ok(None));
    }

    #[test]
    fn inv_b12_held_lease_refuses_payment() {
        let mut uow = InMemoryUnitOfWork::new();
        draft(&mut uow, true);
        let mut tracking = FakeLeaseTracking::holding([lease_id()]);
        let refused = Err(BillingError::LeaseNeedsTrackingStart.into());

        assert_eq!(preview(&mut uow, &tracking, paying(10_000)), refused);
        assert_eq!(record(&mut uow, &mut tracking, paying(10_000)), refused);
        assert_eq!(uow.ledger(lease_id()), None);
        assert_eq!(tracking.get(lease_id()), Ok(Some(LeaseTracking::Held)));
    }

    #[test]
    fn inv_b12_unbilled_lease_refuses_payment() {
        let mut uow = InMemoryUnitOfWork::new();
        draft(&mut uow, false);
        let mut tracking = FakeLeaseTracking::default();
        let pending = LeaseTracking::Pending {
            tracking_start: TERM_START,
            opening_balance: shekels(80_000),
        };
        tracking.put(lease_id(), pending).unwrap();
        let refused = Err(BillingError::LeaseNotBilledYet.into());

        assert_eq!(preview(&mut uow, &tracking, paying(10_000)), refused);
        assert_eq!(record(&mut uow, &mut tracking, paying(10_000)), refused);
        assert_eq!(uow.ledger(lease_id()), None);
        assert_eq!(tracking.get(lease_id()), Ok(Some(pending)));
    }

    #[test]
    fn a_payment_in_another_currency_is_refused() {
        let mut uow = active_with(|ledger| {
            ledger
                .post_rent_charge(period("2026-01"), TERM_START, shekels(450_000))
                .unwrap();
        });
        let usd = Currency::new("USD").unwrap();
        let dollars = Payment {
            amount: Money::new(10_000, usd, usd).unwrap(),
            ..paying(0)
        };

        assert_eq!(
            record(&mut uow, &mut FakeLeaseTracking::default(), dollars),
            Err(BillingError::from(MoneyError::CurrencyMismatch {
                expected: ils(),
                found: usd,
            })
            .into())
        );
        assert_eq!(kinds(&uow), [EntryKind::RentCharge]);
    }

    #[test]
    fn a_zero_or_too_early_payment_is_refused_by_the_ledger() {
        let mut uow = active_with(|ledger| {
            ledger
                .post_opening_balance(date!(2026 - 02 - 01), shekels(0), None)
                .unwrap();
        });
        let mut tracking = FakeLeaseTracking::default();
        let too_early = Payment {
            date: date!(2026 - 01 - 31),
            ..paying(10_000)
        };

        assert_eq!(
            record(&mut uow, &mut tracking, paying(0)),
            Err(BillingError::NonPositivePayment(shekels(0)).into())
        );
        assert_eq!(
            record(&mut uow, &mut tracking, too_early),
            Err(BillingError::DatedBeforeOpeningBalance {
                date: date!(2026 - 01 - 31),
                opening: date!(2026 - 02 - 01),
            }
            .into())
        );
        assert_eq!(kinds(&uow), [EntryKind::OpeningBalance]);
    }
}
