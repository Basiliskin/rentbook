import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall, openLease } from "./leaseFixture";
import { parseNoticeDays } from "./SetNoticePeriodForm";

afterEach(cleanup);

function renderLeases(lists: LeaseRowDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(lists, answers);
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  return call;
}

const ACTIVE = lease({ id: 4, displayStatus: "Active" });

async function openSetNotice(id = 4) {
  await openLease(id);
  fireEvent.click(screen.getByRole("button", { name: `Set notice period for lease ${id}` }));
  return screen.getByRole("dialog", { name: "Set notice period" });
}

const daysField = (dialog: HTMLElement) => within(dialog).getByLabelText("Notice period (days)") as HTMLInputElement;

function save(dialog: HTMLElement, days: string) {
  fireEvent.change(daysField(dialog), { target: { value: days } });
  fireEvent.submit(within(dialog).getByRole("form", { name: "Set notice period" }));
}

test("saving sends the lease and the typed whole number of days, then closes and reloads", async () => {
  const call = renderLeases([[ACTIVE], [{ ...ACTIVE, noticeDays: 30, noticeDeadline: "2027-05-01" }]], {
    set_notice_period: () => Promise.resolve(),
  });
  const dialog = await openSetNotice();
  expect(daysField(dialog).value).toBe("");
  save(dialog, "30");

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "set_notice_period")).toEqual([["set_notice_period", { leaseId: 4, noticeDays: 30 }]]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await screen.findByText("30 days")).not.toBeNull();
});

test("the field starts from the lease's notice period, and clearing it sends null", async () => {
  const withNotice = { ...ACTIVE, noticeDays: 60, noticeDeadline: "2027-04-01" };
  const call = renderLeases([[withNotice], [ACTIVE]], { set_notice_period: () => Promise.resolve() });
  const dialog = await openSetNotice();
  expect(daysField(dialog).value).toBe("60");
  save(dialog, "");

  await vi.waitFor(() => expect(callsOf(call, "list_leases")).toHaveLength(2));
  expect(callsOf(call, "set_notice_period")).toEqual([["set_notice_period", { leaseId: 4, noticeDays: null }]]);
  expect(screen.queryByText("Notice period")).toBeNull();
});

test.each(["abc", "1.5", "-3", "30 days"])("'%s' is refused in the panel before anything is sent", async (typed) => {
  const call = renderLeases([[ACTIVE]]);
  const dialog = await openSetNotice();
  save(dialog, typed);

  expect(within(dialog).getByRole("alert").textContent).toBe(
    "Enter the notice period as a whole number of days, such as 60.",
  );
  expect(callsOf(call, "set_notice_period")).toHaveLength(0);
});

test.each([
  ["Validation", "The notice period must be at least one day and keep the Notice Deadline inside the lease term."],
  ["InvalidTransition", "The notice period of an ended or cancelled lease cannot be set."],
  ["Storage", "the store is not available"],
] as const)("a %s refusal stays in the open panel with its own text and keeps the input", async (kind, text) => {
  const call = renderLeases([[ACTIVE]], {
    set_notice_period: () => Promise.reject({ kind, message: "the store is not available" }),
  });
  const dialog = await openSetNotice();
  save(dialog, "400");

  expect((await within(dialog).findByRole("alert")).textContent).toBe(text);
  expect(screen.getByRole("dialog", { name: "Set notice period" })).toBe(dialog);
  expect(daysField(dialog).value).toBe("400");
  expect(callsOf(call, "list_leases")).toHaveLength(1);
});

test("closing the panel sends nothing", async () => {
  const call = renderLeases([[ACTIVE]]);
  const dialog = await openSetNotice();
  fireEvent.change(daysField(dialog), { target: { value: "30" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

  expect(screen.queryByRole("dialog")).toBeNull();
  expect(callsOf(call, "set_notice_period")).toHaveLength(0);
});

test("parseNoticeDays reads whole days, empty as null and anything else as not a number of days", () => {
  expect(parseNoticeDays("60")).toBe(60);
  expect(parseNoticeDays(" 7 ")).toBe(7);
  expect(parseNoticeDays("")).toBeNull();
  expect(parseNoticeDays("   ")).toBeNull();
  expect(parseNoticeDays("1.5")).toBeUndefined();
  expect(parseNoticeDays("-1")).toBeUndefined();
});
