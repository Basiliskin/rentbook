# Horizon 18 — Per-lease ledger view (Rentbook)

## 🎯 What are we trying to achieve?

Let the landlord open a read-only **Ledger** for any lease from the Leases page. It lists the lease's charges, payments and other entries, oldest first, each with the **running balance** after it, the total owed so far (negative means the tenant is in credit). When a lease's opening balance is still waiting to be written (a *Pending* opening balance), it shows as a clearly marked first line. The Rust core computes every number; the screen only displays them.

## 🧠 Why does this change need to happen?

Today the app posts rent and records payments, but there is nowhere to see a lease's history or balance line by line. The view was planned in horizon 17 as one step, but a reviewer found it too big (12 files), so it moved here as its own round, split into three small steps. The project rule that the UI never computes balances means the core has to produce the running balance first.

## At a glance

- **Phases:** 3
- **Complexity:** Low–Medium: three small or medium steps, and the review gate passed with only minor wording fixes
- **Main risk:** the panel quietly adds up amounts itself, or the hand-built Pending line drifts from the entry the core later stores. Both have tests aimed at them.
- **Testing focus:** exact running balances per line, a read that writes nothing (INV-B13), the Pending line matching the stored opening balance, command registration parity, and UI tests with mocked balances that are deliberately not plain sums

## Order of work
```
Phase 1 — Add lease ledger view to Billing core
        ↓  (the command calls the core view this phase adds)
Phase 2 — Add ledger command to the desktop app
        ↓  (the panel calls the command and its TypeScript types)
Phase 3 — Add Ledger panel to Leases page
```
```mermaid
graph TD
  core_lease_ledger_view["Add lease ledger view to Billing core (core-lease-ledger-view)"]
  get_lease_ledger_command["Add ledger command to the desktop app (get-lease-ledger-command)"]
  ledger_panel_ui["Add Ledger panel to Leases page (ledger-panel-ui)"]
  core_lease_ledger_view --> get_lease_ledger_command
  get_lease_ledger_command --> ledger_panel_ui
```

### Phase 1 — Add lease ledger view to Billing core

Technical ID: `core-lease-ledger-view` · Billing · application · small blast radius

**Goal** — rentbook-core can build a read-only Ledger view for one lease. The view lists the lease's Ledger lines in ledger order, each with a Running balance computed by the core, followed by a closing balance. When the lease's LeaseTracking record is Pending, the view puts a marked Pending opening balance line first. The view never writes anything.

**Why** — The landlord needs to see a lease's charges, payments and the balance after each one. Under guard g3 the UI may not compute balances, so the Rust core has to compute them first. Keeping this phase to a pure read-only use case means it can be reviewed and tested before any command or screen depends on it.

**Changes**
- In lease_account.rs, add plain structs (no serde) for LedgerView { lines: Vec<LedgerLine>, closing_balance: Money } and LedgerLine { kind: EntryKind, date: Date, period: Option<RentPeriod>, amount: Money (the signed amount), payer: Option<String>, pending: bool, running_balance: Money }. Positive means owed and negative means Credit.
- Add pub fn lease_ledger_view(terms: &dyn LeaseTermsQuery, ledgers: &dyn LeaseLedgerRepository, tracking: &dyn LeaseTrackingRepository, lease_id: LeaseId, installation: Currency) -> Result<LedgerView, AppError>. Every port is taken by shared reference, so nothing can be saved.
- First check that the lease exists with terms.lease_standing(lease_id)?.ok_or(AppError::LeaseNotFound(lease_id)). Leasing internals are not imported.
- If tracking.get(lease_id)? is Pending { tracking_start, opening_balance }, push one first line: kind OpeningBalance, date tracking_start, period None, amount opening_balance, pending true, running_balance opening_balance. Build it directly. Never call apply_pending_opening_balance, ledgers.save, or tracking.put or remove.
- If ledgers.get(lease_id) returns a ledger, append one line per entry in ledger.entries() order, using entry.signed_amount(), period(), date() and payer(). Fold the running total with Money::checked_add, starting from Money::zero(installation) or from the Pending amount, and map overflow through BillingError::from (a MoneyError becomes AppError::Billing, so there is no panic).
- closing_balance is the last running balance, or Money::zero(installation) when there are no lines. A Held lease, or a lease with neither a ledger nor a tracking record, returns an empty view, not an error.
- Re-export lease_ledger_view, LedgerView and LedgerLine from billing/application/mod.rs next to preview_payment.
- In the lease_account.rs tests, use active_with and FakeLeaseTracking to cover: running balance after OpeningBalance, rent charges, a partial payment, an overpayment (negative running balance = Credit) and a Reversal; last running balance == closing balance == ledger.balance(); the Pending first line, including opening balance 0; an empty view for a Held lease; an unknown lease refused with LeaseNotFound. Name the invariant test inv_b13_ledger_view_closing_equals_balance_and_read_writes_nothing; it compares uow.ledger(lease_id()) and tracking.get() before and after the read.
- Inside this phase, append one decisions.md line recording INV-B13 (a Ledger view read writes nothing; its closing balance equals the stored ledger's balance plus any Pending amount); next free billing id becomes INV-B14.
- Add a test that the Pending first line's kind, date and amount equal the OpeningBalance entry the core stores once the first post runs (call the existing post path on a test unit of work after reading the view), so the hand-built line cannot drift from the stored entry.
- Keep the view and its tests compact; if lease_account.rs passes ~800 lines, note it for a move to a sibling module in a later horizon (do not move it in this phase).
- The zero-opening-balance case checks the view line only (amount 0, pending true); the equality-with-stored-entry test uses a non-zero opening balance.

**Files / areas**
- `crates/rentbook-core/src/billing/application/lease_account.rs`
- `crates/rentbook-core/src/billing/application/mod.rs`
- `docs/roadmaps/rentbook/decisions.md`

**How to verify**
- **Running balance is a correct, overflow-safe fold over ledger order** — In crates/rentbook-core/src/billing/application/lease_account.rs, lease_ledger_view adds with Money::checked_add and maps the error with ? or BillingError::from. The new code has no `+` on Money, no .unwrap() or .expect() on the money path, and no i64 arithmetic on .minor().
- **Pending opening-balance line is hand-built and proven equal to the stored OpeningBalance** — Exactly one line has pending == true, it is lines[0], and it appears only when the tracking record is Pending.
- **INV-B13: reading the Ledger view writes nothing** — The signature of lease_ledger_view in lease_account.rs has `&dyn LeaseTermsQuery`, `&dyn LeaseLedgerRepository` and `&dyn LeaseTrackingRepository` (no `&mut`).
- **Unknown lease is refused; Held or untouched leases give an empty view** — A test calls lease_ledger_view with an id the unit of work never created and asserts Err(AppError::LeaseNotFound(that id)).
- **The view stays inside Billing's application layer** — `grep -n serde crates/rentbook-core/src/billing/application/lease_account.rs` returns nothing, and crates/rentbook-core/Cargo.toml is unchanged.

**Done when** — A pub lease_ledger_view use case in billing/application/lease_account.rs, re-exported from mod.rs. Unit tests, including inv_b13_..., prove the running balances, the Pending first line, the empty views, the not-found refusal, and that a read leaves the stored ledger and tracking record unchanged. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g6: cargo test --workspace, clippy -D warnings and fmt --check must pass. There are no unwrap panics on the money path, because checked_add errors are propagated.
- g8: no new dependency; LedgerView is a plain struct without serde, and the file keeps #![forbid(unsafe_code)] at the crate root.
- g11: the new invariant is tested as inv_b13_... and recorded as INV-B13 in decisions.md; fixtures use invented payer names only.
- g7: the view is read-only and never ends or changes a lease.

<details><summary>Reference — full rubric</summary>

#### Running balance is a correct, overflow-safe fold over ledger order (`running-balance-fold`, min 7)

Each LedgerLine.running_balance equals the previous line's running balance plus this line's signed amount, in ledger.entries() order. The closing balance equals the last running balance, which equals ledger.balance(). Money overflow comes back as an Err, never a panic. 10 = every entry kind (OpeningBalance, RentCharge, Payment, Reversal, an overpayment into Credit) is asserted line by line, and overflow is shown to propagate; 8 = the fold is correct and tested on a mixed ledger; below 7 = any line's balance is computed some other way.

Pass criteria:
- In crates/rentbook-core/src/billing/application/lease_account.rs, lease_ledger_view adds with Money::checked_add and maps the error with ? or BillingError::from. The new code has no `+` on Money, no .unwrap() or .expect() on the money path, and no i64 arithmetic on .minor().
- A unit test in lease_account.rs builds a ledger through active_with with an OpeningBalance, at least two RentCharges, a partial Payment, a Reversal and an overpaying Payment. It asserts the exact running_balance of every line, and at least one is negative (Credit).
- The same or a sibling test asserts that the last line's running_balance == view.closing_balance == the stored ledger's balance().
- Line order equals ledger.entries() order: the test checks the kind sequence, not just the count.
- `cargo test -p rentbook-core lease_account` passes.

Failure examples:
- The running balance is taken from ledger.balance() for every line, or recomputed from the outstanding allocations, so a Reversal or Credit line shows the wrong value.
- The fold uses `Money::zero(installation)` even when a Pending line is present, so every stored line after it is off by the opening balance.
- The test checks only closing_balance, so an off-by-one where running_balance is taken before adding the line's own amount goes unnoticed.
- `.checked_add(...).unwrap()` is used 'because overflow cannot happen'.

#### Pending opening-balance line is hand-built and proven equal to the stored OpeningBalance (`pending-line-equals-stored-entry`, min 8)

When tracking.get(lease_id) is Pending, the view's first line has kind OpeningBalance, date = tracking_start, period None, amount = opening_balance, pending true, and running_balance = opening_balance. A test proves this line's kind, date and amount equal the OpeningBalance entry the core stores once the first post or payment runs. 10 = proven for a non-zero and a zero opening balance, and pending is false on every stored line; 8 = proven for one non-zero amount; below 7 = the equality test is missing.

Pass criteria:
- Exactly one line has pending == true, it is lines[0], and it appears only when the tracking record is Pending.
- A test reads the view on a Pending lease, then runs the existing post or payment path on the same test unit of work, then asserts uow.ledger(lease_id()).entries()[0] has the same kind(), date() and signed_amount() as the earlier view.lines[0].
- A test with opening balance 0 shows a pending first line with amount 0 and closing balance 0 (it is not dropped).
- Every line built from a stored entry has pending == false.

Failure examples:
- The Pending line is built with date = today or term start instead of tracking_start, and nothing compares it with what posting stores.
- An opening balance of 0 is skipped with `if !opening_balance.is_zero()`, so a Pending lease shows an empty view and the landlord cannot see that tracking is set.
- The fold starts from zero after the Pending line, so the first stored line's running balance ignores the opening balance.

#### INV-B13: reading the Ledger view writes nothing (`inv-b13-read-writes-nothing`, min 8)

lease_ledger_view takes every port by shared reference, never calls apply_pending_opening_balance, save, put or remove, and is covered by a test named inv_b13_... that compares the stored ledger and tracking record before and after the read. 10 = the test covers both a Pending lease and a lease with a stored ledger; 8 = the test covers the Pending lease; below 7 = there is no before/after comparison.

Pass criteria:
- The signature of lease_ledger_view in lease_account.rs has `&dyn LeaseTermsQuery`, `&dyn LeaseLedgerRepository` and `&dyn LeaseTrackingRepository` (no `&mut`).
- The body of lease_ledger_view does not mention apply_pending_opening_balance, ScratchTracking, `.save(`, `.put(` or `.remove(` (check with grep inside the function).
- A test whose name starts with inv_b13_ captures uow.ledger(lease_id()) and tracking.get(lease_id()) before the read, then asserts both are equal after the read.
- The inv_b13_ test also asserts closing_balance equals the stored ledger's balance().

Failure examples:
- The view reuses the ScratchTracking + apply_pending_opening_balance trick from preview_payment. It writes nothing, but it builds the Pending line through a mutating path the invariant forbids, and it errors with OpeningBalanceNotFirst if a ledger already has entries.
- The inv_b13 test checks only the tracking record, so it would miss a stray ledgers.save.
- The test is named ledger_view_is_read_only, so the g11 INV-id naming is missed.

#### Unknown lease is refused; Held or untouched leases give an empty view (`empty-and-refusal-paths`, min 7)

An unknown lease id returns Err(AppError::LeaseNotFound(id)), checked through LeaseTermsQuery::lease_standing. A known lease that is Held, or that has neither a ledger nor a tracking record (for example a Draft), returns Ok with no lines and closing_balance = Money::zero(installation). 10 = all three cases are tested and the zero is in the installation currency; 8 = the refusal and the Held case are tested; below 7 = a Held lease returns an error.

Pass criteria:
- A test calls lease_ledger_view with an id the unit of work never created and asserts Err(AppError::LeaseNotFound(that id)).
- A test with FakeLeaseTracking::holding([lease_id()]) and no ledger asserts lines.is_empty() and closing_balance == Money::zero(ils()).
- A test on a Draft lease (draft(&mut uow, false)) with no tracking record asserts an empty view, not an error.
- The existence check calls terms.lease_standing(...) and uses .ok_or(AppError::LeaseNotFound(...)), not the leasing repository directly.

Failure examples:
- The view returns BillingError::LeaseNeedsTrackingStart for a Held lease, copied from open_ledger, so the UI shows a refusal instead of an empty ledger.
- The existence check uses terms.leases_to_post(today), so a Draft or Ended lease is wrongly reported as not found.
- The empty view's closing_balance uses the ledger's currency, which is missing, and falls back to a hard-coded ILS.

#### The view stays inside Billing's application layer (`application-layer-purity`, min 8)

LedgerView and LedgerLine are plain Rust structs in billing/application, re-exported from billing/application/mod.rs next to preview_payment. They have no serde, no string formatting of dates or money, no import of leasing::domain or rentbook-store, and no new Cargo dependency. 10 = the re-export is exactly lease_ledger_view, LedgerView and LedgerLine, and the fields use domain types (EntryKind, Date, Option<RentPeriod>, Money); 8 = pure, with at most one cosmetic deviation; below 7 = any serde or presentation formatting in core.

Pass criteria:
- `grep -n serde crates/rentbook-core/src/billing/application/lease_account.rs` returns nothing, and crates/rentbook-core/Cargo.toml is unchanged.
- LedgerLine's fields are EntryKind, Date, Option<RentPeriod>, Money, Option<String>, bool and Money. No field is a String date, an i64 amount or a preformatted label.
- The new code imports only crate::leasing::application::LeaseTermsQuery from Leasing (no crate::leasing::domain::Lease or LeaseRepository).
- billing/application/mod.rs's `pub use lease_account::{...}` lists lease_ledger_view, LedgerView and LedgerLine.
- lease_account.rs stays under about 800 lines after the change (`wc -l`).

Failure examples:
- `#[derive(Serialize)]` is put on LedgerView so the Tauri layer can return it directly, which adds serde to rentbook-core.
- LedgerLine.date is a String formatted as YYYY-MM-DD in core, which leaks presentation into the domain.
- The use case reaches into leasing's LeaseRepository to check existence instead of going through LeaseTermsQuery.

Healer hint: If the Pending-equals-stored test or inv_b13 fails, build the Pending line straight from LeaseTracking::Pending's fields and start the fold from its amount; never route through apply_pending_opening_balance or ScratchTracking.

</details>

### Phase 2 — Add ledger command to the desktop app

Technical ID: `get-lease-ledger-command` · Billing · interface · medium blast radius

**Goal** — The desktop app exposes get_lease_ledger(leaseId). It returns the core Ledger view as a camelCase DTO: lines with kind, date, period, amount, payer, pending and runningBalance, plus closingBalance, with money as i64 minor units. The command is registered everywhere the repo's parity tests check, and it is mirrored in ui/src/ipc/contract.ts.

**Why** — The UI talks to the Rust core only through registered Tauri commands. The repo's tests require every command to appear in four places and in the TypeScript contract. Shipping the command, its registration and its tests together keeps every gate green, while leaving the screen for a separate, smaller change.

**Changes**
- In commands/billing.rs, add LedgerLineDto { kind: String, date: String, period: Option<String>, amount: i64, payer: Option<String>, pending: bool, running_balance: i64 } and LedgerViewDto { lines, closing_balance: i64 }, both with #[derive(Serialize)] and #[serde(rename_all = "camelCase")]. Add From<LedgerView>. Map EntryKind with an exhaustive match to 'OpeningBalance' | 'RentCharge' | 'Payment' | 'Adjustment' | 'Reversal' | 'WriteOff' | 'DepositTransfer'. Format dates as YYYY-MM-DD, periods with RentPeriod::to_string() (YYYY-MM), and money with .minor().
- Add #[tauri::command] async fn get_lease_ledger(session, lease_id: u64) using spawn_blocking(...).map_err(join_failed). Add pub fn get_lease_ledger_in(session: &Session, lease_id: u64) -> Result<LedgerViewDto, CommandError>, which mirrors preview_payment_in: session.with_store, then store.run with tx.rent_posting(), calling lease_ledger_view(&RepositoryLeaseTerms(leases), &*ledgers, &*tracking, LeaseId, store.installation()). It returns no events and calls no save.
- Register 'get_lease_ledger' in the build.rs COMMANDS list, in generate_handler! in lib.rs, and as 'allow-get-lease-ledger' in capabilities/default.json. Bump assert_eq!(declared.len(), 29) to 30 in tests/commands.rs.
- In ui/src/ipc/contract.ts, add the TS types LedgerEntryKind (string union), LedgerLineDto and LedgerViewDto, written by hand to match the Rust DTO. Add get_lease_ledger: { args: { leaseId: number }; result: LedgerViewDto } to Commands, and get_lease_ledger: ['leaseId'] to COMMAND_ARG_KEYS. Leave ERROR_KINDS unchanged.
- In payment_commands.rs, add command tests through get_lease_ledger_in: running balances after posting plus a partial payment and after an overpayment (negative closing balance); a two-year-old lease (copy the setup from tracking_start_commands.rs:207) with opening balance 0 has a closing balance of 0 after posting; a Pending lease shows one pending first line, and stored() is the same before and after the read; a discarded Draft whose id is reused shows no inherited lines; an unknown lease id gives refusal(...) with kind Domain and an id-free message.

**Files / areas**
- `src-tauri/src/commands/billing.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `src-tauri/tests/payment_commands.rs`
- `ui/src/ipc/contract.ts`

**How to verify**
- **LedgerViewDto maps the core view one-to-one, with no recomputation** — In src-tauri/src/commands/billing.rs, the EntryKind to String match lists all seven variants and has no `_ =>` arm.
- **contract.ts types mirror the Rust DTO field by field** — LedgerEntryKind in contract.ts lists 'OpeningBalance' | 'RentCharge' | 'Payment' | 'Adjustment' | 'Reversal' | 'WriteOff' | 'DepositTransfer', and the strings match the Rust match arms exactly.
- **get_lease_ledger_in reads only: no save, no events, stored state unchanged** — In get_lease_ledger_in, the closure passed to store.run returns an empty event list and contains no `.save(`, `.put(`, `.remove(` or record_/post_ call.
- **Unknown lease refuses as Domain with an id-free message; the command is registered everywhere** — A test in payment_commands.rs calls refusal(get_lease_ledger_in(&session, 999)) and asserts .kind == ErrorKind::Domain. The refusal() helper already asserts the message has no ASCII digit.
- **Serde DTOs live in src-tauri; core and store are untouched** — `git diff --name-only` for this phase lists no path under crates/.

**Done when** — A registered get_lease_ledger Tauri command (with get_lease_ledger_in and its DTO), mirrored in contract.ts. Its command tests pass in payment_commands.rs, and the registration count is 30. Every check under *How to verify* passes its bar.

**Depends on** — Add lease ledger view to Billing core

**Guards**
- g1: build.rs COMMANDS, generate_handler!, capabilities allow-get-lease-ledger and the commands.rs count (29 to 30) all change in this phase.
- g2: COMMAND_ARG_KEYS gets get_lease_ledger: ['leaseId'], which matches the Rust param lease_id; ERROR_KINDS is unchanged.
- g10: no new ErrorKind. Not-found uses the existing LeaseNotFound to Domain mapping, and overflow uses the billing Domain fallback.
- g8: the serde DTOs live in src-tauri, not in core, and SQL stays in rentbook-store.
- g11: test fixtures use invented names only.
- g5/g6: cargo test, clippy and fmt, plus ui typecheck, npm test and build, all pass.
- g3/g4: the contract.ts edit is type declarations only — no balance computation, no styles.

<details><summary>Reference — full rubric</summary>

#### LedgerViewDto maps the core view one-to-one, with no recomputation (`dto-faithful-mapping`, min 7)

From<LedgerView> for LedgerViewDto copies every line in order. kind comes from an exhaustive match to the seven EntryKind names, date from iso_date (YYYY-MM-DD), period from RentPeriod::to_string() (YYYY-MM), amount, runningBalance and closingBalance from .minor(), and payer and pending unchanged. No balance is summed in src-tauri. 10 = the exhaustive match has no wildcard arm, and a test asserts the exact serialized JSON keys (runningBalance, closingBalance); 8 = the mapping is correct and checked through command tests; below 7 = any balance recomputed in the adapter.

Pass criteria:
- In src-tauri/src/commands/billing.rs, the EntryKind to String match lists all seven variants and has no `_ =>` arm.
- LedgerLineDto and LedgerViewDto carry #[serde(rename_all = "camelCase")], like the existing PaymentSplitDto.
- Dates are formatted with the existing iso_date helper from commands/leases.rs, not with a new format_description.
- `grep -n "running_balance\|closing_balance" src-tauri/src/commands/billing.rs` shows only field copies through .minor(), with no + or .iter().sum().
- A test in src-tauri/tests/payment_commands.rs asserts concrete running_balance values per line after posting plus a partial payment, and a negative closing_balance after an overpayment.

Failure examples:
- kind is produced with format!("{:?}", entry.kind). That happens to match today, but it breaks silently if a variant is renamed or Debug is customised.
- closing_balance is computed in the DTO as lines.last().map(|l| l.running_balance).unwrap_or(0), which duplicates core logic and drifts from the core value on an empty Pending view.
- period is formatted by hand as `{year}-{month}` without zero-padding, so it shows '2026-5'.

#### contract.ts types mirror the Rust DTO field by field (`ts-contract-mirrors-dto`, min 8)

ui/src/ipc/contract.ts declares LedgerEntryKind as a union of exactly the seven kind strings Rust emits, and LedgerLineDto and LedgerViewDto with the same camelCase fields, nullability and number types as the Rust DTO. Commands.get_lease_ledger has args { leaseId: number } and result LedgerViewDto, and COMMAND_ARG_KEYS has get_lease_ledger: ['leaseId']. contract.test.ts checks names and arguments but NOT result shapes, so this dimension covers that gap. 10 = every field matches, including `period: string | null` and `payer: string | null`; 8 = one cosmetic mismatch with no type unsoundness; below 7 = a field name or nullability that differs from Rust.

Pass criteria:
- LedgerEntryKind in contract.ts lists 'OpeningBalance' | 'RentCharge' | 'Payment' | 'Adjustment' | 'Reversal' | 'WriteOff' | 'DepositTransfer', and the strings match the Rust match arms exactly.
- LedgerLineDto has kind, date, period (string | null), amount (number), payer (string | null), pending (boolean) and runningBalance (number). LedgerViewDto has lines and closingBalance.
- Option<String> fields are typed `string | null`, not `string | undefined` or optional `?:`, because serde serializes None as null.
- ERROR_KINDS in contract.ts is unchanged (`git diff ui/src/ipc/contract.ts` touches no ERROR_KINDS line).
- `cd ui && npm test` passes, which includes contract.test.ts.

Failure examples:
- `period?: string` is used. It type-checks, but the UI then tests `=== undefined` and renders the string 'null'.
- `kind: string` is declared instead of the LedgerEntryKind union, so a misspelled 'Writeoff' on the Rust side is never caught by tsc.
- The field is named running_balance (snake_case) in TS because it was copied from the Rust struct, so every value reads as undefined at runtime.

#### get_lease_ledger_in reads only: no save, no events, stored state unchanged (`command-is-read-only`, min 8)

get_lease_ledger_in mirrors preview_payment_in. It uses session.with_store and store.run with tx.rent_posting(), calls use_cases::lease_ledger_view with shared references, returns no events and calls no save. Tests prove that a Pending lease is still Pending after the read. 10 = the stored() helper is compared before and after on a Pending lease and on a billed lease; 8 = compared on the Pending lease; below 7 = no before/after test.

Pass criteria:
- In get_lease_ledger_in, the closure passed to store.run returns an empty event list and contains no `.save(`, `.put(`, `.remove(` or record_/post_ call.
- A test in payment_commands.rs calls stored(&session, id) before and after get_lease_ledger_in on a Pending lease, asserts the two are equal, and asserts that the view has exactly one line with pending == true.
- A test of a discarded Draft whose id is reused (following inv_b12_a_new_draft_reusing_a_discarded_id_inherits_nothing_and_is_refused) asserts the reused id's view has no lines from the discarded lease.
- The #[tauri::command] get_lease_ledger wraps the call in spawn_blocking(...).map_err(join_failed), like preview_payment.

Failure examples:
- get_lease_ledger_in calls use_cases::preview_payment-style scratch logic or post_due_rent first 'so the ledger is fresh', which writes RentCharges on a read.
- The read is run without store.run, so it uses a different session state and fails on a locked vault with a panic instead of a CommandError.
- There is no discarded-then-reused id test, so leftover ledger rows from a discarded Draft would show under the new lease.

#### Unknown lease refuses as Domain with an id-free message; the command is registered everywhere (`refusal-mapping-and-registration`, min 7)

An unknown lease id returns a CommandError of kind Domain through the existing AppError::LeaseNotFound mapping, with a message that contains no digits. No new ErrorKind is added. The command appears in build.rs COMMANDS, generate_handler!, capabilities 'allow-get-lease-ledger', and the declared-count assertion is moved from 29 to 30. 10 = the refusal test goes through the shared refusal() helper and asserts kind Domain; 8 = the refusal is tested; below 7 = a new ErrorKind is added or the count is not updated.

Pass criteria:
- A test in payment_commands.rs calls refusal(get_lease_ledger_in(&session, 999)) and asserts .kind == ErrorKind::Domain. The refusal() helper already asserts the message has no ASCII digit.
- src-tauri/src/error.rs and the ErrorKind enum are unchanged by this phase (`git diff --stat src-tauri/src/error.rs` is empty).
- src-tauri/tests/commands.rs asserts declared.len() == 30, and `cargo test --workspace` passes.
- src-tauri/capabilities/default.json contains "allow-get-lease-ledger".

Failure examples:
- A new ErrorKind::LedgerNotFound is added for the unknown-lease case, which also forces an ERROR_KINDS change that this phase was not meant to make.
- The command returns an empty view for an unknown id because the adapter maps LeaseNotFound to Ok(default), so the landlord cannot tell a bad id from an empty ledger.
- build.rs and lib.rs are updated but default.json is not, so the commands.rs parity test fails.

#### Serde DTOs live in src-tauri; core and store are untouched (`interface-layer-boundary`, min 8)

This phase changes only interface-layer files: src-tauri commands, registration, tests, and ui/src/ipc/contract.ts. Serialization and formatting stay in src-tauri, and rentbook-core and rentbook-store are not edited. 10 = the diff is exactly the seven planned files; 8 = there is at most one extra test-helper edit inside src-tauri/tests; below 7 = core or store is edited to make the adapter easier.

Pass criteria:
- `git diff --name-only` for this phase lists no path under crates/.
- LedgerLineDto and LedgerViewDto are defined in src-tauri/src/commands/billing.rs, and no Serialize derive is added anywhere in crates/rentbook-core.
- No SQL string or rusqlite import appears in src-tauri/src/commands/billing.rs.

Failure examples:
- Serialize is added to EntryKind in core so the DTO can embed it directly.
- A dedicated store query is added in rentbook-store to read the ledger 'faster', bypassing the core use case.

Healer hint: If contract.test or the commands.rs count fails, check that the name get_lease_ledger matches exactly across build.rs, generate_handler!, allow-get-lease-ledger, COMMAND_ARG_KEYS ['leaseId'] and the `fn get_lease_ledger(` parameter list (session, lease_id), then bump 29 to 30.

</details>

### Phase 3 — Add Ledger panel to Leases page

Technical ID: `ledger-panel-ui` · Billing · interface · medium blast radius

**Goal** — Every lease row on the Leases page gets a 'Ledger' button. It opens a read-only LedgerPanel in the page's slide-over. The panel lists each Ledger line's kind, date, period, amount and Running balance, plus the closing balance, exactly as get_lease_ledger returns them. The Pending opening balance line shows a visible 'pending' marker.

**Why** — This is the part the landlord actually sees. LedgerPanel goes in its own file because LeasesScreen.tsx is already 567 lines. The panel only displays numbers that came from Rust; it never adds them up.

**Changes**
- Create LedgerPanel.tsx: LedgerPanel({ call, leaseId, currency, onRefusal }). On mount it loads with useEffect and a `let active = true` guard, as OverviewScreen does, calling call('get_lease_ledger', { leaseId }). It renders a table of lines: kind, date, period or blank, formatMinor(amount, currency) and formatMinor(runningBalance, currency). It shows a 'pending' marker element on lines where pending is true, a closing balance row using formatMinor(closingBalance, currency), and an empty-state message when there are no lines. It does no arithmetic on amounts.
- In LeasesScreen.tsx, add { kind: 'ledger'; lease: LeaseRowDto } to the Panel union. Add an onLedger prop on LeaseRow that renders a 'Ledger' button with no status condition, className 'btn-small ghost' and aria-label `Ledger for lease ${lease.id}`. Render the panel inside <SlideOver title=... refusal={panelRefusal} onClose={closePanel}> when panel.kind === 'ledger'. The wiring only; no ledger logic goes in LeasesScreen.
- Add the ledger table, pending row and pending marker classes (for example .ledger-table, .ledger-line-pending, .ledger-pending-marker) to the existing ui/src/styles/screens/ledger.css, which is already imported by index.css. Use no style= props and no <style> tags.
- Create LedgerPanel.test.tsx, driving the panel through <LeasesScreen call={fakeCall(...)}> with get_lease_ledger mocked. Mock running balances that are deliberately NOT the sum of the amounts, and assert the formatted mocked values appear exactly. Also assert that the pending marker shows on the pending line, the closing balance shows, and a Ledger button appears on every row, across Draft, Active and Ended statuses.
- Show a loading state until get_lease_ledger resolves, and add a LedgerPanel.test.tsx case where the call rejects: the slide-over shows the refusal through onRefusal and no table.

**Files / areas**
- `ui/src/screens/LedgerPanel.tsx`
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/styles/screens/ledger.css`
- `ui/src/screens/LedgerPanel.test.tsx`

**How to verify**
- **The panel shows Rust's numbers and computes none** — `grep -nE "reduce\(|\+=|\.amount \+|runningBalance \+" ui/src/screens/LedgerPanel.tsx` returns nothing.
- **Pending marker, blank period, closing row and empty state are visible and testable** — LedgerPanel.test.tsx finds the text 'pending' (case-insensitive) inside the row of the pending line, and asserts that a non-pending row does not contain it.
- **A 'Ledger' button on every lease row opens the panel in the shared slide-over** — LedgerPanel.test.tsx renders <LeasesScreen call={fakeCall([[draft, active, ended]], { get_lease_ledger: ... })}> and finds a button named `Ledger for lease <id>` for each lease.
- **Loading follows the existing useEffect pattern and surfaces refusals** — LedgerPanel.tsx contains `let active = true` and a cleanup that sets it to false, and it sets state only when active.
- **Styling goes through ledger.css classes only** — `grep -n "style=" ui/src/screens/LedgerPanel.tsx` returns nothing, and no new style= appears in the LeasesScreen.tsx diff.

**Done when** — A LedgerPanel.tsx opened from a 'Ledger' button on every LeaseRow. It shows Rust-computed Running balances, the closing balance and the pending marker, and LedgerPanel.test.tsx passes. Every check under *How to verify* passes its bar.

**Depends on** — Add ledger command to the desktop app

**Guards**
- g3: the panel only formats DTO values with formatMinor. The test mocks running balances that are not a plain sum, to prove the UI does no balance arithmetic.
- g4: all styles go in ui/src/styles/screens/ledger.css (48 lines now, far below ~400); no inline style= and no <style>; no remote assets.
- g5: npm run typecheck, npm test (invoke mocked) and npm run build pass; no WebDriver.
- g2: contract.ts is not changed in this phase.

<details><summary>Reference — full rubric</summary>

#### The panel shows Rust's numbers and computes none (`no-ui-balance-arithmetic`, min 8)

LedgerPanel renders amount, runningBalance and closingBalance only through formatMinor(value, currency) on the DTO values. It does no +, -, reduce or sum on money. The test proves this with mocked running balances that are NOT the cumulative sum of the amounts. 10 = the mock also has a closingBalance that differs from the last running balance, and the test asserts both exact strings; 8 = a non-sum mock with exact assertions; below 7 = the mock's balances are a plain cumulative sum, which proves nothing.

Pass criteria:
- `grep -nE "reduce\(|\+=|\.amount \+|runningBalance \+" ui/src/screens/LedgerPanel.tsx` returns nothing.
- In ui/src/screens/LedgerPanel.test.tsx, get_lease_ledger is mocked through fakeCall with lines whose runningBalance values cannot be produced by summing their amounts (for example amounts 450000 and -100000 with running balances 999900 and 123400).
- The test asserts formatMinor(<mocked runningBalance>, currency) text appears for every line and formatMinor(<mocked closingBalance>, currency) appears once.
- A negative runningBalance in the mock renders with a leading '-' (formatMinor's own sign), not wrapped in parentheses or a 'CR' suffix added by the panel.

Failure examples:
- The test mocks amounts [450000, -100000] with running balances [450000, 350000], which a summing implementation also passes, so g3 is not proven.
- The panel computes the closing balance as lines.at(-1)?.runningBalance ?? 0 instead of using closingBalance, which hides a mismatch the core would report.
- The panel negates negative balances to show 'Credit 100.00', which is arithmetic on a money value.

#### Pending marker, blank period, closing row and empty state are visible and testable (`pending-and-closing-rendering`, min 7)

A line with pending true carries a visible 'pending' marker element (class ledger-pending-marker) and a row class ledger-line-pending. A null period renders blank, not 'null'. A closing balance row is always present. An empty lines array shows an empty-state message instead of an empty table. 10 = all four are asserted in tests; 8 = the pending marker and the closing row are asserted; below 7 = the marker is shown with color only and has no text or element a test can find.

Pass criteria:
- LedgerPanel.test.tsx finds the text 'pending' (case-insensitive) inside the row of the pending line, and asserts that a non-pending row does not contain it.
- The rendered table never contains the literal text 'null' or 'undefined' for the period cell of an OpeningBalance line.
- A test with { lines: [], closingBalance: 0 } shows the empty-state message and does not throw.
- The kind is shown as a readable label or the raw kind string, and the date is shown as returned (YYYY-MM-DD) without being reparsed with new Date().

Failure examples:
- The pending line is shown only through a CSS colour, so neither the landlord with colour-blindness nor the test can see it.
- `{line.period}` renders as an empty cell in React (fine), but a template string `${line.period}` renders 'null'.
- The date is formatted with new Date(line.date).toLocaleDateString(), which shifts by a day in negative-UTC time zones; that is date computation in the UI and forbidden by g3.

#### A 'Ledger' button on every lease row opens the panel in the shared slide-over (`ledger-button-wiring`, min 7)

LeaseRow renders a 'Ledger' button with className 'btn-small ghost' and aria-label `Ledger for lease ${id}` for every status, with no condition. Clicking it opens { kind: 'ledger', lease } in the existing <SlideOver refusal={panelRefusal} onClose={closePanel}>, with currency taken from panel.lease.currency. LeasesScreen holds only the wiring. 10 = the test checks Draft, Signed, Active and Ended rows and that the get_lease_ledger call carries the right leaseId; 8 = Draft, Active and Ended rows are checked; below 7 = the button is gated by status like Record payment.

Pass criteria:
- LedgerPanel.test.tsx renders <LeasesScreen call={fakeCall([[draft, active, ended]], { get_lease_ledger: ... })}> and finds a button named `Ledger for lease <id>` for each lease.
- After clicking one row's Ledger button, callsOf(call, 'get_lease_ledger') has exactly one entry whose args equal { leaseId: <that row's id> }.
- In ui/src/screens/LeasesScreen.tsx, the Panel union gains { kind: "ledger"; lease: LeaseRowDto }, and the new block renders <LedgerPanel> inside <SlideOver ... refusal={panelRefusal} onClose={closePanel}>.
- LeasesScreen.tsx grows by no more than about 30 lines, and no ledger table markup lives there.
- The existing LeasesScreen, LeaseLifecyclePanels, TrackingStartPanels and RecordPaymentForm tests still pass (`cd ui && npm test`).

Failure examples:
- The Ledger button is placed inside the `canRecordPayment(lease) &&` block, so Draft and Held rows get no button.
- LedgerPanel is given lease.currentRent's currency from a hard-coded 'ILS' instead of panel.lease.currency.
- The panel is rendered outside SlideOver as an inline table, so closing it and the refusal banner don't work like the other panels.

#### Loading follows the existing useEffect pattern and surfaces refusals (`load-lifecycle-and-refusal`, min 7)

LedgerPanel loads once on mount with useEffect and a `let active = true` cleanup guard, as OverviewScreen does. A rejected call is passed to onRefusal (so SlideOver's refusal banner shows) and is never swallowed. Reopening for a different lease reloads. 10 = a test covers the refusal path and the guard is in place; 8 = the guard is in place and the refusal is wired; below 7 = no cleanup guard, or errors are dropped.

Pass criteria:
- LedgerPanel.tsx contains `let active = true` and a cleanup that sets it to false, and it sets state only when active.
- The effect's dependency list includes leaseId, so opening a second lease's ledger calls get_lease_ledger again.
- A test mocks get_lease_ledger to reject with a CommandError-shaped object and asserts the slide-over shows an alert, through onRefusal, and no table.
- A loading state is rendered before the promise resolves (no flash of the empty-state message).

Failure examples:
- The empty-state message renders while the call is still pending, so every ledger first says 'No entries yet'.
- The .catch(() => {}) swallows refusals, so an unknown-lease refusal leaves a blank panel.
- No active guard, so closing the panel quickly triggers a React state-update-on-unmounted warning in tests.

#### Styling goes through ledger.css classes only (`csp-safe-styling`, min 8)

The new table and marker styles live in ui/src/styles/screens/ledger.css, which index.css already imports. LedgerPanel.tsx and the LeasesScreen changes have no style= prop, no <style> tag and no remote asset. 10 = classes reuse existing tokens (var(--line), var(--ink-3)) and numeric cells use the existing .num class; 8 = all styling is in classes; below 7 = any inline style.

Pass criteria:
- `grep -n "style=" ui/src/screens/LedgerPanel.tsx` returns nothing, and no new style= appears in the LeasesScreen.tsx diff.
- ui/src/styles/screens/ledger.css defines .ledger-table, .ledger-line-pending and .ledger-pending-marker (or equivalent names used in the TSX), and the file stays under about 400 lines.
- Amount and balance cells use className "num", like the existing lease rent cell.
- `cd ui && npm run build` passes.

Failure examples:
- The pending row is highlighted with style={{ opacity: 0.7 }}, which breaks the strict CSP rule.
- A new ledger-panel.css file is created but never imported from index.css, so the table renders unstyled.

Healer hint: If the no-arithmetic or pending tests fail, make the mock's runningBalance and closingBalance deliberately inconsistent with the amounts, and render only formatMinor(dtoValue, currency) plus a text 'pending' marker element on lines[i].pending.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: LeaseLedger signed amount per entry and balance API | present — crates/rentbook-core/src/billing/domain/lease_ledger.rs: entries() -> &[LedgerEntry] at :78, balance() -> Money at :83 ('sum of every entry's signed amount; positive means the tenant owes'), currency() at :74. Also outstanding(charge) :92, unallocated(id) :97, credit() :102, open_charges() :108, total_outstanding() :113, tracking_start() :119. LedgerEntry (domain/ledger_entry.rs) has id(), kind(), signed_amount() -> Money, period() -> Option<RentPeriod>, date() -> Date, note(), payer() -> Option<&str>, reverses_entry_id(). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Build each line from entry.signed_amount(), and fold a running total with Money::checked_add. Assert that the final total equals ledger.balance(). Do not use outstanding/credit/total_outstanding: they belong to the h17 shape, which the user rejected. |
| needs: entry kinds, dates and periods | present — EntryKind enum (ledger_entry.rs:6-14) = OpeningBalance, RentCharge, Payment, Adjustment, Reversal, WriteOff, DepositTransfer. Every LedgerEntry has a non-optional date: Date. A RentCharge has both a date and a period: post_rent_charge(period, date, amount) at lease_ledger.rs:156, and restore refuses a RentCharge without a period (InconsistentLedgerParts::RentChargeWithoutPeriod). period is None for every other kind, including a positive OpeningBalance. | crates/rentbook-core/src/billing/domain/ledger_entry.rs | Each line carries a date. The period is Option, Some only for RentCharge. The DTO's period is Option<String> in 'YYYY-MM' form via RentPeriod::to_string(), the same as PaymentAllocationDto. |
| needs: Reversal as an entry kind | present — EntryKind::Reversal exists. LeaseLedger::reverse(target_id, date, note) at lease_ledger.rs:252 appends a Reversal whose signed_amount is target.signed_amount().checked_neg() with reverses_entry_id = Some(target). A Reversal cannot itself be reversed. No Tauri command creates a Reversal, Adjustment, WriteOff or DepositTransfer. write_off exists only as a core use case (application/write_off.rs) and has no command. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | The running balance needs no special case for a Reversal: its own signed amount already brings the balance back. Reversal can only be tested in core unit tests (ledger.reverse in an active_with builder). Command tests cannot produce one. |
| needs: reading LeaseTracking Pending | present — port LeaseTrackingRepository (application/ports.rs:27-37) with get(&self, lease_id) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError>, plus put/remove/held_lease_ids. LeaseTracking (domain/lease_tracking.rs) is enum { Held, Pending { tracking_start: Date, opening_balance: Money } } and is Copy. apply_pending_opening_balance (tracking_start.rs:11) is a WRITE path: it posts the OpeningBalance and calls tracking.remove. | crates/rentbook-core/src/billing/application/ports.rs | lease_ledger_view should take tracking: &dyn LeaseTrackingRepository (shared ref, as preview_payment does) and match on get(). It must NOT call apply_pending_opening_balance, even through ScratchTracking. Build the pending line directly from tracking_start and opening_balance. |
| needs: lease_account.rs use-case signature shape | present — preview_payment(terms: &dyn LeaseTermsQuery, ledgers: &dyn LeaseLedgerRepository, tracking: &dyn LeaseTrackingRepository, lease_id: LeaseId, payment: Payment, today: Date) -> Result<PaymentSplit, AppError>. record_lease_payment takes &mut for ledgers and tracking. Ports are passed as trait objects, and the return type is Result<_, AppError>. Public items are re-exported from billing/application/mod.rs:17-19 (preview_payment, record_lease_payment, Payment, PaymentAllocation, PaymentSplit). | crates/rentbook-core/src/billing/application/lease_account.rs | Add lease_ledger_view(terms: &dyn LeaseTermsQuery, ledgers: &dyn LeaseLedgerRepository, tracking: &dyn LeaseTrackingRepository, lease_id) -> Result<LedgerView, AppError> with all-shared refs. Add LedgerView and LedgerLine to the pub use list in application/mod.rs. |
| needs: how commands/billing.rs builds ports | present — every billing command has a #[tauri::command] async fn that runs spawn_blocking(move \|\| x_in(&session, ...)).map_err(join_failed)?, plus a pub fn x_in(session: &Session, ...) -> Result<Dto, CommandError> that does session.with_store(\|store, today\| store.run(\|tx\| { let (leases, ledgers, tracking) = tx.rent_posting(); use_case(&RepositoryLeaseTerms(leases), &*ledgers, &*tracking, ...)?; Ok((x, Vec::<LeasingEvent>::new())) }, &[])). rent_posting() is declared at crates/rentbook-core/src/application/unit_of_work.rs:58 and returns (&mut dyn LeaseRepository, &mut dyn LeaseLedgerRepository, &mut dyn LeaseTrackingRepository). No read-only accessor exists. DTOs derive Serialize with #[serde(rename_all = "camelCase")], and money is i64 minor via .minor(). | src-tauri/src/commands/billing.rs | get_lease_ledger(session, lease_id: u64) and get_lease_ledger_in should follow preview_payment_in exactly. Pass &*ledgers and &*tracking and return no events. Integration tests import the pub get_lease_ledger_in. |
| needs: Money checked add | present — crates/rentbook-core/src/shared/money.rs: checked_add(self, other) -> Result<Money, MoneyError> at :72, plus checked_sub and checked_neg, zero(installation) at :57, minor() and currency(). BillingError has #[from] MoneyError (errors.rs:9), and AppError wraps BillingError. | crates/rentbook-core/src/shared/money.rs | Running sum: acc.checked_add(entry.signed_amount()).map_err(BillingError::from)?. Overflow then becomes AppError::Billing, which error.rs maps to the generic Domain refusal. No new ErrorKind is needed. |
| needs: zero currency for an empty or absent ledger | unknown/gap — with no stored ledger (Held, never billed, or a Draft/Signed lease with no Pending), there is no LeaseLedger to take a currency from. Money::zero needs a Currency. LeaseStanding (lease_terms_query.rs:19-24) has lease_id, due_day and ended, but no currency. The command layer has store.installation() and installation_money() (commands/leases.rs:376). | crates/rentbook-core/src/leasing/application/lease_terms_query.rs | The plan must choose a currency source for the zero closing balance. Options: pass installation: Currency into lease_ledger_view from store.installation(), or make the core closing balance Option<Money> and have the DTO send 0. In either case the DTO can send the plain i64 closing balance, and the UI already has lease.currency for formatMinor. |
| needs: not-found mapping for an unknown lease id | present — AppError::LeaseNotFound(_) maps to CommandError::domain("that lease is not on record") (ErrorKind::Domain) at src-tauri/src/error.rs:159. Billing core does the check through LeaseTermsQuery::lease_standing(lease_id)?.ok_or(AppError::LeaseNotFound(lease_id)) (arrears.rs:41, write_off.rs:19). set_tracking_start_in does it in the command with leases.get(..).ok_or(AppError::LeaseNotFound). lease_standing returns Some for Draft and Signed leases too. | src-tauri/src/error.rs | Use terms.lease_standing(lease_id)?.ok_or(AppError::LeaseNotFound(lease_id)) in core so that Leasing internals stay out of Billing. The refusal arrives as kind 'Domain' with an id-free message. Add no ErrorKind and leave ERROR_KINDS unchanged. |
| needs: discarded Draft id reuse leaves nothing behind | present — discard_lease_in (commands/leases.rs:292-300) calls use_cases::discard_lease and then tx.rent_posting().2.remove(lease_id) in the same run. A Draft never has a ledger, because posting and payments refuse Draft/Signed (INV-B12). The existing test inv_b12_a_new_draft_reusing_a_discarded_id_inherits_nothing_and_is_refused (payment_commands.rs:345) builds this scenario. | src-tauri/src/commands/leases.rs | The reused-id ledger test can copy the setup of the test at :345 and assert get_lease_ledger_in returns only the new draft's own pending line (or nothing). No core change is needed. |
| needs: Pending and ledger never coexist | present — set_tracking_start requires the record to be Held and the ledger to be empty (tracking_start.rs:28-47). apply_pending_opening_balance removes Pending when it writes OpeningBalance, which runs in post_due_rent and open_ledger. record_new_lease_tracking writes Pending at draft time, so Draft and Signed leases can have Pending with no ledger. | crates/rentbook-core/src/billing/application/tracking_start.rs | The pending line is usually the only line. It can appear on Draft/Signed/Active-unposted leases, so the Ledger button on every row can show it. Putting it first is still correct if both ever exist. |
| needs: EntryKind to string for the DTO | missing in src-tauri — rentbook-core has no serde dependency (guard g8). The only EntryKind-to-text mapping is in crates/rentbook-store/src/mapping/billing.rs:14-30 ('OPENING_BALANCE', ...), and it is store-internal. | crates/rentbook-store/src/mapping/billing.rs | commands/billing.rs needs its own exhaustive match from EntryKind to a DTO string, either PascalCase ('OpeningBalance', ...) or a Serialize DTO enum. contract.ts must mirror it as a string union. Do not add serde to core. |
| needs: Tauri command registration points | present — src-tauri/build.rs COMMANDS (29 entries, ends with 'record_payment' at :30), src-tauri/src/lib.rs generate_handler! with commands::billing::* at :60-63, src-tauri/capabilities/default.json with 'allow-record-payment' last at :35, src-tauri/tests/commands.rs:671 assert_eq!(declared.len(), 29). | src-tauri/tests/commands.rs | Add 'get_lease_ledger' to all three lists and bump the count to 30 in the same phase as the command. |
| guard g1: command registration parity | applies — commands.rs checks that build.rs COMMANDS, generate_handler! and capabilities 'allow-<kebab>' are equal, with a count of 29. | src-tauri/tests/commands.rs | The command phase must edit build.rs, lib.rs, capabilities/default.json ('allow-get-lease-ledger') and the commands.rs count (29 to 30) together, or cargo test fails. |
| guard g2: contract.ts mirror | applies — ui/src/ipc/contract.test.ts parses generate_handler! names and the parameter names of `pub (async )?fn <command>(` in src-tauri/src/commands/*.rs, skipping State<..>, and compares them with COMMAND_ARG_KEYS (contract.ts:257-290). It does NOT check DTO field shapes. Commands interface at contract.ts:209. | ui/src/ipc/contract.test.ts | Add get_lease_ledger: { args: { leaseId: number }; result: LedgerViewDto } to Commands and get_lease_ledger: ['leaseId'] to COMMAND_ARG_KEYS. Name the Rust param lease_id. DTO fields are not tested automatically, so keep the Rust DTO and the TS interface in sync by hand, preferably in the same phase as the command, or the UI phase follows it. |
| guard g3: UI never computes balances | applies — formatMinor(minor, currency) in ui/src/screens/money.ts is the only display helper. RecordPaymentForm shows the DTO values it gets back, unchanged. | ui/src/screens/money.ts | LedgerPanel renders runningBalance and closingBalance only as given. LedgerPanel.test.tsx should mock running balances that are not a plain sum of the amounts, to prove the UI does no arithmetic. |
| guard g4: strict CSP in ui | applies — ledger.css already exists (48 lines, payment-preview classes only) and is imported in ui/src/styles/index.css:14. | ui/src/styles/screens/ledger.css | Put the ledger table, pending-row and pending-marker classes (e.g. .ledger-line-pending) in ledger.css. No style= props and no <style> tags. index.css needs no change. |
| guard g11: invariant test ids | applies — decisions.md says the next free billing id is INV-B13. The existing tests follow names like inv_b12_held_lease_refuses_payment. | docs/roadmaps/rentbook/decisions.md | If the plan makes 'last running balance == balance() and the view never writes' an invariant, name its test inv_b13_... and record INV-B13 in decisions. Fixtures use invented names only (e.g. 'Invented Payer'). |
| guard g8: core dependency limits | applies — rentbook-core may only depend on thiserror and time, so LedgerView in core cannot derive Serialize. | crates/rentbook-core/Cargo.toml | Serialization DTOs (LedgerViewDto, LedgerLineDto) go in src-tauri/src/commands/billing.rs with From<LedgerView>, the same pattern as PaymentSplitDto. |
| guard g10: no new ErrorKind | applies — the view adds no refusal. Not-found uses the existing Domain mapping, and overflow uses the generic billing Domain fallback (error.rs billing_refusal '_' arm). | src-tauri/src/error.rs | Leave ErrorKind and ERROR_KINDS unchanged. Return Held, unknown tracking and no ledger as an empty view, not as a refusal. |
| guard (missing from file): id-free refusal messages tested by helper | present convention — payment_commands.rs:181 refusal() asserts that a CommandError message has no ASCII digits. The command test files use the *_in functions directly, without Tauri. | src-tauri/tests/payment_commands.rs | Write the unknown-lease test for get_lease_ledger_in with refusal(...) and assert kind == ErrorKind::Domain. |
| needs: src-tauri test helpers for vault, leases, posting, payments | present — in payment_commands.rs: set_up(dir) (ILS vault, today 2026-05-10), relock(session) (unlock posts due rent), fixture(session,label) -> Fixture{unit_id,tenant_id}, terms(&at,start,end) (rent 450_000, due_day 1), tracked(terms, start, balance) -> DraftLeaseTerms with a Pending tracking start, billed_lease(session) (lease from 2026-03-01 posted Mar-May after relock), stored(session,id) -> (Option<LeaseLedger>, Option<LeaseTracking>), kinds(session,id), refusal(result), old_vault_session(dir) (Held lease id 1 from before migration 0007). The two-year-old opening-balance-0 scenario already exists in tracking_start_commands.rs:207 (terms 2024-05-01..2027-04-30). Helpers are copied per file, not shared. | src-tauri/tests/payment_commands.rs | Put the ledger command tests in payment_commands.rs and reuse billed_lease, tracked, stored and the discard-reuse setup. The two-year-old case needs the setup copied from tracking_start_commands.rs:207, or a small local helper. |
| needs: core test helpers in lease_account.rs | present — the tests module in lease_account.rs (from about :148) has lease_id(), ils(), shekels(minor), period(text), paying(minor), draft(uow, active), active_with(\|ledger\| ...) -> InMemoryUnitOfWork, preview/record wrappers using uow.run with tx.parts(), kinds(uow), entry(id). It also has FakeLeaseTracking::default()/holding([...]) in fake_tracking.rs (cfg(test)) and InMemoryUnitOfWork::ledger(lease_id) for checking reads. | crates/rentbook-core/src/billing/application/lease_account.rs | Write view tests with active_with plus a FakeLeaseTracking. Check that nothing was written by comparing uow.ledger(lease_id()) and tracking.get() before and after, as preview_equals_what_is_saved_on_a_part_paid_ledger does. Note: tx.parts() gives only leases and ledgers, and tests pass tracking separately. |
| size: files near limits | Line counts: lease_account.rs 486 (about 145 lines of code, the rest tests), lease_ledger.rs 2189, commands/billing.rs 239, payment_commands.rs 493, commands.rs 1741, LeasesScreen.tsx 567, LeasesScreen.test.tsx 510, RecordPaymentForm.tsx 163, contract.ts 310, ledger.css 48. A reviewer blocked the h17 lease-ledger-slice for blast radius (12 files). | ui/src/screens/LeasesScreen.tsx | Split into phases: (1) core view in lease_account.rs + mod.rs; (2) command, DTO, registration, contract.ts and command tests; (3) LedgerPanel.tsx + LeasesScreen wiring + ledger.css + test. lease_account.rs could become large with view tests; a sibling module (e.g. application/lease_ledger_view.rs) would be cleaner, but the decisions name lease_account.rs, so changing that needs a recorded decision. Keep LedgerPanel logic out of LeasesScreen.tsx. |
| needs: LeasesScreen Panel union and LeaseRow buttons | present — LeasesScreen.tsx:55-61: type Panel = {kind:'draft'} \| {kind:'end';lease} \| {kind:'changeRent';lease} \| {kind:'renew';lease} \| {kind:'recordPayment';lease} \| {kind:'setTrackingStart';lease}. openPanel(next) at :137. LeaseRow props are a long list of on* callbacks (:362-379), wired at :245-249. Buttons are conditional per status, use className 'btn-small' or 'btn-small ghost', and have aria-label like `Record payment for lease ${lease.id}`. They sit inside one <td className="num">, which a TypedConfirmation replaces while a discard is being confirmed. Each panel renders as {panel?.kind === 'x' && records && <SlideOver title refusal={panelRefusal} onClose={closePanel}>…}. | ui/src/screens/LeasesScreen.tsx | Add {kind:'ledger'; lease: LeaseRowDto} to Panel and an onLedger prop. Render the button with no status condition, aria-label `Ledger for lease ${id}`, label 'Ledger'. Note: a row in discard confirmation hides all buttons, so 'button on every row' holds only outside that state. The read-only panel does not use submitPanel, and SlideOver focus is a no-op because the panel has no fields. |
| needs: how RecordPaymentForm loads data | present — RecordPaymentForm gets call: Call, leaseId and currency as props from LeasesScreen. It calls call('preview_payment', {...}) on a button press, not on mount, and reports errors through onRefusal(setPanelRefusal). The load-on-mount pattern is OverviewScreen.tsx:92-94 (useEffect with a `let active = true` guard calling call('get_overview_summary').then(...)). Tests use leaseFixture.ts fakeCall(lists, answers) with answers keyed by CommandName, and lease({...}) row builders, rendering through <LeasesScreen call=...>. | ui/src/screens/RecordPaymentForm.tsx | LedgerPanel({call, leaseId, currency, unit, tenants, onRefusal}) loads with useEffect and the active-guard on mount, and shows refusals in the SlideOver refusal slot. LedgerPanel.test.tsx can drive it through LeasesScreen with fakeCall answers: { get_lease_ledger: () => Promise.resolve(VIEW) }. |
| needs: read-only command leaves storage unchanged | present — store.run commits on success. SQLite ledger save is append-only (guard g13), but a view that never calls save or put/remove writes nothing. The existing test a_preview_changes_nothing_stored (payment_commands.rs:223) compares stored() before and after. | src-tauri/tests/payment_commands.rs | Copy the before/after stored() comparison for get_lease_ledger_in on a Pending lease: the ledger stays None and the tracking stays Some(Pending). |
| conflict: h17 rev0 lease-ledger-slice shape | The dropped phase in docs/roadmaps/rentbook/horizons/horizon-17-rent-posting-and-payments-roadmap.rev0.json specifies lines with allocations, per-charge outstanding, total_outstanding and credit, and lease_ledger_view(ledgers, tracking, lease_id) with no terms port. decisions.md:118 (the Pending line is a marked first line, computed and never stored) and :120 (moved to h18, extends lease_account.rs, commands/billing.rs, ledger.css) still bind. | docs/roadmaps/rentbook/decisions.md | Record a decision that the h18 shape (running balance + closing balance only) replaces the rev0 columns. Keep the binding parts: the file locations and the Pending line. Add the terms port, or a command-side existence check, for not-found, because rev0 had none. |
| conflict: closing balance vs balance() when Pending | By design there is no conflict: when Pending exists there is no ledger (see the coexistence finding), so balance() does not apply. The success definition says closing = balance() for stored ledgers and closing = balance() + pending amount when Pending. | crates/rentbook-core/src/billing/application/tracking_start.rs | Compute closing as the last running balance (or zero), and assert it equals ledger.balance() (+ pending) in tests rather than computing it two ways in production code. |

## Repo guards this plan works under

| Guard | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (allow-<kebab>); commands.rs:671 asserts declared.len() == 29, so each new command bumps that count. | on cargo test --workspace | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | 2 |
| g2 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals generate_handler! names and pub fn arg names in src-tauri/src/commands/*.rs; ERROR_KINDS equals ErrorKind order; currencies and countries match Rust. | on npm test (ui) | ui/src/ipc/contract.test.ts | 2, 3 |
| g3 | UI never computes balances, allocations, dates, rent or touches keys — it displays what Rust returns; no Tauri plugins; capabilities minimal. | always | docs/adr/0001-tauri-rust-core.md; decisions.md (h1) | 2, 3 |
| g4 | Strict CSP: no <style> tags or inline style= props (one accepted exception OverviewScreen.tsx occupancy bar), no remote fonts/icons/URLs. | always | src-tauri/tauri.conf.json | 2, 3 |
| g5 | npm run typecheck, npm test (vitest, invoke mocked) and npm run build pass; no WebDriver. | always | ui/package.json; decisions.md (h9) | 2, 3 |
| g6 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. | always | Cargo.toml workspace; vision.md | 1, 2 |
| g7 | Leases never end automatically; no expire job (posting on unlock must not end leases). | always | docs/adr/0002-leases-never-end-automatically.md | 1 |
| g8 | #![forbid(unsafe_code)] in every crate; rentbook-core normal deps only thiserror and time; only rentbook-store touches SQL. | always | crates/*/src/lib.rs; decisions.md h1/h6 | 1, 2 |
| g9 | External dependencies pinned to exact versions ('='); known gap: crates/rentbook-core/Cargo.toml time = "0.3" unpinned. | always | Cargo.toml files; ui/package.json; decisions.md h6 | — |
| g10 | New refusal ErrorKinds are appended per screen when first used, with id-free messages; ERROR_KINDS in ui/src/ipc/contract.ts must follow; other AppErrors map to a redacted Domain catch-all. | always | decisions.md (h10); src-tauri/src/error.rs | 2 |
| g11 | Every new invariant gets a unit test named with its INV id (inv_b…, inv_l…; next free leasing id INV-L19, next free billing id INV-B13); fixtures use invented data only. | always | decisions.md h1, h14, h16 | 1, 2 |
| g12 | No push unless the user explicitly asks; commits titled 'Horizon NN — <title> (Rentbook)'. | always | decisions.md h2 | — |
| g13 | New stored columns come via rentbook-store migrations (0007_billing_lease_tracking.sql exists; next 0008); row mapping by fixed text match, dates 'YYYY-MM-DD', money INTEGER minor + TEXT currency; ledger save is append-only. | always | decisions.md h6 | — |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | always | decisions.md h11-h12 | — |

## Out of Scope

- Per-charge 'still owed' (outstanding) column, a paid/open tag per charge, and showing allocations under payments: the user confirmed a running balance only.
- Separate total-outstanding and Credit figures beside the balance: the closing Running balance already gives owed (positive) or Credit (negative), and the user asked for nothing more.
- Creating, reversing or correcting entries from the Ledger view (payment reversal, Adjustment, WriteOff, DepositTransfer entry): the view is read-only, and these entry kinds are only displayed if present (h17 deferral).
- Changing the tracking start or opening balance from the ledger: this is forbidden once entries exist (INV-B1/B10), and set_tracking_start already exists for Held leases.
- Arrears view, aging, and Overview arrears/overdue tiles or deep-links: not asked; they remain open MAP questions.
- Full Lease-detail screen (rent schedule, deposit, documents): only the ledger part moved to h18.
- Ledger export, print, CSV or PDF statement: not asked, and backup/export work is a separate stream.
- Filtering, date ranges, paging or search inside the ledger: one lease's ledger is small, and no requirement asks for it.
- Property-wide or tenant-wide combined ledgers: the task is per lease.
- PaymentRecorded/RentPosted events, AllocationId and manual allocation override: excluded by h3 decisions.
- Proration of partial months (spec D7): handled by manual Adjustment, not here.
- Auto-refreshing the Ledger panel after posting or a payment elsewhere: the panel loads when opened, and refresh-after-save is an open MAP question.
- Manual tauri:dev runs owed from h11 to h17: per the h16 decision, these are done by the user outside the horizons.
- Per-charge outstanding column, paid/open tags, allocations under payments, and separate total_outstanding/credit fields: the user confirmed running balance plus closing balance only (this replaces the h17 rev0 shape).
- Auto-refreshing an open Ledger panel after posting or a payment elsewhere: the panel loads when opened; refresh-after-save is still an open MAP question.
- Paging, date filters, search, and export/print/CSV/PDF of the ledger: one lease's ledger is small and none of this was asked.
- Moving the view into a sibling module (application/lease_ledger_view.rs) to keep lease_account.rs small: binding decision 4 names lease_account.rs, so this needs its own recorded decision later if the file grows too large.

## Success Criteria

- Done and correct means all of the following. (1) rentbook-core gains a read-only lease_ledger_view in crates/rentbook-core/src/billing/application/lease_account.rs. It reads the LeaseLedger and the LeaseTracking record through Billing-owned ports (plus Leasing's LeaseTermsQuery for the existence check) and returns a LedgerView. The view holds the Ledger lines in ledger order (LedgerEntryId). Each line carries its kind (OpeningBalance, RentCharge, Payment, Adjustment, Reversal, WriteOff or DepositTransfer), date, RentPeriod where relevant, signed amount, payer where relevant, a pending flag and a running_balance. running_balance is the cumulative sum of signed amounts up to and including that line: positive means owed, negative means Credit. The view also holds a closing balance. (2) For a stored ledger, the last line's running_balance and the closing balance equal LeaseLedger::balance(). An empty ledger gives no lines and a closing balance of 0. (3) When LeaseTracking is Pending(tracking start, opening balance), the view returns exactly one first line marked pending. Its date is the tracking start, its amount is the opening balance, its running_balance is that amount, and the closing balance includes it. Nothing is written to the ledger or to the tracking record. A Held lease returns an empty view, not an error. (4) Core unit tests prove the running balance after an OpeningBalance, rent charges, a partial payment, an overpayment (negative = Credit) and a Reversal. They also prove the Pending first line, including the opening balance 0 case, and that a read leaves the stored ledger unchanged. Any new invariant test uses the next free id, INV-B13. (5) A new Tauri command get_lease_ledger(leaseId) in src-tauri/src/commands/billing.rs returns the LedgerView DTO, runs inside store.run and adds no new ErrorKind. It is registered in build.rs, generate_handler! and capabilities/default.json. The count in src-tauri/tests/commands.rs goes from 29 to 30. ui/src/ipc/contract.ts mirrors the command, its arg keys and the DTO. (6) Command tests in src-tauri/tests/payment_commands.rs cover: running balances after posting plus a partial payment and after an overpayment; a two-year-old lease with opening balance 0 showing a closing balance of 0 after posting; a Pending opening balance appearing as a pending first line while the stored ledger stays absent or unchanged; and a discarded Draft whose reused lease id shows no inherited lines. (7) A LedgerPanel in the LeasesScreen page-owned slide-over opens from a 'Ledger' button on every LeaseRow (outside discard confirmation). It renders each line's kind, date, period, amount and running balance with formatMinor only, and does no arithmetic. The pending line shows a visible 'pending' marker. Styles go only in ui/src/styles/screens/ledger.css. A LedgerPanel.test.tsx (invoke mocked) proves values appear exactly as mocked, the pending marker shows, and the button appears on every row. (8) All gates pass: cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings, cargo fmt --check, and in ui/ npm run typecheck, npm test and npm run build.
- Add lease ledger view to Billing core: A pub lease_ledger_view use case in billing/application/lease_account.rs, re-exported from mod.rs. Unit tests, including inv_b13_..., prove the running balances, the Pending first line, the empty views, the not-found refusal, and that a read leaves the stored ledger and tracking record unchanged.
- Add ledger command to the desktop app: A registered get_lease_ledger Tauri command (with get_lease_ledger_in and its DTO), mirrored in contract.ts. Its command tests pass in payment_commands.rs, and the registration count is 30.
- Add Ledger panel to Leases page: A LedgerPanel.tsx opened from a 'Ledger' button on every LeaseRow. It shows Rust-computed Running balances, the closing balance and the pending marker, and LedgerPanel.test.tsx passes.

## Candid Review

- Verdict: **Go**
- Biggest worry: Phase 1 builds the Pending line by hand and forbids calling apply_pending_opening_balance. preview_payment already reuses it safely through ScratchTracking (lease_account.rs:36-48,126), so the shown line could drift from the OpeningBalance entry that later gets stored. → addressed by an added Phase 1 test that the Pending line equals the stored OpeningBalance (user-confirmed).
- Size check: LedgerView lines returned per get_lease_ledger IPC call (transient response, not stored): ~150 B per JSON line x ~250 lines (estimate: a 10-year lease = 120 monthly RentCharges + ~120 Payments + a few others; no real large fixture exists) = ~37 KB vs Tauri IPC response / webview memory (many MB); nothing is persisted — ok

## Alignment Preview

- Concern: lease_account.rs grows from 486 to roughly 700+ lines. Mitigation: keep it compact; if it passes about 800 lines, note it for a move to a sibling module in a later horizon.
- The user accepted the first preview with its 8 assumptions (0 redirects).

## Quality Gate

- Path: lite, one critic pass.
- Critic: all 11 dimensions passed (scores 8–9). 0 blockers, 0 majors, 5 minors.
- Fixed directly, with no heal call: removed duplicate out-of-scope entries; added a g3/g4 guard note for the contract.ts edit; added the loading state and refusal test to Phase 3; clarified the zero-opening-balance test in Phase 1; corrected two wordings in the success criteria (LeaseTermsQuery is Leasing-owned; the button is hidden during discard confirmation).
- No verification call was needed. Verdict: **passed**.

## Cost

- Agent calls: 7 (memory brief, analysis, discovery, decomposition, candid review, rubrics, critic), against a lite budget of 7–9. No stage overran.

## Full analysis

**Domain shape:** business: The objective concerns a landlord-recognizable billing concept — a lease's statement of charges, payments, running balance and a pending opening balance — governed by Billing rules (credit, opening balance, tracking), even though it spans core, Tauri command and UI.

| Term | Meaning |
|---|---|
| Ledger view | The read-only, core-computed statement of one lease's LeaseLedger (LedgerView): ordered Ledger lines plus the closing balance; never saves anything. |
| Ledger line | One row of the Ledger view: one stored ledger entry (OpeningBalance, RentCharge, Payment, Adjustment, Reversal, WriteOff, DepositTransfer) or the computed Pending opening-balance line, with kind, date, period, signed amount, payer and running balance. |
| Running balance | The total owed after a Ledger line: the cumulative sum of signed amounts up to and including it, computed by the Rust core; positive = owed, negative = Credit. |
| Pending opening balance | The opening balance held in a Pending LeaseTracking record before the first post or payment writes the OpeningBalance entry; shown as a marked first Ledger line, computed and never stored. |
| LeaseTracking | Billing-owned per-lease record, Held or Pending(tracking start, opening balance), stored in billing_lease_tracking; source of the Pending opening balance. |
| Charge | A ledger entry the tenant owes: RentCharge, positive Adjustment or positive OpeningBalance. |
| Credit | Money paid but not applied to any Charge; appears as a negative Running balance. |
| Billing | The bounded context that owns lease ledgers, rent posting, payments and LeaseTracking. |

**Assumptions**
- The user's confirmed shape replaces the dropped h17 lease-ledger-slice plan for the balance column. That plan's per-charge outstanding, per-payment allocations, total_outstanding and credit fields are not shown. Only the Running balance per line and a closing balance are shown. The rest of the dropped phase's shape still applies: the core view in lease_account.rs, get_lease_ledger in commands/billing.rs, the Ledger button on every LeaseRow, ledger.css, and the count going from 29 to 30.
- Running balance = the cumulative sum of each entry's signed_amount in ledger (LedgerEntryId) order, with the Pending line first when present. Allocations and Releases move no money, so they do not change it. A Reversal line changes it by its own signed amount.
- Per the h17 decisions, a Pending LeaseTracking record exists only while the lease has no ledger: the first post or payment writes the OpeningBalance and removes Pending. So the Pending line normally appears alone. The view still puts it first, before any stored lines, if both ever exist.
- A Pending opening balance of 0 (tracking start given without an amount) still appears as a marked first line with amount 0. It records the tracking start, which is defensible and matches the decision that the Pending line is shown as a marked first line.
- A Held lease (one that predates migration 0007) and a lease with neither a ledger nor a tracking record return an empty LedgerView. This is a normal empty state, not a refusal, so no new ErrorKind is needed. An unknown lease id is refused through the existing mapped not-found kind.
- The closing balance equals LeaseLedger::balance(), plus the Pending amount when Pending. Positive means owed and negative means Credit, as the user confirmed ('negative = credit'). The UI shows the signed value formatted as returned and does not derive a label from the sign.
- The view is read-only and its command runs inside store.run without saving. Because SQLite ledger saves are append-only, a read can neither alter nor create a billing_ledger row.
- Lines are shown oldest first, in stored entry order, all in one list. No paging or date filter is needed at the expected size of one lease's ledger.
- confirmed: balance column shows running balance only, plus a closing balance
- confirmed: Pending first line gets a test equating it with the OpeningBalance stored on first post
- confirmed: Held or no-ledger lease returns an empty view; opening balance 0 still shows a marked line
- confirmed: empty view's zero balance uses the installation currency; unknown lease uses existing LeaseNotFound refusal
- confirmed: lines oldest first in stored order, no paging; view stays in lease_account.rs (move if >~800 lines)
- confirmed: the two aged 'manual tauri:dev run owed' questions are resolved by the h16 decision

**Risks**
- Conflict with the h17 deferred plan: the dropped phase specified per-charge outstanding, allocations, total_outstanding and credit in the LedgerView. The user has now confirmed running balance only. Planners who copy the h17 rev0 phase text would build the rejected columns. The user's answer takes precedence. The decision log should record that it supersedes the h17 shape.
- The UI could compute the running balance by summing amounts in LedgerPanel, which would break ADR 0001 / guard g3 (the UI never computes balances). Every running_balance and the closing balance must come from Rust, and a test should mock values that are not a plain sum, to prove the UI only displays them.
- The core could write the Pending line into the ledger or the tracking record by mistake, for example by reusing a write path or calling ledgers.save. That would break the h17 decision 'computed by the core and never stored' and INV-B1/B10. A test must show that the stored ledger and tracking record are unchanged after a read.
- Size overrun again: the dropped phase was over the small-slice limits (12 files, 5 inputs). Without splitting into core view, command, and panel phases, this horizon can hit the same REVIEW blast-radius blocker.
- Guard drift: forgetting one of build.rs, generate_handler!, capabilities, the commands.rs count (29 to 30) or the contract.ts COMMAND_ARG_KEYS mirror fails cargo test or npm test (g1/g2).
- Cross-context reads: the view may need lease existence or status from Leasing. It must use LeaseTermsQuery or the existing Billing-owned ports, not import Leasing internals. Errors stay module-local and are wrapped by AppError (h2 decisions).
- Money arithmetic for the cumulative sum must use checked Money addition (INV-B5). An overflow must surface as a BillingError, not a panic, and the closing balance must agree with balance() on every path.
- Strict CSP (g4): ledger table styles must live in ledger.css. No inline style= and no <style> are allowed, even for marking the pending row.
