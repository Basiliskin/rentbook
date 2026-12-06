# Horizon 04 — Arrears view, WriteOff and DepositTransfer (Rentbook, Slice 1 round 4)

## Executive summary

**🎯 What are we trying to achieve?** The landlord should see, for every lease at once, which rent is overdue, how much is still owed on each charge and how many days late it is, with any credit shown separately. Two new ledger entries arrive: a write-off, which forgives debt on an ended lease, and a deposit transfer, which uses kept deposit money to pay unpaid rent. Both always pay the oldest debt first and can never be larger than what is owed.

**🧠 Why does this change need to happen?** Slice 1 of the spec requires an arrears view that matches a hand-computed example. Today the ledger can tell what one charge still owes, but nothing lists overdue rent across leases, and nothing can forgive debt or apply a deposit. The payment code leaves any overpayment as credit; a write-off or deposit transfer must instead be refused up front if it is too large. Billing also can't currently ask Leasing whether a lease has ended.

**At a glance**

- Phases: 5
- Complexity: Medium
- Main risk: a deposit transfer exists without the deposit account, so nothing yet proves the landlord really held that money — only the future deposit deduction should create it.
- Target: Slice 1 acceptance items — arrears match a hand-computed example; a ₪0 opening balance shows no arrears; write-off rejected on an Active lease and clears an Ended one.
- Testing focus: INV-B9 write-off rules, oldest-first allocation capped at Outstanding, hand-computed literal fixtures, random-sequence property tests (INV-B3/INV-B4), module-boundary checks.

## Implementation plan

### Order of work

```
Phase 1 — Add lease standing to the Leasing terms query
        ↓  (independent of phase 1 — pure ledger rules)
Phase 2 — Add WriteOff and DepositTransfer entries to LeaseLedger
        ↓  (needs both the ended check and the new ledger entry)
Phase 3 — Add the WriteOff use case to Billing
        ↓  (independent — the read across all leases needs it)
Phase 4 — Add listing every LeaseLedger to the ledger repository
        ↓  (uses everything above; its acceptance tests call the write-off use case)
Phase 5 — Add the Arrears query across all LeaseLedgers
```

```mermaid
graph TD
  lease_standing_query["Add lease standing to the Leasing terms query (lease-standing-query)"]
  ledger_capped_credit_entries["Add WriteOff and DepositTransfer entries to LeaseLedger (ledger-capped-credit-entries)"]
  write_off_use_case["Add the WriteOff use case to Billing (write-off-use-case)"]
  ledger_repository_listing["Add listing every LeaseLedger to the ledger repository (ledger-repository-listing)"]
  arrears_query["Add the Arrears query across all LeaseLedgers (arrears-query)"]
  lease_standing_query --> write_off_use_case
  ledger_capped_credit_entries --> write_off_use_case
  lease_standing_query --> arrears_query
  ledger_capped_credit_entries --> arrears_query
  write_off_use_case --> arrears_query
  ledger_repository_listing --> arrears_query
```

### Phase 1 — Add lease standing to the Leasing terms query

Technical ID: `lease-standing-query` · Leasing · application · small

**Goal** — Billing can ask Leasing, by LeaseId, whether a lease is Ended and what its dueDay is, without ever loading a Lease. This is what the WriteOff Ended check (INV-B9) and Arrears aging days both need.

**Why** — The task's WriteOff rule needs to know whether the lease is Ended, and Arrears needs each lease's dueDay to work out due dates. The repo rule says one module reads another module's data only through a query port owned by the module that holds the data. Today LeaseTermsQuery only offers leases_to_post, which hides Cancelled leases and has no status, so Leasing has to offer this read before any Billing phase can use it.

**Changes**
- Add a Leasing-owned read type `LeaseStanding { lease_id: LeaseId, due_day: u8, ended: bool }` in lease_terms_query.rs. Use only shared-kernel types in it, never a Lease or LeaseStatus.
- Add `fn lease_standing(&self, lease_id: LeaseId) -> Option<LeaseStanding>` to the LeaseTermsQuery trait. It returns None for an unknown lease and cannot fail, like leases_to_post.
- Implement it on RepositoryLeaseTerms by reading LeaseRepository::get. Set `ended` from `lease.status() == LeaseStatus::Ended` (any end reason counts, including Cancelled and Renewed; do not look at actual_end). Set `due_day` from `lease.due_day()`.
- Re-export LeaseStanding from leasing/application/mod.rs.
- Add unit tests to the existing test module in lease_terms_query.rs: an Active lease gives ended=false; an Ended (actually ended) lease gives ended=true; a Cancelled lease gives ended=true; Draft and Signed give ended=false; an unknown LeaseId gives None; due_day matches the lease.

**Files / areas**
- `crates/rentbook-core/src/leasing/application/lease_terms_query.rs`
- `crates/rentbook-core/src/leasing/application/mod.rs`

**How to verify**
- **Ended flag follows LeaseStatus, not posting rules** — In crates/rentbook-core/src/leasing/application/lease_terms_query.rs, lease_standing does not call is_postable and does not read actual_end(); the existing is_postable treats an Ended lease as postable only when `lease.actual_end().is_some()`, which would wrongly hide Cancelled leases.
- **dueDay is the lease's own and unknown leases give None** — The method signature in lease_terms_query.rs is `fn lease_standing(&self, lease_id: LeaseId) -> Option<LeaseStanding>` with no Date/Clock parameter.
- **Port carries only IDs and plain values (layer)** — `pub struct LeaseStanding` in lease_terms_query.rs has exactly the fields lease_id: LeaseId, due_day: u8, ended: bool, and derives at least Debug, Clone, PartialEq, Eq like LeaseToPost.

**Done when** — LeaseTermsQuery::lease_standing returns a LeaseStanding with the correct dueDay and Ended flag for Active, Ended, Cancelled, Draft/Signed and unknown leases. This is shown by new unit tests in lease_terms_query.rs, and the full cargo gate passes. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: Billing will read lease status and dueDay only through this Leasing-owned port. LeaseStanding carries only IDs and plain values, no Lease aggregate.
- g5: the method takes no time input and reads no system clock.
- g6: no unsafe code.
- g9: the existing test naming style is kept; this port enforces no INV, so no INV-prefixed tests are needed here.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| ended-flag-covers-every-end-reason | LeaseStanding.ended is true exactly when the lease's status is Ended, for every end reason (MovedOut, Terminated, Renewed, Cancelled), and false for Draft, Signed and Active (including holdover). Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | In crates/rentbook-core/src/leasing/application/lease_terms_query.rs, lease_standing does not call is_postable and does not read actual_end(); the existing is_postable treats an Ended lease as postable only when `lease.actual_end().is_some()`, which would wrongly hide Cancelled leases.<br>A unit test in lease_terms_query.rs's test module builds a Cancelled lease (signed, then cancelled before start) and asserts lease_standing(...).unwrap().ended == true.<br>Unit tests assert ended == false for a Draft lease, a Signed lease and an Active lease whose term end has already passed (holdover).<br>A unit test asserts ended == true for a lease ended through the normal end path (MovedOut or Terminated).<br>For 10: a Renewed-ended lease is also asserted ended == true. | lease_standing reuses is_postable or filters leases_to_post(), so a Cancelled lease (actual_end None) reports ended=false and INV-B9 later rejects a legitimate write-off.<br>ended is computed as `actual_end().is_some()`, which happens to pass the MovedOut test but fails for Cancelled.<br>A holdover Active lease (term end in the past) is reported ended=true because the code compared term.end with a date. | 8 |
| due-day-and-unknown-lease | lease_standing returns Some with due_day equal to Lease::due_day() for any stored lease, regardless of status, and None for a LeaseId the repository does not hold; it takes no date argument and never panics. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | The method signature in lease_terms_query.rs is `fn lease_standing(&self, lease_id: LeaseId) -> Option<LeaseStanding>` with no Date/Clock parameter.<br>A unit test asserts lease_standing(LeaseId::from_raw(<id not inserted>)) == None.<br>A unit test uses a lease with a due_day other than the test helper's default 5 (e.g. 17) and asserts LeaseStanding.due_day == 17, so a hard-coded or default value cannot pass.<br>The implementation reads the lease with LeaseRepository::get(lease_id), not by scanning all() and filtering. | Every test lease uses the draft() helper's due_day 5, so an implementation that returns a constant 5 or the first lease's due day still passes.<br>lease_standing only finds leases listed by leases_to_post, so a Draft or Signed lease returns None instead of Some(ended=false).<br>The unknown-lease case unwraps and panics instead of returning None. | 7 |
| standing-port-exposes-no-leasing-internals | LeaseStanding is a Leasing application read type that other modules can consume without depending on Leasing's domain: its fields are only LeaseId, u8 and bool; no Lease, LeaseStatus or EndReason crosses the port. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | `pub struct LeaseStanding` in lease_terms_query.rs has exactly the fields lease_id: LeaseId, due_day: u8, ended: bool, and derives at least Debug, Clone, PartialEq, Eq like LeaseToPost.<br>crates/rentbook-core/src/leasing/application/mod.rs re-exports LeaseStanding next to LeaseTermsQuery and LeaseToPost.<br>`grep -n 'LeaseStatus\\|EndReason\\|Lease>' crates/rentbook-core/src/leasing/application/lease_terms_query.rs` shows those names only inside private helper functions and the test module, never in a pub item's signature or field.<br>The trait doc comment on lease_standing says it returns None for an unknown lease and that Cancelled counts as ended. | LeaseStanding has a `status: LeaseStatus` field instead of `ended: bool`, so Billing would import crate::leasing::domain to interpret it.<br>LeaseStanding is defined but not re-exported from leasing/application/mod.rs, so the later Billing phases cannot name it without reaching into a private module. | 8 |

Healer hint: If a Cancelled-lease test fails, the implementation is reusing is_postable/actual_end; set ended from `lease.status() == LeaseStatus::Ended` directly.

</details>

### Phase 2 — Add WriteOff and DepositTransfer entries to LeaseLedger

Technical ID: `ledger-capped-credit-entries` · Billing · domain · medium

**Goal** — LeaseLedger accepts two new credit-side entries, WriteOff and DepositTransfer. Each is allocated oldest-first through the existing Allocation records, only to open charges, and never above the lease's Outstanding, so neither ever leaves Credit. WriteOff also needs a pre-checked 'lease is Ended' fact and a non-empty reason (INV-B9). LeaseLedger also gets the read methods open_charges() and total_outstanding() that these entries and Arrears rely on.

**Why** — These are the core accounting rules of the round: forgiving bad debt on an ended lease, and moving deposit money onto unpaid rent, without making Credit appear. Today settle() leaves any remainder as Credit and side_of() has a `_ => None` wildcard, so a new kind would silently count as neither side. The amount cap has to be checked before the entry is appended. This phase is pure domain and needs nothing from Leasing, because the caller passes the Ended fact in as a plain bool.

**Changes**
- Add EntryKind::WriteOff and EntryKind::DepositTransfer in ledger_entry.rs. Both store a negative signed amount.
- In allocation.rs, replace the `_ => None` wildcard in side_of() with an exhaustive match that classifies WriteOff and DepositTransfer as credit-side. Make sort_period's match exhaustive too if it has a wildcard over EntryKind. Extend the entries_are_classified_by_kind_and_sign test.
- Add BillingError variants NonPositiveCredit(Money), ExceedsOutstanding { amount: Money, outstanding: Money }, NoOpenCharge, MissingWriteOffReason and LeaseNotEnded.
- Add `LeaseLedger::open_charges() -> Result<Vec<OpenCharge>, BillingError>`. OpenCharge is { charge_id: LedgerEntryId, period: RentPeriod, outstanding: Money }, in oldest-first order (RentPeriod, then LedgerEntryId), built from allocation.rs's existing charge classification and sort_period, never duplicating them. Also add `total_outstanding() -> Result<Money, BillingError>` that sums them with checked Money arithmetic. Export OpenCharge from billing/domain/mod.rs.
- Add `post_write_off(&mut self, lease_ended: bool, amount: Money, reason: &str, date: Date) -> Result<LedgerEntryId, BillingError>`. It rejects in this order: !lease_ended -> LeaseNotEnded; blank reason after trim -> MissingWriteOffReason; amount <= 0 -> NonPositiveCredit; no open charge -> NoOpenCharge; amount > total_outstanding -> ExceedsOutstanding. Otherwise it stores the reason in the entry note and posts through the existing append_and_settle path.
- Add `post_deposit_transfer(&mut self, amount: Money, date: Date) -> Result<LedgerEntryId, BillingError>` with the same amount, open-charge and Outstanding checks, through a shared private helper. Its doc comment says that only the future Deduction creates it.
- Change nothing in reverse(). Reversing a WriteOff or DepositTransfer releases its allocations and reopens the charges through the existing generic path.
- Put all new unit tests in the new file billing/domain/credit_entry_tests.rs, declared `#[cfg(test)] mod credit_entry_tests;` in billing/domain/mod.rs. Do NOT add to the ~1220-line inline test block in lease_ledger.rs. The tests are: inv_b9_write_off_rejected_on_active_lease, inv_b9_write_off_rejected_with_empty_reason, inv_b9_write_off_rejected_above_outstanding, inv_b9_write_off_accepted_on_ended_lease (allocated oldest-first, Outstanding goes to zero, Credit unchanged), plus tests that a DepositTransfer allocates only to open charges, is rejected above Outstanding, and is rejected with no open charge, a test that reversing each new entry reopens its charges, and tests of open_charges()/total_outstanding() with partial allocations.
- Extend tests/lease_ledger_properties.rs: add WriteOff and DepositTransfer (and reversals of them) to the Op enum and strategies, including amounts above Outstanding that must be rejected; update the local side_of copy; keep the INV-B3 (balance = sum of entries) and INV-B4 properties passing. Do not assert that a WriteOff never holds Credit after a later reversal of a charge it paid.
- Update GLOSSARY.md: widen the 'Credit-side entry' definition to include WriteOff and DepositTransfer, and add a 'Deposit Transfer' term beside 'Write-off' and 'Deduction'.
- In tests/lease_ledger_properties.rs name a property inv_b9_credit_entries_never_exceed_outstanding: a rejected above-Outstanding WriteOff or DepositTransfer leaves the ledger unchanged.

**Files / areas**
- `crates/rentbook-core/src/billing/domain/ledger_entry.rs`
- `crates/rentbook-core/src/billing/domain/allocation.rs`
- `crates/rentbook-core/src/billing/domain/errors.rs`
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`
- `crates/rentbook-core/src/billing/domain/mod.rs`
- `crates/rentbook-core/src/billing/domain/credit_entry_tests.rs`
- `crates/rentbook-core/tests/lease_ledger_properties.rs`
- `GLOSSARY.md`

**How to verify**
- **New kinds are credit-side through an exhaustive match** — In crates/rentbook-core/src/billing/domain/allocation.rs, side_of() no longer ends with the `_ => None,` wildcard; every EntryKind variant is named (Reversal and zero-amount OpeningBalance/Adjustment map to None explicitly).
- **INV-B9: Ended only, reason required, never above outstanding** — crates/rentbook-core/src/billing/domain/credit_entry_tests.rs contains inv_b9_write_off_rejected_on_active_lease, inv_b9_write_off_rejected_with_empty_reason, inv_b9_write_off_rejected_above_outstanding and inv_b9_write_off_accepted_on_ended_lease, and `cargo test -p rentbook-core inv_b9` runs and passes all four.
- **DepositTransfer allocates only to open charges and never above outstanding** — credit_entry_tests.rs has a test that posts a DepositTransfer on a ledger with a fully paid charge and an open charge, and asserts every new Allocation record's charge_entry is the open charge.
- **Reversal path and open_charges()/total_outstanding() are correct** — credit_entry_tests.rs has a test that posts a WriteOff, reverses it, and asserts the charge's outstanding() is back to its pre-write-off value; and the same for a DepositTransfer.
- **Billing domain stays free of Leasing and clocks (layer)** — `grep -rn 'crate::leasing\|crate::application\|Clock' crates/rentbook-core/src/billing/domain/` returns no lines.
- **INV-B3/INV-B4 proptests generate the new entries** — The Op enum in crates/rentbook-core/tests/lease_ledger_properties.rs has WriteOff { amount, ended, reason_blank, day } (or equivalent) and DepositTransfer { amount, day } variants, and both op() and allocation_op() strategies produce them.

**Done when** — LeaseLedger::post_write_off and post_deposit_transfer post capped, fully allocated credit-side entries, with open_charges()/total_outstanding() backing them. This is shown by the inv_b9_* and DepositTransfer tests in billing/domain/credit_entry_tests.rs and by the extended INV-B3/INV-B4 proptests, all passing under the cargo gate. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: the Billing domain takes a plain `lease_ended: bool` fact and never imports crate::leasing or crate::application.
- g4: all sums and the cap check use checked Money arithmetic on i64 minor units; no floats.
- g5: the entry date is passed in by the caller; the domain reads no clock; no events.
- g6: no unsafe code.
- g9: the new INV-B9 unit tests are named inv_b9_*; the INV-B3/INV-B4 proptests in tests/lease_ledger_properties.rs cover the new entries; fixtures use invented ILS amounts.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| exhaustive-credit-side-classification | WriteOff and DepositTransfer are classified as credit-side everywhere entries are classified, and adding any future EntryKind fails to compile instead of silently counting as neither side. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | In crates/rentbook-core/src/billing/domain/allocation.rs, side_of() no longer ends with the `_ => None,` wildcard; every EntryKind variant is named (Reversal and zero-amount OpeningBalance/Adjustment map to None explicitly).<br>The entries_are_classified_by_kind_and_sign test in allocation.rs asserts that a WriteOff entry and a DepositTransfer entry with negative amounts are Credit-side.<br>sort_period's `_ => entry.date(),` arm is either kept only for kinds with a defined date-based period or replaced by named variants; the choice does not change any existing sort_period test.<br>In crates/rentbook-core/tests/lease_ledger_properties.rs, the local side_of copy names WriteOff and DepositTransfer as Credit (its own `_ => None,` wildcard is removed or no longer covers them).<br>post_write_off and post_deposit_transfer store a negative signed_amount: a test asserts entry.signed_amount() == -amount and ledger.balance() decreased by amount. | The new variants are added to EntryKind, but side_of keeps `_ => None`, so WriteOff entries are never allocated and the ledger silently shows Credit-free, unpaid charges.<br>The library side_of is fixed but the test copy in lease_ledger_properties.rs still returns None for the new kinds, so its INV-B4 check passes vacuously.<br>The amount is stored positive, so balance goes up on a write-off. | 8 |
| inv-b9-rejection-order-and-cap | Derived from the acceptance criterion 'Write-off on an Active lease is rejected; on an Ended lease it clears it from Arrears': post_write_off rejects !lease_ended, a blank reason, a non-positive amount, no open charge, and amount > total_outstanding, in that order, changing nothing on rejection; on success it pays open charges oldest-first. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/src/billing/domain/credit_entry_tests.rs contains inv_b9_write_off_rejected_on_active_lease, inv_b9_write_off_rejected_with_empty_reason, inv_b9_write_off_rejected_above_outstanding and inv_b9_write_off_accepted_on_ended_lease, and `cargo test -p rentbook-core inv_b9` runs and passes all four.<br>The empty-reason test uses a whitespace-only reason such as "   " (matching the existing add_adjustment check `note.trim().is_empty()`), not only "".<br>Each rejection test asserts the ledger's entries().len(), allocations().len() and balance() are unchanged after the Err.<br>A test asserts the order of checks: lease_ended=false together with a blank reason returns BillingError::LeaseNotEnded, and an amount of 1 minor unit above total_outstanding returns ExceedsOutstanding { amount, outstanding } with the right values.<br>inv_b9_write_off_accepted_on_ended_lease uses two open charges in different RentPeriods and a write-off smaller than their sum, and asserts the older charge is paid in full first, the newer one only partly, and credit() is unchanged.<br>For 10: a write-off exactly equal to total_outstanding is accepted (boundary) and leaves total_outstanding() == 0. | The cap compares against ledger.balance() instead of total_outstanding(), so a ledger with Credit from an earlier overpayment on another charge allows over-forgiving.<br>The reason check uses `reason.is_empty()`, so "  " is accepted as a reason.<br>The amount check is `>=` instead of `>`, rejecting a write-off of exactly the outstanding amount. | 8 |
| deposit-transfer-open-charges-only | Acceptance criterion verbatim: 'A DepositTransfer allocates only to open charges and is rejected if it exceeds outstanding.' post_deposit_transfer shares the amount/open-charge/cap checks with post_write_off, needs no Ended fact or reason, and never leaves Credit. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | credit_entry_tests.rs has a test that posts a DepositTransfer on a ledger with a fully paid charge and an open charge, and asserts every new Allocation record's charge_entry is the open charge.<br>A test asserts post_deposit_transfer with amount = total_outstanding + 1 minor unit returns Err(BillingError::ExceedsOutstanding { .. }) and the ledger is unchanged.<br>A test asserts post_deposit_transfer on a ledger with no open charge (all paid, or only a Payment with Credit) returns Err(BillingError::NoOpenCharge).<br>lease_ledger.rs has one private helper used by both post_write_off and post_deposit_transfer for the amount, open-charge and cap checks (grep shows ExceedsOutstanding constructed in one place).<br>post_deposit_transfer's doc comment says only the future Deduction creates it. | DepositTransfer reuses record_payment's path without the cap, so an amount above outstanding is accepted and the remainder becomes Credit.<br>The no-open-charge case is only tested on an empty ledger, so a ledger with Credit and no open charge is never exercised.<br>The cap logic is copied into both methods and drifts (one uses > the other >=). | 8 |
| reversal-and-open-charges-read | Reversing a WriteOff or DepositTransfer releases its allocations and reopens charges through the unchanged reverse(); open_charges() lists only non-reversed charges with positive outstanding, oldest-first by (RentPeriod, LedgerEntryId), using allocation.rs's existing classification and sort_period. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | credit_entry_tests.rs has a test that posts a WriteOff, reverses it, and asserts the charge's outstanding() is back to its pre-write-off value; and the same for a DepositTransfer.<br>A test of open_charges() with a partly paid charge, a fully paid charge, a reversed charge and a positive Adjustment asserts the exact Vec<OpenCharge> (ids, periods, outstanding) in oldest-first order, and total_outstanding() equals their sum.<br>reverse() in lease_ledger.rs is not edited (git diff shows no change inside fn reverse).<br>open_charges is implemented in allocation.rs (or calls its pub(super) helpers) and does not contain its own `match entry.kind()`; the existing private `struct OpenCharge` in allocation.rs is renamed or reused so there is one OpenCharge type, exported from billing/domain/mod.rs. | open_charges() re-derives charge-ness with its own `kind() == RentCharge` filter, so positive Adjustments and positive OpeningBalances are missing from the list (and later from Arrears).<br>open_charges() includes reversed charges because it computes open_charge_amount without checking is_reversed.<br>A second public OpenCharge is added beside the existing private one in allocation.rs, causing a name clash or two diverging types. | 8 |
| domain-layer-purity | The domain deliverable takes the Ended fact as a plain bool and the date as a parameter; it imports nothing from crate::leasing or crate::application and does no I/O. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | `grep -rn 'crate::leasing\\|crate::application\\|Clock' crates/rentbook-core/src/billing/domain/` returns no lines.<br>post_write_off's signature is `(&mut self, lease_ended: bool, amount: Money, reason: &str, date: Date)` and post_deposit_transfer's is `(&mut self, amount: Money, date: Date)`.<br>All new tests live in crates/rentbook-core/src/billing/domain/credit_entry_tests.rs declared `#[cfg(test)] mod credit_entry_tests;` in billing/domain/mod.rs; the test block in lease_ledger.rs gains no new #[test] fns.<br>The five new BillingError variants have #[error] messages in crates/rentbook-core/src/billing/domain/errors.rs, and ExceedsOutstanding carries both amount and outstanding. | post_write_off takes a LeaseStatus argument, pulling crate::leasing::domain into Billing's domain.<br>The new tests are appended to the ~1200-line inline test module in lease_ledger.rs instead of credit_entry_tests.rs. | 8 |
| proptests-cover-new-entries | tests/lease_ledger_properties.rs generates WriteOff and DepositTransfer ops (including amounts above outstanding and reversals of them), and the INV-B3 balance and INV-B4 allocation properties still pass. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | The Op enum in crates/rentbook-core/tests/lease_ledger_properties.rs has WriteOff { amount, ended, reason_blank, day } (or equivalent) and DepositTransfer { amount, day } variants, and both op() and allocation_op() strategies produce them.<br>The strategy's amount range for the new ops reaches above the typical outstanding (e.g. up to 150_000 minor units) so rejected above-outstanding attempts occur, and the apply step asserts a rejected op leaves entries().len() unchanged.<br>After an accepted WriteOff/DepositTransfer the property asserts ledger.unallocated(id) == 0 at the moment of posting; it does NOT assert this after later reversals of the charges it paid.<br>`cargo test -p rentbook-core --test lease_ledger_properties` passes. | New Op variants are added but only to op(), not allocation_op(), so the allocation-consistency property never sees them.<br>The property asserts a WriteOff never holds Credit at any later step, which fails legitimately after a charge it paid is reversed. | 7 |

Healer hint: If allocation or INV-B4 tests fail, check that both side_of copies (allocation.rs and the proptest file) classify WriteOff/DepositTransfer as Credit and that the cap uses total_outstanding(), not balance().

</details>

### Phase 3 — Add the WriteOff use case to Billing

Technical ID: `write-off-use-case` · Billing · application · small

**Goal** — A Billing application use case writes off debt on a lease. It asks Leasing's terms query whether the lease is Ended, dates the WriteOff from the injected Clock, and saves the LeaseLedger, all inside the unit of work.

**Why** — The domain method needs a pre-checked Ended fact, and only the application layer may read Leasing's port to get it. This use case is the one caller of post_write_off this round. It is called from tests only; there is no UI yet.

**Changes**
- Add `pub fn write_off(terms: &dyn LeaseTermsQuery, ledgers: &mut dyn LeaseLedgerRepository, clock: &dyn Clock, lease_id: LeaseId, amount: Money, reason: &str) -> Result<LedgerEntryId, AppError>` in the new file billing/application/write_off.rs, following the shape of post_due_rent in rent_poster.rs.
- Call terms.lease_standing(lease_id); if it returns None, return AppError::LeaseNotFound(lease_id).
- Load the ledger with ledgers.get(lease_id); a lease with no ledger yet has nothing to write off, so return AppError::Billing(BillingError::NoOpenCharge).
- Call ledger.post_write_off(standing.ended, amount, reason, clock.today()) and save the ledger only on success. Emit no events.
- Re-export write_off from billing/application/mod.rs.
- Add unit tests in write_off.rs using in-memory test doubles for both ports and a FixedClock: inv_b9_write_off_use_case_rejected_on_active_lease, inv_b9_write_off_use_case_writes_off_full_outstanding_on_ended_lease (Outstanding becomes zero and the entry date is clock.today()), an unknown lease gives LeaseNotFound, and a rejected write-off leaves the stored ledger unchanged.

**Files / areas**
- `crates/rentbook-core/src/billing/application/write_off.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`

**How to verify**
- **Active lease rejected; Ended lease written off in full, dated today** — crates/rentbook-core/src/billing/application/write_off.rs has tests inv_b9_write_off_use_case_rejected_on_active_lease and inv_b9_write_off_use_case_writes_off_full_outstanding_on_ended_lease, and `cargo test -p rentbook-core inv_b9_write_off_use_case` passes.
- **Unknown lease, no ledger and domain rejections change nothing** — A test calls write_off with a LeaseId the LeaseTermsQuery double does not know and asserts Err(AppError::LeaseNotFound(that_id)).
- **Lease status comes only through LeaseTermsQuery (layer)** — `grep -n 'LeaseRepository\|leasing::domain\|LeaseStatus\|now_utc' crates/rentbook-core/src/billing/application/write_off.rs` returns no lines outside the #[cfg(test)] module.

**Done when** — billing::application::write_off rejects a WriteOff on an Active or unknown lease and posts a dated, fully allocated WriteOff on an Ended lease. This is shown by its unit tests in write_off.rs under the cargo gate. Every check under *How to verify* passes its bar.

**Depends on** — Add lease standing to the Leasing terms query, Add WriteOff and DepositTransfer entries to LeaseLedger

**Guards**
- g3: Billing reads lease status only through Leasing's LeaseTermsQuery port, never LeaseRepository or Lease. Returning AppError from an application use case matches RentPoster.
- g5: the WriteOff date comes from the injected &dyn Clock; callers run it inside InMemoryUnitOfWork::run; no events are emitted.
- g6: no unsafe code.
- g9: the INV-B9 use-case tests are named inv_b9_*; fixtures use invented data.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| inv-b9-use-case-acceptance | Derived from the acceptance criterion 'Write-off on an Active lease is rejected; on an Ended lease it clears it from Arrears': billing::application::write_off returns AppError::Billing(BillingError::LeaseNotEnded) for an Active lease and, for an Ended lease, posts a WriteOff dated clock.today() that brings total_outstanding to zero. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/src/billing/application/write_off.rs has tests inv_b9_write_off_use_case_rejected_on_active_lease and inv_b9_write_off_use_case_writes_off_full_outstanding_on_ended_lease, and `cargo test -p rentbook-core inv_b9_write_off_use_case` passes.<br>The Ended test uses a FixedClock whose date differs from every charge date, and asserts the new entry's date() == that FixedClock date and kind() == EntryKind::WriteOff.<br>The Ended test asserts the saved ledger (read back through the repository double, not the local variable) has total_outstanding() == 0 and credit() unchanged.<br>The reason passed to the use case is stored on the WriteOff entry's note (test asserts entry.note() == Some(reason)). | The test asserts on the in-memory ledger variable instead of re-reading it from the repository, so a missing ledgers.save() goes unnoticed.<br>The FixedClock date equals the charge date, so a use case that dates the WriteOff from the charge instead of clock.today() still passes. | 8 |
| rejection-leaves-store-unchanged | write_off maps an unknown lease to AppError::LeaseNotFound(lease_id) (the existing AppError variant), a lease with no ledger to AppError::Billing(BillingError::NoOpenCharge), and saves the ledger only when post_write_off succeeds. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | A test calls write_off with a LeaseId the LeaseTermsQuery double does not know and asserts Err(AppError::LeaseNotFound(that_id)).<br>A test calls write_off for an Ended lease that has no ledger and asserts Err(AppError::Billing(BillingError::NoOpenCharge)) and that the repository double still holds no ledger for it.<br>A test of a rejected write-off (Active lease, or amount above outstanding) asserts the stored ledger's entries().len() and allocations().len() are unchanged and the double recorded no save() call.<br>In write_off.rs, ledgers.save(...) appears only after the `?` on post_write_off. | The use case creates a fresh LeaseLedger with LeaseLedger::new when get() returns None (copying post_due_rent's unwrap_or_else) and saves it, leaving an empty ledger behind on a rejected write-off.<br>lease_standing is checked after loading and mutating the ledger, so an unknown lease still triggers a save. | 8 |
| port-only-lease-access | The application use case reads lease status only through Leasing's LeaseTermsQuery::lease_standing and the date only through &dyn Clock; it never touches LeaseRepository, Lease or LeaseStatus, and it is exposed from billing::application. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | `grep -n 'LeaseRepository\\|leasing::domain\\|LeaseStatus\\|now_utc' crates/rentbook-core/src/billing/application/write_off.rs` returns no lines outside the #[cfg(test)] module.<br>The signature is `pub fn write_off(terms: &dyn LeaseTermsQuery, ledgers: &mut dyn LeaseLedgerRepository, clock: &dyn Clock, lease_id: LeaseId, amount: Money, reason: &str) -> Result<LedgerEntryId, AppError>`, matching post_due_rent's parameter order.<br>crates/rentbook-core/src/billing/application/mod.rs has `mod write_off;` and `pub use write_off::write_off;`.<br>The test doubles in write_off.rs implement LeaseTermsQuery and LeaseLedgerRepository directly (no InMemoryUnitOfWork needed) and implement every trait method, including leases_to_post. | The use case takes `&dyn LeaseRepository` and calls lease.status() itself, breaking the query-port rule.<br>The use case passes `true` for lease_ended after checking standing.is_some(), ignoring the ended flag. | 8 |

Healer hint: If the Active-lease test passes but the stored ledger changed, move ledgers.save() after the post_write_off `?` and do not create a ledger when get() returns None.

</details>

### Phase 4 — Add listing every LeaseLedger to the ledger repository

Technical ID: `ledger-repository-listing` · Billing · application · small

**Goal** — LeaseLedgerRepository can list every LeaseLedger, including ledgers staged in the current unit of work, so a read across all leases (Arrears) is possible.

**Why** — Arrears has to look at every lease at once, but the repository today offers only get and save. Adding a required trait method means all three existing implementations (the unit-of-work Transaction, the Stage, and the last_posted_rent_period test double) must gain it in the same change, or the crate will not compile. That is why the port and its in-memory adapters go in one small phase. unit_of_work.rs is the shared in-memory adapter host for both modules, not Billing-owned code.

**Changes**
- Add `fn all(&self) -> Vec<LeaseLedger>;` to LeaseLedgerRepository in ports.rs, documented as ordered by LeaseId.
- Implement it for Transaction and for Stage<'_, LeaseLedger> in unit_of_work.rs, reusing Stage::values so staged saves are included and the result is in LeaseId order.
- Implement it on the Ledgers test double in last_posted_rent_period.rs.
- Add a unit test in unit_of_work.rs, mirroring leases_on_unit_includes_staged_leases_and_excludes_staged_removals: inside a command, all() returns committed ledgers plus ledgers saved earlier in the same command, with a staged ledger replacing its committed version.

**Files / areas**
- `crates/rentbook-core/src/billing/application/ports.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-core/src/billing/application/last_posted_rent_period.rs`

**How to verify**
- **all() sees staged saves and returns LeaseId order** — Stage<'_, LeaseLedger>::all in crates/rentbook-core/src/application/unit_of_work.rs returns self.values() (the existing BTreeMap merge), and Transaction's impl delegates to self.ledgers.
- **All implementers updated; no ambiguous all() calls** — `grep -rn 'impl LeaseLedgerRepository' crates/rentbook-core` lists exactly the three implementers, and each has an fn all.
- **Port stays a Billing application port (layer)** — crates/rentbook-core/src/billing/application/ports.rs declares `fn all(&self) -> Vec<LeaseLedger>;` with a doc comment saying the result is ordered by LeaseId and includes ledgers staged in the current unit of work.

**Done when** — LeaseLedgerRepository::all lists every LeaseLedger in LeaseId order, including ones staged in the current unit of work. This is shown by the new unit_of_work.rs test under the cargo gate. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: the port stays in billing/application; the unit of work implements it, and no Billing aggregate loads a Leasing aggregate.
- g5: no time or events involved; staged reads keep the unit of work's all-or-nothing behaviour.
- g6: no unsafe code.
- g9: no invariant is introduced; the existing test naming is kept.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| staged-ledgers-in-leaseid-order | Inside a unit-of-work command, LeaseLedgerRepository::all returns every committed ledger plus ledgers saved earlier in the same command, a staged save replacing its committed version, ordered by LeaseId. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | Stage<'_, LeaseLedger>::all in crates/rentbook-core/src/application/unit_of_work.rs returns self.values() (the existing BTreeMap merge), and Transaction's impl delegates to self.ledgers.<br>A new test in unit_of_work.rs, mirroring leases_on_unit_includes_staged_leases_and_excludes_staged_removals, seeds ledgers for LeaseIds 1 and 3, saves a new ledger for LeaseId 2 and a changed ledger for LeaseId 3 inside uow.run, and asserts all() yields lease ids [1, 2, 3] and that ledger 3 is the staged version (e.g. its entries().len() differs from the committed one).<br>The test also asserts that after a command that returns Err, a later all() does not include the ledger staged in the failed command. | all() is implemented as `self.committed.values().cloned().collect()`, so ledgers saved earlier in the same command (e.g. by post_due_rent) are missing from Arrears.<br>The test only checks the count of ledgers, so a stale committed version of ledger 3 passes. | 8 |
| every-implementer-compiles-unambiguously | Every LeaseLedgerRepository implementer (Transaction, Stage<'_, LeaseLedger>, and the Ledgers double in last_posted_rent_period.rs) implements all(), and existing callers of LeaseRepository::all on Transaction still compile now that Transaction has two all() methods. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | `grep -rn 'impl LeaseLedgerRepository' crates/rentbook-core` lists exactly the three implementers, and each has an fn all.<br>The existing `tx.all()` call in unit_of_work.rs's leases_on_unit_includes_staged_leases_and_excludes_staged_removals test is disambiguated (e.g. `LeaseRepository::all(tx)`), and the new ledger test calls `LeaseLedgerRepository::all(tx)`.<br>The Ledgers double in crates/rentbook-core/src/billing/application/last_posted_rent_period.rs returns ledgers sorted by LeaseId (it stores a HashMap, so it must sort or switch to a BTreeMap).<br>`cargo clippy --workspace --all-targets -- -D warnings` passes (the guard g8 command). | The trait gains all() but the existing `tx.all()` in the unit_of_work test is left as is and fails with E0034 'multiple applicable items in scope'.<br>The HashMap-backed test double returns ledgers in hash order, contradicting the documented LeaseId ordering. | 8 |
| port-owned-by-billing-application | The listing capability is a method on Billing's own LeaseLedgerRepository in billing/application/ports.rs, documented as LeaseId-ordered; it returns LeaseLedger values only and adds no Leasing type, filter parameter or Clock. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/src/billing/application/ports.rs declares `fn all(&self) -> Vec<LeaseLedger>;` with a doc comment saying the result is ordered by LeaseId and includes ledgers staged in the current unit of work.<br>ports.rs imports nothing from crate::leasing.<br>No new public type or function is added outside ports.rs, unit_of_work.rs and last_posted_rent_period.rs (git diff --stat for the phase lists only those files). | The method is named leases() or returns Vec<LeaseId>, forcing Arrears to call get() per id and losing staged ledgers.<br>A separate LedgerListingQuery trait is added in Leasing or application/, splitting the port from its repository. | 7 |

Healer hint: If the build breaks with E0034 in unit_of_work.rs tests, qualify the existing `tx.all()` as `LeaseRepository::all(tx)`.

</details>

### Phase 5 — Add the Arrears query across all LeaseLedgers

Technical ID: `arrears-query` · Billing · application · medium

**Goal** — A Billing application query returns Arrears as of the injected Clock's today. It gives one row per lease that has at least one overdue charge (today > dueDate(period) and Outstanding > 0). Each row lists every overdue charge's RentPeriod, Outstanding and Aging days, with Credit as a separate field. The hand-computed acceptance fixture proves it.

**Why** — Arrears is the read-only view the user asked for: who owes what, and for how long. It is built on read from LeaseLedger.open_charges() and Leasing's dueDay, and is never stored. Its acceptance tests also cover the end-to-end cases for OpeningBalance 0 and for WriteOff.

**Changes**
- Add types `ArrearsRow { lease_id: LeaseId, overdue: Vec<OverdueCharge>, credit: Money }` and `OverdueCharge { charge_id: LedgerEntryId, period: RentPeriod, outstanding: Money, aging_days: i64 }` in billing/application/arrears.rs.
- Add `pub fn arrears(terms: &dyn LeaseTermsQuery, ledgers: &dyn LeaseLedgerRepository, clock: &dyn Clock) -> Result<Vec<ArrearsRow>, AppError>`. For each ledger from ledgers.all(), read dueDay via terms.lease_standing (None -> AppError::LeaseNotFound). For each entry of ledger.open_charges(), compute due = period.due_date(due_day)? and keep the charge only if today > due. Set aging_days = (today - due).whole_days(). Set credit = ledger.credit()?. Skip the lease if no charge is overdue. Rows are in LeaseId order and charges oldest-first.
- Do not net Credit against Outstanding. Do not classify charges again in this file; use only open_charges().
- Re-export arrears, ArrearsRow and OverdueCharge from billing/application/mod.rs.
- Add tests/arrears.rs, an integration test driven through InMemoryUnitOfWork like tests/leasing_use_cases.rs: (a) arrears_view_matches_hand_computed_fixture_ledger. Several leases with invented ILS data: charges, partial payments, an adjustment, an overpayment Credit, a reversal, and a charge not yet due. Expected rows, Outstanding and Aging days are written out by hand as literal constants, never computed by the code under test. (b) A lease that started 2 years ago with OpeningBalance 0 posts no past rent and is not listed; choose today and dueDay deliberately. (c) write_off on an Active lease is rejected; on an Ended lease, writing off the full Outstanding removes the lease from Arrears. (d) A DepositTransfer allocates only to open charges, is rejected above Outstanding, and the Arrears row reflects the reduced Outstanding.
- A ledger whose lease Leasing does not know is a data-integrity fault: arrears returns AppError::LeaseNotFound for the whole view (fail loudly, by the user's confirmation). Add a unit test in arrears.rs for it.
- Update GLOSSARY.md: add 'Arrears' and 'Aging days' terms.
- In acceptance test (d) use a fixed DepositTransfer amount and assert the exact expected Arrears row as a literal.

**Files / areas**
- `crates/rentbook-core/src/billing/application/arrears.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `crates/rentbook-core/tests/arrears.rs`
- `GLOSSARY.md`

**How to verify**
- **Arrears view matches hand-computed fixture ledger** — crates/rentbook-core/tests/arrears.rs has a test named arrears_view_matches_hand_computed_fixture_ledger, driven through InMemoryUnitOfWork like tests/leasing_use_cases.rs, and `cargo test -p rentbook-core --test arrears` passes.
- **Two-year-old lease with OpeningBalance 0 posts no past rent** — tests/arrears.rs has a test that drafts, signs and activates a lease whose term starts about 24 months before the FixedClock today, posts a zero OpeningBalance dated today on its LeaseLedger before post_due_rent runs, then runs post_due_rent and arrears in the same InMemoryUnitOfWork.
- **Write-off and DepositTransfer acceptance through Arrears** — tests/arrears.rs has a test whose name starts with inv_b9_ (e.g. inv_b9_full_write_off_removes_lease_from_arrears) that: calls write_off on an Active lease with overdue rent and asserts Err(AppError::Billing(BillingError::LeaseNotEnded)) and the lease still appears in arrears(); then ends the lease through the Leasing end_lease use case, writes off the full outstanding, and asserts the lease no longer appears in arrears().
- **Only strictly overdue charges, aging from dueDate** — A test (unit test in billing/application/arrears.rs or in tests/arrears.rs) has a charge whose due date equals today and asserts it is not listed, and a charge due yesterday listed with aging_days == 1.
- **Read-only query using ports only; unknown lease fails loudly (layer)** — The signature in crates/rentbook-core/src/billing/application/arrears.rs is `pub fn arrears(terms: &dyn LeaseTermsQuery, ledgers: &dyn LeaseLedgerRepository, clock: &dyn Clock) -> Result<Vec<ArrearsRow>, AppError>`.

**Done when** — billing::application::arrears returns the overdue-charge rows with Aging days and a separate Credit. This is shown by tests/arrears.rs, whose hand-computed fixture and the OpeningBalance-0, WriteOff and DepositTransfer acceptance tests all pass under the cargo gate. Every check under *How to verify* passes its bar.

**Depends on** — Add lease standing to the Leasing terms query, Add WriteOff and DepositTransfer entries to LeaseLedger, Add the WriteOff use case to Billing, Add listing every LeaseLedger to the ledger repository

**Guards**
- g3: dueDay comes only from Leasing's LeaseTermsQuery port; Arrears reads LeaseLedgers through Billing's own repository port and loads no Lease.
- g4: Outstanding and Credit stay Money in i64 minor units; aging_days is an i64 from whole_days(); no floats.
- g5: today comes from the injected &dyn Clock; the query only reads, so it emits no events and writes nothing.
- g6: no unsafe code.
- g9: the fixture uses invented data only, with literal expected constants; the WriteOff acceptance case keeps the inv_b9_ prefix (e.g. inv_b9_full_write_off_removes_lease_from_arrears).

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| arrears-fixture-hand-computed | Acceptance criterion verbatim: 'Arrears view matches hand-computed fixture ledger.' tests/arrears.rs compares the full Vec<ArrearsRow> returned by arrears() against expected rows written as literal constants, over a multi-lease fixture with every entry kind that affects outstanding. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/tests/arrears.rs has a test named arrears_view_matches_hand_computed_fixture_ledger, driven through InMemoryUnitOfWork like tests/leasing_use_cases.rs, and `cargo test -p rentbook-core --test arrears` passes.<br>The fixture has at least three leases and includes: a partly paid rent charge, a positive Adjustment charge, an overpayment leaving Credit on a lease that still has an older overdue charge or on a separate lease, a reversed payment, and a charge not yet due on the fixed today.<br>The expected value is a literal `vec![ArrearsRow { .. }]` with literal LeaseIds, RentPeriods, outstanding minor amounts and aging_days integers; the test's expected side never calls outstanding(), open_charges(), due_date() or date arithmetic.<br>The assertion is assert_eq! on the whole Vec (not per-field spot checks), so order, extra rows and extra charges are all checked.<br>For 10: a comment above each expected aging_days shows the hand calculation (e.g. '2026-03-10 - 2026-02-05 = 33'). | Expected aging days are computed in the test with `(today - period.due_date(5)?).whole_days()`, so a bug in the date math is mirrored in the expectation.<br>The fixture never includes a reversal or an Adjustment charge, so open_charges() bugs for those kinds are never exercised.<br>Only the first row is asserted, so an extra row for a fully paid lease goes unnoticed. | 8 |
| opening-balance-zero-posts-no-past-rent | Acceptance criterion verbatim: 'Adding a lease that started 2 years ago with an opening balance of ₪0 posts no past rent and shows no arrears.' Existing post_due_rent skips periods whose first day is before the ledger's tracking start; this test proves the end-to-end result in Arrears. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | tests/arrears.rs has a test that drafts, signs and activates a lease whose term starts about 24 months before the FixedClock today, posts a zero OpeningBalance dated today on its LeaseLedger before post_due_rent runs, then runs post_due_rent and arrears in the same InMemoryUnitOfWork.<br>The test asserts the ledger holds no RentCharge for any period whose first day is before the opening-balance date (count of EntryKind::RentCharge entries for those periods == 0).<br>The test asserts arrears() returns no row for that lease.<br>The chosen today and dueDay are commented to show why no charge posted on or after tracking start is overdue yet (e.g. today is the 1st and dueDay is 10, so the current period's charge is posted but not due). | The OpeningBalance is posted after post_due_rent has already run, so 24 past charges are posted and the test then only checks that a write-off or payment hides them.<br>today is chosen so the current period's due date has already passed, and the lease shows up in Arrears for a legitimately overdue current charge, making the test fail or forcing a wrong assertion. | 8 |
| writeoff-and-deposit-transfer-in-arrears | Acceptance criteria verbatim: 'Write-off on an Active lease is rejected; on an Ended lease it clears it from Arrears.' and 'A DepositTransfer allocates only to open charges and is rejected if it exceeds outstanding.' Both are shown end-to-end through arrears(). Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | tests/arrears.rs has a test whose name starts with inv_b9_ (e.g. inv_b9_full_write_off_removes_lease_from_arrears) that: calls write_off on an Active lease with overdue rent and asserts Err(AppError::Billing(BillingError::LeaseNotEnded)) and the lease still appears in arrears(); then ends the lease through the Leasing end_lease use case, writes off the full outstanding, and asserts the lease no longer appears in arrears().<br>A test posts a DepositTransfer on a ledger with one paid and two overdue charges for less than the outstanding, asserts the paid charge receives no new Allocation, and asserts the Arrears row shows the older overdue charge reduced (or removed) and the newer unchanged.<br>The same or another test asserts a DepositTransfer above the lease's total outstanding returns Err(BillingError::ExceedsOutstanding { .. }) and the Arrears row is unchanged.<br>After the write-off the test asserts the ledger's credit() is still zero, so the write-off left no Credit. | The write-off test ends the lease by constructing an Ended lease directly in the repository instead of using end_lease, so the Ended flag path from Leasing is not exercised.<br>The DepositTransfer test only checks the Arrears total and not which charge was paid, so allocation to an already-paid or newest charge passes. | 8 |
| overdue-boundary-and-aging | A charge is listed only when today > period.due_date(due_day) and its outstanding > 0; aging_days = (today - due).whole_days() as i64; charges are oldest-first within a row and rows are in LeaseId order; a lease with Credit but nothing overdue is not listed; Credit is a separate field never netted. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | A test (unit test in billing/application/arrears.rs or in tests/arrears.rs) has a charge whose due date equals today and asserts it is not listed, and a charge due yesterday listed with aging_days == 1.<br>Due dates are computed with RentPeriod::due_date(due_day) where due_day comes from LeaseStanding.due_day, not from the RentCharge entry's date field.<br>A positive OpeningBalance charge is aged from the month before tracking start (the period allocation.rs's sort_period gives it), and a positive Adjustment from the month of its date; the fixture or a unit test covers at least one of these with a literal expected aging_days.<br>A test asserts a lease with only Credit (overpaid, nothing overdue) is absent from arrears(), and a lease with Credit and an overdue charge shows that Credit in ArrearsRow.credit while the overdue outstanding is unreduced by it.<br>OverdueCharge.aging_days is i64 and the outstanding/credit fields are Money (no f64 anywhere in arrears.rs). | The filter uses `today >= due`, listing charges on their due date with aging 0.<br>Aging is computed from the RentCharge entry's date(), which equals the due date for posted rent but not for an Adjustment or OpeningBalance charge.<br>Credit is subtracted from the per-lease outstanding, hiding a lease that has both an overdue charge and Credit. | 8 |
| read-only-and-port-bound | arrears() lives in Billing's application layer, takes `&dyn LeaseLedgerRepository` (shared, not &mut), gets dueDay only via LeaseTermsQuery::lease_standing, reuses LeaseLedger::open_charges() instead of reclassifying entries, writes nothing, and returns AppError::LeaseNotFound (the existing AppError variant) for a ledger whose lease Leasing does not know. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the bar for acceptable. | The signature in crates/rentbook-core/src/billing/application/arrears.rs is `pub fn arrears(terms: &dyn LeaseTermsQuery, ledgers: &dyn LeaseLedgerRepository, clock: &dyn Clock) -> Result<Vec<ArrearsRow>, AppError>`.<br>`grep -n 'EntryKind\\|LeaseRepository\\|leasing::domain\\|\.save(' crates/rentbook-core/src/billing/application/arrears.rs` returns no lines outside its #[cfg(test)] module.<br>A unit test in arrears.rs has a ledger for a LeaseId the LeaseTermsQuery double returns None for, and asserts arrears() returns Err(AppError::LeaseNotFound(that_id)) for the whole view rather than skipping the lease.<br>billing/application/mod.rs re-exports arrears, ArrearsRow and OverdueCharge, and tests/arrears.rs imports them via rentbook_core::billing::application. | arrears() skips ledgers whose lease_standing is None, so a data-integrity fault silently drops a debtor from the view.<br>arrears.rs filters entries with `kind() == EntryKind::RentCharge`, missing positive Adjustment and OpeningBalance charges that open_charges() would include. | 8 |

Healer hint: If the hand-computed fixture disagrees, check the strict `today > due` boundary and that due dates use LeaseStanding.due_day with RentPeriod::due_date, not the entry's date.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| conflict: horizon-3 code location | Horizon 3 is committed as HEAD 6f7018e; working tree clean. | `crates/rentbook-core/src/billing/domain/allocation.rs` | Plan from 6f7018e. |
| conflict: criterion 8 | billing/application/rent_poster.rs:1 and leasing/application use cases already import crate::application::AppError; only domain modules are free of it. | `crates/rentbook-core/src/billing/application/rent_poster.rs` | Criterion reworded to domain modules only; use cases return AppError like RentPoster. |
| allocation: credit-side classification | side_of() allocation.rs:76-89 has a `_ => None` wildcard; new kinds would silently be neither side. | `crates/rentbook-core/src/billing/domain/allocation.rs` | Add explicit WriteOff/DepositTransfer => Credit arms (prefer exhaustive match); extend entries_are_classified_by_kind_and_sign test (:383-402). |
| allocation: settle leaves remainder as Credit | settle() allocation.rs:272-321 leaves leftover as Credit; no cap. All posts go through append_and_settle lease_ledger.rs:215-225. No lease-wide outstanding method exists. | `crates/rentbook-core/src/billing/domain/lease_ledger.rs` | post_write_off/post_deposit_transfer check amount>0, open charge exists, amount<=lease-wide outstanding before append_and_settle; add total_outstanding(). |
| allocation: reversal is generic | reverse() lease_ledger.rs:179-206 handles any non-Reversal kind, releases allocations, re-settles. Reversing a charge paid by WriteOff turns it into Credit (as for Payment, test at :1332). | `crates/rentbook-core/src/billing/domain/allocation.rs` | No change; document; proptest must not assert WriteOff never holds Credit after reversals. |
| EntryKind matches | EntryKind ledger_entry.rs:5-12; matches use wildcards: allocation.rs:78 side_of, :97 sort_period, tests/lease_ledger_properties.rs:162 local side_of copy. | `crates/rentbook-core/src/billing/domain/ledger_entry.rs` | Update side_of in allocation.rs and the test copy in lease_ledger_properties.rs:160-169. |
| allocation: charge period for Arrears | sort_period() allocation.rs:93-110 is private; charge classification private. | `crates/rentbook-core/src/billing/domain/allocation.rs` | Add a public LeaseLedger::open_charges() -> Vec<(LedgerEntryId, RentPeriod, Money)> reusing them; Arrears must not duplicate classification. |
| lease_ledger.rs size | 1501 lines: production 1-279, inline tests 282-1501 (~60 tests). allocation.rs 504. | `crates/rentbook-core/src/billing/domain/lease_ledger.rs` | Put new WriteOff/DepositTransfer unit tests in a separate test module file, not the inline block. |
| BillingError | errors.rs 35 lines; AppError wraps it via #[from]. | `crates/rentbook-core/src/billing/domain/errors.rs` | Add NonPositiveCredit-type, ExceedsOutstanding, NoOpenCharge, MissingWriteOffReason, LeaseNotEnded variants. |
| LeaseLedgerRepository | ports.rs:4-7 get/save only; impls: Transaction unit_of_work.rs:109-117, Stage unit_of_work.rs:190-198 (Stage::values merges staged :144-155), test double last_posted_rent_period.rs:31-39. | `crates/rentbook-core/src/billing/application/ports.rs` | Add fn all() -> Vec<LeaseLedger>; 3 impls; UoW test that staged ledgers appear (mirror :441). |
| LeaseTermsQuery | lease_terms_query.rs:19-23 only leases_to_post -> LeaseToPost{lease_id,currency,due_day,rents}; infallible; only impl RepositoryLeaseTerms :25-36; excludes Cancelled; test double Leases :70-97. | `crates/rentbook-core/src/leasing/application/lease_terms_query.rs` | Add a method returning a Leasing-owned DTO per lease (lease_id, due_day, is_ended or port-local enum), reading status()==Ended; tests for Active/Ended/Cancelled/unknown. |
| Lease status | cancel() lease.rs:129-141 sets Ended+Cancelled, actual_end None; LeaseStatus Draft/Signed/Active/Ended. | `crates/rentbook-core/src/leasing/domain/lease.rs` | Ended check reads status, not actual_end. |
| RentPeriod due date | RentPeriod::due_date(due_day) rent_period.rs:86-93; no aging/overdue helper. | `crates/rentbook-core/src/shared/rent_period.rs` | aging = (today - due_date).whole_days() as i64; no float. |
| use case pattern | post_due_rent(terms:&dyn LeaseTermsQuery, ledgers:&mut dyn LeaseLedgerRepository, clock:&dyn Clock)->Result<usize,AppError> rent_poster.rs:11-34; run in uow.run(/tx/{tx.parts()...}); re-exported billing/application/mod.rs:7-9. | `crates/rentbook-core/src/billing/application/rent_poster.rs` | New billing/application/write_off.rs and arrears.rs following this shape. |
| INV-B4 proptest | tests/lease_ledger_properties.rs 371 lines: enum Op :10-17, strategies :31-57, apply :63-112, checks :130-270, two proptests :327 :355. | `crates/rentbook-core/tests/lease_ledger_properties.rs` | Add WriteOff/DepositTransfer ops incl. above-outstanding amounts; update local side_of. |
| test locations | Integration tests in crates/rentbook-core/tests/ (leasing_use_cases.rs 79 lines is the UoW end-to-end example); Setup helper rent_poster.rs:78-121. | `crates/rentbook-core/tests` | Put Arrears fixture + ACs in new tests/arrears.rs with literal expected rows. |
| needs: OB 0 AC | present: rent_poster.rs:177-188 covers posting, not Arrears. | `crates/rentbook-core/src/billing/application/rent_poster.rs` | AC test adds an Arrears assertion, choosing today/dueDay deliberately. |
| needs: positive OB period | present: settled in code allocation.rs:91-110 and decisions; blockers.md still lists it open. | `docs/roadmaps/rentbook/blockers.md` | Mark blocker resolved at PLAN output. |
| needs: outstanding read API | present: outstanding(charge), unallocated, credit(), balance() lease_ledger.rs:49-71; missing: open charges with periods, lease-wide outstanding. | `crates/rentbook-core/src/billing/domain/lease_ledger.rs` | Add in the WriteOff/DepositTransfer phase. |
| needs: lease-status/dueDay port | missing. | `crates/rentbook-core/src/leasing/application/lease_terms_query.rs` | Leasing-side phase before WriteOff use case and Arrears. |
| needs: ledger enumeration | missing. | `crates/rentbook-core/src/application/unit_of_work.rs` | Add before Arrears. |
| needs: Clock | present: shared/clock.rs Clock + FixedClock. | `crates/rentbook-core/src/shared/clock.rs` | Reuse. |
| needs: entry fields | present: LedgerEntry.note Option<String> ledger_entry.rs:21. | `crates/rentbook-core/src/billing/domain/ledger_entry.rs` | Store WriteOff reason in note; reject blank via trim like add_adjustment :165. |
| guard g3 | Billing reads Leasing only via RepositoryLeaseTerms. | `crates/rentbook-core/src/leasing/application/lease_terms_query.rs` | WriteOff use case and Arrears take &dyn LeaseTermsQuery; post_write_off takes a pre-checked fact, never a Lease. |
| guard g4 | Money i64 minor units, checked math. | `crates/rentbook-core/src/shared/money.rs` | checked_add/sub for sums; i64 aging days. |
| guard g5 | Time from &dyn Clock. | `crates/rentbook-core/src/shared/clock.rs` | WriteOff dated clock.today(); runs in uow.run; no events. |
| guard g6/g7/g8 | deps only thiserror+time; forbid(unsafe). | `crates/rentbook-core/Cargo.toml` | No deps; full cargo gate per phase. |
| guard g9 | inv_b4_/inv_b10_ naming; proptests in tests/*_properties.rs. | `crates/rentbook-core/tests/lease_ledger_properties.rs` | inv_b9_* tests; extend INV-B3/B4 proptests. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | The UI must never compute balances or touch keys; domain logic (incl. outstanding/credit/arrears) stays in the Rust core, not TypeScript. | always | docs/adr/0001-tauri-rust-core.md | all (repo-wide) |
| g2 | No scheduled lease-expiry job; Active leases past term.end stay Active (Holdover) and RentPoster keeps billing them through today. | always | docs/adr/0002-leases-never-end-automatically.md | all (repo-wide) |
| g3 | Layering ui -> IPC -> commands -> application -> domain; cross-module references by ID only, no aggregate loads another module's aggregate, other modules' data read only through provider-owned query ports. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 1, 2, 3, 4, 5 |
| g4 | Money is integer minor units plus a currency code, no floats anywhere; dates cross IPC as ISO dates. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5, §11 | 2, 5 |
| g5 | Domain events are in-process and synchronous inside the command's transaction; a handler failure rolls back the whole command; time comes from an injected Clock. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 (D10) | 1, 2, 3, 4, 5 |
| g6 | #![forbid(unsafe_code)] — no unsafe code anywhere in rentbook-core. | on compile | crates/rentbook-core/src/lib.rs | 1, 2, 3, 4, 5 |
| g7 | time has default-features = false (no OffsetDateTime::now_utc); normal deps are only thiserror 2 and time 0.3; proptest 1 and time macros are dev-only. | on build | crates/rentbook-core/Cargo.toml | all (repo-wide) |
| g8 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check must pass on a clean checkout; no Tauri, SQLite, network or crypto deps in rentbook-core. | always | docs/roadmaps/rentbook/vision.md | all (repo-wide) |
| g9 | Every in-scope invariant has a unit test whose name starts with its INV id (inv_b9_…), plus proptest properties; fixtures use invented data only. | always | docs/roadmaps/rentbook/decisions.md | 1, 2, 3, 4, 5 |
| g10 | Pushing to origin happens only when the user explicitly asks; no phase pushes. | always | docs/roadmaps/rentbook/decisions.md | all (repo-wide) |
| g11 | Tauri capabilities stay minimal: no shell, fs or http plugins in the webview; strict CSP, zero network calls (spec §5). | always | docs/adr/0001-tauri-rust-core.md | all (repo-wide) |

## Out of Scope

- DepositAccount aggregate (Hold, CarryIn, CarryOut, Deduction, Refund) and INV-B6: user confirmed ledger entry only.
- INV-B7 Document-evidence rules and Deduction kinds: no Documents module yet (Slice 3).
- INV-B8 pairing of Deduction with DepositTransfer: deferred with DepositAccount.
- Write-offs export / reports: Slice 3 reporting, no consumer yet.
- Holdovers, Expirations, Occupancy and Dashboard projections: separate read models.
- Manual allocation override: held back by the user in horizon 3.
- Tauri/IPC commands or UI: no app shell yet.
- Persistence (SQLite/SQLCipher): repositories stay in-memory.
- Domain events: no consumer yet.
- Guarantee-claim payments: need Documents/Guarantee.
- Re-posting a RentCharge for a reversed period, AllocationId, payer/note validation: still deferred from horizon 3.
- Late fees: spec says not modelled.
- Updating stale vision.md: a separate revise-vision activity.
- DepositTransfer application use case or caller — gate 2 (needed now): only the future Deduction creates it, and nothing this round calls it; the domain method is enough.
- DepositAccount aggregate (Hold/CarryIn/CarryOut/Deduction/Refund) and INV-B6 — gate 1 (asked for): the user confirmed a ledger entry only.
- INV-B7 Document-evidence rules and INV-B8 Deduction/DepositTransfer pairing — gate 1: no Documents module or DepositAccount yet (Slice 3).
- Bulk lease_standings() listing method on LeaseTermsQuery — gate 3 (speculative): a per-lease lease_standing serves both WriteOff and Arrears; a second listing method has no consumer.
- Dedicated LeaseEnded domain newtype instead of a bool fact — gate 4 (ceremony): one call site; a documented bool parameter carries the pre-checked fact.
- Splitting the existing ~1220-line inline test block in lease_ledger.rs — gate 2: new tests go in credit_entry_tests.rs, so the existing block does not grow; moving old tests blocks nothing this round.
- Stored or cached Arrears projection — gate 1: Outstanding and Credit are worked out on read; there is no persistence yet.
- Domain events for WriteOff/DepositTransfer — gate 1: there is no consumer yet.
- Tauri/IPC command or UI for Arrears and WriteOff — gate 1: there is no app shell yet; called from tests only.
- Write-offs export/report — gate 1: Slice 3 reporting, no consumer yet.

## Success Criteria

- All of the following pass on a clean checkout under `cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`. (1) EntryKind gains WriteOff and DepositTransfer. Both are credit-side (negative signed amount), are allocated through the existing Allocation records oldest-first (RentPeriod, then LedgerEntryId), and are rejected with a BillingError when the amount is zero or negative, exceeds the lease's current outstanding, or there is no open charge. As a result they never leave unallocated Credit and INV-B4 holds. Both can be reversed by the existing Reversal path, which releases their allocations and reopens the charges. (2) WriteOff is rejected unless the lease is Ended and the reason is non-empty. Billing gets lease status only through a Leasing-owned read port (LeaseTermsQuery or a sibling), never by loading a Lease. There are unit tests named inv_b9_... for: rejected on an Active lease, rejected with an empty reason, rejected above outstanding, accepted on an Ended lease. (3) DepositTransfer tests show it allocates only to open charges on that lease and is rejected if it exceeds outstanding. (4) LeaseLedgerRepository gains a way to list every ledger. The in-memory implementation and the unit of work support it. (5) An Arrears view (a Billing application query) takes an injected `today` from the Clock and returns one row per lease that has at least one overdue charge (today > dueDate(period) and outstanding > 0). Each row lists every overdue charge with its RentPeriod, its outstanding (charge minus allocations, worked out on read), and aging days = today - dueDate(period), with dueDay read from Leasing through the query port. Credit is a separate field, not netted against outstanding. A lease whose outstanding is fully cleared by a WriteOff is not listed. (6) Acceptance tests pass: (a) 'Arrears view matches hand-computed fixture ledger': a fixture of several leases built from invented data (charges, partial payments, adjustments, an overpayment Credit, a reversal, a charge not yet due), with expected rows and aging days written out by hand as literal constants; (b) a lease that started 2 years ago with OpeningBalance 0 posts no past rent and does not appear in Arrears; (c) a WriteOff on an Active lease is rejected; on an Ended lease, writing off the full outstanding removes it from Arrears; (d) a DepositTransfer allocates only to open charges and is rejected above outstanding. (7) Proptest properties cover the new entries: INV-B3 balance = sum of entries and INV-B4 still hold under random sequences that include WriteOff and DepositTransfer and their reversals. (8) No new normal dependencies, no floats, no unsafe code, and no module cycles: billing/domain and leasing/domain never import crate::application (application-layer use cases may return AppError, as RentPoster does).
- Add lease standing to the Leasing terms query: LeaseTermsQuery::lease_standing returns a LeaseStanding with the correct dueDay and Ended flag for Active, Ended, Cancelled, Draft/Signed and unknown leases. This is shown by new unit tests in lease_terms_query.rs, and the full cargo gate passes.
- Add WriteOff and DepositTransfer entries to LeaseLedger: LeaseLedger::post_write_off and post_deposit_transfer post capped, fully allocated credit-side entries, with open_charges()/total_outstanding() backing them. This is shown by the inv_b9_* and DepositTransfer tests in billing/domain/credit_entry_tests.rs and by the extended INV-B3/INV-B4 proptests, all passing under the cargo gate.
- Add the WriteOff use case to Billing: billing::application::write_off rejects a WriteOff on an Active or unknown lease and posts a dated, fully allocated WriteOff on an Ended lease. This is shown by its unit tests in write_off.rs under the cargo gate.
- Add listing every LeaseLedger to the ledger repository: LeaseLedgerRepository::all lists every LeaseLedger in LeaseId order, including ones staged in the current unit of work. This is shown by the new unit_of_work.rs test under the cargo gate.
- Add the Arrears query across all LeaseLedgers: billing::application::arrears returns the overdue-charge rows with Aging days and a separate Credit. This is shown by tests/arrears.rs, whose hand-computed fixture and the OpeningBalance-0, WriteOff and DepositTransfer acceptance tests all pass under the cargo gate.

## Alignment Preview

Accepted on the first preview, no redirect. One concern was raised: a ledger whose lease Leasing does not know would fail the whole arrears view. The user confirmed failing loudly, and phase 5 now tests it.

## Quality Gate

Full path, one gate iteration. The critic passed every dimension: 0 blockers, 0 majors, 11 minors. No verification call and no healer call. Four minors were fixed directly in the roadmap: explicit GLOSSARY.md change bullets in phases 2 and 5, a named INV-B9 proptest property, a literal expected row for the DepositTransfer acceptance test, and a rationale note on the shared unit-of-work file. Accepted debt (minor): phase 2 is the largest phase (8 files, two entry kinds plus read methods), but it is one cohesive deliverable; phase 4 ships the port and its in-memory adapters together because a new trait method won't compile without every implementer. Verdict: passed.

## Cost

7 Agent calls (memory brief, analysis, discovery, decomposition, preview concerns, rubrics, critic), against a budget of 9–11. Planning-brief, verification and healer calls were not needed. No stage overran.

## Full analysis

**Domain shape:** business — The work models landlord accounting rules (arrears, aging, writing off bad debt, applying a deposit to unpaid rent) with invariants INV-B4/B7/B9, inside the existing Billing bounded context.

| Term | Meaning |
|---|---|
| LeaseLedger | Billing's append-only aggregate of entries for one lease; balance = sum of entries. |
| Outstanding | For an open charge, the charge amount minus its Allocations; for a lease, the sum over its open charges; worked out on read. |
| Allocation | Append-only record tying a credit-side entry to a charge for an amount, applied oldest-first by RentPeriod then LedgerEntryId. |
| Credit | Unallocated remainder of credit-side entries, shown separately from outstanding. |
| Arrears | Read-only projection across all LeaseLedgers: per lease, each overdue charge's outstanding and aging days, with Credit separate. |
| Aging days | Whole days from a charge's dueDate(period) to today from the injected Clock. |
| WriteOff | Credit-side entry forgiving debt: only on an Ended lease, non-empty reason, amount <= outstanding, allocated oldest-first (INV-B9). |
| DepositTransfer | Credit-side entry moving deposit money onto unpaid rent: only to open charges, rejected above outstanding; a future Deduction creates it. |

**Assumptions**

- confirmed: DepositTransfer is a LeaseLedger credit-side entry only this round; no DepositAccount, Deduction, INV-B6/B7 documents or INV-B8 pairing.
- confirmed: Arrears lists every lease at once; the ledger store gains a way to list all ledgers.
- confirmed: the user pulls WriteOff (INV-B9) and the DepositTransfer ledger entry into this round despite horizon 3 deferring them to Slice 3.
- Arrears lives in Billing's application layer as a read-side query over LeaseLedgerRepository; plain Rust, no UI, Tauri command, persistence or caching. Outstanding and Credit are worked out on read.
- Billing gets lease status (for INV-B9) and dueDay (for aging) only through a Leasing-owned read port (extend LeaseTermsQuery or add a sibling), with module-local errors. The WriteOff domain method takes a pre-checked 'lease is Ended' fact so LeaseLedger never loads a Lease.
- 'Ended' for INV-B9 means LeaseStatus::Ended with any endReason, including Renewed and Cancelled.
- WriteOff and DepositTransfer are capped at outstanding and allocated in full, so never leave Credit; they take part in Reversal exactly as Payment does.
- DepositTransfer is a LeaseLedger domain method only, with no application use case or caller this round; the future Deduction calls it.
- WriteOff gets an application use case (needs the lease-status port); it is called from tests only, no UI.
- Arrears lists only overdue charges (today > dueDate(period), outstanding > 0), per the spec glossary 'Arrears = overdue outstanding balance'; aging days = today - dueDate. A positive OpeningBalance ages from its own RentPeriod; an Adjustment charge from the RentPeriod of its date.
- Credit is reported as a separate field on each listed row; a lease with Credit but nothing overdue is not listed.
- A lease with no LeaseLedger yet does not appear in Arrears.
- Fixtures use invented data in ILS minor units; new invariant tests are named with their INV id.
- No events are emitted (no consumer yet).
- A later reversal of a charge that a WriteOff or DepositTransfer paid may turn that amount into Credit or payment of another charge, as with Payment; INV-B4 still holds.
- confirmed: Arrears lists only overdue charges; aging = today - dueDate; a lease with Credit but nothing overdue is not listed.
- confirmed: 'Ended' for INV-B9 includes Renewed and Cancelled.
- confirmed: DepositTransfer gets no caller this round.
- confirmed: a ledger with no matching lease makes Arrears fail with LeaseNotFound, tested.
- confirmed: reversing a charge paid by a WriteOff can turn that amount into Credit.
- confirmed: the horizon-1 positive OpeningBalance blocker is marked resolved.

**Risks**

- Conflict with a recorded deferral: horizon 3 deferred DepositTransfer/WriteOff to Slice 3; the user explicitly pulled them in. INV-B7 document rules and INV-B8 pairing stay deferred.
- DepositTransfer without a DepositAccount is a half-feature: nothing stops a caller crediting deposit money never held, so INV-B6 cannot be checked. Document it as 'only the future Deduction creates this' and expose no use case.
- Layering guard g3: WriteOff's Ended check and aging dueDay need Leasing data; billing/ must not reach into Lease or LeaseRepository. LeaseTermsQuery today exposes only leases_to_post.
- The hand-computed fixture criterion is met trivially if expected values come from the code under test; expected rows must be literal constants.
- Horizon 3's settle path may assume the credit entry is a Payment or leave remainder as Credit; WriteOff/DepositTransfer must reject over-outstanding amounts up front, and their reversal must keep INV-B4.
- Open horizon-1 blocker on the positive OpeningBalance period is taken as settled by the horizon-3 decision; if not true in code, aging for opening balances may be wrong.
- Enumerating ledgers adds a method every LeaseLedgerRepository implementation and InMemoryUnitOfWork staging must support.
- INV-B9 'never exceeds outstanding' is taken as lease-wide total outstanding.
