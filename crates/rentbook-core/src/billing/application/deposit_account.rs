use time::Date;

use crate::application::AppError;
use crate::billing::domain::{DeductionKind, DepositAccount, DepositEntry, DepositEntryId};
use crate::leasing::application::{DepositTerms, LeaseTermsQuery, SettlementStart};
use crate::shared::{DocumentId, LeaseId, Money};

use super::ports::DepositAccountRepository;

/// One entry of a lease's deposit account, in the order it was recorded. A reversal can never be
/// undone, so only the other lines say whether they can.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepositLine {
    Hold {
        entry_id: DepositEntryId,
        amount: Money,
        received_on: Date,
        reversed: bool,
        can_undo: bool,
    },
    HoldReversal {
        entry_id: DepositEntryId,
        reverses: DepositEntryId,
        on: Date,
    },
    Deduction {
        entry_id: DepositEntryId,
        kind: DeductionKind,
        amount: Money,
        on: Date,
        note: Option<String>,
        evidence: Vec<DocumentId>,
        reversed: bool,
        can_undo: bool,
    },
    Refund {
        entry_id: DepositEntryId,
        amount: Money,
        paid_on: Date,
        note: Option<String>,
        reversed: bool,
        can_undo: bool,
    },
    DeductionReversal {
        entry_id: DepositEntryId,
        reverses: DepositEntryId,
        on: Date,
    },
    RefundReversal {
        entry_id: DepositEntryId,
        reverses: DepositEntryId,
        on: Date,
    },
}

/// The deposit agreed for a lease, how much of it is held and how much is still to come.
/// `can_settle` says whether the lease allows a Deduction or Refund today (INV-B26), whatever
/// is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepositView {
    pub agreed: Money,
    pub held: Money,
    pub still_to_come: Money,
    pub can_settle: bool,
    pub lines: Vec<DepositLine>,
}

/// A lease's deposit account as it stands; a lease with no deposit received yet reads as empty
/// (INV-B20: writes nothing). `today` comes from the caller's Clock.
pub fn deposit_view(
    terms: &dyn LeaseTermsQuery,
    deposits: &dyn DepositAccountRepository,
    lease_id: LeaseId,
    today: Date,
) -> Result<DepositView, AppError> {
    let (terms, account) = open_account(terms, deposits, lease_id)?;
    view(&terms, deposits, &account, today)
}

/// Records deposit money received for a lease (INV-B15 to INV-B17, INV-B19). `today` comes from
/// the caller's Clock.
pub fn record_deposit_hold(
    terms: &dyn LeaseTermsQuery,
    deposits: &mut dyn DepositAccountRepository,
    lease_id: LeaseId,
    amount: Money,
    received_on: Date,
    today: Date,
) -> Result<DepositView, AppError> {
    let (terms, mut account) = open_account(terms, &*deposits, lease_id)?;
    account.record_hold(terms.agreed, terms.draft, amount, received_on, today)?;
    deposits.save(account.clone())?;
    view(&terms, &*deposits, &account, today)
}

/// Undoes a Hold recorded by mistake by appending its reversal, dated `today` (INV-B18).
pub fn reverse_deposit_hold(
    terms: &dyn LeaseTermsQuery,
    deposits: &mut dyn DepositAccountRepository,
    lease_id: LeaseId,
    entry_id: DepositEntryId,
    today: Date,
) -> Result<DepositView, AppError> {
    let (terms, mut account) = open_account(terms, &*deposits, lease_id)?;
    account.reverse_hold(entry_id, today)?;
    deposits.save(account.clone())?;
    view(&terms, &*deposits, &account, today)
}

pub(super) fn open_account(
    terms: &dyn LeaseTermsQuery,
    deposits: &dyn DepositAccountRepository,
    lease_id: LeaseId,
) -> Result<(DepositTerms, DepositAccount), AppError> {
    let terms = terms
        .deposit_terms(lease_id)?
        .ok_or(AppError::LeaseNotFound(lease_id))?;
    let account = deposits
        .get(lease_id)?
        .unwrap_or_else(|| DepositAccount::new(lease_id, terms.agreed.currency()));
    Ok((terms, account))
}

/// Whether the deposit may be settled on `today` (INV-B26).
pub(super) fn settlement_allowed(start: SettlementStart, today: Date) -> bool {
    match start {
        SettlementStart::Never => false,
        SettlementStart::AtOnce => true,
        SettlementStart::MoveOut(move_out) => move_out <= today,
    }
}

/// Reads evidence for Deductions only, so an account without one never asks for any.
pub(super) fn view(
    terms: &DepositTerms,
    deposits: &dyn DepositAccountRepository,
    account: &DepositAccount,
    today: Date,
) -> Result<DepositView, AppError> {
    Ok(DepositView {
        agreed: terms.agreed,
        held: account.held()?,
        still_to_come: account.still_to_come(terms.agreed)?,
        can_settle: settlement_allowed(terms.settlement, today),
        lines: account
            .entries()
            .iter()
            .map(|entry| line(deposits, account, entry))
            .collect::<Result<_, _>>()?,
    })
}

fn line(
    deposits: &dyn DepositAccountRepository,
    account: &DepositAccount,
    entry: &DepositEntry,
) -> Result<DepositLine, AppError> {
    let entry_id = entry.id();
    let reversed = account.is_reversed(entry_id);
    let can_undo = account.can_be_undone(entry_id);
    Ok(match entry {
        DepositEntry::DepositHold(hold) => DepositLine::Hold {
            entry_id,
            amount: hold.amount,
            received_on: hold.received_on,
            reversed,
            can_undo,
        },
        DepositEntry::DepositHoldReversal(reversal) => DepositLine::HoldReversal {
            entry_id,
            reverses: reversal.reverses,
            on: reversal.on,
        },
        DepositEntry::Deduction(deduction) => DepositLine::Deduction {
            entry_id,
            kind: deduction.kind,
            amount: deduction.amount,
            on: deduction.on,
            note: deduction.note.clone(),
            evidence: deposits.evidence_of(account.lease_id(), entry_id)?,
            reversed,
            can_undo,
        },
        DepositEntry::Refund(refund) => DepositLine::Refund {
            entry_id,
            amount: refund.amount,
            paid_on: refund.paid_on,
            note: refund.note.clone(),
            reversed,
            can_undo,
        },
        DepositEntry::DeductionReversal(reversal) => DepositLine::DeductionReversal {
            entry_id,
            reverses: reversal.reverses,
            on: reversal.on,
        },
        DepositEntry::RefundReversal(reversal) => DepositLine::RefundReversal {
            entry_id,
            reverses: reversal.reverses,
            on: reversal.on,
        },
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::macros::date;

    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenDeposits};
    use crate::billing::application::DepositAccountRepositoryError;
    use crate::billing::domain::DepositError;
    use crate::leasing::application::{LeaseStanding, LeaseToPost};
    use crate::shared::Currency;

    const TODAY: Date = date!(2026 - 12 - 10);
    const AGREED: i64 = 900_000;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn lease(raw: u64) -> LeaseId {
        LeaseId::from_raw(raw)
    }

    fn entry(raw: u64) -> DepositEntryId {
        DepositEntryId::from_raw(raw)
    }

    /// Leasing as deposits see it: the agreed deposit and Draft flag of every known lease.
    struct Terms(Vec<DepositTerms>);

    impl Terms {
        fn signed() -> Self {
            Self(vec![DepositTerms {
                lease_id: lease(1),
                agreed: shekels(AGREED),
                draft: false,
                settlement: SettlementStart::Never,
            }])
        }

        fn draft() -> Self {
            Self(vec![DepositTerms {
                lease_id: lease(1),
                agreed: shekels(AGREED),
                draft: true,
                settlement: SettlementStart::Never,
            }])
        }
    }

    impl LeaseTermsQuery for Terms {
        fn leases_to_post(&self, _today: Date) -> Result<Vec<LeaseToPost>, AppError> {
            Ok(Vec::new())
        }

        fn lease_standing(&self, _lease_id: LeaseId) -> Result<Option<LeaseStanding>, AppError> {
            Ok(None)
        }

        fn deposit_terms(&self, lease_id: LeaseId) -> Result<Option<DepositTerms>, AppError> {
            Ok(self
                .0
                .iter()
                .find(|terms| terms.lease_id == lease_id)
                .cloned())
        }
    }

    /// These tests record only Holds, so asking for evidence is itself a failure.
    fn no_deductions_here() -> DepositAccountRepositoryError {
        DepositAccountRepositoryError::Storage("evidence was asked for".into())
    }

    #[derive(Default)]
    struct Deposits {
        stored: BTreeMap<LeaseId, DepositAccount>,
        saves: usize,
    }

    impl DepositAccountRepository for Deposits {
        fn get(
            &self,
            lease_id: LeaseId,
        ) -> Result<Option<DepositAccount>, DepositAccountRepositoryError> {
            Ok(self.stored.get(&lease_id).cloned())
        }

        fn save(&mut self, account: DepositAccount) -> Result<(), DepositAccountRepositoryError> {
            self.saves += 1;
            self.stored.insert(account.lease_id(), account);
            Ok(())
        }

        fn add_evidence(
            &mut self,
            _: LeaseId,
            _: DepositEntryId,
            _: &[DocumentId],
        ) -> Result<(), DepositAccountRepositoryError> {
            Err(no_deductions_here())
        }

        fn evidence_of(
            &self,
            _: LeaseId,
            _: DepositEntryId,
        ) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
            Err(no_deductions_here())
        }

        fn deductions_proved_by(
            &self,
            _: DocumentId,
        ) -> Result<Vec<(LeaseId, DepositEntryId)>, DepositAccountRepositoryError> {
            Err(no_deductions_here())
        }

        fn live_evidence(&self) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
            Err(no_deductions_here())
        }

        fn remove_evidence(&mut self, _: DocumentId) -> Result<(), DepositAccountRepositoryError> {
            Err(no_deductions_here())
        }
    }

    fn record(
        terms: &Terms,
        deposits: &mut Deposits,
        amount: i64,
        received_on: Date,
    ) -> Result<DepositView, AppError> {
        record_deposit_hold(
            terms,
            deposits,
            lease(1),
            shekels(amount),
            received_on,
            TODAY,
        )
    }

    fn refused(error: DepositError) -> Result<DepositView, AppError> {
        Err(AppError::Deposit(error))
    }

    #[test]
    fn a_fresh_lease_holds_nothing_and_the_whole_agreed_deposit_is_still_to_come() {
        let view = deposit_view(&Terms::signed(), &Deposits::default(), lease(1), TODAY).unwrap();

        assert_eq!(
            view,
            DepositView {
                agreed: shekels(AGREED),
                held: shekels(0),
                still_to_come: shekels(AGREED),
                can_settle: false,
                lines: Vec::new(),
            }
        );
    }

    #[test]
    fn a_recorded_hold_is_saved_and_shown_in_the_view() {
        let terms = Terms::signed();
        let mut deposits = Deposits::default();

        let recorded = record(&terms, &mut deposits, 300_000, date!(2026 - 12 - 01)).unwrap();
        let read = deposit_view(&terms, &deposits, lease(1), TODAY).unwrap();

        assert_eq!(recorded, read);
        assert_eq!(deposits.saves, 1);
        assert_eq!(read.held, shekels(300_000));
        assert_eq!(read.still_to_come, shekels(600_000));
        assert_eq!(
            read.lines,
            vec![DepositLine::Hold {
                entry_id: entry(1),
                amount: shekels(300_000),
                received_on: date!(2026 - 12 - 01),
                reversed: false,
                can_undo: true,
            }]
        );
    }

    #[test]
    fn a_reversed_hold_frees_its_amount_so_the_agreed_deposit_can_be_held_exactly() {
        let terms = Terms::signed();
        let mut deposits = Deposits::default();
        record(&terms, &mut deposits, 400_000, TODAY).unwrap();

        let reversed = reverse_deposit_hold(&terms, &mut deposits, lease(1), entry(1), TODAY);
        let full = record(&terms, &mut deposits, AGREED, TODAY).unwrap();

        assert_eq!(reversed.unwrap().held, shekels(0));
        assert_eq!(full.held, shekels(AGREED));
        assert_eq!(full.still_to_come, shekels(0));
        assert_eq!(
            full.lines,
            vec![
                DepositLine::Hold {
                    entry_id: entry(1),
                    amount: shekels(400_000),
                    received_on: TODAY,
                    reversed: true,
                    can_undo: false,
                },
                DepositLine::HoldReversal {
                    entry_id: entry(2),
                    reverses: entry(1),
                    on: TODAY,
                },
                DepositLine::Hold {
                    entry_id: entry(3),
                    amount: shekels(AGREED),
                    received_on: TODAY,
                    reversed: false,
                    can_undo: true,
                },
            ]
        );
    }

    #[test]
    fn refused_holds_save_nothing() {
        let signed = Terms::signed();
        let mut deposits = Deposits::default();
        record(&signed, &mut deposits, 500_000, TODAY).unwrap();

        let cases = [
            (
                record(&Terms::draft(), &mut deposits, 100_000, TODAY),
                DepositError::HoldOnDraftLease,
            ),
            (
                record(&signed, &mut deposits, 400_001, TODAY),
                DepositError::HoldExceedsAgreed,
            ),
            (
                record(&signed, &mut deposits, 0, TODAY),
                DepositError::NonPositiveHold,
            ),
            (
                record(&signed, &mut deposits, 100_000, date!(2026 - 12 - 11)),
                DepositError::HoldReceivedInFuture,
            ),
        ];

        for (result, error) in cases {
            assert_eq!(result, refused(error));
        }
        assert_eq!(deposits.saves, 1);
        assert_eq!(
            deposit_view(&signed, &deposits, lease(1), TODAY)
                .unwrap()
                .held,
            shekels(500_000)
        );
    }

    #[test]
    fn a_hold_cannot_be_reversed_twice_and_the_refusal_saves_nothing() {
        let terms = Terms::signed();
        let mut deposits = Deposits::default();
        record(&terms, &mut deposits, 300_000, TODAY).unwrap();
        reverse_deposit_hold(&terms, &mut deposits, lease(1), entry(1), TODAY).unwrap();

        let again = reverse_deposit_hold(&terms, &mut deposits, lease(1), entry(1), TODAY);
        let of_reversal = reverse_deposit_hold(&terms, &mut deposits, lease(1), entry(2), TODAY);
        let unknown = reverse_deposit_hold(&terms, &mut deposits, lease(1), entry(9), TODAY);

        assert_eq!(again, refused(DepositError::DepositHoldAlreadyReversed));
        assert_eq!(
            of_reversal,
            refused(DepositError::CannotReverseDepositReversal)
        );
        assert_eq!(unknown, refused(DepositError::UnknownDepositEntry));
        assert_eq!(deposits.saves, 2);
    }

    #[test]
    fn an_unknown_lease_is_not_found_by_every_deposit_use_case() {
        let terms = Terms::signed();
        let mut deposits = Deposits::default();
        let missing = Err(AppError::LeaseNotFound(lease(42)));

        assert_eq!(deposit_view(&terms, &deposits, lease(42), TODAY), missing);
        assert_eq!(
            record_deposit_hold(&terms, &mut deposits, lease(42), shekels(1), TODAY, TODAY),
            missing
        );
        assert_eq!(
            reverse_deposit_hold(&terms, &mut deposits, lease(42), entry(1), TODAY),
            missing
        );
        assert_eq!(deposits.saves, 0);
    }

    #[test]
    fn inv_b20_reading_the_deposit_view_writes_nothing() {
        let terms = Terms::signed();
        let mut deposits = Deposits::default();
        record(&terms, &mut deposits, 300_000, TODAY).unwrap();
        let stored = deposits.stored.clone();

        let first = deposit_view(&terms, &deposits, lease(1), TODAY).unwrap();
        let second = deposit_view(&terms, &deposits, lease(1), TODAY).unwrap();

        assert_eq!(first, second);
        assert_eq!(deposits.saves, 1);
        assert_eq!(deposits.stored, stored);
    }

    #[test]
    fn inv_b20_viewing_a_lease_with_no_deposit_creates_no_account() {
        let deposits = Deposits::default();

        deposit_view(&Terms::signed(), &deposits, lease(1), TODAY).unwrap();

        assert!(deposits.stored.is_empty());
        assert_eq!(deposits.saves, 0);
    }

    #[test]
    fn a_storage_fault_surfaces_as_a_storage_error_from_every_deposit_use_case() {
        let terms = Terms::signed();

        assert_eq!(
            deposit_view(&terms, &BrokenDeposits, lease(1), TODAY),
            Err(storage_fault())
        );
        assert_eq!(
            record_deposit_hold(
                &terms,
                &mut BrokenDeposits,
                lease(1),
                shekels(1),
                TODAY,
                TODAY
            ),
            Err(storage_fault())
        );
        assert_eq!(
            reverse_deposit_hold(&terms, &mut BrokenDeposits, lease(1), entry(1), TODAY),
            Err(storage_fault())
        );
    }
}
