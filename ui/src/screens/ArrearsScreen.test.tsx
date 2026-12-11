import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { ArrearsViewDto, ErrorKind, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ArrearsScreen } from "./ArrearsScreen";
import { DANA, OMER, PROPERTY, lease } from "./leaseFixture";

afterEach(cleanup);

const LEASES: LeaseRowDto[] = [
  lease({ id: 4, unitId: 10, tenantIds: [1], displayStatus: "Active" }),
  lease({ id: 5, unitId: 11, tenantIds: [2], displayStatus: "Active" }),
  lease({ id: 6, unitId: 99, tenantIds: [1, 7], displayStatus: "Active" }),
];

const LABEL_4 = "Invented St 1, Haifa, IL — A · Dana Levi";
const LABEL_5 = "Invented St 1, Haifa, IL — B · Omer Cohen";
const LABEL_6 = "Unit 99 · Dana Levi, Tenant 7";

// Amounts and aging days are deliberately ones no client-side recomputation could produce from the periods.
const VIEW: ArrearsViewDto = {
  currency: "ILS",
  arrears: [
    {
      leaseId: 4,
      overdue: [
        { chargeId: null, pending: true, period: "2026-05", outstanding: 123457, agingDays: 999 },
        { chargeId: 21, pending: false, period: "2026-06", outstanding: 450050, agingDays: 3 },
      ],
    },
    {
      leaseId: 5,
      overdue: [{ chargeId: 30, pending: false, period: "2026-07", outstanding: 1, agingDays: 1 }],
    },
  ],
  inCredit: [{ leaseId: 6, credit: 77701 }],
};

function renderArrears(view: ArrearsViewDto | Promise<never>, leases: LeaseRowDto[] = LEASES) {
  const call = vi.fn((command: string) => {
    if (command === "get_arrears") return view instanceof Promise ? view : Promise.resolve(view);
    if (command === "list_leases") return Promise.resolve(leases);
    if (command === "list_properties") return Promise.resolve([PROPERTY]);
    if (command === "list_tenants") return Promise.resolve([DANA, OMER]);
    return Promise.reject(new Error(`unexpected ${command}`));
  });
  render(<ArrearsScreen call={call as unknown as Call} />);
  return call;
}

function rowTexts(label: string) {
  const table = screen.getByRole("table", { name: `Overdue charges for ${label}` });
  return within(table)
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("cell").map((cell) => cell.textContent));
}

test("loads arrears and the lease, property and tenant lists on mount", async () => {
  const call = renderArrears(VIEW);
  await screen.findByRole("heading", { level: 3, name: LABEL_4 });
  expect(call).toHaveBeenCalledWith("get_arrears");
  expect(call).toHaveBeenCalledWith("list_leases");
  expect(call).toHaveBeenCalledWith("list_properties");
  expect(call).toHaveBeenCalledWith("list_tenants");
});

test("each lease's overdue charges show their period, outstanding amount and days overdue as given", async () => {
  renderArrears(VIEW);
  await screen.findByRole("heading", { level: 3, name: LABEL_4 });

  expect(rowTexts(LABEL_4)).toEqual([
    ["2026-05Pending opening balance", "1234.57 ILS", "999 days overdue"],
    ["2026-06", "4500.50 ILS", "3 days overdue"],
  ]);
  expect(rowTexts(LABEL_5)).toEqual([["2026-07", "0.01 ILS", "1 day overdue"]]);
});

test("only a pending opening balance carries the pending marker", async () => {
  renderArrears(VIEW);
  await screen.findByRole("heading", { level: 3, name: LABEL_4 });
  expect(screen.getAllByText("Pending opening balance")).toHaveLength(1);
});

test("no per-lease or overall total is shown", async () => {
  renderArrears(VIEW);
  await screen.findByRole("heading", { level: 3, name: LABEL_4 });
  expect(screen.queryByText("5735.07 ILS")).toBeNull();
  expect(screen.queryByText("5735.08 ILS")).toBeNull();
  expect(screen.queryByText(/total/i)).toBeNull();
});

test("credit leases are listed separately under In credit, with fallback labels for unknown units and tenants", async () => {
  renderArrears(VIEW);
  const credit = await screen.findByRole("region", { name: "In credit" });
  expect(within(credit).getByText(LABEL_6)).not.toBeNull();
  expect(within(credit).getByText("777.01 ILS")).not.toBeNull();
  expect(within(credit).queryByText(LABEL_4)).toBeNull();
  expect(screen.queryByRole("table", { name: `Overdue charges for ${LABEL_6}` })).toBeNull();
});

test("with nothing overdue the page says so and still lists credit", async () => {
  renderArrears({ currency: "ILS", arrears: [], inCredit: [{ leaseId: 5, credit: 5000 }] });
  expect(await screen.findByText("Nothing is overdue")).not.toBeNull();
  const credit = screen.getByRole("region", { name: "In credit" });
  expect(within(credit).getByText(LABEL_5)).not.toBeNull();
  expect(within(credit).getByText("50.00 ILS")).not.toBeNull();
  expect(screen.queryByRole("table")).toBeNull();
});

test("with nothing overdue and no credit only the empty message shows", async () => {
  renderArrears({ currency: "ILS", arrears: [], inCredit: [] });
  expect(await screen.findByText("Nothing is overdue")).not.toBeNull();
  expect(screen.queryByRole("region", { name: "In credit" })).toBeNull();
});

test("a lease the lease list does not know still gets a readable label", async () => {
  renderArrears(VIEW, []);
  expect(await screen.findByRole("heading", { level: 3, name: "Lease 4" })).not.toBeNull();
  expect(screen.getByRole("heading", { level: 3, name: "Lease 5" })).not.toBeNull();
  expect(within(screen.getByRole("region", { name: "In credit" })).getByText("Lease 6")).not.toBeNull();
});

test("a failed load shows the refusal message as an alert", async () => {
  renderArrears(Promise.reject({ kind: "Domain", message: "the arrears could not be read" }));
  expect((await screen.findByRole("alert")).textContent).toBe("the arrears could not be read");
  expect(screen.queryByText("Loading…")).toBeNull();
});

const ENDED_LEASES: LeaseRowDto[] = [
  lease({ id: 4, unitId: 10, tenantIds: [1], displayStatus: "Ended" }),
  lease({ id: 5, unitId: 11, tenantIds: [2], displayStatus: "Cancelled" }),
  lease({ id: 6, unitId: 99, tenantIds: [1, 7], displayStatus: "Active" }),
];

const ARREARS_FOR_ALL: ArrearsViewDto = {
  currency: "ILS",
  arrears: [
    { leaseId: 4, overdue: [{ chargeId: 21, pending: false, period: "2026-06", outstanding: 450050, agingDays: 3 }] },
    { leaseId: 5, overdue: [{ chargeId: 30, pending: false, period: "2026-07", outstanding: 1, agingDays: 1 }] },
    { leaseId: 6, overdue: [{ chargeId: 40, pending: false, period: "2026-08", outstanding: 9900, agingDays: 2 }] },
    { leaseId: 8, overdue: [{ chargeId: 50, pending: false, period: "2026-09", outstanding: 7700, agingDays: 4 }] },
  ],
  inCredit: [],
};

const AFTER_WRITE_OFF: ArrearsViewDto = {
  ...ARREARS_FOR_ALL,
  arrears: [
    { leaseId: 4, overdue: [{ chargeId: 21, pending: false, period: "2026-06", outstanding: 31337, agingDays: 3 }] },
    ...ARREARS_FOR_ALL.arrears.slice(1),
  ],
};

function renderWriteOff(
  writeOff: (args: unknown) => Promise<unknown>,
  leases: LeaseRowDto[] = ENDED_LEASES,
) {
  const views = [ARREARS_FOR_ALL, AFTER_WRITE_OFF];
  let viewed = 0;
  const call = vi.fn((command: string, args?: unknown) => {
    if (command === "get_arrears") return Promise.resolve(views[Math.min(viewed++, views.length - 1)]);
    if (command === "list_leases") return Promise.resolve(leases);
    if (command === "list_properties") return Promise.resolve([PROPERTY]);
    if (command === "list_tenants") return Promise.resolve([DANA, OMER]);
    if (command === "write_off_lease_debt") return writeOff(args);
    return Promise.reject(new Error(`unexpected ${command}`));
  });
  render(<ArrearsScreen call={call as unknown as Call} />);
  return call;
}

const countOf = (call: ReturnType<typeof vi.fn>, command: string) =>
  call.mock.calls.filter(([name]) => name === command).length;

const writeOffButton = (label: string) => screen.queryByRole("button", { name: `Write off debt for ${label}` });

async function fillWriteOff(label: string, amount: string, reason: string) {
  fireEvent.click(await screen.findByRole("button", { name: `Write off debt for ${label}` }));
  const form = screen.getByRole("form", { name: `Write off debt for ${label}` });
  fireEvent.change(within(form).getByLabelText(/Amount/), { target: { value: amount } });
  fireEvent.change(within(form).getByLabelText("Reason"), { target: { value: reason } });
  return form;
}

test("Write off is offered on ended and cancelled leases only, not on active or unknown leases", async () => {
  renderWriteOff(() => Promise.resolve(undefined), [
    ...ENDED_LEASES,
    lease({ id: 9, unitId: 10, tenantIds: [2], displayStatus: "Signed" }),
  ]);
  await screen.findByRole("heading", { level: 3, name: LABEL_4 });

  expect(writeOffButton(LABEL_4)).not.toBeNull();
  expect(writeOffButton(LABEL_5)).not.toBeNull();
  expect(writeOffButton(LABEL_6)).toBeNull();
  expect(writeOffButton("Lease 8")).toBeNull();
  expect(screen.getAllByRole("button", { name: /^Write off debt for/ })).toHaveLength(2);
});

test("a successful write-off sends the typed values and reloads only the arrears", async () => {
  const call = renderWriteOff(() => Promise.resolve(undefined));
  const form = await fillWriteOff(LABEL_4, "4500", " tenant left ");

  fireEvent.submit(form);

  expect(await screen.findByText("313.37 ILS")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("write_off_lease_debt", { leaseId: 4, amount: 450000, reason: " tenant left " });
  expect(countOf(call, "get_arrears")).toBe(2);
  expect(countOf(call, "list_leases")).toBe(1);
  expect(countOf(call, "list_properties")).toBe(1);
  expect(countOf(call, "list_tenants")).toBe(1);
  expect(screen.queryByRole("form", { name: `Write off debt for ${LABEL_4}` })).toBeNull();
});

test.each<[ErrorKind, string]>([
  ["LeaseNotEnded", "Debt can only be written off once the lease has ended."],
  ["MissingWriteOffReason", "Enter a reason for the write-off."],
  ["WriteOffExceedsOwed", "That is more than this lease still owes."],
  ["NoOpenCharge", "This lease has no unpaid charge to write off."],
  ["Domain", "that lease is not on record"],
])("a %s refusal shows its text, keeps the form as typed and does not reload", async (kind, text) => {
  const call = renderWriteOff(() => Promise.reject({ kind, message: "that lease is not on record" }));
  const form = await fillWriteOff(LABEL_5, "12.50", "moved abroad");

  fireEvent.submit(form);

  expect((await screen.findByRole("alert")).textContent).toBe(text);
  expect((within(form).getByLabelText(/Amount/) as HTMLInputElement).value).toBe("12.50");
  expect((within(form).getByLabelText("Reason") as HTMLInputElement).value).toBe("moved abroad");
  expect(screen.getByRole("form", { name: `Write off debt for ${LABEL_5}` })).toBe(form);
  expect(countOf(call, "get_arrears")).toBe(1);
});

test("while the write-off is running the buttons are disabled and a second submit sends nothing", async () => {
  const call = renderWriteOff(() => new Promise(() => {}));
  const form = await fillWriteOff(LABEL_4, "100", "settled privately");

  fireEvent.submit(form);
  fireEvent.submit(form);

  expect(countOf(call, "write_off_lease_debt")).toBe(1);
  expect((within(form).getByRole("button", { name: "Write off" }) as HTMLButtonElement).disabled).toBe(true);
  expect((within(form).getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
});

test("Cancel closes the form without calling anything", async () => {
  const call = renderWriteOff(() => Promise.resolve(undefined));
  const form = await fillWriteOff(LABEL_4, "100", "x");

  fireEvent.click(within(form).getByRole("button", { name: "Cancel" }));

  expect(screen.queryByRole("form", { name: `Write off debt for ${LABEL_4}` })).toBeNull();
  expect(countOf(call, "write_off_lease_debt")).toBe(0);
});
