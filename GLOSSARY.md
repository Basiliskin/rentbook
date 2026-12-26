# Rentbook

A private landlord's own record of their rental units, leases, rent owed and received, deposits, expenses and documents.

## Language

### Leases and rent

**Lease**:
The agreement under which one or more tenants rent a unit for a set term at a set monthly rent.
_Avoid_: Contract, tenancy, rental

**Holdover**:
A lease whose end date has passed while the tenant stays on and the landlord has neither renewed nor ended it. It keeps owing rent.
_Avoid_: Expired lease, month-to-month (unless agreed in writing)

**Cancelled Lease**:
A signed lease the tenant backed out of before it started; it never owed any rent.
_Avoid_: Voided lease, terminated (when it never started)

**Rent**:
The fixed monthly amount a lease owes; it changes only when the landlord records a new amount from a future month onward.
_Avoid_: Fee, charge (when meaning the agreed amount)

**Rent Period**:
One calendar month of a lease for which one rent charge is owed.
_Avoid_: Billing cycle, installment

### Money in

**Payment**:
A bank transfer received for a lease. It is money that has already arrived, never a promise to pay.
_Avoid_: Receipt, deposit (when meaning a payment), transaction

**Payer**:
Free-text note on a payment saying who sent the money, which may be a tenant or someone else (e.g. a parent).
_Avoid_: Tenant (when meaning whoever paid)

**Outstanding**:
What a lease still owes, tracked per lease as a whole, never split per tenant. Each Charge also has its own outstanding amount: the Charge minus the Allocations made to it.
_Avoid_: Tenant balance, debt

**Charge**:
A ledger entry that adds to what a lease owes and can be paid off: a rent charge, a positive adjustment, or a positive opening balance.
_Avoid_: Bill, invoice, debit

**Credit-side entry**:
A ledger entry whose money can pay off Charges: a payment, a write-off, a deposit transfer, a negative adjustment, or a negative opening balance.
_Avoid_: Credit note, refund

**Allocation**:
A record that part of one credit-side entry paid part of one Charge. Payments pay the oldest open Charge first, by rent period and then by entry order.
_Avoid_: Application, matching, settlement

**Release**:
A record that cancels all or part of an earlier Allocation, so its money is free again. Allocations are never edited or deleted.
_Avoid_: Unallocation, undo

**Credit**:
Money from credit-side entries that has not yet been allocated to any Charge.
_Avoid_: Overpayment (as the record name), prepayment, balance (when meaning credit)

### Deposits

**Deposit**:
Money a tenant transferred to the landlord as security, held for them and owed back at the end of the lease minus deductions. It is never income.
_Avoid_: Security, guarantee (when meaning money held)

**Agreed deposit**:
The deposit amount written in the lease. Holds can never add up to more than it.
_Avoid_: Required deposit, deposit due

**Hold**:
A record that deposit money for a lease arrived, in full or in part, on the date it was received. It can be recorded once a lease is past Draft.
_Avoid_: Deposit payment, deposit received (as the record name)

**Hold reversal**:
The undo of a Hold recorded by mistake. The Hold stays listed; a Hold is reversed only once, and a reversal is never reversed. A Hold whose money was already kept or refunded cannot be reversed until that Deduction or Refund is undone.
_Avoid_: Delete deposit, refund (a refund gives money back; a reversal corrects a mistake)

**Held (deposit)**:
The deposit money held for a lease now: its Holds minus its Deductions and Refunds, leaving out every record that was undone. It is never below zero. It is unrelated to a Held lease, which is a lease not billed until its tracking start is set.
_Avoid_: Deposit balance, Held (without saying deposit)

**Still to come**:
The part of the Agreed deposit never received: Agreed deposit minus the Holds not reversed. Money kept or refunded was received, so it is not still to come.
_Avoid_: Deposit owed, deposit outstanding

**Refund**:
A record that held deposit money was paid back to the tenant, in full or in part, on the date it was paid. It can never be more than what is Held.
_Avoid_: Deposit return, payout, reversal (which corrects a mistake)

**Deduction reversal, Refund reversal**:
The undo of a Deduction or a Refund recorded by mistake; its money counts as Held again. The original stays listed; each is undone only once, and a reversal is never undone. The button word is Undo.
_Avoid_: Delete deduction, cancel refund

**Guarantee**:
A bank guarantee or promissory note a tenant gives as security instead of money. It has an amount and an expiry date, and is not money held.
_Avoid_: Deposit (when meaning a guarantee), collateral

### Places

**Property**:
An address the landlord owns, containing one or more units.
_Avoid_: Building, asset

**Unit**:
A space within a property that is rented out under its own lease, such as an apartment or a single room.
_Avoid_: Apartment (as the general term), flat, room (as the general term)

### Closing out debt

**Write-off**:
A debt on an ended lease that the landlord has decided never to collect, recorded as a loss with a reason.
_Avoid_: Correction, adjustment, bad debt (as a record name)

**Deposit Transfer**:
Deposit money moved onto a lease's unpaid Charges, oldest first. It is created only by a Deduction for unpaid rent, and like a write-off it can never be more than the lease still owes.
_Avoid_: Deposit payment, deposit refund

**Adjustment**:
A correction of a mistake in what a lease owes or paid. It has a date and a note saying why, and makes the tenant owe more or owe less.
_Avoid_: Write-off (when meaning a correction), late fee

**Reversal**:
A ledger entry, dated the day it is made, that cancels one Payment, rent charge or Adjustment recorded by mistake. The original line stays listed; an entry is reversed only once, and a Reversal is never reversed. The button word is Undo. It is not a Hold reversal, which undoes a deposit Hold, nor a Release, which only frees money already allocated.
_Avoid_: Delete payment, void, refund

**Guarantee Claim**:
Cashing a guarantee to cover what a lease owes; the money received counts as a payment and the guarantee cannot be claimed again.
_Avoid_: Deposit deduction (when meaning a guarantee)

**Opening Balance**:
What a lease already owed, or had in credit, on the day the landlord started tracking it in Rentbook. It stands in for all earlier history.
_Avoid_: Carried balance, starting debt, migration balance

**Deduction**:
Part of a deposit the landlord keeps after move-out, on the date the landlord enters. One for unpaid rent also makes a Deposit Transfer in the lease's ledger; one for damage, cleaning or another reason must have Evidence and never touches the ledger.
_Avoid_: Penalty, charge (when meaning a deduction)

**Evidence**:
A stored Document that proves a Deduction for damage, cleaning or another reason. It is not a link, so unlinking a Document never removes it. The last Evidence of a Deduction cannot be deleted until that Deduction is undone. On the Documents page and in its preview, every Document that is Evidence shows an Evidence mark, beside its links if it has any, until each Deduction it proves is undone.
_Avoid_: Proof, attachment, receipt (when meaning evidence)

### Reporting

**Arrears**:
The view, as of today, of every lease with a Charge still outstanding after its due date, listing each such Charge with its Aging days. Credit is shown beside it, never subtracted. It is worked out when asked for, never stored.
_Avoid_: Debtors list, overdue balance

**Aging days**:
How many days have passed since an overdue Charge's due date: the due day of the month of the Charge's rent period. A Charge is not overdue on its due date itself.
_Avoid_: Days late (when counted from the posting date), age

**Annual Report**:
One calendar year's money for one property: rent and other income actually received, expenses paid, and debts written off, counted by the date the money moved. Deposits held are not income.
_Avoid_: Tax report, P&L, statement

**General Expense**:
A cost of running the rentals that belongs to no single property, such as the accountant's fee.
_Avoid_: Overhead, shared expense

**Expense**:
Money the landlord paid to own or run the rentals, including repairs and mortgage interest (never loan principal).
_Avoid_: Cost, bill, work order

**Expense category**:
A named class of Expense, such as Repair or Insurance. The nine built-in ones are seeded with every vault and keep a fixed key when renamed; the landlord's own can be added later in Settings.
_Avoid_: Type, tag, expense kind

**Vendor**:
Anyone the landlord pays to own or run the rentals: a tradesperson, a company, the bank, the city, the accountant. An Expense may name one.
_Avoid_: Supplier, contractor, payee (as the general term)

**Hidden vendor**:
A vendor no longer offered when recording an Expense. Its page, documents and totals stay; it can be unhidden. A vendor that any Expense names is hidden, never deleted.
_Avoid_: Archived, deleted, inactive vendor

**Notice Deadline**:
The last day, set by a lease's notice period, on which landlord or tenant can say they will not renew.
_Avoid_: Expiry, end date (when meaning the notice deadline)

**Ending soon**:
An Active lease, holdover included, with no Signed renewal, from 14 days before its Notice Deadline, or from 60 days before term end when it has no notice period. Display only: it never ends a lease. The Leases list marks a holdover Ending soon; Overview lists a holdover only as Holdover, never twice.
_Avoid_: Expired lease, expiring (in UI text)

**Suggested term end**:
The end date offered for a new lease of 6 months, 1 year or 2 years: the day before the same date that many months after the start. A day the target month lacks first rolls to the 1st of the next month, so 31 Aug + 6 months gives 28 Feb. It is only a default; saved leases keep their dates.
_Avoid_: Calculated end, automatic end

**Term remaining**:
Where today sits in a lease's term, counted in calendar months: "starts <day>", "N months left", "ends this month", or "term over" for a holdover. Shown for Draft, Signed and Active leases, never for Ended or Cancelled ones. Display only: it never ends a lease.
_Avoid_: Time left, expires in, countdown

### Documents

**Document**:
One stored file, such as a scan, photo or PDF, kept once no matter how many records it is linked to; the exact same file is never two documents. Deleting a document removes it from every record.
_Avoid_: Attachment, upload, file (as the record name)

**Link**:
A connection between a document and one property, unit, lease or tenant. A document can have many links; removing a link never deletes the document.
_Avoid_: Attachment, tag, assignment

**Unlinked document**:
A document that has no links and is not Evidence for a Deduction, unless that Deduction was undone, waiting to be linked to a record.
_Avoid_: Orphan, loose file

**Left-out document**:
A document that an export file does not hold because its stored file was missing or damaged when the export ran. The export still finishes, and names every left-out document.
_Avoid_: Skipped file, failed document, lost document

### Security and storage

**Master key**:
The random key, made once at setup and never changed, that every other key is derived from and that all stored data is ultimately encrypted under.
_Avoid_: Database password, encryption password

**Key-encryption key**:
A key used only to lock the master key: one comes from the user's password, the other is the recovery key.
_Avoid_: KEK (in user-facing text), password hash

**Recovery key**:
A second random key, shown to the user once as 24 words, that unlocks the data if the password is forgotten.
_Avoid_: Seed phrase, mnemonic, backup code

**Wrap / re-wrap**:
To store the master key encrypted under a key-encryption key; a password change re-wraps the master key and re-encrypts nothing else.
_Avoid_: Re-encrypt (when only the master key is re-locked)

**Keyfile**:
The small file beside the database that holds the master key wrapped twice (once under the password, once under the recovery key) plus the salt and settings needed to rebuild the password key; it holds no plaintext secret.
_Avoid_: Key store, wallet, password file

**Vault (Locked / Unlocked)**:
The encrypted database, its keyfile and the encrypted document files in one profile folder. It exists once setup is confirmed; it is Unlocked while the master key is in memory and the database is open, and Locked otherwise.
_Avoid_: Account, login, session

**Export file**:
One encrypted file holding a copy of the vault's records and documents, except any left-out documents, as they were when it was made. It opens with the password the vault had at that moment or with the 24 recovery words, and later changes to the vault, including a new password, do not affect it.
_Avoid_: Backup (as the name of the file), snapshot, archive

**Import**:
Bringing the records and documents in an export file into an Empty profile, opened with the password or recovery words that fit the file. It ends with a Locked vault, and never merges into or replaces a vault that already exists; that is a Restore.
_Avoid_: Restore (for the first-run action), sync, upload

**Restore**:
Replacing the Unlocked vault in use with the contents of an export file, opened with the password or recovery words typed for that file. The replaced vault becomes the Safety copy, and the restored vault is Locked until unlocked with the file's secret. A restore that fails leaves the vault in use open and unchanged.
_Avoid_: Import (for replacing a vault), rollback, sync

**Safety copy**:
The one whole vault a Restore replaced, kept in a folder beside the profile folder until it is deleted or replaced by the next restore. It still opens with its own password or recovery words.
_Avoid_: Backup, snapshot, previous version

**Profile state (Empty / Set up)**:
What the profile folder says the app should offer at launch: Empty (no keyfile and no database, so Setup) or Set up (a keyfile exists, so Unlock). A database with no keyfile is neither; it is a leftover from an interrupted setup or import and is reported as an error.
_Avoid_: First run, installed, initialized

**Recovered vault**:
A vault opened with the 24 recovery words by someone who forgot the password. It can only be given a new password, locked, or auto-locked; the app cannot read the database through it until the new password is set. A vault opened with the password can never become one.
_Avoid_: Password reset, reset mode

**Lock / inactivity timeout**:
Locking closes the database and wipes the master key from memory, leaving the vault Locked until the password or recovery words are entered again. The vault locks itself once the inactivity timeout (15 minutes by default) has passed with no recorded activity.
_Avoid_: Log out, sign out, sleep

**Settings**:
The page for the vault's own choices: changing the password (which re-wraps the master key and leaves the records and recovery words as they are) and, from horizon 32, the Expense categories.
_Avoid_: Preferences, options, account
