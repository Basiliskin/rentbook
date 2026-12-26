export const SUPPORTED_CURRENCIES = ["ILS", "USD", "EUR"] as const;
export type Currency = (typeof SUPPORTED_CURRENCIES)[number];

export type SessionStatus =
  | "needsSetup"
  | "pendingSetup"
  | "locked"
  | "recovered"
  | "unlocked";

export const ERROR_KINDS = [
  "WrongPassword",
  "WrongRecoveryKey",
  "WrongWordCount",
  "UnknownRecoveryWord",
  "BadRecoveryChecksum",
  "EmptyPassword",
  "AlreadySetUp",
  "NotSetUp",
  "NotConfirmed",
  "LeftoverDatabase",
  "MissingDatabase",
  "DamagedVault",
  "SchemaTooNew",
  "Storage",
  "Locked",
  "WrongState",
  "InvalidCurrency",
  "Internal",
  "Domain",
  "DuplicateUnitLabel",
  "Validation",
  "LeaseOverlap",
  "UnknownUnit",
  "UnknownTenant",
  "InvalidDueDay",
  "InvalidTerm",
  "InvalidTransition",
  "InvalidBeds",
  "InvalidBaths",
  "InvalidArea",
  "NoTenants",
  "InvalidEmail",
  "MissingStreet",
  "MissingCity",
  "InvalidCountry",
  "ActualEndBeforeTermStart",
  "RetroactiveRentChange",
  "RentChangeNotAfterLatest",
  "RentCurrencyMismatch",
  "RenewalOnDifferentUnit",
  "RenewalAlreadyPending",
  "RenewalStartsInPast",
  "TrackingStartBeforeTermStart",
  "TrackingStartInFuture",
  "TrackingStartAlreadySet",
  "LeaseNeedsTrackingStart",
  "PaymentBeforeTrackingStart",
  "NonPositivePayment",
  "LeaseNotBilledYet",
  "LeaseNotEnded",
  "MissingWriteOffReason",
  "WriteOffExceedsOwed",
  "NoOpenCharge",
  "DocumentTooLarge",
  "DocumentNotViewable",
  "DocumentFileMissing",
  "UnknownLinkedEntity",
  "DocumentNotFound",
  "DocumentAlreadyStored",
] as const;
export type ErrorKind = (typeof ERROR_KINDS)[number];

// existingDocumentId is present only on DocumentAlreadyStored.
export interface CommandError {
  kind: ErrorKind;
  message: string;
  existingDocumentId?: number;
}

type NoArgs = Record<never, never>;

export interface Opened {
  activationWarning: string | null;
}

export interface UnitSpecs {
  beds: number | null;
  baths: number | null;
  areaSqm: number | null;
  notes: string | null;
}

export interface UnitDto {
  id: number;
  label: string;
  specs: UnitSpecs;
}

export interface AddressInput {
  street: string;
  houseNumber: string | null;
  city: string;
  postalCode: string | null;
  country: string;
}

export interface AddressDto extends AddressInput {
  needsReview: boolean;
  preservedLines: string[];
}

export interface PropertyDto {
  id: number;
  address: AddressDto;
  units: UnitDto[];
}

export interface TenantDto {
  id: number;
  displayName: string;
  phone: string | null;
  email: string | null;
  notes: string | null;
}

export type TenantFields = {
  displayName: string;
  phone: string | null;
  email: string | null;
  notes: string | null;
};

export type LeaseDisplayStatus = "Draft" | "Signed" | "Active" | "Ended" | "Cancelled";

// Amounts are integer minor units in `currency`; dates are ISO `YYYY-MM-DD`.
export interface LeaseRowDto {
  id: number;
  unitId: number;
  tenantIds: number[];
  start: string;
  end: string;
  currentRent: number;
  currency: string;
  dueDay: number;
  deposit: number;
  displayStatus: LeaseDisplayStatus;
  isHoldover: boolean;
  renewalStart: string | null;
  renewalEnd: string | null;
  hasPendingRenewal: boolean;
  needsTrackingStart: boolean;
  noticeDays: number | null;
  noticeDeadline: string | null;
  endingSoon: boolean;
  termRemaining: TermRemaining | null;
}

// Where today sits in the lease term; null for Ended and Cancelled leases.
export type TermRemaining =
  | { kind: "startsOn"; start: string }
  | { kind: "monthsLeft"; months: number }
  | { kind: "endsThisMonth" }
  | { kind: "termOver" };

// The new lease form's defaults for a start, as of the session's today; dates are ISO `YYYY-MM-DD`.
export interface DraftTermSuggestionDto {
  endSixMonths: string;
  endOneYear: string;
  endTwoYears: string;
  dueDayDefault: number;
  startedAlready: boolean;
  startsToday: boolean;
  trackingStartDefault: string | null;
}

// Display only: building the summary never changes a lease.
export type AttentionItemDto =
  | { kind: "addressNeedsReview"; propertyId: number; addressLabel: string; tenantNames: string[] }
  | {
      kind: "holdover" | "draftToSign";
      leaseId: number;
      addressLabel: string;
      unitLabel: string;
      tenantNames: string[];
    }
  | {
      kind: "endingSoon";
      leaseId: number;
      addressLabel: string;
      unitLabel: string;
      tenantNames: string[];
      daysLeft: number;
      noticeDeadline?: string;
      daysToNoticeDeadline?: number;
    };

export interface PostRentResultDto {
  posted: number;
}

// Computed by the core: the charges a payment settles, oldest first, and what is left as credit.
// Amounts are integer minor units in the installation currency; period is `YYYY-MM`, null for
// an opening balance.
export interface PaymentAllocationDto {
  chargeId: number;
  period: string | null;
  amount: number;
}

export interface PaymentSplitDto {
  allocations: PaymentAllocationDto[];
  credit: number;
}

export type LedgerEntryKind =
  | "OpeningBalance"
  | "RentCharge"
  | "Payment"
  | "Adjustment"
  | "Reversal"
  | "WriteOff"
  | "DepositTransfer";

// amount and runningBalance are signed minor units: positive is owed, negative is credit.
// entryId is null only for a pending opening balance; note is set only for an Adjustment.
export interface LedgerLineDto {
  entryId: number | null;
  kind: LedgerEntryKind;
  date: string;
  period: string | null;
  amount: number;
  payer: string | null;
  pending: boolean;
  reversed: boolean;
  canUndo: boolean;
  note: string | null;
  runningBalance: number;
}

export interface LedgerViewDto {
  lines: LedgerLineDto[];
  closingBalance: number;
}

export type DepositEntryKind =
  | "Hold"
  | "HoldReversal"
  | "Deduction"
  | "DeductionReversal"
  | "Refund"
  | "RefundReversal";

export type DeductionKind = "UnpaidRent" | "Damage" | "Cleaning" | "Other";

// A Document that proves a Deduction, under its current stored name.
export interface DepositEvidenceDto {
  id: number;
  name: string;
}

// A Hold, Deduction or Refund has an amount and may be reversed; a reversal has no amount and
// names the entry it reverses. date is the ISO date received, deducted, paid back or undone. Only
// a Deduction has a deductionKind and evidence. canUndo is decided in Rust.
export interface DepositEntryDto {
  id: number;
  kind: DepositEntryKind;
  deductionKind: DeductionKind | null;
  amount: number | null;
  date: string;
  note: string | null;
  evidence: DepositEvidenceDto[];
  reversed: boolean;
  canUndo: boolean;
  reverses: number | null;
}

// Minor units in `currency`, all computed in Rust. canSettle says whether the lease allows a
// Deduction or Refund today, whatever is held.
export interface DepositViewDto {
  currency: string;
  agreed: number;
  held: number;
  stillToCome: number;
  canSettle: boolean;
  entries: DepositEntryDto[];
}

// outstanding and credit are signed minor units in `currency`; agingDays counts days past due.
// chargeId is null, and pending true, for an opening balance not yet entered in the ledger.
export interface OverdueChargeDto {
  chargeId: number | null;
  pending: boolean;
  period: string;
  outstanding: number;
  agingDays: number;
}

export interface ArrearsRowDto {
  leaseId: number;
  overdue: OverdueChargeDto[];
}

export interface InCreditRowDto {
  leaseId: number;
  credit: number;
}

export interface ArrearsViewDto {
  currency: string;
  arrears: ArrearsRowDto[];
  inCredit: InCreditRowDto[];
}

export type DocumentEntityKind = "property" | "unit" | "lease" | "tenant" | "expense" | "vendor";

// addedAt is YYYY-MM-DD; viewableMime is null when the app cannot show the file.
// label names the record on its own: a unit or lease starts with its property's address.
export interface DocumentLinkDto {
  kind: DocumentEntityKind;
  id: number;
  label: string;
}

// fileType comes from the kind sniffed when the file was attached, not from its name.
export type DocumentFileType = "image" | "pdf" | "other";

export interface DocumentDto {
  id: number;
  originalName: string;
  size: number;
  addedAt: string;
  viewableMime: string | null;
  fileType: DocumentFileType;
  links: DocumentLinkDto[];
  note: string | null;
}

// records come in display order: each property (depth 0), its units (1), each unit's leases (2),
// then tenants, expenses newest paid first, and vendors (all 0). A record's count is how many
// documents choosing it lists, ignoring the search. parentLabel names a unit's property, a lease's
// unit and an expense's property ("General" for none); it is null on properties, tenants and
// vendors. hidden is true only on a hidden vendor.
export interface RecordRowDto {
  kind: DocumentEntityKind;
  id: number;
  label: string;
  depth: number;
  count: number;
  parentLabel: string | null;
  hidden: boolean;
}

// Counts of each type ignore the search and every filter.
export interface TypeCountsDto {
  image: number;
  pdf: number;
  other: number;
}

// evidenceIds names the listed documents that are evidence for a deduction not undone. Such a
// document is never listed or counted as unlinked, even with no links.
export interface BrowseDocumentsDto {
  documents: DocumentDto[];
  evidenceIds: number[];
  records: RecordRowDto[];
  unlinkedCount: number;
  totalCount: number;
  typeCounts: TypeCountsDto;
}

export type LinkedState = "all" | "linked" | "unlinked";

// Records of one kind widen the list, different kinds narrow it; no file type lists every type.
// Unlinked together with a record is refused as Validation.
export interface BrowseFilter {
  search: string | null;
  linkedState: LinkedState;
  records: { kind: DocumentEntityKind; id: number }[];
  fileTypes: DocumentFileType[];
}

// link: true puts every document on the record, false takes them off it.
export interface LinkChangeInput {
  kind: DocumentEntityKind;
  entityId: number;
  link: boolean;
}

export type AttachOutcome = "saved" | "linked" | "alreadyOnRecord";

// originalName is the stored document's name, not necessarily the uploaded file's.
export interface AttachedDocumentDto {
  documentId: number;
  originalName: string;
  outcome: AttachOutcome;
}

// attach_document takes the file bytes as the raw request body and these as headers;
// fileName is percent-encoded and byteLength must equal the body length.
// entityKind and entityId are omitted together to save the file as an Unlinked document.
export interface AttachDocumentHeaders {
  entityKind?: DocumentEntityKind;
  entityId?: string;
  fileName: string;
  mime: string;
  byteLength: string;
}

// A left-out document's stored file was missing or damaged, so the export does not hold it.
// addedAt is YYYY-MM-DD.
export interface LeftOutDocumentDto {
  id: number;
  originalName: string;
  addedAt: string;
}

// cancelled: the landlord closed the save window without choosing a place.
export type ExportVaultDto =
  | { kind: "cancelled" }
  | { kind: "exported"; leftOut: LeftOutDocumentDto[] };

// monthlyRent is integer minor units in `currency`.
export interface OverviewSummaryDto {
  monthlyRent: number;
  currency: string;
  occupiedUnits: number;
  totalUnits: number;
  propertyCount: number;
  tenantCount: number;
  attention: AttentionItemDto[];
}

export interface LeaseTerms {
  unitId: number;
  tenantIds: number[];
  start: string;
  end: string;
  rent: number;
  dueDay: number;
  deposit: number;
  noticeDays?: number;
}

// For a lease already running when entered: the day billing starts and the balance carried in,
// in signed minor units (positive owed, negative credit).
export interface DraftLeaseTerms extends LeaseTerms {
  trackingStart?: string;
  openingBalance?: number;
}

// builtIn marks the nine seeded categories; inUse is true while any Expense names the
// category. Rust decides both.
export interface ExpenseCategoryRowDto {
  id: number;
  name: string;
  builtIn: boolean;
  inUse: boolean;
}

// The labels are null for a General Expense, and unitLabel also for a whole-property one.
// The vendor fields are all null when the Expense names no Vendor.
export interface ExpenseRowDto {
  id: number;
  categoryId: number;
  // The category's stored name.
  category: string;
  propertyId: number | null;
  unitId: number | null;
  propertyLabel: string | null;
  unitLabel: string | null;
  amountMinor: number;
  paidOn: string;
  note: string | null;
  vendorId: number | null;
  vendorName: string | null;
  vendorHidden: boolean | null;
}

// years always holds today's year; expenses are newest paid first and totalMinor sums them.
export interface ExpensesYearDto {
  year: number;
  years: number[];
  expenses: ExpenseRowDto[];
  totalMinor: number;
  currency: Currency;
}

// Without a property it is a General Expense; a unit needs its property.
export interface ExpenseInput {
  categoryId: number;
  propertyId: number | null;
  unitId: number | null;
  amountMinor: number;
  paidOn: string;
  note: string | null;
  // Absent or null: the Expense names no Vendor.
  vendorId?: number | null;
}

// Every field of these DTOs, so contract.test.ts can compare them with the Rust structs.
export const EXPENSE_CATEGORY_ROW_FIELDS = {
  id: true,
  name: true,
  builtIn: true,
  inUse: true,
} satisfies Record<keyof ExpenseCategoryRowDto, true>;
export const EXPENSE_ROW_FIELDS = {
  id: true,
  categoryId: true,
  category: true,
  propertyId: true,
  unitId: true,
  propertyLabel: true,
  unitLabel: true,
  amountMinor: true,
  paidOn: true,
  note: true,
  vendorId: true,
  vendorName: true,
  vendorHidden: true,
} satisfies Record<keyof ExpenseRowDto, true>;
export const EXPENSE_INPUT_FIELDS = {
  categoryId: true,
  propertyId: true,
  unitId: true,
  amountMinor: true,
  paidOn: true,
  note: true,
  vendorId: true,
} satisfies Record<keyof ExpenseInput, true>;
export const DEPOSIT_VIEW_FIELDS = {
  currency: true,
  agreed: true,
  held: true,
  stillToCome: true,
  canSettle: true,
  entries: true,
} satisfies Record<keyof DepositViewDto, true>;
export const DEPOSIT_ENTRY_FIELDS = {
  id: true,
  kind: true,
  deductionKind: true,
  amount: true,
  date: true,
  note: true,
  evidence: true,
  reversed: true,
  canUndo: true,
  reverses: true,
} satisfies Record<keyof DepositEntryDto, true>;
export const DEPOSIT_EVIDENCE_FIELDS = {
  id: true,
  name: true,
} satisfies Record<keyof DepositEvidenceDto, true>;

// deletable is false while an Expense names the Vendor (INV-E3); then it can only be hidden.
export interface VendorRowDto {
  id: number;
  name: string;
  phone: string | null;
  email: string | null;
  address: string | null;
  businessNumber: string | null;
  note: string | null;
  hidden: boolean;
  deletable: boolean;
}

// The Expense form's vendor list, sorted by name: visible Vendors plus the hidden one the Expense
// already names (INV-E4).
export interface VendorChoiceDto {
  id: number;
  name: string;
  hidden: boolean;
}

export interface VendorInput {
  name: string;
  phone: string | null;
  email: string | null;
  address: string | null;
  businessNumber: string | null;
  note: string | null;
}

// One Vendor's Expenses for a year, shaped like ExpensesYearDto.
export type VendorExpensesDto = ExpensesYearDto;

// Argument keys are camelCase: Tauri 2 renames snake_case Rust parameters by default.
export interface Commands {
  session_state: { args: NoArgs; result: SessionStatus };
  begin_setup: { args: { currency: Currency; password: string }; result: string[] };
  confirm_setup: { args: { typedWords: string }; result: Opened };
  unlock_with_password: { args: { password: string }; result: Opened };
  recover_with_words: { args: { words: string }; result: void };
  set_new_password: { args: { newPassword: string }; result: Opened };
  // The open vault stays open; the recovery words and the records are untouched.
  change_password: { args: { currentPassword: string; newPassword: string }; result: void };
  lock: { args: NoArgs; result: void };
  record_activity: { args: NoArgs; result: void };
  list_properties: { args: NoArgs; result: PropertyDto[] };
  add_property: { args: { address: AddressInput }; result: number };
  edit_property: { args: { propertyId: number; address: AddressInput }; result: void };
  add_unit: { args: { propertyId: number; label: string; specs: UnitSpecs }; result: number };
  edit_unit: { args: { unitId: number; label: string; specs: UnitSpecs }; result: void };
  list_tenants: { args: NoArgs; result: TenantDto[] };
  add_tenant: { args: TenantFields; result: number };
  edit_tenant: { args: { tenantId: number } & TenantFields; result: void };
  list_leases: { args: NoArgs; result: LeaseRowDto[] };
  draft_lease: { args: { terms: DraftLeaseTerms }; result: number };
  draft_renewal: { args: { priorLeaseId: number; terms: LeaseTerms }; result: number };
  sign_lease: { args: { leaseId: number }; result: void };
  cancel_lease: { args: { leaseId: number }; result: void };
  discard_lease: { args: { leaseId: number }; result: void };
  end_lease: { args: { leaseId: number; actualEnd: string }; result: void };
  change_rent: {
    args: { leaseId: number; effectiveFrom: string; amountMinor: number };
    result: void;
  };
  set_notice_period: { args: { leaseId: number; noticeDays: number | null }; result: void };
  suggest_draft_term: { args: { start: string }; result: DraftTermSuggestionDto };
  get_overview_summary: { args: NoArgs; result: OverviewSummaryDto };
  post_due_rent: { args: NoArgs; result: PostRentResultDto };
  set_tracking_start: {
    args: { leaseId: number; trackingStart: string; openingBalance: number | null };
    result: void;
  };
  preview_payment: {
    args: { leaseId: number; amount: number; date: string };
    result: PaymentSplitDto;
  };
  record_payment: {
    args: { leaseId: number; amount: number; date: string; paidBy: string | null };
    result: PaymentSplitDto;
  };
  get_lease_ledger: {
    args: { leaseId: number };
    result: LedgerViewDto;
  };
  add_lease_adjustment: {
    args: { leaseId: number; owesMore: boolean; amount: number; date: string; note: string };
    result: void;
  };
  reverse_ledger_entry: { args: { leaseId: number; entryId: number }; result: void };
  get_arrears: { args: NoArgs; result: ArrearsViewDto };
  // amount is signed minor units in the installation currency.
  write_off_lease_debt: {
    args: { leaseId: number; amount: number; reason: string };
    result: void;
  };
  get_lease_deposit: { args: { leaseId: number }; result: DepositViewDto };
  // amount is minor units in the installation currency; receivedOn is required (YYYY-MM-DD).
  record_deposit_hold: {
    args: { leaseId: number; amount: number; receivedOn: string };
    result: DepositViewDto;
  };
  reverse_deposit_hold: {
    args: { leaseId: number; entryId: number };
    result: DepositViewDto;
  };
  // deductedOn and paidOn are required (YYYY-MM-DD). documentIds are the evidence: at least one,
  // except for UnpaidRent, which takes none.
  record_deposit_deduction: {
    args: {
      leaseId: number;
      kind: DeductionKind;
      amount: number;
      deductedOn: string;
      note: string | null;
      documentIds: number[];
    };
    result: DepositViewDto;
  };
  record_deposit_refund: {
    args: { leaseId: number; amount: number; paidOn: string; note: string | null };
    result: DepositViewDto;
  };
  reverse_deposit_settlement: {
    args: { leaseId: number; entryId: number };
    result: DepositViewDto;
  };
  attach_document: { args: NoArgs; result: AttachedDocumentDto };
  list_documents: {
    args: { kind: DocumentEntityKind; entityId: number };
    result: DocumentDto[];
  };
  browse_documents: { args: { filter: BrowseFilter }; result: BrowseDocumentsDto };
  view_document: { args: { documentId: number }; result: ArrayBuffer };
  link_document: {
    args: { documentId: number; kind: DocumentEntityKind; entityId: number };
    result: DocumentDto;
  };
  // All or nothing: on any refusal no document changes.
  bulk_link_documents: {
    args: { documentIds: number[]; changes: LinkChangeInput[] };
    result: void;
  };
  unlink_document: {
    args: { documentId: number; kind: DocumentEntityKind; entityId: number };
    result: DocumentDto;
  };
  rename_document: { args: { id: number; name: string }; result: DocumentDto };
  // A blank or null note clears it.
  set_document_note: { args: { id: number; note: string | null }; result: DocumentDto };
  delete_document: { args: { documentId: number }; result: void };
  // All or nothing: one unknown id deletes no document.
  delete_documents: { args: { documentIds: number[] }; result: void };
  // Without a year, today's year.
  list_expenses: { args: { year: number | null }; result: ExpensesYearDto };
  // The built-in ones first, in their seeded order, then the landlord's own.
  list_expense_categories: { args: NoArgs; result: ExpenseCategoryRowDto[] };
  // The name is trimmed; another category's name in any case is refused.
  add_expense_category: { args: { name: string }; result: number };
  // A built-in category keeps its seed key; every Expense in it shows the new name.
  rename_expense_category: { args: { categoryId: number; name: string }; result: void };
  // Refused for a built-in category and for one any Expense names (INV-E5).
  delete_expense_category: { args: { categoryId: number }; result: void };
  record_expense: { args: { details: ExpenseInput }; result: number };
  edit_expense: { args: { expenseId: number; details: ExpenseInput }; result: void };
  // Its documents stay, unlinked from it.
  delete_expense: { args: { expenseId: number }; result: void };
  list_vendors: { args: { showHidden: boolean }; result: VendorRowDto[] };
  vendor_choices: { args: { expenseId: number | null }; result: VendorChoiceDto[] };
  vendor_expenses: { args: { vendorId: number; year: number | null }; result: VendorExpensesDto };
  add_vendor: { args: { details: VendorInput }; result: number };
  edit_vendor: { args: { vendorId: number; details: VendorInput }; result: void };
  set_vendor_hidden: { args: { vendorId: number; hidden: boolean }; result: void };
  delete_vendor: { args: { vendorId: number }; result: void };
  export_vault: { args: NoArgs; result: ExportVaultDto };
  // The chosen file's name, or null if the landlord cancelled, which keeps an earlier choice.
  choose_import_file: { args: NoArgs; result: string | null };
  // Both import the chosen file. It stays chosen after a failure, so the secret can be retyped.
  import_vault_with_password: { args: { password: string }; result: void };
  import_vault_with_words: { args: { words: string }; result: void };
  // Both replace the open vault with the chosen file; the vault is then locked. A failure keeps
  // the vault open and the file chosen.
  restore_vault_with_password: { args: { password: string }; result: void };
  restore_vault_with_words: { args: { words: string }; result: void };
  has_safety_copy: { args: NoArgs; result: boolean };
  // Both open the safety copy with its own secret and put it in use; the vault is then locked.
  go_back_with_password: { args: { password: string }; result: void };
  go_back_with_words: { args: { words: string }; result: void };
  delete_safety_copy: { args: NoArgs; result: void };
}

export type CommandName = keyof Commands;
export type CommandArgs<C extends CommandName> = Commands[C]["args"];
export type CommandResult<C extends CommandName> = Commands[C]["result"];

export const COMMAND_ARG_KEYS: {
  [C in CommandName]: readonly (keyof CommandArgs<C>)[];
} = {
  session_state: [],
  begin_setup: ["currency", "password"],
  confirm_setup: ["typedWords"],
  unlock_with_password: ["password"],
  recover_with_words: ["words"],
  set_new_password: ["newPassword"],
  change_password: ["currentPassword", "newPassword"],
  lock: [],
  record_activity: [],
  list_properties: [],
  add_property: ["address"],
  edit_property: ["propertyId", "address"],
  add_unit: ["propertyId", "label", "specs"],
  edit_unit: ["unitId", "label", "specs"],
  list_tenants: [],
  add_tenant: ["displayName", "phone", "email", "notes"],
  edit_tenant: ["tenantId", "displayName", "phone", "email", "notes"],
  list_leases: [],
  draft_lease: ["terms"],
  draft_renewal: ["priorLeaseId", "terms"],
  sign_lease: ["leaseId"],
  cancel_lease: ["leaseId"],
  discard_lease: ["leaseId"],
  end_lease: ["leaseId", "actualEnd"],
  change_rent: ["leaseId", "effectiveFrom", "amountMinor"],
  set_notice_period: ["leaseId", "noticeDays"],
  suggest_draft_term: ["start"],
  get_overview_summary: [],
  post_due_rent: [],
  set_tracking_start: ["leaseId", "trackingStart", "openingBalance"],
  preview_payment: ["leaseId", "amount", "date"],
  record_payment: ["leaseId", "amount", "date", "paidBy"],
  get_lease_ledger: ["leaseId"],
  add_lease_adjustment: ["leaseId", "owesMore", "amount", "date", "note"],
  reverse_ledger_entry: ["leaseId", "entryId"],
  get_arrears: [],
  write_off_lease_debt: ["leaseId", "amount", "reason"],
  get_lease_deposit: ["leaseId"],
  record_deposit_hold: ["leaseId", "amount", "receivedOn"],
  reverse_deposit_hold: ["leaseId", "entryId"],
  record_deposit_deduction: ["leaseId", "kind", "amount", "deductedOn", "note", "documentIds"],
  record_deposit_refund: ["leaseId", "amount", "paidOn", "note"],
  reverse_deposit_settlement: ["leaseId", "entryId"],
  attach_document: [],
  list_documents: ["kind", "entityId"],
  browse_documents: ["filter"],
  view_document: ["documentId"],
  link_document: ["documentId", "kind", "entityId"],
  bulk_link_documents: ["documentIds", "changes"],
  unlink_document: ["documentId", "kind", "entityId"],
  rename_document: ["id", "name"],
  set_document_note: ["id", "note"],
  delete_document: ["documentId"],
  delete_documents: ["documentIds"],
  list_expenses: ["year"],
  list_expense_categories: [],
  add_expense_category: ["name"],
  rename_expense_category: ["categoryId", "name"],
  delete_expense_category: ["categoryId"],
  record_expense: ["details"],
  edit_expense: ["expenseId", "details"],
  delete_expense: ["expenseId"],
  list_vendors: ["showHidden"],
  vendor_choices: ["expenseId"],
  vendor_expenses: ["vendorId", "year"],
  add_vendor: ["details"],
  edit_vendor: ["vendorId", "details"],
  set_vendor_hidden: ["vendorId", "hidden"],
  delete_vendor: ["vendorId"],
  export_vault: [],
  choose_import_file: [],
  import_vault_with_password: ["password"],
  import_vault_with_words: ["words"],
  restore_vault_with_password: ["password"],
  restore_vault_with_words: ["words"],
  has_safety_copy: [],
  go_back_with_password: ["password"],
  go_back_with_words: ["words"],
  delete_safety_copy: [],
};

export function isCommandError(value: unknown): value is CommandError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const { kind, message } = value as Record<string, unknown>;
  return (
    typeof message === "string" &&
    (ERROR_KINDS as readonly unknown[]).includes(kind)
  );
}

export function errorKind(error: unknown): ErrorKind {
  return isCommandError(error) ? error.kind : "Internal";
}

export function errorMessage(error: unknown): string {
  return isCommandError(error)
    ? error.message
    : "the request could not be completed";
}
