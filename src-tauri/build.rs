const COMMANDS: &[&str] = &[
    "session_state",
    "begin_setup",
    "confirm_setup",
    "unlock_with_password",
    "recover_with_words",
    "set_new_password",
    "lock",
    "record_activity",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run the Tauri build script");
}
