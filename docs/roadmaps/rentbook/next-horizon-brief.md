# Next-horizon brief — for horizon 15 (Renew action)

Written by horizon 14's PLAN run (Stage 3.5). Horizon 14 = activation skip-and-report + End lease + Change rent. Deferred to here: renewal-drafting-rules, draft-renewal-command, renew-panel (full phase drafts in horizon-14 roadmap.md, "Deferred").

Already user-confirmed: renewals only from an Active lease on the same unit; Renew hidden once a Draft/Signed renewal exists (Rust-computed hasPendingRenewal).

## Unknowns
- Holdover renewal start: term end + 1 day is already past, so the renewal activates on the next unlock and the predecessor's Renewed end is backdated. Is that intended?
- Which Renew fields are prefilled (tenants, rent, due day, deposit) and which are editable?
- Where does the renewal's term end come from — a Rust-supplied suggestion or typed with no prefill (UI does no date arithmetic)?
- Is "one pending renewal per lease" only a UI gate, or a core rule?
- What does the landlord see when an undiscardable Draft renewal blocks Renew (discard deferred since h10)?
- Did h14 land the panel-state union, LeaseLifecyclePanels.test.tsx, lease_lifecycle_commands.rs, command count 23, and the renewal-predecessor exception in activation?

## Research
- Re-read h14 verify results and current LeasesScreen.tsx (panel-state union, per-panel refusal maps, sibling forms).
- list_leases_in / lease_row in src-tauri/src/commands/leases.rs: can hasPendingRenewal come from the already-loaded lease list?
- lease.rs:59-80 and tests; use_cases.rs renewal test; lease_activator.rs helpers — call-site churn if Lease::draft_renewal takes the prior Lease.
- overlap_policy.rs:11-40 — sign-time behaviour for renewals overlapping the predecessor or another Signed lease (LeaseOverlap refusal text).
- error.rs kinds appended in h14 — where RenewalOnDifferentUnit goes; whether UnknownUnit/UnknownTenant already map id-free.

## Decisions needed
- Renewal start for a holdover lease, and whether renewing a holdover is allowed.
- Renewal term end: Rust suggestion or landlord-entered.
- Which terms are editable in the Renew panel vs carried over.
- At-most-one pending renewal: core rule (INV test + ErrorKind) or UI-only.
- Active/same-unit checks in Lease::draft_renewal (taking the prior Lease) or in the use case.

## Artifacts to inspect
crates/rentbook-core/src/leasing/domain/{lease.rs,errors.rs,overlap_policy.rs}; crates/rentbook-core/src/leasing/application/{use_cases.rs,lease_activator.rs}; src-tauri/src/commands/leases.rs; src-tauri/src/error.rs; src-tauri/{build.rs,src/lib.rs,capabilities/default.json}; src-tauri/tests/{commands.rs,leasing_refusals.rs}; ui/src/ipc/{contract.ts,contract.test.ts}; ui/src/screens/{LeasesScreen.tsx,LeasesScreen.test.tsx,SlideOver.tsx}; docs/adr/0002-leases-never-end-automatically.md.

## Recommended scope
Deliver only the Renew action end to end in the three deferred slices: core renewal drafting rules (INV test), the draft_renewal command (23 -> 24) with Rust-computed renewalStart and hasPendingRenewal, and the Renew slide-over panel on h14's panel state. Settle the holdover start, term-end prefill, editable fields and core-vs-UI pending-renewal decisions first — they change the DTO and domain tests. Keep discard, Overview deep-links and edit-lease deferred. If h14's shapes drifted, repair with a small replan rather than widening the horizon. Same shape as h14, so `plan --like 14` may fit.
