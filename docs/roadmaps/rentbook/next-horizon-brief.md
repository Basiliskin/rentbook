# Next-horizon brief — for horizon 7 (written by horizon 6 planning, 2026-12-06)

## Recommended scope

The next horizon should finish the persistence slice that horizon 6 started, along the lines the user has already fixed: allocations stored as rows, LeaseLedger rebuilt through a restore constructor, and the shared unit-of-work interface, its contract suite and the SQLite unit of work all ending up with the SQLite side in crates/rentbook-store. That is about four phases: the LeaseLedger restore constructor with inv_b* rejection tests; the SQLite ledger repository (migration 3, billing_* tables, append-only save, the one_rent_charge_per_period backstop); the shared unit-of-work interface in rentbook-core, with InMemoryUnitOfWork passing the reusable contract suite; and the SQLite unit of work on UnlockedVault's connection, running that same suite, including a lease and ledger written together surviving lock and unlock. Before writing any phase, settle the interface-shape and suite-shipping decisions above against the as-built horizon-6 store code, because both SQLite phases depend on them. Leave out encrypted export/import, the Tauri app shell, other modules' tables (properties, expenses, documents, deposits), mapping backstop violations to domain errors, and any new business rules. Those stay out of scope until this slice is closed.

## Unknowns

- What constructor shape did horizon 6 actually give SqliteLeaseRepository: does it borrow &rusqlite::Connection plus a Currency? If so, can two repository views (lease and ledger) be built over one &rusqlite::Transaction, through Deref<Target=Connection>, and live together while both write inside one SQLite unit-of-work run?
- Can a UnitOfWork trait whose run is generic over the command, its error and its result still be called through the reusable contract suite, given that generic methods are not object-safe? Or does the suite need to be generic over a factory type rather than take a dyn UnitOfWork?
- If rentbook-core exposes the contract suite behind a dependency-free 'test-support' feature and rentbook-store turns it on only as a dev-dependency, does that feature stay out of normal (non-test) builds under the workspace's resolver setting?
- Does LeaseLedger's PartialEq cover entries, allocations and the derived balance, so that a save-then-load equality test proves a real round-trip? And do Option<String> note and payer values round-trip exactly, with None distinct from an empty string?
- SqliteLeaseLedgerRepository has no insert method. On the first save of a ledger, how should the billing_ledger header row (lease_id, currency) get created, and how should a later save tell 'new ledger' apart from 'stored prefix differs from the aggregate'?
- Does a staged remove (a Draft lease deleted together with its tenant and schedule rows) followed by a get inside the same SQLite transaction behave the same as in-memory Stage<Lease> merging (unit_of_work.rs:137-158)? Does it also behave the same for remove-after-insert within one run?
- Do the private ledger checks the restore constructor needs (lease_ledger.rs:296-348, allocation.rs:189-221) work as they are on a fully built entry list, or are they written step by step against a ledger being mutated, which would force restore to replay the parts one at a time?

## Decisions needed

- The form of the shared unit-of-work interface: a UnitOfWork trait with a generic run, or a transaction-only trait (an object-safe UnitOfWorkTx exposing parts()) with run as a matching inherent method on each implementation. Also, whether EventHandler keeps a parts()-style accessor or takes the two repositories directly.
- How the contract suite is shipped so rentbook-store can run it without breaking g1 or g7: a Cargo feature on rentbook-core, a macro, or a separate dev-only support crate.
- What the SQLite unit of work borrows: &mut UnlockedVault, or &mut rusqlite::Connection plus the installation Currency. And whether its repository views are rebuilt for each run over &Transaction or made generic over a connection-like type.
- The public parts types for LeaseLedger::restore (structs with public fields or constructor functions) and where restore rejections live: new BillingError variants or a dedicated restore error.
- How SqliteLeaseLedgerRepository::save handles a ledger seen for the first time (creating the header row) and how strictly it checks that the stored prefix matches: compare every row, or compare counts plus the last row.
- Phase order within the horizon. LeaseLedger restore and the shared unit-of-work interface do not depend on each other; the SQLite ledger repository and the SQLite unit of work do depend on earlier phases.

## Research before planning

- Read the as-built crates/rentbook-store from horizon 6: the SqliteLeaseRepository constructor and lifetimes, the mapping module layout, how the public store migration list is exposed (so migration 3 can be appended), and how rusqlite errors become LeaseRepositoryError::Storage(String).
- Read the as-built vault '*_with' setup and unlock variants and the opaque Migration type in rentbook-vault. Confirm that adding migration 3 to the store list needs no further vault change and that INV-S5 tests still cover the combined list.
- Re-read crates/rentbook-core/src/application/unit_of_work.rs in full: the EventHandler alias at :11, Transaction::parts at :78, Stage read-merge at :137-158, and the commit/rollback tests at ~:310-415. Their assertions become the contract suite.
- List every parts() call site (19), handler closure typed &mut Transaction<'_> and .run( call (32) again after horizon 6's fallible-port change, because line numbers in the discovery findings were taken before that change.
- Check the root Cargo.toml resolver version and rentbook-core/Cargo.toml [features]. Confirm that a 'test-support' feature keeps g1 intact (normal deps only thiserror and time).
- Check whether LeaseLedger, LedgerEntry and Allocation derive PartialEq/Debug/Clone, and list each private field restore must take, against lease_ledger.rs:17-24, ledger_entry.rs:17-53 and allocation.rs:9-45.
- Read the horizon-6 Lease::restore and the INV tests that ship with it, so LeaseLedger::restore follows the same parts-type and error conventions. That includes the ActualEndBeforeTermStart and renewed_from_id != id checks added after the preview concerns.
- Re-read the spec section on billing tables and indexes (docs/Rentbook — Personal Lease & Rent Manager.md, ~lines 460-473): the billing_entry column names, 'type', and one_rent_charge_per_period.

## Artifacts to inspect

- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/mod.rs
- crates/rentbook-core/src/application/error.rs
- crates/rentbook-core/src/billing/domain/lease_ledger.rs
- crates/rentbook-core/src/billing/domain/ledger_entry.rs
- crates/rentbook-core/src/billing/domain/allocation.rs
- crates/rentbook-core/src/billing/application/ports.rs
- crates/rentbook-core/src/billing/application/rent_poster.rs
- crates/rentbook-core/src/leasing/application/lease_activator.rs
- crates/rentbook-core/src/leasing/domain/lease.rs
- crates/rentbook-core/Cargo.toml
- crates/rentbook-core/tests/
- crates/rentbook-store/src/lease_repository.rs
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-vault/src/migrations/mod.rs
