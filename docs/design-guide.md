# Rentbook screens — design guide

A short guide for building or changing a screen. It describes what the app already
does (horizons 11–27), so new screens look and behave like the existing ones. The
spec's UI section is §12; the binding decisions are in `docs/roadmaps/rentbook/decisions.md`.

## 1. The rule above all others

**The UI shows; Rust decides** (ADR 0001, guard g8). A screen never computes a balance,
total, due date, term end, overdue count or filter roll-up. It calls a command and
renders what comes back. If a screen needs a number or date that no command returns,
add it to a Rust command (and to `ui/src/ipc/contract.ts`), and don't derive it in TypeScript.

- Money arrives as integer minor units. Show it with `formatMinor` and read typed amounts
  with `toMinorUnits` (`ui/src/screens/money.ts`). Never add, subtract or prefill a total.
- Dates arrive as ISO strings. Don't call `new Date()` or `Date.now()` for logic. Rust has
  the injected Clock.
- Refusals come from Rust as a `CommandError` with a redacted, id-free message. Show that
  message as it is, and don't rewrite it or re-check the rule in the UI.

## 2. Layout

- **Shell:** a left sidebar (`Sidebar.tsx`, pages in `PAGES`) and a main area. The sidebar
  foot holds the vault name and **Lock**. A new top-level page goes into `PAGES` with an icon.
- **Page header:** every page starts with `PageHeader` (crumb "Rentbook / Page", `h1`,
  and at most one primary action such as "+ Add").
- **Lists:** a card holding a table (`card.css`, `table.css`). Status is shown as a pill
  (`pill-active`, `pill-signed`, `pill-draft`, `pill-ended`). Row actions are small
  buttons at the row end.
- **Add and edit:** always in the page-owned right-hand `SlideOver`, never a new page or
  a modal over a modal. It closes on Escape, scrim click, Cancel or a successful save.
  Unsaved input is dropped without asking. The first field gets focus.
- **Large views:** document preview uses the wide `PreviewWindow`. The Documents page uses
  a filter bar above the gallery and a selection tray for bulk actions.
- **Window:** the minimum target is 1024×720. Check that the layout fits it.

## 3. Look

- Use only the tokens in `ui/src/styles/tokens.css`: `--ink`, `--ink-2`, `--ink-3` for text,
  `--line`, `--bg`, `--card`, `--accent`, and `--ok`/`--warn`/`--bad` with their `-soft`
  backgrounds, plus `--radius` and `--shadow`. Add a new token there before using a new colour.
- Buttons: `btn-primary` (one per view, for the main action), `btn-secondary`,
  `btn-ghost`, `btn-small`, and `btn-danger` for destructive actions.
- System font only. No web fonts, CDN assets or remote images (spec C1, and the CSP blocks them).
- **Styling is by `className` only.** The CSP has no `'unsafe-inline'`, so `style={…}` is
  allowed only where a value is data-driven (today just the Overview bar width).
- CSS lives in `ui/src/styles/components/<component>.css` or `styles/screens/<page>.css`,
  imported from `styles/index.css`. Each file is named after the component or page it styles.

## 4. Behaviour

- **Destructive actions** confirm the way their decision says (spec §12, narrowed later):
  - **Typed phrase** with `TypedConfirmation`, shown inline next to what it destroys:
    cancel a lease (h13), discard a draft lease (h16), restore, which replaces the vault, and
    deleting the safety copy (h25).
  - **End lease** (h14): no typed phrase. The panel takes a date and shows a can't-be-undone
    warning naming the lease, and Save ends it.
  - **Bulk delete** of Documents (h27): a simple in-page Yes / Cancel (`BulkDeleteConfirm`).
  - **Delete an Expense**, and **delete a Vendor** no Expense names (D28): the same in-page Yes /
    Cancel. A Vendor an Expense names offers no Delete, only Hide (INV-E3).
  - **Undo a deposit Hold** (horizon 31): the same in-page Yes / Cancel, labelled "Confirm undo".
    The Hold stays listed as undone; a Hold is undone once and a Hold reversal never.
  - **Undo a Deduction or a Refund** (horizon 37): the same in-page Yes / Cancel, labelled "Confirm
    undo", on its own row under the record. The question names the kind, amount and date, and for a
    Deduction for unpaid rent says that the rent it paid becomes unpaid again. The record stays listed
    as undone. Rust's `canUndo` flag decides, for a Hold too.
  - **Undo a ledger line** (horizon 36): the same in-page Yes / Cancel, labelled "Confirm undo", only
    on a Payment, RentCharge or Adjustment; other lines offer no Undo (INV-B21). The question names the
    line, and for a RentCharge says what happens to the month's rent and the money that covered it.
    The line stays listed as undone. Rust's `canUndo` and `reversed` flags decide, not the entry kind.
  - **Delete an Expense category** (horizon 32): the same in-page Yes / Cancel, asking "Delete
    the category <name>?", only for an unused, landlord-added one. The nine built-in categories
    and any category an Expense uses offer no Delete, only Rename (INV-E5). Rust's `builtIn` and
    `inUse` flags decide; the UI never matches names.
  - **Write-off** (h20): a required reason instead of a typed phrase.
  - A new destructive action gets its confirmation style from a decision; don't pick one alone.
  Never use `window.confirm`, `alert` or `prompt` (g12).
- **Busy:** while a command runs, disable the form's buttons and show progress in a
  `role="status"` line. Don't let the same action be sent twice.
- **Errors:** a refusal shows in a `role="alert"` paragraph at the top of the panel or
  form (`SlideOver` takes a `refusal` prop). Keep the user's input so they can fix it.
- **Empty states:** say plainly that there is nothing yet ("No documents yet."). When a filter
  matches nothing, say so instead of showing an empty table.
- **After a save:** reload the owning page only (decisions h17–h20). Cross-page refresh is
  still an open question, so don't invent one.
- **Keyboard:** every action is a real `<button>` or form submit. Escape closes panels,
  and labels are tied to inputs (the `Field` pattern in `DraftLeaseForm.tsx`).
- **Secrets:** `SecretFields` is the password-or-recovery-words chooser for opening a vault
  (import, restore, go back to the safety copy). Choosing or changing a password (setup, recovery, Settings) uses
  plain `type="password"` fields like `RecoveryScreen`, cleared after every submit. Passwords and
  recovery words never go into logs, the URL or local storage.

## 5. Words

- Use the terms in `GLOSSARY.md` and none of its `_Avoid_` terms: "Lease", not
  "Contract"; "Payment", not "Receipt"; "Lock", not "Log out".
- Buttons say what they do ("Record payment", "End lease"), not "OK" or "Submit".
- Messages are short, plain sentences. They hold no ids, file paths or stack traces.

## 6. Tests for a screen

- Each screen has a `*.test.tsx` next to it (vitest and Testing Library) that mocks
  `invoke` and checks what the user sees.
- Query by role and accessible name (`getByRole("button", { name: "End lease" })`),
  never by class name. The Unlock tests query 'Unlock Rentbook' (g15).
- Use invented data only, with emails on `example.test`, never a real person (decision h1).
- A new command needs an entry in `contract.ts` and must pass `contract.test.ts` (g2).
