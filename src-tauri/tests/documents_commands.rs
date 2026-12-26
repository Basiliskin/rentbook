use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rentbook_app_lib::commands::documents::{
    attach_document_in, browse_documents_in, bulk_link_documents_in, delete_document_in,
    delete_documents_in, link_document_in, list_documents_in, read_upload, rename_document_in,
    set_document_note_in, unlink_document_in, view_document_in, AttachedDocumentDto,
    BrowseDocumentsDto, BrowseFilterInput, DocumentDto, LinkChangeInput, RecordInput, RecordRowDto,
    Upload,
};
use rentbook_app_lib::commands::expenses::{
    list_expense_categories_in, record_expense_in, ExpenseInput,
};
use rentbook_app_lib::commands::leases::{
    discard_lease_in, draft_lease_in, sign_lease_in, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::commands::vendors::{
    add_vendor_in, edit_vendor_in, set_vendor_hidden_in, VendorInput,
};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::application::{AppError, UnitOfWorkTransaction};
use rentbook_core::documents::domain::{DocumentLink, EntityKind, MAX_DOCUMENT_BYTES};
use rentbook_core::expenses::application::{add_vendor, record_expense};
use rentbook_core::expenses::domain::{ExpenseDetails, SeededCategoryKey, VendorDetails};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::properties::application::RepositoryUnitLookup;
use rentbook_core::shared::{Currency, DocumentId, FixedClock, Money, PropertyId};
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
    session_dated(dir, Month::May, 10)
}

fn session_dated(dir: &Path, month: Month, day: u8) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(
        Date::from_calendar_date(2026, month, day).unwrap(),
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
            notice_days: None,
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
    attach_document_in(&profile.session, upload(kind, id, "scan", bytes))
        .unwrap()
        .document_id
}

fn attach_named(
    session: &Session,
    kind: EntityKind,
    id: u64,
    name: &str,
    bytes: &[u8],
) -> AttachedDocumentDto {
    attach_document_in(session, upload(kind, id, name, bytes)).unwrap()
}

fn attached(document_id: u64, original_name: &str, outcome: &'static str) -> AttachedDocumentDto {
    AttachedDocumentDto {
        document_id,
        original_name: original_name.into(),
        outcome,
    }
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

fn also_file_under(profile: &Profile, document: u64, kind: EntityKind, entity_id: u64) {
    profile
        .session
        .with_store(|store, _| {
            store
                .run(
                    |tx| {
                        let documents = tx.documents().0;
                        let mut document = documents.get(DocumentId::from_raw(document))?.unwrap();
                        document.link_to(DocumentLink { kind, entity_id });
                        documents.save(&document)?;
                        Ok(((), Vec::<()>::new()))
                    },
                    &[],
                )
                .map_err(CommandError::from)
        })
        .unwrap();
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
        &upload_headers("boiler", 1, "invoice.pdf", PDF.len()),
        &InvokeBody::Raw(PDF.to_vec()),
    );
    assert_eq!(kind(refused), ErrorKind::Validation);
    assert_eq!(
        kind(list_documents_in(&profile.session, "boiler", 1)),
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
    .unwrap()
    .document_id;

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
        [
            "addedAt",
            "fileType",
            "id",
            "links",
            "note",
            "originalName",
            "size",
            "viewableMime"
        ]
    );
    assert_eq!(rows[0]["note"], json!(null));
    assert_eq!(
        rows[0]["links"],
        json!([{ "kind": "tenant", "id": tenant, "label": "Invented Tenant" }])
    );
    assert_eq!(rows[0]["viewableMime"], json!(null));
    assert_eq!(rows[1]["viewableMime"], json!("application/pdf"));
    assert_eq!(rows[0]["fileType"], json!("other"));
    assert_eq!(rows[1]["fileType"], json!("pdf"));
}

#[test]
fn inv_s19_the_same_file_attached_twice_is_stored_once() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let first = attach(&profile, EntityKind::Tenant, tenant, PNG);
    let second = attach(&profile, EntityKind::Property, property, PNG);
    assert_eq!(first, second);
    assert_eq!(listed(&profile, "tenant", tenant), vec![first]);
    assert_eq!(listed(&profile, "property", property), vec![first]);
    assert_eq!(
        ids_of(&browse(&profile, every_file()).unwrap()),
        vec![first]
    );
    assert_eq!(profile.blob_files().len(), 1);
}

#[test]
fn inv_d13_a_linked_upload_keeps_the_stored_id_name_and_date() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let saved = attach_named(
        &profile.session,
        EntityKind::Tenant,
        tenant,
        "scan.pdf",
        PDF,
    );
    assert_eq!(saved, attached(saved.document_id, "scan.pdf", "saved"));
    let before = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    let next_id = next_document_id(&profile);
    profile.session.lock().unwrap();

    let weeks_later = session_dated(profile.dir.path(), Month::June, 20);
    weeks_later.unlock_with_password(PASSWORD).unwrap();
    let linked = attach_named(
        &weeks_later,
        EntityKind::Property,
        property,
        "deed copy.pdf",
        PDF,
    );
    assert_eq!(linked, attached(saved.document_id, "scan.pdf", "linked"));
    let after = list_documents_in(&weeks_later, "property", property).unwrap();
    assert_eq!(
        link_labels(&after[0]),
        [
            ("property", property, "Invented St, Haifa"),
            ("tenant", tenant, "Invented Tenant"),
        ]
    );
    assert_eq!(
        after,
        [DocumentDto {
            links: after[0].links.clone(),
            ..before[0].clone()
        }]
    );
    assert_eq!(
        list_documents_in(&weeks_later, "tenant", tenant).unwrap(),
        after
    );
    assert_eq!(profile.blob_files().len(), 1);

    weeks_later.lock().unwrap();
    profile.session.unlock_with_password(PASSWORD).unwrap();
    assert_eq!(next_document_id(&profile), next_id);
}

#[test]
fn inv_d12_uploading_to_the_same_record_again_leaves_one_link() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let upload_as = |name| attach_named(&profile.session, EntityKind::Tenant, tenant, name, PDF);
    let saved = upload_as("scan.pdf");

    let again = upload_as("scan (1).pdf");

    assert_eq!(
        again,
        attached(saved.document_id, "scan.pdf", "alreadyOnRecord")
    );
    assert_eq!(listed(&profile, "tenant", tenant), vec![saved.document_id]);
    unlink_document_in(&profile.session, saved.document_id, "tenant", tenant).unwrap();
    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert_eq!(link_count(&profile), 0);
}

fn link_count(profile: &Profile) -> usize {
    profile
        .session
        .with_store(|store, _| {
            store
                .run(
                    |tx| Ok((tx.documents().0.all_links()?.len(), Vec::<()>::new())),
                    &[],
                )
                .map_err(CommandError::from)
        })
        .unwrap()
}

#[test]
fn an_attach_result_has_the_keys_and_outcomes_the_ui_reads() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let results = [
        (EntityKind::Tenant, tenant, "scan.pdf"),
        (EntityKind::Property, property, "deed.pdf"),
        (EntityKind::Property, property, "deed again.pdf"),
    ]
    .map(|(kind, id, name)| {
        serde_json::to_value(attach_named(&profile.session, kind, id, name, PDF)).unwrap()
    });

    for (result, outcome) in results.iter().zip(["saved", "linked", "alreadyOnRecord"]) {
        assert_eq!(
            result,
            &json!({ "documentId": 1, "originalName": "scan.pdf", "outcome": outcome })
        );
    }
}

#[test]
fn an_unlinked_upload_is_saved_under_no_record() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach_document_in(&profile.session, unlinked("receipt.png", PNG))
        .unwrap()
        .document_id;
    assert_eq!(view_document_in(&profile.session, id).unwrap(), PNG);
    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert_eq!(profile.blob_files().len(), 1);
}

#[test]
fn inv_d7_an_unlinked_re_upload_is_refused_and_keeps_the_stored_file() {
    let profile = open_profile();
    let first = attach_document_in(&profile.session, unlinked("receipt.png", PNG))
        .unwrap()
        .document_id;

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
    let first = attach_document_in(&profile.session, unlinked("receipt.png", PNG))
        .unwrap()
        .document_id;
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
    let first = attach_document_in(&profile.session, unlinked("lease.pdf", PDF))
        .unwrap()
        .document_id;
    assert_eq!(
        ids_of(&browse(&profile, unlinked_files()).unwrap()),
        vec![first]
    );

    let filed = attach_named(&profile.session, EntityKind::Tenant, tenant, "scan", PDF);

    assert_eq!(filed, attached(first, "lease.pdf", "linked"));
    assert_eq!(listed(&profile, "tenant", tenant), vec![first]);
    assert!(browse(&profile, unlinked_files())
        .unwrap()
        .documents
        .is_empty());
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
fn inv_d2_stored_bytes_are_not_linked_to_a_record_that_is_not_on_file() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);

    let refused = attach_document_in(&profile.session, upload(EntityKind::Lease, 7, "x", PDF));

    assert_eq!(kind(refused), ErrorKind::UnknownLinkedEntity);
    assert_eq!(listed(&profile, "tenant", tenant), vec![id]);
    assert_eq!(link_count(&profile), 1);
    assert_eq!(profile.blob_files().len(), 1);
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
fn inv_d12_one_stored_document_is_linked_to_every_kind_of_record_without_a_copy() {
    let profile = open_profile();
    let r = filed_records(&profile);
    let files = profile.blob_files().len();
    let document = attach_document_in(&profile.session, unlinked("insurance.pdf", PDF))
        .unwrap()
        .document_id;
    let before = browse(&profile, every_file()).unwrap();
    let records = [
        ("property", r.empty_property),
        ("unit", r.flat_one),
        ("lease", r.renewal),
        ("tenant", r.ana),
    ];

    for (position, (kind, id)) in records.into_iter().enumerate() {
        let linked = link_document_in(&profile.session, document, kind, id).unwrap();
        assert_eq!(linked.id, document);
        assert_eq!(linked.original_name, "insurance.pdf");
        for (kind, id) in &records[..=position] {
            assert!(listed(&profile, kind, *id).contains(&document), "{kind}");
        }
    }

    let after = browse(&profile, every_file()).unwrap();
    assert_eq!(after.total_count, before.total_count);
    assert_eq!(after.unlinked_count, before.unlinked_count - 1);
    assert_eq!(profile.blob_files().len(), files + 1);
}

#[test]
fn inv_d12_linking_the_same_record_twice_leaves_one_link() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);

    let first = link_document_in(&profile.session, id, "property", property).unwrap();
    let again = link_document_in(&profile.session, id, "property", property).unwrap();

    assert_eq!(again, first);
    assert_eq!(listed(&profile, "property", property), vec![id]);
    assert_eq!(listed(&profile, "tenant", tenant), vec![id]);
    assert_eq!(link_count(&profile), 2);
    assert_eq!(profile.blob_files().len(), 1);
}

#[test]
fn inv_d2_a_refused_link_changes_nothing() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let link = |document, kind, id| link_document_in(&profile.session, document, kind, id);

    for (record, missing) in [
        ("property", 404),
        ("unit", property),
        ("lease", 404),
        ("tenant", 404),
    ] {
        assert_eq!(
            kind(link(id, record, missing)),
            ErrorKind::UnknownLinkedEntity,
            "{record}"
        );
    }
    assert_eq!(
        kind(link(id + 1, "property", property)),
        ErrorKind::DocumentNotFound
    );
    assert_eq!(kind(link(id, "boiler", property)), ErrorKind::Validation);

    assert_eq!(listed(&profile, "tenant", tenant), vec![id]);
    assert_eq!(link_count(&profile), 1);
}

#[test]
fn inv_d11_unlinking_leaves_the_document_its_other_link_and_its_file() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    assert_eq!(tenant, property);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);
    also_file_under(&profile, id, EntityKind::Property, property);

    let unlinked = unlink_document_in(&profile.session, id, "tenant", tenant).unwrap();

    assert_eq!(unlinked.id, id);
    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert_eq!(listed(&profile, "property", property), vec![id]);
    assert_eq!(profile.blob_files().len(), 1);
    assert_eq!(view_document_in(&profile.session, id).unwrap(), PDF);
}

#[test]
fn inv_d11_unlinking_the_last_record_leaves_an_unlinked_document() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);

    unlink_document_in(&profile.session, id, "tenant", tenant).unwrap();

    let unlinked = browse(&profile, unlinked_files()).unwrap();
    assert_eq!(ids_of(&unlinked), vec![id]);
    assert_eq!(profile.blob_files().len(), 1);
    assert_eq!(view_document_in(&profile.session, id).unwrap(), PDF);
}

#[test]
fn unlinking_again_or_from_a_record_not_on_file_changes_nothing() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);
    also_file_under(&profile, id, EntityKind::Property, property);

    let first = unlink_document_in(&profile.session, id, "tenant", tenant).unwrap();
    let again = unlink_document_in(&profile.session, id, "tenant", tenant).unwrap();
    assert_eq!(again, first);
    unlink_document_in(&profile.session, id, "lease", 404).unwrap();

    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert_eq!(listed(&profile, "property", property), vec![id]);
}

#[test]
fn a_link_to_a_record_no_longer_on_file_can_still_be_removed() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);
    also_file_under(&profile, id, EntityKind::Lease, 404);

    unlink_document_in(&profile.session, id, "lease", 404).unwrap();

    assert!(listed(&profile, "lease", 404).is_empty());
    assert_eq!(listed(&profile, "tenant", tenant), vec![id]);
}

#[test]
fn unlinking_an_unknown_document_or_kind_of_record_is_refused() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);
    assert_eq!(
        kind(unlink_document_in(
            &profile.session,
            id + 1,
            "tenant",
            tenant
        )),
        ErrorKind::DocumentNotFound
    );
    assert_eq!(
        kind(unlink_document_in(&profile.session, id, "boiler", tenant)),
        ErrorKind::Validation
    );
    assert_eq!(listed(&profile, "tenant", tenant), vec![id]);
}

#[test]
fn inv_d4_a_shared_file_stays_until_its_last_document_is_deleted() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let first = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let second = attach(&profile, EntityKind::Property, property, PDF);
    assert_eq!(second, first);

    unlink_document_in(&profile.session, first, "tenant", tenant).unwrap();
    assert_eq!(profile.blob_files().len(), 1);
    assert_eq!(view_document_in(&profile.session, first).unwrap(), PDF);

    delete_document_in(&profile.session, first).unwrap();
    assert!(listed(&profile, "property", property).is_empty());
    assert!(profile.blob_files().is_empty());
}

#[test]
fn inv_d5_discarding_a_draft_lease_keeps_its_documents_unlinked_and_readable() {
    let profile = open_profile();
    let lease = draft_lease(&profile.session);
    let contract = attach(&profile, EntityKind::Lease, lease, PDF);

    discard_lease_in(&profile.session, lease).unwrap();

    assert!(listed(&profile, "lease", lease).is_empty());
    let unlinked = browse(&profile, unlinked_files()).unwrap();
    assert_eq!(ids_of(&unlinked), vec![contract]);
    assert_eq!(profile.blob_files().len(), 1);
    assert_eq!(view_document_in(&profile.session, contract).unwrap(), PDF);
}

#[test]
fn inv_d5_a_later_lease_reusing_the_id_starts_without_documents() {
    let profile = open_profile();
    let lease = draft_lease(&profile.session);
    let contract = attach(&profile, EntityKind::Lease, lease, PDF);
    let photo = attach(&profile, EntityKind::Lease, lease, PNG);

    discard_lease_in(&profile.session, lease).unwrap();
    let next = draft_lease(&profile.session);

    assert_eq!(next, lease);
    assert!(listed(&profile, "lease", next).is_empty());
    let unlinked = browse(&profile, unlinked_files()).unwrap();
    assert_eq!(ids_of(&unlinked), sorted(vec![contract, photo]));
    assert_eq!(view_document_in(&profile.session, contract).unwrap(), PDF);
    assert_eq!(view_document_in(&profile.session, photo).unwrap(), PNG);
}

#[test]
fn inv_d5_a_refused_discard_leaves_the_documents_on_the_lease() {
    let profile = open_profile();
    let lease = draft_lease(&profile.session);
    let contract = attach(&profile, EntityKind::Lease, lease, PDF);
    sign_lease_in(&profile.session, lease).unwrap();

    let refused = discard_lease_in(&profile.session, lease);

    assert_eq!(kind(refused), ErrorKind::InvalidTransition);
    assert_eq!(listed(&profile, "lease", lease), vec![contract]);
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
        link_document_in(&profile.session, 90, "tenant", tenant).unwrap_err(),
        link_document_in(&profile.session, text_id, "unit", 40).unwrap_err(),
        link_document_in(&profile.session, text_id, "boiler", tenant).unwrap_err(),
        unlink_document_in(&profile.session, 90, "tenant", tenant).unwrap_err(),
        unlink_document_in(&profile.session, text_id, "boiler", tenant).unwrap_err(),
        rename_document_in(&profile.session, text_id, " ").unwrap_err(),
        rename_document_in(&profile.session, text_id, &"n".repeat(256)).unwrap_err(),
        set_document_note_in(&profile.session, text_id, Some(&"n".repeat(2001))).unwrap_err(),
        rename_document_in(&profile.session, 90, "x").unwrap_err(),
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

    assert_eq!(
        kind(link_document_in(&profile.session, 1, "tenant", tenant)),
        ErrorKind::Locked
    );
    assert_eq!(
        kind(unlink_document_in(&profile.session, 1, "tenant", tenant)),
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
    second_property: u64,
    empty_property: u64,
    ana: u64,
    deed: u64,
    manual: u64,
    signed_lease: u64,
    other_lease: u64,
    id_scan: u64,
    receipt: u64,
    flat_a: u64,
    repair: u64,
    bank_fees: u64,
    plumber: u64,
    cleaner: u64,
    repair_receipt: u64,
    fees_receipt: u64,
    plumber_quote: u64,
    cleaner_invoice: u64,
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
            notice_days: None,
        },
    )
    .unwrap()
}

fn vendor_named(session: &Session, name: &str) -> u64 {
    add_vendor_in(
        session,
        VendorInput {
            name: name.into(),
            ..VendorInput::default()
        },
    )
    .unwrap()
}

fn expense_paid(
    session: &Session,
    category: &str,
    property_id: Option<u64>,
    unit_id: Option<u64>,
    paid_on: &str,
    vendor_id: Option<u64>,
) -> u64 {
    let category_id = list_expense_categories_in(session)
        .unwrap()
        .into_iter()
        .find(|row| row.name == category)
        .unwrap()
        .id;
    record_expense_in(
        session,
        ExpenseInput {
            category_id,
            property_id,
            unit_id,
            amount_minor: 38_000,
            paid_on: paid_on.into(),
            note: None,
            vendor_id,
        },
    )
    .unwrap()
}

fn file_on(profile: &Profile, kind: EntityKind, id: u64, name: &str) -> u64 {
    let bytes = format!("invented body of {name}");
    attach_document_in(&profile.session, upload(kind, id, name, bytes.as_bytes()))
        .unwrap()
        .document_id
}

/// Two properties with units and leases, a third with no units, two tenants, an Expense on a
/// unit naming a vendor, a General Expense naming a vendor that is then hidden, and one document
/// on each record plus one Unlinked.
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
    let plumber = vendor_named(session, "Invented Plumbing");
    let cleaner = vendor_named(session, "Invented Cleaning");
    let repair = expense_paid(
        session,
        "Repair",
        Some(second_property),
        Some(flat_a),
        "2026-05-04",
        Some(plumber),
    );
    let bank_fees = expense_paid(
        session,
        "Bank fees",
        None,
        None,
        "2026-02-01",
        Some(cleaner),
    );
    set_vendor_hidden_in(session, cleaner, true).unwrap();

    Records {
        first_property,
        flat_one,
        first_lease,
        renewal,
        second_property,
        empty_property,
        ana,
        deed: file_on(profile, EntityKind::Property, first_property, "deed.pdf"),
        manual: file_on(profile, EntityKind::Unit, flat_one, "Boiler-Manual.pdf"),
        signed_lease: file_on(profile, EntityKind::Lease, first_lease, "lease-signed.pdf"),
        other_lease: file_on(profile, EntityKind::Lease, ben_lease, "LEASE-ben.pdf"),
        id_scan: file_on(profile, EntityKind::Tenant, ana, "id scan.png"),
        receipt: attach_document_in(session, unlinked("receipt.png", b"invented receipt"))
            .unwrap()
            .document_id,
        flat_a,
        repair,
        bank_fees,
        plumber,
        cleaner,
        repair_receipt: file_on(profile, EntityKind::Expense, repair, "repair-receipt.pdf"),
        fees_receipt: file_on(profile, EntityKind::Expense, bank_fees, "fees-receipt.pdf"),
        plumber_quote: file_on(profile, EntityKind::Vendor, plumber, "plumber-quote.pdf"),
        cleaner_invoice: file_on(profile, EntityKind::Vendor, cleaner, "cleaner-invoice.pdf"),
    }
}

fn browse(
    profile: &Profile,
    filter: BrowseFilterInput,
) -> Result<BrowseDocumentsDto, CommandError> {
    browse_documents_in(&profile.session, filter)
}

fn every_file() -> BrowseFilterInput {
    BrowseFilterInput {
        search: None,
        linked_state: "all".to_owned(),
        records: Vec::new(),
        file_types: Vec::new(),
    }
}

fn unlinked_files() -> BrowseFilterInput {
    BrowseFilterInput {
        linked_state: "unlinked".to_owned(),
        ..every_file()
    }
}

fn searching(text: &str) -> BrowseFilterInput {
    BrowseFilterInput {
        search: Some(text.to_owned()),
        ..every_file()
    }
}

fn record(kind: &str, id: u64) -> RecordInput {
    RecordInput {
        kind: kind.to_owned(),
        id: i64::try_from(id).unwrap(),
    }
}

fn ticking(records: Vec<RecordInput>) -> BrowseFilterInput {
    BrowseFilterInput {
        records,
        ..every_file()
    }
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

fn on(kind: &str, id: u64) -> BrowseFilterInput {
    ticking(vec![record(kind, id)])
}

#[test]
fn inv_d8_browsing_a_property_lists_its_units_and_leases_documents() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, on("property", r.first_property)).unwrap();

    assert_eq!(
        ids_of(&found),
        sorted(vec![r.deed, r.manual, r.signed_lease])
    );
}

#[test]
fn inv_d9_browsing_a_unit_lists_its_leases_documents_but_not_its_property() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, on("unit", r.flat_one)).unwrap();

    assert_eq!(ids_of(&found), sorted(vec![r.manual, r.signed_lease]));
}

#[test]
fn inv_d9_browsing_a_tenant_lists_only_documents_filed_on_the_tenant() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, on("tenant", r.ana)).unwrap();

    assert_eq!(ids_of(&found), vec![r.id_scan]);
}

#[test]
fn the_search_matches_file_names_ignoring_case() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, searching("lease")).unwrap();
    assert_eq!(ids_of(&found), sorted(vec![r.signed_lease, r.other_lease]));

    let within = browse(
        &profile,
        BrowseFilterInput {
            search: Some("MANUAL".to_owned()),
            ..on("property", r.first_property)
        },
    )
    .unwrap();
    assert_eq!(ids_of(&within), vec![r.manual]);
}

#[test]
fn unlinked_only_lists_documents_on_no_record() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, unlinked_files()).unwrap();

    assert_eq!(ids_of(&found), vec![r.receipt]);
    assert_eq!(found.unlinked_count, 1);
    assert_eq!(found.total_count, 10);
}

#[test]
fn inv_d10_every_count_is_what_choosing_that_record_lists() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let all = browse(&profile, searching("nothing matches this")).unwrap();
    assert!(all.documents.is_empty());
    assert_eq!(
        all.total_count,
        browse(&profile, every_file()).unwrap().documents.len()
    );
    assert_eq!(
        all.unlinked_count,
        browse(&profile, unlinked_files()).unwrap().documents.len()
    );
    for row in &all.records {
        let chosen = browse(&profile, on(row.kind, row.id)).unwrap();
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
    assert_eq!(count("property", r.second_property), 2);
    assert_eq!(count("unit", r.flat_a), 2);
    assert_eq!(count("expense", r.repair), 1);
    assert_eq!(count("expense", r.bank_fees), 1);
    assert_eq!(count("vendor", r.plumber), 2);
    assert_eq!(count("vendor", r.cleaner), 2);
}

#[test]
fn records_nest_units_under_properties_and_leases_under_units_then_tenants_expenses_and_vendors() {
    let profile = open_profile();
    filed_records(&profile);

    let found = browse(&profile, every_file()).unwrap();
    let shape: Vec<(&str, u8, &str, Option<&str>)> = found
        .records
        .iter()
        .map(|row| {
            (
                row.kind,
                row.depth,
                row.label.as_str(),
                row.parent_label.as_deref(),
            )
        })
        .collect();

    let alder = Some("Alder Invented Rd 4, Haifa");
    assert_eq!(
        shape,
        [
            ("property", 0, "Alder Invented Rd 4, Haifa", None),
            ("unit", 1, "Flat 1", alder),
            (
                "lease",
                2,
                "Flat 1 — Ana Invented — from 2026-06-01",
                Some("Flat 1")
            ),
            (
                "lease",
                2,
                "Flat 1 — Ana Invented — from 2027-06-01",
                Some("Flat 1")
            ),
            ("unit", 1, "Flat 2", alder),
            ("property", 0, "Birch Invented Rd 4, Haifa", None),
            ("unit", 1, "Flat A", Some("Birch Invented Rd 4, Haifa")),
            (
                "lease",
                2,
                "Flat A — Ben Invented — from 2026-07-01",
                Some("Flat A")
            ),
            ("property", 0, "Cedar Invented Rd 4, Haifa", None),
            ("tenant", 0, "Ana Invented", None),
            ("tenant", 0, "Ben Invented", None),
            (
                "expense",
                0,
                "Repair — 2026-05-04 — 380.00 ILS",
                Some("Birch Invented Rd 4, Haifa")
            ),
            (
                "expense",
                0,
                "Bank fees — 2026-02-01 — 380.00 ILS",
                Some("General")
            ),
            ("vendor", 0, "Invented Plumbing", None),
            ("vendor", 0, "Invented Cleaning", None),
        ]
    );
}

#[test]
fn a_record_filter_that_cannot_be_followed_is_refused_as_validation() {
    let profile = open_profile();
    let r = filed_records(&profile);
    let refused = |filter| kind(browse(&profile, filter));

    assert_eq!(
        refused(on("boiler", r.first_property)),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(ticking(vec![RecordInput {
            kind: "property".to_owned(),
            id: -1,
        }])),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(BrowseFilterInput {
            linked_state: "some".to_owned(),
            ..every_file()
        }),
        ErrorKind::Validation
    );
    assert_eq!(
        refused(BrowseFilterInput {
            file_types: vec!["video".to_owned()],
            ..every_file()
        }),
        ErrorKind::Validation
    );
}

#[test]
fn the_filter_arrives_as_one_camel_case_object() {
    let filter: BrowseFilterInput = serde_json::from_value(json!({
        "search": null,
        "linkedState": "linked",
        "records": [{ "kind": "unit", "id": 3 }],
        "fileTypes": ["pdf", "image"],
    }))
    .unwrap();

    assert_eq!(
        filter,
        BrowseFilterInput {
            linked_state: "linked".to_owned(),
            records: vec![record("unit", 3)],
            file_types: vec!["pdf".to_owned(), "image".to_owned()],
            ..every_file()
        }
    );
}

#[test]
fn inv_d14_records_of_one_kind_widen_the_list_and_different_kinds_narrow_it() {
    let profile = open_profile();
    let r = filed_records(&profile);
    link_document_in(&profile.session, r.manual, "tenant", r.ana).unwrap();

    let both_properties = browse(
        &profile,
        ticking(vec![
            record("property", r.first_property),
            record("property", r.second_property),
        ]),
    )
    .unwrap();
    assert_eq!(
        ids_of(&both_properties),
        sorted(vec![
            r.deed,
            r.manual,
            r.signed_lease,
            r.other_lease,
            r.repair_receipt
        ])
    );

    let property_and_tenant = browse(
        &profile,
        ticking(vec![
            record("property", r.first_property),
            record("tenant", r.ana),
        ]),
    )
    .unwrap();
    assert_eq!(ids_of(&property_and_tenant), vec![r.manual]);

    let unit_and_lease = browse(
        &profile,
        ticking(vec![
            record("unit", r.flat_one),
            record("lease", r.first_lease),
        ]),
    )
    .unwrap();
    assert_eq!(ids_of(&unit_and_lease), vec![r.signed_lease]);
}

#[test]
fn inv_d15_the_type_filter_lists_only_ticked_types_and_counts_every_type() {
    let profile = open_profile();
    let r = filed_records(&profile);
    let photo = attach_document_in(&profile.session, unlinked("meter.png", PNG))
        .unwrap()
        .document_id;
    let scan = attach_document_in(
        &profile.session,
        upload(EntityKind::Property, r.first_property, "survey.pdf", PDF),
    )
    .unwrap()
    .document_id;
    let of_types = |types: &[&str]| BrowseFilterInput {
        file_types: types.iter().map(|text| (*text).to_owned()).collect(),
        ..every_file()
    };

    let images = browse(&profile, of_types(&["image"])).unwrap();
    assert_eq!(ids_of(&images), vec![photo]);
    let images_and_pdfs = browse(&profile, of_types(&["image", "pdf"])).unwrap();
    assert_eq!(ids_of(&images_and_pdfs), sorted(vec![photo, scan]));
    let others = browse(&profile, of_types(&["other"])).unwrap();
    assert_eq!(
        ids_of(&others),
        sorted(vec![
            r.deed,
            r.manual,
            r.signed_lease,
            r.other_lease,
            r.id_scan,
            r.receipt,
            r.repair_receipt,
            r.fees_receipt,
            r.plumber_quote,
            r.cleaner_invoice
        ])
    );

    for result in [&images, &images_and_pdfs, &others] {
        assert_eq!(result.type_counts.image, 1);
        assert_eq!(result.type_counts.pdf, 1);
        assert_eq!(result.type_counts.other, 10);
    }
    let type_of = |id: u64| {
        images_and_pdfs
            .documents
            .iter()
            .chain(&others.documents)
            .find(|document| document.id == id)
            .unwrap()
            .file_type
    };
    assert_eq!(type_of(photo), "image");
    assert_eq!(type_of(scan), "pdf");
    assert_eq!(type_of(r.deed), "other");
}

#[test]
fn inv_d16_linked_only_lists_filed_documents_and_unlinked_refuses_a_record() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let linked = browse(
        &profile,
        BrowseFilterInput {
            linked_state: "linked".to_owned(),
            ..every_file()
        },
    )
    .unwrap();
    assert_eq!(
        ids_of(&linked),
        sorted(vec![
            r.deed,
            r.manual,
            r.signed_lease,
            r.other_lease,
            r.id_scan,
            r.repair_receipt,
            r.fees_receipt,
            r.plumber_quote,
            r.cleaner_invoice
        ])
    );

    let refusal = browse(
        &profile,
        BrowseFilterInput {
            records: vec![record("property", r.first_property)],
            ..unlinked_files()
        },
    )
    .unwrap_err();
    assert_eq!(refusal.kind, ErrorKind::Validation);
    assert_eq!(
        refusal.message,
        "choose either unlinked files or a record, not both"
    );
}

#[test]
fn a_record_that_is_not_on_file_lists_nothing() {
    let profile = open_profile();
    filed_records(&profile);

    for kind in ["property", "unit", "lease", "tenant", "expense", "vendor"] {
        let found = browse(&profile, on(kind, 999)).unwrap();
        assert!(found.documents.is_empty(), "{kind}");
        assert!(!found.records.iter().any(|row| row.id == 999));
    }
}

#[test]
fn the_browse_result_has_the_keys_the_ui_reads() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found =
        serde_json::to_value(browse(&profile, on("lease", r.first_lease)).unwrap()).unwrap();
    let keys = |value: &serde_json::Value| {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        keys
    };

    assert_eq!(
        keys(&found),
        [
            "documents",
            "evidenceIds",
            "records",
            "totalCount",
            "typeCounts",
            "unlinkedCount"
        ]
    );
    assert_eq!(keys(&found["typeCounts"]), ["image", "other", "pdf"]);
    assert_eq!(
        keys(&found["records"][0]),
        [
            "count",
            "depth",
            "hidden",
            "id",
            "kind",
            "label",
            "parentLabel"
        ]
    );
    assert_eq!(
        keys(&found["documents"][0]),
        [
            "addedAt",
            "fileType",
            "id",
            "links",
            "note",
            "originalName",
            "size",
            "viewableMime"
        ]
    );
    assert_eq!(found["documents"][0]["fileType"], json!("other"));
    assert_eq!(
        keys(&found["documents"][0]["links"][0]),
        ["id", "kind", "label"]
    );
    assert_eq!(found["documents"][0]["id"], json!(r.signed_lease));
    let kinds: Vec<&str> = found["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
        ["expense", "lease", "property", "tenant", "unit", "vendor"].into()
    );
}

fn link_labels(document: &DocumentDto) -> Vec<(&str, u64, &str)> {
    document
        .links
        .iter()
        .map(|link| (link.kind, link.id, link.label.as_str()))
        .collect()
}

#[test]
fn unit_and_lease_links_are_named_with_their_property_address() {
    let profile = open_profile();
    let session = &profile.session;
    let ana = named_tenant(session, "Ana Invented");
    let alder = unit_in(session, property_on(session, "Alder Invented Rd"), "Flat 1");
    let birch_property = property_on(session, "Birch Invented Rd");
    let birch = unit_in(session, birch_property, "Flat 1");
    let lease = lease_on(session, birch, ana, "2026-06-01", "2027-05-31");
    let id = file_on(&profile, EntityKind::Unit, alder, "keys.pdf");

    for (kind, record) in [
        ("unit", birch),
        ("tenant", ana),
        ("lease", lease),
        ("property", birch_property),
    ] {
        link_document_in(session, id, kind, record).unwrap();
    }

    let found = browse(&profile, every_file()).unwrap();
    assert_eq!(
        link_labels(&found.documents[0]),
        [
            ("property", birch_property, "Birch Invented Rd 4, Haifa"),
            ("unit", alder, "Alder Invented Rd 4, Haifa — Flat 1"),
            ("unit", birch, "Birch Invented Rd 4, Haifa — Flat 1"),
            (
                "lease",
                lease,
                "Birch Invented Rd 4, Haifa — Flat 1 — Ana Invented — from 2026-06-01"
            ),
            ("tenant", ana, "Ana Invented"),
        ]
    );
}

#[test]
fn every_command_returns_the_same_links_for_a_document() {
    let profile = open_profile();
    let r = filed_records(&profile);
    let session = &profile.session;
    let with_id = |documents: Vec<DocumentDto>| {
        documents
            .into_iter()
            .find(|document| document.id == r.id_scan)
            .unwrap()
    };

    link_document_in(session, r.id_scan, "lease", r.renewal).unwrap();
    link_document_in(session, r.id_scan, "property", r.empty_property).unwrap();
    let linked = link_document_in(session, r.id_scan, "unit", r.flat_one).unwrap();
    assert_eq!(linked.links.len(), 4);
    assert_eq!(
        with_id(list_documents_in(session, "tenant", r.ana).unwrap()),
        linked
    );
    let filtered = browse(&profile, on("property", r.empty_property)).unwrap();
    assert_eq!(with_id(filtered.documents), linked);

    let unlinked = unlink_document_in(session, r.id_scan, "tenant", r.ana).unwrap();
    assert_eq!(unlinked.links, linked.links[..3]);
    assert_eq!(
        with_id(list_documents_in(session, "unit", r.flat_one).unwrap()),
        unlinked
    );
    let all = browse(&profile, every_file()).unwrap();
    assert_eq!(with_id(all.documents), unlinked);
}

#[test]
fn a_link_to_a_missing_record_is_named_plainly_and_the_list_still_loads() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let other = attach(&profile, EntityKind::Tenant, tenant, TEXT);
    also_file_under(&profile, id, EntityKind::Property, 404);
    also_file_under(&profile, id, EntityKind::Unit, 404);
    also_file_under(&profile, id, EntityKind::Lease, 404);
    also_file_under(&profile, id, EntityKind::Tenant, 404);

    let listed = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    let found = browse(&profile, every_file()).unwrap();

    for documents in [&listed, &found.documents] {
        assert_eq!(documents.len(), 2);
        let broken = documents.iter().find(|document| document.id == id).unwrap();
        assert_eq!(
            link_labels(broken),
            [
                ("property", 404, "A property no longer on file"),
                ("unit", 404, "A unit no longer on file"),
                ("lease", 404, "A lease no longer on file"),
                ("tenant", tenant, "Invented Tenant"),
                ("tenant", 404, "A tenant no longer on file"),
            ]
        );
        assert!(documents.iter().any(|document| document.id == other));
    }
}

fn change(kind: &str, entity_id: u64, link: bool) -> LinkChangeInput {
    LinkChangeInput {
        kind: kind.to_owned(),
        entity_id,
        link,
    }
}

fn sorted_listing(profile: &Profile, kind: &str, id: u64) -> Vec<u64> {
    let mut ids = listed(profile, kind, id);
    ids.sort_unstable();
    ids
}

#[test]
fn inv_d17_bulk_linking_links_and_unlinks_every_document_at_once() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let on_tenant = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let on_property = attach(&profile, EntityKind::Property, property, PNG);
    let loose = attach_document_in(&profile.session, unlinked("notes.txt", TEXT))
        .unwrap()
        .document_id;
    let everything = [on_tenant, on_property, loose];

    bulk_link_documents_in(
        &profile.session,
        &everything,
        &[
            change("property", property, true),
            change("tenant", tenant, false),
        ],
    )
    .unwrap();
    assert_eq!(
        sorted_listing(&profile, "property", property),
        everything.to_vec()
    );
    assert!(listed(&profile, "tenant", tenant).is_empty());
    assert_eq!(link_count(&profile), 3);

    let before = browse(&profile, every_file()).unwrap().documents;
    bulk_link_documents_in(
        &profile.session,
        &everything,
        &[
            change("property", property, true),
            change("tenant", tenant, false),
        ],
    )
    .unwrap();
    assert_eq!(browse(&profile, every_file()).unwrap().documents, before);
    assert_eq!(link_count(&profile), 3);
}

#[test]
fn inv_d17_a_refused_batch_changes_no_document() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let first = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let second = attach(&profile, EntityKind::Property, property, PNG);
    let before = (
        browse(&profile, every_file()).unwrap().documents,
        listed(&profile, "tenant", tenant),
        listed(&profile, "property", property),
    );
    let bulk = |ids: &[u64], changes: &[LinkChangeInput]| {
        bulk_link_documents_in(&profile.session, ids, changes)
    };
    let link_both = [
        change("property", property, true),
        change("tenant", tenant, true),
    ];

    assert_eq!(
        kind(bulk(&[first, 404, second], &link_both)),
        ErrorKind::DocumentNotFound
    );
    assert_eq!(
        kind(bulk(&[first, second, 404], &link_both)),
        ErrorKind::DocumentNotFound
    );
    assert_eq!(
        kind(bulk(
            &[first, second],
            &[
                change("tenant", tenant, true),
                change("property", 404, true)
            ]
        )),
        ErrorKind::UnknownLinkedEntity
    );
    assert_eq!(
        kind(bulk(
            &[first, second],
            &[
                change("tenant", tenant, true),
                change("boiler", tenant, true)
            ]
        )),
        ErrorKind::Validation
    );

    assert_eq!(
        (
            browse(&profile, every_file()).unwrap().documents,
            listed(&profile, "tenant", tenant),
            listed(&profile, "property", property),
        ),
        before
    );
}

#[test]
fn inv_d18_bulk_delete_removes_the_documents_their_links_and_their_files() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let on_tenant = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let on_property = attach(&profile, EntityKind::Property, property, PNG);
    let loose = attach_document_in(&profile.session, unlinked("notes.txt", TEXT))
        .unwrap()
        .document_id;
    let kept = attach(
        &profile,
        EntityKind::Tenant,
        tenant,
        b"%PDF-1.7 invented kept body",
    );
    let files_before = profile.blob_files();

    delete_documents_in(
        &profile.session,
        &[on_tenant, on_property, on_tenant, loose],
    )
    .unwrap();

    assert_eq!(ids_of(&browse(&profile, every_file()).unwrap()), vec![kept]);
    assert_eq!(listed(&profile, "tenant", tenant), vec![kept]);
    assert!(listed(&profile, "property", property).is_empty());
    assert_eq!(link_count(&profile), 1);
    let remaining = profile.blob_files();
    assert_eq!(remaining.len(), 1);
    assert_eq!(files_before.len(), 4);
    assert!(files_before
        .iter()
        .filter(|file| !remaining.contains(file))
        .all(|file| !file.exists()));
    assert_eq!(
        view_document_in(&profile.session, kept).unwrap(),
        b"%PDF-1.7 invented kept body"
    );
    for gone in [on_tenant, on_property, loose] {
        assert_eq!(
            kind(view_document_in(&profile.session, gone)),
            ErrorKind::DocumentNotFound
        );
    }
}

#[test]
fn inv_d18_a_batch_with_an_unknown_id_deletes_nothing() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let property = property(&profile.session);
    let first = attach(&profile, EntityKind::Tenant, tenant, PDF);
    let second = attach(&profile, EntityKind::Property, property, PNG);
    let mut files = profile.blob_files();
    files.sort();
    let before = (
        browse(&profile, every_file()).unwrap().documents,
        listed(&profile, "tenant", tenant),
        listed(&profile, "property", property),
        link_count(&profile),
    );

    for ids in [[first, 404, second], [first, second, 404]] {
        assert_eq!(
            kind(delete_documents_in(&profile.session, &ids)),
            ErrorKind::DocumentNotFound,
            "{ids:?}"
        );
        assert_eq!(
            (
                browse(&profile, every_file()).unwrap().documents,
                listed(&profile, "tenant", tenant),
                listed(&profile, "property", property),
                link_count(&profile),
            ),
            before,
            "{ids:?}"
        );
        let mut after = profile.blob_files();
        after.sort();
        assert_eq!(after, files, "{ids:?}");
        assert!(files.iter().all(|file| file.exists()));
        assert_eq!(view_document_in(&profile.session, first).unwrap(), PDF);
        assert_eq!(view_document_in(&profile.session, second).unwrap(), PNG);
    }
}

#[test]
fn renaming_returns_the_stored_name_and_its_links() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);

    let renamed = rename_document_in(&profile.session, id, "  signed lease.pdf ").unwrap();
    assert_eq!(renamed.id, id);
    assert_eq!(renamed.original_name, "signed lease.pdf");
    assert_eq!(renamed.links.len(), 1);
    assert_eq!(renamed.note, None);
    let listed = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    assert_eq!(listed[0].original_name, "signed lease.pdf");
}

#[test]
fn a_note_is_set_returned_and_cleared_with_null() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach(&profile, EntityKind::Tenant, tenant, PDF);

    let noted = set_document_note_in(&profile.session, id, Some(" boiler serviced ")).unwrap();
    assert_eq!(noted.note.as_deref(), Some("boiler serviced"));
    assert_eq!(
        serde_json::to_value(&noted).unwrap()["note"],
        json!("boiler serviced")
    );

    let cleared = set_document_note_in(&profile.session, id, None).unwrap();
    assert_eq!(serde_json::to_value(&cleared).unwrap()["note"], json!(null));
    let listed = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    assert_eq!(listed[0].note, None);
}

#[test]
fn a_refused_rename_or_note_is_a_validation_error_and_changes_nothing() {
    let profile = open_profile();
    let tenant = tenant(&profile.session);
    let id = attach_named(
        &profile.session,
        EntityKind::Tenant,
        tenant,
        "deed.pdf",
        PDF,
    )
    .document_id;

    assert_eq!(
        kind(rename_document_in(&profile.session, id, "   ")),
        ErrorKind::Validation
    );
    assert_eq!(
        kind(rename_document_in(&profile.session, id, &"n".repeat(256))),
        ErrorKind::Validation
    );
    assert_eq!(
        kind(set_document_note_in(
            &profile.session,
            id,
            Some(&"n".repeat(2001))
        )),
        ErrorKind::Validation
    );
    let listed = list_documents_in(&profile.session, "tenant", tenant).unwrap();
    assert_eq!(listed[0].original_name, "deed.pdf");
    assert_eq!(listed[0].note, None);
}

#[test]
fn renaming_or_noting_an_unknown_document_is_not_found() {
    let profile = open_profile();
    assert_eq!(
        kind(rename_document_in(&profile.session, 90, "x.pdf")),
        ErrorKind::DocumentNotFound
    );
    assert_eq!(
        kind(set_document_note_in(&profile.session, 90, None)),
        ErrorKind::DocumentNotFound
    );
}

fn on_the_store<T>(
    profile: &Profile,
    command: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<T, AppError>,
) -> T {
    profile
        .session
        .with_store(|store, _| {
            store
                .run(|tx| Ok((command(tx)?, Vec::<()>::new())), &[])
                .map_err(CommandError::from)
        })
        .unwrap()
}

#[test]
fn an_expense_link_is_named_by_category_date_paid_and_amount() {
    let profile = open_profile();
    let property = property(&profile.session);
    let expense = on_the_store(&profile, |tx| {
        let ils = Currency::new("ILS").unwrap();
        let (expenses, categories, vendors, properties) = tx.expenses();
        let property_tax = categories
            .find_by_key(SeededCategoryKey::PropertyTax)?
            .expect("Property tax is seeded");
        record_expense(
            expenses,
            categories,
            vendors,
            &RepositoryUnitLookup(properties),
            ExpenseDetails {
                property_id: Some(PropertyId::from_raw(property)),
                unit_id: None,
                category: property_tax.id(),
                amount: Money::new(12_500, ils, ils).unwrap(),
                paid_on: Date::from_calendar_date(2026, Month::March, 10).unwrap(),
                note: None,
                vendor_id: None,
            },
        )
    });
    let receipt = attach(&profile, EntityKind::Expense, expense.raw(), PDF);

    let listed = list_documents_in(&profile.session, "expense", expense.raw()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, receipt);
    let label = &listed[0].links[0].label;
    assert_eq!(label, "Property tax — 2026-03-10 — 125.00 ILS");

    let browse = browse(&profile, every_file()).unwrap();
    let row = browse
        .records
        .iter()
        .find(|row| row.kind == "expense" && row.id == expense.raw())
        .unwrap();
    assert_eq!(row.label, *label);
    assert_eq!(row.parent_label.as_deref(), Some("Invented St, Haifa"));
    assert_eq!(browse.documents[0].links[0].label, *label);

    on_the_store(&profile, |tx| Ok(tx.expenses().0.remove(expense)?));
    let listed = list_documents_in(&profile.session, "expense", expense.raw()).unwrap();
    assert_eq!(listed[0].links[0].label, "An expense no longer on file");
}

#[test]
fn inv_d2_a_document_is_not_filed_under_an_expense_never_recorded() {
    let profile = open_profile();
    let refused = attach_document_in(
        &profile.session,
        upload(EntityKind::Expense, 9, "scan", PDF),
    );
    assert_eq!(kind(refused), ErrorKind::UnknownLinkedEntity);
    assert!(listed(&profile, "expense", 9).is_empty());
    assert!(profile.blob_files().is_empty());
}

#[test]
fn a_vendor_link_is_named_by_the_vendor_name() {
    let profile = open_profile();
    let vendor = on_the_store(&profile, |tx| {
        add_vendor(
            tx.expenses_and_vendors().1,
            VendorDetails {
                name: "Invented Plumbing".into(),
                ..VendorDetails::default()
            },
        )
    });
    let invoice = attach(&profile, EntityKind::Vendor, vendor.raw(), PDF);

    let listed = list_documents_in(&profile.session, "vendor", vendor.raw()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, invoice);
    assert_eq!(listed[0].links[0].kind, "vendor");
    assert_eq!(listed[0].links[0].label, "Invented Plumbing");

    let browse = browse(&profile, every_file()).unwrap();
    let row = browse
        .records
        .iter()
        .find(|row| row.kind == "vendor" && row.id == vendor.raw())
        .unwrap();
    assert_eq!(
        (row.label.as_str(), row.hidden),
        ("Invented Plumbing", false)
    );
    assert_eq!(browse.documents[0].links[0].label, "Invented Plumbing");

    on_the_store(&profile, |tx| {
        Ok(tx.expenses_and_vendors().1.remove(vendor)?)
    });
    let listed = list_documents_in(&profile.session, "vendor", vendor.raw()).unwrap();
    assert_eq!(listed[0].links[0].label, "A vendor no longer on file");
}

#[test]
fn inv_d2_a_document_is_not_filed_under_a_vendor_never_added() {
    let profile = open_profile();
    let refused = attach_document_in(&profile.session, upload(EntityKind::Vendor, 9, "scan", PDF));
    assert_eq!(kind(refused), ErrorKind::UnknownLinkedEntity);
    assert!(listed(&profile, "vendor", 9).is_empty());
    assert!(profile.blob_files().is_empty());
}

fn rows_of<'a>(browse: &'a BrowseDocumentsDto, kind: &str) -> Vec<&'a RecordRowDto> {
    browse
        .records
        .iter()
        .filter(|row| row.kind == kind)
        .collect()
}

#[test]
fn expense_rows_come_newest_paid_first_and_same_day_ones_by_id_descending() {
    let profile = open_profile();
    let session = &profile.session;
    let property = property_on(session, "Alder Invented Rd");
    let flat = unit_in(session, property, "Flat 1");
    let march = expense_paid(session, "Repair", None, None, "2026-03-10", None);
    let june = expense_paid(
        session,
        "Insurance",
        Some(property),
        None,
        "2026-06-01",
        None,
    );
    let january = expense_paid(session, "Accountant", None, None, "2026-01-15", None);
    let april = expense_paid(
        session,
        "Other",
        Some(property),
        Some(flat),
        "2026-04-20",
        None,
    );
    let april_later_id = expense_paid(session, "Repair", None, None, "2026-04-20", None);

    let found = browse(&profile, every_file()).unwrap();
    let ids: Vec<u64> = rows_of(&found, "expense")
        .iter()
        .map(|row| row.id)
        .collect();

    assert_eq!(ids, [june, april_later_id, april, march, january]);
    for row in rows_of(&found, "expense") {
        assert_eq!(row.depth, 0);
    }
    let detail = |id: u64| {
        rows_of(&found, "expense")
            .into_iter()
            .find(|row| row.id == id)
            .unwrap()
            .parent_label
            .clone()
    };
    assert_eq!(detail(june).as_deref(), Some("Alder Invented Rd 4, Haifa"));
    assert_eq!(detail(april).as_deref(), Some("Alder Invented Rd 4, Haifa"));
    assert_eq!(detail(march).as_deref(), Some("General"));
}

#[test]
fn vendor_rows_list_hidden_vendors_and_only_they_are_marked_hidden() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let found = browse(&profile, every_file()).unwrap();
    let vendors: Vec<(u64, u8, &str, bool)> = rows_of(&found, "vendor")
        .iter()
        .map(|row| (row.id, row.depth, row.label.as_str(), row.hidden))
        .collect();

    assert_eq!(
        vendors,
        [
            (r.plumber, 0, "Invented Plumbing", false),
            (r.cleaner, 0, "Invented Cleaning", true),
        ]
    );
    for kind in ["property", "unit", "lease", "tenant", "expense"] {
        assert!(!rows_of(&found, kind).is_empty(), "{kind}");
    }
    assert!(found
        .records
        .iter()
        .filter(|row| row.kind != "vendor")
        .all(|row| !row.hidden));
}

#[test]
fn a_renamed_vendor_row_shows_its_current_name() {
    let profile = open_profile();
    let r = filed_records(&profile);

    edit_vendor_in(
        &profile.session,
        r.plumber,
        VendorInput {
            name: "Invented Pipes & Drains".into(),
            ..VendorInput::default()
        },
    )
    .unwrap();

    let found = browse(&profile, every_file()).unwrap();
    let row = rows_of(&found, "vendor")
        .into_iter()
        .find(|row| row.id == r.plumber)
        .unwrap();
    assert_eq!(row.label, "Invented Pipes & Drains");
}

#[test]
fn inv_d22_browsing_a_property_or_unit_lists_the_receipts_of_expenses_on_it() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let property = browse(&profile, on("property", r.second_property)).unwrap();
    assert_eq!(
        ids_of(&property),
        sorted(vec![r.other_lease, r.repair_receipt])
    );
    let unit = browse(&profile, on("unit", r.flat_a)).unwrap();
    assert_eq!(ids_of(&unit), sorted(vec![r.other_lease, r.repair_receipt]));
    let first = browse(&profile, on("property", r.first_property)).unwrap();
    assert!(!ids_of(&first).contains(&r.repair_receipt));
}

#[test]
fn inv_d22_browsing_a_vendor_lists_receipts_of_expenses_naming_it_hidden_or_not() {
    let profile = open_profile();
    let r = filed_records(&profile);

    let plumber = browse(&profile, on("vendor", r.plumber)).unwrap();
    assert_eq!(
        ids_of(&plumber),
        sorted(vec![r.plumber_quote, r.repair_receipt])
    );
    let hidden = browse(&profile, on("vendor", r.cleaner)).unwrap();
    assert_eq!(
        ids_of(&hidden),
        sorted(vec![r.cleaner_invoice, r.fees_receipt])
    );
    let expense = browse(&profile, on("expense", r.bank_fees)).unwrap();
    assert_eq!(ids_of(&expense), vec![r.fees_receipt]);
}
