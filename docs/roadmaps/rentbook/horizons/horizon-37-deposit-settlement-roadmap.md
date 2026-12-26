# Horizon 37 — Deposit settlement at move-out (Rentbook)

## 🎯 What are we trying to achieve?

When a lease has ended and the move-out date has arrived, the landlord can settle its deposit on the lease page. They keep part of it for unpaid rent, damage, cleaning or something else, refund the rest, and undo a mistake. Money kept for unpaid rent pays the oldest unpaid months in the Ledger. Money kept for damage or cleaning needs at least one stored document as proof, and the last proof cannot be deleted while the record stands. Anything refused stores nothing and says why.

## 🧠 Why does this change need to happen?

Today the app records deposit money received and can undo that, but nothing more. At move-out the landlord cannot record what was kept or what was paid back, so the app goes on showing the full deposit as held. The core library already knows how deposit money pays unpaid rent, but no command or screen reaches it.

## At a glance

- Phases: 7
- Complexity: High (a database migration, three new commands, and rules that span the deposit, the Ledger and Documents)
- Main risk: a deduction for unpaid rent changes two records, the deposit and the rent ledger. If only one were saved, they would disagree
- Target: every refused action stores nothing, Held never falls below zero, and an existing vault upgrades with nothing lost
- Testing focus: limits of Held and of the dates, saving both records or neither, protected proof, the vault upgrade, one send per click
- Before first use: copy the vault folder. After the upgrade an older build cannot open the vault

## Order of work
```
Phase 1 — Add deductions and refunds to deposit account
        ↓  (the use cases record through these account rules)
Phase 2 — Add deposit settlement use cases
        ↓  (the vault stores what the rules and use cases produce)
Phase 3 — Add vault storage for deductions and evidence
        ↓  (the commands need both the use cases and real storage)
Phase 4 — Add deposit settlement commands
        ↓  (the browse result reads evidence that the commands can now create)
Phase 5 — Keep evidence out of the Unlinked list
        ↓  (the mark shows what the browse result says)
Phase 6 — Show evidence mark on Documents page
        ↓  (the forms may create evidence only once the page describes it correctly)
Phase 7 — Add deduction and refund forms to lease page
```

```mermaid
graph TD
  deposit_settlement_rules["Add deductions and refunds to deposit account (deposit-settlement-rules)"]
  deposit_settlement_use_cases["Add deposit settlement use cases (deposit-settlement-use-cases)"]
  deposit_settlement_storage["Add vault storage for deductions and evidence (deposit-settlement-storage)"]
  deposit_settlement_commands["Add deposit settlement commands (deposit-settlement-commands)"]
  document_evidence_browse["Keep evidence out of the Unlinked list (document-evidence-browse)"]
  document_evidence_mark["Show evidence mark on Documents page (document-evidence-mark)"]
  deposit_settlement_screens["Add deduction and refund forms to lease page (deposit-settlement-screens)"]
  deposit_settlement_rules --> deposit_settlement_use_cases
  deposit_settlement_rules --> deposit_settlement_storage
  deposit_settlement_use_cases --> deposit_settlement_storage
  deposit_settlement_use_cases --> deposit_settlement_commands
  deposit_settlement_storage --> deposit_settlement_commands
  deposit_settlement_commands --> document_evidence_browse
  document_evidence_browse --> document_evidence_mark
  deposit_settlement_commands --> deposit_settlement_screens
  document_evidence_mark --> deposit_settlement_screens
```

### Phase 1 — Add deductions and refunds to deposit account

Technical ID: `deposit-settlement-rules` · Billing · domain · medium

**Goal** — The DepositAccount in rentbook-core can hold Deductions, Refunds and the reversals that undo them, and works out Held and Still to come correctly with all of them. Result: A tested DepositAccount that records and undoes Deductions and Refunds without Held ever falling below zero.

**Why** — The deposit account (the append-only record of deposit money held for one lease) knows only money received and the undo of such a record. Before anything can be kept or paid back at move-out, the account itself must guarantee that Held never falls below zero and that each record is undone at most once. Nothing can create the new records yet, so the vault store refuses to save them until its tables exist.

**Changes**
- Add four DepositEntry variants: Deduction, Refund, Deduction reversal and Refund reversal. A Deduction has a kind, amount, date and optional note; a Refund has an amount, the date paid back and an optional note.
- Make the Deduction kind UnpaidRent, Damage, Cleaning or Other. Only UnpaidRent carries a ledger entry id, the LedgerEntryId of its paired Deposit Transfer, so the pair cannot be missing or put on another kind.
- Drop Copy from DepositEntry and DepositLine, because a note is text, and fix the code that relied on it.
- Compute Held as Holds minus Deductions minus Refunds, leaving out every undone record. Refuse any new Deduction or Refund larger than Held (INV-B6).
- Compute Still to come as Agreed deposit minus the Holds not reversed, so money kept or refunded never looks unreceived and does not reopen room for new Holds (INV-B15).
- Enforce INV-B24: a Deduction or Refund has an amount above zero in the account's currency.
- Enforce INV-B25: a Deduction or Refund is undone once by an appended reversal, the original stays listed, and a reversal is never undone.
- Make reverse_hold refuse an entry that is not a Hold, and refuse when Held would fall below zero. Expose one can-be-undone check on the account that both the refusals and the later screen flag use.
- Extend DepositAccount::restore to check the new entries' ids, currency, amounts and reversal targets, and that Held is never below zero after any entry. Do not check lease status, dates against today, or evidence there, so a stored account always opens.
- Add the matching DepositLine variants to the core view and handle them in the command result mapping in commands/billing.rs. The result gains its new fields in the commands phase; no command can produce these lines before then.
- Add a DepositError variant for each new refusal with a fixed, id-free message in src-tauri/src/error.rs, reusing the Domain and Validation kinds, and extend the test that checks the messages hold no digits.
- Make deposit_repository.rs return a storage error when asked to save any of the new entries, and test that nothing is written.
- Add Deduction, Refund and undo operations to the property test, asserting that Held is never below zero and that Still to come equals the agreed deposit minus unreversed Holds.
- Add named inv_b6_, inv_b15_, inv_b24_ and inv_b25_ tests, putting the new domain tests in deposit_settlement_tests.rs.
- Update Held and Still to come in GLOSSARY.md, add Refund and the undo of a Deduction or Refund, and write the new invariants into the spec's DepositAccount section.

**Files / areas**
- crates/rentbook-core/src/billing/domain/deposit_account.rs
- crates/rentbook-core/src/billing/domain/deposit_settlement_tests.rs (new)
- crates/rentbook-core/src/billing/domain/errors.rs
- crates/rentbook-core/src/billing/domain/mod.rs
- crates/rentbook-core/src/billing/application/deposit_account.rs
- crates/rentbook-core/tests/deposit_account_properties.rs
- crates/rentbook-store/src/deposit_repository.rs
- src-tauri/src/commands/billing.rs
- src-tauri/src/error.rs
- docs/Rentbook — Personal Lease & Rent Manager.md
- GLOSSARY.md
- crates/rentbook-store/tests/deposit_repository.rs (holds the store tests; needs the refused-save test)
- crates/rentbook-core/src/application/contract_deposits.rs (only if removing Copy breaks it)

**How to verify**
- **Held and Still to come at their limits:** Tests named inv_b6_... accept a Deduction and a Refund of exactly Held, refuse each at one minor unit more, and check that the refused call leaves the entry list unchanged.
- **Undo accepts only the right record, once:** reverse_hold called with the id of a Deduction, a Refund or either new reversal returns an error and adds nothing. Today it refuses by kind only a DepositHoldReversal.
- **Restore rejects broken histories and opens valid ones:** Tests reject each of: a Deduction placed before the Hold that funds it, even when the final total is positive; a reversal naming the wrong kind of entry; a second reversal; a foreign currency; a zero amount.
- **Ledger reference only on unpaid rent, in a pure domain:** The UnpaidRent variant holds a LedgerEntryId directly. No Option<LedgerEntryId> exists on a Deduction and no runtime check is needed for the pairing.
- **Store refuses the new entries without a partial write:** A test in crates/rentbook-store/tests/deposit_repository.rs covers a Deduction, a Refund and both reversals, and gets DepositAccountRepositoryError::Storage each time.

**Done when** — A tested DepositAccount that records and undoes Deductions and Refunds without Held ever falling below zero. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Uses**
- DepositAccount, its Hold rules and restore in crates/rentbook-core/src/billing/domain/deposit_account.rs
- LedgerEntryId in the rentbook-core shared module, as the reference to a paired Deposit Transfer
- The confirmed formulas for Held and Still to come in the task analysis

**Guards**
- g1: No command is added; commands/billing.rs only handles the new line kinds, so the registrations and the count of 76 stay as they are.
- g2: No command name, argument or ErrorKind changes, so contract.ts needs no edit.
- g3: No new type or field name contains path, dir or folder.
- g6: No migration is added; the store test file gains only a refused-save test, and the schema stays at version 16.
- g10: The account stays append-only: undo appends a reversal and no entry is edited or removed. LeaseLedger is not changed.
- g11: The domain takes plain values and imports nothing from Leasing; no SQL is added.
- g12: Tests named inv_b6_, inv_b15_, inv_b24_ and inv_b25_ cover the new and widened invariants.
- g13: The store refuses the new entries explicitly and gains no kind text; the fixed texts come with the migration.
- g15: Each new refusal has a fixed message with no ids or digits, checked by the existing test.
- g16: Dates arrive as parameters; the domain reads no clock.
- g17: Every exhaustive match in rentbook-store and src-tauri is updated here, so fmt, clippy and all workspace tests pass.
- g21: No plugin or dependency is added.
- g24: Names follow GLOSSARY.md, which gains Refund and the corrected Held and Still to come in this phase.
- g25: The superseding decision lines for Deduction, INV-B7 and INV-B8 are recorded by the orchestrator before building.

**Rollback** — Revert the code. No command can create the new entries and the store refuses them, so no vault holds any.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Held and Still to come at their limits (`held-and-still-to-come-boundaries`) | Every operation keeps Held at or above zero, and money kept or refunded never counts as unreceived. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Tests named inv_b6_... accept a Deduction and a Refund of exactly Held, refuse each at one minor unit more, and check that the refused call leaves the entry list unchanged.<br>A test holds 500,000, deducts 300,000 and tries to undo the Hold: refused. After the Deduction is undone, the same undo succeeds.<br>An inv_b15_ test on a fully received and fully refunded deposit gives Still to come 0 and refuses a new Hold of 1.<br>The property test in crates/rentbook-core/tests/deposit_account_properties.rs generates Deductions, Refunds and their undos, and compares Still to come with the agreed amount minus Holds not reversed. Its present check, AGREED - held, is gone.<br>The Still to come entry in GLOSSARY.md no longer says 'Agreed deposit minus Held'. | Only recording checks Held, so undoing a Hold after a Deduction drives Held negative.<br>Still to come is still computed from held(), so a refunded deposit looks unpaid and accepts a second Hold.<br>The property test rarely reaches a successful Deduction because its amounts are drawn far above Held. | 8 |
| Undo accepts only the right record, once (`undo-hits-only-its-own-kind`) | Each undo operation accepts only a live record of the kind it is for, and the can-be-undone check always agrees with what undo really does. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | reverse_hold called with the id of a Deduction, a Refund or either new reversal returns an error and adds nothing. Today it refuses by kind only a DepositHoldReversal.<br>The Deduction/Refund undo called with a Hold, any reversal, an unknown id or an already undone record returns an error and adds nothing.<br>One test walks a mixed account and checks, entry by entry, that the can-be-undone answer is true exactly when undoing a clone succeeds, including a Hold whose undo would take Held below zero.<br>After an undo the original entry is unchanged at its position and the reversal is the last entry, dated as passed in. | reverse_hold still tests only for a Hold reversal, so passing a Deduction id appends a Hold reversal that points to a Deduction.<br>The can-be-undone check looks only at 'already reversed' and says yes for a Hold whose money was already refunded. | 8 |
| Restore rejects broken histories and opens valid ones (`restore-checks-without-locking-out`) | DepositAccount::restore rejects a history that could never have been recorded and never rejects one because of today's date, lease status, evidence or the agreed cap. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Tests reject each of: a Deduction placed before the Hold that funds it, even when the final total is positive; a reversal naming the wrong kind of entry; a second reversal; a foreign currency; a zero amount.<br>A test restores Holds above the agreed deposit followed by a Refund, as restore already allows Holds above the cap today.<br>restore takes no date, lease status or evidence argument, and its comment says which rules are left to recording.<br>The property test restores the account after every operation and gets an equal account. | Held is checked only once at the end, as today, so a history that dips below zero halfway is accepted.<br>The not-after-today check is put in restore, so a wrong computer clock makes the stored account fail to open. | 7 |
| Ledger reference only on unpaid rent, in a pure domain (`pair-reference-in-the-type`) | The Rust types make it impossible to build an UnpaidRent Deduction without its ledger entry id, or another kind with one, and the domain stays free of outer layers. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | The UnpaidRent variant holds a LedgerEntryId directly. No Option<LedgerEntryId> exists on a Deduction and no runtime check is needed for the pairing.<br>deposit_account.rs in billing/domain imports only from the standard library, time, the shared module and its own domain errors; it does not read a clock, a Lease or a Document.<br>The note is stored on Deduction and Refund as optional text, and the domain does not mention its evidence Documents. | A flat struct with kind plus Option<LedgerEntryId> compiles, and only a comment says when the id must be set.<br>The domain takes a LeaseStatus to check settlement, pulling Leasing into Billing's domain. | 7 |
| Store refuses the new entries without a partial write (`store-refuses-whole-save`) | Until tables exist, saving an account with any new entry fails and leaves every stored row as it was. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A test in crates/rentbook-store/tests/deposit_repository.rs covers a Deduction, a Refund and both reversals, and gets DepositAccountRepositoryError::Storage each time.<br>One case saves an account holding a new Hold followed by a new Refund: afterwards the table holds neither row.<br>Rows stored before the refused save compare equal after it.<br>The mapping to command results shows each new line under its own kind text; no catch-all arm labels it as a Hold or Hold reversal. | The error is returned from the insert loop but the test only tries a lone Refund, so a Hold written before it is never checked.<br>todo!() or unreachable!() is used, so the store panics instead of returning an error. | 8 |

Most likely miss: Undoing a Hold after a Deduction is the likely miss: put the 'Held stays at or above zero' check in one can-be-undone function and make every undo call it.

</details>

### Phase 2 — Add deposit settlement use cases

Technical ID: `deposit-settlement-use-cases` · Billing · application · medium

**Goal** — rentbook-core can record a Deduction, record a Refund and undo either for an ended lease, keeping the deposit account, the rent ledger and the evidence in step inside one transaction. Result: A set of tested settlement use cases in rentbook-core that keep Held, the rent ledger and evidence consistent, and store nothing when they refuse.

**Why** — Settling a deposit depends on more than the deposit account: the lease must be over, unpaid rent must be paid down in the rent ledger, and damage or cleaning must be proven by a stored Document. This phase puts those rules in the core library, where they can be tested without the app or a database. Until the next phase adds the tables, the vault store answers the new evidence calls with an error, and no command reaches them.

**Changes**
- Add one field to DepositTerms saying from when settlement is allowed: never (Draft, Signed, Active, Renewed), at once (Cancelled), or from the actual move-out date (every other ended lease). Billing never sees the end reason.
- Add one unit-of-work accessor lending deposits, ledgers and tracking for writing plus leases and documents, and implement it in the in-memory and SQLite transactions.
- Add methods to DepositAccountRepository to store a Deduction's evidence, list it, find the Deductions a Document proves, list in one call every Document that is evidence for a live (not undone) Deduction on any lease, and drop a deleted Document's evidence. Evidence is kept apart from the append-only entry.
- Implement those methods in memory and in the two test doubles. In the SQLite store return a storage error for now, the list of live evidence included; nothing calls that list until document-evidence-browse.
- Add record_deduction. It checks in order: the lease exists, settlement is allowed today (INV-B26), the note has at most 2000 characters, the amount is positive and within Held. The Deduction's date is a required argument typed by the landlord, refused when it is after today or before the move-out date (INV-B27). A Cancelled lease has no move-out date, so only the not-after-today limit applies.
- For an UnpaidRent Deduction, get the ledger through open_ledger, call post_deposit_transfer unchanged with the same amount and the Deduction's typed date, keep the returned entry id on the Deduction, and save the ledger, tracking and deposit account in the same run (INV-B8). Refuse any evidence given with it instead of ignoring it.
- For Damage, Cleaning and Other, require at least one evidence Document and check that each one is stored (INV-B7), refusing a missing one with DocumentNotFound. Leave the ledger untouched.
- Add record_refund with the same settlement, note and Held checks. Check the date paid back with the same INV-B27 check as a Deduction's date, so both follow one rule.
- Add one undo use case for a Deduction or a Refund, dated today and never by a typed date. For an UnpaidRent Deduction call LeaseLedger::reverse on its paired entry in the same run, and leave EntryKind::can_be_undone as it is.
- Add document_removal.rs with single and bulk Document deletion that also drops the Documents' evidence, then refuses the whole run if a live Damage, Cleaning or Other Deduction has none left (INV-B28). Commands switch to it in the commands phase.
- Give the deposit view a can-settle flag, a can-undo flag per line and each Deduction's evidence ids. Pass today to deposit_view and update its callers in commands/billing.rs and deposit_migration.rs. Read evidence only for Deduction lines, so the existing deposit commands never reach the unfinished store methods.
- Add the new DepositError variants with fixed, id-free messages in src-tauri/src/error.rs.
- Test a move-out date in the future, equal to today and in the past, plus Draft, Signed, Active, holdover, Renewed and Cancelled leases.
- Test the date of a Deduction and of a Refund: after today and before the move-out date refused with nothing stored, both limits themselves accepted, and any date up to today accepted on a Cancelled lease. Test that a December date entered in January is kept, and that the paired Deposit Transfer has that same date.
- Test an UnpaidRent Deduction with a Pending opening balance, above Outstanding, with no open charge, dated before the ledger's opening balance (which the ledger already refuses), on a Cancelled lease, and when the second save fails. Each refusal must store nothing.
- Test undoing an UnpaidRent Deduction after a payment or a rent charge was undone in between, and removing two evidence Documents of one Deduction together.
- Correct INV-B8 in the spec so only an UnpaidRent Deduction writes a Deposit Transfer, with the Deduction's date, write INV-B27 there for Deductions and Refunds alike, note that the Annual Report must later read the other Deductions from the deposit account, and update Deduction and add Evidence in GLOSSARY.md.

**Files / areas**
- crates/rentbook-core/src/leasing/application/lease_terms_query.rs
- crates/rentbook-core/src/leasing/application/mod.rs
- crates/rentbook-core/src/billing/application/deposit_settlement.rs (new)
- crates/rentbook-core/src/billing/application/deposit_account.rs
- crates/rentbook-core/src/billing/application/lease_account.rs
- crates/rentbook-core/src/billing/application/ports.rs
- crates/rentbook-core/src/billing/application/mod.rs
- crates/rentbook-core/src/billing/domain/errors.rs
- crates/rentbook-core/src/application/document_removal.rs (new)
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/broken_storage.rs
- crates/rentbook-core/src/application/mod.rs
- crates/rentbook-store/src/unit_of_work.rs
- crates/rentbook-store/src/deposit_repository.rs
- crates/rentbook-store/tests/deposit_migration.rs
- src-tauri/src/commands/billing.rs
- src-tauri/src/error.rs
- docs/Rentbook — Personal Lease & Rent Manager.md
- GLOSSARY.md

**How to verify**
- **When settlement is allowed and which dates are valid:** inv_b26_ tests run both record_deduction and record_refund on Draft, Signed, Active, holdover, Renewed, Cancelled and otherwise ended leases, with the move-out date tomorrow, today and yesterday. Draft, Signed, Active, holdover, Renewed and 'tomorrow' are refused.
- **Unpaid-rent Deduction and its transfer succeed or fail together:** An inv_b8_ test checks one new DepositTransfer with the Deduction's amount and typed date, its id kept on the Deduction, and the oldest open charge paid first.
- **Undo restores both sides after other corrections:** Tests undo an UnpaidRent Deduction after a payment was undone in between, and again after a rent charge was undone. Each asserts the resulting open charges, Credit and Held as exact amounts.
- **Evidence required on entry and protected on deletion:** inv_b7_ tests refuse each of the three kinds with no Documents and with one existing plus one missing Document; the missing one gives DocumentNotFound.
- **Rules sit in the right layer and existing reads keep working:** grep -rn 'EndReason' crates/rentbook-core/src/billing prints nothing.

**Done when** — A set of tested settlement use cases in rentbook-core that keep Held, the rent ledger and evidence consistent, and store nothing when they refuse. Every check under *How to verify* passes its bar.

**Depends on** — Phase 1 (Add deductions and refunds to deposit account)

**Uses**
- The Deduction, Refund and reversal rules of DepositAccount from deposit-settlement-rules
- open_ledger in lease_account.rs, and LeaseLedger::post_deposit_transfer and LeaseLedger::reverse, all used unchanged
- delete_document and bulk_delete_documents in crates/rentbook-core/src/documents/application/use_cases.rs, wrapped by the evidence check
- expense_removal.rs in crates/rentbook-core/src/application as the pattern for a use case spanning two contexts

**Guards**
- g1: No command is added; the existing deposit commands only pass today to the changed view function.
- g2: No command name, argument or ErrorKind changes, so contract.ts needs no edit.
- g3: No new name contains path, dir or folder.
- g6: The schema stays at version 16; deposit_migration.rs changes only its deposit_view call.
- g10: The paired Deposit Transfer is posted and reversed through LeaseLedger; no ledger or deposit entry is edited or removed.
- g11: Billing learns when settlement is allowed only through LeaseTermsQuery, the use case spanning Documents and Billing lives in rentbook-core/src/application, and no SQL is added.
- g12: Tests named inv_b7_, inv_b8_, inv_b26_, inv_b27_ and inv_b28_ cover the new and first-built invariants.
- g13: The store gains only explicit refusals and the accessor; no row mapping changes.
- g15: New refusals have fixed messages with no ids or digits, checked by test.
- g16: Every use case takes today as a parameter from the injected Clock; the typed dates of a Deduction and a Refund arrive as parameters and are only compared with it.
- g17: Both unit-of-work implementations, both test doubles and all callers change together, so the workspace compiles and all tests pass.
- g21: No plugin or dependency is added.
- g24: Names use Deduction, Refund, Evidence and Deposit Transfer, defined in GLOSSARY.md by the end of this phase.
- g25: The confirmed answers on evidence, dates and the ledger pairing are recorded as decision lines by the orchestrator before building.

**Rollback** — Revert the code. No command calls the new use cases, so no vault is affected.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| When settlement is allowed and which dates are valid (`settlement-window-and-dates`) | A Deduction or Refund is accepted only in the confirmed window, with a typed date inside its limits, and the same rule serves both. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | inv_b26_ tests run both record_deduction and record_refund on Draft, Signed, Active, holdover, Renewed, Cancelled and otherwise ended leases, with the move-out date tomorrow, today and yesterday. Draft, Signed, Active, holdover, Renewed and 'tomorrow' are refused.<br>inv_b27_ tests accept a date equal to the move-out date and one equal to today, and refuse the day before move-out and the day after today.<br>On a Cancelled lease any date up to today is accepted and tomorrow is refused.<br>A December date entered in January is stored as the December date.<br>After every refusal the test compares the deposit account, ledger, tracking and evidence with their values before the call. | The existing ended flag is used; it is also true for Renewed and Cancelled leases and for a move-out date still in the future.<br>The typed date is checked but 'today has reached the move-out date' is not, so the wrong reason hides a missing rule.<br>A Cancelled lease has no move-out date and is treated as never allowed. | 8 |
| Unpaid-rent Deduction and its transfer succeed or fail together (`unpaid-rent-pair-is-atomic`) | An UnpaidRent Deduction writes exactly one Deposit Transfer of the same amount and date in the same run; the other kinds never touch the ledger. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | An inv_b8_ test checks one new DepositTransfer with the Deduction's amount and typed date, its id kept on the Deduction, and the oldest open charge paid first.<br>With a Pending opening balance, that balance is written first and its tracking record removed in the same run.<br>Tests refuse: more than Outstanding, no open charge, a date before the opening balance, a Cancelled lease, and evidence supplied with UnpaidRent. Each leaves all four stores as before.<br>A test makes the second save fail and finds neither the ledger entry nor the Deduction stored, and the Pending opening balance still pending.<br>Recording Damage, Cleaning and Other leaves the ledger and Arrears results equal to those before. | The ledger is read directly from its repository, so a lease with a Pending opening balance is refused as having no open charge.<br>Today is passed to the transfer while the Deduction keeps the typed date.<br>Supplied evidence on UnpaidRent is silently dropped. | 8 |
| Undo restores both sides after other corrections (`undo-after-other-corrections`) | Undoing a Deduction or Refund makes its money held again and, for UnpaidRent, reverses exactly the paired ledger entry whatever happened in between. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Tests undo an UnpaidRent Deduction after a payment was undone in between, and again after a rent charge was undone. Each asserts the resulting open charges, Credit and Held as exact amounts.<br>With two UnpaidRent Deductions of the same amount and date, undoing the first reverses the first one's transfer, not the second's.<br>A second undo, an undo of a Hold through this use case and an undo of a reversal are refused with nothing stored.<br>Both the deposit reversal and the ledger Reversal are dated today, and a failing second save leaves neither.<br>EntryKind::can_be_undone still answers false for DepositTransfer. | The paired entry is looked up by amount and date, so the wrong one of two equal transfers is reversed.<br>Undo is routed through the Ledger's own undo use case, which refuses a DepositTransfer. | 8 |
| Evidence required on entry and protected on deletion (`evidence-checked-as-a-set`) | Damage, Cleaning and Other need stored evidence, and deletion is judged on what remains after the whole request, not Document by Document. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | inv_b7_ tests refuse each of the three kinds with no Documents and with one existing plus one missing Document; the missing one gives DocumentNotFound.<br>The same Document id sent twice counts as one piece of evidence.<br>inv_b28_ tests: with two evidence Documents, deleting either one alone works, and deleting both in one request is refused with both still stored.<br>A bulk request mixing an unrelated Document with the last evidence deletes nothing.<br>After the Deduction is undone the same deletion succeeds, and a Document that backs two Deductions stays protected until both are undone. | Each id is checked against the state before the request, so deleting two evidence Documents together passes both checks.<br>Evidence of undone Deductions still blocks deletion. | 8 |
| Rules sit in the right layer and existing reads keep working (`contexts-stay-apart`) | Billing learns about leases only through the read port, cross-context deletion lives in the shared application layer, and current deposit commands do not reach the unfinished store methods. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | grep -rn 'EndReason' crates/rentbook-core/src/billing prints nothing.<br>document_removal.rs is in crates/rentbook-core/src/application, and grep -rn 'billing' crates/rentbook-core/src/documents shows no import of Billing.<br>cargo test -p rentbook-app --locked --test deposit_commands passes without a changed assertion, although the SQLite evidence methods still return an error.<br>No evidence method has a default body in the trait that returns an empty list or Ok; the SQLite versions return a Storage error. | DepositTerms exposes the end reason and Billing decides about Renewed itself.<br>The deposit view reads evidence for every lease, so opening any lease's deposit fails until the next phase. | 7 |

Most likely miss: Evidence removal most likely fails when two evidence Documents go in one request: delete all of them first, then check every affected live Deduction, and let the transaction roll back.

</details>

### Phase 3 — Add vault storage for deductions and evidence

Technical ID: `deposit-settlement-storage` · Billing · infrastructure · medium

**Goal** — The encrypted vault stores and reads back Deductions, Refunds, their reversals and evidence, and an existing schema 16 vault upgrades with nothing lost. Result: A schema 17 vault store that passes the same settlement contract tests as the in-memory store and upgrades a schema 16 vault unchanged.

**Why** — The core rules work only in memory until the database has columns and a table for them. This phase changes the landlord's only copy of the money records, so it stands alone, with an upgrade test from the previous schema and one shared set of tests run against both the in-memory and the real store.

**Changes**
- Add migration 0017. It adds nullable columns for the Deduction kind, the note and the paired ledger entry id to billing_deposit_entry, and creates an evidence table keyed by lease_id, entry_id and document_id with an index on document_id.
- Append the migration to the MIGRATIONS array, changing its length from 15 to 16, and edit no earlier migration.
- Map the four new entry kinds and the four Deduction kinds to fixed stored texts in mapping/billing.rs.
- Export the Deduction kind mapper from crates/rentbook-store/src/mapping/mod.rs, which re-exports the billing mappers.
- Read and write the new columns in deposit_repository.rs, replacing the save refusal added earlier. Treat a row whose filled columns do not fit its kind as malformed.
- Replace the temporary errors in the SQLite evidence methods with real queries that run inside the caller's transaction. List all live evidence with one query that joins the evidence table to billing_deposit_entry and leaves out entries a reversal names, so no deposit account is loaded.
- Add contract_deposit_settlement.rs, seeded with an ended lease that has unpaid charges, and list its cases in the unit_of_work_contract! macro so both stores run them.
- Cover in the contract: each Deduction kind and a Refund read back after commit with their typed dates, earlier than the day they were recorded; an UnpaidRent Deduction and its undo saved with the ledger; and a failure after the first save leaving both unchanged.
- Cover in the contract: deleting the last evidence of a live Deduction refused, singly and in bulk; the same deletion allowed after the undo; and a new Document that reuses a deleted id never appearing as evidence.
- Cover in the contract: unlinking a Document, singly or in bulk, leaves its evidence in place.
- Cover in the contract: the list of live evidence spans several leases, names a Document proving two Deductions once, keeps it while one of the two is live, drops it once both are undone, and sees evidence staged in the same run.
- Add an upgrade test from schema 16 that inserts Holds, a Hold reversal, ledger entries and Documents with raw SQL, and checks that all of them read back unchanged.
- Raise the latest-version pins from 16 to 17 in the six test files that hold them. Make notice_days_migration.rs separate the notice migration's own version from the latest one.

**Files / areas**
- crates/rentbook-store/src/migrations/0017_billing_deposit_settlement.sql (new)
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/src/deposit_repository.rs
- crates/rentbook-store/src/mapping/billing.rs
- crates/rentbook-store/tests/deposit_settlement_migration.rs (new)
- crates/rentbook-store/tests/deposit_repository.rs
- crates/rentbook-store/tests/deposit_migration.rs
- crates/rentbook-store/tests/vendor_migration.rs
- crates/rentbook-store/tests/category_migration.rs
- crates/rentbook-store/tests/expense_migration.rs
- crates/rentbook-store/tests/lease_repository.rs
- crates/rentbook-store/tests/ledger_repository.rs
- crates/rentbook-store/tests/notice_days_migration.rs
- crates/rentbook-core/src/application/contract_deposit_settlement.rs (new)
- crates/rentbook-core/src/application/contract.rs
- crates/rentbook-core/src/application/mod.rs
- crates/rentbook-store/src/mapping/mod.rs (re-exports the billing mappers and defines MappingError; the Deduction kind mapper must be exported here)

**How to verify**
- **Upgrade keeps every old record:** The upgrade test creates its vault with migrations only up to 16 and checks version 16 before inserting rows with raw SQL.
- **Each stored row reads back exactly or is refused:** A test saves all four Deduction kinds, a Refund and both reversals, with and without a note, relocks the vault and compares whole accounts.
- **In-memory and SQLite stores pass the same settlement cases:** Every public case function in contract_deposit_settlement.rs is named in unit_of_work_contract!, and cargo test lists it once for the in-memory store and once for SQLite.
- **Live evidence is matched per lease and per entry:** A contract case gives two leases a Deduction with the same entry number, undoes one, and still finds the other lease's evidence live.
- **Evidence rows neither vanish early nor outlive their Document:** A contract case deletes the Document with the highest id, stores another that receives the same id, and finds that it is no Deduction's evidence. SQLite hands out MAX(id) plus one, so ids do come back.

**Done when** — A schema 17 vault store that passes the same settlement contract tests as the in-memory store and upgrades a schema 16 vault unchanged. Every check under *How to verify* passes its bar.

**Depends on** — Phase 1 (Add deductions and refunds to deposit account), Phase 2 (Add deposit settlement use cases)

**Uses**
- The new DepositEntry variants from deposit-settlement-rules
- The evidence methods on DepositAccountRepository, the settlement use cases and document_removal.rs from deposit-settlement-use-cases
- The add-column pattern of 0016_lease_notice_days.sql and the upgrade test in deposit_migration.rs
- The shared unit_of_work_contract! test suite in crates/rentbook-core/src/application/contract.rs

**Guards**
- g3: The core changes are test-support modules; no new name contains path, dir or folder.
- g6: The six pinned version lists and constants go from 16 to 17 here, and notice_days_migration.rs, which the guard does not list, is corrected too.
- g7: 0017 is a new file plus an array bump, no applied migration is edited, and an upgrade test starts from a schema 16 vault.
- g10: Saves still only append deposit entries. Evidence rows live in their own table, so removing one with its Document changes no entry.
- g11: All SQL stays inside rentbook-store.
- g12: Contract cases for the evidence, pairing and Held rules carry their inv_b6_, inv_b7_, inv_b8_ and inv_b28_ names.
- g13: Entry kinds and Deduction kinds are stored through fixed match strings, never Display or to_string.
- g16: Stored dates come from the entries; the store reads no clock.
- g17: The migration, mapping, version pins and contract cases change together, so the full gate passes.
- g24: The new table and columns use the GLOSSARY.md words Deduction and Evidence.

**Rollback** — Before any real vault is opened with this version, revert the code. Afterwards a schema 17 vault cannot be opened by an older build, so rolling back means restoring a copy of the vault folder made before the first unlock. Ask the user to make that copy; an agent never touches the folder.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Upgrade keeps every old record (`schema-16-upgrade-loses-nothing`) | Opening a populated schema 16 vault adds the new storage and changes no existing value. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | The upgrade test creates its vault with migrations only up to 16 and checks version 16 before inserting rows with raw SQL.<br>It seeds a live Hold, a reversed Hold with its reversal, ledger entries with allocations, and Documents with and without Links.<br>After unlock the version is 17, and the old columns of billing_deposit_entry, the ledgers and the Documents equal copies taken before the upgrade; new columns are NULL and the evidence table is empty.<br>The upgraded account accepts a Deduction, and it is still there after lock and unlock.<br>git diff --stat over crates/rentbook-store/src/migrations shows only 0017_billing_deposit_settlement.sql and mod.rs. | The old vault is created with all migrations, so the test never upgrades anything.<br>Rows are inserted through the new repository code, which already needs the new columns.<br>Only Held is compared, so a changed date or lost reversal target goes unseen. | 8 |
| Each stored row reads back exactly or is refused (`row-shape-round-trip`) | Every entry and Deduction kind survives a relock unchanged, and a row whose columns do not fit its kind never loads as something else. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A test saves all four Deduction kinds, a Refund and both reversals, with and without a note, relocks the vault and compares whole accounts.<br>Raw-row tests refuse: UnpaidRent without a ledger entry id, Damage with one, a Deduction without a kind, a Hold with a note, a Refund with a Deduction kind, and an unknown kind text.<br>Mapping tests list each new stored text literally and check it in both directions, beside the existing DEPOSIT_HOLD and DEPOSIT_HOLD_REVERSAL.<br>Saving the same account twice adds no row, and an account that changes a stored note or paired id is refused. | The match on columns uses a wildcard for the new ones, so a Hold row with a stray note loads silently.<br>The old five-column raw insert is the only malformed-row test, so the new columns are never tested wrong. | 8 |
| In-memory and SQLite stores pass the same settlement cases (`both-stores-run-one-contract`) | Settlement, undo and rollback behave the same on both stores because one listed set of cases runs on both. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Every public case function in contract_deposit_settlement.rs is named in unit_of_work_contract!, and cargo test lists it once for the in-memory store and once for SQLite.<br>A case fails the run after the ledger was saved and then finds ledger, tracking, deposit account and evidence unchanged.<br>Another case records and undoes an UnpaidRent Deduction in separate runs, checking Held and open charges after each commit.<br>Deductions and Refunds in the cases have dates earlier than the day they are recorded, and those dates read back.<br>contract_deposit_settlement.rs contains no SQL and no rusqlite import. | A case is written but not added to the macro, so it never runs and only a dead-code hint shows it.<br>Dates typed and today are the same in every case, so storing the wrong one is not noticed. | 8 |
| Live evidence is matched per lease and per entry (`live-evidence-query-is-lease-scoped`) | Because entry numbers restart at 1 for every lease, evidence and reversals are matched by lease and entry together. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A contract case gives two leases a Deduction with the same entry number, undoes one, and still finds the other lease's evidence live.<br>A Document that proves two Deductions is listed once, stays while either is live, and goes when both are undone.<br>Evidence staged earlier in the same run is included.<br>The list is one SQL statement joining the evidence table to billing_deposit_entry on both lease_id and entry_id, with the same two columns used to look for reversals; no deposit account is loaded.<br>0017 keys the evidence table on lease_id, entry_id and document_id and indexes document_id. | The 'not reversed' subquery compares only entry numbers, so undoing entry 2 of one lease hides evidence of entry 2 on another.<br>The query starts from Documents and returns one row per Deduction, so a shared Document appears twice. | 8 |
| Evidence rows neither vanish early nor outlive their Document (`evidence-rows-follow-the-document`) | Evidence disappears only with a permitted deletion, and a new Document can never inherit it. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A contract case deletes the Document with the highest id, stores another that receives the same id, and finds that it is no Deduction's evidence. SQLite hands out MAX(id) plus one, so ids do come back.<br>Single and bulk unlink leave the evidence list unchanged, also when the Document has no Links left.<br>A refused single or bulk deletion leaves evidence rows and Documents exactly as before on both stores.<br>After an undo, deleting the Document removes its evidence rows while the Deduction and its reversal stay listed. | Leftover evidence rows remain for an undone Deduction, and the next uploaded Document takes the id and appears as proof.<br>Evidence rows are deleted before the refusal and the test never reads them afterwards. | 8 |

Most likely miss: The live-evidence query most likely ignores the lease when looking for reversals: match on lease_id and entry_id together and add the two-lease contract case.

</details>

### Phase 4 — Add deposit settlement commands

Technical ID: `deposit-settlement-commands` · Billing · interface · medium

**Goal** — The UI can record a Deduction, record a Refund and undo either, reads everything it needs to show them, and is refused with a clear message when deleting a Document would leave a Deduction without evidence. Result: A tested command interface through which the UI can settle a deposit and undo a settlement record without evidence ever being lost.

**Why** — Screens reach the core rules only through Tauri commands, the functions the desktop shell exposes to the UI. The check that protects evidence starts in the same phase as the first command that can create evidence, so there is never a version in which proof can be lost. It touches many files because each command must be registered, mirrored and counted in several places that the repo's tests compare.

**Changes**
- Add record_deposit_deduction(leaseId, kind, amount, deductedOn, note, documentIds), record_deposit_refund(leaseId, amount, paidOn, note) and reverse_deposit_settlement(leaseId, entryId), each a pub async fn using spawn_blocking with an _in function that returns the whole deposit view.
- Trim notes in the commands and store a blank one as no note. Parse deductedOn and paidOn as required dates, as record_deposit_hold does with receivedOn. Take today from the session's Clock for the limits on both dates and for the undo date.
- Register the three commands in build.rs, generate_handler! and capabilities, commit the generated permission files, and raise the three count pins from 76 to 79.
- Add canSettle to DepositViewDto, and canUndo, deductionKind, note and evidence (Document id and name) to DepositEntryDto. Read the evidence names from the document store in the same run as the view.
- Switch delete_document and delete_documents to the evidence-checking deletion in document_removal.rs. Keep removing files only after the commit, so a refusal leaves records and files in place.
- Stop exporting the unchecked delete use cases outside rentbook-core, so no later command can bypass the check.
- Reword the Rust message of NoOpenCharge so it fits a Deduction as well as a write-off, keeping its ErrorKind. The Arrears page keeps its own write-off wording. Update the pinned text in src-tauri/tests/write_off_commands.rs.
- Mirror the commands, argument keys and new fields in contract.ts, and update the typed deposit fixtures that would otherwise fail the typecheck.
- Add a check to contract.test.ts comparing the deposit view and entry fields with the Rust structs, as the Expense check does.
- Update the deposit struct literals and pinned JSON in tests/deposit_commands.rs.
- Add command tests that record every Deduction kind and a Refund, lock and unlock the test vault, read them back, undo them, and check Held and the rent ledger each time.
- Add command tests that a Deduction keeps its typed date, that its Deposit Transfer shows the same date in the Ledger, and that a missing, malformed, future or pre-move-out deductedOn is refused with nothing stored.
- Add command tests that deleting the last evidence is refused singly and in bulk with rows and files kept, that it works after the undo, and that settlement before the move-out date is refused.

**Files / areas**
- src-tauri/src/commands/billing.rs
- src-tauri/src/commands/documents.rs
- src-tauri/src/error.rs
- src-tauri/src/lib.rs
- src-tauri/build.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/record_deposit_deduction.toml (new, generated by the build)
- src-tauri/permissions/autogenerated/record_deposit_refund.toml (new, generated by the build)
- src-tauri/permissions/autogenerated/reverse_deposit_settlement.toml (new, generated by the build)
- src-tauri/tests/commands.rs
- src-tauri/tests/no_path_commands.rs
- src-tauri/tests/deposit_commands.rs
- src-tauri/tests/deposit_settlement_commands.rs (new)
- crates/rentbook-core/src/documents/application/mod.rs
- ui/src/ipc/contract.ts
- ui/src/ipc/contract.test.ts
- ui/src/screens/leaseFixture.ts
- ui/src/screens/DepositPanel.test.tsx
- ui/src/screens/RecordDepositForm.test.tsx
- src-tauri/tests/write_off_commands.rs (line 315 pins the NoOpenCharge message that this phase rewords)

**How to verify**
- **A refused deletion keeps rows and files:** Command tests try delete_document and delete_documents on the last evidence. After each refusal the Document is listed and its bytes can still be read.
- **Dates, notes and kinds are handled at the command edge:** For deductedOn and paidOn, tests send an empty and a malformed date and get Validation with 'enter each date as YYYY-MM-DD', as the deposit Hold command does today.
- **Settlement survives a relock and agrees with the Ledger:** A test records all four Deduction kinds and a partial Refund, locks and unlocks, and gets an equal deposit view from get_lease_deposit.
- **The deposit view gives the UI every flag and evidence name:** canSettle is false before the move-out date, on a Renewed and on an Active lease, and true on move-out day and on a Cancelled lease.
- **Shared refusals read correctly for deductions and write-offs:** The NoOpenCharge message in src-tauri/src/error.rs no longer says 'to write off', and its kind is still NoOpenCharge.

**Done when** — A tested command interface through which the UI can settle a deposit and undo a settlement record without evidence ever being lost. Every check under *How to verify* passes its bar.

**Depends on** — Phase 2 (Add deposit settlement use cases), Phase 3 (Add vault storage for deductions and evidence)

**Uses**
- The settlement use cases, the view flags and document_removal.rs from deposit-settlement-use-cases
- The schema 17 store from deposit-settlement-storage
- record_deposit_hold and reverse_deposit_hold in src-tauri/src/commands/billing.rs as the command pattern
- The Expense field check in ui/src/ipc/contract.test.ts as the pattern for the deposit field check

**Guards**
- g1: The three commands are pub async fns using spawn_blocking, listed in build.rs, generate_handler! and capabilities, with both pins in commands.rs raised to 79.
- g2: Command names, argument keys and new fields are mirrored in contract.ts here; no ErrorKind is added, so ERROR_KINDS keeps its order.
- g3: Documents are named by id and evidence by its stored name; no field contains path, dir or folder, and the pin in no_path_commands.rs becomes 79.
- g8: Rust sends every amount, date and flag; contract.ts only declares types and argument keys.
- g9: No screen offers an undo yet; the confirmed Yes / Cancel comes with the button in deposit-settlement-screens.
- g11: Commands call the core use cases through the unit of work, and no SQL is added.
- g12: The invariants already have their inv_ tests in the core; the command tests add no new invariant.
- g15: Messages are fixed texts without ids or digits, and the evidence refusal names neither the Document nor the Deduction.
- g16: Today comes from the session's injected Clock and is never sent by the UI; deductedOn and paidOn are the landlord's typed dates, checked against it in Rust.
- g17: Registrations, count pins and struct literals change together, so fmt, clippy and all tests pass.
- g18: The typed UI fixtures change with contract.ts, so typecheck, tests and build pass.
- g21: No plugin or dependency is added.
- g24: Command and field names use Deduction, Refund and Evidence; only test fixtures change under the screens folder.

**Rollback** — Revert the code and return the count pins to 76. No screen calls the commands yet, so no landlord data depends on them; the vault schema stays at 17.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| A refused deletion keeps rows and files (`evidence-refusal-keeps-files`) | Both delete commands use the evidence check, and a refusal changes neither the database nor the encrypted files. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Command tests try delete_document and delete_documents on the last evidence. After each refusal the Document is listed and its bytes can still be read.<br>A bulk request with one unrelated Document and the last evidence keeps both records and both files.<br>After reverse_deposit_settlement the same request succeeds and the files are gone.<br>The refusal message contains no digit, Document name or Deduction detail.<br>grep -rnE 'use_cases::(bulk_)?delete_documents?\b' src-tauri/src finds no call to the unchecked versions, and they are no longer exported by rentbook-core. | Only delete_document is switched; bulk delete still calls the old use case.<br>The test checks the list but not the stored bytes, so a file removed before the refusal goes unnoticed. | 8 |
| Dates, notes and kinds are handled at the command edge (`typed-input-boundaries`) | The commands turn typed text into domain values and refuse bad text, while the business limits stay in rentbook-core. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | For deductedOn and paidOn, tests send an empty and a malformed date and get Validation with 'enter each date as YYYY-MM-DD', as the deposit Hold command does today.<br>A future date and one before move-out are refused for both commands; the deposit view and Ledger are unchanged afterwards.<br>A note of spaces is returned as null; surrounding spaces are removed; 2000 non-ASCII characters are accepted and 2001 refused.<br>An unknown or differently cased Deduction kind is refused as Validation, not treated as Other.<br>The _in functions compare no date with today and check no lease status themselves; they pass today and the parsed values to the use case. | An unrecognised kind falls through to Other.<br>Length is checked before trimming or in bytes, so a valid Hebrew note is refused.<br>The rule is repeated in the command and drifts from the core one. | 7 |
| Settlement survives a relock and agrees with the Ledger (`settlement-round-trip`) | What the commands return is what is stored, and only unpaid rent changes rent figures. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A test records all four Deduction kinds and a partial Refund, locks and unlocks, and gets an equal deposit view from get_lease_deposit.<br>The Ledger shows one DepositTransfer per UnpaidRent Deduction with the typed date, and canUndo false on that line.<br>Damage, Cleaning, Other and Refund leave get_lease_ledger, get_arrears and get_overview_summary equal to the values before.<br>Undoing each record restores Held, and undoing UnpaidRent reopens the charge in the Ledger and Arrears.<br>Passing a Hold's id to reverse_deposit_settlement and a Deduction's id to reverse_deposit_hold is refused with nothing changed. | The view returned by the record command is asserted but never read again after unlocking.<br>Undo is tested only for Damage, so the ledger side is never checked through a command. | 8 |
| The deposit view gives the UI every flag and evidence name (`view-carries-rust-decisions`) | The result contains Rust's decisions and evidence names, and contract.ts cannot silently drift from it. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | canSettle is false before the move-out date, on a Renewed and on an Active lease, and true on move-out day and on a Cancelled lease.<br>canUndo is false for reversals, undone records and a Hold whose money was already kept or refunded.<br>Each evidence item holds the Document id and its current stored name; renaming the Document changes the name in the next view.<br>UnpaidRent, Refund and Hold lines return an empty evidence list, and only a Deduction has deductionKind.<br>A test in contract.test.ts compares both deposit types with DepositViewDto and DepositEntryDto in commands/billing.rs, and fails if a field is renamed on one side. | canUndo is derived in the mapping as 'not reversed', so a Hold that can no longer be undone offers Undo.<br>The contract check lists fields by hand in the test instead of reading the Rust struct. | 8 |
| Shared refusals read correctly for deductions and write-offs (`refusal-wording-fits-both-uses`) | Each refusal tells the landlord what is wrong in words that fit the action, with no id and no new error kind. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | The NoOpenCharge message in src-tauri/src/error.rs no longer says 'to write off', and its kind is still NoOpenCharge.<br>src-tauri/tests/write_off_commands.rs asserts the new shared text; the Arrears page still shows 'This lease has no unpaid charge to write off.'<br>Tests give the exact text for: more than Held, more than owed, settlement not allowed yet, missing evidence, a supplied Document that no longer exists, and an already undone record.<br>An unpaid-rent Deduction on a Cancelled lease does not tell the landlord to wait for the lease to start.<br>ERROR_KINDS in contract.ts is unchanged in this phase. | The message is changed but the write-off command test still pins the old text.<br>A Cancelled lease returns today's LeaseNotBilledYet text, 'the ledger can be changed once the lease has started', which is misleading there. | 7 |

Most likely miss: A shared message or struct change most likely leaves an old pinned test behind: update write_off_commands.rs and the deposit fixtures, then run the whole workspace test.

</details>

### Phase 5 — Keep evidence out of the Unlinked list

Technical ID: `document-evidence-browse` · Documents · interface · medium

**Goal** — The browse_documents command says which listed Documents are evidence for a live Deduction, and never lists or counts such a Document as Unlinked. Result: A browse_documents result, proven on both stores, that names live evidence and never calls it Unlinked.

**Why** — Evidence is stored apart from ordinary Links, so the Documents page would list a needed proof as Unlinked and invite the landlord to delete it. Documents may not import Billing, so the two are combined in the shared application layer, and the documents SQL stays as it is. The visible mark follows in the next phase.

**Changes**
- Add document_browse.rs with a use case that takes the unit-of-work transaction and a DocumentQuery. It reads the live evidence once through DepositAccountRepository, calls the existing browse_documents, and returns the adjusted DocumentBrowse with the ids of the listed Documents that are live evidence.
- For the All choice, leave the list as it is. For Unlinked, run the browse as asked, so Unlinked together with a record is still refused, then drop every live evidence Document from the list.
- For Linked, run the browse with All and keep the Documents that have a Link or are live evidence. Every Document is then in exactly one of Linked and Unlinked, and evidence without Links is found under All, Linked, the search and the type filter. A ticked record still lists only Documents linked to it.
- Lower the Unlinked count by the live evidence Documents that have no Link, found with one all_links read. The count still ignores the search and every filter. Leave the total, type and record counts unchanged.
- Call the new use case from browse_documents_in and add evidenceIds to BrowseDocumentsDto. Keep DocumentDto unchanged, because the other commands that return it do not read evidence. Add no command.
- Mirror evidenceIds in contract.ts and in the typed browse fixtures of the six screen test files that hold them.
- Leave DocumentFilterBar as it is: its three choices and the Unlinked number already come from the browse result.
- Add contract cases named inv_d23_ that both stores run: evidence without Links under All, Linked and Unlinked; evidence with Links; the Unlinked count equal to what Unlinked lists; and a search, a type and a ticked record combined with evidence.
- Cover in the same cases that undoing the Deduction makes a Document without Links Unlinked again, and that one proving two Deductions stays marked until both are undone.
- Add command tests for evidenceIds, the list and the count before and after an undo. Add evidenceIds to the pinned browse keys in documents_commands.rs.
- Update Unlinked document in GLOSSARY.md to a Document with no Links that is not evidence for a live Deduction.

**Files / areas**
- crates/rentbook-core/src/application/document_browse.rs (new)
- crates/rentbook-core/src/application/mod.rs
- crates/rentbook-core/src/application/contract_deposit_settlement.rs
- crates/rentbook-core/src/application/contract.rs
- src-tauri/src/commands/documents.rs
- src-tauri/tests/documents_commands.rs
- src-tauri/tests/deposit_settlement_commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/DocumentsScreen.test.tsx
- ui/src/screens/DocumentsScreen.selection.test.tsx
- ui/src/screens/DocumentsScreen.upload.test.tsx
- ui/src/screens/DocumentsPanel.test.tsx
- ui/src/screens/PreviewWindow.test.tsx
- ui/src/screens/ShellScreen.test.tsx
- GLOSSARY.md

**How to verify**
- **Linked and Unlinked split the Documents exactly:** An inv_d23_ contract case stores four Documents: Links only, evidence only, both, and neither. Linked lists the first three, Unlinked only the last, All lists four; the case runs on both stores.
- **The Unlinked number equals the Unlinked list:** A contract case checks the count against the list with evidence that has Links, evidence without Links and one Document proving two Deductions.
- **evidenceIds changes with recording and undo:** Command tests see the id appear after recording a Damage Deduction and disappear after its undo.

**Done when** — A browse_documents result, proven on both stores, that names live evidence and never calls it Unlinked. Every check under *How to verify* passes its bar.

**Depends on** — Phase 4 (Add deposit settlement commands)

**Uses**
- The list of live evidence on DepositAccountRepository, defined in deposit-settlement-use-cases and queried for real in deposit-settlement-storage
- The settlement commands from deposit-settlement-commands, used by the command tests
- browse_documents, count_documents and LinkedState in crates/rentbook-core/src/documents/application, used unchanged
- expense_removal.rs in crates/rentbook-core/src/application as the pattern for a use case spanning two contexts

**Guards**
- g1: No command is added, so the registrations and the count of 79 stay; browse_documents keeps its spawn_blocking form.
- g2: No command name, argument or ErrorKind changes; the new result field is mirrored in contract.ts and pinned by the browse key test in documents_commands.rs.
- g3: The new field is evidenceIds and holds only Document ids; no new name contains path, dir or folder.
- g8: Rust decides which Documents are evidence and sends the Unlinked count; contract.ts only declares the new field.
- g9: No destructive action is added; the existing delete confirmations stay as they are.
- g11: Documents imports nothing from Billing; the read across contexts lives in rentbook-core/src/application, and no SQL is added.
- g12: The new rule is INV-D23, the next free number, with inv_d23_ contract tests run on both stores.
- g15: No message changes here, and evidenceIds is a result field, not an error, so errors still carry no ids.
- g16: The mark depends on whether a Deduction was undone, not on a date, so no clock is read.
- g17: The use case, the result field and the pinned keys change together, so fmt, clippy and all workspace tests pass.
- g18: Every typed browse fixture gains evidenceIds with contract.ts, so typecheck, UI tests and build pass.
- g21: No plugin or dependency is added.
- g24: The field and the glossary entry use the GLOSSARY.md words Evidence and Unlinked document; only test fixtures change under the screens folder.
- g25: The confirmed answer on the Evidence mark is recorded as a decision line by the orchestrator before building.

**Rollback** — Revert the code. Nothing is stored by this phase, so the page only goes back to listing evidence without Links as Unlinked.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Linked and Unlinked split the Documents exactly (`every-document-in-one-group`) | With no other filter, each Document is in exactly one of Linked and Unlinked, and live evidence is never in Unlinked. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | An inv_d23_ contract case stores four Documents: Links only, evidence only, both, and neither. Linked lists the first three, Unlinked only the last, All lists four; the case runs on both stores.<br>Search text and file type still narrow the Linked list when it includes evidence without Links.<br>Ticking a lease lists only Documents linked to it, not evidence for that lease's Deduction that has no Link.<br>Unlinked together with a ticked record is still refused with UnlinkedWithRecord.<br>Order in the Linked list is the same as those Documents have under All.<br>The Unlinked document entry in GLOSSARY.md excludes evidence for a live Deduction. | Evidence is added to the Linked list after searching, so it appears for a search it does not match.<br>With a record ticked, evidence without Links is added because the choice is Linked. | 8 |
| The Unlinked number equals the Unlinked list (`unlinked-count-equals-list`) | The number on the Unlinked button is always the number of Documents an unfiltered Unlinked browse returns. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A contract case checks the count against the list with evidence that has Links, evidence without Links and one Document proving two Deductions.<br>The count is the same with a search, a file type or a record applied.<br>Total, type and record counts equal those of the plain browse_documents result.<br>After an undo the count rises by one only for a Document that has no Links and no other live Deduction. | Every live evidence Document is subtracted, including those with Links, so the count is too low or underflows.<br>A Document that proves two Deductions is subtracted twice. | 8 |
| evidenceIds changes with recording and undo (`evidence-ids-follow-live-deductions`) | evidenceIds names exactly the listed Documents that prove a live Deduction, decided in Rust. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Command tests see the id appear after recording a Damage Deduction and disappear after its undo.<br>A Document proving two Deductions keeps its id in the list until both are undone.<br>evidenceIds contains no id missing from documents in the same result, also when a search hides the evidence.<br>The pinned key list in documents_commands.rs includes evidenceIds, and link and rename results keep their present shape.<br>The combining code is in crates/rentbook-core/src/application; crates/rentbook-core/src/documents still imports nothing from Billing. | All live evidence ids in the vault are returned, not only those listed.<br>The command layer filters the Document list itself, so the rule is not covered by the shared store tests. | 8 |

Most likely miss: The Unlinked count most likely subtracts evidence that has Links: subtract only distinct live evidence ids absent from all_links.

</details>

### Phase 6 — Show evidence mark on Documents page

Technical ID: `document-evidence-mark` · Documents · interface · medium

**Goal** — On the Documents page and in the preview, every Document that is evidence for a live Deduction shows an Evidence mark, and a refused deletion tells the landlord to look for it. Result: A Documents page and preview, proven by UI tests, that mark live evidence.

**Why** — The landlord needs to see which Documents are proof before trying to delete them, and one protected Document refuses a whole bulk delete. This phase comes before the forms, so no landlord can create evidence that the page describes wrongly.

**Changes**
- In DocumentTile show an Evidence mark when the Document's id is in evidenceIds. With no Links the mark replaces the word Unlinked; with Links both the mark and the Links show.
- In PreviewWindow show the same mark under 'Linked to'. With no Links it replaces 'Not linked to any record.'; with Links it stands beside them and has no unlink button.
- Reword the refusal to delete the last evidence so it says that the Evidence mark on the Documents page shows which Documents to check, still without ids or names. The same text serves single and bulk deletion.
- Pin the reworded refusal in the command tests for single and bulk deletion.
- Add UI tests for the tile and the preview: the mark alone, the mark with Links, and Unlinked or 'Not linked to any record.' when there is neither.
- Test that the mark follows the newest browse result: moving to the next Document, unlinking the last Link, and a reload after an undo.
- Describe the Evidence mark under Evidence in GLOSSARY.md.

**Files / areas**
- ui/src/screens/DocumentsScreen.tsx
- ui/src/screens/DocumentTile.tsx
- ui/src/screens/PreviewWindow.tsx
- ui/src/screens/DocumentsScreen.test.tsx
- ui/src/screens/PreviewWindow.test.tsx
- ui/src/styles/screens/documents.css
- ui/src/styles/components/preview-window.css
- src-tauri/src/error.rs
- src-tauri/tests/deposit_settlement_commands.rs
- GLOSSARY.md

**How to verify**
- **Evidence mark in the tile and the preview:** UI tests cover tile and preview for: evidence only, evidence with Links, Links only, and neither.
- **The mark follows the latest browse result:** A UI test moves to the next Document in the preview and sees the mark appear or disappear for that Document.
- **The deletion refusal says what to look for:** Command tests pin one text for single and bulk deletion; it contains the word Evidence, no digit and no Document name.

**Done when** — A Documents page and preview, proven by UI tests, that mark live evidence. Every check under *How to verify* passes its bar.

**Depends on** — Phase 5 (Keep evidence out of the Unlinked list)

**Uses**
- evidenceIds in the browse result from document-evidence-browse
- The refusal to delete the last evidence from deposit-settlement-commands
- The Unlinked label in ui/src/screens/DocumentTile.tsx and the Linked to list in ui/src/screens/PreviewWindow.tsx

**Guards**
- g1: No command is added, so the registrations and the count of 79 stay.
- g2: No command name, argument, result field or ErrorKind changes, so contract.ts needs no edit.
- g3: Only a message text changes in Rust; no new name contains path, dir or folder.
- g8: The UI only looks up an id in evidenceIds and works nothing out itself.
- g9: No destructive action is added; the existing delete confirmations stay as they are.
- g11: Only a message text changes in Rust; no module boundary is crossed and no SQL is added.
- g12: No new invariant; INV-D23 has its tests in the previous phase.
- g15: The reworded refusal is a fixed text without ids, names or digits.
- g16: Nothing in this phase reads a date or a clock.
- g17: The message and its pinned test text change together, so clippy and all workspace tests pass.
- g18: Screens, styles and their tests change together, so typecheck, UI tests and build pass.
- g21: No plugin or dependency is added.
- g24: docs/design-guide.md is read before the screens change, the label is the GLOSSARY.md word Evidence, and styling uses className only.

**Rollback** — Revert the code. Nothing is stored by this phase; the refusal to delete the last evidence stays in force.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Evidence mark in the tile and the preview (`mark-beside-links-and-in-preview`) | The word Evidence replaces 'unlinked' wording when there are no Links and stands beside Links when there are. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | UI tests cover tile and preview for: evidence only, evidence with Links, Links only, and neither.<br>Evidence only: the tile shows Evidence and not Unlinked; the preview shows Evidence and not 'Not linked to any record.'<br>Evidence with Links: both show, each Link keeps its unlink button, and the mark has none.<br>The mark is visible text, not colour alone, and is styled with className. | The mark is drawn inside the 'has Links' branch, so evidence without Links still says Unlinked. | 7 |
| The mark follows the latest browse result (`mark-stays-current`) | The mark always reflects the newest evidenceIds from Rust, in the tiles and in an open preview. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A UI test moves to the next Document in the preview and sees the mark appear or disappear for that Document.<br>A UI test unlinks the last Link of an evidence Document and still sees Evidence, not Unlinked, after the reload.<br>A UI test reloads the page data without the id in evidenceIds and sees the mark gone from the tile.<br>No screen file works out evidence from links, names or kinds; the only source is evidenceIds. | The preview reads evidenceIds once when it opens, so the mark of the first Document stays while flipping through.<br>evidenceIds is copied into state once on first load, so a mark stays after its Deduction was undone. | 8 |
| The deletion refusal says what to look for (`delete-refusal-points-to-the-mark`) | A landlord refused a deletion learns that the Evidence mark shows which Documents to check, without a name or id. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Command tests pin one text for single and bulk deletion; it contains the word Evidence, no digit and no Document name.<br>The text also reads correctly when the selection holds both evidence and ordinary Documents.<br>The Evidence entry in GLOSSARY.md describes the mark. | The text says 'this document is evidence', which is wrong for a mixed bulk selection.<br>The message tells the landlord to unlink the evidence first, which never removes it. | 7 |

Most likely miss: The mark most likely sits inside the 'has Links' branch or in state copied once; derive it on every render from the current evidenceIds.

</details>

### Phase 7 — Add deduction and refund forms to lease page

Technical ID: `deposit-settlement-screens` · Billing · interface · medium

**Goal** — On an ended lease's page the landlord can record a Deduction with its evidence, record a Refund, see every record and undo a mistaken one, with the Ledger kept up to date. Result: A lease page, proven by UI tests, on which the landlord can settle a deposit and undo a mistaken Deduction or Refund.

**Why** — The landlord cannot yet reach the settlement commands from the app. The two forms and the Undo buttons ship together, because a wrong amount kept or paid back must be correctable from the first day it can be entered.

**Changes**
- Add RecordDeductionForm with a kind choice (none preselected), an amount, a required date that starts blank, an optional note and, for Damage, Cleaning and Other, a list of evidence Documents picked from those already stored.
- Keep picked Documents in the form's state and send their ids with the record command. Render DocumentPicker outside the form element so Enter in its search box does not submit, and give the picker a configurable label.
- Drop picked evidence when the kind changes to UnpaidRent, and say in a hint that the amount pays unpaid rent, oldest first.
- Add RecordRefundForm with an amount, a required date paid back that starts blank, and an optional note.
- Show the Record deduction and Record refund buttons in DepositPanel only when Rust's canSettle is true. Open both forms as slide-overs owned by LeasesScreen and save through submitPanel, so the deposit and the Ledger both reload.
- List each Deduction with its kind, date, note and evidence names, and each Refund with its date and note. Replace the Hold-only check with a label for each entry kind.
- Show Undo only where Rust's canUndo is true, and call the settlement undo or the Hold undo according to the entry kind.
- Ask with BulkDeleteConfirm labelled 'Confirm undo', naming the record. For an UnpaidRent Deduction, say that the rent it paid becomes unpaid again.
- Add a callback from DepositPanel to LeaseDetail that reloads the Ledger after an undo, which it does not do today.
- Mention deposit money beside write-offs in the Ledger's warning about undoing a rent charge.
- Put the new styles in deposit.css, giving the longer undo question its own full-width row as the Ledger does.
- Test both forms: nothing is sent until the required values are given, the date of each form starts blank and is required, amounts and dates go as typed, a refusal keeps the input, and evidence is required only for the three kinds that need it.
- Test DepositPanel: buttons follow canSettle and canUndo, Cancel sends nothing, Yes sends the entry id once, the undone mark shows, and the Ledger reloads.
- Test that a refused bulk delete on the Documents page shows Rust's message.
- Add the undo of a Deduction or Refund, with its Yes / Cancel, to the confirmation lists in CLAUDE.md and docs/design-guide.md.

**Files / areas**
- ui/src/screens/RecordDeductionForm.tsx (new)
- ui/src/screens/RecordDeductionForm.test.tsx (new)
- ui/src/screens/RecordRefundForm.tsx (new)
- ui/src/screens/RecordRefundForm.test.tsx (new)
- ui/src/screens/DepositPanel.tsx
- ui/src/screens/DepositPanel.test.tsx
- ui/src/screens/DocumentPicker.tsx
- ui/src/screens/LeaseDetail.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/LedgerPanel.tsx
- ui/src/screens/LedgerPanel.test.tsx
- ui/src/screens/DocumentsScreen.selection.test.tsx
- ui/src/styles/screens/deposit.css
- CLAUDE.md
- docs/design-guide.md

**How to verify**
- **Forms send the typed values and keep them after a refusal:** Tests submit each form with a missing amount, malformed amount and missing date; the Deduction form also with no kind. A message shows and no record command is sent.
- **Evidence picking inside the Deduction form:** For Damage, Cleaning and Other, submitting without a picked Document shows a message and sends nothing; UnpaidRent submits without one.
- **Buttons and undo follow Rust's flags and the entry kind:** Tests with canSettle false show neither settlement button on an Ended lease; with true both show. The component does not decide from lease status or dates.
- **Deposit and Ledger stay in step on the page:** A test undoes an UnpaidRent Deduction and sees get_lease_deposit and get_lease_ledger each read again, with the new Ledger lines shown.
- **The undo question names the record and its effect:** The in-page group 'Confirm undo' names the kind, amount and date of the record, for each of Deduction, Refund and Hold.

**Done when** — A lease page, proven by UI tests, on which the landlord can settle a deposit and undo a mistaken Deduction or Refund. Every check under *How to verify* passes its bar.

**Depends on** — Phase 4 (Add deposit settlement commands), Phase 6 (Show evidence mark on Documents page)

**Uses**
- The three settlement commands and the new deposit view fields in ui/src/ipc/contract.ts from deposit-settlement-commands
- RecordDepositForm.tsx and submitPanel in LeasesScreen.tsx as the form and slide-over pattern
- DocumentPicker.tsx for searching and picking stored Documents, and the Evidence mark from document-evidence-mark, which must exist before the app can create evidence
- The Hold undo in DepositPanel.tsx and the full-width confirm row in LedgerPanel.tsx

**Guards**
- g8: The forms only parse typed amounts to minor units and send typed dates; Held, Still to come, canSettle and canUndo all come from Rust, and nothing is prefilled.
- g9: Undo uses the in-page Yes / Cancel the user confirmed, through BulkDeleteConfirm; window.confirm, alert and prompt are not used.
- g18: Screens, tests and styles change together, so typecheck, UI tests and build pass.
- g24: docs/design-guide.md is read before the screens change, labels use GLOSSARY.md words, and styling uses className only.

**Rollback** — Reverting the code removes the forms and Undo buttons, but saved Deductions and Refunds stay in the vault. Undo unwanted ones in the app before reverting, never by deleting rows.

<details><summary>Reference: full checks</summary>

| Check | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| Forms send the typed values and keep them after a refusal (`forms-send-what-was-typed`) | Each form blocks incomplete input before any command and otherwise sends exactly what the landlord entered. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Tests submit each form with a missing amount, malformed amount and missing date; the Deduction form also with no kind. A message shows and no record command is sent.<br>No kind is preselected and both date fields start blank.<br>A valid submit sends one command with the lease id, the amount in minor units, the typed date and note, and for a Deduction its kind and Document ids.<br>When Rust refuses, its message shows in the panel and amount, date, note, kind and picked Documents are still there.<br>The form shows no computed remainder and does not itself compare the amount with Held or the date with move-out. | The date defaults to today, so a December move-out entered in January gets the wrong year without notice.<br>The panel is remounted on a refusal and the picked evidence is lost. | 8 |
| Evidence picking inside the Deduction form (`evidence-picking`) | The landlord can pick, see and remove evidence without submitting the form by accident or sending stale choices. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | For Damage, Cleaning and Other, submitting without a picked Document shows a message and sends nothing; UnpaidRent submits without one.<br>Picking two Documents and removing one sends only the remaining id; a picked Document cannot be picked twice.<br>Choosing Damage, picking a Document, then changing to UnpaidRent sends an empty documentIds list, and changing back shows none picked.<br>Enter in the picker's search box sends no record command, and Escape closes the picker but leaves the form open with its values.<br>The picker's group is named for evidence here, while the lease Documents tab still says 'Link an existing document'. | DocumentPicker is placed inside the form, so Enter in its search submits the Deduction.<br>The picker is hidden for UnpaidRent but the old ids stay in state and are sent, and Rust refuses them. | 8 |
| Buttons and undo follow Rust's flags and the entry kind (`actions-follow-rust-flags`) | What is offered comes only from canSettle and canUndo, and each Undo reaches the command for its kind. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | Tests with canSettle false show neither settlement button on an Ended lease; with true both show. The component does not decide from lease status or dates.<br>A Hold with canUndo false shows no Undo even though it is not undone. Today the panel offers Undo on every Hold not reversed.<br>Yes on a Hold calls reverse_deposit_hold; Yes on a Deduction or Refund calls reverse_deposit_settlement, once, with that entry's id. Cancel calls neither.<br>Every entry kind has its own label; no Deduction, Refund or reversal of one is shown as 'Hold reversal'.<br>Held and Still to come are shown as received, and the panel adds or subtracts no amounts. | The kind check stays 'Hold or else Hold reversal', so a Refund is labelled 'Hold reversal'.<br>All undos keep calling reverse_deposit_hold, which Rust refuses for a Deduction. | 8 |
| Deposit and Ledger stay in step on the page (`ledger-refreshes-with-deposit`) | After every successful record or undo both parts of the lease page show the new state, without a full page change. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | A test undoes an UnpaidRent Deduction and sees get_lease_deposit and get_lease_ledger each read again, with the new Ledger lines shown.<br>Recording a Deduction through the panel closes it and reloads both.<br>A refused undo shows Rust's message, leaves the record not undone and does not reload the Ledger.<br>Undo from the Documents tab keeps that tab open and causes no error; the Ledger is current when opened.<br>Yes is disabled while the undo is running, so two clicks send one command. | Only DepositPanel reloads itself, as today, and the Ledger still shows the transfer as live.<br>The refresh remounts DepositPanel at once, so an error or the confirmation state is lost. | 8 |
| The undo question names the record and its effect (`undo-question-tells-the-effect`) | Before Yes, the landlord can read which record is undone and what happens to rent. Scale: 10 = no reviewer could ask for more, 8 = competent and complete, minScore = acceptable. | The in-page group 'Confirm undo' names the kind, amount and date of the record, for each of Deduction, Refund and Hold.<br>For UnpaidRent it says the rent it paid becomes unpaid again; for the other kinds and a Refund it does not.<br>The question says that the record stays listed as undone.<br>The Ledger's rent-charge warning names deposit money as well as a write-off, checked in LedgerPanel.test.tsx.<br>CLAUDE.md and docs/design-guide.md list the undo of a Deduction or Refund with its simple Yes / Cancel. | One generic question is used for all kinds, so the landlord is not told that rent becomes owed again.<br>The long question stays in the narrow action cell and pushes the table out of shape. | 7 |

Most likely miss: The Ledger most likely stays stale after an undo: call the new LeaseDetail callback after a successful undo and test that get_lease_ledger is read again.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: evidence links (EntityKind model) | missing: no Deduction can be linked. EntityKind has 6 kinds (document.rs:14-46) and DocumentLink is {kind, entity_id: u64} (49-52). documents_link is (document_id, entity_kind TEXT, entity_id INTEGER), with no CHECK, FK or unique index (0008_documents.sql:11-18). Existence is checked by RepositoryLinkedEntities::exists (linked_entities.rs:21-35), one arm per kind. DepositEntryId restarts at 1 for each lease (deposit_account.rs:9-11, 235). | crates/rentbook-core/src/documents/domain/document.rs | A bare deposit entry id cannot be the entity_id. The plan must choose between a vault-wide Deduction number (or packed id) and a separate evidence table before any schema work. |
| evidence option (a): new EntityKind | Touches: EntityKind plus as_text/parse; exists() and a deposits field on RepositoryLinkedEntities, built at 11 sites (4 in commands/documents.rs: 317, 340, 694, 735; 7 in core/store tests and contract suites); the DocumentLinking tuple and both of its impls (unit_of_work.rs:131-138); Reach::rolled_up (use_cases.rs:290-308); link_labels, record_rows and missing_record_label (commands/documents.rs:525-647, 866); DocumentEntityKind (contract.ts:294), RECORD_KINDS (DocumentFilterBar.tsx:25) and the dialog placeholder (DocumentLinkDialog.tsx:89). It also needs a single-number Deduction id. Gains: labels, 'linked' state and link removal on document delete come from existing code. Cost: the generic link, unlink and bulk-link commands accept the new kind, so all four removal paths need a guard. | crates/rentbook-core/src/documents/application/linked_entities.rs | This option touches more places. If chosen, decide whether Deductions appear in the filter and the Link to... dialog, and whether generic link/unlink may target them at all. |
| evidence option (b): deposit-owned table | Touches: a table (lease_id, entry_id, document_id) in 0017; a way to write it and to ask 'which live Deductions does this document prove', either as new DepositAccountRepository methods (today only get and save, ports.rs:52-58) or as a new port; both units of work; the delete and bulk delete guards. Unlink and bulk link changes write only documents_link, so they cannot remove this evidence. EntityKind, filters, roll-up, labels and the dialog stay unchanged. | crates/rentbook-core/src/billing/application/ports.rs | This option touches fewer places: 2 guarded paths instead of 4, and no document-kind changes. Trade-off: an evidence-only document still shows as Unlinked on the Documents page, because has_links and the SQL at document_repository.rs:107-113 read only documents_link. The criterion 'unlink is refused' then holds because unlinking never affects evidence; state this in the plan. |
| conflict: document ids are reused | The next document id is MAX(id)+1 in SQLite (document_repository.rs:375-387) and highest key + 1 in memory (unit_of_work.rs:735-739). Deleting the newest document frees its id for the next upload. Deleting a document removes its documents_link rows, but would not touch a separate evidence table or ids kept inside a DepositEntry. Both deposit stores also refuse a save whose stored entries changed (deposit_repository.rs:173; unit_of_work.rs:585-593). | crates/rentbook-store/src/document_repository.rs | Evidence of an undone Deduction may be deleted, so with option (b) the delete must also remove those evidence rows in the same transaction; otherwise a later upload could appear as evidence. Do not store document ids inside the append-only entry. Add a contract test for id reuse. |
| link removal paths: complete list | (1) unlink_document (core use_cases.rs:344), command documents.rs:747, holds document_linking().0. (2) bulk_link_documents with link=false (core :385), command :709, holds document_linking(). (3) delete_document (core :417), command :802, holds documents().0. (4) bulk_delete_documents (core :429), command :815, holds documents().0. (5) remove_record_documents (core :444), called by discard_lease_in (commands/leases.rs:389-399), delete_expense (expense_removal.rs:13-20) and delete_vendor (vendor_removal.rs:13-23), via documents().0. attach, link, rename and note never remove a link. No accessor used here lends the deposit store. | crates/rentbook-core/src/documents/application/use_cases.rs | Guard paths 1-4 for option (a), or 3-4 for option (b). Path 5 needs no guard: it removes only links of the deleted Lease, Expense or Vendor kind, and only a Draft lease can be discarded, which can never have a Hold (INV-B17). |
| last-evidence refusal: where to place it | Documents does not import Billing today. Cross-context deletes live in rentbook-core/src/application (expense_removal.rs, vendor_removal.rs) and take &mut dyn UnitOfWorkTransaction. Bulk delete loops over documents and relies on rollback. Bulk link applies changes in order per document, so one batch can remove and re-add a link. Blob files are removed only after the transaction commits (commands/documents.rs:804-829). | crates/rentbook-core/src/application/expense_removal.rs | Add a small core/application module that runs the document change and then checks, in the same run, that every live Damage, Cleaning or Other Deduction still has evidence. Checking the end state covers two evidence documents removed together. A refusal inside the run leaves both rows and files untouched. |
| UI callers of link removal | unlink_document is called by DocumentsPanel.tsx:116 and PreviewWindow.tsx:137, delete_document by PreviewWindow.tsx:152, delete_documents by DocumentsScreen.tsx:206, and bulk_link_documents by DocumentLinkDialog.tsx:56. PreviewWindow, DocumentsPanel and the dialog show errorMessage(failure) from Rust. | ui/src/screens/PreviewWindow.tsx | A clear Rust message is enough for those three. Confirm with a component test that the bulk delete on DocumentsScreen also shows the refusal. |
| needs: one transaction over deposits, ledger, lease and documents | present in storage, missing as an accessor. Both units of work stage or hold all ten stores in one run (unit_of_work.rs:182-229; store unit_of_work.rs:52-75). The accessors are parts, properties, tenants, lease_drafting, rent_posting, documents, expenses, expense_categories, expense_categories_and_expenses, expenses_and_vendors, document_linking and deposits. deposits() lends only (&mut deposits, &leases) (unit_of_work.rs:122-124). | crates/rentbook-core/src/application/unit_of_work.rs | Add one accessor lending deposits, ledgers and tracking mutably plus leases and documents. It needs the trait method and exactly two impls (unit_of_work.rs:266; store unit_of_work.rs:96); each returns disjoint fields, so it compiles the same way in both. |
| unit of work borrow limits | Every accessor takes &mut self, so two accessors' borrows cannot be live together, in memory or in SQLite. Calling them one after another in one run works (discard_lease_in uses three, commands/leases.rs:393-395), because get returns owned aggregates. SQLite repositories share one &Connection and write in savepoints inside the outer transaction. In memory, changes are applied only after the command and handlers succeed. | crates/rentbook-store/src/unit_of_work.rs | Sequential calls would work, but a use case taking &dyn ports for both aggregates needs the combined accessor. Add a contract case where the second write fails and neither is stored, listed in the unit_of_work_contract! macro (contract.rs:93-175) so both stores run it. |
| needs: LeaseLedger::post_deposit_transfer | present (lease_ledger.rs:242-248). It uses post_capped_credit (344-372): refuses a non-positive amount (NonPositiveCredit), no open charge (NoOpenCharge) and more than Outstanding (ExceedsOutstanding), then settles oldest first and returns the LedgerEntryId. It takes no note. Nothing outside tests calls it except replay on load (315-317). | crates/rentbook-core/src/billing/domain/lease_ledger.rs | Reuse it unchanged and store the returned LedgerEntryId on the Deduction as the pair reference. Keep a Deduction's note in the deposit account only. |
| undoing a DepositTransfer | LeaseLedger::reverse accepts a DepositTransfer (252-279); only the use case reverse_lease_entry refuses it, through EntryKind::can_be_undone (ledger_entry.rs:18-23; ledger_undo.rs:31-33). reverse releases its allocations and re-applies spare credit; charges reopening is already tested (credit_entry_tests.rs, reversing_a_deposit_transfer_reopens_its_charges). | crates/rentbook-core/src/billing/application/ledger_undo.rs | The Deduction undo calls ledger.reverse directly in the same run and leaves can_be_undone alone, so INV-B21 and its tests stay valid. |
| undoing a charge that deposit money paid | A RentCharge can be undone even when a DepositTransfer paid it. reverse then frees the transfer's money, which pays other charges or becomes Credit. The warning text in LedgerPanel.tsx:17-19 mentions a write-off but not deposit money. | ui/src/screens/LedgerPanel.tsx | Deposit money can become rent Credit on an ended lease after a Deduction. Test the order Deduction, undo charge, undo Deduction, and consider extending the warning. Do not block it without a user decision. |
| ledger view and Arrears for DepositTransfer | lease_ledger_view lists it with its signed amount and running balance, canUndo false and note null (lease_account.rs:141-160, 196-201). The label 'Deposit transfer' exists (LedgerPanel.tsx:14), as do the DTO name (commands/billing.rs:186) and store text (mapping/billing.rs:27, 39). Arrears reads open_charges and credit, so the line lowers what is overdue (arrears.rs:56-73). | crates/rentbook-core/src/billing/application/lease_account.rs | No ledger view, Arrears or ledger store change is needed. Record a decision that extends the horizon 31 'Arrears and Ledger stay rent-only' line. |
| ledger gate: Held, Pending or not-billed lease | Two gates exist. open_ledger (lease_account.rs:170-193) refuses a Held lease (LeaseNeedsTrackingStart) and one not in leases_to_post (LeaseNotBilledYet), and writes a Pending opening balance first. write_off uses neither: it takes the stored ledger or returns NoOpenCharge (write_off.rs:18-26). leases_to_post excludes Cancelled leases and includes every other Ended lease (lease_terms_query.rs:81-87). | crates/rentbook-core/src/billing/application/lease_account.rs | Use open_ledger for an UnpaidRent Deduction, so a Pending opening balance counts as owed, as in Arrears. That needs the tracking repository in the run. A Cancelled lease is then refused as LeaseNotBilledYet, which suits it because it owes no rent; its other Deductions and Refunds do not touch the ledger. |
| needs: move-out date and end reason in LeaseTermsQuery | missing: DepositTerms has only lease_id, agreed and draft (lease_terms_query.rs:29-34); LeaseStanding.ended is true for every end reason. Implementors of the trait are 4: RepositoryLeaseTerms (:53) and the test doubles in deposit_account.rs:168, write_off.rs:49 and arrears.rs:163. | crates/rentbook-core/src/leasing/application/lease_terms_query.rs | Adding fields to DepositTerms changes only the literals: lease_terms_query.rs:73, the test at 501, and deposit_account.rs:152 and 160. The write_off and arrears doubles only name the type. A new trait method would change all 4. Prefer a field saying from when settlement is allowed, so EndReason need not enter Billing. |
| needs: actual_end facts by ending | present and enforced on restore (lease.rs:398-422). Cancelled: Ended, actual_end None (227-239). Renewed: actual_end is the day before the renewal starts (266-277). Terminated or MovedOut: the typed date, which may be in the future; only a date before term start is refused (255-295). Status becomes Ended at once. A holdover is still Active with no actual_end (299-301). An Ended lease cannot be reopened. | crates/rentbook-core/src/leasing/domain/lease.rs | Settlement rule: MovedOut or Terminated and today >= actual_end, or Cancelled at once; refuse Renewed, Active (holdover included), Signed and Draft. Test an end date in the future, equal to today and in the past. No event fires when a future date arrives, so check it at command time. |
| needs: schema of billing_deposit_entry | present: lease_id, entry_id, kind TEXT NOT NULL, amount_minor INTEGER nullable, currency NOT NULL, date NOT NULL, reverses_entry_id nullable, PRIMARY KEY (lease_id, entry_id) (0014_billing_deposits.sql:1-10). It has no CHECK, foreign key, index or trigger; the store has no triggers at all. | crates/rentbook-store/src/migrations/0014_billing_deposits.sql | New kind texts need no schema change. Deduction kind, note and paired ledger entry id can be nullable columns added with ALTER TABLE ADD COLUMN, so no table rebuild is needed. An evidence table is a plain CREATE TABLE in the same 0017 file. |
| how earlier migrations changed tables | No migration rebuilds a table by copy and rename. They use ADD COLUMN (0006, 0011, 0013, 0016), DROP COLUMN (0015:26), create-copy-drop of a child table (0006) and a temporary merge table (0010). Each runs in its own transaction with its schema_migrations row (vault migrations/mod.rs, apply). | crates/rentbook-store/src/migrations/mod.rs | 0017 follows the ADD COLUMN pattern: a new file, MIGRATIONS array length 15 to 16, entry (17, ...). |
| guard g6: schema version pins | Latest version 16 is pinned in six test files: ledger_repository.rs:186, expense_migration.rs:113 and lease_repository.rs:589 (lists), and LATEST_VERSION in deposit_migration.rs:22, vendor_migration.rs:19 and category_migration.rs:26. notice_days_migration.rs:14 also has NOTICE_VERSION = 16, asserted as the last version at :147. | crates/rentbook-store/tests/notice_days_migration.rs | Check notice_days_migration.rs too: the guards file does not list it. If its upgrade runs all migrations(), its assertion breaks at 17. Add an upgrade test from schema 16 that inserts Holds, a reversal, ledger entries and documents by raw SQL. |
| deposit store read and write | EntryRow, the SELECT, entry(), insert_entry and the INSERT list the columns explicitly (deposit_repository.rs:51-146, 184-218). entry() matches (kind, amount, reverses), and any other combination is MalformedEntry, so the account fails to load. StoredDepositKind has 2 values with fixed texts (mapping/billing.rs:14-17, 59-72), and a test rejects 'DEPOSIT_TRANSFER' as a deposit kind (136-150). | crates/rentbook-store/src/deposit_repository.rs | Extend these together, and make rows with the wrong columns for their kind malformed. Use new fixed texts for the kinds and the Deduction kind, never Display (g13). |
| DepositAccount domain changes | DepositEntry has 2 variants. held() sums unreversed Holds (deposit_account.rs:157-166), still_to_come = agreed - held (169-171), and record_hold's cap uses still_to_come (195). reverse_hold has no Held check (209-233) and would accept any non-reversal entry. restore checks ids, currency, positive amounts and reversal targets (Holds only), then held() once at the end (83-128); it does not check that Held is not negative. | crates/rentbook-core/src/billing/domain/deposit_account.rs | Compute still_to_come from unreversed Holds, so INV-B15's cap follows. Make reverse_hold refuse a target that is not a Hold and refuse when Held would fall below 0. Decide whether restore checks Held >= 0 after each entry; status, date and evidence rules stay in the use case, as INV-B21 to B23 do. |
| users of DepositView, DepositLine, DepositEntry and still_to_come | Core: deposit_account.rs (application view at 90-113 and its tests), domain/deposit_account.rs, both mod.rs exports, errors.rs, contract_deposits.rs. Store: deposit_repository.rs and its test, deposit_migration.rs. Tauri: commands/billing.rs:110-176, tests/deposit_commands.rs (DTO literals 114-144, JSON string 173). UI: contract.ts:246-266, DepositPanel.tsx and its test, leaseFixture.ts default answer. deposit_account_properties.rs:93 asserts still_to_come == AGREED - held, and its match at 58-61 is exhaustive. | src-tauri/src/commands/billing.rs | These change with the new entry kinds; Overview and Arrears do not use deposits. The proptest assertion at :93 must become agreed - unreversed Holds, and new Ops are needed for Deduction, Refund and their undo. |
| deposit DTO conventions | DepositEntryDto is one flat struct {id, kind string, amount, date, reversed, reverses}; kinds are PascalCase without the 'Deposit' prefix ('Hold', 'HoldReversal'). Each deposit command returns the whole DepositViewDto. Amounts are i64 minor units, dates ISO text. contract.test.ts does not compare the deposit DTO fields with Rust, only names and argument keys. | src-tauri/src/commands/billing.rs | Add nullable fields (deduction kind, note, evidence as id and name) and new kind strings. Field drift between Rust and TS would not fail the gate, so add a field check like the expense one (contract.test.ts, EXPENSE_ROW_FIELDS). Evidence names need the documents store, read in the same run. |
| conflict: the UI cannot tell when settlement is allowed | LeaseRowDto has no move-out date or end reason; displayStatus is 'Ended' for Renewed and future-dated ends alike (commands/leases.rs:546-554; contract.ts:137-159). get_lease_deposit_in ignores today (commands/billing.rs:599). | src-tauri/src/commands/leases.rs | Have Rust return a flag on DepositViewDto (such as canSettle) and a canUndo per entry, as the ledger does with canUndo. deposit_view must then take today. This follows g8 and avoids widening LeaseRowDto and its fixtures. |
| guard g1, g2, g3: adding a command | Per command: an async fn with spawn_blocking plus an _in function; generate_handler! (lib.rs:75-77); COMMANDS (build.rs:39-41); capabilities/default.json:44-46; a permissions/autogenerated/<name>.toml file (tracked in git, written by the build); contract.ts type map (:604-612) and COMMAND_ARG_KEYS (:722-724). The count 76 is pinned at tests/commands.rs:673 and 714 and no_path_commands.rs:613. | src-tauri/build.rs | Keep the count low: one record Deduction, one record Refund, and one undo for both would make 79. Raise all three pins and commit the generated toml files. Avoid field names containing path, dir or folder. |
| error kinds and refusal messages | deposit_refusal matches every DepositError with no catch-all (error.rs:437-465), and all reuse the Domain or Validation kinds. The test at 648 lists the cases and refuses any digit in a message. ErrorKind is mirrored in order by ERROR_KINDS. Reused ledger errors are worded for write-offs: NoOpenCharge 'no unpaid charge to write off', LeaseNotEnded 'debt can only be written off...' (398-413). | src-tauri/src/error.rs | Follow the precedent: new DepositError variants on existing kinds, no new ErrorKind. Give settlement its own not-ended message, and reword NoOpenCharge neutrally or map it before it reaches the user. Reuse DocumentNotFound for a missing evidence document. |
| UI: LeaseDetail and slide-over ownership | LeasesScreen owns every SlideOver through a Panel union (LeasesScreen.tsx:62-71) and submitPanel, which saves, closes and reloads (155-168). LeaseDetail raises onOpen(kind) with LeasePanelKind (LeaseDetail.tsx:10-18). DepositPanel shows one button when canRecord (status is not Draft, 266-273). RecordDepositForm is a 62-line form with amount and date. | ui/src/screens/LeasesScreen.tsx | Add two panel kinds and two forms in the RecordDepositForm style. LeasesScreen.tsx is 451 lines and LeaseDetail 297, so keep the new markup in the form files. |
| conflict: the Ledger does not reload after an undo in DepositPanel | DepositPanel and LedgerPanel are both keyed by version (LeaseDetail.tsx:267, 290), so a slide-over save reloads both. An undo inside DepositPanel only bumps its own loads counter (DepositPanel.tsx:34-46); LedgerPanel keeps its old lines. Undoing a Hold never needed it. | ui/src/screens/DepositPanel.tsx | Undoing an UnpaidRent Deduction changes the ledger, so DepositPanel needs an onChanged callback that makes LeaseDetail reload the Ledger. The reverse also matters: a ledger undo does not refresh DepositPanel, which is fine because it cannot change deposit entries. |
| UI: picking evidence | DocumentPicker (119 lines) is reusable: it searches all stored documents through browse_documents, takes alreadyHere and onPick(documentId), and stops Escape itself (DocumentPicker.tsx:5-11, 65-69). It picks one at a time and has an autoFocus search input. DocumentsPanel links at once through link_document, so it does not fit an unsaved Deduction. | ui/src/screens/DocumentPicker.tsx | Keep the picked documents in the form's state and send their ids with the record command. Inside a <form>, Enter in the picker's search field would submit the form, so render the picker outside the form or stop that key. Its label says 'Link an existing document'; make it configurable. |
| UI: undo and styles | DepositEntryRow handles only Hold (undo question, 'Hold' or 'Hold reversal' labels) and calls reverse_deposit_hold (DepositPanel.tsx:131-168). The confirm sits in the Amount/Actions cell; LedgerPanel uses a full-width row instead. Styles: deposit.css 73 lines, leases.css 434, ledger.css 141, document-picker.css 79. | ui/src/styles/screens/deposit.css | Replace the isHold check with a label map and Rust's canUndo. Put new styles in deposit.css, using the ledger's full-width confirm row for longer questions. |
| backup, export, import and restore | The vault copies the whole database with rusqlite's Backup (vault.rs:16) and treats migrations as opaque SQL; nothing in rentbook-vault or the backup and restore commands names deposit tables or kinds. Imports run pending migrations, and an older app refuses a newer schema (SchemaTooNew). export_import_round_trip.rs stores no deposit entries. | crates/rentbook-vault/src/vault.rs | No backup code changes. After this ships, an older build cannot open the vault, so ask the user to copy the vault folder before the first unlock, as in horizon 29. Optionally add a Deduction with evidence to the round-trip test. |
| delete and discard lease paths | The only lease removal is discard_lease, Draft only (leasing/application/use_cases.rs:105-119). discard_lease_in removes the lease, its tracking and its document links, and never touches deposits. A freed lease id is reused (MAX+1). A Draft cannot have a Hold and a lease never returns to Draft. | src-tauri/src/commands/leases.rs | No change needed; a reused lease id can never inherit deposit entries or evidence. |
| needs: test doubles for deposits and documents | present: DepositAccountRepository is implemented by the in-memory Stage (unit_of_work.rs:577), SqliteDepositAccountRepository, BrokenDeposits (broken_storage.rs:73) and the Deposits double (deposit_account.rs:192). DocumentRepository is implemented only by the in-memory Stage and SQLite. contract_deposits.rs has 5 cases on a Signed lease. | crates/rentbook-core/src/application/contract_deposits.rs | Each new DepositAccountRepository method changes 4 impls. The contract suite needs an Ended-lease seed with charges in the ledger for the pairing, undo and evidence cases. |
| conflict: spec, glossary and decisions wording | Spec INV-B8 says every Deduction writes a DepositTransfer. GLOSSARY.md defines Held as Holds minus Holds reversed (81-83) and Still to come as Agreed deposit minus Held (85-87), has no Refund term and lists 'refund' under _Avoid_ in several entries. Its Deposit Transfer entry (109-111) already matches the confirmed rule. decisions.md:23-25 (horizon 4) and :218 (horizon 31) leave Deduction, INV-B7 and INV-B8 unbuilt. The next free id is INV-B24. | GLOSSARY.md | Update spec INV-B8 and the glossary (Held, Still to come, Deduction, new Refund and undo terms) and add superseding decision lines in the same horizon. The spec's Annual Report counts Deductions through DepositTransfers, so note that damage and cleaning amounts must later be read from the deposit account. |
| guard g9, g24: undo confirmation | CLAUDE.md's confirmation list and docs/design-guide.md section 4 name each allowed undo: Hold, and ledger Payment, RentCharge or Adjustment. Undoing a Deduction or Refund is not listed. | docs/design-guide.md | The background answers and the task analysis record a Yes / Cancel undo as confirmed. Add it to both lists and to decisions.md, using BulkDeleteConfirm labelled 'Confirm undo'. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | Every command is in build.rs COMMANDS, generate_handler! and capabilities, and is a pub async fn using spawn_blocking; the count is pinned at 76 at lines 673 and 714, and also in no_path_commands.rs:613. | cargo test --workspace | src-tauri/tests/commands.rs | 1, 2, 4, 5, 6 |
| g2 | contract.ts command names and argument keys match the Rust commands, and ERROR_KINDS equals the Rust ErrorKind variants in order. | npm --prefix ui test | ui/src/ipc/contract.test.ts | 1, 2, 4, 5, 6 |
| g3 | No command parameter, result or field has a path type or a name containing path, dir or folder. | cargo test --workspace | src-tauri/tests/no_path_commands.rs | 1, 2, 3, 4, 5, 6 |
| g4 | The CSP is pinned; blob: only in img-src and frame-src. | cargo test --workspace | src-tauri/tests/csp.rs | — |
| g5 | rentbook-core's normal dependencies are exactly thiserror and time. | on pull request, push to main | .github/workflows/ci.yml | — |
| g6 | The latest schema version (16) is pinned in version lists in ledger_repository.rs, lease_repository.rs and expense_migration.rs and as LATEST_VERSION in deposit_migration.rs, vendor_migration.rs and category_migration.rs; a new migration must raise them. | cargo test --workspace | crates/rentbook-store/tests | 1, 2, 3 |
| g7 | A migration is a new file plus an array bump, never an edit of an applied one, and has an upgrade test from an old vault. | when changing the schema | CLAUDE.md | 3 |
| g8 | The UI never computes money or dates; it renders what commands return. | when editing UI | CLAUDE.md | 4, 5, 6, 7 |
| g9 | A new destructive action needs a user decision before it is built; window.confirm, alert and prompt are never used. | when adding a destructive action | CLAUDE.md | 4, 5, 6, 7 |
| g10 | The ledger is append-only (INV-B1); corrections are reversals and adjustments. | when changing billing | CLAUDE.md | 1, 2, 3 |
| g11 | Leasing and Billing talk only through read ports (LeaseTermsQuery, LastPostedRentPeriodQuery); no SQL outside store and vault. | when crossing modules | CLAUDE.md | 1, 2, 3, 4, 5, 6 |
| g12 | Every in-scope invariant INV-X# has a test named inv_x#_…. | when adding an invariant | CLAUDE.md | 1, 2, 3, 4, 5, 6 |
| g13 | Store mapping uses fixed match strings, never Display or to_string. | when mapping store rows | CLAUDE.md | 1, 2, 3 |
| g14 | Never launch the app and never read, write or delete anything under ~/Library/Application Support/app.rentbook.desktop; the user does all hand checks. | always | CLAUDE.md | all |
| g15 | Command errors are redacted and carry no ids. | when returning errors | CLAUDE.md | 1, 2, 4, 5, 6 |
| g16 | The local date comes only from LocalDateClock; everything else takes the injected Clock; chrono is not used. | when using the date | CLAUDE.md | 1, 2, 3, 4, 5, 6 |
| g17 | fmt, clippy with -D warnings and all workspace tests pass. | on pull request, push to main | .github/workflows/ci.yml | 1, 2, 3, 4, 5, 6 |
| g18 | UI typecheck (with noUnusedLocals and noUnusedParameters), tests and build pass. | on pull request, push to main | .github/workflows/ci.yml | 4, 5, 6, 7 |
| g19 | Every Rust and npm dependency is pinned exactly. | on pull request, push to main | scripts/check-pins.sh | — |
| g20 | cargo deny, npm audit and gitleaks (real-looking emails, IBANs, secrets) pass; run locally only if the user agrees to the network calls. | on pull request, push to main | .github/workflows/ci.yml | all |
| g21 | tauri-plugin-dialog is the only registered Tauri plugin. | cargo test --workspace | src-tauri/tests/plugins.rs | 1, 2, 4, 5, 6 |
| g22 | Runs the local gate (pins, core deps, fmt, clippy, tests, UI typecheck, test, build) before a push. | pre-push, only if core.hooksPath is set to .githooks (currently unset in this clone) | .githooks/pre-push | all |
| g23 | Never push unless the user asks; no network, telemetry, CDN assets or web fonts; no real personal data in tests or fixtures. | always | CLAUDE.md | all |
| g24 | Read docs/design-guide.md before touching a screen, use GLOSSARY.md words and avoid its _Avoid_ terms; style with className, no inline style except data-driven widths. | before touching a screen or naming things | CLAUDE.md | 1, 2, 3, 4, 5, 6, 7 |
| g25 | Read the relevant decisions.md lines first; if a change contradicts one, stop and ask. | before changing behaviour | CLAUDE.md | 1, 2, 5 |

## Out of Scope

- Overview 'deposit to settle' reminder: the user chose to do it in the next horizon.
- Deposit carry-over on renewal (CarryOut / CarryIn) and settling a lease ended as Renewed: deferred since horizon 31; settlement applies only when the end reason is not Renewed. The Slice 3 renewal criterion therefore stays open.
- Guarantees and guarantee claims: a separate kind of security, already deferred.
- Annual Report, Cashflow and exports of Deductions: later reporting work; this horizon only stores the dates, kinds and amounts they will need.
- The DepositSettled event: nothing would consume it until the reminder or reporting work exists.
- Undo from the Ledger for DepositTransfer, WriteOff or OpeningBalance lines, and undoing an undo: INV-B21 stays as decided in horizon 36.
- Editing or deleting a Deduction or Refund: records are append-only, so corrections are undo and record again.
- Choosing which unpaid months an unpaid-rent Deduction pays: allocation stays oldest first, as already built.
- Automatic settlement, suggested amounts or a settlement letter for the tenant: not asked for, and the landlord decides each amount.
- Sending the refund through a bank: Rentbook only records money moved and has no network access.
- Moving money recorded as rent into the deposit account, and notes or Documents on a Hold: deferred by earlier horizons and unrelated to move-out.
- Deductions as a new kind of Document link, with record filters, labels and the Link to... dialog: fails gate 1 (asked for); the evidence table and the Evidence mark were chosen instead.
- Showing on the Documents page which Deductions a Document proves: fails gate 1; the lease page already lists each Deduction's evidence.
- Uploading a new Document from inside the Deduction form: fails gate 1; the form picks from Documents already stored.
- Adding a Deduction with evidence to the export and import round-trip test: fails gate 2; the backup copies the whole database, so no backup code changes.

## Success Criteria

- On a lease that has ended for a reason other than Renewed and whose move-out date has arrived, the landlord can record a Deduction (kind UnpaidRent, Damage, Cleaning or Other) and a Refund, in full or in part. Before that date, and on Draft, Signed, Active and Renewed leases, both are refused in core and nothing is saved.
- Held = Holds not reversed - Deductions not undone - Refunds not undone, and never falls below 0 under any operation sequence (INV-B6: named tests plus the extended proptest).
- An UnpaidRent Deduction needs no Document and writes exactly one paired DepositTransfer of the same amount and date in the LeaseLedger, in one transaction. It allocates only to open charges, oldest first, and is refused with nothing saved if it exceeds the lease's Outstanding or no charge is open. If either write fails, neither is stored.
- A Damage, Cleaning or Other Deduction without at least one existing stored Document as evidence is refused (INV-B7), and an accepted one leaves the LeaseLedger, Arrears and rent balance unchanged.
- Undoing a Deduction or Refund asks an in-page Yes / Cancel and appends a reversal. The original stays listed as undone, the money counts as held again, each record is undone at most once, and undoing an UnpaidRent Deduction reverses its paired DepositTransfer in the same transaction so its charges reopen.
- Unlink and bulk unlink never remove evidence. Delete and bulk delete are refused, all or nothing, when they would leave a live Damage, Cleaning or Other Deduction without evidence; they work again once that Deduction is undone. The Documents page marks evidence of live Deductions and leaves it out of the Unlinked filter.
- The lease page shows Agreed deposit, Held, Still to come, and every Deduction (with kind and evidence) and Refund, all from Rust. Refusals show redacted messages without ids.
- A schema 16 vault upgrades with its Holds, ledger entries and Documents unchanged, proven by an upgrade test, and the in-memory and SQLite units of work pass the same contract suite.
- Every new or widened invariant has an inv_... test, the first two Slice 3 criteria and the 'held never goes negative' criterion have named passing tests, GLOSSARY.md and the spec match the confirmed rules, and the full CLAUDE.md gate passes.
- Add deductions and refunds to deposit account: A tested DepositAccount that records and undoes Deductions and Refunds without Held ever falling below zero.
- Add deposit settlement use cases: A set of tested settlement use cases in rentbook-core that keep Held, the rent ledger and evidence consistent, and store nothing when they refuse.
- Add vault storage for deductions and evidence: A schema 17 vault store that passes the same settlement contract tests as the in-memory store and upgrades a schema 16 vault unchanged.
- Add deposit settlement commands: A tested command interface through which the UI can settle a deposit and undo a settlement record without evidence ever being lost.
- Keep evidence out of the Unlinked list: A browse_documents result, proven on both stores, that names live evidence and never calls it Unlinked.
- Show evidence mark on Documents page: A Documents page and preview, proven by UI tests, that mark live evidence.
- Add deduction and refund forms to lease page: A lease page, proven by UI tests, on which the landlord can settle a deposit and undo a mistaken Deduction or Refund.

## Candid Review

- Verdict: **Go**
- Biggest worry: Evidence is invisible on the Documents page: a proof reads 'Unlinked' (DocumentTile.tsx:107; document_repository.rs:107), inviting deletion, and one proof blocks a whole bulk delete with a message that names no Document (commands phase, g15).
- What changed because of it: the Documents page now shows an Evidence mark and keeps evidence out of the Unlinked list (phases 5 and 6). The deletion refusal points to that mark.
- Size: Deposit entries per lease: rows in billing_deposit_entry, all loaded and returned with each deposit view: about 8 KB (2000-character note at 4 bytes each, plus small columns) × 30 entries on one lease = about 240 KB; × 200 leases over the years = about 48 MB. The 2000 limit is from the plan; 30 and 200 are generous estimates, the real vault was not read vs SQLite's default 1 GB per row and roughly 281 TB per database; a 240 KB local IPC reply is small — ok
- Size: Evidence rows (lease_id, entry_id, document_id) in the new table of migration 0017: about 50 bytes with index × 30 entries × 10 Documents × 200 leases = about 3 MB. Row size and all counts are estimates; growth is bounded by records the landlord types by hand vs SQLite's roughly 281 TB per database — ok

## Alignment Preview

- The preview was accepted after two answers that added to it: the landlord types a Deduction's date, and the Documents page shows an Evidence mark. No redirect round was used.
- Kept as it is: phase 2 adds temporary storage errors that phase 3 replaces. Putting storage first would make the core rules depend on the database.

## Quality Gate

- Path: full, one review pass. No blockers; two major issues, both healed; no verification call was needed.
- Healed: the Evidence mark phase was split in two (confirmed by the user), which gives 7 phases, the ceiling. The forms phase now depends on the Evidence mark phase.
- Minor notes also fixed: `contract_deposits.rs` listed in phase 1, four duplicate out-of-scope entries merged, the first success criterion split into nine.
- The fixes were applied by script and re-checked mechanically. The critic did not score the healed plan again.
- One suggestion not followed: labelling phase 5 `application`. It needs the commands and storage, so that label would reverse the dependency direction.
- Accepted debt: none. All 28 code citations were confirmed.

## Cost

8 agent calls against a budget of 9–11: memory brief, analysis, discovery, decomposition, candid review, one patch, step checks, critic.

## Full analysis

**Domain shape:** business — The task models rules a landlord recognises: what part of a held deposit may be kept, on what proof, how it pays unpaid rent and what goes back to the tenant.

| Term | Meaning |
|---|---|
| Deposit settlement | Closing out the deposit of an ended, non-renewed lease from its move-out date by recording Deductions and Refunds until Held is 0. |
| Deduction | Part of the held deposit the landlord keeps at move-out, of kind UnpaidRent, Damage, Cleaning or Other. |
| Evidence | A stored Document linked to a Damage, Cleaning or Other Deduction that proves it; at least one must remain while the Deduction is not undone. |
| Refund | Held deposit money paid back to the tenant, in full or in part, on a given date; it is not the undo of a mistake. |
| Deposit Transfer | The rent ledger entry paired with an unpaid-rent Deduction, which pays the lease's open Charges oldest first and never exceeds what is owed. |
| Held (deposit) | The deposit money held for a lease now: Holds minus Deductions and Refunds, leaving out every record that was undone, and never below 0. |
| Still to come | The part of the Agreed deposit never received: Agreed deposit minus the Holds not reversed, unaffected by Deductions and Refunds. |
| Undo | Appending a reversal that cancels a mistaken Deduction or Refund once; the original stays listed as undone and its money counts as held again. |

**Assumptions**
- confirmed: A Deduction for damage, cleaning (or other) stays out of the rent ledger and is recorded only in the deposit account. Only an unpaid-rent Deduction writes a paired DepositTransfer in the LeaseLedger, in the same transaction. The glossary reading wins over the wording of spec INV-B8.
- confirmed: A damage, cleaning (or other) Deduction is refused unless at least one stored Document is linked as evidence when it is recorded. An unpaid-rent Deduction needs none.
- confirmed: A mistaken Deduction or Refund can be undone, confirmed by a simple in-page Yes / Cancel. It is append-only: the record stays listed as undone and the money counts as held again. Undoing an unpaid-rent Deduction also reverses its paired DepositTransfer.
- confirmed: Removing (unlink, bulk unlink, delete, bulk delete) the last evidence Document of a live, not-undone damage, cleaning or other Deduction is refused; the landlord undoes the Deduction first. Bulk actions stay all or nothing.
- confirmed: Deductions and refunds are allowed only once the lease has ended and its actual move-out date has arrived (today from the injected Clock >= actual end).
- confirmed: The Overview 'deposit to settle' reminder is out of scope for this horizon and comes in a later one.
- confirmed: Still to come becomes Agreed deposit minus the Holds not reversed, instead of agreed minus Held, so money kept or refunded never looks unreceived. INV-B15 uses the same figure, so a settled deposit does not reopen room for new Holds. For accounts without settlement records nothing changes.
- planner: A Hold can still be recorded on an ended lease within that cap, as decided in horizon 31, even after settlement started. Undoing a Hold is refused if Held would fall below 0; the landlord undoes the Deduction or Refund first.
- confirmed: A Cancelled lease has no move-out date (actualEnd is empty) and is not Renewed, so its deposit can be settled as soon as it is cancelled. Otherwise money held for it could never be recorded as returned. This fills a case the user's date rule does not cover.
- confirmed: A lease ended by renewal refuses Deductions and Refunds; its held amount stays as it is until carry-over is built.
- confirmed: The landlord types the date of a Deduction and of a Refund. Both are required, blank by default, not before the move-out date and not after today. A paired DepositTransfer has its Deduction's date. A Cancelled lease has no move-out date, so only the not-after-today limit applies. Undo is dated today.
- confirmed: Deductions and Refunds take an optional note of at most 2000 characters, the existing limit for notes. Undo asks for no reason, as in horizons 31 and 36.
- planner: Amounts are typed, positive and in the account's currency. The UI prefills and computes nothing. Partial and repeated Deductions and Refunds are allowed, there is no separate 'settle' step, and the deposit is settled when Held reaches 0.
- confirmed: Evidence belongs to one specific Deduction and is stored apart from ordinary Document links, so unlinking never removes it; only deleting a Document can, and that is refused for the last evidence of a live Deduction. The form picks from Documents already stored, and one Document may back several Deductions.
- confirmed: On the Documents page a Document that is evidence for a live (not undone) Deduction shows an 'Evidence' mark from Rust and is left out of the Unlinked filter and count.
- planner: The paired DepositTransfer is undone only through its Deduction. The Ledger still offers no Undo on DepositTransfer lines (INV-B21 stays).
- planner: The work extends existing pieces: the DepositAccount aggregate, LeaseLedger::post_deposit_transfer, the shared unit of work, the Documents use cases, DepositPanel and BulkDeleteConfirm. New invariants start at INV-B24 and the next migration is 0017.

**Risks**
- Conflict with a binding decision: horizon 4 (as narrowed by horizon 31) kept Deduction, INV-B7 and INV-B8 unbuilt. This task builds them, so a superseding decision line is needed; the rest of that line (only a Deduction creates a DepositTransfer, capped at Outstanding) stays in force.
- Spec conflict: INV-B8 says every Deduction writes a DepositTransfer. If the spec is not corrected to the confirmed reading, a later reader may put damage money in the rent ledger. The spec's Annual Report counts Deductions as income through DepositTransfers, so that later work must read damage, cleaning and other Deductions from the deposit account.
- Horizon 31 says Arrears and the Ledger view stay rent-only for a deposit not yet received. An unpaid-rent Deduction rightly adds a DepositTransfer line and lowers Arrears; the new decision line should say so to avoid an apparent contradiction.
- Two aggregates in one transaction: a partial save of a Deduction or its undo would leave Held and the rent balance disagreeing. The Deduction must also keep a stable reference to its paired ledger entry, or undo could reverse the wrong line.
- Evidence can be lost through several separate paths (unlink, bulk link changes, delete, bulk delete), and bulk actions may remove two evidence Documents of one Deduction together. Checking Documents one at a time or missing one path would break INV-B7.
- Document links use a kind and a single numeric entity id, but deposit entries are numbered per lease. Linking by entry number alone would attach evidence to the wrong lease's Deduction. A new linkable kind also affects record labels, filters and the Link to... dialog.
- LeaseTermsQuery exposes neither the actual end date nor the end reason, and its 'ended' flag is true for Renewed, Cancelled and future-dated ends. Using that flag alone would allow settlement too early or on renewed leases.
- Changing the Held and Still to come formulas can break existing Holds or make a stored account fail to load. New date, evidence and lease-status checks belong in recording, not in restore, so a stored account always opens.
- Migration 0017 touches the landlord's only copy of money records. The deposit entry table has no columns for kind of deduction, note or paired entry, and pinned schema versions in several test files must be raised together with an upgrade test from an older vault.
- Undoing an unpaid-rent Deduction after other ledger corrections re-allocates credit and may reopen different charges than expected; this needs tests with an undone payment or charge in between.
- New commands and error kinds must be mirrored in build.rs, the handler list, capabilities, contract.ts and the pinned command count (76 today); missing one fails the gate.
- The app may not be launched by an agent, so the screens are proven only by component and command tests until the user does the hand check.
