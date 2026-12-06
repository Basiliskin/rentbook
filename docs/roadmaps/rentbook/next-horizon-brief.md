# Planning Brief — next horizon after horizon 02 (Slice 1, round 3)

Written at the end of horizon 02 planning (2026-12-06). For the planner of horizon 03: read it first, then re-check it against what horizon 02 actually built.

## Recommended scope

The next horizon should be the payment-allocation round the user asked for. It should first close the allocation-representation, payment-reversal, charge-reversal and positive-OpeningBalance-period blockers, in that order, as explicit recorded decisions (either a short decision phase or decisions settled with the user before planning). Then it should build on the horizon-02 ledger, RentPoster and unit of work: record a payment with default oldest-first allocation and an unallocated Credit remainder, credit auto-apply when RentPoster posts a new charge (Slice 1 AC 'Overpayment leaves a credit that auto-applies to the next posted charge'), reversal of a payment and of an allocated charge under the chosen cascade semantics, and the INV-B4 proptest from §14 over random charges, payments, reversals and credits. Keep it within 3-5 phases. Hold off on manual allocation override unless it falls out cheaply from the chosen model. Leave out DepositTransfer and WriteOff allocation (Slice 3), the Arrears and Holdovers projections, noticeDeadline/Expirations, persistence, crypto and UI. The Arrears view is the natural follow-on once outstanding per charge exists, but it should not be pulled in just because it now becomes possible.

## Unknowns
- Spec §6.2 gives credit-side entries an `allocations?` field, but it also says auto-applied credit is 'an allocation entry (append-only)'. LedgerEntry as built has neither. Can one model be both immutable and append-only while covering allocations fixed when a payment is recorded and allocations made later by auto-apply?
- When a payment is reversed, do auto-applied allocations that came from its leftover (written later, when new charges posted) also unwind? If they do, can the entries that came from that payment be found from the ledger alone? The current Reversal links only to reverses_entry_id.
- When a RentCharge that has allocations is reversed, does the allocated money go back to Credit, and is it then re-allocated straight away to other open charges, oldest first?
- A positive OpeningBalance is 'a charge (period = the period before trackingStart)', yet post_opening_balance takes no period and the entry has period None. Is the period derived when allocating, or stored on the entry? And is a negative OpeningBalance a credit-side entry that holds unallocated Credit?
- Does a negative Adjustment count as credit-side for allocation? The spec lists only Payment, DepositTransfer and WriteOff. Does a positive Adjustment count as an open charge that can be allocated to, and if so, with which period for oldest-first ordering?
- What is 'oldest period first' when two open charges share a period (OpeningBalance's derived period vs a RentCharge, or an Adjustment with no period), or when a charge has no period?
- Is a manual allocation override ('the user may override allocation manually when recording a payment') in scope for the payment-allocation round, and what does it validate: only open charges on the same lease, no over-allocation (INV-B4), any leftover going to Credit?
- Where does credit auto-apply run? Inside LeaseLedger::post_rent_charge (one aggregate method), or in RentPoster / an application handler reacting to RentPosted inside the same unit of work? Does it stay idempotent when the poster runs twice?
- Is 'outstanding per charge' (INV-B3) and 'unallocated Credit' computed from the entries every time, or kept as cached state on the aggregate that must stay consistent with the entries?
- Do PaymentRecorded and RentPosted events need to exist this round? The spec lists them and none are defined in billing yet. Does any synchronous handler need them, or would they be ceremony?

## Research before planning
- Read spec §6.2 (allocation, opening balance, INV-B3/B4, write-off, INV-B7/B8 DepositTransfer) and Slice 1 ACs 'Overpayment leaves a credit that auto-applies to the next posted charge' and 'Correction via reversal leaves full audit trail', side by side. List every contradiction about how allocations are represented and how they reverse.
- Read §14 Verification: the property test asks for 'balance = Σ entries and INV-B4 under random sequences of charges, payments, reversals and credits'. That fixes which operations the allocation model must support for the proptest to be writable.
- Read crates/rentbook-core/src/billing/domain/lease_ledger.rs and ledger_entry.rs as built: record_payment, add_adjustment, reverse (rejects reversing a Reversal, AlreadyReversed), append (rejects entries dated before OpeningBalance, id = len+1), and the private helpers such as is_reversed and has_rent_charge_for.
- Read how horizon 02 actually built RentPoster, LastPostedRentPeriodQuery and InMemoryUnitOfWork (billing/application/rent_poster.rs, billing/application/last_posted_rent_period.rs, application/unit_of_work.rs). Check whether RentPoster posts through LeaseLedger::post_rent_charge, and whether the unit of work's handler list can host a credit-auto-apply step, before choosing where auto-apply lives.
- Read crates/rentbook-core/tests/lease_ledger_properties.rs and tests/rent_poster_properties.rs. Can the existing generators be extended with payments, reversals and allocations for the INV-B4 proptest, or does it need a new strategy?
- Check docs/roadmaps/rentbook/decisions.md and discoveries.md (including the uncommitted discoveries.md edit) for anything horizon 02 decided or learned about ledger entries or the unit of work.

## Decisions needed
- Allocation representation: an immutable allocation list fixed on the credit-side entry when it is recorded, separate append-only Allocation entries or records that reference a source credit entry and a target charge, or a hybrid of the two.
- Reversal semantics for payments: whether reversing a payment cascades to later auto-applied allocations from its leftover, and how that cascade is written (compensating allocation records vs re-deriving from entries).
- Reversal semantics for charges: whether a reversed allocated RentCharge returns its allocations to Credit, and whether that freed Credit is re-applied automatically.
- Positive OpeningBalance as a charge: store a period on the OpeningBalance entry (a signature change to post_opening_balance and a migration of existing tests) or derive 'period before trackingStart' at allocation time.
- Which entry kinds take part in allocation as sources and as targets this round (Payment only, or Adjustment too). DepositTransfer and WriteOff stay out until Slice 3.
- Where credit auto-apply lives: inside the LeaseLedger aggregate when a charge is posted, or in an application-level step or handler in the same unit of work after RentPoster posts.
- Derived vs stored outstanding: whether open-charge and Credit amounts are recomputed from entries or kept as aggregate state checked against the entries.
- Whether manual allocation override is in this round's scope or deferred, given the user asked for payment allocation as the focus.

## Artifacts to inspect
- crates/rentbook-core/src/billing/domain/lease_ledger.rs
- crates/rentbook-core/src/billing/domain/ledger_entry.rs
- crates/rentbook-core/src/billing/domain/errors.rs
- crates/rentbook-core/src/billing/application/rent_poster.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/tests/lease_ledger_properties.rs
- crates/rentbook-core/tests/rent_poster_properties.rs
- docs/Rentbook — Personal Lease & Rent Manager.md (§6.2 Billing, §13 Slice 1 ACs, §14 Verification)
- docs/roadmaps/rentbook/blockers.md
- docs/roadmaps/rentbook/decisions.md
