use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rentbook_app_lib::commands::backup::export_vault_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::{Session, SessionStatus};
use rentbook_core::shared::FixedClock;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const NEW_PASSWORD: &str = "invented-battery-staple";
const CREATED_AT: i64 = 1_765_000_000;
const TIMEOUT: Duration = Duration::from_secs(60);
const RECOVERY_WRAP: std::ops::Range<usize> = 106..178;

struct Profile {
    root: TempDir,
    session: Session,
    words: String,
}

impl Profile {
    fn open() -> Self {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join("vault")).unwrap();
        let session = session_in(&root.path().join("vault"));
        let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
        session.confirm_setup(&words).unwrap();
        Self {
            root,
            session,
            words,
        }
    }

    fn vault(&self) -> PathBuf {
        self.root.path().join("vault")
    }

    fn database(&self) -> Vec<u8> {
        fs::read(self.vault().join("rentbook.db")).unwrap()
    }

    fn keyfile(&self) -> Vec<u8> {
        fs::read(self.vault().join("rentbook.keyfile")).unwrap()
    }

    fn state(&self) -> SessionStatus {
        self.session.session_state().unwrap()
    }
}

fn session_in(vault: &Path) -> Session {
    let today = Date::from_calendar_date(2026, Month::May, 10).unwrap();
    Session::new(
        vault.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        TIMEOUT,
    )
    .with_date_clock(FixedClock::new(today))
}

fn kind<T: std::fmt::Debug>(result: Result<T, CommandError>) -> ErrorKind {
    result.unwrap_err().kind
}

#[test]
fn slice1_password_change_does_not_reencrypt_db_and_old_export_opens() {
    let profile = Profile::open();
    let export = profile.root.path().join("before-change.rentbook");
    export_vault_in(&profile.session, &export, CREATED_AT).unwrap();
    let database = profile.database();
    let keyfile = profile.keyfile();

    profile
        .session
        .change_password(PASSWORD, NEW_PASSWORD)
        .unwrap();
    assert_eq!(profile.state(), SessionStatus::Unlocked);
    profile.session.lock().unwrap();

    assert_eq!(profile.database(), database);
    let changed = profile.keyfile();
    assert_ne!(changed, keyfile);
    assert_eq!(changed[RECOVERY_WRAP], keyfile[RECOVERY_WRAP]);

    assert_eq!(
        kind(profile.session.unlock_with_password(PASSWORD)),
        ErrorKind::WrongPassword
    );
    profile.session.unlock_with_password(NEW_PASSWORD).unwrap();
    profile.session.lock().unwrap();
    profile.session.recover_with_words(&profile.words).unwrap();
    assert_eq!(profile.state(), SessionStatus::Recovered);

    let imported = profile.root.path().join("imported");
    fs::create_dir(&imported).unwrap();
    let elsewhere = session_in(&imported);
    elsewhere.import_with_password(&export, PASSWORD).unwrap();
    elsewhere.unlock_with_password(PASSWORD).unwrap();
    assert_eq!(elsewhere.session_state().unwrap(), SessionStatus::Unlocked);
}

#[test]
fn inv_s7_a_wrong_current_password_changes_nothing() {
    let profile = Profile::open();
    let keyfile = profile.keyfile();

    let error = profile
        .session
        .change_password("invented-wrong-guess", NEW_PASSWORD)
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::WrongPassword);
    let shown = serde_json::to_string(&error).unwrap();
    assert!(!shown.contains("invented-wrong-guess"));
    assert!(!shown.contains(NEW_PASSWORD));
    assert_eq!(profile.state(), SessionStatus::Unlocked);
    assert_eq!(profile.keyfile(), keyfile);
    profile.session.lock().unwrap();
    profile.session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn an_empty_new_password_is_refused_and_the_old_one_still_opens() {
    let profile = Profile::open();
    let keyfile = profile.keyfile();

    assert_eq!(
        kind(profile.session.change_password(PASSWORD, "")),
        ErrorKind::EmptyPassword
    );

    assert_eq!(profile.keyfile(), keyfile);
    profile.session.lock().unwrap();
    profile.session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn inv_s10_a_locked_vault_cannot_change_its_password() {
    let profile = Profile::open();
    profile.session.lock().unwrap();
    let keyfile = profile.keyfile();

    assert_eq!(
        kind(profile.session.change_password(PASSWORD, NEW_PASSWORD)),
        ErrorKind::Locked
    );

    assert_eq!(profile.keyfile(), keyfile);
    profile.session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn a_vault_opened_by_recovery_words_must_set_a_new_password_first() {
    let profile = Profile::open();
    profile.session.lock().unwrap();
    profile.session.recover_with_words(&profile.words).unwrap();
    let keyfile = profile.keyfile();

    let error = profile
        .session
        .change_password(PASSWORD, NEW_PASSWORD)
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::WrongState);
    assert_eq!(
        error.message,
        "set a new password before opening your records"
    );
    assert_eq!(profile.state(), SessionStatus::Recovered);
    assert_eq!(profile.keyfile(), keyfile);
}
