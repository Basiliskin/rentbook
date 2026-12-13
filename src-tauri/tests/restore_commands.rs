#![cfg(target_os = "macos")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rentbook_app_lib::commands::backup::{
    export_vault_in, import_vault_with_password_in, ImportChoice,
};
use rentbook_app_lib::commands::documents::{attach_document_in, view_document_in, Upload};
use rentbook_app_lib::commands::restore::{
    restore_vault_with_password_in, restore_vault_with_words_in,
};
use rentbook_app_lib::commands::tenants::{add_tenant_in, list_tenants_in, TenantDto};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::{Session, SessionStatus};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::FixedClock;
use rentbook_vault::{ActivityClock, Argon2Params};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-current-password";
const SOURCE_PASSWORD: &str = "invented-export-password";
const CREATED_AT: i64 = 1_765_000_000;
const TIMEOUT: Duration = Duration::from_secs(60);
const DATA: &str = "invented-data";
const LEASE: &[u8] = b"%PDF-1.7 invented lease kept in the export";
const IN_USE: &str = "another copy of Rentbook is already using this vault";
const NOT_OPEN_FOR_RECORDS: &str = "set a new password before opening your records";

#[derive(Debug, Clone, Copy)]
enum Secret<'a> {
    Password(&'a str),
    Words(&'a str),
}

fn session_at(dir: &Path, start: bool) -> Session {
    let today = Date::from_calendar_date(2026, Month::May, 10).unwrap();
    let params = Argon2Params::insecure_for_tests();
    let session = if start {
        Session::start(dir.to_path_buf(), params, TIMEOUT)
    } else {
        Session::new(dir.to_path_buf(), params, TIMEOUT)
    };
    session.with_date_clock(FixedClock::new(today))
}

fn set_up(session: &Session, password: &str) -> String {
    let words = session.begin_setup("ILS", password).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    words
}

fn add_tenant(session: &Session, name: &str) -> Result<u64, CommandError> {
    add_tenant_in(
        session,
        TenantDetails {
            display_name: name.into(),
            ..TenantDetails::default()
        },
    )
}

fn beside(dir: &Path, suffix: &str) -> PathBuf {
    dir.with_file_name(format!("{DATA}{suffix}"))
}

/// Every file below `dir` with its bytes; empty when `dir` is missing.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.insert(path.clone(), Vec::new());
            files.extend(tree(&path));
        } else {
            files.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    files
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

/// Another installation's vault, with one tenant and one document, and its export file.
struct Source {
    root: TempDir,
    words: String,
    tenants: Vec<TenantDto>,
    lease_id: u64,
    file: PathBuf,
}

impl Source {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        let dir = root.path().join("source");
        fs::create_dir(&dir).unwrap();
        let session = session_at(&dir, false);
        let words = set_up(&session, SOURCE_PASSWORD);
        add_tenant(&session, "Invented Source Tenant").unwrap();
        let lease_id = attach_document_in(
            &session,
            Upload {
                link: None,
                file_name: "lease.pdf".into(),
                mime: "application/pdf".into(),
                bytes: LEASE.to_vec(),
            },
        )
        .unwrap()
        .document_id;
        let folder = root.path().join("invented-folder");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("invented-name.rentbook");
        export_vault_in(&session, &file, CREATED_AT).unwrap();
        let tenants = list_tenants_in(&session).unwrap();
        session.lock().unwrap();
        Self {
            root,
            words,
            tenants,
            lease_id,
            file,
        }
    }

    fn dir(&self) -> PathBuf {
        self.root.path().join("source")
    }

    fn secret(&self, password: bool) -> Secret<'_> {
        if password {
            Secret::Password(SOURCE_PASSWORD)
        } else {
            Secret::Words(&self.words)
        }
    }
}

/// The landlord's own computer: a started session over `invented-data` inside a temporary folder.
struct Computer {
    root: TempDir,
    session: Session,
    choice: ImportChoice,
    words: String,
    tenants: Vec<TenantDto>,
}

impl Computer {
    fn with_clock(clock: Option<PausingClock>) -> Self {
        let root = TempDir::new().unwrap();
        let dir = root.path().join(DATA);
        fs::create_dir(&dir).unwrap();
        let mut session = session_at(&dir, true);
        if let Some(clock) = clock {
            session = session.with_clock(clock);
        }
        let words = set_up(&session, PASSWORD);
        add_tenant(&session, "Invented Current Tenant").unwrap();
        let tenants = list_tenants_in(&session).unwrap();
        Self {
            root,
            session,
            choice: ImportChoice::default(),
            words,
            tenants,
        }
    }

    fn new() -> Self {
        Self::with_clock(None)
    }

    fn dir(&self) -> PathBuf {
        self.root.path().join(DATA)
    }

    fn safety_copy(&self) -> PathBuf {
        beside(&self.dir(), ".safety-copy")
    }

    fn all(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        tree(self.root.path())
    }

    fn status(&self) -> SessionStatus {
        self.session.session_state().unwrap()
    }

    fn choose(&self, file: &Path) {
        self.choice.choose(Some(file.to_path_buf())).unwrap();
    }

    fn restore(&self, secret: Secret) -> Result<(), CommandError> {
        match secret {
            Secret::Password(password) => {
                restore_vault_with_password_in(&self.session, &self.choice, password)
            }
            Secret::Words(words) => restore_vault_with_words_in(&self.session, &self.choice, words),
        }
    }

    fn go_back(&self, secret: Secret) -> Result<(), CommandError> {
        match secret {
            Secret::Password(password) => self.session.go_back_with_password(password),
            Secret::Words(words) => self.session.go_back_with_words(words),
        }
    }

    /// Restores `source` and opens the restored vault, so the vault in use before is the safety
    /// copy.
    fn restored_from(source: &Source) -> Self {
        let computer = Self::new();
        computer.choose(&source.file);
        computer.restore(Secret::Password(SOURCE_PASSWORD)).unwrap();
        computer
            .session
            .unlock_with_password(SOURCE_PASSWORD)
            .unwrap();
        computer
    }

    /// Every one of the six commands, in a fixed order.
    fn all_six(&self, secret: Secret) -> Vec<Result<(), CommandError>> {
        let (password, words) = match secret {
            Secret::Password(text) | Secret::Words(text) => (text, text),
        };
        vec![
            restore_vault_with_password_in(&self.session, &self.choice, password),
            restore_vault_with_words_in(&self.session, &self.choice, words),
            self.session.has_safety_copy().map(drop),
            self.session.go_back_with_password(password),
            self.session.go_back_with_words(words),
            self.session.delete_safety_copy(),
        ]
    }
}

fn assert_has_records_of(session: &Session, source: &Source) {
    assert_eq!(list_tenants_in(session).unwrap(), source.tenants);
    assert_eq!(view_document_in(session, source.lease_id).unwrap(), LEASE);
}

fn assert_refused(result: Result<(), CommandError>, kind: ErrorKind, message: &str) {
    let error = result.unwrap_err();
    assert_eq!((error.kind, error.message.as_str()), (kind, message));
}

#[test]
fn inv_s32_a_restore_with_either_secret_ends_locked_and_opens_the_export() {
    let source = Source::new();

    for password in [true, false] {
        let computer = Computer::new();
        computer.choose(&source.file);

        computer.restore(source.secret(password)).unwrap();

        assert_eq!(computer.status(), SessionStatus::Locked);
        match source.secret(password) {
            Secret::Password(text) => computer.session.unlock_with_password(text).map(drop),
            Secret::Words(words) => {
                computer.session.recover_with_words(words).unwrap();
                computer
                    .session
                    .set_new_password("invented-new-password")
                    .map(drop)
            }
        }
        .unwrap();
        assert_has_records_of(&computer.session, &source);
        assert!(computer.session.has_safety_copy().unwrap());
        assert_refused(
            computer.restore(source.secret(password)),
            ErrorKind::Validation,
            "no file was chosen; choose an export file first",
        );
    }
}

#[test]
fn inv_s32_going_back_with_either_secret_ends_locked_and_opens_the_earlier_vault() {
    let source = Source::new();

    for password in [true, false] {
        let computer = Computer::restored_from(&source);
        let secret = if password {
            Secret::Password(PASSWORD)
        } else {
            Secret::Words(&computer.words)
        };

        computer.go_back(secret).unwrap();

        assert_eq!(computer.status(), SessionStatus::Locked);
        computer.session.unlock_with_password(PASSWORD).unwrap();
        assert_eq!(
            list_tenants_in(&computer.session).unwrap(),
            computer.tenants
        );
        assert!(computer.session.has_safety_copy().unwrap());
        computer.go_back(source.secret(password)).unwrap();
        computer
            .session
            .unlock_with_password(SOURCE_PASSWORD)
            .unwrap();
        assert_has_records_of(&computer.session, &source);
    }
}

#[test]
fn inv_s32_deleting_the_safety_copy_keeps_the_vault_open() {
    let source = Source::new();
    let computer = Computer::restored_from(&source);
    assert!(computer.session.has_safety_copy().unwrap());

    computer.session.delete_safety_copy().unwrap();

    assert_eq!(computer.status(), SessionStatus::Unlocked);
    assert!(!computer.session.has_safety_copy().unwrap());
    assert!(!computer.safety_copy().exists());
    assert!(!beside(&computer.dir(), ".staging").exists());
    assert_has_records_of(&computer.session, &source);
}

#[test]
fn inv_s32_a_failed_restore_keeps_the_vault_open_and_the_file_chosen() {
    let source = Source::new();

    for (wrong, kind) in [
        (
            Secret::Password("invented-wrong-guess"),
            ErrorKind::WrongPassword,
        ),
        (Secret::Words("invented words"), ErrorKind::WrongWordCount),
    ] {
        let computer = Computer::new();
        computer.choose(&source.file);
        let before = computer.all();

        assert_eq!(computer.restore(wrong).unwrap_err().kind, kind);

        assert_eq!(computer.status(), SessionStatus::Unlocked);
        assert_eq!(
            list_tenants_in(&computer.session).unwrap(),
            computer.tenants
        );
        assert_eq!(computer.all(), before);
        computer.restore(source.secret(true)).unwrap();
        assert_eq!(computer.status(), SessionStatus::Locked);
    }
}

#[test]
fn inv_s32_a_failed_go_back_keeps_the_vault_open() {
    let source = Source::new();
    let computer = Computer::restored_from(&source);
    let before = computer.all();

    for wrong in [
        Secret::Password("invented-wrong-guess"),
        Secret::Words("invented words"),
    ] {
        computer.go_back(wrong).unwrap_err();

        assert_eq!(computer.status(), SessionStatus::Unlocked);
        assert_has_records_of(&computer.session, &source);
        assert_eq!(computer.all(), before);
    }
}

#[test]
fn going_back_to_a_copy_without_its_keyfile_says_the_copy_is_incomplete() {
    let source = Source::new();
    let computer = Computer::restored_from(&source);
    fs::remove_file(computer.safety_copy().join("rentbook.keyfile")).unwrap();

    let error = computer.go_back(Secret::Password(PASSWORD)).unwrap_err();

    assert_eq!(error.kind, ErrorKind::DamagedVault);
    assert!(error.message.contains("safety copy is incomplete"));
    assert!(!error.message.contains("no vault is set up"));
    assert_eq!(computer.status(), SessionStatus::Unlocked);
}

/// A started session over an empty data folder with a whole vault beside it as the safety copy.
fn empty_with_safety_copy(source: &Source) -> Computer {
    let root = TempDir::new().unwrap();
    let dir = root.path().join(DATA);
    fs::create_dir(&dir).unwrap();
    copy_dir(&source.dir(), &beside(&dir, ".safety-copy"));
    Computer {
        session: session_at(&dir, true),
        root,
        choice: ImportChoice::default(),
        words: String::new(),
        tenants: Vec::new(),
    }
}

#[test]
fn inv_s32_all_six_are_refused_while_the_vault_is_not_open() {
    let source = Source::new();
    let locked = || (ErrorKind::Locked, "the vault is locked");

    let mut cases = Vec::new();
    let no_vault = empty_with_safety_copy(&source);
    cases.push((no_vault, SessionStatus::NeedsSetup, locked()));
    let pending = empty_with_safety_copy(&source);
    pending.session.begin_setup("ILS", PASSWORD).unwrap();
    cases.push((pending, SessionStatus::PendingSetup, locked()));
    let closed = Computer::restored_from(&source);
    closed.session.lock().unwrap();
    cases.push((closed, SessionStatus::Locked, locked()));
    let recovered = Computer::restored_from(&source);
    recovered.session.lock().unwrap();
    recovered.session.recover_with_words(&source.words).unwrap();
    cases.push((
        recovered,
        SessionStatus::Recovered,
        (ErrorKind::WrongState, NOT_OPEN_FOR_RECORDS),
    ));

    for (computer, status, (kind, message)) in cases {
        computer.choose(&source.file);
        assert_eq!(computer.status(), status);
        let before = computer.all();

        for secret in [source.secret(true), source.secret(false)] {
            for result in computer.all_six(secret) {
                assert_refused(result, kind, message);
            }
        }

        assert_eq!(computer.all(), before, "{status:?}");
        assert_eq!(computer.status(), status);
    }
}

#[test]
fn inv_s29_a_second_running_copy_is_refused_everywhere_and_changes_nothing() {
    let source = Source::new();
    let first = Computer::new();
    first.session.lock().unwrap();
    let second = session_at(&first.dir(), true);
    first.choose(&source.file);
    let before = first.all();
    let in_use = |result: Result<(), CommandError>| {
        assert_refused(result, ErrorKind::WrongState, IN_USE);
    };

    in_use(second.session_state().map(drop));
    in_use(second.begin_setup("ILS", PASSWORD).map(drop));
    in_use(second.confirm_setup(&first.words).map(drop));
    in_use(second.unlock_with_password(PASSWORD).map(drop));
    in_use(second.recover_with_words(&first.words));
    in_use(second.set_new_password(PASSWORD).map(drop));
    in_use(import_vault_with_password_in(
        &second,
        &first.choice,
        SOURCE_PASSWORD,
    ));

    assert_eq!(first.all(), before);
    first.session.unlock_with_password(PASSWORD).unwrap();
    drop(first.session);
    let after_quit = session_at(&first.root.path().join(DATA), true);
    assert_eq!(after_quit.session_state().unwrap(), SessionStatus::Locked);
}

#[test]
fn inv_s29_the_app_session_removes_a_leftover_staging_folder_at_launch() {
    let computer = Computer::new();
    let dir = computer.dir();
    drop(computer.session);
    let staging = beside(&dir, ".staging");
    fs::create_dir(&staging).unwrap();
    fs::write(
        staging.join("rentbook.db"),
        b"invented half-restored database",
    )
    .unwrap();

    let session = session_at(&dir, true);

    assert!(!staging.exists());
    session.unlock_with_password(PASSWORD).unwrap();
}

#[test]
fn a_lock_file_that_cannot_be_used_still_opens_the_vault_but_refuses_to_switch_it() {
    let source = Source::new();
    let computer = Computer::new();
    let dir = computer.dir();
    drop(computer.session);
    let lock = beside(&dir, ".lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let staging = beside(&dir, ".staging");
    fs::create_dir(&staging).unwrap();
    fs::write(
        staging.join("rentbook.db"),
        b"invented half-restored database",
    )
    .unwrap();
    let computer = Computer {
        session: session_at(&dir, true),
        ..computer
    };

    computer.session.unlock_with_password(PASSWORD).unwrap();

    assert!(staging.join("rentbook.db").exists());
    computer.choose(&source.file);
    let before = computer.all();
    let no_lock = "restoring and the safety copy are not available because Rentbook could not \
                   lock its data folder; close Rentbook and open it again";
    let results = computer.all_six(source.secret(true));
    for (index, result) in results.into_iter().enumerate() {
        if index == 2 {
            result.unwrap();
        } else {
            assert_refused(result, ErrorKind::WrongState, no_lock);
        }
    }
    assert_eq!(computer.all(), before);
    assert_eq!(computer.status(), SessionStatus::Unlocked);
}

#[test]
fn a_session_made_with_new_takes_no_lock_and_creates_nothing_beside_the_folder() {
    let root = TempDir::new().unwrap();
    let dir = root.path().join(DATA);
    fs::create_dir(&dir).unwrap();
    let session = session_at(&dir, false);
    set_up(&session, PASSWORD);

    let names: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, [DATA]);
    let second = session_at(&dir, true);
    assert_eq!(second.session_state().unwrap(), SessionStatus::Locked);
}

#[test]
fn setup_and_first_run_import_leave_a_safety_copy_beside_an_empty_folder_alone() {
    let source = Source::new();

    let set_up_here = empty_with_safety_copy(&source);
    let copy = tree(&set_up_here.safety_copy());
    set_up(&set_up_here.session, PASSWORD);
    assert_eq!(set_up_here.status(), SessionStatus::Unlocked);
    assert_eq!(tree(&set_up_here.safety_copy()), copy);

    let imported_here = empty_with_safety_copy(&source);
    let copy = tree(&imported_here.safety_copy());
    imported_here.choose(&source.file);
    import_vault_with_password_in(
        &imported_here.session,
        &imported_here.choice,
        SOURCE_PASSWORD,
    )
    .unwrap();
    assert_eq!(imported_here.status(), SessionStatus::Locked);
    assert_eq!(tree(&imported_here.safety_copy()), copy);
    imported_here
        .session
        .unlock_with_password(SOURCE_PASSWORD)
        .unwrap();
    assert_has_records_of(&imported_here.session, &source);
}

/// An activity clock that stops the thread reading it once, when armed, so a test can act while a
/// command holds the session. It returns the time from before the stop.
#[derive(Clone)]
struct PausingClock(Arc<PauseState>);

struct PauseState {
    start: Instant,
    shared: Mutex<Pause>,
    changed: Condvar,
}

#[derive(Default)]
struct Pause {
    offset: Duration,
    armed: bool,
    paused: bool,
    released: bool,
}

impl PausingClock {
    fn new() -> Self {
        Self(Arc::new(PauseState {
            start: Instant::now(),
            shared: Mutex::new(Pause::default()),
            changed: Condvar::new(),
        }))
    }

    fn update(&self, change: impl FnOnce(&mut Pause)) {
        change(&mut self.0.shared.lock().unwrap());
        self.0.changed.notify_all();
    }

    fn arm(&self) {
        self.update(|pause| pause.armed = true);
    }

    fn wait_until_paused(&self) {
        let shared = self.0.shared.lock().unwrap();
        drop(
            self.0
                .changed
                .wait_while(shared, |pause| !pause.paused)
                .unwrap(),
        );
    }

    fn advance(&self, by: Duration) {
        self.update(|pause| pause.offset += by);
    }

    fn release(&self) {
        self.update(|pause| pause.released = true);
    }
}

impl ActivityClock for PausingClock {
    fn now(&self) -> Instant {
        let mut pause = self.0.shared.lock().unwrap();
        let now = self.0.start + pause.offset;
        if pause.armed {
            pause.armed = false;
            pause.paused = true;
            self.0.changed.notify_all();
            pause = self
                .0
                .changed
                .wait_while(pause, |pause| !pause.released)
                .unwrap();
            pause.paused = false;
            pause.released = false;
        }
        now
    }
}

/// Lets a command queue up behind the session before the paused one goes on.
fn let_it_queue() {
    thread::sleep(Duration::from_millis(100));
}

#[test]
fn inv_s32_a_write_and_an_auto_lock_during_a_restore_wait_and_reach_neither_vault() {
    let source = Source::new();
    let clock = PausingClock::new();
    let computer = Arc::new(Computer::with_clock(Some(clock.clone())));
    computer.choose(&source.file);

    clock.arm();
    let restoring = {
        let computer = Arc::clone(&computer);
        thread::spawn(move || computer.restore(Secret::Password(SOURCE_PASSWORD)))
    };
    clock.wait_until_paused();
    let writing = {
        let computer = Arc::clone(&computer);
        thread::spawn(move || add_tenant(&computer.session, "Invented Queued Tenant"))
    };
    let auto_locking = {
        let computer = Arc::clone(&computer);
        thread::spawn(move || computer.session.check_auto_lock())
    };
    let_it_queue();
    clock.advance(TIMEOUT * 2);
    clock.release();

    restoring.join().unwrap().unwrap();
    assert_eq!(writing.join().unwrap().unwrap_err().kind, ErrorKind::Locked);
    assert!(!auto_locking.join().unwrap());
    assert_eq!(computer.status(), SessionStatus::Locked);
    computer
        .session
        .unlock_with_password(SOURCE_PASSWORD)
        .unwrap();
    assert_has_records_of(&computer.session, &source);
    computer.go_back(Secret::Password(PASSWORD)).unwrap();
    computer.session.unlock_with_password(PASSWORD).unwrap();
    assert_eq!(
        list_tenants_in(&computer.session).unwrap(),
        computer.tenants
    );
}

#[test]
fn inv_s32_a_restore_that_fails_after_the_timeout_passed_keeps_the_vault_open_with_its_error() {
    let source = Source::new();
    let clock = PausingClock::new();
    let computer = Arc::new(Computer::with_clock(Some(clock.clone())));
    computer.choose(&source.file);

    clock.arm();
    let restoring = {
        let computer = Arc::clone(&computer);
        thread::spawn(move || computer.restore(Secret::Password("invented-wrong-guess")))
    };
    clock.wait_until_paused();
    let auto_locking = {
        let computer = Arc::clone(&computer);
        thread::spawn(move || computer.session.check_auto_lock())
    };
    let_it_queue();
    clock.advance(TIMEOUT * 2);
    clock.release();

    let error = restoring.join().unwrap().unwrap_err();
    assert_eq!(error.kind, ErrorKind::WrongPassword);
    assert!(!auto_locking.join().unwrap());
    assert_eq!(computer.status(), SessionStatus::Unlocked);
    assert_eq!(
        list_tenants_in(&computer.session).unwrap(),
        computer.tenants
    );
}

#[test]
fn inv_s32_no_restore_or_safety_copy_error_names_a_path_or_a_folder() {
    let source = Source::new();
    let mut errors = Vec::new();

    let computer = Computer::new();
    for secret in [Secret::Password(PASSWORD), Secret::Words(&computer.words)] {
        errors.extend(computer.go_back(secret).err());
    }
    errors.extend(computer.session.delete_safety_copy().err());
    errors.extend(computer.restore(Secret::Password(SOURCE_PASSWORD)).err());
    computer.choose(&source.file);
    let good = fs::read(&source.file).unwrap();
    for damaged in [&b"invented notes"[..], &good[..good.len() / 2]] {
        fs::write(&source.file, damaged).unwrap();
        for secret in [source.secret(true), source.secret(false)] {
            errors.extend(computer.restore(secret).err());
        }
    }
    fs::remove_file(&source.file).unwrap();
    errors.extend(computer.restore(source.secret(true)).err());
    fs::create_dir(&source.file).unwrap();
    errors.extend(computer.restore(source.secret(true)).err());
    fs::remove_dir(&source.file).unwrap();
    fs::write(&source.file, &good).unwrap();

    let switched = Computer::restored_from(&source);
    for wrong in [
        Secret::Password("invented-wrong-guess"),
        Secret::Words("invented words"),
    ] {
        errors.extend(switched.go_back(wrong).err());
    }
    fs::remove_file(switched.safety_copy().join("rentbook.db")).unwrap();
    errors.extend(switched.go_back(Secret::Password(PASSWORD)).err());
    switched.session.lock().unwrap();
    for result in switched.all_six(Secret::Password(PASSWORD)) {
        errors.extend(result.err());
    }

    assert_eq!(errors.len(), 19);
    for error in errors {
        for part in [
            "/",
            DATA,
            "invented-folder",
            "invented-name",
            ".staging",
            ".safety-copy",
            ".lock",
            "rentbook.db",
            "rentbook.keyfile",
        ] {
            assert!(!error.message.contains(part), "{}", error.message);
        }
    }
}

/// The parameters of a command as `name: Type` lines, and its return type.
fn signature(command: &str) -> (Vec<String>, String) {
    let source = include_str!("../src/commands/restore.rs");
    let rest = source
        .split_once(&format!("pub async fn {command}("))
        .unwrap()
        .1;
    let (parameters, rest) = rest.split_once(") -> ").unwrap();
    let result = rest.split_once(" {").unwrap().0;
    let parameters = parameters
        .lines()
        .map(|line| line.trim().trim_end_matches(',').to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    (parameters, result.to_owned())
}

#[test]
fn inv_s32_no_restore_command_takes_or_returns_a_path() {
    let session = "session: State<'_, Arc<Session>>";
    let choice = "choice: State<'_, Arc<ImportChoice>>";
    let done = "Result<(), CommandError>";

    for (command, parameters, result) in [
        (
            "restore_vault_with_password",
            vec![session, choice, "password: String"],
            done,
        ),
        (
            "restore_vault_with_words",
            vec![session, choice, "words: String"],
            done,
        ),
        (
            "has_safety_copy",
            vec![session],
            "Result<bool, CommandError>",
        ),
        (
            "go_back_with_password",
            vec![session, "password: String"],
            done,
        ),
        ("go_back_with_words", vec![session, "words: String"], done),
        ("delete_safety_copy", vec![session], done),
    ] {
        let expected: Vec<String> = parameters.into_iter().map(str::to_owned).collect();
        assert_eq!(
            signature(command),
            (expected, result.to_owned()),
            "{command}"
        );
    }
    let source = include_str!("../src/commands/restore.rs");
    assert_eq!(source.matches("#[tauri::command]").count(), 6);
}
