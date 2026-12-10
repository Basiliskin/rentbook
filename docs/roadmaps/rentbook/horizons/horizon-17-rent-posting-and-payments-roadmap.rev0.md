# Horizon 17 — Rent posting and payments (Rentbook)

## Executive summary

**🎯 What are we trying to achieve?** Let a landlord give each lease a *tracking start* (the date Rentbook starts tracking its money) and an *opening balance* (what it owed, or had in credit, before that), both when entering a new lease and on leases already in the vault. The app then posts due rent on unlock and from a Post rent button, records payments with a preview of which charges they pay, and shows each lease's ledger (its money history) with outstanding and credit. Done means the spec's two Slice 1 checks hold — a 2-year-old lease with opening balance 0 has no past rent or arrears, and posting twice never double-charges — proven by Rust and screen tests.

**🧠 Why does this change need to happen?** The core library already has every money rule (opening balance, rent posting, oldest-first payment allocation, credit), but nothing in the desktop app calls them: no rent is ever posted and payments cannot be recorded. Leases saved before this version have no tracking start, so posting them naively would bill every month since they began; this horizon holds them until the landlord sets one.

**At a glance**

- Phases: 7 (above the 3–5 target by the user's choice; hard ceiling 7)
- Complexity: High — a storage migration, a new port in the unit of work, posting on unlock, and three new screens
- Main risk: a lease wrongly treated as fresh instead of held would be billed from its start and show years of false arrears
- Quality target: spec Slice 1 — "a lease that started 2 years ago with opening balance 0 posts no past rent and shows no arrears"; "posting twice creates exactly one charge"
- Testing focus: INV-named Rust tests (INV-B2, INV-B10, new INV-B11), an automated old-vault migration test, Rust command tests over a temp vault, Vitest screen tests with the backend mocked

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
        ↓  (needs: Add tracking start to entry and held rows, Show tracking start and Post rent on Leases)
Phase 6 — Record a payment with allocation preview
        ↓  (needs: Record a payment with allocation preview)
Phase 7 — Show the lease ledger
```

```mermaid
graph TD
  billing_lease_tracking_core["Add lease tracking record and held lease rules (billing-lease-tracking-core)"]
  store_lease_tracking_migration["Store lease tracking records with migration 0007 (store-lease-tracking-migration)"]
  post_due_rent_on_unlock["Post due rent on unlock and by command (post-due-rent-on-unlock)"]
  tracking_start_commands["Add tracking start to entry and held rows (tracking-start-commands)"]
  tracking_start_ui["Show tracking start and Post rent on Leases (tracking-start-ui)"]
  record_payment_slice["Record a payment with allocation preview (record-payment-slice)"]
  lease_ledger_slice["Show the lease ledger (lease-ledger-slice)"]
  billing_lease_tracking_core --> store_lease_tracking_migration
  store_lease_tracking_migration --> post_due_rent_on_unlock
  post_due_rent_on_unlock --> tracking_start_commands
  tracking_start_commands --> tracking_start_ui
  tracking_start_commands --> record_payment_slice
  tracking_start_ui --> record_payment_slice
  record_payment_slice --> lease_ledger_slice
```

### Phase 1 — Add lease tracking record and held lease rules

Technical ID: `billing-lease-tracking-core` · Billing · application · medium

**Goal** — Give Billing one per-lease tracking record, either Held or Pending(tracking start, opening balance). Post due rent skips Held leases and writes a Pending opening balance as the ledger's first entry before any rent charge. Add a core use case that sets a tracking start and opening balance on a Held lease.

**Why** — Leases that were in the vault before this version have no tracking start. If they are posted from term.start they get years of false arrears. A new lease can also carry an opening balance before any ledger exists. One Billing-owned record with two states covers both cases with one port, one table and one migration. Leasing stays unchanged, and once the opening balance is in the ledger the tracking start is still read from the ledger, as the h2 rule requires. This phase is the pure core rules plus the port. The SQLite side comes next.

**Changes**
- Create billing/domain/lease_tracking.rs with `enum LeaseTracking { Held, Pending { tracking_start: Date, opening_balance: Money } }`. Add a constructor `LeaseTracking::pending(term_start, tracking_start, opening_balance, today)` that enforces term.start <= tracking start <= today and allows any sign of opening balance, zero included.
- Append BillingError variants TrackingStartBeforeTermStart, TrackingStartInFuture, TrackingStartAlreadySet and LeaseNeedsTrackingStart in errors.rs. Each has a message that contains no ids.
- In billing/application/ports.rs add the Billing-owned port `LeaseTrackingRepository` with get(lease_id), put(lease_id, LeaseTracking), remove(lease_id) and held_lease_ids(), and its own error type. This phase does NOT add it to UnitOfWorkTransaction; that happens in the store phase, so the workspace keeps compiling.
- Change post_due_rent in rent_poster.rs to also take `&mut dyn LeaseTrackingRepository`. Skip every lease whose record is Held. For a Pending record, create the ledger if needed, call post_opening_balance(tracking_start, opening_balance) before any charge, post charges from the first RentPeriod starting on or after the tracking start, then remove the record. A lease with no record keeps billing from term.start.
- Put the 'write a Pending opening balance into a ledger' step in tracking_start.rs as a shared helper, apply_pending_opening_balance(ledger, tracking, lease_id), because the payment use case (phase 5) must reuse it so the OpeningBalance always stays the first entry.
- In tracking_start.rs add set_tracking_start(tracking, ledgers, lease_id, term_start, tracking_start, opening_balance, today). It accepts only a lease whose record is Held and whose ledger is empty, and replaces Held with Pending. Any other state is refused with TrackingStartAlreadySet. Also add record_new_lease_tracking(tracking, lease_id, term_start, tracking_start, opening_balance, today) for the Draft-lease entry path.
- Update the existing rent_poster tests to pass a small BTreeMap-backed fake tracking repository defined in the test module. Add tests inv_b11_held_lease_posts_no_rent (new invariant id INV-B11: a Held lease gets no RentCharge), inv_b10_tracking_start_set_only_once, inv_b2 posting twice after a Pending opening balance gives exactly one OpeningBalance and one charge per period, the 2-years-ago lease with opening balance 0 posting nothing before its tracking start, an Ended Held lease posting from its tracking start up to actualEnd once set, and tracking-start refusals for before term.start and in the future. Use invented fixtures only.

**Files / areas**
- crates/rentbook-core/src/billing/domain/lease_tracking.rs
- crates/rentbook-core/src/billing/domain/mod.rs
- crates/rentbook-core/src/billing/domain/errors.rs
- crates/rentbook-core/src/billing/application/ports.rs
- crates/rentbook-core/src/billing/application/rent_poster.rs
- crates/rentbook-core/src/billing/application/tracking_start.rs
- crates/rentbook-core/src/billing/application/mod.rs
- crates/rentbook-core/tests/arrears.rs (calls post_due_rent(terms, ledgers, clock); signature gains the tracking repo)
- crates/rentbook-core/tests/rent_poster_properties.rs (calls post_due_rent; needs a tracking repo argument (integration tests cannot see the test-module fake))
- crates/rentbook-core/src/application/error.rs (needs From<LeaseTrackingRepository error> for AppError so ? works in post_due_rent)

**How to verify**
- **Two-year-old lease with opening balance 0 posts no past rent and shows no arrears** — A test in crates/rentbook-core/src/billing/application/ (rent_poster.rs or tracking_start.rs) sets a FixedClock today, builds an Active lease whose term.start is about 2 years earlier, records Pending(tracking start = first day of today's RentPeriod, opening balance 0), runs post_due_rent, and asserts the ledger entries are exactly: one OpeningBalance of amount 0 dated the tracking start, then RentCharges only for periods starting on or after it (no charge for any of the ~24 earlier periods)
- **Posting rent twice creates exactly one charge** — A test named with the inv_b2_ prefix posts twice for a lease with a Pending record and asserts exactly one OpeningBalance entry and exactly one RentCharge per period, and that the second call returns 0
- **Held leases skipped; tracking start set once within bounds** — A test named inv_b11_... asserts a Held lease ends the run with no ledger at all (ledgers.get(id) is None), while another lease in the same run is still billed
- **Billing core stays pure and its errors id-free** — lease_tracking.rs, tracking_start.rs and the ports.rs additions import only crate:: paths, std, time and thiserror (grep finds no rusqlite, serde or tauri)

**Done when** — post_due_rent honours a Billing-owned LeaseTracking record (Held skipped, Pending posted as the first OpeningBalance entry), proven by the new inv_b11/inv_b10/inv_b2 tests in rent_poster.rs and tracking_start.rs passing under cargo test -p rentbook-core., and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g8: pure core code; no new deps beyond thiserror/time; no SQL.
- g11: new tests are named after their INV ids (inv_b2_, inv_b10_, new inv_b11_). INV-B11 is allocated explicitly as 'held lease posts no rent' and must be recorded in the decisions at horizon close. Fixtures are invented.
- g13: no change to ledger restore checks; held status lives outside the ledger, so old ledgers still restore.
- g7: posting only appends ledger entries; it never changes lease status.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| ac-two-year-lease-no-past-rent | Caller criterion, verbatim: "Adding a lease that started 2 years ago with an opening balance of 0 posts no past rent and shows no arrears" must hold in core, including after the Pending tracking record is gone. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A test in crates/rentbook-core/src/billing/application/ (rent_poster.rs or tracking_start.rs) sets a FixedClock today, builds an Active lease whose term.start is about 2 years earlier, records Pending(tracking start = first day of today's RentPeriod, opening balance 0), runs post_due_rent, and asserts the ledger entries are exactly: one OpeningBalance of amount 0 dated the tracking start, then RentCharges only for periods starting on or after it (no charge for any of the ~24 earlier periods)<br>The same test calls the existing arrears(...) query with the same clock (today before the current period's due date) and asserts it returns no row for that lease<br>The same test runs post_due_rent a second time after the Pending record has been removed and asserts still no RentCharge exists for any period before the tracking start, and ledger.tracking_start() returns the tracking start<br>`cargo test -p rentbook-core` passes | A zero opening balance is treated as 'nothing to record' and no OpeningBalance entry is written; the Pending record is removed, so ledger.tracking_start() is None and the next run bills from term.start (~24 charges)<br>The test only asserts the count returned by the first run, so the re-billing on the second run goes unnoticed<br>The test checks charges but never checks arrears, so a past-due current charge created by a tracking start in an earlier period is missed | 8 |
| ac-post-twice-one-charge | Caller criterion, verbatim: "Posting rent twice creates exactly one charge (idempotency test)" (INV-B2), including the first run that writes a Pending opening balance. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A test named with the inv_b2_ prefix posts twice for a lease with a Pending record and asserts exactly one OpeningBalance entry and exactly one RentCharge per period, and that the second call returns 0<br>The second run does not fail: LeaseLedger::post_opening_balance refuses with OpeningBalanceNotFirst once a ledger has any entry, so the Pending record must be gone (or ignored) after the first run; the test asserts the second run returns Ok(0)<br>A lease with no tracking record still bills from term.start, and an existing rent_poster test proving that still passes unmodified in its assertions | The Pending record is removed before the ledger is saved, or not removed at all, so the second run hits OpeningBalanceNotFirst and the whole post_due_rent call errors for every lease<br>Idempotency is tested only for leases without a tracking record, the path that already worked | 8 |
| held-and-set-once-rules | post_due_rent must not touch a Held lease (INV-B11), set_tracking_start must work only on a Held lease with an empty ledger (INV-B10), and the date bounds term.start <= tracking start <= today must hold at both ends. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A test named inv_b11_... asserts a Held lease ends the run with no ledger at all (ledgers.get(id) is None), while another lease in the same run is still billed<br>A test named inv_b10_... asserts a second set_tracking_start on the same lease returns BillingError::TrackingStartAlreadySet, and that a lease with no record or a non-empty ledger is also refused<br>Tests show tracking start == term.start and tracking start == today are accepted, one day before term.start gives TrackingStartBeforeTermStart, and one day after today gives TrackingStartInFuture<br>An Ended Held lease, once given a tracking start, posts periods from the tracking start up to its actualEnd only<br>Existing rule kept: periods whose first day is before the ledger's tracking start are skipped (rent_poster.rs `period.first_day() < start`) | The Held check comes after LeaseLedger::new(...) and ledgers.save(...), so an empty ledger row is created for every Held lease<br>Bounds use < where <= is meant, refusing a tracking start equal to today or to term.start<br>Opening balance sign is restricted to >= 0, so a credit (negative) opening balance is refused | 8 |
| core-layer-purity | The new files belong to rentbook-core's Billing domain/application layers: no storage, serialization or UI concern, and no ids in messages. Conflict note: this guards g8 and the id-free rule even though the supplied criteria do not mention them. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | lease_tracking.rs, tracking_start.rs and the ports.rs additions import only crate:: paths, std, time and thiserror (grep finds no rusqlite, serde or tauri)<br>crates/rentbook-core/Cargo.toml [dependencies] is unchanged<br>Each new BillingError #[error(...)] text contains no {0:?} or other placeholder for an id<br>The LeaseTrackingRepository error converts into AppError with a From impl in crates/rentbook-core/src/application/error.rs (storage failure -> AppError::Storage), so `?` works inside post_due_rent | `#[derive(Serialize)]` added to LeaseTracking so a later DTO can reuse it<br>TrackingStartAlreadySet message formatted as "lease {0:?} already has a tracking start"<br>Repository errors converted with map_err(\|e\| AppError::HandlerFailed(e.to_string())) instead of a From impl, mapping storage faults to Internal later | 7 |

Healer hint: If inv_b2 fails on the second run with OpeningBalanceNotFirst, the Pending record is not being removed in the same run after the opening balance is saved; remove it right after ledgers.save and post zero opening balances too.

</details>

### Phase 2 — Store lease tracking records with migration 0007

Technical ID: `store-lease-tracking-migration` · Billing · infrastructure · medium

**Goal** — Persist LeaseTracking records in SQLite through a new migration 0007 that marks every existing lease as Held. Expose the port through the unit of work, and prove with an automated test that an old-shape vault opens and its leases come back as Held.

**Why** — Held status has to survive restarts and has to be set exactly once for leases created before this version, which only a migration can do. The unit of work (the transaction wrapper every command runs in) is the only way core code reaches storage. So the port must be added there with in-memory and SQLite implementations and the shared contract cases. This automated old-vault test replaces the old manual tauri:dev run.

**Changes**
- Write 0007_billing_lease_tracking.sql. It creates billing_lease_tracking(lease_id INTEGER PRIMARY KEY, state TEXT NOT NULL CHECK(state IN ('held','pending')), tracking_start TEXT NULL, opening_minor INTEGER NULL, opening_currency TEXT NULL), then runs INSERT INTO billing_lease_tracking(lease_id, state) SELECT id, 'held' FROM leasing_lease. Do not add a foreign key to leasing_lease, matching billing_ledger (h7).
- In migrations/mod.rs grow `static MIGRATIONS` from [Migration; 5] to [Migration; 6] with Migration::new(7, include_str!("0007_billing_lease_tracking.sql")).
- Add SqliteLeaseTrackingRepository in lease_tracking_repository.rs. Map state by fixed text match ('held'/'pending'), dates as 'YYYY-MM-DD', money as INTEGER minor plus TEXT currency. put is an upsert, remove is a DELETE, and neither touches billing_entry rows.
- Add one new accessor to UnitOfWorkTransaction, `rent_posting(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository, &mut dyn LeaseTrackingRepository)`. Leave parts() as it is (h10: grow through separate accessors). Implement it on the in-memory unit of work (staged BTreeMap changes applied on commit) in unit_of_work.rs and on the SQLite transaction in store unit_of_work.rs.
- Add contract cases in contract.rs for the tracking store: a put is visible to a staged read in the same transaction, a failed run rolls the put back, and remove deletes. Both units of work pick them up through unit_of_work_contract!.
- Write tests/held_lease_migration.rs on the address_migration.rs pattern. Build a vault with confirm_setup_with(..., &migrations()[..5]), seed two leases in the old shape with raw SQL, then unlock_with_password_with(dir, PASSWORD, migrations()). Assert that both leases have a 'held' record and that 0007 is recorded once, re-unlock idempotence, and the imported older export path (import_with_password_with).

**Files / areas**
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract.rs
- crates/rentbook-store/src/migrations/0007_billing_lease_tracking.sql
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/src/lease_tracking_repository.rs
- crates/rentbook-store/src/lib.rs
- crates/rentbook-store/src/unit_of_work.rs
- crates/rentbook-store/tests/held_lease_migration.rs
- crates/rentbook-store/tests/ledger_repository.rs (asserts schema_versions == [1..6] at :184; 0007 adds 7)
- crates/rentbook-store/tests/lease_repository.rs (asserts versions == [1..6] at :482; 0007 adds 7)
- crates/rentbook-core/src/billing/domain/lease_tracking.rs (value hop: opening balance/tracking start read by the new SQLite mapper (created in phase 0))

**How to verify**
- **An old vault opens with every lease Held, once** — crates/rentbook-store/tests/held_lease_migration.rs builds a vault with &migrations()[..5], seeds two leases with raw SQL, unlocks with migrations(), and asserts held_lease_ids() returns exactly those two ids
- **Tracking rows round-trip every value** — A store test puts Pending with a positive, a negative (credit) and a zero opening balance and reads each back equal (date, minor amount, currency)
- **Tracking changes are staged and roll back with the run** — contract.rs has cases for: a put visible to a later read in the same run; a run that returns Err leaves the committed tracking state unchanged; remove hides a committed record
- **Migration is additive and storage stays in rentbook-store** — `git diff --stat` shows crates/rentbook-store/src/migrations/0002_leasing.sql through 0006_property_address.sql unchanged

**Done when** — A SQLite-backed lease tracking store reachable through UnitOfWorkTransaction::rent_posting(), proven by crates/rentbook-store/tests/held_lease_migration.rs (an old 0002–0006 vault opens with every lease Held) and the new contract cases passing for both units of work., and every check under *How to verify* passes its bar.

**Depends on** — Add lease tracking record and held lease rules

**Guards**
- g13: the new table comes only through migration 0007. Row mapping uses fixed text match, 'YYYY-MM-DD' dates and INTEGER minor plus TEXT currency. Ledger save stays append-only, and clearing Held never touches billing_entry.
- g8: all SQL stays inside rentbook-store; core only gains the trait accessor.
- g6: (UoW contract suite, run by cargo test) the new port has in-memory and SQLite implementations plus contract cases (staged read, rollback).
- g11: the migration test uses invented lease data.

**Rollback** — Until a release ships 0007, revert by deleting the SQL file and restoring [Migration; 5]. Once a vault has recorded 0007, undo with a forward migration 0008 that drops billing_lease_tracking. Never edit 0007 in place, and note that an older app build refuses such a vault as SchemaTooNew.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| old-vault-leases-come-back-held | Migration 0007 must mark exactly the leases that existed before it as Held, exactly once, on unlock and on import of an older export. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | crates/rentbook-store/tests/held_lease_migration.rs builds a vault with &migrations()[..5], seeds two leases with raw SQL, unlocks with migrations(), and asserts held_lease_ids() returns exactly those two ids<br>The test asserts schema_migrations holds version 7 exactly once after a second unlock<br>The test removes or replaces one lease's Held record after the first unlock, re-unlocks, and asserts that lease is not Held again<br>A lease inserted after migration 0007 has no tracking record (not Held)<br>The import_with_password_with path with an older export also ends with both leases Held<br>`cargo test -p rentbook-store --test held_lease_migration` passes | Held marking is done in Rust on every unlock instead of in the SQL migration, so leases drafted after the upgrade, or leases already given a tracking start, are marked Held again<br>The test covers the first unlock only, so re-marking on later unlocks is never checked | 8 |
| tracking-row-mapping-round-trip | SqliteLeaseTrackingRepository must store and read back Held and Pending exactly, follow g13 mapping rules, and never touch ledger rows. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A store test puts Pending with a positive, a negative (credit) and a zero opening balance and reads each back equal (date, minor amount, currency)<br>tracking_start is stored as 'YYYY-MM-DD' TEXT and the amount as INTEGER minor plus TEXT currency (a query of the raw row shows these)<br>An unknown state text in a row returns a repository error, not a panic or a default to Held<br>put over an existing Held row replaces it (upsert), and remove deletes only the billing_lease_tracking row: a billing_entry row count taken before and after is unchanged | A zero opening balance is read back as Held or None because NULL and 0 are confused in the row mapping<br>A Pending row is written with state 'Pending' while the CHECK and the reader expect 'pending', so the write fails only at runtime | 8 |
| uow-staging-and-rollback | Both units of work must expose rent_posting() with read-your-writes inside a run and nothing committed when a run fails. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | contract.rs has cases for: a put visible to a later read in the same run; a run that returns Err leaves the committed tracking state unchanged; remove hides a committed record<br>`cargo test --workspace` shows those contract cases passing for both the in-memory unit of work and the SqliteHarness in crates/rentbook-store/tests/unit_of_work_contract.rs<br>The in-memory unit of work keeps tracking changes in a staged map applied only on commit, like the existing leases/ledgers stages<br>UnitOfWorkTransaction::parts() keeps its current two-item signature (unit_of_work.rs `fn parts`) | The in-memory rent_posting() writes straight into the committed map, so a failed run still leaves the tracking change behind; nothing catches it without a rollback case<br>parts() is widened to three items instead of adding rent_posting(), forcing edits in every existing caller | 8 |
| migration-safety | Schema change must come only through a new 0007 file with no edits to shipped migrations, no foreign key to leasing_lease, and no SQL outside rentbook-store. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | `git diff --stat` shows crates/rentbook-store/src/migrations/0002_leasing.sql through 0006_property_address.sql unchanged<br>migrations/mod.rs grows MIGRATIONS from `[Migration; 5]` to 6 entries with version 7 last<br>0007_billing_lease_tracking.sql has a CHECK on state and no REFERENCES leasing_lease, like billing_ledger's `lease_id INTEGER PRIMARY KEY` in 0003_billing.sql<br>grep finds no SQL keywords (SELECT/INSERT/CREATE) in crates/rentbook-core or src-tauri/src<br>The existing schema-version assertions in crates/rentbook-store/tests/ledger_repository.rs and lease_repository.rs are updated to include 7, not deleted | A FOREIGN KEY to leasing_lease is added, so discarding a Draft lease with a tracking record fails on the constraint<br>The Held INSERT is added to 0002_leasing.sql, so existing vaults never run it | 8 |

Healer hint: If existing store tests fail after adding 0007, update the hard-coded schema version lists in tests/ledger_repository.rs and tests/lease_repository.rs to end in 7 rather than loosening them.

</details>

### Phase 3 — Post due rent on unlock and by command

Technical ID: `post-due-rent-on-unlock` · Billing · interface · medium

**Goal** — Every entry into Unlocked runs post due rent after lease activation, in its own transaction. A failure leaves the vault unlocked with a warning. A new post_due_rent Tauri command runs the same use case and reports how many rent charges it posted.

**Why** — The ledger only fills up if something calls post_due_rent, and today nothing in the app does. Running it on unlock after activation means newly activated leases are billed on the same unlock. Following the h10 activation-warning rule means a posting failure never locks the user out. The manual command lets the user re-run posting and see the count.

**Changes**
- In Session::open (session.rs) add a second store.run after activate_due_leases that calls `let (leases, ledgers, tracking) = tx.rent_posting(); post_due_rent(&RepositoryLeaseTerms(leases), ledgers, tracking, clock)`. A failure here must not roll back activation.
- Add a pure posting_warning(Result<usize, AppError>) -> Option<String> with an id-free message ('Rent could not be posted; use Post rent on the Leases page'). Join it to the existing activation warning text, so Opened keeps its single activation_warning field and its UI mirror unchanged. Unit-test it next to the existing activation_warning tests.
- Create src-tauri/src/commands/billing.rs (register `pub mod billing;` in commands/mod.rs) with `post_due_rent` and a post_due_rent_in(session) helper. It returns a PostRentResultDto { posted: number } and maps errors through the existing CommandError conversion. When the vault is locked it returns Locked.
- Register post_due_rent in build.rs COMMANDS, lib.rs generate_handler!, and capabilities/default.json allow-post-due-rent, and bump the commands.rs:671 count from 25 to 26.
- Add post_due_rent to ui/src/ipc/contract.ts (Commands result type and COMMAND_ARG_KEYS with no args).
- Write src-tauri/tests/rent_posting_commands.rs over a TempDir session. Cover: an Active lease with a past term start is billed from term.start on unlock; inv_b2: unlock then post_due_rent reports 0, and post_due_rent twice reports 0 the second time; a locked session refuses with Locked; posting never changes a lease's status (g7).
- Pass `posted (rent charge count)` through `ui/src/ipc/contract.ts`, which drops it today.

**Files / areas**
- src-tauri/src/session.rs
- src-tauri/src/commands/mod.rs
- src-tauri/src/commands/billing.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/rent_posting_commands.rs
- ui/src/ipc/contract.ts
- src-tauri/tests/leasing_refusals.rs (active_lease() relocks a 2020 lease; unlock now posts ~80 periods, clashing with post_rent_for's fresh ledger and the 2026-03 change_rent Ok assert)
- src-tauri/tests/lease_lifecycle_commands.rs (activate() relocks; unlock posting makes change_rent '2026-04' (line 196) retroactive)

**How to verify**
- **Posting rent twice creates exactly one charge, through the app** — src-tauri/tests/rent_posting_commands.rs has a test named inv_b2_... that unlocks (posting runs), then calls post_due_rent_in twice and asserts posted is 0 both times
- **A posting failure never locks the user out or undoes activation** — In session.rs posting is a separate store.run after activate_due_leases, and its error is turned into text by posting_warning, not returned with ?
- **Posting changes no lease and existing tests keep their intent** — rent_posting_commands.rs asserts every lease's displayStatus from list_leases_in is the same before and after unlock posting and after post_due_rent
- **Interface reaches Billing only through the unit of work** — session.rs and commands/billing.rs call post_due_rent with the three repositories from tx.rent_posting() and RepositoryLeaseTerms

**Done when** — Unlocking posts due rent and a post_due_rent command reports newly posted charges, proven by src-tauri/tests/rent_posting_commands.rs (including the inv_b2 twice-run case) passing., and every check under *How to verify* passes its bar.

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

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| ac-command-posts-once | Caller criterion, verbatim: "Posting rent twice creates exactly one charge (idempotency test)", checked end to end through unlock and the post_due_rent command. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | src-tauri/tests/rent_posting_commands.rs has a test named inv_b2_... that unlocks (posting runs), then calls post_due_rent_in twice and asserts posted is 0 both times<br>The same test reads the lease's ledger and asserts exactly one RentCharge per period from term.start's period to today's period, not only the returned counts<br>A lock then unlock again adds no RentCharge (count unchanged)<br>The SQLite backstop stays in place: 0003_billing.sql still has the one_rent_charge_per_period unique index | The test only compares returned counts, so a duplicate charge hidden by a wrong count would pass<br>Posting runs inside the activation store.run, so a newly activated lease is billed only on the next unlock and the first post_due_rent call returns a non-zero count | 8 |
| unlock-never-blocked-by-posting | Unlock must succeed and keep activation when posting fails, reporting one id-free warning through the existing activation_warning field. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | In session.rs posting is a separate store.run after activate_due_leases, and its error is turned into text by posting_warning, not returned with ?<br>Unit tests next to the activation_warning tests show posting_warning(Ok(n)) is None for every n, including 0, and posting_warning(Err(..)) contains 'Post rent' and no id, path or Debug text<br>When both activation and posting fail, the returned warning contains both messages; the existing ACTIVATION_WARNING text ('Leases due to start could not be marked active...') is unchanged<br>Opened still has exactly one field, activation_warning | `?` on the posting result inside open() makes unlock return an error while the vault state is already Unlocked<br>posting_warning(Ok(0)) returns Some("Posted 0 rent charges"), showing a warning on every unlock<br>The posting error is formatted with {error}, leaking a storage message into the webview | 8 |
| posting-keeps-leases-and-old-tests | Posting on unlock must only append ledger entries (g7). Existing tests that relock an Active lease and then change rent must be adjusted for posted periods, not weakened. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | rent_posting_commands.rs asserts every lease's displayStatus from list_leases_in is the same before and after unlock posting and after post_due_rent<br>src-tauri/tests/leasing_refusals.rs and lease_lifecycle_commands.rs still pass; their rent-change tests (e.g. change_rent_in(&session, lease, "2026-04", ...) after activate) keep a refused-retroactive case and an accepted-later case, using months after the periods unlock now posts<br>`git diff` of those two test files removes no assert<br>A locked session's post_due_rent_in returns ErrorKind::Locked | changing_the_rent_from_a_month_already_charged_is_refused_as_retroactive is deleted because its hand-built ledger now clashes with the ledger posted on unlock<br>An Ended-by-date lease is ended by the posting step because billable_periods was mistaken for an expiry check | 8 |
| interface-calls-core-through-uow | src-tauri is the interface layer: it calls core post_due_rent through tx.rent_posting() and maps errors through CommandError; no storage types or SQL. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | session.rs and commands/billing.rs call post_due_rent with the three repositories from tx.rent_posting() and RepositoryLeaseTerms<br>grep finds no SqliteLeaseTrackingRepository, rusqlite or SQL text in src-tauri/src<br>PostRentResultDto serializes as {"posted": <number>} (a serde_json test or the TS mirror in ui/src/ipc/contract.ts)<br>No new ErrorKind is added in this phase | session.rs builds SqliteLeaseTrackingRepository directly from the connection to avoid touching the unit of work<br>The DTO field is named postedCount on the Rust side and posted in contract.ts, so the UI reads undefined | 8 |

Healer hint: If old src-tauri tests fail after this phase, it is because unlock now posts rent from term.start; move their rent-change months after the posted periods instead of deleting the asserts.

</details>

### Phase 4 — Add tracking start to entry and held rows

Technical ID: `tracking-start-commands` · Billing · interface · medium

**Goal** — Let draft_lease take an optional tracking start and opening balance, stored as a Pending tracking record in the same transaction. Add a set_tracking_start command for Held leases, show needsTrackingStart on lease rows, and make discard_lease delete the Draft's tracking record.

**Why** — The user must be able to give a pre-existing lease its real starting point, both when entering it and on a lease the migration marked Held. Otherwise posting either skips the lease forever or bills it from term.start. Writing the lease and its tracking record in one store.run keeps both in one SQLite transaction. Deleting the record on discard stops a reused lease id from inheriting a stale opening balance.

**Changes**
- In commands/leases.rs give draft_lease its own input DraftLeaseTerms { #[serde(flatten)] terms: LeaseTerms, tracking_start: Option<String>, opening_balance: Option<i64> (signed minor units: positive = owed, negative = credit) }. The arg key stays `terms`, and draft_renewal keeps plain LeaseTerms, so renewals take no opening balance. An opening balance without a tracking start is refused as Validation. A tracking start without an opening balance means opening balance 0.
- In draft_lease_in, inside the same store.run, draft through lease_drafting() and then, if a tracking start was given, call record_new_lease_tracking through rent_posting().2 with the lease's term.start and the clock's today.
- In discard_lease_in, inside the same store.run, also call tracking.remove(lease_id) after the Leasing discard.
- In list_leases_in read held_lease_ids() through rent_posting() and add `needs_tracking_start: bool` (camelCase needsTrackingStart) to LeaseRowDto.
- Make parse_date/iso_date pub(super) in leases.rs and import them in billing.rs instead of duplicating them. Add the set_tracking_start(leaseId, trackingStart, openingBalance) command and set_tracking_start_in helper, which reads the lease's term.start and calls core set_tracking_start.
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
- src-tauri/src/commands/leases.rs
- src-tauri/src/commands/billing.rs
- src-tauri/src/error.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/tracking_start_commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/leaseFixture.ts
- src-tauri/tests/lease_lifecycle_commands.rs (calls draft_lease_in(&session, LeaseTerms{..}); input type changes to DraftLeaseTerms)
- src-tauri/tests/leasing_refusals.rs (calls draft_lease_in with LeaseTerms; input type changes)
- ui/src/screens/PropertiesScreen.test.tsx (builds LeaseRowDto literal (:433) without needsTrackingStart; typecheck fails)
- ui/src/screens/TenantsScreen.test.tsx (builds LeaseRowDto literal (:232) without needsTrackingStart; typecheck fails)
- ui/src/screens/leaseDisplay.test.ts (builds LeaseRowDto literal (:45) without needsTrackingStart; typecheck fails)

**How to verify**
- **Entered two-year-old lease with opening balance 0 posts no past rent and shows no arrears** — src-tauri/tests/tracking_start_commands.rs uses a FixedClock session, drafts a lease with term.start 2 years before today, trackingStart = first day of today's period and openingBalance 0, signs it, locks and unlocks, and asserts the ledger has exactly 1 RentCharge (not ~24) and its OpeningBalance is 0
- **Held rows show and clear; set_tracking_start enforces its rules** — An old vault built with migrations()[..5] in the Session dir lists its leases with needsTrackingStart true; a lease drafted afterwards lists false
- **Lease and tracking record are written and removed together** — Drafting with a trackingStart before term.start is refused and leaves no new Draft lease (list_leases_in count unchanged)
- **New Billing refusals mapped; all others stay redacted** — error.rs appends TrackingStartBeforeTermStart, TrackingStartInFuture and TrackingStartAlreadySet after RenewalStartsInPast, and a billing_refusal mapper handles only those

**Done when** — Tracking start and opening balance can be set at lease entry and on Held leases through Tauri commands, proven by src-tauri/tests/tracking_start_commands.rs passing., and every check under *How to verify* passes its bar.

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

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| ac-entered-lease-posts-no-past-rent | Caller criterion, verbatim: "Adding a lease that started 2 years ago with an opening balance of 0 posts no past rent and shows no arrears", through the draft_lease command including its JSON shape. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | src-tauri/tests/tracking_start_commands.rs uses a FixedClock session, drafts a lease with term.start 2 years before today, trackingStart = first day of today's period and openingBalance 0, signs it, locks and unlocks, and asserts the ledger has exactly 1 RentCharge (not ~24) and its OpeningBalance is 0<br>The same test asserts the core arrears(...) query, run through the session store with the session's today before the due date, returns no row for that lease<br>A serde_json test deserializes {"unitId":..,"tenantIds":..,"start":..,"end":..,"rent":..,"dueDay":..,"deposit":..,"trackingStart":"YYYY-MM-DD","openingBalance":0} into the draft_lease input and gets both fields (LeaseTerms uses `rename_all = "camelCase"`; the new wrapper needs the same)<br>A lease drafted without the two fields is billed from term.start | DraftLeaseTerms lacks #[serde(rename_all = "camelCase")]; serde ignores the unknown trackingStart key, and the Rust-struct test never notices because it skips JSON<br>openingBalance is sent but trackingStart left out and the command quietly uses term.start instead of refusing with Validation | 8 |
| held-rows-and-set-once | list_leases must flag exactly the Held leases, and set_tracking_start must refuse every invalid case with its own ErrorKind. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | An old vault built with migrations()[..5] in the Session dir lists its leases with needsTrackingStart true; a lease drafted afterwards lists false<br>After set_tracking_start the row shows false; a second call returns ErrorKind::TrackingStartAlreadySet (test named inv_b10_...)<br>A date before term.start gives TrackingStartBeforeTermStart, a date after today gives TrackingStartInFuture, and a malformed date gives Validation with the existing text 'enter each date as YYYY-MM-DD'<br>Each refusal message contains no lease id | needsTrackingStart is computed as 'has no ledger yet', so every new lease is flagged until its first posting<br>parse_date is copied into billing.rs instead of made pub(super), and the copy accepts '2026-1-5' | 8 |
| one-transaction-and-discard-cleanup | The Draft lease and its tracking record must be one transaction, and discard must leave no record a reused id could inherit. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | Drafting with a trackingStart before term.start is refused and leaves no new Draft lease (list_leases_in count unchanged)<br>Discarding a Draft that had a tracking record leaves no record, and a new lease drafted with the reused id has needsTrackingStart false and posts from its own term.start<br>draft_renewal still takes plain LeaseTerms: a renewal never creates a tracking record<br>src-tauri reaches tracking only through rent_posting() and core use cases; grep finds no SQL in src-tauri/src | The lease is drafted in one store.run and the tracking record written in a second, so a tracking refusal leaves an orphan Draft<br>discard_lease_in removes the lease but not the tracking record, so a reused id inherits a stale opening balance | 8 |
| refusal-mapping-stays-redacted | Only the three tracking refusals get their own ErrorKinds; every other Billing error must still reach the webview as the generic Domain text. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | error.rs appends TrackingStartBeforeTermStart, TrackingStartInFuture and TrackingStartAlreadySet after RenewalStartsInPast, and a billing_refusal mapper handles only those<br>A test maps some other BillingError (e.g. NonPositivePayment) and gets ErrorKind::Domain with 'the change breaks one of the rules for these records'<br>ui/src/ipc/contract.ts LeaseRowDto has needsTrackingStart: boolean, and every LeaseRowDto literal in ui tests (leaseFixture.ts, PropertiesScreen.test.tsx, TenantsScreen.test.tsx, leaseDisplay.test.ts) sets it, so `cd ui && npm run typecheck` passes | The AppError::Billing(_) arm is changed to pass error.to_string() through, leaking Debug ids from older variants such as 'entry {0:?} is not a charge'<br>needsTrackingStart is added to the fixture only, and typecheck fails in the three test files that build rows by hand | 8 |

Healer hint: If trackingStart seems ignored from the UI, add #[serde(rename_all = "camelCase")] to the DraftLeaseTerms wrapper and prove it with a serde_json deserialize test.

</details>

### Phase 5 — Show tracking start and Post rent on Leases

Technical ID: `tracking-start-ui` · Billing · interface · medium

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
- ui/src/screens/DraftLeaseForm.tsx
- ui/src/screens/TrackingStartForm.tsx
- ui/src/screens/PostRentButton.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/TrackingStartPanels.test.tsx
- ui/src/screens/PostRentButton.test.tsx
- ui/src/screens/LeasesScreen.test.tsx
- ui/src/styles/screens/leases.css

**How to verify**
- **Draft form sends tracking fields exactly as typed** — TrackingStartPanels.test.tsx asserts the draft_lease call's terms has trackingStart and openingBalance 50000 for '500' Owed, -50000 for '500' Credit, and 0 for '0'
- **Held rows get the badge and the Set tracking start panel** — A test renders one row with needsTrackingStart true and one false and finds the pill and button only in the first row
- **Post rent shows only what Rust returns** — PostRentButton.test.tsx mocks post_due_rent to {posted: 3} and finds 'Posted 3 rent charges'; with {posted: 0} it shows the 0 count
- **UI stays a thin display layer under the CSP** — grep finds no `style=` or `<style` in DraftLeaseForm.tsx, TrackingStartForm.tsx or PostRentButton.tsx

**Done when** — The Leases page lets the user enter or set a tracking start and run Post rent, proven by ui/src/screens/TrackingStartPanels.test.tsx and PostRentButton.test.tsx passing under npm test., and every check under *How to verify* passes its bar.

**Depends on** — Add tracking start to entry and held rows

**Guards**
- g3: the UI only parses typed text into minor units and shows the count Rust returns; it computes no balances or dates.
- g4: no <style> tags or inline style=; new rules go in the existing per-screen styles/screens/leases.css (stays well under 400 lines).
- g5: typecheck, vitest and build pass; tests mock invoke and use no WebDriver.
- g2: no command or ErrorKind changes in this phase.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| draft-form-sends-exact-fields | The Draft lease panel must send trackingStart and a signed openingBalance only when filled, with Credit as negative minor units. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | TrackingStartPanels.test.tsx asserts the draft_lease call's terms has trackingStart and openingBalance 50000 for '500' Owed, -50000 for '500' Credit, and 0 for '0'<br>With both fields blank, the terms object has neither key (not null, not "")<br>Typing '-500' in the amount shows an inline error and makes no draft_lease call; toMinorUnits accepts digits only (money.ts `/^(\d+)(?:\.(\d{1,2}))?$/`)<br>The existing LeasesScreen.test.tsx draft tests still pass; `git diff` of that file changes only selectors, no removed expect | Credit is applied by prefixing '-' to the text before toMinorUnits, which returns null, so the opening balance is silently dropped<br>Blank fields are sent as trackingStart: "", which Rust refuses as Validation | 8 |
| held-row-affordances | Only needsTrackingStart rows show 'Needs tracking start' and 'Set tracking start', and that panel calls set_tracking_start and shows refusals. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A test renders one row with needsTrackingStart true and one false and finds the pill and button only in the first row<br>Submitting the panel calls set_tracking_start with {leaseId, trackingStart, openingBalance}, and on success list_leases is called again<br>A mocked TrackingStartAlreadySet refusal is shown inside the panel and the panel stays open<br>The panel is a 'setTrackingStart' kind in the LeasesScreen Panel union rendered through <SlideOver>, like the existing end/changeRent/renew kinds | The button is shown on every Draft row instead of on needsTrackingStart rows<br>The panel closes on refusal because submitPanel's refusal handler is skipped | 8 |
| post-rent-shows-rust-count | The Post rent button must show the posted count from post_due_rent and the refusal text, doing no counting of its own. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | PostRentButton.test.tsx mocks post_due_rent to {posted: 3} and finds 'Posted 3 rent charges'; with {posted: 0} it shows the 0 count<br>A mocked refusal shows its message and no count<br>The button is disabled while the call is running, so a double click makes one call | The count is worked out by re-listing ledgers in the UI<br>A double click sends two post_due_rent calls | 8 |
| ui-layer-and-csp | New UI files must parse input only, do no date or money math, and use no inline styles (g3, g4). Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | grep finds no `style=` or `<style` in DraftLeaseForm.tsx, TrackingStartForm.tsx or PostRentButton.tsx<br>grep finds no `new Date(` or date arithmetic in the new files; no default tracking start is computed in the UI<br>New rules live in ui/src/styles/screens/leases.css, which stays under 400 lines<br>The DraftForm function (LeasesScreen.tsx `function DraftForm`) is moved into DraftLeaseForm.tsx, and LeasesScreen.tsx is shorter than its current 606 lines | The tracking start field defaults to the first of this month, worked out with new Date() in the form<br>The pill gets an inline style for its colour instead of a pill class | 7 |

Healer hint: If the extracted DraftLeaseForm breaks existing draft tests, keep the same labels and form name ('Draft lease') so only moved selectors change, and fix Credit by negating the minor-unit number, not the text.

</details>

### Phase 6 — Record a payment with allocation preview

Technical ID: `record-payment-slice` · Billing · cross-cutting · medium

**Goal** — Add core preview_payment and record_lease_payment in lease_account.rs (including the Draft/Signed refusal), expose them as the preview_payment and record_payment Tauri commands with their ErrorKinds, and add the page-owned Record payment panel on the Leases page. The preview is the same record_payment run on a cloned ledger, so the preview equals what is saved.

**Why** — Recording a payment needs an allocation preview that cannot drift from the real allocation. Running LeaseLedger::record_payment on a clone guarantees that (one allocation path, h3). The not-billed-yet rule is a Billing rule, so it is checked in core through LeaseTermsQuery (a lease is billable only if leases_to_post lists it), as post_due_rent already does, and is core-tested. One vertical slice from core use case to command to panel delivers one capability: the user records a payment after seeing its split. It is cross-cutting because it runs from core to UI for that one deliverable.

**Changes**
- Append BillingError variant LeaseNotBilledYet to billing/domain/errors.rs with an id-free message.
- In lease_account.rs add preview_payment(terms: &dyn LeaseTermsQuery, ledgers, tracking, lease_id, date, amount, today) -> PaymentSplit { allocations: Vec<{charge_id, period, amount}>, credit: Money }. Before loading any ledger it refuses a Held lease with LeaseNeedsTrackingStart and a lease that terms.leases_to_post(today) does not list (Draft or Signed) with LeaseNotBilledYet. It then loads the ledger (or a new one in the amount's currency), applies any Pending opening balance with apply_pending_opening_balance, clones the ledger, calls record_payment on the clone, and reads the allocations appended after the original allocations().len() plus unallocated(new_id).
- Add record_lease_payment(terms, ledgers, tracking, lease_id, date, amount, payer, today) in the same module. It runs the same checks and steps on the real ledger, saves it, removes the tracking record if a Pending opening balance was applied, and returns the PaymentSplit actually saved. Other refusals come from the ledger: DatedBeforeOpeningBalance (before tracking start), NonPositivePayment and CurrencyMismatch.
- Core unit tests in lease_account.rs cover preview == saved for a ledger with an OpeningBalance, charges and a partial payment; the Held refusal; the LeaseNotBilledYet refusal on a Draft lease with nothing written; the currency mismatch; and a payment on a Pending lease leaving the OpeningBalance as entry 1 and the Payment as entry 2 with the record removed.
- In commands/billing.rs add preview_payment(leaseId, amount, date) and record_payment(leaseId, amount, date, paidBy) (paidBy maps to the existing payer field), with DTOs. They build Money in the installation currency, use parse_date/iso_date, and run in store.run through rent_posting(), passing RepositoryLeaseTerms(leases) and the session clock's today.
- Append ErrorKinds LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment and LeaseNotBilledYet, in that order, to error.rs and extend billing_refusal to map each from its BillingError variant. CurrencyMismatch and any other BillingError still map to Domain.
- Register the two commands in build.rs, generate_handler! and capabilities, and bump the commands.rs count from 27 to 29.
- Mirror the two commands, their arg keys, the PaymentSplit DTO (passing `allocations / credit (PaymentSplit)` through `ui/src/ipc/contract.ts`, which drops it today) and the four new ERROR_KINDS, in the same order, in contract.ts.
- Write src-tauri/tests/payment_commands.rs. Cover: preview then record give identical allocations, oldest charge first, with the remainder as Credit; a preview leaves the stored ledger and a Pending record unchanged; a Held lease is refused; a Draft is refused with LeaseNotBilledYet and no ledger is created, and after discarding the Draft a new lease reusing its id is still refused with nothing inherited; a payment before the tracking start is refused; amount 0 is refused; the handoff: open an old vault built with migrations()[..5] holding an Active lease, call set_tracking_start (record becomes Pending), call record_payment before post_due_rent, assert through tx.rent_posting() that the OpeningBalance is entry 1 and the Payment entry 2, then post_due_rent_in succeeds with exactly one OpeningBalance.
- Create RecordPaymentForm.tsx with Amount, Date and optional 'Paid by' fields. A 'Preview allocation' action calls preview_payment and lists each charge period with the amount applied plus 'Left as credit'. Save calls record_payment. Refusals (LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment, LeaseNotBilledYet) show in the panel. Editing a field clears the shown preview.
- Add a 'recordPayment' kind to the LeasesScreen Panel union, opened from a new LeaseRow 'Record payment' button and rendered through <SlideOver>. Show the button only on Active or Ended rows that are not needsTrackingStart (hide on Draft and Signed).
- Create styles/screens/ledger.css for the preview list and import it in styles/index.css.
- Write RecordPaymentForm.test.tsx: the preview shows the mocked split; save sends paidBy; each refusal is shown; editing clears the preview; the 'Record payment' button shows only on Active/Ended rows that are not needsTrackingStart.

**Files / areas**
- crates/rentbook-core/src/billing/application/lease_account.rs
- crates/rentbook-core/src/billing/application/mod.rs
- crates/rentbook-core/src/billing/domain/errors.rs
- src-tauri/src/commands/billing.rs
- src-tauri/src/error.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/payment_commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/RecordPaymentForm.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/RecordPaymentForm.test.tsx
- ui/src/styles/screens/ledger.css
- ui/src/styles/index.css

**How to verify**
- **Preview equals what is saved and saves nothing** — src-tauri/tests/payment_commands.rs asserts the allocations and credit from preview_payment equal those returned by record_payment for the same input, oldest charge first, remainder as credit
- **Payment refusals are typed, early and id-free** — A Held lease gives LeaseNeedsTrackingStart; a Draft or Signed lease gives LeaseNotBilledYet and no ledger is created for it
- **A payment before posting hands the opening balance off once** — payment_commands.rs opens an old vault built with migrations()[..5] holding an Active lease (Held after migration 0007), calls set_tracking_start so its record becomes Pending, records a payment before any posting, and asserts through the session store's tx.rent_posting() that the ledger's first entry is the OpeningBalance, the second the Payment, and the tracking record is gone
- **Record payment previews from Rust and never shows a stale preview** — RecordPaymentForm.test.tsx calls 'Preview allocation' and asserts preview_payment got {leaseId, amount, date} with amount in minor units, and that each mocked period and amount and the 'Left as credit' value appear formatted with formatMinor
- **Record payment row action follows lease status and the CSP** — A test shows 'Record payment' on Active and Ended rows with needsTrackingStart false, and not on Draft, Signed or needsTrackingStart rows

**Done when** — A payment can be previewed and recorded from the Leases page, with the core-computed allocation preview equal to what is saved, proven by src-tauri/tests/payment_commands.rs (preview == saved, refusals, Pending handoff), the lease_account.rs core tests and ui/src/screens/RecordPaymentForm.test.tsx passing., and every check under *How to verify* passes its bar.

**Depends on** — Add tracking start to entry and held rows, Show tracking start and Post rent on Leases

**Guards**
- g1: preview_payment and record_payment are added in build.rs, generate_handler! and capabilities, and commands.rs:671 goes from 27 to 29 in this phase.
- g2: contract.ts mirrors the two commands' arg keys, the PaymentSplit DTO and the appended ERROR_KINDS in the same phase.
- g3: the preview split and credit come from Rust and are only formatted with formatMinor; the UI only parses the typed amount into minor units.
- g4: preview list styles go in a new per-screen styles/screens/ledger.css imported from index.css; no inline style= or <style>.
- g5: typecheck, vitest with invoke mocked, and build pass after the contract.ts and panel changes.
- g8: core module uses only ports and LeaseTermsQuery; no SQL outside rentbook-store; no new core deps.
- g10: four ErrorKinds are appended at the end, after the tracking-start kinds, in this exact order: LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment, LeaseNotBilledYet; each has an id-free message, is first used by the Record payment panel, and ERROR_KINDS in contract.ts mirrors the same order.
- g11: tests use invented fixtures, and any test of an existing invariant (oldest-first allocation, INV-B10 first entry) reuses that INV id in its name.
- g13: recording a payment only appends ledger entries and allocations.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| preview-equals-saved-and-writes-nothing | preview_payment must use the same record_payment path on a clone and leave storage untouched; record_payment must save exactly the previewed split. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | src-tauri/tests/payment_commands.rs asserts the allocations and credit from preview_payment equal those returned by record_payment for the same input, oldest charge first, remainder as credit<br>The lease's stored ledger entries and allocations, read through the session store's tx.rent_posting(), are identical before and after a preview_payment call<br>Previewing on a lease with a Pending opening balance leaves the tracking record Pending and writes no OpeningBalance<br>Core tests in lease_account.rs cover preview == saved for a ledger with an OpeningBalance, charges and a partial payment | preview_payment applies the Pending opening balance to the real ledger and saves it, so a preview alone changes the ledger<br>The preview reimplements oldest-first allocation instead of calling LeaseLedger::record_payment on a clone, and differs when existing Credit is present | 8 |
| payment-refusals-typed-and-id-free | Each refusal must reach the webview as its own ErrorKind with an id-free message, and a refused call must write nothing. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A Held lease gives LeaseNeedsTrackingStart; a Draft or Signed lease gives LeaseNotBilledYet and no ledger is created for it<br>lease_account.rs refuses a lease that terms.leases_to_post(today) does not list with BillingError::LeaseNotBilledYet before any ledger is loaded or written, proven by a core unit test on a Draft lease; commands/billing.rs only maps that variant to ErrorKind::LeaseNotBilledYet and reads no lease status itself<br>Discarding a Draft and drafting a new lease that reuses its id: record_payment is still refused with LeaseNotBilledYet and no ledger or tracking record exists for that id<br>A date before the tracking start gives PaymentBeforeTrackingStart; the core DatedBeforeOpeningBalance text ('entry dated {date} is before the opening balance dated {opening}') is not passed through<br>Amount 0 gives NonPositivePayment (from LeaseLedger::record_payment's NonPositivePayment check)<br>The new kinds are appended after the tracking-start kinds in error.rs; any other BillingError still maps to Domain | LeaseNotBilledYet is checked after the Pending opening balance is applied, so a refused payment on a Draft still writes an OpeningBalance<br>PaymentBeforeTrackingStart is mapped from the core message text with string matching instead of the error variant<br>The Draft/Signed check lives only in the Tauri command, so core record_lease_payment still accepts a payment on a Draft and no core test covers the rule | 8 |
| pending-opening-balance-handoff | When a payment is the first ledger write, its OpeningBalance must be the first entry and the Pending record removed, so later posting does not add a second one. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | payment_commands.rs opens an old vault built with migrations()[..5] holding an Active lease (Held after migration 0007), calls set_tracking_start so its record becomes Pending, records a payment before any posting, and asserts through the session store's tx.rent_posting() that the ledger's first entry is the OpeningBalance, the second the Payment, and the tracking record is gone<br>The test then runs post_due_rent_in and asserts it succeeds with exactly one OpeningBalance in the ledger (LeaseLedger::post_opening_balance would refuse a second with OpeningBalanceNotFirst)<br>lease_account.rs calls the shared apply_pending_opening_balance helper from tracking_start.rs instead of its own copy, and imports only crate::, time and thiserror | record_lease_payment applies the opening balance but forgets to remove the Pending record, so the next unlock's posting fails with OpeningBalanceNotFirst and shows the posting warning every time<br>The payment is appended before the opening balance, and INV-B10 makes the OpeningBalance impossible to add later | 8 |
| preview-then-save-flow | The Record payment panel must show the preview exactly as returned, clear it on any edit, and send exactly what was typed. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | RecordPaymentForm.test.tsx calls 'Preview allocation' and asserts preview_payment got {leaseId, amount, date} with amount in minor units, and that each mocked period and amount and the 'Left as credit' value appear formatted with formatMinor<br>Changing amount, date or Paid by after a preview removes the shown preview<br>Save calls record_payment with paidBy equal to the typed text; a blank Paid by is sent as null or left out, never ""<br>Mocked LeaseNeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment and LeaseNotBilledYet refusals are each shown in the panel | The preview stays on screen after the amount is changed, so the user saves an allocation different from the one shown<br>Paid by is sent as payer, which the record_payment arg check in contract.test.ts rejects | 8 |
| record-payment-row-action-and-csp | Record payment appears only on rows that can be paid, the panel uses the page-owned SlideOver pattern, and styles go in a stylesheet. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A test shows 'Record payment' on Active and Ended rows with needsTrackingStart false, and not on Draft, Signed or needsTrackingStart rows<br>The Record payment panel is a new kind in the LeasesScreen Panel union next to the existing kind: "renew" and renders through <SlideOver><br>ui/src/styles/screens/ledger.css exists and is imported in ui/src/styles/index.css; grep finds no `style=` or `<style` in RecordPaymentForm.tsx<br>RecordPaymentForm lives in its own file, so LeasesScreen.tsx gains only the Panel kind, button and SlideOver mount | Record payment is hidden only on needsTrackingStart rows and still shown on Draft rows, which Rust refuses with LeaseNotBilledYet<br>ledger.css is created but not imported, so the table is unstyled in the build | 8 |

Healer hint: If posting fails after a first payment, record_lease_payment applied the Pending opening balance without removing the tracking record in the same store.run; remove it there. If the preview test fails after edits, clear the stored preview in every field's onChange. If a Draft payment writes anything, move the leases_to_post check before the ledger load.

</details>

### Phase 7 — Show the lease ledger

Technical ID: `lease-ledger-slice` · Billing · cross-cutting · medium

**Goal** — Add core lease_ledger_view in lease_account.rs (including the Pending opening-balance line), expose it as the get_lease_ledger Tauri command, and add the page-owned Ledger panel on the Leases page that lists the lease's entries with allocations, each charge's outstanding, the total outstanding and Credit, all exactly as returned.

**Why** — The ledger view needs per-charge outstanding, total outstanding and Credit worked out by the core, because the UI may not do money math. One read-only vertical slice from core view to command to panel delivers one capability: the user reads a lease's ledger. It depends on record-payment-slice because its tests read ledgers after recorded payments, it extends lease_account.rs, commands/billing.rs and ledger.css created there, and the commands.rs count continues from 29. It is cross-cutting because it runs from core to UI for that one deliverable.

**Changes**
- In lease_account.rs add lease_ledger_view(ledgers, tracking, lease_id) -> LedgerView { lines (in ledger order, each with kind OpeningBalance/RentCharge/Payment/Reversal/WriteOff/DepositTransfer/Adjustment, date, period, amount, payer, note, its allocations against charges, outstanding for charges, and pending), total_outstanding, credit }, built from entries(), allocations(), outstanding(), credit() and total_outstanding().
- When the lease's tracking record is Pending (opening balance entered but not yet posted), lease_ledger_view returns that opening balance as a first line marked pending: true and counts it in total_outstanding (positive) or credit (negative); nothing is written to the ledger. Core unit tests cover a ledger with an OpeningBalance, charges and a partial payment, and the Pending line.
- In commands/billing.rs add get_lease_ledger(leaseId) with its LedgerView DTO, run in store.run through rent_posting(); it needs no new ErrorKind.
- Register get_lease_ledger in build.rs, generate_handler! and capabilities, and bump the commands.rs count from 29 to 30.
- Mirror get_lease_ledger, its arg keys and the LedgerView DTO in contract.ts, passing `totalOutstanding / credit / pending (LedgerView)` through `ui/src/ipc/contract.ts`, which drops it today.
- Add get_lease_ledger cases to src-tauri/tests/payment_commands.rs: lines order and outstanding/credit after a partial payment and after an overpayment; the 2-years-ago lease with opening balance 0 shows total outstanding 0 after posting; a Pending opening balance appears as a pending first line and the stored ledger is unchanged; discarding a Draft then drafting a new lease that reuses its id shows no inherited ledger lines.
- Create LedgerPanel.tsx, which calls get_lease_ledger and renders lines in order: kind, date, period, amount formatted with formatMinor, allocations under their payment, and outstanding on charges, then the total outstanding and Credit. It does no arithmetic. A line with pending: true gets a 'pending' marker.
- Add a 'ledger' kind to the LeasesScreen Panel union, opened from a new 'Ledger' button on every LeaseRow and rendered through <SlideOver>.
- Add the ledger table rules to styles/screens/ledger.css.
- Write LedgerPanel.test.tsx: lines, allocations, outstanding and credit appear exactly as mocked; a pending line shows its marker; 'Ledger' shows on every row.

**Files / areas**
- crates/rentbook-core/src/billing/application/lease_account.rs
- src-tauri/src/commands/billing.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/payment_commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/LedgerPanel.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/LedgerPanel.test.tsx
- ui/src/styles/screens/ledger.css

**How to verify**
- **The ledger of a two-year-old lease with opening balance 0 shows no arrears** — payment_commands.rs drafts the 2-years-ago lease with opening balance 0, posts, and asserts get_lease_ledger's first line is an OpeningBalance of 0, no line has a period before the tracking start's period, and no charge line with a due date before today has outstanding above 0
- **Ledger panel shows get_lease_ledger as returned** — LedgerPanel.test.tsx mocks lines of several kinds and asserts they render in the mocked order with kind, date, period and formatMinor amounts
- **Ledger row action and panel follow the page pattern and the CSP** — A test shows 'Ledger' on every row, including Draft, Signed and needsTrackingStart rows

**Done when** — A lease's ledger, with per-charge outstanding, total outstanding, Credit and any Pending opening balance, can be read from the Leases page, proven by the get_lease_ledger cases in src-tauri/tests/payment_commands.rs, the lease_ledger_view core tests and ui/src/screens/LedgerPanel.test.tsx passing., and every check under *How to verify* passes its bar.

**Depends on** — Record a payment with allocation preview

**Guards**
- g1: get_lease_ledger is added in build.rs, generate_handler! and capabilities, and commands.rs:671 goes from 29 to 30 in this phase.
- g2: contract.ts mirrors get_lease_ledger's arg keys and the LedgerView DTO in the same phase; ERROR_KINDS is unchanged.
- g3: lines, outstanding, totalOutstanding and credit come from Rust and are only formatted; LedgerPanel does no arithmetic.
- g4: ledger table rules go in the existing per-screen styles/screens/ledger.css (created by record-payment-slice); no inline style= or <style>.
- g5: typecheck, vitest with invoke mocked, and build pass.
- g8: core view uses only ports; no SQL outside rentbook-store; no new core deps.
- g10: no new ErrorKind; ERROR_KINDS unchanged.
- g11: tests use invented fixtures.
- g13: reading the ledger writes nothing; the Pending line is computed, never stored.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| ac-ledger-shows-no-arrears | Caller criterion, verbatim: "Adding a lease that started 2 years ago with an opening balance of 0 posts no past rent and shows no arrears", as get_lease_ledger shows it. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | payment_commands.rs drafts the 2-years-ago lease with opening balance 0, posts, and asserts get_lease_ledger's first line is an OpeningBalance of 0, no line has a period before the tracking start's period, and no charge line with a due date before today has outstanding above 0<br>For a lease with a Pending opening balance, get_lease_ledger returns it as a first line marked pending: true, counted in totalOutstanding (positive) or credit (negative), and the stored ledger is unchanged<br>After a partial payment and after an overpayment, the per-charge outstanding, totalOutstanding and credit match the core's outstanding()/total_outstanding()/credit() | The pending opening balance line is shown but left out of totalOutstanding<br>Lines are sorted by date instead of ledger order, so a payment dated the same day as a charge appears before it | 8 |
| ledger-renders-verbatim | LedgerPanel must render every line, allocation, outstanding, total and credit from the response with no arithmetic. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | LedgerPanel.test.tsx mocks lines of several kinds and asserts they render in the mocked order with kind, date, period and formatMinor amounts<br>Allocations appear under their payment line and outstanding appears on charge lines only<br>totalOutstanding and credit show the mocked values, even when they do not equal any sum of the lines<br>A line with pending: true shows a 'pending' marker<br>grep finds no reduce( or arithmetic on amounts in LedgerPanel.tsx | The total is summed from line outstanding values in the UI (g3), which the 'not equal to the sum' mock catches<br>Lines are re-sorted by date in the UI | 8 |
| ledger-row-action-and-csp | Ledger opens from every lease row through the page-owned SlideOver pattern, and its styles go in the shared ledger stylesheet. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable. | A test shows 'Ledger' on every row, including Draft, Signed and needsTrackingStart rows<br>The Ledger panel is a new kind in the LeasesScreen Panel union next to the existing kind: "renew" and renders through <SlideOver><br>The ledger table rules are in ui/src/styles/screens/ledger.css; grep finds no `style=` or `<style` in LedgerPanel.tsx<br>LedgerPanel lives in its own file, so LeasesScreen.tsx gains only the Panel kind, button and SlideOver mount | 'Ledger' is shown only on rows that can be paid, so a Draft lease's Pending opening balance cannot be viewed<br>The ledger table is styled with inline style= in LedgerPanel.tsx instead of ledger.css | 8 |

Healer hint: If the ledger test fails on totals, render totalOutstanding/credit from the response instead of summing lines; if the Pending line is missing from totals, add it in lease_ledger_view, not in the UI.

</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: LeaseLedger money API | present — crates/rentbook-core/src/billing/domain/lease_ledger.rs: new(lease_id, currency) :37; restore(parts) :50; post_opening_balance(&mut self, date: Date, amount: Money, note: Option<String>) -> Result<LedgerEntryId,_> :137 (refused with OpeningBalanceNotFirst if any entry exists); post_rent_charge(period, date, amount) -> PostOutcome{Posted(id)\|AlreadyPosted} :156; record_payment(date, amount: Money (positive), payer: Option<String>) -> LedgerEntryId :180; outstanding(charge_id) :92; unallocated(credit_id) :97; credit() :102; open_charges() -> Vec<OpenCharge{charge_id,period,outstanding}> :108; total_outstanding() :113; tracking_start() -> Option<Date> = date of first entry if it is OpeningBalance :119; entries() :78; allocations() :87; balance() :83. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/domain/lease_ledger.rs | No new ledger rules needed for OB/charge/payment; the app layer only wires these. Ledger view DTO can be built entirely from entries()+allocations()+outstanding()/credit()/total_outstanding(). |
| needs: allocation preview (dry run) | missing as a method, but trivially possible — LeaseLedger derives Clone (:27) and record_payment is pure in-memory (append_and_settle :402, prepare :410 checks currency and DatedBeforeOpeningBalance). Cloning, calling record_payment on the clone, and reading the allocations appended after the original allocations().len() plus unallocated(new_id) gives the exact split. No preview fn/type exists in core today. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/domain/lease_ledger.rs | Add a core Billing application fn (e.g. preview_payment) that clones the ledger and runs record_payment, returning allocations + remainder; the save path must use the same record_payment so preview == saved (h3 one-path). |
| conflict: payment note vs payer | record_payment takes `payer: Option<String>`, not a note (lease_ledger.rs:180-195); LedgerEntry has separate note and payer fields (ledger_entry.rs:18-28) and replay re-passes stored.payer (:298). The task's 'optional note' has no slot on Payment. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/domain/lease_ledger.rs | Plan must decide: map the panel's note to payer (no core change) or extend record_payment+replay with a note (core change, restore replay must stay consistent). Recommend deciding explicitly in PLAN. |
| needs: core refusals for payment | present partially — payment before tracking start: BillingError::DatedBeforeOpeningBalance (errors.rs, raised in prepare via ensure_not_before_opening_balance); other currency: MoneyError::CurrencyMismatch via ensure_ledger_currency (lease_ledger.rs ~420); non-positive: NonPositivePayment. A lease without an OpeningBalance has no date floor (a payment before term.start is accepted). No 'held lease' refusal exists anywhere. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/domain/errors.rs | Held-lease refusal must be added in the record-payment use case. Currency mismatch is unreachable from the app if the command builds Money in the installation currency (as change_rent_in does, commands/leases.rs:257-259); test it at core level or via an internal path. |
| needs: post_due_rent | present — billing/application/rent_poster.rs:11 `pub fn post_due_rent(terms: &dyn LeaseTermsQuery, ledgers: &mut dyn LeaseLedgerRepository, clock: &dyn Clock) -> Result<usize, AppError>` returns count newly posted; iterates terms.leases_to_post(today); creates LeaseLedger::new on first post (:18-20); reads tracking start from ledger.tracking_start() (:21) and skips periods with first_day < start (:23); saves every listed ledger even if nothing posted (:31). Tests already cover twice-run=0 (:170) and 2-years-ago OB 0 (:183) and mid-month start (:197). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/rent_poster.rs | Reuse as-is for posting; the held-lease skip must be added either to the terms query or to post_due_rent via a Billing-owned port. Note it saves an empty ledger header for every Active lease on first run — an empty ledger can then no longer distinguish 'fresh' from 'held' (supports the flag approach). |
| needs: LeaseTermsQuery | present — leasing/application/lease_terms_query.rs:28; leases_to_post lists Active leases and Ended leases with actual_end (is_postable :60-66); Draft/Signed never listed. LeaseToPost{lease_id,currency,due_day,rents:Vec<(RentPeriod,Money)>} :12. Lease::billable_periods (lease.rs:294) starts at the first rent-schedule period and explicitly leaves the opening-balance cutoff to Billing (doc comment lease.rs:292-293). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/lease_terms_query.rs | Held leases of any status flow through leases_to_post today; skipping must be added. Ended held leases will post back to actual_end once a tracking start is set (risk noted in analysis) — needs a test. |
| needs: app-level post use case / wiring | missing — post_due_rent is not called anywhere in src-tauri (grep of src-tauri/src finds no post_due_rent, record_payment, open_charges or ledger reads besides LedgerLastPostedRentPeriod in change_rent_in). No unit-of-work-wrapping use case exists; tests call it via `tx.parts()` + RepositoryLeaseTerms(leases) (rent_poster.rs:129-136). | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/commands/leases.rs | Plan must add the session/unlock call and a post_due_rent command: store.run(\|tx\| { let (l, g) = tx.parts(); post_due_rent(&RepositoryLeaseTerms(l), g, clock) }, &[]). |
| needs: Lease field for tracking start / opening balance | missing — Lease/LeaseParts/NewLease (lease.rs:12-51) have no tracking_start, opening balance or held field; leasing_lease table has none either. The only reference is the doc comment at lease.rs:292-293 saying Billing applies the cutoff. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/domain/lease.rs | Option (b) 'pending values on Lease' would add Billing data to Leasing, against h2 (Billing owns tracking start, read from ledger). Option (a) (ledger at entry) or a Billing-owned pending/held table are the h2-consistent choices. |
| conflict: ledger at draft time vs discard_lease + id reuse | discard_lease (use_cases.rs:105-119) only calls leases.remove; LeaseLedgerRepository has no remove (ports.rs:12-18) and SQLite ledger save is append-only (ledger_repository.rs:205-245); billing_ledger has no FK to leasing_lease (h7). SqliteLeaseRepository::next_id = MAX(id)+1 over leasing_lease, with highest_removed kept only per repository instance i.e. per transaction (lease_repository.rs:39-41, 279-305). So discarding the highest-id Draft frees its id for the NEXT command, and a new lease would inherit the orphaned ledger with its OpeningBalance. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/lease_repository.rs | If option (a) is chosen the plan must either: make discard also delete the ledger (new Billing port method + non-append-only delete, breaking the h7 rule), or make next_id also consider billing_ledger ids, or refuse to create a ledger until Signed/first post. Option (b) with a Billing-owned pending row needs the same cleanup on discard. This must be an explicit PLAN decision. |
| conflict: UoW accessor for draft + opening balance | UnitOfWorkTransaction::lease_drafting() returns (&mut LeaseRepository, &PropertyRepository, &TenantRepository) with no ledger access (core application/unit_of_work.rs:44-51; store unit_of_work.rs:88-97); parts() returns (leases, ledgers) without properties/tenants. h10 decision: grow through separate accessors, not by widening parts(). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/application/unit_of_work.rs | Drafting with an opening balance in one transaction needs either two sequential borrows inside the same run closure (draft via lease_drafting, then OB via parts().1 — works since both are in one tx) or a new accessor; the plan should use the sequential approach to avoid trait changes, and must update both InMemory and Sqlite UoW plus the contract suite if an accessor is added. |
| needs: store schema | present — 0002 leasing_lease(id, unit_id, term_start, term_end, due_day, deposit_minor, deposit_currency, status, end_reason, actual_end, renewed_from_id); 0003 billing_ledger(lease_id PK, currency) + billing_entry(lease_id, entry_id, type, amount_minor, currency, period, date, note, payer, reverses_entry_id) with unique one_rent_charge_per_period + billing_allocation. Migrations registered in a fixed array `static MIGRATIONS: [Migration; 5]` (migrations/mod.rs). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/migrations/mod.rs | 0007 = new file 0007_*.sql + bump array to [Migration; 6] with Migration::new(7, include_str!(...)). A held flag fits a Billing-owned table (e.g. billing_held_lease(lease_id) populated by INSERT … SELECT id FROM leasing_lease) so Leasing stays clean; ALTER TABLE ADD COLUMN … DEFAULT 0 + UPDATE … =1 mirrors 0006's needs_review precedent. |
| needs: old-schema vault test pattern | present — crates/rentbook-store/tests/address_migration.rs builds a vault with confirm_setup_with(&pending, words, &migrations()[..BEFORE_ADDRESS_MIGRATION]), seeds old shape with raw SQL via vault.connection(), then unlock_with_password_with(dir, PASSWORD, migrations()) and checks schema_migrations count (times_recorded) and re-unlock idempotence; also covers imported older export (import_with_password_with). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/tests/address_migration.rs | Copy this pattern with migrations()[..5] (0002–0006) for the held-lease migration test. Seeding must be raw SQL, since post-0007 repositories may write the new shape. Also test the imported-export path, as INV-S17 did. |
| needs: app-level old-vault test | unknown/feasible — src-tauri dev-deps are only serde_json and tempfile (src-tauri/Cargo.toml); rusqlite is not a direct dep, but rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params::insecure_for_tests} are reachable and UnlockedVault::connection() exposes an inherent execute. Session::unlock_with_password always uses the full rentbook_store::migrations() (session.rs:142-146). | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/Cargo.toml | To prove 'old vault opens and lists leases as needing tracking start' via list_leases_in, build the old vault in the Session's dir with vault fns + migrations()[..5], lock, then Session::unlock_with_password. Adding rusqlite as a pinned (=0.43.0) dev-dep is optional; otherwise use tuple params. |
| needs: unlock hook (h10 pattern) | present — Session::open (session.rs:268-275) runs activate_due_leases in its own store.run and maps failure/skips to Opened{activation_warning} (:277-290, :328-337); every Unlocked entry (confirm_setup :129, unlock_with_password :139, set_new_password :164) goes through open(). Opened has one field activation_warning (:44-48) mirrored in ui contract.ts:64-66. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/session.rs | Add posting as a second, separate store.run after activation inside open(), so a posting failure does not roll back activation; either merge into activation_warning text or add a new Opened field (e.g. postingWarning) which must be mirrored in contract.ts Opened and in App/ShellScreen display. Existing test opened_cleanly() (commands.rs:95) builds Opened literally and will need updating if a field is added. |
| needs: Tauri DTOs | present — LeaseRowDto (commands/leases.rs:33-48: id, unitId, tenantIds, start, end, currentRent, currency, dueDay, deposit, displayStatus, isHoldover, renewalStart, renewalEnd, hasPendingRenewal); LeaseTerms input (:54-62: unitId, tenantIds, start, end, rent, dueDay, deposit); draft_lease(terms) :75; draft_in builds NewLease in installation currency (:274-302). parse_date/iso_date helpers are private to leases.rs (:353-381). | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/commands/leases.rs | Add optional trackingStart/openingBalance to LeaseTerms (serde Option fields) — note LeaseTerms is also used by draft_renewal (renewals should not take an OB); add needsTrackingStart to LeaseRowDto. Put new ledger/payment commands in a new commands/billing.rs (or ledger.rs) and move/share parse_date/iso_date instead of duplicating. |
| needs: existing ledger read model | missing in app — no ledger/payment DTO or command in src-tauri or ui (grep for ledger\|payment\|balance\|credit in ui/src finds nothing). Core has arrears() (billing/application/arrears.rs:31, ArrearsRow/OverdueCharge) and overview_summary, neither exposed with money figures. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/arrears.rs | Ledger view needs a new core read fn (entries + per-charge outstanding + total outstanding + credit) and a new DTO/command; follow overview.rs style (plain fn over ports + today). |
| guard g1: command count | commands.rs:671 asserts declared.len() == 25; build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json allow-* must match. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/tests/commands.rs | Each new command (e.g. post_due_rent, set_tracking_start, preview_payment, record_payment, get_lease_ledger) must be added in all three places and the 25 bumped by the exact number in the same phase. |
| guard g2: contract mirror | ui/src/ipc/contract.test.ts reads lib.rs, error.rs, session.rs and every src-tauri/src/commands/*.rs via import.meta.glob; rustArgKeys parses `pub (async )?fn <cmd>(` params (skipping State<) and camelCases them; COMMAND_ARG_KEYS must equal them; ERROR_KINDS must equal ErrorKind order. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/ipc/contract.test.ts | Every new command/arg and ErrorKind must land in contract.ts (Commands, COMMAND_ARG_KEYS, ERROR_KINDS) in the same phase as the Rust change, or npm test fails. A new commands/billing.rs is picked up automatically by the glob. |
| guard g10: ErrorKinds | ErrorKind enum (error.rs:8-51) ends at RenewalStartsInPast; From<AppError> maps every AppError::Billing(_) and Period(_) to the Domain catch-all 'the change breaks one of the rules…' (error.rs:159-161). No Billing-specific kinds exist. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/error.rs | Append new kinds at the end (e.g. LeaseHeld/NeedsTrackingStart, PaymentBeforeTrackingStart, NonPositivePayment, TrackingStartAlreadySet, TrackingStartInFuture/BeforeTermStart) with id-free messages; add a billing_refusal mapper for BillingError like leasing_refusal; mirror in ERROR_KINDS. |
| guard g3: UI does no money math | ui/src/screens/money.ts has formatMinor (handles negatives) and minorToInput/toMinorUnits; toMinorUnits regex /^(\d+)(?:\.(\d{1,2}))?$/ rejects negative input. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/money.ts | Opening balance can be negative (credit): add a signed parser or an owed/credit choice in the form; parsing text into minor units is allowed, but the preview split, outstanding and credit must come from Rust. |
| guard g11: INV ids | INV-B1..B10 are all defined in the spec and INV-B1–B4, B9, B10 tests exist (e.g. inv_b10_opening_balance_must_be_first_entry, inv_b2_repeated_rent_poster_runs_never_double_charge). The spec lists no INV-B11+. The next free leasing id is INV-L19. | /Users/dimitrykatz/workspace/Projects/rentbook/docs/Rentbook — Personal Lease & Rent Manager.md | New tests: re-use inv_b2_/inv_b10_ names for the posting-twice and set-once rules. If held-lease skipping or 'tracking start not in future' become invariants, allocate a new id explicitly (e.g. INV-B11 or INV-L19) and record it in decisions. |
| guard g13: migration + append-only | Ledger save writes the billing_ledger header on first save, then only appends rows; a diverging history is refused as Storage (ledger_repository.rs:205-233). h11: restore never checks save-time rules. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/ledger_repository.rs | A held flag must not be added to LeaseLedger restore checks (old vaults must load). Clearing a held flag is a non-ledger write (DELETE/UPDATE on a separate table/column) and must not touch billing_entry rows. |
| guard g7: no auto-end | activate_due_leases never ends a lease except a renewal predecessor (lease_activator.rs:14-18). post_due_rent only reads leases. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/lease_activator.rs | The unlock posting step must only post charges; add no status changes. |
| guard g8: SQL only in store | Only rentbook-store touches SQL; rentbook-core deps are thiserror and time. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/lib.rs | Held status must reach core through a port (e.g. a Billing-owned HeldLeases/TrackingStatus port that SqliteTransaction and InMemoryUnitOfWork implement), not by src-tauri querying SQL. |
| guard missing: UoW contract suite | Every unit of work must pass the shared suite in crates/rentbook-core/src/application/contract.rs (unit_of_work_contract! macro over UnitOfWorkHarness, behind the test-support feature; run by rentbook-store tests/unit_of_work_contract.rs). The guards file does not list it. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/application/contract.rs | Any new store/port added to UnitOfWorkTransaction (e.g. held-lease marker) needs in-memory + SQLite implementations and new contract cases (staged read, rollback on failure). |
| guard missing: page-owned panels | h13/h14 decisions: each page owns its slide-over state; ShellScreen passes only openRequest from the single PageHeader action (ShellScreen.tsx:11-15, 33-36; PageHeader supports one `action`). Leases panels are a `Panel` union (LeasesScreen.tsx:52-56) opened from LeaseRow callbacks, all rendered via <SlideOver title refusal onClose> and submitPanel (:143-156). | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/LeasesScreen.tsx | Record payment / Set tracking start / Ledger should be new Panel kinds opened from row buttons. The manual 'Post rent' trigger cannot use PageHeader (Leases already has '+ Draft lease'), so it goes in the LeasesScreen body (e.g. near the filter bar) or PageHeader must grow a second action. |
| size: files near/over limit | Line counts: ui LeasesScreen.tsx 606 (DraftForm inline :491-606), LeasesScreen.test.tsx 510, commands/leases.rs 429, session.rs 421, src-tauri/tests/commands.rs 1739, lease_ledger.rs 2189 (mostly tests), use_cases.rs 1036, lease.rs 1437. Precedent split files exist: ChangeRentForm.tsx/EndLeaseForm.tsx/RenewForm.tsx + LeaseLifecyclePanels.test.tsx; src-tauri/tests/lease_lifecycle_commands.rs and leasing_refusals.rs. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/LeasesScreen.tsx | Put new UI into separate files (RecordPaymentForm.tsx, LedgerPanel.tsx, TrackingStartForm.tsx, maybe extract DraftForm) with their own test files. Put new Rust tests in new files such as src-tauri/tests/rent_posting_commands.rs and payment_commands.rs, not commands.rs (only the count line changes there). Put new commands in a new commands module and new core use cases in billing/application/*.rs, not lease_ledger.rs or use_cases.rs. |
| needs: tracking start rules | missing — no rule that refuses a tracking start before term.start or in the future. post_due_rent only skips periods before the tracking start, and billable_periods never goes before the first schedule period. A positive OB sorts under the month that contains trackingStart-1 (allocation.rs sort_period; h3 decision). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/rent_poster.rs | The new set-tracking-start / draft-with-OB use case must check that term.start <= trackingStart <= today, and that the ledger is empty (OpeningBalanceNotFirst already enforces this, INV-B10). Add typed errors and ErrorKinds for these. |
| needs: Leasing↔Billing read ports (h2) | present — Leasing reads Billing only through Billing-owned ports such as LastPostedRentPeriodQuery/LedgerLastPostedRentPeriod (billing/application/last_posted_rent_period.rs:11), used by change_rent (use_cases.rs:121-141). Billing reads Leasing through LeaseTermsQuery. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/last_posted_rent_period.rs | To show 'needs tracking start' on lease rows, list_leases_in should read a Billing-owned query (held ids) in the app layer, or the row DTO is built from both ports. Do not add the flag to Lease. |
| needs: UI test harness | present — Vitest with invoke mocked through the `call` prop (Call type in ipc/invoke.ts). Fixtures are in screens/leaseFixture.ts. Existing tests: LeasesScreen.test.tsx, LeaseLifecyclePanels.test.tsx, SlideOver.test.tsx, ShellScreen.test.tsx, App.test.tsx, contract.test.ts. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/leaseFixture.ts | Extend leaseFixture with needsTrackingStart and add new panel tests in a new test file. The LeaseRowDto shape change will break fixture typing until the fixture is updated in the same phase. |
| needs: activation then posting order | present — activation runs in its own transaction in Session::activate_due_leases (session.rs:277-290), and skipped leases stay Signed. Signed leases are never posted (is_postable). | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/session.rs | Run posting after activation in a second run so newly activated leases post on the same unlock. A skipped lease naturally posts nothing. Tests: unlocking twice posts once (INV-B2), and a posting failure keeps the session Unlocked and returns a warning. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (allow-<kebab>); commands.rs:671 asserts declared.len() == 25, so each new command bumps that count. | on cargo test --workspace | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | 3, 4, 6, 7 |
| g2 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals generate_handler! names and pub fn arg names in src-tauri/src/commands/*.rs; ERROR_KINDS equals ErrorKind order; currencies and countries match Rust. | on npm test (ui) | ui/src/ipc/contract.test.ts | 3, 4, 5, 6, 7 |
| g3 | UI never computes balances, allocations, dates, rent or touches keys — it displays what Rust returns; no Tauri plugins; capabilities minimal. | always | docs/adr/0001-tauri-rust-core.md; decisions.md (h1) | 3, 4, 5, 6, 7 |
| g4 | Strict CSP: no <style> tags or inline style= props (one accepted exception OverviewScreen.tsx occupancy bar), no remote fonts/icons/URLs. | always | src-tauri/tauri.conf.json | 3, 4, 5, 6, 7 |
| g5 | npm run typecheck, npm test (vitest, invoke mocked) and npm run build pass; no WebDriver. | always | ui/package.json; decisions.md (h9) | 3, 4, 5, 6, 7 |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. | always | Cargo.toml workspace; vision.md | 2, 3 |
| g7 | Leases never end automatically; no expire job (posting on unlock must not end leases). | always | docs/adr/0002-leases-never-end-automatically.md | 1, 3 |
| g8 | #![forbid(unsafe_code)] in every crate; rentbook-core normal deps only thiserror and time; only rentbook-store touches SQL. | always | crates/*/src/lib.rs; decisions.md h1/h6 | 1, 2, 3, 4, 6, 7 |
| g9 | External dependencies pinned to exact versions ('='); known gap: crates/rentbook-core/Cargo.toml time = "0.3" unpinned. | always | Cargo.toml files; ui/package.json; decisions.md h6 | — |
| g10 | New refusal ErrorKinds are appended per screen when first used, with id-free messages; ERROR_KINDS in ui/src/ipc/contract.ts must follow; other AppErrors map to a redacted Domain catch-all. | always | decisions.md (h10); src-tauri/src/error.rs | 3, 4, 6, 7 |
| g11 | Every new invariant gets a unit test named with its INV id (inv_b…, inv_l…; next free leasing id INV-L19); fixtures use invented data only. | always | decisions.md h1, h14, h16 | 1, 2, 3, 4, 6, 7 |
| g12 | No push unless the user explicitly asks; commits titled 'Horizon NN — <title> (Rentbook)'. | always | decisions.md h2 | — |
| g13 | New stored columns come via rentbook-store migrations (next 0007); row mapping by fixed text match, dates 'YYYY-MM-DD', money INTEGER minor + TEXT currency; ledger save is append-only. | always | decisions.md h6 | 1, 2, 6, 7 |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | always | decisions.md h11-h12 | — |

## Out of scope

- Proration of partial first or last months — spec D7: a full charge posts and the user adds a manual Adjustment.
- PaymentRecorded or RentPosted domain events and an AllocationId — excluded by decision h3.
- Full Lease-detail screen (rent schedule, deposit, documents) — only the ledger part of Lease detail is in scope.
- Overview 'Open' deep-linking to a lease or panel, and Overview refresh after a save — open MAP questions that gate #21/#22, not this task.
- Manual tauri:dev runs owed from h11–h16 — by the h16 decision these do not block planning, and the old-vault one is replaced by an automated test.
- Backup, export and import — independent of the money work (MAP).
- Manual allocation override when recording a payment: fails gate 1 (Asked for). The user chose oldest-first only, and decision h3 holds it back.
- A separate payment note field (core change to record_payment and replay): fails gate 1. The user decided 'Paid by' maps to the existing payer field.
- A separate Opened.postingWarning field mirrored in contract.ts/App: fails gate 4 (Ceremony). The posting warning is joined into the existing activation_warning text, so no new field or UI path is needed.
- A second PageHeader action for Post rent: fails gate 3 (Speculative abstraction). PageHeader would grow a multi-action API for one button; the button lives in the Leases page body instead.
- A separate 'held leases' port and table apart from the pending opening-balance store: fails gate 4. One Billing-owned LeaseTracking record (Held | Pending) serves both through one port, one table and migration 0007.
- Payment reversal/correction UI, Adjustment/WriteOff/DepositTransfer entry: fails gate 1. Out of scope; such entries are only displayed if present.
- Arrears view and Overview arrears/overdue tiles: fails gate 1. Not asked; the ledger panel shows per-lease outstanding only.
- Changing a tracking start or opening balance after the ledger has entries: fails gate 1. INV-B1/INV-B10 forbid it; corrections are later Adjustments.
- CSV import of opening balances: fails gate 1. A spec SHOULD that was not asked for.
- Adding rusqlite as a src-tauri dev-dependency for the app-level old-vault test: fails gate 4. The vault connection's own execute is enough to seed the old shape.
- Pinning rentbook-core time version and module-local errors for LeaseTermsQuery/LastPostedRentPeriodQuery: fails gate 1. Unrelated MAP tech debt, and no phase needs those files changed for it.

## Success criteria

- Done when all of the following hold, each proven by Rust command tests over TempDir and/or Vitest with invoke mocked, and the existing workspace gates stay green: (1) The lease-entry panel takes an optional tracking start and opening balance (positive = owed, negative = credit, zero allowed). A lease entered without them bills from term.start. A lease entered with them bills from the first RentPeriod starting on or after its tracking start. (2) Spec Slice 1 criterion: a lease whose term started 2 years ago, entered with opening balance 0, posts no rent for any period before its tracking start and shows outstanding 0 and no arrears after posting. (3) Spec Slice 1 criterion: running due-rent posting twice (unlock then the manual trigger, or the trigger twice) leaves exactly one RentCharge per period (INV-B2). The second run reports 0 newly posted. (4) Every entry into Unlocked runs post_due_rent after activate_due_leases for today. If posting fails, the vault stays unlocked and a warning is returned, not an error, matching the h10 activationWarning pattern. A visible manual 'Post rent' trigger runs the same use case and reports how many charges it posted. (5) Leases that existed before this version's migration are held. Rent posting skips them, their lease row shows 'needs tracking start', and the user can set a tracking start and opening balance on them only while their ledger is empty. After that they post like any other lease, and a second attempt to set it is refused (INV-B10). (6) An automated store/app test opens a vault created with the pre-migration schema (0002–0006). It must open without error and list its existing leases as needing a tracking start. This test replaces the closed blocker 'manual tauri:dev run on an old-shape vault'. (7) A Record-payment panel takes an amount, a date and an optional Paid by (payer), and shows an allocation preview before saving. The preview lists the oldest-first split across open charges plus the unallocated remainder (Credit). The preview is computed by rentbook-core (UI does no balance math) and matches what is actually saved. A payment on a held lease is refused with a typed ErrorKind. So is a payment on a Draft or Signed lease, and a payment dated before the tracking start. A payment in another currency is refused by the core (CurrencyMismatch, core-tested; unreachable from the app because commands build Money in the installation currency). (8) A per-lease ledger view lists entries in order: OpeningBalance, RentCharge, Payment, Allocation (shown against its charge), and any existing Reversal, WriteOff or DepositTransfer entries. It shows each charge's outstanding amount and the lease's total outstanding and Credit, all derived by the core on read.
- Add lease tracking record and held lease rules: post_due_rent honours a Billing-owned LeaseTracking record (Held skipped, Pending posted as the first OpeningBalance entry), proven by the new inv_b11/inv_b10/inv_b2 tests in rent_poster.rs and tracking_start.rs passing under cargo test -p rentbook-core.
- Store lease tracking records with migration 0007: A SQLite-backed lease tracking store reachable through UnitOfWorkTransaction::rent_posting(), proven by crates/rentbook-store/tests/held_lease_migration.rs (an old 0002–0006 vault opens with every lease Held) and the new contract cases passing for both units of work.
- Post due rent on unlock and by command: Unlocking posts due rent and a post_due_rent command reports newly posted charges, proven by src-tauri/tests/rent_posting_commands.rs (including the inv_b2 twice-run case) passing.
- Add tracking start to entry and held rows: Tracking start and opening balance can be set at lease entry and on Held leases through Tauri commands, proven by src-tauri/tests/tracking_start_commands.rs passing.
- Show tracking start and Post rent on Leases: The Leases page lets the user enter or set a tracking start and run Post rent, proven by ui/src/screens/TrackingStartPanels.test.tsx and PostRentButton.test.tsx passing under npm test.
- Record a payment with allocation preview: A payment can be previewed and recorded from the Leases page, with the core-computed allocation preview equal to what is saved, proven by src-tauri/tests/payment_commands.rs (preview == saved, refusals, Pending handoff), the lease_account.rs core tests and ui/src/screens/RecordPaymentForm.test.tsx passing.
- Show the lease ledger: A lease's ledger, with per-charge outstanding, total outstanding, Credit and any Pending opening balance, can be read from the Leases page, proven by the get_lease_ledger cases in src-tauri/tests/payment_commands.rs, the lease_ledger_view core tests and ui/src/screens/LedgerPanel.test.tsx passing.

## Candid review

- Verdict: **Go**
- Biggest worry: Phase 5 refuses payments only on Held leases, and the UI hides the button only on needsTrackingStart rows, so a Draft can get a payment. That creates a ledger, and discard (use_cases.rs:117) removes only the lease. next_id=MAX+1 then lets a new lease inherit those payments. — addressed: payments are refused on Draft/Signed leases in the core, with a discard-then-reuse test (record-payment-slice).
- RentCharge rows in billing_entry for one lease, all replayed into memory by LeaseLedger::restore on each unlock's posting run: Estimate (no real vault or fixtures in the repo): about 150 B per entry × 120 charges for a 10-year Held Ended lease backfilled in one go = about 18 KB per lease. × an estimated 50 leases for a personal landlord = about 0.9 MB in memory per unlock. vs Desktop process memory (GBs). SQLite stores one row per entry, so no single row or document grows. — ok
- billing_lease_tracking rows (0007): 1 row of about 60 B × the number of leases at most (Pending rows are deleted on the first post or payment) = bounded by the lease count, about 3 KB for an estimated 50 leases vs SQLite table, no practical limit — ok

## Alignment preview

- phase-count: Seven phases are about right for three flows plus a migration. Phase 2 (unlock posting plus one command) could fold into phase 3, since both touch the same commands/billing.rs, giving 6 without cramming. Cutting phases 5-6 would ship rent posting with no screen to see what was posted, only a 'Posted N' count. → If the user cuts, keep the read-only get_lease_ledger command and the Ledger panel in this horizon, so the user can see whether posting produced false arrears. Defer only preview, record payment and the Record-payment panel.
- other: Payments are not refused on Draft leases. A payment on a Draft creates a ledger, discarding the Draft leaves that ledger behind, and the next new lease can reuse the freed id and inherit the money. → preview_payment and record_payment refuse a Draft lease with a typed ErrorKind, enforced in the core or command (the UI also hides the button on Draft rows), and a test covers discard followed by id reuse with no inherited ledger.
- acceptance-conflict: An opening balance entered with a new lease stays invisible while the lease is Draft or Signed, because only Active or Ended leases post. The ledger view shows outstanding 0 and no OpeningBalance line until the first post or payment, which reads against criterion 8. → get_lease_ledger reads the tracking record and shows a Pending opening balance as a marked first line counted in outstanding or credit. The core computes it; nothing is written to the ledger.
- The user accepted the first preview (no redirect), kept all 7 phases above the 3–5 target, and confirmed 8 assumptions (Draft payments refused, pending opening-balance line, posting warning joined into the unlock warning, "Paid by" instead of a note, term start ≤ tracking start ≤ today, no opening balance on renewals, all-or-nothing posting, Owed/Credit choice).

## Quality gate

- Path: full, one gate iteration. Critic: 11 dimensions, 6 passed, 5 failed (all major, 0 blockers raised) → 0 discarded on evidence, 0 verification calls.
- Healed — phase-blast-radius: Phase payment-and-ledger-commands (phases[5]) holds two separate user deliverables: (a) recording a payment, with preview_payment, record_lease_payment, two commands and four ErrorKinds; (b) the read-only lease ledger vi…
- Healed — ddd-boundaries: One business rule is placed in the wrong layer. Refusing payments on Draft/Signed leases (LeaseNotBilledYet) is a Billing rule the user confirmed. Phase 5 checks it only in the Tauri command, so the core record_lease_pay…
- Healed — yagni-scope: The deferred list contradicts the plan. One deferred entry says showing a Pending opening balance in the Ledger panel before first posting fails gate 2 (Needed now). But analysis.assumptions records it as user-confirmed …
- Healed — testable-rubrics: Every phase has 3–4 concrete, checkable dimensions with minScores, and the caller's criteria are quoted verbatim. But phase 5's 'pending-opening-balance-handoff' dimension can't be met as written. It asks for a payment o…
- Healed — success-coverage: successCriteria[0] contradicts decisions the roadmap made. Item (7) still promises 'an optional note'. The user decided the panel has 'Paid by' (the payer field) and no note, and deferred lists a separate note field as e…
- Scope-changing heal confirmed by the user: payment/ledger work regrouped from layer split (Rust, then UI) into two feature slices; the record-payment slice touches 16 files, above the ~10-file small-slice bar — accepted.
- Accepted debt: tracking-start-commands is large (15 files, many mechanical fixture updates); record-payment-slice is 16 files.
- Final verdict: passed after heal.

## Cost

- Agent calls: 8 made against a budget of 9–11 (memory brief, Stage 1, Discovery, Stage 3, candid review, Stage 4, critic, healer). No Stage 3.5 (nothing size-deferred), no patch calls, no verification call. The skill was updated to v5.21 mid-run; Stage 3.4 followed the new candid-review procedure.

## Full analysis

- Domain shape: business — The work models rent-ledger rules a landlord would recognise (opening balances, due rent, payments, allocation to oldest charges, credit, held legacy leases), even though much of the code is app wiring.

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
- Payments are recorded per lease from the Leases page through a page-owned slide-over panel (h13/h14 pattern). The ledger view opens from the lease row as a panel or a detail view. It is not a full Lease-detail screen with documents and deposit.
- New Tauri ErrorKinds are added only as these screens first need them (h10 decision).
- A ledger for a lease can now be created at opening-balance entry, not only on first post. Creating it there is assumed to keep the spirit of h2: the ledger still belongs to Billing, and its tracking start is still read from the ledger.
- confirmed: one horizon covers tracking start + opening balance at lease entry, due-rent posting, record payment with allocation preview, and the per-lease ledger view
- confirmed: leases existing before this version are held (skipped by posting, shown 'needs tracking start') until the user sets tracking start + opening balance on them
- confirmed: the aged blocker 'manual tauri:dev run on an old-shape vault' is closed and replaced by an automated old-vault migration test
- confirmed: a new lease's tracking start + opening balance are stored in a separate Billing-owned record until rent first posts (then written as the ledger's first OpeningBalance entry); discarding the Draft deletes that record — no ledger is created at entry
- confirmed: payments refused on Draft/Signed leases; test covers discard then id reuse
- confirmed: ledger view shows a Pending opening balance as a marked first line, core-computed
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
