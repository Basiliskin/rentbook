# Horizon 29 — Vendors (Rentbook)

## 🎯 What are we trying to achieve?

Give the landlord a **Vendor** record for anyone they pay (tradespeople, companies, the bank, the city, an accountant), with a required name, optional contact details and no bank details. Each Expense can optionally name a Vendor. A Vendors page in the sidebar shows contact details, the Vendor's Documents, and the Vendor's Expenses with a yearly total computed in Rust. A Vendor an Expense names can only be **hidden**, never deleted. An unused Vendor can be deleted after an in-page Yes / Cancel, and its Documents stay, only unlinked.

Done means INV-E2 (unique names ignoring case), INV-E3 (no delete while named, and hiding keeps totals) and INV-E4 (a hidden Vendor is not pickable) are each proven by `inv_e#_` tests in core, in the shared contract suite and in the command tests; migration 0013 has an upgrade test from a 0012 vault; and the full g10 gate passes.

## 🧠 Why does this change need to happen?

Horizon 28 built Expenses without vendors. The landlord cannot yet record who was paid, see what one plumber or the bank cost per year, or keep a vendor's invoices together. The spec (v0.5 §6.3, D27/D28) and the 2026-12-18 vendors decisions fix how vendors behave. This horizon builds them.

## At a glance

- **Phases:** 7 (the hard ceiling; the user kept the Expense-form picker in this horizon)
- **Complexity:** High. A new migration, two compile-fix sweeps (EntityKind, ExpenseDetails), 7 new commands and two UI surfaces
- **Main risk:** Several existing tests use 'vendor' as the example of an unknown EntityKind: core document.rs and use_cases.rs, store document_repository.rs, and src-tauri documents_commands.rs at about eight sites. Adding EntityKind::Vendor breaks them all unless each moves to another invented kind that is not 'expense'.
- **Quality target:** spec Slice 3 lines 616–619 (INV-E2/E3/E4); the UI computes nothing (ADR 0001)
- **Testing focus:** inv_e2_/inv_e3_/inv_e4_ on both units of work; an upgrade test from a 0012 vault; values computed in Rust; Vitest by role

## Order of work
```
Phase 1 — Add Vendor record and its rules
        ↓  (needs: Add Vendor record and its rules)
Phase 2 — Add vendor storage and migration 0013
        ↓  (needs: Add vendor storage and migration 0013)
Phase 3 — Add Vendor as a Documents record kind
        ↓  (needs: Add vendor storage and migration 0013, Add Vendor as a Documents record kind)
Phase 4 — Add vendor to Expense and the delete rule
        ↓  (needs: Add vendor to Expense and the delete rule, Add Vendor record and its rules)
Phase 5 — Add Tauri commands for vendors
        ↓  (needs: Add Tauri commands for vendors)
Phase 6 — Add the Vendors page
        ↓  (needs: Add Tauri commands for vendors)
Phase 7 — Add the vendor picker to the Expense form
```
```mermaid
graph TD
  vendor_core_record["Add Vendor record and its rules (vendor-core-record)"]
  vendor_storage_migration["Add vendor storage and migration 0013 (vendor-storage-migration)"]
  documents_vendor_kind["Add Vendor as a Documents record kind (documents-vendor-kind)"]
  expense_names_vendor["Add vendor to Expense and the delete rule (expense-names-vendor)"]
  vendor_commands["Add Tauri commands for vendors (vendor-commands)"]
  vendors_page["Add the Vendors page (vendors-page)"]
  expense_vendor_picker["Add the vendor picker to the Expense form (expense-vendor-picker)"]
  vendor_core_record --> vendor_storage_migration
  vendor_storage_migration --> documents_vendor_kind
  vendor_storage_migration --> expense_names_vendor
  documents_vendor_kind --> expense_names_vendor
  expense_names_vendor --> vendor_commands
  vendor_core_record --> vendor_commands
  vendor_commands --> vendors_page
  vendor_commands --> expense_vendor_picker
```

### Phase 1 — Add Vendor record and its rules

Technical ID: `vendor-core-record` · Expenses · cross-cutting · medium

**Goal** — rentbook-core gains a Vendor aggregate inside the Expenses module, with a VendorRepository port and the add, edit (rename) and hide/unhide use cases. Unique names (INV-E2) are enforced, and a pure 'pickable vendors' rule supports INV-E4.

**Why** — Every later phase (storage, documents, expense link, commands, screens) needs the Vendor type, its id and its refusals, so they come first and alone. This is pure domain and application code tested with an in-file fake repository, the same shape as Horizon 28's first phase. The Tenant email check moves to the shared kernel (the small set of types every module may use) so Vendor email can reuse it without the Expenses module importing Leasing. It is one small slice across layers: the tenant.rs edit only moves the email rule to the shared kernel, and the src-tauri error.rs arms are forced by exhaustive matches, not interface work.

**Changes**
- Add VendorId to shared/ids.rs through raw_conversions!, extend the id round-trip test, and re-export it from shared/mod.rs
- Move the private is_plausible_email from leasing/domain/tenant.rs:97-108 to a new shared/email.rs as pub fn is_plausible_email, re-export it, and make tenant.rs check_email call it; the tenant email tests (tenant.rs:227-243) must pass unchanged
- Add the Vendor aggregate in expenses/domain/vendor.rs: required name (trimmed, non-empty), optional phone, email, address, business number (trimmed, empty means None), optional note (trimmed, empty means None, at most 2000 chars), and a hidden flag. Email, when given, must pass is_plausible_email. There are no bank fields
- Add Vendor::restore modelled on Tenant::restore (tenant.rs:34-40): it only normalizes and never re-runs the save-time checks, so an old record always loads
- Add ExpensesError variants EmptyVendorName, VendorNoteTooLong, InvalidVendorEmail, DuplicateVendorName, VendorInUse, VendorHidden and UnknownVendor, plus AppError::VendorNotFound
- Add a VendorRepository port next to ExpenseRepository in ports.rs with next_id, get, save, remove and list. Every method is object-safe (callable through &dyn), with a Storage error variant
- Add add_vendor and edit_vendor use cases that enforce INV-E2: refuse DuplicateVendorName when another Vendor's name matches after trim and Rust to_lowercase, hidden Vendors included. A rename is an in-place edit of the same VendorId. Add set_vendor_hidden(id, hidden) that refuses VendorNotFound for an unknown id
- Add a pure pickable_vendors(vendors, current: Option<VendorId>) that returns the non-hidden Vendors plus the current one even when it is hidden (the INV-E4 picker rule), sorted by name
- Add unit tests named inv_e2_* (duplicate on add, duplicate on rename with different case and spaces, non-ASCII case folding, hidden Vendor's name still taken, renaming to its own name is accepted) and tests for the email, note-length and restore rules, plus pickable_vendors tests
- In src-tauri/src/error.rs add arms to the exhaustive From<AppError> and expenses_refusal matches: InvalidVendorEmail maps to ErrorKind::InvalidEmail, the other refusals map to the existing Validation or Domain kinds, and VendorNotFound to the existing not-found kind. Extend the redaction test so the messages hold no ids

**Files / areas**
- crates/rentbook-core/src/shared/ids.rs and shared/mod.rs (VendorId)
- crates/rentbook-core/src/shared/email.rs (new) and crates/rentbook-core/src/leasing/domain/tenant.rs (call site only)
- crates/rentbook-core/src/expenses/domain/vendor.rs (new), expenses/domain/errors.rs, expenses/domain/mod.rs
- crates/rentbook-core/src/expenses/application/ports.rs and expenses/application/vendor_use_cases.rs (new), expenses/application/mod.rs
- crates/rentbook-core/src/application/error.rs
- src-tauri/src/error.rs
- crates/rentbook-core/src/expenses/application/mod.rs (Re-exports VendorRepository and vendor use cases; listed only in shorthand.)
- crates/rentbook-core/src/expenses/domain/errors.rs (Gains the new ExpensesError variants; listed only in shorthand.)
- crates/rentbook-core/src/expenses/domain/mod.rs (Declares and re-exports vendor module; listed only in shorthand.)

**How to verify**
- **Vendor names unique ignoring case (INV-E2)** — `cargo test -p rentbook-core inv_e2_` runs at least 5 tests and all pass
- **Vendor field normalization and restore** — Tests show '  ' as name gives EmptyVendorName and a 2001-char note gives VendorNoteTooLong while 2000 chars is accepted
- **Pickable vendors rule (INV-E4 core)** — A test with a hidden current Vendor returns it exactly once among the visible ones
- **Core purity and redacted error mapping** — `cargo tree -p rentbook-core -e normal --depth 1` still lists only thiserror and time

**Done when** — The Vendor record with its INV-E2 rules in rentbook-core (aggregate, its VendorRepository port and add/edit/hide use cases as parts of it), with inv_e2_* tests passing. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g9: core gains no dependency; the email rule is plain Rust in shared/email.rs
- g10: INV-E2 tests are named inv_e2_*
- g13: invented vendor names, emails on example.test, obviously fake phone and business numbers
- g17: identifiers use Vendor, hidden and unhide, never Supplier, payee, archived or inactive
- g1: the src-tauri error.rs arms are included because its matches are exhaustive, so the workspace still compiles
- g11: adds no dependency, so pins and lockfiles are unchanged
- g14: core holds no SQL; any text mapping is a fixed match
- g15: no CSP, plugin or inline-style change
- g16: crate roots keep #![forbid(unsafe_code)]; new modules add no unsafe
- g4: no command is added; only the exhaustive error-mapping arms in src-tauri/src/error.rs change, so the count stays 57

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| inv-e2-unique-name | A vendor name that matches another ignoring case is rejected (INV-E2): add_vendor and edit_vendor compare trimmed, Rust-lowercased names against every Vendor, hidden ones included. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | `cargo test -p rentbook-core inv_e2_` runs at least 5 tests and all pass<br>A test adds 'Acme Plumbing' then 'acme plumbing ' and gets ExpensesError::DuplicateVendorName, with nothing saved<br>A test renames Vendor B to Vendor A's name in different case and gets DuplicateVendorName<br>A test shows a hidden Vendor's name is still taken<br>A test with a non-ASCII name (e.g. 'ÖLTANK' vs 'öltank') is refused, proving Unicode case folding<br>A test renames a Vendor to its own name with changed case and it is accepted (same VendorId) | The duplicate check skips hidden Vendors, so a hidden name can be reused<br>Renaming a Vendor to its own name is refused because it matches itself<br>Comparison uses eq_ignore_ascii_case, so non-ASCII names differing in case pass | 8 |
| vendor-field-rules | Vendor::new trims every field, maps empty optionals to None, refuses an empty name, a note over 2000 chars and an implausible email; Vendor::restore normalizes only. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | Tests show '  ' as name gives EmptyVendorName and a 2001-char note gives VendorNoteTooLong while 2000 chars is accepted<br>A test shows 'not-an-email' gives InvalidVendorEmail and 'pat@example.test' is accepted<br>A test restores a Vendor with an invalid email or overlong note and it loads<br>crates/rentbook-core/src/expenses/domain/vendor.rs has no field named iban, bank or account<br>The tenant email tests in leasing/domain/tenant.rs pass unchanged, calling the shared is_plausible_email | restore re-runs the save-time checks, so an older record fails to load<br>The note limit counts bytes instead of chars, refusing a 2000-char Hebrew note<br>Whitespace-only phone is stored as Some("") instead of None | 8 |
| pickable-rule | pickable_vendors returns non-hidden Vendors plus the given current Vendor even if hidden, sorted by name, with no duplicates. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | A test with a hidden current Vendor returns it exactly once among the visible ones<br>A test with current = None returns no hidden Vendor<br>A test with current pointing to a non-hidden Vendor returns it once, not twice<br>Output order is asserted by name in a test | The current Vendor is appended even when not hidden, appearing twice<br>Sorting is case-sensitive so 'bob' sorts after 'Zed' with no test noticing | 8 |
| core-layer-and-errors | Vendor code stays in rentbook-core with no IO or new dependency; every new error maps in src-tauri/src/error.rs to an existing ErrorKind with an id-free message. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | `cargo tree -p rentbook-core -e normal --depth 1` still lists only thiserror and time<br>InvalidVendorEmail maps to ErrorKind::InvalidEmail, like LeasingError::InvalidTenantEmail does<br>AppError::VendorNotFound maps to a Domain message like 'that vendor is not on record', as ExpenseNotFound does<br>The redaction test in src-tauri/src/error.rs covers every new variant and asserts no message contains the id digits<br>VendorRepository is used through &dyn in at least one test (object safety proven) | DuplicateVendorName's message embeds the clashing name or VendorId<br>VendorNotFound mapped to DocumentNotFound kind, which the UI treats as a document refusal<br>A new ErrorKind is added without updating ERROR_KINDS in contract.ts | 8 |

Healer hint: Most likely miss is ASCII-only case folding or hidden Vendors skipped in the duplicate scan; compare trimmed to_lowercase across all Vendors and add the non-ASCII test.
</details>

### Phase 2 — Add vendor storage and migration 0013

Technical ID: `vendor-storage-migration` · Expenses · infrastructure · medium

**Goal** — Vendors are stored in SQLite by a new migration 0013, which also adds a nullable vendor_id column to expenses_expense. Vendors are reachable through a unit-of-work accessor, and INV-E2 is proven on both the in-memory and SQLite units of work.

**Why** — A unit of work is the object that holds all repositories for one all-or-nothing run. Adding a Vendor accessor to its trait forces both implementations (in-memory in core, SQLite in store) to change together, so the port's adapter and the migration form one deliverable. The phase goes past 10 files because the version-list asserts in three existing store tests must be bumped in the same change, or the gate fails.

**Changes**
- Add 0013_vendors.sql: CREATE TABLE expenses_vendor (id INTEGER PRIMARY KEY, name TEXT NOT NULL, phone, email, address, business_number, note all TEXT NULL, hidden INTEGER NOT NULL DEFAULT 0) with no bank columns, and ALTER TABLE expenses_expense ADD COLUMN vendor_id INTEGER NULL with no foreign key (the core in-use check is the guard). Add no UNIQUE or NOCASE index on the name, because SQLite folds only ASCII and would disagree with the core rule
- Bump static MIGRATIONS to [Migration; 12]. Do not edit 0012_expenses.sql
- Add SqliteVendorRepository following SqliteExpenseRepository: borrowed connection, no transaction of its own, hidden stored as 0/1, rows rebuilt with Vendor::restore, next_id as MAX(id)+1 with a highest_removed field so a removed id is never reused in the same run
- Add to UnitOfWorkTransaction a new accessor expenses_and_vendors(&mut self) -> (&mut dyn ExpenseRepository, &mut dyn VendorRepository, &dyn PropertyRepository). Leave expenses() and its callers unchanged. Implement it for InMemoryUnitOfWork (a new vendors BTreeMap staged and applied in run(), with a Stage<VendorId, Vendor> repository) and for SqliteTransaction
- Add contract cases in a new contract_vendors.rs (declared with the same cfg(any(test, feature = "test-support")) as contract.rs) and list them in unit_of_work_contract!: a Vendor saved and hidden reads back, a failed run leaves Vendors unchanged, next_id counts staged removals, and inv_e2_ duplicate-name refusal saves nothing
- Change tests/expense_migration.rs:122-150 so its no-vendor-column assertion builds on migrations()[..11] (the 0012 state), and append 13 to the version lists in expense_migration.rs:107, ledger_repository.rs:186 and lease_repository.rs:482
- Add tests/vendor_migration.rs: build a vault with migrations()[..11] holding one Expense, unlock it with all migrations(), and assert the Expense is still listed, the vendors table exists and is empty, and expenses_expense has a nullable vendor_id column

**Files / areas**
- crates/rentbook-store/src/migrations/0013_vendors.sql (new) and migrations/mod.rs
- crates/rentbook-store/src/vendor_repository.rs (new), lib.rs, unit_of_work.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract_vendors.rs (new), contract.rs (unit_of_work_contract! list), application/mod.rs
- crates/rentbook-store/tests/vendor_migration.rs (new)
- crates/rentbook-store/tests/expense_migration.rs, ledger_repository.rs, lease_repository.rs
- crates/rentbook-store/src/unit_of_work.rs (SqliteTransaction implements expenses_and_vendors; listed only in shorthand.)
- crates/rentbook-core/src/application/mod.rs (Declares contract_vendors module; listed only in shorthand.)
- crates/rentbook-store/src/lib.rs (Declares and exports vendor_repository module; listed only in shorthand.)

**How to verify**
- **Migration 0013 and upgrade from a 0012 vault** — crates/rentbook-store/src/migrations/mod.rs declares `static MIGRATIONS: [Migration; 12]` (was 11)
- **SqliteVendorRepository round-trips faithfully** — Mirrors SqliteExpenseRepository's highest_removed field for next_id
- **Unit-of-work accessor and contract on both stores** — contract_vendors.rs cases appear in unit_of_work_contract! so `cargo test -p rentbook-core` and `cargo test -p rentbook-store --test unit_of_work_contract` both run them
- **SQL stays in the store** — `grep -rn "SELECT\|INSERT\|expenses_vendor" crates/rentbook-core/src` finds no vendor SQL

**Done when** — Migration 0013 stores Vendors in SQLite, and the shared contract suite passes for Vendors on both units of work, together with an upgrade-from-0012 test. Every check under *How to verify* passes its bar.

**Depends on** — Add Vendor record and its rules

**Guards**
- g6: new file 0013_vendors.sql, MIGRATIONS bumped to 12, 0012 untouched, and an upgrade test from a 0012 vault in tests/vendor_migration.rs
- g14: the SQL stays in rentbook-store, and hidden and text columns map through fixed code, never Display/to_string
- g10: the contract case for INV-E2 is named inv_e2_*
- g12: tests use temporary vaults only, never the real app-support folder
- g11: adds no dependency, so pins and lockfiles are unchanged
- g16: crate roots keep #![forbid(unsafe_code)]; new modules add no unsafe
- g17: identifiers use Vendor / hidden, never the GLOSSARY _Avoid_ words
- g9: rentbook-core gains no dependency

**Rollback** — Before the first unlock of a build containing 0013, the user copies the whole vault folder (as for 0010 to 0012). There is no down-migration: to roll back, restore that copy and run a build without 0013. Before any release, reverting the commit removes the migration, because no real vault has run it yet.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| migration-0013-upgrade | 0013_vendors.sql creates expenses_vendor and a nullable expenses_expense.vendor_id; a 0012 vault upgrades with its Expenses intact. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | crates/rentbook-store/src/migrations/mod.rs declares `static MIGRATIONS: [Migration; 12]` (was 11)<br>`git diff main -- crates/rentbook-store/src/migrations/0012_expenses.sql` is empty<br>`cargo test -p rentbook-store --test vendor_migration` passes: built with migrations()[..11], the Expense still lists after unlock<br>The upgrade test asserts vendor_id is nullable via PRAGMA table_info and the vendors table is empty<br>0013_vendors.sql has no UNIQUE/COLLATE NOCASE on name and no bank column<br>Version-list asserts in expense_migration.rs, ledger_repository.rs and lease_repository.rs end in 13 | A UNIQUE COLLATE NOCASE index is added, disagreeing with the core rule on non-ASCII names<br>The old no-vendor-column assertion still uses all migrations and now fails or was deleted<br>vendor_id gets NOT NULL DEFAULT 0, so old Expenses appear to name Vendor 0 | 8 |
| sqlite-vendor-adapter | The adapter stores hidden as 0/1, rebuilds rows with Vendor::restore, uses no transaction of its own, and never reuses a removed id in the same run. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | Mirrors SqliteExpenseRepository's highest_removed field for next_id<br>A contract case saves a hidden Vendor with every optional field set and reads back an equal Vendor<br>A contract case removes the highest Vendor and next_id still skips that id<br>No `.to_string()` or `format!` maps hidden or text columns (grep vendor_repository.rs)<br>vendor_repository.rs never calls `transaction(` or `execute_batch("BEGIN` | hidden read with row.get::<bool> silently treats NULL as error on old rows<br>next_id is MAX(id)+1 only, so a removed then re-added Vendor reuses the id and inherits Documents | 8 |
| uow-contract-both-sides | expenses_and_vendors() exists on UnitOfWorkTransaction for both units of work, and the shared contract (including INV-E2) runs on both. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | contract_vendors.rs cases appear in unit_of_work_contract! so `cargo test -p rentbook-core` and `cargo test -p rentbook-store --test unit_of_work_contract` both run them<br>A contract case named inv_e2_* refuses a duplicate and leaves the Vendor list unchanged after run<br>A failed run leaves Vendors unchanged on both units of work<br>The existing expenses() accessor and its callers are unchanged (git diff shows no caller edits) | The InMemory vendors BTreeMap is staged but never applied in run(), so committed Vendors vanish<br>Contract cases are written only in core tests, never reaching the SQLite harness | 8 |
| store-layer-boundary | Vendor SQL lives only in rentbook-store; rentbook-core gets only the trait accessor and in-memory staging. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | `grep -rn "SELECT\\|INSERT\\|expenses_vendor" crates/rentbook-core/src` finds no vendor SQL<br>rentbook-store's lib.rs exports SqliteVendorRepository the way it exports SqliteExpenseRepository | A helper in core builds the vendor row text for the store<br>The adapter maps an unknown text via Display, breaking the fixed-match rule | 7 |

Healer hint: The usual failure is forgetting to apply staged Vendors in InMemoryUnitOfWork::run or editing 0012's test instead of slicing migrations()[..11]; fix the run() apply and the slice.
</details>

### Phase 3 — Add Vendor as a Documents record kind

Technical ID: `documents-vendor-kind` · Documents · cross-cutting · medium

**Goal** — A Document can be linked to a Vendor (EntityKind::Vendor, text 'vendor'). The existence check sees Vendors, Documents links show the Vendor's name as their label, and every test that used 'vendor' as the unknown kind now uses another invented kind.

**Why** — Vendor's Documents panel and the delete-unlinks-documents rule both need Vendor as a document record kind. Adding the enum variant breaks every exhaustive match, every RepositoryLinkedEntities construction and 11 tests that relied on 'vendor' being unknown, all at once, so they must be fixed in one change. The phase goes slightly past 10 files because of that compile and test sweep, as in Horizon 28's 'Add Expense as a Documents record kind'.

**Changes**
- Add EntityKind::Vendor with fixed text 'vendor' in as_text and parse, and add it to the round-trip lists at document.rs:472-478 and use_cases.rs:531-537
- Change every test that used 'vendor' as the unknown kind to another invented kind such as 'boiler' (never 'expense'): document.rs:482, documents use_cases.rs:558, store tests/document_repository.rs:215, src-tauri tests/documents_commands.rs:338, 343, 734, 817, 918, 920, 1305, 1764
- Widen document_linking() on UnitOfWorkTransaction, InMemoryUnitOfWork and SqliteTransaction with a trailing read-only &dyn VendorRepository, and give RepositoryLinkedEntities a vendors field plus a Vendor arm in exists(). Update its 10 construction sites (contract_expenses.rs:273, contract.rs:1699, documents use_cases.rs:449/767/838, store tests document_repository.rs:259, src-tauri documents.rs:317/339/648/688)
- Put Vendor in the no-roll-up arm of rolled_up next to Lease, Tenant and Expense
- In src-tauri documents.rs, load vendors into Records so link_labels names each linked Vendor by its name, and add the missing_record_label arm 'A vendor no longer on file'. Do not add vendors to record_rows (filter-bar drop-downs are deferred)
- Add contract cases in contract_vendors.rs, listed in unit_of_work_contract!: linking a Document to an unknown Vendor is refused, and linking to a Vendor added earlier in the same run succeeds and survives commit
- Add 'vendor' to DocumentEntityKind in ui/src/ipc/contract.ts. Leave DocumentFilterBar RECORD_KINDS unchanged

**Files / areas**
- crates/rentbook-core/src/documents/domain/document.rs
- crates/rentbook-core/src/documents/application/linked_entities.rs and documents/application/use_cases.rs
- crates/rentbook-core/src/application/unit_of_work.rs, contract.rs, contract_vendors.rs
- crates/rentbook-store/src/unit_of_work.rs and crates/rentbook-store/tests/document_repository.rs
- src-tauri/src/commands/documents.rs and src-tauri/tests/documents_commands.rs
- ui/src/ipc/contract.ts
- crates/rentbook-core/src/documents/application/use_cases.rs (Three RepositoryLinkedEntities sites, rolled_up arm, round-trip list; shorthand only.)
- crates/rentbook-core/src/application/contract.rs (document_linking destructure and RepositoryLinkedEntities at :1698; shorthand only.)
- crates/rentbook-core/src/application/contract_expenses.rs (Destructures document_linking() at :272 and builds RepositoryLinkedEntities; not listed.)

**How to verify**
- **EntityKind::Vendor fixed text and existence check** — document.rs as_text has `EntityKind::Vendor => "vendor"` beside the existing `"expense"` arm, and parse accepts "vendor"
- **Tests no longer use 'vendor' as an unknown kind** — `grep -rn '"vendor"' crates/rentbook-core/src/documents src-tauri/tests/documents_commands.rs crates/rentbook-store/tests/document_repository.rs` shows only real-kind uses
- **Vendor labels come from Rust** — missing_record_label has `EntityKind::Vendor => "A vendor no longer on file"` next to `"An expense no longer on file"`
- **Every document_linking site updated, layers intact** — document_linking() returns `&dyn VendorRepository` (shared, not &mut) as its last element

**Done when** — EntityKind::Vendor works end to end in Documents (link, existence check, Rust name label, missing-record text), and the full test suite passes with no test using 'vendor' as an unknown kind. Every check under *How to verify* passes its bar.

**Depends on** — Add vendor storage and migration 0013

**Guards**
- g14: 'vendor' is a fixed match arm in as_text/parse, which the store reuses
- g5: no new command or field, and the label is a plain name string
- g4: contract.ts changes only DocumentEntityKind, so the command count stays 57
- g13: the replacement unknown kinds are invented words
- g11: adds no dependency, so pins and lockfiles are unchanged
- g15: no CSP, plugin or inline-style change
- g16: crate roots keep #![forbid(unsafe_code)]; new modules add no unsafe
- g17: identifiers use Vendor / hidden, never the GLOSSARY _Avoid_ words
- g7: only a type union changes in the UI; nothing is computed there
- g8: adds no destructive UI action
- g9: rentbook-core gains no dependency
- g6: no migration is added or edited; store tests/document_repository.rs only changes its invented unknown kind

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| entity-kind-vendor | EntityKind::Vendor maps to and from the fixed text 'vendor' and RepositoryLinkedEntities::exists checks the vendor store. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | document.rs as_text has `EntityKind::Vendor => "vendor"` beside the existing `"expense"` arm, and parse accepts "vendor"<br>Round-trip lists in document.rs and documents use_cases.rs include EntityKind::Vendor<br>A contract case linking to an unknown Vendor is refused on both units of work<br>A contract case links to a Vendor added earlier in the same run and the link survives commit<br>rolled_up puts Vendor in the no-roll-up arm with Lease, Tenant and Expense | exists() returns true for any Vendor id, so links to missing Vendors are accepted<br>Vendor is put in a roll-up arm, so a Vendor's Documents show under some Property | 8 |
| unknown-kind-tests-moved | Every test that used 'vendor' as the unknown kind now uses another invented word that is not a real kind. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | `grep -rn '"vendor"' crates/rentbook-core/src/documents src-tauri/tests/documents_commands.rs crates/rentbook-store/tests/document_repository.rs` shows only real-kind uses<br>The replacement word (e.g. 'boiler') is not 'expense' or any EntityKind text<br>Each converted test still asserts the refusal it asserted before | One of the 11 sites (e.g. documents_commands.rs:1764) is missed, so a test now links successfully and is weakened to pass<br>'expense' is used as the unknown kind, so the test checks nothing | 8 |
| vendor-label-in-rust | src-tauri documents.rs names linked Vendors by their name and has a missing-record arm, with no change to record_rows. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | missing_record_label has `EntityKind::Vendor => "A vendor no longer on file"` next to `"An expense no longer on file"`<br>A documents_commands.rs test links a Document to a Vendor and the returned link label equals the Vendor's name<br>record_rows output is unchanged (no Vendor rows in the filter bar)<br>ui/src/ipc/contract.ts DocumentEntityKind includes "vendor" and DocumentFilterBar RECORD_KINDS is unchanged | Vendors are not loaded into Records, so the label falls back to the missing-record text for live Vendors<br>The UI builds the label from a vendor list itself | 8 |
| linking-signature-sites | The widened document_linking() tuple and RepositoryLinkedEntities field are updated at every site, including contract_expenses.rs, with the vendor store read-only. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | document_linking() returns `&dyn VendorRepository` (shared, not &mut) as its last element<br>contract_expenses.rs:272-273, contract.rs:1698, documents use_cases.rs (3 sites), store document_repository.rs and all src-tauri documents.rs sites compile with the new field<br>rentbook-core gains no dependency and no SQL | The vendor store is exposed as &mut, letting linking code change Vendors<br>contract_expenses.rs is missed because it was not listed, breaking `cargo test` | 7 |

Healer hint: Most likely failure is a missed document_linking or 'vendor'-as-unknown site (contract_expenses.rs:272 is not in the file list); grep both patterns repo-wide before running the gate.
</details>

### Phase 4 — Add vendor to Expense and the delete rule

Technical ID: `expense-names-vendor` · Expenses · cross-cutting · medium

**Goal** — An Expense can optionally name a Vendor, stored in expenses_expense.vendor_id. Recording or editing refuses a hidden or unknown Vendor except the hidden one already on the Expense (INV-E4). A delete_vendor use case refuses a Vendor any Expense names and otherwise removes it and unlinks its Documents (INV-E3). Per-Vendor yearly totals by date paid come from Rust.

**Why** — The INV-E3 and INV-E4 rules and the field they guard cannot compile apart: adding vendor_id to ExpenseDetails breaks about 29 struct literals in 10 files across core, store and src-tauri, which must all gain the field in this same change. It is one small slice across layers (domain field, use cases, store column mapping) in the Expenses context, so it exceeds 10 files only because of that mechanical literal sweep. The per-Vendor yearly-total function rides here because it filters on the new vendor_id and is a few lines on top of the existing expenses_for_year; its own rubric dimension grades it separately.

**Changes**
- Add vendor_id: Option<VendorId> to ExpenseDetails with a vendor_id() accessor, and fill it at every existing ExpenseDetails/ExpenseInput literal (None unless a test needs a Vendor)
- Add names_vendor(VendorId) -> Result<bool, ExpenseRepositoryError> to ExpenseRepository, implemented by the InMemory Stage repo, SqliteExpenseRepository (SELECT EXISTS ... WHERE vendor_id = ?) and the use_cases.rs test fake
- Map vendor_id in SqliteExpenseRepository's SELECT_EXPENSE, ExpenseRow read/rebuild and the upsert column list
- Give record_expense and edit_expense a &dyn VendorRepository. record_expense refuses UnknownVendor for a missing id and VendorHidden for a hidden one. edit_expense compares the requested vendor with the stored expense.vendor_id(): keeping the same hidden Vendor is accepted, switching to a hidden Vendor is refused, and clearing it is always allowed. Update callers in contract_expenses.rs and src-tauri commands/expenses.rs, which takes expenses_and_vendors() and passes vendor_id: None until the commands phase
- Add delete_vendor(tx, id) in application/vendor_removal.rs beside expense_removal.rs. In one run it refuses VendorNotFound, refuses VendorInUse when names_vendor is true, otherwise removes the Vendor and calls remove_record_documents(..., EntityKind::Vendor, id), deleting no Document
- Add vendor_expenses_for_year(expenses, vendor, requested_year, today, installation) in year.rs that filters by vendor_id and reuses expenses_for_year, so the year list (today's year plus every year with that Vendor's Expenses), the default year and the total all come from Rust
- Add tests named inv_e4_* (hidden Vendor refused on record, refused on switch, kept on unchanged edit, pickable again after unhide) and inv_e3_* (delete refused while named, hiding leaves the Expense and yearly total unchanged, deleting an unused Vendor leaves its Documents stored and unlinked, a reused id inherits no Documents) in core and as contract cases listed in unit_of_work_contract!
- Extend tests/vendor_migration.rs so the Expense from the 0012 vault reads back with vendor_id None

**Files / areas**
- crates/rentbook-core/src/expenses/domain/expense.rs, expenses/application/ports.rs, use_cases.rs, year.rs
- crates/rentbook-core/src/application/vendor_removal.rs (new), application/mod.rs, unit_of_work.rs (InMemory names_vendor)
- crates/rentbook-core/src/application/contract_vendors.rs, contract_expenses.rs, contract.rs (macro list)
- crates/rentbook-core/src/documents/application/use_cases.rs (ExpenseDetails literals)
- crates/rentbook-store/src/expense_repository.rs and crates/rentbook-store/tests/vendor_migration.rs, expense_migration.rs
- src-tauri/src/commands/expenses.rs, src-tauri/tests/expenses_commands.rs, src-tauri/tests/documents_commands.rs (literals only)
- crates/rentbook-core/src/expenses/application/use_cases.rs (record/edit_expense signatures, test fake names_vendor, ExpenseDetails literals; shorthand.)
- crates/rentbook-store/tests/expense_migration.rs (ExpenseDetails literal needs vendor_id; listed only in shorthand.)
- crates/rentbook-core/src/application/broken_storage.rs (BrokenExpenses implements ExpenseRepository and must add names_vendor.)
- crates/rentbook-core/src/application/unit_of_work.rs (Stage ExpenseRepository gains names_vendor; listed only in shorthand.)
- crates/rentbook-core/src/expenses/application/ports.rs (ExpenseRepository gains names_vendor; listed only in shorthand.)
- crates/rentbook-core/src/application/contract_expenses.rs (ExpenseDetails literals and record_expense callers; listed only in shorthand.)
- crates/rentbook-core/src/expenses/application/year.rs (Adds vendor_expenses_for_year and literals; listed only in shorthand.)

**How to verify**
- **Delete refused while named; hide keeps totals (INV-E3)** — `cargo test --workspace inv_e3_` runs core and contract cases on both units of work, all passing
- **Hidden vendor cannot be picked (INV-E4)** — `cargo test --workspace inv_e4_` passes on both units of work
- **vendor_id persists through every hop** — SELECT_EXPENSE, the row rebuild and the upsert column list in expense_repository.rs all include vendor_id
- **Per-Vendor yearly total computed in core** — A year.rs test with Expenses in two years returns today's year plus both years, newest first

**Done when** — Expenses persist an optional vendor_id guarded by INV-E3/INV-E4 (inv_e3_* and inv_e4_* passing in core and in the contract suite on both units of work), and vendor_expenses_for_year returns a Vendor's years, default year and total by date paid, tested in year.rs. Every check under *How to verify* passes its bar.

**Depends on** — Add vendor storage and migration 0013, Add Vendor as a Documents record kind

**Guards**
- g10: tests named inv_e3_* and inv_e4_*
- g14: the vendor_id column is mapped in rentbook-store only, and core holds no SQL
- g6: no migration is edited, because the column already exists from 0013
- g7: the yearly total and year list are computed in Rust (year.rs)
- g4: no command is added or renamed, so the count stays 57
- g11: adds no dependency, so pins and lockfiles are unchanged
- g15: no CSP, plugin or inline-style change
- g16: crate roots keep #![forbid(unsafe_code)]; new modules add no unsafe
- g17: identifiers use Vendor / hidden, never the GLOSSARY _Avoid_ words
- g5: no command signature changes in this phase
- g9: rentbook-core gains no dependency

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| inv-e3-delete-guard | Deleting a vendor that an Expense names is rejected; hiding it keeps that Expense and the vendor's yearly totals unchanged (INV-E3). Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | `cargo test --workspace inv_e3_` runs core and contract cases on both units of work, all passing<br>A test deletes a named Vendor, gets ExpensesError::VendorInUse, and the Vendor and Expense remain<br>A test hides a named Vendor and vendor_expenses_for_year returns the same expenses and total as before<br>A test deletes an unused Vendor with a linked Document: the Document is still stored and has no link<br>A test re-adds a Vendor after delete and its id inherits no Documents | delete_vendor removes the Documents themselves instead of only the links<br>names_vendor is checked after removing the Vendor, so a failed run leaves it half-deleted<br>The hide test checks the Expense but not the yearly total | 8 |
| inv-e4-hidden-pick | A hidden vendor cannot be picked for a new Expense; unhiding makes it pickable (INV-E4). Editing keeps an already-named hidden Vendor. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | `cargo test --workspace inv_e4_` passes on both units of work<br>record_expense with a hidden Vendor gives VendorHidden; with a missing id gives UnknownVendor<br>A test unhides the Vendor and the same record_expense succeeds<br>edit_expense keeping the same hidden Vendor succeeds; switching to another hidden Vendor gives VendorHidden; clearing to None succeeds | edit_expense compares with the requested details only, so an unchanged hidden Vendor is refused on every edit<br>Unknown and hidden both return VendorHidden, hiding a stale id bug | 8 |
| vendor-id-persisted | ExpenseDetails.vendor_id is read and written by SqliteExpenseRepository and every ExpenseRepository implementer has names_vendor. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | SELECT_EXPENSE, the row rebuild and the upsert column list in expense_repository.rs all include vendor_id<br>A store test saves an Expense naming a Vendor and reads it back with the same vendor_id<br>tests/vendor_migration.rs shows the 0012-era Expense reads back with vendor_id None<br>BrokenExpenses in application/broken_storage.rs implements names_vendor returning a Storage error | The upsert omits vendor_id so edits silently clear it<br>names_vendor gets a default `Ok(false)` trait body, so broken storage lets a named Vendor be deleted | 8 |
| yearly-total-rust | vendor_expenses_for_year filters by vendor_id and reuses expenses_for_year, so years, default year and total follow the AnnualReport rules by date paid. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | A year.rs test with Expenses in two years returns today's year plus both years, newest first<br>A test with another Vendor's Expense in the same year excludes it from the total<br>An Expense with no Vendor never counts toward any Vendor total<br>The function takes `today` as a parameter and reads no clock | Totals are grouped by recorded date instead of paid_on<br>The year list omits today's year when the Vendor has no Expense this year | 7 |

Healer hint: Most likely failure is BrokenExpenses (application/broken_storage.rs, not in the file list) lacking names_vendor or edit_expense refusing an unchanged hidden Vendor; implement the broken method and compare against the stored vendor_id.
</details>

### Phase 5 — Add Tauri commands for vendors

Technical ID: `vendor-commands` · Expenses · interface · medium

**Goal** — The webview can list, add, edit, hide/unhide and delete Vendors, read a Vendor's Expenses for a year with its total, get the pickable-Vendor list for the Expense form, and send or receive vendorId on Expenses. All of it is registered and mirrored in contract.ts.

**Why** — Tauri commands are the only entry point from the React UI into Rust, so both screens wait on them. They are one interface deliverable: seven new commands, plus vendor fields on the existing expense DTOs (the plain data objects sent to the UI), with the registration lists and count asserts bumped together so the gate stays green.

**Changes**
- Add commands/vendors.rs with pub async fn commands using spawn_blocking and session.with_store: list_vendors(showHidden) returns VendorRowDto {id, name, phone, email, address, businessNumber, note, hidden, deletable} with deletable from names_vendor; vendor_choices(expenseId: Option<u64>) returns pickable_vendors for that Expense's current Vendor; vendor_expenses(vendorId, year: Option<i32>) returns {year, years, expenses, totalMinor, currency} from vendor_expenses_for_year with today from the injected clock; add_vendor(input), edit_vendor(vendorId, input), set_vendor_hidden(vendorId, hidden) and delete_vendor(vendorId)
- In commands/expenses.rs add vendor_id: Option<u64> with #[serde(default)] to ExpenseInput and pass it to record_expense/edit_expense, and add vendorId, vendorName and vendorHidden to ExpenseRowDto, built in Rust from a vendor map
- Register the seven commands in build.rs COMMANDS, generate_handler! in lib.rs and capabilities/default.json (allow-kebab entries), and bump both 57 asserts in tests/commands.rs (:671, :712) to 64
- Mirror the commands, VendorRowDto, VendorInput, VendorExpensesDto, the new ExpenseRowDto fields and the optional ExpenseInput vendorId in contract.ts Commands and COMMAND_ARG_KEYS. ERROR_KINDS does not change. Add the new row fields to expenseFixture.ts so typecheck passes
- Add tests/vendors_commands.rs, reusing the FixedClock open_profile pattern from expenses_commands.rs: add/rename refuses a duplicate (inv_e2_), delete is refused while an Expense names the Vendor and deletable is false (inv_e3_), hide keeps the yearly total and the row's vendorHidden is true, record with a hidden Vendor is refused and editing while keeping it is accepted (inv_e4_), vendor_choices includes the current hidden Vendor only for its own Expense, the year list and default year come from the clock, delete unlinks Documents, and refusal messages hold no ids
- Add vendorId to the general()/on() builders in tests/expenses_commands.rs

**Files / areas**
- src-tauri/src/commands/vendors.rs (new) and commands/mod.rs
- src-tauri/src/commands/expenses.rs
- src-tauri/build.rs, src-tauri/src/lib.rs, src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs and src-tauri/tests/vendors_commands.rs (new), src-tauri/tests/expenses_commands.rs
- ui/src/ipc/contract.ts and ui/src/ipc/contract.test.ts
- ui/src/screens/expenseFixture.ts

**How to verify**
- **Seven commands registered and mirrored** — src-tauri/tests/commands.rs asserts 64 in both places that said 57
- **INV-E2/E3/E4 hold through the commands** — src-tauri/tests/vendors_commands.rs has tests prefixed inv_e2_, inv_e3_ and inv_e4_, all passing
- **Rust computes every derived value; errors redacted** — A test with a FixedClock in a year with no Expenses still gets that year in years and as the default year

**Done when** — Seven registered vendor commands (64 in total) mirrored in ui/src/ipc/contract.ts, proven by src-tauri/tests/vendors_commands.rs. Every check under *How to verify* passes its bar.

**Depends on** — Add vendor to Expense and the delete rule, Add Vendor record and its rules

**Guards**
- g4: every command is in build.rs, generate_handler! and capabilities, is a pub async fn with spawn_blocking, and is mirrored in contract.ts. Both count asserts go from 57 to 64
- g5: field names are name, phone, email, address, businessNumber, note, hidden, deletable, vendorId, so none contains path/dir/folder; no_path_commands.rs still passes
- g7: deletable, hidden, years, year, totalMinor and the pickable list are all computed in Rust
- g13: invented vendors and emails on example.test
- g10: the command tests carry inv_e2_/inv_e3_/inv_e4_ names
- g15: no CSP, plugin or inline-style change
- g17: identifiers use Vendor / hidden, never the GLOSSARY _Avoid_ words
- g8: adds no destructive UI action
- g16: src-tauri/src/lib.rs keeps #![forbid(unsafe_code)]; only generate_handler! entries are added

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| command-registration | Each vendor command is a pub async fn using spawn_blocking, in build.rs COMMANDS, generate_handler!, capabilities and contract.ts. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | src-tauri/tests/commands.rs asserts 64 in both places that said 57<br>ui/src/ipc/contract.ts Commands and COMMAND_ARG_KEYS list list_vendors, vendor_choices, vendor_expenses, add_vendor, edit_vendor, set_vendor_hidden, delete_vendor<br>`npm --prefix ui test -- contract` passes, matching TS arg keys to the Rust camelCase parameters<br>ExpenseInput.vendorId is optional in TS and #[serde(default)] in Rust, so old callers still deserialize | vendor_choices takes expense_id but TS sends expenseId as required, breaking new-Expense opening<br>set_vendor_hidden is added to COMMANDS but not to capabilities/default.json | 8 |
| acceptance-through-ipc | The three spec lines hold at the command boundary: duplicate name refused, named Vendor not deletable and hide keeps totals, hidden Vendor not pickable until unhidden. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | src-tauri/tests/vendors_commands.rs has tests prefixed inv_e2_, inv_e3_ and inv_e4_, all passing<br>list_vendors returns deletable false for a named Vendor and delete_vendor is refused<br>After hide, vendor_expenses returns the same totalMinor and the Expense row's vendorHidden is true<br>vendor_choices(None) omits a hidden Vendor; vendor_choices(Some(its Expense)) includes it; after unhide vendor_choices(None) includes it | deletable is computed from the current year's Expenses only<br>vendor_choices returns all Vendors and leaves filtering to React | 8 |
| rust-computed-dto | years, year, totalMinor, deletable, hidden, vendorName and the pickable list come from Rust with today from the injected clock; refusals carry no ids. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | A test with a FixedClock in a year with no Expenses still gets that year in years and as the default year<br>ExpenseRowDto rows carry vendorName from a Rust vendor map, and null vendor fields when no Vendor<br>A test asserts a refusal message contains no raw Vendor or Expense id<br>`cargo test -p rentbook-app --test no_path_commands` passes with the new DTOs | The command reads OffsetDateTime::now_local instead of the injected clock<br>VendorInUse's message names the Expense id that uses the Vendor | 8 |

Healer hint: Most likely failure is a COMMAND_ARG_KEYS or capability mismatch or an optional Option<u64> arg not matching TS; run commands.rs and contract.test.ts and align names.
</details>

### Phase 6 — Add the Vendors page

Technical ID: `vendors-page` · Expenses · interface · medium

**Goal** — The landlord has a Vendors sidebar page to add, edit or rename a Vendor in a SlideOver, see contact details, open the Vendor's Documents, show hidden Vendors and Hide/Unhide them, and Delete a Vendor (only when Rust says it is deletable) through an in-page Yes / Cancel. The page also shows the Vendor's Expenses for a chosen year with the Rust total.

**Why** — This is the screen the task asks for, and it only renders what the vendor commands return. It follows TenantsScreen's list-plus-SlideOver shape and the Expenses page's year bar, with the form split into its own file to keep each component small.

**Changes**
- Add 'Vendors' after 'Expenses' to PAGES and ICONS in Sidebar.tsx, add PAGE_ACTIONS Vendors: '+ Add vendor' and a render branch for <VendorsScreen/> in ShellScreen.tsx, and update the PAGES copy in ShellScreen.test.tsx
- Build VendorsScreen on the TenantsScreen shape: a card+table list from list_vendors with row-end Edit, Documents, Expenses, Hide/Unhide buttons, a 'Show hidden' toggle that re-calls list_vendors(showHidden), and a 'hidden' marker from the Rust flag. Delete is offered only when the row's deletable is true
- Use BulkDeleteConfirm with question 'Delete this vendor? Its documents are kept.' and Yes / Cancel. Do not use TypedConfirmation, window.confirm, alert or prompt
- Build VendorForm in a SlideOver with Name, Phone, Email, Address, Business number and Note. Rust refusals (InvalidEmail and duplicate name) show in the refusal area, and closing drops input without asking
- Open a SlideOver with <DocumentsPanel entityKind="vendor" entityId={id}/> from each row
- Show a Vendor's Expenses from vendor_expenses: rows in the returned order, a year select over the returned years, and the returned totalMinor formatted with formatMinor. Use no new Date, no summing and no sorting in React
- Add vendors.css (className only) and @import it from styles/index.css, following docs/design-guide.md. Add one line to the guide's Destructive actions noting that Expense and unused-Vendor delete use the in-page Yes / Cancel (D28)
- Add Vitest tests querying by role: list and empty state, add, rename, an InvalidEmail refusal, show hidden, hide/unhide, Delete absent when not deletable, delete Yes and Cancel, year switch, and the Documents panel opening

**Files / areas**
- ui/src/screens/VendorsScreen.tsx and VendorsScreen.test.tsx (new)
- ui/src/screens/VendorForm.tsx and VendorForm.test.tsx (new)
- ui/src/screens/Sidebar.tsx, ShellScreen.tsx, ShellScreen.test.tsx
- ui/src/styles/screens/vendors.css (new) and ui/src/styles/index.css
- docs/design-guide.md

**How to verify**
- **Delete only when deletable, with Yes / Cancel** — VendorsScreen.test.tsx shows no Delete button for a row with deletable false
- **Hide / Unhide and Show hidden** — A test toggles Show hidden and asserts list_vendors was called with showHidden true
- **VendorForm in a SlideOver shows Rust refusals** — A test with an InvalidEmail refusal shows the message in the SlideOver and keeps it open
- **Year total, Documents and layout rules** — VendorsScreen.tsx has no `new Date`, `.reduce(`, `.sort(` or `+=` on amounts

**Done when** — A Vendors sidebar page (VendorsScreen with VendorForm) covered by Vitest tests for list, add, rename, hide/unhide, guarded delete, Documents and year total. Every check under *How to verify* passes its bar.

**Depends on** — Add Tauri commands for vendors

**Guards**
- g7: the UI shows the Rust years, year, totalMinor, hidden and deletable values and only formats money
- g8: delete uses BulkDeleteConfirm Yes / Cancel and is offered only for deletable Vendors; Hide/Unhide is not destructive
- g15: styles via className in styles/screens/vendors.css, with no inline style
- g17: UI text uses Vendor, Hide, Unhide, Show hidden and hidden, never Archive, Inactive, Supplier or Payee
- g13: test fixtures use invented names and example.test emails

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| guarded-delete | Delete is offered only when the row's Rust deletable flag is true and uses BulkDeleteConfirm's question prop; no typed phrase or window dialogs. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | VendorsScreen.test.tsx shows no Delete button for a row with deletable false<br>A test clicks Delete then Cancel and delete_vendor is not called; Yes calls it once with the vendorId<br>VendorsScreen.tsx passes question 'Delete this vendor? Its documents are kept.' to BulkDeleteConfirm<br>`grep -n "window.confirm\\|alert(\\|prompt(\\|TypedConfirmation" ui/src/screens/Vendor*.tsx` finds nothing<br>A test shows Yes is disabled while delete_vendor is pending (BulkDeleteConfirm busy prop) | Delete is shown for every row and relies on the Rust refusal<br>Yes stays enabled while the call is in flight, allowing a double delete | 8 |
| hide-show-hidden | Hide/Unhide call set_vendor_hidden and refresh; Show hidden re-calls list_vendors(showHidden) and hidden rows show the Rust flag. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | A test toggles Show hidden and asserts list_vendors was called with showHidden true<br>A hidden row shows a 'hidden' marker and an Unhide button; a visible row shows Hide<br>UI text uses Hide, Unhide, Show hidden; `grep -in "archiv\\|inactive\\|supplier\\|payee" ui/src/screens/Vendor*` finds nothing | React filters hidden rows locally from one full list instead of passing showHidden<br>After Hide the list is not refreshed and the row keeps its old button | 8 |
| form-refusals | VendorForm sends trimmed-as-typed input and shows InvalidEmail and duplicate-name refusals in the refusal area; closing drops input silently. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | A test with an InvalidEmail refusal shows the message in the SlideOver and keeps it open<br>A test with a duplicate-name refusal shows the Rust message<br>A rename test calls edit_vendor with the vendorId and new name and the row shows the new name after refresh<br>Closing the SlideOver asks nothing | The form validates email with its own regex, contradicting Rust<br>The duplicate check is done in React against the loaded list | 8 |
| no-ui-computation | The Vendor's Expenses show returned rows, years and totalMinor formatted only; Documents open in DocumentsPanel; styling is className-only. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | VendorsScreen.tsx has no `new Date`, `.reduce(`, `.sort(` or `+=` on amounts<br>A year-switch test calls vendor_expenses with the chosen year and shows the returned total via formatMinor<br>A test opens Documents and DocumentsPanel calls list_documents with kind 'vendor'<br>Sidebar PAGES has 'Vendors' right after 'Expenses' and ShellScreen.test.tsx's PAGES list matches<br>vendors.css is @imported from styles/index.css and Vendor*.tsx has no `style=` | The default year is picked in React with new Date().getFullYear()<br>ShellScreen PAGE_ACTIONS gets '+ Add vendor' but the button does not open the form | 7 |

Healer hint: Most likely failure is local filtering or date use in React or a Delete button shown regardless of deletable; drive everything from the DTO flags and grep for new Date/.sort.
</details>

### Phase 7 — Add the vendor picker to the Expense form

Technical ID: `expense-vendor-picker` · Expenses · interface · small

**Goal** — The Expense form has a Vendor select fed by vendor_choices (non-hidden Vendors, plus the hidden Vendor already on an Expense being edited) with a 'No vendor' option. Expense rows show the Vendor name and a 'hidden' marker from Rust.

**Why** — This is the user-facing half of 'vendor on an Expense'. It touches only the existing Expenses screen files, not the Vendors page, so it is its own small, reviewable change. React never filters hidden Vendors itself; Rust supplies the list.

**Changes**
- When the Expense SlideOver opens, ExpensesScreen calls vendor_choices with the edited Expense's id (or none for a new one) and passes the result to ExpenseForm as a prop
- Add a Vendor select with 'No vendor' first, prefilled from the Expense's vendorId, and send vendorId (or null) in ExpenseInput. A VendorHidden or UnknownVendor refusal shows in the SlideOver refusal area
- Add a Vendor column to the Expense rows showing vendorName and, when vendorHidden is true, a 'hidden' marker. Show nothing extra when there is no Vendor
- Add a fixture row naming an invented Vendor in expenseFixture.ts and a className for the marker in expenses.css
- Add Vitest tests: the picker shows only the options Rust returned, an edit keeps the current hidden Vendor selected, choosing 'No vendor' sends null, and a row shows the Vendor name and hidden marker

**Files / areas**
- ui/src/screens/ExpenseForm.tsx and ExpenseForm.test.tsx
- ui/src/screens/ExpensesScreen.tsx and ExpensesScreen.test.tsx
- ui/src/screens/expenseFixture.ts
- ui/src/styles/screens/expenses.css

**How to verify**
- **Picker shows only what vendor_choices returns (INV-E4 UI)** — An ExpenseForm test with vendor_choices returning two Vendors shows exactly 'No vendor' plus those two options
- **Editing keeps the current hidden Vendor; No vendor sends null** — A test edits an Expense naming a hidden Vendor and the select shows that Vendor selected
- **Expense rows show Vendor name and hidden marker** — An ExpensesScreen test shows the fixture Vendor's name in its row and 'hidden' when vendorHidden is true

**Done when** — The Expense form's Rust-fed vendor picker and the Vendor column on Expense rows, covered by Vitest tests. Every check under *How to verify* passes its bar.

**Depends on** — Add Tauri commands for vendors

**Guards**
- g7: the pickable list, name and hidden flag come from Rust, and React does no filtering
- g15: the marker is styled with className in expenses.css
- g17: the marker text is 'hidden' and the option is 'No vendor'
- g13: the fixture vendor is invented
- g8: adds no destructive action; the existing Expense delete confirm is untouched

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| picker-from-rust | A hidden vendor cannot be picked for a new Expense: the select lists 'No vendor' then exactly the Vendors vendor_choices returned, with no React filtering. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | An ExpenseForm test with vendor_choices returning two Vendors shows exactly 'No vendor' plus those two options<br>ExpensesScreen calls vendor_choices with no expenseId for a new Expense and with the Expense id for an edit<br>`grep -n "hidden" ui/src/screens/ExpenseForm.tsx` shows no filter on a hidden flag | The form calls list_vendors and filters hidden ones in React<br>vendor_choices is called once at screen load, so an edit never gets its current hidden Vendor | 8 |
| edit-keeps-hidden | An edit prefills vendorId from the row and sends it back unchanged; choosing 'No vendor' sends vendorId null; Rust refusals show in the SlideOver. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | A test edits an Expense naming a hidden Vendor and the select shows that Vendor selected<br>Saving unchanged calls edit_expense with the same vendorId<br>Choosing 'No vendor' and saving sends vendorId: null (assert the call args, as ExpenseForm.test.tsx already does for details)<br>A VendorHidden refusal is shown in the SlideOver refusal area | 'No vendor' sends vendorId: 0 or omits the key on edit, leaving the old Vendor in place<br>Existing call-arg assertions are loosened to objectContaining instead of adding vendorId | 8 |
| row-vendor-column | Rows show vendorName and a 'hidden' marker only when vendorHidden is true, styled by className in expenses.css. Scale: 10 = nothing more a reviewer could ask; 8 = competent and complete; minScore is the acceptable bar. | An ExpensesScreen test shows the fixture Vendor's name in its row and 'hidden' when vendorHidden is true<br>A row with vendorName null shows no marker and no placeholder text<br>expenseFixture.ts ROOF and ACCOUNTANT carry vendorId, vendorName, vendorHidden; a fixture Vendor name is invented<br>No `style=` in ExpensesScreen.tsx or ExpenseForm.tsx | The marker shows for every row with a Vendor regardless of vendorHidden<br>The marker uses an Avoid word like 'archived' | 7 |

Healer hint: Most likely failure is calling vendor_choices without the edited Expense's id or sending vendorId undefined instead of null; pass the id and assert the exact args.
</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Horizon 28 Expenses module baseline | present — expenses/{domain/expense.rs (256 lines), domain/errors.rs, application/ports.rs, use_cases.rs (295), year.rs (163)} exist. HEAD is 743b6b4 'Horizon 28 — Expenses records and page'. No vendor code exists anywhere in core/store/src-tauri/ui except the test sites listed below. | crates/rentbook-core/src/expenses/ | The assumptions in the analysis hold. Plan against this baseline. |
| needs: Expense.vendor_id field | missing — ExpenseDetails (expense.rs:38-46) has property_id, unit_id, category, amount, paid_on, note and no vendor field. Expense::restore (expense.rs:71-73) calls new(), so restore re-runs the amount and note checks. Tenant::restore (tenant.rs:34-40) only normalizes. | crates/rentbook-core/src/expenses/domain/expense.rs | Add vendor_id: Option<VendorId> to ExpenseDetails and an accessor. About 29 ExpenseDetails/ExpenseInput struct literals in 10 files must gain the field (year.rs, use_cases.rs, expense.rs, documents use_cases.rs, contract_expenses.rs, store expense_repository.rs, expense_migration.rs, src-tauri expenses.rs, expenses_commands.rs, documents_commands.rs). Model Vendor::restore on Tenant::restore (normalize only, no email re-check), not on Expense::restore. |
| needs: VendorId in shared kernel | missing — shared/ids.rs defines LeaseId, UnitId, TenantId, LedgerEntryId, PropertyId, DocumentId, ExpenseId through raw_conversions! (ids.rs:28-56). shared/mod.rs:11 re-exports them. | crates/rentbook-core/src/shared/ids.rs | Add VendorId to ids.rs, raw_conversions!, the round-trip test, and the shared/mod.rs pub use. |
| needs: ExpensesError variants for vendors | missing — ExpensesError (errors.rs:6-21) has NonPositiveAmount, NoteTooLong, UnitWithoutProperty, UnitNotOnProperty, UnknownUnit, UnknownProperty, Money. AppError has ExpenseNotFound (application/error.rs:48) but no VendorNotFound. | crates/rentbook-core/src/expenses/domain/errors.rs | Add vendor variants such as EmptyVendorName, VendorNoteTooLong, InvalidVendorEmail, DuplicateVendorName, VendorInUse, VendorHidden and UnknownVendor, plus AppError::VendorNotFound. src-tauri error.rs From<AppError> (lines 264-290) is an exhaustive match, and expenses_refusal (446-466) matches ExpensesError, so both need new arms. The error.rs redaction test (523-552) asserts messages hold no ids and no 'Expense', so extend it. |
| needs: ExpenseRepository port shape | present — trait ExpenseRepository has next_id, get, save, remove, list (ports.rs:12-21), all object-safe. It has no per-vendor query. | crates/rentbook-core/src/expenses/application/ports.rs | The INV-E3 in-use check can scan list() or use a new names_vendor(VendorId) method. A new port method must also be added to the InMemory Stage impl (unit_of_work.rs:692-716), SqliteExpenseRepository, and the test fake in use_cases.rs:67-89. Add a separate VendorRepository port (next_id, get, save, remove, list) next to it. |
| needs: edit_expense loads the stored expense first (INV-E4) | present — edit_expense (use_cases.rs:19-30) loads the stored expense before check_ownership and expense.edit, so the stored vendor_id is available to compare. record_expense (8-17) takes only expenses plus a UnitLookup. | crates/rentbook-core/src/expenses/application/use_cases.rs | Give record_expense and edit_expense a vendor read (&dyn VendorRepository or a lookup trait). The INV-E4 check compares the requested vendor with expense.vendor_id() before edit(). Every caller must be updated: contract_expenses.rs:36-42 and 120-135, src-tauri expenses.rs:135-163, and the local unit tests. |
| needs: year computation reusable for per-vendor totals | present — expenses_for_year(expenses, requested_year, today, installation) (year.rs:21-51) builds the year list from the given expenses plus today's year (newest first), sorts by paid_on and id descending, and sums with checked_add. | crates/rentbook-core/src/expenses/application/year.rs | The Vendors page's per-vendor year list, default year and total can reuse it: filter expenses by vendor_id, then call expenses_for_year. No new year logic is needed in Rust or the UI. |
| needs: cross-context delete pattern (expense_removal.rs) | present — delete_expense(tx, id) (expense_removal.rs:13-20) checks get, calls remove, then remove_record_documents(tx.documents().0, EntityKind::Expense, id.raw()) in the caller's run. application/mod.rs:16 re-exports it. | crates/rentbook-core/src/application/expense_removal.rs | Put delete_vendor beside it (e.g. application/vendor_removal.rs). In one tx it does the INV-E3 in-use check over expenses, remove, then remove_record_documents(..., EntityKind::Vendor, id). Vendor lives in Expenses, but document unlinking crosses into Documents, so it belongs in application/. |
| needs: UnitOfWorkTransaction vendor accessor | missing — expenses() returns (&mut dyn ExpenseRepository, &dyn PropertyRepository) (unit_of_work.rs:84, InMemory 242-244, Sqlite store unit_of_work.rs:134-136). document_linking() returns a 5-tuple ending in &dyn ExpenseRepository (88-96, 246-262; store 138-153). InMemoryUnitOfWork holds 7 BTreeMaps staged in run() (102-155). | crates/rentbook-core/src/application/unit_of_work.rs | Choose: widen expenses() to (&mut Expenses, &mut Vendors, &Properties), or add a vendors() accessor. Recording with a vendor check and deleting with an in-use check both need expenses and vendors borrowed together, so a single accessor returning both is simpler. Also add a vendors field to InMemoryUnitOfWork, Transaction and the run() stage/apply, a Stage<VendorId, Vendor> repo impl, and the Sqlite equivalents. document_linking must also expose vendors for the existence check. |
| needs: shared contract suite for expenses | present — contract_expenses.rs (467 lines) has cases listed in the unit_of_work_contract! macro (contract.rs:90+, re-exported at contract.rs:38), behind cfg(any(test, feature="test-support")) (application/mod.rs:6-9). It runs for InMemory (unit_of_work.rs:757-761) and SQLite (crates/rentbook-store/tests/unit_of_work_contract.rs). | crates/rentbook-core/src/application/contract_expenses.rs | Add the inv_e2_/inv_e3_/inv_e4_ contract cases to a new contract_vendors.rs, or to contract_expenses.rs (which would pass 600 lines), and list each in the macro so both backends run them. |
| needs: shareable email plausibility rule | missing (private) — is_plausible_email is a private fn in leasing/domain/tenant.rs:97-108, called by check_email (90-95), which returns LeasingError::InvalidTenantEmail. Its tests are at tenant.rs:227-243. The shared kernel crates/rentbook-core/src/shared/ (clock, date_range, ids, money, rent_period) has no email module. | crates/rentbook-core/src/leasing/domain/tenant.rs | Move is_plausible_email to shared/email.rs as a pub fn (or pub(crate)), re-export it from shared/mod.rs, and have tenant.rs call it. The tenant tests must pass unchanged, so Expenses never imports leasing. |
| needs: EntityKind::Vendor | missing — EntityKind has Property, Unit, Lease, Tenant, Expense (document.rs:13-20). The doc comment at :11 says adding a vendor is one more variant. as_text (23-31) and parse (33-42) are the fixed mappings. The store maps through these same functions (store document_repository.rs:88 parse, :121 and :311 as_text), so no separate store mapping exists. | crates/rentbook-core/src/documents/domain/document.rs | Add the variant plus the 'vendor' arms in as_text and parse. That one change covers both core and store, and g14 is satisfied because it is a fixed match. |
| needs: every exhaustive EntityKind match handles Vendor | present (5 sites) — core document.rs:24-30 as_text; linked_entities.rs:23-32 exists(); documents/application/use_cases.rs:238-247 rolled_up (Lease\|Tenant\|Expense arm); src-tauri commands/documents.rs:819-826 missing_record_label. The parse match has a wildcard. The UI DocumentFilterBar.tsx:23-28 RECORD_KINDS list is not exhaustive (it already omits expense). | crates/rentbook-core/src/documents/application/linked_entities.rs | The compiler will flag each match. Add Vendor to the rolled_up non-rollup arm, add a vendors lookup to exists(), and add 'A vendor no longer on file' to missing_record_label. Leave RECORD_KINDS alone (filter-bar drop-downs are out of scope). |
| needs: RepositoryLinkedEntities gains vendors | present (struct) — RepositoryLinkedEntities { properties, leases, tenants, expenses } (linked_entities.rs:13-18) is built at 10 sites: core contract_expenses.rs:273, contract.rs:1699, documents use_cases.rs:449/767/838, store tests document_repository.rs:259, src-tauri documents.rs:317/339/648/688. | crates/rentbook-core/src/documents/application/linked_entities.rs | Adding a vendors field breaks all 10 literals at compile time. Do it in one phase together with widening document_linking(). |
| needs: Vendor labels on document links | present (pattern) — src-tauri documents.rs Records {properties, leases, tenants, expenses} (469-489) and link_labels (515-544) name each linked record, with expenses via expense_label. record_rows (549-598) lists only properties/units/leases/tenants. | src-tauri/src/commands/documents.rs | Add vendors to Records::load and give each Vendor a link label (its name). Do not add vendors to record_rows (filter bar is out of scope). documents.rs is 863 lines, so keep the addition small. |
| conflict: tests using 'vendor' as the unknown EntityKind | 11 sites break once 'vendor' parses: core document.rs:482 and documents/application/use_cases.rs:558 (EntityKind::parse("vendor") expected Err); store tests/document_repository.rs:215 (raw INSERT 'vendor' expected storage error); src-tauri tests/documents_commands.rs:338, 343, 734, 817, 918, 920, 1305, 1764. | src-tauri/tests/documents_commands.rs | In the same phase that adds EntityKind::Vendor, change each of these to another invented kind (e.g. 'boiler' or 'mortgage'), not 'expense'. Also add EntityKind::Vendor to the round-trip lists at document.rs:472-478 and use_cases.rs:531-537. |
| conflict: expense_migration.rs asserts no vendor column | tests/expense_migration.rs:122-150 builds a vault with all of migrations() and asserts optional columns == [id, property_id, unit_id, note] (148) and no column containing 'vendor' (149). After 0013 adds nullable vendor_id, this fails. | crates/rentbook-store/tests/expense_migration.rs | Rewrite that test to build on migrations()[..11] (the 0012 state), or update it to expect vendor_id. Do this together with the 0013 migration. |
| needs: migration 0013 slot | present — MIGRATIONS: [Migration; 11] runs versions 2..12, and the last is 0012_expenses.sql (store migrations/mod.rs:3-15). 0012 creates expenses_expense with no FKs and an index on paid_on. Vault LATEST_SCHEMA_VERSION=1 is for vault-only migrations and is unaffected. | crates/rentbook-store/src/migrations/mod.rs | Add 0013_vendors.sql: CREATE TABLE expenses_vendor or vendors (no bank columns), plus ALTER TABLE expenses_expense ADD COLUMN vendor_id INTEGER NULL with no FK. Bump to [Migration; 12]. Never edit 0012. |
| needs: version-list asserts to bump | present — hard-coded [1..=12] lists at store tests/expense_migration.rs:107, tests/ledger_repository.rs:186, tests/lease_repository.rs:482. Upgrade tests follow the pattern new_vault(&migrations()[..N]), then unlock_with_password_with(..., migrations()) (expense_migration.rs:91-119, BEFORE_EXPENSES_MIGRATION=10). | crates/rentbook-store/tests/expense_migration.rs | Append 13 to all three lists. Add tests/vendor_migration.rs that upgrades from migrations()[..11] (a 0012 vault holding an expense) and asserts the expense reads back with vendor_id None. |
| needs: Sqlite expense repository vendor column | present (to extend) — SqliteExpenseRepository (170 lines) uses SELECT_EXPENSE with 8 columns (expense_repository.rs:12-13), ExpenseRow::read/rebuild (43-82) and an upsert listing every column (105-125). It tracks highest_removed so next_id never reuses an id. | crates/rentbook-store/src/expense_repository.rs | Add vendor_id to the SELECT, the row, rebuild and the upsert. Add a new SqliteVendorRepository file following the same pattern (borrowed connection, no own transaction, highest_removed so a reused id cannot inherit document links), and register it in store lib.rs and the SqliteUnitOfWork tx struct (store unit_of_work.rs:49-83). |
| needs: src-tauri expense commands to extend | present — expenses.rs (321 lines): ExpenseRowDto (45-57) has no vendor fields, ExpenseInput (105-115) has no vendorId, list/record/edit/delete are pub async fn with spawn_blocking (59-102), *_in fns use session.with_store(\|store, today\|), in_run helper (174-181), expense_label for doc links (278-285). | src-tauri/src/commands/expenses.rs | Add vendor_id: Option<u64> (#[serde(default)]) to ExpenseInput, and vendor_id, vendor_name and vendor_hidden to ExpenseRowDto (built in Rust from a vendor map, like property labels). Put vendor commands in a new commands/vendors.rs (register in commands/mod.rs) so expenses.rs stays small. contract.test.ts rustArgKeys finds commands in any commands/*.rs file. |
| guard g4: command registration and counts | build.rs COMMANDS has 57 entries (build.rs:1-59), capabilities/default.json has 57 allow-* entries, lib.rs generate_handler! lists expenses at :81-84, tests/commands.rs asserts declared.len()==57 (:671) and functions.len()==57 (:712), and contract.test.ts checks COMMAND_ARG_KEYS against generate_handler! and the Rust param names. | src-tauri/tests/commands.rs | Each new vendor command (e.g. list_vendors, get_vendor/vendor_expenses, add_vendor, edit_vendor, hide_vendor/set_vendor_hidden, delete_vendor) goes in build.rs, capabilities (allow-kebab), generate_handler!, contract.ts Commands and COMMAND_ARG_KEYS. Bump both 57s to 57+N in the same phase. |
| guard g5: no path-like names | tests/no_path_commands.rs rejects param/result names containing path/dir/folder. Vendor 'address' and 'businessNumber' are fine. | src-tauri/tests/no_path_commands.rs | Keep vendor DTO fields as name, phone, email, address, businessNumber, note, hidden, deletable, and avoid names like 'directory'. |
| needs: ErrorKinds for vendor refusals | present — ErrorKind (error.rs:11-...) includes Validation, Domain and InvalidEmail (:43). Tenant email maps to InvalidEmail with the message 'that email address does not look right' (error.rs:301-304). TenantsScreen maps InvalidEmail to a friendly message (TenantsScreen.tsx:31-34). ERROR_KINDS in contract.ts:11 must equal the enum (contract.test.ts:54-59). | src-tauri/src/error.rs | Map InvalidVendorEmail to the existing ErrorKind::InvalidEmail, and duplicate-name, in-use and hidden refusals to Domain/Validation, so ERROR_KINDS need not change. Messages must hold no ids. |
| needs: src-tauri expense command tests | present — tests/expenses_commands.rs (343 lines) has open_profile with FixedClock 2026-05-10, general()/on() ExpenseInput builders (50-67), kind() and stored_count helpers, and delete-unlinks-documents test (295-331). | src-tauri/tests/expenses_commands.rs | Add vendorId to the general()/on() builders. Put the INV-E2/E3/E4 command tests in a new tests/vendors_commands.rs that reuses this setup pattern. |
| needs: UI contract DTOs | present (to extend) — contract.ts (606 lines): DocumentEntityKind = property\|unit\|lease\|tenant\|expense (:243), ExpenseRowDto (388-398), ExpensesYearDto (401-407), ExpenseInput (410-417), Commands list_expenses/record/edit/delete (499-503), COMMAND_ARG_KEYS (571-574). | ui/src/ipc/contract.ts | Add 'vendor' to DocumentEntityKind, vendorId/vendorName/vendorHidden to ExpenseRowDto, vendorId to ExpenseInput, and Vendor DTOs and commands. Update expenseFixture.ts ROOF/ACCOUNTANT (screens/expenseFixture.ts:15-37) with the new fields. |
| needs: Sidebar page list | present — PAGES = [Overview, Properties, Tenants, Leases, Arrears, Expenses, Documents, Backup] with ICONS Record<Page,…> (Sidebar.tsx:1-13). ShellScreen PAGE_ACTIONS (ShellScreen.tsx:18-23) and the page switch (160-167). ShellScreen.test.tsx:15 duplicates the PAGES list and iterates it (:94). | ui/src/screens/Sidebar.tsx | Add 'Vendors' (likely after Expenses) to PAGES with an icon, add a PAGE_ACTIONS '+ Add vendor' entry and a render branch, and update the PAGES copy in ShellScreen.test.tsx. |
| needs: model contact page (TenantsScreen) | present — TenantsScreen.tsx (277 lines): Panel union (add/edit/documents), REFUSALS map for Validation/InvalidEmail, a card+table list with Edit and Documents row buttons, a private TenantForm in a SlideOver with Phone/Email/Notes inputs and an optional() helper, and a DocumentsPanel with entityKind="tenant". | ui/src/screens/TenantsScreen.tsx | Build VendorsScreen.tsx on this shape plus a Show hidden toggle, Hide/Unhide, a Delete that shows only when the Rust deletable flag is true, and a vendor detail with a year select and total (copy the ExpensesScreen year bar). Expect about 300+ lines, so split VendorForm.tsx out, as ExpenseForm.tsx is split out. |
| needs: in-page Yes/Cancel component | present — BulkDeleteConfirm({count, busy, question?, onYes, onCancel}) (BulkDeleteConfirm.tsx:1-25) is already reused for Expense delete with question 'Delete this expense? Its documents are kept.' (ExpensesScreen.tsx:241-248). | ui/src/screens/BulkDeleteConfirm.tsx | Reuse it for vendor delete with a question like 'Delete this vendor? Its documents are kept.' (g8/D28). Do not use window.confirm. |
| needs: Expense form vendor picker | missing — ExpenseForm.tsx (130 lines) takes properties and has Category/Date/Property/Unit/Amount/Note selects. chosenId/textOf helpers (23-27). ExpensesScreen.tsx (270 lines) loads list_expenses and list_properties, and shows rows with a placeOf() label and Edit/Documents/Delete actions. | ui/src/screens/ExpenseForm.tsx | Pass a Rust-filtered vendor choice list (non-hidden, plus the current hidden one when editing) as a prop, add a Vendor select (with 'No vendor'), and add a Vendor column with a 'hidden' marker from vendorHidden. Do not filter hidden vendors in the UI unless Rust provides the list. Prefer a command or a field that returns the pickable list for a given expense. |
| needs: DocumentsPanel reusable for Vendor | present — DocumentsPanel props {call, callRaw, entityKind: DocumentEntityKind, entityId, onRefusal} (DocumentsPanel.tsx:8-14, 202 lines). | ui/src/screens/DocumentsPanel.tsx | Once 'vendor' is in DocumentEntityKind, use it unchanged with entityKind="vendor". |
| needs: one CSS file per screen | present — styles/screens/<page>.css (expenses.css 54 lines, tenants.css, etc.), imported in styles/index.css. design-guide.md §3 says each file is named after its component or page. | ui/src/styles/index.css | Add styles/screens/vendors.css and @import it in index.css. Use className only (g15/CSP). |
| needs: design-guide list/contact page rules | present — design-guide.md (90 lines): lists are a card+table with row-end small buttons (:28-30); add/edit goes in a page-owned SlideOver (:31-33); a new page goes into PAGES with an icon (:24-25); a destructive action takes its confirmation from a decision (:53-62); empty states say so plainly; tests query by role, with emails on example.test (:84-89). It names only Documents bulk delete for BulkDeleteConfirm (:59) and does not mention the h28 Expense delete. | docs/design-guide.md | Follow these rules. Optionally add a line for Expense/Vendor delete (D28) under Destructive actions so the guide matches the code. |
| guard g17: GLOSSARY wording | GLOSSARY.md:131-137 defines Vendor (Avoid: Supplier, contractor, payee) and Hidden vendor (Avoid: Archived, deleted, inactive vendor). | GLOSSARY.md | Button and marker text should be 'Hide', 'Unhide', 'Show hidden' and 'hidden'. Do not use 'Archive' or 'Inactive' in code identifiers or UI. |
| guard g13: invented fixtures | Existing fixtures use invented data ('Invented St 1', 'invented boiler repair', 'invented-password-for-tests'). Tenant tests use example.test. | ui/src/screens/expenseFixture.ts | Vendor fixtures use invented names, emails on example.test/example.invalid, obviously fake phone and business numbers, and no IBAN-like strings. |
| guard g7: UI computes nothing | ExpensesScreen shows the Rust-supplied years, year and totalMinor, and only formats with formatMinor (ExpensesScreen.tsx:128-141). | ui/src/screens/ExpensesScreen.tsx | Vendor DTOs must carry years, year, totalMinor, deletable, hidden and vendorName/vendorHidden on expense rows. The UI only renders them. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | The workflow requires these to pass: scripts/check-pins.sh, rentbook-core normal deps exactly thiserror+time, cargo fmt --check, clippy -D warnings, cargo test --workspace --locked, and ui npm ci/typecheck/test/build. | on push / pull request | .github/workflows/ci.yml (job 'Gate (fmt, clippy, tests, ui)') | 1 |
| g2 | cargo deny (advisories, bans incl. reqwest/hyper/ureq and risky tauri plugins, licenses, sources), npm audit at moderate (root and ui), and gitleaks (secrets, real-looking emails and IBANs). CI only; run locally only with user consent. | on push / pull request | .github/workflows/ci.yml (job 'Security and dependency scan') | all (repo-wide) |
| g3 | Runs the same g10 gate as CI before a push. Active only if core.hooksPath=.githooks, which is currently unset in this clone. | pre-push | .githooks/pre-push | all (repo-wide) |
| g4 | Each new command must be in build.rs COMMANDS, generate_handler!, and capabilities/default.json, and be a pub async fn using spawn_blocking. Its mirror goes in ui/src/ipc/contract.ts. commands.rs asserts declared.len() == 57 (bump it for vendor commands). | cargo test / npm test | CLAUDE.md (Commands) + src-tauri/tests/commands.rs + ui/src/ipc/contract.test.ts | 1, 3, 4, 5 |
| g5 | No command parameter, result or nested field may have a path type, or a name containing path/dir/folder (any case or separator, serde renames included). Vendor 'address' is fine; errors are redacted and id-free. | cargo test | CLAUDE.md + src-tauri/tests/no_path_commands.rs | 3, 4, 5 |
| g6 | Add a new migration file and bump `static MIGRATIONS: [Migration; N]` (now 11, last 0012_expenses.sql). Never edit an applied migration. Each migration gets an upgrade test from an old vault. | review + cargo test | CLAUDE.md (Migrations, g7, spec §14) | 2, 3, 4 |
| g7 | The UI renders only what commands return. Yearly vendor totals, the year list, the default year, deletable/hidden flags and vendor labels come from Rust. money.ts only formats and parses. | review | CLAUDE.md (UI never computes money or dates, ADR 0001, g8) | 3, 4, 5, 6, 7 |
| g8 | Deleting an Expense, or a vendor no Expense names, uses a simple in-page Yes / Cancel (D28). A vendor an Expense names is never deleted, only hidden (INV-E3). Never use window.confirm, alert or prompt. Any other new destructive action needs a decision first. | review | CLAUDE.md (Confirmation rules, g12) | 3, 5, 6, 7 |
| g9 | rentbook-core normal dependencies must be exactly thiserror and time: no IO, SQL, crypto or Tauri in core. | CI / pre-push | .github/workflows/ci.yml + .githooks/pre-push + CLAUDE.md layout | 1, 2, 3, 4 |
| g10 | Every in-scope invariant INV-X# has a test named inv_x#_… (here inv_e2_, inv_e3_, inv_e4_). | review | CLAUDE.md (Every invariant, g11) | 1, 2, 4, 5 |
| g11 | Every Rust dependency is pinned '=x.y.z', npm versions are exact, lockfiles are committed, and builds use --locked and npm ci. | CI / cargo test | CLAUDE.md (Dependencies, h6) + scripts/check-pins.sh + src-tauri/tests/check_pins.rs | 1, 2, 3, 4 |
| g12 | Never push. Commit only when asked. Never launch the app (tauri:dev, cargo run -p rentbook-app). Never touch ~/Library/Application Support/app.rentbook.desktop. The user does all hand checks. | always | CLAUDE.md (Hard rules g13, g14) | 2 |
| g13 | No real personal data in tests or fixtures: invented vendor names, emails only on example.test or example.invalid, no real IBANs or phone numbers. | CI gitleaks / review | CLAUDE.md (h1) + .gitleaks.toml | 1, 3, 5, 6, 7 |
| g14 | Store rows map by fixed match strings, never Display/to_string. There is no SQL outside rentbook-store and rentbook-vault. | review | CLAUDE.md (Store mapping h6, no SQL outside store/vault) | 1, 2, 3, 4 |
| g15 | The CSP is pinned (blob: only in img-src and frame-src). Style with className; inline style only for data-driven widths. Only tauri-plugin-dialog is allowed as a plugin. No network, HTTP clients, CDN assets or web fonts. | cargo test | CLAUDE.md + src-tauri/tests/csp.rs + plugins.rs | 1, 3, 4, 5, 6, 7 |
| g16 | #![forbid(unsafe_code)] stays in every crate root. | review / compile | CLAUDE.md (g5) | 1, 2, 3, 4, 5 |
| g17 | Use GLOSSARY words in code and UI text. For Vendor/Hidden vendor, avoid Supplier, contractor, payee, Archived, deleted and inactive vendor. Read docs/design-guide.md before touching a screen. Tests go next to the code. Commit subjects follow 'Horizon N — <what> (Rentbook)'. | review | CLAUDE.md (Layout, Working style) + GLOSSARY.md | 1, 2, 3, 4, 5, 6, 7 |

## Out of Scope

- Property filter roll-up to expense receipts on the Documents page: deferred from h28, and nothing here depends on it.
- Adding, renaming or deleting expense categories (Settings screen): decision 2026-12-18 keeps the seeded list until Settings exists.
- AnnualReport and the General Expense report section: a separate Slice 3 item. This work only computes per-Vendor yearly totals.
- The remaining Slice 1 pieces (MAP rows 28 to 31): decision 2026-12-18 puts Vendors before them, not with them.
- Vendor bank details or payment execution: spec §6.3 and D27 forbid storing bank details.
- Linking a Vendor to a Tenant or a Property: the spec says a Vendor stands alone.
- Merging duplicate Vendors, Vendor search or bulk Vendor actions: not in the spec or the decisions, and not needed for INV-E2 to E4.
- Running the owed hand checks (h23 to h25), launching the app, or migrating the real vault: user-only work under g13/g14, and the user decided it stays outside this work.
- Pushing to origin: g13. Commit only when asked.
- Vendor and Expense drop-downs in the Documents page filter bar (DocumentFilterBar RECORD_KINDS): fails gate 1 (not asked for, deferred since h28) and gate 2 (Vendor Documents are reached from the Vendor's own panel)
- Extracting DraftLeaseForm's private Field component into a shared module for VendorForm: fails gate 1 (optional cleanup, not asked) and gate 2 (VendorForm works without it)
- A SQLite UNIQUE/NOCASE index on the folded vendor name as a backstop: fails gate 3 (a second enforcement that would disagree with the Unicode core rule on non-ASCII names)
- A foreign key from expenses_expense.vendor_id to the vendors table: fails gate 3 (the core in-use check inside one unit of work is the guard, matching the no-FK style of document links)
- New dedicated ErrorKinds for duplicate name, vendor in use and hidden vendor: fails gate 3 (no screen reacts to them differently than to the existing Validation/Domain/InvalidEmail kinds)
- A vendor filter on the Expenses page: fails gate 1 (no decision asks for it, and the Vendors page already shows a Vendor's Expenses)
- An extra Vendor fixture or format change in export_import_round_trip.rs: fails gate 2 (the database is exported whole, and the schema-version check already refuses a 0013 export in an older app)
- Phone and business-number format validation: fails gate 1 (the user decided these stay free text)

## Success Criteria

- Done means all of the following hold, and the full g10 gate passes locally (check-pins, cargo fmt --check, clippy -D warnings, cargo test --workspace --locked, ui typecheck/test/build). (1) rentbook-core has a Vendor aggregate with a restore constructor. Name is required, trimmed and non-empty. Phone, address and business number are optional free text, trimmed, with empty meaning none. Email is optional, and when given it must pass the same plausible-format save-time check as Tenant email. Note is trimmed, empty means none, and it holds at most 2000 chars. There are no bank fields. Restore never re-runs the save-time checks. (2) Tests named inv_e2_*, inv_e3_* and inv_e4_* exist and pass. INV-E2: adding or renaming to a name that matches another Vendor after trimming and case folding is refused. INV-E3: deleting a Vendor any Expense names is refused. Hiding that Vendor leaves the Expense and the Vendor's yearly totals unchanged. Deleting an unused Vendor removes it and leaves its Documents stored but unlinked. INV-E4: a hidden Vendor is refused for a new Expense or for an edit that changes vendorId. An edit that keeps the hidden Vendor already on the Expense is accepted. After unhide, the Vendor can be picked again. The rules are proven in core, in the shared unit-of-work contract suite (in-memory and SQLite) and in src-tauri command tests. (3) A new migration 0013 adds the vendors table and a nullable vendor_id on expenses_expense, and MIGRATIONS is bumped to 12. 0012 is unchanged. An upgrade test from a 0012 vault keeps existing Expenses with no vendor, and the version-list asserts are updated. (4) EntityKind::Vendor exists, with a fixed text mapping 'vendor' in core and in the store. Every exhaustive EntityKind match and linked-entities site handles it. Every test that used 'vendor' as the unknown kind now uses another invented kind (not 'expense'). (5) The new vendor commands, and vendorId on record_expense, edit_expense and list_expenses rows, are registered in build.rs COMMANDS, generate_handler! and capabilities, written as pub async fn with spawn_blocking, and mirrored in ui/src/ipc/contract.ts. The command count assert in src-tauri/tests/commands.rs is bumped to the new total. no_path_commands, csp and plugins tests still pass. Errors are redacted and carry no ids. (6) The UI has a Vendors sidebar page. It has a SlideOver add/edit form, contact details, a DocumentsPanel for the Vendor, Show hidden with Hide/Unhide, Delete offered only when Rust says the Vendor is deletable, through an in-page Yes / Cancel (never window.confirm), and the Vendor's Expenses with a per-year total, a year list and a default year that all come from Rust. The Expense form has a vendor picker that offers only non-hidden Vendors from Rust, plus the hidden Vendor already on an Expense being edited. Expense rows show the Vendor name and a hidden marker from Rust. Vitest tests cover these screens. (7) UI text and code use GLOSSARY words (Vendor, Hidden vendor) and none of the _Avoid_ words (Supplier, contractor, payee, Archived, deleted vendor, inactive vendor). All fixtures are invented, with emails on example.test or example.invalid.
- Add Vendor record and its rules: The Vendor record with its INV-E2 rules in rentbook-core (aggregate, its VendorRepository port and add/edit/hide use cases as parts of it), with inv_e2_* tests passing.
- Add vendor storage and migration 0013: Migration 0013 stores Vendors in SQLite, and the shared contract suite passes for Vendors on both units of work, together with an upgrade-from-0012 test.
- Add Vendor as a Documents record kind: EntityKind::Vendor works end to end in Documents (link, existence check, Rust name label, missing-record text), and the full test suite passes with no test using 'vendor' as an unknown kind.
- Add vendor to Expense and the delete rule: Expenses persist an optional vendor_id guarded by INV-E3/INV-E4 (inv_e3_* and inv_e4_* passing in core and in the contract suite on both units of work), and vendor_expenses_for_year returns a Vendor's years, default year and total by date paid, tested in year.rs.
- Add Tauri commands for vendors: Seven registered vendor commands (64 in total) mirrored in ui/src/ipc/contract.ts, proven by src-tauri/tests/vendors_commands.rs.
- Add the Vendors page: A Vendors sidebar page (VendorsScreen with VendorForm) covered by Vitest tests for list, add, rename, hide/unhide, guarded delete, Documents and year total.
- Add the vendor picker to the Expense form: The Expense form's Rust-fed vendor picker and the Vendor column on Expense rows, covered by Vitest tests.

## Candid Review

- Verdict at preview: **Rethink**. Biggest worry: Kept at 6 phases, vendor-commands ships vendor_choices and vendorId on ExpenseInput with nothing in the UI using them. No Expense can name a Vendor, so the Vendors page's yearly totals, Delete gate and Hide (phase 5) can never show real data.
- Simpler path: Keep all 7 phases. The hard ceiling is 7 (plan-decompose.md 'Phase cap'), Horizon 26 shipped 7 (state line), and the picker phase is small (4 UI files; ExpenseForm.tsx is 130 lines and ExpensesScreen.tsx 270). If the horizon must stay at 6, fold the picker into vendors-page, because both are UI in the Expenses context. Do not fold documents-vendor-kind into storage: that phase already merges an 11-test sweep with 10 construction sites. The one thing not to do is ship 6 phases as cut, with vendor_choices and the ExpenseInput vendorId built and nothing using them.
- Resolution: the user chose "Keep all 7 steps", so the Expense-form picker lands this horizon and the Rethink was resolved by the change, not overruled.
- Size check, Vendor rows in SQLite table expenses_vendor (inside the vault DB), returned whole by list_vendors over IPC: ~8 KB worst-case per row (2000-char note in UTF-8 plus contact fields) × ~500 vendors (estimate: one private landlord, no real data in the repo) = ~4 MB worst case, typically under 100 KB vs SQLite DB size (TB range) and in-process Tauri IPC (no hard small cap). Far below 2× of any limit: ok
- Size check, names_vendor EXISTS scan on expenses_expense, run once per row by list_vendors to compute deletable (no index on vendor_id): ~500 vendors × ~2,000 expenses (estimate: ~100 a year × 20 years) = ~1M row visits for each list_vendors call vs The page should load in well under a second. SQLite scans millions of small rows per second, so it is fine. Adding an index on vendor_id in 0013 would make it trivial: ok

## Alignment Preview

One round. The mechanical cut first kept 6 phases and deferred the picker. The candid review objected, and the user restored all 7. The 8 planner-chosen assumptions were confirmed.

## Quality Gate

Full path, one critic pass. 0 blockers. 1 major (`phase-blast-radius`, 6/7: phase 4 bundled the yearly-total function without naming it), fixed in place by the orchestrator using the critic's own alternative: the function stays with phase 4 because it filters on the new vendor_id, and it is now named in expectedResult and rationale. Minor fixes applied: phase 1 layer set to cross-cutting with an explicit one-deliverable result; vendor-core-record added to phase 5 dependsOn; g16 and g6 notes added; a busy-state check added to the Vendors delete rubric; 6 duplicate deferred entries removed. Accepted debt (minor): phase 6 adds one design-guide line; spec inputs are named without a file path; some "no computation" greps are proxies. No verification call and no healer call ran.

## Cost

Agent calls: 7 of a budget of 9–11 (memory brief, analyze, discovery, decompose, candid review, rubrics, critic). No patch, verify or healer calls. Stage 3.5 skipped (no size-deferred phases).

## Full analysis

**Domain shape:** business. The work models a domain record (Vendor) and its business rules: unique names, hide-not-delete once named, hidden Vendors not pickable, and yearly totals by date paid, plus how Vendors relate to Expenses, all of which a landlord would recognise.

| Term | Meaning |
|---|---|
| Vendor | Anyone the landlord pays to own or run the rentals (tradesperson, company, bank, city, accountant), stored with a required name and optional phone, email, address, business number and note, and no bank details. |
| Hidden vendor | A Vendor no longer offered when recording an Expense. Its page, Documents and totals stay, and it can be unhidden. A Vendor any Expense names is hidden, never deleted. |
| Expense | Money the landlord paid to own or run the rentals, which may optionally name one Vendor by its id. |
| Hide / Unhide | Take a Vendor out of the Expense vendor picker, or put it back, without changing any Expense or total. |
| Delete vendor | Remove a Vendor that no Expense names, after an in-page Yes / Cancel, leaving its Documents stored but unlinked. |
| Rename | Change a Vendor's name in place so the new name appears everywhere, still unique ignoring case after trimming. |
| Yearly total | The sum of a Vendor's Expenses in one calendar year by date paid, computed in Rust, on the same basis as the AnnualReport. |
| Document link | An (EntityKind, id) pair tying a Document to a record. Vendor becomes one more EntityKind. |

**Assumptions**
- Horizon 28 landed as planned and the repo confirms it. MIGRATIONS has 11 entries and the last is 0012_expenses.sql. The command count assert is 57. UnitOfWorkTransaction::expenses() returns (&mut dyn ExpenseRepository, &dyn PropertyRepository). The expenses module has domain/expense.rs, errors.rs and application/{ports,use_cases,year}.rs. No vendor code or column exists yet.
- User-decided: deleting an unused Vendor unlinks its Documents (remove the (vendor, id) links) in the same unit of work and keeps them stored, the same as Expense delete.
- User-decided: Vendor email gets the same plausible-format save-time check as Tenant email, by sharing the existing tenant rule rather than writing a divergent copy. Phone and business number are free text with no format rule.
- User-decided: the owed hand checks (h23 to h25) stay open outside this work, and no phase waits for them or launches the app.
- confirmed (planner-chosen): for INV-E2, names are compared after trim using Rust's Unicode to_lowercase, so non-ASCII names fold too. The check is enforced in rentbook-core inside the unit of work, by a repository lookup across all Vendors, hidden ones included. No store UNIQUE index on a folded name is added, because SQLite lower() and NOCASE fold only ASCII and would disagree with the core rule.
- confirmed (planner-chosen): the Vendors page year list always includes today's year, the same as list_expenses, plus every year in which that Vendor has Expenses. The default year is today's year from the injected Clock. Both are computed in Rust.
- confirmed (planner-chosen): an Expense row that names a hidden Vendor shows the Vendor's current name plus a 'hidden' marker. Rust supplies the name and a vendorHidden flag, and the UI only renders them.
- planner-chosen (spec INV-E4): edit_expense compares the requested vendorId with the stored one. Keeping a hidden Vendor already on the Expense is accepted, switching to a hidden Vendor is refused, and clearing the vendor is always allowed.
- confirmed (planner-chosen): hidden Vendors still count for INV-E2, so a new Vendor cannot reuse a hidden Vendor's name.
- confirmed (planner-chosen): one new migration 0013 creates the vendors table and adds nullable expenses_expense.vendor_id. The column has no FK, and the core in-use check is the guard, which matches the no-FK style of document links. Before the first unlock of a 0013 build, the user copies the vault folder, as with 0010 to 0012.
- confirmed (planner-chosen): Rust returns a per-Vendor inUse/deletable flag and hidden flag, so the UI never infers them. delete_vendor refuses an in-use Vendor. Refusals reuse the existing Validation/Domain ErrorKinds unless a screen must react to one differently.
- confirmed (planner-chosen): Renaming is an in-place edit of the Vendor record. Expenses reference the Vendor by id, so the new name shows everywhere with no data rewrite.
- confirmed (planner-chosen): Vendor stays inside the Expenses module (spec §6.3), so no cross-module read port is needed. Vendor repository access is a separate vendors() accessor or a widened expenses() tuple, whichever keeps the contract suite object-safe, following the h10 'grow through accessors' decision.
- Export/import needs no format change because the database is exported whole. A 0013 export is refused by an older app through the existing schema-version check.
- confirmed: deleting an unused Vendor keeps its Documents, only unlinked (user, h29 Step 0)
- confirmed: Vendor email gets the Tenant plausible-format check; phone and business number are free text (user, h29 Step 0)
- confirmed: the owed h23-h25 hand checks stay open outside this work (user, h29 Step 0)
- confirmed: all 7 phases kept, the Expense-form vendor picker lands this horizon (user, h29 candid Rethink)
- confirmed: the 8 planner-chosen assumptions (Unicode name fold, hidden names reserved, year list includes today, hidden marker, edit keeps hidden vendor, reused ErrorKinds, no FK on vendor_id, vault copy before 0013) (user, h29 preview)

**Risks**
- Several existing tests use 'vendor' as the example of an unknown EntityKind: core document.rs and use_cases.rs, store document_repository.rs, and src-tauri documents_commands.rs at about eight sites. Adding EntityKind::Vendor breaks them all unless each moves to another invented kind that is not 'expense'.
- About nine exhaustive EntityKind matches and RepositoryLinkedEntities construction sites (core, contract suite, store tests, src-tauri documents.rs, possibly the Documents filter bar's record kinds) must each handle Vendor. Missing one is a compile error or silently drops Vendor links from labels.
- INV-E2 fold mismatch: if a later change adds a SQLite NOCASE/lower() unique index, it disagrees with the Unicode core rule on non-ASCII names, and a backstop violation would surface as a storage fault rather than a domain refusal.
- INV-E3 race inside one run: the in-use check and the delete must happen in the same unit of work. Otherwise a Vendor could be deleted while an Expense names it, leaving a dangling vendor_id with no FK to catch it.
- The INV-E4 edit path must read the stored vendorId. If edit_expense validates only the requested id, it would wrongly refuse an unchanged hidden Vendor, or wrongly accept a switch to a hidden one.
- The migration runs against the landlord's only vault (no undo). A wrong ALTER or a missing upgrade test from a 0012 vault would corrupt or block unlock. The real-vault check is a user hand check this work cannot perform.
- Breaking ADR 0001: computing yearly totals, the year list, the default year, deletable or hidden status, or the hidden-vendor label in React would violate g8 and must stay in Rust.
- Confirmation drift: using window.confirm, a typed phrase, or offering Delete for an in-use Vendor would contradict D28, INV-E3 and g12.
- GLOSSARY drift: UI text such as 'Archive', 'Inactive', 'Supplier' or 'Payee' would violate the _Avoid_ list.
- Sharing the tenant email rule could pull leasing-domain code into the Expenses module the wrong way. It may need to move to the shared kernel, which touches Tenant code that must keep its current behaviour and tests.
- Gitleaks or h1: invented vendor fixtures with realistic emails, phone numbers or business numbers could trip the CI secret and PII scan.
- The command count asserts (57 in two places) and the contract.ts/ERROR_KINDS sync test must be bumped together, or the gate fails.
- Scope creep: the brief lists optional extras (Documents filter-bar drop-downs, Field component extraction). Pulling them in could push the horizon well past Horizon 28's size.
