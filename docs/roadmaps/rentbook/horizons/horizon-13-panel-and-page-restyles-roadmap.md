# Horizon 13 — Slide-over panel and page restyles (Rentbook)

## Executive Summary

**🎯 What are we trying to achieve?** Every add and edit form (property address, unit, tenant, draft lease) opens in one right-hand slide-over panel instead of inline on the page, and the Properties, Tenants and Leases pages take on the look of the chosen sidebar-dashboard prototype (variant A). It is UI-only: no new Rust command, data shape, error kind or SQL. Every existing screen test is carried over and none are dropped.

**🧠 Why does this change need to happen?** Horizon 12 gave the app its sidebar shell and Overview page, but the three data pages still show always-visible inline forms and plain lists. The user chose the prototype's look and decided (horizon 12) that every add/edit form moves into a side panel in this horizon.

**At a glance**
- Phases: 5
- Complexity: Medium (UI-only, but 34+ screen tests must be ported one-for-one)
- Main risk: a careless test port silently drops a guarded rule (needs-review, refusals, email format, at-least-one-tenant)
- Testing focus: one-for-one test ports, panel close paths, refusals inside the panel, Locked unmounting the panel, pill precedence, current-lease count, chip filtering, no inline styles

## Implementation plan

### Order of work
```
Phase 1 — Add reusable slide-over panel and header action
        ↓  (independent; Properties needs both 1 and 2)
Phase 2 — Share lease display helpers across pages
        ↓  (first page to use the panel; brings header wiring and shared card/table/pill styles)
Phase 3 — Restyle Properties page and move its forms
        ↓  (reuses the header wiring and styles from Phase 3)
Phase 4 — Restyle Tenants page and move its forms
        ↓  (reuses Phase 3's wiring; also runs the close-out checks and manual run)
Phase 5 — Restyle Leases page and move draft form
```

```mermaid
graph TD
  P0["Add reusable slide-over panel and header action (add-slide-over-panel-and-header-action)"]
  P1["Share lease display helpers across pages (share-lease-display-helpers)"]
  P2["Restyle Properties page and move its forms (restyle-properties-page-with-panel)"]
  P3["Restyle Tenants page and move its forms (restyle-tenants-page-with-panel)"]
  P4["Restyle Leases page and move draft form (restyle-leases-page-with-panel)"]
  P0 --> P2
  P1 --> P2
  P2 --> P3
  P2 --> P4
```

### Phase 1 — Add reusable slide-over panel and header action

Technical ID: `add-slide-over-panel-and-header-action` · UI shell: slide-over panel and page header · interface · small blast radius

**Goal** — Ship one reusable right-hand slide-over panel (SlideOver) and an optional primary-action button in PageHeader. No page uses them yet; later phases move each page's forms into the panel.

**Why** — Every add and edit form on Properties, Tenants and Leases must move into the same right-hand drawer, and each page header needs a primary button that opens it. Building both once, with their own tests, lets each page phase reuse them instead of growing its own copy.

**Changes**
- Create SlideOver({ title, onClose, refusal, children }): a scrim div whose onClick calls onClose, holding an <aside role="dialog" aria-modal="true" aria-labelledby=<title id>> that stops click propagation, with a header (h2 title + ghost close button 'Close panel'), a refusal slot rendering <p role="alert"> when set, and the children. The form child brings its own Save and Cancel; Cancel calls onClose.
- Close on Escape via a window keydown listener added in useEffect and removed in cleanup; no stopPropagation or capture, so activity.ts still records the key (g6). Focus the first form field on open.
- Render inline in the calling page's tree (no portal, no <dialog>), so a Locked error that unmounts ShellScreen also unmounts the panel.
- PageHeader gets optional action { label; onClick }. When set, render button.btn-primary after the title; otherwise render exactly what renders today.
- Add styles/components/slide-over.css (scrim, 440px drawer, slide keyframes, header, footer, refusal area, two-column .slide-over-form grid with .span2) and styles/components/buttons.css (.btn, .btn-primary, .btn-secondary, .btn-ghost, .btn-small), retyped from the prototype with va-* renamed; import both from index.css before screen files; add flex row rule to .shell-head.
- SlideOver.test.tsx with a real controlled form child: Escape closes; Escape typed in the field closes and keeps earlier keystrokes; scrim click closes; click inside does not; Cancel closes; a refused save shows role=alert and stays open; a successful save closes; the dialog is named by its title.
- PageHeader.test.tsx: with an action the button shows its label and calls onClick; without one there is no button and crumb/h1 are unchanged.

**Files / areas**
- `ui/src/screens/SlideOver.tsx (new)`
- `ui/src/screens/SlideOver.test.tsx (new)`
- `ui/src/screens/PageHeader.tsx`
- `ui/src/screens/PageHeader.test.tsx (new)`
- `ui/src/styles/components/slide-over.css (new)`
- `ui/src/styles/components/buttons.css (new)`
- `ui/src/styles/index.css`
- `ui/src/styles/screens/shell.css`

**How to verify**
- **Every close path closes, and nothing else does** — SlideOver.test.tsx has a separate test for each of: Escape, scrim click, the 'Close panel' button, the form's Cancel button — each asserts onClose was called exactly once
- **Panel does not block activity reporting or outlive the shell** — grep -n 'createPortal\|<dialog' ui/src/screens/SlideOver.tsx returns nothing
- **Dialog is named, modal and focuses its first field** — screen.getByRole('dialog', { name: '<title passed in>' }) finds the panel in a test, and the dialog has aria-modal="true"
- **PageHeader action is optional and changes nothing when absent** — PageHeader.test.tsx: without action, the header shows the text 'Rentbook / <title>' and an h1 with the title, and queryByRole('button') is null
- **Styles live in component CSS files, imported in order** — grep -n 'style=\|<style' on SlideOver.tsx, PageHeader.tsx and both new test files returns nothing (the existing style= in OverviewScreen.tsx is out of scope for this phase)

**Done when** — A reusable SlideOver component and PageHeader's optional primary action, covered by SlideOver.test.tsx and PageHeader.test.tsx with a real form child; typecheck, test and build green. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: the panel and header compute nothing; they only render and pass callbacks.
- g4: no style= props and no <style> tags; every rule in styles/components/*.css; grep new files for 'style=' and '<style' before commit.
- g5: cd ui && npm run typecheck && npm test && npm run build pass, with invoke mocked and no WebDriver.
- g6: Escape listener has no capture and no stopPropagation; panel renders inline so the Locked path unmounts it with the shell.
- g11: prototype read with git show only; markup and CSS retyped under main's names; nothing cherry-picked or merged.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| panel-close-paths | SlideOver calls onClose on Escape, scrim click, the 'Close panel' button and the form's Cancel, and on no other interaction; the Escape listener is removed on unmount. 10 = every path plus the negative cases are tested with a real controlled form child; 8 = all positive paths tested and inside-click proven not to close; below 7 = a path untested or the listener leaks. | SlideOver.test.tsx has a separate test for each of: Escape, scrim click, the 'Close panel' button, the form's Cancel button — each asserts onClose was called exactly once<br>A test clicks inside the dialog (on a field or the panel body) and asserts onClose was NOT called<br>A test types characters into the form field, presses Escape inside that field, and asserts onClose was called and the typed characters reached the field's state before closing (no keystroke swallowed)<br>A test unmounts the SlideOver, then dispatches an Escape keydown on window, and asserts onClose was not called again (the listener is removed in the useEffect cleanup)<br>A test where the form child's save rejects shows the refusal inside the dialog and the dialog is still in the document; a test where save resolves closes it | The scrim's onClick closes the panel, but the aside has no stopPropagation, so clicking a field inside the panel also closes it — and no test clicks inside to catch it<br>The keydown listener is added with an inline arrow in useEffect but removed with a different function reference, so an unmounted panel still reacts to Escape<br>Escape is handled with a React onKeyDown on the aside, so Escape pressed while focus is on the page behind the scrim does nothing | 7 |
| activity-and-lock-safety | The panel must not stop key events from reaching activity.ts (which listens on window with capture) and must render inline in the caller's tree so a Locked unmount of ShellScreen removes it. 10 = both proven by a test; 8 = both visibly true in the code with one tested; below 7 = a portal, <dialog>, capture listener or stopPropagation on keydown is present. | grep -n 'createPortal\\|<dialog' ui/src/screens/SlideOver.tsx returns nothing<br>In SlideOver.tsx the window keydown listener is added without a third 'capture' argument, and the keydown handler never calls stopPropagation or stopImmediatePropagation (stopPropagation appears only on the aside's onClick)<br>A SlideOver test starts reportUserActivity from ui/src/activity.ts (which registers with capture: true), presses Escape in the panel, and asserts the report callback ran<br>Unmounting the component that renders SlideOver leaves no element with role="dialog" in document.body | The panel is rendered through createPortal into document.body for z-index reasons, so when App switches to the Unlock view the dialog stays on screen above it<br>The Escape handler calls event.stopPropagation() 'to avoid closing parent panels', which is harmless today but contradicts the no-stopPropagation guard note | 8 |
| dialog-accessibility | The aside is a modal dialog whose accessible name is its h2 title, focus moves to the first form field on open, and the refusal slot is an alert only when a refusal exists. 10 = names via a generated id (useId) and an empty refusal renders nothing; 8 = named, modal and focused; below 7 = an unnamed dialog or an always-present empty alert. | screen.getByRole('dialog', { name: '<title passed in>' }) finds the panel in a test, and the dialog has aria-modal="true"<br>The h2's id comes from React useId (or equivalent unique id), not a hard-coded string like 'slide-over-title'<br>A test asserts document.activeElement is the first input of the form child right after the panel renders<br>With refusal null/undefined, queryByRole('alert') inside the dialog returns null; with a refusal string it returns a <p> showing exactly that text<br>The close button is type="button" and its accessible name is 'Close panel' | aria-labelledby points at a hard-coded id, so if two pages ever render a panel in the same test tree the name resolves to the wrong heading<br>The refusal <p role="alert"> is always rendered with empty text, so screen readers announce an empty alert on every open and page tests using getByRole('alert') hit it<br>Focus is set with autoFocus on a hard-coded input name, so a form child whose first field is a <select> (the draft lease form) gets no focus | 7 |
| pageheader-backward-compatible | Without an action, PageHeader renders exactly today's crumb and h1; with one, it adds a single primary button that calls onClick. 10 = both cases tested and ShellScreen.test.tsx untouched; 8 = both cases tested; below 7 = the no-action output changed or ShellScreen tests had to be edited. | PageHeader.test.tsx: without action, the header shows the text 'Rentbook / <title>' and an h1 with the title, and queryByRole('button') is null<br>PageHeader.test.tsx: with action { label: 'X', onClick }, getByRole('button', { name: 'X' }) exists, has class btn-primary, and clicking it calls onClick once<br>The action button has type="button"<br>git diff ui/src/screens/ShellScreen.test.tsx is empty for this phase and its 12 tests pass | The crumb and h1 get wrapped in a new <div> for flex layout, changing the no-action DOM; a later snapshot or text query on the crumb breaks<br>The button has no type, which is harmless here but would submit a form if the header were ever rendered inside one | 7 |
| csp-clean-styles | All new styling is in styles/components/slide-over.css and buttons.css, imported from index.css before the screen files, with no inline styles and no remote resources. 10 = all true and no va-* names remain; 8 = all true; below 7 = any style= or <style> in a new or changed file. | grep -n 'style=\\|<style' on SlideOver.tsx, PageHeader.tsx and both new test files returns nothing (the existing style= in OverviewScreen.tsx is out of scope for this phase)<br>ui/src/styles/index.css imports ./components/slide-over.css and ./components/buttons.css on lines above the first ./screens/ import<br>grep -n 'va-\\|url(\\|@import url\\|http' ui/src/styles/components/slide-over.css ui/src/styles/components/buttons.css returns nothing<br>slide-over.css defines .slide-over-form as a two-column grid and a .span2 rule; buttons.css defines .btn, .btn-primary, .btn-secondary, .btn-ghost and .btn-small | The component CSS is imported after ./screens/shell.css, so .shell-head button rules override .btn-primary and the header button renders unstyled<br>A prototype class like .va-drawer is left in slide-over.css because it was retyped from the prototype without renaming | 7 |

Healer hint: If a close-path or activity test fails, check the window keydown listener is a stable function reference added and removed in the same useEffect without capture, and that only the aside's onClick calls stopPropagation.

</details>

### Phase 2 — Share lease display helpers across pages

Technical ID: `share-lease-display-helpers` · UI shared lease display rules · interface · small blast radius

**Goal** — Move unitName and tenantNames out of LeasesScreen into a shared leaseDisplay module and add the unit status pill rule and the current-lease count rule, each fully tested.

**Why** — Properties needs unit names, tenant names and a per-unit status pill; Tenants needs a count of current leases; Leases already uses unitName/tenantNames privately. One shared, tested module stops each page from keeping its own copy, and pins the user-confirmed rules (pill precedence; count only Draft/Signed/Active) in one place.

**Changes**
- Move unitName and tenantNames from LeasesScreen.tsx (lines 51-66) into leaseDisplay.ts with byte-identical output strings ('<address> — <label>', 'Unit N', ', '-joined names, 'Tenant N'); LeasesScreen imports them, nothing else changes there, and toMinorUnits stays in LeasesScreen. All existing LeasesScreen tests pass unchanged.
- Add unitStatus(unitId, leases) -> { status: 'Active'|'Holdover'|'Signed'|'Draft'|'Vacant', lease?: LeaseRowDto } with precedence Active (Holdover when isHoldover) > Signed > Draft > Vacant, ignoring Ended and Cancelled; it returns the lease that set the pill so pages can show its tenants and rent.
- Add currentLeaseCount(tenantId, leases): number of leases whose tenantIds include the tenant and whose displayStatus is Draft, Signed or Active. A row count, never a sum.
- leaseDisplay.test.ts: exact strings and fallbacks for unitName/tenantNames; every precedence pair incl. Holdover and an Ended/Cancelled-only unit showing Vacant; the count excludes Ended and Cancelled and counts holdover as current.

**Files / areas**
- `ui/src/screens/leaseDisplay.ts (new)`
- `ui/src/screens/leaseDisplay.test.ts (new)`
- `ui/src/screens/LeasesScreen.tsx (helpers moved out only)`

**How to verify**
- **unitName and tenantNames moved with identical output** — grep -n 'function unitName\|function tenantNames' ui/src/screens/LeasesScreen.tsx returns nothing; LeasesScreen imports both from './leaseDisplay'
- **unitStatus follows Active/Holdover > Signed > Draft > Vacant** — leaseDisplay.test.ts has a case for each pair: Active beats Signed, Active beats Draft, Signed beats Draft, and the result does not depend on the order leases appear in the array (test with the lower-precedence lease listed first)
- **currentLeaseCount counts current lease rows for one tenant** — leaseDisplay.test.ts: a tenant on one Draft, one Signed, one Active-with-isHoldover, one Ended and one Cancelled lease gets 3
- **leaseDisplay is pure display lookup in the interface layer** — grep -n "import" ui/src/screens/leaseDisplay.ts shows only ../ipc/contract (type imports) and ./address

**Done when** — ui/src/screens/leaseDisplay.ts with unitName, tenantNames, unitStatus and currentLeaseCount, covered by leaseDisplay.test.ts, and LeasesScreen importing the moved helpers with its tests unchanged; typecheck, test and build green. Every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g3: unitStatus is a lookup and currentLeaseCount a row count; no money is computed.
- g4: no markup or styles added.
- g5: cd ui && npm run typecheck && npm test && npm run build pass, with invoke mocked and no WebDriver.
- g6: no change to activity or call paths.
- g8: Holdover comes from LeaseRowDto.isHoldover only; nothing ends a lease.
- g11: the prototype's data.ts currentLease (Active-only) is not copied; rules follow decisions.md.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| moved-helpers-byte-identical | unitName and tenantNames leave LeasesScreen.tsx and produce byte-identical strings from leaseDisplay.ts, with LeasesScreen tests untouched. 10 = strings and fallbacks pinned by leaseDisplay tests and LeasesScreen.test.tsx unchanged; 8 = moved with tests for the main strings; below 7 = any output string differs or a LeasesScreen test was edited. | grep -n 'function unitName\\|function tenantNames' ui/src/screens/LeasesScreen.tsx returns nothing; LeasesScreen imports both from './leaseDisplay'<br>leaseDisplay.test.ts asserts unitName returns '<formatted address> — <unit label>' (em dash with single spaces) for a known unit and 'Unit <id>' for an unknown id<br>leaseDisplay.test.ts asserts tenantNames joins known names with ', ' and falls back to 'Tenant <id>' for an unknown id, keeping the input id order<br>git diff --stat ui/src/screens/LeasesScreen.test.tsx is empty, and toMinorUnits is still exported from LeasesScreen.tsx | The em dash in unitName is retyped as a hyphen or '--', so the existing 'Lease 5: Invented St 1, Haifa, IL — B' assertion fails<br>toMinorUnits is moved into leaseDisplay too, forcing an import change in LeasesScreen.test.tsx | 8 |
| unit-status-precedence | unitStatus picks the highest-precedence lease for the unit, reports Holdover only for an Active lease with isHoldover, ignores Ended and Cancelled, and returns the lease that set the pill. 10 = every precedence pair, the Ended/Cancelled-only case and the other-unit case are tested and the returned lease is asserted; 8 = precedence and Vacant tested; below 7 = a pair untested or the returned lease is wrong. | leaseDisplay.test.ts has a case for each pair: Active beats Signed, Active beats Draft, Signed beats Draft, and the result does not depend on the order leases appear in the array (test with the lower-precedence lease listed first)<br>An Active lease with isHoldover true gives status 'Holdover'; a Signed or Draft lease with isHoldover true still gives 'Signed'/'Draft'<br>A unit whose only leases are Ended and/or Cancelled gives { status: 'Vacant' } with lease undefined<br>A lease for a different unitId never affects the result<br>Each non-Vacant test asserts the returned lease's id is the one that set the pill | unitStatus uses leases.find(l => l.unitId === unitId && l.displayStatus !== 'Ended'), so a Cancelled lease listed first shows as the pill<br>Holdover is derived from isHoldover regardless of status, so a Signed lease carrying isHoldover shows 'Holdover'<br>The loop keeps the last match instead of the highest precedence, so the result changes with array order and only the test order hides it | 8 |
| current-lease-count | currentLeaseCount returns how many leases include the tenant and have displayStatus Draft, Signed or Active (holdover included). 10 = exclusion of Ended/Cancelled, inclusion of holdover, multi-tenant leases and the zero case all tested; 8 = include/exclude tested; below 7 = Ended or Cancelled counted, or a sum of any amount. | leaseDisplay.test.ts: a tenant on one Draft, one Signed, one Active-with-isHoldover, one Ended and one Cancelled lease gets 3<br>A lease with tenantIds [1, 2] counts once for tenant 1 and once for tenant 2<br>A tenant on no leases gets 0<br>The function body reads only displayStatus and tenantIds — no currentRent, deposit or other amount appears in it | The count filters displayStatus === 'Active' only (copied from the prototype's currentLease), so Draft and Signed leases show 0<br>The filter is written as status !== 'Ended', so Cancelled leases are counted | 8 |
| display-module-purity | leaseDisplay.ts depends only on contract types and the address formatter, does no IPC, no React and no date logic; Holdover comes from LeaseRowDto.isHoldover only. 10 = imports are type-only from ../ipc/contract plus ./address; 8 = no IPC/React/date use; below 7 = it calls invoke, imports React, or compares dates. | grep -n "import" ui/src/screens/leaseDisplay.ts shows only ../ipc/contract (type imports) and ./address<br>grep -n 'new Date\\|Date.now\\|call(\\|invoke\\|react' ui/src/screens/leaseDisplay.ts returns nothing<br>The status union returned by unitStatus is exactly 'Active' \| 'Holdover' \| 'Signed' \| 'Draft' \| 'Vacant' and is exported as a type the pages can use for pill classes | unitStatus checks lease.end < today to decide Holdover, duplicating Rust's rule and drifting from isHoldover<br>leaseDisplay.ts imports formatMinor and returns a formatted rent string, pulling money formatting into a lookup module | 7 |

Healer hint: If precedence tests fail, replace the find-first scan with an explicit rank map (Active 3, Signed 2, Draft 1) that keeps the highest-ranked lease for the unit and only then maps Active+isHoldover to 'Holdover'.

</details>

### Phase 3 — Restyle Properties page and move its forms

Technical ID: `restyle-properties-page-with-panel` · UI Properties page · interface · medium blast radius

**Goal** — Show each property as a card with a units table and unit status pills, and move the add/edit property-and-address, add unit and edit unit forms into the slide-over panel, opened by '+ Add property' and per-card buttons.

**Why** — Properties is the first page to use the panel, so it also brings the header-to-page open request and the card/table/pill styles later pages reuse. Pills need lease data, so the page now loads leases and tenants too. Every existing Properties test is carried over so no guarded rule is lost.

**Changes**
- ShellScreen: PAGE_ACTIONS map (Partial<Record<Page,string>>) with Properties: '+ Add property', and an openRequest counter in state, bumped by the header action and reset on navigation. Pass action to PageHeader only when the page has an entry and openRequest to PropertiesScreen. Overview has no action; its 'Open' still only navigates.
- ShellScreen.test.tsx: '+ Add property' shows on Properties and not on Overview, and clicking it opens the 'Add property' dialog. Keep all 12 existing cases and the screenHeading h2 query unchanged.
- PropertiesScreen.reload loads list_properties, list_tenants and list_leases with Promise.all. renderProperties answers [] for list_tenants/list_leases unless a case passes fixtures; App.test.tsx's default handler answers [] for list_leases and list_tenants.
- Replace the inline AddressForm and the Editing union with one panel state: addProperty | editAddress(id) | addUnit(propertyId) | editUnit(propertyId, unitId), rendered inside SlideOver with form names 'Add property', 'Edit address', 'Add unit', 'Edit unit <label>'. Save refusals (REFUSALS map, else errorMessage) go to the panel's refusal slot and the panel stays open; the page-level alert is for load failures only. A successful save closes the panel and reloads. Preserved old address lines show inside the address panel as the 'Old address lines' list.
- Each property is a section.card: address as h3, a 'Needs review' notice when needsReview, 'Fix address' (needs review) or 'Edit', and '+ Add unit'; below it a units table Unit, Specs, Tenant (tenantNames of the lease unitStatus returned), Rent (formatMinor of that lease's currentRent, else '—'), Status (pill), and an 'Edit unit <label>' action. Keep a per-page h2 'Properties'.
- Port all 14 existing Properties cases one-for-one with names kept (12 test() + test.each SPEC_REFUSALS and ADDRESS_REFUSALS): open forms via openRequest or card buttons, port the unit-list query to the units table, rename button queries to 'Fix address'/'Edit' deliberately, 'form stays open' -> 'panel stays open'.
- New cases: panel closes on Escape, scrim click, Cancel and successful save; unit pills follow the precedence rule from list_leases fixtures. One App.test.tsx case: with Add property open, a save rejecting Locked shows Unlock and no dialog remains.
- Add styles/components/card.css, table.css, pill.css (pill-active/signed/draft/holdover/vacant/ended/cancelled with ::before dot), imported from index.css; remove dead inline-form rules from screens/properties.css; every file stays well under 400 lines.

**Files / areas**
- `ui/src/screens/ShellScreen.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/screens/PropertiesScreen.tsx`
- `ui/src/screens/PropertiesScreen.test.tsx`
- `ui/src/App.test.tsx`
- `ui/src/styles/components/card.css (new)`
- `ui/src/styles/components/table.css (new)`
- `ui/src/styles/components/pill.css (new)`
- `ui/src/styles/index.css`
- `ui/src/styles/screens/properties.css`

**How to verify**
- **All 14 Properties cases ported with names kept** — Each of the 12 test() names and both test.each names in the pre-phase PropertiesScreen.test.tsx (git show HEAD:ui/src/screens/PropertiesScreen.test.tsx | grep -n '^test') appears in the new file, apart from the planned 'form stays open' -> 'panel stays open' rename
- **Save refusals show in the panel; load failures on the page** — A test rejects add_unit with a known refusal kind and finds the refusal text with within(getByRole('dialog')).getByRole('alert'), and the dialog is still present
- **Header action opens the panel once per click, never on navigation** — ShellScreen.test.tsx: on Properties, clicking '+ Add property' shows getByRole('dialog', { name: 'Add property' })
- **Units table shows the lease that sets each pill** — A test passes list_leases fixtures that make one unit Active, one Holdover, one Signed, one Draft and one Vacant (Ended-only) and asserts each unit row's Status cell text
- **A Locked refusal during a panel save returns to Unlock with no dialog** — App.test.tsx has a case that opens 'Add property', makes add_property reject with { kind: 'Locked' }, submits, and asserts the Unlock screen is shown

**Done when** — The restyled Properties page — property cards with unit tables and status pills, every add/edit form in the slide-over panel opened by '+ Add property' — with all 14 existing cases ported and the new ShellScreen and App Locked cases passing; typecheck, test and build green. Every check under *How to verify* passes its bar.

**Depends on** — Add reusable slide-over panel and header action, Share lease display helpers across pages

**Guards**
- g1: ui/src/ipc/ is not edited; no command, DTO field or ErrorKind; contract.test.ts passes unchanged.
- g3: pills are lookups; rent is formatMinor of LeaseRowDto.currentRent; no sums, totals or balances.
- g4: no style= props or <style> tags; grep changed files before commit.
- g5: cd ui && npm run typecheck && npm test && npm run build pass, with invoke mocked and no WebDriver.
- g6: App.test case proves a Locked refusal during a panel save returns to Unlock and unmounts the panel.
- g8: Holdover pill is display-only from isHoldover.
- g11: card/table/pill markup and CSS retyped on main; nothing from prototype data.ts.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| properties-tests-ported | Every existing Properties case survives by name and still asserts its rule through the new UI, and ShellScreen's 12 cases are kept. 10 = all names kept, only the deliberate renames ('form stays open' -> 'panel stays open') differ and no assertion was weakened; 8 = all ported with names kept; below 7 = a case dropped, merged or reduced to a smoke check. | Each of the 12 test() names and both test.each names in the pre-phase PropertiesScreen.test.tsx (git show HEAD:ui/src/screens/PropertiesScreen.test.tsx \| grep -n '^test') appears in the new file, apart from the planned 'form stays open' -> 'panel stays open' rename<br>SPEC_REFUSALS and ADDRESS_REFUSALS test.each tables keep every row they had<br>The 'a property awaiting review shows a badge and its old address lines' case still finds the 'Needs review' text and the list named 'Old address lines'<br>The 'a failed load is reported instead of an empty list' case asserts a page-level role=alert outside any dialog<br>ShellScreen.test.tsx keeps all 12 existing test names and its screenHeading helper still queries level 2 headings<br>The ported 'a property awaiting review shows a badge and its old address lines' case opens the 'Fix address' panel and finds the 'Old address lines' list within(getByRole('dialog'))<br>The ported 'saving a complete address for a property awaiting review clears the badge' case, after the save closes the panel and the page reloads, asserts 'Needs review' is gone from the card AND reopens 'Edit address' and asserts no 'Old address lines' list is inside the dialog | The 'adding a unit sends its label and specs, with blank specs as null' case is rewritten to only check the panel opens, dropping the assertion that blank specs are sent as null<br>Two refusal cases are merged into one to save time, so a test name disappears<br>The 'Old address lines' absence is asserted only while the panel is closed, so the test passes even if needsReview/preservedLines were never cleared | 8 |
| panel-refusal-routing | A refused add/edit property, address or unit save shows its REFUSALS text (else errorMessage) in the panel's alert and keeps the panel open; a success closes it and reloads; the page alert is used only for load failures. 10 = each of the four panel kinds has a refusal and a success test; 8 = refusal and success tested for add property and one unit form; below 7 = a save refusal shows behind the scrim at page level. | A test rejects add_unit with a known refusal kind and finds the refusal text with within(getByRole('dialog')).getByRole('alert'), and the dialog is still present<br>In the same test, no role=alert exists outside the dialog<br>A test resolves add_property and asserts the dialog is gone and list_properties was called again<br>The 'Edit address' panel for a needs-review property shows the 'Old address lines' list inside the dialog<br>The 'Add property' panel has a Cancel button that closes it (AddressForm only renders Cancel when onCancel is passed) | save() still calls setError on the page, so the refusal renders in the page alert hidden under the scrim while the panel looks unchanged<br>The Add property AddressForm is moved into the panel without an onCancel prop, so it has no Cancel button and only Escape closes it | 8 |
| open-request-semantics | The '+ Add property' header button bumps openRequest and opens the 'Add property' panel; the counter resets on navigation so returning to Properties never opens a panel by itself; Overview has no action. 10 = all three tested including navigate-away-and-back; 8 = open and no-Overview-action tested; below 7 = the panel opens on mount after navigation. | ShellScreen.test.tsx: on Properties, clicking '+ Add property' shows getByRole('dialog', { name: 'Add property' })<br>ShellScreen.test.tsx: on Overview, queryByRole('button', { name: '+ Add property' }) is null<br>A test opens the panel via the header, closes it, navigates to Overview and back to Properties, and asserts queryByRole('dialog') is null<br>Closing the panel and clicking '+ Add property' again reopens it<br>PropertiesScreen's effect on openRequest ignores the initial value 0 | PropertiesScreen opens the panel in a useEffect whenever openRequest > 0, and ShellScreen does not reset the counter on navigation, so coming back to Properties pops the Add property panel open<br>The second header click does nothing because the panel state is only set when openRequest changes from 0 to 1 | 7 |
| units-table-and-pills | Each property card's units table shows Unit, Specs, Tenant, Rent, Status and an Edit action, with Tenant and Rent taken from the lease unitStatus returned, Rent as formatMinor of currentRent or '—', and no totals. 10 = pills tested for every status from list_leases fixtures including Holdover and Vacant, with Tenant/Rent cells asserted; 8 = pills tested; below 7 = rent or tenants come from a different lease than the pill, or a total appears. | A test passes list_leases fixtures that make one unit Active, one Holdover, one Signed, one Draft and one Vacant (Ended-only) and asserts each unit row's Status cell text<br>The Holdover unit row's Rent cell shows formatMinor of that lease's currentRent and its Tenant cell shows that lease's tenant names<br>The Vacant unit row shows '—' in Rent and an empty or '—' Tenant cell<br>grep -n 'reduce\\|+= \\|total' ui/src/screens/PropertiesScreen.tsx shows no summing of amounts<br>App.test.tsx's default handler answers [] for list_leases and list_tenants (today it falls through to Promise.resolve(undefined)), so the Properties page loads in App tests | Rent is taken from the first lease for the unit in list order, so a unit with an Ended lease listed before its Active lease shows the old rent beside an Active pill<br>App.test.tsx is not given list_leases: [], so Promise.all resolves leases to undefined and any App test that visits Properties crashes on leases.filter | 7 |
| locked-save-unmounts-panel | When a save from the open panel is refused as Locked, guardedCall moves App to Unlock and the panel disappears with the shell. 10 = the App.test case asserts both the Unlock view and the absence of any dialog; 8 = the case exists and passes; below 7 = no such case. | App.test.tsx has a case that opens 'Add property', makes add_property reject with { kind: 'Locked' }, submits, and asserts the Unlock screen is shown<br>The same case asserts queryByRole('dialog') is null afterwards<br>grep -n 'createPortal' ui/src/screens/PropertiesScreen.tsx returns nothing | The test asserts the Unlock heading but not that the dialog is gone, so a portal-rendered panel would still pass<br>The Locked case rejects list_properties on load instead of the panel save, so it never exercises the open panel | 7 |

Healer hint: If ported tests fail with 'found multiple elements' or a missing alert, scope queries with within(getByRole('dialog')) or within the property's card, and make the panel's save path set the panel refusal instead of the page error.

</details>

### Phase 4 — Restyle Tenants page and move its forms

Technical ID: `restyle-tenants-page-with-panel` · UI Tenants page · interface · small blast radius

**Goal** — Show tenants as a table with avatar, name, phone, email and current lease count, and move add/edit tenant into the slide-over panel, opened by '+ Add tenant' and a per-row Edit.

**Why** — Tenants still uses an inline form and an edit toggle, which this task replaces with the shared panel and a prototype-style table. The lease count needs lease data, so the page also loads leases. Its 9 existing tests carry over so the null-for-blank contact rules and refusal messages stay guarded.

**Changes**
- ShellScreen: add Tenants: '+ Add tenant' to PAGE_ACTIONS and pass openRequest to TenantsScreen; ShellScreen.test.tsx: '+ Add tenant' shows on Tenants and opens the 'Add tenant' dialog.
- TenantsScreen.reload loads list_tenants and list_leases with Promise.all; renderTenants answers [] for list_leases unless a case passes fixtures.
- Replace the inline Add tenant form and editingId with panel state addTenant | editTenant(id); form keyed by tenant id with name, phone, email, notes. Save refusals (Validation, InvalidEmail, else errorMessage) show in the panel and it stays open; a successful save closes it and reloads.
- Render a card with a flush table: Name (aria-hidden avatar letter from Array.from(displayName)[0], then the name), Phone, Email ('—' when null), Leases (currentLeaseCount), and an 'Edit tenant <name>' action. Notes are not a column; they show in the edit panel. Keep a per-page h2 'Tenants'.
- Port all 9 existing Tenants cases one-for-one with names kept: joined 'phone · email' text -> per-cell assertions in the tenant's row; 'pays by transfer' asserted inside the opened edit panel; 'input cleared' -> 'panel closed and refreshed row shown'; keep 'nothing can be deleted'.
- New cases: lease count shows Draft+Signed+Active (incl. holdover) and ignores Ended/Cancelled; the panel closes on Escape, scrim click and Cancel without calling add_tenant/edit_tenant.
- Add styles/components/avatar.css imported from index.css; reuse card/table/buttons; remove dead inline-form rules from screens/tenants.css.

**Files / areas**
- `ui/src/screens/TenantsScreen.tsx`
- `ui/src/screens/TenantsScreen.test.tsx`
- `ui/src/screens/ShellScreen.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/styles/components/avatar.css (new)`
- `ui/src/styles/index.css`
- `ui/src/styles/screens/tenants.css`

**How to verify**
- **All 9 Tenants cases ported with names kept** — All 9 test() names from git show HEAD:ui/src/screens/TenantsScreen.test.tsx appear in the new file
- **Add and edit tenant work in the panel with refusals kept** — A Validation refusal from add_tenant shows 'A tenant needs a name. Enter at least one non-blank character.' within the dialog's alert and the dialog stays
- **Leases column shows the current-lease count** — A TenantsScreen test passes list_leases with Draft, Signed, Active-holdover, Ended and Cancelled leases for one tenant and finds '3' in that tenant row's Leases cell
- **Row cells read cleanly to assistive tech** — The avatar element has aria-hidden="true", so the Name cell's accessible text is exactly the display name

**Done when** — The restyled Tenants page — avatar table with current lease count, add/edit tenant in the slide-over panel opened by '+ Add tenant' — with all 9 existing cases ported and the new count and panel cases passing; typecheck, test and build green. Every check under *How to verify* passes its bar.

**Depends on** — Restyle Properties page and move its forms

**Guards**
- g3: the Leases column is a row count from currentLeaseCount; nothing money-related is computed.
- g4: avatar is plain text with CSS classes; no style= or <style>; grep before commit.
- g5: cd ui && npm run typecheck && npm test && npm run build pass, with invoke mocked and no WebDriver.
- g6: panel inline in TenantsScreen, unmounts with ShellScreen on Locked; Escape from SlideOver without capture.
- g11: table and avatar markup retyped on main from a git show read; no prototype fixtures.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| tenants-tests-ported | Every existing Tenants case survives by name with its rule still asserted, adjusted to per-cell and in-panel queries. 10 = all 9 names kept, null-for-blank contact and 'nothing can be deleted' assertions intact; 8 = all ported; below 7 = a case dropped or a contact-null assertion removed. | All 9 test() names from git show HEAD:ui/src/screens/TenantsScreen.test.tsx appear in the new file<br>'adding a tenant sends blank contact fields as null and shows the refreshed list' still asserts add_tenant was called with phone/email/notes null for blank fields<br>'the form asks only for name, phone, email and notes, and nothing can be deleted' still asserts no button or text containing 'Delete' exists, now inside the opened panel and on the page<br>The contact assertion that used the joined 'phone · email' text now checks the Phone and Email cells of that tenant's row separately<br>'pays by transfer' is asserted inside the opened 'Edit tenant <name>' dialog, not in the table | The 'switching to another tenant's edit form shows that tenant's values' case is dropped because the panel replaces inline editing, losing the guard that the form is keyed by tenant id<br>The notes assertion is deleted because notes are no longer a column, instead of moving it into the edit panel | 8 |
| tenant-panel-behaviour | Add and edit tenant open in the panel, show Validation and InvalidEmail texts (else errorMessage) inside it and stay open, close and reload on success, and the edit form is keyed by tenant id. 10 = refusal, success, switching-tenant and no-call-on-close all tested; 8 = refusals and success tested; below 7 = a refusal shows at page level or a close path sends a save. | A Validation refusal from add_tenant shows 'A tenant needs a name. Enter at least one non-blank character.' within the dialog's alert and the dialog stays<br>An InvalidEmail refusal shows the 'Check the email' message, not the name message, within the dialog<br>Opening 'Edit tenant A' then (after closing) 'Edit tenant B' shows B's values in the fields<br>Escape, scrim click and Cancel each close the panel and add_tenant/edit_tenant were never called<br>'+ Add tenant' in the header on Tenants opens getByRole('dialog', { name: 'Add tenant' }) in ShellScreen.test.tsx | The TenantForm inside the panel is not keyed by tenant id, so opening a second tenant's Edit after the first keeps the first tenant's typed values<br>The panel's submit button is labelled 'Add tenant' like the header button, so getByRole('button', { name: 'Add tenant' }) is ambiguous and tests pick the wrong one | 7 |
| lease-count-column | The Leases cell for each tenant is currentLeaseCount over list_leases: Draft, Signed and Active (including holdover) count; Ended and Cancelled do not. 10 = a fixture with all five statuses plus a zero tenant is tested in the page; 8 = include and exclude tested; below 7 = the page counts its own way or shows a blank for zero. | A TenantsScreen test passes list_leases with Draft, Signed, Active-holdover, Ended and Cancelled leases for one tenant and finds '3' in that tenant row's Leases cell<br>A tenant with no leases shows '0' in the Leases cell<br>TenantsScreen.tsx imports currentLeaseCount from './leaseDisplay' and contains no filter on displayStatus of its own<br>renderTenants answers [] for list_leases unless a case passes fixtures | The page counts leases with lease.tenantIds.includes(id) and no status filter, so Ended and Cancelled leases are counted<br>list_leases is loaded after list_tenants in sequence instead of Promise.all, so a list_leases failure leaves the table rendered with blank counts and no alert | 7 |
| table-cells-and-avatar | Each row shows an aria-hidden avatar letter from Array.from(displayName)[0], then the name, Phone and Email with '—' for null, the count and an 'Edit tenant <name>' button, with no inline styles. 10 = avatar hidden from the accessible name, '—' tested, multi-code-unit first letter handled; 8 = cells and '—' correct; below 7 = the avatar letter pollutes the name or nulls render blank. | The avatar element has aria-hidden="true", so the Name cell's accessible text is exactly the display name<br>A tenant with null phone and email shows '—' in both cells<br>A test with a display name starting with a character outside the Basic Multilingual Plane (e.g. an emoji) shows that whole character as the avatar, not half a surrogate pair<br>grep -n 'style=\\|<style' ui/src/screens/TenantsScreen.tsx returns nothing; ui/src/styles/index.css imports ./components/avatar.css | The avatar uses displayName[0], which renders a broken glyph for a name starting with an emoji<br>The avatar letter is not aria-hidden, so the row's name reads 'AAda Lovelace' and getByText('Ada Lovelace') stops matching | 7 |

Healer hint: If ported tests fail on ambiguous 'Add tenant' buttons or missing notes, scope queries with within(getByRole('dialog')) and key the panel's TenantForm by tenant id so each edit starts from that tenant's values.

</details>

### Phase 5 — Restyle Leases page and move draft form

Technical ID: `restyle-leases-page-with-panel` · UI Leases page · interface · medium blast radius

**Goal** — Show leases as a filterable table with chips (All, Active, Signed, Draft, Ended — Ended also shows Cancelled) and Sign/Cancel actions, and move the draft-lease form into the slide-over panel opened by '+ Draft lease'.

**Why** — Leases still shows an always-visible inline draft form and a plain list. This replaces them with the shared panel and a prototype-style table with filter chips. Sign and cancel keep the existing commands, and the typed cancel confirmation stays inline in the row so its safety rule and tests carry over.

**Changes**
- ShellScreen: add Leases: '+ Draft lease' to PAGE_ACTIONS and pass openRequest to LeasesScreen; ShellScreen.test.tsx: '+ Draft lease' shows on Leases and opens the 'Draft lease' dialog.
- Move DraftForm into SlideOver with form name 'Draft lease', laid out on the two-column .slide-over-form grid (unit select spans both columns, tenant checkboxes, rent/deposit, start/end, due day). Draft refusals (LeaseOverlap, UnknownUnit, UnknownTenant, InvalidDueDay, InvalidTerm, NoTenants, else errorMessage) and the client-side onInvalid texts show in the panel. A successful draft closes the panel and reloads. Draft-only (no edit_lease).
- Filter chips All/Active/Signed/Draft/Ended as buttons with aria-pressed in a group labelled 'Filter leases'; Active includes holdover, Ended includes Cancelled; a client-side row filter on displayStatus.
- Card with a table: Unit (label + small address line), Tenants (tenantNames), Term (ISO start–end), Rent (formatMinor), Status (pill, Holdover when isHoldover), actions 'Sign lease N' (Draft only) and 'Cancel lease N' (Signed only). The typed CancelConfirmation expands inline in that row; sign/cancel refusals stay in the page-level alert. Keep a per-page h2 'Leases'.
- Port all 14 existing Leases cases one-for-one with names kept (13 test() + 1 test.each): status queries -> within(row) so they do not hit chip buttons; port 'Lease 5: Invented St 1, Haifa, IL — B' deliberately to the new Unit cell; open the draft form via openRequest; toMinorUnits tests unchanged.
- New cases: each chip shows only its statuses (Ended includes Cancelled, Active includes holdover, All shows every row); aria-pressed follows the selection; the draft panel closes on Escape, scrim click and Cancel without calling draft_lease; a client-side onInvalid refusal shows inside the panel.
- Chip and Leases-table rules live in screens/leases.css (only this page uses chips); remove dead inline-form rules; reuse card/table/pill/buttons.
- Close-out: cargo test --workspace, clippy -D warnings and fmt --check stay green (no Rust change expected), and the user does one manual tauri:dev run of the panel and the three restyled pages against a real vault; record its outcome in the ledger notes.

**Files / areas**
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/LeasesScreen.test.tsx`
- `ui/src/screens/ShellScreen.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/styles/screens/leases.css`

**How to verify**
- **All 14 Leases cases ported with names kept** — All 13 test() names and the test.each from git show HEAD:ui/src/screens/LeasesScreen.test.tsx appear in the new file
- **Draft refusals and client checks show inside the panel** — A test submits the draft panel with no unit chosen and finds 'Choose a unit and at least one tenant.' within(getByRole('dialog')).getByRole('alert'), and draft_lease was not called
- **Chips filter rows by displayStatus with the agreed groupings** — getByRole('group', { name: 'Filter leases' }) contains exactly five buttons named All, Active, Signed, Draft, Ended
- **Row actions keep sign/cancel rules and the typed confirmation inline** — 'only Draft leases can be signed and only Signed leases offer cancel' passes against the table rows

**Done when** — The restyled Leases page — filter chips, a leases table with inline Sign and typed Cancel, the draft form in the slide-over panel opened by '+ Draft lease' — with all 14 existing cases ported and the new chip and panel cases passing; typecheck, test and build green. cargo test/clippy/fmt green; one manual tauri:dev run of the panel and three pages done. Every check under *How to verify* passes its bar.

**Depends on** — Restyle Properties page and move its forms

**Guards**
- g1: sign_lease, cancel_lease, draft_lease and list_* used as they are; ui/src/ipc/ untouched.
- g3: chips filter rows; Rent is formatMinor of a Rust-given value; amounts still go to Rust as integer minor units via toMinorUnits.
- g4: no style= props or <style> tags; grep before commit.
- g5: cd ui && npm run typecheck && npm test && npm run build pass, with invoke mocked and no WebDriver.
- g6: draft panel inline; a Locked error still returns to Unlock via guardedCall and unmounts it.
- g8: status and Holdover from displayStatus/isHoldover only.
- g11: table and chip markup retyped on main; prototype's unwired filters and data.ts helpers not copied.
- g7: cargo build, test --workspace, clippy -D warnings and fmt --check run at close-out.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| leases-tests-ported | Every existing Leases case survives by name, status queries are scoped to rows so chip buttons do not collide, and toMinorUnits tests are untouched. 10 = all names kept, the 'Lease 5' unit text deliberately ported, no assertion weakened; 8 = all ported; below 7 = a case dropped or a money assertion removed. | All 13 test() names and the test.each from git show HEAD:ui/src/screens/LeasesScreen.test.tsx appear in the new file<br>Status assertions such as the one that used getByText("Draft") now use within(<lease row>), so they do not match the 'Draft' filter chip<br>The test that asserted 'Lease 5: Invented St 1, Haifa, IL — B' now asserts the unit label 'B' and the address line 'Invented St 1, Haifa, IL' inside lease 5's Unit cell<br>'drafting sends typed amounts as integer minor units and shows the refreshed list' still asserts draft_lease received integer minor units<br>The toMinorUnits test() and test.each blocks are byte-identical to before (git diff shows no change inside them) | getByText('Draft') now throws 'multiple elements' because of the chip, and the fix chosen is getAllByText(...)[0], which silently matches the chip instead of the row<br>The 'Lease 5' assertion is deleted rather than ported, so the unit-name fallback for a second property is no longer checked | 8 |
| draft-panel-refusal-routing | Draft refusals (REFUSALS map, else errorMessage) and the client-side onInvalid texts show in the panel's alert with the panel open; sign and cancel refusals stay in the page alert; a successful draft closes the panel and reloads. 10 = each route tested, including one client-side and one server refusal; 8 = server refusal and success tested; below 7 = any draft message lands in the page alert. | A test submits the draft panel with no unit chosen and finds 'Choose a unit and at least one tenant.' within(getByRole('dialog')).getByRole('alert'), and draft_lease was not called<br>A test submits rent 'abc' and finds 'Enter rent and deposit as plain amounts such as 4500 or 4500.50.' inside the dialog<br>A LeaseOverlap rejection from draft_lease shows its REFUSALS text inside the dialog and the dialog stays<br>'a refused cancel shows the transition message' still finds the InvalidTransition text in a page-level alert with no dialog open<br>A resolved draft_lease closes the dialog and list_leases is called again | DraftForm still receives onInvalid={setError}, so client-side messages go to the page alert behind the scrim while the panel shows nothing<br>The shared save() helper is reused for drafting and sets the page error on failure, so draft refusals and sign refusals land in the same place | 8 |
| filter-chips-correctness | Chips All/Active/Signed/Draft/Ended in a group named 'Filter leases' filter rows client-side: Active includes holdover, Ended includes Cancelled, All shows every row; aria-pressed marks the one selected chip. 10 = every chip tested against a fixture of all five statuses plus holdover, and aria-pressed asserted after each change; 8 = groupings tested; below 7 = Cancelled rows unreachable or more than one chip pressed. | getByRole('group', { name: 'Filter leases' }) contains exactly five buttons named All, Active, Signed, Draft, Ended<br>With a fixture of Draft, Signed, Active, Active-holdover, Ended and Cancelled leases: Active shows the two Active rows, Ended shows the Ended and Cancelled rows, All shows all six<br>After clicking a chip exactly one chip has aria-pressed="true" and the others 'false'<br>Filtering calls no command: the call mock's call count is unchanged after clicking chips<br>When a filter leaves no rows the table area shows a 'no leases' style message rather than an empty table with only headers | The Ended chip filters displayStatus === 'Ended', so Cancelled leases disappear from every chip except All<br>The Active chip excludes rows with isHoldover, treating Holdover as its own status | 7 |
| row-actions-and-cells | Each row shows Unit (label + address line), Tenants, Term, Rent via formatMinor, a status pill (Holdover when isHoldover), 'Sign lease N' only on Draft, 'Cancel lease N' only on Signed, and the typed 'cancel lease N' confirmation expands inline in that row. 10 = all tested and confirmation works under a non-All chip; 8 = actions and confirmation tested; below 7 = cancel can be sent without the exact text. | 'only Draft leases can be signed and only Signed leases offer cancel' passes against the table rows<br>After clicking 'Cancel lease 7', the confirmation form named 'Cancel lease 7' is inside lease 7's row (within(row).getByRole('form', ...)) and Confirm cancellation stays disabled until 'cancel lease 7' is typed exactly<br>With the Signed chip selected, the cancel confirmation still opens and sends cancel_lease after the exact text<br>An Active lease with isHoldover shows a Holdover pill in its Status cell<br>grep -n 'style=\\|<style' ui/src/screens/LeasesScreen.tsx returns nothing | The confirmation form is rendered in a cell that is hidden by the table's overflow styling, so tests pass but it is invisible in the app — or it is moved into the slide-over, losing the in-row placement the tests rely on<br>Selecting a chip re-renders rows and resets cancellingId, so the confirmation collapses as soon as it opens under a filter | 7 |

Healer hint: If draft refusals or client checks fail to show in the panel, give the draft panel its own refusal state and pass that setter to DraftForm's onInvalid and the draft save path, leaving the page-level setError for sign and cancel only.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: shell page header can take a primary action | missing. PageHeader.tsx takes only { title }; ShellScreen keeps `page` state, renders <PageHeader title={page} /> and mounts each page with only { call } (Overview also gets onNavigate). Prototype header is a flex row with crumb+h1 then button.btn-primary ('+ Add property'/'+ Add tenant'/'+ Draft lease'). .shell-head in shell.css has no flex. | `ui/src/screens/PageHeader.tsx` | Give PageHeader an optional action; ShellScreen passes the request to the active page (e.g. an addRequest nonce prop); the page keeps its panel state. Add flex rule to .shell-head. ShellScreen.test gains: header button only on Properties/Tenants/Leases, not Overview. |
| needs: shared unitName / tenantNames display helpers | missing (private). unitName(properties, unitId) -> '<formatAddress> — <label>' or 'Unit N'; tenantNames joins ', ' fallback 'Tenant N'; LeasesScreen.tsx lines 51-65. toMinorUnits exported from LeasesScreen.tsx line 42 and tested there. | `ui/src/screens/LeasesScreen.tsx` | Extract them plus unit-pill-status and current-lease-count rules into one shared display module (e.g. ui/src/screens/leaseDisplay.ts + .test.ts) in the first phase that needs them; keep exact output strings. |
| needs: money formatting helper | present. ui/src/screens/money.ts exports formatMinor(minor, currency) -> '4500.00 ILS'. No arithmetic. | `ui/src/screens/money.ts` | Use formatMinor for rent columns; do NOT copy prototype money()/shortDate(); dates stay ISO. Guard g3: no sums. |
| needs: DTO fields for the restyled pages | present. PropertyDto {id, address {street, houseNumber\|null, city, postalCode\|null, country, needsReview, preservedLines[]}, units[{id,label,specs{beds,baths,areaSqm,notes}}]}; TenantDto {id, displayName, phone\|null, email\|null, notes\|null}; LeaseRowDto {id, unitId, tenantIds[], start, end, currentRent, currency, dueDay, deposit, displayStatus, isHoldover}; LeaseDisplayStatus Draft\|Signed\|Active\|Ended\|Cancelled. 21 commands incl. list/add/edit property, add/edit unit, list/add/edit tenant, list_leases, draft_lease, sign_lease, cancel_lease. No edit_lease, no delete. | `ui/src/ipc/contract.ts` | No new command/DTO/ErrorKind (g1,g2,g10 untouched). Pill: any Active (Holdover if isHoldover) > Signed > Draft > Vacant, ignoring Ended/Cancelled. Current-lease count: tenantIds include tenant and status Draft/Signed/Active. Ended chip = Ended or Cancelled. Leases panel draft-only. |
| needs: Properties and Tenants pages load list_leases (Properties also list_tenants) | missing. PropertiesScreen.reload calls only list_properties; TenantsScreen.reload only list_tenants; LeasesScreen loads all three with Promise.all (lines 75-82). Test helpers renderProperties/renderTenants resolve unknown commands to undefined; App.test.tsx default handler returns undefined for list_leases/list_tenants ('locking and unlocking again opens a fresh shell on Overview' navigates to Tenants). | `ui/src/screens/PropertiesScreen.tsx` | Each page reload uses the Promise.all pattern; update renderProperties/renderTenants helpers and App.test default handler to answer list_leases/list_tenants with []. |
| needs: ErrorKinds each panel form can receive | present. Properties REFUSALS: DuplicateUnitLabel, InvalidBeds/Baths/Area, MissingStreet, MissingCity, InvalidCountry. Tenants: Validation, InvalidEmail. Leases: LeaseOverlap, UnknownUnit, UnknownTenant, InvalidDueDay, InvalidTerm, NoTenants, InvalidTransition. Others fall back to errorMessage(failure). Locked rethrown by guardedCall. DraftForm client-side refusals via onInvalid: 'Choose a unit and at least one tenant.' and 'Enter rent and deposit as plain amounts such as 4500 or 4500.50.' | `ui/src/ipc/contract.ts` | Panel refusal area shows the same texts with role=alert and stays open; draft onInvalid refusals also go to the panel. sign/cancel refusals stay on the Leases page. REFUSALS maps stay with each page. |
| needs: Escape/scrim vs activity reporting and Locked unmount | present. activity.ts listens on window keydown/pointerdown/wheel with capture+passive, throttled 30s. guardedCall on Locked sets unlock view and rethrows; ShellScreen subtree unmounts. StrictMode on. No portal, <dialog> or aria-modal in ui/src. | `ui/src/App.tsx` | Escape/scrim count as activity with no extra code. Escape listener added in useEffect with cleanup; no capture stopPropagation. Render panel inline in page tree so it unmounts on Locked. Scrim onClick + panel stopPropagation. Test through App: panel save rejects Locked -> Unlock heading shown and no dialog. |
| needs: existing Properties tests to port (12 test() + 2 test.each) | present. 'lists each property with its units and specs'; 'an empty list says there are no properties yet'; 'adding a property sends the structured address with the picked country'; 'adding a unit sends its label and specs, with blank specs as null'; 'the country picker offers the supported countries after a blank prompt'; 'editing an address starts from the current fields'; 'a property awaiting review shows a badge and its old address lines'; 'saving a complete address for a property awaiting review clears the badge'; 'editing a unit sends its id with the changed label and kept specs'; 'a duplicate unit label is reported as an alert and the form stays open'; test.each SPEC_REFUSALS; test.each ADDRESS_REFUSALS; 'other refusals show the message the app sent'; 'a failed load is reported instead of an empty list'. Queries: form names 'Add property','Edit address','Add unit','Edit unit Flat A'; text 'Needs review'; list 'Old address lines'. | `ui/src/screens/PropertiesScreen.test.tsx` | Page tests cannot click the header action unless PageHeader is rendered: page needs an open-request prop the test can pass, or render through ShellScreen. Port renamed buttons ('Fix address'/'Edit') deliberately. |
| needs: existing Tenants tests to port (9) | present. 'lists each tenant with their contact details' (getByText '050-0000000 · dana@example.test' and 'pays by transfer'); 'an empty list...'; 'the form asks only for name, phone, email and notes, and nothing can be deleted'; 'adding a tenant sends blank contact fields as null and shows the refreshed list' (asserts input cleared); 'editing a tenant can clear their email'; 'switching to another tenant's edit form shows that tenant's values'; 'a blank name refused as Validation...'; 'a malformed email refused as InvalidEmail...'; 'other refusals show the message from the app'. | `ui/src/screens/TenantsScreen.test.tsx` | Table has separate Phone/Email columns and no notes column: port as per-cell assertions and decide notes visibility. 'Input cleared' becomes 'panel closed'. Form keyed by tenant.id. |
| needs: existing Leases tests to port (13) | present. Includes holdover badge, draft form options, minor-unit drafting, '4500.5' rent, non-numeric refusal, toMinorUnits, overlapping sign, signing refresh, only Draft signable/only Signed cancellable, typed cancel confirmation, Keep lease, refused cancel. Uses getByText('Active'/'Holdover'/'Cancelled'/'Draft'), exact text 'Lease 5: Invented St 1, Haifa, IL — B', buttons 'Sign lease N'/'Cancel lease N', form 'Draft lease'. | `ui/src/screens/LeasesScreen.test.tsx` | Chip button texts collide with getByText('Active'/'Draft'): port to within(row) queries. Keep accessible names 'Sign lease N'/'Cancel lease N'. Row label changes to unit label + small address: port deliberately. |
| needs: shell tests that depend on page h2 headings | present. ShellScreen.test.tsx (12 tests) screenHeading() looks for h2 named Properties/Tenants/Leases (the pages' own h2). OverviewScreen.test has 'Open goes to Properties ... and changes nothing'. | `ui/src/screens/ShellScreen.test.tsx` | Keep a (visually hidden) per-page h2 or port screenHeading deliberately; property cards use h2 for addresses in prototype, so use h3 there or adjust. Overview Open test unchanged. |
| needs: stylesheet structure | present. index.css imports tokens, base, screens/{setup,unlock,properties,tenants,leases,recovery,shell,overview}.css. Lines: tokens 19 (prototype palette already), base 26, properties 91, tenants 41, leases 76, overview 116, shell 141. No generic .card/.table/.pill/.avatar/.btn-* on main. | `ui/src/styles/index.css` | Add styles/components/{slide-over,table,pill,buttons,...}.css imported before screen files; slim screen css instead of leaving dead inline-form rules. |
| prototype: drawer/scrim | VariantA AddressDrawer: div.va-scrim onClick close > aside.va-drawer (stopPropagation, aria-label) with header h2 + ghost ✕, optional va-callout 'Original lines', .va-form 2-col grid with .span2, footer Cancel/Save. No Escape, focus, role=dialog or error area. CSS: fixed scrim rgb(15 23 42/.35) blur, drawer 440px, slide keyframes. | `VariantA.tsx (branch prototype/ui-shell-variants)` | Generic SlideOver(title, onClose, children) with main naming (slide-over-*), adding Escape, Cancel, role=dialog+aria-modal+aria-labelledby, refusal slot, initial focus. Existing controlled forms become children; DraftForm must fit 440px (2-col layout). |
| prototype: card, units table, pill, avatar, chips | Properties: section.card > card head (h2 address, review notice, 'Fix address'/'Edit' button) + table Unit/Specs/Tenant/Rent/Status; no Edit unit or Add unit control. Pill classes pill-active/signed/draft/ended/cancelled/holdover/vacant with ::before dot. Tenants: card flush table Name(avatar)/Phone/Email/Leases. Leases: filter buttons All/Active/Signed/Draft/Ended (unwired) + table Unit(label+small address)/Tenants/Term/Rent/Status/actions Sign/Cancel. Shared .card, .table, .btn-*, .avatar. | `prototype.css (branch prototype/ui-shell-variants)` | Pill from the shared rule (prototype's currentLease only checks Active). Tenants count current-only, not all. Add Edit unit + '+ Add unit' actions. Chips use aria-pressed. Keep 'Needs review' text or port test. Avatar via Array.from(name)[0], aria-hidden. |
| guard g4: inline style | Prototype Kpi uses style={{width}}; OverviewScreen.tsx:83 has the only style= on main (accepted in h12). Drawer/table/pill/chip markup has no inline styles. | `ui/src/screens/OverviewScreen.tsx` | No style= props or <style> tags in new/changed files; a grep can check. |
| conflict: inline forms and toggles to be removed | PropertiesScreen: always-visible inline AddressForm 'Add property' + Editing union (none\|address\|newUnit\|unit) swapping inline forms, one page error p.properties-error role=alert, busy flag. TenantsScreen: inline Add tenant + editingId. LeasesScreen: always-visible inline DraftForm. Forms clear fields after save. | `ui/src/screens/PropertiesScreen.tsx` | Replace Editing union/editingId with panel state; move form-save errors into panel; page error stays for load failures (and Leases sign/cancel). PreservedLines shown inside the address panel; card shows needs-review notice. |
| conflict: Leases cancel confirmation in a table | CancelConfirmation typed form ('cancel lease N', 'Confirm cancellation'/'Keep lease') replaces button inline; prototype shows a small ghost Cancel. | `ui/src/screens/LeasesScreen.tsx` | Keep typed confirmation inline in the actions cell/row expansion so 3 cancel tests port; names must not collide with panel 'Cancel'. |
| guard g6: Locked must unmount the panel | guardedCall (App.tsx 57-66) sets unlock view and rethrows; App.test has a background-Locked test. | `ui/src/App.tsx` | Add one App-level test: panel open, save rejects Locked, Unlock shows, no dialog. No portal outside ShellScreen. |
| guard g11: prototype is read-only | Branch prototype/ui-shell-variants (53649bf) adds ui/src/prototype/ui-shell/*, data.ts, prototype.css. data.ts money()/shortDate()/currentLease() differ from main. | `ui/src/prototype/ui-shell/data.ts (branch)` | Recreate markup/CSS by hand on main; never cherry-pick/merge; no data.ts fixtures. |

## Repo guards this plan works under

| Id | Enforces | When | Defined in |
|---|---|---|---|
| g1 | contract.ts mirrors Rust: COMMAND_ARG_KEYS equals generate_handler! list; ERROR_KINDS equals ErrorKind order; currencies and countries match Rust. | on npm test | ui/src/ipc/contract.test.ts |
| g2 | Any Tauri command must be listed identically in build.rs COMMANDS, generate_handler! and capabilities (21 today). | on cargo test --workspace | src-tauri/tests/commands.rs; build.rs; lib.rs; capabilities/default.json |
| g3 | UI never computes balances, totals or keys; display lookups and row counts only; no Tauri plugins. | always | docs/adr/0001-tauri-rust-core.md; decisions.md |
| g4 | Strict CSP without style-src unsafe-inline: no <style> tags or inline style strings, no remote fonts/icons/URLs. | always | src-tauri/tauri.conf.json; spec §5 |
| g5 | npm run typecheck, npm test (Vitest, invoke mocked) and npm run build pass; no WebDriver; one manual tauri:dev run. | always | ui/package.json; ui/tsconfig.json; decisions.md h9 |
| g6 | Auto-lock after 15 min; real input calls record_activity; Locked from guardedCall returns to Unlock, unmounting shell and panel. | always | spec §9, §12; ui/src/activity.ts; ui/src/App.tsx |
| g7 | cargo build, test --workspace, clippy -D warnings and fmt --check pass. | always | vision.md; earlier roadmaps |
| g8 | Leases never end automatically; holdover and ending soon are display-only. | always | docs/adr/0002-leases-never-end-automatically.md |
| g9 | External deps pinned to exact versions. | always | Cargo.toml files; ui/package.json |
| g10 | New refusal ErrorKinds added per screen when first used, id-free messages; rest map to Domain. | always | decisions.md h9-h10 |
| g11 | Prototype branch prototype/ui-shell-variants read with git show only; never merged/cherry-picked; its data.ts fixtures not brought to main. | always | decisions.md h11-h12 |
| g12 | Invented test fixtures only; push only on explicit request; commits titled 'Horizon NN — <title> (Rentbook, ...)'. | always | decisions.md h1-h2; git log |
| g13 | rentbook-core deps only thiserror and time; only rentbook-store touches SQL; forbid(unsafe_code). | always | crates/*/Cargo.toml, lib.rs |

Phases cite these in their **Guards** lists; every ui/ phase complies with g3, g4, g5, g6 and g11, and phase 5 runs g7 at close-out.

## Out of Scope

- Lease end, rent change and renewal UI (horizon 14).
- Fixing activation to skip a lease whose unit still has an Active lease (later horizon).
- Any new Tauri command, DTO field, ErrorKind, core rule or SQL migration.
- Edit-lease form in the panel: there is no edit_lease command, so the Leases panel is draft-only.
- Delete actions for properties, units, tenants or leases.
- Opening the panel or a specific record from Overview's attention 'Open'.
- Unsaved-changes confirmation on close.
- Restyling pre-unlock screens (Setup, Unlock, Recovery) and Overview.
- Backup/export-import screen.
- WebDriver/end-to-end automation.
- Ledger, payments, balances or arrears views.
- A central panel controller in ShellScreen that owns every form — speculative with one shape of use (gate 3); pages own panel state, ShellScreen only bumps openRequest.
- A shared FilterChips component — only Leases uses chips (gate 3).
- A full focus trap and focus return in SlideOver beyond initial focus — not asked for (gate 1); revisit after the manual run.
- Restyling Overview onto the shared card/table/pill styles — out of scope (gate 1).
- An edit-lease panel — no edit_lease command (gate 1).
- Activation skip-and-report fix and lease end/rent change/renewal UI — later horizons (gate 2).

## Success Criteria

- Done and correct means: (1) one reusable slide-over panel component (scrim, title, Cancel, refusal/error area) hosts the add/edit property-and-address, add/edit unit, add/edit tenant and draft-lease forms, and no inline form or inline Add/Edit form toggle is left on any page. (2) The panel closes on Escape, scrim click, Cancel and successful save, and drops unsaved input silently. A refused save keeps the panel open and shows the message inside it. A Locked error still returns to Unlock through guardedCall and unmounts the shell and panel. (3) Properties shows one card per property with its units table. Each unit gets a status pill with precedence Active (shown as Holdover when holdover) > Signed > Draft > Vacant, and Fix address/Edit actions. The needs-review notice and preserved lines are still shown. (4) Tenants shows a table with avatar, name, phone, email and a display-only count of current leases (Draft, Signed, Active incl. holdover; Ended and Cancelled excluded). (5) Leases shows filter chips All/Active/Signed/Draft/Ended, where Ended also shows Cancelled, and a table with Sign and Cancel through the existing sign_lease/cancel_lease commands. (6) The page header shows the page's primary action ('+ Add property', '+ Add tenant', '+ Draft lease'), which opens the owning page's panel. Overview's attention 'Open' still only navigates. (7) Every existing h10/h11 test case in PropertiesScreen.test.tsx (12 test() + 2 test.each), TenantsScreen.test.tsx (9) and LeasesScreen.test.tsx (13 test() + 1 test.each) is ported one-for-one, none dropped. New Vitest cases (invoke mocked) cover panel open/close paths, refusal-in-panel, pill precedence, lease-count rule and chip filtering. (8) No new Tauri command, DTO field, ErrorKind or SQL. contract.test.ts and the commands.rs registration test pass unchanged. The UI computes no totals or balances. No inline style strings or <style> tags (strict CSP). (9) cd ui && npm run typecheck && npm test && npm run build pass. cargo test --workspace, clippy -D warnings and fmt --check stay green. One manual tauri:dev run confirms the panel and the three restyled pages against a real vault.
- Add reusable slide-over panel and header action: A reusable SlideOver component and PageHeader's optional primary action, covered by SlideOver.test.tsx and PageHeader.test.tsx with a real form child; typecheck, test and build green.
- Share lease display helpers across pages: ui/src/screens/leaseDisplay.ts with unitName, tenantNames, unitStatus and currentLeaseCount, covered by leaseDisplay.test.ts, and LeasesScreen importing the moved helpers with its tests unchanged; typecheck, test and build green.
- Restyle Properties page and move its forms: The restyled Properties page — property cards with unit tables and status pills, every add/edit form in the slide-over panel opened by '+ Add property' — with all 14 existing cases ported and the new ShellScreen and App Locked cases passing; typecheck, test and build green.
- Restyle Tenants page and move its forms: The restyled Tenants page — avatar table with current lease count, add/edit tenant in the slide-over panel opened by '+ Add tenant' — with all 9 existing cases ported and the new count and panel cases passing; typecheck, test and build green.
- Restyle Leases page and move draft form: The restyled Leases page — filter chips, a leases table with inline Sign and typed Cancel, the draft form in the slide-over panel opened by '+ Draft lease' — with all 14 existing cases ported and the new chip and panel cases passing; typecheck, test and build green. cargo test/clippy/fmt green; one manual tauri:dev run of the panel and three pages done.

## Alignment Preview

Accepted on the first round, with no redirect. Two concerns were raised and both were fixed before the gate. No phase owned the cargo checks and the manual tauri:dev run, so both were added to phase 5. Closing the Leases panel by clicking outside it was untested, so that test was added. The user confirmed six planner choices: tenant notes appear in the edit panel only; the typed cancel confirmation stays inline in the row; only the owning page reloads after a save; the old inline forms are removed completely; each page keeps a per-page h2; and locking the vault discards an open panel. After Stage 3, the orchestrator split the oversize Properties phase by moving the shared lease display helpers into their own phase (no patch call).

## Quality Gate

- Path: full. One gate iteration, and no verification call was needed.
- Critic: 0 blockers raised, 1 major, 10 minors.
- Major fixed directly (no healer call): `testable-rubrics`. The needs-review test ports must open the address panel to find the 'Old address lines' list. After a complete-address save, the test must reopen 'Edit address' and assert the list is gone. Without that, the clears-the-badge test passed vacuously.
- Minor fixed: the success criteria now give the test counts as 12 test() + 2 test.each (Properties) and 13 test() + 1 test.each (Leases).
- Accepted debt (minor): Phase 3 sits at the 10-file limit; Phase 1 ships two small components; the manual tauri:dev run is not listed as a required material; the Leases empty-filter message is not in the success definition.
- Verdict: **passed after direct fixes**.

## Cost

Seven Agent calls against a stated budget of 9–11, so nothing overran. The calls were: the memory brief, Stage 1, Discovery, Stage 3, the preview concerns check, Stage 4 and the critic. These were skipped: Stage 2 (Discovery ran), Stage 3.5 (the size cut deferred nothing), the patch call (split done directly), blocker verification (no blockers) and the healer (major fixed directly).

## Full analysis

**Domain shape:** technical. Frontend-only layout and interaction work over existing commands and rules, with no new domain rule, entity or workflow; pill precedence, current-lease count and chip grouping are already-decided display lookups.

| Term | Meaning |
|---|---|
| slide-over panel | The reusable right-hand drawer with a scrim that hosts one add or edit form at a time. Closes on Escape, scrim click, Cancel or successful save, and shows refusals inside itself. |
| scrim | The dimmed overlay behind the slide-over panel. Clicking it closes the panel and discards unsaved input. |
| page header action | The primary button in PageHeader ('+ Add property', '+ Add tenant', '+ Draft lease') that opens the owning page's slide-over panel. |
| unit status pill | The per-unit badge on a Properties card, by precedence Active (Holdover when holdover) > Signed > Draft > Vacant. |
| filter chip | A Leases page toggle (All, Active, Signed, Draft, Ended) that narrows the table by display status. Ended also includes Cancelled. |
| current lease count | Display-only number in the Tenants table of a tenant's Draft, Signed or Active (incl. holdover) leases. |
| refusal | A CommandError returned by a save command that is shown inside the open panel without closing it. |
| screen test port | Carrying an existing h10/h11 Vitest case over one-for-one to the panel-based UI. |

**Assumptions**
- confirmed: the Tenants table lease count counts only current leases (Draft, Signed, Active incl. holdover). Ended and Cancelled are excluded. It is a display-only row count over list_leases data.
- confirmed: the panel closes on Escape, scrim click, Cancel, or successful save. Unsaved input is discarded silently, matching the prototype.
- confirmed: the old h10 activation question is answered. Activation should skip a lease whose unit still has an Active lease and report it. This is recorded as a rule now and built in a LATER horizon; horizon 13 stays UI-only.
- confirmed (binding decision h12): horizon 13 = slide-over panel + Properties/Tenants/Leases restyles; horizon 14 = lease end, rent change and renewal UI.
- confirmed (binding decision h12): the Leases 'Ended' chip also shows Cancelled leases; unit pill precedence is Active (Holdover) > Signed > Draft > Vacant.
- confirmed (binding decisions h9/h10/h12): UI never computes balances or totals; strict CSP; no delete actions; UI quality bar = Vitest screen tests with invoke mocked + one manual tauri:dev run, no WebDriver.
- unconfirmed (planner-proposed): no new Tauri command, DTO, ErrorKind or SQL. list_properties, list_tenants and list_leases already carry every field the pages need.
- unconfirmed (planner-proposed): Overview's attention 'Open' keeps only navigating and does not open the panel or scroll to a record.
- unconfirmed (planner-proposed): each page's old inline forms and inline Add/Edit form toggles are removed fully in that page's phase, not kept behind the panel.
- unconfirmed (planner-proposed): after a successful panel save only the owning page re-fetches its list_* data. Overview keeps loading its summary on mount.
- unconfirmed (planner-proposed): shared pill, table and avatar styles ride with the first page phase that uses them, not a phase of their own.
- unconfirmed (planner-proposed): PageHeader (title-only today) gains an optional primary-action slot. The panel's open state stays owned by each page (a generic SlideOver container filled by the page); the header action reaches the page via a lifted request or callback from ShellScreen rather than a central panel controller.
- Grounded: h12 shipped ShellScreen (local page state, Sidebar onNavigate), Sidebar, title-only PageHeader, OverviewScreen, styles/tokens.css and styles/screens/{shell,overview}.css. money.ts holds only formatMinor. unitName and tenantNames are still private to LeasesScreen.tsx (lines 51-66).
- The prototype (variant A on branch prototype/ui-shell-variants, VariantA.tsx + prototype.css) is read only with git show and never merged. It has only an address drawer, so the unit, tenant and draft-lease panel layouts are worked out from that one drawer. Its inline-style KPI bar pattern must not be copied.

**Risks**
- Test porting loss: moving forms into a panel changes queries, roles and the click path in 34 existing screen tests. A careless port could silently drop a guarded rule.
- DraftForm (unit select + several tenant checkboxes + rent/dates/due day/deposit) may be cramped in a narrow right-hand panel; may need a layout change.
- Panel ownership vs header action: PageHeader lives in ShellScreen but each form lives in its page. A clumsy wiring choice can couple ShellScreen to every form, or leave header buttons unable to open the panel.
- Escape and scrim handling must still count as user activity and must not swallow keys inside form fields. A Locked error raised mid-panel must unmount the panel cleanly.
- The open activation-batch issue (blockers.md, h10) is unfixed: a lease can stay Signed past its start date; pills and chips will truthfully show Signed.
- CSP violation risk: copying prototype markup can bring inline style attributes or a <style> block, invisible in Vitest/jsdom.
- Duplication risk: unitName, tenantNames and the pill-status rule are needed by several pages; if not extracted to a shared module each screen keeps its own copy.
- Display-only counts could slide into computing money (summing rent), which breaks guard g3.
- Manual tauri:dev checks for h10, h11 and h12 are still owed; restyling on top of unverified flows can hide an earlier regression.
