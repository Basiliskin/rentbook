# Horizon 19 — Arrears screen (Rentbook)

## Executive summary

### 🎯 What are we trying to achieve?

Add an **Arrears** page to the sidebar. It shows, for every lease being billed, each overdue charge, how much is still owed on it and how many days it has been overdue, plus a separate **In credit** list of leases that have paid ahead. Rust computes every number; the page only displays them. Done means the spec's arrears rules hold (including the existing "two years with a zero opening balance shows no arrears" and "matches a hand-computed ledger" tests) and every repo gate passes.

### 🧠 Why does this change need to happen?

The arrears rule written in horizon 4 reads only stored ledgers. So it misses an opening debt that is still waiting to be written to a ledger (a *Pending* opening balance), and it carries a credit column on overdue rows that is always zero, because credit is applied automatically. Nothing in the app shows arrears yet: the rule has no command and no page, and there is no way to list all waiting opening debts at once.

### At a glance

- **Steps:** 4
- **Complexity:** Medium. It is one bounded slice, but step 1 touches all 6 storage implementations, and step 2 changes the return type of an existing query.
- **Main risk:** a waiting opening debt is now read in two places (the Ledger panel and Arrears), and the two can drift. A shared period helper and a same-period test limit this.
- **Target:** spec l.236 (overdue when today is after the due date and something is still owed), l.337, l.492-493 and l.504.
- **Testing focus:** shared storage contract tests, named arrears rule tests including INV-B14 (reading changes nothing), command JSON shape over a temporary vault, and UI tests that check the page does no maths.

## Implementation plan

### Order of work
```
Phase 1 — Add a read that lists Pending tracking records
        ↓  (Phase 2 uses what Phase 1 adds)
Phase 2 — Change arrears query to include Pending and credit
        ↓  (Phase 3 uses what Phase 2 adds)
Phase 3 — Expose the arrears view as an app command
        ↓  (Phase 4 uses what Phase 3 adds)
Phase 4 — Add Arrears page to the sidebar
```

```mermaid
graph TD
  P0["Add a read that lists Pending tracking records (list-pending-tracking-records)"]
  P1["Change arrears query to include Pending and credit (arrears-view-with-pending-and-credit)"]
  P2["Expose the arrears view as an app command (get-arrears-command)"]
  P3["Add Arrears page to the sidebar (arrears-page)"]
  P0 --> P1
  P1 --> P2
  P2 --> P3
```

### Phase 1 — Add a read that lists Pending tracking records

Technical ID: `list-pending-tracking-records` · Billing · cross-cutting · blast radius medium

**Goal** — LeaseTrackingRepository (Billing's store of per-lease tracking records) can list every Pending record, meaning a lease whose opening balance is not yet written to its ledger. The list comes back in LeaseId order, and every storage implementation answers it the same way, including writes staged earlier in the same unit of work (one storage transaction).

**Why** — The Arrears query must count Pending opening balances, but the repository can only fetch one lease's record at a time (get) or list Held lease ids. A new required method on a Rust trait will not compile until all 6 implementors (the in-memory store, the SQLite adapter and 4 fakes) have it, so the port, the adapter and the fakes ship together as one small cross-layer slice of about 9 files. Merging it into the arrears-query phase would push that phase past ~10 files.

**Changes**
- Add `fn pending_opening_balances(&self) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError>` to LeaseTrackingRepository in ports.rs. Its doc comment says it is read-only, returns only Pending records (tracking start and opening balance), and sorts them by LeaseId
- Implement it on FakeLeaseTracking by filtering its map for Pending and sorting by LeaseId
- Implement it on the in-memory unit of work's tracking stage over merged(), so staged put/remove calls in the current run are visible
- Implement it on ScratchTracking in lease_account.rs as `Ok(Vec::new())`, the same way its held_lease_ids already returns empty: it is a single-lease preview copy that holds no LeaseId and is never listed. Add no other code to lease_account.rs
- Implement it on SqliteLeaseTrackingRepository with `SELECT ... FROM billing_lease_tracking WHERE state = 'PENDING' ORDER BY lease_id`. Map rows through the existing TrackingRow::into_tracking and fixed-text state constants, with no new migration
- Implement it on the two test-only NoTracking fakes (tests/arrears.rs and tests/rent_poster_properties.rs) as `Ok(Vec::new())`
- Add a shared unit-of-work contract test to contract.rs. It puts a Held record and Pending records for leases inserted out of LeaseId order, removes one Pending record, and asserts that only the remaining Pending records are listed, in LeaseId order, both inside the same run and after commit. Wire it into the SQLite runner in rentbook-store/tests/unit_of_work_contract.rs and the in-memory runner, wherever the existing tracking contract tests are wired

**Files / areas**
- crates/rentbook-core/src/billing/application/ports.rs
- crates/rentbook-core/src/billing/application/fake_tracking.rs
- crates/rentbook-core/src/billing/application/lease_account.rs (ScratchTracking only, a few-line impl)
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract.rs
- crates/rentbook-store/src/lease_tracking_repository.rs
- crates/rentbook-store/tests/unit_of_work_contract.rs
- crates/rentbook-core/tests/arrears.rs (NoTracking fake only)
- crates/rentbook-core/tests/rent_poster_properties.rs (NoTracking fake only)

**How to verify**
- **Shared contract test pins filter, order and staging** — crates/rentbook-core/src/application/contract.rs has a new `pub fn` contract case (e.g. pending_opening_balances_list_only_pending_in_lease_id_order) AND its name is added to the case list inside the `unit_of_work_contract!` macro next to `removing_tracking_hides_a_committed_record` (contract.rs:102) — that macro list is what both runners expand
- **Every LeaseTrackingRepository implementor answers the same way** — The in-memory Stage impl in crates/rentbook-core/src/application/unit_of_work.rs builds its list from `self.merged()`, as `held_lease_ids` does at unit_of_work.rs:422-428, not from the committed map
- **SQLite adapter reads the 0007 table through the existing row mapping** — crates/rentbook-store/src/lease_tracking_repository.rs binds the existing `PENDING` const (lease_tracking_repository.rs:12) as the state parameter, as `held()` binds `HELD` with `WHERE state = ?1 ORDER BY lease_id` (lease_tracking_repository.rs:136-139)
- **Port method is a read-only application-layer read** — crates/rentbook-core/src/billing/application/ports.rs declares the method beside `fn held_lease_ids` (ports.rs:36) with `&self` (not `&mut self`)

**Done when** — LeaseTrackingRepository::pending_opening_balances implemented on all 6 implementors, with a shared contract test passing on both the in-memory and the SQLite unit of work, and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g6: cargo test --workspace, clippy -D warnings and fmt --check stay green. Every implementor gets the method in this same phase, so the workspace always compiles
- g8: only rentbook-store gets SQL. rentbook-core gains no dependencies, and #![forbid(unsafe_code)] stays untouched
- g11: this read-only port method adds no new invariant id. The behaviour is pinned by the named shared contract test with invented lease ids and amounts
- g13: no new stored column and no 0008 migration. The query reads the existing 0007 table and maps rows with the existing fixed-text state match, YYYY-MM-DD dates and INTEGER minor + TEXT currency money

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| pending-list-contract-in-run-and-after-commit | A new shared unit-of-work contract case proves pending_opening_balances returns only Pending records, sorted by LeaseId, reflecting puts and removes staged earlier in the same run and the committed state afterwards, on BOTH the in-memory and SQLite harnesses. 10 = the case also covers a Pending record overwritten by Held in-run and an empty result; 8 = filter, order, staged put/remove and post-commit all asserted; minScore 7. | crates/rentbook-core/src/application/contract.rs has a new `pub fn` contract case (e.g. pending_opening_balances_list_only_pending_in_lease_id_order) AND its name is added to the case list inside the `unit_of_work_contract!` macro next to `removing_tracking_hides_a_committed_record` (contract.rs:102) — that macro list is what both runners expand<br>The case seeds or puts a Held record plus at least three Pending records whose LeaseIds are inserted out of order, removes one Pending record in the run, and asserts the exact Vec<(LeaseId, Date, Money)> inside the run and again via a second read after commit<br>`cargo test -p rentbook-core <case_name>` runs it once for InMemoryUnitOfWork (unit_of_work.rs:559) and `cargo test -p rentbook-store <case_name>` runs it for SqliteHarness (unit_of_work_contract.rs:98); both pass<br>Existing cases tracking_put_is_read_back_in_the_same_run_and_committed_with_it, failing_run_leaves_committed_tracking_unchanged and removing_tracking_hides_a_committed_record still pass unchanged | Developer writes the contract fn but forgets to add its name to the macro case list at contract.rs:81-103, so neither runner executes it and cargo test is green without testing anything<br>Records are put in ascending LeaseId order, so a SQLite query without ORDER BY or an in-memory impl over a HashMap would still pass<br>The test only reads after commit, so an in-memory impl that reads the committed map instead of merged() passes | 7 |
| all-six-implementors-agree | All six implementors return Pending records only, in LeaseId order, never Held ones, with the in-memory Stage reading staged changes. 10 = FakeLeaseTracking and ScratchTracking also have a direct unit test; 8 = all six implemented correctly with the contract test covering Stage and SQLite; minScore 7. | The in-memory Stage impl in crates/rentbook-core/src/application/unit_of_work.rs builds its list from `self.merged()`, as `held_lease_ids` does at unit_of_work.rs:422-428, not from the committed map<br>FakeLeaseTracking (crates/rentbook-core/src/billing/application/fake_tracking.rs) filters its BTreeMap for LeaseTracking::Pending, so its output is already LeaseId-ordered<br>ScratchTracking in crates/rentbook-core/src/billing/application/lease_account.rs keeps `held_lease_ids` returning `Ok(Vec::new())` and gets the new method in a few lines; `git diff --stat` shows no other change in lease_account.rs<br>The two test fakes `NoTracking` in crates/rentbook-core/tests/arrears.rs and crates/rentbook-core/tests/rent_poster_properties.rs return `Ok(Vec::new())`<br>`cargo build --workspace --all-targets` compiles (no implementor missed) | ScratchTracking is `struct ScratchTracking(Option<LeaseTracking>)` with no LeaseId, so the developer invents a placeholder id like LeaseId::from_raw(0) for its Pending record — a fake id that would leak into any caller<br>The Stage impl filters `self.committed` and so misses a Pending record put earlier in the same run | 7 |
| sqlite-query-reuses-fixed-text-mapping | The SQLite implementation selects state = 'PENDING' rows ordered by lease_id from billing_lease_tracking and maps each through TrackingRow::into_tracking, so a malformed Pending row becomes a Storage error, not a silently skipped or zero-filled record; no migration is added (g13). 10 = a store-level test proves a PENDING row missing opening_minor surfaces as LeaseTrackingRepositoryError::Storage; 8 = query and mapping correct; minScore 7. | crates/rentbook-store/src/lease_tracking_repository.rs binds the existing `PENDING` const (lease_tracking_repository.rs:12) as the state parameter, as `held()` binds `HELD` with `WHERE state = ?1 ORDER BY lease_id` (lease_tracking_repository.rs:136-139)<br>Rows are read with TrackingRow::read and converted with TrackingRow::into_tracking, whose `(PENDING, ..)` arm returns `StoreError::IncompletePending` (lease_tracking_repository.rs:70) — the new code does not re-parse tracking_start/opening_minor by hand<br>`ls crates/rentbook-store/src/migrations/` shows no 0008 file<br>`grep -rn rusqlite crates/rentbook-core` finds nothing (only rentbook-store touches SQL) | The query selects `tracking_start, opening_minor` only and builds Money with unwrap_or(0), so a corrupt Pending row reads as a zero opening balance instead of failing<br>The query omits ORDER BY lease_id and passes only because SQLite happens to return insertion order in the test | 7 |
| port-stays-a-read-only-domain-typed-read | The new trait method in ports.rs takes `&self`, returns only core types (LeaseId, time::Date, Money) inside LeaseTrackingRepositoryError, and its doc comment states it is read-only, lists only Pending records and sorts by LeaseId. 10 = signature and doc exactly so; 8 = signature correct and doc names order and filter; minScore 7. | crates/rentbook-core/src/billing/application/ports.rs declares the method beside `fn held_lease_ids` (ports.rs:36) with `&self` (not `&mut self`)<br>Return type is `Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError>` (or a named struct of those three fields) — no rusqlite, serde or src-tauri type appears in the signature<br>The method's `///` doc comment says it is read-only, returns only Pending records, and orders them by LeaseId | The method returns Vec<(LeaseId, LeaseTracking)>, pushing the 'is it Pending' match onto every caller and letting a Held record through<br>The method takes `&mut self` so the in-memory Stage can cache, which forces the arrears query to borrow tracking mutably and blurs the read-only guarantee | 7 |

**Healer hint:** If the new contract case seems to pass but never fails when broken, add its name to the case list in the unit_of_work_contract! macro (contract.rs:81-103); that list, not unit_of_work_contract.rs, is what both runners expand.

</details>

### Phase 2 — Change arrears query to include Pending and credit

Technical ID: `arrears-view-with-pending-and-credit` · Billing · application · blast radius medium

**Goal** — rentbook-core's arrears() returns an ArrearsView with two parts. The first is overdue rows per lease, each charge carrying period, Outstanding and aging days, plus a Pending opening balance counted as an overdue charge with no ledger entry id. The second is a separate In credit list of leases with Credit > 0 and no overdue charge. Reading it writes nothing (INV-B14).

**Why** — The existing horizon-4 Arrears query only looks at stored ledgers, so it misses a lease whose positive opening balance is still Pending, and it carries a credit column on rows that by definition never hold credit. This phase extends that query in place so the screen gets one Rust-computed projection: overdue charges with how long each has been overdue, and credit shown separately. It also extracts one small domain helper (opening_balance_period in allocation.rs), so the posted and Pending opening balances share one period rule.

**Changes**
- In allocation.rs, extract the OpeningBalance branch of the private sort_period into a public domain function `opening_balance_period(tracking_start: Date) -> Result<RentPeriod, BillingError>` (the month containing the day before tracking start). sort_period calls it, so the posted and Pending opening balances share one rule. Re-export it from billing/domain/mod.rs
- In arrears.rs, change arrears to take `tracking: &dyn LeaseTrackingRepository` alongside terms, ledgers and clock. Return `ArrearsView { arrears: Vec<ArrearsRow>, in_credit: Vec<InCreditRow> }`, with `InCreditRow { lease_id, credit: Money }`
- Drop ArrearsRow.credit. Make OverdueCharge.charge_id an `Option<LedgerEntryId>`, where None means a Pending opening balance, and document that
- For each record from tracking.pending_opening_balances(), look up lease_standing and fail with LeaseNotFound if Leasing does not know the lease. Count the record only when the lease is in terms.leases_to_post(today), its opening balance is positive, and today > opening_balance_period(start).due_date(due_day). Its Outstanding is the full balance and aging_days = (today - due date).whole_days()
- Merge Pending charges with ledger overdue charges into rows in LeaseId order, charges oldest first, with a Pending charge first for its lease, as the Ledger panel shows it
- Build in_credit from stored ledgers only: leases with ledger.credit() > 0 and no overdue charge, in LeaseId order. A zero or negative Pending opening balance appears in neither list
- Re-export ArrearsView and InCreditRow from billing/application/mod.rs
- Add unit tests in arrears.rs: a past-due positive Pending balance shows as an overdue charge with no entry id; a zero or negative Pending balance is never overdue or In credit; a Draft lease and a Cancelled lease with a past-due positive Pending balance are not listed; a Pending record for an unknown lease fails with LeaseNotFound; a Pending row and the same balance once posted get the same period and aging days; In credit lists credit-only leases. Also add inv_b14_reading_arrears_writes_nothing, modelled on inv_b13 at lease_account.rs:759-788, asserting that the ledgers and tracking records are identical before and after the read. Adapt the existing 7 tests to the new return type
- In tests/arrears.rs, switch arrears_on to tx.rent_posting() (leases, ledgers, tracking). Extend arrears_view_matches_hand_computed_fixture_ledger with a lease that has a posted positive opening balance, a payment, a reversal and a second payment, plus a lease with a seeded Pending balance. Assert that lease 3 appears in in_credit with 2,500. Keep lease_started_two_years_ago_with_opening_balance_zero_shows_no_arrears and inv_b9_full_write_off_removes_lease_from_arrears passing
- Update the arrears calls in rent_poster.rs's test and src-tauri/tests/tracking_start_commands.rs to pass the tracking repository and read `.arrears` from the view
- Record INV-B14 (reading Arrears writes nothing) and the next free billing id INV-B15 in decisions.md. Do not touch write_off.rs, lease_account.rs or lease_ledger.rs

**Files / areas**
- crates/rentbook-core/src/billing/application/arrears.rs
- crates/rentbook-core/src/billing/domain/allocation.rs
- crates/rentbook-core/src/billing/domain/mod.rs
- crates/rentbook-core/src/billing/application/mod.rs
- crates/rentbook-core/tests/arrears.rs
- crates/rentbook-core/src/billing/application/rent_poster.rs (one test caller of arrears)
- src-tauri/tests/tracking_start_commands.rs (one test caller of arrears)
- docs/roadmaps/rentbook/decisions.md

**How to verify**
- **Spec: overdue iff today > dueDate(period) and Outstanding > 0, aging in whole days, credit separate** — The comparison stays strict, as today at arrears.rs:63 (`if today > due {`): a unit test with today == the due date lists no charge for that period, and today == due + 1 day lists it with aging_days 1
- **Pending opening balance becomes an overdue charge only under the confirmed conditions** — OverdueCharge.charge_id is `Option<LedgerEntryId>` (today arrears.rs:22 is a bare `LedgerEntryId`) and its doc comment says None means a Pending opening balance
- **Spec acceptance tests: hand-computed fixture and two-year-old lease** — `arrears_view_matches_hand_computed_fixture_ledger` (tests/arrears.rs:203) asserts the whole ArrearsView with assert_eq!, including `in_credit` containing lease 3 with 250_000 minor (the ₪2,500 Credit noted at tests/arrears.rs:247)
- **In credit lists credit-only leases from stored ledgers** — in_credit is built from `ledger.credit()?` (the existing checked read used at arrears.rs:48) — no Money subtraction of charges and payments in arrears.rs
- **Opening-balance period rule lives once, in the domain layer** — crates/rentbook-core/src/billing/domain/allocation.rs: `sort_period` (allocation.rs:122) calls the new public `opening_balance_period` instead of its inline `.previous_day()` branch (allocation.rs:130)
- **INV-B14: reading Arrears writes nothing** — The arrears signature takes `tracking: &dyn LeaseTrackingRepository` and `ledgers: &dyn LeaseLedgerRepository` (no `&mut`)

**Done when** — arrears() returning ArrearsView (overdue rows including Pending opening balances plus a separate In credit list), with named unit and fixture tests including inv_b14_reading_arrears_writes_nothing passing, and every check under *How to verify* passes its bar.

**Depends on** — Add a read that lists Pending tracking records

**Guards**
- g1: the only src-tauri file touched is tests/tracking_start_commands.rs, updated to the new arrears signature. No command is added, so the count stays 30
- g6: cargo test --workspace, clippy -D warnings and fmt --check pass. Aging uses whole_days in Rust and credit uses the ledger's checked Money (INV-B5)
- g7: the query reads lease standing and billed leases only and never ends or changes a lease
- g8: rentbook-core gains no dependency and no SQL
- g11: the new invariant is INV-B14 with test inv_b14_reading_arrears_writes_nothing. It is recorded in decisions.md with next free billing id INV-B15, and all fixtures use invented data

**Rollback** — Revert the arrears.rs/allocation.rs changes and the test updates. Nothing is stored or published outside the crate yet.

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| spec-overdue-rule-and-aging | Derived verbatim from the spec: a charge is overdue when today > dueDate(period) and outstanding > 0 (l.236); Arrears per lease shows outstanding per charge + aging days, with credit shown separately (l.337). 10 = unit tests pin the day-of-due boundary, the day-after boundary and a fully paid past-due charge for both ledger and Pending charges; 8 = boundary on the due date pinned for ledger charges and aging computed as (today - due).whole_days(); minScore 8. | The comparison stays strict, as today at arrears.rs:63 (`if today > due {`): a unit test with today == the due date lists no charge for that period, and today == due + 1 day lists it with aging_days 1<br>aging_days is `(today - due).whole_days()` (arrears.rs:68) for ledger charges AND for Pending charges<br>A charge whose Outstanding is zero after payment is not listed<br>ArrearsRow no longer has a `credit` field (today arrears.rs:16 `pub credit: Money,`); credit appears only in ArrearsView.in_credit as InCreditRow { lease_id, credit }<br>`cargo test -p rentbook-core arrears` passes | Pending charges compute aging with `today - tracking_start` instead of `today - opening_balance_period(start).due_date(due_day)`, giving a different number than the same balance once posted<br>Developer switches to `today >= due` while refactoring the merge, so a charge appears on its due date | 8 |
| pending-balance-counted-only-when-billed-positive-and-past-due | A Pending record is checked against Leasing first (unknown lease fails the view with LeaseNotFound), then counted only when the lease is in terms.leases_to_post(today), the balance is positive, and today > opening_balance_period(start).due_date(due_day); it carries charge_id None, Outstanding = full balance, and sorts first for its lease. 10 = every listed case has its own named unit test and the test Terms fake returns real billed leases; 8 = all cases tested; minScore 8. | OverdueCharge.charge_id is `Option<LedgerEntryId>` (today arrears.rs:22 is a bare `LedgerEntryId`) and its doc comment says None means a Pending opening balance<br>The unit-test fake `Terms` in arrears.rs is changed so `leases_to_post` can return billed leases — today it always returns an empty Vec (arrears.rs:91-93); a test with a past-due positive Pending balance on a billed lease asserts a row with charge_id None, outstanding equal to the balance, and that charge listed before the lease's ledger charges<br>Named tests assert: zero Pending balance → not listed; negative Pending balance → in neither arrears nor in_credit; Draft lease and Cancelled lease with past-due positive Pending balance → not listed; Pending record for a lease unknown to lease_standing → Err(AppError::LeaseNotFound(id)), as ledgers already fail at arrears.rs:40-42<br>A test posts the same opening balance to a ledger and compares it with the Pending row: same period and same aging_days | The Draft/Cancelled tests pass only because the Terms fake's leases_to_post always returns an empty Vec, so a positive-case Pending test was never written and the filter is unproven<br>The billed-lease filter runs before lease_standing, so a Pending record for an unknown lease is silently skipped instead of failing with LeaseNotFound<br>Pending charges are appended after ledger charges, so the order differs from the Ledger panel | 8 |
| spec-fixture-and-two-year-tests | Spec l.504 (Arrears view matches hand-computed fixture ledger) and l.492-493 (lease started 2 years ago with 0 opening balance shows no arrears) stay pinned by their existing named tests in crates/rentbook-core/tests/arrears.rs, extended to the new view. 10 = every expected number carries a comment showing its arithmetic and the fixture covers posted positive OB + payment + reversal + second payment, a seeded Pending lease and lease 3 in in_credit; 8 = all of those asserted; minScore 8. | `arrears_view_matches_hand_computed_fixture_ledger` (tests/arrears.rs:203) asserts the whole ArrearsView with assert_eq!, including `in_credit` containing lease 3 with 250_000 minor (the ₪2,500 Credit noted at tests/arrears.rs:247)<br>The fixture adds a lease with a posted positive opening balance followed by a payment, a reversal and a second payment, and a lease whose positive opening balance is only seeded as Pending through `tx.rent_posting()` and never posted; their expected Outstanding and aging_days have inline arithmetic comments<br>`arrears_on` uses `tx.rent_posting()` and passes the tracking repository (today it uses `tx.parts()` at tests/arrears.rs:146)<br>`lease_started_two_years_ago_with_opening_balance_zero_shows_no_arrears` (tests/arrears.rs:282) and `inv_b9_full_write_off_removes_lease_from_arrears` (tests/arrears.rs:316) still pass, asserting an empty arrears list<br>`cargo test -p rentbook-core --test arrears` passes | The Pending lease in the fixture is a Draft, so it is filtered out and the expected view silently omits it — the test passes without exercising the Pending path<br>Expected values are pasted from a first run's output with no arithmetic comments, so a wrong aging rule is enshrined<br>Only `.arrears` is compared, so a missing or extra in_credit row goes unnoticed | 8 |
| in-credit-from-stored-ledgers-only | in_credit holds every stored ledger with credit() > 0 and no overdue charge, in LeaseId order; Pending records never contribute. 10 = tests cover two credit leases out of insertion order and a lease with credit and only a not-yet-due charge; 8 = credit-only lease listed and zero-credit lease excluded; minScore 7. | in_credit is built from `ledger.credit()?` (the existing checked read used at arrears.rs:48) — no Money subtraction of charges and payments in arrears.rs<br>A unit test with two ledgers in credit asserts in_credit is ordered by LeaseId<br>A lease with zero credit and no overdue charge appears in neither list<br>A negative Pending opening balance does not produce an InCreditRow | in_credit is filtered on `overdue.is_empty()` only, so a lease with zero credit and nothing overdue appears with credit 0<br>A negative Pending opening balance is turned into an InCreditRow by negating it, against the confirmed decision | 7 |
| one-opening-balance-period-rule-in-domain | The month-containing-trackingStart-minus-one-day rule is extracted from allocation.rs's private sort_period into a public billing-domain function that sort_period itself calls, and arrears.rs (application) calls that function; the domain function depends on nothing outside billing::domain/shared. 10 = the domain function has its own unit test including a January 1 tracking start (period = previous December); 8 = extraction done and both callers use it; minScore 7. | crates/rentbook-core/src/billing/domain/allocation.rs: `sort_period` (allocation.rs:122) calls the new public `opening_balance_period` instead of its inline `.previous_day()` branch (allocation.rs:130)<br>The function is re-exported from crates/rentbook-core/src/billing/domain/mod.rs and `grep -n previous_day crates/rentbook-core/src/billing/application/arrears.rs` finds nothing<br>allocation.rs gains no `use crate::application` or `use crate::billing::application` import<br>The existing allocation tests still pass (`cargo test -p rentbook-core allocation`) | arrears.rs re-implements `tracking_start.previous_day()` + RentPeriod::of locally, so the two rules can drift<br>The extracted function returns RentPeriodError while sort_period expects BillingError and the developer adds a lossy map_err that changes an existing error | 7 |
| inv-b14-reading-arrears-writes-nothing | arrears() takes the tracking repository as `&dyn LeaseTrackingRepository` (shared borrow) and never calls put, remove or save; a test named inv_b14_reading_arrears_writes_nothing, modelled on inv_b13 (lease_account.rs:759), proves ledgers and tracking records are identical before and after. 10 = the test covers a lease with a Pending record AND a ledger lease and compares full snapshots; 8 = both stores compared; minScore 8. | The arrears signature takes `tracking: &dyn LeaseTrackingRepository` and `ledgers: &dyn LeaseLedgerRepository` (no `&mut`)<br>`grep -n 'fn inv_b14_reading_arrears_writes_nothing' crates/rentbook-core/src/billing/application/arrears.rs` finds the test; it snapshots every ledger and every tracking record (including a Pending one) before the call and asserts equality after | The query reuses apply_pending_opening_balance from tracking_start.rs on a cloned ledger to compute the Pending row, which needs `&mut dyn LeaseTrackingRepository` and removes the Pending record<br>inv_b14 checks only ledgers, so a removed tracking record goes unnoticed | 8 |

**Healer hint:** If the Pending tests pass suspiciously, the unit-test Terms fake still returns an empty leases_to_post (arrears.rs:91-93); give it a list of billed lease ids and add the positive-case test first.

</details>

### Phase 3 — Expose the arrears view as an app command

Technical ID: `get-arrears-command` · Billing · interface · blast radius medium

**Goal** — A no-argument get_arrears Tauri command returns the ArrearsView as camelCase JSON: currency, overdue rows (leaseId, chargeId or null, pending flag, period YYYY-MM, outstanding in minor units, agingDays) and In credit rows (leaseId, credit). It is registered in all three places, mirrored in contract.ts, and covered by a Rust test over a TempDir vault (a throwaway encrypted store in a temp folder).

**Why** — The React UI can only get data through registered Tauri commands, and the repo's CI checks that every command is declared identically in three places and mirrored in the TypeScript contract. This phase exposes the Rust-computed Arrears projection to the UI without the UI doing any money or date arithmetic.

**Changes**
- Create commands/arrears.rs with `pub async fn get_arrears(session)` wrapping `spawn_blocking(get_arrears_in)` and `pub fn get_arrears_in(session: &Session) -> Result<ArrearsViewDto, CommandError>`. These follow get_lease_ledger at billing.rs:164-173/309-333: session.with_store, store.installation() for currency, store.run with tx.rent_posting() passing leases, ledgers and tracking to arrears with FixedClock::new(today), and writes nothing
- Define Serialize camelCase DTOs ArrearsViewDto { currency, arrears, inCredit }, ArrearsRowDto { leaseId, overdue }, OverdueChargeDto { chargeId: Option<u64>, pending: bool, period: String, outstanding: i64, agingDays: i64 } and InCreditRowDto { leaseId, credit: i64 }, each with From<core type>. Map LeaseNotFound through the existing redacted Domain error, with no new ErrorKind
- Add `pub mod arrears;` to commands/mod.rs. Register commands::arrears::get_arrears in generate_handler! in lib.rs, add 'get_arrears' to build.rs COMMANDS and 'allow-get-arrears' to capabilities/default.json, and bump the declared.len() assertion in tests/commands.rs from 30 to 31 with no other edits there
- Create tests/arrears_commands.rs, copying the session_on/FixedClock/fixture helpers pattern from payment_commands.rs without editing that file. Cover: an overdue row with correct agingDays, a Pending row with chargeId null and pending true, a lease in credit under inCredit, an empty view, camelCase JSON keys, and stored ledgers/tracking unchanged after the call
- In ui/src/ipc/contract.ts, add ArrearsViewDto/ArrearsRowDto/OverdueChargeDto/InCreditRowDto types, `Commands.get_arrears: { args: NoArgs; result: ArrearsViewDto }` and `COMMAND_ARG_KEYS.get_arrears: []`, so contract.test.ts passes

**Files / areas**
- src-tauri/src/commands/arrears.rs (new)
- src-tauri/src/commands/mod.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs (count bump only)
- src-tauri/tests/arrears_commands.rs (new)
- ui/src/ipc/contract.ts

**How to verify**
- **get_arrears returns the exact camelCase JSON the UI expects** — DTO structs carry `#[serde(rename_all = "camelCase")]` like the existing billing DTOs (src-tauri/src/commands/billing.rs:59)
- **Command reads leases, ledgers and tracking in one unit of work and stores nothing** — src-tauri/src/commands/arrears.rs's async `get_arrears` wraps `spawn_blocking(move || get_arrears_in(&session))` as get_lease_ledger does at billing.rs:170, and get_arrears_in destructures `tx.rent_posting()` as billing.rs:319 does
- **LeaseNotFound reaches the UI as the existing redacted domain message** — The command maps errors with `?`/`From<AppError>`, whose LeaseNotFound arm yields `"that lease is not on record"` (src-tauri/src/error.rs:160)
- **contract.ts DTO types match the Rust DTOs field for field** — ui/src/ipc/contract.ts has the four interfaces with exactly the Rust fields: currency, arrears, inCredit; leaseId, overdue; chargeId (`number | null`), pending, period, outstanding, agingDays; leaseId, credit

**Done when** — A registered get_arrears Tauri command returning ArrearsViewDto, passing src-tauri/tests/arrears_commands.rs and the contract.test.ts mirror check, and every check under *How to verify* passes its bar.

**Depends on** — Change arrears query to include Pending and credit

**Guards**
- g1: get_arrears is added identically to build.rs COMMANDS, generate_handler! in lib.rs and capabilities/default.json as allow-get-arrears, and tests/commands.rs:671 goes from 30 to 31 in this same phase
- g2: contract.ts gets get_arrears in Commands and COMMAND_ARG_KEYS (empty arg list matching the Rust fn), so contract.test.ts passes. ERROR_KINDS is unchanged
- g3: all amounts, aging days and periods are computed in Rust and sent ready to display. Capabilities grow by one allow entry only, with no plugins
- g4: contract.ts gains types only; no styles, no remote assets
- g5: cd ui && npm run typecheck && npm test && npm run build pass after the contract.ts change
- g6: cargo test --workspace, clippy and fmt pass
- g8: no unsafe code. The command reaches storage only through rentbook-store's unit of work
- g10: no new ErrorKind. LeaseNotFound maps to the existing redacted Domain catch-all
- g11: no new invariant. The command tests use invented fixture data

**Rollback** — Remove get_arrears from the three registration places, restore the count to 30, delete commands/arrears.rs and arrears_commands.rs, and remove the contract.ts entries in one revert.

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| arrears-json-shape-over-tempdir-vault | src-tauri/tests/arrears_commands.rs serializes get_arrears_in's result with serde_json over a TempDir vault and asserts keys and values: currency from the installation, arrears[].leaseId, arrears[].overdue[].{chargeId, pending, period, outstanding, agingDays}, inCredit[].{leaseId, credit}. 10 = a full serde_json::json! equality for a view holding an overdue ledger row, a Pending row and an In credit row, with hand-computed agingDays from a FixedClock date; 8 = each key and the Pending null asserted; minScore 8. | DTO structs carry `#[serde(rename_all = "camelCase")]` like the existing billing DTOs (src-tauri/src/commands/billing.rs:59)<br>A test asserts a Pending charge serializes as `"chargeId": null, "pending": true` and a ledger charge as a number with `"pending": false`<br>period is the RentPeriod Display string `YYYY-MM` (rent_period.rs:98 `"{:04}-{:02}"`), outstanding/credit are i64 minor units via `.minor()`, and currency comes from `store.installation()` as get_lease_ledger_in does (billing.rs:316)<br>Tests cover: an overdue row with agingDays checked against a fixed session date, a Pending row, a lease under inCredit, and an empty vault returning `{ currency, arrears: [], inCredit: [] }`<br>`cargo test --test arrears_commands` in the src-tauri package passes | OverdueChargeDto derives `pending` from `charge_id.is_none()` correctly but the test never builds a Pending lease, so a serializer that writes `chargeId: 0` would pass<br>The test asserts with struct equality on the DTO instead of the serialized JSON, so a missing rename_all ships snake_case keys to the UI | 8 |
| command-reads-through-rent-posting-and-writes-nothing | get_arrears_in follows get_lease_ledger_in: session.with_store, one store.run with tx.rent_posting() handing leases, ledgers and tracking to core arrears with FixedClock::new(today), no events emitted, nothing saved. 10 = the test compares a full dump of stored ledgers and tracking rows before and after two calls; 8 = before/after comparison of both stores; minScore 8. | src-tauri/src/commands/arrears.rs's async `get_arrears` wraps `spawn_blocking(move \|\| get_arrears_in(&session))` as get_lease_ledger does at billing.rs:170, and get_arrears_in destructures `tx.rent_posting()` as billing.rs:319 does<br>The run closure returns an empty event Vec and calls no put/save/remove<br>arrears_commands.rs has a test that reads stored ledgers and tracking records before and after get_arrears_in and asserts they are equal, including a lease whose Pending record must still exist afterwards<br>src-tauri/tests/payment_commands.rs is unchanged (`git diff --stat` does not list it) | get_arrears_in uses `session.with_store(\|store, _today\|` and builds the clock from the system date, so FixedClock tests and the app disagree on aging<br>The Pending lease in the read-only test is never billed, so the record is untouched for a trivial reason and a code path that removes billed Pending records goes unproven | 8 |
| unknown-lease-error-stays-redacted | A ledger or Pending record whose lease Leasing does not know fails the whole command through the existing From<AppError> mapping, giving the domain message with no lease id, and no ErrorKind is added (g10). 10 = a command test seeds an orphan Pending record and asserts the error kind and message; 8 = mapping reused and no new ErrorKind; minScore 7. | The command maps errors with `?`/`From<AppError>`, whose LeaseNotFound arm yields `"that lease is not on record"` (src-tauri/src/error.rs:160)<br>A test in arrears_commands.rs puts a Pending tracking record for a lease id that has no lease row and asserts get_arrears_in returns that domain error, and the message contains no digits<br>`git diff src-tauri/src/error.rs` is empty | The command catches LeaseNotFound and skips the row to 'be helpful', hiding a debtor<br>A custom CommandError::domain(format!("lease {id} missing")) leaks the id | 7 |
| ts-dto-types-mirror-rust-fields | contract.test.ts only checks command names and arg keys, not DTO shapes, so the TypeScript ArrearsViewDto/ArrearsRowDto/OverdueChargeDto/InCreditRowDto must be checked by hand against the Rust structs: same camelCase names, `chargeId: number \| null`, numbers for minor units and agingDays, `period: string`. 10 = a short comment states amounts are signed minor units in `currency`, as LedgerLineDto's does; 8 = every field matches; minScore 8. | ui/src/ipc/contract.ts has the four interfaces with exactly the Rust fields: currency, arrears, inCredit; leaseId, overdue; chargeId (`number \| null`), pending, period, outstanding, agingDays; leaseId, credit<br>`Commands.get_arrears` is `{ args: NoArgs; result: ArrearsViewDto }` (the no-arg form used by get_overview_summary at contract.ts:262) and `COMMAND_ARG_KEYS.get_arrears` is `[]`<br>`cd ui && npm run typecheck && npm test` passes | chargeId is typed `number` instead of `number \| null`, so the page compiles while treating a Pending charge's null as an id<br>The TS type names the list `credit` while Rust serializes `inCredit`, which no test catches until the page renders nothing | 8 |

**Healer hint:** If arrears_commands.rs passes but the UI later shows nothing, compare the serialized JSON keys against contract.ts by hand — contract.test.ts never checks DTO shapes.

</details>

### Phase 4 — Add Arrears page to the sidebar

Technical ID: `arrears-page` · Billing · interface · blast radius medium

**Goal** — An 'Arrears' sidebar page calls get_arrears on mount. It shows each lease's overdue charges (lease label, period, Outstanding, days overdue, pending marker) and a separate 'In credit' list, with an empty state when nothing is overdue. It uses Rust-supplied values only, with no inline styles.

**Why** — Landlords need one screen that shows who owes what and for how long, without opening each lease's ledger. The page only displays what the Rust command returns, as the repo requires (the UI never computes money or dates). It builds lease labels the same way the Leases screen does.

**Changes**
- Create ArrearsScreen.tsx. On mount it invokes get_arrears plus list_leases/list_properties/list_tenants and builds lease labels with unitName/tenantNames from leaseDisplay.ts, as LeasesScreen does at LeasesScreen.tsx:127-133. For each arrears row it renders a table of period, Outstanding formatted with formatMinor and the DTO currency, agingDays as 'N days overdue', and a 'Pending opening balance' marker when pending is true. It also renders a separate 'In credit' list (label + credit), an empty state 'Nothing is overdue' when arrears is empty, and an error state using the existing error display pattern
- Create styles/screens/arrears.css with class-only rules modelled on ledger.css and the shared table/pill components, and import it from styles/index.css
- Add 'Arrears' to PAGES and ICONS in Sidebar.tsx and add its conditional render in ShellScreen.tsx
- Create ArrearsScreen.test.tsx (Vitest, invoke mocked) covering: overdue rows with label, period, amount and days; the pending marker; the In credit list shown separately; the empty state; and no client-side arithmetic, checked by asserting that the displayed values equal the mocked DTO values
- Update ShellScreen.test.tsx: add Arrears to its PAGES copy, answer get_arrears in callAnswering, and add a nav test that opens the Arrears page

**Files / areas**
- ui/src/screens/ArrearsScreen.tsx (new)
- ui/src/screens/ArrearsScreen.test.tsx (new)
- ui/src/styles/screens/arrears.css (new)
- ui/src/styles/index.css
- ui/src/screens/Sidebar.tsx
- ui/src/screens/ShellScreen.tsx
- ui/src/screens/ShellScreen.test.tsx

**How to verify**
- **Spec l.337: per lease, outstanding per charge + aging days; credit shown separately** — ui/src/screens/ArrearsScreen.test.tsx mocks `call` and asserts, for a mocked ArrearsViewDto, the visible period, formatted Outstanding and `N days overdue` text for every charge of two leases
- **Page displays Rust-computed values only (g3)** — Money is rendered with `formatMinor(minor, currency)` from ui/src/screens/money.ts:1 using `view.currency`
- **Lease labels built like the Leases screen** — ArrearsScreen.tsx imports `unitName` and `tenantNames` from ./leaseDisplay (leaseDisplay.ts:15 and :25) and does not reimplement address or name joining
- **Sidebar entry, shell route and class-only styles** — ui/src/screens/Sidebar.tsx PAGES (Sidebar.tsx:1) includes "Arrears" and ICONS (Sidebar.tsx:4, typed Record<Page, string>) has an Arrears entry; ShellScreen.tsx has a `page === "Arrears"` render line next to the Leases one (ShellScreen.tsx:69)

**Done when** — An Arrears sidebar page (ArrearsScreen.tsx) showing overdue charges per lease and a separate In credit list, with ArrearsScreen and ShellScreen Vitest tests passing, and every check under *How to verify* passes its bar.

**Depends on** — Expose the arrears view as an app command

**Guards**
- g3: the page displays only Rust-returned Outstanding, agingDays, period and credit. Labels are string joins via the existing leaseDisplay helpers, with no sums, date maths or balance logic in TypeScript
- g4: no inline style props and no <style> tags. All styling goes through classes in the new styles/screens/arrears.css imported by index.css, with no remote fonts, icons or URLs
- g5: npm run typecheck, npm test (invoke mocked) and npm run build pass, with no WebDriver

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| spec-per-lease-overdue-and-separate-credit | The page shows each lease's overdue charges (lease label, period, Outstanding, 'N days overdue', a Pending marker when pending) and a separate 'In credit' list, with 'Nothing is overdue' when arrears is empty while In credit still renders. 10 = ArrearsScreen.test.tsx covers a two-lease view with a Pending charge, an In credit lease, the empty state with a non-empty In credit list, and the error state; 8 = rows, pending marker, In credit and empty state tested; minScore 8. | ui/src/screens/ArrearsScreen.test.tsx mocks `call` and asserts, for a mocked ArrearsViewDto, the visible period, formatted Outstanding and `N days overdue` text for every charge of two leases<br>A charge with `pending: true` shows a 'Pending opening balance' marker; a charge with `pending: false` does not<br>The 'In credit' list is a separate heading/section from the arrears table, and a test with `arrears: []` and one inCredit row shows both 'Nothing is overdue' and that credit row<br>A rejected get_arrears call shows the message from `errorMessage` (imported from ../ipc/contract, as LedgerPanel.tsx:2 does) in a `role="alert"` element | The empty state replaces the whole page, so a landlord with only credit leases sees 'Nothing is overdue' and no In credit list<br>Tests only check that a table exists, not each row's text, so periods rendered in the wrong lease's table go unnoticed | 8 |
| displays-rust-values-without-arithmetic | Outstanding, credit, agingDays and period come straight from the DTO: money goes only through formatMinor with the DTO's currency, agingDays and period are printed as received, and nothing is summed, subtracted or date-parsed in TypeScript. 10 = a test uses deliberately inconsistent mocked values (e.g. agingDays 999 on a recent period) and asserts they render verbatim; 8 = values asserted equal to the mock; minScore 8. | Money is rendered with `formatMinor(minor, currency)` from ui/src/screens/money.ts:1 using `view.currency`<br>`grep -nE 'reduce\(\|new Date\|Date\.\|[-+] *[a-zA-Z_.]*(outstanding\|credit\|agingDays)' ui/src/screens/ArrearsScreen.tsx` finds no arithmetic on amounts or days and no date parsing<br>No per-lease total or grand total is computed in TypeScript<br>A test asserts a mocked `agingDays` and `outstanding` that a client-side recomputation could not produce appear exactly | The page adds a per-lease total row by summing outstanding in a reduce — a balance computation in the UI<br>Aging text is computed from `period` with new Date() to show 'months overdue' | 8 |
| lease-labels-from-existing-helpers | On mount the page loads get_arrears together with list_leases, list_properties and list_tenants (as LeasesScreen.tsx:127-131 does) and labels each row with unitName/tenantNames from leaseDisplay.ts, falling back to those helpers' own 'Unit N'/'Tenant N' text when a record is missing. 10 = a test covers a lease whose unit is not in list_properties and shows the fallback; 8 = labels asserted for normal rows; minScore 7. | ArrearsScreen.tsx imports `unitName` and `tenantNames` from ./leaseDisplay (leaseDisplay.ts:15 and :25) and does not reimplement address or name joining<br>The four calls run on mount via `Promise.all` (or equivalent), and the test asserts the label text built from mocked list_properties/list_tenants<br>A row whose leaseId is missing from list_leases still renders with a readable fallback label instead of throwing | The page looks up the lease with `leases.find(...)!` and crashes when get_arrears reports a lease that list_leases does not return<br>Labels are built with a local template string, so a unit rename differs from the Leases screen | 7 |
| shell-wiring-and-csp-styling | 'Arrears' is a sidebar page that renders ArrearsScreen, ShellScreen.test.tsx answers get_arrears with a valid ArrearsViewDto and navigates to it, and styling uses classes in a new arrears.css imported by index.css with no inline style or <style> (g4). 10 = the nav test asserts aria-current on the Arrears button and a rendered row; 8 = nav test opens the page and finds its heading; minScore 8. | ui/src/screens/Sidebar.tsx PAGES (Sidebar.tsx:1) includes "Arrears" and ICONS (Sidebar.tsx:4, typed Record<Page, string>) has an Arrears entry; ShellScreen.tsx has a `page === "Arrears"` render line next to the Leases one (ShellScreen.tsx:69)<br>ui/src/screens/ShellScreen.test.tsx's local PAGES copy (ShellScreen.test.tsx:9) includes "Arrears", and `callAnswering` returns an ArrearsViewDto object for get_arrears — today its fallback returns `[]` (ShellScreen.test.tsx:33), which is not a valid view<br>ui/src/styles/index.css imports ./screens/arrears.css next to the ledger.css import (index.css:14)<br>`grep -n 'style=' ui/src/screens/ArrearsScreen.tsx` and `grep -n '<style' ui/src/screens/ArrearsScreen.tsx` find nothing<br>`cd ui && npm run typecheck && npm test && npm run build` passes | ShellScreen.test.tsx is not given a get_arrears answer, so navigating to Arrears gets `[]`, the screen reads `view.arrears` of an array, and the nav test either crashes or is skipped<br>A width for the days column is set with style={{ width: 80 }} — an inline style blocked by the CSP | 8 |

**Healer hint:** If the shell nav test crashes on Arrears, ShellScreen.test.tsx's callAnswering is still returning [] for get_arrears (ShellScreen.test.tsx:33) — answer it with an empty ArrearsViewDto { currency, arrears: [], inCredit: [] }.

</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: existing core arrears() query | present. arrears(terms, ledgers, clock) -> Result<Vec<ArrearsRow>, AppError> at arrears.rs:31-53; loops ledgers.all() in LeaseId order; LeaseNotFound when lease_standing is None (:40-42); row only when overdue non-empty. overdue_charges (:55-73) uses open_charges(), today > period.due_date(due_day), aging (today-due).whole_days(). ArrearsRow{lease_id, overdue, credit} :13-17; OverdueCharge{charge_id: LedgerEntryId (not optional), period, outstanding, aging_days: i64} :21-26. Re-exported billing/application/mod.rs:14. 7 unit tests :176-318 with fakes Terms (:88-102), Ledgers (:104-120). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/arrears.rs | Extend, do not rewrite. Adding a tracking param breaks the 7 unit tests and tests/arrears.rs helpers; Pending charge needs charge_id Option or a pending flag; a two-part return type breaks every assert_eq. arrears.rs is 319 lines. |
| conflict: spec tests already exist | crates/rentbook-core/tests/arrears.rs already has arrears_view_matches_hand_computed_fixture_ledger (:202-279), lease_started_two_years_ago_with_opening_balance_zero_shows_no_arrears (:281-313), inv_b9_full_write_off_removes_lease_from_arrears (:315). Fixture: 3 leases, partial payments, adjustment, reversal, Credit (lease 3 is 2,500 in credit, not listed); no positive OB, no Pending. Helpers add_active_lease (:78-105), post_rent with NoTracking (:107-122), on_ledger (:124-141), arrears_on via tx.parts() (:143-157). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/tests/arrears.rs | Do not duplicate names; extend the fixture (positive OB lease, Pending lease, assert In-credit lease 3 holds 2,500) or add a new named test. arrears_on must switch to tx.rent_posting() (leases, ledgers, tracking). NoTracking must implement any new port method. File is 397 lines. |
| conflict: ArrearsRow already carries credit | ArrearsRow.credit: Money (arrears.rs:16); tests assert credit: shekels(0) (arrears.rs:210,:252; tests/arrears.rs:266,:276). Credit is always 0 when a charge is open. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/arrears.rs | Plan chooses: drop ArrearsRow.credit and update those asserts (consistent with the analysis). |
| conflict: write-off core already exists | write_off use case at write_off.rs:10-27 (Ended-only), exported mod.rs:28, INV-B9 test tests/arrears.rs:315-338; no Tauri command. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/write_off.rs | Do not touch write_off.rs; keep inv_b9_full_write_off_removes_lease_from_arrears passing. |
| needs: how the h18 Ledger view reads a Pending opening balance | present. lease_ledger_view (lease_account.rs:88-136): lease_standing first (LeaseNotFound :95-97), tracking.get(lease_id) (:100-104), Pending becomes first line pending:true period None (:106-114). INV-B13 test :759-788. Helpers pending(tracking_start, minor) (:379-387), view_of (:354-373). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/lease_account.rs | Only per-lease get() exists. Model inv_b14_ on inv_b13 :759-788. lease_account.rs is 789 lines; put new logic in arrears.rs. |
| needs: h17 Pending shape | present. LeaseTracking enum Held \| Pending{tracking_start: Date, opening_balance: Money} (lease_tracking.rs:11-17); balance may be debt, credit or zero. apply_pending_opening_balance writes it and removes the record on first post/payment (tracking_start.rs:11-25); set_tracking_start requires an empty ledger (:38-44). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/domain/lease_tracking.rs | A Pending OB is overdue only when opening_balance.is_positive(); a negative Pending OB is not Credit on any ledger and is excluded from In credit unless decided otherwise. |
| needs: OB period/due-date rule | present but private. sort_period (allocation.rs:120-140) maps an OpeningBalance to the month containing date.previous_day() (RentPeriodError::OutOfRange if none). Only a positive OB is a Charge (allocation.rs:110-116). OpenCharge private (allocation.rs:285-300). Public: RentPeriod::of(date) (rent_period.rs:34), RentPeriod::due_date(due_day) (rent_period.rs:86). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/domain/allocation.rs | Expose one shared domain helper for the opening-balance period instead of copying previous_day logic; test that a Pending row and the posted OpenCharge get the same period and aging. |
| needs: listing all Pending records | missing. LeaseTrackingRepository (ports.rs:27-37) has only get, put, remove, held_lease_ids. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/ports.rs | Add a read-only port method (e.g. pending() -> Vec<(LeaseId, Date, Money)> ordered by LeaseId) and implement it on every implementor in the same phase. No migration. |
| needs: every LeaseTrackingRepository implementor | present, 6: FakeLeaseTracking (fake_tracking.rs:22-52); ScratchTracking (lease_account.rs:195-219); InMemoryUnitOfWork Stage (unit_of_work.rs:400-430, merged() :422-429); SqliteLeaseTrackingRepository (rentbook-store lease_tracking_repository.rs:147-170, held() :134-144, TrackingRow::into_tracking :58-73); NoTracking in crates/rentbook-core/tests/arrears.rs:21-39; NoTracking in crates/rentbook-core/tests/rent_poster_properties.rs:33-48. No BrokenTracking in broken_storage.rs. UoW tracking contract tests application/contract.rs:846-905, run for SQLite via crates/rentbook-store/tests/unit_of_work_contract.rs. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/application/unit_of_work.rs | New required method on all 6; add a shared contract test (Held+Pending, staged put/remove seen in-run) in contract.rs wired in unit_of_work_contract.rs. Lines: unit_of_work.rs 561, contract.rs 979, store lease_tracking_repository.rs 170, store tests 154, unit_of_work_contract.rs 162, fake_tracking.rs 52, rent_poster_properties.rs 191. |
| guard g13: store adapter, no migration | 0007 creates billing_lease_tracking(lease_id PK, state IN ('HELD','PENDING'), tracking_start, opening_minor, opening_currency); adapter maps by fixed text consts (:11-12). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/migrations/0007_billing_lease_tracking.sql | SELECT ... WHERE state='PENDING' ORDER BY lease_id reusing TrackingRow; no 0008. |
| conflict: Pending records exist for non-billed and cancelled leases | draft_lease_in records Pending on Draft creation (src-tauri commands/leases.rs:228-243); discard removes it (:292-301); cancel_lease_in does not (:281-288). LeaseStanding = lease_id, due_day, ended (lease_terms_query.rs:21-25). Payments refuse unbilled leases via leases_to_post (lease_account.rs:149-155). USER DECIDED (this session): Arrears counts a Pending OB only for leases being billed, filtered through terms.leases_to_post(today) like payments. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/commands/leases.rs | Filter Pending records through leases_to_post(today); pin with named tests: a Draft and a Cancelled lease with a positive past-due Pending OB do not appear. |
| needs: Tauri command model (get_lease_ledger) | present. async wrapper spawn_blocking(get_lease_ledger_in) (billing.rs:164-173); pub fn *_in(session) (:309-333) uses session.with_store(\|store, today\| ...), store.installation(), store.run(\|tx\| { let (leases, ledgers, tracking) = tx.rent_posting(); ... }, &[]). FixedClock::new(today) (:179). DTOs (:58-98) Serialize camelCase, money i64 minor, period Option<String>, date iso_date, From<Core>. No DTO carries currency. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/commands/billing.rs | Add get_arrears (no args) + get_arrears_in(session) in billing.rs (333 lines). DTO includes currency from store.installation(). Pending charge id Option<u64>. LeaseNotFound maps to redacted Domain (error.rs:160); no new ErrorKind. |
| guard g1: registration triad and count | build.rs COMMANDS (:1-32, 30 names), lib.rs generate_handler! (:34-65), capabilities/default.json; src-tauri/tests/commands.rs:621-674 asserts declared.len() == 30 at :671. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/tests/commands.rs | Same phase: add get_arrears to all three, 'allow-get-arrears', bump :671 to 31. |
| guard g2: contract.ts mirror | contract.ts (340 lines): DTOs e.g. LedgerViewDto :190-204, Commands map :234-280, COMMAND_ARG_KEYS :286+. contract.test.ts:24-49 reads lib.rs and Rust pub fn args. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/ipc/contract.ts | Add Arrears DTO types, Commands.get_arrears {args: Record<string, never>, result}, COMMAND_ARG_KEYS.get_arrears: [] in the same phase as the Rust command. |
| needs: Rust command test over a TempDir vault | present. src-tauri/tests/payment_commands.rs (714 lines): session_on with FixedClock, today 2026-05-10 (:29-40), set_up (:42-47), fixture (:87), tracked(terms,start,balance) (:128), billed_lease (:137), stored() (:145-161), get_lease_ledger_in tests :495-714. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/tests/payment_commands.rs | New file src-tauri/tests/arrears_commands.rs copying helpers; cover overdue rows, Pending row, In credit, camelCase JSON, stored() unchanged. |
| needs: lease display label for the UI | No command returns a lease label. LeaseRowDto gives unitId, tenantIds. LeasesScreen loads list_leases/list_properties/list_tenants (LeasesScreen.tsx:127-133) and uses unitName/tenantNames (leaseDisplay.ts:15-29). Overview builds labels in Rust (overview.rs:177-213 private). | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/leaseDisplay.ts | Planner choice: the page reuses list_leases/list_properties/list_tenants with unitName/tenantNames like LeasesScreen (string joining, not arithmetic; g3 respected). |
| needs: adding a sidebar page | Sidebar.tsx (48) PAGES [Overview,Properties,Tenants,Leases] (:1), ICONS Record<Page,string> (:4). ShellScreen.tsx (73) conditional per page (:66-69). ShellScreen.test.tsx (212) own PAGES copy (:9), callAnswering returns [] for unknown commands (:29-35), nav tests :113-147. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/Sidebar.tsx | Add Arrears to PAGES and ICONS, ShellScreen conditional, update ShellScreen.test.tsx (PAGES, get_arrears answer, nav test). New ArrearsScreen.tsx + ArrearsScreen.test.tsx modelled on LedgerPanel. |
| needs: UI styles layout | index.css (17) imports screens/*.css; model ledger.css (97), components/table.css, pill.css; formatMinor money.ts:1-4. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/styles/index.css | New ui/src/styles/screens/arrears.css imported in index.css; classes only (g4); values from Rust (g3). |
| guard g11: new invariant id | decisions.md: next free billing id INV-B14; model inv_b13 at lease_account.rs:759-788. | /Users/dimitrykatz/workspace/Projects/rentbook/docs/roadmaps/rentbook/decisions.md | Name the core test inv_b14_...; record INV-B14 and next free INV-B15 in decisions.md. |
| needs: fixture helpers for positive OB + payment + reversal | present. lease_account.rs active_with (:294-308), each_line_carries_the_balance_after_it_down_to_credit (:611-670); arrears.rs unit test :216-255 positive OB dated 2026-03-01 ages from 2026-02 (33 days); tests/arrears.rs on_ledger (:124-141) record_payment/reverse/add_adjustment. OB must be first entry (lease_ledger.rs:137-150). Pending via FakeLeaseTracking put or tx.rent_posting().2.put (contract.rs:830-842). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/tests/arrears.rs | Fixture: post_opening_balance before post_rent, then payment, reverse, payment; seed Pending via tx.rent_posting().2.put and do not post that lease with NoTracking. |
| size: line counts of likely-touched files | core arrears.rs 319, ports.rs 37, fake_tracking.rs 52, lease_account.rs 789, allocation.rs 569, lease_tracking.rs 86, lease_ledger.rs 2189, unit_of_work.rs 561, contract.rs 979, tests/arrears.rs 397, rent_poster_properties.rs 191; store lease_tracking_repository.rs 170, tests 154, unit_of_work_contract.rs 162; src-tauri billing.rs 333, leases.rs 506, lib.rs 75, build.rs 40, default.json 38, tests/commands.rs 1741, payment_commands.rs 714; ui contract.ts 340, Sidebar.tsx 48, ShellScreen.tsx 73, ShellScreen.test.tsx 212, index.css 17. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/billing/application/arrears.rs | Keep new logic in arrears.rs and new files; do not grow lease_account.rs, lease_ledger.rs, commands.rs or payment_commands.rs. |

## Repo guards this plan works under

| ID | What it enforces | Where defined | Phases touching it |
|---|---|---|---|
| g1 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (allow-<kebab>); commands.rs:671 asserts declared.len() == 30, so each new command bumps that count (30 now). | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | 2, 3 |
| g2 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals generate_handler! names and pub fn arg names in src-tauri/src/commands/*.rs; ERROR_KINDS equals ErrorKind order; currencies and countries match Rust. | ui/src/ipc/contract.test.ts | 3 |
| g3 | UI never computes balances, allocations, dates, rent or touches keys — it displays what Rust returns; no Tauri plugins; capabilities minimal. | docs/adr/0001-tauri-rust-core.md; decisions.md (h1) | 3, 4 |
| g4 | Strict CSP: no <style> tags or inline style= props (one accepted exception OverviewScreen.tsx occupancy bar), no remote fonts/icons/URLs. | src-tauri/tauri.conf.json | 3, 4 |
| g5 | npm run typecheck, npm test (vitest, invoke mocked) and npm run build pass; no WebDriver. | ui/package.json; decisions.md (h9) | 3, 4 |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. | Cargo.toml workspace; vision.md | 1, 2, 3 |
| g7 | Leases never end automatically; no expire job (posting on unlock must not end leases). | docs/adr/0002-leases-never-end-automatically.md | 2 |
| g8 | #![forbid(unsafe_code)] in every crate; rentbook-core normal deps only thiserror and time; only rentbook-store touches SQL. | crates/*/src/lib.rs; decisions.md h1/h6 | 1, 2, 3 |
| g9 | External dependencies pinned to exact versions ('='); known gap: crates/rentbook-core/Cargo.toml time = "0.3" unpinned. | Cargo.toml files; ui/package.json; decisions.md h6 | — |
| g10 | New refusal ErrorKinds are appended per screen when first used, with id-free messages; ERROR_KINDS in ui/src/ipc/contract.ts must follow; other AppErrors map to a redacted Domain catch-all. | decisions.md (h10); src-tauri/src/error.rs | 3 |
| g11 | Every new invariant gets a unit test named with its INV id (inv_b…, inv_l…; next free leasing id INV-L19, next free billing id INV-B14); fixtures use invented data only. | decisions.md h1, h14, h16 | 1, 2, 3 |
| g12 | No push unless the user explicitly asks; commits titled 'Horizon NN — <title> (Rentbook)'. | decisions.md h2 | — |
| g13 | New stored columns come via rentbook-store migrations (0007_billing_lease_tracking.sql exists; next 0008); row mapping by fixed text match, dates 'YYYY-MM-DD', money INTEGER minor + TEXT currency; ledger save is append-only. | decisions.md h6 | 1 |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | decisions.md h11-h12 | — |

## Out of scope
- Write-off command and UI (INV-B9): deferred by the user to the next round.
- Overview arrears tiles and deep-links into Arrears: a separate follow-up.
- Late fees or interest: not modelled in the spec.
- Netting Credit against overdue amounts or a per-row credit column: Credit is shown separately and never coexists with an open charge.
- Filtering, sorting controls, aging buckets or export of arrears: not asked by the spec projection.
- Recording payments or posting rent from the Arrears page: those live on Leases.
- Writing the Pending opening balance to the ledger when Arrears is viewed: reading writes nothing.
- Cross-page refresh-after-save: open question from earlier horizons.
- Due-soon, not-yet-overdue charges: Arrears is defined by today > dueDate.
- Refreshing the Arrears page after payments or rent posting on other pages (open question from earlier horizons)

## Success criteria
- Done and correct means: (1) rentbook-core's arrears query returns a projection with two parts. The arrears rows hold every lease that has at least one charge where today > dueDate(period) and Outstanding > 0, in LeaseId order with charges oldest first, each giving period, Outstanding and aging_days = today - dueDate. The in-credit rows hold every lease with Credit > 0 and no overdue charge, with its Credit amount. (2) A Pending opening balance (tracking start plus a positive opening balance not yet written to the ledger) appears as an overdue charge marked pending when today > dueDate of its RentPeriod (the month containing trackingStart - 1 day). Its Outstanding is the full opening balance and it has no ledger entry id. A zero or negative Pending opening balance is never an overdue charge. (3) A ledger or Pending record whose lease Leasing does not know fails the whole view with LeaseNotFound, as before. (4) Reading Arrears writes nothing: ledgers and tracking records are unchanged, under a new invariant INV-B14 with an inv_b14_ unit test. (5) Named tests cover the spec: a lease started 2 years ago with a 0 opening balance shows no arrears (l.492-493), and the Arrears view matches a hand-computed fixture ledger with partial payments, Credit, a reversal and a Pending opening balance (l.504). (6) A new Tauri command (for example get_arrears) is registered identically in build.rs COMMANDS, generate_handler! and capabilities, and the commands.rs count goes from 30 to 31. It has a Rust command test over a TempDir vault, and its DTOs and arg keys are mirrored in ui/src/ipc/contract.ts so contract.test.ts passes. (7) An 'Arrears' page in the sidebar shows the overdue rows per lease (lease label, period, Outstanding, days overdue, pending marker) and a separate 'In credit' list, plus an empty state when nothing is overdue. It uses Rust-supplied values only, with no client-side arithmetic, has no inline styles (CSP), and has Vitest screen tests with invoke mocked. (8) cargo test --workspace, clippy -D warnings, fmt --check, and ui typecheck/test/build all pass.
- Add a read that lists Pending tracking records: LeaseTrackingRepository::pending_opening_balances implemented on all 6 implementors, with a shared contract test passing on both the in-memory and the SQLite unit of work
- Change arrears query to include Pending and credit: arrears() returning ArrearsView (overdue rows including Pending opening balances plus a separate In credit list), with named unit and fixture tests including inv_b14_reading_arrears_writes_nothing passing
- Expose the arrears view as an app command: A registered get_arrears Tauri command returning ArrearsViewDto, passing src-tauri/tests/arrears_commands.rs and the contract.test.ts mirror check
- Add Arrears page to the sidebar: An Arrears sidebar page (ArrearsScreen.tsx) showing overdue charges per lease and a separate In credit list, with ArrearsScreen and ShellScreen Vitest tests passing

## Candid review

**Verdict: Go.** The biggest worry is that a waiting opening debt is now read in two places: the Ledger panel (no billed filter, no period) and Arrears (period from `opening_balance_period`, filtered to billed leases). The two can drift. A shared domain helper and a test pinning the same period and days overdue for both limit this. No size checks were needed, since nothing accumulates: the read loads existing tracking rows and ledgers only.

## Alignment preview

Accepted on the first preview, with no redirect. The review raised one concern: ScratchTracking should return its own Pending record. That fix was applied, but the critic later showed it could not be met (see Quality gate), so it was reverted.

## Quality gate

- **Path:** full path, because 4 steps exceed the light path's limit of 3.
- **Critic:** 11 dimensions, 0 blockers, 1 major, 10 minor.
- **Healed directly** (a revert of my own Stage 3.4 edit, so no healer call): the major `grounded-in-discovery` issue. ScratchTracking holds no LeaseId, so it now returns an empty list like its `held_lease_ids`.
- **Also fixed** (two cheap minors): phase 3 now uses the existing `NoArgs` alias, and phase 2's rationale notes the small domain helper it extracts.
- **Accepted debt:** none of substance. The remaining minors had no proposed fix.
- **Verification call:** not run, since there were no blockers to verify.
- **Verdict:** passed.

## Cost

7 helper calls (memory brief, analysis, discovery, decompose, candid review, rubrics, critic), within the full path's budget of 9–11.

## Full analysis

**Domain shape:** business — A landlord-recognizable money projection over charges, due dates, allocation and opening balances.

| Term | Meaning |
|---|---|
| Arrears | The read-only projection listing every lease that has at least one overdue charge, with each charge's Outstanding and aging days. |
| Overdue charge | A charge (RentCharge, positive Adjustment, positive OpeningBalance, or a Pending opening balance) with today > dueDate(period) and Outstanding > 0. |
| Outstanding | The part of a charge not yet covered, derived on read from the LeaseLedger. |
| Aging days | Whole days from a charge's dueDate(period) to today, computed in Rust. |
| Credit | Unallocated credit-side money on a lease's ledger, shown in a separate 'In credit' list. |
| Pending opening balance | A new lease's tracking start and opening balance held in its tracking record until the first post or payment writes it; covers the RentPeriod containing trackingStart - 1 day. |
| Due date | dueDate(period): day dueDay of the charge's RentPeriod month. |
| In credit | Leases that owe nothing overdue and whose ledger holds Credit > 0. |
| Billing | Bounded context owning rent charges, payments, ledgers, tracking records and the Arrears projection. |

**Assumptions**
- confirmed: the page also lists leases in credit, in a separate 'In credit' list
- confirmed: write-off is not in this round; it is the next round
- confirmed: a Pending opening balance counts as overdue in Arrears, as the Ledger panel shows it
- The horizon-4 arrears() in crates/rentbook-core/src/billing/application/arrears.rs is extended, not rewritten; its existing tests are kept or adapted.
- LeaseTrackingRepository has only get/put/remove/held_lease_ids, so a Billing-owned read listing Pending records is added to the port, its fakes and the rentbook-store adapter; no migration (records already stored by 0007).
- A lease with a Pending record has no stored ledger yet (h17), so in-credit rows come from stored ledgers only.
- Credit auto-applies and is re-applied after reversals (h3), so 'In credit' equals 'ledger Credit > 0' and overdue rows carry no credit column.
- Today comes from the app's chrono-based local date through the injected Clock; aging is whole days computed in Rust.
- Existing ErrorKinds suffice; no new ErrorKind for a read-only view.
- Pages load on mount, as Leases does; cross-page refresh stays an open question.
- confirmed: a Pending opening balance counts only for leases being billed (filtered through leases_to_post(today), as payments are); Draft, Signed-not-started and Cancelled leases never appear
- ArrearsRow.credit is dropped; credit appears only in the In-credit part
- The Arrears page joins lease labels like LeasesScreen (list_leases/list_properties/list_tenants + unitName/tenantNames); no Rust label join
- A negative Pending opening balance is neither overdue nor In credit

**Risks**
- The Pending opening balance has no LedgerEntryId, so OverdueCharge must allow a missing id or carry a pending flag; this ripples through core tests, the DTO and contract.ts.
- A lease whose Pending opening balance's due date has passed appears in Arrears before any rent posts; consistent with the user's answer, pin it in tests.
- Arrears and Ledger panel totals must agree; Pending handling should reuse the same tracking read.
- Adding a method to LeaseTrackingRepository forces changes to every implementor (fakes, ScratchTracking in lease_account.rs, the rentbook-store adapter, broken-storage fakes).
- Guards g1/g2: the new command must be added in all three registration places, count 30 to 31, and contract.ts updated in the same phase.
- Overflow must use checked Money arithmetic (INV-B5) and surface as a domain error.
- Without write-off, an Ended lease with uncollectable debt stays in Arrears this round.
