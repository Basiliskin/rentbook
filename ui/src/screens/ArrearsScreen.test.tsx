import { cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { ArrearsViewDto, LeaseRowDto } from "../ipc/contract";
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
