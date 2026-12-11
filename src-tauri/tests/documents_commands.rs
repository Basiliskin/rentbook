use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rentbook_app_lib::commands::documents::{
    attach_document_in, delete_document_in, list_documents_in, read_upload, view_document_in,
    Upload,
};
use rentbook_app_lib::commands::leases::{discard_lease_in, draft_lease_in, LeaseTerms};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::documents::domain::{DocumentLink, EntityKind, MAX_DOCUMENT_BYTES};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::FixedClock;
use rentbook_vault::Argon2Params;
use serde_json::json;
use tauri::http::{HeaderMap, HeaderName, HeaderValue};
use tauri::ipc::InvokeBody;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\ninvented image body";
const PDF: &[u8] = b"%PDF-1.7 invented document body";
const TEXT: &[u8] = b"invented plain notes";

struct Profile {
    dir: TempDir,
    session: Session,
    words: String,
}

impl Profile {
    fn blob_files(&self) -> Vec<PathBuf> {
        match fs::read_dir(self.dir.path().join("blobs")) {
            Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
            Err(_) => Vec::new(),
        }
    }
}

fn open_profile() -> Profile {
    let dir = TempDir::new().unwrap();
    let session = session_on(dir.path());
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    Profile {
        dir,
        session,
        words,
    }
}

fn session_on(dir: &Path) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(
        Date::from_calendar_date(2026, Month::May, 10).unwrap(),
    ))
}

fn tenant(session: &Session) -> u64 {
    add_tenant_in(
        session,
        TenantDetails {
            display_name: "Invented Tenant".into(),
            ..TenantDetails::default()
        },
    )
    .unwrap()
}

fn property(session: &Session) -> u64 {
    add_property_in(
        session,
        AddressInput {
            street: "Invented St".into(),
            city: "Haifa".into(),
            country: "IL".into(),
            ..AddressInput::default()
        },
    )
    .unwrap()
}

fn draft_lease(session: &Session) -> u64 {
    let unit_id = add_unit_in(
        session,
        property(session),
        "Flat 1",
        UnitSpecsInput {
            beds: None,
            baths: None,
            area_sqm: None,
            notes: None,
        },
    )
    .unwrap();
    draft_lease_in(
        session,
        LeaseTerms {
            unit_id,
            tenant_ids: vec![tenant(session)],
            start: "2026-06-01".into(),
            end: "2027-05-31".into(),
            rent: 450_000,
            due_day: 1,
            deposit: 0,
        },
    )
    .unwrap()
}

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    pairs
        .iter()
        .map(|(name, value)| {
            (
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            )
        })
        .collect()
}

fn upload_headers(kind: &str, id: u64, name: &str, length: usize) -> HeaderMap {
    headers(&[
        ("entityKind", kind),
        ("entityId", &id.to_string()),
        ("fileName", name),
        ("mime", "application/octet-stream"),
        ("byteLength", &length.to_string()),
    ])
}

fn upload(kind: EntityKind, entity_id: u64, name: &str, bytes: &[u8]) -> Upload {
    Upload {
        link: DocumentLink { kind, entity_id },
        file_name: name.into(),
        mime: "application/octet-stream".into(),
        bytes: bytes.to_vec(),
    }
}

fn attach(profile: &Profile, kind: EntityKind, id: u64, bytes: &[u8]) -> u64 {
    attach_document_in(&profile.session, upload(kind, id, "scan", bytes)).unwrap()
}

fn listed(profile: &Profile, kind: &str, id: u64) -> Vec<u64> {
    list_documents_in(&profile.session, kind, id)
        .unwrap()
        .iter()
        .map(|document| document.id)
        .collect()
}

fn kind<T: std::fmt::Debug>(result: Result<T, CommandError>) -> ErrorKind {
    result.unwrap_err().kind
}

#[test]
fn a_body_of_another_length_than_announced_is_refused_and_nothing_is_stored() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    for announced in [PNG.len() + 1, PNG.len() - 1] {
        let refused = read_upload(
            &upload_headers("tenant", tenant, "scan.png", announced),
            &InvokeBody::Raw(PNG.to_vec()),
        );
        assert_eq!(kind(refused), ErrorKind::Validation);
    }
    assert!(profile.blob_files().is_empty());
    assert!(listed(&profile, "tenant", tenant).is_empty());
}

#[test]
fn only_raw_bodies_with_every_detail_are_read() {
    let complete = upload_headers("tenant", 1, "scan.png", PNG.len());
    let json_body = InvokeBody::Json(json!({ "bytes": [1, 2, 3] }));
    assert_eq!(
        kind(read_upload(&complete, &json_body)),
        ErrorKind::Validation
    );

    let body = InvokeBody::Raw(PNG.to_vec());
    for missing in ["entityKind", "entityId", "fileName", "mime", "byteLength"] {
        let mut partial = complete.clone();
        partial.remove(missing);
        assert_eq!(kind(read_upload(&partial, &body)), ErrorKind::Validation);
    }
    let not_a_number = headers(&[
        ("entityKind", "tenant"),
        ("entityId", "first"),
        ("fileName", "scan.png"),
        ("mime", "image/png"),
        ("byteLength", "27"),
    ]);
    assert_eq!(
        kind(read_upload(&not_a_number, &body)),
        ErrorKind::Validation
    );

    let read = read_upload(&complete, &body).unwrap();
    assert_eq!(read, upload(EntityKind::Tenant, 1, "scan.png", PNG));
}

#[test]
fn file_names_are_percent_decoded_and_malformed_escapes_are_refused() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let body = InvokeBody::Raw(PDF.to_vec());
    let read = read_upload(
        &upload_headers("tenant", tenant, "lease%20scan%C3%A9.pdf", PDF.len()),
        &body,
    )
    .unwrap();
    attach_document_in(&profile.session, read).unwrap();
    let listed = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    assert_eq!(listed[0].original_name, "lease scané.pdf");

    for malformed in ["scan%E", "scan%ZZ.pdf", "scan%", "%FF.pdf"] {
        let refused = read_upload(
            &upload_headers("tenant", tenant, malformed, PDF.len()),
            &body,
        );
        assert_eq!(kind(refused), ErrorKind::Validation, "{malformed}");
    }
}

#[test]
fn a_kind_of_record_that_cannot_hold_documents_is_refused() {
    let profile = open_profile();
    let refused = read_upload(
        &upload_headers("vendor", 1, "invoice.pdf", PDF.len()),
        &InvokeBody::Raw(PDF.to_vec()),
    );
    assert_eq!(kind(refused), ErrorKind::Validation);
    assert_eq!(
        kind(list_documents_in(&profile.session, "vendor", 1)),
        ErrorKind::Validation
    );
    assert!(profile.blob_files().is_empty());
}

#[test]
fn attach_list_and_view_round_trip() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach_document_in(
        &profile.session,
        upload(EntityKind::Tenant, tenant, "id card.png", PNG),
    )
    .unwrap();

    let listed = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);
    assert_eq!(listed[0].original_name, "id card.png");
    assert_eq!(listed[0].size, PNG.len() as u64);
    assert_eq!(listed[0].added_at, "2026-05-10");
    assert_eq!(listed[0].viewable_mime, Some("image/png"));
    assert_eq!(view_document_in(&profile.session, id).unwrap(), PNG);

    let stored = fs::read(&profile.blob_files()[0]).unwrap();
    assert!(!stored.windows(PNG.len()).any(|window| window == PNG));
}

#[test]
fn the_list_has_the_keys_the_ui_reads() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    attach(&profile, EntityKind::Tenant, tenant, TEXT);
    attach(&profile, EntityKind::Tenant, tenant, PDF);

    let listed =
        serde_json::to_value(list_documents_in(&profile.session, "tenant", tenant).unwrap())
            .unwrap();
    let rows = listed.as_array().unwrap();
    let mut keys: Vec<&String> = rows[0].as_object().unwrap().keys().collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["addedAt", "id", "originalName", "size", "viewableMime"]
    );
    assert_eq!(rows[0]["viewableMime"], json!(null));
    assert_eq!(rows[1]["viewableMime"], json!("application/pdf"));
}

#[test]
fn inv_s19_the_same_file_attached_twice_is_stored_once() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let first = attach(&profile, EntityKind::Tenant, tenant, PNG);
    let second = attach(&profile, EntityKind::Property, property, PNG);
    assert_ne!(first, second);
    assert_eq!(profile.blob_files().len(), 1);
}

#[test]
fn inv_d3_a_file_over_the_limit_is_refused_before_it_is_encrypted() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let oversize = vec![0u8; MAX_DOCUMENT_BYTES as usize + 1];
    let refused = attach_document_in(
        &profile.session,
        upload(EntityKind::Tenant, tenant, "big.bin", &oversize),
    );
    assert_eq!(kind(refused), ErrorKind::DocumentTooLarge);
    assert!(profile.blob_files().is_empty());
    assert!(listed(&profile, "tenant", tenant).is_empty());
}

#[test]
fn inv_d2_a_record_that_is_not_on_file_is_refused_and_leaves_no_file() {
    let profile = open_profile();
    let refused = attach_document_in(&profile.session, upload(EntityKind::Lease, 7, "x", PDF));
    assert_eq!(kind(refused), ErrorKind::UnknownLinkedEntity);
    assert!(profile.blob_files().is_empty());
    assert!(listed(&profile, "lease", 7).is_empty());
}

#[test]
fn a_file_the_app_cannot_show_attaches_and_deletes_but_is_not_viewed() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, TEXT);
    assert_eq!(
        kind(view_document_in(&profile.session, id)),
        ErrorKind::DocumentNotViewable
    );
    delete_document_in(&profile.session, id).unwrap();
    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert!(profile.blob_files().is_empty());
    assert_eq!(
        kind(delete_document_in(&profile.session, id)),
        ErrorKind::DocumentNotFound
    );
}

#[test]
fn inv_d4_a_shared_file_stays_until_its_last_document_is_deleted() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let first = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let second = attach(&profile, EntityKind::Property, property, PDF);

    delete_document_in(&profile.session, first).unwrap();
    assert_eq!(profile.blob_files().len(), 1);
    assert_eq!(view_document_in(&profile.session, second).unwrap(), PDF);

    delete_document_in(&profile.session, second).unwrap();
    assert!(profile.blob_files().is_empty());
}

#[test]
fn inv_d5_discarding_a_draft_lease_removes_its_documents_and_their_file() {
    let profile = open_profile();
    let lease = draft_lease(&profile.session);
    attach(&profile, EntityKind::Lease, lease, PDF);
    assert_eq!(profile.blob_files().len(), 1);

    discard_lease_in(&profile.session, lease).unwrap();
    assert!(listed(&profile, "lease", lease).is_empty());
    assert!(profile.blob_files().is_empty());
}

#[test]
fn a_missing_file_is_reported_without_naming_where_it_was() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PNG);
    fs::remove_file(&profile.blob_files()[0]).unwrap();

    let missing = view_document_in(&profile.session, id).unwrap_err();
    assert_eq!(missing.kind, ErrorKind::DocumentFileMissing);
    assert_eq!(missing.message, "file not available in this profile");
    delete_document_in(&profile.session, id).unwrap();
}

#[test]
fn document_refusal_texts_name_no_ids_or_paths() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let text_id = attach(&profile, EntityKind::Tenant, tenant, TEXT);
    let oversize = vec![0u8; MAX_DOCUMENT_BYTES as usize + 1];
    let refusals = [
        attach_document_in(
            &profile.session,
            upload(EntityKind::Tenant, tenant, "big", &oversize),
        )
        .unwrap_err(),
        view_document_in(&profile.session, text_id).unwrap_err(),
        attach_document_in(&profile.session, upload(EntityKind::Unit, 40, "x", PDF)).unwrap_err(),
        delete_document_in(&profile.session, 90).unwrap_err(),
    ];
    for refusal in refusals {
        let message = &refusal.message;
        assert!(
            !message.contains(|c: char| c.is_ascii_digit() || c == '/' || c == '{'),
            "{message}"
        );
    }
}

#[test]
fn documents_need_an_open_vault() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    profile.session.lock().unwrap();
    assert_eq!(
        kind(attach_document_in(
            &profile.session,
            upload(EntityKind::Tenant, tenant, "x", PDF)
        )),
        ErrorKind::Locked
    );
    assert_eq!(
        kind(view_document_in(&profile.session, 1)),
        ErrorKind::Locked
    );

    profile.session.recover_with_words(&profile.words).unwrap();
    let refused = delete_document_in(&profile.session, 1).unwrap_err();
    assert_eq!(refused.kind, ErrorKind::WrongState);
    assert_eq!(
        refused.message,
        "set a new password before opening your records"
    );
    assert!(profile.blob_files().is_empty());
}
