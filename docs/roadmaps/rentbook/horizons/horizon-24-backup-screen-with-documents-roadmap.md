# Horizon 24 — Backup screen with documents (Rentbook)

## 🎯 What are we trying to achieve?

Rentbook gets a Backup page that saves the whole vault, scans and photos included, into one encrypted file you place wherever you like. On a computer where Rentbook has no data yet, the first screen can load that file back with the password it was made under or the 24 recovery words. A damaged or altered file is refused, and a failed import leaves nothing behind. Exports made before this change still open.

## 🧠 Why does this change need to happen?

Encrypted export and import already exist inside the code, but no screen uses them, so there is no way to make a backup from the app. They also skip documents: a restored vault would list every scan and photo without being able to open any of them.

## At a glance

- **Phases:** 6
- **Complexity:** High — a saved file format changes, and import must never lose or half-write data
- **Main risk:** documents follow the sealed part of the file, so import has to check each one against the sealed list before it writes anything
- **Target:** memory stays near one document plus the database, however many documents there are
- **Testing focus:** old exports still import, altered files are refused, failures leave nothing behind, no file path reaches the web page

## Order of work

```
Phase 1 — Add import of export files with documents
        ↓  (import can read the new file before anything writes it)
Phase 2 — Change export to include document files
        ↓  (the app command needs an export that includes documents)
Phase 3 — Add export command with native save window
        ↓  (import reuses the file-window setup and the new command module)
Phase 4 — Add import commands with native open window
        ↓  (the page needs the export command)
Phase 5 — Add Backup page with export button
        ↓  (the written hand check uses the Backup page, and the form needs the import commands)
Phase 6 — Add import form to first-run screen
```

```mermaid
graph TD
  import-reads-export-v2["Add import of export files with documents (import-reads-export-v2)"]
  export-writes-v2["Change export to include document files (export-writes-v2)"]
  export-command["Add export command with native save window (export-command)"]
  import-commands["Add import commands with native open window (import-commands)"]
  backup-page["Add Backup page with export button (backup-page)"]
  first-run-import["Add import form to first-run screen (first-run-import)"]
  import-reads-export-v2 --> export-writes-v2
  export-writes-v2 --> export-command
  import-reads-export-v2 --> import-commands
  export-command --> import-commands
  export-command --> backup-page
  import-commands --> first-run-import
  backup-page --> first-run-import
```

## Phases

### Phase 1 — Add import of export files with documents

Technical ID: `import-reads-export-v2` · Vault import (rentbook-vault) · infrastructure · medium blast radius (how much one phase touches)

**Goal** — Importing into an Empty profile accepts both export layouts: format version 1 (database only, as written today) and format version 2 (database plus the encrypted file of each Document), checking the whole file before writing anything and handling one document at a time. Result: The existing import functions, signatures unchanged, restore both the committed version 1 file and version 2 files into an Empty profile.

**Why** — Today an export file holds only the database, and import refuses any file that lists documents. Import has to understand the new layout before export starts writing it, so every export the app ever produces can be opened again. This phase also saves a real export made by today's code, which proves later that old files still open.

**Changes**

- As a separate first step, before any other source change, create and commit one version 1 export file with today's code: invented data, test Argon2 settings, store schema from migrations()[..8], holding a property, tenant, lease, ledger entries and two Document rows that share one blob address. Test that its format version field is 1, and that it imports by password and by recovery words and migrates on unlock with the expected records
- Define version 2 in snapshot.rs: the same 202-byte header with only the version number changed, a u64 length of the sealed body, the existing single sealed body (manifest and database copy), then for each address in the manifest, in order, a u32 length and the stored encrypted file bytes unchanged. Choose the reader by the header's version. Version 1 still refuses listed blobs, and version 3 and above is unsupported
- Keep export_to writing version 1 in this phase. Give seal a version argument and build version 2 files for tests with a small cfg(test) function that calls seal and appends the documents. Tests that need it are unit tests inside rentbook-vault, because files under tests/ cannot reach cfg(test) code
- Make the manifest decoder in snapshot.rs return the listed addresses for version 2; today it refuses any listed address and always returns an empty list
- Add a crate-private function in blob_store.rs that checks that given encrypted bytes open under a given address, so import can check a document before it is stored
- On import, open the file once and use that handle throughout. Before writing anything, open the sealed body, check the digest and schema version, and check that every listed file is present, in order, and decrypts under its address. Refuse repeated addresses and trailing bytes
- Before any allocation, check the body length against the real file size, and each document length against both the file size and MAX_DOCUMENT_BYTES + 41. Refuse Argon2 settings above 1 GiB memory, 16 passes or 16 lanes in header parsing, before any key is derived, and leave Keyfile::from_parts unchanged
- In the write pass, use the database bytes already checked in memory. Read each document again, repeat its length and decryption checks, and write those same bytes under temporary names. Keep a file already in blobs/ if it opens correctly under its address, and replace it if it does not. Then move documents into blobs/, move the database into place, and write the keyfile last. On failure remove the temporary files and only the documents that were not there before
- After all checks pass and before staging, remove temporary files left in the profile folder by an earlier interrupted import, recognised only by this import's own temporary name pattern, and test that no other file is touched
- If writing the keyfile fails during import, even after it was renamed into place, remove the keyfile this import wrote first, then the database and the documents it added, so the profile is Empty again and import can be retried. Add an inv_s24_ test that simulates an error after the keyfile rename
- Report a file shorter than the header, body length and one authentication tag as MalformedSnapshot, and any later cut, change, swap or extra byte as SnapshotTampered. Add no VaultError variant, and keep the existing import error tests passing
- Add tests by id: inv_s12_ and inv_s15_ for version 2 files; inv_s23_ for import (no more than one document is in flight beside the database copy); inv_s24_ (a failed import leaves no added documents and no keyfile); inv_s25_ (excessive Argon2 settings are refused). Change the existing unknown-version test from 2 to 3

**Files / areas**

- crates/rentbook-store/tests/fixtures/export_v1/ (new: one binary export file)
- crates/rentbook-store/tests/export_v1_fixture.rs (new)
- crates/rentbook-vault/src/snapshot.rs
- crates/rentbook-vault/src/vault.rs
- crates/rentbook-vault/src/blob_store.rs
- crates/rentbook-vault/tests/import.rs

**How to verify**

- **Older version 1 export files still import:** A binary file exists under crates/rentbook-store/tests/fixtures/export_v1/, and crates/rentbook-store/tests/export_v1_fixture.rs asserts that its bytes 4..6 are the little-endian number 1.
- **Changed, cut or hostile version 2 files are refused safely:** Tests named inv_s12_ or inv_s15_ cover a changed document byte, two swapped documents, a missing last document, a repeated address, an extra byte at the end, and a changed body length or document length. Each expects SnapshotTampered, not BlobTampered, BlobMissing or a raw read error.
- **A failed import leaves the profile Empty:** inv_s24_ tests force a failure while staging documents, after documents are moved, and while writing the keyfile. Each time there is no rentbook.keyfile, no rentbook.db, no staged file and no added document, and a second import succeeds.
- **Import holds one document in memory at a time:** An inv_s23_ test imports a version 2 file with at least three documents and asserts that the largest number of document bytes held at once is no more than one document.

**Done when** — The existing import functions, signatures unchanged, restore both the committed version 1 file and version 2 files into an Empty profile. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards** (rules the repo already enforces)

- g4: only safe Rust is used; the memory test counts bytes in flight instead of using an unsafe allocator
- g6: no migration is added; the older schema comes from slicing the existing list
- g8: rentbook-core is not changed
- g10: export_to still writes version 1 and its callers are untouched; the version 2 test writer is cfg(test), so clippy sees no unused code
- g11: INV-S23, INV-S24 and INV-S25 are new and have tests named by id; the fixture and all test data are invented

**Rollback** — Remove the version 2 reader. No version 2 file exists outside tests until the next phase.

<details><summary>Reference: full rubric (the checks used to grade this phase)</summary>

**Older version 1 export files still import** (`v1-files-still-import`, minimum score 8)

A real export file written by the code as it was before this phase imports and migrates. 10: the file is proven to be version 1 and every seeded record is compared; 8: both secrets work and the main records are compared; minScore is the bar for acceptable.

Passes when:

- A binary file exists under crates/rentbook-store/tests/fixtures/export_v1/, and crates/rentbook-store/tests/export_v1_fixture.rs asserts that its bytes 4..6 are the little-endian number 1.
- That test imports the file once by password and once by recovery words, through the public import functions with the full migrations() list.
- After unlock the test checks the property, tenant, lease and ledger values, and that the two document rows sharing one blob address became one document with the links of both. The file was made at schema 9, the migration just before the merge.
- inv_s12_listed_blob_is_rejected still exists in snapshot.rs and now seals a version 1 file.

Fails when, for example:

- The test builds its 'version 1' file at run time with the new writer, so an error shared by the new writer and reader goes unnoticed.
- The fixture was made with all nine store migrations, so nothing migrates on unlock.
- The test only checks that import returns Ok.

**Changed, cut or hostile version 2 files are refused safely** (`v2-tamper-and-limits`, minimum score 8)

Every byte outside the encrypted body is checked too, and no length or Argon2 setting from the file is trusted before it is limited. 10: every kind of change has its own test with an exact error; 8: all listed cases are tested; minScore is the bar for acceptable.

Passes when:

- Tests named inv_s12_ or inv_s15_ cover a changed document byte, two swapped documents, a missing last document, a repeated address, an extra byte at the end, and a changed body length or document length. Each expects SnapshotTampered, not BlobTampered, BlobMissing or a raw read error.
- Files cut anywhere inside the header, the body length or the first 16 body bytes give MalformedSnapshot. The existing half-length file test still expects VaultError::SnapshotTampered.
- The body length is compared with the real file size, and each document length with the file size and MAX_DOCUMENT_BYTES + 41, before any buffer of that size is created. MAX_DOCUMENT_BYTES is 25 * 1024 * 1024 today.
- inv_s25_ tests refuse memory above 1 GiB, more than 16 passes and more than 16 lanes separately, accept values exactly at the limits in header parsing, and Keyfile::from_parts is unchanged.
- The unknown-version test uses version 3 or higher, and version 2 is accepted.

Fails when, for example:

- A document that does not decrypt reaches the caller as BlobTampered because the blob_store error is passed straight through.
- The body length is checked but a document length of 4 GiB still reserves memory.
- Trailing bytes are ignored because reading stops after the last listed document.

**A failed import leaves the profile Empty** (`failed-import-leaves-nothing`, minimum score 8)

Whatever step fails, the profile can be imported into again and files that were there before are untouched. 10: a failure is simulated at each write step, including after the keyfile is in place; 8: failures before and after documents are moved are tested; minScore is the bar for acceptable.

Passes when:

- inv_s24_ tests force a failure while staging documents, after documents are moved, and while writing the keyfile. Each time there is no rentbook.keyfile, no rentbook.db, no staged file and no added document, and a second import succeeds.
- A failure reported after the keyfile was already renamed into place does not leave a keyfile without a database.
- A document file that was in blobs/ before and opens correctly is kept after a failure; one that does not open is replaced by a successful import.
- Leftovers with this import's own temporary names are removed, while .rentbook.db.setup-tmp-0000000000000000 and any other file keep their bytes.
- The writes happen in this order: documents, database, keyfile.

Fails when, for example:

- Cleanup deletes every address listed in the file, including a good document that was already there.
- Cleanup removes the database after a keyfile error but leaves the keyfile, so the app shows an unlock screen that can never work.
- Old temporary files are removed by matching every name that starts with a dot.

**Import holds one document in memory at a time** (`import-one-document-in-memory`, minimum score 7)

Import memory does not grow with the number of documents. 10: the count is taken in the real import path for both passes; 8: it is measured with several documents; minScore is the bar for acceptable.

Passes when:

- An inv_s23_ test imports a version 2 file with at least three documents and asserts that the largest number of document bytes held at once is no more than one document.
- The count is taken in the code that import actually runs, not in a separate copy written for the test.
- Import does not read the whole export file into memory: no fs::read of the export file remains in vault.rs.
- The export file is opened once and the same handle is used for the check pass and the write pass.

Fails when, for example:

- All checked documents are kept in a list between the check pass and the write pass.
- The counter is increased but never checked against a file with several documents.

Most likely failure: The likeliest failure is a late import error that leaves a keyfile, database or document behind, so route every write step through one cleanup guard that knows which files this import added.

</details>

### Phase 2 — Change export to include document files

Technical ID: `export-writes-v2` · Vault export (rentbook-vault) · infrastructure · medium blast radius (how much one phase touches)

**Goal** — export_to writes one format version 2 file holding the database copy and the encrypted files of the listed Documents, and returns the blob addresses of the documents it had to leave out. Result: UnlockedVault::export_to writes a version 2 export file that the import functions restore with identical document bytes, and returns the addresses of left-out documents.

**Why** — A landlord who restores an export without scans and photos has lost them. Documents can add up to several gigabytes, so they are copied into the export one at a time instead of being loaded together. This phase lists many files because every test that calls the changed export function is updated with it.

**Changes**

- Change export_to to take the blob addresses to include and return a must-use result listing the left-out ones. Write each address once even if the caller repeats it, and test that such an export imports. Update every caller and test. The vault still knows nothing about Document records
- Always write version 2 from export_to, even with no documents. Replace the test-only version 2 function with the production writer, and keep writing version 1 only in unit tests
- On export, read and check every stored file first, one at a time. List only the good ones in the manifest and return missing, damaged, oversized or unreadable ones as left out
- Then copy one file at a time: read it again, check that it decrypts under its address, and write those same bytes. If a listed file now fails, the whole export fails and the temporary file is removed. Test this with a hook between the check and the copy
- Add a variant of replace_file_atomically that takes a writer closure, and keep the slice version as a wrapper. For exports, do not report failure if only the folder sync after the final rename fails, because the complete file is already in place
- Extend the store round-trip test with an image and a PDF: import by password and by recovery words, then compare records, links and document bytes before any app session posts rent or activates leases
- Add tests by id: inv_s22_ (each listed document is carried byte for byte or reported as left out, and stray files are not included); inv_s23_ for export (no more than one document is in flight beside the database copy); inv_s13_ for a write failure partway through. Update the existing inv_s13 and inv_s14 unit tests that read exports through the version 1 reader
- Add a note to spec section 10 describing version 2. It says that someone holding the file can see how many documents it has and their sizes but not names or contents, that left-out files are allowed on manual import, and that Drive backup can reuse the sealed body without document bytes

**Files / areas**

- crates/rentbook-vault/src/snapshot.rs
- crates/rentbook-vault/src/vault.rs
- crates/rentbook-vault/src/blob_store.rs
- crates/rentbook-vault/src/keyfile.rs
- crates/rentbook-vault/src/lib.rs
- crates/rentbook-vault/tests/export.rs
- crates/rentbook-vault/tests/import.rs
- crates/rentbook-store/tests/export_import_round_trip.rs
- crates/rentbook-store/tests/address_migration.rs
- crates/rentbook-store/tests/document_merge_migration.rs
- crates/rentbook-store/tests/documents_migration.rs
- crates/rentbook-store/tests/held_lease_migration.rs
- docs/Rentbook — Personal Lease & Rent Manager.md

**How to verify**

- **Export carries every good document and reports the rest:** inv_s22_ tests compare each carried stored file byte for byte, and check that a stray file in blobs/ is not in the export.
- **What export writes, import restores:** export_import_round_trip.rs exports an image and a PDF, imports once by password and once by recovery words, and compares records, links and document bytes before any app session opens the vault.
- **Export holds one document in memory at a time:** An inv_s23_ test exports at least three documents and asserts that the largest number of document bytes held at once is no more than one document.
- **The spec describes the file that is written:** Section 10 describes the version 2 layout in the order the code writes it, with the size of each length field.

**Done when** — UnlockedVault::export_to writes a version 2 export file that the import functions restore with identical document bytes, and returns the addresses of left-out documents. Every check under *How to verify* passes its bar.

**Depends on** — Add import of export files with documents

**Guards** (rules the repo already enforces)

- g4: only safe Rust is used
- g6: no migration is added
- g10: all callers of export_to, which today are only tests in rentbook-vault and rentbook-store, change in the same phase
- g11: INV-S22 is new and its tests carry the id; all test data is invented

**Rollback** — Make export_to write version 1 again with its old signature. Keep the version 2 reader, because version 2 files may already exist.

<details><summary>Reference: full rubric (the checks used to grade this phase)</summary>

**Export carries every good document and reports the rest** (`export-complete-and-honest`, minimum score 8)

Each address given to export_to is either in the file byte for byte or in the returned left-out list, and a failed export changes nothing at the destination. 10: all failure kinds are tested separately; 8: missing, damaged and late failure are tested; minScore is the bar for acceptable.

Passes when:

- inv_s22_ tests compare each carried stored file byte for byte, and check that a stray file in blobs/ is not in the export.
- Missing, damaged, oversized and unreadable stored files are each returned as left out while the rest still export and import.
- Passing the same address twice writes it once, and that export imports.
- A test damages a listed file between the check and the copy. The export returns an error, no temporary file remains, and a file already at the destination keeps its old bytes.
- Export and import with no documents do not create a blobs folder: the existing import test still finds only ["rentbook.db", "rentbook.keyfile"] as visible files.

Fails when, for example:

- A read error other than 'not found' (for example, no permission) aborts the whole export instead of leaving that document out.
- The copy step trusts the first check and writes the second read without decrypting it again.
- Callers drop the left-out list with `let _ =` to silence the must-use warning in a test that should assert it is empty.

**What export writes, import restores** (`exports-open-again`, minimum score 8)

A real version 2 export restores the same vault with either secret. 10: every kind of record, link and document is compared; 8: both secrets work and documents are compared byte for byte; minScore is the bar for acceptable.

Passes when:

- export_import_round_trip.rs exports an image and a PDF, imports once by password and once by recovery words, and compares records, links and document bytes before any app session opens the vault.
- A document left out of the export keeps its entry and links after import, and reading its file gives BlobMissing.
- The export and import tests under crates/rentbook-vault/tests/ now run over version 2 files. Their expected errors are unchanged: the half-length file still gives VaultError::SnapshotTampered.
- The version 1 fixture test from the previous phase passes without edits.
- The test-only version 2 function from the previous phase is gone; tests use the production writer.

Fails when, for example:

- Only the password import is compared, so a recovery-words import that cannot open documents goes unnoticed.
- An expected error in an existing tamper test is changed to make it pass.
- Two version 2 writers remain, and tests check the one the app does not use.

**Export holds one document in memory at a time** (`export-one-document-in-memory`, minimum score 7)

Export memory does not grow with the number of documents. 10: the count is taken in the real export path for both the check and the copy; 8: it is measured with several documents; minScore is the bar for acceptable.

Passes when:

- An inv_s23_ test exports at least three documents and asserts that the largest number of document bytes held at once is no more than one document.
- The count is taken in the code that export_to actually runs, not in a separate copy written for the test.
- The export is written through the writer-closure variant of replace_file_atomically; no buffer holds the whole export file.

Fails when, for example:

- The check pass keeps every good document in a list for the copy pass.
- Documents are read one at a time but appended to one buffer that is written at the end.

**The spec describes the file that is written** (`spec-note-is-accurate`, minimum score 7)

Section 10 of the spec matches the code and is honest about what is visible. 10: a reader could write a parser from it; 8: layout, visibility and Drive are all covered; minScore is the bar for acceptable.

Passes when:

- Section 10 describes the version 2 layout in the order the code writes it, with the size of each length field.
- It says that someone holding the file can see how many documents it has and their sizes, but not names or contents.
- It says that left-out files are allowed on manual import, and that Drive backup keeps the database plus an address list and can reuse the sealed body.

Fails when, for example:

- The note describes the document length as 8 bytes while the code writes 4.
- The visible document count and sizes are not mentioned.

Most likely failure: The likeliest failure is a document problem that aborts the export instead of being reported as left out, so treat every read or check error in the first pass as left out and only errors in the copy pass as a failed export.

</details>

### Phase 3 — Add export command with native save window

Technical ID: `export-command` · Desktop app commands (src-tauri) · application · medium blast radius (how much one phase touches)

**Goal** — A desktop command opens the native save window, exports the unlocked vault to the chosen place off the main thread, and reports success, cancel or a plain error, naming each Left-out document. Result: A registered export_vault command that returns cancelled, or exported with the list of left-out documents, covered by tests over temporary folders.

**Why** — The vault library can write an export, but the app has no way to ask for one. A long export also keeps the app's single vault session busy, and three existing commands wait for that session on the thread that draws the window, so they must move off it or the window would freeze.

**Changes**

- Make session_state, lock and record_activity async commands that use spawn_blocking, like the other commands. Add a test that reads the command sources and fails if any Tauri command is not async
- Add Session::export, which holds the session for the whole export so no document can be deleted during it. It requires the Unlocked state, lists all Documents through DocumentRepository::list_matching with the default filter, ends that database borrow, then calls export_to
- Record activity at the start and end of Session::export while the session is still held, so the 15-minute auto-lock does not fire as soon as a long export ends
- Refuse a destination inside the vault's own folder by comparing real (canonical) folder paths, with a plain validation message, before anything is written
- Add export_vault_in(session, path, created_at) as a plain function that tests can call without a window. Return left-out documents with id, original name and added date, so documents with the same name can be told apart
- Pin tauri-plugin-dialog =2.9.0 and register it in lib.rs. Do not register the fs plugin it brings in, and grant no dialog or fs permission
- Add the thin export_vault command: suggest a file name with today's local date from the session's date clock, open the save window from a blocking worker thread without holding the session, return a cancelled result if nothing is chosen, and otherwise call export_vault_in with the current UTC time in seconds. The vault state is checked again after the choice
- Give export storage failures their own text, with no file path in it: check free space and write access, and the chosen disk may not accept a file this large (FAT32 disks stop at 4 GiB). Give a document file that fails during the copy a plain message that nothing was saved. Use existing error kinds
- Register the command everywhere the repo checks: build.rs, generate_handler!, default.json, the generated permission file, the pinned count from 39 to 40, and the command and argument lists in contract.ts. Make contract.test.ts skip AppHandle parameters as it already skips State and Request
- Test success, a left-out document, locked and recovery states, the storage error text, auto-lock after a long export, and inv_s26_ (an export can never be written inside the vault folder)

**Files / areas**

- src-tauri/Cargo.toml
- Cargo.lock
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/export_vault.toml (new, generated)
- src-tauri/src/lib.rs
- src-tauri/src/session.rs
- src-tauri/src/error.rs
- src-tauri/src/commands/mod.rs
- src-tauri/src/commands/backup.rs (new)
- src-tauri/src/commands/lock.rs
- src-tauri/src/commands/profile.rs
- src-tauri/tests/commands.rs
- src-tauri/tests/backup_commands.rs (new)
- ui/src/ipc/contract.ts
- ui/src/ipc/contract.test.ts

**How to verify**

- **No command waits for the vault on the window's thread:** session_state, lock and record_activity, which are plain `pub fn` today, are `pub async fn` and call the session inside spawn_blocking.
- **Export works on one steady, unlocked vault:** Session::export takes the session lock once and keeps it from listing documents until export_to returns.
- **An export can never land inside the vault folder:** inv_s26_ tests refuse the vault folder itself, its blobs subfolder, and the vault folder reached through a symbolic link or a path with `..`.
- **The result says clearly what happened:** Closing the window without choosing returns a cancelled result, not an error.
- **The new add-on gives the webview nothing:** src-tauri/Cargo.toml pins tauri-plugin-dialog to =2.9.0, and lib.rs registers it without registering tauri_plugin_fs.

**Done when** — A registered export_vault command that returns cancelled, or exported with the list of left-out documents, covered by tests over temporary folders. Every check under *How to verify* passes its bar.

**Depends on** — Change export to include document files

**Guards** (rules the repo already enforces)

- g1: build.rs, generate_handler!, default.json, the generated permission file and the count (40) change together; that test also fails if any dialog or fs permission is granted
- g2: contract.ts changes in the same phase and the contract test skips AppHandle; no ErrorKind is added
- g3: tauri.conf.json and its content security policy are not changed
- g4: only safe Rust is used
- g5: the new types in contract.ts and the contract test change pass TypeScript strict mode
- g7: the save window is opened from Rust only, and the webview gets no fs, shell, http or dialog permission; this is the one plugin the user allowed
- g11: INV-S26 has a test named with its id, and all test data is invented

<details><summary>Reference: full rubric (the checks used to grade this phase)</summary>

**No command waits for the vault on the window's thread** (`window-never-waits`, minimum score 8)

While an export holds the session, no command can block the thread that draws the window. 10: the test also catches an async command that touches the session without spawn_blocking; 8: all commands are async and the three changed ones use spawn_blocking; minScore is the bar for acceptable.

Passes when:

- session_state, lock and record_activity, which are plain `pub fn` today, are `pub async fn` and call the session inside spawn_blocking.
- A test reads every file in src-tauri/src/commands/ and fails if a function under #[tauri::command] is not async. It also asserts that it found 40 commands, so it cannot pass by finding none.
- The Session methods with the same names stay synchronous, and the existing tests that call them pass unchanged.
- The save window opens inside spawn_blocking, before any Session method that takes the lock is running.

Fails when, for example:

- lock becomes `async fn` but calls session.lock() directly, so it blocks an async worker thread.
- The test looks only at lock.rs and profile.rs, so the next synchronous command is missed.
- The save window opens inside a with_store closure, so every other command waits while the landlord browses folders.

**Export works on one steady, unlocked vault** (`session-held-and-kept-open`, minimum score 8)

The document list and the copied files come from the same locked session, and a long export does not lock the vault as it ends. 10: success and failure are both tested with a fake clock; 8: the long-export case is tested; minScore is the bar for acceptable.

Passes when:

- Session::export takes the session lock once and keeps it from listing documents until export_to returns.
- A locked session returns the Locked kind. A session opened with recovery words returns WrongState, as other data commands do with 'set a new password before opening your records'. No file is created in either case.
- A test gives the session an activity clock that jumps once past the timeout between the start and end records of the export. check_auto_lock then returns false, and the same test fails if the end record is removed.
- Activity is also recorded when the export fails.
- The command checks the vault state after a place is chosen, so a vault that locked while the window was open gives the Locked error.

Fails when, for example:

- with_store lists the documents and a second lock then exports, so a document deleted in between is reported as damaged.
- Activity is recorded only on success because an early `?` skips it.
- The long-export test advances the clock before the export starts and proves nothing.

**An export can never land inside the vault folder** (`destination-safe`, minimum score 8)

The check compares real folders, not text. 10: links and subfolders are both tested; 8: the vault folder and one indirect route to it are tested; minScore is the bar for acceptable.

Passes when:

- inv_s26_ tests refuse the vault folder itself, its blobs subfolder, and the vault folder reached through a symbolic link or a path with `..`.
- Choosing rentbook.db or rentbook.keyfile as the export file is refused and both files keep their bytes.
- The refusal has the Validation kind, names no path, and happens before any temporary file is written.
- A folder whose name only starts with the vault folder's name is accepted.

Fails when, for example:

- The code canonicalizes the export file itself, which fails because the file does not exist yet, and then skips the check.
- Paths are compared as text, so a sibling folder such as vault-backup is refused.
- Only the direct parent is compared, so blobs/ is accepted.

**The result says clearly what happened** (`plain-results`, minimum score 7)

Success, cancel, left-out documents and each failure can be told apart without technical detail. 10: every message tells the landlord what to do next; 8: all results are distinct and tested; minScore is the bar for acceptable.

Passes when:

- Closing the window without choosing returns a cancelled result, not an error.
- Each left-out document has its id, original name and added date as YYYY-MM-DD. A test uses two documents with the same name.
- A failed write to the destination no longer shows 'the vault files could not be read or written'. It mentions free space, write access and the 4 GiB limit of some disks, and contains no path.
- A document that fails during the copy gives a message that nothing was saved, not 'file not available in this profile'.
- contract.ts describes the same result shape, and no ErrorKind is added.

Fails when, for example:

- The new storage text is put in the shared storage() helper, so every other command now talks about export disks.
- Left-out documents are returned as blob addresses.
- A cancel is returned as a Validation error, so the page shows a red message.

**The new add-on gives the webview nothing** (`dialog-stays-in-rust`, minimum score 9)

The dialog add-on is usable only from Rust, and the command lists stay exact. 10: a test names the forbidden permissions directly; 8: the existing list test proves it; minScore is the bar for acceptable.

Passes when:

- src-tauri/Cargo.toml pins tauri-plugin-dialog to =2.9.0, and lib.rs registers it without registering tauri_plugin_fs.
- capabilities/default.json contains no entry starting with dialog: or fs:, and ui/package.json has no dialog package.
- The pinned command count changes from 39 to 40, and the existing list comparison is not loosened.
- contract.test.ts skips AppHandle beside State|Request and still compares every other parameter.

Fails when, for example:

- dialog:default is added to default.json because the add-on's guide says so.
- The AppHandle filter is written so broadly that a real parameter is skipped too.

Most likely failure: The likeliest failure is the folder check or the activity record missing an edge path, so canonicalize the destination's parent folder and record activity after export_to returns, before using `?` on its result.

</details>

### Phase 4 — Add import commands with native open window

Technical ID: `import-commands` · Desktop app commands (src-tauri) · application · medium blast radius (how much one phase touches)

**Goal** — Desktop commands let the first-run screen choose an export file in the native open window and import it with the export-time password or the recovery words, while the chosen path stays in Rust. Result: A working import command flow (choose a file, then import by password or recovery words) that restores an export into an Empty profile and leaves it Locked, covered by tests over temporary folders.

**Why** — On a new computer the landlord needs to rebuild Rentbook from an export file. The screen must never handle file paths itself, so the Rust side remembers the chosen file and lets the landlord retry a mistyped password without choosing it again.

**Changes**

- Add Session import methods for the password and for the recovery words. They reuse ensure_closed and the vault's own Empty-profile check, pass the store's migrations, and leave the vault Locked after success
- Refuse import in every state except an Empty profile. When setup was started but not finished, say that Rentbook must be closed and reopened before importing
- Add choose_import_file: open the native open window from a blocking worker thread without holding the session, keep the chosen path in managed app state, and return only the file name, or nothing on cancel. A cancel keeps any earlier choice
- Add import_vault_with_password and import_vault_with_words. They use the remembered path, run on a blocking worker thread, wrap the secret in Zeroizing, return a plain validation error if no file was chosen, keep the path after a failure and clear it after success
- Put the logic in plain functions that take a path, so tests run over temporary folders without a window
- Give storage failures during import their own text about reading the file and free space, with no file path in it, using existing error kinds
- Register the three commands in build.rs, generate_handler!, default.json, the generated permission files, the pinned count from 40 to 43, and contract.ts
- Test export then import through the app functions for both secrets and compare document bytes through view_document_in. Also test a left-out document showing the existing missing-file error, a wrong secret followed by a successful retry, a damaged file, a newer schema, and refusal in each non-empty state
- Add an inv_s27_ test: no export or import command has a path parameter from the webview, and the chosen path is never returned to it

**Files / areas**

- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/ (three new generated files)
- src-tauri/src/lib.rs
- src-tauri/src/session.rs
- src-tauri/src/error.rs
- src-tauri/src/commands/backup.rs
- src-tauri/tests/commands.rs
- src-tauri/tests/backup_commands.rs
- ui/src/ipc/contract.ts

**How to verify**

- **Import runs only when Rentbook has no data:** Tests cover pending setup, locked, opened with recovery words, unlocked, and a leftover database without a keyfile. Each is refused and the profile files keep their bytes.
- **The webview never sees or sends a file path:** An inv_s27_ test reads the parameters of export_vault, choose_import_file and both import commands, and fails if one carries a path.
- **A mistyped secret does not lose the chosen file:** A wrong password followed by the right one succeeds without choosing again, and the same holds for recovery words.
- **Export then import works through the app's own functions:** For both the password and the recovery words, a test exports an image and a PDF, imports into a new folder, unlocks, and gets identical bytes from view_document_in.

**Done when** — A working import command flow (choose a file, then import by password or recovery words) that restores an export into an Empty profile and leaves it Locked, covered by tests over temporary folders. Every check under *How to verify* passes its bar.

**Depends on** — Add import of export files with documents, Add export command with native save window

**Guards** (rules the repo already enforces)

- g1: all command lists, the generated permission files and the count (43) change together
- g2: contract.ts lists the three commands and their argument names in the same phase; no ErrorKind is added
- g4: only safe Rust is used
- g5: the new types in contract.ts pass TypeScript strict mode
- g7: file access and decryption stay in Rust, and the webview gets no new plugin permission
- g11: INV-S27 has a test named with its id, and all test data is invented

<details><summary>Reference: full rubric (the checks used to grade this phase)</summary>

**Import runs only when Rentbook has no data** (`only-empty-profile`, minimum score 8)

Every state except an Empty profile refuses import and changes nothing. 10: every state is tested with both secrets; 8: every state is tested; minScore is the bar for acceptable.

Passes when:

- Tests cover pending setup, locked, opened with recovery words, unlocked, and a leftover database without a keyfile. Each is refused and the profile files keep their bytes.
- During unfinished setup the message says to close and reopen Rentbook. The shared check says only 'setup is not finished' today, and unlocking must keep that text.
- A locked profile is refused with the existing message 'a vault is already set up in this folder'.
- After a successful import session_state returns Locked, and the vault opens with the normal unlock command.

Fails when, for example:

- ensure_closed's text is changed for everyone, so unlocking also tells the landlord to restart.
- Import sets the session to Unlocked and skips the normal opening steps.
- Only the unlocked state is tested, and a pending setup is silently thrown away.

**The webview never sees or sends a file path** (`path-stays-in-rust`, minimum score 9)

Rust alone knows where the chosen file is. 10: the test covers parameters, results and error messages; 8: parameters and results are covered; minScore is the bar for acceptable.

Passes when:

- An inv_s27_ test reads the parameters of export_vault, choose_import_file and both import commands, and fails if one carries a path.
- choose_import_file returns only the last part of the path, checked on a file in a nested folder.
- No import error message contains the folder or the file's path, including when the file was deleted after it was chosen.
- Both import commands wrap the typed password or words in Zeroizing before the blocking work starts.

Fails when, for example:

- The inv_s27_ test searches for the word `path` only, so a parameter named `file` passes.
- A read error is formatted with the path in it.
- The full path is returned and shortened in the webview.

**A mistyped secret does not lose the chosen file** (`retry-keeps-choice`, minimum score 8)

The chosen file is kept exactly as long as it is useful. 10: each transition is tested through functions that need no window; 8: retry, cancel and success are tested; minScore is the bar for acceptable.

Passes when:

- A wrong password followed by the right one succeeds without choosing again, and the same holds for recovery words.
- A cancelled window keeps the earlier choice, and choosing another file replaces it.
- After a successful import the choice is cleared, and another import command returns a Validation error saying no file was chosen.
- The lock that guards the chosen path is released before the import starts and is not held while the open window is showing.

Fails when, for example:

- The path is taken out of the state before the import and not put back after an error.
- A cancel stores 'nothing' over the earlier choice.
- These rules sit only inside the Tauri command, so no test can reach them.

**Export then import works through the app's own functions** (`round-trip-through-app`, minimum score 8)

What the landlord exported opens after import, and bad files give a plain answer. 10: every listed case asserts both kind and message; 8: every listed case asserts the kind; minScore is the bar for acceptable.

Passes when:

- For both the password and the recovery words, a test exports an image and a PDF, imports into a new folder, unlocks, and gets identical bytes from view_document_in.
- A document left out at export keeps its entry and links after import, and opening it gives 'file not available in this profile'.
- A damaged file gives DamagedVault and a newer schema gives SchemaTooNew, and session_state still returns NeedsSetup afterwards.
- A storage failure during import mentions reading the file and free space, while other commands keep 'the vault files could not be read or written'.
- The pinned command count is 43.

Fails when, for example:

- The test imports with an empty migration list, so a real file is refused as newer.
- The recovery-words case stops after import and never opens a document.
- The import reuses the export's storage text and talks about saving.

Most likely failure: The likeliest failure is the chosen path being lost or its lock held during an import, so copy the path out, release the lock, run the import, and clear the path only on success.

</details>

### Phase 5 — Add Backup page with export button

Technical ID: `backup-page` · Desktop app screens (ui) · interface · small blast radius (how much one phase touches)

**Goal** — The landlord can open a Backup page from the sidebar, export the vault, and see a clear result that names every Left-out document. Result: A Backup page reachable from the sidebar that runs an export and shows its result, covered by screen tests.

**Why** — The export command needs a place in the app where the landlord can use it. An export that left some documents out must look like a warning, not a full success, or the landlord could trust an incomplete backup.

**Changes**

- Add Backup to the sidebar page list with an icon, and add its branch in ShellScreen
- Build BackupScreen with one export button and short text: the file holds all records and documents, and opens with the current password or the 24 recovery words
- Keep the running export and its last result in ShellScreen and pass them down, so switching pages does not lose the list of left-out documents or allow a second export
- Show a busy state with the button disabled and a note that other actions, including locking, wait until the export finishes. Tell the landlord not to quit Rentbook until it finishes. Show no percentage and no cancel button
- Show the results separately: success, a warning listing each left-out document by name and added date, a plain error message, and no message after a cancel
- Put page styles in backup.css, import it from styles/index.css, and reuse the existing card, button and form styles
- Test the busy, success, left-out, cancel and error states and switching pages during an export, and update the page list in ShellScreen.test.tsx
- Add Export file and Left-out document to GLOSSARY.md, and extend Vault to include document files

**Files / areas**

- ui/src/screens/BackupScreen.tsx (new)
- ui/src/screens/BackupScreen.test.tsx (new)
- ui/src/screens/Sidebar.tsx
- ui/src/screens/ShellScreen.tsx
- ui/src/screens/ShellScreen.test.tsx
- ui/src/styles/screens/backup.css (new)
- ui/src/styles/index.css
- GLOSSARY.md

**How to verify**

- **An incomplete backup never looks like a full success:** With left-out documents the page shows an element with role="alert" that says the file was saved but is incomplete, and does not show the plain success text.
- **Switching pages does not lose or repeat an export:** A test starts an export, opens another page, lets the export finish, returns to Backup and finds the left-out list.
- **The page explains the file and the wait:** Before an export the page says that the file holds all records and documents, and opens with the current password or the 24 recovery words.
- **Backup behaves like every other page:** Backup comes after "Documents" in the sidebar with its own icon. The page list in ShellScreen.test.tsx includes it, and a test opens it.

**Done when** — A Backup page reachable from the sidebar that runs an export and shows its result, covered by screen tests. Every check under *How to verify* passes its bar.

**Depends on** — Add export command with native save window

**Guards** (rules the repo already enforces)

- g2: the screen uses the command already in contract.ts, so the contract does not change
- g5: passes TypeScript strict mode with no unused names
- g7: the page only calls a command and shows its result; it handles no path, key or file
- g11: tests use invented document names only

<details><summary>Reference: full rubric (the checks used to grade this phase)</summary>

**An incomplete backup never looks like a full success** (`left-out-is-a-warning`, minimum score 8)

The landlord can see at a glance whether everything was saved. 10: no wording or style could be mistaken for full success; 8: each result has its own clear message; minScore is the bar for acceptable.

Passes when:

- With left-out documents the page shows an element with role="alert" that says the file was saved but is incomplete, and does not show the plain success text.
- Every left-out document is listed with its name and added date, and two with the same name appear as two rows.
- A cancel shows no message, and an error shows the command's message and no success text.
- Starting a new export removes the previous result.

Fails when, for example:

- The success text appears above the warning, so the page says both.
- The list uses the document name as its React key, so two documents with the same name cause a duplicate key warning or lose a row.
- An old success message stays visible beside a new error.

**Switching pages does not lose or repeat an export** (`survives-page-switch`, minimum score 8)

The running export belongs to the shell, not to the page. 10: switching is tested both during and after the export; 8: switching during the export is tested; minScore is the bar for acceptable.

Passes when:

- A test starts an export, opens another page, lets the export finish, returns to Backup and finds the left-out list.
- Returning while the export is still running shows the busy state with the button disabled, and export_vault was called once.
- BackupScreen receives the running state and the result as props and keeps no copy of its own.
- Two quick clicks on the button call export_vault once.

Fails when, for example:

- The busy flag is in ShellScreen but the result is in BackupScreen, so the list disappears.
- The button is disabled only after the next render, so a double click starts two exports.

**The page explains the file and the wait** (`busy-and-guidance`, minimum score 7)

The landlord knows what the file holds, how it opens, and why the app waits. 10: the text is short, plain and complete; 8: every point is present; minScore is the bar for acceptable.

Passes when:

- Before an export the page says that the file holds all records and documents, and opens with the current password or the 24 recovery words.
- While busy it says that other actions, including locking, wait until the export finishes, and not to quit Rentbook.
- There is no percentage and no cancel button.
- The page shows no file path and does not ask for the password.

Fails when, for example:

- The text says 'your password' without saying that a later password change does not affect this file's password.
- The note about quitting appears only after the export has finished.

**Backup behaves like every other page** (`fits-the-shell`, minimum score 7)

The new page uses the existing navigation, styles and words. 10: nothing about it looks added on; 8: navigation, styles and glossary are all updated; minScore is the bar for acceptable.

Passes when:

- Backup comes after "Documents" in the sidebar with its own icon. The page list in ShellScreen.test.tsx includes it, and a test opens it.
- backup.css is imported in styles/index.css and only adds what the shared card, button and form styles lack.
- GLOSSARY.md has Export file and Left-out document entries in the same form as the others, including an _Avoid_ line.
- The glossary's Vault entry, which now says 'The encrypted database plus its keyfile in one profile folder', also names the document files.

Fails when, for example:

- The page list in the test is not updated, so the active-page check never looks at Backup.
- backup.css is written but never imported, and no test notices.

Most likely failure: The likeliest failure is export state kept in BackupScreen and lost on a page switch, so move the running flag and the last result into ShellScreen and pass them down.

</details>

### Phase 6 — Add import form to first-run screen

Technical ID: `first-run-import` · Desktop app screens (ui) · interface · medium blast radius (how much one phase touches)

**Goal** — When Rentbook has no data yet, the first-run screen offers to import an export file with the password or recovery words, then sends the landlord to the unlock screen. Result: An import option on the first-run screen that restores an export file and opens the unlock screen, covered by screen tests.

**Why** — A landlord moving to a new computer starts with an empty Rentbook, so the first screen is the only safe place to bring a backup in. Native windows cannot be tested automatically in this project, so the phase also gives the landlord written safe steps for one real check.

**Changes**

- Offer import beside setup on the first step of SetupScreen only, before recovery words are created, with a way back to setup
- Build ImportForm: choose a file, show its name, pick password or recovery words, and import. Keep the chosen file after a wrong secret so the landlord can retry, and treat closing the open window as no change
- Show a busy state with the controls disabled and a note not to quit Rentbook until it finishes, and clear the typed secret after success
- Move the private recovery-word error wording out of RecoveryScreen into recoveryWordsMessage.ts and use it in both places, without changing its text
- Add an onImported callback to SetupScreen and connect it in App.tsx to the existing unlock view
- Test choosing a file, cancel, both secrets, a wrong password followed by a retry, a damaged file message, the unfinished-setup refusal and the move to the unlock screen
- Add Import to GLOSSARY.md
- Write docs/backup-hand-check.md with exact user steps: quit the app; copy the whole app.rentbook.desktop data folder before the first unlock with migration 0010; export with at least one image and one PDF, and check that the window still responds; quit; move the folder aside; start and import; compare records and open both documents; quit; restore the original folder. State that the user runs this after the phase and that no gate depends on it

**Files / areas**

- ui/src/App.tsx
- ui/src/App.test.tsx
- ui/src/screens/SetupScreen.tsx
- ui/src/screens/SetupScreen.test.tsx
- ui/src/screens/ImportForm.tsx (new)
- ui/src/screens/ImportForm.test.tsx (new)
- ui/src/screens/RecoveryScreen.tsx
- ui/src/screens/recoveryWordsMessage.ts (new)
- ui/src/styles/screens/setup.css
- GLOSSARY.md
- docs/backup-hand-check.md (new)

**How to verify**

- **Import is offered only on the first setup step:** The import option shows on the step guarded by step.name === "password" and is absent on the two recovery-word steps.
- **A wrong secret is easy to correct and never stays on screen:** After a wrong password the file name is still shown, and a second try succeeds with choose_import_file called only once.
- **Recovery-word errors read the same in both places:** recoveryWordsMessage and its number helper exist only in recoveryWordsMessage.ts, and RecoveryScreen.tsx and ImportForm.tsx both import it.
- **A finished import leads to the normal unlock screen:** An App test starts with needsSetup, completes an import, and finds the Unlock Rentbook heading.
- **The written check cannot cost the landlord real data:** docs/backup-hand-check.md tells the user to quit the app and copy the whole app.rentbook.desktop folder, with its full macOS path, before the first unlock.

**Done when** — An import option on the first-run screen that restores an export file and opens the unlock screen, covered by screen tests. Every check under *How to verify* passes its bar.

**Depends on** — Add import commands with native open window, Add Backup page with export button

**Guards** (rules the repo already enforces)

- g2: the screen uses commands already in contract.ts, so the contract does not change
- g5: passes TypeScript strict mode with no unused names
- g7: the form sends only the secret and receives only a file name; paths and decryption stay in Rust
- g11: tests and the written steps contain no real tenant names or amounts

<details><summary>Reference: full rubric (the checks used to grade this phase)</summary>

**Import is offered only on the first setup step** (`offered-only-at-start`, minimum score 8)

The landlord can choose import before recovery words exist, and never after. 10: going there and back leaves no trace; 8: the offer and the way back are tested; minScore is the bar for acceptable.

Passes when:

- The import option shows on the step guarded by step.name === "password" and is absent on the two recovery-word steps.
- A way back returns to the setup form, and an error from the import form is not shown there.
- App.tsx also shows this screen for pendingSetup, so a test covers the refusal that asks the landlord to close and reopen Rentbook.
- begin_setup is never called while importing.

Fails when, for example:

- The import link sits outside the step check, so it also shows beside the 24 words.
- The setup form's password error stays on screen above the import form.

**A wrong secret is easy to correct and never stays on screen** (`retry-and-secrets`, minimum score 8)

The form keeps the file and drops the secret. 10: both secrets are tested through failure, retry and success; 8: the password path is fully tested and the words path succeeds; minScore is the bar for acceptable.

Passes when:

- After a wrong password the file name is still shown, and a second try succeeds with choose_import_file called only once.
- Closing the open window without choosing leaves the shown file name and the form unchanged.
- The typed password or words are gone from the field after a successful import, and switching between password and recovery words clears the other field.
- The recovery words field turns off autocomplete, autocorrect, capitals and spell check, like the existing one.
- Import cannot be pressed before a file is chosen or while the secret is empty.

Fails when, for example:

- A cancel returns nothing and the form then shows an empty file name.
- The password stays in component state after the landlord switches to recovery words.
- Only the password path has a retry test.

**Recovery-word errors read the same in both places** (`shared-recovery-messages`, minimum score 8)

One function gives the wording for unlocking and for importing. 10: one source with unchanged text; 8: both screens use it and existing tests pass unchanged; minScore is the bar for acceptable.

Passes when:

- recoveryWordsMessage and its number helper exist only in recoveryWordsMessage.ts, and RecoveryScreen.tsx and ImportForm.tsx both import it.
- The text is unchanged, including 'These are real recovery words, but they do not open this Rentbook.', and RecoveryScreen.test.tsx passes without edits.
- An import test shows the message for a misspelled word with its position.
- A damaged file or a newer version shows the command's own message.

Fails when, for example:

- The function is copied instead of moved.
- The import form shows the raw 'expected 24 recovery words, got 12' text.

**A finished import leads to the normal unlock screen** (`ends-at-unlock`, minimum score 8)

Success has one clear next step. 10: the whole path is tested from App; 8: the callback and the screen change are tested; minScore is the bar for acceptable.

Passes when:

- An App test starts with needsSetup, completes an import, and finds the Unlock Rentbook heading.
- onUnlocked is not called by an import.
- While the import runs, every control, including the way back, is disabled and a note says not to quit Rentbook.
- A failed import stays on the form and enables the controls again.

Fails when, for example:

- The way back stays enabled, so the landlord can start setup during an import.
- The form calls onUnlocked, so the app opens on a locked vault and shows an error.

**The written check cannot cost the landlord real data** (`safe-hand-check`, minimum score 8)

Someone who did not build this can follow the steps without risk. 10: every step says what should be seen; 8: the steps are complete and in a safe order; minScore is the bar for acceptable.

Passes when:

- docs/backup-hand-check.md tells the user to quit the app and copy the whole app.rentbook.desktop folder, with its full macOS path, before the first unlock.
- The export goes outside that folder, and the steps check that the window still responds during it.
- The original folder is moved aside, not deleted, before importing, and the last step puts it back after quitting the app.
- The steps compare named kinds of records and open one image and one PDF after the import.
- The file says that the user runs this after the phase and that no automatic check depends on it.

Fails when, for example:

- The steps say to delete the folder to get an empty profile.
- The original folder is put back while the app is still open.
- The folder is called 'the data folder' with no location.

Most likely failure: The likeliest failure is a secret or an error message surviving a switch between setup, password and recovery words, so reset both whenever the view or the kind of secret changes.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| conflict: main-thread freeze during export is certain, not possible | session_state (profile.rs:8), lock and record_activity (lock.rs:8,13) are sync commands; Tauri runs these on the main thread. App.tsx:104-108 calls session_state every 30 s while the vault is open, and all three take the session mutex (session.rs:102,224,242). Any export holding that mutex past a poll freezes the window. | src-tauri/src/session.rs | Plan this before the export command: make the three commands async/off-thread (#[tauri::command(async)] exists), or do not hold the mutex for the whole export. If the mutex is released, delete_document could remove a blob mid-copy. |
| needs: native dialog plugin | missing from Cargo.lock. Checked on 2026-12-12 with cargo tree in a scratch project that used this repo's Cargo.lock: tauri-plugin-dialog 2.9.0 resolves with tauri 2.13.0 unchanged and brings in tauri-plugin-fs 2.8.0. It was resolved, not built. | src-tauri/Cargo.toml | Pin it with '=' in export-command, which needs network access once, and build. Do not register the fs plugin. No npm dialog package is needed for Rust-only use. |
| needs: streaming AEAD without a new crate | present. chacha20poly1305 =0.10.1 has feature stream = [aead/stream] and aead 0.5.2 (locked) contains EncryptorBE32/DecryptorBE32; the feature is not enabled today. XChaCha with BE32 takes a 19-byte nonce prefix, while the header nonce field is 24 bytes (snapshot.rs:17). | crates/rentbook-vault/Cargo.toml | Only a feature flag changes. The format contract must state how the 24-byte header nonce maps to the 19-byte stream nonce (the rest is still authenticated as AAD), plus chunk size and final-chunk rule. |
| Vault export/import memory path | Everything is whole-buffer: export_to reads the DB copy into a Vec and seals it (vault.rs:191-219), seal_body concatenates again (snapshot.rs:120-134), import uses fs::read and open_body (vault.rs:513-516), and write_restored_profile takes &[u8] (vault.rs:529). | crates/rentbook-vault/src/vault.rs | Version 2 needs its own writer over Write and reader over Read. Keep seal/open_body as the version 1 path; dispatch on version after reading only the 202-byte header. |
| needs: version 1 export fixture | missing. There is no tests/fixtures folder, and snapshot::seal, parse_header and open_body are pub(crate) in a private module. Only unit tests inside rentbook-vault can build version 1 bytes once export_to writes version 2; rentbook-store and src-tauri tests cannot. | crates/rentbook-vault/src/lib.rs | Before changing export_to, generate and commit a version 1 file with invented data and an older store schema using today's code (or add a test-support feature). It proves criterion 6, including migration on unlock. Keep v1 seal under cfg(test). |
| Tests pinning version 1 | snapshot.rs tests pin version 1: inv_s12_header_is_exactly_the_spec_fields (1u16), inv_s12_unknown_format_version_rejected (treats 2 as unknown), inv_s12_listed_blob_is_rejected, inv_s12_hostile_blob_count_is_malformed. vault.rs tests inv_s13_* and inv_s14_import_restores_* parse exports through parse_header/open_body (vault.rs:678-885). | crates/rentbook-vault/src/snapshot.rs | The format phase must move unknown-version to 3 and keep the rest against the v1 path. vault.rs tests need a v2 reading helper when export_to switches, in the same phase. |
| conflict: INV-S15 tests versus staging | inv_s15_wrong_secret_or_tampered_file_leaves_target_unchanged (tests/import.rs:208) requires a missing target folder to stay missing after flipped-byte, truncated and wrong-secret imports, and an existing folder to be byte-identical. inv_s15_newer_schema_rejected also asserts the folder is not created. | crates/rentbook-vault/tests/import.rs | Either verify the whole file in a first streaming pass before writing anything (preserves INV-S15 literally, costs a second read), or stage and also remove a folder import created. Decide in the contract; verify-first is simpler. |
| Import errors expected by tests | The same test fixes error types: truncated file, flipped nonce and flipped body must be SnapshotTampered; flipped salt WrongPassword. Files shorter than header plus tag must be MalformedSnapshot (inv_s12_every_truncation_up_to_the_header_is_malformed). | crates/rentbook-vault/tests/import.rs | The v2 reader should map any stream authentication failure or early end after the header to SnapshotTampered, so these tests keep passing unchanged over v2 exports. |
| replace_file_atomically | Takes a full slice (keyfile.rs:195-217). Callers: Keyfile::write_atomic (155), Blobs::put (blob_store.rs:51), export_to (vault.rs:204). It writes a dot-prefixed temp beside the target, fsyncs, renames, then sync_dir. If sync_dir fails it returns an error although the target was already replaced. | crates/rentbook-vault/src/keyfile.rs | Add a variant taking a writer closure and keep the slice version as a wrapper, with its hook tests intact. For exports, a sync_dir failure on an external or network disk would report failure after replacing the file; decide how to treat it. |
| needs: blob ciphertext portable to an imported profile | present by construction, untested. Blob keys derive only from the master key (HKDF blobs, then blob-aead/blob-hmac; keys.rs:19-24,105-125). File is [version 1][24-byte nonce][ciphertext+tag], AAD = version plus address (blob_store.rs:96-131); no folder or installation id is involved. | crates/rentbook-vault/src/blob_store.rs | Copy stored bytes unchanged. Add a test opening imported documents after both a password and a recovery-words import. |
| Bad blob cases | Blobs::read gives BlobMissing for not found; BlobTampered for too short, unknown version, changed, swapped or wrong key; Io for anything else, such as permission denied or a directory. It reads the file with no size cap and does not recompute the address. Blobs has only put, read and remove. | crates/rentbook-vault/src/blob_store.rs | Add a crate-level check-and-return-sealed-bytes method, capped near 25 MiB + 41 bytes. Reading once, verifying, then writing those same bytes avoids a check-to-copy gap. Put included and left-out lists in a closing record. |
| Argon2 bounds on untrusted headers | Keyfile::from_parts (keyfile.rs:127-151) checks only p_cost <= 0xFFFFFF and argon2::Params::new: m_cost >= 8 and >= 8*p_cost, t_cost >= 1. m_cost and t_cost may reach u32::MAX; argon2 allocates all blocks with vec! (about 4 TiB), aborting the process. App default is 64 MiB/3/1. | crates/rentbook-vault/src/keyfile.rs | Add practical ceilings in snapshot header parsing, not from_parts, which also parses real local keyfiles. Return MalformedSnapshot before deriving. Applies to v1 imports too. |
| needs: list of document blob addresses and names | present. DocumentRepository::list_matching(&DocumentFilter::default()) returns every Document in id order with blob_address and original_name (ports.rs:41-45, document_repository.rs:196-238). find_by_address maps one address to an id. | crates/rentbook-core/src/documents/application/ports.rs | No new store query or migration is needed. One call in the app gives both the address list for the vault and the address-to-name map. |
| Migration 0010 guarantees | 0010 merges duplicates and creates a UNIQUE index on documents_document(blob_address), so one address maps to exactly one Document. Nothing makes original_name unique; different files may share a name. | crates/rentbook-store/src/migrations/0010_one_document_per_file.sql | A left-out address names one Document. Return id, name and added date so same-named documents are distinguishable on the Backup page. |
| needs: session access for export | missing. Session lends only a unit of work and Blobs through with_store_and_blobs (session.rs:205-221); export_to needs &UnlockedVault, which nothing exposes. Blobs borrows the vault's master key, so it cannot outlive the mutex guard. | src-tauri/src/session.rs | Add Session::export and Session::import methods. Export must collect addresses, end the store borrow, then call the vault. Copying without the mutex would need an explicit owned export handle. |
| Auto-lock and long work | A thread calls check_auto_lock every 30 s (lib.rs:18,66-71) and locks when idle >= 15 min. It waits on the mutex, so it cannot interrupt an export but can lock right after one. Activity comes only from webview key, pointer and wheel events (activity.ts:3), so an open native dialog counts as idle. | src-tauri/src/lib.rs | Never hold the mutex while a dialog is open. Recheck Unlocked after the choice and return Locked if not. Call record_activity at export start and end so the left-out list stays visible. |
| Session states for import | States are NoProfile, PendingSetup, Locked, Recovered, Unlocked. ensure_closed allows NoProfile and Locked and refuses the rest with WrongState; the vault's ensure_empty_profile then gives AlreadySetUp or LeftoverDatabase. After import, session_state reads the disk and reports locked without any state change. | src-tauri/src/session.rs | Import can reuse ensure_closed plus the vault check. A webview reload after begin_setup shows the first-run screen while Rust is still PendingSetup, so import is refused there until restart; handle or word that case. |
| guard g2: AppHandle parameter breaks the contract test | contract.test.ts:38 drops only parameters typed State or Request. A dialog command taking app: AppHandle or window would be counted as a webview argument and fail the argument-key test. No command uses AppHandle today. | ui/src/ipc/contract.test.ts | The first dialog command must extend that filter to AppHandle in the same phase, or keep the handle or a picker in managed State. A picker in State also makes the command flow testable with a fake. |
| guard g1: places to change per command | A new command touches build.rs COMMANDS, lib.rs generate_handler!, default.json, the 39 in registered_declared_and_permitted_commands_are_the_same_list (tests/commands.rs:671), contract.ts Commands and COMMAND_ARG_KEYS, plus a tracked generated file in src-tauri/permissions/autogenerated (39 files). | src-tauri/tests/commands.rs | Each phase adding commands updates all of these and commits the generated toml. That test demands permitted equals declared exactly, so it already fails on any dialog: or fs: permission; no separate pin is needed for default.json. |
| guard g2: ErrorKind and VaultError changes | A new ErrorKind must be added in the same order to error.rs and ERROR_KINDS ('error kinds match the ErrorKind enum in error.rs'). The VaultError match in error.rs:139-167 is exhaustive. All snapshot errors currently map to DamagedVault but pass their plain text through. | src-tauri/src/error.rs | Any new VaultError variant forces an error.rs edit in the same phase. Decide whether import needs its own kind (for example a damaged export file); DamagedVault wording is already about the export. Storage text says 'vault files', misleading for a full or unwritable export disk. |
| Command pattern and tests | Heavy commands are async, clone Arc<Session> and use spawn_blocking; secrets are wrapped in Zeroizing. Logic sits in plain *_in(&Session, ...) functions tested over TempDir with Session::new, insecure Argon2 and FixedClock (tests/documents_commands.rs:51-76). attach_document sends a raw body with metadata headers. | src-tauri/src/commands/documents.rs | Write export_vault_in(session, path, created_at) and import_vault_in(session, path, secret) as plain functions; only a thin command opens the dialog. The raw-body route is not needed here. |
| Local date and export time | LocalDateClock::today gives the local date through chrono with a UTC fallback, and with_store passes it to work. Nothing in src-tauri supplies unix seconds; export_to takes created_at as i64. The profile folder is app_data_dir for app.rentbook.desktop, created in setup (lib.rs:22-31). | src-tauri/src/clock.rs | Use the session's date clock for the suggested file name and chrono Utc::now().timestamp() for created_at. Compare canonical parent paths against Session.dir to refuse exports inside the vault folder. |
| UI routing for Backup and import | App.tsx maps needsSetup and pendingSetup to SetupScreen, whose props are only call and onUnlocked; navigation.showUnlock exists. A page needs Sidebar PAGES and ICONS (Sidebar.tsx:1-11) and a branch in ShellScreen.tsx:69-74. ShellScreen.test.tsx:9 repeats the page list. | ui/src/App.tsx | Add an onImported prop wired to showUnlock, a Backup page and icon, and update that test list. Switching pages unmounts the screen, so a running export's result would be lost unless state is lifted or navigation is blocked. |
| UI test and style conventions | Screens receive call as a prop; tests pass vi.fn() cast to Call and reject with {kind, message}. Styles are plain CSS imported in styles/index.css (2300 lines in total); setup.css is 16, shell.css 150, components/forms.css 157, buttons.css 83. Recovery-word error wording is private in RecoveryScreen.tsx:27-47. | ui/src/styles/index.css | Add screens/backup.css and its import; reuse forms, buttons and card. Share recoveryWordsMessage with the import form instead of copying it. |
| How Documents shows missing files | Tiles and lists show originalName. A missing blob gives DocumentFileMissing, 'file not available in this profile' (error.rs:171); a damaged one gives DamagedVault with the vault text. These appear when a file is loaded; browse_documents does not check files. | ui/src/screens/DocumentsScreen.tsx | Left-out documents after import already behave as assumed, with no new work. Export is the first place that checks every file, so expect previously unnoticed damage to surface there. |
| conflict: spec section 10 and D12 | Spec section 10 defines the file as header plus one AEAD body of manifest and database; D12 says snapshots carry the database and a blob list only, with blobs uploaded separately. Restore also expects integrity_check and a check that every Document's blob is present. Slice 1 only asks that a fresh-profile import reproduces state. | docs/Rentbook — Personal Lease & Rent Manager.md | Add a note that manual exports use version 2 with document bytes while Drive keeps the database plus address list. State that known left-out files are allowed on manual import. |
| GLOSSARY.md | No contradiction. Document and Profile state (Empty / Set up) match the confirmed answers, but Vault is defined as 'the encrypted database plus its keyfile', without document files. Export file, Import, Blob, Manifest and Left-out document have no entries. | GLOSSARY.md | Extend the Vault entry to include document files and add Export file, Import and Left-out document; a small docs task in the last phase, beside the decisions entry that narrows 'no Tauri plugins'. |
| needs: memory-bound proof | missing. No test measures memory. A counting global allocator needs unsafe; forbid(unsafe_code) covers each crate's lib but not separate integration-test files under tests/. | crates/rentbook-vault/src/lib.rs | Prefer a safe structural test: run the writer and reader over instrumented Write/Read or a blob source that records the largest buffer and number of blobs held. Otherwise allow unsafe in one integration test explicitly. |
| needs: live run of the app | present as a user step only. Format, session, command and screen work is testable without the running app. Only native dialogs, window responsiveness during export and the final round trip need it. Horizon 23 is still not hand-checked, and migration 0010 runs on the first unlock. | docs/roadmaps/rentbook/decisions.md | No phase should block on a live run. Put one hand check at the end, preceded by closing the app and copying the vault folder; importing needs a separate empty profile folder, since the app has one fixed folder. |
| needs: empty profile for the hand check | missing. The profile folder is always app_data_dir (lib.rs:23); there is no override by environment variable, argument or setting. Testing import in the running app therefore means moving the real vault folder aside. | src-tauri/src/lib.rs | Write exact safe steps for the user (quit, rename the folder, import, compare, restore), or run once with a temporary different identifier through a tauri config override. Do not add a profile switch to the product without approval. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases and how they comply |
|---|---|---|---|---|
| g1 | build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json list the same commands, and the declared count equals exactly 39 (line 671); each new command updates all of them and the count. | on cargo test --workspace | src-tauri/tests/commands.rs | Phase 3: build.rs, generate_handler!, default.json, the generated permission file and the count (40) change together; that test also fails if any dialog or fs permission is granted; Phase 4: all command lists, the generated permission files and the count (43) change together |
| g2 | contract.ts commands equal the registered ones, argument keys equal the Rust parameter names camelCased, ERROR_KINDS equals the ErrorKind enum in order, and the currency and country lists match Rust. | on npm test (ui) | ui/src/ipc/contract.test.ts | Phase 3: contract.ts changes in the same phase and the contract test skips AppHandle; no ErrorKind is added; Phase 4: contract.ts lists the three commands and their argument names in the same phase; no ErrorKind is added; Phase 5: the screen uses the command already in contract.ts, so the contract does not change; Phase 6: the screen uses commands already in contract.ts, so the contract does not change |
| g3 | csp and devCsp in tauri.conf.json equal pinned strings exactly; blob: is allowed only in img-src and frame-src. | on cargo test --workspace | src-tauri/tests/csp.rs | Phase 3: tauri.conf.json and its content security policy are not changed |
| g4 | #![forbid(unsafe_code)] in all four crates. | on compile | crates/*/src/lib.rs, src-tauri/src/lib.rs, src-tauri/src/main.rs | Phase 1: only safe Rust is used; the memory test counts bytes in flight instead of using an unsafe allocator; Phase 2: only safe Rust is used; Phase 3: only safe Rust is used; Phase 4: only safe Rust is used |
| g5 | TypeScript strict mode, with no unused locals or parameters and no switch fallthrough. | on typecheck and ui build | ui/tsconfig.json | Phase 3: the new types in contract.ts and the contract test change pass TypeScript strict mode; Phase 4: the new types in contract.ts pass TypeScript strict mode; Phase 5: passes TypeScript strict mode with no unused names; Phase 6: passes TypeScript strict mode with no unused names |
| g6 | Store migrations sit in static MIGRATIONS: [Migration; 9] (versions 2–10); a new migration is 0011 and must bump the array length. | on compile | crates/rentbook-store/src/migrations/mod.rs | Phase 1: no migration is added; the older schema comes from slicing the existing list; Phase 2: no migration is added |
| g7 | Domain rules, persistence and crypto live in Rust; the UI never computes balances or touches keys; no shell, fs or http plugins in the webview. | always (design rule) | docs/adr/0001-tauri-rust-core.md | Phase 3: the save window is opened from Rust only, and the webview gets no fs, shell, http or dialog permission; this is the one plugin the user allowed; Phase 4: file access and decryption stay in Rust, and the webview gets no new plugin permission; Phase 5: the page only calls a command and shows its result; it handles no path, key or file; Phase 6: the form sends only the secret and receives only a file name; paths and decryption stay in Rust |
| g8 | rentbook-core stays free of Tauri, SQLite, network and crypto. | always (design rule) | docs/roadmaps/rentbook/decisions.md (horizon 1) | Phase 1: rentbook-core is not changed |
| g9 | Leases never end automatically. | always (design rule) | docs/adr/0002-leases-never-end-automatically.md | applies to every phase |
| g10 | Cargo build, test, clippy with warnings denied and fmt pass, plus ui typecheck, vitest and build. | phase verification, run by hand (no CI or git hooks exist) | docs/roadmaps/rentbook/vision.md, horizon-23 roadmap (repoGuards) | Phase 1: export_to still writes version 1 and its callers are untouched; the version 2 test writer is cfg(test), so clippy sees no unused code; Phase 2: all callers of export_to, which today are only tests in rentbook-vault and rentbook-store, change in the same phase |
| g11 | Every in-scope invariant has a test named with its INV id (highest in code: inv_s21 and inv_d13, so next free are INV-S22 and INV-D14), and fixtures use invented data only. | phase verification | docs/roadmaps/rentbook/decisions.md (horizon 1) | Phase 1: INV-S23, INV-S24 and INV-S25 are new and have tests named by id; the fixture and all test data are invented; Phase 2: INV-S22 is new and its tests carry the id; all test data is invented; Phase 3: INV-S26 has a test named with its id, and all test data is invented; Phase 4: INV-S27 has a test named with its id, and all test data is invented; Phase 5: tests use invented document names only; Phase 6: tests and the written steps contain no real tenant names or amounts |
| g12 | No phase pushes to a remote unless the user explicitly asks. | always | docs/roadmaps/rentbook/decisions.md (horizon 2) | applies to every phase |

## Out of Scope

- Import over existing data or from inside the unlocked app: confirmed as out; it waits for the Slice 2 Drive restore with its safety copy.
- Changing the password in the app: confirmed as out, although MAP.md row 20 groups it with this screen.
- Google Drive backup, scheduled or on-close backups, retention, and last-backup or stale-backup warnings: these are Slice 2 work.
- Merging two vaults or importing only some records: Rentbook has one computer and no sync (spec D20).
- Deleting stray blob files no Document uses: export skips them, and deleting user files needs its own decision.
- Repairing damaged or missing stored files, or checking them on re-upload: export only reports them.
- Progress percentage, cancel and resume: a busy state is enough for the first version.
- Splitting an export over several files, compression or incremental exports: the user chose one file, and the encrypted content does not compress.
- A separate password for the export file: INV-S14 already fixes the export-time password and the recovery words as the way in.
- Unencrypted exports such as CSV, PDF or the annual report: a different feature with different privacy rules.
- Other deferred Documents work (rename, notes, lightbox, bulk actions): unrelated to export and import.
- A second encrypted container around the whole export file (chunked encryption): fails gate 3 (speculative abstraction); stored files are already encrypted and tied to their address, and the sealed manifest lists them
- Hiding the number and sizes of documents from someone holding the file: fails gate 1 (asked for); the user accepted that these are visible
- Releasing the vault session during an export so other actions can continue: fails gate 2; moving the three main-thread commands off that thread stops the freeze, and holding the session prevents a document being deleted during the copy
- Returning a list of left-out documents from import: fails gate 2; the export already names them, and opening one after import shows the existing missing-file error
- Clearing the leftover-database state after a crash between moving the database and writing the keyfile: fails gate 2; this short window exists today and the new document step comes before it
- A profile-folder switch for testing import in the running app: fails gate 1; the written hand-check steps move the real folder aside instead
- A shared file-picker interface with a fake for tests: fails gate 3; the logic is in plain functions that take a path, and the native windows are covered by the hand check
- A counting memory allocator for tests: fails gate 4 (ceremony); measuring bytes in flight proves the limit without unsafe code or a new dependency

## Required Materials

| Name | Kind | Why needed | How to get it |
|---|---|---|---|
| tauri-plugin-dialog =2.9.0 and its indirect dependencies (tauri-plugin-fs 2.8.0, tauri-plugin 2.8.0, rfd 0.18.0) | tool | export-command and import-commands open the native save and open windows from Rust | Run one cargo fetch with network access at the start of export-command, then confirm that it builds with tauri =2.13.0. The fs plugin comes in as a dependency and must not be registered. |

## Success Criteria

1. A Backup page in the sidebar exports to a place chosen in the native save window and reports success, cancel or a plain error. The file is written atomically, so a failed export leaves no partial file under the chosen name and an existing file there is untouched.
2. The export is one format version 2 file holding the database copy and the encrypted bytes of every stored file a Document references. Stray blob files are not included.
3. A missing or damaged stored file does not stop the export; the Backup page names each Document that was left out.
4. The first-run screen offers import with a file chosen in the native open window, opened by the export-time password or the 24 recovery words. It is refused in every other session state.
5. Export then import into an empty profile reproduces properties, tenants, leases, ledgers, documents and links as exported, and every included Document opens with identical bytes. This is compared before the first unlock posts rent or activates leases.
6. Version 1 files still import, proven by a test over a file in the version 1 layout, including one with an older schema that then migrates on unlock.
7. INV-S12 to INV-S15 hold with documents included: a changed, cut-short, reordered or swapped part is rejected with a typed error; a wrong secret, damaged file or newer schema leaves the profile Empty with no vault files and no staged leftovers; the keyfile is written last.
8. Neither export nor import holds all documents in memory: use is bounded by the database copy plus about one document (at most 25 MB plaintext), shown by a test.
9. The webview gets no dialog or fs permission, and no command accepts a file path from the webview.
10. New invariants are numbered from INV-S22 and have tests named with their id. Cargo build, test, clippy with warnings denied and fmt pass, as do ui typecheck, vitest and build.
11. User step after the last phase, not a gate for any phase: The user does one hand check in the running app: export with at least one image and one PDF, then import into an empty profile.
12. Add import of export files with documents: The existing import functions, signatures unchanged, restore both the committed version 1 file and version 2 files into an Empty profile.
13. Change export to include document files: UnlockedVault::export_to writes a version 2 export file that the import functions restore with identical document bytes, and returns the addresses of left-out documents.
14. Add export command with native save window: A registered export_vault command that returns cancelled, or exported with the list of left-out documents, covered by tests over temporary folders.
15. Add import commands with native open window: A working import command flow (choose a file, then import by password or recovery words) that restores an export into an Empty profile and leaves it Locked, covered by tests over temporary folders.
16. Add Backup page with export button: A Backup page reachable from the sidebar that runs an export and shows its result, covered by screen tests.
17. Add import form to first-run screen: An import option on the first-run screen that restores an export file and opens the unlock screen, covered by screen tests.

## Candid Review

**Final verdict: Go** (second review, of the five-phase version).

**Biggest worry:** Phase 1 is big: about 15 files, the file format, two-pass export and import, limits and four new rules at once. It is workable because export_to has only test callers, but the version 1 sample file must be made before any other change. The user later chose to split that phase in two, which answers the size worry; the split version was not reviewed again.

**Size checks** (estimates; the real vault was not read)

- Export file on the disk the landlord picks: ESTIMATE: 3 MB per scan or photo x 1,000 documents = 3 GB, plus a ~1 MB database (spec D3). Both document numbers are assumptions; the real vault was not read. One document is capped at 25 MiB (document.rs:7); the count is not capped. Limit: APFS, the normal Mac disk: free space is the practical limit, and a full disk is reported and the temporary file removed. FAT32 stops at 4 GiB per file, close to this estimate; phase 2's error text now says so. — ok
- Temporary copies while importing: ESTIMATE: 3 GB of staged documents + ~1 MB database = ~3 GB in the profile folder, because files are renamed into place rather than copied again Limit: Free space on the Mac's disk; phase 3 gives running out its own message and phase 1 removes the staged files on failure — ok
- Memory held during export or import: 26,214,400 + 41 bytes for one stored file (document.rs:7, blob_store.rs layout) x about 2 copies while it is checked = ~50 MiB, plus a few copies of a ~1 MB database (spec D3) = under ~60 MiB (estimate) Limit: Several GB of RAM on a desktop Mac — ok
- Document address list in the sealed manifest: 32 bytes x 1,000 documents (estimate) = 32 KB Limit: u32 count field, about 4.29 billion entries; the list must also fit inside the body length, which is checked against the file size — ok

**First verdict: Rethink.** The first plan added a second encryption layer around documents that are already encrypted. The user chose the simpler file on 2026-12-12: the existing sealed part, then the encrypted documents unchanged. The accepted cost is that someone holding the file can see how many documents it has and their sizes.

The second review also raised four small concerns, all fixed in the phases: leftovers from an interrupted import, a document listed twice, proof that the old sample file is version 1, and cleanup that could delete a file that was already there. Still open: a hidden partial file left by an interrupted **export** is not removed automatically.

## Alignment Preview

One redirect round (the simpler file). The user then approved five phases and the listed small decisions.

## Quality Gate

- **Path:** full (all planning stages)
- **Critic:** one pass; 9 of 11 checks passed; `blockers: 1 raised, 0 discarded on evidence, 0 downgraded, 1 confirmed`
- **Blocker, healed:** the vault phase was too big. Split into import first, export second, with the user's approval
- **Major, healed:** the dialog add-on was missing from Required Materials
- **Minor, fixed:** how the auto-lock test moves time, evidence for the add-on version, repeated out-of-scope entries, success criteria split into separate lines, and the decision about the add-on recorded in decisions.md
- **Added from the code check:** a failure while writing the keyfile during import could leave a vault that can neither unlock nor import; phase 1 fixes it
- **Accepted debt:** phase 2 lists 13 files because the tests that call the changed function are updated with it; phase 3 lists 16 files because each new command is registered in many places
- **Verification call:** not needed
- **Verdict:** passed after healing. The fixes were applied directly, not by a healer call, and the critic was not run again on the healed plan

## Cost

9 helper calls against a budget of 9–11: memory brief, analysis, discovery, phases (2, one for the redirect), candid review (2), rubrics, critic.

## Full analysis

**Domain shape:** technical — The work is an encrypted file format, streaming file handling and session wiring with no new landlord rules, and spec section 6.6 itself calls Backup infrastructure, not a domain context.

| Term | Meaning |
|---|---|
| Export file | The single encrypted file a manual export writes, holding the database copy and the stored files of all included Documents. |
| Import | Rebuilding a vault from an export file into an Empty profile, offered only on the first-run screen. |
| Empty profile | A profile folder with no keyfile and no database, which is the only place an import may write. |
| Format version | The number in the export file's header: 1 is the older document-free layout, 2 is the layout that carries documents. |
| Manifest | The encrypted description inside an export file: schema version, installation id, creation time, database digest and the stored files it lists. |
| Document | One stored file, such as a scan, photo or PDF, kept once no matter how many records it is linked to. |
| Blob | The encrypted file on disk that holds a Document's bytes, named by its blob address. |
| Left-out document | A Document whose blob was missing or damaged at export, so the export file has its entry but not its bytes and the Backup page names it. |

**Assumptions**

- confirmed: Import is offered only on the first-run screen, when Rentbook has no data yet. The Backup page does export only, and replacing current data is out.
- confirmed: One official Tauri add-on, the dialog plugin, is allowed for native save and open windows. It is opened from Rust only, and the webview gets no dialog or fs permission. This narrows the horizon 9 'no Tauri plugins' decision.
- confirmed: A document whose stored file is missing or damaged does not stop the export. Everything else is exported and the screen names the documents that could not be included.
- confirmed: A manual export is one file holding the database and all documents. This extends the spec section 10 format, and older document-free exports (format version 1) must still import.
- confirmed: Changing the password in the app is not in this horizon.
- Every new export is written as format version 2, even when there are no documents. Version 1 is read only.
- The plaintext header keeps its version 1 fields and order; only the version number changes. The existing sealed body (manifest and database) is reused and stored files follow it unchanged.
- A stored file that cannot be read for any reason counts as damaged: it is left out and its Document is named.
- The encrypted manifest lists only the stored files that are included; a left-out Document is known by its database entry having no listed file.
- After import, a Document whose file was left out keeps its entry and links, and opening it shows the existing missing-file error.
- Version 1 files carry no documents, so any Document entries in one import without their files and show the same error.
- Export needs an unlocked vault and does not ask for the password again. The page says the file opens with the current password or the recovery words.
- Import leaves the vault Locked; the user then opens it through the existing unlock or recovery-words screen. A recovery-words opening still requires a new password.
- The path picked in the open window stays in Rust, so a wrong password can be retried without choosing the file again.
- Closing the save or open window without choosing is a cancel, not an error, and changes nothing.
- The save window suggests a file name containing today's local date. The export time is supplied by the app, not by rentbook-vault.
- An export location inside the vault's own folder is refused, so an export can never overwrite the database, keyfile or blobs.
- Blob files already present in an otherwise empty profile do not block import. An imported file replaces one with the same address, and the others are left alone.
- rentbook-vault does not learn about Documents: the store supplies the blob addresses and the app turns addresses into Document names.
- No new store or vault database migration is needed.
- Export and import show a busy state with the buttons disabled, with no percentage and no cancel.
- Spec section 10 gets a short note describing the version 2 manual export file, so the document matches the code.
- confirmed: Version 2 keeps the existing sealed body for the manifest and database and appends the already encrypted stored files. Someone holding the file can see how many documents it has and their sizes, never names or contents.
- A stored file that passes the check but then fails during the copy fails the whole export with a plain error, and nothing is left behind.

**Risks**

- Reliability: export_to, import, seal and open_body all work on whole in-memory byte arrays, and replace_file_atomically takes a full slice. Adding documents to this path would need several GB of memory, so export and import must both stream.
- Decision conflict: INV-S15 says import writes nothing unless every check passes, but several GB cannot be checked fully in memory. Import must either check the whole file first or stage files under temporary names and remove them on failure. The promise becomes 'nothing is left behind', and the profile must stay Empty until the keyfile is written last.
- Crash window: a crash after the database is renamed in but before the keyfile is written leaves the existing LeftoverDatabase error, which the app cannot clear. Placing documents before the database keeps this window as short as it is today; otherwise it grows with vault size. A crash can also leave large staged files.
- Decision conflict: the horizon 8 decision says the file follows spec section 10 exactly and Slice 2 reuses it. The user's newer answer wins for manual export, but Drive backup (spec D12) still expects a database plus an address list, so the version 2 layout must not force Drive to carry document bytes.
- Frozen window: the session holds one mutex for the length of a command, and record_activity and lock are synchronous Tauri commands, which run on the main thread. If either is called during a long export or import, the window can freeze and locking has to wait.
- Deadlock: a blocking native dialog opened on the main thread, or while the session mutex is held, can hang the app. The vault may also auto-lock while the dialog is open, so the unlocked state must be checked after the user chooses.
- Auto-lock: a long export counts as inactivity unless recorded, so the vault could lock as soon as it finishes and hide the list of left-out documents.
- Security: import reads an untrusted file, and Argon2 settings are used before the header is authenticated. Keyfile::from_parts bounds parallelism only by the library limit and sets no practical limit on memory or passes, so a crafted file could exhaust memory or hang the app. Lengths and counts in the new layout also need limits before anything is allocated.
- Copying stored ciphertext as-is relies on the imported profile having the same master key. That should hold because the wraps are carried over, but it is untested; a test must open imported documents after both a password import and a recovery-words import.
- False reassurance: an export with left-out documents could look like a full success. The result must be a clear warning that names them.
- Disk space: export needs room for a second copy of everything, and import may need room for staged files. A full disk must give a plain error and remove the temporary file.
- Repo guards: new commands must be added to build.rs, generate_handler!, default.json, the pinned count of 39 and the ui contract together. The existing test inv_s12_listed_blob_is_rejected must stay true for version 1 and not simply be deleted.
- Dependency: the dialog plugin must be pinned to a version that works with tauri 2.13.0, and it may bring the fs plugin in as an indirect dependency. No permission for either may reach the webview, and a test should pin that.
- Native windows cannot be covered by the agreed automated tests (no WebDriver), so path handling must sit in plain functions tested over temporary folders, and the dialog itself relies on the hand check.
- Horizon 23 has not been hand-checked in the running app. The user must close the app and copy the whole vault folder before the first unlock with migration 0010, including for this horizon's hand check.
- Integrity: stored files sit outside the sealed body, so import must check them against the authenticated address list (count, order, each opens under its address, nothing after the last) or a cut-short or swapped file could pass.
- Left-out documents: the manifest is sealed before the copy, so export checks every stored file first and reads each one twice.
