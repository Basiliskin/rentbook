import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall } from "./leaseFixture";
import { toMinorUnits } from "./money";

afterEach(cleanup);

function WithDraftAction({ call }: { call: Call }) {
  const [openRequest, setOpenRequest] = useState(0);
  return (
    <>
      <button type="button" onClick={() => setOpenRequest((count) => count + 1)}>
        + Draft lease
      </button>
      <LeasesScreen call={call} callRaw={noRawCall} openRequest={openRequest} />
    </>
  );
}

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  render(<WithDraftAction call={call as unknown as Call} />);
  return call;
}

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

const leaseRow = (id: number) => screen.findByRole("row", { name: `Lease ${id}` });

async function openDraft() {
  fireEvent.click(await screen.findByRole("button", { name: "+ Draft lease" }));
  return screen.findByRole("dialog", { name: "Draft lease" });
}

async function fillDraft(rent: string) {
  await openDraft();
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

  const four = await leaseRow(4);
  const unitFour = within(four).getAllByRole("cell")[0];
  expect(unitFour.firstChild?.textContent).toBe("A");
  expect(within(unitFour).getByText("Invented St 1, Haifa, IL")).not.toBeNull();
  expect(within(four).getByText("Holdover").className).toBe("pill pill-holdover");
  expect(within(four).queryByText("Active")).toBeNull();
  expect(within(four).getByText("Dana Levi")).not.toBeNull();
  expect(within(four).getByText("2026-06-01 – 2027-05-31")).not.toBeNull();

  const five = await leaseRow(5);
  const unitFive = within(five).getAllByRole("cell")[0];
  expect(unitFive.firstChild?.textContent).toBe("B");
  expect(within(unitFive).getByText("Invented St 1, Haifa, IL")).not.toBeNull();
  expect(within(five).getByText("Cancelled")).not.toBeNull();
  expect(within(five).getByText("Dana Levi, Omer Cohen")).not.toBeNull();
  for (const row of [four, five]) {
    expect(within(row).getByText("4500.50 ILS")).not.toBeNull();
  }
});

test("an empty list says there are no leases yet", async () => {
  renderLeases([[]]);
  expect(await screen.findByText("No leases yet.")).not.toBeNull();
});

test("the draft form offers units from list_properties and tenants from list_tenants", async () => {
  const call = renderLeases([[]]);
  await openDraft();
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

  const row = await leaseRow(1);
  expect(within(row).getAllByRole("cell")[0].firstChild?.textContent).toBe("B");
  expect(within(row).getByText("Invented St 1, Haifa, IL")).not.toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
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
  expect(within(await leaseRow(6)).getByText("Draft")).not.toBeNull();
});

test("signing a draft refreshes the list", async () => {
  const call = renderLeases([[lease({ id: 6 })], [lease({ id: 6, displayStatus: "Signed" })]]);
  fireEvent.click(await screen.findByRole("button", { name: "Sign lease 6" }));

  await vi.waitFor(async () => expect(within(await leaseRow(6)).getByText("Signed")).not.toBeNull());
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
  expect(screen.queryByRole("button", { name: /^(Sign|Cancel) lease (3|4)$/ })).toBeNull();
  const table = screen.getByRole("table", { name: "Leases" });
  expect(within(table).queryByRole("button", { name: /delete|remove/i })).toBeNull();
});

test("cancel is sent only after the exact confirmation text is typed", async () => {
  const call = renderLeases([
    [lease({ id: 7, displayStatus: "Signed" })],
    [lease({ id: 7, displayStatus: "Cancelled" })],
  ]);
  fireEvent.click(await screen.findByRole("button", { name: "Cancel lease 7" }));
  const form = within(await leaseRow(7)).getByRole("form", { name: "Cancel lease 7" });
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

  await vi.waitFor(async () => expect(within(await leaseRow(7)).getByText("Cancelled")).not.toBeNull());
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
  expect(screen.queryByRole("dialog")).toBeNull();
});

const RENEWAL_PENDING = [
  lease({ id: 8, displayStatus: "Active", hasPendingRenewal: true }),
  lease({ id: 9, start: "2027-06-01", end: "2028-05-31" }),
];

test("Discard shows on every Draft row, renewals included, and on no other status", async () => {
  renderLeases([[...EVERY_STATUS, ...RENEWAL_PENDING]]);
  await leaseRow(1);

  const discards = screen.getAllByRole("button", { name: /^Discard lease \d+$/ });
  expect(discards.map((button) => button.getAttribute("aria-label"))).toEqual([
    "Discard lease 1",
    "Discard lease 9",
  ]);
});

test("the discard confirmation replaces the Draft row's buttons while it is open", async () => {
  renderLeases([[lease({ id: 7 })]]);
  fireEvent.click(await screen.findByRole("button", { name: "Discard lease 7" }));
  const row = await leaseRow(7);

  expect(within(row).getByRole("form", { name: "Discard lease 7" })).not.toBeNull();
  for (const name of ["Sign lease 7", "Change rent for lease 7", "Discard lease 7"]) {
    expect(within(row).queryByRole("button", { name })).toBeNull();
  }
});

test("discard is sent only after the exact confirmation text is typed, then the list reloads", async () => {
  const call = renderLeases([[lease({ id: 7 })], []]);
  fireEvent.click(await screen.findByRole("button", { name: "Discard lease 7" }));
  const form = within(await leaseRow(7)).getByRole("form", { name: "Discard lease 7" });
  const field = within(form).getByLabelText(/to discard this draft/);
  const confirm = within(form).getByRole("button", { name: "Confirm discard" });

  for (const wrong of ["discard lease", "Discard lease 7", "discard lease 70", " discard lease 7", "discard lease 7 "]) {
    type(field, wrong);
    fireEvent.submit(form);
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
  }
  expect(callsOf(call, "discard_lease")).toHaveLength(0);
  const listedBefore = callsOf(call, "list_leases").length;

  type(field, "discard lease 7");
  expect((confirm as HTMLButtonElement).disabled).toBe(false);
  fireEvent.submit(form);

  expect(await screen.findByText("No leases yet.")).not.toBeNull();
  expect(callsOf(call, "discard_lease")).toEqual([["discard_lease", { leaseId: 7 }]]);
  expect(callsOf(call, "list_leases")).toHaveLength(listedBefore + 1);
});

test("Keep draft closes the confirmation without discarding", async () => {
  const call = renderLeases([[lease({ id: 7 })]]);
  fireEvent.click(await screen.findByRole("button", { name: "Discard lease 7" }));
  fireEvent.click(screen.getByRole("button", { name: "Keep draft" }));

  expect(screen.queryByRole("form", { name: "Discard lease 7" })).toBeNull();
  expect(screen.getByRole("button", { name: "Discard lease 7" })).not.toBeNull();
  expect(callsOf(call, "discard_lease")).toHaveLength(0);
});

test("a refused discard says only a draft can be discarded and keeps the confirmation open", async () => {
  renderLeases([[lease({ id: 7 })]], {
    discard_lease: () => Promise.reject({ kind: "InvalidTransition", message: "raw" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Discard lease 7" }));
  const form = screen.getByRole("form", { name: "Discard lease 7" });
  type(within(form).getByLabelText(/to discard this draft/), "discard lease 7");
  fireEvent.submit(form);

  const alert = await screen.findByRole("alert");
  expect(alert.className).toBe("leases-error");
  expect(alert.textContent).toBe("Only a draft lease can be discarded.");
  expect(screen.getByRole("form", { name: "Discard lease 7" })).not.toBeNull();
});

test("a new draft that reuses a discarded lease id does not open in confirmation", async () => {
  renderLeases([[lease({ id: 7 })], [lease({ id: 7, unitId: 11 })]]);
  fireEvent.click(await screen.findByRole("button", { name: "Discard lease 7" }));
  const form = screen.getByRole("form", { name: "Discard lease 7" });
  type(within(form).getByLabelText(/to discard this draft/), "discard lease 7");
  fireEvent.submit(form);

  await vi.waitFor(async () =>
    expect(within(await leaseRow(7)).getByRole("button", { name: "Discard lease 7" })).not.toBeNull(),
  );
  expect(screen.queryByRole("form", { name: "Discard lease 7" })).toBeNull();
  expect(within(await leaseRow(7)).getAllByRole("cell")[0].firstChild?.textContent).toBe("B");
});

test("discarding a renewal draft brings back Renew on the lease it renewed", async () => {
  const call = renderLeases([RENEWAL_PENDING, [lease({ id: 8, displayStatus: "Active" })]]);
  const predecessor = await leaseRow(8);
  expect(within(predecessor).getByText("Renewal pending")).not.toBeNull();
  expect(within(predecessor).queryByRole("button", { name: "Renew lease 8" })).toBeNull();
  const listedBefore = callsOf(call, "list_leases").length;

  fireEvent.click(screen.getByRole("button", { name: "Discard lease 9" }));
  const form = screen.getByRole("form", { name: "Discard lease 9" });
  type(within(form).getByLabelText(/to discard this draft/), "discard lease 9");
  fireEvent.submit(form);

  expect(await screen.findByRole("button", { name: "Renew lease 8" })).not.toBeNull();
  expect(within(await leaseRow(8)).queryByText("Renewal pending")).toBeNull();
  expect(screen.queryByRole("row", { name: "Lease 9" })).toBeNull();
  expect(callsOf(call, "list_leases")).toHaveLength(listedBefore + 1);
});

const EVERY_STATUS = [
  lease({ id: 1, displayStatus: "Draft" }),
  lease({ id: 2, displayStatus: "Signed" }),
  lease({ id: 3, displayStatus: "Active" }),
  lease({ id: 4, displayStatus: "Active", isHoldover: true }),
  lease({ id: 5, displayStatus: "Ended" }),
  lease({ id: 6, displayStatus: "Cancelled" }),
];

const chipGroup = () => screen.getByRole("group", { name: "Filter leases" });
const chip = (name: string) => within(chipGroup()).getByRole("button", { name });

function shownLeaseIds() {
  return within(screen.getByRole("table", { name: "Leases" }))
    .getAllByRole("row")
    .slice(1)
    .map((row) => row.getAttribute("aria-label"));
}

test("the filter group holds the five chips with All selected", async () => {
  renderLeases([EVERY_STATUS]);
  await leaseRow(1);

  const chips = within(chipGroup()).getAllByRole("button");
  expect(chips.map((button) => button.textContent)).toEqual(["All", "Active", "Signed", "Draft", "Ended"]);
  expect(chips.map((button) => button.getAttribute("aria-pressed"))).toEqual([
    "true",
    "false",
    "false",
    "false",
    "false",
  ]);
});

test.each([
  ["Active", ["Lease 3", "Lease 4"]],
  ["Signed", ["Lease 2"]],
  ["Draft", ["Lease 1"]],
  ["Ended", ["Lease 5", "Lease 6"]],
  ["All", ["Lease 1", "Lease 2", "Lease 3", "Lease 4", "Lease 5", "Lease 6"]],
] as const)("the %s chip shows only its leases and is the one pressed", async (name, expected) => {
  const call = renderLeases([EVERY_STATUS]);
  await leaseRow(1);
  const callsBefore = call.mock.calls.length;

  fireEvent.click(chip(name === "All" ? "Draft" : "All"));
  fireEvent.click(chip(name));

  expect(shownLeaseIds()).toEqual(expected);
  for (const other of ["All", "Active", "Signed", "Draft", "Ended"]) {
    expect(chip(other).getAttribute("aria-pressed")).toBe(other === name ? "true" : "false");
  }
  expect(call.mock.calls.length).toBe(callsBefore);
});

test("a chip that matches no lease says so instead of an empty table", async () => {
  renderLeases([[lease({ id: 1, displayStatus: "Draft" })]]);
  await leaseRow(1);

  fireEvent.click(chip("Ended"));

  expect(screen.queryByRole("table", { name: "Leases" })).toBeNull();
  expect(screen.getByText("No leases match this filter.")).not.toBeNull();
});

test("under the Signed chip the cancel confirmation opens in its row and still cancels", async () => {
  const call = renderLeases([
    [lease({ id: 1, displayStatus: "Draft" }), lease({ id: 7, displayStatus: "Signed" })],
    [lease({ id: 1, displayStatus: "Draft" }), lease({ id: 7, displayStatus: "Cancelled" })],
  ]);
  await leaseRow(7);
  fireEvent.click(chip("Signed"));
  fireEvent.click(screen.getByRole("button", { name: "Cancel lease 7" }));

  const form = within(await leaseRow(7)).getByRole("form", { name: "Cancel lease 7" });
  type(within(form).getByLabelText(/to cancel this lease/), "cancel lease 7");
  fireEvent.submit(form);

  await vi.waitFor(() => expect(callsOf(call, "cancel_lease")).toEqual([["cancel_lease", { leaseId: 7 }]]));
});

test("rent is shown with formatMinor and a holdover lease shows a Holdover pill", async () => {
  renderLeases([[lease({ id: 4, displayStatus: "Active", isHoldover: true, currentRent: 700000, currency: "EUR" })]]);
  const row = await leaseRow(4);

  expect(within(row).getByText("7000.00 EUR")).not.toBeNull();
  expect(within(row).getByText("Holdover").className).toBe("pill pill-holdover");
});

test.each([
  ["Escape", () => fireEvent.keyDown(window, { key: "Escape" })],
  ["the scrim", () => fireEvent.click(document.querySelector(".slide-over-scrim") as HTMLElement)],
  ["Cancel", () => fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }))],
] as const)("the draft panel closes on %s without drafting", async (_how, close) => {
  const call = renderLeases([[]]);
  await fillDraft("4500");

  close();

  expect(screen.queryByRole("dialog")).toBeNull();
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
});

test("a draft with no unit is refused inside the open panel before anything is sent", async () => {
  const call = renderLeases([[]]);
  const dialog = await openDraft();

  fireEvent.submit(within(dialog).getByRole("form", { name: "Draft lease" }));

  expect(within(dialog).getByRole("alert").textContent).toBe("Choose a unit and at least one tenant.");
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
});

test("a non-numeric rent is refused inside the open panel", async () => {
  renderLeases([[]]);
  fireEvent.submit(await fillDraft("abc"));

  const dialog = screen.getByRole("dialog", { name: "Draft lease" });
  expect(within(dialog).getByRole("alert").textContent).toBe(
    "Enter rent and deposit as plain amounts such as 4500 or 4500.50.",
  );
});

test("a refused draft keeps the panel open with the refusal inside it", async () => {
  const call = renderLeases([[]], {
    draft_lease: () => Promise.reject({ kind: "LeaseOverlap", message: "raw" }),
  });
  fireEvent.submit(await fillDraft("4500"));

  const dialog = screen.getByRole("dialog", { name: "Draft lease" });
  expect((await within(dialog).findByRole("alert")).textContent).toMatch(/already has a signed or active lease/);
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});

test("a saved draft closes the panel and loads the leases again", async () => {
  const call = renderLeases([[], [lease({ id: 1 })]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft("4500"));

  await leaseRow(1);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(callsOf(call, "list_leases")).toHaveLength(2);
});

test("Documents on a draft lease row opens that lease's documents", async () => {
  const call = renderLeases([[lease({ id: 6, displayStatus: "Draft" }), lease({ id: 7, displayStatus: "Active" })]], {
    list_documents: () => Promise.resolve([]),
  });

  const draft = await leaseRow(6);
  fireEvent.click(within(draft).getByRole("button", { name: "Documents for lease 6" }));
  const dialog = await screen.findByRole("dialog", { name: "Documents" });
  expect(await within(dialog).findByText("No documents yet.")).not.toBeNull();
  expect(callsOf(call, "list_documents")).toEqual([["list_documents", { kind: "lease", entityId: 6 }]]);
});

test("a draft lease keeps its Documents button until the typed discard confirmation shows", async () => {
  renderLeases([[lease({ id: 6, displayStatus: "Draft" })]]);
  const draft = await leaseRow(6);
  expect(within(draft).getByRole("button", { name: "Documents for lease 6" })).not.toBeNull();

  fireEvent.click(within(draft).getByRole("button", { name: "Discard lease 6" }));
  expect(within(draft).queryByRole("button", { name: "Documents for lease 6" })).toBeNull();
  fireEvent.click(within(draft).getByRole("button", { name: "Keep draft" }));
  expect(within(draft).getByRole("button", { name: "Documents for lease 6" })).not.toBeNull();
});
