# Next horizon brief (after horizon 21 — Document archive)

Prepared 2026-12-11 by the horizon 21 PLAN run. Read by the next PLAN run's Step -1.

## Recommended scope

Make the backup-screen horizon next; it carries the binding must-do from horizon 21 (document blobs in export/import). Its centre is adding Document blobs to encrypted export and import: the snapshot today records only blob addresses, rejects any non-zero `blob_count` as MalformedSnapshot, and has nowhere to put blob bytes. The format must change while old blob-free exports still open, and import must restore `blobs/` atomically into a fresh profile. Around that core, add the export, import-at-setup and change-password flows (no Tauri commands or UI exist yet), within the no-plugins rule. Settle the PDF-in-WKWebView hand-check result first and fold in any fix. Keep blob GC, the guarantee role column, Drive sync, vendor/expense kinds and multi-entity linking out unless the export design depends on them.

## Unknowns

- Did a PDF render from an in-memory `blob:` URL in an `<iframe>` in WKWebView during the user's hand check? If not, did the "not viewable for application/pdf" fallback ship?
- Is there a snapshot format version, and how does an old blob-free export open once the format carries blob bytes? (Today: manifest + exactly `db_size` bytes.)
- Can blob ciphertext be copied into the export as-is? Import restores the same wrapped master key, so BlobsKey subkeys and addresses should match — untested.
- How large/slow does `export_to` get with blobs inside? It builds the whole sealed file in memory before `replace_file_atomically`.
- At export, what happens to a Document whose blob file is missing — fail, skip with warning, or record as missing?
- Should export skip orphan blobs (written, then the DB commit failed)?
- After an import that restores blobs, what about a stray `blobs/` folder? `write_restored_profile`, `profile_state` and `ensure_empty_profile` know only the keyfile and DB.
- Do the document refusal kinds and the four pages' Documents buttons behave correctly against a real vault in `tauri:dev`? (The user's manual checks.)

## Research before planning

- `crates/rentbook-vault/src/snapshot.rs`: format table (~20-31), decode (~85-103), tests `inv_s12_listed_blob_is_rejected` and `inv_s12_hostile_blob_count_is_malformed`.
- `crates/rentbook-vault/src/vault.rs`: `export_to`, `import`, `write_restored_profile`, `profile_state`, `ensure_empty_profile`.
- `crates/rentbook-vault/src/blob_store.rs` (from h21): on-disk format and missing-file handling; decide ciphertext vs plaintext copy.
- `src-tauri` has no export/import/change_password commands; check how setup.rs and the unlock flow would offer import into a fresh profile (h8/h9 decisions).
- Choosing an export destination with no Tauri plugins has no precedent; import can reuse `<input type=file>` + raw IPC.
- `decisions.md`: the h21 backup must-do, h8 INV-S13 (one atomic export file, import only into a fresh profile), the h9 import deferral.
- `MAP.md` is stale (says 16 horizons done); rebuild or ignore its ordering.

## Decisions the next horizon must make

- Snapshot format evolution: version bump plus a blob section, or a separate container/sidecar; and how old exports stay readable.
- Blob encryption in the export: copy ciphertext as-is, or re-seal under the backup key.
- Export memory model: a single in-memory sealed file, or streamed/chunked.
- Policy for missing or orphan blobs at export.
- Import restore order and atomicity for `blobs/`; whether `profile_state` / `ensure_empty_profile` treat `blobs/` as part of the profile.
- How the UI picks the export destination and import source under the no-plugins rule.
- Scope: export + import-at-setup + change password together, or split.

## Artifacts to inspect

`crates/rentbook-vault/src/{snapshot,vault,blob_store,keys,keyfile}.rs`, `crates/rentbook-store/src/document_repository.rs`, `crates/rentbook-store/tests/documents_migration.rs`, `src-tauri/src/{session,error}.rs`, `src-tauri/src/commands/{documents,setup}.rs`, `src-tauri/tests/commands.rs`, `src-tauri/tauri.conf.json`, `ui/src/ipc/{invoke,contract}.ts`, `ui/src/screens/DocumentViewer.tsx`, `docs/roadmaps/rentbook/{decisions,MAP}.md`.
