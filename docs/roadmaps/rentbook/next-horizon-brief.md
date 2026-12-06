# Next-horizon brief — for horizon 6 (written by horizon 5 planning, 2026-12-06)

## Recommended scope

The next horizon should cover the SQLite LeaseRepository, the SQLite LeaseLedgerRepository and a SQLCipher-backed unit of work, all running on UnlockedVault's connection. That includes migration 0002 with the leasing_* and billing_* tables and the two backstop unique indexes, applied through the existing single run_migrations path. The SQLite unit of work should pass the same all-or-nothing, staged-read behaviour the InMemoryUnitOfWork tests prove, ideally through one shared contract test suite. Before it plans phases, it must settle two things in the core: whether the ports can fail, and how Lease and LeaseLedger are rebuilt from storage. Both are small, deliberate changes to rentbook-core that keep it free of SQLite; they are not adapter details. The horizon should hold off on encrypted export/import (and the deferred 'old export still opens' check), the Tauri app and IPC, using the blobs and backup subkeys, and the tables of other modules (properties_*, expenses_*, documents_*). It should start only once the vault horizon and horizon 4 are committed.

## Unknowns

- The core ports cannot report errors. LeaseRepository::get/save/remove/leases_on_unit/all and LeaseLedgerRepository::get/save/all return Option/()/Vec, and only insert returns Result<_, LeaseRepositoryError> (whose only variant is AlreadyExists). How will a SQLite adapter report an I/O, SQLCipher, constraint or decode failure? Will these ports become fallible, will the adapter buffer writes and report failures only at commit, or will it panic?
- Lease and LeaseLedger have no public rehydration constructors. Lease is built only through draft/draft_renewal plus transition methods, and LeaseLedger::new starts empty, with entries and allocations added only through post_*/record_payment/reverse. How can a stored aggregate be rebuilt exactly, including status, end_reason, actual_end, renewed_from_id, the rent-schedule history and the allocation records, without replaying commands or opening private fields?
- Does the stored ledger keep Allocation records (Applied and release_of, which point to other allocations by position index) as rows, or are they recomputed from entries on load? Does recomputing give byte-identical allocations for every past ledger?
- LedgerEntryId is assigned as entries.len()+1 per ledger. Is that per-ledger id meant to be the stored key (lease_id, entry_id)? Does an append-only table keep the numbering stable after reversals?
- Which status and entry-type text do the spec §11 backstop indexes need? The spec says status = 'ACTIVE' and type = 'RENT_CHARGE', but the Rust enums are LeaseStatus (which has a Display impl) and EntryKind::RentCharge. Is the stored text taken from Display, or from a separate, fixed mapping?
- How should one SQLite transaction map onto InMemoryUnitOfWork::run's semantics: stage, run the event handlers, then commit everything or nothing, with reads that see staged writes and removals? Can a rusqlite Transaction borrowed from UnlockedVault give that while handlers keep taking &mut Transaction<'_>, or does Transaction have to become a trait or a generic?
- How are Money (minor units + currency), RentPeriod, Date, DateRange and the rent schedule written as columns? None of these types has a FromStr or serde. Does the adapter re-check that each row's currency equals the installation currency in settings?
- Does the next horizon depend on the rentbook-vault work in this horizon (UnlockedVault lending &Connection/&mut Connection, the single run_migrations path, settings) being finished and committed? Is horizon 4 (arrears/write-off, currently uncommitted) committed first?

## Decisions needed

- Which crate the SQLite LeaseRepository, LeaseLedgerRepository and unit of work live in: rentbook-vault, a new adapter crate (for example rentbook-store) that depends on both rentbook-core and rentbook-vault, or a module the future Tauri crate owns. rentbook-core must stay free of SQLite (g1).
- Whether, and how, to change the core port traits so they can fail (Result-returning methods and a storage error variant in AppError), given that every use case and test calls them today.
- Load strategy for aggregates: persist state with new core rehydration constructors (from_parts/restore), or persist events and entries and replay them. This also decides whether allocations are stored or recomputed.
- Unit-of-work shape: turn Transaction/InMemoryUnitOfWork into a trait or generic that both the in-memory and SQLite versions implement, or give the SQLite version its own separate run() with the same semantics.
- Table layout and migration numbering for the leasing_* and billing_* tables (normalised rent schedule and entry rows versus serialised columns), including the fixed text mapping for status and entry kind that the backstop indexes rely on. Migrations are fix-forward only once real databases exist.
- How a backstop unique-index violation is reported: mapped to a domain/application error such as LeaseAlreadyActive or RentAlreadyPosted, or treated as an internal fault because the domain should have caught it first.

## Research before planning

- Read crates/rentbook-core/src/application/unit_of_work.rs end to end (Stage, Transaction::parts, run, and its tests). Its tests are the behaviour a SQLite unit of work must match. Decide whether they can become a shared contract test suite that runs against both implementations.
- Read leasing/domain/lease.rs, rent_schedule.rs and lease_status.rs, and billing/domain/lease_ledger.rs, ledger_entry.rs and allocation.rs. List every private field that a load from storage must restore, and every invariant check (INV-L*, INV-B*) a rebuild would bypass or repeat.
- Read every caller of the ports (leasing/application/use_cases.rs, lease_activator.rs, lease_terms_query.rs, billing/application/rent_poster.rs, arrears.rs, write_off.rs, last_posted_rent_period.rs, and tests/*.rs) to see what changing the port signatures would ripple into.
- Re-read spec §11 (Persistence Sketch: table prefixes, money as minor units + currency code, the backstop indexes, migrations on start and on restore) and §6.1 (LeaseOverlapPolicy as the real INV-L2 guard), so the tables and the domain rule stay consistent.
- Check the finished rentbook-vault API as committed (vault.rs UnlockedVault, database.rs run_migrations, migrations/0001_init.sql, error.rs VaultError) before designing anything that borrows its connection. The plan here may differ from what was actually built.
- Check docs/roadmaps/rentbook/decisions.md and blockers.md for what this horizon recorded: crypto/SQLCipher in rentbook-vault, the INV-S series, ActivityClock, and the deferred 'old export still opens' item. Check them as well for any earlier decision on where adapters live.
- Check rusqlite's Transaction/Savepoint API and partial-index support in the bundled SQLCipher version pinned in Cargo.lock.

## Artifacts to inspect

- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/error.rs
- crates/rentbook-core/src/leasing/application/ports.rs
- crates/rentbook-core/src/billing/application/ports.rs
- crates/rentbook-core/src/leasing/application/use_cases.rs
- crates/rentbook-core/src/leasing/application/lease_terms_query.rs
- crates/rentbook-core/src/billing/application/rent_poster.rs
- crates/rentbook-core/src/leasing/domain/lease.rs
- crates/rentbook-core/src/leasing/domain/rent_schedule.rs
- crates/rentbook-core/src/leasing/domain/lease_status.rs
- crates/rentbook-core/src/billing/domain/lease_ledger.rs
- crates/rentbook-core/src/billing/domain/ledger_entry.rs
- crates/rentbook-core/src/billing/domain/allocation.rs
- crates/rentbook-core/src/shared/money.rs
- crates/rentbook-core/tests
- crates/rentbook-vault/src/vault.rs
- crates/rentbook-vault/src/database.rs
- crates/rentbook-vault/src/migrations
- docs/Rentbook — Personal Lease & Rent Manager.md
- docs/roadmaps/rentbook/decisions.md
- docs/roadmaps/rentbook/blockers.md
