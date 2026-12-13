# Next horizon brief — after horizon 26 (Documents filters, bulk link and preview)

Written by horizon 26's PLAN run. Describes the next unstarted horizon.

## Carried over from horizon 26

- Unlock split restyle (VERDICT.md variant B on branch prototype/login-documents-preview).
- Bulk delete command + tray Delete with an in-page confirm (all or nothing; blobs removed after commit).
- Remove per-tile Link…/Delete buttons and the page's single-document link slide-over.
- Document rename and note (no backend yet).

## Unknowns

- Has the user run the owed hand checks in the running app for h23 (migration 0010 on a real vault, link existing), h24/h25 (export, import, restore, go back, delete; docs/backup-hand-check.md sections 1-8) and h26 (filters, selection, bulk link, preview)? If not, is it safe to put migration 0011 on a real vault when 0010 has never been run on one?
- Should rename overwrite documents_document.original_name, or add a separate display name and keep the uploaded file's name? Which name do search, export and the one-Document-per-file merge rule (0010) use?
- Should search also match the note once notes exist? The VERDICT says 'search (name or note)', but h26 limited search to the name only. If it should, does browse_documents need a schema change, and does the counts/AND-OR contract change?
- What are the rules for a note and a rename: maximum length, an empty name refused, trimming, duplicate names allowed? Which DocumentsError and ErrorKind does each refusal map to?
- How does an export taken before 0011 import into an 0011 vault, and how does an 0011 export behave in an older app? import.rs refuses schema_version above the supported one; is that rule enough, or do the export_v1_fixture and round-trip tests need a new fixture?
- After h26, do the preview's 'Delete document…' and '+ Link to…' fully replace the per-tile Link…/Delete buttons and the page's single-document link slide-over? Does anything else, such as tests, keyboard access or DocumentPicker, still depend on them?
- For bulk delete, what should happen when a selected Document's blob is shared or already missing? Do blobs released after commit match how delete_document_in works today?
- Did the h26 phases land as planned, with the command count at 50 and INV-D14 to INV-D17 in place, or did a replan change the numbering or the filter contract that bulk delete and rename build on?

## Research before planning

- Read docs/roadmaps/rentbook/state.md and the horizon-26 roadmap under docs/roadmaps/rentbook/horizons. Confirm which h26 phases completed, any replans, the final command count and the last INV-D id used.
- Run `git show prototype/login-documents-preview:ui/src/prototype/screens/VERDICT.md` and look at the prototype Unlock variant B and the preview's right column (rename and note) on that branch for visual reference only.
- Read crates/rentbook-store/src/migrations/mod.rs, 0008_documents.sql and 0010_one_document_per_file.sql, and see how earlier migrations were tested on old vaults (documents_migration.rs, document_merge_migration.rs). That is the template for migration 0011.
- Read crates/rentbook-vault/src/import.rs (the schema_version check near line 54) and crates/rentbook-store/tests/export_v1_fixture.rs and export_import_round_trip.rs to see what adding document columns does to backups.
- Read delete_document_in and the bulk_link_documents command added in h26 in src-tauri/src/commands/documents.rs. Bulk delete should follow the same shape: one on_documents transaction, blobs removed after commit.
- Check the decision at docs/roadmaps/rentbook/decisions.md:110 (owed hand checks are done by the user outside the horizons) and decide whether it still covers a migration stacked on an unchecked migration.
- Read ui/src/App.test.tsx (the 'Unlock Rentbook' heading and 'Unlock' button queries) and ui/src/screens/UnlockScreen.test.tsx before restyling Unlock.

## Decisions needed

- Should rename change original_name in place or store a separate display name? This decides the shape of migration 0011 and what export carries.
- Should notes be searchable? If so, search changes from name only to name or note in Rust, and the h26 search placeholder rule is replaced.
- Should the next horizon add migration 0011 before the user has hand-checked 0010 and backup/restore in the running app, or wait for those checks?
- Should bulk delete refuse the whole batch when one id is missing (all or nothing, as h26 assumed), or skip it?
- Should the per-tile Link…/Delete buttons and the single-document link slide-over be removed in the same phase as bulk delete, or separately? The tile tests are rewritten either way.
- Should the next horizon include the Unlock split restyle, or hold it back? It is UI only and unrelated to the documents work.

## Artifacts to inspect

- crates/rentbook-core/src/documents/domain/document.rs
- crates/rentbook-core/src/documents/application/use_cases.rs
- crates/rentbook-core/src/documents/domain/errors.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-store/src/document_repository.rs
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/src/migrations/0010_one_document_per_file.sql
- crates/rentbook-store/tests/export_v1_fixture.rs
- crates/rentbook-store/tests/export_import_round_trip.rs
- crates/rentbook-store/tests/unit_of_work_contract.rs
- crates/rentbook-vault/src/import.rs
- crates/rentbook-vault/src/snapshot.rs
- src-tauri/src/commands/documents.rs
- src-tauri/tests/documents_commands.rs
- src-tauri/tests/commands.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- ui/src/ipc/contract.ts
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/UnlockScreen.tsx
- ui/src/styles/screens/unlock.css
- ui/src/App.test.tsx
- docs/backup-hand-check.md
- docs/roadmaps/rentbook/decisions.md

## Recommended scope

Keep it the same size as h23-h25, about 4 to 6 phases, and finish the Documents design h26 began instead of opening new areas. The natural core is the all-or-nothing bulk delete command with the tray's Delete and an in-page confirm, followed by removing the per-tile Link…/Delete buttons and the single-document link slide-over. Rename and note are the one piece that needs a schema change (migration 0011, export round trip, DTO key tests, possibly search). Plan them only after confirming the 0010 and backup/restore hand checks are done, or deliberately accepting that risk; otherwise defer them again. The Unlock split restyle is small and separate. It can fill a spare phase, but it should not push out the documents work. Change password and stray blob cleanup stay out unless the user asks for them.
