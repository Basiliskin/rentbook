# Horizon 08 — Vault export and import (Rentbook, Slice 1)

## 🎯 What are we trying to achieve?

Give the vault a single encrypted export file, using the backup-file layout already described in the spec (§10), and an import that restores that file into a new, empty profile. The imported profile opens with the password that was current when the export was made, or with the recovery key. Tests prove that the leases, ledgers and currency come back unchanged, and that an export made *before* a password change still opens afterwards.

## 🧠 Why does this change need to happen?

Spec Slice 1 cannot close without a manual encrypted export and import. One of its checks, "password change does not re-encrypt the DB; old export still opens", has been an open blocker since horizon 5. The vault and the SQLite store now exist (horizons 5–7), but nothing can yet take their data off the machine or bring it back.

**At a glance**

- Phases: 5
- Complexity: Medium — new binary file format and crypto, but every building block (backup key, key wraps, atomic write, empty-profile check) already exists
- Main risk: an export that is re-encrypted, or keyed by anything other than the master key, would silently break "old export still opens"
- Target: spec §13 Slice 1 — old export opens after password change; export → import into fresh profile reproduces state; recovery key unlocks an export
- Testing focus: id-named INV-S11…S15 tests, tamper/byte-flip proptests, "refused import leaves target unchanged", store-level round-trip after password change

## Order of work
```
Phase 1 — Add installation id row to vault settings
        ↓  (independent)
Phase 2 — Add snapshot file format with encrypt and decrypt
        ↓  (needs Add installation id row to vault settings, Add snapshot file format with encrypt and decrypt)
Phase 3 — Add encrypted export on an unlocked vault
        ↓  (needs Add snapshot file format with encrypt and decrypt, Add encrypted export on an unlocked vault)
Phase 4 — Add import of export file into fresh profile
        ↓  (needs Add import of export file into fresh profile)
Phase 5 — Test leases and ledgers survive export and import
```
```mermaid
graph TD
  add_installation_id_setting["Add installation id row to vault settings (add-installation-id-setting)"]
  add_snapshot_file_format["Add snapshot file format with encrypt and decrypt (add-snapshot-file-format)"]
  add_vault_export["Add encrypted export on an unlocked vault (add-vault-export)"]
  add_vault_import_into_fresh_profile["Add import of export file into fresh profile (add-vault-import-into-fresh-profile)"]
  test_store_export_import_round_trip["Test leases and ledgers survive export and import (test-store-export-import-round-trip)"]
  add_installation_id_setting --> add_vault_export
  add_snapshot_file_format --> add_vault_export
  add_snapshot_file_format --> add_vault_import_into_fresh_profile
  add_vault_export --> add_vault_import_into_fresh_profile
  add_vault_import_into_fresh_profile --> test_store_export_import_round_trip
```

### Phase 1 — Add installation id row to vault settings

Technical ID: `add-installation-id-setting` · rentbook-vault settings · infrastructure · small

**Goal** — Every vault profile has a random installation id in its settings table: new profiles get it at setup, profiles created before this change get one the first time they are unlocked, and it never changes after that.

**Why** — The export file's manifest (the encrypted metadata block inside the export) must carry an id for the installation that made it, and no such id exists yet. A schema migration would clash with the store crate's migration version 2, so the id is stored as a plain settings row instead.

**Changes**
- In settings.rs add INSTALLATION_ID_KEY = "installation_id", pub(crate) fn read_installation_id(conn) -> Result<String, VaultError> returning CorruptSettings when missing or not 32 lowercase hex chars, and pub(crate) fn ensure_installation_id(conn) doing INSERT OR IGNORE with a new id.
- Generate the id from 16 OsRng bytes as 32 lowercase hex characters formatted with {:02x}; no hex crate.
- In build_database (vault.rs ~330-340) write the installation_id row in the same transaction as installation_currency.
- In the unlock path shared by unlock_with_password_with and unlock_with_recovery_words_with, call ensure_installation_id after migrations and before returning UnlockedVault (backfill, no-op when present).
- Add a pub(crate) accessor on UnlockedVault for the id, for the export phase; not public API.
- Add tests inv_s11_setup_writes_installation_id, inv_s11_unlock_backfills_missing_installation_id (delete the row via raw connection, unlock, well-formed id appears), inv_s11_installation_id_is_stable_across_unlocks; invented fixtures, Argon2Params::insecure_for_tests().
- Record INV-S11 ('every unlocked profile has exactly one well-formed installation id that never changes') in docs/roadmaps/rentbook/decisions.md.

**Files / areas**
- `crates/rentbook-vault/src/settings.rs`
- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/tests/setup_and_unlock.rs`
- `docs/roadmaps/rentbook/decisions.md (records the new INV-S id)`

**How to verify**
- **Setup writes exactly one well-formed installation id** — `cargo test -p rentbook-vault inv_s11` runs at least 3 tests and all pass.
- **Unlock backfills a missing id once and never changes an existing one** — inv_s11_unlock_backfills_missing_installation_id deletes the row with raw SQL, locks the vault, unlocks it, and finds a well-formed id.
- **A missing or malformed stored id is reported as CorruptSettings** — Unit tests in the `mod tests` of crates/rentbook-vault/src/settings.rs (next to inv_s8_missing_currency_reads_as_corrupt_settings) assert `Err(VaultError::CorruptSettings)` for: no row, 31 characters, 33 characters, uppercase hex, and a non-hex character such as 'g'.
- **Stored as a settings row: no migration, no public API change** — `git diff --stat` for this phase shows no file added or changed under crates/rentbook-vault/src/migrations/, and `pub const LATEST_SCHEMA_VERSION: i64 = 1;` is unchanged.

**Done when** — An installation_id settings row written at setup and backfilled on unlock, proven by the inv_s11_* tests in rentbook-vault.; and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: safe Rust only; OsRng and rusqlite calls need no unsafe code.
- g5: no new dependency; OsRng comes from the already pinned rand_core =0.6.4.
- g6: all four gates stay green; profiles that already have the row are not written to.
- g8: the vault stores an opaque id and learns nothing about leases.
- g10: id-named inv_s11_* tests with invented fixtures.
- g15: commit uses the 'Horizon NN — <title> (Rentbook, Slice 1 round N)' format and is not pushed.

<details><summary>Reference — full rubric</summary>

#### Setup writes exactly one well-formed installation id (`setup-writes-one-well-formed-id`, minScore 7)

A newly set-up profile holds exactly one settings row with key 'installation_id' whose value is 32 lowercase hex characters, written in the same database build as the installation currency. 10 = every property below is proven by a test, including uniqueness across two setups; 8 = a competent, complete implementation; minScore is the acceptable bar, not perfection.

Pass criteria:
- `cargo test -p rentbook-vault inv_s11` runs at least 3 tests and all pass.
- inv_s11_setup_writes_installation_id reads the row through `vault.connection()` with `SELECT value FROM settings WHERE key = 'installation_id'`, asserts it matches the pattern ^[0-9a-f]{32}$ and that `SELECT count(*) ... WHERE key = 'installation_id'` returns 1.
- A test sets up two vaults in two separate TempDirs and asserts their installation ids differ.
- In crates/rentbook-vault/src/vault.rs the id is written inside `build_database`, next to `write_installation_currency(&conn, pending.currency)`, so it exists before the database is renamed into place and before the keyfile is written.
- In crates/rentbook-vault/src/settings.rs the id text is built by formatting each of 16 OsRng bytes with `{:02x}` (or equivalent zero-padded formatting); `Cargo.toml` gains no hex crate.

Failure examples:
- Bytes formatted with `{:x}` (no zero padding), so roughly one id in 16 per byte is shorter than 32 characters and later fails read_installation_id with CorruptSettings.
- The id row is written in confirm_setup after the keyfile, so an interrupted setup leaves a complete profile without an id and only the unlock backfill hides it.
- The test only checks that the row exists, not its length or that it is lowercase hex.

#### Unlock backfills a missing id once and never changes an existing one (`backfill-is-idempotent-and-stable`, minScore 8)

Both unlock paths (password and recovery words) add the id to a profile that lacks one and leave an existing id, and the database file, byte-for-byte unchanged. 10 = both paths and the byte-for-byte property are tested; 8 = competent; minScore is acceptable.

Pass criteria:
- inv_s11_unlock_backfills_missing_installation_id deletes the row with raw SQL, locks the vault, unlocks it, and finds a well-formed id.
- inv_s11_installation_id_is_stable_across_unlocks reads the id after setup, after a password unlock and after a recovery-words unlock, and asserts all three are equal.
- The backfill statement in crates/rentbook-vault/src/settings.rs uses `INSERT OR IGNORE`; `grep -nE "INSERT OR REPLACE|UPDATE settings" crates/rentbook-vault/src/settings.rs` returns nothing.
- The backfill call sits in the code path shared by unlock_with_password_with and unlock_with_recovery_words_with (the function that also calls read_installation_currency), not in only one of them.
- crates/rentbook-vault/tests/password_change.rs passes unedited; its test inv_s9_password_change_keeps_database_and_recovery_wrap unlocks a profile that already has the id and asserts `assert_eq!(database_bytes(dir.path()), db_before);`.

Failure examples:
- The backfill is added to unlock_with_password_with only, so a profile opened with recovery words never gets an id.
- INSERT OR REPLACE is used, so every unlock generates a new id and the stability test (if written with a single unlock path) still passes.
- The backfill always runs a write that touches the database file, breaking the byte-for-byte assertion in password_change.rs, and the developer edits that test instead of the code.

#### A missing or malformed stored id is reported as CorruptSettings (`malformed-id-is-typed-error`, minScore 7)

read_installation_id accepts only 32 lowercase hex characters and returns VaultError::CorruptSettings for anything else, the same way the currency reader does. 10 = every listed malformed form has a unit test; 8 = competent; minScore is acceptable.

Pass criteria:
- Unit tests in the `mod tests` of crates/rentbook-vault/src/settings.rs (next to inv_s8_missing_currency_reads_as_corrupt_settings) assert `Err(VaultError::CorruptSettings)` for: no row, 31 characters, 33 characters, uppercase hex, and a non-hex character such as 'g'.
- read_installation_id ends in the same shape as the currency reader, mapping a bad value to `.ok_or(VaultError::CorruptSettings)` or an equivalent explicit return.
- No new VaultError variant is added in this phase (`git diff crates/rentbook-vault/src/error.rs` is empty).

Failure examples:
- The check is `len() == 32` only, so 'ABCDEF…' or 'zzzz…' is accepted.
- A missing row is returned as `VaultError::Sqlite(QueryReturnedNoRows)` because `.optional()` was left out.

#### Stored as a settings row: no migration, no public API change (`no-schema-or-api-change`, minScore 8)

The id lives in the existing settings table; the vault's schema version, table list and public exports stay as they are. 10 = all checks hold with no unrelated edits; 8 = competent; minScore is acceptable.

Pass criteria:
- `git diff --stat` for this phase shows no file added or changed under crates/rentbook-vault/src/migrations/, and `pub const LATEST_SCHEMA_VERSION: i64 = 1;` is unchanged.
- crates/rentbook-vault/tests/database.rs passes unedited, including `assert_eq!(user_tables(&conn), ["schema_migrations", "settings"]);`.
- The UnlockedVault id accessor is declared `pub(crate)`; `git diff crates/rentbook-vault/src/lib.rs` is empty.

Failure examples:
- A 0002 vault migration adds an installation table, colliding with rentbook-store's Migration::new(2, …) so every store vault fails with InvalidMigrationList.
- The accessor is made `pub` so integration tests can call it, widening the public API for test convenience.

Healer hint: If the stability or password_change byte-equality test fails, the backfill is writing on every unlock or is missing from the recovery-words path: move one INSERT OR IGNORE call into the shared open_unlocked function.

</details>

### Phase 2 — Add snapshot file format with encrypt and decrypt

Technical ID: `add-snapshot-file-format` · rentbook-vault snapshot format · infrastructure · medium

**Goal** — Add a crate-private snapshot module to rentbook-vault that turns a header, a manifest and DB copy bytes into the spec §10 export file bytes and back, rejecting every malformed or tampered input with a typed error.

**Why** — Export and import both need one exact binary layout for the export file, protected so any change is detected. Putting the format in its own module with its own tests lets the export and import phases build on a layout that is already proven.

**Changes**
- Create snapshot.rs with the spec §10 header exactly: magic b"RBSN" (4 bytes), formatVersion u16 LE = 1, 16-byte salt, Argon2 params (three u32 LE), password wrap of the master key (72 bytes, WrappedKey::to_bytes), recovery wrap (72 bytes), 24-byte XChaCha20 nonce — no nested keyfile magic or version. The AEAD additional authenticated data (AAD: bytes the cipher checks but does not encrypt) is exactly these serialized header bytes.
- Define SnapshotManifest {schema_version: i64 (matches schema_migrations.version and SchemaTooNew), app_version: String, installation_id: String, created_at: i64, db_sha256: [u8;32], db_size: u64, blob_addresses: Vec<[u8;32]>} serialized as fixed-width LE fields with u32 length prefixes for strings and a u32 count for blob_addresses; plaintext body = manifest followed by exactly db_size bytes of DB copy. No serde or new dependency.
- Add pub(crate) fn seal(keyfile: &Keyfile, manifest: &SnapshotManifest, db: &[u8], key: &BackupKey) -> Vec<u8> using an OsRng nonce and XChaCha20-Poly1305 Payload { msg, aad: header_bytes }.
- Add pub(crate) fn parse_header(bytes) -> Result<(Keyfile, header_len), VaultError> (magic, formatVersion, framing, Keyfile::from_parts) and pub(crate) fn open_body(bytes, key: &BackupKey) -> Result<(SnapshotManifest, Zeroizing<Vec<u8>>), VaultError> that decrypts, parses the manifest, rejects non-empty blob_addresses, DB length != db_size and SHA-256 != db_sha256.
- Add VaultError variants MalformedSnapshot, UnsupportedSnapshotVersion, SnapshotTampered (AEAD tag check failed), SnapshotDigestMismatch; none carries secret bytes.
- Add pub(crate) Keyfile accessors (salt, argon2_params, password_wrap, recovery_wrap) and a pub(crate) Keyfile::from_parts that validates params like parse does, so the header is built from and turned back into a Keyfile without embedding RBKF bytes; keep the decrypted payload in Zeroizing buffers.
- Add tests inv_s12_seal_open_round_trip, inv_s12_bad_magic_is_malformed_snapshot, inv_s12_unknown_format_version_rejected, inv_s12_flipped_header_byte_rejected, inv_s12_flipped_body_byte_is_tampered, inv_s12_digest_or_size_mismatch_rejected, plus a proptest (32 cases, insecure params) that flips one byte anywhere and always gets a typed error, never a panic or success.
- Record INV-S12 ('any change to an export file's header or body is rejected with a typed error') in decisions.md.

**Files / areas**
- `crates/rentbook-vault/src/snapshot.rs`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/src/error.rs`
- `crates/rentbook-vault/src/keyfile.rs`
- `docs/roadmaps/rentbook/decisions.md (records the new INV-S id)`

**How to verify**
- **Header bytes are exactly the spec §10 fields and are the AAD** — A unit test in crates/rentbook-vault/src/snapshot.rs asserts on a sealed file: bytes[0..4] == b"RBSN", bytes[4..6] == 1u16.to_le_bytes(), bytes[6..22] == the keyfile salt, bytes[22..34] == the three Argon2 params LE, bytes[34..106] == password wrap bytes, bytes[106..178] == recovery wrap bytes, and bytes[178..202] is the nonce.
- **Any changed, truncated or extended file is rejected with a typed error, never a panic** — `cargo test -p rentbook-vault inv_s12` passes and includes inv_s12_seal_open_round_trip, inv_s12_bad_magic_is_malformed_snapshot, inv_s12_unknown_format_version_rejected, inv_s12_flipped_header_byte_rejected, inv_s12_flipped_body_byte_is_tampered and inv_s12_digest_or_size_mismatch_rejected.
- **Manifest parsing trusts no length field** — A round-trip test covers an empty app_version, a non-ASCII installation_id string and created_at = i64::MIN and i64::MAX.
- **Format stays crate-private, Keyfile::from_parts validates, plaintext is zeroized** — crates/rentbook-vault/src/lib.rs declares `mod snapshot;` without `pub`, like `mod settings;`; seal, parse_header, open_body, Keyfile::from_parts and the new Keyfile accessors are `pub(crate)`.

**Done when** — A crate-private snapshot.rs module whose seal and parse_header/open_body round-trip the spec §10 layout and reject tampering, proven by the inv_s12_* tests and the proptest.; and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: only safe chacha20poly1305 and sha2 APIs; no unsafe code.
- g5: no new dependency; chacha20poly1305 =0.10.1 and sha2 =0.10.9 already pinned.
- g6: all four gates stay green; the module is pub(crate), compile_fail doc tests untouched.
- g10: inv_s12_* id-named tests plus a proptest with invented fixtures.
- g11: the body key is MasterKey::backup_key, never a password-derived key, so a later password change cannot affect it.
- g12: header is exactly spec §10 (magic, formatVersion, salt, argon2Params, two wraps, nonce), AAD = exactly those bytes, XChaCha20-Poly1305 body.
- g15: commit format respected, no push.

**Rollback** — Crate-private with no callers outside its tests until the export phase; delete snapshot.rs, its lib.rs mod line and the four VaultError variants.

<details><summary>Reference — full rubric</summary>

#### Header bytes are exactly the spec §10 fields and are the AAD (`header-is-exactly-spec-10`, minScore 8)

The export file starts with a 202-byte header: magic RBSN (4), formatVersion u16 LE = 1 (2), salt (16), three Argon2 u32 LE (12), password wrap (72), recovery wrap (72), nonce (24). It holds no nested keyfile bytes, and the AEAD additional data is exactly those 202 bytes. 10 = every offset is asserted in a test and the layout is documented in the module doc; 8 = competent; minScore is acceptable.

Pass criteria:
- A unit test in crates/rentbook-vault/src/snapshot.rs asserts on a sealed file: bytes[0..4] == b"RBSN", bytes[4..6] == 1u16.to_le_bytes(), bytes[6..22] == the keyfile salt, bytes[22..34] == the three Argon2 params LE, bytes[34..106] == password wrap bytes, bytes[106..178] == recovery wrap bytes, and bytes[178..202] is the nonce.
- The same test asserts the file does not contain the keyfile magic `b"RBKF"` anywhere in bytes[0..202].
- A test sealing the same inputs twice asserts bytes[178..202] differ (a random nonce per file).
- The module doc of snapshot.rs carries an offset/length/field table, in the same style as the table at the top of keyfile.rs.

Failure examples:
- The header embeds `Keyfile::to_bytes()` (178 bytes starting with RBKF) instead of the bare fields, which the user confirmed spec §10 does not allow.
- AAD covers magic and version only, so a swapped password wrap is not detected by the AEAD tag.
- The nonce is passed to the cipher but written after the ciphertext instead of at offset 178.

#### Any changed, truncated or extended file is rejected with a typed error, never a panic (`every-tamper-is-a-typed-error`, minScore 8)

INV-S12: any change to an export file's header or body is rejected with a typed VaultError. Parsing never panics on short or hostile input, and errors are checked in a fixed order (framing, version, AEAD, digest). 10 = proptest plus explicit truncation and trailing-byte tests; 8 = competent; minScore is acceptable.

Pass criteria:
- `cargo test -p rentbook-vault inv_s12` passes and includes inv_s12_seal_open_round_trip, inv_s12_bad_magic_is_malformed_snapshot, inv_s12_unknown_format_version_rejected, inv_s12_flipped_header_byte_rejected, inv_s12_flipped_body_byte_is_tampered and inv_s12_digest_or_size_mismatch_rejected.
- A proptest with `ProptestConfig::with_cases(32)` flips one byte at an arbitrary index of a sealed file and asserts parse_header followed by open_body returns Err, never Ok and never a panic.
- A test cuts a sealed file to every length from 0 up to 202 and asserts Err(VaultError::MalformedSnapshot) for each, with no panic from slice indexing.
- A test appends one byte to a sealed file and asserts it is rejected.
- inv_s12_unknown_format_version_rejected sets bytes[4..6] to 2 and asserts UnsupportedSnapshotVersion, not SnapshotTampered: the version is checked before the AEAD.
- The digest/size test seals a manifest whose db_sha256 or db_size deliberately mismatches the DB bytes, and asserts SnapshotDigestMismatch.

Failure examples:
- parse_header does `&bytes[..202]` and panics on a 10-byte file.
- The digest test can never fail because seal recomputes db_sha256 itself, so the mismatch branch in open_body is untested.
- Opening with a wrong backup key returns MalformedSnapshot instead of SnapshotTampered.

#### Manifest parsing trusts no length field (`manifest-framing-is-bounded`, minScore 7)

Length prefixes and counts inside the decrypted manifest are checked against the bytes actually present before anything is allocated. Non-empty blob_addresses and a DB part whose length differs from db_size are rejected. 10 = hostile prefixes are tested; 8 = competent; minScore is acceptable.

Pass criteria:
- A round-trip test covers an empty app_version, a non-ASCII installation_id string and created_at = i64::MIN and i64::MAX.
- A test builds a body whose string length prefix is u32::MAX (sealed under a test key) and asserts Err(MalformedSnapshot) with no allocation of that size (no `Vec::with_capacity(len)` on an unchecked prefix in snapshot.rs).
- A test with one entry in blob_addresses asserts the file is rejected.
- A test where the DB part is longer or shorter than db_size asserts rejection.

Failure examples:
- `Vec::with_capacity(count as usize)` on the blob count lets a hostile file abort the process with an out-of-memory error.
- Trailing bytes after the DB copy are silently ignored because only `db_size` bytes are read.

#### Format stays crate-private, Keyfile::from_parts validates, plaintext is zeroized (`crate-private-and-secret-hygiene`, minScore 7)

The snapshot module is internal, rebuilding a Keyfile from header parts applies the same Argon2 parameter validation as Keyfile::parse, decrypted data lives in zeroizing buffers, and no new error variant carries secret bytes. 10 = all checks hold with tests for from_parts; 8 = competent; minScore is acceptable.

Pass criteria:
- crates/rentbook-vault/src/lib.rs declares `mod snapshot;` without `pub`, like `mod settings;`; seal, parse_header, open_body, Keyfile::from_parts and the new Keyfile accessors are `pub(crate)`.
- A test passes Argon2 params with m_cost_kib = 0 to Keyfile::from_parts and gets an Err, matching the `argon2::Params::new(` check in Keyfile::parse.
- open_body returns the DB bytes as `Zeroizing<Vec<u8>>`; `grep -n Zeroizing crates/rentbook-vault/src/snapshot.rs` shows the decrypted plaintext buffer wrapped.
- The new variants in crates/rentbook-vault/src/error.rs (MalformedSnapshot, UnsupportedSnapshotVersion, SnapshotTampered, SnapshotDigestMismatch) hold no fields, or only the version number.
- `git diff crates/rentbook-vault/Cargo.toml` is empty: no new dependency.

Failure examples:
- from_parts copies the params without validation, so a header with m_cost 0 reaches derive_password_kek and fails later as InvalidKdfParams instead of MalformedSnapshot.
- The decrypted plaintext is held in a plain Vec<u8> and only the DB slice is copied into Zeroizing, leaving an unwiped copy.

Healer hint: The likeliest miss is the panic and allocation side of parsing (unchecked slicing or a with_capacity call on a length read from the file): route every read through a bounds-checked take helper like keyfile.rs's take::<N>, returning MalformedSnapshot.

</details>

### Phase 3 — Add encrypted export on an unlocked vault

Technical ID: `add-vault-export` · rentbook-vault export · infrastructure · medium

**Goal** — UnlockedVault gets an export method that atomically writes one export file: a consistent DB copy taken with the SQLite online backup API plus a manifest (schema version, app version, installation id, createdAt), sealed under the backup key.

**Why** — Users need a single encrypted file capturing their whole vault. SQLite's online backup API gives a consistent copy of the live database without VACUUM INTO, which the spec forbids, and an atomic write means a crash never leaves a half-written export.

**Changes**
- Add "backup" to rentbook-vault's rusqlite features, version stays =0.43.0.
- Add pub fn export_to(&self, file: &Path, created_at: i64) -> Result<(), VaultError> on UnlockedVault; created_at is caller-supplied unix seconds, no clock trait, no time dependency.
- Inside export_to: create a dot-prefixed temp file in the profile dir, open it with open_database(temp, &master.db_key()) so the copy is keyed like the live DB, copy with rusqlite::backup::Backup::new + run_to_completion, close, read bytes, delete the temp on every path via a drop guard.
- Build the manifest: schema_version from a new pub(crate) max_applied_version(conn) in migrations/mod.rs, app_version = env!("CARGO_PKG_VERSION"), installation_id from the settings helper, the caller's created_at, SHA-256 and length of the DB copy, empty blob_addresses.
- Read the current keyfile from the profile dir (current salt and both wraps), seal with master.backup_key(), and write via replace_file_atomically made pub(crate) in keyfile.rs (temp, fsync, rename, dir fsync).
- Add tests (inv_s13_export_writes_parseable_snapshot and inv_s13_export_holds_no_plaintext_secret in a #[cfg(test)] module under src/, because parse_header/open_body and key bytes are pub(crate); the rest in tests/export.rs) inv_s13_export_writes_parseable_snapshot (parse_header/open_body succeed, manifest matches source), inv_s13_db_copy_needs_db_key (WrongDatabaseKey under a wrong key, opens under the right one), inv_s13_export_holds_no_plaintext_secret (no password, recovery words, MK, db/backup subkeys or password KEK, per keyfile.rs:231-253), inv_s13_export_leaves_no_temp_files.
- Record INV-S13 ('an export is one atomic file, encrypted under the backup key, containing an online-backup DB copy and no plaintext secret') in decisions.md.
- Pass manifest.schema_version (highest applied migration version) through crates/rentbook-vault/src/migrations/mod.rs, which drops it today.

**Files / areas**
- `crates/rentbook-vault/Cargo.toml`
- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/src/migrations/mod.rs`
- `crates/rentbook-vault/src/keyfile.rs`
- `crates/rentbook-vault/tests/export.rs`
- `docs/roadmaps/rentbook/decisions.md (records the new INV-S id)`

**How to verify**
- **Export carries the right manifest and the profile's current key wraps** — A test inside the crate (a `#[cfg(test)]` module under crates/rentbook-vault/src/, because parse_header and open_body are pub(crate) and cannot be called from tests/export.rs) exports, then parses and opens the file. It asserts schema_version == `SELECT max(version) FROM schema_migrations`, app_version == "0.1.0" (the rentbook-vault Cargo.toml version), installation_id == the settings row, created_at == the value passed, db_size == decrypted DB length, db_sha256 == SHA-256 of the decrypted DB, and blob_addresses is empty.
- **DB copy is an online-backup SQLCipher copy under the unchanged db key** — `grep -n "Backup::new\|run_to_completion" crates/rentbook-vault/src/vault.rs` finds the copy, and `grep -rn "VACUUM INTO\|fs::copy" crates/rentbook-vault/src/` finds nothing.
- **One atomic export file, no temp copy left on any path** — inv_s13_export_leaves_no_temp_files asserts that after a successful export the profile folder's entries are exactly ["rentbook.db", "rentbook.keyfile"] and the target folder holds only the export file.
- **Export bytes hold no secret and no plaintext row data** — inv_s13_export_holds_no_plaintext_secret checks the export bytes against the password, each recovery word, the master key, the password KEK and the db, blobs and backup subkeys, mirroring inv_s3_serialised_keyfile_contains_no_plaintext_secret in keyfile.rs. Because key bytes are reachable only through `pub(crate) fn as_bytes`, this test lives in a `#[cfg(test)]` module under src/.

**Done when** — A public UnlockedVault::export_to(file, created_at) that atomically writes a spec §10 export file, proven by the inv_s13_* tests in crates/rentbook-vault/tests/export.rs.; and every check under *How to verify* passes its bar.

**Depends on** — Add installation id row to vault settings, Add snapshot file format with encrypt and decrypt

**Guards**
- g3: Backup::new and run_to_completion are safe rusqlite APIs.
- g5: rusqlite stays =0.43.0, only the 'backup' feature added; no new crate.
- g6: all four gates green; MasterKey and the connection stay unexposed, compile_fail doc tests at vault.rs:59-71 and 173-177 still hold.
- g8: export treats the DB as opaque bytes, reads only schema_migrations and settings.
- g10: id-named inv_s13_* tests with invented fixtures.
- g11: DB copy stays SQLCipher under the unchanged 'db' key, nothing re-encrypted; body key from the master key.
- g12: copy via online backup API, never VACUUM INTO; layout from the snapshot module; encrypted at rest.
- g15: commit format respected, no push.

**Rollback** — Remove export_to and its tests and drop the 'backup' feature; written export files are inert and no profile file changes.

<details><summary>Reference — full rubric</summary>

#### Export carries the right manifest and the profile's current key wraps (`manifest-and-header-match-source`, minScore 8)

An export's manifest matches the source profile (highest applied schema version including caller migrations, crate version, installation id, caller's createdAt, DB digest and size, empty blobs). Its header carries the salt, params and wraps read from the profile's current keyfile. 10 = every field is asserted, including after a password change; 8 = competent; minScore is acceptable.

Pass criteria:
- A test inside the crate (a `#[cfg(test)]` module under crates/rentbook-vault/src/, because parse_header and open_body are pub(crate) and cannot be called from tests/export.rs) exports, then parses and opens the file. It asserts schema_version == `SELECT max(version) FROM schema_migrations`, app_version == "0.1.0" (the rentbook-vault Cargo.toml version), installation_id == the settings row, created_at == the value passed, db_size == decrypted DB length, db_sha256 == SHA-256 of the decrypted DB, and blob_addresses is empty.
- A test exports from a vault set up with an extra `Migration::new(2, …)` and asserts manifest.schema_version == 2, not LATEST_SCHEMA_VERSION (1). rentbook-store vaults reach version 3 via `Migration::new(3, …)`.
- A test calls change_password on the vault and then exports. It asserts export bytes[6..178] equal bytes[6..178] of the profile's rentbook.keyfile on disk after the change, so the export opens with the new password.

Failure examples:
- schema_version is set from LATEST_SCHEMA_VERSION, so every rentbook-store export claims version 1 and a later import with store migrations works only by accident.
- The header is built from a Keyfile copy cached at unlock, so an export made after change_password carries the old password wrap.
- app_version is hard-coded as a string literal instead of env!("CARGO_PKG_VERSION").

#### DB copy is an online-backup SQLCipher copy under the unchanged db key (`db-copy-is-online-backup-under-db-key`, minScore 8)

The DB copy is produced by the SQLite online backup API into a destination opened with the source's db key. It is never produced by VACUUM INTO, a raw file copy or re-encryption under another key, so it opens with open_database and the same key. 10 = encryption of the copy is proven both ways and the copy includes just-committed rows; 8 = competent; minScore is acceptable.

Pass criteria:
- `grep -n "Backup::new\|run_to_completion" crates/rentbook-vault/src/vault.rs` finds the copy, and `grep -rn "VACUUM INTO\|fs::copy" crates/rentbook-vault/src/` finds nothing.
- In crates/rentbook-vault/Cargo.toml the rusqlite line keeps version "=0.43.0" and its features list adds "backup" alongside "bundled-sqlcipher-vendored-openssl".
- inv_s13_db_copy_needs_db_key writes the decrypted DB copy to a file. Opening it with open_database and the source's db key succeeds and reads back a probe row written through vault.connection() just before export. Opening it with another vault's key returns `VaultError::WrongDatabaseKey`.
- The same test asserts the decrypted DB copy does not start with the plaintext SQLite header `SQLite format 3\0`.

Failure examples:
- The temp destination is opened with `Connection::open` and no key pragma, so the backup writes a plaintext database that is then sealed. The AEAD hides this until someone decrypts.
- rentbook.db is read with fs::read, which can capture a torn page while a write is in progress.
- The probe row is written after export, so the test never shows the copy is current.

#### One atomic export file, no temp copy left on any path (`atomic-write-and-temp-cleanup`, minScore 7)

export_to either leaves a complete export file at the target or none, and never leaves the temporary DB copy (or its -journal sidecar) in the profile folder, on success or on error. 10 = the error path is tested, not just the happy path; 8 = competent; minScore is acceptable.

Pass criteria:
- inv_s13_export_leaves_no_temp_files asserts that after a successful export the profile folder's entries are exactly ["rentbook.db", "rentbook.keyfile"] and the target folder holds only the export file.
- A test exports to a path in a folder that does not exist. It asserts Err(VaultError::Io(_)) and that the profile folder still has exactly the two entries, so the temp DB copy and its "-journal" file are removed on the error path (compare remove_temp_database, which also deletes the `journal.push("-journal");` sidecar).
- A test exports twice to the same target path and asserts the second file parses and opens (a whole replace, not an append or a half-overwrite).
- export_to writes the final file through the keyfile module's replace_file_atomically (now pub(crate)), not through fs::write.

Failure examples:
- The temp copy is deleted only after a successful seal, so a write error leaves a full encrypted DB copy named .rentbook.db.export-tmp-* in the profile.
- Only the temp DB is removed and its -journal sidecar is left behind.
- fs::write to the target leaves a truncated export if the process dies mid-write.

#### Export bytes hold no secret and no plaintext row data (`no-plaintext-secret-or-data`, minScore 8)

INV-S13: the export file contains no password, recovery word, master key, db/blobs/backup subkey or password KEK, and no plaintext row content. The key comparisons need crate-internal access, so they cannot be dropped for convenience. 10 = all seven secrets plus a data marker are checked; 8 = competent; minScore is acceptable.

Pass criteria:
- inv_s13_export_holds_no_plaintext_secret checks the export bytes against the password, each recovery word, the master key, the password KEK and the db, blobs and backup subkeys, mirroring inv_s3_serialised_keyfile_contains_no_plaintext_secret in keyfile.rs. Because key bytes are reachable only through `pub(crate) fn as_bytes`, this test lives in a `#[cfg(test)]` module under src/.
- A probe row holding an invented marker of at least 32 characters is written through vault.connection() before export, and the test asserts the marker bytes do not appear in the export file.

Failure examples:
- The test lives in tests/export.rs and checks only the password and recovery words, because the key bytes are not visible from an integration test.
- The test searches for the 3-byte currency code instead of a long marker, so a pass proves little and a random match can make it flaky.

Healer hint: If tests that need parse_header, open_body or key bytes fail to compile from tests/export.rs, move them into a #[cfg(test)] module in src/vault.rs; keep only the public-API checks (temp files, Io errors) in tests/export.rs.

</details>

### Phase 4 — Add import of export file into fresh profile

Technical ID: `add-vault-import-into-fresh-profile` · rentbook-vault import · infrastructure · medium

**Goal** — rentbook-vault gets import_with_password(_with) and import_with_recovery_words(_with), which check and decrypt an export file with the export-time password or recovery key, then write its DB copy and header's salt, params and wraps rebuilt as a keyfile into an empty profile dir so the existing unlock functions open it; every refusal leaves the target untouched.

**Why** — An export is only useful if it can be restored. Restoring with the export-time key wraps, instead of the current keyfile, is what lets an export made before a password change still open afterwards, and running all checks before any write means a bad file, wrong secret or non-empty target never leaves a half-built profile.

**Changes**
- Add pub fn import_with_password_with(dir, file, password: &str, extra: &[Migration]) -> Result<(), VaultError> and import_with_recovery_words_with(dir, file, words: &str, extra), plus plain variants passing &[], mirroring unlock_*; re-export from lib.rs.
- Checks before any write: validate_extra; ensure_empty_profile(dir) (AlreadySetUp/LeftoverDatabase; a missing dir counts as empty); read file; parse_header; keyfile.open_with_password / open_with_recovery_key (WrongPassword/WrongRecoveryKey); master.backup_key(); open_body (SnapshotTampered, SnapshotDigestMismatch, MalformedSnapshot); compare manifest.schema_version with a new pub(crate) supported_version(extra) and return SchemaTooNew { found, supported } when newer.
- Writes in confirm_setup's order: create dir if missing, write DB copy to a dot-prefixed temp file and fsync, re-run ensure_empty_profile, rename to rentbook.db, then write the keyfile rebuilt from the header via Keyfile::from_parts with Keyfile::write_atomic last; if the keyfile write fails, remove the renamed DB.
- Keep decrypted payload, unwrapped master key and backup key in zeroizing types, dropped before return.
- Add tests using the snapshot(dir) helper pattern from setup_and_unlock.rs: inv_s14_import_then_unlock_round_trip (both secrets unlock; currency and installation id match source); inv_s14_old_export_opens_after_password_change (export, change_password on source, import with old password and with recovery words both succeed); inv_s14_new_password_does_not_open_old_export (WrongPassword); inv_s15_import_refuses_existing_keyfile_or_db; inv_s15_wrong_secret_or_tampered_file_leaves_target_unchanged; inv_s15_newer_schema_rejected.
- Record INV-S14 ('an export opens with its export-time password or the recovery key; a later password change does not affect it') and INV-S15 ('import writes only into an empty profile and writes nothing unless every check passes') in decisions.md.
- Pass supported schema version for the SchemaTooNew gate through crates/rentbook-vault/src/migrations/mod.rs, which drops it today.
- Put the test that compares the imported rentbook.db bytes with the decrypted DB copy in a #[cfg(test)] module under src/ (open_body is pub(crate)); keep the public-API tests in tests/import.rs.

**Files / areas**
- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/src/migrations/mod.rs`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/tests/import.rs`
- `docs/roadmaps/rentbook/decisions.md (records the new INV-S id)`

**How to verify**
- **Spec §13: old export still opens; recovery key unlocks when password is unknown** — inv_s14_old_export_opens_after_password_change exports, calls change_password on the source, and then imports with the OLD password into a fresh TempDir. It then unlocks with the old password. A second import into another fresh TempDir uses only the recovery words (no password passed anywhere) and unlocks with unlock_with_recovery_words.
- **Import writes only into an empty profile, and nothing unless every check passes** — inv_s15_wrong_secret_or_tampered_file_leaves_target_unchanged covers wrong password, wrong recovery words, one flipped header byte, one flipped body byte and a truncated file. For each it compares a name-to-bytes map of the target folder (the `snapshot(dir)` helper pattern from tests/setup_and_unlock.rs) before and after.
- **Newer schema refused against the caller's full migration list** — inv_s15_newer_schema_rejected exports from a vault set up with an extra `Migration::new(2, …)`. Importing with `&[]` returns `Err(VaultError::SchemaTooNew { found: 2, supported: 1 })` (variant `SchemaTooNew { found: i64, supported: i64 }` in error.rs) and leaves the target unchanged. Importing the same file with that extra migration succeeds.
- **Four import functions mirror unlock_*, exposing no key material** — crates/rentbook-vault/src/lib.rs re-exports import_with_password, import_with_password_with, import_with_recovery_words and import_with_recovery_words_with, each taking the profile `dir: &Path` first and the export file path second; the plain variants call the `_with` variants with `&[]`.

**Done when** — Public import_with_password(_with) and import_with_recovery_words(_with) in rentbook-vault restoring an export file into a fresh profile, proven by the inv_s14_* and inv_s15_* tests in crates/rentbook-vault/tests/import.rs.; and every check under *How to verify* passes its bar.

**Depends on** — Add snapshot file format with encrypt and decrypt, Add encrypted export on an unlocked vault

**Guards**
- g3: safe Rust only.
- g5: no new dependency.
- g6: all four gates green; no MasterKey exposed, compile_fail doc tests hold.
- g8: import handles opaque DB bytes and the schema_migrations version only.
- g10: id-named inv_s14_*/inv_s15_* tests, invented fixtures, insecure Argon2 params.
- g11: imported keyfile is the export-time keyfile unchanged; DB copy not re-encrypted; the test changes the password between export and import.
- g12: only spec §10 files passing the AEAD check over the header bytes are accepted; restored data stays encrypted at rest.
- g15: commit format respected, no push.

**Rollback** — Remove the four import functions, their re-exports and import.rs; already-restored profiles are normal vault profiles.

<details><summary>Reference — full rubric</summary>

#### Spec §13: old export still opens; recovery key unlocks when password is unknown (`old-export-still-opens-and-recovery-key-unlocks`, minScore 8)

Taken directly from spec §13 Slice 1: "Password change does not re-encrypt the DB; old export still opens." and "Recovery key unlocks when password is unknown." An export opens with its export-time password or the recovery key after the source's password has changed. The imported keyfile and DB are the export-time ones, not re-wrapped or re-encrypted. 10 = both secrets, the refusal of the new password and the byte-identity of keyfile fields and DB are all tested; 8 = competent; minScore is acceptable.

Pass criteria:
- inv_s14_old_export_opens_after_password_change exports, calls change_password on the source, and then imports with the OLD password into a fresh TempDir. It then unlocks with the old password. A second import into another fresh TempDir uses only the recovery words (no password passed anywhere) and unlocks with unlock_with_recovery_words.
- inv_s14_new_password_does_not_open_old_export asserts import_with_password with the new password returns `Err(VaultError::WrongPassword)` and that the target folder is unchanged.
- inv_s14_import_then_unlock_round_trip asserts the imported rentbook.keyfile bytes[6..178] equal the export file's bytes[6..178]. A #[cfg(test)] test under crates/rentbook-vault/src/ (where open_body is reachable) also asserts the imported rentbook.db bytes equal the decrypted DB copy, proving no re-wrap and no re-encryption.
- The same round-trip test asserts installation_currency() and the installation_id settings row (read with raw SQL through vault.connection()) equal the source's.

Failure examples:
- Import seals a fresh keyfile (new salt via with_new_password) for the given password. The tests still pass with the password, but the recovery wrap or params silently differ from the export.
- The change_password call is made before export_to, so the test proves nothing about an OLD export.
- The recovery test unlocks with the password after importing with words, so 'password unknown' is never exercised.

#### Import writes only into an empty profile, and nothing unless every check passes (`all-checks-before-any-write`, minScore 8)

INV-S15: a wrong secret, a tampered or truncated file, a newer schema or a non-empty target leaves the target folder byte-identical, and a missing target folder is not created. Writes follow confirm_setup's order, with the keyfile written last. 10 = every refusal kind is compared with a full folder snapshot; 8 = competent; minScore is acceptable.

Pass criteria:
- inv_s15_wrong_secret_or_tampered_file_leaves_target_unchanged covers wrong password, wrong recovery words, one flipped header byte, one flipped body byte and a truncated file. For each it compares a name-to-bytes map of the target folder (the `snapshot(dir)` helper pattern from tests/setup_and_unlock.rs) before and after.
- For a target folder that does not exist yet, every refusal above leaves it absent (`!dir.exists()`).
- inv_s15_import_refuses_existing_keyfile_or_db asserts `VaultError::AlreadySetUp` when rentbook.keyfile exists and `VaultError::LeftoverDatabase` when only rentbook.db exists, and that the existing files are byte-identical afterwards.
- A stray dot-prefixed temp file in the target does not block import (mirrors inv_s6_stray_temporary_file_does_not_block_setup). After success the target's non-dot entries are exactly ["rentbook.db", "rentbook.keyfile"].
- In crates/rentbook-vault/src/vault.rs the import function calls Keyfile::write_atomic after the DB rename, matching the module rule that the keyfile is always written last.

Failure examples:
- create_dir_all runs before the password is checked, so a wrong password leaves an empty profile folder behind.
- The keyfile is written before the DB rename, so a crash between them leaves a keyfile with no database, which unlock reports as MissingDatabase.
- A refusal test checks only that rentbook.keyfile is absent, missing a leftover temp DB file.

#### Newer schema refused against the caller's full migration list (`schema-gate-honours-extra-migrations`, minScore 8)

Import compares manifest.schema_version with the highest version the caller supports: the vault's own migrations plus `extra`, validated first. A newer export is refused before any write, and an export from a store vault imports when the store's migrations are passed. 10 = both directions and the invalid-extra case are tested; 8 = competent; minScore is acceptable.

Pass criteria:
- inv_s15_newer_schema_rejected exports from a vault set up with an extra `Migration::new(2, …)`. Importing with `&[]` returns `Err(VaultError::SchemaTooNew { found: 2, supported: 1 })` (variant `SchemaTooNew { found: i64, supported: i64 }` in error.rs) and leaves the target unchanged. Importing the same file with that extra migration succeeds.
- Passing an unordered extra list (e.g. versions 3 then 2) returns InvalidMigrationList before the file is read or the target touched.
- supported_version(extra) in crates/rentbook-vault/src/migrations/mod.rs returns the last extra version when extra is non-empty, else LATEST_SCHEMA_VERSION, and has a unit test.

Failure examples:
- The check compares with LATEST_SCHEMA_VERSION only, so every rentbook-store export (schema version 3) is refused even when the store's migrations are passed.
- The schema check runs after the DB is renamed into place, so a refused import leaves rentbook.db behind.

#### Four import functions mirror unlock_*, exposing no key material (`public-surface-mirrors-unlock`, minScore 7)

The public surface added is exactly four functions shaped like the unlock functions, returning Result<(), VaultError>. Secrets are parsed by existing code and held in zeroizing types. 10 = signatures, re-exports and hygiene all hold; 8 = competent; minScore is acceptable.

Pass criteria:
- crates/rentbook-vault/src/lib.rs re-exports import_with_password, import_with_password_with, import_with_recovery_words and import_with_recovery_words_with, each taking the profile `dir: &Path` first and the export file path second; the plain variants call the `_with` variants with `&[]`.
- Recovery words are parsed with the existing `RecoveryKey::from_words` (`pub fn from_words` in recovery_words.rs), so wrong-count and bad-checksum words return the same errors as unlock_with_recovery_words.
- No new `pub` item exposes MasterKey, BackupKey, Keyfile internals or the decrypted bytes; the compile_fail doc tests on UnlockedVault and LockedVault in vault.rs still run under `cargo test --doc -p rentbook-vault`.

Failure examples:
- The recovery variant takes a RecoveryKey instead of the words string, so callers must import key types that unlock_with_recovery_words keeps hidden.
- The import returns an UnlockedVault, opening a second unlock path that skips the normal unlock tests.

Healer hint: If refusal tests show leftovers, the target folder or temp DB is created before the last check: move create_dir_all and the temp write after schema validation, and re-check ensure_empty_profile just before the rename.

</details>

### Phase 5 — Test leases and ledgers survive export and import

Technical ID: `test-store-export-import-round-trip` · rentbook-store persistence tests · cross-cutting · small

**Goal** — A rentbook-store integration test proves the full story: seed invented leases and ledgers through SqliteUnitOfWork, export, import into a fresh temp profile, unlock, and find the same aggregates and currency — also via the recovery key and after a source password change — closing the horizon 5 blocker.

**Why** — The vault crate must never know about leases, so only the store crate can show that the business data, not just the bytes, comes back intact. This test is the evidence the Slice 1 criterion 'old export still opens after password change' asks for.

**Changes**
- Create export_import_round_trip.rs; copy open_vault() and the Lease + LeaseLedger seeding from tests/unit_of_work_contract.rs (lines 23-35, 79-131); pass rentbook_store::migrations() as extra to unlock and import.
- Test inv_s14_store_state_reproduced_after_import: seed, export_to with fixed created_at, import_with_password_with into a second TempDir, unlock_with_password_with, compare every seeded lease and ledger via repository get, and installation_currency().
- Test inv_s14_store_state_reproduced_via_recovery_key_after_password_change: seed, export, change_password on source, import with recovery words, unlock with old password and with recovery words, compare aggregates, assert the new password is refused for the imported profile.
- Mark the horizon 5 blocker 'old export still opens after password change' resolved in blockers.md naming these tests and the inv_s14_* vault tests; note in decisions.md that two installations may share an installationId after an import (Slice 2 foreign-newer warning handles it).

**Files / areas**
- `crates/rentbook-store/tests/export_import_round_trip.rs`
- `docs/roadmaps/rentbook/blockers.md`
- `docs/roadmaps/rentbook/decisions.md`

**How to verify**
- **Spec §13: manual encrypted export → import into fresh profile reproduces state** — `cargo test -p rentbook-store --test export_import_round_trip` passes and runs inv_s14_store_state_reproduced_after_import and inv_s14_store_state_reproduced_via_recovery_key_after_password_change.
- **Spec §13: old export still opens after password change; recovery key unlocks when password is unknown** — In inv_s14_store_state_reproduced_via_recovery_key_after_password_change, export_to is called before change_password on the source, and the import uses import_with_recovery_words_with only.
- **Proof lives in tests only, uses store migrations, keeps the vault lease-agnostic** — Every import_*_with and unlock_*_with call in crates/rentbook-store/tests/export_import_round_trip.rs passes `migrations()` (re-exported by `pub use migrations::migrations;` in rentbook-store's lib.rs).

**Done when** — crates/rentbook-store/tests/export_import_round_trip.rs passing under cargo test --workspace, showing restored leases, ledgers and currency equal the originals via password and recovery key, including after a source password change.; and every check under *How to verify* passes its bar.

**Depends on** — Add import of export file into fresh profile

**Guards**
- g4: no change under crates/rentbook-store/src/; the test lives in tests/.
- g5: no new dependency; tempfile and rentbook-core test-support already pinned dev-deps.
- g6: all four gates green.
- g8: lease and ledger comparisons only in rentbook-store; vault stays lease-agnostic.
- g9: money compared as integer minor units plus currency code.
- g10: id-named inv_s14_* store tests with invented fixtures (proptest stays in the vault crate).
- g11: the test changes the password between export and import and proves the old export still opens.
- g15: commit format respected, no push.

<details><summary>Reference — full rubric</summary>

#### Spec §13: manual encrypted export → import into fresh profile reproduces state (`export-import-reproduces-business-state`, minScore 8)

Taken directly from spec §13 Slice 1: "Manual encrypted export → import into fresh profile reproduces state." Leases and ledgers seeded through SqliteUnitOfWork come back equal, as whole aggregates, from a separate fresh profile that does not depend on the source folder. 10 = whole-aggregate equality with allocations and with the source folder gone; 8 = competent; minScore is acceptable.

Pass criteria:
- `cargo test -p rentbook-store --test export_import_round_trip` passes and runs inv_s14_store_state_reproduced_after_import and inv_s14_store_state_reproduced_via_recovery_key_after_password_change.
- The seeded data includes at least one Lease and its LeaseLedger with a posted rent charge and a recorded payment that produces allocations, as in the existing test in unit_of_work_contract.rs, committed through SqliteUnitOfWork::run.
- Assertions compare whole aggregates from the imported profile, e.g. `LeaseRepository::get(&leases, lease_id) == Ok(Some(lease))` and the same for the ledger, not counts or ids alone.
- The imported vault's installation_currency() equals the source's, and the import target is a different TempDir from the source.
- The source vault is locked and its TempDir dropped before the imported profile is unlocked and read.

Failure examples:
- Only `all().len()` is compared, so a ledger restored without its allocations still passes.
- The seed has a lease but no payment, so allocation rows are never exercised through the round trip.
- The source TempDir stays alive and the test reads the source vault by mistake, so it passes even if import writes nothing.

#### Spec §13: old export still opens after password change; recovery key unlocks when password is unknown (`old-export-opens-after-password-change-via-recovery`, minScore 8)

Taken directly from spec §13 Slice 1: "Password change does not re-encrypt the DB; old export still opens." and "Recovery key unlocks when password is unknown." At the business-data level, an export made before a source password change imports with the recovery words and yields the same aggregates, and the post-export password does not open it. 10 = order of operations, both unlock routes and the refusal are all asserted; 8 = competent; minScore is acceptable.

Pass criteria:
- In inv_s14_store_state_reproduced_via_recovery_key_after_password_change, export_to is called before change_password on the source, and the import uses import_with_recovery_words_with only.
- The imported profile unlocks with the export-time password and, separately, with the recovery words, and aggregates are compared after each unlock.
- unlock_with_password_with on the imported profile with the post-export password returns Err(VaultError::WrongPassword).

Failure examples:
- change_password runs before export_to, so the test only shows a current export opens.
- The refusal of the new password is not asserted, so an import that copied the source's current keyfile instead of the export-time wraps would go unnoticed if the old password still happened to be tried first.

#### Proof lives in tests only, uses store migrations, keeps the vault lease-agnostic (`test-only-and-layer-respecting`, minScore 8)

This phase adds a store integration test and changes no production code. Every unlock and import passes the store's migrations, and money in fixtures is integer minor units. 10 = all checks hold with no src edits; 8 = competent; minScore is acceptable.

Pass criteria:
- Every import_*_with and unlock_*_with call in crates/rentbook-store/tests/export_import_round_trip.rs passes `migrations()` (re-exported by `pub use migrations::migrations;` in rentbook-store's lib.rs).
- `git diff --stat` for this phase shows no change under crates/rentbook-store/src/, crates/rentbook-vault/src/ or either crate's Cargo.toml.
- `grep -n "f64\|f32" crates/rentbook-store/tests/export_import_round_trip.rs` returns nothing; Money values are built with integer minor units such as `Money::new(450_000, ils(), ils())`.
- `grep -rn "Lease" crates/rentbook-vault/src/` returns nothing (the vault still knows no leases).

Failure examples:
- The test calls unlock_with_password (no extra migrations), hits SchemaTooNew, and the developer 'fixes' it by loosening the vault's schema check.
- A shared seeding helper is moved into rentbook-store/src for reuse, adding production code to a test-only phase.

Healer hint: If import or unlock fails with SchemaTooNew, the test forgot to pass rentbook_store::migrations() to every *_with call; fix the call sites, never the vault's schema check.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: HKDF 'backup' subkey | present. keys.rs:22 BACKUP_INFO=b"backup"; keys.rs:96-98 pub fn backup_key(&self)->BackupKey on MasterKey (HKDF-SHA256). BackupKey is Zeroize+ZeroizeOnDrop, bytes only via pub(crate) as_bytes (keys.rs:40); KAT test keys.rs:317-324; re-exported lib.rs:22. | crates/rentbook-vault/src/keys.rs | Export/import must live inside rentbook-vault; derive per use with master.backup_key(), never store it. |
| needs: wrap/unwrap API and Zeroize types | present. keys.rs:246 wrap_master_key, keys.rs:254 unwrap_master_key -> WrongPassword/WrongRecoveryKey. WrappedKey to_bytes/from_bytes fixed WRAPPED_LEN=72 (keys.rs:17). KEY_LEN=32, SALT_LEN=16, NONCE_LEN=24 public. MasterKey not Clone; pub(crate) clone_secret (keys.rs:84). XChaCha20Poly1305 used without AAD in keys.rs:248. | crates/rentbook-vault/src/keys.rs | Reuse WrappedKey encodings; snapshot body needs a new AEAD call with Payload{msg,aad}; hold decrypted payload in Zeroizing<Vec<u8>>. |
| needs: Keyfile encoding and construction | present, with gaps. keyfile.rs:1-18 178-byte v1 layout: magic RBKF, u16 LE version, 16-byte salt, three u32 LE Argon2 params, password wrap 72, recovery wrap 72. to_bytes (keyfile.rs:88), parse (keyfile.rs:103, validates params; MalformedKeyfile/UnsupportedKeyfileVersion), open_with_password (:76), open_with_recovery_key (:81), write_atomic(&Path) (:139) temp+create_new+fsync+rename+dir fsync. Fields private (:37-42), no accessors/from_parts. Private replace_file_atomically (:162) is the general atomic writer. | crates/rentbook-vault/src/keyfile.rs | Embed the 178 Keyfile::to_bytes() bytes in the snapshot header (plus snapshot magic/formatVersion and nonce) so import calls Keyfile::parse then write_atomic. Make replace_file_atomically pub(crate) for the atomic export write. |
| needs: chacha20poly1305 and sha2 dependencies | present. vault Cargo.toml pins chacha20poly1305 =0.10.1, sha2 =0.10.9, hkdf =0.12.4, zeroize =1.9.2, rand_core =0.6.4 (getrandom). | crates/rentbook-vault/Cargo.toml | No new crypto dependency; sha2::Sha256 for dbSha256. |
| needs: rusqlite 'backup' feature | missing. vault and store declare rusqlite =0.43.0 features [bundled-sqlcipher-vendored-openssl] without "backup"; rusqlite 0.43.0 gates the backup module behind feature backup. | crates/rentbook-vault/Cargo.toml | The export phase adds "backup" to rentbook-vault's rusqlite features, version stays =0.43.0 (g5). |
| needs: SQLCipher online backup into a keyed destination | unknown. No backup API or VACUUM INTO use in repo. open_database (database.rs:19-30) sets raw key via PRAGMA key. SQLCipher backup requires destination keyed identically. | crates/rentbook-vault/src/database.rs | Back up into a dot-prefixed temp file opened via open_database(dest,&master.db_key()), read bytes, delete on every path; test copy unreadable with wrong key (WrongDatabaseKey) and readable with right key. |
| needs: vault.rs lifecycle API and profile layout | present. KEYFILE_NAME=rentbook.keyfile, DATABASE_NAME=rentbook.db (vault.rs:25-26). begin_setup (:197), confirm_setup_with(&PendingSetup, words, extra) (:236), unlock_with_password_with(dir,pw,extra) (:277), unlock_with_recovery_words_with (:296). UnlockedVault private dir, master, conn, currency, clock (:72-79); connection()/connection_mut() (:133-139), installation_currency(), change_password (:145-159), lock (:120). Setup writes DB temp, renames, writes keyfile last (:246-259); 'set up once keyfile exists' (:4). | crates/rentbook-vault/src/vault.rs | Export = method on UnlockedVault (vault.rs or new snapshot module with pub(crate) access). Import copies confirm_setup ordering: all checks in memory, DB temp+rename, keyfile last; unlock_*_with then opens it unchanged. |
| needs: 'profile already exists' check | present. vault.rs:307-315 private ensure_empty_profile -> AlreadySetUp (keyfile) or LeftoverDatabase (db); ignores dot temp files (setup_and_unlock.rs:156). Rechecked before rename (vault.rs:244). | crates/rentbook-vault/src/vault.rs | Reuse ensure_empty_profile for import refusal; recheck before rename; decide whether import creates a missing dir (setup does not). |
| needs: settings table and installationId | present (table) / missing (installationId). settings key/value table (0001_init.sql:6-9); settings.rs:8-33 stores only installation_currency; missing -> CorruptSettings. | crates/rentbook-vault/src/settings.rs | Add 'installation_id' settings row: written at setup in build_database (vault.rs:330-340), INSERT OR IGNORE lazily on unlock for older profiles; OsRng 16 bytes hex. Travels inside the DB copy. |
| conflict: adding a vault migration for installationId | LATEST_SCHEMA_VERSION=1 (migrations/mod.rs:28); validate_extra (:52-63) requires caller migrations above it; store uses versions 2 and 3. A vault 0002 collides -> InvalidMigrationList. | crates/rentbook-vault/src/migrations/mod.rs | No vault schema migration for installationId; use the settings row. |
| needs: schema version recording and newer-schema detection (INV-S5) | present. schema_migrations(version, applied_at) (0001_init.sql:1-4); private apply computes supported = last of vault+extra, returns SchemaTooNew{found,supported} (migrations/mod.rs:65-72); applied_versions private (:87). lib.rs:25 re-exports run_migrations(_with), Migration, LATEST_SCHEMA_VERSION. | crates/rentbook-vault/src/migrations/mod.rs | Add pub(crate) helpers: max applied version (manifest.schemaVersion) and supported-from-extra (import check). Import takes extra: &[Migration]; reuse SchemaTooNew before any write. Store tests pass rentbook_store::migrations(). |
| needs: VaultError variants | present. error.rs:5-48: WrongPassword, WrongRecoveryKey, WrongWordCount, UnknownRecoveryWord, BadRecoveryChecksum, MalformedWrappedKey, MalformedKeyfile, UnsupportedKeyfileVersion, InvalidKdfParams, WrongDatabaseKey, SchemaTooNew, InvalidMigrationList, EmptyPassword, AlreadySetUp, NotSetUp, NotConfirmed, LeftoverDatabase, MissingDatabase, CorruptSettings, Io, Sqlite; no variant may carry secrets. No snapshot variants. | crates/rentbook-vault/src/error.rs | Add MalformedSnapshot (bad magic/framing), UnsupportedSnapshotVersion, SnapshotTampered (AEAD fail), SnapshotDigestMismatch (sha/size). Reuse WrongPassword, WrongRecoveryKey, SchemaTooNew, AlreadySetUp, LeftoverDatabase. |
| needs: wall-clock source for createdAt | missing. Only ActivityClock (Instant, activity_clock.rs:9-11) + FakeActivityClock; no time dep, no SystemTime; core Clock deliberately not widened (activity_clock.rs:1-4). | crates/rentbook-vault/src/activity_clock.rs | createdAt passed in by the caller (unix seconds i64) — no new dependency. |
| needs: rand / OsRng | present. rand_core OsRng used keys.rs:26-30 (private random_bytes), vault.rs:11/:323, keyfile.rs:25/:186. | crates/rentbook-vault/src/keys.rs | Nonce and installation id from OsRng. |
| needs: test helpers and dev-dependencies | present. Vault dev-deps proptest =1.12.0, tempfile =3.27.0; store dev-deps tempfile + rentbook-core test-support, no proptest. Vault tests: TempDir + begin_setup/confirm_setup + Argon2Params::insecure_for_tests() (password_change.rs:15-31, setup_and_unlock.rs:18-31); setup_and_unlock.rs:42 snapshot(dir)->BTreeMap of bytes for 'nothing changed'. Store tests/unit_of_work_contract.rs:23-35 open_vault() with migrations(); :79-131 seeds invented Lease + LeaseLedger via SqliteUnitOfWork, lock/unlock, compares via repositories' get. | crates/rentbook-store/tests/unit_of_work_contract.rs | Store round-trip test copies open_vault and seeding; vault tests reuse snapshot() for refusal-leaves-target-unchanged; proptest only in vault. |
| needs: INV-S numbering | present. Highest is inv_s10; decisions.md records S1–S10. | docs/roadmaps/rentbook/decisions.md | New invariants start at INV-S11; tests inv_s11_… (g10). |
| needs: horizon 5 blocker to close | present. blockers.md: '2026-12-06 \| horizon 5 \| Slice 1 criterion 'old export still opens after password change' is unproven until encrypted export/import exists'. | docs/roadmaps/rentbook/blockers.md | Mark resolved at horizon close, pointing to the new test ids. |
| guard g3: forbid(unsafe_code) in rentbook-vault | lib.rs:5 forbid(unsafe_code); rusqlite::backup::Backup is safe. | crates/rentbook-vault/src/lib.rs | Use safe Backup::new + run_to_completion only. |
| guard g5: exact dependency pins | All vault/store deps use '='. | crates/rentbook-vault/Cargo.toml | rusqlite stays =0.43.0 with backup feature added; any new crate pinned. |
| guard g8: vault never knows leases | lib.rs:3-4; migrations opaque SQL (migrations/mod.rs:7-9). | crates/rentbook-vault/src/lib.rs | Export/import handle opaque DB bytes and schema_migrations; lease/ledger equality only in rentbook-store tests. |
| guard g11: password change re-wraps only | change_password (vault.rs:145-159) uses Keyfile::with_new_password (keyfile.rs:61-74): fresh salt+password wrap, recovery wrap kept byte for byte; MK and DB unchanged (inv_s9_* password_change.rs:63-120). | crates/rentbook-vault/src/vault.rs | Body key = MK.backup_key(), never a KEK; header carries export-time salt+wraps; tests change the password between export and import and check old password + recovery open, new password does not. |
| guard g12: snapshot layout and online backup | No snapshot code and no VACUUM INTO yet. |  | Header = magic, formatVersion, salt, argon2Params, two wraps, nonce; AAD = exact header bytes; body = manifest + online-backup DB copy; inv_s test that export bytes contain no MK/subkeys/KEK/recovery key/password, modelled on keyfile.rs:231-253. |
| guard g6: build/test/clippy/fmt green | Three workspace members; compile_fail doc-tests vault.rs:59-71, 173-177. | Cargo.toml | Each phase keeps all four gates green; do not expose MasterKey/connection in ways breaking the compile_fail doc-tests. |
| guard g10: id-named tests plus proptest | inv_s<n>_ naming; proptest in keys.rs:406-421, keyfile.rs:336-354 (32 cases). | crates/rentbook-vault/src/keyfile.rs | Proptest header serialize/parse round-trip and single-byte flip -> typed error; insecure params, limited cases; invented fixtures. |
| needs: import secret parameter shape | unknown. Unlocks take &str password and &str words via RecoveryKey::from_words (recovery_words.rs:47). | crates/rentbook-vault/src/recovery_words.rs | Mirror: import_with_password_with(dir,file,pw,extra) and import_with_recovery_words_with(dir,file,words,extra) plus plain variants. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | rentbook-core's normal deps are only thiserror 2 and time 0.3 (default-features = false); no Tauri, SQLite, network or crypto deps; proptest and time macros are dev-only. | always | crates/rentbook-core/Cargo.toml; vision.md; crates/rentbook-core/src/lib.rs | all (repo-wide) |
| g2 | #![forbid(unsafe_code)] in rentbook-core. | on compile | crates/rentbook-core/src/lib.rs | all (repo-wide) |
| g3 | #![forbid(unsafe_code)] in rentbook-vault. | on compile | crates/rentbook-vault/src/lib.rs | 1, 2, 3, 4 |
| g4 | #![forbid(unsafe_code)] in rentbook-store. | on compile | crates/rentbook-store/src/lib.rs | 5 |
| g5 | rentbook-vault and rentbook-store pin every dependency with exact '=' versions. | always | crates/rentbook-vault/Cargo.toml; crates/rentbook-store/Cargo.toml; decisions.md | 1, 2, 3, 4, 5 |
| g6 | cargo build, cargo test --workspace, clippy -D warnings and fmt --check must pass on a clean checkout. | always | docs/roadmaps/rentbook/vision.md | 1, 2, 3, 4, 5 |
| g7 | Domain events synchronous inside the command's SQLite transaction; one SQLite file; tables prefixed per module; migrations via one code path; backstop unique indexes one_active_lease_per_unit and one_rent_charge_per_period. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 (D10), §11 | all (repo-wide) |
| g8 | Only infrastructure (rentbook-store) touches SQLite tables; rentbook-core never depends on vault or store; the vault never knows leases; cross-module refs by ID. | always | spec §5; crates/rentbook-store/src/lib.rs; crates/rentbook-vault/src/lib.rs:3-4 | 1, 3, 4, 5 |
| g9 | Money stored as integer minor units plus currency code, no floats; time from an injected Clock. | always | spec §5, §11 | 5 |
| g10 | Every in-scope invariant has a unit test whose name starts with its INV id, plus proptest properties; invented fixtures only. | always | docs/roadmaps/rentbook/decisions.md | 1, 2, 3, 4, 5 |
| g11 | SQLCipher opened with the raw derived 'db' key; password change re-wraps MK only, nothing re-encrypted, old backups stay readable; auto-lock closes the connection and zeroes keys. | always | spec §9 | 2, 3, 4, 5 |
| g12 | All data local and encrypted at rest, backups included; one immutable installation currency; snapshot = plaintext header (magic, formatVersion, salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK), nonce) + XChaCha20-Poly1305(backupKey, AAD = header) over manifest + DB copy taken with the SQLite online backup API, never VACUUM INTO. | always | spec §3 (C2), §10, §15 | 2, 3, 4 |
| g13 | UI never computes balances or touches keys; persistence lives in Rust. | always | docs/adr/0001-tauri-rust-core.md | all (repo-wide) |
| g14 | No scheduled lease-expiry job. | always | docs/adr/0002-leases-never-end-automatically.md | all (repo-wide) |
| g15 | Push only on explicit user request; no phase pushes; commits follow 'Horizon NN — <title> (Rentbook, Slice 1 round N)'. | always | docs/roadmaps/rentbook/decisions.md | 1, 2, 3, 4, 5 |

## Out of Scope

- Import into a profile that already has a vault (replace, typed confirmation, safety copy, atomic swap) — user deferred to Slice 2 Drive restore.
- Same-installation restore using the already-unlocked MK — Slice 2.
- Google Drive upload, OAuth, keychain, opaque names, retention, backup on close, status panel — Slice 2.
- Foreign-newer warning (C7) and installationId comparison — only stored and carried here.
- Document blobs (encryption, HMAC addresses, upload/download, presence check) — no documents module exists.
- Tauri/React UI, commands, file pickers, Backup panel — no app crate yet; library operations proven by tests.
- Quarterly restore drill checklist — Slice 2 SRE rule.
- Snapshot compression — ruled out by spec D13.
- Changing installation currency or merging profiles — currency immutable, import never merges.
- Changing the password during import — existing change_password can be called after unlock.
- Formally closing Slice 2 tamper/newer-schema checklist items.
- Foreign-newer warning comparing installationId values: fails gate 2 (needed now).
- Document blob encryption and blob address checks: fails gate 1 — no documents module.
- Vault-local wall-clock trait for createdAt: fails gate 3 (speculative abstraction).
- Streaming/chunked AEAD for large exports: fails gate 3.
- Separate phase for the rusqlite 'backup' feature: fails gate 4 — folded into the export phase.

## Success Criteria

- All of the following hold on a clean checkout with cargo build, cargo test --workspace, clippy -D warnings and fmt --check green. (1) rentbook-vault exposes an export operation on an UnlockedVault that writes one snapshot file: plaintext header {magic, formatVersion, salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK), nonce}, then XChaCha20-Poly1305 under the HKDF 'backup' key, random nonce, AAD = exact header bytes, over manifest {schemaVersion, appVersion, installationId, createdAt, dbSha256, dbSize, blobAddresses: []} plus a DB copy taken with the SQLite online backup API (never VACUUM INTO); written atomically; no password, recovery key, MK or derived key in plaintext. (2) rentbook-vault exposes an import operation (profile dir + file + password or recovery words) that refuses with a typed error, touching nothing, when a keyfile or DB already exists; refuses with a typed error, creating no files, on wrong secret, bad magic, unknown formatVersion, failed AEAD tag, dbSha256/dbSize mismatch, or schemaVersion newer than the running app; otherwise writes the header's salt, argon2Params and both wraps as the new keyfile and the DB copy as the profile DB, so the existing unlock_*_with path opens it. (3) Id-named tests for new INV-S invariants after S10: export round-trip; old export opens after change_password with old password and recovery words; new password does not open the old export; import refuses non-empty profile; wrong secret or tampered header/body leaves target unchanged; newer schema rejected; export file holds no plaintext secret; proptest where meaningful. (4) A rentbook-store test seeds invented leases and ledgers via SqliteUnitOfWork, exports, imports into a fresh temp profile, unlocks, and shows restored aggregates and currency equal the originals, also via recovery key and after a password change on the source. (5) The horizon 5 blocker 'old export still opens after password change' is marked resolved.
- Add installation id row to vault settings: An installation_id settings row written at setup and backfilled on unlock, proven by the inv_s11_* tests in rentbook-vault.
- Add snapshot file format with encrypt and decrypt: A crate-private snapshot.rs module whose seal and parse_header/open_body round-trip the spec §10 layout and reject tampering, proven by the inv_s12_* tests and the proptest.
- Add encrypted export on an unlocked vault: A public UnlockedVault::export_to(file, created_at) that atomically writes a spec §10 export file, proven by the inv_s13_* tests in crates/rentbook-vault/tests/export.rs.
- Add import of export file into fresh profile: Public import_with_password(_with) and import_with_recovery_words(_with) in rentbook-vault restoring an export file into a fresh profile, proven by the inv_s14_* and inv_s15_* tests in crates/rentbook-vault/tests/import.rs.
- Test leases and ledgers survive export and import: crates/rentbook-store/tests/export_import_round_trip.rs passing under cargo test --workspace, showing restored leases, ledgers and currency equal the originals via password and recovery key, including after a source password change.

## Alignment Preview

One concern was raised: the header was planned to embed the whole keyfile, including its own RBKF tag, which differs from the spec §10 layout. The user chose to follow the spec exactly, so phases 2 and 4 now build the header from the keyfile's fields (salt, Argon2 params, two wraps) through new `Keyfile` accessors and `from_parts`. No redirect rounds were needed, and all seven closing assumptions were confirmed.

## Quality Gate

Full path, one iteration. Critic: pass, 0 blockers, 0 majors, 11 dimensions scored ≥ minScore. Blockers screened: 0 raised. No verification or healer call was needed. Five minor issues were fixed directly: decisions.md added to filesAffected of phases 1–4; the analysis assumption about the installation-id "forward migration" corrected to an unlock backfill; manifest `schema_version` typed i64 to match `schema_migrations` and `SchemaTooNew`; export tests that need crate-private items placed in a `#[cfg(test)]` module under src/; the import test comparing DB bytes moved to src/ for the same reason. Accepted debt: the phase-1 backfill only matters for dev profiles from horizons 5–7 (kept because it is cheap). Stage 4 citations: 28/28 confirmed by script.

## Cost

Agent calls: 7 of the stated 9–11 budget (memory brief, Stage 1 analysis, Stage 1.5 discovery, Stage 3 decomposition, Stage 3.4 concerns, Stage 4 rubrics, Stage 5 critic). Stage 3.5 was skipped because no phase was cut for size. No patch, verify or heal call was needed.

## Full analysis

**Domain shape:** technical — The objective is storage and crypto machinery (snapshot format, key wrapping, AEAD, SQLite backup) inside the lease-agnostic vault crate, not lease or money rules.

| Term | Meaning |
|---|---|
| export file (snapshot) | The single encrypted file in the spec §10 layout: plaintext header followed by AEAD ciphertext over the manifest plus a DB copy. |
| header | The plaintext, AEAD-authenticated prefix: magic, formatVersion, salt, argon2Params, password wrap and recovery wrap of MK, nonce. |
| manifest | Encrypted metadata {schemaVersion, appVersion, installationId, createdAt, dbSha256, dbSize, blobAddresses} describing the DB copy. |
| DB copy | A consistent SQLCipher copy of the live database taken with the SQLite online backup API under the unchanged 'db' key. |
| backup key | The HKDF-SHA256 'backup' subkey of the master key encrypting the snapshot body, derived per use, never stored. |
| fresh profile | A target directory with no keyfile and no database, the only place import may write. |
| import | Checking and decrypting an export file with the export-time password or recovery key, then writing its header wraps as the new keyfile and its DB copy as the profile database. |
| installationId | A random identifier of the installation, stored in settings and carried in the manifest. |

**Assumptions**
- confirmed: import goes only into a fresh, empty profile; refuses when a vault exists
- confirmed: export file uses the spec §10 snapshot layout exactly so Slice 2 reuses it
- confirmed: imported profile opens with the export-time password or the recovery key; header wraps become the new keyfile
- Export and import live in rentbook-vault and never learn about leases (g8); only the state-reproduced proof lives in rentbook-store tests.
- The concrete binary layout (byte order, length prefixes, magic, formatVersion = 1, argon2Params/wrap serialization, framing of manifest and DB copy) is fixed here, reusing Keyfile/WrappedKey encodings where possible.
- No installationId exists today; this horizon generates a random id stored in the settings table; an import keeps the source's id; older profiles get one via an INSERT OR IGNORE backfill on unlock; no migration.
- createdAt is injected (caller-supplied timestamp or a vault-local wall-clock trait with a test fake); neither core Clock nor ActivityClock is widened.
- schemaVersion = highest version in schema_migrations of the exported DB; newer = above the highest migration the import caller supplies (vault + store via *_with).
- appVersion = rentbook-vault CARGO_PKG_VERSION until an app crate exists.
- blobAddresses is always empty (no documents module), but the field is present and checked.
- The DB copy stays a SQLCipher file under the same MK-derived 'db' key; nothing is re-encrypted (g11).
- dbSha256 is over the DB copy bytes inside the payload, checked after decryption, before any write.
- Fresh profile = target dir with no keyfile and no DB (or not existing).
- New dependencies pinned with '=' (g5); invented fixtures only.

**Risks**
- Accidental re-encryption or a backup key not derived from MK silently breaks 'old export still opens' (g11); tests must change the password between export and import.
- Online backup into an unkeyed destination could yield a plaintext copy or one under another key; the copy must be verified unreadable without the 'db' key before encryption.
- Partial-failure leaks: writing the keyfile before every check passes leaves a broken profile (violates INV-S7 spirit); all checks first, then atomic writes.
- AAD not covering the exact serialized header bytes lets tampering go undetected.
- Decrypted payload, unwrapped MK and backup key must be zeroized; an MK held outside UnlockedVault weakens INV-S10.
- Two machines sharing one installationId after import confuses the Slice 2 foreign-newer warning; accepted, record the decision.
- Adding installationId to settings for existing profiles may clash with INV-S5 if the migration/lazy-write path is wrong.
- A careless wall clock for createdAt would break the decision not to widen core Clock.
- Whole-file in-memory AEAD is a scaling limit only if blobs were ever inline (they are not).
- Recovery-words import rebuilds a keyfile whose password wrap is still the old password's; tests must check both secrets work after import.
