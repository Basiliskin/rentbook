# Next-horizon brief — for horizon 16

Written by horizon 15's PLAN run (Stage 3.5). Horizon 15 = Renew action (renewal rules INV-L16..L18, draft_renewal command, lease-row renewal fields, Renew panel).

## Unknowns
- Once a Draft renewal exists and discard has no command, how does a landlord who made a mistake get Renew back? Can they get it back at all, apart from signing the renewal and then cancelling it before its start (which INV-L18 now makes possible only for a future start)?
- Does the SQLite LeaseRepository::remove of a Draft lease delete its tenant and rent-schedule rows cleanly inside one transaction? The horizon-6 blocker about staged remove followed by get was never marked resolved. Is the row also safe to remove when it is a renewal (renewed_from_id set) and nothing points to it?
- Does transition_refusal in src-tauri/src/error.rs have a 'discard' arm? Would a discard command's InvalidTransition fall into the generic message?
- Do the h15 Renew flow and the h11-h14 flows (needs-review, Overview figures and Open buttons, End lease, Change rent, unlock skip warning, Renew panel, Renewal pending note) actually work in tauri:dev against a real vault? None of these manual checks has been reported as done.
- When a Signed renewal is refused at Sign by LeaseOverlapPolicy, or stays Signed past its start until the next unlock, is the landlord confused in practice, or is it acceptable? This was not observed, only reasoned about.
- Should an Overview 'Open' deep-link only switch pages and open the matching lease/panel, or also scroll to and highlight the record? And which attention item kinds need a target id? The horizon-12 blocker remains unanswered.
- Which lease fields would edit-lease change (Draft terms only? tenants? due day on Active?), and how would that interact with RentSchedule's no-retroactive-change rule and the new renewal rules?

## Research
- Read use_cases::discard_lease and Lease::can_discard, then run the SQLite lease_repository remove path (rentbook-store tests) to confirm that a Draft with tenants and a schedule is removed with no orphan rows.
- Check src-tauri/src/error.rs transition_refusal and leasing_refusal for a 'discard' arm, and check the four registration lists (build.rs, lib.rs generate_handler!, capabilities/default.json, contract.ts) for the post-h15 count (expected 24).
- After h15 lands, re-read LeasesScreen.tsx (Panel union, LeaseRow Draft branch, hasPendingRenewal note) to see where a Discard action for Draft rows (renewal or not) would sit.
- Read OverviewScreen.tsx (onNavigate(item.opens) at ~line 147) and the Overview summary DTO in src-tauri to see whether attention items carry a lease/property id usable for a deep-link.
- Re-read docs/roadmaps/rentbook/blockers.md and ask the user for the results of the owed tauri:dev runs (h11, h12, h13, h14, h15) before planning more UI on top of them.
- Check that h15's decisions.md entries recorded INV-L16/L17/L18 and that the next free leasing id is INV-L19.

## Decisions needed
- Whether the next horizon exposes discard_lease as a Tauri command (and a Discard action on Draft rows, renewals included), or keeps it deferred again.
- Whether a discard needs a confirm step, given the h13 decision that panels close without a confirm prompt.
- Whether the next horizon takes Overview deep-links, edit-lease, or neither, and in what order relative to discard.
- Whether to pin rentbook-core's time dependency to =0.3.55 (g9 gap) in a horizon that touches core Cargo.toml anyway, or record it as an accepted gap.
- Whether the next horizon is gated on the user first reporting the owed tauri:dev runs, so UI work does not pile up unverified.

## Artifacts to inspect
crates/rentbook-core/src/leasing/application/use_cases.rs, crates/rentbook-core/src/leasing/domain/lease.rs, crates/rentbook-core/src/leasing/application/ports.rs, crates/rentbook-store/tests/lease_repository.rs, src-tauri/src/commands/leases.rs, src-tauri/src/error.rs, src-tauri/build.rs, src-tauri/src/lib.rs, src-tauri/capabilities/default.json, src-tauri/tests/commands.rs, ui/src/ipc/contract.ts, ui/src/screens/LeasesScreen.tsx, ui/src/screens/OverviewScreen.tsx, crates/rentbook-core/Cargo.toml, docs/roadmaps/rentbook/blockers.md

## Recommended scope
Keep horizon 16 small, and start by asking the user for the results of the owed tauri:dev checks (h11-h15). If those turn up defects, fixing them comes first. The natural follow-up is Draft discard: a discard_lease command (count 24 -> 25, 'discard' refusal arm, Discard action on Draft rows including pending renewals). It works over the existing core use case and fixes the stuck-renewal path h15 created, so it fits in about 2-3 phases once the remove path is confirmed clean in SQLite. Hold off on Overview deep-links and edit-lease until the user has chosen between them and settled their scope (the deep-link target ids and which fields edit-lease may change). Only pin the core time dependency if that horizon touches core Cargo.toml anyway.
