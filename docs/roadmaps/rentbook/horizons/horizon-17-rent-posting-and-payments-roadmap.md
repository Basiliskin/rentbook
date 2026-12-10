# Horizon 17 — Rent posting and payments (Rentbook)

> **Revision 1** (REPLAN 2026-12-10). The oversized payment step was split into payment commands and a payment panel, and the per-lease ledger view moved to horizon 18. Small contract fixes from the review were folded in. Previous version: `horizon-17-rent-posting-and-payments-roadmap.rev0.json` / `.rev0.md`.

## Executive summary

**🎯 What are we trying to achieve?** Let a landlord give each lease a *tracking start* (the date Rentbook starts tracking its money) and an *opening balance* (what it owed, or had in credit, before that), both when entering a new lease and on leases already in the vault. The app then posts due rent on unlock and from a Post rent button, and records payments with a preview of which charges they pay. Done means the spec's two Slice 1 checks hold — a 2-year-old lease with opening balance 0 has no past rent or arrears, and posting twice never double-charges — proven by Rust and screen tests. The per-lease ledger view is horizon 18.

**🧠 Why does this change need to happen?** The core library already has every money rule (opening balance, rent posting, oldest-first payment allocation, credit), but nothing in the desktop app calls them: no rent is ever posted and payments cannot be recorded. Leases saved before this version have no tracking start, so posting them naively would bill every month since they began; this horizon holds them until the landlord sets one.

**At a glance**

- Phases: 7 (hard ceiling 7, by the user's choice)
- Complexity: High — a storage migration, a new port in the unit of work, posting on unlock, two new screens
- Main risk: a lease wrongly treated as fresh instead of held would be billed from its start and show years of false arrears
- Quality target: spec Slice 1 — "a lease that started 2 years ago with opening balance 0 posts no past rent and shows no arrears"; "posting twice creates exactly one charge"
- Testing focus: INV-named Rust tests (INV-B2, INV-B10, new INV-B11, INV-B12), an automated old-vault migration test, Rust command tests over a temp vault, Vitest screen tests with the backend mocked

## Implementation plan

### Order of work
```
Phase 1 — Add lease tracking record and held lease rules
        ↓  (needs: Add lease tracking record and held lease rules)
Phase 2 — Store lease tracking records with migration 0007
        ↓  (needs: Store lease tracking records with migration 0007)
Phase 3 — Post due rent on unlock and by command
        ↓  (needs: Post due rent on unlock and by command)
Phase 4 — Add tracking start to entry and held rows
        ↓  (needs: Add tracking start to entry and held rows)
Phase 5 — Show tracking start and Post rent on Leases
        ↓  (needs: Add tracking start to entry and held rows)
Phase 6 — Add payment preview and record commands
        ↓  (needs: Add payment preview and record commands, Show tracking start and Post rent on Leases)
Phase 7 — Add Record payment panel on Leases
```

```mermaid
graph TD
  billing_lease_tracking_core["Add lease tracking record and held lease rules (billing-lease-tracking-core)"]
  store_lease_tracking_migration["Store lease tracking records with migration 0007 (store-lease-tracking-migration)"]
  post_due_rent_on_unlock["Post due rent on unlock and by command (post-due-rent-on-unlock)"]
  tracking_start_commands["Add tracking start to entry and held rows (tracking-start-commands)"]
  tracking_start_ui["Show tracking start and Post rent on Leases (tracking-start-ui)"]
  payment_commands["Add payment preview and record commands (payment-commands)"]
  record_payment_panel["Add Record payment panel on Leases (record-payment-panel)"]
  billing_lease_tracking_core --> store_lease_tracking_migration
  store_lease_tracking_migration --> post_due_rent_on_unlock
  post_due_rent_on_unlock --> tracking_start_commands
  tracking_start_commands --> tracking_start_ui
  tracking_start_commands --> payment_commands
  payment_commands --> record_payment_panel
  tracking_start_ui --> record_payment_panel
```

### Phase 1 — Add lease tracking record and held lease rules

Technical ID: `billing-lease-tracking-core` · Billing · application · blast radius medium

**Goal** — Give Billing one per-lease tracking record, either Held or Pending(tracking start, opening balance). Post due rent skips Held leases and writes a Pending opening balance as the ledger's first entry before any rent charge. Add a core use case that sets a tracking start and opening balance on a Held lease.

**Why** — Leases that were in the vault before this version have no tracking start. If they are posted from term.start they get years of false arrears. A new lease can also carry an opening balance before any ledger exists. One Billing-owned record with two states covers both cases with one port, one table and one migration. Leasing stays unchanged, and once the opening balance is in the ledger the tracking start is still read from the ledger, as the h2 rule requires. This phase is the pure core rules plus the port. The SQLite side comes next.

**Changes**
- Create billing/domain/lease_tracking.rs with `enum LeaseTracking { Held, Pending { tracking_start: Date, opening_balance: Money } }`. Add a constructor `LeaseTracking::pending(term_start, tracking_start, opening_balance, today)` that enforces term.start <= tracking start <= today and allows any sign of opening balance, zero included.
- Append BillingError variants TrackingStartBeforeTermStart, TrackingStartInFuture, TrackingStartAlreadySet, LeaseNeedsTrackingStart and LeaseNotBilledYet in errors.rs. Each has a message that contains no ids. LeaseNotBilledYet is first used by core record_lease_payment in phase payment-commands, like LeaseNeedsTrackingStart.
- In billing/application/ports.rs add the Billing-owned port `LeaseTrackingRepository` with get(lease_id), put(lease_id, LeaseTracking), remove(lease_id) and held_lease_ids(), and its own error type. This phase does NOT add it to UnitOfWorkTransaction; that happens in the store phase, so the workspace keeps compiling.
- Change post_due_rent in rent_poster.rs to also take `&mut dyn LeaseTrackingRepository`. Skip every lease whose record is Held. For a Pending record, create the ledger if needed, call post_opening_balance(tracking_start, opening_balance, None) (the third argument is the existing note: Option<String>) before any charge, post charges from the first RentPeriod starting on or after the tracking start, then remove the record. A lease with no record keeps billing from term.start.
- Put the 'write a Pending opening balance into a ledger' step in tracking_start.rs as a shared helper, apply_pending_opening_balance(ledger, tracking, lease_id), because the payment use case (phase 5) must reuse it so the OpeningBalance always stays the first entry.
- In tracking_start.rs add set_tracking_start(tracking, ledgers, lease_id, term_start, tracking_start, opening_balance, today). It accepts only a lease whose record is Held and whose ledger is empty, and replaces Held with Pending. Any other state is refused with TrackingStartAlreadySet. Also add record_new_lease_tracking(tracking, lease_id, term_start, tracking_start, opening_balance, today) for the Draft-lease entry path.
- Update the existing rent_poster tests to pass a small BTreeMap-backed fake tracking repository defined in the test module. Add tests inv_b11_held_lease_posts_no_rent (new invariant id INV-B11: a Held lease gets no RentCharge), inv_b10_tracking_start_set_only_once, inv_b2 posting twice after a Pending opening balance gives exactly one OpeningBalance and one charge per period, the 2-years-ago lease with opening balance 0 posting nothing before its tracking start, an Ended Held lease posting from its tracking start up to actualEnd once set, and tracking-start refusals for before term.start and in the future. Use invented fixtures only.

**Files / areas**
- `crates/rentbook-core/src/billing/domain/lease_tracking.rs`
- `crates/rentbook-core/src/billing/domain/mod.rs`
- `crates/rentbook-core/src/billing/domain/errors.rs`
- `crates/rentbook-core/src/billing/application/ports.rs`
- `crates/rentbook-core/src/billing/application/rent_poster.rs`
- `crates/rentbook-core/src/billing/application/tracking_start.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `crates/rentbook-core/tests/arrears.rs` (calls post_due_rent(terms, ledgers, clock); signature gains the tracking repo)
- `crates/rentbook-core/tests/rent_poster_properties.rs` (calls post_due_rent; needs a tracking repo argument (integration tests cannot see the test-module fake))
- `crates/rentbook-core/src/application/error.rs` (needs From<LeaseTrackingRepository error> for AppError so ? works in post_due_rent)

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **Two-year-old lease with opening balance 0 posts no past rent and shows no arrears** (min 8) — A test in crates/rentbook-core/src/billing/application/ (rent_poster.rs or tracking_start.rs) sets a FixedClock today, builds an Active lease whose term.start is about 2 years earlier, records Pending(tracking start = first day of today's RentPeriod, opening balance 0), runs post_due_rent, and asserts the ledger entries are exactly: one OpeningBalance of amount 0 dated the tracking start, then RentCharges only for periods starting on or after it (no charge for any of the ~24 earlier periods)
- **Posting rent twice creates exactly one charge** (min 8) — A test named with the inv_b2_ prefix posts twice for a lease with a Pending record and asserts exactly one OpeningBalance entry and exactly one RentCharge per period, and that the second call returns 0
- **Held leases skipped; tracking start set once within bounds** (min 8) — A test named inv_b11_... asserts a Held lease ends the run with no ledger at all (ledgers.get(id) is None), while another lease in the same run is still billed
- **Billing core stays pure and its errors id-free** (min 7) — lease_tracking.rs, tracking_start.rs and the ports.rs additions import only crate:: paths, std, time and thiserror (grep finds no rusqlite, serde or tauri)

**Done when** — post_due_rent honours a Billing-owned LeaseTracking record (Held skipped, Pending posted as the first OpeningBalance entry), proven by the new inv_b11/inv_b10/inv_b2 tests in rent_poster.rs and tracking_start.rs passing under cargo test -p rentbook-core. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g8: pure core code; no new deps beyond thiserror/time; no SQL.
- g11: new tests are named after their INV ids (inv_b2_, inv_b10_, new inv_b11_). INV-B11 is allocated explicitly as 'held lease posts no rent' and must be recorded in the decisions at horizon close. Fixtures are invented.
- g13: no change to ledger restore checks; held status lives outside the ledger, so old ledgers still restore.
- g7: posting only appends ledger entries; it never changes lease status.

<details><summary>Reference — healer hint</summary>

If inv_b2 fails on the second run with OpeningBalanceNotFirst, the Pending record is not being removed in the same run after the opening balance is saved; remove it right after ledgers.save and post zero opening balances too.

</details>

### Phase 2 — Store lease tracking records with migration 0007

Technical ID: `store-lease-tracking-migration` · Billing · infrastructure · blast radius medium

**Goal** — Persist LeaseTracking records in SQLite through a new migration 0007 that marks every existing lease as Held. Expose the port through the unit of work, and prove with an automated test that an old-shape vault opens and its leases come back as Held.

**Why** — Held status has to survive restarts and has to be set exactly once for leases created before this version, which only a migration can do. The unit of work (the transaction wrapper every command runs in) is the only way core code reaches storage. So the port must be added there with in-memory and SQLite implementations and the shared contract cases. This automated old-vault test replaces the old manual tauri:dev run.

**Changes**
- Write 0007_billing_lease_tracking.sql. It creates billing_lease_tracking(lease_id INTEGER PRIMARY KEY, state TEXT NOT NULL CHECK(state IN ('HELD','PENDING')), tracking_start TEXT NULL, opening_minor INTEGER NULL, opening_currency TEXT NULL), then runs INSERT INTO billing_lease_tracking(lease_id, state) SELECT id, 'HELD' FROM leasing_lease. Do not add a foreign key to leasing_lease, matching billing_ledger (h7). Stored state text is UPPER_SNAKE like the other tables ('ACTIVE', 'RENT_CHARGE').
- In migrations/mod.rs grow `static MIGRATIONS` from [Migration; 5] to [Migration; 6] with Migration::new(7, include_str!("0007_billing_lease_tracking.sql")).
- Add SqliteLeaseTrackingRepository in lease_tracking_repository.rs. Map state by fixed text match ('HELD'/'PENDING'), dates as 'YYYY-MM-DD', money as INTEGER minor plus TEXT currency. put is an upsert, remove is a DELETE, and neither touches billing_entry rows.
- Add one new accessor to UnitOfWorkTransaction, `rent_posting(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository, &mut dyn LeaseTrackingRepository)`. Leave parts() as it is (h10: grow through separate accessors). Implement it on the in-memory unit of work (staged BTreeMap changes applied on commit) in unit_of_work.rs and on the SQLite transaction in store unit_of_work.rs.
- Add contract cases in contract.rs for the tracking store: a put is visible to a staged read in the same transaction, a failed run rolls the put back, and remove deletes. Both units of work pick them up through unit_of_work_contract!. If a case needs a committed_tracking() reader, add it to UnitOfWorkHarness and implement it for both InMemoryUnitOfWork (core unit_of_work.rs:458) and SqliteHarness (rentbook-store/tests/unit_of_work_contract.rs:46).
- Write tests/held_lease_migration.rs on the address_migration.rs pattern. Build a vault with confirm_setup_with(..., &migrations()[..5]), seed two leases in the old shape with raw SQL, then unlock_with_password_with(dir, PASSWORD, migrations()). Assert that both leases have a 'HELD' record and that 0007 is recorded once, re-unlock idempotence, and the imported older export path (import_with_password_with).

**Files / areas**
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `crates/rentbook-store/src/migrations/0007_billing_lease_tracking.sql`
- `crates/rentbook-store/src/migrations/mod.rs`
- `crates/rentbook-store/src/lease_tracking_repository.rs`
- `crates/rentbook-store/src/lib.rs`
- `crates/rentbook-store/src/unit_of_work.rs`
- `crates/rentbook-store/tests/held_lease_migration.rs`
- `crates/rentbook-store/tests/ledger_repository.rs` (asserts schema_versions == [1..6] at :184; 0007 adds 7)
- `crates/rentbook-store/tests/lease_repository.rs` (asserts versions == [1..6] at :482; 0007 adds 7)
- `crates/rentbook-core/src/billing/domain/lease_tracking.rs` (value hop: opening balance/tracking start read by the new SQLite mapper (created in phase 0))
- `crates/rentbook-store/tests/unit_of_work_contract.rs` (SqliteHarness implements UnitOfWorkHarness at :46; changes only if the contract cases add a committed_tracking() harness method)

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **An old vault opens with every lease Held, once** (min 8) — crates/rentbook-store/tests/held_lease_migration.rs builds a vault with &migrations()[..5], seeds two leases with raw SQL, unlocks with migrations(), and asserts held_lease_ids() returns exactly those two ids
- **Tracking rows round-trip every value** (min 8) — A store test puts Pending with a positive, a negative (credit) and a zero opening balance and reads each back equal (date, minor amount, currency)
- **Tracking changes are staged and roll back with the run** (min 8) — contract.rs has cases for: a put visible to a later read in the same run; a run that returns Err leaves the committed tracking state unchanged; remove hides a committed record
- **Migration is additive and storage stays in rentbook-store** (min 8) — `git diff --stat` shows crates/rentbook-store/src/migrations/0002_leasing.sql through 0006_property_address.sql unchanged

**Done when** — A SQLite-backed lease tracking store reachable through UnitOfWorkTransaction::rent_posting(), proven by crates/rentbook-store/tests/held_lease_migration.rs (an old 0002–0006 vault opens with every lease Held) and the new contract cases passing for both units of work. Every check under *How to verify* passes its bar.

**Depends on** — Add lease tracking record and held lease rules

**Guards**
- g13: the new table comes only through migration 0007. Row mapping uses fixed text match, 'YYYY-MM-DD' dates and INTEGER minor plus TEXT currency. Ledger save stays append-only, and clearing Held never touches billing_entry.
- g8: all SQL stays inside rentbook-store; core only gains the trait accessor.
- g6: (UoW contract suite, run by cargo test) the new port has in-memory and SQLite implementations plus contract cases (staged read, rollback).
- g11: the migration test uses invented lease data.

**Rollback** — Until a release ships 0007, revert by deleting the SQL file and restoring [Migration; 5]. Once a vault has recorded 0007, undo with a forward migration 0008 that drops billing_lease_tracking. Never edit 0007 in place, and note that an older app build refuses such a vault as SchemaTooNew.

<details><summary>Reference — healer hint</summary>

If existing store tests fail after adding 0007, update the hard-coded schema version lists in tests/ledger_repository.rs and tests/lease_repository.rs to end in 7 rather than loosening them.

</details>

### Phase 3 — Post due rent on unlock and by command

Technical ID: `post-due-rent-on-unlock` · Billing · interface · blast radius medium

**Goal** — Every entry into Unlocked runs post due rent after lease activation, in its own transaction. A failure leaves the vault unlocked with a warning. A new post_due_rent Tauri command runs the same use case and reports how many rent charges it posted.

**Why** — The ledger only fills up if something calls post_due_rent, and today nothing in the app does. Running it on unlock after activation means newly activated leases are billed on the same unlock. Following the h10 activation-warning rule means a posting failure never locks the user out. The manual command lets the user re-run posting and see the count.

**Changes**
- In Session::open (session.rs) add a second store.run after activate_due_leases that calls `let (leases, ledgers, tracking) = tx.rent_posting(); post_due_rent(&RepositoryLeaseTerms(leases), ledgers, tracking, clock)`. A failure here must not roll back activation.
- Add a pure posting_warning(Result<usize, AppError>) -> Option<String> with an id-free message ('Rent could not be posted; use Post rent on the Leases page'). Join it to the existing activation warning text, so Opened keeps its single activation_warning field and its UI mirror unchanged. Unit-test it next to the existing activation_warning tests.
- Create src-tauri/src/commands/billing.rs (register `pub mod billing;` in commands/mod.rs) with `post_due_rent` and a post_due_rent_in(session) helper. It returns a PostRentResultDto { posted: number } and maps errors through the existing CommandError conversion. When the vault is locked it returns Locked. Import the core billing use cases under an alias, `use rentbook_core::billing::application::{self as use_cases, ...}`, and call use_cases::post_due_rent, as commands/leases.rs:6 does, because the command shares the core function's name (Rust E0255 otherwise).
- Register post_due_rent in build.rs COMMANDS, lib.rs generate_handler!, and capabilities/default.json allow-post-due-rent, and bump the commands.rs:671 count from 25 to 26.
- Add post_due_rent to ui/src/ipc/contract.ts (Commands result type and COMMAND_ARG_KEYS with no args).
- Write src-tauri/tests/rent_posting_commands.rs over a TempDir session. Cover: an Active lease with a past term start is billed from term.start on unlock; inv_b2: unlock then post_due_rent reports 0, and post_due_rent twice reports 0 the second time; a locked session refuses with Locked; posting never changes a lease's status (g7).
- Pass `posted (rent charge count)` through `ui/src/ipc/contract.ts`, which drops it today.

**Files / areas**
- `src-tauri/src/session.rs`
- `src-tauri/src/commands/mod.rs`
- `src-tauri/src/commands/billing.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/build.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/rent_posting_commands.rs`
- `ui/src/ipc/contract.ts`
- `src-tauri/tests/leasing_refusals.rs` (active_lease() relocks a 2020 lease; unlock now posts ~80 periods, clashing with post_rent_for's fresh ledger and the 2026-03 change_rent Ok assert)
- `src-tauri/tests/lease_lifecycle_commands.rs` (activate() relocks; unlock posting makes change_rent '2026-04' (line 196) retroactive)

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **Posting rent twice creates exactly one charge, through the app** (min 8) — src-tauri/tests/rent_posting_commands.rs has a test named inv_b2_... that unlocks (posting runs), then calls post_due_rent_in twice and asserts posted is 0 both times
- **A posting failure never locks the user out or undoes activation** (min 8) — In session.rs posting is a separate store.run after activate_due_leases, and its error is turned into text by posting_warning, not returned with ?
- **Posting changes no lease and existing tests keep their intent** (min 8) — rent_posting_commands.rs asserts every lease's displayStatus from list_leases_in is the same before and after unlock posting and after post_due_rent
- **Interface reaches Billing only through the unit of work** (min 8) — session.rs and commands/billing.rs call post_due_rent with the three repositories from tx.rent_posting() and RepositoryLeaseTerms

**Done when** — Unlocking posts due rent and a post_due_rent command reports newly posted charges, proven by src-tauri/tests/rent_posting_commands.rs (including the inv_b2 twice-run case) passing. Every check under *How to verify* passes its bar.

**Depends on** — Store lease tracking records with migration 0007

**Guards**
- g1: post_due_rent is added to build.rs, generate_handler! and capabilities in this phase, and commands.rs:671 goes from 25 to 26.
- g2: contract.ts COMMAND_ARG_KEYS gains post_due_rent in the same phase; the new commands/billing.rs is picked up by the contract.test glob.
- g7: the unlock step only posts charges; a test asserts lease statuses are unchanged.
- g6: (and g5) cargo test/clippy/fmt and ui npm test stay green; no new ErrorKind is needed.
- g3: only ui/src/ipc/contract.ts types change here: no money math, no styles, no inline style.
- g4: only ui/src/ipc/contract.ts types change here: no money math, no styles, no inline style.
- g5: ui typecheck and npm test stay green after the contract.ts change.
- g8: src-tauri calls core use cases through the unit of work only; no SQL.
- g10: no new ErrorKind; ERROR_KINDS unchanged.
- g11: rent_posting_commands.rs uses invented fixtures and names the twice-run test inv_b2_.

<details><summary>Reference — healer hint</summary>

If old src-tauri tests fail after this phase, it is because unlock now posts rent from term.start; move their rent-change months after the posted periods instead of deleting the asserts.

</details>

### Phase 4 — Add tracking start to entry and held rows

Technical ID: `tracking-start-commands` · Billing · interface · blast radius medium

**Goal** — Let draft_lease take an optional tracking start and opening balance, stored as a Pending tracking record in the same transaction. Add a set_tracking_start command for Held leases, show needsTrackingStart on lease rows, and make discard_lease delete the Draft's tracking record.

**Why** — The user must be able to give a pre-existing lease its real starting point, both when entering it and on a lease the migration marked Held. Otherwise posting either skips the lease forever or bills it from term.start. Writing the lease and its tracking record in one store.run keeps both in one SQLite transaction. Deleting the record on discard stops a reused lease id from inheriting a stale opening balance. The edits to commands/leases.rs are interface-layer composition only (draft_lease, discard_lease and list_leases call the Billing port in the same store.run); no Leasing domain or application code changes.

**Changes**
- In commands/leases.rs give draft_lease its own input DraftLeaseTerms { #[serde(flatten)] terms: LeaseTerms, tracking_start: Option<String>, opening_balance: Option<i64> (signed minor units: positive = owed, negative = credit) }. The arg key stays `terms`, and draft_renewal keeps plain LeaseTerms, so renewals take no opening balance. An opening balance without a tracking start is refused as Validation. A tracking start without an opening balance means opening balance 0.
- In draft_lease_in, inside the same store.run, draft through lease_drafting() and then, if a tracking start was given, call record_new_lease_tracking through rent_posting().2 with the lease's term.start and the clock's today.
- In discard_lease_in, inside the same store.run, also call tracking.remove(lease_id) after the Leasing discard.
- In list_leases_in read held_lease_ids() through rent_posting() and add `needs_tracking_start: bool` (camelCase needsTrackingStart) to LeaseRowDto.
- Make parse_date/iso_date pub(super) in leases.rs and import them in billing.rs instead of duplicating them. Add the set_tracking_start(leaseId, trackingStart, openingBalance) command and set_tracking_start_in helper, which reads the lease's term.start and calls core use_cases::set_tracking_start through the aliased billing import (the command shares its name, E0255 otherwise).
- In error.rs append ErrorKinds TrackingStartBeforeTermStart, TrackingStartInFuture and TrackingStartAlreadySet at the end, with id-free messages. Add a billing_refusal mapper for these BillingError variants, so everything else from Billing still maps to the Domain catch-all.
- Register set_tracking_start in build.rs, generate_handler! and capabilities (allow-set-tracking-start), and bump the commands.rs count from 26 to 27.
- Mirror in contract.ts: the set_tracking_start command and its arg keys, the draft_lease terms type with the optional fields, LeaseRow.needsTrackingStart, and the three new ERROR_KINDS in order. Add needsTrackingStart: false to the leaseFixture.ts default row.
- Write src-tauri/tests/tracking_start_commands.rs. Cover: an old vault built with migrations()[..5] in the Session dir opens and list_leases shows needsTrackingStart true; set_tracking_start clears it and a second call is refused TrackingStartAlreadySet (inv_b10); a lease started 2 years ago, drafted with tracking start = the current period's first day and opening balance 0, then signed and activated, posts exactly 1 charge, not ~24; a lease drafted without the fields posts from term.start; before-term-start and future dates are refused; discarding a Draft with a tracking record leaves no record, so a new lease reusing its id has none.
- Pass `needsTrackingStart` through `src-tauri/src/commands/leases.rs`, which drops it today.
- Pass `needsTrackingStart` through `ui/src/ipc/contract.ts`, which drops it today.
- Pass `needsTrackingStart` through `ui/src/screens/leaseFixture.ts`, which drops it today.
- Pass `needsTrackingStart` through `ui/src/screens/PropertiesScreen.test.tsx`, which drops it today.
- Pass `needsTrackingStart` through `ui/src/screens/TenantsScreen.test.tsx`, which drops it today.
- Pass `needsTrackingStart` through `ui/src/screens/leaseDisplay.test.ts`, which drops it today.
- Pass `trackingStart / openingBalance (draft_lease input)` through `ui/src/ipc/contract.ts`, which drops it today.
- Pass `trackingStart / openingBalance (draft_lease input)` through `src-tauri/src/commands/leases.rs`, which drops it today.

**Files / areas**
- `src-tauri/src/commands/leases.rs`
- `src-tauri/src/commands/billing.rs`
- `src-tauri/src/error.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/build.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/tracking_start_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/leaseFixture.ts`
- `src-tauri/tests/lease_lifecycle_commands.rs` (calls draft_lease_in(&session, LeaseTerms{..}); input type changes to DraftLeaseTerms)
- `src-tauri/tests/leasing_refusals.rs` (calls draft_lease_in with LeaseTerms; input type changes)
- `ui/src/screens/PropertiesScreen.test.tsx` (builds LeaseRowDto literal (:433) without needsTrackingStart; typecheck fails)
- `ui/src/screens/TenantsScreen.test.tsx` (builds LeaseRowDto literal (:232) without needsTrackingStart; typecheck fails)
- `ui/src/screens/leaseDisplay.test.ts` (builds LeaseRowDto literal (:45) without needsTrackingStart; typecheck fails)

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **Entered two-year-old lease with opening balance 0 posts no past rent and shows no arrears** (min 8) — src-tauri/tests/tracking_start_commands.rs uses a FixedClock session, drafts a lease with term.start 2 years before today, trackingStart = first day of today's period and openingBalance 0, signs it, locks and unlocks, and asserts the ledger has exactly 1 RentCharge (not ~24) and its OpeningBalance is 0
- **Held rows show and clear; set_tracking_start enforces its rules** (min 8) — An old vault built with migrations()[..5] in the Session dir lists its leases with needsTrackingStart true; a lease drafted afterwards lists false
- **Lease and tracking record are written and removed together** (min 8) — Drafting with a trackingStart before term.start is refused and leaves no new Draft lease (list_leases_in count unchanged)
- **New Billing refusals mapped; all others stay redacted** (min 8) — error.rs appends TrackingStartBeforeTermStart, TrackingStartInFuture and TrackingStartAlreadySet after RenewalStartsInPast, and a billing_refusal mapper handles only those

**Done when** — Tracking start and opening balance can be set at lease entry and on Held leases through Tauri commands, proven by src-tauri/tests/tracking_start_commands.rs passing. Every check under *How to verify* passes its bar.

**Depends on** — Post due rent on unlock and by command

**Guards**
- g1: set_tracking_start is added in build.rs, generate_handler! and capabilities in this phase, and commands.rs:671 goes from 26 to 27.
- g2: contract.ts mirrors the new command args and appends the three ERROR_KINDS in the same order as error.rs.
- g10: the new ErrorKinds are appended at the end with id-free messages, and other Billing errors still go to the redacted Domain catch-all.
- g8: src-tauri reaches held status only through the Billing port, never through SQL.
- g11: tests use invented fixtures and reuse the inv_b10_ name for the set-once rule.
- g3: only ui/src/ipc/contract.ts types change here: no money math, no styles, no inline style.
- g4: only ui/src/ipc/contract.ts types change here: no money math, no styles, no inline style.
- g5: ui typecheck and npm test stay green after contract.ts and leaseFixture.ts change.

<details><summary>Reference — healer hint</summary>

If trackingStart seems ignored from the UI, add #[serde(rename_all = "camelCase")] to the DraftLeaseTerms wrapper and prove it with a serde_json deserialize test.

</details>

### Phase 5 — Show tracking start and Post rent on Leases

Technical ID: `tracking-start-ui` · Billing · interface · blast radius medium

**Goal** — On the Leases page, the Draft lease panel takes an optional tracking start and opening balance (owed or credit). A Held lease row shows a 'Needs tracking start' badge and a 'Set tracking start' button that opens a page-owned panel. A 'Post rent' button in the page body reports how many charges were posted.

**Why** — The commands from the previous phases need screens before the user can use them. LeasesScreen.tsx is 606 lines with the draft form inline, so the draft form is moved into its own file before it grows. The tracking-start fields are one shared component used by both panels. The PageHeader already holds '+ Draft lease', so Post rent goes in the page body.

**Changes**
- Move the inline DraftForm (LeasesScreen.tsx:491-606) into DraftLeaseForm.tsx with no change in behaviour. Then add optional 'Tracking start' (date) and 'Opening balance' fields with an Owed/Credit choice. Parse the amount with the existing money.ts toMinorUnits and negate it for Credit; this is input parsing only, not money math. Send the fields only when filled.
- Create TrackingStartForm.tsx, which exports the shared TrackingStartFields used by DraftLeaseForm and a panel form that calls set_tracking_start. Add a 'setTrackingStart' kind to the LeasesScreen Panel union, opened from a LeaseRow button shown only when row.needsTrackingStart, rendered through <SlideOver> and submitPanel like the h14 panels.
- Show a 'Needs tracking start' pill on Held rows using the existing pill component classes, plus small layout rules in styles/screens/leases.css. No inline style props.
- Create PostRentButton.tsx, which calls post_due_rent and shows 'Posted N rent charges' (or the refusal message). Mount it in the LeasesScreen body near the filter bar.
- Write TrackingStartPanels.test.tsx (invoke mocked through the call prop): draft_lease is sent with trackingStart/openingBalance including a negative credit; the badge and button appear only on needsTrackingStart rows; set_tracking_start is called and the panel shows a TrackingStartAlreadySet refusal. Write PostRentButton.test.tsx for the count message. Keep the existing LeasesScreen.test.tsx draft tests passing, adjusting only selectors moved by the extraction.
- Pass `needsTrackingStart` through `ui/src/screens/LeasesScreen.tsx`, which drops it today.

**Files / areas**
- `ui/src/screens/DraftLeaseForm.tsx`
- `ui/src/screens/TrackingStartForm.tsx`
- `ui/src/screens/PostRentButton.tsx`
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/TrackingStartPanels.test.tsx`
- `ui/src/screens/PostRentButton.test.tsx`
- `ui/src/screens/LeasesScreen.test.tsx`
- `ui/src/styles/screens/leases.css`

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **Draft form sends tracking fields exactly as typed** (min 8) — TrackingStartPanels.test.tsx asserts the draft_lease call's terms has trackingStart and openingBalance 50000 for '500' Owed, -50000 for '500' Credit, and 0 for '0'
- **Held rows get the badge and the Set tracking start panel** (min 8) — A test renders one row with needsTrackingStart true and one false and finds the pill and button only in the first row
- **Post rent shows only what Rust returns** (min 8) — PostRentButton.test.tsx mocks post_due_rent to {posted: 3} and finds 'Posted 3 rent charges'; with {posted: 0} it shows the 0 count
- **UI stays a thin display layer under the CSP** (min 7) — grep finds no `style=` or `<style` in DraftLeaseForm.tsx, TrackingStartForm.tsx or PostRentButton.tsx

**Done when** — The Leases page lets the user enter or set a tracking start and run Post rent, proven by ui/src/screens/TrackingStartPanels.test.tsx and PostRentButton.test.tsx passing under npm test. Every check under *How to verify* passes its bar.

**Depends on** — Add tracking start to entry and held rows

**Guards**
- g3: the UI only parses typed text into minor units and shows the count Rust returns; it computes no balances or dates.
- g4: no <style> tags or inline style=; new rules go in the existing per-screen styles/screens/leases.css (stays well under 400 lines).
- g5: typecheck, vitest and build pass; tests mock invoke and use no WebDriver.
- g2: no command or ErrorKind changes in this phase.

<details><summary>Reference — healer hint</summary>

If the extracted DraftLeaseForm breaks existing draft tests, keep the same labels and form name ('Draft lease') so only moved selectors change, and fix Credit by negating the minor-unit number, not the text.

</details>

### Phase 6 — Add payment preview and record commands

Technical ID: `payment-commands` · Billing · cross-cutting · blast radius medium

**Goal** — Add core preview_payment and record_lease_payment in lease_account.rs (including the Held and Draft/Signed refusals) and expose them as the preview_payment and record_payment Tauri commands with their ErrorKinds, mirrored in contract.ts. The preview is the same record_payment run on a cloned ledger, so the preview equals what is saved.

**Why** — Recording a payment needs an allocation preview that cannot drift from the real allocation; running LeaseLedger::record_payment on a clone guarantees that (one allocation path, h3). The not-billed-yet rule is a Billing rule, so it is checked in core through LeaseTermsQuery, as post_due_rent already does. This is the commands half of the old record-payment-slice, split off the UI the same way tracking-start-commands and tracking-start-ui are, so each step fits the small-slice limits.

**Changes**
- In lease_account.rs add preview_payment(terms: &dyn LeaseTermsQuery, ledgers, tracking, lease_id, date, amount, today) -> PaymentSplit { allocations: Vec<{charge_id, period: Option<RentPeriod>, amount}>, credit: Money }. Before loading any ledger it refuses a Held lease with LeaseNeedsTrackingStart and a lease that terms.leases_to_post(today) does not list (Draft or Signed) with LeaseNotBilledYet (variant added in billing-lease-tracking-core). It then loads the ledger (or a new one in the amount's currency), applies any Pending opening balance with apply_pending_opening_balance, clones the ledger, calls record_payment on the clone, and reads the allocation records appended after the original allocations().len(), keeping only applied ones (Released records are filtered out), plus unallocated(new_id). period is None when the charge is a positive OpeningBalance.
- Add record_lease_payment(terms, ledgers, tracking, lease_id, date, amount, payer, today) in the same module and declare the module in billing/application/mod.rs. It runs the same checks and steps on the real ledger, saves it, removes the tracking record if a Pending opening balance was applied, and returns the PaymentSplit actually saved. Other refusals come from the ledger: DatedBeforeOpeningBalance (before tracking start), NonPositivePayment and CurrencyMismatch.
- Core unit tests in lease_account.rs cover preview == saved for a ledger with an OpeningBalance, charges and a partial payment (the allocation against a positive OpeningBalance has period None); the Held refusal; the LeaseNotBilledYet refusal on a Draft lease with nothing written; the currency mismatch; and a payment on a Pending lease leaving the OpeningBalance as entry 1 and the Payment as entry 2 with the record removed.
- In commands/billing.rs add preview_payment(leaseId, amount, date) and record_payment(leaseId, amount, date, paidBy) (paidBy maps to the existing payer field), with DTOs. Call the core functions through the existing `use_cases` alias (preview_payment shares the core name, E0255 otherwise). They build Money in the installation currency, use parse_date/iso_date, and run in store.run through rent_posting(), passing RepositoryLeaseTerms(leases) and the session clock's today.
- Append ErrorKinds LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment and LeaseNotBilledYet, in that order, to error.rs and extend billing_refusal to map each from its BillingError variant. CurrencyMismatch and any other BillingError still map to Domain.
- Register the two commands in build.rs, generate_handler! and capabilities, and bump the commands.rs count from 27 to 29.
- Mirror the two commands, their arg keys, the PaymentSplit DTO ({ allocations: { chargeId, period: string | null, amount }[], credit }) and the four new ERROR_KINDS, in the same order, in contract.ts.
- Write src-tauri/tests/payment_commands.rs. Cover: preview then record give identical allocations, oldest charge first, with the remainder as Credit; a preview leaves the stored ledger and a Pending record unchanged; a Held lease is refused; a Draft is refused with LeaseNotBilledYet and no ledger is created, and after discarding the Draft a new lease reusing its id is still refused with nothing inherited; a payment before the tracking start is refused; amount 0 is refused; the handoff: open an old vault built with migrations()[..5] holding an Active lease, call set_tracking_start (record becomes Pending), call record_payment before post_due_rent, assert through tx.rent_posting() that the OpeningBalance is entry 1 and the Payment entry 2, then post_due_rent_in succeeds with exactly one OpeningBalance.
- Name the new rule INV-B12 (no payment is recorded or previewed on a Held lease or a lease not yet billed, i.e. Draft or Signed) and name its core refusal tests inv_b12_held_lease_refuses_payment and inv_b12_unbilled_lease_refuses_payment.

**Files / areas**
- `crates/rentbook-core/src/billing/application/lease_account.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `src-tauri/src/commands/billing.rs`
- `src-tauri/src/error.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/build.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/payment_commands.rs`
- `ui/src/ipc/contract.ts`

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **Preview equals what is saved and saves nothing** (min 8) — src-tauri/tests/payment_commands.rs asserts the allocations and credit returned by preview_payment equal those returned by record_payment for the same lease, amount and date, with the oldest charge allocated first and the remainder returned as credit
- **Payment refusals are typed, decided in core, early and id-free** (min 8) — payment_commands.rs: a Held lease gives ErrorKind LeaseNeedsTrackingStart; a Draft lease and a Signed lease give LeaseNotBilledYet and no ledger exists for that lease afterwards
- **A payment before posting hands the opening balance off once** (min 8) — payment_commands.rs opens an old vault built with migrations()[..5] holding an Active lease (Held after migration 0007), calls set_tracking_start so its record becomes Pending, calls record_payment before any posting, and asserts through tx.rent_posting() that ledger entry 1 is the OpeningBalance, entry 2 the Payment, and the tracking record is gone
- **PaymentSplit lists only applied allocations with nullable period** (min 8) — lease_account.rs reads only the allocation records appended after the original allocations().len() and keeps only AllocationKind::Applied ones (grep shows a match or filter on Applied/Released there)
- **Core lease account uses only ports; the command only adapts** (min 8) — grep '^use' crates/rentbook-core/src/billing/application/lease_account.rs shows only crate::, super::, time and thiserror imports (no rusqlite, tauri, serde or rentbook_store)

**Done when** — Payments can be previewed and recorded through the preview_payment and record_payment Tauri commands, with the core-computed preview equal to what is saved, proven by src-tauri/tests/payment_commands.rs (preview == saved, refusals, Pending handoff) and the lease_account.rs core tests passing. Every check under *How to verify* passes its bar.

**Depends on** — Add tracking start to entry and held rows

**Guards**
- g1: preview_payment and record_payment are added in build.rs, generate_handler! and capabilities, and commands.rs:671 goes from 27 to 29 in this phase.
- g2: contract.ts mirrors the two commands' arg keys, the PaymentSplit DTO (period nullable) and the appended ERROR_KINDS in the same phase.
- g3: the split and credit are computed only in rentbook-core; contract.ts only carries them.
- g5: ui typecheck and npm test stay green after the contract.ts change.
- g8: core module uses only ports and LeaseTermsQuery; no SQL outside rentbook-store; no new core deps.
- g10: four ErrorKinds are appended at the end, after the tracking-start kinds, in this exact order: LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment, LeaseNotBilledYet; each has an id-free message, and ERROR_KINDS in contract.ts mirrors the same order. They are first shown by the Record payment panel in the next phase, the same commands-then-UI timing tracking-start-commands uses for its three kinds.
- g11: tests use invented fixtures; the new payment-refusal rule gets id INV-B12 (next free id per decisions h17) with inv_b12_ core tests, and tests of existing invariants (oldest-first allocation, INV-B10 first entry) reuse their INV ids.
- g13: recording a payment only appends ledger entries and allocations.

<details><summary>Reference — healer hint</summary>

If a Draft payment writes anything or the post-payment unlock fails with OpeningBalanceNotFirst, move the leases_to_post check before the ledger load and remove the Pending record in the same store.run as the ledger save; if the split shows stray rows, slice allocations from the original len() and keep only Applied.

</details>

### Phase 7 — Add Record payment panel on Leases

Technical ID: `record-payment-panel` · Billing · interface · blast radius small

**Goal** — Add the page-owned Record payment panel on the Leases page: Amount, Date and optional 'Paid by', a 'Preview allocation' list shown exactly as preview_payment returns it, Save through record_payment, typed refusals shown in the panel, and a row button only on Active or Ended rows that do not need a tracking start.

**Why** — The payment commands need a screen before the user can use them. This is the UI half of the old record-payment-slice, matching the tracking-start-ui step. The form lives in its own file so LeasesScreen.tsx gains only a Panel kind, a button and a SlideOver mount. Its stylesheet is named ledger.css because horizon 18's ledger view extends it.

**Changes**
- Create RecordPaymentForm.tsx with Amount, Date and optional 'Paid by' fields. A 'Preview allocation' action calls preview_payment and lists each charge period with the amount applied plus 'Left as credit'. Save calls record_payment. Refusals (LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment, LeaseNotBilledYet) show in the panel. Editing a field clears the shown preview. An allocation whose period is null (a positive opening balance) is labelled 'Opening balance'.
- Add a 'recordPayment' kind to the LeasesScreen Panel union, opened from a new LeaseRow 'Record payment' button and rendered through <SlideOver>. Show the button only on Active or Ended rows that are not needsTrackingStart (hide on Draft and Signed).
- On a successful record_payment, close the panel and reload list_leases through the existing LeasesScreen submitPanel path (as draft_lease and end_lease do). The close-and-refresh and row-button visibility tests render LeasesScreen inside RecordPaymentForm.test.tsx.
- Create styles/screens/ledger.css for the preview list and import it in styles/index.css.
- Write RecordPaymentForm.test.tsx: the preview shows the mocked split; save sends paidBy; each refusal is shown; editing clears the preview; the 'Record payment' button shows only on Active/Ended rows that are not needsTrackingStart. An allocation with period null shows as 'Opening balance'.

**Files / areas**
- `ui/src/screens/RecordPaymentForm.tsx`
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/RecordPaymentForm.test.tsx`
- `ui/src/styles/screens/ledger.css`
- `ui/src/styles/index.css`

**How to verify** (each check has a minimum score; full criteria and failure examples are in the JSON roadmap)
- **Record payment previews from Rust and never shows a stale preview** (min 8) — ui/src/screens/RecordPaymentForm.test.tsx clicks 'Preview allocation' and asserts preview_payment was invoked with {leaseId, amount, date}, amount in minor units, and that each mocked period, its amount and the 'Left as credit' value appear formatted with formatMinor
- **The UI formats the core split and does no money math** (min 8) — grep in ui/src/screens/RecordPaymentForm.tsx finds no +, -, reduce or Math. applied to allocation amounts or credit; the only money conversion is toMinorUnits on the typed amount and formatMinor on returned values
- **Each payment refusal is shown in the open panel** (min 8) — RecordPaymentForm.test.tsx mocks LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment and LeaseNotBilledYet refusals and asserts each is shown as an alert inside the 'Record payment' dialog
- **Record payment row action follows lease status and the CSP** (min 8) — A test shows 'Record payment' on Active and Ended rows with needsTrackingStart false, and not on Draft, Signed, Cancelled or needsTrackingStart rows (the Leases filter groups Cancelled with Ended, so the button must not reuse that filter)

**Done when** — A payment can be previewed and recorded from the Leases page, with the preview shown exactly as returned and cleared on any edit, proven by ui/src/screens/RecordPaymentForm.test.tsx passing under npm test. Every check under *How to verify* passes its bar.

**Depends on** — Add payment preview and record commands, Show tracking start and Post rent on Leases

**Guards**
- g2: no command or ErrorKind changes in this phase; it uses the contract.ts types added by payment-commands.
- g3: the preview split and credit come from Rust and are only formatted with formatMinor; the UI only parses the typed amount into minor units.
- g4: preview list styles go in a new per-screen styles/screens/ledger.css imported from index.css; no inline style= or <style>.
- g5: typecheck, vitest with invoke mocked, and build pass after the panel changes.
- g10: this panel is the first screen to show the four payment ErrorKinds appended in payment-commands.

<details><summary>Reference — healer hint</summary>

If the preview test fails after edits, clear the stored preview in every field's onChange; if the row test fails on Cancelled, gate the button on displayStatus === 'Active' || displayStatus === 'Ended' (not the Ended filter) and !needsTrackingStart.

</details>

## Discovery findings

| Area | Finding | Implication |
|---|---|---|
| needs: LeaseLedger money API | present — crates/rentbook-core/src/billing/domain/lease_ledger.rs: new(lease_id, currency) :37; restore(parts) :50; post_opening_balance(&mut self, date: Date, amount: Money, note: Option<String>) -> Result<LedgerEntryId,_> :137 (refused with OpeningBalanceNotFirst if any entry exists); post_rent_charge(period, date, amount) -> PostOutcome{Posted(id)/AlreadyPosted} :156; record_payment(date, amount: Money (positive), payer: Option<String>) -> LedgerEntryId :180; outstanding(charge_id) :92; unallocated(credit_id) :97; credit() :102; open_charges() -> Vec<OpenCharge{charge_id,period,outstanding}> :108; total_outstanding() :113; tracking_start() -> Option<Date> = date of first entry if it is OpeningBalance :119; entries() :78; allocations() :87; balance() :83. | No new ledger rules needed for OB/charge/payment; the app layer only wires these. Ledger view DTO can be built entirely from entries()+allocations()+outstanding()/credit()/total_outstanding(). |
| needs: allocation preview (dry run) | missing as a method, but trivially possible — LeaseLedger derives Clone (:27) and record_payment is pure in-memory (append_and_settle :402, prepare :410 checks currency and DatedBeforeOpeningBalance). Cloning, calling record_payment on the clone, and reading the allocations appended after the original allocations().len() plus unallocated(new_id) gives the exact split. No preview fn/type exists in core today. | Add a core Billing application fn (e.g. preview_payment) that clones the ledger and runs record_payment, returning allocations + remainder; the save path must use the same record_payment so preview == saved (h3 one-path). |
| conflict: payment note vs payer | record_payment takes `payer: Option<String>`, not a note (lease_ledger.rs:180-195); LedgerEntry has separate note and payer fields (ledger_entry.rs:18-28) and replay re-passes stored.payer (:298). The task's 'optional note' has no slot on Payment. | Plan must decide: map the panel's note to payer (no core change) or extend record_payment+replay with a note (core change, restore replay must stay consistent). Recommend deciding explicitly in PLAN. |
| needs: core refusals for payment | present partially — payment before tracking start: BillingError::DatedBeforeOpeningBalance (errors.rs, raised in prepare via ensure_not_before_opening_balance); other currency: MoneyError::CurrencyMismatch via ensure_ledger_currency (lease_ledger.rs ~420); non-positive: NonPositivePayment. A lease without an OpeningBalance has no date floor (a payment before term.start is accepted). No 'held lease' refusal exists anywhere. | Held-lease refusal must be added in the record-payment use case. Currency mismatch is unreachable from the app if the command builds Money in the installation currency (as change_rent_in does, commands/leases.rs:257-259); test it at core level or via an internal path. |
| needs: post_due_rent | present — billing/application/rent_poster.rs:11 `pub fn post_due_rent(terms: &dyn LeaseTermsQuery, ledgers: &mut dyn LeaseLedgerRepository, clock: &dyn Clock) -> Result<usize, AppError>` returns count newly posted; iterates terms.leases_to_post(today); creates LeaseLedger::new on first post (:18-20); reads tracking start from ledger.tracking_start() (:21) and skips periods with first_day < start (:23); saves every listed ledger even if nothing posted (:31). Tests already cover twice-run=0 (:170) and 2-years-ago OB 0 (:183) and mid-month start (:197). | Reuse as-is for posting; the held-lease skip must be added either to the terms query or to post_due_rent via a Billing-owned port. Note it saves an empty ledger header for every Active lease on first run — an empty ledger can then no longer distinguish 'fresh' from 'held' (supports the flag approach). |
| needs: LeaseTermsQuery | present — leasing/application/lease_terms_query.rs:28; leases_to_post lists Active leases and Ended leases with actual_end (is_postable :60-66); Draft/Signed never listed. LeaseToPost{lease_id,currency,due_day,rents:Vec<(RentPeriod,Money)>} :12. Lease::billable_periods (lease.rs:294) starts at the first rent-schedule period and explicitly leaves the opening-balance cutoff to Billing (doc comment lease.rs:292-293). | Held leases of any status flow through leases_to_post today; skipping must be added. Ended held leases will post back to actual_end once a tracking start is set (risk noted in analysis) — needs a test. |
| needs: app-level post use case / wiring | missing — post_due_rent is not called anywhere in src-tauri (grep of src-tauri/src finds no post_due_rent, record_payment, open_charges or ledger reads besides LedgerLastPostedRentPeriod in change_rent_in). No unit-of-work-wrapping use case exists; tests call it via `tx.parts()` + RepositoryLeaseTerms(leases) (rent_poster.rs:129-136). | Plan must add the session/unlock call and a post_due_rent command: store.run(/tx/ { let (l, g) = tx.parts(); post_due_rent(&RepositoryLeaseTerms(l), g, clock) }, &[]). |
| needs: Lease field for tracking start / opening balance | missing — Lease/LeaseParts/NewLease (lease.rs:12-51) have no tracking_start, opening balance or held field; leasing_lease table has none either. The only reference is the doc comment at lease.rs:292-293 saying Billing applies the cutoff. | Option (b) 'pending values on Lease' would add Billing data to Leasing, against h2 (Billing owns tracking start, read from ledger). Option (a) (ledger at entry) or a Billing-owned pending/held table are the h2-consistent choices. |
| conflict: ledger at draft time vs discard_lease + id reuse | discard_lease (use_cases.rs:105-119) only calls leases.remove; LeaseLedgerRepository has no remove (ports.rs:12-18) and SQLite ledger save is append-only (ledger_repository.rs:205-245); billing_ledger has no FK to leasing_lease (h7). SqliteLeaseRepository::next_id = MAX(id)+1 over leasing_lease, with highest_removed kept only per repository instance i.e. per transaction (lease_repository.rs:39-41, 279-305). So discarding the highest-id Draft frees its id for the NEXT command, and a new lease would inherit the orphaned ledger with its OpeningBalance. | If option (a) is chosen the plan must either: make discard also delete the ledger (new Billing port method + non-append-only delete, breaking the h7 rule), or make next_id also consider billing_ledger ids, or refuse to create a ledger until Signed/first post. Option (b) with a Billing-owned pending row needs the same cleanup on discard. This must be an explicit PLAN decision. |
| conflict: UoW accessor for draft + opening balance | UnitOfWorkTransaction::lease_drafting() returns (&mut LeaseRepository, &PropertyRepository, &TenantRepository) with no ledger access (core application/unit_of_work.rs:44-51; store unit_of_work.rs:88-97); parts() returns (leases, ledgers) without properties/tenants. h10 decision: grow through separate accessors, not by widening parts(). | Drafting with an opening balance in one transaction needs either two sequential borrows inside the same run closure (draft via lease_drafting, then OB via parts().1 — works since both are in one tx) or a new accessor; the plan should use the sequential approach to avoid trait changes, and must update both InMemory and Sqlite UoW plus the contract suite if an accessor is added. |
| needs: store schema | present — 0002 leasing_lease(id, unit_id, term_start, term_end, due_day, deposit_minor, deposit_currency, status, end_reason, actual_end, renewed_from_id); 0003 billing_ledger(lease_id PK, currency) + billing_entry(lease_id, entry_id, type, amount_minor, currency, period, date, note, payer, reverses_entry_id) with unique one_rent_charge_per_period + billing_allocation. Migrations registered in a fixed array `static MIGRATIONS: [Migration; 5]` (migrations/mod.rs). | 0007 = new file 0007_*.sql + bump array to [Migration; 6] with Migration::new(7, include_str!(...)). A held flag fits a Billing-owned table (e.g. billing_held_lease(lease_id) populated by INSERT … SELECT id FROM leasing_lease) so Leasing stays clean; ALTER TABLE ADD COLUMN … DEFAULT 0 + UPDATE … =1 mirrors 0006's needs_review precedent. |
| needs: old-schema vault test pattern | present — crates/rentbook-store/tests/address_migration.rs builds a vault with confirm_setup_with(&pending, words, &migrations()[..BEFORE_ADDRESS_MIGRATION]), seeds old shape with raw SQL via vault.connection(), then unlock_with_password_with(dir, PASSWORD, migrations()) and checks schema_migrations count (times_recorded) and re-unlock idempotence; also covers imported older export (import_with_password_with). | Copy this pattern with migrations()[..5] (0002–0006) for the held-lease migration test. Seeding must be raw SQL, since post-0007 repositories may write the new shape. Also test the imported-export path, as INV-S17 did. |
| needs: app-level old-vault test | unknown/feasible — src-tauri dev-deps are only serde_json and tempfile (src-tauri/Cargo.toml); rusqlite is not a direct dep, but rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params::insecure_for_tests} are reachable and UnlockedVault::connection() exposes an inherent execute. Session::unlock_with_password always uses the full rentbook_store::migrations() (session.rs:142-146). | To prove 'old vault opens and lists leases as needing tracking start' via list_leases_in, build the old vault in the Session's dir with vault fns + migrations()[..5], lock, then Session::unlock_with_password. Adding rusqlite as a pinned (=0.43.0) dev-dep is optional; otherwise use tuple params. |
| needs: unlock hook (h10 pattern) | present — Session::open (session.rs:268-275) runs activate_due_leases in its own store.run and maps failure/skips to Opened{activation_warning} (:277-290, :328-337); every Unlocked entry (confirm_setup :129, unlock_with_password :139, set_new_password :164) goes through open(). Opened has one field activation_warning (:44-48) mirrored in ui contract.ts:64-66. | Add posting as a second, separate store.run after activation inside open(), so a posting failure does not roll back activation; either merge into activation_warning text or add a new Opened field (e.g. postingWarning) which must be mirrored in contract.ts Opened and in App/ShellScreen display. Existing test opened_cleanly() (commands.rs:95) builds Opened literally and will need updating if a field is added. |
| needs: Tauri DTOs | present — LeaseRowDto (commands/leases.rs:33-48: id, unitId, tenantIds, start, end, currentRent, currency, dueDay, deposit, displayStatus, isHoldover, renewalStart, renewalEnd, hasPendingRenewal); LeaseTerms input (:54-62: unitId, tenantIds, start, end, rent, dueDay, deposit); draft_lease(terms) :75; draft_in builds NewLease in installation currency (:274-302). parse_date/iso_date helpers are private to leases.rs (:353-381). | Add optional trackingStart/openingBalance to LeaseTerms (serde Option fields) — note LeaseTerms is also used by draft_renewal (renewals should not take an OB); add needsTrackingStart to LeaseRowDto. Put new ledger/payment commands in a new commands/billing.rs (or ledger.rs) and move/share parse_date/iso_date instead of duplicating. |
| needs: existing ledger read model | missing in app — no ledger/payment DTO or command in src-tauri or ui (grep for ledger/payment/balance/credit in ui/src finds nothing). Core has arrears() (billing/application/arrears.rs:31, ArrearsRow/OverdueCharge) and overview_summary, neither exposed with money figures. | Ledger view needs a new core read fn (entries + per-charge outstanding + total outstanding + credit) and a new DTO/command; follow overview.rs style (plain fn over ports + today). |
| guard g1: command count | commands.rs:671 asserts declared.len() == 25; build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json allow-* must match. | Each new command (e.g. post_due_rent, set_tracking_start, preview_payment, record_payment, get_lease_ledger) must be added in all three places and the 25 bumped by the exact number in the same phase. |
| guard g2: contract mirror | ui/src/ipc/contract.test.ts reads lib.rs, error.rs, session.rs and every src-tauri/src/commands/*.rs via import.meta.glob; rustArgKeys parses `pub (async )?fn <cmd>(` params (skipping State<) and camelCases them; COMMAND_ARG_KEYS must equal them; ERROR_KINDS must equal ErrorKind order. | Every new command/arg and ErrorKind must land in contract.ts (Commands, COMMAND_ARG_KEYS, ERROR_KINDS) in the same phase as the Rust change, or npm test fails. A new commands/billing.rs is picked up automatically by the glob. |
| guard g10: ErrorKinds | ErrorKind enum (error.rs:8-51) ends at RenewalStartsInPast; From<AppError> maps every AppError::Billing(_) and Period(_) to the Domain catch-all 'the change breaks one of the rules…' (error.rs:159-161). No Billing-specific kinds exist. | Append new kinds at the end (e.g. LeaseHeld/NeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment, TrackingStartAlreadySet, TrackingStartInFuture/BeforeTermStart) with id-free messages; add a billing_refusal mapper for BillingError like leasing_refusal; mirror in ERROR_KINDS. |
| guard g3: UI does no money math | ui/src/screens/money.ts has formatMinor (handles negatives) and minorToInput/toMinorUnits; toMinorUnits regex /^(\d+)(?:\.(\d{1,2}))?$/ rejects negative input. | Opening balance can be negative (credit): add a signed parser or an owed/credit choice in the form; parsing text into minor units is allowed, but the preview split, outstanding and credit must come from Rust. |
| guard g11: INV ids | INV-B1..B10 are all defined in the spec and INV-B1–B4, B9, B10 tests exist (e.g. inv_b10_opening_balance_must_be_first_entry, inv_b2_repeated_rent_poster_runs_never_double_charge). The spec lists no INV-B11+. The next free leasing id is INV-L19. | New tests: re-use inv_b2_/inv_b10_ names for the posting-twice and set-once rules. If held-lease skipping or 'tracking start not in future' become invariants, allocate a new id explicitly (e.g. INV-B11 or INV-L19) and record it in decisions. |
| guard g13: migration + append-only | Ledger save writes the billing_ledger header on first save, then only appends rows; a diverging history is refused as Storage (ledger_repository.rs:205-233). h11: restore never checks save-time rules. | A held flag must not be added to LeaseLedger restore checks (old vaults must load). Clearing a held flag is a non-ledger write (DELETE/UPDATE on a separate table/column) and must not touch billing_entry rows. |
| guard g7: no auto-end | activate_due_leases never ends a lease except a renewal predecessor (lease_activator.rs:14-18). post_due_rent only reads leases. | The unlock posting step must only post charges; add no status changes. |
| guard g8: SQL only in store | Only rentbook-store touches SQL; rentbook-core deps are thiserror and time. | Held status must reach core through a port (e.g. a Billing-owned HeldLeases/TrackingStatus port that SqliteTransaction and InMemoryUnitOfWork implement), not by src-tauri querying SQL. |
| guard missing: UoW contract suite | Every unit of work must pass the shared suite in crates/rentbook-core/src/application/contract.rs (unit_of_work_contract! macro over UnitOfWorkHarness, behind the test-support feature; run by rentbook-store tests/unit_of_work_contract.rs). The guards file does not list it. | Any new store/port added to UnitOfWorkTransaction (e.g. held-lease marker) needs in-memory + SQLite implementations and new contract cases (staged read, rollback on failure). |
| guard missing: page-owned panels | h13/h14 decisions: each page owns its slide-over state; ShellScreen passes only openRequest from the single PageHeader action (ShellScreen.tsx:11-15, 33-36; PageHeader supports one `action`). Leases panels are a `Panel` union (LeasesScreen.tsx:52-56) opened from LeaseRow callbacks, all rendered via <SlideOver title refusal onClose> and submitPanel (:143-156). | Record payment / Set tracking start / Ledger should be new Panel kinds opened from row buttons. The manual 'Post rent' trigger cannot use PageHeader (Leases already has '+ Draft lease'), so it goes in the LeasesScreen body (e.g. near the filter bar) or PageHeader must grow a second action. |
| size: files near/over limit | Line counts: ui LeasesScreen.tsx 606 (DraftForm inline :491-606), LeasesScreen.test.tsx 510, commands/leases.rs 429, session.rs 421, src-tauri/tests/commands.rs 1739, lease_ledger.rs 2189 (mostly tests), use_cases.rs 1036, lease.rs 1437. Precedent split files exist: ChangeRentForm.tsx/EndLeaseForm.tsx/RenewForm.tsx + LeaseLifecyclePanels.test.tsx; src-tauri/tests/lease_lifecycle_commands.rs and leasing_refusals.rs. | Put new UI into separate files (RecordPaymentForm.tsx, LedgerPanel.tsx, TrackingStartForm.tsx, maybe extract DraftForm) with their own test files. Put new Rust tests in new files such as src-tauri/tests/rent_posting_commands.rs and payment_commands.rs, not commands.rs (only the count line changes there). Put new commands in a new commands module and new core use cases in billing/application/*.rs, not lease_ledger.rs or use_cases.rs. |
| needs: tracking start rules | missing — no rule that refuses a tracking start before term.start or in the future. post_due_rent only skips periods before the tracking start, and billable_periods never goes before the first schedule period. A positive OB sorts under the month that contains trackingStart-1 (allocation.rs sort_period; h3 decision). | The new set-tracking-start / draft-with-OB use case must check that term.start <= trackingStart <= today, and that the ledger is empty (OpeningBalanceNotFirst already enforces this, INV-B10). Add typed errors and ErrorKinds for these. |
| needs: Leasing↔Billing read ports (h2) | present — Leasing reads Billing only through Billing-owned ports such as LastPostedRentPeriodQuery/LedgerLastPostedRentPeriod (billing/application/last_posted_rent_period.rs:11), used by change_rent (use_cases.rs:121-141). Billing reads Leasing through LeaseTermsQuery. | To show 'needs tracking start' on lease rows, list_leases_in should read a Billing-owned query (held ids) in the app layer, or the row DTO is built from both ports. Do not add the flag to Lease. |
| needs: UI test harness | present — Vitest with invoke mocked through the `call` prop (Call type in ipc/invoke.ts). Fixtures are in screens/leaseFixture.ts. Existing tests: LeasesScreen.test.tsx, LeaseLifecyclePanels.test.tsx, SlideOver.test.tsx, ShellScreen.test.tsx, App.test.tsx, contract.test.ts. | Extend leaseFixture with needsTrackingStart and add new panel tests in a new test file. The LeaseRowDto shape change will break fixture typing until the fixture is updated in the same phase. |
| needs: activation then posting order | present — activation runs in its own transaction in Session::activate_due_leases (session.rs:277-290), and skipped leases stay Signed. Signed leases are never posted (is_postable). | Run posting after activation in a second run so newly activated leases post on the same unlock. A skipped lease naturally posts nothing. Tests: unlocking twice posts once (INV-B2), and a posting failure keeps the session Unlocked and returns a warning. |

## Repo guards this plan works under

| Id | Enforces | Defined in |
|---|---|---|
| g1 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (allow-<kebab>); commands.rs:671 asserts declared.len() == 25, so each new command bumps that count. | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json |
| g2 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals generate_handler! names and pub fn arg names in src-tauri/src/commands/*.rs; ERROR_KINDS equals ErrorKind order; currencies and countries match Rust. | ui/src/ipc/contract.test.ts |
| g3 | UI never computes balances, allocations, dates, rent or touches keys — it displays what Rust returns; no Tauri plugins; capabilities minimal. | docs/adr/0001-tauri-rust-core.md; decisions.md (h1) |
| g4 | Strict CSP: no <style> tags or inline style= props (one accepted exception OverviewScreen.tsx occupancy bar), no remote fonts/icons/URLs. | src-tauri/tauri.conf.json |
| g5 | npm run typecheck, npm test (vitest, invoke mocked) and npm run build pass; no WebDriver. | ui/package.json; decisions.md (h9) |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. | Cargo.toml workspace; vision.md |
| g7 | Leases never end automatically; no expire job (posting on unlock must not end leases). | docs/adr/0002-leases-never-end-automatically.md |
| g8 | #![forbid(unsafe_code)] in every crate; rentbook-core normal deps only thiserror and time; only rentbook-store touches SQL. | crates/*/src/lib.rs; decisions.md h1/h6 |
| g9 | External dependencies pinned to exact versions ('='); known gap: crates/rentbook-core/Cargo.toml time = "0.3" unpinned. | Cargo.toml files; ui/package.json; decisions.md h6 |
| g10 | New refusal ErrorKinds are appended per screen when first used, with id-free messages; ERROR_KINDS in ui/src/ipc/contract.ts must follow; other AppErrors map to a redacted Domain catch-all. | decisions.md (h10); src-tauri/src/error.rs |
| g11 | Every new invariant gets a unit test named with its INV id (inv_b…, inv_l…; next free leasing id INV-L19); fixtures use invented data only. | decisions.md h1, h14, h16 |
| g12 | No push unless the user explicitly asks; commits titled 'Horizon NN — <title> (Rentbook)'. | decisions.md h2 |
| g13 | New stored columns come via rentbook-store migrations (next 0007); row mapping by fixed text match, dates 'YYYY-MM-DD', money INTEGER minor + TEXT currency; ledger save is append-only. | decisions.md h6 |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | decisions.md h11-h12 |

## Out of scope

- Proration of partial first or last months — spec D7: a full charge posts and the user adds a manual Adjustment.
- PaymentRecorded or RentPosted domain events and an AllocationId — excluded by decision h3.
- Full Lease-detail screen (rent schedule, deposit, documents) — the ledger part of Lease detail moves to horizon 18.
- Overview 'Open' deep-linking to a lease or panel, and Overview refresh after a save — open MAP questions that gate #21/#22, not this task.
- Manual tauri:dev runs owed from h11–h16 — by the h16 decision these do not block planning, and the old-vault one is replaced by an automated test.
- Backup, export and import — independent of the money work (MAP).
- Manual allocation override when recording a payment: fails gate 1 (Asked for). The user chose oldest-first only, and decision h3 holds it back.
- A separate payment note field (core change to record_payment and replay): fails gate 1. The user decided 'Paid by' maps to the existing payer field.
- A separate Opened.postingWarning field mirrored in contract.ts/App: fails gate 4 (Ceremony). The posting warning is joined into the existing activation_warning text, so no new field or UI path is needed.
- A second PageHeader action for Post rent: fails gate 3 (Speculative abstraction). PageHeader would grow a multi-action API for one button; the button lives in the Leases page body instead.
- A separate 'held leases' port and table apart from the pending opening-balance store: fails gate 4. One Billing-owned LeaseTracking record (Held | Pending) serves both through one port, one table and migration 0007.
- Payment reversal/correction UI, Adjustment/WriteOff/DepositTransfer entry: fails gate 1. Out of scope; such entries are only displayed if present.
- Arrears view and Overview arrears/overdue tiles: fails gate 1. Not asked; the horizon 18 ledger view will show per-lease outstanding only.
- Changing a tracking start or opening balance after the ledger has entries: fails gate 1. INV-B1/INV-B10 forbid it; corrections are later Adjustments.
- CSV import of opening balances: fails gate 1. A spec SHOULD that was not asked for.
- Adding rusqlite as a src-tauri dev-dependency for the app-level old-vault test: fails gate 4. The vault connection's own execute is enough to seed the old shape.
- Pinning rentbook-core time version and module-local errors for LeaseTermsQuery/LastPostedRentPeriodQuery: fails gate 1. Unrelated MAP tech debt, and no phase needs those files changed for it.
- Per-lease ledger view (core lease_ledger_view read model with the computed Pending opening-balance line, the get_lease_ledger command, and the Ledger panel on the Leases page) — moved to horizon 18 by the user's choice: splitting the oversized payment slice into commands and panel takes this horizon's 7th phase slot, and the ledger slice was itself over the small-slice limits (12 files, 5 inputs). Horizon 18 extends lease_account.rs, commands/billing.rs, src-tauri/tests/payment_commands.rs and styles/screens/ledger.css from this horizon, continues the commands.rs count from 29, and keeps the h17 decision that a Pending opening balance shows as a marked, computed, never-stored first line.

## Success criteria

1. Done when all of the following hold, each proven by Rust command tests over TempDir and/or Vitest with invoke mocked, and the existing workspace gates stay green: (1) The lease-entry panel takes an optional tracking start and opening balance (positive = owed, negative = credit, zero allowed). A lease entered without them bills from term.start. A lease entered with them bills from the first RentPeriod starting on or after its tracking start. (2) Spec Slice 1 criterion: a lease whose term started 2 years ago, entered with opening balance 0, posts no rent for any period before its tracking start and shows outstanding 0 and no arrears after posting. (3) Spec Slice 1 criterion: running due-rent posting twice (unlock then the manual trigger, or the trigger twice) leaves exactly one RentCharge per period (INV-B2). The second run reports 0 newly posted. (4) Every entry into Unlocked runs post_due_rent after activate_due_leases for today. If posting fails, the vault stays unlocked and a warning is returned, not an error, matching the h10 activationWarning pattern. A visible manual 'Post rent' trigger runs the same use case and reports how many charges it posted. (5) Leases that existed before this version's migration are held. Rent posting skips them, their lease row shows 'needs tracking start', and the user can set a tracking start and opening balance on them only while their ledger is empty. After that they post like any other lease, and a second attempt to set it is refused (INV-B10). (6) An automated store/app test opens a vault created with the pre-migration schema (0002–0006). It must open without error and list its existing leases as needing a tracking start. This test replaces the closed blocker 'manual tauri:dev run on an old-shape vault'. (7) A Record-payment panel takes an amount, a date and an optional Paid by (payer), and shows an allocation preview before saving. The preview lists the oldest-first split across open charges plus the unallocated remainder (Credit). The preview is computed by rentbook-core (UI does no balance math) and matches what is actually saved. A payment on a held lease is refused with a typed ErrorKind. So is a payment on a Draft or Signed lease, and a payment dated before the tracking start. A payment in another currency is refused by the core (CurrencyMismatch, core-tested; unreachable from the app because commands build Money in the installation currency).
2. Add lease tracking record and held lease rules: post_due_rent honours a Billing-owned LeaseTracking record (Held skipped, Pending posted as the first OpeningBalance entry), proven by the new inv_b11/inv_b10/inv_b2 tests in rent_poster.rs and tracking_start.rs passing under cargo test -p rentbook-core.
3. Store lease tracking records with migration 0007: A SQLite-backed lease tracking store reachable through UnitOfWorkTransaction::rent_posting(), proven by crates/rentbook-store/tests/held_lease_migration.rs (an old 0002–0006 vault opens with every lease Held) and the new contract cases passing for both units of work.
4. Post due rent on unlock and by command: Unlocking posts due rent and a post_due_rent command reports newly posted charges, proven by src-tauri/tests/rent_posting_commands.rs (including the inv_b2 twice-run case) passing.
5. Add tracking start to entry and held rows: Tracking start and opening balance can be set at lease entry and on Held leases through Tauri commands, proven by src-tauri/tests/tracking_start_commands.rs passing.
6. Show tracking start and Post rent on Leases: The Leases page lets the user enter or set a tracking start and run Post rent, proven by ui/src/screens/TrackingStartPanels.test.tsx and PostRentButton.test.tsx passing under npm test.
7. Add payment preview and record commands: Payments can be previewed and recorded through the preview_payment and record_payment Tauri commands, with the core-computed preview equal to what is saved, proven by src-tauri/tests/payment_commands.rs (preview == saved, refusals, Pending handoff) and the lease_account.rs core tests passing.
8. Add Record payment panel on Leases: A payment can be previewed and recorded from the Leases page, with the preview shown exactly as returned and cleared on any edit, proven by ui/src/screens/RecordPaymentForm.test.tsx passing under npm test.

## Candid review

**Revision 1 (the repair):** verdict **Go**.
- Biggest worry: payment-commands sits exactly at 10 files/4 inputs, and only after LeaseNotBilledYet moves into phase 0; any unplanned fixture fix (tracking-start-commands needed 5 such files) would push it over the limit.
- payment-commands phase size: 10 files (lease_account.rs, application/mod.rs, billing.rs, error.rs, lib.rs, build.rs, default.json, tests/commands.rs, payment_commands.rs, contract.ts) and 4 inputs vs ≤10 files, ≤4 inputs (user decision 1) — ok
- record-payment-panel phase size: 5 files and 3 inputs vs ≤10 files, ≤4 inputs — ok
- Horizon phase count: 7 phases - 1 split + 2 new - 1 dropped = 7 vs 7-phase ceiling (review 'Phase count' row) — ok
- Ledger clone per preview (in memory): ~80 rent charges (2020 lease example in phases[2].filesAffected note) + ~80 payments + ~160 allocation records ≈ 320 small records per clone, estimate vs process memory; one clone per preview call, nothing stored — ok

**Revision 0 (original plan):** verdict **Go**. Biggest worry was Draft-lease payments creating an orphan ledger. That is addressed by the core LeaseNotBilledYet refusal, now INV-B12, with a test that discards a Draft and reuses its id. Size checks: rent-charge replay is about 0.9 MB in memory per unlock for an estimated 50 leases, and tracking rows are bounded by the lease count — both ok.

## Quality gate

- **Revision 0:** full path, one gate iteration. 5 major issues were raised and healed, none were blockers. Passed.
- **REVIEW (2026-12-10):** needs-revision. One blocker: `record-payment-slice` bundled core, commands and UI (16 files, 6 inputs). `lease-ledger-slice` was also oversize (12 files, 5 inputs). Five small drifts.
- **Revision 1 (REPLAN):** the verdict was revise-phases. The payment step was split, and the ledger view moved to horizon 18. New scoring checks were written only for the 2 new phases, and the old bar was kept (minimum 8 everywhere); all 12 code citations were confirmed. One critic pass found 0 blockers and 3 minor issues, all fixed in place: leftover ledger-view assumptions, a planned close-and-refresh after save, and the INV-B12 id for payment refusals.
- Accepted debt: `tracking-start-commands` (15 files) and `store-lease-tracking-migration` (12 files) are over 10 files, mostly because of mechanical fixture and assert updates. Both were accepted at revision 0.

## Cost

- Revision 0: 8 Agent calls. REVIEW: 2. REPLAN: 3 of 3 (the repair decision, scoring checks for the 2 new phases, one critic pass). Discovery was skipped because the same-day REVIEW reality check was reused.

## Full analysis

**Domain shape:** business — The work models rent-ledger rules a landlord would recognise (opening balances, due rent, payments, allocation to oldest charges, credit, held legacy leases), even though much of the code is app wiring.

**Ubiquitous language**

| Term | Meaning |
|---|---|
| Tracking start | The date Rentbook starts tracking a lease's money. Rent is billed only for periods starting on or after it. |
| Opening balance | The one OpeningBalance ledger entry, dated at the tracking start, for what the lease owed (positive) or had in credit (negative) before Rentbook. Zero is allowed. It must be the lease's earliest entry (INV-B10). |
| Held lease | A lease that existed in the vault before this version and has no tracking start yet. It is shown as 'needs tracking start' and rent posting skips it until the user sets one. |
| Post due rent | RentPoster's run that adds one RentCharge per billable RentPeriod up to today, idempotently (INV-B2). It runs on unlock after lease activation, and from a manual trigger. |
| Rent charge | A ledger entry for one lease's rent in one RentPeriod, with a due date on the lease's dueDay. |
| Record payment | Adding a Payment entry (amount and the date the money arrived) to a lease's ledger. It is allocated oldest-first, and an allocation preview is shown before saving. |
| Allocation | An append-only record of how much of a payment or credit-side entry settles a specific open charge. Whatever is left unallocated becomes Credit. |
| Lease ledger | The per-lease, append-only list of money entries and allocations. Outstanding and Credit are derived from it on read, never stored. |
| Lease tracking record | Billing's per-lease record, kept apart from the ledger, in one of two states. Held: a lease from before this version with no tracking start yet; rent posting skips it and payments are refused. Pending: a tracking start and opening balance that were entered but not yet written to the ledger; the first posting or recorded payment writes it as the OpeningBalance entry and removes the record. A lease with no record bills from term.start. |

**Assumptions**

- rentbook-core's existing LeaseLedger (post_opening_balance, post_rent_charge, record_payment, open_charges, credit, total_outstanding, tracking_start) and post_due_rent are correct and stay the source of the money rules. This horizon mainly adds application and app paths, not new ledger rules.
- Tracking start and opening balance are optional at lease entry. The spec says leases created fresh in Rentbook have no opening balance and bill from term.start, so the two fields are entered as a pair for a lease that existed before Rentbook.
- A tracking start must fall on or after term.start. It may be today or earlier. A tracking start in the future is refused, as the safer reading.
- A lease counts as 'held' because migration 0007 flags it, not because its ledger is empty. A fresh lease with an empty ledger must still bill from term.start, so 'empty ledger' alone cannot tell held from fresh.
- Held status applies to legacy leases of any status (Draft, Signed, Active, Ended). Posting skips only those still held.
- Recording a payment uses the default oldest-first allocation only. The preview is a dry run of the same LeaseLedger allocation path (h3: one path for payment and auto-apply).
- Payments are recorded per lease from the Leases page through a page-owned slide-over panel (h13/h14 pattern). The ledger view (moved to horizon 18 in revision 1) will open from the lease row as a panel; it is not a full Lease-detail screen.
- New Tauri ErrorKinds are added only as these screens first need them (h10 decision).
- A ledger for a lease can now be created at opening-balance entry, not only on first post. Creating it there is assumed to keep the spirit of h2: the ledger still belongs to Billing, and its tracking start is still read from the ledger.
- confirmed: one horizon covers tracking start + opening balance at lease entry, due-rent posting, and record payment with allocation preview; the per-lease ledger view moved to horizon 18 (user choice, revision 1)
- confirmed: leases existing before this version are held (skipped by posting, shown 'needs tracking start') until the user sets tracking start + opening balance on them
- confirmed: the aged blocker 'manual tauri:dev run on an old-shape vault' is closed and replaced by an automated old-vault migration test
- confirmed: a new lease's tracking start + opening balance are stored in a separate Billing-owned record until rent first posts (then written as the ledger's first OpeningBalance entry); discarding the Draft deletes that record — no ledger is created at entry
- confirmed: payments refused on Draft/Signed leases; test covers discard then id reuse
- confirmed (carried to horizon 18): ledger view shows a Pending opening balance as a marked first line, core-computed
- confirmed: a posting failure on unlock is joined into the existing unlock warning text
- confirmed: payment panel has 'Paid by' (payer field), no separate note
- confirmed: term.start <= tracking start <= today
- confirmed: renewals take no opening balance
- confirmed: posting is one all-or-nothing transaction; a failure shows the unlock warning
- confirmed: opening balance entered as amount + Owed/Credit choice
- confirmed: keep all 7 phases in horizon 17 (above the 3-5 target)

**Risks**

- OPEN DESIGN QUESTION — where the opening balance and tracking start live for a Draft or Signed lease before any rent posts. Option (a): create the LeaseLedger at entry with its OpeningBalance entry. This touches the h2 rule 'RentPoster creates the ledger on first post' and the h16 discard path (a discarded Draft would leave a ledger behind). Option (b): hold them as pending values on the Lease or in a Billing-owned pending store until the first post. This adds new state and a cross-context read that must go through Billing-owned ports (h2). PLAN must choose explicitly. The h2 decision stays binding either way.
- Telling held leases from fresh ones: if the marker is wrong or missing, legacy leases bill from term.start and create years of false arrears. That is the exact failure the Slice 1 criterion forbids.
- Lease entry and opening balance cross two contexts in one save, Leasing (Lease) and Billing (ledger). It must run in one unit of work and one SQLite transaction (h2), or a crash leaves a lease with no tracking start.
- Posting on unlock adds a second step that can fail on unlock. It must follow the h10 rule (stay unlocked, return a warning). It also needs to run in order after activation, including the h14 activation skip-and-report.
- Allocation preview drift: if the preview is computed apart from the real record_payment, the preview and the saved allocations can differ. The preview must reuse the domain path (h1: UI never computes balances).
- The spec allows a manual allocation override when recording a payment, but h3 holds it back. This plan keeps the decision, so the payment panel offers oldest-first only.
- Changing the ledger table shape for the held marker or pending opening balance needs migration 0007. The h11 rule 'restore never checks save-time rules' must hold so that old vaults still load.
- Setting a tracking start on a held lease that is Ended: Ended-but-not-fully-posted leases then post backwards from the tracking start up to actualEnd. This may produce many charges at once, and needs a test.
- Scope size: three user-facing flows plus a migration in one horizon may produce a long phase list. Keep each phase to one small vertical slice.
