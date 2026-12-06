# Decisions — Rentbook

- 2026-12-06 | horizon 1 | Git is local only and nothing is pushed to any remote — because the user requires the project to stay private
- 2026-12-06 | horizon 1 | Domain rules live in a separate `crates/rentbook-core` library crate that the Tauri app will depend on — because it keeps Tauri, SQLite and crypto out of the domain
- 2026-12-06 | horizon 1 | Repositories are in-memory until a later security round adds SQLCipher — because this round tests rules only
- 2026-12-06 | horizon 1 | A Signed lease can be Cancelled before term.start (Signed→Ended, reason Cancelled, no rent billed) — because tenants can back out after signing
- 2026-12-06 | horizon 1 | Every in-scope invariant gets a unit test named with its INV id, plus proptest properties — because the user set this quality bar
- 2026-12-06 | horizon 1 | Test fixtures use invented data only, never real tenants or amounts — because the user's data is private
- 2026-12-06 | horizon 1 | UI never computes balances or touches keys, Tauri capabilities stay minimal, and leases never auto-expire (ADR 0002) — because the user declared these ADR rules binding
- 2026-12-06 | horizon 2 | Pushing to origin is allowed, but only when the user explicitly asks; no planned phase pushes — supersedes the horizon 1 'Git is local only' decision, by the user's choice
- 2026-12-06 | horizon 2 | Leasing reads Billing data only through Billing-owned read ports (e.g. LastPostedRentPeriodQuery for ChangeRent) and Billing reads Leasing only through LeaseTermsQuery — because spec — see horizon-02 roadmap.md
- 2026-12-06 | horizon 2 | One in-memory unit of work spans Lease and LeaseLedger stores (stage clones, swap on commit, sync handlers before commit) — because it must map onto one SQLite transaction later (D10)
- 2026-12-06 | horizon 2 | Provider-owned ports return module-local errors; the shared AppError wraps them, so leasing/ and billing/ never import crate::application — because it avoids module cycles
- 2026-12-06 | horizon 2 | Only renewal activation ends a lease with endReason Renewed (actualEnd = day before renewal start, only while predecessor Active) — because a public renewal flag lets any caller misuse it
- 2026-12-06 | horizon 2 | RentPoster creates a lease's LeaseLedger on first post and bills from the first period starting on/after trackingStart, never before term.start — because it is the simplest path and matches spec §6.2
