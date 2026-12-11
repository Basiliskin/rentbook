import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall, openLease } from "./leaseFixture";

afterEach(cleanup);

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  const view = render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  view.rerender(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} openRequest={1} />);
  return call;
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

const HELD = lease({ id: 4, displayStatus: "Active", needsTrackingStart: true });
const TRACKED = lease({ id: 5, displayStatus: "Active", needsTrackingStart: false });

async function fillDraft(tracking: { start?: string; amount?: string; side?: "Owed" | "Credit" } = {}) {
  const form = await screen.findByRole("form", { name: "Draft lease" });
  fireEvent.change(within(form).getByLabelText("Unit"), { target: { value: "11" } });
  fireEvent.click(within(form).getByLabelText("Omer Cohen"));
  type(within(form).getByLabelText("Start date"), "2024-06-01");
  type(within(form).getByLabelText("End date"), "2027-05-31");
  type(within(form).getByLabelText("Monthly rent"), "4500");
  type(within(form).getByLabelText("Deposit"), "9000");
  if (tracking.start) type(within(form).getByLabelText("Tracking start"), tracking.start);
  if (tracking.amount) type(within(form).getByLabelText("Opening balance"), tracking.amount);
  if (tracking.side) fireEvent.click(within(form).getByLabelText(tracking.side));
  return form;
}

async function draftedTerms(call: ReturnType<typeof fakeCall>) {
  await vi.waitFor(() => expect(callsOf(call, "draft_lease")).toHaveLength(1));
  return (callsOf(call, "draft_lease")[0][1] as { terms: Record<string, unknown> }).terms;
}

test.each([
  ["500", "Owed", 50000],
  ["500", "Credit", -50000],
  ["0", "Owed", 0],
  ["0", "Credit", 0],
] as const)("'%s' %s is sent as opening balance %i with the tracking start", async (amount, side, minor) => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ start: "2026-11-01", amount, side }));

  const terms = await draftedTerms(call);
  expect(terms.trackingStart).toBe("2026-11-01");
  expect(terms.openingBalance).toBe(minor);
});

test("with both tracking fields blank the draft carries neither key", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft());

  const terms = await draftedTerms(call);
  expect("trackingStart" in terms).toBe(false);
  expect("openingBalance" in terms).toBe(false);
});

test("a tracking start without an amount is sent alone", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ start: "2026-11-01" }));

  const terms = await draftedTerms(call);
  expect(terms.trackingStart).toBe("2026-11-01");
  expect("openingBalance" in terms).toBe(false);
});

test.each(["-500", "1,000", "abc", "5.555"])("an opening balance of '%s' is refused before anything is sent", async (amount) => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ start: "2026-11-01", amount, side: "Credit" }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/opening balance as a plain amount/);
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
});

test("an opening balance without a tracking start is refused before anything is sent", async () => {
  const call = renderLeases([[]], { draft_lease: () => Promise.resolve(1) });
  fireEvent.submit(await fillDraft({ amount: "500" }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/Choose the tracking start/);
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
});

test("a tracking start Rust refuses on the draft shows its own message", async () => {
  renderLeases([[]], {
    draft_lease: () => Promise.reject({ kind: "TrackingStartBeforeTermStart", message: "raw text from Rust" }),
  });
  fireEvent.submit(await fillDraft({ start: "2024-01-01" }));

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

function submitTracking(dialog: HTMLElement, start: string, amount = "", side: "Owed" | "Credit" = "Owed") {
  type(within(dialog).getByLabelText("Tracking start"), start);
  if (amount) type(within(dialog).getByLabelText("Opening balance"), amount);
  fireEvent.click(within(dialog).getByLabelText(side));
  fireEvent.submit(within(dialog).getByRole("form", { name: "Set tracking start" }));
}

test("the panel sends the lease, tracking start and signed opening balance, then closes and reloads", async () => {
  const call = renderLeases([[HELD], [{ ...HELD, needsTrackingStart: false }]], {
    set_tracking_start: () => Promise.resolve(undefined),
  });
  const dialog = await openSetTrackingStart();
  expect(within(dialog).getByText("2026-06-01")).not.toBeNull();
  submitTracking(dialog, "2026-11-01", "120.50", "Credit");

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "set_tracking_start")).toEqual([
    ["set_tracking_start", { leaseId: 4, trackingStart: "2026-11-01", openingBalance: -12050 }],
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText("Needs tracking start")).toBeNull();
});

test("a blank amount in the panel is sent as a null opening balance", async () => {
  const call = renderLeases([[HELD]], { set_tracking_start: () => Promise.resolve(undefined) });
  submitTracking(await openSetTrackingStart(), "2026-11-01");

  await vi.waitFor(() => expect(callsOf(call, "set_tracking_start")).toHaveLength(1));
  expect(callsOf(call, "set_tracking_start")[0][1]).toEqual({
    leaseId: 4,
    trackingStart: "2026-11-01",
    openingBalance: null,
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
