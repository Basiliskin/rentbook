# Horizon 35 — Lease date maths in Rust (Rentbook)

## 🎯 What are we trying to achieve?

Every lease date the screens show or suggest is worked out in Rust, and the screens only display it: the suggested end dates for a new draft lease (6 months, 1 year, 2 years), the due-day default, whether the draft started already or starts today, the first billing day for a lease that began before Rentbook, and each lease's "N months left / term over" line. The text you see stays the same; the only visible change is that a suggested end on a missing day (31 Aug + 6 months) is 28 Feb.

## 🧠 Why does this change need to happen?

Rentbook's rule (ADR 0001) is that the screens never compute money or dates — Rust owns them, and today's date comes from one clock in Rust. Three pieces of screen code (`localToday`, `termEnd` in the draft lease form, `termRemaining` on the lease page) break that rule today: they read the computer's clock in the browser and do month arithmetic in TypeScript, which also gets month ends wrong (31 Jan + 1 month gives 2 Mar).

## At a glance

- Phases: 3
- Complexity: Medium (the draft form becomes asynchronous)
- Main risk: a late or failed answer from Rust overwriting newer input, or a started-already draft saved without its first billing day
- Testing focus: month-end and term boundary cases in Rust; races, hand-chosen values and pending/failed answers in the draft form; exact wording unchanged

## Order of work
```
Phase 1 — Add term remaining to lease rows
        ↓  (independent; done first because it is the smallest slice)
Phase 2 — Add draft term suggestion command
        ↓  (Phase 3 uses the command and its answer)
Phase 3 — Change draft form to use Rust suggestions
```

```mermaid
graph TD
  term_remaining_from_rust["Add term remaining to lease rows (term-remaining-from-rust)"]
  suggest_draft_term_command["Add draft term suggestion command (suggest-draft-term-command)"]
  draft_form_uses_suggestion["Change draft form to use Rust suggestions (draft-form-uses-suggestion)"]
  suggest_draft_term_command --> draft_form_uses_suggestion
```

### Phase 1 — Add term remaining to lease rows

Technical ID: `term-remaining-from-rust` · Leasing · cross-cutting · medium

**Goal** — Each lease row returned by Rust carries its term remaining (where today sits in the lease term), computed in rentbook-core as of the session's today. The lease detail screen shows that value with exactly today's wording, and the UI's own termRemaining date maths is deleted.

**Why** — The lease detail screen currently works out '5 months left' / 'term over' in TypeScript from the machine clock, which breaks the rule that the UI never computes dates. This is one small slice across layers: a pure core rule, one new DTO field, and the one screen that reads it. Nothing else in this horizon uses it. Four of its files only gain the new field in a LeaseRowDto literal.

**Changes**
- In rentbook-core add a pure `term_remaining(term_start: Date, term_end: Date, today: Date) -> TermRemaining` with enum `TermRemaining { StartsOn(Date), MonthsLeft(u32), EndsThisMonth, TermOver }`. The rule is today < start → StartsOn(start); today > end → TermOver; otherwise months = (endYear−todayYear)*12 + (endMonth−todayMonth), the day ignored: 0 → EndsThisMonth, else MonthsLeft(months). Use only time::Date. Re-export it from leasing/domain/mod.rs
- Port the 5 leaseDisplay.test.ts cases as Rust unit tests on term 2026-06-01..2027-05-31: 2026-05-20 → StartsOn 2026-06-01; 2026-06-01 → MonthsLeft 11; 2027-04-15 → MonthsLeft 1; 2027-05-02 → EndsThisMonth; 2027-06-01 → TermOver. Add a December/January crossover case and the case where today is the end day itself
- In src-tauri/src/commands/leases.rs add a serde-tagged DTO enum defined in src-tauri, e.g. `TermRemainingDto` serialising as {kind:'startsOn', start:'YYYY-MM-DD'} | {kind:'monthsLeft', months:n} | {kind:'endsThisMonth'} | {kind:'termOver'}. Add `term_remaining: Option<TermRemainingDto>` (camelCase termRemaining) to LeaseRowDto. In lease_row set it from lease.term() and today for Draft, Signed and Active (a holdover reads termOver), and None for Ended and Cancelled
- Update src-tauri/tests/commands.rs: in the full-row equality (~l.1261, Active 2026-05-10..2027-05-09 on FixedClock 2026-05-10) expect monthsLeft 12; in the serialization test (~l.1709/1732, Cancelled) expect "termRemaining":null. Add one row-level test showing a holdover is termOver and an Ended lease is null Finish both literals before the gate runs.
- Mirror the field in ui/src/ipc/contract.ts: the TermRemaining union type and `termRemaining: TermRemaining | null` on LeaseRowDto
- In leaseDisplay.ts replace the date-computing termRemaining(start, end, now) with a wording-only function (e.g. termLeftText(value: TermRemaining)) that maps startsOn → 'starts ' + formatDay(start), monthsLeft 1 → '1 month left', monthsLeft n → 'n months left', endsThisMonth → 'ends this month', termOver → 'term over'. Rewrite leaseDisplay.test.ts to pin that wording for each kind, with no clock
- In LeaseDetail.tsx render termLeftText(lease.termRemaining) when it is non-null. Remove the termRemaining import and the `new Date()` call (l.229)
- Add termRemaining to every full LeaseRowDto literal: leaseFixture.ts (~l.26-48), TenantsScreen.test.tsx (~l.220-238), PropertiesScreen.test.tsx (~l.432-450), leaseDisplay.test.ts (~l.32-50)

**Files / areas**
- crates/rentbook-core/src/leasing/domain/term_remaining.rs (new)
- crates/rentbook-core/src/leasing/domain/mod.rs
- src-tauri/src/commands/leases.rs
- src-tauri/tests/commands.rs
- ui/src/ipc/contract.ts
- ui/src/screens/leaseDisplay.ts
- ui/src/screens/leaseDisplay.test.ts
- ui/src/screens/LeaseDetail.tsx
- ui/src/screens/leaseFixture.ts
- ui/src/screens/TenantsScreen.test.tsx
- ui/src/screens/PropertiesScreen.test.tsx

**How to verify**
- Core term-remaining rule is right at every boundary: `cargo test -p rentbook-core term_remaining` passes and includes the 5 ported cases on term 2026-06-01..2027-05-31: 2026-05-20 → StartsOn(2026-06-01), 2026-06-01 → MonthsLeft(11), 2027-04-15 → MonthsLeft(1), 2027-05-02 → EndsThisMonth, 2027-06-01 → TermOver
- Core rule is pure; the wire enum lives in src-tauri: `grep -n "use " crates/rentbook-core/src/leasing/domain/term_remaining.rs` shows only `time::` and `crate::` imports (no serde, no OffsetDateTime, no now())
- termRemaining is present exactly for Draft, Signed and Active: In src-tauri/tests/commands.rs the full-row equality for the lease 2026-05-10..2027-05-09 (test a_drafted_lease_signed_today_shows_active_after_lock_and_unlock) expects term_remaining Some(MonthsLeft 12)
- Serialized shape and contract.ts union agree: A Rust test asserts serde_json::to_string of a row (or the DTO) produces `"termRemaining":{"kind":"monthsLeft","months":` and one with `{"kind":"startsOn","start":"` followed by an ISO date
- UI only words the value, with today's exact text: `grep -n "termRemaining(\|new Date(\|getFullYear\|getMonth" ui/src/screens/leaseDisplay.ts ui/src/screens/LeaseDetail.tsx` finds nothing (the old `termRemaining(start: string, end: string, today: Date)` and LeaseDetail's `new Date()` call are gone)

**Done when** — LeaseRowDto.termRemaining, computed by a core rule and rendered by LeaseDetail with unchanged text; `grep -rn "termRemaining(\|new Date(" ui/src/screens/LeaseDetail.tsx ui/src/screens/leaseDisplay.ts` finds nothing, and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g1: removes the leaseDisplay.ts termRemaining date maths; the UI only words a value Rust computed
- g2: today comes from the session's injected Clock passed to lease_row; core takes today as a parameter
- g3: the core rule uses only time::Date, no new dependency or feature
- g6: the DTO uses only String, u32 and an enum defined in src-tauri; no field name holds path/dir/folder
- g5: LeaseRowDto mirrored by hand in contract.ts; typecheck guards every TS literal
- g7: no inline style added
- g9: Rust and TS literals change in this same phase so fmt, clippy, cargo test, typecheck, test and build stay green
- g15: display only; nothing ends a lease
- g17: fixtures keep invented data
- g21: wording uses GLOSSARY terms
- g4: no command added; count pins stay 73
- g22: design-guide read before editing LeaseDetail.tsx

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| term-remaining-rule-boundaries | rentbook-core's term_remaining(term_start, term_end, today) returns StartsOn before the start, TermOver only after the end day, EndsThisMonth when today is in the end month, and MonthsLeft(n) counting calendar months (day ignored) otherwise. 10 = every boundary below has its own named unit test; 8 = the ported 5 cases plus crossover and end-day cases pass; minScore 7. | `cargo test -p rentbook-core term_remaining` passes and includes the 5 ported cases on term 2026-06-01..2027-05-31: 2026-05-20 → StartsOn(2026-06-01), 2026-06-01 → MonthsLeft(11), 2027-04-15 → MonthsLeft(1), 2027-05-02 → EndsThisMonth, 2027-06-01 → TermOver<br>A test with today equal to the end day (2027-05-31) expects EndsThisMonth, not TermOver<br>A test with today one day before the start (2026-05-31) expects StartsOn and a test with today equal to the start expects MonthsLeft, not StartsOn<br>A December→January crossover test exists (e.g. today 2026-12-20, end 2027-01-10 → EndsThisMonth is wrong; expects MonthsLeft(1)) proving the year is folded into the month count<br>For 10: a test where today's day-of-month is after the end's day-of-month in the month before the end (e.g. today 2027-04-30, end 2027-05-01 → MonthsLeft(1)) pins that the day is ignored | months computed as (end - today).whole_days() / 30, so 2027-04-30 → 2027-05-01 reads 'ends this month' instead of '1 month left'<br>uses today >= end for TermOver, so a lease on its last day shows 'term over'<br>month arithmetic uses u32 subtraction on month numbers and underflows/panics across December→January<br>only the 5 ported cases are tested; the end-day and crossover cases are missing | 7 |
| core-purity-and-dto-placement | The Leasing domain function takes today as a parameter and uses only time::Date; serde, the tagged DTO and string formatting stay in src-tauri/src/commands/leases.rs, where lease_row gets today from its caller. 10 = core file imports nothing beyond time and crate types and lease_row adds no date arithmetic of its own; minScore 8. | `grep -n "use " crates/rentbook-core/src/leasing/domain/term_remaining.rs` shows only `time::` and `crate::` imports (no serde, no OffsetDateTime, no now())<br>`grep -rn "serde" crates/rentbook-core/src/leasing/domain/term_remaining.rs` finds nothing; the TermRemainingDto enum with its serde attributes is defined in src-tauri/src/commands/leases.rs<br>lease_row in leases.rs fills term_remaining by calling the core function with the `today` it already receives (fn lease_row(lease: &Lease, today: Date, …)); it reads no clock<br>The core enum is re-exported from crates/rentbook-core/src/leasing/domain/mod.rs beside `pub use renewal_term::suggested_renewal_term;` | derive(Serialize) added to the core TermRemaining enum, pulling serde into rentbook-core (g9 core-deps check also fails)<br>lease_row works out the months itself from iso strings instead of calling the core rule, duplicating the maths in the interface layer<br>the core function calls OffsetDateTime::now_local() instead of taking today | 8 |
| status-coverage-on-rows | Every LeaseRowDto from list_leases carries termRemaining for Draft, Signed and Active leases (an Active holdover reads termOver) and null for Ended and Cancelled, matching the set LeaseDetail already shows it for. 10 = a command-level test covers each of the five statuses; 8 = holdover, Ended and the existing Active and Cancelled literals are pinned; minScore 7. | In src-tauri/tests/commands.rs the full-row equality for the lease 2026-05-10..2027-05-09 (test a_drafted_lease_signed_today_shows_active_after_lock_and_unlock) expects term_remaining Some(MonthsLeft 12)<br>A test in src-tauri/tests builds a holdover (Active lease, today after term end) and asserts its row's term_remaining is termOver, and an Ended lease's is None<br>The Cancelled serialization test's exact JSON string contains `"termRemaining":null`<br>The Some/None choice keys on lease status (Draft/Signed/Active) not on display text, matching LeaseDetail's RENT_CHANGEABLE set ["Draft", "Signed", "Active"]<br>For 10: a Draft lease whose start is after today is asserted to return startsOn with its start date | term_remaining set from is_holdover only, so a holdover gets None and the detail shows nothing instead of 'term over'<br>Ended leases get termOver instead of null, so a future UI would show 'term over' on an ended lease<br>only the JSON literal was updated; no test exercises holdover or Ended | 7 |
| wire-shape-matches-contract | TermRemainingDto serialises as {kind:'startsOn', start:'YYYY-MM-DD'} | {kind:'monthsLeft', months:n} | {kind:'endsThisMonth'} | {kind:'termOver'} and contract.ts declares the same union with termRemaining: TermRemaining | null on LeaseRowDto. 10 = a Rust test pins the exact JSON of at least startsOn and monthsLeft; minScore 8. | A Rust test asserts serde_json::to_string of a row (or the DTO) produces `"termRemaining":{"kind":"monthsLeft","months":` and one with `{"kind":"startsOn","start":"` followed by an ISO date<br>ui/src/ipc/contract.ts has a TermRemaining type whose `kind` literals are exactly startsOn, monthsLeft, endsThisMonth, termOver, and LeaseRowDto has `termRemaining: TermRemaining | null`<br>The startsOn date is produced with the existing iso_date helper, not Display/to_string of time::Date<br>`npm --prefix ui run typecheck` passes with termRemaining present in every full LeaseRowDto literal (leaseFixture.ts, TenantsScreen.test.tsx, PropertiesScreen.test.tsx, leaseDisplay.test.ts) | serde tag/rename_all left off the enum so it serialises as {"MonthsLeft":12} while contract.ts expects {kind:'monthsLeft'} — typecheck passes but the screen shows nothing<br>start field formatted via Date's Display ('2026-06-01' happens to match today but is not the pinned helper)<br>contract.ts declares termRemaining?: optional instead of nullable, hiding a missing field | 8 |
| ui-words-only | leaseDisplay.ts maps a TermRemaining value to text with no Date, clock or date comparison, and LeaseDetail renders it when non-null; the words are identical to the old function's. 10 = every kind and the singular/plural split are pinned by tests that never touch a clock; minScore 8. | `grep -n "termRemaining(\|new Date(\|getFullYear\|getMonth" ui/src/screens/leaseDisplay.ts ui/src/screens/LeaseDetail.tsx` finds nothing (the old `termRemaining(start: string, end: string, today: Date)` and LeaseDetail's `new Date()` call are gone)<br>leaseDisplay.test.ts pins: startsOn 2026-06-01 → 'starts 1 Jun 2026', monthsLeft 1 → '1 month left', monthsLeft 5 → '5 months left', endsThisMonth → 'ends this month', termOver → 'term over'<br>`grep -n "setSystemTime\|useFakeTimers\|new Date" ui/src/screens/leaseDisplay.test.ts` finds nothing<br>LeaseDetail renders nothing (no empty <small>) when lease.termRemaining is null | monthsLeft 1 renders '1 months left' because the singular branch was dropped in the rewrite<br>LeaseDetail still guards on RENT_CHANGEABLE and renders an empty <small></small> for a null value<br>the wording function re-derives 'term over' by comparing lease.end with a date string, reintroducing UI date maths | 8 |

Healer hint: If grading fails it is most likely the TermRemainingDto serde tagging not matching contract.ts or a missing holdover/Ended row test; add #[serde(tag = "kind", rename_all = "camelCase")] (with camelCase fields) and one commands.rs test per status.
</details>

### Phase 2 — Add draft term suggestion command

Technical ID: `suggest-draft-term-command` · Leasing · cross-cutting · medium

**Goal** — rentbook-core gets the pure suggested-term-end rule (the day before the same date N months later; a missing day rolls to the 1st of the next month first) and a draft term suggestion built from a start and today. A new Tauri command 74, suggest_draft_term(start), returns the 6/12/24-month ends, the due-day default, startedAlready, startsToday and the tracking-start default. It is registered everywhere and mirrored in the IPC contract.

**Why** — The draft form needs these facts from Rust rather than computing them from the machine clock. The core rule and the command that serves it are one small slice: the command only parses the start, gets today from the session and calls the rule. The UI switch is the next phase.

**Changes**
- In core add `suggested_term_end(start: Date, months: u32) -> Option<Date>`: the same day N months later, or the 1st of the following month when that day is missing, then previous_day(). Use checked arithmetic and return None at calendar extremes
- Unit-test it: 2026-06-01+12 → 2027-05-31; 2026-08-31+6 → 2027-02-28; 2028-02-29+12 → 2029-02-28; 2026-01-31+1 → 2026-02-28; 2026-03-31+6 → 2026-09-30; a December→January crossover; Date::MAX → None. Leave suggested_renewal_term and its 7 tests untouched unless re-expressing it on the new helper keeps all 7 passing unchanged
- In core add `draft_term_suggestion(start, today) -> Option<DraftTermSuggestion>` holding: ends for 6, 12 and 24 months; due_day_default = min(28, start day); started_already = start < today; starts_today = start == today; tracking_start_default = Some(max(start, today.replace_day(1))) when started_already, else None. Unit-test each field, including a start on the 31st, start == today, and start in an earlier month
- In commands/leases.rs add `pub async fn suggest_draft_term(session, start: String) -> Result<DraftTermSuggestionDto, CommandError>` using spawn_blocking over `suggest_draft_term_in(session, &str)`. It parses with parse_date (malformed → redacted Validation 'enter each date as YYYY-MM-DD'), gets today only through session.with_store(|_, today| Ok(today)) as backup.rs:153 does, and maps a None from core to a redacted Validation. It writes nothing and takes no id. DTO fields (camelCase, String/u8/bool/Option only): endSixMonths, endOneYear, endTwoYears, dueDayDefault, startedAlready, startsToday, trackingStartDefault
- Register it: add it to build.rs COMMANDS, lib.rs generate_handler! and capabilities/default.json (allow-suggest-draft-term). Commit the permissions/autogenerated toml that tauri_build generates. Raise the count pins 73 → 74 in tests/commands.rs (l.672 and l.713) and tests/no_path_commands.rs (l.613)
- Add command tests in tests/commands.rs with session_on and FixedClock 2026-05-10: a future start 2026-08-31 gives a 6-month end of 2027-02-28 and startedAlready false; a start of 2026-05-10 gives startsToday true; a start of 2026-03-15 gives startedAlready true and trackingStartDefault 2026-05-01; a start of 2026-05-03 gives trackingStartDefault 2026-05-03; a malformed start gives a redacted Validation; a locked vault gives the locked error
- Mirror the command in ui/src/ipc/contract.ts: Commands entry suggest_draft_term {args:{start:string}; result: DraftTermSuggestionDto}, COMMAND_ARG_KEYS ['start'], and the DraftTermSuggestionDto type

**Files / areas**
- crates/rentbook-core/src/leasing/domain/draft_term.rs (new, beside renewal_term.rs)
- crates/rentbook-core/src/leasing/domain/mod.rs
- src-tauri/src/commands/leases.rs
- src-tauri/build.rs
- src-tauri/src/lib.rs
- src-tauri/capabilities/default.json
- src-tauri/permissions/autogenerated/suggest_draft_term.toml (generated)
- src-tauri/tests/commands.rs
- src-tauri/tests/no_path_commands.rs
- ui/src/ipc/contract.ts

**How to verify**
- Suggested term end follows the confirmed month-end rule: `cargo test -p rentbook-core suggested_term_end` passes with: 2026-06-01+12 → 2027-05-31; 2026-08-31+6 → 2027-02-28; 2028-02-29+12 → 2029-02-28; 2026-01-31+1 → 2026-02-28; 2026-03-31+6 → 2026-09-30
- Draft term suggestion fields are right relative to today: Unit tests cover a start on the 29th/30th/31st giving due_day_default 28 and a start on the 15th giving 15 (matching the old UI rule `Math.min(28, Number(value.slice(8)))`)
- Command parses, reads today from the session and delegates: The today read in suggest_draft_term_in has the same shape as backup.rs `session.with_store(|_, today| Ok(today))`; `grep -n "now_local\|OffsetDateTime\|LocalDateClock" src-tauri/src/commands/leases.rs` finds nothing new
- Command tests pin the DTO on FixedClock 2026-05-10: Start 2026-08-31 → endSixMonths "2027-02-28", startedAlready false
- contract.ts mirrors the DTO exactly; renewal rule untouched: contract.ts DraftTermSuggestionDto has endSixMonths/endOneYear/endTwoYears: string, dueDayDefault: number, startedAlready/startsToday: boolean, trackingStartDefault: string | null

**Done when** — Command 74 suggest_draft_term, registered, mirrored in contract.ts and covered by core and command tests, returning the draft term suggestion for a start as of the session's today, and every check under *How to verify* passes its bar.

**Depends on** — nothing — can start immediately

**Guards**
- g2: today read only through Session::with_store from LocalDateClock/FixedClock; core takes today as a parameter
- g3: core helpers use only time::Date/Month; time macros only in dev-dependency tests
- g4: added to build.rs COMMANDS, generate_handler!, capabilities and autogenerated permissions; pub async fn with spawn_blocking; pins raised to 74
- g5: Commands type map, COMMAND_ARG_KEYS ['start'] and the DTO mirrored in contract.ts so contract.test.ts passes
- g6: parameter 'start' and DTO fields are plain String/u8/bool/Option with no path/dir/folder fragment
- g8: no plugin added
- g9: no UI consumer yet, so the gate stays green with the command unused by the screens
- g15: suggestion only; no lease is ended or changed
- g18: no network
- g19: no new dependency
- g21: errors are redacted Validation with no ids
- g23: clippy -D warnings clean; forbid(unsafe_code) kept
- g7: no CSP or style change

**Rollback** — Remove the command from COMMANDS, generate_handler!, capabilities and permissions, set the pins back to 73 and drop the contract entry. The core helpers can stay because they are pure.

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| suggested-term-end-month-end | suggested_term_end(start, months) is the day before the same date N months later, a missing day rolling to the 1st of the next month first (31 Aug + 6 → 28 Feb), and None instead of a panic at calendar extremes. 10 = leap-year and every month-length case below is tested; 8 = the listed plan cases pass; minScore 8. | `cargo test -p rentbook-core suggested_term_end` passes with: 2026-06-01+12 → 2027-05-31; 2026-08-31+6 → 2027-02-28; 2028-02-29+12 → 2029-02-28; 2026-01-31+1 → 2026-02-28; 2026-03-31+6 → 2026-09-30<br>A December→January crossover test exists (e.g. 2026-12-15+1 → 2027-01-14)<br>A test passes Date::MAX (or a date within N months of it) and asserts None; no `unwrap`/`expect` on the arithmetic in non-test code<br>For 10: a leap-year landing test (e.g. 2027-08-31+6 → 2028-02-29 or 2028-01-31+1 → 2028-02-29) shows February 29 is used when it exists | port of the old JS termEnd (overflowing day into March) so 2026-08-31+6 → 2027-03-02<br>clamps the missing day to month end and then subtracts one, so 2026-08-31+6 → 2027-02-27<br>month index computed as (month + months) % 12 without carrying the year, breaking December starts | 8 |
| suggestion-fields-as-of-today | draft_term_suggestion(start, today) returns 6/12/24-month ends, due_day_default = min(28, start day), started_already = start < today, starts_today = start == today, and tracking_start_default = later of start and the 1st of today's month only when started already. 10 = each field has a boundary test; minScore 7. | Unit tests cover a start on the 29th/30th/31st giving due_day_default 28 and a start on the 15th giving 15 (matching the old UI rule `Math.min(28, Number(value.slice(8)))`)<br>A test with start == today asserts started_already false, starts_today true and tracking_start_default None<br>A test with start 2026-03-15, today 2026-05-10 asserts tracking_start_default 2026-05-01; a test with start 2026-05-03, today 2026-05-10 asserts 2026-05-03<br>A test with start in the future asserts started_already false, starts_today false, tracking_start_default None<br>For 10: a start in an earlier year (e.g. 2024-11-20 with today 2026-05-10) still gives 2026-05-01 | started_already uses start <= today, so a lease starting today opens Before Rentbook<br>tracking_start_default is always the 1st of this month, so a start of 2026-05-03 gives 2026-05-01 (before the lease began, refused by h17 bounds)<br>tracking_start_default returned even for a future start, so the UI could submit it | 7 |
| command-thin-and-today-from-session | suggest_draft_term_in parses the start with parse_date, gets today only through session.with_store(|_, today| Ok(today)) as backup.rs does, calls the core rule, and maps the result to strings; it writes nothing and does no date arithmetic itself. 10 = locked, malformed and calendar-extreme inputs are each tested and each error is redacted; minScore 8. | The today read in suggest_draft_term_in has the same shape as backup.rs `session.with_store(|_, today| Ok(today))`; `grep -n "now_local\|OffsetDateTime\|LocalDateClock" src-tauri/src/commands/leases.rs` finds nothing new<br>A command test with a malformed start (e.g. "2026-5-1") gets CommandError Validation with message 'enter each date as YYYY-MM-DD' and the message does not echo the input<br>A command test on a locked session gets the same locked error other commands return<br>A command test with a start near Date::MAX (e.g. "9999-12-31") gets a redacted Validation, not a panic<br>The handler body contains no `+ Duration`, `replace_day`, `previous_day` or month arithmetic — all date maths is in rentbook-core | today taken from a `today` argument the UI sends, letting the webview's clock back in<br>core None mapped with `.unwrap()` so 9999-12-31 crashes the command thread<br>the command opens a write transaction (with_store_mut) for a read-only suggestion | 8 |
| command-tests-on-fixed-clock | tests/commands.rs drives suggest_draft_term_in through a real session on FixedClock 2026-05-10 and asserts the camelCase DTO values the UI will read. 10 = one test asserts the full serialized JSON of one response; minScore 7. | Start 2026-08-31 → endSixMonths "2027-02-28", startedAlready false<br>Start 2026-05-10 → startsToday true, startedAlready false, trackingStartDefault null<br>Start 2026-03-15 → startedAlready true, trackingStartDefault "2026-05-01"; start 2026-05-03 → trackingStartDefault "2026-05-03"<br>For 10: one test asserts serde_json::to_string of a whole DraftTermSuggestionDto equals an exact string with keys endSixMonths, endOneYear, endTwoYears, dueDayDefault, startedAlready, startsToday, trackingStartDefault | tests call the core function directly, so a broken today read in the command is never exercised<br>DTO tests only check endOneYear; a mis-mapped endTwoYears (e.g. using 12 months twice) passes<br>dates in the DTO formatted as time's Display rather than iso_date and no test pins the string | 7 |
| contract-and-renewal-unchanged | ui/src/ipc/contract.ts declares suggest_draft_term {args:{start:string}; result: DraftTermSuggestionDto} with the same seven field names and nullability as the Rust DTO, and suggested_renewal_term keeps its behaviour. 10 = the TS types match nullability field by field and renewal_term.rs's 7 tests are unchanged; minScore 8. | contract.ts DraftTermSuggestionDto has endSixMonths/endOneYear/endTwoYears: string, dueDayDefault: number, startedAlready/startsToday: boolean, trackingStartDefault: string | null<br>COMMAND_ARG_KEYS has `suggest_draft_term: ["start"]`<br>`git diff -- crates/rentbook-core/src/leasing/domain/renewal_term.rs` shows the 7 existing #[test] functions unchanged (body edits only if the helper is re-expressed, and `cargo test -p rentbook-core renewal` still passes)<br>`cargo test --workspace --locked` passes with the count pins at 74 in tests/commands.rs (the `declared.len()` and `functions.len()` asserts) and tests/no_path_commands.rs | trackingStartDefault typed `string` (or optional `?:`) in contract.ts while Rust sends null, so a later UI check `if (s.trackingStartDefault)` is the only guard<br>suggested_renewal_term rewritten on the new helper and one renewal test's expected value edited to make it pass<br>dueDayDefault typed as string because the form stores it as text | 8 |

Healer hint: Most likely failure is the month-end rule implemented as clamp-then-subtract or JS-style overflow; implement replace_month/replace_year with a fallback to the 1st of the next month, then previous_day(), and pin 2026-08-31+6 → 2027-02-28.
</details>

### Phase 3 — Change draft form to use Rust suggestions

Technical ID: `draft-form-uses-suggestion` · Leasing · interface · medium

**Goal** — DraftLeaseForm calls suggest_draft_term on each start change and renders only what it returns: the 1-year default end, the 6 months / 1 year / 2 years shortcuts, the due-day default, the Before Rentbook section, the tracking-start option and the 'Starts today / in the future' note. localToday, termEnd and the unused `today` prop are deleted, and the tests stop reading the machine clock.

**Why** — This removes the last date maths from the UI, so the draft form follows the rule that the UI renders what Rust returns. The form becomes asynchronous, so it must apply only the latest start's answer and must keep values the landlord typed by hand.

**Changes**
- Give DraftLeaseForm a suggest function prop (start → Promise<DraftTermSuggestionDto>) that LeasesScreen wires to call('suggest_draft_term', {start}). Delete localToday, termEnd and the `today` prop with its default
- On each start change, send the request and tag it with a counter ref so only the latest start's response applies. On the response, set the end to endOneYear unless the end was hand-chosen and set the due day to dueDayDefault unless it was hand-chosen, reading the chosen flags through refs or functional setState at response time. The shortcuts set endSixMonths/endOneYear/endTwoYears from the same response
- Drive the Before Rentbook section from startedAlready. Drive the 'From <formatDay(trackingStartDefault)>' option and the submitted trackingStart from trackingStartDefault. Word the l.261-266 note from startsToday ('Starts today' / 'Starts in the future'). On submit, add trackingStart/openingBalance only when the response says startedAlready
- While a response is pending, failed or undefined, show nothing derived from today and do not submit, so a started-already draft cannot lose trackingStart/openingBalance. Show a redacted error text on failure (no alert/confirm)
- Add a default suggest_draft_term answer to leaseFixture.ts DEFAULT_ANSWERS with fixed invented dates, and let tests override it per start
- Rewrite TrackingStartPanels.test.tsx and LeasesScreen.test.tsx to answer suggest_draft_term from the mocked fakeCall and use findBy/waitFor. Pin trackingStart to the mock value instead of localToday(), and keep the existing assertions (End 2031-03-14, Due day 15, '2 years' → 2032-03-14, 'Starts in the future: billing begins on 15 Mar 2030') against mock answers. Add tests for: an End typed before the response arrives is kept; a slow earlier response does not overwrite a newer start; a rejected response shows nothing derived from today and blocks Save
- Remove the whole 'Known breaks to fix, not to copy' sentence from CLAUDE.md and the docs/design-guide.md §1 'Known exceptions to remove' line. Append three decisions.md lines: the suggested-term-end month-end rule (31 Aug + 6 months → 28 Feb; saved leases keep their dates), the term-remaining status rule (Draft/Signed/Active, holdover 'term over', none for Ended/Cancelled, wording unchanged), and command 74 as the one source of draft defaults. Add GLOSSARY.md entries 'Suggested term end' and 'Term remaining'

**Files / areas**
- ui/src/screens/DraftLeaseForm.tsx
- ui/src/screens/LeasesScreen.tsx
- ui/src/screens/leaseFixture.ts
- ui/src/screens/TrackingStartPanels.test.tsx
- ui/src/screens/LeasesScreen.test.tsx
- CLAUDE.md
- docs/design-guide.md
- docs/roadmaps/rentbook/decisions.md
- GLOSSARY.md

**How to verify**
- No date maths or clock reads left in the screens or their tests: `grep -rnE "localToday|termEnd|termRemaining\(|today\?:|new Date\(" ui/src/screens` finds nothing
- Async answers never overwrite newer input: A test in LeasesScreen.test.tsx changes start twice with the first suggest_draft_term promise resolved last and asserts End shows the second start's endOneYear
- Pending or failed suggestion cannot lose or invent tracking data: A test makes suggest_draft_term reject and asserts: no 'Before Rentbook' section, no 'Starts today'/'Starts in the future' note, an inline error text that does not contain the raw rejection message, and clicking Save sends no draft_lease call
- Submitted draft terms use Rust's values: TrackingStartPanels.test.tsx asserts terms.trackingStart equals the mocked trackingStartDefault (a fixed invented date), replacing the old `${localToday().slice(0, 8)}01` expectation
- Form takes a suggest port; LeasesScreen wires the command: `grep -n "invoke\|ipc/" ui/src/screens/DraftLeaseForm.tsx` shows only type imports from ../ipc/contract (no call/invoke import)
- GLOSSARY defines the two new domain words: `grep -n "Suggested term end" GLOSSARY.md` finds an entry that states a missing day rolls to the 1st of the next month before the day before is taken, with the 31 Aug + 6 months → 28 Feb example, and that saved leases keep their dates

**Done when** — DraftLeaseForm rendering every date default from suggest_draft_term; `grep -rnE "localToday|termEnd|termRemaining\(|today\?:|new Date\(" ui/src/screens` finds nothing and no screen test reads the machine clock, and every check under *How to verify* passes its bar.

**Depends on** — Add draft term suggestion command

**Guards**
- g1: deletes the last UI date maths (localToday, termEnd); the form renders command values only
- g2: the UI no longer reads a clock for dates; today comes from Rust
- g5: uses the contract.ts entry added in the previous phase; no contract change
- g7: className styling only, no inline style
- g9: async test rewrites land with the form change, so typecheck, test and build stay green
- g13: no push; the one horizon commit is made only when the user asks, with the 'Horizon 35 — … (Rentbook)' subject
- g14: no app launch; the user does hand checks
- g17: mock answers use invented dates and data
- g21: no window.confirm/alert/prompt; failure text redacted; GLOSSARY wording
- g22: design-guide read before touching the screen; decisions.md updated
- g22: decisions.md read before the change and appended at its real path

<details><summary>Reference — full rubric</summary>

| Dimension | Rule | Pass criteria | Failure examples | Min |
|---|---|---|---|---|
| no-ui-date-maths-left | DraftLeaseForm renders only values from suggest_draft_term: no date comparison, slicing to a month, day capping or clock read remains, and no screen test reads the machine clock. 10 = the grep below is empty and no ISO-string comparison of dates exists anywhere in ui/src/screens; minScore 8. | `grep -rnE "localToday|termEnd|termRemaining\(|today\?:|new Date\(" ui/src/screens` finds nothing<br>`grep -nE "start < |start === today|slice\(0, 8\)|Math.min\(28" ui/src/screens/DraftLeaseForm.tsx` finds nothing (the old `start !== "" && start < today`, `${today.slice(0, 8)}01` and `Math.min(28, Number(value.slice(8)))` are gone)<br>`grep -rn "setSystemTime\|useFakeTimers" ui/src/screens/TrackingStartPanels.test.tsx ui/src/screens/LeasesScreen.test.tsx` finds nothing, and TrackingStartPanels.test.tsx no longer imports localToday<br>CLAUDE.md and docs/design-guide.md no longer name DraftLeaseForm.tsx or leaseDisplay.ts as known breaks/exceptions (`grep -n "localToday\|termEnd" CLAUDE.md docs/design-guide.md` is empty) | the 'Starts today / in the future' note still compares start with a locally built today string<br>the due day default kept as `Math.min(28, …)` in the form 'because it is not a date'<br>TrackingStartPanels.test.tsx replaces localToday() with an inline new Date() computation | 8 |
| latest-start-wins-and-hand-values-kept | Only the response for the latest start is applied, and an End or Due day the landlord chose by hand is never replaced by a response, even one that arrives after the choice. 10 = both races and both hand-chosen fields have their own test using deferred promises; minScore 8. | A test in LeasesScreen.test.tsx changes start twice with the first suggest_draft_term promise resolved last and asserts End shows the second start's endOneYear<br>A test types End before the response resolves and asserts End keeps the typed value after it resolves<br>A test (or the same one) types Due day before the response and asserts it is kept<br>Clicking '6 months' / '1 year' / '2 years' sets End to the latest response's endSixMonths / endOneYear / endTwoYears (existing '2 years' → 2032-03-14 assertion still passes against the mock)<br>For 10: clearing the start sends no suggest_draft_term call and a pending response for the cleared start is not applied | endChosen read from the closure captured when the request was sent, so a hand-typed End is overwritten when the late response lands<br>no request counter: typing 2030-03-15 then 2031-01-01 quickly shows the 2030 end<br>shortcut buttons call suggest_draft_term again per click instead of using the stored response | 8 |
| pending-and-failed-are-safe | While the answer for the current start is pending or failed, nothing derived from today shows and Save does not submit, so a started-already draft can never be sent without trackingStart/openingBalance; a failure shows a redacted in-page message. 10 = the pending and the rejected cases each have a test asserting no draft_lease call; minScore 8. | A test makes suggest_draft_term reject and asserts: no 'Before Rentbook' section, no 'Starts today'/'Starts in the future' note, an inline error text that does not contain the raw rejection message, and clicking Save sends no draft_lease call<br>A test clicks Save while the suggestion promise is still pending and asserts no draft_lease call<br>`grep -nE "window\.(confirm|alert|prompt)|alert\(" ui/src/screens/DraftLeaseForm.tsx` finds nothing<br>Submit adds trackingStart and openingBalance only when the applied response's startedAlready is true (the old `if (startedAlready) {` branch now reads the response) | suggestion state defaults to {startedAlready:false}, so a fast Save on a past start submits without trackingStart and the lease bills from its start<br>the error message shows the raw CommandError text<br>the previous start's response stays applied while the new start's request is pending, so Before Rentbook flickers with stale data | 8 |
| submitted-terms-from-response | The draft_lease call carries trackingStart = trackingStartDefault for 'From <day>' and the lease start for 'From the lease start', and the existing form assertions still hold against mock answers. 10 = the submitted payload is asserted with exact mock values for both options; minScore 7. | TrackingStartPanels.test.tsx asserts terms.trackingStart equals the mocked trackingStartDefault (a fixed invented date), replacing the old `${localToday().slice(0, 8)}01` expectation<br>The 'From the lease start' option still submits the start (existing `expect(terms.trackingStart).toBe("2024-06-01")` case passes)<br>A future start still submits no trackingStart (existing `"trackingStart" in terms` false case passes)<br>LeasesScreen.test.tsx keeps End "2031-03-14", Due day "15" and the text 'Starts in the future: billing begins on 15 Mar 2030' against mock answers<br>The 'From <day>' option label is formatDay(trackingStartDefault) | the mock in leaseFixture DEFAULT_ANSWERS is used for every start, so tests pass while the form ignores which start the answer belonged to<br>trackingStart submitted from a stale local thisMonthStart variable kept 'for safety'<br>the option label still formats the start instead of trackingStartDefault when the lease began this month | 7 |
| interface-layer-wiring | DraftLeaseForm receives a suggest(start) => Promise<DraftTermSuggestionDto> prop and does not import the IPC call itself; LeasesScreen passes call('suggest_draft_term', {start}); the contract entry from the previous phase is used unchanged. 10 = tests inject the answer only through fakeCall/the prop and the form has no IPC import; minScore 8. | `grep -n "invoke\|ipc/" ui/src/screens/DraftLeaseForm.tsx` shows only type imports from ../ipc/contract (no call/invoke import)<br>LeasesScreen.tsx passes a suggest prop to <DraftLeaseForm that calls `call("suggest_draft_term", { start })`<br>leaseFixture.ts DEFAULT_ANSWERS has a suggest_draft_term entry with fixed invented dates, so tests that open the Draft lease panel without typing a start (ShellScreen.test.tsx, LeaseLifecyclePanels.test.tsx) still pass unchanged<br>contract.ts's DraftTermSuggestionDto field names and types are the same as phase suggest-draft-term-command left them (`grep -A9 'interface DraftTermSuggestionDto' ui/src/ipc/contract.ts` shows the seven fields with string/number/boolean/string | null types) | DraftLeaseForm imports call from the IPC module directly, so tests must mock the module instead of using fakeCall<br>the `today` prop is kept 'for tests' and LeasesScreen still passes it<br>contract.ts edited to make dueDayDefault a string to suit the form's text state | 8 |
| glossary-carries-new-terms | GLOSSARY.md, which the UI text and code must follow, defines 'Suggested term end' with the month-end example and 'Term remaining' with its four wordings and the statuses it shows for. 10 = both entries match the shipped behaviour exactly, including 31 Aug + 6 months → 28 Feb and 'term over' for a holdover; minScore 7. | `grep -n "Suggested term end" GLOSSARY.md` finds an entry that states a missing day rolls to the 1st of the next month before the day before is taken, with the 31 Aug + 6 months → 28 Feb example, and that saved leases keep their dates<br>`grep -n "Term remaining" GLOSSARY.md` finds an entry listing 'starts <day>', 'N months left', 'ends this month', 'term over', shown for Draft/Signed/Active and not for Ended/Cancelled<br>The UI strings in leaseDisplay.ts and DraftLeaseForm.tsx use the glossary words (no _Avoid_ term from GLOSSARY.md appears in the changed text) | the Suggested term end entry says 'clamped to the last day of the month', which gives 27 Feb for 31 Aug + 6 and contradicts the code<br>Term remaining entry omits that a holdover reads 'term over' | 7 |

Healer hint: The likeliest failure is a stale closure: hand-chosen flags or the request counter read from the render that sent the request; keep endChosen/dueDayChosen and the latest request id in refs and check them when the promise resolves.
</details>

## Discovery Findings

| Area | Finding | File | Implication |
|---|---|---|---|
| needs: core renewal helper to sit beside | present. renewal_term.rs:1-20 uses time::{Date, Month}; suggested_renewal_term(prior_term_end, today) = same_date_next_year(start)?.previous_day()?; private same_date_next_year rolls a missing Feb 29 to Mar 1; 7 tests (l.32-83) incl. leap cases and Date::MAX → None; mod.rs re-exports only suggested_renewal_term. | crates/rentbook-core/src/leasing/domain/renewal_term.rs | Add same_date_months_later(day, months) (missing day → 1st of next month) and suggested_term_end(start, months) beside it; for 12 months it equals same_date_next_year, so suggested_renewal_term may be re-expressed with all 7 tests unchanged. Checked arithmetic, None at extremes. |
| needs: month arithmetic helpers in core | present (partial). shared/rent_period.rs RentPeriod::of/next/prev/first_day (years 1..=9999); shared/clock.rs:39 uses today().replace_day(1); no N-months helper exists. | crates/rentbook-core/src/shared/rent_period.rs | Tracking-start default = max(start, today.replace_day(1)); month difference via year*12+month on time::Date; no RentPeriod loop. |
| needs: today-only command pattern | present. backup.rs:153-156 suggested_file_name_in: session.with_store(|_, today| Ok(today))? — writes nothing, no id, locked-vault error when locked. Wrapper pattern leases.rs:94-126. Tests: session_on(dir, date) with FixedClock (tests/commands.rs:1196), today() 2026-05-10 (l.48). | src-tauri/src/commands/backup.rs | Command 74 in commands/leases.rs: pub async fn suggest_draft_term(session, start: String) + suggest_draft_term_in(session, &str): parse start, then with_store for today. |
| needs: IPC date parsing | present. leases.rs:490-503 parse_date → CommandError::validation("enter each date as YYYY-MM-DD") for malformed/impossible dates (test l.546); iso_date(Date) l.475. | src-tauri/src/commands/leases.rs | Reuse parse_date/iso_date; map a None from the core helper at calendar extremes to a redacted Validation, never panic. |
| needs: LeaseRowDto / lease_row with today | present. leases.rs:34-55 LeaseRowDto (18 camelCase fields, last ending_soon); lease_row(lease, today, has_pending_renewal) l.437-463 computes renewal for Active and is_holdover; list_leases_in l.199-220 patches needs_tracking_start/ending_soon; display_status l.465; Lease::is_holdover lease.rs:299. | src-tauri/src/commands/leases.rs | term_remaining computed in lease_row from lease.term() and today, Some for Draft/Signed/Active, None for Ended/Cancelled (matches UI RENT_CHANGEABLE, LeaseDetail.tsx:19); the rule itself a pure core fn. |
| needs: exact current termRemaining semantics | present. leaseDisplay.ts:56-64: today<start → 'starts <formatDay(start)>'; today>end → 'term over'; else months=(endY-todayY)*12+(endM-todayM): 0 'ends this month', 1 '1 month left', else 'N months left' (day ignored). Tests leaseDisplay.test.ts:148-157 (term 2026-06-01..2027-05-31: 05-20 starts 1 Jun 2026; 06-01 11 months left; 2027-04-15 1 month left; 2027-05-02 ends this month; 2027-06-01 term over). | ui/src/screens/leaseDisplay.ts | Port these 5 cases as Rust tests. DTO value: structured (startsOn date / monthsLeft / endsThisMonth / termOver) worded by the UI with formatDay, or finished text; only String/integer fields (no_path_commands follows types). |
| needs: UI callers of localToday/termEnd/termRemaining | present. DraftLeaseForm.tsx:27 localToday, :33 termEnd, :49 default prop today=localToday(), :78 termEnd(value,12) in chooseStart, :185 termEnd(start, months) in shortcuts; LeaseDetail.tsx:6 import, :229 termRemaining(..., new Date()) in RENT_CHANGEABLE; TrackingStartPanels.test.tsx:5,52 localToday; leaseDisplay.test.ts:3,154-157. Nothing else. | ui/src/screens/DraftLeaseForm.tsx | Delete all three and their imports; LeaseDetail renders lease.termRemaining; leaseDisplay tests become wording-only or are dropped. |
| needs: DraftLeaseForm today prop | present but unused. today?: string (DraftLeaseForm.tsx:15-16, 49) is never passed; only render site LeasesScreen.tsx:270-278; only importers LeasesScreen.tsx and TrackingStartPanels.test.tsx. | ui/src/screens/LeasesScreen.tsx | Delete the prop; DraftLeaseForm needs a call prop (or injected suggest fn) from LeasesScreen. |
| needs: all today-dependent code in DraftLeaseForm | present. l.69 startedAlready = start<today; l.70 firstOfThisMonth; l.71 thisMonthStart; l.72 trackingStart; l.79 due day Math.min(28, start day) unless dueDayChosen; l.108-116 submit adds trackingStart/openingBalance when startedAlready; l.123 'From <formatDay(thisMonthStart)>'; l.261-266 note 'Starts {start === today ? "today" : "in the future"}' — a today comparison the task did not name. | ui/src/screens/DraftLeaseForm.tsx | Command 74 must also say whether the start is today (startsToday bool or a three-state before/today/future) and carry the tracking-start default used by the option label and the submit. |
| conflict: endChosen/dueDayChosen with async defaults | LeasesScreen.test.tsx fillDraft (l.45-56) types Start, End, Due day synchronously; chooseStart sets end/due day only if not hand-chosen (DraftLeaseForm.tsx:78-79). | ui/src/screens/LeasesScreen.test.tsx | Apply defaults on response, re-checking the chosen flags then (functional setState/refs); latest start's response only; test End typed before the response resolves. |
| needs: tests reading the machine clock or asserting sync after typing a start | present. TrackingStartPanels.test.tsx:52 expects localToday() first-of-month; fillDraft (l.26-37) relies on 2024-06-01 < machine today, l.79 on 2099-06-01 > it; l.47 and l.80 check 'Before Rentbook' synchronously. LeasesScreen.test.tsx:127-138 asserts End 2031-03-14, Due day 15, '2 years' → 2032-03-14 and 'Starts in the future: billing begins on 15 Mar 2030' synchronously after typing 2030-03-15. | ui/src/screens/TrackingStartPanels.test.tsx | Rewrite to answer suggest_draft_term from a mocked fakeCall and use findBy/waitFor; pin trackingStart to the mock value. |
| needs: fakeCall default for command 74 | present. leaseFixture.ts:73-87 fakeCall answers list_* itself; others go to answers[command] ?? DEFAULT_ANSWERS[command] (l.53-57: get_lease_ledger, get_lease_deposit, list_documents); an unanswered command 74 resolves undefined. | ui/src/screens/leaseFixture.ts | Add a default suggest_draft_term answer (fixed fake today); the form must also survive a rejected/undefined response (show nothing derived from today, refuse a started-already submit). |
| needs: LeaseRowDto literals to update | present. Rust: leases.rs lease_row; src-tauri/tests/commands.rs:1261 full-row equality (Active 2026-05-10..2027-05-09 as of FixedClock) and :1709 serialization with exact JSON at :1732 (Cancelled → termRemaining null). Other tests only receive rows. TS full literals in 4 files: leaseFixture.ts:26-48, TenantsScreen.test.tsx ~220-238, PropertiesScreen.test.tsx ~432-450, leaseDisplay.test.ts ~32-50. | src-tauri/tests/commands.rs | Rust: 2 files; TS: 4 files + contract.ts; add termRemaining in the same commit. |
| guard g4: command registration and count pins | present. build.rs COMMANDS (73); lib.rs:37 generate_handler!; capabilities/default.json allow-<kebab> per command; permissions/autogenerated/*.toml (73, git-tracked, generated by tauri_build). Pins: tests/commands.rs:672 declared.len()==73 and :713 functions.len()==73 (pub async fn + spawn_blocking); tests/no_path_commands.rs:613 count==73. | src-tauri/tests/commands.rs | Add suggest_draft_term to COMMANDS, generate_handler!, capabilities (allow-suggest-draft-term), commit the generated permissions toml, bump all three pins to 74. |
| guard g5: contract.ts mirror | present. contract.ts Commands interface (l.519), COMMAND_ARG_KEYS (l.652), LeaseRowDto l.137-156. contract.test.ts:47-55 checks arg keys vs generate_handler! and Rust param names; DTO fields checked only for expense structs. | ui/src/ipc/contract.ts | Add suggest_draft_term {args:{start}; result: DraftTermSuggestionDto}, ['start'], the DTO, and termRemaining by hand; typecheck is the only guard on the field shape. |
| guard g6: no path-like names | present. no_path_commands.rs follows every type a command names through src/ and core; fails on path/dir/folder fragments and on types it cannot find (time::Date fails; String/bool/u8/Option plain). | src-tauri/tests/no_path_commands.rs | New DTO and term remaining use only String/bool/integers/Option and enums defined in src/ or core; avoid names containing 'dir'. |
| guard g1/g2: UI date maths and the clock | present. CLAUDE.md:58-61 and docs/design-guide.md:16-18 list localToday/termEnd/termRemaining as known breaks. Other clock reads: activity.ts:12 Date.now (idle timer, out of scope) and LeaseDetail.tsx:229 new Date(). | CLAUDE.md | Remove both sentences; afterwards no new Date( in ui/src/screens. |
| guard g3: core purity | present. rentbook-core Cargo.toml:13 time =0.3.55 default-features=false; macros only in dev-deps. | crates/rentbook-core/Cargo.toml | Helpers use only time::Date/Month; no new deps or features; tests may use time::macros::date!. |
| guard g22: decisions.md location | present. docs/roadmaps/rentbook/decisions.md; l.101 holds the h15 renewal-end rule. | docs/roadmaps/rentbook/decisions.md | Append the month-end rule, termRemaining status rule and command 74 decision there. |
| needs: h17 tracking-start backstop | present. lease_tracking.rs:20-35 refuses tracking start < term start or > today; draft_lease_in (leases.rs:223-268) checks with today. | crates/rentbook-core/src/billing/domain/lease_tracking.rs | max(start, 1st of today's month) is always within bounds when start < today; save path unchanged. |
| needs: GLOSSARY terms | present (partial). GLOSSARY.md has Holdover (l.13), Ending soon (l.168), tracking start (l.82); no 'Term remaining' or 'Suggested term end'. | GLOSSARY.md | Add entries for Term remaining and Suggested term end. |
| needs: baseline | present. HEAD df92a8e (horizon 34); working tree only docs/roadmaps/rentbook/discoveries.md modified (memory compaction). |  | Command 74 is next; nothing to fold in. |
| needs: RenewForm independence | present. No termEnd/localToday outside DraftLeaseForm; renewal tests read renewalStart/renewalEnd from the row. | ui/src/screens/LeaseLifecyclePanels.test.tsx | RenewForm and its tests need no change. |

## Repo guards this plan works under

| Guard | Enforces | Phases and how they comply |
|---|---|---|
| g1 | The UI never computes money or dates (ADR 0001); DraftLeaseForm.tsx localToday/termEnd and leaseDisplay.ts termRemaining are listed as known breaks to fix, not copy | term-remaining-from-rust: removes the leaseDisplay.ts termRemaining date maths; the UI only words a value Rust computed; draft-form-uses-suggestion: deletes the last UI date maths (localToday, termEnd); the form renders command values only |
| g2 | The local date comes only from LocalDateClock (src-tauri/src/clock.rs, time local-offset); everything else takes the injected Clock; chrono not used | term-remaining-from-rust: today comes from the session's injected Clock passed to lease_row; core takes today as a parameter; suggest-draft-term-command: today read only through Session::with_store from LocalDateClock/FixedClock; core takes today as a parameter; draft-form-uses-suggestion: the UI no longer reads a clock for dates; today comes from Rust |
| g3 | rentbook-core is pure domain: normal deps thiserror and time only, no IO/SQL/crypto/Tauri | term-remaining-from-rust: the core rule uses only time::Date, no new dependency or feature; suggest-draft-term-command: core helpers use only time::Date/Month; time macros only in dev-dependency tests |
| g4 | Every command is in build.rs COMMANDS, generate_handler! and capabilities, is pub async fn using spawn_blocking; command count pinned at 73 (commands.rs:672 and :713, no_path_commands.rs); permissions/autogenerated too | term-remaining-from-rust: no command added; count pins stay 73; suggest-draft-term-command: added to build.rs COMMANDS, generate_handler!, capabilities and autogenerated permissions; pub async fn with spawn_blocking; pins raised to 74 |
| g5 | ui/src/ipc/contract.ts mirrors every command (type map + argument-name map) and DTO fields | term-remaining-from-rust: LeaseRowDto mirrored by hand in contract.ts; typecheck guards every TS literal; suggest-draft-term-command: Commands type map, COMMAND_ARG_KEYS ['start'] and the DTO mirrored in contract.ts so contract.test.ts passes; draft-form-uses-suggestion: uses the contract.ts entry added in the previous phase; no contract change |
| g6 | No #[tauri::command] parameter, result or field has a path type or a name containing path/dir/folder | term-remaining-from-rust: the DTO uses only String, u32 and an enum defined in src-tauri; no field name holds path/dir/folder; suggest-draft-term-command: parameter 'start' and DTO fields are plain String/u8/bool/Option with no path/dir/folder fragment |
| g7 | CSP pinned; no inline style except data-driven widths | term-remaining-from-rust: no inline style added; suggest-draft-term-command: no CSP or style change; draft-form-uses-suggestion: className styling only, no inline style |
| g8 | Only tauri-plugin-dialog | suggest-draft-term-command: no plugin added |
| g9 | check-pins.sh, core deps == thiserror time, cargo fmt --check, clippy -D warnings, cargo test --locked, ui typecheck/test/build | term-remaining-from-rust: Rust and TS literals change in this same phase so fmt, clippy, cargo test, typecheck, test and build stay green; suggest-draft-term-command: no UI consumer yet, so the gate stays green with the command unused by the screens; draft-form-uses-suggestion: async test rewrites land with the form change, so typecheck, test and build stay green |
| g10 | cargo deny, npm audit, gitleaks; local only with user consent |  |
| g11 | Runs the g9 gate before a push |  |
| g13 | Never push; commit only when asked; subject 'Horizon N — <what> (Rentbook)' | draft-form-uses-suggestion: no push; the one horizon commit is made only when the user asks, with the 'Horizon 35 — … (Rentbook)' subject |
| g14 | Never launch the app; never touch ~/Library/Application Support/app.rentbook.desktop | draft-form-uses-suggestion: no app launch; the user does hand checks |
| g15 | Leases never end automatically (ADR 0002); expiration flags display only | term-remaining-from-rust: display only; nothing ends a lease; suggest-draft-term-command: suggestion only; no lease is ended or changed |
| g16 | Every in-scope invariant INV-X# has a test named inv_x#_… |  |
| g17 | No real personal data in tests/fixtures | term-remaining-from-rust: fixtures keep invented data; draft-form-uses-suggestion: mock answers use invented dates and data |
| g18 | No network, HTTP clients, telemetry, CDN assets or web fonts | suggest-draft-term-command: no network |
| g19 | Dependencies pinned exactly | suggest-draft-term-command: no new dependency |
| g20 | Migrations: new file + bump array, never edit applied ones, upgrade test |  |
| g21 | Errors redacted, no ids; no window.confirm/alert/prompt; className styling; GLOSSARY terms | term-remaining-from-rust: wording uses GLOSSARY terms; suggest-draft-term-command: errors are redacted Validation with no ids; draft-form-uses-suggestion: no window.confirm/alert/prompt; failure text redacted; GLOSSARY wording |
| g22 | Read decisions.md before changing behaviour; read docs/design-guide.md before touching a screen; tests next to code | term-remaining-from-rust: design-guide read before editing LeaseDetail.tsx; draft-form-uses-suggestion: design-guide read before touching the screen; decisions.md updated; draft-form-uses-suggestion: decisions.md read before the change and appended at its real path |
| g23 | #![forbid(unsafe_code)] in every crate root; warnings are errors | suggest-draft-term-command: clippy -D warnings clean; forbid(unsafe_code) kept |

## Out of Scope
- Any change to notice period, Notice Deadline or Ending soon (h34)
- General edit-lease — needs its own decision
- Rewriting stored lease dates or migrating drafts — only suggestions change
- Other UI date/money computations not on CLAUDE.md's known-breaks list (deposit 1×/2×/3× rent shortcut, formatDay, money.ts)
- Changing the renewal rule or RenewForm (h15, already in Rust)
- Showing term remaining on new surfaces or changing its wording
- A new INV id
- Automatic lease ending (ADR 0002)
- Running security scans locally; launching the app or hand checks (g14)
- Re-expressing suggested_renewal_term on the new N-month helper: optional, allowed only if all 7 renewal tests pass unchanged; otherwise renewal_term.rs is left alone (h15 already correct)
- activity.ts Date.now idle timer: not lease date maths, out of scope

## Success Criteria
- (1) Pure core helpers next to suggested_renewal_term, unit-tested: suggested term end = day before same date N months later, a missing date rolls to the 1st of the next month first (2026-06-01+12→2027-05-31; 2026-08-31+6→2027-02-28; 2028-02-29+12→2029-02-28; 2026-01-31+1→2026-02-28; 2026-03-31+6→2026-09-30; Dec/Jan crossover); h15 renewal tests unchanged and green; due-day default = min(28, start day); started already = start < today; tracking-start default = later of start and the 1st of today's month; term remaining 'starts <start>' / 'N months left' / '1 month left' / 'ends this month' / 'term over' by calendar-month difference, re-pinning every current leaseDisplay.test.ts case. (2) One new command 74 (e.g. suggest_draft_term) taking a start date, returning ends for 6/12/24, due-day default, startedAlready and tracking-start default; today only from LocalDateClock via Session::with_store; pub async fn + spawn_blocking; in build.rs COMMANDS, generate_handler!, capabilities, autogenerated permissions; count pins 73→74 (commands.rs x2, no_path_commands.rs); mirrored in contract.ts; no path-like names; malformed start → redacted Validation. (3) LeaseRowDto.termRemaining computed in Rust as of session today: set for Draft, Signed, Active (holdover → 'term over'), null for Ended/Cancelled; LeaseDetail renders exactly today's text. (4) grep finds no localToday, termEnd, termRemaining or DraftLeaseForm `today` prop in ui/src; DraftLeaseForm calls the command on each start change and applies the 1-year default end (unless end hand-chosen), shortcut ends, due-day default (unless hand-chosen), the Before Rentbook section and tracking-start option from the response; TrackingStartPanels/leaseDisplay/draft tests rewritten against a mocked command, none reads the machine clock. (5) CLAUDE.md's known-breaks sentence removed (and design-guide §1 exception line); decisions.md gets the month-end rule, termRemaining status rule and command 74 as the one source of draft defaults. (6) No migration, no new INV id, no change to notice period / Notice Deadline / Ending soon; stored dates unchanged. (7) Full g10 gate green.
- Add term remaining to lease rows: LeaseRowDto.termRemaining, computed by a core rule and rendered by LeaseDetail with unchanged text; `grep -rn "termRemaining(\|new Date(" ui/src/screens/LeaseDetail.tsx ui/src/screens/leaseDisplay.ts` finds nothing
- Add draft term suggestion command: Command 74 suggest_draft_term, registered, mirrored in contract.ts and covered by core and command tests, returning the draft term suggestion for a start as of the session's today
- Change draft form to use Rust suggestions: DraftLeaseForm rendering every date default from suggest_draft_term; `grep -rnE "localToday|termEnd|termRemaining\(|today\?:|new Date\(" ui/src/screens` finds nothing and no screen test reads the machine clock

## Candid Review

Verdict: **Go**. Biggest worry: the draft form becomes asynchronous — latest-start-wins, hand-chosen End/Due day re-checked when the answer arrives, and Save blocked while pending or failed must all hold, or the first billing day / opening balance are dropped silently. Size checks: none apply (a stateless read; nothing accumulates).

## Alignment Preview

User accepted the first preview ("Looks right — continue"). Two candid concerns applied before the gate: phase 1's `new Date(` grep narrowed to its own files (screens-wide check moved to phase 3); both Rust LeaseRowDto literals in `src-tauri/tests/commands.rs` listed.

## Quality Gate

Path: lite. Critic: 0 blockers, 1 major, 10 minor. Major healed (phase 3's `git diff -- contract.ts` criterion could not pass with one shared uncommitted tree; replaced by a field-shape check). Minors fixed in place: duplicate changes bullet, deferred duplicates, missing guard notes (g4, g22 on phase 1; g7 on phase 2). Accepted debt: phase 1 names 11 files against the small-slice guide of 10 (four are literal-only edits). No verification call needed. Verdict: pass after heal.

## Cost

Agent calls: 7 (memory brief, analysis, discovery, decompose, candid review, rubrics, critic) against a budget of 7–9. No stage overran.

## Full analysis

Domain shape: business — It moves Leasing rules a landlord recognises (term end and month-end rule, due day, tracking start, term remaining) into the domain core; IPC and UI only carry them.

| Term | Meaning |
|---|---|
| Suggested term end | The editable end Rust offers for a draft: day before the same date N months after the start, a missing day rolling to the 1st of the next month first. |
| Draft term suggestion | Command 74's single response for a start: shortcut ends, due-day default, started already, tracking-start default, as of today. |
| Term remaining | Where today sits in a lease term: 'starts <day>', 'N months left', 'ends this month' or 'term over'; on LeaseRowDto for Draft/Signed/Active, absent for Ended/Cancelled. |
| Tracking start | The day Rentbook bills from for a lease that started before today; draft default = later of start and the 1st of this month (h17 bounds). |
| Started already | The draft start is before today; opens the Before Rentbook section. |
| Due day | Rent due day 1–28; draft default = start's day capped at 28 unless chosen. |
| Holdover | An Active lease past its term end, never ended automatically; its term remaining reads 'term over'. |
| Today | The local date from LocalDateClock, given to commands through Session::with_store only. |

**Assumptions**
- confirmed: a suggested term end is the day before the same date N months later, a missing date rolling to the 1st of the next month first (31 Aug + 6 → 28 Feb), matching h15 renewals; saved leases keep their dates
- confirmed: term remaining keeps today's text: Draft, Signed, Active show it (holdover 'term over'), Ended and Cancelled show nothing
- confirmed: one new command (74), called on each start change, returns the shortcut ends, due-day default, started-already and the tracking-start default
- Horizon 34 is committed (df92a8e); command count is 73, so the new one is 74
- Term remaining crosses IPC as a small structured value (startsOn+date, monthsLeft+count, endsThisMonth, termOver); the UI only words it with formatDay; or Rust returns finished text — visible text identical either way
- suggested_renewal_term may be re-expressed on the new helper only if every existing renewal test passes unchanged; otherwise renewal_term.rs is left alone
- The 1-year default is the 12-month value of the same response; no second call for a shortcut
- The command writes nothing and takes no lease id; it runs through Session::with_store only to get today
- Tracking-start default is a full ISO day; create_draft_lease's h17 check stays the save backstop
- While a response is pending or failed, the form shows nothing derived from today and refuses to submit a started-already draft; only the latest start's response applies
- RenewForm needs no change (h15 renewalStart/renewalEnd from the row)
- UI and Rust LeaseRowDto literals gain termRemaining in the same single commit

**Risks**
- Stale async responses overwriting a newer start's values; needs latest-request-wins and a test
- Form goes sync→async; existing DraftLeaseForm/TrackingStartPanels/LeasesScreen tests must await the mocked command, and the fake call must answer command 74
- A started-already draft submitted before the response could lose trackingStart/openingBalance
- endChosen/dueDayChosen hand-chosen semantics could be lost when defaults arrive async
- Term-remaining month-difference drift vs the JS (calendar months, not days)
- Reworking suggested_renewal_term could change renewal suggestions
- Command-count pins in several places (commands.rs x2, no_path_commands.rs, build.rs, generate_handler!, capabilities, permissions)
- no_path_commands.rs name check (dir/path/folder anywhere) on new field names
- LeaseRowDto field ripple to every Rust and TS literal/fixture
- Any clock read outside LocalDateClock, or tests depending on the machine date
- Checked date arithmetic at calendar extremes must map to redacted Validation, not panic
