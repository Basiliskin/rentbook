# Horizon 23 — Link existing documents (Rentbook)

*A horizon is one planned round of work. This file is the readable version of the `.json` next to it.*

## 🎯 What are we trying to achieve?

The landlord can connect a document that is already stored to any property, unit, lease or tenant, and disconnect it again without deleting it. This works from the Documents page and from the Documents tab on each record. The exact same file is only ever stored once: uploading it again connects the stored one, and old copies are merged.

## 🧠 Why does this change need to happen?

Today a stored file can only reach another record by uploading it again, which makes a second copy. Delete on a record tab removes the whole file, and discarding a draft lease deletes the files filed only under it. Once files can be shared between records, both of those would destroy files the landlord meant to keep, so they change first.

## At a glance

- **Phases:** 6
- **Complexity:** High (one change cannot be undone, and four phases touch Rust and the UI together)
- **Main risk:** merging old copies changes the real vault for good, and runs by itself at the next unlock. Copy the vault folder first.
- **Target:** no Link or file is lost, and every file has exactly one Document
- **Testing focus:** nothing lost when merging, unlinking or discarding; the same rules on the in-memory and SQLite repositories; clear messages to the landlord

## Order of work

```
Phase 1 — Change draft discard to keep its documents
        ↓  (shared files must survive a discard, and Unlink must replace Delete, before files are shared)
Phase 2 — Replace Delete with Unlink on record tabs
        ↓  (record tabs can now remove a file safely, so uploads may start sharing it)
Phase 3 — Change record uploads to link stored files
        ↓  (uploads no longer make copies, so the database can forbid them)
Phase 4 — Remove duplicate documents and block new ones
        ↓  (each file now has one entry, so the picker shows no duplicates)
Phase 5 — Add Link existing to record tabs
        ↓  (the link command exists, so the Documents page can use it)
Phase 6 — Add Link to on the Documents page
```

```mermaid
graph TD
  P1["Change draft discard to keep its documents (keep-documents-on-draft-discard)"]
  P2["Replace Delete with Unlink on record tabs (unlink-on-record-tabs)"]
  P3["Change record uploads to link stored files (link-stored-file-on-record-upload)"]
  P4["Remove duplicate documents and block new ones (merge-duplicate-documents)"]
  P5["Add Link existing to record tabs (link-existing-from-record-tabs)"]
  P6["Add Link to on the Documents page (link-from-documents-page)"]
  P1 --> P3
  P2 --> P3
  P2 --> P4
  P3 --> P4
  P1 --> P5
  P2 --> P5
  P3 --> P5
  P2 --> P6
  P5 --> P6
```

## Implementation plan

### Phase 1 — Change draft discard to keep its documents

Technical ID: `keep-documents-on-draft-discard` · Documents · cross-cutting · small blast radius (how much it touches)

**Goal** — Discarding a draft lease removes only the Links to that lease. Every Document stays, and one left with no Links becomes an Unlinked document that still opens. Result: Discarding a draft lease leaves its Documents stored, viewable and listed as Unlinked, proven by the rewritten inv_d5 tests.

**Why** — Today, discarding a draft lease deletes any file that was filed only under that lease. Once stored files can be linked to leases, that would silently destroy files the landlord meant to keep. This is one small slice across the core rule and the discard command, so it is one phase.

**Changes**

- Change remove_lease_documents to remove the Links to the lease and save each Document, never delete one, and return nothing instead of a list of blob addresses (a blob is the encrypted file on disk)
- Remove the blob-deletion loop from discard_lease_in and switch it from with_store_and_blobs to with_store; keep the Link removal in the same transaction as the discard so a later lease reusing the id inherits no documents
- Update the doc comments on both functions to the new rule
- Rewrite the core tests inv_d5_discarded_lease_leaves_no_dangling_document and inv_d5_lease_documents_sharing_one_blob_release_it_once: the Document stays, has no Link to the lease, and keeps its other Links. Rewrite the second one so it no longer stores two Documents for one file, because the next uploads change forbids that
- Rewrite the command test inv_d5_discarding_a_draft_lease_removes_its_documents_and_their_file: after the discard the Document is listed by the Unlinked filter, its blob file exists and view_document returns its bytes

**Files / areas**

- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `src-tauri/src/commands/leases.rs`
- `src-tauri/tests/documents_commands.rs`

**How to verify**

- **The file survives and still opens** — The command test whose name starts with inv_d5 in src-tauri/tests/documents_commands.rs attaches a viewable file to a draft lease only, calls discard_lease_in, and passes
- **Only the discarded lease's Link is removed** — A core inv_d5 test discards lease 1 with a Document linked to lease 1 and tenant 1, and asserts the remaining links equal exactly the tenant Link
- **The discard and the unlinking succeed or fail together** — In discard_lease_in, the calls that discard the lease and remove its Links are inside the same on_leases closure
- **The rule stays in the core and no blob code is left behind** — remove_lease_documents in rentbook-core returns Result<(), AppError> and contains no call to documents.delete or address_in_use

**Done when** — Discarding a draft lease leaves its Documents stored, viewable and listed as Unlinked, proven by the rewritten inv_d5 tests, and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards** (rules the repo enforces)

- g5: no unsafe code is added.
- g6: all Rust gates (build, test, clippy with -D warnings, fmt) and ui gates (typecheck, vitest, build) pass before the phase is done.
- g7: only plain Rust is added to rentbook-core; no new dependency and no hashing there.
- g9: the rewritten tests keep their inv_d5 prefix and use invented data.

**Rollback** — Revert the commit; no schema change. Documents already kept as Unlinked stay and can be deleted on the Documents page.

<details><summary>Reference: full rubric</summary>

| Check | Must be true | Pass criteria | Failure examples | Min score |
|---|---|---|---|---|
| The file survives and still opens | After a draft lease is discarded, a file that was filed only under it must still be stored, listed and readable. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | The command test whose name starts with inv_d5 in src-tauri/tests/documents_commands.rs attaches a viewable file to a draft lease only, calls discard_lease_in, and passes<br>That test checks three things after the discard: browse_documents_in with unlinked_only = true returns the same document id, blob_files() still has one file, and view_document_in returns the original bytes<br>The same or a neighbouring test covers two documents on one draft lease, and both are still listed afterwards | The test only asserts that the lease's list is empty, so it would also pass if the document had been deleted<br>The database row is kept but the old blob-removal loop still runs, so the document is listed but opening it says the file is not available | 8 |
| Only the discarded lease's Link is removed | Discarding must remove the Link to that lease from every Document and change nothing else about those Documents. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | A core inv_d5 test discards lease 1 with a Document linked to lease 1 and tenant 1, and asserts the remaining links equal exactly the tenant Link<br>A test shows that a Document linked to another lease, or to a tenant, property or unit with the same number as the discarded lease, keeps that Link<br>Both core inv_d5 tests still exist with their inv_d5 prefix and assert Documents are kept; neither asserts a released blob address<br>The rewritten test that used to attach the same bytes to one lease twice does not need two Documents on one blob to pass, because the later record-upload phase makes that impossible | Links are matched by id only, so discarding lease 1 also unfiles the Document from tenant 1<br>The second inv_d5 test is deleted because it no longer makes sense as written, instead of being rewritten | 8 |
| The discard and the unlinking succeed or fail together | Removing the lease and removing its Links must be one database transaction, so a later lease that reuses the id starts with no documents. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | In discard_lease_in, the calls that discard the lease and remove its Links are inside the same on_leases closure<br>A test discards a draft lease with a document, drafts a new lease that gets the same id, and list_documents_in for that lease returns an empty list<br>A refused discard (for example, a lease that is already signed) leaves its document linked to the lease, shown by a test | The Links are removed in a second store call after the discard commits, so a failure between the two leaves the old Link for the next lease with that id<br>The refused-discard case is assumed and never tested | 8 |
| The rule stays in the core and no blob code is left behind | The keep-the-Document rule must live in rentbook-core, and the discard command must no longer know about blob files. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | remove_lease_documents in rentbook-core returns Result<(), AppError> and contains no call to documents.delete or address_in_use<br>discard_lease_in uses with_store, and neither `blobs` nor `has_links` appears in its body<br>The doc comments on remove_lease_documents and discard_lease_in say documents are kept and unlinked; neither still says documents or files are removed<br>delete_document still removes the blob of a deleted Document: the existing delete tests in src-tauri/tests/documents_commands.rs pass without weakened assertions | The command decides which Documents to keep by checking their links itself, so the rule is now in the Tauri layer<br>The function returns an always-empty list of addresses and the old loop stays, hiding that no file is ever released | 7 |

Healer hint: The most likely failure is a rewritten inv_d5 command test that only checks the lease's list is empty; make it also browse with unlinked_only and read the bytes back through view_document_in.

</details>

### Phase 2 — Replace Delete with Unlink on record tabs

Technical ID: `unlink-on-record-tabs` · Documents · cross-cutting · medium blast radius (how much it touches)

**Goal** — On a property, unit, lease or tenant Documents tab, the landlord can remove a Document from that record only. The Document, its other Links and its file stay. Delete remains only on the Documents page. Result: An Unlink button on every record's Documents tab that removes just that Link and keeps the Document.

**Why** — A file can belong to several records, so deleting it from one record's tab would remove it from all of them. The tab needs an action that only takes the file off this record, and it must exist before files start being shared between records. It is one slice from rule to button.

**Changes**

- Add an unlink_document use case: load the Document or return DocumentNotFound, call the existing remove_links_to for the given record, save. Do not require the record to exist, and treat an already-missing Link as success with no change
- Add an unlink_document command taking document_id, kind and entity_id that returns the updated DocumentDto and never touches blob files, and register it everywhere commands are listed; commit the permission file the build generates for it
- Add unlink_document and its argument keys (documentId, kind, entityId) to contract.ts
- Replace the Delete button and its confirmation in DocumentsPanel with an Unlink button that calls unlink_document and reloads; close the viewer if that Document was open
- Add an inv_d11 case to the shared contract suite (contract.rs, run on both the in-memory and SQLite repositories): unlinking removes only the chosen Link, and removing the last one leaves an Unlinked document
- Add command tests for blob and other Links surviving, a missing Link, and an unknown Document; rewrite the two panel delete tests to Unlink and assert delete_document is never called
- Remove the .documents-confirm style rule, unused once the delete confirmation is gone

**Files / areas**

- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/documents/application/mod.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/DocumentsPanel.tsx`
- `ui/src/screens/DocumentsPanel.test.tsx`
- `src-tauri/permissions/autogenerated/unlink_document.toml`
- `ui/src/styles/components/documents.css`

**How to verify**

- **Unlink takes the file off one record and nothing else** — A command test links one Document to two records, unlinks it from one, and checks that the first record's list is empty, the second still lists the same id, blob_files() still has one file and view_document_in returns the bytes
- **Repeats and unknown input get clear answers** — A test unlinks the same Document and record twice; both calls succeed and the second changes nothing
- **The rule holds in memory and in SQLite** — crates/rentbook-core/src/application/contract.rs has a public case whose name starts with inv_d11, and that name is in the unit_of_work_contract! case list
- **Record tabs offer Unlink and cannot delete a Document** — In DocumentsPanel.test.tsx, clicking Unlink calls unlink_document with { documentId, kind, entityId } for the tab's own record, then list_documents runs again and the row is gone
- **Each layer does its own part and the command is fully wired** — The unlink_document use case in rentbook-core loads, calls remove_links_to and saves; the Tauri function holds no link logic and no SQL

**Done when** — An Unlink button on every record's Documents tab that removes just that Link and keeps the Document, and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards** (rules the repo enforces)

- g1: the panel only sends the command and shows the reloaded list; the rule is in Rust.
- g2: unlink_document is added to build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json, and the pinned count goes to 38, all in this phase.
- g4: unlink_document enters contract.ts with keys matching the camelCased Rust parameters in the same phase; ERROR_KINDS is unchanged because existing error kinds are reused.
- g5: no unsafe code is added.
- g6: all Rust gates (build, test, clippy with -D warnings, fmt) and ui gates (typecheck, vitest, build) pass before the phase is done.
- g7: only plain Rust is added to rentbook-core; no new dependency and no hashing there.
- g9: the rule is tested as INV-D11, the next free number, with invented data.

**Rollback** — Revert the commit to bring back Delete on the tabs; no schema change. Links already removed must be added again by hand.

<details><summary>Reference: full rubric</summary>

| Check | Must be true | Pass criteria | Failure examples | Min score |
|---|---|---|---|---|
| Unlink takes the file off one record and nothing else | Unlinking must remove exactly the chosen Link and leave the Document, its other Links and its blob file in place. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | A command test links one Document to two records, unlinks it from one, and checks that the first record's list is empty, the second still lists the same id, blob_files() still has one file and view_document_in returns the bytes<br>A command test unlinks a Document's last Link and then finds its id with browse_documents_in and unlinked_only = true<br>unlink_document_in contains no call on blobs (it uses with_store, not with_store_and_blobs)<br>A test unlinks from one record kind while the Document is also linked to another kind with the same numeric id, and the second Link stays | The last Link is removed through the existing delete path, so the Document disappears instead of becoming Unlinked<br>Every test uses a Document with one Link, so removing all its Links by mistake would still pass | 8 |
| Repeats and unknown input get clear answers | Unlink must be safe to repeat, must not need the record to exist, and must refuse an unknown Document or record kind with an existing error kind. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | A test unlinks the same Document and record twice; both calls succeed and the second changes nothing<br>A test unlinks from a record id that is not on file and gets success, not UnknownLinkedEntity<br>A test with an unknown document id gets ErrorKind::DocumentNotFound, and one with kind "vendor" gets ErrorKind::Validation<br>unlink_document is included in the tests that check refusal texts contain no ids or paths and that a locked vault refuses the call | The use case copies attach_document and checks that the record exists, so a Link to a missing record can never be removed<br>The unknown Document case returns success because remove_links_to is simply skipped | 7 |
| The rule holds in memory and in SQLite | INV-D11 must be proven by one shared contract case that really runs on both repositories. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | crates/rentbook-core/src/application/contract.rs has a public case whose name starts with inv_d11, and that name is in the unit_of_work_contract! case list<br>`cargo test --workspace inv_d11` lists that case once from rentbook-core and once from rentbook-store's unit_of_work_contract test<br>The case reads the Document back in a new run after the unlink commits, and covers both one of two Links removed and the last Link removed | The function is written but not added to the macro list, so it compiles and never runs<br>The case checks the changed Document inside the same run, so a repository that fails to commit the removed Link would pass | 7 |
| Record tabs offer Unlink and cannot delete a Document | On a record tab, the landlord must be able to unlink a Document and must have no way to delete it. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | In DocumentsPanel.test.tsx, clicking Unlink calls unlink_document with { documentId, kind, entityId } for the tab's own record, then list_documents runs again and the row is gone<br>The test that replaced the two delete tests asserts delete_document is never called and no button named Delete is present<br>A test opens a document in the viewer, unlinks that same document, and the viewer closes<br>A test rejects unlink_document, and the panel passes the refusal text to onRefusal while the row stays in the list<br>`grep -rn "documents-confirm" ui/src` returns nothing, and Delete is still on each Documents page tile | The viewer stays open on a Document that is no longer in the list<br>The row is removed from the screen before the command answers, so a refused unlink looks successful | 8 |
| Each layer does its own part and the command is fully wired | The unlink rule must be in rentbook-core, the command must only translate input and output, and every place that lists commands must agree. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | The unlink_document use case in rentbook-core loads, calls remove_links_to and saves; the Tauri function holds no link logic and no SQL<br>The file crates/rentbook-core/Cargo.toml is unchanged<br>`cargo test -p rentbook-app registered_declared_and_permitted_commands_are_the_same_list` passes (or the same test under `cargo test --workspace`) with the pinned count at 38<br>src-tauri/permissions/autogenerated/unlink_document.toml is committed, like the file every other command has<br>The result type in ui/src/ipc/contract.ts is DocumentDto, matching the Rust return type | The generated permission file is left untracked, so the next checkout starts with a dirty tree<br>contract.ts says the result is void while Rust returns a DocumentDto; no test notices because result types are not checked automatically | 7 |

Healer hint: The most likely failure is an inv_d11 case that is not in the unit_of_work_contract! list and so never runs; add it there and confirm it appears in both test binaries.

</details>

### Phase 3 — Change record uploads to link stored files

Technical ID: `link-stored-file-on-record-upload` · Documents · cross-cutting · medium blast radius (how much it touches)

**Goal** — Uploading a file to a record when the exact same bytes are already stored links the existing Document to that record instead of making a second Document, and the landlord is told so. Result: Record uploads of already-stored bytes that return the existing Document's id and are reported as linked, with no new Document or blob file.

**Why** — Today, uploading the same file to two records creates two entries for one file, against the rule that one file is one document. Uploads must stop creating copies before the database can forbid them. The result shape changes from rule to screen, so this is one slice across layers. It waits for the discard and Unlink steps because, until then, discarding a draft or deleting from one record's tab could destroy a file other records use.

**Changes**

- Add Document::link_to(link), which adds the Link only if absent and returns whether anything changed
- In attach_document's record branch, after checking the record exists, call find_by_address; when a Document is found, link it and save it, keeping its id, name and added date. Leave the Unlinked branch refusing with AlreadyStored
- Return the Document id, the stored Document's name and an outcome (saved, linked, or already on this record) from the use case, and {documentId, originalName, outcome} from the command, where originalName is the stored Document's name; keep the order size check, record check, blob write, save
- Change the attach_document result in contract.ts, then count linked and already-here files apart from saved and refused in the batch report, and show the same message in DocumentsPanel, naming the stored file (for example 'Already stored as scan.pdf, now linked')
- Add an inv_d12 domain test and shared contract-suite case proving a Document has at most one Link per record on both repositories; add an inv_d13 core test that a record upload of stored bytes creates no second Document
- Rewrite, do not delete, the tests that expect copies: inv_d4_blob_released_only_when_unreferenced, inv_d7_refusal_names_the_oldest_document_sharing_the_file and a_record_upload_of_stored_bytes_is_still_accepted in core; inv_s19, a_record_upload_of_already_stored_bytes_still_succeeds and inv_d4_a_shared_file_stays_until_its_last_document_is_deleted in the command tests
- Adapt the attach helpers in the command and store tests, and the fake upload replies in the ui tests, to the new result

**Files / areas**

- `crates/rentbook-core/src/documents/domain/document.rs`
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/documents/application/mod.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/tests/documents_commands.rs`
- `crates/rentbook-store/tests/document_repository.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/BatchUploadReport.tsx`
- `ui/src/screens/DocumentsScreen.tsx`
- `ui/src/screens/DocumentsPanel.tsx`
- `ui/src/screens/DocumentsScreen.upload.test.tsx`
- `ui/src/screens/DocumentsPanel.test.tsx`

**How to verify**

- **A repeat upload reuses the stored Document** — An inv_d13 core test uploads the same bytes to a tenant and then a property, gets the same id both times, and finds exactly one Document linked to both
- **The reported outcome matches what happened** — Command tests cover all three outcomes: new bytes, stored bytes on another record, and stored bytes on the same record twice
- **A Document has at most one Link per record** — An inv_d12 unit test on Document calls link_to twice with the same Link: the first call returns that something changed, the second that nothing did, and links() has one entry
- **Existing refusals and their order stay the same** — An Unlinked upload of stored bytes is still refused with ErrorKind::DocumentAlreadyStored carrying the existing document id
- **Both upload screens tell the landlord what happened** — A test in DocumentsScreen.upload.test.tsx drops a batch with one saved, one linked, one already-here and one refused file, and checks four separate counts in the Upload report
- **Only Rust decides the outcome** — The decision (find_by_address, then link_to) is in the core attach_document use case, and attach_document_in has no branch that looks up or links an existing Document

**Done when** — Record uploads of already-stored bytes that return the existing Document's id and are reported as linked, with no new Document or blob file, and every check under *How to verify* passes its bar.

**Depends on** — Change draft discard to keep its documents, Replace Delete with Unlink on record tabs

**Guards** (rules the repo enforces)

- g1: the outcome is decided in Rust; the UI only counts and words the outcomes it receives.
- g2: no command is added or removed, so the count stays 38.
- g4: attach_document keeps its name and argument keys; its result type, which no test checks automatically, is updated by hand; ERROR_KINDS is unchanged because existing error kinds are reused.
- g5: no unsafe code is added.
- g6: all Rust gates (build, test, clippy with -D warnings, fmt) and ui gates (typecheck, vitest, build) pass before the phase is done.
- g7: only plain Rust is added to rentbook-core; no new dependency and no hashing there.
- g9: new rules are tested as INV-D12 and INV-D13; rewritten tests keep their inv_d4, inv_d7 and inv_s19 names.

**Rollback** — Revert the commit while the unique-address migration is not yet applied; after it is, record uploads must keep linking or they will fail. Links already added stay valid.

<details><summary>Reference: full rubric</summary>

| Check | Must be true | Pass criteria | Failure examples | Min score |
|---|---|---|---|---|
| A repeat upload reuses the stored Document | A record upload of bytes that are already stored must return the existing Document and create neither a second Document nor a second blob file. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | An inv_d13 core test uploads the same bytes to a tenant and then a property, gets the same id both times, and finds exactly one Document linked to both<br>A command test uploads the same bytes under a different file name; the stored Document keeps its id, original name and added date, and blob_files() has one file<br>A command test uploads to a record a file that is stored as an Unlinked document; the returned id is that Document and the Unlinked filter no longer lists it<br>The next document id is unchanged after a linked upload, shown by a test<br>inv_s19, both inv_d4 tests and inv_d7_refusal_names_the_oldest_document_sharing_the_file still exist under those names and assert one Document per file | The second upload's file name overwrites the stored name, so the Document is renamed under every other record<br>Only a Document with Links is tested, so an Unlinked one that gets its first Link from an upload is never covered | 8 |
| The reported outcome matches what happened | The three outcomes (saved, linked, already on this record) must be decided in Rust and returned with the stored Document's own name. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | Command tests cover all three outcomes: new bytes, stored bytes on another record, and stored bytes on the same record twice<br>In the linked and already-here tests the uploaded name differs from the stored one, and originalName in the result is the stored name<br>A test serialises the result and checks its keys are exactly documentId, originalName and outcome, and checks the text of each outcome value<br>The already-on-this-record case leaves exactly one Link to that record | originalName echoes the uploaded file's name, which looks right in tests that reuse the same name for both uploads<br>Uploading to the same record twice is reported as linked, because the result of link_to is ignored | 8 |
| A Document has at most one Link per record | Document::link_to must add a Link only once, and this must hold after saving and reloading in both repositories. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | An inv_d12 unit test on Document calls link_to twice with the same Link: the first call returns that something changed, the second that nothing did, and links() has one entry<br>The same test shows that two record kinds with the same number count as two different Links<br>An inv_d12 case is in the unit_of_work_contract! list and `cargo test --workspace inv_d12` runs it for both rentbook-core and rentbook-store | link_to compares only entity_id, so a Document on unit 1 cannot be linked to lease 1<br>The duplicate check is in the use case instead of on Document, so the later link_document command could add a repeat | 8 |
| Existing refusals and their order stay the same | Uploads that were refused before must still be refused, and a refused upload must leave no new file. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | An Unlinked upload of stored bytes is still refused with ErrorKind::DocumentAlreadyStored carrying the existing document id<br>An upload of already-stored bytes to a record that is not on file is refused with ErrorKind::UnknownLinkedEntity, and the existing Document's Links are unchanged<br>The oversize and unknown-record tests (inv_d3, inv_d2) still pass with their no-file assertions<br>The order in attach_document_in is still: size check, record check, blob write, save | The lookup by address runs before the record check, so a stored file is linked to a record that does not exist<br>The already-stored refusal is removed along with the old copy behaviour, so Unlinked uploads lose See existing | 8 |
| Both upload screens tell the landlord what happened | The batch report and the record tab must show linked and already-here files apart from saved and refused ones, naming the stored file. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | A test in DocumentsScreen.upload.test.tsx drops a batch with one saved, one linked, one already-here and one refused file, and checks four separate counts in the Upload report<br>That report shows the stored file's name for the linked file, not only a count<br>A test in DocumentsPanel.test.tsx uploads a file whose result is linked and finds a message containing the stored name; a plain saved upload shows no such message<br>A test shows the panel's message goes away when the next upload starts or the panel switches to another record<br>The fake upload replies in both test files use the new { documentId, originalName, outcome } shape, not a DocumentDto or a bare number | uploadEach still counts every answered call as saved, so a linked file is announced as 1 file saved<br>The panel message from one unit is still on screen after the landlord opens another unit | 7 |
| Only Rust decides the outcome | The choice between saving and linking must be made in rentbook-core; the command maps it and the UI only words and counts it. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | The decision (find_by_address, then link_to) is in the core attach_document use case, and attach_document_in has no branch that looks up or links an existing Document<br>The outcome type in rentbook-core has no serde derive or JSON text; the camelCase shape is defined in src-tauri/src/commands/documents.rs<br>The UI compares no file names or ids to work out whether a file was already stored<br>The stored name returned by the command comes from the same transaction that linked the Document, not from a second store call | serde is added to rentbook-core so the outcome can be returned directly<br>The command calls find_by_address again after attaching to get the name, so the rule is spread over two layers | 7 |

Healer hint: The most likely failure is returning or showing the uploaded file's name instead of the stored one; give the two uploads different names in every linked test and take originalName from the loaded Document.

</details>

### Phase 4 — Remove duplicate documents and block new ones

Technical ID: `merge-duplicate-documents` · Documents · infrastructure · medium blast radius (how much it touches)

**Goal** — Migration 0010 merges existing Documents that share one blob address into the oldest one with all their Links, then makes the database refuse a second Document with the same address. Result: Migration 0010, which leaves exactly one Document per stored file with every Link kept and refuses new duplicates.

**Why** — Vaults already in use can hold several entries for one file, made before uploads learned to link. They are merged once, when the vault is next unlocked, and a database rule (a unique index) stops duplicates coming back. The merge cannot be undone, so it is its own phase. It waits for Unlink on record tabs, because a merged file can belong to several records at once.

**Changes**

- Before any build containing migration 0010 unlocks the real vault, including a development run (it uses the same app data folder), stop and have the user close the app, copy the whole vault folder and confirm the copy exists; automated tests use temporary vaults only
- Write 0010 as plain SQL without BEGIN or COMMIT: for each blob_address pick the survivor by earliest added_at, then lowest id; copy the missing Links to it without repeats and in a fixed order; delete the other Documents' Links, then those Documents
- After the merge, replace the index documents_document_by_blob with a unique index on blob_address
- Register version 10 in MIGRATIONS and raise the array length to 9; update the tests that list applied versions in lease_repository.rs and ledger_repository.rs
- Test the upgrade from a version-9 vault (migrations()[..8]) with three or more copies, overlapping Links, same-day ties, an Unlinked copy and unaffected Documents: the survivor keeps its id, name and date, no Link is lost, repeated or left pointing at a removed Document, and its blob still opens
- Test a vault with no duplicates, a fresh vault, a second unlock, and an export made at version 9 with duplicates that is imported and unlocked; check only Documents and Links there, because exports carry no blob files
- Make the in-memory repository's save return Storage when another Document holds the address, and add an inv_d13 contract-suite case so both repositories refuse it
- Rewrite the store tests an_address_stays_in_use_until_every_document_sharing_it_is_deleted and find_by_address_names_the_oldest_copy to the one-Document rule; the oldest-copy check moves to the migration test
- Update the doc comments on save and find_by_address in ports.rs, and any core test that still saves two Documents at one address directly

**Files / areas**

- `crates/rentbook-store/src/migrations/0010_one_document_per_file.sql`
- `crates/rentbook-store/src/migrations/mod.rs`
- `crates/rentbook-store/tests/document_merge_migration.rs`
- `crates/rentbook-store/tests/document_repository.rs`
- `crates/rentbook-store/tests/lease_repository.rs`
- `crates/rentbook-store/tests/ledger_repository.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `crates/rentbook-core/src/documents/application/ports.rs`
- `crates/rentbook-core/src/documents/application/use_cases.rs`

**How to verify**

- **Merging keeps the right Document and every Link** — A test in crates/rentbook-store/tests/document_merge_migration.rs builds a vault with migrations()[..8], adds three or more Documents on one address with overlapping Links, then unlocks it with migrations()
- **The vault always unlocks after the upgrade** — Tests cover a vault with no Documents, one with Documents but no copies, one with several groups of copies, and a newly created vault
- **The real vault was copied before this build opened it** — The user gives the path of the copy; `ls` shows it is outside the app data folder (app.rentbook.desktop) and holds non-empty rentbook.db and rentbook.keyfile files, plus the blobs folder if the original has one
- **Both repositories refuse a second Document for one file** — An inv_d13 case is in the unit_of_work_contract! list, and `cargo test --workspace inv_d13` runs it for both rentbook-core and rentbook-store
- **The merge stays in the storage layer** — The merge is plain SQL in 0010_one_document_per_file.sql, registered with include_str! as version 10 in an array of length 9; no Rust code merges Documents at unlock

**Done when** — Migration 0010, which leaves exactly one Document per stored file with every Link kept and refuses new duplicates, and every check under *How to verify* passes its bar.

**Depends on** — Replace Delete with Unlink on record tabs, Change record uploads to link stored files

**Guards** (rules the repo enforces)

- g5: no unsafe code is added.
- g6: all Rust gates (build, test, clippy with -D warnings, fmt) and ui gates (typecheck, vitest, build) pass before the phase is done.
- g7: the in-memory repository change is plain Rust; no dependency is added to rentbook-core.
- g9: the unique-address rule is tested as INV-D13 on both repositories, with invented data.
- g10: 0010 is registered through include_str! as version 10, the array length becomes 9, and old vaults and imports are tested.

**Rollback** — Merged rows cannot be split again and an older app refuses a version-10 vault. Copy the real vault folder before its first unlock with this build; restoring that copy with the older build is the full undo. To drop only the rule, add a later migration that makes the index non-unique.

<details><summary>Reference: full rubric</summary>

| Check | Must be true | Pass criteria | Failure examples | Min score |
|---|---|---|---|---|
| Merging keeps the right Document and every Link | After the upgrade, each blob address must have one Document, the oldest, holding every Link its copies had, once each. 10: no reviewer could ask for more; 8: a competent, complete implementation; 9: the lowest acceptable. | A test in crates/rentbook-store/tests/document_merge_migration.rs builds a vault with migrations()[..8], adds three or more Documents on one address with overlapping Links, then unlocks it with migrations()<br>The test includes copies added on the same day and an oldest copy that does not have the lowest id, and the survivor is the earliest added_at, then the lowest id<br>The survivor keeps its id, original name and added date, and its Links equal the union with no repeats, compared as a full list in a fixed order<br>An Unlinked oldest copy receives the Links of the newer ones, shown by a test<br>The test counts zero rows in documents_link whose document_id has no row in documents_document, and the survivor's file still opens from the blob store<br>Documents that had no copy are equal before and after, Links included | The survivor is chosen by lowest id only, which passes because the test adds copies in date order<br>Two removed copies share a Link that the survivor lacks, and it is inserted twice because each copy is compared only with the survivor | 9 |
| The vault always unlocks after the upgrade | Migration 0010 must apply cleanly to every state a real vault can be in, because a failed migration blocks unlocking. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | Tests cover a vault with no Documents, one with Documents but no copies, one with several groups of copies, and a newly created vault<br>A second lock and unlock after the upgrade changes no row, and schema_migrations has version 10 exactly once<br>A test exports a version-9 vault with copies, imports it into an empty folder, unlocks it, and finds the merged Documents and Links; it does not expect the files themselves to open, because exports do not carry blob files<br>0010_one_document_per_file.sql contains no BEGIN, COMMIT or ROLLBACK<br>The version lists in lease_repository.rs and ledger_repository.rs expect 1 to 10 | The unique index is created before the copies are deleted, so only vaults without copies can be unlocked<br>The import test imports an export made after the merge, so an old export with copies is never tried | 8 |
| The real vault was copied before this build opened it | The merge cannot be undone, so a complete copy of the real vault folder must exist before any build with migration 0010 unlocks it. 10: no reviewer could ask for more; 8: a competent, complete implementation; 9: the lowest acceptable. | The user gives the path of the copy; `ls` shows it is outside the app data folder (app.rentbook.desktop) and holds non-empty rentbook.db and rentbook.keyfile files, plus the blobs folder if the original has one<br>With the app closed and before the first unlock with this build, `diff -r <vault folder> <copy>` prints nothing and exits 0<br>If there is no real vault, `ls` of the app data folder shows no rentbook.db, and the two checks above do not apply<br>`grep -rn app_data_dir crates src-tauri/tests` returns nothing, so no automated test can open the real vault | Only rentbook.db is copied; without rentbook.keyfile the copy cannot be unlocked<br>`npm run tauri:dev` is run to try the change first, and it upgrades the real vault because it uses the same folder | 9 |
| Both repositories refuse a second Document for one file | Saving a different Document at an address already in use must fail the same way in memory and in SQLite, and saving the same Document again must still work. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | An inv_d13 case is in the unit_of_work_contract! list, and `cargo test --workspace inv_d13` runs it for both rentbook-core and rentbook-store<br>The case expects a Storage error for a second id at the same address, and shows the first Document is unchanged afterwards<br>The case re-saves the first Document with a changed Link and succeeds<br>The case shows that after the first Document is deleted, a new one can use its address<br>In the upgraded vault, sqlite_master lists a unique index on documents_document(blob_address) and no index named documents_document_by_blob that is not unique | The in-memory check also finds the Document being saved, so every unlink or link of an existing Document fails<br>The in-memory check reads only committed rows, so two Documents with one address saved in the same run are accepted there but refused by SQLite | 8 |
| The merge stays in the storage layer | The one-time merge and the unique rule must be in rentbook-store, with no migration code in the domain and no change in the vault crate. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | The merge is plain SQL in 0010_one_document_per_file.sql, registered with include_str! as version 10 in an array of length 9; no Rust code merges Documents at unlock<br>`git diff --name-only` for this phase lists nothing under crates/rentbook-vault/src, crates/rentbook-core/src/documents/domain, src-tauri/src or ui/src<br>0008_documents.sql and the other existing migration files are unchanged<br>The two rewritten tests in crates/rentbook-store/tests/document_repository.rs are still there and test the one-Document rule; neither was only deleted | The old index line is edited in 0008_documents.sql, which fixes new vaults and does nothing for existing ones<br>A merge function is added to the DocumentRepository port for a job that runs once | 8 |

Healer hint: The most likely failure is a repeated Link when two removed copies share one that the survivor lacks; insert the DISTINCT union for the whole address group and test exactly that overlap.

</details>

### Phase 5 — Add Link existing to record tabs

Technical ID: `link-existing-from-record-tabs` · Documents · cross-cutting · medium blast radius (how much it touches)

**Goal** — On any property, unit, lease or tenant Documents tab, the landlord can search stored Documents and link one to that record without uploading it again. Result: A 'Link existing…' picker on every record's Documents tab that links a stored Document to that record.

**Why** — A file that is already stored can today only reach another record by uploading it again. The landlord needs to pick it from the stored files while looking at the record. It is one slice from the linking operation to the picker.

**Changes**

- Add a link_document use case: return DocumentNotFound or UnknownLinkedEntity when either side is missing, otherwise call Document::link_to and save; linking twice succeeds and leaves one Link
- Add a link_document command taking document_id, kind and entity_id that returns the updated DocumentDto, and register it everywhere commands are listed and in contract.ts; commit the permission file the build generates for it
- Build DocumentPicker, which searches through the existing browse_documents command and shows name and added date, with loading, empty and error states
- Open the picker from a 'Link existing…' button inline in DocumentsPanel, not in a second slide-over panel, because both panels would close on one Escape key press
- Mark Documents the tab already lists as already here; after a pick, reload the tab and close the picker
- Put the picker's styles in their own file, imported from index.css
- Test that linking keeps the Document id and adds no blob file, works for all four record kinds, is safe to repeat, and changes nothing when the Document or record is unknown; test the picker's search, pick and refusal in the panel

**Files / areas**

- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/documents/application/mod.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/DocumentPicker.tsx`
- `ui/src/screens/DocumentsPanel.tsx`
- `ui/src/screens/DocumentsPanel.test.tsx`
- `ui/src/styles/components/document-picker.css`
- `ui/src/styles/index.css`
- `src-tauri/permissions/autogenerated/link_document.toml`

**How to verify**

- **Linking a stored file copies nothing** — Command tests link one Document to a property, a unit, a lease and a tenant; list_documents_in for each record returns the same id and blob_files() still has one file
- **A refused link leaves everything as it was** — A test with an unknown document id gets ErrorKind::DocumentNotFound
- **The picker searches, shows its state and links** — A test opens the picker with 'Link existing…', types part of a name, and checks browse_documents is called with that search, unlinkedOnly false and no record filter
- **The picker works inside the existing panel** — DocumentPicker.tsx does not import SlideOver, and the picker renders inside DocumentsPanel, so a property's Documents panel stays the only slide-over on screen
- **Linking is a core rule and the command is fully wired** — The link_document use case in rentbook-core checks the Document and the record and calls Document::link_to; it contains no second copy of the one-Link-per-record check

**Done when** — A 'Link existing…' picker on every record's Documents tab that links a stored Document to that record, and every check under *How to verify* passes its bar.

**Depends on** — Change draft discard to keep its documents, Replace Delete with Unlink on record tabs, Change record uploads to link stored files

**Guards** (rules the repo enforces)

- g1: search and linking run in Rust; the picker shows returned rows and marks ids the tab already received.
- g2: link_document is added to build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json, and the pinned count goes to 39, all in this phase.
- g4: link_document enters contract.ts with keys documentId, kind and entityId in the same phase; ERROR_KINDS is unchanged because existing error kinds are reused.
- g5: no unsafe code is added.
- g6: all Rust gates (build, test, clippy with -D warnings, fmt) and ui gates (typecheck, vitest, build) pass before the phase is done.
- g7: only plain Rust is added to rentbook-core; no new dependency and no hashing there.
- g9: command and use-case tests reuse the INV-D12 rule name for one Link per record, with invented data.

**Rollback** — Revert the commit; no schema change. Links already added stay valid and can be removed with Unlink.

<details><summary>Reference: full rubric</summary>

| Check | Must be true | Pass criteria | Failure examples | Min score |
|---|---|---|---|---|
| Linking a stored file copies nothing | Linking must add one Link to the existing Document for any of the four record kinds and create no Document or blob file. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | Command tests link one Document to a property, a unit, a lease and a tenant; list_documents_in for each record returns the same id and blob_files() still has one file<br>A test links a Document that already has a Link and shows the earlier Link is still there<br>A test links an Unlinked document and shows the unlinked_count from browse_documents_in goes down by one<br>A test links the same pair twice: both calls succeed, and the record's list has the Document once | The four kinds are tested with four different files, so it is never shown that one Document can have all four Links<br>Saving replaces the Links instead of adding to them, and the test Document had none to lose | 8 |
| A refused link leaves everything as it was | An unknown Document, unknown record or unknown record kind must be refused with an existing error kind and change no Link. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | A test with an unknown document id gets ErrorKind::DocumentNotFound<br>Tests with an id that is not on file get ErrorKind::UnknownLinkedEntity for each of the four kinds, and the Document's Links are unchanged afterwards<br>A test with kind "vendor" gets ErrorKind::Validation<br>link_document is included in the tests that check refusal texts contain no ids or paths and that a locked vault refuses the call | The record check is skipped because the tab always sends a real record, so a lease discarded meanwhile leaves a Link to nothing<br>Only an unknown tenant is tested, and a unit id that is really a property id is accepted | 8 |
| The picker searches, shows its state and links | From a record tab, the landlord must be able to find any stored Document by name, link it and see it in the tab. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | A test opens the picker with 'Link existing…', types part of a name, and checks browse_documents is called with that search, unlinkedOnly false and no record filter<br>Tests show the loading text, an empty result text and an error text in the picker<br>A test answers two searches out of order, and the picker shows the result of the last text typed<br>A test picks a row and checks link_document gets { documentId, kind, entityId } for the tab's record, then the tab reloads, shows the file and the picker is closed<br>A test rejects link_document; the refusal is shown, the tab's list is unchanged, and the landlord can pick again<br>Each row shows the file name and its added date, so two files with the same name can be told apart | A slow answer to the first search arrives last and replaces the newer results<br>The picker asks only for Unlinked documents, so a file that is already on another record cannot be found | 8 |
| The picker works inside the existing panel | The picker must open inline in the record's tab and must not disturb the panel around it or offer files the tab already has. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | DocumentPicker.tsx does not import SlideOver, and the picker renders inside DocumentsPanel, so a property's Documents panel stays the only slide-over on screen<br>Documents the tab already lists are marked as already here and cannot be picked, shown by a test<br>Switching the panel to another record closes the picker and clears its search, shown by a test<br>The picker can be opened, searched, used and closed with the keyboard, and its search field and result list have accessible names<br>Its styles are in ui/src/styles/components/document-picker.css, imported from ui/src/styles/index.css | The picker stays open when the landlord moves to another unit, and the next pick links the file there<br>Already-linked files look disabled but can still be clicked | 7 |
| Linking is a core rule and the command is fully wired | The link rule and its checks must be in rentbook-core; the command translates, and the picker only renders returned rows. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | The link_document use case in rentbook-core checks the Document and the record and calls Document::link_to; it contains no second copy of the one-Link-per-record check<br>link_document_in uses with_store and has no access to blob files<br>DocumentPicker does not filter names itself; every search goes through browse_documents<br>The test registered_declared_and_permitted_commands_are_the_same_list passes with the pinned count at 39, and src-tauri/permissions/autogenerated/link_document.toml is committed<br>The result type of link_document in contract.ts is DocumentDto, matching Rust | The picker loads all Documents once and filters them in TypeScript, so its matching can differ from the Documents page<br>The existence check is written in the Tauri command, so the core use case accepts any record | 7 |

Healer hint: The most likely failure is a stale search answer or a picker left open on the wrong record; number the requests as DocumentsScreen does and reset the picker when entityKind or entityId changes.

</details>

### Phase 6 — Add Link to on the Documents page

Technical ID: `link-from-documents-page` · Documents · interface · medium blast radius (how much it touches)

**Goal** — From any Document on the Documents page, the landlord can see which records it is linked to, link it to another property, unit, lease or tenant, and unlink it from any one of them. Result: A 'Link to…' surface on the Documents page that shows a Document's Links and adds or removes them one at a time.

**Why** — Unlinked files live only on the Documents page, so that is where they must be filed. The page also has to name each linked record, because a file shown under a property may really be linked to one of its leases. The link names and the surface that shows them are only useful together.

**Changes**

- Add links, a list of {kind, id, label}, to DocumentDto for both list_documents and browse_documents; load properties, units, leases and tenants in list_documents too, which reads none of them today, and build labels in Rust with the property address in front of unit and lease names, and a plain fallback label when a record is missing
- Use the updated DocumentDto that link_document and unlink_document already return, now carrying links, so the open surface stays right when the Document no longer matches the current filter
- Update DocumentDto in contract.ts, the tests that pin the returned keys, and the ui test fixtures
- Build DocumentLinksEditor: current Links, each with its own Unlink button, above a searchable list of the records browse_documents already returns, with already-linked records not selectable; when a search narrows the list, keep each unit's and lease's parent property row visible so two units named 'Flat 1' can be told apart
- Open it from a 'Link to…' action on each tile in one slide-over owned by DocumentsScreen, and refresh the page's list and counts after every change; while it is open, show a refusal only inside it, not in the page's own alert behind it
- Put its styles in their own file, imported from index.css
- Test linking an Unlinked document to each record kind, unlinking one of several Links, removing the last Link so it shows under Unlinked, counts after each change, and a refusal shown in the surface

**Files / areas**

- `src-tauri/src/commands/documents.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/DocumentLinksEditor.tsx`
- `ui/src/screens/DocumentsScreen.tsx`
- `ui/src/screens/DocumentsScreen.test.tsx`
- `ui/src/screens/DocumentsScreen.upload.test.tsx`
- `ui/src/screens/DocumentsPanel.test.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/styles/components/document-links-editor.css`
- `ui/src/styles/index.css`

**How to verify**

- **Every Link arrives with a name that identifies its record** — The key-pinning tests for list_documents and browse_documents include links, and check that each entry has exactly id, kind and label
- **The open surface shows the truth after each change** — A test filters the page by a record, opens 'Link to…' and unlinks that record; the tile leaves the page while the surface stays open and shows the remaining Links
- **The landlord can pick the right record** — Tests link an Unlinked document to a property, a unit, a lease and a tenant, and each sends link_document with that record's kind and id
- **Refusals are visible and only one panel is open** — A test rejects link_document and another rejects unlink_document; the alert is inside the dialog, and the shown Links are unchanged
- **No new rule is added in this phase** — `git diff --name-only` for this phase lists nothing under crates/

**Done when** — A 'Link to…' surface on the Documents page that shows a Document's Links and adds or removes them one at a time, and every check under *How to verify* passes its bar.

**Depends on** — Replace Delete with Unlink on record tabs, Add Link existing to record tabs

**Guards** (rules the repo enforces)

- g1: link labels, record choices and counts all come from Rust; the UI only renders and filters the returned rows by typed text.
- g2: no command is added, so the count stays 39.
- g4: command names and argument keys are unchanged; the changed DocumentDto type is updated by hand in contract.ts; ERROR_KINDS is unchanged because existing error kinds are reused.
- g5: no unsafe code is added.
- g6: all Rust gates (build, test, clippy with -D warnings, fmt) and ui gates (typecheck, vitest, build) pass before the phase is done.
- g9: tests use invented data and no new domain rule is added.

**Rollback** — Revert the commit; no schema change. Links already changed stay valid.

<details><summary>Reference: full rubric</summary>

| Check | Must be true | Pass criteria | Failure examples | Min score |
|---|---|---|---|---|
| Every Link arrives with a name that identifies its record | Each DocumentDto must carry all of the Document's Links as { kind, id, label }, with labels that stay clear outside the record tree. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | The key-pinning tests for list_documents and browse_documents include links, and check that each entry has exactly id, kind and label<br>A command test with two properties that each have a unit named 'Flat 1' gets two different labels, each starting with its property address; a lease label also starts with the address<br>link_document, unlink_document, list_documents and browse_documents return the same links for the same Document, checked by a test<br>When browsing is filtered to one record, the returned Document still lists its Links to other records<br>A Link whose record is missing gets a plain label without an id, and the rest of the list still loads, shown by a test | Labels reuse the text of the record tree, so a unit is shown only as 'Flat 1' with no property<br>list_documents returns an empty links list because only browse_documents loads properties, leases and tenants | 8 |
| The open surface shows the truth after each change | After every link or unlink, the surface must show the Document's current Links, even when the Document no longer matches the page's filter. 10: no reviewer could ask for more; 8: a competent, complete implementation; 8: the lowest acceptable. | A test filters the page by a record, opens 'Link to…' and unlinks that record; the tile leaves the page while the surface stays open and shows the remaining Links<br>A test filters by Unlinked only and links the Document; the surface stays open and shows the new Link<br>After each change browse_documents runs again with the page's current filter and search, and the All, Unlinked only and record counts show the new answer<br>A test unlinks one of three Links, and exactly the other two stay | The surface looks its Document up in the page's list, so it closes or goes blank once the Document leaves the filter<br>The page reloads without the current search, so the list behind the surface changes unexpectedly | 8 |
| The landlord can pick the right record | The record list must offer every property, unit, lease and tenant, must not offer records already linked, and must stay clear while searching. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | Tests link an Unlinked document to a property, a unit, a lease and a tenant, and each sends link_document with that record's kind and id<br>Records that are already linked are shown but cannot be picked; a tenant with the same number as a linked unit can still be picked, shown by a test<br>A test searches for a unit name that exists in two properties, and the results show which property each belongs to, using text that came from Rust<br>A search with no match shows a message instead of an empty area | Filtering keeps only the matching rows, so two rows reading 'Flat 1' appear with nothing to tell them apart<br>Already-linked records are found by id only, so linking unit 2 also blocks lease 2 | 7 |
| Refusals are visible and only one panel is open | A refused change must be explained inside the open surface, and the page must never show two panels at once. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | A test rejects link_document and another rejects unlink_document; the alert is inside the dialog, and the shown Links are unchanged<br>The same refusal is not also shown on the page behind the dialog<br>With the surface open there is one element with role dialog, and Escape closes it and returns to the page<br>While a change is running, a second click does not send a second command, shown by a test | The refusal is drawn only in the page's own alert, which is hidden behind the surface<br>An old refusal from the page is shown in the surface as soon as it opens | 7 |
| No new rule is added in this phase | This phase must only shape and show data: labels are built in the Tauri layer, rules stay in rentbook-core and the UI computes nothing. 10: no reviewer could ask for more; 8: a competent, complete implementation; 7: the lowest acceptable. | `git diff --name-only` for this phase lists nothing under crates/<br>The UI joins no address, unit or tenant text to make a label, and changes no count itself after a link or unlink<br>The label for a property uses the existing address_label function, and lease labels reuse lease_label instead of a second copy of its format<br>The DocumentDto in contract.ts has links as a required field with the same three keys as Rust, and no test fixture uses a cast to leave it out<br>Styles for the editor are in ui/src/styles/components/document-links-editor.css, imported from ui/src/styles/index.css | links is optional in contract.ts so the old fixtures still compile, and the editor quietly shows no Links when it is missing<br>The editor builds the unit label by walking back up the record rows to find the property | 7 |

Healer hint: The most likely failure is a surface tied to the page's filtered list; keep the edited Document in its own state and replace it with the DocumentDto that each link or unlink returns.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Document aggregate with links | present: links Vec<DocumentLink> (document.rs:126-132); constructors attach (one link, :135), unlinked (:144), restore (:177) takes any Vec unchecked; is_linked_to (:218), has_links (:229). | `crates/rentbook-core/src/documents/domain/document.rs` | Extend this aggregate; no new type or table. |
| needs: add-link operation and duplicate-link protection | missing: no add_link. Only remove_links_to(kind, entity_id) (document.rs:224), already idempotent. Tests add links via into_parts().links.push + restore (use_cases.rs:430-432, 622-624). Nothing dedupes links in core or SQL. | `crates/rentbook-core/src/documents/domain/document.rs` | Add idempotent Document::link_to(link) returning whether it changed, with inv_d11_ test; reuse remove_links_to for unlink; switch fixtures to it. |
| Core attach flow | attach_document (use_cases.rs:19-43): record upload checks linked.exists then always builds a new Document; only the Unlinked branch calls find_by_address and returns AlreadyStored(id). Returns Result<DocumentId, AppError>. | `crates/rentbook-core/src/documents/application/use_cases.rs` | In the record branch after exists(), find_by_address; if found, get, link_to, save, return existing id. Return an outcome (saved/linked/already on record) instead of a bare id; update doc comment :17-18. |
| needs: link_document / unlink_document use cases | missing: application exports only attach_document, browse_documents, delete_document, list_documents, remove_lease_documents (application/mod.rs:11). LinkedEntityLookup::exists checks all four kinds (linked_entities.rs:18-30). | `crates/rentbook-core/src/documents/application/use_cases.rs` | Add both: get or DocumentNotFound, exists or UnknownLinkedEntity (link only; unlink should not require the record to exist), mutate, save. Both AppErrors exist. |
| Core tests encoding two Documents on one blob | inv_d4_blob_released_only_when_unreferenced (use_cases.rs:401), inv_d5_lease_documents_sharing_one_blob_release_it_once (:456), inv_d7_refusal_names_the_oldest_document_sharing_the_file (:503), a_record_upload_of_stored_bytes_is_still_accepted (:519, assert_ne ids). inv_d2 (:357) asserts only list lengths. | `crates/rentbook-core/src/documents/application/use_cases.rs` | Rewrite the four to the one-Document rule, never delete. |
| Command tests encoding two Documents on one blob | inv_s19_the_same_file_attached_twice_is_stored_once (documents_commands.rs:342, assert_ne), a_record_upload_of_already_stored_bytes_still_succeeds (:396, assert_ne), inv_d4_a_shared_file_stays_until_its_last_document_is_deleted (:448). | `src-tauri/tests/documents_commands.rs` | Rewrite in the phase that changes attach; inv_d4 becomes: deleting the one Document removes the blob and it leaves both records. |
| conflict: store tests that break under UNIQUE blob_address | an_address_stays_in_use_until_every_document_sharing_it_is_deleted (document_repository.rs:184) and find_by_address_names_the_oldest_copy (:383) save several Documents at one address. | `crates/rentbook-store/tests/document_repository.rs` | The migration 0010 phase rewrites both: second save at one address is Storage; oldest-copy behaviour moves to the old-vault migration test. |
| needs: DocumentRepository port | present: next_id, get, save (upsert, replaces links), delete, list_for, list_matching, all_links, find_by_address (earliest added_at, then lowest id), address_in_use (ports.rs:28-52). | `crates/rentbook-core/src/documents/application/ports.rs` | No new port method for link or unlink. |
| Repository implementations | SQLite write() upserts ON CONFLICT(id), deletes+reinserts links in a savepoint (document_repository.rs:258-289, 333-349), other SQL errors become Storage (:35-42). InMemory save is a plain put with no address check (unit_of_work.rs:567-655). | `crates/rentbook-store/src/document_repository.rs` | UNIQUE violations already surface as Storage. Make in-memory save return Storage when another id holds the address (parity with 0010). |
| conflict: shared contract suite does not cover documents | unit_of_work_contract! (core application/contract.rs:79) runs on InMemory and SQLite (store tests/unit_of_work_contract.rs) with zero document cases; SQLite document behaviour only in store tests/document_repository.rs. | `crates/rentbook-core/src/application/contract.rs` | INV-D tests on both repositories are not free: add link, unlink, dedupe and unique-address cases to contract.rs, register in the macro list, using tx.documents(). |
| guard g10: migration registration | static MIGRATIONS: [Migration; 8], versions 2-9; last is 0009_release_unstarted_holds.sql (migrations/mod.rs:3-12). Index = version-2, so migrations()[..8] builds a schema-9 vault. | `crates/rentbook-store/src/migrations/mod.rs` | Length 9 and Migration::new(10, include_str!("0010_...sql")). Old-vault test uses migrations()[..8]. |
| needs: 0008 document schema | present: documents_document(id PK, blob_address TEXT NOT NULL CHECK length 64, size, mime, original_name, added_at TEXT, viewable_kind NULL); documents_link(document_id, entity_kind, entity_id) no PK/UNIQUE/FK. Non-unique indexes link_by_entity, link_by_document, document_by_blob (0008_documents.sql:1-19). | `crates/rentbook-store/src/migrations/0008_documents.sql` | 0010: repoint and dedupe links before deleting rows, DROP INDEX documents_document_by_blob, CREATE UNIQUE INDEX on blob_address; consider UNIQUE on documents_link's three columns. |
| Migration execution | apply() runs each pending migration with execute_batch plus its schema_migrations row in one transaction, skips applied, refuses newer (vault migrations/mod.rs:65-85); runs on every unlock via open_unlocked (vault.rs:631-641). | `crates/rentbook-vault/src/migrations/mod.rs` | Plain SQL, no BEGIN/COMMIT. Failure rolls back but blocks unlock, so SQL must succeed on every reachable state. |
| Merge rule in SQL | added_at is zero-padded YYYY-MM-DD text; runtime oldest query is ORDER BY added_at, id LIMIT 1 (document_repository.rs:311-321). Bundled SQLCipher via rusqlite =0.43.0. Links read back in rowid order. | `crates/rentbook-store/src/document_repository.rs` | Same ORDER BY in a correlated subquery; keep link insertion order deterministic so links() equality holds. |
| needs: old-vault test pattern | present: documents_migration.rs builds old vault with confirm_setup_with(.., &migrations()[..N]) (:30-45), upgrades by lock + unlock_with_password_with(migrations()) (:116), counts schema_migrations rows (:107), re-unlocks for idempotency (:154). 0009 test inserts raw rows. | `crates/rentbook-store/tests/documents_migration.rs` | Copy with N=8; seed duplicates by repository save or raw SQL: 3+ copies, overlapping links, added_at ties, an Unlinked copy, unaffected rows. |
| Export/import and schema version | import() only checks manifest.schema_version <= supported and writes the DB unchanged (vault.rs:505-526); next unlock applies migrations (:631-641). Exports reject any listed blob address (snapshot.rs:93). src-tauri has no import/export command. | `crates/rentbook-vault/src/vault.rs` | Older exports get 0010 at first unlock after import. Test in store: export at schema 9 with duplicates, import, unlock, assert merged. No vault code change. |
| conflict: draft-lease discard deletes Documents | discard_lease_in (leases.rs:294-308) calls remove_lease_documents in the lease run, then blobs.remove per released address; core (use_cases.rs:216-238) deletes any Document whose only link was the lease. decisions.md:143 confirms keeping them as Unlinked; user confirmed building it THIS horizon (2026-12-12). | `crates/rentbook-core/src/documents/application/use_cases.rs` | INV-D5 reversal goes before or with linking. |
| Size of the INV-D5 reversal | Small: remove_lease_documents only remove_links_to + save, returns (); discard_lease_in drops its blob loop. Rewrite core inv_d5 (:424, :456) and command inv_d5_discarding_a_draft_lease_removes_its_documents_and_their_file (:464). No DTO, UI or schema change. | `src-tauri/src/commands/leases.rs` | ~2 functions, 3 tests. Removes one of two blob-removal paths. |
| attach_document command | Raw body + headers (read_upload :134-164; entityKind/entityId both or neither). attach_document_in (:169-207): size, record existence, blobs.put, core use case, returns u64. Refusal before put leaves no file; AlreadyStored comes after put, which writes nothing. | `src-tauri/src/commands/documents.rs` | Keep this order. Return a small serde camelCase DTO e.g. {documentId, outcome}. Tests use the u64 via attach()/file_on()/unwrap() (documents_commands.rs:152, 612-646): adapt helpers once. |
| needs: error mapping for link/unlink | present: DocumentNotFound and UnknownLinkedEntity map to own ErrorKinds (error.rs:187-194); DocumentAlreadyStored carries existingDocumentId (:344-350); Storage redacted (:207). | `src-tauri/src/error.rs` | No new ErrorKind needed; ERROR_KINDS unchanged. AlreadyStored stays for Unlinked uploads only. |
| needs: current Links of each Document for the UI | missing: DocumentDto = id, originalName, size, addedAt, viewableMime (documents.rs:28-36, document_row :371). BrowseDocumentsDto = documents, records, unlinkedCount, totalCount (:38-45). Core Documents carry links. the_browse_result_has_the_keys_the_ui_reads pins keys (documents_commands.rs:863-888). | `src-tauri/src/commands/documents.rs` | Per-Link Unlink on the Documents page needs links: [{kind,id,label}] from Rust. Update DocumentDto in contract.ts and pinned-keys tests (:321, :863). |
| needs: record choices and labels from Rust | present: browse_documents returns records for every property, unit, lease and tenant in display order with depth, Rust labels and counts (record_rows documents.rs:271-316, lease_label :319). Unit label alone lacks its property. | `src-tauri/src/commands/documents.rs` | 'Link to…' can list browsed.records without a new query. Link labels shown outside the tree need a fuller unit label (property + unit), built in Rust (g1). |
| guard g2: command registration | documents commands in build.rs COMMANDS (:34-38), generate_handler! (lib.rs:67-71), capabilities/default.json (:39-43); src-tauri/tests/commands.rs asserts all match and declared.len() == 37. | `src-tauri/tests/commands.rs` | link_document + unlink_document: edit all three and count to 39 in the same phase. |
| guard g4: IPC contract tests | contract.test.ts: COMMAND_ARG_KEYS equals generate_handler! names (:42), keys equal Rust params camelCased (:46), ERROR_KINDS equals enum in order (:52). attach_document is { args: NoArgs; result: number } (contract.ts:363). | `ui/src/ipc/contract.test.ts` | Registering in lib.rs breaks ui tests until contract.ts updated: same phase. Result types not checked automatically; update by hand. |
| guard g9: invariant ids | INV-D ids run to inv_d10 (document.rs:295, use_cases.rs:470-699); next free INV-D11. | `crates/rentbook-core/src/documents/application/use_cases.rs` | Suggested: D11 link idempotent, D12 unlink keeps the Document, D13 one Document per blob. Keep d4/d5/s19 names on rewritten tests. |
| guard g6/g11: gates | No .github folder; gates run by hand per decisions.md. | `docs/roadmaps/rentbook/decisions.md` | Every phase runs all Rust and UI gates itself; no CI; no push. |
| needs: record Documents tab on all four kinds | present: shared DocumentsPanel at PropertiesScreen.tsx:283 (property and unit, opened :180/:207), TenantsScreen.tsx:159, LeaseDetail.tsx:242. Property/unit/tenant open in a SlideOver; lease is an inline tab. | `ui/src/screens/DocumentsPanel.tsx` | One DocumentsPanel change covers every record kind; 'Link existing…' belongs there. |
| DocumentsPanel actions today | Single-file input (:88), View, Delete with confirm via delete_document (:73-83, :112-137). Ignores attach_document's result; lists with list_documents (direct links only). Tests: attach (:67), delete (:165), cancel (:179) in DocumentsPanel.test.tsx. | `ui/src/screens/DocumentsPanel.tsx` | Replace Delete with Unlink before or with linking; rewrite the two delete tests; show 'already stored, now linked' from the result. |
| Documents page tile actions | DocumentTile has Open and Delete with confirm 'Delete this document and its links?' (DocumentsScreen.tsx:136-189). Screen owns all state (:201-214), reloads via browse(args), viewer in a SlideOver (:347). | `ui/src/screens/DocumentsScreen.tsx` | Add 'Link to…' per tile opening a SlideOver owned by the screen with current Links + Unlink and the record list; browse(args) after each change. |
| Batch report shape | BatchReport = { saved: number; refused: FileRefusal[] } (BatchUploadReport.tsx:9-12). uploadEach counts any resolved callRaw as saved (DocumentsScreen.tsx:53-78). Summary texts pinned in DocumentsScreen.upload.test.tsx (:183, :201, :230, :299); its fake callRaw resolves a DocumentDto (:35). | `ui/src/screens/BatchUploadReport.tsx` | Add a separate linked count ('already stored, now linked' / 'already here') from the returned outcome; update fakes. |
| needs: reusable picker | missing as generic: TenantPicker.tsx tied to TenantDto, searches client-side (:17-24). DocumentFilterColumn mixes All/Unlinked rows and search with record rows. | `ui/src/screens/TenantPicker.tsx` | Two small pickers: a record picker over browsed.records and a document picker over browse_documents with search. Borrow TenantPicker's pattern; don't generalise it. |
| conflict: nested SlideOver | SlideOver listens for Escape on window with no stacking (SlideOver.tsx:18-24); DocumentsPanel is already inside a SlideOver for properties, units and tenants. | `ui/src/screens/SlideOver.tsx` | Render the 'Link existing…' picker inline in DocumentsPanel, not as a second SlideOver. |
| Blob removal paths | Only two callers of blobs.remove: delete_document_in (documents.rs:351-360) and discard_lease_in (leases.rs:303-305), best-effort after commit. address_in_use used only by core delete_document and remove_lease_documents (use_cases.rs:211, 233). | `src-tauri/src/commands/documents.rs` | Unlink must never touch blobs. Keep address_in_use this horizon; removal is optional cleanup after UNIQUE. |
| Blobs::put on stored bytes | put returns early when the address file exists without checking it, rewrites a missing one (blob_store.rs:42-53). Address is a keyed HMAC, so equal address = equal bytes. | `crates/rentbook-vault/src/blob_store.rs` | No vault change; damaged blob still shows only on viewing (out of scope). |
| conflict: phase order | Until attach links instead of copying, record uploads insert a second row per address (use_cases.rs:28-33); h22 roadmap (:706-708): record-tab Unlink before or with linking, 0010 after it. | `docs/roadmaps/rentbook/horizons/horizon-22-documents-gallery-screen-roadmap.md` | Order: core link/unlink + attach change + INV-D5 reversal; commands + contract + DocumentsPanel Unlink; pickers; 0010 after the attach change. Never ship UNIQUE before the attach change. |
| next_id after merge | next_id is MAX(id)+1 in both repositories (document_repository.rs:353-365; unit_of_work.rs:568), so merged-away ids can be reused; no FK on links. | `crates/rentbook-store/src/document_repository.rs` | The 0010 test must assert no orphan links remain. |

## Repo guards this plan works under

| Guard | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | All domain rules, persistence and crypto live in Rust; the UI never computes anything (balances, counts, roll-ups, labels, link targets) and only renders what commands return. | always (design rule) | docs/adr/0001-tauri-rust-core.md | 2, 3, 5, 6 |
| g2 | build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json must match, and the declared command count must equal exactly 37 (line 671); every new command updates all of them and the count. | on cargo test --workspace | src-tauri/tests/commands.rs | 2, 3, 5, 6 |
| g3 | tauri.conf.json csp and devCsp must equal pinned strings exactly (blob: only in img-src and frame-src). | on cargo test --workspace | src-tauri/tests/csp.rs | all |
| g4 | Every command in contract.ts must be registered in lib.rs and only those; argument keys must match Rust parameter names camelCased; ERROR_KINDS must match the ErrorKind enum in src-tauri/src/error.rs. | on npm test (ui) | ui/src/ipc/contract.test.ts | 2, 3, 5, 6 |
| g5 | #![forbid(unsafe_code)] in all 4 crates (core, vault, store, app). | on compile | crates/*/src/lib.rs, src-tauri/src/lib.rs | 1, 2, 3, 4, 5, 6 |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass, plus ui typecheck, vitest and build. | phase verification | docs/roadmaps/rentbook/decisions.md (horizon 1 gates) | 1, 2, 3, 4, 5, 6 |
| g7 | rentbook-core normal deps are only thiserror and time; no Tauri, SQLite, network or crypto deps (hashing stays in rentbook-vault). | always (design rule) | crates/rentbook-core/Cargo.toml / decisions.md horizon 1 | 1, 2, 3, 4, 5 |
| g8 | Leases never end automatically. | always (design rule) | docs/adr/0002-leases-never-end-automatically.md | all |
| g9 | Every in-scope invariant gets a unit test named with its INV id (used: inv_d2–inv_d10, inv_s1–inv_s21; next free INV-D11, INV-S22; INV-D1 reserved), and fixtures use invented data only. | phase verification | docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 2, 3, 4, 5, 6 |
| g10 | Store migrations are registered in static MIGRATIONS: [Migration; 8] (versions 2–9 via include_str!); migration 0010 must bump the array length and be applied to old vaults and imports. | on cargo test --workspace | crates/rentbook-store/src/migrations/mod.rs | 4 |
| g11 | No phase pushes to a remote; push only when the user explicitly asks. | always | docs/roadmaps/rentbook/decisions.md (horizon 1/2) | all |

## Out of Scope

- Documents in encrypted export/import or a backup screen: the user chose linking first; it stays an open must-do, and 0010 only has to keep today's export and import working.
- Renaming a Document and adding a note: needs new columns and its own migration; the merge keeps the oldest Document's name.
- Lightbox with previous/next and link chips: a separate viewing feature; the existing DocumentViewer stays.
- Selection tray, tick boxes and bulk Link to… or Delete: needs batch commands and partial-failure reporting; this horizon links one Document at a time.
- Linking from inside an Unlinked upload's Already-stored refusal: that refusal keeps only See existing, as confirmed.
- Link roles such as guarantee, and links to vendors, expenses or deductions: those record kinds and roles are deferred until their features exist.
- Near-duplicate detection (same name, or a re-scan with different bytes): 'the same file' means identical bytes only.
- Checking or repairing damaged blobs when stored bytes are uploaded again: needs its own decision; damage is still reported on viewing.
- Cleaning up stray blob files that no Document uses: harmless, and belongs with the backup/export work.
- Undoing or reviewing the merge: duplicates are byte-identical and the merge rule is confirmed, so no preview or undo is built.
- Changes to filter roll-up, search or count rules: the horizon 22 behaviour is reused as is.
- Manual checks of the older lease flows (the horizon 15 question): dropped by the user.
- Simplify or remove the address_in_use check in delete_document now that one blob has one Document — fails 'needed now': the check stays correct and harmless.
- Unique index on documents_link — fails 'needed now': Document::link_to prevents repeats and the migration adds none.
- One generic picker shared by tenants, records and documents — fails 'not speculative abstraction': each picker shows different rows.

## Required Materials

| What | Kind | Why | How to get it |
|---|---|---|---|
| A copy of the real vault folder | dataset | Migration 0010 merges duplicates for good at the next unlock, and the app has no backup command; the copy is the only way back. | Before the first unlock with a build containing migration 0010 (development runs included), close the app, copy the whole app data folder elsewhere, and check that `diff -r <vault folder> <copy>` prints nothing. Needed by: merge-duplicate-documents. |

## Success Criteria

- Done when all of these hold. (1) LINK: from a Document on the Documents page ('Link to…') and from a property, unit, lease or tenant Documents tab ('Link existing…'), the landlord picks a target and the Document then shows on that record and in its filter and counts, with the same Document id and no new blob file. Linking to a record it is already on leaves exactly one Link and is not an error. An unknown Document or record is refused, changing nothing. (2) UNLINK: from the record tab and from the Documents page, only the chosen Link goes. The Document row, its other Links and its blob stay. Removing the last Link leaves an Unlinked document, listed under the Unlinked filter and still viewable. (3) RECORD UPLOAD OF STORED BYTES: attaching on a record tab, or uploading or dropping on a record filter, adds a Link to the existing Document, returns its id, and creates no Document row and no blob file. The panel or batch report says the file was already stored and is now linked, counted apart from 'saved' and 'refused'. Unlinked uploads of stored bytes are still refused as Already stored with See existing. (4) MERGE: migration 0010, run on a vault built at schema version 9 with duplicate Documents, leaves one Document per blob_address. The survivor is the oldest (earliest added_at, then lowest id) and keeps its own id, name and date. It carries the de-duplicated union of all Links, no Link points to a removed Document, non-duplicates are untouched, and every surviving blob still opens. Afterwards the database rejects a second row with the same blob_address. A fresh vault, a vault without duplicates and import of an older export also open correctly. (5) The rules live in rentbook-core with new INV-D tests (next free number is INV-D11) passing on both the in-memory and SQLite repositories. Tests that expected two Documents sharing one blob are rewritten to the one-Document rule, not deleted. (6) cargo build, test, clippy and fmt and the ui typecheck, vitest and build all pass with every repo guard on, including the registered-command count and the IPC contract.
- Change draft discard to keep its documents: Discarding a draft lease leaves its Documents stored, viewable and listed as Unlinked, proven by the rewritten inv_d5 tests
- Replace Delete with Unlink on record tabs: An Unlink button on every record's Documents tab that removes just that Link and keeps the Document
- Change record uploads to link stored files: Record uploads of already-stored bytes that return the existing Document's id and are reported as linked, with no new Document or blob file
- Remove duplicate documents and block new ones: Migration 0010, which leaves exactly one Document per stored file with every Link kept and refuses new duplicates
- Add Link existing to record tabs: A 'Link existing…' picker on every record's Documents tab that links a stored Document to that record
- Add Link to on the Documents page: A 'Link to…' surface on the Documents page that shows a Document's Links and adds or removes them one at a time

## Candid Review

**Go.** Biggest worry: The merge is irreversible and runs by itself at the next unlock, dev runs included (one app data folder, lib.rs:23). The app has no backup command.

- Document and Link rows: ESTIMATE 0.5 KB x 5,000 = ~2.5 MB vs local disk — ok
- browse_documents reply with Links: ESTIMATE 0.5 KB x 5,000 = ~2.5 MB vs no fixed limit; 25 MiB file already crosses the bridge — ok
- Blob files: 0 new bytes per link; today 26 files = 5.8 MB vs local disk — ok

## Alignment Preview

The user accepted the first preview (no redirects). Concerns raised and what was done:

- merge backup only in undo note — applied: first change of merge phase
- upload reply lacks stored name — applied: originalName
- link/unlink results edited twice — applied: return DocumentDto from the start
- phase-count: 6 — kept six, per reviewer's own fix

## Quality Gate

Full path, one pass. No blockers raised, so the optional verification call was not needed.

- **Accepted debt (major):** phase size. Phases 2, 3, 5 and 6 list 14, 13, 15 and 11 files against a guideline of 10. Much of it is one-line command registration. The user approved six phases at the preview, after being told that four touch 11–14 files; the code check then added two files to phase 2 and one to phase 5.
- **Accepted debt (minor):** `remove_lease_documents` keeps its name although it will only remove Links.
- **Applied directly:** reasons for the ordering, the vault copy listed as a required material, a clearer one-panel check, repeated out-of-scope entries merged.
- **Citations:** 62 statements about existing code confirmed by script.

Verdict: passed, with the phase-size issue accepted.

## Cost

7 helper calls (one was resumed once to save its output) against a budget of 9–11.

## Full analysis

**Domain shape:** business — The objective is about rules a landlord recognises (one file is one Document, linked to or unlinked from rental records without being lost), and the migration only enforces that rule on existing data.

| Term | Meaning |
|---|---|
| Document | One stored file, kept once however many records it is linked to; the exact same file is never two Documents. |
| Link | A connection between a Document and one property, unit, lease or tenant; as a verb, to add that connection to an already-stored Document. |
| Unlink | To remove one Link while keeping the Document, its file and its other Links. |
| Unlinked document | A Document with no Links, waiting to be linked to a record. |
| Record | A property, unit, lease or tenant that a Document can be linked to. |
| Already stored | The state of an upload whose exact bytes belong to an existing Document: a record upload links that Document, an Unlinked upload is refused with See existing. |
| Delete | To remove a Document from every record together with its stored file, as opposed to Unlink. |
| Merge | To combine existing duplicate Documents that share one blob address into the oldest one, which keeps the union of their Links. |
| Documents | The part of the app that stores files and links them to records. |

**Assumptions**

- confirmed: A record upload (or a drop on a record filter) whose bytes are already stored LINKS the existing Document to that record instead of creating a copy; the batch report or panel says it was already stored and is now linked. This supersedes the h22 decision 'Until Link existing ships, Already stored is refused only for Unlinked uploads'.
- confirmed: Unlinked uploads of already-stored bytes keep the h22 Already-stored refusal with See existing.
- confirmed: This horizon also merges existing duplicate Documents (one blob address) into the oldest with the union of links (migration 0010) and makes blob_address unique.
- confirmed: The user chose this Documents-linking work over the documents-in-export/backup must-do for horizon 23; export stays the open must-do for a later horizon.
- confirmed: The old h15 question about manual lease-flow checks is dropped; the user checks those flows themselves.
- confirmed: Discarding a draft lease keeps its documents as Unlinked documents instead of deleting them (INV-D5 reversal, h22 decision), built in THIS horizon, before or with linking.
- decided (agreed Documents design + h22 roadmap): record tabs offer Unlink only; Delete lives only on the Documents page. Record-tab Unlink must land before or with linking and before migration 0010.
- confirmed: rename/note columns, lightbox, and selection tray / bulk actions stay out of scope.
- Input that exists: the Document aggregate with zero or more Links, find_by_address (already returns the oldest Document), save (replaces the stored Document with its Links), remove_links_to, browse_documents with Rust-built record labels, the shared DocumentsPanel and the BatchUploadReport. Core has no link, unlink or add-link operation yet.
- Linking is idempotent: a Document has at most one Link per record. Re-uploading a file already on that same record succeeds without a change and says it is already there. Unlinking a Link that is already gone changes nothing.
- A record upload that links an existing Document keeps that Document's name and added date; the uploaded file's name is not stored.
- 'Link to…' and 'Link existing…' each act on one Document per command call. 'Link existing…' lists and searches stored Documents through the existing browse_documents query. Record choices, labels and current Links come from Rust; the UI computes nothing.
- Without the lightbox's link chips, the Documents page shows a Document's current Links, each with an Unlink action, inside the 'Link to…' surface.
- attach_document must tell the UI whether the file was newly saved or linked to an existing Document; today it returns only an id, so its result contract changes.
- Migration 0010 can be plain SQL: each migration already runs in one transaction with its schema_migrations row. Correlated subqueries are enough, so it need not depend on window functions. The number of duplicates in the real vault does not affect correctness.
- The merge touches no blob files, because duplicates share one blob and the survivor still uses it. mime, size and viewable kind are taken from the survivor.
- The core rule checks find_by_address before saving; a UNIQUE violation is only a backstop and surfaces as an internal storage fault, per the horizon 6 decision.
- Horizon 22's tauri:dev hand check passed (state.md), so drops and PDF preview are a working base.
- confirmed at the preview (2026-12-12): merged copies keep the oldest one's name and date; the other copies' names are lost. One document is linked at a time.

**Risks**

- Migration 0010 is irreversible on real data and runs at unlock. If Links are not repointed before duplicate rows are deleted, they are silently lost, because documents_link has no foreign key. A failing migration blocks unlocking the vault. It needs a schema-9 vault test with three or more copies, overlapping Links, same-day added_at ties and an Unlinked copy.
- Ordering: the UNIQUE index must not land before record uploads stop creating copies, or those uploads fail with a storage fault. A later phase must not reintroduce a save path that skips find_by_address.
- documents_link has no uniqueness constraint, so a naive link union or repeated linking can store the same Link twice and show duplicate rows or wrong counts.
- Simplifying INV-D4 (address_in_use) too early could remove a blob another Document needs, or leave blobs behind. It is safe only once UNIQUE is in force and every blob-removal path (delete_document, remove_lease_documents) is checked. The fallback is to leave the check in place.
- Blobs::put skips the write when the address already exists and does not check the file, so linking to a Document with a damaged blob reports success although the landlord just supplied a good copy. The damage appears only on viewing (BlobTampered). A missing blob file is rewritten by put.
- The batch report knows only saved or refused. If 'already stored, now linked' is folded into 'saved', the landlord believes a second copy exists; if folded into 'refused', they believe the file is not on the record.
- Tests encode the old rule under similar names: inv_s19, inv_d4 and a_record_upload_of_already_stored_bytes_still_succeeds in src-tauri/tests/documents_commands.rs, and inv_d4, inv_d5_lease_documents_sharing_one_blob, inv_d7_refusal_names_the_oldest and a_record_upload_of_stored_bytes in core use_cases.rs. Line numbers in the briefs are stale. Deleting or loosening them would hide regressions.
- Repository parity: the in-memory repository does not enforce a unique blob_address, so core tests could pass on states SQLite rejects unless the shared contract suite covers it.
- On the Documents page a property or unit filter includes Documents linked below it. After unlinking from the property, a Document may stay listed through a lease, and 'unlink from this record' is ambiguous unless the UI names the exact Link.
- Scope size: link, unlink, two pickers, upload behaviour, migration and test rewrites are near the 3–5 phase limit. If something must slip, it is the INV-D4 simplification, not migration 0010.
