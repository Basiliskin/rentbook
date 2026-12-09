import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease } from "./leaseFixture";

afterEach(cleanup);

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  const view = render(<LeasesScreen call={call as unknown as Call} />);
  const openDraft = () => view.rerender(<LeasesScreen call={call as unknown as Call} openRequest={1} />);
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
  const row = await screen.findByRole("row", { name: `Lease ${id}` });

  expect(within(row).queryByRole("button", { name: `End lease ${id}` }) !== null).toBe(canEnd);
  expect(within(row).queryByRole("button", { name: `Change rent for lease ${id}` }) !== null).toBe(canChange);
  if (isHoldover) expect(within(row).getByText("Holdover")).not.toBeNull();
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
  expect(await within(await screen.findByRole("row", { name: "Lease 4" })).findByText("Ended")).not.toBeNull();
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
  expect(await screen.findByText("4800.00 ILS")).not.toBeNull();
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
