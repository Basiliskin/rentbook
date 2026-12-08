# Horizon 10 — Data screens: properties, units, tenants and leases (Rentbook, Slice 1)

## 🎯 What are we trying to achieve?

Give the desktop app its first data screens. You can add and edit properties with their units, and add and edit tenants. Leases can be listed, drafted, signed and cancelled, and a draft is refused if its unit or a tenant is not on record. Unlocking the app now promotes signed leases to Active from their start date. All rules and dates are worked out in Rust; the screens only show data and send what you type.

## 🧠 Why does this change need to happen?

Horizons 1–9 built the lease and money rules, the encrypted SQLite store and an app that can only set up, unlock and lock. There is nowhere to record a property, a unit or a tenant: the core only knows bare unit and tenant numbers, and a lease draft accepts any number, even one that does not exist. Signed leases also never become Active in the app, because nothing runs the existing activation step after unlock, and the app has no notion of today's local date.

**At a glance**

- Phases: 7 (above the usual 3–5 because the user chose all three screens in one round)
- Complexity: High — new core module, two new stores in the shared transaction, session changes and three screens
- Main risk: the transaction interface, both stores and the shared contract test suite must all grow property and tenant storage together
- Target: g4 (cargo build/test/clippy -D warnings/fmt) and g14 (ui typecheck/test/build) green after every phase, plus one manual tauri:dev run with invented data
- Testing focus: INV-P1 and id-allocation tests, the shared unit-of-work contract suite run on both stores, Rust command tests over TempDir with a pinned date, Vitest screen tests with the IPC call mocked

## Order of work

```
Phase 1 — Add Properties module with units to the core
        ↓  (Phase 2 builds on: Add Properties module with units to the core)
Phase 2 — Add Tenant aggregate and lease existence checks
        ↓  (Phase 3 builds on: Add Properties module with units to the core, Add Tenant aggregate and lease existence checks)
Phase 3 — Store properties and tenants in SQLite
        ↓  (Phase 4 builds on: Store properties and tenants in SQLite)
Phase 4 — Add local date clock and unlock activation
        ↓  (Phase 5 builds on: Store properties and tenants in SQLite, Add local date clock and unlock activation)
Phase 5 — Add Properties screen with property and unit commands
        ↓  (Phase 6 builds on: Store properties and tenants in SQLite, Add local date clock and unlock activation, Add Properties screen with property and unit commands)
Phase 6 — Add Tenants screen with tenant commands
        ↓  (Phase 7 builds on: Add local date clock and unlock activation, Add Properties screen with property and unit commands, Add Tenants screen with tenant commands)
Phase 7 — Add Leases screen to draft, sign and cancel
```

```mermaid
graph TD
  properties_core["Add Properties module with units to the core (properties-core)"]
  tenant_and_draft_checks["Add Tenant aggregate and lease existence checks (tenant-and-draft-checks)"]
  unit_of_work_properties_tenants["Store properties and tenants in SQLite (unit-of-work-properties-tenants)"]
  app_date_clock_and_activation["Add local date clock and unlock activation (app-date-clock-and-activation)"]
  properties_screen["Add Properties screen with property and unit commands (properties-screen)"]
  tenants_screen["Add Tenants screen with tenant commands (tenants-screen)"]
  leases_screen["Add Leases screen to draft, sign and cancel (leases-screen)"]
  properties_core --> tenant_and_draft_checks
  properties_core --> unit_of_work_properties_tenants
  tenant_and_draft_checks --> unit_of_work_properties_tenants
  unit_of_work_properties_tenants --> app_date_clock_and_activation
  unit_of_work_properties_tenants --> properties_screen
  app_date_clock_and_activation --> properties_screen
  unit_of_work_properties_tenants --> tenants_screen
  app_date_clock_and_activation --> tenants_screen
  properties_screen --> tenants_screen
  app_date_clock_and_activation --> leases_screen
  properties_screen --> leases_screen
  tenants_screen --> leases_screen
```

## Implementation plan

### Phase 1 — Add Properties module with units to the core

Technical ID: `properties-core` · Properties · application · medium blast radius

**Goal** — rentbook-core gains a Properties module: a Property aggregate (an Address plus the Units inside it, each with a label and optional specs) whose unit labels are unique within the property (INV-P1). It also gains a PropertyRepository port that hands out the next property and unit ids, a read-only UnitLookup port that Leasing will use, and add/edit use cases for properties and units.

**Why** — Before a lease can check that its unit exists, and before a Properties screen can be built, the app needs a home for properties and units in the business-rules crate (rentbook-core). Today the core only knows a bare UnitId number, with no Property or Unit behind it. A port is a small Rust trait the core defines and the storage crate later implements. A 'restore path' (PropertyParts plus a restore constructor) is how storage rebuilds a saved Property while re-checking its rules. The guard codes g1–g14 in the notes are the repo rules listed in this roadmap's repoGuards section.

**Changes**

- Add PropertyId to the id struct list and to raw_conversions!(..) in shared/ids.rs, and re-export it from shared/mod.rs. Units keep using the existing UnitId.
- Declare `pub mod properties` in lib.rs, with properties/domain and properties/application submodules.
- In properties/domain, add an Address value object (non-empty free-text lines) and a Unit entity (UnitId, a non-empty label, and optional specs: beds, baths, area, notes). Store no occupancy on either.
- Add a Property aggregate (PropertyId, Address, Units) with add_unit, edit_unit and edit_address. Each refuses a duplicate unit label within the property with PropertiesError::DuplicateUnitLabel (INV-P1). Add a PropertyParts/restore path that re-checks INV-P1 so storage can rebuild a Property.
- Add PropertiesError (a module-local domain error) for empty address, empty unit label, duplicate unit label and unknown unit.
- In properties/application/ports.rs, add a PropertyRepository trait with get, insert, save, all, property_with_unit(UnitId), next_property_id() and next_unit_id(). next_* returns the highest committed or staged id + 1, and UnitIds are unique across all properties. It returns a module-local PropertyRepositoryError (NotFound/AlreadyExists/Storage).
- Add a UnitLookup trait (unit_exists(UnitId)) with a module-local UnitLookupError, plus an adapter RepositoryUnitLookup(&dyn PropertyRepository), so the lookup reads through the same transaction view the repository uses.
- Add use cases add_property, edit_property, add_unit and edit_unit over &mut dyn PropertyRepository. There is no delete.
- In application/error.rs, add AppError variants (Properties(PropertiesError), PropertyNotFound, UnitNotFound, PropertyAlreadyExists) plus From impls for PropertyRepositoryError and UnitLookupError. Leasing and billing keep not importing crate::application for these errors.
- Add tests: inv_p1_* (duplicate label refused on add, on edit and on restore), the specs round-trip, and use-case tests over a small test-only fake PropertyRepository, including next_unit_id staying unique across two properties.

**Files / areas**

- crates/rentbook-core/src/shared/ids.rs
- crates/rentbook-core/src/shared/mod.rs
- crates/rentbook-core/src/lib.rs
- crates/rentbook-core/src/properties/mod.rs
- crates/rentbook-core/src/properties/domain/ (mod.rs, property.rs, errors.rs)
- crates/rentbook-core/src/properties/application/ (mod.rs, ports.rs, unit_lookup.rs, use_cases.rs)
- crates/rentbook-core/src/application/error.rs
- crates/rentbook-core/tests/properties_use_cases.rs

**How to verify**

- **INV-P1 holds on every way into a Property** — `cargo test -p rentbook-core inv_p1` runs at least three tests (duplicate label on add_unit, on edit_unit, and on restore from PropertyParts) and all pass.
- **next_property_id / next_unit_id hand out unused ids** — crates/rentbook-core/tests/properties_use_cases.rs has a test that adds two properties with units through the use cases and asserts every UnitId in both is distinct.
- **Module-local port errors map onto AppError like the lease ones** — crates/rentbook-core/src/application/error.rs has `impl From<PropertyRepositoryError> for AppError` mapping NotFound, AlreadyExists and Storage to PropertyNotFound, PropertyAlreadyExists and Storage, in the same style as the existing `LeaseRepositoryError::AlreadyExists(id) => AppError::LeaseAlreadyExists(id)` arm.
- **Properties stays a pure domain/application module** — `grep -rn "rusqlite\|tauri\|serde" crates/rentbook-core/src/properties` returns nothing, and crates/rentbook-core/Cargo.toml [dependencies] still lists only thiserror and time.

**Done when** — A properties module in rentbook-core whose Property aggregate enforces INV-P1 (tested by inv_p1_* tests), with the PropertyRepository and UnitLookup ports and the add/edit property and unit use cases, all passing g4. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g1: only thiserror and time are used; no new dependency in crates/rentbook-core/Cargo.toml.
- g2: the new module lives in rentbook-core, which keeps #![forbid(unsafe_code)].
- g4: everything added is pub library API, or test-only under #[cfg(test)], so clippy -D warnings finds no unused pub(crate) item; fmt and tests run before commit.
- g8: Properties holds no SQL. Leasing will reference units by UnitId only.
- g10: the INV-P1 tests are named inv_p1_* and use invented fixtures.
- g12: commit titled 'Horizon 10 — … (Rentbook, Slice 1 …)', not pushed.

<details><summary>Reference — full rubric</summary>

#### INV-P1 holds on every way into a Property (`inv-p1-every-entry-path`, minScore 7)

No Property can exist with two units sharing a label: add_unit, edit_unit and restore all refuse it with PropertiesError::DuplicateUnitLabel. 10 = every path refused and tested, including renaming a unit to its own current label being allowed; 8 = all three paths refused and tested; below minScore = any path can produce a duplicate.

Pass criteria:
- `cargo test -p rentbook-core inv_p1` runs at least three tests (duplicate label on add_unit, on edit_unit, and on restore from PropertyParts) and all pass.
- In crates/rentbook-core/src/properties/domain/property.rs, the restore constructor calls the same duplicate-label check that add_unit uses (one shared function, not a second copy of the loop).
- A test shows edit_unit keeping a unit's own label (renaming unit 1 from 'A' to 'A') succeeds, while renaming it to another unit's label fails with DuplicateUnitLabel.
- A test shows an empty or whitespace-only unit label is refused with the empty-label PropertiesError variant, and an empty address is refused with the empty-address variant.

Failure examples:
- edit_unit compares the new label against every unit including the one being edited, so saving a unit without changing its label is wrongly refused.
- restore builds the Property straight from PropertyParts without re-checking labels, so a corrupted row set with two 'Apt 1' units loads silently.
- Label comparison treats 'Apt 1' and 'Apt 1 ' as different because the label is not trimmed before checking.

#### next_property_id / next_unit_id hand out unused ids (`id-allocation-unique-across-properties`, minScore 7)

PropertyRepository's next_property_id and next_unit_id return highest committed-or-staged id + 1, and UnitIds never repeat across different properties. 10 = tested for empty repo, across two properties and after a staged insert; 8 = tested across two properties; below minScore = unit ids are numbered per property.

Pass criteria:
- crates/rentbook-core/tests/properties_use_cases.rs has a test that adds two properties with units through the use cases and asserts every UnitId in both is distinct.
- A test asserts next_property_id() and next_unit_id() on an empty fake repository return id 1.
- The add_unit use case takes its UnitId from the repository's next_unit_id(), not from the count of units in the property (grep the use case body for `next_unit_id`).

Failure examples:
- next_unit_id is computed as property.units().len() + 1, so the first unit of every property is UnitId 1 and two leases on 'different' units collide.
- The fake repository used in tests computes ids from committed rows only, so the test passes but hides the staged-row case the real stores must handle.

#### Module-local port errors map onto AppError like the lease ones (`port-errors-and-apperror-mapping`, minScore 7)

PropertyRepositoryError and UnitLookupError are defined in properties/application and converted into AppError by From impls in application/error.rs, following the existing LeaseRepositoryError conversion. 10 = every variant mapped and unit-tested; 8 = all variants mapped, main ones tested; below minScore = a variant is lost or mapped to the wrong AppError.

Pass criteria:
- crates/rentbook-core/src/application/error.rs has `impl From<PropertyRepositoryError> for AppError` mapping NotFound, AlreadyExists and Storage to PropertyNotFound, PropertyAlreadyExists and Storage, in the same style as the existing `LeaseRepositoryError::AlreadyExists(id) => AppError::LeaseAlreadyExists(id)` arm.
- A unit test in error.rs asserts each PropertyRepositoryError variant converts to the expected AppError variant, and that a Storage message is kept unchanged.
- `AppError::Properties(PropertiesError::DuplicateUnitLabel ..)` is what the add_unit use case returns for a duplicate label (asserted in properties_use_cases.rs).

Failure examples:
- PropertyRepositoryError::NotFound(PropertyId) is mapped to AppError::Storage("not found"), so the screen later shows a storage failure for a missing property.
- UnitLookupError has no From impl, so the Leasing use case has to `.map_err` it by hand and loses the Storage message.

#### Properties stays a pure domain/application module (`properties-layer-boundary`, minScore 8)

The properties module is business rules only: no SQL, no Tauri, no new crate dependency, and the UnitLookup port exposes only UnitId-based questions so Leasing never needs Property or Unit types. 10 = all hold and RepositoryUnitLookup is a thin adapter with a test; 8 = all hold; below minScore = any leak.

Pass criteria:
- `grep -rn "rusqlite\|tauri\|serde" crates/rentbook-core/src/properties` returns nothing, and crates/rentbook-core/Cargo.toml [dependencies] still lists only thiserror and time.
- The UnitLookup trait's methods take and return only UnitId, bool and UnitLookupError (no Property, Unit or Address in its signatures).
- RepositoryUnitLookup wraps a `&dyn PropertyRepository` and is covered by a test where unit_exists returns true for a unit on a property in the fake repository and false for an invented id.
- PropertyId is added to the existing `raw_conversions!(LeaseId, UnitId, TenantId, LedgerEntryId);` line in crates/rentbook-core/src/shared/ids.rs rather than given hand-written from_raw/raw methods.

Failure examples:
- UnitLookup returns Option<Unit>, which forces Leasing to import properties::domain::Unit in the next phase.
- Unit stores an `occupied: bool` field 'for later', which the spec forbids and which would go stale against leases.

Healer hint: If an inv_p1 test fails on edit, exclude the unit being edited from the duplicate scan and route add/edit/restore through one shared label check.

</details>

### Phase 2 — Add Tenant aggregate and lease existence checks

Technical ID: `tenant-and-draft-checks` · Leasing · application · medium blast radius

**Goal** — Leasing gains a Tenant aggregate (displayName, phone, email, notes; no government ID) with a TenantRepository port (including next_id) and add/edit tenant use cases. draft_lease refuses a lease whose unit is not on record (checked through the Properties-owned UnitLookup port) or whose tenant is not on record (checked through TenantRepository), with typed errors.

**Why** — Today a lease can be drafted for any unit or tenant number, even one that does not exist. Tenants belong to the Leasing part of the business rules, so the Tenant aggregate and the existence checks live together in leasing/. The unit check goes through a narrow lookup trait so Leasing never reads Properties' internal types. A 'test stub' is a tiny fake lookup that knows a fixed set of ids, used only in tests.

**Changes**

- Add leasing/domain/tenant.rs: Tenant { TenantId, display_name (non-empty), phone, email, notes } with edit methods and a TenantParts/restore path. Add no government-ID field.
- Add LeasingError variants EmptyTenantName, UnknownUnit(UnitId) and UnknownTenant(TenantId).
- In leasing/application/ports.rs, add TenantRepository (get, insert, save, all, next_id) with a module-local TenantRepositoryError (NotFound/AlreadyExists/Storage), and add From<TenantRepositoryError> for AppError (TenantNotFound/TenantAlreadyExists/Storage).
- Add the add_tenant and edit_tenant use cases. There is no delete.
- Change the signature to draft_lease(leases: &mut dyn LeaseRepository, units: &dyn UnitLookup, tenants: &dyn TenantRepository, new: NewLease). Check every tenant id and the unit id before inserting. Import only crate::properties::application::UnitLookup, never properties::domain.
- Leave draft_renewal unchanged on purpose, and say so in a doc comment and in discoveries.md.
- Add test-support stubs (under the existing test-support feature or #[cfg(test)]) for a UnitLookup and a TenantRepository that know a given set of ids. Update every existing draft_lease caller in core tests and rent_poster.rs tests to pass them.
- Add tests: draft_lease refuses an unknown unit and an unknown tenant with the typed errors, and inserts nothing; add/edit tenant reject an empty display name. INV-L1..L6, overlap-on-sign and cancel-before-start tests still pass unchanged.

**Files / areas**

- crates/rentbook-core/src/leasing/domain/tenant.rs
- crates/rentbook-core/src/leasing/domain/mod.rs
- crates/rentbook-core/src/leasing/domain/errors.rs
- crates/rentbook-core/src/leasing/application/ports.rs
- crates/rentbook-core/src/leasing/application/use_cases.rs
- crates/rentbook-core/src/leasing/application/mod.rs
- crates/rentbook-core/src/application/error.rs
- crates/rentbook-core/src/application/contract.rs (test-support stubs)
- crates/rentbook-core/tests/ (leasing_use_cases.rs, arrears.rs, rent_poster_properties.rs)
- crates/rentbook-core/src/billing/application/rent_poster.rs (test module call sites)

**How to verify**

- **draft_lease refuses unknown unit or tenant and writes nothing** — A test calls draft_lease with an invented unit id unknown to the stub UnitLookup and asserts `Err(AppError::Leasing(LeasingError::UnknownUnit(..)))` and that the lease repository's all() is still empty afterwards.
- **Leasing reaches Properties only through UnitLookup** — `grep -rn "properties::domain" crates/rentbook-core/src/leasing` returns nothing.
- **Tenant aggregate validates its name and holds no government ID** — The Tenant struct in crates/rentbook-core/src/leasing/domain/tenant.rs has no field whose name contains `id_number`, `national`, `passport` or `government` (grep).
- **Stubs are usable from every caller and existing invariants still pass** — `cargo test -p rentbook-core --features test-support` and `cargo test --workspace` both pass.

**Done when** — draft_lease in rentbook-core refuses an unknown unit or tenant with LeasingError::UnknownUnit/UnknownTenant (each covered by a test), and the Tenant aggregate with TenantRepository and add/edit use cases exists, with g4 green. Every check under *How to verify* passes its bar.

**Depends on** — Add Properties module with units to the core

**Guards**

- g1: no new core dependency. Leasing depends on properties/application only through the UnitLookup trait.
- g2: rentbook-core keeps #![forbid(unsafe_code)].
- g4: test stubs are gated to test/test-support so no dead code reaches clippy -D warnings; all existing call sites are updated in this phase so the workspace builds.
- g8: Leasing references units by UnitId only, with no import of Properties' domain types.
- g10: existing INV-L tests are kept; the new refusal tests use invented ids.
- g12: commit titled per the Horizon 10 format, not pushed.

**Rollback** — Revert the commit; draft_lease returns to its old two-argument signature and the callers revert with it.

<details><summary>Reference — full rubric</summary>

#### draft_lease refuses unknown unit or tenant and writes nothing (`draft-refuses-unknown-refs-without-writing`, minScore 8)

draft_lease checks the unit through UnitLookup and every tenant id through TenantRepository before inserting, returning LeasingError::UnknownUnit / UnknownTenant and leaving the lease store untouched. 10 = unknown unit, unknown first tenant, unknown second-of-two tenant and storage-fault cases tested; 8 = unit and tenant refusals tested with no-insert check; below minScore = a refused draft leaves a row.

Pass criteria:
- A test calls draft_lease with an invented unit id unknown to the stub UnitLookup and asserts `Err(AppError::Leasing(LeasingError::UnknownUnit(..)))` and that the lease repository's all() is still empty afterwards.
- A test drafts a lease with two tenant ids where only the second is unknown and asserts UnknownTenant carrying that second id.
- In crates/rentbook-core/src/leasing/application/use_cases.rs, the unit and tenant checks appear before the `insert` call in draft_lease's body.
- A storage failure from the UnitLookup stub surfaces as AppError::Storage, not as UnknownUnit.

Failure examples:
- Only tenant_ids[0] is checked, so a lease naming one real tenant and one invented tenant is drafted.
- UnitLookupError::Storage is mapped to UnknownUnit, so a disk fault tells the user the unit does not exist.
- The checks run after the insert, relying on the unit-of-work rollback, so the bare-repository test sees a stored lease.

#### Leasing reaches Properties only through UnitLookup (`leasing-depends-on-port-only`, minScore 8)

Leasing code imports nothing from properties::domain; the only Properties dependency is the UnitLookup trait from properties::application. 10 = holds and draft_renewal's deliberate non-check is documented in its doc comment; 8 = import rule holds; below minScore = any properties::domain import in leasing.

Pass criteria:
- `grep -rn "properties::domain" crates/rentbook-core/src/leasing` returns nothing.
- `grep -rn "properties::" crates/rentbook-core/src/leasing` shows only imports of UnitLookup (and its error type).
- draft_renewal in use_cases.rs keeps its current parameter list and has a doc comment saying it does not re-check the unit or tenants and why.

Failure examples:
- draft_lease takes `&dyn PropertyRepository` and calls property_with_unit directly, coupling Leasing to the Properties repository.
- draft_renewal silently gains the new arguments too, breaking callers that were not meant to change in this phase.

#### Tenant aggregate validates its name and holds no government ID (`tenant-aggregate-minimal-pii`, minScore 7)

Tenant has exactly display_name, phone, email and notes besides its id; display_name must be non-empty on create, edit and restore. 10 = all three paths and whitespace-only names tested; 8 = create and edit tested; below minScore = an empty name can be saved.

Pass criteria:
- The Tenant struct in crates/rentbook-core/src/leasing/domain/tenant.rs has no field whose name contains `id_number`, `national`, `passport` or `government` (grep).
- Tests show add_tenant and edit_tenant with display name "" and "   " both fail with LeasingError::EmptyTenantName.
- A test shows restoring from TenantParts with an empty display name fails rather than producing a Tenant.
- edit_tenant on an id the TenantRepository does not hold returns AppError::TenantNotFound.

Failure examples:
- The name check uses `is_empty()` without trimming, so a name of three spaces is stored and shows as a blank row on the Tenants screen.
- TenantParts restore skips validation, so the SQLite store can load an invalid tenant later.

#### Stubs are usable from every caller and existing invariants still pass (`test-stubs-reachable-and-callers-updated`, minScore 7)

The UnitLookup and TenantRepository stubs are visible both to in-crate unit tests and to crates/rentbook-core/tests/*.rs integration tests, and every old draft_lease caller is updated without weakening the INV-L tests. 10 = `cargo test -p rentbook-core` alone passes and no INV-L test changed except its call site; 8 = workspace tests pass; below minScore = a caller or INV test removed.

Pass criteria:
- `cargo test -p rentbook-core --features test-support` and `cargo test --workspace` both pass.
- Integration tests crates/rentbook-core/tests/arrears.rs, leasing_use_cases.rs and rent_poster_properties.rs compile against the stubs (the stubs are `pub` behind the `test-support` feature, not only `#[cfg(test)]`).
- `git diff` on test files touched in this phase shows only the draft_lease call sites changing inside existing inv_l* tests, with their assertions unchanged.
- The stubs are not compiled into a release build: `cargo build -p rentbook-core` (no features) does not include them (they sit behind `#[cfg(any(test, feature = "test-support"))]`).

Failure examples:
- The stubs are put under `#[cfg(test)]` only, so the crate's own unit tests pass but crates/rentbook-core/tests/arrears.rs fails to compile because integration tests cannot see cfg(test) items.
- An INV-L overlap test is rewritten to draft on a different unit to dodge the new check, silently changing what it proves.

Healer hint: If core integration tests fail to compile, move the UnitLookup/TenantRepository stubs from #[cfg(test)] to the test-support-gated contract module and enable that feature for rentbook-core's own tests.

</details>

### Phase 3 — Store properties and tenants in SQLite

Technical ID: `unit-of-work-properties-tenants` · Persistence (shared unit of work and rentbook-store) · infrastructure · medium blast radius

**Goal** — The shared UnitOfWorkTransaction carries a PropertyRepository and a TenantRepository through separate accessors, and LeaseRepository gains next_id. Both InMemoryUnitOfWork and SqliteUnitOfWork implement them: SQLite through new store migrations 4 and 5 and SqlitePropertyRepository/SqliteTenantRepository. Both pass the extended shared contract suite.

**Why** — A unit of work is one all-or-nothing transaction that every write goes through. The project rule is one shared interface with an in-memory and a SQLite implementation, both proven by the same test suite, so the new repositories must be added to both at once. Without this, nothing the screens save would reach the encrypted database. Two code terms used here: the in-memory store's staging area (Stage) is today keyed only by lease id and becomes usable with any id type; and one new accessor lends out the lease store for writing and the property and tenant stores for reading at the same time, so a lease can be drafted inside one transaction.

**Changes**

- Make the in-memory Stage/apply generic over a key type K: Ord + Copy. Add property and tenant maps and stages to InMemoryUnitOfWork and its Transaction.
- Add PropertyRepository and TenantRepository to the UnitOfWorkTransaction supertraits, with separate accessors properties() and tenants(). Leave parts() and its 24 call sites unchanged. Add one disjoint-borrow accessor that returns the lease repository mutably alongside the property and tenant repositories read-only, so draft_lease can be called inside one run.
- Add next_id() to LeaseRepository (highest committed or staged id + 1) and implement it in the in-memory and SQLite lease repositories.
- Add migration 0004_properties.sql (properties_property and properties_unit, with UNIQUE(property_id, label) as an INV-P1 backstop and a unique unit id) and migration 0005_leasing_tenant.sql (leasing_tenant). Grow the migrations array. Add no SQL foreign key from leasing_lease.unit_id.
- Add SqlitePropertyRepository and SqliteTenantRepository following lease_repository.rs: a private Row struct, savepoint writes, existing mapping helpers, rebuilding through PropertyParts/TenantParts restore, next_* via MAX(id)+1, and module-local errors.
- Add the property and tenant repositories to SqliteTransaction and the delegation impls. Add BrokenProperties/BrokenTenants beside the existing broken-storage fakes.
- Extend UnitOfWorkHarness with committed_properties/committed_tenants and add contract cases: staged property/tenant writes are visible inside the run and rolled back on failure; duplicate insert gives AlreadyExists; next_id is unique across committed and staged rows for leases, properties, units and tenants; draft_lease inside one run sees a unit and tenant staged earlier in the same run. Run the suite against both harnesses.
- Pass `LeaseRepository::next_id` through `crates/rentbook-core/src/leasing/application/ports.rs`, which drops it today.
- Pass `LeaseRepository::next_id` through `crates/rentbook-core/src/application/unit_of_work.rs`, which drops it today.
- Pass `LeaseRepository::next_id` through `crates/rentbook-core/src/application/broken_storage.rs`, which drops it today.
- Pass `LeaseRepository::next_id` through `crates/rentbook-core/src/leasing/application/lease_terms_query.rs`, which drops it today.
- Pass `LeaseRepository::next_id` through `crates/rentbook-store/src/lease_repository.rs`, which drops it today.
- Pass `LeaseRepository::next_id` through `crates/rentbook-store/src/unit_of_work.rs`, which drops it today.

**Files / areas**

- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract.rs
- crates/rentbook-core/src/application/broken_storage.rs
- crates/rentbook-core/src/leasing/application/ports.rs (LeaseRepository::next_id)
- crates/rentbook-store/src/migrations/ (mod.rs, 0004_properties.sql, 0005_leasing_tenant.sql)
- crates/rentbook-store/src/ (property_repository.rs, tenant_repository.rs, lease_repository.rs, unit_of_work.rs, lib.rs)
- crates/rentbook-store/tests/ (unit_of_work_contract.rs, property_repository.rs, tenant_repository.rs)
- crates/rentbook-core/src/leasing/application/lease_terms_query.rs (Its test module has `impl LeaseRepository for Leases` (line 95); adding next_id() to LeaseRepository forces this fake to implement it or the crate's tests stop compiling.)
- crates/rentbook-store/tests/ledger_repository.rs (assert_billing_schema asserts `schema_versions(conn) == [1, 2, 3]` (line 184); migrations 4 and 5 make this fail unless the expected list is updated.)
- crates/rentbook-store/src/lease_repository.rs (Already in filesAffected; drops LeaseRepository::next_id today and must carry it (valueHops carries:false).)
- crates/rentbook-store/src/unit_of_work.rs (Already in filesAffected; drops LeaseRepository::next_id today and must carry it (valueHops carries:false).)

**How to verify**

- **New contract cases run against both unit-of-work implementations** — Each new `pub fn` contract case in crates/rentbook-core/src/application/contract.rs is also named in the `@cases` list inside `unit_of_work_contract!`.
- **next_id is unique across committed and staged rows in both stores** — A contract case inserts a lease, property, unit and tenant within one run and then asserts each next_id returns a value greater than the id just staged, on both harnesses.
- **Migrations 4 and 5 are appended and existing schema tests updated** — `git diff` shows crates/rentbook-store/src/migrations/0002_leasing.sql and 0003_billing.sql unchanged, and the array in migrations/mod.rs grows from `[Migration; 2]` to four entries with versions 4 and 5.
- **SQLite repositories rebuild aggregates through restore and keep errors typed** — crates/rentbook-store/tests/property_repository.rs saves a property with one unit having all specs set and one with none, reloads it, and asserts equality with the original.

**Done when** — InMemoryUnitOfWork and SqliteUnitOfWork both carry property and tenant repositories and pass the extended unit_of_work_contract suite (including next_id and same-run unit lookup cases), with g4 green. Every check under *How to verify* passes its bar.

**Depends on** — Add Properties module with units to the core, Add Tenant aggregate and lease existence checks

**Guards**

- g1: the core changes add no dependency; the SQL stays in rentbook-store.
- g2: both crates keep #![forbid(unsafe_code)].
- g3: no new external crate. If one is needed, it is pinned with '='.
- g4: each new pub(crate) mapping helper is called by a repository in this phase; the full workspace build/test/clippy/fmt pass.
- g8: only rentbook-store has tables and SQL; there is no cross-module foreign key, and references are by id.
- g9: new tables arrive as migrations 4 and 5 in rentbook_store::migrations(); the session open paths are unchanged and still pass migrations().
- g10: the INV-P1 SQL backstop is covered by an inv_p1_* store test; the fixtures are invented.
- g12: commit titled per the Horizon 10 format, not pushed.

**Rollback** — Revert the commit before any real profile has opened with migrations 4/5. A profile that has already been migrated would refuse the older binary (SchemaTooNew), so after release roll forward with a fix migration instead of reverting.

<details><summary>Reference — full rubric</summary>

#### New contract cases run against both unit-of-work implementations (`contract-cases-registered-and-run-twice`, minScore 8)

Every new unit-of-work contract case (staged property/tenant visibility and rollback, duplicate insert, next_id uniqueness, same-run draft_lease lookup) is listed in the unit_of_work_contract! macro and so runs for both InMemoryUnitOfWork and SqliteHarness. 10 = each case appears twice in test output and includes a staged-then-failed rollback for both stores; 8 = all listed cases pass for both; below minScore = a case function exists but is not in the macro list.

Pass criteria:
- Each new `pub fn` contract case in crates/rentbook-core/src/application/contract.rs is also named in the `@cases` list inside `unit_of_work_contract!`.
- `cargo test --workspace -- --list` shows every new case name once under rentbook-core (in-memory) and once under rentbook-store's unit_of_work_contract test.
- One case drafts a lease inside a single run after inserting its property, unit and tenant earlier in that same run, and the draft succeeds on both harnesses.
- One case inserts a property and a tenant then fails the command, and asserts committed_properties() and committed_tenants() are unchanged on both harnesses.

Failure examples:
- A new case is written in contract.rs but not added to the `@cases` list, so it compiles and never runs for either harness.
- The same-run draft case passes on InMemoryUnitOfWork but the SQLite lookup reads through a second connection view and does not see the staged unit.

#### next_id is unique across committed and staged rows in both stores (`next-id-counts-staged-rows`, minScore 8)

next_id for leases, properties, units and tenants returns max(committed ∪ staged) + 1 in both implementations, and staged removals do not lead to id reuse within the run. 10 = tested on both harnesses for all four id kinds including after a staged insert; 8 = all four kinds tested on both; below minScore = SQLite MAX(id) ignores the savepoint or in-memory ignores the stage.

Pass criteria:
- A contract case inserts a lease, property, unit and tenant within one run and then asserts each next_id returns a value greater than the id just staged, on both harnesses.
- Every type that implements LeaseRepository compiles with next_id, including the test fake `impl LeaseRepository for Leases` in crates/rentbook-core/src/leasing/application/lease_terms_query.rs and BrokenLeases.
- The in-memory Stage in crates/rentbook-core/src/application/unit_of_work.rs is generic over its key (no longer hard-coded to `BTreeMap<LeaseId, V>`) and serves properties and tenants without a copied second Stage type.

Failure examples:
- In-memory next_id reads only the committed map, so two drafts in one run get the same LeaseId and the second insert fails with AlreadyExists.
- Unit ids are computed per property (MAX(id) WHERE property_id = ?), duplicating UnitIds across buildings.

#### Migrations 4 and 5 are appended and existing schema tests updated (`migrations-forward-only-and-schema-tests`, minScore 8)

The new tables arrive only as store migrations 4 and 5 appended to the migrations array, with UNIQUE(property_id, label) backing INV-P1 and no foreign key from leasing_lease to properties. 10 = an inv_p1_* store test hits the SQL backstop directly and an upgrade-from-3 test passes; 8 = migrations correct and existing schema tests updated; below minScore = an existing migration file is edited.

Pass criteria:
- `git diff` shows crates/rentbook-store/src/migrations/0002_leasing.sql and 0003_billing.sql unchanged, and the array in migrations/mod.rs grows from `[Migration; 2]` to four entries with versions 4 and 5.
- The assertion `assert_eq!(schema_versions(conn), [1, 2, 3]);` in crates/rentbook-store/tests/ledger_repository.rs is updated to the new list so `cargo test -p rentbook-store` passes.
- A store test named inv_p1_* inserts two rows with the same property_id and label via raw SQL and asserts SQLite rejects the second.
- `grep -n "REFERENCES properties" crates/rentbook-store/src/migrations/*.sql` finds no foreign key from a leasing table to a properties table.

Failure examples:
- The developer adds the tables to 0002_leasing.sql, so an existing vault already at version 3 never gets them and the app fails on first unlock.
- ledger_repository.rs still asserts versions [1, 2, 3] and the workspace test run fails after the migrations are added.

#### SQLite repositories rebuild aggregates through restore and keep errors typed (`store-restore-and-error-fidelity`, minScore 7)

SqlitePropertyRepository and SqliteTenantRepository round-trip every field through PropertyParts/TenantParts restore, report duplicates as AlreadyExists and faults as Storage, and keep SQL inside rentbook-store. 10 = round-trip tests include optional specs both Some and None and a corrupted-row restore failure; 8 = round trip and AlreadyExists tested; below minScore = a field is dropped on reload.

Pass criteria:
- crates/rentbook-store/tests/property_repository.rs saves a property with one unit having all specs set and one with none, reloads it, and asserts equality with the original.
- crates/rentbook-store/tests/tenant_repository.rs round-trips a tenant with empty optional phone/email/notes and one with all set.
- Inserting an existing PropertyId or TenantId returns the module-local AlreadyExists variant, not Storage.
- `grep -rn "rusqlite\|SELECT \|INSERT " crates/rentbook-core/src` returns nothing.

Failure examples:
- Unit area is stored as INTEGER and read back with a different unit or rounding, so the round-trip test only passes because it uses None.
- An absent optional email is written as '' and read back as Some(""), so the reloaded tenant is not equal to the saved one.

Healer hint: If cases are missing from the SQLite run or schema tests fail, add each new case name to the `@cases` list in unit_of_work_contract! and update ledger_repository.rs's schema_versions assertion to include 4 and 5.

</details>

### Phase 4 — Add local date clock and unlock activation

Technical ID: `app-date-clock-and-activation` · Desktop app shell (session and lease activation) · interface · medium blast radius

**Goal** — The desktop app (src-tauri) gets a local-date clock that works in a multi-threaded process and can be swapped for a fixed date in tests. It gets a Session helper that hands a SqliteUnitOfWork to code only in the Unlocked state, and every unlock path (setup confirm, password unlock, recovery then new password) runs activate_due_leases for today in one unit of work.

**Why** — Leases that were signed for a start date that has now passed should show as Active, and the app has no notion of today's local date yet. The data screens in later phases also need one safe way to reach the database while unlocked, and readable error kinds for refusals such as an overlapping lease. If activation fails, the vault must stay unlocked and the error must be reported, so the user is never locked out.

**Changes**

- Add src-tauri/src/clock.rs with a LocalDateClock implementing rentbook_core's Clock. Read the OS time zone with a method that works when the process has many threads: chrono 0.4.45 (already in Cargo.lock) with only its 'clock' feature, not time's local-offset. Pin it exactly. Use an explicit, documented fallback to the UTC date if the zone cannot be read. Test it from inside a spawned thread. The fallback is never silent: it logs a warning to stderr once, it is covered by a test that forces the zone read to fail and pins the UTC result, and it is recorded in discoveries.md as a known limitation (near midnight, a lease may activate a day early or late). Also add `time = { version = "=0.3.55", default-features = false }` to src-tauri/Cargo.toml (the app has no time dependency today and Clock::today returns time::Date); convert chrono's NaiveDate with time::Date::from_calendar_date, handling its error, never by formatting and re-parsing a string.
- Add Session::with_date_clock(..) so tests can pin today, and use LocalDateClock in lib.rs::run.
- Add a Session::with_store(|uow: &mut SqliteUnitOfWork, today| ..) helper that works only in SessionState::Unlocked. It returns CommandError::locked() for Locked/NoProfile and refuses Recovered.
- After the state becomes Unlocked in confirm_setup, unlock_with_password and set_new_password's Ok arm, run activate_due_leases(tx, &clock) in one SqliteUnitOfWork::run. If it fails, keep the state Unlocked and still return success: the unlock result gains an optional activationWarning message (null when activation succeeded). The command never reports an opened vault through the error channel.
- Running activation in confirm_setup is deliberate even though the database is empty then: it keeps the rule 'every entry into Unlocked activates' uniform, so a later import-at-setup cannot skip it.
- Pass the optional activationWarning from the unlock, recovery-new-password and setup results through the existing success callbacks to HomeScreen, which shows it in role=alert. The entry screens get no special error handling; the App.tsx View union and state machine stay unchanged.
- Add command tests over TempDir with a pinned date: seed a property, tenant and Signed lease through with_store, lock, unlock with the password, and check that the lease is Active. Running it again on the same day changes nothing. The recovery→new-password path also activates. with_store refuses in Locked and Recovered. A forced activation failure leaves the session Unlocked and returns success with activationWarning set. Add Vitest cases for HomeScreen showing activationWarning.
- Pass `activationWarning` through `src-tauri/src/session.rs`, which drops it today.
- Pass `activationWarning` through `src-tauri/src/commands/unlock.rs`, which drops it today.
- Pass `activationWarning` through `src-tauri/src/commands/setup.rs`, which drops it today.
- Pass `activationWarning` through `src-tauri/src/commands/recovery.rs`, which drops it today.
- Pass `activationWarning` through `ui/src/ipc/contract.ts`, which drops it today.
- Pass `activationWarning` through `ui/src/screens/UnlockScreen.tsx`, which drops it today.
- Pass `activationWarning` through `ui/src/screens/SetupScreen.tsx`, which drops it today.
- Pass `activationWarning` through `ui/src/screens/RecoveryScreen.tsx`, which drops it today.
- Pass `activationWarning` through `ui/src/App.tsx`, which drops it today.
- Pass `activationWarning` through `ui/src/screens/HomeScreen.tsx`, which drops it today.
- Pass `today (Clock::today -> time::Date)` through `src-tauri/src/session.rs`, which drops it today.

**Files / areas**

- src-tauri/Cargo.toml
- src-tauri/src/clock.rs
- src-tauri/src/session.rs
- src-tauri/src/lib.rs
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/ (UnlockScreen.tsx, RecoveryScreen.tsx, SetupScreen.tsx, HomeScreen.tsx and their .test.tsx)
- ui/src/App.tsx
- src-tauri/src/commands/unlock.rs (unlock_with_password returns `Result<(), CommandError>`; it must return the result carrying activationWarning.)
- src-tauri/src/commands/setup.rs (confirm_setup returns `Result<(), CommandError>`; it must return the result carrying activationWarning.)
- src-tauri/src/commands/recovery.rs (set_new_password returns `Result<(), CommandError>`; it must return the result carrying activationWarning.)
- ui/src/screens/UnlockScreen.tsx (Already in filesAffected; drops activationWarning today and must carry it (valueHops carries:false).)
- ui/src/screens/SetupScreen.tsx (Already in filesAffected; drops activationWarning today and must carry it (valueHops carries:false).)
- ui/src/screens/RecoveryScreen.tsx (Already in filesAffected; drops activationWarning today and must carry it (valueHops carries:false).)
- ui/src/screens/HomeScreen.tsx (Already in filesAffected; drops activationWarning today and must carry it (valueHops carries:false).)

**How to verify**

- **Every unlock path activates due leases and a failure keeps the vault open** — A test in src-tauri/tests/commands.rs with a pinned date seeds a Signed lease starting on or before that date, locks, unlocks with the password and reads the lease back as Active.
- **LocalDateClock works off the main thread and falls back loudly** — src-tauri/src/clock.rs has a test that calls today() inside `std::thread::spawn` and gets a date (no panic, no error).
- **with_store only lends the database while Unlocked** — Tests assert with_store returns an error with kind Locked (message "the vault is locked") in the Locked state and in the no-profile state.
- **activationWarning travels from Rust to HomeScreen** — src-tauri/src/commands/unlock.rs, setup.rs (confirm_setup) and recovery.rs (set_new_password) no longer return `Result<(), CommandError>` but a serde camelCase struct with field `activationWarning`; a Rust serde test pins the JSON `{"activationWarning":null}`.

**Done when** — Every successful unlock path in src-tauri runs lease activation against an injectable local date, and Session::with_store refuses in the Locked and Recovered states, proven by command tests over TempDir (including the failed-activation-stays-unlocked-with-warning case and the logged UTC fallback), with g4 and g14 green. Every check under *How to verify* passes its bar.

**Depends on** — Store properties and tenants in SQLite

**Guards**

- g1: the date crate goes in src-tauri/Cargo.toml only; rentbook-core's declared dependencies are unchanged.
- g2: the new clock.rs is under rentbook-app's #![forbid(unsafe_code)].
- g3: chrono is pinned '=0.4.45' with default-features off and only 'clock', and time is pinned '=0.3.55' with default-features off, both in src-tauri/Cargo.toml only; no ui/package.json change.
- g4: with_store and the clock have non-test callers (the unlock paths) in this phase; no new Tauri command or error kind, so the hard-coded count of 8 is untouched.
- g5: today's date and activation are computed in Rust; the UI only shows the message.
- g6: the activation warning crosses IPC as a plain optional string on the unlock result; no file paths or ids in it.
- g7: activation runs only after unlock; auto-lock and record_activity are unchanged; with_store returns Locked after auto-lock.
- g8: the app reaches SQL only through rentbook-store's SqliteUnitOfWork.
- g9: the open paths still use the *_with variants with rentbook_store::migrations().
- g11: activation only promotes Signed leases to Active (and ends a renewed predecessor); there is no expiry job and no lease ends automatically.
- g12: commit titled per the Horizon 10 format, not pushed.
- g13: no command is added or renamed, so build.rs, generate_handler!, capabilities and permissions/autogenerated are unchanged.
- g14: contract.ts gains the optional activationWarning result field and the screen tests are updated; typecheck/test/build pass.

<details><summary>Reference — full rubric</summary>

#### Every unlock path activates due leases and a failure keeps the vault open (`activation-on-every-unlock-never-locks-out`, minScore 8)

confirm_setup, unlock_with_password and set_new_password (from Recovered) each run activate_due_leases once in one unit of work after reaching Unlocked; a failed activation still returns success with activationWarning set and the session stays Unlocked. 10 = all three paths and the failure path tested over TempDir, plus same-day rerun is a no-op; 8 = password and recovery paths plus failure tested; below minScore = activation failure is returned through the error channel.

Pass criteria:
- A test in src-tauri/tests/commands.rs with a pinned date seeds a Signed lease starting on or before that date, locks, unlocks with the password and reads the lease back as Active.
- A test runs the recovery-then-set_new_password path and asserts the same activation happened.
- A test forces activation to fail and asserts the unlock call returns Ok with activationWarning set to a non-empty string and session_state() then reports unlocked.
- Unlocking twice on the same pinned date leaves the lease set identical (compare all() before and after the second unlock).

Failure examples:
- Activation is wired into unlock_with_password only, so a landlord who recovers with the word list never sees Signed leases become Active.
- On activation failure the code returns Err(CommandError) after setting state to Unlocked, so the UI shows an error on the unlock screen while the vault is actually open.
- Activation runs before the state is set to Unlocked, so with_store refuses with Locked and activation never happens.

#### LocalDateClock works off the main thread and falls back loudly (`local-date-clock-thread-safe-and-pinnable`, minScore 7)

LocalDateClock implements rentbook_core's Clock (returning a time::Date) by reading the OS zone with chrono's clock feature, works when called from a spawned thread, and falls back to the UTC date with a one-time stderr warning when the zone cannot be read. 10 = spawned-thread test, forced-fallback test pinning the UTC date, and with_date_clock used by every command test; 8 = spawned-thread and fallback tests exist; below minScore = it uses time's local-offset or fails silently.

Pass criteria:
- src-tauri/src/clock.rs has a test that calls today() inside `std::thread::spawn` and gets a date (no panic, no error).
- A test forces the zone read to fail and asserts today() equals the UTC date and that the warning is emitted only once across two calls.
- src-tauri/Cargo.toml pins chrono as `=0.4.45` with `default-features = false` and features ["clock"]; `grep -n local-offset src-tauri/Cargo.toml` finds nothing.
- Command tests construct the session through Session::with_date_clock with a FixedClock date, not the real clock.

Failure examples:
- The clock uses `time::OffsetDateTime::now_local()`, which returns an error in a multi-threaded process, so every real unlock silently uses the fallback.
- The UTC fallback is taken without any log, so a near-midnight off-by-one activation can never be diagnosed.
- The chrono date is converted to time::Date via string formatting and parsing, and the conversion's error is unwrapped.

#### with_store only lends the database while Unlocked (`with-store-state-gate`, minScore 8)

Session::with_store gives a SqliteUnitOfWork and today's date only in SessionState::Unlocked, returning the existing Locked error for Locked/NoProfile and refusing Recovered. 10 = Locked, NoProfile, Recovered and after-auto-lock cases tested; 8 = Locked and Recovered tested; below minScore = Recovered state can read or write data.

Pass criteria:
- Tests assert with_store returns an error with kind Locked (message "the vault is locked") in the Locked state and in the no-profile state.
- A test in the Recovered state (after recover_with_words, before set_new_password) asserts with_store returns an error and the closure is never called.
- A test advances the activity clock past the timeout, runs check_auto_lock, and asserts with_store now returns Locked.

Failure examples:
- with_store matches `SessionState::Unlocked(v) | SessionState::Recovered(v)` because both hold a connection, letting a half-recovered session edit leases.
- with_store holds the session mutex while running a long closure, and the test of auto-lock deadlocks.

#### activationWarning travels from Rust to HomeScreen (`activation-warning-reaches-home`, minScore 7)

The unlock, set_new_password and confirm_setup commands return a result object with activationWarning (null on success) and the UI passes it through the screens' success callbacks to HomeScreen, which shows it in role=alert. 10 = Vitest covers warning present and absent from each entry screen; 8 = HomeScreen shows it and one entry path is tested; below minScore = the value is dropped at a hop.

Pass criteria:
- src-tauri/src/commands/unlock.rs, setup.rs (confirm_setup) and recovery.rs (set_new_password) no longer return `Result<(), CommandError>` but a serde camelCase struct with field `activationWarning`; a Rust serde test pins the JSON `{"activationWarning":null}`.
- In ui/src/ipc/contract.ts the `result` types of unlock_with_password, confirm_setup and set_new_password are no longer `void` and include `activationWarning: string | null`.
- A Vitest test renders the app flow (or HomeScreen with the prop) with a warning string and finds it via getByRole("alert"); with null, no alert is rendered.
- `cd ui && npm run typecheck && npm test && npm run build` passes.

Failure examples:
- UnlockScreen reads the warning but calls `onUnlocked()` without it because App.tsx's `showHome` takes no argument, so the warning never reaches HomeScreen.
- The Rust struct field is `activation_warning` without `rename_all = "camelCase"`, so the TS side always reads undefined.

Healer hint: If the warning never shows, trace it hop by hop: command return type in commands/*.rs, contract.ts result type, the entry screen's onUnlocked argument, App.tsx's home view state, then HomeScreen's prop.

</details>

### Phase 5 — Add Properties screen with property and unit commands

Technical ID: `properties-screen` · Properties · interface · medium blast radius

**Goal** — HomeScreen gets local-state navigation (no router) with a Properties section. There the user lists properties with their units, adds and edits a property's address, and adds and edits units (label and specs), through new thin Tauri commands list_properties, add_property, edit_property, add_unit and edit_unit.

**Why** — This is the first data screen: it lets the landlord record buildings and their rentable units, which leases will point at. The commands are thin wrappers that run the core use cases inside the database transaction; the React screen only shows data and sends input.

**Changes**

- Add src-tauri/src/commands/properties.rs with async commands list_properties, add_property, edit_property, add_unit and edit_unit. Each runs in spawn_blocking, uses Session::with_store, allocates ids through next_property_id/next_unit_id, and calls the core use case. Use flat parameters or a single struct parameter whose type name has no commas, so contract.test.ts can parse them.
- Return PropertyDto/UnitDto (numeric ids, address lines, label, optional specs) with serde camelCase, plus a Rust serde test that pins the JSON shape. Sort the list by id.
- Register all five commands identically in build.rs COMMANDS, the generate_handler! list and capabilities/default.json (allow-<name>). Commit the regenerated permissions/autogenerated/*.toml files and change the hard-coded count in tests/commands.rs from 8 to 13.
- Add command tests over TempDir: add a property with two units, list them, edit a unit label, get DuplicateUnitLabel for a repeated label, and get Locked when locked or in the Recovered state.
- Add the five commands to the Commands interface and COMMAND_ARG_KEYS in ui/src/ipc/contract.ts, with hand-written PropertyDto/UnitDto types.
- Add local-state navigation inside HomeScreen (a section switcher showing Properties for now). Keep the Lock button, and leave the App.tsx view state machine unchanged.
- Add PropertiesScreen (a call prop, a list of properties with their units, and add/edit forms for address and unit; no delete). Show errors in role=alert using the error kind. Add Vitest tests with call mocked.
- Add ui/src/styles/screens/properties.css (one file for this screen) and import it from styles/index.css.
- Add ErrorKind Domain (a catch-all for any AppError refusal without its own kind, carrying a readable message) and DuplicateUnitLabel to src-tauri/src/error.rs, plus From<AppError> for CommandError with user-facing messages that contain no Debug-formatted ids; AppError::Storage maps to the existing redacted Storage message. Mirror both kinds in ERROR_KINDS in ui/src/ipc/contract.ts in enum order, each with a trailing comma and no payload. Later screen steps add their own kinds and narrow the catch-all.

**Files / areas**

- src-tauri/src/commands/properties.rs
- src-tauri/src/commands/mod.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/ (list_properties, add_property, edit_property, add_unit, edit_unit .toml)
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/ (HomeScreen.tsx, HomeScreen.test.tsx, PropertiesScreen.tsx, PropertiesScreen.test.tsx)
- ui/src/styles/screens/properties.css and ui/src/styles/index.css
- src-tauri/src/error.rs

**How to verify**

- **Five property commands registered identically in every list** — `cargo test -p rentbook-app registered_declared_and_permitted_commands_are_the_same_list` passes with the count assertion changed from `assert_eq!(declared.len(), 8);` to 13.
- **Handlers are thin and ids come from the store** — `grep -n "with_store" src-tauri/src/commands/properties.rs` shows one call per command, and `grep -n "spawn_blocking"` shows each command using it.
- **PropertyDto/UnitDto JSON shape is pinned and mirrored** — A Rust test serializes a PropertyDto with one unit having specs and one without and compares to an exact JSON string (field names like `addressLines`, `units`, `label`, optional specs shown as null).
- **Properties screen lives inside HomeScreen and reports refusals** — `git diff ui/src/App.tsx` shows no new member in the `View` union for this phase.
- **AppError maps to stable, readable, redacted CommandErrors mirrored in the UI** — A Rust test converts AppError::Storage("/Users/x/vault.db locked") and asserts kind Storage and the message is exactly "the vault files could not be read or written".

**Done when** — A working Properties screen reachable from HomeScreen, backed by five registered Tauri commands, with Rust command tests and Vitest screen tests green under g4, g13 and g14. Every check under *How to verify* passes its bar.

**Depends on** — Store properties and tenants in SQLite, Add local date clock and unlock activation

**Guards**

- g2: commands/properties.rs is under rentbook-app's #![forbid(unsafe_code)].
- g4: each command fn is registered in the same phase, so no fn is unused; the DTO serde test runs in cargo test.
- g5: the UI computes nothing; capabilities only gain allow-<command> entries, and no plugin is added.
- g6: handlers stay thin (with_store plus a use case); no remote URLs; numbers and strings only cross IPC.
- g7: the screen lives inside HomeScreen so vaultIsOpen stays true and activity reporting and auto-lock keep working; commands return Locked after lock.
- g8: SQL only through rentbook-store.
- g12: commit titled per the Horizon 10 format, not pushed.
- g13: build.rs, generate_handler!, capabilities/default.json, the regenerated permissions/autogenerated/*.toml, the count (13) in tests/commands.rs and contract.ts COMMAND_ARG_KEYS are updated together.
- g14: one CSS file per screen under styles/screens; strict TS with no unused locals; npm typecheck/test/build pass.
- g9: no vault open path is touched; the session open paths keep the *_with variants fed rentbook_store::migrations().
- g6: From<AppError> redacts storage paths and Debug ids; errors cross IPC as kind plus message.

**Rollback** — Revert the commit; the command lists, permission files and count return to 8 together.

<details><summary>Reference — full rubric</summary>

#### Five property commands registered identically in every list (`property-commands-registered-everywhere`, minScore 8)

list_properties, add_property, edit_property, add_unit and edit_unit appear in build.rs COMMANDS, generate_handler!, capabilities/default.json and contract.ts, with permission files committed and the registration count test updated. 10 = all lists match, permission files committed, and contract.test.ts argument-key test passes for all five; 8 = Rust registration test passes; below minScore = a command is missing from any list.

Pass criteria:
- `cargo test -p rentbook-app registered_declared_and_permitted_commands_are_the_same_list` passes with the count assertion changed from `assert_eq!(declared.len(), 8);` to 13.
- src-tauri/permissions/autogenerated/ contains list_properties.toml, add_property.toml, edit_property.toml, add_unit.toml and edit_unit.toml, and `git status` shows them tracked.
- `cd ui && npm test` passes 'argument keys match the Rust parameter names', which means each command's parameter types contain no comma (the test splits parameters on `,`).
- capabilities/default.json gains only allow-<command> entries (hyphenated), no plugin permissions.

Failure examples:
- add_unit takes `specs: Option<(u8, u8)>`, whose comma makes contract.test.ts read a phantom argument key and fail.
- The developer forgets to commit the regenerated permissions/*.toml files, so a clean checkout's build produces different files.

#### Handlers are thin and ids come from the store (`thin-handlers-core-ids`, minScore 8)

Each property command runs inside spawn_blocking, goes through Session::with_store, allocates ids via next_property_id/next_unit_id, and calls the core use case; no business rule (label uniqueness, trimming) is reimplemented in src-tauri or React. 10 = handlers are a few lines each and a command test proves DuplicateUnitLabel comes from core; 8 = all go through with_store and use cases; below minScore = a handler checks duplicates itself.

Pass criteria:
- `grep -n "with_store" src-tauri/src/commands/properties.rs` shows one call per command, and `grep -n "spawn_blocking"` shows each command using it.
- `grep -rn "label" ui/src/screens/PropertiesScreen.tsx` shows no duplicate-label comparison; duplicate detection is only from the DuplicateUnitLabel error kind.
- A command test over TempDir adds a property with two units, then edit_unit to the other unit's label returns kind DuplicateUnitLabel.
- Command tests assert list_properties returns Locked when locked and an error when in the Recovered state.

Failure examples:
- add_unit computes the new UnitId as `units.len() + 1` in the handler, so units on different properties share ids.
- PropertiesScreen disables Save when the typed label matches another unit's label, duplicating a core rule in React.

#### PropertyDto/UnitDto JSON shape is pinned and mirrored (`property-dto-shape-pinned`, minScore 7)

PropertyDto and UnitDto serialize in camelCase with numeric ids and optional specs as null, the list is sorted by id, a Rust serde test pins the exact JSON, and the TS types in contract.ts match it. 10 = serde test covers a unit with and without specs and the TS types match field-for-field; 8 = serde test exists and list order tested; below minScore = TS and Rust field names differ.

Pass criteria:
- A Rust test serializes a PropertyDto with one unit having specs and one without and compares to an exact JSON string (field names like `addressLines`, `units`, `label`, optional specs shown as null).
- A command test adds properties in an order and asserts list_properties returns them sorted by id.
- PropertyDto and UnitDto in ui/src/ipc/contract.ts use the same field names as the Rust serde output.

Failure examples:
- UnitDto skips None specs with skip_serializing_if, but the TS type declares them as `number | null`, so the screen reads undefined and renders 'undefined beds'.
- The list is built from a HashMap and comes back in random order, making the screen jump after each edit.

#### Properties screen lives inside HomeScreen and reports refusals (`screen-inside-home-with-errors`, minScore 7)

The Properties section is reached through local navigation inside HomeScreen (App.tsx View union unchanged, Lock button still present) and shows command errors in role=alert by kind. 10 = Vitest covers list render, add property, add unit, edit, and DuplicateUnitLabel message; 8 = list, add and error tested; below minScore = navigation added to App.tsx's View state.

Pass criteria:
- `git diff ui/src/App.tsx` shows no new member in the `View` union for this phase.
- HomeScreen.test.tsx asserts the Lock button is still rendered alongside the Properties section.
- PropertiesScreen.test.tsx mocks call to reject with `{kind: "DuplicateUnitLabel", message: ...}` and asserts a role=alert element appears with a readable message.
- ui/src/styles/screens/properties.css exists and is imported from ui/src/styles/index.css; `cd ui && npm run build` passes.

Failure examples:
- Adding 'properties' as a new App.tsx view moves the user out of the 'home' view, so vaultIsOpen-dependent activity reporting stops and auto-lock behaves differently.
- After a successful add the screen does not re-call list_properties, so the new unit only shows after navigating away and back.

#### AppError maps to stable, readable, redacted CommandErrors mirrored in the UI (`error-kinds-redacted-and-mirrored`, minScore 8)

From<AppError> for CommandError yields Domain (or a specific kind) with user-facing text that contains no Debug-formatted ids, maps AppError::Storage to the existing redacted Storage message, and ERROR_KINDS in contract.ts matches the Rust enum. 10 = a test per AppError family asserts kind and that the message has no `LeaseId(`/`UnitId(` text; 8 = Storage redaction and Domain mapping tested; below minScore = AppError's Display text is passed straight through.

Pass criteria:
- A Rust test converts AppError::Storage("/Users/x/vault.db locked") and asserts kind Storage and the message is exactly "the vault files could not be read or written".
- A Rust test converts AppError::LeaseNotFound(..) (whose Display is `lease {0:?} was not found`) and asserts the resulting message does not contain "LeaseId(".
- Domain and DuplicateUnitLabel are added to ErrorKind with a trailing comma and no payload, and `cd ui && npm test` passes the 'error kinds match the ErrorKind enum in error.rs' test.
- Each new ErrorKind variant appears in ERROR_KINDS in ui/src/ipc/contract.ts in the same order as in src-tauri/src/error.rs.

Failure examples:
- From<AppError> uses `error.to_string()` as the message, so the UI shows 'lease LeaseId(3) overlaps lease LeaseId(1) on the same unit'.
- Domain is declared as `Domain(String)`, which breaks the contract test's `(\w+),` variant parser and the serialized shape.

Healer hint: If contract.test.ts fails on argument keys, flatten the command parameters or wrap them in one comma-free struct type, and make the TS COMMAND_ARG_KEYS match the camelCased names.

</details>

### Phase 6 — Add Tenants screen with tenant commands

Technical ID: `tenants-screen` · Leasing · interface · medium blast radius

**Goal** — A Tenants section in HomeScreen lists tenants and lets the user add and edit a tenant (display name, phone, email, notes) through new thin Tauri commands list_tenants, add_tenant and edit_tenant.

**Why** — Leases name their tenants, so the landlord needs to record tenants before drafting a lease. Tenants belong to Leasing, which keeps this a separate slice from Properties.

**Changes**

- Add src-tauri/src/commands/tenants.rs with list_tenants, add_tenant and edit_tenant. They use with_store, allocate ids with TenantRepository::next_id, and call the add_tenant/edit_tenant use cases. Return TenantDto in camelCase, sorted by id, with a serde shape test.
- Register the three commands in build.rs, generate_handler! and capabilities/default.json. Commit the regenerated permissions/autogenerated/*.toml and change the hard-coded count in tests/commands.rs to 16.
- Add command tests over TempDir: add, list and edit a tenant; an empty display name gives Validation; Locked when locked or Recovered.
- Add the commands and the TenantDto type to contract.ts (Commands and COMMAND_ARG_KEYS).
- Add a Tenants entry to HomeScreen's local navigation and add TenantsScreen (list plus add/edit form, no delete, no government-ID field, errors shown in role=alert), with Vitest tests using a mocked call.
- Add ui/src/styles/screens/tenants.css and import it from styles/index.css.
- Add ErrorKind Validation to src-tauri/src/error.rs (narrowing the Domain catch-all in From<AppError>) and to ERROR_KINDS in contract.ts in the same enum order.

**Files / areas**

- src-tauri/src/commands/tenants.rs
- src-tauri/src/commands/mod.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/ (list_tenants, add_tenant, edit_tenant .toml)
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/ (HomeScreen.tsx, HomeScreen.test.tsx, TenantsScreen.tsx, TenantsScreen.test.tsx)
- ui/src/styles/screens/tenants.css and ui/src/styles/index.css
- src-tauri/src/error.rs

**How to verify**

- **Three tenant commands registered and the count moves to 16** — `cargo test -p rentbook-app registered_declared_and_permitted_commands_are_the_same_list` passes and the count assertion in src-tauri/tests/commands.rs reads 16.
- **Empty name gives Validation and optional contact fields round-trip** — A command test over TempDir calls add_tenant with displayName "  " and asserts kind Validation.
- **Tenants screen collects only the four allowed fields** — TenantsScreen.test.tsx asserts the form has exactly the inputs labelled for display name, phone, email and notes (query by label), and `queryByRole("button", {name: /delete/i})` is null.

**Done when** — A working Tenants screen reachable from HomeScreen, backed by three registered Tauri commands, with Rust command tests and Vitest tests green under g4, g13 and g14. Every check under *How to verify* passes its bar.

**Depends on** — Store properties and tenants in SQLite, Add local date clock and unlock activation, Add Properties screen with property and unit commands

**Guards**

- g2: commands/tenants.rs is under #![forbid(unsafe_code)].
- g4: commands are registered in the same phase as they are written; clippy, fmt and tests pass.
- g5: no logic in React; capabilities only gain allow-<command> entries.
- g6: thin handlers; strings and ids only cross IPC; no network.
- g7: the screen sits inside HomeScreen so activity reporting and auto-lock are unchanged.
- g8: SQL only through rentbook-store.
- g12: commit titled per the Horizon 10 format, not pushed.
- g13: the three lists, regenerated permissions/autogenerated/*.toml, the count (16) and contract.ts are updated together.
- g14: one CSS file for this screen; typecheck/test/build pass.
- g9: no vault open path is touched; the session open paths keep the *_with variants fed rentbook_store::migrations().

**Rollback** — Revert the commit; the command lists, permission files and count return to 13 together.

<details><summary>Reference — full rubric</summary>

#### Three tenant commands registered and the count moves to 16 (`tenant-commands-registration-count-16`, minScore 8)

list_tenants, add_tenant and edit_tenant are in build.rs COMMANDS, generate_handler!, capabilities/default.json, contract.ts COMMAND_ARG_KEYS and committed permission files, with the registration test's count at 16. 10 = all lists match and the contract argument-key test passes; 8 = Rust registration test passes; below minScore = any list differs.

Pass criteria:
- `cargo test -p rentbook-app registered_declared_and_permitted_commands_are_the_same_list` passes and the count assertion in src-tauri/tests/commands.rs reads 16.
- src-tauri/permissions/autogenerated/ has list_tenants.toml, add_tenant.toml and edit_tenant.toml tracked in git.
- `cd ui && npm test` passes both 'every command in contract.ts is registered in lib.rs' and 'argument keys match the Rust parameter names'.

Failure examples:
- edit_tenant takes `phone: Option<String>, email: Option<String>` and contract.ts lists the keys in snake_case (`display_name`), failing the camelCase check.
- The count is bumped to 16 but capabilities/default.json misses allow-edit-tenant, so the command is rejected at runtime even though build passes.

#### Empty name gives Validation and optional contact fields round-trip (`validation-kind-and-optional-fields`, minScore 7)

An empty or blank display name is refused with ErrorKind::Validation coming from core's EmptyTenantName, and phone/email/notes survive add, edit and list as null when blank. 10 = command tests cover blank name, clearing a field on edit and list order by id; 8 = blank-name Validation and add/list/edit tested; below minScore = blank name saved or mapped to Domain.

Pass criteria:
- A command test over TempDir calls add_tenant with displayName "  " and asserts kind Validation.
- Validation is added to ErrorKind in src-tauri/src/error.rs and ERROR_KINDS in contract.ts in the same position, and From<AppError> maps LeasingError::EmptyTenantName to it instead of Domain.
- A command test edits a tenant to clear its email and asserts list_tenants returns `email: null` for it.
- A Rust serde test pins TenantDto's JSON, including camelCase `displayName`.

Failure examples:
- Clearing the email field in the form sends "" and the DTO returns "" rather than null, so the list shows an empty mailto link.
- Validation is added to ErrorKind but EmptyTenantName still falls into the Domain catch-all because the match arm order puts the catch-all first.

#### Tenants screen collects only the four allowed fields (`tenants-screen-minimal-pii-ui`, minScore 7)

TenantsScreen lists tenants and offers add/edit for display name, phone, email and notes only, with no delete and no government-ID input, showing refusals in role=alert. 10 = Vitest covers list, add, edit, Validation alert, and absence of delete; 8 = list, add and Validation alert tested; below minScore = an extra PII field or delete action appears.

Pass criteria:
- TenantsScreen.test.tsx asserts the form has exactly the inputs labelled for display name, phone, email and notes (query by label), and `queryByRole("button", {name: /delete/i})` is null.
- A Vitest test mocks call to reject with kind Validation and asserts a role=alert message.
- HomeScreen.test.tsx asserts both Properties and Tenants navigation entries render and switching shows the Tenants section.
- ui/src/styles/screens/tenants.css exists and is imported in ui/src/styles/index.css.

Failure examples:
- The edit form keeps stale values from the previously edited tenant because form state is not reset when a different tenant is selected.
- The email input uses type=email with browser validation that blocks saving a blank email, contradicting the optional field.

Healer hint: If Validation tests fail, put the EmptyTenantName arm before the Domain catch-all in From<AppError> and keep ERROR_KINDS in the same enum order.

</details>

### Phase 7 — Add Leases screen to draft, sign and cancel

Technical ID: `leases-screen` · Leasing · interface · medium blast radius

**Goal** — A Leases section in HomeScreen lists every lease with a status derived in Rust (Draft, Signed, Active, Ended or Cancelled) and a holdover flag. The user can draft a lease (unit, tenants, term, rent, due day, deposit), sign a Draft, and cancel a Signed lease after typing a confirmation. This goes through new thin Tauri commands list_leases, draft_lease, sign_lease and cancel_lease.

**Why** — This completes the first Slice 1 data screens: the landlord can now put a recorded unit and recorded tenants on a lease and move it through its lifecycle. Status and holdover depend on today's date, so Rust computes them and React only shows them. Domain refusals (overlap, unknown unit or tenant, bad due day or term) appear as clear messages.

**Changes**

- Add src-tauri/src/commands/leases.rs. list_leases returns LeaseRowDto (id, unitId, tenantIds, ISO start/end dates, current rent in integer minor units plus currency code, dueDay, deposit in minor units, displayStatus where Ended+Cancelled shows as 'Cancelled', and isHoldover from Lease::is_holdover(today)), sorted by id, with a serde shape test.
- draft_lease allocates an id with LeaseRepository::next_id, builds NewLease in the installation currency, and calls core draft_lease through the disjoint-borrow accessor (leases, properties via RepositoryUnitLookup, tenants). sign_lease and cancel_lease pass today from the session's date clock.
- Register the four commands in build.rs, generate_handler! and capabilities/default.json. Commit the regenerated permissions/autogenerated/*.toml and change the hard-coded count in tests/commands.rs to 20.
- Add command tests over TempDir with a pinned date: draft, sign, then lock and unlock shows Active. An overlapping sign gives LeaseOverlap. An unknown unit or tenant gives UnknownUnit/UnknownTenant. Due day 29 gives InvalidDueDay. Cancel before start shows Cancelled. Holdover is true past the term end while the lease stays Active. Locked/Recovered are refused.
- Add the commands and the LeaseRowDto type to contract.ts.
- Add a Leases entry to HomeScreen navigation and add LeasesScreen: the list with status and a holdover badge; a draft form that picks a unit from list_properties and tenants from list_tenants, converting typed amounts to minor units for entry only; sign; and cancel only after the user types the exact confirmation text (spec §12). Map error kinds to clear messages in role=alert. Add Vitest tests with call mocked, covering typed-confirmation cancel and refusal messages.
- Add ui/src/styles/screens/leases.css and import it from styles/index.css.
- Add ErrorKind LeaseOverlap, UnknownUnit, UnknownTenant, InvalidDueDay, InvalidTerm and InvalidTransition to src-tauri/src/error.rs (narrowing the Domain catch-all in From<AppError>) and to ERROR_KINDS in contract.ts in the same enum order.
- Pass `isHoldover / displayStatus` through `ui/src/ipc/contract.ts`, which drops it today.

**Files / areas**

- src-tauri/src/commands/leases.rs
- src-tauri/src/commands/mod.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/ (list_leases, draft_lease, sign_lease, cancel_lease .toml)
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/ (HomeScreen.tsx, HomeScreen.test.tsx, LeasesScreen.tsx, LeasesScreen.test.tsx)
- ui/src/styles/screens/leases.css and ui/src/styles/index.css
- src-tauri/src/error.rs

**How to verify**

- **displayStatus, isHoldover and current rent come from Rust** — A command test with a pinned date past a lease's term end asserts that lease is listed with displayStatus "Active" and isHoldover true (matching core's rule `today > self.term.end()` for Active leases).
- **Draft, sign and cancel go through the core use cases in one run** — A command test drafts with an invented unit id and gets kind UnknownUnit; with an invented tenant id gets UnknownTenant; with dueDay 29 gets InvalidDueDay (core's rule is 'due day must be between 1 and 28').
- **Lease refusals map to specific kinds with readable messages** — A Rust test converts a LeasingError::LeaseOverlap (whose Display uses `{lease_id:?}`) into CommandError and asserts the message does not contain "LeaseId(".
- **Cancel needs the exact typed confirmation; React only converts entered amounts** — LeasesScreen.test.tsx types an incorrect confirmation and asserts call was never invoked with "cancel_lease"; typing the exact text then confirming calls it once.

**Done when** — A working Leases screen reachable from HomeScreen that lists leases with Rust-derived status and holdover and supports draft, sign and typed-confirmation cancel through four registered Tauri commands, with Rust command tests and Vitest tests green under g4, g13 and g14. Every check under *How to verify* passes its bar.

**Depends on** — Add local date clock and unlock activation, Add Properties screen with property and unit commands, Add Tenants screen with tenant commands

**Guards**

- g2: commands/leases.rs is under #![forbid(unsafe_code)].
- g4: the four command fns are registered in the same phase; serde shape and command tests run in cargo test.
- g5: status, holdover and the current rent are derived in Rust; React only converts typed amounts to minor units for entry and computes no balances; no new capability plugin.
- g6: money crosses IPC as integer minor units plus currency, dates as ISO strings; handlers stay thin.
- g7: the screen sits inside HomeScreen; commands report Locked after auto-lock.
- g8: SQL only through rentbook-store; the lease references unit and tenants by id.
- g10: the existing INV-L tests stay unchanged; command tests use invented fixtures.
- g11: there is no end-lease action and no automatic ending; cancel only applies to a Signed lease before its start date.
- g12: commit titled per the Horizon 10 format, not pushed.
- g13: the three lists, regenerated permissions/autogenerated/*.toml, the count (20) and contract.ts are updated together.
- g14: one CSS file for this screen; typecheck/test/build pass; the manual tauri:dev check uses invented data only.
- g9: no vault open path is touched; the session open paths keep the *_with variants fed rentbook_store::migrations().

**Rollback** — Revert the commit; the command lists, permission files and count return to 16 together.

<details><summary>Reference — full rubric</summary>

#### displayStatus, isHoldover and current rent come from Rust (`list-status-holdover-and-rent-derived-in-rust`, minScore 8)

list_leases derives displayStatus (Ended with endReason Cancelled shown as 'Cancelled'), isHoldover via Lease::is_holdover(today) and current rent in minor units plus currency from the rent schedule, using the session's date clock; React only renders. 10 = command tests cover every status, holdover past term end, and current rent for a lease not yet started; 8 = Cancelled, Active and holdover tested; below minScore = status or holdover computed in TypeScript.

Pass criteria:
- A command test with a pinned date past a lease's term end asserts that lease is listed with displayStatus "Active" and isHoldover true (matching core's rule `today > self.term.end()` for Active leases).
- A command test cancels a Signed lease before its start and asserts displayStatus "Cancelled" (core stores it as LeaseStatus::Ended with EndReason::Cancelled).
- A command test drafts a lease starting next month and asserts its listed rent is the schedule's first amount, not missing or zero.
- `grep -n "isHoldover\|term" ui/src/screens/LeasesScreen.tsx` shows no date comparison; the screen reads isHoldover and displayStatus as given.
- A Rust serde test pins LeaseRowDto JSON with ISO date strings (e.g. "2026-01-01") and integer minor-unit amounts.

Failure examples:
- Current rent is read with rent_for(RentPeriod::of(today)), which is None for a Draft or Signed lease whose term has not started, so the row shows no rent.
- displayStatus maps Ended to 'Ended' for every end reason, so a cancelled lease shows as Ended.
- Dates are serialized with `{:?}` and reach the UI as 'Date { year: 2026, ... }'.

#### Draft, sign and cancel go through the core use cases in one run (`draft-sign-cancel-through-core`, minScore 8)

draft_lease allocates its id with LeaseRepository::next_id, builds NewLease in the installation currency and calls core draft_lease through the disjoint-borrow accessor with RepositoryUnitLookup; sign_lease and cancel_lease pass today from the session's clock. 10 = command tests cover draft→sign→lock/unlock→Active, overlap, unknown unit, unknown tenant, due day 29 and cancel-before-start; 8 = all refusal kinds tested; below minScore = a refusal is enforced only in React.

Pass criteria:
- A command test drafts with an invented unit id and gets kind UnknownUnit; with an invented tenant id gets UnknownTenant; with dueDay 29 gets InvalidDueDay (core's rule is 'due day must be between 1 and 28').
- A command test signs two overlapping leases on the same unit and the second sign returns kind LeaseOverlap.
- A command test drafts and signs a lease starting on the pinned date, locks, unlocks, and list_leases shows it Active.
- Trying to cancel a Draft (core requires `LeaseStatus::Signed` to cancel) returns kind InvalidTransition.
- The draft command uses the vault's installation currency for rent and deposit; there is no currency argument in COMMAND_ARG_KEYS.draft_lease.

Failure examples:
- sign_lease uses `time::OffsetDateTime::now_utc().date()` instead of the session's date clock, so command tests with a pinned date are flaky near midnight.
- draft_lease runs the unit lookup in a separate with_store call from the insert, so the checks and the write are not one transaction.

#### Lease refusals map to specific kinds with readable messages (`lease-error-kinds-readable`, minScore 7)

LeaseOverlap, UnknownUnit, UnknownTenant, InvalidDueDay, InvalidTerm and InvalidTransition are added to ErrorKind and ERROR_KINDS in the same order, narrowing the Domain catch-all, with messages free of Debug-formatted ids. 10 = each kind's message asserted free of `LeaseId(`/`UnitId(` text; 8 = each kind mapped and tested once; below minScore = core's Display text leaks through.

Pass criteria:
- A Rust test converts a LeasingError::LeaseOverlap (whose Display uses `{lease_id:?}`) into CommandError and asserts the message does not contain "LeaseId(".
- `cd ui && npm test` passes 'error kinds match the ErrorKind enum in error.rs' with the six new kinds.
- LeasesScreen.test.tsx mocks call to reject with each of LeaseOverlap and UnknownUnit and asserts a role=alert message specific to that kind.

Failure examples:
- InvalidTerm is added to ErrorKind but TermStartNotBeforeEnd still maps to Domain, so the screen shows a generic message for an end date before the start date.
- The overlap message is `error.to_string()`, showing 'lease LeaseId(4) overlaps lease LeaseId(2) on the same unit' to the landlord.

#### Cancel needs the exact typed confirmation; React only converts entered amounts (`typed-confirmation-cancel-and-entry-only-money`, minScore 7)

The cancel action is sent only after the user types the exact confirmation text, and the only money math in React is converting a typed amount to integer minor units for entry. 10 = Vitest proves wrong/partial text never calls cancel_lease and amounts like '4500.50' become 450050; 8 = confirmation gate tested; below minScore = cancel fires on a single click.

Pass criteria:
- LeasesScreen.test.tsx types an incorrect confirmation and asserts call was never invoked with "cancel_lease"; typing the exact text then confirming calls it once.
- A Vitest test enters rent "4500.50" and asserts draft_lease was called with rent 450050 (integer), and that "4500.5" gives the same value.
- The draft form's unit choices come from a list_properties call and tenant choices from list_tenants (both asserted as mocked calls in the test).
- `grep -n "Math\|\*\s*100\|parseFloat" ui/src/screens/LeasesScreen.tsx` shows conversion only in the amount-entry helper, not in list rendering.
- A manual tauri:dev run with invented data only, recorded in the ledger notes: add a property with two units, add a tenant, draft and sign a lease starting today, lock and unlock, see it Active, and see an overlapping sign refused.

Failure examples:
- Amounts are converted with `Math.round(parseFloat(x) * 100)` but '4500.555' or '1,000' produce silently wrong values instead of being refused.
- The confirmation comparison is case-insensitive or trims inner spaces, so the typed-confirmation rule from the spec is weaker than required.

Healer hint: If a Signed-but-not-started lease shows no rent or a cancelled lease shows Ended, fix the LeaseRowDto mapping in commands/leases.rs: fall back to the schedule's first entry and map Ended+Cancelled to 'Cancelled'.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: PropertyId in shared/ids.rs | missing. shared/ids.rs defines only LeaseId, UnitId, TenantId and LedgerEntryId (u64 newtypes with from_raw/raw via the raw_conversions! macro). shared/mod.rs re-exports those four. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/shared/ids.rs | Add PropertyId to the struct list and to raw_conversions!(...), and re-export it from shared/mod.rs. UnitId and TenantId already exist and are already used by NewLease, so Units and Tenants reuse them. |
| needs: id allocation scheme | present only as caller-supplied ids. No id generator exists anywhere. NewLease { id: LeaseId, .. } carries its id. SqliteLeaseRepository::insert checks `SELECT EXISTS(... WHERE id = ?1)` and returns LeaseRepositoryError::AlreadyExists, then writes with an explicit id (INSERT ... ON CONFLICT(id) DO UPDATE). leasing_lease.id and billing_ledger.lease_id are INTEGER PRIMARY KEY (rowid aliases), but the store never relies on AUTOINCREMENT or last_insert_rowid. The in-memory Stage keys by the caller's LeaseId. horizon 2 discoveries.md records 'needs: id allocation: present (caller-supplied) ... there is no id generator'. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/lease_repository.rs | Pick one scheme and apply it to properties, units, tenants and leases. To keep the contract suite meaningful for both units of work, prefer a repository/port method such as next_id() (max(id)+1 over committed plus staged rows) inside the same unit of work. InMemory and SQLite then behave the same, and the existing duplicate-insert contract cases still hold. Do not switch to SQLite-assigned rowids for leases only: that would break InMemoryUnitOfWork parity and the existing AlreadyExists semantics. UnitId must be unique across all properties, not per property, because leases reference a bare UnitId. |
| needs: local-date Clock | missing. rentbook-core has only `trait Clock { fn today(&self) -> Date; }` plus FixedClock (shared/clock.rs). No crate reads wall-clock time: grep finds no now_local, now_utc, OffsetDateTime or SystemTime. rentbook-app (src-tauri/Cargo.toml) has no `time` dependency. Cargo.lock's time 0.3.55 has no libc/num_threads deps, so the local-offset feature is enabled nowhere. core declares time with default-features = false, and store pins time = "=0.3.55" with default-features = false. The only clock in the app today is vault's ActivityClock (Instant), and decisions.md (horizon 5) says core's Clock is not widened. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/shared/clock.rs | Add a src-tauri LocalDateClock implementing rentbook_core::shared::Clock. That needs an exact-pinned dependency `time = { version = "=0.3.55", default-features = false, features = ["local-offset"] }` (or std+local-offset) in src-tauri/Cargo.toml only (g3). Feature unification turns local-offset on for the workspace build of core as well. That does not change core's declared deps (g1), but say so in the plan. Handle the error from UtcOffset::current_local_offset with an explicit, tested fallback policy. Session needs an injectable date clock (like with_clock for ActivityClock) so command tests over TempDir can pin today. |
| needs: UnitOfWorkTransaction can carry more repositories | present but narrow. `trait UnitOfWorkTransaction: LeaseRepository + LeaseLedgerRepository { fn parts(&mut self) -> (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository); }`. InMemoryUnitOfWork stores BTreeMap<LeaseId, Lease> and BTreeMap<LeaseId, LeaseLedger>. Its generic Stage<'a, V> is hard-keyed on LeaseId (committed: &BTreeMap<LeaseId, V>, apply() takes BTreeMap<LeaseId, ..>). Transaction re-implements both repo traits by delegation. SqliteUnitOfWork::run builds a private SqliteTransaction { leases, ledgers } over one rusqlite Transaction and repeats the same delegation impls. 24 call sites use .parts(), in core tests (arrears.rs, rent_poster_properties.rs, leasing_use_cases.rs), rent_poster.rs, contract.rs, unit_of_work.rs and the store tests. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/application/unit_of_work.rs | Adding PropertyRepository and TenantRepository means: generalise Stage/apply over a key type K: Ord + Copy; add two maps and two stages to InMemoryUnitOfWork/Transaction; widen the supertrait list; and either widen the parts() tuple (touching all 24 call sites) or add separate accessors (e.g. properties()/tenants()) so the existing 2-tuple and its callers stay unchanged. Accessors are the cheaper choice. Both Transaction and SqliteTransaction need the delegation impls for the new traits. BrokenLeases/BrokenLedgers in application/broken_storage.rs (cfg(test)) are the pattern for BrokenProperties/BrokenTenants. |
| needs: shared unit-of-work contract suite extensible | present. application/contract.rs (feature test-support) defines `trait UnitOfWorkHarness { empty, run, committed_leases, committed_ledgers, seeded }` and `macro_rules! unit_of_work_contract` with 12 named cases. It runs against InMemoryUnitOfWork (unit_of_work.rs tests module) and SqliteHarness (crates/rentbook-store/tests/unit_of_work_contract.rs, which opens a real vault via confirm_setup_with(..., migrations())). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/application/contract.rs | Add committed_properties/committed_tenants to the harness and implement them in both harnesses, then add new cases to the macro list: staged property and tenant writes are seen inside the run, rolled back on failure, and AlreadyExists on duplicate; unit lookup sees a unit staged in the same run. Do this in the same phase as the trait change so the 'one interface, one suite' decision holds. |
| needs: Properties-owned unit lookup port | missing; the pattern exists. Provider-owned read ports today: leasing/application/lease_terms_query.rs (LeaseTermsQuery plus adapter RepositoryLeaseTerms<'a>(pub &'a dyn LeaseRepository)) and billing/application/last_posted_rent_period.rs (LastPostedRentPeriodQuery plus LedgerLastPostedRentPeriod). Both currently return AppError, but decisions.md (horizon 2) says 'Provider-owned ports return module-local errors; the shared AppError wraps them, so leasing/ and billing/ never import crate::application'. Note that lease_activator.rs and use_cases.rs in leasing/ do import crate::application::AppError today. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/lease_terms_query.rs | Define a UnitLookup trait in properties/application with an adapter over &dyn PropertyRepository, so it reads staged writes through the same transaction view. Give it a module-local error with From into AppError in application/error.rs. Leasing's draft_lease takes &dyn UnitLookup plus &dyn TenantRepository. Leasing imports only the properties::application port, never properties::domain. Decide and record whether a port returning AppError (the existing practice) or a module-local error (the written decision) is the rule, because the code and decisions.md disagree. |
| needs: draft_lease signature change | present (needs change). `pub fn draft_lease(leases: &mut dyn LeaseRepository, new: NewLease) -> Result<Vec<LeasingEvent>, AppError>` inserts Lease::draft(new). No existence checks. Its callers are tests in use_cases.rs and crates/rentbook-core/tests/leasing_use_cases.rs. AppError has no UnknownUnit or UnknownTenant variants, and LeasingError has none either. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/use_cases.rs | Add typed errors (e.g. LeasingError::UnknownUnit(UnitId) / UnknownTenant(TenantId), or AppError variants) and update every existing draft_lease caller and test in the same phase. Draft_renewal is out of scope but shares the same gap; leave it unchanged on purpose and say so. |
| needs: activate_due_leases callable from the app | present. `pub fn activate_due_leases(leases: &mut dyn LeaseRepository, clock: &dyn Clock) -> Result<Vec<LeasingEvent>, AppError>`. It is idempotent, never ends a lease except a predecessor as Renewed, and is exported from leasing::application. It has tests for running twice, holdover staying Active, and rollback on handler failure. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/lease_activator.rs | The app can call it inside SqliteUnitOfWork::run(\|tx\| { let ev = activate_due_leases(tx, &clock)?; Ok(((), ev)) }, &[]). The UnitOfWorkTransaction supertrait gives the &mut dyn LeaseRepository coercion. No core change is needed. |
| needs: session gives commands the SQLite connection | present. SessionState is NoProfile \| PendingSetup(Box<PendingSetup>) \| Locked \| Recovered(RecoveredVault) \| Unlocked(UnlockedVault), behind a Mutex in Session. UnlockedVault exposes connection(), connection_mut() and installation_currency(). RecoveredVault exposes no connection. Commands are async wrappers that clone Arc<Session> and run spawn_blocking(move \|\| session.method(..)). No Session method borrows the connection yet. rentbook-app depends on rentbook-store but uses only migrations(). | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/session.rs | Add a Session helper such as with_store(\|uow: &mut SqliteUnitOfWork\| ..) that matches only SessionState::Unlocked. Locked, NoProfile and Recovered return CommandError::locked() or wrong_state, following the existing set_new_password/record_activity match style. The helper builds SqliteUnitOfWork::new(vault.connection_mut(), vault.installation_currency()) while holding the MutexGuard. Data commands then stay thin spawn_blocking wrappers, like unlock.rs. |
| needs: activation hook on every unlock path | missing. The Unlocked state is entered in three places: confirm_setup (setup), unlock_with_password, and set_new_password (Recovered -> Unlocked). recover_with_words enters Recovered only. None of them runs anything after the vault opens. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/session.rs | Run activation in unlock_with_password and in the Ok arm of set_new_password, and also in confirm_setup (harmless on an empty DB, and it keeps 'every Unlocked entry activates' uniform). Decide how a failure is handled: the state is already Unlocked, so return a CommandError but stay unlocked, or keep the error separate. Add Rust command tests over TempDir with a pinned date clock. |
| needs: CommandError kinds for domain refusals | missing. CommandError is { kind: ErrorKind, message: String }, serialized as-is. ErrorKind has 18 vault/session variants (WrongPassword .. InvalidCurrency, Internal). There is no From<AppError>, and there are no Leasing kinds (overlap, unknown unit/tenant, invalid due day, bad term, invalid transition, not found). From<VaultError> deliberately rewrites Storage messages so file paths stay hidden. | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/src/error.rs | Add stable kinds (e.g. LeaseOverlap, UnknownUnit, UnknownTenant, InvalidDueDay, InvalidTerm, InvalidTransition, NotFound, DuplicateUnitLabel, Validation) and a From<AppError> that writes user-facing messages without Debug-formatted ids. Map AppError::Storage to the redacted Storage message. contract.ts ERROR_KINDS must list the new variants in the same order: contract.test.ts compares it to the enum body by regex (`(\w+),`), so every variant needs a trailing comma and no payload. |
| needs: contract.ts mirrors commands | present for 8 commands. contract.ts has a Commands interface (args/result), COMMAND_ARG_KEYS and ERROR_KINDS. contract.test.ts checks with ?raw imports that the COMMAND_ARG_KEYS keys equal lib.rs generate_handler! names, that arg keys equal the camelCased Rust params of `pub (async )?fn name(` in src-tauri/src/commands/*.rs (State< params skipped), and that ERROR_KINDS equals the ErrorKind enum. The rustArgKeys regex splits params on commas: `(\w+):\s*([^,]+)`. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/ipc/contract.ts | Every new command needs an entry in Commands and in COMMAND_ARG_KEYS. Command fns must live in src-tauri/src/commands/*.rs, with flat parameters, or a single struct param whose type has no commas, so the regex keeps parsing. DTO result types (PropertyDto, UnitDto, TenantDto, LeaseRowDto with minor-unit integers and ISO date strings) are hand-written in contract.ts and not checked automatically. Consider a Rust serde test that pins the JSON shape. |
| guard g13: three command lists, plus generated permission files | build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json allow-* must match. tests/commands.rs registered_declared_and_permitted_commands_are_the_same_list also hard-asserts `assert_eq!(declared.len(), 8)`. build.rs (tauri_build AppManifest) also generates src-tauri/permissions/autogenerated/<command>.toml, and those files are tracked in git (src-tauri/gen/ is ignored, permissions/ is not). | /Users/dimitrykatz/workspace/Projects/rentbook/src-tauri/tests/commands.rs | Each phase that adds commands updates all three lists, bumps the hard-coded count 8, and commits the regenerated permissions/autogenerated/*.toml files. Add the command fns and their registration together so there is never a declared-but-unused fn (clippy -D warnings, g4). |
| guard g9: store migrations numbering | rentbook_store::migrations() returns static MIGRATIONS: [Migration; 2] = [2 leasing, 3 billing]. The vault's validate_extra requires strictly increasing versions above LATEST_SCHEMA_VERSION = 1, and SchemaTooNew refuses a DB newer than the list. All three session open paths already pass rentbook_store::migrations(). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/migrations/mod.rs | Add 0004_properties.sql (properties_property, properties_unit with UNIQUE(property_id, label) as an INV-P1 backstop) and 0005_leasing_tenant.sql (or a single 0004), bump the array length, and keep the session open paths unchanged. Don't add a SQL foreign key from leasing_lease.unit_id to properties_unit (g8). |
| needs: store mapping conventions | present. mapping/mod.rs has pub(crate) id_to_sql/id_from_sql (u64<->i64 with errors), position_to_sql/from_sql, date_to_sql/date_from_sql (hand-parsed YYYY-MM-DD), money_to_sql/money_from_sql (refuses non-installation currency) and MappingError. Repositories wrap a borrowed &Connection plus the installation Currency, use a private StoreError -> RepoError::Storage(String), write in a named SAVEPOINT, and rebuild aggregates through a Parts/restore path (Lease::restore(LeaseParts)). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/mapping/mod.rs | SqlitePropertyRepository and SqliteTenantRepository should follow lease_repository.rs: a private Row struct, savepoint writes, delete-and-reinsert of child unit rows (or upsert by unit id), and a restore constructor on Property (PropertyParts) that re-checks INV-P1. Any new pub(crate) mapping helper must have a non-test caller in the same phase (g4). |
| needs: lease list queries | present. LeaseRepository has get, insert, save, remove, leases_on_unit(UnitId) and all(). SQLite all() is select('', []) (row order unspecified, no ORDER BY). In memory, all() returns LeaseId order. Each lease row triggers per-lease tenant and schedule queries. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/ports.rs | list_leases can use LeaseRepository::all() inside a unit of work (or on a read-only SqliteLeaseRepository over connection()). Sort explicitly in the app or query layer for a stable UI order. An N+1 query cost is fine at one-landlord scale. |
| needs: Lease getters for list DTO | present. Lease exposes id(), unit_id(), tenant_ids(), term() (DateRange start/end), rent_schedule() (entries with effective_from/amount), due_day(), deposit(), status(), end_reason(), actual_end(), renewed_from_id(), is_holdover(today: Date) and effective_range(today). LeaseStatus is only Draft \| Signed \| Active \| Ended. 'Cancelled' is Ended plus EndReason::Cancelled, not its own status. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/domain/lease.rs | The list DTO carries status plus endReason, or a derived display status computed in Rust (Cancelled = Ended+Cancelled), and isHoldover computed in Rust with the local-date clock (g5: React never derives it). The current rent is the latest schedule entry whose effective_from is not after today's period. |
| conflict: cancel needs today but list/sign also need today | sign_lease(leases, id, today: Date) and cancel_lease(leases, id, today: Date) take a plain Date, not a Clock. activate_due_leases takes &dyn Clock. horizon 2 discoveries already noted that domain methods take today: Date. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/leasing/application/use_cases.rs | The app's date clock must be reachable from the sign, cancel and list commands as well as unlock: call clock.today() in the session helper and pass the Date. Tests pin it through the injected clock. |
| needs: Tenant and Property aggregates in core | missing. No properties module exists (lib.rs declares application, billing, leasing, shared). leasing/domain has no Tenant. No INV-P1 test exists. Spec §6.1 gives Tenant (id, displayName, phone, email, notes; no government ID). Spec §6.4 gives Property (id, address VO, units) and Unit (id, label, specs; INV-P1; no occupancy). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/src/lib.rs | A new properties/{domain,application} module and leasing/domain/tenant.rs plus a TenantRepository port in leasing/application/ports.rs, each with a module-local repository error and From into AppError, following LeaseRepositoryError. Name the INV-P1 test inv_p1_* (g10). |
| needs: HomeScreen navigation | missing. HomeScreen ({ call, onLocked }) renders only 'Vault unlocked' and a Lock button. App.tsx has a View union (loading \| setup \| unlock \| recovery \| home \| leftoverDatabase \| failed) and a switch in renderView. vaultIsOpen(view) is true only for name 'home' or recovery newPassword; it gates activity reporting and the auto-lock watcher. guardedCall sends a Locked error back to the unlock view. There is no router dependency (package.json: react, react-dom, @tauri-apps/api). | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/App.tsx | Either add sub-navigation inside HomeScreen (tabs or local state for Properties, Tenants and Leases) or add new View names. With new View names, extend vaultIsOpen to cover them, otherwise record_activity and the auto-lock watcher stop on data screens (g7). Prefer local state inside HomeScreen to keep App's state machine unchanged. Don't add a router dependency (g3 exact pins, minimal deps). |
| guard g14: UI tests mock invoke via Call prop | Screens receive `call: Call` as a prop. Tests pass vi.fn() as Call (HomeScreen.test.tsx). There are per-screen CSS files under ui/src/styles/screens/ and per-screen *.test.tsx files. | /Users/dimitrykatz/workspace/Projects/rentbook/ui/src/screens/HomeScreen.test.tsx | New screens follow the same shape (a call prop, role-based queries, alert for errors) with Vitest tests mocking call responses, including the typed cancel confirmation and the error-kind messages. Keep strict TS with no unused locals. |
| guard g8/g1: cross-module and core deps | core's Cargo.toml has only thiserror and time (default-features off), plus a test-support feature. The store is the only crate with SQL. src-tauri already depends on core, vault and store. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-core/Cargo.toml | Keep the local-date clock in src-tauri, SQL in the store, and leasing -> properties access through the application port only. No new core deps. |
| needs: vault export/import covers new tables | present by construction. Snapshot export/import works on the whole encrypted DB, and the store test export_import_round_trip.rs seeds leases and ledgers and asserts they are reproduced (INV-S14). | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/tests/export_import_round_trip.rs | Optional: extend the seed to include a property and a tenant so INV-S14 covers the new tables. No vault change is needed. |
| conflict: one_active_lease_per_unit index vs activation order | 0002_leasing.sql has CREATE UNIQUE INDEX one_active_lease_per_unit ON leasing_lease(unit_id) WHERE status='ACTIVE'. activate_due_leases saves the predecessor (Ended) before the renewal (Active), so the order already satisfies the index. | /Users/dimitrykatz/workspace/Projects/rentbook/crates/rentbook-store/src/migrations/0002_leasing.sql | No change is needed. A SQLite-path test of activation on unlock should include a renewal case or rely on the existing contract cases, and must not reorder saves. |
| needs: local date that works inside the Tauri process | unknown (orchestrator note). The time crate's UtcOffset::current_local_offset refuses (IndeterminateOffset) on Unix-like systems when the process has more than one thread, and a Tauri app is always multi-threaded, so a time local-offset clock would usually fall back to UTC. | src-tauri/Cargo.toml | The local-date clock phase must use a method proven to work in a multi-threaded process (e.g. an exact-pinned crate that reads the OS time zone), have a tested fallback, and be injectable so tests pin today. Its rubric needs a test that runs inside a spawned thread. |
| decision: id allocation | planner choice, to be confirmed in the assumptions list: each repository port gets next_id() = max(committed ids, staged ids)+1 inside the unit of work; UnitId is unique across all properties. |  | Apply the same scheme to properties, units, tenants and leases; the contract suite covers next_id in both units of work. |
| decision: port error convention | decisions.md (horizon 2) is binding: provider-owned ports return module-local errors wrapped by AppError, even though lease_terms_query.rs returns AppError today. |  | The new UnitLookup port and the Property/Tenant repository ports return module-local errors; existing ports are not refactored this horizon. |

## Repo guards this plan works under

| Id | What it enforces | When | Defined in | Phases that touch it |
|---|---|---|---|---|
| g1 | rentbook-core's normal deps are only thiserror and time (default-features off); no Tauri, SQLite, network or crypto deps; core never depends on vault, store or the app. | always | crates/rentbook-core/Cargo.toml; docs/roadmaps/rentbook/decisions.md (horizon 1) | 1, 2, 3, 4 |
| g2 | #![forbid(unsafe_code)] in every crate, including rentbook-app. | on compile | crates/rentbook-core/src/lib.rs; crates/rentbook-vault/src/lib.rs; crates/rentbook-store/src/lib.rs:1; src-tauri/src/lib.rs:1 | 1, 2, 3, 4, 5, 6, 7 |
| g3 | External Rust deps are pinned with exact '=' versions; ui/package.json deps are pinned exact too. | always | crates/rentbook-vault/Cargo.toml; crates/rentbook-store/Cargo.toml; src-tauri/Cargo.toml; decisions.md (horizon 6) | 3, 4 |
| g4 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass on a clean checkout; a pub(crate) item with no non-test caller fails clippy -D warnings. | always (no git hooks, no CI, no repo .claude settings run them) | docs/roadmaps/rentbook/vision.md; horizon-09 roadmap guard g4 | 1, 2, 3, 4, 5, 6, 7 |
| g5 | The UI never computes balances or touches keys; persistence and logic live in Rust; capabilities stay minimal (no shell, fs, http or dialog plugins). | always | docs/adr/0001-tauri-rust-core.md; decisions.md (horizon 1) | 4, 5, 6, 7 |
| g6 | Strict CSP default-src 'self', no remote URLs, zero webview network calls; layering ui → IPC → thin src-tauri/src/commands handlers → application services → domain; money and dates cross IPC as integer minor units and ISO dates. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 4, 5, 6, 7 |
| g7 | Auto-lock after inactivity (15 min) closes the DB and returns to Unlock; real user input calls record_activity; commands needing an open vault report Locked after lock. | always | docs/Rentbook — Personal Lease & Rent Manager.md §9, §12 | 4, 5, 6, 7 |
| g8 | Only rentbook-store touches SQLite tables and SQL; the vault never knows leases; core never depends on vault or store; cross-module references are by id. | always | crates/rentbook-vault/src/lib.rs:3-4; crates/rentbook-store/src/lib.rs:1-5; decisions.md (horizon 6) | 1, 2, 3, 4, 5, 6, 7 |
| g9 | Every vault open path uses the *_with variants fed rentbook_store::migrations(); new store tables arrive as store migrations 4+. | always | decisions.md (horizon 6); horizon-09 roadmap guard g9 | 3, 4, 5, 6, 7 |
| g10 | Every in-scope invariant has a test named with its INV id (next security id INV-S17), proptest where meaningful; invented fixtures only; tests use Argon2Params::insecure_for_tests(). | always | docs/roadmaps/rentbook/decisions.md (horizons 1, 5) | 1, 2, 3, 7 |
| g11 | No scheduled lease-expiry job; leases never end automatically. | always | docs/adr/0002-leases-never-end-automatically.md | 4, 7 |
| g12 | Push only on explicit user request; no phase pushes; commits titled 'Horizon NN — <title> (Rentbook, Slice 1 …)'. | always | docs/roadmaps/rentbook/decisions.md (horizon 2); git log | 1, 2, 3, 4, 5, 6, 7 |
| g13 | Every Tauri command must be listed identically in build.rs COMMANDS, the invoke handler list, and capabilities/default.json as allow-<name>; a mismatch fails the test. | on cargo test --workspace | src-tauri/tests/commands.rs:330 (registered_declared_and_permitted_commands_are_the_same_list); src-tauri/build.rs; src-tauri/capabilities/default.json | 4, 5, 6, 7 |
| g14 | UI gates: npm run typecheck (tsc strict, noUnusedLocals/Parameters), npm test (Vitest, invoke mocked) and npm run build must pass; no ESLint configured; no WebDriver tests. | always | ui/package.json; ui/tsconfig.json; decisions.md (horizon 9) | 4, 5, 6, 7 |

## Out of Scope

- Out of scope: Ending a lease (EndLease with actualEnd and reason), changing rent and drafting or renewing a renewal on screen: the user deferred them to the next horizon; the core use cases already exist.
- Out of scope: Rent posting (RentPoster) on unlock or anywhere in the app: it belongs to the payments round, by the user's choice.
- Out of scope: Recording payments, the allocation preview, the ledger and credit view, the Arrears screen and opening balances on screen: later Slice 1 horizons.
- Out of scope: Deleting properties, units or tenants: the user chose add and edit only for this horizon.
- Out of scope: Discarding a Draft lease on screen: not among the lease actions the user confirmed (list, draft, sign, cancel).
- Out of scope: CSV import of units, tenants and opening balances (spec SHOULD): it comes later with the opening-balance work.
- Out of scope: Dashboard, Occupancy, Expirations and Holdovers read models and Reminders: spec §8 projections are not part of this horizon.
- Out of scope: Hiding the unit level when a property has exactly one unit (spec §6.4 UI hint): presentation polish, deferred to keep the screens simple. Units are always shown.
- Out of scope: Lease detail screen with rent schedule, ledger, deposit and documents: it needs billing views and documents that do not exist yet.
- Out of scope: Deposits, Guarantees, Expenses, Documents (Slice 3), and Drive backup or the backup/export screen (Slice 2): other slices and horizons.
- Out of scope: Settings screen, password change while unlocked, configurable auto-lock and the open horizon 9 follow-ups (setup word-position message, 0600 profile file mode, CommandError position field): not part of the data screens.
- Out of scope: Generated TypeScript bindings, ESLint, WebDriver end-to-end tests and packaging or signing: horizon 9 decisions keep the hand-kept contract.ts, Vitest and a manual run.
- Deferred by decomposition: Unknown-unit/tenant checks in draft_renewal — gate 1 (Asked for): the user decided to leave draft_renewal unchanged this horizon; record it as a known gap.
- Deferred by decomposition: Refactoring the existing LeaseTermsQuery/LastPostedRentPeriodQuery ports to module-local errors — gate 2 (Needed now): only the new ports must follow the horizon 2 decision; no phase here depends on changing the old ones.
- Deferred by decomposition: Extending export_import_round_trip.rs (INV-S14) to seed properties and tenants — gate 2 (Needed now): whole-database snapshot export already covers the new tables by construction; add the seed when a vault change touches export.
- Deferred by decomposition: Generic in-memory fakes replacing the test-only PropertyRepository/TenantRepository fakes in phases 1–2 with InMemoryUnitOfWork — gate 4 (Not ceremony): the fakes are small and test-only; moving the tests is optional cleanup.
- Deferred by decomposition: A separate phase for the HomeScreen navigation shell — gate 4 (Not ceremony): it is a few lines and is created in properties-screen, where its first caller lives.
- Deferred by decomposition: Splitting the shell work (clock, with_store, activation) into separate phases — gate 2 (Needed now) and the user's 7-phase ceiling: activation on unlock is the first caller of both the clock and with_store. The error-kind mapping (From<AppError>) moved to properties-screen, its first caller.
- Deferred by decomposition: Command-level pagination or search for lists — gate 1 (Asked for): one landlord's data is small, so lists load everything.

## Success Criteria

- Done and correct means all of these hold. (1) rentbook-core has a Properties module: a Property aggregate with an Address and Unit entities (label plus specs: beds, baths, area, notes); INV-P1 (unit label unique within its property) is enforced and has a test named inv_p1_…; no occupancy is stored on Property or Unit. It also has a Leasing-owned Tenant aggregate (displayName, phone, email, notes; no government-ID field). Each has add and edit use cases and no delete. (2) Leasing checks that a unit exists only through a small, read-only, Properties-owned lookup port (no Leasing → Properties domain import) and checks tenants against its own TenantRepository. draft_lease refuses an unknown unit or an unknown tenant with typed errors, each covered by a test. The existing lease rules (INV-L1..L6, overlap on sign, cancel before start) are unchanged and still pass. (3) rentbook-store adds migrations numbered 4 and up for properties_* and leasing_tenant tables, run through the vault's *_with open paths (g9). It adds SQLite repositories for Property and Tenant. The shared UnitOfWorkTransaction gains them, and InMemoryUnitOfWork and SqliteUnitOfWork both pass the extended shared contract suite. Rows map by the established rules: hand-parsed ISO dates, integer minor units plus a currency code, exact '='-pinned deps. (4) src-tauri adds thin data commands: list/add/edit properties and units, list/add/edit tenants, list leases, draft lease, sign lease, cancel lease. Each is listed identically in build.rs, the invoke handler and capabilities/default.json (g13). Each refuses with Locked when the vault is not unlocked and is not available in the recovery-only session state. Money and dates cross IPC as integer minor units and ISO dates. ui/src/ipc/contract.ts mirrors them. (5) A successful unlock (password, or recovery followed by the new password) runs activate_due_leases against today's local date in one SQLite unit of work, so a Signed lease whose start date has passed lists as Active. Running it twice on the same day changes nothing, and no lease ever ends automatically (ADR 0002). Rent is not posted. (6) The React UI has screens reachable from HomeScreen for Properties/Units, Tenants and Leases. On the Leases screen the user can draft a lease (unit, tenants, term, rent, due day, deposit), sign it, cancel a Signed lease, and see each lease's status and holdover flag. Domain refusals (overlap, unknown unit or tenant, invalid due day, bad term) appear as clear messages. Cancelling asks for typed confirmation (spec §12). (7) Gates: g4 (cargo build, test --workspace, clippy -D warnings, fmt --check) and g14 (npm run typecheck, npm test with Rust command tests over TempDir and Vitest screen tests with invoke mocked, npm run build) all pass on a clean checkout. A manual tauri:dev run confirms the following with invented data only: add a property with two units, add a tenant, draft, sign and see an Active lease after unlock, and have an overlapping sign refused.
- Add Properties module with units to the core: A properties module in rentbook-core whose Property aggregate enforces INV-P1 (tested by inv_p1_* tests), with the PropertyRepository and UnitLookup ports and the add/edit property and unit use cases, all passing g4.
- Add Tenant aggregate and lease existence checks: draft_lease in rentbook-core refuses an unknown unit or tenant with LeasingError::UnknownUnit/UnknownTenant (each covered by a test), and the Tenant aggregate with TenantRepository and add/edit use cases exists, with g4 green.
- Store properties and tenants in SQLite: InMemoryUnitOfWork and SqliteUnitOfWork both carry property and tenant repositories and pass the extended unit_of_work_contract suite (including next_id and same-run unit lookup cases), with g4 green.
- Add local date clock and unlock activation: Every successful unlock path in src-tauri runs lease activation against an injectable local date, and Session::with_store refuses in the Locked and Recovered states, proven by command tests over TempDir (including the failed-activation-stays-unlocked-with-warning case and the logged UTC fallback), with g4 and g14 green.
- Add Properties screen with property and unit commands: A working Properties screen reachable from HomeScreen, backed by five registered Tauri commands, with Rust command tests and Vitest screen tests green under g4, g13 and g14.
- Add Tenants screen with tenant commands: A working Tenants screen reachable from HomeScreen, backed by three registered Tauri commands, with Rust command tests and Vitest tests green under g4, g13 and g14.
- Add Leases screen to draft, sign and cancel: A working Leases screen reachable from HomeScreen that lists leases with Rust-derived status and holdover and supports draft, sign and typed-confirmation cancel through four registered Tauri commands, with Rust command tests and Vitest tests green under g4, g13 and g14.

## Alignment Preview

Accepted on the first preview, with the user's go-ahead to apply all four review concerns:
1. An opened vault whose activation fails was reported through the error channel → the unlock now succeeds with an optional activationWarning shown on HomeScreen.
2. Phase 4 carried 12 error kinds first used later → each screen phase adds the kinds it needs.
3. The UTC fallback for the local date was silent → it logs a warning, is tested and is recorded as a known limitation.
4. Code jargon in phases 1–3 → plain explanations added to each rationale.
The 8-item assumptions list was confirmed as shown.

## Quality Gate

- Path: full, one gate iteration.
- Critic: 1 blocker (phase-blast-radius: phase 4 bundled the error-kind mapping, which had no caller there), 1 major (grounded-in-discovery: phase 4 dropped the `time` dependency the clock needs), 9 passing dimensions.
- Blocker screen: 1 raised, 0 discarded on evidence, 0 downgraded, 1 confirmed; no verification call needed.
- Healed directly by the orchestrator, using the critic's exact fix proposals (contract edits only, no phase added, removed or split): From<AppError>, the Domain catch-all and its rubric moved to phase 5; ActivationFailed dropped; phase 4 now pins `time =0.3.55` beside `chrono =0.4.45` and converts dates with `Date::from_calendar_date`; phase 4 no longer depends on phase 2; its expected result names the with_store refusal.
- Minor fixes applied: a manual tauri:dev pass criterion was added to phase 7; activation at setup confirm was kept deliberately and stated in phase 4.
- Accepted debt (minor): properties-core is labelled `application` though it also delivers the domain aggregate; phase 3 is large (about 18 files), justified by the one-interface-one-suite decision.
- Verdict: passed after heal.

## Cost

Agent calls: 7 against a stated budget of 9–11 (memory brief, analysis, discovery, decomposition, preview concerns, rubrics, critic). No patch call, no planning-brief call (nothing was cut for size), no verification call, and no healer call: the fixes were applied directly.

## Full analysis

**Domain shape:** business — The horizon models entities and rules a landlord recognizes: properties and their units, tenants, and the lease draft, sign, cancel and activation lifecycle. The Tauri and React work is the delivery layer around those rules.

| Term | Meaning |
|---|---|
| Property | A building or address the landlord owns: an aggregate with an Address and the Units inside it, added and edited on the Properties screen. |
| Unit | A rentable space inside a Property (apartment or room) with a label unique within its property (INV-P1) and optional specs; it never stores occupancy. |
| Tenant | A Leasing-owned aggregate for a person on a lease (displayName, phone, email, notes) with minimal PII and no government ID. |
| Lease | The Leasing aggregate tying one Unit and its Tenants to a term, rent and deposit; this horizon lists it and moves it through Draft, Signed, Active and Cancelled. |
| Draft / Sign / Cancel | The lease actions on screen. Drafting creates a Draft after checking that the unit and tenants are on record. Signing commits it and reserves the unit's dates under the overlap rule (INV-L2). Cancelling ends a Signed lease before its start date with endReason Cancelled. |
| Lease activation | The existing activate_due_leases pass, run once on every successful unlock, that promotes Signed leases to Active from their start date (and ends a predecessor as Renewed). It is idempotent, and leases never end automatically. |
| Unit lookup port | A small read-only port owned by Properties that answers whether a UnitId is on record. Leasing consults it when drafting a lease, so it never reads Properties' domain directly. |
| Holdover | A derived flag shown in the lease list for an Active lease past its term end. It is not a status, and the lease keeps occupying its unit. |

**Assumptions**

- confirmed: scope — properties, units and tenants in full; leases list, draft, sign and cancel only (end, rent change, renewal next horizon)
- confirmed: unlocking runs the existing lease activation; rent posting stays out
- confirmed: add and edit only, no delete, for properties, units and tenants
- confirmed: draft_lease refuses a unit or tenant not on record, via a Properties-owned UnitLookup port
- confirmed: ids via next_id per repository (highest committed or staged + 1); UnitId unique across properties
- confirmed: address is free-text lines; unit specs optional; units always shown; one rent amount in installation currency; lists unpaged; navigation inside HomeScreen
- confirmed: preview concerns applied — activation failure is a warning on a successful unlock; error kinds added per screen; UTC fallback logged and tested
- Properties is a new rentbook-core module (properties/domain + properties/application) alongside leasing and billing. Tenant lives in leasing/domain per spec §6.1. Existing UnitId and TenantId stay the ids, and a new PropertyId is added to shared/ids.rs.
- The unit-existence lookup is a provider-owned port defined in properties/application (for example UnitLookup::unit_exists) that returns a module-local error which AppError wraps. This follows the horizon 2 pattern for provider-owned read ports and their errors, so leasing/ never imports properties/domain types.
- Ids for new properties, units, tenants and leases are allocated by the app or store (for example SQLite next id or max+1 inside the write transaction). NewLease already takes a caller-supplied LeaseId; the planner picks one allocation scheme and applies it everywhere.
- Address is a simple value object made of non-empty free-text lines (street/city or a single line). Unit specs are optional (beds, baths, area as integers or text, notes); no geocoding or address validation.
- Today for activation is the device's local calendar date (spec §4 'Today'). The app supplies a date Clock implementation in src-tauri; rentbook-core's Clock trait and its dependency limits (g1) are unchanged.
- Activation on unlock runs in one SQLite unit of work right after the vault opens. If activation fails, the vault stays unlocked and the error is surfaced; it never silently corrupts data. In the recovery path it runs once the new password is set and the session is Unlocked.
- Data commands require the Unlocked session state. The Recovered state (before a new password is set) does not allow data access.
- Lease drafting on screen covers ordinary leases only (not renewals), with one rent amount in the installation currency. The UI converts typed amounts to integer minor units for display and entry only; it never computes balances (g5).
- Existing profiles hold no real lease rows that reference units, so adding properties_* tables needs no data backfill. Leasing_lease.unit_id gets no SQL foreign key to the properties tables; cross-module references stay id-only (g8).
- Lists are small (one landlord), so list queries load everything with no pagination or search.

**Risks**

- The UnitOfWorkTransaction trait, InMemoryUnitOfWork, SqliteUnitOfWork and the test-support contract suite all have to grow Property and Tenant repositories together. Missing one breaks the 'one shared interface proven by one suite' decision (horizon 6/7).
- Telling Leasing whether a unit exists without a Leasing → Properties domain dependency needs a port whose implementation sees staged writes in the same transaction. A naive adapter reading outside the transaction could miss a unit added in the same unit of work.
- rentbook-core has only FixedClock, and core's time dep has no local-offset feature. The app needs a local-date Clock in src-tauri, and time's local-offset can fail on some platforms. If it falls back to UTC, the wrong 'today' near midnight would activate a lease a day early or late.
- Id allocation is not designed yet: NewLease takes a caller id and the tables use INTEGER PRIMARY KEY. Two allocation schemes (store-assigned vs app-assigned) would conflict, and a reused id would collide with an existing row.
- Running activation inside unlock couples the vault session to the store's unit of work. A failing activation must not lock the user out or leave a half-open session, and every unlock path (password, and recovery followed by a new password) has to run it.
- g13 needs every new command in three lists, and clippy -D warnings fails on any pub(crate) item with no non-test caller. Adding commands, ports or repositories ahead of their caller breaks the gates.
- Showing raw LeasingError and AppError text in the UI may leak internal ids or be unclear. CommandError has no structured fields beyond a kind, so field-level messages (unknown tenant, overlap) need stable error kinds in contract.ts.
- Holdover and Active status shown on screen depend on today's date. UI tests must mock it through the command layer and not compute it in React (g5).
- vision.md's objective and success text is stale (it describes horizon 1). This horizon is planned against its 'Longer-term goal' line only, so a reader of vision.md could misjudge scope until revise-vision runs.
- The working tree is not clean at the start: docs/roadmaps/rentbook/discoveries.md has an uncommitted compaction, which should be committed or kept separate from phase commits.
