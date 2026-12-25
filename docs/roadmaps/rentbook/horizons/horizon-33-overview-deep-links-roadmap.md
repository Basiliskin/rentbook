# Horizon 33 — Overview Open goes to the record (Rentbook)

## 🎯 What are we trying to achieve?

When the landlord clicks **Open** on an item in Overview's "Needs your attention" list, the app goes straight to the record it names. A holdover, ending-soon or draft-to-sign item opens the Leases page with that lease selected. An "address needs review" item opens the Properties page with that property's Edit address panel already open. If the record is gone, the page opens as it does today, with no error.

## 🧠 Why does this change need to happen?

Today Open only switches page, so the landlord has to find the lease or property by hand. Each attention item already carries the lease or property id from Rust. The UI just drops it, so the fix is to hand that id once to the page being opened. Refreshing other pages after a save was dropped: every page already reloads from Rust when it opens.

## At a glance

- **Phases:** 1
- **Complexity:** Low (UI only, about 200–250 lines across 8 screen and test files)
- **Main risk:** the target stays around after use, so the lease is selected again or the panel reopens when the landlord comes back through the sidebar
- **Testing focus:** the right id for each item kind, the target used only once, a quiet fallback when the record is gone, and '+ Add' still working

## Order of work

```
Phase 1 — Change Overview Open to go to the record
```

```mermaid
graph TD
  P1["Change Overview Open to go to the record (overview-open-goes-to-record)"]
```

### Phase 1 — Change Overview Open to go to the record

Technical ID: `overview-open-goes-to-record` · UI navigation (Overview -> Shell -> Leases / Properties pages) · cross-cutting · small

**Goal** — Clicking Open on an Overview attention item lands on the record it names: a Holdover, EndingSoon or DraftToSign item opens Leases with that lease selected; an AddressNeedsReview item opens Properties with that property's 'Edit address' slide-over open.

**Why** — Today Open only switches page and the landlord has to find the record by hand. Each attention item already carries the lease or property id from Rust, so the app shell can hand that id once to the page it opens, and the page turns it into its own selection or slide-over. Both halves share one small piece of shell plumbing, so they are one small slice (about 200-250 lines, 9 files: 8 UI files plus decisions.md).

**Changes**

- In OverviewScreen.tsx define and export a type OpenTarget = {page:'Leases', leaseId:number} | {page:'Properties', propertyId:number}; change attentionView so each row carries target: OpenTarget built by narrowing on item.kind (holdover/endingSoon/draftToSign -> Leases + item.leaseId; addressNeedsReview -> Properties + item.propertyId) instead of opens: Page.
- Replace the Overview prop onNavigate(page) with onOpen(target: OpenTarget) and make the attention Open button call onOpen(row.target). Keep the other Overview navigation (if any) unchanged.
- In ShellScreen.tsx add one state value openTarget: OpenTarget | null. The Overview onOpen handler sets page = target.page, openRequest = 0 and openTarget = target. The existing navigate(next) (sidebar and any other page switch) clears openTarget to null, so returning via the sidebar shows no preselection.
- Pass openLeaseId = openTarget?.page === 'Leases' ? openTarget.leaseId : undefined to LeasesScreen only; leave the header '+ Add' openRequest counter untouched.
- In LeasesScreen.tsx add an optional prop openLeaseId?: number and seed the selection with useState(openLeaseId ?? null). The existing rule selected = shown.find(id) ?? shown[0] already waits for records and falls back to the first lease when the id no longer exists - add no extra code for either. Open no action panel; keep openRequest's draft-panel effect separate.
- In ShellScreen.tsx pass openPropertyId = openTarget?.page === 'Properties' ? openTarget.propertyId : undefined to PropertiesScreen (the same openTarget, cleared by navigate()).
- In PropertiesScreen.tsx add an optional prop openPropertyId?: number and seed the page-owned panel state with useState(openPropertyId != null ? {kind:'editAddress', propertyId: openPropertyId} : null). The slide-over already appears only once records load (PanelContent returns null until the property is found).
- After records load, if the panel is editAddress for a property id that is not in the loaded list, set the panel back to null, so a missing property falls back to today's plain page with no leftover panel state and no error.
- Keep the '+ Add property' openRequest effect unchanged so the header button still opens the add panel.
- Tests next to code: OverviewScreen.test - Open on each lease kind calls onOpen once with {page:'Leases', leaseId} (fixture ids 11,12,13) and Open on addressNeedsReview with {page:'Properties', propertyId:4}, still calling only get_overview_summary. LeasesScreen.test - with openLeaseId the lease's list item is aria-pressed and article 'Lease <id>' renders with All pressed; a missing id selects the first shown lease with no error; openRequest still opens the draft panel. PropertiesScreen.test - with openPropertyId (MIGRATED fixture id 2) dialog 'Edit address' is open after load and Escape closes it; a missing id gives no dialog and no error; openRequest still opens Add property. ShellScreen.test - harness lists contain lease 3 and a needs-review property plus an addressNeedsReview item; Open on each lands on the record; leaving via the sidebar and coming back shows the default lease and no dialog.
- Append decision lines to docs/roadmaps/rentbook/decisions.md: h13 extended (ShellScreen may pass a one-time, id-bearing open target to the page it mounts; the page still owns its selection and slide-over state; no router or central controller); cross-page refresh dropped (page switch remounts and reloads).
- Run the UI gates (npm --prefix ui run typecheck, test, build) during the phase and the full gate before calling it done.

**Files / areas**

- `ui/src/screens/LeasesScreen.test.tsx`
- `ui/src/screens/LeasesScreen.tsx`
- `ui/src/screens/OverviewScreen.test.tsx`
- `ui/src/screens/OverviewScreen.tsx`
- `ui/src/screens/PropertiesScreen.test.tsx`
- `ui/src/screens/PropertiesScreen.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/screens/ShellScreen.tsx`
- `docs/roadmaps/rentbook/decisions.md`

**How to verify**

- **Each attention item kind maps to the right page and id** — `grep -n "opens" ui/src/screens/OverviewScreen.tsx` finds no `opens: "Leases"` / `opens: "Properties"` fields and no `onNavigate(item.opens)` call; the Open → button calls the new onOpen prop with the row's target object
- **The Shell hands the target over once and forgets it on every other page switch** — In ShellScreen.tsx the existing `navigate` function (which today calls `setPage(next)` and `setOpenRequest(0)`) also sets the open target to null, and the Sidebar's onNavigate still goes through `navigate`
- **Leases selects the requested lease and falls back quietly** — LeasesScreen accepts an optional prop openLeaseId?: number, and the selectedId state starts from it (e.g. `useState<number | null>(openLeaseId ?? null)`); selection still goes through the existing rule that falls back to the first lease shown (`shown.find(...) ?? shown[0]`)
- **Properties opens Edit address for the requested property, once** — PropertiesScreen accepts an optional prop openPropertyId?: number, and the panel state starts as {kind:'editAddress', propertyId} from it; the existing PanelContent still returns null until the property is in the loaded list
- **The change stays in the four screens and their tests** — `git diff --stat main -- src-tauri crates ui/src/ipc ui/package.json ui/package-lock.json` prints nothing

**Done when** — Clicking Open on any Overview attention item lands on its record (lease selected, or Edit address slide-over open; today's page when the record is gone), proven by passing Vitest tests in OverviewScreen.test.tsx, ShellScreen.test.tsx, LeasesScreen.test.tsx and PropertiesScreen.test.tsx. Every check under *How to verify* meets its bar.

**Depends on** — nothing; it can start now.

**Guards**

- g4: no inline style is added; any styling uses className only, so the pinned CSP is unaffected.
- g7: the UI only forwards ids already returned by get_overview_summary; it computes no money or dates.
- g17: read docs/design-guide.md before editing the screens (it has no navigation rule); use the GLOSSARY terms Lease, Holdover and the existing UI words; tests live next to the screens; commit subject 'Horizon 33 — Overview Open goes to the record (Rentbook)'.
- g1: no Rust command change; command count stays 67.
- g2: no DTO or contract.ts change.
- g9: run the full gate (check-pins, fmt, clippy -D warnings, cargo test, ui typecheck/test/build) before reporting done.
- g12: no app launch; the hand check is the user's.
- g16: test fixtures use invented names and example.test emails only.
- g11: the slide-over keeps today's close behaviour (closing drops unsaved input without asking, h13); no window.confirm/alert/prompt.

<details><summary>Reference — full rubric</summary>

#### Each attention item kind maps to the right page and id (`attention-item-target-mapping`, minScore 8)

In OverviewScreen.tsx every AttentionItemDto kind becomes exactly one OpenTarget: holdover, endingSoon and draftToSign become {page:'Leases', leaseId:item.leaseId}, and addressNeedsReview becomes {page:'Properties', propertyId:item.propertyId}. The id is read from the DTO field and is never parsed back out of the row key or the label. 10 = the narrowing is exhaustive (TypeScript fails if a new kind is added) and each of the four kinds has its own test. 8 = correct mapping and tests for each kind. Below 7 = any kind maps to the wrong page or id, or the old page-only call is still there.

Pass criteria:
- `grep -n "opens" ui/src/screens/OverviewScreen.tsx` finds no `opens: "Leases"` / `opens: "Properties"` fields and no `onNavigate(item.opens)` call; the Open → button calls the new onOpen prop with the row's target object
- OverviewScreen.tsx exports a type OpenTarget that is a union of {page:'Leases'; leaseId:number} and {page:'Properties'; propertyId:number}, and attentionView builds it by narrowing on item.kind with no `default:` branch and no `as` cast
- OverviewScreen.test.tsx has a test where clicking Open → on the holdover, draftToSign and endingSoon rows (fixture leaseId 11, 12, 13) calls onOpen exactly once each with {page:'Leases', leaseId:<that id>}, and clicking Open → on the addressNeedsReview row calls it with {page:'Properties', propertyId:4}
- The same test file still asserts that the only command called is get_overview_summary (the Open click issues no IPC call)
- `npm --prefix ui test -- OverviewScreen` passes

Failure examples:
- endingSoon is grouped with addressNeedsReview in a fall-through switch, so it sends {page:'Leases', leaseId: undefined}
- The id is recovered with `Number(item.key.split('-')[1])` from the row key instead of item.leaseId / item.propertyId
- A test checks only that onOpen was called (toHaveBeenCalled) and not with which object, so a wrong id still passes
- The OpenTarget is built with `{ page: 'Leases', leaseId: (item as any).leaseId }`, hiding a missing-field bug from the type checker

#### The Shell hands the target over once and forgets it on every other page switch (`open-target-is-one-shot`, minScore 8)

ShellScreen holds the open target only between an Overview Open click and the page it mounts. Any sidebar navigation clears it, it reaches only the page it names, and it does not change the header '+ Add' openRequest counter. 10 = a Shell test proves both destinations and proves that leaving through the sidebar and coming back shows the default state for both Leases and Properties. 8 = both destinations plus the sidebar return checked for at least one page. Below 7 = the target survives a sidebar round trip, or one page gets the other page's id.

Pass criteria:
- In ShellScreen.tsx the existing `navigate` function (which today calls `setPage(next)` and `setOpenRequest(0)`) also sets the open target to null, and the Sidebar's onNavigate still goes through `navigate`
- LeasesScreen gets openLeaseId only when the target's page is 'Leases'; PropertiesScreen gets openPropertyId only when the target's page is 'Properties'; no other screen gets a new prop
- The Overview Open handler sets the page to the target's page and resets openRequest to 0, so the page does not also open its '+ Add' panel
- ShellScreen.test.tsx: clicking Open → on a lease attention item shows the Leases page with the list button `Lease <id>` aria-pressed="true"; clicking Open → on an addressNeedsReview item shows a dialog named 'Edit address'
- ShellScreen.test.tsx: after the Open landing, clicking another sidebar entry and then the same sidebar entry again shows the first lease selected (not the target) and no 'Edit address' dialog
- `npm --prefix ui test -- ShellScreen` passes

Failure examples:
- openTarget is cleared in the Overview handler but not in navigate(), so Overview → Open → Tenants → Leases via the sidebar still preselects the old lease
- The target is kept in a useRef that is never reset, so the Edit address panel opens again every time Properties is mounted
- openLeaseId is passed as `openTarget?.leaseId` without checking page, which only type-checks via a cast and can leak to the wrong page
- The Overview handler calls setOpenRequest(c => c + 1) to 'open' the page, so Leases opens the New draft lease panel on top of the selected lease

#### Leases selects the requested lease and falls back quietly (`leases-seeded-selection-and-fallback`, minScore 8)

LeasesScreen with openLeaseId shows that lease selected under the All filter once records load. A missing id falls back to today's behaviour: the first lease shown is selected, there is no error, and no action panel opens. The existing openRequest draft panel still works. 10 = all three cases tested, and selecting another lease after the deep link works normally. 8 = the three cases tested. Below 7 = the id is lost on load, or a missing id shows an error.

Pass criteria:
- LeasesScreen accepts an optional prop openLeaseId?: number, and the selectedId state starts from it (e.g. `useState<number | null>(openLeaseId ?? null)`); selection still goes through the existing rule that falls back to the first lease shown (`shown.find(...) ?? shown[0]`)
- LeasesScreen.test.tsx: rendered with openLeaseId of a lease that is not first in the list, after load the list button `Lease <id>` has aria-pressed="true", the detail `article` named `Lease <id>` is shown, and the 'All' filter chip has aria-pressed="true"
- LeasesScreen.test.tsx: rendered with an openLeaseId not in list_leases, the first lease's button is aria-pressed="true" and no role="alert" error is rendered
- LeasesScreen.test.tsx: openRequest still opens the draft lease slide-over when openLeaseId is also given, and no End lease / Change rent / Renew panel is open after a deep link alone
- Existing LeasesScreen tests that render without openLeaseId pass unchanged

Failure examples:
- The test uses the first lease in the fixture as the target, so it passes even if openLeaseId is ignored
- A useEffect calls setSelectedId(openLeaseId) on every records reload, so after the landlord picks another lease and saves an action the selection jumps back to the deep-linked one
- Missing-id handling adds a setError('Lease not found') branch, which shows an error the plan said must not appear
- The deep link also calls openPanel(...) for the lease's action, opening a slide-over the plan excludes

#### Properties opens Edit address for the requested property, once (`properties-edit-address-on-arrival`, minScore 8)

PropertiesScreen with openPropertyId shows the 'Edit address' slide-over for that property after records load. Escape closes it and it does not reopen. A missing id leaves the panel state null only after records have loaded, with no dialog and no error. The '+ Add property' openRequest still opens Add property. 10 = all of that is tested, including no reopen after a reload (for example after saving another panel). 8 = open, Escape, missing id and openRequest tested. Below 7 = the dialog never appears, or it reopens after it is closed.

Pass criteria:
- PropertiesScreen accepts an optional prop openPropertyId?: number, and the panel state starts as {kind:'editAddress', propertyId} from it; the existing PanelContent still returns null until the property is in the loaded list
- PropertiesScreen.test.tsx: rendered with openPropertyId 2 (the MIGRATED fixture), a dialog named 'Edit address' is visible after load; pressing Escape removes it and it is not shown again after the next render
- PropertiesScreen.test.tsx: rendered with an openPropertyId not in list_properties, no 'Edit address' dialog and no role="alert" error appear, and afterwards clicking the MIGRATED property's "Fix address" button still opens the "Edit address" slide-over
- The code that clears a missing-id panel runs only when records are not null, so it cannot clear the panel while list_properties is still pending (check that the test with a valid id still passes when list_properties resolves after a delay)
- PropertiesScreen.test.tsx: openRequest 1 still opens the 'Add property' slide-over

Failure examples:
- The missing-id cleanup runs against `records?.properties ?? []` before load, sees an empty list, and clears the panel every time, so a valid deep link never opens
- A useEffect keyed on [openPropertyId, records] re-opens Edit address after every reload, so it pops up again after the landlord saves a unit
- The panel is seeded but the stale editAddress state for a deleted property stays set, so a later openRequest race leaves no panel rendered
- The test only asserts the dialog appears, not that Escape closes it, missing a SlideOver onClose wiring bug

#### The change stays in the four screens and their tests (`ui-only-diff-scope`, minScore 7)

The phase sends only ids that get_overview_summary already returns. No Rust, IPC contract, dependency or router change is allowed. 10 = the diff touches only the listed screen/test files and decisions.md, adds no exported helper outside the screens, and adds no inline style. 8 = no Rust/contract/dependency change. Below 7 = any change under src-tauri/, crates/, ui/src/ipc/ or package files.

Pass criteria:
- `git diff --stat main -- src-tauri crates ui/src/ipc ui/package.json ui/package-lock.json` prints nothing
- `git diff --name-only main` lists only files among ui/src/screens/{Overview,Shell,Leases,Properties}Screen.tsx, their .test.tsx files, and docs/roadmaps/rentbook/decisions.md
- `git diff main -- ui/src | grep -n 'style={{'` finds no new inline style, and `grep -rn 'react-router\|useNavigate\|window.location' ui/src/screens` finds nothing new
- No test fixture added in the four test files uses a real-looking name or an email outside example.test / example.invalid

Failure examples:
- A `pageTarget` field is added to AttentionItemDto in contract.ts 'for convenience', which breaks the Rust–TS mirror rule
- A small router or URL hash (`window.location.hash = '#lease-3'`) is introduced to carry the id
- A shared `openTarget.ts` module is added and imported by unrelated screens, making the change wider than the plan

**Healer hint:** The likeliest failure is a target that lingers or never lands: openTarget not cleared in ShellScreen's navigate(), or the Properties missing-id cleanup running before records load. Clear the target in navigate() and guard the cleanup with `records !== null`, then rerun the ShellScreen and PropertiesScreen tests.

</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: AttentionItemDto carries the target ids | present. contract.ts:156-165 union: {kind:'addressNeedsReview', propertyId, addressLabel, tenantNames} / {kind:'holdover'/'draftToSign'/'endingSoon'(+daysLeft), leaseId, addressLabel, unitLabel, tenantNames}. overview.rs:38-44 serializes them. | ui/src/ipc/contract.ts | No Rust/command/DTO change; narrow on item.kind. |
| OverviewScreen: current Open wiring | Props {call, onNavigate:(page:Page)=>void} (:7-10); attentionView (:30-52) maps item to {key,tone,title,detail,opens:Page}; button :147 onClick={() => onNavigate(item.opens)}. | ui/src/screens/OverviewScreen.tsx | Replace opens with a target {page:'Leases', leaseId} / {page:'Properties', propertyId} and a new onOpen(target) callback. |
| ShellScreen: navigation and openRequest | page :36, openRequest :38; navigate(next) :45-48 sets page and openRequest 0; Sidebar and Overview share navigate (:150,:163); '+ Add' increments openRequest (:52); pages mount conditionally (:163-172), so a switch remounts and resets page state. | ui/src/screens/ShellScreen.tsx | Add one target state set by the Overview handler and cleared in navigate(); pass a one-shot prop to LeasesScreen / PropertiesScreen only; pages read it as initial state on mount. |
| conflict: lease filter reset is moot | Filter is local useState('All') (LeasesScreen.tsx:112) and the page remounts on every arrival; FILTERS.All shows every lease (:85). | ui/src/screens/LeasesScreen.tsx | No filter-reset code; at most a test that the deep-linked lease shows with All pressed. |
| LeasesScreen: selection model | selectedId useState(null) (:119); selected = shown.find(id) ?? shown[0] (:180-181); list item aria-pressed (:240); LeaseDetail renders article aria-label `Lease ${id}` (LeaseDetail.tsx:89); records load in an effect (:132-134). | ui/src/screens/LeasesScreen.tsx | Seed useState(openLeaseId ?? null); missing id falls back to shown[0] with no new code. |
| LeasesScreen: openRequest | Effect :141-143 opens draft panel when openRequest>0; Panel union :59-66 holds lease action panels (h14). | ui/src/screens/LeasesScreen.tsx | Keep the deep link separate from openRequest; it selects, opens no panel. |
| PropertiesScreen: Panel and openRequest | Panel union :27-32 incl {kind:'editAddress', propertyId}; openPanel :74-77; openRequest effect :79-81 opens addProperty; records load :61-72; panel renders when non-null (:129-141). | ui/src/screens/PropertiesScreen.tsx | Seed panel state at mount from the prop; panel stays page-owned (h13). |
| PropertiesScreen: wait and missing id | PanelContent returns null when the property is not found (:308-309); before load properties=[], so the slide-over appears once records arrive; a missing id renders nothing but leaves panel state non-null. | ui/src/screens/PropertiesScreen.tsx | Wait-for-data already handled; optionally clear the stale panel when the id is absent after load; test queryByRole('dialog') is null. |
| PropertiesScreen: slide-over naming | Card button reads 'Fix address' when needsReview else 'Edit' (:162-168); SlideOver/form titled 'Edit address' (:313-316); Escape/scrim/Cancel close, save via edit_property. | ui/src/screens/PropertiesScreen.tsx | Tests look for dialog 'Edit address'. |
| OverviewScreen.test: assertion must change | :121-137 asserts onNavigate called once with page per kind and only get_overview_summary called; fixture ALL_KINDS (:9-38) propertyId 4, leaseIds 11,12,13. | ui/src/screens/OverviewScreen.test.tsx | Update to the new callback + payload; keep the 'changes nothing' assertion. |
| ShellScreen.test harness | callAnswering (:56-67) per command; SUMMARY has one draftToSign leaseId 3; unlisted commands incl list_* resolve []; :160-166 checks only active page; :228-253 cover '+ Add property' and 'coming back opens no panel'. | ui/src/screens/ShellScreen.test.tsx | Deep-link shell tests need list data containing lease 3 and a needsReview property plus an addressNeedsReview item; test sidebar return shows no preselection. |
| LeasesScreen.test / PropertiesScreen.test harnesses | LeasesScreen.test WithDraftAction wrapper (:12-28) with fakeCall (leaseFixture.ts:70-82), helpers openLease(id), listedLeaseIds(); PropertiesScreen.test renderProperties(lists, answers, {tenants, leases, openRequest}) (:51-67), MIGRATED fixture id 2 needsReview (:30-42). | ui/src/screens/leaseFixture.ts | Add the new prop to the harnesses; test selection, fallback, no dialog for missing property, Escape closes. |
| guard g17 | design-guide.md has nothing on navigation/deep links; GLOSSARY has no 'attention item' term. | docs/design-guide.md | No guide constraint; no inline styles. |
| guard h13 decision | decisions.md:91: each page owns its slide-over state; ShellScreen only passes openRequest; no central controller. | docs/roadmaps/rentbook/decisions.md | ShellScreen carries only an id-bearing one-shot prop; record a decision extending h13. |
| guard g7/g9 | UI-only change; no money/date math; command count 67 and contract.ts untouched. |  | UI gates per phase plus the full g9 gate. |

## Repo guards this plan works under

| Guard | What it enforces | How this phase complies |
|---|---|---|
| g1 | Each command is in build.rs COMMANDS, generate_handler! and capabilities, pub async fn with spawn_blocking; src-tauri/tests/commands.rs pins the count (67). | no Rust command change; command count stays 67. |
| g2 | Every command and DTO is mirrored in ui/src/ipc/contract.ts; contract.test.ts checks it. | no DTO or contract.ts change. |
| g3 | No command parameter/result/field has a path type or a name containing path, dir or folder; errors redacted, no ids. | not touched |
| g4 | CSP pinned. Style with className; inline style only for data-driven widths. | no inline style is added; any styling uses className only, so the pinned CSP is unaffected. |
| g5 | #![forbid(unsafe_code)] in every crate root. | not touched |
| g6 | New migration file + MIGRATIONS bump, never edit an applied one, upgrade test; fixed match strings in mapping. | not touched |
| g7 | The UI never computes money or dates; it renders what commands return. | the UI only forwards ids already returned by get_overview_summary; it computes no money or dates. |
| g8 | rentbook-core normal deps are exactly thiserror and time. | not touched |
| g9 | Full gate: check-pins, fmt, clippy -D warnings, cargo test, ui typecheck, ui test, ui build. | run the full gate (check-pins, fmt, clippy -D warnings, cargo test, ui typecheck/test/build) before reporting done. |
| g10 | Every in-scope INV-X# has a test inv_x#_... | not touched |
| g11 | Confirmations follow the decisions; never window.confirm, alert or prompt. | the slide-over keeps today's close behaviour (closing drops unsaved input without asking, h13); no window.confirm/alert/prompt. |
| g12 | Never push; never launch the app or touch ~/Library/Application Support/app.rentbook.desktop; the user does all hand checks. | no app launch; the hand check is the user's. |
| g13 | No network; only tauri-plugin-dialog. | not touched |
| g14 | Dependencies pinned exactly; lockfiles committed. | not touched |
| g15 | Contexts talk via read ports; no SQL outside store/vault; local date only from LocalDateClock; leases never end automatically. | not touched |
| g16 | No real personal data in tests; invented names, example.test emails. | test fixtures use invented names and example.test emails only. |
| g17 | Read docs/design-guide.md before touching a screen; GLOSSARY terms; tests next to code; commit subject 'Horizon N - <what> (Rentbook)'. | read docs/design-guide.md before editing the screens (it has no navigation rule); use the GLOSSARY terms Lease, Holdover and the existing UI words; tests live next to the screens; commit subject 'Horizon 33 — Overview Open goes to the record (Rentbook)'. |

## Out of Scope

- Cross-page refresh (dropped by the user; page switch reloads; h20 stays).
- New attention kinds or Overview summary changes (h11/h12).
- Any Rust, command, DTO, store or migration change.
- URL/hash router, history or back button.
- Highlighting/animating the target (h15 blocker answered by select).
- Opening lease action panels (End, Change rent, Renew) from Overview (h14).
- Deep links from other pages.
- Fixing DraftLeaseForm/leaseDisplay ADR-0001 breaks.
- Running the app or the hand check (g12).
- Cross-page refresh after saves, payments, rent posts or write-offs - dropped by the user: every page reloads from Rust when it mounts (YAGNI: no real need)
- URL/hash router, history or back-button support - a one-time open target is enough and h13 rules out a central controller
- Scrolling the target into view or highlighting it - selection already answers where it is; revisit after the user's hand check
- Opening lease action panels (End lease, Change rent, Renew) straight from Overview - not asked for; End lease has its own confirmation rules (h14)
- Deep links from pages other than Overview - no second caller yet
- Fixing the ADR 0001 breaks in DraftLeaseForm.tsx and leaseDisplay.ts - unrelated to navigation

## Success Criteria

- (1) Open on a lease item navigates to Leases and LeasesScreen mounts with that leaseId selected; shown with the All filter, which is the default on every arrival. (2) Open on AddressNeedsReview navigates to Properties and its page-owned Panel opens {kind:'editAddress', propertyId}; Escape/scrim/Cancel/save behave as today. (3) A target id that no longer exists falls back to today's behaviour (first lease shown / no panel), no error. (4) Header '+ Add' openRequest still works; sidebar navigation shows no preselection; returning to a page does not reopen the target. (5) No Rust/command/DTO/store/migration change; command count stays 67; UI computes no money or dates. (6) Vitest next to code: OverviewScreen, ShellScreen, LeasesScreen, PropertiesScreen tests incl. missing-id fallback. (7) Full gate (repoGuards g9; CLAUDE.md g10) passes; hand check is the user's.
- Change Overview Open to go to the record: Clicking Open on any Overview attention item lands on its record (lease selected, or Edit address slide-over open; today's page when the record is gone), proven by passing Vitest tests in OverviewScreen.test.tsx, ShellScreen.test.tsx, LeasesScreen.test.tsx and PropertiesScreen.test.tsx.

## Candid Review

**Go.** Biggest worry: the first split into two phases was artificial, since they shared a commit subject and the second phase was about 30 source lines. You chose one phase. No size checks applied: nothing is stored and nothing grows.

## Alignment Preview

One concern was raised (phase count), and you resolved it by choosing one phase. You confirmed the assumptions list with no changes. One round.

## Quality Gate

Lite path, one critic pass: pass, 0 blockers, 0 majors. Four wording issues were fixed by hand: the file count in the rationale, a stale 'previous phase' reference, the em dash in the commit subject, and the 'Fix address' button label in one pass criterion. The success criteria now use this roadmap's own guard id (the full gate is g9) and say that 'All' is the default on arrival. Accepted debt: some entries in `deferred` repeat each other. No verification call was needed.

## Cost

7 helper calls against a lite-path budget of 7–9: memory brief (which also listed the repo guards), task analysis, discovery, phase split, candid review, rubrics, critic. No stage overran. Stage 3.5 (next-horizon brief) was skipped because nothing was cut for size; the deferred items are non-goals.

## Full analysis

**Domain shape:** technical. UI navigation plumbing carrying an existing id from Overview through ShellScreen into a page's selection or slide-over state; no business rule.

| Term | Meaning |
|---|---|
| attention item | An entry in Overview's attention list (AttentionItemDto) carrying a leaseId or propertyId. |
| Open | The attention item button; navigates to the item's page and target record. |
| deep-link target | Leases + leaseId, or Properties + propertyId. |
| open request | A one-shot page-specific prop ShellScreen passes to the mounted page; the page owns the resulting state (h13). |
| selected lease | LeasesScreen selectedId; falls back to the first lease shown. |
| lease filter | Leases page filter (default All). |
| Fix address slide-over | Properties Panel {kind:'editAddress', propertyId}. |
| fallback | Today's default when the target id no longer exists, with no error. |

**Assumptions**

- AttentionItemDto already carries leaseId (Holdover, EndingSoon, DraftToSign) and propertyId (AddressNeedsReview); no backend change.
- confirmed: cross-page refresh dropped — page switch remounts and reloads; h20 write-off rule stays.
- h13 stands: deep link is a one-shot page-specific request prop like openRequest, not a central panel controller or URL router.
- Default All filter shows Holdover/EndingSoon (Active) and DraftToSign (Draft) leases.
- Scroll-into-view optional; no highlight.
- Invented names, example.test emails in tests.
- confirmed: one phase, not two (user choice at the Alignment Preview).
- confirmed: the assumptions list shown at the preview (no Rust change, All filter on arrival, quiet fallback, no reselection on sidebar return, no scroll/highlight, no lease action panels).

**Risks**

- Breaking h13 by driving page panels from ShellScreen/Overview.
- One-shot request re-firing on re-render or return.
- Target id arrives before list data loads; selection/panel must wait for records.
- Target record gone; needs fallback.
- Collision with header '+ Add' openRequest.
- Scope creep into refresh or a router.
- Any command/DTO change trips g1/g2/g3.
