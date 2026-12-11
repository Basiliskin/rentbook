# Horizon 21 — Document archive (Rentbook)

## 🎯 What are we trying to achieve?

Let the landlord attach files (lease scans, IDs, receipts, photos) to any property, unit, lease or tenant, see them listed, open images and PDFs inside Rentbook, and delete them. Every file is stored only encrypted, under a name derived from its content so identical files are kept once. Links use a generic "record kind + record id" pair, so vendors and expenses can be added later without changing the storage.

## 🧠 Why does this change need to happen?

Rentbook keeps every record in an encrypted vault, but there is nowhere to keep the paperwork behind those records. The vault already derives a key reserved for files, but no code uses it, the database has no document tables, the app's message channel only carries JSON (far too slow for a 25 MB file), and the page's security rules (CSP) block in-memory file previews.

## At a glance

- **Phases:** 6
- **Complexity:** High — new encrypted file store, a database migration, four raw-byte commands, a security-rule change and four pages
- **Main risk:** the Mac webview may not show a PDF from an in-memory link; you check it by hand, and if it fails Rust marks PDFs as not viewable (attach-only)
- **Target:** 25 MB per file; no plaintext ever on disk; identical files stored once
- **Testing focus:** invariant tests (inv_s18–s21, inv_d2–d5), refusal kinds, blob/commit ordering, exact CSP pin, object-URL clean-up, per-page entry points

---

## Order of work

```
Phase 1 — Add Document rules and use cases to core
        ↓  (needs the Blob address type from Phase 1)
Phase 2 — Add encrypted blob store to the vault
        ↓  (implements the repository port defined in Phase 1)
Phase 3 — Add SQLite document repository and migration 0008
        ↓  (joins the vault blob store (Phase 2) and the SQLite repository (Phase 3))
Phase 4 — Add attach, list, view and delete document commands
        ↓  (calls the four commands from Phase 4)
Phase 5 — Add Documents panel with in-app viewer
        ↓  (opens the panel from Phase 5 on each page)
Phase 6 — Add Documents buttons to four entity pages
```

```mermaid
graph TD
  add_documents_core["Add Document rules and use cases to core (add-documents-core)"]
  add_vault_blob_store["Add encrypted blob store to the vault (add-vault-blob-store)"]
  add_sqlite_document_repository["Add SQLite document repository and migration 0008 (add-sqlite-document-repository)"]
  add_document_commands["Add attach, list, view and delete document commands (add-document-commands)"]
  add_documents_panel["Add Documents panel with in-app viewer (add-documents-panel)"]
  add_documents_page_buttons["Add Documents buttons to four entity pages (add-documents-page-buttons)"]
  add_documents_core --> add_vault_blob_store
  add_documents_core --> add_sqlite_document_repository
  add_vault_blob_store --> add_document_commands
  add_sqlite_document_repository --> add_document_commands
  add_documents_core --> add_document_commands
  add_document_commands --> add_documents_panel
  add_documents_panel --> add_documents_page_buttons
```

### Phase 1 — Add Document rules and use cases to core

Technical ID: `add-documents-core` · Documents · application · medium

**Goal** — Give rentbook-core a pure Documents domain: a Document (id, blobAddress, size, mime, originalName, addedAt, viewableKind, links), a Document link of (Entity kind, entity id), the closed Entity kind set Property | Unit | Lease | Tenant, a validated Blob address value, the 25 MB attach cap and the magic-byte rule that decides whether a Document is viewable. Then add the Documents application layer on top: a DocumentRepository port, a linked-entity existence check, and the attach, list, delete and remove-lease-documents use cases, all reachable from the unit of work.

**Why** — Every later phase speaks in these types. The vault names blob files by Blob address, the store saves Documents, the commands refuse oversize or non-viewable files. If these rules live in one pure module first, every layer above enforces the same rule instead of re-deriving it. rentbook-core may only depend on thiserror and time (guard g8). So this phase is plain Rust: a Blob address is 64 lowercase hex characters checked by hand, and 'sniffing' (identifying a file's type from its first few 'magic' bytes, e.g. %PDF or the PNG signature) is a byte comparison. The rules 'a link needs an existing entity of a known kind', 'a blob is released only when no Document still references its address' and 'discarding a lease leaves no dangling Document' coordinate several repositories, so they belong in use cases rather than in commands. A port (a trait the core defines and the store implements) keeps rentbook-core free of SQL. The unit of work, which groups repository calls into one commit, needs a documents accessor so commands can run these use cases in the same transaction as discard_lease. The store placeholder for documents() and the catch-all error arms in src-tauri/src/error.rs are build shims only; the SQLite and commands phases replace them.

**Changes**
- Add a DocumentId u64 newtype to shared/ids.rs using the existing raw_conversions! macro, like LeaseId and TenantId.
- Add `pub mod documents;` to rentbook-core lib.rs, with documents/mod.rs exposing a `domain` module and an `application` module.
- Add enum EntityKind { Property, Unit, Lease, Tenant } with fixed text names ('property', 'unit', 'lease', 'tenant'), as_text() and a parse that refuses unknown text with DocumentsError::UnknownEntityKind. A future Vendor or Expense kind is one new variant.
- Add struct DocumentLink { kind: EntityKind, entity_id: u64 }.
- Add BlobAddress: a newtype over a String that accepts exactly 64 lowercase hex characters and nothing else (no '/', '.', or uppercase), so a path built from it can never escape the blobs/ folder. Give it as_str() and parse().
- Add enum ViewableKind { Png, Jpeg, Gif, Webp, Pdf } with sniff(bytes: &[u8]) -> Option<ViewableKind> comparing magic bytes, and mime() returning the fixed display type (image/png ... application/pdf).
- Add pub const MAX_DOCUMENT_BYTES: u64 = 25 * 1024 * 1024 and a Document::attach(id, blob_address, size, mime, original_name, added_at: time::Date, viewable_kind, link) constructor that refuses size > MAX_DOCUMENT_BYTES (DocumentsError::TooLarge) and an empty original name. Add a restore(DocumentParts) for loading from storage, following Tenant::restore(TenantParts).
- Add Document methods links(), remove_links_to(kind, entity_id) and has_links(). Callers use these to find Documents left with no link.
- Add DocumentsError (thiserror) in errors.rs with id-free messages: TooLarge, EmptyName, UnknownEntityKind, InvalidBlobAddress.
- Unit tests: inv_d3_document_over_25_mib_is_refused (exactly 25 MiB accepted, one byte more refused), Blob address validation (63/65 chars, uppercase, '../' refused), and sniff for each of the five kinds plus a plain-text file returning None. Fixtures use invented bytes only.
- In ports.rs, add trait DocumentRepository: next_id(), get(DocumentId), save(&Document), delete(DocumentId), list_for(EntityKind, u64) -> Vec<Document> (used both by the list use case and by the lease-discard clean-up) and address_in_use(&BlobAddress) -> bool. Add DocumentRepositoryError { NotFound, AlreadyExists, Storage }, matching the other contexts' RepositoryError.
- Add a LinkedEntityLookup that answers exists(kind, id) over the existing PropertyRepository::get, PropertyRepository::property_with_unit (as UnitLookup does), LeaseRepository::get and TenantRepository::get, with one match arm per EntityKind.
- In use_cases.rs, add attach_document(docs, lookup, blob_address, size, mime, original_name, viewable_kind, link, today) -> DocumentId. It refuses an unknown or missing entity with AppError UnknownLinkedEntity and an oversize file with DocumentsError::TooLarge, before saving.
- Add list_documents(docs, kind, id) -> Vec<Document>.
- Add delete_document(docs, id) -> Option<BlobAddress>. It deletes the record and its links and returns the address only if address_in_use is now false.
- Add remove_lease_documents(docs, lease_id) -> Vec<BlobAddress>. It drops every Lease link for that id, deletes Documents left with no links, and returns the addresses that are no longer referenced.
- Add a documents() accessor to the UnitOfWorkTransaction trait, returning the DocumentRepository plus what the lookup needs, following the rent_posting() accessor pattern. Implement it in the in-memory Transaction with a new Stage<DocumentId, Document> that is applied on commit.
- Add AppError variants Documents(DocumentsError), DocumentNotFound and UnknownLinkedEntity, plus From<DocumentRepositoryError>. In src-tauri/src/error.rs, map them to the existing redacted CommandError::domain catch-all so the exhaustive match compiles. The commands phase gives them their own ErrorKinds.
- Tests on the in-memory unit of work: inv_d2_link_requires_existing_entity_of_known_kind; inv_d4_blob_released_only_when_unreferenced (two Documents share one address, delete one -> None, delete the other -> Some); inv_d5_discarded_lease_leaves_no_dangling_document (a Document linked only to the lease is removed, and a lease with a reused id sees no old Documents).
- Implement documents() on SqliteTransaction in crates/rentbook-store/src/unit_of_work.rs with a placeholder that refuses with DocumentRepositoryError::Storage, so the workspace builds until the SQLite phase replaces it.

**Files / areas**
- `crates/rentbook-core/src/lib.rs`
- `crates/rentbook-core/src/shared/ids.rs`
- `crates/rentbook-core/src/documents/mod.rs`
- `crates/rentbook-core/src/documents/domain/mod.rs`
- `crates/rentbook-core/src/documents/domain/document.rs`
- `crates/rentbook-core/src/documents/domain/errors.rs`
- `crates/rentbook-core/src/documents/application/mod.rs`
- `crates/rentbook-core/src/documents/application/ports.rs`
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-core/src/application/error.rs`
- `src-tauri/src/error.rs`
- `crates/rentbook-store/src/unit_of_work.rs` (SqliteTransaction implements UnitOfWorkTransaction (line 78))

**How to verify**
- **Documents code keeps rentbook-core free of outer layers** — `git diff crates/rentbook-core/Cargo.toml` shows no new line under [dependencies]. The section still holds only `thiserror = "2"` and `time = { version = "0.3", default-features = false }`.
- **A Blob address can never name a path outside blobs/** — `cargo test -p rentbook-core blob_address` runs tests that refuse: 63 characters, 65 characters, 64 characters with one uppercase 'A', a 64-character string that starts with '../', and a 64-character string with a '/' in it. The same tests accept a 64-character lowercase hex string.
- **Viewable sniffing and the 25 MiB cap are exact at their edges** — `cargo test -p rentbook-core inv_d3` passes. Its test builds Documents at exactly 26_214_400 bytes (accepted) and 26_214_401 bytes (TooLarge).
- **Attach, delete and lease clean-up keep links and blobs consistent** — `cargo test -p rentbook-core inv_d` lists and passes inv_d2_*, inv_d3_*, inv_d4_* and inv_d5_* tests.
- **New core errors reach the webview without ids or a new ErrorKind** — `grep -n "AppError::Document\|AppError::UnknownLinkedEntity" src-tauri/src/error.rs` shows arms that call `Self::domain("…")` with a literal string, like the existing `AppError::LeaseNotFound(_) => Self::domain("that lease is not on record")`.

**Done when** — The rentbook-core Documents module (crates/rentbook-core/src/documents, domain plus application) enforces the Document rules and runs attach, list, delete and lease-discard clean-up through UnitOfWorkTransaction::documents(); its inv_d2 to inv_d5, address and sniff tests pass under cargo test -p rentbook-core. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g8: no new dependency in rentbook-core/Cargo.toml (still only thiserror and time); #![forbid(unsafe_code)] untouched; sniffing and hex checks are hand-written byte comparisons.
- g11: the 25 MB cap invariant is tested as inv_d3_*; INV-D1 stays reserved for guarantee claims; fixtures are invented.
- g6: cargo clippy -D warnings and cargo fmt --check pass.
- g8: rentbook-core stays SQL-free and keeps only thiserror and time.
- g7: remove_lease_documents only reacts to an explicit discard; nothing ends or changes leases automatically.
- g11: inv_d2, inv_d4 and inv_d5 test names; invented fixtures.
- g10: new AppError variants fall into the existing redacted Domain catch-all in src-tauri/src/error.rs; no ErrorKind is added yet.
- g6: the workspace builds with the new match arms.
- g1: no command added; count untouched.
- g2: no ErrorKind added, so contract.ts is unchanged.
- g15: no Tauri plugin and no CSP change.

<details><summary>Reference — full rubric</summary>

#### Documents code keeps rentbook-core free of outer layers (`core-stays-pure`, minScore 7)

The new documents module is plain Rust. The domain half does not import the application half or crate::application. No file under crates/rentbook-core/src/documents reaches for SQL, the file system, Tauri, serde or a new crate.

Pass:
- `git diff crates/rentbook-core/Cargo.toml` shows no new line under [dependencies]. The section still holds only `thiserror = "2"` and `time = { version = "0.3", default-features = false }`.
- `grep -rnE "rusqlite|std::fs|std::path|tauri|serde|hex::" crates/rentbook-core/src/documents` prints nothing.
- `grep -rnE "use (crate|super)::.*application" crates/rentbook-core/src/documents/domain` prints nothing: domain types do not depend on ports, use cases or AppError.
- BlobAddress and ViewableKind::sniff are hand-written byte or char comparisons. A hex or MIME-sniffing crate is not used.

Fails when:
- BlobAddress::parse calls `hex::decode`, and `hex` is added to rentbook-core/Cargo.toml.
- document.rs imports `crate::application::AppError` so that Document::attach can return AppError::UnknownLinkedEntity. That is a domain-to-application dependency.
- ViewableKind::sniff takes a `&Path` and reads the file header itself, instead of taking `&[u8]`.

#### A Blob address can never name a path outside blobs/ (`blob-address-confinement`, minScore 7)

BlobAddress can only be built through parse, and parse accepts exactly 64 characters from [0-9a-f]. Every other string is refused with DocumentsError::InvalidBlobAddress.

Pass:
- `cargo test -p rentbook-core blob_address` runs tests that refuse: 63 characters, 65 characters, 64 characters with one uppercase 'A', a 64-character string that starts with '../', and a 64-character string with a '/' in it. The same tests accept a 64-character lowercase hex string.
- `grep -n "struct BlobAddress" -A2 crates/rentbook-core/src/documents/domain/document.rs` shows a private field. There is no `pub` tuple field, no `From<String>` impl and no `new_unchecked`.
- restore(DocumentParts) takes a BlobAddress value, not a raw String, so loading from storage goes through the same parse.

Fails when:
- parse checks `s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())`. That accepts uppercase, so one file can have two different addresses, and the uppercase case is never tested.
- parse checks only the length, so a 64-character '../../…' string passes.
- `pub struct BlobAddress(pub String)` lets the store build an unchecked address from a database row.

#### Viewable sniffing and the 25 MiB cap are exact at their edges (`sniff-and-cap-edges`, minScore 7)

ViewableKind::sniff recognises PNG, JPEG, GIF (87a and 89a), WEBP (RIFF....WEBP) and PDF (%PDF) by their leading bytes. It returns None for anything else, including inputs shorter than a signature, and never panics. Document::attach accepts exactly 25 * 1024 * 1024 bytes and refuses one byte more with DocumentsError::TooLarge.

Pass:
- `cargo test -p rentbook-core inv_d3` passes. Its test builds Documents at exactly 26_214_400 bytes (accepted) and 26_214_401 bytes (TooLarge).
- Sniff tests cover each of the five kinds plus a plain-text input (None), an empty slice (None) and a 3-byte slice (None, no panic).
- A RIFF header whose bytes 8..12 are not 'WEBP' (for example 'WAVE') sniffs as None.
- `ViewableKind::Pdf.mime()` returns "application/pdf", and each image kind returns its image/* type.

Fails when:
- WEBP is matched on the 'RIFF' prefix alone, so a WAV or AVI file is marked viewable and later rendered as a broken <img>.
- sniff does `&bytes[..8] == PNG_SIG`, which panics on a 3-byte file.
- MAX_DOCUMENT_BYTES is 25_000_000, so a 25 MiB scan is refused while the UI and spec promise 25 MB.

#### Attach, delete and lease clean-up keep links and blobs consistent (`use-case-invariants`, minScore 8)

attach_document refuses a link to a missing entity of any kind before anything is staged. delete_document returns the Blob address only when no other Document still uses it. remove_lease_documents removes only Documents left with no link at all, and the in-memory unit of work stages Documents until commit.

Pass:
- `cargo test -p rentbook-core inv_d` lists and passes inv_d2_*, inv_d3_*, inv_d4_* and inv_d5_* tests.
- inv_d2 covers all four EntityKinds. In particular, a Unit link is checked through PropertyRepository::property_with_unit, not by looking up the unit id as a property id. After a refused attach, list_documents for that entity is empty.
- inv_d4: two Documents share one address. Deleting the first returns None and deleting the second returns Some(address).
- inv_d5: a Document linked to both the discarded lease and a tenant survives with only its tenant link. A Document linked only to the lease is removed, and its address is returned. A new lease that reuses the discarded id lists no Documents.
- A run whose handler fails after attach_document leaves no Document in the in-memory unit of work, so the documents Stage is applied only on commit.

Fails when:
- delete_document calls address_in_use before deleting the record, so it always sees the address as in use and never releases a blob.
- remove_lease_documents deletes every Document that had a link to the lease, including ones still linked to a tenant.
- LinkedEntityLookup::exists for Unit calls PropertyRepository::get(PropertyId::from_raw(id)), so a unit link is accepted whenever a property happens to have that number.
- The in-memory Transaction writes Documents straight into the committed map, so a failed run still leaves one behind.

#### New core errors reach the webview without ids or a new ErrorKind (`redacted-error-mapping`, minScore 7)

The new AppError variants (Documents, DocumentNotFound, UnknownLinkedEntity) are matched in src-tauri/src/error.rs with fixed, user-written text through the existing CommandError::domain catch-all. Core text that may carry Debug ids is never passed through, and no ErrorKind is added in this phase.

Pass:
- `grep -n "AppError::Document\|AppError::UnknownLinkedEntity" src-tauri/src/error.rs` shows arms that call `Self::domain("…")` with a literal string, like the existing `AppError::LeaseNotFound(_) => Self::domain("that lease is not on record")`.
- No new arm calls `error.to_string()` or `format!`.
- `git diff --stat ui/src/ipc/contract.ts` is empty, and the `pub enum ErrorKind` block in src-tauri/src/error.rs is unchanged.
- DocumentsError `#[error(...)]` messages contain no `{0:?}` or `{…}` placeholder.

Fails when:
- `AppError::DocumentNotFound(id) => Self::domain(error.to_string())` sends 'document DocumentId(7) was not found' to the UI.
- A DocumentTooLarge ErrorKind is added here ahead of the commands phase, so contract.ts drifts and the contract test fails.

Healer hint: The most likely failure is inv_d5 or inv_d4 logic deleting or releasing too much: check that delete_document re-asks address_in_use after deleting the record, and that remove_lease_documents only drops Documents whose has_links() is now false.

</details>

### Phase 2 — Add encrypted blob store to the vault

Technical ID: `add-vault-blob-store` · Security/Vault · infrastructure · medium

**Goal** — Let an unlocked vault turn a Document's plaintext bytes into one encrypted Blob in <profile>/blobs/<Blob address>, read it back and decrypt it in memory, and remove it, without exposing any key.

**Why** — The user requires every archived file to be encrypted at rest and stored under its content address, so identical files are stored once. All key material already lives in rentbook-vault: MasterKey::blobs_key() gives a BlobsKey. Keeping derivation, HMAC (a keyed hash), AEAD (authenticated encryption, which detects any change to the ciphertext) and file IO there means no other crate ever sees key bytes. Two separate subkeys are derived from BlobsKey with HKDF (a standard key-derivation function), because one key must never serve as both the HMAC key and the encryption key.

**Changes**
- Add hmac = "=0.12.1" to rentbook-vault/Cargo.toml. It is already in Cargo.lock through hkdf, so pin that exact version.
- In keys.rs, add BlobsKey methods that HKDF-SHA256-expand two distinct fixed labels ('blob-aead' and 'blob-hmac') into two new secret_key! types (BlobAeadKey, BlobHmacKey). Both are zeroized on drop, have a redacted Debug and are never stored or returned outside the crate.
- In the new blob_store.rs: address = lowercase hex of HMAC-SHA256(BlobHmacKey, plaintext), returned as rentbook_core::documents::domain::BlobAddress. Seal = [version byte 1][24-byte random nonce from OsRng][XChaCha20-Poly1305 ciphertext+tag] with AAD = version byte || address bytes, following snapshot.rs seal_body.
- Add a Blobs<'a> handle (profile dir + borrowed master key) with put(plaintext) -> BlobAddress, read(&BlobAddress) -> plaintext bytes and remove(&BlobAddress). put creates blobs/ lazily, skips the write when blobs/<address> already exists (dedupe), and writes ciphertext only through the existing replace_file_atomically (temp file, fsync, rename). read maps a missing file to VaultError::BlobMissing and a failed decryption to VaultError::BlobTampered. remove treats an already-missing file as success.
- Add UnlockedVault::store_parts(&mut self) -> (&mut Connection, Blobs<'_>). This is a split borrow: one method hands out the database connection for the unit of work and the blob handle at the same time. Subkeys are derived per call from self.master. After lock() nothing is reachable because master is dropped.
- Add VaultError variants BlobMissing, BlobTampered and InvalidBlobAddress. In src-tauri/src/error.rs, map BlobTampered and InvalidBlobAddress to the existing ErrorKind::DamagedVault and BlobMissing to ErrorKind::Storage, so the exhaustive From<VaultError> still compiles. The commands phase gives BlobMissing its own kind.
- Tests: inv_s18_blob_subkeys_match_known_answers_and_differ (known-answer values plus aead != hmac != blobs key); inv_s19_same_bytes_twice_store_one_blob; inv_s20_tampered_swapped_or_wrong_key_blob_is_rejected (flip a byte, copy blob A's file over address B, open with another master key -> BlobTampered); inv_s21_no_plaintext_on_disk (after put, scan every file under the profile dir for the plaintext and a known original file name; also assert no leftover temp files).

**Files / areas**
- `crates/rentbook-vault/Cargo.toml`
- `crates/rentbook-vault/src/keys.rs`
- `crates/rentbook-vault/src/blob_store.rs`
- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/src/error.rs`
- `crates/rentbook-vault/src/lib.rs`
- `src-tauri/src/error.rs`

**How to verify**
- **HMAC and AEAD use separate subkeys that never leave the crate** — `cargo test -p rentbook-vault inv_s18` passes and asserts fixed known-answer bytes for both subkeys from a fixed BlobsKey, plus aead != hmac != blobs key.
- **Each sealed blob is bound to its own address and fails closed** — `cargo test -p rentbook-vault inv_s20` passes with three cases: one flipped ciphertext byte, blob A's file copied onto address B, and a blob opened with another vault's master key. Each returns Err(VaultError::BlobTampered).
- **Plaintext never touches disk and writes are atomic** — `cargo test -p rentbook-vault inv_s21` passes. After put, it scans every file under the profile directory for the plaintext bytes and for the original file name, finds neither, and finds no leftover temp file in blobs/.
- **Blobs is a typed, lock-scoped handle and its errors map to existing kinds** — `grep -n "pub fn read\|pub fn remove" crates/rentbook-vault/src/blob_store.rs` shows `&BlobAddress` parameters.

**Done when** — crates/rentbook-vault/src/blob_store.rs provides the Blobs handle, reached through UnlockedVault::store_parts. Its put, read and remove pass the inv_s18 to inv_s21 tests under cargo test -p rentbook-vault. Every check under *How to verify* passes its bar.

**Depends on** — Add Document rules and use cases to core

**Guards**
- g9: hmac pinned with '=0.12.1'.
- g8: #![forbid(unsafe_code)] kept; no SQL added in rentbook-vault beyond what it already owns.
- g11: new security invariants use the next free ids inv_s18 to inv_s21 with invented fixtures.
- g6: the src-tauri From<VaultError> match gets arms for the new variants so cargo build --workspace stays green.
- g1: no command added here, so the registration triad and count are untouched.
- g2: no ErrorKind added, so contract.ts is untouched.
- g10: new VaultError variants map to existing ErrorKinds with id-free messages; no ErrorKind appended yet.
- g15: no Tauri plugin and no CSP change.

<details><summary>Reference — full rubric</summary>

#### HMAC and AEAD use separate subkeys that never leave the crate (`subkey-separation`, minScore 7)

BlobAeadKey and BlobHmacKey are derived from BlobsKey (not from MasterKey) by HKDF-SHA256 with the distinct labels 'blob-aead' and 'blob-hmac'. Both are secret_key! types, so they are zeroized and have a redacted Debug, and neither is reachable outside rentbook-vault.

Pass:
- `cargo test -p rentbook-vault inv_s18` passes and asserts fixed known-answer bytes for both subkeys from a fixed BlobsKey, plus aead != hmac != blobs key.
- `grep -n "BlobAeadKey\|BlobHmacKey" crates/rentbook-vault/src/lib.rs` prints nothing (no re-export), and neither type has a `pub fn as_bytes` outside `pub(crate)`.
- `grep -n "hmac" crates/rentbook-vault/Cargo.toml` shows `hmac = "=0.12.1"`, the version Cargo.lock already resolves.
- The subkeys are built from `MasterKey::blobs_key()`, the existing BlobsKey derivation, and not from MasterKey bytes directly.

Fails when:
- The HMAC is keyed with the raw BlobsKey bytes and the AEAD also uses BlobsKey, so one key serves two primitives.
- inv_s18 only asserts aead != hmac, so a label typo that changes every future address goes undetected.
- BlobHmacKey derives Debug, which prints its bytes in a panic message.

#### Each sealed blob is bound to its own address and fails closed (`sealed-blob-binds-address`, minScore 8)

A Blob file is [version 1][24-byte nonce from OsRng][XChaCha20-Poly1305 ciphertext+tag], with AAD = version byte || address bytes. Reading a blob that was changed, copied over another address, or sealed under a different master key returns VaultError::BlobTampered, never plaintext and never a panic.

Pass:
- `cargo test -p rentbook-vault inv_s20` passes with three cases: one flipped ciphertext byte, blob A's file copied onto address B, and a blob opened with another vault's master key. Each returns Err(VaultError::BlobTampered).
- Two put calls with different contents produce different 24-byte nonces. A test reads the files' bytes 1..25 and compares them.
- A file shorter than 1 + 24 + 16 bytes, or with a first byte other than 1, reads as BlobTampered, not a slice panic.
- The nonce comes from OsRng.fill_bytes, as in snapshot.rs seal_body.

Fails when:
- The AAD holds only the version byte, so swapping two blob files decrypts the wrong document without error.
- The nonce is derived from the address so that dedupe stays deterministic. The same nonce is then reused if a file is resealed.
- A decryption failure is mapped to VaultError::Io, so a tampered file shows up as a storage glitch.

#### Plaintext never touches disk and writes are atomic (`no-plaintext-atomic-writes`, minScore 7)

put writes only ciphertext, through replace_file_atomically, to <profile>/blobs/<address>. It skips the write when that file already exists. read decrypts in memory only. remove succeeds when the file is already gone.

Pass:
- `cargo test -p rentbook-vault inv_s21` passes. After put, it scans every file under the profile directory for the plaintext bytes and for the original file name, finds neither, and finds no leftover temp file in blobs/.
- `cargo test -p rentbook-vault inv_s19` passes: putting the same bytes twice returns one address and leaves exactly one file in blobs/.
- `grep -nE "fs::write|File::create" crates/rentbook-vault/src/blob_store.rs` prints nothing. Writes go through `replace_file_atomically`.
- Calling remove twice on one address returns Ok both times. Reading a missing address returns VaultError::BlobMissing.

Fails when:
- put calls `std::fs::write(dir.join(addr), sealed)`, so a crash mid-write leaves a truncated blob that later reads as tampered.
- The dedupe check rewrites an existing blob with a new nonce, which is harmless but contradicts inv_s19's one-write rule and leaves temp files on failure.
- read writes the decrypted bytes to a temp file to hand to the viewer.

#### Blobs is a typed, lock-scoped handle and its errors map to existing kinds (`borrowed-handle-and-errors`, minScore 7)

Blobs takes only &BlobAddress (never &str) for read and remove, and builds paths only from BlobAddress::as_str under blobs/. UnlockedVault::store_parts lends the connection and the Blobs handle together, with no key held past lock(). BlobTampered and InvalidBlobAddress map to ErrorKind::DamagedVault and BlobMissing maps to ErrorKind::Storage, whose message names no path.

Pass:
- `grep -n "pub fn read\|pub fn remove" crates/rentbook-vault/src/blob_store.rs` shows `&BlobAddress` parameters.
- `grep -n "fn store_parts" crates/rentbook-vault/src/vault.rs` returns `(&mut Connection, Blobs<'_>)`. Blobs borrows the master key and keeps no derived key in a field that outlives the call.
- In src-tauri/src/error.rs, the From<VaultError> match lists BlobTampered and InvalidBlobAddress in the arm ending `=> ErrorKind::DamagedVault`, and BlobMissing with `VaultError::Io(_) | VaultError::Sqlite(_) => ErrorKind::Storage`. The Storage arm still returns the fixed text "the vault files could not be read or written".
- No new VaultError variant carries a PathBuf or a String holding a path.

Fails when:
- `Blobs::read(&self, address: &str)` joins the string onto blobs/, so the core's address check is bypassed.
- Blobs clones the MasterKey into an owned field, so a copy of the key survives UnlockedVault::lock().
- `BlobMissing(PathBuf)` is mapped to DamagedVault, whose message is error.to_string(), so the profile path leaks to the webview.

Healer hint: The likeliest miss is inv_s20's swap case passing for the wrong reason, or failing because the AAD omits the address: put the address bytes into the AAD, and assert the exact BlobTampered variant rather than is_err().

</details>

### Phase 3 — Add SQLite document repository and migration 0008

Technical ID: `add-sqlite-document-repository` · Documents · infrastructure · medium

**Goal** — Persist Documents and Document links in the vault database through migration 0008 and a SqliteDocumentRepository, reachable from the SQLite unit of work.

**Why** — Only rentbook-store may touch SQL (guard g8), and new columns arrive only through numbered migrations (guard g13). Entity kind is stored as fixed text with no foreign key, like the billing tables, so adding Vendor later needs no table rebuild. Existing profiles built with migrations 0002 to 0007 must still unlock, migrate and export.

**Changes**
- Add 0008_documents.sql: documents_document(id INTEGER PRIMARY KEY, blob_address TEXT NOT NULL CHECK(length(blob_address)=64), size INTEGER NOT NULL, mime TEXT NOT NULL, original_name TEXT NOT NULL, added_at TEXT NOT NULL, viewable_kind TEXT NULL) and documents_link(document_id INTEGER NOT NULL, entity_kind TEXT NOT NULL, entity_id INTEGER NOT NULL), with no foreign key to entity tables and no CHECK on entity_kind. Add indexes on documents_link(entity_kind, entity_id), documents_link(document_id) and documents_document(blob_address).
- Register it in migrations/mod.rs: MIGRATIONS becomes [Migration; 7] with version 8 via include_str!.
- Add SqliteDocumentRepository implementing the DocumentRepository port. It writes the document row and its link rows inside one savepoint, deletes links before the document, maps EntityKind and ViewableKind by fixed text match, stores added_at as 'YYYY-MM-DD' and Blob address as text, and never opens its own transaction.
- Implement UnitOfWorkTransaction::documents() on SqliteTransaction.
- Tests: a repository round trip (save, list_for, delete), address_in_use with two Documents sharing one address, the unit-of-work contract (rollback leaves no document rows), and documents_migration.rs: a vault built at 0007 unlocks, migrates to 0008, and still passes the export/import round trip with document rows present.

**Files / areas**
- `crates/rentbook-store/src/migrations/0008_documents.sql`
- `crates/rentbook-store/src/migrations/mod.rs`
- `crates/rentbook-store/src/document_repository.rs`
- `crates/rentbook-store/src/unit_of_work.rs`
- `crates/rentbook-store/src/lib.rs`
- `crates/rentbook-store/tests/document_repository.rs`
- `crates/rentbook-store/tests/documents_migration.rs`

**How to verify**
- **Migration 0008 is additive and leaves Entity kind open** — `grep -niE "REFERENCES|FOREIGN KEY" crates/rentbook-store/src/migrations/0008_documents.sql` prints nothing, and `grep -n "entity_kind" …/0008_documents.sql` shows no CHECK.
- **Rows map by fixed text and fail as storage errors, not panics** — `grep -nE "\{:\?\}|Debug" crates/rentbook-store/src/document_repository.rs` shows no Debug formatting used to produce stored text.
- **Save, delete and links stay consistent inside the caller's transaction** — `grep -nE "\.transaction\(|BEGIN|COMMIT" crates/rentbook-store/src/document_repository.rs` prints nothing, and `grep -n "SAVEPOINT" …/document_repository.rs` prints at least one line.
- **An existing 0007 profile upgrades and still exports** — The test builds the old vault with `&migrations()[..6]` (or a named constant equal to 6), the same way held_lease_migration.rs uses `&migrations()[..BEFORE_TRACKING_MIGRATION]`.

**Done when** — crates/rentbook-store/src/document_repository.rs (SqliteDocumentRepository on migration 0008) passes its repository, unit-of-work and 0007-to-0008 migration tests under cargo test --workspace. Every check under *How to verify* passes its bar.

**Depends on** — Add Document rules and use cases to core

**Guards**
- g13: new tables come only via migration 0008; mapping is by fixed text; dates are 'YYYY-MM-DD'; the repository never opens its own transaction.
- g8: SQL stays inside rentbook-store.
- g11: no new invariant id; store tests use invented fixtures.
- g6: workspace build, tests, clippy and fmt pass.

**Rollback** — Before any release, undo by deleting 0008_documents.sql, its MIGRATIONS entry and document_repository.rs. A dev profile already migrated to 0008 would then refuse to open with SchemaTooNew and must be recreated. After a release, undo with a forward migration 0009 that drops documents_link and documents_document instead.

<details><summary>Reference — full rubric</summary>

#### Migration 0008 is additive and leaves Entity kind open (`migration-open-for-new-kinds`, minScore 7)

0008_documents.sql creates documents_document and documents_link with no foreign key to entity tables and no CHECK on entity_kind, keeps CHECK(length(blob_address)=64), and adds the three indexes. It is registered as version 8 after the untouched 0007 entry.

Pass:
- `grep -niE "REFERENCES|FOREIGN KEY" crates/rentbook-store/src/migrations/0008_documents.sql` prints nothing, and `grep -n "entity_kind" …/0008_documents.sql` shows no CHECK.
- `grep -c "CREATE INDEX" crates/rentbook-store/src/migrations/0008_documents.sql` prints 3: (entity_kind, entity_id), document_id, and blob_address.
- migrations/mod.rs changes `static MIGRATIONS: [Migration; 6]` to `[Migration; 7]` and appends `Migration::new(8, include_str!("0008_documents.sql"))` after the existing `Migration::new(7, …)` line.
- `git diff --stat crates/rentbook-store/src/migrations/0002* crates/rentbook-store/src/migrations/0003* crates/rentbook-store/src/migrations/0004* crates/rentbook-store/src/migrations/0005* crates/rentbook-store/src/migrations/0006* crates/rentbook-store/src/migrations/0007*` is empty.

Fails when:
- `entity_kind TEXT NOT NULL CHECK(entity_kind IN ('property','unit','lease','tenant'))`, so adding Vendor needs a table rebuild.
- documents_link.entity_id is declared `REFERENCES leasing_lease(id)`, which fails for property links and blocks lease discard.
- The documents tables are appended to 0007_billing_lease_tracking.sql, so existing profiles never get them.

#### Rows map by fixed text and fail as storage errors, not panics (`fixed-text-row-mapping`, minScore 7)

EntityKind and ViewableKind are written with fixed text and read back with an explicit match. added_at is stored as 'YYYY-MM-DD'. Blob address is read back through BlobAddress::parse. An unknown text or a malformed address in a row surfaces as DocumentRepositoryError::Storage.

Pass:
- `grep -nE "\{:\?\}|Debug" crates/rentbook-store/src/document_repository.rs` shows no Debug formatting used to produce stored text.
- `grep -n "unwrap()\|expect(" crates/rentbook-store/src/document_repository.rs` prints nothing outside #[cfg(test)].
- A store test inserts a documents_link row with entity_kind 'vendor' through raw SQL and asserts that list_for or get returns Err(Storage), not a panic.
- A round-trip test saves a Document with viewable_kind None and one with Some(Pdf). Both read back equal, and added_at reads back as the same time::Date.

Fails when:
- Entity kind is stored with `format!("{:?}", kind).to_lowercase()`. Renaming a variant then silently changes stored text.
- A NULL viewable_kind is read with `.unwrap_or(ViewableKind::Pdf)`.
- `BlobAddress::parse(&s).unwrap()` panics the session on one corrupt row.

#### Save, delete and links stay consistent inside the caller's transaction (`savepoint-writes-no-own-tx`, minScore 8)

save writes the document row and replaces its link rows inside one SAVEPOINT, the pattern ledger_repository.rs uses. delete removes link rows before the document. The repository never opens or commits its own transaction, so a dropped unit of work leaves no document rows.

Pass:
- `grep -nE "\.transaction\(|BEGIN|COMMIT" crates/rentbook-store/src/document_repository.rs` prints nothing, and `grep -n "SAVEPOINT" …/document_repository.rs` prints at least one line.
- A test saves a Document with two links, calls remove_links_to for one, saves again, and asserts that list_for returns that Document with exactly one link, with no duplicate or stale row in documents_link.
- A test runs SqliteUnitOfWork::run that attaches a Document and then returns Err. Afterwards `SELECT COUNT(*) FROM documents_document` and `… FROM documents_link` both return 0.
- address_in_use returns true while two Documents share an address, still true after deleting one, and false after deleting both.

Fails when:
- save does `INSERT INTO documents_link` without first deleting the Document's old links, so a re-save after remove_links_to keeps the removed link.
- delete removes the document row first. With foreign keys on, the dangling links fail; with them off, the links stay as orphans.
- The repository calls `conn.transaction()`, which fails inside the unit of work's open transaction.

#### An existing 0007 profile upgrades and still exports (`upgrade-from-0007`, minScore 7)

documents_migration.rs builds a vault at migration 0007 with existing records. It unlocks it with the full migration list and proves the 0008 tables are added without touching existing rows, and that export/import round-trips document rows.

Pass:
- The test builds the old vault with `&migrations()[..6]` (or a named constant equal to 6), the same way held_lease_migration.rs uses `&migrations()[..BEFORE_TRACKING_MIGRATION]`.
- It seeds at least one property or lease before upgrading and asserts it is still readable after the upgrade.
- After the upgrade, `SELECT version FROM schema_migrations WHERE version = 8` returns one row.
- It saves a Document, exports, imports into a fresh profile, and lists the same Document (id, address, name, links) from the imported vault.
- `cargo test --workspace --test documents_migration` passes.

Fails when:
- The test builds a vault on the full migration list, so it never runs 0008 against an existing 0007 database.
- The test asserts only that the documents_document table exists, without checking that earlier rows survive or that export carries document rows.

Healer hint: Most likely the re-save leaves stale or duplicate link rows, or the migration test never starts at 0007: delete-then-insert the links inside the savepoint, and build the old vault from migrations()[..6].

</details>

### Phase 4 — Add attach, list, view and delete document commands

Technical ID: `add-document-commands` · Documents · interface · medium

**Goal** — Expose Documents to the UI through four Tauri commands (attach_document, list_documents, view_document, delete_document) that move file bytes as raw IPC bodies. discard_lease also removes the discarded lease's Documents.

**Why** — This is where the vault's Blob store and the store's unit of work meet. Blob writes must happen before the database commit, because an orphan encrypted blob is harmless. Blob deletes must happen after the commit and be best-effort, so a failed file removal never corrupts the database. Sending 25 MB as a JSON number array would be far too slow, so bytes travel as Tauri raw IPC: a tauri::ipc::Request body on the way in and a tauri::ipc::Response on the way out. The command registration triple, the asserted command count and the UI contract mirror must all move together (guards g1, g2).

**Changes**
- In session.rs, add Session::with_store_and_blobs(work: FnOnce(&mut SqliteUnitOfWork<'_>, Blobs<'_>, Date)). It lends both halves from UnlockedVault::store_parts under the same Mutex and returns Locked or WrongState exactly like with_store.
- Add commands/documents.rs following the existing shape: an async #[tauri::command] wrapper that only parses input and calls a testable *_in(session, ...) function via spawn_blocking.
- attach_document(session, request: tauri::ipc::Request<'_>) copies the InvokeBody::Raw bytes out (a JSON body is a Validation refusal). It reads the entityKind, entityId, fileName (percent-decoded by a small hand decoder), mime and byteLength headers, refuses with a Validation error when the body length differs from byteLength (a truncated transfer is never stored), and refuses bytes over MAX_DOCUMENT_BYTES before encrypting. It checks the linked entity exists (LinkedEntityLookup) before touching blobs/, then sniffs ViewableKind, calls blobs.put, then runs attach_document in the unit of work and commits.
- list_documents(kind, entityId) returns a DTO list: id, originalName, size, addedAt, and viewableMime (null when the Document is not viewable). The UI uses viewableMime because a raw Response carries no headers.
- view_document(documentId) -> tauri::ipc::Response returns decrypted bytes only when viewable_kind is set. Otherwise it refuses with DocumentNotViewable. A missing blob file maps to DocumentFileMissing ('file not available in this profile'), never a panic.
- delete_document(documentId) runs delete_document, commits, then best-effort calls blobs.remove(address) only when an address was returned.
- In leases.rs discard_lease_in, switch to with_store_and_blobs. Call remove_lease_documents beside the existing tracking removal in the same unit of work, and after commit best-effort remove each returned blob.
- Append ErrorKinds DocumentTooLarge, DocumentNotViewable, DocumentFileMissing, UnknownLinkedEntity and DocumentNotFound to error.rs with id-free messages. Point the AppError and VaultError::BlobMissing arms at them.
- Register all four commands in build.rs COMMANDS, the generate_handler! call in lib.rs and capabilities/default.json (allow-attach-document, etc.). Commit the four tauri-build-generated permission .toml files. Change the asserted count in tests/commands.rs from 32 to 36.
- In ui/src/ipc/contract.ts, add the four commands, their DTO and result types (view_document resolves to ArrayBuffer) and the new ERROR_KINDS in error.rs order. Add an AttachDocumentHeaders type. In contract.test.ts, extend rustArgKeys() to skip params whose type starts with Request< so attach_document's COMMAND_ARG_KEYS entry is [].
- Tests in documents_commands.rs: a body shorter or longer than its byteLength header is refused and nothing is stored; attach then list then view round trip; same bytes attached twice leave one file in blobs/ (inv_s19 end to end); inv_d3 over-25-MB refusal; inv_d2 unknown entity refusal; a non-viewable text file attaches and deletes but view refuses; inv_d4 shared-address delete keeps the file until the last Document goes; inv_d5 discard_lease removes the lease's Documents and blob; a deleted blob file gives DocumentFileMissing on view.
- Tests also cover: an attach to an unknown entity id leaves no file in blobs/.

**Files / areas**
- `src-tauri/src/commands/documents.rs`
- `src-tauri/src/commands/mod.rs`
- `src-tauri/src/commands/leases.rs`
- `src-tauri/src/session.rs`
- `src-tauri/src/error.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/permissions/autogenerated/`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/ipc/contract.test.ts`

**How to verify**
- **attach_document stores only complete, in-cap, well-labelled uploads** — `cargo test -p rentbook-app --test documents_commands` passes tests where a body one byte shorter and one byte longer than byteLength are refused with Validation. After each refusal, `<profile>/blobs` holds no file and list_documents is empty.
- **Blob writes precede the commit; blob removals follow it and never fail the command** — In src-tauri/src/commands/documents.rs and leases.rs, every `blobs.remove(` call sits after the `store.run(...)` / `on_leases(...)` call that commits, not inside the closure passed to it.
- **Document refusals have their own kinds and id-free text** — `grep -n "pub enum ErrorKind" -A70 src-tauri/src/error.rs` shows the five new variants directly after `NoOpenCharge,`.
- **The list DTO and view response match what the UI reads** — The DTO struct in src-tauri/src/commands/documents.rs carries `#[serde(rename_all = "camelCase")]`, as the arrears DTOs do.
- **Commands delegate rules to core and storage to the unit of work** — `grep -nE "rusqlite|execute\(|query_row" src-tauri/src/commands/documents.rs` prints nothing.

**Done when** — src-tauri/src/commands/documents.rs provides attach_document, list_documents, view_document and delete_document, registered as commands 33 to 36. src-tauri/tests/documents_commands.rs passes under cargo test --workspace. Every check under *How to verify* passes its bar.

**Depends on** — Add encrypted blob store to the vault, Add SQLite document repository and migration 0008, Add Document rules and use cases to core

**Guards**
- g1: build.rs, generate_handler!, capabilities/default.json and the generated .toml files change together, and tests/commands.rs asserts 36.
- g2: contract.ts gains the four commands and the new ERROR_KINDS in error.rs order; contract.test.ts skips Request< params so the raw-body command has no JSON arg keys.
- g10: the new refusal ErrorKinds are appended with id-free messages and mirrored in contract.ts.
- g15: no Tauri plugin is added; file bytes arrive from the webview over IPC, not via dialog or fs plugins.
- g7: the discard cascade runs only inside the explicit discard_lease command.
- g8: #![forbid(unsafe_code)] kept; no SQL in src-tauri (repositories only through the unit of work).
- g11: end-to-end tests reuse the inv_d2 to inv_d5 and inv_s19 ids; invented fixtures.
- g3: contract.ts gains types only; the UI computes nothing and never sees keys.
- g4: no UI markup or styles change in this phase.
- g5: npm run typecheck, npm test and npm run build pass after the contract.ts change.

<details><summary>Reference — full rubric</summary>

#### attach_document stores only complete, in-cap, well-labelled uploads (`raw-body-integrity`, minScore 8)

attach_document accepts only an InvokeBody::Raw body whose length equals the byteLength header. It refuses a JSON body, a length mismatch, a missing or unknown entityKind, a non-numeric entityId, an entity id that does not exist and bytes over MAX_DOCUMENT_BYTES before calling blobs.put. In every refused case nothing appears in blobs/ or documents_document. fileName is percent-decoded without panicking on bad input.

Pass:
- `cargo test -p rentbook-app --test documents_commands` passes tests where a body one byte shorter and one byte longer than byteLength are refused with Validation. After each refusal, `<profile>/blobs` holds no file and list_documents is empty.
- An over-cap body is refused with DocumentTooLarge and blobs/ stays empty, so the check runs before put.
- A fileName header of `lease%20scan%C3%A9.pdf` is stored as originalName "lease scané.pdf". A malformed `%E` or `%ZZ` is refused with Validation, not a panic.
- An entityKind header of "vendor" is refused, and no blob is written.

Fails when:
- The byteLength header is parsed but never compared with the body length, so a truncated transfer is stored as a valid document.
- The cap is checked after blobs.put, leaving a 25 MB orphan blob on every refused upload.
- The hand percent-decoder indexes `bytes[i+1..i+3]` and panics when a name ends in '%'.

#### Blob writes precede the commit; blob removals follow it and never fail the command (`blob-commit-ordering`, minScore 8)

blobs.put runs before the unit of work commits. blobs.remove runs only after a successful commit, only for addresses the use case returned, and its error is ignored. discard_lease_in goes through with_store_and_blobs, calls remove_lease_documents in the same run as the existing tracking removal, and removes the returned blobs after commit.

Pass:
- In src-tauri/src/commands/documents.rs and leases.rs, every `blobs.remove(` call sits after the `store.run(...)` / `on_leases(...)` call that commits, not inside the closure passed to it.
- `grep -n "remove_lease_documents" src-tauri/src/commands/leases.rs` shows it in discard_lease_in's closure, next to the existing `tx.rent_posting().2.remove(lease_id)?;`.
- A documents_commands test (inv_d5) attaches a document to a draft lease, discards the lease, and asserts list_documents for that lease is empty and its blob file is gone.
- A test (inv_d4) attaches the same bytes to two entities, deletes one Document, and asserts the blob file still exists. After deleting the other, the file is gone.
- with_store_and_blobs returns the same Locked and WrongState errors as with_store, including the Recovered-state text "set a new password before opening your records".

Fails when:
- delete_document removes the blob inside the unit-of-work closure. If commit then fails, the record survives and its file is gone.
- `blobs.remove(&addr)?` propagates an IO error, so deleting a document whose file was already missing reports failure after the row was deleted.
- discard_lease_in removes lease Documents in a second, separate with_store call, so a crash between the two leaves dangling Documents.

#### Document refusals have their own kinds and id-free text (`refusal-kinds-and-file-missing`, minScore 7)

DocumentTooLarge, DocumentNotViewable, DocumentFileMissing, UnknownLinkedEntity and DocumentNotFound are appended to ErrorKind after the current last variant, NoOpenCharge, in that order. The AppError arms and VaultError::BlobMissing point to them with fixed, id-free text. view_document on a deleted blob file returns DocumentFileMissing with 'file not available in this profile'.

Pass:
- `grep -n "pub enum ErrorKind" -A70 src-tauri/src/error.rs` shows the five new variants directly after `NoOpenCharge,`.
- `grep -n "VaultError::BlobMissing" src-tauri/src/error.rs` maps to ErrorKind::DocumentFileMissing, no longer to the generic Storage text "the vault files could not be read or written".
- A documents_commands test deletes the blob file from disk, calls view_document, and gets kind DocumentFileMissing with message "file not available in this profile".
- A test attaches a plain-text file, calls view_document, and gets DocumentNotViewable. The same Document still deletes cleanly.
- No new message string contains a digit, a '/' or a `{` placeholder.

Fails when:
- BlobMissing is still mapped to ErrorKind::Storage, so a missing file shows 'the vault files could not be read or written'.
- The new kinds are inserted next to Storage instead of appended, which reorders ERROR_KINDS for every existing screen.
- view_document on a non-viewable document returns its bytes anyway, because the check uses the mime header the UI sent.

#### The list DTO and view response match what the UI reads (`dto-wire-shape`, minScore 7)

list_documents returns camelCase objects {id, originalName, size, addedAt ('YYYY-MM-DD'), viewableMime}, where viewableMime is JSON null (not "") for non-viewable Documents. view_document returns raw bytes as tauri::ipc::Response. contract.ts types these the same way, with view_document resolving to ArrayBuffer.

Pass:
- The DTO struct in src-tauri/src/commands/documents.rs carries `#[serde(rename_all = "camelCase")]`, as the arrears DTOs do.
- A documents_commands test serializes a list result with serde_json and asserts the exact key set ["addedAt","id","originalName","size","viewableMime"], `viewableMime: null` for a text file and "application/pdf" for a PDF.
- `grep -n "view_document" ui/src/ipc/contract.ts` shows a result type of ArrayBuffer, and `attach_document` maps to `[]` in COMMAND_ARG_KEYS.
- view_document's return type is `Result<tauri::ipc::Response, CommandError>`, not `Vec<u8>`, so bytes are not sent as a JSON number array.

Fails when:
- The DTO lacks rename_all, so the UI reads `doc.viewableMime` as undefined and never shows View. Typecheck passes because contract.ts is hand-written.
- viewableMime is serialized as an empty string for non-viewable files, so `!== null` shows View on a .txt.
- view_document returns Vec<u8>, which JSON-encodes 25 MB as a number array and freezes the webview.

#### Commands delegate rules to core and storage to the unit of work (`thin-interface-layer`, minScore 7)

The documents commands parse input, call core use cases and vault blobs, and map errors. They do not re-implement the cap, sniffing, link checks or SQL.

Pass:
- `grep -nE "rusqlite|execute\(|query_row" src-tauri/src/commands/documents.rs` prints nothing.
- `grep -rnE "26214400|25 \* 1024|25_000_000" src-tauri/src` prints nothing. The cap check uses rentbook_core's MAX_DOCUMENT_BYTES.
- Viewability comes from `ViewableKind::sniff` on the received bytes. The `mime` header is stored as given and never decides viewability.
- Each `#[tauri::command]` wrapper only parses input and calls a `*_in(session, …)` function via spawn_blocking, like the existing commands.

Fails when:
- attach_document trusts the mime header ('application/pdf') to set viewable_kind, so a renamed HTML file is opened in the PDF iframe.
- The command checks `bytes.len() > 25_000_000` itself, which disagrees with the core's 25 MiB.

Healer hint: The usual break is ordering: a blob removed inside the unit-of-work closure, or a size or length check after blobs.put. Move every remove after the commit and every refusal before put, then re-run documents_commands.

</details>

### Phase 5 — Add Documents panel with in-app viewer

Technical ID: `add-documents-panel` · Documents · interface · medium

**Goal** — Build one shared Documents panel that lists an entity's Documents (name, size, date), attaches a file through <input type=file>, opens images and PDFs in an in-app Document viewer backed by revocable in-memory blob: URLs, and deletes after a confirmation. The CSP is widened just enough for the viewer.

**Why** — All four entity pages need the same behaviour, so one self-loading panel, modelled on LedgerPanel, keeps them identical. The existing call() wrapper can only send JSON, so a separate callRaw entry point sends raw bytes with headers. The viewer shows a blob: URL, which the current Content Security Policy (CSP, the browser rule list for what a page may load) blocks. The user explicitly asked for a narrow CSP change: add blob: to img-src and frame-src only, keep default-src 'self', and pin the exact string with a new test.

**Changes**
- In invoke.ts, add a RawCall type and callRaw(command, bytes: Uint8Array, headers) that passes the bytes as the invoke body with { headers }, using the same toCommandError mapping as call.
- Add DocumentsPanel({ call, callRaw, entityKind, entityId, onRefusal }). It loads list_documents on mount and shows rows with name, a display-only byte size (KB/MB formatting like money.ts) and addedAt. Attach reads the chosen file into an ArrayBuffer and sends it via callRaw('attach_document', ...) with entityKind, entityId, an encodeURIComponent'd fileName and mime and byteLength headers, then reloads. Refusals (DocumentTooLarge, UnknownLinkedEntity, DocumentFileMissing) show their Rust message. The 25 MB check stays in Rust only (g3).
- Delete asks for confirmation inside the panel, then calls delete_document and reloads.
- Add DocumentViewer: a View button appears only when viewableMime is non-null, otherwise the row shows 'not viewable'. It calls view_document, builds new Blob([buf], { type: viewableMime }) and URL.createObjectURL, and renders <img> for images or <iframe> for PDFs (one element type, so only frame-src needs blob:). It revokes the URL on close and in its useEffect cleanup; unmount on lock covers revocation.
- Add styles/components/documents.css (wider viewer slide-over class, list rows) imported from styles/index.css; no inline style= props or <style> tags.
- In tauri.conf.json, change csp to "default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' blob:; frame-src blob:" and add the same img-src and frame-src directives to devCsp. default-src stays 'self'; script-src and style-src are untouched.
- Add src-tauri/tests/csp.rs. It reads tauri.conf.json and asserts the exact csp and devCsp strings, so any further widening fails the test.
- Vitest in DocumentsPanel.test.tsx (call/callRaw mocked; URL.createObjectURL and revokeObjectURL stubbed for jsdom): lists rows; attach sends bytes and headers via callRaw; oversize refusal message shown; not-viewable row has no View; view opens the image and revokes on close and on unmount; delete requires confirmation, then calls delete_document.
- Hand check, not graded: the user attaches and opens a PDF and a ~25 MB file in the running app. If WKWebView will not render a PDF from a blob: URL, PDFs become attach-only by a Rust change, never a UI rule: ViewableKind::Pdf stops counting as viewable, so list_documents returns viewableMime null and view_document refuses with DocumentNotViewable. Record it as a phase amendment; the UI keeps keying only on viewableMime.

**Files / areas**
- `ui/src/ipc/invoke.ts`
- `ui/src/screens/DocumentsPanel.tsx`
- `ui/src/screens/DocumentViewer.tsx`
- `ui/src/screens/DocumentsPanel.test.tsx`
- `ui/src/styles/components/documents.css`
- `ui/src/styles/index.css`
- `src-tauri/tauri.conf.json`
- `src-tauri/tests/csp.rs`

**How to verify**
- **The CSP gains blob: only for img-src and frame-src, pinned by a test** — `jq -r .app.security.csp src-tauri/tauri.conf.json` prints exactly `default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' blob:; frame-src blob:`.
- **Every blob: URL the viewer creates is revoked** — DocumentsPanel.test.tsx stubs URL.createObjectURL to return a known URL and asserts URL.revokeObjectURL is called with that same URL after clicking close.
- **callRaw sends the file as a raw body with exact headers** — `grep -n "callRaw" -A8 ui/src/ipc/invoke.ts` shows `invoke(command, bytes, { headers })`. Bytes are not wrapped in an object or converted with Array.from.
- **The panel only displays what Rust decides** — `grep -rnE "26214400|25 \* 1024|MAX_DOCUMENT|file\.size >" ui/src` prints nothing.
- **Delete happens only after an in-panel confirmation** — DocumentsPanel.test.tsx clicks Delete and asserts the mocked call has not received 'delete_document'. It then confirms, asserts `delete_document` with that documentId, and asserts a second list_documents call.

**Done when** — ui/src/screens/DocumentsPanel.tsx lists, attaches, views (through DocumentViewer) and deletes Documents. Its Vitest suite passes, with the CSP widening pinned by src-tauri/tests/csp.rs. Every check under *How to verify* passes its bar.

**Depends on** — Add attach, list, view and delete document commands

**Guards**
- g15: user-requested narrow CSP change: blob: added only to img-src and frame-src; default-src stays 'self'; pinned by src-tauri/tests/csp.rs; no Tauri plugin (file picking is a plain <input type=file>).
- g4: styles go in ui/src/styles/components/documents.css imported from styles/index.css; no inline style= or <style> tags; no remote URLs.
- g3: the UI only formats bytes for display; the size cap, viewability and sniffing are decided in Rust; no keys touched.
- g5: npm run typecheck, npm test and npm run build pass with invoke mocked.
- g2: callRaw uses only command names and types already in contract.ts.
- g1: no command added; csp.rs is a new test file only.
- g8: the new Rust test file has no unsafe code.
- g11: csp.rs pins configuration, not a domain invariant, so it carries no INV id; Vitest fixtures are invented.

<details><summary>Reference — full rubric</summary>

#### The CSP gains blob: only for img-src and frame-src, pinned by a test (`csp-exact-widening`, minScore 8)

tauri.conf.json csp becomes exactly "default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' blob:; frame-src blob:". devCsp keeps its current connect-src (including the localhost:5173 entries) and adds the same img-src and frame-src. src-tauri/tests/csp.rs asserts both whole strings with equality.

Pass:
- `jq -r .app.security.csp src-tauri/tauri.conf.json` prints exactly `default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' blob:; frame-src blob:`.
- devCsp still contains `connect-src ipc: http://ipc.localhost http://localhost:5173 ws://localhost:5173`, ends with `img-src 'self' blob:; frame-src blob:`, and has no blob: in default-src.
- `grep -n "assert_eq" src-tauri/tests/csp.rs` shows whole-string equality on both csp and devCsp, not `contains("blob:")`.
- `grep -cE "script-src|style-src|data:" src-tauri/tauri.conf.json` prints 0.

Fails when:
- `default-src 'self' blob:` is used instead, which also lets scripts load from blob:.
- devCsp is replaced with the production string, which drops the Vite dev server origins and breaks `npm run tauri dev`.
- csp.rs checks `csp.contains("frame-src blob:")`, so a later `script-src *` still passes.

#### Every blob: URL the viewer creates is revoked (`object-url-lifecycle`, minScore 8)

DocumentViewer builds a Blob typed with viewableMime and creates exactly one object URL per open document. It revokes that URL on close, when switching to another document, and in its useEffect cleanup on unmount.

Pass:
- DocumentsPanel.test.tsx stubs URL.createObjectURL to return a known URL and asserts URL.revokeObjectURL is called with that same URL after clicking close.
- A separate test unmounts the panel while the viewer is open and asserts revokeObjectURL is called with the URL.
- The Blob passed to createObjectURL has `type` equal to the row's viewableMime. The test inspects the stub's argument.
- Images render as `<img src="blob:…">` and PDFs as `<iframe src="blob:…">`. No `<object>` or `<embed>` is used.

Fails when:
- URL.revokeObjectURL is called only in the close button handler, so locking the vault while a scan is open leaks the decrypted bytes for the session.
- `new Blob([buf])` without a type makes the PDF iframe offer a download instead of rendering.
- Opening a second document creates a new URL without revoking the first.

#### callRaw sends the file as a raw body with exact headers (`raw-attach-wiring`, minScore 7)

callRaw passes a Uint8Array as the invoke body with { headers }, and rejects through the same toCommandError mapping as call. DocumentsPanel sends entityKind, entityId, an encodeURIComponent-encoded fileName, mime, and byteLength equal to the sent bytes' byteLength.

Pass:
- `grep -n "callRaw" -A8 ui/src/ipc/invoke.ts` shows `invoke(command, bytes, { headers })`. Bytes are not wrapped in an object or converted with Array.from.
- callRaw's catch uses the existing toCommandError, so a non-CommandError rejection becomes `{ kind: "Internal", message: "the request could not be completed" }`.
- DocumentsPanel.test.tsx asserts that the mocked callRaw received a Uint8Array whose length equals headers.byteLength. It also asserts that a file named `contrat été.pdf` arrives as fileName `contrat%20%C3%A9t%C3%A9.pdf`.
- After a successful attach, list_documents is called again.

Fails when:
- callRaw does `invoke(command, { bytes: Array.from(bytes) })`, which sends a JSON body that Rust refuses as Validation.
- fileName is sent raw, so a non-ASCII name breaks the HTTP header and the upload fails only in the real app.
- byteLength is taken from `file.size` before reading, so it is not compared with the bytes actually sent.

#### The panel only displays what Rust decides (`ui-decides-nothing`, minScore 7)

The panel enforces no size cap and does no sniffing. It shows View only when the row's viewableMime is non-null, and otherwise shows 'not viewable'. Refusal messages come from the CommandError text. Styling lives in documents.css, imported from styles/index.css, with no inline styles.

Pass:
- `grep -rnE "26214400|25 \* 1024|MAX_DOCUMENT|file\.size >" ui/src` prints nothing.
- `grep -nE "\.pdf|endsWith\(|file\.type" ui/src/screens/DocumentsPanel.tsx ui/src/screens/DocumentViewer.tsx` shows no use in deciding whether View is shown.
- DocumentsPanel.test.tsx renders a row with viewableMime null and asserts there is no View button and the text 'not viewable'. A DocumentTooLarge rejection's message text is shown.
- `grep -nE "style=|<style" ui/src/screens/DocumentsPanel.tsx ui/src/screens/DocumentViewer.tsx` prints nothing, and `grep -n "documents.css" ui/src/styles/index.css` prints one @import.

Fails when:
- The panel checks `file.size > 25 * 1024 * 1024` and shows its own wording, so the UI and Rust can disagree.
- View is shown when `doc.originalName.endsWith('.pdf')`, so a non-viewable file with a .pdf name calls view_document and gets refused.
- The viewer width is set with `style={{ width: '80vw' }}`, which violates the strict-CSP rule.

#### Delete happens only after an in-panel confirmation (`confirmed-delete`, minScore 7)

Clicking Delete shows a confirmation inside the panel. delete_document is called only after it is confirmed. Cancelling leaves the row and makes no call, and a confirmed delete reloads the list.

Pass:
- DocumentsPanel.test.tsx clicks Delete and asserts the mocked call has not received 'delete_document'. It then confirms, asserts `delete_document` with that documentId, and asserts a second list_documents call.
- A cancel test asserts no delete_document call and that the row is still present.
- `grep -n "window.confirm\|confirm(" ui/src/screens/DocumentsPanel.tsx` shows no browser confirm dialog.

Fails when:
- `if (window.confirm('Delete?'))` is used. It is unstyled, blocks the webview, and in jsdom returns undefined, so the test passes only by mocking window.
- The confirmation is shown, but delete_document is fired on the first click and the confirmation only hides the row.

Healer hint: Most likely the viewer leaks blob: URLs on unmount, or csp.rs checks with contains: put revokeObjectURL in the useEffect cleanup keyed on the URL, and assert_eq the full csp and devCsp strings.

</details>

### Phase 6 — Add Documents buttons to four entity pages

Technical ID: `add-documents-page-buttons` · Documents · interface · medium

**Goal** — Let the landlord open the Documents panel from each property card, each unit row, each lease row and each tenant row. callRaw is threaded from App through ShellScreen to the pages with the same Locked handling as call.

**Why** — The panel is only useful once a landlord can reach it from the records it documents, and the user asked for all four pages this horizon. Each page already owns its own slide-over state (a Panel union), so each page adds one documents variant and one button; no central controller is needed. callRaw must go through App's guard so a locked vault sends the user to the unlock screen, as call does.

**Changes**
- In App.tsx, wrap callRaw in a guardedCallRaw with the same Locked-to-unlock handling as guardedCall, and pass it to ShellScreen. ShellScreen passes callRaw to PropertiesScreen, TenantsScreen and LeasesScreen as a prop next to call.
- PropertiesScreen: add { kind: 'documents', entityKind: 'property' | 'unit', entityId } to the Panel union. Add a 'Documents' button on each property card and on each UnitRow. Render <DocumentsPanel> inside the existing SlideOver.
- TenantsScreen: add a documents Panel variant and a 'Documents' button on TenantRow.
- LeasesScreen: add a documents Panel variant and a 'Documents' button on LeaseRow, beside the existing ledger button.
- Update existing test mocks of ./ipc/invoke (App.test, ShellScreen.test) to also provide callRaw.
- Vitest per page: clicking Documents on a property, unit, tenant and lease opens the panel and calls list_documents with the matching entityKind and id.
- Pass callRaw through LedgerPanel.test.tsx, LeaseLifecyclePanels.test.tsx, RecordPaymentForm.test.tsx and TrackingStartPanels.test.tsx, which render LeasesScreen and drop it today.
- Place the lease Documents button outside the Draft-discard and status conditionals, so Draft leases have it too.

**Files / areas**
- `ui/src/App.tsx`
- `ui/src/screens/ShellScreen.tsx`
- `ui/src/screens/PropertiesScreen.tsx`
- `ui/src/screens/TenantsScreen.tsx`
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/PropertiesScreen.test.tsx`
- `ui/src/screens/TenantsScreen.test.tsx`
- `ui/src/screens/LeasesScreen.test.tsx`
- `ui/src/App.test.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/screens/LedgerPanel.test.tsx` (Renders `<LeasesScreen call={…} />` (line 52))
- `ui/src/screens/LeaseLifecyclePanels.test.tsx` (Renders and rerenders `<LeasesScreen call={…} />` (lines 13-14) without callRaw)
- `ui/src/screens/RecordPaymentForm.test.tsx` (Renders `<LeasesScreen call={…} />` (line 23) without callRaw)
- `ui/src/screens/TrackingStartPanels.test.tsx` (Renders and rerenders `<LeasesScreen call={…} />` (lines 12-13) without callRaw)

**How to verify**
- **Every property, unit, tenant and lease row opens its own Documents** — PropertiesScreen.test.tsx clicks Documents on a property card and on a unit row, and asserts list_documents was called with the property's id and kind 'property', then with the unit's id and kind 'unit'. Use ids that differ.
- **callRaw goes through App's Locked guard** — `grep -n "guardedCallRaw" ui/src/App.tsx` shows a useCallback whose catch has the same `if (errorKind(failure) === "Locked")` / `setView({ name: "unlock" })` branch as guardedCall.
- **Documents buttons reuse existing styles and name their entity** — `grep -n "Documents for" ui/src/screens/PropertiesScreen.tsx ui/src/screens/TenantsScreen.tsx ui/src/screens/LeasesScreen.tsx` shows one aria-label per button, such as `Documents for lease ${lease.id}`, matching the existing `Ledger for lease ${lease.id}` pattern.

**Done when** — The Properties, Units, Leases and Tenants pages each open the shared Documents panel for the clicked entity, shown by the per-page Vitest entry-point tests passing under npm test. Every check under *How to verify* passes its bar.

**Depends on** — Add Documents panel with in-app viewer

**Guards**
- g4: buttons reuse existing button classes; no inline style= props.
- g3: pages pass ids and kinds only; nothing is computed in the UI.
- g5: npm run typecheck, npm test and npm run build pass with invoke and callRaw mocked.
- g15: no Tauri plugin; nothing beyond the panel's CSP change.

<details><summary>Reference — full rubric</summary>

#### Every property, unit, tenant and lease row opens its own Documents (`every-entity-reachable`, minScore 8)

Each property card, each UnitRow, each TenantRow and each LeaseRow has a Documents button, Draft leases included. The button opens DocumentsPanel with that entity's kind ('property', 'unit', 'tenant', 'lease') and its own id.

Pass:
- PropertiesScreen.test.tsx clicks Documents on a property card and on a unit row, and asserts list_documents was called with the property's id and kind 'property', then with the unit's id and kind 'unit'. Use ids that differ.
- TenantsScreen.test.tsx and LeasesScreen.test.tsx assert list_documents with kind 'tenant' and kind 'lease' and the clicked row's id.
- LeasesScreen.test.tsx renders a Draft lease and finds its Documents button. The button sits outside the `canRecordPayment` / RENT_CHANGEABLE conditionals and is not hidden by the Draft-only discard branch except while the typed discard confirmation is showing.
- The entityKind passed to DocumentsPanel is a literal of the contract's entity-kind union, not a string built at runtime.

Fails when:
- The unit row's button passes the property id, so a unit's Documents list shows the property's files.
- The lease button is placed inside the same conditional as an action that Draft leases lack, so Draft leases, the only ones discard_lease can clean up, have no Documents button.
- TenantsScreen opens the panel with entityKind 'tenants' (plural), which Rust refuses as an unknown kind.

#### callRaw goes through App's Locked guard (`locked-guard-for-raw`, minScore 7)

App.tsx wraps callRaw in guardedCallRaw, which on a Locked failure switches to the unlock view and rethrows, the way guardedCall does today. Only that guarded function reaches ShellScreen and the pages; no screen imports the raw callRaw value.

Pass:
- `grep -n "guardedCallRaw" ui/src/App.tsx` shows a useCallback whose catch has the same `if (errorKind(failure) === "Locked")` / `setView({ name: "unlock" })` branch as guardedCall.
- `grep -rn "import.*callRaw" ui/src/screens` shows type-only imports (RawCall), with no value import of callRaw.
- App.test.tsx mocks ./ipc/invoke with both `call` and `callRaw`. It has a test where callRaw rejects with kind 'Locked' and the unlock screen appears.
- ShellScreen passes the received callRaw prop to PropertiesScreen, TenantsScreen and LeasesScreen. ShellScreen.test.tsx renders it with a callRaw mock.

Fails when:
- ShellScreen imports `callRaw` from ../ipc/invoke directly, so an attach after auto-lock shows a raw 'the vault is locked' refusal instead of the unlock screen.
- guardedCallRaw swallows the Locked error instead of rethrowing, so the panel shows nothing and stays busy.

#### Documents buttons reuse existing styles and name their entity (`consistent-accessible-buttons`, minScore 7)

Each Documents button reuses the row's existing button classes, like the ghost buttons next to Ledger and Edit, and carries an aria-label that names the entity and its id or label. Each button can then be found on its own in tests and by screen readers.

Pass:
- `grep -n "Documents for" ui/src/screens/PropertiesScreen.tsx ui/src/screens/TenantsScreen.tsx ui/src/screens/LeasesScreen.tsx` shows one aria-label per button, such as `Documents for lease ${lease.id}`, matching the existing `Ledger for lease ${lease.id}` pattern.
- The new buttons use an existing className from the same row (`btn-small ghost` on lease rows, `btn-ghost` on unit rows), and `git diff --stat ui/src/styles` shows no change made for these buttons.
- `grep -n "style=" ui/src/screens/PropertiesScreen.tsx ui/src/screens/TenantsScreen.tsx ui/src/screens/LeasesScreen.tsx` prints nothing.
- The per-page tests find the button with getByRole('button', { name: /Documents for … / }), not getAllByText('Documents')[0].

Fails when:
- Every button is labelled just 'Documents', so tests click `getAllByText('Documents')[0]` and never prove the second row opens its own entity.
- A new `.btn-documents` class with a custom colour is added to buttons.css for one button.

Healer hint: The likeliest failure is a Documents button missing on Draft leases or a unit button wired to the property id: put the lease button outside the status conditionals, pass unit.id with kind 'unit', and assert the exact list_documents args in each page test.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Tauri raw-bytes IPC (request side) | present — tauri =2.13.0 pinned. tauri ipc/mod.rs: enum InvokeBody { Json, Raw(Vec<u8>) } (line 59); struct Request<'a> with body() and headers() (148-162); Request implements CommandArg, borrows the message (not 'static). JS invoke(cmd, args?: Record\|number[]\|ArrayBuffer\|Uint8Array, options?: {headers}). | `~/.cargo/registry/src/*/tauri-2.13.0/src/ipc/mod.rs` | attach_document(session: State<'_, Arc<Session>>, request: tauri::ipc::Request<'_>): copy bytes out of InvokeBody::Raw (else Validation refusal) before spawn_blocking; entityKind, entityId, fileName, mime travel as headers; header values are ASCII so the UI encodeURIComponent()s the file name and Rust percent-decodes it (percent-encoding 2.3.2 in Cargo.lock transitively — add a direct '=' pin per g9, or a small hand decoder). |
| needs: Tauri raw-bytes IPC (response side) | present — struct Response, Response::new(impl Into<InvokeResponseBody>) (198-213); bytes are not JSON-serialized and JS invoke resolves to an ArrayBuffer. | `~/.cargo/registry/src/*/tauri-2.13.0/src/ipc/mod.rs` | view_document(documentId) returns Result<tauri::ipc::Response, CommandError>; contract.ts result ArrayBuffer; UI builds new Blob([buf], {type}). The viewable kind/mime must come from the list DTO since a raw Response carries no headers back. |
| conflict: ui invoke wrapper cannot send raw bodies | ui/src/ipc/invoke.ts (32 lines): call(command, ...args) does invoke(command, args[0]); Call type allows only [CommandArgs<C>], no options/headers. Screens get call injected (ShellScreen passes it to every page); App.tsx guardedCall wraps it to go to unlock on Locked. Tests mock ./ipc/invoke as { call: vi.fn() }. | `ui/src/ipc/invoke.ts` | Add a separate raw entry point (callRaw(command, bytes, headers) / RawCall type) with the same Locked guarding in App.tsx and the same toCommandError mapping; pass it down ShellScreen -> pages -> DocumentsPanel as an injected prop so Vitest can mock it; existing mocks of ./ipc/invoke must also provide it or not import it. |
| guard g2: contract.test.ts arg parsing vs a raw-body command | rustArgKeys() drops only params whose type starts with State<; a `request: tauri::ipc::Request<'_>` param would appear as arg key `request`. COMMAND_ARG_KEYS keys must equal generate_handler! names; ERROR_KINDS equals ErrorKind order. | `ui/src/ipc/contract.test.ts` | Pick one: extend the filter to skip Request< types and set attach_document: [] (headers typed separately in contract.ts), or list ["request"]. Add every new command to Commands/COMMAND_ARG_KEYS and append new ErrorKinds in error.rs order. |
| guard g1: command registration triple + count | src-tauri/tests/commands.rs:621-673 parses build.rs COMMANDS, lib.rs generate_handler!, capabilities/default.json and asserts declared.len() == 32 (line 671). tauri-build writes src-tauri/permissions/autogenerated/<cmd>.toml, committed (32 files). | `src-tauri/tests/commands.rs` | attach_document, list_documents, view_document, delete_document: update build.rs, lib.rs, capabilities allow-<kebab> and the count 32 -> 36 in one phase; keep the 4 generated .toml files. |
| needs: command shape convention | present — #[tauri::command] pub async fn x(session: State<'_, Arc<Session>>, args) -> Result<T, CommandError> { spawn_blocking(move \|\| x_in(&session, ..)).await.map_err(join_failed)? }; testable x_in(session: &Session, ..) used by src-tauri/tests/*.rs. | `src-tauri/src/commands/leases.rs` | New src-tauri/src/commands/documents.rs + `pub mod documents;` in commands/mod.rs; attach_document_in(session, entity_kind, entity_id, file_name, mime, bytes) etc.; the command wrapper only parses headers and body. |
| needs: blob subkeys from vault | present (partially) — keys.rs MasterKey::blobs_key() -> BlobsKey (HKDF-SHA256 info "blobs"); MasterKey::expand private; secret_key! gives BlobsKey only pub(crate) as_bytes, ZeroizeOnDrop, redacted Debug. No AEAD/HMAC subkeys yet. Known-answer test inv_s1_subkey_labels_match_known_answers pins the blobs key. | `crates/rentbook-vault/src/keys.rs` | All blob crypto (sub-derivation, HMAC address, AEAD seal/open) lives in rentbook-vault (new blob_store.rs). BlobsKey methods HKDF-expand two distinct fixed labels (e.g. "blob-aead", "blob-hmac") into new secret_key! types; INV-S18 known-answer + distinctness test. App and store crates never see key bytes. |
| needs: UnlockedVault access to profile dir + master for blobs | present but private — UnlockedVault { dir, master, conn, currency, clock, last_activity } (vault.rs:82-89) exposes connection()/connection_mut()/installation_currency()/export_to/change_password; lock() drops conn and master; KEYFILE_NAME/DATABASE_NAME consts (34-35). | `crates/rentbook-vault/src/vault.rs` | Add vault-side blob APIs deriving subkeys per call from self.master (put_blob(plaintext) -> BlobAddress, read_blob(&addr), remove_blob(&addr)) writing to dir/blobs, exposed via a split borrow (e.g. fn store_parts(&mut self) -> (&mut Connection, Blobs<'_>)) because SqliteUnitOfWork mutably borrows connection_mut(). |
| needs: session lender for store + blobs | present only for the store — Session::with_store(FnOnce(&mut SqliteUnitOfWork<'_>, Date)) (session.rs ~196-208) holds the Mutex for the call; Locked/WrongState when not open; lock() replaces state with Locked and calls vault.lock(). | `src-tauri/src/session.rs` | Add a lender (with_store_and_blobs) whose closure gets the UoW and a blob handle via the split borrow. Order: put_blob before the UoW run (orphan ciphertext acceptable), commit, then best-effort remove_blob after commit for deletes and the discard cascade. After lock no blob API is reachable. |
| needs: hmac crate | present transitively — hmac 0.12.1 in Cargo.lock (1417-1423) via hkdf 0.12.4; rentbook-vault/Cargo.toml lists hkdf, sha2, chacha20poly1305 =0.10.1, rand_core =0.6.4 but not hmac. | `crates/rentbook-vault/Cargo.toml` | Add hmac = "=0.12.1" (g9); no hex crate needed (format!("{b:02x}") already used). |
| needs: AEAD helper pattern | present — keys.rs wrap_master_key / snapshot.rs seal_body: XChaCha20Poly1305::new(key).encrypt(XNonce, Payload { msg, aad }); 24-byte nonce from OsRng; stored nonce\|\|ciphertext+tag; decrypt failure -> typed VaultError (e.g. SnapshotTampered). | `crates/rentbook-vault/src/snapshot.rs` | Blob format [nonce 24][ciphertext+tag], AAD = address bytes (+ version byte). New VaultError variants (BlobTampered, BlobMissing, InvalidBlobAddress), mapped in src-tauri error.rs (From<VaultError> is exhaustive). |
| needs: atomic write helper | present — pub(crate) replace_file_atomically(path, bytes, before_rename) keyfile.rs:195-217: temp .<name>.tmp-<hex> with create_new+sync_all, rename, fsync dir; reused by export. | `crates/rentbook-vault/src/keyfile.rs` | Reuse for blobs/<address> (ciphertext only); create blobs/ lazily; skip write if the address file exists (dedupe); validate address as exactly 64 lowercase hex before any path join. |
| conflict: snapshot rejects listed blobs | snapshot.rs decode (~85-97) returns MalformedSnapshot when blob_count != 0; export_to writes blob_addresses empty; BLOB_ADDRESS_LEN = 32 raw bytes; test inv_s12_listed_blob_is_rejected. | `crates/rentbook-vault/src/snapshot.rs` | Leave unchanged (blobs out of export). Record the must-do for the backup horizon. Store addresses so they convert losslessly to 32 bytes. |
| needs: core ids / module conventions | present — shared/ids.rs newtype u64 ids with raw_conversions!; each context has application (ports.rs Repository + RepositoryError NotFound/AlreadyExists/Storage, use_cases.rs) and domain (errors.rs thiserror); next_id() = highest committed or staged + 1. Model: Tenant (leasing/domain/tenant.rs 289 lines, restore(TenantParts)) + SqliteTenantRepository (143 lines). | `crates/rentbook-core/src/shared/ids.rs` | Add DocumentId and a new documents context: domain Document, DocumentParts, EntityKind, DocumentLink, BlobAddress (validated hex newtype, no crypto), DocumentsError; application DocumentRepository port + attach/delete/list use cases + existence check; AppError variants + From<DocumentRepositoryError>. |
| needs: entity existence checks | present — Property: PropertyRepository::get; Unit: PropertyRepository::property_with_unit (wrapped by UnitLookup in properties/application/unit_lookup.rs); Lease: LeaseRepository::get; Tenant: TenantRepository::get; all reachable from UnitOfWorkTransaction via tx.properties(), tx.parts().0, tx.tenants(). | `crates/rentbook-core/src/properties/application/unit_lookup.rs` | A LinkedEntityLookup port exists(kind, id) implemented over the three repositories, like UnitLookup; Vendor later adds one match arm. |
| needs: unit-of-work accessor for documents | present pattern — UnitOfWorkTransaction (core application/unit_of_work.rs:40-66) supertraits Lease/LeaseLedger/Property/Tenant repos plus accessors parts(), properties(), tenants(), lease_drafting(), rent_posting(); LeaseTrackingRepository reachable only via rent_posting(). Two implementors: core InMemoryUnitOfWork Transaction (Stage maps, apply on commit) and store SqliteTransaction (store/src/unit_of_work.rs:66-115). Contract suite application/contract.rs (1042 lines, feature test-support). | `crates/rentbook-core/src/application/unit_of_work.rs` | Add a documents accessor (repo + lookup) following the tracking pattern, implemented in both Transaction (Stage<DocumentId, Document>) and SqliteTransaction; optionally extend contract.rs for rollback. |
| needs: store migrations layout | present — store migrations/mod.rs static MIGRATIONS: [Migration; 6] = versions 2..7 via include_str!; tables prefixed by context; 0007 billing_lease_tracking (no FK); held_lease_migration.rs pins TRACKING_VERSION=7; mapping helpers in store/src/mapping/mod.rs. | `crates/rentbook-store/src/migrations/mod.rs` | 0008_documents.sql: documents_document(id PK, blob_address TEXT NOT NULL length 64, size, mime, original_name, added_at TEXT) + documents_link(document_id, entity_kind TEXT, entity_id INTEGER), no FK, indexes on (entity_kind, entity_id) and blob_address; array -> [Migration; 7]; an old-vault-migrates-to-0008 test like address_migration.rs. Leave entity_kind unchecked in SQL (adding Vendor needs no table rebuild) and map by fixed text in Rust (g13). |
| guard g13: store row mapping | repositories map with fixed text constants (HELD/PENDING in lease_tracking_repository.rs), dates 'YYYY-MM-DD', never open their own transaction; lease_repository uses savepoints for multi-row writes. | `crates/rentbook-store/src/lease_tracking_repository.rs` | SqliteDocumentRepository writes document + link rows in a savepoint, maps EntityKind by fixed text, and has an address_in_use / count-by-address query for the refcount check. |
| needs: discard_lease cascade point | present — discard_lease_in (src-tauri/src/commands/leases.rs:292-302) in with_store: use_cases::discard_lease(tx.parts().0, lease_id)?; tx.rent_posting().2.remove(lease_id)?. Core discard_lease (leasing/application/use_cases.rs:105-119). Lease ids ARE reused (next_id = highest+1). | `src-tauri/src/commands/leases.rs` | Cascade beside the tracking removal in the same UoW: remove LEASE links for lease_id, delete documents left with no links, return their addresses; after commit best-effort remove unreferenced blobs. Without it documents would re-attach to the next lease reusing the id — INV-D test. |
| needs: addedAt clock | present (date only) — core Clock has only today() -> Date; with_store passes today. | `crates/rentbook-core/src/shared/clock.rs` | addedAt is a date ('YYYY-MM-DD') from with_store's today; no timestamp clock. |
| needs: ErrorKind + AppError mapping | present — error.rs ErrorKind 53 variants ending NoOpenCharge; From<AppError> and From<VaultError> exhaustive, id-free messages; Io/Sqlite redacted to Storage. | `src-tauri/src/error.rs` | Append DocumentTooLarge, DocumentNotViewable, DocumentFileMissing, UnknownLinkedEntity (blob tamper -> existing damaged-vault kind or a new one) in the same order in contract.ts (g10); 25 MB cap checked in Rust before encrypting. |
| guard g8: core dependencies | rentbook-core deps thiserror and time only; lib.rs doc: no app-shell, storage, network or crypto deps; #![forbid(unsafe_code)] everywhere. | `crates/rentbook-core/Cargo.toml` | BlobAddress in core is a validated hex newtype; magic-byte sniffing is plain byte comparison (core or src-tauri); HMAC/AEAD/file IO in rentbook-vault. |
| guard g15/g4: CSP exact string | tauri.conf.json csp = "default-src 'self'; connect-src ipc: http://ipc.localhost"; devCsp adds http://localhost:5173 ws://localhost:5173. No test pins the CSP today. | `src-tauri/tauri.conf.json` | Add only img-src 'self' blob: and frame-src blob: (or object-src blob:) to both strings, plus a Rust test reading tauri.conf.json asserting the exact strings. Whether WKWebView renders a PDF from a blob: URL needs a hand check; fallback images-only. |
| guard g3: UI computes nothing | The UI only displays what Rust returns. | `docs/adr/0001-tauri-rust-core.md` | list_documents returns a viewable flag / sniffed kind per document; the size cap is enforced in Rust; display size formatting is a simple helper like money.ts. |
| needs: UI SlideOver + page panel state | present — SlideOver.tsx (55 lines) {title, onClose, refusal, children}, Escape/scrim close, autofocus first input; .slide-over fixed 440px (styles/components/slide-over.css). Pages own a Panel union: PropertiesScreen addProperty\|editAddress\|addUnit\|editUnit (UnitRow inside property cards with Edit unit); TenantsScreen addTenant\|editTenant (TenantRow Edit); LeasesScreen 7 kinds incl. ledger rendering <LedgerPanel call leaseId currency onRefusal/> in a SlideOver — the model for a self-loading panel. | `ui/src/screens/SlideOver.tsx` | One DocumentsPanel({call, callRaw, entityKind, entityId, onRefusal}) modelled on LedgerPanel; a documents Panel variant + row button on property card, UnitRow, TenantRow, LeaseRow; a wider viewer class in a new stylesheet (styles/components/documents.css imported from styles/index.css); no inline style (g4). |
| needs: UI lock flow for object-URL revocation | present — ShellScreen.lock() -> call("lock") -> onLocked() -> App unlock view; auto-lock via watchForAutoLock and guardedCall Locked handling; pages unmount in every case. | `ui/src/App.tsx` | Revoke object URLs in the viewer's useEffect cleanup and close handler; unmount on lock covers revocation. jsdom lacks URL.createObjectURL/revokeObjectURL, so tests stub them and assert revoke on close and unmount. |
| conflict: spec link shape has a role | Spec 6.5 links are (module, entityId, role)[]; a Guarantee is a Document linked to a lease with role guarantee. The task's links have no role. | `docs/Rentbook — Personal Lease & Rent Manager.md` | Add a nullable role column now, or record the omission so the guarantee slice adds it. |
| conflict: import leaves no blobs / profile_state ignores blobs/ | vault.rs profile_state/ensure_empty_profile check only keyfile and db; write_restored_profile restores only those; a blobs/ folder is neither required nor cleaned. | `crates/rentbook-vault/src/vault.rs` | view maps a missing blob file to DocumentFileMissing (no panic); delete tolerates a missing blob file; a stray blobs/ under another master key fails AEAD with a typed error. |
| guard g11: INV numbering | Highest security id in code INV-S17 (crates/rentbook-store/tests/address_migration.rs); no inv_d* tests; spec reserves INV-D1 for guarantee claims. | `crates/rentbook-store/tests/address_migration.rs` | inv_s18_* onward (subkey separation/KAT, dedupe, tamper/swap/wrong-key, no plaintext on disk) and inv_d2_* onward (link to existing known entity, 25 MB cap, refcounted blob removal, discard cascade); invented fixtures. |
| needs: must-do record location | unknown — no must-do file; MAP.md row 20 is the Backup screen candidate. | `docs/roadmaps/rentbook/MAP.md` | Record the backup must-do as a decisions.md line at plan output (and in this roadmap's deferred list). |
| sizing: line counts of files likely to grow | src-tauri: lib.rs 77, build.rs ~45, error.rs 344, session.rs 507, commands/leases.rs 506, commands/mod.rs 17, tests/commands.rs 1741. vault: vault.rs 890, keys.rs 422, keyfile.rs 421, snapshot.rs 552, error.rs 56. core: application/unit_of_work.rs 579, application/error.rs 172, application/contract.rs 1042, shared/ids.rs 55, lib.rs 8. store: unit_of_work.rs 209, migrations/mod.rs 15, tenant_repository.rs 143. ui: contract.ts 378, invoke.ts 32, contract.test.ts 72, App.tsx 178, ShellScreen.tsx 75, PropertiesScreen.tsx 414 (+test 468), TenantsScreen.tsx 251 (+test 320), LeasesScreen.tsx 590 (+test 510), SlideOver.tsx 55, LedgerPanel.tsx 95. | `` | New logic in new files (vault blob_store.rs, core documents/*, store document_repository.rs + 0008, src-tauri commands/documents.rs + tests/documents_commands.rs, ui DocumentsPanel.tsx/DocumentViewer.tsx + tests); edits to LeasesScreen and tests/commands.rs stay small. |

## Repo guards this plan works under

| Guard | Enforces | Defined in | Phases |
|---|---|---|---|
| g1 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities/default.json (allow-<kebab>); commands.rs asserts declared.len() == 32, so each new command bumps that count. | `src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json` | P1, P2, P4, P5 |
| g2 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals generate_handler! names and pub fn arg names in src-tauri/src/commands/*.rs; ERROR_KINDS equals ErrorKind order; currencies and countries match Rust. | `ui/src/ipc/contract.test.ts` | P1, P2, P4, P5 |
| g3 | UI never computes balances, allocations, dates, rent or touches keys — it displays what Rust returns; no Tauri plugins; capabilities minimal. | `docs/adr/0001-tauri-rust-core.md; decisions.md (h1)` | P4, P5, P6 |
| g4 | Strict CSP: no <style> tags or inline style= props (one accepted exception OverviewScreen.tsx occupancy bar), no remote fonts/icons/URLs. | `src-tauri/tauri.conf.json` | P4, P5, P6 |
| g5 | npm run typecheck, npm test (vitest, invoke mocked) and npm run build pass; no WebDriver. | `ui/package.json; decisions.md (h9)` | P4, P5, P6 |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. | `Cargo.toml workspace; vision.md` | P1, P2, P3 |
| g7 | Leases never end automatically; no expire job (posting on unlock must not end leases). | `docs/adr/0002-leases-never-end-automatically.md` | P1, P4 |
| g8 | #![forbid(unsafe_code)] in every crate; rentbook-core normal deps only thiserror and time; only rentbook-store touches SQL. | `crates/*/src/lib.rs; decisions.md h1/h6` | P1, P2, P3, P4, P5 |
| g9 | External dependencies pinned to exact versions ('='); known gap: crates/rentbook-core/Cargo.toml time = "0.3" unpinned. | `Cargo.toml files; ui/package.json; decisions.md h6` | P2 |
| g10 | New refusal ErrorKinds are appended per screen when first used, with id-free messages; ERROR_KINDS in ui/src/ipc/contract.ts must follow; other AppErrors map to a redacted Domain catch-all. | `decisions.md (h10); src-tauri/src/error.rs` | P1, P2, P4 |
| g11 | Every new invariant gets a unit test named with its INV id (next free: leasing INV-L19, billing INV-B15, security INV-S18; documents would start an INV-D series — spec INV-D1 is guarantee-claim only); fixtures use invented data only. | `decisions.md h1, h14, h16` | P1, P2, P3, P4, P5 |
| g12 | No push unless the user explicitly asks; commits titled 'Horizon NN — <title> (Rentbook)'. | `decisions.md h2` | — |
| g13 | New stored columns come via rentbook-store migrations (0007_billing_lease_tracking.sql exists; next 0008); row mapping by fixed text match, dates 'YYYY-MM-DD', money INTEGER minor + TEXT currency; ledger save is append-only. | `decisions.md h6` | P3 |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | `decisions.md h11-h12` | — |
| g15 | No Tauri plugins (no dialog/fs/opener); file picking/opening cannot use tauri-plugin-dialog/fs/opener; CSP default-src self (no blob:/data: sources) unless explicitly widened. | `src-tauri/tauri.conf.json; src-tauri/Cargo.toml; decisions.md h9` | P1, P2, P4, P5, P6 |

## Out of Scope

- Including blobs in export/import: deferred by the user to the backup-screen horizon, recorded there as a must-do.
- Guarantees (Document.guarantee, INV-D1 claims): a later slice; INV-D1 stays reserved.
- Tags and reminderDate on documents: a later slice per spec 6.5.
- Google Drive sync or upload of blobs: Slice 2.
- Snapshot-retained blob GC and sweeping crash orphans: spec 10 GC is later; orphans are ciphertext.
- Viewing file types other than images and PDFs: attach and delete only this horizon.
- Downloading or 'save as' a decrypted document to disk: would write plaintext outside the vault.
- Vendor or expense entities and pages: only the generic link shape is built.
- Linking one document to several entities, or moving documents between entities: not needed this horizon.
- Renaming or editing document metadata after attach: not requested.
- Delete commands for properties, units or tenants: none exist, so nothing to cascade.
- Tauri plugins for native file pickers: binding no-plugins decision.
- Search, thumbnails or previews in the list: only name, size and date are listed.
- Documents on Overview, Arrears or Ledger screens: scoped to the four entity pages.
- Must-do recorded at plan output (decisions.md), not a phase: Include blobs in export/import (snapshot manifest listing blob addresses, which snapshot.rs currently rejects as MalformedSnapshot): gate 1, deferred by the user to the backup-screen horizon; recorded as a must-do decisions.md line at plan output.
- Garbage-collect orphan ciphertext blobs left by a failed commit, and snapshot-retained blob GC: gate 2, orphans are encrypted and harmless.
- Nullable role column on document links for guarantees: gate 1, confirmed out of scope; the guarantee slice adds it.
- Vendor and Expense entity kinds and their existence checks: gate 3, no vendor or expense entity exists yet.
- Viewing file types beyond images and PDFs: gate 1, attach-and-delete only this horizon.
- Download or 'save as' a decrypted Document: gate 1 and the no-plaintext-on-disk rule.
- Linking one Document to several entities, or moving Documents between entities: gate 2.
- Rename or edit Document metadata after attach: gate 1.
- Tags and reminderDate on Documents: gate 1, later slice.
- Document cascade on property, unit or tenant deletion: gate 1, no delete commands exist.
- Documents panel on Overview, Arrears or Ledger screens, thumbnails or search: gate 1.
- Google Drive sync of blobs: gate 1, Slice 2.
- Extending application/contract.rs with a documents rollback case: gate 2, the store's rollback test covers this horizon.
- A separate phase for the raw-bytes IPC helper alone: gate 4 (ceremony).

## Success Criteria

- Done and correct means all of the following. (1) rentbook-core has a Document aggregate with id, blobAddress, size, mime, originalName, addedAt, and a links list of (entity kind, entity id). EntityKind covers Property, Unit, Lease and Tenant. Core gains no crypto or filesystem dependency (still only thiserror+time). (2) rentbook-vault derives two separate subkeys from BlobsKey with HKDF: a blob AEAD key and a blob HMAC key. Neither is ever stored. The blob address is HMAC-SHA256(hmacKey, plaintext) as lowercase hex. Each blob is sealed with XChaCha20-Poly1305 under a fresh random nonce, with the address bound as AAD. (3) rentbook-store migration 0008 adds the document tables. The blob store writes <profile>/blobs/<address> atomically (temp file, then rename) and names files only by address, never by the original filename. Attaching the same bytes twice stores one blob file. (4) The Tauri app gains attach, list, view and delete document commands. They are registered in build.rs, the generate_handler! call in lib.rs and the capabilities, and the asserted command count moves from 32 to the new exact number. Attach refuses files over 25 MB (25 x 1024 x 1024 bytes) and refuses an unknown or missing entity id, each with its own clear ErrorKind and message. View returns decrypted bytes only for images and PDFs, where the type is decided by Rust sniffing the file's magic bytes. Other types can be attached and deleted, but view refuses them with a clear 'not viewable' message. (5) Delete removes the document record and its links. Its blob file is removed only when no remaining document references that address. A failure to remove the file never corrupts the database. (6) discard_lease leaves no dangling documents: in the same unit of work it removes the discarded lease's document links, plus any document left with no links (and so the blob if nothing else references it). (7) The UI has one shared Documents slide-over panel, opened from Properties, Units, Leases and Tenants. It lists documents (name, size, date), attaches through <input type=file>, shows images/PDFs in an in-app viewer built from in-memory blob: URLs that are revoked on close and on lock, and deletes after a confirmation. Vitest tests cover each page's entry point, the oversize refusal, the not-viewable state and delete. (8) The only CSP change in src-tauri/tauri.conf.json is the narrow, named addition of blob: to the directives the viewer needs (img-src plus frame-src or object-src). default-src stays 'self', and a test or assertion pins the exact CSP string. (9) Nothing unencrypted is written to disk at any point: there are no temp plaintext files and no plaintext filenames in blobs/. (10) New invariants have tests named after their ids: security INV-S18 onward (address = HMAC under a dedicated subkey, so the same file twice gives one blob; blob tamper, swap or wrong-key is rejected with a typed error; no plaintext on disk) and documents INV-D2 onward (a link needs an existing entity of a known kind; 25 MB cap; a blob is removed only when unreferenced; discarding a lease leaves no dangling document). (11) An old vault built with migrations 0002-0007 unlocks, migrates to 0008 and still exports and imports. A document whose blob is absent (for example after an import, since blobs are not exported) shows a clear 'file not available in this profile' refusal, not a panic. (12) The project's normal gates pass: cargo build, cargo test --workspace, cargo clippy -D warnings, cargo fmt --check, and the ui typecheck, Vitest and build. (13) A must-do entry records that the later backup-screen horizon must add blobs to export/import, and that snapshot.rs currently rejects manifests that list blob addresses.
- Add Document rules and use cases to core: The rentbook-core Documents module (crates/rentbook-core/src/documents, domain plus application) enforces the Document rules and runs attach, list, delete and lease-discard clean-up through UnitOfWorkTransaction::documents(); its inv_d2 to inv_d5, address and sniff tests pass under cargo test -p rentbook-core.
- Add encrypted blob store to the vault: crates/rentbook-vault/src/blob_store.rs provides the Blobs handle, reached through UnlockedVault::store_parts. Its put, read and remove pass the inv_s18 to inv_s21 tests under cargo test -p rentbook-vault.
- Add SQLite document repository and migration 0008: crates/rentbook-store/src/document_repository.rs (SqliteDocumentRepository on migration 0008) passes its repository, unit-of-work and 0007-to-0008 migration tests under cargo test --workspace.
- Add attach, list, view and delete document commands: src-tauri/src/commands/documents.rs provides attach_document, list_documents, view_document and delete_document, registered as commands 33 to 36. src-tauri/tests/documents_commands.rs passes under cargo test --workspace.
- Add Documents panel with in-app viewer: ui/src/screens/DocumentsPanel.tsx lists, attaches, views (through DocumentViewer) and deletes Documents. Its Vitest suite and the pinned-CSP test src-tauri/tests/csp.rs pass.
- Add Documents buttons to four entity pages: The Properties, Units, Leases and Tenants pages each open the shared Documents panel for the clicked entity, shown by the per-page Vitest entry-point tests passing under npm test.

## Candid Review

**Verdict: Go.** Biggest worry: no test sends a real 25 MB body through the app's message channel, and the webview library reads the body stream in small pieces, so a cut-short file could be stored silently. Fixed in the plan: attach carries a `byteLength` header and Rust refuses any mismatch; the user's hand check includes a ~25 MB file.

| Size check | Math | Limit | Result |
|---|---|---|---|
| Peak memory per attach | 25 MiB × ~6 copies ≈ 150 MiB | 8–16 GB RAM | ok |
| Peak memory per view | 25 MiB × 5 ≈ 125 MiB + up to ~190 MiB decoded bitmap | 8–16 GB RAM | ok |
| blobs/ on disk | 25 MiB × ~300 docs ≈ 7.5 GB worst, ~600 MB at 2 MB average | free disk | ok |
| Document rows | ~300 B × 300 ≈ 90 KB | SQLite | ok |

## Alignment Preview

Other concerns raised: CSP allowed both frame-src and object-src (now frame-src only, PDFs in an `<iframe>`); core domain and use cases were two thin phases (merged; 7 → 6 phases). The user accepted all three fixes in one round; no redirect.

## Quality Gate

Full path, one iteration. Critic: 11 dimensions, 1 failing (`respects-repo-guards`, major): the PDF fallback put a viewability rule in the UI, breaking g3. Healed directly: the fallback is now a Rust change (ViewableKind::Pdf stops counting as viewable). Minor notes also applied: duplicate goal clause removed, `list_linked_to` merged into `list_for`, attach checks the linked entity before writing a blob. 0 blockers raised, 0 discarded. Accepted debt: panel phase near one-deliverable edge; core phase carries two documented build shims. Store test commands use `cargo test --workspace` (known: `cargo test -p rentbook-store` alone fails). Verdict: pass after heal.

## Cost

Agent calls: 8 of the 9–11 budget (memory brief, analysis, discovery, decomposition, candid review, rubrics, next-horizon brief, critic). The heal was mechanical, no healer call.

## Full analysis

**Domain shape:** business — The objective is a landlord-recognizable capability: a document archive attached to properties, units, leases and tenants, with rules about linking, size, viewing and deleting; encryption, CSP and blob storage serve it.

| Term | Meaning |
|---|---|
| Document | An archived file record (id, blobAddress, size, mime, originalName, addedAt, links) that the landlord attaches, views and deletes. |
| Document link | A generic (entity kind, entity id) pair tying a Document to a property, unit, lease or tenant, and later a vendor or expense. |
| Entity kind | The closed set of linkable record types (Property, Unit, Lease, Tenant this horizon). |
| Blob | The AEAD-encrypted bytes of a Document's file, stored once in the profile's blobs/ folder under its blob address. |
| Blob address | HMAC-SHA256 of the plaintext under the blob HMAC subkey; the blob's filename and dedupe key. |
| Attach | Encrypt a chosen file of at most 25 MB, store its blob, and record a Document linked to one existing entity. |
| Document viewer | The in-app, in-memory view of a decrypted image or PDF from a revocable blob: URL; nothing written to disk. |
| Documents panel | The shared slide-over opened from the Properties, Units, Leases and Tenants pages to list, attach, view and delete an entity's Documents. |

**Assumptions**
- confirmed: viewing is in-app for images and PDFs only, from in-memory blob: URLs; nothing unencrypted on disk; the CSP is narrowly widened for this
- confirmed: blobs stay out of export/import this horizon; the backup-screen horizon must add them
- confirmed: 25 MB per file maximum
- confirmed: the Documents panel appears on all four pages (properties, units, leases, tenants)
- Each attach creates its own Document with exactly one link to the entity whose panel it came from. The links model allows many links per document, but no UI links one document to several entities. Dedupe happens at the blob level: two Documents may share one blobAddress.
- Deleting from an entity's panel deletes that Document as a whole (record plus links). The blob file is removed only once no Document references its address.
- EntityKind is stored as a text kind column plus an i64 entity id, with no foreign key to the entity tables (matches billing_ledger having no FK to leasing_lease). Adding Vendor or Expense later means one new enum variant and an existence check, with no schema change.
- Properties, units and tenants have no delete command today, so the only removal that could orphan documents is discard_lease.
- File bytes cross IPC with Tauri's raw invoke body/response (tauri::ipc::Request / Response), not JSON number arrays. The original filename and the UI-supplied mime travel as headers or small args.
- Rust decides whether a file is viewable by sniffing magic bytes (PNG, JPEG, GIF, WebP, PDF). The browser-supplied mime is stored for display only.
- Blob writes happen before the DB commit; an orphan encrypted blob after a failed commit is acceptable (ciphertext only, GC later). Blob deletes happen after the DB commit and are best-effort.
- The blobs/ folder is created lazily beside rentbook.keyfile and rentbook.db in the profile directory.
- Locking clears the viewer and revokes every object URL.
- addedAt comes from the existing injected clock pattern.
- New ErrorKinds (e.g. DocumentTooLarge, DocumentNotViewable, DocumentFileMissing, UnknownLinkedEntity) are added as first used, with redacted id-free messages.
- confirmed: PDF display from an in-memory blob: URL is checked by the user by hand in the running app (not graded); if it fails, PDFs become attach-only
- confirmed: no role column on document links now; the guarantee slice adds it
- Raw-body attach: entityKind, entityId, fileName (percent-encoded) and mime travel as IPC headers; contract.test.ts skips Request< params so attach_document has no JSON arg keys
- addedAt is a date (YYYY-MM-DD) from the existing today clock
- The backup must-do is recorded as a decisions.md line at plan output
- confirmed: attach sends a byteLength header; Rust refuses a body whose length differs
- confirmed: PDFs display in an <iframe>; CSP adds blob: to img-src and frame-src only (no object-src)
- confirmed: core domain and use cases merged into one phase (6 phases)

**Risks**
- WKWebView may not render a PDF from a blob: URL in an iframe/object even after the CSP change; needs an early check and a named fallback (e.g. images only this horizon).
- The CSP change could be made too broad (blob: in default-src or script-src, 'unsafe-*'); it must be limited to the viewer's directives and pinned by a test.
- Sending 25 MB through JSON-serialized invoke would blow up memory and time; raw IPC bodies are required.
- Crash consistency between blob files and SQLite: orphan encrypted blobs are acceptable, but removing a blob still referenced by another Document would be data loss.
- Dedupe makes delete refcount-sensitive; needs an INV-D test with two documents on one address.
- Export/import copies document rows but no blobs; an imported profile lists documents whose files are missing until the backup-screen horizon.
- Key separation: subkeys must use distinct fixed HKDF labels; never use BlobsKey directly for both HMAC and AEAD.
- The blob path builder must not allow path traversal and must never leak the original filename.
- The command count assertion, capabilities file and build.rs registration must move together.
- No API may return key material or decrypt to a file.
- Discard-lease cascade: blob removal must run after commit and be best-effort.
- The shared Documents panel must fit each page's own slide-over state (each page owns its panel) rather than a central controller.
