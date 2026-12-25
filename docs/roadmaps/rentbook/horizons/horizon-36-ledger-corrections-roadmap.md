# Horizon 36 — Ledger corrections (Rentbook)

## 🎯 What are we trying to achieve?

On a lease's page the landlord can fix a mistake in the ledger (the money record of one lease) in two ways. They can undo a payment, rent charge or adjustment line, or add an adjustment with a date and a note that makes the tenant owe more or less. Nothing is ever edited or deleted: an undone line stays listed and marked, and an opposite line dated today cancels it. Anything refused stores nothing and says why.

## 🧠 Why does this change need to happen?

Today a payment or rent charge recorded by mistake cannot be corrected in the app. The core library already knows how to cancel an entry and how to store an adjustment, but no command or screen reaches those rules, and a ledger line does not tell the screen its id, whether it was cancelled or why an adjustment was made.

## At a glance

- Phases: 3
- Complexity: Medium (no database migration; two new commands)
- Main risk: a new check placed inside the ledger methods that also run on load could stop an existing vault from opening
- Target: every refused action stores nothing, and existing ledgers load unchanged
- Testing focus: refusals, old ledgers still loading, the effect of an undo on overdue rent and credit, one send per click

## Order of work
```
Phase 1 — Add ledger adjustment and undo rules
        ↓  (the commands call these rules)
Phase 2 — Add commands for ledger adjustments and undo
        ↓  (the screens call these commands)
Phase 3 — Add adjustment form and ledger Undo buttons
```

```mermaid
graph TD
  ledger_correction_rules["Add ledger adjustment and undo rules (ledger-correction-rules)"]
  ledger_correction_commands["Add commands for ledger adjustments and undo (ledger-correction-commands)"]
  ledger_correction_screens["Add adjustment form and ledger Undo buttons (ledger-correction-screens)"]
  ledger_correction_rules --> ledger_correction_commands
  ledger_correction_commands --> ledger_correction_screens
```

### Phase 1 — Add ledger adjustment and undo rules

Technical ID: `ledger-correction-rules` · Billing · application · medium

**Goal** — rentbook-core can record an Adjustment on a lease and undo a Payment, RentCharge or Adjustment entry, and its ledger view says for each line its entry id, whether it is undone, whether it can be undone and the adjustment's note. Result: A tested rentbook-core Billing layer that records an Adjustment, undoes an allowed ledger entry, and stores nothing when it refuses either.

**Why** — The ledger (the append-only money record of one lease) can already store an Adjustment, a dated and noted correction of what a lease owes, and a Reversal, an opposite entry that cancels an earlier one. Nothing yet decides when the landlord may add either, so this phase puts those rules in the core library, where they can be tested without the app. The commands and screens that use them come in the next two phases.

**Changes**
- Enforce INV-B21: the landlord can undo only a Payment, RentCharge or Adjustment entry; every other kind of entry is refused.
- Enforce INV-B22: an Adjustment is never recorded on a Held lease (not billed until its tracking start is set) or on a lease that is not billed yet.
- Enforce INV-B23: an Adjustment is never dated after today, where today comes from the injected Clock.
- Write the INV-B21 kind rule once, on EntryKind in ledger_entry.rs, and use it both for the refusal and for the flag that decides whether a line shows Undo.
- Add BillingError variants AdjustmentInFuture and NonPositiveAdjustment, checked only in the adjustment use case, and EntryCannotBeUndone, checked only in the undo use case. Until the next phase, src-tauri/src/error.rs maps them through its existing wildcard.
- Leave LeaseLedger::add_adjustment and LeaseLedger::reverse unchanged, because they also run when a stored ledger is loaded. Only make LeaseLedger::is_reversed public so the view can read it.
- Add the use case add_lease_adjustment in ledger_adjustment.rs, taking the lease, a positive amount, an owes-more or owes-less choice, a date, a note and today. It refuses an unknown lease with LeaseNotFound, then a future date, then an amount of zero or less, and it applies the sign itself.
- Reuse open_ledger from lease_account.rs for the payment-style lease gate and for writing a Pending opening balance (one entered but not yet stored) first. Make it visible to the sibling module, and change its Payment parameter to a Currency in it and its two callers, with no behaviour change.
- Save the ledger and the tracking record in one unit of work when an adjustment is added, as record_lease_payment does, so a refusal stores nothing.
- Add the use case reverse_lease_entry in ledger_undo.rs. It refuses an unknown lease with LeaseNotFound, a lease with no stored ledger or a missing entry with UnknownEntry, and any other kind with EntryCannotBeUndone. It then calls LeaseLedger::reverse dated today with no note, and saves.
- Add entry id (empty for a Pending opening balance), reversed, can-undo and note to LedgerLine, and update its struct literals in lease_account.rs. Can-undo is true only for an allowed kind that is not already undone, and note is filled for Adjustment lines only so write-off reasons stay hidden.
- Declare the two new modules and export both use cases from billing/application/mod.rs.
- Add an inv_b21_ test covering every entry kind, and tests that a second undo is refused, an undone payment reopens overdue rent in Arrears, an undone charge can leave Credit, an undone month is not billed again, a charge due later this month can be undone today, and an Ended lease's line can be undone.
- Add inv_b22_ and inv_b23_ tests, and tests that a Pending opening balance is written first, a date before the opening balance is refused, a positive Adjustment dated after its month's due day is overdue at once, and a refusal stores nothing.
- Test that a stored ledger holding a reversed WriteOff or OpeningBalance still loads.
- Test that undoing a rent charge a WriteOff had paid frees the written-off money, which pays another open Charge or stays as Credit. This is allowed by the user's decision of 2026-12-25; the test pins it.

**Files / areas**
- crates/rentbook-core/src/billing/domain/ledger_entry.rs
- crates/rentbook-core/src/billing/domain/lease_ledger.rs
- crates/rentbook-core/src/billing/domain/errors.rs
- crates/rentbook-core/src/billing/application/ledger_adjustment.rs (new)
- crates/rentbook-core/src/billing/application/ledger_undo.rs (new)
- crates/rentbook-core/src/billing/application/lease_account.rs
- crates/rentbook-core/src/billing/application/mod.rs

**How to verify**
- Existing stored ledgers still load: The diff of crates/rentbook-core/src/billing/domain/lease_ledger.rs changes no line inside the bodies of add_adjustment, reverse, replay or restore; the only production change is that is_reversed becomes pub.
- An adjustment is refused or saved as a whole: Tests assert the exact error for each case: unknown lease gives LeaseNotFound, a date after today gives AdjustmentInFuture, an amount of zero and a negative amount give NonPositiveAdjustment, a Held lease gives LeaseNeedsTrackingStart, and a lease that is not billed yet gives LeaseNotBilledYet.
- Each ledger line tells the truth about undo: One method on EntryKind in ledger_entry.rs names Payment, RentCharge and Adjustment as undoable; it matches every kind with no wildcard arm, and both lease_ledger_view and reverse_lease_entry call it.
- Undo has the agreed effect on debt and credit: A test compares the entries before and after an undo: the earlier entries are identical and exactly one Reversal is added, dated today, with no note and pointing at the undone entry.
- An adjustment's date decides when it is overdue: A test adds a positive adjustment dated after its month's due day, with today on that same date, and finds it in the arrears view with the expected month, amount and number of days overdue.

**Done when** — A tested rentbook-core Billing layer that records an Adjustment, undoes an allowed ledger entry, and stores nothing when it refuses either. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g2: No new core name contains path, dir or folder, so the sign choice is named owes more or owes less and never direction.
- g4: Adjustments and undos are appended through LeaseLedger::add_adjustment and LeaseLedger::reverse; no stored entry is edited or deleted.
- g7: Leasing is read only through LeaseTermsQuery, and no SQL is added.
- g8: Tests named inv_b21_, inv_b22_ and inv_b23_ cover the three new invariants.
- g12: Both use cases take today as a parameter that comes from the injected Clock; the core reads no clock itself.
- g13: rentbook-core gains no dependency.
- g15: Names use the GLOSSARY.md words Adjustment, Ledger and Charge, and the existing code word Reversal.
- g18: Only rentbook-core changes; src-tauri only reads LedgerLine and has a wildcard for new BillingError variants, so the full gate passes on its own.
- g23: #![forbid(unsafe_code)] stays in the crate root and no unsafe code is added.
- g24: The rules follow the confirmed decisions of 2026-12-25 on which lines can be undone, the typed date and the line fields; the orchestrator records them before building.

**Rollback** — Revert the code. No command calls the new use cases yet, so this phase leaves nothing new in any vault.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| load-path-untouched | The new limits (which kinds can be undone, no future date, positive amount) live only in the two new use cases, because LeaseLedger::add_adjustment and LeaseLedger::reverse also run when a stored ledger is loaded. 10: the two methods are untouched and tests prove old shapes load; 8: untouched with one load test per shape named below; below 8: any new check can run during a load. | The diff of crates/rentbook-core/src/billing/domain/lease_ledger.rs changes no line inside the bodies of add_adjustment, reverse, replay or restore; the only production change is that is_reversed becomes pub.<br>Loading a stored ledger calls both self.add_adjustment and self.reverse, so AdjustmentInFuture, NonPositiveAdjustment and EntryCannotBeUndone are returned only from application/ledger_adjustment.rs and application/ledger_undo.rs, never from a file under billing/domain/.<br>A test restores a ledger holding a reversed WriteOff and a test (or a second case) restores one holding a reversed OpeningBalance; both compare the restored entries with the stored ones, not only that the result is Ok. | The kind check is put at the top of LeaseLedger::reverse because that looks like the natural home; every new test passes, but a vault holding a reversed write-off no longer opens its ledger.<br>add_adjustment trims the note, so an older entry with a trailing space differs from its replay and the ledger is reported as inconsistent. | 9 |
| adjustment-gate-and-atomic-save | add_lease_adjustment applies the payment-style lease gate, checks in the stated order, applies the sign itself and leaves nothing behind on a refusal. 10: every refusal is asserted by its exact error and by unchanged stored state; 8: each refusal has an exact-error test and the main ones check state; below 8: a refusal is untested or can leave half a change. | Tests assert the exact error for each case: unknown lease gives LeaseNotFound, a date after today gives AdjustmentInFuture, an amount of zero and a negative amount give NonPositiveAdjustment, a Held lease gives LeaseNeedsTrackingStart, and a lease that is not billed yet gives LeaseNotBilledYet.<br>A test with an unknown lease and a future date together returns LeaseNotFound, so open_ledger's LeaseNotBilledYet does not hide it, and an adjustment dated exactly today is accepted.<br>Tests show the same positive amount stored as a positive signed amount for owes more and as a negative one for owes less.<br>On a lease with a Pending opening balance, a successful adjustment leaves the entries in the order OpeningBalance, Adjustment and removes the tracking record; a date before that opening balance gives DatedBeforeOpeningBalance.<br>The use case calls ledgers.save only after add_adjustment succeeds. Because writing a Pending balance also calls tracking.remove, the refusal tests check that the stored ledger is unchanged, and the tracking record too wherever the refusal comes before open_ledger writes the Pending balance.<br>open_ledger takes a Currency instead of a Payment, its two existing callers pass payment.amount.currency(), and no existing payment test in lease_account.rs has a changed expectation. | The use case relies on open_ledger alone, so an unknown lease is reported as not billed yet.<br>The date check uses 'today or later', so a correction dated today, the most common case, is refused.<br>The use case builds a new LeaseLedger when none is stored but skips the Pending opening balance, which blocks that balance for good. | 8 |
| line-facts-and-one-kind-rule | The flag that offers Undo and the refusal that blocks it come from one rule on EntryKind, and each LedgerLine carries the right entry id, reversed, can-undo and note. 10: the rule is an exhaustive match so a new kind cannot be forgotten, and flag and refusal are tested together; 8: one shared rule and all seven kinds tested; below 8: the kind list is written twice or a field is wrong for some line. | One method on EntryKind in ledger_entry.rs names Payment, RentCharge and Adjustment as undoable; it matches every kind with no wildcard arm, and both lease_ledger_view and reverse_lease_entry call it.<br>The inv_b21_ test covers all seven kinds and, for each, checks both the use case's result and the line's can-undo value.<br>A test shows an undone Payment line with reversed true and can-undo false, and its Reversal line with reversed false and can-undo false.<br>A Pending opening balance line has no entry id, reversed false and can-undo false.<br>A write-off's reason is stored in the same note field, so a test shows a WriteOff line with no note and an Adjustment line with its note. | The view copies entry.note() for every line, which puts write-off reasons on the ledger against the user's decision.<br>can-undo checks only the kind, so an already undone payment still offers Undo and the landlord gets a refusal.<br>The use case uses its own matches! list, which agrees today and drifts when a kind is added. | 8 |
| undo-knock-on-effects | Undo appends one Reversal dated today with no note, and tests pin what that does to overdue rent, credit, billing and write-off money. 10: every listed effect is asserted by amount through the real use cases; 8: every effect has a test with a concrete assertion; below 8: an effect is untested or checked only as 'did not fail'. | A test compares the entries before and after an undo: the earlier entries are identical and exactly one Reversal is added, dated today, with no note and pointing at the undone entry.<br>Undoing a payment makes the rent it paid show again in the arrears view, asserted with its outstanding amount and with a today later than the due day.<br>Undoing a paid rent charge leaves its money as Credit, and running post_due_rent afterwards posts nothing for that month; a reversed charge still counts as posted.<br>Undoing a rent charge that a WriteOff had paid is allowed, and tests assert both results: the freed amount pays another open Charge, and it stays as Credit when there is none.<br>A rent charge dated later this month can be undone today, and a line on an Ended lease can be undone.<br>Tests assert UnknownEntry for a known lease with no stored ledger and for a missing entry id, LeaseNotFound for an unknown lease, and AlreadyReversed for a second undo; the stored ledger is unchanged after each refusal on a lease that has one. | A 'not before the original line' date check is added as a sensible precaution, so this month's charge cannot be undone until its due day.<br>The arrears test uses a today equal to the due day, when nothing is overdue yet, and the assertion is loosened to make it pass.<br>The write-off test checks only that the undo returns Ok, so nobody sees where the written-off money went. | 8 |
| positive-adjustment-overdue | A positive adjustment belongs to the month of its date and becomes overdue by that month's due day, with no special case added. 10: both sides of the due day are pinned with amounts and days; 8: the overdue-at-once case is pinned; below 8: the behaviour is changed or untested. | A test adds a positive adjustment dated after its month's due day, with today on that same date, and finds it in the arrears view with the expected month, amount and number of days overdue.<br>No production line changes in billing/application/arrears.rs or billing/domain/allocation.rs.<br>A negative adjustment in a test pays the oldest open Charge first and appears in no overdue row. | The developer sees a brand-new adjustment shown as days overdue, treats it as a bug and adds an exception in arrears.rs.<br>The test dates the adjustment on the first of the month with due day 1 and today the same day, so it never shows the overdue-at-once case. | 7 |

Healer hint: The likeliest failure is a rule placed or duplicated in the wrong spot; move every new check out of LeaseLedger into the two use cases and make the view flag and the refusal call the same EntryKind method.
</details>

### Phase 2 — Add commands for ledger adjustments and undo

Technical ID: `ledger-correction-commands` · Billing · interface · medium

**Goal** — The UI can call add_lease_adjustment and reverse_ledger_entry, receives the new fields on every ledger line, and gets a fixed, id-free message for each refusal. Result: A tested command interface through which the UI can add an Adjustment, undo a ledger entry and read each line's correction details.

**Why** — The screens can reach the core rules only through Tauri commands, the functions the desktop shell exposes to the UI, so this phase adds one command for adjustments and one for undo. It touches 13 files, more than the usual 10, because most of them need only a one-line registration, a generated permission file, a count change or a mirrored field, and the repo's tests fail if any of these is left for later. Both commands go in together so the pinned command count changes once.

**Changes**
- Add the command add_lease_adjustment(leaseId, owesMore, amount, date, note) as a pub async fn using spawn_blocking with an add_lease_adjustment_in function. Trim the note in the command, never in add_adjustment. Do not name anything 'direction', because it contains 'dir'.
- Add the command reverse_ledger_entry(leaseId, entryId) as a pub async fn using spawn_blocking with a reverse_ledger_entry_in function, following reverse_deposit_hold and using tx.rent_posting().
- Register both commands in build.rs, generate_handler! and capabilities, commit their generated permission files, mirror them in both the command types and COMMAND_ARG_KEYS of contract.ts, and change the three count pins from 74 to 76 in one step (two in commands.rs, one in no_path_commands.rs).
- Add entry id (empty for a Pending opening balance), reversed, can-undo and note to LedgerLineDto and to the TypeScript LedgerLineDto, copied from the core LedgerLine.
- Update every struct literal and fixture that the new fields break: the LedgerLineDto literals and the pinned JSON in payment_commands.rs, and the typed LedgerViewDto fixture in LedgerPanel.test.tsx, which otherwise fails the typecheck.
- Give AdjustmentInFuture, NonPositiveAdjustment and MissingAdjustmentNote fixed, id-free Validation messages. ZeroAdjustment stays generic, because the use case refuses zero first, so the test in tracking_start_commands.rs that pins it needs no edit.
- Give UnknownEntry, AlreadyReversed and EntryCannotBeUndone fixed, id-free Domain messages, following the deposit messages. CannotReverseReversal stays generic, because the undo use case refuses a Reversal first with EntryCannotBeUndone.
- Reword the Rust messages of LeaseNeedsTrackingStart, DatedBeforeOpeningBalance and LeaseNotBilledYet so they fit an adjustment as well as a payment, keeping their error kinds. Record payment keeps its own payment wording in RecordPaymentForm.tsx.
- Add a command-level test that saves an adjustment, locks and unlocks the test vault, and reads the same line and trimmed note back.
- Add a command-level test that undoes each allowed kind, locks and unlocks the test vault, and reads the marked line and its Reversal back.
- Test each new or reworded message for its kind and for holding no digits.

**Files / areas**
- src-tauri/src/commands/billing.rs
- src-tauri/src/error.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/add_lease_adjustment.toml (new, generated by the build)
- src-tauri/permissions/autogenerated/reverse_ledger_entry.toml (new, generated by the build)
- src-tauri/tests/commands.rs
- src-tauri/tests/no_path_commands.rs
- src-tauri/tests/payment_commands.rs
- src-tauri/tests/ledger_correction_commands.rs (new)
- ui/src/ipc/contract.ts
- ui/src/screens/LedgerPanel.test.tsx

**How to verify**
- Every refusal says plainly what went wrong: A test covers AdjustmentInFuture, NonPositiveAdjustment and MissingAdjustmentNote as Validation, and UnknownEntry, AlreadyReversed and EntryCannotBeUndone as Domain; for each it checks that the message holds no digit and is not the generic 'the change breaks one of the rules for these records'.
- The four new line fields reach the UI correctly: LedgerLineDto in ui/src/ipc/contract.ts has the same names as the JSON keys from src-tauri/src/commands/billing.rs: entryId (number or null), reversed (boolean), canUndo (boolean) and note (string or null), with none of them optional.
- Saved corrections read back after unlocking: src-tauri/tests/ledger_correction_commands.rs saves an adjustment with spaces around its note, locks and unlocks, and reads back the trimmed note, the signed amount, the typed date and the new closing balance.
- Commands convert values and leave rules to the core: add_lease_adjustment_in parses the date with the shared parse_date, so a badly formed date gives 'enter each date as YYYY-MM-DD', trims the note once, and passes amount and owesMore on without changing the sign.

**Done when** — A tested command interface through which the UI can add an Adjustment, undo a ledger entry and read each line's correction details. Every check under *How to verify* passes its bar.

**Depends on** — Add ledger adjustment and undo rules

**Guards**
- g1: Both commands are pub async fns using spawn_blocking, listed in build.rs, generate_handler! and capabilities, with both pins in commands.rs changed from 74 to 76.
- g2: The parameter is named owesMore, no new parameter or field name contains path, dir or folder, and the pin in no_path_commands.rs changes from 74 to 76.
- g3: Both commands, their argument keys and the new LedgerLineDto fields are mirrored in contract.ts in this phase.
- g5: No screen offers either action yet, so no confirmation is added here; the Yes / Cancel the user chose for undo comes with the button in the next phase.
- g6: Rust applies the sign, checks the date and sends the reversed and can-undo flags and all balances; contract.ts only declares types and argument keys.
- g7: The commands go through the core use cases, which read Leasing only through LeaseTermsQuery, and no SQL is added.
- g8: The INV-B21, INV-B22 and INV-B23 tests are in the core phase; the command-level tests here check the same rules through the vault and add no invariant.
- g9: The new and reworded messages are fixed texts with no ids or digits, checked by a test.
- g12: Today comes from the session's injected Clock for both commands; the UI never supplies it.
- g14: The CSP is untouched and no styling is added.
- g15: The command names, messages and TypeScript names use the GLOSSARY.md words Adjustment and Ledger; no screen changes, only a test fixture.
- g18: Registrations, count pins, struct literals, the TypeScript mirror and the typed UI fixture change together, so the full gate passes on its own.
- g23: #![forbid(unsafe_code)] stays in the crate root and no unsafe code is added.
- g24: The commands follow the confirmed decisions of 2026-12-25, and the new line fields extend the horizon 18 ledger-view decision; the orchestrator records them before building.

**Rollback** — Revert the code and return the count pins to 74. No screen calls the commands yet, so no landlord data depends on them, and any Adjustment or Reversal already saved still loads because the ledger supported both before this horizon.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| refusal-messages-fit-the-action | Each correction refusal has its own fixed text, and the shared texts fit an adjustment as well as a payment. 10: a landlord could act on every message without help; 8: every variant below has a named, tested message; below 8: any of them reaches the landlord as the generic text or talks about the wrong action. | A test covers AdjustmentInFuture, NonPositiveAdjustment and MissingAdjustmentNote as Validation, and UnknownEntry, AlreadyReversed and EntryCannotBeUndone as Domain; for each it checks that the message holds no digit and is not the generic 'the change breaks one of the rules for these records'.<br>The variants that carry an entry id are tested with a recognisable id such as 731, as the deposit refusal test does, so a leaked id would be seen.<br>The texts for LeaseNeedsTrackingStart, DatedBeforeOpeningBalance and LeaseNotBilledYet read correctly after a refused adjustment and after a refused payment, and DatedBeforeOpeningBalance keeps the kind PaymentBeforeTrackingStart.<br>ErrorKind in src-tauri/src/error.rs and ERROR_KINDS in ui/src/ipc/contract.ts gain no new kind.<br>The existing test in src-tauri/tests/tracking_start_commands.rs that expects ZeroAdjustment to stay generic is unchanged and passes. | A new variant is missed; it still compiles because billing_refusal has a wildcard, and the landlord sees the generic text.<br>The message 'a payment cannot be dated before the lease's tracking start' is left as it is and appears when an adjustment is refused.<br>ZeroAdjustment is given a named message for completeness, which breaks the test that pins it. | 8 |
| line-fields-match-on-both-sides | Entry id, reversed, can-undo and note are copied from the core line and have the same names and empty values in the JSON and in TypeScript. No existing test compares LedgerLineDto between the two languages, so a mismatch would be silent. 10: names, types and null cases agree and are pinned by JSON tests; 8: names agree and one JSON test pins them; below 8: a name or a null case differs. | LedgerLineDto in ui/src/ipc/contract.ts has the same names as the JSON keys from src-tauri/src/commands/billing.rs: entryId (number or null), reversed (boolean), canUndo (boolean) and note (string or null), with none of them optional.<br>The pinned JSON object in src-tauri/tests/payment_commands.rs, which today ends with runningBalance, includes all four new keys with concrete values.<br>A command-level test shows a Pending opening balance line with entryId null, and the entry ids of stored lines are the ones reverse_ledger_entry accepts.<br>The mapping from LedgerLine to LedgerLineDto only copies the four values; it compares no kinds and searches no other lines. | TypeScript calls the field undoable while Rust sends canUndo; typecheck and all UI tests pass because the fixture uses the same wrong name.<br>A Pending line is sent with entryId 0 because the field was made a plain number.<br>The fixture in LedgerPanel.test.tsx is silenced with a cast instead of being given the new fields. | 9 |
| corrections-survive-relock | Both corrections are proved through a real test vault that is locked and unlocked, which also reloads the stored ledger. 10: every readable value of each line is compared after unlocking; 8: note, marks and balances are compared; below 8: the test reads from the same session without a lock or checks only the number of lines. | src-tauri/tests/ledger_correction_commands.rs saves an adjustment with spaces around its note, locks and unlocks, and reads back the trimmed note, the signed amount, the typed date and the new closing balance.<br>For each of Payment, RentCharge and Adjustment, a test undoes the line, locks and unlocks, and finds the original line still listed with reversed true and canUndo false, plus a Reversal line dated the session's today.<br>On a lease with a Pending opening balance, a test sends an adjustment with a blank note or a date before the opening balance and shows the stored ledger and the tracking record are both unchanged afterwards. This is where the save-as-a-whole rule is proved, because the real store undoes the tracking change. | Only a Payment undo is tested, so a RentCharge or Adjustment that fails to reload would not be noticed.<br>The refusal test uses a lease with no Pending balance, so it never shows that the opening balance record survives a refused adjustment. | 8 |
| thin-command-boundary | The two commands only parse, trim and pass values on, and the command layer holds no billing rule. 10: each _in function reads like its record_payment_in or reverse_deposit_hold_in model with nothing extra; 8: no rule is duplicated; below 8: a date, sign or kind rule is decided in src-tauri. | add_lease_adjustment_in parses the date with the shared parse_date, so a badly formed date gives 'enter each date as YYYY-MM-DD', trims the note once, and passes amount and owesMore on without changing the sign.<br>A note of only spaces is refused with the MissingAdjustmentNote message, tested through the command.<br>reverse_ledger_entry_in calls the core use case reverse_lease_entry and never calls LeaseLedger::reverse directly.<br>Neither command accepts today or a reversal date from the UI; both use the today given by session.with_store.<br>A test through the commands shows that owesMore true raises the closing balance by the amount and owesMore false lowers it by the same amount. | The command multiplies the amount by minus one for owes less and the use case applies the sign again.<br>The command compares the date with today itself to give a quicker message, so the rule now lives in two places.<br>The flag is inverted between owesMore and the core's choice, and no test compares balances. | 8 |

Healer hint: The likeliest failure is a silent gap, either a BillingError variant still caught by the wildcard or a line field named differently in Rust and TypeScript; add a named arm with a test for each variant and compare contract.ts key by key with the pinned JSON.
</details>

### Phase 3 — Add adjustment form and ledger Undo buttons

Technical ID: `ledger-correction-screens` · Billing · interface · medium

**Goal** — From a lease's page the landlord can save an Adjustment and see it in the Ledger with its note and the new balance, and can click Undo on a Payment, RentCharge or Adjustment line, answer Yes, and see the original line still listed and marked undone, a Reversal line dated today and the new balances. Result: A lease page, proven by UI tests, on which the landlord can add an Adjustment and undo an allowed ledger line.

**Why** — A payment, rent charge or adjustment recorded by mistake cannot be corrected in the app today, and there is no screen for adding an adjustment. This phase puts both actions on the lease page, using the commands from the previous phase. They ship together because the Undo question for a rent charge tells the landlord to use an adjustment to add the rent back.

**Changes**
- Add AdjustmentForm with two plainly worded choices (tenant owes more, tenant owes less) and none preselected, plus an amount, a blank required date and a required note. Say in one hint line that, when the tenant owes more, the date decides the month it counts toward and when it becomes overdue, and that payments cover older dates first.
- Open the form in a slide-over owned by LeasesScreen from an 'Add adjustment' button in LeaseDetail, shown under the same condition as Record payment. Save through submitPanel so the ledger reloads, and show no preview.
- Show an adjustment's note on its ledger line in LedgerPanel. Keep the running balance and closing balance as they are.
- Add an actions column to LedgerPanel with an Undo button only where Rust says the line can be undone, and an 'undone' mark where Rust says it is reversed. Give each button a name that says which line it undoes, and add the matching footer cell.
- Ask with BulkDeleteConfirm labelled 'Confirm undo', following DepositPanel. Every question names the line and says the undo is permanent; for a rent charge it also says that month's rent will not be charged again automatically, that an adjustment can add it back, and that money which covered the charge, including a write-off, pays other charges or becomes credit. This is fixed text shown for every rent charge; no new flag is needed.
- Load the ledger again after an undo without showing 'Loading ledger…' in between, disable the buttons and ignore Cancel while the command runs, and show a refusal through onRefusal.
- Add the note, undone line and confirmation alignment styles to ledger.css.
- Test the form in AdjustmentForm.test.tsx: nothing is sent until a choice, a valid amount, a date and a note are given; the positive amount and owesMore are sent as typed; a refusal shows in the panel; and the ledger loads again after a save.
- Test LedgerPanel: an adjustment's note shows on its line, Undo shows only where can-undo is true, Cancel sends nothing, Yes sends the entry id once and loads the ledger again, the rent-charge question carries its three warnings, and the undone mark and refusals show.
- Extend the Adjustment entry in GLOSSARY.md: it has a date and a note, and makes the tenant owe more or owe less. Add a Reversal entry that allows Undo as the button word.
- Add this undo action's Yes / Cancel confirmation to the lists in CLAUDE.md and docs/design-guide.md.

**Files / areas**
- ui/src/screens/AdjustmentForm.tsx (new)
- ui/src/screens/AdjustmentForm.test.tsx (new)
- ui/src/screens/LeaseDetail.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/LedgerPanel.tsx
- ui/src/screens/LedgerPanel.test.tsx
- ui/src/styles/screens/ledger.css
- GLOSSARY.md
- CLAUDE.md
- docs/design-guide.md

**How to verify**
- The ledger table shows Undo, undone marks and notes correctly: LedgerPanel.tsx decides on the Undo button from canUndo only and on the undone mark from reversed only; it does not compare line.kind for either.
- Undo asks first, sends once and handles a refusal: Clicking Undo shows one group named 'Confirm undo' on that line; Cancel closes it and reverse_ledger_entry is never called.
- The Undo question tells the landlord what will happen: For a RentCharge, tests find all three warnings in the 'Confirm undo' group: the month's rent will not be charged again automatically, an adjustment can add it back, and money that covered the charge, including a write-off, pays other charges or becomes credit.
- The adjustment form sends exactly what was typed: When the form opens, neither 'tenant owes more' nor 'tenant owes less' is selected and the date is empty.
- Glossary and guides describe the new actions: The Adjustment entry in GLOSSARY.md says it has a date and a note and makes the tenant owe more or owe less.

**Done when** — A lease page, proven by UI tests, on which the landlord can add an Adjustment and undo an allowed ledger line. Every check under *How to verify* passes its bar.

**Depends on** — Add commands for ledger adjustments and undo

**Guards**
- g5: Undo uses the simple in-page Yes / Cancel the user chose on 2026-12-25, through BulkDeleteConfirm; adding an adjustment destroys nothing and is saved from a form with no preview. No window.confirm, alert or prompt is used.
- g6: The form sends a positive amount in minor units and the owesMore choice, and Undo sends only the entry id; Rust applies the sign, checks dates and computes every balance and flag.
- g12: The UI never reads the date: the adjustment date is typed by the landlord and starts blank, and Rust dates the Reversal.
- g14: Styling uses className only and the CSP is untouched.
- g15: GLOSSARY.md gains Reversal with Undo as its button word before the UI uses it, labels use the words Adjustment and Ledger, and docs/design-guide.md is read before the screens change.
- g18: The commands and typed fixtures already exist, so only UI files, their tests and documents change and the full gate passes on its own.
- g24: The screens follow the confirmed decisions of 2026-12-25 on which lines offer Undo, its confirmation, the typed date, the line marks and no preview; the orchestrator records them before building.

**Rollback** — Reverting the code removes both actions from the lease page, but Adjustments and Reversals already saved stay in the vault and still load, because the ledger supported them before this horizon. Cancel an unwanted Adjustment with a Reversal before reverting, never by deleting its row. An undone payment or adjustment can be recorded again; an undone rent charge can only be put back with an Adjustment.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| ledger-table-shows-rust-facts | Every new mark, note and button comes from a field Rust sent, and the existing columns and balances stay as they were. 10: a test fixture that contradicts what the UI could guess proves it; 8: each field drives its own mark and existing tests keep their expectations; below 8: the UI decides from the entry kind or the columns no longer line up. | LedgerPanel.tsx decides on the Undo button from canUndo only and on the undone mark from reversed only; it does not compare line.kind for either.<br>A test uses a line whose canUndo does not match what its kind suggests, for example a Payment with canUndo false, and shows no Undo button on it.<br>The new actions column comes after Balance. The existing tests that read cells by position, such as the date in the second cell, keep their expectations.<br>The table has six header cells and the closing row adds up to six columns: the existing label cell with colSpan 4, the balance and one added cell.<br>An adjustment's note is shown as text on its own line, a line without a note shows nothing extra, and the words null and undefined never appear.<br>Each Undo button has an accessible name with the entry's label, amount and date. | The button shows when the kind is Payment, RentCharge or Adjustment and the line is not reversed; it looks right today but repeats Rust's rule in the UI.<br>A body cell is added but not a footer cell, so the closing balance no longer sits under a complete row.<br>A footer label with colSpan 5 moves the closing balance out of the Balance column. | 8 |
| undo-asks-sends-once-and-recovers | Undo follows the deposit pattern, and the table stays on screen during the reload and after a refusal. 10: slow, double-clicked and refused undos are all tested; 8: Cancel, Yes, refresh and refusal are tested; below 8: an undo can be sent twice, or the ledger disappears after one. | Clicking Undo shows one group named 'Confirm undo' on that line; Cancel closes it and reverse_ledger_entry is never called.<br>Clicking Yes twice while the command is still running sends reverse_ledger_entry once, with exactly leaseId and entryId; the other Undo buttons are disabled meanwhile. BulkDeleteConfirm already disables Yes through its busy value.<br>After a successful undo, get_lease_ledger is called a second time and the new lines are shown. While that second load is pending the old table is still visible and 'Loading ledger…' is not; today the loading effect calls setView(null), so it cannot simply be run again as it is.<br>After a refused undo, Rust's message appears in the tab's alert and the ledger table is still shown; the code does not reuse the failed state, which hides the whole panel.<br>A new attempt clears the previous refusal message.<br>The first load of a ledger still shows 'Loading ledger…', and a refused first load still shows no table, as the existing tests expect.<br>Clicking Cancel while an undo is already being saved does not close the question or suggest the undo was stopped; LedgerPanel ignores it until the command answers. | The DepositPanel reload counter is copied into the existing effect, so the table flashes to 'Loading ledger…' on every undo.<br>The refusal handler sets failed to true, so one refused undo makes the whole ledger vanish.<br>The test answers the second load at once, so it cannot notice the flash. | 8 |
| rent-charge-question-warns-and-fits | The question names the line and says the undo is permanent, a rent charge carries its three warnings, and the long text is readable inside the table. 10: the wording is short, plain and wraps cleanly; 8: all facts are present, tested and able to wrap; below 8: a warning is missing or the text can run outside the panel. | For a RentCharge, tests find all three warnings in the 'Confirm undo' group: the month's rent will not be charged again automatically, an adjustment can add it back, and money that covered the charge, including a write-off, pays other charges or becomes credit.<br>For a Payment and for an Adjustment, tests find the line's name and the statement that the undo is permanent, and none of the rent-charge warnings.<br>ledger.css sets normal wrapping for the confirmation text inside the ledger table, because bulk-delete-confirm.css sets white-space: nowrap on it; the shared component file is not changed.<br>The question uses BulkDeleteConfirm's question value and says nothing about deleting or removing the line, since the line stays listed. | All three warnings are present and the tests pass, but the shared nowrap rule keeps them on one very long line that pushes the table past the panel.<br>The write-off part is shown only when the developer guesses a write-off is involved, although the decision is fixed text for every rent charge.<br>The question leaves out 'automatically' and tells the landlord the month can never be charged, which contradicts the adjustment advice. | 8 |
| adjustment-form-sends-what-was-typed | The form forces a deliberate choice, leaves the sign and date rules to Rust and keeps the typed values after a refusal. 10: every missing value has its own clear message and both choices are tested; 8: nothing is sent while a value is missing and both choices send the right flag; below 8: a default choice exists or the UI works out a sign or date. | When the form opens, neither 'tenant owes more' nor 'tenant owes less' is selected and the date is empty.<br>For each of the four values left out in turn (choice, valid amount, date, note), a test shows a message in the panel and no add_lease_adjustment call; a note of only spaces counts as missing.<br>Two tests check the sent arguments: 'owes more' sends owesMore true and 'owes less' sends owesMore false, both with the same positive amount in minor units and the typed date and note.<br>After a refusal the panel stays open with the choice, amount, date and note still filled in and Rust's message shown; it does not use Record payment's wording.<br>After a save the panel closes and get_lease_ledger is called again; the form shows no preview and calls no other command.<br>The 'Add adjustment' button uses the same canRecordPayment condition as Record payment, tested for Active, Ended, Draft, Signed and Cancelled leases and for one that needs a tracking start.<br>One hint line says that, when the tenant owes more, the date decides the month it counts toward and when it becomes overdue, and that payments cover older dates first. | The first radio button is preselected for convenience, so a landlord in a hurry saves the correction the wrong way round.<br>The form passes recordPaymentRefusal to submitPanel, so a refused adjustment says 'Payments can only be recorded once the lease has started.'<br>A date after today is blocked in the browser by reading the computer's date, which the UI must not do. | 8 |
| words-and-confirmation-lists | The documents a developer reads before touching a screen match what the screens now do. 10: the entries are short, exact and leave no contradiction; 8: all four edits are present and correct; below 8: a list is out of date or two entries disagree. | The Adjustment entry in GLOSSARY.md says it has a date and a note and makes the tenant owe more or owe less.<br>GLOSSARY.md has a Reversal entry saying that the original line stays listed, an entry is reversed only once, a Reversal is never reversed, and Undo is the button word. It is clearly separate from Hold reversal and from Release, whose avoided words include undo.<br>The confirmation lists in CLAUDE.md and docs/design-guide.md both name undoing a Payment, RentCharge or Adjustment line as a simple in-page Yes / Cancel labelled 'Confirm undo', and both say other lines offer no Undo.<br>The button, form title and messages use Adjustment, Ledger and Undo; none of them calls an adjustment a correction, a late fee or a write-off. | CLAUDE.md is updated but docs/design-guide.md still lists only the deposit Hold undo, so the next developer finds two different rules.<br>The new Reversal entry says any ledger entry can be undone, which contradicts the three allowed kinds. | 7 |

Healer hint: The likeliest failure is copying DepositPanel's reload into LedgerPanel unchanged, which flashes 'Loading ledger…' or hides the table after a refusal; reload without clearing the view and keep an undo refusal separate from the failed state.
</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: payment-style lease gate | present: open_ledger (lease_account.rs:138-161) refuses Held (LeaseNeedsTrackingStart), then any lease not in leases_to_post (LeaseNotBilledYet), then writes a Pending opening balance through apply_pending_opening_balance. is_postable (leasing/application/lease_terms_query.rs:81-87) accepts Active, and Ended only with an actual_end, so Draft, Signed and cancelled-before-start leases are refused. | crates/rentbook-core/src/billing/application/lease_account.rs | The assumed adjustment gate is confirmed. Put add_lease_adjustment in this file so it can reuse the private open_ledger, then save ledger and tracking in one unit of work as record_lease_payment does. |
| open_ledger signature | open_ledger takes &Payment but uses it only for payment.amount.currency() when it creates a new ledger (lease_account.rs:143,158). | crates/rentbook-core/src/billing/application/lease_account.rs | It cannot be reused exactly as is: change that parameter to Currency and update its two callers (lines 45 and 61). This is a small refactor with no behaviour change. |
| needs: unknown-lease refusal | missing in open_ledger: an unknown lease id gets LeaseNotBilledYet, not LeaseNotFound. write_off and lease_ledger_view check lease_standing first and return LeaseNotFound (write_off.rs:19-21, lease_account.rs:95-97). | crates/rentbook-core/src/billing/application/lease_account.rs | Both new use cases should call lease_standing first to say 'that lease is not on record'. For undo, a known lease with no stored ledger also needs a chosen refusal, such as UnknownEntry. |
| needs: ledger line id, reversed mark and note | missing: LedgerLine (lease_account.rs:70-78) and LedgerLineDto (commands/billing.rs:60-68) carry only kind, date, period, amount, payer, pending and running balance. LedgerEntry already exposes id(), note() and reverses_entry_id() (ledger_entry.rs:108-138). | crates/rentbook-core/src/billing/application/lease_account.rs | Add an optional entry id (None for Pending), reversed, can-undo and the note. Fill note only for Adjustment lines, because write-off reasons are stored in the same note field and are out of scope. |
| needs: reversed check readable outside the domain | missing: LeaseLedger::is_reversed is private (lease_ledger.rs:440), unlike DepositAccount::is_reversed, which deposit_account.rs uses to build its view. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Make it pub, or collect reverses_entry_id values once in lease_ledger_view. Keep one shared 'kind can be undone' rule for both the view flag and the use case's refusal. |
| opening-balance date rule | prepare() calls ensure_not_before_opening_balance (lease_ledger.rs:393-395, 425-432) for every appended entry, so it covers adjustments and reversals too. It applies only when the first entry is an OpeningBalance; no rule compares a date with the lease start. | crates/rentbook-core/src/billing/domain/lease_ledger.rs | The two date assumptions are confirmed and need no new domain rule. Because open_ledger writes a Pending balance first, the rule also applies to the first adjustment on a Pending lease. |
| Reversal dated today | The opening-balance rule is the only date check on a reversal, and a tracking start after today is refused when it is entered (lease_tracking.rs:27-32). From reading the code, a reversal dated today can be refused only if the computer's date later moves back before the opening balance. | crates/rentbook-core/src/billing/domain/lease_tracking.rs | No special handling is needed. If it does happen, the current DatedBeforeOpeningBalance text talks about a payment, so that wording should be neutral. |
| entries dated after today | reverse() does not compare its date with the target's. Payments accept future dates, and the current month's RentCharge is dated its due day, which can be later than today (rent_poster.rs:34-35, lease.rs:321-337), so a Reversal can carry an earlier date than the line it undoes. | crates/rentbook-core/src/billing/application/rent_poster.rs | This is allowed and harmless, because the view keeps entry order rather than date order. Do not add a 'not before the target' rule; add a test that undoes a charge due later this month. |
| needs: future-date refusal for adjustments | missing: no payment path refuses a future date, and BillingError has only TrackingStartInFuture. A Hold uses DepositError::HoldReceivedInFuture, shown as Validation 'the received date cannot be after today' (error.rs:429-431). | crates/rentbook-core/src/billing/domain/errors.rs | Add a BillingError variant such as AdjustmentInFuture and check it in the use case against the injected today, not in add_adjustment, which also runs on load. Leave payments unchanged. |
| needs: refusal for undoing other kinds | missing: reverse() refuses only an unknown entry, a Reversal and an already reversed entry (lease_ledger.rs:252-270). It accepts OpeningBalance, WriteOff and DepositTransfer, and restore replays through it (lease_ledger.rs:281-318). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Add a new BillingError variant for 'this line cannot be undone' and check the kind in the use case. Test that a stored ledger with a reversed WriteOff or OpeningBalance still loads. |
| conflict: test pins ZeroAdjustment to the generic message | tracking_refusals_name_no_lease_and_other_billing_errors_stay_generic asserts that ZeroAdjustment maps to ErrorKind::Domain with the catch-all text (tracking_start_commands.rs:525-535). | src-tauri/tests/tracking_start_commands.rs | Giving ZeroAdjustment a named message breaks this test. The error-mapping phase must list this file and swap in another variant that stays generic; OpeningBalanceNotFirst can remain. |
| conflict: reused refusals mention payments | Three messages an adjustment would reuse are worded for payments: LeaseNeedsTrackingStart, DatedBeforeOpeningBalance ('a payment cannot be dated before…', kind PaymentBeforeTrackingStart) and LeaseNotBilledYet (error.rs:382-397). RecordPaymentForm.tsx:6-12 overrides the same kinds with payment text. | src-tauri/src/error.rs | The assumption that the existing message can be reused does not hold. Make the Rust texts neutral, or give the adjustment form its own REFUSALS map as RecordPaymentForm does. |
| needs: named messages for ledger corrections | missing: UnknownEntry, AlreadyReversed, CannotReverseReversal, ZeroAdjustment and MissingAdjustmentNote all fall to the catch-all (error.rs:414). deposit_refusal gives the matching deposit errors plain messages using only Domain and Validation (error.rs:418-446). | src-tauri/src/error.rs | Add arms that follow the deposit pattern, with fixed texts and no ids or digits, plus a test like error.rs:629. Reusing Domain/Validation avoids new ErrorKinds; any new kind must also go into ERROR_KINDS (contract.ts:11), which contract.test.ts compares in order. |
| undo effect: Change rent and reposting | last_posted_rent_period counts reversed charges (lease_ledger.rs:126-134), and change_rent uses it (leasing/application/use_cases.rs:129). After a RentCharge is undone, the month is not billed again and its rent still cannot be changed. | crates/rentbook-core/src/leasing/application/use_cases.rs | This is consistent and deliberate, so change no code. The rent-charge question should send the landlord to an adjustment, since neither reposting nor Change rent can fix that month. |
| undo effect: arrears, credit, tracking start | open_charges and credit skip reversed entries (allocation.rs:206-216, 268-280), and Arrears and In credit are built from them (arrears.rs:55-76). set_tracking_start needs an empty ledger, and undo never empties one (tracking_start.rs:38-44). | crates/rentbook-core/src/billing/domain/allocation.rs | I found no code that mishandles a Reversal in these paths. Add use-case tests that an undone payment reopens arrears and that an undone charge can move a lease to In credit. |
| undo effect: overview, deposit, write-off | overview_summary takes no ledger repository (application/overview.rs:62-68), and deposits are a separate account. write_off only needs an Ended lease with debt, so debt reopened by undoing a payment can be written off again (write_off.rs:11-28). | crates/rentbook-core/src/application/overview.rs | No changes are needed on Overview, deposits or write-off. Keep those files out of the phases. |
| positive adjustment can be overdue at once | A positive Adjustment takes the RentPeriod of its date (allocation.rs:135-149), and Arrears uses that month's due day (arrears.rs:129-141). With due day 1, an adjustment dated the 10th is already 9 days overdue, and the Arrears table labels it only with the month (ArrearsScreen.tsx:172-181). | crates/rentbook-core/src/billing/application/arrears.rs | This happens with correct dates too, not only mistyped ones as the risk list says. It follows the horizon 3 decision, so pin it with a test and consider a short hint in the form. |
| needs: command and DTO pattern | present: record_deposit_hold and reverse_deposit_hold (commands/billing.rs:267-290, 502-558) show the pattern: async fn with spawn_blocking, an _in function, parse_date, installation_money, and today from session.with_store. record_payment uses tx.rent_posting() for leases, ledgers and tracking. | src-tauri/src/commands/billing.rs | Copy this shape, using tx.rent_posting() for both commands. No billing DTO has a note yet, but expenses.rs:58, vendors.rs:26 and documents.rs:43 use note: Option<String>. |
| adjustment note is stored as typed | add_adjustment refuses a blank note but stores the text untrimmed and with no length limit (lease_ledger.rs:200-219). record_payment_in trims the payer before the use case (commands/billing.rs:396-398). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Trim in the command, not in add_adjustment: replay must equal the stored entry (lease_ledger.rs:319), so trimming there could make a stored ledger fail to load. A length limit would be a new, undecided rule. |
| guard g1: command registration | Each new command goes in build.rs COMMANDS (near :39), generate_handler! (lib.rs:75) and capabilities/default.json (near :44). The count 74 is pinned at tests/commands.rs:673 and :714, and 74 permission files under src-tauri/permissions/autogenerated are committed. | src-tauri/tests/commands.rs | Change both pins to 76 with two commands, and commit the two new autogenerated permission .toml files, which the analysis does not mention. |
| guard g2: path check count | no_path_commands.rs:613 pins the count at 74 and also follows core types used by commands, checking names for path, dir or folder. | src-tauri/tests/no_path_commands.rs | Change it to 76. A field or parameter called 'direction' contains 'dir', so check the matcher before using that name, or send a signed amount as set_tracking_start does. |
| guard g3: UI contract | A command needs both a type entry (contract.ts:600) and COMMAND_ARG_KEYS (contract.ts:712); contract.test.ts compares these with lib.rs and the Rust parameter names. LedgerLineDto (contract.ts:226-234) is not in the parts of contract.test.ts I read. | ui/src/ipc/contract.ts | Update both places for each command. Change the Rust and TypeScript LedgerLineDto in the same phase, because a mismatch there may not fail a test. |
| UI: slide-over and ledger reload | LeasesScreen owns every SlideOver. submitPanel saves, closes the panel and calls reload, which bumps version (LeasesScreen.tsx:125-165), and LedgerPanel is keyed by version so it remounts and loads again (LeaseDetail.tsx:278). | ui/src/screens/LeasesScreen.tsx | Add an adjustment kind to LeasePanelKind (LeaseDetail.tsx:10-17), a SlideOver block beside Record payment (LeasesScreen.tsx:335-351) and a button gated like canRecordPayment. The reload after saving then needs no new code. |
| UI: undo pattern | DepositPanel (lines 16-46, 131-168) already has the full undo flow: confirming id, busy flag, BulkDeleteConfirm labelled 'Confirm undo', undone marker and local reload. LedgerPanel is read-only, uses array index as row key, and reports refusals through onRefusal to LeaseDetail (LedgerPanel.tsx:23-42, 72). | ui/src/screens/DepositPanel.tsx | Copy this flow into LedgerPanel, but clear and show refusals through onRefusal. Its effect sets view to null, so a local reload would flash 'Loading ledger…' unless that is changed. |
| UI: closing balance and styles | The table has 5 columns and the footer uses colSpan 4 (LedgerPanel.tsx:84-91). Styles are in styles/screens/ledger.css; the undone look exists only as .deposit-entry-undone and .deposit-undone-marker (deposit.css:56-73), and BulkDeleteConfirm has its own component CSS. | ui/src/styles/screens/ledger.css | An actions column needs an extra footer cell, because tests read the closing row. Add ledger-specific undone and confirm-alignment classes to ledger.css; index.css already imports it. |
| UI tests affected | LedgerPanel.test.tsx has a typed three-line LedgerViewDto fixture (lines 17-47) that must gain the new fields. Record payment and deposit flows are covered by RecordPaymentForm.test.tsx and DepositPanel.test.tsx, and leaseFixture.ts:74 has an empty ledger answer. | ui/src/screens/LedgerPanel.test.tsx | Required new fields fail typecheck until this fixture is updated, so do it in the DTO phase. Model the undo tests on DepositPanel.test.tsx and the form tests on RecordPaymentForm.test.tsx. |
| Rust users of the line structs and errors | Struct literals to update are lease_account.rs:106, 121 and 687, commands/billing.rs:86-98, and payment_commands.rs:496-511, 566 and 645. The only match over BillingError that my search of crates and src-tauri found is billing_refusal, which has a wildcard; EntryKind does not change. | src-tauri/tests/payment_commands.rs | New fields break these literals at compile time, so include payment_commands.rs in that phase. New BillingError variants compile silently into the generic message, so test each new one's message. |
| needs: stored note and reversed entry | present: migration 0003 already has note and reverses_entry_id columns (0003_billing.sql:14,16), and the store maps ADJUSTMENT and REVERSAL (mapping/billing.rs:24-37). Horizon 7's save only appends rows (decisions.md:46). | crates/rentbook-store/src/migrations/0003_billing.sql | Confirmed: no migration or store change is needed. A command-level test that saves, reopens and reads back an adjustment and an undo is enough. |
| guard g15: glossary and guides | GLOSSARY.md has Adjustment (line 113) and Hold reversal (line 77) but no ledger Reversal, and it lists 'undo' under _Avoid_ for the Allocation release term (line 57). CLAUDE.md:89-104 and design-guide.md:52-69 list confirmation styles action by action, with only the deposit Hold undo. | GLOSSARY.md | Add a Reversal entry that allows 'Undo' as the button word, and add the ledger undo Yes / Cancel line to both CLAUDE.md and docs/design-guide.md. The Adjustment entry could also mention its date and note. |
| guard g24: decisions to extend | decisions.md:122 says ledger lines show only a running balance plus a closing balance. INV-B20 is the highest billing invariant in decisions.md and I found no inv_b21 test, so INV-B21 is free. | docs/roadmaps/rentbook/decisions.md | Record the confirmed extension of the horizon 18 line, the undo confirmation style and the new INV-B21 onward ids before building. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases and how they comply |
|---|---|---|---|---|
| g1 | Every command is a pub async fn using spawn_blocking and is listed in build.rs COMMANDS, generate_handler! and capabilities; the count is pinned at 74 at commands.rs:673 and :714. | cargo test | src-tauri/tests/commands.rs, CLAUDE.md | Phase 2: Both commands are pub async fns using spawn_blocking, listed in build.rs, generate_handler! and capabilities, with both pins in commands.rs changed from 74 to 76. |
| g2 | No command parameter, result or field may have a path type or a name containing path, dir or folder; the command count is pinned here too, at 74 (line 613). | cargo test | src-tauri/tests/no_path_commands.rs | Phase 1: No new core name contains path, dir or folder, so the sign choice is named owes more or owes less and never direction.<br>Phase 2: The parameter is named owesMore, no new parameter or field name contains path, dir or folder, and the pin in no_path_commands.rs changes from 74 to 76. |
| g3 | Every registered command is mirrored in ui/src/ipc/contract.ts. | npm test | ui/src/ipc/contract.test.ts, CLAUDE.md | Phase 2: Both commands, their argument keys and the new LedgerLineDto fields are mirrored in contract.ts in this phase. |
| g4 | The ledger is append-only (INV-B1); corrections are reversals and adjustments. | always | CLAUDE.md | Phase 1: Adjustments and undos are appended through LeaseLedger::add_adjustment and LeaseLedger::reverse; no stored entry is edited or deleted. |
| g5 | A new destructive action needs a decision on its confirmation style before it is built; window.confirm, alert and prompt are never used. | always | CLAUDE.md, docs/design-guide.md | Phase 2: No screen offers either action yet, so no confirmation is added here; the Yes / Cancel the user chose for undo comes with the button in the next phase.<br>Phase 3: Undo uses the simple in-page Yes / Cancel the user chose on 2026-12-25, through BulkDeleteConfirm; adding an adjustment destroys nothing and is saved from a form with no preview. No window.confirm, alert or prompt is used. |
| g6 | The UI never computes money or dates; it renders what commands return, and money.ts only formats and parses. | always | CLAUDE.md, docs/adr/0001-tauri-rust-core.md | Phase 2: Rust applies the sign, checks the date and sends the reversed and can-undo flags and all balances; contract.ts only declares types and argument keys.<br>Phase 3: The form sends a positive amount in minor units and the owesMore choice, and Undo sends only the entry id; Rust applies the sign, checks dates and computes every balance and flag. |
| g7 | Leasing and Billing talk only through read ports, and there is no SQL outside store and vault. | always | CLAUDE.md | Phase 1: Leasing is read only through LeaseTermsQuery, and no SQL is added.<br>Phase 2: The commands go through the core use cases, which read Leasing only through LeaseTermsQuery, and no SQL is added. |
| g8 | Every in-scope invariant INV-X# has a test named inv_x#_…. | always | CLAUDE.md | Phase 1: Tests named inv_b21_, inv_b22_ and inv_b23_ cover the three new invariants.<br>Phase 2: The INV-B21, INV-B22 and INV-B23 tests are in the core phase; the command-level tests here check the same rules through the vault and add no invariant. |
| g9 | Command errors are redacted and carry no ids. | always | CLAUDE.md | Phase 2: The new and reworded messages are fixed texts with no ids or digits, checked by a test. |
| g10 | A migration is a new file plus an array bump with an upgrade test from an old vault; an applied migration is never edited. | always | CLAUDE.md | whole repo; run as gates |
| g11 | Store mapping uses fixed match strings, never Display or to_string. | always | CLAUDE.md | whole repo; run as gates |
| g12 | The local date comes only from LocalDateClock in src-tauri/src/clock.rs; everything else takes the injected Clock; chrono is not used. | always | CLAUDE.md | Phase 1: Both use cases take today as a parameter that comes from the injected Clock; the core reads no clock itself.<br>Phase 2: Today comes from the session's injected Clock for both commands; the UI never supplies it.<br>Phase 3: The UI never reads the date: the adjustment date is typed by the landlord and starts blank, and Rust dates the Reversal. |
| g13 | rentbook-core's normal dependencies are exactly thiserror and time. | gate | .github/workflows/ci.yml, .githooks/pre-push | Phase 1: rentbook-core gains no dependency. |
| g14 | The CSP is pinned; styling uses className, with inline style only for data-driven widths. | cargo test | src-tauri/tests/csp.rs, CLAUDE.md | Phase 2: The CSP is untouched and no styling is added.<br>Phase 3: Styling uses className only and the CSP is untouched. |
| g15 | Code and UI text use GLOSSARY.md words and avoid its _Avoid_ terms; read docs/design-guide.md before touching a screen. | always | CLAUDE.md | Phase 1: Names use the GLOSSARY.md words Adjustment, Ledger and Charge, and the existing code word Reversal.<br>Phase 2: The command names, messages and TypeScript names use the GLOSSARY.md words Adjustment and Ledger; no screen changes, only a test fixture.<br>Phase 3: GLOSSARY.md gains Reversal with Undo as its button word before the UI uses it, labels use the words Adjustment and Ledger, and docs/design-guide.md is read before the screens change. |
| g16 | Never launch the app and never read, write or delete anything under ~/Library/Application Support/app.rentbook.desktop; the user does all hand checks. | always | CLAUDE.md | whole repo; run as gates |
| g17 | Never push unless the user asks; commit when asked; horizon commit subjects follow 'Horizon N — <what> (Rentbook)'. | always | CLAUDE.md | whole repo; run as gates |
| g18 | Pins, core deps, cargo fmt, clippy -D warnings, cargo test, UI typecheck, UI test and UI build must all pass. | on push to main, pull request, workflow_dispatch | .github/workflows/ci.yml (gate job) | Phase 1: Only rentbook-core changes; src-tauri only reads LedgerLine and has a wildcard for new BillingError variants, so the full gate passes on its own.<br>Phase 2: Registrations, count pins, struct literals, the TypeScript mirror and the typed UI fixture change together, so the full gate passes on its own.<br>Phase 3: The commands and typed fixtures already exist, so only UI files, their tests and documents change and the full gate passes on its own. |
| g19 | Runs the same gate as CI before a push. | pre-push, only when core.hooksPath is .githooks (git config returned no value in this clone) | .githooks/pre-push | whole repo; run as gates |
| g20 | Every Rust and npm dependency is pinned to an exact version. | gate | scripts/check-pins.sh | whole repo; run as gates |
| g21 | tauri-plugin-dialog is the only registered Tauri plugin; HTTP clients, telemetry, CDN assets and web fonts are not allowed. | cargo test; cargo deny in CI | src-tauri/tests/plugins.rs, deny.toml, CLAUDE.md | whole repo; run as gates |
| g22 | cargo deny, npm audit and gitleaks must pass; fixtures hold no real emails or IBANs; run these scans locally only if the user agrees to the network calls. | on push to main, pull request, workflow_dispatch | .github/workflows/ci.yml (security job), .gitleaks.toml, CLAUDE.md | whole repo; run as gates |
| g23 | #![forbid(unsafe_code)] stays in every crate root. | always | CLAUDE.md | Phase 1: #![forbid(unsafe_code)] stays in the crate root and no unsafe code is added.<br>Phase 2: #![forbid(unsafe_code)] stays in the crate root and no unsafe code is added. |
| g24 | Read the relevant decisions before changing behaviour; if a change contradicts one, stop and ask. | always | CLAUDE.md | Phase 1: The rules follow the confirmed decisions of 2026-12-25 on which lines can be undone, the typed date and the line fields; the orchestrator records them before building.<br>Phase 2: The commands follow the confirmed decisions of 2026-12-25, and the new line fields extend the horizon 18 ledger-view decision; the orchestrator records them before building.<br>Phase 3: The screens follow the confirmed decisions of 2026-12-25 on which lines offer Undo, its confirmation, the typed date, the line marks and no preview; the orchestrator records them before building. |

## Out of Scope

- Undoing a WriteOff, OpeningBalance or DepositTransfer: the user limited Undo to payments, rent charges and adjustments.
- Undoing a Reversal: the ledger forbids it; the landlord records the payment or adjustment again instead.
- Billing a month again after its rent charge was undone: the ledger treats the month as already posted, and changing that would change a core rule.
- Editing or deleting a ledger entry: the ledger is append-only (INV-B1).
- A preview of an adjustment's or an undo's effect: the user chose to just save an adjustment, and Undo asks only Yes or Cancel.
- A reason or note on an undo: the user chose a simple Yes / Cancel.
- Showing notes or reasons on other lines, such as a write-off's reason: only adjustment notes were agreed.
- Undo or adjustment actions on the Arrears or Overview screens: the ledger table on the lease is the one place for corrections.
- Choosing which charge a payment or adjustment pays: manual allocation was held back in horizon 3, and oldest-first stays.
- Moving a deposit recorded as rent into the deposit account automatically: the landlord can undo the payment and record a Hold separately.
- Late fees or proration: the spec leaves both unmodelled, and a manual adjustment covers a rare case.
- New date rules for payments: this task sets a future-date limit for adjustments only.
- Refusing an Adjustment dated before the lease began when there is no opening balance: fails gate 1 (asked for), because no such ledger rule exists and none was decided.
- A length limit on the adjustment note: fails gate 1 (asked for), because it would be a new, undecided rule.
- A shared undo-row component for LedgerPanel and DepositPanel: fails gate 3 (not speculative abstraction), because both already share BulkDeleteConfirm and their lines differ in kinds, questions and flags.

## Success Criteria

- From a lease's Ledger tab the landlord can (1) click Undo on a not-yet-undone Payment, RentCharge or Adjustment line, answer Yes, and see the original line still listed and marked undone, a Reversal line dated today and a new running and closing balance; and (2) save an Adjustment with a direction, a positive amount, a typed date and a note, and see it in the ledger with its note and the new balance. Rust refuses each of these with a clear, redacted, id-free message and stores nothing: undoing any other kind, undoing an entry twice, an unknown entry or lease, an Adjustment on a Held or not-yet-billed lease, a date after today or before the opening balance, a zero amount, and a blank note. Existing stored ledgers still load unchanged, every new invariant has an inv_b21_… onward test, the two new commands are registered and mirrored in the UI contract (command count 74 to 76), and the full repo gate passes.
- Add ledger adjustment and undo rules: A tested rentbook-core Billing layer that records an Adjustment, undoes an allowed ledger entry, and stores nothing when it refuses either.
- Add commands for ledger adjustments and undo: A tested command interface through which the UI can add an Adjustment, undo a ledger entry and read each line's correction details.
- Add adjustment form and ledger Undo buttons: A lease page, proven by UI tests, on which the landlord can add an Adjustment and undo an allowed ledger line.

## Candid Review

Verdict: **Go**. Biggest worry: Undoing a rent charge that a write-off paid turns forgiven debt into Credit nobody paid, shown under In credit, and a write-off cannot be undone. release + settle in allocation.rs do this; no phase warns the landlord.

The user chose to allow it with a warning. The fixed question text says so, and a core test pins the behaviour.

- Ledger entries for one lease, stored as rows in billing_entry (SQLite); each undo or adjustment adds one row: about 200 bytes × 864 entries = about 173 KB per lease. Estimates, not measured: 30 years × 24 rent and payment entries = 720, plus 72 corrections × 2 extra entries = 144; row size judged from the 0003_billing.sql columns with a short note vs SQLite's default limits: about 1 GB per row and terabytes per database. Entries are separate rows, not one growing document — ok
- Work to replay one ledger on load (LeaseLedger::restore runs settle after most entries); this cost exists today and corrections only lengthen the ledger: about n³/6 steps, read from settle, open_charges and open_credits: 864³ / 6 = about 107 million simple steps at the estimated 30-year size; 720³ / 6 = about 62 million without corrections. Not timed vs No fixed limit exists; the practical one is a landlord's wait when a ledger opens. I expect well under a second in a release build, but this was not measured — ok

## Alignment Preview

The user accepted the first preview; no redirects. One smaller concern was folded in: the form's hint now says payments cover older dates first, because an adjustment with a mistyped old year is accepted when there is no opening balance.

## Quality Gate

- Path: lite (one area, 3 phases). After the split into phases, one patch call recut two phases of 23 files each into three.
- Critic: passed; 0 blockers, 0 majors, so no healer or verification call.
- Minors fixed directly: a missing comma in the rent-charge question, a message that could never be shown (CannotReverseReversal), duplicate out-of-scope lines, and a check for Cancel during a running undo.
- Accepted debt (3 minor): phase 2 touches 13 files and phase 3 carries two related actions; the core use case is reverse_lease_entry while the command is reverse_ledger_entry; the load-time estimate for a 30-year ledger was not measured.
- These small fixes were not re-scored.

## Cost

8 Agent calls against a budget of 7–9, including one patch call.

## Full analysis

Domain shape: business — The task is about how a landlord corrects money records on a lease's ledger, which are domain rules a landlord would recognise.

| Term | Meaning |
|---|---|
| Ledger | The append-only money record of one lease, shown as lines that each have a running balance. |
| Adjustment | A dated entry with a note that corrects a mistake in what a lease owes or paid, making the tenant owe more or owe less. |
| Reversal | An entry dated today that cancels one earlier entry with the opposite amount; an entry is reversed only once and a Reversal never. |
| Undo | The landlord's action on a Payment, RentCharge or Adjustment line that appends its Reversal; the original line stays listed and is marked undone. |
| Charge | An entry that adds to what the lease owes and can be paid off: a rent charge, a positive Adjustment or a positive opening balance. |
| Credit | Money from credit-side entries not yet allocated to any Charge; money freed by an undo pays the oldest open Charge first and only the rest stays as Credit. |
| Opening Balance | What the lease owed or had in credit when tracking began; it is the ledger's first entry, no entry may be dated before it, and it is Pending until first written. |
| Held lease | A lease not billed until its tracking start is set, so it takes no payment and no Adjustment. |

**Assumptions**

- confirmed: Undo is offered on Payment, RentCharge and Adjustment lines only; WriteOff, OpeningBalance, DepositTransfer and Reversal lines offer no undo.
- confirmed: Undo is confirmed by a simple in-page Yes / Cancel (BulkDeleteConfirm, like undoing a deposit Hold), with no reason and no typed phrase.
- confirmed: The landlord types the Adjustment's date; it is required, and a date after today (injected Clock) is refused.
- confirmed: Each ledger line gains an Undo button, an undone mark and the Adjustment's note; the running balance per line stays as it is, extending the horizon 18 ledger-view decision.
- confirmed: There is no preview before saving an Adjustment; the ledger shows the new balance after saving.
- confirmed: An Adjustment is allowed on the same leases as a payment: Active leases and Ended leases that were billed.
- confirmed: An Adjustment is refused on Draft, Signed and Held leases, and on a lease cancelled before it was ever billed.
- confirmed: On a lease with a Pending opening balance, saving an Adjustment first writes that opening balance to the ledger, in the same save, as a payment does.
- confirmed: Undo works on any lease that has the stored line, including Ended leases; it needs no lease status check of its own.
- confirmed: A Pending opening balance line has no stored entry, so it has no entry id and no Undo button.
- confirmed: A Reversal is dated today, from the injected Clock, and carries no note; the landlord does not choose its date.
- confirmed: An Adjustment dated before the lease began, on a lease with no opening balance, is not refused, because the ledger has no such rule today.
- confirmed: The landlord picks one of two choices, tenant owes more or tenant owes less, and types a positive amount; Rust applies the sign.
- confirmed: Neither direction is preselected, and the date starts blank as in Record payment.
- confirmed: The questions for undoing a payment or an adjustment only name the line and say the undo is permanent.
- confirmed: Rust tells the UI whether each line can be undone and whether it is already undone; the UI does not work it out.
- confirmed: The Undo kind limit, the future-date limit and the lease limit are checked in the new use cases, not inside LeaseLedger::reverse or add_adjustment, because those also run when a stored ledger is loaded.
- confirmed: The Adjustment form opens in the slide-over owned by the Leases page, like Record payment, and the ledger reloads after a save or an undo.
- confirmed: No database migration is needed, because stored ledger entries already hold the note and the reversed entry.
- confirmed: New billing invariants start at INV-B21.
- confirmed: An Adjustment dated before the opening balance is refused by the existing ledger rule; its message is reworded to fit adjustments as well as payments.
- confirmed: The question for undoing a rent charge says the month is not charged again automatically, an adjustment can add it back, and money that covered the charge, including a write-off, pays other charges or becomes credit.
- confirmed: Undoing a rent charge that a write-off paid is allowed, with that warning.

**Risks**

- A new rule placed inside LeaseLedger::reverse or add_adjustment would also run on load through LeaseLedger::restore, and could make an existing vault's ledger unreadable.
- Undoing a rent charge is one-way: the month counts as posted and is never billed again, so a landlord who expects it to be re-posted would silently lose that month's rent unless the confirmation says so.
- Undoing a charge frees the money that paid it, which then pays the oldest open Charge or becomes Credit; this includes write-off money, so an Ended lease can show Credit that no one actually paid, and write-offs cannot be undone here.
- Undoing a payment reopens Charges, which can appear at once as overdue in Arrears; the landlord may be surprised because the effect is not previewed.
- An Adjustment made the first entry on a Held lease, or saved without first writing a Pending opening balance, would block the tracking start or the opening balance for good (INV-B10).
- The wrong direction on an Adjustment moves the balance the wrong way with no preview, so the two choices must be worded plainly.
- A mistyped old date, such as the wrong year, is accepted when there is no opening balance and makes a positive Adjustment look long overdue; the fix is to undo it and add it again.
- The per-line additions extend the horizon 18 decision that lines show only a running balance; the user has confirmed this, so the new decision must be recorded or later work may read it as a violation.
- AlreadyReversed, UnknownEntry, ZeroAdjustment and MissingAdjustmentNote have no named message in src-tauri/src/error.rs, so without new arms the landlord sees only the generic refusal.
- The command count is pinned at 74 in both src-tauri/tests/commands.rs and src-tauri/tests/no_path_commands.rs, and each new command must also be in build.rs, generate_handler!, capabilities and ui/src/ipc/contract.ts; missing one fails the gate.
