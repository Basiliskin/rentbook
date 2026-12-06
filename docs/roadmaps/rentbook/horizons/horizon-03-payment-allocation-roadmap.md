# Horizon 03 — Payment allocation (Rentbook, Slice 1 round 3)

## Executive summary

**🎯 What are we trying to achieve?** When a tenant pays, the ledger should know exactly which rent charges that money paid off — oldest first — and keep any extra as credit. That credit is used up automatically when the next rent charge posts. Correcting a mistake by reversing a payment or a charge cleanly undoes what it paid and re-uses any spare credit, without ever editing past entries. A randomised test proves the money always adds up.

**🧠 Why does this change need to happen?** Today the per-lease ledger (`LeaseLedger`) only knows the total balance. It cannot say which month is still unpaid, cannot carry an overpayment forward as credit, and a reversed payment would leave no trace of what it had paid. The spec's money rules INV-B3 (amount owed per charge = charge − what was allocated to it) and INV-B4 (every payment = what it paid off + its leftover credit) cannot be checked until allocations exist.

**At a glance**
- Phases: 4
- Complexity: Medium (one bounded context, two medium phases; the gate fixed 1 major issue directly)
- Main risk: reversing a payment whose leftover was later auto-applied must find *every* allocation it made, or INV-B4 silently breaks
- Quality target: INV-B3/INV-B4 and both Slice 1 acceptance criteria proven by named tests and a property test; cargo build/test/clippy/fmt green
- Testing focus: oldest-first ordering edges, all-or-nothing failure, AlreadyPosted no-op, reversal cascade incl. auto-applied allocations, invariants after every random step

## Implementation plan

### Order of work
```
Phase 1 — Add Allocation records and oldest-first payment allocation
        ↓  (auto-apply reuses the allocation records and oldest-first settle function)
Phase 2 — Apply Credit automatically when a new Charge posts
        ↓  (reversal must release allocations made by auto-apply too)
Phase 3 — Add Release records for reversals with immediate re-apply
        ↓  (the property test exercises payments, auto-apply and reversals together)
Phase 4 — Test INV-B4 with a random-operation property test
```

```mermaid
graph TD
  P0["Add Allocation records and oldest-first payment allocation (allocation-records-and-oldest-first-payment)"]
  P1["Apply Credit automatically when a new Charge posts (credit-auto-apply-on-new-charge)"]
  P2["Add Release records for reversals with immediate re-apply (reversal-releases-allocations)"]
  P3["Test INV-B4 with a random-operation property test (inv-b4-property-test)"]
  P0 --> P1
  P0 --> P2
  P1 --> P2
  P1 --> P3
  P2 --> P3
```

### Phase 1 — Add Allocation records and oldest-first payment allocation

Technical ID: `allocation-records-and-oldest-first-payment` · Billing · domain · medium

**Goal** — The LeaseLedger (the per-lease, append-only Billing aggregate) keeps a separate append-only list of Allocation records. Recording a Payment, or adding a negative Adjustment, pays open Charges oldest-first and keeps any leftover as Credit. Outstanding per Charge and Credit per credit-side entry are worked out from the records each time they are read.

**Why** — Every later behaviour (auto-apply, reversal cascade, the INV-B4 property test) depends on one record type and one oldest-first algorithm. Today the ledger has no allocation concept at all, so this phase lays that foundation and proves it on the simplest path, which is recording a payment. The algorithm goes in a new sibling module so lease_ledger.rs (677 lines, about two thirds of them tests) stays the orchestrator and does not pass 1,200 lines.

**Changes**
- Create billing/domain/allocation.rs. Define an immutable Allocation record { credit_entry: LedgerEntryId, charge_entry: LedgerEntryId, amount: Money (always > 0) } deriving Debug, Clone, PartialEq, Eq, the same traits as LeaseLedger. Leave a record kind or enum slot so the next-but-one phase can add a Release record (an append-only cancellation of all or part of an earlier Allocation) without reshaping the list.
- In allocation.rs add pure functions that take the entries and records slices: classify an entry as a Charge (RentCharge, positive Adjustment, positive OpeningBalance) or a credit-side entry (Payment, negative Adjustment, negative OpeningBalance). Zero OpeningBalance and Reversal entries are neither, and a reversed entry is inactive. Derive the sort period: RentCharge uses its stored period, Adjustment uses RentPeriod::of(date), and OpeningBalance uses RentPeriod::of(date.previous_day()), i.e. the month containing trackingStart − 1 day. Every derivation is fallible, so no unwrap or expect in production code.
- In allocation.rs add a pure settle function that returns the new Allocation records needed so that no open Charge and Credit exist together. It pairs the oldest credit-side entry with Credit (ordered by LedgerEntryId) with the oldest open Charge (ordered by RentPeriod, then LedgerEntryId; do not assume the OpeningBalance is the earliest). It computes everything before anything is mutated and uses only checked i64 Money arithmetic. Money has no Ord, so compare via .minor() or add one small checked helper.
- Add BillingError::Period(#[from] RentPeriodError) to errors.rs if period derivation needs it. Do not change AppError.
- In LeaseLedger add a private allocations: Vec<Allocation> field. Call settle in record_payment and add_adjustment (negative amount) after the entry is built, and push the entry and its records together so that a failed operation leaves neither. Keep every public signature unchanged and keep balance = Σ entries exactly as it is.
- Add public derived read methods to LeaseLedger: allocations() -> &[Allocation], outstanding(charge_id) -> Result<Money> (Charge amount minus live allocations, INV-B3), unallocated(credit_id) -> Result<Money>, and credit() -> Money (total Credit). Re-export Allocation from billing/domain/mod.rs.
- Add inline tests in allocation.rs and lease_ledger.rs named inv_b3_… / inv_b4_… for: exact payment, partial payment, overpayment leaving Credit, a payment spanning two Charges, a same-period tie-break by entry id, a negative Adjustment allocating like a payment, a positive OpeningBalance being paid before later rent, a negative OpeningBalance showing as Credit, and the OpeningBalance-period rule with a mid-month trackingStart example (trackingStart 2025-03-15 gives OpeningBalance period 2025-03).
- In GLOSSARY.md add Allocation, Release, Charge, Credit-side entry and Credit, and clarify Outstanding per Charge next to the existing per-lease Outstanding.

**Files / areas**
- `crates/rentbook-core/src/billing/domain/allocation.rs`
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`
- `crates/rentbook-core/src/billing/domain/mod.rs`
- `crates/rentbook-core/src/billing/domain/errors.rs`
- `GLOSSARY.md`

**How to verify**
- **Oldest-first pairing uses the agreed ordering, including OpeningBalance and ties** — A test posts two RentCharges out of period order (for example 2026-04 first, then 2026-03), records one payment that covers one of them, and asserts that the 2026-03 charge got the Allocation.
- **INV-B3 and INV-B4 hold through the derived read methods** — LeaseLedger exposes allocations() -> &[Allocation], outstanding(LedgerEntryId) -> Result<Money, BillingError>, unallocated(LedgerEntryId) -> Result<Money, BillingError> and credit() -> Money, and the struct has no cached outstanding or credit field (read the struct definition in lease_ledger.rs).
- **A failed payment or adjustment leaves no entry and no records** — A test with open Charges records a payment in a foreign currency (or dated before the OpeningBalance) and asserts that ledger.allocations().len(), ledger.entries().len() and ledger.balance() are all unchanged.
- **allocation.rs stays pure domain and public signatures do not change** — Run `grep -n '^use ' crates/rentbook-core/src/billing/domain/allocation.rs`. It shows only std, time, crate::shared::… and super::… imports; nothing from crate::application, crate::leasing or billing::application.

**Done when** — billing/domain/allocation.rs exists, LeaseLedger::record_payment and negative add_adjustment allocate oldest-first through it, and the new inv_b3_/inv_b4_ inline tests plus all existing lease_ledger tests pass under cargo test, clippy -D warnings and fmt --check. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g4: allocation.rs imports only crate::shared and sibling billing/domain modules; no new port and no other module's aggregate.
- g7: allocation runs synchronously inside the aggregate method; no events and no clock reads.
- g8: no unsafe code; #![forbid(unsafe_code)] stays.
- g5: all Money math is checked i64 minor units, and overflow surfaces as BillingError::Money.

<details><summary>Reference — full rubric</summary>

#### oldest-first-ordering-and-period-rule (minScore 8)
settle pairs the oldest credit-side entry that still has Credit (by LedgerEntryId) with the oldest open Charge (by RentPeriod, then LedgerEntryId). An OpeningBalance sorts by RentPeriod::of(date − 1 day) and an Adjustment by RentPeriod::of(date). 10 = every ordering rule has its own named test, including a case where insertion order and period order differ; 8 = the main cases are tested but one edge has no test of its own; below 7 = the ordering follows insertion order or ignores the OpeningBalance period rule.

Pass criteria:
- A test posts two RentCharges out of period order (for example 2026-04 first, then 2026-03), records one payment that covers one of them, and asserts that the 2026-03 charge got the Allocation.
- A test with two Charges in the same RentPeriod (a RentCharge and a positive Adjustment dated in that month) asserts that the one with the lower LedgerEntryId is paid first.
- A test with trackingStart 2025-03-15 asserts that the positive OpeningBalance's sort period is 2025-03 and that it is paid before a 2025-04 RentCharge.
- A test with a negative OpeningBalance asserts that ledger.credit() equals its absolute amount and that no Allocation exists before any Charge is posted.
- The period derivation uses date.previous_day() (or an equivalent checked call) and turns a None or Err into a BillingError. Run `grep -n 'unwrap()\|expect(' crates/rentbook-core/src/billing/domain/allocation.rs` and check that every match is inside #[cfg(test)].

Failure examples:
- The OpeningBalance is sorted by RentPeriod::of(date) instead of date − 1 day. With a trackingStart of 2025-04-01 this gives 2025-04, the same period as the April rent charge, and the test still passes only because the OpeningBalance happens to have the lower entry id.
- Charges are walked in entries() order, so a 2026-04 charge posted before a 2026-03 charge is paid first.
- A same-period tie is broken by amount or date instead of LedgerEntryId.

#### inv-b3-b4-on-read (minScore 8)
Spec §6.2 INV-B3: outstanding per charge = charge − allocations to it. INV-B4: for every credit-side entry, Σ(allocations) + unallocated = amount; unallocated ≥ 0; no charge is allocated beyond its amount. The values are computed from entries and records on every read and never stored. 10 = every inline test asserts both identities on every affected entry, not just the headline number; 8 = the identities are asserted for the main scenarios.

Pass criteria:
- LeaseLedger exposes allocations() -> &[Allocation], outstanding(LedgerEntryId) -> Result<Money, BillingError>, unallocated(LedgerEntryId) -> Result<Money, BillingError> and credit() -> Money, and the struct has no cached outstanding or credit field (read the struct definition in lease_ledger.rs).
- Inline tests whose names start with inv_b3_ or inv_b4_ cover: exact payment, partial payment, overpayment leaving Credit, one payment spanning two Charges, a negative Adjustment allocating like a payment, and a negative OpeningBalance showing as Credit.
- In the overpayment and spanning tests, the test asserts `charge amount − Σ allocations to it == outstanding(charge)` and `|payment| == Σ allocations from it + unallocated(payment)`, both by summing allocations() and not only by calling the getters.
- No Allocation has amount ≤ 0, and the sum of allocations to any Charge never exceeds that Charge's amount. At least one test asserts this directly.
- outstanding() and unallocated() on an id that is unknown or of the wrong side return Err (or a documented value), and a test covers that call.

Failure examples:
- unallocated() is computed as |amount| − Σ allocations, but a test only checks credit(), so a payment that over-allocates (negative unallocated) is never caught.
- outstanding() on a Payment id silently returns zero instead of an error, and nothing tests it.
- A test checks outstanding() after an overpayment but never checks the leftover Credit, so INV-B4 is untested on that path.

#### all-or-nothing-checked-money (minScore 7)
record_payment and negative add_adjustment compute the new entry and all its Allocation records before mutating anything, using only checked i64 Money arithmetic. Any error (currency mismatch, overflow, date before the OpeningBalance) leaves entries, allocations and balance unchanged. 10 = a test triggers a failure after Charges and Credit exist and asserts all three are unchanged; 8 = this is ensured by construction but tested only for entries and balance.

Pass criteria:
- A test with open Charges records a payment in a foreign currency (or dated before the OpeningBalance) and asserts that ledger.allocations().len(), ledger.entries().len() and ledger.balance() are all unchanged.
- allocation.rs uses only Money::checked_add / checked_sub / checked_neg (or a checked helper) for Money math. Run `grep -nE '\.minor\(\) *[-+]|[-+] *[a-z_]+\.minor\(\)' crates/rentbook-core/src/billing/domain/allocation.rs` and check that no raw i64 arithmetic on .minor() appears outside comparisons.
- Overflow surfaces through the existing BillingError::Money variant (errors.rs `Money(#[from] MoneyError)`), and BillingError::Period is added only if period derivation needs it.

Failure examples:
- The entry is pushed by append() first and settle runs afterwards. If settle errors, the Payment stays in entries() with no allocations, which breaks INV-B4.
- Allocation amounts are computed as min(a.minor(), b.minor()) and then built with an unchecked constructor, skipping the currency check.

#### domain-layer-purity-and-compat (minScore 8)
The new module is part of the Billing domain layer. It imports only crate::shared and sibling billing::domain modules, reads no clock, emits no events, and leaves every existing LeaseLedger public signature and balance = Σ entries unchanged. 10 = all of that plus Allocation re-exported and GLOSSARY.md terms added; 8 = pure and compatible, with a minor gap in re-exports or the glossary.

Pass criteria:
- Run `grep -n '^use ' crates/rentbook-core/src/billing/domain/allocation.rs`. It shows only std, time, crate::shared::… and super::… imports; nothing from crate::application, crate::leasing or billing::application.
- The signatures of `pub fn record_payment`, `pub fn add_adjustment`, `pub fn post_rent_charge` and `pub fn balance(&self) -> Money` in lease_ledger.rs are byte-for-byte unchanged (check with git diff), and every #[test] that already existed in lease_ledger.rs still passes under `cargo test -p rentbook-core`.
- crates/rentbook-core/src/billing/domain/mod.rs contains `mod allocation;` and re-exports `Allocation` with `pub use`.
- GLOSSARY.md contains bold term headings for Allocation, Release, Charge, Credit-side entry and Credit, and its Outstanding entry distinguishes per-Charge outstanding from per-lease Outstanding.

Failure examples:
- allocation.rs imports crate::application::AppError so it can return a richer error.
- balance() is changed to be derived from allocations, so it no longer equals the sum of entries when a Reversal is present.
- Allocation is pub(crate) only, so tests/lease_ledger_properties.rs cannot read allocations() in the later property-test phase.

Healer hint: The likeliest failure is ordering. If the OpeningBalance-period or same-period tie-break test fails, sort Charges by the (derived RentPeriod, LedgerEntryId) tuple built from RentPeriod::of(date.previous_day()) for OpeningBalance, instead of by entries() position.
</details>

### Phase 2 — Apply Credit automatically when a new Charge posts

Technical ID: `credit-auto-apply-on-new-charge` · Billing · cross-cutting · small

**Goal** — When RentPoster posts a new RentCharge, or a positive Adjustment is added while Credit exists, the LeaseLedger applies that Credit to the oldest open Charge inside the same call. Re-running RentPoster for an already-charged period (AlreadyPosted) creates no Allocation records. The Slice 1 acceptance criterion 'Overpayment leaves a credit that auto-applies to the next posted charge' has a named, passing test.

**Why** — This is one small slice across layers: a few lines in the aggregate plus one application-level acceptance test, well under 250 changed lines in 2 files, and no other phase consumes it. That is why it is one cross-cutting phase rather than a domain phase and an application phase. Auto-apply sits inside the aggregate, so RentPoster needs no production change, only the acceptance test that drives it through the in-memory unit of work.

**Changes**
- In LeaseLedger::post_rent_charge, call the settle function from allocation.rs only in the PostOutcome::Posted branch. Compute the new charge entry and its Allocation records before pushing either, so the call is all-or-nothing. Leave the AlreadyPosted branch untouched so it creates no records.
- In LeaseLedger::add_adjustment, also call settle for a positive Adjustment (a Charge), so existing Credit pays it.
- Add inline lease_ledger tests: inv_b4_credit_auto_applies_to_next_posted_rent_charge, inv_b4_already_posted_rerun_creates_no_allocation, inv_b4_positive_adjustment_consumes_existing_credit, and a partial case where Credit is smaller than the new Charge and the Charge stays open with the right outstanding.
- In rent_poster.rs tests, add overpayment_leaves_a_credit_that_auto_applies_to_the_next_posted_charge using the existing Setup/post_in helpers. Record an overpayment with uow.run + ledger.record_payment, run post_due_rent for the next month, then assert that the new charge's outstanding is reduced by the Credit and credit() fell by the same amount. Do not change RentPoster production code.

**Files / areas**
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`
- `crates/rentbook-core/src/billing/application/rent_poster.rs`

**How to verify**
- **Slice 1 AC: Overpayment leaves a credit that auto-applies to the next posted charge** — rent_poster.rs tests contain `fn overpayment_leaves_a_credit_that_auto_applies_to_the_next_posted_charge`, and it passes under `cargo test -p rentbook-core overpayment_leaves_a_credit`.
- **An AlreadyPosted re-run creates no records** — An inline test inv_b4_already_posted_rerun_creates_no_allocation creates Credit, posts a period twice and asserts that ledger.allocations().len() and ledger.entries().len() are unchanged after the second call, and that it returned Ok(PostOutcome::AlreadyPosted).
- **A positive Adjustment consumes Credit, and partial Credit leaves the Charge open** — An inline test inv_b4_positive_adjustment_consumes_existing_credit asserts that a positive Adjustment posted after an overpayment has outstanding reduced by the Credit, and that credit() fell by the same amount.

**Done when** — The rent_poster test overpayment_leaves_a_credit_that_auto_applies_to_the_next_posted_charge passes, together with every existing rent_poster and lease_ledger test. Every check under *How to verify* passes its bar.

**Depends on** — Add Allocation records and oldest-first payment allocation

**Guards**
- g4: the application test reaches the ledger only through the existing LeaseLedgerRepository in InMemoryUnitOfWork; no new port.
- g7: auto-apply runs synchronously inside post_rent_charge within the unit-of-work transaction; no events.
- g8: no unsafe code.

<details><summary>Reference — full rubric</summary>

#### slice1-overpayment-auto-applies (minScore 8)
Verbatim Slice 1 acceptance criterion: 'Overpayment leaves a credit that auto-applies to the next posted charge'. It is proven through the application layer: RentPoster's post_due_rent run inside InMemoryUnitOfWork. 10 = the test asserts outstanding, credit() and the new Allocation record's credit_entry/charge_entry/amount; 8 = it asserts outstanding and credit only.

Pass criteria:
- rent_poster.rs tests contain `fn overpayment_leaves_a_credit_that_auto_applies_to_the_next_posted_charge`, and it passes under `cargo test -p rentbook-core overpayment_leaves_a_credit`.
- The test records the overpayment inside uow.run via ledger.record_payment, then posts the next month through the existing `post_in`/`post` helpers (which call post_due_rent), and reads the result through `uow.ledger(lease_id())`.
- It asserts that the new RentCharge's outstanding = rent − credit-before, and that credit() after = credit-before − the amount applied (zero when Credit < rent).
- `git diff` shows no change to the body of `pub fn post_due_rent` in rent_poster.rs (the call `ledger.post_rent_charge(period, due, rent)?` is unchanged).

Failure examples:
- The test calls LeaseLedger::post_rent_charge directly instead of post_due_rent, so it never proves the RentPoster path.
- Credit is applied by a new loop in post_due_rent, which puts allocation logic in the application layer instead of the aggregate.
- The overpayment is posted for a month RentPoster has already charged, so the 'next' charge is actually AlreadyPosted and the test checks a stale charge.

#### already-posted-is-a-no-op (minScore 8)
post_rent_charge's AlreadyPosted branch (`return Ok(PostOutcome::AlreadyPosted);`) stays a pure no-op. It appends no entry and no Allocation, even when Credit exists. 10 = tested both at the aggregate level and through a second RentPoster run; 8 = an aggregate-level test only.

Pass criteria:
- An inline test inv_b4_already_posted_rerun_creates_no_allocation creates Credit, posts a period twice and asserts that ledger.allocations().len() and ledger.entries().len() are unchanged after the second call, and that it returned Ok(PostOutcome::AlreadyPosted).
- settle is called only on the PostOutcome::Posted path. Reading post_rent_charge shows the AlreadyPosted early return comes before any settle call.
- The existing rent_poster test posting_rent_twice_creates_exactly_one_charge still passes.

Failure examples:
- settle runs at the end of post_rent_charge for both outcomes. When Credit exists and an older charge is open, the re-run creates fresh Allocations as a side effect of an idempotent call.
- The re-run test sets up no Credit beforehand, so it passes trivially even though settle runs on AlreadyPosted.

#### positive-adjustment-and-partial-credit (minScore 7)
A positive Adjustment is a Charge and triggers auto-apply. When Credit is smaller than the new Charge, the Charge stays open with outstanding = amount − Credit and credit() becomes zero. 10 = both cases plus all-or-nothing on a failed post; 8 = both cases tested.

Pass criteria:
- An inline test inv_b4_positive_adjustment_consumes_existing_credit asserts that a positive Adjustment posted after an overpayment has outstanding reduced by the Credit, and that credit() fell by the same amount.
- A partial-credit test (Credit < new RentCharge) asserts outstanding(charge) == charge − credit_before and credit() == 0.
- A test posts a RentCharge whose amount would overflow the balance (or uses a foreign currency) while Credit exists, and asserts that allocations() and entries() are unchanged.

Failure examples:
- Auto-apply is wired only into post_rent_charge, so a positive Adjustment leaves an open Charge alongside Credit.
- Credit is applied to the newly posted charge rather than to the oldest open Charge, so an older partially paid RentCharge stays open while the new one is paid.

Healer hint: If the RentPoster acceptance test fails, check that settle runs inside post_rent_charge only after the Posted entry is built and before the push. Do not add any loop to post_due_rent.
</details>

### Phase 3 — Add Release records for reversals with immediate re-apply

Technical ID: `reversal-releases-allocations` · Billing · domain · medium

**Goal** — Reversing a credit-side entry (Payment, negative Adjustment, negative OpeningBalance) appends Release records for every live Allocation from it, including ones made later by Credit auto-apply. Reversing an allocated Charge (RentCharge, positive Adjustment, positive OpeningBalance) releases its Allocations back to Credit. After either, spare Credit is re-applied oldest-first straight away. The reversed original stays unchanged, and the Reversal entry plus the records form a full audit trail.

**Why** — Today reverse() only appends a mirroring entry, so with allocations in place a reversed payment would still look like it paid charges, and INV-B4 (credit-side amount = Σ live allocations + Credit) would break. This phase also covers the Slice 1 acceptance criterion 'Correction via reversal leaves full audit trail; original entry untouched'.

**Changes**
- In allocation.rs add the Release record (it references the specific Allocation it cancels by that Allocation's position in the records list, with a positive Money amount), and make 'live allocation' = allocated amount minus released amount per (credit entry, charge entry) pair. Update outstanding/unallocated/credit derivation to use live amounts.
- In allocation.rs add a pure release function: given a reversed entry id, return Release records for all its live Allocations, ordered deterministically by the record's position in the list.
- In LeaseLedger::reverse, after building the Reversal entry, compute the Releases and then settle (re-apply spare Credit oldest-first, oldest credit-side entry first) on the resulting state. Commit the entry and all records together, or nothing on error. A reversed entry is inactive: it is never paid and never pays.
- Add inline tests named inv_b4_…: reversing a fully allocated payment reopens its charges; reversing a payment whose leftover was auto-applied later releases that auto-applied allocation too; reversing an allocated RentCharge returns Credit that is re-applied to the next open charge; reversing positive and negative OpeningBalance and positive and negative Adjustment; and correction_via_reversal_leaves_full_audit_trail_original_untouched (the original entry is equal before and after, and the Allocation + Release records are all present). Keep inv_b1_/inv_b2_/inv_b3_ reversal tests passing, and do not expect a reversed RentCharge period to be re-postable (AlreadyPosted still applies).

**Files / areas**
- `crates/rentbook-core/src/billing/domain/allocation.rs`
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`

**How to verify**
- **Slice 1 AC: Correction via reversal leaves full audit trail; original entry untouched** — An inline test `correction_via_reversal_leaves_full_audit_trail_original_untouched` passes under `cargo test -p rentbook-core correction_via_reversal`.
- **Release covers every live Allocation, including ones made later by auto-apply** — A test records an overpayment, posts a later RentCharge (auto-apply), reverses the payment, and asserts that both the original and the auto-applied Allocation from that payment are released (live amount 0) and that both charges have outstanding == full amount.
- **reverse() is all-or-nothing and existing reversal rules still hold** — The existing tests inv_b1_reversing_same_entry_twice_rejected, inv_b1_reversing_a_reversal_rejected, inv_b2_reversed_charge_still_blocks_repost and inv_b3_reversal_brings_balance_back pass unchanged.
- **Release logic stays pure and synchronous in billing/domain** — Run `grep -n '^use ' crates/rentbook-core/src/billing/domain/allocation.rs`. It shows no crate::application, crate::leasing or billing::application imports.

**Done when** — LeaseLedger::reverse appends Release records and re-applies spare Credit, proven by the new inv_b4_ reversal inline tests (including correction_via_reversal_leaves_full_audit_trail_original_untouched), with all existing tests still passing. Every check under *How to verify* passes its bar.

**Depends on** — Add Allocation records and oldest-first payment allocation, Apply Credit automatically when a new Charge posts

**Guards**
- g4: Release logic stays in billing/domain and imports only crate::shared.
- g7: release and re-apply run synchronously inside reverse(); no events or outbox.
- g8: no unsafe code.
- g5: released and re-applied amounts use checked i64 Money only.

<details><summary>Reference — full rubric</summary>

#### slice1-audit-trail-original-untouched (minScore 8)
Verbatim Slice 1 acceptance criterion: 'Correction via reversal leaves full audit trail; original entry untouched'. After reverse(), the original LedgerEntry and every earlier Allocation record are equal to their pre-reversal values. The Reversal entry and the new Release records are appended, never edited or removed. 10 = the test snapshots entries() and allocations() as prefixes and compares them; 8 = it compares the original entry and counts records.

Pass criteria:
- An inline test `correction_via_reversal_leaves_full_audit_trail_original_untouched` passes under `cargo test -p rentbook-core correction_via_reversal`.
- The test clones entries() and the records list before reverse(), then asserts that the post-reversal slices start with those exact clones (prefix equality, not just length).
- The test asserts that each new Release record points at the position of an earlier Allocation (the user-confirmed design) and that its amount is > 0 and ≤ that Allocation's live amount.
- The new Reversal entry has reverses_entry_id() == Some(original_id), as reverse() already sets via `reverses_entry_id: Some(target_id)`.

Failure examples:
- reverse() removes or shrinks the Allocation records in place instead of appending Releases. Balances look right, but the audit trail is gone.
- Release records reference only the (credit, charge) pair, not the Allocation position, so two Allocations between the same pair cannot be told apart.
- The test compares only entries(), so an in-place edit of the records list goes unnoticed.

#### cascade-covers-auto-applied-allocations (minScore 8)
Reversing a credit-side entry releases all of its live Allocations, including those created by Credit auto-apply on a later post_rent_charge. Reversing a Charge releases its Allocations back to Credit. 10 = each of the six entry kinds/signs (Payment, ±Adjustment, ±OpeningBalance, RentCharge) has a reversal test asserting INV-B3 and INV-B4 afterwards; 8 = Payment and RentCharge cases plus the auto-apply case.

Pass criteria:
- A test records an overpayment, posts a later RentCharge (auto-apply), reverses the payment, and asserts that both the original and the auto-applied Allocation from that payment are released (live amount 0) and that both charges have outstanding == full amount.
- A test reverses a fully allocated RentCharge and asserts that the freed amount is re-applied to the next open Charge in the same reverse() call (credit() == 0 when another open charge exists).
- Tests reverse a positive and a negative OpeningBalance and a positive and a negative Adjustment, and after each one assert `Σ live allocations from c + unallocated(c) == |amount c|` for every active credit-side entry c.
- The reversed entry is inactive afterwards: outstanding() / unallocated() on it returns Err or zero, and it never appears again as credit_entry or charge_entry in any record appended later.

Failure examples:
- Release looks only at Allocations whose credit_entry was created in the same call as the payment, so the auto-applied Allocation made at the next rent post is missed and that charge stays paid by a reversed payment.
- After a RentCharge is reversed, the freed Credit is left unallocated while an older charge is still open, so open Charge and Credit coexist.
- The reversed Payment is still treated as credit-side during the re-apply settle, so it immediately re-pays the charges it just released.

#### reverse-is-atomic-and-existing-rules-hold (minScore 7)
reverse() computes the Reversal entry, the Releases and the re-apply Allocations before mutating anything. The existing rules stay as they are: UnknownEntry, CannotReverseReversal, AlreadyReversed, and a reversed RentCharge period still answering AlreadyPosted. 10 = a forced-failure test proves no partial state; 8 = atomic by construction and all existing tests pass.

Pass criteria:
- The existing tests inv_b1_reversing_same_entry_twice_rejected, inv_b1_reversing_a_reversal_rejected, inv_b2_reversed_charge_still_blocks_repost and inv_b3_reversal_brings_balance_back pass unchanged.
- A test reverses an entry with a date before the OpeningBalance (DatedBeforeOpeningBalance) while the entry has allocations, and asserts that entries(), allocations() and balance() are unchanged.
- In reverse(), no push to the records list happens before the fallible append of the Reversal entry has succeeded, or both are staged and committed together (read the method body).

Failure examples:
- Release records are pushed first and then append() fails on the date check, which leaves Releases for an entry that was never reversed.
- A new test expects a reversed RentCharge's period to be re-postable, which contradicts inv_b2_reversed_charge_still_blocks_repost.

#### release-stays-in-domain (minScore 7)
Release and re-apply live in allocation.rs as pure functions over the entries and records slices. They run synchronously inside LeaseLedger::reverse, with no events, no clock and no imports outside crate::shared and the billing domain. 10 = release() is a pure function with its own unit test independent of LeaseLedger; 8 = pure and correctly placed.

Pass criteria:
- Run `grep -n '^use ' crates/rentbook-core/src/billing/domain/allocation.rs`. It shows no crate::application, crate::leasing or billing::application imports.
- allocation.rs has a free function (for example `release`) that takes slices and an entry id and returns Release records ordered by Allocation position, with at least one unit test calling it directly.
- The signature of `pub fn reverse` in lease_ledger.rs is unchanged (check with git diff).

Failure examples:
- The release cascade is written inline in LeaseLedger::reverse, mutating self.allocations inside a loop, so it can't be tested on its own and can fail halfway through.
- release() returns records in HashMap order, so the record order differs between runs.

Healer hint: The likeliest miss is the auto-applied Allocation made at a later rent post. Select releasable Allocations by credit_entry == reversed id (or charge_entry == reversed id) across the whole records list, subtract the Releases already made, and run settle with the reversed entry already marked inactive.
</details>

### Phase 4 — Test INV-B4 with a random-operation property test

Technical ID: `inv-b4-property-test` · Billing · domain · small

**Goal** — A proptest (a randomised test that generates many operation sequences and shrinks failures to a minimal case) runs a random opening balance, rent charges, payments, positive and negative adjustments and reversals. After every step it checks: balance = Σ entries; INV-B4 for every active credit-side entry (amount = Σ live allocations + unallocated, unallocated ≥ 0); no Charge allocated beyond its amount; balance = Σ outstanding − Σ Credit; and no open Charge exists alongside Credit.

**Why** — Hand-written examples cannot cover every order of payments, auto-apply and reversal cascades. The existing ledger proptest already generates these operations, so extending its generators is the cheapest way to prove the allocation invariants hold under any interleaving.

**Changes**
- Keep the existing shared op() generator and its signed ranges (Adjust -20_000..20_000, opening -30_000..30_000) unchanged so the existing proptest's inputs do not change; give the new proptest its own op generator (reusing the same signed ranges) whose Reverse pick spans the full op count (e.g. 0..60 or modulo entries().len()) and whose Pay amounts can exceed one rent charge, so overpayment, auto-apply and reversal of auto-applied payments all occur.
- Add a new proptest inv_b4_allocations_stay_consistent_after_every_operation that applies each op (ignoring expected domain errors, as the existing test does) and, after every step, asserts the five invariants above using only the public getters allocations(), outstanding(), unallocated(), credit(), entries() and balance().
- Keep operation counts and amounts bounded (for example ≤60 ops and small minor-unit amounts) so the derived O(entries × records) reads keep the test fast, and keep the existing balance_is_sum_of_entries_and_earlier_entries_never_change proptest unchanged and passing.

**Files / areas**
- `crates/rentbook-core/tests/lease_ledger_properties.rs`

**How to verify**
- **Spec §14: balance = Σ entries and INV-B4 under random charges, payments, reversals and credits** — tests/lease_ledger_properties.rs contains a proptest `inv_b4_allocations_stay_consistent_after_every_operation`, and `cargo test -p rentbook-core --test lease_ledger_properties` passes.
- **Generators cover both signs and the reversal cascade** — The Adjust generator in tests/lease_ledger_properties.rs still yields both negative and positive amounts, and the opening_balance() generator still spans negative, zero and positive.
- **Stays fast and leaves the existing proptest unchanged** — `git diff crates/rentbook-core/tests/lease_ledger_properties.rs` shows no removed or loosened prop_assert lines inside balance_is_sum_of_entries_and_earlier_entries_never_change, and its `proptest::collection::vec(op(), 0..60)` bound is unchanged.

**Done when** — The proptest inv_b4_allocations_stay_consistent_after_every_operation in tests/lease_ledger_properties.rs passes under cargo test --workspace, alongside the existing property tests. Every check under *How to verify* passes its bar.

**Depends on** — Apply Credit automatically when a new Charge posts, Add Release records for reversals with immediate re-apply

**Guards**
- g8: integration test lives under crates/rentbook-core/tests; no unsafe code.
- g9: uses the existing dev-dependency proptest = "1"; Cargo.toml unchanged.

<details><summary>Reference — full rubric</summary>

#### spec14-invariants-after-every-step (minScore 8)
Spec §14 property test, verbatim intent: balance = Σ entries and INV-B4 hold under random charges, payments, reversals and credits. After every op, the test checks all five invariants: balance = Σ entries; amount = Σ live allocations + unallocated for every active credit-side entry; unallocated ≥ 0; no Charge allocated beyond its amount; balance = Σ outstanding − Σ Credit; and no open Charge coexists with Credit. 10 = all five checked after every step, and each one computed independently from allocations()/entries() rather than only through the getters under test; 8 = all five checked through the getters.

Pass criteria:
- tests/lease_ledger_properties.rs contains a proptest `inv_b4_allocations_stay_consistent_after_every_operation`, and `cargo test -p rentbook-core --test lease_ledger_properties` passes.
- Inside the per-op loop (not only after the loop) there are prop_assert! checks for each of: balance == Σ signed amounts, per-credit-entry INV-B4 equality, unallocated ≥ 0, Σ allocations to each charge ≤ its amount, balance == Σ outstanding − credit(), and NOT (some outstanding > 0 AND credit() > 0).
- At least one INV-B4 check sums allocations() records directly (allocated minus released per credit entry) instead of relying only on unallocated().
- The test reaches the ledger only through public items imported from rentbook_core::billing::domain and rentbook_core::shared.

Failure examples:
- Invariants are asserted once after all ops, so a temporary violation in the middle (for example during a reversal cascade) is never seen.
- INV-B4 is checked as unallocated(c) == |amount| − Σ allocations(c), which is the getter's own formula, so the check is a tautology.
- The 'no open Charge with Credit' check skips reversed charges incorrectly and counts a reversed charge's outstanding as open.

#### generator-coverage (minScore 7)
The random operations must actually reach the interesting paths: positive and negative Adjustments, positive/zero/negative OpeningBalance, overpayments and reversals of every kind. The existing ranges already produce signed values (Adjust `-20_000i64..20_000`, opening `-30_000i64..30_000`), so that coverage must be kept, not narrowed. 10 = a prop_assume!/counter or a dedicated deterministic regression case shows the reversal-of-auto-applied-payment path is reached; 8 = ranges cover both signs and Reverse keeps weight ≥ the other ops.

Pass criteria:
- The Adjust generator in tests/lease_ledger_properties.rs still yields both negative and positive amounts, and the opening_balance() generator still spans negative, zero and positive.
- The Reverse op can target any existing entry (pick over at least the max op count, or modulo entries().len()), so reversals of Payments, Charges and Adjustments all occur.
- Payment amounts can exceed a single rent charge's amount, so overpayment (Credit) and later auto-apply happen within a case.

Failure examples:
- Reverse { pick } stays 0..24 while ops go up to 60, so entries past index 24 (often the later auto-applied payments) are never reversed. The original test tolerated this, but this one would rarely exercise the cascade.
- Pay amounts are capped below the smallest Charge, so Credit never arises and auto-apply is never exercised.

#### bounded-and-existing-proptest-unchanged (minScore 7)
Ops and amounts stay bounded so the O(entries × records) derived reads keep the suite fast. The existing proptest balance_is_sum_of_entries_and_earlier_entries_never_change and its assertions are not weakened. 10 = op count ≤ 60 and the whole test file runs in under ~10 s in debug; 8 = bounded and unchanged.

Pass criteria:
- `git diff crates/rentbook-core/tests/lease_ledger_properties.rs` shows no removed or loosened prop_assert lines inside balance_is_sum_of_entries_and_earlier_entries_never_change, and its `proptest::collection::vec(op(), 0..60)` bound is unchanged.
- The new test's op vector length is ≤ 60, and `time cargo test -p rentbook-core --test lease_ledger_properties` finishes within a few seconds in debug.
- crates/rentbook-core/Cargo.toml is unchanged (`git diff --stat` shows no Cargo.toml).

Failure examples:
- The shared op() generator is changed (for example Pay amounts widened), and an assertion in the existing proptest is relaxed to stop it failing.
- The new test uses 0..500 ops, which pushes the suite to minutes because outstanding() rescans every record per charge.

Healer hint: If the proptest finds a shrunk counterexample, it is almost always a reversal of a payment whose Credit was auto-applied later, or a reversed entry still taking part in settle. Add the shrunk sequence as a deterministic inline regression test in lease_ledger.rs before fixing allocation.rs.
</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| file layout | Billing code is under crates/rentbook-core/src/billing/domain/{lease_ledger.rs 677, ledger_entry.rs 96, errors.rs 29, mod.rs 7} and billing/application/{rent_poster.rs 341, last_posted_rent_period.rs 96, ports.rs 7, mod.rs 9}. domain/mod.rs re-exports BillingError, LeaseLedger, PostOutcome, EntryKind, LedgerEntry. | crates/rentbook-core/src/billing/domain/mod.rs | Use billing/domain/... paths; declare and re-export new allocation types from billing/domain/mod.rs. |
| lease_ledger.rs size and test layout | 677 lines: 1-208 production, 210-677 inline #[cfg(test)] mod tests (26 tests). Repo always uses inline tests. Leasing splits its domain into sibling modules (rent_schedule.rs, overlap_policy.rs, lease_status.rs). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Put the allocation record type and oldest-first/release algorithm in a sibling module billing/domain/allocation.rs with its own inline tests; keep LeaseLedger as orchestrator; file would otherwise exceed 1,200 lines. |
| LeaseLedger state and balance | Struct {lease_id, currency, entries: Vec<LedgerEntry>, balance: Money}; balance is cached, updated in private append() via checked_add; derives Debug, Clone, PartialEq, Eq. No allocation field/method. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | New records Vec must derive the same traits; balance = Σ entries untouched; outstanding/Credit are new derived read methods. |
| entry id / sequence | append() assigns LedgerEntryId::from_raw(entries.len()+1) — dense, 1-based; validates currency, date-not-before-opening and overflow BEFORE pushing so failed ops leave no gap (test failed_operations_leave_no_gap_in_entry_ids). No AllocationId in shared/ids.rs. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Tie-break on LedgerEntryId. Records reference LedgerEntryId; use Vec index or a new id. An op that appends then allocates must compute everything before mutating (all-or-nothing on overflow). |
| post_opening_balance | (date, amount, note) -> Result<LedgerEntryId>; OpeningBalanceNotFirst if any entry exists; accepts +/0/-; period None. tracking_start() returns first entry's date if OB (even reversed). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Derive OB period from date: RentPeriod::of(date.previous_day()?) is fallible — no unwrap in production (horizon-01 grading checked). Zero OB is neither charge nor credit-side; negative OB is credit-side. |
| post_rent_charge / AlreadyPosted | (period, date, amount) -> Result<PostOutcome{Posted\|AlreadyPosted}>; rejects non-positive; any existing RentCharge for period (even reversed) returns AlreadyPosted unchanged; does NOT enforce period >= tracking_start period (RentPoster does). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Auto-apply only in Posted branch → AlreadyPosted creates no records. At aggregate level a charge can share or precede the OB period, so sort must be total (period, entry id). |
| record_payment | (date, amount, payer) -> Result<LedgerEntryId>; requires amount > 0 (NonPositivePayment); stored negative via checked_neg. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Credit-side signed_amount is negative; allocation math uses checked_neg. Keep signature; allocate after append. |
| add_adjustment | (date, signed_amount, note: &str); rejects zero (ZeroAdjustment) and blank note (MissingAdjustmentNote); period None. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Adjustment period from RentPeriod::of(date) (fallible). Positive triggers Credit auto-apply; negative allocates like a payment. |
| reverse() | (target_id, date, note); errors UnknownEntry, CannotReverseReversal, AlreadyReversed (private is_reversed scans reverses_entry_id); reversal amount = checked_neg of target; any non-Reversal kind including OB can be reversed. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Active = not reversed. Release + re-apply hooks go after the Reversal append. Reversal entries are never charge or credit-side. |
| LedgerEntry | Immutable; fields id, kind, signed_amount, period?, date, note, payer, reverses_entry_id; built via pub(super) NewEntry. EntryKind = OpeningBalance, RentCharge, Payment, Adjustment, Reversal. | crates/rentbook-core/src/billing/domain/ledger_entry.rs | No allocations field on LedgerEntry, no new EntryKinds. |
| BillingError | Variants Money(#[from] MoneyError), NonPositiveRentCharge, NonPositivePayment, ZeroAdjustment, MissingAdjustmentNote, OpeningBalanceNotFirst, DatedBeforeOpeningBalance, UnknownEntry, CannotReverseReversal, AlreadyReversed; no RentPeriodError variant. AppError already has Billing(#[from]) and Period. | crates/rentbook-core/src/billing/domain/errors.rs | Deriving a period may need a BillingError::Period(#[from] RentPeriodError) variant; no AppError change. |
| Money API | Money {minor: i64, currency}; no PartialOrd/Ord, no min/abs; checked_add/sub/neg with currency check. | crates/rentbook-core/src/shared/money.rs | Compare via .minor() or add a small checked helper with its own test; i64 checked math only (g5). |
| RentPeriod API | Derives Ord; new, of(Date)->Result, parse, first_day, next, prev (Option), due_date. | crates/rentbook-core/src/shared/rent_period.rs | Sort key (RentPeriod, LedgerEntryId) is orderable. |
| RentPoster | post_due_rent(terms, ledgers, clock) gets/creates ledger, skips periods before tracking_start, calls ledger.post_rent_charge, counts Posted, saves. Inline tests (36-341) with helpers Setup/post/post_in/open_with_balance/charged_periods on InMemoryUnitOfWork. | crates/rentbook-core/src/billing/application/rent_poster.rs | With auto-apply inside post_rent_charge, no production change to rent_poster.rs; the Slice 1 AC test 'Overpayment leaves a credit that auto-applies to the next posted charge' goes here as a new test via uow.run + ledger.record_payment. |
| unit of work | InMemoryUnitOfWork stages cloned LeaseLedgers and swaps on commit; LeaseLedgerRepository get/save only. | crates/rentbook-core/src/application/unit_of_work.rs | Records inside LeaseLedger commit atomically for free; no port/UoW change. |
| existing lease_ledger proptest | tests/lease_ledger_properties.rs (154 lines), one proptest balance_is_sum_of_entries_and_earlier_entries_never_change: ops Charge{month 1..=6}, Pay, Adjust, PayInForeignCurrency, Reverse{pick 0..24}; optional opening; 0..60 ops; asserts prefix unchanged, len, balance == Σ entries, dense ids, unique charge per period, reversal mirroring. | crates/rentbook-core/tests/lease_ledger_properties.rs | INV-B4 proptest can extend these generators; needs public getters (allocations(), outstanding(charge), unallocated(credit), credit()). |
| existing rent_poster proptest | tests/rent_poster_properties.rs inv_b2_repeated_rent_poster_runs_never_double_charge never records payments. | crates/rentbook-core/tests/rent_poster_properties.rs | Unaffected. |
| existing test names | inv_b3_balance_equals_sum_of_entries, inv_b3_payment_lowers_balance_by_its_amount, inv_b3_reversal_brings_balance_back, inv_b1_reversing_a_payment_cancels_it, inv_b1_reversing_a_negative_adjustment_cancels_it, inv_b2_reversed_charge_still_blocks_repost exist; no inv_b4_. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | New test names must be distinct; existing reversal tests must keep passing. |
| glossary | GLOSSARY.md defines Outstanding per lease; no Allocation, Credit, Release, Charge entries. | GLOSSARY.md | Add/clarify Allocation, Release, Credit, per-charge Outstanding in GLOSSARY.md. |
| spec allocation rules | Spec §6.2 has allocations? on credit-side entries plus 'allocation entry' for auto-apply; negative Adjustment not listed as credit-side; manual override in spec. | docs/Rentbook — Personal Lease & Rent Manager.md | Record departures from spec in decisions.md. |
| conflict: OpeningBalance period wording | Spec: 'period before trackingStart'. RentPoster skips the month containing a mid-month trackingStart (test month_containing_a_mid_month_tracking_start_is_not_billed), so OB covers that month: RentPeriod of trackingStart − 1 day is the consistent reading. | crates/rentbook-core/src/billing/application/rent_poster.rs | Record rule with mid-month example in decisions.md and pin it with a unit test. |
| conflict: OB period always earliest | post_rent_charge does not enforce period >= OB period; existing proptest posts months 1-6 with opening day 1..=45. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Do not rely on OB being earliest; sort by (period, entry id). |
| conflict: tracking_start after OB reversal | OB can be reversed; tracking_start still returns its date. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Reversing positive or negative OB uses the same release path; test both. |
| guard g4 | Billing domain imports only crate::shared and its own modules. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Allocation stays in billing/domain importing only crate::shared; no new port. |
| guard g5 | Money is i64 checked. | crates/rentbook-core/src/shared/money.rs | All math checked; overflow → BillingError::Money. |
| guard g7 | No billing events; UoW handlers synchronous. | crates/rentbook-core/src/application/unit_of_work.rs | Auto-apply and cascade synchronous inside aggregate; no events. |
| guard g8 | #![forbid(unsafe_code)]. | crates/rentbook-core/src/lib.rs | No unsafe. |
| guard g9 | deps thiserror 2, time 0.3; dev proptest 1. | crates/rentbook-core/Cargo.toml | No new crates. |
| guard g10 | build/test/clippy -D warnings/fmt --check must pass. |  | Every phase ends green. |
| needs: LeaseLedger with reverse() | present: crates/rentbook-core/src/billing/domain/lease_ledger.rs | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Build on it. |
| needs: charge/credit-side classification | present (partially): EntryKind + sign; private is_reversed; no is_charge/is_credit_side. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Add classification helpers. |
| needs: derivable period for OB and Adjustment | present: RentPeriod::of, prev; Date::previous_day (fallible). | crates/rentbook-core/src/shared/rent_period.rs | Map errors without unwrap. |
| needs: allocation record type and storage | missing: no Allocation/Release type, no AllocationId, no storage. | crates/rentbook-core/src/shared/ids.rs | First code phase adds them (this is the horizon's own work). |
| needs: public read API for outstanding/Credit/records | missing: only entries(), balance(), tracking_start(), last_posted_rent_period(). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Add public derived getters for integration proptest. |
| needs: Money min helper | missing. | crates/rentbook-core/src/shared/money.rs | Compare via .minor() or add helper. |
| needs: settled allocation decisions | decided at Step 0 by the user; not yet written to decisions.md; blockers still open. | docs/roadmaps/rentbook/decisions.md | PLAN output writes the decisions and marks blockers resolved — not a phase. |
| needs: proptest dev-dependency | present: proptest = "1". | crates/rentbook-core/Cargo.toml | None. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | The UI must never compute balances or touch keys; domain logic (incl. outstanding/credit) stays in the Rust core, not TypeScript. | always | docs/adr/0001-tauri-rust-core.md | all (repo-wide) |
| g2 | Tauri capabilities stay minimal: no shell, fs or http plugins in the webview. | always | docs/adr/0001-tauri-rust-core.md | all (repo-wide) |
| g3 | No scheduled lease-expiry job; Active leases past term.end stay Active (Holdover) and RentPoster keeps billing them through today. | always | docs/adr/0002-leases-never-end-automatically.md | all (repo-wide) |
| g4 | Layering ui -> IPC -> commands -> application -> domain; cross-module references by ID only, no aggregate loads another module's aggregate, other modules' data read only through provider-owned query ports. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 1, 2, 3 |
| g5 | Money is integer minor units plus a currency code, no floats anywhere; dates cross IPC as ISO dates. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5, §11 | 1, 3 |
| g6 | Webview uses strict CSP (default-src 'self'), loads no remote URLs, makes zero network calls. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | all (repo-wide) |
| g7 | Domain events are in-process and synchronous inside the command's transaction; a handler failure rolls back the whole command (no async dispatch, outbox or broker); time comes from an injected Clock. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 (D10) | 1, 2, 3 |
| g8 | #![forbid(unsafe_code)] — no unsafe code anywhere in rentbook-core. | on compile | crates/rentbook-core/src/lib.rs | 1, 2, 3, 4 |
| g9 | time has default-features = false (no OffsetDateTime::now_utc); normal deps are only thiserror 2 and time 0.3; proptest 1 and time macros are dev-only. | on build | crates/rentbook-core/Cargo.toml | 4 |
| g10 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check must pass on a clean checkout; no Tauri, SQLite, network or crypto deps in rentbook-core. | always | docs/roadmaps/rentbook/vision.md | all (repo-wide) |
| g11 | Pushing to origin happens only when the user explicitly asks; no phase pushes. | always | docs/roadmaps/rentbook/decisions.md | all (repo-wide) |

## Out of scope

- Manual allocation override — user held it back
- DepositTransfer and WriteOff entries (INV-B7/B8/B9) — Slice 3, user excluded
- Arrears/Holdovers/overdue projections — user excluded the Arrears view
- Persistence (SQLite/SQLCipher) — repositories stay in memory by decision
- UI or Tauri commands — no app shell yet, user excluded
- PaymentRecorded / RentPosted events — no handler needs them (YAGNI)
- Re-posting a RentCharge for a reversed period — separate decision on INV-B2
- Guarantee-claim payments — need Documents/Guarantee (§6.5)
- Application-level RecordPayment/ReversePayment use cases beyond what tests need — domain-first round
- Payer/note validation beyond what record_payment already enforces
- Manual allocation override: fails gate 1 (Asked for); the user held it back explicitly.
- DepositTransfer and WriteOff entries (INV-B7/B8/B9): fails gate 1; Slice 3 scope, excluded by the user.
- Arrears/Holdovers/overdue view built on per-Charge Outstanding: fails gate 1; the user excluded the Arrears view this round.
- Persistence of Allocation/Release records (SQLite/SQLCipher): fails gate 1 and gate 2; repositories stay in memory by decision.
- UI or Tauri commands showing Credit/allocations: fails gate 1; no app shell yet, user excluded.
- PaymentRecorded / RentPosted / AllocationMade domain events: fails gate 2 and gate 3; no handler consumes them.
- Application-level RecordPayment / ReversePayment use cases: fails gate 2; domain-first round.
- New AllocationId in shared/ids.rs: fails gate 3; records addressed by position and entry-id pair inside one aggregate.
- Re-posting a RentCharge for a reversed period: fails gate 1; separate INV-B2 decision.
- Guarantee-claim payments: fails gate 2; needs Documents/Guarantee (§6.5) first.

## Success criteria

- (1) decisions.md records the settled answers (separate append-only allocation + release records; reversal cascade with immediate oldest-first re-apply; positive Adjustment/OpeningBalance are charges, negative ones credit-side; OpeningBalance period = RentPeriod containing trackingStart − 1 day (user-confirmed); oldest-first = period then entry sequence; auto-apply inside the aggregate; outstanding/Credit derived not cached; no new events, no manual override) and matching blockers.md entries are marked resolved. (2) LedgerEntry values never mutate; allocation/release records are append-only, each Allocation referencing a credit-side entry id, a charge entry id and a positive Money amount, and each Release referencing the Allocation it cancels by position with a positive amount. (3) Recording a Payment allocates oldest-first (period, then entry sequence); remainder stays as Credit; negative Adjustment and negative OpeningBalance allocate the same way. (4) post_rent_charge (and add_adjustment for a positive Adjustment) applies existing Credit inside the aggregate; an AlreadyPosted re-run creates no allocation records. (5) Reversing a credit-side entry appends release records for every live allocation from it (including later auto-applied ones); reversing an allocated charge releases its allocations to Credit; after either, spare Credit is re-applied oldest-first; after every operation no open charge and Credit coexist; the reversed original is unchanged and Reversal + records form a full audit trail. (6) Read methods derive outstanding per charge (INV-B3) and unallocated Credit per credit-side entry each time. (7) Unit tests named inv_b3_… / inv_b4_… cover exact, partial, overpayment, auto-apply, idempotent re-post, payment reversal incl. auto-applied allocations, charge reversal with re-apply, positive/negative OpeningBalance, positive/negative Adjustment, same-period tie-break; the two Slice 1 ACs each have a named passing test. (8) A proptest over random opening balance, rent charges, payments, adjustments and reversals checks after every step: balance = Σ entries; INV-B4 per live credit-side entry; no charge over-allocated; balance = Σ outstanding − Σ Credit; no open charge with Credit. (9) cargo build/test/clippy -D warnings/fmt --check pass; deps unchanged.
- Add Allocation records and oldest-first payment allocation: billing/domain/allocation.rs exists, LeaseLedger::record_payment and negative add_adjustment allocate oldest-first through it, and the new inv_b3_/inv_b4_ inline tests plus all existing lease_ledger tests pass under cargo test, clippy -D warnings and fmt --check.
- Apply Credit automatically when a new Charge posts: The rent_poster test overpayment_leaves_a_credit_that_auto_applies_to_the_next_posted_charge passes, together with every existing rent_poster and lease_ledger test.
- Add Release records for reversals with immediate re-apply: LeaseLedger::reverse appends Release records and re-applies spare Credit, proven by the new inv_b4_ reversal inline tests (including correction_via_reversal_leaves_full_audit_trail_original_untouched), with all existing tests still passing.
- Test INV-B4 with a random-operation property test: The proptest inv_b4_allocations_stay_consistent_after_every_operation in tests/lease_ledger_properties.rs passes under cargo test --workspace, alongside the existing property tests.

## Settled before planning (user answers, 2026-12-06)

- separate append-only allocation and release records on the LeaseLedger; outstanding and Credit derived, not cached
- after any reversal spare Credit is re-applied immediately, oldest open charge first
- positive Adjustment is a charge, negative Adjustment is credit-side; adjustments sort by the RentPeriod of their date
- OpeningBalance period derived from the entry date (trackingStart − 1 day), not stored; post_opening_balance signature unchanged; it is always earlier than any RentCharge period
- oldest credit-side entry pays first; same-period charges ordered by entry id
- Credit applied inside the LeaseLedger aggregate, not a RentPoster step
- outstanding and Credit computed on read, never stored
- a Release record points at the specific Allocation it cancels (by its position in the records list)
- zero OpeningBalance is neither a charge nor credit-side
- no new events and no new id type this round
- planner writes settled decisions to decisions.md and resolves blockers.md at plan output, before phase 1

## Alignment preview

Accepted on the first preview (no redirect). Concerns raised: (1) opening-balance month rule unconfirmed → user confirmed it; (2) Release record shape open → fixed: points at the specific Allocation by position; (3) decisions not owned by a phase → planner wrote decisions.md and resolved blockers.md at plan output.

## Quality gate

Full path, one iteration. Critic: 0 blockers, 1 major (reversal phase did not depend on the auto-apply phase whose allocations it must release) — fixed directly by adding the dependency and the input. Minor fixes applied directly: Release wording matched to the by-position decision; stale 'unconfirmed' risk removed; property-test generator wording (keep shared generator, give the new test its own with full Reverse range); test count. Accepted debt: duplicate phrasing in the out-of-scope list. No verification call needed; no healer call. Verdict: passed.

## Cost

Agent calls: 7 (memory brief, analysis, discovery, decomposition, preview concerns, rubrics, critic) against a budget of 9–11. Stage 3.5 skipped (no phase cut by size); no patch, verify or healer calls.

## Full analysis

**Domain shape:** business — The objective is about landlord-recognisable money rules: how payments pay off rent charges, how leftover credit is used, and how corrections by reversal reopen charges.

| Term | Meaning |
|---|---|
| LeaseLedger | The append-only Billing aggregate per lease holding entries and now allocation and release records. |
| Allocation | An append-only record assigning an amount from a credit-side entry to a charge entry, made at payment time or by Credit auto-apply. |
| Release | An append-only record cancelling all or part of an earlier Allocation when its credit-side entry or charge is reversed. |
| Charge | An allocatable entry increasing what is owed: RentCharge, positive Adjustment or positive OpeningBalance, ordered by RentPeriod. |
| Credit-side entry | An entry whose amount pays charges: Payment, negative Adjustment or negative OpeningBalance; amount = Σ live allocations + unallocated (INV-B4). |
| Credit | The unallocated remainder of credit-side entries, ≥ 0, derived, auto-applied to the oldest open charge. |
| Outstanding | For a charge, its amount minus live allocations (INV-B3); derived each time; > 0 means open. |
| Reversal | An append-only entry cancelling an earlier entry without editing it; releases that entry's allocations, then spare Credit is re-applied. |

**Assumptions**
- confirmed: separate append-only allocation and release records on the LeaseLedger; outstanding and Credit derived, not cached
- confirmed: after any reversal spare Credit is re-applied immediately, oldest open charge first
- confirmed: positive Adjustment is a charge, negative Adjustment is credit-side; adjustments sort by the RentPeriod of their date
- confirmed: OpeningBalance period derived from the entry date (trackingStart − 1 day), not stored; post_opening_balance signature unchanged; it is always earlier than any RentCharge period
- A positive Adjustment posted while Credit exists also triggers auto-apply
- Allocation/release records are a separate list inside LeaseLedger, not new LedgerEntry kinds, so balance = Σ entries is unchanged
- A Reversal entry is neither charge nor credit-side; a reversed entry is inactive for allocation
- No new cross-module port; RentPoster still posts via LeaseLedger::post_rent_charge in the existing InMemoryUnitOfWork
- Fixtures use invented data; Money stays i64 minor units with checked arithmetic
- Oldest credit-side entry (by sequence) pays first when several hold Credit
- confirmed: oldest credit-side entry pays first; same-period charges ordered by entry id
- confirmed: Credit applied inside the LeaseLedger aggregate, not a RentPoster step
- confirmed: outstanding and Credit computed on read, never stored
- confirmed: a Release record points at the specific Allocation it cancels (by its position in the records list)
- confirmed: zero OpeningBalance is neither a charge nor credit-side
- confirmed: no new events and no new id type this round
- confirmed: planner writes settled decisions to decisions.md and resolves blockers.md at plan output, before phase 1

**Risks**
- Release + re-apply can move Credit between sources; source order must be deterministic (oldest credit entry first) or audit trails become non-deterministic
- Reversing a payment whose leftover was auto-applied later must find every live allocation from it; a wrong live-allocation calculation silently breaks INV-B4
- post_rent_charge returns AlreadyPosted for a period whose RentCharge was reversed, so a reversed charge cannot be re-posted; tests must not expect a re-post
- Reversing an OpeningBalance or positive Adjustment with allocations must use the same release path as a RentCharge
- Scope may exceed the 3–5 phase target
- Derived state is O(entries × records); cap proptest sizes
