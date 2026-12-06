# Horizon 02 — Leasing plumbing and rent posting (Rentbook, Slice 1 round 2)

## 🎯 What are we trying to achieve?

Finish the leasing half of Slice 1 inside the pure `rentbook-core` Rust library. A unit can't be double-booked, leases can be drafted, signed, cancelled, ended, renewed and re-priced through proper commands, and every command saves all of its changes or none of them. Monthly rent is posted exactly once per month, starting from the tracking start, and stops at the lease's actual end. Payments, credit and reversal chains are not part of this round.

## 🧠 Why does this change need to happen?

Round 1 built the rules as plain objects: the Lease with its rent schedule, and an append-only ledger. Nothing loads a lease, checks a rule, and saves it as one safe step. The overlap rule (INV-L2) has no code yet, and renewing a lease relies on a true/false flag any caller can set. Rent is never posted automatically. The app shell and the database come later, and both need this layer in place.

## At a glance

- **Steps:** 7 (the user confirmed all 7, the hard limit)
- **Complexity:** Medium. Mostly small or medium steps; the plan review raised 3 major issues, all fixed in the plan.
- **Main risk:** Leasing and Billing each read through a lookup the other owns, which can create module cycles. Each lookup lives in the module that provides the data and has its own error type.
- **Target:** `cargo build`, `cargo test --workspace`, `cargo clippy -D warnings` and `cargo fmt --check` all pass. No new crates.
- **Testing focus:** rollback when a save fails partway, running the same command twice, holdover and the edges of date ranges, the Slice 1 acceptance tests, and the INV-L2 / INV-B2 property tests.

## Order of work
```
Phase 0 — Add lease overlap rule
        ↓  (Phase 1 needs: independent)
Phase 1 — Add all-or-nothing in-memory unit of work
        ↓  (Phase 2 needs: Add all-or-nothing in-memory unit of work)
Phase 2 — Add Billing last posted rent period query
        ↓  (Phase 3 needs: Add lease overlap rule; Add all-or-nothing in-memory unit of work; Add Billing last posted rent period query)
Phase 3 — Add lease lifecycle and rent change use cases
        ↓  (Phase 4 needs: Add lease lifecycle and rent change use cases; Add all-or-nothing in-memory unit of work)
Phase 4 — Add lease activator and renewal activation
        ↓  (Phase 5 needs: Add all-or-nothing in-memory unit of work)
Phase 5 — Add LeaseTermsQuery read port
        ↓  (Phase 6 needs: Add LeaseTermsQuery read port; Add all-or-nothing in-memory unit of work)
Phase 6 — Add idempotent RentPoster with tracking start cutoff
```

```mermaid
graph TD
  add_lease_overlap_rule["Add lease overlap rule (add-lease-overlap-rule)"]
  add_unit_of_work["Add all-or-nothing in-memory unit of work (add-unit-of-work)"]
  add_last_posted_rent_period_query["Add Billing last posted rent period query (add-last-posted-rent-period-query)"]
  add_leasing_use_cases["Add lease lifecycle and rent change use cases (add-leasing-use-cases)"]
  add_lease_activator_with_renewal["Add lease activator and renewal activation (add-lease-activator-with-renewal)"]
  add_lease_terms_query["Add LeaseTermsQuery read port (add-lease-terms-query)"]
  add_idempotent_rent_poster["Add idempotent RentPoster with tracking start cutoff (add-idempotent-rent-poster)"]
  add_unit_of_work --> add_last_posted_rent_period_query
  add_lease_overlap_rule --> add_leasing_use_cases
  add_unit_of_work --> add_leasing_use_cases
  add_last_posted_rent_period_query --> add_leasing_use_cases
  add_leasing_use_cases --> add_lease_activator_with_renewal
  add_unit_of_work --> add_lease_activator_with_renewal
  add_unit_of_work --> add_lease_terms_query
  add_lease_terms_query --> add_idempotent_rent_poster
  add_unit_of_work --> add_idempotent_rent_poster
```

## Implementation plan

### Phase 0 — Add lease overlap rule

Technical ID: `add-lease-overlap-rule` · Leasing · domain · small

**Goal** — Add a pure Leasing domain rule that stops two leases from occupying the same unit at the same time. It works from each lease's effective range (the dates a Signed, Active or Ended lease occupies its unit). A renewal may overlap its own predecessor, but only while that predecessor is Active.

**Why** — INV-L2 is the only Leasing invariant from the spec with no code and no tests. The sign use case needs it later in this round. It is pure logic over the existing Lease aggregate and the existing DateRange type, so it can be built and tested before any repository or transaction code exists. Discovery found that a Cancelled lease is stored as status Ended with no actual_end, so the rule must give a Cancelled lease no range at all.

**Changes**
- In lease.rs add `pub fn effective_range(&self, today: Date) -> Option<DateRange>`. Signed gives [term.start, term.end]. Active gives [term.start, max(term.end, today)], so a lease in holdover (Active past its end date) keeps blocking. Ended with Some(actual_end) gives [term.start, actual_end]. Ended with actual_end None (Cancelled) and Draft give None. `today` is a plain Date argument; do not add a Clock to the domain.
- Create overlap_policy.rs with a stateless `LeaseOverlapPolicy::check(candidate: &Lease, others_on_unit: &[Lease], today: Date) -> Result<(), LeasingError>`. Use the candidate's term range as its range, because it is still Draft when it is about to be signed. Skip the candidate itself. Compare against every other lease's effective_range with the existing inclusive DateRange::overlaps. Allow an overlap only when other.id() == candidate.renewed_from_id() and the other lease's status is Active.
- Add a `LeasingError::LeaseOverlap { lease_id, conflicting_lease_id }` variant (thiserror) and export the policy from leasing/domain/mod.rs.
- Add `inv_l2_` unit tests built on invented data: Signed/Signed overlap rejected; Signed/Active overlap rejected; overlap with an Active lease in holdover (today after term.end) rejected; renewal overlapping only its Active predecessor accepted; renewal overlapping a Signed predecessor rejected; renewal overlapping any other lease rejected; a Cancelled lease does not block; an Ended lease does not block after its actual_end; leases that only touch at the edges (one day apart) are accepted.
- Run `cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`.

**Files / areas**
- `crates/rentbook-core/src/leasing/domain/lease.rs`
- `crates/rentbook-core/src/leasing/domain/overlap_policy.rs`
- `crates/rentbook-core/src/leasing/domain/errors.rs`
- `crates/rentbook-core/src/leasing/domain/mod.rs`

**How to verify**
- **effective_range returns the right dates for every lease status** — crates/rentbook-core/src/leasing/domain/lease.rs has `pub fn effective_range(&self, today: Date) -> Option<DateRange>`
- **Only a renewal overlapping its own Active predecessor is allowed** — `cargo test -p rentbook-core inv_l2_` runs at least 9 tests and all pass
- **Edge-touching and ended leases are handled at day precision** — overlap_policy.rs calls DateRange::overlaps (which in crates/rentbook-core/src/shared/date_range.rs is `self.start <= other.end && other.start <= self.end`) and does not reimplement the comparison
- **The policy stays pure Leasing domain code** — `grep -n 'use crate::billing\|Clock\|application' crates/rentbook-core/src/leasing/domain/overlap_policy.rs` returns nothing

**Done when** — LeaseOverlapPolicy in crates/rentbook-core/src/leasing/domain/overlap_policy.rs with all `inv_l2_` tests passing under the full cargo gate. Every check under *How to verify* meets its bar.

**Depends on** — nothing; can start immediately

**Guards**
- g3: Active leases get the range [start, max(end, today)], so holdover keeps blocking the unit; nothing ends a lease automatically.
- g7/g9: today is passed in as a Date argument; no system time is read.
- g8/g10: std and existing deps only, no unsafe code, full cargo gate passes.
- g4: pure Leasing domain code; imports only the shared kernel, never Billing.

<details><summary>Reference — full rubric</summary>

#### effective_range returns the right dates for every lease status (`effective-range-per-status`, minScore 7)

Lease::effective_range(today) returns [term.start, term.end] for Signed, [term.start, max(term.end, today)] for Active, [term.start, actual_end] for Ended with an actual_end, and None for Draft and for a Cancelled lease (status Ended, end_reason Cancelled, actual_end None). 10 = every branch has its own unit test including the holdover branch and the Active-before-term.end branch; 8 = all branches correct with a test for holdover and Cancelled; minScore 7.

Pass criteria:
- crates/rentbook-core/src/leasing/domain/lease.rs has `pub fn effective_range(&self, today: Date) -> Option<DateRange>`
- A test builds an Active lease, passes a `today` after term.end, and asserts the returned range ends on `today`, not on term.end
- A test builds an Active lease with `today` before term.end and asserts the range ends on term.end (max, not today)
- A test cancels a Signed lease (Lease::cancel sets end_reason Cancelled and leaves actual_end None) and asserts effective_range returns None
- A test asserts a Draft lease returns None

Failure examples:
- Active is mapped to [term.start, term.end], so a lease in holdover stops blocking the unit the day after its end date
- Active is mapped to [term.start, today], so an Active lease checked before its end date is treated as shorter than its term
- Ended is matched only on status, and unwrap()/expect() on actual_end panics for a Cancelled lease instead of returning None

#### Only a renewal overlapping its own Active predecessor is allowed (`renewal-exception-is-narrow`, minScore 8)

LeaseOverlapPolicy::check allows an overlap only when the other lease's id equals candidate.renewed_from_id() AND that other lease is Active; any other overlap returns LeasingError::LeaseOverlap naming both ids. This is the spec §13 Slice 1 criterion 'Overlapping Signed/Active leases for a unit are rejected; a renewal overlapping only its predecessor is accepted' at domain level. 10 = also a test where a renewal overlaps both its Active predecessor and a third lease and is rejected naming the third lease; 8 = the listed inv_l2_ tests all exist and pass; minScore 8.

Pass criteria:
- `cargo test -p rentbook-core inv_l2_` runs at least 9 tests and all pass
- A test has a renewal overlapping its Active predecessor and asserts Ok(())
- A test has a renewal overlapping its predecessor while the predecessor is still Signed and asserts Err(LeasingError::LeaseOverlap { .. })
- A test has a renewal overlapping a lease that is NOT its predecessor and asserts Err(LeasingError::LeaseOverlap { .. })
- The returned error's lease_id is the candidate's id and conflicting_lease_id is the blocking lease's id (checked with assert_eq!, not just is_err())
- The candidate lease itself is included in others_on_unit in at least one test and does not cause a self-overlap rejection

Failure examples:
- The exception checks only renewed_from_id and ignores the predecessor's status, so a renewal overlapping a Signed predecessor is accepted
- The policy returns on the first allowed predecessor match and never checks the remaining leases, so a renewal that also overlaps a third lease passes
- Tests only assert is_err(), so swapping lease_id and conflicting_lease_id goes unnoticed

#### Edge-touching and ended leases are handled at day precision (`inclusive-boundaries`, minScore 7)

Overlap uses the existing inclusive DateRange::overlaps, so leases sharing a single day conflict and leases one day apart do not; an Ended lease stops blocking the day after its actual_end. 10 = both the shared-day and the adjacent-day cases are tested plus the actual_end+1 case; 8 = adjacent and ended cases tested; minScore 7.

Pass criteria:
- overlap_policy.rs calls DateRange::overlaps (which in crates/rentbook-core/src/shared/date_range.rs is `self.start <= other.end && other.start <= self.end`) and does not reimplement the comparison
- A test has lease B starting the day after lease A's term.end and asserts Ok(())
- A test has lease B starting on lease A's term.end (one shared day) and asserts Err(LeaseOverlap)
- A test has an Ended lease with actual_end before its term.end and a new lease starting the day after actual_end, and asserts Ok(())

Failure examples:
- A hand-written `<` comparison treats a shared last/first day as no overlap
- The Ended lease is ranged to term.end instead of actual_end, so an early-terminated lease keeps blocking the unit until its original end date

#### The policy stays pure Leasing domain code (`pure-leasing-domain`, minScore 9)

overlap_policy.rs and the effective_range change import only crate::shared and Leasing domain modules; they take `today: Date` as an argument and never touch Clock, Billing, or any application/port type. 10 = policy is a stateless type or free fn with no fields; 8 = no forbidden import; minScore 9.

Pass criteria:
- `grep -n 'use crate::billing\|Clock\|application' crates/rentbook-core/src/leasing/domain/overlap_policy.rs` returns nothing
- LeaseOverlapPolicy::check takes `today: Date` as a parameter
- LeasingError::LeaseOverlap is declared in crates/rentbook-core/src/leasing/domain/errors.rs and LeaseOverlapPolicy is re-exported from crates/rentbook-core/src/leasing/domain/mod.rs

Failure examples:
- check takes `&dyn Clock` to read today, pulling a time port into a pure rule
- check takes `&dyn LeaseRepository` and loads leases itself, mixing a port into the domain

Healer hint: If the renewal tests fail, the predecessor exception is probably checking only renewed_from_id — require other.status() == LeaseStatus::Active as well and keep scanning the other leases after a match.
</details>

### Phase 1 — Add all-or-nothing in-memory unit of work

Technical ID: `add-unit-of-work` · Application plumbing · application · medium

**Goal** — Add the transaction boundary that every command in this round runs inside. It holds the Lease store and the LeaseLedger store, stages cloned copies of the aggregates a command touches, runs synchronous event handlers on the staged state, and swaps the staged copies in only on commit. Any error, including one from a handler, throws the whole stage away.

**Why** — Every later use case, the renewal activation and RentPoster must change Lease and LeaseLedger data all at once or not at all. In production this will be one SQLite transaction (spec decision D10), so the in-memory version needs the same shape now. Otherwise the later SQLCipher round would force a rewrite. This is the shared foundation the later phases build on, so it comes first. It uses only std collections (clone-and-swap of BTreeMaps), so it needs no new crate and no unsafe code. It is labelled application layer because it is the application's transaction policy, it does no I/O, and a later round replaces only its storage. The two repository port traits are tiny, and this phase defines them in their owning modules because the unit of work is their only implementation this round.

**Changes**
- Create leasing/application/ports.rs with the Leasing-owned `LeaseRepository` trait: get(LeaseId) -> Option<Lease> (a clone), insert(Lease) -> Result<(), LeaseRepositoryError> (a Leasing-local error enum in leasing/application, variant AlreadyExists(LeaseId), rejecting an existing id), save(Lease), remove(LeaseId), leases_on_unit(UnitId) -> Vec<Lease> (used by the overlap check) and all() -> Vec<Lease> (used by LeaseTermsQuery in a later phase). Add `pub mod application;` to leasing/mod.rs.
- Create billing/application/ports.rs with the Billing-owned `LeaseLedgerRepository` trait: get(LeaseId) -> Option<LeaseLedger> and save(LeaseLedger). Add `pub mod application;` to billing/mod.rs.
- Create application/error.rs with `AppError` (thiserror): #[from] LeasingError, #[from] BillingError, LeaseNotFound(LeaseId), HandlerFailed(String). It depends only on the domain error types. AppError wraps LeaseRepositoryError with #[from] (surfaced as AppError::LeaseAlreadyExists or a Repository variant), so the plumbing module depends on Leasing and Billing and never the reverse: no file under leasing/ or billing/ imports crate::application.
- Create application/unit_of_work.rs: `InMemoryUnitOfWork` owns BTreeMap<LeaseId, Lease> and BTreeMap<LeaseId, LeaseLedger>. `run(command, handlers)` creates a `Transaction` that reads through to the committed maps and writes into staged maps (removals included), calls the command closure, which returns (T, Vec<E>) with the event type E generic, then calls each synchronous handler `&dyn Fn(&E, &mut Transaction) -> Result<(), AppError>` on the staged state. It swaps the staged entries into the committed maps only if everything returned Ok. Transaction implements LeaseRepository and LeaseLedgerRepository and offers `parts()`, which returns (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository) so one command can use both. Add read-only accessors (lease(id), ledger(id)) for tests.
- Add forced-failure tests that inject the failure between staging and commit, never after commit: (a) the command stages a changed Lease and a new LeaseLedger, then returns Err; (b) the command succeeds but a handler returns Err. In both cases, assert with PartialEq that both committed stores are exactly equal to snapshots taken beforehand. Add one commit-success test and one test that a duplicate insert is rejected and leaves the store unchanged.
- Wire `pub mod application;` into lib.rs. Bookkeeping step: mark the cross-aggregate unit-of-work blocker in docs/roadmaps/rentbook/blockers.md as resolved by this phase.
- Run the full cargo gate.

**Files / areas**
- `crates/rentbook-core/src/application/mod.rs`
- `crates/rentbook-core/src/application/error.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-core/src/leasing/application/ports.rs`
- `crates/rentbook-core/src/billing/application/ports.rs`
- `crates/rentbook-core/src/leasing/mod.rs`
- `crates/rentbook-core/src/billing/mod.rs`
- `crates/rentbook-core/src/lib.rs`
- `docs/roadmaps/rentbook/blockers.md`
- `crates/rentbook-core/src/leasing/application/mod.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`

**How to verify**
- **A failing command leaves both stores exactly as they were** — crates/rentbook-core/src/application/unit_of_work.rs has a test that snapshots the Lease store and the LeaseLedger store (clone) before run, has the command save a modified Lease and a new LeaseLedger then return Err, and asserts both stores equal their snapshots with assert_eq!
- **A synchronous handler error discards the whole stage** — A test where the command succeeds and stages changes, a handler returns Err(AppError::HandlerFailed(..)), and both committed stores equal their pre-run snapshots
- **Transaction reads see staged writes and reject duplicate inserts** — A commit-success test saves a Lease and a LeaseLedger in one run and then reads both back through the read-only accessors lease(id) and ledger(id)
- **Repository ports live in their owning module and domain code does not see them** — `grep -rn 'billing' crates/rentbook-core/src/leasing/` and `grep -rn 'leasing::' crates/rentbook-core/src/billing/domain/` return nothing (only ID types from crate::shared are shared)

**Done when** — InMemoryUnitOfWork in crates/rentbook-core/src/application/unit_of_work.rs (implementing the LeaseRepository and LeaseLedgerRepository port traits this phase defines in their owning modules) whose forced-failure tests show both the Lease and LeaseLedger stores unchanged after a mid-command failure and after a handler failure. Every check under *How to verify* meets its bar.

**Depends on** — nothing; can start immediately

**Guards**
- g4: the port traits live in their owning modules; only this plumbing module knows both stores, and neither module's domain imports the other.
- g7: handlers are in-process and synchronous, run before commit, and a handler error rolls back the whole command; no outbox, broker or async code.
- g8: plain owned BTreeMaps with clone-and-swap; no unsafe code and no interior-mutability workarounds.
- g9/g10: std only, no new crates, full cargo gate passes.
- g3: the unit of work only stores and swaps aggregates; it never ends or expires a lease.

<details><summary>Reference — full rubric</summary>

#### A failing command leaves both stores exactly as they were (`rollback-on-command-error`, minScore 8)

When the command closure stages a changed Lease and a new LeaseLedger and then returns Err, InMemoryUnitOfWork::run returns that Err and both committed stores compare equal (PartialEq) to snapshots taken before run. 10 = the test also stages a remove() before failing and shows the removed lease is still present; 8 = changed-Lease plus new-LeaseLedger case; minScore 8.

Pass criteria:
- crates/rentbook-core/src/application/unit_of_work.rs has a test that snapshots the Lease store and the LeaseLedger store (clone) before run, has the command save a modified Lease and a new LeaseLedger then return Err, and asserts both stores equal their snapshots with assert_eq!
- The failure in that test happens inside the command closure (before commit), not by mutating the store after run returns
- run returns the command's error to the caller rather than swallowing it

Failure examples:
- Writes go straight into the committed BTreeMap and are 'undone' afterwards, but a remove() is not undone, so a staged removal survives a failure
- The test only checks that the Lease store is unchanged and never compares the LeaseLedger store
- The test asserts `lease(id).is_none()` instead of comparing the whole store to a snapshot, so a stray second write is missed

#### A synchronous handler error discards the whole stage (`handler-failure-rolls-back`, minScore 8)

Handlers run on the staged Transaction after the command returns Ok and before commit; if any handler returns Err, nothing is committed — including what the command and earlier handlers staged. 10 = test with two handlers where the first writes and the second fails, showing the first handler's write is discarded too; 8 = single failing handler test; minScore 8.

Pass criteria:
- A test where the command succeeds and stages changes, a handler returns Err(AppError::HandlerFailed(..)), and both committed stores equal their pre-run snapshots
- Handlers receive `&mut Transaction` (they can write to the stage), and a test shows a successful handler's write is visible after commit
- Handlers are called in-process inside run with no thread, channel, queue or async code (`grep -n 'async\|thread::\|mpsc' crates/rentbook-core/src/application/unit_of_work.rs` returns nothing)

Failure examples:
- Handlers run after the commit swap, so a handler failure leaves the command's changes in place
- Handlers receive only the event and no Transaction, so a handler's own writes cannot be part of the unit of work
- Only one handler is tested; a loop that commits after each handler would still pass

#### Transaction reads see staged writes and reject duplicate inserts (`read-your-writes-and-duplicates`, minScore 7)

Inside one run, get() returns the staged copy if one exists (including None after a staged remove), otherwise the committed one; insert() of an id that exists in either the committed or staged state returns AppError::LeaseAlreadyExists and changes nothing. 10 = tests cover staged read, staged-remove read, and duplicate against both committed and staged ids; 8 = commit-success test plus committed-duplicate test; minScore 7.

Pass criteria:
- A commit-success test saves a Lease and a LeaseLedger in one run and then reads both back through the read-only accessors lease(id) and ledger(id)
- A test inserts a Lease whose id is already committed and asserts Err(AppError::LeaseAlreadyExists(id)) and an unchanged store
- A test saves a Lease inside a command and reads it back with get() in the same command, getting the staged version
- leases_on_unit(unit) inside a Transaction includes staged leases for that unit and excludes staged removals

Failure examples:
- insert() checks only the committed map, so inserting the same id twice in one command is accepted
- leases_on_unit reads only committed leases, so a lease drafted earlier in the same command is invisible to the overlap check
- get() after a staged remove still returns the committed lease

#### Repository ports live in their owning module and domain code does not see them (`ports-owned-by-their-modules`, minScore 9)

LeaseRepository is declared in crates/rentbook-core/src/leasing/application/ports.rs and LeaseLedgerRepository in crates/rentbook-core/src/billing/application/ports.rs; neither module's domain imports the other or any application type; only crates/rentbook-core/src/application/ knows both stores. Uses only std collections (LeaseId already derives Ord, so it can key a BTreeMap). 10 = AppError is the only type in application/ that names both domain error enums and no RefCell/Rc/Mutex is used; 8 = ownership and import rules hold; minScore 9.

Pass criteria:
- `grep -rn 'billing' crates/rentbook-core/src/leasing/` and `grep -rn 'leasing::' crates/rentbook-core/src/billing/domain/` return nothing (only ID types from crate::shared are shared)
- `grep -rn 'application' crates/rentbook-core/src/leasing/domain/ crates/rentbook-core/src/billing/domain/` returns nothing
- `grep -n 'RefCell\|Rc<\|Mutex\|HashMap' crates/rentbook-core/src/application/unit_of_work.rs` returns nothing (BTreeMap clone-and-swap only)
- crates/rentbook-core/Cargo.toml [dependencies] still lists only thiserror and time
- `grep -rn 'crate::application' crates/rentbook-core/src/leasing/ crates/rentbook-core/src/billing/` returns no match outside #[cfg(test)] code, and LeaseRepository::insert returns a Leasing-local error type, not AppError

Failure examples:
- Both port traits are put in application/ports.rs, so Billing's port is owned by shared plumbing instead of Billing
- Transaction is built on Rc<RefCell<...>> to share the maps, adding interior mutability the plan ruled out

Healer hint: If a rollback test fails, writes are probably reaching the committed maps before commit — route every insert/save/remove (including removals as tombstones) through the staged maps and swap only after the last handler returns Ok.
</details>

### Phase 2 — Add Billing last posted rent period query

Technical ID: `add-last-posted-rent-period-query` · Billing · application · small

**Goal** — Give Billing a read-only query port, LastPostedRentPeriodQuery, that returns the latest rent period that has a RentCharge on a lease's ledger (or None). Billing also implements it over its own ledger repository, so Leasing's ChangeRent can reject retroactive rent changes without ever loading a LeaseLedger.

**Why** — ChangeRent has to know which periods have already been billed, and that data belongs to Billing. The spec allows another module to read it only through a read-only query port owned by the module that provides the data. Discovery found that LeaseLedger exposes entries() but has no public last-posted accessor. This phase adds that accessor and the port, which closes the open 'ChangeRent first_unposted source' blocker.

**Changes**
- In lease_ledger.rs add `pub fn last_posted_rent_period(&self) -> Option<RentPeriod>`: the maximum period among RentCharge entries, reversed ones included, because a reversed charge still marks its period as posted (the same rule post_rent_charge already uses for AlreadyPosted).
- Create billing/application/last_posted_rent_period.rs with the trait `LastPostedRentPeriodQuery { fn last_posted_period(&self, lease_id: LeaseId) -> Option<RentPeriod>; }`. Add the implementation `LedgerLastPostedRentPeriod<'a>(&'a dyn LeaseLedgerRepository)`, which returns None when the lease has no ledger.
- Unit-test the accessor and the query on invented ledgers: no ledger gives None; a ledger with only an OpeningBalance gives None; several charges give the latest period; a reversed latest charge still counts.
- Bookkeeping step: mark the ChangeRent first_unposted-source blocker in docs/roadmaps/rentbook/blockers.md as resolved, pointing to this port.
- Run the full cargo gate.

**Files / areas**
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`
- `crates/rentbook-core/src/billing/application/last_posted_rent_period.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `docs/roadmaps/rentbook/blockers.md`

**How to verify**
- **last_posted_rent_period counts exactly the charges post_rent_charge treats as posted** — crates/rentbook-core/src/billing/domain/lease_ledger.rs has `pub fn last_posted_rent_period(&self) -> Option<RentPeriod>`
- **LastPostedRentPeriodQuery exposes only an id in and a period out** — The trait signature is `fn last_posted_period(&self, lease_id: LeaseId) -> Option<RentPeriod>`
- **The port is Billing-owned and Leasing is untouched** — `git diff --stat <phase base>..HEAD -- crates/rentbook-core/src/leasing/` is empty

**Done when** — LastPostedRentPeriodQuery trait and its ledger-backed implementation in crates/rentbook-core/src/billing/application/last_posted_rent_period.rs with passing tests. Every check under *How to verify* meets its bar.

**Depends on** — Add all-or-nothing in-memory unit of work

**Guards**
- g4: Billing owns and implements this read-only port; it takes and returns only IDs and RentPeriod values, never a LeaseLedger.
- g3: billing path touched; nothing here ends or expires a lease.
- g10: full cargo gate passes.
- g7: a pure read with no clock and no events.
- g8: no unsafe code.

<details><summary>Reference — full rubric</summary>

#### last_posted_rent_period counts exactly the charges post_rent_charge treats as posted (`accessor-matches-already-posted-rule`, minScore 8)

LeaseLedger::last_posted_rent_period returns the maximum period over RentCharge entries, reversed ones included, matching has_rent_charge_for (which already treats any RentCharge with that period as posted, reversed or not). Payments, adjustments, reversals and the OpeningBalance never contribute. 10 = also a test where charges were posted out of period order and the max (not the last-appended) is returned; 8 = the four planned cases pass; minScore 8.

Pass criteria:
- crates/rentbook-core/src/billing/domain/lease_ledger.rs has `pub fn last_posted_rent_period(&self) -> Option<RentPeriod>`
- A test with only an OpeningBalance entry asserts None
- A test posts charges for three periods, reverses the latest one, and asserts the latest period is still returned
- A test posts a later period before an earlier one and asserts the later period is returned (max, not last entry)
- The accessor filters on EntryKind::RentCharge, the same kind has_rent_charge_for checks

Failure examples:
- The accessor returns the period of the last entry in the vec, so posting 2026-05 after 2026-06 reports 2026-05
- The accessor skips reversed charges, so ChangeRent allows a 'new' rent for a period whose charge was posted and reversed, while post_rent_charge would still return AlreadyPosted for it
- A Reversal entry that copies a period is counted as a charge

#### LastPostedRentPeriodQuery exposes only an id in and a period out (`query-port-returns-values-only`, minScore 9)

The trait in crates/rentbook-core/src/billing/application/last_posted_rent_period.rs takes a LeaseId and returns Option<RentPeriod>; no LeaseLedger, LedgerEntry or BillingError appears in its signature. LedgerLastPostedRentPeriod reads through `&dyn LeaseLedgerRepository` and returns None when there is no ledger. 10 = trait is object-safe and used as `&dyn` in a test; 8 = signature and no-ledger case correct; minScore 9.

Pass criteria:
- The trait signature is `fn last_posted_period(&self, lease_id: LeaseId) -> Option<RentPeriod>`
- A test calls the implementation for a LeaseId with no saved ledger and asserts None
- A test calls it through `&dyn LastPostedRentPeriodQuery` against a repository holding a ledger with charges and asserts the latest period
- The trait declaration lines name no LeaseLedger or LedgerEntry type (only the implementation struct uses the repository)

Failure examples:
- The trait returns Option<LeaseLedger> or &LeaseLedger and lets the caller compute the period, so Leasing would load a Billing aggregate
- The implementation unwraps the repository's get() and panics when a lease has no ledger yet

#### The port is Billing-owned and Leasing is untouched (`billing-owns-and-leasing-unaware`, minScore 9)

The query and its implementation live under crates/rentbook-core/src/billing/application/; this phase makes no change under crates/rentbook-core/src/leasing/, and Billing domain code does not import the application layer. 10 = the implementation holds `&'a dyn LeaseLedgerRepository` (no concrete store type); 8 = placement and no-leasing-change hold; minScore 9.

Pass criteria:
- `git diff --stat <phase base>..HEAD -- crates/rentbook-core/src/leasing/` is empty
- `grep -rn 'application' crates/rentbook-core/src/billing/domain/` returns nothing
- LedgerLastPostedRentPeriod's field type is `&'a dyn LeaseLedgerRepository`, not InMemoryUnitOfWork or Transaction

Failure examples:
- The trait is declared in leasing/application so Leasing 'owns' the shape of Billing data
- The implementation takes `&InMemoryUnitOfWork` directly, tying the query to the in-memory adapter

Healer hint: If the reversed-charge test fails, make last_posted_rent_period filter on EntryKind::RentCharge and take the max period without checking for reversals, mirroring has_rent_charge_for.
</details>

### Phase 3 — Add lease lifecycle and rent change use cases

Technical ID: `add-leasing-use-cases` · Leasing · application · medium

**Goal** — Add the application-layer Leasing use cases: draft, draft renewal, sign (running LeaseOverlapPolicy), cancel, discard, end and ChangeRent. Each loads and saves through LeaseRepository inside the unit of work and returns the domain events it raised.

**Why** — The domain methods exist from Horizon 01, but nothing yet loads a lease, applies a rule and saves it inside a transaction. That is what the app's commands will call. Sign is where INV-L2 must hold, inside the same transaction as the write. ChangeRent must refuse rent changes for periods that are already billed, and it learns that only through Billing's query port. The End use case must never end a lease as Renewed, because only renewal activation may do that.

**Changes**
- In events.rs add a `LeasingEvent` enum wrapping LeaseSigned, LeaseActivated, LeaseEnded and RentChanged, so use cases can return a Vec<LeasingEvent>.
- Create use_cases.rs with plain functions that take `&mut dyn LeaseRepository` (plus `today: Date` where needed) and return Result<Vec<LeasingEvent>, AppError>. draft_lease and draft_renewal call insert, so the same LeaseId delivered twice is rejected with LeaseAlreadyExists. sign_lease loads the lease, calls LeaseOverlapPolicy::check against leases_on_unit, then calls sign and saves. cancel_lease and end_lease (which always passes is_renewal = false) load, mutate and save. discard_lease removes the lease only when can_discard() is true and otherwise returns the domain error. A missing lease gives AppError::LeaseNotFound.
- Add change_rent(leases, last_posted: &dyn LastPostedRentPeriodQuery, lease_id, effective_from, amount). Map Some(last) to first_unposted = last.next(), and None to the period of the lease's first schedule entry, then call Lease::change_rent unchanged. An effectiveFrom at or before the last posted period is then rejected with the existing RetroactiveRentChange error.
- Add tests that run each use case through InMemoryUnitOfWork::run, passing `tx.parts()` where both stores are needed: the Slice 1 AC 'Overlapping Signed/Active leases are rejected; a renewal overlapping only its predecessor is accepted' at use-case level; a rejected sign leaves the store unchanged; drafting the same id twice and signing the same lease twice produce no duplicate state; change_rent is rejected at the last posted period and accepted for the next period and when nothing is posted; end_lease never yields EndReason::Renewed.
- Run the full cargo gate.

**Files / areas**
- `crates/rentbook-core/src/leasing/application/use_cases.rs`
- `crates/rentbook-core/src/leasing/application/mod.rs`
- `crates/rentbook-core/src/leasing/domain/events.rs`
- `crates/rentbook-core/src/leasing/domain/mod.rs`

**How to verify**
- **Spec §13: overlapping Signed/Active leases are rejected; a renewal overlapping only its predecessor is accepted** — A use-case test (in crates/rentbook-core/src/leasing/application/use_cases.rs or a tests/ file) signs a second lease on the same unit with overlapping dates, asserts Err(AppError::Leasing(LeasingError::LeaseOverlap { .. })) (or the From-wrapped equivalent), and compares the committed store to a pre-run snapshot
- **Spec §13: rent change applies from its effectiveFrom period; retroactive change is rejected** — A test with a stub LastPostedRentPeriodQuery returning Some(P) asserts change_rent with effective_from = P fails with LeasingError::RetroactiveRentChange { first_unposted: P.next() .. }
- **Duplicate deliveries and invalid commands produce no extra state** — A test runs draft_lease twice with the same id and asserts the second returns Err(AppError::LeaseAlreadyExists(id)) and the store holds one lease
- **Use cases depend on ports, not on the in-memory adapter or Billing** — `grep -n 'InMemoryUnitOfWork\|billing::domain\|Clock' crates/rentbook-core/src/leasing/application/use_cases.rs` matches only inside #[cfg(test)]

**Done when** — Leasing use-case module crates/rentbook-core/src/leasing/application/use_cases.rs with passing use-case tests, including the Slice 1 overlap/renewal acceptance test. Every check under *How to verify* meets its bar.

**Depends on** — Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add Billing last posted rent period query

**Guards**
- g4: ChangeRent reads Billing data only through the LastPostedRentPeriodQuery trait and never imports LeaseLedger.
- g3: end_lease ends a lease only on explicit request; nothing ends a lease automatically.
- g7: today comes in from the caller, who reads the injected Clock; all writes go through the unit of work.
- g10: full cargo gate passes.
- g8: no unsafe code.

<details><summary>Reference — full rubric</summary>

#### Spec §13: overlapping Signed/Active leases are rejected; a renewal overlapping only its predecessor is accepted (`slice1-overlap-acceptance`, minScore 8)

Through sign_lease inside InMemoryUnitOfWork::run, signing a lease that overlaps another Signed or Active lease on the same unit fails with the overlap error and leaves the store unchanged, and signing a renewal that overlaps only its Active predecessor succeeds. Verbatim from spec §13 Slice 1. 10 = also shows a lease drafted earlier in the same run is seen by the check; 8 = reject + accept + unchanged-store tests; minScore 8.

Pass criteria:
- A use-case test (in crates/rentbook-core/src/leasing/application/use_cases.rs or a tests/ file) signs a second lease on the same unit with overlapping dates, asserts Err(AppError::Leasing(LeasingError::LeaseOverlap { .. })) (or the From-wrapped equivalent), and compares the committed store to a pre-run snapshot
- A use-case test signs a renewal whose term overlaps only its Active predecessor and asserts Ok with a LeasingEvent::LeaseSigned
- sign_lease reads others via leases_on_unit(lease.unit_id()) and calls LeaseOverlapPolicy::check before Lease::sign

Failure examples:
- sign_lease saves the Signed lease before running the overlap check, so a rejected sign still leaves a Signed lease staged; it only passes because the test does not compare the store
- The test builds the overlapping leases directly in the store with the domain API and never goes through sign_lease

#### Spec §13: rent change applies from its effectiveFrom period; retroactive change is rejected (`change-rent-retroactive-boundary`, minScore 8)

change_rent derives first_unposted from LastPostedRentPeriodQuery (Some(last) -> last.next(), None -> the lease's first schedule period) and passes it to Lease::change_rent unchanged; RentSchedule::change_rent already rejects effective_from < first_unposted_period with RetroactiveRentChange. 10 = also a test at the very first schedule period when nothing is posted (rejected as RentChangeNotAfterLatest, not Retroactive) proving the None branch; 8 = boundary tests at last and last.next(); minScore 8.

Pass criteria:
- A test with a stub LastPostedRentPeriodQuery returning Some(P) asserts change_rent with effective_from = P fails with LeasingError::RetroactiveRentChange { first_unposted: P.next() .. }
- A test with the same stub asserts effective_from = P.next() succeeds and returns LeasingEvent::RentChanged
- A test with a stub returning None asserts a change for a period after the first schedule period succeeds
- change_rent's signature takes `&dyn LastPostedRentPeriodQuery`, and `grep -n 'LeaseLedger' crates/rentbook-core/src/leasing/application/use_cases.rs` returns nothing

Failure examples:
- first_unposted is set to `last` instead of `last.next()`, so a change for the already-billed period P is accepted
- When RentPeriod::next() returns None (calendar overflow) the code unwraps and panics instead of returning an error
- The test uses an always-None stub only, so the Some branch is never exercised

#### Duplicate deliveries and invalid commands produce no extra state (`idempotent-and-safe-commands`, minScore 7)

draft_lease/draft_renewal reject an existing LeaseId with AppError::LeaseAlreadyExists; signing an already-Signed lease returns the domain InvalidTransition error with no state change; a missing lease returns AppError::LeaseNotFound; discard_lease removes only a Draft; end_lease never produces EndReason::Renewed. 10 = every one of these has its own test that compares the store to a snapshot; 8 = each case is tested at least by its error value; minScore 7.

Pass criteria:
- A test runs draft_lease twice with the same id and asserts the second returns Err(AppError::LeaseAlreadyExists(id)) and the store holds one lease
- A test calls sign_lease twice and asserts the second returns an InvalidTransition error and no second LeaseSigned event
- A test calls a use case with an unknown LeaseId and asserts Err(AppError::LeaseNotFound(id))
- A test calls discard_lease on a Signed lease and asserts it is still in the store
- A test ends an Active lease that has a renewed_from_id via end_lease and asserts the event's reason is Terminated or MovedOut, never Renewed

Failure examples:
- draft_lease uses save() instead of insert(), so a redelivered draft silently overwrites the first one
- discard_lease calls remove() before checking can_discard(), so a Signed lease is deleted
- end_lease passes `lease.renewed_from_id().is_some()` as is_renewal, ending a renewal lease as Renewed

#### Use cases depend on ports, not on the in-memory adapter or Billing (`application-layer-through-ports`, minScore 9)

Every use case takes `&mut dyn LeaseRepository` (and `&dyn LastPostedRentPeriodQuery` for change_rent) plus a `today: Date` where needed, and returns Result<Vec<LeasingEvent>, AppError>; none takes InMemoryUnitOfWork, a Clock, or a Billing domain type. LeasingEvent lives in the Leasing domain events module. 10 = tests show the functions also compile against a Transaction via tx.parts(); 8 = signatures correct; minScore 9.

Pass criteria:
- `grep -n 'InMemoryUnitOfWork\|billing::domain\|Clock' crates/rentbook-core/src/leasing/application/use_cases.rs` matches only inside #[cfg(test)]
- LeasingEvent is declared in crates/rentbook-core/src/leasing/domain/events.rs and exported from crates/rentbook-core/src/leasing/domain/mod.rs
- Each public use-case fn returns Result<Vec<LeasingEvent>, AppError>

Failure examples:
- sign_lease takes `&mut InMemoryUnitOfWork` and calls run itself, so it cannot be composed into a bigger transaction later
- change_rent imports LeaseLedger to compute the last period, breaking the read-only-port rule

Healer hint: If the overlap acceptance test fails on store comparison, run LeaseOverlapPolicy::check on the loaded clone before calling sign() and save() so a rejection returns before anything is staged.
</details>

### Phase 4 — Add lease activator and renewal activation

Technical ID: `add-lease-activator-with-renewal` · Leasing · application · medium

**Goal** — Add LeaseActivator, an idempotent use case that activates every Signed lease whose term has started as of the injected Clock's today. When the lease is a renewal, the same unit of work also ends the predecessor (actualEnd = the day before the renewal's term.start, endReason Renewed) and emits LeaseRenewed, LeaseActivated and LeaseEnded(Renewed) together.

**Why** — The Slice 1 acceptance criterion says 'Activating a renewal ends the predecessor with Renewed in the same transaction'. Today the Renewed end reason depends only on a boolean the caller passes, so any caller could misuse it. Moving that decision into a domain method that checks the renewal link, called only from this transaction, enforces the rule. LeaseRenewed does not exist yet, and the renewal-activation blocker is still open.

**Changes**
- In events.rs add `LeaseRenewed { predecessor_id, renewal_id }` and a LeasingEvent::LeaseRenewed variant.
- Re-export LeaseRenewed and any new domain items from crates/rentbook-core/src/leasing/domain/mod.rs.
- In lease.rs replace the public `end(actual_end, is_renewal: bool)` with `end(actual_end)` (always an ordinary end) and `end_for_renewal(&mut self, renewal: &Lease) -> Result<LeaseEnded, LeasingError>`. end_for_renewal requires renewal.renewed_from_id() == Some(self.id()) and self Active, and sets actual_end to the day before renewal.term.start with EndReason::Renewed. Update the existing Horizon 01 tests and the end_lease use case to the new signatures.
- Create lease_activator.rs with `activate_due_leases(leases: &mut dyn LeaseRepository, clock: &dyn Clock) -> Result<Vec<LeasingEvent>, AppError>`. For each lease from all() that is Signed with term.start <= today, call activate(today). If it is a renewal, load the predecessor, call end_for_renewal and save both, emitting LeaseRenewed, LeaseActivated and LeaseEnded(Renewed). Leases that are already Active produce no events, which makes it idempotent. LeaseActivator never ends a lease for any other reason. Call end_for_renewal only when the predecessor is still Active; if it is already Ended (for example ended early via end_lease), activate the renewal alone with no LeaseRenewed and no error, so one stale predecessor never aborts the other activations in the same run.
- Add tests run through InMemoryUnitOfWork: a renewal activation ends the predecessor as Renewed with the right actualEnd and emits all three events; running the activator twice produces no second state change and no events; a named rollback test, `renewal_activation_failure_rolls_back_both_leases`, fails a handler after the renewal is staged and asserts that both leases are unchanged in the store; an Active lease past its end date is left Active (holdover).
- Bookkeeping step: mark the LeaseRenewed / renewal-activation blocker in docs/roadmaps/rentbook/blockers.md as resolved.
- Run the full cargo gate.

**Files / areas**
- `crates/rentbook-core/src/leasing/domain/lease.rs`
- `crates/rentbook-core/src/leasing/domain/events.rs`
- `crates/rentbook-core/src/leasing/application/lease_activator.rs`
- `crates/rentbook-core/src/leasing/application/mod.rs`
- `crates/rentbook-core/src/leasing/application/use_cases.rs`
- `docs/roadmaps/rentbook/blockers.md`
- `crates/rentbook-core/src/leasing/domain/mod.rs`

**How to verify**
- **Spec §13: activating a renewal ends the predecessor with Renewed in the same transaction** — A test with a FixedClock at the renewal's term.start asserts the predecessor is Ended with end_reason Some(EndReason::Renewed) and actual_end == renewal.term().start() - 1 day, and the renewal is Active
- **EndReason::Renewed can only be produced by end_for_renewal with a matching link** — `grep -rn 'is_renewal' crates/rentbook-core/src/` returns nothing
- **Re-running the activator changes nothing, and holdover leases stay Active** — A test runs activate_due_leases twice with the same FixedClock and asserts the second returns an empty Vec and the store equals the snapshot after the first run
- **Activator stays in Leasing's application layer** — `grep -n 'billing' crates/rentbook-core/src/leasing/application/lease_activator.rs` returns nothing

**Done when** — LeaseActivator in crates/rentbook-core/src/leasing/application/lease_activator.rs with passing tests, including the named renewal rollback test. Every check under *How to verify* meets its bar.

**Depends on** — Add lease lifecycle and rent change use cases, Add all-or-nothing in-memory unit of work

**Guards**
- g3: the activator only activates leases; it never ends a lease except the predecessor of an activating renewal, and holdover leases stay Active.
- g7: today is read from the injected Clock; the renewal changes and events happen inside one unit of work, and a handler failure rolls back both leases.
- g10: full cargo gate passes, including the updated Horizon 01 tests.
- g4: touches only Leasing code plus the unit of work; never imports Billing.
- g8: no unsafe code.

<details><summary>Reference — full rubric</summary>

#### Spec §13: activating a renewal ends the predecessor with Renewed in the same transaction (`slice1-renewal-same-transaction`, minScore 8)

When activate_due_leases activates a Signed renewal whose term has started, the same call ends the Active predecessor with EndReason::Renewed and actual_end = renewal.term.start - 1 day, and returns LeaseRenewed, LeaseActivated and LeaseEnded(Renewed). The named test renewal_activation_failure_rolls_back_both_leases shows a handler failure leaves both leases as they were. 10 = also a test where the renewal starts on the 1st of a month and actual_end is the last day of the previous month; 8 = happy path + named rollback test; minScore 8.

Pass criteria:
- A test with a FixedClock at the renewal's term.start asserts the predecessor is Ended with end_reason Some(EndReason::Renewed) and actual_end == renewal.term().start() - 1 day, and the renewal is Active
- The same test asserts the returned events contain LeasingEvent::LeaseRenewed { predecessor_id, renewal_id }, LeaseActivated for the renewal, and LeaseEnded with reason Renewed
- `cargo test -p rentbook-core renewal_activation_failure_rolls_back_both_leases` runs one test and it passes; it fails a handler after staging and compares both leases to their pre-run values
- Both lease saves happen inside one InMemoryUnitOfWork::run call
- A test ends the predecessor via end_lease before the renewal's term.start, runs activate_due_leases at the renewal's start, and asserts the renewal is Active, the predecessor keeps its original end_reason, no LeaseRenewed is emitted, and another due lease in the same run is also activated

Failure examples:
- actual_end is set to the renewal's term.start, so predecessor and renewal both occupy that day
- The predecessor is ended in a second run call after the renewal is committed, so a failure between them leaves a renewal Active next to an Active predecessor
- The rollback test fails the command before the predecessor is staged, so it never proves both leases roll back

#### EndReason::Renewed can only be produced by end_for_renewal with a matching link (`renewed-reason-only-via-renewal`, minScore 8)

Lease::end no longer takes is_renewal and can only produce Terminated or MovedOut (today `pub fn end(&mut self, actual_end: Date, is_renewal: bool)` decides Renewed from the boolean); end_for_renewal(renewal) rejects a renewal whose renewed_from_id is not self.id() and rejects a non-Active self. 10 = tests for wrong link, non-Active predecessor, and a renewal whose start is not after the predecessor's term.start; 8 = wrong-link and non-Active tests; minScore 8.

Pass criteria:
- `grep -rn 'is_renewal' crates/rentbook-core/src/` returns nothing
- A test calls end_for_renewal with a lease whose renewed_from_id is a different id and asserts Err and that self is unchanged
- A test calls end_for_renewal on a Signed (not Active) lease and asserts Err(LeasingError::InvalidTransition { .. }) or a dedicated error
- The pre-existing Horizon 01 tests that called end(x, true) are rewritten to use end_for_renewal, and none were deleted without a replacement

Failure examples:
- end_for_renewal only checks renewal.renewed_from_id().is_some(), so any renewal can end any Active lease as Renewed
- The old end(_, true) tests are simply deleted, losing coverage of the Renewed path
- end_for_renewal computes actual_end before validating, and an actual_end before term.start (renewal starting on the predecessor's first day) is stored

#### Re-running the activator changes nothing, and holdover leases stay Active (`activator-idempotent-and-no-expiry`, minScore 8)

Lease::activate already returns Ok(None) for Signed-before-start and Active leases; activate_due_leases relies on that so a second run yields no events and no state change, and it never ends a lease except a renewal's predecessor. 10 = the second run is compared against a full store snapshot and a Signed lease starting tomorrow is shown untouched; 8 = second-run-no-events + holdover tests; minScore 8.

Pass criteria:
- A test runs activate_due_leases twice with the same FixedClock and asserts the second returns an empty Vec and the store equals the snapshot after the first run
- A test with an Active lease and a FixedClock date after its term.end asserts the lease is still Active with end_reason None after the activator runs
- A test with a Signed lease whose term.start is after the clock's today asserts it is still Signed
- activate_due_leases takes `&dyn Clock` and reads today once via clock.today()

Failure examples:
- The activator re-runs end_for_renewal for a renewal that is already Active, and the second call errors because the predecessor is already Ended
- The activator iterates Draft and Ended leases and calls activate on them, turning Lease::activate's InvalidTransition error into a failed run
- An 'expired' branch ends Active leases past term.end, breaking ADR 0002

#### Activator stays in Leasing's application layer (`leasing-application-boundary`, minScore 9)

lease_activator.rs imports only Leasing domain, Leasing application ports, crate::application error/plumbing and crate::shared; LeaseRenewed is a Leasing domain event exported from leasing/domain/mod.rs. 10 = activator takes only `&mut dyn LeaseRepository` and `&dyn Clock`; 8 = no Billing import; minScore 9.

Pass criteria:
- `grep -n 'billing' crates/rentbook-core/src/leasing/application/lease_activator.rs` returns nothing
- LeaseRenewed is declared in crates/rentbook-core/src/leasing/domain/events.rs and appears in the `pub use events::{...}` line of crates/rentbook-core/src/leasing/domain/mod.rs
- activate_due_leases's parameters are `&mut dyn LeaseRepository` and `&dyn Clock` (no InMemoryUnitOfWork)

Failure examples:
- LeaseRenewed is added to events.rs but not re-exported, so the activator reaches into a private module path or the event is unusable from tests/
- The activator creates the LeaseLedger for the renewal, pulling Billing into Leasing

Healer hint: If the second-run idempotency test fails, skip leases that are not Signed before calling activate, and only call end_for_renewal when activate returned Some(LeaseActivated) for the renewal.
</details>

### Phase 5 — Add LeaseTermsQuery read port

Technical ID: `add-lease-terms-query` · Leasing · application · small

**Goal** — Add LeaseTermsQuery, a Leasing-owned read-only port that gives Billing the leases to post as of today. For each one it returns the lease id, currency, dueDay, billable periods up to today (or up to actualEnd), and the rent amount for each period. Billing never loads a Lease.

**Why** — RentPoster belongs to Billing, but rent amounts, due days and which periods are billable are Leasing facts. The spec allows Billing to read them only through a read-only query port owned by Leasing. The open 'RentPoster has no lease enumeration' blocker is resolved by putting the listing method on this port. Lease::billable_periods already handles Active (holdover included) and Ended leases, so this port only reshapes existing domain data.

**Changes**
- Create lease_terms_query.rs with the trait `LeaseTermsQuery { fn leases_to_post(&self, today: Date) -> Vec<LeaseToPost>; }`. `LeaseToPost` is a plain value struct with lease_id, currency, due_day and a Vec of (RentPeriod, Money) built from billable_periods(today) and the RentSchedule rent for each period. Include only Active and Ended-with-actual_end leases, and leave out Draft, Signed and Cancelled. Expose only what RentPoster uses, per the YAGNI gates.
- Add the implementation `RepositoryLeaseTerms<'a>(&'a dyn LeaseRepository)` that builds LeaseToPost values from all().
- Unit-test with invented leases: an Active lease in holdover lists periods through today's period; an early-ended lease stops at actualEnd's period; a rent change gives the new amount from its effective period; Signed and Cancelled leases are not listed.
- Bookkeeping step: mark the RentPoster-enumeration blocker in docs/roadmaps/rentbook/blockers.md as resolved.
- Run the full cargo gate.

**Files / areas**
- `crates/rentbook-core/src/leasing/application/lease_terms_query.rs`
- `crates/rentbook-core/src/leasing/application/mod.rs`
- `docs/roadmaps/rentbook/blockers.md`

**How to verify**
- **Listed periods follow Lease::billable_periods for holdover and early end** — A test with an Active lease whose term.end is before today asserts the last listed period is RentPeriod::of(today)
- **Each period carries the rent in effect for it, in the lease's currency** — A test changes rent from period P and asserts the amount for P.prev() is the old rent and for P is the new rent
- **Draft, Signed and Cancelled leases are not listed** — A test with one Signed and one Cancelled lease in the repository asserts leases_to_post returns no entry for either id
- **LeaseTermsQuery is a Leasing-owned port returning values only** — The LeaseToPost struct and the LeaseTermsQuery trait declaration contain no Lease or RentSchedule field or return type

**Done when** — LeaseTermsQuery trait with its repository-backed implementation in crates/rentbook-core/src/leasing/application/lease_terms_query.rs and passing tests. Every check under *How to verify* meets its bar.

**Depends on** — Add all-or-nothing in-memory unit of work

**Guards**
- g4: Leasing owns this read-only port and returns only IDs and values (Money, RentPeriod, due day, currency), never a Lease.
- g3: Active leases past their end date stay listed and billable through today.
- g5: rent is Money in integer minor units with a currency code.
- g10: full cargo gate passes.
- g7: today is passed in by the caller from the injected Clock; no events raised.
- g8: no unsafe code.

<details><summary>Reference — full rubric</summary>

#### Listed periods follow Lease::billable_periods for holdover and early end (`billable-periods-respect-holdover-and-end`, minScore 8)

leases_to_post(today) builds each lease's periods from Lease::billable_periods(today), which already runs through today's period for Active leases and through min(actual_end, today)'s period for Ended leases. 10 = also an Ended lease whose actual_end is after today (lists only through today); 8 = holdover and early-end tests; minScore 8.

Pass criteria:
- A test with an Active lease whose term.end is before today asserts the last listed period is RentPeriod::of(today)
- A test with a lease ended early (actual_end mid-month before term.end) asserts the last listed period is actual_end's period and nothing after it
- The implementation calls Lease::billable_periods rather than recomputing the period walk

Failure examples:
- The query clamps periods to term.end, so a holdover lease stops being billed (violates ADR 0002)
- The query reimplements the period loop starting from RentPeriod::of(term.start) and stopping at term.end's period, ignoring actual_end

#### Each period carries the rent in effect for it, in the lease's currency (`rent-per-period-from-schedule`, minScore 8)

Each (RentPeriod, Money) pair uses RentSchedule::rent_for(period), so a rent change applies from its effective_from period onward and not before; LeaseToPost.currency equals the schedule's currency and due_day equals Lease::due_day. Spec §13: 'Rent change applies from its effectiveFrom period'. 10 = a test with two rent changes checks the amount for the period before, at, and after each; 8 = one change tested at before/at boundary; minScore 8.

Pass criteria:
- A test changes rent from period P and asserts the amount for P.prev() is the old rent and for P is the new rent
- A test asserts LeaseToPost.currency and LeaseToPost.due_day equal the lease's schedule currency and due_day
- No f32/f64 appears in crates/rentbook-core/src/leasing/application/lease_terms_query.rs; amounts stay Money

Failure examples:
- Every period gets rent_schedule.entries().last() (the latest rent), so earlier periods are billed at the changed rent
- rent_for returning None is unwrapped and panics instead of skipping or erroring

#### Draft, Signed and Cancelled leases are not listed (`only-postable-leases-listed`, minScore 7)

leases_to_post includes only Active leases and Ended leases with an actual_end; Draft, Signed and Cancelled (Ended with actual_end None) are excluded entirely, not listed with an empty period list. 10 = each excluded status has its own assertion; 8 = Signed and Cancelled tests; minScore 7.

Pass criteria:
- A test with one Signed and one Cancelled lease in the repository asserts leases_to_post returns no entry for either id
- A test with a mixed repository asserts the returned lease_ids are exactly the Active and actually-Ended ones

Failure examples:
- Signed leases are listed with an empty period Vec, so RentPoster creates an empty LeaseLedger for a lease that never started
- Cancelled leases are filtered by status == Ended only and included

#### LeaseTermsQuery is a Leasing-owned port returning values only (`leasing-owned-value-port`, minScore 9)

The trait lives in crates/rentbook-core/src/leasing/application/lease_terms_query.rs; LeaseToPost holds only LeaseId, Currency, due day, and (RentPeriod, Money) pairs; no Lease or RentSchedule crosses the port. Fields not used by RentPoster are absent. 10 = LeaseToPost derives Debug/Clone/PartialEq and has no Lease-typed field anywhere; 8 = value-only signature; minScore 9.

Pass criteria:
- The LeaseToPost struct and the LeaseTermsQuery trait declaration contain no Lease or RentSchedule field or return type
- `grep -rn 'billing' crates/rentbook-core/src/leasing/application/lease_terms_query.rs` returns nothing
- RepositoryLeaseTerms holds `&'a dyn LeaseRepository`

Failure examples:
- leases_to_post returns Vec<Lease> or a struct that embeds the Lease, letting Billing load the Leasing aggregate
- LeaseToPost adds tenant ids, deposit or term fields that RentPoster never reads

Healer hint: If the rent-change test fails, map each period through rent_schedule().rent_for(period) instead of a single amount per lease.
</details>

### Phase 6 — Add idempotent RentPoster with tracking start cutoff

Technical ID: `add-idempotent-rent-poster` · Billing · application · medium

**Goal** — Add RentPoster, which posts exactly one RentCharge per billable period for every lease that LeaseTermsQuery lists. It starts at the first period on or after the ledger's tracking start (its OpeningBalance date), or at term.start's period when there is no opening balance, and stops at actualEnd's period. It creates the lease's LeaseLedger on first post if none exists.

**Why** — Posting monthly rent exactly once is the core Billing promise of Slice 1, and the user confirmed it is in this round. LeaseLedger::post_rent_charge is already idempotent for each period. The missing parts are walking the leases, the tracking-start cutoff (so a lease that started two years ago with an opening balance of 0 posts no back rent), creating the ledger, and a property test showing that repeated runs never double-charge (INV-B2).

**Changes**
- In lease_ledger.rs make tracking start public as `pub fn tracking_start(&self) -> Option<Date>` (the OpeningBalance entry date), reusing the private opening_balance_date logic.
- Create rent_poster.rs with `post_due_rent(terms: &dyn LeaseTermsQuery, ledgers: &mut dyn LeaseLedgerRepository, clock: &dyn Clock) -> Result<usize, AppError>`. For each LeaseToPost, get or create the ledger with LeaseLedger::new(lease_id, currency). Skip periods whose first day is before tracking_start. Call post_rent_charge(period, period.due_date(due_day), amount), counting only Posted outcomes, then save. The caller runs it in a unit of work, using tx.parts() for the leases and the ledgers.
- Add named tests: `posting_rent_twice_creates_exactly_one_charge`; `lease_started_two_years_ago_with_opening_balance_zero_posts_no_past_rent`; `early_termination_stops_posting_after_actual_end_period`; a holdover lease posts through today's period; a lease with no opening balance bills from term.start's period; a forced handler failure leaves no ledger created.
- Create tests/rent_poster_properties.rs with an `inv_b2_` proptest. It generates random sequences of RentPoster runs at non-decreasing FixedClock dates, with repeats and interleaved rent changes, and asserts there is never more than one RentCharge per (lease, period). It uses only public paths and proptest (already a dev dependency).
- Bookkeeping step: mark the trackingStart-cutoff blocker in docs/roadmaps/rentbook/blockers.md as resolved, and keep the positive-OpeningBalance-period blocker open with a note that RentPoster does not fill that period.
- Run the full cargo gate.

**Files / areas**
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`
- `crates/rentbook-core/src/billing/application/rent_poster.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `crates/rentbook-core/tests/rent_poster_properties.rs`
- `docs/roadmaps/rentbook/blockers.md`

**How to verify**
- **Spec §13: posting rent twice creates exactly one charge (with the inv_b2_ property)** — `cargo test -p rentbook-core posting_rent_twice_creates_exactly_one_charge` runs one test and passes; it asserts the second run returns Ok(0)
- **Spec §13: a lease started 2 years ago with an opening balance of ₪0 posts no past rent** — `cargo test -p rentbook-core lease_started_two_years_ago_with_opening_balance_zero_posts_no_past_rent` passes and asserts no RentCharge has a period whose first_day() is before the opening balance date
- **Spec §13: early termination stops posting after actualEnd's period; a holdover keeps billing** — `cargo test -p rentbook-core early_termination_stops_posting_after_actual_end_period` passes; it runs the poster at a date months after actual_end and asserts the latest charged period equals RentPeriod::of(actual_end)
- **Ledger creation happens inside the unit of work through ports only** — A test runs post_due_rent inside InMemoryUnitOfWork::run with a handler that returns Err, and asserts ledger(lease_id) is None afterwards

**Done when** — RentPoster in crates/rentbook-core/src/billing/application/rent_poster.rs with the three named Slice 1 acceptance tests and the `inv_b2_` proptest in crates/rentbook-core/tests/rent_poster_properties.rs passing. Every check under *How to verify* meets its bar.

**Depends on** — Add LeaseTermsQuery read port, Add all-or-nothing in-memory unit of work

**Guards**
- g3: Active leases in holdover are billed through today; posting stops only at actualEnd for Ended leases.
- g4: RentPoster reads lease data only through the LeaseTermsQuery trait and never imports Lease.
- g5: charges are Money in integer minor units; no floats.
- g7/g9: today comes only from the injected Clock (FixedClock in tests); posting runs inside the unit of work.
- g10: proptest stays dev-only; full cargo gate passes.
- g8: no unsafe code.

<details><summary>Reference — full rubric</summary>

#### Spec §13: posting rent twice creates exactly one charge (with the inv_b2_ property) (`slice1-posting-twice-one-charge`, minScore 8)

Running post_due_rent twice at the same date leaves exactly one RentCharge per (lease, period) and the second run reports 0 posted; the inv_b2_ proptest in crates/rentbook-core/tests/rent_poster_properties.rs holds over random non-decreasing run dates with repeats and rent changes. Relies on LeaseLedger::post_rent_charge returning PostOutcome::AlreadyPosted for an existing period. 10 = proptest also asserts the posted-count sum equals the final RentCharge count; 8 = named test + proptest pass; minScore 8.

Pass criteria:
- `cargo test -p rentbook-core posting_rent_twice_creates_exactly_one_charge` runs one test and passes; it asserts the second run returns Ok(0)
- `cargo test -p rentbook-core --test rent_poster_properties inv_b2_` runs at least one proptest and passes
- The proptest counts RentCharge entries grouped by period for each lease and asserts every count is <= 1
- tests/rent_poster_properties.rs uses only `rentbook_core::` public paths (no `#[path]` or crate-internal access), and proptest stays under [dev-dependencies] in crates/rentbook-core/Cargo.toml

Failure examples:
- post_due_rent counts AlreadyPosted outcomes as posted, so the second run reports N instead of 0
- The proptest only generates strictly increasing dates and never repeats a run at the same date
- The proptest generates rent changes that are retroactive and the run errors, so the property is only checked on the trivial first iteration

#### Spec §13: a lease started 2 years ago with an opening balance of ₪0 posts no past rent (`slice1-tracking-start-cutoff`, minScore 8)

Periods whose first day is before the ledger's tracking start (the OpeningBalance entry date, today found by the private opening_balance_date) are skipped; a ledger without an opening balance bills from term.start's period. 10 = also a test with tracking start mid-month showing that month is skipped and the next one is billed; 8 = named test + no-opening-balance test; minScore 8.

Pass criteria:
- `cargo test -p rentbook-core lease_started_two_years_ago_with_opening_balance_zero_posts_no_past_rent` passes and asserts no RentCharge has a period whose first_day() is before the opening balance date
- A test with tracking start on the 15th of a month asserts that month has no charge and the following month does (first period starting on or after tracking start)
- A test with no opening balance asserts the first charge is for RentPeriod::of(term.start)
- LeaseLedger exposes `pub fn tracking_start(&self) -> Option<Date>` and RentPoster uses it rather than reading entries()[0] itself

Failure examples:
- The cutoff compares RentPeriod::of(tracking_start) <= period, so the month containing a mid-month tracking start is billed (spec says first period starting on or after it)
- post_rent_charge's due date falls before the opening balance and fails with DatedBeforeOpeningBalance, aborting the whole run instead of the period being skipped
- A ₪0 opening balance is rejected by post_opening_balance or treated as 'no opening balance', so the cutoff is not applied

#### Spec §13: early termination stops posting after actualEnd's period; a holdover keeps billing (`slice1-early-termination-and-holdover`, minScore 8)

An Ended lease gets charges through actual_end's period and none after, even when later runs happen; an Active lease past term.end gets a charge for each period through today's. 10 = the holdover test runs twice across a month boundary and gets exactly one new charge; 8 = both named behaviours tested; minScore 8.

Pass criteria:
- `cargo test -p rentbook-core early_termination_stops_posting_after_actual_end_period` passes; it runs the poster at a date months after actual_end and asserts the latest charged period equals RentPeriod::of(actual_end)
- A test with an Active lease past term.end asserts a charge exists for RentPeriod::of(today)
- Charges use Money from LeaseTermsQuery and a due date from RentPeriod::due_date(due_day)

Failure examples:
- RentPoster stops at term.end's period for every lease, so holdover months go unbilled
- The early-termination test runs only once on actual_end's date, so a bug that bills later periods on later runs is not caught

#### Ledger creation happens inside the unit of work through ports only (`ledger-creation-atomic-and-ported`, minScore 8)

post_due_rent takes `&dyn LeaseTermsQuery`, `&mut dyn LeaseLedgerRepository` and `&dyn Clock`; it creates a LeaseLedger with the currency from LeaseToPost when none exists, and a forced handler failure after posting leaves no ledger committed. It never imports a Leasing domain type. 10 = a test also shows an existing ledger's currency is not overwritten; 8 = rollback test + import check; minScore 8.

Pass criteria:
- A test runs post_due_rent inside InMemoryUnitOfWork::run with a handler that returns Err, and asserts ledger(lease_id) is None afterwards
- A test runs post_due_rent for a lease with no ledger and asserts a ledger now exists whose currency() equals the lease's rent currency
- `grep -n 'leasing::domain' crates/rentbook-core/src/billing/application/rent_poster.rs` matches nothing outside #[cfg(test)]
- post_due_rent reads the date only via clock.today()

Failure examples:
- post_due_rent takes `&dyn LeaseRepository` and calls billable_periods itself, bypassing LeaseTermsQuery
- The ledger is created with a hard-coded ILS currency, so a USD lease fails with CurrencyMismatch on its first charge
- The rollback test fails the command before any ledger is staged, so it proves nothing about ledger creation

Healer hint: If the tracking-start test fails, skip a period when period.first_day() < tracking_start (not when RentPeriod::of(tracking_start) > period), so the month containing a mid-month opening balance is not billed.
</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: Horizon 01 Lease domain API | present: crates/rentbook-core/src/leasing/domain/lease.rs has Lease::draft(NewLease), draft_renewal(prior_id, NewLease), sign(), cancel(today: Date), activate(today: Date) -> Result<Option<LeaseActivated>> (idempotent), end(actual_end: Date, is_renewal: bool), billable_periods(up_to: Date), change_rent(effective_from, amount, first_unposted_period), can_discard(), is_holdover(today). Lease carries unit_id() and renewed_from_id() accessors and derives Clone + PartialEq + Eq. | crates/rentbook-core/src/leasing/domain/lease.rs | Build the use cases on these signatures as they are. Clone + Eq makes a staged-copy unit of work and the tests that check stores are unchanged straightforward. |
| conflict: how today reaches the domain | The domain methods take a plain `today: Date` / `up_to: Date`, not a Clock. Only tests build a FixedClock (shared/clock.rs: trait Clock { fn today(&self) -> Date }, not Send/Sync). | crates/rentbook-core/src/shared/clock.rs | Application use cases, LeaseOverlapPolicy callers and RentPoster should hold a &dyn Clock and pass clock.today() into the domain. Do not change the domain signatures to take a Clock. |
| conflict: ChangeRent contract is first_unposted, not last_posted | Lease::change_rent and RentSchedule::change_rent take `first_unposted_period` and reject effective_from < first_unposted (RetroactiveRentChange). They also separately reject effective_from <= the latest schedule entry (RentChangeNotAfterLatest). | crates/rentbook-core/src/leasing/domain/rent_schedule.rs | The ChangeRent use case must map Billing's last_posted_period: Option<RentPeriod> to first_unposted = last.next(), or the term.start period when nothing is posted, so 'at or before last posted' is rejected. No domain change is needed; the existing inv_l6 tests stay valid. |
| conflict: Cancelled is Ended without actual_end | LeaseStatus only has Draft/Signed/Active/Ended. cancel() sets status Ended, end_reason Cancelled and actual_end None, so a Cancelled lease is an Ended lease with no actual_end. | crates/rentbook-core/src/leasing/domain/lease_status.rs | The INV-L2 effective-range function must give Ended+Cancelled (actual_end None) no range, and must not take its range from term. Ended with Some(actual_end) gives [term.start, actual_end]. inv_l2 tests must check that a Cancelled lease does not block. |
| needs: INV-L2 overlap support | missing: there is no LeaseOverlapPolicy, no effective_range method and no overlap error variant in LeasingError. DateRange::overlaps exists and is inclusive on both ends (start <= other.end && other.start <= end). DateRange::new rejects start > end. | crates/rentbook-core/src/shared/date_range.rs | Add Lease::effective_range(today) -> Option<DateRange>, a LeaseOverlapPolicy domain service in leasing/domain, and a LeasingError::Overlap{..} variant. Reuse DateRange::overlaps, and build the Active range as [start, max(end, today)]. |
| needs: LeaseRenewed event | missing: events.rs defines only LeaseSigned, LeaseActivated, LeaseEnded{lease_id, reason, actual_end: Option<Date>} and re-exports RentChanged (from rent_schedule.rs). There is no LeaseRenewed and no DomainEvent/LeasingEvent enum to return as a list. | crates/rentbook-core/src/leasing/domain/events.rs | Add LeaseRenewed (predecessor and renewal ids) and an event enum, so use cases can 'return the domain events raised' and synchronous handlers in the unit of work can be dispatched. |
| conflict: renewal end reason is a caller boolean | end(actual_end, is_renewal: bool) decides EndReason::Renewed purely from the flag. Nothing checks that the lease is really the predecessor of an activating renewal. | crates/rentbook-core/src/leasing/domain/lease.rs | Only the renewal-activation transaction should pass is_renewal=true. The public End use case should always pass false, or the plan should add an end_for_renewal domain method and keep the bool private. |
| needs: Discard operation | missing: Lease has only can_discard() (status == Draft) and no discard method. Discard can only mean deleting the lease from the repository. | crates/rentbook-core/src/leasing/domain/lease.rs | The LeaseRepository port needs a remove/delete operation, staged in the unit of work, that the Discard use case calls only when can_discard() is true. |
| needs: billable_periods actualEnd handling | present: billable_periods(up_to) runs from the first schedule entry's period through actual_end.min(up_to) for Ended leases and through up_to for Active ones (holdover included). It returns empty for Draft, Signed and Cancelled. The doc comment says the trackingStart cutoff is deliberately not applied and is left to Billing's rent posting. | crates/rentbook-core/src/leasing/domain/lease.rs | LeaseTermsQuery can expose billable_periods unchanged. RentPoster filters to periods whose first_day >= trackingStart, so no domain signature change is needed and the existing tests stay valid. |
| needs: ledger read access for trackingStart and last posted period | missing (as public API): LeaseLedger::opening_balance_date() and has_rent_charge_for(period) are private, and there is no last_posted_rent_period(). Entries are public through entries(), with kind() and period(). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Add public tracking_start() and last_posted_rent_period() on LeaseLedger (or compute them in billing/application from entries()). These back RentPoster's cutoff and the Billing-owned LastPostedRentPeriodQuery. |
| needs: idempotent rent posting primitive | present: post_rent_charge(period, date, amount) returns PostOutcome::AlreadyPosted when any RentCharge for that period exists, even a reversed one, and rejects non-positive amounts. The inv_b2_* tests already cover this. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | RentPoster can rely on this per period for idempotency. The INV-B2 proptest for RentPoster should be a new property test, not a change to the existing ledger proptest. |
| conflict: charge date must not precede OpeningBalance | append() rejects any entry dated before the OpeningBalance date (DatedBeforeOpeningBalance). post_opening_balance also fails unless the ledger is empty (OpeningBalanceNotFirst). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | RentPoster should date each charge at period.due_date(due_day) for periods with first_day >= trackingStart, which never fails this check. Test fixtures must post the OpeningBalance before any rent charge. |
| needs: ledger creation and currency | unknown: LeaseLedger::new(lease_id, currency) must be called by someone, and no code creates a ledger for a lease. The currency is available from lease.rent_schedule().currency(). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Decide who creates the ledger: RentPoster on first post (get-or-create in the ledger store) or a handler on LeaseSigned or LeaseActivated. LeaseTermsQuery must also expose the currency, or the rent Money that carries it. |
| needs: application/ports/repository/unit-of-work layer | missing: crates/rentbook-core/src only has leasing/domain, billing/domain and shared. Each module's mod.rs is just `pub mod domain;`, and there is no application, ports, infra, repository, UnitOfWork or in-memory adapter code. | crates/rentbook-core/src/lib.rs | Plan new leasing/application, billing/application and an infra/in_memory (or similar) module wired through lib.rs and the module mod.rs files. Port traits live in the provider module (LeaseTermsQuery in leasing, LastPostedRentPeriodQuery in billing), so the dependency stays one-way per port. |
| needs: application error type | missing: there are only the domain enums LeasingError and BillingError (thiserror), and no error that wraps both or covers unit-of-work, not-found or forced-failure cases. | crates/rentbook-core/src/leasing/domain/errors.rs | Add an application-level error (for example AppError with #[from] LeasingError and BillingError, plus LeaseNotFound and HandlerFailed). The unit of work's commit/rollback and the forced-failure tests both use it. |
| needs: id allocation | present (caller-supplied): LeaseId, UnitId and LedgerEntryId are u64 newtypes built with from_raw. NewLease carries its id, and there is no id generator. LedgerEntryId is allocated per ledger as entries.len()+1. | crates/rentbook-core/src/shared/ids.rs | Draft use-case commands can take the LeaseId from the caller or test; no generator port is required this round. Double-delivery of Draft with the same id must be rejected or treated as a no-op by the repository. |
| needs: existing invariant test coverage | present: inv_l1_*, inv_l3_*, inv_l4_*, inv_l5_*, inv_l6_* (lease.rs, rent_schedule.rs), inv_b1/b2/b3/b5/b10 (lease_ledger.rs, money.rs) and a ledger proptest in tests/lease_ledger_properties.rs. No inv_l2_* tests exist yet. | crates/rentbook-core/tests/lease_ledger_properties.rs | New tests must use the inv_l2_ prefix and an inv_b2_ prefix for the RentPoster proptest. Integration tests in tests/ can only reach public paths such as rentbook_core::billing::domain::*. |
| needs: Cargo deps unchanged | present: rentbook-core's only normal deps are thiserror 2 and time 0.3 (default-features=false). proptest 1 and time with the macros feature are dev-only. The workspace has a single member. | crates/rentbook-core/Cargo.toml | The in-memory stores and unit of work must use only std (HashMap/BTreeMap, clone-and-swap). Do not add any crate. |
| guard g9: time without default features | OffsetDateTime::now_utc() is unavailable, so all time must come from an injected Clock. | crates/rentbook-core/Cargo.toml | LeaseActivator, RentPoster and the overlap check (Active holdover range) take a &dyn Clock or Date, and tests use FixedClock. |
| guard g7: synchronous events inside the transaction | No event dispatch exists yet. Lease domain methods return event structs directly. | crates/rentbook-core/src/leasing/domain/events.rs | The unit of work must run handlers before commit on staged state, and a handler error must discard the stage. The forced-failure test injects a failure there and after the first aggregate is staged, never after commit. |
| guard g4: cross-module access only through provider-owned query ports | Today leasing and billing domains never import each other. change_rent already takes first_unposted from the caller so that Leasing never reads Billing. | crates/rentbook-core/src/leasing/domain/lease.rs | RentPoster (billing) must read only the LeaseTermsQuery trait and never Lease. The ChangeRent use case (leasing/application) must read only Billing's LastPostedRentPeriodQuery and never LeaseLedger. Only the cross-module unit of work and the in-memory infra may know both stores. |
| guard g3: no auto-expiry and holdover blocks | is_holdover() and billable_periods already treat Active past term.end as billable through up_to, and nothing auto-ends a lease. | crates/rentbook-core/src/leasing/domain/lease.rs | LeaseActivator only activates leases; it never ends one. The overlap policy must use max(term.end, today) for Active leases so that holdover blocks. An inv_l2 holdover test is required. |
| guard g8/g10: forbid(unsafe) and the full gate | lib.rs has #![forbid(unsafe_code)]. The gate is cargo build, test --workspace, clippy -D warnings and fmt --check. | crates/rentbook-core/src/lib.rs | Every phase must pass clippy -D warnings, which means no unused port methods or dead code in in-memory adapters, and no interior-mutability hacks that need unsafe. |
| conflict: decisions.md still says local-only git | docs/roadmaps/rentbook/decisions.md line 3 records 'Git is local only and nothing is pushed to any remote', and there is no superseding entry. git status also shows an uncommitted change to docs/roadmaps/rentbook/discoveries.md. | docs/roadmaps/rentbook/decisions.md | The plan needs a step that appends the superseding push-allowed decision, and it must keep pushing to explicit user requests only. It should also account for the pending discoveries.md edit before the first phase commit. |
| needs: open blockers this round resolves | present: docs/roadmaps/rentbook/blockers.md lists the ChangeRent first_unposted source, RentPoster enumeration, trackingStart cutoff placement, cross-aggregate UoW and LeaseRenewed as open. It also lists the positive-OpeningBalance and allocation/reversal blockers. | docs/roadmaps/rentbook/blockers.md | Phases should close the five in-scope blockers explicitly. They should leave the positive-OpeningBalance-period, allocation-model and reversal-cascade blockers recorded as open. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | The UI must never compute balances or touch keys; it only displays what the Rust core returns. Domain logic must not move into TypeScript. | always | docs/adr/0001-tauri-rust-core.md | every phase (repo-wide) |
| g2 | Tauri capabilities stay minimal: no shell, fs or http plugins in the webview. | always | docs/adr/0001-tauri-rust-core.md | every phase (repo-wide) |
| g3 | No scheduled 'expire leases' job. Leases stay Active (Holdover) past their end date until ended or renewed. RentPoster bills Active leases through today, and an Active lease past its end still blocks other leases on the unit. | always | docs/adr/0002-leases-never-end-automatically.md | Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add Billing last posted rent period query, Add lease lifecycle and rent change use cases, Add lease activator and renewal activation, Add LeaseTermsQuery read port, Add idempotent RentPoster with tracking start cutoff |
| g4 | Layering is ui -> IPC -> commands -> application services -> domain. Only infra touches SQLite, Drive or the filesystem. Cross-module references are by ID only, no aggregate loads another module's aggregate, and other modules' data is read through read-only query ports owned by the providing module. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add Billing last posted rent period query, Add lease lifecycle and rent change use cases, Add lease activator and renewal activation, Add LeaseTermsQuery read port, Add idempotent RentPoster with tracking start cutoff |
| g5 | Money is integer minor units plus a currency code, with no floats anywhere. Money crosses IPC as integer minor units and dates as ISO dates. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5, §11 | Add LeaseTermsQuery read port, Add idempotent RentPoster with tracking start cutoff |
| g6 | The webview uses a strict CSP (default-src 'self'), loads no remote URLs and makes zero network calls. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | every phase (repo-wide) |
| g7 | Domain events are in-process and synchronous, inside the command's transaction; a handler failure rolls back the whole command (no async dispatch, outbox or broker). Time comes from an injected Clock. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 (D10) | Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add Billing last posted rent period query, Add lease lifecycle and rent change use cases, Add lease activator and renewal activation, Add LeaseTermsQuery read port, Add idempotent RentPoster with tracking start cutoff |
| g8 | #![forbid(unsafe_code)] — no unsafe code anywhere in rentbook-core. | on compile | crates/rentbook-core/src/lib.rs | Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add Billing last posted rent period query, Add lease lifecycle and rent change use cases, Add lease activator and renewal activation, Add LeaseTermsQuery read port, Add idempotent RentPoster with tracking start cutoff |
| g9 | time is a dependency with default-features = false, so OffsetDateTime::now_utc() is unavailable and only the injected Clock can read time; normal deps are only thiserror and time, proptest is dev-only. | on build | crates/rentbook-core/Cargo.toml | Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add idempotent RentPoster with tracking start cutoff |
| g10 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check must pass on a clean checkout; no Tauri, SQLite, network or crypto deps in rentbook-core. | always | docs/roadmaps/rentbook/vision.md | Add lease overlap rule, Add all-or-nothing in-memory unit of work, Add Billing last posted rent period query, Add lease lifecycle and rent change use cases, Add lease activator and renewal activation, Add LeaseTermsQuery read port, Add idempotent RentPoster with tracking start cutoff |
| g11 | Nothing is pushed to any git remote (local-only git), even though an origin remote is configured. (superseded by the user on 2026-12-06: pushing is allowed, but only when the user asks) | always | docs/roadmaps/rentbook/decisions.md | every phase (repo-wide) |

## Out of Scope

- Payment allocation and the allocation model (field vs separate records vs hybrid). The representation of allocations on immutable entries is still an open blocker.
- Credit auto-apply when a new charge posts. It depends on the unresolved allocation model, and the 'overpayment auto-applies' AC waits for it.
- Reversal cascading (payment reversal undoing allocations and auto-applied credit; reversing an allocated RentCharge returning allocations to Credit). Both are open blockers about spec semantics.
- The INV-B4 proptest. INV-B4 is about allocations, which are deferred.
- Making a positive OpeningBalance an allocatable charge with a period. It is tied to the allocation model, and the blocker stays open.
- Arrears and Holdovers projections/read models. They need allocation-aware outstanding amounts, and the brief defers them.
- noticeDeadline and the Expirations flag. The brief explicitly excludes them, and they belong to the reminder/dashboard work.
- Deposits and deposit carry-over (CarryOut/CarryIn) in the renewal transaction. Deposits belong to Slice 3.
- Properties/Units/Tenants aggregates and CSV import. They are separate supporting contexts, not needed for the lease/rent rules in this round.
- SQLite/SQLCipher persistence, encryption, setup/unlock/recovery, and encrypted export/import. They belong to the later security round, and repositories stay in-memory per decision.
- Tauri app shell, IPC commands and the React UI. The core must stay free of Tauri deps, and the UI comes in a later round.
- Pushing to origin or opening PRs as part of any phase. The new decision allows pushing, but phases push only when the user explicitly asks.
- Payment allocation and the allocation model: fails gate 1 (Asked for). The user held it back, and the allocation-representation blocker is still open.
- Credit auto-apply when a new RentCharge posts: fails gate 1 (Asked for). The user held it back, and it depends on the unresolved allocation model.
- Reversal cascading (a payment reversal undoing allocations and auto-applied credit): fails gate 1 (Asked for). The user held it back, and the spec-semantics blockers are still open.
- INV-B4 proptest: fails gate 2 (Needed now). It covers allocations, which are deferred.
- Giving a positive OpeningBalance a period as an allocatable charge: fails gate 2 (Needed now). It is tied to the allocation model, and the blocker stays recorded as open.
- LeaseSigned event handler that creates the LeaseLedger: fails gate 3 (simplest version). RentPoster's get-or-create on first post covers it with less code.
- Separate infra/in_memory adapter module distinct from the unit of work: fails gate 4 (no ceremony). The staged unit of work already is the in-memory adapter for both repository ports, and only the later SQLCipher round needs a second one.
- Lease id generator port: fails gate 2 (Needed now). Callers and tests supply LeaseIds, and a duplicate insert is rejected.
- Generic event bus or handler registry: fails gate 4 (no ceremony). A handler list passed to the unit of work is enough for synchronous in-transaction handlers.
- Per-module units of work (one for Leasing, one for Billing): fails gate 3 (simplest version). They would not map onto the single SQLite transaction of decision D10.
- Deposit carry-over (CarryOut/CarryIn) in the renewal transaction: fails gate 1 (Asked for). Deposits arrive in Slice 3.
- Arrears and Holdovers projections, noticeDeadline and the Expirations flag: fail gate 1 (Asked for). They need allocation-aware amounts or belong to dashboard work the brief excludes.
- Properties/Units/Tenants aggregates, CSV import, SQLCipher persistence, the Tauri shell and the UI: fail gate 2 (Needed now). They belong to later rounds and the lease/rent rules here do not need them.
- Pushing to origin or opening a PR: fails gate 1 (Asked for). Pushing is now allowed but happens only when the user explicitly asks, so no phase pushes.

## Success Criteria

- Done and correct means: (1) `cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check` pass on a clean checkout. Normal deps are still only thiserror and time (default-features = false), proptest is dev-only, there is still no unsafe code, and there are no Tauri, SQLite, network or crypto deps. (2) LeaseOverlapPolicy enforces INV-L2 using the spec §6.1 effective ranges: Signed → [term.start, term.end]; Active → [term.start, max(term.end, today)], with today from the injected Clock; Ended → [term.start, actualEnd]. A renewal may overlap only its own renewedFromId lease, and only while that lease is Active. Tests prefixed `inv_l2_` cover: overlap rejected (Signed/Signed, Signed/Active, Active-in-holdover); the predecessor-only renewal overlap accepted; renewal overlap with any other lease rejected; Cancelled/Ended leases not blocking past their range. The policy runs inside the same unit-of-work transaction as the write. (3) A LeaseRepository port (by LeaseId, plus a by-unit lookup for the policy) has an in-memory adapter. Application-layer Leasing use cases exist for draft, draft renewal, sign, cancel, discard, end, activate (LeaseActivator, idempotent) and ChangeRent. Each one loads and saves through the repository inside a unit of work and returns the domain events it raised. (4) ChangeRent rejects an effectiveFrom at or before the last posted rent period. It gets that period from a read-only query port owned and implemented by Billing; Leasing never loads a LeaseLedger. (5) An in-memory unit of work commits changes to both Lease and LeaseLedger stores all at once or not at all. A forced-failure test (an injected failure after the first aggregate is staged, or in a synchronous event handler) leaves both stores exactly as they were. A double-delivery test (the same command or activation run twice) produces no duplicate state changes or charges. (6) Renewal activation runs in one unit of work. The predecessor becomes Ended with endReason Renewed, the renewal becomes Active, and LeaseRenewed (newly defined in leasing events) is emitted alongside LeaseActivated and LeaseEnded(Renewed). A named test shows that a failure partway through rolls back both leases (Slice 1 AC 'Activating a renewal ends the predecessor with Renewed in the same transaction'). (7) A Leasing-owned LeaseTermsQuery port exposes one method, leases_to_post(today), returning for each lease to bill its id, currency, dueDay and (period, rent) pairs built from billable_periods and the RentSchedule; it has a repository-backed implementation, and Billing reads lease terms only through it. (8) RentPoster posts one RentCharge per billable period up to today for Active leases, including holdover, and for Ended-but-not-fully-posted leases. It stops at actualEnd's period. The first billed period is the first period starting on or after trackingStart (the OpeningBalance date) when one exists, otherwise term.start's period. Running it twice creates exactly one charge per (lease, period). Named tests cover the Slice 1 ACs 'posting rent twice creates exactly one charge', 'lease started 2 years ago with opening balance 0 posts no past rent' and 'early termination stops posting after actualEnd's period' (at RentPoster level). An INV-B2 proptest shows that random repeated or interleaved RentPoster runs never produce more than one RentCharge per period. (9) A test shows the Slice 1 AC 'Overlapping Signed/Active leases are rejected; a renewal overlapping only its predecessor is accepted' at use-case level. (10) The superseding git decision is recorded in decisions.md at plan output; no phase pushes unless the user asks.
- Add lease overlap rule: LeaseOverlapPolicy in crates/rentbook-core/src/leasing/domain/overlap_policy.rs with all `inv_l2_` tests passing under the full cargo gate.
- Add all-or-nothing in-memory unit of work: InMemoryUnitOfWork in crates/rentbook-core/src/application/unit_of_work.rs whose forced-failure tests show both the Lease and LeaseLedger stores unchanged after a mid-command failure and after a handler failure.
- Add Billing last posted rent period query: LastPostedRentPeriodQuery trait and its ledger-backed implementation in crates/rentbook-core/src/billing/application/last_posted_rent_period.rs with passing tests.
- Add lease lifecycle and rent change use cases: Leasing use-case module crates/rentbook-core/src/leasing/application/use_cases.rs with passing use-case tests, including the Slice 1 overlap/renewal acceptance test.
- Add lease activator and renewal activation: LeaseActivator in crates/rentbook-core/src/leasing/application/lease_activator.rs with passing tests, including the named renewal rollback test.
- Add LeaseTermsQuery read port: LeaseTermsQuery trait with its repository-backed implementation in crates/rentbook-core/src/leasing/application/lease_terms_query.rs and passing tests.
- Add idempotent RentPoster with tracking start cutoff: RentPoster in crates/rentbook-core/src/billing/application/rent_poster.rs with the three named Slice 1 acceptance tests and the `inv_b2_` proptest in crates/rentbook-core/tests/rent_poster_properties.rs passing.

## Alignment Preview

Before the preview, the user decided three things: pushing to origin is now allowed, rent posting is in this round, and rent changes check a "last billed month" lookup owned by Billing. The preview showed 7 steps and the user kept all of them. Four review notes came up: the step count; two places where the definition of done didn't match the plan (both fixed: the lease terms lookup has one method, and the git decision is written when the plan is filed); and that the renewal step changes `Lease::end` (the user confirmed this). The plan was not redirected.

## Quality Gate

- Path: full. The plan review (critic) ran once. Blockers: 0 raised, so no verification call was needed.
- 3 major issues, fixed directly in the plan instead of by a separate fixing helper call:
  - The Leasing storage interface no longer returns the shared AppError. It returns its own `LeaseRepositoryError`, and a grep check makes sure leasing/ and billing/ never import `crate::application`.
  - The activator ends a predecessor as Renewed only when that lease is still Active. Otherwise the renewal activates alone. A test covers this.
  - The unit-of-work step names both storage interfaces and lists the `application/mod.rs` files. A broken file entry in phase 4 was fixed.
- Accepted debt (minor): some items appear twice in the out-of-scope list. Rent posting creates a ledger on first post, so a later opening balance can't be added; this is now listed as a risk.
- Verdict: passed after fixes.

## Cost

Helper calls: 8 against a budget of 9–11: memory brief, analysis, discovery, decomposition, preview concerns, next-round brief, review checks, critic. The fixing helper was not needed. Nothing ran over budget.

## Full analysis

**Domain shape:** business — The objective is about lease rules a landlord recognizes: overlapping occupancy of a unit, renewal ending the prior lease, rent changes that cannot be retroactive, and posting monthly rent exactly once from the tracking start. Transactions and ports are only the means.

**Objective:** Finish Slice 1's Leasing side and the plumbing that joins Leasing to Billing inside the pure `rentbook-core` crate. That means the INV-L2 overlap rule (LeaseOverlapPolicy plus effective range), a LeaseRepository port with an in-memory adapter, application-layer Leasing use cases, an all-or-nothing in-memory unit of work, the renewal-activation transaction that emits LeaseRenewed, the LeaseTermsQuery port, a Billing-owned last-posted-period query for ChangeRent, and an idempotent RentPoster with the trackingStart cutoff. Payment allocation, credit and reversal cascades stay out.

**Success definition:** Done and correct means: (1) `cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check` pass on a clean checkout. Normal deps are still only thiserror and time (default-features = false), proptest is dev-only, there is still no unsafe code, and there are no Tauri, SQLite, network or crypto deps. (2) LeaseOverlapPolicy enforces INV-L2 using the spec §6.1 effective ranges: Signed → [term.start, term.end]; Active → [term.start, max(term.end, today)], with today from the injected Clock; Ended → [term.start, actualEnd]. A renewal may overlap only its own renewedFromId lease, and only while that lease is Active. Tests prefixed `inv_l2_` cover: overlap rejected (Signed/Signed, Signed/Active, Active-in-holdover); the predecessor-only renewal overlap accepted; renewal overlap with any other lease rejected; Cancelled/Ended leases not blocking past their range. The policy runs inside the same unit-of-work transaction as the write. (3) A LeaseRepository port (by LeaseId, plus a by-unit lookup for the policy) has an in-memory adapter. Application-layer Leasing use cases exist for draft, draft renewal, sign, cancel, discard, end, activate (LeaseActivator, idempotent) and ChangeRent. Each one loads and saves through the repository inside a unit of work and returns the domain events it raised. (4) ChangeRent rejects an effectiveFrom at or before the last posted rent period. It gets that period from a read-only query port owned and implemented by Billing; Leasing never loads a LeaseLedger. (5) An in-memory unit of work commits changes to both Lease and LeaseLedger stores all at once or not at all. A forced-failure test (an injected failure after the first aggregate is staged, or in a synchronous event handler) leaves both stores exactly as they were. A double-delivery test (the same command or activation run twice) produces no duplicate state changes or charges. (6) Renewal activation runs in one unit of work. The predecessor becomes Ended with endReason Renewed, the renewal becomes Active, and LeaseRenewed (newly defined in leasing events) is emitted alongside LeaseActivated and LeaseEnded(Renewed). A named test shows that a failure partway through rolls back both leases (Slice 1 AC 'Activating a renewal ends the predecessor with Renewed in the same transaction'). (7) A Leasing-owned LeaseTermsQuery port exposes one method, leases_to_post(today), returning for each lease to bill its id, currency, dueDay and (period, rent) pairs built from billable_periods and the RentSchedule; it has a repository-backed implementation, and Billing reads lease terms only through it. (8) RentPoster posts one RentCharge per billable period up to today for Active leases, including holdover, and for Ended-but-not-fully-posted leases. It stops at actualEnd's period. The first billed period is the first period starting on or after trackingStart (the OpeningBalance date) when one exists, otherwise term.start's period. Running it twice creates exactly one charge per (lease, period). Named tests cover the Slice 1 ACs 'posting rent twice creates exactly one charge', 'lease started 2 years ago with opening balance 0 posts no past rent' and 'early termination stops posting after actualEnd's period' (at RentPoster level). An INV-B2 proptest shows that random repeated or interleaved RentPoster runs never produce more than one RentCharge per period. (9) A test shows the Slice 1 AC 'Overlapping Signed/Active leases are rejected; a renewal overlapping only its predecessor is accepted' at use-case level. (10) The superseding git decision is recorded in decisions.md at plan output; no phase pushes unless the user asks.

| Term | Meaning |
|---|---|
| Effective range | The dates a Signed, Active (including holdover up to today) or Ended lease occupies its unit, used by INV-L2 to detect overlap. |
| LeaseOverlapPolicy | The Leasing domain service that rejects any lease whose effective range overlaps another Signed or Active lease on the same unit, except a renewal overlapping its own Active predecessor. |
| Renewal activation | The single transaction in which the predecessor lease ends with endReason Renewed, the renewal becomes Active, and LeaseRenewed is emitted. |
| Unit of work | The all-or-nothing transaction boundary around one command, covering Lease and LeaseLedger changes and the synchronous event handlers. It commits everything or nothing. |
| LeaseTermsQuery | The read-only port owned by Leasing through which Billing gets rent for a period, the dueDay, billable periods and the leases to post, without loading the Lease aggregate. |
| RentPoster | The Billing domain service that idempotently posts one RentCharge per billable period up to today (or up to actualEnd) for each Active or not-fully-posted Ended lease. |
| Tracking start | The OpeningBalance date. The first period RentPoster bills is the first period starting on or after it, and leases created fresh bill from term.start. |
| Last posted period | The latest period with a RentCharge on a lease's ledger, exposed by a Billing-owned query port so that ChangeRent can reject retroactive effectiveFrom periods. |
| Application plumbing | The cross-module unit of work that holds the Lease and LeaseLedger stores and commits them together. |

**Assumptions**
- Horizon 01's code is the starting point as built: Lease has draft/draft_renewal/sign/cancel/activate/end(actual_end, is_renewal)/billable_periods/change_rent, LeaseLedger has post_opening_balance/post_rent_charge returning PostOutcome, and the INV-L1/L3/L4/L5/L6 and B1/B2/B3/B5/B10 tests already exist. INV-L2 is the only Leasing invariant without coverage.
- The application layer (use cases, unit of work, in-memory adapters) lives inside `crates/rentbook-core` as `leasing/application`, `billing/application` and an `infra/in_memory` module (or similar). Spec §5 allows this because the in-memory adapters touch no SQLite or filesystem. A later SQLCipher round replaces only the adapters.
- The unit of work is one transaction spanning both modules, matching one SQLite transaction (D10). It stages copies of the aggregates and swaps them in on commit, so it needs no Rc<RefCell> sprawl and no rollback of individual mutations. Synchronous event handlers run before commit, and if one fails the whole command rolls back.
- Lease enumeration for RentPoster is a Leasing-owned read method on LeaseTermsQuery (for example 'leases to post as of today': Active plus Ended leases with their actualEnd). This resolves the 'RentPoster has no enumeration' blocker without Billing loading Lease.
- The ChangeRent query is a Billing-owned port, for example `LastPostedRentPeriodQuery::last_posted_period(leaseId) -> Option<RentPeriod>`, implemented over the in-memory ledger store. A new effectiveFrom must be later than that period, and any period is allowed when nothing has been posted yet.
- Activating a renewal ends the predecessor with actualEnd = the day before the renewal's term.start, and endReason Renewed. The renewal itself is activated by LeaseActivator once today ≥ its term.start.
- trackingStart is the date of the ledger's OpeningBalance entry, which RentPoster reads from its own LeaseLedger. If trackingStart falls before term.start, the first billed period is term.start's period, never earlier. With no OpeningBalance, billing starts at term.start.
- Activation and posting run as separate units of work in the app-open pass (LeaseActivator first, then RentPoster), and each one is idempotent. Deposit carry-over in the renewal transaction is left out because deposits arrive in Slice 3.
- All test fixtures use invented data only. Leases never auto-expire (ADR 0002).
- Pushing to origin is now allowed by the user's new decision. Guard g11 in stage0-guards.json is out of date and must be treated as superseded once the new decisions.md line is written.
- confirmed: pushing to origin is allowed, but no step pushes unless the user asks
- confirmed: rent posting is in this round (7 steps kept)
- confirmed: ChangeRent checks a Billing-owned "last billed month" lookup
- confirmed: the six closing assumptions in the preview (ledger created on first post; renewal ends the old lease the day before; only renewal activation ends a lease as Renewed; clone-and-swap unit of work; tracking start before lease start falls back to term.start; positive opening balance stays open)

**Risks**
- The new Billing-owned last-posted-period port and Leasing's LeaseTermsQuery make Leasing and Billing each depend on a port the other owns. If the port traits live in each module's domain or application layer and both modules import each other, Rust module cycles or a muddled dependency direction can follow. The ports need a careful home (provider-owned trait, consumer depends only on the trait).
- The unit of work may work in memory but fail to map onto a single SQLCipher transaction later, for example with per-module UoWs or commit callbacks that cannot share one connection. That would force a rewrite in the security round.
- The forced-failure test could pass trivially if the failure is injected after commit, or if both stores share state that is mutated in place. The test must inject failure between staging and commit, and also inside an event handler.
- INV-L2 wording is ambiguous. It defines an Ended effective range, but the rule speaks of leases 'in {Signed, Active}'. Wrongly including or excluding Ended or Cancelled leases would either block legitimate re-letting or allow double-booking. Cancelled leases must release their range.
- Active effective range depends on 'today'. If the policy reads time other than through the injected Clock, holdover-overlap tests become flaky or violate g7/g9.
- The renewal predecessor-overlap exception applies only while the predecessor is Active. Checking it at sign time, but not again at activation or for a Signed predecessor, could let invalid states through.
- Horizon 01's Lease.end(actual_end, is_renewal) and raw billable_periods may not match the trackingStart cutoff or the Ended-but-not-fully-posted rule. That may need a domain signature change and fixes to existing tests.
- An open blocker remains: a positive OpeningBalance has no period, yet the spec makes it an allocatable charge for the period before trackingStart. RentPoster must not try to 'fill' that period. This round leaves it unresolved and must keep it recorded as a blocker.
- Scope creep: the user marked rent posting as in scope, which brings the round to the brief's 3–5 phase ceiling. Pulling in allocation or credit auto-apply 'because RentPoster posts charges' would overrun the round.
- Pushing is now allowed, but the stale guard g11 still says 'never push'. Plan or gate checks could flag a false violation, or a phase could push without being asked.
- RentPoster creates a lease's ledger on first post, so an OpeningBalance must be recorded before the first posting run for that lease (OpeningBalanceNotFirst); the later opening-balance workflow must run before activation/posting.
