# Horizon 27 — Bulk delete, rename and note, Unlock restyle (Rentbook)

## Executive summary

**🎯 What are we trying to achieve?**
Finish the Documents page design from horizon 26 and restyle Unlock. Users can delete every selected document in one step (all or nothing), rename a document and give it a note from the preview window, and find documents by their note. The per-card Link…/Delete buttons and the separate link panel go away, and the Unlock screen gets the split layout chosen in the prototype.

**🧠 Why does this change need to happen?**
Horizon 26 added selection, bulk linking and the wide preview, but deleting still works one card at a time. Documents can't be renamed or annotated, and two ways of linking now exist side by side. The Unlock screen still has the old plain look.

**At a glance**
- Phases: 6
- Complexity: Medium (one database change, two all-or-nothing rules, about 60 files touched across the steps)
- Main risk: migration 0011 is applied to the real vault on first unlock. Copy the vault folder before you open the app with this build.
- Testing focus: all-or-nothing rollback with the bad id in the middle of the batch; the in-memory and SQLite stores agreeing on search; an old vault upgrading; name and note limits counted in characters; Unlock tests re-pointed, not deleted

## Implementation plan

### Order of work
```
Phase 1 — Add all-or-nothing bulk delete of Documents
        ↓  (uses the delete_documents command from phase 1)
Phase 2 — Replace per-tile buttons with Selection Delete
        ↓  (independent: storage for the note)
Phase 3 — Add Document note column with migration 0011
        ↓  (needs the note column; after phase 1 because both edit the command registries)
Phase 4 — Add rename and note rules and commands
        ↓  (needs the rename/note commands and the note in DocumentDto)
Phase 5 — Add Name and Note editing to preview
        ↓  (independent visual restyle)
Phase 6 — Change Unlock screen to split layout
```

```mermaid
graph TD
  bulk_delete_documents_command["Add all-or-nothing bulk delete of Documents (bulk-delete-documents-command)"]
  selection_delete_and_tile_cleanup["Replace per-tile buttons with Selection Delete (selection-delete-and-tile-cleanup)"]
  document_note_migration["Add Document note column with migration 0011 (document-note-migration)"]
  rename_note_rules_and_commands["Add rename and note rules and commands (rename-note-rules-and-commands)"]
  preview_name_note_editing["Add Name and Note editing to preview (preview-name-note-editing)"]
  unlock_split_restyle["Change Unlock screen to split layout (unlock-split-restyle)"]
  bulk_delete_documents_command --> selection_delete_and_tile_cleanup
  document_note_migration --> rename_note_rules_and_commands
  bulk_delete_documents_command --> rename_note_rules_and_commands
  rename_note_rules_and_commands --> preview_name_note_editing
```

### Phase 1 — Add all-or-nothing bulk delete of Documents
Technical ID: `bulk-delete-documents-command` · Documents · cross-cutting · small blast radius

**Goal** — A new Tauri command delete_documents deletes every given Document and its Links in one transaction, or refuses the whole batch and changes nothing. Encrypted files are removed after commit, best-effort. Result: The delete_documents Tauri command, with passing INV-D18 contract tests on both unit-of-work implementations and the command count raised by one

**Why** — The selection tray and preview footer need one call that deletes many Documents safely. The user decided it is all or nothing, so a single missing id must roll back the whole batch. This is one small slice across layers (use case, shared contract test, Tauri command), copied from bulk_link_documents_in and delete_document_in.

**Changes**
- Add a bulk_delete_documents use case in use_cases.rs next to bulk_link_documents and delete_document. It drops duplicate ids, deletes each Document with the existing port delete, and returns the released blob addresses as Vec<BlobAddress>. A missing id returns NotFound, so the surrounding transaction rolls back.
- Add contract cases inv_d18_bulk_delete_removes_every_selected_document_and_its_links and inv_d18_a_missing_id_deletes_nothing to contract.rs, and list them in the unit_of_work_contract! macro so that both the InMemory and the SQLite unit of work run them
- Add delete_documents_in to commands/documents.rs. It collects the addresses inside one on_documents call, then after commit calls `let _ = blobs.remove(&address)` for each address, as delete_document_in does. Add a pub async fn delete_documents(document_ids: Vec<u64>) (u64 ids and the documentIds key, matching bulk_link_documents) that wraps it in spawn_blocking(move ||
- Register delete_documents in build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json, and raise both asserted counts in tests/commands.rs (:671, :712) by one
- Add command tests to documents_commands.rs. One checks that a successful batch removes the rows, the links and the encrypted files. The other checks that a batch with an unknown id leaves every row and file in place and returns the not-found refusal.
- Add delete_documents with the argument key documentIds to ui/src/ipc/contract.ts (the commands map and the argument keys)
- Pass ids (selected Document ids) through every file that does not carry it today: crates/rentbook-core/src/documents/application/use_cases.rs, src-tauri/src/commands/documents.rs, ui/src/ipc/contract.ts

**Files / areas**
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`

**How to verify**
- **A batch with one bad id changes nothing** — crates/rentbook-core/src/application/contract.rs has inv_d18_bulk_delete_removes_every_selected_document_and_its_links and inv_d18_a_missing_id_deletes_nothing, and both names appear inside the unit_of_work_contract! macro list, so `cargo test --workspace inv_d18` runs each test twice (InMemory and SQLite)
- **Encrypted files removed only after commit, best-effort** — In src-tauri/src/commands/documents.rs, delete_documents_in calls on_documents once for the whole batch and the blobs.remove calls are outside that closure, each written as `let _ = blobs.remove(&address)` like delete_document_in
- **Command registered in every list; core stays framework-free** — src-tauri/tests/commands.rs asserts 51 at both count assertions (today `assert_eq!(declared.len(), 50);` and `assert_eq!(functions.len(), 50);`)

**Done when** — The delete_documents Tauri command, with passing INV-D18 contract tests on both unit-of-work implementations and the command count raised by one, and every check under *How to verify* meets its bar.

**Depends on** — nothing; can start immediately

**Guards**
- g1: delete_documents is pub async fn with spawn_blocking(move ||; it is added to build.rs, lib.rs and capabilities, and both count assertions go from 50 to 51
- g2: contract.ts gains delete_documents with the argument key documentIds, the camelCased Rust parameter name; no ErrorKind changes
- g5: no unsafe code
- g9: the use case stays in rentbook-core with no Tauri, SQLite or crypto; blob removal stays in src-tauri
- g10: cargo build, test, clippy -D warnings, fmt --check and the ui typecheck and vitest run green
- g11: the tests are named inv_d18_* and use invented Document names
- g6: the contract.ts edit passes strict typecheck and build
- g12: no UI confirm in this phase; no window.alert or window.confirm

<details><summary>Reference: rubric</summary>

**A batch with one bad id changes nothing** (`all-or-nothing-rollback`, min 8): delete_documents must delete every listed Document and its Links in one transaction, or refuse the whole batch and leave every row and every encrypted file in place. 10 = rollback is proven on both unit-of-work implementations and at the command level, with the bad id in the middle of the batch; 8 = proven on both implementations and by one command test; below 7 = any path where a partial delete can commit.

Pass:
- crates/rentbook-core/src/application/contract.rs has inv_d18_bulk_delete_removes_every_selected_document_and_its_links and inv_d18_a_missing_id_deletes_nothing, and both names appear inside the unit_of_work_contract! macro list, so `cargo test --workspace inv_d18` runs each test twice (InMemory and SQLite)
- The missing-id contract test puts the unknown id after at least one real id, then asserts that every Document that existed before still exists, with its Links
- A command test in src-tauri/tests/documents_commands.rs calls delete_documents with one real id and one unknown id. It asserts the refusal kind is DocumentNotFound, that the real Document is still listed by browse_documents, and that its encrypted blob file still exists on disk
- Duplicate ids in the input (e.g. [a, a, b]) delete a and b once and do not return a not-found refusal; a test proves this
Fails when:
- The use case loops and deletes each id, but the missing-id test passes [unknown, a] so the refusal happens before any delete — the rollback path is never exercised
- delete_documents_in removes each blob inside the loop before commit, so a later unknown id rolls back the rows but the first file is already gone
- Duplicate ids make the second delete hit NotFound and refuse a batch the user built legitimately

**Encrypted files removed only after commit, best-effort** (`blob-removal-after-commit`, min 8): Released blob addresses are collected inside the transaction and removed only after it commits, ignoring removal errors, exactly as delete_document_in does. 10 = the success test checks every file is gone and the refusal test checks every file remains; 8 = both behaviours present with the success-path file check; below 7 = files removed before commit or a removal error turns a committed delete into a refusal.

Pass:
- In src-tauri/src/commands/documents.rs, delete_documents_in calls on_documents once for the whole batch and the blobs.remove calls are outside that closure, each written as `let _ = blobs.remove(&address)` like delete_document_in
- The success command test asserts that every deleted Document's blob file path no longer exists after the call
- The use case in crates/rentbook-core/src/documents/application/use_cases.rs returns Vec<BlobAddress> and performs no file I/O itself
Fails when:
- blobs.remove is called inside the on_documents closure, so a rollback leaves rows that point at deleted files
- A `?` on blobs.remove makes a committed delete report an error to the UI
- Only the first released address is removed because the use case returns the last loop value instead of the accumulated list

**Command registered in every list; core stays framework-free** (`command-wiring-and-layering`, min 8): delete_documents is a thin pub async command over a rentbook-core use case and appears in every registry and in contract.ts with the argument key documentIds. 10 = registries, counts, contract.ts and layering all correct with no new ErrorKind; 8 = all present; below 7 = a registry missed or Tauri/SQLite types leaking into rentbook-core.

Pass:
- src-tauri/tests/commands.rs asserts 51 at both count assertions (today `assert_eq!(declared.len(), 50);` and `assert_eq!(functions.len(), 50);`)
- delete_documents appears in src-tauri/build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json, and `cargo test --workspace` passes
- ui/src/ipc/contract.ts lists delete_documents in the commands map with args { documentIds: number[] } and in the argument-key map as ["documentIds"]; ERROR_KINDS is unchanged and `cd ui && npm test` passes
- `grep -n "tauri\|rusqlite\|BlobStore" crates/rentbook-core/src/documents/application/use_cases.rs` finds nothing new added by this phase
Fails when:
- The Rust parameter is named document_ids but contract.ts uses ids, so the contract test passes on names only and the real call fails to deserialize
- The bulk use case is written inside src-tauri/src/commands/documents.rs, so the contract tests cannot run it on the InMemory unit of work

Healer hint: If the rollback test passes trivially, move the unknown id after a real one and assert both the row and its blob file survive; if counts fail, update all three registries and both asserts to 51.

</details>

### Phase 2 — Replace per-tile buttons with Selection Delete
Technical ID: `selection-delete-and-tile-cleanup` · Documents · interface · medium blast radius

**Goal** — The selection tray and the preview window footer show Delete while the Selection is non-empty. Delete opens an in-page 'Delete N documents and their links?' Yes / Cancel, and Yes calls delete_documents. Tiles show only the thumbnail, type badge, name, and link chips or 'Unlinked'. The Documents page's single-document DocumentLinksEditor slide-over is gone. Result: A Documents page where Delete is offered only from the selection tray and preview footer and tiles carry no Link…/Delete buttons, with its Vitest suite green

**Why** — The user wants deleting and linking on the Documents page to act on the Selection, not on each tile. The per-tile Delete is being replaced by Selection Delete in the same screen and the same tests, so one phase does both. Splitting them would mean rewriting DocumentsScreen tests twice.

**Changes**
- First move keyOf, matchingRecords and RecordRef into ui/src/screens/recordRefs.ts and switch DocumentLinkDialog to import from it, so the typecheck proves nothing else depends on DocumentLinksEditor before it is deleted
- Add a BulkDeleteConfirm component. It renders an in-page role=group 'Confirm delete' with 'Delete N documents and their links?' and Yes / Cancel, following the PreviewWindow.tsx:254-263 pattern. Its styles go in a new styles/components/bulk-delete-confirm.css, imported from styles/index.css.
- Add an onDelete prop and a Delete button to DocumentSelectionTray, and a Delete button to the PreviewWindow footer selection region (:273-282). Both open BulkDeleteConfirm.
- In DocumentsScreen, call delete_documents with the selected ids on Yes. On success, clear the Selection, refresh the grid, and close the preview if its Document was among those deleted. On refusal, show it in the page alert and keep the Selection.
- Remove the onEditLinks, onAskDelete, onCancelDelete, onDelete and confirming props and their buttons and inline confirm from DocumentTile. Remove confirmingDelete, remove(), editingLinks, changeLink and the DocumentLinksEditor SlideOver from DocumentsScreen, and drop `!editingLinks` from the refusal condition (:282).
- Update the tests. Flip the 'tray has no Delete' assertion in DocumentsScreen.selection.test.tsx:145 into tray and footer bulk-delete tests (confirm, Yes, Cancel, refusal). Drop the tile Delete and slide-over tests in DocumentsScreen.test.tsx:414-740 and selection.test.tsx:181-190. Move the record search ordering coverage into a DocumentLinkDialog test.
- Delete DocumentLinksEditor.tsx, document-links-editor.css and its import in index.css once a search confirms nothing else uses them

**Files / areas**
- `ui/src/screens/DocumentSelectionTray.tsx`
- `ui/src/screens/PreviewWindow.tsx`
- `ui/src/screens/DocumentsScreen.tsx`
- `ui/src/screens/DocumentTile.tsx`
- `ui/src/screens/BulkDeleteConfirm.tsx`
- `ui/src/screens/recordRefs.ts`
- `ui/src/screens/DocumentLinkDialog.tsx`
- `ui/src/screens/DocumentLinksEditor.tsx`
- `ui/src/styles/components/bulk-delete-confirm.css`
- `ui/src/styles/components/document-links-editor.css`
- `ui/src/styles/index.css`
- `ui/src/screens/DocumentsScreen.test.tsx`
- `ui/src/screens/DocumentsScreen.selection.test.tsx`
- `ui/src/screens/DocumentLinkDialog.test.tsx`
- `ui/src/screens/PreviewWindow.test.tsx` (The footer gets a Delete that needs a new PreviewWindow prop (or callback); the test harness at :55 renders PreviewWindow and must pass it under strict typecheck, and the footer Selection region tests at :140-152 are where footer Delete/Confirm tests belong)

**How to verify**
- **Tray and footer Delete confirm in-page, then delete the Selection** — In ui/src/screens/DocumentsScreen.selection.test.tsx the old assertion that the tray has no Delete (`queryByRole("button", { name: /Delete/ })` ... toBeNull) is replaced by tests where clicking the tray's Delete shows the text 'Delete 2 documents and their links?' inside a role=group named 'Confirm delete'
- **Tiles carry no Link…/Delete and the single-document slide-over is gone** — ui/src/screens/DocumentLinksEditor.tsx and ui/src/styles/components/document-links-editor.css do not exist, and `grep -rn "DocumentLinksEditor\|document-links-editor" ui/src` returns nothing
- **UI calls the command and holds no delete rules** — `grep -n "delete_document\b\|\"delete_document\"" ui/src/screens/DocumentsScreen.tsx ui/src/screens/PreviewWindow.tsx ui/src/screens/DocumentSelectionTray.tsx` shows no per-id delete loop for the Selection; the tests assert delete_documents is called exactly once per Yes

**Done when** — A Documents page where Delete is offered only from the selection tray and preview footer and tiles carry no Link…/Delete buttons, with its Vitest suite green, and every check under *How to verify* meets its bar.

**Depends on** — Add all-or-nothing bulk delete of Documents

**Guards**
- g6: removing the props and state leaves no unused locals or parameters; typecheck and build pass
- g12: the confirm is an in-page role=group with Yes / Cancel; no window.confirm or window.alert
- g2: no contract.ts change beyond the use of delete_documents added in the earlier phase
- g14: verification runs Vitest only; the agent does not launch the app

**Rollback** — Revert the commit. The delete_documents command stays and does no harm without a UI.

<details><summary>Reference: rubric</summary>

**Tray and footer Delete confirm in-page, then delete the Selection** (`selection-delete-flow`, min 8): Both the selection tray and the preview footer offer Delete while the Selection is non-empty; Delete opens an in-page Yes/Cancel group, Yes calls delete_documents with exactly the selected ids, Cancel calls nothing. 10 = tray and footer each have confirm, Yes, Cancel and refusal tests, and the preview closes when its Document is deleted; 8 = all four behaviours tested from at least the tray plus footer Yes; below 7 = any path that deletes without the confirm or uses window.confirm.

Pass:
- In ui/src/screens/DocumentsScreen.selection.test.tsx the old assertion that the tray has no Delete (`queryByRole("button", { name: /Delete/ })` ... toBeNull) is replaced by tests where clicking the tray's Delete shows the text 'Delete 2 documents and their links?' inside a role=group named 'Confirm delete'
- A test clicks Yes and asserts the IPC mock received delete_documents with { documentIds: [...] } equal to the selected ids, the tray disappears (Selection cleared) and browse_documents is called again
- A test clicks Cancel and asserts delete_documents was never called and the Selection is unchanged
- A test makes delete_documents reject and asserts the refusal text shows in a role=alert while the tray still shows the same 'N selected' count
- A test opens the preview on a selected Document, deletes the Selection from the footer, and asserts the preview window is closed
- `grep -rn "window.confirm\|window.alert" ui/src` returns nothing
Fails when:
- The confirm reads 'Delete 1 documents' because the count is not pluralised or comes from the stale previous Selection
- After a successful delete the preview stays open on a Document that no longer exists and its stage shows a load error
- On refusal the Selection is cleared anyway, so the user has to re-tick everything to retry

**Tiles carry no Link…/Delete and the single-document slide-over is gone** (`tiles-and-slide-over-removed`, min 8): DocumentTile renders only thumbnail, type badge, name and link chips or 'Unlinked'; DocumentsScreen no longer renders DocumentLinksEditor in a SlideOver, and the deleted component and its CSS leave no references. 10 = files deleted, no leftover props/state, and a test asserts tiles have no Link…/Delete buttons; 8 = removal complete and typecheck green; below 7 = dead props or state left behind or the editor still reachable.

Pass:
- ui/src/screens/DocumentLinksEditor.tsx and ui/src/styles/components/document-links-editor.css do not exist, and `grep -rn "DocumentLinksEditor\|document-links-editor" ui/src` returns nothing
- `grep -n "editingLinks\|confirmingDelete\|SlideOver" ui/src/screens/DocumentsScreen.tsx` returns nothing
- DocumentTile's props interface has no onEditLinks, onAskDelete, onCancelDelete, onDelete or confirming, and a test asserts a tile contains no button named /Link…/ or /Delete/
- keyOf, matchingRecords and RecordRef are exported from ui/src/screens/recordRefs.ts and DocumentLinkDialog imports them from there; DocumentLinkDialog.test.tsx covers the record search ordering that the removed DocumentsScreen tests used to cover
- `cd ui && npm run typecheck && npm run build` passes
- A test selects a tile from the keyboard (focus + Space) and opens 'Link to…' from the tray, proving linking stays reachable without the removed per-tile button
Fails when:
- DocumentLinksEditor.tsx is deleted but DocumentLinkDialog still imports matchingRecords from it, which only shows up in the build
- The tile buttons are hidden with CSS instead of removed, so screen readers still announce Link… and Delete
- The record-search ordering tests are dropped with the slide-over tests and never re-homed, so that behaviour loses coverage

**UI calls the command and holds no delete rules** (`interface-layer-only`, min 7): This interface-layer phase only renders and calls delete_documents; it does not loop over delete_document, filter ids, or decide atomicity in TypeScript. 10 = one IPC call per confirmed delete and no Rust or contract.ts edits; 8 = same with minor duplication in UI state; below 7 = the UI emulates bulk delete with many single deletes.

Pass:
- `grep -n "delete_document\b\|\"delete_document\"" ui/src/screens/DocumentsScreen.tsx ui/src/screens/PreviewWindow.tsx ui/src/screens/DocumentSelectionTray.tsx` shows no per-id delete loop for the Selection; the tests assert delete_documents is called exactly once per Yes
- `git diff --stat` for this phase touches no file under crates/ or src-tauri/ and no line in ui/src/ipc/contract.ts
- The BulkDeleteConfirm styles live in ui/src/styles/components/bulk-delete-confirm.css and are imported from ui/src/styles/index.css
Fails when:
- The footer Delete calls delete_document once per selected id, so a mid-batch failure leaves a partial delete
- The UI drops ids it believes are already gone before calling the command, hiding a real not-found refusal

Healer hint: Most likely failure is a missed reference to the removed editor or tile props breaking typecheck, or the PreviewWindow.test harness not passing the new footer-delete prop — grep for the removed names and update the harness at PreviewWindow.test.tsx:55.

</details>

### Phase 3 — Add Document note column with migration 0011
Technical ID: `document-note-migration` · Documents · cross-cutting · medium blast radius

**Goal** — Documents carry an optional note, stored in a new nullable documents_document.note column by migration 0011. The note is read and written by the SQLite repository and survives export and import. Result: Migration 0011 with SQLite note persistence, proven by passing inv_d19 old-vault and export round-trip tests

**Why** — The note has to be stored before it can be edited or searched. Old vaults and old exports must keep opening after the upgrade. This is one small slice across layers: the note field on the Document's restore parts, the migration and the SQLite adapter, with their migration and backup tests.

**Changes**
- Add note: Option<String> to DocumentParts and the Document, with a note() accessor. Document::new sets None. restore and into_parts carry it with no checks.
- Add 0011_document_note.sql (ALTER TABLE documents_document ADD COLUMN note TEXT NULL) and grow MIGRATIONS to [Migration; 10]
- Add note to both SELECT lists, to DocumentRow::read, to document_from, and to the INSERT … ON CONFLICT DO UPDATE in SqliteDocumentRepository::write
- Change document_merge_migration.rs so that it seeds its pre-0010 rows with raw SQL instead of SqliteDocumentRepository::save, because save now names the note column, which does not exist yet. Keep inv_d13_* green.
- Add document_note_migration.rs with inv_d19_* tests. A vault built with migrations()[..9] and raw-SQL rows upgrades and every Document has note None. An 0011 export refuses to import into a schema built with migrations()[..9] (SchemaTooNew).
- Seed an invented note in export_import_round_trip.rs and assert it round-trips. Assert that v1-fixture Documents import with note None.
- Pass note through every file that does not carry it today: crates/rentbook-core/src/application/contract.rs, crates/rentbook-core/src/documents/domain/document.rs, crates/rentbook-store/src/document_repository.rs, crates/rentbook-store/src/migrations/0011_document_note.sql

**Files / areas**
- `crates/rentbook-core/src/documents/domain/document.rs`
- `crates/rentbook-store/src/migrations/0011_document_note.sql`
- `crates/rentbook-store/src/migrations/mod.rs`
- `crates/rentbook-store/src/document_repository.rs`
- `crates/rentbook-store/tests/document_note_migration.rs`
- `crates/rentbook-store/tests/document_merge_migration.rs`
- `crates/rentbook-store/tests/export_v1_fixture.rs`
- `crates/rentbook-store/tests/export_import_round_trip.rs`
- `crates/rentbook-core/src/application/contract.rs` (Builds a DocumentParts struct literal at :1061; adding the note field breaks compilation unless note: None is added)

**How to verify**
- **Old vaults upgrade with note None** — crates/rentbook-store/src/migrations/mod.rs declares `[Migration; 10]` (today `[Migration; 9]`) with the last entry Migration::new(11, include_str!("0011_document_note.sql")) after the existing 0010_one_document_per_file.sql
- **Note is written, read and survives export/import** — In crates/rentbook-store/src/document_repository.rs both SELECT lists (the get-by-id query and the d.-prefixed list query) include note, DocumentRow::read reads it, and the INSERT ... ON CONFLICT DO UPDATE sets note = excluded.note
- **An 0011 export is refused by an older schema** — document_note_migration.rs has an inv_d19_* test that exports from a vault built with migrations(), imports with &migrations()[..9], and matches Err(VaultError::SchemaTooNew { found: 11, .. })
- **Core gains a plain Option<String> note, no storage concerns** — crates/rentbook-core/src/documents/domain/document.rs has `pub note: Option<String>` on DocumentParts and a `pub fn note(&self) -> Option<&str>` accessor (or equivalent borrowed return)

**Done when** — Migration 0011 with SQLite note persistence, proven by passing inv_d19 old-vault and export round-trip tests, and every check under *How to verify* meets its bar.

**Depends on** — nothing; can start immediately

**Guards**
- g7: the migration is 0011 and the array goes from [Migration; 9] to [Migration; 10]; the old-vault test upgrades from migrations()[..9], and imports of older schema versions migrate upward
- g9: the core change is a plain Option<String> field; no SQLite in rentbook-core
- g11: the new tests are named inv_d19_*, with invented names and notes
- g10: workspace build, test, clippy and fmt pass
- g14: tests use temp vaults only, never the user's Application Support folder
- g5: no unsafe code; #![forbid(unsafe_code)] stays

**Rollback** — A migration cannot be undone on a real vault. Revert the commit, and the user restores the vault folder copy taken before the first unlock with this build.

<details><summary>Reference: rubric</summary>

**Old vaults upgrade with note None** (`old-vault-upgrade`, min 8): Migration 0011 adds a nullable note column and a vault at schema 10 upgrades cleanly with every Document's note None. 10 = old-vault test seeds rows with raw SQL at migrations()[..9], upgrades, and checks each row plus the migration record; 8 = upgrade test with note None asserted; below 7 = no test that starts from a pre-0011 vault.

Pass:
- crates/rentbook-store/src/migrations/mod.rs declares `[Migration; 10]` (today `[Migration; 9]`) with the last entry Migration::new(11, include_str!("0011_document_note.sql")) after the existing 0010_one_document_per_file.sql
- crates/rentbook-store/src/migrations/0011_document_note.sql adds the note column to documents_document as nullable TEXT with no default value other than NULL
- crates/rentbook-store/tests/document_note_migration.rs has an inv_d19_* test that builds a vault with migrations()[..9], inserts Document rows with raw SQL, unlocks with migrations(), and asserts every Document read through SqliteDocumentRepository has note() == None
- crates/rentbook-store/tests/document_merge_migration.rs seeds its pre-0010 rows with raw SQL (no SqliteDocumentRepository::save before the upgrade) and `cargo test -p rentbook-store inv_d13` passes
Fails when:
- The old-vault test seeds rows with SqliteDocumentRepository::save, which now names the note column and fails on the old schema — or worse, seeds after upgrading, so it never tests an old vault
- The column is declared NOT NULL DEFAULT '' so old rows read back as Some("") instead of None

**Note is written, read and survives export/import** (`note-persists-and-round-trips`, min 8): SqliteDocumentRepository writes note on insert and on update and reads it in every SELECT, and an export carries it. 10 = a note set, saved, changed and cleared round-trips, plus export/import and v1-fixture checks; 8 = note written and read on both SELECT paths and export round-trip passes; below 7 = one SELECT list or the ON CONFLICT update omits note.

Pass:
- In crates/rentbook-store/src/document_repository.rs both SELECT lists (the get-by-id query and the d.-prefixed list query) include note, DocumentRow::read reads it, and the INSERT ... ON CONFLICT DO UPDATE sets note = excluded.note
- crates/rentbook-store/tests/export_import_round_trip.rs seeds a Document with an invented note and asserts the imported Document has the same note
- crates/rentbook-store/tests/export_v1_fixture.rs asserts imported v1 Documents have note None
- A test saves a Document with a note, saves it again with note None, and reads back None (proving the update path clears it)
Fails when:
- note is added to the INSERT column list but not to the ON CONFLICT DO UPDATE SET, so later edits never persist — invisible until rename/note editing ships
- The list query reads note at the wrong column index because it was appended after the joined link columns

**An 0011 export is refused by an older schema** (`newer-export-refused`, min 7): An export made at schema 11 must be refused by an importer whose migration list stops at 10, via the existing SchemaTooNew refusal, with nothing written. 10 = test asserts SchemaTooNew with found 11 and the target profile left empty; 8 = SchemaTooNew asserted; below 7 = no downgrade test.

Pass:
- document_note_migration.rs has an inv_d19_* test that exports from a vault built with migrations(), imports with &migrations()[..9], and matches Err(VaultError::SchemaTooNew { found: 11, .. })
- The same test asserts the target profile directory holds no database after the refusal
Fails when:
- The test imports with migrations()[..10], which already includes 0011, so the import succeeds and the test is rewritten to expect success
- The test checks only is_err(), so an unrelated wrong-password or IO error would also pass

**Core gains a plain Option<String> note, no storage concerns** (`core-field-is-plain`, min 7): In rentbook-core the note is a plain Option<String> on Document and DocumentParts; Document::new sets None and restore/into_parts carry it unchecked. 10 = no SQL, serde or validation added in this phase and every DocumentParts literal compiles; 8 = field and accessor correct; below 7 = SQLite or column names leak into core.

Pass:
- crates/rentbook-core/src/documents/domain/document.rs has `pub note: Option<String>` on DocumentParts and a `pub fn note(&self) -> Option<&str>` accessor (or equivalent borrowed return)
- Every `DocumentParts {` literal compiles with note set, including crates/rentbook-core/src/application/contract.rs, and `cargo build --workspace --all-targets` passes
- `grep -n "rusqlite\|note TEXT" -r crates/rentbook-core` returns nothing
Fails when:
- restore trims or rejects the stored note, so a vault holding a note written by a later build fails to load
- The contract.rs DocumentParts literal at :1061 is missed, breaking the core test build only under --all-targets

Healer hint: If the old-vault or merge-migration tests fail on 'no such column: note', the seeding goes through SqliteDocumentRepository::save on a pre-0011 schema — switch those seeds to raw SQL INSERTs.

</details>

### Phase 4 — Add rename and note rules and commands
Technical ID: `rename-note-rules-and-commands` · Documents · cross-cutting · medium blast radius

**Goal** — The Document can be renamed and given a note, with save-time checks: the name is trimmed, non-empty and at most 255 characters, duplicates are allowed; the note is trimmed, empty becomes no note, and it is at most 2000 characters. rename_document and set_document_note use cases save the result. browse_documents search matches name OR note, case-insensitive, in both repositories. New Tauri commands rename_document(id, name) and set_document_note(id, note) run the new use cases. DocumentDto carries note, serialised as null when there is none. Result: Rename and note rules with name-or-note search in both repositories, exposed as registered rename_document and set_document_note commands whose DocumentDto carries note, proven by inv_d20/inv_d21 contract tests and command tests

**Why** — The rename and note rules are business rules, so they belong in the Rust core, not the UI. Search must find a Document by its note in both the in-memory and SQLite stores. This is one small slice across layers: the domain methods, the use cases, and the search filter with its SQL counterpart. It uses the existing get and save port methods. The rename_document and set_document_note Tauri commands are thin entry points over these use cases, so they ship in the same step (user chose to merge them). The name-or-note search change is bundled here on purpose (it is the note’s only reader in Rust); the reviewer checks its diff (DocumentFilter::matches, the SQLite LIKE clause, inv_d20) separately from the rules and commands.

**Changes**
- Add Document::rename(name) and Document::set_note(note). They trim. rename reuses EmptyName for an empty name and adds a NameTooLong refusal above 255 characters. set_note stores an empty note as None and adds a NoteTooLong refusal above 2000 characters. restore stays check-free.
- Add rename_document and set_document_note use cases in use_cases.rs (get, mutate, save). A missing id gives NotFound.
- Change DocumentFilter::matches in ports.rs so the search term matches original_name OR note, using ASCII-lowercase comparison
- Change the SQLite list_matching clause to `(d.original_name LIKE ? ESCAPE '\' OR COALESCE(d.note,'') LIKE ? ESCAPE '\')`, binding the escaped term twice. Leave the absolute filter counts unchanged.
- Add contract cases to the macro. inv_d20_search_matches_name_or_note_ignoring_case covers both implementations agreeing. inv_d21_rename_and_note_are_checked_on_save_and_persist covers trimming, refusal and duplicates allowed.
- Map NameTooLong and NoteTooLong in documents_refusal (src-tauri/src/error.rs:410) to CommandError::validation with id-free messages, as EmptyName is mapped today
- Add a note field to DocumentDto and fill it in document_row
- Add pub async fn rename_document(id, name) and set_document_note(id, note: Option<String>), each using spawn_blocking(move || and on_documents. Each returns the updated DocumentDto.
- Register both commands in build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json, and raise both asserted counts in tests/commands.rs by two from their current value
- Update the DocumentDto sorted key-set assertions (documents_commands.rs:385-395, :1516-1526). Add command tests for a successful rename and note, for the empty-name and too-long refusals, and for an unknown id.
- Add both commands to contract.ts with the argument keys id, name and note, and add note: string | null to the TS DocumentDto
- Pass note (DocumentDto.note) through every file that does not carry it today: crates/rentbook-core/src/documents/application/ports.rs, crates/rentbook-store/src/document_repository.rs, src-tauri/src/commands/documents.rs, ui/src/ipc/contract.ts, ui/src/screens/DocumentLinkDialog.test.tsx, ui/src/screens/DocumentsPanel.test.tsx, ui/src/screens/DocumentsScreen.selection.test.tsx, ui/src/screens/DocumentsScreen.test.tsx, ui/src/screens/DocumentsScreen.upload.test.tsx, ui/src/screens/PreviewWindow.test.tsx, ui/src/screens/ShellScreen.test.tsx

**Files / areas**
- `crates/rentbook-core/src/documents/domain/document.rs`
- `crates/rentbook-core/src/documents/domain/errors.rs`
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/documents/application/ports.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `crates/rentbook-store/src/document_repository.rs`
- `src-tauri/src/error.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/DocumentLinkDialog.test.tsx` (doc() at :21-22 returns a typed DocumentDto literal; the new required note: string | null fails strict typecheck)
- `ui/src/screens/DocumentsPanel.test.tsx` (Typed DocumentDto fixtures at :19-20 need note: null)
- `ui/src/screens/DocumentsScreen.selection.test.tsx` (doc() at :7 returns a typed DocumentDto and needs note: null)
- `ui/src/screens/DocumentsScreen.test.tsx` (Typed DocumentDto fixtures at :7-9 need note: null)
- `ui/src/screens/DocumentsScreen.upload.test.tsx` (Typed DocumentDto fixtures at :7-8 need note: null)
- `ui/src/screens/PreviewWindow.test.tsx` (Typed DocumentDto fixtures at :12-14 need note: null)
- `ui/src/screens/ShellScreen.test.tsx` (Document literal at :41 lacks note; needs note: null if the surrounding object is typed as BrowseDocumentsDto/DocumentDto)

**How to verify**
- **Name and note rules enforced in the domain** — A test in the inv_d21_rename_and_note_are_checked_on_save_and_persist contract case (run on both implementations) asserts: '  lease.pdf  ' saves as 'lease.pdf'; '   ' is refused with EmptyName; a 255-character name is accepted and a 256-character name refused with NameTooLong
- **Search matches name OR note, case-insensitive, identically in both stores** — inv_d20_search_matches_name_or_note_ignoring_case runs on both InMemory and SQLite via the unit_of_work_contract! macro and asserts: 'BOILER' finds a Document whose note is 'boiler serviced', and a Document with no note is still found by its name
- **rename_document / set_document_note registered; DocumentDto carries note** — src-tauri/tests/commands.rs asserts 53 at both count assertions
- **Rules in rentbook-core, SQL in rentbook-store, command layer thin** — `grep -n "255\|2000\|trim" src-tauri/src/commands/documents.rs` finds no name or note checks

**Done when** — Rename and note rules with name-or-note search in both repositories, exposed as registered rename_document and set_document_note commands whose DocumentDto carries note, proven by inv_d20/inv_d21 contract tests and command tests, and every check under *How to verify* meets its bar.

**Depends on** — Add Document note column with migration 0011, Add all-or-nothing bulk delete of Documents

**Guards**
- g9: the rules and use cases stay in rentbook-core with no Tauri, SQLite or crypto; the SQL stays in rentbook-store
- g8: the validation and search live in Rust, not the UI
- g11: the tests are named inv_d20_* and inv_d21_* with invented data; the existing INV-D14 to INV-D17 filter tests stay green
- g10: workspace build, test, clippy and fmt pass
- g5: no unsafe code; #![forbid(unsafe_code)] stays
- g1: both commands are pub async fn with spawn_blocking(move ||, listed in all three registries, and both counts rise by two (51 to 53 after the bulk-delete phase)
- g2: the contract.ts command names and argument keys match the Rust parameters camelCased; ERROR_KINDS is unchanged
- g3: backup.rs is untouched, and its leftOut DTO gets no note
- g10: cargo and ui gates pass
- g6: the contract.ts edit passes strict typecheck and build
- g12: no UI confirm in this phase; no window.alert or window.confirm

<details><summary>Reference: rubric</summary>

**Name and note rules enforced in the domain** (`rename-and-note-rules`, min 8): Document::rename trims, refuses empty (EmptyName) and >255 characters (NameTooLong), allows duplicates; Document::set_note trims, stores empty as None, refuses >2000 characters (NoteTooLong). 10 = boundaries 255/256 and 2000/2001 tested, character (not byte) counts with a non-ASCII case, duplicates proven; 8 = all rules with exact boundaries tested; below 7 = an off-by-one or byte-length check.

Pass:
- A test in the inv_d21_rename_and_note_are_checked_on_save_and_persist contract case (run on both implementations) asserts: '  lease.pdf  ' saves as 'lease.pdf'; '   ' is refused with EmptyName; a 255-character name is accepted and a 256-character name refused with NameTooLong
- A note of 2000 characters is accepted, 2001 refused with NoteTooLong, and '   ' saves as None
- A name or note made of multi-byte characters (e.g. 255 × 'א') is accepted, proving length is counted in characters, not bytes
- Two Documents renamed to the same name both save successfully
- Document::restore still applies no checks (a stored 300-character name restores)
Fails when:
- Length is checked with str::len(), so a 200-character Hebrew name is refused as too long
- The length check runs before trimming, so a 255-character name with surrounding spaces is refused
- rename trims for the check but saves the untrimmed input

**Search matches name OR note, case-insensitive, identically in both stores** (`name-or-note-search-parity`, min 8): DocumentFilter::matches and the SQLite clause both match the search term as a substring of original_name OR note, ignoring ASCII case, with LIKE wildcards escaped; filter counts stay absolute. 10 = parity contract test plus escaping and no-note cases, and INV-D14..D17 green; 8 = parity test on both implementations; below 7 = the two stores disagree on any case.

Pass:
- inv_d20_search_matches_name_or_note_ignoring_case runs on both InMemory and SQLite via the unit_of_work_contract! macro and asserts: 'BOILER' finds a Document whose note is 'boiler serviced', and a Document with no note is still found by its name
- The SQLite clause in crates/rentbook-store/src/document_repository.rs keeps the substring wildcards (today `'%' || ? || '%'`) on BOTH the name and note comparisons and binds the escaped term twice
- A test searches for a term containing '%' or '_' and finds only the literal match in both implementations
- The existing inv_d14..inv_d17 filter tests pass unchanged (`cargo test --workspace inv_d1`)
Fails when:
- The new SQL is `original_name LIKE ? OR note LIKE ?` without the '%' wrapping, so only exact matches are found by SQLite while InMemory finds substrings
- The OR is not parenthesised, so `search OR note` combined with the Linked filter returns Unlinked Documents too
- InMemory compares note with to_lowercase while SQLite LIKE is ASCII-only, so the two disagree on non-ASCII letters

**rename_document / set_document_note registered; DocumentDto carries note** (`commands-and-dto`, min 8): Both commands are thin wrappers registered everywhere, return the updated DocumentDto, and map refusals to the existing Validation kind; DocumentDto serialises note as null when absent. 10 = registries, counts 53, DTO key sets, refusal kinds and unknown-id tests all present; 8 = commands and DTO correct with success and refusal tests; below 7 = a new ErrorKind or a missing registry.

Pass:
- src-tauri/tests/commands.rs asserts 53 at both count assertions
- documents_refusal in src-tauri/src/error.rs maps NameTooLong and NoteTooLong with CommandError::validation(...), as EmptyName is mapped today ("a document needs a file name"), and the messages contain no ids
- ERROR_KINDS in ui/src/ipc/contract.ts is unchanged and `cd ui && npm test` passes
- The DocumentDto key-set assertions in src-tauri/tests/documents_commands.rs list "note" between "links" and "originalName", and a test asserts a Document without a note serialises "note": null
- Command tests cover: successful rename returns the new originalName; set_document_note(id, null) clears it; a 256-character name returns kind Validation; an unknown id returns kind DocumentNotFound
- ui/src/ipc/contract.ts DocumentDto has `note: string | null` (not optional), rename_document args are { id, name } and set_document_note args are { id, note }
Fails when:
- note is skipped with skip_serializing_if = Option::is_none, so the UI gets undefined instead of null and the key-set test was edited to hide it
- NameTooLong falls through a catch-all arm into an internal error kind
- TS DocumentDto gets `note?: string` to avoid touching test fixtures, so the UI must handle three states

**Rules in rentbook-core, SQL in rentbook-store, command layer thin** (`rules-stay-in-core`, min 7): Validation lives on Document; use cases use only the existing get/save port; commands only map and call. 10 = no rule logic outside document.rs and no new port methods; 8 = rules in core with minor duplication; below 7 = trimming or length checks in src-tauri or UI.

Pass:
- `grep -n "255\|2000\|trim" src-tauri/src/commands/documents.rs` finds no name or note checks
- crates/rentbook-core/src/documents/application/ports.rs adds no new DocumentRepository method; rename_document and set_document_note use get and save
- `grep -rn "rusqlite\|tauri" crates/rentbook-core/src` finds nothing new
Fails when:
- The command trims the name before calling the use case, so the domain test passes but the rule is duplicated
- A new update_name port method is added with its own SQL UPDATE, bypassing the domain check

Healer hint: The likeliest break is the UI typecheck: adding `note: string | null` to the TS DocumentDto fails every typed DocumentDto fixture in ui/src/screens/*.test.tsx — add `note: null` to each, rather than making the field optional.

</details>

### Phase 5 — Add Name and Note editing to preview
Technical ID: `preview-name-note-editing` · Documents · interface · small blast radius

**Goal** — The preview window's side panel shows the Document's Name and Note at the top and edits them in place through rename_document and set_document_note. The Documents search box says it searches by name or note. Result: A preview side panel that edits a Document's Name and Note, covered by passing Vitest cases

**Why** — Users rename and annotate a Document from the preview, which is where they see the file. The UI only renders and calls commands; the rules stay in Rust.

**Changes**
- Add a PreviewDocumentFields component with a Name input and a Note textarea, each with Save and Cancel. Save calls rename_document or set_document_note and then onReload. A refusal shows in the panel's alert, and the field keeps the user's text.
- Render PreviewDocumentFields at the top of the preview-window-side aside (PreviewWindow.tsx:222), keyed by Document id so that its state resets when the preview moves to another Document
- Put its styles in a new styles/components/preview-document-fields.css imported from styles/index.css
- Change the DocumentFilterBar search placeholder to 'Search by name or note' and its aria-label to 'Search documents by name or note', and update the DocumentsScreen.test.tsx:95 helper
- Add Vitest cases with mocked IPC: rename saves and reloads, note saves and clears, and a refusal shows an alert
- Pass DocumentDto.note shown in the preview side panel through every file that does not carry it today: ui/src/screens/PreviewDocumentFields.tsx

**Files / areas**
- `ui/src/screens/PreviewDocumentFields.tsx`
- `ui/src/screens/PreviewWindow.tsx`
- `ui/src/styles/components/preview-document-fields.css`
- `ui/src/styles/index.css`
- `ui/src/screens/PreviewWindow.test.tsx`
- `ui/src/screens/DocumentFilterBar.tsx`
- `ui/src/screens/DocumentsScreen.test.tsx`
- `ui/src/screens/DocumentsScreen.upload.test.tsx` (Queries the searchbox by the old name 'Search documents by name' at :150 and :194; the aria-label change breaks them)

**How to verify**
- **Name and Note edit, save, cancel and reload** — A Vitest case in ui/src/screens/PreviewWindow.test.tsx edits Name, clicks Save, and asserts the mock received rename_document with { id, name } and onReload was called
- **Refusals come from Rust and keep the user's text** — A test rejects rename_document with a Validation CommandError and asserts its message appears in a role=alert and the Name input still holds the typed text
- **Search box says it searches by name or note** — ui/src/screens/DocumentFilterBar.tsx has placeholder="Search by name or note" and aria-label="Search documents by name or note" (today "Search by name" / "Search documents by name")

**Done when** — A preview side panel that edits a Document's Name and Note, covered by passing Vitest cases, and every check under *How to verify* meets its bar.

**Depends on** — Add rename and note rules and commands

**Guards**
- g6: strict typecheck and build pass with no unused locals
- g8: the UI does not trim or check lengths itself; it shows what Rust returns
- g12: no window.alert or window.confirm
- g14: Vitest only; the agent does not launch the app

<details><summary>Reference: rubric</summary>

**Name and Note edit, save, cancel and reload** (`edit-save-cancel-behaviour`, min 8): PreviewDocumentFields at the top of the preview side panel saves Name via rename_document and Note via set_document_note, then calls onReload; Cancel restores the stored value with no IPC. 10 = save, clear note, cancel and Document-switch reset each tested; 8 = save for both fields plus refusal tested; below 7 = save without reload or state leaking between Documents.

Pass:
- A Vitest case in ui/src/screens/PreviewWindow.test.tsx edits Name, clicks Save, and asserts the mock received rename_document with { id, name } and onReload was called
- A case clears the Note and saves, asserting set_document_note was called with the user's text (empty string or null) and that the field shows the reloaded value
- A case types into Name, clicks Cancel, and asserts no IPC call and the original name is shown
- A case types into Name on one Document, flips to the next with the arrow key, and asserts the field shows the second Document's name (component keyed by Document id)
- The fields render inside the aside named 'Details' (PreviewWindow.tsx:222) before the 'Linked to' heading
Fails when:
- The component is not keyed by Document id, so flipping with → keeps the first Document's unsaved name and Save renames the wrong Document
- Save calls onReload but the input keeps local state initialised once, so a server-trimmed name never appears

**Refusals come from Rust and keep the user's text** (`refusal-shows-rust-message`, min 7): The UI does not trim or length-check; it sends the text and shows Rust's refusal in the panel's alert, keeping the typed text. 10 = refusal test asserts message and preserved text, and no maxLength or trim in the component; 8 = refusal test present; below 7 = client-side validation duplicating the rules.

Pass:
- A test rejects rename_document with a Validation CommandError and asserts its message appears in a role=alert and the Name input still holds the typed text
- `grep -n "trim\|maxLength\|255\|2000" ui/src/screens/PreviewDocumentFields.tsx` returns nothing
- `grep -rn "window.confirm\|window.alert" ui/src` returns nothing
Fails when:
- The input has maxLength={255}, so the 255-character rule is enforced twice and the UI's count differs for emoji
- On refusal the field resets to the stored name, losing what the user typed

**Search box says it searches by name or note** (`search-label-updated`, min 8): The Documents search box placeholder is 'Search by name or note' and its accessible name 'Search documents by name or note', and every test querying the old name is updated. 10 = all queries updated and a test proves a note-only match is displayed from the mocked browse result; 8 = label and queries updated; below 7 = an old-name query left, failing the suite.

Pass:
- ui/src/screens/DocumentFilterBar.tsx has placeholder="Search by name or note" and aria-label="Search documents by name or note" (today "Search by name" / "Search documents by name")
- `grep -rn "Search documents by name\"" ui/src` returns nothing; the queries in DocumentsScreen.test.tsx:95 and :284 and DocumentsScreen.upload.test.tsx:150 and :194 use the new names
- `cd ui && npm test && npm run typecheck && npm run build` passes
Fails when:
- DocumentsScreen.test.tsx is updated but DocumentsScreen.upload.test.tsx still queries 'Search documents by name' and fails

Healer hint: If tests fail after the label change, update the searchbox queries in DocumentsScreen.upload.test.tsx too; if flipping Documents shows stale text, key PreviewDocumentFields by current.id.

</details>

### Phase 6 — Change Unlock screen to split layout
Technical ID: `unlock-split-restyle` · Vault access (Unlock screen) · interface · small blast radius

**Goal** — The Unlock screen shows a dark brand panel on the left (logo, pitch, three points, 'Locked after 15 min idle') and a centred form on the right. The form has Show/Hide password, a Caps Lock warning, a wrong-password message in a red box, a full-width Unlock / 'Unlocking…' button, a divider and a secondary 'Use recovery words instead'. Result: A split-layout UnlockScreen with updated App, Unlock and Recovery tests passing

**Why** — The user chose prototype variant B for the Unlock screen. This is a visual restyle only: the unlock, activation-warning and recovery flows behave as before. It is independent of the Documents work.

**Changes**
- Rewrite UnlockScreen.tsx from the LoginB layout on branch prototype/login-documents-preview (ui/src/prototype/screens/Login.tsx:82-121), written fresh. Reuse shell-brand, shell-logo, btn-primary and btn-secondary. Use getModifierState('CapsLock') for the warning, and disable submit while the password is empty.
- Give the Show/Hide toggle the aria-label 'Show password' / 'Hide password', so that getByLabelText('Password') still finds one control
- Put the split layout styles in styles/screens/unlock.css using the existing tokens. Make App.tsx drop app-padded for the unlock view, and check that the global .app [role=alert] and .app label rules do not break the red error box.
- Update the heading queries ('Unlock Rentbook' to the new heading) in App.test.tsx (:104, 127, 143, 151, 160, 250, 281) and UnlockScreen.test.tsx:32, and the recovery button name in RecoveryScreen.test.tsx:65. Add tests for Show/Hide, the Caps Lock warning and the 'Unlocking…' state. Also update the heading('Unlock Rentbook') queries in RecoveryScreen.test.tsx at :137, :159, :185, :191, :201 and :209.

**Files / areas**
- `ui/src/screens/UnlockScreen.tsx`
- `ui/src/styles/screens/unlock.css`
- `ui/src/App.tsx`
- `ui/src/App.test.tsx`
- `ui/src/screens/UnlockScreen.test.tsx`
- `ui/src/screens/RecoveryScreen.test.tsx`

**How to verify**
- **Unlock, wrong-password, activation-warning and recovery flows unchanged** — The wrong-password text 'That password is not correct. Nothing was changed; try again.' still shows in a role=alert after a WrongPassword refusal
- **Split layout, Show/Hide and Caps Lock warning** — A test fires keyDown/keyUp on the password field with getModifierState returning true then false, and asserts the Caps Lock warning appears then disappears
- **Written fresh in the interface layer, no prototype code or new dependencies** — `grep -rn "prototype" ui/src/screens/UnlockScreen.tsx ui/src/App.tsx` returns nothing

**Done when** — A split-layout UnlockScreen with updated App, Unlock and Recovery tests passing, and every check under *How to verify* meets its bar.

**Depends on** — nothing; can start immediately

**Guards**
- g15: every 'Unlock Rentbook' heading query and the recovery button query are updated in the same phase, and the 'Unlock' button and the 'Password' label queries still resolve
- g6: strict typecheck and build pass
- g12: no window.alert or window.confirm
- g14: the agent does not launch the app; the visual check is the user's

<details><summary>Reference: rubric</summary>

**Unlock, wrong-password, activation-warning and recovery flows unchanged** (`unlock-behaviour-preserved`, min 8): The restyle is visual only: the same command calls, the wrong-password text, the busy state and the recovery switch behave as before. 10 = every existing App, Unlock and Recovery test passes with only query-text edits, plus new tests for Show/Hide, Caps Lock and 'Unlocking…'; 8 = existing tests green and the three new behaviours tested; below 7 = any existing assertion about behaviour deleted rather than re-pointed.

Pass:
- The wrong-password text 'That password is not correct. Nothing was changed; try again.' still shows in a role=alert after a WrongPassword refusal
- screen.getByLabelText("Password") resolves to exactly one control (the toggle is labelled 'Show password' / 'Hide password'), and the button named 'Unlock' still submits
- While the unlock call is pending the submit button reads 'Unlocking…' and is disabled; a test asserts this
- Submit is disabled while the password is empty; a test asserts this
- Every heading('Unlock Rentbook') query in ui/src/App.test.tsx and ui/src/screens/RecoveryScreen.test.tsx (:137, :159, :185, :191, :201, :209) and the 'Use recovery words' button query at RecoveryScreen.test.tsx:65 match the new UI, and `cd ui && npm test` passes
Fails when:
- The Show/Hide button's aria-label contains 'password', so getByLabelText('Password') finds two elements and App tests throw
- The heading changes, App.test.tsx is updated, but RecoveryScreen.test.tsx's heading('Unlock Rentbook') checks are left and fail
- The empty-password disable breaks an existing test that submits an empty password to see the EmptyPassword refusal, and that test is deleted

**Split layout, Show/Hide and Caps Lock warning** (`split-layout-and-caps-lock`, min 7): The screen renders a brand panel (logo, pitch, three points, 'Locked after 15 min idle') and a form panel with Show/Hide, a Caps Lock warning from getModifierState('CapsLock'), a red error box, a full-width Unlock button, a divider and a secondary recovery button. 10 = all elements present, Caps Lock shows and hides on key events in a test, styles use existing tokens only; 8 = all elements present with Show/Hide and Caps Lock tested; below 7 = Caps Lock checked only on keydown so it never clears.

Pass:
- A test fires keyDown/keyUp on the password field with getModifierState returning true then false, and asserts the Caps Lock warning appears then disappears
- A test clicks 'Show password', asserts the input type is text and the button is now 'Hide password', then back to password
- ui/src/styles/screens/unlock.css uses only var(--…) tokens for colours (`grep -nE "#[0-9a-fA-F]{3,6}" ui/src/styles/screens/unlock.css` returns nothing) and reuses shell-brand, shell-logo, btn-primary and btn-secondary classes
- ui/src/App.tsx no longer adds app-padded for the unlock view (today `view.name === "home" ? "app" : "app app-padded"`)
- The recovery action is a button with class btn-secondary below a divider, not a link-button
Fails when:
- The warning reads getModifierState only on keydown, so after releasing Caps Lock it stays visible until the next key
- The global .app [role=alert] rule overrides the red box styling so the error renders as plain text

**Written fresh in the interface layer, no prototype code or new dependencies** (`no-prototype-import`, min 8): UnlockScreen is rewritten in ui/src/screens with no import from a prototype folder and no new npm packages or window dialogs. 10 = clean grep and unchanged package.json; 8 = same; below 7 = imports from ui/src/prototype or new dependencies.

Pass:
- `grep -rn "prototype" ui/src/screens/UnlockScreen.tsx ui/src/App.tsx` returns nothing
- `git diff --stat -- ui/package.json ui/package-lock.json` is empty for this phase
- `cd ui && npm run typecheck && npm run build` passes
Fails when:
- Login.tsx is copied into ui/src/prototype on main and imported, dragging prototype.css globals into the app

Healer hint: If App or Recovery tests break, check getByLabelText('Password') is not matching the Show/Hide toggle and that every heading('Unlock Rentbook') query in RecoveryScreen.test.tsx was updated, not just App.test.tsx.

</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Document aggregate with a restore constructor | present. Document has private fields {id, file: DocumentFile{blob_address,size,mime,original_name,viewable_kind}, added_at, links}. The trim and empty-name check sits only in the private Document::new (document.rs:182-204). Document::restore (document.rs:206) and into_parts (document.rs:275) do no checks. DocumentParts (document.rs:148) has no note. | `crates/rentbook-core/src/documents/domain/document.rs` | Put note on DocumentFile or DocumentParts so restore and into_parts carry it. Add a rename(&mut self, name) method and a set_note method that check trimming, empty and length when saving only, and keep restore check-free. Every place that builds DocumentFile or DocumentParts must gain the field, including the test helpers in document_merge_migration.rs:66, export_v1_fixture.rs:119 and export_import_round_trip.rs. |
| needs: DocumentsError variants for rename and note | present but incomplete. DocumentsError (errors.rs:6-19) has TooLarge, EmptyName, UnknownEntityKind, InvalidBlobAddress, AlreadyStored, UnlinkedWithRecord. EmptyName maps to CommandError::validation (error.rs:416), not to a dedicated kind. | `crates/rentbook-core/src/documents/domain/errors.rs` | Add variants such as NameTooLong and NoteTooLong, and decide whether to reuse EmptyName for an empty rename. Map them in documents_refusal (error.rs:410). If new ErrorKind variants are added, append them to the enum (error.rs:10-70, last is DocumentAlreadyStored) and to ERROR_KINDS in ui/src/ipc/contract.ts:11-70 in the same order (guard g2). |
| needs: DocumentRepository port supports delete and save of name and note | present. The port (ports.rs:66-88) has get, save (an upsert that rewrites the whole row and its links), delete (NotFound when missing) and address_in_use. No new port method is needed for rename, note or bulk delete. | `crates/rentbook-core/src/documents/application/ports.rs` | Rename and note can be done as get, then mutate, then save. Bulk delete can loop the existing delete_document use case (use_cases.rs:331) inside one transaction. The plan should not add port methods unless it has a reason to. |
| conflict: search is SQL LIKE in SQLite, not computed in Rust | The SQLite list_matching builds `d.original_name LIKE '%' \|\| ? \|\| '%' ESCAPE '\'` (document_repository.rs:97-99, like_literal :136). SQLite LIKE ignores ASCII case only. The InMemory repo uses DocumentFilter::matches in Rust (ports.rs:44-50, unit_of_work.rs:603-611) with to_ascii_lowercase. | `crates/rentbook-store/src/document_repository.rs` | 'Name OR note, case-insensitive in Rust' needs one of two things: a change to the SQL clause to `(d.original_name LIKE ? OR COALESCE(d.note,'') LIKE ?)` plus DocumentFilter::matches, kept equal through a contract case, or the SQLite repo filtering search in Rust after the query. Either way, add a shared contract test (next INV-D id) so both unit-of-work implementations agree. The existing test search_ignores_case_and_matches_wildcards_literally (use_cases.rs:1045) covers only InMemory. |
| needs: SQLite repository read and write paths | present. The SELECT lists at document_repository.rs:186 and :238 and the upsert at :280-293 name columns explicitly (id, blob_address, size, mime, original_name, added_at, viewable_kind). DocumentRow::read reads by position (:164-170). | `crates/rentbook-store/src/document_repository.rs` | Add note to both SELECTs, to DocumentRow, document_from (:65) and the INSERT…ON CONFLICT DO UPDATE in write(). |
| conflict: old-vault migration tests save through the current repository into a schema-9 vault | document_merge_migration.rs:92-95 (store) calls SqliteDocumentRepository::save on a vault built with migrations()[..8] (schema 9) before upgrading. Once write() names a note column, that INSERT fails because the column does not exist before 0011. | `crates/rentbook-store/tests/document_merge_migration.rs` | The 0011 phase must change this test to seed pre-0011 rows with raw SQL, or otherwise avoid the new repository on the old schema. Otherwise inv_d13_copies_merge_into_the_oldest_document_with_every_link_once breaks. documents_migration.rs:164 saves after upgrade, so it is fine. |
| guard g7: migrations array | static MIGRATIONS: [Migration; 9] holds versions 2-10, and 0010_one_document_per_file.sql is last (migrations/mod.rs:3-13). supported_version is the last migration's version (rentbook-vault/src/migrations/mod.rs:89). Old-vault tests slice migrations()[..N]: BEFORE_MERGE_MIGRATION=8 in document_merge_migration.rs:18, and export_v1_fixture.rs:180 uses [..7]. | `crates/rentbook-store/src/migrations/mod.rs` | Add 0011_document_note.sql (ALTER TABLE documents_document ADD COLUMN note TEXT NULL) and bump the array to [Migration; 10]. Build the new old-vault test like document_merge_migration.rs, with migrations()[..9] for schema 10 and then upgraded(), and seed with raw SQL. Existing slices stay valid because they index from the front. |
| needs: export/import carries the note and refuses newer schemas | present. snapshot.rs stores schema_version in the manifest (:107) and seals the whole DB body. import.rs:53-57 refuses schema_version > supported with VaultError::SchemaTooNew, and import.rs:741 has a schema 99 test. The v1 fixture is crates/rentbook-store/tests/fixtures/export_v1/invented-schema-9.rentbook (export_v1_fixture.rs:171-205). | `crates/rentbook-vault/src/import.rs` | There is no export format change. Add a note to the documents seeded in export_import_round_trip.rs (store_documents :125, assert_documents :233). For the v1 fixture, assert the imported documents have note None after migrating to 0011. The 'older app refuses an 0011 export' case is already covered generically by the schema 99 test, and can be pinned with migrations()[..9]. |
| needs: bulk delete transaction template | present. bulk_link_documents_in (commands/documents.rs:610-644) runs the use case in on_documents (:680), which is store.run, so any Err rolls the whole batch back. delete_document_in (:669-678) uses session.with_store_and_blobs, takes Option<BlobAddress> from the transaction, and only after commit calls `let _ = blobs.remove(&address)`. | `src-tauri/src/commands/documents.rs` | delete_documents_in should collect the released addresses as Vec<BlobAddress> inside one on_documents call (a missing id gives AppError::DocumentNotFound and a rollback), then remove each one best-effort after commit. Put a bulk_delete_documents use case in use_cases.rs next to bulk_link_documents (:299) and delete_document (:331). |
| needs: shared contract suite and next INV-D id | present. The unit_of_work_contract! macro (application/contract.rs:87-120) lists cases up to inv_d17_bulk_linking_applies_every_change_in_one_run and inv_d17_a_failure_inside_the_batch_changes_no_document (:1710, :1764). It is invoked for InMemory (unit_of_work.rs:690) and SQLite (rentbook-store/tests/unit_of_work_contract.rs:98). The highest INV-D id in code and docs is INV-D17. INV-D18 appears only in the .tmp planning files. | `crates/rentbook-core/src/application/contract.rs` | Add inv_d18_* (bulk delete, all or nothing) and possibly inv_d19_* (search name OR note, and rename persists) as pub fns and list them in the macro, so both unit-of-work implementations run them. |
| guard g1: command count | src-tauri/tests/commands.rs:671 and :712 assert exactly 50 commands (COMMANDS in build.rs, generate_handler! in lib.rs, capabilities/default.json). commands/documents.rs has 8 commands (:134-231). | `src-tauri/tests/commands.rs` | New commands, for example delete_documents, rename_document and set_document_note (50 to 53), must be added to build.rs, lib.rs, capabilities, ui/src/ipc/contract.ts (the commands map near :432-445 and the arg keys near :506-509), and both 50 counts. Each must be pub async fn with spawn_blocking (guard g1). |
| needs: DocumentDto key-set tests | present. DocumentDto (commands/documents.rs:33-42) is {id, originalName, size, addedAt, viewableMime, fileType, links}. Exact sorted key sets are asserted at src-tauri/tests/documents_commands.rs:385-395 and :1516-1526. The TS type is at ui/src/ipc/contract.ts:258. | `src-tauri/tests/documents_commands.rs` | Adding note (serialised as null when empty) changes both key-set assertions and the TS DocumentDto, and document_row (:689) must fill it. The backup leftOut DTO (commands/backup.rs:35) does not need a note. |
| conflict: DocumentLinksEditor.tsx cannot be deleted outright | DocumentLinkDialog.tsx:4 imports keyOf, matchingRecords and RecordRef from ./DocumentLinksEditor. DocumentsScreen.tsx:21 and :354-364 render the only DocumentLinksEditor slide-over, with editingLinks state (:110, :168-191) and changeLink (:184). | `ui/src/screens/DocumentLinksEditor.tsx` | Remove the slide-over and the editingLinks and changeLink code from DocumentsScreen, but move keyOf, matchingRecords and RecordRef into a helper module, or keep the file as helpers only. After that, delete the DocumentLinksEditor component and styles/components/document-links-editor.css (imported in styles/index.css), and only if unused. Also drop `!editingLinks` from the refusal condition (DocumentsScreen.tsx:282). |
| needs: callers of link_document and delete_document outside the Documents page | present. DocumentsPanel.tsx:107 (the record tabs) calls link_document and :116 calls unlink_document. PreviewWindow.tsx:129 calls unlink_document and :144 calls delete_document. DocumentPicker.tsx does not depend on the tile buttons or the editor. | `ui/src/screens/DocumentsPanel.tsx` | Keep the link_document and delete_document commands, because the record tabs and the preview still use them. Only the Documents grid's per-tile wiring goes. |
| needs: per-tile buttons to remove | present. DocumentTile.tsx:59-61 and :100-132 take onEditLinks, onAskDelete, onCancelDelete, onDelete and confirming, and render Link…, Delete and the inline 'Delete this document and its links?' confirm. DocumentsScreen.tsx:302-317 passes them, with confirmingDelete state and remove(). | `ui/src/screens/DocumentTile.tsx` | Remove those props and the DocumentsScreen state. Tests that use them must be rewritten or dropped: DocumentsScreen.test.tsx:414-460 (tile Delete), :480-740 (the 'Link {name} to…' slide-over, including record search ordering and the unlink cases), and DocumentsScreen.selection.test.tsx:181-190. Keep coverage of record search ordering, for example by moving it to a DocumentLinkDialog test. |
| conflict: selection test asserts the tray has no Delete | DocumentsScreen.selection.test.tsx:145 asserts `within(bar).queryByRole("button", { name: /Delete/ })` is null. DocumentSelectionTray.tsx:1-37 has only Select all/Deselect shown, Link to… and Clear. | `ui/src/screens/DocumentsScreen.selection.test.tsx` | The bulk delete phase must flip this assertion. It should add an onDelete prop to the tray and a Delete button in the PreviewWindow footer selection region (PreviewWindow.tsx:273-282), both opening an in-page 'Delete N documents and their links?' Yes/Cancel (guard g12: no window.confirm). |
| needs: preview side panel to host Name and Note | present. PreviewWindow.tsx:222-269 <aside className="preview-window-side" aria-label="Details"> holds 'Linked to' chips, '+ Link to…', type · size · date, the refusal alert and the single 'Delete document…' confirm. There are no name or note fields yet. onReload is available (:49). | `ui/src/screens/PreviewWindow.tsx` | Add Name and Note editors at the top of the aside that call the new commands and then onReload. Styles go in styles/components/preview-window.css. |
| needs: search box label | present. DocumentFilterBar.tsx:172-173 has placeholder 'Search by name' and aria-label 'Search documents by name', and DocumentsScreen.test.tsx:95 queries that label. | `ui/src/screens/DocumentFilterBar.tsx` | If the label changes to say 'name or note', update the test helper. The VERDICT says 'search (name or note)'. |
| needs: prototype variant B reference | present, at a corrected path: VERDICT is ui/src/prototype/screens/VERDICT.md on prototype/login-documents-preview, not ui/src/prototype/VERDICT.md. LoginB (Login.tsx:82-121) uses heading <h1>Unlock</h1>, aria-label Show/Hide password, Caps Lock detection via getModifierState, and lg-b, lg-eye, lg-hint, lg-error and lg-full styles in prototype.css:71-94. It also uses shell-brand and shell-logo, which exist in styles/screens/shell.css:19,29, and btn-primary and btn-secondary from buttons.css. It disables submit while the password is empty. | `ui/src/screens/UnlockScreen.tsx` | Port LoginB into UnlockScreen.tsx (63 lines now) and styles/screens/unlock.css (9 lines now), reusing shell-brand and shell-logo and the tokens (--ink, --bad-soft, --warn, --line, --bg). 15 min matches DEFAULT_INACTIVITY_TIMEOUT (rentbook-vault/src/vault.rs:40). |
| guard g15: Unlock test queries | App.test.tsx:104,127,143,151,160,250,281 query heading 'Unlock Rentbook'. App.test.tsx:194-195 and UnlockScreen.test.tsx:12-14 use getByLabelText('Password') and the 'Unlock' button. UnlockScreen.test.tsx:32 queries heading 'Unlock Rentbook'. RecoveryScreen.test.tsx:65 clicks 'Use recovery words' (exact name) through <App/>. | `ui/src/App.test.tsx` | If the heading becomes 'Unlock' as in the prototype and the link becomes 'Use recovery words instead', update all of these, including RecoveryScreen.test.tsx:65, which the guard file does not list. Keep the aria-label 'Show password' different from 'Password' so getByLabelText('Password') stays unique. |
| conflict: Unlock is rendered inside a padded main | App.tsx:130 renders <main className={view.name === "home" ? "app" : "app app-padded"}>, and app-padded adds 2rem of padding (base.css:10-12). base.css:20 colours every .app [role=alert] red, and .app label is a flex column (base.css:14). | `ui/src/App.tsx` | A full-height split layout needs App.tsx to drop app-padded for the unlock view too, or unlock.css must cancel it. Also check that the red error box and the label layout are not overridden by the global .app rules. |
| guard g12: no window.confirm | The bulk delete confirm must be in-page. The existing patterns are PreviewWindow.tsx:254-263 (role=group 'Confirm delete', 'Yes, delete' / Cancel) and TypedConfirmation.tsx. | `ui/src/screens/PreviewWindow.tsx` | Reuse the PreviewWindow confirm pattern for the tray and footer 'Delete N documents and their links?'. |
| guard g9: rentbook-core purity | The rename, note and bulk delete use cases belong in crates/rentbook-core/src/documents/application/use_cases.rs (1121 lines, inline tests use InMemoryUnitOfWork). | `crates/rentbook-core/src/documents/application/use_cases.rs` | Keep the validation in the domain and use cases, and keep SQL in rentbook-store. |

## Repo guards this plan works under

| Guard | Enforces | Defined in | Phases |
|---|---|---|---|
| g1 | build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json list the same commands and the count is exactly 50 (asserted at src-tauri/tests/commands.rs:671 and :712); every command is pub async fn using spawn_blocking(move \|\|; a new command (e.g. bulk delete, rename, set note) updates all lists and both counts. | src-tauri/tests/commands.rs | 1, 4 |
| g2 | contract.ts commands equal the registered ones, argument keys equal Rust parameter names camelCased, ERROR_KINDS equals the ErrorKind enum in error.rs in order, currency and country lists match Rust. | ui/src/ipc/contract.test.ts | 1, 2, 4 |
| g3 | INV-S27: pinned signatures of export/import commands and exactly four #[tauri::command] in backup.rs; no command takes or returns a path from the webview. | src-tauri/tests/backup_commands.rs | 4 |
| g4 | csp and devCsp in tauri.conf.json equal pinned strings; blob: allowed only in img-src and frame-src. | src-tauri/tests/csp.rs | — |
| g5 | #![forbid(unsafe_code)] in all crates. | crates/*/src/lib.rs, src-tauri/src/lib.rs, src-tauri/src/main.rs | 1, 3, 4 |
| g6 | TypeScript strict mode, no unused locals or parameters, no switch fallthrough. | ui/tsconfig.json | 1, 2, 4, 5, 6 |
| g7 | Store migrations sit in static MIGRATIONS: [Migration; 9] (versions 2-10, last 0010_one_document_per_file.sql); a new migration is 0011 and must bump the array length and apply to old vaults and imports (import.rs:54 refuses manifest schema_version above the supported one). | crates/rentbook-store/src/migrations/mod.rs | 3 |
| g8 | Domain rules, persistence and crypto live in Rust; the UI never computes balances or touches keys; no shell, fs or http plugins in the webview. | docs/adr/0001-tauri-rust-core.md | 4, 5 |
| g9 | rentbook-core stays free of Tauri, SQLite, network and crypto. | docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 3, 4 |
| g10 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass, plus ui typecheck, vitest and build. | docs/roadmaps/rentbook/vision.md, horizon-25 roadmap repoGuards | 1, 3, 4 |
| g11 | Every in-scope invariant has a test named with its INV id (inv_d2..inv_d17 used; next free INV-D18), and fixtures use invented data only. | docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 3, 4 |
| g12 | UI code must never use window.alert or window.confirm; confirmations are built inside the page. | src-tauri/src/lib.rs (tauri-plugin-dialog init script; h24 discovery) | 1, 2, 4, 5, 6 |
| g13 | No phase pushes to a remote unless the user explicitly asks. | docs/roadmaps/rentbook/decisions.md (horizon 2) | — |
| g14 | Agents never launch the app and never touch ~/Library/Application Support/app.rentbook.desktop; running-app checks are the user's. | horizon-25 roadmap repoGuards (the user's real records) | 2, 3, 5, 6 |
| g15 | App tests query the heading 'Unlock Rentbook' (App.test.tsx:104,127,143,151,160) and the 'Unlock' button; an Unlock restyle that renames them must update these tests. | ui/src/App.test.tsx, ui/src/screens/UnlockScreen.test.tsx | 6 |

## Out of scope
- 'Open in default app' for unviewable files — dropped by the user in h26 (binding decision); it would also need a shell/opener plugin, and only tauri-plugin-dialog is allowed
- A separate display name that keeps the uploaded file name — the user chose to overwrite original_name
- A typed-phrase confirm for bulk delete — the user chose a simple Yes / Cancel
- Partial or skip-missing bulk delete — all or nothing in one transaction (h26 decision)
- Making filter counts react to other filters or search — counts stay absolute (h26 decision, reconfirmed)
- Bulk rename or bulk note editing — rename and note act on the one Document shown in the preview
- Cleaning up stray or unreferenced blob files and checking damaged blobs on Blobs::put (h22 blockers) — unrelated machinery, not asked for
- Change password and other Unlock behaviour changes (idle-lock timing, the recovery flow logic) — this horizon restyles Unlock only
- Changing the export format version or layout — the note rides in the existing sealed DB body
- Unlink/Delete on record tabs — record tabs stay Unlink-only (h23 decision)
- Pushing to origin — only when the user explicitly asks
- Dedicated ErrorKind variants for name and note refusals: YAGNI. NameTooLong and NoteTooLong map to the existing validation kind, as EmptyName does, so ERROR_KINDS does not change. Add them only if the UI needs to tell them apart.
- Cleanup of stray encrypted files left by a crash between commit and best-effort removal: harmless, and not asked for.
- Owed hand checks in the running app (0010 and 0011 on a real vault, backup/restore, h26 filters and preview, the new Unlock look): the user does these outside the horizons.

## Success criteria
- 1) A new Tauri command, delete_documents (bulk), deletes every selected Document and its Links in one on_documents transaction, or refuses the whole batch and changes nothing (for example when one id is missing). Encrypted files are removed only after commit and best-effort, the same way delete_document_in works. It is covered by a new INV-D id (INV-D18 or later) in the shared contract suite, and both the InMemory and SQLite unit of work pass it. The command count goes from 50 to 50 plus the new commands. 2) The selection tray and the preview footer (while anything is selected) show Delete. It opens an in-page 'Delete N documents and their links?' with Yes / Cancel. On Yes the grid refreshes and the selection clears, and a refusal shows in the page alert. 3) Rename overwrites documents_document.original_name. It is a save-time rule: trimmed, empty refused, length-capped, duplicates allowed. Restore never re-checks it, so old names still load. 4) Migration 0011 adds a nullable note column. It has an old-vault test built from vaults made with migrations up to 0010, and the export v2 round trip and the v1 fixture import still pass and carry the note. 5) The preview side panel shows Name and Note and edits them in place, and DocumentDto carries the note. 6) browse_documents search matches name OR note, case-insensitive, in Rust. The drop-down counts stay absolute. 7) Tiles show only thumbnail, type badge, name, and link chips or 'Unlinked'. The per-tile Link…/Delete buttons and the Documents-page DocumentLinksEditor slide-over are gone, and nothing (tests, DocumentPicker, keyboard access) still depends on them. 8) Unlock shows a dark brand panel on the left (logo, pitch, three points, 'Locked after 15 min idle') and a centred form on the right. The form has Show/Hide, a Caps Lock warning, wrong password in a red box, a full-width Unlock / 'Unlocking…' button, a divider and a secondary 'Use recovery words instead'. Existing App/Unlock test queries are updated and pass. 9) cargo test across the workspace, clippy, and the ui Vitest suite and typecheck are all green. No phase pushes or launches the app.
- Add all-or-nothing bulk delete of Documents: The delete_documents Tauri command, with passing INV-D18 contract tests on both unit-of-work implementations and the command count raised by one
- Replace per-tile buttons with Selection Delete: A Documents page where Delete is offered only from the selection tray and preview footer and tiles carry no Link…/Delete buttons, with its Vitest suite green
- Add Document note column with migration 0011: Migration 0011 with SQLite note persistence, proven by passing inv_d19 old-vault and export round-trip tests
- Add rename and note rules and commands: Rename and note rules with name-or-note search in both repositories, exposed as registered rename_document and set_document_note commands whose DocumentDto carries note, proven by inv_d20/inv_d21 contract tests and command tests
- Add Name and Note editing to preview: A preview side panel that edits a Document's Name and Note, covered by passing Vitest cases
- Change Unlock screen to split layout: A split-layout UnlockScreen with updated App, Unlock and Recovery tests passing

## Candid review
Verdict: **Go**. Biggest worry: Phase selection-delete-and-tile-cleanup touches 14 files (medium blast radius). It deletes DocumentLinksEditor.tsx, whose keyOf/matchingRecords/RecordRef are imported by DocumentLinkDialog.tsx:4, and it must close the preview when the shown Document is bulk-deleted.

- Size check — Document note text in the documents_document.note column (SQLite, carried in the export's sealed DB body): ≤2000 chars × ≤4 bytes = ≤8 KB per Document × ~1,000 Documents (estimate; the real vault is encrypted and not countable from the repo) = ≤8 MB vs SQLite row/blob limit of 1 GB; whole-DB export body has no fixed cap → ok
- Size check — ids array sent to delete_documents over IPC and the released-address Vec held in memory during the transaction: ~20 bytes per id/64-hex address × ~1,000 selected Documents (estimate, the whole library) = ~20-70 KB vs Tauri IPC payload and process memory (MBs) → ok

## Alignment preview
The reviewer raised two concerns: there were 7 phases, and phase 2 touches 14 files. You chose to merge the rename/note commands into the rules phase (7 → 6 phases) and kept the scope. Phase 2 now moves the link-search helpers first. One round, no redirect.

## Quality gate
Full path. The critic raised 1 blocker, 2 major and 6 minor issues.
- 1 blocker confirmed on evidence: `delete_documents` took `Vec<String>` ids. Healed: it now takes `document_ids: Vec<u64>` with the key `documentIds`, matching `bulk_link_documents`.
- Major, healed: phase 4 now depends on phase 1, because both edit the command registries.
- Major, healed: phase 4 has 21 files. It stays one phase (your merge), and the rationale now says the search diff is reviewed separately.
- Minor, healed: a wrong phase id in phase 5's inputs; the RecoveryScreen heading lines added to phase 6; a keyboard-link check added to phase 2; duplicate entries removed from the out-of-scope list.
- Accepted debt: none. No verification call was needed. The fixes were applied directly from the critic's fix proposals, without a separate healer call.

## Cost
8 agent calls (memory brief, analysis, discovery, decompose, candid review, rubrics, critic), against the 9–11 budget. The healer call was not needed.

## Full analysis
Domain shape: **business**. Mostly Document business rules; Unlock is a UI-only side piece.

| Term | Meaning |
|---|---|
| Document | One stored file (one encrypted blob, unique by blob address) with a name, size, date, sniffed file type, optional note and zero or more Links |
| Link | A Document's attachment to one record (Property, Unit, Lease or Tenant); a Document with none is Unlinked |
| Selection | The set of Documents ticked on the Documents page, shown in the selection tray and in the preview window footer while non-empty |
| Bulk delete | Deleting every selected Document and its Links in one transaction, all or nothing, after an in-page Yes / Cancel confirm; files are removed after commit, best-effort |
| Rename | Replacing a Document's stored name (original_name) from the preview side panel; the name is trimmed and cannot be empty |
| Note | Optional free text on a Document, edited in the preview side panel, stored by migration 0011 and matched by search |
| Preview window | The wide window showing one Document with a side panel (name, note, links, details, delete) and a footer for the Selection |
| Unlock screen | The split screen where the vault is opened with the password or the recovery words: brand panel on the left, form on the right |

**Assumptions**
- confirmed: migration 0011 (document note) ships this horizon; before the first unlock with this build the user closes the app and copies the vault data folder, as for 0010; owed hand checks stay the user's, outside the horizons (resolves the h26 hand-check blocker)
- confirmed: rename replaces documents_document.original_name in place; there is no separate display name and rename needs no schema change; export, search and the 0010 one-Document-per-file rule all use that one name (resolves the h26 rename blocker)
- confirmed: search matches name OR note, case-insensitive like today's name search, computed in Rust; filter counts stay absolute (resolves the h26 note-search blocker; replaces the h26 name-only rule)
- confirmed: the per-tile Link… and Delete buttons and the Documents page's single-document DocumentLinksEditor slide-over are removed this horizon; cards show thumbnail, type badge, name, and link chips or 'Unlinked' (resolves the h26 replace-per-tile blocker)
- confirmed: the bulk delete confirm is a simple in-page 'Delete N documents and their links?' with Yes / Cancel and no typed phrase; it is all or nothing in one transaction (h26 decision) and is offered from the selection tray and the preview window footer (resolves the h26 bulk-delete-on-missing-id question: refuse the whole batch)
- confirmed: the Unlock split restyle (prototype variant B) is in scope
- Horizon 26 landed as planned: 50 Tauri commands, contract tests up to INV-D17, PreviewWindow.tsx already has a single-document 'Delete this document and its links?' confirm and 'This file can't be previewed here', and bulk_link_documents_in is the transaction template (resolves the h26 'did it land' blocker).
- A shared or already-missing blob is no longer a real case for bulk delete. Migration 0010 made blob_address UNIQUE (documents_one_document_per_blob), so each deleted Document releases its own address. A blob already missing on disk is ignored, because removal after commit is best-effort, as in delete_document_in. The address_in_use check stays as a cheap guard (resolves the h26 shared/missing-blob blocker).
- Rename and note rules, picked as defensible defaults: the name is trimmed, cannot be empty and is at most 255 characters, and duplicate names are allowed. The note is optional and trimmed, an empty note is stored as no note, and it is at most 2000 characters. Each refusal is a new DocumentsError variant mapped to a new ErrorKind added for the Documents screen, with redacted, id-free messages (h10 decision) (resolves the h26 rules blocker).
- Backups: the note rides inside the sealed DB body of export format v2, so the format does not change. An export taken before 0011 imports into an 0011 vault because import migrates an older schema_version upward. An 0011 export is refused by an older app through the existing schema_version > supported check in import.rs:54. Both get a test (resolves the h26 export blocker).
- Rename and note are saved one Document at a time through new commands (for example rename_document and set_document_note). These run Rust use cases in rentbook-core, and the UI only renders (ADR 0002 and the h22 g1 rule).
- The prototype on branch prototype/login-documents-preview is visual reference only; production code is written fresh in ui/src/screens and ui/src/styles.
- Test fixtures use invented names and notes only.

**Risks**
- Migration 0011 is stacked on 0010, and the user has never run 0010 on a real vault. If the user skips copying the vault folder before the first unlock, a migration bug cannot be undone, because there is no undo or backup command (h23 decision).
- The VERDICT lists 'Open in default app' for files that cannot be shown, which conflicts with the binding h26 decision 'No Open in default app'. The decision stands: unviewable files keep the 'This file can't be previewed here' note only.
- The task asks for a rename stored in original_name. The h23 0010 merge kept the oldest name, so renaming a Document permanently loses the uploaded file's name; nothing can recover it.
- Removing the per-tile buttons and DocumentLinksEditor from the Documents page could break other users of that component, such as record tabs or DocumentPicker, and their tests, or remove the only keyboard path to linking. Every caller must be checked before deleting it.
- Restyling Unlock changes the 'Unlock Rentbook' heading to 'Unlock' and the recovery button text. The queries in App.test.tsx and UnlockScreen.test.tsx will fail until they are updated, and the activation-warning and recovery flows (h9) must keep working.
- Bulk delete removes files after commit, best-effort. A crash between commit and removal leaves stray encrypted files on disk; that is harmless, but they are not cleaned up this horizon.
- Note search widens browse_documents. A careless change could alter the h26 AND/OR filter contract or the absolute counts (INV-D14 to INV-D17), so the existing contract tests must stay green.
- If the preview footer shows Delete while it is open on a Document that bulk delete removes, the preview must close or move on cleanly. Otherwise it could keep a stale document or a revoked blob: URL.
