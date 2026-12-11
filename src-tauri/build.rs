const COMMANDS: &[&str] = &[
    "session_state",
    "begin_setup",
    "confirm_setup",
    "unlock_with_password",
    "recover_with_words",
    "set_new_password",
    "lock",
    "record_activity",
    "list_properties",
    "add_property",
    "edit_property",
    "add_unit",
    "edit_unit",
    "list_tenants",
    "add_tenant",
    "edit_tenant",
    "list_leases",
    "draft_lease",
    "draft_renewal",
    "sign_lease",
    "cancel_lease",
    "discard_lease",
    "end_lease",
    "change_rent",
    "get_overview_summary",
    "post_due_rent",
    "set_tracking_start",
    "preview_payment",
    "record_payment",
    "get_lease_ledger",
    "get_arrears",
    "write_off_lease_debt",
    "attach_document",
    "list_documents",
    "browse_documents",
    "view_document",
    "delete_document",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run the Tauri build script");
}
