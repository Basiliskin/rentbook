use std::collections::BTreeSet;

use time::Date;

use crate::application::AppError;
use crate::billing::domain::{
    BillingError, DeductionKind, DepositAccount, DepositEntry, DepositEntryId, DepositError,
};
use crate::documents::application::DocumentRepository;
use crate::leasing::application::{DepositTerms, LeaseTermsQuery, SettlementStart};
use crate::shared::{DocumentId, LeaseId, LedgerEntryId, Money};

use super::deposit_account::{open_account, settlement_allowed, view, DepositView};
use super::lease_account::open_ledger;
use super::ledger_adjustment::MAX_NOTE_CHARS;
use super::ports::{DepositAccountRepository, LeaseLedgerRepository, LeaseTrackingRepository};

/// The stores one settlement reads and changes, all from the same run.
pub struct SettlementStores<'a> {
    pub terms: &'a dyn LeaseTermsQuery,
    pub deposits: &'a mut dyn DepositAccountRepository,
    pub ledgers: &'a mut dyn LeaseLedgerRepository,
    pub tracking: &'a mut dyn LeaseTrackingRepository,
    pub documents: &'a dyn DocumentRepository,
}

/// Why the landlord keeps part of a deposit, as entered: before any Deposit Transfer exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewDeductionKind {
    UnpaidRent,
    Damage,
    Cleaning,
    Other,
}

/// A Deduction as the landlord enters it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDeduction {
    pub kind: NewDeductionKind,
    pub amount: Money,
    pub on: Date,
    pub note: Option<String>,
    pub evidence: Vec<DocumentId>,
}

/// A Refund as the landlord enters it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRefund {
    pub amount: Money,
    pub paid_on: Date,
    pub note: Option<String>,
}

/// Keeps part of the held deposit (INV-B26, INV-B27). Unpaid rent is paid down in the lease's
/// ledger by a Deposit Transfer of the same amount and date (INV-B8); every other kind needs a
/// stored Document as evidence (INV-B7). A refusal can leave writes staged, so run it in a unit
/// of work. `today` comes from the caller's Clock.
pub fn record_deduction(
    stores: SettlementStores<'_>,
    lease_id: LeaseId,
    deduction: NewDeduction,
    today: Date,
) -> Result<DepositView, AppError> {
    let (terms, mut account) = open_account(stores.terms, &*stores.deposits, lease_id)?;
    let NewDeduction {
        kind,
        amount,
        on,
        note,
        evidence,
    } = deduction;
    check_settlement(&terms, &account, amount, on, note.as_deref(), today)?;
    let evidence = checked_evidence(stores.documents, kind, evidence)?;
    let kind = match kind {
        NewDeductionKind::UnpaidRent => {
            let mut ledger = open_ledger(
                stores.terms,
                &*stores.ledgers,
                stores.tracking,
                lease_id,
                amount.currency(),
                today,
            )?;
            let deposit_transfer = ledger.post_deposit_transfer(amount, on)?;
            stores.ledgers.save(ledger)?;
            DeductionKind::UnpaidRent { deposit_transfer }
        }
        NewDeductionKind::Damage => DeductionKind::Damage,
        NewDeductionKind::Cleaning => DeductionKind::Cleaning,
        NewDeductionKind::Other => DeductionKind::Other,
    };
    let entry_id = account.record_deduction(kind, amount, on, note)?;
    stores.deposits.save(account.clone())?;
    if !evidence.is_empty() {
        stores
            .deposits
            .add_evidence(lease_id, entry_id, &evidence)?;
    }
    view(&terms, &*stores.deposits, &account, today)
}

/// Records held deposit money paid back to the tenant (INV-B26, INV-B27).
pub fn record_refund(
    stores: SettlementStores<'_>,
    lease_id: LeaseId,
    refund: NewRefund,
    today: Date,
) -> Result<DepositView, AppError> {
    let (terms, mut account) = open_account(stores.terms, &*stores.deposits, lease_id)?;
    let NewRefund {
        amount,
        paid_on,
        note,
    } = refund;
    check_settlement(&terms, &account, amount, paid_on, note.as_deref(), today)?;
    account.record_refund(amount, paid_on, note)?;
    stores.deposits.save(account.clone())?;
    view(&terms, &*stores.deposits, &account, today)
}

/// Undoes a Deduction or Refund recorded by mistake by appending its reversal, dated `today`
/// (INV-B25). For unpaid rent the Deduction's own Deposit Transfer is reversed too, so the rent
/// is owed again.
pub fn reverse_settlement(
    stores: SettlementStores<'_>,
    lease_id: LeaseId,
    entry_id: DepositEntryId,
    today: Date,
) -> Result<DepositView, AppError> {
    let (terms, mut account) = open_account(stores.terms, &*stores.deposits, lease_id)?;
    account.reverse_settlement(entry_id, today)?;
    if let Some(transfer) = paired_transfer(&account, entry_id) {
        let mut ledger = stores
            .ledgers
            .get(lease_id)?
            .ok_or(BillingError::UnknownEntry(transfer))?;
        ledger.reverse(transfer, today, None)?;
        stores.ledgers.save(ledger)?;
    }
    stores.deposits.save(account.clone())?;
    view(&terms, &*stores.deposits, &account, today)
}

/// The checks a Deduction and a Refund share.
fn check_settlement(
    terms: &DepositTerms,
    account: &DepositAccount,
    amount: Money,
    on: Date,
    note: Option<&str>,
    today: Date,
) -> Result<(), DepositError> {
    if !settlement_allowed(terms.settlement, today) {
        return Err(DepositError::SettlementNotAllowedYet);
    }
    if note.is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS) {
        return Err(DepositError::SettlementNoteTooLong);
    }
    account.check_settlement_amount(amount)?;
    if on > today {
        return Err(DepositError::SettlementInFuture);
    }
    match terms.settlement {
        SettlementStart::MoveOut(move_out) if on < move_out => {
            Err(DepositError::SettlementBeforeMoveOut)
        }
        _ => Ok(()),
    }
}

/// The evidence to store, each Document once.
fn checked_evidence(
    documents: &dyn DocumentRepository,
    kind: NewDeductionKind,
    evidence: Vec<DocumentId>,
) -> Result<Vec<DocumentId>, AppError> {
    let evidence: BTreeSet<DocumentId> = evidence.into_iter().collect();
    match kind {
        NewDeductionKind::UnpaidRent if evidence.is_empty() => return Ok(Vec::new()),
        NewDeductionKind::UnpaidRent => return Err(DepositError::EvidenceOnUnpaidRent.into()),
        NewDeductionKind::Damage | NewDeductionKind::Cleaning | NewDeductionKind::Other => {}
    }
    if evidence.is_empty() {
        return Err(DepositError::MissingEvidence.into());
    }
    for &id in &evidence {
        documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
    }
    Ok(evidence.into_iter().collect())
}

fn paired_transfer(account: &DepositAccount, entry_id: DepositEntryId) -> Option<LedgerEntryId> {
    account.entries().iter().find_map(|entry| match entry {
        DepositEntry::Deduction(deduction) if deduction.id == entry_id => match deduction.kind {
            DeductionKind::UnpaidRent { deposit_transfer } => Some(deposit_transfer),
            DeductionKind::Damage | DeductionKind::Cleaning | DeductionKind::Other => None,
        },
        _ => None,
    })
}
