use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup_with, profile_state, Argon2Params, PendingSetup, ProfileState,
    VaultError,
};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";

fn begin(dir: &Path) -> Result<PendingSetup, VaultError> {
    begin_setup(
        dir,
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
}

fn set_up(dir: &Path) {
    let pending = begin(dir).unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, &[]).unwrap();
}

fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, fs::read(entry.path()).unwrap())
        })
        .collect()
}

fn set_up_profile() -> TempDir {
    let profile = TempDir::new().unwrap();
    set_up(profile.path());
    profile
}

fn leftover_database_profile() -> TempDir {
    let profile = set_up_profile();
    fs::remove_file(profile.path().join("rentbook.keyfile")).unwrap();
    profile
}

#[test]
fn missing_folder_is_empty_and_is_not_created() {
    let parent = TempDir::new().unwrap();
    let dir = parent.path().join("not-yet-created");

    assert_eq!(profile_state(&dir).unwrap(), ProfileState::Empty);
    assert!(!dir.exists());
}

#[test]
fn empty_folder_is_empty() {
    let profile = TempDir::new().unwrap();

    assert_eq!(profile_state(profile.path()).unwrap(), ProfileState::Empty);
}

#[test]
fn folder_with_only_a_setup_temp_file_is_empty() {
    let profile = TempDir::new().unwrap();
    fs::write(
        profile
            .path()
            .join(".rentbook.db.setup-tmp-0123456789abcdef"),
        b"interrupted",
    )
    .unwrap();

    assert_eq!(profile_state(profile.path()).unwrap(), ProfileState::Empty);
}

#[test]
fn confirmed_setup_is_set_up() {
    let profile = set_up_profile();

    assert_eq!(profile_state(profile.path()).unwrap(), ProfileState::SetUp);
}

#[test]
fn keyfile_without_database_is_set_up() {
    let profile = set_up_profile();
    fs::remove_file(profile.path().join("rentbook.db")).unwrap();

    assert_eq!(profile_state(profile.path()).unwrap(), ProfileState::SetUp);
}

#[test]
fn database_without_keyfile_is_a_leftover_database() {
    let profile = leftover_database_profile();

    assert!(matches!(
        profile_state(profile.path()),
        Err(VaultError::LeftoverDatabase)
    ));
}

#[test]
fn begin_setup_succeeds_exactly_when_profile_state_is_empty() {
    let parent = TempDir::new().unwrap();
    let missing = parent.path().join("not-yet-created");
    let empty = TempDir::new().unwrap();
    let set_up = set_up_profile();
    let leftover = leftover_database_profile();

    for dir in [
        missing.as_path(),
        empty.path(),
        set_up.path(),
        leftover.path(),
    ] {
        let state = profile_state(dir);
        let setup = begin(dir);
        match state {
            Ok(ProfileState::Empty) => assert!(setup.is_ok()),
            Ok(ProfileState::SetUp) => assert!(matches!(setup, Err(VaultError::AlreadySetUp))),
            Err(VaultError::LeftoverDatabase) => {
                assert!(matches!(setup, Err(VaultError::LeftoverDatabase)))
            }
            Err(other) => panic!("unexpected profile_state error: {other}"),
        }
    }
}

#[test]
fn profile_state_leaves_a_set_up_folder_byte_for_byte_unchanged() {
    let profile = set_up_profile();
    let before = snapshot(profile.path());

    profile_state(profile.path()).unwrap();

    assert_eq!(snapshot(profile.path()), before);
}
