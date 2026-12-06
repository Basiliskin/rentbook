# Blockers — Rentbook

- 2026-12-06 | horizon 1 | How are allocations represented on immutable entries (field on payment, separate records, or hybrid)? — see horizon-01 roadmap.md / next-horizon-brief.md
- 2026-12-06 | horizon 1 | Does reversing a payment also undo later auto-applied credit allocations from its leftover?
- 2026-12-06 | horizon 1 | When an allocated RentCharge is reversed, do its allocations return to Credit as new append-only entries?
- 2026-12-06 | horizon 1 | How does a positive OpeningBalance become an allocatable charge when post_opening_balance takes no period?
- 2026-12-06 | horizon 1 | Where does ChangeRent get first_unposted_period without Leasing reading Billing?
- 2026-12-06 | horizon 1 | How does RentPoster list which leases to post (LeaseTermsQuery has no enumeration)?
- 2026-12-06 | horizon 1 | Where is the trackingStart cutoff applied to the raw Lease.billable_periods, and what if it falls before term.start?
- 2026-12-06 | horizon 1 | Can the in-memory unit of work be all-or-nothing across two aggregates and modules and still fit a SQLCipher transaction?
- 2026-12-06 | horizon 1 | Does renewal activation need the spec's LeaseRenewed event, which horizon 01 did not define?
