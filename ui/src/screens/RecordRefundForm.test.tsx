import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall } from "./leaseFixture";

afterEach(cleanup);

const ENDED = lease({ id: 7, displayStatus: "Ended" });
const SETTLEABLE = { currency: "ILS", agreed: 900000, held: 5000, stillToCome: 0, canSettle: true, entries: [] };

async function openRefund(answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall([[ENDED]], { get_lease_deposit: () => Promise.resolve(SETTLEABLE), ...answers });
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  fireEvent.click(await screen.findByRole("button", { name: "Record refund for lease 7" }));
  return { call, dialog: screen.getByRole("dialog", { name: "Record refund" }) };
}

const field = (dialog: HTMLElement, label: string) => within(dialog).getByLabelText(label) as HTMLInputElement;
const type = (dialog: HTMLElement, label: string, value: string) =>
  fireEvent.change(field(dialog, label), { target: { value } });
const save = (dialog: HTMLElement) => fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));

test("nothing is prefilled", async () => {
  const { dialog } = await openRefund();

  expect(field(dialog, "Amount").value).toBe("");
  expect(field(dialog, "Date paid back").value).toBe("");
  expect(field(dialog, "Note (optional)").value).toBe("");
});

const BAD_AMOUNT = "Enter the amount as a plain number such as 4500 or 4500.50.";

test.each([
  ["", "2026-07-03", BAD_AMOUNT],
  ["1,400", "2026-07-03", BAD_AMOUNT],
  ["1400", "", "Choose the date the refund was paid back."],
])("amount %j with date %j is stopped before anything is sent", async (amount, paidOn, message) => {
  const { call, dialog } = await openRefund();
  type(dialog, "Amount", amount);
  type(dialog, "Date paid back", paidOn);

  save(dialog);

  expect(within(dialog).getByRole("alert").textContent).toBe(message);
  expect(callsOf(call, "record_deposit_refund")).toHaveLength(0);
});

test.each([
  ["Bank transfer", "Bank transfer"],
  ["  ", null],
])("a refund with note %j is sent once as typed, then the deposit and Ledger are read again", async (typed, note) => {
  const { call, dialog } = await openRefund();
  const readsBefore = callsOf(call, "get_lease_deposit").length;
  const ledgersBefore = callsOf(call, "get_lease_ledger").length;
  type(dialog, "Amount", "1400.50");
  type(dialog, "Date paid back", "2026-07-03");
  type(dialog, "Note (optional)", typed);

  save(dialog);

  await vi.waitFor(() => expect(callsOf(call, "get_lease_deposit").length).toBeGreaterThan(readsBefore));
  expect(callsOf(call, "get_lease_ledger").length).toBeGreaterThan(ledgersBefore);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(callsOf(call, "record_deposit_refund").map(([, args]) => args)).toEqual([
    { leaseId: 7, amount: 140050, paidOn: "2026-07-03", note },
  ]);
});

test("a refusal shows Rust's message and keeps what was typed", async () => {
  const message = "that is more than the deposit money still held";
  const { call, dialog } = await openRefund({
    record_deposit_refund: () => Promise.reject({ kind: "Domain", message }),
  });
  type(dialog, "Amount", "99999");
  type(dialog, "Date paid back", "1999-01-01");
  type(dialog, "Note (optional)", "Cash");

  save(dialog);

  expect((await within(dialog).findByRole("alert")).textContent).toBe(message);
  expect(callsOf(call, "record_deposit_refund")).toHaveLength(1);
  expect(["Amount", "Date paid back", "Note (optional)"].map((label) => field(dialog, label).value)).toEqual([
    "99999",
    "1999-01-01",
    "Cash",
  ]);
});
