# Next horizon brief — after horizon 28 (Expenses)

Written by horizon 28's PLAN run. Describes the next unstarted horizon: horizon 29, Vendors (user-confirmed second round).

## Carried over from horizon 28

- Expense drop-down in the Documents filter bar (RECORD_KINDS entry plus Rust record_rows for expenses) — gate 1 (asked for): excluded by the prerequisite constraint; expense documents are reached from the expense's own Documents panel this horizon
- Property filter rolling up to that property's expenses on the Documents page — gate 2 (needed now): nothing in this horizon depends on it
- Extracting DraftLeaseForm's private Field component into a shared module — gate 4 (not ceremony) for this horizon: ExpenseForm copies the small label pattern; extraction can come with the Vendors form in horizon 29
- New expense-specific ErrorKinds (e.g. UnitNotOnProperty, NonPositiveExpense) — gate 2 (needed now): refusals map to existing Validation/Domain kinds with clear redacted text; add kinds only if the screen needs to react to them differently
- Expense rows in export_import_round_trip.rs — gate 2 (needed now): the database is exported whole, so expenses travel without a format change; an extra fixture row is optional

## Unknowns

- Did Horizon 28 land the shapes it planned? The vendor work builds directly on them: the UnitOfWorkTransaction::expenses() accessor, SqliteExpenseRepository, migration 0012 with table expenses_expense, expenses_for_year, ExpenseRowDto/ExpensesYearDto, EXPENSE_CATEGORIES, remove_record_documents(kind, id), BulkDeleteConfirm's optional question prop, and the command count of 57.
- Should Vendor email (and phone) be validated? Tenant has a private is_plausible_email in crates/rentbook-core/src/leasing/domain/tenant.rs, but spec §6.3 sets no format rule for vendor contact fields or businessNumber.
- What does 'unique ignoring case after trimming' (INV-E2) mean for non-ASCII names? Rust's std to_lowercase handles Unicode, but SQLite lower() and COLLATE NOCASE fold only ASCII, so a store-level unique index would not match the core rule.
- When an unused vendor is deleted, what happens to the Documents linked to it? The vendors-grilling decisions say only that an expense delete leaves its Documents unlinked. They are silent for vendor delete.
- Should the Vendors page's year list always include today's year (as list_expenses does), or only the years in which that vendor has expenses?
- How should an Expense row label a vendor that has since been hidden: plain name, or name plus a 'hidden' marker? The name must come from Rust either way.
- Does edit_expense need the stored vendorId to apply INV-E4? Keeping a hidden vendor already on the expense is allowed, but switching to a hidden vendor is refused.

## Research

- Read the finished Horizon 28 roadmap and state.md under docs/roadmaps/rentbook/ to confirm the final expense DTO, accessor, contract-suite and command names before planning against them.
- Read spec v0.5 §6.3 (Vendor AR, INV-E2..E4) and the acceptance lines around 'docs/Rentbook — Personal Lease & Rent Manager.md' :616-619. Also read decisions.md lines 192-199 ('| vendors grilling |') and D27/D28. These bind the scope.
- List every test that uses 'vendor' as the example of an unknown EntityKind, since each must move to another invented kind: crates/rentbook-core/src/documents/application/use_cases.rs:536, crates/rentbook-core/src/documents/domain/document.rs:478, crates/rentbook-store/tests/document_repository.rs:215, and src-tauri/tests/documents_commands.rs:334,339,730,813,914,916,1301,1760. Check that the new kind is not 'expense', which Horizon 28 makes real.
- Trace every EntityKind exhaustive match and RepositoryLinkedEntities construction site that Horizon 28 touched for Expense (about 9 sites across core, the contract suite, store tests and src-tauri documents.rs). Adding Vendor repeats the same edits.
- Check the migration chain after Horizon 28: MIGRATIONS length, the version-list asserts in crates/rentbook-store/tests/lease_repository.rs and ledger_repository.rs, and the upgrade-test template (document_note_migration.rs or Horizon 28's expense_migration.rs) for a 'from 0012' upgrade test.
- Read TenantsScreen.tsx as the nearest model for a contact-details sidebar page with a SlideOver form and a DocumentsPanel, and read GLOSSARY.md 'Vendor' / 'Hidden vendor' for the _Avoid_ words (Supplier, contractor, payee, Archived, deleted, inactive vendor).
- Check how ErrorKind and ERROR_KINDS are kept in sync (src-tauri/src/error.rs, ui/src/ipc/contract.ts, contract.test.ts) before deciding whether a duplicate name or a vendor in use needs its own kind.

## Decisions needed

- Where INV-E2 is enforced: a core-only check through a repository lookup by normalized name, or also a store column holding the normalized name with a UNIQUE index.
- Migration shape: one new migration that creates the vendors table and adds a nullable expenses_expense.vendor_id column, or two migrations. Either way 0012 is not edited.
- Whether deleting an unused vendor unlinks its Documents in the same run (via remove_record_documents(Vendor, id)) and keeps them stored, as expense delete does. This is a destructive-action detail that has no recorded decision yet.
- How the UI learns whether Delete or Hide applies: Rust returns an inUse or deletable flag per vendor (the UI may not infer it), and delete_vendor refuses a vendor that is in use. Also whether that refusal gets its own ErrorKind.
- Unit-of-work accessor shape: widen the Horizon 28 expenses() tuple to carry a VendorRepository, or add a separate vendors() accessor. Vendor stays inside the Expenses module per spec v0.5, so no cross-module port is needed.
- Vendor contact validation: reuse the tenant email rule by moving it to the shared kernel, copy it, or apply no format rule.
- How the Vendors page gets its per-vendor expenses and yearly totals: a vendor filter on expenses_for_year or a separate Rust query, with the year list and its default year computed in Rust.
- Whether this horizon also adds the Documents filter-bar drop-downs for both Expense and Vendor (deferred from Horizon 28), or leaves both reachable only from each record's own Documents panel.
- Whether to extract DraftLeaseForm's private Field component now that a third form (the vendor form) needs it (deferred from Horizon 28).

## Artifacts to inspect

- docs/Rentbook — Personal Lease & Rent Manager.md
- docs/roadmaps/rentbook/decisions.md
- GLOSSARY.md
- crates/rentbook-core/src/documents/domain/document.rs
- crates/rentbook-core/src/documents/application/linked_entities.rs
- crates/rentbook-core/src/documents/application/use_cases.rs
- crates/rentbook-core/src/application/unit_of_work.rs
- crates/rentbook-core/src/application/contract.rs
- crates/rentbook-core/src/leasing/domain/tenant.rs
- crates/rentbook-store/src/migrations/mod.rs
- crates/rentbook-store/tests/document_repository.rs
- src-tauri/src/commands/documents.rs
- src-tauri/tests/documents_commands.rs
- ui/src/screens/TenantsScreen.tsx
- ui/src/screens/DocumentFilterBar.tsx

## Recommended scope

Horizon 29 should be the user-confirmed second Expenses-and-Vendors round and nothing more. It covers the Vendor aggregate in the Expenses module: name required; phone, email, address, business number and note optional; no bank details. It covers INV-E2 (unique names ignoring case after trimming), INV-E3 (hide-not-delete once any Expense names the vendor, and an in-page Yes / Cancel delete of an unused vendor) and INV-E4 (a hidden vendor is not pickable for a new or changed vendorId, but Expenses that already name it keep it). An optional vendorId reaches Expense through a new migration (nullable column), with an upgrade test from a 0012 vault. EntityKind::Vendor is added to Documents, and the existing tests that use 'vendor' as the unknown kind switch to another invented kind. Vendor commands are mirrored in contract.ts with the command counts bumped. A Vendors sidebar page shows contact details, its Documents panel, a Show hidden / Unhide control, and that vendor's expenses with a Rust-computed total per calendar year by date paid. The Expenses form gains a vendor picker fed only with non-hidden vendors from Rust. Expect a vertical slice of about Horizon 28's size (core, store and migration, documents kind, commands, page), so keep it to that slice. Settle the document fate on vendor delete and the INV-E2 enforcement point before phasing. Leave the Documents filter-bar drop-downs, Settings-managed categories, the AnnualReport and the remaining Slice 1 MAP rows 28-31 for later unless the user pulls the filter bar in explicitly.
