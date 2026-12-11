import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { CommandName, LeaseRowDto, LedgerViewDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall, openLease } from "./leaseFixture";
import { formatMinor } from "./money";

afterEach(cleanup);

const DRAFT = lease({ id: 3, displayStatus: "Draft" });
const SIGNED = lease({ id: 5, displayStatus: "Signed" });
const ACTIVE = lease({ id: 7, displayStatus: "Active" });
const ENDED = lease({ id: 9, displayStatus: "Ended" });

// Running and closing balances are deliberately not sums of the amounts: the panel must show them as given.
const VIEW: LedgerViewDto = {
  lines: [
    {
      kind: "OpeningBalance",
      date: "2026-06-01",
      period: null,
      amount: 450000,
      payer: null,
      pending: true,
      runningBalance: 999900,
    },
    {
      kind: "Payment",
      date: "2026-06-03",
      period: null,
      amount: -100000,
      payer: "Dana Levi",
      pending: false,
      runningBalance: -123400,
    },
    {
      kind: "RentCharge",
      date: "2026-07-01",
      period: "2026-07",
      amount: 450050,
      payer: null,
      pending: false,
      runningBalance: 777700,
    },
  ],
  closingBalance: 555500,
};

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  return call;
}

async function openLedger(leaseId: number) {
  const detail = await openLease(leaseId);
  fireEvent.click(within(detail).getByRole("tab", { name: "Ledger" }));
  return within(detail).getByRole("tabpanel", { name: "Ledger" });
}

const bodyRows = (dialog: HTMLElement) =>
  within(within(dialog).getByRole("table", { name: "Ledger lines" })).getAllByRole("row").slice(1, -1);

test("every lease opens on its Ledger tab, whatever its status", async () => {
  renderLeases([[DRAFT, SIGNED, ACTIVE, ENDED]]);

  for (const { id } of [DRAFT, SIGNED, ACTIVE, ENDED]) {
    const detail = await openLease(id);
    expect(within(detail).getByRole("tab", { name: "Ledger" }).getAttribute("aria-selected")).toBe("true");
  }
});

test("the first lease's ledger loads on its own, and selecting another asks Rust for that lease only", async () => {
  const call = renderLeases([[DRAFT, ACTIVE, ENDED]], { get_lease_ledger: () => Promise.resolve(VIEW) });

  await screen.findByRole("article", { name: "Lease 3" });
  await openLedger(9);

  expect(callsOf(call, "get_lease_ledger")).toEqual([
    ["get_lease_ledger", { leaseId: 3 }],
    ["get_lease_ledger", { leaseId: 9 }],
  ]);
});

test("the panel shows Rust's running and closing balances exactly, without adding anything up", async () => {
  renderLeases([[ACTIVE]], { get_lease_ledger: () => Promise.resolve(VIEW) });
  const dialog = await openLedger(7);
  await within(dialog).findByRole("table", { name: "Ledger lines" });

  const rows = bodyRows(dialog);
  expect(rows).toHaveLength(3);
  VIEW.lines.forEach((line, index) => {
    expect(within(rows[index]).getByText(formatMinor(line.amount, "ILS"))).toBeTruthy();
    expect(within(rows[index]).getByText(formatMinor(line.runningBalance, "ILS"))).toBeTruthy();
  });
  expect(within(rows[1]).getByText("-1234.00 ILS")).toBeTruthy();
  expect(within(dialog).getAllByText(formatMinor(555500, "ILS"))).toHaveLength(1);
  expect(within(dialog).getByRole("rowheader", { name: "Closing balance" })).toBeTruthy();
});

test("the pending opening balance carries a visible pending marker, and other lines do not", async () => {
  renderLeases([[ACTIVE]], { get_lease_ledger: () => Promise.resolve(VIEW) });
  const dialog = await openLedger(7);
  await within(dialog).findByRole("table", { name: "Ledger lines" });

  const [opening, payment, charge] = bodyRows(dialog);
  expect(within(opening).getByText(/pending/i)).toBeTruthy();
  expect(opening.className).toContain("ledger-line-pending");
  expect(payment.textContent).not.toMatch(/pending/i);
  expect(charge.textContent).not.toMatch(/pending/i);
});

test("a line with no period shows a blank period and dates are shown as returned", async () => {
  renderLeases([[ACTIVE]], { get_lease_ledger: () => Promise.resolve(VIEW) });
  const dialog = await openLedger(7);
  await within(dialog).findByRole("table", { name: "Ledger lines" });

  const [opening, , charge] = bodyRows(dialog);
  const openingCells = within(opening).getAllByRole("cell");
  expect(openingCells[0].textContent).toContain("Opening balance");
  expect(openingCells[1].textContent).toBe("2026-06-01");
  expect(openingCells[2].textContent).toBe("");
  expect(within(charge).getAllByRole("cell")[2].textContent).toBe("2026-07");
  expect(dialog.textContent).not.toMatch(/null|undefined/);
});

test("an empty ledger shows the empty-state message and the closing balance", async () => {
  renderLeases([[DRAFT]], { get_lease_ledger: () => Promise.resolve({ lines: [], closingBalance: 0 }) });
  const dialog = await openLedger(3);

  expect(await within(dialog).findByText("No ledger entries yet.")).toBeTruthy();
  expect(within(dialog).queryByRole("table")).toBeNull();
  expect(within(dialog).getByText(formatMinor(0, "ILS"))).toBeTruthy();
});

test("a loading state shows until the ledger arrives, never the empty-state message", async () => {
  let resolve: (view: LedgerViewDto) => void = () => {};
  renderLeases([[ACTIVE]], {
    get_lease_ledger: () => new Promise((settle) => (resolve = settle)),
  });
  const dialog = await openLedger(7);

  expect(within(dialog).getByText("Loading ledger…")).toBeTruthy();
  expect(within(dialog).queryByText("No ledger entries yet.")).toBeNull();

  resolve({ lines: [], closingBalance: 0 });
  expect(await within(dialog).findByText("No ledger entries yet.")).toBeTruthy();
  expect(within(dialog).queryByText("Loading ledger…")).toBeNull();
});

test("a refused ledger shows the refusal in the ledger tab and no table", async () => {
  renderLeases([[ACTIVE]], {
    get_lease_ledger: () => Promise.reject({ kind: "Domain", message: "that lease is not on record" }),
  });
  const dialog = await openLedger(7);

  expect((await within(dialog).findByRole("alert")).textContent).toBe("that lease is not on record");
  expect(within(dialog).queryByRole("table")).toBeNull();
  expect(within(dialog).queryByText("Loading ledger…")).toBeNull();
});

test("opening another lease's ledger loads that lease", async () => {
  const call = renderLeases([[ACTIVE, ENDED]], { get_lease_ledger: () => Promise.resolve(VIEW) });

  await openLedger(7);
  await openLedger(9);

  expect(callsOf(call, "get_lease_ledger").map(([, args]) => args)).toEqual([{ leaseId: 7 }, { leaseId: 9 }]);
});
