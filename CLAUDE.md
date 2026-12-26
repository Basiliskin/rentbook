# Rentbook

A single-user, local-first desktop app for a private landlord: who owes what, what
is expiring, where the documents are. It is Rust and Tauri 2, with a React and
TypeScript UI. **It holds tenants' personal data and money records, encrypted, on one machine.**

## Layout

- `crates/rentbook-core`: pure domain rules (Leasing, Billing, shared kernel, application
  layer). Normal deps are `thiserror` and `time` only (g9). No IO, SQL, crypto or Tauri.
- `crates/rentbook-vault`: keys, Argon2, recovery words, encrypted blobs, SQLCipher open/backup.
- `crates/rentbook-store`: SQLite repositories and migrations (`static MIGRATIONS: [Migration; N]`).
- `src-tauri`: Tauri commands (`src/commands/`), capabilities and CSP. The tests in
  `src-tauri/tests/` pin the command list, CSP and no-path rules (`no_path_commands.rs`).
- `ui/`: React screens (`src/screens/`), IPC contract (`src/ipc/contract.ts`) and styles (`src/styles/`).
- `docs/`: the spec (`Rentbook — Personal Lease & Rent Manager.md`), ADRs,
  `design-guide.md` (read it before touching a screen), and roadmaps
  (`roadmaps/rentbook/decisions.md` holds the binding decisions).
- `GLOSSARY.md`: the domain words. Use them in code and UI text, and avoid the `_Avoid_` terms.

## The gate (g10)

All of these must pass before you say you are done. CI (`.github/workflows/ci.yml`) and
`.githooks/pre-push` run the same list.

```sh
scripts/check-pins.sh                                    # every dependency pinned exactly
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked                          # slow in debug (Argon2), several minutes
npm ci --ignore-scripts --prefix ui                      # once; if EALLOWSCRIPTS, prefix with `env -u npm_config_allow_scripts`
npm --prefix ui run typecheck
npm --prefix ui test
npm --prefix ui run build
```

Security scans run in CI only: `cargo deny check` (config `deny.toml`), `npm audit` and
`gitleaks` (`.gitleaks.toml`). Run them locally only if the user agrees to the network calls.

## Hard rules

Never do these:
- **Never push** (g13). Commit when asked. Pushing happens only when the user asks.
- **Never launch the app** (`npm run tauri:dev`, `tauri dev`, `cargo run -p rentbook-app`), and never
  read, write or delete anything under `~/Library/Application Support/app.rentbook.desktop` (g14).
  That folder is the landlord's only copy of the vault. There is no undo. The user does all hand checks.
- **No network** except future Google Drive backup (spec C1/C5). Don't add HTTP clients,
  telemetry, CDN assets or web fonts. `deny.toml` bans reqwest, hyper and ureq.
- **Only one Tauri plugin: `tauri-plugin-dialog`** (h24). `src-tauri/tests/plugins.rs` checks
  that `Cargo.lock` holds no `tauri-plugin*` package except `tauri-plugin`, `tauri-plugin-dialog`
  and `tauri-plugin-fs` (the last only as the dialog's dependency), so renamed dependencies are
  caught too. It also checks that `.plugin(` is called once, for the dialog. `deny.toml` also bans the riskiest plugins (shell, http, fs outside
  dialog, and others) anywhere in the dependency tree.
- **No real personal data** in tests or fixtures (h1). Use invented names, and emails on
  `example.test` or `example.invalid`. gitleaks checks emails and IBANs.

Architecture rules:
- **The UI never computes money or dates** (ADR 0001, g8). It renders what commands return.
  Money is integer minor units (`ui/src/screens/money.ts` only formats and parses). Time comes
  from the injected Clock in Rust.
- **Leases never end automatically** (ADR 0002). Expiration flags are display only.
- **Commands:** each one is in `build.rs` COMMANDS, `generate_handler!` and capabilities, and is a
  `pub async fn` using `spawn_blocking` (g1, `src-tauri/tests/commands.rs`). Mirror it in
  `ui/src/ipc/contract.ts` (g2); `contract.test.ts` checks the Expense DTO field names against
  `commands/expenses.rs`. Expense categories are data: the UI gets them from `list_expense_categories`
  and sends a `categoryId`, never a hard-coded name list. No command takes or returns a filesystem path (g3).
  `src-tauri/tests/no_path_commands.rs` checks the source of every `#[tauri::command]` in
  `src/commands/*.rs`: no parameter, result or field in them (followed through the structs and
  enums of `src-tauri/src` and rentbook-core) has a path type (`Path`, `PathBuf`, `OsStr`,
  `OsString`, `FilePath`, `Url`) or a name holding `path`, `dir` or `folder` anywhere, ignoring
  case and separators (`pathname`, `filePath`, `outdir`). It checks the Rust name and every name
  the webview sees (serde `rename`, `alias`, `rename_all`, `rename_all_fields`, and Tauri's
  camelCase parameters). It cannot see a path hidden in a plain `String` with another name, so
  review those by hand.
  Errors are redacted and carry no ids.
- **CSP** is pinned by `src-tauri/tests/csp.rs` (g4). `blob:` goes only in img-src and frame-src.
  Style with `className`. Don't use inline `style` except for data-driven widths.
- **`#![forbid(unsafe_code)]`** stays in every crate root (g5).
- **Migrations:** add a new file and bump the array. Never edit an applied migration. Each one
  gets an upgrade test from an old vault (g7, spec §14).
- **Ledger is append-only** (INV-B1). Corrections are reversals and adjustments.
- **Leasing and Billing** talk only through read ports (`LeaseTermsQuery`, and
  `LastPostedRentPeriodQuery` in the other direction). There is no SQL outside store and vault.
- **Store mapping** uses fixed match strings, never `Display`/`to_string` (h6).
- **The local date** comes only from `LocalDateClock` (`src-tauri/src/clock.rs`), through
  `time`'s `local-offset` feature. Nothing else reads the local offset; everything else takes
  the injected Clock. chrono is not used (decision of 2026-12-14, replacing h10's chrono line).
- **Every invariant** `INV-X#` that is in scope has a test named `inv_x#_…` (g11).
- **Confirmation follows the decisions, action by action** (spec §12 as narrowed by later decisions):
  - typed phrase, inline (`TypedConfirmation`): cancel a lease (h13), discard a draft lease (h16),
    restore, which replaces the vault, and deleting the safety copy (h25);
  - End lease: no typed phrase. A date, a can't-be-undone warning naming the lease, then Save (h14);
  - bulk delete of Documents: a simple in-page Yes / Cancel (`BulkDeleteConfirm`, h27);
  - delete an Expense, and delete a vendor no Expense names: a simple in-page Yes / Cancel
    (D28). A vendor an Expense names is never deleted, only hidden (INV-E3);
  - undo a deposit Hold: a simple in-page Yes / Cancel (`BulkDeleteConfirm` labelled "Confirm undo",
    decision of 2026-12-19). It appends a Hold reversal; the Hold stays listed;
  - undo a Deduction or a Refund: a simple in-page Yes / Cancel (`BulkDeleteConfirm` labelled
    "Confirm undo", decision of 2026-12-26). It appends a reversal, and undoing an UnpaidRent
    Deduction also reverses its DepositTransfer; the record stays listed. Each is undone once, and a
    reversal never (INV-B25);
  - undo a Payment, RentCharge or Adjustment line in the Ledger: a simple in-page Yes / Cancel
    (`BulkDeleteConfirm` labelled "Confirm undo", decision of 2026-12-25). It appends a Reversal; the
    line stays listed. Other lines offer no Undo (INV-B21);
  - delete an unused, landlord-added Expense category: a simple in-page Yes / Cancel
    (`BulkDeleteConfirm`, decision of 2026-12-24); the nine built-in categories are renamed
    only, never deleted (INV-E5);
  - write-off: a required reason, no typed phrase (h20);
  - closing a slide-over drops unsaved input without asking (h13).

  A new destructive action needs a decision before it is built. Never use `window.confirm`,
  `alert` or `prompt` (g12).
- **Dependencies** are pinned exactly: Rust `"=x.y.z"`, npm exact versions, lockfiles committed,
  `--locked` and `npm ci` (h6). `scripts/check-pins.sh` checks this.

## Working style

- Read the relevant decisions in `docs/roadmaps/rentbook/decisions.md` before changing behaviour.
  If your change contradicts one, stop and ask.
- Keep changes as small as the goal. Add tests next to the code (`*.test.tsx`, `crates/*/tests/`).
- Commit subjects for horizon work follow `Horizon N — <what> (Rentbook)`.
