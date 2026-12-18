import { cleanup, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { EXPENSE_CATEGORIES } from "../ipc/contract";
import { renderExpenses, ROOF, yearOf } from "./expenseFixture";

afterEach(cleanup);

const listed = () => Promise.resolve(yearOf(2026, [ROOF], 45050));
const form = (name: string) => screen.findByRole("form", { name });
const field = (container: HTMLElement, label: string) =>
  within(container).getByLabelText(label) as HTMLInputElement & HTMLSelectElement;
const type = (element: HTMLElement, value: string) => fireEvent.change(element, { target: { value } });
const optionLabels = (select: HTMLSelectElement) => Array.from(select.options).map((option) => option.textContent);

async function openRecordForm(answers: Parameters<typeof renderExpenses>[1] = {}) {
  const call = renderExpenses(listed, answers, 1);
  const record = await form("Record expense");
  await vi.waitFor(() => expect(field(record, "Property").options.length).toBe(3));
  return { call, record };
}

test("the category list is the seeded list, in order", async () => {
  const { record } = await openRecordForm();
  expect(optionLabels(field(record, "Category"))).toEqual([...EXPENSE_CATEGORIES]);
});

test("records an expense for a unit with the amount in minor units and the date as typed", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  const { call, record } = await openRecordForm({ record_expense: recordExpense });
  type(field(record, "Category"), "Insurance");
  type(field(record, "Property"), "1");
  type(field(record, "Unit"), "11");
  type(field(record, "Amount (ILS)"), "1200.5");
  type(field(record, "Date paid"), "2026-05-14");
  type(field(record, "Note"), "yearly policy");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(recordExpense).toHaveBeenCalledWith({
    details: {
      category: "Insurance",
      propertyId: 1,
      unitId: 11,
      amountMinor: 120050,
      paidOn: "2026-05-14",
      note: "yearly policy",
    },
  });
  expect(call).toHaveBeenLastCalledWith("list_expenses", { year: 2026 });
});

test("switching property offers only the new property's units and clears the unit", async () => {
  const { record } = await openRecordForm();
  type(field(record, "Property"), "1");
  type(field(record, "Unit"), "10");
  type(field(record, "Property"), "2");
  expect(optionLabels(field(record, "Unit"))).toEqual(["Whole property", "Top floor"]);
  expect(field(record, "Unit").value).toBe("");
});

test("with no property it is a General Expense", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  const { record } = await openRecordForm({ record_expense: recordExpense });
  type(field(record, "Property"), "1");
  type(field(record, "Unit"), "10");
  type(field(record, "Property"), "");
  expect(field(record, "Unit").disabled).toBe(true);
  type(field(record, "Amount (ILS)"), "80");
  type(field(record, "Date paid"), "2026-01-31");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(recordExpense).toHaveBeenCalledOnce());
  expect(recordExpense).toHaveBeenCalledWith({
    details: expect.objectContaining({ propertyId: null, unitId: null, amountMinor: 8000, note: null }),
  });
});

test("a refusal from Rust shows inside the panel and keeps the form open", async () => {
  const recordExpense = vi.fn(() =>
    Promise.reject({ kind: "Validation", message: "an expense amount must be above zero" }),
  );
  const { record } = await openRecordForm({ record_expense: recordExpense });
  type(field(record, "Amount (ILS)"), "0");
  type(field(record, "Date paid"), "2026-01-31");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  const alert = await within(screen.getByRole("dialog")).findByRole("alert");
  expect(alert.textContent).toBe("an expense amount must be above zero");
  expect(field(record, "Amount (ILS)").value).toBe("0");
});

test("an amount that is not a plain number is caught before saving", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  const { record } = await openRecordForm({ record_expense: recordExpense });
  type(field(record, "Amount (ILS)"), "12,5");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  expect((await within(screen.getByRole("dialog")).findByRole("alert")).textContent).toBe(
    "Enter the amount as a plain number such as 350 or 350.50.",
  );
  expect(recordExpense).not.toHaveBeenCalled();
});

test("edit opens prefilled and saves to the same expense", async () => {
  const editExpense = vi.fn(() => Promise.resolve());
  renderExpenses(listed, { edit_expense: editExpense });
  fireEvent.click(await screen.findByRole("button", { name: "Edit expense Repair paid 2026-03-02" }));
  const edit = await form("Edit expense");
  expect(field(edit, "Amount (ILS)").value).toBe("450.50");
  expect(field(edit, "Date paid").value).toBe("2026-03-02");
  expect(field(edit, "Category").value).toBe("Repair");
  expect(field(edit, "Note").value).toBe("roof leak");
  await vi.waitFor(() => expect(field(edit, "Unit").value).toBe("10"));
  type(field(edit, "Amount (ILS)"), "500");
  fireEvent.click(within(edit).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(editExpense).toHaveBeenCalledOnce());
  expect(editExpense).toHaveBeenCalledWith({
    expenseId: 7,
    details: { category: "Repair", propertyId: 1, unitId: 10, amountMinor: 50000, paidOn: "2026-03-02", note: "roof leak" },
  });
});

test("closing the panel drops the input without asking", async () => {
  renderExpenses(listed, {}, 1);
  const record = await form("Record expense");
  type(field(record, "Amount (ILS)"), "99");
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});
