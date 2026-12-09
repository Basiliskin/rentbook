# Horizon 12 — Sidebar dashboard and Overview summary (Rentbook)

## Executive summary

### 🎯 What are we trying to achieve?

Replace the plain unlocked home screen with the sidebar dashboard the user chose from the prototype (variant A), and add an Overview page. The Overview shows monthly rent, occupancy, property and tenant counts, and a 'needs your attention' list — all worked out in Rust by one new read-only command; the screen only displays them. The slide-in edit panel and the Properties/Tenants/Leases restyles are the next horizon (13).

### 🧠 Why does this change need to happen?

The current UI is a heading with three buttons and inline forms, and the user found it dated. The prototype that was chosen computes its totals in the browser, which this project forbids (the UI never computes money or totals), so the figures need a tested Rust source before the new look can show them.

### At a glance

- Phases: 4
- Complexity: Medium
- Main risk: Moving every form into the slide-over panel means reworking PropertiesScreen, TenantsScreen and LeasesScreen and their tests. h11 behaviour (address refusals, preserved lines, the at-least-one-tenant check, email format, unit-spec ranges) could silently regress if a test is dropped rather than ported.
- Testing focus: status rules for rent and occupancy, the 60/61-day boundary and attention order, command registration and JSON shape, Locked/WrongState, ported shell tests, 0/0 and empty states

## Implementation plan

### Order of work

```
Phase 1 — Add the Overview summary query to core
        ↓  (the command wraps the core query)
Phase 2 — Add the Overview summary desktop command
        ↓  (independent UI frame; can run alongside the Rust phases)
Phase 3 — Replace the home screen with the sidebar shell
        ↓  (needs both the command and the shell)
Phase 4 — Add Overview page with figures and attention list
```

```mermaid
graph TD
  overview_summary_query["Add the Overview summary query to core (overview-summary-query)"]
  overview_summary_command["Add the Overview summary desktop command (overview-summary-command)"]
  sidebar_shell["Replace the home screen with the sidebar shell (sidebar-shell)"]
  overview_page["Add Overview page with figures and attention list (overview-page)"]
  overview_summary_query --> overview_summary_command
  overview_summary_command --> overview_page
  sidebar_shell --> overview_page
```

### Phase 1 — Add the Overview summary query to core

Technical ID: `overview-summary-query` · Overview (read-only view across Properties, Tenants and Leasing) · cross-cutting · medium

**Goal** — Compute the Overview summary in rentbook-core from the Properties, Tenants and Lease repository ports and today's date: monthly rent, occupied and total units, property and tenant counts, and the ordered attention items with their display labels and days left.

**Why** — The Overview page needs landlord figures, and the repo forbids the UI from computing totals, so they come from a tested Rust read-only query over the existing repository interfaces (ports), like arrears(). The 'rent a lease charges on a day' rule is today a private helper in the desktop app; it moves into the Lease type so the Overview total and the Leases list can never disagree. This is one small slice across layers, kept as one phase by the user's choice: a tiny Leasing domain method (Lease::rent_on), the Overview application query that is its first user, and a one-line switch in the desktop list_leases adapter.

**Changes**

- Add `pub fn rent_on(&self, day: Date) -> Money` to Lease in lease.rs. It returns rent_schedule().rent_for(RentPeriod::of(day)) and falls back to the first schedule entry when no entry covers that day, for example a lease that has not started yet. This is the exact behaviour of today's private current_rent.
- In src-tauri/src/commands/leases.rs, delete the private current_rent fn and make lease_row call lease.rent_on(today). LeaseRowDto.currentRent must not change, and the existing list_leases command tests must still pass.
- Test rent_on in crates/rentbook-core/tests/overview.rs: a day in the first rent period, a day after a rent change, a day before the start (first-entry fallback) and a holdover day; name it INV-L9.
- Create crates/rentbook-core/src/application/overview.rs with `pub fn overview_summary(properties: &dyn PropertyRepository, tenants: &dyn TenantRepository, leases: &dyn LeaseRepository, currency: Currency, today: Date) -> Result<OverviewSummary, AppError>`. Re-export it and its types from application/mod.rs.
- Define plain core structs. OverviewSummary has monthly_rent: Money, occupied_units, total_units, property_count, tenant_count and attention: Vec<AttentionItem>. AttentionItem is an enum: AddressNeedsReview{property_id, address_label}, Holdover{lease_id, unit_label, address_label, tenant_names}, EndingSoon{lease_id, unit_label, address_label, tenant_names, days_left}, DraftToSign{lease_id, unit_label, address_label, tenant_names}.
- Monthly rent: start from Money::zero(currency). Add lease.rent_on(today) for every lease whose status is Active, holdover included, using Money::checked_add. Report an overflow through the existing AppError path, wrapped as the existing billing money error, so the app maps it to the Domain catch-all. Add no new AppError variant.
- Occupancy: occupied = the number of distinct unit ids that have an Active lease. Total = the number of units across all properties. Signed, Draft, Ended and Cancelled leases count toward neither rent nor occupancy.
- Attention: holdover = lease.is_holdover(today). Ending soon = Active, not holdover, with days_left = (term.end - today).whole_days() in 0..=60. Draft to sign = status Draft. Address needs review = property.address().needs_review(). Use a fixed order: holdover, then needs review, then ending soon (soonest first), then draft. Within a kind, order by id.
- Build the labels in Rust. The unit label comes from the property's unit. The address label is a one-line 'street house-number, city', falling back to the first preserved line when the street is empty. Tenant names are the tenants' display names in tenant_ids order. A lease whose unit or tenant cannot be found fails the whole query through the existing AppError path, the same way arrears() does, so no row is silently dropped.
- Add crates/rentbook-core/tests/overview.rs over the in-memory doubles in tests/common with invented fixtures. Cover each figure; the empty vault (zero rent in the installation currency, 0/0 units, no items); day 60 in and day 61 out; holdover excluded from ending soon; Signed, Ended and Cancelled excluded from rent and occupancy; the attention order; and a Signed lease past its start (the open activation blocker) not counted. Name the rule tests with the next free ids (INV-L10 onward; INV-L9 is rent_on).

**Files / areas**

- `crates/rentbook-core/src/leasing/domain/lease.rs`
- crates/rentbook-core/src/application/overview.rs (new)
- `crates/rentbook-core/src/application/mod.rs`
- crates/rentbook-core/tests/overview.rs (new)
- `src-tauri/src/commands/leases.rs`

**How to verify**

- **Lease::rent_on reproduces the old current_rent exactly** — grep -n 'fn current_rent' src-tauri/src/commands/leases.rs returns nothing, and lease_row calls lease.rent_on(today)
- **Monthly rent and occupancy count only Active leases** — crates/rentbook-core/tests/overview.rs has tests showing Draft, Signed, Ended and Cancelled leases add nothing to monthly_rent or occupied_units, including a Signed lease whose start date has already passed
- **Attention items have the right kinds, window and order** — tests in crates/rentbook-core/tests/overview.rs show that a lease ending exactly 60 days after today is EndingSoon with days_left 60, one ending 61 days after today is absent, and one ending today is EndingSoon with days_left 0
- **Address, unit and tenant labels are built in Rust, and missing links fail** — a test asserts that an address with street, house number and city gives exactly "<street> <number>, <city>", and that one with no house number gives "<street>, <city>" with no double space

**Done when** — rentbook-core exports overview_summary (using the new Lease::rent_on, which list_leases also uses), proven by crates/rentbook-core/tests/overview.rs., and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately (after the preconditions below)

**Guards**

- g6: works out day counts with time::Date arithmetic and adds no chrono or other dependency to core
- g7: reads only through the existing repository ports, with no SQL in core
- g12: rule tests are named INV-L10 onward and use invented fixtures
- g13: ending soon and holdover only produce display items and never change a lease
- g8: phase closes with the Rust gates green
- g10: new module stays under the crate's #![forbid(unsafe_code)]
- g11: no dependency is added
- g15: list_leases behaviour is unchanged and its existing plain-fn TempDir tests are kept
- g1: adds no command; the 20 registered commands are untouched
- g2: LeaseRowDto and contract.ts are unchanged
- g5: list_leases still goes through with_store, so Locked behaviour is unchanged

<details><summary>Reference — full rubric</summary>

#### rent-on-matches-old-helper (min 8)

Lease::rent_on(day) in leasing/domain/lease.rs returns the schedule entry in effect for RentPeriod::of(day). When no entry covers the day, or the period cannot be formed, it falls back to the first schedule entry, exactly like the private current_rent in src-tauri/src/commands/leases.rs that this phase deletes. list_leases now calls it. 10 = every branch tested and the old helper gone; 8 = behaviour identical, with INV-L9 covering the four named days; below minScore = any change in behaviour.

Pass:
- grep -n 'fn current_rent' src-tauri/src/commands/leases.rs returns nothing, and lease_row calls lease.rent_on(today)
- rent_on never panics: it calls no unwrap()/expect() on RentPeriod::of(day) and keeps the first-entry fallback (the old code ended in `.unwrap_or_else(|| schedule.entries()[0].amount())`)
- crates/rentbook-core/tests/overview.rs has a test whose name contains inv_l9 covering a day in the first period, a day after a rent change, a day before the lease start and a holdover day past the term end
- the existing list_leases assertions in src-tauri/tests/commands.rs (current_rent 450_050 and the JSON containing "currentRent":450050) pass with no edit to those lines
- lease.rs imports nothing from src-tauri, rentbook-store or rentbook-vault (cargo tree -p rentbook-core shows only thiserror and time as normal deps)

Failures:
- rent_on calls RentPeriod::of(day).expect(...) or unwrap, so a date RentPeriod rejects makes it panic instead of falling back to the first entry
- rent_on returns Option<Money> and lease_row adds its own unwrap_or fallback, so the rule is split between core and the desktop app again
- rent_on is added but current_rent stays in leases.rs, so the two can drift apart
- INV-L9 tests only the in-period case and skips the before-start fallback

#### figures-follow-status-rules (min 8)

overview_summary starts from Money::zero(currency) and adds rent_on(today) with Money::checked_add for Active leases only, holdover included. Occupied units are the distinct unit ids that have an Active lease; total units are counted across all properties. 10 = every exclusion and the overflow path tested; 8 = every figure right, with the named exclusions tested; below minScore = any status counted wrongly.

Pass:
- crates/rentbook-core/tests/overview.rs has tests showing Draft, Signed, Ended and Cancelled leases add nothing to monthly_rent or occupied_units, including a Signed lease whose start date has already passed
- a test with two Active leases on the same unit id (or one Active and one holdover lease on another unit) proves occupied_units counts distinct unit ids, not leases
- an empty-vault test asserts monthly_rent == Money::zero(<the currency passed in>), occupied_units 0, total_units 0, property_count 0, tenant_count 0 and an empty attention list
- rent is added with Money::checked_add, and an overflow comes back as an Err through the existing AppError::Billing(BillingError::Money(..)) path; application/error.rs has no new AppError variant
- overview.rs calls no repository save/insert/update method and never changes a lease (each status stays as loaded)

Failures:
- monthly_rent uses `+` or saturating_add instead of checked_add, so an overflow silently wraps or clamps
- occupied_units counts Active leases, so a unit with two overlapping Active rows in a fixture is counted twice
- the empty-vault result uses a hard-coded currency instead of the currency argument
- a Signed lease past its start date is treated as Active because the test fixtures only check Draft and Ended

#### attention-order-and-window (min 8)

Attention items are built for four cases: holdover (Lease::is_holdover); ending soon (Active, not holdover, days_left = (term.end - today).whole_days() in 0..=60); draft to sign (status Draft); and address needs review (property.address().needs_review()). The order is fixed: holdover, then needs review, then ending soon with the soonest first, then draft, then by id within a kind. 10 = every boundary and tie-break tested; 8 = the order and the 60/61-day boundary tested; below minScore = a wrong window or an unstable order.

Pass:
- tests in crates/rentbook-core/tests/overview.rs show that a lease ending exactly 60 days after today is EndingSoon with days_left 60, one ending 61 days after today is absent, and one ending today is EndingSoon with days_left 0
- a holdover lease (Active, today after the term end) appears once as Holdover and never as EndingSoon
- a test with one item of each kind plus two ending-soon leases with different end dates asserts the full Vec order: Holdover, AddressNeedsReview, EndingSoon (fewer days_left first), DraftToSign
- two items of the same kind come out in id order, shown by a test that inserts its fixtures out of id order
- day counts use time::Date subtraction; cargo tree -p rentbook-core lists no chrono or other new crate

Failures:
- the window is written as 0..60, so a lease ending exactly 60 days out is dropped
- items are pushed in repository order and only sorted by kind, so two ending-soon leases appear in id order rather than soonest first
- a holdover lease also produces an EndingSoon item with a negative days_left
- a Signed lease ending within 60 days is reported as ending soon

#### labels-built-in-core (min 7)

Each AttentionItem carries ready-to-show labels: unit_label from the property's unit; address_label as 'street house-number, city', or the first preserved line when the street is empty; and tenant_names in tenant_ids order. A lease whose unit or tenant is missing fails the whole query with the existing not-found AppError, as arrears() does. 10 = every fallback and failure tested; 8 = the label formats and one missing-link failure tested.

Pass:
- a test asserts that an address with street, house number and city gives exactly "<street> <number>, <city>", and that one with no house number gives "<street>, <city>" with no double space
- a test with an empty street and preserved lines (a migrated needs-review address) asserts address_label equals the first preserved line
- a test with a lease listing tenant ids [3, 1] asserts tenant_names come back in that order, not sorted
- a test with a lease whose unit id belongs to no property returns Err(AppError::UnitNotFound(..)), and one with a missing tenant returns Err(AppError::TenantNotFound(..)); neither returns Ok with the row skipped
- OverviewSummary and AttentionItem are plain core types with no serde derive and no camelCase field names

Failures:
- address_label is always built as street + ' ' + house_number + ', ' + city, so a missing house number gives 'Herzl , Haifa'
- a migrated address with an empty street gives ', ' instead of its preserved line
- a lease whose tenant was not found is dropped by filter_map, so the dashboard silently hides it
- OverviewSummary derives Serialize, pulling the IPC concern into core

Healer hint: If a boundary test fails, make the ending-soon range inclusive (0..=60) and filter out holdover leases before the ending-soon check; if the list_leases tests fail, make rent_on's fallback match the old current_rent exactly, including when RentPeriod::of returns an error.

</details>

### Phase 2 — Add the Overview summary desktop command

Technical ID: `overview-summary-command` · Overview (read-only view across Properties, Tenants and Leasing) · interface · medium

**Goal** — Expose the Overview summary to the React UI as one read-only Tauri command that returns a camelCase data-transfer object (DTO), and mirror it in the TypeScript IPC contract.

**Why** — The UI can reach Rust only through registered Tauri commands, and the repo's tests require every command to be listed the same way in Rust, in the app permissions and in the TypeScript contract. This phase is the thin adapter between the core query and the UI, so the Overview page can call it.

**Changes**

- Create src-tauri/src/commands/overview.rs. Copy the list_leases_in pattern: get_overview_summary_in(session) calls session.with_store(|store, today| store.run(|tx| ...)) and calls overview_summary with tx.properties(), tx.tenants(), tx.parts().0, store.installation() and today. The #[tauri::command] get_overview_summary takes no arguments besides the managed session.
- Define OverviewSummaryDto (monthlyRent as i64 minor units, currency, occupiedUnits, totalUnits, propertyCount, tenantCount, attention). Define AttentionItemDto with kind ('addressNeedsReview' | 'holdover' | 'endingSoon' | 'draftToSign'), propertyId or leaseId, addressLabel, unitLabel, tenantNames and daysLeft. Map them from the core structs. Add no new ErrorKind.
- Register the command in build.rs COMMANDS, in the generate_handler! list in lib.rs and as allow-get-overview-summary in capabilities/default.json. Change the hard-coded count in registered_declared_and_permitted_commands_are_the_same_list from 20 to 21.
- In src-tauri/tests/commands.rs, add plain-fn TempDir tests that use session_on with a FixedClock day. Cover a populated vault returning the expected DTO, an empty vault, a Locked vault returning Locked, and a Recovered session returning WrongState.
- In ui/src/ipc/contract.ts, add the OverviewSummaryDto and AttentionItemDto types, `get_overview_summary: { args: NoArgs; result: OverviewSummaryDto }` and `get_overview_summary: []` in COMMAND_ARG_KEYS, so the existing contract.test.ts passes unchanged.
- Run the Rust gates, then cd ui && npm run typecheck && npm test.

**Files / areas**

- src-tauri/src/commands/overview.rs (new)
- `src-tauri/src/commands/mod.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/build.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/tests/commands.rs`
- `ui/src/ipc/contract.ts`

**How to verify**

- **get_overview_summary is registered in all three lists and in the TS contract** — src-tauri/tests/commands.rs reads `assert_eq!(declared.len(), 21);` (it read 20 before this phase)
- **OverviewSummaryDto serializes in camelCase with money as minor units** — a test in src-tauri/tests/commands.rs serializes a populated OverviewSummaryDto with serde_json::to_string and compares it to an exact JSON string literal, as the existing LeaseRowDto JSON test does
- **The command is a thin adapter that respects session state** — src-tauri/src/commands/overview.rs contains no SQL string, no sum or fold over rents and no day arithmetic; it only calls overview_summary and maps structs to DTOs

**Done when** — The registered get_overview_summary Tauri command (21 commands) returns OverviewSummaryDto and is mirrored in ui/src/ipc/contract.ts, with Rust command tests and contract.test.ts passing., and every check under *How to verify* passes its bar.

**Depends on** — Add the Overview summary query to core

**Guards**

- g1: adds the command identically to build.rs COMMANDS, generate_handler! and capabilities/default.json, and changes the asserted count from 20 to 21 in the same change
- g2: mirrors the command and its DTO in contract.ts with NoArgs, so COMMAND_ARG_KEYS matches lib.rs; ERROR_KINDS is unchanged
- g4: money crosses IPC as integer minor units plus a currency string
- g5: with_store makes the command return Locked after a lock, and a test covers it
- g7: the command only calls core through the unit-of-work transaction and contains no SQL
- g15: tests are plain fns over TempDir; no new ErrorKind is added, and an overflow maps to Domain
- g8: phase closes with the Rust gates green
- g3: the command is Rust; it is what keeps totals out of the UI
- g9: contract.ts change keeps npm typecheck and npm test green
- g10: new module stays under #![forbid(unsafe_code)]
- g11: no dependency is added
- g12: command tests use invented fixtures and Argon2Params::insecure_for_tests()

**Rollback** — Remove the command from the three registration lists and contract.ts, change the asserted count back to 20, and delete commands/overview.rs. No stored data changes.

<details><summary>Reference — full rubric</summary>

#### registered-everywhere-once (min 8)

The command appears once in build.rs COMMANDS, once in the lib.rs generate_handler! list and as allow-get-overview-summary in capabilities/default.json. In contract.ts it is in the command map with NoArgs and in COMMAND_ARG_KEYS with []. The asserted count goes from 20 to 21. 10 = every list updated and both test suites green with no other test edited; 8 = registered and counted correctly.

Pass:
- src-tauri/tests/commands.rs reads `assert_eq!(declared.len(), 21);` (it read 20 before this phase)
- grep get_overview_summary finds the name once in src-tauri/build.rs and inside the generate_handler! list in src-tauri/src/lib.rs, and grep allow-get-overview-summary src-tauri/capabilities/default.json returns one line
- ui/src/ipc/contract.ts has `get_overview_summary: { args: NoArgs; result: OverviewSummaryDto }` and `get_overview_summary: []` in COMMAND_ARG_KEYS
- git diff shows no change to ui/src/ipc/contract.test.ts in this phase, and `cd ui && npm test` passes
- git diff shows no change to the ErrorKind enum in src-tauri/src/error.rs or to ERROR_KINDS in contract.ts

Failures:
- the command is added to lib.rs and contract.ts but not build.rs, so its permission is never generated and the app denies the call at runtime while the unit tests pass
- the count is raised to 21 but capabilities/default.json still lacks allow-get-overview-summary
- contract.ts declares args as { today: string }, so COMMAND_ARG_KEYS no longer matches the Rust signature

#### dto-shape-and-money (min 8)

OverviewSummaryDto and AttentionItemDto serialize with serde camelCase. monthlyRent is i64 minor units sent with a currency code string. Each attention item is a flat object whose kind is one of 'addressNeedsReview' | 'holdover' | 'endingSoon' | 'draftToSign'. The TypeScript types in contract.ts match field for field. 10 = an exact JSON string test pins the shape; 8 = field-level asserts cover every field.

Pass:
- a test in src-tauri/tests/commands.rs serializes a populated OverviewSummaryDto with serde_json::to_string and compares it to an exact JSON string literal, as the existing LeaseRowDto JSON test does
- the JSON has monthlyRent as an integer (e.g. 450050), currency as a code string (e.g. "ILS"), and the keys occupiedUnits, totalUnits, propertyCount, tenantCount and attention
- each attention entry has kind spelled exactly addressNeedsReview, holdover, endingSoon or draftToSign; endingSoon entries have daysLeft; leaseId or propertyId names the target
- every field of the Rust DTOs appears with the same name and a matching type in OverviewSummaryDto/AttentionItemDto in ui/src/ipc/contract.ts, and npm run typecheck passes

Failures:
- AttentionItemDto is a serde externally-tagged enum, so the JSON comes out as {"EndingSoon":{...}} while contract.ts expects a kind field
- kind serializes as "ending_soon" or "EndingSoon" because rename_all was applied to the fields but not to the enum variants
- monthlyRent is sent as a formatted string or an f64, breaking the integer-minor-units rule
- tenantNames is one joined string in Rust but string[] in contract.ts

#### thin-adapter-session-states (min 8)

get_overview_summary_in goes through session.with_store and the store's unit-of-work run. It calls rentbook-core's overview_summary with tx.properties(), tx.tenants(), tx.parts().0, store.installation() and the session's today, and only maps the result. 10 = all four session cases tested with a FixedClock date; 8 = the populated, Locked and WrongState cases tested.

Pass:
- src-tauri/src/commands/overview.rs contains no SQL string, no sum or fold over rents and no day arithmetic; it only calls overview_summary and maps structs to DTOs
- a plain-fn TempDir test uses session_on with a fixed date and asserts the populated DTO, including a daysLeft value that depends on that date
- a test locks the session and asserts the command returns ErrorKind::Locked (the existing message is "the vault is locked")
- a test on a Recovered session asserts ErrorKind::WrongState (with_store's existing message is "set a new password before opening your records")
- an empty-vault test asserts monthlyRent 0 in the installation currency and an empty attention list
- a core AppError maps through the existing CommandError conversion, so an overflow comes back as ErrorKind::Domain; no new ErrorKind is added

Failures:
- the command reads today from time::OffsetDateTime::now_local instead of the with_store date, so the FixedClock test passes only on the day it was written
- the command opens its own store or reaches the store directly, bypassing with_store, so it does not return Locked after a lock
- the populated test asserts only monthlyRent and skips attention, so a broken label mapping still passes
- the Recovered case is not tested and the command returns Locked there

Healer hint: If the count test or contract.test.ts fails, one list is missing the new name: add get_overview_summary to build.rs COMMANDS, generate_handler!, capabilities/default.json and contract.ts together. If the JSON differs, add #[serde(rename_all = "camelCase")] to the DTO structs and send kind as its own field instead of serializing a Rust enum.

</details>

### Phase 3 — Replace the home screen with the sidebar shell

Technical ID: `sidebar-shell` · Desktop UI shell · interface · medium

**Goal** — After unlock, show the Variant A sidebar layout: a dark sidebar with Overview, Properties, Tenants and Leases, a 'Vault unlocked' badge with 'Auto-locks after 15 min idle', a 'Lock now' button and a 'Rentbook / <Page>' header. The existing Properties, Tenants and Leases screens render unchanged inside it.

**Why** — The user chose the prototype's Variant A sidebar dashboard as the new app layout. The shell is the frame every later page and slide-over panel lives in, so it lands on its own first, hosting today's screens as they are. It needs no new Rust, so it can be built alongside the Rust phases.

**Changes**

- Read the prototype with `git show prototype/ui-shell-variants:ui/src/prototype/ui-shell/VariantA.tsx` and `...:prototype.css` as a visual reference only. Never merge or cherry-pick that branch.
- Create Sidebar.tsx (nav items, the 'Vault unlocked' badge with the 'Auto-locks after 15 min idle' note, and a 'Lock now' button that calls the existing lock command through the passed call prop), PageHeader.tsx (a 'Rentbook / <Page>' breadcrumb and an h1 title) and ShellScreen.tsx. ShellScreen holds the current page in its own state and renders the existing PropertiesScreen, TenantsScreen or LeasesScreen unchanged. It keeps the activationWarning alert visible above the page. The Overview nav item is added in the next phase, so until then the shell opens on Properties, as Home does today.
- Point App.tsx's 'home' view at ShellScreen with the same props HomeScreen got (call, onLocked, activationWarning), so Locked handling through guardedCall and auto-lock behave exactly as before. Delete HomeScreen.tsx and port the cases in HomeScreen.test.tsx into ShellScreen.test.tsx: navigation between pages, Lock now calling lock and onLocked, and the activationWarning shown.
- Update App.test.tsx: assert the 'Vault unlocked' badge text instead of the old heading, and click 'Lock now' instead of 'Lock'.
- Styles: add styles/tokens.css (the prototype's :root design tokens, with font-family using system fonts only and no 'Inter' file or remote font) and styles/screens/shell.css (only the .va-* sidebar, badge and header rules this phase uses, renamed to shell-* classes). Import both from styles/index.css. Scope base.css's `.app { padding: 2rem }` so the full-height sidebar grid has no padding while Setup, Unlock and Recovery keep their look. Delete screens/home.css and its import once it is dead. Do not port the prototype's Variant B/C, switcher, pill, table or avatar rules.
- Run cd ui && npm run typecheck && npm test && npm run build.
- Port all eight HomeScreen.test.tsx cases (Lock, Lock on an already locked vault, failed lock, activation warning shown and absent, opens on Properties, Tenants and Leases switching) into ShellScreen.test.tsx.

**Files / areas**

- ui/src/screens/ShellScreen.tsx (new)
- ui/src/screens/Sidebar.tsx (new)
- ui/src/screens/PageHeader.tsx (new)
- ui/src/screens/ShellScreen.test.tsx (new)
- ui/src/screens/HomeScreen.tsx and HomeScreen.test.tsx (removed)
- `ui/src/App.tsx`
- `ui/src/App.test.tsx`
- ui/src/styles/ (index.css, base.css, tokens.css new, screens/shell.css new, screens/home.css removed)

**How to verify**

- **ShellScreen fully replaces HomeScreen with the same props** — ui/src/screens/HomeScreen.tsx, ui/src/screens/HomeScreen.test.tsx and ui/src/styles/screens/home.css do not exist, and grep -rn 'HomeScreen\|home.css\|home-title' ui/src returns nothing
- **Sidebar navigation and page header are accessible and unambiguous** — ShellScreen.test.tsx asserts that the active nav button has aria-current="page" and the others do not, for Properties, Tenants and Leases
- **Styles are local, CSP-safe and do not restyle the other screens** — grep -rnE 'url\(|@font-face|https?://|Inter' ui/src/styles returns no new matches, and font-family in tokens.css lists only system font names
- **Locking and auto-lock behave exactly as before** — ShellScreen and Sidebar call the lock command only through the call prop; ui/src/screens/ShellScreen.tsx and Sidebar.tsx import neither invoke nor @tauri-apps/api

**Done when** — ShellScreen replaces HomeScreen after unlock, with a sidebar, badge, Lock now and page header around the unchanged Properties, Tenants and Leases screens, covered by ShellScreen.test.tsx., and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately (after the preconditions below)

**Guards**

- g3: the shell only navigates and displays; it computes nothing
- g4: no remote fonts, icon fonts or URLs; icons are Unicode glyphs or CSS; no <style> tags and the CSP is untouched
- g5: ShellScreen keeps its page state locally, so a Locked error that unmounts it resets it; the global keydown/pointerdown/wheel listeners in activity.ts still call record_activity
- g9: tests use Vitest with invoke mocked and call passed as a prop; typecheck, test and build stay green
- g2: no IPC contract change in this phase

<details><summary>Reference — full rubric</summary>

#### shell-replaces-home (min 8)

App.tsx's 'home' view renders ShellScreen with call, onLocked and activationWarning. HomeScreen.tsx, HomeScreen.test.tsx and screens/home.css are deleted, with nothing still importing them. Every HomeScreen test case has an equivalent in ShellScreen.test.tsx. 10 = every old case ported plus anything the new layout adds; 8 = every old case ported.

Pass:
- ui/src/screens/HomeScreen.tsx, ui/src/screens/HomeScreen.test.tsx and ui/src/styles/screens/home.css do not exist, and grep -rn 'HomeScreen\|home.css\|home-title' ui/src returns nothing
- ui/src/App.tsx imports ShellScreen and passes it call, onLocked and activationWarning
- ShellScreen.test.tsx covers: Lock now calls the lock command and then onLocked; a lock that fails with Locked still calls onLocked; a lock that fails for another reason stays on the shell and shows an alert; activationWarning is shown as role=alert and is absent when null; the shell opens on Properties; the Tenants and Leases nav items switch the page
- ui/src/App.test.tsx clicks a button named "Lock now" (before this phase it clicked "Lock") and checks for the 'Vault unlocked' badge text instead of a heading
- cd ui && npm run typecheck && npm test && npm run build passes

Failures:
- ShellScreen ports the happy-path Lock test but drops the 'Lock on an already locked vault still leaves Home' and 'a failed lock stays on Home and says so' cases
- home.css is deleted but its @import line stays in styles/index.css, which breaks the build
- App.test.tsx still queries heading("Vault unlocked") and passes only because a leftover h1 was kept

#### nav-and-header-accessible (min 7)

The sidebar is a <nav> with an accessible name, and its items are buttons with aria-current="page" on the active page. PageHeader shows a 'Rentbook / <Page>' breadcrumb and one h1 page title. Tests must still be able to tell the h1 apart from each hosted screen's own h2. 10 = tests query by role and name with no ambiguity; 8 = aria-current and the h1 tested for each page.

Pass:
- ShellScreen.test.tsx asserts that the active nav button has aria-current="page" and the others do not, for Properties, Tenants and Leases
- after a nav click, screen.getByRole('heading', { level: 1 }) has that page's name and the breadcrumb reads 'Rentbook / <Page>'
- tests never use getByText('Properties') alone, which would also match the nav button and the screen's existing <h2 id="properties-title">Properties</h2>; they query by role and heading level
- the badge shows the text 'Vault unlocked' and the note 'Auto-locks after 15 min idle', and 'Lock now' is a <button type="button">

Failures:
- nav items are <a href="#"> or <div onClick>, so they cannot be reached by keyboard and have no aria-current
- a test calls getByRole('heading', { name: 'Properties' }) and throws because both the PageHeader h1 and the PropertiesScreen h2 match
- the breadcrumb is hard-coded to 'Rentbook / Properties' and does not change when the page changes

#### csp-safe-scoped-styles (min 7)

tokens.css and screens/shell.css hold only the Variant A rules this phase uses, renamed to shell-*. Fonts are system fonts. No remote URL, @font-face, <style> tag or inline style string is added. base.css's `.app { padding: 2rem }` is scoped so Setup, Unlock and Recovery keep their padding while the shell fills the window. 10 = no unused rules and the padding scoping checked; 8 = CSP-safe with correct scoping.

Pass:
- grep -rnE 'url\(|@font-face|https?://|Inter' ui/src/styles returns no new matches, and font-family in tokens.css lists only system font names
- grep -rn '<style' ui/src and grep -rn 'va-' ui/src/styles return nothing
- ui/src/styles/base.css no longer applies `padding: 2rem` to the shell's root element (it is scoped, e.g. to a class the shell does not use), while the Setup, Unlock and Recovery screens still sit in a padded container
- ui/src/styles/index.css imports tokens.css and screens/shell.css and no longer imports screens/home.css
- git diff shows no change to the CSP in src-tauri/tauri.conf.json

Failures:
- the prototype CSS is copied wholesale, bringing in the Variant B/C, switcher and avatar rules with their .va- names
- tokens.css keeps font-family: 'Inter', ..., naming a font the app never ships and the CSP would block
- `.app { padding: 2rem }` is deleted outright, so the Unlock screen loses its padding

#### lock-and-activity-preserved (min 7)

ShellScreen keeps the current page in its own state and sends Lock now through the call prop. It does not interfere with App's guardedCall or the global activity listeners, so a Locked error still returns to Unlock and a fresh unlock opens a fresh shell. 10 = an App-level test proves the page resets after a lock and unlock; 8 = the existing App lock and auto-lock tests pass with only the button name and badge text changed.

Pass:
- ShellScreen and Sidebar call the lock command only through the call prop; ui/src/screens/ShellScreen.tsx and Sidebar.tsx import neither invoke nor @tauri-apps/api
- the existing App.test.tsx auto-lock and idle tests pass with no change other than 'Lock' -> 'Lock now' and the heading check -> badge text
- ShellScreen adds no keydown/pointerdown/wheel listener of its own and does not stop those events from propagating (ui/src/activity.ts is unchanged)
- the current page is held in a useState inside ShellScreen, not in App or in a module-level variable

Failures:
- the current page is stored in App.tsx or localStorage, so after auto-lock and unlock the shell reopens on the last page with stale data
- Sidebar imports invoke directly for the lock call, so tests with a mocked call prop no longer see it
- Lock now's catch swallows a Locked error without calling onLocked

Healer hint: The most likely failure is a test or import that still points at HomeScreen, home.css, the old 'Lock' button or the 'Vault unlocked' heading: grep ui/src for those names and update App.test.tsx and styles/index.css together.

</details>

### Phase 4 — Add Overview page with figures and attention list

Technical ID: `overview-page` · Desktop UI shell · interface · medium

**Goal** — Add the Overview page, which the shell now opens on. It shows four KPI cards (monthly rent, occupancy as occupied/total with a bar, properties with a unit-count hint, and tenants) and the 'needs your attention' list. Each item has an 'Open' action that goes to the related page, and there is an empty state. Every figure and label comes from get_overview_summary.

**Why** — The Overview is the dashboard's landing page and the reason the summary command exists. It must display only the Rust-computed figures and labels, never sum anything itself. Without this phase the new command has no consumer.

**Changes**

- Create OverviewScreen.tsx. It loads get_overview_summary through the call prop on mount. It renders monthlyRent with the existing formatMinor helper; if formatMinor is private to LeasesScreen, export it from a small shared module such as ui/src/screens/money.ts. It renders occupancy as `occupied / total` with a bar whose width is a React style prop that is 0 when totalUnits is 0, so it is never NaN. It also renders property count with a units hint, tenant count, and the attention items using the Rust-built addressLabel, unitLabel, tenantNames and daysLeft. The UI chooses only the tone and wording per kind.
- Give each attention item an 'Open' button that calls an onNavigate(page) prop: addressNeedsReview goes to Properties, and the lease kinds go to Leases. It only navigates; there are no end, renew or rent-change actions. Show an empty state when attention is empty.
- In ShellScreen, add the Overview nav item and make Overview the default page after unlock. Pass onNavigate so 'Open' switches pages.
- Add OverviewScreen.test.tsx with a mocked call covering KPI rendering from summary data, every attention kind with its label and days left, 'Open' navigation, the empty state and 0/0 units. Update ShellScreen.test.tsx so the shell opens on Overview, and give App.test.tsx's default mock an answer for get_overview_summary.
- Add styles/screens/overview.css (KPI card, bar and attention-list rules ported from the prototype's .va-* and .card rules) and import it from styles/index.css, keeping it well under 400 lines.
- Run cd ui && npm run typecheck && npm test && npm run build. Then ask the user for the success-definition manual tauri:dev check of the dashboard against a real vault, as a step inside this phase.
- App.test.tsx's default mock answers get_overview_summary with a full OverviewSummaryDto (monthlyRent, attention items with daysLeft, addressLabel, unitLabel, tenantNames).

**Files / areas**

- ui/src/screens/OverviewScreen.tsx (new)
- ui/src/screens/OverviewScreen.test.tsx (new)
- `ui/src/screens/ShellScreen.tsx`
- `ui/src/screens/ShellScreen.test.tsx`
- `ui/src/App.test.tsx`
- ui/src/styles/screens/overview.css (new), ui/src/styles/index.css
- ui/src/screens/LeasesScreen.tsx (imports the shared formatMinor instead of its private copy)
- ui/src/screens/money.ts (new — shared formatMinor)

**How to verify**

- **The page shows Rust's figures and computes nothing** — ui/src/screens/OverviewScreen.tsx contains no .reduce( and no Date arithmetic, and calls no command besides get_overview_summary (no list_leases, list_properties or list_tenants)
- **Empty state and zero units render safely** — OverviewScreen.test.tsx renders a summary with totalUnits 0 and occupiedUnits 0 and asserts that the bar element's style.width is '0%' (or 0) and the text reads '0 / 0'
- **Every attention kind renders, and Open only navigates** — OverviewScreen.test.tsx uses one summary containing all four kinds and asserts each item's addressLabel, unitLabel and tenantNames text appears
- **Overview is the default page and the App tests stay green** — the beforeEach mock in ui/src/App.test.tsx returns a full OverviewSummaryDto for get_overview_summary instead of falling through to `return Promise.resolve(undefined);`

**Done when** — OverviewScreen is the shell's default page and renders the KPI cards and attention list from get_overview_summary, covered by OverviewScreen.test.tsx., and every check under *How to verify* passes its bar.

**Depends on** — Add the Overview summary desktop command, Replace the home screen with the sidebar shell

**Guards**

- g3: every figure, label and day count comes from the DTO; the UI only formats minor units and computes the bar width ratio
- g4: the bar width is a React style prop (set through the CSSOM), with no style attribute string, <style> tag or CSP change; no remote assets
- g5: Locked from get_overview_summary goes through App's guardedCall back to Unlock
- g13: 'Open' only navigates; nothing ends or changes a lease
- g9: typecheck, Vitest with invoke mocked and call as a prop, and build stay green

<details><summary>Reference — full rubric</summary>

#### ui-only-formats (min 8)

OverviewScreen shows monthlyRent, occupiedUnits/totalUnits, propertyCount, tenantCount and every attention item's addressLabel, unitLabel, tenantNames and daysLeft exactly as get_overview_summary returns them. The only client-side arithmetic is formatting minor units and the bar width ratio. 10 = tests use numbers the UI could not derive and assert them verbatim; 8 = every KPI and label asserted from mock data.

Pass:
- ui/src/screens/OverviewScreen.tsx contains no .reduce( and no Date arithmetic, and calls no command besides get_overview_summary (no list_leases, list_properties or list_tenants)
- OverviewScreen.test.tsx mocks get_overview_summary with figures that no mocked list could add up to (e.g. monthlyRent 123456, occupied 3 of 7) and asserts '1234.56 <currency>' and '3 / 7' appear
- daysLeft is shown as the DTO gives it: a test with daysLeft 0 shows the zero-days wording, not 'NaN' or an empty string
- monthlyRent is formatted with the same formatMinor the Leases list uses (one shared function, e.g. exported from ui/src/screens/money.ts), and LeasesScreen.tsx imports it instead of keeping a private copy

Failures:
- OverviewScreen recomputes days left from an end date with new Date(), so it drifts from Rust's value across a time zone or midnight
- formatMinor is copy-pasted into OverviewScreen.tsx, leaving two money formatters that can diverge
- a test uses figures that happen to equal a sum of the mocked list data, so a UI that adds up lists would also pass

#### empty-and-zero-units (min 7)

When attention is empty the page shows an empty-state message instead of an empty list. When totalUnits is 0 the occupancy bar width is 0 (set as a React style prop, never NaN or Infinity). Loading and load errors are handled. 10 = the empty, 0/0 and error cases all tested; 8 = the empty state and 0/0 tested.

Pass:
- OverviewScreen.test.tsx renders a summary with totalUnits 0 and occupiedUnits 0 and asserts that the bar element's style.width is '0%' (or 0) and the text reads '0 / 0'
- a test with attention: [] asserts the empty-state text is shown and there is no 'Open' button
- the bar width is set with a style={{ width: ... }} object prop; OverviewScreen.tsx has no setAttribute('style', ...), no style string and no <style> element
- a test where get_overview_summary rejects with a non-Locked error shows a role=alert message instead of a blank page

Failures:
- width is computed as `${(occupied / total) * 100}%`, so 0/0 gives 'NaN%', and the tests only cover a non-empty vault
- the empty state shows while the summary is still loading, flashing an empty-state message before the data arrives
- a rejected call leaves the page stuck on a loading spinner

#### attention-kinds-and-open (min 8)

Each of the four kinds shows its Rust-built labels with a tone and wording chosen per kind. Its 'Open' button calls onNavigate with Properties for addressNeedsReview and with Leases for holdover, endingSoon and draftToSign, and calls no other command. 10 = all four kinds and all four Open targets tested; 8 = every kind rendered and both navigation targets tested.

Pass:
- OverviewScreen.test.tsx uses one summary containing all four kinds and asserts each item's addressLabel, unitLabel and tenantNames text appears
- clicking 'Open' on the addressNeedsReview item calls onNavigate with 'Properties', and on each lease kind calls onNavigate with 'Leases'
- after the Open clicks, the call mock has received no command other than get_overview_summary (no end, activate or update command)
- ShellScreen.test.tsx asserts that the shell opens on Overview (the Overview nav item has aria-current="page") and that an Open click switches the active page

Failures:
- the switch on kind has no case for draftToSign, so those items render with no label, and the tests cover only holdover and endingSoon
- Open for addressNeedsReview goes to Leases because the mapping sends every kind to Leases by default
- tenantNames is rendered with String(array), giving 'Dana,Avi' with no space after the comma

#### shell-default-and-app-mock (min 7)

ShellScreen adds the Overview nav item first and opens on it after unlock. App.test.tsx's default mock answers get_overview_summary with a valid summary, because its fallback today resolves undefined. styles/screens/overview.css is imported and stays under 400 lines. 10 = no App test relies on undefined data; 8 = every suite green with the mock added.

Pass:
- the beforeEach mock in ui/src/App.test.tsx returns a full OverviewSummaryDto for get_overview_summary instead of falling through to `return Promise.resolve(undefined);`
- npm test output shows no 'Cannot read properties of undefined' error from OverviewScreen when App tests render it after unlock
- wc -l ui/src/styles/screens/overview.css reports under 400 lines, and ui/src/styles/index.css imports it
- cd ui && npm run typecheck && npm test && npm run build passes

Failures:
- App.test.tsx is not updated, so OverviewScreen reads summary.attention on undefined and every App test that unlocks throws
- the Overview nav item is added but the page state still starts on 'Properties'
- OverviewScreen falls back with summary?.monthlyRent ?? 0, which hides the missing mock and shows a fake 0 rent

Healer hint: If App tests break after unlock, add a get_overview_summary answer to App.test.tsx's default mock; if a 0/0 test shows NaN, compute the bar ratio as totalUnits === 0 ? 0 : occupied / total.

</details>

**Preconditions (not phases):** horizon 11 is committed (only when the user asks) and the user has done the owed horizon-10/11 manual tauri:dev check.

## Discovery findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: repository ports listing all records | present — PropertyRepository::all() (Property has units() and address().needs_review()/preserved_lines()), TenantRepository::all(), and LeaseRepository::all() all exist. UnitOfWorkTransaction gives them through tx.properties(), tx.tenants() and tx.parts().0. | crates/rentbook-core/src/application/unit_of_work.rs | The summary does not need a new port, SQL or migration. Write the core query as a plain fn over &dyn PropertyRepository, &dyn TenantRepository and &dyn LeaseRepository plus a today Date or &dyn Clock. That follows the arrears() pattern, which takes ports and a clock and does not take the transaction. |
| needs: core read-query location/pattern | present — application-layer read queries are free fns in a module's application folder, re-exported from its mod.rs. Example: billing/application/arrears.rs, `pub fn arrears(terms:&dyn LeaseTermsQuery, ledgers:&dyn LeaseLedgerRepository, clock:&dyn Clock) -> Result<Vec<ArrearsRow>,AppError>`. No cross-module 'reporting' or 'overview' module exists yet. crates/rentbook-core/src/application/ only holds error and unit-of-work plumbing. | crates/rentbook-core/src/billing/application/arrears.rs | Decide where the Overview query lives. Options are a new crates/rentbook-core/src/application/overview.rs or a new top-level module. It reads Properties and Leasing by id, so do not put it under leasing/ or properties/. Return plain core structs (OverviewSummary, AttentionItem enum) and map them to a DTO in src-tauri. |
| needs: current rent on a date | missing in core — 'current rent' (rent_schedule().rent_for(RentPeriod::of(today)), falling back to entries()[0] for a lease not yet started) is a private fn current_rent in src-tauri. Core only has RentSchedule::rent_for(period) and entries(). | src-tauri/src/commands/leases.rs | Add a core method such as Lease::rent_on(today) -> Money (or a fn in the overview query) and change list_leases' lease_row to use it. Otherwise the Overview monthly-rent figure and the LeaseRowDto.currentRent column can drift apart. Add a test for it. |
| needs: holdover concept | present — Lease::is_holdover(today) is `status == Active && today > term.end()`. Lease also exposes status(), end_reason() (EndReason::Cancelled tells Cancelled from Ended), term().start()/end(), tenant_ids() and unit_id(). | crates/rentbook-core/src/leasing/domain/lease.rs | Holdover and ending-soon can be computed in core. Ending soon is Active && !is_holdover && (term.end - today).whole_days() in 0..=60. The day-60-in/day-61-out test lives in core with FixedClock or a fixed Date. |
| needs: checked money sum + error mapping | present, with a gap — Money::checked_add returns MoneyError. AppError has no Money variant, though. MoneyError only reaches AppError through BillingError::Money, and CommandError then maps it to Domain with 'the change breaks one of the rules for these records'. | crates/rentbook-core/src/application/error.rs | Choose how an overflowing rent sum surfaces. Either wrap it as AppError::Billing(BillingError::Money) and accept a misleading write-style message, or add an AppError variant and map it in src-tauri error.rs. The task says no new ErrorKind is needed, but the Domain message text should still make sense. |
| needs: installation currency + today in commands | present — Session::with_store(\|store, today\| ..) lends SqliteUnitOfWork plus today from LocalDateClock (date_clock, swappable through with_date_clock(FixedClock) in tests). store.installation() gives the Currency. Reads go through store.run(\|tx\| Ok((value, Vec::new())), &[]), which opens a normal SQLite transaction. There is no read-only variant. | src-tauri/src/session.rs | get_overview_summary_in(session) should copy list_leases_in: with_store, then run, then the core query, then the DTO. Money crosses as i64 minor units plus the currency string. Locked comes for free from with_store, and Recovered gives WrongState. |
| needs: Money::zero for empty vault | present — Money::zero(installation) exists, so an empty vault can report monthly rent 0 in the installation currency even with no leases. | crates/rentbook-core/src/shared/money.rs | Start the sum from Money::zero(store.installation()). Do not take the currency from the first lease. |
| needs: LeaseRowDto fields for Properties/Leases pages | present — LeaseRowDto already carries id, unitId, tenantIds, start, end, currentRent (minor), currency, dueDay, deposit, displayStatus (Draft/Signed/Active/Ended/Cancelled) and isHoldover. PropertyDto carries address{street,houseNumber,city,postalCode,country,needsReview,preservedLines} and units[{id,label,specs}]. TenantDto carries id, displayName, phone, email and notes. | ui/src/ipc/contract.ts | The Properties cards (tenant, rent and pill per unit), the Tenants lease count and the Leases filter chips can all come from list_properties, list_tenants and list_leases with display-only lookups. No DTO change is needed beyond the new summary DTO. |
| conflict: Leases filter chips vs Cancelled status | The prototype chips are All/Active/Signed/Draft/Ended, but displayStatus has a separate 'Cancelled' value. The prototype data had no cancelled lease. | ui/src/ipc/contract.ts | Decide whether Cancelled rows appear only under All, are grouped under 'Ended', or get their own chip. Test that choice. |
| conflict: Properties unit status pill | The prototype's currentLease() only finds Active leases, so a unit with only a Signed or Draft lease shows 'Vacant'. The success definition, though, lists status pills Active/Signed/Draft/Holdover/Vacant per unit. | ui/src/prototype/ui-shell/data.ts (prototype branch) | Set a precedence rule for which lease row a unit shows (for example Active, then Signed, then Draft, otherwise Vacant). It is a display lookup over list_leases, so it is allowed under g3. It must never sum anything. |
| prototype: VariantA.tsx | It is 271 lines and defines VariantA (sidebar, header and the 4 pages inline), Pill, Kpi (with an inline style width bar) and AddressDrawer (scrim plus aside slide-over, with uncontrolled inputs and no real save). It depends on data.ts fixtures and helpers (money, shortDate, specsText, tenantNames, currentLease, unitById, attentionItems, totals). totals() and attentionItems() compute money sums and day counts in TS. Only the address drawer exists; there is no unit, tenant or lease drawer. | ui/src/prototype/ui-shell/VariantA.tsx (branch prototype/ui-shell-variants) | Use it as a visual reference only. Replace totals() and attentionItems() with the Rust summary (g3). Build a generic SlideOver component that hosts the existing AddressForm, UnitForm, TenantForm and DraftForm. Split the shell into separate components (Sidebar, PageHeader, OverviewScreen and so on) rather than one 271-line file. |
| prototype: prototype.css | It is 214 lines: :root design tokens, shared .card/.btn-*/.pill-*/.table/.avatar, Variant A (.va-*), and B/C and switcher rules mixed in. Its font-family starts with 'Inter' and falls back to system fonts. There is no @font-face and no remote URL. | ui/src/prototype/ui-shell/prototype.css (branch prototype/ui-shell-variants) | Port only the tokens, shared and .va-* rules into ui/src/styles (for example base.css tokens plus screens/shell.css and overview.css), imported through styles/index.css. Drop the B/C and switcher rules. Either drop 'Inter' or keep it as a local-only name, and add no font file (g4). |
| guard g4: CSP and inline styles | tauri.conf.json CSP is "default-src 'self'; connect-src ipc: http://ipc.localhost", with no style-src 'unsafe-inline'. The prototype's KPI bar uses a React style={{width}} prop. React sets that through the CSSOM, which CSP does not block, but a literal style attribute in HTML would be blocked. | src-tauri/tauri.conf.json | Keep the occupancy bar as a React style prop or a <meter>/<progress> element. Never add <style> tags or inline style strings, and do not touch the CSP. Guard 0/0 so the width is not NaN. |
| guard g1: command registration | build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json each list the same 20 commands. tests/commands.rs::registered_declared_and_permitted_commands_are_the_same_list asserts `declared.len() == 20` at line 665. | src-tauri/tests/commands.rs | The summary phase must add the command in all three places, add allow-get-overview-summary, and change the hardcoded 20 to 21 in the same change. |
| guard g2: contract mirror | contract.test.ts reads generate_handler! from lib.rs and the fn parameters from src-tauri/src/commands/*.rs, and requires COMMAND_ARG_KEYS to equal them. A new command with no args needs `get_overview_summary: { args: NoArgs; result: OverviewSummaryDto }` plus `get_overview_summary: []`. | ui/src/ipc/contract.test.ts | Put the command fn in a src-tauri/src/commands/*.rs file (for example a new overview.rs plus a mod.rs entry) so the glob finds it. Mirror the DTO in contract.ts in the same phase as the Rust command. |
| guard g3: UI computes no totals | Today's LeasesScreen formats minor units for display with formatMinor(minor, currency), and the screens look up names through unitName() and tenantNames(). None of them sum anything. | ui/src/screens/LeasesScreen.tsx | The Overview takes monthlyRent, occupied, totalUnits, propertyCount, tenantCount, attention items and daysLeft directly from the DTO. The UI may only format them and compute the bar ratio. Attention-item labels such as address, unit label and tenant names should come from Rust, as the success definition says. |
| guard g5: activity and Locked inside the slide-over | App.tsx wraps call in guardedCall, which switches to the unlock view on a Locked error. reportUserActivity listens on window keydown, pointerdown and wheel in the capture phase, so scrim clicks inside the app are already counted. | ui/src/App.tsx | Keep the slide-over state inside the shell component, so a Locked error that unmounts the shell drops the panel state. Pass the guarded call through to the panel forms. No extra activity wiring is needed. |
| guard g12: invariant test naming | Existing INV ids reach INV-P3, INV-L8 and INV-S17, and the guards say the next ones are INV-P4, INV-L9 and INV-S18. Core integration tests live in crates/rentbook-core/tests/*.rs, with shared doubles in tests/common. | crates/rentbook-core/tests | Name the summary rule tests with new INV ids (for example INV-L9 for the ending-soon 60-day boundary) and use invented fixtures. Put the core tests in a new crates/rentbook-core/tests/overview.rs over InMemoryUnitOfWork, and the command tests in src-tauri/tests/commands.rs using session_on(dir, day(..)) with FixedClock. |
| guard g6: core deps | rentbook-core depends only on thiserror and time (default-features off, macros in dev). time's Date subtraction for day counts is available without extra features. | crates/rentbook-core/Cargo.toml | Compute days-left in core with time::Date arithmetic. Do not add chrono to core; LocalDateClock stays in src-tauri. |
| UI: current shell and screens | App.tsx (176 lines) renders HomeScreen for the 'home' view. HomeScreen.tsx (69) has the h1 'Vault unlocked', nav buttons Properties/Tenants/Leases, a 'Lock' button and an activationWarning alert. PropertiesScreen (292), TenantsScreen (185) and LeasesScreen (334) each load their own lists and render their add/edit forms inline. AddressForm.tsx (85) and UnitForm, TenantForm and DraftForm (defined inside their screens) are the forms to rehost. | ui/src/screens/HomeScreen.tsx | Replace HomeScreen with the sidebar shell, or rework it in place. Keep activationWarning visible, because the open h10 activation blocker means it must stay. Pull UnitForm, TenantForm and DraftForm into their own files so the slide-over can host them. |
| UI: existing tests that will break | App.test.tsx (149 lines) mocks ./ipc/invoke with vi.mock, answers only list_properties by default, asserts heading('Vault unlocked') at lines 140 and 147, and clicks a button named 'Lock'. HomeScreen.test.tsx (86) asserts that Home opens on Properties. The screen tests (Properties 306, Tenants 148, Leases 271 lines) pass a vi.fn call prop with per-command answers. | ui/src/App.test.tsx | If the shell lands on Overview, the App.test default mock must also answer get_overview_summary. The 'Vault unlocked' heading becomes a badge, so the assertions must change. The prototype says 'Lock now' but the tests look for 'Lock', so pick one label and update the tests. Port every h11 refusal and needs-review test into the slide-over versions; do not delete them. |
| UI: styles layout | main.tsx imports styles/index.css, which @imports base.css (27 lines) and screens/{setup,unlock,home(22),properties(91),tenants(41),leases(76),recovery}.css. base.css applies `.app { padding: 2rem }` to every view, including the shell. | ui/src/styles/index.css | Add the new shell CSS files to index.css. Scope or override the .app padding for the full-height sidebar grid, so the Setup, Unlock and Recovery screens keep their look. The old home and section CSS may become dead and should be removed. |
| needs: settled pre-state (h10/h11 manual check) | unknown/missing — state.md and blockers.md still record the horizon-10/11 manual tauri:dev check as owed (blockers.md line 36). The h11 work is uncommitted: git status shows modified core, store, src-tauri and ui files, plus new address.rs, migration 0006 and tests. | docs/roadmaps/rentbook/blockers.md | Phase 0 should commit horizon 11 (g14 title format) and get the manual check done or explicitly waived before the shell rework, so each phase diff stays clean and can be rolled back. |
| conflict: prototype branch base | The prototype commit 53649bf imports h11 files that were uncommitted on main when it was written (contract AddressDto, countries.ts, screens/address.ts). Its contract.ts types match the current working tree. | ui/src/prototype/ui-shell/data.ts (branch prototype/ui-shell-variants) | Do not merge or cherry-pick the branch. Read it with git show only. The formatAddress helper in ui/src/screens/address.ts already exists on main and can be reused for card titles. |
| open blocker: activation batch failure | blockers.md line 35 is still open: activation fails the whole batch on one_active_lease_per_unit, so a lease can stay Signed past its start date. | docs/roadmaps/rentbook/blockers.md | The summary counts only status==Active, so such leases fall out of rent and occupancy. Either cover this in a test or document it, and keep the activationWarning alert in the new shell. |

## Repo guards this plan works under

| Guard | Enforces | Fires | Defined in | Phases |
|---|---|---|---|---|
| g1 | A new Tauri command must be listed identically in build.rs COMMANDS, the generate_handler! list and capabilities/default.json as allow-<name>; today 20 commands. | on cargo test --workspace | src-tauri/tests/commands.rs; src-tauri/build.rs; src-tauri/src/lib.rs; src-tauri/capabilities/default.json | overview-summary-query, overview-summary-command |
| g2 | contract.ts mirrors Rust: COMMAND_ARG_KEYS equals the lib.rs handler list and camelCased params; ERROR_KINDS equals error.rs ErrorKind order; SUPPORTED_CURRENCIES and countries.ts match Rust. | on npm test | ui/src/ipc/contract.test.ts | overview-summary-query, overview-summary-command, sidebar-shell |
| g3 | The UI never computes balances, totals or keys; Overview figures and attention items come from Rust; capabilities stay minimal (no shell, fs, http or dialog plugins). | always | docs/adr/0001-tauri-rust-core.md; decisions.md | overview-summary-command, sidebar-shell, overview-page |
| g4 | Strict CSP default-src 'self', no remote URLs (no CDN fonts/icons); layering ui -> IPC -> thin commands -> application services -> domain; money crosses IPC as integer minor units, dates as ISO. | always | docs/Rentbook — Personal Lease & Rent Manager.md §5 | overview-summary-command, sidebar-shell, overview-page |
| g5 | Auto-lock after 15 min inactivity closes the DB and returns to Unlock; real user input calls record_activity; commands needing an open vault report Locked after lock. | always | spec §9, §12; ui/src/activity.ts | overview-summary-query, overview-summary-command, sidebar-shell, overview-page |
| g6 | rentbook-core's normal deps are only thiserror and time; core never depends on vault, store or the app. | always | crates/rentbook-core/Cargo.toml; decisions.md | overview-summary-query |
| g7 | Only rentbook-store touches SQLite tables and SQL; cross-module references are by id. | always | crates/rentbook-store/src/lib.rs; decisions.md | overview-summary-query, overview-summary-command |
| g8 | cargo build, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --check pass. | always | vision.md; earlier roadmaps | overview-summary-query, overview-summary-command |
| g9 | npm run typecheck (strict, noUnused*), npm test (Vitest, invoke mocked, screens receive call as a prop) and npm run build pass; no WebDriver. | always | ui/package.json; ui/tsconfig.json | overview-summary-command, sidebar-shell, overview-page |
| g10 | #![forbid(unsafe_code)] in every crate. | on compile | crates/*/src/lib.rs; src-tauri/src/lib.rs | overview-summary-query, overview-summary-command |
| g11 | External deps pinned with exact versions. | always | Cargo.toml files; ui/package.json | overview-summary-query, overview-summary-command |
| g12 | Every in-scope invariant has a test named with its INV id (next: INV-P4, INV-L9, INV-S18); invented fixtures only; Argon2Params::insecure_for_tests(). | always | decisions.md (horizons 1, 5) | overview-summary-query, overview-summary-command |
| g13 | Leases never end automatically; 'ending soon' and holdover are display-only. | always | docs/adr/0002-leases-never-end-automatically.md | overview-summary-query, overview-page |
| g14 | Push only on explicit request; commits titled 'Horizon NN — <title> (Rentbook, Slice 1 …)'. | always | decisions.md; git log | all (repo-wide) |
| g15 | Rust command tests are plain fns over TempDir; new refusal ErrorKinds added per screen when first used, id-free messages, rest map to Domain. | always | decisions.md (horizons 9, 10) | overview-summary-query, overview-summary-command |

## Out of scope

- End lease, rent change and renewal UI or commands: the user moved them to the horizon after this one, to be built once in the new style.
- Any delete action (property, unit, tenant, draft lease): the h10 decision says add and edit only, and nothing here changes that.
- Ledger figures on the Overview (balances, arrears, payments received, rent posted, collected vs. due): no payment or ledger UI exists yet, and the user only confirmed monthly rent and occupancy totals.
- A backup, export or import screen, and a settings or change-password screen: h9 deferred import to a later backup screen, and Variant A's navigation has only four pages.
- Activation's batch-failure behaviour (open h10 blocker): it is a leasing rule change, not dashboard work. The dashboard only displays whatever state activation leaves.
- Restyling the Setup, Unlock and Recovery screens: they are pre-unlock flows outside the sidebar shell, and nothing in Variant A covers them.
- Variants B or C, a theme toggle, dark/light mode switching or responsive mobile layouts: the user chose Variant A only, for a desktop window.
- Search, sorting, pagination or per-column filters beyond the Leases status chips: the prototype does not have them, and the data volumes are small.
- Notifications, reminders or OS alerts for attention items: the attention list is in-app and display-only, and no Tauri notification plugin is allowed (minimal capabilities).
- Configurable thresholds (the 60-day window, the auto-lock time): fixed values match the prototype and spec, so settings would be new scope.
- Merging the prototype branch or keeping its data.ts fixtures: it is throwaway reference code with invented records.
- New SQL, store migrations or schema changes: the summary reads through existing repository ports.
- WebDriver or end-to-end UI automation: the app quality bar (h9 decision) is Rust command tests, Vitest screen tests and one manual run.
- Reusable right-hand slide-over panel (scrim, Cancel, close on save, refusals shown inside), plus moving the property/structured-address and unit forms into it with the Properties card layout (units table, status pill with precedence Active (Holdover pill if holdover) > Signed > Draft > Vacant, needs-review notice with preserved lines, Fix address/Edit) and porting every h10/h11 Properties test - fails gate 2 (needed now): no phase in this horizon depends on it, and the panel component plus the card layout are more than one deliverable at the 7-phase ceiling. It is the next horizon's first phase.
- Tenants table (initial-letter avatar, phone, email, per-tenant lease count from list_leases) with the tenant form in the slide-over, porting the email and refusal tests - fails gate 2: it depends on the deferred slide-over panel and blocks nothing here. A same-shape next-horizon phase (plan --like).
- Leases filter chips All/Active/Signed/Draft/Ended (Ended also shows Cancelled) and table (unit+address, tenants, term, rent, status pill, Sign on Draft and Cancel on Signed via the existing commands), with the draft-lease form in the slide-over, porting the at-least-one-tenant and refusal tests - fails gate 2: it depends on the deferred slide-over panel and blocks nothing here.
- Page-header primary actions (+ Add property, + Add tenant, + Draft lease) - fails gate 2: they open the deferred slide-over panel; the existing inline Add buttons keep working until then.
- Porting the prototype's shared pill, table and avatar styles - fails gate 2: no screen in this horizon uses them; they come with the deferred Properties, Tenants and Leases page phases.
- A PropertyAddress one-line display method in the Properties domain - fails gate 3 (speculative abstraction): the Overview query is its only Rust consumer, so its address label stays a private helper in overview.rs.
- A new AppError::Money variant or ErrorKind for rent-sum overflow - fails gate 1 (asked for): planner constraint 2 routes overflow through the existing AppError path to the Domain catch-all.
- A read-only store transaction for the summary - fails gate 1: the existing store.run path is enough and the constraints forbid new SQL.
- Committing horizon 11 and the user's horizon-10/11 manual tauri:dev check - not phases (planner constraint 7 and the bookkeeping rule); they are preconditions done before phase overview-summary-query.

## Success criteria

- Horizon 12 is done when: (1) after unlock a dark sidebar shell (Overview, Properties, Tenants, Leases; 'Vault unlocked' badge with 'Auto-locks after 15 min idle'; 'Lock now') with a 'Rentbook / <Page>' header replaces the old home screen and hosts today's Properties/Tenants/Leases screens unchanged; (2) a read-only get_overview_summary command (21 registered commands, mirrored in contract.ts) returns monthly rent (Active leases incl. holdover, minor units + currency), occupied/total units, property and tenant counts and ordered attention items (holdover, address needs review, ending within 60 days, draft to sign) with Rust-built labels, all computed in rentbook-core from Lease::rent_on and the existing ports; (3) the Overview page is the default page and only displays those figures, with an empty state, a safe 0/0 bar and Open buttons that only navigate; (4) Rust tests (core INV-named + plain-fn TempDir command tests) and Vitest tests cover every rule and screen; (5) cargo build/test/clippy -D warnings/fmt --check and ui typecheck/test/build pass; (6) one manual tauri:dev run confirms the dashboard.
- Add the Overview summary query to core: rentbook-core exports overview_summary (using the new Lease::rent_on, which list_leases also uses), proven by crates/rentbook-core/tests/overview.rs.
- Add the Overview summary desktop command: The registered get_overview_summary Tauri command (21 commands) returns OverviewSummaryDto and is mirrored in ui/src/ipc/contract.ts, with Rust command tests and contract.test.ts passing.
- Replace the home screen with the sidebar shell: ShellScreen replaces HomeScreen after unlock, with a sidebar, badge, Lock now and page header around the unchanged Properties, Tenants and Leases screens, covered by ShellScreen.test.tsx.
- Add Overview page with figures and attention list: OverviewScreen is the shell's default page and renders the KPI cards and attention list from get_overview_summary, covered by OverviewScreen.test.tsx.

## Alignment preview

- Concern: the user asked for all forms in the slide-over panel, but the plan deferred it → user confirmed: shell + Overview now, panel and page restyles in horizon 13.
- Concern: the rent-on-a-date phase was too small → user chose to merge it into the summary query phase (5 → 4 phases).
- No redirect rounds.

## Quality gate

- Path: full, with Discovery. One gate iteration.
- Critic: 11 dimensions, 0 blockers, 1 major, 10 minors.
- Healed directly (no healer call): ddd-boundaries (major) — the summary phase relabelled `cross-cutting` with a small-slice rationale, matching the user's merge choice; minors fixed too: truncated file entries, a garbled change bullet, a stale phase id in deferred, and the objective reworded to this horizon's slice.
- Accepted debt: none open. Verification call: not needed. Verdict: passed after direct fixes.

## Cost

- Agent calls: memory brief, analysis, discovery, decompose, preview concerns, next-horizon brief, rubrics, critic = 8 (budget 9–11). 0 patch calls.

## Full analysis

- Domain shape: **business** — Most of the work is UI, but the part that has to be correct is the summary command. It encodes landlord rules: which leases count toward monthly rent and occupancy, what holdover, ending soon and draft-to-sign mean, and when an address needs review. It does this across the Properties, Tenants and Leasing modules, so the Rust side is not just layout.

| Term | Meaning |
|---|---|
| Overview summary | The read-only figures and attention items that one Rust command computes for the Overview page from the open vault and today's local date. |
| Monthly rent | The sum of the current scheduled rent of every Active lease, holdover included, in the installation currency as integer minor units. It is not money collected. |
| Occupancy | The number of units that have an Active lease, shown against the total number of units across all properties. |
| Attention item | A Rust-produced entry in the 'needs your attention' list (address needs review, holdover, draft to sign, or ending soon) that points to a property or lease by id. |
| Holdover | An Active lease whose end date has passed and that keeps running, because leases never end automatically (ADR 0002). |
| Ending soon | An Active, non-holdover lease whose end date falls within the next 60 days. It is display-only and never changes the lease. |
| Needs review | The flag on a property whose address was migrated from old free-text lines and must be completed (street, city, country) before the flag clears. |
| Slide-over panel | The right-hand panel where every add and edit form opens (property and address, unit, tenant, draft lease) instead of being shown inline on the page. |
| Desktop UI shell | Subsystem: the React desktop shell (sidebar, page header, pages) that hosts every unlocked screen. |

**Assumptions**

- The prototype on prototype/ui-shell-variants is a visual reference only. The real shell is rebuilt in ui/src (screens/ plus styles/) from live IPC data, and the prototype files and their invented fixtures are not merged into main.
- The user runs the horizon-10/11 manual tauri:dev check (blockers.md, horizon 11) before phase 1 starts, as they agreed in Step 0. Any defect it finds is fixed before or outside this horizon's phases.
- The summary is a read-only application-layer query in rentbook-core that composes the existing Properties, Tenants and Leasing repository ports by id. The thin src-tauri command maps it to a DTO. No new SQL or migration is needed because the existing repositories already expose all/list reads.
- 'Monthly rent' is the checked Money sum of each Active lease's current scheduled rent, holdover included, in the one installation currency. It is a scheduled figure, not money collected, and no ledger or balance data is read.
- Occupancy counts a unit as let when it has an Active lease, holdover included. Total units counts every unit across all properties.
- 'Ending within 60 days' means an Active, non-holdover lease whose end date is between today and today+60 days inclusive, measured with the app's local date. It is display-only and changes no lease (ADR 0002).
- The attention list is ordered holdover, then address needs review, then ending soon (soonest first), then draft. The order is fixed in Rust. The UI keeps only tone and layout.
- Display-only derivations from data the UI already has are allowed under g3 because they are not money totals or balances. These are the lease-status filter chips, the per-tenant lease count, the tenant names per unit and the 'current lease per unit' lookup on Properties cards. They come from list_leases rows.
- Lease 'Cancel' means the existing cancel_lease, which is valid for Signed leases before start. Draft deletion is not added.
- The icons are the prototype's Unicode glyphs or inline CSS. No icon font or remote asset is used, so the strict CSP (default-src 'self') holds.
- The Setup, Unlock and Recovery screens stay outside the sidebar shell and keep their current behaviour.
- No new ErrorKind is needed for the summary command. Its failures map to Locked, Storage or the Domain catch-all.
- User-confirmed 2026-12-09: this horizon is shell + Overview only; the slide-over panel, restyled Properties/Tenants/Leases pages and header Add buttons are horizon 13; lease end/rent change/renewal is horizon 14.
- Leases filter 'Ended' will also show Cancelled (horizon 13); unit pill precedence Active (Holdover) > Signed > Draft > Vacant (horizon 13).
- Rent-sum overflow surfaces through the existing AppError::Billing(Money) path and maps to the Domain catch-all; no new ErrorKind.

**Risks**

- The owed horizon-10/11 manual tauri:dev check may surface defects in the needs-review, refusal or lease flows. The new shell would then be built on a broken base, or phase 1 would be delayed.
- Moving every form into the slide-over panel means reworking PropertiesScreen, TenantsScreen and LeasesScreen and their tests. h11 behaviour (address refusals, preserved lines, the at-least-one-tenant check, email format, unit-spec ranges) could silently regress if a test is dropped rather than ported.
- UI-side 'computing' could breach g3 (the UI never computes totals) if the Properties rent column or occupancy are summed or derived in TypeScript instead of taken from the summary or row DTOs.
- Rules around the 60-day window, holdover and today's date are sensitive to the date source. The UTC fallback of the chrono local date (h10 decision) could shift a boundary item by a day.
- Money overflow when summing rents must use checked Money arithmetic and surface as an error, not a panic.
- Every new command must be registered in three places plus contract.ts. A miss fails cargo test (g1) or npm test (g2).
- In the slide-over panel, scrim clicks and keyboard input must still call record_activity, and a Locked error from inside the open panel must return to Unlock without stale panel state (g5).
- The draft-lease form inside a narrow panel must still let the user pick a unit and several tenants. The h10 draft form may not fit as it is.
- The open blocker from horizon 10 is still unresolved: activation fails the whole batch on one_active_lease_per_unit. A failed activation leaves leases Signed past their start, so the Overview's occupancy and monthly rent may undercount. The summary must not hide this, and the activationWarning stays visible.
- The working tree has uncommitted horizon-11 changes. Building on top of them before they are committed makes phase diffs and rollback harder.
- There is a scope pull toward the end/rent-change/renewal actions next to holdover and ending-soon items. The user moved those to the next horizon, so 'Open' must only navigate.
