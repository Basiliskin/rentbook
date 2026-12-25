# Horizon 32 — Settings: password change and Expense categories

## Executive summary

**🎯 What are we trying to achieve?** A Settings page where the landlord can change the vault password and manage Expense categories (add, rename, delete an unused one they added). Changing the password re-wraps the master key only, so the database is not re-encrypted and an export taken earlier still opens with its old password. The nine built-in categories can be renamed but never deleted.

**🧠 Why does this change need to happen?** Today the landlord has no way to change the password, although the vault code for it exists and is tested (`vault.rs:176`). Expense categories are a fixed list compiled into the app (`ExpenseCategory` enum, nine values), so none can be added or renamed. The spec (§6 Expense, D24) and the 2026-12-18 decision say both wait for a Settings screen.

**At a glance**

- Phases: 6
- Complexity: Medium–High (one wide type swap with migration 0015 on the landlord's only vault; the gate healed 4 major issues and split one phase)
- Main risk: migration 0015 must move every existing Expense to its stored category without loss. It runs once on the only vault, so copy the vault folder first.
- Quality target: Slice 1 'password change does not re-encrypt the DB; old export still opens'; INV-E5 and INV-E6 tests; the full g10 gate
- Testing focus: schema-14 upgrade test, app-layer password-change acceptance test, inv_e5_/inv_e6_ tests, IPC contract mirrors, vitest screen tests

## Implementation plan

### Order of work
```
Phase 1 — Replace fixed Expense category list with stored records
        ↓  (the form can only read categories once they are stored)
Phase 2 — Add category list command for the Expense form
        ↓  (ordering only, so the command count pins line up)
Phase 3 — Add Settings page with password change
        ↓  (rules need the stored table and list command)
Phase 4 — Add rules to add and rename categories
        ↓  (delete needs the list's inUse flag and the add path to create deletable categories)
Phase 5 — Add the rule to delete an unused category
        ↓  (the UI needs every rule plus the Settings page)
Phase 6 — Add Expense categories section to Settings page
```

```mermaid
graph TD
  store_expense_categories_as_records["Replace fixed Expense category list with stored records (store-expense-categories-as-records)"]
  list_categories_command_for_expense_form["Add category list command for the Expense form (list-categories-command-for-expense-form)"]
  settings_page_with_password_change["Add Settings page with password change (settings-page-with-password-change)"]
  category_add_and_rename_rules["Add rules to add and rename categories (category-add-and-rename-rules)"]
  category_delete_rule["Add the rule to delete an unused category (category-delete-rule)"]
  settings_expense_categories_section["Add Expense categories section to Settings page (settings-expense-categories-section)"]
  store_expense_categories_as_records --> list_categories_command_for_expense_form
  list_categories_command_for_expense_form --> settings_page_with_password_change
  store_expense_categories_as_records --> category_add_and_rename_rules
  list_categories_command_for_expense_form --> category_add_and_rename_rules
  list_categories_command_for_expense_form --> category_delete_rule
  category_add_and_rename_rules --> category_delete_rule
  category_add_and_rename_rules --> settings_expense_categories_section
  category_delete_rule --> settings_expense_categories_section
  settings_page_with_password_change --> settings_expense_categories_section
```

### Phase 1 — Replace fixed Expense category list with stored records

Technical ID: `store-expense-categories-as-records` · Expenses · cross-cutting · blast radius medium

**Goal** — Expense categories become rows in a new store table, seeded with the spec's nine. Every Expense refers to its category by id. The app looks and behaves exactly as before: same nine names, same order, same IPC contract.

**Why** — Today an Expense's category is a fixed Rust enum (ExpenseCategory, nine values), so the landlord can never add or rename one. Turning it into stored data is the risky, wide change (about 90 places, mostly test fixtures), so the user asked for it to land on its own first, with nothing visible changing. That way any breakage shows up as a regression in existing tests and not mixed in with new features.

**Changes**
- In core, replace the ExpenseCategory enum with ExpenseCategoryId (a plain id newtype) and an ExpenseCategory record holding id, name and an optional SeededCategoryKey (an enum of the nine fixed keys Repair, Insurance, PropertyTax, BuildingFees, AgentFees, Accountant, BankFees, MortgageInterest, Other). The key never changes on a rename; it is how the future Annual Report will find MortgageInterest.
- Change ExpenseDetails.category and Expense::category() to ExpenseCategoryId.
- Add an ExpenseCategoryRepository read port in ports.rs (list in seeded order, find by id, find by seeded key). Widen the expenses unit-of-work accessor so use cases can reach it, in both the in-memory and the SQLite unit of work.
- Saving an Expense whose category id does not exist fails with a new ExpensesError::UnknownCategory, checked inside the same unit of work; map it in src-tauri/src/error.rs to the existing Validation ErrorKind (keeps the meaning of the 'unknown category refused' test in tests/expenses_commands.rs).
- Add a core test-support helper that returns the seeded id for a key, so the ~90 fixture lines change mechanically from `ExpenseCategory::Repair` to the helper.
- Add migration 0015_expense_categories.sql: create table expenses_category (named with the store's expenses_* prefix, like expenses_expense and expenses_vendor) (id INTEGER PRIMARY KEY, seed_key TEXT NULL, name TEXT NOT NULL); insert the nine rows with seed_key REPAIR … OTHER and names equal to today's labels; ALTER TABLE expenses_expense ADD COLUMN category_id INTEGER REFERENCES expenses_category(id), fill it with UPDATE from the old TEXT code, then DROP COLUMN category (SQLCipher's bundled SQLite supports it; no table references expenses_expense). Do not rebuild the table. No UNIQUE or NOCASE index on name. Never edit 0012 or 0013.
- Bump `static MIGRATIONS: [Migration; 13]` to 14 in migrations/mod.rs.
- Map seed_key text to SeededCategoryKey and back with fixed match strings, never Display or to_string.
- Add crates/rentbook-store/tests/category_migration.rs: build a schema-14 vault with one Expense per old code plus a Document link to one Expense, run migrations, assert every Expense keeps its id and its category (by seeded key and name) and the link survives. Rewrite expense_migration.rs's use of ExpenseCategory::ALL.
- In commands/expenses.rs keep the IPC contract unchanged for now: EXPENSE_CATEGORIES labels stay, and the command turns the chosen label into the seeded category id (by key) inside the unit of work, and the row label comes from the stored name. In commands/documents.rs, look up the category name inside the unit of work for document link labels.
- Add a GLOSSARY.md entry 'Expense category': a named class of Expense; the nine built-in ones are seeded and keep a fixed key; the landlord's own can be added later in Settings.
- In the commit message and roadmap notes, remind the user to close the app and copy the whole vault folder before the first unlock with migration 0015.
- Pass Expense category name shown on rows and document link labels through src-tauri/src/commands/expenses.rs, which does not carry it today.
- Pass Expense category name shown on rows and document link labels through src-tauri/src/commands/documents.rs, which does not carry it today.
- Pass category_id on an Expense row through crates/rentbook-store/src/expense_repository.rs, which does not carry it today.
- Pass category_id on an Expense row through crates/rentbook-store/src/mapping/expenses.rs, which does not carry it today.
- Pass category_id on an Expense row through crates/rentbook-core/src/expenses/domain/expense.rs, which does not carry it today.

**Files / areas**
- crates/rentbook-core/src/expenses/domain/expense.rs
- crates/rentbook-core/src/expenses/domain/errors.rs
- crates/rentbook-core/src/expenses/application/ports.rs
- crates/rentbook-core/src/expenses/application/use_cases.rs
- crates/rentbook-core/src/expenses/application/year.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract_expenses.rs, contract_roll_up.rs, contract_vendors.rs
- crates/rentbook-core/src/documents/application/use_cases.rs (test fixtures only)
- crates/rentbook-store/src/migrations/0015_expense_categories.sql (new)
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/src/expense_category_repository.rs (new)
- crates/rentbook-store/src/mapping/expenses.rs
- crates/rentbook-store/src/expense_repository.rs
- crates/rentbook-store/src/unit_of_work.rs
- crates/rentbook-store/tests/category_migration.rs (new)
- crates/rentbook-store/tests/expense_migration.rs, vendor_migration.rs
- src-tauri/src/commands/expenses.rs
- src-tauri/src/commands/documents.rs
- src-tauri/src/error.rs
- src-tauri/tests/documents_commands.rs
- GLOSSARY.md
- crates/rentbook-core/src/expenses/domain/mod.rs (re-exports ExpenseCategory (line 6); must export ExpenseCategoryId and SeededCategoryKey instead)
- crates/rentbook-core/src/application/contract_roll_up.rs (fixture builds ExpenseDetails with ExpenseCategory::Repair; listed only on a combined line in filesAffected)
- crates/rentbook-core/src/application/contract_vendors.rs (fixture paid_to uses ExpenseCategory::Repair; listed only on a combined line)
- crates/rentbook-store/tests/vendor_migration.rs (builds ExpenseDetails with ExpenseCategory::Repair; listed only on a combined line)
- crates/rentbook-core/src/application/broken_storage.rs (implements the storage accessors; if the widened expenses accessor is on a trait it implements, it must supply the category repository)

**How to verify**
- Migration 0015 upgrades an old vault without losing or recategorising an Expense — crates/rentbook-store/src/migrations/0015_expense_categories.sql exists and `git diff main -- crates/rentbook-store/src/migrations/0012_expenses.sql crates/rentbook-store/src/migrations/0013_vendors.sql crates/rentbook-store/src/migrations/0014_billing_deposits.sql` is empty
- The nine seeded categories match the spec, in order, with a stable key — A store test opens a brand-new vault and asserts the category list (seeded order) equals ["Repair", "Insurance", "Property tax", "Building fees", "Agent fees", "Accountant", "Bank fees", "Mortgage interest", "Other"]
- Saving an Expense with a category id that does not exist is refused inside the unit of work — src-tauri/tests/expenses_commands.rs still has an_unknown_category_is_refused_as_validation_and_stores_nothing, still passing the labels ["Plumbing", "repair", "REPAIR", ""] and asserting ErrorKind::Validation and stored_count 0
- Core stays IO-free and nothing the webview sees changes — `grep -rn 'rusqlite\|rentbook_store\|tauri' crates/rentbook-core/src/expenses` returns nothing

**Done when** — Migration 0015 with its schema-14 upgrade test, after which every Expense refers to a stored, seeded category and all existing Expense, Vendor and Documents tests pass unchanged in meaning., and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g18: new file 0015, MIGRATIONS 13→14, upgrade test from a schema-14 vault, 0012/0013 untouched, seed_key mapped by fixed match strings
- g7: core change adds no dependency; types are plain Rust
- g19: SQL stays in rentbook-store; core only gains a read port; Documents reads the name through the existing unit of work, not by SQL
- g3: EXPENSE_CATEGORIES stays on both sides in this phase, so the mirror test still passes unchanged
- g1: no command added or removed; the count pins stay at their current value
- g2: no command signature gains a field
- g4: no CSP or style change
- g17: existing inv_e1_ tests keep their names and are moved to the seeded-id helper
- g16: upgrade-test fixtures use invented names
- g9: run cargo test before, not overlapping, the UI gates
- g21: GLOSSARY 'Expense category' added
- g22: commit subject 'Horizon 32 — Store Expense categories as records (Rentbook)'

**Rollback** — Revert the commit before it reaches the landlord's vault. Once 0015 has run on a real vault there is no down-migration: restore from the vault folder copy the user took before the first unlock with 0015.

<details><summary>Reference — full rubric</summary>

**migration-0015-upgrade-keeps-every-expense** (minScore 7) — A schema-14 vault (today's MIGRATIONS has 13 entries ending at 0014) upgrades through a new 0015 file to stored categories, and every existing Expense keeps its id, its category meaning and its Document links; 0012/0013/0014 are byte-unchanged (g18). Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- crates/rentbook-store/src/migrations/0015_expense_categories.sql exists and `git diff main -- crates/rentbook-store/src/migrations/0012_expenses.sql crates/rentbook-store/src/migrations/0013_vendors.sql crates/rentbook-store/src/migrations/0014_billing_deposits.sql` is empty
- migrations/mod.rs reads `static MIGRATIONS: [Migration; 14]` (was `[Migration; 13]`) and its last entry is `Migration::new(15, include_str!("0015_expense_categories.sql"))`
- crates/rentbook-store/tests/category_migration.rs builds a vault at schema 14 holding one Expense for each of the nine old TEXT codes (REPAIR … OTHER, the strings in mapping/expenses.rs) and asserts after migrating that each Expense id maps to the category with the same seeded key and today's label
- The same test links a Document to one Expense before the upgrade and asserts the link still resolves to that Expense afterwards
- The upgrade test also covers an Expense with a vendor_id (column added by 0013) and asserts vendor_id survives the column drop
- After the upgrade, `PRAGMA table_info(expenses_expense)` in the test shows category_id and no category column; for a 10, the test also asserts no Expense row has a NULL category_id

Failure examples:
- Plausible: the test seeds only REPAIR and OTHER, so a typo in the UPDATE … CASE for PROPERTY_TAX silently leaves category_id NULL
- Plausible: the migration rebuilds expenses_expense with CREATE TABLE … AS SELECT and drops vendor_id or the expenses_expense_by_paid_on index
- 0012_expenses.sql is edited to add category_id instead of a new 0015 file

**seeded-nine-and-stable-key** (minScore 7) — Spec §6: categories are seeded at setup (nine). A fresh vault and an upgraded vault both hold exactly the nine, named and ordered as today's EXPENSE_CATEGORIES, each with a SeededCategoryKey that is mapped to and from its seed_key text by fixed match strings only (h6). Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- A store test opens a brand-new vault and asserts the category list (seeded order) equals ["Repair", "Insurance", "Property tax", "Building fees", "Agent fees", "Accountant", "Bank fees", "Mortgage interest", "Other"]
- seed_key ↔ SeededCategoryKey mapping in rentbook-store is a pair of `match` expressions with string literals; `grep -n 'to_string\|format!\|Display' crates/rentbook-store/src/mapping/expenses.rs` finds none in that mapping
- A store unit test round-trips all nine keys and refuses an unknown seed_key text with a MappingError
- A test renames nothing but reads the category found by key MortgageInterest and asserts its name is "Mortgage interest" (the lookup the Annual Report will use)

Failure examples:
- Plausible: a fresh vault gets the nine from a Rust seeding function while upgraded vaults get them from the SQL, and the two orders differ
- Plausible: seed_key text built with `format!("{:?}", key).to_uppercase()`, which produces PROPERTYTAX rather than PROPERTY_TAX
- Order taken from SQLite rowid without ORDER BY, which passes today by accident

**unknown-category-id-refused-in-one-unit** (minScore 7) — Record and edit check the category id through the ExpenseCategoryRepository port in the same unit of work as the save, return ExpensesError::UnknownCategory, store nothing, and the command maps it to ErrorKind::Validation so the existing refusal test keeps its meaning. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- src-tauri/tests/expenses_commands.rs still has an_unknown_category_is_refused_as_validation_and_stores_nothing, still passing the labels ["Plumbing", "repair", "REPAIR", ""] and asserting ErrorKind::Validation and stored_count 0
- A core use-case test calls record with ExpenseCategoryId::from_raw(999) on the in-memory unit of work and gets Err(AppError::Expenses(ExpensesError::UnknownCategory)) with no Expense saved
- The same refusal is tested for edit: an existing Expense edited to a missing id keeps its old category
- src-tauri/src/error.rs maps ExpensesError::UnknownCategory to ErrorKind::Validation and the message names no id (checked in the error.rs table test)

Failure examples:
- Plausible: only record checks the id; edit_expense saves a dangling category_id and the row later fails to load
- Plausible: the check reads categories outside the unit of work (a separate query), so the refusal is not atomic with the save

**core-stays-pure-and-behaviour-unchanged** (minScore 7) — Layer: the domain types (ExpenseCategoryId, ExpenseCategory record, SeededCategoryKey) and the read port live in rentbook-core with no SQL, store or Tauri types; rows, labels and the IPC contract are unchanged in this phase. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- `grep -rn 'rusqlite\|rentbook_store\|tauri' crates/rentbook-core/src/expenses` returns nothing
- ExpenseCategoryRepository is a trait in crates/rentbook-core/src/expenses/application/ports.rs with list / get-by-id / find-by-key methods only (no insert, rename, delete yet)
- `git diff main -- ui/` is empty and EXPENSE_CATEGORIES in src-tauri/src/commands/expenses.rs still lists the same nine strings
- Document link labels (expense_label, used by commands/documents.rs) still read "<category> — <date> — <amount>", now with the stored name; an_expense_link_is_named_by_category_date_paid_and_amount in src-tauri/tests/documents_commands.rs passes
- Fixtures use a single seeded-id test helper rather than hard-coded integers like `ExpenseCategoryId::from_raw(1)` scattered across files

Failure examples:
- Plausible: commands/expenses.rs keeps category_label's match on the seeded key for the row label, so a later rename never shows
- Plausible: fixtures hard-code raw ids 1..9, which silently break if seeding order changes

Healer hint: Most likely failure is an upgrade test that seeds too few old codes or skips vendor_id; extend category_migration.rs to one Expense per code plus a vendor and a Document link, and assert no NULL category_id.

</details>

### Phase 2 — Add category list command for the Expense form

Technical ID: `list-categories-command-for-expense-form` · Expenses · interface · blast radius medium

**Goal** — The Expense form's category picker and the Expenses rows read categories from Rust through a new list_expense_categories command, and the fixed EXPENSE_CATEGORIES list is removed from both Rust and TypeScript. Nothing visible changes.

**Why** — Once categories are data, the UI cannot keep a hard-coded copy of their names, or a rename or a new category would never show up. This phase moves the picker to ask Rust, so the later Settings page only has to add new categories to the stored list.

**Changes**
- Add `pub async fn list_expense_categories` (spawn_blocking) returning rows of { id, name, builtIn } in seeded order then by id, read through the ExpenseCategoryRepository list method phase store-expense-categories-as-records added and the unit-of-work accessor it widened. builtIn is true when the category has a seed key, computed in Rust. No inUse flag yet: it arrives with the delete rule (phase category-delete-rule).
- Change ExpenseInput to take categoryId (number) instead of a label; the Expense row DTO carries categoryId and category (the stored name), so ExpensesScreen and VendorsScreen keep rendering row.category unchanged.
- Delete EXPENSE_CATEGORIES, parse_category and category_label from commands/expenses.rs, and EXPENSE_CATEGORIES from contract.ts.
- Register the command in build.rs COMMANDS, generate_handler!, capabilities/default.json and contract.ts; raise every command-count pin (commands.rs :671 and :712, and no_path_commands.rs :613) by 1 from the current count.
- Replace (do not just delete) the EXPENSE_CATEGORIES mirror test in contract.test.ts with a test that the ExpenseCategoryRow and ExpenseInput mirrors in contract.ts match the Rust DTO field names, and update CLAUDE.md's g3 wording to say categories come from list_expense_categories.
- ExpenseForm loads the list on open, shows names in the same order, and submits categoryId; update ExpenseForm.test.tsx and expenseFixture.ts.
- In tests/expenses_commands.rs, keep the unknown-category test (an id that does not exist is refused as Validation) and add a test that list_expense_categories returns the nine seeded names in order, each with builtIn true.
- Pass categoryId (Expense row → form initial → ExpenseInput) through src-tauri/src/commands/expenses.rs, which does not carry it today.
- Pass categoryId (Expense row → form initial → ExpenseInput) through ui/src/ipc/contract.ts, which does not carry it today.
- Pass categoryId (Expense row → form initial → ExpenseInput) through ui/src/screens/expenseFixture.ts, which does not carry it today.
- Pass categoryId (Expense row → form initial → ExpenseInput) through ui/src/screens/ExpenseForm.tsx, which does not carry it today.
- Pass categoryId (Expense row → form initial → ExpenseInput) through src-tauri/tests/documents_commands.rs, which does not carry it today.
- Pass categoryId (Expense row → form initial → ExpenseInput) through src-tauri/tests/vendors_commands.rs, which does not carry it today.
- Pass the builtIn flag through src-tauri/src/commands/expenses.rs, which does not carry it today.
- Pass the builtIn flag through ui/src/ipc/contract.ts, which does not carry it today.

**Files / areas**
- src-tauri/src/commands/expenses.rs
- src-tauri/build.rs
- src-tauri/src/lib.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/expenses_commands.rs
- ui/src/ipc/contract.ts
- ui/src/ipc/contract.test.ts
- ui/src/screens/ExpenseForm.tsx
- ui/src/screens/ExpenseForm.test.tsx
- ui/src/screens/expenseFixture.ts
- CLAUDE.md
- src-tauri/tests/documents_commands.rs (builds ExpenseInput with category: category.into() (line 1079); must pass categoryId)
- src-tauri/tests/vendors_commands.rs (builds ExpenseInput with category: "Repair".into() (line 63); must pass categoryId)
- src-tauri/tests/no_path_commands.rs (third command-count pin `assert_eq!(count, …)` at line 613 rises by 1 from the current count)
- ui/src/screens/ExpensesScreen.test.tsx (uses expenseFixture rows, which gain categoryId; mocks for the form must now answer list_expense_categories)
- ui/src/screens/VendorsScreen.test.tsx (uses expenseFixture; fixture row type gains categoryId and any form-opening test needs the list mock)

**How to verify**
- list_expense_categories returns the stored list with a Rust-computed builtIn flag — src-tauri/tests/expenses_commands.rs has a test asserting the nine seeded names in order, all builtIn true, on a fresh vault
- The Expense form reads names from Rust and round-trips categoryId — ui/src/screens/ExpenseForm.test.tsx asserts the Category select's option labels equal the names the mocked list_expense_categories returned, in that order
- The g3 mirror test is replaced by a DTO mirror, and every count pin moves — ui/src/ipc/contract.test.ts no longer has the test "expense categories match EXPENSE_CATEGORIES in commands/expenses.rs, in order" and has a new test that reads src-tauri/src/commands/expenses.rs and compares the camelCased field names of the category row and ExpenseInput structs with contract.ts
- The phase stays in the interface layer — `git diff main -- crates/` is empty

**Done when** — The list_expense_categories command, with the Expense form's picker reading from it and no EXPENSE_CATEGORIES constant left in Rust or TypeScript., and every check under *How to verify* passes its bar.

**Depends on** — Replace fixed Expense category list with stored records

**Guards**
- g1: command is pub async fn with spawn_blocking, in COMMANDS, generate_handler! and capabilities; every count pin +1 from the current count
- g2: fields id, name, builtIn, categoryId hold no path-like names
- g3: intended guard change the task requires — the EXPENSE_CATEGORIES mirror test is replaced in this phase by a DTO-mirror test for list_expense_categories, and CLAUDE.md's wording is updated; contract.ts mirrors the new command
- g4: no CSP or style change
- g13: the UI only renders the list Rust returns; builtIn is computed in Rust
- g19: the command reads categories through the existing unit of work and the ExpenseCategoryRepository port; no SQL under src-tauri/src
- g20: no destructive action added in this phase
- g21: ExpenseForm keeps the GLOSSARY words (Expense category); design-guide.md read before touching the form; nothing visible changes
- g7: not touched — this phase changes no file under crates/ (the read port and accessor already exist from phase store-expense-categories-as-records)
- g18: not touched — this phase changes no file under crates/ (the read port and accessor already exist from phase store-expense-categories-as-records)
- g10: typecheck, vitest and build pass; run after cargo test, not alongside
- g22: commit subject 'Horizon 32 — Expense form reads categories from Rust (Rentbook)'

**Rollback** — Revert the commit; the IPC contract returns to label strings and migration 0015 is unaffected.

<details><summary>Reference — full rubric</summary>

**list-command-shape-and-flags** (minScore 7) — The new command returns { id, name, builtIn } rows in seeded order then by id; builtIn comes from the seed key, in Rust (g13). The row has no inUse field in this phase. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- src-tauri/tests/expenses_commands.rs has a test asserting the nine seeded names in order, all builtIn true, on a fresh vault
- The command reads through the ExpenseCategoryRepository list method from phase store-expense-categories-as-records; no new port method is added (`git diff main -- crates/` is empty)
- The serialized row uses camelCase keys `id`, `name`, `builtIn` and no others (checked by a serde_json test or the contract mirror test)
- A renamed or landlord-added category cannot exist yet, so the test also asserts the rows come back in seeded order rather than by name

Failure examples:
- Plausible: builtIn derived from the row's position (first nine ids) instead of the seed key, which breaks once a landlord-added category sorts among them
- Plausible: an inUse field is added here early, pulling names_category into this phase

**form-submits-category-id-and-edit-preselects** (minScore 7) — ExpenseForm loads categories from list_expense_categories, renders them in returned order, submits categoryId, and when editing preselects the Expense's own categoryId (not its name). Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- ui/src/screens/ExpenseForm.test.tsx asserts the Category select's option labels equal the names the mocked list_expense_categories returned, in that order
- A test edits an Expense whose row has categoryId 7 and asserts the select starts on that option and the submitted ExpenseInput has categoryId 7
- A test with a mocked list containing a renamed built-in (e.g. "Repairs & maintenance") shows that name, proving no label is hard-coded
- ExpenseRowDto (Rust and contract.ts) carries both categoryId and category; ExpensesScreen and VendorsScreen still render `{expense.category}` unchanged
- `grep -rn EXPENSE_CATEGORIES ui/src src-tauri/src` returns nothing

Failure examples:
- Plausible: on edit the form initialises from initial.category (the name) and matches by label, which breaks once two categories differ only by a later rename
- Plausible: the form defaults to the first category before the list has loaded and submits a stale id if the landlord is quick

**contract-mirror-replaced-not-dropped** (minScore 8) — The EXPENSE_CATEGORIES mirror test in contract.test.ts is replaced (not deleted) by a test that the ExpenseCategoryRow and ExpenseInput mirrors match the Rust DTO field names; the command is registered in all four places and every pinned count rises by 1 from the current count. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- ui/src/ipc/contract.test.ts no longer has the test "expense categories match EXPENSE_CATEGORIES in commands/expenses.rs, in order" and has a new test that reads src-tauri/src/commands/expenses.rs and compares the camelCased field names of the category row and ExpenseInput structs with contract.ts
- src-tauri/tests/commands.rs's two pins (`assert_eq!(declared.len(), …)` and `assert_eq!(functions.len(), …)`) and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 1 higher than on main
- list_expense_categories appears in build.rs COMMANDS, generate_handler! in lib.rs, capabilities/default.json and the Commands map in contract.ts
- CLAUDE.md's g3 / IPC wording says categories come from list_expense_categories, not from a mirrored constant

Failure examples:
- Plausible: commands.rs pins are moved but the third pin in no_path_commands.rs is missed (it is not named in the phase's file list)
- Plausible: the old mirror test is just deleted, leaving categoryId in contract.ts unchecked against Rust

**interface-layer-only** (minScore 8) — Layer: the phase touches only src-tauri, ui and CLAUDE.md; no domain rule, port or store code changes; the command reads through the existing unit of work and the UI renders the flag it is given. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- `git diff main -- crates/` is empty
- No SQL string appears under src-tauri/src (`grep -rn 'SELECT\|FROM expenses' src-tauri/src` is empty)
- No .tsx file computes builtIn (grep for `builtIn =` assignments in ui/src returns only test fixtures)

Failure examples:
- Plausible: the UI marks a category builtIn by comparing its name with a hard-coded list of the nine

Healer hint: Most likely failure is a missed count pin (no_path_commands.rs:613) or an Expense edit that preselects by name; raise every pin by 1 and make ExpenseForm initialise from initial.categoryId.

</details>

### Phase 3 — Add Settings page with password change

Technical ID: `settings-page-with-password-change` · Vault and Session · interface · blast radius medium

**Goal** — A Settings item in the sidebar opens a Settings page whose first section changes the vault password: current password, new password, new password again. It calls a new change_password command that re-wraps the master key through the Session; the database and recovery words are untouched and old exports still open.

**Why** — The landlord has no way to change the password today, although the vault code for it (UnlockedVault::change_password) already exists and is tested. This phase adds the command, the Session wiring, the Settings page and an end-to-end test of the spec's Slice 1 promise that a password change does not re-encrypt the database and an old export still opens. Its dependency on list-categories-command-for-expense-form is ordering only: both phases raise the same command-count pins, so they land one after the other; nothing in this phase uses categories.

**Changes**
- Add Session::change_password(current, new): ensure_not_in_use, lock the state, take the Unlocked vault with unlocked(&mut state)? (returns Locked when locked), call vault.change_password(current, new, self.params). The session stays Unlocked.
- Add src-tauri/src/commands/settings.rs with `pub async fn change_password(current_password, new_password)` copying recovery.rs's set_new_password shape: Zeroizing both strings, spawn_blocking, map_err(join_failed). Wrong current password maps to WrongPassword, empty new password to EmptyPassword, locked to Locked; messages redacted and id-free; no new ErrorKind.
- Register it in build.rs COMMANDS, generate_handler!, capabilities and contract.ts; raise every command-count pin by 1 from the current count.
- Add src-tauri/tests/settings_commands.rs using the Session harness and export helper from backup_commands.rs (with insecure_for_tests Argon2 params): a test named for the Slice 1 criterion (e.g. slice1_password_change_does_not_reencrypt_db_and_old_export_opens) proving the database file and recovery wrap are byte-identical after the change, an export taken before opens with its export-time password, and the next unlock needs the new password; plus inv_s7_ (wrong current password changes nothing), inv_s10_ (Locked when locked) and empty-new-password tests.
- Add Settings to Sidebar PAGES and ICONS, a SettingsScreen branch in ShellScreen and the copy in ShellScreen.test.tsx, following design-guide.md's new-page rules.
- SettingsScreen's password section follows RecoveryScreen's pattern: three type=password inputs, the UI only checks the two new entries match, a pending state while Argon2 runs, all fields cleared after submit whether it succeeds or fails, errors never echo the input. No recovery words as the current secret.
- Put the page styles in a new ui/src/styles/screens/settings.css imported from index.css; className only, no inline style.
- In design-guide.md, clarify that SecretFields is the password-or-recovery-words chooser for unlock, and a password change form uses plain password fields like RecoveryScreen. Add a GLOSSARY.md entry 'Settings'.
- Pass current/new password (webview → vault) through ui/src/ipc/contract.ts, which does not carry it today.
- Pass current/new password (webview → vault) through src-tauri/src/commands/settings.rs, which does not carry it today.
- Pass current/new password (webview → vault) through src-tauri/src/session.rs, which does not carry it today.

**Files / areas**
- src-tauri/src/session.rs
- src-tauri/src/commands/settings.rs (new)
- src-tauri/src/commands/mod.rs
- src-tauri/build.rs
- src-tauri/src/lib.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/settings_commands.rs (new)
- ui/src/ipc/contract.ts
- ui/src/screens/Sidebar.tsx
- ui/src/screens/ShellScreen.tsx, ShellScreen.test.tsx
- ui/src/screens/SettingsScreen.tsx, SettingsScreen.test.tsx (new)
- ui/src/styles/screens/settings.css (new), ui/src/styles/index.css
- docs/design-guide.md
- GLOSSARY.md
- ui/src/screens/ShellScreen.test.tsx (its PAGES copy (line 15) must gain "Settings"; listed only on a combined line)
- src-tauri/tests/no_path_commands.rs (third command-count pin rises by 1 from the current count)

**How to verify**
- Slice 1: password change does not re-encrypt the DB; old export still opens — src-tauri/tests/settings_commands.rs has a test whose name starts slice1_password_change_does_not_reencrypt (e.g. slice1_password_change_does_not_reencrypt_db_and_old_export_opens)
- change_password refuses cleanly in every wrong state and changes nothing — Test inv_s7_… : wrong current password returns ErrorKind::WrongPassword and the next unlock still needs the old password
- The Settings password form never keeps, echoes or validates secrets beyond 'the two new entries match' — ui/src/screens/SettingsScreen.test.tsx asserts the three inputs have type="password"
- Command registered everywhere, styles via className, docs aligned — src-tauri/tests/commands.rs's two pins and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 1 higher than on the commit before this phase

**Done when** — A Settings page reachable from the sidebar whose password form changes the password through the change_password command, proven by the Slice 1 acceptance test in src-tauri/tests/settings_commands.rs., and every check under *How to verify* passes its bar.

**Depends on** — Add category list command for the Expense form

**Guards**
- g1: change_password is pub async fn with spawn_blocking, in COMMANDS, generate_handler! and capabilities; every count pin +1 from the current count
- g2: parameters current_password and new_password hold no path-like names
- g3: contract.ts mirrors change_password; errors redacted, id-free
- g4: settings.css via className, no inline style
- g10: typecheck, vitest and build pass; run after cargo test
- g13: the UI never touches keys; it only compares the two new entries
- g14: tests use a temp vault; the app is never launched; the user does the hand check
- g17: inv_s7_ and inv_s10_ tests added at app layer
- g19: Session reaches the vault only through UnlockedVault::change_password; no SQL or crypto added under src-tauri/src
- g20: no destructive action: a password change re-wraps the master key only and needs no confirmation decision; no window.confirm/alert/prompt
- g21: design-guide read first and its SecretFields line clarified; GLOSSARY 'Settings' added
- g22: commit subject 'Horizon 32 — Settings page and password change (Rentbook)'

<details><summary>Reference — full rubric</summary>

**slice1-no-reencrypt-old-export-opens** (minScore 8) — Caller acceptance criterion, verbatim: "Password change does not re-encrypt the DB; old export still opens." Proven end to end through the Session and change_password command. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- src-tauri/tests/settings_commands.rs has a test whose name starts slice1_password_change_does_not_reencrypt (e.g. slice1_password_change_does_not_reencrypt_db_and_old_export_opens)
- It records the database file's bytes (or a hash) before and after change_password and asserts they are identical
- It takes an export before the change and imports/opens it afterwards with the export-time (old) password successfully
- After lock, unlocking with the old password returns WrongPassword and with the new password succeeds
- Required, not optional: the test reads the keyfile's recovery wrap bytes before and after change_password and asserts them identical, AND after the change it unlocks with the recovery words successfully

Failure examples:
- Plausible: the test only checks the new password unlocks, never that the DB bytes are unchanged or that the old export opens
- Plausible: the test compares the database while the connection still has unflushed WAL pages, so it passes for the wrong reason; it should compare after lock
- Plausible: the recovery wrap is re-derived during the change, so recovery words still unlock but the wrap bytes differ (violates INV-S9)

**session-command-errors-and-states** (minScore 7) — Session::change_password reuses unlocked(&mut state) and ensure_not_in_use; wrong current password, empty new password, Locked and Recovered states all leave the keyfile untouched, with existing ErrorKinds and redacted messages. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- Test inv_s7_… : wrong current password returns ErrorKind::WrongPassword and the next unlock still needs the old password
- Test inv_s10_… : change_password on a locked session returns ErrorKind::Locked
- A test with an empty new password returns ErrorKind::EmptyPassword (from VaultError::EmptyPassword, already mapped in error.rs) and the old password still unlocks
- A test in the Recovered state (opened by recovery words, before set_new_password) gets the existing wrong-state refusal "set a new password before opening your records", not success
- The command in src-tauri/src/commands/settings.rs wraps both passwords in Zeroizing, uses spawn_blocking and map_err(join_failed) like recovery.rs set_new_password; no error message includes either password

Failure examples:
- Plausible: Session::change_password matches only SessionState::Unlocked by hand and returns Locked for Recovered, so the landlord sees the wrong text
- Plausible: the session is locked or re-opened after the change, closing the open pages

**settings-form-handles-secrets** (minScore 7) — SettingsScreen follows RecoveryScreen: three type=password inputs, only a same-entries check in the UI, a pending state while Argon2 runs, every field cleared after success and failure, refusal text never containing the input. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- ui/src/screens/SettingsScreen.test.tsx asserts the three inputs have type="password"
- A test with mismatched new entries shows a refusal and does not call change_password
- A test where the mocked change_password rejects with WrongPassword shows a message, clears all three fields, and the message text does not contain the typed values
- A test asserts the submit button is disabled while the call is pending and fields are cleared after success
- Settings is the last item in Sidebar PAGES with an ICONS entry, ShellScreen renders SettingsScreen for it, and ShellScreen.test.tsx's PAGES copy includes "Settings"

Failure examples:
- Plausible: fields are cleared only on success, so after a wrong current password the new password stays in React state
- Plausible: the UI also rejects 'too short' passwords, adding a rule Rust does not have

**count-pins-styles-docs** (minScore 8) — change_password is in COMMANDS, generate_handler!, capabilities and contract.ts with all three count pins 1 higher than before this phase; page styles live in settings.css; design-guide's SecretFields line no longer contradicts a plain password-change form. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- src-tauri/tests/commands.rs's two pins and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 1 higher than on the commit before this phase
- ui/src/styles/screens/settings.css exists, is imported from ui/src/styles/index.css, and `grep -n 'style={' ui/src/screens/SettingsScreen.tsx` is empty
- docs/design-guide.md's Secrets line (today "password entry uses `SecretFields`") says SecretFields is the unlock chooser and a password-change form uses plain password fields
- GLOSSARY.md has a 'Settings' entry

Failure examples:
- Plausible: the no_path_commands.rs pin is not raised with the other two

Healer hint: Most likely failure is a Slice 1 test that proves only 'new password unlocks'; add byte comparison of the DB file after lock, open a pre-change export with the old password, and unlock with recovery words.

</details>

### Phase 4 — Add rules to add and rename categories

Technical ID: `category-add-and-rename-rules` · Expenses · cross-cutting · blast radius medium

**Goal** — The landlord's category list can grow and change names through two commands: add_expense_category and rename_expense_category. Names are trimmed, non-empty, at most 255 characters and unique ignoring case (INV-E6). A rename never changes a built-in category's seed key.

**Why** — These are the naming rules for categories (spec §6 Expense, D24), following the Vendors pattern (INV-E2). They live in core so the refusal cannot be bypassed from the UI. The user approved splitting the old add/rename/delete phase in two; this half carries only the naming rule, so the delete rule and its in-use check land on their own afterwards.

**Changes**
- Add a CategoryName value: trimmed, non-empty, ≤255 characters counted as chars, not bytes (EmptyCategoryName / CategoryNameTooLong otherwise).
- Add use cases add_category and rename_category. Both refuse a name equal to another category's after trimming and Rust Unicode to_lowercase (DuplicateCategoryName), excluding the renamed category's own id; rename never changes the seed key.
- Extend ExpenseCategoryRepository with insert and rename, in the in-memory and SQLite implementations; no UNIQUE or NOCASE index.
- Map the new errors in error.rs From<AppError> to existing ErrorKinds: EmptyCategoryName and CategoryNameTooLong → Validation; DuplicateCategoryName → Domain, matching DuplicateVendorName. Messages redacted and id-free; add the rows to error.rs's table test.
- Add the two `pub async fn` commands with spawn_blocking; register them in COMMANDS, generate_handler!, capabilities and contract.ts; raise every count pin by 2 from the current count.
- Record in the spec INV-E6 (category names are unique ignoring case, compared trimmed with Unicode lowercase) next to INV-E1–E4.
- Add core tests inv_e6_category_names_unique_ignoring_case (add and rename, including a built-in name in other case), a case-only rename of a category to itself is allowed, length limits, rename keeps the seed key, and a rename shows on an existing Expense's row; add command tests for both commands in tests/expenses_commands.rs.
- Pass category name for add/rename through ui/src/ipc/contract.ts, which does not carry it today.
- Pass category name for add/rename through src-tauri/src/commands/expenses.rs, which does not carry it today.
- Pass category name for add/rename through crates/rentbook-core/src/expenses/application/category_use_cases.rs, which does not carry it today.
- Pass category name for add/rename through crates/rentbook-store/src/expense_category_repository.rs, which does not carry it today.

**Files / areas**
- crates/rentbook-core/src/expenses/domain/category.rs (new, beside expense.rs) and domain/mod.rs
- crates/rentbook-core/src/expenses/domain/errors.rs
- crates/rentbook-core/src/expenses/application/category_use_cases.rs (new)
- crates/rentbook-core/src/expenses/application/mod.rs
- crates/rentbook-core/src/expenses/application/ports.rs (ExpenseCategoryRepository gains insert and rename)
- crates/rentbook-core/src/application/unit_of_work.rs (in-memory category repository implements insert and rename)
- crates/rentbook-store/src/expense_category_repository.rs
- crates/rentbook-store/src/unit_of_work.rs (exposes ExpenseCategoryRepository mutably for insert/rename)
- src-tauri/src/commands/expenses.rs
- src-tauri/src/error.rs, build.rs, lib.rs, capabilities/default.json
- src-tauri/tests/commands.rs, tests/expenses_commands.rs
- src-tauri/tests/no_path_commands.rs (third command-count pin rises by 2 from the current count)
- ui/src/ipc/contract.ts
- docs/Rentbook — Personal Lease & Rent Manager.md

**How to verify**
- INV-E6: category names are trimmed, non-empty, ≤255 chars and unique ignoring case — Core test inv_e6_category_names_unique_ignoring_case covers add of "  repair " (refused against built-in Repair) and rename of a landlord category to "MORTGAGE INTEREST" (refused)
- Naming rules live in core and reach storage only through ports — category_use_cases.rs in crates/rentbook-core/src/expenses/application holds add_category and rename_category; `grep -rn 'rusqlite\|tauri' crates/rentbook-core/src` is empty
- Add and rename commands registered everywhere and tested end to end — src-tauri/tests/commands.rs's two pins and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 2 higher than on the commit before this phase

**Done when** — The add_expense_category and rename_expense_category commands enforcing INV-E6, with inv_e6_ tests passing., and every check under *How to verify* passes its bar.

**Depends on** — Replace fixed Expense category list with stored records, Add category list command for the Expense form

**Guards**
- g1: two pub async fn commands with spawn_blocking, in COMMANDS, generate_handler! and capabilities; every count pin +2 from the current count
- g2: parameters id and name hold no path-like names
- g3: contract.ts mirrors the two commands; errors redacted, id-free
- g4: no CSP or style change
- g7: core stays on thiserror and time
- g10: contract.ts changes, so typecheck, vitest and build pass; run after cargo test
- g13: contract.ts only mirrors the commands; no UI logic and no name checks in the webview
- g17: INV-E6 recorded in the spec in this phase, with inv_e6_ tests
- g18: no schema change and no new migration; seed_key mapping stays fixed-match
- g19: uniqueness checked through the repository port inside one unit of work; no SQL outside the store
- g20: no destructive action in this phase (delete comes in category-delete-rule)
- g21: GLOSSARY words used (Expense category); no screen touched
- g22: commit subject 'Horizon 32 — Add and rename Expense categories (Rentbook)'

<details><summary>Reference — full rubric</summary>

**inv-e6-unique-trimmed-case-insensitive** (minScore 7) — CategoryName trims and refuses empty or >255; add and rename refuse a name equal to another category's after trimming and Unicode to_lowercase, as INV-E2 does for vendors. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- Core test inv_e6_category_names_unique_ignoring_case covers add of "  repair " (refused against built-in Repair) and rename of a landlord category to "MORTGAGE INTEREST" (refused)
- Renaming a category to its own name in other case ("Other" → "other") is allowed, not refused as a duplicate of itself
- A 255-character name is accepted and 256 refused; a name of only spaces is refused
- Rename never changes the seed key: after renaming Mortgage interest, finding by key MortgageInterest returns the renamed row
- A test shows a rename appears on an existing Expense's row label
- The error mapping in src-tauri/src/error.rs is tested in its table: EmptyCategoryName and CategoryNameTooLong → ErrorKind::Validation; DuplicateCategoryName → ErrorKind::Domain (matching DuplicateVendorName)
- add_expense_category and rename_expense_category through the commands return ErrorKind::Domain for a duplicate and ErrorKind::Validation for an empty name, with messages naming no id

Failure examples:
- Plausible: duplicate check compares against every category including the one being renamed, so changing only case is refused
- Plausible: length counted in bytes (len()) not characters, refusing a 200-character Hebrew or accented name

**naming-rules-in-core-through-ports** (minScore 8) — Layer: CategoryName and the add/rename use cases are in rentbook-core; the store implements insert and rename on ExpenseCategoryRepository with no UNIQUE or NOCASE index; core keeps thiserror and time only. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- category_use_cases.rs in crates/rentbook-core/src/expenses/application holds add_category and rename_category; `grep -rn 'rusqlite\|tauri' crates/rentbook-core/src` is empty
- No new migration file exists in this phase (`git diff main --stat -- crates/rentbook-store/src/migrations` shows nothing new)
- The SQLite and in-memory (core unit_of_work.rs) category repositories both implement insert and rename; the store unit_of_work.rs exposes the repository mutably
- Commands in src-tauri/src/commands/expenses.rs only call the use cases; none checks uniqueness itself

Failure examples:
- Plausible: duplicate-name check done in the command by listing categories, so core tests cannot prove INV-E6
- Plausible: a UNIQUE COLLATE NOCASE index added to enforce uniqueness, which differs from Unicode to_lowercase for non-ASCII names

**add-rename-commands-registered** (minScore 8) — add_expense_category and rename_expense_category are pub async fn with spawn_blocking in all four registries; every count pin rises by 2 from the current count; the spec records INV-E6. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- src-tauri/tests/commands.rs's two pins and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 2 higher than on the commit before this phase
- Both commands appear in build.rs COMMANDS, generate_handler! in lib.rs, capabilities/default.json and the Commands map in contract.ts
- src-tauri/tests/expenses_commands.rs adds a category, sees it in list_expense_categories with builtIn false, renames it, and sees the new name on list_expense_categories and on an Expense row that uses it
- The spec file records INV-E6 next to INV-E1–E4

Failure examples:
- Plausible: the no_path_commands.rs pin is not raised with the other two
- Plausible: the rename shows in the category list but the Expense row label still reads the old name from a cached value

Healer hint: Most likely failure is a duplicate check that refuses a case-only rename of itself, or DuplicateCategoryName mapped to Validation; exclude the renamed category's own id from the uniqueness scan and map the duplicate to Domain like DuplicateVendorName.

</details>

### Phase 5 — Add the rule to delete an unused category

Technical ID: `category-delete-rule` · Expenses · cross-cutting · blast radius medium

**Goal** — A landlord-added category no Expense uses can be deleted through delete_expense_category. A category any Expense uses, or one of the nine built-in categories, is never deleted (INV-E5). list_expense_categories gains an inUse flag computed in Rust so the Settings page can offer Delete only where it would succeed.

**Why** — This is the spec's rule 'a category in use cannot be deleted' (spec §6, D24) plus the user's rule that the nine built-in categories are renamed only, never deleted. It is the one destructive action this horizon adds, so it lands on its own after the naming rules, with its confirmation decision recorded in CLAUDE.md first. The in-use check (ExpenseRepository::names_category) and the inUse flag on the list row belong to this rule, so they move here from the list phase.

**Changes**
- Before building delete: add to CLAUDE.md's confirmation list the line 'delete an unused, landlord-added Expense category: a simple in-page Yes / Cancel (BulkDeleteConfirm, decision of 2026-12-24); the nine built-in categories are renamed only, never deleted'.
- Add ExpenseRepository::names_category(id) -> bool (true when any Expense names the category, whatever its year or Property), on the core port and in the SQLite repository, the in-memory Stage in core unit_of_work.rs, the test repository in expenses/application/use_cases.rs and BrokenExpenses in broken_storage.rs.
- Add use case delete_category, run in one unit of work: refuse a seeded category (BuiltInCategory, decided by seed key, not name), refuse one names_category says is used (CategoryInUse), then delete. Extend ExpenseCategoryRepository with delete in the in-memory and SQLite implementations.
- Map BuiltInCategory and CategoryInUse in error.rs From<AppError> to ErrorKind::Domain (like VendorInUse), redacted and id-free; add the rows to error.rs's table test.
- list_expense_categories rows become { id, name, builtIn, inUse }; inUse comes from names_category inside the same unit of work, computed in Rust. Mirror the field in contract.ts and the DTO mirror test; update category-row fixtures (data only).
- Add `pub async fn delete_expense_category` with spawn_blocking; register it in COMMANDS, generate_handler!, capabilities and contract.ts; raise every count pin by 1 from the current count.
- Record in the spec INV-E5 (a category any Expense uses, or a built-in one, is never deleted) next to INV-E1–E4 and INV-E6.
- Add core tests inv_e5_category_in_use_is_not_deleted, inv_e5_built_in_category_is_not_deleted, a renamed built-in is still not deleted, and an unused landlord-added category is deleted; add command tests in tests/expenses_commands.rs for delete and for inUse flipping when an Expense is recorded and deleted.
- Pass inUse (Rust → list row) through src-tauri/src/commands/expenses.rs, which does not carry it today.
- Pass inUse (Rust → list row) through ui/src/ipc/contract.ts, which does not carry it today.

**Files / areas**
- CLAUDE.md
- crates/rentbook-core/src/expenses/domain/errors.rs
- crates/rentbook-core/src/expenses/application/category_use_cases.rs
- crates/rentbook-core/src/expenses/application/ports.rs (ExpenseRepository::names_category; ExpenseCategoryRepository gains delete)
- crates/rentbook-core/src/expenses/application/use_cases.rs (test in-memory Expenses implements ExpenseRepository; must add names_category)
- crates/rentbook-core/src/application/unit_of_work.rs (Stage implements ExpenseRepository and the category repository; must add names_category and delete)
- crates/rentbook-core/src/application/broken_storage.rs (BrokenExpenses implements ExpenseRepository; must add names_category)
- crates/rentbook-store/src/expense_repository.rs (names_category)
- crates/rentbook-store/src/expense_category_repository.rs (delete)
- crates/rentbook-store/src/unit_of_work.rs (delete reads names_category and deletes the category in one unit of work)
- src-tauri/src/commands/expenses.rs (delete command; inUse on the list row)
- src-tauri/src/error.rs, build.rs, lib.rs, capabilities/default.json
- src-tauri/tests/commands.rs, tests/expenses_commands.rs
- src-tauri/tests/no_path_commands.rs (third command-count pin rises by 1 from the current count)
- ui/src/ipc/contract.ts, ui/src/ipc/contract.test.ts (ExpenseCategoryRow gains inUse; DTO mirror test covers it)
- ui/src/screens/expenseFixture.ts and any test mocking list_expense_categories (rows gain inUse, data only)
- docs/Rentbook — Personal Lease & Rent Manager.md

**How to verify**
- INV-E5: a category in use, or a built-in one, is never deleted — Core test inv_e5_category_in_use_is_not_deleted: an added category named by an Expense returns CategoryInUse and still lists afterwards
- The in-use check is one port method, used by delete and by the inUse flag, inside the unit of work — names_category is on the ExpenseRepository trait and implemented by the SQLite repo, the in-memory Stage in core unit_of_work.rs, the in-memory test repo in expenses/application/use_cases.rs and BrokenExpenses in broken_storage.rs
- Delete command registered everywhere; the delete decision is in CLAUDE.md — src-tauri/tests/commands.rs's two pins and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 1 higher than on the commit before this phase

**Done when** — The delete_expense_category command and the inUse flag on list_expense_categories, enforcing INV-E5 with inv_e5_ tests passing, and the delete confirmation recorded in CLAUDE.md., and every check under *How to verify* passes its bar.

**Depends on** — Add category list command for the Expense form, Add rules to add and rename categories

**Guards**
- g1: delete_expense_category is pub async fn with spawn_blocking, in COMMANDS, generate_handler! and capabilities; every count pin +1 from the current count
- g2: parameter id and field inUse hold no path-like names
- g3: contract.ts mirrors delete_expense_category and the inUse field; the DTO mirror test covers it; errors redacted, id-free
- g4: no CSP or style change
- g7: core stays on thiserror and time
- g10: contract.ts and fixtures change, so typecheck, vitest and build pass; run after cargo test
- g13: contract.ts only mirrors; inUse is computed in Rust; ui fixtures change data only, no UI logic
- g17: INV-E5 recorded in the spec in this phase, with inv_e5_ tests
- g18: no schema change and no new migration; names_category is a plain query in the store
- g19: in-use check through the ExpenseRepository port inside the same unit of work as the delete; no SQL outside the store
- g20: deleting an unused landlord-added category was decided 2026-12-24 (simple in-page Yes / Cancel) and is written into CLAUDE.md before the command is built; built-in categories never deleted per user decision; no UI in this phase
- g21: GLOSSARY words used (Expense category); no screen logic touched
- g22: commit subject 'Horizon 32 — Delete an unused Expense category (Rentbook)'

<details><summary>Reference — full rubric</summary>

**inv-e5-never-delete-used-or-built-in** (minScore 8) — Spec §6 'a category in use cannot be deleted' and the user's decision 'the built-in nine are rename-only, never deleted', enforced in core in one unit of work. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- Core test inv_e5_category_in_use_is_not_deleted: an added category named by an Expense returns CategoryInUse and still lists afterwards
- Core test inv_e5_built_in_category_is_not_deleted: each of the nine seeded categories, including an unused one such as Insurance, returns BuiltInCategory
- A test deletes an unused landlord-added category and it no longer lists
- A test renames a built-in then tries delete: still BuiltInCategory (the seed key, not the name, decides)
- delete_expense_category through the command returns ErrorKind::Domain for both refusals, with a message naming no id
- The spec file records INV-E5 next to INV-E1–E4 and INV-E6

Failure examples:
- Plausible: BuiltInCategory is decided by comparing the name with the nine labels, so a renamed built-in becomes deletable
- Plausible: the in-use check uses the current year's Expenses only

**in-use-check-through-port-and-flag** (minScore 8) — ExpenseRepository::names_category is the only in-use check; delete_category calls it in the same unit of work as the delete, and list_expense_categories uses it for inUse, in Rust (g13, g19); core keeps thiserror and time only. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- names_category is on the ExpenseRepository trait and implemented by the SQLite repo, the in-memory Stage in core unit_of_work.rs, the in-memory test repo in expenses/application/use_cases.rs and BrokenExpenses in broken_storage.rs
- src-tauri/tests/expenses_commands.rs records an Expense in a landlord-added category and asserts only that row has inUse true; deleting the Expense flips it back to false
- A test records an Expense dated in an earlier year and asserts its category still reports inUse true and refuses delete
- The serialized row uses camelCase keys `inUse` and `builtIn` (checked by a serde_json test or the contract mirror test in contract.test.ts)
- Commands in src-tauri/src/commands/expenses.rs only call the use case and the port; `grep -rn 'rusqlite\|tauri' crates/rentbook-core/src` is empty and no new migration file exists

Failure examples:
- Plausible: inUse computed from the year's listed expenses only, so a category used only in an earlier year shows inUse false
- Plausible: names_category is added to the SQLite repo but BrokenExpenses is left unimplemented, so the workspace fails to compile in test cfg
- Plausible: the command checks in-use with a separate query before calling delete, so the refusal is not atomic with the delete

**delete-command-registered-and-decision-recorded** (minScore 8) — delete_expense_category is pub async fn with spawn_blocking in all four registries; every count pin rises by 1 from the current count; CLAUDE.md's confirmation list names deleting an unused landlord-added category with a simple in-page Yes / Cancel. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- src-tauri/tests/commands.rs's two pins and src-tauri/tests/no_path_commands.rs's `count, …` pin are each exactly 1 higher than on the commit before this phase
- src-tauri/tests/expenses_commands.rs has command tests for delete, including a refused delete that leaves the list unchanged
- CLAUDE.md's 'Confirmation follows the decisions' list has a bullet for deleting an unused, landlord-added Expense category (simple in-page Yes / Cancel) stating built-in ones are renamed only, and it lands in this phase's commit

Failure examples:
- Plausible: the no_path_commands.rs pin is not raised with the other two
- Plausible: the CLAUDE.md bullet is left for the UI phase, so the destructive command exists before its decision is recorded

Healer hint: Most likely failure is a built-in check by name, or names_category missing from one of the four ExpenseRepository implementations; decide built-in by seed key and grep every `impl ExpenseRepository`.

</details>

### Phase 6 — Add Expense categories section to Settings page

Technical ID: `settings-expense-categories-section` · Expenses · interface · blast radius small

**Goal** — The Settings page gets an Expense categories section that lists every category, opens the right-hand slide-over to add or rename one, and offers Delete only for a landlord-added category Rust reports as unused, after a simple in-page Yes / Cancel.

**Why** — This is the screen the landlord uses to manage categories; the rules already exist in Rust. The UI shows only what the commands return, so it never decides itself whether a category is in use.

**Changes**
- List categories from list_expense_categories, using the inUse and builtIn flags Rust returns.
- Add and Rename open ExpenseCategoryForm inside SlideOver; closing drops unsaved input without asking; a refusal (duplicate or empty name) shows in the slide-over's refusal area.
- Show Delete only when inUse is false and builtIn is false; clicking it shows BulkDeleteConfirm (count 1, a question naming the category) with Yes / Cancel; never window.confirm, alert or prompt.
- After any change, reload the list from Rust so a rename shows at once.
- Put the section's styles in a new ui/src/styles/screens/settings-categories.css imported from index.css; className only.
- Add a design-guide.md §4 line: deleting an unused Expense category uses a simple in-page Yes / Cancel (BulkDeleteConfirm); built-in and in-use categories offer no Delete.
- Tests: list renders, add and rename go through the slide-over, Delete hidden for in-use and built-in rows, Yes calls delete_expense_category and Cancel does not.
- Pass inUse / builtIn (Rust → Delete visibility) through ui/src/screens/ExpenseCategoriesSection.tsx, which does not carry it today.

**Files / areas**
- ui/src/screens/SettingsScreen.tsx, SettingsScreen.test.tsx
- ui/src/screens/ExpenseCategoriesSection.tsx, ExpenseCategoriesSection.test.tsx (new)
- ui/src/screens/ExpenseCategoryForm.tsx, ExpenseCategoryForm.test.tsx (new)
- ui/src/styles/screens/settings-categories.css (new), ui/src/styles/index.css
- docs/design-guide.md

**How to verify**
- Delete is offered only for an unused landlord-added category, after a simple in-page Yes / Cancel — ExpenseCategoriesSection.test.tsx: a row with builtIn true has no Delete button; a row with inUse true has no Delete button; a row with both false has one
- Add and rename go through the slide-over and show Rust's refusals — ExpenseCategoryForm.test.tsx: submitting calls add_expense_category with the typed name; rename prefills the current name and calls rename_expense_category with the id
- Section renders what Rust returns and follows the styling rules — ui/src/styles/screens/settings-categories.css exists and is imported from ui/src/styles/index.css; `grep -n 'style={' ui/src/screens/ExpenseCategoriesSection.tsx ui/src/screens/ExpenseCategoryForm.tsx` is empty

**Done when** — An Expense categories section on the Settings page where the landlord can add, rename and delete unused landlord-added categories, covered by its vitest tests., and every check under *How to verify* passes its bar.

**Depends on** — Add rules to add and rename categories, Add the rule to delete an unused category, Add Settings page with password change

**Guards**
- g4: styles in settings-categories.css via className, no inline style
- g13: inUse and builtIn come from Rust; the UI computes neither
- g20: delete uses BulkDeleteConfirm per the 2026-12-24 decision; no window.confirm/alert/prompt
- g21: design-guide read first; §4 line added for deleting an unused Expense category
- g10: typecheck, vitest and build pass, run after cargo test
- g22: commit subject 'Horizon 32 — Expense categories in Settings (Rentbook)'

<details><summary>Reference — full rubric</summary>

**delete-only-unused-landlord-added-with-yes-cancel** (minScore 8) — User decision: delete of an unused landlord-added category uses a simple in-page Yes / Cancel; built-in nine are rename-only. The UI decides visibility only from inUse and builtIn returned by Rust. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- ExpenseCategoriesSection.test.tsx: a row with builtIn true has no Delete button; a row with inUse true has no Delete button; a row with both false has one
- Clicking Delete shows BulkDeleteConfirm (role=group, Yes and Cancel buttons) with a question naming the category, like VendorsScreen's "Delete this vendor? Its documents are kept."
- Yes calls delete_expense_category with that id and reloads the list; Cancel calls nothing and hides the confirm
- If delete is refused by Rust (e.g. it became in use), the refusal is shown and the row stays
- `grep -rn 'window.confirm\|alert(\|prompt(' ui/src/screens/ExpenseCategories*` is empty

Failure examples:
- Plausible: Delete is hidden by comparing names to the nine labels, so a renamed built-in shows Delete
- Plausible: the confirm question is the default 'Delete 1 document and its links?' because the question prop was not passed

**slide-over-add-rename-refusals** (minScore 7) — ExpenseCategoryForm in SlideOver submits to add/rename, shows refusals (empty, duplicate) in SlideOver's refusal area, drops unsaved input on close without asking, and reloads the list after success so a rename shows at once. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- ExpenseCategoryForm.test.tsx: submitting calls add_expense_category with the typed name; rename prefills the current name and calls rename_expense_category with the id
- A test where the mocked command rejects with a duplicate-name error shows that message in the slide-over's refusal area and keeps the slide-over open
- A test closing the slide-over with typed input calls no command and shows no confirm
- After a successful rename, the section's test asserts list_expense_categories was called again and the new name is shown

Failure examples:
- Plausible: the UI trims or lowercases names itself to pre-check duplicates, duplicating INV-E6 and diverging from Rust
- Plausible: after rename the local list is patched by hand, so inUse flags go stale

**ui-renders-not-decides** (minScore 8) — Layer: the section holds no category rule; styles live in settings-categories.css via className; design-guide §4 records the new delete confirmation. Scale: 10 = no reviewer could ask for more; 8 = competent, complete; minScore = acceptable.

Pass criteria:
- ui/src/styles/screens/settings-categories.css exists and is imported from ui/src/styles/index.css; `grep -n 'style={' ui/src/screens/ExpenseCategoriesSection.tsx ui/src/screens/ExpenseCategoryForm.tsx` is empty
- The list order on screen equals the order list_expense_categories returned (test with a deliberately unsorted mock)
- docs/design-guide.md §4 Behaviour has a line, beside the Bulk delete and Undo-a-Hold lines, for deleting an unused Expense category with BulkDeleteConfirm, noting built-in and in-use ones offer no Delete
- SettingsScreen.test.tsx still passes its password-form tests with the new section present

Failure examples:
- Plausible: the section sorts categories alphabetically in the UI, moving the nine away from the seeded order

Healer hint: Most likely failure is Delete visibility or the confirm question computed in the UI; drive both from inUse/builtIn and pass an explicit question naming the category to BulkDeleteConfirm.

</details>

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: vault password re-wrap | present. UnlockedVault::change_password(current,new,params) at vault.rs:176; EmptyPassword at :181; atomic keyfile re-wrap via write_password_wrap (:189). No command or Session method calls it. | crates/rentbook-vault/src/vault.rs | Password phase adds no crypto: Session::change_password + change_password command + UI. |
| needs: Session access to the Unlocked vault | present. Session (session.rs:89) holds Mutex<SessionState> and params (:92, default in lib.rs:29, insecure_for_tests in tests). Helper unlocked(&mut SessionState) at session.rs:715 returns &mut UnlockedVault or Locked. Session::set_new_password (:222-247) is the pattern (ensure_not_in_use, self.params). | src-tauri/src/session.rs | Session::change_password(current,new): ensure_not_in_use, lock, unlocked(&mut state)? (INV-S10 Locked), vault.change_password(..., self.params). Stays Unlocked. |
| needs: recovery command precedent | present. commands/recovery.rs set_new_password: pub async fn, State<Arc<Session>>, Zeroizing::new(password), spawn_blocking(move \|\| session.set_new_password(..)).await.map_err(join_failed)? | src-tauri/src/commands/recovery.rs | Copy the shape for change_password(current_password,new_password) in a new commands/settings.rs. |
| needs: ErrorKinds | present. WrongPassword (error.rs:12), EmptyPassword (:17), mapped from VaultError at :209/:214; Locked, WrongState, Validation, Domain exist. | src-tauri/src/error.rs | No new ErrorKind; contract ErrorKind mirror unchanged. |
| needs: INV-S9/S7/S14 tests | present at vault/store only: password_change.rs (inv_s9_* :63,:85; inv_s7_* :122; empty :143), import.rs inv_s14_old_export_opens_after_password_change (:140), export_import_round_trip.rs:294. No app-layer test through Session/command. | crates/rentbook-vault/tests/import.rs | Add app-layer Slice 1 acceptance test in src-tauri/tests (backup_commands.rs has Session harness :518 and export_of helper :540). |
| needs: category domain type | present as fixed enum ExpenseCategory, nine variants + ALL (expense.rs:11-35); ExpenseDetails.category (:42); Expense::category() (:94); test all_lists_the_nine_seeded_categories_once (:258). ExpensesError has no category variants. | crates/rentbook-core/src/expenses/domain/expense.rs | Replace with ExpenseCategoryId + ExpenseCategory aggregate; new errors EmptyCategoryName/DuplicateCategoryName/CategoryInUse/UnknownCategory mapped in error.rs From<AppError> (~:578-666). |
| conflict: blast radius of enum to stored data | ExpenseCategory: 91 uses in 13 Rust files — core expense.rs 16, use_cases.rs 5, contract_expenses.rs 3, documents/application/use_cases.rs 3, contract_roll_up.rs 2, contract_vendors.rs 2, year.rs 2, domain/mod.rs 1; store mapping/expenses.rs 24, tests/expense_migration.rs 6, vendor_migration.rs 2; app commands/expenses.rs 18, tests/documents_commands.rs 2. Mostly fixtures `category: ExpenseCategory::Repair`. UI: contract.ts (:399,:410,:416,:440), contract.test.ts:76-81, ExpenseForm.tsx (:3,:42,:79-80), ExpenseForm.test.tsx (:3,:23-25), expenseFixture.ts, ExpensesScreen.tsx:253/258 and VendorsScreen.tsx:319 render row.category as a string. |  | Dedicated phase for the type swap; seeded-id helper in core test support so fixtures change mechanically. Screens need no change if row DTO keeps category as a display-name string. |
| conflict: IPC contract uses display labels as category value | EXPENSE_CATEGORIES [&str;9] labels (commands/expenses.rs:22); parse_category by index (:208-212); category_label (:276-287) for row (:262); expense_label (:302-308) used by commands/documents.rs:551,:630. Tests expenses.rs:329-344 and tests/expenses_commands.rs:213 (unknown category refused as Validation). | src-tauri/src/commands/expenses.rs | ExpenseInput → categoryId: number; row DTO carries categoryId + name. g3 EXPENSE_CATEGORIES mirror test must be removed/replaced (intended guard change). Document link labels look up the name inside the unit of work. |
| needs: store column for category | present. 0012_expenses.sql: category TEXT NOT NULL, no CHECK/index/FK. Stored codes REPAIR … OTHER via fixed match in mapping/expenses.rs:5-30; read/written expense_repository.rs:77,:127. MIGRATIONS static [Migration; 13] (migrations/mod.rs:3). | crates/rentbook-store/src/migrations/0012_expenses.sql | 0015 creates expenses_category (id INTEGER PK, key TEXT NULL for seeded code, name TEXT NOT NULL), seeds nine rows; add category_id via ALTER + UPDATE from codes (or keep code column as key). Bump MIGRATIONS to 14. |
| needs: upgrade test path | present. tests/expense_migration.rs (:159 saves ExpenseCategory::ALL) and vendor_migration.rs are precedents; export_v1_fixture.rs:38 imports invented-schema-9 fixture so 0015 runs on it too. | crates/rentbook-store/tests/expense_migration.rs | Add category_migration.rs: schema-14 vault with one Expense per code, migrate, assert each keeps its category. Rewrite expense_migration.rs's ALL use. |
| needs: Vendors precedent (h29) | present. vendor.rs (INV-E2 to_lowercase :70); vendor_use_cases.rs (add :7, edit :17, set_hidden :29, inv_e2 tests :119-169); application/vendor_removal.rs:13 delete_vendor checks ExpenseRepository::names_vendor in the same transaction → VendorInUse; ports.rs VendorRepository; unit_of_work.rs:92 expenses_and_vendors() (in-memory :223/:276; SqliteTransaction rentbook-store/src/unit_of_work.rs:89/:142); store vendor_repository.rs + 0013_vendors.sql; commands/vendors.rs; tests/vendors_commands.rs; ui VendorsScreen.tsx, VendorForm.tsx (+tests), BulkDeleteConfirm at VendorsScreen.tsx:214. | crates/rentbook-core/src/application/vendor_removal.rs | Mirror it: ExpenseCategoryRepository, widen unit of work accessor on both implementations, ExpenseRepository::names_category(id). No hidden flag. |
| needs: invariant id for category rules | missing. Spec defines INV-E1..E4 only; category in-use rule (spec :282) has no id; name uniqueness unstated. | docs/Rentbook — Personal Lease & Rent Manager.md | Record INV-E5 (category in use not deleted) and INV-E6 (names unique ignoring case) in spec + decisions before building. |
| needs: delete-unused decision recorded | missing in decisions.md (only :198) and design-guide.md:55-65 destructive list. | docs/design-guide.md | Add decision line (PLAN output) and a design-guide §4 bullet for deleting an unused Expense category with BulkDeleteConfirm. |
| needs: GLOSSARY terms | missing 'Expense category' and 'Settings' (GLOSSARY.md has Expense :147, Vendor :151). | GLOSSARY.md | Add entries (g21). |
| needs: settings table | present but vault-owned key/value settings (vault 0001_init.sql; vault/src/settings.rs). Store has no settings repository. | crates/rentbook-vault/src/settings.rs | Categories get their own store table expenses_category; no settings repository this round. |
| needs: Sidebar and Shell wiring | present. PAGES const in ui/src/screens/Sidebar.tsx:1, ICONS :4-14; ShellScreen.tsx page branches :162-170, PAGE_ACTIONS :19; ShellScreen.test.tsx:15 repeats PAGES. design-guide.md:24-26 new page rules. | ui/src/screens/Sidebar.tsx | Add Settings to PAGES/ICONS, SettingsScreen branch, update test copy; one primary action. |
| conflict: SecretFields does not fit password change | design-guide.md:77 says password entry uses SecretFields, but SecretFields.tsx is a password-vs-recovery-words chooser. SetupScreen.tsx (:141-153) and RecoveryScreen.tsx (:151-164) new-password forms use plain type=password inputs cleared after submit. | ui/src/screens/SecretFields.tsx | Follow RecoveryScreen pattern (current, new, repeat); clarify design guide; no recovery words as current secret (INV-S16). |
| needs: Yes/Cancel and slide-over components | present. BulkDeleteConfirm.tsx (count,busy,question?,label?,onYes,onCancel); SlideOver.tsx ({title,onClose,refusal,children}). | ui/src/screens/BulkDeleteConfirm.tsx | Category delete uses BulkDeleteConfirm; add/rename in SlideOver; offer Delete only when Rust says inUse=false. |
| guard g1: command count pins | Two numeric pins 67 in src-tauri/tests/commands.rs :671 and :712; lists build.rs COMMANDS, lib.rs generate_handler!, capabilities/default.json; contract.test.ts:44 checks contract.ts vs generate_handler!. | src-tauri/tests/commands.rs | 68 after change_password, 72 after four category commands; update all lists + contract.ts in the same change. |
| guard g3: EXPENSE_CATEGORIES mirror test | contract.test.ts:76-81 regex-matches EXPENSE_CATEGORIES in commands/expenses.rs and throws if missing. | ui/src/ipc/contract.test.ts | Phase removing the list must replace that test and update CLAUDE.md wording — intended guard change. |
| guard g18: migration rules | Next 0015; MIGRATIONS [Migration; 13] → 14; fixed-match mapping; user copies vault folder before first unlock with a new migration. | crates/rentbook-store/src/migrations/mod.rs | Array bump, schema-14 upgrade test, user note; never edit 0012/0013. |
| guard g2: no path fields | Proposed names current_password/new_password/category_id/name are safe. | src-tauri/tests/no_path_commands.rs | No impact. |
| conflict: spec typed confirmation vs Yes/Cancel | Spec :572 says destructive ops need typed confirmation; design-guide narrows per action. |  | Cite the 2026-12-24 decision. |
| needs: stable key for MortgageInterest | missing. Nothing reads a category for reporting yet; Annual Report will special-case MortgageInterest (spec :283, D24). |  | Nullable fixed key column on seeded rows, never changed by rename; decide whether seeded rows are deletable. |

## Repo guards this plan works under

| Id | Enforces | Fires | Defined in | Phases |
|---|---|---|---|---|
| g1 | Every command is in build.rs COMMANDS, generate_handler! and capabilities, is a pub async fn using spawn_blocking; the pinned command count (67, asserted at commands.rs:671 and :712, three places) must match. | cargo test | src-tauri/tests/commands.rs + CLAUDE.md | 1, 2, 3, 4, 5 |
| g2 | No command parameter, result or field has a path type or a name containing path/dir/folder. | cargo test | src-tauri/tests/no_path_commands.rs | 1, 2, 3, 4, 5 |
| g3 | Every command/DTO mirrored in ui/src/ipc/contract.ts; EXPENSE_CATEGORIES in contract.ts must equal EXPENSE_CATEGORIES in src-tauri/src/commands/expenses.rs, in order; errors redacted, no ids. | npm test | ui/src/ipc/contract.test.ts + CLAUDE.md | 1, 2, 3, 4, 5 |
| g4 | CSP pinned; style with className, no inline style except data-driven widths. | cargo test | src-tauri/tests/csp.rs | 1, 2, 3, 4, 5, 6 |
| g5 | Only tauri-plugin-dialog; no HTTP clients. | cargo test | src-tauri/tests/plugins.rs + deny.toml | all (repo-wide) |
| g6 | Every dependency pinned exactly; lockfiles committed. | CI | scripts/check-pins.sh | all (repo-wide) |
| g7 | rentbook-core normal dependencies are exactly thiserror and time. | CI | .github/workflows/ci.yml | 1, 2, 4, 5 |
| g8 | cargo fmt --check and clippy -D warnings pass. | CI | .github/workflows/ci.yml | all (repo-wide) |
| g9 | cargo test --workspace --locked passes; run sequentially, not overlapping UI gates. | CI | .github/workflows/ci.yml | 1 |
| g10 | UI typecheck, vitest and vite build pass. | CI | .github/workflows/ci.yml | 2, 3, 4, 5, 6 |
| g11 | cargo deny, npm audit, gitleaks; local only with consent. | CI only | ci.yml security job | all (repo-wide) |
| g12 | Same gate list as CI. | pre-push | .githooks/pre-push | all (repo-wide) |
| g13 | UI never computes money or dates and never touches keys; renders what commands return. | UI change | CLAUDE.md (ADR 0001) | 2, 3, 4, 5, 6 |
| g14 | Never push; never launch the app; never touch ~/Library/Application Support/app.rentbook.desktop. | always | CLAUDE.md | 3 |
| g15 | No network, HTTP clients, telemetry, CDN assets or web fonts. | deps | CLAUDE.md | all (repo-wide) |
| g16 | No real personal data in tests/fixtures. | tests | CLAUDE.md (h1) | 1 |
| g17 | Every in-scope INV-X# has a test named inv_x#_…. | invariants | CLAUDE.md (g11) | 1, 3, 4, 5 |
| g18 | New migration = new file (next is 0015) + MIGRATIONS array bump; never edit an applied one; upgrade test from an old vault; store mapping by fixed match strings, never Display. | store/migration | CLAUDE.md (g7, h6) | 1, 2, 4, 5 |
| g19 | Contexts talk only via read ports; no SQL outside store and vault; forbid(unsafe_code); ledger append-only; local date only from LocalDateClock. | architecture | CLAUDE.md | 1, 2, 3, 4, 5 |
| g20 | A new destructive action needs a decision first (deleting an unused category: decided 2026-12-24, simple in-page Yes / Cancel); never window.confirm/alert/prompt. | destructive actions | CLAUDE.md (spec §12 + decisions) | 2, 3, 4, 5, 6 |
| g21 | Use GLOSSARY words; read design-guide.md before touching a screen (passwords use SecretFields). | naming, screens | CLAUDE.md + GLOSSARY.md + docs/design-guide.md | 1, 2, 3, 4, 5, 6 |
| g22 | Read decisions.md first; tests next to code; commit subject 'Horizon N — <what> (Rentbook)'. | behaviour, commits | CLAUDE.md | 1, 2, 3, 4, 5, 6 |

## Out of scope

- Auto-lock time setting: user kept it fixed.
- 60-day ending-soon window setting: user kept it fixed.
- Password reset without the old password or all 24 recovery words (spec §9, INV-S16).
- Re-encrypting the database or changing the recovery words on a password change (D11).
- Hiding or merging categories, or moving Expenses between categories.
- Annual Report grouping by category; this round only keeps seeded keys stable for it.
- Import from the Backup page (horizon 24 decision).
- The owed hand checks in the running app (g14).
- Other remaining Slice 1 pieces (cross-page refresh, notice flags, ledger corrections).
- Password strength policy beyond 'not empty' — not asked for
- A general store settings repository — categories get their own table; nothing else needs one yet

## Success criteria

- Done and correct means all of the following. (1) A Settings item in the sidebar opens a Settings page that follows design-guide.md. (2) A change_password command takes the current password and a new password and calls UnlockedVault::change_password through the Session. A wrong current password changes nothing and maps to WrongPassword (INV-S7). An empty new password maps to EmptyPassword. The database file and the recovery wrap are byte-identical afterwards (INV-S9). A new test, named for the Slice 1 criterion, shows the DB is not re-encrypted and that an export taken before the change still opens with its export-time password (INV-S14). (3) Migration 0015 turns Expense categories into stored records seeded with Repair, Insurance, PropertyTax, BuildingFees, AgentFees, Accountant, BankFees, MortgageInterest and Other. Every existing Expense keeps its category. An upgrade test from an 0014 vault proves it (g7). (4) Commands to list, add, rename and delete categories exist. Names are trimmed, non-empty, at most 255 characters and unique ignoring case. A rename shows everywhere at once. Deleting a category any Expense uses, or one of the nine built-in categories, is refused in core (inv_e5_ tests); deleting an unused landlord-added one needs a simple in-page Yes / Cancel (BulkDeleteConfirm). (5) The Expense form's category picker and the Expenses page read categories from Rust instead of the fixed EXPENSE_CATEGORIES list. (6) Every new command is in build.rs COMMANDS, generate_handler!, capabilities and ui/src/ipc/contract.ts. The command-count pins are updated, there are no path fields, and errors are redacted and id-free. (7) The full g10 gate passes, with cargo and the UI gates run one after the other.
- Replace fixed Expense category list with stored records: Migration 0015 with its schema-14 upgrade test, after which every Expense refers to a stored, seeded category and all existing Expense, Vendor and Documents tests pass unchanged in meaning.
- Add category list command for the Expense form: The list_expense_categories command, with the Expense form's picker reading from it and no EXPENSE_CATEGORIES constant left in Rust or TypeScript.
- Add Settings page with password change: A Settings page reachable from the sidebar whose password form changes the password through the change_password command, proven by the Slice 1 acceptance test in src-tauri/tests/settings_commands.rs.
- Add rules to add and rename categories: The add_expense_category and rename_expense_category commands enforcing INV-E6, with inv_e6_ tests passing.
- Add the rule to delete an unused category: The delete_expense_category command and the inUse flag on list_expense_categories, enforcing INV-E5 with inv_e5_ tests passing, and the delete confirmation recorded in CLAUDE.md.
- Add Expense categories section to Settings page: An Expense categories section on the Settings page where the landlord can add, rename and delete unused landlord-added categories, covered by its vitest tests.

## Candid review

Verdict: **Go**. Biggest worry: phase 1 first planned to rebuild the whole Expenses table on the landlord's only vault. That was unnecessary, because nothing references the table and 0013 already used `ADD COLUMN`. Fixed: 0015 uses `ALTER TABLE … ADD COLUMN` plus `UPDATE`, then `DROP COLUMN`.

- Category rows: ~100 B × ≤60 ≈ 6 KB vs SQLite limits — ok
- In-use check per list call: ≤60 EXISTS queries vs interactive latency — ok

## Alignment preview

Accepted at the first preview. Three review fixes were applied before the rubrics: no table rebuild; the delete decision recorded in CLAUDE.md before delete is built; the built-in flag on the list row from the start.

## Quality gate

Full path, one gate iteration. The critic raised 0 blockers and 4 majors (phase too wide, port in an interface phase, missing guard notes, success criteria contradicting the built-ins rule). All 4 were healed, with the user approving the phase split (5 → 6 phases). These minors were also healed: absolute count pins replaced with "+N", recovery-wrap check made required, DuplicateCategoryName pinned to Domain, table named `expenses_category`, duplicate deferred entries removed. Accepted debt: 0. No verification call was needed. Citations: 52 of 52 confirmed. One combined guard note was split mechanically.

## Cost

9 Agent calls against a budget of 9–11: memory brief, analysis, discovery, decomposition, candid review, rubrics, critic, healer, plus 0 patch calls (the review fixes were applied mechanically). Stage 2 and Stage 3.5 were skipped.

## Full analysis

Domain shape: **business** — The work models rules a landlord would recognise: which Expense categories exist, that a category in use cannot be deleted, and that a password change keeps the vault and old exports openable.

| Term | Meaning |
|---|---|
| Settings | The sidebar page where the landlord changes the password and manages Expense categories. |
| Password change | Re-wrapping the master key under a new password after giving the current one; DB and recovery wrap untouched (INV-S9, D11). |
| Recovery words | The 24 words that open the vault without the password; unchanged by a password change. |
| Export | An encrypted backup file; keeps opening with its export-time password after a later change (INV-S14). |
| Expense category | A named class of Expense; the spec's nine are seeded as built-in categories; the landlord can add categories, rename any, and delete only a landlord-added one no Expense uses. |
| Seeded category | One of the nine built-in categories created at setup or by migration; keeps a stable key across renames; can be renamed but never deleted. |
| Category in use | A category at least one Expense names; never deleted. |
| Delete unused category | Removing a landlord-added category no Expense names, after a simple in-page Yes / Cancel; built-in categories are never deleted. |

**Assumptions**
- The vault side of password change already exists and is tested: UnlockedVault::change_password (vault.rs:176) and the tests in password_change.rs and import.rs. This horizon adds the command, the Session wiring and the UI. It does not add new crypto.
- The command uses the same production Argon2Params as setup and set_new_password (the recovery.rs precedent).
- The form asks for the current password, the new password, and the new password a second time. The UI only checks that the two new entries match. Any password policy beyond 'not empty' is out of scope.
- After a successful change the session stays unlocked. The next unlock needs the new password, and the recovery words keep working.
- Category names follow the Vendor rules (INV-E2 style): trimmed, compared with Rust Unicode to_lowercase, unique without a SQLite UNIQUE/NOCASE index, at most 255 characters. Refusals reuse existing ErrorKinds (Validation, Domain).
- Each seeded category keeps a stable key that survives a rename, so the future Annual Report can still find MortgageInterest. Expenses reference a category by id or key, never by display name. Store mapping uses fixed match strings (h6).
- 'Category in use' means at least one Expense names it, whatever the Expense's year or Property. It is checked inside the same unit of work as the delete.
- confirmed: delete-unused-category with a simple in-page Yes / Cancel; recorded in decisions.md before it is built.
- Add and rename forms open in the right-hand slide-over (horizon 12 decision).

**Risks**
- Turning the fixed ExpenseCategory enum into data touches core (Expense, INV-E1 tests), the store mapping (category_text), migration 0012's TEXT codes, the expenses commands, contract.ts EXPENSE_CATEGORIES and ExpenseForm. A wide blast radius can break existing Expense tests or the Documents roll-up.
- Migration 0015 has to map the existing upper-case codes (REPAIR, PROPERTY_TAX, …) onto the seeded rows without losing an Expense. Applied migrations must not be edited. The user should copy the vault folder before the first unlock with 0015.
- Deleting or renaming the seeded MortgageInterest (or Other) could break the deferred Annual Report's special handling. Needs a stable key or an explicit rule.
- change_password runs Argon2 twice; must run in spawn_blocking, and the UI needs a pending state.
- change_password must go through the Session's Unlocked vault and return Locked when locked (INV-S10).
- The command count is pinned in three places; each new command must update all of them.
- cargo test overlapping UI gates can fail documents_commands.rs setup; run gates sequentially.
- Password fields must be cleared after submit and never echoed in errors.
- Vision has drifted; horizon 32 mixes a Slice 1 item (password change) with a Slice 3 item (categories).
