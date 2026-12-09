# Horizon 14 — Lease end and rent change (Rentbook)

## 🎯 What are we trying to achieve?

The landlord can end an active lease and change a lease's rent from a chosen month, straight from the Leases page, each in the right-hand side panel. Unlocking the app also stops failing for every lease when one unit has two leases due: the clashing lease is skipped and named in the unlock warning, and the rest start normally.

## 🧠 Why does this change need to happen?

The core library already knows how to end a lease and change rent, but the desktop app has no way to call either: the Leases page only drafts, signs and cancels. Separately, when two signed leases on the same unit both come due, the database refuses the second active lease and the whole start-up activation rolls back, so no lease starts at all.

## At a glance

- Phases: 4 (the Renew action moved to horizon 15 — see `next-horizon-brief.md`)
- Complexity: Medium
- Main risk: the activation skip must still let a renewal start when its own predecessor is the unit's active lease
- Testing focus: INV-named core test for activation, exact refusal kinds and messages for each command, Vitest panel tests for row gating, sent arguments, refusal-in-panel and reload

## Order of work
```
Phase 1 — Make lease activation skip and report blocked leases
        ↓  (independent of activation; first new command)
Phase 2 — Add the End lease desktop command
        ↓  (appends its error kinds after End lease's and raises the count 22 → 23)
Phase 3 — Add the Change rent desktop command
        ↓  (needs both commands in the UI contract)
Phase 4 — Add End lease and Change rent panels
```
```mermaid
graph TD
  activation_skip_and_report["Make lease activation skip and report blocked leases (activation-skip-and-report)"]
  end_lease_command["Add the End lease desktop command (end-lease-command)"]
  change_rent_command["Add the Change rent desktop command (change-rent-command)"]
  end_and_change_rent_panels["Add End lease and Change rent panels (end-and-change-rent-panels)"]
  end_lease_command --> change_rent_command
  end_lease_command --> end_and_change_rent_panels
  change_rent_command --> end_and_change_rent_panels
```

### Phase 1 — Make lease activation skip and report blocked leases

Technical ID: `activation-skip-and-report` · Leasing · cross-cutting · medium

**Goal** — On unlock, a Signed lease whose unit still has another Active lease (not its own renewal predecessor) is skipped and named in the activation warning, while every other due lease still activates.

**Why** — Today activate_due_leases saves leases one by one and the store's one-Active-lease-per-unit index rejects the second Active lease, rolling back the whole batch, so back-to-back leases on one unit block all activations. The core activator must check first, skip, and report, and the desktop session must turn that report into the id-free activationWarning the Unlock flow already shows. The core change alters a return type the session consumes, so activator, session message and rewritten test form one small slice (about 200 lines, 4 files).

**Changes**
- Before activating each due Signed lease, read leases_on_unit(unit) and skip the lease when the unit has an Active lease whose id is not this lease's renewed_from_id; never end the blocking lease
- Return an ActivationOutcome { events, skipped } (skipped = lease ids left Signed) instead of only events, keeping the predecessor-then-renewal save order
- Add an INV-named unit test (inv_l8_...): back-to-back leases on one unit (second skipped), a renewal whose own Active predecessor is on the unit (activates, predecessor ends Renewed), a lease on another unit still activating
- In session.rs make activate_due_leases return Option<String>: the fixed ACTIVATION_WARNING on hard failure, or an id-free message naming each skipped lease by unit label (tx.properties()) and tenant names (tx.tenants()) and telling the landlord to end the old lease with End lease
- Rewrite a_failed_activation_keeps_the_vault_unlocked_and_returns_a_warning: January lease Active, February lease Signed, warning names February's unit and tenants with no ids; keep a separate hard-failure test asserting ACTIVATION_WARNING

**Files / areas**
- `crates/rentbook-core/src/leasing/application/lease_activator.rs`
- `crates/rentbook-core/src/leasing/application/mod.rs`
- `src-tauri/src/session.rs`
- `src-tauri/tests/commands.rs`

**How to verify**
- Activation skips a lease whose unit still has another Active lease — `cargo test -p rentbook-core inv_l8` runs at least one test whose name starts with inv_l8_ and it passes
- ActivationOutcome reports skipped leases and keeps the save order — activate_due_leases returns a struct (ActivationOutcome) with events and skipped lease ids, re-exported from crates/rentbook-core/src/leasing/application/mod.rs
- Unlock warning names skipped leases by unit and tenants, never by id — A hard activation failure still returns the fixed text that begins "Leases due to start could not be marked active"
- The rule lives in core; the session only formats — crates/rentbook-core/src/leasing/application/lease_activator.rs contains no SQL and no user-facing message strings
- The src-tauri activation test proves partial activation — `cargo test -p rentbook-app` passes and the back-to-back test asserts the January lease is Active and the February lease is Signed after unlock

**Done when** — Unlocking a vault with back-to-back leases on one unit activates the first, leaves the second Signed, and returns an id-free activationWarning naming it, proven by the INV-L8 core test and the rewritten src-tauri test. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g8: the skip path never ends or changes the blocking Active lease; only renewal activation ends a lease as Renewed
- g11: the rule lives in rentbook-core with no SQL; the store index is untouched
- g12: INV-L8-named unit test with invented data
- g1: no command, argument or ErrorKind changes, so contract.ts is untouched and npm test still passes
- g2: no new command, count stays 21
- g7: cargo test, clippy -D warnings and fmt --check pass

<details><summary>Reference — full rubric</summary>

**skip-rule-in-core** (min 8) — lease_activator.rs checks the unit's leases before activating each due Signed lease and leaves it Signed when another Active lease (not its own renewed_from predecessor) is on the unit, never ending or changing the blocking lease. 10 = all three cases plus a same-run case are pinned by an INV-L8 test; 8 = the three planned cases pass.

Pass:
- `cargo test -p rentbook-core inv_l8` runs at least one test whose name starts with inv_l8_ and it passes
- That test covers: two Signed leases on one unit both due (the earlier becomes Active, the later stays Signed and is listed as skipped); a renewal whose own Active predecessor is on the unit (renewal Active, predecessor Ended with reason Renewed); a due lease on a different unit still becoming Active in the same run
- After the run the blocking Active lease still has status Active and no end reason (assert on the loaded lease, not only on the returned events)
- The skip check reads leases_on_unit inside the same run, so a lease activated earlier in the run blocks a later one on the same unit
Fails when:
- The check uses a list of leases loaded once before the loop, so a January lease activated in this run does not block the February lease and the store index still fails the batch
- The renewal exception compares against any Ended predecessor instead of the lease's own renewed_from_id, so a renewal is skipped behind its own predecessor
- The test asserts only the returned events and never reloads the blocking lease to prove it is still Active

**outcome-and-save-order** (min 8) — activate_due_leases returns events and the ids of skipped leases, and a renewal still saves its predecessor before itself. 10 = outcome fields asserted for skipped and non-skipped runs; 8 = shape correct and one test checks skipped ids.

Pass:
- activate_due_leases returns a struct (ActivationOutcome) with events and skipped lease ids, re-exported from crates/rentbook-core/src/leasing/application/mod.rs
- A run with nothing blocked returns an empty skipped list and the same events the existing activator tests already expect (those tests still pass, adjusted only for the return type)
- In the renewal branch `leases.save(predecessor)` still runs before `leases.save(lease)`
- A skipped lease produces no LeaseActivated event
Fails when:
- Skipped ids are collected but a LeaseActivated event was already pushed for the skipped lease before the check
- The save order is swapped while refactoring, so the renewal's Active save hits the one-Active-lease index before the predecessor is Ended

**id-free-warning** (min 8) — session.rs turns the outcome into an Option<String>: None when nothing was skipped and nothing failed, the existing fixed ACTIVATION_WARNING on a hard failure, otherwise a message naming each skipped lease by unit label and tenant names that tells the landlord to use End lease. 10 = multiple skipped leases each named, missing-name fallback id-free; 8 = single skip case correct.

Pass:
- A hard activation failure still returns the fixed text that begins "Leases due to start could not be marked active"
- A clean unlock with no skipped leases returns activationWarning null (Opened { activation_warning: None })
- A skipped lease's message contains its unit label and every tenant name and the words End lease
- The message contains no lease, unit or tenant numeric id, including when a unit or tenant lookup comes back empty
Fails when:
- The message is built with format!("{:?}", lease_id) or a fallback like `Unit 3`, leaking an id
- A run with an empty skipped list returns Some("") so the Shell shows an empty warning banner
- Only the first skipped lease is named when two units each have a blocked lease

**layer-placement** (min 8) — The skip rule is domain logic in rentbook-core with no SQL and no text; src-tauri only looks up names and composes text; the store index is unchanged. 10 = no rule duplication anywhere; 8 = rule only in core.

Pass:
- crates/rentbook-core/src/leasing/application/lease_activator.rs contains no SQL and no user-facing message strings
- src-tauri/src/session.rs does not inspect lease statuses or unit occupancy itself; it only reads the outcome's skipped ids and looks up unit labels and tenant names
- `git diff` shows crates/rentbook-store/src/migrations/0002_leasing.sql unchanged (the one_active_lease_per_unit index stays as backstop)
- No change to contract.ts or any ui/ file: Opened.activationWarning stays string | null
Fails when:
- session.rs pre-filters Signed leases whose unit is occupied before calling the activator, duplicating the rule outside core
- The index is dropped from the migration to make the batch stop failing

**rewritten-session-test** (min 7) — tests/commands.rs proves that back-to-back leases activate the first, leave the second Signed and warn about it, and separately that a hard failure still yields the fixed warning. 10 = both tests plus an unlock with no blocked lease returning null; 8 = both tests.

Pass:
- `cargo test -p rentbook-app` passes and the back-to-back test asserts the January lease is Active and the February lease is Signed after unlock
- The same test asserts the warning contains February's unit label and tenant names and does not contain any lease id
- A separate test proves a hard activation failure still yields the fixed ACTIVATION_WARNING text: trigger a real store fault the core pre-check cannot prevent if one exists (e.g. a corrupted or closed store), otherwise unit-test in session.rs the function that maps an Err from the activation run to ACTIVATION_WARNING
- No test still asserts that every lease stays Signed after a blocked activation
Fails when:
- The old test is only renamed and keeps asserting `!warning.is_empty()`, so it would pass with the old all-or-nothing behaviour
- The hard-failure test is deleted because it no longer arises from back-to-back leases, leaving ACTIVATION_WARNING untested

Healer hint: If the batch still rolls back, the skip check is reading a lease list loaded before the loop; call leases_on_unit inside the loop so leases activated earlier in the same transaction block later ones.
</details>

### Phase 2 — Add the End lease desktop command

Technical ID: `end-lease-command` · Leasing · interface · medium

**Goal** — The desktop app can end an Active lease on a chosen actual end date through a new end_lease command that calls the existing core use case.

**Why** — The core end_lease use case exists but the app cannot call it. The command must be registered in every command list the build checks, map its refusals to id-free error kinds, and be mirrored in the UI contract so the End lease panel can call it.

**Changes**
- Add pub fn end_lease_in(session, lease_id, actual_end) using session.with_store and tx.parts().0, parsing actualEnd as YYYY-MM-DD, and a pub async fn end_lease wrapper with plain name: Type params
- Append ErrorKind::ActualEndBeforeTermStart at the end of the enum with an id-free message, map LeasingError::ActualEndBeforeTermStart to it, and add an 'end' arm to transition_refusal
- Add end_lease to build.rs COMMANDS, generate_handler! and capabilities/default.json (allow-end-lease); raise the count assertion in tests/commands.rs from 21 to 22
- Mirror the command, its args and the new error kind in contract.ts (Commands, COMMAND_ARG_KEYS, ERROR_KINDS)
- Add a success test in new tests/lease_lifecycle_commands.rs (Active lease ends; end reason chosen by the core; a future date accepted) and refusal tests in leasing_refusals.rs (end before term start, ending a Draft lease)

**Files / areas**
- `src-tauri/src/commands/leases.rs`
- `src-tauri/src/error.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `ui/src/ipc/contract.ts`
- `src-tauri/tests/lease_lifecycle_commands.rs`
- `src-tauri/tests/leasing_refusals.rs`
- `src-tauri/tests/commands.rs`

**How to verify**
- end_lease calls the core use case with a parsed date and no reason — src-tauri/src/commands/leases.rs has `pub async fn end_lease(session: State<'_, Arc<Session>>, lease_id: u64, actual_end: String)` and a `pub fn end_lease_in(session: &Session, lease_id: u64, actual_end: ...)`
- Ending refusals map to their own id-free kinds and text — ErrorKind::ActualEndBeforeTermStart is the variant directly after InvalidCountry, the current last variant
- Success and refusal tests pin the command's behaviour — src-tauri/tests/lease_lifecycle_commands.rs exists and `cargo test -p rentbook-app --test lease_lifecycle_commands` passes
- The command stays a thin interface adapter — `git diff --stat` shows no change under crates/

**Done when** — An end_lease command registered in all four lists, with success and refusal tests passing in src-tauri and contract.test.ts passing. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g1: contract.ts Commands, COMMAND_ARG_KEYS and ERROR_KINDS updated in the same phase; npm test passes
- g2: end_lease added identically to build.rs, generate_handler! and capabilities; count 21 -> 22
- g10: ActualEndBeforeTermStart appended at the end of ErrorKind with an id-free message, mirrored in ERROR_KINDS
- g11: the command calls the core use case through the unit of work; no SQL in src-tauri
- g8: the command only ends a lease on explicit user request; no end reason is accepted from the caller
- g7: cargo test, clippy -D warnings and fmt --check pass

**Rollback** — Remove end_lease from the four lists and contract.ts and drop the appended ErrorKind; no stored data changes shape.

<details><summary>Reference — full rubric</summary>

**command-wiring** (min 8) — end_lease_in parses actualEnd as YYYY-MM-DD, runs use_cases::end_lease through session.with_store and tx.parts().0, and accepts no end reason. 10 = malformed and impossible dates refused before the store opens; 8 = happy path and Validation refusal work.

Pass:
- src-tauri/src/commands/leases.rs has `pub async fn end_lease(session: State<'_, Arc<Session>>, lease_id: u64, actual_end: String)` and a `pub fn end_lease_in(session: &Session, lease_id: u64, actual_end: ...)`
- actualEnd is parsed by the existing parse_date, so "2026-02-30" returns the Validation refusal with message "enter each date as YYYY-MM-DD"
- Neither function has an end-reason parameter; the reason comes from Lease::end, which picks Terminated before term end and MovedOut on or after it
- contract.ts declares `end_lease: { args: { leaseId: number; actualEnd: string }; result: void }`
Fails when:
- The command takes an optional actual_end and defaults it to today, ending a lease without an explicit date
- The wrapper takes a struct parameter, which the contract test's signature parser cannot read
- The date is compared with the term start in src-tauri instead of letting the core return ActualEndBeforeTermStart

**refusal-mapping** (min 8) — ActualEndBeforeTermStart gets its own ErrorKind appended at the end of the enum, and ending a non-Active lease gets end-specific InvalidTransition text. 10 = every end refusal has specific text and none leaks ids; 8 = both mapped.

Pass:
- ErrorKind::ActualEndBeforeTermStart is the variant directly after InvalidCountry, the current last variant
- leasing_refusal maps LeasingError::ActualEndBeforeTermStart to it; today that error falls to the catch-all Domain refusal "the change breaks one of the rules for these records"
- transition_refusal has an "end" arm (the core requires Active with operation "end"), so ending a Draft lease does not return the generic "the lease is not in a state that allows this"
- No new message contains a lease, unit or tenant id
Fails when:
- The new variant is inserted alphabetically mid-enum, shifting ERROR_KINDS order for every screen
- The "end" arm is added but the ActualEndBeforeTermStart arm is placed after the `_` catch-all so it never matches

**lifecycle-tests** (min 7) — New tests prove ending works and refusals are exact. 10 = both end reasons, a future date, and both refusals asserted with full CommandError equality; 8 = success plus two refusals.

Pass:
- src-tauri/tests/lease_lifecycle_commands.rs exists and `cargo test -p rentbook-app --test lease_lifecycle_commands` passes
- It ends an Active lease before its term end and asserts the reloaded lease is Ended with reason Terminated, and ends another on or after term end and asserts MovedOut
- It ends a lease with an actual end date later than the session's today and the call succeeds
- leasing_refusals.rs asserts end-before-term-start and ending a Draft lease with the existing `refusal(kind, message)` helper (full kind and message equality)
Fails when:
- The success test only checks `end_lease_in(...).is_ok()` and never reloads the lease to check its status and end reason
- Refusal tests use `matches!(err.kind, ...)` so a wrong or id-bearing message still passes

**interface-layer-only** (min 8) — The phase adds wiring only: no SQL, no domain decisions, no change to core or store. 10 = diff touches only the listed src-tauri and contract files; 8 = no logic outside core.

Pass:
- `git diff --stat` shows no change under crates/
- src-tauri/src/commands/leases.rs contains no SQL and no EndReason value
- end_lease is listed in build.rs COMMANDS, generate_handler! and capabilities as allow-end-lease, and the count assertion in tests/commands.rs reads 22
Fails when:
- A convenience method is added to Lease or the repository to fetch-and-end in one call, changing core for an interface phase
- The command builds the LeaseEnded event itself instead of using the use case's events

Healer hint: If contract.test.ts fails, the async wrapper's params are not plain `name: Type` or ERROR_KINDS order differs; append the new kind last in both error.rs and contract.ts.
</details>

### Phase 3 — Add the Change rent desktop command

Technical ID: `change-rent-command` · Leasing · interface · medium

**Goal** — The desktop app can add a new rent amount from a chosen rent period through a change_rent command that refuses retroactive changes using the Billing-owned last-posted-period query.

**Why** — The core change_rent use case needs to know the last rent period already posted to the ledger so that it never rewrites billed months. The app must wire the existing LedgerLastPostedRentPeriod adapter (not a stub returning nothing), parse a YYYY-MM month, and map each rent-schedule refusal to an id-free error kind.

**Changes**
- Add parse_month for YYYY-MM returning a Validation refusal, with unit tests next to iso_dates_round_trip
- Add change_rent_in(session, lease_id, effective_from, amount_minor) calling change_rent(leases, &LedgerLastPostedRentPeriod(ledgers), ...) with let (leases, ledgers) = tx.parts(), plus the async change_rent wrapper with plain name: Type params
- Append ErrorKind::RetroactiveRentChange, RentChangeNotAfterLatest and RentCurrencyMismatch at the end of the enum with id-free messages, map them in leasing_refusal, and add a 'change the rent of' arm to transition_refusal
- Add change_rent to build.rs COMMANDS, generate_handler! and capabilities (allow-change-rent); raise the count assertion to 23; mirror command, args and error kinds in contract.ts
- Add a success test (new amount appears as currentRent from the chosen month) and refusal tests: Ended lease, period not after the latest change, and a retroactive period after seeding a posted ledger period

**Files / areas**
- `src-tauri/src/commands/leases.rs`
- `src-tauri/src/error.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `ui/src/ipc/contract.ts`
- `src-tauri/tests/lease_lifecycle_commands.rs`
- `src-tauri/tests/leasing_refusals.rs`
- `src-tauri/tests/commands.rs`

**How to verify**
- Retroactive check uses the real ledger adapter — change_rent_in contains `let (leases, ledgers) = tx.parts();` and passes `&LedgerLastPostedRentPeriod(ledgers)` to use_cases::change_rent
- Effective month parses strictly as YYYY-MM — Unit tests next to iso_dates_round_trip in src-tauri/src/commands/leases.rs show "2026-03" parses to RentPeriod 2026-03
- Rent-schedule refusals get their own appended kinds — The three variants appear in that order at the end of ErrorKind, after ActualEndBeforeTermStart, and in contract.ts ERROR_KINDS
- A successful change shows up in list_leases — The amount is built as Money in the installation currency the same way draft_lease_in does (Money::new(minor, currency, currency))

**Done when** — A change_rent command registered in all four lists and wired to the real last-posted-period adapter, with success, retroactive-refusal and other refusal tests passing and contract.test.ts passing. Every check under *How to verify* passes its bar.

**Depends on** — Add the End lease desktop command

**Guards**
- g1: contract.ts mirrors the command, args and the three new error kinds; npm test passes
- g2: change_rent added identically to the three Rust lists; count 22 -> 23
- g10: three ErrorKinds appended at the end with id-free messages, mirrored in ERROR_KINDS
- g11: the ledger is read only through the existing core adapter; no SQL in src-tauri
- g7: cargo test, clippy -D warnings and fmt --check pass

**Rollback** — Remove change_rent from the four lists and contract.ts and drop the appended ErrorKinds; no stored data changes shape.

<details><summary>Reference — full rubric</summary>

**real-last-posted-period** (min 8) — change_rent_in passes LedgerLastPostedRentPeriod over the same transaction's ledger repository, and a test proves a change into an already-posted month is refused. 10 = the retroactive test seeds a real posted ledger period through the store; 8 = adapter wired and retroactive refusal asserted.

Pass:
- change_rent_in contains `let (leases, ledgers) = tx.parts();` and passes `&LedgerLastPostedRentPeriod(ledgers)` to use_cases::change_rent
- No struct or closure in src-tauri implements LastPostedRentPeriodQuery
- A test seeds a posted rent period for the lease through the ledger repository (tx.parts().1) inside session.with_store, then calls change_rent_in for that month and gets ErrorKind::RetroactiveRentChange
- The ledger is read only through the core adapter; no SQL in src-tauri
Fails when:
- A `NoPostedRent` stub returning None is passed, so the retroactive refusal can never fire in the app
- The retroactive test only covers the core with a fake query and never exercises the src-tauri wiring

**month-parsing** (min 7) — parse_month accepts only a four-digit year and two-digit month and returns a Validation refusal otherwise. 10 = out-of-range month and trailing text both refused with tests; 8 = valid and common malformed inputs tested.

Pass:
- Unit tests next to iso_dates_round_trip in src-tauri/src/commands/leases.rs show "2026-03" parses to RentPeriod 2026-03
- "2026-3", "2026-13", "2026-03-01", "03/2026" and "" each return ErrorKind::Validation
- An out-of-range month returns Validation, not the Domain refusal that a raw RentPeriodError would map to
Fails when:
- parse_month appends "-01" and calls parse_date, so "2026-03-01" becomes "2026-03-01-01" and the error text talks about dates
- splitn(2,'-') takes "2026-03-01" as month "03-01" and fails confusingly, or "2026-13" reaches RentPeriod::new and comes back as Domain

**refusal-kinds** (min 8) — RetroactiveRentChange, RentChangeNotAfterLatest and RentCurrencyMismatch are appended after ActualEndBeforeTermStart with id-free messages, NonPositiveRent stays a Validation refusal, and an Ended lease gets change-rent-specific transition text. 10 = every path tested with full CommandError equality; 8 = all mapped, three tested.

Pass:
- The three variants appear in that order at the end of ErrorKind, after ActualEndBeforeTermStart, and in contract.ts ERROR_KINDS
- Changing the rent of an Ended lease returns InvalidTransition with a transition_refusal arm for "change the rent of" (the operation name the core uses), not the generic fallback text
- An amount of 0 returns Validation with "rent must be more than zero" (existing mapping)
- leasing_refusals.rs asserts Ended-lease, not-after-latest and retroactive refusals with the refusal(kind, message) helper
Fails when:
- Messages are built from LeasingError's Display, which prints internal RentPeriod formatting and reads like a log line
- RentCurrencyMismatch is left on the Domain catch-all because it 'cannot happen', so ERROR_KINDS and the planned contract disagree

**success-visible-as-current-rent** (min 7) — The success test proves the new amount is the lease's currentRent from the chosen month, using the installation currency. 10 = also proves the month before keeps the old rent; 8 = new amount visible.

Pass:
- The amount is built as Money in the installation currency the same way draft_lease_in does (Money::new(minor, currency, currency))
- A test changes the rent from a month at or before the session's today and asserts list_leases_in returns the new currentRent for that lease
- The count assertion in src-tauri/tests/commands.rs reads 23 and change_rent appears as allow-change-rent in capabilities
Fails when:
- The test picks an effective month after the session's today, so currentRent is unchanged and the test asserts on the core schedule instead of the command output
- The amount is built with a hard-coded currency, so a non-ILS vault gets RentCurrencyMismatch

Healer hint: If the retroactive test cannot reach a posted period, seed it through session.with_store with the core post_due_rent (or the ledger repository) in the same vault rather than stubbing the query.
</details>

### Phase 4 — Add End lease and Change rent panels

Technical ID: `end-and-change-rent-panels` · Leasing · interface · medium

**Goal** — On the Leases page, Active rows (holdovers included) offer End lease and non-Ended rows offer Change rent, each opening the page-owned slide-over panel with its own form, refusal text and refresh on success.

**Why** — The landlord needs to reach the new commands from the lease row. LeasesScreen.tsx is already 448 lines, so the page gets a single panel state that says which form is open, and each form lives in its own sibling file.

**Changes**
- Replace the drafting boolean in LeasesScreen with a discriminated panel state (draft | end | changeRent) carrying the selected lease; refusal keeps the panel open, success closes it and reloads
- Add End lease to Active row actions and Change rent to Draft, Signed and Active row actions
- Add EndLeaseForm.tsx: shows which lease (unit and tenants) is being ended, a can't-be-undone warning, a native date input for the actual end date and Save; no reason picker, no typed confirmation; own refusal text map
- Add ChangeRentForm.tsx: native month input for the effective month and an amount converted with the existing toMinorUnits input parsing; own refusal text map
- Move the lease(overrides) fixture into leaseFixture.ts and add LeaseLifecyclePanels.test.tsx covering status gating, sent args, refusal shown in the panel, and success closing and reloading
- Add any warning styling as classes in styles/screens/leases.css (no inline styles)

**Files / areas**
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/EndLeaseForm.tsx`
- `ui/src/screens/ChangeRentForm.tsx`
- `ui/src/screens/leaseFixture.ts`
- `ui/src/screens/LeasesScreen.test.tsx`
- `ui/src/screens/LeaseLifecyclePanels.test.tsx`
- `ui/src/styles/screens/leases.css`

**How to verify**
- Row actions appear only on the right statuses — LeaseLifecyclePanels.test.tsx renders one lease per status (Draft, Signed, Active, Active with isHoldover true, Ended, Cancelled) and asserts which of the buttons labelled `End lease <id>` and `Change rent for lease <id>` exist
- Forms send only the chosen date, month and amount — A test asserts end_lease is called with exactly { leaseId, actualEnd: "YYYY-MM-DD" } and no other keys
- One panel at a time; refusal stays in the panel, success reloads — For each new form a test makes the command reject and asserts the refusal is inside the dialog named for that panel, it is the only role=alert on the page, and list_leases was not called again
- Each form has its own refusal wording — An InvalidTransition from end_lease shows end-specific text, not the page map's "Only a draft lease can be signed, and only a signed lease that has not started yet can be cancelled."
- Forms live in sibling files and obey the CSP — ui/src/screens/EndLeaseForm.tsx and ChangeRentForm.tsx each export their form; LeasesScreen.tsx imports them and defines neither

**Done when** — The Leases page offers End lease and Change rent from the right rows in the slide-over panel, proven by Vitest screen tests with invoke mocked. Every check under *How to verify* passes its bar.

**Depends on** — Add the End lease desktop command, Add the Change rent desktop command

**Guards**
- g3: the UI sends the chosen date, month and amount only; no end reason, rent or balance is computed
- g4: native date/month inputs, CSS classes in leases.css, no inline styles and no new UI dependency
- g5: npm run typecheck, npm test and npm run build pass; no WebDriver
- g6: forms use the app's existing inputs so record_activity and Locked handling keep working
- g14: the prototype branch is only read with git show, never merged

<details><summary>Reference — full rubric</summary>

**row-action-gating** (min 8) — End lease shows on Active rows including holdovers; Change rent shows on Draft, Signed and Active rows; neither shows on Ended or Cancelled. 10 = every status and the holdover case tested; 8 = Active, holdover and Ended tested.

Pass:
- LeaseLifecyclePanels.test.tsx renders one lease per status (Draft, Signed, Active, Active with isHoldover true, Ended, Cancelled) and asserts which of the buttons labelled `End lease <id>` and `Change rent for lease <id>` exist
- Gating reads lease.displayStatus, not the shown pill label, which is "Holdover" when isHoldover is true
- The existing Sign and Cancel buttons and LeasesScreen.test.tsx tests still pass
Fails when:
- End lease is gated on the computed pill status, so a holdover row (pill "Holdover") has no End lease button — the exact lease the landlord most needs to end
- Change rent is shown on Cancelled rows because the check is `displayStatus !== "Ended"`

**sent-arguments** (min 8) — EndLeaseForm sends { leaseId, actualEnd } from a native date input; ChangeRentForm sends { leaseId, effectiveFrom, amount } from a native month input and toMinorUnits; the UI computes no reason, rent or date. 10 = invalid amount blocked before calling and asserted; 8 = args asserted for both.

Pass:
- A test asserts end_lease is called with exactly { leaseId, actualEnd: "YYYY-MM-DD" } and no other keys
- A test asserts change_rent is called with { leaseId, effectiveFrom: "YYYY-MM", amount } where typing "4500.50" sends 450050
- EndLeaseForm uses <input type="date"> and ChangeRentForm uses <input type="month">; there is no reason picker and no typed confirmation
- An amount that toMinorUnits rejects (e.g. "abc") does not call change_rent
- A test opens End lease on an Active lease and asserts the dialog shows that lease's unit label, its tenant names and a can't-be-undone warning before Save is pressed
Fails when:
- The form shows a Terminated / Moved out choice or sends an endReason key
- The amount is sent as Number(text) * 100, giving 450049.99999 for "4500.50"
- The End lease panel pre-fills the term end date by date arithmetic in the UI
- The End lease panel is a bare date field and Save button, so the landlord cannot see which lease they are about to end

**panel-lifecycle** (min 8) — LeasesScreen holds one discriminated panel state; a refusal shows inside the open slide-over and keeps it open; success closes it and reloads; opening another panel starts clean. 10 = stale-refusal and draft-panel regression both tested; 8 = refusal and success tested per form.

Pass:
- For each new form a test makes the command reject and asserts the refusal is inside the dialog named for that panel, it is the only role=alert on the page, and list_leases was not called again
- For each new form a test makes the command resolve and asserts the dialog is gone and list_leases was called a second time
- After a refusal in one panel, closing and opening a different panel shows no leftover refusal
- openRequest still opens the Draft lease panel (existing LeasesScreen tests pass)
Fails when:
- draftRefusal is reused for all panels, so an End lease refusal reappears when Change rent opens
- A refusal is set on the page-level error state, closing the panel and losing the typed date

**panel-refusal-text** (min 7) — EndLeaseForm and ChangeRentForm map their error kinds to their own text instead of falling back to the page's draft/sign/cancel map. 10 = every new kind has form text and is tested; 8 = the two main refusals per form tested.

Pass:
- An InvalidTransition from end_lease shows end-specific text, not the page map's "Only a draft lease can be signed, and only a signed lease that has not started yet can be cancelled."
- EndLeaseForm maps ActualEndBeforeTermStart; ChangeRentForm maps RetroactiveRentChange and RentChangeNotAfterLatest, each asserted in a test
- Unmapped kinds fall back to the command's message, which is id-free
Fails when:
- Both forms reuse LeasesScreen's REFUSALS so ending a lease shows the sign/cancel InvalidTransition sentence

**interface-structure-and-csp** (min 7) — The interface layer stays split and strict-CSP-safe: forms in their own files, fixture shared, styles as classes. 10 = LeasesScreen shrinks or holds size; 8 = forms external and no inline styles.

Pass:
- ui/src/screens/EndLeaseForm.tsx and ChangeRentForm.tsx each export their form; LeasesScreen.tsx imports them and defines neither
- ui/src/screens/leaseFixture.ts exports the lease(overrides) fixture and both LeasesScreen.test.tsx and LeaseLifecyclePanels.test.tsx import it
- `grep -n 'style=' ui/src/screens/EndLeaseForm.tsx ui/src/screens/ChangeRentForm.tsx ui/src/screens/LeasesScreen.tsx` finds nothing; any warning style is a class in ui/src/styles/screens/leases.css
- No new dependency in ui/package.json
Fails when:
- The can't-be-undone warning is coloured with style={{color: ...}}, which the strict CSP blocks in the packaged app while Vitest passes
- The fixture is copied into the new test file instead of moved, so the two drift

Healer hint: If holdover rows lack End lease, gate on lease.displayStatus === "Active" rather than the pill label that becomes "Holdover".
</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: core end_lease / change_rent / draft_renewal use cases | present. use_cases.rs:69 end_lease(leases, lease_id, actual_end: Date); :96 change_rent(leases, last_posted: &dyn LastPostedRentPeriodQuery, lease_id, effective_from: RentPeriod, amount: Money) (no posted period -> first schedule period, :111); :34 draft_renewal(leases, prior_id, new: NewLease). Re-exported leasing/application/mod.rs:12-15. | crates/rentbook-core/src/leasing/application/use_cases.rs | Commands only wire these; end_lease needs tx.parts().0; change_rent needs leases + LastPostedRentPeriodQuery; draft_renewal needs widening for UnitLookup + TenantRepository. |
| needs: draft_renewal unit/tenant existence checks | missing. draft_renewal (use_cases.rs:32-42) only loads the prior lease; its doc comment says to add draft_lease's checks when a caller exists. Lease::draft_renewal (lease.rs:59) does not check the prior is Active or on the same unit. | crates/rentbook-core/src/leasing/application/use_cases.rs | Add units: &dyn UnitLookup and tenants: &dyn TenantRepository params mirroring draft_lease :14-30, update tests, wire via tx.lease_drafting() + RepositoryUnitLookup like commands/leases.rs:135-137. Same-unit / prior-Active rules are an open decision. |
| needs: LastPostedRentPeriodQuery adapter over rentbook-store | present. billing/application/last_posted_rent_period.rs:7-20 defines the trait and LedgerLastPostedRentPeriod(&dyn LeaseLedgerRepository); UnitOfWorkTransaction::parts() returns (leases, ledgers); SqliteTransaction implements both (store unit_of_work.rs:74-77, :128-140). No app command posts rent, so it returns None today. | crates/rentbook-core/src/billing/application/last_posted_rent_period.rs | change_rent command: let (leases, ledgers) = tx.parts(); change_rent(leases, &LedgerLastPostedRentPeriod(ledgers), ...). No stub, no new adapter. Test seeds a posted ledger period to exercise the retroactive refusal. |
| needs: activate_due_leases skip-and-report | missing. lease_activator.rs:10-43 sorts Signed leases by start, activates each (:24), ends an Active renewed_from predecessor as Renewed and saves predecessor then renewal (:36, :40). Never checks leases_on_unit. Returns Result<Vec<LeasingEvent>, AppError>; any error aborts the run. | crates/rentbook-core/src/leasing/application/lease_activator.rs | Before activating, check leases_on_unit(unit) for an Active lease whose id is not this lease's renewed_from_id; skip it. Keep predecessor-then-renewal save order. Return an outcome with events plus skipped leases. INV-named test for back-to-back leases. |
| needs: where the batch fails today | present as only guard: 0002_leasing.sql:15 unique index one_active_lease_per_unit; store save writes immediately in a savepoint, so the second Active save raises a storage error and the whole run rolls back. | crates/rentbook-store/src/migrations/0002_leasing.sql | Core pre-check runs before any save; index stays as backstop. In-transaction reads see leases activated earlier in the same run. |
| needs: activationWarning carrying skipped leases | partial. session.rs:269-273 sets activation_warning = activate_due_leases(vault).err(); :276-290 discards events and maps any failure to the fixed ACTIVATION_WARNING const (:49-50). Opened {activation_warning: Option<String>} shown via App.tsx:55,120,155. | src-tauri/src/session.rs | session.activate_due_leases returns Option<String>: fixed warning on hard failure, or an id-free message naming skipped leases (unit label from tx.properties(), tenant names from tx.tenants()). UI contract unchanged. |
| conflict: existing activation-failure test assumes the whole batch fails | commands.rs:524-550 a_failed_activation_keeps_the_vault_unlocked_and_returns_a_warning signs Jan and Feb leases on one unit and asserts every lease stays Signed (:547-549). | src-tauri/tests/commands.rs | Rewrite: Jan Active, Feb Signed, warning names Feb's unit/tenants without ids. Keep a separate hard-storage-failure test for ACTIVATION_WARNING. |
| needs: list_leases DTO fields | partial. LeaseRowDto (commands/leases.rs:29-43; contract.ts:111-123) has id, unitId, tenantIds, start, end, currentRent, currency, dueDay, deposit, displayStatus, isHoldover. No renewedFromId, renewal start, or pending-renewal flag. | src-tauri/src/commands/leases.rs | Status gating works with current fields. Add a Rust-computed renewalStart (term end + 1 day) so the UI does no date arithmetic (g3); consider renewedFromId / hasPendingRenewal to hide Renew. Update contract.ts and LeasesScreen.test.tsx fixture (:31-45). |
| needs: month parsing in src-tauri | missing. commands/leases.rs:206-225 has only YYYY-MM-DD parsing. RentPeriod::new(year, month) at shared/rent_period.rs:24. | src-tauri/src/commands/leases.rs | Add parse_month for YYYY-MM returning a Validation refusal, with unit tests next to iso_dates_round_trip (:231). change_rent takes effectiveFrom string and amount minor units like draft_lease_in :115-118. |
| needs: ErrorKinds for end / change-rent refusals | missing. ErrorKind (error.rs:8-44) lacks RetroactiveRentChange, RentChangeNotAfterLatest, ActualEndBeforeTermStart, RentCurrencyMismatch; leasing_refusal (:161-199) sends them to Domain (:197). transition_refusal (:201-207) words only sign/cancel. NonPositiveRent maps to Validation (:171). | src-tauri/src/error.rs | Append new kinds at the END with id-free messages; add transition_refusal arms for 'end' and 'change the rent of'; mirror order in contract.ts ERROR_KINDS (g1/g10); refusal tests in leasing_refusals.rs via refusal(kind, message) helper (:29-34). |
| guard g2: command lists in step (21 -> 24) | build.rs:1-23, lib.rs:34-56 generate_handler!, capabilities/default.json each list 21; commands.rs:625-671 asserts declared.len() == 21 (:671). | src-tauri/tests/commands.rs | Add end_lease, change_rent, draft_renewal to all three lists (allow-end-lease, allow-change-rent, allow-draft-renewal) in the same phase; count becomes 24. |
| guard g1: contract.test parses Rust command signatures | contract.test.ts:24-50 reads names from generate_handler! and arg names from pub (async )?fn signatures in commands/*.rs, dropping State< params; compares ERROR_KINDS with ErrorKind order (:52-57). | ui/src/ipc/contract.test.ts | Declare commands as pub async fn with plain name: Type params (no tuples/commas in types); mirror in Commands and COMMAND_ARG_KEYS in contract.ts:166-218. |
| guard g3: UI must not compute renewal start, end reason or rent | LeasesScreen.tsx toMinorUnits (:46-53) is allowed input parsing; no date arithmetic exists in ui/src today. | ui/src/screens/LeasesScreen.tsx | Rust supplies renewal start in LeaseRowDto; End panel shows no Terminated/MovedOut choice (Lease::end decides, lease.rs:218-228). |
| needs: slide-over panel pattern | present. SlideOver.tsx:3-55 {title, onClose, refusal?, children}. LeasesScreen owns drafting/draftRefusal/busy (:84-86); draft() (:115-128) keeps panel open on refusal, closes + reload() on success; DraftForm :342-448; row actions LeaseRow :235-294; REFUSALS map :29-39 with sign/cancel-specific InvalidTransition text. File is 448 lines. | ui/src/screens/LeasesScreen.tsx | Replace drafting boolean with a discriminated panel state (draft \| end \| changeRent \| renew); add EndLeaseForm, ChangeRentForm, RenewForm (reusing DraftForm fields with initial values) in sibling files; per-panel refusal maps. |
| needs: UI test patterns | present. LeasesScreen.test.tsx: vitest + testing-library, lease(overrides) fixture (:31-45), invented data, fake Call per CommandName, panel refusal/success tests (:435, :447). | ui/src/screens/LeasesScreen.test.tsx | Per action: status gating (extend :246), sent args, refusal in panel, success closes + reloads, Renew prefill. |
| needs: src-tauri command/test patterns | present. async #[tauri::command] wrapper spawn_blocking's pub fn *_in(session, ...) (commands/leases.rs:69-160) using session.with_store + on_leases (:162-167). Tests call *_in directly (leasing_refusals.rs unlocked() :18-27; commands.rs helpers :107, :159, :169). | src-tauri/tests/leasing_refusals.rs | Add end_lease_in, change_rent_in, draft_renewal_in; success tests in commands.rs, refusals in leasing_refusals.rs. |
| needs: Lease::end semantics | present. lease.rs:220-228 requires Active, Terminated if actual_end < term end else MovedOut; finish() (:244-251) refuses actual_end before term start. No check against today: future end dates accepted. | crates/rentbook-core/src/leasing/domain/lease.rs | End panel needs an id-free refusal for end before start. Whether future end dates are intended is an open decision. |
| needs: Lease::change_rent semantics | present. lease.rs:305-316 refuses Ended (InvalidTransition 'change the rent of'); RentSchedule::change_rent returns RetroactiveRentChange, RentChangeNotAfterLatest, RentCurrencyMismatch, NonPositiveRent (errors.rs:11-24). | crates/rentbook-core/src/leasing/domain/lease.rs | Change rent valid on Draft, Signed, Active; each error needs a mapped ErrorKind. |
| guard g12: INV-named test for activation rule | Existing activator tests (lease_activator.rs:166-317) use descriptive names; no INV test for the skip rule. | crates/rentbook-core/src/leasing/application/lease_activator.rs | Add an INV-named test covering back-to-back leases, the renewal-with-own-predecessor exception, and other units still activating; reuse helpers :82-145. |
| guard g8: ADR 0002 | lease_activator.rs:7-9 documents that only renewal activation ends a lease; skip-and-report does not end the blocking lease. | docs/adr/0002-leases-never-end-automatically.md | Skip path never calls end/end_for_renewal on the blocking lease; the warning tells the landlord to end the old lease with End lease. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals the generate_handler! list, ERROR_KINDS equals ErrorKind order, currencies and countries match Rust. | on npm test | ui/src/ipc/contract.test.ts | 1, 2, 3 |
| g2 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (21 today). | on cargo test --workspace | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | 1, 2, 3 |
| g3 | UI never computes balances, totals or keys; no Tauri plugins; capabilities minimal. | always | docs/adr/0001-tauri-rust-core.md; decisions.md | 4 |
| g4 | Strict CSP: no <style> tags or inline style= strings, no remote fonts/icons/URLs. | always | src-tauri/tauri.conf.json | 4 |
| g5 | npm run typecheck, npm test and npm run build pass; no WebDriver; one manual tauri:dev run. | always | ui/package.json; decisions.md (h9) | 4 |
| g6 | Auto-lock after 15 min; real input calls record_activity; a Locked error returns to Unlock. | always | spec §9, §12; ui/src/activity.ts; ui/src/App.tsx | 4 |
| g7 | cargo build, test, clippy -D warnings and fmt --check pass. | always | vision.md; earlier roadmaps | 1, 2, 3 |
| g8 | Leases never end automatically; ending is an explicit user action. | always | docs/adr/0002-leases-never-end-automatically.md | 1, 2 |
| g9 | External dependencies pinned to exact versions. | always | Cargo.toml files; ui/package.json | — |
| g10 | New refusal ErrorKinds added per screen when first used, id-free messages; ERROR_KINDS must follow. | always | decisions.md (h10) | 2, 3 |
| g11 | #![forbid(unsafe_code)]; rentbook-core deps only thiserror and time; only rentbook-store touches SQL. | always | crates/*/src/lib.rs; decisions.md h1/h6 | 1, 2, 3 |
| g12 | Every new invariant gets a unit test named with its INV id; invented fixture data only. | always | decisions.md h1 | 1 |
| g13 | No push unless the user asks; commits titled 'Horizon NN — <title> (Rentbook, ...)'. | always | decisions.md h2 | — |
| g14 | Prototype branch read with git show only; never merged. | always | decisions.md h11-h12 | 4 |

## Out of scope

- Renew action (core same-unit/Active rule, draft_renewal command with renewalStart/hasPendingRenewal, Renew panel) — moved to horizon 15 by the size cut, user-confirmed at preview.
- Edit-lease form — deferred; rent changes only via change_rent.
- Typed confirmation for End lease — user declined it.
- Automatic ending or a bulk 'end holdovers' action — ADR 0002.
- Ending a lease as Renewed from the UI — only renewal activation may (h2).
- Ledger, payments, balances, arrears or posted-period views — later billing slice.
- Delete actions, including a discard command for Draft renewals — deferred at h10.
- Opening these panels from Overview attention items — deferred.
- Unsaved-changes confirmation and full focus trap — deferred at h13.
- Backup/export-import screen, pre-unlock restyles, shared FilterChips — unrelated.
- A separate screen or notification centre for skipped activations — activationWarning carries it.
- renewal-drafting-rules (Add renewal drafting rules to the leasing core): held for the next Planning Horizon to keep this one small and reviewable — the Planning Brief and project memory carry the context forward
- draft-renewal-command (Add the Renew command and renewal row fields): held for the next Planning Horizon to keep this one small and reviewable — the Planning Brief and project memory carry the context forward
- renew-panel (Add the Renew panel to the Leases page): held for the next Planning Horizon to keep this one small and reviewable — the Planning Brief and project memory carry the context forward

## Deferred phase drafts (for horizon 15)

- **Add renewal drafting rules to the leasing core** (`renewal-drafting-rules`) — A renewal can be drafted only from an Active lease, only on that lease's unit, and only for a unit and tenants that are on record. Changes: Change Lease::draft_renewal to take the prior lease and refuse a prior that is not Active with InvalidTransition { operation: "renew" }; Add LeasingError::RenewalOnDifferentUnit, returned when the new lease's unit differs from the prior lease's unit; Widen the draft_renewal use case with units: &dyn UnitLookup and tenants: &dyn TenantRepository and run the same UnknownUnit / UnknownTenant checks as draft_lease before inserting; drop the 'no app command drafts renewals yet' doc comment; Add an INV-named unit test (inv_l7_...): renewal from an Active lease on the same unit succeeds; from Draft, Signed or Ended is refused; on a different unit is refused (invented data); Update existing draft_renewal and lease_activator test helpers to the new signatures
- **Add the Renew command and renewal row fields** (`draft-renewal-command`) — The desktop app can draft a renewal of an Active lease, and each lease row tells the UI the prefilled renewal start date and whether a pending renewal already exists. Changes: Add draft_renewal_in using tx.lease_drafting() and RepositoryUnitLookup, plus the async draft_renewal wrapper; Append ErrorKind::RenewalOnDifferentUnit with an id-free message and a 'renew' arm in transition_refusal; Add Rust-computed renewalStart and hasPendingRenewal to LeaseRowDto; Register draft_renewal in all four lists (count 24) and mirror DTO fields in contract.ts and the test fixture; Add success and refusal tests
- **Add the Renew panel to the Leases page** (`renew-panel`) — Active rows without a pending renewal offer Renew, which opens the slide-over panel prefilled from the current lease and saves a Draft renewal later signed with the existing Sign action. Changes: Add a renew panel variant and a Renew action on Active rows where hasPendingRenewal is false; Add RenewForm.tsx prefilled from the row; calls draft_renewal; Add a renewal refusal text map; Add screen tests

## Success criteria

- (1) src-tauri exposes end_lease and change_rent commands calling the existing rentbook-core use cases; change_rent is wired to the Billing-owned LedgerLastPostedRentPeriod adapter; both are listed identically in build.rs COMMANDS, generate_handler! and capabilities/default.json (21 -> 23) with success and refusal tests; new refusal ErrorKinds are appended with id-free messages and mirrored in ERROR_KINDS. (2) ui/src/ipc/contract.ts mirrors the new commands, args and error kinds; contract.test.ts passes. (3) On LeasesScreen, Active rows (holdover included) offer End lease and Draft/Signed/Active rows offer Change rent, each opening the page-owned SlideOver; End shows the lease being ended, a can't-be-undone warning and a date, saving without typed confirmation; Change rent takes a month and amount; refusals show in the panel and success reloads the list; the UI computes no rent, balance or end reason. (4) activate_due_leases skips a Signed lease whose unit still has an Active lease that is not its own renewal predecessor, keeps activating the others, and the session's activationWarning names skipped leases without ids; an INV-named core test covers back-to-back leases. (5) cargo test --workspace, clippy -D warnings, fmt --check and ui typecheck/test/build pass; one manual tauri:dev run is owed by the user.
- Make lease activation skip and report blocked leases: Unlocking a vault with back-to-back leases on one unit activates the first, leaves the second Signed, and returns an id-free activationWarning naming it, proven by the INV-L8 core test and the rewritten src-tauri test.
- Add the End lease desktop command: An end_lease command registered in all four lists, with success and refusal tests passing in src-tauri and contract.test.ts passing.
- Add the Change rent desktop command: A change_rent command registered in all four lists and wired to the real last-posted-period adapter, with success, retroactive-refusal and other refusal tests passing and contract.test.ts passing.
- Add End lease and Change rent panels: The Leases page offers End lease and Change rent from the right rows in the slide-over panel, proven by Vitest screen tests with invoke mocked.

## Alignment preview

Concerns raised: (1) Renew moved out although asked for — user accepted the split; (2) the two command phases edit the same files — kept separate for reviewability; (3) mostly wiring once Renew is deferred — accepted. User chose "build it this way" on the first preview; 0 redirects.

## Quality gate

Full path, one critic pass. Blockers: 0 raised. Major fixed directly (no healer call): testable-rubrics — added a check that the End panel shows the lease (unit, tenants) and a can't-be-undone warning; named how to trigger the hard-failure activation test. Minors fixed: explicit input on Change rent command for its dependency on End lease; ledger-repository seeding route for the retroactive test; de-duplicated the out-of-scope list. Accepted debt (1 minor): phase 4 ships two forms — split it if it grows past ~250 changed lines. No verification call. Verdict: passed.

## Cost

Agent calls: 9 of a 9–11 budget (memory brief, analyse, discovery, decompose, preview concerns, next-horizon brief, rubrics, critic + 0 heal). No stage overran.

## Full analysis

Domain shape: **business** — The work exposes lease lifecycle rules a landlord recognises — ending, changing rent, renewing, activating — and the Tauri/React wiring only carries them.

| Term | Meaning |
|---|---|
| End lease | The landlord explicitly ends an Active lease on a chosen actual end date; permanent; reason Terminated before term end, MovedOut on/after. |
| Holdover | An Active lease past its term end that nobody has ended yet. |
| Change rent | Adds a new amount to the rent schedule from a chosen rent period; not on Ended leases or before the first unposted period. |
| Rent period | One calendar month of rent; the last posted period (via Billing) sets the earliest one that may change. |
| Renewal | A new Draft lease drafted from an existing one (renewed_from_id); on activation it ends its Active predecessor as Renewed the day before it starts. |
| Activation | activate_due_leases on every unlock turns started Signed leases Active; now skips and reports a lease whose unit still has another Active lease. |
| Slide-over panel | The right-hand panel owned by the Leases page where the new forms open. |
| Activation warning | The optional id-free message returned on unlock naming leases activation skipped or failed. |

**Assumptions**
- confirmed: End lease, Change rent and Renew each open the right-hand slide-over panel from the lease row.
- confirmed: End lease needs no typed confirmation; date + Save with a can't-be-undone warning.
- confirmed: the activation skip-and-report fix is built in this horizon.
- The core end_lease, change_rent and draft_renewal use cases are already tested and stay as they are; the only domain change is the activation fix.
- Lease::end picks the end reason itself (Terminated before term end, MovedOut on/after); the panel has no reason picker and never computes it.
- A renewal is a normal Draft lease linked by renewed_from_id, signed with sign_lease, activated only by activate_due_leases on unlock; the Renew panel never ends the current lease.
- draft_renewal gets the same unit and tenant existence checks as draft_lease, in the command/application layer.
- LastPostedRentPeriodQuery gets a real store-backed adapter in the app; with no billing posting yet it normally returns None.
- The activation fix checks leases_on_unit before saving inside activate_due_leases; the store's one_active_lease_per_unit index stays as a backstop.
- The skipped-lease report travels through the existing activationWarning string, id-free.
- LeasesScreen owns the three new panels and follows the draft lease panel pattern.
- confirmed: a renewal may be drafted only from an Active lease and only on the same unit — a domain rule in Lease::draft_renewal with an INV-named test.
- confirmed: End lease accepts future end dates (core behaviour unchanged).
- confirmed: Renew is hidden once a Draft or Signed renewal of the lease exists; list_leases supplies a Rust-computed hasPendingRenewal flag.
- confirmed: horizon 14 = activation fix + End lease + Change rent (4 phases); Renew is horizon 15 (3 phases).
- confirmed: the End panel has no reason picker; the core picks Terminated or MovedOut.
- confirmed: Change rent is offered on Draft, Signed and Active leases.
- confirmed: the unlock warning names skipped leases by unit label and tenant names, no ids.
- confirmed: new refusal ErrorKinds are appended at the end with plain id-free messages.

**Risks**
- The skip rule must still let a renewal activate when its own Active predecessor is the unit's Active lease; wrong ordering breaks renewal.
- A change_rent stub returning None would silently disable the no-retroactive-change rule once billing posts exist; it needs a real store-backed adapter.
- Ending a lease is permanent with no typed confirmation; the warning must be clear and show which lease is being ended.
- The UI could slip into computing end reasons, next rent period or renewal start (g3); defaults must be plain editable prefills or come from Rust.
- Strict CSP (g4): native date/month inputs only, no inline styles, no new UI dependency.
- Three commands touch four lists in step (build.rs, generate_handler!, capabilities, contract.ts); g1/g2 fail on any mismatch.
- New ErrorKinds must follow ErrorKind order and ERROR_KINDS, or refusals fall into the redacted Domain catch-all.
- A renewal overlapping another Signed lease is refused at sign time by LeaseOverlapPolicy; the prefilled start must not invite confusing overlaps.
- vision.md has drifted; this horizon follows its longer-term app goal and the h12 horizon-order decision.
