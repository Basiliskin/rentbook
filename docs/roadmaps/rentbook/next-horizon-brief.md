# Planning Brief — next horizon after horizon 01 (Slice 1, round 2)

Written at the end of horizon 01 planning (2026-12-06). It is for the planner of the next horizon. Read it first, then re-check it against the code that horizon 01 actually built.

## Recommended scope

Finish the Leasing side and the plumbing that joins the two modules:
- the INV-L2 overlap rule (LeaseOverlapPolicy plus effective_range);
- the LeaseRepository port with its in-memory adapter, and the Leasing use cases;
- the in-memory unit of work, with forced-failure and double-delivery tests;
- the renewal-activation transaction.

It may also add the LeaseTermsQuery port and an idempotent RentPoster, which includes the trackingStart cutoff and the INV-B2 proptest.

Hold back until the allocation-model and reversal-cascade decisions below are settled against the spec:
- payment allocation;
- Credit auto-apply;
- reversal cascading;
- the INV-B4 proptest;
- the Arrears/Holdovers projections.

Keep it to 3–5 phases. Do not pull in noticeDeadline, deposits, persistence, crypto or UI.

## Unknowns
- **Allocations.** Entries are immutable, so how are allocations represented? Spec §6.2 lists an `allocations?` field on credit-side entries, but it also calls auto-applied credit "an allocation entry (append-only)". The LedgerEntry built in horizon 01 has no allocations field. Are allocations a field fixed when the payment is recorded, separate records, or a mix?
- **Reversing a payment.** Does a payment reversal also undo the later auto-applied credit allocations that came from its leftover? Can every charge reopened this way be found from the ledger alone?
- **Reversing a charge.** When a RentCharge with allocations is reversed, do those allocations return to Credit, and is that written as new append-only entries?
- **Opening balance as a charge.** How does a positive OpeningBalance become an allocatable charge? The spec gives it the period before trackingStart, but `post_opening_balance(date, amount, note)` takes no period.
- **ChangeRent.** Where does ChangeRent get `first_unposted_period` without Leasing reading Billing?
- **Posting rent.** How does RentPoster list which leases to post? LeaseTermsQuery has no enumeration.
- **The trackingStart cutoff.** Where does trackingStart meet the raw `Lease.billable_periods`? What happens when the OpeningBalance date falls before term.start, or after some periods were already posted?
- **Unit of work.** Can the in-memory unit of work be truly all-or-nothing across two aggregates and two modules, without Rc<RefCell> sprawl? Will its shape still fit a SQLCipher transaction later?
- **Renewal events.** Does renewal activation need the spec's `LeaseRenewed` event, which horizon 01 never defined?

## Research before planning
- Read spec §6.1–§6.2 and §13 Slice 1 with the allocation, reversal and opening-balance paragraphs side by side. List every contradiction.
- Read the real LeaseLedger, LedgerEntry and Lease code and their signatures as built, not as planned.
- Run `cargo test --workspace` and `grep -rn 'inv_' crates/rentbook-core` to see which INV ids are already covered. INV-L2 and INV-B4 are expected to be the ones left.
- Read `crates/rentbook-core/tests/lease_ledger_properties.rs`. Can it be extended for INV-B2 and INV-B4?
- Read spec §11 and decision D10 (synchronous events in the same transaction) so the ports are shaped for SQLCipher.
- Check that new terms (Allocation, Credit, effective range, LeaseActivator) match `GLOSSARY.md` and ADR 0002.

## Decisions the next horizon must make
- **Allocation model:** a field on entries, separate append-only records, or a hybrid.
- **Payment reversal:** cascade automatically, or require explicit steps. Also how reversing an allocated RentCharge works.
- **Source of `first_unposted_period`:** an app-layer orchestrator, a Billing query port, or a different rule.
- **Unit-of-work shape:** staged copies or a change log; one UoW for both modules or one per module. Also whether activation then posting is one transaction or several.
- **Where lease enumeration lives** for RentPoster and the projections.
- **Overlap rule:** where LeaseOverlapPolicy and effective_range live, and which commands run them (sign only, or also draft, renew and activate).
- **Other Slice-1 work:** whether noticeDeadline, Properties/Units/Tenants and CSV import come back before the security round.

## Files to inspect
- `docs/Rentbook — Personal Lease & Rent Manager.md` (§5, §6.1, §6.2, §11, §13, D10, D23)
- `docs/adr/0002-leases-never-end-automatically.md`, `GLOSSARY.md`
- `crates/rentbook-core/src/billing/domain/{lease_ledger,ledger_entry,errors}.rs`
- `crates/rentbook-core/src/leasing/domain/{lease,rent_schedule,events}.rs`
- `crates/rentbook-core/src/shared/{money,clock}.rs`
- `crates/rentbook-core/tests/lease_ledger_properties.rs`
