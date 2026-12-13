# Horizon 26 — Documents filters, bulk link and preview (Rentbook)

## 🎯 What are we trying to achieve?

The Documents page gets a real filter bar: tick several properties, units, leases or tenants, a file type, and All / Unlinked / Linked, with counts worked out in Rust. You can tick many documents and link or unlink them to records in one step that either fully happens or not at all. Opening a document shows one wide window with ‹ n of N ›, selection, its links and delete.

## 🧠 Why does this change need to happen?

Today the Documents page filters by one record at a time, links one document at a time, and its viewer shows the name and Close twice with no way to step to the next document. With dozens of scans per tenant, linking them one by one is the main pain.

## At a glance

- **Phases:** 7 (hard ceiling; Unlock restyle and bulk delete moved to the next horizon — see next-horizon-brief.md)
- **Complexity:** Medium-High — one changed query, one new command, four UI pieces that build on each other
- **Main risk:** the filter rules (roll-up, AND across drop-downs, OR within one) are easy to get subtly wrong; they are pinned by tests run against both storage implementations
- **Target:** a bulk link either changes every selected document or none; the UI computes no filter, count or type
- **Testing focus:** filter rules in both adapters (INV-D14–D16), all-or-nothing bulk link with a mid-batch failure (INV-D17), selection/range/tray, dialog tri-state and staging, preview keys and delete-then-next

## Order of work

```
Phase 1 — Add multi-record, file type and linked-state document filtering
        ↓  (the command needs the new query)
Phase 2 — Change browse_documents command to accept the new filters
        ↓  (the toolbar needs the new command)
Phase 3 — Replace Documents filter column with a filter toolbar
        ↓  (independent Rust slice; placed here so the UI phases after it can use it)
Phase 4 — Add all-or-nothing bulk link and unlink command
        ↓  (selection builds on the rewritten Documents page)
Phase 5 — Add document selection and a selection tray
        ↓  (the dialog needs the bulk command and the selection)
Phase 6 — Add the multi-document Link dialog
        ↓  (the preview reuses the dialog and the selection)
Phase 7 — Replace Documents viewer with a wide preview window
```

```mermaid
graph TD
  core-store-document-filtering["Add multi-record, file type and linked-state document filtering (core-store-document-filtering)"]
  browse-documents-command-filters["Change browse_documents command to accept the new filters (browse-documents-command-filters)"]
  documents-filter-toolbar["Replace Documents filter column with a filter toolbar (documents-filter-toolbar)"]
  bulk-link-documents-command["Add all-or-nothing bulk link and unlink command (bulk-link-documents-command)"]
  documents-selection-tray["Add document selection and a selection tray (documents-selection-tray)"]
  documents-multi-link-dialog["Add the multi-document Link dialog (documents-multi-link-dialog)"]
  documents-preview-window["Replace Documents viewer with a wide preview window (documents-preview-window)"]
  core-store-document-filtering --> browse-documents-command-filters
  browse-documents-command-filters --> documents-filter-toolbar
  documents-filter-toolbar --> documents-selection-tray
  bulk-link-documents-command --> documents-multi-link-dialog
  documents-selection-tray --> documents-multi-link-dialog
  documents-multi-link-dialog --> documents-preview-window
```

### Phase 1 — Add multi-record, file type and linked-state document filtering

Technical ID: `core-store-document-filtering` · Documents · cross-cutting · medium

**Goal** — Let the Documents query in rentbook-core and its two DocumentRepository adapters (in-memory and SQLite) filter Documents by several ticked records per kind (Property, Unit, Lease, Tenant), by file type (Images, PDFs, Other) and by linked state (All, Unlinked, Linked). Record filters roll up: a Property includes its Units and Leases, a Unit includes its Leases, and a Tenant never rolls up. Ticks in one drop-down combine with OR, and different drop-downs combine with AND. Return absolute per-record and per-type counts. cargo test --workspace passes, including the new INV-D14, INV-D15 and INV-D16 contract-harness cases run against both the in-memory and the SQLite DocumentRepository.

**Why** — The Documents page filters must be worked out in Rust, not in the browser (ADR 0001: the UI only renders). Today the query takes one record, puts every link into one OR set, and cannot filter by type or by linked state. The port and both adapters share the DocumentFilter struct, and the shared contract harness tests both adapters, so the port and both adapters must change in one compiling step. That makes this phase one dependency-closed slice across the domain, application and store layers.

**Changes**

- Add a FileType enum (Image, Pdf, Other) in the Document domain. Classify it from the sniffed viewable_kind: Png, Jpeg, Gif and Webp are Image, Pdf is Pdf, and no sniffed kind is Other. Store nothing new and add no migration.
- Change DocumentQuery to carry sets of property, unit, lease and tenant ids, a set of FileTypes, a LinkedState (All, Unlinked, Linked) and the name search. Keep refusing Unlinked combined with any ticked record as DocumentsError::UnlinkedWithRecord.
- Replace the single rolled-up link set in DocumentFilter with a list of link groups. Each drop-down becomes one group: an OR set that core has already rolled up (Property adds its Units and Leases, Unit adds its Leases, Tenant adds nothing). The groups are ANDed. Add a file-type set and a linked-only flag. Keep DocumentFilter::default() meaning all Documents.
- Update the in-memory list_matching in unit_of_work.rs. In the SQLite matching_clause, emit one EXISTS per link group, a viewable_kind IN (...) condition for file types, and an EXISTS for linked-only. Keep all SQL in rentbook-store.
- Extend the browse result with absolute per-type counts (Images, PDFs, Other). Like the per-record counts already do (inv_d10), they ignore active filters and search. Give each record row the label of its parent record, so the drop-downs can show it without UI computation.
- Add contract-harness cases that run against both adapters, plus core unit tests, named INV-D14 (AND across drop-downs, OR within, roll-up rules), INV-D15 (file type from the sniffed kind, type filter and type counts) and INV-D16 (Linked-only state). Use invented fixture data.

**Files / areas**

- crates/rentbook-core/src/documents/domain/document.rs
- crates/rentbook-core/src/documents/application/ports.rs
- crates/rentbook-core/src/documents/application/use_cases.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract.rs
- crates/rentbook-store/src/document_repository.rs
- crates/rentbook-store/tests/document_repository.rs
- crates/rentbook-core/src/documents/domain/mod.rs (re-export list (pub use document::{...}) must add the new FileType enum so application code and src-tauri can name it)
- crates/rentbook-core/src/documents/application/mod.rs (re-exports DocumentQuery/DocumentCounts from use_cases; the new LinkedState (and any link-group type) must be exported for src-tauri)
- src-tauri/src/commands/documents.rs (browse_documents_in builds DocumentQuery with a struct literal {search, unlinked_only, record} (line ~299); changing DocumentQuery's fields breaks the workspace build, so it needs a minimal mapping (single record -> one-entry set) in this phase; record rows (parent label) are also built here in record_rows)

**How to verify**

- INV-D14: AND across drop-downs, OR within, roll-up rules, same answer from both adapters — `cargo test --workspace inv_d14` runs at least one test listed in the unit_of_work_contract! macro in crates/rentbook-core/src/application/contract.rs, so it appears once for the in-memory harness and once for the SQLite harness (crates/rentbook-store/tests/unit_of_work_contract.rs) and passes in both
- INV-D15: file type comes from the sniffed kind; type filter and absolute type counts — A unit test in crates/rentbook-core/src/documents/domain/document.rs maps each of Png, Jpeg, Gif, Webp to Image, Pdf to Pdf and no sniffed kind to Other
- INV-D16: Linked-only state and Unlinked-with-record refusal — An inv_d16 contract case on both adapters: Linked lists every linked Document and no Unlinked one; All lists both
- Layer: roll-up and file type live in rentbook-core, SQL only in rentbook-store — `grep -rnE 'rusqlite|tauri' crates/rentbook-core/src` returns no line added by this phase

**Done when** — cargo test --workspace passes, including the new INV-D14, INV-D15 and INV-D16 contract-harness cases run against both the in-memory and the SQLite DocumentRepository. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g9: FileType, the link groups and the roll-up stay in rentbook-core with no rusqlite or tauri imports. SQL lives only in rentbook-store's matching_clause.
- g7: no migration. File type is derived from the existing viewable_kind column.
- g11: the new invariant tests are named inv_d14, inv_d15 and inv_d16 and use invented names only.
- g10: cargo build, test, clippy -D warnings and fmt --check pass at the end of the phase.
- g5: no unsafe code is added.
- g1/g2: browse_documents keeps its 49-count registration and four-argument signature in this phase; only browse_documents_in's internal DocumentQuery mapping changes, so contract.ts is untouched.

**Rollback** — No schema or contract leaves the workspace. Revert the phase commit to restore the single-record DocumentFilter.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| INV-D14: AND across drop-downs, OR within, roll-up rules, same answer from both adapters | Record filters combine exactly as specified in BOTH DocumentRepository adapters: ticks in one drop-down are ORed after core rolls them up (Property adds its Units and Leases, Unit adds its Leases, Tenant adds nothing), different drop-downs are ANDed, and each group may be satisfied by a different link row of the same Document. 10 = every combination below is pinned by an inv_d14 contract case run against InMemoryUnitOfWork and SqliteHarness; 8 = all rules correct and tested on both adapters with one minor combination untested; minScore is the acceptable bar. | `cargo test --workspace inv_d14` runs at least one test listed in the unit_of_work_contract! macro in crates/rentbook-core/src/application/contract.rs, so it appears once for the in-memory harness and once for the SQLite harness (crates/rentbook-store/tests/unit_of_work_contract.rs) and passes in both<br>With an invented Property P (Unit U, Lease L on U) and Tenant T: ticking P lists Documents linked to P, U or L; ticking U lists U and L Documents but not a P-only Document; ticking T lists only Documents linked to T directly<br>Ticking P in the Property drop-down and T in the Tenant drop-down lists a Document linked to L and separately to T (two different link rows), and does not list a Document linked to L only<br>Ticking two Properties in the same drop-down lists the union of both trees<br>A drop-down with nothing ticked adds no condition: the SQL built by matching_clause contains no link-group EXISTS for it, and DocumentFilter::default() still lists every Document<br>The existing inv_d8, inv_d9 and inv_d10 tests in crates/rentbook-core/src/documents/application/use_cases.rs still pass | SQLite clause joins documents_link once and requires one row to match both the Property group and the Tenant group, so a Document linked to L and T separately is missed (in-memory adapter passes, SQLite fails)<br>An empty group is still emitted like today's `AND (0` OR-list, so a drop-down with no ticks makes the whole query return nothing<br>Ticking a Tenant also pulls in that tenant's Leases<br>INV-D14 tests written only in crates/rentbook-store/tests/document_repository.rs, so the in-memory adapter is never checked | 8 |
| INV-D15: file type comes from the sniffed kind; type filter and absolute type counts | FileType is derived only from the stored sniffed viewable_kind (Png/Jpeg/Gif/Webp = Image, Pdf = Pdf, none = Other), the type filter matches it in both adapters including the NULL case, and per-type counts ignore every active filter and the search. 10 = every ViewableKind variant and the None case are covered and counts are proven filter-independent; 8 = correct with one variant untested. | A unit test in crates/rentbook-core/src/documents/domain/document.rs maps each of Png, Jpeg, Gif, Webp to Image, Pdf to Pdf and no sniffed kind to Other<br>An inv_d15 contract case on both adapters: filtering by Other lists a Document whose viewable_kind column is NULL even if its mime or file name says PDF; filtering by Image and Pdf together lists both kinds<br>In crates/rentbook-store/src/document_repository.rs the Other condition uses `viewable_kind IS NULL` (an `IN (...)` list alone cannot match NULL), and the stored kind texts it compares against are the ones viewable_kind_text writes (e.g. "pdf")<br>An inv_d15 test browses with a search and a record ticked and asserts the Images / PDFs / Other counts equal those of an unfiltered browse<br>No new file appears under crates/rentbook-store/src/migrations/ and the MIGRATIONS array length is unchanged | Other is filtered with `viewable_kind IN ('other')` or NOT IN, which silently drops rows where the column is NULL<br>Type counts are computed from the filtered Document list, so they change when a record is ticked<br>Classification uses the mime string, so a text file uploaded as application/pdf counts as a PDF | 8 |
| INV-D16: Linked-only state and Unlinked-with-record refusal | LinkedState::Linked lists only Documents with at least one link and combines with record and type filters; Unlinked combined with a ticked record of ANY kind is refused with DocumentsError::UnlinkedWithRecord. 10 = all four record kinds are checked for the refusal and Linked is combined with a group in a test; 8 = correct with the refusal tested for one kind. | An inv_d16 contract case on both adapters: Linked lists every linked Document and no Unlinked one; All lists both<br>browse_documents with LinkedState::Unlinked and only a Tenant (or only a Lease) ticked returns Err(AppError::Documents(DocumentsError::UnlinkedWithRecord)), not only when a Property is ticked<br>Unlinked combined with a file-type tick is allowed and lists only Unlinked Documents of that type<br>Linked plus a Unit tick returns the same list as the Unit tick alone | The refusal checks only the property id set, so Unlinked plus a ticked Tenant silently returns an empty list<br>Linked-only is implemented as NOT unlinked_only, so it behaves like All<br>Unlinked plus a file type is wrongly refused as UnlinkedWithRecord | 7 |
| Layer: roll-up and file type live in rentbook-core, SQL only in rentbook-store | The domain and application deliverables stay free of storage concerns: FileType, LinkedState and the roll-up into link groups are in rentbook-core with no rusqlite or tauri import, and rentbook-store receives already rolled-up groups and never queries properties, units or leases to expand them. 10 = the store adapter is a pure translation of DocumentFilter; 8 = clean split with a cosmetic leak (e.g. a store-side helper name that mentions roll-up). | `grep -rnE 'rusqlite\|tauri' crates/rentbook-core/src` returns no line added by this phase<br>FileType is declared in crates/rentbook-core/src/documents/domain/document.rs and re-exported from crates/rentbook-core/src/documents/domain/mod.rs<br>matching_clause in crates/rentbook-store/src/document_repository.rs reads only the documents_document and documents_link tables (no property, unit or lease table in its SQL)<br>DocumentFilter (crates/rentbook-core/src/documents/application/ports.rs) still has a Default whose meaning is 'list them all', and the in-memory list_matching in unit_of_work.rs applies the same groups with no SQL | The SQLite adapter expands a Property to its Units by joining a units table, so the in-memory adapter needs a different code path and the roll-up rule exists twice<br>FileType is computed only by a SQL CASE expression, so core has no enum and tests cannot classify a Document | 7 |

Healer hint: If the SQLite contract cases fail while in-memory ones pass, emit one separate `EXISTS (SELECT 1 FROM documents_link m WHERE m.document_id = d.id AND (...))` per non-empty group and use `viewable_kind IS NULL` for Other.

</details>

### Phase 2 — Change browse_documents command to accept the new filters

Technical ID: `browse-documents-command-filters` · Documents · interface · medium

**Goal** — Expose the new Documents query through the browse_documents Tauri command. It takes the ticked records, file types, linked state and search. It returns each DocumentDto with a fileType computed in Rust, plus per-type counts and parent labels on record rows. Every existing caller keeps working with no behaviour change. cargo test --workspace and the ui Vitest suite both pass with browse_documents on its new single filter argument, including the rewritten inv_d8 to inv_d10 and the new command-level INV-D14 to INV-D16 tests.

**Why** — The UI can only use the new filters once the command and its TypeScript contract carry them. Changing the command signature breaks the existing callers (the Documents page and the record-tab DocumentPicker) and the tests that check their arguments, so this phase moves those callers to the new argument shape. The next phase rewrites the Documents page tests properly, so here they only get their shared expected-arguments value changed. That avoids editing the same tests twice.

**Changes**

- Change browse_documents to take one Deserialize input struct, for example `filter: BrowseFilterInput` with search, linkedState, records [{kind,id}] and fileTypes. Follow the leases.rs input-struct pattern (#[serde(rename_all = "camelCase")]). Keep it a pub async fn using spawn_blocking(move || ...). Receive linkedState, record kind and fileTypes as Strings and parse them in browse_documents_in into the core enums (as EntityKind::parse already does), so a bad value becomes a Validation CommandError, never a deserialisation failure.
- Add fileType ('image' | 'pdf' | 'other') to DocumentDto. Add typeCounts to BrowseDocumentsDto. Add parentLabel to record rows. Update the_list_has_the_keys_the_ui_reads and the_browse_result_has_the_keys_the_ui_reads.
- Rewrite the browse() test helper in src-tauri/tests/documents_commands.rs (around line 1069) and the inv_d8, inv_d9 and inv_d10 tests on the new signature, keeping their names. Add command-level INV-D14, INV-D15 and INV-D16 tests. They cover multi-record AND/OR with roll-up, the type filter with counts, Linked-only, and Unlinked plus a record being refused as Validation.
- Mirror the new argument and DTO keys (camelCased) in ui/src/ipc/contract.ts, including COMMAND_ARG_KEYS.browse_documents = ["filter"].
- Change the browseArgs() helper in DocumentsScreen.tsx (line 32, which feeds the single browse_documents call at line 238) to build the new filter object from today's state. The single record becomes a one-entry records list, and unlinkedOnly becomes linkedState 'unlinked' or 'all'. Change nothing else in DocumentsScreen.tsx.
- Change DocumentPicker.tsx (line 37) to send the new shape with only the search set.
- In DocumentsScreen.test.tsx (line 23) and DocumentsScreen.upload.test.tsx (line 22), update the ALL_ARGS constant and the lines that build expected browse_documents arguments inline to the new filter shape. Add no helper file and rewrite no other DocumentsScreen test.
- Update the expected browse_documents arguments in DocumentsPanel.test.tsx (around lines 353-356) and ShellScreen.test.tsx (around lines 195-200).

**Files / areas**

- src-tauri/src/commands/documents.rs
- src-tauri/tests/documents_commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/DocumentPicker.tsx
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/DocumentsScreen.test.tsx
- ui/src/screens/DocumentsScreen.upload.test.tsx
- ui/src/screens/DocumentsPanel.test.tsx
- ui/src/screens/ShellScreen.test.tsx

**How to verify**

- BrowseFilterInput is parsed into the core query correctly and refusals keep their kind — browse_documents in src-tauri/src/commands/documents.rs takes exactly one parameter after session, `filter: BrowseFilterInput`, and BrowseFilterInput carries #[serde(rename_all = "camelCase")]
- DocumentDto.fileType, typeCounts and parentLabel are produced in Rust and mirrored exactly — the_list_has_the_keys_the_ui_reads and the_browse_result_has_the_keys_the_ui_reads in src-tauri/tests/documents_commands.rs assert fileType, typeCounts and parentLabel
- Existing callers send the new shape with no behaviour change — COMMAND_ARG_KEYS.browse_documents in ui/src/ipc/contract.ts is ["filter"] (replacing the old "unlinkedOnly" keys) and `cd ui && npm test` passes contract.test.ts
- Layer: the command maps input and output only — browse_documents_in in src-tauri/src/commands/documents.rs calls use_cases::browse_documents once and contains no property/unit/lease traversal to expand records

**Done when** — cargo test --workspace and the ui Vitest suite both pass with browse_documents on its new single filter argument, including the rewritten inv_d8 to inv_d10 and the new command-level INV-D14 to INV-D16 tests. Every check under *How to verify* passes its bar.

**Depends on** — Add multi-record, file type and linked-state document filtering

**Guards**

- g1: no command is added or removed, so the count stays 49 and build.rs, lib.rs and capabilities/default.json are unchanged. The command stays a pub async fn with spawn_blocking.
- g2: one argument with a comma-free type (filter: BrowseFilterInput). contract.ts mirrors its camelCased name and keys in the same commit. ERROR_KINDS is unchanged.
- g8: fileType, type counts, roll-up and parent labels are computed in Rust. The UI only passes them through.
- g6: the call-site edits compile under strict TypeScript with no unused leftovers.
- g11: the new tests carry INV ids and use invented data.
- g5: no unsafe code is added.
- g12: no window.alert or window.confirm is added.

**Rollback** — The browse_documents contract is internal to the app. Reverting this commit restores the old four-argument command together with contract.ts and its callers.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| BrowseFilterInput is parsed into the core query correctly and refusals keep their kind | The single camelCase filter argument maps one-to-one onto DocumentQuery: each records entry lands in the set for its own kind, linkedState and fileTypes map to the core enums, and bad input becomes a Validation CommandError. 10 = every malformed field has a test; 8 = mapping correct and the Unlinked-plus-record refusal tested. | browse_documents in src-tauri/src/commands/documents.rs takes exactly one parameter after session, `filter: BrowseFilterInput`, and BrowseFilterInput carries #[serde(rename_all = "camelCase")]<br>A command test with records [{kind:'property'},{kind:'tenant'}] proves the two are ANDed (different kinds) and two property entries are ORed (same kind)<br>A command-level inv_d16 test sends linkedState 'unlinked' with one record and gets ErrorKind Validation with the message "choose either unlinked files or a record, not both"<br>An unknown record kind or linkedState value yields ErrorKind Validation, never a panic or a silently ignored filter<br>inv_d8, inv_d9 and inv_d10 in src-tauri/tests/documents_commands.rs keep their names and pass through the rewritten browse() helper | All records are pushed into one set regardless of kind, so ticking a Property and a Tenant ORs them<br>An unrecognised linkedState string falls back to All instead of being refused<br>browse() test helper rewritten but inv_d10 renamed, so the INV id disappears | 7 |
| DocumentDto.fileType, typeCounts and parentLabel are produced in Rust and mirrored exactly | Every new value the UI will show is computed in Rust and serialised under the key contract.ts declares. 10 = the key-shape tests pin every new key and the parent labels for unit and lease rows; 8 = keys pinned, parent label rule tested for one kind. | the_list_has_the_keys_the_ui_reads and the_browse_result_has_the_keys_the_ui_reads in src-tauri/tests/documents_commands.rs assert fileType, typeCounts and parentLabel<br>A Document with no sniffed kind serialises fileType 'other'; a sniffed PNG 'image'; a sniffed PDF 'pdf'<br>A Unit row's parentLabel is its Property's label, a Lease row's is its Unit's, and Property and Tenant rows have none (null or absent, as contract.ts declares)<br>ui/src/ipc/contract.ts declares fileType: 'image' \| 'pdf' \| 'other' on DocumentDto, typeCounts on BrowseDocumentsDto and parentLabel on RecordRowDto with the same casing as the Rust serde output<br>The typed fixtures in the ui tests gain fileType consistent with their viewableMime (e.g. DocumentsPanel.test.tsx's "inventory.pdf" with viewableMime null gets 'other'), and `cd ui && npm run typecheck` passes | fileType derived in src-tauri from the file extension or mime, so inventory.pdf with no sniffed kind shows as 'pdf'<br>typeCounts summed from the filtered documents returned in this call instead of the absolute counts from core<br>Lease parentLabel set to the Property address instead of the Unit | 7 |
| Existing callers send the new shape with no behaviour change | DocumentPicker and the Documents page produce, in the new shape, exactly the query they produced before. 10 = each old state (all, unlinked, one record, search) has a test asserting its new argument object; 8 = all callers correct, one old state untested. | COMMAND_ARG_KEYS.browse_documents in ui/src/ipc/contract.ts is ["filter"] (replacing the old "unlinkedOnly" keys) and `cd ui && npm test` passes contract.test.ts<br>DocumentPicker.tsx sends filter {search, linkedState 'all', records [], fileTypes []}, matching its previous unfiltered search<br>DocumentsScreen.tsx browseArgs maps the old 'record' state to a one-entry records list and 'unlinked' to linkedState 'unlinked'; DocumentsScreen.test.tsx and DocumentsScreen.upload.test.tsx assert those objects via their expected-arguments constants<br>`git diff` for DocumentsScreen.tsx in this phase touches only browseArgs and its type | DocumentPicker sends linkedState 'linked', so Unlinked documents vanish from the record-tab picker<br>fileTypes omitted from the object while the TS type marks it optional, so Rust deserialisation fails at runtime although typecheck passes<br>Expected-argument constants updated but ShellScreen.test.tsx or DocumentsPanel.test.tsx still assert the four old keys | 7 |
| Layer: the command maps input and output only | The interface-layer deliverable does no filtering, roll-up, type classification or counting; it builds DocumentQuery, calls use_cases::browse_documents and maps the result. 10 = no loop over documents other than the DTO mapping; 8 = clean with a small helper that only renames enums. | browse_documents_in in src-tauri/src/commands/documents.rs calls use_cases::browse_documents once and contains no property/unit/lease traversal to expand records<br>fileType in document_row comes from the core FileType of the Document, not from viewable_mime strings<br>Type counts in BrowseDocumentsDto are copied from the core browse result, not computed by iterating browse.documents | Command expands a Property tick to its Units itself before calling core, duplicating the roll-up<br>typeCounts computed with browse.documents.iter().filter(...) in src-tauri | 7 |

Healer hint: If ui typecheck fails after adding fileType/typeCounts/parentLabel, update the typed DocumentDto and BrowseDocumentsDto fixtures in the four ui test files rather than making the new fields optional.

</details>

### Phase 3 — Replace Documents filter column with a filter toolbar

Technical ID: `documents-filter-toolbar` · Documents · interface · medium

**Goal** — Give the Documents page a toolbar with a name search, an All / Unlinked (count) / Linked switch, and multi-tick Property, Unit, Lease, Tenant and Type drop-downs that show counts and parent labels. Drop-down labels show the current picks, picks appear as removable chips, the page shows 'n of N', and Clear all resets everything. Choosing Unlinked disables and clears the record drop-downs. A file dropped on the page links only when exactly one record is ticked; otherwise it stays Unlinked. The Documents page renders the filter toolbar in place of the left filter column, and ui typecheck, Vitest and build pass with the rewritten DocumentsScreen filter and drop tests.

**Why** — This is the user-facing part of the chosen Documents design. All filter logic now comes from browse_documents, so the UI only keeps the ticked values and renders what Rust returns. The old left filter column must go in the same change, or strict TypeScript fails on unused code. This phase is also where the Documents page tests are rewritten, once.

**Changes**

- Add DocumentFilterBar.tsx with: a search input whose placeholder talks about the name only, not notes; a linked-state switch showing the unlinked count; five multi-tick drop-downs (Rust-provided records with count and parentLabel, and types with typeCounts); labels summarising the picks; removable chips; 'n of N' from the returned list length against totalCount; and Clear all.
- Delete DocumentFilterColumn.tsx and its DocumentFilter type. Make DocumentsScreen keep the ticked state, call browse_documents with it, and render the result. Do no roll-up, type classification or counting in the UI.
- Change the drop rule in DocumentsScreen: link uploads only when exactly one record is ticked across all drop-downs. With zero or several ticked, upload them Unlinked.
- Add ui/src/styles/components/document-filter-bar.css (under about 400 lines) and register it in ui/src/styles/index.css. Remove the dead filter-column rules from ui/src/styles/screens/documents.css.
- Rewrite the filter and drop tests in DocumentsScreen.test.tsx and DocumentsScreen.upload.test.tsx with invoke mocked and invented data. Cover multi-tick arguments, chips, Clear all, Unlinked disabling the record drop-downs, 'n of N', and the one-ticked-record drop rule.
- Append a horizon-26 line to decisions.md that supersedes the h22 rule ('a drop links to the active filter') with 'a drop links only when exactly one record is ticked, otherwise Unlinked'.
- Replace placeholderText(viewableMime) in the tile (DocumentsScreen.tsx around line 87, used near line 172) with a type label from DocumentDto.fileType ('image' → Image, 'pdf' → PDF, 'other' → File), and remove placeholderText, so the UI no longer classifies files.

**Files / areas**

- ui/src/screens/DocumentFilterBar.tsx
- ui/src/screens/DocumentFilterColumn.tsx
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/DocumentsScreen.test.tsx
- ui/src/screens/DocumentsScreen.upload.test.tsx
- ui/src/styles/components/document-filter-bar.css
- ui/src/styles/index.css
- ui/src/styles/screens/documents.css
- docs/roadmaps/rentbook/decisions.md

**How to verify**

- Toolbar state produces the right browse_documents filter — A test ticks two Properties and one Tenant and asserts browse_documents was last called with records containing exactly those three {kind,id} entries
- Layer: counts, parent labels and 'n of N' are rendered, not computed — Each record option shows its RecordRowDto.count and parentLabel; each type option shows its typeCounts value; the Unlinked switch shows unlinkedCount
- A drop links only when exactly one record is ticked — With exactly one ticked record the attach_document headers include entityKind and entityId for it (as uploadHeaders does today for the single record filter)
- Filter column removed and toolbar styles in their own file — ui/src/screens/DocumentFilterColumn.tsx no longer exists and `grep -rn DocumentFilterColumn ui/src` returns nothing

**Done when** — The Documents page renders the filter toolbar in place of the left filter column, and ui typecheck, Vitest and build pass with the rewritten DocumentsScreen filter and drop tests. Every check under *How to verify* passes its bar.

**Depends on** — Change browse_documents command to accept the new filters

**Guards**

- g8: the UI holds only the ticked values and renders the counts, labels and filtered list that Rust returns. 'n of N' only displays two numbers Rust returns.
- g6: DocumentFilterColumn.tsx and its exported type are removed in this phase, so nothing unused is left.
- g12: no window.confirm or window.alert is added.
- g11: Vitest fixtures use invented names. Nothing is copied from the prototype's data.ts.
- Stylesheet rule: the new styles go in their own components/document-filter-bar.css, registered in index.css, not appended to screens/documents.css.

**Rollback** — UI-only. Revert the commit to restore the filter column and the h22 drop rule, and drop the h26 decisions line.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Toolbar state produces the right browse_documents filter | Every toolbar interaction ends in exactly the filter object it implies, and the page never sends a combination Rust refuses. 10 = tests assert the argument object for multi-tick, type, Unlinked, chip removal and Clear all; 8 = all correct with one interaction untested. | A test ticks two Properties and one Tenant and asserts browse_documents was last called with records containing exactly those three {kind,id} entries<br>Choosing Unlinked disables the Property, Unit, Lease and Tenant drop-downs, clears their ticks and sends linkedState 'unlinked' with records [] (never unlinked plus a record)<br>Removing a chip unticks that option in its drop-down and re-queries; Clear all sends search null, linkedState 'all', records [] and fileTypes []<br>The name search still waits SEARCH_DELAY_MS (300 ms) before querying, and its placeholder text mentions the name only, not notes | Switching to Unlinked greys out the drop-downs but keeps the ticks in state, so the next call is refused with a Validation error<br>Removing a chip updates the chip list but not the drop-down, so the tick reappears on the next render<br>Clear all resets ticks but leaves the search text, so the list stays filtered | 7 |
| Layer: counts, parent labels and 'n of N' are rendered, not computed | The UI deliverable holds only ticked values and renders what browse_documents returns. 10 = no derived counts or classification anywhere in DocumentFilterBar.tsx or DocumentsScreen.tsx; 8 = clean with a trivial formatting helper. | Each record option shows its RecordRowDto.count and parentLabel; each type option shows its typeCounts value; the Unlinked switch shows unlinkedCount<br>'n of N' shows documents.length of the returned list and totalCount, and a test with a fixture where those differ asserts the exact text<br>DocumentFilterBar.tsx and DocumentsScreen.tsx contain no roll-up by depth, no classification from viewableMime or file name, and no counting with .filter(...).length over documents<br>The tile's type label comes from DocumentDto.fileType; grep finds no placeholderText or viewableMime-based classification left in ui/src/screens/DocumentsScreen.tsx. | N computed as the sum of record counts instead of totalCount<br>Ticking a Property also visually ticks its Units by walking depth, duplicating the Rust roll-up<br>Type option counts computed from the currently shown documents | 7 |
| A drop links only when exactly one record is ticked | Uploads carry entity headers only when exactly one record is ticked across ALL drop-downs. 10 = zero, one, two-in-one-drop-down, two-across-drop-downs and Unlinked are each tested; 8 = one of the two-tick cases untested. | With exactly one ticked record the attach_document headers include entityKind and entityId for it (as uploadHeaders does today for the single record filter)<br>With zero ticks, two ticks in one drop-down, or one Property plus one Tenant ticked, the headers have no entityKind or entityId<br>A ticked file type or a search alone does not make a drop link anywhere<br>These cases are asserted in DocumentsScreen.upload.test.tsx with invoke mocked | The rule counts ticks per drop-down, so one Property plus one Tenant links the upload to the Property<br>The drop links to the first of several ticked records | 8 |
| Filter column removed and toolbar styles in their own file | Nothing from the old left column survives and the new styles follow the stylesheet rule. 10 = no orphan class names anywhere; 8 = removed with one orphan rule left in documents.css. | ui/src/screens/DocumentFilterColumn.tsx no longer exists and `grep -rn DocumentFilterColumn ui/src` returns nothing<br>Every class name that only DocumentFilterColumn.tsx used no longer appears in ui/src/styles (grep each)<br>ui/src/styles/components/document-filter-bar.css exists, is under about 400 lines, and is imported in ui/src/styles/index.css<br>Each drop-down option is a checkbox with an accessible name containing the record label, reachable by Tab and toggled by Space | Component deleted but its .doc-filter-* rules left in ui/src/styles/screens/documents.css<br>Drop-down options are clickable divs with no checkbox role, so tests and keyboard users cannot tick them | 7 |

Healer hint: If the Unlinked tests fail with a Validation refusal, clear the record ticks in the same state update that sets linkedState to 'unlinked'.

</details>

### Phase 4 — Add all-or-nothing bulk link and unlink command

Technical ID: `bulk-link-documents-command` · Documents · cross-cutting · medium

**Goal** — Add one Tauri command, bulk_link_documents, that applies a list of per-record changes (link all or unlink all) to a list of Documents in one store transaction. Either every change lands, or none does: the first failure undoes everything. Linking to a record a Document is already linked to, or unlinking from one it is not linked to, changes nothing. A Document still has at most one Link per record. cargo test --workspace passes with bulk_link_documents registered as the 50th command. This includes both INV-D17 contract-harness cases (one proving that a failure in the middle of the batch rolls back every change), run against the in-memory and the SQLite unit of work, and the INV-D17 command tests.

**Why** — The multi-document Link dialog must change many Documents at once without ever leaving half of them changed, and that rule belongs in Rust (ADR 0001). The store already runs everything inside one on_documents closure as one transaction that commits only on success. So the work is a small loop over the existing link and unlink rules, plus a command. It is one small slice across layers (use case, harness tests, command, registration lists, contract) of about ten files. Only its command is used by a later phase, so it is planned as one cross-cutting phase.

**Changes**

- In use_cases.rs, add a LinkChange type (a DocumentLink plus whether to link all or unlink all) and a bulk_link_documents(documents, linked, ids, changes) use case. For each id, load the Document or return AppError::DocumentNotFound. For a link change, check LinkedEntityLookup::exists (AppError::UnknownLinkedEntity if it does not exist) and then call Document::link_to. For an unlink change, call remove_links_to. Save the Document only when something changed. Return Err on the first failure. Changes are applied in list order, so a record repeated in the list ends with its last change. Export the new names from documents/application/mod.rs.
- Add two contract-harness cases in crates/rentbook-core/src/application/contract.rs and list them in the unit_of_work_contract! macro. They then run for InMemoryUnitOfWork via unit_of_work.rs and for SqliteHarness via crates/rentbook-store/tests/unit_of_work_contract.rs. Case 1, inv_d17_bulk_linking_applies_every_change_in_one_run: links and unlinks across several Documents; existing links and absent unlinks are no change; one Link per record. Case 2, inv_d17_a_failure_inside_the_batch_changes_no_document: ids [existing, missing, existing], and separately an unknown record, each return Err, and every Document reads back exactly as before, including the one handled before the failure.
- In src-tauri/src/commands/documents.rs, add a Deserialize LinkChangeInput {kind: String, entityId: u64, link: bool} with #[serde(rename_all = "camelCase")]. Add `pub async fn bulk_link_documents(session, document_ids: Vec<u64>, changes: Vec<LinkChangeInput>) -> Result<(), CommandError>`, which uses spawn_blocking(move || bulk_link_documents_in(...)). bulk_link_documents_in parses each kind with EntityKind::parse and runs the use case inside ONE on_documents closure, building RepositoryLinkedEntities from tx.documents() as link_document_in does. The existing error kinds (DocumentNotFound, UnknownLinkedEntity, Validation) cover every failure.
- Register the command in src-tauri/build.rs COMMANDS, in the generate_handler! list in src-tauri/src/lib.rs, and as 'allow-bulk-link-documents' in src-tauri/capabilities/default.json. Change both count asserts in src-tauri/tests/commands.rs (lines 671 and 712) from 49 to 50.
- Add command tests named inv_d17_... in src-tauri/tests/documents_commands.rs. They link and unlink several Documents at once, and check that existing links and absent unlinks are no change. They check that a missing Document in the middle of the list, and an unknown record, are both refused, and that list_documents_in then shows every Document unchanged.
- Mirror the command in ui/src/ipc/contract.ts: args {documentIds: number[]; changes: LinkChangeInput[]}, result void, and COMMAND_ARG_KEYS.bulk_link_documents = ["documentIds", "changes"].

**Files / areas**

- crates/rentbook-core/src/documents/application/use_cases.rs
- crates/rentbook-core/src/documents/application/mod.rs
- crates/rentbook-core/src/application/contract.rs
- src-tauri/src/commands/documents.rs
- src-tauri/build.rs
- src-tauri/src/lib.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/documents_commands.rs
- ui/src/ipc/contract.ts

**How to verify**

- INV-D17: a failure anywhere in the batch changes no Document — inv_d17_a_failure_inside_the_batch_changes_no_document is listed in the unit_of_work_contract! macro in crates/rentbook-core/src/application/contract.rs and passes for InMemoryUnitOfWork and SqliteHarness
- INV-D17: link-all / unlink-all semantics and one Link per record — inv_d17_bulk_linking_applies_every_change_in_one_run links and unlinks across at least three Documents with mixed starting links and asserts every final link list
- Layer: the bulk rule lives in rentbook-core; src-tauri only parses and opens the transaction — LinkChange and bulk_link_documents are defined in crates/rentbook-core/src/documents/application/use_cases.rs and re-exported from crates/rentbook-core/src/documents/application/mod.rs

**Done when** — cargo test --workspace passes with bulk_link_documents registered as the 50th command. This includes both INV-D17 contract-harness cases (one proving that a failure in the middle of the batch rolls back every change), run against the in-memory and the SQLite unit of work, and the INV-D17 command tests. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g1: bulk_link_documents is added to build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json in this one commit, and both asserts in src-tauri/tests/commands.rs move from 49 to 50. It is a pub async fn using spawn_blocking(move ||.
- g2: both arguments have comma-free types (document_ids: Vec<u64>, changes: Vec<LinkChangeInput>). contract.ts and COMMAND_ARG_KEYS mirror documentIds and changes in the same commit. No new ErrorKind is added, so ERROR_KINDS is unchanged.
- g9: the bulk use case and LinkChange live in rentbook-core with no tauri or rusqlite imports. Parsing input and opening the transaction stay in src-tauri.
- g8: the all-or-nothing rule and the one-Link-per-record rule are enforced in Rust. The UI only sends the staged changes.
- g11: new tests are named inv_d17_... and use invented ids and names.
- g10: cargo build, test, clippy -D warnings and fmt --check pass. g5: no unsafe code.
- g6: the new contract.ts types are all used and strict.
- g12: no UI dialogs are added in this phase.

**Rollback** — The command is internal to the app, and nothing calls it until the Link dialog phase. Revert the commit to remove it, which also restores the count of 49.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| INV-D17: a failure anywhere in the batch changes no Document | The whole batch runs in one unit-of-work run, so any failure rolls back every earlier change in both adapters and at the command. 10 = failure in the middle, at the end, and on an unknown record each proven with a read-back on both harnesses and at command level; 8 = middle failure and unknown record proven on both harnesses. | inv_d17_a_failure_inside_the_batch_changes_no_document is listed in the unit_of_work_contract! macro in crates/rentbook-core/src/application/contract.rs and passes for InMemoryUnitOfWork and SqliteHarness<br>With ids [existing, missing, existing] the result is AppError::DocumentNotFound and the first Document reads back exactly as before (links and order)<br>A link change to a record that does not exist returns AppError::UnknownLinkedEntity and no Document changed<br>bulk_link_documents_in in src-tauri/src/commands/documents.rs calls on_documents exactly once, and a command test shows list_documents_in unchanged after a refused batch, with error kinds "DocumentNotFound" / "UnknownLinkedEntity"<br>An unknown kind string in changes is refused as Validation before any Document is touched | The command loops over document ids calling on_documents (or link_document_in) per id, so the first Document is committed before the missing one fails<br>The rollback case runs only against InMemoryUnitOfWork because it was added as a plain #[test] instead of to the macro list | 8 |
| INV-D17: link-all / unlink-all semantics and one Link per record | Linking an already linked record and unlinking an absent one change nothing; a Document never gets a second Link to a record; changes apply in list order. 10 = each of these plus an empty change list is tested; 8 = core cases tested, empty list untested. | inv_d17_bulk_linking_applies_every_change_in_one_run links and unlinks across at least three Documents with mixed starting links and asserts every final link list<br>Linking a record a Document already has leaves exactly one Link (Document::link_to already returns false for it) and does not save that Document<br>Unlinking a record from a Document that lacks it succeeds and leaves the Document unchanged<br>Unlinking from a record that no longer exists succeeds (unlink does not run the LinkedEntityLookup existence check)<br>The same record repeated with link then unlink ends unlinked | Unlink changes also call LinkedEntityLookup::exists, so a Document can never be unlinked from a deleted record<br>Links pushed directly onto the Document's links instead of through link_to, creating duplicate Links<br>Changes grouped by record before applying, so list order is lost | 8 |
| Layer: the bulk rule lives in rentbook-core; src-tauri only parses and opens the transaction | LinkChange and bulk_link_documents are application-layer code with no tauri or rusqlite dependency; the command only converts LinkChangeInput and wraps the call. 10 = the command body is parsing plus one use-case call; 8 = a small extra mapping in the command. | LinkChange and bulk_link_documents are defined in crates/rentbook-core/src/documents/application/use_cases.rs and re-exported from crates/rentbook-core/src/documents/application/mod.rs<br>`grep -nE 'tauri\|rusqlite\|serde' crates/rentbook-core/src/documents/application/use_cases.rs` shows no new import<br>bulk_link_documents_in contains no call to link_to or remove_links_to; it calls use_cases::bulk_link_documents with RepositoryLinkedEntities built from tx.documents()<br>No new ErrorKind variant is added to src-tauri/src/error.rs | The loop over ids and changes is written in the command, so the contract harness cannot test the all-or-nothing rule<br>LinkChange derives serde::Deserialize in core to reuse it as the IPC input | 7 |

Healer hint: If the SQLite rollback case fails, make sure the whole loop runs inside the single closure passed to harness.run / on_documents and returns Err without catching it.

</details>

### Phase 5 — Add document selection and a selection tray

Technical ID: `documents-selection-tray` · Documents · interface · medium

**Goal** — Let the user select several Documents on the Documents page. Each card gets a tick box that shows on hover and stays visible on every card once anything is selected. While anything is selected, a card click selects or deselects it instead of opening it. Shift+click selects the range between the last clicked card and this one, in the order the page shows. A dark tray at the bottom shows 'N selected', 'Select all N shown' or 'Deselect shown', and 'Clear'. After every reload, the selection drops ids that are no longer shown. DocumentsScreen.selection.test.tsx passes, covering tick boxes, click-to-select while selecting, Shift+click range, the tray buttons and pruning after reload. The rest of ui typecheck, Vitest and build also pass.

**Why** — Linking many Documents at once needs a way to pick them first. Selection is screen state only (which ids are ticked), so it lives in the UI and needs no Rust change. The tray's 'Link to…' button is added in the next phase together with the dialog it opens, so no dead button ships here.

**Changes**

- Move the DocumentTile component (the <li className="doc-tile"> markup around line 160 of DocumentsScreen.tsx) unchanged into ui/src/screens/DocumentTile.tsx. Then add a tick box (a real checkbox with an accessible name such as 'Select <file name>') and selected/selecting props. While selecting, a click on the card toggles selection; otherwise the card opens as today. Leave the per-tile Link… and Delete buttons as they are.
- Add ui/src/screens/documentSelection.ts with small pure helpers over an ordered list of shown ids: toggle one id; select the range from an anchor id to a target id (inclusive, in shown order, added to the selection); select all shown; deselect shown; and keep only ids still shown.
- Keep the selected ids and the range anchor in DocumentsScreen. Pass Shift+click to the range helper. After every browse_documents result, keep only the selected ids that are among the returned documents.
- Add DocumentSelectionTray.tsx, shown only while anything is selected. It has 'N selected'; a button reading 'Select all N shown' when some shown Documents are not selected and 'Deselect shown' when all are; and 'Clear'. There is no Delete button, because bulk delete is deferred.
- Add ui/src/styles/components/document-selection-tray.css for the tray (under about 400 lines) and register it in ui/src/styles/index.css. Add the few tick-box and selected-card rules next to the existing .doc-tile rules in ui/src/styles/screens/documents.css.
- Add DocumentsScreen.selection.test.tsx with invoke mocked and invented data. Cover: the tick box selects; a card click selects while selecting and opens otherwise; Shift+click selects a range in shown order; Select all shown / Deselect shown; Clear; and a reload drops ids no longer shown.

**Files / areas**

- ui/src/screens/DocumentTile.tsx
- ui/src/screens/documentSelection.ts
- ui/src/screens/DocumentSelectionTray.tsx
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/DocumentsScreen.selection.test.tsx
- ui/src/styles/components/document-selection-tray.css
- ui/src/styles/screens/documents.css
- ui/src/styles/index.css

**How to verify**

- documentSelection.ts helpers follow shown order — Range from an anchor to a target selects both ends and everything between them in the order the page shows, for both forward and backward clicks
- Card click opens or selects depending on whether anything is selected — Each card has a real checkbox named 'Select <file name>' (getByRole('checkbox', {name: 'Select ...'}) finds it)
- Selection tray text and buttons — No tray is rendered when nothing is selected
- Layer: selection is screen state only, tile extracted cleanly — No new invoke command name appears in this phase's diff

**Done when** — DocumentsScreen.selection.test.tsx passes, covering tick boxes, click-to-select while selecting, Shift+click range, the tray buttons and pruning after reload. The rest of ui typecheck, Vitest and build also pass. Every check under *How to verify* passes its bar.

**Depends on** — Replace Documents filter column with a filter toolbar

**Guards**

- g8: selection is only which ids are ticked. No filtering, counting or domain rule moves into the UI.
- g6: DocumentsScreen imports the moved DocumentTile, and every new helper is used. Nothing unused is left.
- g12: no window.alert or window.confirm.
- g11: test fixtures use invented names.
- Stylesheet rule: the tray has its own components/document-selection-tray.css, registered in index.css. Only the few tile rules go next to the existing .doc-tile rules.

**Rollback** — UI-only. Revert the commit to remove selection and the tray.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| documentSelection.ts helpers follow shown order | The pure helpers compute selections over the ordered list of shown ids. 10 = each helper has direct tests including reverse ranges and pruning; 8 = behaviour correct and covered through screen tests only. | Range from an anchor to a target selects both ends and everything between them in the order the page shows, for both forward and backward clicks<br>A range adds to the existing selection; it does not replace ids selected outside it<br>The prune helper keeps only ids present in the latest shown list, and DocumentsScreen applies it after every browse_documents result (including the reload after a delete)<br>Every exported helper in ui/src/screens/documentSelection.ts is used, and `cd ui && npm run typecheck` passes | Range computed over numeric ids, so a list sorted differently selects the wrong cards<br>Shift+click upward from the anchor selects nothing because the slice indices are not ordered<br>Pruning runs only when the filter changes, so a deleted Document stays counted in 'N selected' | 7 |
| Card click opens or selects depending on whether anything is selected | With nothing selected a card click opens the Document as before; with anything selected it toggles selection; the tick box always toggles without opening. 10 = all three plus Shift+click tested; 8 = all correct with Shift+click tested only one way. | Each card has a real checkbox named 'Select <file name>' (getByRole('checkbox', {name: 'Select ...'}) finds it)<br>Clicking the tick box selects the card and does not open the viewer<br>With one card selected, clicking another card's body selects it instead of opening it; with nothing selected the click opens it<br>Once anything is selected every card shows its tick box, not only hovered ones (a class or attribute on the list toggles this, checked in a test)<br>The per-tile Link… and Delete buttons still work unchanged | The checkbox sits inside the open button, so a click both selects and opens the viewer<br>The checkbox has no accessible name, so the tests rely on CSS selectors | 7 |
| Selection tray text and buttons | The tray appears only while something is selected and its labels reflect the shown list. 10 = every label state tested including after a filter narrows the list; 8 = labels correct, the after-narrowing state untested. | No tray is rendered when nothing is selected<br>It shows 'N selected' with the right N, 'Select all N shown' when some shown Documents are unselected, and 'Deselect shown' when all shown are selected<br>Clear empties the selection and hides the tray; there is no Delete button in the tray<br>DocumentsScreen.selection.test.tsx narrows the list with a new browse result and asserts both the pruned 'N selected' and the 'Select all N shown' count | 'Select all N shown' uses totalCount instead of the number of shown Documents<br>'Deselect shown' clears ids outside the shown list as well | 7 |
| Layer: selection is screen state only, tile extracted cleanly | Selection adds no command, no filtering and no domain rule to the UI; DocumentTile is moved, not rewritten. 10 = the moved tile diff is markup-identical apart from the new props; 8 = small incidental markup changes. | No new invoke command name appears in this phase's diff<br>ui/src/screens/DocumentTile.tsx keeps the doc-tile class names DocumentsScreen.tsx used before the move, and DocumentsScreen imports it<br>ui/src/styles/components/document-selection-tray.css exists, is imported in ui/src/styles/index.css, and the tick-box rules sit beside the .doc-tile rules in ui/src/styles/screens/documents.css | Selected ids are sent to Rust or stored in localStorage<br>Tile markup restructured while moving, breaking existing DocumentsScreen tests that relied on its class names | 7 |

Healer hint: If clicking the tick box also opens the Document, render the checkbox as a sibling of the open button (or stop the click there) rather than inside it.

</details>

### Phase 6 — Add the multi-document Link dialog

Technical ID: `documents-multi-link-dialog` · Documents · interface · medium

**Goal** — Add 'Link to…' to the selection tray. It opens a Link dialog with one row per record from BrowseDocumentsDto.records, each with a tri-state box. The box is ticked when every selected Document is directly linked to the record, shows a dash with 'on k of n' when only some are, and is empty when none are. Clicking a row stages 'link all' or 'unlink all'. Nothing is sent until 'Apply to N documents', which calls bulk_link_documents once and then reloads the page. A failure shows the reason in the dialog and changes nothing. DocumentLinkDialog.test.tsx passes. It proves the tri-state 'on k of n' rows, staged changes, a single bulk_link_documents call on Apply, and a failure leaving the dialog open. The rest of ui typecheck, Vitest and build also pass.

**Why** — This is the user's main complaint: linking several Documents to a record one by one. The user confirmed that the UI counts 'on k of n' from the direct links each selected DocumentDto already carries. The Rust command from the previous phase applies the change, all or nothing. The h23 rule 'Linking acts on one Document at a time' stops being true, so this phase records the new rule.

**Changes**

- Add DocumentLinkDialog.tsx taking the selected DocumentDtos, the records list and the call function. For each record row, count k = the selected Documents whose links contain that record (direct links only), out of n selected. Show a ticked box when k = n, a mixed box (aria-checked="mixed") with 'on k of n' when 0 < k < n, and an empty box when k = 0. Clicking stages link all (ticked) or unlink all (empty), and a mixed row can go back to unchanged. Add a record search, reusing matchingRecords and the depth styling, exported from DocumentLinksEditor.tsx.
- 'Apply to N documents' is disabled while nothing is staged. On click it calls bulk_link_documents once, with documentIds and changes [{kind, entityId, link}] for the staged rows only. On success, close the dialog and reload browse_documents. On failure, keep the dialog open, show the error message (for example DocumentNotFound or UnknownLinkedEntity), and keep the staged rows.
- Build the dialog in the page (no window.confirm). It closes on its Cancel button and on Escape. Its Escape handler calls stopPropagation, so a surrounding window (the later preview) does not close with it.
- Add a 'Link to…' button to DocumentSelectionTray.tsx, and have DocumentsScreen open the dialog with the selected Documents. The selection stays after Apply, and the existing after-reload rule prunes it.
- Add ui/src/styles/components/document-link-dialog.css (under about 400 lines) and register it in ui/src/styles/index.css.
- Add DocumentLinkDialog.test.tsx covering: the tri-state from mixed links; 'on k of n'; staging and un-staging; Apply sending one bulk_link_documents call with only the staged rows; a failure showing the reason and leaving the dialog open; and Escape. Extend DocumentsScreen.selection.test.tsx for tray 'Link to…' followed by a reload. Use invented data with invoke mocked.
- Append a horizon-26 line to docs/roadmaps/rentbook/decisions.md that supersedes the h23 line 'Linking acts on one Document at a time' with 'bulk linking allowed, all or nothing; still at most one Link per record'.

**Files / areas**

- ui/src/screens/DocumentLinkDialog.tsx
- ui/src/screens/DocumentLinkDialog.test.tsx
- ui/src/screens/DocumentLinksEditor.tsx
- ui/src/screens/DocumentSelectionTray.tsx
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/DocumentsScreen.selection.test.tsx
- ui/src/styles/components/document-link-dialog.css
- ui/src/styles/index.css
- docs/roadmaps/rentbook/decisions.md

**How to verify**

- Tri-state rows count direct links by kind and id — Rows expose aria-checked true / "mixed" / false, and the mixed row shows 'on k of n' with the actual numbers
- Staged changes sent once, only for staged rows — 'Apply to N documents' shows the selected count and is disabled while nothing is staged
- Failure keeps the dialog; Escape closes only the dialog — When bulk_link_documents rejects with a DocumentNotFound or UnknownLinkedEntity CommandError, the dialog stays open, shows that error's message text, keeps the staged rows, and browse_documents is not re-called
- Layer: the dialog only tallies and sends — DocumentLinkDialog.tsx contains a single invoke site, for bulk_link_documents

**Done when** — DocumentLinkDialog.test.tsx passes. It proves the tri-state 'on k of n' rows, staged changes, a single bulk_link_documents call on Apply, and a failure leaving the dialog open. The rest of ui typecheck, Vitest and build also pass. Every check under *How to verify* passes its bar.

**Depends on** — Add all-or-nothing bulk link and unlink command, Add document selection and a selection tray

**Guards**

- g8: the dialog only tallies the direct links already in the DocumentDtos (user-confirmed UI tally) and sends staged changes. The all-or-nothing rule, existence checks and one-Link-per-record rule run in Rust.
- g2: the call uses the documentIds and changes keys that the bulk command phase mirrored in contract.ts.
- g12: the dialog is in-page. No window.alert or window.confirm.
- g6: both DocumentLinksEditor and the dialog use the newly exported matchingRecords.
- g11: test fixtures use invented names.
- Stylesheet rule: the dialog has its own components/document-link-dialog.css, registered in index.css.

**Rollback** — UI-only. Revert the commit to remove the dialog and the tray button, and drop the h26 decisions line.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Tri-state rows count direct links by kind and id | For each record row, k is the number of selected Documents whose own links contain that exact {kind, id}; the row is checked at k = n, mixed with 'on k of n' at 0 < k < n, unchecked at 0. 10 = tested including a same-number Unit/Lease pair and a rolled-up-only link; 8 = core three states tested. | Rows expose aria-checked true / "mixed" / false, and the mixed row shows 'on k of n' with the actual numbers<br>A Document linked only to a Unit does not count toward its Property's row (no roll-up in the tally)<br>A Unit and a Lease with the same numeric id are tallied separately (the match uses kind and id)<br>The record search filters rows using matchingRecords exported from ui/src/screens/DocumentLinksEditor.tsx (today a non-exported function), and DocumentLinksEditor still uses it | Tally matches on id only, so Unit 3 shows as linked when a Lease 3 is<br>Tally walks depth to include child records, so a Property shows mixed when only its Unit is linked<br>matchingRecords copied into the dialog instead of exported | 8 |
| Staged changes sent once, only for staged rows | Clicks only stage; Apply sends exactly one bulk_link_documents call with the staged rows and then reloads. 10 = every click transition and the exact call payload are asserted; 8 = payload asserted, one transition untested. | 'Apply to N documents' shows the selected count and is disabled while nothing is staged<br>Clicking an empty row stages link all, a checked row stages unlink all, and a mixed row can be returned to unchanged<br>The test asserts exactly one invoke of bulk_link_documents with {documentIds, changes} where changes holds only staged rows as {kind, entityId, link}, and no link_document or unlink_document call<br>On success the dialog closes, browse_documents is called again, and the selection is kept (then pruned by the existing rule) | Apply sends every row, so untouched mixed rows go as link:false and remove partial links<br>The dialog loops over Documents calling link_document, losing all-or-nothing | 8 |
| Failure keeps the dialog; Escape closes only the dialog | A refused Apply shows the reason in the dialog and keeps the staged rows; Escape closes the dialog and stops there so an outer window-level keydown listener does not see it. 10 = both tested, including a window keydown spy; 8 = both behaviours present, the propagation untested. | When bulk_link_documents rejects with a DocumentNotFound or UnknownLinkedEntity CommandError, the dialog stays open, shows that error's message text, keeps the staged rows, and browse_documents is not re-called<br>Escape inside the dialog closes it and calls stopPropagation (the pattern DocumentPicker.tsx already uses: event.stopPropagation();), and a test with a window keydown listener shows that listener is not called<br>Cancel closes without any invoke; `grep -rn 'window.confirm\\|window.alert' ui/src/screens/DocumentLinkDialog.tsx` returns nothing | Escape handled with window.addEventListener in the dialog, so a surrounding SlideOver-style window listener also closes<br>The error rendered as '[object Object]' instead of the CommandError message<br>Staged rows reset after a failure, so the user must re-click everything | 7 |
| Layer: the dialog only tallies and sends | Existence checks, the one-Link-per-record rule and all-or-nothing stay in Rust; the dialog does no pre-validation that could disagree with them. 10 = the dialog has no logic beyond tally, staging and one call; 8 = a harmless guard (e.g. disabling Apply on empty selection). | DocumentLinkDialog.tsx contains a single invoke site, for bulk_link_documents<br>No client-side check skips sending a link because the record 'looks' already linked on some Documents<br>ui/src/styles/components/document-link-dialog.css exists and is imported in ui/src/styles/index.css | The dialog filters out Documents that already have the link before sending, so a stale list drops them silently<br>Apply retried per Document after a failure | 7 |

Healer hint: If the propagation test fails, handle Escape in the dialog's own onKeyDown and call event.stopPropagation() there instead of adding a window listener.

</details>

### Phase 7 — Replace Documents viewer with a wide preview window

Technical ID: `documents-preview-window` · Documents · interface · medium

**Goal** — On the Documents page, open a Document in one wide window (about 94vw by 88vh) instead of the slide-over viewer. The header shows '‹ n of N ›', the name, a Select toggle and ✕, where n of N counts through the current filtered order. The document is fitted on the left; a file that cannot be shown says 'This file can't be previewed here' with no button. The right side shows link chips with unlink, '+ Link to…', type · size · date, and 'Delete document…' with an in-page confirm. While anything is selected, the footer shows 'N selected · Link N to… · Clear'. Keys: ← and → flip, Space or X toggles selection, Esc closes. A click outside closes. PreviewWindow.test.tsx passes, covering navigation over the filtered order, keys, the selection footer, unviewable files, unlink, and delete-then-next. The Documents page opens PreviewWindow instead of the slide-over viewer, and ui typecheck, Vitest and build pass.

**Why** — The user complained that the preview showed the name and Close twice, had no previous/next, and had no way to select while viewing. Record tabs keep the existing DocumentViewer inside a SlideOver, so this is a new component used only on the Documents page. It reuses the existing single-document commands (view_document, unlink_document, delete_document) and the Link dialog from the previous phase, so no Rust change is needed.

**Changes**

- Add PreviewWindow.tsx. It takes the shown Documents in page order, the current index, the records list and the selected ids, plus callbacks for toggle-select, clear, reload and close. Header: '‹' and '›' buttons, 'n of N', the name, a Select toggle (aria-pressed) and ✕. No second title row.
- Left area: load the file with useDocumentBlobUrl and show an image or a PDF frame, fitted on a grey background. When viewableMime is null, never call view_document; show 'This file can't be previewed here' with no button.
- Right side (about 320px): link chips whose ✕ calls the existing unlink_document and then reloads; '+ Link to…' opening DocumentLinkDialog for this one Document; type · size · date; and 'Delete document…'. Delete shows an in-page confirm, then calls delete_document, reloads, and moves to the Document that followed it, or closes when it was the last in the order.
- Footer, while anything is selected: 'N selected · Link N to… · Clear', where Link N to… opens DocumentLinkDialog for the selected Documents.
- Keys on the window: ← and → flip, Space or X toggles selection of the current Document, Esc closes. Ignore these keys while the Link dialog or the delete confirm is open, and while focus is in a text field. A click on the backdrop outside the window closes it.
- In DocumentsScreen, replace the SlideOver + DocumentViewer viewing block (around line 396) with PreviewWindow. Open it from a card click (when not selecting) for every Document, including ones that cannot be shown. Keep the per-tile Link… slide-over as it is. DocumentViewer and SlideOver stay unchanged for record tabs.
- Add ui/src/styles/components/preview-window.css (under about 400 lines) and register it in ui/src/styles/index.css.
- Add PreviewWindow.test.tsx with invoke mocked and invented data. Cover: n of N and flipping by buttons and keys; Space/X selection and the footer; Esc and an outside click closing; Escape inside the Link dialog not closing the window; no view_document call for an unviewable file; unlink from a chip; and delete moving to the next Document or closing on the last. Update the viewer tests in DocumentsScreen.test.tsx that expected the slide-over.

**Files / areas**

- ui/src/screens/PreviewWindow.tsx
- ui/src/screens/PreviewWindow.test.tsx
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/DocumentTile.tsx
- ui/src/screens/DocumentsScreen.test.tsx
- ui/src/styles/components/preview-window.css
- ui/src/styles/index.css

**How to verify**

- 'n of N' and previous/next follow the filtered list Rust returned — The header shows '‹ n of N ›' where N is the number of shown Documents, not totalCount, and there is no second title row
- Keyboard and click-outside rules, including inside nested dialogs — Space and X toggle selection of the current Document and the Select toggle's aria-pressed follows; with anything selected the footer reads 'N selected · Link N to… · Clear'
- Unviewable files, chip unlink and delete-then-next — For a Document with viewableMime null (contract.ts declares viewableMime: string | null) no view_document call is made and the text 'This file can't be previewed here' shows with no button next to it
- Layer and scope: only the Documents page viewer is replaced — DocumentsScreen.tsx no longer renders `SlideOver title={viewing.originalName}` or imports DocumentViewer; the per-tile Link… SlideOver remains

**Done when** — PreviewWindow.test.tsx passes, covering navigation over the filtered order, keys, the selection footer, unviewable files, unlink, and delete-then-next. The Documents page opens PreviewWindow instead of the slide-over viewer, and ui typecheck, Vitest and build pass. Every check under *How to verify* passes its bar.

**Depends on** — Add the multi-document Link dialog

**Guards**

- g8: n of N is the position in the list Rust returned. Unlink, link and delete all go through Rust commands.
- g4: no CSP change. blob: URLs are already allowed in img-src and frame-src.
- g12: the delete confirm is in-page. No window.alert or window.confirm.
- g6: the DocumentViewer import and the viewing state are removed from DocumentsScreen. DocumentsPanel still uses DocumentViewer.
- g14: the agent does not launch the app. The tauri:dev hand check belongs to the user.
- g11: test fixtures use invented names.
- Stylesheet rule: the window has its own components/preview-window.css, registered in index.css.

**Rollback** — UI-only. Revert the commit to bring back the slide-over viewer on the Documents page.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| 'n of N' and previous/next follow the filtered list Rust returned | Position and flipping use the shown Documents in page order. 10 = buttons, arrow keys and both ends are tested, plus a reload while open; 8 = buttons and keys tested, ends untested. | The header shows '‹ n of N ›' where N is the number of shown Documents, not totalCount, and there is no second title row<br>‹ / › and ← / → move one Document in page order, and PreviewWindow.test.tsx asserts what happens at the first and last Document<br>Opening any card (including one with viewableMime null) opens PreviewWindow at that card's position | N taken from totalCount, so 'n of N' shows 3 of 42 while only 5 are shown<br>Index kept after a reload so it points at a different Document or past the end | 7 |
| Keyboard and click-outside rules, including inside nested dialogs | Space/X toggle selection, Esc closes, a backdrop click closes, and none of these fire while the Link dialog or delete confirm is open or focus is in a text field. 10 = every exception tested; 8 = keys tested, one exception untested. | Space and X toggle selection of the current Document and the Select toggle's aria-pressed follows; with anything selected the footer reads 'N selected · Link N to… · Clear'<br>Typing a space in the Link dialog's search field does not toggle selection<br>Escape inside the Link dialog closes only the dialog; a second Escape closes the window<br>A click on the backdrop closes the window; a click inside it does not | The window listens on window for Space, so typing in the dialog's search toggles selection<br>Escape in the delete confirm closes the whole window<br>Space on a focused button both activates it and toggles selection | 7 |
| Unviewable files, chip unlink and delete-then-next | Files Rust marks unviewable never trigger view_document; unlink and delete use the existing commands and the window lands on the right Document afterwards. 10 = every path tested with invoke call assertions; 8 = all present, delete-of-last untested. | For a Document with viewableMime null (contract.ts declares viewableMime: string \| null) no view_document call is made and the text 'This file can't be previewed here' shows with no button next to it<br>A link chip's ✕ calls unlink_document with {documentId, kind, entityId} and then browse_documents<br>'Delete document…' shows an in-page confirm; confirming calls delete_document, reloads, and shows the Document that followed it, or closes when it was the last in the order<br>`grep -rn 'window.confirm\\|window.alert' ui/src/screens/PreviewWindow.tsx` returns nothing | After deleting the last Document the index points past the list and the window renders empty or throws<br>After delete the window moves to the previous Document instead of the following one<br>useDocumentBlobUrl called with a null mime, firing view_document for an unviewable file | 8 |
| Layer and scope: only the Documents page viewer is replaced | PreviewWindow replaces the SlideOver + DocumentViewer viewing block in DocumentsScreen only; record tabs and shared components are untouched and every mutation goes through existing Rust commands. 10 = diff limited to the listed files; 8 = one incidental shared-file edit. | DocumentsScreen.tsx no longer renders `SlideOver title={viewing.originalName}` or imports DocumentViewer; the per-tile Link… SlideOver remains<br>`git diff` of this phase shows no change to ui/src/screens/DocumentViewer.tsx, ui/src/screens/SlideOver.tsx, ui/src/screens/DocumentsPanel.tsx or src-tauri/tauri.conf.json<br>PreviewWindow.tsx invokes only view_document (via useDocumentBlobUrl), unlink_document, delete_document and bulk_link_documents (through DocumentLinkDialog)<br>ui/src/styles/components/preview-window.css exists, is under about 400 lines and is imported in ui/src/styles/index.css | DocumentViewer changed to accept a null mime, altering record tabs<br>SlideOver import removed from DocumentsScreen, breaking the per-tile Link… panel | 7 |

Healer hint: If keys fire inside the Link dialog or delete confirm, gate the window's keydown handler on 'no nested dialog open and target is not an input' before acting.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: browse_documents pipeline | present but one record only: DocumentQuery{search,unlinked_only,record} -> rolled_up() -> DocumentRepository::list_matching(DocumentFilter{search,unlinked_only,links:Option<BTreeSet>}); store builds one EXISTS OR-ing all links, so no AND across drop-downs. Command browse_documents(search,unlinked_only,record_kind,record_id) -> BrowseDocumentsDto{documents,records{kind,id,label,depth,count},unlinkedCount,totalCount}. | crates/rentbook-core/src/documents/application/use_cases.rs | DocumentQuery gets sets of properties/units/leases/tenants + file types + linked state; DocumentFilter becomes ANDed link-groups (each an OR set rolled up in core) + type set + linked flag; matching_clause gets one EXISTS per group, a viewable_kind condition, and EXISTS for linked-only. |
| needs: second DocumentRepository implementation | present: InMemory list_matching in crates/rentbook-core/src/application/unit_of_work.rs:609; DocumentFilter::default() used in contract.rs:1092 and store tests document_merge_migration.rs, export_v1_fixture.rs, export_import_round_trip.rs. | crates/rentbook-core/src/application/unit_of_work.rs | Build every new filter field in both InMemory and Sqlite; keep Default = all. |
| needs: counts semantics | present, absolute: per-record counts with roll-up, total and unlinked, ignoring every active filter and search; no per-type counts. | crates/rentbook-core/src/documents/application/use_cases.rs | Decide absolute vs following other filters; per-type counts are new and computed in Rust. |
| conflict: Unlinked combined with record ticks | DocumentsError::UnlinkedWithRecord refuses unlinked_only + record (Validation), pinned by a_record_filter_that_cannot_be_followed_is_refused_as_validation. | crates/rentbook-core/src/documents/domain/errors.rs | Decide the rule for Unlinked + record ticks and update the error/test deliberately. |
| needs: file-type classification in Rust | present differently: Document has claimed mime and sniffed viewable_kind Option<{Png,Jpeg,Gif,Webp,Pdf}> stored in documents_document.viewable_kind; DTO exposes viewableMime only. | crates/rentbook-core/src/documents/domain/document.rs | Classify from viewable_kind in core domain: image kinds = Images, Pdf = PDFs, None = Other; no migration; SQL filters on viewable_kind. |
| needs: DocumentDto fields | present: {id, originalName, size, addedAt, viewableMime, links[{kind,id,label}]}; no type field; key sets pinned by the_list_has_the_keys_the_ui_reads and the_browse_result_has_the_keys_the_ui_reads. | src-tauri/src/commands/documents.rs | Add a Rust-computed fileType ('image'\|'pdf'\|'other') to DocumentDto, updating both key tests and contract.ts (g8). |
| needs: unit of work for all-or-nothing bulk ops | present: SqliteUnitOfWork::run one tx, commit only on Ok; InMemoryUnitOfWork stages likewise; on_documents(store,\|tx\|...) wraps run(); unit_of_work_contract! proves rollback for both. | crates/rentbook-store/src/unit_of_work.rs | Bulk link/unlink and bulk delete are core use cases looping inside one on_documents closure, Err on first failure; add a mid-batch rollback case to the contract harness. |
| needs: blob removal for bulk delete | present: delete_document returns Option<BlobAddress> when unused; delete_document_in removes blobs only after commit, ignoring errors. | src-tauri/src/commands/documents.rs | Collect released addresses inside the tx; remove after commit, ignoring failures. |
| needs: link existence and at-most-one-link rule | present: link_to returns false if present (inv_d12); remove_links_to idempotent; link_document checks LinkedEntityLookup::exists -> UnknownLinkedEntity; DocumentNotFound kind exists. | crates/rentbook-core/src/documents/application/use_cases.rs | Bulk link reuses link_to/remove_links_to; no-op for present/absent; existing ErrorKinds suffice. |
| guard g1: command count 49 | commands.rs asserts 49 at lines 671 and 712; commands listed in src-tauri/build.rs 34-40, lib.rs generate_handler! 70-76, capabilities/default.json 39-45; pub async fn + spawn_blocking. | src-tauri/tests/commands.rs | Two new bulk commands -> 51; update all three lists and both asserts in the same phase. |
| guard g2: contract.ts argument parsing | contract.test.ts parses Rust params with /(\w+):\s*([^,]+)/; comma in a type breaks it; Deserialize input structs are an established pattern (leases.rs:54/68). | ui/src/ipc/contract.test.ts | Use single-name args with comma-free types (document_ids: Vec<u64>, records: Vec<RecordRefInput>, ...) and mirror camelCased keys in contract.ts. |
| conflict: other browse_documents callers | DocumentPicker.tsx:37 (record-tab link existing) calls browse_documents with the old 4 args; DocumentsPanel.test.tsx:353-356 and ShellScreen.test.tsx:195-200 assert them. | ui/src/screens/DocumentPicker.tsx | Plan the small DocumentPicker + test call-site updates explicitly. |
| conflict: existing Rust browse tests to rewrite | src-tauri/tests/documents_commands.rs browse() helper (line 1069) on old signature; used by inv_d8, inv_d9 x2, inv_d10, search, unlinked, nesting, refusal, not-on-file and key-set tests; core use_cases.rs unit tests too. | src-tauri/tests/documents_commands.rs | Rewrite keeping inv_d8/9/10 names; add new tests beside. |
| conflict: existing Vitest tests that will break | DocumentsScreen.test.tsx (~25 tests) assumes left filter column, per-tile Link/Delete, inline confirm, DocumentViewer in SlideOver, single editor; DocumentsScreen.upload.test.tsx (13) assumes old drop rule and ALL_ARGS; App.test.tsx finds heading 'Unlock Rentbook' (lines 104,127,143,151,160,250,281) and button 'Unlock' (195). | ui/src/screens/DocumentsScreen.test.tsx | Rewrite both DocumentsScreen test files; keep heading 'Unlock Rentbook' accessible or update App.test.tsx. |
| needs: UnlockScreen and flow to RecoveryScreen | present: UnlockScreen(call,onUnlocked,onRecover); WrongPassword message vs errorMessage in same alert; App.tsx:153 onRecover -> recovery words; UnlockScreen.test.tsx 3 tests; styles ui/src/styles/screens/unlock.css. | ui/src/screens/UnlockScreen.tsx | Keep props and App wiring; restyle in place; decide how other errors show; update tests for new button text. |
| needs: idle auto-lock duration | present: DEFAULT_INACTIVITY_TIMEOUT 15 min (crates/rentbook-vault/src/vault.rs:40). | crates/rentbook-vault/src/vault.rs | 'Locked after 15 min idle' is accurate. |
| needs: DocumentViewer, SlideOver, useDocumentBlobUrl reuse | present: DocumentViewer renders its own header (the duplicate) and is used by DocumentsPanel; SlideOver has window-level Escape and scrim; useDocumentBlobUrl + createLoadLimiter reusable; view_document refuses non-viewable. | ui/src/screens/SlideOver.tsx | New PreviewWindow component; keep DocumentViewer/SlideOver for record tabs; never call view_document when viewableMime is null; nested Link dialog needs its own Escape handling. |
| needs: single-document link editor for reuse | present: DocumentLinksEditor(links,records,onLink,onUnlink) with matchingRecords search and depth styling. | ui/src/screens/DocumentLinksEditor.tsx | The tri-state multi-document dialog is new; reuse matchingRecords and depth styling. |
| needs: INV-D ids | present: inv_d2..inv_d13 used; next free INV-D14. | src-tauri/tests/documents_commands.rs | New invariants start at INV-D14 (filter AND/OR + type + linked, bulk link all-or-nothing, bulk delete all-or-nothing with blobs after commit). |
| guard g11: invariant tests and invented data | applies; fixtures use invented names. | src-tauri/tests/documents_commands.rs | INV-D14+ test names; invented data only, also in Vitest; never copy prototype data.ts names. |
| guard g8: Rust computes, UI renders | applies; h22 decision; UI today derives Image/PDF from viewableMime for placeholders. | docs/roadmaps/rentbook/decisions.md | Type, roll-up, AND/OR, linked state, counts in browse_documents; only k-of-n tally, Shift-range, n of N and selection in UI. |
| guard g12: no window.confirm/alert | applies; tile delete uses an in-page confirm. | ui/src/screens/DocumentsScreen.tsx | Tray and preview confirms are in-page. |
| guard g9: rentbook-core purity | applies. | crates/rentbook-core/src/documents/application/ports.rs | Bulk use cases and type enum free of rusqlite/tauri; SQL only in matching_clause. |
| guard g6: TS strict / no unused | applies; removing DocumentFilterColumn leaves unused exports. | ui/tsconfig.json | Delete/replace DocumentFilterColumn.tsx and its type in the same phase that switches to the toolbar. |
| guard g7: migrations | no migration needed for type classification. | crates/rentbook-store/src/migrations/mod.rs | Avoid migration 0011 this horizon. |
| needs: decisions to supersede | present: decisions.md:142 (h22 drop links to active filter), :154 (h23 one Document at a time). | docs/roadmaps/rentbook/decisions.md | Add h26 superseding lines; upload tests change to the one-ticked-record rule. |
| needs: prototype reference | present on branch prototype/login-documents-preview (7a14faa); main has no ui/src/prototype. | ui/src/prototype/screens/VERDICT.md | Reference only; drop 'search (name or note)' and 'Open in default app'. |
| needs: styles location | present: ui/src/styles/screens/{documents,unlock}.css, components/{documents,slide-over,document-links-editor}.css via styles/index.css. | ui/src/styles/screens/documents.css | Add per-component CSS files (filter bar, tray, link dialog, preview window) and register in index.css. |
| needs: blob URL CSP for preview | present: g4 pins blob: in img-src and frame-src only. | src-tauri/tauri.conf.json | Preview keeps img/iframe with blob URLs; no CSP change. |

## Repo guards this plan works under

| Guard | Enforces | Defined in | Phases |
|---|---|---|---|
| g1 | build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json list the same commands and the count is exactly 49 (asserted at lines 671 and 712); every command is pub async fn using spawn_blocking(move \|\|; a new command updates all lists and both counts. | src-tauri/tests/commands.rs | 1, 2, 4 |
| g2 | contract.ts commands equal the registered ones, argument keys equal Rust parameter names camelCased, ERROR_KINDS equals the ErrorKind enum in error.rs in order, currency and country lists match Rust. | ui/src/ipc/contract.test.ts | 2, 4, 6 |
| g3 | INV-S27: pinned signatures of export/import commands and exactly four #[tauri::command] in backup.rs; no command takes or returns a path from the webview. | src-tauri/tests/backup_commands.rs | all (repo-wide) |
| g4 | csp and devCsp in tauri.conf.json equal pinned strings; blob: allowed only in img-src and frame-src. | src-tauri/tests/csp.rs | 7 |
| g5 | #![forbid(unsafe_code)] in all crates. | crates/*/src/lib.rs, src-tauri/src/lib.rs, src-tauri/src/main.rs | 1, 2 |
| g6 | TypeScript strict mode, no unused locals or parameters, no switch fallthrough. | ui/tsconfig.json | 2, 3, 4, 5, 6, 7 |
| g7 | Store migrations sit in static MIGRATIONS: [Migration; 9] (versions 2-10); a new migration is 0011 and must bump the array length and apply to old vaults and imports. | crates/rentbook-store/src/migrations/mod.rs | 1 |
| g8 | Domain rules, persistence and crypto live in Rust; the UI never computes balances or touches keys; no shell, fs or http plugins in the webview. | docs/adr/0001-tauri-rust-core.md | 2, 3, 4, 5, 6, 7 |
| g9 | rentbook-core stays free of Tauri, SQLite, network and crypto. | docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 4 |
| g10 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass, plus ui typecheck, vitest and build. | docs/roadmaps/rentbook/vision.md, horizon-25 roadmap repoGuards | 1, 4 |
| g11 | Every in-scope invariant has a test named with its INV id (next free INV-D14), and fixtures use invented data only. | docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 2, 3, 4, 5, 6, 7 |
| g12 | UI code must never use window.alert or window.confirm; confirmations are built inside the page. | src-tauri/src/lib.rs (tauri-plugin-dialog init script; h24 discovery) | 2, 3, 4, 5, 6, 7 |
| g13 | No phase pushes to a remote unless the user explicitly asks. | docs/roadmaps/rentbook/decisions.md (horizon 2) | all (repo-wide) |
| g14 | Agents never launch the app and never touch ~/Library/Application Support/app.rentbook.desktop; running-app checks are the user's. | horizon-25 roadmap repoGuards (the user's real records) | 7 |

## Out of Scope

- Replace Unlock screen with split brand-and-form layout (brand panel, Show/Hide password, Caps Lock warning, WrongPassword red box, 'Unlocking…', 'Use recovery words instead'). Deferred by user choice at the alignment preview: next horizon.
- Document rename and note fields: deferred to the next horizon by the user.
- 'Open in default app': dropped by the user.
- Rust-computed 'on k of n' or roll-up inside the Link dialog: the user chose a UI tally from direct links.
- Restyling Setup, Recovery, Import or other auth screens: only Unlock was chosen.
- Changing the record-tab DocumentsPanel or the record pages' document buttons: only the Documents page, preview and Unlock change.
- Building or changing an idle auto-lock: the brand panel only mentions it.
- Change password and stray blob cleanup: open items from earlier horizons.
- Sorting, pagination or virtualised scrolling for the gallery: not asked for; h22 thumbnail loading rules stay.
- Merging the prototype branch or keeping ui/src/prototype code.
- Hand checks still owed from h23 to h25.
- Bulk delete command and tray Delete: deferred by user choice at the alignment preview (next horizon).
- Remove the per-tile Link… and Delete buttons and the page's single-document link slide-over once bulk delete lands, so cards match the chosen design (thumbnail, type badge, name, link chips). Next horizon, with bulk delete.

## Success Criteria

- (1) browse_documents takes several records, file types (Images/PDFs/Other), a linked state (All/Unlinked/Linked) and search. Rust computes roll-up, counts, search and type classification: a property includes its units and leases, a unit includes its leases, a tenant never rolls up; drop-downs combine with AND, ticks within one combine with OR. Rust contract-harness and command tests prove each rule, including counts per record row and per type. The UI only renders. (2) Documents page: a toolbar with name search, an All/Unlinked(count)/Linked switch, and multi-tick Property/Unit/Lease/Tenant/Type drop-downs with counts and parent labels; labels show the picks; removable chips, 'n of N' and Clear all. A drop links only when exactly one record is ticked, else it stays Unlinked. (3) Selection: cards have tick boxes visible on hover and on every card once anything is selected, and a card click then selects. Shift+click selects a range over the shown order. A tray offers Link to…, Select all N shown / Deselect shown, and Clear. The selection drops ids no longer shown after a reload. (4) Bulk link: a multi-document Link dialog with a tri-state box per record ('on k of n', tallied in the UI from the direct links in the DocumentDtos), staged changes and 'Apply to N documents'. One Rust command, bulk_link_documents, links and unlinks every selected Document in one transaction, all or nothing. A failure changes nothing and shows the reason. At most one Link per record. (5) Preview: one wide window (~94vw x 88vh) on the Documents page. Header '‹ n of N › · name · Select toggle · ✕' over the current filtered order. The document is fitted on the left; an unviewable file shows 'This file can't be previewed here' with no button. The right side has link chips with unlink, '+ Link to…', type · size · date, and 'Delete document…' with an in-page confirm, which moves to the next Document or closes if it was the last. While anything is selected the footer shows 'N selected · Link N to… · Clear'. Keys: ← → flip, Space/X toggle selection, Esc closes; a click outside closes. Record tabs keep their existing viewer. (6) cargo build/test/clippy -D warnings/fmt --check and ui typecheck/Vitest/build pass with 50 registered commands. Tests cover the filter rules (INV-D14 to INV-D16), all-or-nothing bulk link including rollback after a failure inside the batch for both units of work (INV-D17), selection/range/tray, dialog tri-state and staging, and preview navigation and keys. (7) decisions.md gets two superseding lines: bulk linking is allowed, all or nothing, still at most one Link per record (replacing h23 'one Document at a time'); and drops link only when exactly one record is ticked (replacing h22). Production code does not import ui/src/prototype.
- Add multi-record, file type and linked-state document filtering: cargo test --workspace passes, including the new INV-D14, INV-D15 and INV-D16 contract-harness cases run against both the in-memory and the SQLite DocumentRepository.
- Change browse_documents command to accept the new filters: cargo test --workspace and the ui Vitest suite both pass with browse_documents on its new single filter argument, including the rewritten inv_d8 to inv_d10 and the new command-level INV-D14 to INV-D16 tests.
- Replace Documents filter column with a filter toolbar: The Documents page renders the filter toolbar in place of the left filter column, and ui typecheck, Vitest and build pass with the rewritten DocumentsScreen filter and drop tests.
- Add all-or-nothing bulk link and unlink command: cargo test --workspace passes with bulk_link_documents registered as the 50th command. This includes both INV-D17 contract-harness cases (one proving that a failure in the middle of the batch rolls back every change), run against the in-memory and the SQLite unit of work, and the INV-D17 command tests.
- Add document selection and a selection tray: DocumentsScreen.selection.test.tsx passes, covering tick boxes, click-to-select while selecting, Shift+click range, the tray buttons and pruning after reload. The rest of ui typecheck, Vitest and build also pass.
- Add the multi-document Link dialog: DocumentLinkDialog.test.tsx passes. It proves the tri-state 'on k of n' rows, staged changes, a single bulk_link_documents call on Apply, and a failure leaving the dialog open. The rest of ui typecheck, Vitest and build also pass.
- Replace Documents viewer with a wide preview window: PreviewWindow.test.tsx passes, covering navigation over the filtered order, keys, the selection footer, unviewable files, unlink, and delete-then-next. The Documents page opens PreviewWindow instead of the slide-over viewer, and ui typecheck, Vitest and build pass.

## Candid Review

- **First preview: Rethink.** It objected that the plan built the Unlock restyle while deferring multi-link and preview next/previous, two of the user's three complaints, with a circular reason for deferring bulk link. The user chose its simpler path: Unlock and bulk delete moved to the next horizon; bulk link, selection, the Link dialog and the preview came in.
- **Final verdict: Go.** Biggest worry: 7 phases is the hard ceiling, and the preview window is last, biggest, depends on all six before it, and adds a fourth owed hand check after h23–h25.
- Size check — SQLite bind variables with every drop-down ticked: 2 × ~1,000 rolled-up records ≈ 2,000 vs 32,766 — ok.
- Size check — bulk_link_documents payload and one transaction: ~10 KB, ≤1,000 saves vs IPC MBs and no row limit — ok.

## Alignment Preview

- One redirect round (the Rethink above). Concerns fixed before the gate: phase 2 no longer edits the Documents tests twice (no browseArgsFixture.ts); the objective no longer promises Unlock or bulk delete.
- User answers this run: drop-down counts stay absolute; choosing Unlinked disables and clears the record drop-downs; bulk link and bulk delete are all or nothing; 'on k of n' tallied in the UI from direct links; a drop links only when exactly one record is ticked; no 'Open in default app'; rename and note next horizon.

## Quality Gate

- Full path, one iteration. Critic: 11 dimensions, 0 blockers, 2 major, 9 minor.
- Healed (directly from the critic's exact fix proposals, no separate healer call): grounded-in-discovery — phase 3 now replaces the UI's placeholderText(viewableMime) with the Rust fileType, with a matching check; respects-repo-guards — missing guard notes added to phases 1, 2 and 4.
- Minor also applied: 11 filler 'Pass X through Y' bullets removed; browse filter strings parsed in Rust so a bad value is a Validation error; preview phase lists the selection phase as an input; duplicate out-of-scope entries merged.
- Accepted debt: no rubric greps for ui/src/prototype imports (main has no such folder).
- Rubrics: 0 paperwork bullets dropped; repo check added 3 files, ruled out 92, fixed 11 dropping hops; 18 code citations confirmed.
- Verdict: pass.

## Cost

- Agent calls: 10 against a budget of 9–11 (memory brief, analyze, discovery, decompose ×2, candid ×2, rubrics, next-horizon brief, critic). No healer call.

## Full analysis

**Domain shape:** business — The work changes rules a landlord would recognise: which Documents belong to which Property, Unit, Lease or Tenant, how filters roll up through that record tree, and that bulk Link and Delete are all-or-nothing. The screens present those rules.

| Term | Meaning |
|---|---|
| Document | One stored file in the encrypted vault, with a name, size, date, file type and zero or more Links. |
| Link | The association between a Document and one record (Property, Unit, Lease or Tenant); at most one Link per record. |
| Unlinked document | A Document with no Links. |
| Record filter | Ticked Properties, Units, Leases and Tenants narrowing the list; Property and Unit roll up, Tenant never; OR within one drop-down, AND across. |
| Selection | The set of ticked Documents that bulk Link and bulk Delete act on. |
| Bulk link | One all-or-nothing action linking or unlinking every selected Document to or from chosen records, committed with 'Apply to N documents'. |
| Bulk delete | One all-or-nothing action deleting every selected Document after confirmation. |
| Preview | The wide window showing one Document with its details and Links, stepping through the filtered list (n of N). |

**Assumptions**

- confirmed: rename and note deferred to the next horizon
- confirmed: bulk link allowed, all or nothing; at most one Link per record still
- confirmed: bulk delete all or nothing
- confirmed: no 'Open in default app'; unviewable files show a message only
- confirmed: 'on k of n' tallied in the UI from direct links; filter counts/roll-up/search stay in Rust
- confirmed: a drop links only when exactly one record is ticked, else Unlinked
- The prototype branch is visual reference only; VERDICT.md is the spec minus rename, note and Open in default app.
- Search matches the document name only; placeholder must not promise note search.
- Existing single link/unlink/delete commands and the record-tab DocumentsPanel stay; bulk commands are added beside them.
- File type (Images/PDFs/Other) is worked out in Rust from the stored MIME type.
- DocumentDto already carries labelled links (kind, id, label), enough for the dialog tally and preview chips.
- Bulk link takes document ids plus per-record link-all/unlink-all changes; an already-present link or absent unlink is no change, not a failure.
- Bulk operations run in one store transaction through the existing unit of work.
- Unlock keeps its unlock command and WrongPassword kind; Caps Lock uses getModifierState, UI-only state.
- Brand panel text is static; the idle-lock line matches the real auto-lock (15 min) or is dropped.
- Quality bar per h9: Rust command tests plus Vitest screen tests with invoke mocked, and one manual tauri:dev hand check by the user.
- confirmed: drop-down counts stay absolute, ignoring other active filters and search (as today, inv_d10)
- confirmed: choosing Unlinked disables and clears the Property/Unit/Lease/Tenant drop-downs; Rust keeps refusing unlinked + records (UnlinkedWithRecord)
- File type comes from the sniffed viewable_kind (Images = Png/Jpeg/Gif/Webp, PDFs = Pdf, Other = none), exposed as a Rust-computed fileType on DocumentDto; no migration

**Risks**

- Filter semantics (roll-up, AND/OR, Unlinked with record ticks, counts under other active filters vs absolute) need one defined, tested rule.
- browse_documents signature change breaks existing callers and tests (DocumentsScreen, DocumentFilterColumn, h22/h23 command tests); they must be rewritten, not deleted.
- Bulk all-or-nothing: one bad id mid-batch must roll back everything; a loop of single calls would break it.
- Bulk delete removes blobs; blob removal must happen after commit or be safe to repeat.
- 'on k of n' tallies may go stale between opening the dialog and Apply; Apply sends explicit intents and the screen reloads after.
- UI-computes-nothing rule vs client tallies, Shift+click ranges and 'n of N': tally allowed by the user; ranges and position are view state only; no roll-up or type classification in the UI.
- Selection must stay correct across filter changes, deletions and preview navigation.
- Horizon size: three screens, a changed query and two new bulk commands may exceed the phase file-count guideline.
- Preview keyboard handling can clash with focused inputs, buttons and the nested Link dialog.
- h23-h25 hand checks are still owed; a new hand check stacks on them.
