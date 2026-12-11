import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseDisplayStatus, LeaseRowDto, PaymentSplitDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall } from "./leaseFixture";
import { formatMinor } from "./money";

afterEach(cleanup);

const ACTIVE = lease({ id: 7, displayStatus: "Active" });

const SPLIT: PaymentSplitDto = {
  allocations: [
    { chargeId: 31, period: "2026-10", amount: 450050 },
    { chargeId: 32, period: "2026-09", amount: 120000 },
  ],
  credit: 2500,
};

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  return call;
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

async function openRecordPayment(leaseId = 7) {
  fireEvent.click(await screen.findByRole("button", { name: `Record payment for lease ${leaseId}` }));
  return screen.getByRole("dialog", { name: "Record payment" });
}

function fill(dialog: HTMLElement, values: { amount?: string; date?: string; paidBy?: string }) {
  if (values.amount !== undefined) type(within(dialog).getByLabelText("Amount"), values.amount);
  if (values.date !== undefined) type(within(dialog).getByLabelText("Date"), values.date);
  if (values.paidBy !== undefined) type(within(dialog).getByLabelText("Paid by (optional)"), values.paidBy);
}

const previewButton = (dialog: HTMLElement) => within(dialog).getByRole("button", { name: "Preview allocation" });
const save = (dialog: HTMLElement) => fireEvent.submit(within(dialog).getByRole("form", { name: "Record payment" }));
const allocationList = (dialog: HTMLElement) => within(dialog).queryByRole("region", { name: "Payment allocation" });

async function previewed(dialog: HTMLElement) {
  fireEvent.click(previewButton(dialog));
  return within(dialog).findByRole("region", { name: "Payment allocation" });
}

test("the preview asks Rust with minor units and shows the split it returns, in order", async () => {
  const call = renderLeases([[ACTIVE]], { preview_payment: () => Promise.resolve(SPLIT) });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "5725.50", date: "2026-11-03" });

  const list = await previewed(dialog);

  expect(callsOf(call, "preview_payment")[0][1]).toEqual({ leaseId: 7, amount: 572550, date: "2026-11-03" });
  const rows = within(list).getAllByRole("listitem").map((row) => row.textContent);
  expect(rows).toEqual([
    `2026-10${formatMinor(450050, "ILS")}`,
    `2026-09${formatMinor(120000, "ILS")}`,
  ]);
  expect(within(list).getByText("Left as credit").parentElement?.textContent).toBe(
    `Left as credit${formatMinor(2500, "ILS")}`,
  );
});

test("an allocation without a period is shown as the opening balance", async () => {
  renderLeases([[ACTIVE]], {
    preview_payment: () =>
      Promise.resolve({ allocations: [{ chargeId: 1, period: null, amount: 30000 }], credit: 0 }),
  });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "300", date: "2026-11-03" });

  const list = await previewed(dialog);

  expect(within(list).getByRole("listitem").textContent).toBe(`Opening balance${formatMinor(30000, "ILS")}`);
});

test.each([
  ["Amount", { amount: "100" }],
  ["Date", { date: "2026-11-04" }],
  ["Paid by", { paidBy: "Dana Levi" }],
] as const)("editing %s after a preview removes the preview", async (_field, edit) => {
  renderLeases([[ACTIVE]], { preview_payment: () => Promise.resolve(SPLIT) });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "5725.50", date: "2026-11-03" });
  await previewed(dialog);

  fill(dialog, edit);

  expect(allocationList(dialog)).toBeNull();
});

test("a preview that answers after an edit is not shown", async () => {
  let answer: (split: PaymentSplitDto) => void = () => {};
  renderLeases([[ACTIVE]], {
    preview_payment: () => new Promise((resolve) => (answer = resolve as typeof answer)),
  });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "5725.50", date: "2026-11-03" });
  fireEvent.click(previewButton(dialog));
  fill(dialog, { amount: "100" });

  answer(SPLIT);
  await vi.waitFor(() => expect(previewButton(dialog).hasAttribute("disabled")).toBe(false));

  expect(allocationList(dialog)).toBeNull();
});

test("save sends the typed payer, then closes the panel and reloads the leases", async () => {
  const call = renderLeases([[ACTIVE]], { record_payment: () => Promise.resolve(SPLIT) });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "4500", date: "2026-11-03", paidBy: "Dana Levi" });

  save(dialog);

  await vi.waitFor(() => expect(screen.queryByRole("dialog", { name: "Record payment" })).toBeNull());
  expect(callsOf(call, "record_payment")[0][1]).toEqual({
    leaseId: 7,
    amount: 450000,
    date: "2026-11-03",
    paidBy: "Dana Levi",
  });
  expect(callsOf(call, "list_leases")).toHaveLength(2);
});

test("a blank payer is sent as null", async () => {
  const call = renderLeases([[ACTIVE]], { record_payment: () => Promise.resolve(SPLIT) });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "4500", date: "2026-11-03", paidBy: "   " });

  save(dialog);

  await vi.waitFor(() => expect(callsOf(call, "record_payment")).toHaveLength(1));
  expect((callsOf(call, "record_payment")[0][1] as { paidBy: unknown }).paidBy).toBeNull();
});

test.each(["abc", "-5", "1,000", ""])("an amount of '%s' is refused before anything is sent", async (amount) => {
  const call = renderLeases([[ACTIVE]]);
  const dialog = await openRecordPayment();
  fill(dialog, { amount, date: "2026-11-03" });

  fireEvent.click(previewButton(dialog));
  save(dialog);

  expect(within(dialog).getByRole("alert").textContent).toMatch(/amount as a plain number/);
  expect(callsOf(call, "preview_payment")).toHaveLength(0);
  expect(callsOf(call, "record_payment")).toHaveLength(0);
});

const REFUSED = [
  ["LeaseNeedsTrackingStart", /Set the tracking start/],
  ["PaymentBeforeTrackingStart", /before billing for this lease starts/],
  ["NonPositivePayment", /must be more than zero/],
  ["LeaseNotBilledYet", /once the lease has started/],
] as const;

test.each(REFUSED)("a %s refusal of the preview is shown in the panel with no allocation", async (kind, text) => {
  renderLeases([[ACTIVE]], { preview_payment: () => Promise.reject({ kind, message: "raw text from Rust" }) });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "4500", date: "2026-11-03" });

  fireEvent.click(previewButton(dialog));

  const alert = await within(dialog).findByRole("alert");
  expect(alert.textContent).toMatch(text);
  expect(alert.textContent).not.toMatch(/raw text/);
  expect(allocationList(dialog)).toBeNull();
});

test.each(REFUSED)("a %s refusal of the save keeps the panel open with the typed values", async (kind, text) => {
  const call = renderLeases([[ACTIVE]], {
    record_payment: () => Promise.reject({ kind, message: "raw text from Rust" }),
  });
  const dialog = await openRecordPayment();
  fill(dialog, { amount: "4500", date: "2026-11-03", paidBy: "Dana Levi" });

  save(dialog);

  const alert = await within(dialog).findByRole("alert");
  expect(alert.textContent).toMatch(text);
  expect(screen.getByRole("dialog", { name: "Record payment" })).toBe(dialog);
  expect((within(dialog).getByLabelText("Amount") as HTMLInputElement).value).toBe("4500");
  expect((within(dialog).getByLabelText("Date") as HTMLInputElement).value).toBe("2026-11-03");
  expect((within(dialog).getByLabelText("Paid by (optional)") as HTMLInputElement).value).toBe("Dana Levi");
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});

test.each([
  ["Active", false, true],
  ["Ended", false, true],
  ["Active", true, false],
  ["Ended", true, false],
  ["Draft", false, false],
  ["Signed", false, false],
  ["Cancelled", false, false],
] as const)("a %s row needing tracking start %s shows Record payment: %s", async (status, needsTrackingStart, shown) => {
  renderLeases([[lease({ id: 9, displayStatus: status as LeaseDisplayStatus, needsTrackingStart })]]);
  const row = await screen.findByRole("row", { name: "Lease 9" });

  expect(within(row).queryByRole("button", { name: "Record payment for lease 9" }) !== null).toBe(shown);
});
