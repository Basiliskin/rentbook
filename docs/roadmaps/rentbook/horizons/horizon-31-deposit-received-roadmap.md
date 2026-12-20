# Horizon 31 — Deposit received (Rentbook)

## 🎯 What are we trying to achieve?

Each lease gets its own deposit record, kept apart from rent. The landlord records deposit money when it actually arrives, in full or in parts, and can undo a wrong entry; the original stays listed. The lease page shows **Agreed deposit**, **Held** and **Still to come**, all calculated in Rust.

## 🧠 Why does this change need to happen?

A lease can say "deposit 4400 EUR", but the app has no way to record that the money came in. The only money form is Record payment, and a deposit entered there becomes rent Credit, which is wrong: a deposit is money held for the tenant and owed back, never income (GLOSSARY, spec §6).

## At a glance

- Phases: 5
- Complexity: Medium (five medium steps, one new migration, gate fixed one blocker and two majors in place)
- Main risk: the word "Held" already means a lease not yet charged rent (LeaseTracking::Held); deposit code must use distinct names (DepositHold, deposit_held)
- Testing focus: refusals at their exact limits, undo once only, INV-B6 by proptest, upgrade from a 0013 vault, the page computing no numbers, rent figures unchanged by a deposit

## Order of work

```
Phase 1 — Add DepositAccount with Hold and Hold reversal rules
        ↓  (the use cases call the account's rules)
Phase 2 — Add deposit view, record and undo use cases
        ↓  (the store persists what the use cases save)
Phase 3 — Store deposit accounts with migration 0014
        ↓  (the commands run the use cases over the vault)
Phase 4 — Add deposit commands and IPC contract
        ↓  (the page calls the commands)
Phase 5 — Show deposit with record and undo on lease page
```

```mermaid
graph TD
  P0["Add DepositAccount with Hold and Hold reversal rules (deposit-account-domain)"]
  P1["Add deposit view, record and undo use cases (deposit-use-cases)"]
  P2["Store deposit accounts with migration 0014 (deposit-store)"]
  P3["Add deposit commands and IPC contract (deposit-commands)"]
  P4["Show deposit with record and undo on lease page (deposit-lease-page)"]
  P0 --> P1
  P1 --> P2
  P2 --> P3
  P3 --> P4
```

### Phase 1 — Add DepositAccount with Hold and Hold reversal rules

Technical ID: `deposit-account-domain` · Billing · domain · medium

**Goal** — Give Billing a pure, append-only DepositAccount per lease that records Holds (deposit money received) and Hold reversals (undo of a mistaken Hold), enforcing every deposit rule in Rust. A tested DepositAccount aggregate in rentbook-core Billing (billing/domain/deposit_account.rs) whose Hold, Hold reversal and restore rules are each covered by an inv_b… test and a proptest property.

**Why** — A deposit is money held for the tenant and owed back, never rent income, so it needs its own record instead of being entered as a rent Payment that turns into Credit. The rules (never below zero, never above the agreed deposit, no Hold on a Draft, no future date, reverse once only) must live in the pure domain core so the app, store and UI cannot bypass them.

**Changes**

- Create billing/domain/deposit_account.rs with a DepositAccount aggregate keyed by LeaseId, holding an ordered list of entries of two kinds only: DepositHold { id, amount: Money, received_on: Date } and DepositHoldReversal { id, reverses: entry id, on: Date }; entry ids are per account, like LedgerEntryId. Name things DepositHold / deposit_held, never plain Held, to avoid confusion with LeaseTracking::Held
- Add `held()` = Σ Holds − Σ reversed Holds and `still_to_come(agreed)` = agreed − held, both computed here so no caller does money arithmetic
- Add `record_hold(agreed, draft, amount, received_on, today)` refusing: a Draft lease; amount ≤ 0; a currency other than the agreed deposit's; amount > agreed − held (so a lease with agreed 0 refuses every Hold); received_on later than `today` (today comes from the caller's injected Clock, the domain never reads the time)
- Add `reverse_hold(entry_id, on)` refusing: an unknown entry; a Hold already reversed; a reversal (a reversal can never be reversed). The original Hold stays in the list
- Add a restore constructor that rebuilds an account from stored entries and re-checks only the account's own rules: INV-B6 (held never below 0), unique entry ids, each reversal names a Hold, a Hold reversed at most once. The not-over-agreed cap is checked only in record_hold (the agreed deposit cannot change once signed; a failed load must never block Undo)
- Add BillingError variants (or a DepositError) for each refusal, with plain messages and no ids
- Unit tests named for each invariant: inv_b6_… (held ≥ 0 after any reversal), and the next free billing ids from INV-B15 on, e.g. inv_b15_… received never exceeds agreed, inv_b16_… a Hold needs a positive amount, inv_b17_… Hold refused on Draft, accepted on Signed/Active/Ended (Cancelled included), inv_b18_… reverse once, a reversal is never reversed and the original stays visible, inv_b19_… received date not in the future; exact numbering follows decisions.md
- Add crates/rentbook-core/tests/deposit_account_properties.rs: a proptest over random sequences of Hold / reversal / double-reversal / reverse-a-reversal attempts asserting 0 ≤ held ≤ agreed after every step and that restore accepts every reachable account (proptest is already a dev-dependency; no Cargo.toml change)
- In decisions.md: record the INV-B ids actually allocated (INV-B15 onward) and move 'next free billing id' past them. The superseding, reorder and date-rule lines were written at planning (2026-12-19).
- In GLOSSARY.md Deposits section add Hold, Hold reversal, Agreed deposit, Held (deposit) and Still to come, with a note that Held here is unrelated to a Held lease

**Files / areas**

- `crates/rentbook-core/src/billing/domain/deposit_account.rs`
- `crates/rentbook-core/src/billing/domain/errors.rs`
- `crates/rentbook-core/src/billing/domain/mod.rs`
- `crates/rentbook-core/tests/deposit_account_properties.rs`
- `docs/roadmaps/rentbook/decisions.md`
- `GLOSSARY.md`

**How to verify**

- **Every Hold refusal fires at its exact boundary** — crates/rentbook-core/src/billing/domain/deposit_account.rs has unit tests that record a Hold of exactly agreed - held (accepted) and of agreed - held + 1 minor unit (refused)
- **Hold reversal is append-only and reverses once** — A test reverses a Hold and asserts the entry list grew by one and still contains the original Hold unchanged (same id, amount, date)
- **INV-B6 and restore re-checks are tested, including by proptest** — A test whose name starts with `inv_b6_` exists in crates/rentbook-core and asserts held stays >= 0
- **Pure domain layer with names distinct from a Held lease** — `grep -n 'use ' crates/rentbook-core/src/billing/domain/deposit_account.rs` shows no `crate::application`, `crate::leasing`, `std::fs`, `std::time::SystemTime` or `OffsetDateTime::now`

**Done when** — A tested DepositAccount aggregate in rentbook-core Billing (billing/domain/deposit_account.rs) whose Hold, Hold reversal and restore rules are each covered by an inv_b… test and a proptest property. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**

- g7: pure domain code using only time and thiserror; no new dependency (proptest is an existing dev-dependency)
- g17: INV-B6 and each new INV-B15+ id has a unit test named inv_b<n>_…, plus a proptest property
- g19: no SQL, IO or Clock reading in the domain; append-only — entries are never edited or removed, corrections are reversals
- g16: test amounts and dates are invented, no real names
- g21: GLOSSARY entries added; code and messages say Deposit, never Security/guarantee or income
- g22: decisions.md read and the superseding / reorder / INV / date-rule lines are written in this phase
- g2: field names (amount, received_on, reverses) hold no path/dir/folder
- g8: fmt and clippy -D warnings pass
- g9: cargo test --workspace --locked passes

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| hold-refusals-at-boundaries | DepositAccount::record_hold accepts exactly the Holds the user's answers allow and refuses the rest at the precise edge: a Draft lease, amount <= 0, a currency other than the agreed deposit's, amount > agreed - held, and received_on later than the today passed in. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/src/billing/domain/deposit_account.rs has unit tests that record a Hold of exactly agreed - held (accepted) and of agreed - held + 1 minor unit (refused)<br>A test records a Hold on an account whose agreed deposit is 0 and asserts it is refused<br>A test records a Hold dated exactly `today` (accepted) and `today` + 1 day (refused); the domain takes `today` as a parameter and the file contains no `OffsetDateTime::now` or other clock read<br>A test refuses amount 0 and a negative amount, and a test refuses a Hold whose currency differs from the agreed deposit's<br>A test shows a Hold refused with draft = true and accepted with draft = false (the Signed/Active/Ended/Cancelled distinction is made by the caller's flag, not re-derived here)<br>Each refusal returns its own error variant (no single catch-all variant shared by two refusals), so the command layer can word them differently | The cap check uses `>=` so recording exactly the remaining amount is refused<br>The future-date check compares against the term start or the lease's dates instead of the `today` argument<br>Agreed deposit 0 is special-cased as 'no cap' and Holds go through<br>Two refusals (over agreed and wrong currency) share one variant, so the screen cannot tell the landlord which rule was broken | 8 |
| reverse-once-append-only | reverse_hold appends a DepositHoldReversal naming its Hold and never edits or removes an entry; the original Hold stays in the entry list; a Hold reversed once cannot be reversed again; a reversal can never be reversed; an unknown entry id is refused. This mirrors LeaseLedger::reverse (CannotReverseReversal / AlreadyReversed). Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | A test reverses a Hold and asserts the entry list grew by one and still contains the original Hold unchanged (same id, amount, date)<br>A test reverses the same Hold twice and asserts the second call is refused with an 'already reversed' error and the entry count did not change<br>A test passes a reversal's own id to reverse_hold and asserts it is refused<br>A test passes an id no entry has and asserts it is refused<br>deposit_account.rs exposes no `&mut` access to stored entries and no method that removes or replaces an entry (search for `remove`, `retain`, `iter_mut`, `entries_mut`)<br>After reverse then a fresh Hold, a Hold of exactly the full agreed amount is accepted (the reversed Hold's amount is released) | reverse_hold deletes the Hold from the Vec instead of appending a reversal, so held drops but the history is lost<br>The double-reversal check looks only at the last entry, so reversing Hold #1 after Hold #2 was reversed slips through<br>A refused reverse_hold still appends the reversal before returning the error | 8 |
| held-invariants-and-restore | held() = sum of Holds minus sum of reversed Holds never goes below 0 (INV-B6) and never above the agreed deposit through record_hold; the restore constructor rebuilds an account from stored entries and re-checks only the account's own rules (INV-B6, unique ids, each reversal names a Hold, at most one reversal per Hold) and NOT the cap, by the 2026-12-19 choice. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | A test whose name starts with `inv_b6_` exists in crates/rentbook-core and asserts held stays >= 0<br>crates/rentbook-core/tests/deposit_account_properties.rs contains a proptest over random sequences of Hold, reversal, double-reversal and reverse-a-reversal attempts that asserts 0 <= held <= agreed after every step and that restoring the reached entries gives an equal account<br>Restore tests refuse: a reversal naming an unknown id, a reversal naming another reversal, two reversals of one Hold, duplicate entry ids<br>A restore test feeds stored Holds whose total exceeds a smaller agreed amount and asserts restore ACCEPTS them (the cap is not re-checked on load, so Undo is never blocked)<br>Each new rule id from INV-B15 on that this phase introduces has at least one test named `inv_b<n>_…` (check with `grep -rn 'fn inv_b1[5-9]' crates/rentbook-core`) | Restore re-applies record_hold for each stored Hold, which silently re-checks the cap and would refuse to open a vault<br>The proptest only generates valid sequences, so double reversals and reverse-a-reversal are never exercised<br>held() is computed as the sum of all entry amounts with reversals stored as negative Holds, so a reversal of an unknown id still lowers held | 8 |
| domain-purity-and-naming | deposit_account.rs is domain code: it imports only from std, `time`, `thiserror` and crate::shared / billing::domain, reads no clock, does no IO, and touches neither LeaseLedger nor LeaseTracking. Its names (DepositHold, deposit held) never collide with LeaseTracking::Held, and messages say Deposit, never security, guarantee or income. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | `grep -n 'use ' crates/rentbook-core/src/billing/domain/deposit_account.rs` shows no `crate::application`, `crate::leasing`, `std::fs`, `std::time::SystemTime` or `OffsetDateTime::now`<br>deposit_account.rs never mentions `LeaseLedger`, `EntryKind` or `LeaseTracking`; no new EntryKind variant is added in ledger_entry.rs<br>No public type or variant in the new code is named plain `Held` or `Hold` alone without the `Deposit` prefix (e.g. `DepositHold`, not `Held`)<br>Error messages for the new variants contain no `{0:?}`-style id and use the word 'deposit'; none says 'security', 'guarantee' or 'income'<br>GLOSSARY.md's Deposits section defines Hold, Hold reversal, Agreed deposit, Held and Still to come, and the Held entry says it is unrelated to a Held lease | The aggregate is modelled as a new EntryKind::DepositHold in the LeaseLedger, so a deposit becomes ledger Credit<br>A variant named `Held` is added next to LeaseTracking::Held, so `use billing::domain::*` makes the two ambiguous<br>record_hold calls a clock helper to get today instead of taking it as an argument | 8 |

Healer hint: The likeliest miss is the restore path re-checking the agreed-deposit cap or an off-by-one on the cap/date boundary; replay stored entries without calling record_hold's cap check and add the exact-boundary accept/refuse tests.

</details>

### Phase 2 — Add deposit view, record and undo use cases

Technical ID: `deposit-use-cases` · Billing · application · medium

**Goal** — Add the Billing application layer for deposits: a DepositAccountRepository port and three use cases — read a lease's deposit view, record a Hold, reverse a Hold — reading the agreed deposit only through LeaseTermsQuery. The deposit use cases (deposit_view, record_deposit_hold, reverse_deposit_hold) in billing/application/deposit_account.rs, fed by Leasing's new deposit_terms read and a DepositAccountRepository port, tested against in-memory doubles.

**Why** — The domain rules need an entry point that loads the lease's account, asks Leasing for the agreed deposit and Draft flag, applies the rule with today's date from the injected Clock, and saves the result. A repository port (an interface the store implements later) keeps core free of SQL. It also widens Leasing's read port (deposit_terms: agreed deposit and a draft flag), because these use cases are its only consumer.

**Changes**

- Add a separate method to LeaseTermsQuery, e.g. `deposit_terms(lease_id) -> Result<Option<DepositTerms>, AppError>`, returning a small value struct `DepositTerms { lease_id, agreed: Money, draft: bool }` (None for an unknown lease); leave LeaseStanding and lease_standing untouched so 'ended' keeps meaning every end reason, Cancelled and Renewed included (INV-B9, INV-B12)
- Implement it in RepositoryLeaseTerms from Lease::deposit() and LeaseStatus (draft = status is Draft; Signed, Active and Ended, any end reason, are not draft)
- Export DepositTerms from leasing/application/mod.rs
- Implement the new method in every test double of LeaseTermsQuery (the Terms doubles in billing/application/arrears.rs and write_off.rs, and any in lease_account.rs / rent_poster.rs tests) so the workspace compiles
- Add unit tests next to lease_terms_query.rs: a Draft lease reports draft=true with its agreed deposit; Signed, Active, Ended and Ended+Cancelled report draft=false; an unknown lease gives None; lease_standing results are unchanged for the same leases
- In billing/application/ports.rs add DepositAccountRepository { get(lease_id) -> Option<DepositAccount>, save(account) } with DepositAccountRepositoryError::Storage, and its From impl into AppError in application/error.rs (~95-110), mirroring LeaseLedgerRepository
- Create billing/application/deposit_account.rs with `deposit_view(terms, deposits, lease_id)` returning a DepositView { agreed, held, still_to_come, entries (each Hold with amount, date and whether it is reversed; each reversal naming its Hold's entry) } computed entirely by the domain; unknown lease -> LeaseNotFound, like lease_ledger_view; a lease with no stored account reads as empty (held 0, still to come = agreed); it takes shared borrows only
- Add `record_deposit_hold(terms, deposits, lease_id, amount, received_on, today)` and `reverse_deposit_hold(terms, deposits, lease_id, entry_id, today)` returning the new DepositView; the received date is a required parameter (no default), and `today` is passed in from the caller's Clock
- Add a BrokenDeposits double in application/broken_storage.rs and tests that a storage fault surfaces as a redacted storage error
- Tests with in-memory doubles: view of a fresh lease; record then view; refusal on Draft, over agreed, zero amount, future date; reverse then record again up to exactly agreed; reverse twice refused; an inv_b… test (next free id) that deposit_view writes nothing; nothing is written to LeaseLedger by any deposit use case

**Files / areas**

- `crates/rentbook-core/src/leasing/application/lease_terms_query.rs`
- `crates/rentbook-core/src/leasing/application/mod.rs`
- `crates/rentbook-core/src/billing/application/arrears.rs`
- `crates/rentbook-core/src/billing/application/write_off.rs`
- `crates/rentbook-core/src/billing/application/lease_account.rs`
- `crates/rentbook-core/src/billing/application/rent_poster.rs`
- `crates/rentbook-core/src/billing/application/deposit_account.rs`
- `crates/rentbook-core/src/billing/application/ports.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `crates/rentbook-core/src/application/error.rs`
- `crates/rentbook-core/src/application/broken_storage.rs`
- `src-tauri/src/error.rs`

**How to verify**

- **Leasing is read only through a widened LeaseTermsQuery** — `grep -n 'leasing::' crates/rentbook-core/src/billing/application/deposit_account.rs` shows only `leasing::application::{LeaseTermsQuery, DepositTerms}` (no `leasing::domain`, no `LeaseRepository`)
- **View, record and undo use cases return Rust-computed views and write only the deposit account** — Tests with in-memory doubles: fresh lease view shows held 0 and still_to_come = agreed; record then view shows the Hold; reverse then record again up to exactly agreed is accepted
- **Repository port and storage errors follow the ledger pattern** — crates/rentbook-core/src/billing/application/ports.rs defines DepositAccountRepository and DepositAccountRepositoryError::Storage(String)
- **Application layer stays SQL-free and leaves rent rules untouched** — `cargo tree -p rentbook-core -e normal --depth 1 --locked` still lists only thiserror and time

**Done when** — The deposit use cases (deposit_view, record_deposit_hold, reverse_deposit_hold) in billing/application/deposit_account.rs, fed by Leasing's new deposit_terms read and a DepositAccountRepository port, tested against in-memory doubles. Every check under *How to verify* passes its bar.

**Depends on** — Add DepositAccount with Hold and Hold reversal rules

**Guards**

- g19: Billing reads Leasing only via LeaseTermsQuery::deposit_terms; no SQL in core; LeaseLedger untouched (INV-B1)
- g17: the 'reading the deposit view writes nothing' rule gets its own inv_b… test
- g7: no new dependency in rentbook-core
- g2: DepositView and parameters use names like amount, received_on, entry_id — no path/dir/folder
- g16: invented fixtures only
- g8: fmt and clippy pass
- g9: cargo test --workspace --locked passes
- g2: DepositTerms fields (lease_id, agreed, draft) hold no path/dir/folder names; LeaseStanding and lease_standing unchanged (INV-B9, INV-B12)
- g5: touches src-tauri/src/error.rs only to add a match arm if a new AppError variant is introduced; no plugin or dependency added

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| read-port-only-widening | Billing learns the agreed deposit and the Draft flag only through a new LeaseTermsQuery::deposit_terms returning a small value (agreed Money, draft bool); no Lease, LeaseRepository or LeaseStatus is used in billing/application/deposit_account.rs; lease_standing and LeaseStanding are unchanged, so 'ended' keeps meaning every end reason. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | `grep -n 'leasing::' crates/rentbook-core/src/billing/application/deposit_account.rs` shows only `leasing::application::{LeaseTermsQuery, DepositTerms}` (no `leasing::domain`, no `LeaseRepository`)<br>The LeaseStanding struct and lease_standing body in crates/rentbook-core/src/leasing/application/lease_terms_query.rs are byte-identical to before (still `ended: lease.status() == LeaseStatus::Ended`)<br>Unit tests next to lease_terms_query.rs: a Draft lease gives draft = true with its agreed deposit; Signed, Active, Ended and an Ended lease cancelled before it started give draft = false; an unknown id gives None<br>Every implementor of LeaseTermsQuery compiles with the new method: RepositoryLeaseTerms and the `Terms` test doubles in billing/application/arrears.rs and write_off.rs | deposit_terms maps Cancelled to draft = true because a cancelled lease 'never started', so the landlord cannot record a deposit to refund later<br>lease_standing is widened with a `status` field instead of adding a separate method, and arrears/write-off code now reads it<br>The use case calls `leases.get(id)` on a LeaseRepository passed in alongside the port | 8 |
| use-case-behaviour | deposit_view, record_deposit_hold and reverse_deposit_hold load the lease's account, apply the domain rule with `today` passed in, save through DepositAccountRepository, and return a DepositView whose agreed, held and still_to_come all come from the domain. An unknown lease gives AppError::LeaseNotFound (as lease_ledger_view does); a lease with no stored account reads as empty (held 0, still to come = agreed). Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | Tests with in-memory doubles: fresh lease view shows held 0 and still_to_come = agreed; record then view shows the Hold; reverse then record again up to exactly agreed is accepted<br>Tests refuse: a Draft lease, an amount over still to come, amount 0, a received date after `today`, and reversing the same Hold twice; after each refusal the repository double holds no new save<br>An unknown lease id returns `AppError::LeaseNotFound` from all three use cases<br>A test named `inv_b<n>_…` (next free billing id) asserts deposit_view performs no save on the deposit repository<br>No deposit use case takes or writes a LeaseLedgerRepository or LeaseTrackingRepository (check the function signatures)<br>record_deposit_hold and reverse_deposit_hold take `today: Date` as a parameter and the received date as a required `Date` (not `Option<Date>`) | record_deposit_hold saves the account even when the domain refuses, leaving a half-written Hold<br>The view computes still_to_come as `agreed.minor() - held.minor()` in the use case instead of asking the domain<br>An unknown lease silently returns an empty view (agreed 0) instead of LeaseNotFound<br>received_on defaults to `today` when missing, contradicting the 'starts empty and required' answer | 8 |
| port-and-error-redaction | DepositAccountRepository mirrors LeaseLedgerRepository (get/save, a Storage error) and its error converts into AppError::Storage through a From impl in application/error.rs; storage faults surface redacted, tested with a BrokenDeposits double in application/broken_storage.rs. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/src/billing/application/ports.rs defines DepositAccountRepository and DepositAccountRepositoryError::Storage(String)<br>crates/rentbook-core/src/application/error.rs has `impl From<DepositAccountRepositoryError> for AppError` mapping Storage to `AppError::Storage`<br>A test using BrokenDeposits asserts each deposit use case returns `AppError::Storage` and does not panic<br>If deposit refusals use a new error enum rather than BillingError variants, AppError gains a variant and src-tauri/src/error.rs's exhaustive `From<AppError>` match gains its arm in this same phase, so `cargo build --workspace` passes | A new `DepositError` is wrapped in AppError but src-tauri/src/error.rs is left for the commands phase, so the workspace stops compiling between phases<br>The repository error carries a lease id that later reaches the webview | 8 |
| application-layer-boundary | The new application code depends only on core domain types and ports: no SQL, no IO, no clock read, no new dependency; existing rent behaviour (arrears, write-off, payments, ledger view) is unchanged. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | `cargo tree -p rentbook-core -e normal --depth 1 --locked` still lists only thiserror and time<br>`grep -rn 'SELECT\\|rusqlite\\|now()' crates/rentbook-core/src/billing/application/deposit_account.rs` finds nothing<br>Existing tests in billing/application/arrears.rs, write_off.rs and lease_account.rs pass with only the new trait method added to their doubles (no assertion changed) | The arrears Terms double is changed to compute `ended` from a new status field and an arrears assertion is edited to match<br>deposit_account.rs reads the local date to fill `today` when the caller passes none | 8 |

Healer hint: Most likely the trait gains a required method and a test double is missed, or Cancelled leaks into draft = true; add deposit_terms to every LeaseTermsQuery impl and test Ended+Cancelled explicitly.

</details>

### Phase 3 — Store deposit accounts with migration 0014

Technical ID: `deposit-store` · Billing · infrastructure · medium

**Goal** — Persist DepositAccounts in the encrypted SQLite vault through a new append-only table, a SQLite repository and a deposits() unit-of-work accessor, with an upgrade test from a 0013 vault. Deposit accounts persist in the vault: SqliteDepositAccountRepository over migration 0014, reached through UnitOfWorkTransaction::deposits(), passing the shared contract suite and an upgrade test from a 0013 vault.

**Why** — Deposit records must survive restarts, backups and restores like the rent ledger. The database schema is changed only by adding a numbered migration file; the unit of work (the object that groups repository writes into one transaction) needs a new accessor so commands can reach the deposit repository alongside the lease repository.

**Changes**

- Add new file migrations/0014_billing_deposits.sql: an append-only deposit entry table keyed (lease_id, entry_id) with kind TEXT, amount INTEGER minor units, currency TEXT, date TEXT, reverses_entry_id nullable, and no foreign key to leasing_lease (same as 0003_billing); bump `static MIGRATIONS: [Migration; 12]` to 13; edit no applied migration
- Map entry kinds with fixed match strings in mapping/billing.rs (UPPER_SNAKE like the ledger kinds, e.g. 'DEPOSIT_HOLD', 'DEPOSIT_HOLD_REVERSAL'), never Display/to_string, with a round-trip test
- Create deposit_repository.rs: SqliteDepositAccountRepository implementing DepositAccountRepository, append-only save that checks the stored entries are a prefix of the new ones (like SqliteLeaseLedgerRepository::write), load through the domain restore constructor so INV-B6 and the account's own rules are re-checked (the cap is not, by the 2026-12-19 choice)
- Add `deposits() -> (&mut dyn DepositAccountRepository, &dyn LeaseRepository)` to UnitOfWorkTransaction in core, implemented for InMemoryUnitOfWork (a new BTreeMap stage) and SqliteTransaction (a new repo field) in this same phase so the workspace compiles
- Add application/contract_deposits.rs to the shared unit_of_work_contract! suite (save, reload, append-only refusal of a rewritten entry, rollback on error) and run it for InMemory and the SqliteHarness
- Add tests/deposit_migration.rs: open a vault built at 0013 with leases, apply 0014, every lease reads an empty deposit account and existing ledger data is unchanged
- Update the pinned migration version lists that stop at 13 (tests/expense_migration.rs:109, ledger_repository.rs:186, lease_repository.rs:482, vendor_migration.rs:110) to include 14

**Files / areas**

- `crates/rentbook-store/src/migrations/0014_billing_deposits.sql`
- `crates/rentbook-store/src/migrations/mod.rs`
- `crates/rentbook-store/src/deposit_repository.rs`
- `crates/rentbook-store/src/mapping/billing.rs`
- `crates/rentbook-store/src/unit_of_work.rs`
- `crates/rentbook-store/src/lib.rs`
- `crates/rentbook-core/src/application/unit_of_work.rs`
- `crates/rentbook-core/src/application/contract_deposits.rs`
- `crates/rentbook-store/tests/deposit_migration.rs`
- `crates/rentbook-store/tests/unit_of_work_contract.rs`
- `crates/rentbook-core/src/application/mod.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `crates/rentbook-store/tests/ledger_repository.rs`
- `crates/rentbook-store/tests/lease_repository.rs`
- `crates/rentbook-store/tests/expense_migration.rs`
- `crates/rentbook-store/tests/vendor_migration.rs`

**How to verify**

- **Migration 0014 is a new append-only table and nothing applied is edited** — `git diff --stat` shows no change under crates/rentbook-store/src/migrations/ except the new 0014 file and mod.rs
- **Kind mapping uses fixed strings and save only appends** — mapping/billing.rs has a deposit kind to-text and from-text pair of `match` arms with string literals, an unknown text returns a MappingError, and a round-trip test lists every kind
- **Load goes through the domain restore and re-checks INV-B6 but not the cap** — A store test (name starts `inv_b6_`) writes raw rows where a reversal names a missing Hold, or a Hold is reversed twice, and asserts get() returns an error, not an account
- **deposits() joins both units of work and a 0013 vault upgrades cleanly** — crates/rentbook-core/src/application/contract_deposits.rs cases are listed in the `unit_of_work_contract!` macro in contract.rs, so `cargo test -p rentbook-store --test unit_of_work_contract` and the in-memory run both execute them

**Done when** — Deposit accounts persist in the vault: SqliteDepositAccountRepository over migration 0014, reached through UnitOfWorkTransaction::deposits(), passing the shared contract suite and an upgrade test from a 0013 vault. Every check under *How to verify* passes its bar.

**Depends on** — Add deposit view, record and undo use cases

**Guards**

- g18: new file 0014_billing_deposits.sql, MIGRATIONS array 12→13, no applied migration edited, upgrade test from a 0013 vault, fixed match strings for kinds, pinned version lists updated
- g19: SQL only in rentbook-store; append-only table; no FK into Leasing's table
- g17: restore re-check of INV-B6 is covered by an inv_b6_… store test; the cap is not re-checked on load
- g16: test vaults use invented names and amounts
- g14: no test touches ~/Library/Application Support/app.rentbook.desktop; the first real unlock with 0014 is a user hand check (copy the vault folder first)
- g7: rentbook-core still depends only on thiserror and time
- g8: fmt and clippy pass
- g9: cargo test --workspace --locked passes
- g2: the store adds no command; DepositAccount fields reachable from later DTOs carry no path/dir/folder names.

**Rollback** — Before release, drop the phase's commit (migration 0014 and its array entry together). After any vault has opened with 0014, never delete the migration; add a later migration instead.

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| migration-0014-shape | Schema changes come only from a new file 0014_billing_deposits.sql registered as version 14 in a MIGRATIONS array grown from 12 to 13; applied migrations 0002-0013 are byte-identical; the table stores amount as INTEGER minor units plus TEXT currency, kind as fixed text, is keyed (lease_id, entry_id), and has no foreign key to leasing_lease. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | `git diff --stat` shows no change under crates/rentbook-store/src/migrations/ except the new 0014 file and mod.rs<br>crates/rentbook-store/src/migrations/mod.rs declares `[Migration; 13]` and its last entry is `Migration::new(14, include_str!("0014_billing_deposits.sql"))`<br>0014_billing_deposits.sql has `PRIMARY KEY (lease_id, entry_id)`, an INTEGER amount column, a TEXT currency column, a nullable reverses column, and contains no `REFERENCES leasing_lease`<br>The pinned version lists in crates/rentbook-store/tests/ledger_repository.rs, lease_repository.rs, expense_migration.rs and vendor_migration.rs end in `13, 14]` | The deposit table is added by editing 0003_billing.sql, which already-opened vaults never re-run<br>The table has `REFERENCES leasing_lease(id)`, so discarding a Draft lease with a deposit row fails<br>Amounts are stored as REAL | 8 |
| fixed-mapping-and-append-only-save | Entry kinds are written and read with fixed match strings in mapping/billing.rs in the same UPPER_SNAKE style as the ledger kinds (e.g. 'DEPOSIT_HOLD', 'DEPOSIT_HOLD_REVERSAL'), never Display/to_string; SqliteDepositAccountRepository::save refuses a new account whose entries do not start with the stored entries, like SqliteLeaseLedgerRepository::write, and inserts only the new tail. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | mapping/billing.rs has a deposit kind to-text and from-text pair of `match` arms with string literals, an unknown text returns a MappingError, and a round-trip test lists every kind<br>`grep -n 'to_string()\\|format!' crates/rentbook-store/src/deposit_repository.rs` shows no use for the kind column<br>A test saves an account, then saves a version with a rewritten earlier entry, and asserts the second save is refused and the stored rows are unchanged<br>A test saves twice with one new entry each time and asserts the table holds each entry exactly once | save deletes all rows for the lease and re-inserts them, which passes round-trip tests but breaks append-only<br>Kinds are written with `format!("{:?}", kind)`, so renaming a Rust variant silently changes stored data<br>Lowercase 'hold' is used while every other billing kind is UPPER_SNAKE, and the from-text arm only accepts one casing | 8 |
| load-rechecks-account-rules | Reading an account builds it through the domain restore constructor, so stored rows that break INV-B6 or the reversal rules are refused as storage damage, while stored Holds above a lease's agreed deposit still load (the cap is a record-time rule only). Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | A store test (name starts `inv_b6_`) writes raw rows where a reversal names a missing Hold, or a Hold is reversed twice, and asserts get() returns an error, not an account<br>A store test writes raw Hold rows totalling more than the lease's agreed deposit and asserts get() returns the account<br>deposit_repository.rs never constructs a DepositAccount except through the domain restore constructor (grep shows no direct struct literal) | Rows are mapped straight into entries with no restore call, so a corrupt reversal is accepted<br>The repository reads the lease's agreed deposit and refuses to load an over-cap account, which would block Undo | 8 |
| unit-of-work-and-upgrade | UnitOfWorkTransaction gains deposits() implemented for InMemoryUnitOfWork (staged and rolled back with the run) and SqliteTransaction; the shared contract suite runs the same deposit cases against both; an automated test opens a vault built at schema 13 with leases and ledger rows, applies 0014, and finds every lease with an empty deposit account and the ledger unchanged. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | crates/rentbook-core/src/application/contract_deposits.rs cases are listed in the `unit_of_work_contract!` macro in contract.rs, so `cargo test -p rentbook-store --test unit_of_work_contract` and the in-memory run both execute them<br>A contract case saves a Hold inside a run that then fails, and asserts the committed deposit account is unchanged (rollback)<br>crates/rentbook-store/tests/deposit_migration.rs builds a vault with migrations up to 13, inserts invented leases and ledger rows, reopens with the full list, and asserts last version 14, every lease's deposit account is empty, and ledger rows are identical<br>No test path points under `~/Library/Application Support/app.rentbook.desktop` (all vaults live in TempDir) | InMemoryUnitOfWork writes deposits straight to the committed map, so a failed run leaves a Hold behind and only the SQLite harness catches it<br>The upgrade test starts from a fresh vault at the latest schema, so it never exercises 0013 -> 0014<br>contract_deposits.rs is added but its cases are not added to the macro list, so they never run | 8 |

Healer hint: The usual failure is the contract cases not wired into the unit_of_work_contract! macro or the in-memory deposits stage bypassing rollback; list the cases in contract.rs and stage deposits in the same BTreeMap-of-Option pattern as ledgers.

</details>

### Phase 4 — Add deposit commands and IPC contract

Technical ID: `deposit-commands` · Billing · interface · medium

**Goal** — Expose get_lease_deposit, record_deposit_hold and reverse_deposit_hold as Tauri commands with redacted errors, and mirror them in the UI's IPC contract. Three registered deposit Tauri commands (get_lease_deposit, record_deposit_hold, reverse_deposit_hold) mirrored in ui/src/ipc/contract.ts, covered by src-tauri/tests/deposit_commands.rs.

**Why** — The React screens can only reach Rust through registered Tauri commands (the app's IPC, inter-process calls between the web view and Rust). Each new command must be registered in three places, counted in pinned tests and mirrored in the TypeScript contract, or the gate fails.

**Changes**

- In commands/billing.rs add `pub async fn get_lease_deposit(lease_id)`, `record_deposit_hold(lease_id, amount, received_on)` and `reverse_deposit_hold(lease_id, entry_id)`, each using spawn_blocking and session.with_store(|store, today| …) with `today` from the injected Clock; received_on is a required ISO date parsed with the existing parse_date helper; amount uses installation_money; each returns a DepositViewDto (agreed, held, still_to_come as minor units plus currency, and the entries)
- Add the three names to build.rs COMMANDS, generate_handler! in lib.rs and capabilities/default.json
- Raise the pinned command count from 64 to 67 in src-tauri/tests/commands.rs:671 and :712 and src-tauri/tests/no_path_commands.rs:613
- Map the deposit refusals in error.rs billing_refusal (~line 364) to existing ErrorKinds (Validation for amount/date, Domain for Draft, over agreed, already reversed) with plain, id-free messages (e.g. 'More than the deposit still to come'); add a new ErrorKind only if the screen must tell refusals apart, keeping ERROR_KINDS order in step
- Add src-tauri/tests/deposit_commands.rs modelled on payment_commands.rs: record on a Signed and on a Cancelled lease, refusal on a Draft, over agreed, future date and double undo; the view after undo; ledger, arrears and overview unchanged by a Hold
- Mirror the three commands, their argument keys (COMMAND_ARG_KEYS) and the DepositViewDto type in ui/src/ipc/contract.ts; contract.test.ts passes against lib.rs

**Files / areas**

- `src-tauri/src/commands/billing.rs`
- `src-tauri/src/error.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/no_path_commands.rs`
- `src-tauri/tests/deposit_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/ipc/contract.test.ts`

**How to verify**

- **Three commands are registered everywhere and pinned at 67** — src-tauri/tests/commands.rs asserts 67 at both former 64 sites and src-tauri/tests/no_path_commands.rs asserts `count, 67`
- **Each deposit refusal reaches the screen as its own plain, id-free message** — src-tauri/src/error.rs billing_refusal (or the deposit equivalent) has an explicit arm for each deposit variant: over still to come, not positive, Draft lease, future date, already reversed / cannot reverse a reversal, unknown entry
- **DepositViewDto carries Rust-computed numbers and today comes from the session clock** — The DTO in src-tauri/src/commands/billing.rs is `#[serde(rename_all = "camelCase")]` and its fields are filled from the core DepositView without arithmetic (no `-` between money values in the From impl)
- **A Hold changes no rent figure and works on Signed and Cancelled leases** — src-tauri/tests/deposit_commands.rs records a Hold on an Active lease and asserts get_lease_ledger's lines and closing balance, the arrears list and the overview summary are equal before and after

**Done when** — Three registered deposit Tauri commands (get_lease_deposit, record_deposit_hold, reverse_deposit_hold) mirrored in ui/src/ipc/contract.ts, covered by src-tauri/tests/deposit_commands.rs. Every check under *How to verify* passes its bar.

**Depends on** — Store deposit accounts with migration 0014

**Guards**

- g1: each command is a pub async fn with spawn_blocking, listed in build.rs COMMANDS, generate_handler! and capabilities; count raised 64→67 in commands.rs (twice) and no_path_commands.rs:613
- g2: parameter and DTO names (lease_id, amount, received_on, entry_id, agreed, held, still_to_come) contain no path/dir/folder; no path types
- g3: commands, argument keys and DTO mirrored in contract.ts in the same phase; errors redacted with no ids
- g5: no plugin or dependency added
- g15: no network code
- g16: invented fixtures
- g19: no SQL in src-tauri; the date comes from the injected Clock only
- g8: fmt and clippy pass
- g9: cargo test --workspace --locked passes
- g10: UI typecheck, vitest and build pass with the updated contract
- g4: no UI styling in this phase; only contract.ts types change, CSP untouched.
- g13: DTO returns agreedMinor, heldMinor and stillToComeMinor from Rust; contract.ts adds types only, no arithmetic.
- g17: the command tests reuse the core inv_ tests; no new invariant is introduced at this layer.
- g20: the reverse command is the undo; its in-page Yes / Cancel is built in the lease page phase per the user's 2026-12-19 answer.

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| command-wiring | get_lease_deposit, record_deposit_hold and reverse_deposit_hold are each a `pub async fn` with spawn_blocking, listed in build.rs COMMANDS, generate_handler! and capabilities/default.json, and the three pinned counts move from 64 to 67; contract.ts COMMAND_ARG_KEYS mirrors their camelCase arguments. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | src-tauri/tests/commands.rs asserts 67 at both former 64 sites and src-tauri/tests/no_path_commands.rs asserts `count, 67`<br>ui/src/ipc/contract.ts COMMAND_ARG_KEYS has `get_lease_deposit: ["leaseId"]`, `record_deposit_hold: ["leaseId", "amount", "receivedOn"]` and `reverse_deposit_hold: ["leaseId", "entryId"]` (or the exact camelCase of the Rust parameters)<br>`npm --prefix ui test -- contract` passes, proving the contract matches lib.rs and error.rs | The count is raised in commands.rs but not no_path_commands.rs:613<br>The Rust parameter is `received_on` but contract.ts sends `receivedDate`, so Tauri rejects the call at runtime while typecheck passes | 8 |
| plain-redacted-refusals | Every new deposit refusal maps in src-tauri/src/error.rs to an existing ErrorKind where one fits with a specific plain message; none falls through to billing_refusal's catch-all 'the change breaks one of the rules for these records'; no message contains an id, a Debug format or the word 'held lease'. An unknown lease keeps the existing 'that lease is not on record'. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | src-tauri/src/error.rs billing_refusal (or the deposit equivalent) has an explicit arm for each deposit variant: over still to come, not positive, Draft lease, future date, already reversed / cannot reverse a reversal, unknown entry<br>src-tauri/tests/deposit_commands.rs asserts the exact message for at least: over still to come, Draft lease, future date, double undo<br>No deposit message contains digits from an id, `{:?}` output, or the words 'security', 'guarantee' or 'income'<br>If a new ErrorKind is added, it appears at the same position in ERROR_KINDS in ui/src/ipc/contract.ts as in the Rust enum | New BillingError variants are added but billing_refusal is not touched, so every deposit refusal shows the generic catch-all text<br>The over-cap message interpolates the Money Debug output, e.g. 'Money { minor: 450000, … }' | 8 |
| dto-from-rust-and-clock | DepositViewDto returns agreed, held and stillToCome as integer minor units computed in Rust plus the currency and each entry (id, kind as fixed text, amount, ISO date, reversed flag or the Hold it reverses); record and reverse use `today` from session.with_store, never a date from the webview; received_on is required and parsed with parse_date. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | The DTO in src-tauri/src/commands/billing.rs is `#[serde(rename_all = "camelCase")]` and its fields are filled from the core DepositView without arithmetic (no `-` between money values in the From impl)<br>Entry kind text is produced by a `match` returning string literals (like entry_kind_name), not `format!("{:?}")`<br>record_deposit_hold's `received_on` parameter is `&str` (not Option) passed to parse_date, so an empty string returns 'enter each date as YYYY-MM-DD'<br>deposit_commands.rs records a Hold dated the session's today + 1 and asserts it is refused, and one dated today and asserts it is accepted<br>contract.ts declares a DepositViewDto type matching the Rust field names and adds no computation | The DTO computes `still_to_come: agreed - held` in the From impl, duplicating the domain rule<br>received_on is `Option<String>` defaulting to today, so a blank form saves silently | 8 |
| deposit-isolated-from-rent | Command-level tests prove a deposit never appears as a Charge, Payment or Credit: after recording a Hold, get_lease_ledger, arrears and the overview return what they returned before; Holds are accepted on a Signed lease and on a cancelled lease and refused on a Draft. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | src-tauri/tests/deposit_commands.rs records a Hold on an Active lease and asserts get_lease_ledger's lines and closing balance, the arrears list and the overview summary are equal before and after<br>The same file records a Hold on a Signed lease and on a lease cancelled before it started, both accepted, and on a Draft, refused<br>It records a Hold, reverses it, and asserts the view lists both entries, held is back to 0, and a second reverse of the same Hold is refused<br>Fixture names and amounts are invented (no real names, emails only on example.test/example.invalid) | Tests check the deposit view only, so a Hold that also posted a ledger Payment would pass<br>The cancelled-lease case is skipped because creating one takes extra setup | 8 |

Healer hint: Expect deposit refusals to hit billing_refusal's `_` catch-all or a camelCase arg-key mismatch; add an explicit arm per variant and copy the Rust parameter names into COMMAND_ARG_KEYS exactly.

</details>

### Phase 5 — Show deposit with record and undo on lease page

Technical ID: `deposit-lease-page` · Billing · interface · medium

**Goal** — On the lease detail, show Agreed deposit, Held and Still to come from Rust, list Holds and reversals, add a 'Record deposit received' slide-over and an Undo on each un-reversed Hold behind a simple in-page Yes / Cancel. A DepositPanel on the lease detail page that shows agreed, held and still-to-come deposit amounts from Rust, records a deposit received through a slide-over and undoes a Hold behind an in-page Yes / Cancel, covered by vitest tests.

**Why** — The landlord needs to record deposit money where they look at the lease, and to see how much is still to come. The UI may only format numbers Rust returns, never compute them, and the Undo is a destructive action whose confirmation the user decided must be a simple in-page Yes / Cancel.

**Changes**

- Create DepositPanel.tsx, rendered in LeaseDetail.tsx next to the existing Deposit fact (~line 219) and keyed by the page's version like LedgerPanel: calls get_lease_deposit and shows Agreed deposit, Held and Still to come exactly as returned (formatted only by money.ts), then the list of Holds and reversals with dates
- Show 'Record deposit received' for every lease but Draft (Cancelled included); clicking it opens a new depositReceived panel in the LeasesScreen.tsx Panel union with a SlideOver holding RecordDepositForm
- Create RecordDepositForm.tsx: amount (parsed by money.ts) and a required received date that starts empty like RecordPaymentForm (no TypeScript 'today'); on refusal show the Rust message in plain words; on save close the slide-over and reload the lease page
- On each un-reversed Hold show 'Undo'; clicking it shows the existing BulkDeleteConfirm in the page with a new optional label prop (e.g. aria-label 'Confirm undo', question 'Undo this deposit received entry? The original stays visible.'); Yes calls reverse_deposit_hold and reloads; no window.confirm/alert/prompt
- Put deposit styles in a new ui/src/styles/screens/deposit.css imported from styles/index.css; className only, no inline style
- Tests: the panel shows the DTO's stillToCome even when it differs from agreed − held (proves no UI arithmetic); the button is hidden on Draft and shown on Cancelled; the date field starts empty and is required; Undo shows Yes / Cancel and Cancel calls nothing
- Add a design-guide.md §4 bullet for the deposit Undo confirmation (simple in-page Yes / Cancel; the decision line was written at planning, 2026-12-19)
- Add a default get_lease_deposit answer to DEFAULT_ANSWERS in ui/src/screens/leaseFixture.ts so existing lease-detail tests keep passing.
- Add the deposit Undo (in-page Yes / Cancel) to CLAUDE.md's confirmation list and to docs/design-guide.md §4.

**Files / areas**

- `ui/src/screens/DepositPanel.tsx`
- `ui/src/screens/DepositPanel.test.tsx`
- `ui/src/screens/RecordDepositForm.tsx`
- `ui/src/screens/RecordDepositForm.test.tsx`
- `ui/src/screens/LeaseDetail.tsx`
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/BulkDeleteConfirm.tsx`
- `ui/src/styles/screens/deposit.css`
- `ui/src/styles/index.css`
- `docs/design-guide.md`
- `docs/roadmaps/rentbook/decisions.md`
- `ui/src/screens/leaseFixture.ts`
- `CLAUDE.md`

**How to verify**

- **The panel shows Rust's numbers and computes none** — DepositPanel.test.tsx answers get_lease_deposit with a DTO whose stillToCome differs from agreed - held and asserts the screen shows the DTO's stillToCome
- **Record deposit received form follows the date and status answers** — A test renders leases with displayStatus Draft, Signed, Active, Ended and Cancelled and asserts the button is absent only on Draft
- **Undo uses the in-page BulkDeleteConfirm Yes / Cancel without breaking other callers** — ui/src/screens/BulkDeleteConfirm.tsx takes an optional label prop whose default is still "Confirm delete"; ExpensesScreen, VendorsScreen, DocumentSelectionTray and PreviewWindow are not edited and their tests pass unchanged
- **Styling, wording and fixtures stay inside the UI rules** — `grep -n 'style=' ui/src/screens/DepositPanel.tsx ui/src/screens/RecordDepositForm.tsx` finds nothing

**Done when** — A DepositPanel on the lease detail page that shows agreed, held and still-to-come deposit amounts from Rust, records a deposit received through a slide-over and undoes a Hold behind an in-page Yes / Cancel, covered by vitest tests. Every check under *How to verify* passes its bar.

**Depends on** — Add deposit commands and IPC contract

**Guards**

- g13: every amount (agreed, held, still to come) and the date come from Rust; money.ts only formats/parses; the date field starts empty, no TS 'today'
- g20: the Undo is a new destructive action covered by the user's 2026-12-19 decision (simple Yes / Cancel), recorded in decisions.md here; BulkDeleteConfirm reused, no window.confirm/alert/prompt
- g4: styling via className in a new per-screen stylesheet; no inline style
- g21: design-guide.md read first; UI text says Deposit / Record deposit received / Still to come, never Security, guarantee or income
- g16: test fixtures invented
- g22: decisions.md line for the undo confirmation written in this phase
- g10: UI typecheck, vitest and build pass

<details><summary>Reference: full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| renders-rust-numbers-only | DepositPanel shows Agreed deposit, Held and Still to come exactly as get_lease_deposit returns them, formatted only by money.ts's formatMinor; no TypeScript subtracts, adds or compares money or dates, and no 'today' is computed in the UI. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | DepositPanel.test.tsx answers get_lease_deposit with a DTO whose stillToCome differs from agreed - held and asserts the screen shows the DTO's stillToCome<br>`grep -nE '(agreed\|held\|stillToCome\|amount)[A-Za-z]* *[-+<>]' ui/src/screens/DepositPanel.tsx ui/src/screens/RecordDepositForm.tsx` finds no money arithmetic or comparison<br>Neither new file contains `new Date(`, `Date.now` or `toISOString`<br>Each Hold row shows its amount and received date, and a reversed Hold is marked as undone while still listed | The panel hides 'Record deposit received' when `held >= agreed` computed in TypeScript<br>The panel shows `formatMinor(view.agreed - view.held, …)` because the DTO field looked redundant | 8 |
| record-form-rules | 'Record deposit received' is offered on every lease whose displayStatus is not Draft (Cancelled included); RecordDepositForm's date field starts empty and is required like RecordPaymentForm; on refusal the Rust message is shown in plain words in the slide-over; on save the slide-over closes and the lease page reloads its deposit view. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | A test renders leases with displayStatus Draft, Signed, Active, Ended and Cancelled and asserts the button is absent only on Draft<br>RecordDepositForm.test.tsx asserts the date input's initial value is '' and that submitting without a date sends no record_deposit_hold call<br>A test answers record_deposit_hold with `{ kind: "Domain", message: <over-cap text> }` and asserts that text appears in the slide-over<br>A test asserts that after a successful save get_lease_deposit is called again for the same leaseId<br>The amount is parsed with toMinorUnits from money.ts and a non-amount is refused before any call | The date field is prefilled with today's date for convenience<br>The button is gated on `displayStatus === "Active" \|\| "Ended"` like canRecordPayment, so Signed and Cancelled leases cannot record a deposit<br>After save only the slide-over closes and the panel keeps showing the old Held | 8 |
| undo-confirmation | Each un-reversed Hold offers Undo; clicking it shows BulkDeleteConfirm in the page with an optional new label (aria-label 'Confirm undo') and an undo question; Yes calls reverse_deposit_hold and reloads; Cancel calls nothing; reversed Holds and reversal rows offer no Undo; no window.confirm, alert or prompt; existing BulkDeleteConfirm callers keep aria-label 'Confirm delete'. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | ui/src/screens/BulkDeleteConfirm.tsx takes an optional label prop whose default is still "Confirm delete"; ExpensesScreen, VendorsScreen, DocumentSelectionTray and PreviewWindow are not edited and their tests pass unchanged<br>A DepositPanel test clicks Undo, finds `role=group` named 'Confirm undo', clicks Cancel, and asserts no reverse_deposit_hold call<br>A test clicks Undo then Yes and asserts exactly one reverse_deposit_hold call with the Hold's entryId, followed by a new get_lease_deposit call<br>A test asserts a Hold already reversed shows no Undo button<br>`grep -rn 'window.confirm\\|alert(\\|prompt(' ui/src/screens/DepositPanel.tsx` finds nothing; docs/design-guide.md §4 lists the deposit Undo under the simple Yes / Cancel actions<br>While the reverse call is pending, Yes is disabled (busy) so the undo cannot be sent twice | The label prop is made required, so every other caller must be edited<br>Undo is offered on reversal rows too, and the core refusal is the only guard<br>Yes is not disabled while busy and a double click sends two reverse calls, the second showing a confusing refusal | 8 |
| ui-boundary-and-wording | Deposit styles live in ui/src/styles/screens/deposit.css imported from styles/index.css and are applied by className only; UI text uses 'Deposit', 'Record deposit received', 'Held' and 'Still to come' and never 'security', 'guarantee', 'income' or 'payment' for a Hold; the shared lease test fixture answers get_lease_deposit by default so every existing lease screen test still passes. Scale: 10 = no reviewer could ask for more; 8 = a competent, complete implementation; minScore is the bar for acceptable. | `grep -n 'style=' ui/src/screens/DepositPanel.tsx ui/src/screens/RecordDepositForm.tsx` finds nothing<br>ui/src/styles/index.css imports ./screens/deposit.css<br>ui/src/screens/leaseFixture.ts DEFAULT_ANSWERS includes a get_lease_deposit answer, and `npm --prefix ui test` passes with LeasesScreen, LedgerPanel, LeaseLifecyclePanels, RecordPaymentForm and TrackingStartPanels tests unmodified<br>`grep -niE 'security\|guarantee\|income' ui/src/screens/DepositPanel.tsx ui/src/screens/RecordDepositForm.tsx` finds nothing | No default answer is added to the shared fixture, so every lease detail test gets undefined from get_lease_deposit and crashes in DepositPanel<br>Panel spacing is done with inline `style={{ marginTop: 8 }}`<br>The slide-over is titled 'Record deposit payment' | 8 |

Healer hint: The likeliest break is every existing lease-screen test crashing because leaseFixture.ts has no default get_lease_deposit answer, or the Record button gated like canRecordPayment; add the default answer and gate only on displayStatus !== "Draft".

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: LeaseTermsQuery exposes agreed deposit and Draft vs other status | missing (port present). LeaseStanding = {lease_id, due_day, ended} (lease_terms_query.rs:19-25); Draft and Signed both ended=false; no deposit. Lease::deposit() exists (leasing/domain/lease.rs:169); LeaseStatus Draft/Signed/Active/Ended (lease_status.rs:4-9). | `crates/rentbook-core/src/leasing/application/lease_terms_query.rs` | Widen the port (new method e.g. deposit_terms(lease_id) or new LeaseStanding fields) keeping 'ended' meaning (INV-B9, INV-B12). Implementors: RepositoryLeaseTerms (lease_terms_query.rs:40), test doubles Terms in billing/application/arrears.rs:163 and write_off.rs:49; literals arrears.rs:231-236, write_off.rs:98-102. |
| needs: Billing domain home and errors | present. billing/domain/{allocation,errors,lease_ledger,lease_tracking,ledger_entry}.rs. LeaseLedger::reverse (lease_ledger.rs:252-275) is the reverse-once precedent; BillingError has AlreadyReversed, CannotReverseReversal, UnknownEntry. | `crates/rentbook-core/src/billing/domain/errors.rs` | Add deposit_account.rs; new BillingError variants or DepositError. |
| conflict: Held name collision | LeaseTracking::Held (lease_tracking.rs:10-12) and INV-B11/B12 texts. GLOSSARY.md Deposits section (63-71) defines only Deposit and Guarantee. | `crates/rentbook-core/src/billing/domain/lease_tracking.rs` | Code names DepositHold/deposit_held; add GLOSSARY entries Hold, Hold reversal, Still to come. |
| needs: ports and error wiring | present. billing/application/ports.rs LeaseLedgerRepository/LeaseTrackingRepository with *RepositoryError::Storage; From impls in application/error.rs ~95-110. | `crates/rentbook-core/src/billing/application/ports.rs` | Add DepositAccountRepository + error; use cases in billing/application/deposit_account.rs. |
| needs: read-view pattern | present. lease_ledger_view in lease_account.rs: lease_standing().ok_or(LeaseNotFound), shared borrows only, inv_b13 test. | `crates/rentbook-core/src/billing/application/lease_account.rs` | deposit_view mirrors it; its 'writes nothing' rule gets its own INV id. |
| needs: next free billing INV id | present. decisions.md:130 next free INV-B15; INV-B6 only in spec line 261. | `docs/roadmaps/rentbook/decisions.md` | INV-B6 + INV-B15 onward. |
| conflict: horizon 4 line | decisions.md:24 forbids DepositAccount/INV-B6 'yet'; MAP row 35 is whole Slice 3 after rows 31-34. | `docs/roadmaps/rentbook/decisions.md` | Superseding decision line + reorder line. |
| needs: proptest | present. crates/rentbook-core/Cargo.toml dev-deps proptest =1.12.0; tests/lease_ledger_properties.rs, ledger_restore_properties.rs. | `crates/rentbook-core/Cargo.toml` | tests/deposit_account_properties.rs; no dependency change. |
| needs: unit-of-work accessor | missing. UnitOfWorkTransaction accessors parts/properties/tenants/lease_drafting/rent_posting/documents/expenses/expenses_and_vendors/document_linking; InMemoryUnitOfWork one BTreeMap per store. | `crates/rentbook-core/src/application/unit_of_work.rs` | Add deposits() -> (&mut dyn DepositAccountRepository, &dyn LeaseRepository); in-memory Stage; SqliteTransaction impl in the same phase so the workspace compiles (fold in). |
| needs: contract suite | present. application/contract.rs unit_of_work_contract! (line 92), per-feature contract_expenses.rs/contract_vendors.rs; run for InMemory (unit_of_work.rs:818) and SqliteHarness (rentbook-store/tests/unit_of_work_contract.rs:98). | `crates/rentbook-core/src/application/contract.rs` | contract_deposits.rs + harness reader. |
| needs: persistence precedent | present. SqliteLeaseLedgerRepository (ledger_repository.rs:41-43, write 205-247) append-only prefix-checked, PK (lease_id, entry_id), reverses_entry_id (0003_billing.sql). Expense (h28, 743b6b4) is the wiring checklist. | `crates/rentbook-store/src/ledger_repository.rs` | Per-account entry ids like LedgerEntryId; append-only save. |
| needs: migration 0014 | present. migrations/mod.rs static MIGRATIONS: [Migration; 12] (versions 2..=13); mapping/billing.rs fixed-match kind text. | `crates/rentbook-store/src/migrations/mod.rs` | 0014_billing_deposits.sql, array 13, mapping + round-trip test. |
| guard g18: pinned version lists | tests/expense_migration.rs:109, ledger_repository.rs:186, lease_repository.rs:482, vendor_migration.rs:110 pin versions up to 13. | `crates/rentbook-store/tests/vendor_migration.rs` | Update them; add tests/deposit_migration.rs from a 0013 vault. |
| needs: SqliteUnitOfWork wiring | present. rentbook-store/src/unit_of_work.rs SqliteTransaction one repo per store; lib.rs re-exports. | `crates/rentbook-store/src/unit_of_work.rs` | deposits field + accessor. |
| needs: Tauri billing commands | present. src-tauri/src/commands/billing.rs pub async fn + spawn_blocking + x_in helpers; session.with_store(/store, today/...); helpers installation_money leases.rs:380, parse_date :449, iso_date :434. | `src-tauri/src/commands/billing.rs` | get_lease_deposit, record_deposit_hold, reverse_deposit_hold. |
| conflict: default date | Record payment has no default date (RecordPaymentForm.tsx date '' ; command requires date). Only TS today is DraftLeaseForm.localToday (known g13 break). | `ui/src/screens/RecordPaymentForm.tsx` | User decides: blank required date (as payments) or Rust-supplied today in the deposit view DTO. |
| guard g1: command count pinned 3 times | src-tauri/tests/commands.rs:671 and :712 (64), src-tauri/tests/no_path_commands.rs:613 (64). Also build.rs COMMANDS, lib.rs generate_handler!, capabilities/default.json. | `src-tauri/tests/no_path_commands.rs` | Raise all three to 67. |
| needs: ErrorKind mapping | present. src-tauri/src/error.rs billing_refusal (line 364) maps BillingError, fallback domain (410). | `src-tauri/src/error.rs` | Map deposit variants with redacted text; reuse Validation/Domain. |
| guard g3: contract pins | ui/src/ipc/contract.ts ERROR_KINDS (11), Commands (462), COMMAND_ARG_KEYS (574); contract.test.ts checks against lib.rs and Rust params. | `ui/src/ipc/contract.test.ts` | Mirror in the same phase as Rust commands. |
| needs: lease detail | present. LeaseDetail.tsx:219-222 Deposit fact; LeasePanelKind line 9; LedgerPanel key={version}. | `ui/src/screens/LeaseDetail.tsx` | DepositPanel keyed by version. |
| needs: slide-over owner | present. LeasesScreen.tsx Panel union ~57-63, submitPanel + reload; Record payment SlideOver ~329-344. | `ui/src/screens/LeasesScreen.tsx` | depositReceived panel + RecordDepositForm. |
| guard g20: Yes/Cancel | BulkDeleteConfirm.tsx {count,busy,question?,onYes,onCancel}, aria-label 'Confirm delete'; reused in ExpensesScreen.tsx:268-274; design-guide.md §4 lines 52-64. | `ui/src/screens/BulkDeleteConfirm.tsx` | Reuse with optional label prop; add design-guide bullet. |
| guard g13 | money.ts formats/parses only. | `ui/src/screens/money.ts` | UI test: panel shows DTO stillToCome even when != agreed-held. |
| needs: storage-fault doubles | present. application/broken_storage.rs. | `crates/rentbook-core/src/application/broken_storage.rs` | BrokenDeposits. |
| needs: command test precedent | present. src-tauri/tests/payment_commands.rs, expenses_commands.rs. | `src-tauri/tests/payment_commands.rs` | src-tauri/tests/deposit_commands.rs. |
| conflict: Cancelled display | Core: Cancelled = Ended+EndReason::Cancelled; UI displayStatus 'Cancelled' (contract.ts:134). | `ui/src/ipc/contract.ts` | Button shown for everything but Draft; test Cancelled. |
| guard g14 | decisions.md:214 owed hand checks outside horizons. | `docs/roadmaps/rentbook/decisions.md` | First unlock with 0014 is a user hand check (copy vault folder first). |

## Repo guards this plan works under

| Id | Enforces | Fires | Defined in | Phases |
|---|---|---|---|---|
| g1 | Every command in build.rs COMMANDS, generate_handler! and capabilities, pub async fn with spawn_blocking; pinned command count (64, asserted twice) must match. | cargo test | src-tauri/tests/commands.rs + CLAUDE.md | 4 |
| g2 | No command param/result/field has a path type or a name containing path/dir/folder. | cargo test | src-tauri/tests/no_path_commands.rs | 1, 2, 3, 4 |
| g3 | Every command and DTO mirrored in ui/src/ipc/contract.ts; errors redacted, no ids. | any command/DTO change | CLAUDE.md | 4 |
| g4 | CSP pinned; className styling, no inline style except data-driven widths. | cargo test | src-tauri/tests/csp.rs + CLAUDE.md | 4, 5 |
| g5 | Only tauri-plugin-dialog; no HTTP clients. | cargo test / cargo deny | src-tauri/tests/plugins.rs + deny.toml | 2, 4 |
| g6 | Dependencies pinned exactly. | CI, pre-push | scripts/check-pins.sh | all (repo-wide) |
| g7 | rentbook-core normal deps exactly thiserror and time. | CI | .github/workflows/ci.yml | 1, 2, 3 |
| g8 | cargo fmt --check and clippy -D warnings. | CI | .github/workflows/ci.yml | 1, 2, 3, 4 |
| g9 | cargo test --workspace --locked passes. | CI | .github/workflows/ci.yml | 1, 2, 3, 4 |
| g10 | UI typecheck, vitest, vite build pass. | CI | .github/workflows/ci.yml | 4, 5 |
| g11 | cargo deny, npm audit, gitleaks. | CI only | ci.yml security job | all (repo-wide) |
| g12 | Same gate list as CI. | pre-push (inactive locally) | .githooks/pre-push | all (repo-wide) |
| g13 | UI never computes money or dates (received, still-to-come, default dates); money.ts only formats/parses. | any UI change | CLAUDE.md (ADR 0001) | 4, 5 |
| g14 | Never push, never launch the app, never touch the vault folder. | always | CLAUDE.md | 3 |
| g15 | No network, HTTP clients, telemetry. | dependency/network change | CLAUDE.md | 4 |
| g16 | No real personal data. | tests and fixtures | CLAUDE.md (h1) | 1, 2, 3, 4, 5 |
| g17 | Every in-scope INV (INV-B6, new INV-B15+) has a test named inv_x#_. | invariant changes | CLAUDE.md (g11) | 1, 2, 3, 4 |
| g18 | New migration file 0014 + MIGRATIONS array 12→13; never edit applied; upgrade test from old vault; fixed match strings. | store/migration changes | CLAUDE.md (g7, h6) | 3 |
| g19 | Leasing/Billing only via read ports; no SQL outside store/vault; forbid(unsafe_code); ledger append-only (INV-B1). | architecture | CLAUDE.md | 1, 2, 3, 4 |
| g20 | New destructive action needs a decision; never window.confirm/alert/prompt. | destructive actions | CLAUDE.md (spec §12) | 4, 5 |
| g21 | GLOSSARY: Deposit never income; avoid 'Security'/'guarantee' for money held; read design-guide.md first. | UI/code naming | CLAUDE.md + GLOSSARY.md + design-guide.md | 1, 5 |
| g22 | Read decisions.md; tests next to code; commit 'Horizon N — <what> (Rentbook)'. | behaviour changes | CLAUDE.md | 1, 5 |

## Out of Scope

- Deductions (UnpaidRent, Damage, Cleaning, Other) and INV-B7 evidence links — User deferred them; they need Documents linking and the DepositTransfer pairing.
- INV-B8 paired DepositTransfer from a Deduction into the LeaseLedger — Two-aggregate transaction belongs with Deductions; the h4 DepositTransfer entry stays as is.
- Refunds of the deposit to the tenant — Deferred by the user to the settlement horizon.
- Carry-over on renewal (CarryOut / CarryIn) and changes to draft_renewal or activation — Deferred; a renewal shows its full deposit as still to come until then.
- Settlement on lease end, the 'deposit to settle' Dashboard entry and the DepositSettled event — Deferred with refunds and deductions.
- Showing a missing deposit in Arrears, Overview or anywhere outside the lease page — User answer 1: only the lease page; h4 Arrears and h12 Overview definitions stay rent-only.
- Any LeaseLedger entry, Payment, Credit or balance change for deposits — A deposit is a liability held, never income or rent credit (GLOSSARY, spec §6.2).
- Detecting or converting deposits already recorded as rent payments — Existing corrections go through ledger reversals/adjustments; ledger corrections in the app are a separate Slice 1 piece.
- Editing or deleting a Hold in place, or reversing a Hold reversal — Append-only by the user's answer 3; the undo itself cannot be undone.
- Guarantees (bank guarantee / promissory note) and Guarantee claims — Different record that is not money held; part of later Slice 3 work.
- Linking evidence Documents to Holds, payer or note fields on a Hold — Not asked for in this first slice; keeps the record minimal.
- Deposits in the Annual Report or exports beyond the vault snapshot — Annual Report is a later Slice 3 horizon; deposits are not income anyway.
- The remaining Slice 1 pieces (cross-page refresh, password change, notice flags, ledger corrections) — Reordered after deposits by the user; MAP rows 31-34.
- Running the app or hand checks, including the first unlock with migration 0014 — Only the user runs the app (g14); the owed-hand-checks question stays open outside the horizons.
- Revising vision.md's stale horizon-1 objective — Belongs to revise-vision mode, not this horizon.
- Showing a missing deposit in Arrears, Overview or the Dashboard — fails gate 1 (asked for): user answer 1 keeps it on the lease page only
- Deductions, INV-B7 evidence links and INV-B8 DepositTransfer pairing — fails gate 1: deferred by the user
- Refunds, carry-over on renewal and settlement on lease end (DepositSettled) — fails gate 2 (needed now): deferred to a later Slice 3 horizon
- A payer or note field on a Hold, or linking Documents to a Hold — fails gate 1: not asked for in this slice
- A separate deposit ErrorKind — fails gate 3 unless the screen must tell refusals apart; existing Validation/Domain kinds are reused
- Detecting deposits already recorded as rent payments — fails gate 1: corrections go through ledger reversals, a separate Slice 1 piece
- Running the app to check migration 0014 — never planned (g14); stays with the owed hand checks outside the horizons

## Success Criteria

- Done and correct means all of these hold, with the full g10 gate green (check-pins, fmt, clippy -D warnings, cargo test --workspace --locked, UI typecheck, vitest, build): (1) rentbook-core Billing has a DepositAccount aggregate keyed by LeaseId with Hold and Hold-reversal entries only; held = Σ Hold − Σ reversed Holds; INV-B6 (held ≥ 0 at all times) has an inv_b6_… unit test and a proptest property over random Hold / reversal sequences; the new rules get the next free billing ids from INV-B15 on (at least: received never exceeds the agreed deposit — a Hold larger than agreed − held is refused; a Hold needs a positive amount; a Hold is refused on a Draft lease and accepted on Signed, Active and Ended; a Hold can be reversed once, a reversal can never be reversed, and the original Hold stays visible; reading the deposit view writes nothing), each with an inv_b1x_… test. (2) Billing learns the agreed deposit and the lease status only through Leasing's LeaseTermsQuery read port (extended, no Lease crosses it); no SQL in core. (3) rentbook-store has migration 0014 (new file, MIGRATIONS array 12→13, applied migrations untouched) with an append-only deposit table (no FK to leasing_lease), fixed-match kind text, INTEGER minor + TEXT currency, a SQLite repository that passes the shared contract suite and joins SqliteUnitOfWork / InMemoryUnitOfWork through a separate deposits() accessor, per-account entry ids like LedgerEntryId, a restore constructor that re-checks INV-B6 and the reversal rules (the cap is checked only when recording), and an automated upgrade test from a 0013 vault. (4) src-tauri has commands to read a lease's deposit view, record a Hold and reverse a Hold, each in build.rs COMMANDS, generate_handler! and capabilities, pub async fn with spawn_blocking, the pinned command count raised from 64 to the new total in all three pinned places (commands.rs twice, no_path_commands.rs once), no path-like names, redacted id-free errors reusing existing ErrorKinds where they fit, and all mirrored in ui/src/ipc/contract.ts (COMMAND_ARG_KEYS, ERROR_KINDS order). (5) The lease detail shows Agreed deposit, Held and Still to come as Rust-returned minor units formatted only by money.ts, lists the Hold and reversal entries, offers a 'Record deposit received' slide-over (amount, date that starts empty, is required, and is refused in core when after today from the injected Clock, refusals in plain words, e.g. more than still to come) and an 'Undo' on each un-reversed Hold behind a simple in-page Yes / Cancel (no typed phrase, no window.confirm); after a save or undo the lease page reloads its deposit view. (6) Arrears, Overview, the Ledger view and Record payment are unchanged: a deposit never appears as a Charge, Payment or Credit, and nothing outside the lease page shows a deposit as owed. (7) Fixtures use invented names and amounts; UI words follow GLOSSARY (Deposit, never Security/guarantee or income). (8) A decisions.md line supersedes the 2026-12-06 horizon 4 'no DepositAccount, INV-B6' line for DepositAccount + INV-B6 + Hold (and its reversal) only, keeping Deduction, INV-B7/B8 and DepositTransfer pairing deferred.
- Add DepositAccount with Hold and Hold reversal rules: A tested DepositAccount aggregate in rentbook-core Billing (billing/domain/deposit_account.rs) whose Hold, Hold reversal and restore rules are each covered by an inv_b… test and a proptest property.
- Add deposit view, record and undo use cases: The deposit use cases (deposit_view, record_deposit_hold, reverse_deposit_hold) in billing/application/deposit_account.rs, fed by Leasing's new deposit_terms read and a DepositAccountRepository port, tested against in-memory doubles.
- Store deposit accounts with migration 0014: Deposit accounts persist in the vault: SqliteDepositAccountRepository over migration 0014, reached through UnitOfWorkTransaction::deposits(), passing the shared contract suite and an upgrade test from a 0013 vault.
- Add deposit commands and IPC contract: Three registered deposit Tauri commands (get_lease_deposit, record_deposit_hold, reverse_deposit_hold) mirrored in ui/src/ipc/contract.ts, covered by src-tauri/tests/deposit_commands.rs.
- Show deposit with record and undo on lease page: A DepositPanel on the lease detail page that shows agreed, held and still-to-come deposit amounts from Rust, records a deposit received through a slide-over and undoes a Hold behind an in-page Yes / Cancel, covered by vitest tests.

## Candid Review

- Verdict: **Go**
- Biggest worry: Phases 1 and 3 re-check 'not over agreed' when an account is loaded, but DepositAccountRepository::get(lease_id) has no agreed amount. The store would need to read Leasing's table, and a refused load would block the Undo meant to fix it. → resolved: the cap is checked only when recording (user-confirmed).
- Size: Deposit entry rows (Hold / Hold reversal) in the new SQLCipher table, loaded whole per lease and returned in DepositViewDto: ≈80 B per row (estimate: 2 ids, kind, amount, currency, date) × ≈4 entries per lease (estimate: a partial and a final Hold plus one undo pair; the cap stops Holds piling up) × 200 leases (estimate for a private landlord; the real vault cannot be read, g14) ≈ 64 KB in total, and well under 1 KB per lease view vs SQLite database size (TB-scale) and the Tauri IPC payload (MB-scale) — ok

## Alignment Preview

Accepted on the first preview with all 7 planner choices. Two reviewer fixes were applied: cap checked only when recording, and the read-port step folded into the use-case step (6 → 5 phases). The analysis's old 'date defaults to today' wording was corrected to the user's answer.

## Quality Gate

Full path, one iteration. Critic: 1 blocker (success criteria still said restore re-checks the cap; quote confirmed), 2 majors (lowercase kind strings vs UPPER_SNAKE rubric; two phases' results listed three artifacts). All three fixed in place without a healer call. Not done: no rubric checks decisions.md wording (paperwork dimensions are not allowed); the lines were written at planning instead. Accepted debt: phase 2 edits Leasing's read port from a Billing phase (it only widens the published port). Verification call: not needed. Verdict: pass.

## Cost

Agent calls: memory brief, analyze, discovery, decompose, candid review, rubrics, critic = 7, within the 9–11 full-path budget.

## Full analysis

Domain shape: **business** (mostly business rules, so the steps follow the app's Leasing and Billing boundaries). The work models a landlord-recognisable money rule — a deposit held per lease, recorded when received, capped at the agreed amount, corrected by reversal — inside the Billing bounded context, with Leasing reached only through a read port.

**Ubiquitous language**

- Deposit — money a tenant transferred as security, held for them and owed back; a liability, never income or rent Credit
- Agreed deposit — the lease's deposit amount set in its terms, read by Billing through LeaseTermsQuery
- DepositAccount — the per-lease, append-only Billing aggregate that records deposit money held
- Hold — an entry recording deposit money actually received, in full or in part (UI: 'Record deposit received')
- Hold reversal — the append-only entry that undoes a mistaken Hold; the original stays visible and a reversal is never reversed (UI: 'Undo')
- Held — Σ Holds − Σ reversed Holds; never below 0 (INV-B6) and never above the agreed deposit
- Still to come — agreed deposit − held, computed in Rust and shown only on the lease page

**Assumptions**

- Input exists: Lease already stores the agreed deposit as Money (INV-L4, ≥ 0) and LeaseDetail.tsx already shows it (~line 220); LeaseStanding today carries only lease_id, due_day and ended, so LeaseTermsQuery must be extended (deposit amount and enough status to tell Draft from Signed/Active/Ended) rather than read Lease directly.
- 'Ended' in the user's answer means LeaseStatus::Ended for every end reason, Cancelled and Renewed included (a Cancelled lease is stored as Ended with EndReason::Cancelled); a deposit received before a tenant backed out must still be recordable so it can be refunded later. Only Draft is refused.
- The undo of a Hold is a new append-only entry (Hold reversal) naming the Hold it cancels, mirroring INV-B1 ledger reversals; after it, held drops by that Hold's amount and the landlord records the right amount as a fresh Hold. Undo is a destructive action whose confirmation (simple Yes / Cancel, D28 style) was decided by the user on 2026-12-19.
- The 'not more than agreed' rule is checked against the lease's current agreed deposit at record time: refuse when amount > agreed − held. A lease with agreed deposit 0 therefore refuses every Hold. Leases have no edit-lease path, so the agreed deposit cannot drop below held after the fact; restore still re-checks it.
- Each Hold carries an amount (positive, installation currency) and a received date; the date field starts empty and is required (user answer 7), and a date after today is refused in core (user answer 8). No payer or note field in this first slice.
- A renewal lease is a separate lease with its own DepositAccount; without carry-over (out of scope) the renewal shows its whole deposit as still to come and the old Ended lease keeps showing its Held amount. This is accepted for this slice.
- The DepositAccount lives in Billing next to LeaseLedger but is a separate aggregate and table; it writes nothing to the LeaseLedger, so balances, Credit, Arrears (h4/h19) and Overview (h12) definitions stay as they are, per the user's answer 1.
- Existing ErrorKinds (Validation, Domain, NotFound-style catch-all) cover the refusals; a new ErrorKind is added only if a screen needs to tell two refusals apart, and then ERROR_KINDS order is kept in step.
- Migration 0014 needs no data backfill: every existing lease starts with an empty DepositAccount (held 0, still to come = agreed). The user copies the vault folder before the first unlock with 0014, as for 0013.
- Deposits go ahead of the remaining Slice 1 pieces (MAP rows 31-34) by the user's 2026-12-19 choice; MAP row 35 is split, this horizon taking only Hold and its reversal.

**Risks**

- Decision conflict: the 2026-12-06 horizon 4 line says 'no DepositAccount, Deduction, INV-B6/B7 or INV-B8 pairing yet'. Per the user's Step 0 answers this horizon supersedes it only for DepositAccount + INV-B6 + Hold (and its reversal); a superseding decisions.md line must be written, and Deduction/INV-B7/B8 must not leak in.
- Decision conflict: the 2026-12-18 vendors-grilling line put the remaining Slice 1 pieces next. The user's 2026-12-19 answer reorders deposits first; this needs its own decisions.md line so later horizons do not read the old order as binding.
- Name collision: Billing already has LeaseTracking::Held (h17, 'held' lease with no rent charges) and INV-B11/B12 talk about Held leases. A deposit 'Held' amount risks being confused with it in code, UI and error text; names must stay distinct (e.g. deposit held / DepositHold vs LeaseTracking::Held).
- LeaseTermsQuery's lease_standing treats Cancelled and Renewed as plain 'ended'; widening it for deposits must not change what payments, write-offs and arrears already read through it (INV-B9, INV-B12).
- The no-over-receipt rule plus Hold reversal must keep INV-B6 and the cap consistent under any interleaving; without a proptest over random Hold / reversal / double-reversal attempts a corner (reversing a Hold twice, reversing a reversal, Hold after reversal reaching exactly agreed) can slip.
- Store restore re-checks invariants; if real data could ever exceed the cap (e.g. a future edit-lease lowers the agreed deposit), restore would fail to open the vault. Restore must decide whether the cap is a write-time rule only or an always-true invariant.
- Command count is pinned twice in src-tauri/tests/commands.rs, and contract.test.ts pins COMMAND_ARG_KEYS and ERROR_KINDS order; missing one breaks the gate.
- Parameter names like 'holdId' or 'depositAccount' are fine, but any name containing path/dir/folder (no_path_commands.rs) or any UI arithmetic (still to come = agreed − held in TypeScript) violates g3/ADR 0001; the remaining amount must come from Rust.
- The undo is a new destructive action. Its confirmation is decided (simple Yes / Cancel), but the design guide and existing BulkDeleteConfirm / Expense delete pattern must be reused rather than a new widget, and window.confirm is banned (g12).
- Owed hand checks (h23-h25 and later) remain open outside the horizons; migration 0014 adds another unverified-in-the-real-app step. The agent may never launch the app or touch the vault folder (g14).
- Users may still record a deposit through Record payment out of habit; this slice does not detect or migrate such past payments (see outOfScope), so an existing mistaken Credit stays until the landlord corrects it.
