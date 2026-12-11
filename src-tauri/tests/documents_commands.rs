use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rentbook_app_lib::commands::documents::{
    attach_document_in, browse_documents_in, delete_document_in, list_documents_in, read_upload,
    view_document_in, BrowseDocumentsDto, Upload,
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
        link: Some(DocumentLink { kind, entity_id }),
        file_name: name.into(),
        mime: "application/octet-stream".into(),
        bytes: bytes.to_vec(),
    }
}

fn attach(profile: &Profile, kind: EntityKind, id: u64, bytes: &[u8]) -> u64 {
    attach_document_in(&profile.session, upload(kind, id, "scan", bytes)).unwrap()
}

fn unlinked(name: &str, bytes: &[u8]) -> Upload {
    Upload {
        link: None,
        file_name: name.into(),
        mime: "application/octet-stream".into(),
        bytes: bytes.to_vec(),
    }
}

fn next_document_id(profile: &Profile) -> u64 {
    profile
        .session
        .with_store(|store, _| {
            store
                .run(
                    |tx| Ok((tx.documents().0.next_id()?.raw(), Vec::<()>::new())),
                    &[],
                )
                .map_err(CommandError::from)
        })
        .unwrap()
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
fn an_upload_without_record_details_is_read_as_unlinked() {
    let body = InvokeBody::Raw(PNG.to_vec());
    let length = PNG.len().to_string();
    let file_only = [
        ("fileName", "scan.png"),
        ("mime", "image/png"),
        ("byteLength", length.as_str()),
    ];
    let read = read_upload(&headers(&file_only), &body).unwrap();
    assert_eq!(read.link, None);
    assert_eq!(read.file_name, "scan.png");
    assert_eq!(read.mime, "image/png");
    assert_eq!(read.bytes, PNG);

    for half in [("entityKind", "tenant"), ("entityId", "1")] {
        let mut partial = headers(&file_only);
        partial.extend(headers(&[half]));
        assert_eq!(kind(read_upload(&partial, &body)), ErrorKind::Validation);
    }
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
fn an_unlinked_upload_is_saved_under_no_record() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach_document_in(&profile.session, unlinked("receipt.png", PNG)).unwrap();
    assert_eq!(view_document_in(&profile.session, id).unwrap(), PNG);
    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert_eq!(profile.blob_files().len(), 1);
}

#[test]
fn inv_d7_an_unlinked_re_upload_is_refused_and_keeps_the_stored_file() {
    let profile = open_profile();
    let first = attach_document_in(&profile.session, unlinked("receipt.png", PNG)).unwrap();

    let refused =
        attach_document_in(&profile.session, unlinked("copy of receipt.png", PNG)).unwrap_err();
    assert_eq!(refused.kind, ErrorKind::DocumentAlreadyStored);
    assert_eq!(refused.existing_document_id, Some(first));

    assert_eq!(profile.blob_files().len(), 1);
    assert_eq!(next_document_id(&profile), first + 1);
    assert_eq!(view_document_in(&profile.session, first).unwrap(), PNG);
}

#[test]
fn only_the_already_stored_refusal_carries_the_existing_document() {
    let profile = open_profile();
    let first = attach_document_in(&profile.session, unlinked("receipt.png", PNG)).unwrap();
    let already_stored =
        attach_document_in(&profile.session, unlinked("receipt.png", PNG)).unwrap_err();
    assert_eq!(
        serde_json::to_value(&already_stored).unwrap()["existingDocumentId"],
        json!(first)
    );

    let oversize = vec![0u8; MAX_DOCUMENT_BYTES as usize + 1];
    let too_large = attach_document_in(&profile.session, unlinked("big", &oversize)).unwrap_err();
    let too_large = serde_json::to_value(&too_large).unwrap();
    assert_eq!(too_large["kind"], json!("DocumentTooLarge"));
    assert!(too_large.get("existingDocumentId").is_none());
}

#[test]
fn a_record_upload_of_already_stored_bytes_still_succeeds() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let first = attach_document_in(&profile.session, unlinked("lease.pdf", PDF)).unwrap();
    let filed = attach(&profile, EntityKind::Tenant, tenant, PDF);
    assert_ne!(filed, first);
    assert_eq!(listed(&profile, "tenant", tenant), vec![filed]);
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
        attach_document_in(&profile.session, unlinked("notes", TEXT)).unwrap_err(),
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

struct Records {
    first_property: u64,
    flat_one: u64,
    first_lease: u64,
    renewal: u64,
    empty_property: u64,
    ana: u64,
    deed: u64,
    manual: u64,
    signed_lease: u64,
    other_lease: u64,
    id_scan: u64,
    receipt: u64,
}

fn property_on(session: &Session, street: &str) -> u64 {
    add_property_in(
        session,
        AddressInput {
            street: street.into(),
            house_number: Some("4".into()),
            city: "Haifa".into(),
            country: "IL".into(),
            ..AddressInput::default()
        },
    )
    .unwrap()
}

fn unit_in(session: &Session, property: u64, label: &str) -> u64 {
    add_unit_in(
        session,
        property,
        label,
        UnitSpecsInput {
            beds: None,
            baths: None,
            area_sqm: None,
            notes: None,
        },
    )
    .unwrap()
}

fn named_tenant(session: &Session, name: &str) -> u64 {
    add_tenant_in(
        session,
        TenantDetails {
            display_name: name.into(),
            ..TenantDetails::default()
        },
    )
    .unwrap()
}

fn lease_on(session: &Session, unit_id: u64, tenant: u64, start: &str, end: &str) -> u64 {
    draft_lease_in(
        session,
        LeaseTerms {
            unit_id,
            tenant_ids: vec![tenant],
            start: start.into(),
            end: end.into(),
            rent: 450_000,
            due_day: 1,
            deposit: 0,
        },
    )
    .unwrap()
}

fn file_on(profile: &Profile, kind: EntityKind, id: u64, name: &str) -> u64 {
    let bytes = format!("invented body of {name}");
    attach_document_in(&profile.session, upload(kind, id, name, bytes.as_bytes())).unwrap()
}

/// Two properties with units and leases, a third with no units, two tenants, and one document
/// on each kind of record plus one Unlinked.
fn filed_records(profile: &Profile) -> Records {
    let session = &profile.session;
    let ana = named_tenant(session, "Ana Invented");
    let ben = named_tenant(session, "Ben Invented");
    let first_property = property_on(session, "Alder Invented Rd");
    let flat_one = unit_in(session, first_property, "Flat 1");
    let first_lease = lease_on(session, flat_one, ana, "2026-06-01", "2027-05-31");
    let renewal = lease_on(session, flat_one, ana, "2027-06-01", "2028-05-31");
    unit_in(session, first_property, "Flat 2");
    let second_property = property_on(session, "Birch Invented Rd");
    let flat_a = unit_in(session, second_property, "Flat A");
    let ben_lease = lease_on(session, flat_a, ben, "2026-07-01", "2027-06-30");
    let empty_property = property_on(session, "Cedar Invented Rd");

    Records {
        first_property,
        flat_one,
        first_lease,
        renewal,
        empty_property,
        ana,
        deed: file_on(profile, EntityKind::Property, first_property, "deed.pdf"),
        manual: file_on(profile, EntityKind::Unit, flat_one, "Boiler-Manual.pdf"),
        signed_lease: file_on(profile, EntityKind::Lease, first_lease, "lease-signed.pdf"),
        other_lease: file_on(profile, EntityKind::Lease, ben_lease, "LEASE-ben.pdf"),
        id_scan: file_on(profile, EntityKind::Tenant, ana, "id scan.png"),
        receipt: attach_document_in(session, unlinked("receipt.png", b"invented receipt")).unwrap(),
    }
}

fn browse(
    profile: &Profile,
    search: Option<&str>,
    unlinked_only: bool,
    record: Option<(&str, i64)>,
) -> Result<BrowseDocumentsDto, CommandError> {
    browse_documents_in(
        &profile.session,
        search.map(str::to_owned),
        unlinked_only,
        record.map(|(kind, _)| kind.to_owned()),
        record.map(|(_, id)| id),
    )
}

fn ids_of(browse: &BrowseDocumentsDto) -> Vec<u64> {
    let mut ids: Vec<u64> = browse
        .documents
        .iter()
        .map(|document| document.id)
        .collect();
    ids.sort_unstable();
    ids
}

fn sorted(mut ids: Vec<u64>) -> Vec<u64> {
    ids.sort_unstable();
    ids
}

fn on(kind: &str, id: u64) -> Option<(&str, i64)> {
    Some((kind, i64::try_from(id).unwrap()))
}

#[test]
fn inv_d8_browsing_a_property_lists_its_units_and_leases_documents() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, None, false, on("property", r.first_property)).unwrap();

    assert_eq!(
        ids_of(&found),
        sorted(vec![r.deed, r.manual, r.signed_lease])
    );
}

#[test]
fn inv_d9_browsing_a_unit_lists_its_leases_documents_but_not_its_property() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, None, false, on("unit", r.flat_one)).unwrap();

    assert_eq!(ids_of(&found), sorted(vec![r.manual, r.signed_lease]));
}

#[test]
fn inv_d9_browsing_a_tenant_lists_only_documents_filed_on_the_tenant() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, None, false, on("tenant", r.ana)).unwrap();

    assert_eq!(ids_of(&found), vec![r.id_scan]);
}

#[test]
fn the_search_matches_file_names_ignoring_case() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, Some("lease"), false, None).unwrap();
    assert_eq!(ids_of(&found), sorted(vec![r.signed_lease, r.other_lease]));

    let within = browse(
        &profile,
        Some("MANUAL"),
        false,
        on("property", r.first_property),
    )
    .unwrap();
    assert_eq!(ids_of(&within), vec![r.manual]);
}

#[test]
fn unlinked_only_lists_documents_on_no_record() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, None, true, None).unwrap();

    assert_eq!(ids_of(&found), vec![r.receipt]);
    assert_eq!(found.unlinked_count, 1);
    assert_eq!(found.total_count, 6);
}

#[test]
fn inv_d10_every_count_is_what_choosing_that_record_lists() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let all = browse(&profile, Some("nothing matches this"), false, None).unwrap();
    assert!(all.documents.is_empty());
    assert_eq!(
        all.total_count,
        browse(&profile, None, false, None).unwrap().documents.len()
    );
    assert_eq!(
        all.unlinked_count,
        browse(&profile, None, true, None).unwrap().documents.len()
    );
    for row in &all.records {
        let chosen = browse(&profile, None, false, on(row.kind, row.id)).unwrap();
        assert_eq!(row.count, chosen.documents.len(), "{} {}", row.kind, row.id);
    }

    let count = |kind: &str, id: u64| {
        all.records
            .iter()
            .find(|row| row.kind == kind && row.id == id)
            .unwrap()
            .count
    };
    assert_eq!(count("property", r.first_property), 3);
    assert_eq!(count("unit", r.flat_one), 2);
    assert_eq!(count("lease", r.renewal), 0);
    assert_eq!(count("property", r.empty_property), 0);
}

#[test]
fn records_nest_units_under_properties_and_leases_under_units_then_tenants() {
    let profile = open_profile();
    filed_records(&profile);

    let found = browse(&profile, None, false, None).unwrap();
    let shape: Vec<(&str, u8, &str)> = found
        .records
        .iter()
        .map(|row| (row.kind, row.depth, row.label.as_str()))
        .collect();

    assert_eq!(
        shape,
        [
            ("property", 0, "Alder Invented Rd 4, Haifa"),
            ("unit", 1, "Flat 1"),
            ("lease", 2, "Flat 1 — Ana Invented — from 2026-06-01"),
            ("lease", 2, "Flat 1 — Ana Invented — from 2027-06-01"),
            ("unit", 1, "Flat 2"),
            ("property", 0, "Birch Invented Rd 4, Haifa"),
            ("unit", 1, "Flat A"),
            ("lease", 2, "Flat A — Ben Invented — from 2026-07-01"),
            ("property", 0, "Cedar Invented Rd 4, Haifa"),
            ("tenant", 0, "Ana Invented"),
            ("tenant", 0, "Ben Invented"),
        ]
    );
}

#[test]
fn a_record_filter_that_cannot_be_followed_is_refused_as_validation() {
    let profile = open_profile();
    let r = filed_records(&profile);
    let id = i64::try_from(r.first_property).unwrap();
    let refused = |result| kind(result);

    assert_eq!(
        refused(browse(&profile, None, true, Some(("property", id)))),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(browse_documents_in(
            &profile.session,
            None,
            false,
            Some("property".into()),
            None
        )),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(browse_documents_in(
            &profile.session,
            None,
            false,
            None,
            Some(id)
        )),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(browse(&profile, None, false, Some(("vendor", id)))),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(browse(&profile, None, false, Some(("property", -1)))),
        ErrorKind::Validation
    );
}

#[test]
fn a_record_that_is_not_on_file_lists_nothing() {
    let profile = open_profile();
    filed_records(&profile);

    for kind in ["property", "unit", "lease", "tenant"] {
        let found = browse(&profile, None, false, Some((kind, 999))).unwrap();
        assert!(found.documents.is_empty(), "{kind}");
        assert!(!found.records.iter().any(|row| row.id == 999));
    }
}

#[test]
fn the_browse_result_has_the_keys_the_ui_reads() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found =
        serde_json::to_value(browse(&profile, None, false, on("lease", r.first_lease)).unwrap())
            .unwrap();
    let keys = |value: &serde_json::Value| {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        keys
    };

    assert_eq!(
        keys(&found),
        ["documents", "records", "totalCount", "unlinkedCount"]
    );
    assert_eq!(
        keys(&found["records"][0]),
        ["count", "depth", "id", "kind", "label"]
    );
    assert_eq!(
        keys(&found["documents"][0]),
        ["addedAt", "id", "originalName", "size", "viewableMime"]
    );
    assert_eq!(found["documents"][0]["id"], json!(r.signed_lease));
    let kinds: Vec<&str> = found["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["kind"].as_str().unwrap())
        .collect();
    assert!(kinds
        .iter()
        .all(|kind| ["property", "unit", "lease", "tenant"].contains(kind)));
    assert!(kinds.contains(&"lease") && kinds.contains(&"tenant"));
}
