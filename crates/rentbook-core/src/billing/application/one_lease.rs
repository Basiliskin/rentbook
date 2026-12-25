use time::macros::date;
use time::Date;

use crate::application::contract::{InMemoryTenants, KnownUnits};
use crate::application::{AppError, InMemoryUnitOfWork};
use crate::billing::domain::{LeaseLedger, LeaseTracking};
use crate::leasing::application::{
    activate_due_leases, draft_lease, end_lease, sign_lease, LeaseTermsQuery, RepositoryLeaseTerms,
};
use crate::leasing::domain::{LeasingEvent, NewLease};
use crate::shared::{Currency, DateRange, FixedClock, LeaseId, Money, TenantId, UnitId};

use super::ports::{LeaseLedgerRepository, LeaseTrackingRepository};
use super::{
    arrears, lease_ledger_view, post_due_rent, record_lease_payment, ArrearsView, LedgerView,
    Payment,
};

pub(crate) const TERM_START: Date = date!(2026 - 01 - 01);
pub(crate) const RENT_MINOR: i64 = 450_000;

pub(crate) fn lease_id() -> LeaseId {
    LeaseId::from_raw(1)
}

pub(crate) fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

pub(crate) fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

/// One lease in an in-memory unit of work, so a refused use case leaves nothing staged behind.
pub(crate) struct OneLease(InMemoryUnitOfWork);

impl OneLease {
    pub fn draft(due_day: u8) -> Self {
        let mut uow = InMemoryUnitOfWork::new();
        uow.run(
            |tx| {
                let (unit_id, tenant_id) = (UnitId::from_raw(10), TenantId::from_raw(100));
                draft_lease(
                    tx.parts().0,
                    &KnownUnits::new([unit_id]),
                    &InMemoryTenants::with_ids([tenant_id]),
                    NewLease {
                        id: lease_id(),
                        unit_id,
                        tenant_ids: vec![tenant_id],
                        term: DateRange::new(TERM_START, date!(2026 - 12 - 31)).unwrap(),
                        rent: shekels(RENT_MINOR),
                        due_day,
                        deposit: shekels(0),
                        notice_days: None,
                    },
                )?;
                Ok(((), Vec::<LeasingEvent>::new()))
            },
            &[],
        )
        .unwrap();
        Self(uow)
    }

    pub fn active(due_day: u8) -> Self {
        let mut lease = Self::draft(due_day);
        lease
            .0
            .run(
                |tx| {
                    let leases = tx.parts().0;
                    sign_lease(leases, lease_id(), TERM_START)?;
                    let events = activate_due_leases(leases, &FixedClock::new(TERM_START))?.events;
                    Ok(((), events))
                },
                &[],
            )
            .unwrap();
        lease
    }

    pub fn end(&mut self, actual_end: Date) {
        self.0
            .run(
                |tx| Ok(((), end_lease(tx.parts().0, lease_id(), actual_end)?)),
                &[],
            )
            .unwrap();
    }

    /// Runs one Billing use case in its own unit of work.
    pub fn run<T>(
        &mut self,
        use_case: impl FnOnce(
            &dyn LeaseTermsQuery,
            &mut dyn LeaseLedgerRepository,
            &mut dyn LeaseTrackingRepository,
        ) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.0.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let value = use_case(&RepositoryLeaseTerms(leases), ledgers, tracking)?;
                Ok((value, Vec::<LeasingEvent>::new()))
            },
            &[],
        )
    }

    pub fn track(&mut self, record: LeaseTracking) {
        self.run(|_, _, tracking| Ok(tracking.put(lease_id(), record)?))
            .unwrap();
    }

    pub fn tracking(&mut self) -> Option<LeaseTracking> {
        self.run(|_, _, tracking| Ok(tracking.get(lease_id())?))
            .unwrap()
    }

    pub fn store_ledger(&mut self, build: impl FnOnce(&mut LeaseLedger)) {
        let mut ledger = LeaseLedger::new(lease_id(), ils());
        build(&mut ledger);
        self.run(|_, ledgers, _| Ok(ledgers.save(ledger)?)).unwrap();
    }

    pub fn ledger(&self) -> Option<LeaseLedger> {
        self.0.ledger(lease_id()).cloned()
    }

    pub fn post_rent(&mut self, today: Date) -> usize {
        self.run(|terms, ledgers, tracking| {
            post_due_rent(terms, ledgers, tracking, &FixedClock::new(today))
        })
        .unwrap()
    }

    pub fn pay(&mut self, minor: i64, today: Date) {
        let payment = Payment {
            date: today,
            amount: shekels(minor),
            payer: None,
        };
        self.run(|terms, ledgers, tracking| {
            record_lease_payment(terms, ledgers, tracking, lease_id(), payment, today)
        })
        .unwrap();
    }

    pub fn view(&mut self) -> LedgerView {
        self.run(|terms, ledgers, tracking| {
            lease_ledger_view(terms, &*ledgers, &*tracking, lease_id(), ils())
        })
        .unwrap()
    }

    pub fn arrears(&mut self, today: Date) -> ArrearsView {
        self.run(|terms, ledgers, tracking| {
            arrears(terms, &*ledgers, &*tracking, &FixedClock::new(today))
        })
        .unwrap()
    }
}
