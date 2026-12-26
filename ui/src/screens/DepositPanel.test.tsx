import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type {
  CommandName,
  DepositEntryDto,
  DepositViewDto,
  LeaseDisplayStatus,
  LeaseRowDto,
  LedgerLineDto,
  LedgerViewDto,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { DepositPanel } from "./DepositPanel";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall, openLease } from "./leaseFixture";
import { formatMinor } from "./money";

afterEach(cleanup);

const HOLD = {
  kind: "Hold",
  deductionKind: null,
  note: null,
  evidence: [],
  reversed: false,
  canUndo: true,
  reverses: null,
} satisfies Partial<DepositEntryDto>;

const VIEW: DepositViewDto = {
  currency: "ILS",
  agreed: 900000,
  held: 300000,
  stillToCome: 123400,
  canSettle: false,
  entries: [
    { ...HOLD, id: 1, amount: 200000, date: "2026-06-02", reversed: true, canUndo: false },
    { ...HOLD, id: 2, kind: "HoldReversal", amount: null, date: "2026-06-03", canUndo: false, reverses: 1 },
    { ...HOLD, id: 3, amount: 300000, date: "2026-06-05" },
  ],
};

function depositCall(reverse: () => Promise<unknown> = () => Promise.resolve(VIEW), view: DepositViewDto = VIEW) {
  return vi.fn<(command: CommandName, args?: unknown) => Promise<unknown>>((command) => {
    if (command === "get_lease_deposit") return Promise.resolve(view);
    if (command === "reverse_deposit_hold" || command === "reverse_deposit_settlement") return reverse();
    return Promise.reject(new Error(`${command} is not expected here`));
  });
}

const callsTo = (call: ReturnType<typeof depositCall>, name: CommandName) =>
  call.mock.calls.filter(([command]) => command === name);

function renderPanel(call: ReturnType<typeof depositCall>, onUndone: () => void = () => {}) {
  render(
    <DepositPanel
      call={call as unknown as Call}
      leaseId={7}
      canRecord={true}
      busy={false}
      onRecord={() => {}}
      onDeduct={() => {}}
      onRefund={() => {}}
      onUndone={onUndone}
    />,
  );
  return screen.findByRole("table", { name: "Deposit entries" });
}

const totalOf = (label: string) => screen.getByText(label).nextElementSibling?.textContent;

test("shows the agreed, held and still-to-come amounts exactly as Rust returns them", async () => {
  await renderPanel(depositCall());

  expect(totalOf("Agreed deposit")).toBe(formatMinor(900000, "ILS"));
  expect(totalOf("Held")).toBe(formatMinor(300000, "ILS"));
  expect(totalOf("Still to come")).toBe(formatMinor(123400, "ILS"));
  expect(screen.queryByText(formatMinor(600000, "ILS"))).toBeNull();
});

test("lists every Hold and reversal with its date, keeping an undone Hold listed and marked", async () => {
  const table = await renderPanel(depositCall());
  const rows = within(table)
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("cell").slice(0, 3).map((cell) => cell.textContent));

  expect(rows).toEqual([
    ["Holdundone", "2 Jun 2026", formatMinor(200000, "ILS")],
    ["Hold reversal", "3 Jun 2026", ""],
    ["Hold", "5 Jun 2026", formatMinor(300000, "ILS")],
  ]);
});

test("offers Undo only on a Hold that is not undone yet", async () => {
  const table = await renderPanel(depositCall());

  const undoButtons = within(table).getAllByRole("button", { name: /^Undo hold/ });
  expect(undoButtons).toHaveLength(1);
  expect(undoButtons[0].getAttribute("aria-label")).toBe(`Undo hold of ${formatMinor(300000, "ILS")} received 5 Jun 2026`);
});

test("Undo asks Yes / Cancel in the page, and Cancel sends nothing", async () => {
  const call = depositCall();
  const table = await renderPanel(call);

  fireEvent.click(within(table).getByRole("button", { name: /^Undo hold/ }));
  const confirm = within(table).getByRole("group", { name: "Confirm undo" });
  expect(confirm.textContent).toBe(
    `Undo the hold of ${formatMinor(300000, "ILS")} received 5 Jun 2026? It stays listed as undone.YesCancel`,
  );
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));

  expect(within(table).queryByRole("group", { name: "Confirm undo" })).toBeNull();
  expect(callsTo(call, "reverse_deposit_hold")).toHaveLength(0);
});

test("Yes reverses that Hold once and reads the deposit again", async () => {
  const call = depositCall();
  const table = await renderPanel(call);

  fireEvent.click(within(table).getByRole("button", { name: /^Undo hold/ }));
  fireEvent.click(within(table).getByRole("button", { name: "Yes" }));

  await vi.waitFor(() => expect(callsTo(call, "get_lease_deposit")).toHaveLength(2));
  expect(callsTo(call, "reverse_deposit_hold")).toEqual([["reverse_deposit_hold", { leaseId: 7, entryId: 3 }]]);
  expect(callsTo(call, "get_lease_deposit")[1][1]).toEqual({ leaseId: 7 });
});

test("Yes is disabled while the undo is being sent, so it cannot be sent twice", async () => {
  let finish: (view: DepositViewDto) => void = () => {};
  const call = depositCall(() => new Promise<DepositViewDto>((resolve) => (finish = resolve)));
  const table = await renderPanel(call);

  fireEvent.click(within(table).getByRole("button", { name: /^Undo hold/ }));
  const yes = within(table).getByRole("button", { name: "Yes" });
  fireEvent.click(yes);
  fireEvent.click(yes);

  expect(yes).toHaveProperty("disabled", true);
  expect(callsTo(call, "reverse_deposit_hold")).toHaveLength(1);
  finish(VIEW);
  await vi.waitFor(() => expect(callsTo(call, "get_lease_deposit")).toHaveLength(2));
});

test("a refused undo shows Rust's message in the panel", async () => {
  const refusal = { kind: "Domain", message: "this deposit has already been undone" };
  const onUndone = vi.fn();
  const call = depositCall(() => Promise.reject(refusal));
  const table = await renderPanel(call, onUndone);

  fireEvent.click(within(table).getByRole("button", { name: /^Undo hold/ }));
  fireEvent.click(within(table).getByRole("button", { name: "Yes" }));

  expect((await screen.findByRole("alert")).textContent).toBe("this deposit has already been undone");
  expect(callsTo(call, "get_lease_deposit")).toHaveLength(1);
  expect(onUndone).not.toHaveBeenCalled();
  expect(within(table).getAllByText("undone")).toHaveLength(1);
});

const STATUSES: LeaseDisplayStatus[] = ["Draft", "Signed", "Active", "Ended", "Cancelled"];

test.each(STATUSES)("Record deposit received on a %s lease is offered unless it is a Draft", async (status) => {
  const row: LeaseRowDto = lease({ id: 7, displayStatus: status });
  render(<LeasesScreen call={fakeCall([[row]]) as unknown as Call} callRaw={noRawCall} />);
  const detail = await openLease(7);
  await within(detail).findByRole("region", { name: "Deposit" });

  const button = within(detail).queryByRole("button", { name: "Record deposit received for lease 7" });
  expect(button === null).toBe(status === "Draft");
});

const DEDUCTION = { ...HOLD, kind: "Deduction", date: "2026-07-01" } satisfies Partial<DepositEntryDto>;

const SETTLED: DepositViewDto = {
  ...VIEW,
  canSettle: true,
  entries: [
    { ...HOLD, id: 1, amount: 900000, date: "2026-06-02", canUndo: false },
    { ...DEDUCTION, id: 4, deductionKind: "UnpaidRent", amount: 110000 },
    {
      ...DEDUCTION,
      id: 5,
      deductionKind: "Damage",
      amount: 120000,
      note: "Broken window",
      evidence: [
        { id: 31, name: "window.jpg" },
        { id: 17, name: "glazier.pdf" },
      ],
    },
    { ...DEDUCTION, id: 6, deductionKind: "Cleaning", amount: 130000, reversed: true, canUndo: false },
    { ...HOLD, id: 7, kind: "DeductionReversal", amount: null, date: "2026-07-02", canUndo: false, reverses: 6 },
    { ...HOLD, id: 8, kind: "Refund", amount: 140000, date: "2026-07-03", note: "Bank transfer" },
    { ...HOLD, id: 9, kind: "Refund", amount: 150000, date: "2026-07-04", reversed: true, canUndo: false },
    { ...HOLD, id: 10, kind: "RefundReversal", amount: null, date: "2026-07-05", canUndo: false, reverses: 9 },
  ],
};

const ils = (minor: number) => formatMinor(minor, "ILS");
const UNPAID_RENT_UNDO = `Undo deduction (unpaid rent) of ${ils(110000)} dated 1 Jul 2026`;
const DAMAGE_UNDO = `Undo deduction (damage) of ${ils(120000)} dated 1 Jul 2026`;
const REFUND_UNDO = `Undo refund of ${ils(140000)} paid back 3 Jul 2026`;

test("every kind of record has its own label, with its note and evidence names", async () => {
  const table = await renderPanel(depositCall(undefined, SETTLED));
  const entries = within(table)
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("cell")[0].textContent);

  expect(entries).toEqual([
    "Hold",
    "Deduction: Unpaid rent",
    "Deduction: DamageBroken windowEvidence: window.jpg, glazier.pdf",
    "Deduction: Cleaningundone",
    "Deduction reversal",
    "RefundBank transfer",
    "Refundundone",
    "Refund reversal",
  ]);
});

test("Undo is offered exactly where Rust says so, so a settled Hold has none", async () => {
  const table = await renderPanel(depositCall(undefined, SETTLED));

  const offered = within(table).getAllByRole("button").map((button) => button.getAttribute("aria-label"));
  expect(offered).toEqual([UNPAID_RENT_UNDO, DAMAGE_UNDO, REFUND_UNDO]);
});

test.each([
  [UNPAID_RENT_UNDO, "deduction (unpaid rent) of 1100.00 ILS dated 1 Jul 2026", true],
  [DAMAGE_UNDO, "deduction (damage) of 1200.00 ILS dated 1 Jul 2026", false],
  [REFUND_UNDO, "refund of 1400.00 ILS paid back 3 Jul 2026", false],
])("%s names the record and says what happens to rent", async (button, name, rentReturns) => {
  const table = await renderPanel(depositCall(undefined, SETTLED));

  fireEvent.click(within(table).getByRole("button", { name: button }));

  const text = within(table).getByRole("group", { name: "Confirm undo" }).textContent;
  expect(text).toContain(name);
  expect(text).toContain("It stays listed as undone.");
  expect(text?.includes("The rent it paid becomes unpaid again.")).toBe(rentReturns);
});

test.each([
  [DAMAGE_UNDO, 5],
  [REFUND_UNDO, 8],
])("%s sends the settlement undo once with that record's id", async (button, entryId) => {
  const call = depositCall(undefined, SETTLED);
  const onUndone = vi.fn();
  const table = await renderPanel(call, onUndone);

  fireEvent.click(within(table).getByRole("button", { name: button }));
  fireEvent.click(within(table).getByRole("button", { name: "Cancel" }));
  expect(callsTo(call, "reverse_deposit_settlement")).toHaveLength(0);

  fireEvent.click(within(table).getByRole("button", { name: button }));
  const yes = within(table).getByRole("button", { name: "Yes" });
  fireEvent.click(yes);
  fireEvent.click(yes);

  await vi.waitFor(() => expect(onUndone).toHaveBeenCalledTimes(1));
  expect(callsTo(call, "reverse_deposit_settlement")).toEqual([["reverse_deposit_settlement", { leaseId: 7, entryId }]]);
  expect(callsTo(call, "reverse_deposit_hold")).toHaveLength(0);
});

test("when the deposit cannot be loaded after an undo, the message says the undo was saved", async () => {
  const call = depositCall();
  const table = await renderPanel(call);
  call.mockImplementation((command) =>
    command === "get_lease_deposit"
      ? Promise.reject({ kind: "Storage", message: "the vault could not be read" })
      : Promise.resolve(VIEW),
  );

  fireEvent.click(within(table).getByRole("button", { name: /^Undo hold/ }));
  fireEvent.click(within(table).getByRole("button", { name: "Yes" }));

  expect((await screen.findByRole("alert")).textContent).toBe(
    "The undo was saved, but the deposit could not be loaded again: the vault could not be read",
  );
});

test.each([true, false])("the settlement buttons on an Ended lease follow canSettle = %s", async (canSettle) => {
  const row = lease({ id: 7, displayStatus: "Ended" });
  const call = fakeCall([[row]], { get_lease_deposit: () => Promise.resolve({ ...VIEW, canSettle }) });
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  const detail = await openLease(7);
  await within(detail).findByRole("table", { name: "Deposit entries" });

  const offered = ["Record deduction for lease 7", "Record refund for lease 7"].map(
    (name) => within(detail).queryByRole("button", { name }) !== null,
  );
  expect(offered).toEqual([canSettle, canSettle]);
});

const TRANSFER = {
  entryId: 41,
  kind: "DepositTransfer",
  date: "2026-07-01",
  period: null,
  amount: -110000,
  payer: null,
  pending: false,
  reversed: false,
  canUndo: false,
  note: null,
  runningBalance: 0,
} satisfies LedgerLineDto;

const UNDONE_LEDGER: LedgerViewDto = {
  lines: [
    { ...TRANSFER, reversed: true },
    { ...TRANSFER, entryId: 42, kind: "Reversal", date: "2026-07-09", amount: 110000, runningBalance: 110000 },
  ],
  closingBalance: 110000,
};

const UNDONE_DEPOSIT: DepositViewDto = {
  ...SETTLED,
  entries: SETTLED.entries.map((entry) => (entry.id === 4 ? { ...entry, reversed: true, canUndo: false } : entry)),
};

async function openSettledLease(reverse: Answer = () => Promise.resolve(undefined)) {
  let undone = false;
  const call = fakeCall([[lease({ id: 7, displayStatus: "Ended" })]], {
    get_lease_deposit: () => Promise.resolve(undone ? UNDONE_DEPOSIT : SETTLED),
    get_lease_ledger: () => Promise.resolve(undone ? UNDONE_LEDGER : { lines: [TRANSFER], closingBalance: 0 }),
    reverse_deposit_settlement: (args) =>
      reverse(args).then(() => {
        undone = true;
      }),
  });
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  const detail = await openLease(7);
  await within(detail).findByRole("table", { name: "Ledger lines" });
  await within(detail).findByRole("table", { name: "Deposit entries" });
  return { call, detail };
}

function undoUnpaidRent(detail: HTMLElement) {
  fireEvent.click(within(detail).getByRole("button", { name: UNPAID_RENT_UNDO }));
  fireEvent.click(within(detail).getByRole("button", { name: "Yes" }));
}

test("undoing an unpaid rent Deduction reads the deposit and the Ledger again", async () => {
  const { call, detail } = await openSettledLease();

  undoUnpaidRent(detail);

  expect(await within(detail).findByText("2026-07-09")).toBeTruthy();
  expect(callsOf(call, "get_lease_ledger")).toHaveLength(2);
  expect(callsOf(call, "get_lease_deposit")).toHaveLength(2);
  expect(callsOf(call, "list_leases")).toHaveLength(1);
  await vi.waitFor(() => expect(within(detail).queryByRole("button", { name: UNPAID_RENT_UNDO })).toBeNull());
  const entries = within(detail).getByRole("table", { name: "Deposit entries" });
  expect(within(entries).getAllByText("undone")).toHaveLength(3);
});

test("a refused settlement undo keeps the record and does not read the Ledger again", async () => {
  const message = "this deduction or refund has already been undone";
  const { call, detail } = await openSettledLease(() => Promise.reject({ kind: "Domain", message }));

  undoUnpaidRent(detail);

  expect((await within(detail).findByRole("alert")).textContent).toBe(message);
  expect(callsOf(call, "get_lease_ledger")).toHaveLength(1);
  const entries = within(detail).getByRole("table", { name: "Deposit entries" });
  expect(within(entries).getAllByText("undone")).toHaveLength(2);
  expect(within(detail).getByRole("group", { name: "Confirm undo" })).toBeTruthy();
});

test("an undo from the Documents tab keeps it open, and the Ledger is current when opened", async () => {
  const { detail } = await openSettledLease();
  fireEvent.click(within(detail).getByRole("tab", { name: "Documents" }));
  await within(detail).findByText("No documents yet.");

  undoUnpaidRent(detail);

  await vi.waitFor(() => expect(within(detail).queryByRole("button", { name: UNPAID_RENT_UNDO })).toBeNull());
  expect(within(detail).getByRole("tab", { name: "Documents" }).getAttribute("aria-selected")).toBe("true");
  expect(within(detail).queryByRole("alert")).toBeNull();
  fireEvent.click(within(detail).getByRole("tab", { name: "Ledger" }));
  expect(await within(detail).findByText("2026-07-09")).toBeTruthy();
});
