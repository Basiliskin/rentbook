import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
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
  listedLeaseIds,
  noRawCall,
  openLease,
  suggestByStart,
} from "./leaseFixture";
import { toMinorUnits } from "./money";

afterEach(cleanup);

function WithDraftAction({ call, openLeaseId }: { call: Call; openLeaseId?: number }) {
  const [openRequest, setOpenRequest] = useState(0);
  return (
    <>
      <button type="button" onClick={() => setOpenRequest((count) => count + 1)}>
        + Draft lease
      </button>
      <LeasesScreen call={call} callRaw={noRawCall} openRequest={openRequest} openLeaseId={openLeaseId} />
    </>
  );
}

function renderLeases(
  lists: LeaseRowDto[][],
  answers: Partial<Record<CommandName, Answer>> = {},
  openLeaseId?: number,
) {
  const call = fakeCall(lists, answers);
  render(<WithDraftAction call={call as unknown as Call} openLeaseId={openLeaseId} />);
  return call;
}

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

const leaseRow = openLease;
const unitHeading = (detail: HTMLElement) => within(detail).getByRole("heading").textContent;

async function openDraft() {
  fireEvent.click(await screen.findByRole("button", { name: "+ Draft lease" }));
  return screen.findByRole("dialog", { name: "Draft lease" });
}

async function fillDraft(rent: string) {
  await openDraft();
  const form = await screen.findByRole("form", { name: "Draft lease" });
  fireEvent.change(within(form).getByLabelText("Unit"), { target: { value: "11" } });
  chooseTenant(form, "Omer Cohen");
  type(within(form).getByLabelText("Start date"), "2030-06-01");
  type(within(form).getByLabelText("End date"), "2031-05-31");
  type(within(form).getByLabelText("Monthly rent"), rent);
  type(within(form).getByLabelText("Due day of the month"), "5");
  type(within(form).getByLabelText("Deposit"), "9000");
  await within(form).findByText(/billing begins on 1 Jun 2030/);
  return form;
}

const MARCH_TERM: DraftTermSuggestionDto = {
  ...FUTURE_TERM,
  endSixMonths: "2030-09-14",
  endOneYear: "2031-03-14",
  endTwoYears: "2032-03-14",
  dueDayDefault: 15,
};

const valueOf = (form: HTMLElement, label: string) => (within(form).getByLabelText(label) as HTMLInputElement).value;

/** Answers suggest_draft_term only when the test settles that start's request. */
function heldSuggestions() {
  const waiting = new Map<string, (term: DraftTermSuggestionDto) => void>();
  const answer: Answer = (args) =>
    new Promise((resolve) => waiting.set((args as { start: string }).start, resolve));
  const settle = (start: string, term: DraftTermSuggestionDto) => act(async () => waiting.get(start)!(term));
  return { answer, settle };
}

test("lists each lease with its unit, tenants, Rust-given status and a holdover badge", async () => {
  renderLeases([
    [
      lease({ id: 4, displayStatus: "Active", isHoldover: true }),
      lease({ id: 5, unitId: 11, tenantIds: [1, 2], displayStatus: "Cancelled" }),
    ],
  ]);

  const four = await leaseRow(4);
  expect(unitHeading(four)).toBe("A");
  expect(within(four).getByText("Invented St 1, Haifa, IL")).not.toBeNull();
  expect(within(four).getByText("Holdover").className).toBe("pill pill-holdover");
  expect(within(four).queryByText("Active")).toBeNull();
  expect(within(four).getByText("Dana Levi")).not.toBeNull();
  expect(within(four).getByText("1 Jun 2026 – 31 May 2027")).not.toBeNull();
  expect(within(four).getByText("4500.50 ILS")).not.toBeNull();

  const five = await leaseRow(5);
  expect(unitHeading(five)).toBe("B");
  expect(within(five).getByText("Invented St 1, Haifa, IL")).not.toBeNull();
  expect(within(five).getByText("Cancelled")).not.toBeNull();
  expect(within(five).getByText("Dana Levi")).not.toBeNull();
  expect(within(five).getByText("Omer Cohen")).not.toBeNull();
  expect(within(five).getByText("4500.50 ILS")).not.toBeNull();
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
  const unit = within(form).getByLabelText("Unit");
  expect(within(unit).getAllByRole("option").map((option) => option.textContent)).toEqual(["Choose a unit", "A", "B"]);
  expect(within(unit).getByRole("group", { name: "Invented St 1, Haifa, IL" })).not.toBeNull();

  fireEvent.focus(within(form).getByLabelText("Find a tenant"));
  const matches = within(form).getByRole("list", { name: "Matching tenants" });
  expect(within(matches).getAllByRole("button")).toHaveLength(2);
  expect(within(matches).getByRole("button", { name: "Dana Levi" })).not.toBeNull();
  expect(within(matches).getByRole("button", { name: "Omer Cohen" })).not.toBeNull();
});

test("the tenant search narrows by name, adds on Enter, and a chosen tenant can be removed", async () => {
  renderLeases([[]]);
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  const search = within(form).getByLabelText("Find a tenant");
  fireEvent.focus(search);
  type(search, "oMe");
  const matches = within(form).getByRole("list", { name: "Matching tenants" });
  expect(within(matches).getAllByRole("button")).toHaveLength(1);
  expect(within(matches).getByRole("button", { name: "Omer Cohen" })).not.toBeNull();

  fireEvent.keyDown(search, { key: "Enter" });
  const chosen = within(form).getByRole("list", { name: "Chosen tenants" });
  expect(within(chosen).getByText("Omer Cohen")).not.toBeNull();
  expect((search as HTMLInputElement).value).toBe("");

  fireEvent.click(within(chosen).getByRole("button", { name: "Remove Omer Cohen" }));
  expect(within(form).queryByRole("list", { name: "Chosen tenants" })).toBeNull();
});

test("a start date fills in a one-year end and the due day; the shortcuts change the term", async () => {
  const call = renderLeases([[]], { suggest_draft_term: suggestByStart({ "2030-03-15": MARCH_TERM }) });
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Start date"), "2030-03-15");

  expect(await within(form).findByText(/Starts in the future: billing begins on 15 Mar 2030/)).not.toBeNull();
  expect(valueOf(form, "End date")).toBe("2031-03-14");
  expect(valueOf(form, "Due day of the month")).toBe("15");
  for (const [shortcut, end] of [
    ["2 years", "2032-03-14"],
    ["6 months", "2030-09-14"],
    ["1 year", "2031-03-14"],
  ]) {
    fireEvent.click(within(form).getByRole("button", { name: shortcut }));
    expect(valueOf(form, "End date")).toBe(end);
  }
  expect(within(form).queryByText("Before Rentbook")).toBeNull();
  expect(callsOf(call, "suggest_draft_term")).toHaveLength(1);
});

test("a lease Rust says starts today is worded so", async () => {
  renderLeases([[]], { suggest_draft_term: suggestByStart({ "2030-03-15": { ...MARCH_TERM, startsToday: true } }) });
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Start date"), "2030-03-15");

  expect(await within(form).findByText(/Starts today: billing begins on 15 Mar 2030/)).not.toBeNull();
});

test("a slow answer for an earlier start does not overwrite the newer start's", async () => {
  const { answer, settle } = heldSuggestions();
  renderLeases([[]], { suggest_draft_term: answer });
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Start date"), "2030-03-15");
  type(within(form).getByLabelText("Start date"), "2030-06-01");

  await settle("2030-06-01", FUTURE_TERM);
  await settle("2030-03-15", MARCH_TERM);
  expect(valueOf(form, "End date")).toBe("2031-05-31");
  expect(valueOf(form, "Due day of the month")).toBe("1");
});

test("an end and a due day typed before the answer arrives are kept", async () => {
  const { answer, settle } = heldSuggestions();
  renderLeases([[]], { suggest_draft_term: answer });
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Start date"), "2030-03-15");
  type(within(form).getByLabelText("End date"), "2030-12-31");
  type(within(form).getByLabelText("Due day of the month"), "7");

  await settle("2030-03-15", MARCH_TERM);
  expect(within(form).getByText(/billing begins on 15 Mar 2030/)).not.toBeNull();
  expect(valueOf(form, "End date")).toBe("2030-12-31");
  expect(valueOf(form, "Due day of the month")).toBe("7");
});

test("clearing the start asks nothing and ignores the answer still on its way", async () => {
  const { answer, settle } = heldSuggestions();
  const call = renderLeases([[]], { suggest_draft_term: answer });
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Start date"), "2030-03-15");
  type(within(form).getByLabelText("Start date"), "");

  await settle("2030-03-15", MARCH_TERM);
  expect(callsOf(call, "suggest_draft_term")).toHaveLength(1);
  expect(valueOf(form, "End date")).toBe("");
  expect(within(form).queryByText(/billing begins/)).toBeNull();
});

test("a draft is not sent while the dates for a changed start are still on their way", async () => {
  const { answer, settle } = heldSuggestions();
  let asked = 0;
  const call = renderLeases([[]], {
    suggest_draft_term: (args) => (asked++ === 0 ? Promise.resolve(FUTURE_TERM) : answer(args)),
    draft_lease: () => Promise.resolve(1),
  });
  const form = await fillDraft("4500");
  type(within(form).getByLabelText("Start date"), "2024-06-01");
  expect(within(form).queryByText(/billing begins/)).toBeNull();
  fireEvent.click(within(form).getByRole("button", { name: "Save draft" }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/still working out the dates/);
  expect(callsOf(call, "draft_lease")).toHaveLength(0);

  await settle("2024-06-01", { ...FUTURE_TERM, startedAlready: true, trackingStartDefault: "2026-05-01" });
  fireEvent.click(within(form).getByRole("button", { name: "Save draft" }));
  await vi.waitFor(() => expect(callsOf(call, "draft_lease")).toHaveLength(1));
  expect(callsOf(call, "draft_lease")[0][1]).toMatchObject({
    terms: { trackingStart: "2026-05-01", openingBalance: 0 },
  });
});

test("when the dates cannot be worked out the form says so, shows nothing about today and sends nothing", async () => {
  const call = renderLeases([[]], {
    suggest_draft_term: (args) =>
      (args as { start: string }).start === "2030-06-01"
        ? Promise.resolve(FUTURE_TERM)
        : Promise.reject({ kind: "Internal", message: "raw text from Rust" }),
    draft_lease: () => Promise.resolve(1),
  });
  const form = await fillDraft("4500");
  type(within(form).getByLabelText("Start date"), "2024-06-01");

  const message = await within(form).findByText(/could not work out the dates/);
  expect(message.textContent).not.toMatch(/raw text/);
  expect(within(form).queryByText("Before Rentbook")).toBeNull();
  expect(within(form).queryByText(/Starts (today|in the future)/)).toBeNull();
  fireEvent.click(within(form).getByRole("button", { name: "Save draft" }));

  expect((await screen.findByRole("alert")).textContent).toMatch(/could not work out the dates/);
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
});

test("Try again asks for the same start once more and keeps what was typed", async () => {
  let asked = 0;
  const call = renderLeases([[]], {
    suggest_draft_term: () => (asked++ === 0 ? Promise.reject(new Error("refused")) : Promise.resolve(MARCH_TERM)),
  });
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Monthly rent"), "4500");
  type(within(form).getByLabelText("Start date"), "2030-03-15");
  fireEvent.click(await within(form).findByRole("button", { name: "Try again" }));

  expect(await within(form).findByText(/billing begins on 15 Mar 2030/)).not.toBeNull();
  expect(callsOf(call, "suggest_draft_term").map(([, args]) => args)).toEqual([
    { start: "2030-03-15" },
    { start: "2030-03-15" },
  ]);
  expect(valueOf(form, "End date")).toBe("2031-03-14");
  expect(valueOf(form, "Monthly rent")).toBe("4500");
  expect(within(form).queryByRole("button", { name: "Try again" })).toBeNull();
});

test("the deposit shortcuts multiply the typed rent", async () => {
  renderLeases([[]]);
  const form = within(await openDraft()).getByRole("form", { name: "Draft lease" });
  type(within(form).getByLabelText("Monthly rent"), "4500");
  fireEvent.click(within(form).getByRole("button", { name: "2× rent" }));

  expect((within(form).getByLabelText("Deposit") as HTMLInputElement).value).toBe("9000.00");
});

test("drafting sends typed amounts as integer minor units and shows the refreshed list", async () => {
  const call = renderLeases([[], [lease({ id: 1, unitId: 11, tenantIds: [2] })]], {
    draft_lease: () => Promise.resolve(1),
  });
  const form = await fillDraft("4500.50");
  fireEvent.submit(form);

  const row = await leaseRow(1);
  expect(unitHeading(row)).toBe("B");
  expect(within(row).getByText("Invented St 1, Haifa, IL")).not.toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(call).toHaveBeenCalledWith("draft_lease", {
    terms: {
      unitId: 11,
      tenantIds: [2],
      start: "2030-06-01",
      end: "2031-05-31",
      rent: 450050,
      dueDay: 5,
      deposit: 900000,
    },
  });
});

test("a typed notice period is sent as a whole number of days with the draft", async () => {
  const call = renderLeases([[], [lease({ id: 1 })]], { draft_lease: () => Promise.resolve(1) });
  const form = await fillDraft("4500");
  type(within(form).getByLabelText("Notice period (days)"), "60");
  expect(within(form).queryByText(/Notice Deadline/)).toBeNull();
  fireEvent.submit(form);

  await vi.waitFor(() => expect(callsOf(call, "draft_lease")).toHaveLength(1));
  const { terms } = callsOf(call, "draft_lease")[0][1] as { terms: Record<string, unknown> };
  expect(terms.noticeDays).toBe(60);
});

test("a notice period that is not a whole number is refused inside the draft panel", async () => {
  const call = renderLeases([[]]);
  const form = await fillDraft("4500");
  type(within(form).getByLabelText("Notice period (days)"), "6 weeks");
  fireEvent.submit(form);

  expect(within(screen.getByRole("dialog")).getByRole("alert").textContent).toBe(
    "Enter the notice period as a whole number of days, such as 60.",
  );
  expect(callsOf(call, "draft_lease")).toHaveLength(0);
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

  for (const [id, canSign, canCancel] of [
    [1, true, false],
    [2, false, true],
    [3, false, false],
    [4, false, false],
  ] as const) {
    const detail = await leaseRow(id);
    expect(within(detail).queryByRole("button", { name: `Sign lease ${id}` }) !== null).toBe(canSign);
    expect(within(detail).queryByRole("button", { name: `Cancel lease ${id}` }) !== null).toBe(canCancel);
    expect(within(detail).queryByRole("button", { name: /delete|remove/i })).toBeNull();
  }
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

test("Discard shows on every Draft lease, renewals included, and on no other status", async () => {
  renderLeases([[...EVERY_STATUS, ...RENEWAL_PENDING]]);

  const discardable: number[] = [];
  for (const { id } of [...EVERY_STATUS, ...RENEWAL_PENDING]) {
    const detail = await leaseRow(id);
    if (within(detail).queryByRole("button", { name: `Discard lease ${id}` })) discardable.push(id);
  }
  expect(discardable).toEqual([1, 9]);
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
  expect(unitHeading(await leaseRow(7))).toBe("B");
});

test("discarding a renewal draft brings back Renew on the lease it renewed", async () => {
  const call = renderLeases([RENEWAL_PENDING, [lease({ id: 8, displayStatus: "Active" })]]);
  const predecessor = await leaseRow(8);
  expect(within(predecessor).getByText("Renewal pending")).not.toBeNull();
  expect(within(predecessor).queryByRole("button", { name: "Renew lease 8" })).toBeNull();
  const listedBefore = callsOf(call, "list_leases").length;

  fireEvent.click(within(await leaseRow(9)).getByRole("button", { name: "Discard lease 9" }));
  const form = screen.getByRole("form", { name: "Discard lease 9" });
  type(within(form).getByLabelText(/to discard this draft/), "discard lease 9");
  fireEvent.submit(form);

  expect(await screen.findByRole("button", { name: "Renew lease 8" })).not.toBeNull();
  expect(within(await leaseRow(8)).queryByText("Renewal pending")).toBeNull();
  expect(screen.queryByRole("button", { name: "Lease 9" })).toBeNull();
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

const shownLeaseIds = listedLeaseIds;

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
  const listedBefore = callsOf(call, "list_leases").length;

  fireEvent.click(chip(name === "All" ? "Draft" : "All"));
  fireEvent.click(chip(name));

  expect(shownLeaseIds()).toEqual(expected);
  for (const other of ["All", "Active", "Signed", "Draft", "Ended"]) {
    expect(chip(other).getAttribute("aria-pressed")).toBe(other === name ? "true" : "false");
  }
  expect(callsOf(call, "list_leases")).toHaveLength(listedBefore);
});

test("a chip that matches no lease says so instead of an empty list", async () => {
  renderLeases([[lease({ id: 1, displayStatus: "Draft" })]]);
  await leaseRow(1);

  fireEvent.click(chip("Ended"));

  expect(screen.queryByRole("list", { name: "Leases" })).toBeNull();
  expect(screen.getByText("No leases match this filter.")).not.toBeNull();
});

test("under the Signed chip the cancel confirmation opens on its lease and still cancels", async () => {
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

test("the notice period and Notice Deadline shown are the ones Rust sent, not worked out from the term", async () => {
  renderLeases([[lease({ id: 4, end: "2027-05-31", noticeDays: 30, noticeDeadline: "2027-02-14" })]]);
  const detail = await leaseRow(4);

  expect(within(detail).getByText("30 days")).not.toBeNull();
  expect(within(detail).getByText("Notice Deadline: 14 Feb 2027")).not.toBeNull();
});

test("a lease without a notice period shows no notice period", async () => {
  renderLeases([[lease({ id: 4 })]]);
  const detail = await leaseRow(4);

  expect(within(detail).queryByText("Notice period")).toBeNull();
  expect(within(detail).queryByText(/Notice Deadline/)).toBeNull();
});

test("the term remaining shown is the one Rust sent, worded", async () => {
  renderLeases([[lease({ id: 4, displayStatus: "Active", termRemaining: { kind: "monthsLeft", months: 3 } })]]);
  const detail = await leaseRow(4);

  expect(within(detail).getByText("3 months left")).not.toBeNull();
});

test("a lease Rust sends no term remaining for shows none", async () => {
  renderLeases([[lease({ id: 4, displayStatus: "Ended", termRemaining: null })]]);
  const detail = await leaseRow(4);

  expect(within(detail).queryByText(/left|starts|term over|ends this month/)).toBeNull();
});

test.each([
  ["an active lease", false],
  ["a holdover", true],
] as const)("%s Rust flags as ending soon shows Ending soon in the list and in its detail", async (_name, isHoldover) => {
  renderLeases([[lease({ id: 4, displayStatus: "Active", isHoldover, endingSoon: true })]]);
  const detail = await leaseRow(4);

  const listItem = within(screen.getByRole("list", { name: "Leases" })).getByRole("button", { name: "Lease 4" });
  expect(within(listItem).getByText("Ending soon").className).toBe("pill pill-ending-soon");
  expect(within(detail).getByText("Ending soon").className).toBe("pill pill-ending-soon");
});

test("a lease Rust does not flag shows no Ending soon, even when its term is nearly over", async () => {
  renderLeases([[lease({ id: 4, displayStatus: "Active", isHoldover: true, end: "2026-01-01", endingSoon: false })]]);
  await leaseRow(4);

  expect(screen.queryByText("Ending soon")).toBeNull();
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

test("the Documents tab shows the selected lease's documents", async () => {
  const call = renderLeases([[lease({ id: 6, displayStatus: "Draft" }), lease({ id: 7, displayStatus: "Active" })]], {
    list_documents: () => Promise.resolve([]),
  });

  const draft = await leaseRow(6);
  fireEvent.click(within(draft).getByRole("tab", { name: "Documents" }));
  const panel = within(draft).getByRole("tabpanel", { name: "Documents" });
  expect(await within(panel).findByText("No documents yet.")).not.toBeNull();
  expect(callsOf(call, "list_documents")).toEqual([["list_documents", { kind: "lease", entityId: 6 }]]);
});

test("the typed discard confirmation replaces the lease's actions but keeps its records", async () => {
  renderLeases([[lease({ id: 6, displayStatus: "Draft" })]]);
  const draft = await leaseRow(6);

  fireEvent.click(within(draft).getByRole("button", { name: "Discard lease 6" }));
  expect(within(draft).queryByRole("button", { name: "Change rent for lease 6" })).toBeNull();
  expect(within(draft).queryByText("Next step")).toBeNull();
  expect(within(draft).getByRole("tab", { name: "Documents" })).not.toBeNull();

  fireEvent.click(within(draft).getByRole("button", { name: "Keep draft" }));
  expect(within(draft).getByRole("button", { name: "Change rent for lease 6" })).not.toBeNull();
  expect(within(draft).getByText("Next step")).not.toBeNull();
});

test("a lease's next step explains itself: sign a draft, set tracking start before anything else", async () => {
  renderLeases([
    [lease({ id: 1, displayStatus: "Draft" }), lease({ id: 2, displayStatus: "Draft", needsTrackingStart: true })],
  ]);

  const plain = await leaseRow(1);
  expect(within(plain).getByText(/is a draft/)).not.toBeNull();
  expect(within(plain).getByRole("button", { name: "Sign lease 1" }).textContent).toBe("Sign lease");

  const held = await leaseRow(2);
  expect(within(held).getByText(/starts tracking this lease/)).not.toBeNull();
  expect(within(held).getByRole("button", { name: "Set tracking start for lease 2" })).not.toBeNull();
  expect(within(held).getByRole("button", { name: "Sign lease 2" }).textContent).toBe("Sign");
});

const listButton = (id: number) => screen.getByRole("button", { name: `Lease ${id}` });

test("arriving with a lease id selects that lease under All and opens no panel", async () => {
  renderLeases([EVERY_STATUS], {}, 4);

  expect(await screen.findByRole("article", { name: "Lease 4" })).not.toBeNull();
  expect(listButton(4).getAttribute("aria-pressed")).toBe("true");
  expect(listButton(1).getAttribute("aria-pressed")).toBe("false");
  expect(chip("All").getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("dialog")).toBeNull();

  fireEvent.click(listButton(2));
  expect(await screen.findByRole("article", { name: "Lease 2" })).not.toBeNull();
  expect(listButton(4).getAttribute("aria-pressed")).toBe("false");
});

test("arriving with a lease id that no longer exists selects the first lease without an error", async () => {
  renderLeases([EVERY_STATUS], {}, 99);

  expect(await screen.findByRole("article", { name: "Lease 1" })).not.toBeNull();
  expect(listButton(1).getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("+ Draft lease still opens the draft panel after arriving with a lease id", async () => {
  renderLeases([EVERY_STATUS], {}, 4);
  await screen.findByRole("article", { name: "Lease 4" });

  expect(await openDraft()).not.toBeNull();
});
