import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall } from "./leaseFixture";

afterEach(cleanup);

const SIGNED = lease({ id: 7, displayStatus: "Signed" });

function renderLeases(answers: Partial<Record<CommandName, Answer>> = {}, lists: LeaseRowDto[][] = [[SIGNED]]) {
  const call = fakeCall(lists, answers);
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  return call;
}

async function openRecordDeposit() {
  fireEvent.click(await screen.findByRole("button", { name: "Record deposit received for lease 7" }));
  return screen.getByRole("dialog", { name: "Record deposit received" });
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });
const save = (dialog: HTMLElement) =>
  fireEvent.submit(within(dialog).getByRole("form", { name: "Record deposit received" }));

test("the received date starts empty, and saving without one sends nothing", async () => {
  const call = renderLeases();
  const dialog = await openRecordDeposit();

  const date = within(dialog).getByLabelText("Date received") as HTMLInputElement;
  expect(date.value).toBe("");
  type(within(dialog).getByLabelText("Amount"), "3000");
  save(dialog);

  expect(within(dialog).getByRole("alert").textContent).toBe("Choose the date the deposit was received.");
  expect(callsOf(call, "record_deposit_hold")).toHaveLength(0);
});

test("an amount that is not a plain number is refused before anything is sent", async () => {
  const call = renderLeases();
  const dialog = await openRecordDeposit();

  type(within(dialog).getByLabelText("Amount"), "three thousand");
  type(within(dialog).getByLabelText("Date received"), "2026-06-02");
  save(dialog);

  expect(within(dialog).getByRole("alert").textContent).toBe(
    "Enter the amount as a plain number such as 4500 or 4500.50.",
  );
  expect(callsOf(call, "record_deposit_hold")).toHaveLength(0);
});

test("a refusal from Rust is shown in the slide-over as it came", async () => {
  const overCap = "that is more than the agreed deposit still to come";
  renderLeases({ record_deposit_hold: () => Promise.reject({ kind: "Domain", message: overCap }) });
  const dialog = await openRecordDeposit();

  type(within(dialog).getByLabelText("Amount"), "10000");
  type(within(dialog).getByLabelText("Date received"), "2026-06-02");
  save(dialog);

  expect((await within(dialog).findByRole("alert")).textContent).toBe(overCap);
  expect(screen.getByRole("dialog", { name: "Record deposit received" })).toBeTruthy();
});

test("saving sends minor units and the date, closes the slide-over and reads the deposit again", async () => {
  const call = renderLeases({ record_deposit_hold: () => Promise.resolve(undefined) });
  const dialog = await openRecordDeposit();
  const readsBefore = callsOf(call, "get_lease_deposit").length;

  type(within(dialog).getByLabelText("Amount"), "3000.50");
  type(within(dialog).getByLabelText("Date received"), "2026-06-02");
  save(dialog);

  await vi.waitFor(() => expect(callsOf(call, "get_lease_deposit").length).toBeGreaterThan(readsBefore));
  expect(screen.queryByRole("dialog", { name: "Record deposit received" })).toBeNull();
  expect(callsOf(call, "record_deposit_hold")[0][1]).toEqual({ leaseId: 7, amount: 300050, receivedOn: "2026-06-02" });
  const reads = callsOf(call, "get_lease_deposit");
  expect(reads[reads.length - 1][1]).toEqual({ leaseId: 7 });
});
