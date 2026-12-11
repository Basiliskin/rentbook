# Horizon 22 — Documents page, Gallery layout (Rentbook)

## Executive summary

**🎯 What are we trying to achieve?** A Documents page in the sidebar where the landlord sees every stored file at once: a left column to search, show only Unlinked files (files not attached to any record) or pick a property, unit, lease or tenant (a property also shows its units' and leases' files), each with a count, and a grid of thumbnails. Many files can be uploaded at once by picking or dropping them anywhere on the page; each is saved on its own and a report lists what was refused and why. A file uploaded without a record that is already stored is refused and points to the existing copy. Each tile can be deleted.

**🧠 Why does this change need to happen?** Today a file can only be added from one record's own Documents tab, one at a time, and must belong to that record. There is no single place to see all files, no bulk upload, and the app quietly stores a second copy when the same file is added again. This horizon gives the first, usable slice of the one-place design the user agreed; linking to many records, rename and note, and the large preview follow in the next horizon.

**At a glance**

- Phases: 5 (10 items held for the next horizon — see `next-horizon-brief.md`)
- Complexity: Medium
- Main risk: Drag-and-drop and PDF preview in the real macOS window can only be proven by the user's hand check in `tauri:dev`.
- Testing focus: invariant tests (inv_d6–inv_d10) with invented data, Rust command tests for roll-up/search/counts, Vitest screen tests with `invoke` mocked, thumbnail memory release.

## Implementation plan

### Order of work
```
Phase 1 — Save Unlinked uploads and refuse their duplicates
        ↓  (the filter needs Unlinked documents to exist)
Phase 2 — Add Documents filter with record roll-up and counts
        ↓  (the command wraps the filter use case)
Phase 3 — Add a browse command for the Documents page
        ↓  (the page renders what the command returns)
Phase 4 — Add Documents page with filter column and grid
        ↓  (upload lives on the page and uses the Unlinked upload from phase 1)
Phase 5 — Add Batch upload by file picker and drop
```

```mermaid
graph TD
  P0["Save Unlinked uploads and refuse their duplicates (upload-unlinked-and-refuse-already-stored)"]
  P1["Add Documents filter with record roll-up and counts (documents-filter-with-roll-up-and-counts)"]
  P2["Add a browse command for the Documents page (browse-documents-command)"]
  P3["Add Documents page with filter column and grid (documents-page-gallery-browse)"]
  P4["Add Batch upload by file picker and drop (documents-page-batch-upload)"]
  P0 --> P1
  P1 --> P2
  P2 --> P3
  P0 --> P4
  P3 --> P4
```

### Phase 1 — Save Unlinked uploads and refuse their duplicates

Technical ID: `upload-unlinked-and-refuse-already-stored` · Documents · cross-cutting · blast radius medium

**Goal** — The existing upload command (attach_document) can save a Document with no Link (an Unlinked document), and refuses an Unlinked upload whose bytes are already stored as a Document, naming that existing Document. Uploads made for a record keep today's behaviour until 'Link existing…' exists. attach_document saves an Unlinked document when no record headers are sent and refuses an Unlinked re-upload of stored bytes with DocumentAlreadyStored plus existingDocumentId, while record uploads behave as before; inv_d6, inv_d7 and the existing inv_s19, inv_d4 and inv_d5 tests pass.

**Why** — The Gallery's Batch upload sends one file at a time through this command, mostly with no record to link to, and a record-less re-upload of a stored file must not become a second Document. Uploads on a record's own Documents tab must keep working as today (the same file on a lease and on a tenant), because the way to link an existing file to a second record arrives only in the next horizon; the later merge migration folds those copies. The domain rule, repository lookup, command and error contract change together, so this is one small slice across layers.

**Changes**

- In document.rs, add a constructor that creates a Document with zero Links (an Unlinked document); keep the one-link attach constructor for record uploads; add test inv_d6_document_may_have_no_links with invented data.
- In domain/errors.rs, add DocumentsError::AlreadyStored carrying the existing DocumentId.
- In ports.rs, add DocumentRepository::find_by_address(&BlobAddress) -> Option<DocumentId>; implement it in the in-memory unit of work (linear scan) and in SqliteDocumentRepository (SELECT on blob_address; its SQLite store test lands in documents-filter-with-roll-up-and-counts, which already edits tests/document_repository.rs, covered by documents_document_by_blob); when old copies share the address it returns the oldest (smallest added_at, then lowest id).
- In use_cases.rs, change the existing attach_document use case (already re-exported from application/mod.rs, so no new export) to take the file facts and an optional Link: in one unit-of-work run, when no Link is given and find_by_address matches, refuse with AlreadyStored(existing id); when a Link is given, check the linked record exists and save as today (a record upload of stored bytes still makes its own Document sharing the blob); otherwise save the new Unlinked Document. Add test inv_d7_unlinked_upload_of_a_stored_file_is_refused and a test that a record upload of stored bytes is still accepted.
- In commands/documents.rs, make the entityKind and entityId headers of read_upload optional: both missing means an Unlinked upload, only one present is a Validation error; fileName, mime and byteLength stay as they are.
- In attach_document_in keep the order: size check (25 MB, byteLength must match body), then today's linked-record existence check (only when a Link is given) before blobs.put, then blobs.put, then the already-stored check and save in one run; for an already-stored file put is a no-op so no orphan blob is left.
- In error.rs, add ErrorKind::DocumentAlreadyStored and an optional existingDocumentId field on CommandError, serialized only when present; the message text contains no id.
- In contract.ts, add DocumentAlreadyStored to ERROR_KINDS and the optional existingDocumentId to the CommandError type.
- In documents_commands.rs, add command tests: an Unlinked upload with no entity headers is saved with no links; an Unlinked re-upload of stored bytes is refused as DocumentAlreadyStored with the existing id and leaves exactly one blob and no new row; a record upload of the same bytes still succeeds (inv_s19, inv_d4 and inv_d5 stay as they are).

**Files / areas**

- `crates/rentbook-core/src/documents/domain/document.rs`
- `crates/rentbook-core/src/documents/domain/errors.rs`
- `crates/rentbook-core/src/documents/application/ports.rs`
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-store/src/document_repository.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/src/error.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`

**How to verify**

- **Record headers: both or neither** — In src-tauri/tests/documents_commands.rs, a test calls read_upload with fileName, mime and byteLength but no entityKind/entityId headers and gets an Upload whose link is None (no record).
- **Already stored refusal names the existing Document** — A command test uploads the same bytes Unlinked twice: the second call returns Err with kind ErrorKind::DocumentAlreadyStored and existingDocumentId == Some(first id).
- **A refused re-upload leaves the vault as it was** — A command test: upload PNG bytes Unlinked, upload the same bytes Unlinked again (refused), then the blob folder holds exactly 1 file, the documents table has exactly 1 row, and view_document_in on the first id still returns the original bytes.
- **Uploads for a record behave as today** — The test bodies of inv_s19_the_same_file_attached_twice_is_stored_once, inv_d4_a_shared_file_stays_until_its_last_document_is_deleted and inv_d5_discarding_a_draft_lease_removes_its_documents_and_their_file are unchanged (`git diff` on src-tauri/tests/documents_commands.rs shows no edits inside them) and pass.
- **The duplicate rule lives in the core** — `grep -n "find_by_address" src-tauri/src` finds no call: the command calls the core use case, which calls find_by_address.

**Done when** — attach_document saves an Unlinked document when no record headers are sent and refuses an Unlinked re-upload of stored bytes with DocumentAlreadyStored plus existingDocumentId, while record uploads behave as before; inv_d6, inv_d7 and the existing inv_s19, inv_d4 and inv_d5 tests pass. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g4: DocumentAlreadyStored and CommandError's optional field are added to contract.ts in this same phase, so contract.test.ts stays green.
- g2: no command is added or removed; the count stays at 36.
- g7: the duplicate check in core compares BlobAddress values through the port; hashing stays in rentbook-vault; no new core dependency.
- g9: the new rules get tests inv_d6_ and inv_d7_ with invented file names and bytes.
- g6: the in-memory and SQLite find_by_address land with the port, and the new command tests land in this phase.
- g1: the UI change is only the mirrored error kind and field type; no logic moves into the UI.
- g5: no unsafe code is added.

**Rollback** — No schema change. Revert the commit to restore the one-record-only upload; Unlinked documents saved meanwhile stay valid rows.

<details><summary>Reference — full rubric</summary>

**record-headers-both-or-neither** (min 7) — read_upload treats an upload with neither entityKind nor entityId as Unlinked, refuses one that sends only one of them with a Validation error, and still reads fileName, mime and byteLength exactly as before.

Pass:
- In src-tauri/tests/documents_commands.rs, a test calls read_upload with fileName, mime and byteLength but no entityKind/entityId headers and gets an Upload whose link is None (no record).
- The existing test only_raw_bodies_with_every_detail_are_read still loops over ["entityKind", "entityId", "fileName", "mime", "byteLength"] removing one header at a time and still expects ErrorKind::Validation for each: removing only entityKind or only entityId must still be refused.
- A test sends entityKind="tenant" with entityId="first" (not a number) and gets ErrorKind::Validation, not an Unlinked save.
- `cargo test -p rentbook-app --test documents_commands` (or `cargo test --workspace`) passes.

Fails when:
- Each header is made optional separately, so an upload with entityKind but no entityId is saved as an Unlinked document instead of being refused.
- The single-missing-header loop in only_raw_bodies_with_every_detail_are_read is cut down to ["fileName", "mime", "byteLength"] to make the suite pass, so the both-or-neither rule has no test.
- A missing entityId is read as 0, so the file is linked to a record id that does not exist.

**already-stored-refusal-shape** (min 8) — An Unlinked upload whose bytes match a stored Document fails with kind DocumentAlreadyStored and an existingDocumentId equal to that Document's id (the oldest one when several share the address), and the message text names no id.

Pass:
- A command test uploads the same bytes Unlinked twice: the second call returns Err with kind ErrorKind::DocumentAlreadyStored and existingDocumentId == Some(first id).
- serde_json::to_value of that CommandError has the key "existingDocumentId" with a number; serde_json::to_value of any other CommandError (for example a DocumentTooLarge refusal) has no "existingDocumentId" key at all, not a null.
- The existing test document_refusal_texts_name_no_ids_or_paths (or a sibling test) also covers the DocumentAlreadyStored message and asserts it contains no digit of the id.
- ui/src/ipc/contract.ts has "DocumentAlreadyStored" in ERROR_KINDS and `existingDocumentId?: number` on CommandError; `cd ui && npm test` passes.

Fails when:
- CommandError gets `existing_document_id: Option<u64>` without skip_serializing_if and without a camelCase rename, so every error in the app now carries `"existing_document_id": null`.
- The message is written as format!("already stored as document {id}"), leaking the id into user text.
- SQLite find_by_address uses `LIMIT 1` with no ORDER BY, so with two old copies it returns whichever row SQLite reads first.
- DocumentsError::AlreadyStored is mapped in documents_refusal to ErrorKind::Domain, so the UI cannot tell it apart from other refusals.

**refusal-keeps-the-shared-file** (min 8) — Refusing an Unlinked re-upload adds no row and removes nothing: the existing Document's encrypted file stays readable and there is still exactly one blob file for those bytes.

Pass:
- A command test: upload PNG bytes Unlinked, upload the same bytes Unlinked again (refused), then the blob folder holds exactly 1 file, the documents table has exactly 1 row, and view_document_in on the first id still returns the original bytes.
- attach_document_in in src-tauri/src/commands/documents.rs contains no blobs.remove call on the already-stored path (check with `grep -n "blobs.remove" src-tauri/src/commands/documents.rs`: only delete_document_in uses it).
- The size check (25 MB) and the linked-record existence check still run before blobs.put: the existing inv_d3 and inv_d2 tests pass unchanged.

Fails when:
- The developer 'cleans up' after the refusal by calling blobs.remove(&address), which deletes the file the existing Document points to, so viewing it afterwards fails with DocumentFileMissing.
- The duplicate check runs in a separate store run after save, so a refused upload has already inserted a second row.
- The test only checks the error kind and never counts blob files or rows, so an orphan row would go unnoticed.

**record-uploads-unchanged** (min 7) — Uploads that carry a record still create their own Document even when the bytes are already stored, and the existing shared-file tests stay as they are.

Pass:
- The test bodies of inv_s19_the_same_file_attached_twice_is_stored_once, inv_d4_a_shared_file_stays_until_its_last_document_is_deleted and inv_d5_discarding_a_draft_lease_removes_its_documents_and_their_file are unchanged (`git diff` on src-tauri/tests/documents_commands.rs shows no edits inside them) and pass.
- A new command test: Unlinked upload of some bytes, then a record (tenant) upload of the same bytes succeeds and returns a different id; listing that tenant shows the new Document.
- A core test in crates/rentbook-core/src/documents/application/use_cases.rs shows a record upload of stored bytes is accepted on the in-memory unit of work.

Fails when:
- The already-stored check runs for every upload, so attaching the same lease scan to a tenant is now refused and inv_s19 is rewritten to expect DocumentAlreadyStored.
- Unlinked uploads get through, but a record upload of bytes first stored Unlinked is refused because the check looks at the address before looking at the link.

**core-owns-the-duplicate-rule** (min 7) — The decision 'Unlinked and already stored means refuse' is made in a rentbook-core use case through the DocumentRepository port, in the same unit-of-work run as the save; the Tauri command only turns the result into a CommandError, and the Document domain type allows zero Links.

Pass:
- `grep -n "find_by_address" src-tauri/src` finds no call: the command calls the core use case, which calls find_by_address.
- crates/rentbook-core/src/documents/domain/document.rs has a constructor for a Document with no Links and a test inv_d6_document_may_have_no_links; crates/rentbook-core/src/documents/application/use_cases.rs has inv_d7_unlinked_upload_of_a_stored_file_is_refused running on InMemoryUnitOfWork.
- Both DocumentRepository implementations (Stage in crates/rentbook-core/src/application/unit_of_work.rs and SqliteDocumentRepository) implement find_by_address; the SQLite one is a single SELECT filtered on blob_address (uses the existing documents_document_by_blob index).
- The duplicate rule lives in the existing attach_document use case in crates/rentbook-core (already exported from application/mod.rs); src-tauri contains no blob-address comparison.
- No new dependency appears under [dependencies] in crates/rentbook-core/Cargo.toml.

Fails when:
- attach_document_in opens a run, calls tx.documents().0.find_by_address itself and returns DocumentAlreadyStored from src-tauri, so the core use case has no rule and inv_d7 cannot be written against the in-memory unit of work.
- The in-memory find_by_address scans only committed documents, not the staged ones, so a document saved earlier in the same run is missed.
- The Unlinked constructor skips the empty-name and size checks that Document::attach performs.

Healer hint: If the second Unlinked upload is saved or the shared file disappears, move the find_by_address check into the core store-document use case inside the same run as save, and make sure attach_document_in never calls blobs.remove on a refusal.

</details>

### Phase 2 — Add Documents filter with record roll-up and counts

Technical ID: `documents-filter-with-roll-up-and-counts` · Documents · cross-cutting · blast radius medium

**Goal** — Rust answers 'which Documents match this filter?' (search over the file name, Unlinked only, or one record with roll-up: a property includes its units and their leases, a unit includes its leases) and counts matching Documents for every record and for Unlinked. A core browse-documents use case returning the matching Documents and the rolled-up per-record, Unlinked and total counts, on both in-memory and SQLite repositories, with inv_d8, inv_d9 and inv_d10 passing.

**Why** — The Gallery's filter column and grid must show results and counts that Rust computes, because the project rule says the UI never computes. The repository today only lists Documents linked directly to one record, loading them one by one. The new repository methods, their in-memory and SQLite implementations and the roll-up use case must land together for the workspace to compile and pass.

**Changes**

- In ports.rs, add a DocumentFilter value (search: optional text, unlinked_only: bool, links: optional set of (EntityKind, id)) plus DocumentRepository::list_matching(&DocumentFilter) -> Vec<Document> and DocumentRepository::all_links() -> Vec<(DocumentId, EntityKind, EntityId)>.
- Implement both in the in-memory unit of work, and in SqliteDocumentRepository as set-based SQL: case-insensitive LIKE on original_name with % and _ escaped, NOT EXISTS on documents_link for Unlinked only, IN over documents_link for a link set; load links for all matched Documents in one query.
- In use_cases.rs, add a browse-documents use case over tx.documents(): a property builds its link set from the property, Property.units() and leases_on_unit per unit; a unit uses itself and its leases; tenant and lease records are direct only.
- In the same use case, compute per-record counts with the same roll-up (distinct Documents from all_links()), plus the Unlinked and total counts.
- Refuse a query asking for Unlinked only and a record together with a DocumentsError variant.
- Add tests inv_d8_property_filter_rolls_up_units_and_leases, inv_d9_unit_filter_rolls_up_leases_and_tenant_is_direct, inv_d10_counts_match_filter_results with invented data on the in-memory unit of work, plus one store test running the SQLite queries against a real vault.
- In tests/document_repository.rs, also add the SQLite test for phase 0's find_by_address: it returns the oldest Document (smallest added_at, then lowest id) when old copies share one address, and None for an unknown address.

**Files / areas**

- `crates/rentbook-core/src/documents/application/ports.rs`
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-store/src/document_repository.rs`
- `crates/rentbook-core/src/documents/domain/errors.rs`
- `src-tauri/src/error.rs`
- `crates/rentbook-core/src/documents/application/mod.rs`
- `crates/rentbook-store/tests/document_repository.rs`

**How to verify**

- **Record filter roll-up** — `cargo test -p rentbook-core inv_d8_property_filter_rolls_up_units_and_leases` and `cargo test -p rentbook-core inv_d9_unit_filter_rolls_up_leases_and_tenant_is_direct` pass.
- **Counts match what the filter returns** — `cargo test -p rentbook-core inv_d10_counts_match_filter_results` passes and, for every record in its fixture, compares the count with the length of the list returned for that record's filter.
- **SQLite filter queries are set-based and safe** — In crates/rentbook-store/src/document_repository.rs the list_matching path does not call self.load(id) once per matched id (today's linked_to does that in a loop); links for all matched Documents come from one query.
- **Unlinked only with a record is refused** — A core test calls the browse use case with unlinked_only = true and a record and gets Err(AppError::Documents(<new variant>)).
- **Roll-up rule lives in core, SQL stays in the store** — `grep -nE "properties_|leasing_|lease" crates/rentbook-store/src/document_repository.rs` finds no join against property or lease tables in the new queries.

**Done when** — A core browse-documents use case returning the matching Documents and the rolled-up per-record, Unlinked and total counts, on both in-memory and SQLite repositories, with inv_d8, inv_d9 and inv_d10 passing. Every check under *How to verify* passes its bar.

**Depends on** — Save Unlinked uploads and refuse their duplicates

**Guards**

- g1: roll-up, search and counts are computed in Rust so the UI only renders them.
- g7: plain Rust in core; SQL only in rentbook-store.
- g8: leasing is only read through existing ports; no lease state changes.
- g9: each rule gets an inv_d* test with invented data.
- g6: the port methods and both implementations land together.
- g5: no unsafe code is added.
- g4: error.rs maps the new DocumentsError variant to the existing Validation kind; no new ErrorKind, so ERROR_KINDS in contract.ts is unchanged.

**Rollback** — No schema or contract change. Revert the commit.

<details><summary>Reference — full rubric</summary>

**roll-up-follows-the-record-tree** (min 7) — A property filter returns Documents linked to the property, to any of its units, or to any lease on those units; a unit filter returns its own and its leases' Documents; lease and tenant filters return only direct Links; a Document reached by several paths appears once.

Pass:
- `cargo test -p rentbook-core inv_d8_property_filter_rolls_up_units_and_leases` and `cargo test -p rentbook-core inv_d9_unit_filter_rolls_up_leases_and_tenant_is_direct` pass.
- inv_d8 links one Document to both a unit and a lease on that unit and asserts it appears exactly once in the property's results.
- inv_d9 asserts a tenant filter does not include a Document linked only to that tenant's lease, and a unit filter does not include a sibling unit's Documents.
- Roll-up uses Property.units() and LeaseRepository::leases_on_unit, so ended and draft leases on the unit are included too (a test covers at least one non-active lease).

Fails when:
- The tenant filter also pulls in the Documents of the tenant's leases, contrary to 'tenants are direct only'.
- Only active leases are rolled up (via a current-lease lookup), so last year's lease scans vanish from the property filter.
- A Document linked to a unit and its lease is returned twice because results are concatenated per link instead of de-duplicated by id.

**counts-equal-results** (min 8) — Every per-record count, the Unlinked count and the total count equal the number of distinct Documents the same filter returns.

Pass:
- `cargo test -p rentbook-core inv_d10_counts_match_filter_results` passes and, for every record in its fixture, compares the count with the length of the list returned for that record's filter.
- The fixture includes a Document with two Links under one property, and the property's count counts it once.
- Unlinked count equals the number of Documents with no Links; total count equals all Documents, including Unlinked ones.

Fails when:
- Counts are taken from all_links() row counts, so a Document linked to a unit and its lease adds 2 to the property's count while the list shows 1.
- The total is the sum of per-record counts, double-counting shared Documents and leaving out Unlinked ones.

**sqlite-queries-are-set-based** (min 7) — SqliteDocumentRepository answers list_matching and all_links with a fixed number of queries whatever the number of Documents, searches file names case-insensitively with % and _ matched literally, and returns the same results as the in-memory implementation.

Pass:
- In crates/rentbook-store/src/document_repository.rs the list_matching path does not call self.load(id) once per matched id (today's linked_to does that in a loop); links for all matched Documents come from one query.
- A store test in crates/rentbook-store/tests/document_repository.rs against a real vault: search "LEASE" finds "lease-2025.pdf"; search "50%" does not find "500.pdf"; search "a_b" does not find "axb.png".
- The same store test checks Unlinked only returns exactly the Documents with no documents_link rows, and a link-set filter returns a Document linked to two records in the set once.
- Search text is passed as a bound parameter (?n), never formatted into the SQL string (`grep -n "format!" crates/rentbook-store/src/document_repository.rs` shows no SQL built from search text).
- When two Documents share one blob address (made by two record uploads), an Unlinked upload of those bytes reports the one with the smallest added_at, then the lowest id; a test in crates/rentbook-store/tests/document_repository.rs checks find_by_address returns that one on SQLite.

Fails when:
- LIKE '%' || ?1 || '%' without an ESCAPE clause, so a search for "_" matches every name.
- list_matching selects ids and then calls load() per id, issuing two queries per Document, which is today's pattern repeated.
- IN (...) over the link set is built with format! from the ids instead of bound parameters or a temp table.
- The in-memory search is case-sensitive while SQLite's LIKE is not, so the same test gives different results on the two implementations.

**conflicting-filter-is-refused** (min 7) — Asking for Unlinked only and one record together is refused with a new DocumentsError variant, and that variant reaches the user as a Validation error.

Pass:
- A core test calls the browse use case with unlinked_only = true and a record and gets Err(AppError::Documents(<new variant>)).
- src-tauri/src/error.rs documents_refusal has an arm for the new variant returning CommandError::validation(...) with user text that names no id.
- `cargo build --workspace` passes, so the exhaustive match in documents_refusal covers the new variant.

Fails when:
- The conflict is silently resolved by ignoring the record, so the UI shows Unlinked results under a record heading.
- The new variant is mapped in documents_refusal by copying the InvalidBlobAddress arm, so the user sees DamagedVault.

**roll-up-stays-in-core** (min 7) — The browse-documents use case in rentbook-core builds the link set and the counts through ports only; rentbook-store only matches Documents against a given link set and knows nothing about properties, units or leases.

Pass:
- `grep -nE "properties_|leasing_|lease" crates/rentbook-store/src/document_repository.rs` finds no join against property or lease tables in the new queries.
- The browse use case lives in crates/rentbook-core/src/documents/application/use_cases.rs and takes &dyn DocumentRepository, &dyn PropertyRepository and &dyn LeaseRepository (as tx.documents() hands them out), with no rusqlite import in rentbook-core.
- DocumentFilter and the browse use case are exported from crates/rentbook-core/src/documents/application/mod.rs, and the store implements list_matching against that exported type.

Fails when:
- The property roll-up is written as one SQL JOIN from documents_link to the unit and lease tables inside SqliteDocumentRepository, so the in-memory unit of work needs a different implementation and the rule exists twice.
- The use case mutates a lease or reads it through a write accessor, breaking the read-only promise of the browse.

Healer hint: If inv_d10 fails on a shared Document, de-duplicate by DocumentId before counting (collect each record's roll-up into a set of ids) instead of counting link rows.

</details>

### Phase 3 — Add a browse command for the Documents page

Technical ID: `browse-documents-command` · Documents · interface · blast radius medium

**Goal** — The UI calls one Tauri command, browse_documents, with a search, Unlinked only or one record, and gets the matching Documents, the filter-column rows (record label, nesting depth, count) and the Unlinked and total counts, all from Rust. The browse_documents command, registered (count 37), mirrored in contract.ts, and covered by command tests for roll-up, search, Unlinked only and counts.

**Why** — The Documents page needs one command that gives it everything to render, including readable record labels; today the UI builds unit and lease labels itself in leaseDisplay.ts and the page must not. The command, its registration in three places, the command count and the UI contract entry must change together or the registry and contract tests fail.

**Changes**

- In commands/documents.rs, add browse_documents(search: Option<String>, unlinked_only: bool, record_kind: Option<String>, record_id: Option<i64>) calling the browse-documents use case in one read run.
- Return BrowseDocumentsDto { documents (existing DocumentDto shape), records: [{kind, id, label, depth, count}] in display order (property depth 0, its units 1, their leases 2, then tenants at 0), unlinkedCount, totalCount }; Rust builds every label (address, unit name, lease as unit + tenant names + start date).
- Register browse_documents in build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json; change the count assertion in tests/commands.rs from 36 to 37.
- In contract.ts, add browse_documents to Commands with the BrowseDocumentsDto type and camelCase arg keys (search, unlinkedOnly, recordKind, recordId) to COMMAND_ARG_KEYS.
- In documents_commands.rs, add command tests for property roll-up, unit roll-up, tenant direct only, case-insensitive search, Unlinked only, counts matching the returned documents, Validation for Unlinked only plus a record, and the JSON keys of BrowseDocumentsDto.
- Label building in the command is presentation mapping from domain values, not a domain rule.

**Files / areas**

- `src-tauri/src/commands/documents.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`

**How to verify**

- **BrowseDocumentsDto JSON shape** — A test in src-tauri/tests/documents_commands.rs serializes the result with serde_json::to_value and asserts the top-level keys are exactly documents, records, unlinkedCount, totalCount, and a records entry has exactly kind, id, label, depth, count.
- **Filter rows: order, depth and readable labels** — A command test with two properties, units and leases asserts the exact (kind, depth) sequence of records.
- **Bad arguments are refused as Validation** — Command tests assert ErrorKind::Validation for: unlinked_only = true with a record; record_kind Some and record_id None; record_kind None and record_id Some; record_kind "vendor"; record_id -1.
- **The command maps, the core computes** — In src-tauri/src/commands/documents.rs the browse_documents body calls the core use case once (one on_documents run), and contains no .filter/.len() over documents used to produce count, unlinkedCount or totalCount.

**Done when** — The browse_documents command, registered (count 37), mirrored in contract.ts, and covered by command tests for roll-up, search, Unlinked only and counts. Every check under *How to verify* passes its bar.

**Depends on** — Add Documents filter with record roll-up and counts

**Guards**

- g2: build.rs, the generate_handler! list, capabilities/default.json and the count (36 to 37) change in this phase.
- g4: the Commands entry and camelCase COMMAND_ARG_KEYS are added to contract.ts in the same phase.
- g1: labels, depth and counts come from Rust; React does not combine lists.
- g9: command tests use invented addresses and tenant names.
- g5: no unsafe code is added.

**Rollback** — Remove the command from the three registry places, set the count back to 36 and remove the contract.ts entry. No data affected.

<details><summary>Reference — full rubric</summary>

**browse-dto-json-shape** (min 8) — browse_documents returns JSON with keys documents (each with the existing DocumentDto keys), records (each with kind, id, label, depth, count), unlinkedCount and totalCount, and contract.ts declares the same shape.

Pass:
- A test in src-tauri/tests/documents_commands.rs serializes the result with serde_json::to_value and asserts the top-level keys are exactly documents, records, unlinkedCount, totalCount, and a records entry has exactly kind, id, label, depth, count.
- Each documents entry has the keys id, originalName, size, addedAt, viewableMime (the DocumentDto already uses #[serde(rename_all = "camelCase")]).
- record kind is one of "property", "unit", "lease", "tenant" (the strings EntityKind::as_text gives).
- ui/src/ipc/contract.ts has a BrowseDocumentsDto type with these fields and a browse_documents entry whose args are search, unlinkedOnly, recordKind, recordId; `cd ui && npm run typecheck && npm test` pass.

Fails when:
- The record row struct lacks rename_all, so the UI receives "unlinked_count" and the count shows undefined.
- record kind is serialized from the Rust enum as "Property" while the UI and attach_document use "property".
- A new document shape is introduced for the grid instead of reusing DocumentDto, so viewableMime is missing.

**record-rows-order-and-labels** (min 7) — records lists each property at depth 0, then its units at depth 1, each followed by that unit's leases at depth 2, then all tenants at depth 0; every label is readable text built in Rust, and two leases on the same unit with the same tenants get different labels.

Pass:
- A command test with two properties, units and leases asserts the exact (kind, depth) sequence of records.
- A property with no units still appears with count 0.
- A lease label contains the unit label, the tenant names and the start date (YYYY-MM-DD); a renewal test (two leases on one unit, same tenant) gets two distinct labels.
- Labels use only invented addresses and tenant names in tests; no label is a bare id such as "Lease 3" when the record exists.

Fails when:
- Leases are listed after all units at depth 1 instead of under their unit, so the nesting in the filter column is wrong.
- The lease label is 'unit — tenant names' without the start date, so a lease and its renewal look identical.
- Tenants are interleaved with properties because records are sorted by id across kinds.

**arguments-refused-cleanly** (min 7) — browse_documents refuses inconsistent or impossible arguments with ErrorKind::Validation: Unlinked only plus a record, recordKind without recordId or the reverse, an unknown recordKind, and a negative recordId.

Pass:
- Command tests assert ErrorKind::Validation for: unlinked_only = true with a record; record_kind Some and record_id None; record_kind None and record_id Some; record_kind "vendor"; record_id -1.
- A recordId that is not on file is not a panic or Internal: the test asserts it returns an empty documents list with zero counts for that filter.
- Existing commands take record ids as u64 (list_documents has entity_id: u64); the conversion from the i64 argument is checked, not an `as u64` cast.

Fails when:
- record_id: Option<i64> is converted with `as u64`, so -1 becomes 18446744073709551615 and quietly matches nothing instead of being refused.
- A record kind without an id is treated as 'All', so a UI bug goes unnoticed.

**command-only-maps** (min 7) — browse_documents opens one read run, calls the core browse use case and maps its result to DTOs and labels; it does not filter, roll up or count Documents itself.

Pass:
- In src-tauri/src/commands/documents.rs the browse_documents body calls the core use case once (one on_documents run), and contains no .filter/.len() over documents used to produce count, unlinkedCount or totalCount.
- A command test asserts that for a property filter, records' count for that property equals documents.len() returned for it.
- browse_documents uses session.with_store (no blob store access) since it reads no file bytes.

Fails when:
- The command calls list_matching and then counts by looping over all_links() itself, duplicating the core count logic so the two drift.
- The command opens one run per record to count, so the filter column costs one transaction per property, unit, lease and tenant.

Healer hint: If the JSON key test fails, add #[serde(rename_all = "camelCase")] to every new DTO struct and serialize kind through EntityKind::as_text, then mirror the exact names in contract.ts.

</details>

### Phase 4 — Add Documents page with filter column and grid

Technical ID: `documents-page-gallery-browse` · Documents · interface · blast radius medium

**Goal** — A Documents page in the sidebar with a left filter column (search box, All, Unlinked only, properties with nested units and leases, then tenants, each with its count) and a thumbnail grid of matching Documents, both from browse_documents. Each tile also has a Delete button (with confirmation) that uses the existing delete_document command. A Documents sidebar page showing the Rust-supplied filter column with counts, a lazily loaded thumbnail grid that frees off-screen thumbnails, and a per-tile Delete, covered by DocumentsScreen.test.tsx with invoke mocked.

**Why** — This is the Gallery the user asked for: every stored file in one view. Images show as scaled thumbnails from blob: URLs; PDFs and other types show a placeholder so the grid never asks to view a file it cannot display. The blob-loading code inside DocumentViewer is moved into a reusable hook instead of being written twice. Thumbnail memory is bounded: a tile frees its blob: URL when it scrolls out of view. A per-tile Delete lets a mistaken upload be removed before the selection tray arrives.

**Changes**

- Add Documents to PAGES and ICONS in Sidebar.tsx, render DocumentsScreen in ShellScreen.tsx, update the hard-coded PAGES in ShellScreen.test.tsx.
- Create DocumentFilterColumn.tsx: search input, All row, Unlinked only row with unlinkedCount, and the browse_documents records indented by depth with counts; clicking a row sets the active filter; no arithmetic in the component.
- Create DocumentsScreen.tsx: call browse_documents when the (debounced) search text or the active filter changes, and render one tile per Document showing its original file name.
- Move the view_document fetch, blob: URL creation and revoke-on-unmount from DocumentViewer.tsx into useDocumentBlobUrl.ts and use it in both places; in the grid load thumbnails only for viewable images, only when the tile scrolls into view, at most 4 at a time, and revoke the tile's blob: URL (dropping the image) when the same IntersectionObserver reports it has left the view, so memory stays bounded whatever the vault size.
- Show a placeholder for PDFs and non-viewable files; opening a tile shows it in the existing DocumentViewer.
- Add a Delete button on each tile: confirm 'Delete this document and its links?', call the existing delete_document, report a refusal through the page's refusal display, then call browse_documents again.
- Create styles/screens/documents.css for page layout, filter column and grid (under 400 lines) and import it in styles/index.css.
- Write DocumentsScreen.test.tsx with invoke mocked: filter rows and counts render from the response; clicking a record calls browse_documents with recordKind and recordId; Unlinked only sends unlinkedOnly; a non-viewable tile never calls view_document; a tile leaving the view revokes its blob: URL; Delete asks first, cancelling calls nothing, confirming calls delete_document then browse_documents.

**Files / areas**

- `ui/src/screens/Sidebar.tsx`
- `ui/src/screens/ShellScreen.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/screens/DocumentsScreen.tsx`
- `ui/src/screens/DocumentFilterColumn.tsx`
- `ui/src/screens/useDocumentBlobUrl.ts`
- `ui/src/screens/DocumentViewer.tsx`
- `ui/src/screens/DocumentsScreen.test.tsx`
- `ui/src/styles/screens/documents.css`
- `ui/src/styles/index.css`

**How to verify**

- **The page only renders browse_documents output** — `grep -nE "\.filter\(|\.reduce\(|\.length" ui/src/screens/DocumentsScreen.tsx ui/src/screens/DocumentFilterColumn.tsx` shows no use that produces a count, a label or a filtered document list.
- **Filter clicks send the right arguments and late replies are ignored** — In ui/src/screens/DocumentsScreen.test.tsx: clicking a unit row asserts call("browse_documents", { search: …, unlinkedOnly: false, recordKind: "unit", recordId: <id> }).
- **Thumbnails: images only, lazy, bounded** — DocumentsScreen.test.tsx stubs IntersectionObserver (jsdom has none) and asserts: a PDF tile (viewableMime "application/pdf") and a tile with viewableMime null never trigger view_document.
- **Per-tile Delete confirms, then refreshes the same filter** — A test clicks Delete then cancel and asserts call was not invoked with "delete_document".
- **Documents page is reachable and styled** — ui/src/screens/Sidebar.tsx PAGES includes "Documents" and ICONS has a Documents entry; ui/src/screens/ShellScreen.test.tsx's own PAGES list includes "Documents" and its navigation test passes.

**Done when** — A Documents sidebar page showing the Rust-supplied filter column with counts, a lazily loaded thumbnail grid that frees off-screen thumbnails, and a per-tile Delete, covered by DocumentsScreen.test.tsx with invoke mocked. Every check under *How to verify* passes its bar.

**Depends on** — Add a browse command for the Documents page

**Guards**

- g1: the page only renders browse_documents output; counts, roll-up, labels and search results are never computed in React.
- g3: thumbnails use blob: in <img>, already allowed by the pinned CSP; tauri.conf.json untouched.
- g4: no new command; uses contract.ts entries added earlier.
- g6: ShellScreen.test.tsx is updated with the Sidebar change.
- g2: per-tile Delete reuses delete_document; no new command.

**Rollback** — Remove the sidebar entry and new files and move the blob logic back into DocumentViewer. No backend or data effect.

<details><summary>Reference — full rubric</summary>

**page-renders-rust-answers** (min 8) — DocumentsScreen and DocumentFilterColumn show the counts, labels, nesting and document list exactly as browse_documents returned them, and every filter or search change is a new browse_documents call rather than filtering in React.

Pass:
- `grep -nE "\.filter\(|\.reduce\(|\.length" ui/src/screens/DocumentsScreen.tsx ui/src/screens/DocumentFilterColumn.tsx` shows no use that produces a count, a label or a filtered document list.
- The All row shows totalCount and the Unlinked only row shows unlinkedCount from the response; a test with a response whose totalCount differs from documents.length shows totalCount.
- Neither file imports leaseDisplay.ts or address.ts.
- Filter rows are indented by the depth field (e.g. a class or style derived from depth), not by inspecting kind.

Fails when:
- The All row shows documents.length, which is wrong as soon as a record filter is active.
- Typing in the search box filters the currently loaded tiles in React while the debounced call is pending, so results briefly disagree with Rust.
- Lease rows are labelled with unitName()/tenantNames() from leaseDisplay.ts instead of the label field.

**filter-calls-and-stale-replies** (min 7) — Clicking a record row calls browse_documents with that record's recordKind and recordId and unlinkedOnly false; Unlinked only sends unlinkedOnly true and no record; search text is debounced; a reply to an older request never replaces a newer one.

Pass:
- In ui/src/screens/DocumentsScreen.test.tsx: clicking a unit row asserts call("browse_documents", { search: …, unlinkedOnly: false, recordKind: "unit", recordId: <id> }).
- Clicking Unlinked only asserts unlinkedOnly: true with recordKind and recordId null/absent.
- With fake timers, typing three characters quickly produces one browse_documents call with the full text.
- A test resolves an older browse_documents promise after a newer one and asserts the grid still shows the newer result.

Fails when:
- Every keystroke calls browse_documents and the slowest reply wins, so the grid shows results for 'le' after the user typed 'lease'.
- Clicking Unlinked only keeps the previously selected record in the arguments, which Rust refuses as Validation.

**thumbnails-bounded-and-images-only** (min 7) — Only Documents whose viewableMime starts with image/ ever request view_document from the grid; images load only when their tile is in view, at most 4 at a time, and a tile that leaves the view revokes its blob: URL; DocumentViewer keeps working through the shared useDocumentBlobUrl hook.

Pass:
- DocumentsScreen.test.tsx stubs IntersectionObserver (jsdom has none) and asserts: a PDF tile (viewableMime "application/pdf") and a tile with viewableMime null never trigger view_document.
- With 6 image tiles reported in view at once, no more than 4 view_document calls are pending at the same time.
- Reporting a tile as no longer intersecting calls URL.revokeObjectURL with that tile's URL and removes its <img>.
- ui/src/screens/DocumentViewer.tsx uses useDocumentBlobUrl and no longer calls URL.createObjectURL itself; the existing DocumentsPanel tests still pass.
- src-tauri/tauri.conf.json is unchanged in this phase (thumbnails rely on the existing img-src 'self' blob: CSP).

Fails when:
- The grid uses `viewableMime !== null` as 'show a thumbnail', so PDFs are fetched and put into an <img> that cannot render them.
- URLs are revoked only on unmount, so scrolling through a large vault keeps every decoded image in memory.
- The limit of 4 is counted when a load is scheduled, not released when it finishes or the tile leaves, so loading stalls after the first 4 tiles.
- Tests pass only because IntersectionObserver is undefined and the effect silently returns, so no thumbnail code runs.

**tile-delete-confirms-and-refreshes** (min 7) — Delete on a tile first asks 'Delete this document and its links?'; cancelling sends nothing; confirming calls delete_document for that id and then browse_documents with the same active filter, and a refusal is shown in the page's alert.

Pass:
- A test clicks Delete then cancel and asserts call was not invoked with "delete_document".
- A test confirms and asserts call("delete_document", { documentId }) followed by a browse_documents call whose arguments equal the previous ones (same record or Unlinked filter).
- A test makes delete_document reject with { kind: "DocumentNotFound", message: … } and asserts the message appears in an element with role="alert".
- If the deleted Document is open in DocumentViewer, the viewer closes.

Fails when:
- After deleting, the page reloads with the All filter, losing the landlord's place.
- The refusal is swallowed (console.error) so a failed delete looks like it worked until the next reload.

**sidebar-and-styles-wired** (min 7) — Documents appears in the sidebar with an icon, opens DocumentsScreen, and its styles live in a new screen stylesheet imported once.

Pass:
- ui/src/screens/Sidebar.tsx PAGES includes "Documents" and ICONS has a Documents entry; ui/src/screens/ShellScreen.test.tsx's own PAGES list includes "Documents" and its navigation test passes.
- `wc -l ui/src/styles/screens/documents.css` is under 400, and `grep -c "screens/documents.css" ui/src/styles/index.css` is 1.
- The new stylesheet does not redefine the class names already used by ui/src/styles/components/documents.css (the record Documents tab), so that tab looks the same.

Fails when:
- Sidebar gains Documents but ShellScreen.test.tsx's hard-coded PAGES is not updated, so the 'active page' test silently stops covering it.
- The new screen reuses .documents / .documents-table class names, restyling the Documents tab on every record.

Healer hint: If thumbnail tests pass vacuously or PDFs get fetched, stub IntersectionObserver in DocumentsScreen.test.tsx and gate thumbnail loading on viewableMime.startsWith("image/") rather than viewableMime !== null.

</details>

### Phase 5 — Add Batch upload by file picker and drop

Technical ID: `documents-page-batch-upload` · Documents · interface · blast radius medium

**Goal** — On the Documents page the landlord picks many files or drops them anywhere on the page; each file uploads on its own, linked to the active record filter if there is one, otherwise saved as an Unlinked document; a batch report lists what was saved and why each refused file was refused, with 'See existing' on each Already stored file. Batch upload on the Documents page (file picker and drop anywhere) with a per-file batch report, covered by DocumentsScreen.upload.test.tsx, with dragDropEnabled false in tauri.conf.json. The user's tauri:dev hand check confirms drops arrive and PDFs preview.

**Why** — Bulk uploading is the first purpose of the Documents page. Each file is its own upload call, so one bad file never undoes the good ones. Turning off Tauri's native drag-and-drop handling (dragDropEnabled false) lets the web view receive ordinary HTML5 file drops without a plugin; only the user's hand check in tauri:dev can confirm drops arrive on macOS.

**Changes**

- In invoke.ts, make the entityKind and entityId headers of the attach_document RawCall type optional.
- Add an Add files button backed by <input type=file multiple>, plus page-wide dragover and drop handlers accepting File objects.
- Send the files one after another with callRaw('attach_document') with each file's byteLength header; include entityKind and entityId only when the active filter is a record (Unlinked only, All and search send none).
- Collect one result per file: saved, too large (DocumentTooLarge), already stored (DocumentAlreadyStored with existingDocumentId — only Unlinked drops can get it; a drop onto a record filter keeps today's record-upload behaviour), unreadable (read failure, never sent) or any other refusal kind; then call browse_documents once.
- Create BatchUploadReport.tsx: number saved and one row per refused file with its reason; on an already-stored row, 'See existing' clears the filter, scrolls to the tile with that existingDocumentId and highlights it.
- Add styles/components/batch-upload-report.css and import it in styles/index.css.
- Add "dragDropEnabled": false to app.windows[0] in tauri.conf.json without touching the security block.
- Write DocumentsScreen.upload.test.tsx with invoke mocked: a drop with no record filter sends no entity headers; with a property filter it sends that property's headers; one refused file does not stop the next; an Unlinked drop of a stored file shows already stored; the report lists already stored files with 'See existing'.
- Closing verification (the user's hand check, decided at planning): the user runs npm run tauri:dev, drops several files incl. a PDF onto the Documents page, and confirms they arrive and the PDF previews from a blob: URL. This also closes the horizon 21 open question about the manual tauri:dev check. The executor asks the user and records the answer; it never claims it on the user's behalf.

**Files / areas**

- `ui/src/screens/DocumentsScreen.tsx`
- `ui/src/screens/BatchUploadReport.tsx`
- `ui/src/screens/DocumentsScreen.upload.test.tsx`
- `ui/src/ipc/invoke.ts`
- `ui/src/styles/components/batch-upload-report.css`
- `ui/src/styles/index.css`
- `src-tauri/tauri.conf.json`
- `ui/src/ipc/contract.ts`

**How to verify**

- **Each file is its own upload** — In ui/src/screens/DocumentsScreen.upload.test.tsx, a three-file drop whose second callRaw rejects still calls callRaw for the third file, and the report shows 2 saved and 1 refused.
- **Record headers only when a record is filtered** — A test with no record filter asserts that the headers object passed to callRaw has no own property entityKind or entityId (`Object.keys(headers)`), not a key set to undefined.
- **Batch report reasons and See existing** — A test where callRaw rejects with { kind: "DocumentAlreadyStored", message: …, existingDocumentId: 7 } shows a row with the file name, an 'already stored' reason and a See existing button.
- **Size and duplicate rules stay in Rust** — `grep -rnE "25 \* 1024|26214400|crypto\.subtle" ui/src/screens` finds nothing in the new upload code.
- **Drop anywhere and the window setting** — A test fires dragOver on the page root (not on the grid) and asserts the event's defaultPrevented is true; a drop on the filter column area uploads the files.

**Done when** — Batch upload on the Documents page (file picker and drop anywhere) with a per-file batch report, covered by DocumentsScreen.upload.test.tsx, with dragDropEnabled false in tauri.conf.json. The user's tauri:dev hand check confirms drops arrive and PDFs preview. Every check under *How to verify* passes its bar.

**Depends on** — Save Unlinked uploads and refuse their duplicates, Add Documents page with filter column and grid

**Guards**

- g3: only dragDropEnabled is added to the window object; csp and devCsp untouched, so csp.rs passes unchanged.
- g1: size limit and duplicate check stay in Rust; the UI only reports the kinds Rust returns.
- g2: no new command; attach_document exists.
- g4: contract.ts changes only the AttachDocumentHeaders type (entityKind/entityId optional); no command, argument key or ERROR_KINDS change, so contract.test.ts stays green.
- g5: no Rust source changes; tauri.conf.json only.

**Rollback** — Remove the upload UI and the dragDropEnabled line. Documents uploaded meanwhile stay valid and visible.

<details><summary>Reference — full rubric</summary>

**files-upload-one-by-one** (min 8) — A batch sends files one after another with callRaw('attach_document'), a refused or unreadable file never stops the next one, and browse_documents is called once after the whole batch.

Pass:
- In ui/src/screens/DocumentsScreen.upload.test.tsx, a three-file drop whose second callRaw rejects still calls callRaw for the third file, and the report shows 2 saved and 1 refused.
- A test asserts the second callRaw starts only after the first resolves (calls are sequential, not Promise.all).
- A file whose arrayBuffer() rejects is reported as unreadable and callRaw is never called for it.
- browse_documents is called exactly once after the batch finishes, not once per file.

Fails when:
- Files are sent with Promise.all, so the first rejection skips the report for the rest and later saves are not listed.
- browse_documents is called after every file, so a 40-file drop issues 40 refreshes and the grid flickers.
- The arrayBuffer read happens outside the per-file try, so one unreadable file aborts the batch.

**record-headers-only-for-record-filter** (min 8) — With a record filter active, each upload sends that record's entityKind and entityId; with All, Unlinked only or a search, the headers object has no entityKind or entityId keys at all; byteLength and percent-encoded fileName are always sent.

Pass:
- A test with no record filter asserts that the headers object passed to callRaw has no own property entityKind or entityId (`Object.keys(headers)`), not a key set to undefined.
- A test with a property filter asserts entityKind "property" and entityId equal to that property's id as a string.
- byteLength equals String(bytes.byteLength) and fileName equals encodeURIComponent(file.name).
- AttachDocumentHeaders in ui/src/ipc/contract.ts declares entityKind and entityId as optional; `cd ui && npm run typecheck` passes and DocumentsPanel's record uploads are unchanged.

Fails when:
- The headers are built as { entityKind: filter?.kind, entityId: filter && String(filter.id), … }; callRaw spreads them into the request headers and the browser sends the text "undefined", which Rust refuses as Validation for every Unlinked file.
- A search with a record selected underneath drops the record headers, so files dropped while filtering a property are saved Unlinked.

**batch-report-and-see-existing** (min 7) — The report shows how many files were saved and one row per refused file with its name and reason (too large, already stored, unreadable, or the refusal message); an already-stored row has See existing, which clears the filter, waits for the refreshed grid, then scrolls to and highlights the tile with that existingDocumentId.

Pass:
- A test where callRaw rejects with { kind: "DocumentAlreadyStored", message: …, existingDocumentId: 7 } shows a row with the file name, an 'already stored' reason and a See existing button.
- Clicking See existing calls browse_documents with no record and unlinkedOnly false, and after it resolves the tile for document 7 carries the highlight class and scrollIntoView was called on it.
- A DocumentTooLarge rejection shows a 'too large' reason; any other kind shows the message returned by Rust.
- ui/src/styles/components/batch-upload-report.css exists and is imported once in ui/src/styles/index.css.

Fails when:
- See existing scrolls before the cleared-filter browse_documents reply arrives, so the tile is not in the DOM yet and nothing is highlighted.
- Every refusal shows the same generic 'could not upload' text, so the landlord cannot tell a duplicate from a too-large file.
- existingDocumentId is read from error.message by parsing digits instead of from the field.

**rust-decides-refusals** (min 7) — The upload UI never decides that a file is too large or already stored itself; it only reports the error kinds attach_document returns.

Pass:
- `grep -rnE "25 \* 1024|26214400|crypto\.subtle" ui/src/screens` finds nothing in the new upload code.
- A test feeds a file larger than 25 MB to a mocked callRaw that resolves, and the file is reported as saved (the UI did not pre-refuse it).
- The too-large reason appears only when callRaw rejects with kind "DocumentTooLarge" (the ErrorKind already in src-tauri/src/error.rs).

Fails when:
- The UI skips files over 25 MB before sending to save bandwidth, so the limit now lives in two places and the report wording differs from Rust's.
- The UI hashes files with crypto.subtle to detect duplicates within a batch, which cannot match the vault's keyed HMAC address and disagrees with Rust.

**drop-anywhere-and-window-config** (min 7) — Files dropped anywhere on the Documents page are accepted because dragover is prevented at page level, and tauri.conf.json turns off native drag-and-drop on the main window without touching the security block.

Pass:
- A test fires dragOver on the page root (not on the grid) and asserts the event's defaultPrevented is true; a drop on the filter column area uploads the files.
- src-tauri/tauri.conf.json app.windows[0] (label "main") has "dragDropEnabled": false, and `git diff src-tauri/tauri.conf.json` touches no line under "security".
- A drop carrying no files (e.g. dragged text) starts no upload and shows no report.

Fails when:
- dragover is not prevented, so the web view navigates to the dropped file instead of firing drop.
- The drop handler is on the grid element only, so dropping on the filter column or an empty page does nothing.
- dragDropEnabled is added at app level instead of inside the window object, so Tauri ignores it and drops never reach the page.

Healer hint: If Unlinked uploads all come back as Validation, the headers object carries entityKind/entityId keys set to undefined; build it conditionally so those keys are absent and make them optional in AttachDocumentHeaders in contract.ts.

</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Document aggregate in core | present: document.rs has Document{id,file:DocumentFile{blob_address,size,mime,original_name,viewable_kind},added_at,links}; attach(...,link) takes exactly one link (:135); restore/into_parts, remove_links_to, has_links, is_linked_to. No name, note, add-link or zero-link constructor. | crates/rentbook-core/src/documents/domain/document.rs | Add display name + optional note (max length) to DocumentFile/DocumentParts, an Unlinked constructor, link/unlink skipping duplicates, rename refusing empty; new DocumentsError variants in domain/errors.rs (today: TooLarge, EmptyName, UnknownEntityKind, InvalidBlobAddress). |
| needs: INV numbering | present: inv_d2-d5 used (d4/d5 at use_cases.rs:219-285 and src-tauri/tests/documents_commands.rs:349-375); security up to inv_s21; INV-D1 reserved. | crates/rentbook-core/src/documents/application/use_cases.rs | New rules inv_d6_ onward, security inv_s22_ onward; rewrite inv_d5 tests (core :241-285, commands :365) to keep-as-Unlinked. |
| guard g9: INV-id tests and invented fixtures | decisions.md horizon 1 requires an INV-id-named test per invariant and invented fixture data. | docs/roadmaps/rentbook/decisions.md | Every new rule (duplicate refused, rename, note limit, roll-up, merge migration) gets an inv_d*/inv_s* test with invented data. |
| needs: DocumentRepository port | present but narrow: ports.rs has next_id, get, save (upsert incl links), delete, list_for(kind,id) direct only, address_in_use(bool). No find-by-address id, list all, unlinked, search, roll-up or counts. | crates/rentbook-core/src/documents/application/ports.rs | Add find_by_address, a filtered list (search, unlinked-only, link set) and counts; implement in SqliteDocumentRepository AND the InMemory Stage impl (core unit_of_work.rs:567-608). |
| needs: roll-up queries | present via ports: PropertyRepository::get -> Property.units() (property.rs:87); LeaseRepository::leases_on_unit(UnitId) (leasing ports.rs:19). | crates/rentbook-core/src/leasing/application/ports.rs | Roll-up as a core use case: property's units, leases_on_unit for each, build the link set for one filtered query. tx.documents() already gives Property/Lease repos; no new UoW accessor. |
| needs: UnitOfWork documents accessor | present: UnitOfWorkTransaction::documents() returns (&mut DocumentRepository, &PropertyRepository, &LeaseRepository, &TenantRepository) (core unit_of_work.rs:71-77, store unit_of_work.rs:114-123). | crates/rentbook-core/src/application/unit_of_work.rs | Reuse for existence checks and roll-up; each file in a batch is its own on_documents run so a bad file never rolls back good ones. |
| needs: SqliteDocumentRepository | present: writes documents_document (id, blob_address, size, mime, original_name, added_at, viewable_kind) upsert, links delete+reinsert in a savepoint (:147-178); linked_to loads documents one by one (N+1). | crates/rentbook-store/src/document_repository.rs | Add name and note columns to row/load/write; filtered list and counts as set-based SQL. |
| needs: migration registration | present: static MIGRATIONS: [Migration; 8] in migrations/mod.rs:3 (versions 2-9 via include_str!); vault runs each as execute_batch in its own transaction with its schema_migrations row (rentbook-vault/src/migrations/mod.rs:74-80). | crates/rentbook-store/src/migrations/mod.rs | Add src/migrations/0010_*.sql, array becomes [Migration; 9]; merge must be pure SQL, atomic. |
| conflict: migrations folder path | Migrations live at crates/rentbook-store/src/migrations/ (0002-0009), not crates/rentbook-store/migrations/. | crates/rentbook-store/src/migrations/0008_documents.sql | Use src/migrations/0010_*.sql. |
| needs: schema for merge migration 0010 | present: 0008 created documents_document with non-unique index documents_document_by_blob, and documents_link(document_id, entity_kind, entity_id) with no PK/FK/unique (0008_documents.sql:11-19); bundled SQLCipher supports window functions. | crates/rentbook-store/src/migrations/0008_documents.sql | 0010: repoint links to survivor (oldest added_at, then lowest id), de-dup links, delete losers, add name (default original_name) and note columns, replace blob index with UNIQUE; consider UNIQUE(document_id, entity_kind, entity_id) on links. |
| needs: old-vault migration test pattern | present: store tests documents_migration.rs and release_unstarted_holds_migration.rs build a vault with confirm_setup_with(..., &migrations()[..N]) (through 0009 = [..8]), insert raw rows, reopen with unlock_with_password_with(..., migrations()), check schema_migrations and export/import round-trip. | crates/rentbook-store/tests/documents_migration.rs | New test file (e.g. dedupe_documents_migration.rs): 0009 vault with duplicate addresses; assert survivor, union of links, oldest name, duplicate insert refused, second unlock idempotent, export/import works. |
| needs: blob store put/remove | present: Blobs::put (blob_store.rs:42) computes HMAC address, returns early if file exists; remove ignores NotFound; address_of is private. | crates/rentbook-vault/src/blob_store.rs | Already-stored: put (no-op if exists), look up address in DB, refuse with existing id. Optionally make address_of public inside rentbook-vault (g7). |
| needs: attach command flow | present: attach_document_in (commands/documents.rs:116-152) size check, link check in one UoW run, blobs.put, save in second run; delete_document_in removes blob after commit best-effort; failure after put leaves an orphan blob. | src-tauri/src/commands/documents.rs | Per file: size check, put, check address unused, save in one run. Delete everywhere: unconditional blob remove after commit (address unique); simplify INV-D4 refcount safely. |
| needs: raw-body upload contract | present: read_upload (documents.rs:92-113) requires InvokeBody::Raw + headers entityKind, entityId, fileName (percent-encoded), mime, byteLength; mismatch -> Validation. callRaw (ui/src/ipc/invoke.ts:28-40) typed only for 'attach_document'. | ui/src/ipc/invoke.ts | One IPC body = one file; batch = per-file raw invokes; Unlinked upload needs optional entityKind/entityId headers or a new command; widen RawCall type. Batch report built from per-file results. |
| needs: ErrorKinds for new refusals | present: ErrorKind (src-tauri/src/error.rs:10-69) has DocumentTooLarge, DocumentNotViewable, DocumentFileMissing, UnknownLinkedEntity, DocumentNotFound; CommandError is {kind,message} only; refusal texts tested id-free (documents_commands.rs:390). | src-tauri/src/error.rs | Already-stored + existing id: per-file result DTO (e.g. {status:'alreadyStored', existingId}); new ErrorKinds (DocumentAlreadyStored, EmptyDocumentName, NoteTooLong) mirrored in ERROR_KINDS in contract.ts. |
| guard g2: command registry and count | 36 commands synced across build.rs COMMANDS (:1-38), lib.rs generate_handler! (:34-71), capabilities/default.json; tests/commands.rs:671 asserts 36. | src-tauri/tests/commands.rs | Every new/removed command updates all three places and the count in the same phase. |
| guard g4: UI contract parity | contract.ts Commands map (:342-348), COMMAND_ARG_KEYS (:390-393), ERROR_KINDS (:11-69) checked by contract.test.ts against lib.rs and error.rs. | ui/src/ipc/contract.ts | Each new command needs a Commands entry and camelCase arg keys; each new ErrorKind added to ERROR_KINDS in the same phase as the Rust change. |
| guard g3: CSP pinned | csp.rs pins csp/devCsp (blob: in img-src and frame-src only); tauri.conf.json app.windows[0] has label,title,width,height, no dragDropEnabled. | src-tauri/tauri.conf.json | Add "dragDropEnabled": false to the window object; do not touch security block; blob: <img> thumbnails already allowed. |
| needs: lease discard path | present: discard_lease_in (commands/leases.rs:293-307) calls remove_lease_documents in the same on_leases run, removes released blobs after commit; remove_lease_documents (use_cases.rs:49-71) deletes docs left without links. | src-tauri/src/commands/leases.rs | Change it to save unlinked documents and keep them (rename unlink_lease_documents), return no addresses; simplify discard_lease_in; update doc comment leases.rs:290-292; rewrite inv_d5 tests. |
| conflict: INV-S19 and inv_d4 tests assume duplicate Documents | documents_commands.rs:297-305 (inv_s19) attaches same PNG to tenant and property expecting two ids, one blob; inv_d4 (core :219-239, commands :349-363) and inv_d5_lease_documents_sharing_one_blob (core :274-285) also create two documents with one address. | src-tauri/tests/documents_commands.rs | Rewrite: second upload refused as already stored, one blob kept; record supersession in decisions.md with the INV-D5 reversal. |
| needs: list DTOs for record checklist | present: list_properties -> PropertyDto{id,address,units}; list_tenants -> TenantDto; list_leases -> LeaseRowDto{id,unit_id,tenant_ids,start,end,...} without labels; UI builds labels in ui/src/screens/leaseDisplay.ts. | src-tauri/src/commands/leases.rs | Link to… checklist (k of n) and filter column counts come from a new Rust record-options command (label + count per record), not React combining lists (g1). |
| needs: DocumentDto shape | present: DocumentDto{id, originalName, size, addedAt, viewableMime} (documents.rs:24-32, contract.ts:243-249); no name/note/links; documents_commands.rs:276 pins JSON keys. | src-tauri/src/commands/documents.rs | Extend (name, note, links with kind/id/label) or add a gallery DTO; update key-pinning test and DocumentsPanel/DocumentViewer types together. |
| needs: shared DocumentsPanel | present: DocumentsPanel.tsx (157 lines) {call, callRaw, entityKind, entityId, onRefusal}; single-file input; delete with confirm; opens DocumentViewer; used by LeaseDetail.tsx:242, PropertiesScreen.tsx:283 (property+unit), TenantsScreen.tsx:159. | ui/src/screens/DocumentsPanel.tsx | Delete -> Unlink, add multiple + batch report, add Link existing… picker; update DocumentsPanel.test.tsx and entry-point tests. |
| needs: DocumentViewer reuse | present: DocumentViewer.tsx fetches view_document, builds blob: URL, revokes on unmount, <img> or <iframe>. | ui/src/screens/DocumentViewer.tsx | Reuse fetch->blob->revoke as a hook for lightbox and thumbnails; cap concurrent loads; never call view_document for non-viewable tiles. |
| needs: Sidebar and Shell page registration | present: Sidebar.tsx PAGES = Overview, Properties, Tenants, Leases, Arrears with ICONS; ShellScreen renders pages conditionally; ShellScreen.test.tsx:9 hard-codes PAGES. | ui/src/screens/Sidebar.tsx | Add Documents to PAGES/ICONS, render DocumentsScreen in ShellScreen, update ShellScreen.test.tsx. |
| needs: modal component | missing: no modal component; only SlideOver.tsx (role=dialog); TenantPicker.tsx is a tenant-only checklist. | ui/src/screens/SlideOver.tsx | Link to… modal and lightbox need a new modal component with CSS under styles/components/ and Vitest tests; TenantPicker is a pattern for the searchable checklist. |
| needs: styles layout | present: styles/index.css imports tokens, base, components/*.css (incl components/documents.css) and one screens/*.css per screen. | ui/src/styles/index.css | Add styles/screens/documents.css for the Gallery, import in index.css; panel changes in components/documents.css; modal/lightbox CSS in components/. |
| needs: InMemory unit of work parity | present: InMemoryUnitOfWork stages documents in Stage<DocumentId, Document> with linear scans (unit_of_work.rs:567-608); core tests run on it. | crates/rentbook-core/src/application/unit_of_work.rs | Each new port method needs an in-memory impl matching SQLite, incl duplicate-address refusal. |
| needs: export/import still works after 0010 | present: snapshot carries the DB, refuses manifests listing blob addresses (snapshot.rs:92-93); documents_migration.rs:40 tests export/import; documents-in-export deferred. | crates/rentbook-vault/src/snapshot.rs | 0010 test also exports+imports a merged vault; do not add blobs to export. |
| guard g1: UI computes nothing | UI already derives unit/lease labels in leaseDisplay.ts; task adds counts, roll-up, search, k-of-n. | ui/src/screens/leaseDisplay.ts | Every filter result, count, roll-up set and k-of-n comes from Rust commands with command tests in documents_commands.rs; React only renders. |
| guard g7: core dependencies | rentbook-core deps only thiserror and time; BlobAddress in core, hashing/encryption in rentbook-vault. | crates/rentbook-core/src/documents/domain/document.rs | Duplicate detection in core uses BlobAddress equality via the port; HMAC stays in vault; name/note limits plain Rust in core. |
| guard g6: gates per phase | Each phase must pass cargo build/test/clippy/fmt and ui typecheck/vitest/build; DocumentDto, command or migration-array changes break several crates at once. | docs/roadmaps/rentbook/decisions.md | Order: core domain+port (with InMemory), then store+0010, then Tauri commands+registry+count+contract.ts together, then UI; each phase green on its own. |

## Repo guards this plan works under

| Guard | What it enforces | Where defined | Phases |
|---|---|---|---|
| g1 | All domain rules, persistence, crypto and Drive traffic live in the Rust core; the UI must never compute balances or touch keys and only displays what the core returns. | docs/adr/0001-tauri-rust-core.md | 1, 2, 3, 4, 5 |
| g2 | build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json must match, and the declared command count must equal exactly 36 (line 671); new commands must update all of them and the count. | src-tauri/tests/commands.rs | 1, 3, 4, 5 |
| g3 | tauri.conf.json csp and devCsp must equal pinned strings exactly (blob: only in img-src and frame-src). | src-tauri/tests/csp.rs | 4, 5 |
| g4 | Every command in contract.ts must be registered in lib.rs and only those; argument keys must match Rust parameter names, camelCased; ERROR_KINDS must match the ErrorKind enum in error.rs. | ui/src/ipc/contract.test.ts | 1, 2, 3, 4, 5 |
| g5 | #![forbid(unsafe_code)] in every crate. | crates/*/src/lib.rs, src-tauri/src/lib.rs | 1, 2, 3, 5 |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass, plus ui typecheck, vitest and build. | docs/roadmaps/rentbook/decisions.md (horizon 1 gates) | 1, 2, 4 |
| g7 | rentbook-core normal deps are only thiserror and time; no app-shell, storage, network or crypto deps. | crates/rentbook-core/Cargo.toml / lib.rs doc | 1, 2 |
| g8 | Leases never end automatically. | docs/adr/0002-leases-never-end-automatically.md | 2 |
| g9 | Every in-scope invariant gets a unit test named with its INV id (inv_d*/inv_s*), and test fixtures use invented data only. | docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 2, 3 |

## Out of scope

- Documents in encrypted export/import — binding must-do kept for the backup-screen horizon. (out of scope)
- Export, import-at-setup and change-password screens — backup-screen horizon. (out of scope)
- Links to Expenses or Deductions — deferred by the user. (out of scope)
- Document types or categories — deferred by the user. (out of scope)
- Date-added filter or sort — deferred by the user. (out of scope)
- Guarantee documents, link role column, INV-D1 claims — later slice. (out of scope)
- Blob garbage collection of orphan files — separate maintenance concern. (out of scope)
- Thumbnail generation or caching in Rust — scaled blob: images suffice. (out of scope)
- Previewing types other than images and PDFs — horizon 21 decision. (out of scope)
- Undo or trash for Delete everywhere — not in the agreed design. (out of scope)
- Drag cards onto records and table layout — rejected prototype variants. (out of scope)
- Hand checks of h11-h15 lease flows — user's own check. (out of scope)
- Cloud sync, OCR — not in this slice. (out of scope)
- Refreshing Overview/Arrears after document changes — documents do not affect money views. (out of scope)
- Selection tray with Select all, Clear and Delete everywhere for ticked files on the Documents page. Held for the next horizon to keep this one at 5 phases; a per-tile Delete covers single files meanwhile. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Link to... modal with a searchable record checklist and 'already on k of n', plus a link_documents command linking many Documents to many records (duplicate Link is a no-op). Held: needs a new modal component and must land after the record-panel Unlink change, because it first gives a Document more than one Link. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Record Documents tab: replace Delete with Unlink (unlink_document command plus DocumentsPanel change). Fails gate 2 now: no phase here gives a Document more than one Link, so Delete still removes only that record's single Document. Must land before or with link_documents and migration 0010. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Record panel rework: multi-file pick with a batch report and a 'Link existing...' picker on DocumentsPanel. Deferred by the user's priority (Gallery first). Fails gate 2. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Migration 0010 merging Documents that share one blob address into the oldest (union of Links), then UNIQUE on blob_address, with an old-vault test. Fails gate 2: from phase 0 no new duplicate can be created and the blob reference-count check keeps shared blobs safe. Must follow the record-panel Unlink change. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Simplify the blob reference-count check (INV-D4) on delete. Depends on migration 0010. Fails gate 2. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Display name, note and rename (columns, empty-name refusal, note max length, originalName fixed) and search over name and note. Held with the lightbox; search covers the original file name until then. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Lightbox on the Documents page (preview, previous/next, rename, note, link chips with unlink, + Link to..., Delete everywhere). Depends on rename/note and link_documents; existing DocumentViewer used meanwhile. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Discarding a draft lease keeps its documents as Unlinked (reverses horizon 21 INV-D5, rewrites inv_d5 tests, simplifies discard_lease_in). Not needed by the Gallery slice; fails gate 2 here. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward
- Refusing already-stored bytes on record uploads too (record tabs and drops onto a record filter). Held until 'Link existing…' and link_documents land, so the same file can still go on two records meanwhile; migration 0010 folds the copies made until then. — held for the next Planning Horizon to keep this one small and reviewable; the Planning Brief and project memory carry the context forward

## Success criteria

- attach_document saves an Unlinked document when sent no record, and refuses an Unlinked re-upload of stored bytes as already stored, naming the existing document.
- Uploads to a record behave exactly as before this horizon.
- Rust filters documents by name search, Unlinked only, or one record with roll-up (property includes its units and their leases; tenants direct only) and returns per-record, Unlinked and total counts.
- A browse_documents command is registered (command count 37) and mirrored in contract.ts.
- A Documents page in the sidebar shows the filter column with counts and a thumbnail grid; off-screen thumbnails are released from memory.
- Each tile has a Delete that asks first and uses the existing delete_document.
- Batch upload by file picker and drop anywhere saves each file on its own, links to the active record filter when there is one, and shows a per-file report with 'See existing' for already stored files.
- dragDropEnabled is false in tauri.conf.json; the security block is unchanged.
- Every new rule has an inv_d* test with invented data, and all repo gates pass.
- The user's tauri:dev hand check confirms HTML5 drops arrive and PDFs preview from blob: URLs, closing the horizon 21 open question.
- Save Unlinked uploads and refuse their duplicates: attach_document saves an Unlinked document when no record headers are sent and refuses an Unlinked re-upload of stored bytes with DocumentAlreadyStored plus existingDocumentId, while record uploads behave as before; inv_d6, inv_d7 and the existing inv_s19, inv_d4 and inv_d5 tests pass.
- Add Documents filter with record roll-up and counts: A core browse-documents use case returning the matching Documents and the rolled-up per-record, Unlinked and total counts, on both in-memory and SQLite repositories, with inv_d8, inv_d9 and inv_d10 passing.
- Add a browse command for the Documents page: The browse_documents command, registered (count 37), mirrored in contract.ts, and covered by command tests for roll-up, search, Unlinked only and counts.
- Add Documents page with filter column and grid: A Documents sidebar page showing the Rust-supplied filter column with counts, a lazily loaded thumbnail grid that frees off-screen thumbnails, and a per-tile Delete, covered by DocumentsScreen.test.tsx with invoke mocked.
- Add Batch upload by file picker and drop: Batch upload on the Documents page (file picker and drop anywhere) with a per-file batch report, covered by DocumentsScreen.upload.test.tsx, with dragDropEnabled false in tauri.conf.json. The user's tauri:dev hand check confirms drops arrive and PDFs preview.

## Candid review

- Round 1: **Rethink**. Biggest worry: refusing already-stored files on record-tab uploads, while "Link existing…" was deferred, would stop one file going on two records. Size check over: thumbnails never released (~500 × 3 MB ≈ 1.5 GB vs ~1–2 GB WebContent).
- User chose: change along the simpler path (refusal only for Unlinked uploads; release off-screen thumbnails) and add a per-tile Delete.
- Round 2 (final): **Go**. Biggest worry: thumbnail memory is capped by tile count — ~54 visible tiles × ~4 MB ≈ 216 MB typical, 1.35 GB worst case at 25 MB each.
  - Thumbnails in view: 54 × 4 MB ≈ 216 MB (worst 1.35 GB) vs ~1–2 GB — ok
  - Upload in flight: 1 × 25 MB + 1 copy ≈ 50 MB vs ~1–2 GB — ok
  - browse_documents response: ~2,000 × 200 B ≈ 400 KB vs many MB — ok
- Round-2 fixes applied: success definition narrowed to this slice; record-existence check stays before the blob write; `find_by_address` returns the oldest copy; tile Delete wording.

## Alignment preview

One redirect (the Rethink above). User accepted the second preview with "Build the full roadmap".

## Quality gate

Full path. Critic: no blockers; 3 major issues, all healed directly by the orchestrator (small wording/file-list fixes, no phase added or removed): phase 1 cut to 10 files (store test moved to phase 2, use case extended in place instead of a new export, boilerplate value-hop bullets removed); guard notes corrected on phases 2 and 5; the tauri:dev hand check moved from deferred into phase 5's closing verification, and a contradicting assumption reworded. Minor fixes taken too: unknown recordId → empty result with zero counts; stray ShellScreen.tsx removed from phase 5. No verification call ran. Accepted debt: 0. Citations: 30 confirmed. Repo: 8 files added, 50 ruled out, 8 dropping hops fixed.

## Cost

Agent calls: memory brief, Stage 1, Discovery, Stage 3, candid ×2, next-horizon brief, Stage 4, critic = 9 (budget 9–11). The healer ran in the orchestrator, not as a call.

## Full analysis

Domain shape: **business** — The objective models rules a landlord recognises: one Document per file, many Links, Unlink versus Delete, Unlinked documents, roll-up from a property to its units and leases, and draft-lease discard keeping documents.

| Term | Meaning |
|---|---|
| Document | One stored file kept once however many records it is linked to; the exact same file is never two documents; it has a name, an optional note and an unchangeable original file name. |
| Link | A connection between a Document and one property, unit, lease or tenant; removing one never deletes the Document. |
| Unlinked document | A Document with no Links, where bulk uploads and documents freed by unlinking or draft-lease discard end up. |
| Unlink | Removing one Link from a Document; the only removal action on a record's Documents tab. |
| Delete everywhere | Removing a Document, all its Links and its stored file; only on the Documents screen. |
| Batch upload | Saving many files in one action; good files are saved and each refused file is reported with its reason. |
| Already stored | The per-file refusal when uploaded bytes match an existing Document's content address, pointing to that Document. |
| Record filter (roll-up) | Showing one record's Documents, where a property includes its units' and leases' and a unit includes its leases'; tenants and record tabs are direct only. |

**Assumptions**

- confirmed: Documents screen is built before the backup-screen horizon; documents-in-export must-do stays open.
- confirmed: Files dropped while a record filter is active are linked to that record; otherwise Unlinked.
- confirmed: Discarding a draft lease keeps its documents as Unlinked (replaces horizon 21 INV-D5 deletion).
- confirmed: Existing Documents sharing one blob address are merged by migration into the oldest (oldest name, union of links).
- confirmed: Hand check at the end of this horizon covers old and new document features and closes the horizon 21 open question.
- confirmed: The h11-h15 lease-flow hand check stays the user's own, outside this horizon.
- Horizon 21's Document aggregate, EntityKind, SqliteDocumentRepository on migration 0008, vault blob store and attach/list/view/delete commands are extended, not rebuilt; next store migration is 0010.
- Uniqueness is the existing HMAC-SHA256 blob address; identical bytes with different names are the same file.
- A duplicate dropped while a record filter is active behaves like a record upload today (a second Document sharing the blob); refusing it waits for 'Link existing…' next horizon.
- Oldest in the merge means smallest addedAt, then lowest id.
- Rename changes only the display name; originalName immutable; name and note searched case-insensitively; Rust enforces length limits.
- Roll-up: property -> its units -> leases on those units; tenants never included by roll-up, tenant filter never pulls in leases.
- Thumbnails are the decrypted image scaled via blob: URL; no thumbnail generation in Rust; PDFs/other types show a placeholder in the grid.
- The 'already on k of n' figure and the record checklist come from Rust-supplied data.
- The lightbox and Link to… are modals on the Documents page, not slide-over panels.
- attach_document may be kept or replaced by the batch command if the command count and callers are updated.
- Upload keeps horizon 21's raw-body plus byteLength pattern, once per file within a batch.
- Deferred to the next horizon by the user's plan choice: refusing duplicates on record uploads, migration 0010, rename/note, Link to many, lightbox, selection tray, Unlink on record tabs, draft-discard keeping documents.

**Risks**

- Reverses horizon 21 INV-D5; decisions.md must record the supersession and inv_d5 tests must be rewritten, not deleted.
- UI never computes: counts, roll-up, search and k-of-n could drift into React; they must come from Rust.
- Documents still not in encrypted export/import; richer archive cannot be backed up until the backup horizon.
- Merge migration bugs would lose links or documents in a real vault with no undo; only old-vault tests guard it.
- INV-D4 blob refcount logic becomes dead once address is unique; simplify without ever removing a blob another row needs.
- Batch partial success across blob store and DB can leave orphan blobs; each file must be its own unit of work.
- Memory and IPC load from many 25 MB files and full-image thumbnails; needs lazy loading, URL revocation and capped concurrent loads.
- dragDropEnabled false must really deliver HTML5 File drops in WKWebView; only the hand check proves it.
- PDF in WKWebView from blob: URL is unconfirmed; if it fails, Rust marks PDFs not viewable.
- CSP pinned by csp.rs must not be loosened.
- No Tauri plugins: file input and HTML5 drop only.
- New refusals need ErrorKinds or redacted Domain errors, id-free except the existing-document reference.
- Scope is large; phases must each be verifiable on their own.
