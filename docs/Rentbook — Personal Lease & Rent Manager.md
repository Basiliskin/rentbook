# Rentbook — Personal Lease & Rent Manager
**Spec v0.5 · 2026-12-18 · Status: Draft · Owner: (you)**

> One-liner: *who owes me what, what's expiring, and where are my documents.*
> Single-user, local-first desktop app for a private landlord managing their own units.
> Not a SaaS. No tenant-facing features. Replaces the spreadsheet.

---

## 1. Goals

| # | Goal |
|---|------|
| G1 | Track properties, units, tenants, leases and their lifecycle |
| G2 | Accurate per-lease rent ledger: charges, payments, credits, arrears |
| G3 | Deposit accounting as a liability, with evidence-backed deductions |
| G4 | Expense tracking (repairs included) + accountant-friendly annual report |
| G6 | Document archive linked to any entity |
| G7 | Encrypted backup/restore to Google Drive |
| G8 | Dashboard of what needs attention (arrears, expirations, reminders) |

## 2. Non-Goals (explicitly out)

Portals (tenant/owner), online payment processing, tenant screening, e-signatures,
listing syndication, messaging hubs, multi-user/RBAC, tax engine, mobile apps,
background daemons, event sourcing, CQRS infrastructure, microservices, message brokers,
multi-currency, use on more than one computer (no sync/merge), repairs board/work orders,
cash or check payments, loan/mortgage principal tracking, index-linked rent, extra recurring charges
(utilities, building fees), non-monthly billing, per-tenant balance splits.

## 3. Hard Constraints

- **C1 — Local-only.** All data at rest on device. The *only* permitted network calls
  are Google Drive backup/restore. No telemetry, no CDN assets, no external fonts/JS.
- **C2 — Encrypted at rest.** DB, document blobs, and backups are all encrypted.
- **C3 — One third-party API.** Google Drive, OAuth scope `drive.file` only.
- **C4 — Modular monolith with DDD tactical patterns where they pay for themselves.**
  One process, one SQLite file. Module boundaries are kept; distributed-system
  machinery (async events, data copies between modules) is not.
- **C5 — Fully offline** except backup/restore.
- **C6 — One currency per installation.** Chosen at setup, immutable afterwards.
- **C7 — One computer.** Each installation is the single source of truth. A second
  machine is only for recovery after loss/theft (restore replaces everything).

## 4. Ubiquitous Language

| Term | Meaning |
|------|---------|
| Property | A building/address you own |
| Unit | A rentable space within a property |
| Tenant | A person on a lease (minimal PII) |
| Lease | Legal agreement: unit + tenants + term + rent schedule + deposit |
| Term | Agreed date range of a lease |
| ActualEnd | Date the lease really ended (≤ term.end on early termination) |
| RentSchedule | Append-only list of `{effectiveFrom: RentPeriod, amount}` for a lease |
| RentPeriod | A billing month, `YYYY-MM` (value object) |
| Today | The device's local calendar date (system time zone) |
| Charge | An amount owed (rent) posted to a ledger |
| Payment | A bank transfer actually received, allocated to charges (only payment method) |
| Payer | Free-text note of who sent a payment (tenant, parent, ...); balances are per lease, not per tenant |
| Credit | The unallocated part of a payment, applied to future charges |
| Adjustment | Manual correction entry (fixes a mistake) |
| WriteOff | Debt on an ended lease the landlord gives up collecting; a recorded loss, not a correction |
| Reversal | An opposite entry that cancels a prior entry (never edit/delete) |
| Deposit | Money the tenant transferred as security, held as a liability, not income |
| Guarantee | Bank guarantee or promissory note given as security instead of money; has amount + expiry; not money held |
| Deduction | Move-out transfer from deposit to cover unpaid rent (points at the unpaid months) or damage/cleaning (needs evidence) |
| OpeningBalance | One entry per lease giving what it owed (or had in credit) on the day tracking started in Rentbook |
| AnnualReport | Per calendar year: one section per property (income received, expenses, write-offs) plus a General section for expenses not tied to a property; by date money moved |
| GeneralExpense | An Expense with no property (e.g. accountant fee, bank fee) |
| Carry-over | Moving a held deposit from a lease to its renewal |
| Expense | Cost of owning/operating (repair, tax, insurance) |
| Vendor | Anyone the landlord pays: a tradesperson, company, bank, city or accountant |
| Document | A scanned file linked to any entity |
| Snapshot | An encrypted backup of the database plus a list of referenced blobs |
| Arrears | Overdue outstanding balance (a projection, not stored state) |
| Occupancy | Derived from active leases (a projection, never stored on Unit) |

## 5. Architecture

Modular monolith on **Tauri 2** (D1). All domain logic, persistence, crypto and network
live in the **Rust core**; the **TypeScript UI** runs in the webview and only renders and
calls commands.

```
/crates/rentbook-core/src (Rust core library; no Tauri, SQLite, network or crypto deps)
  /shared       { Money, DateRange, RentPeriod, ids, clock }
  /leasing      { domain, app, infra }
  /billing      { domain, app, infra }
  /expenses     { domain, app, infra }      (later slices)
  /properties   { domain, app, infra }      (later slices)
  /documents    { domain, app, infra }      (later slices)
/src-tauri/src            (Tauri app crate; depends on rentbook-core)
  /commands     { thin Tauri command handlers → application services }
  /crypto       { key hierarchy, AEAD envelope }
  /backup       { port: SnapshotStore, adapter: GoogleDrive }
/ui                       (TypeScript; no domain rules, no money arithmetic)
```

The Cargo workspace root lists `crates/rentbook-core` as a member; the Tauri app crate
joins it when it is created and depends on `rentbook-core`, never the other way round.

Libraries (indicative): `rusqlite` with `bundled-sqlcipher`, `argon2`,
`chacha20poly1305`, `hkdf`/`sha2`/`hmac`, `keyring` (OS keychain), `reqwest` (Drive
only), `zeroize` (key wiping), `proptest` (property tests).

Rules:
- `ui → (Tauri IPC) → commands → application services → domain`. Only `infra` touches
  SQLite, Drive, filesystem.
- Money and dates cross IPC as integer minor units and ISO dates; the UI never computes
  balances, it displays what the core returns.
- **Webview lockdown:** strict CSP (`default-src 'self'`), no remote URLs loaded, Tauri
  capabilities allow only the app's own commands (no shell, no fs, no http plugins).
  The webview makes **zero** network calls; Drive traffic is Rust-only.
- Cross-module references **by ID only**. No aggregate loads another module's aggregate.
- A module that needs another module's data reads it through a **read-only query port**
  owned by the providing module (e.g. Billing asks `LeaseTermsQuery` for a lease's
  rent schedule, dueDay and actualEnd). No duplicated copies kept in sync.
- Domain events are **in-process and synchronous**: handlers run inside the same
  SQLite transaction as the command that raised them. A handler failure rolls back the
  whole command. No async dispatch, no outbox, no broker.
- Read models are plain SQL queries/projections; they may join across modules.
- Time comes from an injected `Clock` (testable); "today" is the local calendar date.
- Stack: Tauri 2 + Rust core + TypeScript/React UI (D1, D25 decided).

## 6. Bounded Contexts

### 6.1 Leasing (Core)

**`Tenant` AR** — id, displayName, phone, email, notes.
- MUST NOT store government ID numbers by default (PII minimization).

**`Lease` AR** — id, unitId, tenantIds[], term: DateRange, rentSchedule: RentSchedule,
dueDay: int, depositAmount: Money, noticeDays?: int, status, endReason?, actualEnd?,
renewedFromId?.
- `noticeDeadline` = term.end − noticeDays (derived): last day either side can give
  notice of not renewing. Absent when noticeDays is not set.

Lifecycle:

```
Draft ──sign──► Signed ──(today ≥ term.start)──► Active ──end──► Ended
  │                 └──cancel──► Ended (Cancelled)
  └──discard──► (deleted; Draft only)
```

- **Draft** — being edited; no effect on anything. May be deleted.
- **Signed** — committed, start date in the future. Reserves the unit's date range.
- **Active** — today ≥ term.start. `LeaseActivator` promotes Signed → Active on app open
  (idempotent, same pass as `RentPoster`).
- **Holdover** — an Active lease where today > term.end. Not a separate status, a derived
  flag. The lease keeps billing monthly at its last rent until the landlord ends or
  renews it. **A lease never ends automatically.**
- **Cancel** — a Signed lease the tenant backs out of before term.start ends with
  `endReason = Cancelled`; no rent is ever billed and its date range is released.
- **Ended** — terminal; only by an explicit `EndLease(actualEnd, reason)` or by a
  renewal activating. `endReason ∈ {MovedOut, Terminated, Renewed, Cancelled}`:
  `MovedOut` = ended on/after term.end; `Terminated` = ended before term.end.

Renewal = **new Lease** with `renewedFromId`, created as Draft and signed while the prior
lease is still Active. When the renewal activates, in **one transaction**: the prior lease
ends with `endReason = Renewed`, the renewal becomes Active, and the deposit carries over
(§6.2). Old terms are never mutated.

Rent change mid-lease: command `ChangeRent(leaseId, effectiveFrom, amount)` appends to the
RentSchedule. `effectiveFrom` MUST be a period with no RentCharge posted yet (no
retroactive changes; use an Adjustment instead).

Invariants:
- **INV-L1** term.start < term.end; if set, actualEnd ≥ term.start (may be after
  term.end, for a holdover). endReason `Terminated` ⇔ actualEnd < term.end.
- **INV-L2** No two leases in `{Signed, Active}` for the same unit may have overlapping
  effective ranges: Ended → `[term.start, actualEnd]`; Signed → `[term.start, term.end]`;
  Active → `[term.start, max(term.end, today)]` (a holdover keeps occupying the unit). A renewal may overlap only
  its own `renewedFromId` lease, and only while that lease is Active.
  Enforced by the `LeaseOverlapPolicy` domain service **inside the write transaction**
  (SQLite serializes writers, so check-then-insert is race-free). The partial unique
  index in §11 is a backstop for "one Active lease per unit", not a full guard: SQLite
  cannot express date-range exclusion.
- **INV-L3** dueDay ∈ [1, 28] (avoids month-length edge cases).
- **INV-L4** Every rent amount > 0; deposit ≥ 0.
- **INV-L5** Status transitions only as in the diagram above.
- **INV-L6** RentSchedule is append-only, ordered by effectiveFrom, first entry
  effectiveFrom = period of term.start.

Events: `LeaseSigned`, `LeaseActivated`, `RentChanged`, `LeaseEnded(endReason)`,
`LeaseRenewed`.

Query port exposed: `LeaseTermsQuery { rentFor(leaseId, period), dueDay(leaseId),
billablePeriods(leaseId, upTo) }`.

### 6.2 Billing (Core)

Billing owns no copy of lease terms. It reads them through `LeaseTermsQuery`.

**`LeaseLedger` AR** — append-only entries per lease.
- Entry types: `OpeningBalance`, `RentCharge`, `Payment`, `Adjustment`, `DepositTransfer`,
  `WriteOff`.
- Entry: id, type, signedAmount: Money, period?: RentPeriod, date, note,
  payer? (Payment only, free text), reversesEntryId?, allocations? (for credit-side entries).
- Payment `date` = the date the transfer arrived in the bank account.

**Opening balance (moving off the spreadsheet):**
- A lease that existed before Rentbook gets one `OpeningBalance` entry dated the day
  tracking starts (`trackingStart`). Positive = owed, negative = credit, zero allowed.
- It covers all rent for periods that **started before** `trackingStart`. The first
  period RentPoster bills is the first period starting on or after `trackingStart`.
- A positive opening balance is a charge (period = the period before `trackingStart`)
  and is allocated to like any charge.
- **INV-B10** At most one `OpeningBalance` per lease, and it is the lease's earliest entry.
- Leases created fresh in Rentbook have no opening balance; billing starts at term.start.

Allocation (applies to `Payment`, `DepositTransfer` and `WriteOff`):
- Each credit-side entry is split into allocations against open charges plus an
  **unallocated remainder** (the Credit).
- Default order: oldest period first.
  The user may override allocation manually when recording a payment.
- When a new charge posts and the ledger holds unallocated credit, the credit is
  applied automatically, recorded as an allocation entry (append-only).
- Reversing a payment reverses its allocations; the charges reopen.

Invariants:
- **INV-B1** Entries are immutable. Corrections are **reversing entries**, never edits/deletes.
- **INV-B2** Unique `RentCharge` per (leaseId, period) → rent posting is **idempotent**.
- **INV-B3** balance = Σ entries. Outstanding per charge = charge − allocations to it.
- **INV-B4** For every credit-side entry: Σ(allocations) + unallocated = amount;
  unallocated ≥ 0; no charge is allocated beyond its amount.
- **INV-B5** All amounts in the installation currency (C6); Money VO rejects anything else.

Domain service **`RentPoster`**: for each Active (and each Ended-but-not-fully-posted)
lease, posts a `RentCharge` for every billable period up to today, using
`LeaseTermsQuery.rentFor`. Billable periods run from term.start (or the first period
starting on/after the opening balance date, if one exists) through `actualEnd` for an
Ended lease, or through today for an Active lease (including holdover). Idempotent (INV-B2). Runs on app open after `LeaseActivator`,
plus manual trigger.
- A charge posts at period start. `dueDate(period)` = day `dueDay` of that month.
- A charge is **overdue** when today > dueDate(period) and outstanding > 0.
- Partial first/last months: full charge posts; landlord adds a manual `Adjustment`
  (no proration engine in v1, D7).

Late fees: **not modelled.** If ever needed, a manual `Adjustment` with a note covers it.

**Write-off:** `WriteOff(leaseId, amount, reason)` — allowed only when the lease is Ended;
`reason` required; amount ≤ current outstanding. Allocated oldest-first like a payment.
Written-off amounts leave the Arrears projection and appear in the write-offs export.
- **INV-B9** WriteOff only on Ended leases, non-empty reason, never exceeds outstanding.

**Guarantee claim:** money received from claiming a Guarantee is recorded as a normal
`Payment` with payer `guarantee claim`, linked to the Guarantee document. In the same
transaction the Guarantee is marked claimed (§6.5).

**`DepositAccount` AR** — one per lease. Entries: `Hold`, `CarryIn`, `CarryOut`,
`Deduction`, `Refund`, and the reversals that undo a `Hold`, `Deduction` or `Refund`.
- A deposit is a **liability held**, not income.
- `Hold` recorded manually when money is actually received.
- **Carry-over on renewal:** in the renewal transaction (§6.1), a `CarryOut` on the old
  account and an equal `CarryIn` on the new one. If the renewal's depositAmount
  differs, the landlord records an extra `Hold` or a `Refund` for the difference.
- **Settlement** happens only on `LeaseEnded` with `endReason ≠ Renewed`. The lease's
  Dashboard entry shows "deposit to settle" until held = 0.
- **INV-B6** held = Σ(Hold + CarryIn) − Σ(CarryOut + Deduction + Refund) ≥ 0 at all times,
  leaving out every entry that was undone. Undoing a `Hold` is refused when it would take
  held below 0.
- **INV-B15** Still to come = agreed deposit − Σ(Hold not undone), and a new `Hold` may not
  exceed it. Money kept or refunded was received, so it never counts as still to come.
- **INV-B24** A `Deduction` or `Refund` has an amount > 0 in the account's currency.
- **INV-B25** A `Deduction` or `Refund` is undone at most once, by an appended reversal; the
  original stays listed and a reversal is never undone.
- Each `Deduction` has a `kind`: `UnpaidRent` | `Damage` | `Cleaning` | `Other`.
- **INV-B26** A `Deduction` or `Refund` is recorded only on an Ended lease with
  `endReason ≠ Renewed`, from its move-out date (`actualEnd`) on. A Cancelled lease has no
  move-out date and can be settled at once.
- **INV-B27** The landlord enters the date of a `Deduction` and of a `Refund`. It is not before
  the move-out date (a Cancelled lease has no such limit) and not after today.
- **INV-B7** `Damage`, `Cleaning` and `Other` deductions MUST have ≥ 1 stored Document as
  evidence when recorded. Evidence belongs to the deposit account and is not a document link.
  `UnpaidRent` deductions take no document; their paired `DepositTransfer` MUST be
  allocated only to open charges on that lease (the unpaid months are the evidence),
  and the amount MUST NOT exceed the lease's outstanding.
- **INV-B8** Only an `UnpaidRent` `Deduction` writes a paired `DepositTransfer` credit entry
  in the LeaseLedger, with the Deduction's amount and date, in the same transaction (two
  aggregates, one transaction: acceptable because both live in the same SQLite file). The
  transfer is allocated like a payment. Undoing the Deduction reverses that transfer in the
  same transaction. `Damage`, `Cleaning` and `Other` stay in the deposit account only.
- **INV-B28** Deleting Documents, singly or in bulk, is refused when a `Deduction` not undone
  would be left without evidence.

Events: `RentPosted`, `PaymentRecorded`, `DepositSettled`.

### 6.3 Expenses (Supporting)

**`Expense` AR** — id, propertyId?, unitId?, vendorId?, category, amount: Money, date, note,
documentIds[].
- No propertyId = **general expense** (accountant fee, bank fee). Not split across
  properties; reported in its own section.
- **INV-E1** unitId set ⇒ propertyId set and the unit belongs to that property.
- `category` comes from a list seeded at setup: Repair, Insurance, PropertyTax,
  BuildingFees, AgentFees, Accountant, BankFees, MortgageInterest, Other. The landlord can
  add and rename categories in Settings; a category in use cannot be deleted.
- **INV-E5** A category any Expense names, of any year or Property, is never deleted, and
  neither is one of the nine built-in categories, whatever it has been renamed to (they are
  told apart by their seed key, not their name). A landlord-added category no Expense names
  can be deleted after a simple in-page Yes / Cancel.
- **INV-E6** Expense category names are trimmed, non-empty, at most 255 characters and
  unique ignoring case (compared trimmed, with Unicode lowercase). A rename keeps the
  category's id and, for a built-in one, its seed key, so every Expense in it shows the
  new name.
- **Mortgages:** only the interest is recorded, as a `MortgageInterest` expense. Loan
  principal and balances are out of scope.
- Repairs are ordinary Expenses (category `Repair`) with photos/invoices attached.
  There is no work-order or repairs board in v1.
- The vendor is optional: a small shop purchase needs none.
- Until a Settings screen exists, categories are the seeded list only; adding and renaming
  come with Settings (D24 unchanged, only its timing).
- An Expense is the landlord's own note of money paid, not a ledger: it can be **edited**
  in place, and **deleted** after a simple in-page Yes / Cancel (D28). Deleting it leaves
  its Documents in place, only unlinked from it.

**`Vendor` AR** — id, name, phone?, email?, address?, businessNumber?, note?, hidden.
- Anyone the landlord pays is a vendor: a plumber, a cleaning firm, the bank (mortgage
  interest), the city (property tax), the insurer, the accountant.
- **No bank details** are stored. The vendor holds personal data and lives in the vault
  like a tenant does.
- A vendor stands alone: it is not linked to a Tenant (paying a tenant for a repair means
  a separate vendor) and not tied to a Property (each Expense says where the money went).
- **INV-E2** Vendor names are unique, compared case-insensitively after trimming.
- **INV-E3** A vendor named by any Expense cannot be deleted, only hidden. A vendor no
  Expense names can be deleted after a simple in-page Yes / Cancel (D28).
- **INV-E4** A hidden vendor cannot be chosen for a new Expense or a changed vendorId;
  Expenses that already name it keep it. Hidden vendors can be shown and unhidden.
- Renaming a vendor changes the name everywhere it appears (it is the same business).
- Documents can be linked to a vendor (`EntityKind` vendor, per the h21 link decision).
- Vendor page totals are per calendar year by the date paid, the same basis as the
  AnnualReport (D18).

Events: `ExpenseRecorded`.

### 6.4 Properties (Supporting)

**`Property` AR** — id, address: Address VO, units: Unit[] (entities inside the AR).
**`Unit`** — id, label, specs (beds/baths/area/notes). May be a whole apartment or a single
room. When a property has exactly one unit, the UI hides the unit level.
- **INV-P1** Unit label unique within property.
- Occupancy MUST NOT be stored here — it is a Leasing projection.

### 6.5 Documents (Generic)

**`Document` AR** — id, blobAddress, size, mime, originalName, addedAt, tags,
reminderDate? (e.g., insurance renewal), links: (module, entityId, role)[],
guarantee?: { amount: Money, expiresOn: Date, claimed?: { amount: Money, on: Date,
paymentEntryId } } (set when the document is a Guarantee).
- **INV-D1** A Guarantee can be claimed at most once; claimed.amount ≤ guarantee.amount.
- A **Guarantee** is a Document linked to a lease with role `guarantee`. It never enters
  the DepositAccount. Its expiry date feeds the Reminders projection.
- Blob store: local, **content-addressed by HMAC-SHA256(blobKey, plaintext)**. A plain
  SHA-256 would let anyone holding the files confirm a known document is present.
  Same file twice → same address → stored once.
- Each blob encrypted individually (AEAD, key from the `blobs` HKDF path). DB stores
  metadata only.
- Deleting a Document removes its row; a blob is garbage-collected locally when no
  Document references it **and** no retained snapshot references it (§10).

### 6.6 Backup (Infrastructure — not a domain context)

- Port: `SnapshotStore { putSnapshot, putBlob, hasBlob, list, get, getBlob, delete }`.
- Adapter: `GoogleDriveAdapter` behind an anti-corruption layer. Domain knows nothing
  about Google. Swapping to Dropbox/S3/NAS = one new adapter.
- Model: `BackupManifest` (see §10).

## 7. Context Map

```
Leasing ──LeaseTermsQuery (read port)──► Billing   (rent schedule, dueDay, billable periods)
Leasing ──LeaseActivated(renewal)──► Billing       (deposit carry-over, same txn)
Leasing ──LeaseEnded(reason≠Renewed)──► Billing    (flag deposit for settlement)
All modules ──(module, entityId) refs──► Documents
Backup ──port: SnapshotStore──► adapter: GoogleDrive   [ACL]
```

All arrows are synchronous, in-process, in the caller's transaction.

## 8. Read Models (Dashboard & Reports)

| Projection | Definition |
|------------|------------|
| Arrears | Per lease: outstanding per charge + aging days; credit balance shown separately |
| Occupancy | Per unit/property, derived from Active leases |
| Expirations | Active leases with no Signed renewal: if noticeDeadline exists, flagged from 14 days before it; otherwise from 60 days before term.end (both configurable) |
| Holdovers | Active leases past term.end: "renew or end it?" |
| Deposits to settle | Ended (non-renewed) leases with held > 0 |
| Cashflow | Monthly payments received − expenses (deposits excluded: liability, not income) |
| AnnualReport | Per calendar year, one section per property + a General section, cash basis (by date money moved): income = Payments (incl. guarantee claims) + DepositTransfers (a deduction turns held money into income on its date) + Damage, Cleaning and Other Deductions, read from the deposit account because they write no DepositTransfer (INV-B8); expenses; write-offs. Deposit Holds/Refunds/Carry-overs excluded. |
| Reminders | Computed on app open: overdue rent, expiring leases, deposits to settle, Document.reminderDate, guarantees expiring within 30 days, stale backup |

- Local notifications only. No email/SMS, no daemon.
- Exports: **AnnualReport** per property/year for the accountant (summary + detail
  rows for income, expenses, write-offs); ledger CSV per lease.

## 9. Security Requirements

**Key hierarchy (key wrapping):**

```
master key (MK) = 256 random bits, generated once at setup, never changes
  ├─ HKDF-SHA256 "db"     → SQLCipher raw key
  ├─ HKDF-SHA256 "blobs"  → blob AEAD key + blob HMAC key
  └─ HKDF-SHA256 "backup" → snapshot AEAD key

KEK_pw  = Argon2id(password, salt, params)  — OWASP params, ~1 s on user hardware
KEK_rec = recovery key (256 random bits, shown once as printable words/QR)

keyfile = { salt, argon2Params, wrap(KEK_pw, MK), wrap(KEK_rec, MK) }
```

- Changing the password re-wraps MK only. **Nothing is re-encrypted.** Old backups stay
  readable because MK is unchanged:
  - a snapshot's header opens with the password that was current when it was made, **or**
    with the recovery key (which never changes). Restore always asks for one of them, also on
    the installation that made the snapshot; the already-unlocked MK is never used for it.
- SQLCipher is opened with the **raw** derived key (`PRAGMA key = "x'…'"`), skipping
  SQLCipher's own KDF.
- **No password reset.** Losing both password and recovery key = data unrecoverable.
  Setup MUST show the recovery key and require the user to confirm they saved it.
- **Auto-lock** after inactivity (default 15 min, configurable): closes the SQLCipher
  connection, zeroes MK and all derived keys in memory, returns to the unlock screen.
- ALL UI assets bundled in the app; zero external requests from the webview (§5).
- Drive OAuth refresh token stored in **OS keychain**. Only ciphertext leaves the device.
- Drive file names are opaque (UUIDs for snapshots, HMAC addresses for blobs).
  No plaintext metadata leaked to Google.
- **Google Cloud project:** OAuth consent screen MUST be set to **"In production"**.
  In "Testing", refresh tokens expire after 7 days for any scope beyond basic profile,
  so backups would silently fail after a week. `drive.file` is a non-sensitive scope,
  so production status should not need Google's app verification (confirm during
  Slice 2).

Threat model:

| Threat | Mitigation |
|--------|------------|
| Laptop theft | Encryption at rest (DB + blobs); auto-lock drops keys from memory |
| Google-side breach | Drive holds ciphertext only; opaque names |
| Known-file confirmation | HMAC blob addresses, not plain SHA-256 |
| Forgotten password | Recovery key (offline) |
| Accidental data loss | Retention + quarterly restore drills |
| Malware on live unlocked machine | Acknowledged out of scope |

## 10. Backup & Restore (Google Drive)

### Snapshot format

```
[ plaintext header ]  magic, formatVersion, salt, argon2Params,
                      wrap(KEK_pw, MK), wrap(KEK_rec, MK), nonce
[ AEAD ciphertext ]   XChaCha20-Poly1305(backupKey, nonce, AAD = header)
                        └─ manifest { schemaVersion, appVersion, installationId,
                                      createdAt,
                                      dbSha256, dbSize, blobAddresses[] }
                        └─ database file (SQLCipher copy, see step 1)
```

The header is authenticated as AAD, so it cannot be altered without detection.
No compression: SQLCipher pages and blobs are already encrypted and do not compress,
and scans/photos are already compressed formats.

### Manual export file (format version 2)

A manual export is one file that holds the database **and** the document files. Parts follow
each other in this order; every integer is little-endian.

| Length (bytes) | Part |
|---|---|
| 202 | Header: magic `RBSN` (4), `formatVersion` = 2 (2), salt (16), Argon2 memory in KiB, passes and lanes (4 each), password wrap (72), recovery wrap (72), nonce (24) |
| 8 | Length of the sealed body, including its 16-byte tag |
| that length | Sealed body: the AEAD ciphertext described above |
| 4, then that many | For each address in `blobAddresses`, in the same order: the length of the stored blob file, then that file unchanged |

Nothing follows the last document. Inside the sealed body, the manifest comes first:
`schemaVersion` (8), `appVersion` and `installationId` (each a 4-byte length, then UTF-8),
`createdAt` in unix seconds (8), `dbSha256` (32), `dbSize` (8), the number of blob addresses (4),
then 32 bytes per address. The database copy takes up the rest. A stored blob file is a version
byte (1), a nonce (24), then XChaCha20-Poly1305 ciphertext with its tag; the associated data is
the version byte and the address as 64 lowercase hex digits.

Version 1 is the same header with `formatVersion` = 1, then the sealed body up to the end of the
file, with no body length and no documents. It can still be imported but is no longer written.

- **What is visible:** someone who has the file but not the password or recovery words can see
  how many documents it holds and how big each one is, but not their names or contents.
- **Left-out files:** a document whose stored file is missing, damaged or unreadable does not stop
  a manual export. It is not listed in `blobAddresses`, and the export reports it. Its Document
  record and links are still in the database copy, so a manual import accepts the file and that
  document simply has no file to open. The restore pipeline's check that every Document's blob
  is present (step 5) does not apply to a manual import, nor to a restore from a local export
  file.
- **Drive backup:** Drive keeps the database plus the address list, with blobs uploaded separately
  (D12). It can reuse the same sealed body without any document bytes after it.

### Backup pipeline
1. Take a consistent DB copy with the **SQLite online backup API** (works with
   SQLCipher; output is a SQLCipher file under the same `db` key). Do not use
   `VACUUM INTO` (its encryption behaviour under SQLCipher is binding-dependent).
2. **Blobs are uploaded individually, once.** For each blob address the manifest
   references, upload only if `hasBlob` is false. Blobs are already encrypted locally;
   they are uploaded as-is.
3. Encrypt manifest + DB copy into the snapshot format above; random nonce per snapshot.
4. Upload via OAuth loopback flow; scope **`drive.file`** (app sees only its own files).
5. Retention: last **14 daily + 12 monthly** snapshots, **plus one year-end snapshot per
   calendar year kept forever** (the first successful snapshot on/after 1 January, i.e.
   the prior year's final state). Configurable (D3). After pruning
   snapshots, delete Drive blobs referenced by no retained snapshot.

- Manual "Back up now" + backup on app close if stale > 24h. Closing shows progress
  and allows "skip this time"; it never blocks shutdown indefinitely.
- Status panel: last successful backup timestamp; warn if stale > 7 days.
- Failures: retry with backoff; NEVER delete local data on backup failure; single-flight lock.

**Foreign-newer warning (C7):** on app open and in the Backup panel, if Drive holds a
snapshot from a different `installationId` that is newer than local data, warn:
"A newer backup from another computer exists. Rentbook does not merge; restoring will
replace this computer's data." Never auto-restore.

### Restore pipeline
1. List snapshots (or choose a local export file) → user picks one → typed confirmation
   (destructive op).
2. Download → read header → obtain MK by unwrapping with the password or recovery key the user
   types for that snapshot → decrypt (AEAD tag verifies header + body) → verify dbSha256.
3. Reject snapshots with schemaVersion **newer** than the running app.
4. Download any blobs in `blobAddresses` missing locally.
5. Write the restored vault into a staging folder beside the profile folder, open it there with
   the typed secret, run forward migrations if older, `PRAGMA integrity_check`, and close it,
   reporting any close error; check every Document's blob is present (Drive only — documents
   left out of a local export file do not stop its restore). Force the staged files and folders
   to disk.
6. Swap in two folder exchanges, each a single rename: the staged vault takes the safety-copy
   place (pushing any older safety copy into staging), then the profile folder and the safety
   copy swap. The profile folder always holds one whole vault, and the replaced vault is kept as
   the one safety copy. The exchange (`RENAME_SWAP`) exists on macOS only; elsewhere restore is
   refused before anything is written. A crash between the two exchanges keeps the vault in use
   but may lose the older safety copy. Only the running copy of Rentbook holding the lock file
   beside the profile folder may restore; at launch it removes a leftover staging folder.
7. **Go back** puts the safety copy in use and keeps the vault in use as the new safety copy,
   so going back twice returns to where it started. It asks for the copy's own password or
   recovery words, opens the copy where it is, runs `PRAGMA integrity_check` **before** any
   forward migration, then migrates, closes it (reporting any close error) and forces it to disk,
   then exchanges the two folders in one rename. Documents are not checked one by one: a missing
   document file shows as missing after the switch, and the landlord can go back again. A failed
   go back never changes the vault in use. A wrong secret changes no byte of the copy; a copy
   refused as damaged is never migrated, and only SQLite finishing an interrupted write may touch
   it. If a step after the integrity check fails, the copy may already be in the current database
   format: its records are the same, but an older Rentbook may no longer open it. A copy without
   its keyfile or database is reported as an incomplete safety copy.
8. **Delete the safety copy** works on any copy, also one that cannot be opened, while the vault
   in use stays open: it removes a leftover staging folder, renames the safety copy to the
   staging name in one step, syncs the parent folder, then removes it. A delete that stops
   halfway leaves no partial copy on offer; the launch clean-up removes the rest (INV-S31).
9. **The commands** for restore, go back, the safety-copy check and delete take no path and
   return none: the export file is the one chosen in Rust's open window. They run only while the
   vault is Unlocked, refuse a session without the lock, and hold the session from the first
   check to the end. A restore or go back that succeeds ends Locked; one that fails leaves the
   same vault Unlocked with its error (INV-S32). A second running copy is refused at every way
   into the vault.

### Drill (SRE rule)
> A backup you've never restored isn't a backup.

- Restore path ships in the SAME slice as backup.
- **Quarterly drill:** restore latest snapshot into a scratch profile; verify counts,
  balances, and a random document open. Checklist documented in repo.

## 11. Persistence Sketch

Tables prefixed per module: `properties_*`, `leasing_*`, `billing_*`, `expenses_*`,
`documents_*`, plus `schema_migrations` and `settings`
(holds the installation currency).

- Money stored as **integer minor units + currency code**. No floats anywhere.
- Schema migrations run on app start for the live DB **and** on restore (same code path).
- Backstop indexes (the real INV-L2 guard is `LeaseOverlapPolicy`, §6.1):

```sql
CREATE UNIQUE INDEX one_active_lease_per_unit
ON leasing_lease(unit_id) WHERE status = 'ACTIVE';

CREATE UNIQUE INDEX one_rent_charge_per_period
ON billing_entry(lease_id, period) WHERE type = 'RENT_CHARGE';

```

## 12. UI (Minimal, Desktop-First)

Screens: Setup (currency, password, recovery key) · Unlock · Dashboard ·
Properties/Units · Lease detail (terms + rent schedule + ledger + credit + deposit + docs) ·
Record payment (manual entry, with allocation preview) · Expenses · Documents ·
Backup panel · Settings.
- Keyboard-friendly. Destructive ops require typed confirmation.
- Wrong master password → clear error, no data loss.

## 13. Delivery Slices & Acceptance Criteria

### Slice 1 — Core loop + manual encrypted export/import
Setup/unlock with key wrapping, Properties/Units, Tenants, Leases (full lifecycle incl.
renewal and rent change), RentPoster, payments with allocation and credit, arrears view.
CSV import of units/tenants/opening balances (SHOULD).
- [ ] Adding a lease that started 2 years ago with an opening balance of ₪0 posts no
      past rent and shows no arrears.
- [ ] Posting rent twice creates exactly one charge (idempotency test).
- [ ] Overlapping Signed/Active leases for a unit are rejected; a renewal overlapping
      only its predecessor is accepted.
- [ ] Activating a renewal ends the predecessor with `Renewed` in the same transaction.
- [ ] Early termination stops rent posting after `actualEnd`'s period.
- [ ] A lease past term.end with no action keeps billing and appears under Holdovers.
- [ ] A lease with noticeDays = 60 ending June 30 is flagged from mid-April; without
      noticeDays it is flagged from May 1.
- [ ] Rent change applies from its effectiveFrom period; retroactive change is rejected.
- [ ] Overpayment leaves a credit that auto-applies to the next posted charge.
- [ ] Arrears view matches hand-computed fixture ledger.
- [ ] Correction via reversal leaves full audit trail; original entry untouched.
- [ ] Password change does not re-encrypt the DB; old export still opens.
- [ ] Recovery key unlocks when password is unknown.
- [ ] Auto-lock closes the DB and requires re-unlock.
- [ ] Manual encrypted export → import into fresh profile reproduces state.

### Slice 2 — Drive backup/restore + first drill
- [ ] Inspecting Drive shows ciphertext only; opaque filenames; scope is `drive.file`.
- [ ] Consent screen is "In production"; backup still works 8+ days after authorizing.
- [ ] Tampered snapshot (body **or** header) is rejected.
- [ ] Clean-machine restore reproduces balances.
- [ ] Newer-schema snapshot is rejected with clear message.
- [ ] A newer snapshot from another installation triggers the warning; nothing auto-restores.
- [ ] Snapshot made before a password change restores on the same installation with
      the new password, and on a clean machine with the recovery key.
- [ ] Drill checklist committed and executed once.

### Slice 3 — Deposits, Expenses, Documents
- [ ] Damage/Cleaning/Other deduction without a stored Document as evidence is rejected (INV-B7).
- [ ] UnpaidRent deduction without a document is accepted, allocates only to open
      charges, and is rejected if it exceeds outstanding.
- [ ] Deposit held never goes negative under any operation sequence (INV-B6).
- [ ] Renewal carries the deposit over; no settlement is prompted for the old lease.
- [ ] General expense (no property) appears only in the General section.
- [ ] A vendor name that matches another ignoring case is rejected (INV-E2).
- [ ] Deleting a vendor that an Expense names is rejected; hiding it keeps that Expense
      and the vendor's yearly totals unchanged (INV-E3).
- [ ] A hidden vendor cannot be picked for a new Expense; unhiding makes it pickable (INV-E4).
- [ ] Deleting an Expense leaves its Documents in place, unlinked.
- [ ] AnnualReport totals match stored entries for a property/year; December rent paid
      in January lands in January's year; deposit Holds are excluded.
- [ ] Write-off on an Active lease is rejected; on an Ended lease it clears it from Arrears.
- [ ] Claiming a Guarantee records one Payment; a second claim is rejected.
- [ ] Blob dedupe: same file linked twice stores one blob locally and on Drive.
- [ ] Clean-machine restore reproduces documents; each opens correctly.
- [ ] A blob referenced only by a retained snapshot is not garbage-collected.

### Slice 4 — Reminder dashboard
- [ ] Dashboard surfaces: overdue rent, leases expiring ≤ 60 days without a renewal,
      deposits to settle, document reminders, stale backup.
- [ ] All projections verified against fixture data.

## 14. Verification

- Unit test per invariant (INV-* → test, traceable).
- Property-based test: ledger balance = Σ entries and INV-B4 hold under random
  sequences of charges, payments, reversals and credits.
- Property-based test: INV-B6 holds under random deposit operations incl. carry-over.
- Event handler idempotency: delivering `LeaseActivated` twice changes nothing.
- Handler failure test: a throwing handler rolls back the originating command.
- Migration tests: (a) live DB upgrade v(N−1) → v(N); (b) restore v(N−1) snapshot into v(N).
- Clock-injected tests for period boundaries, dueDay and overdue edges.
- Pre-release checklist includes one full backup→restore cycle.

## 15. Decision Log

| ID | Decision | Status | Notes |
|----|----------|--------|-------|
| D1 | Stack: Tauri 2, Rust core, TS UI | DECIDED | See ADR-0001 |
| D2 | AEAD primitive | DEFAULT | XChaCha20-Poly1305 (random 192-bit nonces are safe) |
| D3 | Retention 14 daily + 12 monthly + yearly forever | DECIDED | DB-only snapshots ~1 MB; blobs stored once |
| D4 | Working name "Rentbook" | OPEN | Rename freely |
| D5 | Renewal = new lease + renewedFromId | DECIDED | Old terms never mutated; deposit carries over |
| D6 | No late fees | DECIDED | Not charged today; Adjustment covers a rare case |
| D15 | Write-off as its own entry type | DECIDED | Ended leases only; reason required; separate from Adjustment |
| D16 | Guarantee claim = Payment | DECIDED | Guarantee marked claimed once |
| D17 | Opening balance per lease, no history import | DECIDED | Spreadsheet kept as a Document |
| D18 | AnnualReport is cash basis, calendar year | DECIDED | Deductions count as income on their date |
| D19 | Evidence required only for non-rent deductions | DECIDED | UnpaidRent deductions point at the unpaid months |
| D20 | One computer, no sync | DECIDED | Warn on newer snapshot from another installation |
| D21 | General expenses not split | DECIDED | Own section in AnnualReport; accountant splits |
| D22 | No repairs board in v1 | DECIDED | Repairs = Expenses with documents |
| D23 | Leases never end automatically | DECIDED | See ADR-0002 |
| D24 | Seeded, extendable expense categories | DECIDED | Mortgage = interest only |
| D25 | UI in React | DECIDED | Known library; avoid a second new technology alongside Rust |
| D26 | Optional notice period per lease | DECIDED | Reminder keyed to notice deadline when set |
| D27 | Vendors as their own records | DECIDED | Anyone paid; contact details, no bank details; optional on an Expense; unique names; hidden, not deleted, once used |
| D28 | Expenses are editable; deletes need a simple Yes / Cancel | DECIDED | Expense delete, and delete of an unused vendor; no typed phrase |
| D7 | No proration engine in v1 | DECIDED | Manual Adjustment covers it |
| D8 | Lease states Draft/Signed/Active/Ended | DECIDED | Signed = future-dated commitment; activation by date |
| D9 | Billing reads lease terms via query port | DECIDED | Replaces the event-synced RentTerms copy (v0.1) |
| D10 | Events synchronous, same transaction | DECIDED | No async dispatch or outbox |
| D11 | Random MK wrapped by password + recovery key | DECIDED | Password change = re-wrap only |
| D12 | Blobs addressed by HMAC, uploaded once | DECIDED | Snapshots carry DB + blob list only |
| D13 | No compression in backups | DECIDED | Input is already encrypted/compressed |
| D14 | Single currency per installation | DECIDED | Chosen at setup |

## 16. Parked / Future

- Additional SnapshotStore adapters (Dropbox, S3, NAS).
- Bank statement CSV import with payment matching and duplicate detection (v1 = manual entry).
- Proration engine; late fees.
- Repairs board / work orders (only if open repairs get lost in practice).
- Multi-computer sync.
- Predictive analytics (churn, maintenance forecasting) — only after real data exists.
- Multi-property tax lots / partnership splits — not needed for personal use.
- Multi-currency.

---
*Changelog:*
- *v0.5 (2026-12-18) — Vendors grilling: Vendor aggregate in Expenses (contact details,
  no bank details, unique names, hide instead of delete once used, Vendors page with
  yearly totals, documents linkable); Expense gains optional vendorId, is editable and
  deletable (D27, D28, INV-E2–E4). Expenses and vendors are built before the rest of
  Slice 1 (decisions.md, 2026-12-18).*
- *v0.4 (2026-12-06) — Core crate split: domain modules (shared, leasing, billing and
  later expenses, properties, documents) move to the `crates/rentbook-core` library
  crate; `/src-tauri` becomes the app crate (commands, crypto, backup adapters) that
  depends on it. Layering rules unchanged.*
- *v0.3 (2026-12-06) — Domain grilling: bank transfers only (no cash/checks); fixed
  monthly rent; balances per lease with payer note; manual payment entry; Guarantees as
  documents, claims recorded as payments; Write-off entry; late fees removed; Opening
  balance per lease; AnnualReport (cash basis, General section); deduction kinds with
  evidence only for damage/cleaning/other; one computer (C7) with foreign-newer warning;
  repairs board removed; Holdover (leases never auto-end); seeded expense categories,
  mortgage interest only; Tauri 2 + Rust core + React UI; yearly backups kept forever;
  optional notice period. GLOSSARY.md added at repo root.*
- *v0.2 (2026-12-06) — Lease states Signed + endReason/actualEnd; rent schedule and
  ChangeRent; deposit carry-over on renewal; payment credits and allocation rules;
  INV-L2 enforced by service in transaction (index is a backstop); Billing reads Leasing
  via query port; synchronous in-transaction events; Expenses split into own module;
  key-wrapping hierarchy + recovery key; plaintext authenticated backup header; HMAC
  blob addressing; blobs uploaded once; zstd removed; online backup API instead of
  VACUUM INTO; OAuth production-status requirement; auto-lock drops keys; single
  currency; slice criteria realigned (documents restore moved to Slice 3).*
- *v0.1 (2026-12-06) — initial draft.*
