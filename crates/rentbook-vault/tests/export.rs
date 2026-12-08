use std::fs;
use std::path::Path;

use rentbook_core::shared::Currency;
use rentbook_vault::{begin_setup, confirm_setup, Argon2Params, UnlockedVault, VaultError};
use tempfile::TempDir;

const CREATED_AT: i64 = 1_765_000_000;

fn set_up() -> (TempDir, UnlockedVault) {
    let profile = tempfile::tempdir().unwrap();
    let pending = begin_setup(
        profile.path(),
        Currency::new("ILS").unwrap(),
        "invented-password-for-tests",
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup(&pending, &words).unwrap();
    (profile, vault)
}

fn entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn inv_s13_export_leaves_no_temp_files() {
    let (profile, vault) = set_up();
    let out = tempfile::tempdir().unwrap();

    vault
        .export_to(&out.path().join("rentbook.export"), CREATED_AT)
        .unwrap();

    assert_eq!(
        entry_names(profile.path()),
        ["rentbook.db", "rentbook.keyfile"]
    );
    assert_eq!(entry_names(out.path()), ["rentbook.export"]);
}

#[test]
fn inv_s13_failed_export_leaves_no_temp_files() {
    let (profile, vault) = set_up();
    let out = tempfile::tempdir().unwrap();
    let target = out.path().join("missing-folder").join("rentbook.export");

    let result = vault.export_to(&target, CREATED_AT);

    assert!(matches!(result, Err(VaultError::Io(_))));
    assert_eq!(
        entry_names(profile.path()),
        ["rentbook.db", "rentbook.keyfile"]
    );
    assert!(entry_names(out.path()).is_empty());
}
