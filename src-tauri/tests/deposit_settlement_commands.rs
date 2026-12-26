use std::fs;
use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::arrears::{get_arrears_in, ArrearsViewDto};
use rentbook_app_lib::commands::billing::{
    get_lease_deposit_in, get_lease_ledger_in, record_deposit_deduction_in, record_deposit_hold_in,
    record_deposit_refund_in, record_payment_in, reverse_deposit_hold_in,
    reverse_deposit_settlement_in, DepositEntryDto, DepositEvidenceDto, DepositViewDto,
    LedgerViewDto,
};
use rentbook_app_lib::commands::documents::{
    attach_document_in, browse_documents_in, delete_document_in, delete_documents_in,
    list_documents_in, rename_document_in, unlink_document_in, view_document_in, BrowseFilterInput,
    Upload,
};
use rentbook_app_lib::commands::leases::{
    cancel_lease_in, draft_lease_in, draft_renewal_in, end_lease_in, sign_lease_in, LeaseTerms,
};
use rentbook_app_lib::commands::overview::{get_overview_summary_in, OverviewSummaryDto};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::documents::domain::{DocumentLink, EntityKind};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::FixedClock;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const RENT: i64 = 450_000;
const HELD: i64 = 900_000;
const MOVE_OUT: &str = "2026-05-03";
const DAY_BEFORE_MOVE_OUT: &str = "2026-05-02";
const TYPED: &str = "2026-05-06";
const TODAY: &str = "2026-05-10";
const TOMORROW: &str = "2026-05-11";

fn session_on(dir: &Path, day: u8) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(
        Date::from_calendar_date(2026, Month::May, day).unwrap(),
    ))
}

fn set_up(dir: &Path) -> Session {
    let session = session_on(dir, 10);
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

fn relock(session: &Session) {
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
}

fn terms(unit_id: u64, tenant_id: u64, start: &str, end: &str) -> LeaseTerms {
    LeaseTerms {
        unit_id,
        tenant_ids: vec![tenant_id],
        start: start.into(),
        end: end.into(),
        rent: RENT,
        due_day: 1,
        deposit: HELD,
        notice_days: None,
    }
}

/// A Signed lease on its own unit, with that unit and its tenant.
fn signed_lease(session: &Session, start: &str, end: &str) -> (u64, u64, u64) {
    let property = add_property_in(
        session,
        AddressInput {
            street: "Invented St".into(),
            city: "Haifa".into(),
            country: "IL".into(),
            ..AddressInput::default()
        },
    )
    .unwrap();
    let no_specs = UnitSpecsInput {
        beds: None,
        baths: None,
        area_sqm: None,
        notes: None,
    };
    let unit = add_unit_in(session, property, "Flat A", no_specs).unwrap();
    let tenant = add_tenant_in(
        session,
        TenantDetails {
            display_name: "Invented Tenant".into(),
            ..TenantDetails::default()
        },
    )
    .unwrap();
    let lease = draft_lease_in(session, terms(unit, tenant, start, end)).unwrap();
    sign_lease_in(session, lease).unwrap();
    (lease, unit, tenant)
}

/// Billed for March to May with nothing paid, and the whole deposit held as entry 1.
fn active_lease(session: &Session) -> u64 {
    let (lease, ..) = signed_lease(session, "2026-03-01", "2027-02-28");
    relock(session);
    record_deposit_hold_in(session, lease, HELD, "2026-03-01").unwrap();
    lease
}

fn ended_lease(session: &Session) -> u64 {
    let lease = active_lease(session);
    end_lease_in(session, lease, MOVE_OUT).unwrap();
    lease
}

fn cancelled_lease(session: &Session) -> u64 {
    let (lease, ..) = signed_lease(session, "2026-07-01", "2027-06-30");
    record_deposit_hold_in(session, lease, HELD, TODAY).unwrap();
    cancel_lease_in(session, lease).unwrap();
    lease
}

fn photo(name: &str) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n", name.as_bytes()].concat()
}

/// Stores an image of its own under `name`, linked to the lease.
fn attach(session: &Session, lease: u64, name: &str) -> u64 {
    let upload = Upload {
        link: Some(DocumentLink {
            kind: EntityKind::Lease,
            entity_id: lease,
        }),
        file_name: name.into(),
        mime: "image/png".into(),
        bytes: photo(name),
    };
    attach_document_in(session, upload).unwrap().document_id
}

fn stored_files(dir: &TempDir) -> usize {
    fs::read_dir(dir.path().join("blobs")).unwrap().count()
}

fn documents(session: &Session, lease: u64) -> Vec<u64> {
    let mut ids: Vec<u64> = list_documents_in(session, "lease", lease)
        .unwrap()
        .iter()
        .map(|document| document.id)
        .collect();
    ids.sort_unstable();
    ids
}

fn deduct(
    session: &Session,
    lease: u64,
    kind: &str,
    amount: i64,
    evidence: &[u64],
) -> Result<DepositViewDto, CommandError> {
    record_deposit_deduction_in(session, lease, kind, amount, TYPED, None, evidence)
}

fn refund(session: &Session, lease: u64, amount: i64) -> Result<DepositViewDto, CommandError> {
    record_deposit_refund_in(session, lease, amount, TYPED, None)
}

type RentFigures = (LedgerViewDto, ArrearsViewDto, OverviewSummaryDto);

fn rent_figures(session: &Session, lease: u64) -> RentFigures {
    (
        get_lease_ledger_in(session, lease).unwrap(),
        get_arrears_in(session).unwrap(),
        get_overview_summary_in(session).unwrap(),
    )
}

fn everything(session: &Session, lease: u64) -> (DepositViewDto, RentFigures) {
    (
        get_lease_deposit_in(session, lease).unwrap(),
        rent_figures(session, lease),
    )
}

fn refusal(result: Result<DepositViewDto, CommandError>) -> (ErrorKind, String) {
    let refused = result.unwrap_err();
    assert!(
        !refused.message.chars().any(|c| c.is_ascii_digit()),
        "{refused:?} names an id"
    );
    (refused.kind, refused.message)
}

fn refused(kind: ErrorKind, message: &str) -> (ErrorKind, String) {
    (kind, message.to_owned())
}

fn entry(view: &DepositViewDto, id: u64) -> &DepositEntryDto {
    view.entries.iter().find(|entry| entry.id == id).unwrap()
}

#[test]
fn every_deduction_kind_and_a_refund_are_read_back_after_a_relock() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let door = attach(&session, lease, "door.png");
    let oven = attach(&session, lease, "oven.png");

    deduct(&session, lease, "UnpaidRent", 100_000, &[]).unwrap();
    record_deposit_deduction_in(
        &session,
        lease,
        "Damage",
        50_000,
        MOVE_OUT,
        Some("  broken door "),
        &[oven, door],
    )
    .unwrap();
    deduct(&session, lease, "Cleaning", 40_000, &[oven]).unwrap();
    deduct(&session, lease, "Other", 30_000, &[door]).unwrap();
    let recorded =
        record_deposit_refund_in(&session, lease, 200_000, TODAY, Some("by transfer")).unwrap();

    assert_eq!(recorded.held, HELD - 420_000);
    assert_eq!(recorded.still_to_come, 0);
    let evidence = |ids: &[(u64, &str)]| -> Vec<DepositEvidenceDto> {
        ids.iter()
            .map(|&(id, name)| DepositEvidenceDto {
                id,
                name: name.into(),
            })
            .collect()
    };
    let line = |id, kind: &str, deduction_kind, amount, date: &str| DepositEntryDto {
        id,
        kind: kind.into(),
        deduction_kind,
        amount: Some(amount),
        date: date.into(),
        note: None,
        evidence: Vec::new(),
        reversed: false,
        can_undo: true,
        reverses: None,
    };
    assert_eq!(
        recorded.entries,
        [
            DepositEntryDto {
                can_undo: false,
                ..line(1, "Hold", None, HELD, "2026-03-01")
            },
            line(2, "Deduction", Some("UnpaidRent"), 100_000, TYPED),
            DepositEntryDto {
                note: Some("broken door".into()),
                evidence: evidence(&[(door, "door.png"), (oven, "oven.png")]),
                ..line(3, "Deduction", Some("Damage"), 50_000, MOVE_OUT)
            },
            DepositEntryDto {
                evidence: evidence(&[(oven, "oven.png")]),
                ..line(4, "Deduction", Some("Cleaning"), 40_000, TYPED)
            },
            DepositEntryDto {
                evidence: evidence(&[(door, "door.png")]),
                ..line(5, "Deduction", Some("Other"), 30_000, TYPED)
            },
            DepositEntryDto {
                note: Some("by transfer".into()),
                ..line(6, "Refund", None, 200_000, TODAY)
            },
        ]
    );

    relock(&session);

    assert_eq!(get_lease_deposit_in(&session, lease).unwrap(), recorded);
}

#[test]
fn an_unpaid_rent_deduction_pays_the_ledger_and_its_undo_reopens_the_charge() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let before = everything(&session, lease);

    let kept = deduct(&session, lease, "UnpaidRent", RENT, &[]).unwrap();

    assert_eq!(kept.held, HELD - RENT);
    let (ledger, arrears, _) = rent_figures(&session, lease);
    let transfers: Vec<_> = ledger
        .lines
        .iter()
        .filter(|line| line.kind == "DepositTransfer")
        .collect();
    assert_eq!(transfers.len(), 1);
    assert_eq!(transfers[0].date, TYPED);
    assert_eq!(transfers[0].amount, -RENT);
    assert!(!transfers[0].can_undo);
    let (ledger_before, arrears_before, _) = &before.1;
    assert_eq!(ledger.closing_balance, ledger_before.closing_balance - RENT);
    assert_eq!(
        arrears.arrears[0].overdue.len(),
        arrears_before.arrears[0].overdue.len() - 1
    );

    let undone = reverse_deposit_settlement_in(&session, lease, 2).unwrap();
    relock(&session);

    assert_eq!(undone.held, HELD);
    assert_eq!(get_lease_deposit_in(&session, lease).unwrap(), undone);
    let (deduction, reversal) = (entry(&undone, 2), entry(&undone, 3));
    assert!(deduction.reversed && !deduction.can_undo);
    assert_eq!(reversal.kind, "DeductionReversal");
    assert_eq!(
        (reversal.reverses, reversal.date.as_str()),
        (Some(2), TODAY)
    );
    assert!(!reversal.can_undo);
    let (ledger, arrears, overview) = rent_figures(&session, lease);
    assert_eq!(ledger.closing_balance, ledger_before.closing_balance);
    assert_eq!(arrears, *arrears_before);
    assert_eq!(overview, before.1 .2);
}

#[test]
fn only_unpaid_rent_changes_rent_figures_and_every_undo_restores_held() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let before = rent_figures(&session, lease);

    let mut next = 2;
    for kind in ["Damage", "Cleaning", "Other", "Refund"] {
        let recorded = match kind {
            "Refund" => refund(&session, lease, 70_000),
            _ => deduct(&session, lease, kind, 70_000, &[photo]),
        }
        .unwrap();
        assert_eq!(recorded.held, HELD - 70_000, "{kind}");
        assert_eq!(rent_figures(&session, lease), before, "{kind}");

        let undone = reverse_deposit_settlement_in(&session, lease, next).unwrap();
        assert_eq!(undone.held, HELD, "{kind}");
        assert!(entry(&undone, 1).can_undo, "{kind}");
        assert_eq!(rent_figures(&session, lease), before, "{kind}");
        next += 2;
    }
}

#[test]
fn each_undo_command_refuses_the_other_kind_of_entry_and_a_second_undo() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    deduct(&session, lease, "Damage", 10_000, &[photo]).unwrap();
    let before = everything(&session, lease);

    assert_eq!(
        refusal(reverse_deposit_settlement_in(&session, lease, 1)),
        refused(
            ErrorKind::Domain,
            "only a deduction or a refund can be undone this way"
        )
    );
    assert_eq!(
        refusal(reverse_deposit_hold_in(&session, lease, 2)),
        refused(
            ErrorKind::Domain,
            "only a deposit received can be undone this way"
        )
    );
    assert_eq!(everything(&session, lease), before);

    reverse_deposit_settlement_in(&session, lease, 2).unwrap();
    let before = everything(&session, lease);
    assert_eq!(
        refusal(reverse_deposit_settlement_in(&session, lease, 2)),
        refused(
            ErrorKind::Domain,
            "this deduction or refund has already been undone"
        )
    );
    assert_eq!(everything(&session, lease), before);
}

#[test]
fn a_missing_malformed_future_or_pre_move_out_date_is_refused_and_stores_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let before = everything(&session, lease);
    let malformed = "enter each date as YYYY-MM-DD";

    for (date, message) in [
        ("", malformed),
        ("06/05/2026", malformed),
        ("2026-05-32", malformed),
        (
            TOMORROW,
            "the date of a deduction or refund cannot be after today",
        ),
        (
            DAY_BEFORE_MOVE_OUT,
            "the date of a deduction or refund cannot be before the move-out date",
        ),
    ] {
        let expected = refused(ErrorKind::Validation, message);
        for (kind, evidence) in [("Damage", &[photo][..]), ("UnpaidRent", &[])] {
            let outcome =
                record_deposit_deduction_in(&session, lease, kind, 1_000, date, None, evidence);
            assert_eq!(refusal(outcome), expected, "{kind} on {date:?}");
        }
        let outcome = record_deposit_refund_in(&session, lease, 1_000, date, None);
        assert_eq!(refusal(outcome), expected, "refund on {date:?}");
    }

    assert_eq!(everything(&session, lease), before);
}

#[test]
fn a_note_is_trimmed_before_its_length_is_checked_and_a_blank_one_is_no_note() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let longest = "ש".repeat(2_000);
    let padded = format!("  {longest}\n");
    let too_long = "ש".repeat(2_001);
    let record = |note: Option<&str>| {
        [
            record_deposit_deduction_in(&session, lease, "Damage", 1_000, TYPED, note, &[photo]),
            record_deposit_refund_in(&session, lease, 1_000, TYPED, note),
        ]
    };

    for (note, stored) in [
        (None, None),
        (Some("   "), None),
        (Some(" paid in cash "), Some("paid in cash")),
        (Some(padded.as_str()), Some(longest.as_str())),
    ] {
        for view in record(note) {
            let view = view.unwrap();
            assert_eq!(view.entries.last().unwrap().note.as_deref(), stored);
        }
    }
    let before = everything(&session, lease);
    for outcome in record(Some(&too_long)) {
        assert_eq!(
            refusal(outcome),
            refused(
                ErrorKind::Validation,
                "a deduction or refund note can be at most two thousand characters"
            )
        );
    }
    assert_eq!(everything(&session, lease), before);
}

#[test]
fn an_unknown_deduction_kind_is_refused_and_not_kept_as_other() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let before = everything(&session, lease);

    for kind in ["", "damage", "UNPAID_RENT", "Refund", "Other "] {
        assert_eq!(
            refusal(deduct(&session, lease, kind, 1_000, &[photo])),
            refused(ErrorKind::Validation, "choose what the deduction is for"),
            "{kind:?}"
        );
    }

    assert_eq!(everything(&session, lease), before);
}

#[test]
fn refusals_say_what_is_wrong_and_change_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let gone = attach(&session, lease, "gone.png");
    delete_document_in(&session, gone).unwrap();
    let before = everything(&session, lease);
    let over_held = refused(
        ErrorKind::Domain,
        "that is more than the deposit money still held",
    );
    let zero = refused(
        ErrorKind::Validation,
        "a deduction or refund must be more than zero",
    );
    let try_deduct =
        |kind, amount, evidence: &[u64]| refusal(deduct(&session, lease, kind, amount, evidence));

    assert_eq!(try_deduct("Damage", HELD + 1, &[photo]), over_held);
    assert_eq!(refusal(refund(&session, lease, HELD + 1)), over_held);
    assert_eq!(try_deduct("Damage", 0, &[photo]), zero);
    assert_eq!(refusal(refund(&session, lease, 0)), zero);
    assert_eq!(
        try_deduct("Damage", 1_000, &[]),
        refused(
            ErrorKind::Validation,
            "choose at least one document as evidence for this deduction"
        )
    );
    assert_eq!(
        try_deduct("UnpaidRent", 1_000, &[photo]),
        refused(
            ErrorKind::Validation,
            "a deduction for unpaid rent takes no evidence"
        )
    );
    assert_eq!(
        try_deduct("Damage", 1_000, &[photo, gone]),
        refused(
            ErrorKind::DocumentNotFound,
            "that document is not on record"
        )
    );

    assert_eq!(everything(&session, lease), before);
}

#[test]
fn an_unpaid_rent_deduction_cannot_exceed_what_is_owed_or_pay_a_settled_ledger() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = active_lease(&session);
    let owed = get_lease_ledger_in(&session, lease)
        .unwrap()
        .closing_balance;
    record_payment_in(&session, lease, owed - 1_000, TODAY, None).unwrap();
    end_lease_in(&session, lease, MOVE_OUT).unwrap();
    let before = everything(&session, lease);

    assert_eq!(
        refusal(deduct(&session, lease, "UnpaidRent", 1_001, &[])),
        refused(
            ErrorKind::WriteOffExceedsOwed,
            "that is more than this lease still owes"
        )
    );
    assert_eq!(everything(&session, lease), before);

    deduct(&session, lease, "UnpaidRent", 1_000, &[]).unwrap();
    assert_eq!(
        refusal(deduct(&session, lease, "UnpaidRent", 1, &[])),
        refused(ErrorKind::NoOpenCharge, "this lease has no unpaid charge")
    );
}

#[test]
fn a_cancelled_lease_is_settled_at_once_and_has_no_unpaid_rent_to_deduct() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = cancelled_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let before = everything(&session, lease);
    assert!(before.0.can_settle);

    assert_eq!(
        refusal(deduct(&session, lease, "UnpaidRent", 1_000, &[])),
        refused(ErrorKind::NoOpenCharge, "this lease has no unpaid charge")
    );
    assert_eq!(everything(&session, lease), before);

    deduct(&session, lease, "Other", 100_000, &[photo]).unwrap();
    let refunded = refund(&session, lease, HELD - 100_000).unwrap();
    assert_eq!(refunded.held, 0);
}

#[test]
fn settlement_opens_on_the_move_out_date_and_never_on_a_lease_still_running() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = active_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    let not_yet = refused(
        ErrorKind::Domain,
        "a deduction or refund can be recorded once the lease has ended and the tenant has moved out",
    );
    let refused_everywhere = |session: &Session| {
        let before = everything(session, lease);
        assert!(!before.0.can_settle);
        assert_eq!(
            refusal(deduct(session, lease, "Damage", 1_000, &[photo])),
            not_yet
        );
        assert_eq!(
            refusal(deduct(session, lease, "UnpaidRent", 1_000, &[])),
            not_yet
        );
        assert_eq!(refusal(refund(session, lease, 1_000)), not_yet);
        assert_eq!(everything(session, lease), before);
    };
    refused_everywhere(&session);
    end_lease_in(&session, lease, TOMORROW).unwrap();
    refused_everywhere(&session);
    drop(session);

    let session = session_on(dir.path(), 11);
    session.unlock_with_password(PASSWORD).unwrap();

    assert!(get_lease_deposit_in(&session, lease).unwrap().can_settle);
    let refunded = record_deposit_refund_in(&session, lease, HELD, TOMORROW, None).unwrap();
    assert_eq!(refunded.held, 0);
}

#[test]
fn a_renewed_lease_cannot_be_settled() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let (lease, unit, tenant) = signed_lease(&session, "2026-03-01", "2027-02-28");
    relock(&session);
    record_deposit_hold_in(&session, lease, HELD, TODAY).unwrap();
    let renewal =
        draft_renewal_in(&session, lease, terms(unit, tenant, TODAY, "2027-05-09")).unwrap();
    sign_lease_in(&session, renewal).unwrap();
    relock(&session);

    for id in [lease, renewal] {
        assert!(!get_lease_deposit_in(&session, id).unwrap().can_settle);
    }
    assert_eq!(refusal(refund(&session, lease, 1_000)).0, ErrorKind::Domain);
    assert_eq!(get_lease_deposit_in(&session, lease).unwrap().held, HELD);
}

#[test]
fn evidence_is_shown_under_the_current_name_of_the_document() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let photo = attach(&session, lease, "photo.png");
    deduct(&session, lease, "Damage", 1_000, &[photo]).unwrap();

    rename_document_in(&session, photo, "broken door.png").unwrap();

    let view = get_lease_deposit_in(&session, lease).unwrap();
    assert_eq!(
        serde_json::to_value(entry(&view, 2)).unwrap(),
        serde_json::json!({
            "id": 2,
            "kind": "Deduction",
            "deductionKind": "Damage",
            "amount": 1_000,
            "date": TYPED,
            "note": null,
            "evidence": [{ "id": photo, "name": "broken door.png" }],
            "reversed": false,
            "canUndo": true,
            "reverses": null,
        })
    );
}

/// The ids listed, the ids marked as evidence, and the number beside Unlinked.
fn browse(
    session: &Session,
    linked_state: &str,
    search: Option<&str>,
) -> (Vec<u64>, Vec<u64>, usize) {
    let filter = BrowseFilterInput {
        search: search.map(str::to_owned),
        linked_state: linked_state.into(),
        records: Vec::new(),
        file_types: Vec::new(),
    };
    let found = browse_documents_in(session, filter).unwrap();
    let listed = found.documents.iter().map(|document| document.id).collect();
    (listed, found.evidence_ids, found.unlinked_count)
}

#[test]
fn inv_d23_evidence_without_links_is_unlinked_only_before_the_deduction_and_after_its_undo() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let loose = attach(&session, lease, "loose.png");
    let proof = attach(&session, lease, "proof.png");
    for id in [loose, proof] {
        unlink_document_in(&session, id, "lease", lease).unwrap();
    }
    let not_evidence = || {
        assert_eq!(
            browse(&session, "all", None),
            (vec![loose, proof], vec![], 2)
        );
        assert_eq!(browse(&session, "linked", None), (vec![], vec![], 2));
        assert_eq!(
            browse(&session, "unlinked", None),
            (vec![loose, proof], vec![], 2)
        );
    };
    not_evidence();

    deduct(&session, lease, "Damage", 1_000, &[proof]).unwrap();
    relock(&session);

    assert_eq!(
        browse(&session, "all", None),
        (vec![loose, proof], vec![proof], 1)
    );
    assert_eq!(
        browse(&session, "linked", None),
        (vec![proof], vec![proof], 1)
    );
    assert_eq!(browse(&session, "unlinked", None), (vec![loose], vec![], 1));
    assert_eq!(
        browse(&session, "all", Some("loose")),
        (vec![loose], vec![], 1)
    );

    reverse_deposit_settlement_in(&session, lease, 2).unwrap();

    not_evidence();
}

#[test]
fn inv_d23_a_document_proving_two_deductions_stays_evidence_until_both_are_undone() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let proof = attach(&session, lease, "proof.png");
    unlink_document_in(&session, proof, "lease", lease).unwrap();
    deduct(&session, lease, "Damage", 1_000, &[proof]).unwrap();
    deduct(&session, lease, "Cleaning", 1_000, &[proof]).unwrap();

    reverse_deposit_settlement_in(&session, lease, 2).unwrap();
    assert_eq!(browse(&session, "all", None), (vec![proof], vec![proof], 0));

    reverse_deposit_settlement_in(&session, lease, 3).unwrap();
    assert_eq!(browse(&session, "all", None), (vec![proof], vec![], 1));
}

#[test]
fn deleting_the_last_evidence_is_refused_with_rows_and_files_kept_until_the_undo() {
    for in_bulk in [false, true] {
        let dir = TempDir::new().unwrap();
        let session = set_up(dir.path());
        let lease = ended_lease(&session);
        let unrelated = attach(&session, lease, "unrelated.png");
        let proof = attach(&session, lease, "proof.png");
        deduct(&session, lease, "Damage", 1_000, &[proof]).unwrap();
        let delete = || {
            if in_bulk {
                delete_documents_in(&session, &[unrelated, proof])
            } else {
                delete_document_in(&session, proof)
            }
        };
        let before = everything(&session, lease);

        let refused = delete().unwrap_err();

        assert_eq!(refused.kind, ErrorKind::Domain);
        assert_eq!(
            refused.message,
            "a deduction would be left without evidence; look for the Evidence mark on the Documents page to see which documents to check, and undo that deduction first"
        );
        assert_eq!(everything(&session, lease), before);
        assert_eq!(documents(&session, lease), [unrelated, proof]);
        assert_eq!(stored_files(&dir), 2);
        for (id, name) in [(unrelated, "unrelated.png"), (proof, "proof.png")] {
            assert_eq!(view_document_in(&session, id).unwrap(), photo(name));
        }

        reverse_deposit_settlement_in(&session, lease, 2).unwrap();
        delete().unwrap();

        let left: &[u64] = if in_bulk { &[] } else { &[unrelated] };
        assert_eq!(documents(&session, lease), left);
        assert_eq!(stored_files(&dir), left.len());
        let view = get_lease_deposit_in(&session, lease).unwrap();
        assert_eq!(view.entries.len(), 3);
        assert!(entry(&view, 2).evidence.is_empty());
    }
}

#[test]
fn settlement_commands_refuse_an_unknown_lease_and_a_locked_vault() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let lease = ended_lease(&session);
    let attempts = |lease| {
        [
            deduct(&session, lease, "UnpaidRent", 1_000, &[]),
            refund(&session, lease, 1_000),
            reverse_deposit_settlement_in(&session, lease, 1),
        ]
    };

    for outcome in attempts(42) {
        assert_eq!(
            refusal(outcome),
            refused(ErrorKind::Domain, "that lease is not on record")
        );
    }
    session.lock().unwrap();
    for outcome in attempts(lease) {
        assert_eq!(outcome.unwrap_err().kind, ErrorKind::Locked);
    }
}
