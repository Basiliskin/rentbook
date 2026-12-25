import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, DraftTermSuggestionDto, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import {
  type Answer,
  callsOf,
  chooseTenant,
  fakeCall,
  FUTURE_TERM,
  lease,
  noRawCall,
  openLease,
  suggestByStart,
} from "./leaseFixture";

afterEach(cleanup);

const STARTED_TERM: DraftTermSuggestionDto = {
  endSixMonths: "2024-11-30",
  endOneYear: "2025-05-31",
  endTwoYears: "2026-05-31",
  dueDayDefault: 1,
  startedAlready: true,
  startsToday: false,
  trackingStartDefault: "2026-05-01",
};

const suggest_draft_term = suggestByStart({
  "2024-06-01": STARTED_TERM,
  "2026-05-04": { ...STARTED_TERM, trackingStartDefault: "2026-05-04" },
  "2099-06-01": { ...FUTURE_TERM, endOneYear: "2100-05-31" },
});

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, { suggest_draft_term, ...answers });
  const view = render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  view.rerender(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} openRequest={1} />);
  return call;
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

const HELD = lease({ id: 4, displayStatus: "Active", needsTrackingStart: true });
const TRACKED = lease({ id: 5, displayStatus: "Active", needsTrackingStart: false });

type Side = "Were all square" | "Owed me money" | "Had paid ahead";

/** A lease from 2024-06-01, which the mocked Rust says started already. */
async function fillDraft(before: { from?: "lease start"; side?: Side; amount?: string } = {}) {
  const form = await screen.findByRole("form", { name: "Draft lease" });
  fireEvent.change(within(form).getByLabelText("Unit"), { target: { value: "11" } });
  chooseTenant(form, "Omer Cohen");
  type(within(form).getByLabelText("Start date"), "2024-06-01");
  type(within(form).getByLabelText("End date"), "2027-05-31");
  type(within(form).getByLabelText("Monthly rent"), "4500");
  await within(form).findByRole("heading", { name: /Before Rentbook/ });
  if (before.from) fireEvent.click(within(form).getByLabelText(/From the lease start/));
  if (before.side) fireEvent.click(within(form).getByLabelText(new RegExp(before.side)));
  if (before.amount !== undefined) type(within(form).getByLabelText(/How much/), before.amount);
  return form;
}

async function draftedTerms(call: ReturnType<typeof fakeCall>) {
  await vi.waitFor(() => expect(callsOf(call, "draft_lease")).toHaveLength(1));
  return (callsOf(call, "draft_lease")[0][1] as { terms: Record<string, unknown> }).terms;
}

test("a lease that already started asks where records begin; by default from this month, all square", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  const form = await fillDraft();
  expect(within(form).getByLabelText(/^From 1 May 2026/)).not.toBeNull();
  expect(within(form).queryByLabelText(/How much/)).toBeNull();
  fireEvent.submit(form);

  const terms = await draftedTerms(call);
  expect(terms.trackingStart).toBe("2026-05-01");
  expect(terms.openingBalance).toBe(0);
});

test.each([
  ["Owed me money", "500", 50000],
  ["Had paid ahead", "500", -50000],
  ["Owed me money", "0", 0],
] as const)("'%s' of %s is sent as opening balance %i", async (side, amount, minor) => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ side, amount }));

  expect((await draftedTerms(call)).openingBalance).toBe(minor);
});

test("a lease that began this month is offered records from its own start, as Rust says", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  const form = await fillDraft();
  type(within(form).getByLabelText("Start date"), "2026-05-04");
  expect(await within(form).findByLabelText(/^From 4 May 2026/)).not.toBeNull();
  fireEvent.submit(form);

  expect((await draftedTerms(call)).trackingStart).toBe("2026-05-04");
});

test("records from the lease start send the lease start as the tracking start", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ from: "lease start", side: "Owed me money", amount: "120.50" }));

  const terms = await draftedTerms(call);
  expect(terms.trackingStart).toBe("2024-06-01");
  expect(terms.openingBalance).toBe(12050);
});

test("a lease starting in the future asks nothing about before Rentbook and carries neither key", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  const form = await fillDraft();
  type(within(form).getByLabelText("Start date"), "2099-06-01");
  await within(form).findByText(/Starts in the future: billing begins on 1 Jun 2099/);
  expect(within(form).queryByRole("heading", { name: /Before Rentbook/ })).toBeNull();
  fireEvent.submit(form);

  const terms = await draftedTerms(call);
  expect("trackingStart" in terms).toBe(false);
  expect("openingBalance" in terms).toBe(false);
});

test.each(["-500", "1,000", "abc", "5.555", ""])("an amount of '%s' is refused before anything is sent", async (amount) => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ side: "Had paid ahead", amount }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/plain amount/);
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
});

test("a tracking start Rust refuses on the draft shows its own message", async () => {
  renderLeases([[]], {
    draft_lease: () => Promise.reject({ kind: "TrackingStartBeforeTermStart", message: "raw text from Rust" }),
  });
  fireEvent.submit(await fillDraft({ from: "lease start" }));

  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toMatch(/cannot be before the lease starts/);
  expect(alert.textContent).not.toMatch(/raw text/);
});

test("only leases that need a tracking start are flagged in the list and show it as their next step", async () => {
  renderLeases([[HELD, TRACKED]]);
  const list = await screen.findByRole("list", { name: "Leases" });
  const flagged = within(list).getAllByTitle("Needs tracking start");
  expect(flagged.map((flag) => flag.closest("button")?.getAttribute("aria-label"))).toEqual(["Lease 4"]);

  const held = await openLease(4);
  expect(within(held).getByText("Next step")).not.toBeNull();
  expect(within(held).getByRole("button", { name: "Set tracking start for lease 4" })).not.toBeNull();

  const tracked = await openLease(5);
  expect(within(tracked).queryByText("Next step")).toBeNull();
  expect(within(tracked).queryByRole("button", { name: /Set tracking start/ })).toBeNull();
});

async function openSetTrackingStart() {
  fireEvent.click(await screen.findByRole("button", { name: "Set tracking start for lease 4" }));
  return screen.getByRole("dialog", { name: "Set tracking start" });
}

function submitTracking(dialog: HTMLElement, start: string, amount = "", side: Side = "Owed me money") {
  type(within(dialog).getByLabelText("Rentbook's records begin on"), start);
  if (amount) {
    fireEvent.click(within(dialog).getByLabelText(new RegExp(side)));
    type(within(dialog).getByLabelText(/How much/), amount);
  }
  fireEvent.submit(within(dialog).getByRole("form", { name: "Set tracking start" }));
}

test("the panel sends the lease, tracking start and signed opening balance, then closes and reloads", async () => {
  const call = renderLeases([[HELD], [{ ...HELD, needsTrackingStart: false }]], {
    set_tracking_start: () => Promise.resolve(undefined),
  });
  const dialog = await openSetTrackingStart();
  expect(within(dialog).getByText("1 Jun 2026")).not.toBeNull();
  submitTracking(dialog, "2026-11-01", "120.50", "Had paid ahead");

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "set_tracking_start")).toEqual([
    ["set_tracking_start", { leaseId: 4, trackingStart: "2026-11-01", openingBalance: -12050 }],
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText("Needs tracking start")).toBeNull();
});

test("all square in the panel is sent as a zero opening balance", async () => {
  const call = renderLeases([[HELD]], { set_tracking_start: () => Promise.resolve(undefined) });
  submitTracking(await openSetTrackingStart(), "2026-11-01");

  await vi.waitFor(() => expect(callsOf(call, "set_tracking_start")).toHaveLength(1));
  expect(callsOf(call, "set_tracking_start")[0][1]).toEqual({
    leaseId: 4,
    trackingStart: "2026-11-01",
    openingBalance: 0,
  });
});

test("the panel refuses a missing tracking start before anything is sent", async () => {
  const call = renderLeases([[HELD]]);
  const dialog = await openSetTrackingStart();
  fireEvent.submit(within(dialog).getByRole("form", { name: "Set tracking start" }));

  expect(within(dialog).getByRole("alert").textContent).toMatch(/Choose the day billing starts/);
  expect(callsOf(call, "set_tracking_start")).toHaveLength(0);
});

test.each([
  ["TrackingStartAlreadySet", /already has a tracking start/],
  ["TrackingStartBeforeTermStart", /cannot be before the lease starts/],
  ["TrackingStartInFuture", /cannot be in the future/],
] as const)("a %s refusal is shown inside the panel, which stays open", async (kind, text) => {
  const call = renderLeases([[HELD]], {
    set_tracking_start: () => Promise.reject({ kind, message: "raw text from Rust" }),
  });
  const dialog = await openSetTrackingStart();
  submitTracking(dialog, "2026-11-01", "500");

  const alert = await within(dialog).findByRole("alert");
  expect(alert.textContent).toMatch(text);
  expect(alert.textContent).not.toMatch(/raw text/);
  expect(screen.getByRole("dialog", { name: "Set tracking start" })).not.toBeNull();
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});
