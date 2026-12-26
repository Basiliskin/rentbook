use time::macros::date;
use time::Date;

use crate::application::contract::document_on;
use crate::application::{AppError, InMemoryUnitOfWork, UnitOfWorkTransaction};
use crate::billing::domain::{
    DepositAccount, DepositEntry, DepositEntryId, LeaseLedger, LeaseTracking,
};
use crate::leasing::application::RepositoryLeaseTerms;
use crate::leasing::domain::{Lease, NewLease};
use crate::shared::{
    Currency, DateRange, DocumentId, FixedClock, LeaseId, Money, RentPeriod, TenantId, UnitId,
};

use super::{
    arrears, record_deduction, record_refund, reverse_settlement, ArrearsView, DepositView,
    NewDeduction, NewDeductionKind, NewRefund, SettlementStores,
};

pub(crate) const TODAY: Date = date!(2026 - 12 - 10);
pub(crate) const MOVE_OUT: Date = date!(2026 - 12 - 01);
pub(crate) const HELD: i64 = 600_000;
pub(crate) const RENT: i64 = 450_000;

pub(crate) fn lease_id() -> LeaseId {
    LeaseId::from_raw(1)
}

pub(crate) fn shekels(minor: i64) -> Money {
    let ils = Currency::new("ILS").unwrap();
    Money::new(minor, ils, ils).unwrap()
}

pub(crate) fn entry(raw: u64) -> DepositEntryId {
    DepositEntryId::from_raw(raw)
}

pub(crate) fn document(raw: u64) -> DocumentId {
    DocumentId::from_raw(raw)
}

fn terms(raw: u64, start: Date, end: Date) -> NewLease {
    NewLease {
        id: LeaseId::from_raw(raw),
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(start, end).unwrap(),
        rent: shekels(RENT),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days: None,
    }
}

pub(crate) fn draft_lease(start: Date, end: Date) -> Lease {
    Lease::draft(terms(1, start, end)).unwrap()
}

pub(crate) fn signed_lease(start: Date, end: Date) -> Lease {
    let mut lease = draft_lease(start, end);
    lease.sign().unwrap();
    lease
}

pub(crate) fn active_lease(start: Date, end: Date) -> Lease {
    let mut lease = signed_lease(start, end);
    lease.activate(start).unwrap();
    lease
}

pub(crate) fn ended_lease(move_out: Date) -> Lease {
    let mut lease = active_lease(date!(2026 - 01 - 01), date!(2026 - 12 - 31));
    lease.end(move_out).unwrap();
    lease
}

pub(crate) fn cancelled_lease() -> Lease {
    let mut lease = signed_lease(date!(2027 - 01 - 01), date!(2027 - 12 - 31));
    lease.cancel(TODAY).unwrap();
    lease
}

pub(crate) fn renewed_lease() -> Lease {
    let mut lease = active_lease(date!(2026 - 01 - 01), date!(2026 - 11 - 30));
    let renewal = Lease::draft_renewal(
        &lease,
        terms(2, date!(2026 - 12 - 01), date!(2027 - 11 - 30)),
    )
    .unwrap();
    lease.end_for_renewal(&renewal).unwrap();
    lease
}

/// Everything a settlement can change, to compare before and after a refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stored {
    pub deposit: DepositAccount,
    pub ledger: Option<LeaseLedger>,
    pub tracking: Option<LeaseTracking>,
    pub evidence: Vec<(DepositEntryId, Vec<DocumentId>)>,
    pub documents: Vec<DocumentId>,
}

/// One lease with money held and the Documents 1 to 3 stored, in an in-memory unit of work.
pub(crate) struct SettledLease(InMemoryUnitOfWork);

impl SettledLease {
    pub fn holding(lease: Lease) -> Self {
        let mut world = Self(InMemoryUnitOfWork::new());
        world
            .change(|tx| {
                tx.parts().0.insert(lease)?;
                let agreed = shekels(900_000);
                let mut account = DepositAccount::new(lease_id(), agreed.currency());
                account.record_hold(agreed, false, shekels(HELD), date!(2026 - 01 - 05), TODAY)?;
                tx.deposits().0.save(account)?;
                for raw in 1..=3 {
                    tx.documents().0.save(&document_on(raw, Vec::new()))?;
                }
                Ok(())
            })
            .unwrap();
        world
    }

    pub fn ended() -> Self {
        Self::holding(ended_lease(MOVE_OUT))
    }

    /// Ended with one month of rent owed for each of `months`.
    pub fn owing(months: &[&str]) -> Self {
        let mut world = Self::ended();
        world.change_ledger(|ledger| {
            for month in months {
                let period = RentPeriod::parse(month).unwrap();
                ledger
                    .post_rent_charge(period, period.first_day(), shekels(RENT))
                    .unwrap();
            }
        });
        world
    }

    pub fn change<T>(
        &mut self,
        command: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.0.run(|tx| Ok((command(tx)?, Vec::<()>::new())), &[])
    }

    pub fn change_ledger(&mut self, change: impl FnOnce(&mut LeaseLedger)) {
        self.change(|tx| {
            let ledgers = tx.parts().1;
            let mut ledger = ledgers
                .get(lease_id())?
                .unwrap_or_else(|| LeaseLedger::new(lease_id(), shekels(0).currency()));
            change(&mut ledger);
            Ok(ledgers.save(ledger)?)
        })
        .unwrap();
    }

    pub fn track(&mut self, tracking: LeaseTracking) {
        self.change(|tx| Ok(tx.rent_posting().2.put(lease_id(), tracking)?))
            .unwrap();
    }

    pub fn settle<T>(
        &mut self,
        use_case: impl FnOnce(SettlementStores<'_>) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.change(|tx| {
            let (deposits, ledgers, tracking, leases, documents) = tx.deposit_settlement();
            use_case(SettlementStores {
                terms: &RepositoryLeaseTerms(leases),
                deposits,
                ledgers,
                tracking,
                documents,
            })
        })
    }

    pub fn deduct(
        &mut self,
        kind: NewDeductionKind,
        minor: i64,
        on: Date,
        evidence: &[u64],
    ) -> Result<DepositView, AppError> {
        let deduction = deduction(kind, minor, on, evidence);
        self.settle(|stores| record_deduction(stores, lease_id(), deduction, TODAY))
    }

    pub fn refund(&mut self, minor: i64, paid_on: Date) -> Result<DepositView, AppError> {
        let refund = NewRefund {
            amount: shekels(minor),
            paid_on,
            note: None,
        };
        self.settle(|stores| record_refund(stores, lease_id(), refund, TODAY))
    }

    pub fn undo(&mut self, raw: u64) -> Result<DepositView, AppError> {
        self.settle(|stores| reverse_settlement(stores, lease_id(), entry(raw), TODAY))
    }

    pub fn arrears(&mut self) -> ArrearsView {
        self.settle(|stores| {
            arrears(
                stores.terms,
                &*stores.ledgers,
                &*stores.tracking,
                &FixedClock::new(TODAY),
            )
        })
        .unwrap()
    }

    pub fn live_evidence(&mut self) -> Vec<DocumentId> {
        self.change(|tx| Ok(tx.deposits().0.live_evidence()?))
            .unwrap()
    }

    pub fn stored(&mut self) -> Stored {
        self.change(|tx| {
            let (deposits, ledgers, tracking, _, documents) = tx.deposit_settlement();
            let deposit = deposits.get(lease_id())?.unwrap();
            let mut evidence = Vec::new();
            for entry in deposit.entries() {
                if matches!(entry, DepositEntry::Deduction(_)) {
                    evidence.push((entry.id(), deposits.evidence_of(lease_id(), entry.id())?));
                }
            }
            let mut stored = Vec::new();
            for raw in 1..=3 {
                stored.extend(documents.get(document(raw))?.map(|found| found.id()));
            }
            Ok(Stored {
                deposit,
                ledger: ledgers.get(lease_id())?,
                tracking: tracking.get(lease_id())?,
                evidence,
                documents: stored,
            })
        })
        .unwrap()
    }

    pub fn ledger(&mut self) -> LeaseLedger {
        self.stored().ledger.unwrap()
    }
}

pub(crate) fn deduction(
    kind: NewDeductionKind,
    minor: i64,
    on: Date,
    evidence: &[u64],
) -> NewDeduction {
    NewDeduction {
        kind,
        amount: shekels(minor),
        on,
        note: None,
        evidence: evidence.iter().copied().map(document).collect(),
    }
}
