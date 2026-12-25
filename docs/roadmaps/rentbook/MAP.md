# Rentbook — project map

**Goal:** the full Spec v0.3 Slice 1 (lease and money rules, encrypted storage, export/import, the desktop app), then Slices 2–3 (from `vision.md`, last line).
**Date:** 2026-12-25 · **Ordering:** whatever unblocks the most remaining work comes first; ties go to whatever closes an open question.

> This is a regenerated view, not a plan. Only "Where the project stands" and "Done" are fact, read from the ledgers and `state.md`. Everything under "Candidates" is a best guess from postponed items and open questions. A PLAN run decides the real next horizon.

## Where the project stands

All 32 horizons are finished and none is in progress. Rentbook already does the Slice 1 core: leases, rent posting, payments, arrears, write-off, encrypted vault, backup and restore, and the desktop app. It also does a large part of Slice 3: Documents, Expenses, Vendors, deposit Holds, and Expense categories in Settings. Three Slice 1 app pieces are still missing. After those, deposit settlement and the Annual Report complete Slice 3, and Google Drive backup (Slice 2) is the biggest piece still to build.

**`vision.md` is out of date.** Its objective describes horizon 1 only (a Rust core library with no app). A `revise-vision` run should restate the goal.

## The ordered path

| # | What | Delivers | Unblocks | Status / Confidence |
|---|---|---|---|---|
| 1–32 | Horizons 1–32 | Core rules, vault, app, Documents, Expenses, Vendors, deposits, Settings | — | done (fact) |
| 33 | Cross-page refresh and Overview deep-links | After any change, every page and open panel shows current figures from Rust. Overview's Open goes straight to the record. | 2 open questions from h12 and h15; the h20/h31/h32 "refresh other pages" item; later reminder deep-links | next candidate · likely |
| 34 | Notice period and lease expiration flags | An optional notice period on a lease. Flags (worked out in Rust, display only) for leases near their notice deadline or within 60 days of their end. Fixes the known UI date-maths breaks. | The one Slice 1 criterion with no code; the open edit-lease question (h15); Slice 4 expiring-lease reminders | candidate · likely |
| 35 | Ledger corrections in the app | Reverse a mistaken payment or charge, and add a manual Adjustment. The originals stay listed. | Slice 1 reversal criterion in the app; undo a write-off (h20); deposits recorded as rent by mistake (h31) | candidate · possible |
| 36 | Deposit settlement: deductions, refunds, carry-over on renewal, guarantees | Finish Slice 3 deposits on top of Holds | Slice 3 deposit and guarantee criteria; Annual Report income rules; Slice 4 "deposits to settle" | candidate · possible (likely more than one horizon) |
| 37 | Annual Report with a General section | A cash-basis yearly report per property, plus a General section, with every total from Rust | Slice 3 report criteria; the accountant export (h28) | candidate · speculative |
| 38 | Google Drive backup and restore, plus stored-file cleanup (Slice 2) | Encrypted snapshots on Drive, restore on a clean machine, removal of unused stored files | All of Slice 2; the Slice 3 Drive criteria; the damaged-stored-file question (h22) | candidate · speculative |

Candidate numbers continue the sequence for reading only; they are not horizon numbers.

**What each candidate needs first**
- **33:** your decision on how much reloads after a save. The h20 decision says only Arrears reloads after a write-off. Also: what Overview's Open should do.
- **34:** an answer to the edit-lease question. It also needs a migration with an upgrade test.
- **35:** a decision on how to confirm a correction, since it is a new destructive action.
- **36:** your choice of what to split off first (deductions or carry-over). Carry-over also touches renewal activation.
- **37:** a decision on the export format, since unencrypted exports have privacy rules. It works best after 36.
- **38:** your decision on how Drive's HTTP and OAuth fit the one-plugin rule and the HTTP-client bans. Your owed hand checks also matter here.

## Done

- **h1–h4:** core: lease lifecycle, ledger, rent posting, payment allocation, arrears and write-off (21 phases)
- **h5–h8:** encrypted vault, SQLite store, unit of work, export/import (20 phases)
- **h9–h13:** desktop shell, data screens, structured records, sidebar and Overview, restyles (28 phases)
- **h14–h20:** end lease, rent change, renewal, discard, payments, ledger view, Arrears, write-off (27 phases)
- **h21–h27:** document archive, Documents page, linking, backup, restore, filters, bulk actions (40 phases)
- **h28–h32:** Expenses, Vendors, Documents roll-up, deposit Holds, Settings with password and categories (26 phases)

## Open questions blocking the path

Still live:
- What reloads after a save: the owning page only, or Overview too? (h12) → **33**
- Should Overview's Open only switch pages, or open the record, and which items need a target? (h12, h15) → **33**
- Which lease fields may an edit change, given the no-retroactive-rent-change rule? (h15) → **34**
- When a stored file is damaged, should storing it again report the damage instead of "already stored"? (h22) → **38**
- Hand checks owed in the running app for h23–h25 and later (h26 question) → gate trust before **38**

Probably stale: about 40 of the 46 open lines in `blockers.md` look answered by later horizons. Examples: the h5/h6 store-shape questions answered by h6–h7, the h26 rename and note questions answered by h27, and the h28 vendor questions answered by h29–h30. A PLAN or COMPRESS run can mark them resolved. MAP changes no memory file.

## Beyond current visibility

- Optional Slice 1 CSV import (deferred since h1, not ranked)
- Slice 4 reminders dashboard: needs 34, 36 and 38 first
- Small fixes to fold into any horizon: the flaky DocumentsScreen thumbnail test; the Storage failure in documents_commands when gates overlap; a category id above i64::MAX refused as Storage instead of Validation

This list is re-derived on every MAP run and gets sharper as horizons land.
