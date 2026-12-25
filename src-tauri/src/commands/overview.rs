use std::sync::Arc;

use rentbook_core::application::{overview_summary, AttentionItem, OverviewSummary};
use rentbook_core::leasing::domain::LeasingEvent;
use rentbook_core::shared::LeaseId;
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use super::leases::iso_date;
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewSummaryDto {
    pub monthly_rent: i64,
    pub currency: String,
    pub occupied_units: usize,
    pub total_units: usize,
    pub property_count: usize,
    pub tenant_count: usize,
    pub attention: Vec<AttentionItemDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AttentionKind {
    AddressNeedsReview,
    Holdover,
    EndingSoon,
    DraftToSign,
}

/// One flat object per item so the UI can switch on `kind`; fields that do not apply to a
/// kind are left out of the JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionItemDto {
    pub kind: AttentionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub property_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease_id: Option<u64>,
    pub address_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_label: Option<String>,
    pub tenant_names: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_left: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice_deadline: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_to_notice_deadline: Option<i64>,
}

#[tauri::command]
pub async fn get_overview_summary(
    session: State<'_, Arc<Session>>,
) -> Result<OverviewSummaryDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || get_overview_summary_in(&session))
        .await
        .map_err(join_failed)?
}

/// Rent, occupancy and to-dos as of the session's today.
pub fn get_overview_summary_in(session: &Session) -> Result<OverviewSummaryDto, CommandError> {
    session.with_store(|store, today| {
        let currency = store.installation();
        let summary = store.run(
            |tx| {
                let (leases, properties, tenants) = tx.lease_drafting();
                let summary = overview_summary(properties, tenants, leases, currency, today)?;
                Ok((summary, Vec::<LeasingEvent>::new()))
            },
            &[],
        )?;
        Ok(OverviewSummaryDto::from(summary))
    })
}

impl From<OverviewSummary> for OverviewSummaryDto {
    fn from(summary: OverviewSummary) -> Self {
        Self {
            monthly_rent: summary.monthly_rent.minor(),
            currency: summary.monthly_rent.currency().as_str().to_owned(),
            occupied_units: summary.occupied_units,
            total_units: summary.total_units,
            property_count: summary.property_count,
            tenant_count: summary.tenant_count,
            attention: summary
                .attention
                .into_iter()
                .map(AttentionItemDto::from)
                .collect(),
        }
    }
}

impl From<AttentionItem> for AttentionItemDto {
    fn from(item: AttentionItem) -> Self {
        let on_lease = |kind, lease_id: LeaseId, unit_label, address_label| Self {
            kind,
            property_id: None,
            lease_id: Some(lease_id.raw()),
            address_label,
            unit_label: Some(unit_label),
            tenant_names: Vec::new(),
            days_left: None,
            notice_deadline: None,
            days_to_notice_deadline: None,
        };
        match item {
            AttentionItem::AddressNeedsReview {
                property_id,
                address_label,
            } => Self {
                kind: AttentionKind::AddressNeedsReview,
                property_id: Some(property_id.raw()),
                lease_id: None,
                address_label,
                unit_label: None,
                tenant_names: Vec::new(),
                days_left: None,
                notice_deadline: None,
                days_to_notice_deadline: None,
            },
            AttentionItem::Holdover {
                lease_id,
                unit_label,
                address_label,
                tenant_names,
            } => Self {
                tenant_names,
                ..on_lease(AttentionKind::Holdover, lease_id, unit_label, address_label)
            },
            AttentionItem::EndingSoon {
                lease_id,
                unit_label,
                address_label,
                tenant_names,
                days_left,
                notice_deadline,
                days_to_notice_deadline,
            } => Self {
                tenant_names,
                days_left: Some(days_left),
                notice_deadline: notice_deadline.map(iso_date),
                days_to_notice_deadline,
                ..on_lease(
                    AttentionKind::EndingSoon,
                    lease_id,
                    unit_label,
                    address_label,
                )
            },
            AttentionItem::DraftToSign {
                lease_id,
                unit_label,
                address_label,
                tenant_names,
            } => Self {
                tenant_names,
                ..on_lease(
                    AttentionKind::DraftToSign,
                    lease_id,
                    unit_label,
                    address_label,
                )
            },
        }
    }
}
