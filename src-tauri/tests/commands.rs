use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::{Session, SessionStatus};
use rentbook_vault::{Argon2Params, FakeActivityClock, DEFAULT_INACTIVITY_TIMEOUT};
use tempfile::TempDir;

const PASSWORD: &str = "invented-correct-horse";
const WRONG_PASSWORD: &str = "invented-wrong-guess";
const NEW_PASSWORD: &str = "invented-new-battery";
const TIMEOUT: Duration = Duration::from_secs(60);

fn session(dir: &Path) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        TIMEOUT,
    )
}

fn session_with_clock(dir: &Path) -> (Session, FakeActivityClock) {
    let clock = FakeActivityClock::new();
    (session(dir).with_clock(clock.clone()), clock)
}

fn set_up(session: &Session) -> String {
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    words
}

fn set_up_and_lock(session: &Session) -> String {
    let words = set_up(session);
    session.lock().unwrap();
    words
}

fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

fn kind(result: Result<(), CommandError>) -> ErrorKind {
    result.unwrap_err().kind
}

fn state(session: &Session) -> SessionStatus {
    session.session_state().unwrap()
}

#[test]
fn empty_folder_needs_setup() {
    let dir = TempDir::new().unwrap();
    assert_eq!(state(&session(dir.path())), SessionStatus::NeedsSetup);
}

#[test]
fn inv_s6_setup_shows_24_words_then_confirmation_unlocks() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());

    let words = session.begin_setup("ILS", PASSWORD).unwrap();
    assert_eq!(words.len(), 24);
    assert_eq!(state(&session), SessionStatus::PendingSetup);
    assert!(snapshot(dir.path()).is_empty());

    session.confirm_setup(&words.join(" ")).unwrap();
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn inv_s6_word_mismatch_writes_nothing_and_keeps_setup_pending() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let mut words = session.begin_setup("ILS", PASSWORD).unwrap();
    let right = words.join(" ");
    words[5] = if words[5] == "abandon" {
        "ability"
    } else {
        "abandon"
    }
    .to_owned();

    assert_eq!(
        kind(session.confirm_setup(&words.join(" "))),
        ErrorKind::NotConfirmed
    );
    assert!(snapshot(dir.path()).is_empty());
    assert_eq!(state(&session), SessionStatus::PendingSetup);

    session.confirm_setup(&right).unwrap();
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn setup_accepts_only_the_app_currencies() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());

    let error = session.begin_setup("GBP", PASSWORD).unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidCurrency);
    assert_eq!(state(&session), SessionStatus::NeedsSetup);

    for currency in ["ILS", "USD", "EUR"] {
        assert_eq!(session.begin_setup(currency, PASSWORD).unwrap().len(), 24);
    }
}

#[test]
fn setup_lock_unlock_round_trip_uses_store_migrations() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);
    assert_eq!(state(&session), SessionStatus::Locked);

    session.unlock_with_password(PASSWORD).unwrap();
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn a_fresh_session_on_a_set_up_folder_reports_locked() {
    let dir = TempDir::new().unwrap();
    set_up_and_lock(&session(dir.path()));
    assert_eq!(state(&session(dir.path())), SessionStatus::Locked);
}

#[test]
fn inv_s7_wrong_password_changes_nothing_and_does_not_echo_the_password() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);
    let before = snapshot(dir.path());

    let error = session.unlock_with_password(WRONG_PASSWORD).unwrap_err();
    assert_eq!(error.kind, ErrorKind::WrongPassword);
    assert!(!error.message.contains(WRONG_PASSWORD));
    assert_eq!(state(&session), SessionStatus::Locked);
    assert_eq!(snapshot(dir.path()), before);

    session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn command_errors_serialize_as_kind_and_message() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    let error = session.unlock_with_password(WRONG_PASSWORD).unwrap_err();
    assert_eq!(
        serde_json::to_string(&error).unwrap(),
        r#"{"kind":"WrongPassword","message":"wrong password"}"#
    );
}

#[test]
fn inv_s16_recovery_then_new_password_then_unlock_with_it() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);

    session.recover_with_words(&words).unwrap();
    assert_eq!(state(&session), SessionStatus::Recovered);
    session.set_new_password(NEW_PASSWORD).unwrap();
    assert_eq!(state(&session), SessionStatus::Unlocked);

    session.lock().unwrap();
    assert_eq!(
        kind(session.unlock_with_password(PASSWORD)),
        ErrorKind::WrongPassword
    );
    session.unlock_with_password(NEW_PASSWORD).unwrap();
}

#[test]
fn inv_s16_empty_new_password_keeps_the_recovered_session() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    assert_eq!(kind(session.set_new_password("")), ErrorKind::EmptyPassword);
    assert_eq!(state(&session), SessionStatus::Recovered);

    session.set_new_password(NEW_PASSWORD).unwrap();
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn inv_s16_password_opened_session_cannot_set_a_new_password() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);
    session.unlock_with_password(PASSWORD).unwrap();
    let keyfile = fs::read(dir.path().join("rentbook.keyfile")).unwrap();

    assert_eq!(
        kind(session.set_new_password(NEW_PASSWORD)),
        ErrorKind::WrongState
    );
    assert_eq!(state(&session), SessionStatus::Unlocked);
    assert_eq!(
        fs::read(dir.path().join("rentbook.keyfile")).unwrap(),
        keyfile
    );
}

#[test]
fn inv_s16_locking_a_recovered_session_keeps_the_old_password() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    session.lock().unwrap();
    assert_eq!(state(&session), SessionStatus::Locked);
    session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn inv_s7_wrong_recovery_words_keep_the_session_locked() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);
    let before = snapshot(dir.path());

    assert_eq!(
        kind(session.recover_with_words("invented words")),
        ErrorKind::WrongWordCount
    );
    assert_eq!(state(&session), SessionStatus::Locked);
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn inv_s10_commands_needing_an_open_vault_report_locked_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    assert_eq!(
        kind(session.set_new_password(NEW_PASSWORD)),
        ErrorKind::Locked
    );
    assert_eq!(kind(session.record_activity()), ErrorKind::Locked);
    assert_eq!(kind(session.lock()), ErrorKind::Locked);
}

#[test]
fn inv_s10_opening_twice_is_refused_without_closing_the_vault() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    assert_eq!(
        kind(session.unlock_with_password(PASSWORD)),
        ErrorKind::WrongState
    );
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn inv_s10_stays_unlocked_just_under_the_timeout_and_locks_at_it() {
    let dir = TempDir::new().unwrap();
    let (session, clock) = session_with_clock(dir.path());
    set_up(&session);

    clock.advance(TIMEOUT - Duration::from_secs(1));
    assert!(!session.check_auto_lock());
    assert_eq!(state(&session), SessionStatus::Unlocked);

    clock.advance(Duration::from_secs(1));
    assert!(session.check_auto_lock());
    assert_eq!(state(&session), SessionStatus::Locked);
    assert_eq!(kind(session.record_activity()), ErrorKind::Locked);
}

#[test]
fn inv_s10_recorded_activity_postpones_auto_lock() {
    let dir = TempDir::new().unwrap();
    let (session, clock) = session_with_clock(dir.path());
    set_up(&session);

    clock.advance(TIMEOUT - Duration::from_secs(5));
    session.record_activity().unwrap();
    clock.advance(TIMEOUT - Duration::from_secs(5));
    assert!(!session.check_auto_lock());
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn inv_s10_auto_lock_closes_a_recovered_session_and_keeps_the_old_password() {
    let dir = TempDir::new().unwrap();
    let (session, clock) = session_with_clock(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    clock.advance(TIMEOUT);
    assert!(session.check_auto_lock());
    assert_eq!(state(&session), SessionStatus::Locked);
    session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn inv_s10_auto_lock_does_nothing_while_closed() {
    let dir = TempDir::new().unwrap();
    let (session, clock) = session_with_clock(dir.path());
    clock.advance(TIMEOUT * 2);
    assert!(!session.check_auto_lock());
    assert_eq!(state(&session), SessionStatus::NeedsSetup);
}

#[test]
fn app_timeout_is_the_vault_default() {
    assert_eq!(DEFAULT_INACTIVITY_TIMEOUT, Duration::from_secs(15 * 60));
}

#[test]
fn registered_declared_and_permitted_commands_are_the_same_list() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |file: &str| fs::read_to_string(manifest_dir.join(file)).unwrap();

    let build = read("build.rs");
    let declared: Vec<&str> = build
        .split_once("COMMANDS: &[&str] = &[")
        .unwrap()
        .1
        .split_once("];")
        .unwrap()
        .0
        .split(',')
        .map(|name| name.trim().trim_matches('"'))
        .filter(|name| !name.is_empty())
        .collect();

    let lib = read("src/lib.rs");
    let handler = lib
        .split_once("generate_handler![")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0;
    let mut registered: Vec<&str> = handler
        .split(',')
        .filter_map(|path| path.trim().rsplit("::").next())
        .filter(|name| !name.is_empty())
        .collect();

    let capabilities = read("capabilities/default.json");
    let permissions = capabilities.split_once("\"permissions\"").unwrap().1;
    let mut permitted: Vec<String> = permissions
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();

    let mut expected: Vec<String> = declared
        .iter()
        .map(|name| format!("allow-{}", name.replace('_', "-")))
        .collect();
    let mut declared = declared.clone();
    declared.sort_unstable();
    registered.sort_unstable();
    expected.sort_unstable();
    permitted.sort_unstable();

    assert_eq!(declared.len(), 8);
    assert_eq!(registered, declared);
    assert_eq!(permitted, expected);
}
