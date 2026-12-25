# Horizon 34 — Notice period and lease expiration flags (Rentbook)

## 🎯 What are we trying to achieve?

A lease gets an optional **notice period** (a number of days). Rust works out its **Notice Deadline**, the last day either side can say they won't renew, which is the term end minus the notice days. One display-only **Ending soon** flag, also worked out in Rust from today's date, warns 14 days before the Notice Deadline (or 60 days before the end when there is no notice period). It applies to an Active lease, including a holdover, that has no Signed renewal. The flag drives Overview's Ending soon item. The landlord can enter the notice period when drafting or renewing a lease, or set it on any current lease.

## 🧠 Why does this change need to happen?

Today Overview only warns in the last 60 days before a lease ends, and it keeps warning even when a renewal is already signed. Spec v0.3 asks for a warning before the *notice* deadline, because by the end date it is too late to give notice. The app has nowhere to store a notice period yet.

**At a glance**

- Phases: 5 (one more, moving the draft-form date maths into Rust, is deferred to the next horizon — see `next-horizon-brief.md`)
- Complexity: Medium (one migration, one new command, about 70 mechanical test-literal fixes)
- Main risk: an off-by-one at the 14-day or 60-day window edge; the spec's exact dates are pinned in tests
- Target: term end 2027-06-30 with 60 notice days gives Notice Deadline 2027-05-01; not flagged 2027-04-16, flagged 2027-04-17; with no notice period, flagged from 2027-05-01
- Testing focus: day-exact boundaries, Signed versus Draft renewal, the holdover listed once, an upgrade from an old vault, and no date maths in the UI

## Order of work
```
Phase 1 — Add notice period and Notice Deadline to Lease
        ↓  (the store saves the new lease field)
Phase 2 — Add migration 0016 storing lease notice days
        ↓  (the flag reads the Notice Deadline from phase 1)
Phase 3 — Flag leases nearing their Notice Deadline on Overview
        ↓  (the commands reuse the flag rule and the saved column)
Phase 4 — Add notice period to lease commands
        ↓  (the screens call the new command and show its fields)
Phase 5 — Add notice period entry and display to Leases
```
```mermaid
graph TD
  P0["Add notice period and Notice Deadline to Lease (add-notice-period-to-lease)"]
  P1["Add migration 0016 storing lease notice days (store-lease-notice-days)"]
  P2["Flag leases nearing their Notice Deadline on Overview (ending-soon-flag-on-overview)"]
  P3["Add notice period to lease commands (add-notice-period-commands)"]
  P4["Add notice period entry and display to Leases (show-and-set-notice-period-on-lease-screens)"]
  P0 --> P1
  P0 --> P2
  P0 --> P3
  P1 --> P3
  P2 --> P3
  P3 --> P4
```

### Phase 1 — Add notice period and Notice Deadline to Lease

Technical ID: `add-notice-period-to-lease` · Leasing · domain · blast radius medium

**Goal** — A Lease in rentbook-core carries an optional notice period (noticeDays) and works out its Notice Deadline, and the notice period can be set on a Draft, Signed or Active lease without changing anything else. Result: rentbook-core Lease with notice_days, notice_deadline() and set_notice_days(), proven by inv_l19_*/inv_l20_* tests, with the full gate green.

**Why** — Every later phase reads the notice period and the Notice Deadline, so the rule for them has to exist first, in the pure domain crate where the lease rules live. Adding a field to the lease's construction structs breaks about 70 test and command literals, so this phase also fixes all of them to keep the whole gate green.

**Changes**
- Add `notice_days: Option<u16>` to `NewLease`, `LeaseParts` and `Lease` in lease.rs, with a `notice_days()` getter.
- Add `Lease::notice_deadline() -> Option<Date>` that returns term end minus noticeDays days, and None when no notice period is set. Spec example: term end 2027-06-30 with noticeDays 60 gives 2027-05-01.
- Validate in `build()` (draft and draft_renewal both go through it): noticeDays must be at least 1, and the Notice Deadline must fall on or after the term start (so noticeDays ≤ term end − term start in days). Out of range returns a new `LeasingError::NoticePeriodOutOfRange` (a Validation error). `restore` does not re-check it (h11), so stored rows always read back.
- Add `Lease::set_notice_days(Option<u16>) -> Result<(), LeasingError>`. It is allowed only in Draft, Signed or Active (holdover included). It checks the same range, and None clears the notice period. It changes no other field: rent schedule, tenants, term, deposit and renewedFromId stay as they are. In Ended or Cancelled it returns InvalidTransition with the operation 'set the notice period of'.
- Add `notice_days: None` to every existing `NewLease {` literal (about 60, in 22 files) and `LeaseParts {` literal (11, in 6 files) in the core tests, the store tests, src-tauri/src/commands/leases.rs `draft_in`, and src-tauri/tests/commands.rs. In crates/rentbook-store/src/lease_repository.rs `rebuild`, set `notice_days: None` for now (the column arrives in the next phase, and until phase 3 nothing can set a notice period).
- In src-tauri/src/error.rs, add a fixed redacted, id-free message for `NoticePeriodOutOfRange` ('The notice period must be at least 1 day and keep the Notice Deadline inside the lease term.'), and a `transition_refusal` arm for 'set the notice period of'.
- Add core tests `inv_l19_notice_deadline_is_term_end_minus_notice_days` (spec example), `inv_l19_notice_period_out_of_range_is_refused` (0 days and a deadline before the start are refused, the boundary is accepted), `inv_l19_lease_without_notice_period_has_no_notice_deadline`, `inv_l19_restore_does_not_recheck_notice_period`, and `inv_l20_setting_notice_period_changes_nothing_else` (it compares every other getter before and after, and refuses Ended and Cancelled leases).
- Append decision lines to docs/roadmaps/rentbook/decisions.md: INV-L19 (noticeDays is a whole number of days, ≥1, Notice Deadline = term end − noticeDays and on or after the term start; refused as Validation at save, not re-checked on restore) and INV-L20 (setting the notice period on a Draft, Signed or Active lease changes only noticeDays, with no rent-schedule effect).
- Keep the mechanical `notice_days: None` literal additions in their own commit inside this phase (or route them through one small per-crate test helper), so the real domain diff in lease.rs/errors.rs and the inv_l19/inv_l20 tests can be reviewed on its own.

**Files / areas**
- crates/rentbook-core/src/leasing/domain/lease.rs
- crates/rentbook-core/src/leasing/domain/errors.rs
- crates/rentbook-core/tests/leasing_use_cases.rs
- crates/rentbook-core/tests/lease_restore_properties.rs
- crates/rentbook-core/tests/
- crates/rentbook-store/src/lease_repository.rs
- crates/rentbook-store/tests/
- src-tauri/src/commands/leases.rs
- src-tauri/src/error.rs
- src-tauri/tests/commands.rs
- docs/roadmaps/rentbook/decisions.md
- crates/rentbook-core/src/leasing/application/use_cases.rs (its #[cfg(test)] module builds NewLease literals (fn terms, line 213) that need notice_days: None)
- crates/rentbook-core/src/leasing/domain/overlap_policy.rs (its #[cfg(test)] module builds a NewLease literal (line 55) that needs notice_days: None)
- crates/rentbook-core/src/leasing/application/lease_activator.rs (test-module NewLease literal (line 112); not covered by the crates/rentbook-core/tests/ entry)
- crates/rentbook-core/src/leasing/application/lease_terms_query.rs (test-module NewLease literals (lines 163, 434))
- crates/rentbook-core/src/application/contract.rs (builds NewLease literals (lines 222, 866, 1402))
- crates/rentbook-core/src/application/contract_deposits.rs (builds a NewLease literal (line 36))
- crates/rentbook-core/src/documents/application/use_cases.rs (test-module NewLease literals (lines 564, 1049))
- crates/rentbook-core/src/billing/application/rent_poster.rs (test-module NewLease literal (line 121))
- crates/rentbook-core/src/billing/application/lease_account.rs (test-module NewLease literal (line 278))

**How to verify**
- Notice Deadline maths and the noticeDays range: crates/rentbook-core/tests contains inv_l19_notice_deadline_is_term_end_minus_notice_days asserting a lease with term end 2027-06-30 and noticeDays 60 has notice_deadline() == Some(2027-05-01)
- set_notice_days changes noticeDays and nothing else: inv_l20_setting_notice_period_changes_nothing_else compares id, unit_id, tenant_ids, term, rent schedule entries, due_day, deposit, status, end_reason, actual_end and renewed_from_id before and after set_notice_days on a Draft, a Signed and an Active lease, and all are equal
- restore accepts any stored notice period (h11): inv_l19_restore_does_not_recheck_notice_period builds LeaseParts with notice_days Some(0) or a value larger than the term length and Lease::restore returns Ok with notice_days() equal to that value
- Domain change stays pure; the new error is redacted: git diff of crates/rentbook-core/src touches no Cargo.toml and adds no `use` of std::fs, std::time::SystemTime, rusqlite or tauri

**Done when** — rentbook-core Lease with notice_days, notice_deadline() and set_notice_days(), proven by inv_l19_*/inv_l20_* tests, with the full gate green, and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g14: only lease.rs and errors.rs change in core, using `time` arithmetic only; no new dependency, IO or SQL
- g16: notice_deadline is pure date arithmetic on the term and reads no clock
- g17: INV-L19 and INV-L20 each get inv_l19_*/inv_l20_* tests
- g18: the store rebuild gets a constant `None`; no Display-based mapping
- g19: no crate root touched; forbid(unsafe_code) stays
- g22: the literal fixes reuse the existing invented fixture data
- g3: every NewLease/LeaseParts literal is fixed in this same phase, so fmt, clippy and tests stay green
- g8: no command added or renamed; error.rs only gets new arms
- g10: no command parameter, result or field is added
- g11: no UI, CSP or inline style change

**Rollback** — Revert the commit. No schema or published contract changes yet.

<details><summary>Reference — full rubric</summary>

**notice-deadline-arithmetic-and-range** (min 8) — Lease::notice_deadline() returns term end minus noticeDays days (spec example: term end 2027-06-30 with noticeDays 60 gives 2027-05-01) and None without a notice period; draft and draft_renewal refuse noticeDays 0 and any value that puts the Notice Deadline before the term start with LeasingError::NoticePeriodOutOfRange, and accept the exact boundary (deadline == term start). 10 = every boundary pinned by a named test; 8 = spec example plus both refusals tested; below 7 = an off-by-one at either boundary.

Pass:
- crates/rentbook-core/tests contains inv_l19_notice_deadline_is_term_end_minus_notice_days asserting a lease with term end 2027-06-30 and noticeDays 60 has notice_deadline() == Some(2027-05-01)
- inv_l19_notice_period_out_of_range_is_refused drafts with noticeDays 0 and with noticeDays one day more than (term end − term start) and gets Err(NoticePeriodOutOfRange) for both, and drafts with noticeDays exactly (term end − term start) successfully
- The same range check runs for Lease::draft_renewal (a test drafts a renewal with noticeDays 0 and is refused)
- inv_l19_lease_without_notice_period_has_no_notice_deadline asserts notice_deadline() == None when notice_days is None
- cargo test -p rentbook-core --locked inv_l19 runs at least 4 tests and all pass

Failure examples:
- The check is written as notice_deadline > term.start(), so the boundary case (deadline on the term start, which the user confirmed is allowed) is refused
- The range check is put in Lease::draft only, so draft_renewal accepts noticeDays 0
- notice_deadline subtracts with Duration::days(n - 1) or counts inclusively and returns 2027-05-02 for the spec example

**set-notice-days-changes-only-notice** (min 8) — Lease::set_notice_days(Option<u16>) is allowed on Draft, Signed and Active (holdover included), applies the same range check, clears with None, leaves every other field equal, and refuses an Ended lease (cancelled or ended) with InvalidTransition carrying the operation 'set the notice period of'. 10 = holdover and both Ended kinds tested; 8 = Draft/Signed/Active plus one Ended case; below 7 = any other field can change or the refusal uses a different operation string.

Pass:
- inv_l20_setting_notice_period_changes_nothing_else compares id, unit_id, tenant_ids, term, rent schedule entries, due_day, deposit, status, end_reason, actual_end and renewed_from_id before and after set_notice_days on a Draft, a Signed and an Active lease, and all are equal
- A test calls set_notice_days on an Active lease whose term end is before today (a holdover) and it succeeds
- A test calls set_notice_days on an ended lease and on a cancelled lease and both return LeasingError::InvalidTransition with operation "set the notice period of"
- set_notice_days(Some(0)) returns NoticePeriodOutOfRange and leaves the previous notice_days unchanged
- set_notice_days(None) on a lease with noticeDays 60 leaves notice_days() == None and notice_deadline() == None

Failure examples:
- set_notice_days assigns self.notice_days before validating, so a refused value still overwrites the old one
- Allowed statuses are checked with self.require(LeaseStatus::Active, …), so Draft and Signed leases are refused
- The InvalidTransition operation string is 'set notice period' and src-tauri/src/error.rs falls through to the generic 'the lease is not in a state that allows this' message

**restore-does-not-recheck-notice** (min 7) — Lease::restore takes LeaseParts.notice_days as stored and does not apply the noticeDays range check, so a stored lease always reads back. 10 = test restores both 0 and an over-long value; 8 = one out-of-range value restored; below 7 = restore calls the build-time check.

Pass:
- inv_l19_restore_does_not_recheck_notice_period builds LeaseParts with notice_days Some(0) or a value larger than the term length and Lease::restore returns Ok with notice_days() equal to that value
- Lease::restore in crates/rentbook-core/src/leasing/domain/lease.rs does not call the function that returns NoticePeriodOutOfRange

Failure examples:
- The range check is put in check_terms(), which restore also calls, so an old stored row with an odd value fails to load
- The test restores only a valid noticeDays (e.g. 60), so it would pass even if restore re-checked

**domain-layer-purity-and-redacted-error** (min 8) — The domain change lives in lease.rs and errors.rs using only `time`, reads no clock, and the new error reaches the webview only as a fixed, id-free Validation message. 10 = error.rs test pins the exact message and kind; 8 = arm added with a fixed message; below 7 = the message is built with format!/Display of the error.

Pass:
- git diff of crates/rentbook-core/src touches no Cargo.toml and adds no `use` of std::fs, std::time::SystemTime, rusqlite or tauri
- notice_deadline() takes no Date/Clock parameter for today and has no OffsetDateTime::now call
- src-tauri/src/error.rs maps LeasingError::NoticePeriodOutOfRange to ErrorKind::Validation with a string literal that contains no lease id or number from the error
- src-tauri/src/error.rs transition_refusal has an explicit arm for "set the notice period of" next to "change the rent of"
- Every NewLease { … } and LeaseParts { … } literal in the workspace, including the #[cfg(test)] modules under crates/rentbook-core/src, compiles: cargo clippy --workspace --all-targets --locked -- -D warnings passes

Failure examples:
- The message is produced with error.to_string(), leaking the noticeDays value and the term dates
- The NewLease literals in crates/rentbook-core/tests are fixed but the ones inside src/leasing/application/use_cases.rs and src/billing/application/rent_poster.rs test modules are missed, so --all-targets fails

Healer hint: If clippy --all-targets fails, the missed NewLease literals are in the #[cfg(test)] modules and contract helpers under crates/rentbook-core/src (use_cases.rs, overlap_policy.rs, lease_activator.rs, lease_terms_query.rs, contract.rs, contract_deposits.rs, documents use_cases.rs, rent_poster.rs, lease_account.rs) — add notice_days: None there.

</details>

### Phase 2 — Add migration 0016 storing lease notice days

Technical ID: `store-lease-notice-days` · Leasing · infrastructure · blast radius small

**Goal** — The SQLite store saves and reads a lease's notice period through a new nullable column added by migration 0016, and an upgraded older vault reads its leases back with no notice period. Result: Migration 0016 with lease_repository mapping notice_days, proven by notice_days_migration.rs and the round-trip test.

**Why** — The notice period must survive a restart. The repo's rule is to add each schema change as a new migration file, with an upgrade test from an older vault, and never edit an old one.

**Changes**
- Create 0016_lease_notice_days.sql: `ALTER TABLE leasing_lease ADD COLUMN notice_days INTEGER NULL;`. Leave 0001-0015 untouched.
- In migrations/mod.rs, add `Migration::new(16, …)` and change the array type from `[Migration; 14]` to `[Migration; 15]`.
- In lease_repository.rs, add `notice_days` to SELECT_LEASE, to `LeaseRow::read` (column index 11) and to the INSERT … ON CONFLICT DO UPDATE in `write()`, and pass it into `LeaseParts` in `rebuild`, replacing phase 0's `None`.
- In mapping/mod.rs, add `notice_days_from_sql(Option<i64>) -> Result<Option<u16>, MappingError>`, modelled on `due_day_from_sql`, with its own MappingError for a value outside u16. Do not range-check it against the term (restore does not re-check).
- Add 16 to the pinned version lists in tests/ledger_repository.rs:186, lease_repository.rs:484 and expense_migration.rs:113, and set LATEST_VERSION = 16 in deposit_migration.rs:22 and vendor_migration.rs:19.
- Add tests/notice_days_migration.rs, modelled on category_migration.rs: build a schema-15 vault with `migrations()[..14]`, insert leases with raw SQL, upgrade, then assert that the column is NULL and that each lease reads back with `notice_days() == None` and `notice_deadline() == None`.
- In tests/lease_repository.rs, add a round-trip test (save a lease with noticeDays 60 and read back 60 and the Notice Deadline 2027-05-01) and `inv_l20_saving_a_notice_period_keeps_tenants_schedule_and_renewal_link`: set_notice_days then save, and tenants, rent-schedule rows and renewed_from_id read back unchanged.
- Pass `notice_days (Lease → leasing_lease.notice_days → Lease)` through `crates/rentbook-store/src/lease_repository.rs`, `crates/rentbook-store/src/mapping/mod.rs`, `crates/rentbook-store/src/migrations/0016_lease_notice_days.sql`, which drop it today.

**Files / areas**
- crates/rentbook-store/src/migrations/0016_lease_notice_days.sql
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/src/lease_repository.rs
- crates/rentbook-store/src/mapping/mod.rs
- crates/rentbook-store/tests/lease_repository.rs
- crates/rentbook-store/tests/ledger_repository.rs
- crates/rentbook-store/tests/expense_migration.rs
- crates/rentbook-store/tests/deposit_migration.rs
- crates/rentbook-store/tests/vendor_migration.rs
- crates/rentbook-store/tests/notice_days_migration.rs

**How to verify**
- Migration 0016 is a new, additive file and every pin moves: git diff --stat shows no change under crates/rentbook-store/src/migrations/ except mod.rs and the new 0016_lease_notice_days.sql
- A schema-15 vault upgrades and its leases have no notice period: crates/rentbook-store/tests/notice_days_migration.rs exists and calls migrations()[..14] (or a named constant equal to 14) to make the old vault
- notice_days is written, read and mapped without Display: A test in crates/rentbook-store/tests/lease_repository.rs saves a lease with noticeDays 60 and reads back notice_days() == Some(60) and notice_deadline() == Some(2027-05-01) for term end 2027-06-30
- Infrastructure layer only: git diff --name-only for this phase lists files only under crates/rentbook-store/

**Done when** — Migration 0016 with lease_repository mapping notice_days, proven by notice_days_migration.rs and the round-trip test, and every check under *How to verify* passes its bar.

**Depends on** — Add notice period and Notice Deadline to Lease

**Guards**
- g15: new file 0016, array bumped to 15, older migrations untouched, upgrade test from a schema-15 vault, all five pinned version lists updated
- g18: notice_days is mapped by an explicit integer conversion with its own MappingError, never Display; SQL stays inside rentbook-store
- g17: the store-level inv_l20_ test is added
- g22: raw-SQL fixtures use invented names only
- g1: the tests use temp vaults only, never the app's Application Support folder
- g16: the store reads no clock
- g19: no crate root touched

**Rollback** — The landlord copies the vault folder before the first unlock with 0016 (the user's hand check). In code, revert the commit. A vault already at schema 16 keeps the harmless nullable column, and import refuses only newer schemas.

<details><summary>Reference — full rubric</summary>

**migration-0016-additive-and-pinned** (min 8) — 0016_lease_notice_days.sql only adds a nullable notice_days INTEGER column to leasing_lease, MIGRATIONS grows from 14 to 15 entries ending with Migration::new(16, …), no file 0002–0015 changes, and every pinned version list or LATEST_VERSION constant names 16. 10 = all five pins updated and the full store suite passes; 8 = same with one pin found only by a failing test; below 7 = an older migration edited.

Pass:
- git diff --stat shows no change under crates/rentbook-store/src/migrations/ except mod.rs and the new 0016_lease_notice_days.sql
- crates/rentbook-store/src/migrations/mod.rs declares `static MIGRATIONS: [Migration; 15]` and its last entry is Migration::new(16, include_str!("0016_lease_notice_days.sql"))
- The version lists in crates/rentbook-store/tests/ledger_repository.rs, lease_repository.rs and expense_migration.rs end in `15, 16]`, and LATEST_VERSION is 16 in deposit_migration.rs and vendor_migration.rs
- The SQL file contains no NOT NULL and no DEFAULT other than NULL for notice_days
- cargo test -p rentbook-store --locked passes

Failure examples:
- The column is added as `notice_days INTEGER NOT NULL DEFAULT 0`, so every old lease reads back with a notice period of 0 days
- MIGRATIONS is bumped but deposit_migration.rs still pins LATEST_VERSION 15 and fails

**upgrade-from-schema-15-vault** (min 8) — crates/rentbook-store/tests/notice_days_migration.rs builds a vault with migrations()[..14], inserts leases with raw SQL, upgrades to 16, and shows the column is NULL and each lease reads back with notice_days() == None and notice_deadline() == None. 10 = covers an Active and an Ended lease plus a renewal row; 8 = one lease; below 7 = the test starts from a fresh schema-16 vault.

Pass:
- crates/rentbook-store/tests/notice_days_migration.rs exists and calls migrations()[..14] (or a named constant equal to 14) to make the old vault
- After upgrade, a raw `SELECT notice_days FROM leasing_lease` returns NULL for every inserted row
- The test loads the leases through the LeaseRepository and asserts notice_days() == None and notice_deadline() == None
- The fixture tenants use invented names and emails on example.test or example.invalid
- cargo test -p rentbook-store --locked --test notice_days_migration passes

Failure examples:
- The test opens a vault with migrations() (all 15) and inserts rows, so it never exercises the upgrade path
- It asserts only the column exists, not that leases load through the repository

**repository-round-trip-and-mapping** (min 8) — lease_repository.rs reads notice_days in SELECT_LEASE and LeaseRow::read (index 11), writes it in the INSERT and in ON CONFLICT DO UPDATE, and maps it with an explicit integer conversion that returns its own MappingError for values outside u16. 10 = round-trip, update-on-conflict and bad-value mapping all tested; 8 = round-trip and update tested; below 7 = the update path drops the value.

Pass:
- A test in crates/rentbook-store/tests/lease_repository.rs saves a lease with noticeDays 60 and reads back notice_days() == Some(60) and notice_deadline() == Some(2027-05-01) for term end 2027-06-30
- A test saves a lease, calls set_notice_days(Some(30)), saves again and reads back 30 (proves the ON CONFLICT DO UPDATE SET list includes notice_days)
- inv_l20_saving_a_notice_period_keeps_tenants_schedule_and_renewal_link reads back tenants, rent-schedule rows and renewed_from_id unchanged after setting and saving a notice period
- crates/rentbook-store/src/mapping/mod.rs has notice_days_from_sql using u16::try_from with a MappingError, and no `.to_string()`/format! for this column
- The phase-0 constant `notice_days: None` in rebuild() is gone

Failure examples:
- notice_days is added to the INSERT column list but not to `ON CONFLICT (id) DO UPDATE SET`, so set_notice_period on an existing lease silently keeps the old value
- SELECT_LEASE gains the column at a position other than 11 and LeaseRow::read reads renewed_from_id from the wrong index
- notice_days is read as `Option<u16>` directly from rusqlite, so a stored -1 panics or errors with an unmapped rusqlite error instead of a MappingError

**sql-stays-in-store-layer** (min 7) — The phase changes only crates/rentbook-store (plus nothing in core or src-tauri) and does not range-check noticeDays against the term (restore does not re-check). 10 = no file outside rentbook-store changed; 8 = only test fixtures elsewhere; below 7 = SQL or column names appear outside the store crate.

Pass:
- git diff --name-only for this phase lists files only under crates/rentbook-store/
- notice_days_from_sql does not compare against the term length or call any Lease range check

Failure examples:
- The mapping refuses noticeDays greater than the term length, so a lease saved before a rule change can no longer be read

Healer hint: If set_notice_period later appears not to save, the column is missing from the ON CONFLICT DO UPDATE SET list in lease_repository.rs write(); add it and the save-twice test.

</details>

### Phase 3 — Flag leases nearing their Notice Deadline on Overview

Technical ID: `ending-soon-flag-on-overview` · Leasing · cross-cutting · blast radius medium

**Goal** — One display-only Ending soon flag, computed in rentbook-core from today: an Active lease (holdover included) with no Signed renewal is flagged from 14 days before its Notice Deadline, or from 60 days before term end when it has no notice period. The flag drives Overview's Ending soon attention item and its title. Result: Overview's Ending soon attention item driven by leasing::domain::ending_soon, proven by the rewritten inv_l12_* tests.

**Why** — The spec asks for one expiration flag that warns before the notice deadline, not only before the end. Today's Overview rule (0 to 60 days before term end, with Signed renewals not excluded) is replaced by it. This is one small slice from the rule to the Overview text, and nothing else in the horizon consumes its Overview parts.

**Changes**
- Create leasing/domain/ending_soon.rs with fixed constants NOTICE_WARNING_DAYS = 14 and END_WARNING_DAYS = 60, `has_signed_renewal(lease, leases) -> bool` (a lease whose status is Signed and whose renewed_from_id is this lease; Draft renewals do not count), and `ending_soon(lease, leases, today) -> Option<EndingSoon>`. It returns Some only for an Active lease with no Signed renewal, on or after the window start: Notice Deadline − 14 days when noticeDays is set, else term end − 60 days. It stays on every day after the window start (a passed deadline or a holdover keeps it). `EndingSoon` holds `days_to_term_end: i64` and `notice_deadline: Option<Date>` with `days_to_notice_deadline: Option<i64>` (negative once the deadline has passed). It takes `&Lease` and the date and returns data only.
- In application/overview.rs, remove ENDING_SOON_DAYS and the inline 0..=60 check, and build `AttentionItem::EndingSoon` from `ending_soon()` for non-holdover Active leases only. A holdover keeps only its Holdover item and is never listed twice. Keep the `days_left` field (days to term end, ≥ 0 because holdovers are excluded), and add `notice_deadline: Option<Date>` and `days_to_notice_deadline: Option<i64>`. Keep the INV-L13 order (holdover, then review, then ending soonest by days_left, then draft).
- Redefine INV-L12 (keep the id) as the new flag rule. Rewrite the inv_l12_* tests in tests/overview.rs to pin the spec criterion: term end 2027-06-30 with noticeDays 60 is not flagged on 2027-04-16 and is flagged on 2027-04-17; without noticeDays it is not flagged on 2027-04-30 and is flagged on 2027-05-01. Add inv_l12_signed_renewal_clears_the_flag, inv_l12_draft_renewal_does_not_clear_the_flag, inv_l12_passed_notice_deadline_stays_flagged, and keep inv_l12_holdover_is_listed_once_and_never_as_ending_soon and inv_l12_signed_lease_is_not_ending_soon. Add inv_l12_flag_changes_no_lease, which asserts every lease's status and fields are unchanged after building the summary (ADR 0002). Update inv_l13 fixtures as needed.
- In src-tauri/src/commands/overview.rs, keep kind 'endingSoon' and `daysLeft`, and add `noticeDeadline: Option<String>` (ISO date) and `daysToNoticeDeadline: Option<i64>`. Update the pinned JSON in src-tauri/tests/commands.rs (around lines 1676, 1753, 1771). Keep the h33 Open target {page:'Leases', leaseId}.
- Mirror the two fields on the endingSoon AttentionItemDto in ui/src/ipc/contract.ts.
- In OverviewScreen.tsx, replace endingTitle with this text, built from the Rust numbers only: with a Notice Deadline ahead, 'Notice Deadline in N days' (or 'Notice Deadline today' at 0); once it has passed, 'Notice Deadline passed — ends in N days' (or '— ends today'), N being daysLeft; with no notice period, 'Ends in N days' or 'Ends today'. Update OverviewScreen.test.tsx (around lines 24 and 106) and the App.test.tsx fixture (line 28) for the new fields and titles.
- Add a GLOSSARY.md entry **Ending soon**: an Active lease, holdover included, with no Signed renewal, from 14 days before its Notice Deadline, or from 60 days before term end without a notice period; display only, it never ends a lease. _Avoid_: Expired lease, expiring (in UI text).
- Append to decisions.md one line that supersedes h12's 'ending soon = 0..=60 days' and the h32 wording with the new rule (INV-L12 redefined, Signed renewal excluded, holdover listed once), and one line that records that the spec's 'configurable' 14- and 60-day windows are deliberately kept fixed in Rust, with no Settings change (user decision of 2026-12-25).
- In the decisions.md line and the GLOSSARY Ending soon entry, record that a holdover is marked Ending soon on the Leases list but listed only as Holdover on Overview (never twice there) — a deliberate difference, user-confirmed 2026-12-25.
- Pass `noticeDeadline / daysToNoticeDeadline on the Overview endingSoon item` through `crates/rentbook-core/src/leasing/domain/ending_soon.rs`, `crates/rentbook-core/src/application/overview.rs`, `src-tauri/src/commands/overview.rs`, `ui/src/ipc/contract.ts`, `ui/src/screens/OverviewScreen.tsx`, `ui/src/App.test.tsx`, which drop it today.

**Files / areas**
- crates/rentbook-core/src/leasing/domain/ending_soon.rs
- crates/rentbook-core/src/leasing/domain/mod.rs
- crates/rentbook-core/src/application/overview.rs
- crates/rentbook-core/tests/overview.rs
- src-tauri/src/commands/overview.rs
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/OverviewScreen.tsx
- ui/src/screens/OverviewScreen.test.tsx
- GLOSSARY.md
- docs/roadmaps/rentbook/decisions.md
- ui/src/App.test.tsx (its overview fixture (line 28) builds an endingSoon AttentionItemDto; the phase's changes already name it for the new fields/titles)

**How to verify**
- Spec acceptance criterion pinned to the day: crates/rentbook-core/tests/overview.rs has inv_l12_* tests that call the summary with today = 2027-04-16 and 2027-04-17 for the noticeDays-60 lease and assert no EndingSoon item and one EndingSoon item respectively
- Signed renewal clears; Draft does not; stays on after deadline; holdover listed once: inv_l12_signed_renewal_clears_the_flag and inv_l12_draft_renewal_does_not_clear_the_flag exist and pass
- Rule is pure domain and changes no lease (ADR 0002): crates/rentbook-core/src/leasing/domain/ending_soon.rs has no `&mut`, no repository/port trait, and no OffsetDateTime::now or clock read; today is a `Date` parameter
- DTO carries Rust numbers; UI only picks the confirmed title: src-tauri/tests/commands.rs pinned overview JSON for an endingSoon item includes noticeDeadline and daysToNoticeDeadline for a lease with a notice period and omits both (skip_serializing_if) for one without

**Done when** — Overview's Ending soon attention item driven by leasing::domain::ending_soon, proven by the rewritten inv_l12_* tests, and every check under *How to verify* passes its bar.

**Depends on** — Add notice period and Notice Deadline to Lease

**Guards**
- g7: ending_soon returns data only, and inv_l12_flag_changes_no_lease proves no lease is changed
- g16: today comes in as a parameter from Session::with_store (LocalDateClock); the core reads no clock
- g17: INV-L12 is redefined and its inv_l12_* tests are rewritten; INV-L13 tests are kept
- g6: the UI only picks a title from Rust-supplied day counts and computes no dates
- g9: the contract.ts endingSoon DTO is updated with the Rust DTO
- g8: no command added; the overview command shape only gains fields
- g10: the new field names (noticeDeadline, daysToNoticeDeadline) contain no path/dir/folder
- g21: uses 'Notice Deadline' and the new 'Ending soon' glossary entry; never 'Expiry' or 'Expired lease'
- g24: read docs/design-guide.md before editing OverviewScreen; the existing warn tone and classes are reused; no inline style
- g14: the new core file uses only `time`
- g11: no CSP change and no inline style
- g19: no crate root touched
- g18: no SQL; Overview reads leases already loaded through LeaseRepository; Leasing-only rule

**Rollback** — Revert the commit to restore the 0..=60-day rule and the old titles. The DTO change is additive and nothing outside the app consumes it.

<details><summary>Reference — full rubric</summary>

**spec-criterion-boundaries** (min 8) — Derived verbatim from the caller's acceptance criterion: a lease with term end 2027-06-30 and noticeDays 60 has Notice Deadline 2027-05-01, is not flagged on 2027-04-16 and is flagged on 2027-04-17; the same lease without noticeDays is not flagged on 2027-04-30 and is flagged on 2027-05-01. 10 = all four dates asserted both on ending_soon() and on the Overview summary; 8 = all four on one of them; below 8 = any one date missing or off by one.

Pass:
- crates/rentbook-core/tests/overview.rs has inv_l12_* tests that call the summary with today = 2027-04-16 and 2027-04-17 for the noticeDays-60 lease and assert no EndingSoon item and one EndingSoon item respectively
- The same file asserts no EndingSoon on 2027-04-30 and one on 2027-05-01 for the lease without noticeDays
- ending_soon.rs defines NOTICE_WARNING_DAYS = 14 and END_WARNING_DAYS = 60 as consts, and a lease is flagged when today >= window_start, where window_start = notice_deadline − 14 days (or term_end − 60 days without a notice period)
- The old ENDING_SOON_DAYS constant and the inline 0..=ENDING_SOON_DAYS check are removed from crates/rentbook-core/src/application/overview.rs
- cargo test -p rentbook-core --locked inv_l12 passes

Failure examples:
- Window computed as days_to_deadline < 14, so 2027-04-17 (exactly 14 days before) is not flagged
- Only the noticeDays case is tested; the no-noticeDays path still uses the old 0..=60 inline check and happens to pass on 2027-05-01

**renewal-and-holdover-semantics** (min 8) — Only a Signed lease whose renewed_from_id is the Active lease clears the flag; a Draft renewal does not; the flag stays on after the Notice Deadline passes until the term end; a holdover appears on Overview only as Holdover; a Signed or Draft lease is never flagged. 10 = each case its own inv_l12_ test; 8 = all cases asserted; below 7 = a Draft renewal clears the flag.

Pass:
- inv_l12_signed_renewal_clears_the_flag and inv_l12_draft_renewal_does_not_clear_the_flag exist and pass
- inv_l12_passed_notice_deadline_stays_flagged checks a day after the Notice Deadline and before term end: EndingSoon is present with days_to_notice_deadline < 0
- inv_l12_holdover_is_listed_once_and_never_as_ending_soon asserts exactly one attention item for a holdover lease and it is Holdover
- A Signed lease whose term ends within the window gives no EndingSoon item
- The INV-L13 order test still passes: holdover, review, ending soon sorted by days_left, draft

Failure examples:
- has_signed_renewal is written like src-tauri's predecessors_with_pending_renewal, matching Draft | Signed, so a Draft renewal wrongly clears the flag
- ending_soon() returns None once days_to_notice_deadline is negative, so the warning vanishes right after the deadline

**display-only-and-layer** (min 8) — ending_soon.rs lives in leasing::domain, takes &Lease, the lease set and today as a parameter, returns data only, and building the Overview summary leaves every lease unchanged. 10 = inv_l12_flag_changes_no_lease compares full Lease values before/after and ending_soon takes only shared references; 8 = status compared; below 7 = the rule reads a clock or takes &mut.

Pass:
- crates/rentbook-core/src/leasing/domain/ending_soon.rs has no `&mut`, no repository/port trait, and no OffsetDateTime::now or clock read; today is a `Date` parameter
- inv_l12_flag_changes_no_lease clones the leases before building the summary and asserts the leases afterwards are == (all fields, not only status)
- ending_soon.rs imports only from crate:: and time
- src-tauri/src/commands/overview.rs still gets today from session.with_store

Failure examples:
- The test compares only status(), so a rule that rewrote notice_days or actual_end would pass
- ending_soon is placed in application/overview.rs, so the Leases list in the next phase cannot reuse it without depending on the Overview module

**overview-dto-and-titles** (min 8) — The endingSoon AttentionItemDto keeps kind 'endingSoon' and daysLeft, adds noticeDeadline (ISO) and daysToNoticeDeadline, and OverviewScreen picks exactly the user-confirmed titles from those numbers without date maths. 10 = all six title variants tested; 8 = the four main variants; below 7 = UI parses noticeDeadline to compute days.

Pass:
- src-tauri/tests/commands.rs pinned overview JSON for an endingSoon item includes noticeDeadline and daysToNoticeDeadline for a lease with a notice period and omits both (skip_serializing_if) for one without
- ui/src/ipc/contract.ts endingSoon variant declares noticeDeadline?: string and daysToNoticeDeadline?: number (optional, matching the omitted JSON keys)
- ui/src/screens/OverviewScreen.test.tsx asserts the titles 'Notice Deadline in 5 days', 'Notice Deadline today', 'Notice Deadline passed — ends in 20 days', 'Ends in 9 days' and 'Ends today' from DTO fixtures
- OverviewScreen.tsx contains no `new Date`, Date.parse or subtraction on date strings
- The Open target for the item is still {page:'Leases', leaseId} (h33)
- ui/src/App.test.tsx fixture still typechecks: npm --prefix ui run typecheck passes

Failure examples:
- contract.ts types noticeDeadline as `string | null` while Rust omits the key, so the UI test fixtures and real data disagree and a `=== null` branch never runs
- The 'passed' title uses daysToNoticeDeadline (negative) instead of daysLeft, rendering 'ends in -3 days'
- Title says 'Expiry in N days', a GLOSSARY _Avoid_ word

Healer hint: If the boundary tests fail by one day, the window comparison is strict or counts from the wrong date — compare today >= notice_deadline − 14 days (or term end − 60) using time::Duration::days, and keep Draft renewals out of has_signed_renewal.

</details>

### Phase 4 — Add notice period to lease commands

Technical ID: `add-notice-period-commands` · Leasing · cross-cutting · blast radius medium

**Goal** — draft_lease and draft_renewal accept an optional noticeDays, a new set_notice_period command sets or clears it on a Draft, Signed or Active lease, and list_leases rows return noticeDays, the Notice Deadline and the Ending soon flag, all computed in Rust. Result: set_notice_period command (command 73) with LeaseRowDto carrying noticeDays, noticeDeadline and endingSoon, proven by src-tauri/tests/commands.rs.

**Why** — The screens can only enter and show the notice period through Tauri commands, and the UI must never compute dates itself. This is one small slice: a set_notice_period use case and the command code around it.

**Changes**
- Add `use_cases::set_notice_period(leases, lease_id, notice_days: Option<u16>) -> Result<Vec<LeasingEvent>, AppError>`. It loads the lease, calls `set_notice_days`, saves, and returns no events. Add core tests for a Draft, a Signed and an Active lease, and for refusing an Ended one.
- In commands/leases.rs, add `#[serde(default)] notice_days: Option<u16>` (camelCase noticeDays) to LeaseTerms, and pass it into NewLease in `draft_in`, replacing phase 0's `None`.
- Add `pub async fn set_notice_period(lease_id: u64, notice_days: Option<u16>)` using spawn_blocking, with `set_notice_period_in` modelled on `change_rent_in`. Register it in build.rs COMMANDS, in lib.rs generate_handler! (next to change_rent) and in capabilities/default.json, and raise the pinned count in src-tauri/tests/commands.rs (lines 671 and 712) from 72 to 73.
- Add to LeaseRowDto: `noticeDays: Option<u16>`, `noticeDeadline: Option<String>` (ISO) and `endingSoon: bool`. In `list_leases_in`, compute endingSoon with leasing::domain::ending_soon over the loaded leases and today; it is true for holdovers too, so the Leases list and detail show it. The renew form prefills from the predecessor row's own noticeDays, so no extra suggestion field is added.
- Add command tests in src-tauri/tests/commands.rs: draft with noticeDays 60 lists noticeDeadline 2027-05-01; set_notice_period(None) clears it; an out-of-range value returns the redacted Validation message with no ids; set_notice_period on an Ended lease is refused; an Active lease 10 days before its deadline lists endingSoon true, and false once a Signed renewal exists.
- In ui/src/ipc/contract.ts, add noticeDays to LeaseTerms, the three new LeaseRowDto fields, and set_notice_period to the command type map and the argument-name map (leaseId, noticeDays). Update leaseFixture.ts with the new required fields.
- Pass `noticeDays in (UI LeaseTerms → Rust LeaseTerms → NewLease)` through `ui/src/ipc/contract.ts`, `src-tauri/src/commands/leases.rs`, which drop it today.
- Pass `noticeDays / noticeDeadline / endingSoon out (Lease → LeaseRowDto → UI)` through `src-tauri/src/commands/leases.rs`, `ui/src/ipc/contract.ts`, `ui/src/screens/leaseFixture.ts`, `ui/src/screens/leaseDisplay.test.ts`, which drop it today.
- Keep the mechanical `notice_days: None` additions to LeaseTerms literals in the nine src-tauri/tests files in their own commit (or behind one small test helper), so the command and DTO diff can be reviewed alone.

**Files / areas**
- crates/rentbook-core/src/leasing/application/use_cases.rs
- crates/rentbook-core/tests/leasing_use_cases.rs
- src-tauri/src/commands/leases.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/leaseFixture.ts
- src-tauri/tests/lease_lifecycle_commands.rs (builds LeaseTerms struct literals (lines 68, 111); a new Rust field breaks them)
- src-tauri/tests/leasing_refusals.rs (builds many LeaseTerms literals (lines 86-430))
- src-tauri/tests/rent_posting_commands.rs (builds a LeaseTerms literal (line 76))
- src-tauri/tests/tracking_start_commands.rs (builds a LeaseTerms literal (line 119))
- src-tauri/tests/arrears_commands.rs (builds a LeaseTerms literal (line 105))
- src-tauri/tests/deposit_commands.rs (builds a LeaseTerms literal (line 79))
- src-tauri/tests/documents_commands.rs (builds LeaseTerms literals (lines 127, 1046))
- src-tauri/tests/payment_commands.rs (builds a LeaseTerms literal (line 117))
- src-tauri/tests/write_off_commands.rs (builds a LeaseTerms literal (line 77))
- src-tauri/permissions/autogenerated/set_notice_period.toml (the build generates one committed permission file per command (72 are tracked); the new one must be committed)
- crates/rentbook-core/src/leasing/application/mod.rs (re-exports each use case by name (change_rent etc.); set_notice_period must be added for src-tauri to call it)
- ui/src/screens/leaseDisplay.test.ts (has its own full LeaseRowDto builder (lines 30-42); new required fields break typecheck)

**How to verify**
- set_notice_period is wired everywhere the guards check: src-tauri/tests/commands.rs asserts declared.len() and functions.len() equal 73
- LeaseRowDto.endingSoon comes from the domain rule over all leases: A test in src-tauri/tests/commands.rs drafts a lease with noticeDays 60 and term end 2027-06-30 and list_leases returns noticeDeadline "2027-05-01"
- noticeDays enters through draft, renewal and set_notice_period with redacted refusals: A command test calls draft_renewal_in with noticeDays 30 and the new renewal row lists noticeDays 30
- Commands carry domain values; no rule in the interface layer: The diff of src-tauri/src/commands/leases.rs adds no time::Duration and no `-` between dates

**Done when** — set_notice_period command (command 73) with LeaseRowDto carrying noticeDays, noticeDeadline and endingSoon, proven by src-tauri/tests/commands.rs, and every check under *How to verify* passes its bar.

**Depends on** — Add notice period and Notice Deadline to Lease, Add migration 0016 storing lease notice days, Flag leases nearing their Notice Deadline on Overview

**Guards**
- g8: set_notice_period is a pub async fn using spawn_blocking, listed in build.rs COMMANDS, generate_handler! and capabilities; the pinned count is raised to 73 in both places
- g9: contract.ts mirrors the LeaseTerms, LeaseRowDto and command maps
- g10: the new names leaseId, noticeDays, noticeDeadline and endingSoon contain no path, dir or folder, and none uses a path type
- g16: today comes from Session::with_store (LocalDateClock) only
- g7: set_notice_period changes only noticeDays; the flag is computed for display
- g18: the use case reaches the store only through LeaseRepository; no SQL in commands
- g20: setting the notice period is non-destructive, so no confirmation decision is needed
- g22: command tests use invented tenants on example.test
- g11: no CSP change
- g14: the core use case uses only `time` and existing ports
- g17: the use case is covered by the inv_l20_ tests from phase 0 plus its own tests
- g19: no crate root touched
- g6: fixtures default noticeDays/noticeDeadline/endingSoon; no date maths
- g24: fixture-only changes under ui/src/screens; no screen styling touched

**Rollback** — Revert the commit. The command count drops back to 72 and the DTO fields go away. Notice days already saved stay in the nullable column and do no harm.

<details><summary>Reference — full rubric</summary>

**command-wiring-complete** (min 8) — set_notice_period is a pub async fn using spawn_blocking, listed in build.rs COMMANDS, lib.rs generate_handler!, capabilities/default.json and its autogenerated permission file, mirrored in contract.ts command and argument-name maps, and the pinned count moves from 72 to 73 in both asserts. 10 = all of that plus a contract argument-name test; 8 = all wiring; below 7 = the UI cannot call it.

Pass:
- src-tauri/tests/commands.rs asserts declared.len() and functions.len() equal 73
- src-tauri/capabilities/default.json lists "allow-set-notice-period" and src-tauri/permissions/autogenerated/set_notice_period.toml exists and is committed
- ui/src/ipc/contract.ts maps set_notice_period to args { leaseId: number; noticeDays: number | null } and the argument-name map lists ["leaseId", "noticeDays"]
- crates/rentbook-core/src/leasing/application/mod.rs re-exports set_notice_period beside change_rent
- cargo test -p rentbook-app --locked --test commands --test no_path_commands passes

Failure examples:
- The command is added to build.rs and lib.rs but not to capabilities/default.json, so tests pass on count yet the webview call is denied at run time
- The generated permissions TOML is left uncommitted

**lease-row-flag-matches-domain-rule** (min 8) — list_leases_in computes endingSoon by calling leasing::domain::ending_soon with the full loaded lease set and the session's today, so a holdover is true on the Leases list, a Signed renewal makes it false, and a Draft renewal leaves it true; noticeDays and noticeDeadline come from the Lease. 10 = command tests cover holdover, Signed and Draft renewal; 8 = 10-days-before-deadline true and Signed renewal false; below 7 = endingSoon derived from hasPendingRenewal.

Pass:
- A test in src-tauri/tests/commands.rs drafts a lease with noticeDays 60 and term end 2027-06-30 and list_leases returns noticeDeadline "2027-05-01"
- A test shows endingSoon true for an Active lease 10 days before its Notice Deadline, false after a Signed renewal of it exists, and still true while its renewal is only a Draft
- A holdover row has isHoldover true and endingSoon true
- commands/leases.rs calls the domain ending_soon function; it does not re-implement the 14/60 windows
- today in list_leases_in still comes from session.with_store

Failure examples:
- endingSoon is computed as `!has_pending_renewal && …`, reusing predecessors_with_pending_renewal which counts Draft | Signed, so a Draft renewal clears the flag on the Leases list while Overview still shows it
- lease_row is given only the single lease, so it cannot see renewals and endingSoon ignores the Signed renewal

**notice-input-and-refusals** (min 8) — LeaseTerms gains #[serde(default)] notice_days, passed into NewLease for draft_lease and draft_renewal; set_notice_period(None) clears; out-of-range values and Ended leases return the fixed id-free messages. Every existing LeaseTerms literal in src-tauri tests compiles. 10 = also a test that a value too large for the parameter type gives a clean refusal; 8 = None clears, range and Ended refusals tested; below 7 = an error message carries ids or numbers.

Pass:
- A command test calls draft_renewal_in with noticeDays 30 and the new renewal row lists noticeDays 30
- A command test calls set_notice_period_in(id, None) and the row lists noticeDays null and noticeDeadline null
- A command test sends noticeDays 0 and gets ErrorKind::Validation with the exact fixed message, and the message contains no digits from the lease id
- A command test calls set_notice_period_in on an ended lease and gets ErrorKind::InvalidTransition
- A core test in crates/rentbook-core/tests/leasing_use_cases.rs calls use_cases::set_notice_period on Draft, Signed and Active leases and on an Ended one
- ui/src/ipc/contract.ts LeaseTerms declares noticeDays?: number (optional), so existing callers in DraftLeaseForm.tsx and RenewForm.tsx still typecheck

Failure examples:
- notice_days is added to LeaseTerms without #[serde(default)], so the current UI's draft_lease call (which sends no noticeDays) fails to deserialize
- noticeDays is made required in the TypeScript LeaseTerms, breaking typecheck in DraftLeaseForm.tsx before the screens phase
- The LeaseTerms literals in leasing_refusals.rs or tracking_start_commands.rs are not updated and the src-tauri test build fails

**interface-layer-carries-not-computes** (min 7) — src-tauri adds no date arithmetic of its own for the Notice Deadline or the flag: noticeDeadline is iso_date(lease.notice_deadline()) and endingSoon is the domain result. New DTO and argument names avoid path/dir/folder. 10 = no `Duration` or day-count arithmetic added in commands/leases.rs; 8 = only formatting; below 7 = deadline recomputed in the command.

Pass:
- The diff of src-tauri/src/commands/leases.rs adds no time::Duration and no `-` between dates
- LeaseRowDto in Rust and ui/src/ipc/contract.ts both have noticeDays, noticeDeadline and endingSoon with the same names, and ui/src/screens/leaseFixture.ts and ui/src/screens/leaseDisplay.test.ts default them (null, null, false)
- npm --prefix ui run typecheck passes

Failure examples:
- noticeDeadline is computed in lease_row as term.end() - Duration::days(notice_days), duplicating the domain rule
- leaseFixture.ts is updated but leaseDisplay.test.ts's own LeaseRowDto builder is not, so typecheck fails

Healer hint: If the src-tauri test build fails after adding notice_days to LeaseTerms, the nine other test files that build LeaseTerms literals (lease_lifecycle, leasing_refusals, rent_posting, tracking_start, arrears, deposit, documents, payment, write_off) need notice_days: None.

</details>

### Phase 5 — Add notice period entry and display to Leases

Technical ID: `show-and-set-notice-period-on-lease-screens` · Leasing · interface · blast radius medium

**Goal** — The landlord can enter a notice period in the draft-lease form and the renew form, set or clear it with a 'Set notice period' action on any Draft, Signed or Active lease, and see the notice period, Notice Deadline and Ending soon marker on the Leases list and lease detail. Result: Leases screens with notice period entry (draft, renew, Set notice period slide-over) and Notice Deadline / Ending soon display, proven by SetNoticePeriodForm.test.tsx, LeasesScreen.test.tsx and LeaseLifecyclePanels.test.tsx.

**Why** — The landlord's existing leases have no notice period, so the user decided it must be settable in the draft and renew forms and on any current lease. The screens only send what is typed and show what Rust returns.

**Changes**
- Read docs/design-guide.md first.
- In DraftLeaseForm.tsx, add an optional 'Notice period (days)' whole-number field and send it as terms.noticeDays (left empty, it is not sent). Do not compute a deadline.
- In RenewForm.tsx, add the same field, prefilled from the predecessor lease's noticeDays and editable, and send it in LeaseTerms. Add the Validation refusal text to REFUSALS.
- Create SetNoticePeriodForm.tsx, modelled on ChangeRentForm.tsx: one number field (empty clears the notice period) and Save, which calls set_notice_period. It shows the redacted command error inline. No confirmation, because the action changes nothing else.
- In LeaseDetail.tsx, add 'setNoticePeriod' to LeasePanelKind and a 'Set notice period' button shown for the RENT_CHANGEABLE statuses (Draft, Signed, Active). Show 'Notice period: N days' and 'Notice Deadline: <formatted day>' when present, and an 'Ending soon' marker when row.endingSoon is true.
- In LeasesScreen.tsx, add one SlideOver for the setNoticePeriod panel (page-owned, h13/h14; closing it drops unsaved input), refresh the rows after Save, and show the Ending soon marker on list rows with endingSoon.
- Tests: add SetNoticePeriodForm.test.tsx (sends leaseId and noticeDays, sends null when cleared, shows the error). In LeasesScreen.test.tsx and LeaseLifecyclePanels.test.tsx, check that noticeDays is sent by the draft and renew forms, that the button appears only for Draft/Signed/Active, and that the Notice Deadline and Ending soon marker render from the DTO.
- Reuse existing status and badge classes. If a new class is truly needed, add it to a new ui/src/styles/leases.css imported from ui/src/styles/index.css, never by growing base.css.
- Pass `row.noticeDays / noticeDeadline / endingSoon rendered; noticeDays typed and sent` through `ui/src/screens/LeaseDetail.tsx`, `ui/src/screens/LeasesScreen.tsx`, `ui/src/screens/DraftLeaseForm.tsx`, `ui/src/screens/RenewForm.tsx`, `ui/src/screens/SetNoticePeriodForm.tsx`, which drop it today.

**Files / areas**
- ui/src/screens/DraftLeaseForm.tsx
- ui/src/screens/RenewForm.tsx
- ui/src/screens/SetNoticePeriodForm.tsx
- ui/src/screens/SetNoticePeriodForm.test.tsx
- ui/src/screens/LeaseDetail.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/LeasesScreen.test.tsx
- ui/src/screens/LeaseLifecyclePanels.test.tsx

**How to verify**
- Draft and renew forms send noticeDays only as typed: The existing LeasesScreen.test.tsx toHaveBeenCalledWith("draft_lease", { terms: {…} }) test passes unchanged when the notice field is left empty
- 'Set notice period' slide-over for Draft, Signed and Active only: ui/src/screens/SetNoticePeriodForm.test.tsx asserts set_notice_period is called with { leaseId, noticeDays: 30 } after typing 30 and with { leaseId, noticeDays: null } after clearing
- Notice Deadline and Ending soon come from the DTO; no date maths: A LeasesScreen test uses a fixture whose noticeDeadline is inconsistent with end − noticeDays and the screen shows the fixture's date (proves no recomputation)

**Done when** — Leases screens with notice period entry (draft, renew, Set notice period slide-over) and Notice Deadline / Ending soon display, proven by SetNoticePeriodForm.test.tsx, LeasesScreen.test.tsx and LeaseLifecyclePanels.test.tsx, and every check under *How to verify* passes its bar.

**Depends on** — Add notice period to lease commands

**Guards**
- g6: the UI parses a typed whole number and renders the Rust-supplied noticeDeadline and endingSoon; it does no date maths
- g24: design-guide read first; className styling; command errors shown redacted
- g11: no inline style; any new class goes in a separate leases.css
- g20: Set notice period is non-destructive, so no typed phrase, and no window.confirm, alert or prompt
- g21: the labels say 'Notice Deadline' and 'Ending soon', never 'Expiry' or 'Expired'
- g9: uses only the commands and fields already mirrored in contract.ts
- g22: test fixtures use invented names

**Rollback** — Revert the commit. UI only; no schema or contract change.

<details><summary>Reference — full rubric</summary>

**forms-send-notice-days-correctly** (min 8) — DraftLeaseForm sends terms.noticeDays as a whole number when typed and leaves the key out when empty; RenewForm prefills from the predecessor row's noticeDays, stays editable, and sends the edited value. 10 = empty, typed, prefilled and edited-to-empty cases tested; 8 = typed and prefilled tested and the existing exact-args draft test still passes; below 7 = empty field sends 0 or NaN.

Pass:
- The existing LeasesScreen.test.tsx toHaveBeenCalledWith("draft_lease", { terms: {…} }) test passes unchanged when the notice field is left empty
- A test types 60 in 'Notice period (days)' and the draft_lease call has terms.noticeDays === 60 (a number, not "60")
- A renew test with a predecessor row noticeDays 45 shows 45 in the field and draft_renewal is called with terms.noticeDays 45; after changing it to 30 it sends 30
- A predecessor with noticeDays null gives an empty field
- The field is an input with a visible label 'Notice period (days)' and no client-side Notice Deadline is shown in the form

Failure examples:
- Empty field is sent as noticeDays: Number("") = 0, which Rust refuses, so every lease without a notice period fails to save
- The renew form prefills but sends the predecessor value even after the user clears the field

**set-notice-period-panel** (min 8) — LeaseDetail shows a 'Set notice period' button for the RENT_CHANGEABLE statuses only; LeasesScreen owns one SlideOver for it; SetNoticePeriodForm calls set_notice_period with leaseId and noticeDays (null when empty), saves without any confirmation, refreshes the rows, and shows a refused command's error inline from the redacted message. 10 = all statuses and the error path tested; 8 = send, clear and error tested; below 7 = a confirmation step or window.confirm.

Pass:
- ui/src/screens/SetNoticePeriodForm.test.tsx asserts set_notice_period is called with { leaseId, noticeDays: 30 } after typing 30 and with { leaseId, noticeDays: null } after clearing
- A test rejects set_notice_period with { kind: "Validation", … } and the form shows an inline message and stays open
- A test (LeaseLifecyclePanels.test.tsx) shows the 'Set notice period' button for Draft, Signed and Active rows and not for Ended or Cancelled
- After a successful Save, list_leases is called again and the panel closes
- grep for window.confirm, alert( and prompt( in the changed files finds nothing

Failure examples:
- The button is gated on displayStatus === 'Active', hiding it on Draft and Signed leases
- The form shows its own message for every failure, ignoring the Rust message, so the redacted range text never reaches the landlord
- The panel is rendered inside LeaseDetail instead of a page-owned SlideOver, so closing the detail leaves it open

**renders-rust-values-only** (min 8) — LeaseDetail and the Leases list render 'Notice period: N days', 'Notice Deadline: <formatted day>' and an 'Ending soon' marker only from row.noticeDays, row.noticeDeadline and row.endingSoon, with no new date arithmetic in ui/src. 10 = tests use a noticeDeadline no client calculation could produce from start/end; 8 = values rendered and tested; below 7 = UI recomputes the deadline from end − noticeDays.

Pass:
- A LeasesScreen test uses a fixture whose noticeDeadline is inconsistent with end − noticeDays and the screen shows the fixture's date (proves no recomputation)
- A row with endingSoon true shows the 'Ending soon' marker on the list and in detail; a holdover row with endingSoon true shows it too; endingSoon false shows none
- The diff adds no `new Date`, Date.parse or setDate/getDate calls under ui/src/screens
- Labels use 'Notice Deadline' and 'Ending soon'; grep -i 'expir' over the changed UI files finds nothing
- Styling uses className only; any new class is in ui/src/styles/leases.css imported from index.css, and base.css is unchanged

Failure examples:
- Marker is shown as `isHoldover || endingSoon`, or computed from end date and today, instead of from row.endingSoon
- The deadline is formatted with new Date(noticeDeadline).toLocaleDateString(), which shifts the day by the time zone

Healer hint: If the existing exact-args draft_lease test fails, the empty notice field is being sent — omit noticeDays from terms when the input is empty, and send null only from SetNoticePeriodForm.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Lease fields | present. Lease/NewLease/LeaseParts (lease.rs:12-134) have no notice field; draft/draft_renewal go through build(); restore re-checks check_terms/check_ending; no version field. | crates/rentbook-core/src/leasing/domain/lease.rs:12-134 | Add notice_days: Option to NewLease/LeaseParts/Lease, validate in build() as Validation, restore does not re-check; add set_notice_days mutator allowed in Draft/Signed/Active only. |
| conflict: struct-literal blast radius | ~60 `NewLease {` literals in 22 files and 11 `LeaseParts {` literals in 6 files (core tests, store tests, src-tauri leases.rs, src-tauri/tests/commands.rs); no Default derive. |  | Adding the field breaks every literal; budget a mechanical `notice_days: None` step or a helper so the domain phase diff stays reviewable. |
| needs: INV ids | present. inv_l1..inv_l18 used; INV-L19 free (decisions.md:104). | docs/roadmaps/rentbook/decisions.md:104 | Allocate INV-L19+ for notice range and the expiration flag; record in decisions.md. |
| conflict: INV-L12/L13 ending-soon tests | inv_l12_ending_soon_covers_today_through_day_60_and_not_day_61, inv_l12_holdover_is_listed_once_and_never_as_ending_soon, inv_l12_signed_lease_ending_within_60_days_is_not_ending_soon, inv_l13_attention_comes_holdover_then_review_then_ending_soonest_first_then_draft pin the old rule; h12 decisions.md:86 and h32 decisions.md:229 word it as 60-day ending soon. | crates/rentbook-core/tests/overview.rs:430-500 | Say whether INV-L12 is redefined or replaced; rewrite these tests; add a decision line superseding h12/h32 wording. |
| needs: Overview EndingSoon | present. ENDING_SOON_DAYS=60 (overview.rs:13); EndingSoon days_left = term.end − today for non-holdover Active leases with 0..=60 days left (117-141); holdovers become Holdover; Signed renewals not excluded; sorted by days_left. | crates/rentbook-core/src/application/overview.rs:13-161 | Replace inline check with the new pure Leasing rule; keep holdovers Holdover only; exclude leases with a Signed renewal; decide what days_left counts to (deadline or term end; may be negative after a passed deadline). |
| needs: Signed-renewal detection | partly. predecessors_with_pending_renewal (commands/leases.rs:391-397) and core draft_renewal (use_cases.rs:58-61) treat Draft\|Signed alike; no Signed-only check exists. | src-tauri/src/commands/leases.rs:391 | Put a Signed-only check in core next to the expiration rule so Overview and list_leases share it. |
| needs: renewal-term precedent | present. suggested_renewal_term(prior_term_end, today) pure fn with same_date_next_year (Feb 29 → Mar 1) in leasing/domain/renewal_term.rs:8-20; rides on list_leases via lease_row (renewal_start/renewal_end); no separate command. | crates/rentbook-core/src/leasing/domain/renewal_term.rs:8-20 | Put term-end and term-remaining helpers next to it; pin month-end/Feb 29 behaviour vs the JS termEnd (new Date(y, m-1+months, d-1)) in tests. |
| needs: store lease mapping | present. SELECT_LEASE/LeaseRow have 11 fixed columns; write() is INSERT…ON CONFLICT DO UPDATE of every column then delete_children and re-insert tenants and rent-schedule rows in a savepoint; save() calls write(). | crates/rentbook-store/src/lease_repository.rs:13-222 | Add notice_days to SELECT_LEASE, LeaseRow::read (index 11), rebuild and the INSERT/UPDATE; add notice_days_from_sql with its own MappingError like due_day_from_sql (mapping/mod.rs:84); store test proves tenants, schedule, renewed_from_id unchanged after a notice save. |
| needs: migration 0016 | present. MIGRATIONS is [Migration; 14] (versions 2-15), latest 0015_expense_categories.sql; leasing_lease from 0002_leasing.sql:1-13 has no notice column. | crates/rentbook-store/src/migrations/mod.rs:3-18 | Add 0016_lease_notice_days.sql: ALTER TABLE leasing_lease ADD COLUMN notice_days INTEGER NULL; Migration::new(16,…), array length 15; older files untouched. |
| guard g15: pinned migration version lists | [1..15] pinned in crates/rentbook-store/tests/ledger_repository.rs:186, lease_repository.rs:484, expense_migration.rs:113; LATEST_VERSION=15 in deposit_migration.rs:22 and vendor_migration.rs:19; category_migration.rs:24-25 BEFORE_CATEGORIES_MIGRATION=13 / CATEGORIES_VERSION=15; backup_commands.rs:822 uses migrations().len()+1. | crates/rentbook-store/tests/lease_repository.rs:484 | Add 16 to the three lists and set both LATEST_VERSION to 16; new upgrade test modelled on category_migration.rs: build with migrations()[..14] (schema 15), insert leases with raw SQL, upgrade, assert NULL notice and leases read back with none. |
| needs: export/import | present. Whole-DB snapshot with manifest.schema_version (vault snapshot.rs:107, vault.rs:238); import refuses only newer schema (import.rs:54-59); older imports migrate on unlock. | crates/rentbook-vault/src/import.rs:54 | No export/import code change; state out of scope. |
| needs: lease commands and DTO | present. LeaseRowDto (leases.rs:35-51) has no notice/deadline/flag/remaining; LeaseTerms (57-65) shared by draft_lease (flattened in DraftLeaseTerms) and draft_renewal; draft_in builds NewLease at 361-374; lease_row gets today from session.with_store. | src-tauri/src/commands/leases.rs:35-422 | Add noticeDays to LeaseTerms; add noticeDays, noticeDeadline, expiration flag, term-remaining and suggested renewal noticeDays to LeaseRowDto; lease_row needs a Signed-renewal set like `pending`; new set_notice_period(leaseId, noticeDays: Option) modelled on change_rent_in. |
| guard g8: command count is 72 | commands.rs asserts 72 (line 671 and 712); build.rs COMMANDS has 72; the guard's 67 is stale. | src-tauri/tests/commands.rs:671 | Raise 72 → 72+N; update build.rs COMMANDS, lib.rs generate_handler! (change_rent at lib.rs:62) and capabilities/default.json together. |
| needs: today for the draft form | missing. No command returns today. DraftLeaseForm defaults today = localToday() (LeasesScreen.tsx:268 does not pass it); it also computes startedAlready (start < today), firstOfThisMonth = today.slice(0,8)+'01', thisMonthStart. | ui/src/screens/DraftLeaseForm.tsx:26-70 | Removing localToday needs a Rust source of today and of the first-of-month/started-already values; move them in the same step or record a known remaining break. |
| needs: termEnd callers | present. termEnd(start, months) on start change (12 months, DraftLeaseForm.tsx:76) and on 6/12/24-month shortcut buttons (line 177); interactive before any lease exists. | ui/src/screens/DraftLeaseForm.tsx:32-36 | Needs a pure Rust command such as suggest_term_end(start, months) called from the form; counts toward the command total and contract mirror. |
| conflict: renew form is RenewForm.tsx | RenewForm.tsx uses neither localToday nor termEnd; it pre-fills start/end from Rust renewalStart/renewalEnd and builds LeaseTerms without notice. | ui/src/screens/RenewForm.tsx:32-70 | Plan the noticeDays input and Rust-suggested prefill there; localToday/termEnd removal touches only DraftLeaseForm.tsx and its test users. |
| needs: termRemaining callers | present. Only LeaseDetail.tsx:210 (passes new Date(), shown for RENT_CHANGEABLE Draft/Signed/Active); tests in leaseDisplay.test.ts:151-154; outputs 'starts <day>', 'N months left', 'ends this month', 'term over'. | ui/src/screens/leaseDisplay.ts:56-64 | Compute term-remaining per lease in Rust on LeaseRowDto; move table cases to a Rust test; delete termRemaining + test; update leaseFixture.ts. |
| needs: UI tests using removed helpers | TrackingStartPanels.test.tsx:5 imports localToday and asserts trackingStart === localToday().slice(0,8)+'01' (line 52); DraftLeaseForm has no own test file (covered by LeasesScreen.test.tsx and TrackingStartPanels.test.tsx). | ui/src/screens/TrackingStartPanels.test.tsx:5 | Rewrite that test against the Rust-supplied value. |
| guard g9: contract mirror | contract.ts mirrors LeaseRowDto (137-153) and endingSoon AttentionItemDto with daysLeft (165-172); commands listed in a type map (~532) and an argument-name map (~665); ErrorKinds mirrored. | ui/src/ipc/contract.ts:137-172 | Add new DTO fields, LeaseTerms.noticeDays and new commands to both maps; any new ErrorKind to contract.ts and RenewForm REFUSALS. |
| needs: error mapping | present. error.rs maps each LeasingError to a fixed message (299-360); InvalidTransition messages chosen by operation string (538-544: sign, cancel, end, 'change the rent of', renew, discard). | src-tauri/src/error.rs:299-544 | Add an arm for the notice-days validation variant and a transition_refusal arm 'set the notice period of'. |
| needs: Overview DTO and text | present. AttentionKind::EndingSoon serialises 'endingSoon' with daysLeft (commands/overview.rs:31,130-145); OverviewScreen endingTitle: 'Ends today'/'Ends in N days' (OverviewScreen.tsx:27-29,51-52); JSON pinned in src-tauri/tests/commands.rs:1676,1753,1771; UI tests OverviewScreen.test.tsx:24,106 and App.test.tsx:28. | src-tauri/src/commands/overview.rs:31 | Any rename/new field updates DTO, pinned JSON test, contract.ts, screen title and the three UI tests together; GLOSSARY words; keep h33 Open target {page:'Leases', leaseId}. |
| needs: LeaseDetail action slot | present. LeasePanelKind = end\|changeRent\|renew\|recordPayment\|setTrackingStart\|depositReceived (LeaseDetail.tsx:10); LeasesScreen one SlideOver per kind (266-367); Change rent shown for RENT_CHANGEABLE (Draft, Signed, Active). | ui/src/screens/LeaseDetail.tsx:10-150 | Add 'setNoticePeriod' panel kind + button for RENT_CHANGEABLE, a SlideOver form modelled on changeRent; no typed confirmation; read design-guide first. |
| needs: spec wording | present. Spec §6.1 lines 134-137, §8 line 371, criterion line 595; GLOSSARY.md:163-165. | docs/Rentbook — Personal Lease & Rent Manager.md:134-137 | Pin 2027-06-30 / noticeDays 60 → deadline 2027-05-01, flag from 2027-04-17; without notice from 2027-05-01; record 'configurable' deferred. |
| needs: injected Clock | present. Session::with_store passes date_clock.today() to commands (session.rs:263-281); LocalDateClock in src-tauri/src/clock.rs; core Clock/FixedClock in shared/clock.rs. | src-tauri/src/session.rs:263-281 | Expiration rule and term-remaining are pure fns of today: Date. |
| guard g7: display-only | AttentionItem documented display-only (overview.rs:27); inv_l12 holdover test asserts status unchanged. | crates/rentbook-core/src/application/overview.rs:27 | Rule takes &Lease + today, returns data; copy the unchanged-status assertion into the new INV test. |

## Repo guards this plan works under

| Guard | Enforces | Fires | Defined in | Phases |
|---|---|---|---|---|
| g1 | Never launch the app and never touch ~/Library/Application Support/app.rentbook.desktop; the user does all hand checks | always | CLAUDE.md | 2 |
| g2 | Never push; commit only when asked; subject 'Horizon N — <what> (Rentbook)' | always | CLAUDE.md | — |
| g3 | Full gate | push/PR | .github/workflows/ci.yml | 1 |
| g5 | cargo deny, npm audit, gitleaks (emails, IBANs) | CI only | ci.yml security job, deny.toml, .gitleaks.toml | — |
| g6 | UI never computes money or dates; DraftLeaseForm.tsx localToday/termEnd and leaseDisplay.ts termRemaining are known breaks to fix | always | CLAUDE.md, ADR 0001 | 3, 4, 5 |
| g7 | Leases never end automatically; expiration flags are display only | always | CLAUDE.md, ADR 0002 | 3, 4 |
| g8 | Each command in build.rs COMMANDS, generate_handler!, capabilities; pub async fn + spawn_blocking; command count pinned at 72 (commands.rs:671 and :712) | cargo test | src-tauri/tests/commands.rs, build.rs | 1, 3, 4 |
| g9 | contract.ts mirrors commands and DTO fields | npm test | ui/src/ipc/contract.test.ts | 3, 4, 5 |
| g10 | No command param/result/field with a path type or a name containing path/dir/folder | cargo test | src-tauri/tests/no_path_commands.rs | 1, 3, 4 |
| g11 | CSP pinned; no inline style except data-driven widths | cargo test | src-tauri/tests/csp.rs | 1, 3, 4, 5 |
| g12 | Only tauri-plugin-dialog | cargo test | src-tauri/tests/plugins.rs, deny.toml | — |
| g13 | Dependencies pinned exactly; lockfiles committed | CI, cargo test | scripts/check-pins.sh | — |
| g14 | rentbook-core normal deps exactly thiserror and time; no IO/SQL/crypto/Tauri in core | CI | ci.yml core deps step | 1, 3, 4 |
| g15 | New migration file + bump static MIGRATIONS array; never edit an applied migration; upgrade test from an old vault; update pinned version lists in migration tests | on migration change | CLAUDE.md | 2 |
| g16 | Local date only from LocalDateClock (src-tauri/src/clock.rs); everything else takes the injected Clock | always | CLAUDE.md | 1, 2, 3, 4 |
| g17 | Every in-scope INV-X# has a test inv_x#_...; next free leasing id INV-L19 | always | CLAUDE.md | 1, 2, 3, 4 |
| g18 | Store mapping by fixed match strings, never Display; no SQL outside store/vault; Leasing and Billing only via read ports | always | CLAUDE.md | 1, 2, 3, 4 |
| g19 | #![forbid(unsafe_code)] in every crate root | always | CLAUDE.md | 1, 2, 3, 4 |
| g20 | Confirmations follow the decisions; never window.confirm/alert/prompt | on destructive action | CLAUDE.md | 4, 5 |
| g21 | GLOSSARY words: Notice Deadline; avoid 'Expiry'/'end date' for it, avoid 'Expired lease' | always | CLAUDE.md, GLOSSARY.md | 3, 5 |
| g22 | No real personal data in fixtures; emails on example.test/example.invalid | always | CLAUDE.md | 1, 2, 4, 5 |
| g23 | No network: no HTTP clients, telemetry, CDN assets, web fonts | always | CLAUDE.md | — |
| g24 | Read docs/design-guide.md before touching a screen; className styling; errors redacted, id-free | on screen change | CLAUDE.md, docs/design-guide.md | 3, 4, 5 |

## Out of Scope
- Automatic ending, status change, reminders or notifications — ADR 0002
- Deposits to settle, Cashflow, AnnualReport — other slices
- The h23-h25 hand checks — done
- Configurable 14- and 60-day windows in Settings: the user kept both fixed (h32 and the 2026-12-25 answer). Recorded as a decision line in phase ending-soon-flag-on-overview.
- General edit-lease (rent, dates, tenants, due day, deposit): out of scope and needs its own decision. Set notice period changes only noticeDays.
- A separate Expirations report page, reminders or notifications: the flag shows on existing surfaces only, and leases never end automatically (ADR 0002).
- Export/import format changes and the h26 cross-version import question: the snapshot is the whole DB, and older imports migrate on unlock, so no code change is needed.
- A renewalNoticeDays suggestion field on LeaseRowDto: the renew form copies the predecessor row's own noticeDays (YAGNI gate 3).
- Other UI date or money computations not on CLAUDE.md's known-breaks list.
- Phase move-lease-date-maths-to-rust (suggest_draft_term command, LeaseRowDto.termRemaining, deleting localToday/termEnd/termRemaining): deferred to the next horizon by the phase cap; independent of the notice feature. Full skeleton kept in stage3-phases.json.

## Success Criteria
- (1) Lease in rentbook-core carries noticeDays: Option<positive int> and exposes notice_deadline() = term.end − noticeDays, absent when unset, with new INV-L19+ invariants each tested inv_l19_…. (2) A pure Rust expiration rule over the lease set and today (injected Clock) flags an Active lease (holdover included) with no Signed renewal; window from notice_deadline − 14 days with noticeDays, else term.end − 60 days; fixed constants. Core test pins the spec criterion: term end 2027-06-30 with noticeDays 60 → Notice Deadline 2027-05-01, not flagged 2027-04-16, flagged 2027-04-17; without noticeDays not flagged 2027-04-30, flagged 2027-05-01. A Signed renewal clears the flag; a Draft renewal does not. (3) Overview's EndingSoon attention item is driven by this rule (one flag, no duplicate), never changes lease status (ADR 0002), with a test that the rule writes nothing. (4) New store migration 0016 adds a nullable notice-days column to the lease table without editing older migrations; MIGRATIONS bumped, pinned version lists updated, mapping round-trip test, upgrade test from a 0015 vault whose leases read back with no notice period. (5) noticeDays can be entered in the draft-lease and renew forms; a 'Set notice period' action on any Draft, Signed or Active (holdover incl.) lease changes only noticeDays; each new/changed command in build.rs COMMANDS, generate_handler!, capabilities and contract.ts, pinned command count raised, errors redacted and id-free. (6) Lease DTOs return noticeDays, the Notice Deadline and the Ending soon flag, all computed in Rust. Moving term-remaining and the suggested term end into Rust, and deleting DraftLeaseForm.tsx localToday/termEnd and leaseDisplay.ts termRemaining, are deferred to the next horizon.
- Add notice period and Notice Deadline to Lease: rentbook-core Lease with notice_days, notice_deadline() and set_notice_days(), proven by inv_l19_*/inv_l20_* tests, with the full gate green
- Add migration 0016 storing lease notice days: Migration 0016 with lease_repository mapping notice_days, proven by notice_days_migration.rs and the round-trip test
- Flag leases nearing their Notice Deadline on Overview: Overview's Ending soon attention item driven by leasing::domain::ending_soon, proven by the rewritten inv_l12_* tests
- Add notice period to lease commands: set_notice_period command (command 73) with LeaseRowDto carrying noticeDays, noticeDeadline and endingSoon, proven by src-tauri/tests/commands.rs
- Add notice period entry and display to Leases: Leases screens with notice period entry (draft, renew, Set notice period slide-over) and Notice Deadline / Ending soon display, proven by SetNoticePeriodForm.test.tsx, LeasesScreen.test.tsx and LeaseLifecyclePanels.test.tsx

## Candid Review

- **Verdict at the Stage 3.4 preview:** Rethink. The size rule's 3-phase cut left nothing in the app able to set a notice period, so the flag's Notice Deadline path could not be seen.
- **Resolution:** the user chose the reviewer's simpler path on 2026-12-25. This horizon keeps 5 phases, and only the date-maths move is deferred. After the redirect there was no remaining worry. The biggest remaining risk is the window boundary, pinned to the spec dates.
- **Size checks:** none raised. The only growth is one nullable INTEGER column per lease.

## Alignment Preview

There was one round, the Rethink above, which the user redirected. Two further concerns were folded in:
- the mechanical literal fixes are kept in their own commit in phases 1 and 4;
- the holdover difference (Ending soon on the Leases list, Holdover only on Overview) is recorded as a decision and in the GLOSSARY.

The user confirmed all 8 closing assumptions.

## Quality Gate

- **Path:** full, with Discovery.
- **Mechanical checks:** passed. The dependencies, layers and guard ids all checked out, and "Leasing" was added to the ubiquitous language. All 27 rubric citations were confirmed. All 84 candidate files were judged: 22 added, the rest ruled out.
- **Critic:** 11 dimensions, 0 blockers, 1 major and 10 minor.
- **Applied directly, as explicit, scope-neutral fixes:**
  - the major issue: the success text promised the deferred date-maths work, so it was reworded;
  - `respects-repo-guards`: guard notes added;
  - separate-commit note for phase 4;
  - phase 5's result names its test files, and a rollback line was added;
  - the `>=` boundary wording was fixed;
  - the duplicate deferred items were removed;
  - "Expiration flag" was marked as the spec's word for "Ending soon".
- **Verification call:** none.
- **Accepted debt:** phase 4 lists 21 files, most of them mechanical.
- **Verdict:** pass.

## Cost

Agent calls: memory brief, Stage 1, Discovery, Decompose (+1 resume to file it), Candid review, Rubrics (+1 resume to file it), Critic and Next-horizon brief. That is 8 calls plus 2 resumes, within the 9–11 budget.

## Full analysis

**Domain shape:** business. Leasing rules a landlord recognises (notice period, Notice Deadline, Signed renewal, holdover, expiring lease); store, IPC and UI only carry the rule.

| Term | Meaning |
|---|---|
| Notice period (noticeDays) | Optional whole number of days before term end by which either side must say they will not renew. |
| Notice Deadline | term.end − noticeDays; absent without a notice period. Avoid 'Expiry'/'end date'. |
| Expiration flag | The spec's word for the display-only flag; in code, DTOs and UI it is always 'Ending soon' / endingSoon (never name a type ExpirationFlag). |
| Term end | The last day of the lease's agreed term. |
| Signed renewal | A Signed lease whose renewedFromId names the Active lease; clears the flag. |
| Holdover | An Active lease past its term end; stays flagged and keeps its own Overview Holdover item. |
| Set notice period | The action on a Draft, Signed or Active lease that changes only noticeDays. |
| Ending soon (Overview attention item) | The Overview entry, now driven by the Expiration flag rule. |
| Leasing | The bounded context that owns Leases, their terms, notice period, Notice Deadline and the Ending soon flag. |

**Assumptions**
- confirmed: one Expiration flag as spec line 371 (14 days before Notice Deadline, else 60 days before term end; Active incl. holdover; no Signed renewal); it replaces/extends Overview EndingSoon
- confirmed: notice period set in draft and renew forms and via a 'Set notice period' action on Draft/Signed/Active leases that changes nothing else
- confirmed: 14 and 60 days stay fixed in Rust; no Settings change
- confirmed: owed h23-h25 hand checks are done
- noticeDays is a whole number of days, ≥1 and below the term length; out of range refused as Validation at save; restore does not re-check (h11)
- Flag shows every day from the window start until the lease stops being Active or a Signed renewal exists; a passed deadline or holdover keeps it on
- A Signed renewal = a Signed lease whose renewedFromId is the Active lease; found within Leasing's LeaseRepository
- A holdover keeps its Overview Holdover item and is not listed twice; on the Leases list/detail it carries the flag
- The Overview item keeps its h33 Open-to-record behaviour; label uses GLOSSARY words
- Renew form pre-fills the predecessor's noticeDays from a Rust suggestion; editable
- 'Set notice period' is non-destructive (no confirmation decision needed); Leases page-owned slide-over (h13/h14); clearing allowed
- Changing noticeDays on Signed/Active leases has no rent-schedule effect
- termEnd/localToday move into Rust following the h15 suggested_renewal_term precedent, driven by LocalDateClock
- User copies the vault folder before first unlock with migration 0016 and does the hand check
- confirmed: phase cut keeps 5 phases (notice in domain, migration 0016, Ending soon flag on Overview, commands, Leases screens); the date-maths move waits for the next horizon (candid Rethink resolved along simplerPath, 2026-12-25)
- confirmed: Overview titles 'Notice Deadline in N days' / 'Notice Deadline today' / 'Notice Deadline passed — ends in N days' / 'Ends in N days'
- confirmed: the flag stays on from the window start until the lease ends; only a Signed renewal clears it, a Draft renewal does not
- confirmed: noticeDays ≥ 1 and the Notice Deadline is on or after the term start
- confirmed: the renew form prefills the predecessor's noticeDays, editable
- confirmed: Set notice period saves with no confirmation
- confirmed: a holdover shows Ending soon on the Leases list but only Holdover on Overview; recorded as a decision and in the GLOSSARY
- confirmed: mechanical literal additions are kept apart from the real domain change
- confirmed: INV-L12 keeps its id with the new meaning; INV-L19 (notice range/deadline) and INV-L20 (setting notice changes nothing else) are new

**Risks**
- Spec says windows are configurable; h32 and today's answer keep them fixed — record in decisions.md
- h12 ending-soon 0..=60 with no renewal exclusion changes; existing overview tests need rewriting; a decision line supersedes h12's
- Holdover leases may be listed twice in Attention
- Scope creep into general edit-lease collides with no-retroactive rent rules
- Saving noticeDays on Signed/Active must not rewrite tenant/schedule rows or renewal link
- Migration rules g15; export/import compatibility (h26 schema_version question)
- Removing localToday/termEnd/termRemaining touches DraftLeaseForm, renew form and LeaseDetail together; off-by-one month-end/Feb 29 differences
- Command count pinned twice and contract mirror must move together; no path/dir/folder names
- Flaky tests — run gates sequentially
- Date-boundary bugs; only the injected Clock
