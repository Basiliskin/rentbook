use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use std::cell::Cell;
use std::fmt::Debug;

use rentbook_app_lib::commands::leases::{
    cancel_lease_in, draft_lease_in, draft_renewal_in, end_lease_in, list_leases_in,
    set_notice_period_in, sign_lease_in, suggest_draft_term_in, DraftTermSuggestionDto,
    LeaseDisplayStatus, LeaseRowDto, LeaseTerms, TermRemainingDto,
};
use rentbook_app_lib::commands::overview::{
    get_overview_summary_in, AttentionItemDto, AttentionKind, OverviewSummaryDto,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, edit_property_in, edit_unit_in, list_properties_in, AddressDto,
    AddressInput, PropertyDto, UnitDto, UnitSpecsDto, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::{
    add_tenant_in, edit_tenant_in, list_tenants_in, TenantDto,
};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::{Opened, Session, SessionStatus};
use rentbook_core::application::{AppError, AttentionItem};
use rentbook_core::billing::domain::BillingError;
use rentbook_core::leasing::application::{add_tenant, draft_lease, sign_lease, LeaseRepository};
use rentbook_core::leasing::domain::{Lease, LeaseStatus, LeasingError, NewLease, TenantDetails};
use rentbook_core::properties::application::{add_property, add_unit, RepositoryUnitLookup};
use rentbook_core::properties::domain::PropertiesError;
use rentbook_core::properties::domain::{PropertyAddress, UnitSpecs};
use rentbook_core::shared::{
    Currency, DateRange, FixedClock, LeaseId, Money, MoneyError, PropertyId, UnitId,
};
use rentbook_vault::{Argon2Params, FakeActivityClock, DEFAULT_INACTIVITY_TIMEOUT};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const WRONG_PASSWORD: &str = "invented-wrong-guess";
const NEW_PASSWORD: &str = "invented-new-battery";
const TIMEOUT: Duration = Duration::from_secs(60);

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn today() -> Date {
    day(2026, Month::May, 10)
}

fn session(dir: &Path) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        TIMEOUT,
    )
    .with_date_clock(FixedClock::new(today()))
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

fn kind<T: Debug>(result: Result<T, CommandError>) -> ErrorKind {
    result.unwrap_err().kind
}

fn opened_cleanly() -> Opened {
    Opened {
        activation_warning: None,
    }
}

fn shekels(minor: i64) -> Money {
    let ils = Currency::new("ILS").unwrap();
    Money::new(minor, ils, ils).unwrap()
}

/// Seeds one property with one unit and one tenant, then signs a lease per term on that unit.
fn sign_leases_on_one_unit(session: &Session, terms: &[(Date, Date)]) -> Vec<LeaseId> {
    session
        .with_store(|store, today| {
            store
                .run(
                    |tx| {
                        let address = PropertyAddress::new(
                            "Invented St",
                            Some("1"),
                            "Testville",
                            None,
                            "ZZ",
                        )?;
                        let property_id = add_property(tx.properties(), address)?;
                        let unit_id: UnitId =
                            add_unit(tx.properties(), property_id, "A", UnitSpecs::default())?;
                        let details = TenantDetails {
                            display_name: "Invented Tenant".into(),
                            ..TenantDetails::default()
                        };
                        let tenant_id = add_tenant(tx.tenants(), details)?;
                        let mut ids = Vec::new();
                        let mut events = Vec::new();
                        for &(start, end) in terms {
                            let lease_id = LeaseRepository::next_id(tx)?;
                            let (leases, properties, tenants) = tx.lease_drafting();
                            events.extend(draft_lease(
                                leases,
                                &RepositoryUnitLookup(properties),
                                tenants,
                                NewLease {
                                    id: lease_id,
                                    unit_id,
                                    tenant_ids: vec![tenant_id],
                                    term: DateRange::new(start, end).unwrap(),
                                    rent: shekels(450_000),
                                    due_day: 1,
                                    deposit: shekels(900_000),
                                    notice_days: None,
                                },
                            )?);
                            events.extend(sign_lease(leases, lease_id, today)?);
                            ids.push(lease_id);
                        }
                        Ok::<_, AppError>((ids, events))
                    },
                    &[],
                )
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
}

fn leases(session: &Session) -> Vec<Lease> {
    session
        .with_store(|store, _| {
            store
                .run(|tx| Ok((LeaseRepository::all(tx)?, Vec::<()>::new())), &[])
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
}

fn status_of(session: &Session, id: LeaseId) -> LeaseStatus {
    leases(session)
        .into_iter()
        .find(|lease| lease.id() == id)
        .unwrap()
        .status()
}

fn a_lease_starting_today() -> (Date, Date) {
    (today(), day(2027, Month::May, 9))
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
fn unlocking_with_the_password_activates_a_signed_lease_that_has_started() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let ids = sign_leases_on_one_unit(&session, &[a_lease_starting_today()]);
    assert_eq!(status_of(&session, ids[0]), LeaseStatus::Signed);
    session.lock().unwrap();

    assert_eq!(
        session.unlock_with_password(PASSWORD).unwrap(),
        opened_cleanly()
    );

    assert_eq!(status_of(&session, ids[0]), LeaseStatus::Active);
}

#[test]
fn a_lease_starting_later_stays_signed_on_unlock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let tomorrow = today().next_day().unwrap();
    let ids = sign_leases_on_one_unit(&session, &[(tomorrow, day(2027, Month::May, 10))]);
    session.lock().unwrap();

    session.unlock_with_password(PASSWORD).unwrap();

    assert_eq!(status_of(&session, ids[0]), LeaseStatus::Signed);
}

#[test]
fn unlocking_again_on_the_same_day_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    sign_leases_on_one_unit(&session, &[a_lease_starting_today()]);
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
    let after_first = leases(&session);
    session.lock().unwrap();

    assert_eq!(
        session.unlock_with_password(PASSWORD).unwrap(),
        opened_cleanly()
    );

    assert_eq!(leases(&session), after_first);
}

#[test]
fn recovery_then_a_new_password_activates_a_signed_lease_that_has_started() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up(&session);
    let ids = sign_leases_on_one_unit(&session, &[a_lease_starting_today()]);
    session.lock().unwrap();
    session.recover_with_words(&words).unwrap();

    assert_eq!(
        session.set_new_password(NEW_PASSWORD).unwrap(),
        opened_cleanly()
    );

    assert_eq!(status_of(&session, ids[0]), LeaseStatus::Active);
}

#[test]
fn confirming_setup_opens_with_no_activation_warning() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");

    assert_eq!(session.confirm_setup(&words).unwrap(), opened_cleanly());
    assert_eq!(state(&session), SessionStatus::Unlocked);
}

#[test]
fn back_to_back_leases_activate_the_first_and_warn_about_the_second_by_unit_and_tenant() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let ids = sign_leases_on_one_unit(
        &session,
        &[
            (day(2026, Month::January, 1), day(2026, Month::January, 31)),
            (
                day(2026, Month::February, 1),
                day(2026, Month::February, 28),
            ),
        ],
    );
    session.lock().unwrap();

    let opened = session.unlock_with_password(PASSWORD).unwrap();

    let warning = opened.activation_warning.unwrap();
    assert!(warning.contains("unit A (Invented Tenant)"));
    assert!(warning.contains("End lease"));
    assert!(!warning.chars().any(|c| c.is_ascii_digit()));
    assert_eq!(state(&session), SessionStatus::Unlocked);
    assert_eq!(status_of(&session, ids[0]), LeaseStatus::Active);
    assert_eq!(status_of(&session, ids[1]), LeaseStatus::Signed);
}

#[test]
fn opened_serializes_with_a_camel_case_activation_warning() {
    assert_eq!(
        serde_json::to_string(&opened_cleanly()).unwrap(),
        r#"{"activationWarning":null}"#
    );
}

#[test]
fn with_store_reports_locked_with_no_profile_and_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let not_set_up = session.with_store(|_, _| Ok(())).unwrap_err();
    assert_eq!(not_set_up, CommandError::locked());
    assert_eq!(not_set_up.message, "the vault is locked");

    set_up_and_lock(&session);

    assert_eq!(
        session.with_store(|_, _| Ok(())).unwrap_err(),
        CommandError::locked()
    );
}

#[test]
fn with_store_refuses_a_recovered_session_without_running_the_work() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();
    let ran = Cell::new(false);

    let refused = session.with_store(|_, _| {
        ran.set(true);
        Ok(())
    });

    assert_eq!(kind(refused), ErrorKind::WrongState);
    assert!(!ran.get());
}

#[test]
fn with_store_lends_the_pinned_date_while_unlocked() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    assert_eq!(session.with_store(|_, today| Ok(today)).unwrap(), today());
}

#[test]
fn inv_s10_with_store_reports_locked_after_auto_lock() {
    let dir = TempDir::new().unwrap();
    let (session, clock) = session_with_clock(dir.path());
    set_up(&session);
    session.with_store(|_, _| Ok(())).unwrap();

    clock.advance(TIMEOUT);
    assert!(session.check_auto_lock());

    assert_eq!(kind(session.with_store(|_, _| Ok(()))), ErrorKind::Locked);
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

    assert_eq!(declared.len(), 79);
    assert_eq!(registered, declared);
    assert_eq!(permitted, expected);
}

#[test]
fn the_webview_gets_no_dialog_or_file_access() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |file: &str| fs::read_to_string(manifest_dir.join(file)).unwrap();

    let capabilities = read("capabilities/default.json");
    for forbidden in ["\"dialog:", "\"fs:", "\"shell:", "\"http:"] {
        assert!(!capabilities.contains(forbidden), "{forbidden}");
    }
    assert!(!read("src/lib.rs").contains("tauri_plugin_fs"));
    assert!(!read("../ui/package.json").contains("@tauri-apps/plugin-"));
}

/// The text of every `#[tauri::command]` function, from its first line to its closing brace.
fn command_functions() -> Vec<String> {
    let commands = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    fs::read_dir(commands)
        .unwrap()
        .flat_map(|entry| {
            let source = fs::read_to_string(entry.unwrap().path()).unwrap();
            source
                .split("#[tauri::command")
                .skip(1)
                .map(|rest| {
                    let function = rest.split_once('\n').unwrap().1;
                    function.split("\n}").next().unwrap().to_owned()
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn every_command_waits_for_the_vault_off_the_window_thread() {
    let functions = command_functions();

    assert_eq!(functions.len(), 79);
    for function in functions {
        assert!(function.starts_with("pub async fn "), "{function}");
        assert!(function.contains("spawn_blocking(move ||"), "{function}");
    }
}

fn address(street: &str) -> AddressInput {
    AddressInput {
        street: street.into(),
        house_number: None,
        city: "Haifa".into(),
        postal_code: None,
        country: "IL".into(),
    }
}

fn haifa(street: &str, house_number: Option<&str>) -> AddressDto {
    AddressDto {
        street: street.into(),
        house_number: house_number.map(str::to_owned),
        city: "Haifa".into(),
        postal_code: None,
        country: "IL".into(),
        needs_review: false,
        preserved_lines: Vec::new(),
    }
}

fn two_bedroom_input() -> UnitSpecsInput {
    UnitSpecsInput {
        beds: Some(2.0),
        baths: Some(1.0),
        area_sqm: Some(70.0),
        notes: Some("north facing".into()),
    }
}

fn two_bedroom() -> UnitSpecsDto {
    UnitSpecsDto {
        beds: Some(2),
        baths: Some(1),
        area_sqm: Some(70),
        notes: Some("north facing".into()),
    }
}

#[test]
fn a_property_with_two_units_lists_with_its_units() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let property = add_property_in(
        &session,
        AddressInput {
            street: "  Invented St ".into(),
            house_number: Some("12".into()),
            city: " Haifa ".into(),
            ..address("")
        },
    )
    .unwrap();
    let flat_a = add_unit_in(&session, property, "Flat A", two_bedroom_input()).unwrap();
    let flat_b = add_unit_in(&session, property, "Flat B", UnitSpecsInput::default()).unwrap();

    assert_eq!(
        list_properties_in(&session).unwrap(),
        vec![PropertyDto {
            id: property,
            address: haifa("Invented St", Some("12")),
            units: vec![
                UnitDto {
                    id: flat_a,
                    label: "Flat A".into(),
                    specs: two_bedroom(),
                },
                UnitDto {
                    id: flat_b,
                    label: "Flat B".into(),
                    specs: UnitSpecsDto::default(),
                },
            ],
        }]
    );
}

#[test]
fn editing_an_address_and_a_unit_shows_in_the_list() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let property = add_property_in(&session, address("1 Old Rd")).unwrap();
    let unit = add_unit_in(&session, property, "Flat A", UnitSpecsInput::default()).unwrap();

    edit_property_in(&session, property, address("2 New Rd")).unwrap();
    edit_unit_in(&session, unit, "Flat 1", two_bedroom_input()).unwrap();

    let listed = list_properties_in(&session).unwrap();
    assert_eq!(listed[0].address, haifa("2 New Rd", None));
    assert_eq!(listed[0].units[0].label, "Flat 1");
    assert_eq!(listed[0].units[0].specs, two_bedroom());
}

#[test]
fn properties_list_in_id_order_and_unit_ids_span_properties() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let first = add_property_in(&session, address("1 First St")).unwrap();
    let second = add_property_in(&session, address("2 Second St")).unwrap();
    let third = add_property_in(&session, address("3 Third St")).unwrap();
    let on_third = add_unit_in(&session, third, "A", UnitSpecsInput::default()).unwrap();
    let on_first = add_unit_in(&session, first, "A", UnitSpecsInput::default()).unwrap();

    let ids: Vec<u64> = list_properties_in(&session)
        .unwrap()
        .iter()
        .map(|property| property.id)
        .collect();

    assert_eq!(ids, vec![first, second, third]);
    assert_ne!(on_third, on_first);
}

#[test]
fn renaming_a_unit_to_another_units_label_is_refused_by_core() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let property = add_property_in(&session, address("12 Invented St")).unwrap();
    add_unit_in(&session, property, "Flat A", UnitSpecsInput::default()).unwrap();
    let flat_b = add_unit_in(&session, property, "Flat B", UnitSpecsInput::default()).unwrap();

    let refused = edit_unit_in(&session, flat_b, "Flat A", UnitSpecsInput::default()).unwrap_err();

    assert_eq!(refused.kind, ErrorKind::DuplicateUnitLabel);
    assert!(refused.message.contains("Flat A"));
    assert_eq!(
        list_properties_in(&session).unwrap()[0].units[1].label,
        "Flat B"
    );
}

#[test]
fn a_blank_street_is_refused_as_missing_street() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let refusal = add_property_in(&session, address("  ")).unwrap_err();
    assert_eq!(refusal.kind, ErrorKind::MissingStreet);
    assert_eq!(refusal.message, "an address needs a street");
    assert!(list_properties_in(&session).unwrap().is_empty());
}

#[test]
fn inv_s10_property_commands_report_locked_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    assert_eq!(kind(list_properties_in(&session)), ErrorKind::Locked);
    assert_eq!(
        kind(add_property_in(&session, address("1 First St"))),
        ErrorKind::Locked
    );
    assert_eq!(
        kind(add_unit_in(&session, 1, "A", UnitSpecsInput::default())),
        ErrorKind::Locked
    );
}

#[test]
fn property_commands_are_refused_in_a_recovered_session() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    assert_eq!(kind(list_properties_in(&session)), ErrorKind::WrongState);
    assert_eq!(
        kind(edit_unit_in(&session, 1, "A", UnitSpecsInput::default())),
        ErrorKind::WrongState
    );
}

#[test]
fn property_dto_serializes_camel_case_with_null_specs() {
    let property = PropertyDto {
        id: 1,
        address: AddressDto {
            postal_code: Some("3303000".into()),
            needs_review: true,
            preserved_lines: vec!["Flat 2".into()],
            ..haifa("Invented St", Some("12"))
        },
        units: vec![
            UnitDto {
                id: 3,
                label: "Flat A".into(),
                specs: two_bedroom(),
            },
            UnitDto {
                id: 4,
                label: "Flat B".into(),
                specs: UnitSpecsDto::default(),
            },
        ],
    };

    assert_eq!(
        serde_json::to_string(&property).unwrap(),
        concat!(
            r#"{"id":1,"address":{"street":"Invented St","houseNumber":"12","city":"Haifa","#,
            r#""postalCode":"3303000","country":"IL","needsReview":true,"preservedLines":["Flat 2"]},"#,
            r#""units":["#,
            r#"{"id":3,"label":"Flat A","specs":{"beds":2,"baths":1,"areaSqm":70,"notes":"north facing"}},"#,
            r#"{"id":4,"label":"Flat B","specs":{"beds":null,"baths":null,"areaSqm":null,"notes":null}}]}"#
        )
    );
}

#[test]
fn unit_specs_arrive_from_camel_case_json_with_missing_fields_as_none() {
    let specs: UnitSpecsInput = serde_json::from_str(r#"{"beds":2,"areaSqm":70}"#).unwrap();

    assert_eq!(
        specs,
        UnitSpecsInput {
            beds: Some(2.0),
            area_sqm: Some(70.0),
            ..UnitSpecsInput::default()
        }
    );
}

#[test]
fn storage_faults_keep_file_paths_out_of_the_message() {
    let error = CommandError::from(AppError::Storage("/Users/x/vault.db locked".into()));

    assert_eq!(error.kind, ErrorKind::Storage);
    assert_eq!(
        error.message,
        "the vault files could not be read or written"
    );
}

#[test]
fn app_error_messages_name_no_debug_ids() {
    let refusals = [
        AppError::LeaseNotFound(LeaseId::from_raw(3)),
        AppError::LeaseAlreadyExists(LeaseId::from_raw(3)),
        AppError::PropertyNotFound(PropertyId::from_raw(3)),
        AppError::PropertyAlreadyExists(PropertyId::from_raw(3)),
        AppError::UnitNotFound(UnitId::from_raw(3)),
        AppError::Properties(PropertiesError::DuplicateUnitId(UnitId::from_raw(3))),
        AppError::Properties(PropertiesError::UnknownUnit(UnitId::from_raw(3))),
        AppError::Properties(PropertiesError::EmptyUnitLabel),
    ];

    for refusal in refusals {
        let error = CommandError::from(refusal.clone());
        assert_eq!(error.kind, ErrorKind::Domain, "{refusal:?}");
        assert!(!error.message.contains("Id("), "{}", error.message);
        assert!(!error.message.contains('3'), "{}", error.message);
    }
}

#[test]
fn address_refusals_have_their_own_kinds_and_plain_messages() {
    let refusals = [
        (
            PropertiesError::MissingStreet,
            ErrorKind::MissingStreet,
            "an address needs a street",
        ),
        (
            PropertiesError::MissingCity,
            ErrorKind::MissingCity,
            "an address needs a city",
        ),
        (
            PropertiesError::InvalidCountryCode,
            ErrorKind::InvalidCountry,
            "choose a country from the list",
        ),
    ];

    for (refusal, kind, message) in refusals {
        let error = CommandError::from(AppError::Properties(refusal));
        assert_eq!(error.kind, kind);
        assert_eq!(error.message, message);
    }
}

#[test]
fn a_handler_failure_is_internal_and_hides_its_text() {
    let error = CommandError::from(AppError::HandlerFailed("ledger 7 missing".into()));

    assert_eq!(error, CommandError::internal());
}

fn contact(display_name: &str, phone: Option<&str>, email: Option<&str>) -> TenantDetails {
    TenantDetails {
        display_name: display_name.into(),
        phone: phone.map(str::to_owned),
        email: email.map(str::to_owned),
        notes: None,
    }
}

#[test]
fn added_tenants_list_in_id_order_with_blank_contact_fields_as_none() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let dana = add_tenant_in(
        &session,
        TenantDetails {
            display_name: "  Dana Levi ".into(),
            phone: Some("050-0000000".into()),
            email: Some("  ".into()),
            notes: Some("pays by transfer".into()),
        },
    )
    .unwrap();
    let omer = add_tenant_in(&session, contact("Omer Cohen", None, None)).unwrap();

    assert!(dana < omer);
    assert_eq!(
        list_tenants_in(&session).unwrap(),
        vec![
            TenantDto {
                id: dana,
                display_name: "Dana Levi".into(),
                phone: Some("050-0000000".into()),
                email: None,
                notes: Some("pays by transfer".into()),
            },
            TenantDto {
                id: omer,
                display_name: "Omer Cohen".into(),
                phone: None,
                email: None,
                notes: None,
            },
        ]
    );
}

#[test]
fn editing_a_tenant_can_clear_a_contact_field() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let id = add_tenant_in(
        &session,
        contact("Dana Levi", Some("050-0000000"), Some("dana@example.test")),
    )
    .unwrap();

    edit_tenant_in(
        &session,
        id,
        contact("Dana Levi-Cohen", Some("050-0000000"), Some("")),
    )
    .unwrap();

    assert_eq!(
        list_tenants_in(&session).unwrap(),
        vec![TenantDto {
            id,
            display_name: "Dana Levi-Cohen".into(),
            phone: Some("050-0000000".into()),
            email: None,
            notes: None,
        }]
    );
}

#[test]
fn a_blank_tenant_name_is_a_validation_refusal_on_add_and_edit() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let id = add_tenant_in(&session, contact("Dana Levi", None, None)).unwrap();

    assert_eq!(
        kind(add_tenant_in(&session, contact("  ", None, None))),
        ErrorKind::Validation
    );
    assert_eq!(
        kind(edit_tenant_in(&session, id, contact("", None, None))),
        ErrorKind::Validation
    );
    assert_eq!(
        list_tenants_in(&session).unwrap(),
        vec![TenantDto {
            id,
            display_name: "Dana Levi".into(),
            phone: None,
            email: None,
            notes: None,
        }]
    );
}

#[test]
fn editing_an_unknown_tenant_is_a_domain_refusal() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    assert_eq!(
        kind(edit_tenant_in(
            &session,
            99,
            contact("Dana Levi", None, None)
        )),
        ErrorKind::Domain
    );
}

#[test]
fn inv_s10_tenant_commands_report_locked_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    assert_eq!(kind(list_tenants_in(&session)), ErrorKind::Locked);
    assert_eq!(
        kind(add_tenant_in(&session, contact("Dana Levi", None, None))),
        ErrorKind::Locked
    );
    assert_eq!(
        kind(edit_tenant_in(
            &session,
            1,
            contact("Dana Levi", None, None)
        )),
        ErrorKind::Locked
    );
}

#[test]
fn tenant_commands_are_refused_in_a_recovered_session() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    assert_eq!(kind(list_tenants_in(&session)), ErrorKind::WrongState);
    assert_eq!(
        kind(add_tenant_in(&session, contact("Dana Levi", None, None))),
        ErrorKind::WrongState
    );
}

#[test]
fn tenant_dto_serializes_camel_case_with_null_contact_fields() {
    let tenant = TenantDto {
        id: 3,
        display_name: "Dana Levi".into(),
        phone: Some("050-0000000".into()),
        email: None,
        notes: None,
    };

    assert_eq!(
        serde_json::to_string(&tenant).unwrap(),
        r#"{"id":3,"displayName":"Dana Levi","phone":"050-0000000","email":null,"notes":null}"#
    );
}

#[test]
fn an_empty_tenant_name_maps_to_validation_not_the_domain_catch_all() {
    let error = CommandError::from(AppError::Leasing(LeasingError::EmptyTenantName));

    assert_eq!(error.kind, ErrorKind::Validation);
}

fn session_on(dir: &Path, date: Date) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        TIMEOUT,
    )
    .with_date_clock(FixedClock::new(date))
}

/// Records one property with one unit and one tenant through the commands; returns their ids.
fn a_unit_and_a_tenant(session: &Session) -> (u64, u64) {
    let property_id = add_property_in(session, address("1 Invented St")).unwrap();
    let unit_id = add_unit_in(session, property_id, "A", UnitSpecsInput::default()).unwrap();
    let tenant_id = add_tenant_in(
        session,
        TenantDetails {
            display_name: "Invented Tenant".into(),
            ..TenantDetails::default()
        },
    )
    .unwrap();
    (unit_id, tenant_id)
}

fn terms(unit_id: u64, tenant_id: u64, start: &str, end: &str) -> LeaseTerms {
    LeaseTerms {
        unit_id,
        tenant_ids: vec![tenant_id],
        start: start.into(),
        end: end.into(),
        rent: 450_050,
        due_day: 1,
        deposit: 900_000,
        notice_days: None,
    }
}

fn row(session: &Session, lease_id: u64) -> LeaseRowDto {
    list_leases_in(session)
        .unwrap()
        .into_iter()
        .find(|row| row.id == lease_id)
        .unwrap()
}

#[test]
fn a_drafted_lease_signed_today_shows_active_after_lock_and_unlock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);

    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-05-10", "2027-05-09"),
    )
    .unwrap();
    assert_eq!(row(&session, id).display_status, LeaseDisplayStatus::Draft);
    sign_lease_in(&session, id).unwrap();
    assert_eq!(row(&session, id).display_status, LeaseDisplayStatus::Signed);
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();

    assert_eq!(
        row(&session, id),
        LeaseRowDto {
            id,
            unit_id,
            tenant_ids: vec![tenant_id],
            start: "2026-05-10".into(),
            end: "2027-05-09".into(),
            current_rent: 450_050,
            currency: "ILS".into(),
            due_day: 1,
            deposit: 900_000,
            display_status: LeaseDisplayStatus::Active,
            is_holdover: false,
            renewal_start: Some("2027-05-10".into()),
            renewal_end: Some("2028-05-09".into()),
            has_pending_renewal: false,
            needs_tracking_start: false,
            notice_days: None,
            notice_deadline: None,
            ending_soon: false,
            term_remaining: Some(TermRemainingDto::MonthsLeft { months: 12 }),
        }
    );
}

#[test]
fn term_remaining_is_listed_for_draft_signed_and_active_leases_only() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let property_id = add_property_in(&session, address("1 Invented St")).unwrap();
    let unit =
        |label: &str| add_unit_in(&session, property_id, label, UnitSpecsInput::default()).unwrap();
    let (unit_a, unit_b, unit_c, unit_d, unit_e) =
        (unit("A"), unit("B"), unit("C"), unit("D"), unit("E"));
    let tenant_id = add_tenant_in(
        &session,
        TenantDetails {
            display_name: "Invented Tenant".into(),
            ..TenantDetails::default()
        },
    )
    .unwrap();
    let draft = draft_lease_in(
        &session,
        terms(unit_a, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    let signed = draft_lease_in(
        &session,
        terms(unit_b, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    sign_lease_in(&session, signed).unwrap();
    let holdover = draft_lease_in(
        &session,
        terms(unit_c, tenant_id, "2025-05-01", "2026-04-30"),
    )
    .unwrap();
    sign_lease_in(&session, holdover).unwrap();
    let ended = draft_lease_in(
        &session,
        terms(unit_d, tenant_id, "2026-01-01", "2026-12-31"),
    )
    .unwrap();
    sign_lease_in(&session, ended).unwrap();
    let cancelled = draft_lease_in(
        &session,
        terms(unit_e, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    sign_lease_in(&session, cancelled).unwrap();
    cancel_lease_in(&session, cancelled).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
    end_lease_in(&session, ended, "2026-05-10").unwrap();

    let starts_on = Some(TermRemainingDto::StartsOn {
        start: "2026-06-01".into(),
    });
    assert_eq!(row(&session, draft).term_remaining, starts_on);
    assert_eq!(row(&session, signed).term_remaining, starts_on);
    let holdover = row(&session, holdover);
    assert!(holdover.is_holdover);
    assert_eq!(holdover.term_remaining, Some(TermRemainingDto::TermOver));
    let ended = row(&session, ended);
    assert_eq!(ended.display_status, LeaseDisplayStatus::Ended);
    assert_eq!(ended.term_remaining, None);
    let cancelled = row(&session, cancelled);
    assert_eq!(cancelled.display_status, LeaseDisplayStatus::Cancelled);
    assert_eq!(cancelled.term_remaining, None);
}

#[test]
fn term_remaining_serializes_tagged_by_kind() {
    let json = |value: TermRemainingDto| serde_json::to_string(&value).unwrap();

    assert_eq!(
        json(TermRemainingDto::StartsOn {
            start: "2026-06-01".into()
        }),
        r#"{"kind":"startsOn","start":"2026-06-01"}"#
    );
    assert_eq!(
        json(TermRemainingDto::MonthsLeft { months: 5 }),
        r#"{"kind":"monthsLeft","months":5}"#
    );
    assert_eq!(
        json(TermRemainingDto::EndsThisMonth),
        r#"{"kind":"endsThisMonth"}"#
    );
    assert_eq!(json(TermRemainingDto::TermOver), r#"{"kind":"termOver"}"#);
}

const NOTICE_REFUSAL: &str =
    "the notice period must be at least one day and keep the Notice Deadline inside the lease term";

fn with_notice(terms: LeaseTerms, notice_days: u16) -> LeaseTerms {
    LeaseTerms {
        notice_days: Some(notice_days),
        ..terms
    }
}

#[test]
fn a_drafted_notice_period_lists_its_notice_deadline_and_can_be_cleared() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        with_notice(terms(unit_id, tenant_id, "2026-07-01", "2027-06-30"), 60),
    )
    .unwrap();

    let listed = row(&session, id);
    assert_eq!(listed.notice_days, Some(60));
    assert_eq!(listed.notice_deadline.as_deref(), Some("2027-05-01"));

    set_notice_period_in(&session, id, Some(90)).unwrap();
    assert_eq!(
        row(&session, id).notice_deadline.as_deref(),
        Some("2027-04-01")
    );

    set_notice_period_in(&session, id, None).unwrap();
    let cleared = row(&session, id);
    assert_eq!(cleared.notice_days, None);
    assert_eq!(cleared.notice_deadline, None);
}

#[test]
fn an_out_of_range_notice_period_is_a_validation_refusal_without_ids() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-07-01", "2027-06-30"),
    )
    .unwrap();

    for refused in [
        set_notice_period_in(&session, id, Some(0)),
        set_notice_period_in(&session, id, Some(400)),
        draft_lease_in(
            &session,
            with_notice(terms(unit_id, tenant_id, "2027-07-01", "2028-06-30"), 0),
        )
        .map(|_| ()),
    ] {
        let refusal = refused.unwrap_err();
        assert_eq!(refusal.kind, ErrorKind::Validation);
        assert_eq!(refusal.message, NOTICE_REFUSAL);
        assert!(!refusal.message.chars().any(|c| c.is_ascii_digit()));
    }
    assert_eq!(row(&session, id).notice_days, None);
}

#[test]
fn the_notice_period_of_an_ended_lease_cannot_be_set() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-01-01", "2026-12-31"),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
    end_lease_in(&session, id, "2026-05-10").unwrap();

    let refusal = set_notice_period_in(&session, id, Some(30)).unwrap_err();

    assert_eq!(refusal.kind, ErrorKind::InvalidTransition);
    assert_eq!(
        refusal.message,
        "the notice period of an ended lease cannot be set"
    );
}

#[test]
fn an_active_lease_is_ending_soon_until_a_signed_renewal_exists() {
    let dir = TempDir::new().unwrap();
    let session = session_on(dir.path(), day(2026, Month::November, 21));
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let prior = draft_lease_in(
        &session,
        with_notice(terms(unit_id, tenant_id, "2026-01-01", "2026-12-31"), 30),
    )
    .unwrap();
    sign_lease_in(&session, prior).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();

    let listed = row(&session, prior);
    assert_eq!(listed.display_status, LeaseDisplayStatus::Active);
    assert_eq!(listed.notice_deadline.as_deref(), Some("2026-12-01"));
    assert!(listed.ending_soon);

    let renewal = draft_renewal_in(
        &session,
        prior,
        with_notice(terms(unit_id, tenant_id, "2027-01-01", "2027-12-31"), 30),
    )
    .unwrap();
    let renewal_row = row(&session, renewal);
    assert_eq!(renewal_row.notice_days, Some(30));
    assert!(!renewal_row.ending_soon);
    assert!(row(&session, prior).ending_soon);

    sign_lease_in(&session, renewal).unwrap();
    assert!(!row(&session, prior).ending_soon);
}

#[test]
fn an_active_lease_outside_its_warning_window_is_not_ending_soon() {
    let dir = TempDir::new().unwrap();
    let session = session_on(dir.path(), day(2026, Month::November, 16));
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        with_notice(terms(unit_id, tenant_id, "2026-01-01", "2026-12-31"), 30),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();

    assert!(!row(&session, id).ending_soon);
}

#[test]
fn leases_list_in_id_order() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let first = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    let second = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2027-06-01", "2028-05-31"),
    )
    .unwrap();

    let ids: Vec<u64> = list_leases_in(&session)
        .unwrap()
        .iter()
        .map(|row| row.id)
        .collect();

    assert_eq!(ids, vec![first, second]);
    assert!(first < second);
}

#[test]
fn a_lease_not_started_yet_lists_its_first_rent() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);

    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();

    let listed = row(&session, id);
    assert_eq!(listed.display_status, LeaseDisplayStatus::Signed);
    assert_eq!(listed.current_rent, 450_050);
    assert!(!listed.is_holdover);
}

#[test]
fn an_active_lease_past_its_term_end_is_listed_as_holdover_and_stays_active() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2025-05-01", "2026-04-30"),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();

    let listed = row(&session, id);

    assert_eq!(listed.display_status, LeaseDisplayStatus::Active);
    assert!(listed.is_holdover);
    assert!(listed.ending_soon);
}

#[test]
fn the_same_lease_is_not_a_holdover_on_its_last_day() {
    let dir = TempDir::new().unwrap();
    let session = session_on(dir.path(), day(2026, Month::April, 30));
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2025-05-01", "2026-04-30"),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();

    let listed = row(&session, id);

    assert_eq!(listed.display_status, LeaseDisplayStatus::Active);
    assert!(!listed.is_holdover);
}

#[test]
fn cancelling_a_signed_lease_before_its_start_lists_it_as_cancelled() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let id = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();

    cancel_lease_in(&session, id).unwrap();

    let listed = row(&session, id);
    assert_eq!(listed.display_status, LeaseDisplayStatus::Cancelled);
    assert!(!listed.is_holdover);
}

#[test]
fn cancelling_a_draft_or_a_started_lease_is_an_invalid_transition() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let draft = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    let started = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2025-01-01", "2025-12-31"),
    )
    .unwrap();
    sign_lease_in(&session, started).unwrap();

    assert_eq!(
        kind(cancel_lease_in(&session, draft)),
        ErrorKind::InvalidTransition
    );
    assert_eq!(
        kind(cancel_lease_in(&session, started)),
        ErrorKind::InvalidTransition
    );
    assert_eq!(
        kind(sign_lease_in(&session, started)),
        ErrorKind::InvalidTransition
    );
    assert_eq!(
        row(&session, draft).display_status,
        LeaseDisplayStatus::Draft
    );
}

#[test]
fn signing_an_overlapping_lease_on_the_same_unit_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let first = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2026-06-01", "2027-05-31"),
    )
    .unwrap();
    let second = draft_lease_in(
        &session,
        terms(unit_id, tenant_id, "2027-01-01", "2027-12-31"),
    )
    .unwrap();
    sign_lease_in(&session, first).unwrap();

    let refusal = sign_lease_in(&session, second).unwrap_err();

    assert_eq!(refusal.kind, ErrorKind::LeaseOverlap);
    assert!(!refusal.message.contains("LeaseId("), "{}", refusal.message);
    assert_eq!(
        row(&session, second).display_status,
        LeaseDisplayStatus::Draft
    );
}

#[test]
fn drafting_with_an_unknown_unit_or_tenant_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);

    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(unit_id + 99, tenant_id, "2026-06-01", "2027-05-31")
        )),
        ErrorKind::UnknownUnit
    );
    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(unit_id, tenant_id + 99, "2026-06-01", "2027-05-31")
        )),
        ErrorKind::UnknownTenant
    );
    assert!(list_leases_in(&session).unwrap().is_empty());
}

#[test]
fn drafting_with_a_bad_due_day_term_or_date_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);
    let (unit_id, tenant_id) = a_unit_and_a_tenant(&session);
    let due_on = |due_day| LeaseTerms {
        due_day,
        ..terms(unit_id, tenant_id, "2026-06-01", "2027-05-31")
    };

    assert_eq!(
        kind(draft_lease_in(&session, due_on(29))),
        ErrorKind::InvalidDueDay
    );
    assert_eq!(
        kind(draft_lease_in(&session, due_on(0))),
        ErrorKind::InvalidDueDay
    );
    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(unit_id, tenant_id, "2027-05-31", "2026-06-01")
        )),
        ErrorKind::InvalidTerm
    );
    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(unit_id, tenant_id, "2026-06-01", "2026-06-01")
        )),
        ErrorKind::InvalidTerm
    );
    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(unit_id, tenant_id, "01/06/2026", "2027-05-31")
        )),
        ErrorKind::Validation
    );
    assert!(list_leases_in(&session).unwrap().is_empty());
}

#[test]
fn inv_s10_lease_commands_report_locked_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    assert_eq!(kind(list_leases_in(&session)), ErrorKind::Locked);
    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(1, 1, "2026-06-01", "2027-05-31")
        )),
        ErrorKind::Locked
    );
    assert_eq!(kind(sign_lease_in(&session, 1)), ErrorKind::Locked);
    assert_eq!(kind(cancel_lease_in(&session, 1)), ErrorKind::Locked);
}

#[test]
fn suggest_draft_term_reports_locked_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    assert_eq!(
        suggest_draft_term_in(&session, "2026-08-31"),
        Err(CommandError::locked())
    );
}

#[test]
fn suggest_draft_term_for_a_future_start_rolls_the_missing_day() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let suggestion = suggest_draft_term_in(&session, "2026-08-31").unwrap();

    assert_eq!(
        serde_json::to_string(&suggestion).unwrap(),
        concat!(
            r#"{"endSixMonths":"2027-02-28","endOneYear":"2027-08-30","endTwoYears":"2028-08-30","#,
            r#""dueDayDefault":28,"startedAlready":false,"startsToday":false,"#,
            r#""trackingStartDefault":null}"#
        )
    );
}

#[test]
fn suggest_draft_term_for_a_start_today_starts_today() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let suggestion = suggest_draft_term_in(&session, "2026-05-10").unwrap();

    assert_eq!(
        suggestion,
        DraftTermSuggestionDto {
            end_six_months: "2026-11-09".into(),
            end_one_year: "2027-05-09".into(),
            end_two_years: "2028-05-09".into(),
            due_day_default: 10,
            started_already: false,
            starts_today: true,
            tracking_start_default: None,
        }
    );
}

#[test]
fn suggest_draft_term_tracks_a_started_lease_from_this_month_or_its_start() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let earlier_month = suggest_draft_term_in(&session, "2026-03-15").unwrap();
    let earlier_this_month = suggest_draft_term_in(&session, "2026-05-03").unwrap();

    assert!(earlier_month.started_already);
    assert_eq!(
        earlier_month.tracking_start_default.as_deref(),
        Some("2026-05-01")
    );
    assert!(earlier_this_month.started_already);
    assert_eq!(
        earlier_this_month.tracking_start_default.as_deref(),
        Some("2026-05-03")
    );
}

#[test]
fn suggest_draft_term_refuses_a_malformed_start_without_echoing_it() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let error = suggest_draft_term_in(&session, "2026-5-1").unwrap_err();

    assert_eq!(error.kind, ErrorKind::Validation);
    assert_eq!(error.message, "enter each date as YYYY-MM-DD");
}

#[test]
fn suggest_draft_term_past_the_calendar_is_a_validation_error() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up(&session);

    let error = suggest_draft_term_in(&session, "9999-12-31").unwrap_err();

    assert_eq!(error.kind, ErrorKind::Validation);
    assert!(!error.message.contains("9999"));
}

#[test]
fn lease_commands_are_refused_in_a_recovered_session() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    assert_eq!(kind(list_leases_in(&session)), ErrorKind::WrongState);
    assert_eq!(
        kind(draft_lease_in(
            &session,
            terms(1, 1, "2026-06-01", "2027-05-31")
        )),
        ErrorKind::WrongState
    );
    assert_eq!(kind(sign_lease_in(&session, 1)), ErrorKind::WrongState);
    assert_eq!(kind(cancel_lease_in(&session, 1)), ErrorKind::WrongState);
}

#[test]
fn lease_row_dto_serializes_iso_dates_and_minor_units() {
    let lease = LeaseRowDto {
        id: 4,
        unit_id: 2,
        tenant_ids: vec![1, 3],
        start: "2026-01-01".into(),
        end: "2026-12-31".into(),
        current_rent: 450_050,
        currency: "ILS".into(),
        due_day: 1,
        deposit: 900_000,
        display_status: LeaseDisplayStatus::Cancelled,
        is_holdover: false,
        renewal_start: None,
        renewal_end: None,
        has_pending_renewal: false,
        needs_tracking_start: true,
        notice_days: Some(60),
        notice_deadline: Some("2026-11-01".into()),
        ending_soon: true,
        term_remaining: None,
    };

    assert_eq!(
        serde_json::to_string(&lease).unwrap(),
        r#"{"id":4,"unitId":2,"tenantIds":[1,3],"start":"2026-01-01","end":"2026-12-31","currentRent":450050,"currency":"ILS","dueDay":1,"deposit":900000,"displayStatus":"Cancelled","isHoldover":false,"renewalStart":null,"renewalEnd":null,"hasPendingRenewal":false,"needsTrackingStart":true,"noticeDays":60,"noticeDeadline":"2026-11-01","endingSoon":true,"termRemaining":null}"#
    );
}

#[test]
fn lease_refusals_map_to_their_own_kinds_without_debug_ids() {
    let cases = [
        (
            LeasingError::LeaseOverlap {
                lease_id: LeaseId::from_raw(4),
                conflicting_lease_id: LeaseId::from_raw(2),
            },
            ErrorKind::LeaseOverlap,
        ),
        (
            LeasingError::UnknownUnit(UnitId::from_raw(7)),
            ErrorKind::UnknownUnit,
        ),
        (
            LeasingError::UnknownTenant(rentbook_core::shared::TenantId::from_raw(9)),
            ErrorKind::UnknownTenant,
        ),
        (LeasingError::InvalidDueDay(29), ErrorKind::InvalidDueDay),
        (
            LeasingError::TermStartNotBeforeEnd {
                start: day(2027, Month::May, 31),
                end: day(2026, Month::June, 1),
            },
            ErrorKind::InvalidTerm,
        ),
        (
            LeasingError::InvalidTransition {
                status: LeaseStatus::Draft,
                operation: "cancel",
            },
            ErrorKind::InvalidTransition,
        ),
    ];

    for (refusal, expected) in cases {
        let error = CommandError::from(AppError::Leasing(refusal));
        assert_eq!(error.kind, expected);
        for debug_id in ["LeaseId(", "UnitId(", "TenantId("] {
            assert!(!error.message.contains(debug_id), "{}", error.message);
        }
    }
}

fn signed(session: &Session, unit_id: u64, tenant_id: u64, start: &str, end: &str) -> u64 {
    let id = draft_lease_in(session, terms(unit_id, tenant_id, start, end)).unwrap();
    sign_lease_in(session, id).unwrap();
    id
}

fn on_lease(kind: AttentionKind, lease_id: u64, unit_label: &str) -> AttentionItemDto {
    AttentionItemDto {
        kind,
        property_id: None,
        lease_id: Some(lease_id),
        address_label: "1 Invented St, Haifa".into(),
        unit_label: Some(unit_label.into()),
        tenant_names: vec!["Invented Tenant".into()],
        days_left: None,
        notice_deadline: None,
        days_to_notice_deadline: None,
    }
}

#[test]
fn the_overview_sums_active_rent_and_lists_attention_as_of_the_session_date() {
    let dir = TempDir::new().unwrap();
    let session = session_on(dir.path(), day(2026, Month::May, 10));
    set_up(&session);
    let (unit_a, tenant_id) = a_unit_and_a_tenant(&session);
    let property_id = list_properties_in(&session).unwrap()[0].id;
    let unit_b = add_unit_in(&session, property_id, "B", UnitSpecsInput::default()).unwrap();
    let unit_c = add_unit_in(&session, property_id, "C", UnitSpecsInput::default()).unwrap();
    let ending = signed(&session, unit_a, tenant_id, "2026-01-01", "2026-06-30");
    let holdover = signed(&session, unit_c, tenant_id, "2025-05-01", "2026-04-30");
    let draft = draft_lease_in(
        &session,
        terms(unit_b, tenant_id, "2026-08-01", "2027-07-31"),
    )
    .unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();

    assert_eq!(
        get_overview_summary_in(&session).unwrap(),
        OverviewSummaryDto {
            monthly_rent: 900_100,
            currency: "ILS".into(),
            occupied_units: 2,
            total_units: 3,
            property_count: 1,
            tenant_count: 1,
            attention: vec![
                on_lease(AttentionKind::Holdover, holdover, "C"),
                AttentionItemDto {
                    days_left: Some(51),
                    ..on_lease(AttentionKind::EndingSoon, ending, "A")
                },
                on_lease(AttentionKind::DraftToSign, draft, "B"),
            ],
        }
    );
}

#[test]
fn an_empty_vault_has_zero_rent_in_the_installation_currency_and_nothing_to_do() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = session.begin_setup("USD", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();

    assert_eq!(
        get_overview_summary_in(&session).unwrap(),
        OverviewSummaryDto {
            monthly_rent: 0,
            currency: "USD".into(),
            occupied_units: 0,
            total_units: 0,
            property_count: 0,
            tenant_count: 0,
            attention: Vec::new(),
        }
    );
}

#[test]
fn inv_s10_the_overview_reports_locked_after_lock() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    set_up_and_lock(&session);

    let refused = get_overview_summary_in(&session).unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Locked);
    assert_eq!(refused.message, "the vault is locked");
}

#[test]
fn the_overview_is_refused_in_a_recovered_session() {
    let dir = TempDir::new().unwrap();
    let session = session(dir.path());
    let words = set_up_and_lock(&session);
    session.recover_with_words(&words).unwrap();

    let refused = get_overview_summary_in(&session).unwrap_err();

    assert_eq!(refused.kind, ErrorKind::WrongState);
    assert_eq!(
        refused.message,
        "set a new password before opening your records"
    );
}

#[test]
fn overview_summary_dto_serializes_flat_attention_items_and_minor_units() {
    let summary = OverviewSummaryDto {
        monthly_rent: 450_050,
        currency: "ILS".into(),
        occupied_units: 1,
        total_units: 2,
        property_count: 1,
        tenant_count: 2,
        attention: vec![
            AttentionItemDto {
                kind: AttentionKind::AddressNeedsReview,
                property_id: Some(3),
                lease_id: None,
                address_label: "Old line 1".into(),
                unit_label: None,
                tenant_names: Vec::new(),
                days_left: None,
                notice_deadline: None,
                days_to_notice_deadline: None,
            },
            AttentionItemDto {
                kind: AttentionKind::EndingSoon,
                property_id: None,
                lease_id: Some(4),
                address_label: "Herzl 5, Haifa".into(),
                unit_label: Some("A".into()),
                tenant_names: vec!["Dana".into(), "Avi".into()],
                days_left: Some(72),
                notice_deadline: Some("2026-06-01".into()),
                days_to_notice_deadline: Some(12),
            },
            AttentionItemDto {
                days_left: Some(40),
                ..on_lease(AttentionKind::EndingSoon, 7, "D")
            },
            on_lease(AttentionKind::Holdover, 5, "B"),
            on_lease(AttentionKind::DraftToSign, 6, "C"),
        ],
    };

    assert_eq!(
        serde_json::to_string(&summary).unwrap(),
        concat!(
            r#"{"monthlyRent":450050,"currency":"ILS","occupiedUnits":1,"totalUnits":2,"propertyCount":1,"tenantCount":2,"attention":["#,
            r#"{"kind":"addressNeedsReview","propertyId":3,"addressLabel":"Old line 1","tenantNames":[]},"#,
            r#"{"kind":"endingSoon","leaseId":4,"addressLabel":"Herzl 5, Haifa","unitLabel":"A","tenantNames":["Dana","Avi"],"daysLeft":72,"noticeDeadline":"2026-06-01","daysToNoticeDeadline":12},"#,
            r#"{"kind":"endingSoon","leaseId":7,"addressLabel":"1 Invented St, Haifa","unitLabel":"D","tenantNames":["Invented Tenant"],"daysLeft":40},"#,
            r#"{"kind":"holdover","leaseId":5,"addressLabel":"1 Invented St, Haifa","unitLabel":"B","tenantNames":["Invented Tenant"]},"#,
            r#"{"kind":"draftToSign","leaseId":6,"addressLabel":"1 Invented St, Haifa","unitLabel":"C","tenantNames":["Invented Tenant"]}"#,
            "]}"
        )
    );
}

#[test]
fn an_ending_soon_item_carries_its_notice_deadline_as_an_iso_date() {
    let item = AttentionItemDto::from(AttentionItem::EndingSoon {
        lease_id: LeaseId::from_raw(4),
        unit_label: "A".into(),
        address_label: "1 Invented St, Haifa".into(),
        tenant_names: vec!["Invented Tenant".into()],
        days_left: 50,
        notice_deadline: Some(day(2027, Month::May, 1)),
        days_to_notice_deadline: Some(-10),
    });

    assert_eq!(
        item,
        AttentionItemDto {
            days_left: Some(50),
            notice_deadline: Some("2027-05-01".into()),
            days_to_notice_deadline: Some(-10),
            ..on_lease(AttentionKind::EndingSoon, 4, "A")
        }
    );
}

#[test]
fn a_core_overflow_in_the_summary_maps_to_domain() {
    let error = CommandError::from(AppError::Billing(BillingError::from(MoneyError::Overflow)));

    assert_eq!(error.kind, ErrorKind::Domain);
}
