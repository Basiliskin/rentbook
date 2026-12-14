# Rentbook — project map

**Goal:** finish Spec v0.3 Slice 1, then Slices 2–3. This comes from the last line of `vision.md`; that file's Objective text still describes horizon 1 only.
**Date:** 2026-12-14 · **Order:** work that the most remaining work depends on comes first. Ties go to work that answers an open question, then to whatever the user can see working soonest.

> This map is rebuilt from scratch on every run. It is not a plan. Only **Where the project stands** and **Done** are facts, taken from the progress files and `state.md`. Everything from the first "candidate" row on is a guess about order, not a commitment.

## Where the project stands

All 27 horizons are finished. Nothing is in progress, and no next horizon has been described yet.

Slice 1 is almost complete in the app: leases, rent posting, payments, the ledger view, arrears with write-off, documents, backup and restore all work. Four pieces are still missing: notice-day expiration flags (no rule exists in the core yet), changing the password in the app, correcting the ledger from the app, and the optional CSV import. Several recent changes have not been hand-checked in the running app yet: migrations 0010 and 0011 on a real vault, backup and restore, the Documents filters and preview, and the new Unlock screen.

## The ordered path

| # | What | Delivers | Unblocks | Status / Confidence |
|---|---|---|---|---|
| 1–8 | Lease and money core, encrypted vault, SQLite store, export/import | Domain rules and encrypted saved data | every screen | done (fact) |
| 9–16 | Desktop app: shell, data screens, dashboard, lease end, rent change, renew, discard | The app's base | — | done (fact) |
| 17–20 | Rent posting and payments, ledger view, Arrears, write-off | The money screens | — | done (fact) |
| 21–27 | Documents archive, gallery, linking, backup and restore, filters, bulk actions, rename and note, Unlock restyle | Documents and backup in the app | — | done (fact) |
| 28 | **Cross-page refresh and Overview deep-links** | After a save, payment, write-off or rent post, every affected page shows current figures. An Overview item's Open goes straight to its record or panel. | 3 open questions (what reloads after a save; what Open should do); refresh deferrals from h17–h20; Overview arrears tiles | candidate (likely) |
| 29 | **Settings screen with in-app password change** | Change the vault password while unlocked; an export made before the change still opens | Slice 1 criterion "old export still opens after password change"; a home for configurable auto-lock and thresholds | candidate (likely) |
| 30 | **Notice days and lease expiration flags** | A lease carries a notice period; leases near their notice deadline (or 60 days before end without one) are flagged, display only | Slice 1 notice-flag criterion; the Expirations view later reminders read | candidate (possible) — touches the open edit-lease question |
| 31 | **Ledger corrections in the app** | Reverse a mistaken payment and add a manual adjustment, with originals left untouched | Slice 1 "reversal audit trail" criterion in the app; part-month proration (spec D7); undoing a write-off | candidate (possible) |
| 32 | **Stored-file upkeep** | A damaged stored file is reported or repaired on re-upload; files no Document uses are cleaned up | 2 open questions on stored files; a cleanup deferred in 5 horizons | candidate (speculative) — nothing user-visible waits on it |
| 33 | **Google Drive backup and restore (Slice 2)** | Encrypted backups to Drive, restore on a clean machine, a warning when another install has a newer backup | All Slice 2 criteria; the restore drill; backup reminders later | candidate (speculative) |
| 34 | **Deposit accounts (start of Slice 3)** | Hold a deposit per lease, record deductions and refunds with evidence, carry it over on renewal | Deposit rules INV-B6 to B8; links from documents to deductions; deposits to settle | candidate (speculative) |

Rows 28–34 are numbered only for order. They are not horizon numbers: PLAN gives each its real number when it is planned.

**Why this order:** cross-page refresh and Overview deep-links answer three open questions and are named as the blocker in more deferred items than anything else. Password change and notice flags close the last Slice 1 criteria that have no app surface yet. Ledger corrections only expose rules the core already has. Stored-file upkeep answers two questions, but nothing waits on it. Drive backup and deposits are far off.

**Binding decisions that shape this order:**
- Hand checks in the running app are done by the user, outside the horizons, so they are not a row here. They do gate trust in the Drive work.
- Only the dialog plugin is allowed in the webview. Drive sign-in either has to fit inside Rust or that decision has to be revisited. PLAN should ask, not route around it.
- Restore never reuses the unlocked master key (h25). This replaces the spec's same-installation shortcut and constrains Slice 2's restore criteria.
- Expiration flags stay display-only (ADR 0002).

## Done

27 horizons, 136 phases done (2 more were dropped at the h17 replan). See `state.md` for the line per horizon. Recent ones:
- h21 Document archive (6) · h22 Documents page, Gallery (5) · h23 Link existing documents (6) · h24 Backup screen (6)
- h25 Restore in the app (4) · h26 Filters, bulk link, preview (7) · h27 Bulk delete, rename and note, Unlock restyle (6)

## Open questions blocking the path

| Question | Gates |
|---|---|
| Owed hand checks in the running app: migrations 0010/0011 on a real vault, export, import, restore, go back, delete, the h26 filters and preview, the new Unlock screen | Drive backup (#33) |
| After a successful save in a panel, what reloads: only the owning page, or the Overview too? | Cross-page refresh (#28) |
| Should Overview "Open" only switch pages, or also open or scroll to the record? Which attention kinds need a target id? | Cross-page refresh (#28) |
| Which lease fields would edit-lease change, and how does that fit the no-retroactive-rent and renewal rules? | Notice flags (#30) |
| Saving a file that is already stored skips the write, so an "already stored" refusal can hide a damaged copy | Stored-file upkeep (#32) |
| Once each stored file belongs to exactly one Document, can the "still in use" check before deleting a file go? | Stored-file upkeep (#32) |
| How does a backup made before migration 0011 import into a newer vault, and the reverse? | Drive backup (#33) |
| Did PDFs render from in-memory files at the h21 hand check, or did the Rust fallback ship? | none |

## Beyond current visibility

Left out as low-leverage: CSV import of units, tenants and opening balances (a Slice 1 "should"), edit-lease (which fields is undecided), and deleting properties, units and tenants. After deposits, Slice 3 still needs expenses with vendors and categories, guarantees, document tags and reminder dates, snapshot-aware file cleanup and the annual report. Slice 4's reminders depend on most of that. No horizon has shaped any of it beyond the spec text. This tail is re-derived on every run and gets sharper as horizons land.
