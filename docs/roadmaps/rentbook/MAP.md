# Rentbook — project map

**Goal:** finish Spec v0.3 Slice 1, then Slices 2–3. Slice 1 is lease and money rules, encrypted storage with setup/unlock/recovery, export/import, and a Tauri + React app. This goal comes from the last line of `vision.md`. That file's Objective text still describes horizon 1 only.
**User's goal for this map:** "finish Slice 1: bring rent posting, payments, ledger, arrears and export/import into the app". This matches the vision's long-term goal.
**Date:** 2026-12-10 · **Order:** the work that the most other remaining work depends on comes first. Ties go to work that answers an open question, then to whatever the user can see working soonest.

> This map is rebuilt from scratch on every run. It is not a plan. Only **Where the project stands** and **Done** are facts, taken from the progress files and `state.md`. Everything from the "next" row on is a guess about order, not a commitment.

## Where the project stands

All 16 horizons are finished and nothing is in progress. No next horizon has been described yet.

The money rules are built and saved in the encrypted database: rent posting, payment allocation, credit, reversals, opening balances, write-off and arrears. Encrypted export and import are also built. The desktop app shows none of them yet. Today it only has setup, unlock and lock, properties, tenants, the lease lifecycle and the Overview. The gap to the end of Slice 1 is almost all wiring existing rules into the app. The one real domain gap is the lease notice period: its field and flagging rule exist nowhere yet.

## The ordered path

| # | What | Delivers | Unblocks | Status / Confidence |
|---|---|---|---|---|
| 1–4 | Lease and ledger core, posting, allocation, arrears (`rentbook-core`) | Domain rules with tests | every money screen | done (fact) |
| 5–8 | Encrypted vault, SQLite store, unit of work, export/import | Encrypted saved data | backup screen, money screens | done (fact) |
| 9–16 | Desktop app: shell, data screens, dashboard, lease end/rent change/renew/discard | The app as it is today | — | done (fact) |
| 17 | **Money start of a lease: tracking start, opening balance and rent posting in the app** | When adding a lease, the landlord enters a tracking start and an opening balance; the app posts rent that is due, for example on unlock | payments, ledger view, arrears, CSV opening balances, Overview money figures, lease detail; spec criterion "lease started 2 years ago with ₪0 opening balance posts no past rent" | next · candidate (likely) |
| 18 | **Record payments with allocation preview, plus a per-lease ledger and credit view** | Record a payment, see before saving how it will be allocated, and open a lease's charges, payments, credit and reversals | lease detail (ledger part), Overview balances; spec criteria "overpayment credit auto-applies" and "reversal audit trail"; a concrete target for Overview 'Open' | candidate (likely) |
| 19 | **Arrears screen** | Overdue charges per lease, with how long overdue and credit shown apart; write-off possibly offered there | spec criterion "arrears matches fixture ledger"; arrears on the Overview | candidate (possible) |
| 20 | **Backup screen: encrypted export, import into a fresh profile, change password** | Export an encrypted backup from the app, import one when setting up a fresh profile, change password from settings | spec criteria "export → import reproduces state" and "old export still opens after password change"; the export round-trip test that also seeds properties and tenants | candidate (possible) — does not depend on the money work, so it can move earlier |
| 21 | **Lease attention: notice deadlines, a Holdovers list, Overview 'Open' targets** | Give a lease a notice period and see it flagged before the deadline; list holdover leases; jump from an Overview item to its lease | spec criteria for notice-days flagging and for Holdovers; the open deep-link question | candidate (possible) |
| 22 | **Money figures on the Overview** | Balances, arrears, payments received, rent posted, collected vs due — all computed in Rust | the open question on whether the Overview refreshes after a save | candidate (speculative) |
| 23 | **CSV import of units, tenants and opening balances** | Bring in an existing portfolio from CSV | spec SHOULD | candidate (speculative) |

Rows 17–23 are numbered only for order. They are not horizon numbers: PLAN gives each its real number when it is planned.

**Why this order:** rent posting creates the charges that payments, the ledger, arrears and the Overview figures all read. Posting from the right month for a lease that is already running needs the tracking start and opening balance taken when the lease is entered. So that work comes first.

One caveat: in horizon 10 you said posting "belongs to the payments round". When #17 is planned, PLAN should ask whether #17 and #18 are one horizon or two. Backup and export does not depend on the money work and could run at any point.

All seven candidates fit the binding decisions:
- manual allocation override stays out (h3)
- import goes only into a fresh profile (h8)
- the UI never computes balances (h1)
- DepositTransfer stays a ledger entry only (h4)

Two small cleanups go into whichever horizon touches that code and get no slot of their own:
- pin the `time` version
- move LeaseTermsQuery and LastPostedRentPeriodQuery to module-local errors

## Done

- H1 lease and ledger core (5) · H2 lease plumbing and rent posting (7) · H3 payment allocation (4) · H4 arrears and write-off (5)
- H5 encrypted storage (6) · H6 SQLite lease and ledger store (4) · H7 SQLite ledger and unit of work (5) · H8 vault export/import (5)
- H9 desktop shell (6) · H10 data screens (7) · H11 structured records (6) · H12 sidebar dashboard (4)
- H13 panel and page restyles (5) · H14 lease end and rent change (4) · H15 renewal drafting (5) · H16 discard a draft lease (2)

## Open questions blocking the path

- **Overview 'Open': should it only switch pages, or also open the matching lease or panel?** Which attention items need a target? (h12/h15) → gates #21 and partly #18.
- **Does the Overview summary refresh after a save in a panel?** (h12) → gates #22.
- **Signed renewal refused at Sign by the overlap rule, or left Signed past its start — is that confusing in practice?** (h15) → not placed; needs your answer before any horizon takes it.
- **What would an edit-lease form change, given that a rent schedule can't change backwards?** (h15) → not placed; same reason.
- **Manual `tauri:dev` runs you still owe (h11–h16).** By the h16 decision, these do not block planning.
- **Old questions never closed in `blockers.md`.**
  - The h5/h6 storage-design questions were answered by the h6/h7 decisions.
  - The h15 "how do I get Renew back" question was answered by h16.
  - None of them is marked `— resolved`.

## Beyond current visibility

Slices 2–3 are not ordered here, because memory says too little about them: Drive backup and restore, expenses, documents, deposit accounts with deductions, and the annual report. This list is rebuilt on every run and gets sharper as horizons land.
