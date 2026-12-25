import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseDisplayStatus, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall, openLease } from "./leaseFixture";

afterEach(cleanup);

const ACTIVE = lease({ id: 7, displayStatus: "Active" });

function renderLeases(rows: LeaseRowDto[], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall([rows], answers);
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  return call;
}

async function openForm() {
  fireEvent.click(await screen.findByRole("button", { name: "Add adjustment for lease 7" }));
  return screen.getByRole("dialog", { name: "Add adjustment" });
}

const owes = (dialog: HTMLElement, choice: "more" | "less") =>
  within(dialog).getByRole<HTMLInputElement>("radio", { name: new RegExp(`^Tenant owes ${choice}`) });
const field = (dialog: HTMLElement, label: "Amount" | "Date" | "Note") =>
  within(dialog).getByLabelText<HTMLInputElement>(label);

interface Typed {
  choice?: "more" | "less";
  amount?: string;
  date?: string;
  note?: string;
}

const TYPED = { choice: "more", amount: "120.50", date: "2026-11-03", note: "Key replaced twice" } as const;

function fill(dialog: HTMLElement, { choice, amount = "", date = "", note = "" }: Typed) {
  if (choice) fireEvent.click(owes(dialog, choice));
  fireEvent.change(field(dialog, "Amount"), { target: { value: amount } });
  fireEvent.change(field(dialog, "Date"), { target: { value: date } });
  fireEvent.change(field(dialog, "Note"), { target: { value: note } });
}

const save = (dialog: HTMLElement) => fireEvent.submit(within(dialog).getByRole("form", { name: "Add adjustment" }));

test("the form opens with no choice made and no date, and explains what the date does", async () => {
  renderLeases([ACTIVE]);
  const dialog = await openForm();

  expect(owes(dialog, "more").checked).toBe(false);
  expect(owes(dialog, "less").checked).toBe(false);
  expect(field(dialog, "Date").value).toBe("");
  expect(
    within(dialog).getByText(
      /When the tenant owes more, the date decides the month it counts toward and when it becomes overdue\. Payments cover older dates first\./,
    ),
  ).toBeTruthy();
});

test.each([
  ["choice", { choice: undefined }, /owes more or owes less/],
  ["amount", { amount: "" }, /amount as a plain number/],
  ["valid amount", { amount: "-5" }, /amount as a plain number/],
  ["date", { date: "" }, /Choose the date/],
  ["note", { note: "" }, /Write a note/],
  ["note other than spaces", { note: "   " }, /Write a note/],
] as const)("without a %s nothing is sent and the panel says what is missing", async (_missing, gap, message) => {
  const call = renderLeases([ACTIVE]);
  const dialog = await openForm();
  fill(dialog, { ...TYPED, ...gap });

  save(dialog);

  expect(within(dialog).getByRole("alert").textContent).toMatch(message);
  expect(callsOf(call, "add_lease_adjustment")).toHaveLength(0);
});

test.each([
  ["more", true],
  ["less", false],
] as const)("owes %s sends owesMore %s with the positive amount, date and note as typed", async (choice, owesMore) => {
  const call = renderLeases([ACTIVE]);
  const dialog = await openForm();
  fill(dialog, { ...TYPED, choice });

  save(dialog);

  await vi.waitFor(() => expect(callsOf(call, "add_lease_adjustment")).toHaveLength(1));
  expect(callsOf(call, "add_lease_adjustment")[0][1]).toEqual({
    leaseId: 7,
    owesMore,
    amount: 12050,
    date: "2026-11-03",
    note: "Key replaced twice",
  });
});

test("a save closes the panel and loads the ledger again, with no preview", async () => {
  const call = renderLeases([ACTIVE]);
  const dialog = await openForm();
  await vi.waitFor(() => expect(callsOf(call, "get_lease_ledger")).toHaveLength(1));
  fill(dialog, TYPED);
  expect(within(dialog).queryByRole("button", { name: /preview/i })).toBeNull();

  save(dialog);

  await vi.waitFor(() => expect(callsOf(call, "get_lease_ledger")).toHaveLength(2));
  expect(screen.queryByRole("dialog", { name: "Add adjustment" })).toBeNull();
  expect(callsOf(call, "preview_payment")).toHaveLength(0);
});

test("a refusal keeps the panel open with everything typed and shows Rust's own message", async () => {
  const message = "the ledger can be changed once the lease has started";
  const call = renderLeases([ACTIVE], {
    add_lease_adjustment: () => Promise.reject({ kind: "LeaseNotBilledYet", message }),
  });
  const dialog = await openForm();
  fill(dialog, { ...TYPED, choice: "less" });

  save(dialog);

  expect((await within(dialog).findByRole("alert")).textContent).toBe(message);
  expect(screen.getByRole("dialog", { name: "Add adjustment" })).toBe(dialog);
  expect(owes(dialog, "less").checked).toBe(true);
  expect(field(dialog, "Amount").value).toBe("120.50");
  expect(field(dialog, "Date").value).toBe("2026-11-03");
  expect(field(dialog, "Note").value).toBe("Key replaced twice");
  expect(callsOf(call, "get_lease_ledger")).toHaveLength(1);
});

test("Save is disabled while the adjustment is being saved, so it is sent once", async () => {
  const call = renderLeases([ACTIVE], { add_lease_adjustment: () => new Promise(() => {}) });
  const dialog = await openForm();
  fill(dialog, TYPED);
  const button = within(dialog).getByRole("button", { name: "Save" });

  fireEvent.click(button);
  fireEvent.click(button);

  expect(button.hasAttribute("disabled")).toBe(true);
  expect(callsOf(call, "add_lease_adjustment")).toHaveLength(1);
});

test.each([
  ["Active", false, true],
  ["Ended", false, true],
  ["Active", true, false],
  ["Ended", true, false],
  ["Draft", false, false],
  ["Signed", false, false],
  ["Cancelled", false, false],
] as const)("a %s lease needing tracking start %s shows Add adjustment: %s", async (status, needsTrackingStart, shown) => {
  renderLeases([lease({ id: 9, displayStatus: status as LeaseDisplayStatus, needsTrackingStart })]);
  const detail = await openLease(9);

  expect(within(detail).queryByRole("button", { name: "Add adjustment for lease 9" }) !== null).toBe(shown);
});
