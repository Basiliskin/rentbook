use std::collections::BTreeMap;
use std::sync::Arc;

use rentbook_core::application::{AppError, UnitOfWorkTransaction};
use rentbook_core::billing::application::{
    self as use_cases, Adjustment, AdjustmentEffect, DepositLine, DepositView, LedgerLine,
    LedgerView, NewDeduction, NewDeductionKind, NewRefund, Payment, PaymentSplit, SettlementStores,
};
use rentbook_core::billing::domain::{BillingError, DeductionKind, DepositEntryId, EntryKind};
use rentbook_core::leasing::application::RepositoryLeaseTerms;
use rentbook_core::leasing::domain::LeasingEvent;
use rentbook_core::shared::{DocumentId, FixedClock, LeaseId, LedgerEntryId, Money};
use rentbook_store::SqliteUnitOfWork;
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::State;
use time::Date;

use super::join_failed;
use super::leases::{installation_money, iso_date, parse_date};
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostRentResultDto {
    pub posted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocationDto {
    pub charge_id: u64,
    pub period: Option<String>,
    pub amount: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentSplitDto {
    pub allocations: Vec<PaymentAllocationDto>,
    pub credit: i64,
}

impl From<PaymentSplit> for PaymentSplitDto {
    fn from(split: PaymentSplit) -> Self {
        Self {
            allocations: split
                .allocations
                .into_iter()
                .map(|allocation| PaymentAllocationDto {
                    charge_id: allocation.charge_id.raw(),
                    period: allocation.period.map(|period| period.to_string()),
                    amount: allocation.amount.minor(),
                })
                .collect(),
            credit: split.credit.minor(),
        }
    }
}

/// `entry_id` is what `reverse_ledger_entry` takes; a Pending opening balance has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerLineDto {
    pub entry_id: Option<u64>,
    pub kind: String,
    pub date: String,
    pub period: Option<String>,
    pub amount: i64,
    pub payer: Option<String>,
    pub pending: bool,
    pub reversed: bool,
    pub can_undo: bool,
    pub note: Option<String>,
    pub running_balance: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerViewDto {
    pub lines: Vec<LedgerLineDto>,
    pub closing_balance: i64,
}

impl From<LedgerView> for LedgerViewDto {
    fn from(view: LedgerView) -> Self {
        Self {
            lines: view.lines.into_iter().map(LedgerLineDto::from).collect(),
            closing_balance: view.closing_balance.minor(),
        }
    }
}

impl From<LedgerLine> for LedgerLineDto {
    fn from(line: LedgerLine) -> Self {
        Self {
            entry_id: line.entry_id.map(|entry_id| entry_id.raw()),
            kind: entry_kind_name(line.kind).to_owned(),
            date: iso_date(line.date),
            period: line.period.map(|period| period.to_string()),
            amount: line.amount.minor(),
            payer: line.payer,
            pending: line.pending,
            reversed: line.reversed,
            can_undo: line.can_undo,
            note: line.note,
            running_balance: line.running_balance.minor(),
        }
    }
}

/// Amounts are minor units in `currency`; `held` and `stillToCome` are computed in Rust.
/// `can_settle` says whether the lease allows a Deduction or Refund today, whatever is held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositViewDto {
    pub currency: String,
    pub agreed: i64,
    pub held: i64,
    pub still_to_come: i64,
    pub can_settle: bool,
    pub entries: Vec<DepositEntryDto>,
}

/// A Hold, Deduction or Refund has an amount and may be `reversed`; a reversal has no amount and
/// names the entry it `reverses`. Only a Deduction has a `deduction_kind` and evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositEntryDto {
    pub id: u64,
    pub kind: String,
    pub deduction_kind: Option<&'static str>,
    pub amount: Option<i64>,
    pub date: String,
    pub note: Option<String>,
    pub evidence: Vec<DepositEvidenceDto>,
    pub reversed: bool,
    pub can_undo: bool,
    pub reverses: Option<u64>,
}

/// A Document that proves a Deduction, under its current stored name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositEvidenceDto {
    pub id: u64,
    pub name: String,
}

impl DepositViewDto {
    fn new(view: DepositView, names: &BTreeMap<DocumentId, String>) -> Self {
        Self {
            currency: view.agreed.currency().as_str().to_owned(),
            agreed: view.agreed.minor(),
            held: view.held.minor(),
            still_to_come: view.still_to_come.minor(),
            can_settle: view.can_settle,
            entries: view
                .lines
                .into_iter()
                .map(|line| DepositEntryDto::new(line, names))
                .collect(),
        }
    }
}

impl DepositEntryDto {
    /// `names` holds the stored name of each evidence Document.
    pub fn new(line: DepositLine, names: &BTreeMap<DocumentId, String>) -> Self {
        match line {
            DepositLine::Hold {
                entry_id,
                amount,
                received_on,
                reversed,
                can_undo,
            } => Self {
                reversed,
                can_undo,
                ..Self::money(entry_id, "Hold", amount, received_on)
            },
            DepositLine::HoldReversal {
                entry_id,
                reverses,
                on,
            } => Self::reversal(entry_id, "HoldReversal", reverses, on),
            DepositLine::Deduction {
                entry_id,
                kind,
                amount,
                on,
                note,
                evidence,
                reversed,
                can_undo,
            } => Self {
                deduction_kind: Some(deduction_kind_name(kind)),
                note,
                evidence: evidence
                    .into_iter()
                    .map(|id| DepositEvidenceDto {
                        id: id.raw(),
                        name: names
                            .get(&id)
                            .cloned()
                            .unwrap_or_else(|| "A document no longer on file".to_owned()),
                    })
                    .collect(),
                reversed,
                can_undo,
                ..Self::money(entry_id, "Deduction", amount, on)
            },
            DepositLine::Refund {
                entry_id,
                amount,
                paid_on,
                note,
                reversed,
                can_undo,
            } => Self {
                note,
                reversed,
                can_undo,
                ..Self::money(entry_id, "Refund", amount, paid_on)
            },
            DepositLine::DeductionReversal {
                entry_id,
                reverses,
                on,
            } => Self::reversal(entry_id, "DeductionReversal", reverses, on),
            DepositLine::RefundReversal {
                entry_id,
                reverses,
                on,
            } => Self::reversal(entry_id, "RefundReversal", reverses, on),
        }
    }

    fn plain(id: DepositEntryId, kind: &str, date: Date) -> Self {
        Self {
            id: id.raw(),
            kind: kind.to_owned(),
            deduction_kind: None,
            amount: None,
            date: iso_date(date),
            note: None,
            evidence: Vec::new(),
            reversed: false,
            can_undo: false,
            reverses: None,
        }
    }

    fn money(id: DepositEntryId, kind: &str, amount: Money, date: Date) -> Self {
        Self {
            amount: Some(amount.minor()),
            ..Self::plain(id, kind, date)
        }
    }

    fn reversal(id: DepositEntryId, kind: &str, reverses: DepositEntryId, date: Date) -> Self {
        Self {
            reverses: Some(reverses.raw()),
            ..Self::plain(id, kind, date)
        }
    }
}

fn deduction_kind_name(kind: DeductionKind) -> &'static str {
    match kind {
        DeductionKind::UnpaidRent { .. } => "UnpaidRent",
        DeductionKind::Damage => "Damage",
        DeductionKind::Cleaning => "Cleaning",
        DeductionKind::Other => "Other",
    }
}

fn parse_deduction_kind(text: &str) -> Result<NewDeductionKind, CommandError> {
    match text {
        "UnpaidRent" => Ok(NewDeductionKind::UnpaidRent),
        "Damage" => Ok(NewDeductionKind::Damage),
        "Cleaning" => Ok(NewDeductionKind::Cleaning),
        "Other" => Ok(NewDeductionKind::Other),
        _ => Err(CommandError::validation("choose what the deduction is for")),
    }
}

fn entry_kind_name(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::OpeningBalance => "OpeningBalance",
        EntryKind::RentCharge => "RentCharge",
        EntryKind::Payment => "Payment",
        EntryKind::Adjustment => "Adjustment",
        EntryKind::Reversal => "Reversal",
        EntryKind::WriteOff => "WriteOff",
        EntryKind::DepositTransfer => "DepositTransfer",
    }
}

#[tauri::command]
pub async fn post_due_rent(
    session: State<'_, Arc<Session>>,
) -> Result<PostRentResultDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || post_due_rent_in(&session))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn set_tracking_start(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    tracking_start: String,
    opening_balance: Option<i64>,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || {
        set_tracking_start_in(&session, lease_id, &tracking_start, opening_balance)
    })
    .await
    .map_err(join_failed)?
}

#[tauri::command]
pub async fn preview_payment(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    amount: i64,
    date: String,
) -> Result<PaymentSplitDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || preview_payment_in(&session, lease_id, amount, &date))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn record_payment(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    amount: i64,
    date: String,
    paid_by: Option<String>,
) -> Result<PaymentSplitDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || record_payment_in(&session, lease_id, amount, &date, paid_by))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_lease_adjustment(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    owes_more: bool,
    amount: i64,
    date: String,
    note: String,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || {
        add_lease_adjustment_in(&session, lease_id, owes_more, amount, &date, &note)
    })
    .await
    .map_err(join_failed)?
}

#[tauri::command]
pub async fn reverse_ledger_entry(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    entry_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || reverse_ledger_entry_in(&session, lease_id, entry_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn write_off_lease_debt(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    amount: i64,
    reason: String,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || write_off_lease_debt_in(&session, lease_id, amount, reason))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn get_lease_ledger(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
) -> Result<LedgerViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || get_lease_ledger_in(&session, lease_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn get_lease_deposit(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
) -> Result<DepositViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || get_lease_deposit_in(&session, lease_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn record_deposit_hold(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    amount: i64,
    received_on: String,
) -> Result<DepositViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || record_deposit_hold_in(&session, lease_id, amount, &received_on))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn reverse_deposit_hold(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    entry_id: u64,
) -> Result<DepositViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || reverse_deposit_hold_in(&session, lease_id, entry_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn record_deposit_deduction(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    kind: String,
    amount: i64,
    deducted_on: String,
    note: Option<String>,
    document_ids: Vec<u64>,
) -> Result<DepositViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || {
        record_deposit_deduction_in(
            &session,
            lease_id,
            &kind,
            amount,
            &deducted_on,
            note.as_deref(),
            &document_ids,
        )
    })
    .await
    .map_err(join_failed)?
}

#[tauri::command]
pub async fn record_deposit_refund(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    amount: i64,
    paid_on: String,
    note: Option<String>,
) -> Result<DepositViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || {
        record_deposit_refund_in(&session, lease_id, amount, &paid_on, note.as_deref())
    })
    .await
    .map_err(join_failed)?
}

#[tauri::command]
pub async fn reverse_deposit_settlement(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    entry_id: u64,
) -> Result<DepositViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || reverse_deposit_settlement_in(&session, lease_id, entry_id))
        .await
        .map_err(join_failed)?
}

/// Posts every rent charge due as of the session's today; a charge already posted is not
/// posted again, so `posted` counts only new ones.
pub fn post_due_rent_in(session: &Session) -> Result<PostRentResultDto, CommandError> {
    session.with_store(|store, today| {
        let clock = FixedClock::new(today);
        let posted = store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let posted = use_cases::post_due_rent(
                    &RepositoryLeaseTerms(leases),
                    ledgers,
                    tracking,
                    &clock,
                )?;
                Ok((posted, Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(PostRentResultDto { posted })
    })
}

/// Gives a lease the migration left Held the day billing starts and the balance carried in
/// (signed minor units; none means 0). Allowed once, before the lease's ledger has any entry.
pub fn set_tracking_start_in(
    session: &Session,
    lease_id: u64,
    tracking_start: &str,
    opening_balance: Option<i64>,
) -> Result<(), CommandError> {
    let tracking_start = parse_date(tracking_start)?;
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let opening_balance =
            installation_money(opening_balance.unwrap_or(0), store.installation())?;
        store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let lease = leases
                    .get(lease_id)?
                    .ok_or(AppError::LeaseNotFound(lease_id))?;
                use_cases::set_tracking_start(
                    tracking,
                    &*ledgers,
                    lease_id,
                    lease.term().start(),
                    tracking_start,
                    opening_balance,
                    today,
                )?;
                Ok(((), Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(())
    })
}

/// How a payment of `amount` (minor units, installation currency) on `date` would be split;
/// nothing is stored.
pub fn preview_payment_in(
    session: &Session,
    lease_id: u64,
    amount: i64,
    date: &str,
) -> Result<PaymentSplitDto, CommandError> {
    let date = parse_date(date)?;
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let amount = installation_money(amount, store.installation())?;
        let payment = Payment {
            date,
            amount,
            payer: None,
        };
        let split = store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let split = use_cases::preview_payment(
                    &RepositoryLeaseTerms(leases),
                    &*ledgers,
                    &*tracking,
                    lease_id,
                    payment,
                    today,
                )?;
                Ok((split, Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(split.into())
    })
}

/// Records a payment and returns how it was split, the same split `preview_payment_in` shows.
/// A blank `paid_by` is stored as no payer.
pub fn record_payment_in(
    session: &Session,
    lease_id: u64,
    amount: i64,
    date: &str,
    paid_by: Option<String>,
) -> Result<PaymentSplitDto, CommandError> {
    let date = parse_date(date)?;
    let payer = paid_by
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let amount = installation_money(amount, store.installation())?;
        let payment = Payment {
            date,
            amount,
            payer,
        };
        let split = store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let split = use_cases::record_lease_payment(
                    &RepositoryLeaseTerms(leases),
                    ledgers,
                    tracking,
                    lease_id,
                    payment,
                    today,
                )?;
                Ok((split, Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(split.into())
    })
}

/// Records an Adjustment of `amount` (positive minor units, installation currency) that makes
/// the tenant owe more or, when `owes_more` is false, less.
pub fn add_lease_adjustment_in(
    session: &Session,
    lease_id: u64,
    owes_more: bool,
    amount: i64,
    date: &str,
    note: &str,
) -> Result<(), CommandError> {
    let date = parse_date(date)?;
    let effect = if owes_more {
        AdjustmentEffect::OwesMore
    } else {
        AdjustmentEffect::OwesLess
    };
    let note = note.trim().to_owned();
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let amount = installation_money(amount, store.installation())?;
        let adjustment = Adjustment {
            date,
            amount,
            effect,
            note,
        };
        store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                use_cases::add_lease_adjustment(
                    &RepositoryLeaseTerms(leases),
                    ledgers,
                    tracking,
                    lease_id,
                    adjustment,
                    today,
                )?;
                Ok(((), Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(())
    })
}

/// Undoes a ledger entry recorded by mistake, dated the session's today; the entry stays listed.
pub fn reverse_ledger_entry_in(
    session: &Session,
    lease_id: u64,
    entry_id: u64,
) -> Result<(), CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    let entry_id = LedgerEntryId::from_raw(entry_id);
    session.with_store(|store, today| {
        store.run(
            |tx| {
                let (leases, ledgers, _tracking) = tx.rent_posting();
                use_cases::reverse_lease_entry(
                    &RepositoryLeaseTerms(leases),
                    ledgers,
                    lease_id,
                    entry_id,
                    today,
                )?;
                Ok(((), Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(())
    })
}

/// Writes off `amount` (minor units, installation currency) of an Ended lease's debt, dated
/// the session's today.
pub fn write_off_lease_debt_in(
    session: &Session,
    lease_id: u64,
    amount: i64,
    reason: String,
) -> Result<(), CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let amount = installation_money(amount, store.installation())?;
        store.run(
            |tx| {
                let (leases, ledgers, _tracking) = tx.rent_posting();
                use_cases::write_off(
                    &RepositoryLeaseTerms(leases),
                    ledgers,
                    &FixedClock::new(today),
                    lease_id,
                    amount,
                    &reason,
                )?;
                Ok(((), Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(())
    })
}

/// A lease's ledger lines with the balance after each; nothing is stored.
pub fn get_lease_ledger_in(
    session: &Session,
    lease_id: u64,
) -> Result<LedgerViewDto, CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, _today| {
        let installation = store.installation();
        let view = store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let view = use_cases::lease_ledger_view(
                    &RepositoryLeaseTerms(leases),
                    &*ledgers,
                    &*tracking,
                    lease_id,
                    installation,
                )?;
                Ok((view, Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(view.into())
    })
}

/// A lease's agreed deposit, how much of it is held and what is still to come; nothing is stored.
pub fn get_lease_deposit_in(
    session: &Session,
    lease_id: u64,
) -> Result<DepositViewDto, CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        on_deposit(store, |tx| {
            let (deposits, leases) = tx.deposits();
            use_cases::deposit_view(&RepositoryLeaseTerms(leases), &*deposits, lease_id, today)
        })
    })
}

/// Records deposit money received on `received_on` (required) of `amount` minor units in the
/// installation currency; a date after the session's today is refused.
pub fn record_deposit_hold_in(
    session: &Session,
    lease_id: u64,
    amount: i64,
    received_on: &str,
) -> Result<DepositViewDto, CommandError> {
    let received_on = parse_date(received_on)?;
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let amount = installation_money(amount, store.installation())?;
        on_deposit(store, |tx| {
            let (deposits, leases) = tx.deposits();
            use_cases::record_deposit_hold(
                &RepositoryLeaseTerms(leases),
                deposits,
                lease_id,
                amount,
                received_on,
                today,
            )
        })
    })
}

/// Undoes a Hold recorded by mistake, dated the session's today; the Hold stays listed.
pub fn reverse_deposit_hold_in(
    session: &Session,
    lease_id: u64,
    entry_id: u64,
) -> Result<DepositViewDto, CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    let entry_id = DepositEntryId::from_raw(entry_id);
    session.with_store(|store, today| {
        on_deposit(store, |tx| {
            let (deposits, leases) = tx.deposits();
            use_cases::reverse_deposit_hold(
                &RepositoryLeaseTerms(leases),
                deposits,
                lease_id,
                entry_id,
                today,
            )
        })
    })
}

/// Keeps `amount` (minor units, installation currency) of the held deposit, dated `deducted_on`
/// (required). `document_ids` are its evidence. A blank `note` is stored as no note.
pub fn record_deposit_deduction_in(
    session: &Session,
    lease_id: u64,
    kind: &str,
    amount: i64,
    deducted_on: &str,
    note: Option<&str>,
    document_ids: &[u64],
) -> Result<DepositViewDto, CommandError> {
    let kind = parse_deduction_kind(kind)?;
    let on = parse_date(deducted_on)?;
    let lease_id = LeaseId::from_raw(lease_id);
    let evidence = document_ids
        .iter()
        .copied()
        .map(DocumentId::from_raw)
        .collect();
    session.with_store(|store, today| {
        let deduction = NewDeduction {
            kind,
            amount: installation_money(amount, store.installation())?,
            on,
            note: trimmed_note(note),
            evidence,
        };
        on_deposit(store, |tx| {
            settle(tx, |stores| {
                use_cases::record_deduction(stores, lease_id, deduction, today)
            })
            .map_err(nothing_owed_when_never_billed)
        })
    })
}

/// Records `amount` (minor units, installation currency) of the held deposit paid back to the
/// tenant on `paid_on` (required). A blank `note` is stored as no note.
pub fn record_deposit_refund_in(
    session: &Session,
    lease_id: u64,
    amount: i64,
    paid_on: &str,
    note: Option<&str>,
) -> Result<DepositViewDto, CommandError> {
    let paid_on = parse_date(paid_on)?;
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, today| {
        let refund = NewRefund {
            amount: installation_money(amount, store.installation())?,
            paid_on,
            note: trimmed_note(note),
        };
        on_deposit(store, |tx| {
            settle(tx, |stores| {
                use_cases::record_refund(stores, lease_id, refund, today)
            })
        })
    })
}

/// Undoes a Deduction or Refund recorded by mistake, dated the session's today; it stays listed.
pub fn reverse_deposit_settlement_in(
    session: &Session,
    lease_id: u64,
    entry_id: u64,
) -> Result<DepositViewDto, CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    let entry_id = DepositEntryId::from_raw(entry_id);
    session.with_store(|store, today| {
        on_deposit(store, |tx| {
            settle(tx, |stores| {
                use_cases::reverse_settlement(stores, lease_id, entry_id, today)
            })
        })
    })
}

fn settle(
    tx: &mut dyn UnitOfWorkTransaction,
    use_case: impl FnOnce(SettlementStores<'_>) -> Result<DepositView, AppError>,
) -> Result<DepositView, AppError> {
    let (deposits, ledgers, tracking, leases, documents) = tx.deposit_settlement();
    use_case(SettlementStores {
        terms: &RepositoryLeaseTerms(leases),
        deposits,
        ledgers,
        tracking,
        documents,
    })
}

fn trimmed_note(note: Option<&str>) -> Option<String> {
    note.map(str::trim)
        .filter(|note| !note.is_empty())
        .map(str::to_owned)
}

/// A lease that can be settled but was never billed was cancelled before it started, so waiting
/// for it to start would be wrong advice: it simply owes nothing.
fn nothing_owed_when_never_billed(error: AppError) -> AppError {
    match error {
        AppError::Billing(BillingError::LeaseNotBilledYet) => BillingError::NoOpenCharge.into(),
        other => other,
    }
}

/// Runs one deposit use case and reads the names of its evidence in the same run.
fn on_deposit(
    store: &mut SqliteUnitOfWork<'_>,
    work: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<DepositView, AppError>,
) -> Result<DepositViewDto, CommandError> {
    let shown = store.run(
        |tx| {
            let view = work(tx)?;
            let names = evidence_names(tx, &view)?;
            Ok((
                DepositViewDto::new(view, &names),
                Vec::<LeasingEvent>::new(),
            ))
        },
        &[],
    )?;
    Ok(shown)
}

fn evidence_names(
    tx: &mut dyn UnitOfWorkTransaction,
    view: &DepositView,
) -> Result<BTreeMap<DocumentId, String>, AppError> {
    let documents = tx.documents().0;
    let mut names = BTreeMap::new();
    for line in &view.lines {
        if let DepositLine::Deduction { evidence, .. } = line {
            for &id in evidence {
                if let Some(document) = documents.get(id)? {
                    names.insert(id, document.original_name().to_owned());
                }
            }
        }
    }
    Ok(names)
}
