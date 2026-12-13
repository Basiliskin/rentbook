# Horizon 25 — Restore in the app (Rentbook)

## 🎯 What are we trying to achieve?

The Backup page gets a restore. You choose a Rentbook backup file, enter its password or the 24 recovery words, and everything in Rentbook is replaced with what the file holds. The records you had are kept as one safety copy. You can swap back to it, as often as you like, or delete it.

## 🧠 Why does this change need to happen?

Rentbook can make a backup file, but it can only load one when it holds no data yet. To use a backup on a computer that already has records, you would have to move Rentbook's data folder by hand, which is easy to get wrong with your only records.

## At a glance

- **Phases:** 4
- **Complexity:** High — it replaces the landlord's only records, so a stop at any moment must leave one complete set
- **Main risk:** a crash or power cut during the switch; the restored records are fully checked and forced to disk first, and the switch is one step
- **Target:** the data folder always holds the old or the restored records, complete, never a mix
- **Testing focus:** stopping at every step, wrong passwords and damaged files change nothing, a second running copy is refused, no file path reaches the web page

## Order of work

```
Phase 1 — Add restore with a safety copy to storage
        ↓  (going back uses the same folders, lock and switch)
Phase 2 — Add go back and delete to storage
        ↓  (the app commands need all the storage actions)
Phase 3 — Add restore and safety copy commands
        ↓  (the page needs the commands)
Phase 4 — Add restore and safety copy to Backup page
```

```mermaid
graph TD
  restore-in-storage["Add restore with a safety copy to storage (restore-in-storage)"]
  go-back-and-delete["Add go back and delete to storage (go-back-and-delete)"]
  restore-commands["Add restore and safety copy commands (restore-commands)"]
  backup-page-restore["Add restore and safety copy to Backup page (backup-page-restore)"]
  restore-in-storage --> go-back-and-delete
  restore-in-storage --> restore-commands
  go-back-and-delete --> restore-commands
  restore-commands --> backup-page-restore
```

## Phases

### Phase 1 — Add restore with a safety copy to storage

Technical ID: `restore-in-storage` · Vault storage (crates/rentbook-vault) · infrastructure · medium blast radius (how much one phase touches)

**Goal** — rentbook-vault can replace the open vault with the contents of an export file by exchanging two whole folders in one step, and keeps the replaced vault in a fixed safety-copy folder. Result: A tested restore operation in rentbook-vault that leaves the old or the restored vault complete in the data folder wherever it stops.

**Why** — A vault is three things on disk (database, keyfile, document files), so moving them one by one could stop halfway and mix two vaults. macOS can exchange two folders in a single step, so the data folder always holds one complete vault.

**Changes**

- Derive three fixed neighbours from the data folder's own name, in the same parent folder: `<name>.staging`, `<name>.safety-copy` and the lock file `<name>.lock`
- Add ProfileLock: open the lock file, take std File::try_lock and hold it while the value lives; never delete the file. Restore and the launch clean-up need a ProfileLock for the same folder
- Add rustix =1.1.6 with the `fs` feature as a direct dependency for macOS only. It is already in Cargo.lock with that feature, but only through tempfile, a test dependency. Wrap renameat_with and RenameFlags::EXCHANGE in one small function. On other platforms it compiles and restore refuses before staging anything
- Restore takes the open vault by value. Remove a leftover staging folder, import the export file into staging, open it there with the same secret and the store's migrations, run PRAGMA integrity_check, close it with a new close that reports its error (UnlockedVault::lock ignores it). Then force the staged database, the staging folder and the parent folder to disk with File::sync_all (on macOS it also flushes the drive's cache, which SQLite's own sync does not), so a power cut after the exchange cannot leave an incomplete vault in use. Refuse if the data folder is a link and not a real folder
- Put the staged vault in the safety-copy place: a plain rename when there is none, an exchange when an older copy exists, which leaves the older copy in staging, and sync the parent folder. Then exchange the data folder with the safety-copy folder and sync the parent folder
- Keep the current database open but idle during the exchange, with the session held so nothing can write. Close it and wipe the keys straight after. A failure before the exchange therefore returns the vault still open; success returns it locked
- A rename or exchange that returns an error changed nothing (man 2 rename), so treat it as not done. If the last exchange fails, undo the first step and return the vault open. If that undo fails too, return the vault open with an error saying that the records in use are unchanged but the safety copy may now be the restored file. A failed parent sync after the last exchange is a finished restore, not a failure
- Delete staging after the lock. If that or the parent sync fails, leave staging for the next launch; the restore still succeeded. The launch clean-up removes only a real folder with the exact staging name
- Test with the step-callback pattern of import_observed and an injected exchange: stop after every step, run the clean-up, and compare all files with the old or the restored vault. Cover exports from this and another installation, with and without an older copy, a wrong secret, damage, a newer schema, a failed write, each rename or exchange failing, and the undo failing. Check that the syncs come before the exchange. Assert no -journal, -wal or -shm stays
- Name tests inv_s28_ (the data folder holds exactly the old or the restored vault, complete, wherever a restore stops), inv_s29_ (only the copy holding the lock switches or cleans up, and launch removes only staging) and inv_s30_ (only a vault opened with the typed secret, checked and closed is put in use; an earlier failure changes neither the vault in use nor the safety copy). Record them
- Add Restore and Safety copy to GLOSSARY.md; Import stays the first-run action. Update the spec's restore pipeline: the secret is always typed, left-out documents do not stop a local restore, the folder exchange is macOS only, and a crash between its two steps may lose an older safety copy. Record the decisions that replace the horizon 8 and 24 ones
- Let the failed-undo text through the From<VaultError> mapping in src-tauri/src/error.rs, which gives every Storage error one fixed text today

**Files / areas**

- crates/rentbook-vault/Cargo.toml
- Cargo.lock
- crates/rentbook-vault/src/restore.rs (new)
- crates/rentbook-vault/src/neighbours.rs (new)
- crates/rentbook-vault/src/vault.rs
- crates/rentbook-vault/src/error.rs
- crates/rentbook-vault/src/lib.rs
- src-tauri/src/error.rs
- crates/rentbook-vault/tests/restore.rs (new)
- docs/Rentbook — Personal Lease & Rent Manager.md (section 10)
- GLOSSARY.md

**How to verify**

- **A stop never leaves a mix:** `cargo test -p rentbook-vault inv_s28_` runs tests that stop after every step, once without and once with an older safety copy, then run the launch clean-up.
- **Prepared vault reaches the disk first:** After the staged database is closed and before any rename or exchange, the code calls `File::sync_all` on the staged database file, the staging folder and the parent folder.
- **A failed restore hands the open vault back:** Tests make the first rename, the first exchange and the last exchange fail in turn. Each time the returned vault can still read and write a record, and all files in the data folder are unchanged.
- **Every check passes before the switch:** `cargo test -p rentbook-vault inv_s30_` covers a wrong password, wrong recovery words, a damaged file and a newer schema; each leaves the vault in use and an older safety copy byte for byte unchanged.
- **Lock and clean-up touch only their own files:** `cargo test -p rentbook-vault inv_s29_` shows that a second `ProfileLock` on the same folder is refused while the first lives and accepted after it is dropped, and that the lock file still exists.

**Done when** — A tested restore operation in rentbook-vault that leaves the old or the restored vault complete in the data folder wherever it stops. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g2: new storage errors map to existing kinds (DamagedVault, WrongState, Storage); no ErrorKind is added
- g5: std file locking and rustix are used through safe functions only
- g7: no migration is added; staged vaults run the existing ones
- g10: the non-macOS branch has no unused code; gates run on macOS
- g11: tests are named inv_s28_ to inv_s30_ and use invented vaults
- g13: tests use temporary folders only

<details>
<summary>Reference: full checks</summary>

**A stop never leaves a mix** (`one-whole-vault-at-every-stop`, minimum score 8)

Wherever a restore stops, the data folder holds exactly the old or exactly the restored vault. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- `cargo test -p rentbook-vault inv_s28_` runs tests that stop after every step, once without and once with an older safety copy, then run the launch clean-up.
- Each stop compares every file in the data folder (database, keyfile and `blobs`) byte for byte with the old or the restored vault, not only whether it unlocks.
- The tests assert that no `-journal`, `-wal` or `-shm` file is left in the data folder or the safety copy.
- In `restore.rs` the data folder changes only through one folder exchange; no file inside it is moved, copied or deleted on its own.
- Section 10 of the spec says that the exchange is macOS only and that a crash between the two steps of a restore may lose an older safety copy. GLOSSARY.md defines Restore and Safety copy and still limits Import to an Empty profile.

Fails when, for example:

- The tests stop after each step but only without an older safety copy, so the stop between the two exchanges is never run.
- The test unlocks the vault but does not compare document files, so a missing document goes unseen.

**Prepared vault reaches the disk first** (`on-disk-before-the-switch`, minimum score 8)

A power cut right after the exchange cannot leave an incomplete vault in use, because the prepared vault was forced to disk before it. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- After the staged database is closed and before any rename or exchange, the code calls `File::sync_all` on the staged database file, the staging folder and the parent folder.
- A test records the order of steps and fails if one of these syncs comes after the first rename or exchange.
- A test makes a sync before the exchange fail: restore returns an error, the exchange is never called, and the old vault is unchanged.
- A test makes the parent folder sync after the last exchange fail: restore still reports success.

Fails when, for example:

- The staged database is not synced again because the import already synced it, but opening it ran migrations that changed it.
- The result of a sync before the exchange is dropped with `let _ =`.

**A failed restore hands the open vault back** (`failed-restore-changes-nothing`, minimum score 8)

A rename or exchange that returns an error means nothing was switched, and the caller gets the same vault back, still open. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- Tests make the first rename, the first exchange and the last exchange fail in turn. Each time the returned vault can still read and write a record, and all files in the data folder are unchanged.
- When the last exchange fails, a test shows that the first step is undone: an older safety copy is back byte for byte, or no safety copy exists if there was none.
- When the undo fails too, a test shows that the vault comes back open with its own error, which says the records in use are unchanged but the safety copy may now be the restored file.
- That text survives in `src-tauri/src/error.rs`: an error mapped to the kind `Storage` gets the fixed text "the vault files could not be read or written" today, so this error needs its own message there.
- Failing to delete staging after a finished switch does not turn the restore into an error.

Fails when, for example:

- The current vault is closed before the exchange, so a failed exchange leaves the landlord locked out.
- The undo is written but no test makes the last exchange fail with an older safety copy present.

**Every check passes before the switch** (`only-a-checked-vault-is-switched-in`, minimum score 8)

Only a vault that was opened with the typed secret, checked and closed without error is put in use. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- `cargo test -p rentbook-vault inv_s30_` covers a wrong password, wrong recovery words, a damaged file and a newer schema; each leaves the vault in use and an older safety copy byte for byte unchanged.
- The code reads the row returned by `PRAGMA integrity_check` and refuses anything other than `ok`.
- An error from closing the staged database is returned. `UnlockedVault::lock` ignores a close error today (`let _ = conn.close();`), so the staged vault is not closed through it unchanged.
- Tests restore an export from this vault and one from another installation, with the password and with the words, and then open the result.
- Section 10 of the spec says the secret is always typed and that left-out documents do not stop a local restore.

Fails when, for example:

- `PRAGMA integrity_check` is run but its result row is not read, so a reported problem counts as a pass.
- The staged vault is closed with `lock()`, so a failed close goes unnoticed.

**Lock and clean-up touch only their own files** (`lock-and-clean-up-reach`, minimum score 7)

Only the holder of the lock can restore or clean up, and the clean-up removes nothing except the staging folder. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 7 is the minimum.

Passes when:

- `cargo test -p rentbook-vault inv_s29_` shows that a second `ProfileLock` on the same folder is refused while the first lives and accepted after it is dropped, and that the lock file still exists.
- Restore and the launch clean-up cannot be called without a `ProfileLock`, and one taken for another folder is refused.
- Tests show that the clean-up leaves the safety copy, a file or link with the staging name, and folders with similar names untouched.
- Restore refuses a data folder that is a link, before it creates anything.
- `crates/rentbook-vault/Cargo.toml` has `rustix` under a macOS-only target section, and the non-macOS branch returns an error before staging anything.

Fails when, for example:

- The clean-up checks `is_dir()`, which follows links, and so accepts a link with the staging name.
- The lock is taken but not tied to a folder, so a lock for one folder allows a restore in another.

Most likely failure: Most likely the stop between the two exchanges, or a failed sync before the first one, is not tested; add those cases to the step-callback tests with an older safety copy present.

</details>

### Phase 2 — Add go back and delete to storage

Technical ID: `go-back-and-delete` · Vault storage (crates/rentbook-vault) · infrastructure · small blast radius (how much one phase touches)

**Goal** — rentbook-vault can swap the open vault with the safety copy after opening and checking the copy, and can delete the safety copy. Result: Tested go-back and delete operations for the safety copy in rentbook-vault.

**Why** — The landlord may regret a restore, or want the old records gone. Checking the copy first avoids switching to records that cannot be opened.

**Changes**

- Report whether a safety-copy folder exists, without opening it. A missing or unusable copy never affects opening the vault in use
- Go back, with the copy's password or recovery words: open the copy's database where it is without migrations, run PRAGMA integrity_check, and only then run the store's migrations (open_unlocked in vault.rs migrates as it opens, so this needs its own first step); close it, report a close error, and force the copy to disk as restore does. Then do the same single folder exchange, parent sync and lock as restore, and a failed exchange returns the vault open with nothing switched
- State in the code and the spec what a failed go back may change: a wrong secret changes no byte. A copy refused as damaged is never migrated; only SQLite finishing an interrupted write may touch it. If a step after the integrity check fails, the copy may already be in the current database format. Its records are the same, but an older Rentbook may no longer open it. The vault in use is never changed
- Check the database and keyfile, not every document: a missing document file shows as missing after the switch, as it does today, and the landlord can go back again
- Delete: remove a leftover staging folder, rename the safety copy to the staging name, sync the parent, then remove it. If removal stops halfway, the next launch finishes it. The vault in use stays open, and an unusable copy can be deleted too
- Test go back twice with a record added in between, both secrets, a wrong secret, a damaged and an incomplete copy, a copy in an older format, and a stop after every step of go back and delete
- Extend the inv_s28_ and inv_s30_ tests to go back. Name tests inv_s31_: a partly deleted safety copy is never offered, and go back loses nothing from either vault. Record INV-S31
- A safety copy without its keyfile or database gives an error about the safety copy, not the existing 'no vault is set up in this folder yet'

**Files / areas**

- crates/rentbook-vault/src/safety_copy.rs (new)
- crates/rentbook-vault/src/restore.rs
- crates/rentbook-vault/src/error.rs
- crates/rentbook-vault/src/lib.rs
- src-tauri/src/error.rs
- crates/rentbook-vault/tests/safety_copy.rs (new)
- docs/Rentbook — Personal Lease & Rent Manager.md (section 10)

**How to verify**

- **Going back twice loses nothing:** A test restores, adds a record, goes back, checks the old records, goes back again and finds the added record.
- **Copy reaches the disk before the swap:** After the copy is closed and before the exchange, the code calls `File::sync_all` on the copy's database, the copy's folder and the parent folder; a test checks that order.
- **A wrong secret or bad copy switches nothing:** With a wrong password or wrong words, a test compares every file in both folders before and after and finds no difference.
- **A half-deleted copy is never offered:** `cargo test -p rentbook-vault inv_s31_` stops delete after every step; the safety copy is then either complete or reported as absent.

**Done when** — Tested go-back and delete operations for the safety copy in rentbook-vault. Every check under *How to verify* passes its bar.

**Depends on** — Add restore with a safety copy to storage

**Guards**

- g2: a missing safety copy maps to the existing WrongState kind; no ErrorKind is added
- g5: only safe Rust is used
- g7: the copy runs the existing migrations
- g11: tests are named inv_s28_, inv_s30_ and inv_s31_ and use invented vaults
- g13: tests use temporary folders only

<details>
<summary>Reference: full checks</summary>

**Going back twice loses nothing** (`swap-loses-nothing`, minimum score 8)

Go back exchanges the two vaults whole, so each can be reached again with everything it held. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- A test restores, adds a record, goes back, checks the old records, goes back again and finds the added record.
- Tests go back with the password and with the 24 recovery words of the safety copy, including a copy whose secrets differ from those of the vault in use.
- The `inv_s28_` tests stop go back after every step; the data folder and the safety-copy folder then hold the two complete vaults, in either order.
- After a successful go back the vault is returned locked, and no `-journal`, `-wal` or `-shm` file is left in either folder.

Fails when, for example:

- The test goes back only once, so a record added after the restore could be lost unseen.
- Both vaults in the test share one password, so asking for the wrong vault's secret would still pass.

**Copy reaches the disk before the swap** (`copy-synced-before-the-swap`, minimum score 8)

The safety copy is opened, checked, closed and forced to disk before the exchange, and a failed exchange means nothing was switched. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- After the copy is closed and before the exchange, the code calls `File::sync_all` on the copy's database, the copy's folder and the parent folder; a test checks that order.
- A test makes one of these syncs fail: the exchange is never called and the vault comes back open.
- A test makes the exchange fail: the vault comes back open and can still save a record, and both folders are where they were.
- A failed parent folder sync after the exchange is reported as a finished go back.
- Go back uses the same exchange, sync and lock functions as restore, not a second version of them.

Fails when, for example:

- The copy is not synced because it was already on disk, although opening it can run a migration or finish an interrupted write.

**A wrong secret or bad copy switches nothing** (`bad-copy-is-refused`, minimum score 8)

A copy that cannot be opened and checked is never put in use, and the vault in use stays open and unchanged. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- With a wrong password or wrong words, a test compares every file in both folders before and after and finds no difference.
- `cargo test -p rentbook-vault inv_s30_` covers a damaged database, a damaged keyfile, a missing keyfile and a missing database in the copy; each time the vault in use still opens its records.
- A copy in an older database format is updated and can be switched in.
- Comments in `safety_copy.rs` and section 10 of the spec say that the copy is updated only after its integrity check passes, and that a later failure may leave it in the current format with the same records.
- A copy with a missing document file can still be switched in.
- A test with a damaged copy in an older database format shows that it is refused before any migration runs.

Fails when, for example:

- A test for a damaged copy checks only the error and never that the vault in use is still open and unchanged.

**A half-deleted copy is never offered** (`delete-is-all-or-not-offered`, minimum score 8)

Delete first takes the copy out of its place in one rename, so what is offered is always a complete copy or none. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- `cargo test -p rentbook-vault inv_s31_` stops delete after every step; the safety copy is then either complete or reported as absent.
- After a stopped delete, the launch clean-up removes the rest and leaves the data folder unchanged.
- A test deletes a safety copy that cannot be opened.
- A test shows that delete works when an older staging folder is still there.
- The vault in use stays open during a delete and can save a record afterwards.

Fails when, for example:

- Delete calls `remove_dir_all` on the safety-copy folder itself, so a stop leaves a partial copy that is still offered.
- A leftover staging folder makes the rename fail, and no test has one.

Most likely failure: Most likely the copy is not synced again after it was opened and checked; reuse the restore helper that closes and syncs a prepared vault, and test a failing sync.

</details>

### Phase 3 — Add restore and safety copy commands

Technical ID: `restore-commands` · Desktop app commands (src-tauri) · application · medium blast radius (how much one phase touches)

**Goal** — The webview can restore the chosen export file, ask whether a safety copy exists, go back to it and delete it, only while the vault is unlocked and only in the one running copy of Rentbook. Result: Six registered commands for restore and the safety copy, covered by tests over temporary folders.

**Why** — The Backup page cannot touch files or keys itself. These commands run the storage actions while everything else waits. A failure keeps the vault open so its message is seen; a success ends on the unlock screen.

**Changes**

- Leave Session::new as it is: it takes no lock, cleans nothing and creates nothing beside the folder, so tests that use a TempDir directly put nothing in the shared temp folder. Add Session::start for the app, which takes the lock and then runs the launch clean-up; run() uses it after creating the data folder. Restore, go back and delete are refused in a session without the lock. Their tests use Session::start on a `vault` folder inside a TempDir, so the neighbours stay in that TempDir
- If another running copy holds the lock, keep that error and return it from session_state, setup, unlock, recovery and import; the existing 'Rentbook could not start' screen shows it. If the lock file cannot be used for another reason, open the vault normally, skip the clean-up and refuse these actions
- Add restore_vault_with_password, restore_vault_with_words, has_safety_copy, go_back_with_password, go_back_with_words and delete_safety_copy. Refuse each with Locked unless the vault is Unlocked; after recovery words, while a new password is still to be chosen, keep the WrongState refusal that unlocked() in session.rs gives today. Take the export file from the existing ImportChoice, keep it after a failure, and keep secrets in Zeroizing
- Hold the session from the first check to the end, and record activity before and after, as export does. After a successful restore or go back the state is Locked. After a failure the same vault is Unlocked again
- Make ensure_outside_vault also refuse the staging and safety-copy folders, and any target that would replace a neighbour by name, including the lock file. A missing neighbour is not an error. Extend the inv_s26_ tests
- Keep setup and first-run import as they are when the data folder is Empty, even with a safety copy beside it: neither uses nor deletes the copy. Test this
- Add a restore version of the import failure text: the current records are unchanged; check that the file can be read and that there is free space. Give go back its own text too, and use these for Sqlite errors as well as Io, because a full disk can arrive as either. Name no path
- Update build.rs, generate_handler!, default.json, the permission files, both counts from 43 to 49, and contract.ts with its argument keys together
- Test each command with both secrets and then unlock and compare records and documents, every refusal, a second running copy, and a queued write and an auto-lock during a restore. Name tests inv_s32_: these commands take and return no path, run only while Unlocked, and end Locked only after a switch. Add a second-copy test named inv_s29_. Record INV-S32

**Files / areas**

- src-tauri/src/commands/restore.rs (new)
- src-tauri/src/commands/mod.rs
- src-tauri/src/commands/backup.rs
- src-tauri/src/session.rs
- src-tauri/src/error.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/ (six generated files)
- src-tauri/tests/commands.rs
- src-tauri/tests/backup_commands.rs
- src-tauri/tests/restore_commands.rs (new)
- ui/src/ipc/contract.ts

**How to verify**

- **Locked after a switch, open after a failure:** `cargo test -p rentbook-app --test restore_commands` restores with the password and with the words, unlocks, and compares records and document contents with the exported ones; it does the same for go back.
- **Refused when closed or in a second copy:** Tests call all six commands with no vault, an unfinished setup and a locked vault, and get the kind `Locked` each time.
- **Nothing runs in the middle of a switch:** Restore and go back take the session's state lock once and keep it until the new state is stored.
- **Export and first-run actions leave neighbours alone:** `inv_s26_` tests refuse an export into the staging or safety-copy folder, directly, through `..` and through a link.
- **Error texts are true and name no path:** A restore that fails for lack of space or an unreadable file says that the current records are unchanged and to check the file and free space. It does not reuse the import text "nothing was imported".

**Done when** — Six registered commands for restore and the safety copy, covered by tests over temporary folders. Every check under *How to verify* passes its bar.

**Depends on** — Add restore with a safety copy to storage, Add go back and delete to storage

**Guards**

- g1: all command lists, the permission files and both counts change together to 49; each command is pub async fn using spawn_blocking(move ||
- g2: contract.ts lists the six commands and their argument keys in this phase; no ErrorKind is added
- g3: backup.rs keeps its four pinned commands; restore.rs gets its own signature test
- g5: only safe Rust is used
- g6: the contract.ts types pass strict mode
- g8: files and keys stay in Rust, and the webview gets no plugin permission
- g11: tests are named inv_s26_, inv_s29_ and inv_s32_ and use invented data
- g13: the app is not started

<details>
<summary>Reference: full checks</summary>

**Locked after a switch, open after a failure** (`commands-end-in-the-right-state`, minimum score 8)

Each command does its whole job with either secret and leaves the session in the state the screen needs. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- `cargo test -p rentbook-app --test restore_commands` restores with the password and with the words, unlocks, and compares records and document contents with the exported ones; it does the same for go back.
- After a successful restore or go back `session_state` gives Locked. After every failure it gives Unlocked, and the same records can be read without unlocking.
- After a delete the state is still Unlocked and `has_safety_copy` gives false.
- After a failed restore the chosen file can be tried again without choosing it again; after a success it is forgotten.
- An `inv_s32_` test pins the parameters and results of all six commands; none takes or returns a path.

Fails when, for example:

- A failed restore drops the vault that storage handed back, so the session ends Locked and the error is hidden by the unlock screen.
- Only the password versions are tested from start to end.

**Refused when closed or in a second copy** (`refused-when-not-allowed`, minimum score 8)

Nothing on disk changes unless the vault is Unlocked and this copy of Rentbook holds the lock. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- Tests call all six commands with no vault, an unfinished setup and a locked vault, and get the kind `Locked` each time.
- With a vault opened by recovery words that still needs a new password, all six are refused too. The existing helper answers `WrongState` there ("set a new password before opening your records"); the test states which kind is expected.
- An `inv_s29_` test starts a second session on the same folder with `Session::start`: `session_state`, setup, unlock, recovery and import all return the error about the other running copy, and no file changes.
- When the lock file cannot be used for another reason, a test shows that the vault still unlocks, a leftover staging folder is kept, and restore, go back and delete are refused.
- `run()` in `src-tauri/src/lib.rs` uses `Session::start`, after it creates the data folder.

Fails when, for example:

- Every failure to take the lock is treated as a second running copy, so a read-only lock file keeps the landlord out of their records.
- `has_safety_copy` is left out of the refusal tests because it only reads.

**Nothing runs in the middle of a switch** (`session-held-throughout`, minimum score 7)

From the first check to the end, no other command and no auto-lock can reach the vault. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 7 is the minimum.

Passes when:

- Restore and go back take the session's state lock once and keep it until the new state is stored.
- A test starts a write while a restore runs; the write waits, then fails with `Locked`, and is in neither vault's files.
- A test runs `check_auto_lock` during a restore; it waits and does not disturb the result.
- A test moves the clock past the timeout during a restore that fails; the vault is still Unlocked afterwards and the error is returned.
- Passwords and words are held in `Zeroizing` in all four commands that take them.

Fails when, for example:

- The state is checked, released and taken again for the switch, so a queued write gets in between.
- Activity is recorded only before the work, so a long failed restore locks at once and hides its message.

**Export and first-run actions leave neighbours alone** (`neighbours-are-protected`, minimum score 8)

An export can never land on the folders beside the vault, and setup and first-run import behave as before. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- `inv_s26_` tests refuse an export into the staging or safety-copy folder, directly, through `..` and through a link.
- They also refuse a target with the exact name of a neighbour, including the lock file and including a name that differs only in capital letters.
- An export still works when no neighbour exists, and the existing test that accepts a folder named `vault-backup` beside the vault passes unchanged.
- Tests run setup and first-run import on an Empty data folder with a safety copy beside it; both succeed and the copy is byte for byte the same.
- `Session::new` still takes no lock and creates nothing, and tests for the new commands use a `vault` folder inside a `TempDir`.

Fails when, for example:

- The folders are compared with `canonicalize`, which fails when no safety copy exists yet, so every normal export is refused.
- The lock file is forgotten because it is not a folder; an export then replaces it and a second copy can take a new lock.

**Error texts are true and name no path** (`failure-texts-are-true`, minimum score 7)

The text of each failure fits this action and tells the landlord that the current records are unchanged where that is so. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 7 is the minimum.

Passes when:

- A restore that fails for lack of space or an unreadable file says that the current records are unchanged and to check the file and free space. It does not reuse the import text "nothing was imported".
- The same text is used when the database reports the failure: `VaultError::Sqlite` maps to the general storage text today.
- The error for a failed undo keeps its own text up to the command result and is not replaced by the general storage text.
- Going back to a copy without a keyfile does not answer "no vault is set up in this folder yet".
- A test collects the errors of all six commands and finds no `/`, folder name or file name in any of them.

Fails when, for example:

- Only `VaultError::Io` gets the new text, so a full disk while the restored database is updated gives a message that does not say whether the records are safe.

Most likely failure: Most likely a storage error loses its specific text in the `From<VaultError>` mapping; give restore and go back their own mapping function, as `import_failed` does, and test the resulting messages.

</details>

### Phase 4 — Add restore and safety copy to Backup page

Technical ID: `backup-page-restore` · Backup page (ui) · interface · medium blast radius (how much one phase touches)

**Goal** — On the Backup page the landlord can restore an export file after typing a phrase, see that a safety copy is kept, go back to it with its password or words, and delete it after typing a phrase. Result: A Backup page on which restore, go back and delete work against the commands, covered by UI tests.

**Why** — This is where the landlord uses the feature. The page must make clear that a restore replaces everything and which password opens the safety copy.

**Changes**

- Move TypedConfirmation out of LeasesScreen, and the password-or-words fields out of ImportForm, into shared components with their styles. The existing lease and import tests pass unchanged
- Restore in two steps, without nesting forms: first the file and the password or 24 words, then a warning that everything in Rentbook now is replaced and an earlier safety copy is deleted, confirmed by typing `replace my records`. A wrong secret returns to the first step with the file still chosen
- Show that a safety copy is kept, with no date, and that it opens with the password it last had or its own recovery words. Do not call it the records from before the restore: after a crash it can be the restored file
- Go back asks for that password or those words and a plain confirmation on the page, not window.confirm, and says the records in use become the safety copy. Delete asks for typing `delete the safety copy`
- Keep the running action and its error in ShellScreen, as export does, so changing page neither loses the result nor starts a second action. Disable the other actions while one runs, and say not to quit Rentbook
- After a restore or go back, show the unlock screen through onLocked. After a delete, stay on the page and remove the card. If has_safety_copy fails, show its message and keep export and restore usable
- Test both secrets, each confirmation, cancel, failure texts, a page change during a restore, and the page with and without a safety copy
- Add restore, go back and delete to docs/backup-hand-check.md as the landlord's own steps, done on the imported copy before their records are put back. Name the neighbours beside the data folder, and move any safety-copy and staging folders aside and back together with it in the existing steps. Say to close every running copy of Rentbook first, because an older build does not notice the lock. State that no automatic check depends on these steps
- Let recoveryWordsMessage say what the words did not open: the chosen file or the safety copy. The recovery screen's text stays the same
- docs/backup-hand-check.md already uses a folder named safety-copy for the landlord's own hand-made copy; rename it there so it is not confused with the app's safety copy

**Files / areas**

- ui/src/screens/BackupScreen.tsx
- ui/src/screens/RestoreForm.tsx (new)
- ui/src/screens/SafetyCopyCard.tsx (new)
- ui/src/screens/SecretFields.tsx (new)
- ui/src/screens/TypedConfirmation.tsx (new)
- ui/src/screens/ImportForm.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/ShellScreen.tsx
- ui/src/screens/ (tests for the new and changed screens)
- ui/src/styles/ (index.css; components/typed-confirmation.css and components/secret-fields.css, new; screens/backup.css, leases.css and setup.css)
- docs/backup-hand-check.md
- ui/src/screens/recoveryWordsMessage.ts (its wrong-words text names 'this Rentbook')

**How to verify**

- **Restore starts only after a clear warning:** Tests show that no restore command is sent until a file is chosen, a secret is typed and `replace my records` is typed exactly.
- **The safety copy card says only what is certain:** The card says that the copy opens with the password it last had or its own recovery words. It shows no date and does not call the copy the records from before the restore.
- **One action at a time, and its result is kept:** The running state and the error of restore, go back and delete live in `ShellScreen.tsx`, beside the export status.
- **Lease and import screens work as before:** `git diff` shows no changed or removed line in the existing tests of `LeasesScreen.test.tsx`, `ImportForm.test.tsx`, `SetupScreen.test.tsx` and `App.test.tsx`, and `npm test` passes in `ui`.
- **The landlord's steps cannot lose records:** The new steps come after the import and before the part "Put your records back".

**Done when** — A Backup page on which restore, go back and delete work against the commands, covered by UI tests. Every check under *How to verify* passes its bar.

**Depends on** — Add restore and safety copy commands

**Guards**

- g2: the page uses the commands already in contract.ts; the contract does not change
- g4: no CSP change is needed
- g6: the new components pass strict mode
- g8: the page never sees a path or a key; all checks stay in Rust
- g10: npm run typecheck, npm test and npm run build pass
- g11: tests use invented file names
- g13: the app is not started; the hand check is the landlord's own step

<details>
<summary>Reference: full checks</summary>

**Restore starts only after a clear warning** (`restore-needs-the-phrase`, minimum score 8)

The landlord cannot start a restore without seeing what is replaced and typing the exact phrase. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- Tests show that no restore command is sent until a file is chosen, a secret is typed and `replace my records` is typed exactly.
- The warning says that everything in Rentbook now is replaced and that an earlier safety copy is deleted.
- Tests restore with the password and with the words, and check which command and argument are sent.
- After a wrong secret the first step is shown again with the error and the chosen file name, and the secret field is empty. Cancel sends nothing.
- A wrong-words error on this page is about the file. The shared text in `recoveryWordsMessage.ts` says the words "do not open this Rentbook", which is wrong for an export file.
- No `form` element is placed inside another in the two steps.

Fails when, for example:

- The second step unmounts the first one, so a wrong secret makes the landlord choose the file again.
- Pressing Enter in the password field sends the restore and skips the phrase.

**The safety copy card says only what is certain** (`safety-copy-card-is-honest`, minimum score 8)

The card offers go back and delete with the right secret, and does not promise what the copy holds. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- The card says that the copy opens with the password it last had or its own recovery words. It shows no date and does not call the copy the records from before the restore.
- Go back asks for that secret and a confirmation on the page which says that the records in use become the safety copy; `window.confirm` is not used.
- Delete is sent only after `delete the safety copy` is typed exactly; then the card disappears and the page stays.
- Wrong-secret errors for go back speak about the safety copy, not about a file.
- Tests show the page with a copy, without one, and with a failing `has_safety_copy`; in the last case the message is shown and export and restore still work.

Fails when, for example:

- The go-back form reuses the import text "That password does not open this file".
- While the question whether a copy exists is still open or has failed, the page says that there is no safety copy.

**One action at a time, and its result is kept** (`one-action-at-a-time`, minimum score 8)

A running action and its result survive a page change, and no second action can start meanwhile. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 8 is the minimum.

Passes when:

- The running state and the error of restore, go back and delete live in `ShellScreen.tsx`, beside the export status.
- A test starts a restore, opens another page, returns, and sees it still running; after a failure in the meantime it sees the error.
- Tests show that export, restore, go back and delete are all disabled while any one of them runs, and that two quick clicks send one command.
- While an action runs, the page says not to quit Rentbook.
- `onLocked` is called after a successful restore or go back, also when another page is open; it is not called after a failure or a delete.

Fails when, for example:

- Restore has its own running flag and export keeps the old one, so an export can be started during a restore.
- The typed secret is kept in the shell so that the form can be filled again after a page change.

**Lease and import screens work as before** (`shared-parts-keep-old-screens`, minimum score 7)

The confirmation and the secret fields are moved, not copied, and the screens that had them do not change. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 7 is the minimum.

Passes when:

- `git diff` shows no changed or removed line in the existing tests of `LeasesScreen.test.tsx`, `ImportForm.test.tsx`, `SetupScreen.test.tsx` and `App.test.tsx`, and `npm test` passes in `ui`.
- `TypedConfirmation` and the password-or-words fields are each defined in one file only; `LeasesScreen.tsx` and `ImportForm.tsx` import them.
- The shared components take their texts as properties and contain no lease, import or restore wording.
- Their styles are in the two new files under `ui/src/styles/components`, both imported in `index.css`, and no class used by a component has lost its rule.

Fails when, for example:

- The `.lease-cancel` rule moves to the new file, but the rule for it inside `.lease-detail-confirm` in `leases.css` keeps the old class name and stops working.

**The landlord's steps cannot lose records** (`hand-check-steps-are-safe`, minimum score 7)

The steps in `docs/backup-hand-check.md` try restore, go back and delete only on the imported copy and keep every folder of the real records. Scale: 10 means a reviewer finds nothing to add; 8 is expected of a complete implementation; 7 is the minimum.

Passes when:

- The new steps come after the import and before the part "Put your records back".
- The document names the staging folder, the safety-copy folder and the lock file beside the data folder by their exact names.
- The steps that move the records aside and back also move an existing safety-copy or staging folder, and say what to do when there is none.
- The text keeps the existing folder `~/rentbook-hand-check/safety-copy` clearly apart from the app's own safety copy.
- The document says to close every running copy of Rentbook first, that an older build does not notice the lock, and that no automatic check depends on these steps.

Fails when, for example:

- The safety copy made during the check stays beside the real records after they are put back, so the app then offers to go back to the test copy.
- The part "If something goes wrong" still moves only the data folder.

Most likely failure: Most likely the shared wrong-secret texts name the wrong thing or the export keeps its own running flag; pass the wording into the shared fields and use one action state in ShellScreen.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| Import into a staging folder | Every import function takes any `dir` (vault.rs:524-555) and creates a missing one. Temp files, documents, database and keyfile all stay inside it (import.rs:74-130), and a failure removes what was added (164-183). Wrong secret, damage and newer schema are refused before any write (48-61). | crates/rentbook-vault/src/import.rs | Reuse import_with_*_with unchanged on an empty staging folder inside the profile folder. Sync the profile folder before switching: create_dir (143-149) never syncs the new folder's parent. |
| Staged vault is never opened or checked today | import returns () after writing and never opens the database. Migrations, currency and installation-id checks run only at unlock (vault.rs:643-663). Import checks only manifest.schema_version (import.rs:53-59). No integrity_check exists anywhere. Nothing in migrations prevents staging: they need only a Connection. | crates/rentbook-vault/src/vault.rs | Before the switch, open staging with unlock_with_*_with(staging, secret, store migrations), run PRAGMA integrity_check inside rentbook-vault, then close. This costs a second Argon2 run for a password. On any failure delete staging. |
| Profile folder contents and creator | On macOS only Rentbook writes there: rentbook.db, rentbook.keyfile, blobs/, a short-lived -journal and dot-prefixed temps. lib.rs:25-26 creates it. Tauri forces webview data into this folder only on Linux and Windows (tauri 2.13 manager/webview.rs:583). Not checked on the real folder. | src-tauri/src/lib.rs | The safety copy, staging folder and lock file sit beside the data folder, in the same parent. Two folders are exchanged in one step, so the data folder never disappears. Restore is macOS only. |
| Half-finished moves as profile_state sees them | profile_state only checks file presence (vault.rs:572-580). Keyfile gone, database left: LeftoverDatabase. Both gone, even with blobs/ left: Empty, so setup and import are offered. Keyfile without database: SetUp, then MissingDatabase at unlock. Missing folder: Empty. | crates/rentbook-vault/src/vault.rs | A whole-folder exchange never makes these half-moved states. A data folder emptied by hand still reads as Empty; setup and import then work as today and leave the safety copy alone. |
| Undetected mixes | Old keyfile with new database gives WrongDatabaseKey (database.rs:25-28) only if master keys differ. An export of the same installation has the same master key, so the mix opens silently. Wrong blobs/ is never noticed at unlock; documents just show as missing. | crates/rentbook-vault/src/database.rs | Tests must use exports from both the same and another installation, and compare keyfile, database and documents byte for byte. Opening successfully does not prove there is no mix. |
| Launch order and recovery failure | run() does app_data_dir, create_dir_all, Session::new, auto-lock thread, manage (lib.rs:24-35). Config windows are built before this hook (tauri 2.13 app.rs:2893-2900). An Err from it reaches .expect (lib.rs:82-83) and the app dies without a screen. | src-tauri/src/lib.rs | Take the lock and run the launch clean-up after create_dir_all. Keep a lock error in the session so session_state returns it and App shows 'Rentbook could not start'. A failed clean-up is not an error. |
| Session folder is fixed | Session.dir is an immutable PathBuf used by session_state, begin_setup, unlock, recover, import and export (session.rs:74,111,132,153,166,273,228). UnlockedVault and PendingSetup keep their own copies, which end on lock or drop. No other path or key cache was found. | src-tauri/src/session.rs | The data folder is always the vault in use, so this stays valid. Derive the neighbours from it. |
| needs: exports refused in every vault folder | present for today's layout. ensure_outside_vault (session.rs:398-417) refuses export targets under Session.dir, pinned by inv_s26 tests (src-tauri/tests/backup_commands.rs:323-384). | src-tauri/src/session.rs | Extend the check and the inv_s26 tests to the staging folder, the safety copy and the lock file. |
| Closing the database and journals | lock() closes the connection but discards a close error (vault.rs:132-139). No journal_mode is set, so SQLite's default DELETE mode applies: -journal exists only during a write. Unlock replays one left by a crash. No test asserts its absence after lock. | crates/rentbook-vault/src/vault.rs | Staging must be closed with the error checked. If files are moved, close first, report a close error and refuse when rentbook.db-journal exists. Add a test that no -journal, -wal or -shm remains. |
| Mutex, auto-lock and queued calls | export and import hold the state mutex throughout (session.rs:224-233, 262-274). check_auto_lock waits on it (305-320), so it cannot interrupt, but can lock right after a long failed run. Queued commands run afterwards and get Locked. | src-tauri/src/session.rs | Hold the same guard from the first check until state is Locked. Call record_activity before and after, as export does, so a failed restore's message survives. Test a queued write and an auto-lock during restore. |
| Failure after locking loses the message | lock() wipes the master key, so a failed swap cannot reopen the vault without the password. App's 30 s session_state check then switches to the unlock screen and drops ShellScreen's error (App.tsx:104-109). | ui/src/App.tsx | Do every step that can fail, the exchange included, while the old vault is open, then lock last. |
| Second running copy | No single-instance guard or lock file exists; every build uses app.rentbook.desktop. After a database is moved, another process's writes fail (SQLCipher checks for a moved file before journalling), but Blobs::put writes by path (blob_store.rs:76-87) into whichever vault is there. | src-tauri/src/lib.rs | Guard with std File::try_lock on a lock file beside the data folder; the folder itself moves in an exchange. Needs no dependency or unsafe code. Older builds do not take the lock. |
| needs: import choice reusable for restore | present. ImportChoice (backup.rs:59-89) keeps the path in Rust, gives the webview only the name, and clears after success. choose_import_file does not check session state. The first-run form and a restore form would share one slot, but never show together. | src-tauri/src/commands/backup.rs | Reuse choose_import_file and ImportChoice::import_with. A cancelled window keeps the earlier file, so a restore form opened again must not show 'no file' while Rust still holds one, or must choose again. |
| guard g3: pinned signatures | backup_commands.rs:835-865 pins four signatures and asserts exactly four #[tauri::command] in backup.rs. import_failed maps I/O errors to text without paths (error.rs:158-163). Import is refused while unlocked, pinned at tests:642-677. | src-tauri/tests/backup_commands.rs | Leave import commands as they are and add separate restore commands. In backup.rs, extend the pin list and the 4; in a new file, add an equal INV-S27 test. Safety copy results must carry no path. |
| guard g1: command count | 43 is asserted twice (src-tauri/tests/commands.rs:671,712). Every command must be `pub async fn` using `spawn_blocking(move \|\|`. build.rs, lib.rs, default.json, contract.ts and COMMAND_ARG_KEYS must agree. | src-tauri/tests/commands.rs | Likely five new commands: restore with password, restore with words, safety copy status, go back, delete; so 48. Each phase that adds commands updates all lists and both counts together. |
| guard g2: error kinds and parameters | ERROR_KINDS must match ErrorKind in order. VaultError maps to kinds in an exhaustive match (error.rs:166-196). The contract test ignores only State, Request and AppHandle parameters. | src-tauri/src/error.rs | Reuse Storage, DamagedVault and WrongState where possible. Write a restore version of IMPORT_NOT_FINISHED that says the current records are unchanged. A new VaultError needs a mapping; a new kind needs both lists. |
| Typed confirmation and shared form | TypedConfirmation is private to LeasesScreen.tsx:415-442: exact match, submit disabled until equal, lease CSS classes. It is checked only in the UI; discard_lease receives just the id. ImportForm has file, secret choice and wrong-secret text mixed with setup wording and its submit (ImportForm.tsx:24-149). | ui/src/screens/LeasesScreen.tsx | Extract TypedConfirmation and ImportForm's file and secret fields into shared components, keeping existing tests green. Do not use window.confirm. Nesting forms is invalid, so make confirmation a step or a field, not a form inside a form. |
| What ends the UI session | guardedCall switches to unlock only on a Locked failure (App.tsx:57-66). ShellScreen's onLocked is showUnlock; leaving home unmounts page, export status and loaded records. activationWarning stays in App but showHome replaces it. No browser storage is used. | ui/src/App.tsx | On restore or go-back success call onLocked, as ImportForm's onImported does. Keep running state in ShellScreen with a ref, like export (ShellScreen.tsx:57-69), so page switches neither lose it nor start two. |
| Disk use and free space | A vault is the database, a 178-byte keyfile and each document plus 41 bytes, at most 25 MiB each, with no total limit. The spec estimates a database at about 1 MB. Real sizes unknown. No free-space check exists; std has none and rustix is dev-only here. | crates/rentbook-core/src/documents/domain/document.rs | Peak is current + staged + old safety copy, about three vaults, plus the export file if on the same disk; two remain afterwards. Skip a precheck: running out of space fails in staging, before the switch, and is cleaned up. |
| Deleting a safety copy | Nothing deletes a vault today; only temporary files and single documents are removed. Export temp databases left by a crash are never cleaned (import.rs:187-209 removes only import temps). | crates/rentbook-vault/src/import.rs | Rename the safety copy to the staging name first, then remove it; the next launch finishes a removal that stopped. |
| needs: spec and glossary agreement | present but conflicting. Spec 472-481 asks for integrity_check, every document present and an atomic swap; 441-444 exempts manual import from the document check. Spec 368 uses the unlocked key instead of a secret. GLOSSARY.md:183-185 says Import avoids the word Restore. | GLOSSARY.md | Add Restore and Safety copy to the glossary, extend the manual-import exemption to restore, and record that the secret is always typed. Add decisions replacing decisions.md:49 and :160. |
| needs: horizon 24 hand check | missing. state.md:52 says export and import are not yet hand-checked in the running app. docs/backup-hand-check.md:106 expects blobs, rentbook.db and rentbook.keyfile at the top of the profile folder. | docs/backup-hand-check.md | The user does the hand check and copies the data folder before a first real restore. Extend the guide for the neighbour folders. |
| needs: failure-injection test pattern | present. import_observed takes a callback after each Step (import.rs:21-47), and tests fail at every step and compare all files (606-644). Highest security invariant in code is inv_s27. Crash tests need state left behind, but AddedFiles cleans up on Err. | crates/rentbook-vault/src/import.rs | Use the same observer for restore, go back and delete, but simulate a crash by building each on-disk state directly or skipping cleanup, then run launch recovery. New invariants start at INV-S28. |
| Folder exchange on macOS | rustix 1.1.6, already in Cargo.lock through tempfile, offers renameat_with with RenameFlags::EXCHANGE (macOS RENAME_SWAP) without unsafe code. It worked on temporary folders on this Mac, also with a plain SQLite file open; SQLCipher was not tried. man 2 rename says a failed call changes nothing. | Cargo.lock | Use it for the switch, and prove it with SQLCipher vaults in the first phase's tests. |
| Closing a vault hides errors | UnlockedVault::lock ignores the error from closing the database. | crates/rentbook-vault/src/vault.rs | Staged vaults and safety copies need a close that reports its error before the exchange. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases and how they comply |
|---|---|---|---|---|
| g1 | build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json list the same commands, and the count is exactly 43 (lines 671 and 712); each new command updates all of them and both counts. | on cargo test --workspace | src-tauri/tests/commands.rs | Phase 3: all command lists, the permission files and both counts change together to 49; each command is pub async fn using spawn_blocking(move \|\| |
| g2 | contract.ts commands equal the registered ones, argument keys equal the Rust parameter names camelCased (State, Request and AppHandle parameters are skipped), ERROR_KINDS equals the ErrorKind enum in order, and the currency and country lists match Rust. | on npm test (ui) | ui/src/ipc/contract.test.ts | Phase 1: new storage errors map to existing kinds (DamagedVault, WrongState, Storage); no ErrorKind is added; Phase 2: a missing safety copy maps to the existing WrongState kind; no ErrorKind is added; Phase 3: contract.ts lists the six commands and their argument keys in this phase; no ErrorKind is added; Phase 4: the page uses the commands already in contract.ts; the contract does not change |
| g3 | INV-S27: the signatures of export_vault, choose_import_file and both import commands are pinned, so none takes a path from the webview or returns one; import errors never name the file or its folder. | on cargo test --workspace | src-tauri/tests/backup_commands.rs | Phase 3: backup.rs keeps its four pinned commands; restore.rs gets its own signature test |
| g4 | csp and devCsp in tauri.conf.json equal pinned strings exactly; blob: is allowed only in img-src and frame-src. | on cargo test --workspace | src-tauri/tests/csp.rs | Phase 4: no CSP change is needed |
| g5 | #![forbid(unsafe_code)] in all four crates. | on compile | crates/*/src/lib.rs, src-tauri/src/lib.rs, src-tauri/src/main.rs | Phase 1: std file locking and rustix are used through safe functions only; Phase 2: only safe Rust is used; Phase 3: only safe Rust is used |
| g6 | TypeScript strict mode, with no unused locals or parameters and no switch fallthrough. | on typecheck and ui build | ui/tsconfig.json | Phase 3: the contract.ts types pass strict mode; Phase 4: the new components pass strict mode |
| g7 | Store migrations sit in static MIGRATIONS: [Migration; 9] (versions 2-10); a new migration is 0011 and must bump the array length. | on compile | crates/rentbook-store/src/migrations/mod.rs | Phase 1: no migration is added; staged vaults run the existing ones; Phase 2: the copy runs the existing migrations |
| g8 | Domain rules, persistence and crypto live in Rust; the UI never computes balances or touches keys; no shell, fs or http plugins in the webview. | always (design rule) | docs/adr/0001-tauri-rust-core.md | Phase 3: files and keys stay in Rust, and the webview gets no plugin permission; Phase 4: the page never sees a path or a key; all checks stay in Rust |
| g9 | rentbook-core stays free of Tauri, SQLite, network and crypto. | always (design rule) | docs/roadmaps/rentbook/decisions.md (horizon 1) | No phase needs a special step |
| g10 | Cargo build, test, clippy with warnings denied and fmt pass, plus ui typecheck, vitest and build. | phase verification, run by hand (no CI, git hooks or project Claude hooks exist) | docs/roadmaps/rentbook/vision.md, horizon-24 roadmap (repoGuards) | Phase 1: the non-macOS branch has no unused code; gates run on macOS; Phase 4: npm run typecheck, npm test and npm run build pass |
| g11 | Every in-scope invariant has a test named with its INV id (highest in code: inv_s27 and inv_d13), and fixtures use invented data only. | phase verification | docs/roadmaps/rentbook/decisions.md (horizon 1) | Phase 1: tests are named inv_s28_ to inv_s30_ and use invented vaults; Phase 2: tests are named inv_s28_, inv_s30_ and inv_s31_ and use invented vaults; Phase 3: tests are named inv_s26_, inv_s29_ and inv_s32_ and use invented data; Phase 4: tests use invented file names |
| g12 | No phase pushes to a remote unless the user explicitly asks. | always | docs/roadmaps/rentbook/decisions.md (horizon 2) | No phase needs a special step |
| g13 | Agents never launch the app and never touch ~/Library/Application Support/app.rentbook.desktop; running-app checks are the user's. | always | the user's real records | Phase 1: tests use temporary folders only; Phase 2: tests use temporary folders only; Phase 3: the app is not started; Phase 4: the app is not started; the hand check is the landlord's own step |

## Out of Scope

- Restore from the unlock screen or while locked, gate 1 (not asked for): the user limited restore to an unlocked vault
- Password change, Google Drive or scheduled backups, and merging, gate 1 (not asked for): out of scope by the user's decision
- Restore on Linux or Windows, gate 1 (not asked for): the user accepted macOS only; other platforms refuse clearly
- Date of the safety copy on the Backup page, gate 1 (not asked for): an exchange stamps no reliable date, and a truthful one needs an extra file kept in step with the folders
- Keeping an older safety copy through a crash between the two exchanges, gate 2 (not needed now): the user accepted losing it
- Free-space check before a restore, gate 2 (not needed now): a full disk fails while staging and changes nothing
- Progress bar or cancel button for a restore, gate 1 (not asked for): export has neither, and the page says not to quit
- Offering the safety copy on the first-run screen, gate 1 (not asked for): no restore, go back or delete leaves the data folder empty; only moving it by hand does
- Checking every document file before going back, gate 2 (not needed now): a missing file shows as missing and the landlord can go back again
- Opening, browsing or exporting the safety copy without going back, and keeping more than one, gate 1 (not asked for): the user chose one copy
- Running the changed app to check the feature, gate 1 (not a build step): the landlord does it with docs/backup-hand-check.md and no phase depends on it
- Changes to the first-run import screen or the export file format: both stay as they are

## Success Criteria

1. Done and correct means: (1) From the Backup page of an unlocked vault, the landlord picks a .rentbook file (version 1 or 2), enters its export-time password or the 24 recovery words, types the confirmation phrase, and lands on the unlock screen; the restored vault then opens with that password or those words and holds the file's records and documents. (2) A wrong secret, a damaged file, a file from a newer Rentbook, or a failure to prepare the restored vault leaves the current vault and any existing safety copy unchanged, with a clear error that names no path. (3) After a restore the replaced vault (database, keyfile, document files) is the only safety copy; the Backup page shows it, 'go back' asks for the copy's password or recovery words, opens and checks the copy, then swaps the two vaults (repeatable, losing nothing recorded since); a wrong secret or a damaged copy switches nothing, and delete removes it. (4) A test stops the restore, the go-back and the delete at every step, then runs the launch clean-up: the data folder always holds exactly the old or the restored vault, complete, so no interruption leads to the setup screen; only an older safety copy may be lost, by a crash between the two exchanges of a restore. (5) First-run import behaves as before. (6) New INV-S invariants have inv_s<n>_ tests; cargo build, test, clippy -D warnings, fmt --check and ui typecheck, vitest and build all pass.
2. Add restore with a safety copy to storage: A tested restore operation in rentbook-vault that leaves the old or the restored vault complete in the data folder wherever it stops.
3. Add go back and delete to storage: Tested go-back and delete operations for the safety copy in rentbook-vault.
4. Add restore and safety copy commands: Six registered commands for restore and the safety copy, covered by tests over temporary folders.
5. Add restore and safety copy to Backup page: A Backup page on which restore, go back and delete work against the commands, covered by UI tests.
6. User step, not a gate for any phase: the user copies the data folder, then does the hand check in docs/backup-hand-check.md before the first real restore.

## Candid Review

**Final verdict: Go** (second review, of the folder-swap version).

**Biggest worry:** nothing forced the restored database to disk before the switch, so a power cut could have left incomplete records in use. Phases 1 and 2 now sync it first.

**Size check** (estimate; the real data was not read): 200 documents x 3 MiB, plus a ~1 MB database = ~0.6 GiB a set; 4 copies at the peak = ~2.4 GiB, against 54 GiB free on 2026-12-12 — ok. A full disk fails before the switch and changes nothing.

**First verdict: Rethink.** The first plan named the records in use in a small extra file, which brought its own errors and special cases, and going back did not check that the safety copy opens. On 2026-12-12 the user chose swapping whole folders, on a Mac only, and a password check before going back.

The second review also raised two small points: error handling that was not needed (removed), and that a second open copy of Rentbook is now refused (shown to the user, who approved the plan).

## Alignment Preview

One redirect round (the folder swap and the password check). The user then approved four phases and the listed choices.

## Quality Gate

- **Path:** full (all planning stages)
- **Critic:** one pass; 10 of 11 checks passed; no blocker or major issue
- **Minor, fixed:** a damaged safety copy could have been updated before it was refused; the damage check now comes first
- **Added from the code check:** closing errors are reported, true error messages for each case, the refusal while a new password is still to be chosen, and a clearer folder name in the hand-check guide
- **Accepted debt:** phases 1, 3 and 4 list 11 to 13 file entries, at the upper end of medium
- **Verification call:** not needed
- **Verdict:** passed. The fix was applied directly, and the critic was not run again

## Cost

9 helper calls against a budget of 9–11: memory brief, analysis, discovery, phases (2, one for the redirect), candid review (2), checks, critic.

## Full analysis

**Domain shape:** technical — The work is about vault files, safe swapping, crash recovery and session state; the spec calls Backup infrastructure, not a domain context, and no lease or money rule changes.

| Term | Meaning |
|---|---|
| Vault | The encrypted database, its keyfile and the encrypted document files, always treated as one unit that is moved whole or not at all. |
| Export file | One encrypted .rentbook file that opens with the password from when it was made or with the 24 recovery words. |
| Restore | Replacing the whole vault in use with the contents of an export file, from an unlocked vault, ending Locked; it never merges. |
| Import | The existing first-run action that brings an export file into an Empty profile; it never replaces a vault and is not changed here. |
| Safety copy | The one complete vault set aside by the latest restore or go-back, still encrypted, kept until the landlord deletes it or the next restore replaces it. |
| Go back | Swapping the vault in use with the safety copy, after that copy's own secret has opened it, so each takes the other's place. |
| Swap | One atomic exchange of two whole folders that changes which vault is in use, after every check has passed. |
| Staging folder | A temporary folder beside the data folder where a restored vault is prepared or an old copy is deleted; launch removes any leftover. |

**Assumptions**

- confirmed: going back swaps the two vaults: the records in use, including anything added since the restore, become the safety copy, so the landlord can change their mind again
- confirmed: the safety copy is kept until the landlord deletes it; the Backup page shows it with a delete button, the next restore replaces it, and only one ever exists
- confirmed: a restore is confirmed by typing a short phrase such as 'replace my records', like discarding a lease
- confirmed: restore supersedes the horizon 24 decision that the Backup page only exports and the horizon 8 decision that replacing a vault waits for the Slice 2 Drive restore; first-run import stays as it is
- confirmed: whole folders are exchanged in one atomic step, on macOS only; the data folder is always the vault in use, and a crash between the two exchanges of a restore may lose an older safety copy
- confirmed: going back asks for the safety copy's password or 24 recovery words and checks that the copy opens before switching
- grounded: the existing import checks the whole file and fills any empty folder, so restore reuses it on a staging folder
- confirmed: any valid export file may be restored, including one from another installation with other recovery words or currency
- confirmed: the restored vault is opened, integrity-checked and updated to the current format before the switch, and refused if that fails
- confirmed: after a restore or go back the unlock screen shows, and the vault opens with the password it last had or its own recovery words
- confirmed: deleting the safety copy asks for a typed phrase
- confirmed: the Backup page shows that a safety copy is kept, but no date, because none would be reliable
- confirmed: a document left out of the export file stays without a file after the restore, even if the replaced vault still has it
- confirmed: a second running copy of Rentbook shows an error instead of opening
- confirmed: going back checks the copy's database and keyfile, not every document file

**Risks**

- A restore needs two exchanges when an older safety copy exists; a stop between them must leave the old vault in use and the restored one complete
- A power cut right after the exchange could leave an incomplete vault in use unless the prepared vault was forced to disk first
- The current database stays open but idle during the exchange; a write or leftover journal at that moment could damage a vault, so the session is held and tests check that no journal stays
- Go back is reachable only from an unlocked vault, so both vaults are opened and checked with a typed secret before any switch
- A second running copy could write or clean up during the switch; a lock file beside the data folder prevents it, but older builds do not take that lock
- Up to three vaults exist on disk at once; running out of space must fail before the switch and clean up
- A partly deleted safety copy must never be offered for going back
- These are the landlord's only records, and export, import and restore have not been hand-checked in the running app; the data folder should be copied by hand before the first real restore
- An old safety copy still opens with the password it had then, until it is deleted
- If going back fails after the copy passed its integrity check, the copy may already be in the current database format, which an older Rentbook may not open; its records are the same
