# Horizon 16 — Discard a draft lease (Rentbook)

## 🎯 What are we trying to achieve?

A landlord can delete (discard) a lease that is still a draft — including a renewal drafted by mistake — straight from its row on the Leases page, after typing a short confirmation phrase. Discarding a draft renewal brings back the Renew button on the lease it was renewing. Signed, active and ended leases can never be discarded.

## 🧠 Why does this change need to happen?

Since horizon 15 a landlord can draft a renewal, but a mistaken one cannot be removed: the lease it renews shows 'Renewal pending' and Renew is gone for good. The rule (only a draft may be discarded) and the database delete already exist and are tested in the Rust core and store; the desktop app simply has no command or button for them.

## At a glance

- **Phases:** 2
- **Complexity:** Low — both phases follow existing Cancel/End patterns; no core or database change
- **Main risk:** lease ids can be reused after a discard, so the page must not keep an open confirmation tied to the old id
- **Testing focus:** exact refusal texts, Draft-only visibility, exact typed phrase, Renew coming back after a renewal draft is discarded

## Order of work
```
Phase 1 — Add discard command for Draft leases
        ↓  (the button needs the command and its contract entry)
Phase 2 — Add Discard action to Draft lease rows
```
```mermaid
graph TD
  A["Add discard command for Draft leases (p1-add-discard-lease-command)"] --> B["Add Discard action to Draft lease rows (p2-add-discard-action-to-draft-rows)"]
```

### Phase 1 — Add discard command for Draft leases

Technical ID: `p1-add-discard-lease-command` · Leasing · interface · medium

**Goal** — A landlord-facing Tauri command discard_lease (argument leaseId) permanently removes a Draft lease, a Draft renewal included, with its tenant and rent-schedule rows. It refuses any lease that is not a Draft with the message 'only a draft lease can be discarded' and an unknown id with the existing 'that lease is not on record'. Discarding a Draft renewal frees its Predecessor, so hasPendingRenewal goes back to false and draft_renewal works again.

**Why** — The core discard_lease use case and the SQLite remove of a lease with its child rows are already built and tested, but nothing in the desktop app can call them. Since horizon 15, a landlord who drafts a renewal by mistake has no way to get Renew back. This phase adds the command, its refusal message and its tests; the four registration lists and the TypeScript contract change together because the repo's tests fail if any one is out of step.

**Changes**
- In src-tauri/src/commands/leases.rs, add `#[tauri::command] pub async fn discard_lease(session: State<'_, Arc<Session>>, lease_id: u64) -> Result<(), CommandError>` copying cancel_lease (lines 97-117): spawn_blocking calls a new `discard_lease_in(&session, lease_id)`.
- Add `discard_lease_in`, copying cancel_lease_in (lines 191-208): `session.with_store(|store, _today| on_leases(store, |tx| ... use_cases::discard_lease(tx.parts().0, LeaseId::from_raw(lease_id)) ...))`; ignores today, no event handlers. Do not change the core use case or the store.
- In src-tauri/src/error.rs transition_refusal (~lines 236-245), add the arm `"discard" => "only a draft lease can be discarded"`. No new ErrorKind; ERROR_KINDS unchanged.
- Register discard_lease in build.rs COMMANDS, lib.rs generate_handler!, capabilities/default.json `allow-discard-lease`, and ui/src/ipc/contract.ts (`discard_lease: { args: { leaseId: number }; result: void }` and COMMAND_ARG_KEYS `discard_lease: ["leaseId"]`). Change the count in src-tauri/tests/commands.rs (~line 671) from 24 to 25.
- In src-tauri/tests/lease_lifecycle_commands.rs add: (a) discarding a Draft with tenants and a rent schedule removes it from list_leases_in (assert `.iter().all(|r| r.id != id)`, not listed()); (b) draft a renewal from an Active Predecessor, discard it, then the Predecessor's hasPendingRenewal is false and draft_renewal succeeds again (model on a_predecessor_has_a_pending_renewal_only_while_its_renewal_is_draft_or_signed, :291-315).
- In src-tauri/tests/leasing_refusals.rs add: (a) discarding a Signed lease returns InvalidTransition with exactly 'only a draft lease can be discarded' and reload() shows it unchanged; (b) discarding an unknown id returns Domain 'that lease is not on record'.
- Bookkeeping inside this phase: decisions.md line lifting the h15 'Draft discard stays deferred' decision (user-confirmed) and noting no new invariant (INV-L19 stays unused; can_discard_only_a_draft covers it). In blockers.md mark resolved: the h6 staged-remove blocker and the h15 SQLite-remove blocker (citing crates/rentbook-store/tests/unit_of_work_contract.rs:79 and lease_repository.rs remove_deletes_the_lease_with_its_child_rows_and_only_that_lease), and the h15 'discard arm' blocker.

**Files / areas**
- `src-tauri/src/commands/leases.rs`
- `src-tauri/src/error.rs`
- `src-tauri/build.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `ui/src/ipc/contract.ts`
- `src-tauri/tests/lease_lifecycle_commands.rs`
- `src-tauri/tests/leasing_refusals.rs`
- `docs/roadmaps/rentbook/decisions.md`
- `docs/roadmaps/rentbook/blockers.md`

**How to verify**
- **Command is a thin adapter over the core discard_lease use case** — src-tauri/src/commands/leases.rs has `pub async fn discard_lease(session: State<'_, Arc<Session>>, lease_id: u64) -> Result<(), CommandError>` that calls `discard_lease_in` through spawn_blocking, the same shape as cancel_lease
- **Non-Draft and unknown-id discards return the right, id-free refusals and change nothing** — src-tauri/src/error.rs transition_refusal has an arm `"discard" => "only a draft lease can be discarded"`; the message contains no lease id; ERROR_KINDS in ui/src/ipc/contract.ts is unchanged
- **Discarding a Draft over a real vault removes it, and only it** — src-tauri/tests/lease_lifecycle_commands.rs has a test that drafts a lease with at least one tenant, calls discard_lease_in, and asserts `list_leases_in(&session).unwrap().iter().all(|r| r.id != id)` (the `listed()` helper unwraps a find and would panic on a removed id)
- **Discarding a Draft renewal makes its Predecessor renewable again** — A test in src-tauri/tests/lease_lifecycle_commands.rs, modelled on a_predecessor_has_a_pending_renewal_only_while_its_renewal_is_draft_or_signed, drafts a renewal from an Active Predecessor and asserts `listed(&session, prior).has_pending_renewal` is true

**Done when** — `cargo test --workspace` passes with the new discard_lease tests in src-tauri/tests/lease_lifecycle_commands.rs and src-tauri/tests/leasing_refusals.rs and the command count at 25; `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` and `cd ui && npm test` (contract.test.ts) also pass. — and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g1: discard_lease and its leaseId arg key are added to ui/src/ipc/contract.ts in this same phase; ERROR_KINDS unchanged.
- g2: build.rs COMMANDS, lib.rs generate_handler!, capabilities allow-discard-lease together; commands.rs 24 -> 25 in the same change.
- g3: contract.ts only declares the command shape; no UI logic computes anything.
- g4: no UI markup or styles change in this phase.
- g5: cd ui && npm test (contract.test.ts) passes; typecheck unaffected by a type-only addition.
- g6: no UI input handling changes in this phase.
- g7: cargo test, clippy -D warnings and fmt --check run before done.
- g10: id-free 'discard' arm in transition_refusal; no new ErrorKind.
- g11: no SQL outside rentbook-store, no core dependency change.
- g12: no new invariant, so no INV-L19 test; recorded in decisions.md; invented fixture data only.
- g13: commit titled 'Horizon 16 — ... (Rentbook)'; no push.
- g14: the prototype branch is not read or merged.

**Rollback** — Revert the change: removes the command from all four lists and contract.ts together and restores the count to 24. No schema or data migration.

<details><summary>Reference — full rubric</summary>

| id | rule | pass criteria | failure examples | minScore |
|---|---|---|---|---|
| discard-command-delegates-to-core | The discard_lease Tauri command (interface layer) only translates the u64 leaseId and runs the existing core use_cases::discard_lease inside one on_leases unit of work; the Draft-only rule, the remove and the child-row delete stay in rentbook-core and rentbook-store. 10 = adapter mirrors cancel_lease/cancel_lease_in line for line with a doc comment and no extra logic; 8 = correct delegation with minor style drift; below 7 = any lease rule or storage detail lives in src-tauri. | src-tauri/src/commands/leases.rs has `pub async fn discard_lease(session: State<'_, Arc<Session>>, lease_id: u64) -> Result<(), CommandError>` that calls `discard_lease_in` through spawn_blocking, the same shape as cancel_lease<br>`discard_lease_in` calls `use_cases::discard_lease(tx.parts().0, LeaseId::from_raw(lease_id))` inside `session.with_store` + `on_leases`; it contains no status check of its own (no `can_discard`, no `LeaseStatus::Draft` match) and no SQL string<br>`git diff` shows no change under crates/rentbook-core/ or crates/rentbook-store/src/<br>The Rust parameter is named `lease_id` so `cd ui && npm test` (contract.test.ts) accepts the `discard_lease: ["leaseId"]` entry, and `cargo test --workspace` passes with the command-count assertion in src-tauri/tests/commands.rs at 25 | discard_lease_in loads the lease and checks `status() == Draft` itself before calling the store, duplicating the core rule so a future core change silently diverges<br>The command calls `store.leases().remove(id)` directly, skipping the use case and its InvalidTransition refusal<br>The parameter is named `id`, so the contract key is `id` and contract.test.ts fails against `leaseId` | 8 |
| discard-refusal-message | Discarding a lease that is not Draft returns ErrorKind::InvalidTransition with exactly 'only a draft lease can be discarded' (a new "discard" arm in transition_refusal, not the generic fallback), leaves the lease as it was, and an unknown id returns the existing Domain refusal 'that lease is not on record'. 10 = both refusals tested with exact strings, the refused lease reloaded and compared, and at least two non-Draft statuses covered; 8 = both refusals tested with exact strings and reload; below 7 = the generic fallback message reaches the user. | src-tauri/src/error.rs transition_refusal has an arm `"discard" => "only a draft lease can be discarded"`; the message contains no lease id; ERROR_KINDS in ui/src/ipc/contract.ts is unchanged<br>A test in src-tauri/tests/leasing_refusals.rs discards a Signed lease and asserts the error equals InvalidTransition with exactly 'only a draft lease can be discarded' (not a substring match), then reloads the lease and asserts it is still Signed with the same terms<br>A test in src-tauri/tests/leasing_refusals.rs discards an id that was never drafted and asserts a Domain error with exactly 'that lease is not on record'<br>Before this phase a non-Draft discard falls to the fallback 'the lease is not in a state that allows this'; after it, no test expects that fallback for discard | The arm is added but the test only asserts `kind == InvalidTransition`, so a typo in the message ships unnoticed<br>The refusal test discards an Active lease only and never reloads it, so a partial delete of its tenant rows would go undetected<br>The message is written as 'lease 7 is not a draft', breaking the id-free refusal rule | 8 |
| draft-removed-with-children-over-sqlite | A command-level test over a real SQLite vault shows that discarding a Draft that has tenants and a rent schedule removes it from list_leases while other leases stay. 10 = test also proves no leasing_lease_tenant / leasing_rent_schedule rows remain for the id (via store or a reload that returns not-found) and a sibling lease is untouched; 8 = removal from list plus sibling lease untouched; below 7 = only the happy path with a single lease in the vault. | src-tauri/tests/lease_lifecycle_commands.rs has a test that drafts a lease with at least one tenant, calls discard_lease_in, and asserts `list_leases_in(&session).unwrap().iter().all(\|r\| r.id != id)` (the `listed()` helper unwraps a find and would panic on a removed id)<br>The same test drafts a second lease first and asserts it is still listed with its tenants after the discard<br>Discarding the same id a second time returns the 'that lease is not on record' refusal, proving the row is really gone rather than hidden<br>`cargo test --workspace` passes with this test | The test calls `listed(&session, id)` after the discard and panics, then is 'fixed' by asserting nothing<br>The vault holds only the discarded lease, so a remove that wipes every lease would still pass<br>The test uses a fake in-memory repository instead of an unlocked SQLite session, so the h15 SQLite-remove gap stays unproven | 7 |
| renewal-discard-frees-predecessor | After a Draft renewal is discarded, Rust recomputes the Predecessor's hasPendingRenewal as false and draft_renewal on the same Predecessor succeeds again. 10 = test asserts true before, false after, a second draft_renewal_in succeeds, and the Predecessor is still Active; 8 = false-after and re-draft both asserted; below 7 = only one of the two asserted. | A test in src-tauri/tests/lease_lifecycle_commands.rs, modelled on a_predecessor_has_a_pending_renewal_only_while_its_renewal_is_draft_or_signed, drafts a renewal from an Active Predecessor and asserts `listed(&session, prior).has_pending_renewal` is true<br>It then calls discard_lease_in on the renewal and asserts `listed(&session, prior).has_pending_renewal` is false and the Predecessor's display_status is still Active<br>It then calls draft_renewal_in on the same Predecessor and asserts Ok (not RenewalAlreadyPending) | The test checks hasPendingRenewal is false but never re-drafts, so a stale INV-L17 check in the store would go unnoticed<br>The test cancels the renewal instead of discarding it (cancel only works on Signed), testing an existing path<br>The test asserts on `listed(&session, renewal)` after the discard and panics | 8 |

Healer hint: If the refusal tests fail with 'the lease is not in a state that allows this', the "discard" arm was not added to transition_refusal in src-tauri/src/error.rs — add it there, never a new ErrorKind.

</details>

### Phase 2 — Add Discard action to Draft lease rows

Technical ID: `p2-add-discard-action-to-draft-rows` · Leasing · interface · medium

**Goal** — Every Draft row on the Leases screen, renewal or not, shows a Discard button; no other status shows it. Discard opens an inline typed confirmation in the row: the landlord types 'discard lease N' to enable Confirm, which calls discard_lease, reloads the list and closes the confirmation. A refusal appears as the page-level alert above the table, like Cancel's. When a Draft renewal is discarded, its Predecessor's 'Renewal pending' turns back into Renew.

**Why** — The command is useless to a landlord until it can be reached from the lease row. The user chose a confirmation copying the existing Cancel one because discard is a permanent delete with no undo. Lease ids can be reused after a discard, so row state keyed on the discarded id must be cleared after success.

**Changes**
- In ui/src/screens/LeasesScreen.tsx, turn the private CancelConfirmation (~lines 391-429) into one typed-phrase confirmation component whose props carry the phrase ('cancel lease N' / 'discard lease N'), form name ('Cancel lease N' / 'Discard lease N'), submit label ('Confirm cancellation' / 'Confirm discard') and back label ('Keep lease' / 'Keep draft'). Cancel's current text and behaviour must not change. Reuse classes lease-cancel, leases-form-actions, btn-small; no new CSS, no style=.
- In the Draft branch of LeaseRow (~lines 320-330), add a Discard button with aria-label 'Discard lease N', decided only on displayStatus === 'Draft'. Add a discardingId state next to cancellingId and pass it plus open/close handlers as new LeaseRow props. While the discard confirmation is open, it replaces the row's Sign/Change rent/Discard buttons so only one confirmation shows.
- On Confirm, call discard_lease with { leaseId }, reload list_leases, then clear discardingId; also clear cancellingId if it equals the discarded id (ids can be reused). Do not let the shared refusalText reach discard: extend the page's change(command, explain = refusalText) helper with an optional explain(failure) argument (existing callers keep refusalText) and pass discardRefusal for discard. On failure, keep the confirmation open and show discardRefusal's text in the page-level <p className="leases-error" role="alert">; a Locked error still propagates to App.tsx's Locked-to-Unlock redirect.
- Add discardRefusal: InvalidTransition -> 'Only a draft lease can be discarded.', fallback errorMessage. The shared REFUSALS entry for Cancel stays unedited; the test 'a refused cancel shows the transition message' (LeasesScreen.test.tsx:246) must still pass.
- In ui/src/screens/LeasesScreen.test.tsx, using renderLeases, fakeCall, callsOf, leaseRow and lease(), add: (a) Discard shows on Draft rows, including a renewal Draft, and on no Signed, Active, Ended or Cancelled row; (b) Confirm stays disabled until exactly 'discard lease N' is typed, then calls discard_lease with { leaseId: N } and reloads; (c) 'Keep draft' closes the confirmation without calling discard_lease; (d) a refused discard shows 'Only a draft lease can be discarded.' in the page-level alert; (e) the Predecessor row shows 'Renewal pending' before the discard and Renew after it (two list_leases answers).
- Bookkeeping inside this phase: in blockers.md mark the h15 blocker 'how does a landlord who made a mistake get Renew back' resolved, citing the Discard action and test (e).

**Files / areas**
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/LeasesScreen.test.tsx`
- `docs/roadmaps/rentbook/blockers.md`

**How to verify**
- **Discard appears on every Draft row and no other** — In ui/src/screens/LeasesScreen.tsx the Discard button with aria-label `Discard lease N` sits inside the existing `lease.displayStatus === "Draft"` branch of LeaseRow, not under RENT_CHANGEABLE
- **One typed-phrase confirmation serves Cancel and Discard, with Cancel unchanged** — LeasesScreen.tsx has one confirmation component (no second near-copy of CancelConfirmation) taking phrase, form name, submit label and back label as props; Cancel still renders form name `Cancel lease N`, phrase `cancel lease N`, `Confirm cancellation` and `Keep lease`
- **Discard refusals are specific and row state does not survive a discard** — A test rejects discard_lease with `{ kind: "InvalidTransition", message: "raw" }` and asserts the `role="alert"` element (className `leases-error`) reads 'Only a draft lease can be discarded.' and the `Discard lease N` form is still open
- **'Renewal pending' turns back into Renew from Rust's reloaded list, not UI computation** — A test gives renderLeases two list_leases answers: first an Active Predecessor with hasPendingRenewal true plus its Draft renewal, then the Predecessor with hasPendingRenewal false and no renewal; before Confirm the Predecessor row shows the text 'Renewal pending', after it shows the button `Renew lease N` and the renewal row is gone

**Done when** — `cd ui && npm run typecheck && npm test && npm run build` passes, with the new Discard tests in ui/src/screens/LeasesScreen.test.tsx (Draft-only visibility, exact typed phrase, Keep draft, refused discard alert, 'Renewal pending' back to Renew) green and the existing Cancel tests unchanged. — and every check under *How to verify* passes its bar.

**Depends on** — Add discard command for Draft leases

**Guards**
- g1: calls discard_lease only through the typed contract added in p1; contract.ts unchanged here.
- g3: Discard is decided only from Rust's displayStatus; hasPendingRenewal read from the reloaded list; no lease state computed in TS.
- g4: no inline style= or <style>; reuses existing classes in ui/src/styles/screens/leases.css.
- g5: typecheck, Vitest with invoke mocked, and build pass; manual tauri:dev run done by the user outside this horizon.
- g6: typed input and buttons are normal inputs covered by app-wide activity recording; a Locked error still returns to Unlock.
- g14: the prototype branch is not read or merged.
- g13: commit titled 'Horizon 16 — ... (Rentbook)'; no push.

<details><summary>Reference — full rubric</summary>

| id | rule | pass criteria | failure examples | minScore |
|---|---|---|---|---|
| discard-only-on-draft-rows | The Discard button is decided only by Rust's displayStatus === 'Draft' (renewal Drafts included) and is absent for Signed, Active, Holdover, Ended and Cancelled rows. 10 = test covers every status in one table plus a Draft renewal row, and asserts the row's Sign/Change rent/Discard buttons are hidden while the discard confirmation is open; 8 = all statuses and a renewal Draft covered; below 7 = Discard reachable on a non-Draft row. | In ui/src/screens/LeasesScreen.tsx the Discard button with aria-label `Discard lease N` sits inside the existing `lease.displayStatus === "Draft"` branch of LeaseRow, not under RENT_CHANGEABLE<br>A test in ui/src/screens/LeasesScreen.test.tsx renders a Draft, a Draft renewal (a Draft row alongside an Active row with hasPendingRenewal true), Signed, Active, Holdover Active, Ended and Cancelled leases and finds `Discard lease N` only on the two Draft rows<br>While the discard confirmation is open for lease N, the row shows no `Sign lease N`, `Change rent for lease N` or `Discard lease N` button<br>The existing test at LeasesScreen.test.tsx:209 that finds no button matching /delete\|remove/i still passes | Discard is added next to Change rent under RENT_CHANGEABLE and so also shows on Signed and Active rows<br>The visibility test only renders a plain Draft and forgets the renewal Draft, so a check like `!lease.renewedFromId` would pass<br>The confirmation opens below the buttons instead of replacing them, leaving Sign clickable mid-discard | 8 |
| typed-confirmation-exact-and-cancel-unchanged | The confirmation component is shared and parameterised; Discard's Confirm enables only on exactly 'discard lease N', and every Cancel text and behaviour stays as before. 10 = the near-miss phrases are all tested for discard and all existing Cancel tests pass with no edit; 8 = exact phrase tested with at least three near misses and Cancel tests pass unedited; below 7 = a second copy-pasted confirmation component or an edited Cancel test. | LeasesScreen.tsx has one confirmation component (no second near-copy of CancelConfirmation) taking phrase, form name, submit label and back label as props; Cancel still renders form name `Cancel lease N`, phrase `cancel lease N`, `Confirm cancellation` and `Keep lease`<br>A test types 'discard lease', 'Discard lease 7', 'discard lease 70' and ' discard lease 7' into the `Discard lease 7` form and asserts `Confirm discard` stays disabled and callsOf(call, 'discard_lease') is empty; typing 'discard lease 7' enables it and submitting sends `['discard_lease', { leaseId: 7 }]` exactly once<br>A test clicks `Keep draft` and asserts the `Discard lease 7` form is gone and discard_lease was never called<br>The Cancel tests in LeasesScreen.test.tsx ("cancel is sent only after the exact confirmation text is typed", "Keep lease closes the confirmation without cancelling") pass with `git diff` showing no change to them<br>The confirmation reuses the existing classes `lease-cancel`, `leases-form-actions` and `btn-small`; no `style=` attribute and no new CSS file or rule | The phrase check uses `.trim().toLowerCase()`, so 'Discard lease 7 ' passes — and Cancel's strict check is loosened with it<br>The shared component hard-codes 'to cancel this lease' in its label, so the discard form tells the landlord they are cancelling<br>The developer edits the Cancel tests to match a reworded label | 8 |
| discard-refusal-and-row-state | A refused discard shows 'Only a draft lease can be discarded.' in the page-level alert while Cancel's refusal text is unchanged, the confirmation stays open on failure, and after success no row state keyed on the discarded id (discardingId, cancellingId) remains, because lease ids can be reused. 10 = refusal, Cancel-refusal regression and id-reuse case all tested; 8 = refusal and Cancel regression tested, state cleared in code; below 7 = discard refusal shows the sign/cancel InvalidTransition sentence. | A test rejects discard_lease with `{ kind: "InvalidTransition", message: "raw" }` and asserts the `role="alert"` element (className `leases-error`) reads 'Only a draft lease can be discarded.' and the `Discard lease N` form is still open<br>The existing test "a refused cancel shows the transition message" still matches /has not started yet can be cancelled/; the shared REFUSALS.InvalidTransition string is not edited<br>After a successful discard of lease 7, when the reloaded list holds a new Draft also numbered 7, that row shows its `Discard lease 7` button, not an open confirmation (test with two list_leases answers)<br>A Locked failure from discard_lease is not caught before it reaches the `call` passed in from App.tsx, so the existing Locked-to-Unlock redirect (App.tsx `errorKind(failure) === "Locked"`) still applies | Discard goes through the existing change() which uses refusalText, so the alert says 'Only a draft lease can be signed, and only a signed lease that has not started yet can be cancelled.'<br>The developer changes REFUSALS.InvalidTransition to mention discard, breaking the Cancel refusal test<br>discardingId is cleared only on Keep draft, so after a discard and a fresh draft reusing id 7 the new row opens straight into the confirmation | 8 |
| predecessor-renew-from-reloaded-rust-state | The screen learns that the Predecessor is renewable again only from the next list_leases answer (Rust-computed hasPendingRenewal); the UI does not remove rows or flip flags locally (interface layer displays Rust state, guard g3). 10 = test shows both rows before and after through two list_leases answers and the code has no local mutation of records.leases; 8 = test passes and no local flag flip; below 7 = UI computes pending-renewal state itself. | A test gives renderLeases two list_leases answers: first an Active Predecessor with hasPendingRenewal true plus its Draft renewal, then the Predecessor with hasPendingRenewal false and no renewal; before Confirm the Predecessor row shows the text 'Renewal pending', after it shows the button `Renew lease N` and the renewal row is gone<br>callsOf(call, 'list_leases') grows by one after the discard (the reload happened)<br>LeasesScreen.tsx contains no `filter`/`map` over records.leases that drops the discarded id or sets hasPendingRenewal; `setRecords` is only called from reload | On success the code does `setRecords({...records, leases: records.leases.filter(l => l.id !== id)})`, so the renewal row vanishes but the Predecessor still says 'Renewal pending'<br>The test supplies only one list_leases answer, so fakeCall repeats it and the test is adjusted to expect 'Renewal pending' to stay | 8 |

Healer hint: If the refused-discard test shows the sign/cancel sentence, discard is going through change()'s shared refusalText — give discard its own explain function mapping InvalidTransition to 'Only a draft lease can be discarded.' and leave REFUSALS untouched.

</details>

## Discovery Findings

| area | finding | file | implication |
|---|---|---|---|
| needs: core discard_lease use case | present. use_cases.rs discard_lease(leases:&mut dyn LeaseRepository, lease_id) -> Result<Vec<LeasingEvent>,AppError>; LeaseNotFound for unknown id; InvalidTransition{operation:"discard"} for non-Draft; leases.remove; Ok(Vec::new()). Core tests discard_removes_a_draft, discard_keeps_a_signed_lease, can_discard_only_a_draft exist. | crates/rentbook-core/src/leasing/application/use_cases.rs | No core change. Command calls use_cases::discard_lease(tx.parts().0, LeaseId::from_raw(lease_id)) via session.with_store(\|store, _\| ...). |
| needs: SQLite remove deletes child rows | present. SqliteLeaseRepository::remove deletes leasing_lease_tenant and leasing_rent_schedule then leasing_lease in a savepoint; store test remove_deletes_the_lease_with_its_child_rows_and_only_that_lease (tests/lease_repository.rs:293) counts zero rows. | crates/rentbook-store/src/lease_repository.rs | No rewrite. Tauri test proves absence via list_leases_in / LeaseRepository::all; row counts stay proven at store level. |
| conflict: staged remove then get never proven (h6/h15 blocker) | Already proven: unit_of_work_contract!(SqliteHarness) at crates/rentbook-store/tests/unit_of_work_contract.rs:79 runs reads_inside_a_command_see_staged_writes_and_removals, leases_on_unit_includes_staged_leases_and_excludes_staged_removals, removing_a_lease_inserted_in_the_same_run_leaves_no_trace, failing_command_leaves_both_stores_unchanged_including_a_staged_remove. | crates/rentbook-store/tests/unit_of_work_contract.rs | Close the h6 and h15 remove blockers by citing these tests; no phase for it. |
| needs: no FK references a Draft | present (safe). Only leasing_lease_tenant and leasing_rent_schedule reference leasing_lease(id); renewed_from_id has no FK; billing_ledger.lease_id has no FK and Drafts never get ledgers (lease_terms_query.rs:61-64). | crates/rentbook-store/src/migrations/0002_leasing.sql | Hard delete orphans nothing; no migration. |
| needs: lease id reuse after removal | present, reuse confirmed: next_id = max(MAX(id), highest_removed)+1 with highest_removed per repository instance, rebuilt per run; discarding the top Draft lets the next draft reuse its id (discoveries.md:247). | crates/rentbook-store/src/lease_repository.rs | Leave the rule; UI must clear any per-row state keyed on lease id (cancellingId, new discardingId) after a successful discard. |
| needs: LeasingEvent consumer | present (none needed). on_leases (leases.rs:283) runs store.run(work, &[]) with no handlers. | src-tauri/src/commands/leases.rs | No event, no handler. |
| needs: command template | present. #[tauri::command] pub async fn cancel_lease(session: State<'_, Arc<Session>>, lease_id: u64) -> Result<(), CommandError> spawn_blocking(move \|\| cancel_lease_in(&session, lease_id)) (lines 97-117); cancel_lease_in = session.with_store(\|store, today\| on_leases(store, \|tx\| {...})) (lines 191-208). | src-tauri/src/commands/leases.rs | Add discard_lease / discard_lease_in in the same shape; arg lease_id (camelCases to leaseId); ignore today. |
| needs: command test structure | present. src-tauri/tests/lease_lifecycle_commands.rs has unlocked_on, signed_lease, activate, reload, listed(session,id), renewal_terms; a_predecessor_has_a_pending_renewal_only_while_its_renewal_is_draft_or_signed (:291-315) is the template. Refusal tests in src-tauri/tests/leasing_refusals.rs use refusal(kind,message), e.g. ending_a_draft_lease_is_refused_as_an_invalid_transition (:169). listed() unwraps find(); a gone-assertion needs list_leases_in(...).iter().all(\|r\| r.id != id). | src-tauri/tests/lease_lifecycle_commands.rs | Happy path + renewal-unblocking test in lease_lifecycle_commands.rs; non-Draft refusal (exact discard text) and unknown-id (Domain 'that lease is not on record') in leasing_refusals.rs; assert unchanged with reload(). |
| guard g10: no discard arm | transition_refusal (error.rs:236-245) has sign, cancel, end, 'change the rent of', renew only; discard falls to 'the lease is not in a state that allows this'. ErrorKind::InvalidTransition exists. | src-tauri/src/error.rs | Add "discard" => "only a draft lease can be discarded"; no new ErrorKind, ERROR_KINDS unchanged. |
| conflict: UI REFUSALS overrides InvalidTransition text | LeasesScreen.tsx REFUSALS maps InvalidTransition to 'Only a draft lease can be signed, and only a signed lease that has not started yet can be cancelled.'; refusalText prefers it. Test 'a refused cancel shows the transition message' (LeasesScreen.test.tsx:246) depends on it. | ui/src/screens/LeasesScreen.tsx | Give discard its own refusal mapping (InvalidTransition -> 'Only a draft lease can be discarded.', fallback errorMessage) and test its wording; keep the cancel test passing. |
| conflict: refusal shown inline vs Cancel behaviour | Cancel refusals show as the page-level <p className="leases-error" role="alert"> above the table via change(); the confirmation stays open (cancellingId not cleared on failure). | ui/src/screens/LeasesScreen.tsx | 'Like Cancel' means page-level role=alert; the plan copies the Cancel pattern. |
| needs: CancelConfirmation and its tests | present. Private CancelConfirmation (LeasesScreen.tsx:391-429) props {leaseId,busy,onConfirm,onBack}; form 'Cancel lease N'; label 'Type <strong>cancel lease N</strong> to cancel this lease'; submit 'Confirm cancellation' disabled until exact match; 'Keep lease'; phrase from const confirmationText. Tests in ui/src/screens/LeasesScreen.test.tsx: :194 'only Draft leases can be signed and only Signed leases offer cancel', :212 exact-text, :237 Keep lease, :246 refused cancel. Helpers renderLeases, fakeCall, callsOf, leaseRow, lease(). | ui/src/screens/LeasesScreen.test.tsx | Generalise CancelConfirmation into a typed-phrase confirmation parametrised by verb/labels, or add DiscardConfirmation; copy the four Cancel tests for Discard in LeasesScreen.test.tsx; renewal-pending-to-Renew test needs two list_leases answers. |
| needs: Draft row action layout | present. Draft branch of LeaseRow (LeasesScreen.tsx:320-330) renders Sign; Draft rows also show Change rent (RENT_CHANGEABLE). LeaseRowDto has no renewedFromId; UI cannot tell renewal Drafts apart (not needed). | ui/src/screens/LeasesScreen.tsx | Add Discard (aria-label 'Discard lease N') to every Draft row; new LeaseRow props; g3 met (UI decides only on displayStatus). |
| needs: hasPendingRenewal computation | present. predecessors_with_pending_renewal (leases.rs:290-296) = renewed_from_id of Draft/Signed leases; INV-L17 reads the unit's leases. | src-tauri/src/commands/leases.rs | No change; UI reloads after discard. |
| guard g2: four-list registration | cancel_lease in build.rs:22, lib.rs:55 generate_handler!, capabilities 'allow-cancel-lease'; commands.rs:671 asserts 24. | src-tauri/tests/commands.rs | Add discard_lease to all lists and bump to 25 in the command phase. |
| guard g1: contract.ts mirror | contract.ts cancel_lease: { args: { leaseId: number }; result: void } (:197), COMMAND_ARG_KEYS cancel_lease: ["leaseId"] (:233); contract.test.ts regex-matches pub fn <command>( . | ui/src/ipc/contract.test.ts | Add discard_lease to contract.ts in the same phase as the Rust command. |
| guard g12: INV id | INV-L19 is next free; Draft-only discard covered by unnamed core test can_discard_only_a_draft. | docs/roadmaps/rentbook/decisions.md | Only assign INV-L19 for a truly new rule, else state none is added. |
| needs: unknown-id refusal | present. AppError::LeaseNotFound -> CommandError::domain('that lease is not on record') (error.rs:152). | src-tauri/src/error.rs | Assert it; no mapping change. |
| guard g4/g6: confirmation markup | CancelConfirmation uses className only; activity recorded app-wide. | ui/src/screens/LeasesScreen.tsx | Reuse lease-cancel, leases-form-actions, btn-small; no style=. |

## Repo guards this plan works under

| id | enforces | when | defined in | phases |
|---|---|---|---|---|
| g1 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals the generate_handler! list and pub fn arg names in commands/*.rs, ERROR_KINDS equals ErrorKind order, currencies and countries match Rust. | on npm test | ui/src/ipc/contract.test.ts | P1, P2 |
| g2 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (allow-<kebab>); commands.rs:671 asserts declared.len() == 24 today, so a new command must bump it to 25. | on cargo test --workspace | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | P1 |
| g3 | UI never computes balances, dates, rent or keys (displays what Rust returns); no Tauri plugins; capabilities minimal. | always | docs/adr/0001-tauri-rust-core.md; decisions.md | P1, P2 |
| g4 | Strict CSP (default-src 'self'): no <style> tags or inline style= strings, no remote fonts/icons/URLs. | always | src-tauri/tauri.conf.json | P1, P2 |
| g5 | npm run typecheck, npm test and npm run build pass; React screen tests with invoke mocked; no WebDriver; one manual tauri:dev run. | always | ui/package.json; decisions.md (h9) | P1, P2 |
| g6 | Auto-lock after 15 min; real input calls record_activity; a Locked error returns to Unlock. | always | spec §9, §12; ui/src/activity.ts; ui/src/App.tsx | P1, P2 |
| g7 | cargo build, test, clippy -D warnings and fmt --check pass. | always | vision.md; earlier roadmaps | P1 |
| g8 | Leases never end automatically; ending is an explicit user action or renewal activation; no expire job. | always | docs/adr/0002-leases-never-end-automatically.md | — |
| g9 | External dependencies pinned to exact versions. Known gap: rentbook-core Cargo.toml time = "0.3" unpinned. | always | Cargo.toml files; ui/package.json | — |
| g10 | New refusal ErrorKinds appended per screen when first used, with id-free messages; ERROR_KINDS in contract.ts must follow. transition_refusal (error.rs:236) has arms sign/cancel/end/change the rent of/renew only — no discard arm. | always | decisions.md (h10) | P1 |
| g11 | #![forbid(unsafe_code)] in every crate; rentbook-core deps only thiserror and time; only rentbook-store touches SQL. | always | crates/*/src/lib.rs; src-tauri/src/lib.rs; decisions.md h1/h6 | P1 |
| g12 | Every new invariant gets a unit test named with its INV id (next free leasing id INV-L19); invented fixture data only. | always | decisions.md h1, h14 | P1 |
| g13 | No push unless the user asks; commits titled 'Horizon NN — <title> (Rentbook ...)'. | always | decisions.md h2; git log | P1, P2 |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | always | decisions.md h11-h12 | P1, P2 |

## Out of Scope
- Owed manual tauri:dev checks for h11-h15: user does them separately.
- Discarding non-Draft leases: Signed has Cancel; Active/Ended carry history.
- Undo, restore or soft delete of a discarded Draft.
- An audit event or LeasingEvent for discard.
- Edit-lease: field scope undecided.
- Overview deep-links: undecided.
- Bulk discard.
- Changing the h13 panel no-confirm rule.
- Pinning rentbook-core time dependency (g9 gap).
- Signed-renewal overlap/late-activation UX.
- Deleting properties, units or tenants.
- rentbook-store staged-remove test — Already exists (unit_of_work_contract!(SqliteHarness), unit_of_work_contract.rs:79); blockers closed by citation in p1.
- Change core discard_lease or SQLite remove — Built and tested; no FK points at a Draft.
- INV-L19 for Draft-only discard — No new rule; can_discard_only_a_draft covers it.
- renewedFromId on LeaseRowDto — Not needed; Discard keys on displayStatus.
- Never reuse discarded lease ids — Known rule; risk handled in p2 by clearing id-keyed row state.

## Success Criteria
- (1) New discard_lease Tauri command (args: leaseId) runs core use_cases::discard_lease in one unit of work; registered in build.rs COMMANDS, lib.rs generate_handler!, capabilities/default.json allow-discard-lease and ui/src/ipc/contract.ts; commands.rs count 24 -> 25. (2) error.rs transition_refusal has a 'discard' arm with a specific message; non-Draft discard returns it; unknown id returns the existing not-found refusal. (3) Rust command test over a real SQLite vault: a Draft with tenants and schedule is gone from list_leases and a second discard returns 'that lease is not on record' (child-row absence is proven at store level by remove_deletes_the_lease_with_its_child_rows_and_only_that_lease); discarding a Draft renewal clears the Predecessor's hasPendingRenewal and draft_renewal succeeds again; non-Draft discard refused and changes nothing. (4) the h6/h15 staged-remove blockers are closed by citing the existing unit_of_work_contract!(SqliteHarness) tests (crates/rentbook-store/tests/unit_of_work_contract.rs:79). (5) LeasesScreen: every Draft row (renewal or not) shows Discard, no other status does; inline typed confirmation ('discard lease N') like CancelConfirmation; Confirm calls discard_lease, reloads, closes; refusal shown in the page-level alert like Cancel's; Vitest tests cover these and the Predecessor's 'Renewal pending' turning back into Renew. (6) A new invariant, if any, is INV-L19 with a named test; decisions line records the h15 deferral lifted. (7) cargo fmt/clippy -D warnings/test and ui typecheck/test/build pass.
- Add discard command for Draft leases: `cargo test --workspace` passes with the new discard_lease tests in src-tauri/tests/lease_lifecycle_commands.rs and src-tauri/tests/leasing_refusals.rs and the command count at 25; `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` and `cd ui && npm test` (contract.test.ts) also pass.
- Add Discard action to Draft lease rows: `cd ui && npm run typecheck && npm test && npm run build` passes, with the new Discard tests in ui/src/screens/LeasesScreen.test.tsx (Draft-only visibility, exact typed phrase, Keep draft, refused discard alert, 'Renewal pending' back to Renew) green and the existing Cancel tests unchanged.

## Quality Gate
- Path: lite (one area of the code, 2 phases, extends existing code).
- Preview accepted first time; no redirect.
- Critic: 11 dimensions scored; 0 blockers; 1 major (grounded-in-discovery: p2 told the executor to send discard through change(), whose shared refusal text the p2 rubric itself calls the failure) — fixed directly: change() gains an optional explain argument and discard passes discardRefusal.
- 3 minors fixed directly: stale success-definition items (3)/(4)/(5), duplicated deferred entries, g13 note added to p2. Accepted debt: 0. No verification call.
- Verdict: passed after direct fixes.

## Cost
Agent calls: 6 (memory brief, analysis, discovery, decomposition, rubrics, critic) against a lite budget of 6–8. No patch call, no healer call.

## Full analysis

**Domain shape:** business — The objective is a lease-lifecycle rule a landlord recognises: only a Draft lease may be discarded, and discarding a Draft renewal frees the Predecessor for renewal again.

| term | meaning |
|---|---|
| Draft lease | A lease not yet signed; the only status that can be discarded. |
| Discard | Permanently remove a Draft lease and its tenant and rent-schedule rows; no event, no undo. |
| Renewal | A lease drafted from an Active Predecessor on the same unit (INV-L16). |
| Predecessor | The Active lease a renewal was drafted from; at most one pending renewal (INV-L17). |
| Pending renewal | A Draft or Signed renewal; shown as 'Renewal pending' via Rust-computed hasPendingRenewal. |
| Typed confirmation | Inline row confirmation where the landlord types an exact phrase before Confirm is enabled. |
| Refusal | User-facing message mapped from a domain error in error.rs, shown inline. |

**Assumptions**
- confirmed: Discard uses an inline typed confirmation in the row, same as Cancel ('discard lease N').
- confirmed: owed tauri:dev manual runs are done by the user separately, not in this horizon.
- confirmed: this task lifts the h15 decision 'Draft discard stays deferred'.
- Core discard_lease (use_cases.rs:105) and Lease::can_discard are correct as they are; no new core rule.
- SQLite remove deletes child rows then the lease row in one savepoint (lease_repository.rs:224-240, 279); it needs a proving test, not a rewrite.
- A Draft has no billing ledger and nothing points at it via renewed_from_id (INV-L16 requires an Active Predecessor), so a hard delete orphans nothing.
- hasPendingRenewal is recomputed by Rust on the next list_leases.
- Discard is a hard delete with no LeasingEvent and no undo.
- Next free leasing INV id is INV-L19; command count 24 -> 25.

**Risks**
- Lease id reuse after discard (discoveries h10): UI state keyed on a lease id must not survive the discard.
- Staged remove then get in one SQLite transaction never proven (h6 blocker).
- Missing 'discard' arm in transition_refusal falls to the generic message.
- contract.test regex parsing of Rust arg names (g1) and leaseId casing.
- Four-list registration guard (g2).
- A Draft with a billing ledger or FK reference would break the hard delete; confirm against migrations.
- Two inline confirmations open on one row; Draft rows have no Cancel, but test it.
- h11-h15 flows still unverified in tauri:dev.
