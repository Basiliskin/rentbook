import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, DepositViewDto, LeaseDisplayStatus, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { DepositPanel } from "./DepositPanel";
import { LeasesScreen } from "./LeasesScreen";
import { fakeCall, lease, noRawCall, openLease } from "./leaseFixture";
import { formatMinor } from "./money";

afterEach(cleanup);

const VIEW: DepositViewDto = {
  currency: "ILS",
  agreed: 900000,
  held: 300000,
  stillToCome: 123400,
  entries: [
    { id: 1, kind: "Hold", amount: 200000, date: "2026-06-02", reversed: true, reverses: null },
    { id: 2, kind: "HoldReversal", amount: null, date: "2026-06-03", reversed: false, reverses: 1 },
    { id: 3, kind: "Hold", amount: 300000, date: "2026-06-05", reversed: false, reverses: null },
  ],
};

function depositCall(reverse: () => Promise<unknown> = () => Promise.resolve(VIEW)) {
  return vi.fn<(command: CommandName, args?: unknown) => Promise<unknown>>((command) => {
    if (command === "get_lease_deposit") return Promise.resolve(VIEW);
    if (command === "reverse_deposit_hold") return reverse();
    return Promise.reject(new Error(`${command} is not expected here`));
  });
}

const callsTo = (call: ReturnType<typeof depositCall>, name: CommandName) =>
  call.mock.calls.filter(([command]) => command === name);

function renderPanel(call: ReturnType<typeof depositCall>) {
  render(
    <DepositPanel call={call as unknown as Call} leaseId={7} canRecord={true} busy={false} onRecord={() => {}} />,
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
  expect(confirm.textContent).toContain("Undo this Hold?");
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
  const table = await renderPanel(depositCall(() => Promise.reject(refusal)));

  fireEvent.click(within(table).getByRole("button", { name: /^Undo hold/ }));
  fireEvent.click(within(table).getByRole("button", { name: "Yes" }));

  expect((await screen.findByRole("alert")).textContent).toBe("this deposit has already been undone");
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
