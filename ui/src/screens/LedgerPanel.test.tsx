import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto, LedgerLineDto, LedgerViewDto } from "../ipc/contract";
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
      entryId: null,
      kind: "OpeningBalance",
      date: "2026-06-01",
      period: null,
      amount: 450000,
      payer: null,
      pending: true,
      reversed: false,
      canUndo: false,
      note: null,
      runningBalance: 999900,
    },
    {
      entryId: 2,
      kind: "Payment",
      date: "2026-06-03",
      period: null,
      amount: -100000,
      payer: "Dana Levi",
      pending: false,
      reversed: false,
      canUndo: true,
      note: null,
      runningBalance: -123400,
    },
    {
      entryId: 3,
      kind: "RentCharge",
      date: "2026-07-01",
      period: "2026-07",
      amount: 450050,
      payer: null,
      pending: false,
      reversed: false,
      canUndo: true,
      note: null,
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

const line = (overrides: Partial<LedgerLineDto>): LedgerLineDto => ({
  entryId: 20,
  kind: "Payment",
  date: "2026-07-05",
  period: null,
  amount: -100000,
  payer: null,
  pending: false,
  reversed: false,
  canUndo: true,
  note: null,
  runningBalance: 111100,
  ...overrides,
});

// The flags deliberately contradict what the kinds suggest: the panel must follow Rust, not the kind.
const MIXED: LedgerViewDto = {
  lines: [
    line({ entryId: 21, kind: "Payment", canUndo: false }),
    line({ entryId: 22, kind: "WriteOff", canUndo: true }),
    line({ entryId: 23, kind: "RentCharge", period: "2026-07", amount: 450050 }),
    line({ entryId: 24, kind: "Adjustment", amount: 5000, note: "Key replaced twice" }),
    line({ entryId: 25, kind: "Payment", amount: -7000, reversed: true, canUndo: false }),
    line({ entryId: 26, kind: "Reversal", amount: 7000, canUndo: false }),
  ],
  closingBalance: 222200,
};

const AFTER_UNDO: LedgerViewDto = {
  lines: [
    line({ entryId: 24, kind: "Adjustment", amount: 5000, reversed: true, canUndo: false }),
    line({ entryId: 27, kind: "Reversal", date: "2026-07-09", amount: -5000, canUndo: false }),
  ],
  closingBalance: 333300,
};

async function openMixed(answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = renderLeases([[ACTIVE]], { get_lease_ledger: () => Promise.resolve(MIXED), ...answers });
  const panel = await openLedger(7);
  await within(panel).findByRole("table", { name: "Ledger lines" });
  return { call, panel };
}

const undoButtons = (panel: HTMLElement) => within(panel).queryAllByRole("button", { name: /^Undo / });
const ADJUSTMENT_UNDO = `Undo adjustment of ${formatMinor(5000, "ILS")} dated 2026-07-05`;
const RENT_UNDO = `Undo rent charge of ${formatMinor(450050, "ILS")} dated 2026-07-05`;

function ask(panel: HTMLElement, name: string) {
  fireEvent.click(within(panel).getByRole("button", { name }));
  return within(panel).getByRole("group", { name: "Confirm undo" });
}

const answerYes = (confirm: HTMLElement) => fireEvent.click(within(confirm).getByRole("button", { name: "Yes" }));

test("Undo is offered exactly where Rust says a line can be undone, whatever its kind", async () => {
  const { panel } = await openMixed();

  expect(bodyRows(panel).map((row) => within(row).queryByRole("button", { name: /^Undo / }) !== null)).toEqual([
    false,
    true,
    true,
    true,
    false,
    false,
  ]);
  expect(undoButtons(panel).map((button) => button.getAttribute("aria-label"))).toEqual([
    `Undo write-off of ${formatMinor(-100000, "ILS")} dated 2026-07-05`,
    RENT_UNDO,
    ADJUSTMENT_UNDO,
  ]);
});

test("only the line Rust marks reversed is shown as undone", async () => {
  const { panel } = await openMixed();

  expect(bodyRows(panel).map((row) => within(row).queryByText("undone") !== null)).toEqual([
    false,
    false,
    false,
    false,
    true,
    false,
  ]);
});

test("a note shows on its own line only", async () => {
  const { panel } = await openMixed();

  const entries = bodyRows(panel).map((row) => within(row).getAllByRole("cell")[0].textContent);
  expect(entries).toEqual([
    "Payment",
    "Write-off",
    "Rent charge",
    "AdjustmentKey replaced twice",
    "Paymentundone",
    "Reversal",
  ]);
  expect(panel.textContent).not.toMatch(/null|undefined/);
});

test("the header, each line and the closing row all span six columns, with the balance fifth", async () => {
  const { panel } = await openMixed();
  const table = within(panel).getByRole<HTMLTableElement>("table", { name: "Ledger lines" });
  const spans = (row: HTMLTableRowElement) => [...row.cells].map((cell) => cell.colSpan);

  expect(within(table).getAllByRole("columnheader")).toHaveLength(6);
  expect([...table.tBodies[0].rows].every((row) => row.cells.length === 6)).toBe(true);
  const closing = table.tFoot!.rows[0];
  expect(spans(closing)).toEqual([4, 1, 1]);
  expect(closing.cells[1].textContent).toBe(formatMinor(222200, "ILS"));
});

test("Undo asks under its line, and Cancel sends nothing", async () => {
  const { call, panel } = await openMixed();

  const confirm = ask(panel, ADJUSTMENT_UNDO);
  expect(within(panel).getAllByRole("group", { name: "Confirm undo" })).toHaveLength(1);
  expect(confirm.closest("tr")?.previousElementSibling?.textContent).toContain("Key replaced twice");
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));

  expect(within(panel).queryByRole("group", { name: "Confirm undo" })).toBeNull();
  expect(within(panel).getByRole("button", { name: ADJUSTMENT_UNDO })).toBeTruthy();
  expect(callsOf(call, "reverse_ledger_entry")).toHaveLength(0);
});

test("the rent charge question names the line and carries its three warnings", async () => {
  const { panel } = await openMixed();

  const text = ask(panel, RENT_UNDO).textContent;

  expect(text).toContain(`rent charge of ${formatMinor(450050, "ILS")} dated 2026-07-05`);
  expect(text).toMatch(/permanent/);
  expect(text).toMatch(/rent will not be charged again automatically/);
  expect(text).toMatch(/an adjustment can add it back/);
  expect(text).toMatch(/covered the charge, including a write-off or deposit money, pays other charges or becomes credit/);
  expect(text).not.toMatch(/delete|remove/i);
});

test.each([
  ["payment", line({ entryId: 31, kind: "Payment" })],
  ["adjustment", line({ entryId: 32, kind: "Adjustment", note: "Typed twice" })],
] as const)("the %s question names the line, says it is permanent and has no rent warning", async (label, only) => {
  const { panel } = await openMixed({
    get_lease_ledger: () => Promise.resolve({ lines: [only], closingBalance: 0 }),
  });
  const name = `${label} of ${formatMinor(only.amount, "ILS")} dated 2026-07-05`;

  const text = ask(panel, `Undo ${name}`).textContent;

  expect(text).toContain(name);
  expect(text).toMatch(/permanent/);
  expect(text).not.toMatch(/charged again|add it back|write-off|deposit|credit|delete|remove/i);
});

test("a slow undo is sent once, ignores Cancel, and keeps the old table until the new lines arrive", async () => {
  let finishUndo: () => void = () => {};
  let finishReload: (view: LedgerViewDto) => void = () => {};
  const loads = [Promise.resolve(MIXED), new Promise<LedgerViewDto>((resolve) => (finishReload = resolve))];
  const { call, panel } = await openMixed({
    get_lease_ledger: () => loads.shift()!,
    reverse_ledger_entry: () => new Promise<void>((resolve) => (finishUndo = resolve)),
  });

  const confirm = ask(panel, ADJUSTMENT_UNDO);
  answerYes(confirm);
  answerYes(confirm);
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));

  expect(callsOf(call, "reverse_ledger_entry")).toEqual([["reverse_ledger_entry", { leaseId: 7, entryId: 24 }]]);
  expect(within(panel).getByRole("group", { name: "Confirm undo" })).toBe(confirm);
  expect(undoButtons(panel)).toHaveLength(2);
  expect(undoButtons(panel).every((button) => button.hasAttribute("disabled"))).toBe(true);

  finishUndo();
  await vi.waitFor(() => expect(callsOf(call, "get_lease_ledger")).toHaveLength(2));
  expect(within(panel).getByText("Key replaced twice")).toBeTruthy();
  expect(within(panel).queryByText("Loading ledger…")).toBeNull();
  expect(within(panel).queryByRole("group", { name: "Confirm undo" })).toBeNull();
  expect(undoButtons(panel).every((button) => button.hasAttribute("disabled"))).toBe(true);

  finishReload(AFTER_UNDO);
  expect(await within(panel).findByText("2026-07-09")).toBeTruthy();
  const [original, reversal] = bodyRows(panel);
  expect(within(original).getByText("undone")).toBeTruthy();
  expect(within(reversal).getByText("Reversal")).toBeTruthy();
  expect(within(panel).getByText(formatMinor(333300, "ILS"))).toBeTruthy();
});

test("a refused undo shows Rust's message, keeps the ledger, and a new attempt clears the message", async () => {
  const replies = [
    () => Promise.reject({ kind: "Domain", message: "this ledger line has already been undone" }),
    () => new Promise(() => {}),
  ];
  const { call, panel } = await openMixed({ reverse_ledger_entry: () => replies.shift()!() });

  const confirm = ask(panel, ADJUSTMENT_UNDO);
  answerYes(confirm);

  expect((await within(panel).findByRole("alert")).textContent).toBe("this ledger line has already been undone");
  expect(bodyRows(panel).length).toBeGreaterThanOrEqual(MIXED.lines.length);
  expect(callsOf(call, "get_lease_ledger")).toHaveLength(1);

  await vi.waitFor(() =>
    expect(within(confirm).getByRole("button", { name: "Yes" }).hasAttribute("disabled")).toBe(false),
  );
  answerYes(confirm);
  expect(within(panel).queryByRole("alert")).toBeNull();
  expect(callsOf(call, "reverse_ledger_entry")).toHaveLength(2);
});

test("when the ledger cannot be loaded after an undo, the message says the undo was saved", async () => {
  const loads = [
    () => Promise.resolve(MIXED),
    () => Promise.reject({ kind: "Storage", message: "the records could not be read" }),
  ];
  const { call, panel } = await openMixed({
    get_lease_ledger: () => loads.shift()!(),
    reverse_ledger_entry: () => Promise.resolve(),
  });

  answerYes(ask(panel, ADJUSTMENT_UNDO));

  expect((await within(panel).findByRole("alert")).textContent).toBe(
    "The line was undone, but the ledger could not be loaded again: the records could not be read",
  );
  expect(within(panel).queryByRole("table")).toBeNull();
  expect(callsOf(call, "reverse_ledger_entry")).toHaveLength(1);
});
