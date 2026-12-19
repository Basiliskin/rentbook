# Horizon 30 — Documents page catches up with Expenses and Vendors

## 🎯 What are we trying to achieve?

The Documents page gets an Expense drop-down and a Vendor drop-down, and the "Link to…" list offers Expenses and Vendors too. Ticking a Property or a Unit also lists the receipts of the Expenses on it, and ticking a Vendor lists the receipts of the Expenses that name it. Rust works out every one of these lists and counts; the screen only shows them.

## 🧠 Why does this change need to happen?

Expenses and Vendors can hold Documents today, but only from their own page. On the Documents page they are invisible: the filters and "Link to…" know only Properties, Units, Leases and Tenants, so a roof-repair receipt cannot be found by ticking the building. Horizons 28 and 29 deferred this on purpose.

**At a glance**

- Phases: 3
- Complexity: Medium
- Main risk: the drop-down counts drift from what the filter lists unless both use the same Rust roll-up
- Testing focus: `inv_d22_` roll-up tests in core, the contract suite and the commands; count = filter parity (INV-D10); the `hidden` flag set only by Rust; Vitest for drop-downs, pill and Link to…

## Order of work
```
Phase 1 — Add Expense and Vendor roll-up to document filter
        ↓  (the rows need the roll-up so their counts are right)
Phase 2 — Add Expense and Vendor rows with hidden marker
        ↓  (the screen renders the rows and the hidden flag Rust now sends)
Phase 3 — Show Expense and Vendor drop-downs and Link rows
```
```mermaid
graph TD
  P1["Add Expense and Vendor roll-up to document filter (add-expense-and-vendor-roll-up)"]
  P2["Add Expense and Vendor rows with hidden marker (add-expense-and-vendor-record-rows)"]
  P3["Show Expense and Vendor drop-downs and Link rows (show-expense-and-vendor-drop-downs)"]
  P1 --> P2
  P2 --> P3
```

### Phase 1 — Add Expense and Vendor roll-up to document filter

Technical ID: `add-expense-and-vendor-roll-up` · Documents · application · medium

**Goal** — The Documents filter roll-up in rentbook-core reaches Expense receipts: ticking a Property lists Documents linked to the Property, its Units, their Leases and every Expense on the Property or its Units; ticking a Unit lists the Unit, its Leases and every Expense on that Unit; ticking a Vendor lists the Vendor and every Expense naming it, hidden or not. Expense, Lease and Tenant still reach only themselves. Per-record counts come from the same roll-up, so they always equal what the filter lists.

**Why** — Today rolled_up in crates/rentbook-core/src/documents/application/use_cases.rs sends Expense and Vendor to themselves only, and a core test pins that Property and Unit do NOT reach an Expense receipt. The landlord confirmed the new roll-up. It must live in one shared Rust function used by both the filter and the counts, or the drop-down counts drift from the listed Documents (INV-D10, the rule that a count equals what ticking that record alone lists).

**Changes**
- Add a parameter `expenses: &dyn ExpenseRepository` to browse_documents, count_documents and rolled_up, importing the port from crate::expenses::application the same way linked_entities.rs already does.
- Read every Expense once per call with expenses.list() and build an in-memory index (Expenses by property_id, by unit_id, by vendor_id) instead of nested loops; pass it to property_tree, unit_branch and rolled_up.
- Extend unit_branch to add every Expense whose unit_id is the Unit; extend property_tree to add every Expense whose property_id is the Property OR whose unit_id is one of its Units. Add a Vendor arm to rolled_up: the Vendor plus every Expense whose vendor_id is it. Leave Expense, Lease and Tenant mapping to themselves; a General Expense (no Property) is reached only by itself or its Vendor.
- In count_documents compute a count for every Vendor named by any Expense (not only Vendors with a direct Link), so a Vendor reached only through its Expenses' receipts shows the right absolute count; keep the existing fallback for other linked records. Counts stay distinct per Document, so a Document linked to both a Unit Expense and its Property counts once.
- Change the 3 callers in the same phase: the core test helper browse() and the contract-suite helper browsed<H>() switch from tx.documents() to tx.document_linking() and pass expenses; src-tauri browse_documents_in already uses document_linking() and only passes the expenses repository through.
- Replace the test property_filter_does_not_roll_up_to_an_expense_on_that_property with inv_d22_ tests in core and in the contract suite (InMemory and SQLite): Property reaches Expenses on it and on its Units; Unit reaches its Expenses; Vendor reaches Expenses naming it, hidden Vendor included; a General Expense stays out of every Property; Property P plus Vendor V (AND across drop-downs) lists only Documents reached by both; a Document linked to a Unit Expense and its Property counts once. Extend the on_record()/on_tree() fixtures with a Unit Expense, a Property-only Expense, a General Expense, and a visible and a hidden Vendor named by Expenses, and extend the inv_d10 and inv_d16 record loops to the Expense and Vendor kinds.

**Files / areas**
- `crates/rentbook-core/src/documents/application/use_cases.rs`
- `crates/rentbook-core/src/application/contract.rs`
- `src-tauri/src/commands/documents.rs`
- `src-tauri/tests/documents_commands.rs`

**How to verify**
- **Property, Unit and Vendor roll-up reaches the right Expense receipts** — The test property_filter_does_not_roll_up_to_an_expense_on_that_property no longer exists in crates/rentbook-core/src/documents/application/use_cases.rs (grep returns nothing).
- **Per-record counts equal what the filter lists, for Expense and Vendor** — inv_d10_counts_match_filter_results in use_cases.rs iterates over records of kind Expense and Vendor as well as Property, Unit, Lease and Tenant, and its fixture includes at least one Expense and one Vendor.
- **AND across drop-downs with the new kinds** — A test named inv_d22_... (or an extended inv_d14_ test) asserts that Property P plus Vendor V lists exactly the Documents reached by P AND by V: a receipt of an Expense on P naming V is listed, a receipt of an Expense on P naming another Vendor is not, and a receipt of an Expense on another Property naming V is not.
- **Roll-up stays in the core application layer, through the existing port** — browse_documents, count_documents and rolled_up in use_cases.rs take `expenses: &dyn ExpenseRepository` imported from crate::expenses::application; ports.rs in crates/rentbook-core/src/expenses/application is unchanged (git diff shows no change).

**Done when** — cargo test --workspace --locked passes with new inv_d22_ roll-up tests in crates/rentbook-core (core and contract suite) proving Property, Unit and Vendor reach the right Expense receipts and counts equal filter results. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g7: no new crate dependency; ExpenseRepository is an existing core port.
- g19: Expenses are read through the existing port, in memory; no SQL outside store, no migration.
- g17: new roll-up invariant tested under the inv_d22_ prefix; inv_d10 parity tests extended to the new kinds.
- g16: fixture Vendors and Expenses use invented names such as 'Invented Plumbing'.
- g13: the roll-up and counts are computed in Rust, never in the UI.
- g1: no command added or changed in registration; the pinned command count is unchanged.
- g2: no command parameter or DTO field is added in this phase.
- g3: no DTO shape changes in this phase, so contract.ts is unchanged.
- g5: no plugin or dependency change in src-tauri.

<details><summary>Reference — full rubric</summary>

#### roll-up-reaches-expense-receipts (minScore 8)

rolled_up in crates/rentbook-core/src/documents/application/use_cases.rs sends a Property to itself, its Units, their Leases and every Expense whose property_id is the Property or whose unit_id is one of its Units; a Unit to itself, its Leases and every Expense whose unit_id is that Unit; a Vendor to itself and every Expense whose vendor_id is it, hidden Vendor included; Expense, Lease and Tenant reach only themselves. 10 = every arm proven by a named inv_d22_ test in both the core module and the contract suite, including the edge cases below; 8 = all arms proven, one edge case only in one suite; minScore is the acceptable bar.

Pass criteria:
- The test property_filter_does_not_roll_up_to_an_expense_on_that_property no longer exists in crates/rentbook-core/src/documents/application/use_cases.rs (grep returns nothing).
- A test named inv_d22_... in use_cases.rs asserts that browsing with only Property P ticked lists a Document linked only to an Expense on a Unit of P AND a Document linked only to an Expense on P with no Unit.
- A test named inv_d22_... asserts that ticking Unit U lists a Document linked to an Expense on U but NOT a Document linked to an Expense on a sibling Unit or on the Property with no Unit.
- A test named inv_d22_... asserts that ticking Vendor V lists a Document linked to an Expense naming V, for a visible Vendor and separately for a hidden Vendor (Vendor::is_hidden() true).
- A test named inv_d22_... asserts that a Document linked only to a General Expense (no Property) is listed by no Property filter, but is listed by its own Expense and by the Vendor that Expense names.
- A test named inv_d22_... asserts that ticking an Expense lists only Documents linked to that Expense (the Expense does not roll up to its Property or Vendor).
- The contract suite in crates/rentbook-core/src/application/contract.rs has inv_d22_ functions registered in its test list, so they run against both the InMemory and the SQLite unit of work; cargo test --workspace --locked runs them in both.

Failure examples:
- property_tree adds Expenses on the Property's Units but forgets Expenses with property_id = P and unit_id = None, so a roof-repair receipt on the whole building never appears under the Property.
- The Vendor arm filters the Vendor list through is_hidden() (copied from the Expense form picker), so a hidden Vendor's past receipts vanish from the Vendor filter.
- unit_branch matches Expenses by property_id instead of unit_id, so ticking one Unit lists receipts for every Unit in the building.
- Tests exist only in the core module, so the SQLite store's expense list() ordering or staged-row behaviour is never exercised by the roll-up.

#### counts-equal-filter-for-new-kinds (minScore 8)

count_documents uses the same roll-up as browse_documents, so the count for every Property, Unit, Expense and Vendor equals the number of distinct Documents ticking that record alone lists (INV-D10), including a Vendor that has no direct Link and is reached only through its Expenses. 10 = inv_d10 loops cover every kind with fixtures that hit the double-reach and Vendor-without-direct-link cases; 8 = loops extended but one of those cases missing.

Pass criteria:
- inv_d10_counts_match_filter_results in use_cases.rs iterates over records of kind Expense and Vendor as well as Property, Unit, Lease and Tenant, and its fixture includes at least one Expense and one Vendor.
- A test asserts that the count for a Vendor with NO Document linked directly to it, whose Expense has one receipt, is 1 (not 0, which is what the 'linked.keys()' fallback alone would give).
- A test asserts that a Document linked to both an Expense on Unit U and to Property P counts once in P's count and once in U's count (distinct per Document).
- There is exactly one function computing the set of records a ticked record reaches (rolled_up and its helpers); count_documents calls it or the same property_tree/unit_branch helpers, and no second Expense-matching loop exists in count_documents (read the diff).

Failure examples:
- count_documents keeps iterating only linked.keys() for non-Property records, so a Vendor reached only via its Expenses shows count 0 in the drop-down while ticking it lists two receipts.
- Counts sum per-link hits instead of distinct DocumentIds, so a receipt linked to both a Unit Expense and its Property counts 2 under the Property.
- A separate expense-index walk is written for counts with a subtly different match (property_id only), so counts drift from the filter for Unit Expenses.

#### and-across-kinds-still-holds (minScore 7)

Ticking records of different kinds still narrows (AND) and ticking several of one kind widens (OR) when Expense and Vendor take part. 10 = both directions tested with the new kinds in core and contract suite; 8 = AND case tested, OR-within-Vendor case missing.

Pass criteria:
- A test named inv_d22_... (or an extended inv_d14_ test) asserts that Property P plus Vendor V lists exactly the Documents reached by P AND by V: a receipt of an Expense on P naming V is listed, a receipt of an Expense on P naming another Vendor is not, and a receipt of an Expense on another Property naming V is not.
- A test asserts that ticking two Vendors lists the union of their Expenses' receipts.
- inv_d16_ tests (core use_cases.rs inv_d16_unlinked_with_a_record_of_any_kind_is_refused) loop over Expense and Vendor kinds as well and assert Unlinked with such a record is refused.

Failure examples:
- Vendor roll-up results are merged into the Property group in the BTreeMap keyed by kind, turning Property AND Vendor into an OR.
- inv_d16 loop is left at the four old kinds, so nothing proves Unlinked + Vendor is refused.

#### core-layer-and-port-discipline (minScore 8)

The roll-up reads Expenses only through the existing ExpenseRepository port (list()), once per call, in crates/rentbook-core; no SQL, no new port method, no store change, no new dependency, and no roll-up logic in src-tauri or ui. 10 = single list() per browse call with an index, no other layer touched beyond passing the repository; 8 = correct layering, list() called more than once per call.

Pass criteria:
- browse_documents, count_documents and rolled_up in use_cases.rs take `expenses: &dyn ExpenseRepository` imported from crate::expenses::application; ports.rs in crates/rentbook-core/src/expenses/application is unchanged (git diff shows no change).
- git diff shows no change under crates/rentbook-store/src/ (no new query, no migration).
- expenses.list() is called a bounded number of times per browse_documents call (not once per Property or per Unit): grep the diff for `.list()` inside property_tree/unit_branch loops returns nothing.
- In src-tauri/src/commands/documents.rs the only change for this phase at browse_documents_in is passing `expenses` to use_cases::browse_documents; grep for property_id()/unit_id()/vendor_id() matching in src-tauri/src/commands/documents.rs finds no new roll-up code.
- The two other callers (the browse() helper in use_cases.rs tests and browsed<H>() in contract.rs) call tx.document_linking() instead of tx.documents().

Failure examples:
- A new ExpenseRepository::on_property(id) method is added to the port and implemented in the store with SQL, widening the port for one caller.
- unit_branch calls expenses.list() for each Unit, so a 20-unit portfolio reads the Expense table 20+ times per browse.
- The Vendor arm is implemented in src-tauri by post-filtering browse results, leaving core rolled_up unaware of Vendors.

Healer hint: If counts and filter disagree for a Vendor, the cause is almost always count_documents still deriving non-Property counts only from linked.keys(); iterate every Vendor named by an Expense (and every Expense) through the same rolled_up helper.

</details>

### Phase 2 — Add Expense and Vendor rows with hidden marker

Technical ID: `add-expense-and-vendor-record-rows` · Documents · interface · medium

**Goal** — browse_documents returns, after the Tenant rows, one flat depth-0 record row per Expense, newest paid first (label from expense_label, parent label the Property address or 'General') and then one per Vendor (label is its current name), hidden Vendors included, each carrying a new Rust-set boolean `hidden` that is true only for a hidden Vendor; the TypeScript contract mirrors the new field.

**Why** — The Documents page drop-downs and the Link to… dialog render only the record rows Rust sends, and today record_rows in src-tauri/src/commands/documents.rs emits nothing for Expenses or Vendors. The UI must not work out which Vendors are hidden itself, so the marker has to come on the row. Changing the Rust RecordRowDto, its TypeScript mirror and every UI test fixture that builds one must happen together or the UI typecheck breaks.

**Changes**
- Add `hidden: bool` to RecordRowDto (serialised camelCase as `hidden`); set it false in the shared row builder for Property, Unit, Lease and Tenant rows.
- In record_rows, after the Tenant loop push one depth-0 row per Expense from Records.expenses, newest paid first (ties by id descending), with label expense_label(...) and parent_label the Property address label or 'General' for a General Expense, then one depth-0 row per Vendor from Records.vendors with label vendor.name() and hidden = vendor.is_hidden(); counts come from browse.counts.of(...) like every other row.
- Update the doc comment on record_rows to describe the new order.
- Mirror the field in ui/src/ipc/contract.ts RecordRowDto as `hidden: boolean`, and add `hidden: false` to every RecordRowDto literal in the 5 UI test files (PreviewWindow.test.tsx is easy to miss).
- Flip the command tests at documents_commands.rs ~1994 and ~2035 that assert no 'expense'/'vendor' rows: they now expect the rows. Add a shape test for Expense and Vendor rows (kind, depth 0, Rust label, hidden true only for the hidden Vendor), and add Expenses and a visible and a hidden Vendor to the filed_records fixture so inv_d10_every_count_is_what_choosing_that_record_lists covers the new rows; add inv_d22_ command tests for a Property and a Vendor filter reaching Expense receipts.
- Reuse expense_label from src-tauri/src/commands/expenses.rs (pub(super), visible in the commands module); change its visibility only if the compiler requires it.

**Files / areas**
- `src-tauri/src/commands/documents.rs`
- `src-tauri/tests/documents_commands.rs`
- `ui/src/ipc/contract.ts`
- `ui/src/screens/DocumentsScreen.test.tsx`
- `ui/src/screens/DocumentsScreen.upload.test.tsx`
- `ui/src/screens/DocumentsScreen.selection.test.tsx`
- `ui/src/screens/DocumentLinkDialog.test.tsx`
- `ui/src/screens/PreviewWindow.test.tsx`
- `src-tauri/src/commands/expenses.rs`

**How to verify**
- **Expense rows: order, label and Property-or-General detail from Rust** — The assertions `browse.records.iter().all(|row| row.kind != "expense")` and `... != "vendor"` in src-tauri/tests/documents_commands.rs are gone and replaced by assertions that the rows exist.
- **Vendor rows carry a Rust-set hidden flag** — RecordRowDto in src-tauri/src/commands/documents.rs has a field `pub hidden: bool` under the existing #[serde(rename_all = "camelCase")].
- **Counts on Expense and Vendor rows equal what choosing them lists** — The filed_records fixture in src-tauri/tests/documents_commands.rs adds at least one Expense on a Unit, one General Expense, one visible Vendor and one hidden Vendor named by Expenses, each with at least one Document.
- **TypeScript contract mirrors the new field, no UI logic added** — ui/src/ipc/contract.ts RecordRowDto has `hidden: boolean;` next to `parentLabel: string | null;`.

**Done when** — cargo test --workspace --locked and npm --prefix ui run typecheck both pass with browse_documents returning Expense and Vendor record rows whose `hidden` field is true only for hidden Vendors. Every check under *How to verify* passes its bar.

**Depends on** — Add Expense and Vendor roll-up to document filter

**Guards**
- g1: no new command; build.rs COMMANDS, generate_handler!, capabilities and the pinned count are unchanged.
- g2: the new field is named `hidden`, holding no path/dir/folder fragment, and is a bool.
- g3: RecordRowDto changes in Rust and ui/src/ipc/contract.ts in the same phase, with all fixtures updated.
- g13: labels (expense_label, Vendor name) and the hidden flag are set in Rust.
- g16: fixtures use invented names and example.test emails.
- g17: new command-level roll-up tests named inv_d22_.
- g4: test fixtures only under ui/src; no inline style added.
- g5: no plugin or dependency change in src-tauri.
- g10: ui typecheck, tests and build run as gates after the fixture updates.
- g21: no screen markup changes in this phase; only test fixtures under ui/src/screens.
- g19: rows are built from Records already loaded through core ports; no SQL outside store, forbid(unsafe_code) untouched.
- g20: only test fixtures change under ui/src; no destructive action, no window.confirm/alert/prompt.

<details><summary>Reference — full rubric</summary>

#### expense-rows-order-and-labels (minScore 8)

record_rows emits, after the Tenant rows, one depth-0 row per Expense ordered newest paid_on first with ties broken by id descending, label = expense_label(expense), parent_label = the Property address label or the exact text 'General' for an Expense with no Property; then Vendor rows. 10 = order, tie-break, both detail cases and Unit-Expense detail asserted in a command test; 8 = order and both detail cases asserted, tie-break untested.

Pass criteria:
- The assertions `browse.records.iter().all(|row| row.kind != "expense")` and `... != "vendor"` in src-tauri/tests/documents_commands.rs are gone and replaced by assertions that the rows exist.
- A command test in src-tauri/tests/documents_commands.rs records at least three Expenses with different paid_on dates entered out of order plus two with the same date, and asserts the Expense rows' ids come out newest paid first, same-date ones by id descending.
- The same or another test asserts an Expense row has kind "expense", depth 0, label equal to the expense_label text (e.g. "Property tax — 2026-03-10 — 125.00 ILS" form), parentLabel equal to the Property address for an Expense on a Property (also when it is on a Unit), and parentLabel == Some("General") for a General Expense.
- A test asserts the row order by kind is: all Property/Unit/Lease rows, then Tenant rows, then Expense rows, then Vendor rows.
- The doc comment on record_rows in src-tauri/src/commands/documents.rs mentions Expenses and Vendors and their order.

Failure examples:
- Expense rows reuse Records.expenses as loaded (id order, per the Records doc comment 'expenses and vendors by id'), so a receipt paid last week sits below one from 2024.
- parent_label uses the Unit label for a Unit Expense instead of the Property address, or None for a General Expense, so the UI shows no detail.
- Sorting by paid_on descending with a stable sort but no id tie-break, so same-day Expenses come out oldest id first.

#### vendor-rows-and-hidden-flag (minScore 8)

Every Vendor, hidden ones included, gets a depth-0 row labelled with its current name, and RecordRowDto gains `hidden: bool` (serialised `hidden`) that is true only for a Vendor whose is_hidden() is true and false for every Property, Unit, Lease, Tenant and Expense row. 10 = asserted for a visible Vendor, a hidden Vendor and at least one row of every other kind; 8 = Vendor cases asserted, other kinds only implicitly false.

Pass criteria:
- RecordRowDto in src-tauri/src/commands/documents.rs has a field `pub hidden: bool` under the existing #[serde(rename_all = "camelCase")].
- A command test asserts that with one visible and one hidden Vendor both appear as rows with kind "vendor", depth 0, label equal to the Vendor name, and hidden == true only on the hidden one.
- A command test asserts hidden == false on every non-Vendor row returned by browse_documents (e.g. `assert!(rows.iter().filter(|r| r.kind != "vendor").all(|r| !r.hidden))`).
- Renaming a Vendor and browsing again shows the new name in its row label (label is the current name, not a stored copy).

Failure examples:
- Hidden Vendors are skipped in record_rows (mirroring the Expense form picker), so a receipt linked to a hidden Vendor can no longer be found through the Vendor drop-down.
- hidden is set from a name check or left default false for Vendor rows because the shared row closure was not given the flag.
- The field is added as Option<bool> and serialises null for non-Vendor rows, breaking the TS `hidden: boolean` mirror.

#### counts-on-new-rows-match-filter (minScore 7)

The count on every Expense and Vendor row comes from browse.counts.of(...) and equals what browsing with that row alone ticked lists. 10 = inv_d10 command test covers new kinds with the hidden-Vendor and Property-reaches-Expense cases and inv_d22 command tests exist; 8 = inv_d10 extended, inv_d22 command tests thin.

Pass criteria:
- The filed_records fixture in src-tauri/tests/documents_commands.rs adds at least one Expense on a Unit, one General Expense, one visible Vendor and one hidden Vendor named by Expenses, each with at least one Document.
- inv_d10_every_count_is_what_choosing_that_record_lists passes and iterates over every row of browse.records, so the new expense and vendor rows are checked by it.
- Tests named inv_d22_... in src-tauri/tests/documents_commands.rs assert that a Property filter and a Vendor filter, passed through the browse_documents command, list the receipt of an Expense on that Property / naming that Vendor.

Failure examples:
- filed_records gets Expenses but no Documents linked to them, so inv_d10 compares 0 with 0 and proves nothing.
- Only a visible Vendor is added to the fixture, so a count bug specific to hidden Vendors goes unnoticed.

#### contract-mirror-and-fixtures (minScore 8)

ui/src/ipc/contract.ts RecordRowDto gains `hidden: boolean`, every RecordRowDto literal in UI tests sets it, and no screen code computes hidden state, labels or the 'General' detail. 10 = mirror plus all five fixture files updated plus no screen source change; 8 = mirror and fixtures, a stray non-test UI edit.

Pass criteria:
- ui/src/ipc/contract.ts RecordRowDto has `hidden: boolean;` next to `parentLabel: string | null;`.
- Every object literal with `parentLabel:` in ui/src/screens/DocumentsScreen.test.tsx, DocumentsScreen.upload.test.tsx, DocumentsScreen.selection.test.tsx, DocumentLinkDialog.test.tsx and PreviewWindow.test.tsx also has `hidden:` (grep -c 'parentLabel:' equals grep -c 'hidden:' for the record-row literals in each file).
- git diff for this phase shows no change to non-test files under ui/src/screens/ (DocumentFilterBar.tsx, DocumentLinkDialog.tsx, PreviewWindow.tsx, DocumentsScreen.tsx, recordRefs.ts untouched).
- grep -rn "is_hidden\|isHidden\|'General'\|\"General\"" ui/src/screens/Document*.tsx ui/src/screens/PreviewWindow.tsx ui/src/screens/recordRefs.ts (non-test) finds nothing new.

Failure examples:
- PreviewWindow.test.tsx record fixtures are missed, so npm --prefix ui run typecheck fails on missing property `hidden`.
- The field is made optional (`hidden?: boolean`) in contract.ts to avoid touching fixtures, so the mirror no longer states that Rust always sends it.

Healer hint: If ordering tests fail, sort a cloned Vec of Records.expenses by (Reverse(paid_on), Reverse(id)) inside record_rows rather than changing Records::load, since link_labels and other users rely on the loaded order.

</details>

### Phase 3 — Show Expense and Vendor drop-downs and Link rows

Technical ID: `show-expense-and-vendor-drop-downs` · Documents · interface · small

**Goal** — The Documents page filter bar has an Expense drop-down and a Vendor drop-down that follow the existing record-filter rules (OR within one, AND across, Unlinked disables and clears them), and both the Vendor drop-down and the Link to… dialog show a 'hidden' pill on rows whose Rust `hidden` field is true.

**Why** — Once Rust sends Expense and Vendor rows, the filter bar still shows only four drop-downs because RECORD_KINDS in DocumentFilterBar.tsx is a static list, and neither the drop-down option nor the Link to… dialog has a slot for the hidden marker. This phase only renders what Rust returns; it computes no roll-up, count or label.

**Changes**
- Read docs/design-guide.md before editing the screen.
- Add {kind:'expense', label:'Expense', rollsUp:false} and {kind:'vendor', label:'Vendor', rollsUp:true} to RECORD_KINDS after Tenant; give the Vendor drop-down a note such as 'Includes its Expenses.' if the existing 'Includes everything under it.' would mislead.
- In the drop-down Option and in DocumentLinkDialog rows render <span className="pill pill-ended">hidden</span> when row.hidden is true, reusing the existing pill classes; any extra spacing CSS goes in ui/src/styles/screens/documents.css (184 lines), no inline style.
- Pass the row's Rust `parentLabel` through ui/src/screens/DocumentLinkDialog.tsx, which drops it today: show it beside an Expense row's label (Property address or 'General') so similar Expenses on different Properties can be told apart.
- Change the DocumentLinkDialog search placeholder from 'Search properties, units, leases and tenants' to include expenses and vendors.
- Add Vitest tests: the Expense and Vendor drop-downs list the rows Rust sent with their counts; Unlinked disables and clears them; the hidden pill shows for a hidden Vendor in the drop-down and in Link to…; Link to… lists Expense and Vendor rows and links them; a drop or Add files with only one ticked Expense (or Vendor) targets that record.

**Files / areas**
- `ui/src/screens/DocumentFilterBar.tsx`
- `ui/src/screens/DocumentLinkDialog.tsx`
- `ui/src/screens/DocumentsScreen.test.tsx`
- `ui/src/screens/DocumentLinkDialog.test.tsx`
- `ui/src/styles/screens/documents.css`

**How to verify**
- **Expense and Vendor drop-downs follow the record-filter rules** — RECORD_KINDS in ui/src/screens/DocumentFilterBar.tsx contains entries for kind "expense" (label "Expense") and kind "vendor" (label "Vendor") after the Tenant entry.
- **'hidden' pill and Expense/Vendor rows in Link to…** — A Vitest test asserts a vendor row with hidden: true shows the text 'hidden' in the Vendor drop-down and a row with hidden: false does not.
- **No roll-up, count, label or hidden logic in ui/src** — grep -rnE "vendorId|propertyId|unitId|paidOn|isHidden" ui/src/screens/DocumentFilterBar.tsx ui/src/screens/DocumentLinkDialog.tsx ui/src/screens/recordRefs.ts returns nothing.
- **className-only styling and glossary wording** — grep -n 'style={' ui/src/screens/DocumentFilterBar.tsx ui/src/screens/DocumentLinkDialog.tsx shows no new match in the diff.

**Done when** — npm --prefix ui test passes with new Vitest tests showing the Expense and Vendor drop-downs, the 'hidden' pill on hidden Vendors, and Expense and Vendor rows in the Link to… dialog. Every check under *How to verify* passes its bar.

**Depends on** — Add Expense and Vendor rows with hidden marker

**Guards**
- g13: the UI filters browsed.records by kind and reads row.hidden; it computes no roll-up, count, label or hidden state.
- g4: styling by className only, reusing 'pill pill-ended'; no inline style.
- g21: drop-down labels 'Expense' and 'Vendor' and marker text 'hidden' follow GLOSSARY (Hidden vendor); design-guide.md read first.
- g20: no new destructive action and no window.confirm/alert/prompt; link/unlink keeps its all-or-nothing behaviour.
- g10: ui typecheck, tests and build run as gates.

<details><summary>Reference — full rubric</summary>

#### expense-and-vendor-drop-downs-behave (minScore 8)

The filter bar shows an Expense drop-down and a Vendor drop-down after Tenant, listing exactly the rows of that kind Rust returned with their Rust counts, OR within one and AND across (expressed by the query sent to browse_documents), disabled and cleared by Unlinked. 10 = every rule has its own Vitest test including the query payload and the clear-on-Unlinked; 8 = rows, counts and Unlinked tested, payload for combined kinds untested.

Pass criteria:
- RECORD_KINDS in ui/src/screens/DocumentFilterBar.tsx contains entries for kind "expense" (label "Expense") and kind "vendor" (label "Vendor") after the Tenant entry.
- A Vitest test in ui/src/screens/DocumentsScreen.test.tsx renders browse records containing expense and vendor rows and asserts both drop-downs list those rows' labels and counts exactly as given in the fixture.
- A test ticks one Expense and one Vendor and asserts the mocked browse_documents call receives both records in its query (the UI sends picks; it does not filter documents itself).
- A test chooses Unlinked and asserts the Expense and Vendor drop-downs are disabled and their ticks are cleared from the next browse_documents query.
- A test with exactly one ticked Expense (and one with one ticked Vendor) asserts that Add files / drop targets that record (the upload link is kind expense / vendor with that id).
- If the Vendor drop-down shows a roll-up note, its text says it includes its Expenses; the Expense drop-down shows no 'Includes everything under it.' note.

Failure examples:
- Vendor is added with rollsUp: true and inherits 'Includes everything under it.', which misleads: a Vendor has nothing 'under it' but its Expenses.
- The Unlinked handler clears picks by an explicit list of the four old kinds, so a ticked Vendor survives Unlinked and the command refuses with UnlinkedWithRecord.
- Tests assert the drop-down renders but not the counts, so a regression showing the wrong count field passes.

#### hidden-pill-and-link-dialog-rows (minScore 8)

The Vendor drop-down option and the Link to… dialog row show <span className="pill pill-ended">hidden</span> exactly when row.hidden is true; Link to… lists Expense and Vendor rows, shows an Expense row's Rust parentLabel (Property address or 'General') as its detail, and links them. 10 = pill presence and absence asserted in both places, detail shown, link payload asserted; 8 = pill asserted in both places, detail not shown in the dialog.

Pass criteria:
- A Vitest test asserts a vendor row with hidden: true shows the text 'hidden' in the Vendor drop-down and a row with hidden: false does not.
- A test in ui/src/screens/DocumentLinkDialog.test.tsx asserts the same pill presence/absence for Vendor rows in the Link to… list.
- A test in DocumentLinkDialog.test.tsx asserts that an expense row with parentLabel "General" shows 'General' next to its label and one with a Property address shows that address (the text comes from the fixture's parentLabel, not a UI literal).
- A test stages an Expense and a Vendor in Link to…, clicks Apply, and asserts the mocked link command receives changes with kind "expense" and kind "vendor" and the fixture ids.
- The search placeholder in ui/src/screens/DocumentLinkDialog.tsx names expenses and vendors (no longer exactly 'Search properties, units, leases and tenants').

Failure examples:
- The pill is added to the drop-down only; Link to… shows hidden and visible Vendors identically.
- DocumentLinkDialog renders only record.label (as it does today), so two 'Repair — 2026-03-10 — 80.00 ILS' rows on different Properties are indistinguishable.
- The pill is shown when the row label matches a 'hidden' string or kind === 'vendor', instead of reading row.hidden.

#### ui-renders-only-what-rust-returns (minScore 8)

The interface layer renders browsed.records as given: it filters rows by kind and reads row.hidden, row.count, row.label and row.parentLabel, and computes nothing else (ADR 0001, g13). 10 = all greps clean and no new helper in recordRefs.ts; 8 = greps clean, a small presentational helper added.

Pass criteria:
- grep -rnE "vendorId|propertyId|unitId|paidOn|isHidden" ui/src/screens/DocumentFilterBar.tsx ui/src/screens/DocumentLinkDialog.tsx ui/src/screens/recordRefs.ts returns nothing.
- grep -rn '"General"' ui/src/screens/DocumentFilterBar.tsx ui/src/screens/DocumentLinkDialog.tsx returns nothing (the word comes only from Rust's parentLabel).
- No code in ui/src/screens/Document*.tsx sorts, counts or groups expense/vendor rows: grep -nE "\.sort\(|\.reduce\(" on those files shows no new matches in the diff.
- No invoke of list_expenses or list_vendors is added to DocumentsScreen.tsx, DocumentFilterBar.tsx or DocumentLinkDialog.tsx.

Failure examples:
- The UI calls list_vendors to find which Vendors are hidden and cross-references by id instead of reading row.hidden.
- The UI sorts Expense rows by date parsed out of the label to get newest first.
- Ticking a Property in the UI also auto-ticks its Expenses in local state, duplicating the Rust roll-up.

#### styling-and-wording (minScore 7)

The pill reuses the existing 'pill pill-ended' classes; any spacing goes in ui/src/styles/screens/documents.css; no inline style; UI text uses Expense, Vendor and 'hidden' and none of the GLOSSARY _Avoid_ terms. 10 = no new inline style, CSS only in documents.css, wording clean; 8 = one redundant CSS rule.

Pass criteria:
- grep -n 'style={' ui/src/screens/DocumentFilterBar.tsx ui/src/screens/DocumentLinkDialog.tsx shows no new match in the diff.
- The pill markup uses className="pill pill-ended ..." as in ui/src/screens/VendorsScreen.tsx; new CSS, if any, is only in ui/src/styles/screens/documents.css.
- grep -niE "supplier|contractor|payee|archived|inactive" on the changed UI files finds nothing new.

Failure examples:
- The pill text is 'Archived' or 'inactive', contradicting the GLOSSARY term Hidden vendor.
- Spacing for the pill is added via style={{ marginLeft: 4 }} in the dialog row.

Healer hint: If the Unlinked tests fail for the new drop-downs, make the clear/disable path iterate RECORD_KINDS instead of a hard-coded kind list, and if Link to… tests fail on detail, render record.parentLabel in a <small> beside the label for depth-0 rows.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: core browse_documents / count_documents / rolled_up signatures | present. browse_documents(documents, properties, leases, query) at use_cases.rs:158-182; private count_documents (184-231), rolled_up (233-248), property_tree (253-265), unit_branch (268-274) take only properties and leases. rolled_up sends Lease, Tenant, Expense, Vendor to {target} (244). count_documents computes Property/Unit via property_tree/unit_branch then falls back to rolled_up for other linked records (213-218). | crates/rentbook-core/src/documents/application/use_cases.rs | Add expenses: &dyn ExpenseRepository to browse_documents, count_documents, rolled_up; build one index per call from one expenses.list() (by property_id, unit_id, vendor_id); use it in property_tree/unit_branch and a Vendor arm so filter and counts share one roll-up source (INV-D10). |
| needs: ExpenseRepository list-all read | present. ports.rs:12-23 has get, save, remove, list() (every expense, id order), names_vendor. Expense has property_id(), unit_id(), vendor_id() (expense.rs:86,90,110). | crates/rentbook-core/src/expenses/application/ports.rs | Read via list() and index in memory; no new store method, SQL or migration. |
| needs: UnitOfWorkTransaction accessor with ExpenseRepository | present. tx.documents() returns (documents, properties, leases, tenants) (unit_of_work.rs:77-85); tx.document_linking() returns (documents, properties, leases, tenants, expenses, vendors) (102-110; store impl 150). | crates/rentbook-core/src/application/unit_of_work.rs | No trait change; browse callers switch to document_linking() and pass expenses; leave tx.documents() unchanged. |
| needs: every caller of browse_documents | present. 3 call sites: core test helper browse() use_cases.rs:921-929 (tx.documents()); contract suite helper browsed<H>() application/contract.rs:1451-1465 (tx.documents(); runs on InMemory and SQLite); src-tauri browse_documents_in commands/documents.rs:385-413 (already document_linking(), expenses in scope). | crates/rentbook-core/src/application/contract.rs | Signature change touches exactly these 3 places, in the same phase as the core change. |
| conflict: core test pins the opposite roll-up | property_filter_does_not_roll_up_to_an_expense_on_that_property (use_cases.rs:1057-1071) asserts browsing Property 1 / Unit 1 is empty when a receipt is linked to Expense 1 on unit 1. | crates/rentbook-core/src/documents/application/use_cases.rs | Replace it with the positive Property/Unit→Expense roll-up test under an INV id, plus a General Expense staying out of every Property. |
| conflict: command tests assert no expense/vendor record rows | documents_commands.rs:1994 asserts browse.records has no 'expense' rows; :2035 the same for 'vendor'. | src-tauri/tests/documents_commands.rs | Flip both to expect the rows with Rust-built label and the hidden flag for vendors. |
| existing INV-D roll-up/count tests | Core: inv_d8_property_filter_rolls_up_units_and_leases (1041), inv_d9_unit_filter_rolls_up_leases_and_tenant_is_direct (1074), inv_d10_counts_match_filter_results (1096; record list 1019-1027 covers 4 old kinds), inv_d16_unlinked_with_a_record_of_any_kind_is_refused (1169; 4 old kinds). Fixtures on_record() (483-539, Expense 1 on unit 1, Vendor 1) and on_tree() (957-1038, no expenses/vendors). Contract: inv_d14_ticks_widen_within_a_kind_and_narrow_across_kinds (1490), FiledTree fixture. Commands: inv_d8 (1149), inv_d9 (1162,1172), inv_d10_every_count_is_what_choosing_that_record_lists (1213; iterates every row so covers new rows automatically), inv_d14 (1353), inv_d16 (1447), filed_records (1052-1083). Highest id in code: inv_d21. | crates/rentbook-core/src/documents/application/use_cases.rs | Extend fixtures with a Unit Expense, a Property-only Expense, a General Expense, and a visible and a hidden Vendor named by Expenses; extend inv_d10 and inv_d16 loops; add AND-across (Property + Vendor) and dedupe tests; new id INV-D22 for Expense/Vendor roll-up. |
| needs: INV id for filter roll-up in spec | missing in spec §6.5 (only INV-D1). INV-D2..D21 live in horizon roadmaps and test names: D8 property roll-up, D9 unit/tenant, D10 counts = filter, D14 OR/AND. | docs/Rentbook — Personal Lease & Rent Manager.md | Introduce INV-D22 for Expense/Vendor roll-up and keep INV-D10 as parity; state it in the decision line. |
| needs: INV-E1 unit Expense carries property_id | present, application layer only: check_ownership expenses/application/use_cases.rs:52-67 refuses UnitWithoutProperty and UnitNotOnProperty; aggregate and migration 0012 do not enforce it; no move-unit use case exists. | crates/rentbook-core/src/expenses/application/use_cases.rs | Property tree should include Expenses whose property_id == P OR whose unit_id is one of P's units — cheap and robust. |
| needs: src-tauri Records loads expenses and vendors | present. Records {properties, leases, tenants, expenses, vendors} loaded in Records::load (documents.rs:472-505). link_labels names Expense via expense_label and Vendor via name (543-556). record_rows (561-614) emits Property(0)→Unit(1)→Lease(2)→Tenant(0), nothing for Expense/Vendor. RecordRowDto (89-98) = {kind, id, label, depth, count, parent_label}. expense_label pub(super) in commands/expenses.rs:303-310 ('<category> — <date> — <amount>'), imported at documents.rs:28. Vendor::is_hidden() at vendor.rs:94. | src-tauri/src/commands/documents.rs | Add hidden: bool to RecordRowDto (false except hidden Vendors); after Tenants push Expense rows (depth 0, expense_label) then Vendor rows (depth 0, name, hidden); no new command. |
| needs: exact-shape record-row command test | present. records_nest_units_under_properties_and_leases_under_units_then_tenants (documents_commands.rs:1246-1300) projects (kind, depth, label, parent_label); adding a struct field does not break it. | src-tauri/tests/documents_commands.rs | Add a separate shape test for Expense and Vendor rows including hidden. |
| needs: contract.ts RecordRowDto and UI fixtures | present. contract.ts:270-277 RecordRowDto {kind,id,label,depth,count,parentLabel}; DocumentEntityKind includes expense\|vendor (243). RecordRowDto literals: DocumentsScreen.test.tsx:14-17,148-150; DocumentsScreen.upload.test.tsx:13-15; DocumentsScreen.selection.test.tsx:281,299; DocumentLinkDialog.test.tsx:14-18,179-184; PreviewWindow.test.tsx:17-18. | ui/src/ipc/contract.ts | Add hidden: boolean; update all 5 test files in the same phase as the Rust DTO change (PreviewWindow.test.tsx easy to miss). |
| needs: DocumentFilterBar record drop-downs | present. RECORD_KINDS (DocumentFilterBar.tsx:23-28) static {kind,label,rollsUp}; rollsUp only shows note 'Includes everything under it.' (209). Drop-downs filter browsed.records by kind (186). Unlinked disables all record drop-downs (191) and clears records (147-148). Option renders label, parentLabel detail, count; no marker slot. | ui/src/screens/DocumentFilterBar.tsx | Add {expense,'Expense',rollsUp:false} and {vendor,'Vendor',rollsUp:true}; Unlinked rules apply for free; Option gets a 'hidden' pill from row.hidden; Vendor note wording may differ. |
| needs: drop / Add files target | present, kind-agnostic: dropTarget(picks) in DocumentsScreen.tsx:45-60; Rust attach existence check covers Expense and Vendor. | ui/src/screens/DocumentsScreen.tsx | No code change; add Vitest coverage for a drop with one ticked Expense or Vendor. |
| needs: Link to… dialog | present. DocumentLinkDialog renders every records row (from DocumentsScreen.tsx:298,308 and PreviewWindow.tsx:348) via matchingRecords (recordRefs.ts); placeholder hard-coded 'Search properties, units, leases and tenants' (87); no marker. bulk_link_documents all or nothing; linking already accepts Expense and Vendor. | ui/src/screens/DocumentLinkDialog.tsx | Rows appear once Rust emits them; update placeholder, render 'hidden' marker from record.hidden; Vitest rows for expense and vendor incl. hidden. |
| needs: superseding decision for h26 roll-up and h28 deferral | decided by the user at Step 0 this run; decisions.md line 175 (h26) and 204 (h28) to be superseded. | docs/roadmaps/rentbook/decisions.md | PLAN output writes the superseding decision lines. |
| conflict: working tree not clean; horizon-29 UI files uncommitted | HEAD 56a1280; VendorsScreen/VendorForm/tests/vendors.css untracked; Expense*/Shell/Sidebar/css/h29 docs modified. The 'pill pill-ended' hidden marker precedent is in untracked VendorsScreen.tsx:207. | ui/src/screens/VendorsScreen.tsx | User commits h29 before phase 1; reuse 'pill pill-ended' class for the marker. |
| guard g13: UI computes nothing | Roll-up, counts, labels in Rust today; only UI hint is rollsUp note text. | ui/src/screens/DocumentFilterBar.tsx | Roll-up in core; hidden marker from RecordRowDto.hidden only; expense labels from expense_label. |
| guard g3: DTO mirrored | RecordRowDto serialised camelCase; new field serialises as hidden. | ui/src/ipc/contract.ts | Rust and TS RecordRowDto change in the same phase. |
| guard g1: command count pin | No new command needed. | src-tauri/src/lib.rs | Pinned count unchanged. |
| guard g2: no path-like names | 'hidden' contains no path/dir/folder. | src-tauri/tests/no_path_commands.rs | Keep the field name 'hidden'. |
| guard g7/g19: core deps and layering | documents application already imports expenses::application ports (linked_entities.rs:3). | crates/rentbook-core/src/documents/application/linked_entities.rs | Import ExpenseRepository the same way; no new crate dep, no SQL outside store. |
| guard g17: INV tests by id | Roll-up tests named inv_d8_, inv_d9_, inv_d10_, inv_d14_; highest inv_d21. | crates/rentbook-core/src/application/contract.rs | New tests named inv_d22_... in core, contract suite (both adapters) and command tests. |
| guard g16: invented fixtures | Fixtures use 'Invented Plumbing', 'Ana Invented', 'Robin Ash'. | src-tauri/tests/documents_commands.rs | Invented names; emails on example.test. |
| guard g21: glossary | GLOSSARY.md:135-137 Hidden vendor; avoid Archived, deleted, inactive. | GLOSSARY.md | Marker text 'hidden'; drop-down labels 'Expense', 'Vendor'; read docs/design-guide.md before touching the screens. |

## Repo guards this plan works under

| Id | What it enforces | Where | Phases |
|---|---|---|---|
| g1 | Every command is in build.rs COMMANDS, generate_handler! and capabilities/default.json, is a pub async fn using spawn_blocking, and the pinned command count matches. | src-tauri/tests/commands.rs + CLAUDE.md | 1, 2 |
| g2 | No #[tauri::command] parameter, result or reachable struct/enum field has a path type or a name containing path/dir/folder. | src-tauri/tests/no_path_commands.rs | 1, 2 |
| g3 | Every command and DTO change is mirrored in ui/src/ipc/contract.ts (DocumentEntityKind, RecordRowDto); errors are redacted and carry no ids. | CLAUDE.md | 1, 2 |
| g4 | CSP is pinned; UI styles via className, no inline style except data-driven widths. | src-tauri/tests/csp.rs + CLAUDE.md | 2, 3 |
| g5 | Only tauri-plugin-dialog; no HTTP clients or risky plugins. | src-tauri/tests/plugins.rs + deny.toml | 1, 2 |
| g6 | Every dependency pinned exactly; lockfiles committed. | .github/workflows/ci.yml + scripts/check-pins.sh | — |
| g7 | rentbook-core normal deps are exactly thiserror and time. | .github/workflows/ci.yml | 1 |
| g8 | cargo fmt --check and clippy -D warnings pass. | .github/workflows/ci.yml | — |
| g9 | cargo test --workspace --locked passes. | .github/workflows/ci.yml | — |
| g10 | ui typecheck, vitest and vite build pass. | .github/workflows/ci.yml | 2, 3 |
| g11 | cargo deny, npm audit, gitleaks (real-looking emails/IBANs). | .github/workflows/ci.yml (security) | — |
| g12 | Runs the same gate list as CI. | .githooks/pre-push | — |
| g13 | The UI never computes money, dates, filter roll-up, counts or record labels; it renders what commands return. | CLAUDE.md (ADR 0001) + decisions h22 | 1, 2, 3 |
| g14 | Never push; never launch the app; never touch ~/Library/Application Support/app.rentbook.desktop. | CLAUDE.md | — |
| g15 | No network, HTTP clients, telemetry, CDN assets or web fonts. | CLAUDE.md | — |
| g16 | No real personal data; invented names, emails on example.test/example.invalid. | CLAUDE.md (h1) | 1, 2 |
| g17 | Every in-scope invariant INV-X# has a test named inv_x#_... | CLAUDE.md (g11) | 1, 2 |
| g18 | Migrations: new file plus array bump, never edit an applied one; store mapping by fixed match strings. | CLAUDE.md (g7, h6) | — |
| g19 | Leasing and Billing talk only through read ports; no SQL outside store and vault; forbid(unsafe_code) in every crate root. | CLAUDE.md | 1, 2 |
| g20 | Confirmations follow the per-action decisions; never window.confirm, alert or prompt. | CLAUDE.md (spec §12) | 2, 3 |
| g21 | Use GLOSSARY words (Vendor, Hidden vendor; avoid Supplier/contractor/payee/Archived/inactive); read design-guide.md before touching a screen. | CLAUDE.md + GLOSSARY.md + docs/design-guide.md | 2, 3 |
| g22 | Read decisions.md first; stop and ask if a change contradicts one; tests next to code; commit subjects 'Horizon N — <what> (Rentbook)'. | CLAUDE.md (working style) | — |

## Out of Scope

- Annual Report and General Expense report (Slice 3).
- Per-record document tiles on the Expenses or Vendors pages (already exist via the Documents slide-over).
- Roll-up from Tenant or Lease to Expenses: not confirmed; Expenses have no lease/tenant field.
- Property or Unit roll-up to Documents linked directly to a Vendor: Vendors stand alone.
- Grouping Expense rows under their Property/Unit in the record tree: flat rows keep General Expenses reachable.
- Changing what hiding a Vendor means for Documents.
- Cleaning up Links to deleted Expenses/Vendors.
- New migrations or schema changes.
- Search over Expense/Vendor fields beyond current browse_documents search.
- Remaining Slice 1 pieces and updating vision.md.
- Manual app run and hand checks (user-only, g14).
- Separate phase for the drop / Add files target with a ticked Expense or Vendor — gate 1: dropTarget is already kind-agnostic; only a Vitest case, folded into the drop-down phase.
- New ExpenseRepository query methods or a store index — gate 3/4: one list() per browse indexed in memory is enough.
- Grouping Expense rows under their Property/Unit — gate 1: out of scope; flat rows keep General Expenses reachable.
- Roll-up from Tenant or Lease to Expenses, or from Property to Vendor-linked Documents — gate 1: not confirmed by the user.

## Success Criteria

- All of these hold, and the full g10 gate passes. (1) browse_documents returns RecordRowDto rows for every Expense and every Vendor, hidden Vendors included; labels built in Rust (expense_label for an Expense, current name for a Vendor); a new Rust-set field (e.g. hidden: bool) mirrored in contract.ts, true only for hidden Vendors. (2) DocumentFilterBar RECORD_KINDS gains Expense and Vendor drop-downs following the h26 rules (OR within, AND across; Unlinked disables and clears them; Rust refuses unlinked + record; a drop or Add files links to a ticked Expense or Vendor only when it is the only record ticked); Vendor drop-down shows the Rust 'hidden' marker. (3) DocumentLinkDialog lists Expense and Vendor rows with the same marker; linking/unlinking alone and in bulk works, all or nothing, at most one Link per record. (4) Roll-up computed in core rolled_up/count_documents: Property → Property, its Units, their Leases, every Expense on the Property or its Units; Unit → Unit, its Leases, every Expense on that Unit; Vendor → Vendor and every Expense naming it, hidden or not; Expense, Lease, Tenant → only themselves. A General Expense is reached only via the Expense drop-down or a Vendor. (5) Drop-down counts stay absolute and equal what ticking that record alone lists; inv_d10_/inv_d14_ (or new INV id) tests cover Property, Unit and Vendor roll-ups, a General Expense staying out of every Property, and hidden-Vendor rows; Rust command tests cover record_rows; Vitest covers the two new drop-downs, the marker and the link dialog rows. (6) A superseding decision line replaces the h26 roll-up set and lifts the h28 deferral.
- Add Expense and Vendor roll-up to document filter: cargo test --workspace --locked passes with new inv_d22_ roll-up tests in crates/rentbook-core (core and contract suite) proving Property, Unit and Vendor reach the right Expense receipts and counts equal filter results.
- Add Expense and Vendor rows with hidden marker: cargo test --workspace --locked and npm --prefix ui run typecheck both pass with browse_documents returning Expense and Vendor record rows whose `hidden` field is true only for hidden Vendors.
- Show Expense and Vendor drop-downs and Link rows: npm --prefix ui test passes with new Vitest tests showing the Expense and Vendor drop-downs, the 'hidden' pill on hidden Vendors, and Expense and Vendor rows in the Link to… dialog.

## Candid Review

Verdict: **Go**. Biggest worry: The Expense drop-down lists one row per Expense, forever, in a 300px popover with no search; rows come oldest first with no parent label, so after a few years it is hard to use.

- Size check — Expense rows in BrowseDocumentsDto.records per browse call: ESTIMATE ~4 Properties x ~25 Expenses/yr x 10 yrs ~ 1,000 rows x ~150 B ~ 150 KB IPC vs Tauri IPC/memory many MB; real limit is usability of a 360px popover → ok

## Alignment Preview

One round, accepted. Two concerns raised: monthly Expense rows look alike (redirected: Rust lists them newest paid first with the Property address or 'General' as detail) and the Expense drop-down has no search (user: a scrolling list is fine for now).

## Quality Gate

Lite path, one critic pass. 11 dimensions scored: 0 blockers, 0 majors, 1 failing minor (`respects-repo-guards`: phase 2 lacked g19/g20 notes and had one annotated file path), fixed in place mechanically. Accepted debt (minor): phase 1 lists `src-tauri/tests/documents_commands.rs` with no change naming it; unlink and bulk linking for the new kinds rely on the existing kind-agnostic tests; success part (6), the superseding decision, is written by this PLAN run, not by a phase; two deferred items overlap. No verification call. Verdict: pass.

## Cost

7 helper calls against a lite budget of 7–9: memory brief, analysis, discovery, decompose, candid review, rubrics, critic.

## Full analysis

Domain shape: **business** — It changes domain rules a landlord recognises — which Documents belong to a Property, Unit or Vendor through its Expenses, and how hidden Vendors appear — with UI and DTO wiring only carrying those rules.

| Term | Meaning |
|---|---|
| Document | A stored encrypted file that can carry Links to records or be an Unlinked document. |
| Link | A (record kind, record id) pair attaching a Document to one record, at most one per record. |
| Expense | A money-out record with an optional Property/Unit and an optional Vendor; with no Property it is a General Expense. |
| Vendor | A business an Expense may name; standalone, linked to no Property or Tenant. |
| Hidden vendor | A Vendor that cannot be chosen for a new Expense but still exists, shown with a Rust-supplied 'hidden' marker. |
| Roll-up | The Rust-computed set of records a ticked filter record also reaches. |
| Record filter | The Documents page drop-downs: OR within one, AND across, with absolute counts. |
| Link to… | The dialog that adds or removes Links for the selected Documents, all or nothing, from Rust-built record rows. |

Assumptions:
- confirmed: Property/Unit filter rolls up to Expense receipts (Property→Units+Leases+Expenses on it or its Units; Unit→Leases+Expenses on it)
- confirmed: Vendor filter rolls up to the Expenses naming it
- confirmed: hidden Vendors listed in the Vendor drop-down and in Link to…, with a Rust 'hidden' marker
- Roll-up is not transitive beyond this: a Property does not reach Vendor-linked Documents.
- An Expense on a Unit always carries the Unit's propertyId (INV-E1), so the Property roll-up can match on property_id.
- Core documents application reads Expenses through the existing ExpenseRepository port passed into browse/count next to PropertyRepository and LeaseRepository; no SQL outside store, no migration.
- record_rows order: after Tenants, Expenses then Vendors as flat depth-0 rows; Rust builds labels.
- The marker is a new boolean on RecordRowDto, false for non-Vendor rows (h29 vendorHidden precedent).
- Links to deleted Expenses/Vendors keep the existing missing_record_label behaviour.
- No new Tauri command; command count pin unchanged.
- User commits the Horizon 29 work before phase 1 starts (confirmed 2026-12-19).
- Hidden Vendors stay linkable from Link to… (confirmed).
- Expense and Vendor rows are flat, after Tenants; Expense rows newest paid first with the Property address or 'General' as detail (confirmed).
- The Vendor drop-down note reads 'Includes its Expenses.' (confirmed).
- Links to a deleted Expense or Vendor keep today's missing-record label (confirmed).
- A long scrolling Expense drop-down with no search is fine for now (confirmed).

Risks:
- The h26 roll-up decision and the h28 deferral must be superseded by a dated decision line.
- Count/filter drift (INV-D10): counts use property_tree/unit_branch plus a fallback; roll-up must come from one shared source or counts stop matching the filter.
- Each browse loads every Expense; fine at one landlord's scale; build a by-property/unit/vendor index once per call instead of nested loops.
- A Document linked to both a Unit Expense and its Property must count once.
- AND across drop-downs with roll-up (Property P + Vendor V) lists only Documents reached by both; tests should pin it.
- The UI could derive 'hidden' itself (e.g. via list_vendors), breaking g13; marker must come from RecordRowDto.
- RecordRowDto change breaks exact-shape fixtures in documents_commands.rs, DocumentsScreen*.test.tsx, DocumentLinkDialog.test.tsx.
- Uncommitted horizon-29 files are in the working tree; h30 should start from a committed h29.
- Expense label text (date, amount) must come from Rust expense_label.
- Fixtures use invented names and example.test emails.
