# Review — Horizon 17: Rent posting and payments (Rentbook)

Reviewed 2026-12-10. Roadmap: `horizon-17-rent-posting-and-payments-roadmap.json` has 7 phases and `domainShape: business`. No execution ledger exists, so no phase has run yet. Project memory (`decisions.md`, `discoveries.md`) was given to the reality check.

## Verdict

**needs-revision.** The plan is grounded in the real repo, and nothing it assumes is missing. But two phases are too big to run safely as one step each, and that should be fixed before executing.

## Short answer

The plan is realistic. The reality check found no fictional assumptions, meaning nothing the plan relies on is missing from the repo. Every API, file, line reference, migration number, test assert and registration list it names exists as described. Four small details drift, and an executor can absorb each of them. The plan also follows good practice on 10 of 11 rubric dimensions. The one real problem is size. `record-payment-slice` builds the core use case, two Tauri commands with error kinds, and a UI panel in one phase (16 files, 6 inputs). `lease-ledger-slice` is also over the limits (12 files, 5 inputs). Splitting them would take the horizon past the 7-phase ceiling. So the realistic fix is to split the payment slice and move the ledger view to horizon 18, or to trim both slices.

## Reality check

Repo-checked by one read-only pass. Only load-bearing assumptions are listed.

| Assumption | What the roadmap expects | What the repo has | Verdict | Phases |
|---|---|---|---|---|
| LeaseLedger money API | Methods for opening balance, tracking start, payments and balances; `record_payment` is pure, so a clone can preview | All exist in `lease_ledger.rs` (:37–:180); LeaseLedger derives Clone; a zero opening balance is accepted | grounded | 0, 5, 6 |
| `post_opening_balance` arguments | Called as `(tracking_start, opening_balance)` | Signature is `(date, amount, note: Option<String>)`, so callers pass `None` | drifted (minor) | billing-lease-tracking-core |
| Allocations always point at a charge that has a rent period | `PaymentSplit.allocations` carries `{charge_id, period, amount}` | A positive OpeningBalance is a charge with `period() == None`; allocations can also be `Released`. `period` must be `Option`, and Released records must be filtered out | drifted (minor) | record-payment-slice, lease-ledger-slice |
| `post_due_rent` signature, its callers, the tracking-start skip rule | `(terms, ledgers, clock)`; callers are its unit tests, `arrears.rs` and `rent_poster_properties.rs` | Confirmed (`rent_poster.rs:11`). Each integration test will need its own fake tracking repo, which the plan doesn't say but nothing blocks | grounded | billing-lease-tracking-core |
| UnitOfWork has no `rent_posting()` yet | Phase 1 adds it to both units of work | Trait has `parts/properties/tenants/lease_drafting` only; growth by accessor matches decision h10 | grounded | 1–6 |
| UoW contract suite | New cases run for both in-memory and SQLite | Macro confirmed. If a case needs a `committed_tracking()` harness method, `rentbook-store/tests/unit_of_work_contract.rs` must change too, and it is **not** in phase 1's file list | grounded (watch) | store-lease-tracking-migration |
| Migrations 0002–0006 exist; the next one is 0007; schema asserts sit at `ledger_repository.rs:184` and `lease_repository.rs:482` | Add 0007 and update both asserts | Exactly as described | grounded | 1 |
| Old-vault test pattern | `address_migration.rs` + `confirm_setup_with(&migrations()[..5])` | Exists; the vault `*_with` APIs exist | grounded | 1 |
| Stored state text casing | `CHECK(state IN ('held','pending'))` "follows convention" | Other tables store UPPER_SNAKE (`'RENT_CHARGE'`, `'ACTIVE'`) | drifted (minor) | store-lease-tracking-migration |
| h10 activation_warning pattern | Second `store.run` after activation; posting warning joined into the existing text | `session.rs:268–328` matches; `Opened` has the single field | grounded | post-due-rent-on-unlock |
| Existing tests that break once unlock posts rent | `lease_lifecycle_commands.rs:196`, `leasing_refusals.rs` active_lease/post_rent_for | Clashes confirmed as real and correctly listed | grounded | post-due-rent-on-unlock |
| Command registration in four lists (count 25) | build.rs, generate_handler!, capabilities, `commands.rs:671` | All four at 25; `commands/billing.rs` is new | grounded | 2, 3, 5, 6 |
| contract.ts mirror guard | Globs `commands/*.rs` and reads ErrorKind order | Confirmed. Watch for this: `commands/billing.rs` defines `post_due_rent` and `set_tracking_start` with the same names as the core functions, so it must import the core ones under an alias, as `leases.rs` already does with `self as use_cases` (otherwise Rust error E0255) | grounded | 2, 3, 5, 6 |
| ErrorKind / billing_refusal | Append kinds; add a billing_refusal mapper | Ends at `RenewalStartsInPast`; Billing currently maps to the Domain catch-all | grounded | 3, 5 |
| `draft_lease` / LeaseRowDto literals | DraftLeaseTerms wrapper; fix literals at the cited lines | Lines match; the Rust literals in `tests/commands.rs` are covered by the file list | grounded | tracking-start-commands |
| UI: DraftForm extraction, Panel union, money.ts, per-screen CSS | As described | `LeasesScreen.tsx` is 606 lines with DraftForm at :491–606; money.ts negatives work as planned; the CSP blocks inline styles | grounded | 4, 5, 6 |
| Repo guards | g1–g14 | No hooks/CI/CLAUDE.md in the repo; guards are test-based. g9 lists only `time` as unpinned, but `thiserror = "2"` is also unpinned (harmless) | drifted (minor) | billing-lease-tracking-core |
| New file paths | Parents exist, no conflicts | All confirmed | grounded | all |

## Best-practice findings

| Check / dimension | Severity | Field | What's wrong | Smallest fix |
|---|---|---|---|---|
| `phase-blast-radius` (critic, score 4/10, min 7) | **blocker** | `phases[5].goal` | Quoted: "Add core preview_payment and record_lease_payment … expose them as the preview_payment and record_payment Tauri commands with their ErrorKinds, and add the page-owned Record payment panel on the Leases page." This builds the core, the commands and the UI together, the rubric's textbook bundling case. It has 16 files and 6 inputs, over the small-slice limits of 10 files and 4 inputs. It also doesn't match this same horizon, which splits tracking start into a commands phase and a UI phase. | Split it into payment commands (core + Tauri + contract + `payment_commands.rs`) and a payment panel (UI). |
| Oversize phase (mechanical) | major | `phases[6].inputs`, `phases[6].filesAffected` | `lease-ledger-slice` has 5 inputs and 12 files, the same bundling pattern on a smaller scale. | Split it the same way, or move the whole ledger view to horizon 18 (see next step). |
| Phase count (mechanical) | note | `phases` | 7 phases is at the hard ceiling. You confirmed this choice, so it is not a defect. But splitting phase 5 means something has to leave the horizon. | Move the ledger view to horizon 18 so the horizon stays at 7 phases. |
| `success-coverage` (critic, passed at 8; minor) | minor | `analysis.successDefinition` | Item (7) still says "an optional note" and that a payment "in another currency" is refused with an ErrorKind. `successCriteria[0]` and your confirmed decisions say "Paid by (payer)", and that the currency refusal is core-only. | Reword item (7) to match `successCriteria[0]`. |
| `ddd-boundaries` (critic, passed at 8; minor) | minor | `phases[3].filesAffected` | A Billing-labelled phase edits Leasing's `commands/leases.rs`. This is acceptable interface-layer composition, but the plan doesn't say so. | Add one rationale line saying no Leasing domain or application code changes. |
| Plan summary length | minor | `.md` twin | The `.md` twin is 677 lines (127 KB), not a 30-second summary plus a short plan. | Not a blocker. Trim it on the next REPLAN. |

Mechanical checks that passed: every dependency exists, there are no cycles, and the order is consistent. Layer arrows point inward. Phase names are plain. No phase is just bookkeeping. CSS is split per screen, with `leases.css` at 154 lines and `ledger.css` new. `outOfScope` and `deferred` are non-empty and give reasons. The Billing context is in the ubiquitous language.

## What's fine

- The plan is unusually well grounded. Every line reference, count (25 commands), migration index and test-breakage prediction was confirmed on disk, including subtle ones like unlock posting breaking `leasing_refusals.rs`.
- The design choices are sound and lean. One Billing-owned `LeaseTracking` record (Held | Pending) does the job of two mechanisms. The preview runs the real `record_payment` on a clone, so the preview equals what is saved. The posting warning reuses the existing `activation_warning` field. The `deferred` list gives reasons and is honest.

## Recommended next step

`/dima-plan-roadmap-ddd-v5-11 replan docs/roadmaps/rentbook/horizons/horizon-17-rent-posting-and-payments-roadmap.json`

- **revise-phases** for the `phase-blast-radius` blocker and the oversize ledger phase. Split `record-payment-slice` into payment commands and a payment panel, and move `lease-ledger-slice` to horizon 18, or split it if you'd rather raise the scope. Fix the successDefinition (7) wording in the same pass.
- **amend** (or leave to the executor) for the minor drifts:
  - `post_opening_balance` takes a third `None` argument.
  - The allocation `period` becomes `Option`, with `Released` records filtered out.
  - Use UPPER_SNAKE `'HELD'`/`'PENDING'`.
  - Add `rentbook-store/tests/unit_of_work_contract.rs` to phase 1's files if the harness grows.
  - Alias the core imports in `commands/billing.rs`.
