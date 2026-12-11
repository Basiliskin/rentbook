use std::sync::Arc;

use rentbook_core::billing::application::{
    self as use_cases, ArrearsRow, ArrearsView, InCreditRow, OverdueCharge,
};
use rentbook_core::leasing::application::RepositoryLeaseTerms;
use rentbook_core::leasing::domain::LeasingEvent;
use rentbook_core::shared::{Currency, FixedClock};
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

/// Amounts are signed minor units in `currency`; `agingDays` counts days past the due date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrearsViewDto {
    pub currency: String,
    pub arrears: Vec<ArrearsRowDto>,
    pub in_credit: Vec<InCreditRowDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrearsRowDto {
    pub lease_id: u64,
    pub overdue: Vec<OverdueChargeDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverdueChargeDto {
    pub charge_id: Option<u64>,
    pub pending: bool,
    pub period: String,
    pub outstanding: i64,
    pub aging_days: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InCreditRowDto {
    pub lease_id: u64,
    pub credit: i64,
}

impl ArrearsViewDto {
    fn new(view: ArrearsView, currency: Currency) -> Self {
        Self {
            currency: currency.as_str().to_owned(),
            arrears: view.arrears.into_iter().map(ArrearsRowDto::from).collect(),
            in_credit: view
                .in_credit
                .into_iter()
                .map(InCreditRowDto::from)
                .collect(),
        }
    }
}

impl From<ArrearsRow> for ArrearsRowDto {
    fn from(row: ArrearsRow) -> Self {
        Self {
            lease_id: row.lease_id.raw(),
            overdue: row
                .overdue
                .into_iter()
                .map(OverdueChargeDto::from)
                .collect(),
        }
    }
}

impl From<OverdueCharge> for OverdueChargeDto {
    fn from(charge: OverdueCharge) -> Self {
        Self {
            charge_id: charge.charge_id.map(|id| id.raw()),
            pending: charge.charge_id.is_none(),
            period: charge.period.to_string(),
            outstanding: charge.outstanding.minor(),
            aging_days: charge.aging_days,
        }
    }
}

impl From<InCreditRow> for InCreditRowDto {
    fn from(row: InCreditRow) -> Self {
        Self {
            lease_id: row.lease_id.raw(),
            credit: row.credit.minor(),
        }
    }
}

#[tauri::command]
pub async fn get_arrears(session: State<'_, Arc<Session>>) -> Result<ArrearsViewDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || get_arrears_in(&session))
        .await
        .map_err(join_failed)?
}

/// Overdue charges per lease and, apart from them, leases in credit, as of the session's
/// today; nothing is stored.
pub fn get_arrears_in(session: &Session) -> Result<ArrearsViewDto, CommandError> {
    session.with_store(|store, today| {
        let currency = store.installation();
        let view = store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let view = use_cases::arrears(
                    &RepositoryLeaseTerms(leases),
                    &*ledgers,
                    &*tracking,
                    &FixedClock::new(today),
                )?;
                Ok((view, Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(ArrearsViewDto::new(view, currency))
    })
}
