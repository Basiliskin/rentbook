use std::collections::HashSet;
use std::sync::Arc;

use rentbook_core::application::{AppError, UnitOfWorkTransaction};
use rentbook_core::billing::application::{record_new_lease_tracking, LedgerLastPostedRentPeriod};
use rentbook_core::documents::application::remove_record_documents;
use rentbook_core::documents::domain::EntityKind;
use rentbook_core::leasing::application::{self as use_cases, LeaseRepository};
use rentbook_core::leasing::domain::{
    draft_term_suggestion, ending_soon, suggested_renewal_term, term_remaining,
    DraftTermSuggestion, EndReason, Lease, LeaseStatus, LeasingError, LeasingEvent, NewLease,
    TermRemaining,
};
use rentbook_core::properties::application::RepositoryUnitLookup;
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use rentbook_store::SqliteUnitOfWork;
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::State;
use time::{Date, Month};

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum LeaseDisplayStatus {
    Draft,
    Signed,
    Active,
    Ended,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseRowDto {
    pub id: u64,
    pub unit_id: u64,
    pub tenant_ids: Vec<u64>,
    pub start: String,
    pub end: String,
    pub current_rent: i64,
    pub currency: String,
    pub due_day: u8,
    pub deposit: i64,
    pub display_status: LeaseDisplayStatus,
    pub is_holdover: bool,
    pub renewal_start: Option<String>,
    pub renewal_end: Option<String>,
    pub has_pending_renewal: bool,
    pub needs_tracking_start: bool,
    pub notice_days: Option<u16>,
    pub notice_deadline: Option<String>,
    pub ending_soon: bool,
    pub term_remaining: Option<TermRemainingDto>,
}

/// Where today sits in the lease term, for the UI to word; dates are `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TermRemainingDto {
    StartsOn { start: String },
    MonthsLeft { months: u32 },
    EndsThisMonth,
    TermOver,
}

impl From<TermRemaining> for TermRemainingDto {
    fn from(value: TermRemaining) -> Self {
        match value {
            TermRemaining::StartsOn(start) => Self::StartsOn {
                start: iso_date(start),
            },
            TermRemaining::MonthsLeft(months) => Self::MonthsLeft { months },
            TermRemaining::EndsThisMonth => Self::EndsThisMonth,
            TermRemaining::TermOver => Self::TermOver,
        }
    }
}

/// What the new lease form offers for a start, as of the session's today; dates are `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftTermSuggestionDto {
    pub end_six_months: String,
    pub end_one_year: String,
    pub end_two_years: String,
    pub due_day_default: u8,
    pub started_already: bool,
    pub starts_today: bool,
    pub tracking_start_default: Option<String>,
}

impl From<DraftTermSuggestion> for DraftTermSuggestionDto {
    fn from(value: DraftTermSuggestion) -> Self {
        Self {
            end_six_months: iso_date(value.end_six_months),
            end_one_year: iso_date(value.end_one_year),
            end_two_years: iso_date(value.end_two_years),
            due_day_default: value.due_day_default,
            started_already: value.started_already,
            starts_today: value.starts_today,
            tracking_start_default: value.tracking_start_default.map(iso_date),
        }
    }
}

/// The terms a landlord enters for a new lease. Amounts are integer minor units in the
/// installation currency; dates are `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseTerms {
    pub unit_id: u64,
    pub tenant_ids: Vec<u64>,
    pub start: String,
    pub end: String,
    pub rent: i64,
    pub due_day: u8,
    pub deposit: i64,
    #[serde(default)]
    pub notice_days: Option<u16>,
}

/// A new lease's terms plus, for a lease already running before it is entered, the day billing
/// starts and the balance carried in (signed minor units: positive owed, negative credit).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftLeaseTerms {
    #[serde(flatten)]
    pub terms: LeaseTerms,
    pub tracking_start: Option<String>,
    pub opening_balance: Option<i64>,
}

impl From<LeaseTerms> for DraftLeaseTerms {
    fn from(terms: LeaseTerms) -> Self {
        Self {
            terms,
            tracking_start: None,
            opening_balance: None,
        }
    }
}

#[tauri::command]
pub async fn list_leases(
    session: State<'_, Arc<Session>>,
) -> Result<Vec<LeaseRowDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_leases_in(&session))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn draft_lease(
    session: State<'_, Arc<Session>>,
    terms: DraftLeaseTerms,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || draft_lease_in(&session, terms))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn draft_renewal(
    session: State<'_, Arc<Session>>,
    prior_lease_id: u64,
    terms: LeaseTerms,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || draft_renewal_in(&session, prior_lease_id, terms))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn sign_lease(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || sign_lease_in(&session, lease_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn cancel_lease(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || cancel_lease_in(&session, lease_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn discard_lease(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || discard_lease_in(&session, lease_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn end_lease(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    actual_end: String,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || end_lease_in(&session, lease_id, &actual_end))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn change_rent(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    effective_from: String,
    amount_minor: i64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || change_rent_in(&session, lease_id, &effective_from, amount_minor))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn set_notice_period(
    session: State<'_, Arc<Session>>,
    lease_id: u64,
    notice_days: Option<u16>,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || set_notice_period_in(&session, lease_id, notice_days))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn suggest_draft_term(
    session: State<'_, Arc<Session>>,
    start: String,
) -> Result<DraftTermSuggestionDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || suggest_draft_term_in(&session, &start))
        .await
        .map_err(join_failed)?
}

/// Refused unless the vault is open; writes nothing.
pub fn suggest_draft_term_in(
    session: &Session,
    start: &str,
) -> Result<DraftTermSuggestionDto, CommandError> {
    let today = session.with_store(|_, today| Ok(today))?;
    let start = parse_date(start)?;
    draft_term_suggestion(start, today)
        .map(Into::into)
        .ok_or_else(|| CommandError::validation("choose an earlier start date"))
}

/// Every lease, ordered by id, with status, holdover, rent, the suggested renewal term and the
/// Ending soon flag as of the session's today, and whether billing waits for its tracking start.
pub fn list_leases_in(session: &Session) -> Result<Vec<LeaseRowDto>, CommandError> {
    session.with_store(|store, today| {
        let (mut leases, held) = on_leases(store, |tx| {
            let leases = tx.parts().0.all()?;
            let held: HashSet<LeaseId> =
                tx.rent_posting().2.held_lease_ids()?.into_iter().collect();
            Ok(((leases, held), Vec::new()))
        })?;
        leases.sort_by_key(Lease::id);
        let pending = predecessors_with_pending_renewal(&leases);
        Ok(leases
            .iter()
            .map(|lease| {
                let mut row = lease_row(lease, today, pending.contains(&lease.id()));
                row.needs_tracking_start = held.contains(&lease.id());
                row.ending_soon = ending_soon(lease, &leases, today).is_some();
                row
            })
            .collect())
    })
}

/// Drafts in the installation currency; the unit and tenant checks, the insert and any tracking
/// start are one run, so a refused tracking start leaves no Draft behind.
pub fn draft_lease_in(
    session: &Session,
    terms: impl Into<DraftLeaseTerms>,
) -> Result<u64, CommandError> {
    let DraftLeaseTerms {
        terms,
        tracking_start,
        opening_balance,
    } = terms.into();
    let term = parse_term(&terms.start, &terms.end)?;
    let tracking_start = match (tracking_start, opening_balance) {
        (Some(start), balance) => Some((parse_date(&start)?, balance.unwrap_or(0))),
        (None, Some(_)) => {
            return Err(CommandError::validation(
                "enter a tracking start with the opening balance",
            ))
        }
        (None, None) => None,
    };
    session.with_store(|store, today| {
        let currency = store.installation();
        let tracking_start = tracking_start
            .map(|(start, minor)| {
                Ok::<_, CommandError>((start, installation_money(minor, currency)?))
            })
            .transpose()?;
        draft_in(store, &terms, term, |tx, new| {
            let (lease_id, term_start) = (new.id, new.term.start());
            let (leases, properties, tenants) = tx.lease_drafting();
            let events =
                use_cases::draft_lease(leases, &RepositoryUnitLookup(properties), tenants, new)?;
            if let Some((start, opening_balance)) = tracking_start {
                let tracking = tx.rent_posting().2;
                record_new_lease_tracking(
                    tracking,
                    lease_id,
                    term_start,
                    start,
                    opening_balance,
                    today,
                )?;
            }
            Ok(events)
        })
    })
}

/// Drafts a renewal of an Active lease on the same unit, starting no earlier than today.
pub fn draft_renewal_in(
    session: &Session,
    prior_lease_id: u64,
    terms: LeaseTerms,
) -> Result<u64, CommandError> {
    let term = parse_term(&terms.start, &terms.end)?;
    session.with_store(|store, today| {
        draft_in(store, &terms, term, |tx, new| {
            let (leases, properties, tenants) = tx.lease_drafting();
            use_cases::draft_renewal(
                leases,
                &RepositoryUnitLookup(properties),
                tenants,
                LeaseId::from_raw(prior_lease_id),
                new,
                today,
            )
        })
    })
}

pub fn sign_lease_in(session: &Session, lease_id: u64) -> Result<(), CommandError> {
    session.with_store(|store, today| {
        on_leases(store, |tx| {
            let events = use_cases::sign_lease(tx.parts().0, LeaseId::from_raw(lease_id), today)?;
            Ok(((), events))
        })
    })
}

/// Only a Signed lease whose start date has not yet come can be cancelled.
pub fn cancel_lease_in(session: &Session, lease_id: u64) -> Result<(), CommandError> {
    session.with_store(|store, today| {
        on_leases(store, |tx| {
            let events = use_cases::cancel_lease(tx.parts().0, LeaseId::from_raw(lease_id), today)?;
            Ok(((), events))
        })
    })
}

/// Only a Draft lease can be discarded; it is removed with its tenants, rent schedule and tracking
/// start. Its documents are kept and unlinked from it in the same transaction, so a later lease
/// reusing its id inherits none of them.
pub fn discard_lease_in(session: &Session, lease_id: u64) -> Result<(), CommandError> {
    let lease_id = LeaseId::from_raw(lease_id);
    session.with_store(|store, _| {
        on_leases(store, |tx| {
            let events = use_cases::discard_lease(tx.parts().0, lease_id)?;
            tx.rent_posting().2.remove(lease_id)?;
            remove_record_documents(tx.documents().0, EntityKind::Lease, lease_id.raw())?;
            Ok(((), events))
        })
    })
}

/// The core picks the end reason from the date: Terminated before the term end, MovedOut on or after.
pub fn end_lease_in(
    session: &Session,
    lease_id: u64,
    actual_end: &str,
) -> Result<(), CommandError> {
    let actual_end = parse_date(actual_end)?;
    session.with_store(|store, _| {
        on_leases(store, |tx| {
            let events =
                use_cases::end_lease(tx.parts().0, LeaseId::from_raw(lease_id), actual_end)?;
            Ok(((), events))
        })
    })
}

/// The new amount, in the installation currency, applies from `effective_from` (`YYYY-MM`) on;
/// months the ledger has already charged cannot be changed.
pub fn change_rent_in(
    session: &Session,
    lease_id: u64,
    effective_from: &str,
    amount_minor: i64,
) -> Result<(), CommandError> {
    let effective_from = parse_month(effective_from)?;
    session.with_store(|store, _| {
        let currency = store.installation();
        let amount =
            Money::new(amount_minor, currency, currency).map_err(|_| CommandError::internal())?;
        on_leases(store, |tx| {
            let (leases, ledgers) = tx.parts();
            let events = use_cases::change_rent(
                leases,
                &LedgerLastPostedRentPeriod(ledgers),
                LeaseId::from_raw(lease_id),
                effective_from,
                amount,
            )?;
            Ok(((), events))
        })
    })
}

/// Sets or clears the notice period of a Draft, Signed or Active lease; nothing else changes.
pub fn set_notice_period_in(
    session: &Session,
    lease_id: u64,
    notice_days: Option<u16>,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        on_leases(store, |tx| {
            let events = use_cases::set_notice_period(
                tx.parts().0,
                LeaseId::from_raw(lease_id),
                notice_days,
            )?;
            Ok(((), events))
        })
    })
}

fn draft_in(
    store: &mut SqliteUnitOfWork<'_>,
    terms: &LeaseTerms,
    term: DateRange,
    draft: impl FnOnce(&mut dyn UnitOfWorkTransaction, NewLease) -> Result<Vec<LeasingEvent>, AppError>,
) -> Result<u64, CommandError> {
    let currency = store.installation();
    let money = |minor| installation_money(minor, currency);
    let (rent, deposit) = (money(terms.rent)?, money(terms.deposit)?);
    on_leases(store, |tx| {
        let id = LeaseRepository::next_id(tx)?;
        let new = NewLease {
            id,
            unit_id: UnitId::from_raw(terms.unit_id),
            tenant_ids: terms
                .tenant_ids
                .iter()
                .copied()
                .map(TenantId::from_raw)
                .collect(),
            term,
            rent,
            due_day: terms.due_day,
            deposit,
            notice_days: terms.notice_days,
        };
        let events = draft(tx, new)?;
        Ok((id.raw(), events))
    })
}

pub(super) fn installation_money(minor: i64, currency: Currency) -> Result<Money, CommandError> {
    Money::new(minor, currency, currency).map_err(|_| CommandError::internal())
}

fn on_leases<T>(
    store: &mut SqliteUnitOfWork<'_>,
    work: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<LeasingEvent>), AppError>,
) -> Result<T, CommandError> {
    store.run(work, &[]).map_err(CommandError::from)
}

fn predecessors_with_pending_renewal(leases: &[Lease]) -> HashSet<LeaseId> {
    leases
        .iter()
        .filter(|lease| matches!(lease.status(), LeaseStatus::Draft | LeaseStatus::Signed))
        .filter_map(Lease::renewed_from_id)
        .collect()
}

fn lease_row(lease: &Lease, today: Date, has_pending_renewal: bool) -> LeaseRowDto {
    let term = lease.term();
    let rent = lease.rent_on(today);
    let renewal = (lease.status() == LeaseStatus::Active)
        .then(|| suggested_renewal_term(term.end(), today))
        .flatten();
    let remaining = matches!(
        lease.status(),
        LeaseStatus::Draft | LeaseStatus::Signed | LeaseStatus::Active
    )
    .then(|| term_remaining(term.start(), term.end(), today).into());
    LeaseRowDto {
        id: lease.id().raw(),
        unit_id: lease.unit_id().raw(),
        tenant_ids: lease.tenant_ids().iter().map(|id| id.raw()).collect(),
        start: iso_date(term.start()),
        end: iso_date(term.end()),
        current_rent: rent.minor(),
        currency: rent.currency().as_str().to_owned(),
        due_day: lease.due_day(),
        deposit: lease.deposit().minor(),
        display_status: display_status(lease),
        is_holdover: lease.is_holdover(today),
        renewal_start: renewal.map(|range| iso_date(range.start())),
        renewal_end: renewal.map(|range| iso_date(range.end())),
        has_pending_renewal,
        needs_tracking_start: false,
        notice_days: lease.notice_days(),
        notice_deadline: lease.notice_deadline().map(iso_date),
        ending_soon: false,
        term_remaining: remaining,
    }
}

fn display_status(lease: &Lease) -> LeaseDisplayStatus {
    match (lease.status(), lease.end_reason()) {
        (LeaseStatus::Draft, _) => LeaseDisplayStatus::Draft,
        (LeaseStatus::Signed, _) => LeaseDisplayStatus::Signed,
        (LeaseStatus::Active, _) => LeaseDisplayStatus::Active,
        (LeaseStatus::Ended, Some(EndReason::Cancelled)) => LeaseDisplayStatus::Cancelled,
        (LeaseStatus::Ended, _) => LeaseDisplayStatus::Ended,
    }
}

pub(super) fn iso_date(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

fn parse_term(start: &str, end: &str) -> Result<DateRange, CommandError> {
    let (start, end) = (parse_date(start)?, parse_date(end)?);
    DateRange::new(start, end)
        .map_err(|_| AppError::from(LeasingError::TermStartNotBeforeEnd { start, end }).into())
}

pub(super) fn parse_date(text: &str) -> Result<Date, CommandError> {
    let invalid = || CommandError::validation("enter each date as YYYY-MM-DD");
    let mut parts = text.trim().splitn(3, '-');
    let mut next = || parts.next().ok_or_else(invalid);
    let (year, month, day) = (next()?, next()?, next()?);
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return Err(invalid());
    }
    let year: i32 = year.parse().map_err(|_| invalid())?;
    let month: u8 = month.parse().map_err(|_| invalid())?;
    let day: u8 = day.parse().map_err(|_| invalid())?;
    let month = Month::try_from(month).map_err(|_| invalid())?;
    Date::from_calendar_date(year, month, day).map_err(|_| invalid())
}

fn parse_month(text: &str) -> Result<RentPeriod, CommandError> {
    RentPeriod::parse(text.trim())
        .map_err(|_| CommandError::validation("enter the month as YYYY-MM"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates_round_trip() {
        let date = Date::from_calendar_date(2026, Month::January, 5).unwrap();
        assert_eq!(iso_date(date), "2026-01-05");
        assert_eq!(parse_date("2026-01-05").unwrap(), date);
    }

    #[test]
    fn months_parse_as_year_and_month() {
        assert_eq!(
            parse_month("2026-03"),
            Ok(RentPeriod::new(2026, 3).unwrap())
        );
    }

    #[test]
    fn malformed_or_out_of_range_months_are_a_validation_refusal() {
        let refusal = CommandError::validation("enter the month as YYYY-MM");
        for text in [
            "2026-3",
            "2026-13",
            "2026-00",
            "2026-03-01",
            "03/2026",
            "2026-03x",
            "",
        ] {
            assert_eq!(parse_month(text), Err(refusal.clone()), "{text}");
        }
    }

    #[test]
    fn malformed_dates_are_a_validation_refusal() {
        for text in ["2026-1-05", "2026-02-30", "05/01/2026", "2026-01", ""] {
            assert!(parse_date(text).is_err(), "{text}");
        }
    }
}
