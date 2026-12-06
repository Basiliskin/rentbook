# Decisions — Rentbook

- 2026-12-06 | horizon 1 | Git is local only and nothing is pushed to any remote — because the user requires the project to stay private
- 2026-12-06 | horizon 1 | Domain rules live in a separate `crates/rentbook-core` library crate that the Tauri app will depend on — because it keeps Tauri, SQLite and crypto out of the domain
- 2026-12-06 | horizon 1 | Repositories are in-memory until a later security round adds SQLCipher — because this round tests rules only
- 2026-12-06 | horizon 1 | A Signed lease can be Cancelled before term.start (Signed→Ended, reason Cancelled, no rent billed) — because tenants can back out after signing
- 2026-12-06 | horizon 1 | Every in-scope invariant gets a unit test named with its INV id, plus proptest properties — because the user set this quality bar
- 2026-12-06 | horizon 1 | Test fixtures use invented data only, never real tenants or amounts — because the user's data is private
- 2026-12-06 | horizon 1 | UI never computes balances or touches keys, Tauri capabilities stay minimal, and leases never auto-expire (ADR 0002) — because the user declared these ADR rules binding
