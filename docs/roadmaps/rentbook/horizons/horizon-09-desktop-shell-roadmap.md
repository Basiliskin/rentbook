# Horizon 09 — Desktop app shell: setup, unlock, recovery and lock (Rentbook, Slice 1)

## 🎯 What are we trying to achieve?

Start the Rentbook desktop app. A new Tauri 2 app (the Rust side of the desktop app) with a React + TypeScript screen layer opens on your Mac and shows Setup on first run or Unlock afterwards. It also offers a Recovery screen that opens the vault with the 24 recovery words and then requires a new password, plus a Lock button and a 15-minute auto-lock. Passwords, keys and the encrypted database never leave Rust; the screens only send what you type and show what Rust returns.

## 🧠 Why does this change need to happen?

Horizons 1–8 built the lease and money rules, the encrypted vault and export/import as tested Rust libraries, but there is no app a person can open. Two pieces the app needs are missing from the vault: a public way to tell an empty profile folder from a set-up one, and a way to set a new password after recovering with the 24 words (the existing password change needs the old password). The Tauri toolchain has also never run on this machine.

**At a glance**

- Phases: 6
- Complexity: Medium — new crate, new UI toolchain, two small vault additions; the gate split one phase and repaired one rubric
- Main risk: the recovery-only new password must be unreachable from a vault opened by password (type gate + INV-S16 tests)
- Target: all cargo gates plus the UI typecheck/test/build scripts green, and one manual run of the full flow
- Testing focus: state preserved on error, secrets stay in Rust, Rust command names match the UI contract, lock/auto-lock routing, webview lockdown

## Order of work
```
Phase 1 — Add profile check to the vault
        ↓  (independent of phase 1; both feed the commands)
Phase 2 — Add new password after recovery to vault
        ↓  (independent; proves the toolchain before commands are written)
Phase 3 — Add Tauri app crate and React UI scaffold
        ↓  (needs both vault additions and the app crate)
Phase 4 — Add vault session and its Tauri commands
        ↓  (screens call the commands)
Phase 5 — Add Setup, Unlock and Lock screens
        ↓  (reuses the routing and Unlock screen)
Phase 6 — Add Recovery screen with new password step
```
```mermaid
graph TD
  vault_profile_state["Add profile check to the vault (vault-profile-state)"]
  vault_recovery_new_password["Add new password after recovery to vault (vault-recovery-new-password)"]
  desktop_shell_scaffold["Add Tauri app crate and React UI scaffold (desktop-shell-scaffold)"]
  vault_session_commands["Add vault session and its Tauri commands (vault-session-commands)"]
  setup_unlock_lock_screens["Add Setup, Unlock and Lock screens (setup-unlock-lock-screens)"]
  recovery_screen["Add Recovery screen with new password step (recovery-screen)"]
  vault_profile_state --> vault_session_commands
  vault_recovery_new_password --> vault_session_commands
  desktop_shell_scaffold --> vault_session_commands
  vault_session_commands --> setup_unlock_lock_screens
  setup_unlock_lock_screens --> recovery_screen
```

### Phase 1 — Add profile check to the vault

Technical ID: `vault-profile-state` · rentbook-vault (encrypted storage crate) · infrastructure · small

**Goal** — Give the desktop app a public rentbook-vault query that says whether a profile folder is Empty (needs Setup) or SetUp (needs Unlock), with an error for a leftover database, so the app never touches the vault's private file names or empty-folder check.

**Why** — The app must choose between the Setup and Unlock screens at launch, but the vault's file names (KEYFILE_NAME, DATABASE_NAME) and its empty-folder check (ensure_empty_profile) are private. A small public query inside the vault crate, with the private check rebuilt on top of it, gives the app that answer without a second copy of the check that could drift.

**Changes**
- In vault.rs add `pub enum ProfileState { Empty, SetUp }` and `pub fn profile_state(dir: &Path) -> Result<ProfileState, VaultError>`: keyfile present -> SetUp; only rentbook.db present -> Err(VaultError::LeftoverDatabase); neither present, or the folder does not exist -> Empty; dot-prefixed temp files are ignored exactly as today.
- Rewrite the private ensure_empty_profile to call profile_state (Empty -> Ok, SetUp -> Err(AlreadySetUp), error passed through) so setup and the query share one check and cannot drift.
- Re-export ProfileState and profile_state from lib.rs in this phase.
- Add tests/profile_state.rs (missing folder, empty folder, only temp files -> Empty; after setup -> SetUp; only rentbook.db -> LeftoverDatabase; begin_setup succeeds exactly when the query says Empty).
- Add 'Profile state' to GLOSSARY.md if vault terms are listed there.

**Files / areas**
- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/tests/profile_state.rs`
- `GLOSSARY.md`

**How to verify**
- profile_state agrees exactly with what setup and import refuse — crates/rentbook-vault/src/vault.rs has one presence check: ensure_empty_profile's body calls profile_state (or is deleted with its four callers switched to it) and no second `dir.join(KEYFILE_NAME).try_exists()` check is left for the empty-folder decision
- The profile-state query only looks at file presence and changes nothing — profile_state's signature is `pub fn profile_state(dir: &Path) -> Result<ProfileState, VaultError>` (no password, no Argon2Params, no migrations argument)
- Only the query is made public; the file names and private check stay private — crates/rentbook-vault/src/lib.rs re-exports ProfileState and profile_state

**Done when** — rentbook-vault exports ProfileState and profile_state, ensure_empty_profile is rebuilt on top of the query, proven by tests/profile_state.rs with setup_and_unlock and import tests passing unedited and all cargo gates green.; and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g2: rentbook-vault keeps #![forbid(unsafe_code)].
- g3: no new dependency; existing '=' pins and tempfile '=3.27.0' untouched.
- g4: ProfileState and profile_state are pub and re-exported in this phase so clippy dead-code stays clean; all four cargo gates run before commit.
- g8: the query only checks file presence; no SQLite table, no leases.
- g9: no open path is added in this phase; the query never opens the database.
- g10: tests use invented fixtures and Argon2Params::insecure_for_tests() for the setup they run.
- g12: commit as 'Horizon 09 — … (Rentbook, Slice 1 …)'; no push.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | minScore |
|---|---|---|---|---|
| profile-state-matches-setup-check | rentbook_vault::profile_state must return Empty for exactly the folders begin_setup, confirm_setup_with and import_* accept, SetUp exactly when they refuse with AlreadySetUp, and Err(LeftoverDatabase) exactly when they refuse with LeftoverDatabase, because ensure_empty_profile is rebuilt on top of it. 10 = every folder shape below is tested and the old private check is gone; 8 = shared check plus the listed tests; below 7 = two checks that can drift or an untested shape. | crates/rentbook-vault/src/vault.rs has one presence check: ensure_empty_profile's body calls profile_state (or is deleted with its four callers switched to it) and no second `dir.join(KEYFILE_NAME).try_exists()` check is left for the empty-folder decision<br>cargo test -p rentbook-vault --test profile_state passes and covers: folder does not exist -> Empty; empty folder -> Empty; folder holding only a dot-prefixed `.rentbook.db.setup-tmp-…` file -> Empty; after confirm_setup_with -> SetUp; only rentbook.db -> Err(VaultError::LeftoverDatabase); only rentbook.keyfile (database missing) -> SetUp<br>a test in tests/profile_state.rs asserts begin_setup succeeds on a folder exactly when profile_state returned Empty (checked on at least the Empty, SetUp and leftover-database folders)<br>cargo test -p rentbook-vault --test setup_and_unlock --test import passes with those two files unedited (git diff --stat shows no change to them), proving AlreadySetUp / LeftoverDatabase refusals still behave the same<br>profile_state on a missing folder does not create it (the folder still does not exist after the call) | profile_state uses fs::read_dir and returns SetUp for any non-empty folder, so a folder holding only a dot-temp file from an interrupted setup shows the Unlock screen instead of Setup<br>profile_state maps a missing folder's NotFound io error to Err(VaultError::Io) instead of Empty, so first launch fails before the app has created app_data_dir<br>keyfile-present-but-database-missing is reported as Empty, so the app offers Setup and begin_setup then refuses with AlreadySetUp<br>ensure_empty_profile is left as is and profile_state is a second copy of the same two checks, so the two can drift | 8 |
| profile-state-read-only | profile_state must decide from file presence alone: it takes no password or Argon2Params, never reads the keyfile's contents or opens rentbook.db, and never creates, writes or deletes anything in or around the profile folder. 10 = every bullet holds and a byte-snapshot test proves it on a set-up folder; 8 = body uses only presence checks and the missing-folder test passes; below 7 = the query opens the database, reads the keyfile or creates the folder. | profile_state's signature is `pub fn profile_state(dir: &Path) -> Result<ProfileState, VaultError>` (no password, no Argon2Params, no migrations argument)<br>profile_state's body calls no read_keyfile, Connection::open, fs::write, write_atomic, create_dir/create_dir_all or remove_file (checked by reading the function in crates/rentbook-vault/src/vault.rs)<br>a test in tests/profile_state.rs snapshots every file's bytes in a set-up TempDir, calls profile_state, and the snapshot is identical afterwards<br>a test calls profile_state on a TempDir path that does not exist and asserts the path still does not exist afterwards | profile_state calls read_keyfile to check the keyfile parses, so a launch on a damaged keyfile shows an error instead of the Unlock screen that would report it properly<br>profile_state calls fs::create_dir_all on the folder 'to be safe', so the query has a side effect the app's setup hook is meant to own<br>profile_state opens rentbook.db to check it is a real SQLite file, which needs the database key and leaks the decision into storage code | 8 |
| profile-state-public-surface | The phase must add exactly ProfileState and profile_state to rentbook-vault's public API and keep KEYFILE_NAME, DATABASE_NAME and ensure_empty_profile private, so the app depends on a stable answer rather than on file names. 10 = every bullet holds and profile_state has a doc comment naming its three outcomes; 8 = re-exports present and the three private items stay private; below 7 = a file-name constant or ensure_empty_profile made pub. | crates/rentbook-vault/src/lib.rs re-exports ProfileState and profile_state<br>`grep -nE 'pub (const\|static) (KEYFILE_NAME\|DATABASE_NAME)\|pub fn ensure_empty_profile' crates/rentbook-vault/src` prints nothing<br>ProfileState derives at least Debug, Clone, Copy, PartialEq and Eq, so tests and the app can compare it with assert_eq!<br>profile_state has a /// doc comment stating Empty, SetUp and the LeftoverDatabase error<br>cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass | KEYFILE_NAME is made pub so the app can check for the keyfile itself, which is exactly the coupling the query exists to avoid<br>ProfileState is defined but not re-exported from lib.rs, so the app has to name rentbook_vault::vault::ProfileState and clippy flags nothing because the item is still reachable<br>ProfileState has no PartialEq, so tests fall back to matches! and the leftover-database case is never compared exactly | 8 |

Healer hint: If ensure_empty_profile and profile_state disagree on a missing folder or a keyfile-only folder, make ensure_empty_profile a three-line match on profile_state and add the missing-folder and keyfile-only cases to tests/profile_state.rs.

</details>

### Phase 2 — Add new password after recovery to vault

Technical ID: `vault-recovery-new-password` · rentbook-vault (encrypted storage crate) · infrastructure · small

**Goal** — Give rentbook-vault a recovery-only way to set a new password after opening the vault with the 24 recovery words (invariant INV-S16), without needing the old password and without changing the recovery wrap or the database.

**Why** — Someone who forgot their password can open the vault with the recovery words but cannot then pick a new password, because the existing change_password needs the old one. A RecoveredVault type returned only by recover_with_words_with carries the new-password operation, so a vault opened by password has no path to it and an unattended unlocked session cannot be taken over.

**Changes**
- Add `pub struct RecoveredVault` (privately wraps an UnlockedVault) and `pub fn recover_with_words_with(dir: &Path, words: &str, extra: &[Migration]) -> Result<RecoveredVault, VaultError>` doing what unlock_with_recovery_words_with does but returning RecoveredVault; keep unlock_with_recovery_words_with unchanged (vault and store tests call it).
- Add `RecoveredVault::set_new_password(self, new_password: &str, params: Argon2Params)`: reject an empty password (EmptyPassword), read_keyfile, Keyfile::with_new_password(&master, new_password, params), check the new wrap opens with open_with_password(new_password), then write_atomic(dir.join(KEYFILE_NAME)) — change_password's sequence minus unwrapping a current password. On success return the UnlockedVault; on failure hand the RecoveredVault back with the error and leave the keyfile byte-for-byte unchanged.
- Give RecoveredVault only with_clock, record_activity, lock and an inactivity check delegated to the inner vault, so auto-lock can close it; it exposes no connection() and no export.
- Add a compile_fail doctest showing a vault from unlock_with_password_with has no set_new_password, modelled on the existing compile_fail doctest near vault.rs:66-80.
- Re-export RecoveredVault and recover_with_words_with from lib.rs in this phase.
- Add tests/recovery_new_password.rs (copy byte-compare helpers from tests/password_change.rs): inv_s16_old_password_stops_working_after_recovery_reset, inv_s16_new_password_and_same_recovery_words_unlock, inv_s16_recovery_wrap_and_database_bytes_unchanged, inv_s16_empty_new_password_keeps_keyfile_unchanged, inv_s16_locking_before_reset_keeps_old_password, plus one run with rentbook-store's extra migrations.
- Append to decisions.md the INV-S16 statement and: Spec §9 'No password reset' still holds — the recovery-only new password requires all 24 recovery words. Add 'Recovered vault' to GLOSSARY.md if vault terms are listed there.

**Files / areas**
- `crates/rentbook-vault/src/vault.rs`
- `crates/rentbook-vault/src/lib.rs`
- `crates/rentbook-vault/tests/recovery_new_password.rs`
- `docs/roadmaps/rentbook/decisions.md`
- `GLOSSARY.md`

**How to verify**
- Only a recovery-word unlock can set a new password without the old one — crates/rentbook-vault/src/vault.rs holds a ```compile_fail doctest calling set_new_password on the result of unlock_with_password_with, and `cargo test -p rentbook-vault --doc` passes (the doctest fails to compile for the expected reason, E0599, like the existing LockedVault doctest)
- INV-S16 re-wrap touches only the password wrap and fails safe — cargo test -p rentbook-vault --test recovery_new_password passes and contains tests named inv_s16_old_password_stops_working_after_recovery_reset, inv_s16_new_password_and_same_recovery_words_unlock, inv_s16_recovery_wrap_and_database_bytes_unchanged, inv_s16_empty_new_password_keeps_keyfile_unchanged and inv_s16_locking_before_reset_keeps_old_password
- A recovered vault can be locked and auto-locked without changing the keyfile — RecoveredVault has with_clock, record_activity, lock and an inactivity check that delegate to the inner UnlockedVault

**Done when** — rentbook-vault exports recover_with_words_with (returning a RecoveredVault whose set_new_password re-wraps the master key), proven by the inv_s16_* tests in tests/recovery_new_password.rs and a compile_fail doctest, with INV-S16 recorded in decisions.md and all cargo gates green.; and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g2: rentbook-vault keeps #![forbid(unsafe_code)].
- g3: no new dependency; existing '=' pins and tempfile '=3.27.0' untouched.
- g4: RecoveredVault and recover_with_words_with are pub and re-exported in this phase so clippy dead-code stays clean; all four cargo gates run before commit.
- g7: satisfies 'no password reset' because the operation needs all 24 recovery words; recorded in decisions.md.
- g8: the reset rewrites only the keyfile; no SQLite table, no leases.
- g9: the new open path is a *_with function taking extra migrations, so the app can pass rentbook_store::migrations().
- g10: tests named inv_s16_…, invented fixtures, Argon2Params::insecure_for_tests().
- g12: commit as 'Horizon 09 — … (Rentbook, Slice 1 …)'; no push.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | minScore |
|---|---|---|---|---|
| recovery-reset-type-gate | set_new_password must exist only on RecoveredVault, which only recover_with_words_with produces; a vault opened by password must have no path to it, and RecoveredVault must not expose the database. 10 = compile_fail doctest plus no From/into conversion plus no connection or export on RecoveredVault; 8 = doctest and no connection(); below 7 = any password-opened vault can reach the re-wrap. | crates/rentbook-vault/src/vault.rs holds a ```compile_fail doctest calling set_new_password on the result of unlock_with_password_with, and `cargo test -p rentbook-vault --doc` passes (the doctest fails to compile for the expected reason, E0599, like the existing LockedVault doctest)<br>RecoveredVault has no pub constructor, no `impl From<UnlockedVault> for RecoveredVault`, and no pub field; `grep -n "impl.*RecoveredVault" crates/rentbook-vault/src` shows only its own impl and Debug<br>RecoveredVault exposes no connection(), connection_mut(), change_password() or export_to(); its pub methods are only set_new_password, with_clock, record_activity, lock and an inactivity check<br>unlock_with_recovery_words_with keeps its signature and still returns UnlockedVault (crates/rentbook-store/tests/export_import_round_trip.rs and crates/rentbook-vault/tests/database.rs compile unedited)<br>lib.rs re-exports RecoveredVault and recover_with_words_with, and clippy -D warnings stays clean | set_new_password is added to UnlockedVault with a `opened_by_recovery: bool` field checked at runtime, so the type system no longer guarantees the gate and the compile_fail doctest cannot be written<br>RecoveredVault derefs to UnlockedVault (impl Deref) for convenience, which silently exposes connection() and export_to() before a new password is set<br>the compile_fail doctest fails for an unrelated reason (missing import or wrong function arity) so it passes without proving the gate | 8 |
| inv-s16-rewrap-safety | set_new_password must re-wrap the master key with change_password's sequence minus the current-password unwrap: reject an empty password, build the new keyfile, prove it opens with the new password, then write_atomic; on any failure the keyfile is byte-for-byte unchanged and the caller gets the RecoveredVault back. 10 = every inv_s16 test listed plus a store-migrations run and no leftover temp file; 8 = the listed inv_s16 tests pass; below 7 = any byte-compare missing. | cargo test -p rentbook-vault --test recovery_new_password passes and contains tests named inv_s16_old_password_stops_working_after_recovery_reset, inv_s16_new_password_and_same_recovery_words_unlock, inv_s16_recovery_wrap_and_database_bytes_unchanged, inv_s16_empty_new_password_keeps_keyfile_unchanged and inv_s16_locking_before_reset_keeps_old_password<br>inv_s16_recovery_wrap_and_database_bytes_unchanged compares the recovery part of the keyfile and the full rentbook.db bytes before and after the reset (byte helpers copied from tests/password_change.rs, e.g. recovery_wrap and database_bytes)<br>set_new_password with an empty string returns VaultError::EmptyPassword (as change_password does) together with the RecoveredVault, and the keyfile bytes are identical afterwards<br>set_new_password's body calls open_with_password(new_password) on the replacement keyfile before write_atomic, the same order as change_password<br>one test passes a non-empty extra migration list to recover_with_words_with (rentbook_store::migrations() from a test in crates/rentbook-store/tests/, or an invented Migration list in the vault test, since rentbook-vault has no rentbook-store dev-dependency) and after set_new_password the vault reopens with unlock_with_password_with and the same list without SchemaTooNew<br>after a successful reset the profile folder holds only rentbook.keyfile and rentbook.db (no dot-prefixed temporary file)<br>all new tests use Argon2Params::insecure_for_tests() | on an empty password set_new_password returns only Err(EmptyPassword) and drops the RecoveredVault, so the session loses the open vault and the person has to type 24 words again<br>set_new_password reuses Keyfile::seal with a freshly generated recovery key, which changes the recovery wrap and silently invalidates the words the person wrote down<br>the tests check that the new password unlocks but never byte-compare the database, so a re-wrap that also re-keys or rewrites rentbook.db passes<br>the store-migrations run is skipped, so recover_with_words_with is only proven on a vault with no store schema | 8 |
| recovered-vault-can-lock | RecoveredVault must be closable the same way as UnlockedVault (lock and an inactivity check driven by the injected clock), and closing it before set_new_password leaves the old password valid. 10 = lock and timed-out inactivity check both tested with FakeActivityClock and keyfile bytes compared; 8 = both exist and inv_s16_locking_before_reset_keeps_old_password passes; below 7 = no inactivity check on RecoveredVault. | RecoveredVault has with_clock, record_activity, lock and an inactivity check that delegate to the inner UnlockedVault<br>a test opens a RecoveredVault with FakeActivityClock, advances the clock past the timeout, runs the inactivity check, and gets a locked result; advancing less than the timeout keeps it open<br>inv_s16_locking_before_reset_keeps_old_password locks a RecoveredVault and then unlock_with_password_with succeeds with the OLD password and the keyfile bytes are unchanged | RecoveredVault only has lock(), so the app's auto-lock thread cannot close a vault left on the new-password step and it stays open forever<br>the inactivity check on RecoveredVault returns a LockOutcome whose Unlocked branch holds an UnlockedVault, handing the caller a full vault without a new password | 7 |

Healer hint: If the compile_fail doctest passes for the wrong reason or a failed set_new_password drops the vault, make set_new_password return Result<UnlockedVault, (RecoveredVault, VaultError)>, and keep the doctest's only error the missing set_new_password method (E0599) on the UnlockedVault from unlock_with_password_with.

</details>

### Phase 3 — Add Tauri app crate and React UI scaffold

Technical ID: `desktop-shell-scaffold` · desktop app shell (src-tauri crate + ui build) · cross-cutting · medium

**Goal** — Create the empty desktop app: a src-tauri crate (Tauri 2, the Rust side of the desktop app) in the Cargo workspace and a ui/ React + TypeScript app built with Vite, with a locked-down webview, and prove the empty window opens on this Mac through one documented npm script.

**Why** — Nothing desktop-related exists yet and the Tauri toolchain has never run on this machine. Getting an empty window to open first, with the security lockdown already in place, means the later command and screen phases cannot be blocked by a toolchain or build-config surprise.

**Changes**
- Add "src-tauri" to the workspace members in the root Cargo.toml.
- Create src-tauri/Cargo.toml (package rentbook-app, publish = false, lib + bin targets as in the Tauri 2 template) with tauri and tauri-build pinned to exact '=' versions, depending on rentbook-vault and rentbook-store by path; add no Tauri plugins (no shell, fs, http, dialog).
- Create src-tauri/src/lib.rs (a run() that builds the app with no commands yet) and main.rs calling it; put #![forbid(unsafe_code)] in lib.rs and main.rs, and if a Tauri macro will not compile under forbid, use #![deny(unsafe_code)] with a one-line comment giving the reason and record it in decisions.md.
- Create tauri.conf.json: one window titled Rentbook; build.frontendDist "../ui/dist", build.devUrl http://localhost:5173, beforeDevCommand/beforeBuildCommand running the ui scripts; app.security.csp "default-src 'self'; connect-src ipc: http://ipc.localhost" (Tauri 2's own IPC channel) and a devCsp that additionally allows only the local Vite dev server; no remote URLs anywhere.
- Create src-tauri/capabilities/default.json for the main window with an empty permissions list (no core:default, no plugin permissions); later phases add only the app's own command permissions.
- Add placeholder app icons in src-tauri/icons/ (generate with `npx tauri icon` from an invented plain image if tauri-build requires them).
- Create ui/ with Vite + React + TypeScript; scripts dev, build, typecheck (tsc --noEmit) and test (vitest run, jsdom, @testing-library/react); App.tsx shows only the word Rentbook; App.test.tsx is a smoke test that it renders; @tauri-apps/api as a dependency. Styles go in ui/src/styles/ (base.css plus an index.css that only imports others) so later screens add one file each.
- Create a root package.json with @tauri-apps/cli as a local devDependency and the script "tauri:dev": "tauri dev" (no global cargo-tauri); commit both npm lockfiles.
- Add node_modules/, ui/dist/ and src-tauri/gen/ to .gitignore.
- Add a short README.md section 'Run the desktop app': npm install at root and in ui/, then npm run tauri:dev.
- Check the Rust gates on a clean checkout where ui/dist does not exist; if tauri::generate_context! refuses a missing frontendDist, fix it without weakening the gates and record what was done in discoveries.md.
- Run npm run tauri:dev and confirm the empty window opens; record the first-build time and any toolchain issue in discoveries.md.

**Files / areas**
- `Cargo.toml`
- `Cargo.lock`
- `.gitignore`
- `package.json`
- `package-lock.json`
- `README.md`
- `src-tauri/Cargo.toml`
- `src-tauri/build.rs`
- `src-tauri/tauri.conf.json`
- `src-tauri/capabilities/default.json`
- `src-tauri/icons/`
- `src-tauri/src/main.rs`
- `src-tauri/src/lib.rs`
- `ui/package.json`
- `ui/package-lock.json`
- `ui/index.html`
- `ui/vite.config.ts`
- `ui/tsconfig.json`
- `ui/src/main.tsx`
- `ui/src/App.tsx`
- `ui/src/App.test.tsx`
- `ui/src/styles/index.css`
- `ui/src/styles/base.css`
- `docs/roadmaps/rentbook/discoveries.md`
- `docs/roadmaps/rentbook/decisions.md`

**How to verify**
- CSP, capabilities and plugins are locked down from the first commit — src-tauri/tauri.conf.json app.security.csp is "default-src 'self'; connect-src ipc: http://ipc.localhost" (not null, not missing)
- Rust gates pass on a clean checkout with no ui/dist — `rm -rf ui/dist && cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check` passes from the repo root
- Dependencies pinned and the dev command works from a fresh clone — every entry under [dependencies], [build-dependencies] and [dev-dependencies] of src-tauri/Cargo.toml that is not a path dependency has a version starting with '=' (check with `grep -nE 'version *= *"[^=]' src-tauri/Cargo.toml` printing nothing and no bare `name = "2"` line)

**Done when** — Running the documented `npm run tauri:dev` from the repo root opens an empty Rentbook window on this Mac, built from the new src-tauri workspace crate and the ui/ Vite app with CSP default-src 'self' and an empty capabilities file, while cargo build/test/clippy/fmt and the ui typecheck, test and build scripts pass.; and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g2: src-tauri carries #![forbid(unsafe_code)], or deny with a recorded reason if Tauri macros require it.
- g3: src-tauri pins every external crate with '=' to match the vault and store crates.
- g4: the workspace now includes src-tauri; all four cargo gates must pass on a clean checkout without ui/dist, checked explicitly in this phase.
- g5: no shell, fs or http plugins; the UI holds no logic.
- g6: strict CSP default-src 'self', no remote URLs, capabilities list empty until the app's own commands exist.
- g7: no setup, unlock or lock behaviour exists yet in this phase; nothing here weakens those rules.
- g9: no vault open path exists yet; the next phases add them with rentbook_store::migrations().
- g12: commit format 'Horizon 09 — …'; no push.

**Rollback** — Remove "src-tauri" from the workspace members and delete src-tauri/, ui/, the root package.json/package-lock.json and the added .gitignore and README lines; no crate outside src-tauri changes.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | minScore |
|---|---|---|---|---|
| webview-lockdown | The webview may load only its own bundle and talk only to Tauri's IPC: production CSP default-src 'self' with only the IPC connect-src, a dev CSP that adds only the local Vite server, an empty permissions list, and no Tauri plugin anywhere. 10 = every bullet holds and index.html loads nothing remote; 8 = CSP and empty capabilities correct; below 7 = core:default or any plugin or remote origin present. | src-tauri/tauri.conf.json app.security.csp is "default-src 'self'; connect-src ipc: http://ipc.localhost" (not null, not missing)<br>app.security.devCsp adds only http://localhost:5173 and ws://localhost:5173 (no `*`, no `https:`, no other host), and allows @vitejs/plugin-react's inline React refresh preamble without 'unsafe-inline' — through Tauri's automatic script hashing (app.security.dangerousDisableAssetCspModification left false), an explicit 'sha256-…' hash of the preamble in devCsp's script-src, or by turning fast refresh off; npm run tauri:dev shows no CSP violation in the webview console<br>app.security.csp (production) contains no 'unsafe-inline', no 'unsafe-eval' and no localhost origin; any dev-only allowance lives in devCsp alone<br>src-tauri/capabilities/default.json targets the main window only and its permissions array is [] (no "core:default", no "*:default")<br>`grep -E 'tauri-plugin-' src-tauri/Cargo.toml` and `grep -E '@tauri-apps/plugin-' ui/package.json package.json` both print nothing<br>`grep -rnE 'https?://' ui/index.html ui/src` finds no remote URL (no CDN font, script or stylesheet) | the Tauri 2 template's capabilities file is kept with "core:default", which grants window, event, path and app commands the app never needs<br>csp stays null from the create-tauri-app template because no screen needs it yet<br>devCsp is set to "default-src * 'unsafe-inline'" to make Vite HMR work, and is later copied into csp<br>ui/index.html pulls a Google Font or the Vite template's remote logo | 8 |
| rust-gates-without-ui-build | Adding src-tauri to the workspace must not make cargo build, test or clippy depend on having run the UI build first, and must not lower any gate. 10 = the exact command below passes and no lint is allowed away; 8 = it passes with one documented workaround in build.rs or config; below 7 = the gates pass only after npm run build. | `rm -rf ui/dist && cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check` passes from the repo root<br>no `#![allow(...)]`, `#[allow(clippy::...)]` or `-A` flag was added to make src-tauri pass clippy (`grep -rn 'allow(' src-tauri/src` shows none, or each has a one-line reason)<br>src-tauri/src/lib.rs and main.rs start with #![forbid(unsafe_code)], or #![deny(unsafe_code)] with a one-line comment naming the Tauri macro that needs it<br>root Cargo.toml members lists "src-tauri" and src-tauri/Cargo.toml has publish = false | tauri::generate_context!() fails with 'frontendDist ../ui/dist doesn't exist' on a fresh clone, and the developer only ever ran cargo after npm run build so never saw it<br>the fix creates an empty ui/dist/.gitkeep that is committed and then shadows the real build output<br>#![forbid(unsafe_code)] is dropped silently because generate_context! emitted an unsafe block, with no comment and no deny replacement | 8 |
| pinned-and-local-toolchain | Every external crate in src-tauri is pinned with '=' like the vault and store crates, the Tauri CLI comes from a local devDependency, both npm lockfiles are committed, and the README command is the one that actually starts the app. 10 = a fresh clone following README alone opens the window; 8 = pins, lockfiles and scripts correct; below 7 = a caret version or a global-CLI step. | every entry under [dependencies], [build-dependencies] and [dev-dependencies] of src-tauri/Cargo.toml that is not a path dependency has a version starting with '=' (check with `grep -nE 'version *= *"[^=]' src-tauri/Cargo.toml` printing nothing and no bare `name = "2"` line)<br>root package.json lists @tauri-apps/cli under devDependencies and has the script "tauri:dev": "tauri dev"; package-lock.json and ui/package-lock.json are tracked (`git ls-files package-lock.json ui/package-lock.json` prints both)<br>ui/package.json has dev, build, typecheck (tsc --noEmit) and test (vitest run) scripts, and `npm --prefix ui run typecheck && npm --prefix ui test && npm --prefix ui run build` passes; App.test.tsx asserts the text Rentbook renders<br>tauri.conf.json build.devUrl port matches the Vite dev server port (ui/vite.config.ts sets server.port 5173 with strictPort: true) and frontendDist is "../ui/dist"<br>README.md's 'Run the desktop app' section names only npm install (root and ui/) and npm run tauri:dev, with no `cargo install tauri-cli` or `cargo tauri` step<br>.gitignore lists node_modules/, ui/dist/ and src-tauri/gen/ | tauri-build in [build-dependencies] is left as "2" from the template while tauri itself is pinned, because the pin was only applied to [dependencies]<br>beforeDevCommand is "npm run dev" without a cwd or --prefix ui, so tauri dev runs it in the repo root where no dev script exists<br>Vite falls back to port 5174 when 5173 is busy (no strictPort) and the window shows a blank page or connection error<br>only the root lockfile is committed and ui/ resolves different React and Vite versions on the next install | 8 |

Healer hint: If cargo build fails on a clean checkout because ui/dist is missing, make the Rust side tolerate the missing folder (for example a build.rs that creates an empty ui/dist when absent, ignored by git) rather than committing a dist folder or skipping the check.

</details>

### Phase 4 — Add vault session and its Tauri commands

Technical ID: `vault-session-commands` · src-tauri vault session and commands · application · medium

**Goal** — Add the single Rust-side vault session (the app's one state: NoProfile, PendingSetup, Locked, Recovered or Unlocked) and thin Tauri commands, the only calls the UI can make, for profile state, setup, unlock, recovery with a new password, lock, activity and auto-lock.

**Why** — The screens need a narrow, tested way into the vault that keeps passwords, keys and the database in Rust. Holding the session in Rust and testing every command against a temporary folder proves setup, unlock, recovery and locking work before any screen is built.

**Changes**
- In session.rs add a Session holding std::sync::Mutex<SessionState> (enum NoProfile / PendingSetup(PendingSetup) / Locked / Recovered(RecoveredVault) / Unlocked(UnlockedVault)), the profile folder path, the Argon2Params, the inactivity timeout and an optional clock injector for tests. Move vaults in and out with std::mem::replace because lock and lock_if_inactive consume the vault; never hold the Mutex across an .await.
- Write each command as a plain function on Session (tested directly, no Tauri runtime) plus a thin #[tauri::command] wrapper in commands/*.rs: session_state (calls rentbook_vault::profile_state when not unlocked), begin_setup(currency, password) returning the 24 words once, confirm_setup(typed_words), unlock_with_password(password), recover_with_words(words), set_new_password(new_password), lock, record_activity. Opening paths use confirm_setup_with, unlock_with_password_with and recover_with_words_with with rentbook_store::migrations().
- Accept passwords and words as String and wrap them in zeroize::Zeroizing on arrival; return no key material, only state names and the recovery words from begin_setup.
- Validate the currency against a fixed app list (ILS, USD, EUR) then rentbook_core::shared::Currency::new; keep the list in src-tauri, not rentbook-core.
- In error.rs add a serde-serializable CommandError { kind, message } mapped from VaultError plus app kinds Locked, WrongState and InvalidCurrency; every command that needs an unlocked vault returns kind Locked when the session is not unlocked. A confirm_setup mismatch keeps PendingSetup so the person can retry.
- Run the Argon2 work (about 1 s) off the main thread: make the setup, unlock, recovery and new-password wrappers async and call the session inside tauri::async_runtime::spawn_blocking with the session managed as Arc<Session>.
- Add a check_auto_lock function that calls lock_if_inactive (UnlockedVault) or the RecoveredVault inactivity check with the session timeout, and in lib.rs spawn one background thread that calls it every 30 s; use rentbook_vault::DEFAULT_INACTIVITY_TIMEOUT in the app. Resolve the profile folder from the app data directory in the setup hook and create it if missing.
- Register the commands in generate_handler!, declare them in build.rs through tauri_build's app manifest, and list only their allow-* permissions in capabilities/default.json.
- Add zeroize (and serde, for CommandError) to src-tauri/Cargo.toml pinned with '=' matching versions already in Cargo.lock; add tempfile '=3.27.0' as a dev-dependency.
- Add src-tauri/tests/commands.rs over a TempDir with Argon2Params::insecure_for_tests() and FakeActivityClock: empty folder reports setup needed; setup happy path; setup mismatch writes nothing and keeps pending; unlock with right password; wrong password returns WrongPassword and leaves the folder unchanged; recovery then set_new_password then unlock with the new password; set_new_password refused when the session was opened by password; lock then commands return Locked; auto-lock after advancing the fake clock past the timeout, and record_activity preventing it; setup -> lock -> unlock round trip with the store migrations.
- lock also works from the Recovered state (it locks the inner vault, keyfile untouched); add a Rust test: recover_with_words, then lock, then unlock_with_password with the OLD password succeeds.

**Files / areas**
- `src-tauri/src/lib.rs`
- `src-tauri/src/session.rs`
- `src-tauri/src/error.rs`
- `src-tauri/src/commands/mod.rs`
- `src-tauri/src/commands/profile.rs`
- `src-tauri/src/commands/setup.rs`
- `src-tauri/src/commands/unlock.rs`
- `src-tauri/src/commands/recovery.rs`
- `src-tauri/src/commands/lock.rs`
- `src-tauri/build.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/Cargo.toml`
- `src-tauri/tests/commands.rs`

**How to verify**
- Every failing command leaves the session in the state it started in — src-tauri/tests/commands.rs: unlock_with_password with a wrong password returns kind "WrongPassword", session_state afterwards still reports Locked/set up, and a snapshot of every file in the TempDir is byte-identical before and after
- Registered, declared and permitted commands are the same list — the names session_state, begin_setup, confirm_setup, unlock_with_password, recover_with_words, set_new_password, lock and record_activity appear in each of: the generate_handler! call in src-tauri/src/lib.rs, the commands list in src-tauri/build.rs (tauri_build::AppManifest::commands or equivalent), and capabilities/default.json as "allow-<name>" with underscores turned to dashes as Tauri generates them
- Passwords and words are zeroized on arrival and no key leaves Rust — every command parameter named password, new_password, words or typed_words is moved into Zeroizing::new(...) on the first line of the wrapper or Session method (`grep -n Zeroizing src-tauri/src`)
- Argon2 work runs on a blocking thread without holding the lock across await — in src-tauri/src/commands/*.rs the setup, unlock, recovery and new-password wrappers are `async fn` and each calls tauri::async_runtime::spawn_blocking
- Auto-lock closes Unlocked and Recovered vaults and every open path uses store migrations — src-tauri/tests/commands.rs with FakeActivityClock: advancing to one second under the timeout and calling check_auto_lock leaves the session unlocked; advancing to the timeout locks it and the next record_activity returns kind "Locked"

**Done when** — src-tauri exposes the session_state, begin_setup, confirm_setup, unlock_with_password, recover_with_words, set_new_password, lock and record_activity commands over one Rust vault session with background auto-lock, proven by src-tauri/tests/commands.rs passing under cargo test --workspace with clippy and fmt clean.; and every check under *How to verify* passes its bar.

**Depends on** — Add profile check to the vault, Add new password after recovery to vault, Add Tauri app crate and React UI scaffold

**Guards**
- g1: the currency list lives in src-tauri; rentbook-core gains no dependency or list.
- g2: src-tauri keeps its unsafe_code attribute from the scaffold phase.
- g3: new external crates in src-tauri pinned with '='.
- g4: every command function has a non-test caller (its wrapper); all four cargo gates run before commit.
- g5: keys, crypto and the database stay in Rust; commands return only state names, errors and the one-time recovery words.
- g6: commands are thin and call the vault directly (the session stands in for the application service); capabilities allow only these commands.
- g7: auto-lock defaults to 15 min and closes the DB and wipes the key; wrong password changes nothing; recovery still needs all 24 words.
- g8: src-tauri touches no SQLite tables; it calls vault and store public functions only.
- g9: every open path uses a *_with function fed rentbook_store::migrations(), with a setup -> lock -> unlock test.
- g10: invented fixtures, insecure_for_tests() params, FakeActivityClock.
- g12: commit format 'Horizon 09 — …'; no push.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | minScore |
|---|---|---|---|---|
| state-preserved-on-error | Commands move vaults in and out of the Mutex with mem::replace; any error must put the original state back, so a wrong password stays Locked, a word mismatch stays PendingSetup, a refused new password stays Recovered, and the profile folder bytes are unchanged. 10 = a test per error path asserts both the session state and the folder bytes; 8 = state asserted for each listed path; below 7 = any path leaves a placeholder state. | src-tauri/tests/commands.rs: unlock_with_password with a wrong password returns kind "WrongPassword", session_state afterwards still reports Locked/set up, and a snapshot of every file in the TempDir is byte-identical before and after<br>confirm_setup with one wrong word returns kind "NotConfirmed", the TempDir is still empty, and a second confirm_setup with the right words succeeds without calling begin_setup again<br>set_new_password("") from the Recovered state returns kind "EmptyPassword" and a following set_new_password with a real password succeeds<br>a test unlocks with unlock_with_password (session Unlocked, opened by password), calls set_new_password("new"), gets kind "WrongState", session_state still reports unlocked, and rentbook.keyfile is byte-identical before and after<br>begin_setup with currency "GBP" (valid ISO but not in the app list) returns kind "InvalidCurrency" and the session stays NoProfile; "ILS", "USD" and "EUR" are accepted<br>after lock, every command that needs an open vault (set_new_password, record_activity, lock) returns kind "Locked" rather than panicking or returning WrongState | unlock takes the state with mem::replace(&mut *state, SessionState::NoProfile), calls unlock_with_password_with(...)? and the ? returns early, leaving the session as NoProfile so the UI shows Setup after one wrong password<br>confirm_setup consumes PendingSetup on a mismatch, so the person must restart setup and see new words<br>begin_setup validates with rentbook_core Currency::new only, which accepts any three uppercase letters such as GBP | 8 |
| command-registry-consistent | Each #[tauri::command] must appear in generate_handler!, in build.rs's app manifest, and as allow-<name> in capabilities/default.json, with nothing else allowed; otherwise the real app refuses a call that cargo test never exercised. 10 = the three lists are identical and a test or script compares them; 8 = identical by inspection; below 7 = any command missing from one list or an extra permission present. | the names session_state, begin_setup, confirm_setup, unlock_with_password, recover_with_words, set_new_password, lock and record_activity appear in each of: the generate_handler! call in src-tauri/src/lib.rs, the commands list in src-tauri/build.rs (tauri_build::AppManifest::commands or equivalent), and capabilities/default.json as "allow-<name>" with underscores turned to dashes as Tauri generates them<br>capabilities/default.json permissions contain no entry other than those eight allow-* entries (no core:*, no plugin entries)<br>each #[tauri::command] wrapper is at most a few lines that call a Session method; no vault function is called directly from commands/*.rs except through Session<br>every Session command method has a non-test caller (its wrapper), so cargo clippy --workspace --all-targets -- -D warnings is clean | record_activity is added to generate_handler! but not to build.rs's manifest, so no allow-record-activity permission is generated and the real app rejects it while all Rust tests pass<br>capabilities lists "allow-unlock-with-password" while build.rs declares "unlock", so the permission name does not exist and tauri dev fails at startup<br>core:default is added back to get event emitting working for auto-lock | 8 |
| secrets-stay-in-rust | Commands accept the password, recovery words and new password as String, wrap them in zeroize::Zeroizing before any other use, and return only state names, error kinds and messages, and the one-time recovery words from begin_setup. 10 = all bullets plus CommandError messages proven free of input text; 8 = Zeroizing on every secret argument and no key type in any return; below 7 = a secret logged or echoed. | every command parameter named password, new_password, words or typed_words is moved into Zeroizing::new(...) on the first line of the wrapper or Session method (`grep -n Zeroizing src-tauri/src`)<br>no command's return type contains MasterKey, DbKey, Keyfile, a path to the profile folder, or the currency setup has not yet confirmed; begin_setup returns the 24 words and nothing else secret<br>CommandError serializes as {kind, message} where message comes from VaultError's Display text (for example "wrong password"), and a test asserts a WrongPassword error's message does not contain the password that was typed<br>no `#[derive(Debug)]` on a struct holding a password and no println!/eprintln!/log call that formats a command argument (`grep -nE 'println\|eprintln\|dbg!' src-tauri/src` shows none touching arguments)<br>zeroize and serde in src-tauri/Cargo.toml are pinned with '=' to the versions already in Cargo.lock (zeroize =1.9.2) | CommandError's message is built with format!("{err:?} for input {password}") while debugging and left in<br>the async wrapper clones the password String into the spawn_blocking closure and only the clone is zeroized<br>session_state returns the profile folder path so the UI can show it, leaking app_data_dir to the webview | 8 |
| argon2-off-main-thread | begin_setup, confirm_setup, unlock_with_password, recover_with_words and set_new_password wrappers must be async and run the Session call inside tauri::async_runtime::spawn_blocking on an Arc<Session>, with the std Mutex guard never alive across an .await. 10 = all five wrappers follow this and a comment or test shows why; 8 = all five async with spawn_blocking; below 7 = any of them a plain sync command. | in src-tauri/src/commands/*.rs the setup, unlock, recovery and new-password wrappers are `async fn` and each calls tauri::async_runtime::spawn_blocking<br>the session is registered with app.manage(Arc<Session>) (or a State whose inner clone moves into the closure) and the Mutex is locked only inside the blocking closure<br>cargo clippy --workspace --all-targets -- -D warnings reports no await_holding_lock<br>the auto-lock background thread takes the same Mutex for each check and releases it between checks (no lock held while sleeping) | unlock_with_password is a plain sync #[tauri::command] fn, which Tauri 2 runs on the main thread, freezing the window for about a second per attempt<br>the async wrapper locks the Mutex, then awaits spawn_blocking with the guard still alive in scope<br>the background thread locks the session and then sleeps 30 s inside the guard, blocking every command | 7 |
| auto-lock-and-store-migrations | check_auto_lock must lock an Unlocked or Recovered vault once the session timeout has passed on the injected clock, record_activity must postpone it, and every open path must pass rentbook_store::migrations(). 10 = boundary tests just under and at the timeout plus Recovered-state auto-lock; 8 = the listed tests pass; below 7 = plain unlock variants used anywhere. | src-tauri/tests/commands.rs with FakeActivityClock: advancing to one second under the timeout and calling check_auto_lock leaves the session unlocked; advancing to the timeout locks it and the next record_activity returns kind "Locked"<br>a test calls record_activity, advances by most of the timeout, and check_auto_lock does not lock<br>a test recovers with words, advances the clock past the timeout, calls check_auto_lock, and the session is locked; unlock_with_password with the OLD password then succeeds<br>`grep -rnE 'rentbook_vault::(unlock_with_password\|confirm_setup)\b\|vault::(unlock_with_password\|confirm_setup)\(\|unlock_with_recovery_words' src-tauri/src` prints nothing, and no `use rentbook_vault::{…}` list in src-tauri/src imports unlock_with_password or confirm_setup without the _with suffix (the app's own command functions of those names are not vault calls and do not match)<br>every match of `grep -rnE '(confirm_setup_with\|unlock_with_password_with\|recover_with_words_with)\(' src-tauri/src` passes rentbook_store::migrations() (or a binding of it) as the extra-migrations argument<br>a test runs setup -> lock -> unlock_with_password through Session and the unlock succeeds (no SchemaTooNew)<br>the app uses rentbook_vault::DEFAULT_INACTIVITY_TIMEOUT (15 * 60 seconds) and the background check runs every 30 s; the profile folder comes from app_data_dir() resolved in the setup hook, never from a command argument | check_auto_lock matches only SessionState::Unlocked, so a vault left on the new-password step after recovery stays open forever<br>the background thread is spawned but the test helper builds Session without a clock injector, so the tests pass by calling lock directly and auto-lock is never proven<br>the timeout is hard-coded as 900 in src-tauri instead of using DEFAULT_INACTIVITY_TIMEOUT, so the two can drift | 8 |

Healer hint: If a wrong-password or word-mismatch test shows the session in the wrong state, rewrite that Session method to take the state out, match on the vault call's Result, and put the original value back in the Err arm instead of returning early with ?.

</details>

### Phase 5 — Add Setup, Unlock and Lock screens

Technical ID: `setup-unlock-lock-screens` · ui screens (React webview) · interface · medium

**Goal** — Build the React screens that drive the vault session: Setup (currency, password twice, show the 24 recovery words once, type them all back), Unlock (password, clear wrong-password error), and an unlocked placeholder home with a Lock button, returning to Unlock after any lock or auto-lock.

**Why** — This is the first time a person can create and open their encrypted vault through the app. The UI only mirrors the Rust session and never sees keys, so its job is input, display and moving between screens.

**Changes**
- Add ui/src/ipc/contract.ts listing every command name, its argument and result types and the CommandError kind codes exactly as src-tauri defines them, and invoke.ts as the only place that calls @tauri-apps/api invoke (screens import from it, tests mock it).
- In App.tsx ask session_state at launch and show Setup for an empty profile and Unlock for a set-up one; any command returning kind Locked switches to Unlock.
- SetupScreen: pick a currency from the fixed list, password typed twice (mismatch caught before calling Rust), call begin_setup, show the 24 words once with no copy or print button, then require all 24 typed back and call confirm_setup; show NotConfirmed as a clear error and keep the words step so the person can retry.
- UnlockScreen: password field, call unlock_with_password; show WrongPassword as a clear message (the 'Use recovery words' link arrives with the Recovery screen in the next phase).
- HomeScreen: placeholder 'Vault unlocked' with a Lock button calling lock and returning to Unlock.
- Add activity.ts: while unlocked, listen for real keydown/pointerdown/wheel input and call record_activity at most once every 30 s; poll session_state every 30 s so an auto-lock moves the UI to Unlock. No timers ever call record_activity.
- Clear password and word inputs on submit and when the screen changes; keep no secret in global state.
- Add one stylesheet per screen under ui/src/styles/screens/ imported from ui/src/styles/index.css.
- Add Vitest + Testing Library tests with invoke mocked: Setup happy path and word-mismatch error; Unlock happy path and wrong-password error; Home lock returns to Unlock; a Locked error from any call shows Unlock; activity is not reported without user input.
- When session_state returns the LeftoverDatabase error kind, App shows one plain message screen explaining the profile folder holds a leftover database from an interrupted setup and must be checked by hand (nothing is deleted); add one Vitest case for it.

**Files / areas**
- `ui/src/ipc/contract.ts`
- `ui/src/ipc/invoke.ts`
- `ui/src/App.tsx`
- `ui/src/App.test.tsx`
- `ui/src/activity.ts`
- `ui/src/screens/SetupScreen.tsx`
- `ui/src/screens/SetupScreen.test.tsx`
- `ui/src/screens/UnlockScreen.tsx`
- `ui/src/screens/UnlockScreen.test.tsx`
- `ui/src/screens/HomeScreen.tsx`
- `ui/src/screens/HomeScreen.test.tsx`
- `ui/src/styles/index.css`
- `ui/src/styles/screens/setup.css`
- `ui/src/styles/screens/unlock.css`
- `ui/src/styles/screens/home.css`

**How to verify**
- UI command names, argument keys and error kinds match the Rust commands — every command name in ui/src/ipc/contract.ts appears in generate_handler! in src-tauri/src/lib.rs, and every name there appears in contract.ts
- Setup shows the words once, needs all 24 back, and writes nothing on a mismatch — ui/src/screens/SetupScreen.test.tsx: different passwords in the two fields show an error and the mocked invoke is never called with 'begin_setup'
- Any lock, from any call, lands on Unlock; launch routes by profile state — App tests: session_state reporting an empty profile renders SetupScreen; a set-up profile renders UnlockScreen; kind "LeftoverDatabase" renders a message saying the folder holds a database from an interrupted setup, with no delete action
- Activity comes only from real input, and secrets do not outlive their field — a test with vi.useFakeTimers shows Home, advances 20 minutes with no input events, and record_activity was never called

**Done when** — The ui/ app shows Setup for an empty profile and Unlock for a set-up one, completes setup with the 24 words typed back, unlocks, locks and returns to Unlock after auto-lock, with SetupScreen, UnlockScreen and HomeScreen tests passing under the ui test script and typecheck and build green.; and every check under *How to verify* passes its bar.

**Depends on** — Add vault session and its Tauri commands

**Guards**
- g5: the UI does no crypto, computes nothing and never sees keys; it only sends typed input and shows the words Rust returns.
- g6: the UI calls only the app's own commands through one invoke module; no network calls or remote assets.
- g7: setup shows the recovery words and requires them typed back; wrong password shows a clear error; lock and auto-lock return to Unlock.
- g12: commit format 'Horizon 09 — …'; no push.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | minScore |
|---|---|---|---|---|
| ipc-contract-matches-rust | ui/src/ipc/contract.ts must name each command, its argument object keys as Tauri 2 deserializes them (camelCase by default for snake_case Rust parameters), and the CommandError kinds exactly as src-tauri defines them, and invoke.ts must be the only importer of @tauri-apps/api. 10 = a check compares contract.ts with the Rust source automatically; 8 = names, keys and kinds match by inspection; below 7 = any mismatch the mocked tests cannot catch. | every command name in ui/src/ipc/contract.ts appears in generate_handler! in src-tauri/src/lib.rs, and every name there appears in contract.ts<br>for every multi-word Rust parameter (typed_words, new_password) the UI sends the key Tauri expects: camelCase (typedWords, newPassword) unless the Rust command uses #[tauri::command(rename_all = "snake_case")]<br>the error kind strings in contract.ts (including "WrongPassword", "NotConfirmed", "LeftoverDatabase", "Locked") equal the kind values src-tauri/src/error.rs serializes<br>`grep -rln '@tauri-apps/api' ui/src` lists only ui/src/ipc/invoke.ts (tests mock that module, not @tauri-apps/api)<br>`grep -rnE 'fetch\(\|XMLHttpRequest\|WebSocket\|crypto\.subtle\|argon' ui/src` finds nothing | SetupScreen calls invoke('confirm_setup', { typed_words }) while Tauri 2 expects typedWords, so the real app fails with 'missing required key typedWords' and every mocked Vitest test still passes<br>contract.ts spells the kind 'wrong_password' while serde serializes the Rust enum as 'WrongPassword', so the clear wrong-password message never appears in the real app<br>a screen imports invoke directly from @tauri-apps/api/core, bypassing the contract types | 8 |
| setup-words-shown-once | SetupScreen must catch a password mismatch before calling Rust, show the 24 words returned by begin_setup with no copy or print control, remove them from the page once the person moves to typing them back, and on NotConfirmed show a clear error while staying on the type-back step. 10 = tests prove each bullet including that words are absent from the DOM on the type-back step; 8 = happy path and mismatch tests; below 7 = words still in the DOM or a mismatch that loses the step. | ui/src/screens/SetupScreen.test.tsx: different passwords in the two fields show an error and the mocked invoke is never called with 'begin_setup'<br>after begin_setup resolves the 24 words are visible; after pressing the button to type them back, none of the 24 words is in the rendered DOM (queryByText returns null for each)<br>the words view has no button or menu labelled copy, print or download, and the word list has user-select: none in ui/src/styles/screens/setup.css<br>a rejected confirm_setup with kind "NotConfirmed" shows a visible error message, keeps the type-back field on screen, and a second submit calls confirm_setup again (not begin_setup)<br>the currency picker offers exactly ILS, USD and EUR | the words are hidden with CSS (display: none) on the type-back step but stay in the DOM, where devtools or a later bug can show them again<br>on NotConfirmed the screen jumps back to the start and calls begin_setup again, producing a new set of 24 words the person did not write down<br>the password mismatch check is done only in Rust, so a typo still costs a second of Argon2 work and a confusing error | 8 |
| lock-routing | App must choose Setup, Unlock or the leftover-database message from session_state at launch, and any command returning kind Locked, a Lock button press, or a session_state poll showing locked must switch to Unlock. 10 = all routes tested including a Locked error from a non-Home call and interval cleanup; 8 = launch routing, Lock button and one Locked-error test; below 7 = auto-lock only noticed on the next click. | App tests: session_state reporting an empty profile renders SetupScreen; a set-up profile renders UnlockScreen; kind "LeftoverDatabase" renders a message saying the folder holds a database from an interrupted setup, with no delete action<br>HomeScreen.test.tsx: pressing Lock calls invoke('lock') and UnlockScreen appears<br>a test where record_activity or another call rejects with kind "Locked" while Home is shown ends on UnlockScreen<br>with vi.useFakeTimers, advancing 30 s while Home is shown calls session_state, and a locked answer shows UnlockScreen; the interval is cleared when leaving Home (no session_state polls continue on Unlock in the test)<br>UnlockScreen.test.tsx: a rejected unlock_with_password with kind "WrongPassword" shows a clear message and stays on Unlock; a resolved one shows Home | the Locked kind is handled only inside HomeScreen's Lock button handler, so after auto-lock the person still sees 'Vault unlocked' until they click Lock<br>the 30 s poll is started in a useEffect without a cleanup, so each return to Home adds another interval<br>LeftoverDatabase falls through to a generic 'Something went wrong' with no explanation | 8 |
| activity-and-secret-hygiene | record_activity must be called only from keydown, pointerdown or wheel listeners while unlocked, at most once per 30 s, and never from a timer; password and word fields are cleared on submit and on screen change and never stored outside the field. 10 = fake-timer tests prove both no-input and throttling, and no secret reaches global state; 8 = no-input test plus clearing; below 7 = any timer-driven activity call. | a test with vi.useFakeTimers shows Home, advances 20 minutes with no input events, and record_activity was never called<br>a test fires 10 keydown events within 30 s and record_activity is called exactly once; one more keydown after 30 s more calls it again<br>listeners are removed when the screen leaves Home (no record_activity call after lock in the test)<br>after submitting Unlock or Setup the password and word inputs are empty, and no password or word string is held in React context, a module-level variable, localStorage or sessionStorage (`grep -rnE 'localStorage\|sessionStorage' ui/src` prints nothing)<br>password inputs use type="password" and the word inputs set autoComplete="off" and spellCheck={false} | activity.ts calls record_activity inside the same 30 s setInterval that polls session_state, so the vault never auto-locks when the person walks away<br>the throttle drops the leading call, so a person typing for under 30 s before a pause is never recorded<br>the typed password is kept in App state to retry unlock after a Locked error | 8 |

Healer hint: If the real app rejects a command the mocked tests pass, compare each invoke argument key in ui/src/ipc/contract.ts to the Rust parameter name converted to camelCase and fix the contract, not the screens.

</details>

### Phase 6 — Add Recovery screen with new password step

Technical ID: `recovery-screen` · ui screens (React webview) · interface · small

**Goal** — Let a person who forgot their password open the vault on a Recovery screen by typing the 24 recovery words, then require them to set a new password before reaching the unlocked home, and walk the whole flow once in the real app.

**Why** — Recovery is the only way back in after a forgotten password, and the person must leave it with a working new password. This phase also runs the real app end to end once, because mocked UI tests cannot catch a mismatch between UI command names and the Rust side.

**Changes**
- Add RecoveryScreen with two steps: type the 24 words and call recover_with_words (show WrongRecoveryKey, WrongWordCount, UnknownRecoveryWord and BadRecoveryChecksum as clear messages); then a new password typed twice calling set_new_password, after which App shows Home.
- Render a 'Use recovery words' link on UnlockScreen and a Back link from step one of Recovery to Unlock; leaving or auto-locking during the new-password step returns to Unlock and the old password still works (guaranteed by the vault).
- Add recovery.css under ui/src/styles/screens/ and import it from index.css.
- Add tests with invoke mocked: words then new password reaches Home; wrong words show the error; empty or mismatched new password is refused before calling Rust; a Locked error during step two shows Unlock.
- The user runs npm run tauri:dev by hand: setup -> lock -> unlock -> wrong password -> recover with words and set a new password -> unlock with the new password -> idle 15 min auto-lock; record the outcome in state.md and any surprises in discoveries.md.
- Leaving the new-password step (Back or closing the step) calls the lock command before returning to Unlock.

**Files / areas**
- `ui/src/screens/RecoveryScreen.tsx`
- `ui/src/screens/RecoveryScreen.test.tsx`
- `ui/src/screens/UnlockScreen.tsx`
- `ui/src/App.tsx`
- `ui/src/styles/screens/recovery.css`
- `ui/src/styles/index.css`
- `docs/roadmaps/rentbook/state.md`
- `docs/roadmaps/rentbook/discoveries.md`

**How to verify**
- Home is reachable after recovery only through a successful new password — RecoveryScreen.test.tsx: words then a matching new password calls recover_with_words, then set_new_password, then Home is shown
- Leaving or timing out during recovery locks the vault in Rust — a test presses Back on the new-password step and asserts invoke('lock') was called before UnlockScreen appears
- Each recovery-word error has its own clear message — ui/src/ipc/contract.ts lists the kinds "WrongRecoveryKey", "WrongWordCount", "UnknownRecoveryWord" and "BadRecoveryChecksum" as src-tauri/src/error.rs serializes them
- The real app completes the whole flow once on this Mac — npm run tauri:dev from the repo root opens the app and the user reports each of the seven steps worked in the running window, with the wrong password showing the clear message and no screen freeze during unlock

**Done when** — The Recovery screen opens the vault with the 24 words and requires a new password before Home, with RecoveryScreen tests passing under the ui test script and a recorded manual run of the full setup, lock, unlock, recovery and auto-lock flow in the real app.; and every check under *How to verify* passes its bar.

**Depends on** — Add Setup, Unlock and Lock screens

**Guards**
- g5: the UI sends typed words and passwords only; the vault re-wraps the key in Rust.
- g6: only the app's own commands are called; no network.
- g7: no password reset without the recovery words; the new-password step exists only after a recovery-word unlock.
- g12: commit format 'Horizon 09 — …'; no push.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | minScore |
|---|---|---|---|---|
| new-password-before-home | After recover_with_words succeeds the UI must show only the new-password step, including when App re-reads session_state and finds the Recovered state, and must reach Home only after set_new_password resolves. 10 = tests cover the re-read case and refusal before Rust; 8 = happy path and pre-Rust refusal tested; below 7 = any route from Recovered to Home without set_new_password. | RecoveryScreen.test.tsx: words then a matching new password calls recover_with_words, then set_new_password, then Home is shown<br>an empty new password, and two different new passwords, each show an error and the mocked invoke is never called with 'set_new_password'<br>a test where App launches (or polls) and session_state reports the Recovered state renders the new-password step, not Home and not Unlock<br>a rejected set_new_password shows its error and stays on the new-password step | App routes on session_state and treats any open vault as Home, so a 30 s poll or a window reload during the new-password step skips straight to Home<br>RecoveryScreen calls onUnlocked() as soon as recover_with_words resolves and shows the new-password form on top of Home, which is already mounted and polling<br>the new-password confirmation compares trimmed values, accepting a password with a trailing space that Rust stores differently | 8 |
| leaving-recovery-locks | Back or close on the new-password step must call lock before showing Unlock, a Locked error during that step must show Unlock, and the word and password fields must be cleared. 10 = all three tested and the words field is empty after a failure; 8 = Back calls lock and Locked shows Unlock; below 7 = Back only changes the screen. | a test presses Back on the new-password step and asserts invoke('lock') was called before UnlockScreen appears<br>a test where set_new_password rejects with kind "Locked" ends on UnlockScreen<br>UnlockScreen shows a 'Use recovery words' link that opens RecoveryScreen, and step one's Back link returns to Unlock without calling lock (nothing is open yet)<br>after any submit or screen change the 24-word input and the new-password inputs are empty | Back on the new-password step just sets screen='unlock', leaving a Recovered vault open in Rust with no password set until auto-lock 15 minutes later<br>step one's Back calls lock too, which returns kind Locked and shows an error on the Unlock screen | 8 |
| recovery-error-messages | WrongRecoveryKey, WrongWordCount, UnknownRecoveryWord and BadRecoveryChecksum must each map to a distinct plain message on step one, and UnknownRecoveryWord must name which word is wrong using the position Rust reports. 10 = all four tested and the position shown; 8 = all four mapped with WrongRecoveryKey tested; below 7 = a single generic 'wrong words' message. | ui/src/ipc/contract.ts lists the kinds "WrongRecoveryKey", "WrongWordCount", "UnknownRecoveryWord" and "BadRecoveryChecksum" as src-tauri/src/error.rs serializes them<br>RecoveryScreen.test.tsx has one case per kind, each asserting a different visible message<br>the UnknownRecoveryWord message shows the word number (the vault reports it as `position`; the test asserts the number appears, carried either as a field of CommandError or inside its message 'recovery word N is not in the word list')<br>after any of these errors the screen stays on step one and set_new_password is never called | all four kinds fall into a default branch that prints 'Wrong recovery words', so a person with one misspelled word re-types all 24<br>src-tauri's CommandError drops UnknownRecoveryWord's position, so the UI cannot say which word is wrong | 7 |
| real-app-walkthrough | Mocked tests cannot catch a command-name or argument mismatch, so the person runs npm run tauri:dev and walks setup -> lock -> unlock -> wrong password -> recovery with a new password -> unlock with the new password -> idle auto-lock, and afterwards the old password is refused, the new one unlocks, and the profile folder shows the expected files. 10 = full walk including the 15-minute auto-lock and the folder check; 8 = full walk with auto-lock seen; below 7 = any step skipped or worked around. | npm run tauri:dev from the repo root opens the app and the user reports each of the seven steps worked in the running window, with the wrong password showing the clear message and no screen freeze during unlock<br>after the walkthrough, `ls -la "$HOME/Library/Application Support/<identifier from src-tauri/tauri.conf.json>"` shows rentbook.keyfile and rentbook.db and no dot-prefixed temporary file<br>after the walkthrough, unlocking in the running window with the OLD (first) password shows the wrong-password message and the NEW password opens Home, proving the recovery reset replaced the password<br>the idle auto-lock was observed returning the window to Unlock without any click | the walkthrough stops at recovery because set_new_password's argument key does not match and the error is shown as a generic failure<br>auto-lock is checked only with a shortened timeout that was then left in the committed code instead of the 15-minute default<br>the window freezes for a second on each unlock because one wrapper was left synchronous | 7 |

Healer hint: If the new-password step can be skipped, make App route the Recovered session state to the new-password step explicitly and add a test where session_state returns Recovered.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: 15-min default inactivity timeout | present. pub const DEFAULT_INACTIVITY_TIMEOUT: Duration = 15*60 s at vault.rs:38, re-exported. UnlockedVault::record_activity(&mut self), lock_if_inactive(self, timeout) -> LockOutcome{Unlocked\|Locked}, lock(self) -> LockedVault. | crates/rentbook-vault/src/vault.rs | Use the constant. lock/lock_if_inactive consume self, so app session state must take the vault out and put it back (enum behind Mutex, mem::replace/Option::take). Dev/test override is just a different Duration. |
| needs: Send for Tauri managed state | present. trait ActivityClock: Send + Sync. UnlockedVault is Send but not Sync (rusqlite Connection). PendingSetup is Send+Sync. FakeActivityClock is Clone sharing Arc<Mutex<Instant>>; UnlockedVault::with_clock swaps the clock in. | crates/rentbook-vault/src/activity_clock.rs | std::sync::Mutex<SessionState> works as tauri::State with no vault change. Run Argon2 work in sync commands or spawn_blocking; never hold the Mutex across await. Session builder takes an optional clock for tests. |
| needs: knowing a vault was opened by recovery words | missing. unlock_with_recovery_words_with returns a plain UnlockedVault via private open_unlocked, same as password unlock. No field records how it was opened; no RecoveredVault type. | crates/rentbook-vault/src/vault.rs | Add the gate in rentbook-vault. Prefer a new fn returning a distinct type (e.g. RecoveredVault) that alone exposes set_new_password and converts into UnlockedVault; compile-time gate with a compile_fail doctest like vault.rs:66-80. Keep the existing recovery fn (callers in vault tests and store tests). |
| needs: recovery reset without current password | present (building blocks). Keyfile::with_new_password(&self, master, new_password, params) keeps recovery_wrap byte-for-byte (keyfile.rs test inv_s9_...). change_password (vault.rs:155) sequence: EmptyPassword check, read_keyfile, with_new_password, open_with_password(new) verify, write_atomic(dir.join(KEYFILE_NAME)). | crates/rentbook-vault/src/keyfile.rs | New op is ~6 lines in vault.rs (needs private read_keyfile, KEYFILE_NAME, master). Copy change_password minus the current-password unwrap. Atomic via write_atomic. Tests copy tests/password_change.rs byte-compare helpers. |
| needs: next INV-S id | present. Highest is INV-S15 (decisions.md). Tests named inv_s<n>_.... | docs/roadmaps/rentbook/decisions.md | Recovery reset = INV-S16; profile-state query INV-S17 if it gets one. Record in decisions.md. |
| conflict: spec says 'No password reset' | Spec §9: 'No password reset. Losing both password and recovery key = data unrecoverable.' Forgotten password -> Recovery key. g7 says 'no password reset'. | docs/Rentbook — Personal Lease & Rent Manager.md | The new op still requires the 24 recovery words, so it is not a reset in the spec's sense; record a decision saying so, and keep it unreachable from a password-opened vault. User confirmed the feature at Step 0. |
| needs: public profile-state query | missing. KEYFILE_NAME/DATABASE_NAME private; private ensure_empty_profile returns AlreadySetUp if keyfile exists else LeftoverDatabase if db exists; read_keyfile maps NotFound->NotSetUp; open_unlocked returns MissingDatabase for keyfile without db. Dot-prefixed temp files ignored. | crates/rentbook-vault/src/vault.rs | Add pub fn in vault.rs re-exported from lib.rs built from the same checks: keyfile -> SetUp; db only -> Err(LeftoverDatabase); neither or missing dir -> Empty. Must be pub (clippy dead-code on pub(crate)). |
| needs: Currency constructible from UI | present. rentbook_core::shared::Currency::new(&str) accepts any 3 ASCII-uppercase letters, else MoneyError::InvalidCurrency. No list of supported currencies in the repo; tests use ILS. | crates/rentbook-core/src/shared/money.rs | Define the fixed set (e.g. ILS/USD/EUR) in the app or UI; map InvalidCurrency to a UI error. Don't add a list to rentbook-core (g1). |
| needs: rentbook_store::migrations() | present. pub fn migrations() -> &'static [Migration] (versions 2 and 3), re-exported from rentbook-store lib.rs. | crates/rentbook-store/src/migrations/mod.rs | src-tauri depends on rentbook-store for migrations() and passes it to confirm_setup_with, unlock_with_password_with and the new recovery fn, which must take extra: &[Migration] (g9). |
| needs: Argon2 params | present. Argon2Params::default() (OWASP, 64 MiB, 3 passes) and pub const fn insecure_for_tests(). begin_setup and change_password take params; unlock reads stored params. | crates/rentbook-vault/src/keys.rs | App state holds an Argon2Params: Default in main, insecure_for_tests() in command tests (g10). |
| needs: VaultError variants for UI | present, partly. VaultError (thiserror; not Clone/Serialize): WrongPassword, WrongRecoveryKey, WrongWordCount(usize), UnknownRecoveryWord{position}, BadRecoveryChecksum, EmptyPassword, AlreadySetUp, NotSetUp, NotConfirmed, LeftoverDatabase, MissingDatabase, SchemaTooNew, CorruptSettings, Io, Sqlite... No Locked variant. Messages carry no secrets. | crates/rentbook-vault/src/error.rs | src-tauri needs its own serde command error (kind code + message) mapped from VaultError plus app variants (Locked, WrongState, InvalidCurrency). Share the kind-code list with TS. WrongPassword should offer the recovery route. |
| needs: setup two-step API | present. begin_setup writes nothing, checks empty profile and EmptyPassword; PendingSetup::recovery_words() -> &[String;24]; confirm_setup_with(&pending, typed, extra) returns NotConfirmed on mismatch, writes nothing; keyfile written last. Word matching normalizes case/space. | crates/rentbook-vault/src/vault.rs | Session state needs a PendingSetup variant between begin and confirm commands; mismatch keeps pending so the user can retry. Words go to the UI once from the begin response. |
| needs: test harness conventions | present. Integration tests in crates/<crate>/tests/*.rs; inline unit tests. tempfile (dev-dep '=3.27.0'). Invented fixtures. tests/lock_and_inactivity.rs uses FakeActivityClock + with_clock; tests/password_change.rs compares keyfile and db bytes. | crates/rentbook-vault/tests/lock_and_inactivity.rs | src-tauri command tests call plain Rust functions behind #[tauri::command] wrappers with a session over a TempDir, insecure params and an injectable clock; no Tauri runtime. INV-S16 tests go in rentbook-vault/tests. |
| needs: workspace layout for src-tauri | present, needs a change. Root Cargo.toml: resolver 2, members core/vault/store; no workspace.dependencies/lints. Spec §5 puts the app crate at /src-tauri and UI at /ui. Neither exists; no package.json. | Cargo.toml | Add src-tauri to members. forbid(unsafe_code) in src-tauri (g2) if tauri macros compile under it, else deny with a recorded reason. Pin '=' (g3). Gates run over the new crate (g4). |
| needs: .gitignore entries | missing. .gitignore has target/, .DS_Store, docs/roadmaps/.tmp/ only. | .gitignore | Scaffolding phase adds node_modules/, ui/dist/, src-tauri/gen/ before the first commit; commit the npm lockfile. |
| needs: JS toolchain | present. node v26.10.0, npm in /opt/homebrew; pnpm only under an nvm v24 path; rustc 1.99.0; no cargo-tauri. |  | Use npm and @tauri-apps/cli as a local devDependency. |
| guard g9: store migrations | applies. Every open path must be a *_with variant fed rentbook_store::migrations(), including the new recovery fn. | crates/rentbook-vault/src/vault.rs | Phase contracts name the *_with functions; add a test that setup, lock, then unlock works with the store list. |
| guard g4: clippy dead-code | applies. pub(crate) items with no non-test caller fail clippy -D warnings. | crates/rentbook-vault/src/keyfile.rs | New vault query and reset op are pub and re-exported in the same phase that adds them. |
| guard g5/g6: commands layer | applies. Spec: /src-tauri/src/commands thin handlers; capabilities allow only the app's own commands (no shell/fs/http plugins). No application-service crate for vault sessions. | docs/Rentbook — Personal Lease & Rent Manager.md | Handlers under src-tauri/src/commands/; a small session module in src-tauri stands in for the application service. Add no tauri plugins. |
| needs: clean baseline | present. HEAD 12edf6e; only docs/roadmaps/rentbook/discoveries.md modified (compaction). |  | Code starts clean. |

## Repo guards this plan works under

| Guard | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | rentbook-core's normal deps are only thiserror 2 and time 0.3 (default-features = false); no Tauri, SQLite, network or crypto deps; core never depends on vault, store or the app. | always | crates/rentbook-core/Cargo.toml; docs/roadmaps/rentbook/vision.md; decisions.md (horizon 1) | 4 |
| g2 | #![forbid(unsafe_code)] in rentbook-core, rentbook-vault and rentbook-store (each existing crate carries it; convention for new crates). | on compile | crates/rentbook-core/src/lib.rs; crates/rentbook-vault/src/lib.rs:5; crates/rentbook-store/src/lib.rs:1 | 1, 2, 3, 4 |
| g3 | rentbook-vault and rentbook-store pin every external dependency with exact '=' versions. | always | crates/rentbook-vault/Cargo.toml; crates/rentbook-store/Cargo.toml; decisions.md (horizon 6) | 1, 2, 3, 4 |
| g4 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check must pass on a clean checkout (no CI or git hooks run them; written rule only). A pub(crate) item with no non-test caller fails clippy -D warnings. | always | docs/roadmaps/rentbook/vision.md | 1, 2, 3, 4 |
| g5 | The UI never computes balances or touches keys; persistence and logic live in Rust; Tauri capabilities stay minimal (no shell, fs or http plugins in the webview). | always | docs/adr/0001-tauri-rust-core.md; decisions.md (horizon 1) | 3, 4, 5, 6 |
| g6 | Webview lockdown: strict CSP default-src 'self', no remote URLs loaded, capabilities allow only the app's own commands, webview makes zero network calls; layering ui → IPC → thin commands → application services → domain; money and dates cross IPC as integer minor units and ISO dates. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 3, 4, 5, 6 |
| g7 | Setup must show the recovery key and require confirmation it was saved; auto-lock after inactivity (default 15 min, configurable) closes the SQLCipher connection, zeroes keys and returns to the unlock screen; wrong password gives a clear error with no data loss; no password reset. | always | docs/Rentbook — Personal Lease & Rent Manager.md §9, §12 | 2, 3, 4, 5, 6 |
| g8 | Only infrastructure (rentbook-store) touches SQLite tables; the vault never knows leases; rentbook-core never depends on vault or store; cross-module refs by ID. | always | crates/rentbook-vault/src/lib.rs:3-4; spec §5; decisions.md (horizon 6) | 1, 2, 4 |
| g9 | Once store migrations exist, the app must use confirm_setup_with / unlock_with_password_with / unlock_with_recovery_words_with with rentbook_store::migrations(); plain variants reject a DB at a newer schema. | always | decisions.md (horizon 6); docs/roadmaps/rentbook/discoveries.md:132 | 1, 2, 3, 4 |
| g10 | Every in-scope invariant has a unit test whose name starts with its INV id (inv_s<n>_… for security, after S15), plus proptest where meaningful; invented fixtures only; tests use Argon2Params::insecure_for_tests(). | always | docs/roadmaps/rentbook/decisions.md (horizons 1, 5) | 1, 2, 4 |
| g11 | No scheduled lease-expiry job. | always | docs/adr/0002-leases-never-end-automatically.md | all (repo-wide) |
| g12 | Push only on explicit user request; no phase pushes; commits follow 'Horizon NN — <title> (Rentbook, Slice 1 …)'. | always | docs/roadmaps/rentbook/decisions.md (horizon 2); git log | 1, 2, 3, 4, 5, 6 |

## Out of Scope
- Import from an export file at setup or anywhere else — user-confirmed: later, with the backup screen.
- An export/backup screen and Drive backup — later horizon and Slice 2.
- Password change while unlocked (Settings) — no Settings screen this horizon; only the recovery-forced new password.
- Dashboard, Properties/Units, Tenants, Lease detail, Record payment, Arrears screens — later Slice 1 horizons.
- Automated end-to-end / WebDriver tests — user-confirmed.
- Packaging, code signing, notarization, installers, auto-update — not needed to run locally.
- OS keychain integration — Slice 2 Drive token only.
- CSV import of units, tenants and opening balances — belongs with the data screens.
- Windows and Linux manual testing — user runs macOS.
- Configurable auto-lock timeout, Settings screen, or a dev-only short-timeout switch — YAGNI gate 3; tests use FakeActivityClock.
- Pushing auto-lock to the UI through Tauri events — polling session_state every 30 s avoids granting core event permissions (YAGNI gate 3).
- Generated TypeScript bindings or a cross-language contract test — one hand-kept contract.ts plus the manual run covers eight commands (YAGNI gate 3).
- ESLint setup for ui/ — typecheck and tests are the UI gates this horizon (YAGNI gate 4).

## Success Criteria
1. Done and correct means: (1) A new src-tauri crate joins the Cargo workspace. It depends on rentbook-vault and rentbook-store, with versions pinned '=' like the other crates. A ui/ React + TypeScript app (Vite) is bundled into it. @tauri-apps/cli is a local devDependency, so no global cargo-tauri is needed. A documented command starts the real app in dev mode. (2) The webview is locked down: strict CSP default-src 'self', no remote URLs, and a capabilities file that allows only the app's own commands (no shell, fs, http or dialog plugins). The UI does no crypto, never sees or computes keys, and handles the password and recovery words only as typed input and displayed words. (3) A new public rentbook-vault query reports a profile folder's state (Empty / SetUp, with an error for a half-written or leftover profile), so the app never touches the private KEYFILE_NAME, DATABASE_NAME or ensure_empty_profile. At launch the app shows the Setup screen for an empty profile and the Unlock screen for a set-up one. (4) Setup screen: the person picks the installation currency and a password (typed twice). The 24 recovery words are shown once, and all 24 must be typed back before confirm_setup_with runs with rentbook-store's migrations. A mismatch shows a clear error and writes nothing. (5) Unlock screen: a wrong password shows a clear error and changes nothing (INV-S7); a correct one opens the vault with unlock_with_password_with and the store migrations. (6) Recovery screen: the 24 words open the vault through the new recover_with_words_with (unlock_with_recovery_words_with stays for existing callers), and the person must then set a new password. A new vault operation re-wraps the master key under that password. It needs no current password and is allowed only on a vault opened by recovery words. The recovery wrap and the database stay unchanged (same guarantee as INV-S9). It has an INV-S-numbered test showing that the old password stops working, the new password and the same recovery words still work, and the DB bytes are untouched. A vault opened by password cannot call it. (7) Locking: a Lock button and an auto-lock after inactivity (15 min default) both close the DB and wipe the master key in Rust (UnlockedVault::lock / lock_if_inactive). Real user input in the UI calls record_activity, and the UI returns to the Unlock screen after a lock. Tests show this with FakeActivityClock (Slice 1 AC 'Auto-lock closes the DB and requires re-unlock'). (8) The Argon2 work (about 1 s) runs off the UI and event-loop thread, so the window does not freeze. (9) Rust tests cover every command against a temp profile folder: setup happy path and mismatch, unlock right and wrong, recovery then new password, lock, auto-lock, and the profile-state query. React screen tests (Vitest + Testing Library, with the Tauri invoke function mocked) cover each screen's happy path and its error state. (10) cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. The UI's typecheck, lint (if configured), test and build scripts pass. (11) The user runs the real app once by hand: setup -> lock -> unlock -> wrong password -> recover with words and set a new password -> unlock with the new password -> idle auto-lock (waiting the 15-minute default).
2. Add profile check to the vault: rentbook-vault exports ProfileState and profile_state, with ensure_empty_profile rebuilt on the query, proven by tests/profile_state.rs and the unedited setup_and_unlock and import tests, with all cargo gates green.
3. Add new password after recovery to vault: rentbook-vault exports recover_with_words_with (returning a RecoveredVault whose set_new_password re-wraps the master key), proven by the inv_s16_* tests in tests/recovery_new_password.rs and a compile_fail doctest, with INV-S16 in decisions.md and all cargo gates green.
4. Add Tauri app crate and React UI scaffold: Running the documented `npm run tauri:dev` from the repo root opens an empty Rentbook window on this Mac, built from the new src-tauri workspace crate and the ui/ Vite app with CSP default-src 'self' and an empty capabilities file, while cargo build/test/clippy/fmt and the ui typecheck, test and build scripts pass.
5. Add vault session and its Tauri commands: src-tauri exposes the session_state, begin_setup, confirm_setup, unlock_with_password, recover_with_words, set_new_password, lock and record_activity commands over one Rust vault session with background auto-lock, proven by src-tauri/tests/commands.rs passing under cargo test --workspace with clippy and fmt clean.
6. Add Setup, Unlock and Lock screens: The ui/ app shows Setup for an empty profile and Unlock for a set-up one, completes setup with the 24 words typed back, unlocks, locks and returns to Unlock after auto-lock, with SetupScreen, UnlockScreen and HomeScreen tests passing under the ui test script and typecheck and build green.
7. Add Recovery screen with new password step: The Recovery screen opens the vault with the 24 words and requires a new password before Home, with RecoveryScreen tests passing under the ui test script and a recorded manual run of the full setup, lock, unlock, recovery and auto-lock flow in the real app.

## Alignment Preview

Accepted on the first preview. Three review concerns were folded in before the gate: a message screen for a leftover profile, success item 6 reworded to the new recover_with_words_with, and lock from the Recovered state with a recover → lock → old-password test. Scope answers at Step 0: recovery sets a new password; no import at setup; Rust command tests + React screen tests + one manual run.

## Quality Gate

Full path, one iteration. Critic: 1 blocker (the vault phase bundled two unrelated features — quote confirmed; split into two phases, user-confirmed), 1 major (testable-rubrics: a grep that matched the app's own command names, plus four smaller rubric gaps — healed). 0 discarded on evidence; no verification call. Minors fixed directly: duplicate out-of-scope entries removed, the dev-only auto-lock override assumption aligned with the deferral, memory files added to phases 3 and 6 filesAffected, "short timeout" removed from the walkthrough. Accepted debt: Tauri/CLI exact versions left to the executor to pin together (resources-gathered, minor). Verdict: passed after heal.

## Cost

Agent calls: 8 (memory brief, Stage 1, Discovery, Stage 3, preview concerns, Stage 4 rubrics, critic, healer) against a budget of 9–11; Stage 3.5 skipped (no phase cut for size), no patch or verification calls.

## Full analysis

**Domain shape:** technical — The work is about app machinery: the Tauri shell, IPC commands, webview lockdown, session state and screens around an existing vault. Its only new rule, re-wrapping the master key after a recovery unlock, is a security mechanism, not a landlord business rule.

| Term | Meaning |
|---|---|
| Profile folder | The per-user app data directory holding rentbook.keyfile and rentbook.db; empty (needs Setup) or set up (needs Unlock). |
| Vault session | The single Rust-side app state: NoProfile, PendingSetup, Locked or Unlocked; every command reads or changes it, the UI only mirrors it. |
| Setup | First-run flow: currency and password, see the 24 recovery words once, type them all back, then the vault is created. |
| Unlock | Opening a set-up profile with the password plus the store migrations; a wrong password changes nothing. |
| Recovery | Opening the vault with the 24 recovery words when the password is unknown, followed by a required new password. |
| Recovery password reset | New vault operation re-wrapping the master key under a new password, allowed only on a vault opened by recovery words. |
| Lock / auto-lock | Closing the DB and wiping the master key, by the Lock button or after 15 minutes without recorded user activity. |
| Command | A thin Tauri IPC handler in src-tauri, the only way the React UI reaches the vault, listed one by one in the capabilities file. |

**Success definition:** Done and correct means: (1) A new src-tauri crate joins the Cargo workspace. It depends on rentbook-vault and rentbook-store, with versions pinned '=' like the other crates. A ui/ React + TypeScript app (Vite) is bundled into it. @tauri-apps/cli is a local devDependency, so no global cargo-tauri is needed. A documented command starts the real app in dev mode. (2) The webview is locked down: strict CSP default-src 'self', no remote URLs, and a capabilities file that allows only the app's own commands (no shell, fs, http or dialog plugins). The UI does no crypto, never sees or computes keys, and handles the password and recovery words only as typed input and displayed words. (3) A new public rentbook-vault query reports a profile folder's state (Empty / SetUp, with an error for a half-written or leftover profile), so the app never touches the private KEYFILE_NAME, DATABASE_NAME or ensure_empty_profile. At launch the app shows the Setup screen for an empty profile and the Unlock screen for a set-up one. (4) Setup screen: the person picks the installation currency and a password (typed twice). The 24 recovery words are shown once, and all 24 must be typed back before confirm_setup_with runs with rentbook-store's migrations. A mismatch shows a clear error and writes nothing. (5) Unlock screen: a wrong password shows a clear error and changes nothing (INV-S7); a correct one opens the vault with unlock_with_password_with and the store migrations. (6) Recovery screen: the 24 words open the vault through the new recover_with_words_with (unlock_with_recovery_words_with stays for existing callers), and the person must then set a new password. A new vault operation re-wraps the master key under that password. It needs no current password and is allowed only on a vault opened by recovery words. The recovery wrap and the database stay unchanged (same guarantee as INV-S9). It has an INV-S-numbered test showing that the old password stops working, the new password and the same recovery words still work, and the DB bytes are untouched. A vault opened by password cannot call it. (7) Locking: a Lock button and an auto-lock after inactivity (15 min default) both close the DB and wipe the master key in Rust (UnlockedVault::lock / lock_if_inactive). Real user input in the UI calls record_activity, and the UI returns to the Unlock screen after a lock. Tests show this with FakeActivityClock (Slice 1 AC 'Auto-lock closes the DB and requires re-unlock'). (8) The Argon2 work (about 1 s) runs off the UI and event-loop thread, so the window does not freeze. (9) Rust tests cover every command against a temp profile folder: setup happy path and mismatch, unlock right and wrong, recovery then new password, lock, auto-lock, and the profile-state query. React screen tests (Vitest + Testing Library, with the Tauri invoke function mocked) cover each screen's happy path and its error state. (10) cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. The UI's typecheck, lint (if configured), test and build scripts pass. (11) The user runs the real app once by hand: setup -> lock -> unlock -> wrong password -> recover with words and set a new password -> unlock with the new password -> idle auto-lock (waiting the 15-minute default).

**Assumptions**
- The profile folder is Tauri's per-user app data directory (app_data_dir), resolved in Rust and never chosen or seen by the webview. Tests inject a temp folder.
- The app holds the single vault session in Rust-managed state: an enum of NoProfile / PendingSetup / Locked / Unlocked(UnlockedVault) behind a Mutex. Commands are thin and change that state; there is no application-service layer beyond the vault for these screens.
- The setup screen lists a small fixed set of currencies that rentbook-core's Currency already supports. Currency is fixed for good once setup is confirmed (INV-S8).
- Argon2Params comes from the vault's existing production default. Tests use the vault's cheap test params.
- After unlock the app shows only a placeholder 'unlocked' home with a Lock button. Dashboard, leases and other screens come in later horizons.
- Auto-lock runs as a Rust-side periodic check (for example every 30 s) that calls lock_if_inactive and emits an event, or answers the UI's next call, so the UI moves to Unlock. The timeout is 15 min. Tests shorten it only through FakeActivityClock; there is no dev-only switch and no settings screen.
- The 'record activity' signal comes from real user input (key, pointer) in the UI, sent to Rust at a throttled rate, never from timers, so auto-lock still fires when the person walks away.
- A password, recovery words and the new password cross IPC as plain strings once per call. Rust wraps them in Zeroizing as soon as they arrive. The webview keeps them only in the input fields and clears them on submit or when the screen changes.
- Typed recovery words are normalized for case and spacing as confirm_setup and unlock_with_recovery_words already do; the UI does not validate words itself.
- The UI is built with pnpm or npm (both installed). Node v26 and rustc 1.99 are fine for current Tauri 2 and Vite. macOS is the only platform tested by hand.

**Risks**
- The new 'set password after recovery' operation weakens a security rule if it is not tightly gated. change_password deliberately requires the current password so an unattended session cannot be taken over. Mitigation: the reset works only on a vault opened by recovery words (record how it was unlocked, or return a distinct RecoveredVault or a one-shot reset capability). Name it as a new INV-S invariant with id-named tests, including one that a password-opened vault is refused.
- Leaving recovery without setting a new password (closing the app, or an auto-lock during the reset screen) must leave a consistent keyfile: the old password still valid and nothing half-written. The re-wrap must reuse Keyfile::write_atomic and check that the new wrap opens before writing, as change_password does.
- Choosing between Setup and Unlock depends on a new profile-state query. It must agree exactly with ensure_empty_profile and read_keyfile, including the leftover-database / dot-temp states that setup refuses.
- Opening the vault with plain unlock_with_password instead of the *_with variant plus rentbook-store's migrations fails with SchemaTooNew on any profile the store has migrated.
- Moving UnlockedVault (it holds a !Sync rusqlite Connection and a Box<dyn ActivityClock>) into Tauri managed state, and doing Argon2 work in async commands, may hit Send/Sync limits. It may need Mutex<Option<...>>, spawn_blocking, or a dedicated vault thread. ActivityClock may also need a Send bound.
- Tauri 2 setup cost: the Tauri CLI is not installed. Adding @tauri-apps/cli and tauri-build, icons, tauri.conf.json, capabilities and a CSP is new ground, and a wrong capability or CSP is easy to miss because no WebDriver test runs.
- Adding the tauri crate to the workspace pulls in a large dependency tree. That may slow cargo test --workspace and clippy a lot, or need system libraries (WebKit on Linux).
- React tests that mock invoke can pass while the real Rust command names or argument shapes differ. Keep one shared list of command names and payload types, or a contract test.
- Recovery words shown in the webview could be copied or screenshotted. Accepted for Slice 1, but the screen should not offer copy or print.
- The webview could show a stale 'unlocked' view after auto-lock if it misses the lock event. Every unlocked command must fail with a Locked error the UI handles by going to Unlock.
