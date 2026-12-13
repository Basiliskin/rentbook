use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rentbook_app_lib::commands::backup::{
    export_vault_in, import_vault_with_password_in, import_vault_with_words_in,
    suggested_file_name_in, ExportVaultDto, ImportChoice, LeftOutDocumentDto,
};
use rentbook_app_lib::commands::documents::{
    attach_document_in, list_documents_in, view_document_in, Upload,
};
use rentbook_app_lib::commands::properties::{add_property_in, AddressInput};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::{Session, SessionStatus};
use rentbook_core::documents::domain::{BlobAddress, DocumentLink, EntityKind};
use rentbook_core::shared::{Currency, DocumentId, FixedClock};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, ActivityClock, Argon2Params,
    Migration, VaultError,
};
use serde_json::json;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const CREATED_AT: i64 = 1_765_000_000;
const TIMEOUT: Duration = Duration::from_secs(60);
const LEASE: &[u8] = b"%PDF-1.7 invented lease";
const RECEIPT: &[u8] = b"%PDF-1.7 invented receipt";
const PHOTO: &[u8] = b"\x89PNG\r\n\x1a\ninvented photo body";

struct Profile {
    root: TempDir,
    session: Session,
    words: String,
}

impl Profile {
    fn vault(&self) -> PathBuf {
        self.root.path().join("vault")
    }

    fn outside(&self) -> PathBuf {
        self.root.path().join("outside")
    }

    fn export(&self, file: &Path) -> Result<ExportVaultDto, CommandError> {
        export_vault_in(&self.session, file, CREATED_AT)
    }

    fn attach(&self, name: &str, bytes: &[u8]) -> u64 {
        self.attach_to(None, name, bytes)
    }

    fn attach_to(&self, link: Option<DocumentLink>, name: &str, bytes: &[u8]) -> u64 {
        let upload = Upload {
            link,
            file_name: name.into(),
            mime: "application/pdf".into(),
            bytes: bytes.to_vec(),
        };
        attach_document_in(&self.session, upload)
            .unwrap()
            .document_id
    }

    fn stored_file(&self, document_id: u64) -> PathBuf {
        let address: BlobAddress = self
            .session
            .with_store(|store, _| {
                let id = DocumentId::from_raw(document_id);
                Ok(store.run(
                    |tx| {
                        let document = tx.documents().0.get(id)?.unwrap();
                        Ok((document.blob_address().clone(), Vec::<()>::new()))
                    },
                    &[],
                )?)
            })
            .unwrap();
        self.vault().join("blobs").join(address.as_str())
    }
}

fn profile_with(adapt: impl FnOnce(Session) -> Session) -> Profile {
    let root = TempDir::new().unwrap();
    let vault = root.path().join("vault");
    fs::create_dir(&vault).unwrap();
    fs::create_dir(root.path().join("outside")).unwrap();
    let session = adapt(session_in(&vault));
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    Profile {
        root,
        session,
        words,
    }
}

fn open_profile() -> Profile {
    profile_with(|session| session)
}

fn exported(left_out: Vec<LeftOutDocumentDto>) -> ExportVaultDto {
    ExportVaultDto::Exported { left_out }
}

fn is_empty(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn an_export_holds_every_document_and_can_be_imported() {
    let profile = open_profile();
    let lease = profile.attach("lease.pdf", LEASE);
    let file = profile.outside().join("export.rentbook");

    assert_eq!(profile.export(&file).unwrap(), exported(Vec::new()));

    let target = profile.root.path().join("imported");
    import_with_password_with(&target, &file, PASSWORD, rentbook_store::migrations()).unwrap();
    let name = profile.stored_file(lease);
    let imported = target.join("blobs").join(name.file_name().unwrap());
    assert_eq!(fs::read(imported).unwrap(), fs::read(name).unwrap());
}

#[test]
fn left_out_documents_with_the_same_name_can_be_told_apart() {
    let profile = open_profile();
    let missing = profile.attach("scan.pdf", LEASE);
    let damaged = profile.attach("scan.pdf", RECEIPT);
    profile.attach("kept.pdf", b"%PDF-1.7 invented kept file");
    fs::remove_file(profile.stored_file(missing)).unwrap();
    fs::write(profile.stored_file(damaged), b"invented damage").unwrap();
    let file = profile.outside().join("export.rentbook");

    let result = profile.export(&file).unwrap();

    let row = |id| LeftOutDocumentDto {
        id,
        original_name: "scan.pdf".into(),
        added_at: "2026-05-10".into(),
    };
    assert_ne!(missing, damaged);
    assert_eq!(result, exported(vec![row(missing), row(damaged)]));
    assert!(file.exists());
}

#[test]
fn results_reach_the_webview_in_the_contract_shape() {
    let left_out = LeftOutDocumentDto {
        id: 7,
        original_name: "scan.pdf".into(),
        added_at: "2026-05-10".into(),
    };

    assert_eq!(
        serde_json::to_value(ExportVaultDto::Cancelled).unwrap(),
        json!({ "kind": "cancelled" })
    );
    assert_eq!(
        serde_json::to_value(exported(vec![left_out])).unwrap(),
        json!({
            "kind": "exported",
            "leftOut": [{ "id": 7, "originalName": "scan.pdf", "addedAt": "2026-05-10" }]
        })
    );
}

#[test]
fn the_suggested_file_name_carries_todays_local_date() {
    let profile = open_profile();

    assert_eq!(
        suggested_file_name_in(&profile.session).unwrap(),
        "Rentbook 2026-05-10.rentbook"
    );
}

#[test]
fn a_vault_that_is_not_unlocked_is_never_exported() {
    let profile = open_profile();
    let file = profile.outside().join("export.rentbook");

    profile.session.lock().unwrap();
    assert_eq!(profile.export(&file).unwrap_err().kind, ErrorKind::Locked);
    assert_eq!(
        suggested_file_name_in(&profile.session).unwrap_err().kind,
        ErrorKind::Locked
    );

    profile.session.recover_with_words(&profile.words).unwrap();
    let refusal = profile.export(&file).unwrap_err();
    assert_eq!(refusal.kind, ErrorKind::WrongState);
    assert_eq!(
        refusal.message,
        "set a new password before opening your records"
    );
    assert!(is_empty(&profile.outside()));
}

#[test]
fn a_vault_locked_while_the_save_window_was_open_is_not_exported() {
    let profile = open_profile();
    let name = suggested_file_name_in(&profile.session).unwrap();

    profile.session.lock().unwrap();

    let refusal = profile.export(&profile.outside().join(name)).unwrap_err();
    assert_eq!(refusal.kind, ErrorKind::Locked);
    assert!(is_empty(&profile.outside()));
}

#[test]
fn an_unreachable_folder_gives_the_export_storage_text() {
    let profile = open_profile();

    let error = profile
        .export(&profile.outside().join("gone").join("export.rentbook"))
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Storage);
    assert!(error.message.contains("free space"));
    assert!(!error.message.contains("gone"));
}

#[cfg(unix)]
#[test]
fn a_folder_that_refuses_writes_gives_the_export_storage_text_and_keeps_the_old_file() {
    use std::os::unix::fs::PermissionsExt;

    let profile = open_profile();
    let outside = profile.outside();
    let file = outside.join("export.rentbook");
    fs::write(&file, b"earlier export").unwrap();
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o555)).unwrap();

    let result = profile.export(&file);

    fs::set_permissions(&outside, fs::Permissions::from_mode(0o755)).unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Storage);
    assert!(error.message.contains("can write to it"));
    assert_eq!(fs::read(&file).unwrap(), b"earlier export");
}

/// Once armed, gives the old time to the first reader and a time past the timeout to every later
/// one, as if the work between the first two readings took that long.
#[derive(Clone)]
struct LongWorkClock {
    start: Instant,
    reads_since_armed: Arc<AtomicUsize>,
}

const NOT_ARMED: usize = usize::MAX;

impl LongWorkClock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            reads_since_armed: Arc::new(AtomicUsize::new(NOT_ARMED)),
        }
    }

    fn arm(&self) {
        self.reads_since_armed.store(0, Ordering::SeqCst);
    }
}

impl ActivityClock for LongWorkClock {
    fn now(&self) -> Instant {
        match self.reads_since_armed.load(Ordering::SeqCst) {
            NOT_ARMED => self.start,
            0 => {
                self.reads_since_armed.store(1, Ordering::SeqCst);
                self.start
            }
            _ => self.start + TIMEOUT * 2,
        }
    }
}

#[test]
fn a_long_export_does_not_lock_the_vault_when_it_ends() {
    let clock = LongWorkClock::new();
    let profile = profile_with(|session| session.with_clock(clock.clone()));

    clock.arm();
    profile
        .export(&profile.outside().join("export.rentbook"))
        .unwrap();

    assert!(!profile.session.check_auto_lock());
    assert_eq!(
        profile.session.session_state().unwrap(),
        SessionStatus::Unlocked
    );
}

#[test]
fn a_long_export_that_fails_does_not_lock_the_vault_either() {
    let clock = LongWorkClock::new();
    let profile = profile_with(|session| session.with_clock(clock.clone()));

    clock.arm();
    profile
        .export(&profile.outside().join("gone").join("export.rentbook"))
        .unwrap_err();

    assert!(!profile.session.check_auto_lock());
}

fn assert_refused_inside_the_vault(profile: &Profile, file: &Path) {
    let error = profile.export(file).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Validation, "{file:?}");
    assert!(!error.message.contains('/'), "{}", error.message);
}

#[test]
fn inv_s26_an_export_is_never_written_inside_the_vault_folder() {
    let profile = open_profile();
    profile.attach("lease.pdf", LEASE);
    let vault = profile.vault();
    let names = |dir: &Path| {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let before = (names(&vault), names(&vault.join("blobs")));

    for file in [
        vault.join("export.rentbook"),
        vault.join("blobs").join("export.rentbook"),
        vault.join("blobs").join("..").join("export.rentbook"),
        profile.outside().join("../vault/export.rentbook"),
    ] {
        assert_refused_inside_the_vault(&profile, &file);
    }

    assert_eq!((names(&vault), names(&vault.join("blobs"))), before);
}

#[test]
fn inv_s26_the_vaults_own_files_are_never_replaced_by_an_export() {
    let profile = open_profile();

    for name in ["rentbook.db", "rentbook.keyfile"] {
        let file = profile.vault().join(name);
        let before = fs::read(&file).unwrap();

        assert_refused_inside_the_vault(&profile, &file);

        assert_eq!(fs::read(&file).unwrap(), before);
    }
}

#[cfg(unix)]
#[test]
fn inv_s26_a_link_does_not_lead_an_export_into_the_vault() {
    use std::os::unix::fs::symlink;

    let profile = open_profile();
    profile.attach("lease.pdf", LEASE);
    let folder_link = profile.outside().join("shortcut");
    symlink(profile.vault(), &folder_link).unwrap();
    let keyfile = profile.vault().join("rentbook.keyfile");
    let before = fs::read(&keyfile).unwrap();

    assert_refused_inside_the_vault(&profile, &folder_link.join("export.rentbook"));
    assert_refused_inside_the_vault(&profile, &folder_link.join("blobs/../export.rentbook"));

    let file_link = profile.outside().join("export.rentbook");
    symlink(&keyfile, &file_link).unwrap();
    profile.export(&file_link).unwrap();
    assert_eq!(fs::read(&keyfile).unwrap(), before);
    assert!(!file_link.is_symlink());
}

#[cfg(unix)]
#[test]
fn inv_s26_an_export_is_never_written_into_the_staging_or_safety_copy_folder() {
    use std::os::unix::fs::symlink;

    let profile = open_profile();
    let root = profile.root.path();
    for name in ["vault.staging", "vault.safety-copy"] {
        let place = root.join(name);
        fs::create_dir_all(place.join("blobs")).unwrap();
        fs::write(place.join("rentbook.db"), b"invented copy").unwrap();
        let before = all_files(&place);
        let link = profile.outside().join(format!("link-to-{name}"));
        symlink(&place, &link).unwrap();

        for file in [
            place.join("export.rentbook"),
            place.join("blobs").join("export.rentbook"),
            place.join("rentbook.db"),
            profile
                .outside()
                .join("..")
                .join(name)
                .join("export.rentbook"),
            link.join("export.rentbook"),
        ] {
            assert_refused_inside_the_vault(&profile, &file);
        }

        assert_eq!(all_files(&place), before);
    }
}

#[cfg(unix)]
#[test]
fn inv_s26_an_export_never_replaces_a_place_beside_the_vault_by_name() {
    use std::os::unix::fs::symlink;

    let profile = open_profile();
    let root = profile.root.path();
    let lock = root.join("vault.lock");
    fs::write(&lock, b"").unwrap();
    let parent_link = profile.outside().join("link-to-parent");
    symlink(root, &parent_link).unwrap();

    for name in [
        "vault.staging",
        "vault.safety-copy",
        "vault.lock",
        "VAULT.LOCK",
        "Vault.Safety-Copy",
    ] {
        assert_refused_inside_the_vault(&profile, &root.join(name));
        assert_refused_inside_the_vault(&profile, &parent_link.join(name));
        assert_refused_inside_the_vault(&profile, &profile.outside().join("..").join(name));
    }

    assert_eq!(fs::read(&lock).unwrap(), b"");
    assert!(!root.join("vault.staging").exists());
    assert!(!root.join("vault.safety-copy").exists());
}

#[test]
fn an_export_beside_the_vault_works_when_no_neighbour_exists() {
    let profile = open_profile();
    let file = profile.root.path().join("vault export.rentbook");

    assert_eq!(profile.export(&file).unwrap(), exported(Vec::new()));
    assert!(file.exists());
}

#[test]
fn a_folder_whose_name_only_starts_like_the_vaults_is_accepted() {
    let profile = open_profile();
    let sibling = profile.root.path().join("vault-backup");
    fs::create_dir(&sibling).unwrap();

    let file = sibling.join("export.rentbook");
    assert_eq!(profile.export(&file).unwrap(), exported(Vec::new()));
    assert!(file.exists());
}

/// A computer Rentbook was just installed on: the app's empty folder and a choice of nothing.
struct NewComputer {
    root: TempDir,
    session: Session,
    choice: ImportChoice,
}

#[derive(Debug, Clone, Copy)]
enum Secret<'a> {
    Password(&'a str),
    Words(&'a str),
}

impl NewComputer {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join("vault")).unwrap();
        let session = session_in(&root.path().join("vault"));
        Self {
            root,
            session,
            choice: ImportChoice::default(),
        }
    }

    fn with_chosen(file: &Path) -> Self {
        let computer = Self::new();
        computer.choice.choose(Some(file.to_path_buf())).unwrap();
        computer
    }

    fn vault(&self) -> PathBuf {
        self.root.path().join("vault")
    }

    fn import(&self, secret: Secret) -> Result<(), CommandError> {
        match secret {
            Secret::Password(password) => {
                import_vault_with_password_in(&self.session, &self.choice, password)
            }
            Secret::Words(words) => import_vault_with_words_in(&self.session, &self.choice, words),
        }
    }

    fn status(&self) -> SessionStatus {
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

/// Every file below `dir` with its bytes.
fn all_files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(all_files(&path));
        } else {
            files.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    files
}

fn export_of(profile: &Profile) -> PathBuf {
    let file = profile.outside().join("export.rentbook");
    profile.export(&file).unwrap();
    file
}

fn add_invented_property(session: &Session) -> u64 {
    let address = AddressInput {
        street: "Invented St".into(),
        house_number: None,
        city: "Haifa".into(),
        postal_code: None,
        country: "IL".into(),
    };
    add_property_in(session, address).unwrap()
}

fn on_property(entity_id: u64) -> Option<DocumentLink> {
    Some(DocumentLink {
        kind: EntityKind::Property,
        entity_id,
    })
}

fn assert_refused(result: Result<(), CommandError>, kind: ErrorKind, message: &str) {
    let error = result.unwrap_err();
    assert_eq!((error.kind, error.message.as_str()), (kind, message));
}

#[test]
fn an_export_imported_with_either_secret_opens_with_the_same_records_and_documents() {
    let profile = open_profile();
    let property = add_invented_property(&profile.session);
    let photo = profile.attach_to(on_property(property), "kitchen.png", PHOTO);
    let lease = profile.attach_to(on_property(property), "lease.pdf", LEASE);
    let listed = list_documents_in(&profile.session, "property", property).unwrap();
    let file = export_of(&profile);

    for secret in [Secret::Password(PASSWORD), Secret::Words(&profile.words)] {
        let computer = NewComputer::with_chosen(&file);
        assert_eq!(computer.status(), SessionStatus::NeedsSetup);

        computer.import(secret).unwrap();

        assert_eq!(computer.status(), SessionStatus::Locked, "{secret:?}");
        computer.session.unlock_with_password(PASSWORD).unwrap();
        let restored = &computer.session;
        assert_eq!(view_document_in(restored, photo).unwrap(), PHOTO);
        assert_eq!(view_document_in(restored, lease).unwrap(), LEASE);
        assert_eq!(
            list_documents_in(restored, "property", property).unwrap(),
            listed
        );
    }
}

#[test]
fn a_left_out_document_keeps_its_entry_and_links_after_an_import() {
    let profile = open_profile();
    let property = add_invented_property(&profile.session);
    let lost = profile.attach_to(on_property(property), "lease.pdf", LEASE);
    let kept = profile.attach_to(on_property(property), "receipt.pdf", RECEIPT);
    fs::remove_file(profile.stored_file(lost)).unwrap();
    let listed = list_documents_in(&profile.session, "property", property).unwrap();
    let computer = NewComputer::with_chosen(&export_of(&profile));

    computer.import(Secret::Password(PASSWORD)).unwrap();
    computer.session.unlock_with_password(PASSWORD).unwrap();

    assert_eq!(listed.len(), 2);
    assert_eq!(
        list_documents_in(&computer.session, "property", property).unwrap(),
        listed
    );
    assert_refused(
        view_document_in(&computer.session, lost).map(drop),
        ErrorKind::DocumentFileMissing,
        "file not available in this profile",
    );
    assert_eq!(view_document_in(&computer.session, kept).unwrap(), RECEIPT);
}

#[test]
fn a_wrong_secret_can_be_retyped_without_choosing_the_file_again() {
    let profile = open_profile();
    let file = export_of(&profile);
    let other_words = open_profile().words;

    for (wrong, right, kind, message) in [
        (
            Secret::Password("invented-wrong-guess"),
            Secret::Password(PASSWORD),
            ErrorKind::WrongPassword,
            "wrong password",
        ),
        (
            Secret::Words(&other_words),
            Secret::Words(&profile.words),
            ErrorKind::WrongRecoveryKey,
            "wrong recovery key",
        ),
    ] {
        let computer = NewComputer::with_chosen(&file);

        assert_refused(computer.import(wrong), kind, message);
        assert_eq!(computer.status(), SessionStatus::NeedsSetup);

        computer.import(right).unwrap();
        assert_eq!(computer.status(), SessionStatus::Locked);
    }
}

#[test]
fn a_cancelled_window_keeps_the_earlier_choice_and_another_file_replaces_it() {
    let profile = open_profile();
    let file = export_of(&profile);
    let unrelated = profile.outside().join("notes.rentbook");
    fs::write(&unrelated, b"invented notes").unwrap();
    let computer = NewComputer::new();

    let name = computer.choice.choose(Some(unrelated));
    assert_eq!(name.as_deref(), Some("notes.rentbook"));
    assert_eq!(
        computer
            .import(Secret::Password(PASSWORD))
            .unwrap_err()
            .kind,
        ErrorKind::DamagedVault
    );

    let name = computer.choice.choose(Some(file));
    assert_eq!(name.as_deref(), Some("export.rentbook"));
    assert_eq!(computer.choice.choose(None), None);
    computer.import(Secret::Password(PASSWORD)).unwrap();
}

#[test]
fn nothing_is_imported_before_a_file_is_chosen_or_again_after_a_success() {
    let profile = open_profile();
    let computer = NewComputer::new();
    let secrets = [Secret::Password(PASSWORD), Secret::Words(&profile.words)];
    let no_file = "no file was chosen; choose an export file first";

    for secret in secrets {
        assert_refused(computer.import(secret), ErrorKind::Validation, no_file);
    }
    computer.choice.choose(Some(export_of(&profile)));
    computer.import(secrets[0]).unwrap();
    for secret in secrets {
        assert_refused(computer.import(secret), ErrorKind::Validation, no_file);
    }
}

/// Takes a new computer's app from an Empty profile to `status`.
fn bring_to(session: &Session, status: SessionStatus) {
    if status == SessionStatus::NeedsSetup {
        return;
    }
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    if status == SessionStatus::PendingSetup {
        return;
    }
    session.confirm_setup(&words).unwrap();
    if status == SessionStatus::Unlocked {
        return;
    }
    session.lock().unwrap();
    if status == SessionStatus::Recovered {
        session.recover_with_words(&words).unwrap();
    }
}

#[test]
fn import_is_refused_and_changes_nothing_unless_the_profile_is_empty() {
    let profile = open_profile();
    let file = export_of(&profile);
    let already_open = (ErrorKind::WrongState, "the vault is already open");

    for (status, (kind, message)) in [
        (
            SessionStatus::PendingSetup,
            (
                ErrorKind::WrongState,
                "setup was started but not finished; close Rentbook and open it again to import",
            ),
        ),
        (
            SessionStatus::Locked,
            (
                ErrorKind::AlreadySetUp,
                "a vault is already set up in this folder",
            ),
        ),
        (SessionStatus::Recovered, already_open),
        (SessionStatus::Unlocked, already_open),
    ] {
        for secret in [Secret::Password(PASSWORD), Secret::Words(&profile.words)] {
            let computer = NewComputer::with_chosen(&file);
            bring_to(&computer.session, status);
            assert_eq!(computer.status(), status);
            let before = all_files(&computer.vault());

            assert_refused(computer.import(secret), kind, message);

            assert_eq!(all_files(&computer.vault()), before, "{status:?}");
            assert_eq!(computer.status(), status);
        }
    }
}

#[test]
fn import_is_refused_over_a_database_left_without_a_keyfile() {
    let profile = open_profile();
    let file = export_of(&profile);

    for secret in [Secret::Password(PASSWORD), Secret::Words(&profile.words)] {
        let computer = NewComputer::with_chosen(&file);
        fs::write(computer.vault().join("rentbook.db"), b"invented leftover").unwrap();
        let before = all_files(&computer.vault());

        assert_refused(
            computer.import(secret),
            ErrorKind::LeftoverDatabase,
            "this folder holds a database from an unfinished setup; it was left untouched",
        );

        assert_eq!(all_files(&computer.vault()), before);
    }
}

#[test]
fn a_refused_import_keeps_a_pending_setup_and_the_unlock_text() {
    let profile = open_profile();
    let computer = NewComputer::with_chosen(&export_of(&profile));
    let words = computer.session.begin_setup("ILS", PASSWORD).unwrap();

    computer.import(Secret::Password(PASSWORD)).unwrap_err();

    assert_refused(
        computer.session.unlock_with_password(PASSWORD).map(drop),
        ErrorKind::WrongState,
        "setup is not finished",
    );
    computer.session.confirm_setup(&words.join(" ")).unwrap();
    assert_eq!(computer.status(), SessionStatus::Unlocked);
}

/// An export written by a later version of Rentbook, and its recovery words.
fn export_with_a_newer_schema(root: &Path) -> (PathBuf, String) {
    let mut migrations = rentbook_store::migrations().to_vec();
    migrations.push(Migration::new(
        99,
        "CREATE TABLE invented_newer (id INTEGER);",
    ));
    let source = root.join("newer");
    fs::create_dir(&source).unwrap();
    let pending = begin_setup(
        &source,
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, &migrations).unwrap();
    let file = root.join("newer.rentbook");
    let outcome = vault.export_to(&file, CREATED_AT, &[]).unwrap();
    assert!(outcome.left_out.is_empty());
    (file, words)
}

#[test]
fn a_damaged_or_newer_export_is_refused_and_the_profile_stays_empty() {
    let profile = open_profile();
    profile.attach("lease.pdf", LEASE);
    let mut bytes = fs::read(export_of(&profile)).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    let damaged = profile.outside().join("damaged.rentbook");
    fs::write(&damaged, bytes).unwrap();
    let (newer, newer_words) = export_with_a_newer_schema(profile.root.path());
    let too_new = format!(
        "database schema version 99 is newer than this version of Rentbook supports ({})",
        rentbook_store::migrations().len() + 1
    );

    for (file, words, kind, message) in [
        (
            &damaged,
            &profile.words,
            ErrorKind::DamagedVault,
            "the export was changed after it was written, or does not belong to this key",
        ),
        (&newer, &newer_words, ErrorKind::SchemaTooNew, &too_new),
    ] {
        for secret in [Secret::Password(PASSWORD), Secret::Words(words)] {
            let computer = NewComputer::with_chosen(file);

            assert_refused(computer.import(secret), kind, message);

            assert_eq!(computer.status(), SessionStatus::NeedsSetup);
            assert!(is_empty(&computer.vault()));
        }
    }
}

#[test]
fn a_file_deleted_after_it_was_chosen_gives_the_import_storage_text() {
    let profile = open_profile();
    let file = export_of(&profile);
    let computer = NewComputer::with_chosen(&file);
    let moved = profile.outside().join("moved.rentbook");
    fs::rename(&file, &moved).unwrap();

    assert_refused(
        computer.import(Secret::Password(PASSWORD)),
        ErrorKind::Storage,
        "nothing was imported; check that the export file can still be read and that this \
         computer has enough free space",
    );
    assert_eq!(computer.status(), SessionStatus::NeedsSetup);
    assert_eq!(
        CommandError::from(VaultError::Io(std::io::Error::other("invented"))).message,
        "the vault files could not be read or written"
    );

    fs::rename(&moved, &file).unwrap();
    computer.import(Secret::Password(PASSWORD)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_profile_folder_that_refuses_writes_gives_the_import_storage_text() {
    use std::os::unix::fs::PermissionsExt;

    let profile = open_profile();
    let computer = NewComputer::with_chosen(&export_of(&profile));
    let vault = computer.vault();
    fs::set_permissions(&vault, fs::Permissions::from_mode(0o555)).unwrap();

    let result = computer.import(Secret::Password(PASSWORD));

    fs::set_permissions(&vault, fs::Permissions::from_mode(0o755)).unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Storage);
    assert!(error.message.contains("free space"));
    assert!(is_empty(&vault));
}

/// The parameters of a command as `name: Type` lines, and its return type.
fn signature(command: &str) -> (Vec<String>, String) {
    let source = include_str!("../src/commands/backup.rs");
    let rest = source
        .split_once(&format!("pub async fn {command}("))
        .unwrap()
        .1;
    let (parameters, rest) = rest.split_once("\n) -> ").unwrap();
    let result = rest.split_once(" {").unwrap().0;
    let parameters = parameters
        .lines()
        .map(|line| line.trim().trim_end_matches(',').to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    (parameters, result.to_owned())
}

#[test]
fn inv_s27_no_backup_command_takes_a_path_from_the_webview_or_returns_one() {
    let session = "session: State<'_, Arc<Session>>";
    let choice = "choice: State<'_, Arc<ImportChoice>>";

    for (command, parameters, result) in [
        (
            "export_vault",
            vec!["app: AppHandle", session],
            "Result<ExportVaultDto, CommandError>",
        ),
        (
            "choose_import_file",
            vec!["app: AppHandle", choice],
            "Result<Option<String>, CommandError>",
        ),
        (
            "import_vault_with_password",
            vec![session, choice, "password: String"],
            "Result<(), CommandError>",
        ),
        (
            "import_vault_with_words",
            vec![session, choice, "words: String"],
            "Result<(), CommandError>",
        ),
    ] {
        let expected: Vec<String> = parameters.into_iter().map(str::to_owned).collect();
        assert_eq!(signature(command), (expected, result.to_owned()));
    }
    let source = include_str!("../src/commands/backup.rs");
    assert_eq!(source.matches("#[tauri::command]").count(), 4);
}

#[test]
fn inv_s27_choosing_a_file_in_a_nested_folder_gives_only_its_name() {
    let choice = ImportChoice::default();

    let name = choice.choose(Some(PathBuf::from(
        "/invented-disk/invented-folder/export.rentbook",
    )));

    assert_eq!(name.as_deref(), Some("export.rentbook"));
}

#[test]
fn inv_s27_no_import_error_names_the_file_or_its_folder() {
    let profile = open_profile();
    let folder = profile.outside().join("invented-folder");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("invented-name.rentbook");
    profile.export(&file).unwrap();
    let good = fs::read(&file).unwrap();
    let computer = NewComputer::with_chosen(&file);
    let mut errors = Vec::new();
    let mut fail = |computer: &NewComputer| {
        for secret in [
            Secret::Password("invented-wrong-guess"),
            Secret::Words("invented words"),
        ] {
            errors.push(computer.import(secret).unwrap_err());
        }
    };

    fail(&computer);
    for damaged in [&b"invented notes"[..], &good[..good.len() / 2]] {
        fs::write(&file, damaged).unwrap();
        fail(&computer);
    }
    fs::remove_file(&file).unwrap();
    fail(&computer);
    fs::create_dir(&file).unwrap();
    fail(&computer);
    bring_to(&computer.session, SessionStatus::Locked);
    fail(&computer);

    assert_eq!(errors.len(), 12);
    for error in errors {
        for part in ["invented-folder", "invented-name", "/"] {
            assert!(!error.message.contains(part), "{}", error.message);
        }
    }
}
