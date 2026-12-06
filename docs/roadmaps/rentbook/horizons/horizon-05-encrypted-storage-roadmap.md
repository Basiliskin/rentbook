# Horizon 05 — Encrypted local storage: setup, unlock and recovery (Rentbook, Slice 1 round 5)

## 🎯 What are we trying to achieve?

Add a new Rust library, `crates/rentbook-vault`, that keeps Rentbook's data in an encrypted local database. A user sets it up once (choosing currency and password and saving 24 recovery words), unlocks it with the password or the words, can change the password without re-encrypting anything, and the vault locks itself after inactivity, wiping its keys. `rentbook-core` stays free of crypto and SQLite.

## 🧠 Why does this change need to happen?

Until now every lease and ledger lived in memory only. The spec (§9, §13 Slice 1) requires all data to be encrypted at rest, with a password plus an offline recovery key and no password reset. The core library may not take crypto or SQLite dependencies, so this work needs its own crate, which the future Tauri app will depend on. Saving leases and ledgers into the database is the next round.

## At a glance

- **Phases:** 6
- **Complexity:** Medium — new crate, native SQLCipher build, security-critical formats that become permanent
- **Main risk:** the vendored SQLCipher/OpenSSL build failing or slowing the `cargo` gate; and permanent formats (HKDF labels, keyfile layout, BIP39 words) being wrong, which would lose data later
- **Target:** spec §13 — password change does not re-encrypt the DB; recovery key unlocks without the password; auto-lock closes the DB and requires re-unlock; wrong password gives a clear error and loses nothing; setup requires confirming the recovery words
- **Testing focus:** byte-for-byte "nothing changed" checks, typed errors per failure, `inv_s1`–`inv_s10` invariant tests, proptest round-trips, fake-clock timeout boundaries

## Order of work

```
Phase 1 — Add vault crate, key hierarchy, recovery words
        ↓  (needs: Add vault crate, key hierarchy, recovery words)
Phase 2 — Add versioned keyfile with atomic writes
        ↓  (needs: Add vault crate, key hierarchy, recovery words)
Phase 3 — Add SQLCipher database open and migration runner
        ↓  (needs: Add versioned keyfile with atomic writes, Add SQLCipher database open and migration runner)
Phase 4 — Add two-step vault setup and unlock
        ↓  (needs: Add two-step vault setup and unlock, Add versioned keyfile with atomic writes)
Phase 5 — Add password change that re-wraps the key
        ↓  (needs: Add two-step vault setup and unlock)
Phase 6 — Add vault lock and inactivity timeout
```

```mermaid
graph TD
  vault_crate_key_hierarchy["Add vault crate, key hierarchy, recovery words (vault-crate-key-hierarchy)"]
  vault_keyfile_format["Add versioned keyfile with atomic writes (vault-keyfile-format)"]
  vault_sqlcipher_migrations["Add SQLCipher database open and migration runner (vault-sqlcipher-migrations)"]
  vault_setup_and_unlock["Add two-step vault setup and unlock (vault-setup-and-unlock)"]
  vault_password_change["Add password change that re-wraps the key (vault-password-change)"]
  vault_lock_and_inactivity["Add vault lock and inactivity timeout (vault-lock-and-inactivity)"]
  vault_crate_key_hierarchy --> vault_keyfile_format
  vault_crate_key_hierarchy --> vault_sqlcipher_migrations
  vault_keyfile_format --> vault_setup_and_unlock
  vault_sqlcipher_migrations --> vault_setup_and_unlock
  vault_setup_and_unlock --> vault_password_change
  vault_keyfile_format --> vault_password_change
  vault_setup_and_unlock --> vault_lock_and_inactivity
```

### Phase 1 — Add vault crate, key hierarchy, recovery words

Technical ID: `vault-crate-key-hierarchy` · rentbook-vault: key hierarchy · infrastructure · medium

**Goal** — Create crates/rentbook-vault, a new workspace library crate, that generates the random 256-bit master key (MK), derives the 'db', 'blobs' and 'backup' subkeys with HKDF-SHA256, derives the password key (KEK_pw) with Argon2id, wraps and unwraps MK with XChaCha20-Poly1305, and turns the 256-bit recovery key (KEK_rec) into 24 standard BIP39 English words and back. Everything in this phase is pure and in memory: no files, no database.

**Why** — Every later phase uses these keys: the keyfile stores MK wrapped under them, and the database is opened with the 'db' subkey. Building them first, with nothing on disk, lets the cryptography be tested alone. Adding every dependency now, including the SQLCipher build, also shows early whether the build works on a clean checkout. The recovery-word form belongs here because it is just another way to write KEK_rec, and its BIP39 test vectors protect words that users will keep on paper for years.

**Changes**

- Add "crates/rentbook-vault" to the workspace members in the root Cargo.toml. Give the new crate edition = "2021" and publish = false, matching rentbook-core, and do not touch rentbook-core/Cargo.toml.
- In the vault's Cargo.toml, pin exact versions of: rentbook-core (path = "../rentbook-core"), thiserror 2, argon2 0.5, hkdf + sha2 0.10, chacha20poly1305 0.10 (XChaCha20Poly1305), zeroize (with the derive feature), rand_core 0.6 with getrandom (OsRng, the version the AEAD crate re-exports), a BIP39 crate (MIT/Apache licence, default features off, entropy↔words only and no PBKDF2 seed step; or embed the official 2048-word English list), and rusqlite with features = ["bundled-sqlcipher-vendored-openssl"]. Add proptest and tempfile as dev-dependencies. Commit the updated Cargo.lock. The first fetch needs network access to crates.io, and the vendored OpenSSL build takes minutes.
- Put #![forbid(unsafe_code)] in crates/rentbook-vault/src/lib.rs, plus a doc comment saying that this crate owns crypto and SQLCipher and that rentbook-core must never depend on it.
- Add a thiserror VaultError enum in error.rs. It has distinct variants for the wrong secret (WrongPassword, WrongRecoveryKey), recovery-word problems (WrongWordCount, UnknownRecoveryWord, BadRecoveryChecksum), and wrapped io/rusqlite errors. Its Debug and Display output never contains key bytes, and later phases add their own variants.
- In keys.rs, add MasterKey::generate() (32 random bytes from OsRng) and three subkeys: db_key, blobs_key and backup_key, each HKDF-SHA256(MK) with the exact info strings "db", "blobs" and "backup". Document these strings as a permanent format. Hold every key in a ZeroizeOnDrop type (a type whose bytes are wiped when it is dropped) with a redacting Debug.
- In keys.rs, add Argon2Params with a production default at OWASP level (m=64 MiB, t=3, p=1) and a separate, clearly named cheap constructor for tests. Add derive_password_kek(password, salt, params) using Argon2id, RecoveryKey::generate() (32 random bytes), and wrap/unwrap of MK under any KEK with XChaCha20-Poly1305 and a random 24-byte nonce. Unwrapping with the wrong KEK returns a typed error.
- In recovery_words.rs, add RecoveryKey::to_words() -> [String; 24] and RecoveryKey::from_words(input). from_words ignores case and extra whitespace, and returns WrongWordCount, UnknownRecoveryWord or BadRecoveryChecksum.
- Add the inv_s* tests: inv_s1 (the three subkeys differ from each other and from MK, and the same MK always gives the same subkeys) and inv_s2 (the official BIP39 vectors pass, including all-zero entropy giving 'abandon'×23 + 'art'). Add proptest properties for word encode/decode round-trip and for wrap/unwrap round-trip. Use invented passwords only.
- In docs/roadmaps/rentbook/decisions.md, record that crypto and SQLCipher live in crates/rentbook-vault, which the future Tauri crate will depend on (this departs from spec §5's src-tauri/crypto). Record the INV-S series: S1 subkeys distinct/stable, S2 recovery words are standard BIP39, S3 the keyfile holds no plaintext secrets and is written atomically, S4 the database is unreadable without its key, S5 migrations are idempotent and a newer schema is rejected, S6 no unlock before setup confirmation, S7 a wrong secret changes nothing, S8 the installation currency is immutable, S9 a password change leaves the database and the recovery wrap unchanged, S10 lock wipes keys and blocks access. Tests are named inv_s<n>_….
- In GLOSSARY.md, add a '### Security and storage' group in the existing '**Term**:' + definition + '_Avoid_:' format, with Master key, Key-encryption key, Recovery key (_Avoid_: seed phrase, mnemonic, backup code) and Wrap / re-wrap.

**Files / areas**

- `Cargo.toml (workspace members)`
- `Cargo.lock`
- `crates/rentbook-vault/Cargo.toml (new)`
- `crates/rentbook-vault/src/lib.rs (new)`
- `crates/rentbook-vault/src/error.rs (new)`
- `crates/rentbook-vault/src/keys.rs (new)`
- `crates/rentbook-vault/src/recovery_words.rs (new)`
- `crates/rentbook-vault/tests/key_properties.rs (new)`
- `docs/roadmaps/rentbook/decisions.md`
- `GLOSSARY.md`

**How to verify**

- **HKDF labels and Argon2id parameters match the permanent format** — grep in crates/rentbook-vault/src/keys.rs finds the literal info strings "db", "blobs" and "backup" passed to HKDF-SHA256 expand, each exactly once
- **Key types wipe on drop and never print their bytes** — crates/rentbook-vault/src/lib.rs contains #![forbid(unsafe_code)]
- **Recovery words are standard BIP39 and parse leniently but strictly** — cargo test -p rentbook-vault inv_s2 passes and includes the all-zero 32-byte entropy vector producing 'abandon' x23 followed by 'art', plus at least one other official BIP39 256-bit vector
- **MK wrap/unwrap is authenticated and fails typed on the wrong KEK** — keys.rs uses chacha20poly1305::XChaCha20Poly1305 and draws the nonce from OsRng on every wrap (no constant nonce)
- **rentbook-core gains no dependency and the build is self-contained** — git diff --stat HEAD -- crates/rentbook-core/Cargo.toml is empty

**Done when** — The rentbook-vault crate's key-hierarchy API (keys.rs with recovery_words.rs): MK generation, HKDF subkeys, Argon2id KEK_pw, XChaCha20-Poly1305 wrap/unwrap and 24-word recovery-key encoding, covered by passing inv_s1/inv_s2 tests and proptest round-trips. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g1: only crates/rentbook-vault/Cargo.toml and the root members list change. rentbook-core/Cargo.toml is untouched, and `cargo tree -p rentbook-core -e normal` still shows only thiserror and time.
- g2: rentbook-core is not edited. The vault adds its own #![forbid(unsafe_code)] and uses zeroize instead of manual memset.
- g3: run cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check, and use the vendored-openssl feature so the build needs no system OpenSSL or SQLCipher.
- g5: use the exact HKDF labels, Argon2id with stored params and OWASP defaults, and a random 256-bit MK and KEK_rec.
- g6: XChaCha20-Poly1305 is the only AEAD, and nothing uses the network at runtime.
- g10: write inv_s1_*/inv_s2_* unit tests and proptest properties with invented data.
- g11: commit locally only, never push.

**Rollback** — Remove "crates/rentbook-vault" from the workspace members, delete the crate directory, revert Cargo.lock, and revert the decisions.md and GLOSSARY.md entries. rentbook-core is unaffected.

<details><summary>Reference — full rubric</summary>

#### HKDF labels and Argon2id parameters match the permanent format (`kdf-labels-and-params-exact`, minScore 7)

Subkeys are HKDF-SHA256 of MK with the exact info strings "db", "blobs", "backup", and the production Argon2Params default is Argon2id m=64 MiB, t=3, p=1, with the cheap test constructor impossible to mistake for the default. 10 = labels pinned by a known-answer test plus distinctness/stability tests; 8 = labels correct and inv_s1 passes; below 7 = any label, algorithm or default differs from the stated format.

Pass criteria:
- grep in crates/rentbook-vault/src/keys.rs finds the literal info strings "db", "blobs" and "backup" passed to HKDF-SHA256 expand, each exactly once
- Argon2Params::default() (or the production constructor) in keys.rs uses argon2::Algorithm::Argon2id with m_cost 65536 KiB, t_cost 3, p_cost 1; the test constructor has a name containing 'test' or 'insecure' and is not the Default impl
- cargo test -p rentbook-vault inv_s1 passes and includes a test asserting the three subkeys differ pairwise and from MK, and that deriving twice from the same MK yields identical bytes
- For a 10: a known-answer test derives the 'db' subkey from a fixed MK and compares it to a hard-coded hex value, so a later label change breaks the build

Failure examples:
- HKDF uses a salt or info like "rentbook-db" or "db-key" instead of exactly "db", silently changing the on-disk format later phases depend on
- Argon2 is configured as Argon2i or Argon2d because argon2::Argon2::default() was used without checking the algorithm, or m_cost is set to 64 (KiB) instead of 64 MiB
- inv_s1 only checks that db_key != blobs_key and never checks stability across two derivations

#### Key types wipe on drop and never print their bytes (`key-material-never-leaks`, minScore 7)

Every type holding MK, a subkey, KEK_pw or the recovery key implements ZeroizeOnDrop and a redacting Debug, VaultError Debug/Display contain no key bytes, and the crate has #![forbid(unsafe_code)]. 10 = a test formats each key type with {:?} and asserts no hex/byte content appears; 8 = derives and redacting impls present on all key types; below 7 = any key type derives plain Debug or Clone without zeroize.

Pass criteria:
- crates/rentbook-vault/src/lib.rs contains #![forbid(unsafe_code)]
- Each of MasterKey, RecoveryKey, the password KEK type and the db/blobs/backup subkey types derives or implements ZeroizeOnDrop (grep keys.rs for ZeroizeOnDrop next to each type)
- None of those types has #[derive(Debug)]; each has a manual Debug impl that prints a fixed placeholder such as "MasterKey(<redacted>)"
- A test formats a generated MasterKey and RecoveryKey with format!("{:?}", ..) and asserts the output does not contain the hex encoding of the key bytes

Failure examples:
- MasterKey derives Clone and Debug for convenience in tests, so a panic message or log prints the raw 32 bytes
- The KEK returned by derive_password_kek is a plain [u8; 32] that is never zeroized
- The password parameter is copied into a String that is not wrapped in Zeroizing

#### Recovery words are standard BIP39 and parse leniently but strictly (`recovery-words-bip39-correct`, minScore 7)

RecoveryKey::to_words/from_words implement the BIP39 English entropy<->mnemonic mapping for 256-bit entropy (no PBKDF2 seed step), with distinct typed errors for each malformed-input class. 10 = several official vectors plus every error variant and whitespace/case tolerance tested; 8 = all-zero vector and round-trip proptest pass and each error variant is reachable; below 7 = non-standard words or errors collapsed into one variant.

Pass criteria:
- cargo test -p rentbook-vault inv_s2 passes and includes the all-zero 32-byte entropy vector producing 'abandon' x23 followed by 'art', plus at least one other official BIP39 256-bit vector
- A proptest property in crates/rentbook-vault/tests/key_properties.rs round-trips arbitrary 32-byte entropy through to_words then from_words
- Tests show from_words("  ABANDON abandon ... ART ") (mixed case, extra spaces) succeeds, 23 or 25 words returns WrongWordCount, a non-list word returns UnknownRecoveryWord, and swapping the last word for another valid word returns BadRecoveryChecksum
- cargo tree -p rentbook-vault does not show a pbkdf2 dependency pulled in by the BIP39 crate (default features off)

Failure examples:
- from_words accepts 24 valid words without verifying the checksum bits, so a mistyped last word decodes to a different key and the user's paper backup silently fails
- Whitespace is split on ' ' only, so a tab or double space yields an empty token reported as UnknownRecoveryWord
- A typo in the last word maps to WrongRecoveryKey instead of BadRecoveryChecksum, giving the user a misleading message

#### MK wrap/unwrap is authenticated and fails typed on the wrong KEK (`wrap-unwrap-authenticated`, minScore 7)

Wrapping MK uses XChaCha20-Poly1305 with a fresh random 24-byte nonce per wrap; unwrapping with any other KEK or a tampered ciphertext returns a typed error, never garbage bytes or a panic. 10 = tamper, wrong-KEK and nonce-uniqueness all tested plus a round-trip proptest; 8 = round-trip proptest and wrong-KEK test; below 7 = fixed/zero nonce or panic on bad input.

Pass criteria:
- keys.rs uses chacha20poly1305::XChaCha20Poly1305 and draws the nonce from OsRng on every wrap (no constant nonce)
- A proptest property round-trips wrap then unwrap under the same KEK for arbitrary KEK bytes
- A test unwraps with a different KEK and asserts a typed VaultError variant; a test flipping one ciphertext byte also asserts a typed error
- A test wraps the same MK twice under the same KEK and asserts the two nonces (and ciphertexts) differ

Failure examples:
- The nonce is derived deterministically from the KEK, so re-wrapping on password change reuses a nonce
- unwrap uses .expect() on the AEAD decrypt result and panics on a wrong key instead of returning an error
- Only the wrong-KEK case is tested; a truncated wrapped blob panics on slice indexing

#### rentbook-core gains no dependency and the build is self-contained (`core-stays-crypto-free`, minScore 8)

Adding the vault crate leaves rentbook-core's manifest untouched and the SQLCipher build needs no system OpenSSL. 10 = all checks below hold on a clean checkout; 8 = all hold; below 7 = any core dependency change or a feature that requires system libraries. This is the one infra-correctness dimension that is cheap to verify and expensive to discover late.

Pass criteria:
- git diff --stat HEAD -- crates/rentbook-core/Cargo.toml is empty
- cargo tree -p rentbook-core -e normal --depth 1 lists only thiserror and time
- The root Cargo.toml members list contains both "crates/rentbook-core" and "crates/rentbook-vault"; crates/rentbook-vault/Cargo.toml has edition = "2021" and publish = false like rentbook-core
- crates/rentbook-vault/Cargo.toml enables rusqlite feature "bundled-sqlcipher-vendored-openssl" and Cargo.lock is committed with the new crates

Failure examples:
- rusqlite is added with feature "sqlcipher" (not bundled/vendored), so the build only works on a machine with libsqlcipher installed
- The vault crate is added as a dependency of rentbook-core to share the error type
- Cargo.lock is left out of the commit, so a clean checkout resolves different crypto crate versions

Healer hint: The most likely failure is the BIP39 crate pulling in default features (pbkdf2/rand) or skipping checksum validation; disable default features, validate the checksum explicitly, and pin the all-zero 'abandon...art' vector.

</details>

### Phase 2 — Add versioned keyfile with atomic writes

Technical ID: `vault-keyfile-format` · rentbook-vault: keyfile · infrastructure · small

**Goal** — Define the versioned on-disk keyfile holding exactly {version, salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK)}, with a parser, an atomic writer (temp file + fsync + rename), and functions that open MK from the keyfile with a password or with the recovery key.

**Why** — The keyfile is the only place MK survives between runs, and spec §9 offers no password reset. A half-written or badly parsed keyfile can therefore lose all data. Giving it its own phase lets the byte format, the atomic write and the 'no plaintext secrets' check be reviewed on their own before anything depends on them.

**Changes**

- Define Keyfile with a format version, a 16-byte salt, Argon2Params, and two wrapped-MK records (24-byte nonce + ciphertext), one for the password and one for the recovery key. Serialise to a fixed, documented binary layout (magic bytes + version) written by hand, with no serde.
- Add Keyfile::parse(bytes). It returns MalformedKeyfile for truncated or garbled input and UnsupportedKeyfileVersion for an unknown version, and these are different from WrongPassword and WrongRecoveryKey.
- Add Keyfile::write_atomic(path): write to a temp file in the same directory, fsync it, then rename it over the target, so a crash never leaves a half-written keyfile.
- Add Keyfile::seal(mk, password, recovery_key, params) and open_with_password / open_with_recovery_key, which return MK or the matching wrong-secret error.
- Add Keyfile::with_new_password(&mk, new_password, params). It returns a copy with a new salt and a new password wrap, and it keeps the recovery wrap byte-for-byte. Phase 4's password change uses it.
- Add inv_s3 tests: the serialised keyfile does not contain the bytes of MK, KEK_pw, KEK_rec, any subkey or the password, and a write that fails before the rename leaves any earlier keyfile intact. Add a proptest property for serialise→parse round-trip.
- Add a 'Keyfile' entry to GLOSSARY.md under '### Security and storage'.

**Files / areas**

- `crates/rentbook-vault/src/keyfile.rs (new)`
- `crates/rentbook-vault/src/error.rs`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/tests/keyfile.rs (new)`
- `GLOSSARY.md`

**How to verify**

- **Serialised keyfile contains no plaintext secret** — cargo test -p rentbook-vault inv_s3 passes and includes a test that seals a keyfile with an invented password, serialises it, and asserts the byte slice does not contain the bytes of MK, KEK_pw, the recovery key, each of the three subkeys, or the UTF-8 password
- **Keyfile writes are atomic and a failed write keeps the previous keyfile** — keyfile.rs write_atomic creates the temp file in path.parent() (not std::env::temp_dir()), calls sync_all() on it, and then std::fs::rename to the target
- **Parse errors are distinct from wrong-secret errors** — Tests show parse(&[]) and parse of a valid keyfile truncated by one byte both return MalformedKeyfile
- **with_new_password changes only the password part** — A test calls with_new_password and asserts the recovery wrap (nonce + ciphertext) bytes equal the original's and the salt differs

**Done when** — crates/rentbook-vault/src/keyfile.rs: a versioned keyfile that parses, writes atomically and opens MK with the password or the recovery key, with passing inv_s3 tests and a serialise/parse proptest. Every check under *How to verify* passes its bar.

**Depends on** — Add vault crate, key hierarchy, recovery words

**Guards**

- g3: the full cargo gate passes, and test code is clippy-clean.
- g5: the keyfile holds exactly {salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK)}, and re-wrap touches only the password part.
- g10: write inv_s3_* tests and a round-trip proptest with invented passwords.
- g11: commit locally only, never push.

**Rollback** — Nothing has been released yet, so revert the module. Once any real keyfile exists, change the format only by bumping its version and keeping a parser for the old version.

<details><summary>Reference — full rubric</summary>

#### Serialised keyfile contains no plaintext secret (`keyfile-no-plaintext-secrets`, minScore 8)

The keyfile bytes hold exactly magic + version + salt + Argon2 params + two (nonce, ciphertext) wraps, and no plaintext MK, KEK_pw, KEK_rec, subkey or password appears in them. 10 = inv_s3 scans for every secret class and the layout is documented byte-by-byte in a doc comment; 8 = inv_s3 covers MK, both KEKs and the password; below 7 = any secret class unchecked or a field beyond the spec's list stored.

Pass criteria:
- cargo test -p rentbook-vault inv_s3 passes and includes a test that seals a keyfile with an invented password, serialises it, and asserts the byte slice does not contain the bytes of MK, KEK_pw, the recovery key, each of the three subkeys, or the UTF-8 password
- keyfile.rs has a doc comment giving the binary layout (offsets/lengths of magic, version, salt, Argon2 m/t/p, and each nonce + ciphertext) and the serialiser writes fields in that order
- The Keyfile struct has no field other than version, salt, argon2 params, password wrap and recovery wrap (no cached hash of the password, no currency, no plaintext key)

Failure examples:
- The test only checks MK is absent but the recovery key is stored as a 'hint' field for convenience
- A password verifier hash (e.g. SHA-256 of the password) is added to give faster WrongPassword detection, creating an offline-cracking target
- Argon2 params are not stored, so a future default change makes every existing keyfile unopenable

#### Keyfile writes are atomic and a failed write keeps the previous keyfile (`atomic-write-preserves-old`, minScore 8)

write_atomic writes a temp file in the same directory, fsyncs it, then renames it over the target, so the target is always either the complete old keyfile or the complete new one. 10 = failure-before-rename test plus same-directory temp and fsync visible in code, plus directory fsync; 8 = temp + fsync + rename and the failure test; below 7 = direct write/truncate of the target.

Pass criteria:
- keyfile.rs write_atomic creates the temp file in path.parent() (not std::env::temp_dir()), calls sync_all() on it, and then std::fs::rename to the target
- An inv_s3 test writes keyfile A, then triggers a write of keyfile B that fails before the rename (e.g. via an injected failure hook or a read-only temp target), and asserts the file at the path still parses as A byte-for-byte
- After a successful write_atomic no temp file remains in the directory (test lists the TempDir entries)

Failure examples:
- The temp file is created in /tmp and renamed across filesystems, which fails with EXDEV or degrades to copy-and-delete
- std::fs::write(path, bytes) is used directly, so a crash mid-write leaves a truncated keyfile and the vault can never be opened
- A failed write leaves an orphaned '.keyfile.tmp' that a later parse mistakes for the real keyfile

#### Parse errors are distinct from wrong-secret errors (`parse-errors-distinct`, minScore 7)

Keyfile::parse returns MalformedKeyfile for truncated/garbled bytes and UnsupportedKeyfileVersion for an unknown version, never panics, and these never surface as WrongPassword/WrongRecoveryKey. 10 = every truncation length tested by proptest; 8 = truncation, bad magic and unknown version each tested; below 7 = a panic on short input or a corrupt file reported as a wrong password.

Pass criteria:
- Tests show parse(&[]) and parse of a valid keyfile truncated by one byte both return MalformedKeyfile
- A test bumps the version byte to an unknown value and gets UnsupportedKeyfileVersion
- A proptest property: for any prefix length of a valid serialised keyfile shorter than the full length, parse returns Err and does not panic
- A proptest property round-trips seal -> serialise -> parse -> open_with_password yielding the same MK bytes

Failure examples:
- Parsing uses bytes[16..32] slicing without length checks and panics on a 10-byte file
- A corrupted ciphertext region parses fine and then open_with_password reports WrongPassword, telling the user their correct password is wrong
- Trailing extra bytes after the last field are silently accepted

#### with_new_password changes only the password part (`rewrap-keeps-recovery-wrap`, minScore 8)

Keyfile::with_new_password returns a keyfile whose recovery wrap bytes are byte-for-byte identical to the original, with a fresh salt and password wrap that opens to the same MK. This underpins the acceptance criterion 'Password change does not re-encrypt the DB'. 10 = byte-equality and new-salt asserted and old password rejected on the new keyfile; 8 = recovery-wrap equality and new password opens same MK; below 7 = the recovery wrap is regenerated.

Pass criteria:
- A test calls with_new_password and asserts the recovery wrap (nonce + ciphertext) bytes equal the original's and the salt differs
- On the returned keyfile, open_with_password(new) returns MK equal to the original MK, open_with_password(old) returns WrongPassword, and open_with_recovery_key returns the same MK

Failure examples:
- with_new_password calls seal() again, regenerating the recovery wrap with a new nonce, so a byte-level 'unchanged' check in phase 4 fails
- The salt is reused from the old keyfile, so KEK_pw derivation for the new password is not independent

Healer hint: The likeliest failure is a non-atomic or cross-directory temp-file write, or parse slicing without bounds checks; create the temp file in path.parent(), sync_all before rename, and check every length before slicing.

</details>

### Phase 3 — Add SQLCipher database open and migration runner

Technical ID: `vault-sqlcipher-migrations` · rentbook-vault: encrypted database · infrastructure · medium

**Goal** — Open the SQLCipher database with the raw HKDF 'db' subkey (PRAGMA key = "x'…'", which skips SQLCipher's own password-based key derivation), and run one public migration runner. The runner applies numbered migrations once each, records them in schema_migrations, and rejects a schema newer than the code knows. Migration 1 creates schema_migrations and settings.

**Why** — Setup and unlock both need an encrypted database that is opened and brought up to date the same way every time. Spec §11 also requires restore to reuse this exact code path later. This is the riskiest infrastructure piece (the native SQLCipher build and key handling), so it gets its own reviewable phase.

**Changes**

- Add open_database(path, &DbKey) -> rusqlite::Connection. It builds the hex PRAGMA key string inside Zeroizing<String> (a string wiped when dropped), runs it as the first statement, then confirms the key with a read of sqlite_master. A wrong key returns a typed error.
- Add pub fn run_migrations(conn: &mut Connection) -> Result<(), VaultError>. It applies an ordered, embedded list of numbered migrations (include_str!), each inside its own transaction, records each version in schema_migrations, skips versions already applied, and returns SchemaTooNew when the highest recorded version is above the code's latest.
- Write migration 0001_init.sql, which creates only schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT) and settings(key TEXT PRIMARY KEY, value TEXT NOT NULL).
- Add an inv_s4 test: the database file written with a key does not start with the 'SQLite format 3' header, and opening it with no key or a different key fails.
- Add inv_s5 tests: running migrations twice leaves exactly one row per version, and a database with a fake higher version row is rejected with SchemaTooNew.

**Files / areas**

- `crates/rentbook-vault/src/database.rs (new)`
- `crates/rentbook-vault/src/migrations/mod.rs (new)`
- `crates/rentbook-vault/src/migrations/0001_init.sql (new)`
- `crates/rentbook-vault/src/error.rs`
- `crates/rentbook-vault/tests/database.rs (new)`

**How to verify**

- **Database opens with the raw subkey and verifies it** — database.rs builds the pragma as x'..' hex of the DbKey bytes inside zeroize::Zeroizing<String> and executes it before any other statement on the connection
- **Migration runner is idempotent, transactional and rejects newer schemas** — cargo test -p rentbook-vault inv_s5 passes: running run_migrations twice on a fresh database leaves exactly one schema_migrations row per version (SELECT COUNT(*) equals the number of embedded migrations)
- **One public migration entry point with a minimal first migration** — crates/rentbook-vault/src/migrations/0001_init.sql contains exactly two CREATE TABLE statements: schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT) and settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)

**Done when** — crates/rentbook-vault/src/database.rs with its migrations folder: a raw-key SQLCipher open plus a single public run_migrations entry point whose first migration creates schema_migrations and settings, with passing inv_s4/inv_s5 tests. Every check under *How to verify* passes its bar.

**Depends on** — Add vault crate, key hierarchy, recovery words

**Guards**

- g3: the full cargo gate passes, and the first build of vendored OpenSSL is slow but needs no system libraries.
- g5: SQLCipher is opened with the raw derived key (PRAGMA key = "x'…'"), not a passphrase.
- g7: only the vault infrastructure crate touches SQLite, and rentbook-core is untouched.
- g8: one public migration code path that restore can call later. It creates only schema_migrations and settings, and leasing_* and billing_* tables wait for the next horizon.
- g10: write inv_s4_*/inv_s5_* tests with invented data.
- g11: commit locally only, never push.

**Rollback** — Revert the module. Once a real database exists, never edit 0001_init.sql. Fix forward with a new numbered migration.

<details><summary>Reference — full rubric</summary>

#### Database opens with the raw subkey and verifies it (`raw-key-open-verified`, minScore 8)

open_database runs PRAGMA key = "x'<64 hex>'" built from the 'db' subkey as the first statement, inside a Zeroizing string, then reads sqlite_master so a wrong key fails at open with a typed error. 10 = also asserts the hex string is zeroized and no passphrase KDF path exists; 8 = raw-key form, first statement, verification read and typed wrong-key error all present; below 7 = passphrase form or wrong key only detected on first real query.

Pass criteria:
- database.rs builds the pragma as x'..' hex of the DbKey bytes inside zeroize::Zeroizing<String> and executes it before any other statement on the connection
- open_database executes a SELECT against sqlite_master after setting the key, and maps the resulting 'file is not a database' error to a typed VaultError variant (not a raw rusqlite error string)
- cargo test -p rentbook-vault inv_s4 passes: the database file's first 16 bytes are not "SQLite format 3\0", opening with a different DbKey returns the typed error, and opening it with plain rusqlite::Connection::open plus a query fails

Failure examples:
- The key is passed as PRAGMA key = '<hex>' without the x prefix, so SQLCipher runs PBKDF2 over the hex text as a passphrase
- open_database returns Ok for a wrong key because SQLCipher defers key checking until the first read, and the error appears later inside run_migrations
- The hex key String is created with format! and never zeroized

#### Migration runner is idempotent, transactional and rejects newer schemas (`migrations-idempotent-and-guarded`, minScore 8)

run_migrations applies each embedded numbered migration once in its own transaction, records it in schema_migrations, skips applied versions, and returns SchemaTooNew when the stored max version exceeds the code's latest. 10 = also proves a failing migration rolls back without recording its version; 8 = idempotency and SchemaTooNew tests pass; below 7 = migrations re-run or a newer schema is silently accepted.

Pass criteria:
- cargo test -p rentbook-vault inv_s5 passes: running run_migrations twice on a fresh database leaves exactly one schema_migrations row per version (SELECT COUNT(*) equals the number of embedded migrations)
- A test inserts a schema_migrations row with version = latest + 1 and asserts run_migrations returns VaultError::SchemaTooNew and leaves the database unchanged
- Each migration and its schema_migrations insert execute inside one rusqlite Transaction (visible in migrations/mod.rs)
- For a 10: a test with a deliberately failing migration shows its version is not recorded and its partial DDL is rolled back
- run_migrations detects a fresh database by checking sqlite_master for the schema_migrations table, never by ignoring a query error; a test shows a wrongly keyed connection makes run_migrations return an error, not Ok

Failure examples:
- The runner checks 'table exists' instead of schema_migrations and re-applies a migration whose CREATE TABLE has IF NOT EXISTS, hiding the bug until migration 2 adds an ALTER
- The runner treats a missing schema_migrations table as version 0 by swallowing any query error, including a wrong-key or I/O error, so a corrupt or wrongly keyed database is 'migrated' instead of rejected
- The version row is inserted after commit, so a crash between them re-runs the migration

#### One public migration entry point with a minimal first migration (`single-public-migration-path`, minScore 7)

run_migrations is the only public way to change schema (restore will reuse it), migrations are embedded with include_str!, and 0001_init.sql creates only schema_migrations and settings with the stated columns. 10 = all below hold and a test lists sqlite_master tables after migration; 8 = all below hold; below 7 = extra tables or a second schema-changing public function.

Pass criteria:
- crates/rentbook-vault/src/migrations/0001_init.sql contains exactly two CREATE TABLE statements: schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT) and settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)
- grep -rn 'pub fn' crates/rentbook-vault/src/migrations/ shows run_migrations as the only public function, and migrations are loaded via include_str!
- No leasing_* or billing_* table appears in any .sql file under crates/rentbook-vault/src/migrations/
- For a 10: a test reads sqlite_master after migrating and asserts the user tables are exactly {schema_migrations, settings}

Failure examples:
- Migrations are read from a runtime path relative to the working directory, so they are missing when the app runs from another folder
- open_database also runs CREATE TABLE IF NOT EXISTS settings itself, creating a second schema path restore would not share
- settings.value is declared nullable

Healer hint: The likeliest failure is a wrong key not failing until migrations run (or the pragma lacking the x'..' form); execute PRAGMA key with x'<hex>' first and immediately SELECT count(*) FROM sqlite_master, mapping the error to a typed VaultError.

</details>

### Phase 4 — Add two-step vault setup and unlock

Technical ID: `vault-setup-and-unlock` · rentbook-vault: vault lifecycle · application · medium

**Goal** — Add the Vault API over a caller-given profile directory. begin_setup(dir, currency, password) returns a PendingSetup holding the 24 recovery words and writes nothing. confirm_setup(pending, retyped words) creates the database, runs migrations, stores the installation currency in settings, writes the keyfile last, and returns an UnlockedVault. unlock_with_password and unlock_with_recovery_words open an existing vault. Wrong secrets return typed errors and change nothing on disk.

**Why** — This is the first point where the pieces become something the future app can use: a user can create an encrypted vault and open it again. The library cannot show the recovery words on screen, so the two-step API is how it enforces spec §9's rule that the recovery key is shown and its saving confirmed before setup finishes. The installation currency is stored here because spec C6/D14 fixes it at setup, forever.

**Changes**

- Add begin_setup(dir, currency: rentbook_core::shared::Currency, password, params) -> PendingSetup. It returns AlreadySetUp when a keyfile already exists in dir, rejects an empty password, and generates MK and the recovery key in memory only. The caller builds Currency with Currency::new, so lowercase codes like "ils" are rejected and never normalised.
- Add confirm_setup(pending, typed_words). All 24 words must match, with case and extra spaces ignored, or it returns NotConfirmed and writes nothing. On success it opens and migrates the database with the 'db' subkey, inserts the currency into settings as currency.as_str(), and writes the keyfile atomically as the very last step, so a vault counts as set up only when its keyfile exists. It builds the new database under a temporary file name in dir and renames it into place just before writing the keyfile, so an interrupted confirm leaves only an obviously temporary file; it never deletes an existing database file (if a database exists without a keyfile it refuses with a typed LeftoverDatabase error).
- Add settings.rs with insert-only write_installation_currency and read_installation_currency. Reading maps a bad stored value to CorruptSettings, and the public API has no function to change the currency.
- Add UnlockedVault, which owns MK, the subkeys and the rusqlite::Connection. It lends the connection only through &self/&mut self borrows and exposes installation_currency(). Add unlock_with_password(dir, password) and unlock_with_recovery_words(dir, words), which return UnlockedVault or WrongPassword / WrongRecoveryKey / word errors.
- Add inv_s6 tests: no unlock path succeeds after begin_setup without confirm_setup, and no keyfile or database exists afterwards. Add inv_s7 tests: a wrong password or wrong words leave the keyfile and database byte-for-byte unchanged, and the right secret still unlocks afterwards. Add inv_s8 tests: the currency read back after unlock equals the one given at setup. Use cheap Argon2 params and tempfile::TempDir.
- Add a 'Vault (Locked / Unlocked)' entry to GLOSSARY.md under '### Security and storage'.
- confirm_setup takes &PendingSetup, so a NotConfirmed typo can be retried with the same 24 words; add a NotSetUp VaultError variant returned by both unlock functions when dir has no keyfile

**Files / areas**

- `crates/rentbook-vault/src/vault.rs (new)`
- `crates/rentbook-vault/src/settings.rs (new)`
- `crates/rentbook-vault/src/error.rs`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/tests/setup_and_unlock.rs (new)`
- `GLOSSARY.md`

**How to verify**

- **Setup MUST show the recovery key and require confirmation it was saved** — PendingSetup exposes the 24 recovery words (e.g. recovery_words() -> &[String; 24]) and begin_setup creates no file in dir (test lists dir entries after begin_setup: empty)
- **Wrong master password gives a clear error and loses no data** — cargo test -p rentbook-vault inv_s7 passes: the test reads the keyfile and database bytes, calls unlock_with_password with a wrong invented password, asserts Err(VaultError::WrongPassword), re-reads both files and asserts byte equality, then unlocks with the right password
- **Recovery key unlocks when password is unknown** — unlock_with_recovery_words's signature has no password parameter
- **Installation currency is stored once, read back exactly, and cannot be changed** — cargo test -p rentbook-vault inv_s8 passes: setup with Currency::new("ILS"), unlock by password and by recovery words, installation_currency() == Currency::new("ILS") both times
- **Vault API keeps crypto and SQL inside the crate and leaves core untouched** — git diff HEAD -- crates/rentbook-core/ shows no change made by this phase

**Done when** — crates/rentbook-vault/src/vault.rs: a working setup→confirm→unlock API (password and recovery words) that stores the immutable installation currency, with passing inv_s6/inv_s7/inv_s8 integration tests. Every check under *How to verify* passes its bar.

**Depends on** — Add versioned keyfile with atomic writes, Add SQLCipher database open and migration runner

**Guards**

- g1: the vault uses rentbook-core's Currency through its path dependency, and rentbook-core is not edited.
- g3: the full cargo gate passes.
- g4: keys stay inside Rust types that never print their bytes, and no UI is involved.
- g5: setup returns the recovery key and needs confirmation before anything is saved, with no password reset path.
- g6: one currency per installation, chosen at setup and immutable (no update API), and everything stays local.
- g8: settings holds the installation currency, and migrations run through the single run_migrations path on setup and unlock.
- g9: currency is stored as its code text, with no floats anywhere.
- g10: write inv_s6_*/inv_s7_*/inv_s8_* tests with invented passwords and data.
- g11: commit locally only, never push.

<details><summary>Reference — full rubric</summary>

#### Setup MUST show the recovery key and require confirmation it was saved (`setup-requires-recovery-confirmation`, minScore 8)

Caller-supplied acceptance criterion, verbatim: 'Setup MUST show the recovery key and require confirmation it was saved.' begin_setup returns the 24 words and writes nothing; only confirm_setup with all 24 words retyped correctly writes anything, and the keyfile is written last. 10 = also proves an interrupted confirm leaves only an obviously temporary file and a leftover database is refused, not deleted; 8 = inv_s6 plus wrong-words-writes-nothing tests pass; below 7 = any file written before confirmation or partial word matching accepted.

Pass criteria:
- PendingSetup exposes the 24 recovery words (e.g. recovery_words() -> &[String; 24]) and begin_setup creates no file in dir (test lists dir entries after begin_setup: empty)
- cargo test -p rentbook-vault inv_s6 passes: after begin_setup without confirm_setup, unlock_with_password and unlock_with_recovery_words both fail, and neither a keyfile nor a database exists in dir
- A test calls confirm_setup with 23 correct words and one wrong word and gets NotConfirmed, and dir is still empty afterwards; the same words with different case and extra spaces are accepted
- In vault.rs confirm_setup the keyfile write_atomic call is the last filesystem operation, after the database rename; a test with a pre-existing database file and no keyfile gets LeftoverDatabase and the file is still present

Failure examples:
- confirm_setup only checks a sample of 3 words (a common UX pattern), so the library no longer guarantees all 24 were saved
- begin_setup creates the database early 'to fail fast', so an abandoned setup leaves a database that the next begin_setup trips over
- On NotConfirmed the half-built temp database is left behind under the final database name
- A leftover database without a keyfile is deleted to let setup proceed, destroying data from an interrupted earlier setup

#### Wrong master password gives a clear error and loses no data (`wrong-secret-no-data-loss`, minScore 8)

Caller-supplied acceptance criterion: 'Wrong master password -> clear error, no data loss.' A wrong password returns WrongPassword (wrong words return WrongRecoveryKey or a word error), keyfile and database are byte-for-byte unchanged, and the right secret still unlocks afterwards. 10 = repeated wrong attempts also covered and the error Display text names the cause; 8 = inv_s7 passes for both password and words; below 7 = a wrong password reported as corruption, or any file touched on failure.

Pass criteria:
- cargo test -p rentbook-vault inv_s7 passes: the test reads the keyfile and database bytes, calls unlock_with_password with a wrong invented password, asserts Err(VaultError::WrongPassword), re-reads both files and asserts byte equality, then unlocks with the right password
- The same test shape exists for unlock_with_recovery_words with a valid-checksum but different 24-word phrase, asserting WrongRecoveryKey
- format!("{}", VaultError::WrongPassword) is a human-readable sentence about the password (not 'decryption failed' or an AEAD error string)
- unlock_with_password on a dir with no keyfile returns a distinct 'not set up' error, not WrongPassword

Failure examples:
- Unlock opens the database (which runs migrations and may write a WAL/-journal file) before unwrapping MK, so a wrong password still modifies the directory
- The AEAD error from unwrap is mapped to MalformedKeyfile, telling the user their vault is corrupt when they only mistyped
- The test compares only file sizes or modification times, not bytes

#### Recovery key unlocks when password is unknown (`recovery-unlocks-without-password`, minScore 8)

Caller-supplied acceptance criterion: 'Recovery key unlocks when password is unknown.' unlock_with_recovery_words takes only dir and the typed 24 words, needs no password, and yields an UnlockedVault with working database access. 10 = also tolerant of case/whitespace and proven to read data written during setup; 8 = a test unlocks by words alone and reads installation_currency; below 7 = the recovery path needs the password or opens only the keyfile.

Pass criteria:
- unlock_with_recovery_words's signature has no password parameter
- A test completes setup, drops the vault, then unlocks with only the 24 words (uppercased and with doubled spaces) and reads installation_currency() equal to the setup currency
- Words from a different vault return WrongRecoveryKey, and a malformed phrase returns WrongWordCount / UnknownRecoveryWord / BadRecoveryChecksum

Failure examples:
- The recovery path unwraps MK but then derives the db subkey with the wrong label, so it 'unlocks' and the first query fails
- Recovery unlock returns a different type than password unlock, missing database access

#### Installation currency is stored once, read back exactly, and cannot be changed (`currency-immutable-and-validated`, minScore 7)

The currency passed to begin_setup is an already-validated rentbook_core Currency (Currency::new accepts only three ASCII uppercase letters), stored as its code text in settings at confirm time, read back through a parser that maps bad stored values to CorruptSettings, and the public API offers no update. 10 = corrupt-stored-value test plus insert-only enforced (second write errors); 8 = inv_s8 passes and no update function exists; below 7 = currency normalised (lowercased/uppercased) or an update path exists.

Pass criteria:
- cargo test -p rentbook-vault inv_s8 passes: setup with Currency::new("ILS"), unlock by password and by recovery words, installation_currency() == Currency::new("ILS") both times
- SELECT value FROM settings WHERE key = '<currency key>' returns the text 'ILS' (stored via as_str(), no float/number encoding)
- grep -n 'pub fn' crates/rentbook-vault/src/settings.rs and vault.rs show no function that updates or overwrites the currency; write_installation_currency uses a plain INSERT (not INSERT OR REPLACE / UPSERT)
- A test writes 'ils' directly into settings and asserts reading the currency returns CorruptSettings (Currency::new rejects lowercase)

Failure examples:
- begin_setup takes a &str and uppercases it, so 'ils' is silently accepted contrary to Currency::new's contract
- write_installation_currency uses INSERT OR REPLACE, so a second call silently changes the immutable currency
- read_installation_currency unwraps Currency::new on the stored value and panics on a corrupted row

#### Vault API keeps crypto and SQL inside the crate and leaves core untouched (`vault-layer-boundaries`, minScore 7)

The application-layer vault depends on rentbook-core only for Currency, rentbook-core is not edited, and keys and raw connections are not handed out by value. 10 = no public field or getter returns key bytes and the connection is only lent by borrow; 8 = same, with core untouched; below 7 = a public getter returns MK/subkey bytes or core imports vault types.

Pass criteria:
- git diff HEAD -- crates/rentbook-core/ shows no change made by this phase
- UnlockedVault has no pub field; its connection is reachable only through methods returning &Connection / &mut Connection, never Connection by value
- grep -rn 'pub fn' crates/rentbook-vault/src/vault.rs shows no function returning MasterKey, a subkey, or raw key bytes

Failure examples:
- UnlockedVault exposes pub fn master_key(&self) -> &MasterKey 'for the backup feature later'
- into_connection(self) -> Connection is added, letting a caller keep the database open after the vault is locked

Healer hint: The likeliest failure is a wrong-secret path touching disk (opening the DB or creating a journal before MK unwrap) or confirm_setup writing before full verification; unwrap MK first, verify all 24 words before any I/O, and assert byte equality of every file in dir in the inv_s7 test.

</details>

### Phase 5 — Add password change that re-wraps the key

Technical ID: `vault-password-change` · rentbook-vault: vault lifecycle · application · medium

**Goal** — On UnlockedVault, add change_password, which checks the current password, re-wraps MK under a new KEK_pw with a new salt, checks the new keyfile opens in memory, and replaces only the keyfile atomically. The database is never re-encrypted.

**Why** — Spec §9 requires a password change to re-protect the master key only, so the database and the recovery key keep working unchanged. It is separate from locking so each can be reviewed and undone alone.

**Changes**

- Add UnlockedVault::change_password(&mut self, current_password, new_password, params). It checks the current password, builds the new keyfile with Keyfile::with_new_password, opens it again in memory to make sure MK unwraps with the new password before replacing anything, then writes it atomically.
- Add inv_s9 tests: after a password change the database file bytes and the recovery-wrap bytes are unchanged, the new password unlocks, the old one fails with WrongPassword, and the recovery words still unlock.
- In blockers.md, record that the Slice 1 criterion 'old export still opens after password change' is deferred until export/import exists.

**Files / areas**

- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/tests/password_change.rs (new)`
- `docs/roadmaps/rentbook/blockers.md`

**How to verify**

- **Password change does not re-encrypt the DB** — cargo test -p rentbook-vault inv_s9 passes: after change_password the database file bytes equal those read before the change (connection checkpointed/closed before both reads), and the keyfile's recovery-wrap bytes are identical
- **After a password change the right secrets work and the old one fails** — In the same test, unlock_with_password(new) succeeds, unlock_with_password(old) returns WrongPassword, and unlock_with_recovery_words still succeeds
- **A wrong current password changes nothing** — A test calls change_password with a wrong current password and gets WrongPassword with the keyfile bytes unchanged

**Done when** — UnlockedVault::change_password in vault.rs that re-wraps MK only, with passing inv_s9 integration tests (database bytes and recovery wrap unchanged; new password unlocks, old fails, recovery words still unlock). Every check under *How to verify* passes its bar.

**Depends on** — Add two-step vault setup and unlock, Add versioned keyfile with atomic writes

**Guards**

- g3: the full cargo gate passes.
- g5: password change re-wraps MK only with nothing re-encrypted, and lock closes the connection and wipes MK and the derived keys.
- g11: commit locally only, never push.
- g10: write inv_s9_* tests with invented passwords.

<details><summary>Reference — full rubric</summary>

#### Password change does not re-encrypt the DB (`password-change-no-reencrypt`, minScore 8)

Caller-supplied acceptance criterion: 'Password change does not re-encrypt the DB' (the 'old export still opens' half is deferred because export is out of scope). change_password verifies the current password, re-wraps MK only, verifies the new keyfile opens in memory before replacing the old one, and writes it atomically; database bytes and the recovery wrap are unchanged. 10 = also proves a wrong current password changes nothing; 8 = inv_s9 covers DB bytes, recovery wrap, new/old password and recovery words; below 7 = database rekeyed or recovery wrap rewritten.

Pass criteria:
- cargo test -p rentbook-vault inv_s9 passes: after change_password the database file bytes equal those read before the change (connection checkpointed/closed before both reads), and the keyfile's recovery-wrap bytes are identical
- change_password calls Keyfile::with_new_password and an in-memory open_with_password(new) check before write_atomic; grep vault.rs shows no PRAGMA rekey

Failure examples:
- change_password runs PRAGMA rekey with a key derived from the new password, re-encrypting the whole database
- The DB-bytes comparison is made while the connection still has uncheckpointed WAL pages, so the test is flaky or compares the wrong thing
- The current password is not checked because the vault is already unlocked, letting anyone at an unattended unlocked session take over the vault

#### After a password change the right secrets work and the old one fails (`password-change-secrets-keep-working`, minScore 8)

Caller criterion 'Recovery key unlocks when password is unknown' must still hold after a password change: the new password unlocks, the old password returns WrongPassword, and the unchanged recovery words still unlock. 8 = all three asserted in one test; below 7 = any one missing.

Pass criteria:
- In the same test, unlock_with_password(new) succeeds, unlock_with_password(old) returns WrongPassword, and unlock_with_recovery_words still succeeds

Failure examples:
- The test only checks the new password and never tries the recovery words, so a regenerated recovery wrap goes unnoticed
- The old password still unlocks because the old keyfile was written to a second path and both are read

#### A wrong current password changes nothing (`password-change-guards-current-password`, minScore 8)

change_password requires the correct current password even on an unlocked vault, and on failure leaves the keyfile byte-for-byte unchanged. 8 = tested with byte comparison; below 7 = current password not checked.

Pass criteria:
- A test calls change_password with a wrong current password and gets WrongPassword with the keyfile bytes unchanged

Failure examples:
- The current password is not checked because the vault is already unlocked, letting anyone at an unattended unlocked session take over the vault
- The keyfile is rewritten before the current password check fails, leaving a new salt behind

Healer hint: Close or checkpoint the connection before comparing database bytes, and never run PRAGMA rekey.

</details>

### Phase 6 — Add vault lock and inactivity timeout

Technical ID: `vault-lock-and-inactivity` · rentbook-vault: vault lifecycle · application · medium

**Goal** — Add lock(self), which closes the connection, wipes MK and every derived key, and returns LockedVault, plus an inactivity check driven by a new vault-crate ActivityClock trait that locks once the configurable timeout (default 15 minutes) has passed since the last recorded activity.

**Why** — Spec §9 requires an idle vault to lock itself and drop its keys from memory. rentbook-core's Clock only knows calendar dates, so the vault gets its own small clock with to-the-second precision instead of widening a trait core code depends on.

**Changes**

- Add pub trait ActivityClock { fn now(&self) -> std::time::Instant; } with a SystemActivityClock and a test FakeActivityClock that can be moved forward. Do not touch rentbook-core's Clock. FakeActivityClock is a cloneable Send + Sync handle (Arc<Mutex<Instant>>) exported publicly so integration tests can keep one clone and advance it after handing another to the vault.
- Store the ActivityClock inside UnlockedVault (the lock phase adds a with_clock(clock) setter used at unlock time, defaulting to SystemActivityClock), so record_activity(&mut self) and lock_if_inactive(self, timeout) -> LockOutcome (still Unlocked, or Locked) read the same clock. Add a 15-minute default timeout constant. Add lock(self) -> LockedVault, which drops the connection and the ZeroizeOnDrop key holders; because lock takes ownership of self, using the database after locking is a compile error.
- Add inv_s10 tests that prove what can be proven: a compile-time assertion that every key holder type implements ZeroizeOnDrop, a test that zeroizes a key holder the test owns and reads it back as all zeros, the ownership proof that LockedVault offers no way to reach the database, and that unlocking again works. Move the fake clock to just before the timeout (stays unlocked) and just after it (locks). No test-only memory-inspection hook and no unsafe code.
- In decisions.md, record that the inactivity check uses the vault-crate ActivityClock, not a widened rentbook-core Clock. Also record honestly what wiping can and cannot reach: copies inside SQLCipher and copies left behind by moves are out of reach. Wiping after drop is guaranteed by design (ZeroizeOnDrop), not observed by a test.
- Add a 'Lock / inactivity timeout' entry to GLOSSARY.md under '### Security and storage'.

**Files / areas**

- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/src/activity_clock.rs (new)`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/tests/lock_and_inactivity.rs (new)`
- `docs/roadmaps/rentbook/decisions.md`
- `GLOSSARY.md`

**How to verify**

- **Auto-lock closes the DB and requires re-unlock** — lock and lock_if_inactive take self by value; LockedVault has no method returning a Connection or any key (grep vault.rs)
- **Key wiping is proven by types, not by unsafe memory peeking** — crates/rentbook-vault/tests/lock_and_inactivity.rs contains a compile-time check (e.g. fn assert_zod<T: ZeroizeOnDrop>() called for each key type) naming MasterKey, RecoveryKey and the db/blobs/backup subkey types
- **Instant-precision clock lives in the vault crate, core Clock untouched** — git diff HEAD -- crates/rentbook-core/src/shared/clock.rs is empty

**Done when** — UnlockedVault::lock and lock_if_inactive in vault.rs driven by the new ActivityClock (activity_clock.rs), with passing inv_s10 integration tests that include the fake-clock timeout boundary in both directions. Every check under *How to verify* passes its bar.

**Depends on** — Add two-step vault setup and unlock

**Guards**

- g1: rentbook-core's Clock is not widened, and the instant-precision ActivityClock lives only in rentbook-vault.
- g3: the full cargo gate passes.
- g5: password change re-wraps MK only with nothing re-encrypted, and lock closes the connection and wipes MK and the derived keys.
- g9: the vault's time comes from an injected clock (ActivityClock), never read directly inside the logic.
- g11: commit locally only, never push.
- g10: write inv_s10_* tests with invented passwords.

<details><summary>Reference — full rubric</summary>

#### Auto-lock closes the DB and requires re-unlock (`auto-lock-closes-and-requires-unlock`, minScore 8)

Caller-supplied acceptance criterion: 'Auto-lock closes the DB and requires re-unlock.' lock(self) and lock_if_inactive(self, timeout) consume UnlockedVault, drop the connection and key holders, and return a LockedVault with no database access; only unlock_with_password/recovery words get back in. 10 = boundary tested on both sides with exact-equality case pinned and record_activity resetting the timer; 8 = fake clock just-before stays Unlocked and just-after Locks; below 7 = lock leaves the connection reachable or uses the system clock in the logic.

Pass criteria:
- lock and lock_if_inactive take self by value; LockedVault has no method returning a Connection or any key (grep vault.rs)
- A test with FakeActivityClock advances to timeout - 1 s and gets LockOutcome::Unlocked, then to timeout + 1 s and gets LockOutcome::Locked; a test advances, calls record_activity, then advances again and stays Unlocked
- A test locks the vault, then calls unlock_with_password on the same dir and reads installation_currency() successfully
- A default-timeout constant equals Duration::from_secs(15 * 60), and lock_if_inactive reads time only through the stored ActivityClock (no Instant::now() in vault.rs outside SystemActivityClock)

Failure examples:
- The timeout compares with > in one place and >= in another, so exactly-at-timeout behaviour is undefined and untested
- record_activity calls Instant::now() directly instead of the injected clock, so the fake-clock test passes only by accident
- lock(&mut self) sets a flag but keeps the Connection alive, so a caller holding a borrow can still query

#### Key wiping is proven by types, not by unsafe memory peeking (`key-wipe-honestly-proven`, minScore 7)

inv_s10 proves what can be proven: every key holder implements ZeroizeOnDrop (compile-time assertion), an owned holder reads all zeros after zeroize(), LockedVault cannot reach the database, and unlock works again; no unsafe code or test-only memory hook is added. 10 = compile-time assertion covers every key type including the PRAGMA hex string holder; 8 = assertion covers MK, recovery key and the three subkeys; below 7 = a test reads freed memory or wiping is only asserted in comments.

Pass criteria:
- crates/rentbook-vault/tests/lock_and_inactivity.rs contains a compile-time check (e.g. fn assert_zod<T: ZeroizeOnDrop>() called for each key type) naming MasterKey, RecoveryKey and the db/blobs/backup subkey types
- A test zeroizes a key holder it owns and asserts its bytes are all zero
- grep -rn 'unsafe' crates/rentbook-vault/ finds only the #![forbid(unsafe_code)] line
- UnlockedVault does not implement Clone (a static assertion or a compile-fail doc test shows it), so no un-wiped copy of the keys can be made

Failure examples:
- A test keeps a raw pointer to MK and reads it after drop to 'prove' zeroing, which is undefined behaviour and needs unsafe
- UnlockedVault derives Clone for test convenience, so lock() wipes one copy while another lives on
- The compile-time assertion lists MasterKey only and the derived subkeys are plain arrays

#### Instant-precision clock lives in the vault crate, core Clock untouched (`activity-clock-stays-in-vault`, minScore 7)

ActivityClock (now() -> Instant), SystemActivityClock and FakeActivityClock live in crates/rentbook-vault, the clock is injected into UnlockedVault, and rentbook-core's Clock trait is not widened. 10 = FakeActivityClock is usable from integration tests without a cargo feature leak into production and with_clock is the only injection point; 8 = all below hold; below 7 = core's Clock edited or vault logic reads system time directly.

Pass criteria:
- git diff HEAD -- crates/rentbook-core/src/shared/clock.rs is empty
- crates/rentbook-vault/src/activity_clock.rs defines pub trait ActivityClock with fn now(&self) -> std::time::Instant, plus SystemActivityClock and a FakeActivityClock with an advance(Duration) method
- UnlockedVault stores the clock (e.g. Box<dyn ActivityClock>) set via with_clock, defaulting to SystemActivityClock at unlock

Failure examples:
- A now_instant() method is added to rentbook-core's Clock trait, forcing every core implementer to change
- FakeActivityClock uses Cell<Instant> and is not Send, so the vault can no longer be moved to another thread in the future Tauri state

Healer hint: The likeliest failure is the inv_s9 DB-bytes comparison being taken while the connection still holds uncheckpointed WAL/journal state, or record_activity reading Instant::now() directly; close or checkpoint the connection before reading bytes and route every time read through the stored ActivityClock.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: workspace manifest | present. The root Cargo.toml contains only `[workspace] resolver = "2"` and `members = ["crates/rentbook-core"]`. It has no [workspace.dependencies], no [workspace.lints], no workspace edition or rust-version, and no [profile.*] sections. rentbook-core sets `edition = "2021"` and `publish = false` itself. | Cargo.toml | The first phase adds "crates/rentbook-vault" to members and gives the new crate its own edition = "2021" and publish = false to match rentbook-core. Put dependency versions in the vault crate's Cargo.toml, because there is no workspace dependency table to inherit from. If tests turn out slow, consider adding [profile.dev.package.argon2] opt-level = 3 at the root (optional). |
| needs: toolchain | present. rustc 1.99.0 (2026-09-28) and cargo 1.99.0 are installed. There is no rust-toolchain file, so the toolchain is not pinned. Cargo.lock is format version 4. |  | Any current crate MSRV works. Because there is no pin, clippy -D warnings (g3) runs on whatever toolchain is installed, so new lints from a newer clippy can break the gate. Keep the code clippy-clean on 1.99. |
| needs: rentbook-core Currency usable from another crate | present. `rentbook_core::shared::Currency` is re-exported from shared/mod.rs and is a Copy/Eq/Hash newtype over [u8;3]. `Currency::new(code: &str) -> Result<Currency, MoneyError>` accepts exactly 3 ASCII uppercase letters (it does not check against an ISO list), `as_str()` returns the code, and Display is implemented. There is no FromStr and no serde. | crates/rentbook-core/src/shared/money.rs | The vault stores the currency in settings as TEXT `currency.as_str()` and reads it back with `Currency::new(&s)`, mapping MoneyError to a vault error such as CorruptSettings. rentbook-core does not need to change. Setup should reject lowercase input such as "ils" through Currency::new, or normalise it before the call, and the plan must say which. |
| conflict: Clock granularity | rentbook-core's `pub trait Clock { fn today(&self) -> Date; }` plus `FixedClock` is date-only (rentbook_core::shared::{Clock, FixedClock}). rentbook-core uses time 0.3 with default-features = false, so the `std` feature is off and `OffsetDateTime::now_utc` is not available through it. | crates/rentbook-core/src/shared/clock.rs | Define a separate instant-precision time source in the vault crate, for example `trait ActivityClock { fn now(&self) -> std::time::Instant }` or a Duration-since-epoch variant, with a fake clock that can be moved forward. Do not widen rentbook-core's Clock, because g1 and existing callers depend on it. Name the new trait so it is not confused with Clock, and record the decision. |
| needs: crypto/sqlite crates resolvable | missing. Cargo.lock has none of rusqlite, libsqlite3-sys, argon2, chacha20poly1305, hkdf, sha2, zeroize, bip39 or openssl-src. ~/.cargo/registry/src holds 331 crates but no rusqlite, libsqlite3-sys, argon2, chacha20poly1305, hkdf, zeroize, bip39, openssl-src, hmac, aead, poly1305 or blake2. Cached crates that are present: sha2-0.10.9, digest-0.10.7, crypto-common-0.1.7, generic-array-0.14.7, hex-0.4.3, tempfile-3.27.0, cc-1.8.0, getrandom-0.3.4/0.4.3, rand_core-0.10.1. |  | An offline build is not possible. The first vault phase needs network access to crates.io for its dependency fetch, and the plan should say so. Pin exact versions in Cargo.toml and commit the updated Cargo.lock. |
| needs: SQLCipher build without system libs | present, with a caveat. Homebrew openssl@3 3.6.5 is installed at /opt/homebrew/opt/openssl@3 (libcrypto.a and libcrypto.dylib exist). Homebrew sqlcipher is not installed. Xcode, cc, perl and make are available, so openssl-src can build. |  | Use rusqlite with features ["bundled-sqlcipher-vendored-openssl"]. This builds without system OpenSSL or SQLCipher, as success criterion (2) requires, and the toolchain to build openssl-src is present. The first clean build will take minutes. Do not use plain `bundled-sqlcipher`, because it would silently link Homebrew OpenSSL and break 'clean checkout' portability. |
| needs: RNG / rand_core version alignment | unknown. Cargo.lock already has rand 0.10.4, rand_core 0.10.1, getrandom 0.4.3 and chacha20 0.10.2, all pulled in through proptest. The stable RustCrypto AEAD/argon2 line (chacha20poly1305 0.10.x, argon2 0.5.x) uses rand_core 0.6 and getrandom 0.2. |  | Expect two versions of rand_core and getrandom in the lockfile. That is harmless, but the plan should generate keys and nonces through a single path, for example `getrandom::fill` or `OsRng` from the rand_core version the AEAD crate re-exports, so types match. Do not mix in rand 0.10 traits. |
| needs: BIP39 English word list | missing. No bip39 crate is in the lock or the registry cache, and the repo contains no word list. |  | Either add an MIT/Apache BIP39 crate (for example `bip39` with default features off; check that its entropy-to-words path does not run PBKDF2), or embed the standard 2048-word English list. Either way, pin it with official BIP39 test vectors (all-zero entropy encodes to 'abandon'×23 + 'art') as an INV test, because a mismatch means lost data. |
| conflict: spec §5 crate layout | The spec puts key hierarchy and AEAD in `/src-tauri/src/crypto` and says the workspace root lists only `crates/rentbook-core` until the Tauri crate joins. vision.md's horizon-1 success definition also says the workspace's 'only member is the library crate rentbook-core'. | docs/Rentbook — Personal Lease & Rent Manager.md | Record a decision in docs/roadmaps/rentbook/decisions.md, and optionally a spec §5 note or an ADR, saying crypto and SQLCipher live in crates/rentbook-vault, which the future Tauri crate will depend on. The plan must not treat vision.md's horizon-1 'only member' wording as a guard for this horizon. |
| conflict: no security invariant ids exist | The spec defines INV-L*, INV-B*, INV-E*, INV-P* and INV-D* ids, but §9 has no INV-S* or SEC-* ids. The existing convention is test fns named `inv_<ctx><n>_<description>` (for example inv_b5_money_rejects_foreign_currency and inv_b9_full_write_off_removes_lease_from_arrears), including inside proptest! blocks (inv_b5_prop_…). | crates/rentbook-core/src/shared/money.rs | An early phase must define and record the new id series (for example INV-S1 subkeys differ and are stable, INV-S2 keyfile has no plaintext secrets, INV-S3 no unlock before setup confirmation, INV-S4 a wrong secret mutates nothing, INV-S5 password change leaves the DB and the recovery wrap unchanged, INV-S6 lock zeroizes and blocks access, INV-S7 the DB is unreadable without the key, INV-S8 currency is immutable, INV-S9 migrations are idempotent and newer schemas are rejected). Write them into decisions.md, or into GLOSSARY.md/spec, and name tests `inv_s<n>_…` to match g10. |
| guard g1: rentbook-core dependency purity | rentbook-core/Cargo.toml has normal deps thiserror = "2" and time = { version = "0.3", default-features = false }, with proptest and time macros as dev-deps only. lib.rs's doc comment repeats 'no app-shell, storage, network or crypto dependencies'. | crates/rentbook-core/Cargo.toml | No phase may edit rentbook-core's Cargo.toml. The vault depends on rentbook-core with a path dependency `rentbook-core = { path = "../rentbook-core" }`, never the reverse. Add a verification step: `cargo tree -p rentbook-core -e normal` shows only thiserror and time. |
| guard g2: forbid(unsafe_code) | Only rentbook-core has `#![forbid(unsafe_code)]`. The guard does not cover the new crate. | crates/rentbook-core/src/lib.rs | Recommend `#![forbid(unsafe_code)]` in rentbook-vault's lib.rs as well. Dependencies such as rusqlite FFI and zeroize can use unsafe internally without breaking a crate-level forbid. The vault code must not need unsafe itself, for example for mlock or manual memset, so use zeroize's Zeroizing/ZeroizeOnDrop. |
| guard g3: build/test/clippy/fmt gate | No CI and no git hooks exist (.git/hooks holds only samples), and there is no .github/ or .claude/ directory. g3 is a written rule only, enforced by hand in each phase. |  | Every phase must run `cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`. Clippy covers all-targets, so test code and proptest code in the vault must also be warning-free. The vendored-openssl build makes the first gate run slow, so plan for it. |
| guard missing from file: no rustfmt/clippy/deny config | There is no rustfmt.toml, .rustfmt.toml, clippy.toml, deny.toml, rust-toolchain(.toml), [workspace.lints] or [lints] table anywhere. .gitignore contains only target/, .DS_Store and docs/roadmaps/.tmp/. | .gitignore | No extra guards apply. Formatting is default rustfmt, clippy runs at default lint levels plus -D warnings, and nothing enforces licences or advisories (no cargo-deny). If the MIT/Apache licence requirement for crypto and BIP39 crates matters, check it by hand in the plan, because nothing automates it. |
| guard g8: migrations and settings | Spec §11 lists tables prefixed per module plus `schema_migrations` and `settings` (which holds the installation currency), and requires that migrations run on start and on restore through the same code path. No SQL or migration code exists in the repo yet. |  | The vault crate exposes one public `run_migrations(&Connection)` or similar. The initial migration creates only schema_migrations and settings. The leasing_* and billing_* tables and the backstop indexes are left for the next horizon, as outOfScope says. |
| guard g5/g6: spec §9 key hierarchy and D2 AEAD | Spec §9 sets the 'db', 'blobs' and 'backup' HKDF labels. 'blobs' produces both a blob AEAD key and a blob HMAC key. SQLCipher must be opened with a raw `PRAGMA key = "x'…'"`. D2 is XChaCha20-Poly1305 with random 192-bit nonces, and D11 says password change is re-wrap only. | docs/Rentbook — Personal Lease & Rent Manager.md | Use the exact info strings "db", "blobs" and "backup", and write them down because they become a permanent format. Note that 'blobs' will later be split into AEAD and HMAC subkeys, for example with a second HKDF expand, so the vault derives the 32-byte 'blobs' root only. The keyfile stores a 24-byte nonce for each wrap. Build the hex PRAGMA string inside Zeroizing<String>. |
| conflict: Slice 1 acceptance criterion half-deferred | Spec §13 Slice 1 says 'Password change does not re-encrypt the DB; old export still opens', but export/import is out of scope for this horizon. | docs/Rentbook — Personal Lease & Rent Manager.md | Prove only that the DB bytes and the recovery wrap stay unchanged. Record the 'old export still opens' half in docs/roadmaps/rentbook/blockers.md or the next-horizon brief so it is not dropped. |
| needs: error style | present. thiserror 2 enums with #[derive(Debug, Clone, PartialEq, Eq, Error)] are used, for example MoneyError and the application error with #[error(transparent)] variants and message strings like "lease {0:?} was not found". | crates/rentbook-core/src/application/error.rs | The vault uses a thiserror `VaultError` enum with distinct variants: WrongPassword, WrongRecoveryKey, InvalidRecoveryWord, BadRecoveryChecksum, WrongWordCount, UnsupportedKeyfileVersion, MalformedKeyfile, SchemaTooNew, Locked, NotConfirmed and AlreadySetUp. Wrap io and rusqlite errors without Clone/PartialEq, because rusqlite::Error is not Clone, so the derive set differs from core's. Do not put secret bytes in Debug or Display output. |
| needs: test layout conventions | present. Unit tests live inline in #[cfg(test)] mod tests, sometimes in a sibling file such as billing/domain/credit_entry_tests.rs. Integration and property tests live in crates/rentbook-core/tests/*.rs (arrears.rs, lease_ledger_properties.rs, leasing_use_cases.rs, rent_poster_properties.rs). proptest 1 (lock 1.12.0) is a dev-dependency, and tempfile 3.27.0 is already in the lock and the cache through proptest. | crates/rentbook-core/tests | Mirror this layout. Put inline inv_s* unit tests in vault modules, and put filesystem and SQLCipher tests (setup→unlock→lock, unreadable without key, password change byte comparison) in crates/rentbook-vault/tests/*.rs using tempfile::TempDir. Add proptest and tempfile as vault dev-deps. Use cheap Argon2 params in tests through a non-default constructor. |
| needs: committed horizon-4 baseline | missing (uncommitted). The working tree has many modified and untracked horizon-4 files: billing/application/arrears.rs, write_off.rs, credit_entry_tests.rs, tests/arrears.rs, unit_of_work.rs, GLOSSARY.md, decisions.md, state.md, discoveries.md, blockers.md, and the horizon-04 roadmap files. The latest commit is 6f7018e 'Horizon 03'. None of these files touch Currency or Clock. |  | Before Phase 1, commit horizon 4, or record that it is still pending, so that vault phases can be reviewed and rolled back on their own. The vault work does not depend on the content of those changes, but it does edit GLOSSARY.md and decisions.md, which are already modified. |
| needs: UnitOfWork seam for the next horizon | present, in-memory only. `InMemoryUnitOfWork::run` and `Transaction::parts() -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository)` exist in rentbook-core/src/application/unit_of_work.rs. rentbook-core has no connection or transaction abstraction. | crates/rentbook-core/src/application/unit_of_work.rs | The vault's Unlocked state should own the rusqlite::Connection and lend it (`&Connection` or `&mut Connection` for transactions) through a borrow tied to the Unlocked value, so that lock(self) consuming the state makes use-after-lock a compile error. A SQLite UnitOfWork is next horizon's work and should not be designed here. |
| needs: GLOSSARY structure | present. GLOSSARY.md has '# Rentbook' and '## Language', then '###' groups (Leases and rent, Money in, Deposits, Places, Closing out debt, Reporting). Each entry is formatted '**Term**:' plus a definition line plus '_Avoid_: …'. It is currently modified and uncommitted. | GLOSSARY.md | Add a new '### Security and storage' group in the same format for Master key, Recovery key, Keyfile, Vault/Lock and so on, with _Avoid_ lines (for example Recovery key: _Avoid_ seed phrase, mnemonic, backup code). This should happen after horizon 4 is committed, to avoid a mixed diff. |
| guard g11: no push | decisions.md records that pushing to origin happens only on the user's explicit request. Git log shows one commit per horizon, for example 'Horizon 03 — Payment allocation (Rentbook, Slice 1 round 3)'. | docs/roadmaps/rentbook/decisions.md | Phases may commit locally if the workflow does that, but they must never push. Follow the 'Horizon NN — <title> (Rentbook, Slice 1 round N)' commit style. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | rentbook-core's normal deps are only thiserror 2 and time 0.3 (default-features = false); no Tauri, SQLite, network or crypto deps in rentbook-core; proptest and time macros are dev-only. | always | crates/rentbook-core/Cargo.toml; docs/roadmaps/rentbook/vision.md; crates/rentbook-core/src/lib.rs (doc comment) | 1, 4, 6 |
| g2 | #![forbid(unsafe_code)] — no unsafe code anywhere in rentbook-core. | on compile | crates/rentbook-core/src/lib.rs | 1 |
| g3 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check must pass on a clean checkout. | always | docs/roadmaps/rentbook/vision.md | 1, 2, 3, 4, 5, 6 |
| g4 | The UI must never compute balances or touch keys; persistence (SQLCipher), crypto and Drive traffic live in Rust; Tauri capabilities stay minimal (no shell, fs or http plugins in the webview). | always | docs/adr/0001-tauri-rust-core.md | 4 |
| g5 | Key hierarchy: random 256-bit MK set at setup and never changed; HKDF-SHA256 'db'/'blobs'/'backup' subkeys; KEK_pw = Argon2id(password, salt, OWASP params ~1 s); KEK_rec = 256-bit recovery key shown once; keyfile = {salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK)}; password change re-wraps MK only, nothing re-encrypted; SQLCipher opened with the raw derived key (PRAGMA key = "x'…'"); no password reset; setup must show the recovery key and require confirmation it was saved; auto-lock (default 15 min) closes the connection and zeroes MK and derived keys. | always | docs/Rentbook — Personal Lease & Rent Manager.md §9 | 1, 2, 3, 4, 5, 6 |
| g6 | All data local and encrypted at rest; no network except Google Drive backup; one currency per installation chosen at setup and immutable; one computer; AEAD default XChaCha20-Poly1305. | always | docs/Rentbook — Personal Lease & Rent Manager.md §3 (C1, C2, C5, C6, C7), §15 D2/D11/D14 | 1, 4 |
| g7 | Layering ui -> IPC -> commands -> application -> domain; only infra touches SQLite/filesystem; the Tauri/app crate depends on rentbook-core, never the reverse; cross-module references by ID only; other modules' data read only through provider-owned query ports. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 3 |
| g8 | Domain events are synchronous inside the command's SQLite transaction (handler failure rolls back); one SQLite file; tables prefixed per module (leasing_*, billing_*), plus schema_migrations and settings (holds installation currency); migrations run on start and on restore via the same code path; backstop unique indexes one_active_lease_per_unit and one_rent_charge_per_period. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 (D10), §11 | 3, 4 |
| g9 | Money stored as integer minor units plus currency code, no floats anywhere; time comes from an injected Clock. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5, §11 | 4, 6 |
| g10 | Every in-scope invariant has a unit test whose name starts with its INV id, plus proptest properties; fixtures use invented data only. | always | docs/roadmaps/rentbook/decisions.md | 1, 2, 3, 4, 5, 6 |
| g11 | Pushing to origin happens only when the user explicitly asks; no phase pushes. | always | docs/roadmaps/rentbook/decisions.md | 1, 2, 3, 4, 5, 6 |
| g12 | No scheduled lease-expiry job; Active leases past term.end stay Active and keep billing. | always | docs/adr/0002-leases-never-end-automatically.md | all (repo-wide) |

## Out of Scope

- SQLite-backed LeaseRepository, LeaseLedgerRepository and the SQLCipher unit of work, plus the leasing_*/billing_* tables and the one_active_lease_per_unit and one_rent_charge_per_period backstop indexes: the user moved them to the next horizon. This horizon only creates schema_migrations and settings.
- Google Drive backup/restore, snapshot format, OAuth and OS-keychain storage of the refresh token: these are Slice 2.
- Changing or rotating the recovery key, re-keying the master key, and re-encrypting the database: spec §9/D11 say MK and the recovery key never change, and password change re-wraps only.
- Password reset or recovery without both secrets: spec §9 says losing both password and recovery key makes data unrecoverable, by design.
- Password strength rules or a strength meter beyond a minimal non-empty check: the spec does not specify them, and they are a UI/UX decision.
- Defence against malware on a live, unlocked machine: the spec §9 threat model explicitly excludes it.
- CSV import of units/tenants/opening balances and the Properties/Units/Tenants modules: these are separate Slice 1 work, not part of the vault.
- Changing installation currency after setup: forbidden by C6/D14 (immutable).
- SQLite LeaseRepository, LeaseLedgerRepository, SQLCipher unit of work, leasing_*/billing_* tables and the backstop unique indexes — gate 2 (needed now): the user scoped them to the next horizon, and nothing in this horizon uses them.
- Encrypted manual export/import and proving 'old export still opens after password change' — gate 1 (asked for): out of scope by user decision. The deferred half is recorded in blockers.md inside vault-password-change-and-lock.
- Tauri app crate, IPC commands and Setup/Unlock/Settings screens — gate 1 (asked for): the user said not to create the Tauri app.
- Real auto-lock timer, OS idle/sleep hooks and lock-on-suspend — gate 2 (needed now): only the testable lock action and inactivity check are needed now, and the app wires the timer later.
- Using the 'blobs' and 'backup' subkeys (blob AEAD/HMAC split, snapshot envelope) — gate 2 (needed now): Documents and Backup belong to Slice 2/3, so the keys are only derived here.
- Widening rentbook-core's Clock to instant precision — gate 3 (not speculative abstraction) and guard g1: it would affect every core caller for one vault need, so ActivityClock lives in the vault instead.
- A [workspace.dependencies] table, workspace lints, or a pinned rust-toolchain — gate 4 (not ceremony): there is only one consumer per dependency, and the task did not ask for it.
- Confirming setup by retyping only a random subset of recovery words — gate 3 (speculative): requiring all 24 words is simpler and stricter, and a subset is a later UX choice.
- Calibrating Argon2id timing on the user's hardware, and password-strength rules — gate 1 (asked for): not automatically testable and not specified, so the defaults stay fixed constants.
- QR presentation of the recovery key and recovery-key rotation or MK re-keying — gate 1 (asked for): the user chose 24 words, and spec §9/D11 say MK and the recovery key never change.
- A separate phase to record the INV-S series and the 'crypto lives in rentbook-vault' decision — bookkeeping is never a phase: it is done as steps inside vault-crate-key-hierarchy and vault-password-change-and-lock.

## Success Criteria

- Done and correct means: (1) Cargo.toml's workspace members include a new library crate (for example crates/rentbook-vault). It may depend on rentbook-core, never the reverse, and rentbook-core's normal dependencies are still only thiserror and time (g1). No Tauri app or src-tauri folder is created. (2) cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass on a clean checkout (g3). The SQLCipher dependency builds without a system OpenSSL or SQLCipher install, using a bundled/vendored feature. (3) Key hierarchy: setup generates a random 256-bit master key (MK). HKDF-SHA256 with the labels 'db', 'blobs' and 'backup' gives separate subkeys, and a test shows the three differ and are stable for a given MK. KEK_pw = Argon2id(password, random salt, stored params), with production defaults at OWASP level and cheap params allowed in tests. KEK_rec is a random 256-bit recovery key. MK is wrapped under both KEKs with XChaCha20-Poly1305 (D2). (4) Keyfile: a versioned on-disk format holding exactly {salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK)}, written atomically (temp file + rename) so a crash never leaves a half-written keyfile. It contains no plaintext key material and no password, and a test checks that. (5) Setup is two steps. Beginning setup takes currency and password and returns the recovery key as 24 words from the standard BIP39 English list (256 bits plus checksum). Nothing usable is saved until a confirming call succeeds, and that call requires the user to confirm they saved the words (for example by retyping all or some of them). Without confirmation, no keyfile or database is left behind. A test fails if the vault can be unlocked without the confirmation step. (6) Unlock with password: the right password opens the SQLCipher database, keyed with the raw HKDF 'db' subkey (PRAGMA key = "x'…'"), no SQLCipher KDF. A wrong password returns a distinct typed error (for example WrongPassword). The keyfile and database stay byte-for-byte unchanged, and a later unlock with the right password still works (spec §12). (7) Unlock with recovery key: typing the 24 words back opens the database without the password. Wrong words, a bad checksum and an unknown word each return clear typed errors and change nothing. Word matching ignores case and extra spaces. (8) Password change needs the vault unlocked (or the current password). It re-wraps MK under a new salt/KEK_pw and rewrites only the password part of the keyfile. A test shows the database file bytes are unchanged and the recovery-key wrap is unchanged. Afterwards the new password unlocks, the old one fails, and the recovery key still works. (9) Lock: a lock action closes the SQLCipher connection and zeroizes MK and every derived key (the zeroize crate, Drop-based). After it, database access is impossible until the vault is unlocked again, and a test checks this. An inactivity check driven by an injected time source locks the vault once the configurable timeout (default 15 minutes) has passed since the last recorded activity, and tests advance a fake clock across the boundary both ways. (10) Database: the migration runner applies ordered, numbered migrations once each, records them in schema_migrations, is idempotent on re-open, rejects a database whose schema is newer than the code knows, and is one public code path that restore can call later (g8). The initial migration creates schema_migrations and settings. Setup writes the installation currency (one of rentbook-core's Currency values) to settings, there is no API to change it, and reading it back after unlock returns the same currency (C6/D14). (11) A test opens the database file without the key and shows it is unreadable: no SQLite header, and opening it fails. (12) Each in-scope security invariant has a unit test named after its id (a new INV-S* or SEC-* series, per g10), and proptest properties cover keyfile serialise/parse round-trip and recovery-word encode/decode round-trip. All fixtures use invented passwords and data.
- Add vault crate, key hierarchy, recovery words: The rentbook-vault crate's key-hierarchy API (keys.rs with recovery_words.rs): MK generation, HKDF subkeys, Argon2id KEK_pw, XChaCha20-Poly1305 wrap/unwrap and 24-word recovery-key encoding, covered by passing inv_s1/inv_s2 tests and proptest round-trips.
- Add versioned keyfile with atomic writes: crates/rentbook-vault/src/keyfile.rs: a versioned keyfile that parses, writes atomically and opens MK with the password or the recovery key, with passing inv_s3 tests and a serialise/parse proptest.
- Add SQLCipher database open and migration runner: crates/rentbook-vault/src/database.rs with its migrations folder: a raw-key SQLCipher open plus a single public run_migrations entry point whose first migration creates schema_migrations and settings, with passing inv_s4/inv_s5 tests.
- Add two-step vault setup and unlock: crates/rentbook-vault/src/vault.rs: a working setup→confirm→unlock API (password and recovery words) that stores the immutable installation currency, with passing inv_s6/inv_s7/inv_s8 integration tests.
- Add password change that re-wraps the key: UnlockedVault::change_password in vault.rs that re-wraps MK only, with passing inv_s9 integration tests (database bytes and recovery wrap unchanged; new password unlocks, old fails, recovery words still unlock).
- Add vault lock and inactivity timeout: UnlockedVault::lock and lock_if_inactive in vault.rs driven by the new ActivityClock (activity_clock.rs), with passing inv_s10 integration tests that include the fake-clock timeout boundary in both directions.

## Alignment Preview

Accepted on the first preview, no redirect. Concerns raised and folded into the phases before Stage 4:
- (acceptance-conflict) The lock test in the last phase promises to show that key bytes are wiped after lock 'through a test-only hook that does not add unsafe code', but safe Rust can't read memory after it has been freed, so the hook would end up contrived or would quietly need unsafe code. → Redefine the lock test as provable checks: a compile-time assertion that every key holder type is ZeroizeOnDrop, a test that wipes a key holder the test owns and then reads it back, and the ownership-based proof that the database can't be used after lock. Record in decisions.md that wiping memory after drop is guaranteed by design and not observed by a test.
- (unclear-to-outsider) In the last phase, record_activity(&mut self) takes no clock, while lock_if_inactive is handed the ActivityClock, so a developer can't tell where the 'last activity' time comes from or which clock is the real one. → Have unlock and confirm_setup take the ActivityClock and store it inside UnlockedVault, which both record_activity and lock_if_inactive then use. Or pass the same clock to record_activity too. Either way, state it in that phase's changes.
- (other) In setup confirmation, any database file found without a keyfile is silently deleted. That would destroy a real database whose keyfile is only missing for now (for example, about to be restored from a copy), and the step doesn't mention the -wal/-shm side files. → Don't delete. Either refuse with a typed error such as LeftoverDatabase, or build the new database under a temporary name and rename it into place just before the keyfile is written, so an interrupted confirm leaves only an obviously temporary file.

## Quality Gate

Full path, one critic pass. 1 blocker raised, confirmed on its quote: the password-change-and-lock phase bundled two deliverables → split into *Add password change that re-wraps the key* and *Add vault lock and inactivity timeout* (user-approved scope change). 1 major healed directly: a phase 3 failure example described the planned migration-0001 design as a failure (rewritten, plus a fresh-database detection criterion); confirm_setup now takes `&PendingSetup` so a typo can be retried, and a `NotSetUp` error was added. Minors fixed directly: duplicated out-of-scope entries removed, fake clock is a shared `Arc<Mutex<Instant>>` handle, password-change phase depends directly on the keyfile phase. Accepted debt (minor): phase 1 is at the 10-file edge (crate scaffold + key hierarchy + recovery words); no BIP39 test-vector source listed as a material; committing horizon 4 first is an assumption, not a step. No verification call needed. **Verdict: passed after healing.**

## Cost

Agent calls: 8 (memory brief, Stage 1, Discovery, Stage 3, preview concerns, next-horizon brief, Stage 4 rubrics, critic) against a budget of 9–11. Heals were applied directly, so no healer call was made.

## Full analysis

**Domain shape:** technical — The objective is security and persistence machinery (key derivation, key wrapping, keyfile format, SQLCipher opening and migrations, lock state), not landlord rules a domain expert would recognise. The only business rule involved, the immutable installation currency, is just stored here.

| Term | Meaning |
|---|---|
| Master key (MK) | The random 256-bit key generated once at setup and never changed; the database, blob and backup subkeys are derived from it with HKDF-SHA256. |
| Key-encryption key (KEK) | A key that only wraps MK: KEK_pw comes from the password via Argon2id, and KEK_rec is the recovery key itself. |
| Keyfile | The versioned on-disk record {salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK)} that holds no plaintext secrets and is written atomically. |
| Recovery key | The 256-bit KEK_rec shown once at setup as 24 BIP39 English words and typed back to unlock when the password is unknown. |
| Wrap / re-wrap | Encrypting MK under a KEK with XChaCha20-Poly1305; a password change re-wraps MK under a new KEK_pw and re-encrypts no data. |
| Vault (Locked / Unlocked) | The new crate's state holder: Unlocked holds MK, the derived keys and the open SQLCipher connection, and Locked holds none of them. |
| Lock / inactivity timeout | Lock closes the database connection and zeroizes all key material; the inactivity check locks once the configurable timeout (default 15 min) has passed by the injected clock. |
| Migration runner | The single code path that applies numbered schema migrations in order, records them in schema_migrations and rejects a newer-than-known schema, for live start now and for restore later. |

**Assumptions**

- The new crate's name and path are crates/rentbook-vault, chosen by the planner (any name next to rentbook-core is acceptable). It is a plain library and does not use the spec §5 /src-tauri/crypto location, because the user decided storage and crypto live in a new workspace crate that the future Tauri app will depend on.
- The crypto stack is mainstream RustCrypto/ecosystem crates: argon2, hkdf + sha2, chacha20poly1305 (XChaCha20Poly1305), rand_core/getrandom (OsRng), zeroize, an MIT/Apache-licensed BIP39 crate or the embedded 2048-word English list, and rusqlite with the bundled-sqlcipher-vendored-openssl feature (or an equivalent that needs no system library).
- The 24 recovery words are standard BIP39 encoding of the 256-bit KEK_rec: 256 bits of entropy plus an 8-bit checksum. They are a direct encoding of the key, not a BIP39 seed run through PBKDF2. The spec's 'or QR' option is not built.
- The library cannot show anything on screen, so 'Setup MUST show the recovery key and require confirmation' is enforced as an API contract: a two-step setup (begin → recovery words returned → confirm). Nothing is saved before the confirm call, and confirmation means retyping the words (the planner may require all 24 or a random subset).
- rentbook-core's Clock only returns a calendar Date, which cannot measure 15 minutes. The inactivity check therefore uses an injected time source with instant precision (OffsetDateTime or a monotonic Instant). It is either a new trait in the vault crate or a widening of rentbook-core's Clock that stays inside g1 (time only), and the planner picks one, preferring the vault-crate trait so rentbook-core stays unchanged.
- Argon2id parameters are saved in the keyfile, so tests can use tiny params while production uses OWASP-level defaults (for example m=64 MiB, t=3, p=1, tuned toward about 1 s). The ~1 s calibration on the user's machine is not an automated test.
- The keyfile and the SQLCipher database are two files in a directory given by the caller (the profile directory). The app picks the actual OS data path later.
- The vault's unlocked state hands out an open connection or handle that the next horizon's SQLite repositories and unit of work will use. This horizon only proves that the settings and schema_migrations tables can be read and written through it.
- Blob and backup subkeys are derived and tested, but nothing uses them yet.
- The uncommitted horizon-4 changes in the working tree get committed before this horizon starts. This horizon does not change rentbook-core's billing or leasing code.
- confirmed: crypto/SQLCipher in new crate rentbook-vault; vault-only scope; password change included; lock + inactivity check; 24 BIP39 words; setup confirmation retypes all 24 words

**Risks**

- SQLCipher build friction: rusqlite's bundled SQLCipher needs OpenSSL or vendored crypto. On macOS or in CI it can fail to compile or link, slow down every cargo build/test, or clash with clippy -D warnings in generated code. That would block the g3 gate.
- Conflict with the caller-supplied criterion 'Password change does not re-encrypt the DB; old export still opens': export is out of scope, so only the first half can be proven here. The 'old export still opens' half must be deferred and recorded. It must not be quietly dropped or faked.
- Clock granularity conflict: rentbook-core's Clock is date-only, so the confirmed inactivity check 'driven by the injected Clock' cannot be built on it as it stands. Widening the trait in rentbook-core would affect every existing caller and fake, and adding a second time source could cause confusion about which clock is authoritative.
- Zeroization is best-effort in Rust. Copies left by moves, Vec reallocation, the bytes of the hex PRAGMA key string, and SQLCipher's own internal copy of the key can outlive lock(). Tests can only check the buffers we own, so 'zeroes MK and all derived keys' must be scoped honestly. A crate-wide forbid(unsafe_code) like g2 may also clash with some zeroize or FFI patterns.
- Argon2id at OWASP parameters makes tests slow (seconds per unlock), which pushes people to weaken defaults. Param injection must be test-only and must not lower the production default.
- Non-atomic keyfile writes during setup or password change could leave a user who has lost the recovery key with a corrupt keyfile and unrecoverable data (spec §9: no password reset). Write-temp + fsync + rename, and checks that MK unwraps before replacing, are correctness-critical.
- A wrong password could be mistaken for a corrupted or tampered keyfile. Both show up as an AEAD failure, so error types must tell 'wrong secret' apart from 'malformed/unsupported keyfile version' without leaking anything useful to an attacker.
- Lock-state races: if lock() runs while a borrowed connection is still in use, the database may not really close. The API must make use-after-lock a type or ownership error, not a runtime hope.
- A checksum or word-list mismatch with standard BIP39 would make recovery words written on paper fail to decode years later. That is a data-loss risk, so the word list must be the exact standard one, pinned by test vectors.
- Scope creep into SQLite LeaseRepository, LeaseLedgerRepository and unit of work, or into the Tauri app, would break the user's binding scope answers.
