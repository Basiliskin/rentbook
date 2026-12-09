# Horizon 15 — Renew action (Rentbook)

## 🎯 What are we trying to achieve?

The landlord can renew an active lease, including one that has run past its end date, straight from the Leases page. A Renew button opens the side panel, already filled in from the current lease with dates Rust suggests. Saving creates a draft renewal, which is then signed with the existing Sign action and starts on unlock. The core refuses a renewal from a lease that isn't active, one on another unit, a second pending renewal of the same lease, and one starting before today.

## 🧠 Why does this change need to happen?

Renewing is the last lease-lifecycle action the desktop app is missing. The core has had a `draft_renewal` function since the start, but nothing calls it from the app, and it checks almost nothing. It accepts a renewal of a draft or ended lease, on a different unit, or a second one for the same lease. Without those checks, a renewal could quietly end the wrong lease or backdate an end date when it activates.

## At a glance

- Phases: 5 (nothing cut for size; discard of drafts and other follow-ups are in `next-horizon-brief.md`)
- Complexity: Medium (one signature change ripples through about 14 call sites in 3 crates; one new command; one new panel)
- Main risk: changing `Lease::draft_renewal` to take the earlier lease touches many tests, and a careless helper could weaken the rule that lets a renewal start while its own predecessor is still active (INV-L15)
- Testing focus: INV-named core tests (L16 active/same unit, L17 one pending, L18 no past start), Feb 29 and year-end date suggestions, exact refusal kinds and id-free messages, Rust-computed row fields, Vitest panel tests for gating, prefill, sent arguments and refusals

## Order of work
```
Phase 1 — Add renewal drafting rule and renewal term suggestion
        ↓  (uses the new `&Lease` signature; adds the checks that need other leases and today)
Phase 2 — Refuse second pending or past-dated renewals
        ↓  (the app command calls the finished use case)
Phase 3 — Add Tauri command that drafts a renewal
        ↓  (the row's pending flag is tested by drafting through the new command)
Phase 4 — Add renewal prefill fields to lease rows
        ↓  (the panel needs the command and the new row fields)
Phase 5 — Add Renew panel to the Leases page
```
```mermaid
graph TD
  p1_renewal_domain_rule["Add renewal drafting rule and renewal term suggestion (p1-renewal-domain-rule)"]
  p2_renewal_use_case["Refuse second pending or past-dated renewals (p2-renewal-use-case)"]
  p3_draft_renewal_command["Add Tauri command that drafts a renewal (p3-draft-renewal-command)"]
  p4_lease_row_renewal_fields["Add renewal prefill fields to lease rows (p4-lease-row-renewal-fields)"]
  p5_renew_panel["Add Renew panel to the Leases page (p5-renew-panel)"]
  p1_renewal_domain_rule --> p2_renewal_use_case
  p2_renewal_use_case --> p3_draft_renewal_command
  p1_renewal_domain_rule --> p4_lease_row_renewal_fields
  p3_draft_renewal_command --> p4_lease_row_renewal_fields
  p3_draft_renewal_command --> p5_renew_panel
  p4_lease_row_renewal_fields --> p5_renew_panel
```

### Phase 1 — Add renewal drafting rule and renewal term suggestion

Technical ID: `p1-renewal-domain-rule` · leasing · domain · medium

**Goal** — Make the Lease aggregate refuse a Renewal unless its Predecessor is Active (holdover included) and on the same unit, and add a pure core function that suggests the Renewal start / renewal end dates from the Predecessor's term end and today.

**Why** — A Renewal is a new Draft lease linked to an earlier lease (its Predecessor) through renewed_from_id. Today Lease::draft_renewal takes only the Predecessor's id and checks nothing about it, so a renewal can be drafted from a Draft, Ended or Cancelled lease, or for a different unit. The rule belongs in the domain because it only needs the Predecessor itself. The date suggestion is also a pure domain calculation, and keeping it in rentbook-core keeps date arithmetic out of the UI (guard g3) and out of chrono (guard g11). This is the domain half of the deferred 'renewal drafting rules' slice. It is split from the use case because the signature change alone touches 11 files in 3 crates.

**Changes**
- In errors.rs, add LeasingError::RenewalOnDifferentUnit (a unit-variant or one carrying the two unit ids, following the existing variant style).
- In lease.rs, change `pub fn draft_renewal(prior_id: LeaseId, new: NewLease)` to `pub fn draft_renewal(prior: &Lease, new: NewLease) -> Result<Self, LeasingError>`. Order of checks: (1) `prior.require(LeaseStatus::Active, "renew")`, which returns InvalidTransition { status, operation: "renew" } for Draft, Signed, Ended or Cancelled; (2) refuse with RenewalOnDifferentUnit when `new.unit_id != prior.unit_id()`; (3) `build(new, Some(prior.id()))`, which keeps the existing NoTenants and term checks. A holdover lease is still Active, so it passes.
- Add crates/rentbook-core/src/leasing/domain/renewal_term.rs with one pure function, e.g. `pub fn suggested_renewal_term(prior_term_end: Date, today: Date) -> Option<DateRange>`: start = the later of prior_term_end.next_day() and today; end = the day before the same calendar date one year later (start + 1 year - 1 day); for a Feb 29 start the suggested end is Feb 28 of the next year (compute it so replace_year never errors). Use only the time crate. Return None only where next_day/previous_day overflow. Re-export it from leasing/domain/mod.rs.
- Unit-test the suggestion in renewal_term.rs with invented dates: term end in the future (start = term end + 1 day), holdover (term end in the past, start = today), 2027-03-01 -> end 2028-02-29, a 2028-02-29 start suggests end 2029-02-28 (pinned, no panic), and a Dec 31 term end crossing the year.
- Add domain tests in lease.rs named inv_l16_...: renewing an Active Predecessor on the same unit succeeds and sets renewed_from_id; renewing from Draft, Signed, Ended and Cancelled Predecessors is refused with InvalidTransition operation "renew"; a different unit is refused with RenewalOnDifferentUnit. Invented fixture data only.
- Update every Lease::draft_renewal call site to pass an Active Predecessor Lease on the same unit (build it via draft -> sign -> activate in each helper): lease.rs (lines ~451, 540, 689, 1064), overlap_policy.rs:71, lease_terms_query.rs:411, lease_activator.rs:139 (the INV-L15 helper: pass the first-year Lease; do not touch activation logic), use_cases.rs:40 (the use case already loads the prior; pass &prior instead of prior_id) and use_cases.rs:494, tests/lease_tenants.rs:43, tests/lease_restore_properties.rs:130 and 167, rentbook-store/tests/lease_repository.rs:137.
- Keep the test name inv_l7_draft_renewal_refuses_a_lease_with_no_tenants; give it an Active same-unit Predecessor so it still asserts NoTenants.
- Do not change the draft_renewal use case's parameters in this phase; that is the next phase.

**Files / areas**
- crates/rentbook-core/src/leasing/domain/lease.rs
- crates/rentbook-core/src/leasing/domain/errors.rs
- crates/rentbook-core/src/leasing/domain/renewal_term.rs (new)
- crates/rentbook-core/src/leasing/domain/mod.rs
- crates/rentbook-core/src/leasing/domain/overlap_policy.rs
- crates/rentbook-core/src/leasing/application/lease_terms_query.rs
- crates/rentbook-core/src/leasing/application/lease_activator.rs
- crates/rentbook-core/src/leasing/application/use_cases.rs
- crates/rentbook-core/tests/lease_tenants.rs
- crates/rentbook-core/tests/lease_restore_properties.rs
- crates/rentbook-store/tests/lease_repository.rs

**How to verify**
- **Lease::draft_renewal refuses a non-Active or other-unit Predecessor, in the declared order** — In crates/rentbook-core/src/leasing/domain/lease.rs, `pub fn draft_renewal` takes `prior: &Lease` (not a LeaseId) and returns Result<Self, LeasingError>.
- **suggested_renewal_term computes start/end correctly at calendar edges** — renewal_term.rs has #[cfg(test)] tests for: future term end (start = term end + 1 day), holdover (term end before today, start = today), term end exactly yesterday (start = today, both rules agree), 2027-03-01 start giving end 2028-02-29, 2028-02-29 start giving end 2029-02-28, and a Dec 31 term end giving a Jan 1 start.
- **renewal rule and term suggestion stay pure domain code** — `git diff -- crates/rentbook-core/Cargo.toml` is empty.
- **every call site passes a real Active same-unit Predecessor** — `grep -rn "Lease::draft_renewal(" crates` shows no call whose first argument is a LeaseId::from_raw(...) or id(...) expression.

**Done when** — `cargo test -p rentbook-core -p rentbook-store` passes, including the new inv_l16_ tests in lease.rs and the suggested_renewal_term tests (Feb 29 and year-end cases), with Lease::draft_renewal taking `&Lease` at every call site. — and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g11: renewal_term.rs uses only the time crate; no chrono or new dependency in rentbook-core; #![forbid(unsafe_code)] untouched.
- g12: the new invariant tests are named inv_l16_ and use invented fixtures.
- g7: run cargo test --workspace, clippy -D warnings and fmt --check before handing over.
- g8: draft_renewal never ends or changes the Predecessor; activation code in lease_activator.rs is untouched apart from the test helper.
- g9: no dependency added; core Cargo.toml is not touched.

<details><summary>Reference — full rubric</summary>

#### predecessor-guard-order (minScore 8) — Lease::draft_renewal refuses a non-Active or other-unit Predecessor, in the declared order

Lease::draft_renewal(prior: &Lease, new: NewLease) refuses any Predecessor that is not Active with InvalidTransition { operation: "renew" } (via the existing private `fn require`), then refuses a NewLease whose unit differs from prior.unit_id() with LeasingError::RenewalOnDifferentUnit, and only then runs the existing build checks (NoTenants, term). Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- In crates/rentbook-core/src/leasing/domain/lease.rs, `pub fn draft_renewal` takes `prior: &Lease` (not a LeaseId) and returns Result<Self, LeasingError>.
- Its body calls the existing `fn require` with LeaseStatus::Active and the literal operation "renew" before any other check.
- Tests named inv_l16_* in lease.rs assert InvalidTransition with operation "renew" separately for a Draft, a Signed, an Ended and a Cancelled Predecessor (four cases, not one).
- An inv_l16_* test asserts RenewalOnDifferentUnit when the NewLease unit differs from the Active Predecessor's unit, and a success test asserts renewed_from_id() == Some(prior.id()).
- A test gives a Non-Active Predecessor AND a different unit and asserts InvalidTransition wins (proves the check order); a test gives an Active same-unit Predecessor with no tenants and asserts NoTenants (inv_l7_draft_renewal_refuses_a_lease_with_no_tenants still exists by that name).
- An Active Predecessor whose term end is before the test's today (a holdover) is accepted by an inv_l16_* test.

Failure examples:
- Only the Ended case is tested; a Signed Predecessor slips through because the check was written as `status != Ended` instead of `require(Active, ...)`.
- The unit check runs before the status check, so a Draft lease on another unit reports RenewalOnDifferentUnit.
- draft_renewal mutates or ends the Predecessor (takes &mut Lease), breaking ADR 0002.

#### renewal-term-arithmetic (minScore 8) — suggested_renewal_term computes start/end correctly at calendar edges

The new pure function in crates/rentbook-core/src/leasing/domain/renewal_term.rs returns start = max(prior_term_end + 1 day, today) and end = start + 1 year - 1 day, never panics or errors on Feb 29, and is re-exported from leasing/domain/mod.rs. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- renewal_term.rs has #[cfg(test)] tests for: future term end (start = term end + 1 day), holdover (term end before today, start = today), term end exactly yesterday (start = today, both rules agree), 2027-03-01 start giving end 2028-02-29, 2028-02-29 start giving end 2029-02-28, and a Dec 31 term end giving a Jan 1 start.
- No `.unwrap()`/`.expect()` on replace_year or next_day in non-test code of renewal_term.rs (grep the file).
- crates/rentbook-core/src/leasing/domain/mod.rs contains `mod renewal_term;` and a `pub use renewal_term::` line naming the function.
- The function returns Option (or Result) so a Date::MAX term end returns None instead of panicking; a test covers that case.

Failure examples:
- end computed as start.replace_year(start.year()+1).unwrap() - 1 day, which panics on a Feb 29 start.
- end computed as start + 365 days, which is one day off whenever the year spans a Feb 29 (2027-03-01 -> 2028-02-28 instead of 2028-02-29).
- Holdover uses today + 1 day instead of today as the start.

#### domain-layer-purity (minScore 8) — renewal rule and term suggestion stay pure domain code

The deliverable lives in rentbook-core's leasing domain: no repository port, clock, chrono, SQL or Tauri type is referenced from lease.rs or renewal_term.rs, and rentbook-core's Cargo.toml is unchanged. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- `git diff -- crates/rentbook-core/Cargo.toml` is empty.
- renewal_term.rs imports only from `time` and `crate::shared` (e.g. DateRange); grep shows no `chrono`, `Clock`, `LeaseRepository` or `std::time::SystemTime` in it or in the changed part of lease.rs.
- suggested_renewal_term takes `today` as a parameter rather than reading a clock.
- git diff of crates/rentbook-core/src/leasing/application/lease_activator.rs touches only the #[cfg(test)] helper around the former line 139, not activation logic.

Failure examples:
- renewal_term.rs calls OffsetDateTime::now_utc() to get today, making the tests date-dependent.
- The pending-renewal check is attempted inside Lease::draft_renewal by adding a `&[Lease]` parameter, pulling a cross-aggregate rule into the domain entity.

#### call-sites-build-real-predecessors (minScore 7) — every call site passes a real Active same-unit Predecessor

All existing Lease::draft_renewal callers (lease.rs tests, overlap_policy.rs, lease_terms_query.rs, lease_activator.rs test helper, use_cases.rs, core tests lease_tenants.rs and lease_restore_properties.rs, rentbook-store tests lease_repository.rs) pass a &Lease that was drafted, signed and activated on the same unit, so their original assertions still test what they tested before. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- `grep -rn "Lease::draft_renewal(" crates` shows no call whose first argument is a LeaseId::from_raw(...) or id(...) expression.
- `cargo test -p rentbook-core -p rentbook-store` passes with no test marked #[ignore] or deleted relative to the base commit (compare `grep -c '#\[test\]'` before and after per changed file).
- In lease_restore_properties.rs the proptest strategies still generate renewals (the renewed_from_id property is still asserted), not replaced with plain Lease::draft.

Failure examples:
- A failing proptest in lease_restore_properties.rs is 'fixed' by switching the renewal to Lease::draft, silently dropping renewed_from_id coverage.
- The overlap_policy.rs helper builds the Predecessor on a different unit, so the helper now returns RenewalOnDifferentUnit and the overlap tests are rewritten to expect that instead of the overlap outcome.

Healer hint: The likeliest failure is a Feb 29 panic or off-by-one in suggested_renewal_term or a call-site helper that builds its Predecessor on the wrong unit/status; fix by computing end as (start's same date next year, clamped Feb 29 -> Feb 28 via Date::from_calendar_date fallback) minus one day, and build every helper Predecessor via draft -> sign -> activate on the renewal's unit.

</details>

### Phase 2 — Refuse second pending or past-dated renewals

Technical ID: `p2-renewal-use-case` · leasing · application · small

**Goal** — Make the draft_renewal use case run the same unknown-unit and unknown-tenant checks as draft_lease, and refuse a second Pending renewal (Draft or Signed) of the same Predecessor with a new LeasingError::RenewalAlreadyPending. It also refuses a renewal whose start date is before today (new LeasingError::RenewalStartsInPast), so activation can never backdate the Predecessor's end.

**Why** — A Pending renewal is a renewal of a Predecessor that is still Draft or Signed; at most one may exist per Predecessor. That rule needs to look at other leases, so it lives in the application layer (use cases over repository ports) rather than on the Lease itself. Running it inside the one unit of work means staged rows are seen, so two quick saves or a stale list cannot slip past it; the UI flag that hides Renew is only a convenience. The unit and tenant checks were left for 'once a command exists', which is now. The landlord may edit the suggested start; the user chose to refuse any start before today, which needs today's date and so also lives in the use case.

**Changes**
- In errors.rs, add LeasingError::RenewalAlreadyPending and LeasingError::RenewalStartsInPast (following the existing variant style).
- Change the use case to `pub fn draft_renewal(leases: &mut dyn LeaseRepository, units: &dyn UnitLookup, tenants: &dyn TenantRepository, prior_id: LeaseId, new: NewLease, today: Date)`. Order: load the Predecessor (LeaseNotFound if missing); `units.unit_exists` (UnknownUnit); each tenant via `tenants.get` (UnknownTenant), mirroring draft_lease; refuse with RenewalStartsInPast when new.term.start() < today; `Lease::draft_renewal(&prior, new)`; then `leases.leases_on_unit(prior.unit_id())` filtered to `renewed_from_id() == Some(prior_id)` with status Draft or Signed -> RenewalAlreadyPending; then insert.
- Remove the stale doc comment about adding checks later.
- Update the use-case tests (lines ~325, 382-386, 622) to call through `tx.lease_drafting()` with the KnownUnits/InMemoryTenants fixtures already in the test module. Rewrite 'drafting_a_renewal_twice_or_for_an_unknown_lease_is_rejected' so the second renewal uses a fresh lease id and expects RenewalAlreadyPending; keep the unknown-lease case expecting LeaseNotFound.
- Add tests named inv_l17_...: a second renewal is refused while the first is Draft; refused while the first is Signed; allowed when the first renewal was Cancelled. Add tests that an unknown unit and an unknown tenant are refused, as in draft_lease. Invented fixture data only.
- Add tests named inv_l18_...: a renewal starting yesterday is refused with RenewalStartsInPast; one starting today is allowed. Invented fixture data only.

**Files / areas**
- crates/rentbook-core/src/leasing/domain/errors.rs
- crates/rentbook-core/src/leasing/application/use_cases.rs

**How to verify**
- **at most one Pending renewal per Predecessor, seen inside the unit of work** — crates/rentbook-core/src/leasing/application/use_cases.rs draft_renewal filters leases_on_unit results by renewed_from_id() == Some(prior_id) AND status Draft or Signed (both statuses named).
- **unknown unit/tenant and past-start checks mirror draft_lease** — use_cases.rs draft_renewal calls `units.unit_exists(new.unit_id)` and `tenants.get(...)` for every tenant id, like draft_lease.
- **the rule stays in the application layer over existing ports** — `git diff -- crates/rentbook-core/src/leasing/application/ports.rs crates/rentbook-core/src/properties/application/unit_lookup.rs` is empty.

**Done when** — `cargo test -p rentbook-core` passes, including the new inv_l17_ (one pending renewal) and inv_l18_ (no past start) tests and the unknown-unit/unknown-tenant renewal tests in use_cases.rs. — and every check under *How to verify* passes its bar.

**Depends on** — Add renewal drafting rule and renewal term suggestion

**Guards**
- g12: the one-pending rule is INV-L17 and the no-past-start rule INV-L18, each with named tests and invented data; INV-L19 becomes the next free id.
- g11: no port change and no new dependency; uses the existing LeaseRepository, UnitLookup and TenantRepository ports.
- g7: cargo test --workspace, clippy -D warnings and fmt --check pass.

<details><summary>Reference — full rubric</summary>

#### pending-renewal-uniqueness (minScore 8) — at most one Pending renewal per Predecessor, seen inside the unit of work

use_cases::draft_renewal refuses with LeasingError::RenewalAlreadyPending when leases.leases_on_unit(prior.unit_id()) already holds a Draft or Signed lease whose renewed_from_id() is Some(prior_id); a Cancelled (Ended/Cancelled) or Active renewal does not block. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- crates/rentbook-core/src/leasing/application/use_cases.rs draft_renewal filters leases_on_unit results by renewed_from_id() == Some(prior_id) AND status Draft or Signed (both statuses named).
- Tests named inv_l17_* cover: second renewal refused while the first is Draft; refused while the first is Signed; allowed after the first renewal was cancelled.
- One inv_l17_* test drafts both renewals inside the same `run(&mut uow, |tx| ...)` transaction and asserts the second is refused, proving staged rows are seen.
- The rewritten test formerly named drafting_a_renewal_twice_or_for_an_unknown_lease_is_rejected uses a fresh lease id for the second renewal and expects RenewalAlreadyPending; its unknown-lease case still expects AppError::LeaseNotFound (the error the existing `fn load` returns).

Failure examples:
- The filter checks only renewed_from_id, so a Cancelled renewal blocks every future renewal of that Predecessor.
- The second-renewal test reuses the first renewal's lease id, so it fails on LeaseAlreadyExists and the pending rule is never exercised.
- The check runs against `leases.all()` instead of leases_on_unit and still passes, but the test only covers the Draft case, not Signed.

#### draft-lease-parity-checks (minScore 8) — unknown unit/tenant and past-start checks mirror draft_lease

draft_renewal now takes (leases, units: &dyn UnitLookup, tenants: &dyn TenantRepository, prior_id, new, today) and refuses an unknown unit with UnknownUnit and an unknown tenant with UnknownTenant exactly as draft_lease does (`units.unit_exists(new.unit_id)?`), and refuses new.term.start() < today with RenewalStartsInPast; a start equal to today is allowed. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- use_cases.rs draft_renewal calls `units.unit_exists(new.unit_id)` and `tenants.get(...)` for every tenant id, like draft_lease.
- Tests named inv_l18_*: a renewal starting yesterday is refused with RenewalStartsInPast; one starting exactly today is accepted.
- Separate tests assert UnknownUnit and UnknownTenant from draft_renewal using KnownUnits / InMemoryTenants fixtures from crate::application::contract.
- The stale doc comment ending 'drafts renewals yet. Add the same checks when one does.' is removed from use_cases.rs.
- Missing Predecessor still returns AppError::LeaseNotFound before any unit/tenant check (a test passes an unknown prior id with an unknown unit and asserts LeaseNotFound).

Failure examples:
- The past-start check uses `<=` so a renewal starting today is refused.
- Only the first tenant is checked, so a second unknown tenant id is inserted.
- today is read from a clock inside the use case instead of being a parameter, so inv_l18 tests depend on the wall clock.

#### application-layer-boundaries (minScore 7) — the rule stays in the application layer over existing ports

The one-pending and past-start rules live in the application use case using only the existing LeaseRepository, UnitLookup and TenantRepository ports; no port trait gains a method, no SQL or Tauri type appears, and Lease (domain) gets no knowledge of sibling leases. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- `git diff -- crates/rentbook-core/src/leasing/application/ports.rs crates/rentbook-core/src/properties/application/unit_lookup.rs` is empty.
- `git diff -- crates/rentbook-core/src/leasing/domain/lease.rs` is empty in this phase (the domain function from the previous phase is reused unchanged).
- RenewalAlreadyPending and RenewalStartsInPast are unit-like (or carry no ids) variants in crates/rentbook-core/src/leasing/domain/errors.rs with #[error(...)] text.

Failure examples:
- A new `pending_renewal_of(prior_id)` method is added to LeaseRepository, forcing edits to rentbook-store and the contract suite.
- The pending check is implemented in src-tauri's command layer, so the core use case still allows two renewals.

Healer hint: Most likely the pending filter forgets the Signed status or counts Cancelled renewals, or the twice-test reuses a lease id and fails on LeaseAlreadyExists; fix by filtering on renewed_from_id == Some(prior_id) && matches!(status, Draft | Signed) and giving the second renewal a fresh id.

</details>

### Phase 3 — Add Tauri command that drafts a renewal

Technical ID: `p3-draft-renewal-command` · leasing · interface · medium

**Goal** — Expose the draft_renewal use case to the UI as a registered Tauri command `draft_renewal(prior_lease_id, terms: LeaseTerms)` that returns the new Draft renewal's id, with id-free refusal kinds for a different unit, a Pending renewal and a non-Active Predecessor.

**Why** — Tauri commands are the desktop app's entry points from the React UI into Rust. A new command must be listed identically in four places and mirrored in the TypeScript contract, or the existing contract tests fail. New core errors must become new ErrorKinds appended at the end, or they fall into the generic redacted Domain message and the panel cannot explain the refusal. This is split from the lease-row fields because the command, its registration and its refusal tests are a full review on their own.

**Changes**
- In commands/leases.rs, factor the NewLease building (parse_term, the money closure in the installation currency, next_id) out of draft_lease_in into a private helper, and add `pub fn draft_renewal_in(session, prior_lease_id: u64, terms: LeaseTerms) -> Result<u64, CommandError>` that uses `tx.lease_drafting()` with RepositoryUnitLookup and calls the core draft_renewal use case, passing the session's today from with_store. Add the `pub async fn draft_renewal(session: State<..>, prior_lease_id: u64, terms: LeaseTerms)` wrapper (the _in fn must not share the exact command name).
- Register `draft_renewal` in build.rs COMMANDS, the generate_handler! list in lib.rs, and `allow-draft-renewal` in capabilities/default.json; change the assertion in tests/commands.rs from 23 to 24.
- In error.rs, append RenewalOnDifferentUnit, RenewalAlreadyPending and RenewalStartsInPast after RentCurrencyMismatch, with explicit leasing_refusal arms and messages that contain no ids; add a "renew" arm to transition_refusal (e.g. 'Only an active lease can be renewed.').
- In contract.ts, add draft_renewal to Commands and COMMAND_ARG_KEYS as ["priorLeaseId","terms"], and append the three kinds at the end of ERROR_KINDS in the same order.
- In lease_lifecycle_commands.rs (TempDir, FixedClock), add tests: draft a renewal from an Active Predecessor (signed_lease + activate), sign it, re-unlock, and see the renewal Active and the Predecessor ended as Renewed.
- In leasing_refusals.rs, add refusal tests using the refusal(kind,msg) helper: Predecessor not Active (InvalidTransition with the renew message), different unit, unknown unit, unknown tenant, second Pending renewal, start before today (FixedClock).

**Files / areas**
- src-tauri/src/commands/leases.rs
- src-tauri/src/error.rs
- src-tauri/build.rs
- src-tauri/src/lib.rs
- src-tauri/capabilities/default.json
- src-tauri/tests/commands.rs
- src-tauri/tests/lease_lifecycle_commands.rs
- src-tauri/tests/leasing_refusals.rs
- ui/src/ipc/contract.ts

**How to verify**
- **draft_renewal is registered everywhere with matching argument names** — src-tauri/tests/commands.rs asserts `declared.len(), 24` (was `assert_eq!(declared.len(), 23);`).
- **new refusals map to appended, id-free ErrorKinds** — In src-tauri/src/error.rs the three new ErrorKind variants come immediately after `RentCurrencyMismatch,` and nothing else moved.
- **drafting through the command yields a renewal that activates and ends the Predecessor** — In src-tauri/src/commands/leases.rs, draft_renewal_in calls session.with_store with a named `today` closure argument and passes it to use_cases::draft_renewal.
- **the command adds no domain logic** — src-tauri/src/commands/leases.rs draft_renewal_in contains no comparison of term start to today, no status match and no iteration over leases.

**Done when** — `cargo test -p rentbook-app` (the src-tauri crate) passes with tests/commands.rs asserting 24 commands and the new draft_renewal success and refusal tests green, and `cd ui && npm test` passes contract.test.ts. — and every check under *How to verify* passes its bar.

**Depends on** — Refuse second pending or past-dated renewals

**Guards**
- g1: contract.ts COMMAND_ARG_KEYS and ERROR_KINDS are updated in this same phase so contract.test.ts stays green.
- g2: draft_renewal is added to build.rs, generate_handler! and capabilities together, and the count goes 23 -> 24.
- g10: the new ErrorKinds are appended at the end with id-free messages, and ERROR_KINDS follows.
- g11: no chrono use in commands/leases.rs; no SQL outside rentbook-store; no new Tauri plugin.
- g12: TempDir tests use invented property, unit and tenant data.
- g7: cargo test --workspace, clippy -D warnings and fmt --check pass.
- g3: the only ui/ file touched is contract.ts, which mirrors Rust types; no UI computation is added.
- g4: no markup or styles change; contract.ts only.
- g5: cd ui && npm run typecheck && npm test pass with the contract.ts change.
- g6: no screen input handling changes.
- g14: the prototype branch is not read or merged.

**Rollback** — The command is a published contract between Rust and the UI. To roll back, remove draft_renewal from build.rs, generate_handler!, capabilities/default.json and contract.ts, set the count back to 23, and remove the three appended ErrorKinds from error.rs and ERROR_KINDS together (they are at the end, so no other kind shifts). No stored data changes; a Draft renewal already saved is an ordinary Draft lease.

<details><summary>Reference — full rubric</summary>

#### command-registration-contract (minScore 8) — draft_renewal is registered everywhere with matching argument names

The new Tauri command `draft_renewal(prior_lease_id: u64, terms: LeaseTerms)` appears in build.rs COMMANDS, the lib.rs generate_handler! list and capabilities/default.json as allow-draft-renewal, the command-count assertion moves from 23 to 24, and contract.ts mirrors it as ["priorLeaseId","terms"]. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- src-tauri/tests/commands.rs asserts `declared.len(), 24` (was `assert_eq!(declared.len(), 23);`).
- src-tauri/build.rs lists "draft_renewal" next to "draft_lease"; src-tauri/capabilities/default.json lists "allow-draft-renewal" next to "allow-draft-lease".
- In src-tauri/src/commands/leases.rs only the async #[tauri::command] wrapper is named exactly `draft_renewal`; the session-level function is `draft_renewal_in` (contract.test.ts finds the first `pub fn draft_renewal(` and must read prior_lease_id and terms).
- ui/src/ipc/contract.ts has `draft_renewal: ["priorLeaseId", "terms"]` in COMMAND_ARG_KEYS and a `draft_renewal: { args: { priorLeaseId: number; terms: LeaseTerms }; result: number }` entry in Commands.

Failure examples:
- draft_renewal_in is declared before the wrapper with a `session: &Session` first parameter, so contract.test.ts reads ['session','priorLeaseId','terms'] and fails.
- The capability is added as allow-draft_renewal (underscore), so the command is denied at runtime though cargo tests pass.

#### refusal-kinds-id-free (minScore 8) — new refusals map to appended, id-free ErrorKinds

RenewalOnDifferentUnit, RenewalAlreadyPending and RenewalStartsInPast are appended to ErrorKind after RentCurrencyMismatch (today the last variant) and to ERROR_KINDS after "RentCurrencyMismatch" in the same order; leasing_refusal has explicit arms for them instead of falling into the redacted `_ => CommandError::domain` arm; transition_refusal gains a "renew" arm instead of the generic 'the lease is not in a state that allows this'. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- In src-tauri/src/error.rs the three new ErrorKind variants come immediately after `RentCurrencyMismatch,` and nothing else moved.
- leasing_refusal has one arm per new LeasingError variant returning CommandError::new(ErrorKind::<same name>, ...) whose message contains no digits and no 'Id('.
- transition_refusal returns a renew-specific message (e.g. 'only an active lease can be renewed') for operation "renew".
- src-tauri/tests/leasing_refusals.rs asserts, via its refusal(kind, msg) helper, exact kind and message for: non-Active Predecessor, different unit, unknown unit, unknown tenant, second Pending renewal, start before today.
- `cd ui && npm test` passes contract.test.ts (ERROR_KINDS equals the Rust ErrorKind order).

Failure examples:
- The new kinds are inserted alphabetically mid-enum, shifting every later ErrorKind and breaking contract.test.ts.
- RenewalStartsInPast is mapped but its message interpolates the start date, leaking user data the redaction test pattern forbids.
- No "renew" arm is added, so a Draft Predecessor shows the generic transition text and the leasing_refusals test was written to expect the generic text.

#### end-to-end-renewal-lifecycle (minScore 7) — drafting through the command yields a renewal that activates and ends the Predecessor

draft_renewal_in uses the session's today from with_store (not `_` as draft_lease_in does), drafts through tx.lease_drafting() with RepositoryUnitLookup, and a TempDir/FixedClock test shows the full path: draft renewal -> sign -> lock/unlock -> renewal Active and Predecessor ended as Renewed the day before the renewal starts. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- In src-tauri/src/commands/leases.rs, draft_renewal_in calls session.with_store with a named `today` closure argument and passes it to use_cases::draft_renewal.
- NewLease construction (parse_term, money in installation currency, next_id) is in one private helper used by both draft_lease_in and draft_renewal_in (no duplicated block).
- src-tauri/tests/lease_lifecycle_commands.rs has a test that, after re-unlock, asserts the renewal row's displayStatus is Active and the Predecessor row is Ended, and asserts the Predecessor's end date equals renewal start minus one day.
- The returned u64 equals the new renewal's id, checked by reading it back from list_leases_in.

Failure examples:
- draft_renewal_in uses a hard-coded or wall-clock today, so the past-start test passes only on certain days.
- The lifecycle test stops after draft and never re-unlocks, so activation of the renewal is untested.

#### interface-layer-only (minScore 7) — the command adds no domain logic

The command layer only parses, converts and delegates; renewal rules (status, unit, pending, past-start) are enforced in rentbook-core, and no chrono or SQL appears in commands/leases.rs. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- src-tauri/src/commands/leases.rs draft_renewal_in contains no comparison of term start to today, no status match and no iteration over leases.
- `grep -n chrono src-tauri/src/commands/leases.rs` prints nothing and no `rusqlite`/SQL string appears in the diff.

Failure examples:
- draft_renewal_in pre-checks `start < today` itself to give a nicer message, duplicating INV-L18 outside the core.

Healer hint: Most likely contract.test.ts fails because draft_renewal_in shares the command's argument parse or the ErrorKinds were not appended in identical order in error.rs and ERROR_KINDS; fix by keeping only the async wrapper named draft_renewal and appending the three kinds after RentCurrencyMismatch in both files.

</details>

### Phase 4 — Add renewal prefill fields to lease rows

Technical ID: `p4-lease-row-renewal-fields` · leasing · interface · small

**Goal** — Give each lease row from list_leases Rust-computed renewalStart and renewalEnd (set only for Active rows, holdover included) and a hasPendingRenewal flag, so the Renew panel can prefill dates and the list can hide Renew without any UI date arithmetic.

**Why** — The UI may only display values Rust returns (guard g3), so the suggested Renewal start / renewal end must arrive in the row. hasPendingRenewal is true when another lease in the list is a Draft or Signed renewal of this row; it hides Renew and shows a note instead. The list already loads every lease, so this needs no extra query. It is a separate deliverable from the command and is checked on its own.

**Changes**
- In commands/leases.rs, add to LeaseRowDto (serde camelCase, after is_holdover): `renewal_start: Option<String>`, `renewal_end: Option<String>`, `has_pending_renewal: bool`.
- In list_leases_in, precompute the set of Predecessor ids that have a Draft or Signed lease with renewed_from_id pointing at them, and pass it plus today (from session.with_store) into lease_row.
- In lease_row, for Active rows only, call the core suggested_renewal_term(term end, today) and format both dates with the existing iso_date helper; other rows get None. has_pending_renewal comes from the precomputed set.
- Add tests in lease_lifecycle_commands.rs with FixedClock: an Active row before term end gets renewalStart = term end + 1 day and renewalEnd one year later minus a day; a holdover row gets renewalStart = today; a Signed row gets null dates; after drafting a renewal the Predecessor row has hasPendingRenewal true.
- In contract.ts, add `renewalStart: string | null`, `renewalEnd: string | null`, `hasPendingRenewal: boolean` to the LeaseRowDto interface.
- In leaseFixture.ts, default the three fields to null, null and false in lease().
- Add the three new fields to every hand-built LeaseRowDto: the struct literals and the serialized-JSON assertion in src-tauri/tests/commands.rs, and the private lease() helpers in leaseDisplay.test.ts, PropertiesScreen.test.tsx and TenantsScreen.test.tsx.

**Files / areas**
- src-tauri/src/commands/leases.rs
- src-tauri/tests/lease_lifecycle_commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/leaseFixture.ts
- src-tauri/tests/commands.rs (Builds LeaseRowDto struct literals at ~1216 and ~1511 and asserts its exact serialized JSON at 1527; adding three fields breaks compile and the JSON assertion.)
- ui/src/screens/leaseDisplay.test.ts (Its private lease() helper returns a full LeaseRowDto literal (isHoldover: false at line 42); typecheck fails without the three new required fields.)
- ui/src/screens/PropertiesScreen.test.tsx (Private lease() helper declared `): LeaseRowDto {` returns a full literal; new required fields break typecheck.)
- ui/src/screens/TenantsScreen.test.tsx (Private lease() literal is passed where LeaseRowDto[] is expected; new required fields break typecheck.)

**How to verify**
- **renewalStart/renewalEnd are set only for Active rows and match the core suggestion** — LeaseRowDto in src-tauri/src/commands/leases.rs has `renewal_start: Option<String>`, `renewal_end: Option<String>`, `has_pending_renewal: bool` after `pub is_holdover: bool,`.
- **hasPendingRenewal is true only while a Draft or Signed renewal exists** — list_leases_in builds the set in one pass over the already-loaded leases (no extra repository call per row).
- **every TypeScript LeaseRowDto producer carries the three fields** — ui/src/ipc/contract.ts LeaseRowDto declares the three fields with those exact names and types (null, not undefined/optional).

**Done when** — `cargo test -p rentbook-app` passes the new lease-row tests in lease_lifecycle_commands.rs (Active, holdover, non-Active and pending-renewal rows), and `cd ui && npm run typecheck` passes with the extended LeaseRowDto. — and every check under *How to verify* passes its bar.

**Depends on** — Add renewal drafting rule and renewal term suggestion, Add Tauri command that drafts a renewal

**Guards**
- g3: all renewal dates are computed in Rust; the UI receives strings and a flag.
- g11: date math stays in rentbook-core with time; today comes from the existing session clock, no chrono call in leases.rs.
- g1: the LeaseRowDto TypeScript interface is updated in the same phase; leaseFixture defaults keep typecheck green.
- g7: cargo test --workspace, clippy -D warnings and fmt --check pass.
- g2: no command is added or removed; the count stays 24.
- g10: no ErrorKind is added; ERROR_KINDS is unchanged.
- g4: no markup or styles change; contract.ts and leaseFixture.ts only.
- g5: cd ui && npm run typecheck && npm test pass with the extended LeaseRowDto.
- g6: no screen input handling changes.
- g14: the prototype branch is not read or merged.

<details><summary>Reference — full rubric</summary>

#### row-prefill-correctness (minScore 8) — renewalStart/renewalEnd are set only for Active rows and match the core suggestion

lease_row fills renewal_start/renewal_end (serialized renewalStart/renewalEnd, ISO YYYY-MM-DD via iso_date) from suggested_renewal_term(term end, today) for Active rows only, holdover included; Draft, Signed, Ended and Cancelled rows carry null. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- LeaseRowDto in src-tauri/src/commands/leases.rs has `renewal_start: Option<String>`, `renewal_end: Option<String>`, `has_pending_renewal: bool` after `pub is_holdover: bool,`.
- src-tauri/tests/lease_lifecycle_commands.rs (FixedClock) asserts: an Active row before term end has renewalStart = term end + 1 day and renewalEnd = that + 1 year - 1 day; a holdover row has renewalStart = the FixedClock today; a Signed row has both null.
- src-tauri/tests/commands.rs lease_row_dto_serializes_iso_dates_and_minor_units expects the JSON to include "renewalStart":null (or a date), "renewalEnd" and "hasPendingRenewal" keys in camelCase.
- No date arithmetic (next_day, Duration, replace_year) appears in commands/leases.rs; it only calls the core function.

Failure examples:
- renewal dates are filled for Signed rows too, so the UI could offer Renew on a lease that has not started.
- The struct literal tests in src-tauri/tests/commands.rs are patched with `..Default::default()`-style shortcuts that hide whether the new fields are actually asserted.

#### pending-flag-semantics (minScore 8) — hasPendingRenewal is true only while a Draft or Signed renewal exists

list_leases_in precomputes the set of Predecessor ids referenced by renewed_from_id from leases whose status is Draft or Signed, once per list call, and each row's has_pending_renewal is membership in that set. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- list_leases_in builds the set in one pass over the already-loaded leases (no extra repository call per row).
- A lease_lifecycle_commands.rs test drafts a renewal through draft_renewal_in and asserts the Predecessor row has hasPendingRenewal true; after cancelling/discarding that renewal (or with a Cancelled renewal) the flag is false.
- The renewal row itself has hasPendingRenewal false.

Failure examples:
- The set includes Active renewals, so after activation the (now Ended) Predecessor row still claims a pending renewal - harmless in the UI but wrong per the glossary and untested.
- The flag is computed per row by scanning all leases (O(n^2)) - acceptable, but a test only covers the true case so a Cancelled renewal still marking pending goes unnoticed.

#### ts-contract-and-fixtures-compile (minScore 8) — every TypeScript LeaseRowDto producer carries the three fields

contract.ts LeaseRowDto adds `renewalStart: string | null`, `renewalEnd: string | null`, `hasPendingRenewal: boolean`, and every TS test helper that builds a full LeaseRowDto object literal is updated so `npm run typecheck` passes. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- ui/src/ipc/contract.ts LeaseRowDto declares the three fields with those exact names and types (null, not undefined/optional).
- ui/src/screens/leaseFixture.ts lease() defaults them to null, null, false.
- The private lease() helpers in ui/src/screens/leaseDisplay.test.ts, ui/src/screens/PropertiesScreen.test.tsx and ui/src/screens/TenantsScreen.test.tsx include the three fields.
- `cd ui && npm run typecheck` exits 0 (tsconfig includes all of src, so test files are checked).

Failure examples:
- Fields are declared optional (`renewalStart?: string`) to avoid touching test helpers, so the UI must treat undefined and null differently from what serde emits.
- Only leaseFixture.ts is updated; the private helpers in PropertiesScreen.test.tsx/TenantsScreen.test.tsx/leaseDisplay.test.ts break typecheck.

Healer hint: Most likely typecheck or cargo test fails because a hand-built LeaseRowDto (src-tauri/tests/commands.rs lines ~1216/1511 and the private lease() helpers in leaseDisplay.test.ts, PropertiesScreen.test.tsx, TenantsScreen.test.tsx) lacks the new fields; add renewal_start/renewal_end/has_pending_renewal there and update the serialized JSON string.

</details>

### Phase 5 — Add Renew panel to the Leases page

Technical ID: `p5-renew-panel` · leasing · interface · medium

**Goal** — Let the landlord renew an Active lease (holdover included) from the Leases page: a Renew button opens the Renew panel, a slide-over form prefilled from the row that saves a Draft renewal through draft_renewal; rows with a Pending renewal show a plain 'Renewal pending' note instead.

**Why** — This is the user-facing end of the slice: without it the new command is unreachable. The Leases page already owns one SlideOver per panel kind (draft, end, change rent) with sibling form files, so the Renew panel follows the same pattern. Rent and deposit inputs need a text form of minor units (amounts stored as whole cents); a formatting-only helper does that without any arithmetic, which keeps guard g3.

**Changes**
- In money.ts, add a pure helper, e.g. `minorToInput(minor: number): string`, that renders minor units as plain editable text (e.g. 450050 -> "4500.50") with no currency code and no arithmetic beyond digit formatting; it must round-trip through the existing toMinorUnits.
- Create RenewForm.tsx following EndLeaseForm.tsx/ChangeRentForm.tsx: export RenewForm and a renewLeaseRefusal(failure) mapper with its own REFUSALS map covering InvalidTransition (only an active lease can be renewed), RenewalOnDifferentUnit, RenewalAlreadyPending, RenewalStartsInPast, UnknownUnit, UnknownTenant, InvalidTerm, NoTenants and InvalidDueDay. Show the unit fixed in the dl.lease-summary. Prefill tenants (checkbox fieldset, duplicated from the private DraftForm), rent and deposit (via minorToInput), due day, and start/end only from row.renewalStart/row.renewalEnd; all editable; native type=date inputs. Submit a LeaseTerms with the Predecessor's unitId to draft_renewal with priorLeaseId.
- In LeasesScreen.tsx, add `{kind:"renew"; lease: LeaseRowDto}` to the Panel union and a matching `<SlideOver>` block using submitPanel(() => call("draft_renewal", { priorLeaseId, terms }), renewLeaseRefusal); success closes the panel and reloads the list. In LeaseRow's displayStatus === "Active" branch, show a 'Renew lease N' button when hasPendingRenewal is false, otherwise a plain 'Renewal pending' note.
- If the note needs styling, add a class rule to ui/src/styles/screens/leases.css (the existing per-screen stylesheet); no style= attributes.
- In LeaseLifecyclePanels.test.tsx (invoke mocked with fakeCall/callsOf/lease()), add tests: Renew shows only on Active rows with hasPendingRenewal false (including a holdover row); the 'Renewal pending' note shows when hasPendingRenewal is true; the panel prefills from the row; Save calls draft_renewal with priorLeaseId and the edited terms, closes and reloads; each mapped refusal shows its text in the panel; minorToInput round-trips with toMinorUnits.

**Files / areas**
- ui/src/screens/RenewForm.tsx (new)
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/money.ts
- ui/src/screens/LeaseLifecyclePanels.test.tsx
- ui/src/styles/screens/leases.css

**How to verify**
- **Renew appears only on Active rows without a Pending renewal** — ui/src/screens/LeaseLifecyclePanels.test.tsx has a table-driven test over Draft, Signed, Active, Active holdover, Ended and Cancelled rows asserting getByRole('button', {name: 'Renew lease N'}) exists only for the two Active rows.
- **the panel prefills from Rust values and submits the edited terms** — A test opens Renew on a lease() row with renewalStart '2027-06-01'/renewalEnd '2028-05-31' and asserts the date inputs show exactly those values, rent shows '4500.50' for currentRent 450050, and the row's tenants are checked.
- **minorToInput formats digits only and round-trips** — A test asserts toMinorUnits(minorToInput(x)) === x for x in 0, 5, 50, 100, 450050 and a large safe integer.
- **every renewal refusal shows its own text in the panel** — A test.each in LeaseLifecyclePanels.test.tsx rejects draft_renewal with each of the nine kinds and asserts the dialog's role=alert text equals the mapped string, with exactly one alert on screen and list_leases not re-called.

**Done when** — `cd ui && npm run typecheck && npm test && npm run build` passes, with the new Renew panel tests in LeaseLifecyclePanels.test.tsx green. — and every check under *How to verify* passes its bar.

**Depends on** — Add Tauri command that drafts a renewal, Add renewal prefill fields to lease rows

**Guards**
- g3: start and end come only from renewalStart/renewalEnd; minorToInput formats digits only; no date, rent or balance arithmetic in TypeScript.
- g4: className only, native date inputs, no inline style=, no new UI dependency; any CSS goes into the existing ui/src/styles/screens/leases.css.
- g5: typecheck, Vitest screen tests with invoke mocked, and build pass; the manual tauri:dev run is owed by the user.
- g6: the form uses the page's existing input handling so record_activity and the Locked return path keep working.
- g14: the prototype branch is not read or merged for this form.

<details><summary>Reference — full rubric</summary>

#### renew-visibility (minScore 8) — Renew appears only on Active rows without a Pending renewal

In LeaseRow's Active branch (the existing `lease.displayStatus === "Active"` block), a button labelled 'Renew lease N' appears when hasPendingRenewal is false, and a plain 'Renewal pending' note (no button) appears when it is true; no other status shows either. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- ui/src/screens/LeaseLifecyclePanels.test.tsx has a table-driven test over Draft, Signed, Active, Active holdover, Ended and Cancelled rows asserting getByRole('button', {name: 'Renew lease N'}) exists only for the two Active rows.
- A test with hasPendingRenewal true asserts the Renew button is absent and the text 'Renewal pending' is present in that row.
- Any styling for the note is a className rule in ui/src/styles/screens/leases.css; `grep -n 'style=' ui/src/screens/RenewForm.tsx ui/src/screens/LeasesScreen.tsx` prints nothing.

Failure examples:
- Renew is gated on `!lease.isHoldover`, hiding it for holdovers which the glossary says may be renewed.
- The note is rendered as a disabled button, so assistive tech announces a dead control and the 'button absent' test was weakened to 'button disabled'.

#### prefill-and-submit (minScore 8) — the panel prefills from Rust values and submits the edited terms

RenewForm prefills tenants, rent and deposit (via minorToInput), due day, and start/end strictly from row.renewalStart/row.renewalEnd, keeps the unit fixed in a dl.lease-summary, and on Save calls draft_renewal with { priorLeaseId: row.id, terms } where terms.unitId is the Predecessor's unit; success closes the panel and reloads the list through the existing submitPanel (which takes a thunk: `submitPanel(() => call(...), explain)`). Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- A test opens Renew on a lease() row with renewalStart '2027-06-01'/renewalEnd '2028-05-31' and asserts the date inputs show exactly those values, rent shows '4500.50' for currentRent 450050, and the row's tenants are checked.
- A test edits the end date and rent, saves, and asserts callsOf(call, 'draft_renewal')[0] equals { priorLeaseId: 4, terms: { unitId: 10, ..., rent: <edited minor units> } } and that list_leases was called a second time and the dialog is gone.
- LeasesScreen.tsx's Panel union has a `{ kind: "renew"; lease: LeaseRowDto }` member next to `{ kind: "changeRent"; lease: LeaseRowDto }`, and the renew SlideOver uses submitPanel with a thunk calling call("draft_renewal", ...).
- RenewForm.tsx contains no Date object construction, no `new Date(`, and no arithmetic on rent (grep).

Failure examples:
- Start/end fall back to `new Date()`-derived values when renewalStart is null, computing dates in the UI against guard g3.
- unitId is taken from a unit <select> that the landlord can change, so the panel can send RenewalOnDifferentUnit-triggering terms.
- Rent prefill uses formatMinor, producing '4500.50 ILS' which toMinorUnits rejects, so Save shows a validation error on an untouched form.

#### minor-to-input-roundtrip (minScore 8) — minorToInput formats digits only and round-trips

ui/src/screens/money.ts minorToInput(minor) returns plain text that toMinorUnits (regex /^(\d+)(?:\.(\d{1,2}))?$/) parses back to the same integer for every non-negative minor amount, including values under 100. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- A test asserts toMinorUnits(minorToInput(x)) === x for x in 0, 5, 50, 100, 450050 and a large safe integer.
- minorToInput(5) returns '0.05' and minorToInput(450050) returns '4500.50' (no currency code, no thousands separators).
- minorToInput contains no division or floating point (no `/ 100`, no toFixed); it slices digits like formatMinor does.

Failure examples:
- Implemented as (minor / 100).toFixed(2), which is float arithmetic in the UI (g3) and the test only checks 450050.
- minorToInput(5) returns '.05', which toMinorUnits rejects.

#### refusal-mapping (minScore 7) — every renewal refusal shows its own text in the panel

renewLeaseRefusal maps InvalidTransition, RenewalOnDifferentUnit, RenewalAlreadyPending, RenewalStartsInPast, UnknownUnit, UnknownTenant, InvalidTerm, NoTenants and InvalidDueDay to panel text via a Partial<Record<ErrorKind,string>> REFUSALS map, falling back to errorMessage like EndLeaseForm/ChangeRentForm. Scale: 10 = no reviewer could ask for more; 8 = competent, complete implementation; minScore is the acceptable bar.

Pass criteria:
- A test.each in LeaseLifecyclePanels.test.tsx rejects draft_renewal with each of the nine kinds and asserts the dialog's role=alert text equals the mapped string, with exactly one alert on screen and list_leases not re-called.
- An unmapped kind (e.g. Storage) shows the error's own message (fallback path tested once).
- The panel stays open with the landlord's edits intact after a refusal.

Failure examples:
- RenewalStartsInPast is missing from REFUSALS, so the user sees the server's raw message; the test.each list was copied from ChangeRentForm and omits the three new kinds.

Healer hint: Most likely failure is a prefill that recomputes or reformats values in the UI (formatMinor with currency, or a Date fallback) or Renew shown for holdovers incorrectly; fix by using minorToInput for amounts, row.renewalStart/renewalEnd verbatim for dates, and gating only on displayStatus === 'Active' && !hasPendingRenewal.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: h14 panel-state union and sibling forms | present. LeasesScreen.tsx has `type Panel = {kind:"draft"} \| {kind:"end";lease} \| {kind:"changeRent";lease}`, plus openPanel/closePanel/submitPanel(command, explain) and one `{panel?.kind === ... && <SlideOver>}` block per kind. EndLeaseForm.tsx and ChangeRentForm.tsx each export a component and a `xxxRefusal(failure)` mapper with their own REFUSALS map, and show unit and tenants in a `dl.lease-summary`. | ui/src/screens/LeasesScreen.tsx | Add `{kind:"renew"; lease: LeaseRowDto}` to Panel. Create RenewForm.tsx with renewLeaseRefusal, following the EndLeaseForm/ChangeRentForm pattern. Add a Renew button and the pending note to LeaseRow, inside the `displayStatus === "Active"` branch. |
| needs: LeaseLifecyclePanels.test.tsx and leaseFixture | present. The tests use fakeCall(lists, answers), callsOf and lease(overrides) from leaseFixture.ts, find dialogs by role and name ('End lease', 'Change rent'), and open panels from buttons labelled '<Action> lease N'. leaseFixture's lease() default has no renewalStart, renewalEnd or hasPendingRenewal. | ui/src/screens/LeaseLifecyclePanels.test.tsx | Add the three new fields to the lease() defaults in leaseFixture.ts (nulls and false), otherwise typecheck fails. Add the Renew panel tests to this file or a sibling, using the same helpers. |
| needs: lease_lifecycle_commands.rs harness | present. It provides unlocked_on(dir, today) with FixedClock, signed_lease(session,label,start,end) (fresh property, unit and tenant), activate(session) (re-unlock), and reload(session,id). It imports the *_in fns from commands::leases. | src-tauri/tests/lease_lifecycle_commands.rs | Add draft_renewal_in success tests here, reusing signed_lease plus activate to get an Active predecessor. Put the refusal-kind tests in src-tauri/tests/leasing_refusals.rs, which has the refusal(kind,msg) helper. |
| guard g2: command count | present. commands.rs asserts `declared.len() == 23` and checks build.rs COMMANDS, generate_handler! and capabilities (allow-<kebab>) against each other. The lease commands are listed in build.rs lines 18-23, lib.rs lines 51-56 and default.json lines 23-27. | src-tauri/tests/commands.rs | In one phase, add `draft_renewal` to build.rs, generate_handler!, `allow-draft-renewal` in capabilities/default.json and contract.ts COMMAND_ARG_KEYS/Commands, and change the assertion to 24. |
| guard g1: contract.test arg parsing | present. rustArgKeys regex-matches `pub (async )?fn <name>(` in any commands/*.rs, then reads params up to `) ->`, drops State<...> params and camelCases the rest. The async command and the `_in` fn must not share the exact command name. | ui/src/ipc/contract.test.ts | Declare `pub async fn draft_renewal(session: State<..>, prior_lease_id: u64, terms: LeaseTerms)` (or similar). COMMAND_ARG_KEYS.draft_renewal must equal the camelCased names, e.g. ["priorLeaseId","terms"]. Reusing LeaseTerms (it has unitId) fits the core RenewalOnDifferentUnit check. |
| guard g10: ErrorKind order and transition_refusal | present. ErrorKind ends with ...ActualEndBeforeTermStart, RetroactiveRentChange, RentChangeNotAfterLatest, RentCurrencyMismatch. leasing_refusal maps variants explicitly and sends `_` to a generic Domain message. transition_refusal has arms for sign, cancel, end and 'change the rent of'. There is no 'renew' arm yet. | src-tauri/src/error.rs | Append RenewalOnDifferentUnit and a pending-renewal kind (e.g. RenewalAlreadyPending) after RentCurrencyMismatch, with explicit leasing_refusal arms and id-free messages. Add a "renew" arm to transition_refusal. Mirror the new kinds at the end of ERROR_KINDS in contract.ts. |
| needs: Lease::draft_renewal signature | present. `pub fn draft_renewal(prior_id: LeaseId, new: NewLease) -> Result<Self, LeasingError>` calls build(new, Some(prior_id)). It has no status or unit check. build() enforces NoTenants and check_terms. | crates/rentbook-core/src/leasing/domain/lease.rs | Change it to `draft_renewal(prior: &Lease, new)`. It refuses with InvalidTransition{status, operation:"renew"} via self.require-like logic on prior (require/invalid are private methods on the instance, so call prior.require(LeaseStatus::Active,"renew") inside the impl) and refuses `new.unit_id != prior.unit_id()` with a new LeasingError::RenewalOnDifferentUnit. Decide whether NoTenants or the status check comes first: inv_l7_no_tenants_is_reported_before_... currently covers draft only. |
| needs: draft_renewal call sites (churn) | present. Lease::draft_renewal is called in: lease.rs (lines 451, 540, 689, 1064), overlap_policy.rs:71, lease_terms_query.rs:411, lease_activator.rs:139 (inv_l15 helper), use_cases.rs (40, 494), tests/lease_tenants.rs:43 (inv_l7_draft_renewal_refuses_a_lease_with_no_tenants), tests/lease_restore_properties.rs (130, 167) and rentbook-store/tests/lease_repository.rs:137. The use case draft_renewal is called in use_cases.rs tests (325, 382-386, 622). There are about 14 sites in 3 crates. | crates/rentbook-core/src/leasing/domain/lease.rs | Update every listed site in the same phase as the signature change, including the rentbook-store and core integration tests. Most helpers pass only an id today, so they need an Active prior Lease fixture on the same unit. Several (e.g. overlap_policy terms(id,start,end), lease_restore_properties) may build renewals on different units or from non-Active priors. |
| conflict: existing renewal tests use a non-Active or arbitrary prior | present. lease_tenants.rs inv_l7 and lease.rs:451 call draft_renewal(LeaseId::from_raw(7)/(1), ...) with no prior lease. The use_cases test 'drafting_a_renewal_twice_or_for_an_unknown_lease_is_rejected' expects a second draft_renewal of id(1) to fail with LeaseAlreadyExists(id(2)), because NewLease carries a fixed id. | crates/rentbook-core/src/leasing/application/use_cases.rs | Rewrite that test: with the one-pending rule, a second renewal with a fresh id should now fail with the new pending-renewal error, not only LeaseAlreadyExists. Keep the INV-L7 name for the no-tenants renewal test (INV-L7 is the no-tenants invariant), and pass an Active prior. |
| needs: draft_lease checks to mirror | present. use_cases::draft_lease(leases: &mut dyn LeaseRepository, units: &dyn UnitLookup, tenants: &dyn TenantRepository, new) checks units.unit_exists, then tenants.get(id).is_none() for each tenant, then inserts. The Tauri draft_lease_in calls `tx.lease_drafting()` -> (leases, properties, tenants) and wraps properties in RepositoryUnitLookup. The draft_renewal use case currently takes only `leases` and calls load(leases, prior_id) (LeaseNotFound if missing). A doc comment says to add the checks once a command exists. | crates/rentbook-core/src/leasing/application/use_cases.rs | Give use_cases::draft_renewal the signature (leases, units: &dyn UnitLookup, tenants: &dyn TenantRepository, prior_id, new). Order: load prior, run the unknown-unit and unknown-tenant checks, call Lease::draft_renewal(&prior,new), run the pending check, insert. Remove the stale doc comment. draft_renewal_in mirrors draft_lease_in, using tx.lease_drafting() and LeaseRepository::next_id. |
| needs: LeaseRepository access for the one-pending check | present. The LeaseRepository trait has get, insert, save, remove, leases_on_unit(unit_id) and all(). The SQLite impl reads in the same transaction, so staged rows are visible (lease_activator already relies on this for leases_on_unit). The InMemoryUnitOfWork also implements lease_drafting. | crates/rentbook-core/src/leasing/application/ports.rs | Use leases.leases_on_unit(prior.unit_id()) and filter on renewed_from_id()==Some(prior_id) and status Draft or Signed. No port change is needed. |
| needs: INV id availability | present. inv_l10 through inv_l15 are used (overview.rs, lease_activator.rs). INV-L16 and INV-L17 do not appear anywhere. decisions.md h14 records 'next free leasing id is INV-L16'. | docs/roadmaps/rentbook/decisions.md | Name the Active and same-unit tests inv_l16_ and the one-pending tests inv_l17_. Record both in decisions.md. |
| needs: INV-L15 renewal-predecessor exception | present. unit_is_occupied_by_another_lease skips `Some(other.id()) == lease.renewed_from_id()`. active_predecessor ends the predecessor through end_for_renewal (Active only, NotARenewalOf check) with actual_end = renewal start - 1 day. Test inv_l15_a_renewal_is_not_blocked_by_its_own_active_predecessor uses the helper at line 139, which calls Lease::draft_renewal(id(1), terms(2, UNIT, ...)). | crates/rentbook-core/src/leasing/application/lease_activator.rs | Only the helper at line 139 needs to pass &first_year(). It is the same unit, so it stays valid. Do not touch the activation logic. |
| needs: renewal starting today activates | present. Lease::activate makes the lease Active when Signed and today >= term.start(). Activation runs only at unlock via activate_due_leases. end_for_renewal uses previous_day(), so a renewal starting today ends its predecessor yesterday, which is fine. | crates/rentbook-core/src/leasing/domain/lease.rs | A renewal starting today stays Signed until the next unlock (ADR 0002). Test it in lease_lifecycle_commands.rs with draft, sign, then activate(session). |
| needs: Cancel/Discard of a Draft | present. Lease::cancel requires Signed and today < start, so a Draft cannot be cancelled. A core use case discard_lease exists (Draft only, removes the row), but no Tauri command exposes it (not in build.rs or lib.rs). | crates/rentbook-core/src/leasing/application/use_cases.rs | A mistaken Draft renewal blocks Renew with no way out in the UI, which confirms the risk. Discard stays out of scope, but the plan should note that core discard_lease already exists if the user wants a cheap follow-up. |
| needs: lease_row / list_leases_in for the new DTO fields | present. list_leases_in calls session.with_store(\|store, today\|...), loads tx.parts().0.all(), sorts by id and maps lease_row(lease, today). today comes from session.date_clock (LocalDateClock over chrono, or FixedClock in tests). LeaseRowDto is serde camelCase and ends with is_holdover. | src-tauri/src/commands/leases.rs | Change lease_row to take (&Lease, &[Lease], today), or precompute a set of prior ids with pending renewals. Add renewal_start: Option<String>, renewal_end: Option<String> and has_pending_renewal: bool (Some only for Active). Update the LeaseRowDto TS interface in contract.ts. |
| needs: date arithmetic helpers | missing. rentbook-core shared/date_range.rs has only new, start, end, overlaps and contains, with no add-year helper. time 0.3.55 offers Date::next_day()/previous_day() (Option) and Date::replace_year(y), which returns Err for Feb 29 in a non-leap year. iso_date and parse_date are private in commands/leases.rs. | crates/rentbook-core/src/shared/date_range.rs | Add a pure core function, e.g. leasing::domain renewal_term(prior_term_end, today) -> Option<DateRange>: start = max(end.next_day(), today), end = start.replace_year(y+1) with Feb 29 clamped to Feb 28, then previous_day(). Unit-test Feb 29 and year-end. Keep it in core (no new deps), not in the UI. |
| guard g9: time dependency not pinned in core | present (guard gap). rentbook-core/Cargo.toml declares `time = { version = "0.3" }` in both deps and dev-deps (not `=0.3.55`), while rentbook-store and src-tauri pin =0.3.55. Cargo.lock resolves 0.3.55. | crates/rentbook-core/Cargo.toml | Add no new dependency. If the plan touches core Cargo.toml, pinning to =0.3.55 would satisfy g9; otherwise leave it. The guards file does not record this gap. |
| guard g11: core deps | present. rentbook-core uses only thiserror and time. chrono lives only in src-tauri/src/clock.rs. | src-tauri/src/clock.rs | Write renewal date math in core with time only. The Tauri layer passes the today that with_store already provides. Do not call chrono in leases.rs. |
| needs: DraftForm reuse for RenewForm | partial. DraftForm is a private (non-exported) function inside LeasesScreen.tsx with inline tenant-checkbox fieldset, rent/deposit text inputs (toMinorUnits), date inputs and due-day number input. There is no shared TenantPicker or MoneyInput component. | ui/src/screens/LeasesScreen.tsx | Either extract the tenant fieldset into a small shared component or duplicate it in RenewForm.tsx. Submit a LeaseTerms with the fixed unitId. Use only native inputs and classes (g4). |
| needs: minor-units to input-text prefill | missing. money.ts has formatMinor(minor,currency), which appends the currency code (e.g. '4500.50 ILS'), and toMinorUnits(text). It has no helper that renders minor units as a plain editable amount for an input value. | ui/src/screens/money.ts | Prefilling rent and deposit inputs needs a string form. Either add a pure formatting helper (e.g. minorToInput) that does digit formatting only, no arithmetic on balances, or have Rust send preformatted strings. Decide explicitly against g3. |
| guard g3: UI computes nothing | present. The LeasesScreen row status uses lease.isHoldover from Rust, and the Change rent panel shows currentRent from the DTO. | ui/src/screens/LeasesScreen.tsx | RenewForm must prefill start and end only from the row's renewalStart and renewalEnd. Show Renew only when displayStatus==='Active' && !hasPendingRenewal, and show the note otherwise. Add no date math in TS. |
| guard g4: CSP | present. Existing forms use className only (slide-over-form, span2, lease-summary, leases-form-actions) and native type=date inputs. | ui/src/screens/EndLeaseForm.tsx | Add no style= attribute and no new UI dependency. Any CSS for the pending note goes in the existing stylesheet. |
| guard g12: INV tests with invented data | present. Tests use invented names ('Invented St', 'Dana Levi', 'invented-correct-horse'). | crates/rentbook-core/tests/lease_tenants.rs | Use invented fixtures for the inv_l16 and inv_l17 core tests and the TempDir command tests. |
| conflict: LeasesScreen generic InvalidTransition text | present. The page-level REFUSALS maps InvalidTransition to 'Only a draft lease can be signed, and only a signed lease that has not started yet can be cancelled.' Each panel has its own mapper. | ui/src/screens/LeasesScreen.tsx | RenewForm needs its own renewLeaseRefusal map: InvalidTransition (only an active lease can be renewed), RenewalOnDifferentUnit, the pending kind, UnknownUnit/UnknownTenant, InvalidTerm, NoTenants and InvalidDueDay. Do not reuse refusalText. |
| needs: draft_renewal_in id assignment | present. draft_lease_in parses the dates outside the store (parse_term), builds Money in the installation currency, and inside on_leases takes LeaseRepository::next_id(tx), builds NewLease, then calls tx.lease_drafting(). It returns id.raw(). | src-tauri/src/commands/leases.rs | Have draft_renewal_in(session, prior_lease_id: u64, terms: LeaseTerms) -> Result<u64, CommandError> reuse parse_term, the money closure and next_id. Factor the NewLease building out of draft_lease_in to avoid duplication. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in | Phases |
|---|---|---|---|---|
| g1 | contract.ts must mirror Rust: COMMAND_ARG_KEYS equals the generate_handler! list and pub fn arg names in commands/*.rs, ERROR_KINDS equals ErrorKind order, currencies and countries match Rust. | on npm test | ui/src/ipc/contract.test.ts | P3, P4 |
| g2 | Every Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities; commands.rs:671 asserts declared.len() == 23 today. | on cargo test --workspace | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | P3, P4 |
| g3 | UI never computes balances, dates, rent or keys (displays what Rust returns); no Tauri plugins; capabilities minimal. | always | docs/adr/0001-tauri-rust-core.md; decisions.md | P3, P4, P5 |
| g4 | Strict CSP (default-src 'self'): no <style> tags or inline style= strings, no remote fonts/icons/URLs. | always | src-tauri/tauri.conf.json | P3, P4, P5 |
| g5 | npm run typecheck, npm test and npm run build pass; React screen tests with invoke mocked; no WebDriver; one manual tauri:dev run. | always | ui/package.json; decisions.md (h9) | P3, P4, P5 |
| g6 | Auto-lock after 15 min; real input calls record_activity; a Locked error returns to Unlock. | always | spec §9, §12; ui/src/activity.ts; ui/src/App.tsx | P3, P4, P5 |
| g7 | cargo build, test, clippy -D warnings and fmt --check pass. | always | vision.md; earlier roadmaps | P1, P2, P3, P4 |
| g8 | Leases never end automatically; ending is an explicit user action or renewal activation; no expire job. | always | docs/adr/0002-leases-never-end-automatically.md | P1 |
| g9 | External dependencies pinned to exact versions. | always | Cargo.toml files; ui/package.json | P1 |
| g10 | New refusal ErrorKinds appended per screen when first used, with id-free messages; ERROR_KINDS in contract.ts must follow. | always | decisions.md (h10) | P3, P4 |
| g11 | #![forbid(unsafe_code)] in every crate; rentbook-core deps only thiserror and time; only rentbook-store touches SQL. | always | crates/*/src/lib.rs; src-tauri/src/lib.rs; decisions.md h1/h6 | P1, P2, P3, P4 |
| g12 | Every new invariant gets a unit test named with its INV id (next free leasing id INV-L16); invented fixture data only. | always | decisions.md h1, h14 | P1, P2, P3 |
| g13 | No push unless the user asks; commits titled 'Horizon NN — <title> (Rentbook ...)'. | always | decisions.md h2; git log | all (repo-wide) |
| g14 | Prototype branch prototype/ui-shell-variants is read with git show only; never merged. | always | decisions.md h11-h12 | P3, P4, P5 |

## Out of Scope

- Discarding or deleting Draft leases or renewals: discard stays deferred (user-confirmed). The row shows a note instead.
- Signing, cancelling or activating a renewal through new UI: the existing Sign/Cancel actions and unlock-time activate_due_leases already cover this.
- Any change to activation, the Renewed end reason, or the INV-L15 skip rule: these were built in h14, and only renewal activation may end a lease as Renewed.
- Editing an existing lease's terms (edit-lease): deferred beyond h15 by the brief.
- Overview deep-links or Overview changes for pending renewals: deferred beyond h15. The Overview already counts holdover as Active.
- Copying the predecessor's rent schedule history or deposit/ledger balances into the renewal: a renewal is a new lease with fresh terms, and billing transfer is not specified.
- Draft-time overlap checks against other Signed leases: the sign-time LeaseOverlapPolicy stays the only overlap rule.
- Automatic renewal or expiry reminders: ADR 0002 says leases never end or renew automatically.
- Manual tauri:dev verification: owed by the user, not executed by the plan.
- Pushing to origin: no phase pushes unless the user asks (h2 decision).
- Expose discard of a Draft renewal (core discard_lease already exists) - gate 1 (asked for): user explicitly kept discard out of scope; a mistaken Draft renewal blocks Renew until it ships, noted as a cheap follow-up.
- Pin rentbook-core's time dependency to =0.3.55 - gate 1/2: not asked for and blocks no phase; no phase touches core Cargo.toml, so the existing g9 gap stays as recorded in discovery.
- Extract a shared tenant-picker component from DraftForm for RenewForm - gate 3 (speculative abstraction): two call sites only; RenewForm duplicates the small fieldset instead.
- Draft-time overlap check against other Signed leases - gate 1: out of scope by the user; sign-time LeaseOverlapPolicy stays the only overlap rule (the no-past-start rule is in scope, INV-L18).
- Overview changes or deep-links for Pending renewals - gate 1: out of scope by the user.
- Immediate activation of a renewal that starts today on signing - gate 1: ADR 0002 keeps activation at unlock; not asked for.

## Success Criteria

- Done and correct means: (1) rentbook-core: Lease::draft_renewal (or the draft_renewal use case where repository access is needed) refuses a predecessor that is not Active with InvalidTransition { operation: "renew" }, refuses a different unit with a new LeasingError::RenewalOnDifferentUnit, refuses a second pending (Draft or Signed) renewal of the same predecessor with LeasingError::RenewalAlreadyPending, and refuses a renewal start before today with LeasingError::RenewalStartsInPast. The draft_renewal use case runs the same UnknownUnit/UnknownTenant checks as draft_lease (UnitLookup + TenantRepository) inside the one unit of work, and still enforces at least one tenant. Unit tests named inv_l16_… (Active and same unit; drafting from Draft, Signed, Ended or Cancelled is refused) inv_l17_… (one pending renewal) and inv_l18_… (no past start) pass with invented data. Existing draft_renewal, overlap_policy, lease_terms_query and lease_activator test helpers are updated, and the inv_l15 renewal-predecessor activation tests still pass. (2) src-tauri: draft_renewal_in plus the async draft_renewal command are listed identically in build.rs COMMANDS, generate_handler!, capabilities/default.json and contract.ts. The count assertion goes 23 -> 24. New ErrorKinds RenewalOnDifferentUnit, RenewalAlreadyPending and RenewalStartsInPast are appended at the end of ErrorKind with id-free messages, and transition_refusal has a 'renew' arm. LeaseRowDto gains Rust-computed renewalStart (the later of term end + 1 day and the app's local today), renewalEnd (renewalStart + 1 year - 1 day) and hasPendingRenewal (true when a Draft or Signed lease has renewed_from_id equal to this row). Success, not-Active, different-unit, unknown-unit/tenant and second-pending and past-start refusal tests pass over TempDir. (3) UI: Active rows (holdover included) with hasPendingRenewal false offer Renew, which opens the Leases page-owned SlideOver with RenewForm. Tenants, rent, due day, deposit, start and end are prefilled from the row and the Rust-computed renewal dates, and all are editable. The unit is shown fixed. Save calls draft_renewal; success closes the panel and reloads the list; refusals show as mapped text in the panel. Rows with a pending renewal show a plain 'Renewal pending' note instead of Renew. The UI does no date, rent or balance arithmetic. contract.ts, leaseFixture and the Vitest screen tests (invoke mocked) are updated. (4) cargo test --workspace, cargo clippy --workspace --all-targets -D warnings, cargo fmt --check, and ui npm run typecheck/test/build all pass. One manual tauri:dev run is owed by the user.
- Add renewal drafting rule and renewal term suggestion: `cargo test -p rentbook-core -p rentbook-store` passes, including the new inv_l16_ tests in lease.rs and the suggested_renewal_term tests (Feb 29 and year-end cases), with Lease::draft_renewal taking `&Lease` at every call site.
- Refuse second pending or past-dated renewals: `cargo test -p rentbook-core` passes, including the new inv_l17_ (one pending renewal) and inv_l18_ (no past start) tests and the unknown-unit/unknown-tenant renewal tests in use_cases.rs.
- Add Tauri command that drafts a renewal: `cargo test -p rentbook-app` (the src-tauri crate) passes with tests/commands.rs asserting 24 commands and the new draft_renewal success and refusal tests green, and `cd ui && npm test` passes contract.test.ts.
- Add renewal prefill fields to lease rows: `cargo test -p rentbook-app` passes the new lease-row tests in lease_lifecycle_commands.rs (Active, holdover, non-Active and pending-renewal rows), and `cd ui && npm run typecheck` passes with the extended LeaseRowDto.
- Add Renew panel to the Leases page: `cd ui && npm run typecheck && npm test && npm run build` passes, with the new Renew panel tests in LeaseLifecyclePanels.test.tsx green.

## Alignment Preview

The user accepted the first preview (0 redirects). Concerns raised and how they were resolved:
- A renewal starting Feb 29 would be suggested to end Feb 27 of the next year, a day short. → fixed — a Feb 29 start is suggested to end Feb 28 of the next year
- An edited start date in the past or before the current lease ends lets activation backdate the current lease's end. → resolved by the user — the core refuses a renewal start before today (INV-L18)
- A mistaken Draft renewal blocks Renew for good until discard ships. → accepted by the user — discard stays deferred; rows show 'Renewal pending'
- The row note says 'Renewal drafted' even when the renewal is signed. → fixed — the note reads 'Renewal pending' for drafted and signed renewals

## Quality Gate

- Path: started Lite, upgraded to Full when Stage 3 returned 5 phases.
- Critic (one pass): 0 blockers, 1 major, 9 minors. No blocker screening or verification call was needed.
- Major fixed directly (success-coverage): stale out-of-scope and risk text still called the no-past-start rule unconfirmed, and the success definition named 2 new error kinds instead of 3. All of it now matches phase 2 and phase 3.
- Minor fixed (grounded-in-discovery): phase 5's `submitPanel` call now uses the thunk form the code takes.
- Accepted debt (minor): phase 1 bundles the renewal rule with the small date-suggestion function (score 7). The INV-L16..L18 decisions lines are written at plan output.
- Verdict: passed after direct fixes.

## Cost

Agent calls: 8 against a Full budget of 9–11 (memory brief, Stage 1, Discovery, Stage 3, preview concerns, Stage 3.5, Stage 4, critic). No healer call was needed and no patch calls were made. The budget held; it stayed within the Lite budget (6–8) too.

## Full analysis

Domain shape: **business** — The work models a lease-lifecycle rule a landlord recognises: who may renew which lease, on which unit, how many pending renewals, and what dates are suggested. The Tauri and React layers only carry it.

| Term | Meaning |
|---|---|
| Renewal | A new Draft lease drafted from an Active predecessor on the same unit and linked by renewed_from_id. On activation it ends the predecessor as Renewed the day before it starts. |
| Predecessor | The Active lease (holdover included) that a renewal is drafted from; its unit is fixed for the renewal. |
| Pending renewal | A renewal of a predecessor that is still Draft or Signed; at most one may exist per predecessor. |
| Holdover | An Active lease past its term end that nobody has ended; it may still be renewed, starting today. |
| Renewal start / renewal end | Rust-suggested dates for the renewal: the later of term end + 1 day and today, then start + 1 year - 1 day. The landlord may edit both. |
| Renew panel | The Leases page-owned slide-over form, prefilled from the predecessor row, that saves a Draft renewal via draft_renewal. |
| hasPendingRenewal | A Rust-computed lease-row flag that hides Renew and shows a 'renewal drafted/signed' note instead. |
| Activation | The unlock-time activate_due_leases run that turns a started Signed renewal Active and ends its predecessor as Renewed. |
| Leasing | The bounded context in rentbook-core (and its Tauri commands and Leases page) that owns leases, renewals and their lifecycle. |

**Assumptions**
- confirmed: renewing an overdue (holdover, Active past its term end) lease is allowed. Rust suggests the renewal start as the later of term end + 1 day and today, so nothing is backdated. Once the renewal activates, the predecessor ends Renewed the day before.
- confirmed: Rust suggests the renewal term end as start + 1 year - 1 day; the landlord may edit it in the form; the UI does no date arithmetic.
- confirmed: 'at most one pending (Draft or Signed) renewal per lease' is a core rule with its own refusal (new LeasingError + ErrorKind, INV-named test), on top of the Rust-computed hasPendingRenewal flag that hides Renew.
- confirmed: the Renew form prefills tenants, rent, due day, deposit and the dates from the current lease, and all of them are editable. The unit is fixed to the predecessor's unit.
- confirmed: discarding Draft renewals stays deferred. When a pending renewal exists, the predecessor's row shows a plain note that a renewal is drafted/signed instead of the Renew action.
- confirmed: renewals only from an Active lease on the same unit (domain rule, INV test). The next free leasing INV id is INV-L16 (INV-L7 is taken). The deferred draft's inv_l7_ name is replaced.
- confirmed: the draft_renewal use case adds the same unit/tenant existence checks as draft_lease.
- confirmed: command count goes 23 -> 24 across build.rs, generate_handler!, capabilities and contract.ts. New ErrorKinds are appended with id-free messages. The UI displays only Rust-computed values.
- The one-pending-renewal rule needs a repository view of other leases, so it lives in the draft_renewal use case (application layer, via LeaseRepository leases_on_unit/all inside the unit of work). The Active and same-unit checks live in Lease::draft_renewal, which takes the prior Lease. The pending-renewal rule gets the next free INV id after INV-L16 (INV-L17), unless the plan folds it under INV-L16.
- A pending renewal is any lease with renewed_from_id = predecessor and status Draft or Signed. An Active renewal implies its predecessor is already Ended (Renewed), so the predecessor is no longer renewable anyway. Cancelled renewals do not count as pending.
- hasPendingRenewal is computed from the lease list already loaded in list_leases_in. renewalStart and renewalEnd are computed in Rust using the chrono-based app local date (h10 decision). Dates use time arithmetic, with Feb 29 clamped by a defined rule (e.g. to Feb 28).
- renewalStart, renewalEnd and hasPendingRenewal are meaningful only on Active rows. Other rows may carry them as null, or ignore them.
- A drafted renewal is a normal Draft lease. It is signed with the existing Sign action and activated only by activate_due_leases on unlock (ADR 0002). draft_renewal never ends or changes the predecessor.
- The rent prefill is the row's currentRent, which comes from Lease::rent_on(today). The renewal starts its own rent schedule with that amount; the predecessor's schedule history is not copied.
- The h14 shapes are in place: the panel-state union in LeasesScreen.tsx, the EndLeaseForm/ChangeRentForm sibling pattern, lease_lifecycle_commands.rs, the count of 23 in commands.rs, and the INV-L15 renewal-predecessor exception in activation.
- No new start-date rule beyond the existing ones (start before end, sign-time LeaseOverlapPolicy). If the landlord edits the start, existing core validation decides.
- confirmed: a renewal start date before today is refused by the core (LeasingError::RenewalStartsInPast, INV-L18), so an edited start can never backdate the Predecessor's end; next free leasing INV id becomes INV-L19.
- confirmed (preview): a Feb 29 renewal start is suggested to end Feb 28 of the next year.
- confirmed (preview): rows with a Pending renewal show the neutral note 'Renewal pending' (drafted or signed).
- confirmed (preview): Active/same-unit checks on Lease::draft_renewal; pending and past-start checks in the use case; Cancelled renewals are not pending; rent/deposit prefilled via a formatting-only helper; tenant fieldset duplicated, not shared; a renewal starting today activates at the next unlock; rent prefill is today's rent, history not copied.

**Risks**
- Feb 29 edge: start + 1 year - 1 day is undefined for a Feb 29 start without an explicit clamp. A naive time arithmetic call can panic or error. This needs a defined rule and a test.
- The one-pending-renewal check must read staged leases inside the unit of work. Otherwise two quick drafts, or a stale list, slip past it. hasPendingRenewal alone is only a UI gate.
- Changing Lease::draft_renewal to take the prior Lease touches many call sites: lease.rs tests, overlap_policy, lease_terms_query, lease_activator helpers, and the inv_l15 tests. A careless edit could weaken the INV-L15 renewal-predecessor exception, so renewals stop activating.
- If the landlord edits the start before the Predecessor's term end (but not before today), the renewal overlaps its Predecessor until activation ends it the day before; a start before today is refused by the core (INV-L18), so nothing is backdated.
- A renewal that starts today stays Signed until the next unlock, because activation runs only on unlock. The landlord may expect it to become Active right away after signing.
- Undiscardable Drafts: a mistaken Draft renewal blocks Renew for that lease, both through the core rule and the hidden action, until discard ships. Cancel works only for a Signed lease before its start; whether Cancel applies to a Draft must be checked. The landlord may get stuck.
- Four registration lists plus contract.ts ERROR_KINDS order must change together (guards g1/g2). New ErrorKinds that are not mapped fall into the redacted Domain catch-all, and the panel then shows generic text.
- The UI could slip into computing dates (e.g. a default end) or rent, which guard g3 forbids. Every prefill must come from DTO fields.
- Strict CSP (g4): native date inputs only, no inline styles, no new UI dependency for the form.
- A renewal overlapping another Signed lease on the unit is refused only at sign time by LeaseOverlapPolicy, not at draft time. The landlord may draft successfully and then fail at Sign.
- vision.md has drifted toward the longer-term app goal. This horizon follows the h14 horizon-order decision, not the horizon-1 rule-only objective.
- The Renew panel fixes the unit, but draft_renewal still accepts a unitId argument. RenewalOnDifferentUnit must be enforced in core, not only in the UI.
