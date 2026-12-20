# Rentbook — project map

**Goal:** finish Spec v0.3 Slice 1, then Slices 2–3. This comes from the last line of `vision.md`. That file's Objective text still describes horizon 1 only (see "Vision gap" below).
**Date:** 2026-12-19 · **Order:** work that the most remaining work depends on comes first. Ties go to work that answers an open question, then to whatever the user can see working soonest. A binding decision of 2026-12-18 put Expenses and Vendors ahead of the remaining Slice 1 pieces; that work is now done.

> This map is rebuilt from scratch on every run. It is not a plan. Only **Where the project stands** and **Done** are facts, taken from the progress files and `state.md`. Everything from the first "candidate" row on is a guess about order, not a commitment.

## Where the project stands

All 30 horizons are finished. Every progress file agrees with `state.md`. Nothing is in progress, and no next horizon has been described yet.

Slice 1 works in the app except four pieces: pages refreshing after a save (with Overview's Open going to the record), changing the password in the app, notice-period flags, and correcting the ledger in the app. From Slice 3, Expenses, Vendors and the Documents filters for them are done. Deposits, guarantees and the Annual Report are not. Slice 2 (Google Drive backup) has not started. Several changes still need a hand check in the running app. The latest are the Vendors page and the Expense and Vendor filters on the Documents page.

## The ordered path

| # | What | Delivers | Unblocks | Status / Confidence |
|---|---|---|---|---|
| 1–8 | Lease and money core, encrypted vault, SQLite store, export/import | Domain rules and encrypted saved data | every screen | done (fact) |
| 9–16 | Desktop app: shell, data screens, dashboard, lease end, rent change, renew, discard | The app's base | — | done (fact) |
| 17–20 | Rent posting and payments, ledger view, Arrears, write-off | The money screens | — | done (fact) |
| 21–27 | Documents archive, gallery, linking, backup and restore, filters, bulk actions, rename and note, Unlock restyle | Documents and backup in the app | — | done (fact) |
| 28–30 | Expenses, Vendors, Documents filters reaching Expense receipts | Expense records with vendors and receipts | Annual Report data | done (fact) |
| 31 | **Cross-page refresh and Overview deep-links** | After a save, payment, rent post or write-off, every page and open panel shows current figures. Overview's Open goes straight to the record or panel. | 3 open questions (what reloads after a save; what Open should do; which items need a target); about 10 deferred items from horizons 13–20 | candidate (likely) |
| 32 | **Settings screen: password change and expense categories** | Change the vault password while unlocked (an old export still opens). Add or rename expense categories. | Slice 1 password-change criterion; a decision that category editing waits for Settings; deferred in horizons 12 and 24–29; a home for the 60-day and auto-lock settings | candidate (likely) |
| 33 | **Notice period and lease expiration flags** | A lease can carry a notice period. Leases near their notice deadline (or 60 days before the end without one) are flagged, display only. | Slice 1 notice-flag criterion; spec D26; the later reminders dashboard | candidate (possible): needs a migration, and the open question on what edit-lease may change |
| 34 | **Ledger corrections in the app** | Reverse a mistaken payment or charge and add a manual adjustment. The originals stay untouched. | Slice 1 "reversal audit trail" criterion in the app; undoing a write-off; part-month proration (spec D7); fixing an opening balance later | candidate (possible): which entries can be reversed, and how it is confirmed, needs a decision |
| 35 | **Deposit accounts, deductions and guarantees (Slice 3)** | Hold a deposit per lease, take deductions with evidence, and refund it or carry it over on renewal. A guarantee claim is recorded once. | Deposit rules INV-B6/B7; guarantee documents and link roles; the Annual Report's income rules | candidate (speculative): large, likely needs its own grilling first |
| 36 | **Annual Report with a General section (Slice 3)** | A calendar-year, cash-basis report per property plus General expenses, totals from Rust | Slice 3 report criteria; deferred in horizons 28–30; expense export for an accountant | candidate (speculative): comes after deposits, because deductions count as income |
| 37 | **Google Drive backup and restore, with stored-file upkeep (Slice 2)** | Encrypted backups to Drive, restore on a clean machine, a warning when another install has a newer backup. Unused stored files are cleaned up. | All Slice 2 criteria; Drive-side Slice 3 criteria; the blob cleanup deferred in six horizons; the damaged-file question | candidate (speculative): first needs a decision on the HTTP client (banned today) and an outward OAuth step only the user can do |

Rows 31–37 are numbered only for order. They are not horizon numbers: PLAN gives each its real number when it is planned.

**Why this order:** the Slice 1 pieces come first, as the 2026-12-18 decision set out. Cross-page refresh leads because it answers three open questions and clears the most deferred items. Password change and category editing share one Settings screen. Notice flags are the one Slice 1 rule with no code yet. Ledger corrections only expose rules the core already has. In Slice 3, deposits come before the Annual Report, because the report counts deductions as income. Drive backup comes last: it is a whole slice, but it starts by reversing the ban on HTTP clients.

**Binding decisions that shape this order:**
- Expense categories can only be added or renamed once there is a Settings screen (2026-12-18).
- Expiration flags stay display only. Leases never end on their own (ADR 0002).
- The ledger is append-only. Corrections are reversals and adjustments (INV-B1).
- A new destructive action needs a decision before it is built. This applies to deleting a category and to reversing an entry.
- Only the dialog plugin is allowed in the webview, and HTTP clients are banned. Drive work has to fit inside that or the decision has to be revisited. PLAN should ask, not route around it.
- Hand checks in the running app are done by the user, outside the horizons.

## Done

- Horizon 1: lease and ledger core, 5 phases
- Horizon 2: leasing plumbing and rent posting, 7 phases
- Horizon 3: payment allocation, 4 phases
- Horizon 4: Arrears query, write-off, lease standing, 5 phases
- Horizon 5: key hierarchy, vault, setup, unlock, recovery, 6 phases
- Horizon 6: SQLite lease repository, 4 phases
- Horizon 7: ledger repository and unit of work, 5 phases
- Horizon 8: export and import, 5 phases
- Horizon 9: desktop shell and session screens, 6 phases
- Horizon 10: properties, tenants, leases screens, 7 phases
- Horizon 11: lease review flow, 6 phases
- Horizon 12: sidebar and Overview, 4 phases
- Horizon 13: lease panel and pages, 5 phases
- Horizon 14: End lease and Change rent, 4 phases
- Horizon 15: renewal drafting, 5 phases
- Horizon 16: discard draft lease, 2 phases
- Horizon 17: rent posting and payments, 7 phases (2 dropped at replan)
- Horizon 18: Ledger panel, 3 phases
- Horizon 19: Arrears screen, 4 phases
- Horizon 20: write-off from Arrears, 2 phases
- Horizon 21: document archive, 6 phases
- Horizon 22: Documents page gallery, 5 phases
- Horizon 23: link existing documents, 6 phases
- Horizon 24: Backup screen with documents, 6 phases
- Horizon 25: restore in the app, 4 phases
- Horizon 26: Documents filters, multi-select, bulk link, preview, 7 phases
- Horizon 27: bulk delete, rename and note, Unlock restyle, 6 phases
- Horizon 28: Expenses records and page, 5 phases
- Horizon 29: Vendors, 7 phases
- Horizon 30: Documents page catches up with Expenses and Vendors, 3 phases

## Open questions blocking the path

- **Row 31:** after a save in a panel, what reloads: only the owning page, or Overview too? (horizon 12)
- **Row 31:** should Overview's Open only switch pages, or also open or scroll to the record? Which attention items need a target? (horizons 12, 15)
- **Row 33:** which lease fields may an edit-lease change? Today there is no way to add a notice period to an existing lease. (horizon 15)
- **Row 37:** should storing a file check a damaged stored copy instead of refusing it as already stored? (horizon 22)
- **Probably stale:** several open questions already have answers in later decisions and could be closed by citing them. These are the horizon 26 rename, note, search and bulk-delete questions (answered in horizon 27), the horizon 28 vendor questions (answered in horizon 29), the horizon 21 blob-copy question (answered by the horizon 24 export format), and the horizon 15 "get Renew back" question (answered by horizon 16).
- **User only:** hand checks in the running app are still owed for several horizons. The latest are horizons 29–30. They gate no row, but they gate trust in Drive work.

## Beyond current visibility

- The optional Slice 1 CSV import of units, tenants and opening balances (deferred since horizon 17) is not ranked.
- The edit-lease question may become its own small theme.
- Slice 4 (the reminders dashboard) depends on notice flags, deposits and backups landing first.

**Vision gap:** `vision.md` describes horizon 1 only. Only its last line is a usable target. A `revise-vision` run should restate it now that part of Slice 3 is done before Slice 1 is finished. This tail is re-derived on every run and gets sharper as horizons land.
