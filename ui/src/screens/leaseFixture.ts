import { fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import type { CommandName, DraftTermSuggestionDto, LeaseRowDto, PropertyDto, TenantDto } from "../ipc/contract";
import type { RawCall } from "../ipc/invoke";

export const PROPERTY: PropertyDto = {
  id: 1,
  address: {
    street: "Invented St",
    houseNumber: "1",
    city: "Haifa",
    postalCode: null,
    country: "IL",
    needsReview: false,
    preservedLines: [],
  },
  units: [
    { id: 10, label: "A", specs: { beds: null, baths: null, areaSqm: null, notes: null } },
    { id: 11, label: "B", specs: { beds: null, baths: null, areaSqm: null, notes: null } },
  ],
};

export const DANA: TenantDto = { id: 1, displayName: "Dana Levi", phone: null, email: null, notes: null };
export const OMER: TenantDto = { id: 2, displayName: "Omer Cohen", phone: null, email: null, notes: null };

export function lease(overrides: Partial<LeaseRowDto>): LeaseRowDto {
  return {
    id: 4,
    unitId: 10,
    tenantIds: [1],
    start: "2026-06-01",
    end: "2027-05-31",
    currentRent: 450050,
    currency: "ILS",
    dueDay: 1,
    deposit: 900000,
    displayStatus: "Draft",
    isHoldover: false,
    renewalStart: null,
    renewalEnd: null,
    hasPendingRenewal: false,
    needsTrackingStart: false,
    noticeDays: null,
    noticeDeadline: null,
    endingSoon: false,
    termRemaining: { kind: "startsOn", start: "2026-06-01" },
    ...overrides,
  };
}

export type Answer = (args: unknown) => Promise<unknown>;

/** What Rust suggests for a lease starting 2030-06-01, still in the future. */
export const FUTURE_TERM: DraftTermSuggestionDto = {
  endSixMonths: "2030-11-30",
  endOneYear: "2031-05-31",
  endTwoYears: "2032-05-31",
  dueDayDefault: 1,
  startedAlready: false,
  startsToday: false,
  trackingStartDefault: null,
};

/** Answers suggest_draft_term start by start; a start the test did not name is refused. */
export function suggestByStart(terms: Record<string, DraftTermSuggestionDto>): Answer {
  return (args) => {
    const { start } = args as { start: string };
    return start in terms ? Promise.resolve(terms[start]) : Promise.reject(new Error(`no term for ${start}`));
  };
}

/** What a lease's inline panels and the Draft lease form get when a test does not answer them itself. */
const DEFAULT_ANSWERS: Partial<Record<CommandName, unknown>> = {
  get_lease_ledger: { lines: [], closingBalance: 0 },
  get_lease_deposit: { currency: "ILS", agreed: 900000, held: 0, stillToCome: 900000, canSettle: false, entries: [] },
  list_documents: [],
  suggest_draft_term: FUTURE_TERM,
};

/** Selects a lease in the list and returns its detail pane. */
export async function openLease(id: number): Promise<HTMLElement> {
  fireEvent.click(await screen.findByRole("button", { name: `Lease ${id}` }));
  return screen.findByRole("article", { name: `Lease ${id}` });
}

/** The ids of the leases the list shows, in order. */
export function listedLeaseIds(): (string | null)[] {
  return within(screen.getByRole("list", { name: "Leases" }))
    .getAllByRole("button")
    .map((button) => button.getAttribute("aria-label"));
}

/** A fake `call` that answers list_leases with each list in turn, then repeats the last one. */
export function fakeCall(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  let listed = 0;
  return vi.fn((command: CommandName, args?: unknown) => {
    switch (command) {
      case "list_leases":
        return Promise.resolve(lists[Math.min(listed++, lists.length - 1)]);
      case "list_properties":
        return Promise.resolve([PROPERTY]);
      case "list_tenants":
        return Promise.resolve([DANA, OMER]);
      default:
        return answers[command]?.(args) ?? Promise.resolve(DEFAULT_ANSWERS[command]);
    }
  });
}

export const callsOf = (call: ReturnType<typeof fakeCall>, name: CommandName) =>
  call.mock.calls.filter(([command]) => command === name);

export const noRawCall: RawCall = () => Promise.reject(new Error("attach_document is not expected here"));

/** Adds a tenant to the Draft lease form through its search, as a person would. */
export function chooseTenant(form: HTMLElement, name: string) {
  const search = within(form).getByLabelText("Find a tenant");
  fireEvent.focus(search);
  fireEvent.change(search, { target: { value: name } });
  fireEvent.click(within(within(form).getByRole("list", { name: "Matching tenants" })).getByRole("button", { name }));
}
