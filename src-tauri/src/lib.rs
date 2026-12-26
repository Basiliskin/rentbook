#![forbid(unsafe_code)]

mod clock;
pub mod commands;
pub mod countries;
pub mod error;
pub mod session;

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use rentbook_vault::{Argon2Params, DEFAULT_INACTIVITY_TIMEOUT};
use tauri::Manager;

use commands::backup::ImportChoice;
use session::Session;

const AUTO_LOCK_CHECK_INTERVAL: Duration = Duration::from_secs(30);

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let session = Arc::new(Session::start(
                dir,
                Argon2Params::default(),
                DEFAULT_INACTIVITY_TIMEOUT,
            ));
            spawn_auto_lock(Arc::clone(&session));
            app.manage(session);
            app.manage(Arc::new(ImportChoice::default()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::profile::session_state,
            commands::setup::begin_setup,
            commands::setup::confirm_setup,
            commands::unlock::unlock_with_password,
            commands::recovery::recover_with_words,
            commands::recovery::set_new_password,
            commands::settings::change_password,
            commands::lock::lock,
            commands::lock::record_activity,
            commands::properties::list_properties,
            commands::properties::add_property,
            commands::properties::edit_property,
            commands::properties::add_unit,
            commands::properties::edit_unit,
            commands::tenants::list_tenants,
            commands::tenants::add_tenant,
            commands::tenants::edit_tenant,
            commands::leases::list_leases,
            commands::leases::draft_lease,
            commands::leases::draft_renewal,
            commands::leases::sign_lease,
            commands::leases::cancel_lease,
            commands::leases::discard_lease,
            commands::leases::end_lease,
            commands::leases::change_rent,
            commands::leases::set_notice_period,
            commands::leases::suggest_draft_term,
            commands::overview::get_overview_summary,
            commands::billing::post_due_rent,
            commands::billing::set_tracking_start,
            commands::billing::preview_payment,
            commands::billing::record_payment,
            commands::billing::get_lease_ledger,
            commands::billing::add_lease_adjustment,
            commands::billing::reverse_ledger_entry,
            commands::arrears::get_arrears,
            commands::billing::write_off_lease_debt,
            commands::billing::get_lease_deposit,
            commands::billing::record_deposit_hold,
            commands::billing::reverse_deposit_hold,
            commands::billing::record_deposit_deduction,
            commands::billing::record_deposit_refund,
            commands::billing::reverse_deposit_settlement,
            commands::documents::attach_document,
            commands::documents::list_documents,
            commands::documents::browse_documents,
            commands::documents::view_document,
            commands::documents::link_document,
            commands::documents::bulk_link_documents,
            commands::documents::unlink_document,
            commands::documents::rename_document,
            commands::documents::set_document_note,
            commands::documents::delete_document,
            commands::documents::delete_documents,
            commands::expenses::list_expenses,
            commands::expenses::list_expense_categories,
            commands::expenses::add_expense_category,
            commands::expenses::rename_expense_category,
            commands::expenses::delete_expense_category,
            commands::expenses::record_expense,
            commands::expenses::edit_expense,
            commands::expenses::delete_expense,
            commands::vendors::list_vendors,
            commands::vendors::vendor_choices,
            commands::vendors::vendor_expenses,
            commands::vendors::add_vendor,
            commands::vendors::edit_vendor,
            commands::vendors::set_vendor_hidden,
            commands::vendors::delete_vendor,
            commands::backup::export_vault,
            commands::backup::choose_import_file,
            commands::backup::import_vault_with_password,
            commands::backup::import_vault_with_words,
            commands::restore::restore_vault_with_password,
            commands::restore::restore_vault_with_words,
            commands::restore::has_safety_copy,
            commands::restore::go_back_with_password,
            commands::restore::go_back_with_words,
            commands::restore::delete_safety_copy,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Rentbook app");
}

fn spawn_auto_lock(session: Arc<Session>) {
    thread::spawn(move || loop {
        thread::sleep(AUTO_LOCK_CHECK_INTERVAL);
        session.check_auto_lock();
    });
}
