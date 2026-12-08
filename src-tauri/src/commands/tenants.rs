use std::sync::Arc;

use rentbook_core::application::AppError;
use rentbook_core::leasing::application::{self as use_cases, TenantRepository};
use rentbook_core::leasing::domain::{Tenant, TenantDetails};
use rentbook_core::shared::TenantId;
use rentbook_store::SqliteUnitOfWork;
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantDto {
    pub id: u64,
    pub display_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
}

#[tauri::command]
pub async fn list_tenants(
    session: State<'_, Arc<Session>>,
) -> Result<Vec<TenantDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_tenants_in(&session))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_tenant(
    session: State<'_, Arc<Session>>,
    display_name: String,
    phone: Option<String>,
    email: Option<String>,
    notes: Option<String>,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    let details = TenantDetails {
        display_name,
        phone,
        email,
        notes,
    };
    spawn_blocking(move || add_tenant_in(&session, details))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn edit_tenant(
    session: State<'_, Arc<Session>>,
    tenant_id: u64,
    display_name: String,
    phone: Option<String>,
    email: Option<String>,
    notes: Option<String>,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    let details = TenantDetails {
        display_name,
        phone,
        email,
        notes,
    };
    spawn_blocking(move || edit_tenant_in(&session, tenant_id, details))
        .await
        .map_err(join_failed)?
}

/// Every tenant, ordered by id.
pub fn list_tenants_in(session: &Session) -> Result<Vec<TenantDto>, CommandError> {
    session.with_store(|store, _| {
        let mut tenants = on_tenants(store, |tenants| Ok(tenants.all()?))?;
        tenants.sort_by_key(Tenant::id);
        Ok(tenants.iter().map(TenantDto::from).collect())
    })
}

pub fn add_tenant_in(session: &Session, details: TenantDetails) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        on_tenants(store, |tenants| use_cases::add_tenant(tenants, details)).map(|id| id.raw())
    })
}

pub fn edit_tenant_in(
    session: &Session,
    tenant_id: u64,
    details: TenantDetails,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        on_tenants(store, |tenants| {
            use_cases::edit_tenant(tenants, TenantId::from_raw(tenant_id), details)
        })
    })
}

fn on_tenants<T>(
    store: &mut SqliteUnitOfWork<'_>,
    work: impl FnOnce(&mut dyn TenantRepository) -> Result<T, AppError>,
) -> Result<T, CommandError> {
    store
        .run::<T, (), _>(|tx| Ok((work(tx.tenants())?, Vec::new())), &[])
        .map_err(CommandError::from)
}

impl From<&Tenant> for TenantDto {
    fn from(tenant: &Tenant) -> Self {
        Self {
            id: tenant.id().raw(),
            display_name: tenant.display_name().to_owned(),
            phone: tenant.phone().map(str::to_owned),
            email: tenant.email().map(str::to_owned),
            notes: tenant.notes().map(str::to_owned),
        }
    }
}
