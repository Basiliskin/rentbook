# Next horizon brief — after horizon 22 (Documents Gallery)

> Used by horizon 23 (planned 2026-12-12). Still open after it: documents in export/backup, rename and note, lightbox, bulk actions.
> Read by horizon 24 (planned 2026-12-12), which plans documents in export/backup. Still open after it: rename and note, lightbox, bulk actions, change password, stray blob cleanup.

Written by horizon 22's PLAN run. Describes the next unstarted horizon.

## Unknowns

- Did the user's tauri:dev hand check happen, and did it confirm two things: HTML5 file drops arrive in WKWebView with dragDropEnabled false, and PDFs preview from blob: URLs? If PDFs failed, should Rust mark PDFs as not viewable?
- How many Documents in a real vault now share one blob address? Record uploads still create copies this horizon, and the Gallery shows each copy as its own tile.
- When a record upload or a drop on a record filter sends bytes that are already stored, should it be refused as already stored, or should it just add a Link to the existing Document?
- Can migration 0010 merge duplicates in pure SQL inside one transaction (link union, oldest added_at then lowest id, oldest name)? Does the SQLCipher build support the window functions it would use?
- Once blob_address is UNIQUE, can INV-D4's address_in_use check go away completely, or does some path still remove a blob another row needs (lease discard, a failed batch)?
- Blobs::put skips the write when the file already exists. If a blob is damaged, an already-stored refusal hides that. Should the refusal check the blob, or report BlobTampered?

## Research before planning

- Read the horizon 22 roadmap and state.md: which phases landed, how the hand check went, any replans.
- Check what attach_document_in and the store-document use case do now with an optional Link and AlreadyStored.
- Check which tests still assume two Documents can share one blob: inv_s19 (documents_commands.rs ~297), inv_d4 (core use_cases.rs ~219, commands ~349), inv_d5_lease_documents_sharing_one_blob (core ~274). Rewrite, never delete.
- Re-read the old-vault migration test pattern in crates/rentbook-store/tests/documents_migration.rs and the current MIGRATIONS array length.
- Check whether the horizon 22 BrowseDocumentsDto can carry links with labels (lightbox chips, 'k of n'), or needs a separate DTO.
- Read the blockers.md open must-do about documents in encrypted export; it competes with this work.

## Decisions needed

- Order of the deferred chain: record-tab Unlink, then link_documents with the Link to... modal, then record uploads refused or linked, then migration 0010, then INV-D4 simplification. Where does the next horizon stop?
- A duplicate upload on a record: link the existing Document silently, or refuse with an offer to 'Link existing'?
- Name and note columns: inside merge migration 0010, or a separate 0011? This decides which name the merge survivor keeps.
- Bulk actions (tray Delete everywhere, Link to... many): one batch command each, or a UI loop over single-file commands (command count, UI-computes-nothing guard, partial-failure reporting)?
- DocumentDto: extend it (name, note, labelled links) or add a gallery/detail DTO?
- Modal component: one generic modal for Link to... and the lightbox, or extend SlideOver?
- Draft lease discard keeping documents as Unlinked (reverses INV-D5): now, or keep holding it?
- Documents in encrypted export/backup: stay on the Documents chain, or switch to the backup horizon next?

## Artifacts to inspect

- crates/rentbook-core/src/documents/domain/document.rs
- crates/rentbook-core/src/documents/application/use_cases.rs
- crates/rentbook-core/src/documents/application/ports.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-store/src/document_repository.rs
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/src/migrations/0008_documents.sql
- crates/rentbook-store/tests/documents_migration.rs
- crates/rentbook-vault/src/blob_store.rs
- crates/rentbook-vault/src/snapshot.rs
- src-tauri/src/commands/documents.rs
- src-tauri/src/commands/leases.rs
- src-tauri/src/error.rs
- src-tauri/tests/documents_commands.rs
- ui/src/ipc/contract.ts
- ui/src/ipc/invoke.ts
- ui/src/screens/DocumentsPanel.tsx
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/SlideOver.tsx
- ui/src/screens/TenantPicker.tsx
- docs/roadmaps/rentbook/blockers.md

## Recommended scope

Finish the 'one stored file is one Document' chain in the order the gates require: record-tab Unlink first; then link_documents with the Link to... modal and 'Link existing...'; then refuse or link already-stored bytes on record uploads, rewriting the inv_s19, inv_d4 and inv_d5 sharing tests; finish with migration 0010 (merge copies, UNIQUE blob_address, tested on a horizon-22 vault) and the INV-D4 simplification only if it still fits. Hold rename and note, the lightbox, the selection tray and the INV-D5 draft-lease reversal for the horizon after. Before planning, confirm the horizon 22 hand check passed and decide whether documents-in-export should go first.
