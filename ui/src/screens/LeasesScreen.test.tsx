import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto, PropertyDto, TenantDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen, toMinorUnits } from "./LeasesScreen";

afterEach(cleanup);

const PROPERTY: PropertyDto = {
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

const DANA: TenantDto = { id: 1, displayName: "Dana Levi", phone: null, email: null, notes: null };
const OMER: TenantDto = { id: 2, displayName: "Omer Cohen", phone: null, email: null, notes: null };

function lease(overrides: Partial<LeaseRowDto>): LeaseRowDto {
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
    ...overrides,
  };
}

type Answer = (args: unknown) => Promise<unknown>;

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  let listed = 0;
  const call = vi.fn((command: CommandName, args?: unknown) => {
    switch (command) {
      case "list_leases":
        return Promise.resolve(lists[Math.min(listed++, lists.length - 1)]);
      case "list_properties":
        return Promise.resolve([PROPERTY]);
      case "list_tenants":
        return Promise.resolve([DANA, OMER]);
      default:
        return answers[command]?.(args) ?? Promise.resolve(undefined);
    }
  });
  render(<LeasesScreen call={call as unknown as Call} />);
  return call;
}

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

const callsOf = (call: ReturnType<typeof renderLeases>, name: CommandName) =>
  call.mock.calls.filter(([command]) => command === name);

async function fillDraft(rent: string) {
  const form = await screen.findByRole("form", { name: "Draft lease" });
  fireEvent.change(within(form).getByLabelText("Unit"), { target: { value: "11" } });
  fireEvent.click(within(form).getByLabelText("Omer Cohen"));
  type(within(form).getByLabelText("Start date"), "2026-06-01");
  type(within(form).getByLabelText("End date"), "2027-05-31");
  type(within(form).getByLabelText("Monthly rent"), rent);
  type(within(form).getByLabelText("Due day of the month"), "5");
  type(within(form).getByLabelText("Deposit"), "9000");
  return form;
}

test("lists each lease with its unit, tenants, Rust-given status and a holdover badge", async () => {
  renderLeases([
    [
      lease({ id: 4, displayStatus: "Active", isHoldover: true }),
      lease({ id: 5, unitId: 11, tenantIds: [1, 2], displayStatus: "Cancelled" }),
    ],
  ]);

  expect(await screen.findByText("Lease 4: Invented St 1, Haifa, IL — A")).not.toBeNull();
  expect(screen.getByText("Active")).not.toBeNull();
  expect(screen.getByText("Holdover")).not.toBeNull();
  expect(screen.getByText("Lease 5: Invented St 1, Haifa, IL — B")).not.toBeNull();
  expect(screen.getByText("Cancelled")).not.toBeNull();
  expect(screen.getByText("Dana Levi, Omer Cohen")).not.toBeNull();
  expect(screen.getAllByText(/rent 4500\.50 ILS due on day 1 · deposit 9000\.00 ILS/)).toHaveLength(2);
});

test("an empty list says there are no leases yet", async () => {
  renderLeases([[]]);
  expect(await screen.findByText("No leases yet.")).not.toBeNull();
});

test("the draft form offers units from list_properties and tenants from list_tenants", async () => {
  const call = renderLeases([[]]);
  const form = await screen.findByRole("form", { name: "Draft lease" });

  expect(call).toHaveBeenCalledWith("list_properties");
  expect(call).toHaveBeenCalledWith("list_tenants");
  const options = within(within(form).getByLabelText("Unit")).getAllByRole("option");
  expect(options.map((option) => option.textContent)).toEqual([
    "Choose a unit",
    "Invented St 1, Haifa, IL — A",
    "Invented St 1, Haifa, IL — B",
  ]);
  expect(within(form).getByLabelText("Dana Levi")).not.toBeNull();
  expect(within(form).getByLabelText("Omer Cohen")).not.toBeNull();
});

test("drafting sends typed amounts as integer minor units and shows the refreshed list", async () => {
  const call = renderLeases([[], [lease({ id: 1, unitId: 11, tenantIds: [2] })]], {
    draft_lease: () => Promise.resolve(1),
  });
  const form = await fillDraft("4500.50");
  fireEvent.submit(form);

  expect(await screen.findByText("Lease 1: Invented St 1, Haifa, IL — B")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("draft_lease", {
    terms: {
      unitId: 11,
      tenantIds: [2],
      start: "2026-06-01",
      end: "2027-05-31",
      rent: 450050,
      dueDay: 5,
      deposit: 900000,
    },
  });
});

test("'4500.5' is the same rent as '4500.50'", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft("4500.5"));

  await vi.waitFor(() => expect(callsOf(call, "draft_lease")).toHaveLength(1));
  expect(callsOf(call, "draft_lease")[0][1]).toMatchObject({ terms: { rent: 450050 } });
});

test("amounts that are not plain numbers are refused before anything is sent", async () => {
  for (const rent of ["4500.555", "1,000", "-5", "abc", ""]) {
    const call = renderLeases([[]]);
    fireEvent.submit(await fillDraft(rent));

    expect((await screen.findByRole("alert")).textContent).toMatch(/plain amounts/);
    expect(callsOf(call, "draft_lease")).toHaveLength(0);
    cleanup();
  }
});

test("toMinorUnits converts only whole amounts with at most two decimals", () => {
  expect(toMinorUnits("4500.50")).toBe(450050);
  expect(toMinorUnits("4500.5")).toBe(450050);
  expect(toMinorUnits("4500")).toBe(450000);
  expect(toMinorUnits("0.07")).toBe(7);
  expect(toMinorUnits("4500.555")).toBeNull();
  expect(toMinorUnits("1,000")).toBeNull();
  expect(toMinorUnits("1e3")).toBeNull();
});

test.each([
  ["LeaseOverlap", /already has a signed or active lease/],
  ["UnknownUnit", /unit is no longer on record/],
  ["UnknownTenant", /tenants is no longer on record/],
  ["InvalidDueDay", /between 1 and 28/],
  ["InvalidTerm", /must end after it starts/],
  ["NoTenants", /^A lease needs at least one tenant\.$/],
] as const)("a %s refusal shows its own message", async (kind, text) => {
  renderLeases([[]], {
    draft_lease: () => Promise.reject({ kind, message: "raw text from Rust" }),
  });
  fireEvent.submit(await fillDraft("4500"));

  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toMatch(text);
  expect(alert.textContent).not.toMatch(/raw text/);
});

test("an overlapping sign is refused with a message and the list stays as it was", async () => {
  const call = renderLeases([[lease({ id: 6 })]], {
    sign_lease: () => Promise.reject({ kind: "LeaseOverlap", message: "overlap" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Sign lease 6" }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/already has a signed or active lease/);
  expect(call).toHaveBeenCalledWith("sign_lease", { leaseId: 6 });
  expect(screen.getByText("Draft")).not.toBeNull();
});

test("signing a draft refreshes the list", async () => {
  const call = renderLeases([[lease({ id: 6 })], [lease({ id: 6, displayStatus: "Signed" })]]);
  fireEvent.click(await screen.findByRole("button", { name: "Sign lease 6" }));

  expect(await screen.findByText("Signed")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("sign_lease", { leaseId: 6 });
});

test("only Draft leases can be signed and only Signed leases offer cancel", async () => {
  renderLeases([
    [
      lease({ id: 1, displayStatus: "Draft" }),
      lease({ id: 2, displayStatus: "Signed" }),
      lease({ id: 3, displayStatus: "Active" }),
      lease({ id: 4, displayStatus: "Cancelled" }),
    ],
  ]);

  expect(await screen.findByRole("button", { name: "Sign lease 1" })).not.toBeNull();
  expect(screen.queryByRole("button", { name: /Cancel lease 1/ })).toBeNull();
  expect(screen.getByRole("button", { name: "Cancel lease 2" })).not.toBeNull();
  expect(screen.queryByRole("button", { name: /lease 3|lease 4/ })).toBeNull();
  expect(screen.queryByRole("button", { name: /end|delete|remove/i })).toBeNull();
});

test("cancel is sent only after the exact confirmation text is typed", async () => {
  const call = renderLeases([
    [lease({ id: 7, displayStatus: "Signed" })],
    [lease({ id: 7, displayStatus: "Cancelled" })],
  ]);
  fireEvent.click(await screen.findByRole("button", { name: "Cancel lease 7" }));
  const form = screen.getByRole("form", { name: "Cancel lease 7" });
  const field = within(form).getByLabelText(/to cancel this lease/);
  const confirm = within(form).getByRole("button", { name: "Confirm cancellation" });

  for (const wrong of ["cancel lease", "Cancel lease 7", "cancel  lease 7", " cancel lease 7", "cancel lease 70"]) {
    type(field, wrong);
    fireEvent.submit(form);
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
  }
  expect(callsOf(call, "cancel_lease")).toHaveLength(0);

  type(field, "cancel lease 7");
  expect((confirm as HTMLButtonElement).disabled).toBe(false);
  fireEvent.submit(form);

  expect(await screen.findByText("Cancelled")).not.toBeNull();
  expect(callsOf(call, "cancel_lease")).toEqual([["cancel_lease", { leaseId: 7 }]]);
});

test("Keep lease closes the confirmation without cancelling", async () => {
  const call = renderLeases([[lease({ id: 7, displayStatus: "Signed" })]]);
  fireEvent.click(await screen.findByRole("button", { name: "Cancel lease 7" }));
  fireEvent.click(screen.getByRole("button", { name: "Keep lease" }));

  expect(screen.queryByRole("form", { name: "Cancel lease 7" })).toBeNull();
  expect(callsOf(call, "cancel_lease")).toHaveLength(0);
});

test("a refused cancel shows the transition message", async () => {
  renderLeases([[lease({ id: 7, displayStatus: "Signed" })]], {
    cancel_lease: () => Promise.reject({ kind: "InvalidTransition", message: "raw" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Cancel lease 7" }));
  const form = screen.getByRole("form", { name: "Cancel lease 7" });
  type(within(form).getByLabelText(/to cancel this lease/), "cancel lease 7");
  fireEvent.submit(form);

  expect((await screen.findByRole("alert")).textContent).toMatch(/has not started yet can be cancelled/);
});
