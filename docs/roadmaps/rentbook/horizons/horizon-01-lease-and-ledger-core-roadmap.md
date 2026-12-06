# Horizon 01: Lease and ledger core (Rentbook, Slice 1, round 1)

## 🎯 What are we trying to achieve?
Build the first, rules-only piece of Rentbook as a small Rust library called `rentbook-core`. It contains the money, month and date types, the rent schedule, the lease's life from draft to ended (including a tenant who stays past the end date), and an append-only money ledger for each lease. It has no app window and no database yet. Every rule is covered by a named test, and the ledger also gets randomized tests.

## 🧠 Why does this change need to happen?
Nothing has been built yet: the project is a spec, a glossary and two ADRs. Every later feature (rent posting, arrears, the encrypted database, the desktop app) depends on these rules being exactly right. A mistake in money or dates is silent and expensive. Pinning the rules down first, with tests that name each invariant, gives the rest of Slice 1 a trusted base.

## At a glance
- **Phases:** 5 (a further 4–5 phases of work are described in the [Planning Brief](../next-horizon-brief.md))
- **Complexity:** Medium
- **Main risk:** off-by-one mistakes at date and month boundaries (cancel on the start day, Terminated vs MovedOut on the end day, the final partial month)
- **Target:** `cargo build`, `test`, `clippy -D warnings` and `fmt --check` all pass; every in-scope invariant has a test whose name starts with its id; a ledger proptest passes at 5000 cases
- **Testing focus:** boundary dates, rejected operations leaving state unchanged, layer isolation (greps for forbidden imports), and the append-only ledger

## Order of work
```
Phase 1 — Add core library workspace and local git
        ↓  (all code needs a crate and the four quality gates)
Phase 2 — Add shared money, month, date and clock types
        ↓  (rent amounts and months are Money and RentPeriod)
Phase 3 — Add rent schedule with rent change rule
        ↓  (a lease owns a rent schedule)
Phase 4 — Add Lease aggregate with lifecycle and holdover

Phase 5 — Add append-only lease ledger with reversals
        (needs only Phase 2; can run in parallel with Phases 3–4)
```

```mermaid
graph TD
  core-workspace-scaffold["Add core library workspace and local git (core-workspace-scaffold)"]
  shared-kernel-value-objects["Add shared money, month, date and clock types (shared-kernel-value-objects)"]
  leasing-rent-schedule["Add rent schedule with rent change rule (leasing-rent-schedule)"]
  leasing-lease-lifecycle["Add Lease aggregate with lifecycle and holdover (leasing-lease-lifecycle)"]
  billing-lease-ledger["Add append-only lease ledger with reversals (billing-lease-ledger)"]
  core-workspace-scaffold --> shared-kernel-value-objects
  shared-kernel-value-objects --> leasing-rent-schedule
  leasing-rent-schedule --> leasing-lease-lifecycle
  shared-kernel-value-objects --> billing-lease-ledger
```

### Phase 1: Add core library workspace and local git
Technical ID: `core-workspace-scaffold` · Build & workspace (shared foundation) · cross-cutting · small blast radius

**Goal**: Create a local-only git repository and a Cargo workspace whose only member is an empty library crate `rentbook-core`. Running `cargo build`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` must all pass. Update spec §5 so its layout shows the separate core crate, which the future Tauri app will depend on.

**Why**: All later Leasing and Billing code needs a crate to live in and a quality bar that every phase is checked against. Putting the rules in a separate library crate keeps Tauri, SQLite and crypto out of the domain code. The spec still shows the old single-crate layout, so it has to change to match.

**Changes**
- Run `git init` in /Users/dimitrykatz/workspace/Projects/rentbook. Add no remote. Add a .gitignore that excludes target/ and .DS_Store.
- Add a root Cargo.toml with `[workspace]`, `resolver = "2"` and `members = ["crates/rentbook-core"]`.
- Add crates/rentbook-core/Cargo.toml (edition 2021, lib only). Normal dependencies are limited to `thiserror` (typed error enums) and `time` (calendar dates). `proptest` is a dev-dependency only. Add no Tauri, rusqlite, reqwest, network or crypto crates.
- Add src/lib.rs with `#![forbid(unsafe_code)]`, plus empty `pub mod shared; pub mod leasing; pub mod billing;` module declarations, each with a placeholder file so the crate compiles.
- In spec §5, change the layout block so it shows `/crates/rentbook-core/src` holding `/shared`, `/leasing {domain, app, infra}` and `/billing {domain, app, infra}`. The other modules stay listed for later slices. `/src-tauri` (commands, crypto, backup adapters) is shown as an app crate that depends on rentbook-core. Keep every layering rule text unchanged. Add a version or changelog note that records the change.
- Make the first local commit after the four cargo commands pass.

**Files / areas**
- `.gitignore`
- `Cargo.toml`
- `crates/rentbook-core/Cargo.toml`
- `crates/rentbook-core/src/lib.rs`
- `docs/Rentbook — Personal Lease & Rent Manager.md (§5 layout block and version/changelog line)`

**How to verify**
- **Workspace builds the same from a fresh clone and leaves the tree clean**: `git clone <repo> /tmp/rb && cd /tmp/rb && cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check` all exit 0
- **Core crate depends only on thiserror and time; proptest is a dev-dependency**: `cargo tree -p rentbook-core -e normal --depth 1` lists only `thiserror` and `time` as direct children
- **lib.rs declares the shared, leasing and billing modules with real placeholder files**: crates/rentbook-core/src/lib.rs contains `pub mod shared;`, `pub mod leasing;` and `pub mod billing;`
- **Spec §5 shows the core crate layout and keeps the layering rules unchanged**: `grep -n 'crates/rentbook-core' "docs/Rentbook — Personal Lease & Rent Manager.md"` matches inside the §5 layout block

**Done when**: A local git repo (no remote) with a Cargo workspace whose `rentbook-core` crate builds and passes build, test, clippy -D warnings and fmt --check, with spec §5 showing that crate. Every check under *How to verify* meets its bar.

**Depends on**: nothing; can start immediately

**Guards**
- g2: no src-tauri/ directory or Tauri plugin is created; the spec only names the future app crate.
- g4: the layering rules text in spec §5 stays unchanged; only the directory layout moves the domain/app/infra modules into the core crate.
- g6: the core crate has no network dependency; no ui/ or webview code is added.

<details><summary>Reference: full rubric</summary>

#### Workspace builds the same from a fresh clone and leaves the tree clean (`repeatable-clean-checkout`, minScore 7)
Anyone can clone the local repo and run the four gates without setup steps, and running them does not dirty the working tree. 10 = a fresh clone passes all four gates and every gate run leaves `git status --porcelain` empty; 8 = competent and complete; minScore is the acceptable bar, not perfection.

Pass criteria:
- `git clone <repo> /tmp/rb && cd /tmp/rb && cargo build && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check` all exit 0
- After running the four commands in the repo, `git status --porcelain` prints nothing (target/ and .DS_Store are ignored)
- `Cargo.lock` is tracked: `git ls-files Cargo.lock` prints `Cargo.lock`
- `git remote -v` prints nothing, so no remote is configured
- `git log --oneline` shows at least one commit, and `git show --stat HEAD` includes Cargo.toml and crates/rentbook-core/src/lib.rs

Failure examples:
- Cargo.lock is left out of git (treated as a library-crate habit), so a fresh clone resolves different dependency versions than the commit that was verified
- The .gitignore lists `/target` only at the root level, but a stray `crates/rentbook-core/target/` from an earlier in-crate build is committed
- The gates pass only because a file was present in the developer's tree and never committed, so a fresh clone fails `cargo build`

#### Core crate depends only on thiserror and time; proptest is a dev-dependency (`core-dependency-allowlist`, minScore 8)
rentbook-core's normal dependencies are exactly `thiserror` and `time`, `proptest` appears only under [dev-dependencies], and the crate forbids unsafe code, so no app-shell, storage, network or crypto code can enter the domain (guards g2, g6). 10 = the allowlist is exact and time has no features that read the system clock; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo tree -p rentbook-core -e normal --depth 1` lists only `thiserror` and `time` as direct children
- `cargo tree -p rentbook-core -e normal` contains none of: tauri, rusqlite, reqwest, hyper, tokio, ring, openssl, serde_json
- `proptest` appears in crates/rentbook-core/Cargo.toml only under `[dev-dependencies]`
- crates/rentbook-core/Cargo.toml does not enable the `time` feature `local-offset`
- `grep -n 'forbid(unsafe_code)' crates/rentbook-core/src/lib.rs` matches one line
- No `src-tauri/` and no `ui/` directory exists: `ls src-tauri ui` fails for both

Failure examples:
- `serde` with `derive` is added 'for the later IPC layer', which breaks the allowlist before any phase needs it
- `proptest` is placed under [dependencies], so it is compiled into the library that the Tauri app will ship
- `time = { features = ["local-offset", "macros"] }` is copied from a tutorial, which allows domain code to read the system clock (against g7)

#### lib.rs declares the shared, leasing and billing modules with real placeholder files (`module-skeleton-compiles`, minScore 7)
The crate already has the module tree later phases add to: `shared`, `leasing` and `billing` are declared public and each one has a file on disk, and the crate is a library only. 10 = the module paths match the spec §5 layout and contain no throwaway code; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- crates/rentbook-core/src/lib.rs contains `pub mod shared;`, `pub mod leasing;` and `pub mod billing;`
- Each module has a file: shared.rs or shared/mod.rs, and likewise for leasing and billing
- crates/rentbook-core/src/main.rs does not exist, and Cargo.toml has no `[[bin]]` section
- The placeholder files contain no `todo!()`, `unimplemented!()`, dummy functions or `#[allow(dead_code)]`, only module docs or nothing
- The root Cargo.toml has `[workspace]`, `resolver = "2"` and `members = ["crates/rentbook-core"]`, and no `[package]` section

Failure examples:
- A placeholder `pub fn hello() -> u32 { 42 }` with a test is added to make `cargo test` 'do something', and it remains in later phases
- The root Cargo.toml has both a `[package]` and a `[workspace]` section, so the root directory becomes a second crate
- The modules are declared inline (`pub mod leasing {}`) in lib.rs, so a later phase has to restructure lib.rs before it can add leasing/domain/

#### Spec §5 shows the core crate layout and keeps the layering rules unchanged (`spec-layout-matches-crate`, minScore 7)
The spec's §5 layout block matches the directories that exist on disk: /crates/rentbook-core/src holds /shared, /leasing {domain, app, infra} and /billing {domain, app, infra}, and /src-tauri is shown as an app crate that depends on rentbook-core. The layering-rule sentences are unchanged (guard g4). 10 = the layout block, the dependency direction and a dated version or changelog line are all present, and the rule text is byte-identical; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `grep -n 'crates/rentbook-core' "docs/Rentbook — Personal Lease & Rent Manager.md"` matches inside the §5 layout block
- The §5 layout block lists `/shared`, `/leasing` and `/billing` under the rentbook-core src, and leasing and billing each show `domain`, `app` and `infra`
- The §5 layout block shows `/src-tauri` holding commands, crypto and backup adapters, and says that it depends on rentbook-core
- The layering sentence (ui -> IPC -> commands -> application services -> domain; only infra touches SQLite, Drive or the filesystem; cross-module references by ID only) appears in §5 word-for-word as before the change
- The spec's version or changelog section has a new line that mentions the core crate split

Failure examples:
- The layout block is updated, but the editor also 'tidies' the layering sentence (for example, 'only infra touches storage'), which silently weakens g4
- /src-tauri/src/leasing and /src-tauri/src/billing remain in the layout next to the new crate, so the spec now describes two homes for the same domain code
- The modules other than leasing and billing (deposits, documents and so on) are deleted from the layout instead of kept for later slices

Healer hint: If the clean-checkout check fails, it is almost always an untracked Cargo.lock or a .gitignore pattern that misses target/: commit the lockfile, fix the ignore pattern, and re-run the four gates in a fresh clone.

</details>

### Phase 2: Add shared money, month, date and clock types
Technical ID: `shared-kernel-value-objects` · Shared kernel · domain · small blast radius

**Goal**: Add the shared value types both modules use: `Money` (integer minor units plus a currency code, checked against one installation currency, with checked arithmetic that refuses to mix currencies, INV-B5), `RentPeriod` (one calendar month, YYYY-MM), inclusive `DateRange`, typed ids (LeaseId, UnitId, TenantId, LedgerEntryId), and an injected `Clock` trait with a fixed test clock.

**Why**: Every rent amount, payment and balance is Money, and floats would cause rounding errors in a ledger that must add up exactly. Lease and ledger rules also depend on month boundaries, due dates and 'today'. Defining these small types once means Leasing and Billing can never disagree on money or dates, and an injected clock lets tests pin 'today' exactly. DateRange::overlaps and RentPeriod::due_date are small helpers pre-built here for the next horizon's overlap rule and rent posting.

**Changes**
- Add `Money { minor: i64, currency: Currency }` with checked add, subtract and negate, plus a `Currency` code type. Add a constructor that checks the value against an installation currency (for example ILS) passed in by the caller, and a `MoneyError::CurrencyMismatch`. Arithmetic on two Money values with different currencies returns an error. No f32/f64 anywhere.
- Add `is_positive`, `is_zero`, `is_negative` helpers and a zero constructor on Money.
- Add `RentPeriod { year, month }`. It parses and formats `YYYY-MM`, has `of(date)`, `next()`, `prev()` and `first_day()`, and has `due_date(due_day)` for due_day 1..=28. Ordering is chronological.
- Add `DateRange { start, end }` (inclusive) with `overlaps(&other)` and `contains(date)`. The constructor rejects start > end.
- Add newtype ids (`LeaseId`, `UnitId`, `TenantId`, `LedgerEntryId`) with `Copy`, `Eq`, `Ord` and `Hash`. Modules refer to each other only by these ids.
- Add a `Clock` trait with `fn today(&self) -> Date`, and a `FixedClock` for tests. Add no system clock that domain code calls directly.
- Add unit tests: `inv_b5_money_rejects_foreign_currency`, `inv_b5_mixed_currency_arithmetic_rejected`, overflow tests for checked arithmetic, RentPeriod December→January rollover, due_date for day 28, parse/format round trip, DateRange overlap at touching edges and start > end rejection.

**Files / areas**
- `crates/rentbook-core/src/shared/mod.rs`
- `crates/rentbook-core/src/shared/money.rs`
- `crates/rentbook-core/src/shared/rent_period.rs`
- `crates/rentbook-core/src/shared/date_range.rs`
- `crates/rentbook-core/src/shared/ids.rs`
- `crates/rentbook-core/src/shared/clock.rs`

**How to verify**
- **Money is exact integer arithmetic that refuses mixed currencies and overflow (INV-B5)**: `cargo test --workspace inv_b5_` runs and passes at least `inv_b5_money_rejects_foreign_currency` and `inv_b5_mixed_currency_arithmetic_rejected`
- **RentPeriod handles year rollover, parsing and due dates correctly**: A test asserts that `RentPeriod 2025-12`.next() == 2026-01 and that 2026-01.prev() == 2025-12
- **DateRange is inclusive on both ends, and its overlap test is exact at the edges**: A test asserts that [2026-01-01, 2026-01-31] overlaps [2026-01-31, 2026-02-28] (they share one day)
- **LeaseId, UnitId, TenantId and LedgerEntryId are distinct newtypes**: `grep -nE 'pub struct (LeaseId|UnitId|TenantId|LedgerEntryId)\(' crates/rentbook-core/src/shared/ids.rs` matches four lines
- **shared/ is a pure inner layer and reads time only through the injected Clock**: `grep -rnE 'crate::(leasing|billing)' crates/rentbook-core/src/shared` prints nothing

**Done when**: A `shared` module exposing Money, Currency, RentPeriod, DateRange, typed ids and Clock, with passing unit tests including the inv_b5_* tests and the calendar boundary tests. Every check under *How to verify* meets its bar.

**Depends on**: Add core library workspace and local git

**Guards**
- g5: Money is i64 minor units plus a currency code; no floating-point type is used in shared/.
- g7: time comes only through the injected Clock trait; FixedClock is used in tests.
- g4: shared/ imports nothing from leasing/ or billing/ and no I/O crate.

<details><summary>Reference: full rubric</summary>

#### Money is exact integer arithmetic that refuses mixed currencies and overflow (INV-B5) (`money-exact-currency-safe`, minScore 8)
Money stores i64 minor units plus a Currency. Every arithmetic operation is checked and returns an error, instead of panicking or wrapping, on a currency mismatch or an overflow. The constructor rejects a currency other than the installation currency (INV-B5, guard g5). 10 = every operation, including negate of i64::MIN, has a test for its failure path; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_b5_` runs and passes at least `inv_b5_money_rejects_foreign_currency` and `inv_b5_mixed_currency_arithmetic_rejected`
- A test adds 1 to `Money` with `minor = i64::MAX` and asserts an Err (not a panic), and a test negates `i64::MIN` and asserts an Err
- `grep -rnE 'f32|f64|as_f|from_f' crates/rentbook-core/src/shared` prints nothing
- Money does not implement `std::ops::Add`, `Sub` or `Neg` in a way that can panic: `grep -n 'impl.*ops::' crates/rentbook-core/src/shared/money.rs` prints nothing, or each such impl returns a Result
- `is_positive`, `is_zero` and `is_negative` each have a test that covers zero and a negative value

Failure examples:
- Money implements `std::ops::Add` with `self.minor + rhs.minor`, which panics in debug builds and wraps silently in release builds on overflow
- A currency mismatch is checked in `checked_add` but not in `checked_sub`
- `negate` is written as `-self.minor`, so negating i64::MIN panics and no test catches it

#### RentPeriod handles year rollover, parsing and due dates correctly (`rent-period-calendar-boundaries`, minScore 7)
RentPeriod is one calendar month. next() and prev() roll over years correctly, it orders chronologically, parse and format round-trip strictly as YYYY-MM, and due_date accepts only due days 1..=28 and works in February. 10 = invalid inputs (month 13, month 0, a single-digit month, due day 0 or 29) are each rejected by a test; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- A test asserts that `RentPeriod 2025-12`.next() == 2026-01 and that 2026-01.prev() == 2025-12
- A test asserts that 2025-12 < 2026-01 and that 2026-01 < 2026-02 when compared with `<` (Ord)
- A test asserts that `due_date(28)` for 2026-02 returns 2026-02-28, and that `due_date(0)` and `due_date(29)` return Err
- A test asserts that parse rejects "2026-13", "2026-00", "2026-1" and "26-01", and that `format(parse("2026-03"))` == "2026-03"
- A test asserts that `RentPeriod::of(2026-03-31)` == 2026-03 and that `first_day()` of 2026-03 is 2026-03-01

Failure examples:
- Ord is derived on a struct with `month` declared before `year`, so 2026-01 sorts before 2025-12
- parse accepts "2026-1" because it uses `split('-')` and `parse::<u8>()` with no width check, so "2026-1" and "2026-01" parse to the same value but format differently
- next() on December returns month 13 because the rollover is tested only for prev()

#### DateRange is inclusive on both ends, and its overlap test is exact at the edges (`date-range-inclusive-edges`, minScore 7)
DateRange { start, end } includes both dates. A range where start == end is valid and start > end is rejected. Two ranges overlap exactly when they share at least one day, so ranges that touch on one day overlap. 10 = the one-day overlap, the adjacent-day non-overlap and the single-day range all have tests; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- A test asserts that [2026-01-01, 2026-01-31] overlaps [2026-01-31, 2026-02-28] (they share one day)
- A test asserts that [2026-01-01, 2026-01-31] does NOT overlap [2026-02-01, 2026-02-28]
- A test asserts that `contains` returns true for both start and end, and false for end + 1 day
- A test asserts that `DateRange::new(d, d)` is Ok and that `DateRange::new(d + 1 day, d)` is Err

Failure examples:
- overlaps is written as `a.start < b.end && b.start < a.end` (half-open logic), so ranges that touch on one day report no overlap, and a later INV-L2 check misses a same-day lease handover conflict
- contains uses `date < end`, so a lease's last day is outside its own range

#### LeaseId, UnitId, TenantId and LedgerEntryId are distinct newtypes (`typed-ids-not-interchangeable`, minScore 7)
Each id is its own newtype struct deriving Copy, Eq, Ord and Hash, so passing a UnitId where a LeaseId is expected fails to compile. 10 = a compile-fail doctest proves the types are not interchangeable; 8 = distinct newtypes with the required derives; minScore is the acceptable bar.

Pass criteria:
- `grep -nE 'pub struct (LeaseId|UnitId|TenantId|LedgerEntryId)\(' crates/rentbook-core/src/shared/ids.rs` matches four lines
- `grep -nE 'type (LeaseId|UnitId|TenantId|LedgerEntryId) *=' crates/rentbook-core/src` prints nothing (no type aliases)
- Each id derives Copy, Clone, PartialEq, Eq, PartialOrd, Ord and Hash
- Optional for a 10: a ```compile_fail doctest passes a UnitId to a function that takes a LeaseId, and `cargo test --doc` passes

Failure examples:
- The ids are declared as `pub type LeaseId = u64;` for convenience, so a ledger can be keyed by a UnitId with no compiler error
- The inner field is `pub`, and later code builds ids directly from raw integers everywhere, so the newtype protects nothing at the module boundary

#### shared/ is a pure inner layer and reads time only through the injected Clock (`shared-layer-purity-and-clock`, minScore 7)
shared/ is the innermost layer: it imports nothing from leasing/ or billing/ and does no I/O, and 'today' comes only from the Clock trait, with FixedClock for tests (guards g4, g7). 10 = no system-time call exists anywhere in the crate and the Clock trait is object-safe; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `grep -rnE 'crate::(leasing|billing)' crates/rentbook-core/src/shared` prints nothing
- `grep -rnE 'std::(fs|net|io)|SystemTime|Instant::now|now_utc|now_local' crates/rentbook-core/src` prints nothing
- crates/rentbook-core/src/shared/clock.rs defines `trait Clock` with `fn today(&self) -> Date` and a `FixedClock` that returns the date it was built with, and a test checks this
- `Box<dyn Clock>` compiles: there is a use of `&dyn Clock` or `Box<dyn Clock>` in a test

Failure examples:
- A `SystemClock` that calls `OffsetDateTime::now_utc()` is added in shared/ 'for the app', which puts a system-time read in the domain crate
- A `Default` impl for FixedClock reads today's real date, so tests that use `FixedClock::default()` start depending on the calendar
- The Clock trait has a generic method, so it is not object-safe and later services cannot hold `&dyn Clock`

Healer hint: The most likely failure is a calendar or arithmetic edge case (field order in a derived Ord, wrapping `+`, a half-open overlap check), so add the specific boundary test named in passCriteria first and then fix the code until it passes.

</details>

### Phase 3: Add rent schedule with rent change rule
Technical ID: `leasing-rent-schedule` · Leasing · domain · small blast radius

**Goal**: Add the Leasing `RentSchedule` value object. It is an append-only, ordered list of {effectiveFrom RentPeriod, amount Money}. The first entry starts at the period of term.start. `rent_for(period)` returns the rent in effect for any period. `change_rent(effective_from, amount, first_unposted_period)` appends an entry and rejects a retroactive change, meaning an effectiveFrom before the first period with no RentCharge posted yet.

**Why**: Rent can change mid-lease, but a rent amount already charged must never be rewritten. Old periods are corrected with an Adjustment instead. Billing will ask for 'the rent for period X'. That lookup has to be exact before any charge can be posted.

**Changes**
- Add `RentSchedule::new(start_period, amount)`. It rejects amount <= 0.
- Add `rent_for(period) -> Option<Money>`. It returns the entry with the greatest effectiveFrom <= period, or None before the first entry.
- Add `change_rent(effective_from, amount, first_unposted_period) -> Result<RentChanged, LeasingError>`. It rejects amount <= 0, an amount in a currency other than the schedule's, effective_from < first_unposted_period (retroactive) and effective_from <= the last entry's effectiveFrom. On success it appends and returns a `RentChanged` event value. The caller (a later application layer, using Billing data) supplies `first_unposted_period`, so Leasing never reads Billing.
- Expose entries read-only. Add no method that edits or removes an entry.
- Add a `LeasingError` enum (thiserror) in errors.rs.
- Add unit tests: `inv_l4_rent_amount_must_be_positive`, `inv_l6_schedule_append_only_and_ordered`, `inv_l6_first_entry_is_term_start_period`, `change_rent_applies_from_effective_period`, `change_rent_retroactive_rejected`.

**Files / areas**
- `crates/rentbook-core/src/leasing/mod.rs`
- `crates/rentbook-core/src/leasing/domain/mod.rs`
- `crates/rentbook-core/src/leasing/domain/rent_schedule.rs`
- `crates/rentbook-core/src/leasing/domain/errors.rs`

**How to verify**
- **Rent change applies from its effectiveFrom period; retroactive change is rejected**: `cargo test --workspace change_rent_applies_from_effective_period` passes, and the test asserts rent_for(effective_from.prev()) == old amount, rent_for(effective_from) == new amount and rent_for(a period 6 months later) == new amount
- **RentSchedule only appends, in order, starting at term.start's period (INV-L6)**: `cargo test --workspace inv_l6_` passes at least `inv_l6_schedule_append_only_and_ordered` and `inv_l6_first_entry_is_term_start_period`
- **Every scheduled rent is > 0 and in the same currency (INV-L4)**: `cargo test --workspace inv_l4_rent_amount_must_be_positive` passes and covers amount 0 and amount -1 for both `RentSchedule::new` and `change_rent`
- **The rent schedule depends only on shared/ and learns what Billing knows only through a parameter**: `grep -rn 'crate::billing' crates/rentbook-core/src/leasing` prints nothing

**Done when**: A `leasing::domain::RentSchedule` with rent_for and change_rent, plus passing tests named for INV-L4 and INV-L6 and the retroactive-change rejection. Every check under *How to verify* meets its bar.

**Depends on**: Add shared money, month, date and clock types

**Guards**
- g4: applies to crates/rentbook-core/src/leasing/; the domain imports only shared/ and has no reference to billing/ or I/O.
- g5: amounts are Money minor units; no floats.
- g7: RentChanged is returned as a plain in-process value; no dispatcher.

<details><summary>Reference: full rubric</summary>

#### Rent change applies from its effectiveFrom period; retroactive change is rejected (`rent-change-effective-not-retroactive`, minScore 8)
Caller criterion, verbatim: 'Rent change applies from its effectiveFrom period; retroactive change is rejected.' rent_for returns the old amount for every period before effectiveFrom and the new amount from effectiveFrom on. change_rent accepts effective_from == first_unposted_period and rejects anything earlier with a specific error variant. 10 = both sides of each boundary have a test; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace change_rent_applies_from_effective_period` passes, and the test asserts rent_for(effective_from.prev()) == old amount, rent_for(effective_from) == new amount and rent_for(a period 6 months later) == new amount
- `cargo test --workspace change_rent_retroactive_rejected` passes, and the test asserts that effective_from == first_unposted_period.prev() returns an Err matching a dedicated LeasingError variant (not a generic or string error)
- A test asserts that effective_from == first_unposted_period is accepted (the boundary is inclusive)
- A test asserts that a rejected change_rent leaves `entries().len()` unchanged
- With three entries, rent_for each period between entries returns the entry with the greatest effectiveFrom <= period

Failure examples:
- The retroactive check uses `<=` instead of `<`, so a rent change effective in exactly the first unposted period is wrongly rejected
- rent_for picks the first entry with effectiveFrom <= period (iterating forward without taking the last match), so after two changes it returns the original rent
- The retroactive case returns `LeasingError::Invalid(String)`, so callers and tests cannot tell it apart from a non-positive-amount error

#### RentSchedule only appends, in order, starting at term.start's period (INV-L6) (`schedule-append-only-ordered`, minScore 7)
Entries can only be appended, with strictly increasing effectiveFrom, and the first entry is the start period. No public API returns mutable access to an entry or removes one (INV-L6). 10 = an equal effectiveFrom, an earlier effectiveFrom and the period before the start are each covered by a test; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_l6_` passes at least `inv_l6_schedule_append_only_and_ordered` and `inv_l6_first_entry_is_term_start_period`
- A test asserts that change_rent with effective_from equal to the last entry's effectiveFrom returns Err
- A test asserts that rent_for(start_period.prev()) returns None
- `grep -nE 'pub fn .*(&mut|remove|clear|set_|entries_mut)' crates/rentbook-core/src/leasing/domain/rent_schedule.rs` matches only `change_rent`, and the entries field is not `pub`
- `entries()` returns `&[RentScheduleEntry]` (or an iterator of shared references)

Failure examples:
- Only effective_from < last is rejected, so a second entry with the same effectiveFrom is appended and rent_for's result depends on the order of the vector
- `entries()` returns `&mut Vec<_>` or the field is `pub`, so a caller can rewrite an amount that was already charged

#### Every scheduled rent is > 0 and in the same currency (INV-L4) (`rent-amount-positive-single-currency`, minScore 7)
Both RentSchedule::new and change_rent reject a zero or negative amount (INV-L4). A change in a different currency from the existing entries is rejected instead of being stored. 10 = zero, negative and foreign currency are each tested on both entry points; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_l4_rent_amount_must_be_positive` passes and covers amount 0 and amount -1 for both `RentSchedule::new` and `change_rent`
- A test asserts that change_rent with a Money in a different currency from the first entry returns Err
- The positivity check uses Money's `is_positive()`, not a comparison on the raw `minor` field outside shared/: `grep -n '\.minor' crates/rentbook-core/src/leasing` prints nothing

Failure examples:
- new() checks `amount > 0` but change_rent forgets to, so a rent change to 0 is accepted
- The check is `!amount.is_negative()`, which lets a zero rent through

#### The rent schedule depends only on shared/ and learns what Billing knows only through a parameter (`leasing-schedule-layer-isolation`, minScore 7)
leasing/domain imports only shared/ and std. The posted-charge cutoff arrives as the `first_unposted_period` argument instead of being looked up in billing/. RentChanged is a plain returned value, and errors are a thiserror enum, not panics (guards g4, g7). 10 = no unwrap or expect in non-test leasing code and no Billing types anywhere in leasing/; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `grep -rn 'crate::billing' crates/rentbook-core/src/leasing` prints nothing
- `grep -rnE 'std::(fs|net|io)|Clock' crates/rentbook-core/src/leasing/domain/rent_schedule.rs` prints nothing
- `change_rent` returns `Result<RentChanged, LeasingError>`, and `RentChanged` is a struct with no callback, channel or dispatcher field
- Outside `#[cfg(test)]` blocks, `grep -nE '\.unwrap\(\)|\.expect\(|panic!' crates/rentbook-core/src/leasing/domain/rent_schedule.rs` prints nothing
- LeasingError derives `thiserror::Error` in crates/rentbook-core/src/leasing/domain/errors.rs

Failure examples:
- change_rent takes `&LeaseLedger` to work out the first unposted period itself, which makes Leasing depend on Billing
- rent_for calls `.unwrap()` on a Money addition or comparison 'that can't fail', which hides a currency-mismatch panic

Healer hint: The most likely miss is an off-by-one at a boundary (`<` versus `<=` on first_unposted_period or the last effectiveFrom, or forward iteration in rent_for), so write the inclusive-boundary test first and adjust the comparison until both sides pass.

</details>

### Phase 4: Add Lease aggregate with lifecycle and holdover
Technical ID: `leasing-lease-lifecycle` · Leasing · domain · medium blast radius

**Goal**: Add the `Lease` aggregate. It holds unitId, tenantIds, term, RentSchedule, dueDay, deposit, status, endReason, actualEnd and renewedFromId. Its transitions are sign (Draft→Signed), cancel(today) (Signed→Ended with Cancelled, only before term.start), activate(today) (Signed→Active once today ≥ term.start; repeating it is a no-op) and end(actual_end, is_renewal) (Active→Ended; the reason is Renewed when is_renewal is true, otherwise derived: Terminated iff actual_end < term.end, else MovedOut). A Draft can be discarded. Add the derived queries `is_holdover(today)` and `billable_periods(up_to)`, which returns the raw lease range. A renewal is created as a new Draft lease carrying renewedFromId.

**Why**: The lease lifecycle decides which leases bill rent. A lease never expires by itself: a lease past its end date stays Active as a holdover and keeps billing until the landlord ends or renews it. Getting the transitions and date rules exact here lets the later rent-posting step rely on them.

**Changes**
- Add `LeaseStatus { Draft, Signed, Active, Ended }` and `EndReason { MovedOut, Terminated, Renewed, Cancelled }`.
- Add `Lease::draft(...)` and `Lease::draft_renewal(prior_id, ...)`. They check INV-L1 (term.start < term.end), INV-L3 (dueDay in 1..=28) and INV-L4 (deposit >= 0, rent > 0 via RentSchedule), and build the RentSchedule from term.start's period.
- Add `sign() -> LeaseSigned` (Draft only) and `can_discard()` (true for Draft only).
- Add `cancel(today) -> LeaseEnded`. It is allowed only when status is Signed and today < term.start; it sets status Ended, endReason Cancelled and no actualEnd. Otherwise it returns `LeasingError::InvalidTransition`.
- Add `activate(today) -> Result<Option<LeaseActivated>, LeasingError>`. Signed with today >= term.start becomes Active and returns the event; Signed with today < term.start and an already Active lease return Ok(None); Draft and Ended return InvalidTransition.
- Add `end(actual_end, is_renewal: bool) -> LeaseEnded`. Allowed only when Active, and actual_end must be >= term.start (INV-L1). The caller never passes MovedOut or Terminated: if is_renewal is true the reason is Renewed; otherwise the reason is Terminated when actual_end < term.end and MovedOut when actual_end >= term.end. Set status Ended and store actual_end.
- Every transition not listed above returns `LeasingError::InvalidTransition` (INV-L5).
- Add `is_holdover(today)` = Active && today > term.end. Add `billable_periods(up_to) -> Vec<RentPeriod>` returning the RAW lease range: from term.start's period through actualEnd's period for an Ended lease that was not cancelled, through up_to's period for an Active lease (including holdover), and empty for Draft, Signed and Cancelled. Document on the method that the opening-balance cutoff (first period starting on or after trackingStart) is NOT applied here; the later rent-posting step applies it. Add `change_rent` delegating to RentSchedule. Add no time-triggered expiry and no effective_range method.
- Add event values `LeaseSigned`, `LeaseActivated` and `LeaseEnded{reason}` in events.rs and re-export `RentChanged` from there. They are returned from methods, never dispatched.
- Add unit tests with a FixedClock: `inv_l1_term_start_before_end`, `inv_l1_actual_end_not_before_start`, `inv_l1_terminated_iff_before_term_end`, `end_on_or_after_term_end_derives_moved_out`, `end_as_renewal_sets_renewed`, `inv_l3_due_day_range`, `inv_l4_deposit_non_negative`, `inv_l5_*` (one per illegal transition, including ending a Draft, cancelling an Active lease and cancelling a Signed lease on or after term.start), `activate_twice_is_noop`, `holdover_flag_after_term_end_without_action`, `holdover_billable_periods_run_through_up_to`, `early_termination_billable_periods_stop_at_actual_end_period`, `cancelled_lease_has_no_billable_periods`.

**Files / areas**
- `crates/rentbook-core/src/leasing/domain/lease.rs`
- `crates/rentbook-core/src/leasing/domain/lease_status.rs`
- `crates/rentbook-core/src/leasing/domain/events.rs`
- `crates/rentbook-core/src/leasing/domain/errors.rs`
- `crates/rentbook-core/src/leasing/domain/mod.rs`

**How to verify**
- **A lease past term.end with no action keeps billing and appears as a Holdover**: `cargo test --workspace holdover_flag_after_term_end_without_action` passes, and the test asserts is_holdover(term.end) == false, is_holdover(term.end + 1 day) == true and status() == Active after both calls
- **Early termination: billable_periods stops at actualEnd's period, and the end reason is derived**: `cargo test --workspace early_termination_billable_periods_stop_at_actual_end_period` passes, and the test uses an actual_end in the middle of a month, asserts that that month IS included, and asserts that billable_periods(a much later up_to) ends at that month
- **Only the transitions in the lifecycle diagram succeed, and every other one returns InvalidTransition (INV-L5)**: `cargo test --workspace inv_l5_` runs at least 8 tests, including ending a Draft, cancelling an Active lease, cancelling a Signed lease on today == term.start, signing a Signed lease, activating a Draft and any operation on an Ended lease
- **Draft and renewal leases enforce INV-L1, INV-L3 and INV-L4 at construction**: `cargo test --workspace inv_l1_term_start_before_end` passes, asserting that term.start == term.end is rejected
- **The Lease aggregate refers to other modules by id only, takes today as a parameter and leaves the posting cutoff to Billing**: `grep -rn 'crate::billing' crates/rentbook-core/src/leasing` prints nothing

**Done when**: A `leasing::domain::Lease` aggregate with sign/cancel/activate/end, holdover and raw billable-period queries, and passing tests named for INV-L1, INV-L3, INV-L4 and INV-L5. Every check under *How to verify* meets its bar.

**Depends on**: Add rent schedule with rent change rule

**Guards**
- g3: applies to crates/rentbook-core/src/leasing/; there is no expiry job or time-triggered end; an Active lease past term.end stays Active (holdover) and billable_periods runs through up_to. The 'holdover blocks other leases' part lands with the deferred overlap rule.
- g4: Lease refers to units and tenants only by UnitId and TenantId; there are no imports from billing/.
- g7: 'today' is passed in from the injected Clock; events are returned synchronously as values.

<details><summary>Reference: full rubric</summary>

#### A lease past term.end with no action keeps billing and appears as a Holdover (`holdover-keeps-billing`, minScore 8)
Caller criterion, verbatim: 'A lease past term.end with no action keeps billing and appears as a Holdover'. In this round that means is_holdover and billable_periods through up_to. An Active lease is never ended by the passage of time (ADR 0002, guard g3). 10 = the day boundary at term.end and a multi-month holdover are both tested; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace holdover_flag_after_term_end_without_action` passes, and the test asserts is_holdover(term.end) == false, is_holdover(term.end + 1 day) == true and status() == Active after both calls
- `cargo test --workspace holdover_billable_periods_run_through_up_to` passes, and the test asserts that billable_periods(up_to) for an Active lease with up_to 3 months after term.end ends with up_to's period and includes term.end's period
- A test asserts that is_holdover returns false for Signed, Ended and Draft leases even when today > term.end
- `grep -rniE 'expire|auto_end|time_triggered' crates/rentbook-core/src/leasing` prints nothing, and no method other than end() and cancel() sets status to Ended

Failure examples:
- billable_periods for an Active lease caps at min(up_to, term.end), which silently stops billing a holdover (the exact bug ADR 0002 forbids)
- is_holdover uses `today >= term.end`, so a lease is flagged as a holdover on its last contracted day
- activate(today) also ends the lease when today > term.end, 'to be helpful'

#### Early termination: billable_periods stops at actualEnd's period, and the end reason is derived (`early-termination-stops-billing`, minScore 8)
Caller criterion, verbatim: 'Early termination stops rent posting after actualEnd's period'. Here that means billable_periods stops at actualEnd's period. end() derives the reason: Renewed when is_renewal is true, otherwise Terminated iff actual_end < term.end and MovedOut when actual_end >= term.end. actual_end < term.start is rejected (INV-L1). 10 = a mid-month actualEnd, actual_end == term.end and actual_end == term.start are each tested; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace early_termination_billable_periods_stop_at_actual_end_period` passes, and the test uses an actual_end in the middle of a month, asserts that that month IS included, and asserts that billable_periods(a much later up_to) ends at that month
- `cargo test --workspace inv_l1_terminated_iff_before_term_end` passes, asserting Terminated for term.end - 1 day
- `cargo test --workspace end_on_or_after_term_end_derives_moved_out` passes, asserting MovedOut for actual_end == term.end exactly and for term.end + 30 days
- `cargo test --workspace end_as_renewal_sets_renewed` passes, asserting Renewed even when actual_end < term.end
- `cargo test --workspace inv_l1_actual_end_not_before_start` passes, asserting that actual_end == term.start - 1 day is rejected and actual_end == term.start is accepted
- The `end` signature takes `(actual_end, is_renewal: bool)` and no EndReason parameter: `grep -n 'pub fn end' crates/rentbook-core/src/leasing/domain/lease.rs` shows no EndReason argument

Failure examples:
- billable_periods for an Ended lease runs through up_to instead of actual_end's period, so a terminated lease keeps billing
- The reason test uses `actual_end <= term.end` for Terminated, so a tenant who leaves on exactly the last day is recorded as Terminated instead of MovedOut
- billable_periods excludes actual_end's month when actual_end is not the month's last day, which under-bills the final partial month

#### Only the transitions in the lifecycle diagram succeed, and every other one returns InvalidTransition (INV-L5) (`transition-table-closed`, minScore 7)
sign, cancel, activate and end succeed only from the statuses the spec diagram allows, cancel only while today < term.start, and activate repeats as a no-op. Every other (status, operation) pair returns LeasingError::InvalidTransition and leaves the lease unchanged (INV-L5). 10 = every illegal pair across the four statuses has its own inv_l5_ test; 8 = the illegal pairs named in the phase plus the cancel boundary are tested; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_l5_` runs at least 8 tests, including ending a Draft, cancelling an Active lease, cancelling a Signed lease on today == term.start, signing a Signed lease, activating a Draft and any operation on an Ended lease
- A test asserts that cancel(term.start - 1 day) on a Signed lease succeeds, with endReason Cancelled and actual_end() == None
- `cargo test --workspace activate_twice_is_noop` passes, asserting that the second call returns Ok(None) and the status stays Active
- A test asserts that activate(term.start - 1 day) on a Signed lease returns Ok(None) and the status stays Signed
- A test asserts that after a rejected transition the lease's status, endReason and actualEnd equal their values before the call
- `can_discard()` is true only for Draft, and a test checks all four statuses

Failure examples:
- cancel checks `today <= term.start`, so a lease can be cancelled on its start day after it should already be active
- A failing transition sets status before validating the rest of the input and returns Err, which leaves a half-transitioned lease
- activate on an Active lease returns InvalidTransition instead of Ok(None), so the app-open activator errors on every run after the first

#### Draft and renewal leases enforce INV-L1, INV-L3 and INV-L4 at construction (`lease-construction-invariants`, minScore 7)
Lease::draft and Lease::draft_renewal reject term.start >= term.end, a dueDay outside 1..=28, a negative deposit and a non-positive rent. A renewal is a new Draft carrying renewedFromId. 10 = each invariant's boundary values (both accepted and rejected) are tested for both constructors; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_l1_term_start_before_end` passes, asserting that term.start == term.end is rejected
- `cargo test --workspace inv_l3_due_day_range` passes, asserting that 0 and 29 are rejected and 1 and 28 are accepted
- `cargo test --workspace inv_l4_deposit_non_negative` passes, asserting that deposit 0 is accepted and deposit -1 minor unit is rejected
- A test asserts that draft_renewal(prior_id, ...) returns status Draft with renewed_from_id() == Some(prior_id), and that it applies the same INV-L1/L3/L4 checks
- A test asserts that the new lease's rent schedule first entry is RentPeriod::of(term.start)
- billable_periods returns an empty list for Draft and Signed leases (`cancelled_lease_has_no_billable_periods` also passes)

Failure examples:
- draft_renewal is a separate constructor that skips the dueDay check, so a renewal can carry dueDay 31
- The deposit check rejects 0 (`is_positive()` used instead of `!is_negative()`), so a lease with no deposit cannot be created
- The term check is `start <= end`, which accepts a zero-length lease

#### The Lease aggregate refers to other modules by id only, takes today as a parameter and leaves the posting cutoff to Billing (`lease-domain-boundary`, minScore 7)
Lease holds UnitId and TenantId values, not Unit or Tenant objects, and imports nothing from billing/. It never reads a clock itself: today is a parameter. It returns events as plain values. billable_periods returns the raw lease range and documents that it does not apply the trackingStart cutoff (guards g3, g4, g7). 10 = the doc comment states the cutoff rule and no Clock use appears in lease.rs; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `grep -rn 'crate::billing' crates/rentbook-core/src/leasing` prints nothing
- `grep -nE 'Clock|now_' crates/rentbook-core/src/leasing/domain/lease.rs` prints nothing outside `#[cfg(test)]`, and cancel and activate take a `today: Date` parameter
- The tenant field type is `Vec<TenantId>` (or a set of TenantId), and the unit field type is `UnitId`
- The `///` doc comment on billable_periods mentions trackingStart (or the opening balance) and says the cutoff is applied by rent posting, not here
- sign, cancel, activate and end return `LeaseSigned`, `LeaseEnded` and `Option<LeaseActivated>` values defined in leasing/domain/events.rs, and `RentChanged` is re-exported from that file
- `grep -rnE 'effective_range|trackingStart|tracking_start' crates/rentbook-core/src/leasing/domain/lease.rs` matches only the doc comment

Failure examples:
- Lease stores a `&dyn Clock` 'for convenience' and is_holdover() takes no argument, which makes holdover tests depend on the real date
- billable_periods takes a tracking_start parameter and filters by it, which mixes the Billing opening-balance rule into Leasing
- An `EventBus` or callback vector is added to Lease to publish LeaseEnded

Healer hint: The most likely failure is a date comparison off by one day or one month (cancel on term.start, Terminated vs MovedOut at term.end, the final partial month in billable_periods), so pin each boundary with a FixedClock test that uses the exact boundary date before changing the comparison.

</details>

### Phase 5: Add append-only lease ledger with reversals
Technical ID: `billing-lease-ledger` · Billing · domain · medium blast radius

**Goal**: Add the Billing `LeaseLedger` aggregate, keyed by LeaseId only, holding append-only entries of type OpeningBalance, RentCharge, Payment, Adjustment and Reversal (an opposite entry pointing at the entry it cancels via reversesEntryId). The balance is the sum of all entries. It enforces INV-B1, INV-B2 at ledger level, INV-B3, INV-B5 (through Money) and INV-B10.

**Why**: The ledger is the money record for a lease, and it must add up exactly and never be rewritten, so mistakes are fixed only by adding an opposite entry. Building it now, before payment allocation and automatic rent posting, gives those later steps a trusted base to append to.

**Changes**
- Add `EntryKind { OpeningBalance, RentCharge, Payment, Adjustment, Reversal }` and an immutable `LedgerEntry { id: LedgerEntryId, kind, signed_amount: Money, period: Option<RentPeriod>, date, note, payer: Option<String>, reverses_entry_id: Option<LedgerEntryId> }` with read-only getters and no setters. Do not add an allocations field (payment allocation is the next round).
- Add `LeaseLedger::new(lease_id: LeaseId, currency: Currency)`. Billing imports only shared/ types; it never imports leasing/. The ledger assigns sequential LedgerEntryIds to appended entries and exposes entries only as a read-only slice.
- Add `post_opening_balance(date, amount, note)` (any sign, zero allowed). Reject it unless the ledger is empty, so there is at most one OpeningBalance and it is the earliest entry (INV-B10). After an OpeningBalance exists, reject any later entry dated before its date.
- Add `post_rent_charge(period, date, amount) -> Result<PostOutcome, BillingError>` with amount > 0. If any RentCharge for that period already exists in this ledger (reversed or not), append nothing and return `PostOutcome::AlreadyPosted` (INV-B2, idempotent); otherwise append and return `PostOutcome::Posted(entry_id)`. Document that a wrong charge is corrected with an Adjustment, not by re-posting.
- Add `record_payment(date, amount, payer)` with amount > 0, stored as a negative signed amount, and `add_adjustment(date, signed_amount, note)` with a non-zero amount and a required note.
- Add `reverse(target_id, date, note)`. It appends a Reversal whose signed amount is the negation of the target and whose reverses_entry_id is the target. Reject an unknown target, a target that is itself a Reversal, and a target that has already been reversed (INV-B1). Add no method that edits or deletes an entry.
- Add `balance() -> Money` = checked sum of all signed amounts (INV-B3). Every amount must be in the ledger's currency; a foreign-currency Money is rejected with a BillingError wrapping MoneyError (INV-B5).
- Add a `BillingError` enum (thiserror) in errors.rs.
- Add unit tests: `inv_b1_entries_have_no_mutators_and_reversal_appends`, `inv_b1_reversing_same_entry_twice_rejected`, `inv_b1_reversing_a_reversal_rejected`, `inv_b2_second_rent_charge_same_period_is_ignored`, `inv_b2_reversed_charge_still_blocks_repost`, `inv_b3_balance_equals_sum_of_entries`, `inv_b3_reversal_brings_balance_back`, `inv_b5_ledger_rejects_foreign_currency_amount`, `inv_b10_second_opening_balance_rejected`, `inv_b10_opening_balance_must_be_first_entry`, `inv_b10_entry_dated_before_opening_balance_rejected`.
- Add one proptest property in tests/lease_ledger_properties.rs: for random sequences of appends (rent charges, payments, adjustments) and reversals of random existing entries, after every step balance() equals the sum of entries and every previously stored entry is unchanged (compare against a snapshot of the prior entries).

**Files / areas**
- `crates/rentbook-core/src/billing/mod.rs`
- `crates/rentbook-core/src/billing/domain/mod.rs`
- `crates/rentbook-core/src/billing/domain/lease_ledger.rs`
- `crates/rentbook-core/src/billing/domain/ledger_entry.rs`
- `crates/rentbook-core/src/billing/domain/errors.rs`
- `crates/rentbook-core/tests/lease_ledger_properties.rs`

**How to verify**
- **Correction via reversal leaves full audit trail; original entry untouched**: `cargo test --workspace inv_b1_` passes at least `inv_b1_entries_have_no_mutators_and_reversal_appends`, `inv_b1_reversing_same_entry_twice_rejected` and `inv_b1_reversing_a_reversal_rejected`
- **Posting rent twice creates exactly one charge (INV-B2, at ledger level)**: `cargo test --workspace inv_b2_second_rent_charge_same_period_is_ignored` passes, asserting that the second call returns `PostOutcome::AlreadyPosted`, the count of RentCharge entries for that period == 1, and balance() is unchanged
- **Balance is the exact checked sum of entries, and every entry method enforces the ledger currency (INV-B3, INV-B5)**: `cargo test --workspace inv_b3_` passes `inv_b3_balance_equals_sum_of_entries` and `inv_b3_reversal_brings_balance_back`
- **At most one OpeningBalance, it is the earliest entry, and nothing can be dated before it (INV-B10)**: `cargo test --workspace inv_b10_` passes `inv_b10_second_opening_balance_rejected`, `inv_b10_opening_balance_must_be_first_entry` and `inv_b10_entry_dated_before_opening_balance_rejected`
- **A proptest property proves balance equals the sum of entries and earlier entries never change under random appends and reversals**: The file crates/rentbook-core/tests/lease_ledger_properties.rs exists and contains a `proptest!` block
- **The ledger knows a lease only by LeaseId and has no I/O, lease logic or event dispatch**: `grep -rn 'crate::leasing' crates/rentbook-core/src/billing` prints nothing

**Done when**: A `billing::domain::LeaseLedger` aggregate with append, reverse and balance, plus passing tests named inv_b1_*, inv_b2_*, inv_b3_*, inv_b10_* and one passing proptest property for balance = Σ entries and entry immutability. Every check under *How to verify* meets its bar.

**Depends on**: Add shared money, month, date and clock types

**Guards**
- g4: applies to crates/rentbook-core/src/billing/; the ledger refers to a lease only by LeaseId and imports nothing from leasing/; no I/O.
- g5: all amounts are Money in integer minor units with the installation currency; no floats.
- g3: applies to crates/rentbook-core/src/billing/; the ledger contains no lease-expiry or time-triggered logic; billing through today for holdover leases lands with the deferred rent-posting step.
- g7: dates are passed in by the caller; the ledger returns results synchronously and dispatches no events.

<details><summary>Reference: full rubric</summary>

#### Correction via reversal leaves full audit trail; original entry untouched (`reversal-audit-trail`, minScore 8)
Caller criterion, verbatim: 'Correction via reversal leaves full audit trail; original entry untouched.' reverse() appends exactly one Reversal whose signed amount is the target's negation and whose reverses_entry_id points at the target. The target entry stays equal to its earlier snapshot. Reversing an unknown entry, a Reversal or an already-reversed entry is rejected and appends nothing (INV-B1). 10 = reversals of a Payment and of a negative Adjustment are tested for sign, and every rejection leaves the entry count unchanged; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_b1_` passes at least `inv_b1_entries_have_no_mutators_and_reversal_appends`, `inv_b1_reversing_same_entry_twice_rejected` and `inv_b1_reversing_a_reversal_rejected`
- A test clones the target entry before reverse(), then asserts `entries()[target_index] == snapshot`, `entries().len()` grew by exactly 1, `last.reverses_entry_id() == Some(target_id)` and `last.signed_amount() == target.signed_amount().negate()`
- A test reverses a Payment (stored negative) and asserts that the Reversal's amount is positive and the balance returns to its value before the payment
- A test asserts that reverse(an unknown LedgerEntryId) returns Err and leaves `entries().len()` unchanged
- `grep -nE 'pub fn (set_|.*_mut)|pub [a-z_]+:' crates/rentbook-core/src/billing/domain/ledger_entry.rs` prints nothing (no setters, no pub fields)
- `grep -nE 'pub fn (remove|delete|edit|update|clear)' crates/rentbook-core/src/billing/domain/lease_ledger.rs` prints nothing

Failure examples:
- The 'already reversed' check scans only the most recent entry, so an entry can be reversed again once something else has been appended in between
- reverse() negates `amount.minor.abs()`, so reversing a Payment adds a second negative entry instead of cancelling it
- A rejected reverse() still advances the internal LedgerEntryId counter, or pushes the entry before validating, so a failed call leaves a gap in the ids or a stray row

#### Posting rent twice creates exactly one charge (INV-B2, at ledger level) (`rent-posting-idempotent`, minScore 8)
Caller criterion, verbatim: 'Posting rent twice creates exactly one charge (idempotency)', at ledger level in this round. A second post_rent_charge for a period that already has a RentCharge in this ledger, even a reversed one or one with a different amount, appends nothing and returns PostOutcome::AlreadyPosted (INV-B2). 10 = re-posting after a reversal and re-posting with a different amount are both tested; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_b2_second_rent_charge_same_period_is_ignored` passes, asserting that the second call returns `PostOutcome::AlreadyPosted`, the count of RentCharge entries for that period == 1, and balance() is unchanged
- The same or another test posts the second charge with a DIFFERENT amount and still gets AlreadyPosted, with the stored amount being the first one
- `cargo test --workspace inv_b2_reversed_charge_still_blocks_repost` passes, asserting AlreadyPosted after reverse(charge_id)
- A test asserts that charges for two different periods both return `PostOutcome::Posted(_)` with distinct ids
- A test asserts that post_rent_charge with amount 0 or a negative amount returns Err
- The `///` doc comment on post_rent_charge says a wrong charge is corrected with an Adjustment

Failure examples:
- The duplicate check skips reversed charges ('the charge no longer counts'), so reverse-then-repost creates a second RentCharge for the same period, which INV-B2 forbids
- The duplicate check matches (period, amount), so a repost after a rent change appends a second charge
- A duplicate returns Err(AlreadyPosted) instead of Ok(AlreadyPosted), so an idempotent retry looks like a failure to the future RentPoster

#### Balance is the exact checked sum of entries, and every entry method enforces the ledger currency (INV-B3, INV-B5) (`balance-exact-single-currency`, minScore 8)
balance() equals the sum of every entry's signed amount, with payments stored as negative amounts. Every method that appends an entry rejects Money in a currency other than the ledger's with a BillingError that wraps MoneyError, before anything is appended (INV-B3, INV-B5, guard g5). 10 = the currency check is tested on all five append paths; 8 = it is tested on at least rent charge, payment and adjustment; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_b3_` passes `inv_b3_balance_equals_sum_of_entries` and `inv_b3_reversal_brings_balance_back`
- A test asserts that record_payment(amount 500) makes the stored signed amount -500 and lowers balance() by 500
- `cargo test --workspace inv_b5_ledger_rejects_foreign_currency_amount` passes and covers post_rent_charge, record_payment and add_adjustment (and, for a 10, also post_opening_balance)
- A test asserts that a foreign-currency append leaves `entries().len()` unchanged
- A test asserts that add_adjustment with amount 0 or an empty or whitespace-only note returns Err
- `grep -rnE 'f32|f64' crates/rentbook-core/src/billing` prints nothing

Failure examples:
- The currency check lives only in post_rent_charge, so a payment in USD is appended to an ILS ledger and balance() then panics or errors on every later call
- record_payment accepts a negative input and stores it as-is, so a mistyped payment increases what the tenant owes
- balance() sums `minor` fields directly as i64 with `+`, which bypasses Money's checked arithmetic and the currency check

#### At most one OpeningBalance, it is the earliest entry, and nothing can be dated before it (INV-B10) (`opening-balance-first-and-unique`, minScore 7)
post_opening_balance succeeds only on an empty ledger and accepts a positive, negative or zero amount. Once it exists, any entry dated before its date is rejected, and an entry on the same date is accepted (INV-B10). 10 = the zero and negative opening balances and the same-date boundary are each tested; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `cargo test --workspace inv_b10_` passes `inv_b10_second_opening_balance_rejected`, `inv_b10_opening_balance_must_be_first_entry` and `inv_b10_entry_dated_before_opening_balance_rejected`
- A test asserts that post_opening_balance after a RentCharge returns Err
- A test asserts that an opening balance of 0 and one of -1000 (credit) are both accepted
- A test asserts that a payment dated on the opening balance's own date is accepted and one dated a day earlier is rejected
- The date check also applies to reverse(): a test or code path shows that a Reversal dated before the opening balance is rejected

Failure examples:
- The 'dated before opening balance' check is in post_rent_charge and record_payment but not in add_adjustment or reverse
- A zero opening balance is rejected via `is_zero()`, though the spec says zero is allowed
- The second-opening-balance check looks for an existing OpeningBalance entry instead of an empty ledger, so an opening balance can be posted after a RentCharge as long as it is the first one

#### A proptest property proves balance equals the sum of entries and earlier entries never change under random appends and reversals (`ledger-proptest-property`, minScore 8)
The user's quality bar requires a proptest property on the ledger. tests/lease_ledger_properties.rs generates random sequences of rent charges, payments, adjustments and reversals of randomly chosen existing entries (including ones that should be rejected). After EVERY step it asserts balance() == the sum of entries and that every earlier entry equals its snapshot. 10 = the property also passes at 5000 cases and its generator exercises rejected operations; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- The file crates/rentbook-core/tests/lease_ledger_properties.rs exists and contains a `proptest!` block
- `cargo test --workspace --test lease_ledger_properties` passes
- `PROPTEST_CASES=5000 cargo test --workspace --test lease_ledger_properties` passes
- The operation generator includes a reverse variant that picks an index into the existing entries, so double reversals and reversal-of-reversal attempts occur
- The assertions run inside the per-operation loop, not only after the loop, and compare each `entries()[i]` with a snapshot cloned before the step
- Repeated periods are possible in the generator (for example, a period drawn from a range of 6 or fewer months), so duplicate RentCharge posts are exercised

Failure examples:
- The generator creates only valid, distinct operations (unique periods, reversals of not-yet-reversed entries), so the rejection paths are never exercised and the property cannot find a bug in them
- The property checks balance only once after the whole sequence, so a transient mismatch that later cancels out is missed
- The snapshot compares only the entry count, not entry contents, so an in-place mutation would pass

#### The ledger knows a lease only by LeaseId and has no I/O, lease logic or event dispatch (`billing-domain-boundary`, minScore 7)
billing/domain imports only shared/ and std. The ledger is keyed by LeaseId, takes all dates from its caller, returns results synchronously and contains no lease-status, holdover or expiry logic (guards g3, g4, g7). 10 = no `unwrap` or `expect` in non-test billing code, and LeaseLedger's public API uses no leasing type; 8 = competent and complete; minScore is the acceptable bar.

Pass criteria:
- `grep -rn 'crate::leasing' crates/rentbook-core/src/billing` prints nothing
- `grep -rnE 'Clock|now_|std::(fs|net|io)' crates/rentbook-core/src/billing` prints nothing outside `#[cfg(test)]`
- `LeaseLedger::new` takes `(LeaseId, Currency)`, and `grep -rnE 'crate::leasing|LeaseStatus|\bLease\b|holdover|expire' crates/rentbook-core/src/billing` prints nothing
- LedgerEntry has no `allocations` field
- Outside `#[cfg(test)]` blocks, `grep -rnE '\.unwrap\(\)|\.expect\(|panic!' crates/rentbook-core/src/billing` prints nothing
- BillingError derives `thiserror::Error` and has a variant that wraps MoneyError (`#[from]` or a field)

Failure examples:
- post_rent_charge takes `&Lease` to look up the rent amount, which makes Billing depend on Leasing
- The ledger calls `.expect("same currency")` on a Money addition inside balance(), which turns a currency bug into a crash in the desktop app
- An allocations Vec is added to LedgerEntry 'for the next round', which brings in an unvalidated INV-B4 shape early

Healer hint: The most likely failure is a rule enforced on one append path but not the others (currency, opening-balance date, the already-reversed check), or a proptest generator that only produces valid operations, so put validation in one shared private `append` helper that every public method calls, and widen the generator to draw repeated periods and arbitrary reversal targets.

</details>

## Repo guards this plan works under
All of these are written rules from the spec and ADRs. No hook or CI gate exists yet. Guards that name `src-tauri/src/...` apply to the matching modules under `crates/rentbook-core/src/...`.

| Guard | What it enforces | Where defined | Phases |
|---|---|---|---|
| g1 | The UI must never compute balances or touch keys; it only displays what the Rust core returns. Domain logic must not move into TypeScript. | docs/adr/0001-tauri-rust-core.md | n/a |
| g2 | Tauri capabilities stay minimal: no shell, fs or http plugins in the webview. | docs/adr/0001-tauri-rust-core.md | 1 |
| g3 | No scheduled 'expire leases' job. Leases stay Active (Holdover) past their end date until ended or renewed. RentPoster bills Active leases through today, and an Active lease past its end still blocks other leases on the unit. | docs/adr/0002-leases-never-end-automatically.md | 4, 5 |
| g4 | Layering is ui -> IPC -> commands -> application services -> domain. Only infra touches SQLite, Drive or the filesystem. Cross-module references are by ID only, and other modules' data is read through read-only query ports owned by the providing module. | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 1, 2, 3, 4, 5 |
| g5 | Money is integer minor units plus a currency code, with no floats anywhere. Money crosses IPC as integer minor units and dates as ISO dates. | docs/Rentbook — Personal Lease & Rent Manager.md §5, §11 | 2, 3, 5 |
| g6 | The webview uses a strict CSP (default-src 'self'), loads no remote URLs and makes zero network calls. | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 1 |
| g7 | Domain events are in-process and synchronous, inside the command's SQLite transaction (no async dispatch, outbox or broker). Time comes from an injected Clock. | docs/Rentbook — Personal Lease & Rent Manager.md §5 | 2, 3, 4, 5 |

## Out of scope
- Setup/unlock, Argon2 key wrapping, recovery key, master key hierarchy: security round.
- Auto-lock and key wiping: no keys in a pure library round.
- Manual encrypted export/import and its criteria: need persistence and crypto.
- SQLite/SQLCipher persistence, migrations, §11 backstop indexes: in-memory this round.
- Tauri shell, IPC, webview lockdown, React UI incl. Arrears/Holdovers screens: no app window this round.
- Property/Unit management and Tenant management beyond ids.
- Notice-deadline reminder criterion: later round.
- DepositAccount, DepositTransfer, WriteOff, Guarantee claims, INV-B6..B9: Slice 3; deposit carry-over not part of this round's renewal transaction.
- CSV import of units/tenants/opening balances: needs file I/O and interface layer.
- Expenses, Documents, AnnualReport, Drive backup/restore, dashboard: other slices.
- Proration, late fees, bank-statement matching: non-goals/parked.
- Pushing to a git remote, CI, pre-commit hooks: local git only.
- INV-L2 overlap rule (LeaseOverlapPolicy, effective_range): next horizon.
- Application layer: repositories, use cases, LeaseActivator pass, unit of work, renewal-activation transaction, LeaseTermsQuery port: next horizon.
- RentPoster, payment allocation, Credit auto-apply, INV-B4, Arrears/Holdovers projections and their proptests: next horizons.
- Add rule blocking overlapping leases on a unit (LeaseOverlapPolicy, INV-L2, plus Lease::effective_range(today): Ended → [start, actualEnd], Signed → [start, end], Active → [start, max(end, today)]; Signed/Active overlap rejected; renewal may overlap only its Active predecessor; holdover blocks; cancelled releases; tests inv_l2_*): held for the next Planning Horizon to keep this one small and reviewable — the Planning Brief and project memory carry the context forward
- Leasing application layer (LeaseRepository port, in-memory adapter, use cases create/sign/cancel/end/renew/change rent, LeaseActivator pass): next horizon; port + adapter + use cases is more than one deliverable.
- In-memory all-or-nothing unit of work with forced-failure rollback test and 'LeaseActivated delivered twice changes nothing' test: next horizon; shaped by the renewal activation command.
- Renewal activation transaction (predecessor Ended/Renewed and renewal Active in one commit): next horizon; depends on unit of work and Leasing application layer.
- LeaseTermsQuery read port (rentFor, dueDay, billablePeriods) + in-memory adapter: next horizon; only consumer is RentPoster (YAGNI gate 2 for now).
- Payment allocation (oldest-first, manual override, allocations on credit-side entries), Credit auto-apply, reversal reopening charges, INV-B4 tests: next horizon, on top of the LeaseLedger built this round.
- RentPoster (idempotent INV-B2 over LeaseTermsQuery, opening-balance cutoff = first period starting on/after trackingStart applied to Lease.billable_periods, actualEnd cut-off, holdover billing through today): next horizon.
- Arrears and Holdovers projections + hand-computed fixture arrears test: next horizon.
- proptest random-sequence suites for INV-B2 (re-running RentPoster) and INV-B4 (allocation with auto and manual allocation and credit application): next horizon; the basic balance/immutability property lands this round with the ledger.
- Clock-injected scenario tests for the 10 in-scope Slice-1 acceptance criteria: as each feature lands.
- noticeDeadline derived value and noticeDays criterion: failed YAGNI gate 1 (out of scope this round).
- DepositAccount, DepositTransfer, WriteOff, Guarantee claims, INV-B6..B9: failed YAGNI gate 1 (Slice 3).
- Tenant/Property/Unit aggregates and CSV import: failed YAGNI gate 1.
- SQLite/SQLCipher persistence, crypto, Tauri shell and UI: failed YAGNI gate 1.

## Required materials
| Material | Why | How to verify |
|---|---|---|
| Rust toolchain and crates.io access | Phase 0 creates the workspace; every phase runs the four cargo gates and fetches thiserror, time and proptest. | `cargo --version` prints 1.99 or newer; `cargo search proptest --limit 1` returns a result. |

## Success criteria
- Done and correct means: (1) the project folder is a local git repo with no remote, holding a Cargo workspace whose only member is the library crate `rentbook-core` (normal deps limited to thiserror and time; proptest dev-only; no Tauri, SQLite, network or crypto); spec §5 shows this layout. (2) `cargo build`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` pass on a clean checkout. (3) A shared kernel provides Money (i64 minor units, one installation currency, checked arithmetic, INV-B5), RentPeriod (YYYY-MM), inclusive DateRange, typed ids and an injected Clock. (4) Leasing has a RentSchedule (rent change from effectiveFrom, retroactive change rejected, INV-L4/L6) and a Lease aggregate with Draft→Signed→Active→Ended, Cancel before start, a derived end reason, a derived Holdover flag, no automatic expiry (ADR 0002) and raw billable_periods (INV-L1/L3/L4/L5). (5) Billing has a LeaseLedger keyed by LeaseId with OpeningBalance, RentCharge, Payment, Adjustment and Reversal entries, idempotent per-period rent charges, balance = Σ entries, and INV-B1/B2/B3/B5/B10 enforced. (6) Every in-scope invariant has a unit test whose name starts with its id (inv_l1_…, inv_b10_…), and a proptest property shows balance = Σ entries and entry immutability under random appends and reversals. (7) Five of Slice 1's acceptance criteria have named passing tests at domain level: reversal audit trail, double rent posting creates one charge, early termination stops billing at actualEnd's period, holdover keeps billing, and rent change from effectiveFrom with retroactive change rejected.
- Add core library workspace and local git: A local git repo (no remote) with a Cargo workspace whose `rentbook-core` crate builds and passes build, test, clippy -D warnings and fmt --check, with spec §5 showing that crate.
- Add shared money, month, date and clock types: A `shared` module exposing Money, Currency, RentPeriod, DateRange, typed ids and Clock, with passing unit tests including the inv_b5_* tests and the calendar boundary tests.
- Add rent schedule with rent change rule: A `leasing::domain::RentSchedule` with rent_for and change_rent, plus passing tests named for INV-L4 and INV-L6 and the retroactive-change rejection.
- Add Lease aggregate with lifecycle and holdover: A `leasing::domain::Lease` aggregate with sign/cancel/activate/end, holdover and raw billable-period queries, and passing tests named for INV-L1, INV-L3, INV-L4 and INV-L5.
- Add append-only lease ledger with reversals: A `billing::domain::LeaseLedger` aggregate with append, reverse and balance, plus passing tests named inv_b1_*, inv_b2_*, inv_b3_*, inv_b10_* and one passing proptest property for balance = Σ entries and entry immutability.

## Alignment preview
The user redirected once, which used 1 of 2 allowed rounds:
- They added a basic ledger to this round.
- They merged the two shared-type steps into one.
- The lease's end reason is now worked out from the end date.
- Cancelling only works before the start date.
- billable_periods returns the raw range, and the opening-balance cutoff moves to rent posting.
- The overlap rule moved to the next horizon.

## Quality gate
- Full path, one critic pass. 1 major (testable-rubrics: a grep check that a correct LeaseLedger could never pass), 0 blockers; healed directly; 10 dimensions passed.
- Fixed (all small, applied directly, no healer call):
  - Billing rubric grep no longer matches the required name LeaseLedger
  - Rent schedule change_rent now explicitly rejects a foreign currency (matches its rubric)
  - Assumption now says INV-L2 is deferred
  - Rust toolchain recorded as a required material
  - RentPoster/Allocation/Arrears marked as next-horizon terms
- Accepted debt (minor):
  - minor yagni-scope: DateRange::overlaps and RentPeriod::due_date are pre-built for the next horizon (noted in rationale)
  - minor phase-blast-radius: shared-kernel phase is the largest; split Money from calendar types if it passes ~400 lines
- Verdict: **passed** after fixes.

## Cost
9 helper calls against a budget of about 12. Stage 3 was run twice because of the redirect, and no healer or blocker-verification call was needed.

## Full analysis
**Domain shape:** business: The round models rules a landlord would recognize: the lease lifecycle, rent posting, allocating payments to charges, credit, opening balances and arrears.

| Term | Meaning |
|---|---|
| Lease | The agreement for one unit with a term, a RentSchedule and a dueDay, moving Draft→Signed→Active→Ended; it never ends automatically, and a renewal is a new Lease linked by renewedFromId. |
| Holdover | A derived flag on an Active lease whose term.end has passed with no renewal or ending recorded; it keeps billing at its last rent and keeps occupying the unit. |
| RentPeriod | One calendar month (YYYY-MM) of a lease for which exactly one RentCharge is owed, due on that month's dueDay. |
| RentSchedule | The append-only list of {effectiveFrom period, amount} for a lease, changed only by ChangeRent from a period not yet charged. |
| LeaseLedger | The append-only list of a lease's money entries (OpeningBalance, RentCharge, Payment, Adjustment and reversals) whose sum is the lease's balance. |
| RentPoster | The idempotent domain service that posts one RentCharge per billable RentPeriod through today for an Active lease, or through actualEnd's period for an Ended one. (Next-horizon term; not built in horizon 01.) |
| Allocation | The part of a Payment (or applied Credit) assigned to a specific open charge, oldest period first by default; whatever is left unassigned is Credit, which auto-applies to the next posted charge. (Next-horizon term; not built in horizon 01.) |
| Arrears | A read-only projection of each lease's outstanding charges whose dueDate is before today; it is computed, never stored. (Next-horizon term; not built in horizon 01.) |
| Leasing | The module that owns leases, their lifecycle and rent schedules. |
| Billing | The module that owns each lease's money ledger; it knows a lease only by its id. |
| Shared kernel | The small value types both modules use: Money, RentPeriod, DateRange, ids and Clock. |
| Build & workspace | The local git repo and Cargo workspace that hold the core crate and its quality gates. |

**Assumptions**
- confirmed: first round = money rules only (leases, rent posting, payments, arrears), no app window
- confirmed: every in-scope invariant gets a unit test, plus property-based random-sequence tests
- confirmed: set up local git, nothing pushed
- confirmed: in-memory repositories; no database this round
- confirmed: rules live in a separate `rentbook-core` library crate; spec §5 layout updated
- confirmed: a Signed lease can be cancelled before it starts: Signed → Ended with endReason Cancelled, no rent ever billed, unit range released
- Only the invariants of the two modules in this round get INV-traced tests: Leasing INV-L1 and INV-L3 to INV-L6 (INV-L2 is deferred with the overlap rule), plus Billing INV-B1, INV-B2 (ledger level), INV-B3, INV-B5 and INV-B10. Deposit, write-off and deduction invariants (INV-B6 to INV-B9) belong to Slice 3.
- The installation currency is a constructor or config value of the core (for example ILS). The Money VO rejects any other currency (INV-B5).
- Tenants exist only as TenantId values on a Lease, and Units only as UnitId values. No Tenant, Property or Unit aggregates.
- The Adjustment entry type is included as a plain manual ledger entry with a note. WriteOff and DepositTransfer entry types are not implemented.
- 'Same transaction' means a synchronous in-memory unit of work: changes staged, then committed or dropped all-or-nothing.
- The domain itself enforces INV-L2 and INV-B2. The §11 unique indexes are a backstop for later.
- 'Today' comes from an injected Clock as a local calendar date. RentPeriod is a calendar month, dueDay is 1 to 28.
- Domain events are in-process synchronous values handled inside the unit of work. No bus framework.
- The noticeDeadline derived value may be added to Lease cheaply; its reminder is not in scope.
- Rust toolchain installed (cargo 1.99); crates.io reachable for proptest, thiserror, time/chrono.

**Risks**
- The in-memory unit of work may not really be atomic; explicit stage, then commit or discard, plus a forced-failure test.
- Repository ports could be shaped around in-memory convenience; ports should return owned values and Result with an infrastructure-error variant from the start.
- Allocation rules tangle with reversal: reversing a payment must reverse its allocations, including auto-applied credit allocations, and reopen exactly those charges.
- Off-by-one period rules: first period on/after trackingStart; opening-balance period; early termination through actualEnd's period; holdover through today's period.
- INV-L2 range rules are subtle (Active = [start, max(end, today)], renewal overlap only with its own Active predecessor); Clock-dependent tests needed.
- Spec gaps may force decisions (ChangeRent before term.start or on Ended lease; opening-balance date before term.start; ending a Signed lease before activation); write choices back into the spec.
- Scope pressure for a Rust learner; avoid Rc<RefCell> sprawl.
- Quality bar 'every invariant' vs deferred INV-B6..B9 must be stated in the roadmap.
- Test fixtures must use invented names and amounts, never real tenant data.
