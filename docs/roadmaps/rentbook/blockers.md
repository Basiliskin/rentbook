# Blockers — Rentbook

- 2026-12-06 | horizon 1 | How are allocations represented on immutable entries (field on payment, separate records, or hybrid)? — see horizon-01 roadmap.md / next-horizon-brief.md — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 1 | Does reversing a payment also undo later auto-applied credit allocations from its leftover? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 1 | When an allocated RentCharge is reversed, do its allocations return to Credit as new append-only entries? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 1 | How does a positive OpeningBalance become an allocatable charge when post_opening_balance takes no period? — still open: RentPoster does not fill the period a positive opening balance — see horizon-01 roadmap.md
- 2026-12-06 | horizon 1 | Where does ChangeRent get first_unposted_period without Leasing reading Billing? — resolved: Billing-owned LastPostedRentPeriodQuery (billing/application)
- 2026-12-06 | horizon 1 | How does RentPoster list which leases to post (LeaseTermsQuery has no enumeration)? — resolved by decision 2026-12-06
- 2026-12-06 | horizon 1 | Where is the trackingStart cutoff applied to the raw Lease.billable_periods, and what if it falls before term.start? — resolved by decision 2026-12-06
- 2026-12-06 | horizon 1 | Can the in-memory unit of work be all-or-nothing across two aggregates and modules and still fit a SQLCipher transaction? — resolved by decision 2026-12-06 and horizon 2 add-unit-of-work (InMemoryUnitOfWork)
- 2026-12-06 | horizon 1 | Does renewal activation need the spec's LeaseRenewed event, which horizon 01 did not define? — resolved by decision 2026-12-06 and horizon 2 add-lease-activator-with-renewal (LeaseRenewed, activate_due_leases)
- 2026-12-06 | horizon 2 | How are allocations represented when auto-applied credit is 'an allocation entry (append-only)' but credit-side entries carry allocations? — open for horizon 3 — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 2 | Is a negative Adjustment credit-side, and is a positive Adjustment an allocatable charge, and with which period for oldest-first ordering? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 2 | How is 'oldest period first' ordered when two open charges share a period or a charge has no period? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 2 | Is manual allocation override in scope for the payment-allocation round, and what does it validate? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 2 | Does credit auto-apply run inside LeaseLedger::post_rent_charge or as a step in the same unit of work after RentPoster, and stay idempotent? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 2 | Are outstanding per charge and unallocated Credit derived from entries each time or cached on the aggregate? — resolved by decision 2026-12-06 (horizon 3)
- 2026-12-06 | horizon 2 | Do PaymentRecorded and RentPosted events need to exist, or would they be ceremony? — resolved by decision 2026-12-06 (horizon 3)
