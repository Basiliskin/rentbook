# Planning Brief — next horizon (13: slide-over panel and page restyles)

Prepared 2026-12-09 by horizon 12's PLAN run. A scope hint, not a phase list.

## Unknowns

- Did horizon 12 land as planned? Specifically: do ShellScreen, Sidebar and PageHeader exist, with page state held locally and an onNavigate(page) prop? Were OverviewScreen, tokens.css and shell.css added, and was HomeScreen deleted? If any names or props differ from the h12 plan, the panel and header-action phases have to hook in differently.
- Did h12 move formatMinor, unitName and tenantNames out of LeasesScreen into a shared module such as ui/src/screens/money.ts? The Properties cards (rent per unit, tenant names) and the Leases table both need them, and leaving a copy in each screen would duplicate them.
- When an Overview attention item's 'Open' button goes to Properties or Leases, should it only switch pages, as h12 does, or should it also scroll to or open the matching record (for example open 'Fix address' in the panel for an addressNeedsReview property)? Nobody has decided whether the panel can be opened from outside the page that owns it.
- After a successful save in the panel, what reloads? Does only the owning page re-fetch its list_* data, or must the Overview summary be refreshed too? Today each screen loads its own lists on mount.
- Does the h10 DraftForm, with its unit select and several tenant checkboxes, fit and stay usable inside a narrow right-hand panel, or does it need a layout change? The h12 analysis flagged this as a risk, and nobody has checked it.
- Which existing ErrorKinds can come back from the forms the panel hosts (add_property, edit_property, add_unit, edit_unit, add_tenant, edit_tenant, draft_lease), and does each screen today show them through its own error state? That state now has to render inside the panel rather than on the page.
- Is the open h10 activation blocker (the whole batch fails on one_active_lease_per_unit) still open by horizon 13? If it is, the unit pill and the Leases chips will show Signed leases that are past their start date, and the activationWarning must stay visible in the shell.

## Research before planning

- Read the horizon-12 roadmap and status files under docs/roadmaps/rentbook/horizons/ (whatever h12 was saved as), plus state.md, decisions.md and blockers.md, to confirm what h12 built and what it left open.
- Read ui/src/screens/PropertiesScreen.tsx (its Editing union and inline AddressForm/UnitForm rendering), TenantsScreen.tsx (TenantForm at about line 123) and LeasesScreen.tsx (DraftForm at about line 222, and formatMinor/unitName/tenantNames at lines 50-66). That shows how much state each form owns before it moves into a panel.
- Count every test case in PropertiesScreen.test.tsx (306 lines), TenantsScreen.test.tsx (148) and LeasesScreen.test.tsx (271), especially the h11 needs-review, preserved-lines, address-refusal, unit-spec range, email format and at-least-one-tenant cases. List them so each phase can port them one-for-one instead of deleting any.
- Read the prototype with git show only: prototype/ui-shell-variants:ui/src/prototype/ui-shell/VariantA.tsx (AddressDrawer, Pill, the table and avatar markup) and prototype.css (.pill-*, .table, .avatar, drawer/scrim rules). Note that the prototype has only an address drawer, so the panel design for the unit, tenant and lease forms has to be worked out from it.
- Check ui/src/App.tsx guardedCall and ui/src/activity.ts. Confirm that a Locked error while the panel is open unmounts the shell and drops the panel state, and that scrim clicks still count as activity.
- Check the src-tauri command list in lib.rs. Leases have only draft_lease, sign_lease and cancel_lease, with no edit_lease and no delete commands. That confirms the Leases panel is add-only and that h13 needs no new Rust command.

## Decisions needed

- Slide-over API shape: either one generic SlideOver container (title, children, onClose) that each page fills with its own form and error state, or a central panel controller in ShellScreen that pages call into. This decides whether the header Add buttons and Overview's 'Open' can open the panel from outside the page.
- Where the header primary action lives and how it reaches the page. PageHeader in ShellScreen owns '+ Add property', '+ Add tenant' and '+ Draft lease', but the page owns the form. Pick a callback, a lifted state or a page-supplied action. Also decide whether the Overview header has a primary action at all.
- Whether the old inline Add and Edit buttons and inline form rendering are removed completely in each page's phase, or kept temporarily behind the panel.
- Tenants lease count: which leases count (every status, or only Draft, Signed and Active, leaving out Ended and Cancelled)? It is a display-only count over list_leases and has to be decided and tested.
- Panel close and keyboard behaviour beyond Cancel, scrim click and save: does Escape close it, is focus trapped or returned to the opener, and what happens to unsaved input when the user navigates away?
- How the h13 phases are cut: do the shared pill, table and avatar styles ride with the first page phase or get a phase of their own? Do the header actions get their own phase or come with each page? Is Tenants planned with 'plan --like' from Properties?

## Artifacts to inspect

- ui/src/screens/PropertiesScreen.tsx
- ui/src/screens/PropertiesScreen.test.tsx
- ui/src/screens/TenantsScreen.tsx
- ui/src/screens/TenantsScreen.test.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/LeasesScreen.test.tsx
- ui/src/screens/AddressForm.tsx
- ui/src/screens/address.ts
- ui/src/screens/ShellScreen.tsx (from h12)
- ui/src/screens/PageHeader.tsx (from h12)
- ui/src/screens/OverviewScreen.tsx (from h12)
- ui/src/App.tsx
- ui/src/ipc/contract.ts
- ui/src/styles/index.css
- ui/src/styles/tokens.css (from h12)
- ui/src/styles/screens/shell.css (from h12)
- ui/src/styles/screens/properties.css
- ui/src/styles/screens/tenants.css
- ui/src/styles/screens/leases.css
- prototype/ui-shell-variants:ui/src/prototype/ui-shell/VariantA.tsx (git show only)
- prototype/ui-shell-variants:ui/src/prototype/ui-shell/prototype.css (git show only)
- docs/roadmaps/rentbook/blockers.md

## Recommended scope

Horizon 13 should be UI-only. It needs no new Tauri command, DTO change, ErrorKind or SQL, because list_properties, list_tenants and list_leases already carry every field the pages need. It should cover four things. (1) A reusable right-hand slide-over panel (scrim, Cancel, close on save, refusals shown inside), landing together with the Properties card layout (units table; status pill with precedence Active, shown as Holdover when holdover, then Signed, then Draft, then Vacant; needs-review notice with preserved lines; Fix address/Edit) and the property, address and unit forms moved into the panel. (2) The Tenants table (avatar, phone, email, lease count) with the tenant form in the panel, a same-shape phase. (3) The Leases filter chips (All, Active, Signed, Draft, and Ended, which also shows Cancelled) and table, with Sign and Cancel through the existing commands and the draft-lease form in the panel. (4) The page-header + Add buttons wired to the panel. The shared pill, table and avatar styles should come with the first page that uses them, not in a phase of their own, and every h10/h11 screen test must be ported rather than dropped. That fits about 3-4 phases. Lease end, rent change and renewal (the actions next to the holdover and ending-soon items) must stay out and wait for horizon 14, so 'Open' keeps only navigating. Activation batch-failure fixes, delete actions, a backup screen and restyling the pre-unlock screens also stay out. Before planning, the next planner should settle the panel-ownership and header-action decisions above and confirm what h12 actually shipped.
