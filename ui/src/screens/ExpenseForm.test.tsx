import { cleanup, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { BOILER, CATEGORIES, renderExpenses, ROOF, VISIBLE_CHOICES, yearOf } from "./expenseFixture";

afterEach(cleanup);

const listed = () => Promise.resolve(yearOf(2026, [ROOF, BOILER], 75050));
const choices = (list = VISIBLE_CHOICES) => vi.fn(() => Promise.resolve(list));
const form = (name: string) => screen.findByRole("form", { name });
const field = (container: HTMLElement, label: string) =>
  within(container).getByLabelText(label) as HTMLInputElement & HTMLSelectElement;
const type = (element: HTMLElement, value: string) => fireEvent.change(element, { target: { value } });
const optionLabels = (select: HTMLSelectElement) => Array.from(select.options).map((option) => option.textContent);

async function openRecordForm(answers: Parameters<typeof renderExpenses>[1] = {}) {
  const call = renderExpenses(listed, answers, 1);
  const record = await form("Record expense");
  await vi.waitFor(() => expect(field(record, "Property").options.length).toBe(3));
  await vi.waitFor(() => expect(field(record, "Category").options.length).toBeGreaterThan(0));
  return { call, record };
}

test("the category list is the names Rust returned, in that order", async () => {
  const { call, record } = await openRecordForm();
  expect(call).toHaveBeenCalledWith("list_expense_categories");
  expect(optionLabels(field(record, "Category"))).toEqual(CATEGORIES.map((category) => category.name));
  expect(field(record, "Category").value).toBe("1");
});

test("a renamed or added category shows as Rust names it, and its id is sent", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  const renamed = [
    { id: 1, name: "Repairs & maintenance", builtIn: true, inUse: false },
    { id: 12, name: "Gardening", builtIn: false, inUse: false },
  ];
  const { record } = await openRecordForm({
    list_expense_categories: () => Promise.resolve(renamed),
    record_expense: recordExpense,
  });
  expect(optionLabels(field(record, "Category"))).toEqual(["Repairs & maintenance", "Gardening"]);
  type(field(record, "Category"), "12");
  type(field(record, "Amount (ILS)"), "80");
  type(field(record, "Date paid"), "2026-01-31");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(recordExpense).toHaveBeenCalledOnce());
  expect(recordExpense).toHaveBeenCalledWith({ details: expect.objectContaining({ categoryId: 12 }) });
});

test("the form cannot be saved before the categories have arrived", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  renderExpenses(listed, { list_expense_categories: () => new Promise(() => {}), record_expense: recordExpense }, 1);
  const record = await form("Record expense");
  expect(field(record, "Category").options.length).toBe(0);
  expect(within(record).getByRole<HTMLButtonElement>("button", { name: "Save expense" }).disabled).toBe(true);
});

test("editing an expense starts on its own category id and sends it back", async () => {
  const editExpense = vi.fn(() => Promise.resolve());
  const secondBankFees = { ...ROOF, categoryId: 7, category: "Bank fees" };
  const sameNames = [
    { id: 2, name: "Bank fees", builtIn: true, inUse: false },
    { id: 7, name: "Bank fees", builtIn: false, inUse: false },
  ];
  renderExpenses(() => Promise.resolve(yearOf(2026, [secondBankFees], 45050)), {
    edit_expense: editExpense,
    list_expense_categories: () => Promise.resolve(sameNames),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Edit expense Bank fees paid 2026-03-02" }));
  const edit = await form("Edit expense");
  await vi.waitFor(() => expect(field(edit, "Category").options.length).toBe(2));
  expect(field(edit, "Category").value).toBe("7");
  fireEvent.click(within(edit).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(editExpense).toHaveBeenCalledOnce());
  expect(editExpense).toHaveBeenCalledWith({ expenseId: 7, details: expect.objectContaining({ categoryId: 7 }) });
});

test("records an expense for a unit with the amount in minor units and the date as typed", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  const { call, record } = await openRecordForm({ record_expense: recordExpense });
  type(field(record, "Category"), "2");
  type(field(record, "Property"), "1");
  type(field(record, "Unit"), "11");
  type(field(record, "Amount (ILS)"), "1200.5");
  type(field(record, "Date paid"), "2026-05-14");
  type(field(record, "Note"), "yearly policy");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(recordExpense).toHaveBeenCalledWith({
    details: {
      categoryId: 2,
      propertyId: 1,
      unitId: 11,
      amountMinor: 120050,
      paidOn: "2026-05-14",
      note: "yearly policy",
      vendorId: null,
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
  renderExpenses(listed, { edit_expense: editExpense, vendor_choices: choices() });
  fireEvent.click(await screen.findByRole("button", { name: "Edit expense Repair paid 2026-03-02" }));
  const edit = await form("Edit expense");
  expect(field(edit, "Amount (ILS)").value).toBe("450.50");
  expect(field(edit, "Date paid").value).toBe("2026-03-02");
  await vi.waitFor(() => expect(field(edit, "Category").value).toBe("1"));
  expect(field(edit, "Note").value).toBe("roof leak");
  await vi.waitFor(() => expect(field(edit, "Unit").value).toBe("10"));
  await vi.waitFor(() => expect(field(edit, "Vendor").value).toBe("3"));
  type(field(edit, "Amount (ILS)"), "500");
  fireEvent.click(within(edit).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(editExpense).toHaveBeenCalledOnce());
  expect(editExpense).toHaveBeenCalledWith({
    expenseId: 7,
    details: {
      categoryId: 1,
      propertyId: 1,
      unitId: 10,
      amountMinor: 50000,
      paidOn: "2026-03-02",
      note: "roof leak",
      vendorId: 3,
    },
  });
});

test("closing the panel drops the input without asking", async () => {
  renderExpenses(listed, {}, 1);
  const record = await form("Record expense");
  type(field(record, "Amount (ILS)"), "99");
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

const BOILER_DETAILS = {
  categoryId: 9,
  propertyId: 1,
  unitId: 10,
  amountMinor: 30000,
  paidOn: "2026-06-15",
  note: "invented boiler service",
};
const HIDDEN_CHOICES = [...VISIBLE_CHOICES, { id: 5, name: "Made-up Heating", hidden: true }];

async function openBoilerEdit(answers: Parameters<typeof renderExpenses>[1]) {
  const call = renderExpenses(listed, answers);
  fireEvent.click(await screen.findByRole("button", { name: "Edit expense Other paid 2026-06-15" }));
  const edit = await form("Edit expense");
  await vi.waitFor(() => expect(field(edit, "Vendor").options.length).toBe(4));
  await vi.waitFor(() => expect(field(edit, "Category").options.length).toBe(CATEGORIES.length));
  return { call, edit };
}

test("the vendor picker lists No vendor and exactly the vendors Rust returned for a new expense", async () => {
  const vendorChoices = choices();
  const { call, record } = await openRecordForm({ vendor_choices: vendorChoices });
  await vi.waitFor(() => expect(field(record, "Vendor").options.length).toBe(3));
  expect(optionLabels(field(record, "Vendor"))).toEqual(["No vendor", "Fictional Plumbing", "Invented Roofing"]);
  expect(field(record, "Vendor").value).toBe("");
  expect(call).toHaveBeenCalledWith("vendor_choices", { expenseId: null });
});

test("choosing a vendor for a new expense sends its id", async () => {
  const recordExpense = vi.fn(() => Promise.resolve(9));
  const { record } = await openRecordForm({ record_expense: recordExpense, vendor_choices: choices() });
  await vi.waitFor(() => expect(field(record, "Vendor").options.length).toBe(3));
  type(field(record, "Vendor"), "4");
  type(field(record, "Amount (ILS)"), "80");
  type(field(record, "Date paid"), "2026-01-31");
  fireEvent.click(within(record).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(recordExpense).toHaveBeenCalledOnce());
  expect(recordExpense).toHaveBeenCalledWith({
    details: {
      categoryId: 1,
      propertyId: null,
      unitId: null,
      amountMinor: 8000,
      paidOn: "2026-01-31",
      note: null,
      vendorId: 4,
    },
  });
});

test("editing an expense keeps its hidden vendor selected and sends it back unchanged", async () => {
  const editExpense = vi.fn(() => Promise.resolve());
  const vendorChoices = choices(HIDDEN_CHOICES);
  const { call, edit } = await openBoilerEdit({ edit_expense: editExpense, vendor_choices: vendorChoices });
  expect(call).toHaveBeenCalledWith("vendor_choices", { expenseId: 9 });
  expect(field(edit, "Vendor").value).toBe("5");
  expect(within(field(edit, "Vendor")).getByRole("option", { selected: true }).textContent).toBe(
    "Made-up Heating (hidden)",
  );
  fireEvent.click(within(edit).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(editExpense).toHaveBeenCalledOnce());
  expect(editExpense).toHaveBeenCalledWith({ expenseId: 9, details: { ...BOILER_DETAILS, vendorId: 5 } });
});

test("choosing No vendor on an edit sends vendorId null", async () => {
  const editExpense = vi.fn(() => Promise.resolve());
  const { edit } = await openBoilerEdit({ edit_expense: editExpense, vendor_choices: choices(HIDDEN_CHOICES) });
  type(field(edit, "Vendor"), "");
  fireEvent.click(within(edit).getByRole("button", { name: "Save expense" }));
  await vi.waitFor(() => expect(editExpense).toHaveBeenCalledOnce());
  expect(editExpense).toHaveBeenCalledWith({ expenseId: 9, details: { ...BOILER_DETAILS, vendorId: null } });
});

test("a hidden-vendor refusal from Rust shows inside the panel", async () => {
  const editExpense = vi.fn(() =>
    Promise.reject({ kind: "Domain", message: "that vendor is hidden; unhide it to choose it" }),
  );
  const { edit } = await openBoilerEdit({ edit_expense: editExpense, vendor_choices: choices(HIDDEN_CHOICES) });
  fireEvent.click(within(edit).getByRole("button", { name: "Save expense" }));
  const alert = await within(screen.getByRole("dialog")).findByRole("alert");
  expect(alert.textContent).toBe("that vendor is hidden; unhide it to choose it");
});
