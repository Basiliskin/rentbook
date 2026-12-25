import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { minorToInput, toMinorUnits } from "./money";
import { type Answer, callsOf, fakeCall, lease, noRawCall, openLease } from "./leaseFixture";

afterEach(cleanup);

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  const view = render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  const openDraft = () => view.rerender(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} openRequest={1} />);
  return { call, openDraft };
}

const ACTIVE = lease({ id: 4, unitId: 10, tenantIds: [1, 2], displayStatus: "Active" });

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

async function openEnd(id = 4) {
  fireEvent.click(await screen.findByRole("button", { name: `End lease ${id}` }));
  return screen.getByRole("dialog", { name: "End lease" });
}

async function openChangeRent(id = 4) {
  fireEvent.click(await screen.findByRole("button", { name: `Change rent for lease ${id}` }));
  return screen.getByRole("dialog", { name: "Change rent" });
}

function submitEnd(dialog: HTMLElement, actualEnd: string) {
  type(within(dialog).getByLabelText("Actual end date"), actualEnd);
  fireEvent.submit(within(dialog).getByRole("form", { name: "End lease" }));
}

function submitChangeRent(dialog: HTMLElement, month: string, amount: string) {
  type(within(dialog).getByLabelText("Starting month"), month);
  type(within(dialog).getByLabelText(/New monthly rent/), amount);
  fireEvent.submit(within(dialog).getByRole("form", { name: "Change rent" }));
}

test.each([
  [1, "Draft", false, false, true],
  [2, "Signed", false, false, true],
  [3, "Active", false, true, true],
  [4, "Active", true, true, true],
  [5, "Ended", false, false, false],
  [6, "Cancelled", false, false, false],
] as const)("lease %i (%s, holdover %s): End lease %s, Change rent %s", async (id, displayStatus, isHoldover, canEnd, canChange) => {
  renderLeases([[lease({ id, displayStatus, isHoldover })]]);
  const row = await openLease(id);

  expect(within(row).queryByRole("button", { name: `End lease ${id}` }) !== null).toBe(canEnd);
  expect(within(row).queryByRole("button", { name: `Change rent for lease ${id}` }) !== null).toBe(canChange);
  if (isHoldover) expect(within(row).getByText("Holdover")).not.toBeNull();
});

test.each([
  [1, "Draft", true],
  [2, "Signed", true],
  [3, "Active", true],
  [5, "Ended", false],
  [6, "Cancelled", false],
] as const)("lease %i (%s): Set notice period %s", async (id, displayStatus, canSet) => {
  renderLeases([[lease({ id, displayStatus })]]);
  const row = await openLease(id);

  expect(within(row).queryByRole("button", { name: `Set notice period for lease ${id}` }) !== null).toBe(canSet);
});

test("the End lease panel names the lease and warns before anything is saved", async () => {
  const { call } = renderLeases([[ACTIVE]]);
  const dialog = await openEnd();

  expect(within(dialog).getByText("Invented St 1, Haifa, IL — A")).not.toBeNull();
  expect(within(dialog).getByText("Dana Levi, Omer Cohen")).not.toBeNull();
  expect(within(dialog).getByText("Ending a lease can't be undone.").className).toContain("lease-warning");
  expect((within(dialog).getByLabelText("Actual end date") as HTMLInputElement).type).toBe("date");
  expect(within(dialog).queryByRole("combobox")).toBeNull();
  expect(within(dialog).queryByRole("radio")).toBeNull();
  expect(within(dialog).queryAllByRole("textbox")).toHaveLength(0);
  expect(callsOf(call, "end_lease")).toHaveLength(0);
});

test("ending sends only the lease and the chosen date, then closes and reloads", async () => {
  const { call } = renderLeases([[ACTIVE], [{ ...ACTIVE, displayStatus: "Ended" }]], {
    end_lease: () => Promise.resolve(undefined),
  });
  submitEnd(await openEnd(), "2026-11-15");

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "end_lease")).toEqual([["end_lease", { leaseId: 4, actualEnd: "2026-11-15" }]]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await within(await openLease(4)).findByText("Ended")).not.toBeNull();
});

test("ending without a date is refused in the panel before anything is sent", async () => {
  const { call } = renderLeases([[ACTIVE]]);
  const dialog = await openEnd();
  fireEvent.submit(within(dialog).getByRole("form", { name: "End lease" }));

  expect(within(dialog).getByRole("alert").textContent).toBe("Choose the date the lease actually ends.");
  expect(callsOf(call, "end_lease")).toHaveLength(0);
});

test.each([
  ["InvalidTransition", "Only an active lease can be ended. This lease may have changed; reload the page."],
  ["ActualEndBeforeTermStart", "The end date cannot be before the lease started. Choose a later date."],
  ["Validation", "the date is not valid"],
] as const)("a %s refusal from end_lease stays in the open panel with its own text", async (kind, text) => {
  const { call } = renderLeases([[ACTIVE]], {
    end_lease: () => Promise.reject({ kind, message: "the date is not valid" }),
  });
  const dialog = await openEnd();
  submitEnd(dialog, "2026-11-15");

  expect((await within(dialog).findByRole("alert")).textContent).toBe(text);
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  expect(screen.getByRole("dialog", { name: "End lease" })).toBe(dialog);
  expect((within(dialog).getByLabelText("Actual end date") as HTMLInputElement).value).toBe("2026-11-15");
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});

test("changing rent sends the month and the typed amount in minor units, then closes and reloads", async () => {
  const { call } = renderLeases([[ACTIVE], [{ ...ACTIVE, currentRent: 480000 }]], {
    change_rent: () => Promise.resolve(undefined),
  });
  const dialog = await openChangeRent();
  expect((within(dialog).getByLabelText("Starting month") as HTMLInputElement).type).toBe("month");
  expect(within(dialog).getByText("4500.50 ILS")).not.toBeNull();
  submitChangeRent(dialog, "2026-09", "4500.50");

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "change_rent")).toEqual([
    ["change_rent", { leaseId: 4, effectiveFrom: "2026-09", amountMinor: 450050 }],
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await within(await openLease(4)).findByText("4800.00 ILS")).not.toBeNull();
});

test.each([
  ["abc", "2026-09", "Enter the rent as a plain amount such as 4500 or 4500.50."],
  ["4500.555", "2026-09", "Enter the rent as a plain amount such as 4500 or 4500.50."],
  ["4500", "", "Choose the month the new rent starts."],
])("amount %j with month %j is refused before change_rent is called", async (amount, month, text) => {
  const { call } = renderLeases([[ACTIVE]]);
  const dialog = await openChangeRent();
  submitChangeRent(dialog, month, amount);

  expect(within(dialog).getByRole("alert").textContent).toBe(text);
  expect(callsOf(call, "change_rent")).toHaveLength(0);
});

test.each([
  ["InvalidTransition", "The rent of an ended or cancelled lease cannot be changed."],
  ["RetroactiveRentChange", "Rent for that month has already been charged. Choose a later month."],
  [
    "RentChangeNotAfterLatest",
    "The new rent must start after the month of the latest rent change. Choose a later month.",
  ],
  ["Validation", "the month is not valid"],
] as const)("a %s refusal from change_rent stays in the open panel with its own text", async (kind, text) => {
  const { call } = renderLeases([[ACTIVE]], {
    change_rent: () => Promise.reject({ kind, message: "the month is not valid" }),
  });
  const dialog = await openChangeRent();
  submitChangeRent(dialog, "2026-09", "4800");

  expect((await within(dialog).findByRole("alert")).textContent).toBe(text);
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  expect(screen.getByRole("dialog", { name: "Change rent" })).toBe(dialog);
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});

test("a refusal in one panel does not follow into the next panel opened", async () => {
  const { openDraft } = renderLeases([[ACTIVE]], {
    end_lease: () => Promise.reject({ kind: "ActualEndBeforeTermStart", message: "raw" }),
  });
  submitEnd(await openEnd(), "2020-01-01");
  await screen.findByRole("alert");

  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));
  const changeRent = await openChangeRent();
  expect(within(changeRent).queryByRole("alert")).toBeNull();

  fireEvent.keyDown(window, { key: "Escape" });
  openDraft();
  const draft = await screen.findByRole("dialog", { name: "Draft lease" });
  expect(within(draft).queryByRole("alert")).toBeNull();
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
});

test("closing the End lease panel sends nothing", async () => {
  const { call } = renderLeases([[ACTIVE]]);
  const dialog = await openEnd();
  type(within(dialog).getByLabelText("Actual end date"), "2026-11-15");
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

  expect(screen.queryByRole("dialog")).toBeNull();
  expect(callsOf(call, "end_lease")).toHaveLength(0);
});

const RENEWABLE = lease({
  id: 4,
  unitId: 10,
  tenantIds: [1, 2],
  displayStatus: "Active",
  renewalStart: "2027-06-01",
  renewalEnd: "2028-05-31",
});

async function openRenew(id = 4) {
  fireEvent.click(await screen.findByRole("button", { name: `Renew lease ${id}` }));
  return screen.getByRole("dialog", { name: "Renew lease" });
}

const submitRenew = (dialog: HTMLElement) =>
  fireEvent.submit(within(dialog).getByRole("form", { name: "Renew lease" }));

test.each([
  [1, "Draft", false, false],
  [2, "Signed", false, false],
  [3, "Active", false, true],
  [4, "Active", true, true],
  [5, "Ended", false, false],
  [6, "Cancelled", false, false],
] as const)("lease %i (%s, holdover %s): Renew lease %s", async (id, displayStatus, isHoldover, canRenew) => {
  renderLeases([[lease({ id, displayStatus, isHoldover })]]);
  const row = await openLease(id);

  expect(within(row).queryByRole("button", { name: `Renew lease ${id}` }) !== null).toBe(canRenew);
  expect(within(row).queryByText("Renewal pending")).toBeNull();
});

test("an active lease with a pending renewal shows a note instead of Renew", async () => {
  renderLeases([[lease({ id: 4, displayStatus: "Active", isHoldover: true, hasPendingRenewal: true })]]);
  const row = await openLease(4);

  expect(within(row).queryByRole("button", { name: "Renew lease 4" })).toBeNull();
  expect(within(row).getByText("Renewal pending").tagName).not.toBe("BUTTON");
  expect(within(row).getByRole("button", { name: "End lease 4" })).not.toBeNull();
});

test("the Renew panel prefills every term from the lease row and keeps the unit fixed", async () => {
  const { call } = renderLeases([[RENEWABLE]]);
  const dialog = await openRenew();
  const value = (label: string | RegExp) => (within(dialog).getByLabelText(label) as HTMLInputElement).value;

  expect(within(dialog).getByText("Invented St 1, Haifa, IL — A")).not.toBeNull();
  expect(within(dialog).queryByRole("combobox")).toBeNull();
  expect(value("Start date")).toBe("2027-06-01");
  expect(value("End date")).toBe("2028-05-31");
  expect((within(dialog).getByLabelText("Start date") as HTMLInputElement).type).toBe("date");
  expect(value(/Monthly rent/)).toBe("4500.50");
  expect(value(/Deposit/)).toBe("9000.00");
  expect(value("Due day of the month")).toBe("1");
  expect((within(dialog).getByLabelText("Dana Levi") as HTMLInputElement).checked).toBe(true);
  expect((within(dialog).getByLabelText("Omer Cohen") as HTMLInputElement).checked).toBe(true);
  expect(callsOf(call, "draft_renewal")).toHaveLength(0);
});

test("saving a renewal sends the prior lease and the edited terms, then closes and reloads", async () => {
  const { call } = renderLeases([[RENEWABLE], [{ ...RENEWABLE, hasPendingRenewal: true }]], {
    draft_renewal: () => Promise.resolve(5),
  });
  const dialog = await openRenew();
  type(within(dialog).getByLabelText("End date"), "2028-11-30");
  type(within(dialog).getByLabelText(/Monthly rent/), "4800");
  fireEvent.click(within(dialog).getByLabelText("Omer Cohen"));
  submitRenew(dialog);

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "draft_renewal")).toEqual([
    [
      "draft_renewal",
      {
        priorLeaseId: 4,
        terms: {
          unitId: 10,
          tenantIds: [1],
          start: "2027-06-01",
          end: "2028-11-30",
          rent: 480000,
          dueDay: 1,
          deposit: 900000,
        },
      },
    ],
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await screen.findByText("Renewal pending")).not.toBeNull();
});

const noticeField = (dialog: HTMLElement) =>
  within(dialog).getByLabelText("Notice period (days)") as HTMLInputElement;

const renewalTerms = (call: ReturnType<typeof fakeCall>) =>
  (callsOf(call, "draft_renewal")[0][1] as { terms: Record<string, unknown> }).terms;

test("the Renew panel prefills the notice period from the lease and sends it", async () => {
  const { call } = renderLeases([[{ ...RENEWABLE, noticeDays: 45 }]], { draft_renewal: () => Promise.resolve(5) });
  const dialog = await openRenew();
  expect(noticeField(dialog).value).toBe("45");
  submitRenew(dialog);

  await vi.waitFor(() => expect(callsOf(call, "draft_renewal")).toHaveLength(1));
  expect(renewalTerms(call).noticeDays).toBe(45);
});

test.each([
  ["30", 30],
  ["", undefined],
] as const)("an edited notice period '%s' is what the renewal sends", async (typed, sent) => {
  const { call } = renderLeases([[{ ...RENEWABLE, noticeDays: 45 }]], { draft_renewal: () => Promise.resolve(5) });
  const dialog = await openRenew();
  type(noticeField(dialog), typed);
  submitRenew(dialog);

  await vi.waitFor(() => expect(callsOf(call, "draft_renewal")).toHaveLength(1));
  expect(renewalTerms(call).noticeDays).toBe(sent);
  expect("noticeDays" in renewalTerms(call)).toBe(sent !== undefined);
});

test("a lease without a notice period gives the renewal an empty notice field", async () => {
  renderLeases([[RENEWABLE]]);
  expect(noticeField(await openRenew()).value).toBe("");
});

test("a notice period that is not a whole number is refused before the renewal is sent", async () => {
  const { call } = renderLeases([[RENEWABLE]]);
  const dialog = await openRenew();
  type(noticeField(dialog), "two months");
  submitRenew(dialog);

  expect(within(dialog).getByRole("alert").textContent).toBe(
    "Enter the notice period as a whole number of days, such as 60.",
  );
  expect(callsOf(call, "draft_renewal")).toHaveLength(0);
});

test("without suggested dates the Renew panel leaves them empty and refuses to save", async () => {
  const { call } = renderLeases([[lease({ id: 4, displayStatus: "Active" })]]);
  const dialog = await openRenew();

  expect((within(dialog).getByLabelText("Start date") as HTMLInputElement).value).toBe("");
  submitRenew(dialog);
  expect(within(dialog).getByRole("alert").textContent).toBe("Choose the start and end dates of the renewal.");
  expect(callsOf(call, "draft_renewal")).toHaveLength(0);
});

test.each([
  ["InvalidTransition", "Only an active lease can be renewed. This lease may have changed; reload the page."],
  ["RenewalOnDifferentUnit", "A renewal must be for the same unit as the lease it renews."],
  ["RenewalAlreadyPending", "This lease already has a renewal waiting to start."],
  ["RenewalStartsInPast", "A renewal cannot start before today. Choose a later start date."],
  ["UnknownUnit", "That unit is no longer on record."],
  ["UnknownTenant", "One of the chosen tenants is no longer on record. Choose the tenants again."],
  ["InvalidTerm", "The renewal must end after it starts."],
  ["NoTenants", "A renewal needs at least one tenant."],
  ["InvalidDueDay", "The due day must be between 1 and 28."],
  ["Storage", "the store is not available"],
] as const)("a %s refusal from draft_renewal stays in the open panel with its own text", async (kind, text) => {
  const { call } = renderLeases([[RENEWABLE]], {
    draft_renewal: () => Promise.reject({ kind, message: "the store is not available" }),
  });
  const dialog = await openRenew();
  type(within(dialog).getByLabelText(/Monthly rent/), "4800");
  submitRenew(dialog);

  expect((await within(dialog).findByRole("alert")).textContent).toBe(text);
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  expect(screen.getByRole("dialog", { name: "Renew lease" })).toBe(dialog);
  expect((within(dialog).getByLabelText(/Monthly rent/) as HTMLInputElement).value).toBe("4800");
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});

test.each([0, 5, 50, 100, 450050, Number.MAX_SAFE_INTEGER])("minorToInput(%i) round-trips through toMinorUnits", (minor) => {
  expect(toMinorUnits(minorToInput(minor))).toBe(minor);
});

test("minorToInput writes plain digits with two decimals and no currency", () => {
  expect(minorToInput(5)).toBe("0.05");
  expect(minorToInput(450050)).toBe("4500.50");
  expect(minorToInput(123456789)).toBe("1234567.89");
});
