import { cleanup, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { ACCOUNTANT, BOILER, renderExpenses, ROOF, yearOf } from "./expenseFixture";

afterEach(cleanup);

const table = () => screen.findByRole("table", { name: "Expenses" });
const rowsText = async () =>
  within(await table())
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("cell")[0].textContent);

test("asks for the default year first and shows the rows in the order Rust returns", async () => {
  const call = renderExpenses(() => Promise.resolve(yearOf(2026, [ROOF, ACCOUNTANT], 165050)));
  expect(await rowsText()).toEqual(["2026-03-02", "2026-11-20"]);
  expect(call).toHaveBeenCalledWith("list_expenses", { year: null });
  expect(screen.getByText("1650.50 ILS")).not.toBeNull();
  expect((screen.getByLabelText("Year") as HTMLSelectElement).value).toBe("2026");
});

test("a General Expense says General where the property would be", async () => {
  renderExpenses(() => Promise.resolve(yearOf(2026, [ACCOUNTANT, ROOF], 165050)));
  const [general, roof] = within(await table()).getAllByRole("row").slice(1);
  expect(within(general).getAllByRole("cell")[2].textContent).toBe("General");
  expect(within(roof).getAllByRole("cell")[2].textContent).toBe("Invented St 1, Haifa, IL — A");
  expect(within(roof).getAllByRole("cell")[4].textContent).toBe("450.50 ILS");
});

test("choosing another year asks Rust for it and shows its total", async () => {
  const call = renderExpenses((args) =>
    Promise.resolve(
      (args as { year: number | null }).year === 2025
        ? yearOf(2025, [{ ...ROOF, id: 3, paidOn: "2025-06-01", amountMinor: 9900 }], 9900)
        : yearOf(2026, [ROOF], 45050),
    ),
  );
  await table();
  fireEvent.change(screen.getByLabelText("Year"), { target: { value: "2025" } });
  expect(await screen.findByText("2025-06-01")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("list_expenses", { year: 2025 });
  expect(screen.getByText("99.00 ILS", { selector: "strong" })).not.toBeNull();
});

test("a year with no expenses says so", async () => {
  renderExpenses(() => Promise.resolve(yearOf(2026, [], 0)));
  expect(await screen.findByText("No expenses in 2026.")).not.toBeNull();
});

test("Yes deletes the expense, says its documents are kept, and reloads the list", async () => {
  const deleteExpense = vi.fn(() => Promise.resolve());
  const call = renderExpenses(() => Promise.resolve(yearOf(2026, [ROOF], 45050)), {
    delete_expense: deleteExpense,
  });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Delete expense Repair paid 2026-03-02" }));
  const confirm = screen.getByRole("group", { name: "Confirm delete" });
  expect(within(confirm).getByText("Delete this expense? Its documents are kept.")).not.toBeNull();
  fireEvent.click(within(confirm).getByRole("button", { name: "Yes" }));
  await vi.waitFor(() =>
    expect(call.mock.calls.filter(([command]) => command === "list_expenses")).toHaveLength(2),
  );
  expect(deleteExpense).toHaveBeenCalledWith({ expenseId: 7 });
  expect(call).toHaveBeenLastCalledWith("list_expenses", { year: 2026 });
});

test("Cancel keeps the expense", async () => {
  const deleteExpense = vi.fn(() => Promise.resolve());
  renderExpenses(() => Promise.resolve(yearOf(2026, [ROOF], 45050)), { delete_expense: deleteExpense });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Delete expense Repair paid 2026-03-02" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("group", { name: "Confirm delete" })).toBeNull();
  expect(deleteExpense).not.toHaveBeenCalled();
});

test("Yes is disabled while the delete runs, so it is sent once", async () => {
  const deleteExpense = vi.fn(() => new Promise<void>(() => {}));
  renderExpenses(() => Promise.resolve(yearOf(2026, [ROOF], 45050)), { delete_expense: deleteExpense });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Delete expense Repair paid 2026-03-02" }));
  const yes = screen.getByRole("button", { name: "Yes" });
  fireEvent.click(yes);
  fireEvent.click(yes);
  expect(deleteExpense).toHaveBeenCalledOnce();
  expect((yes as HTMLButtonElement).disabled).toBe(true);
});

test("Documents opens the expense's documents", async () => {
  const listDocuments = vi.fn(() => Promise.resolve([]));
  renderExpenses(() => Promise.resolve(yearOf(2026, [ROOF], 45050)), { list_documents: listDocuments });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Documents for expense Repair paid 2026-03-02" }));
  expect(screen.getByRole("dialog", { name: "Documents" })).not.toBeNull();
  await vi.waitFor(() => expect(listDocuments).toHaveBeenCalledWith({ kind: "expense", entityId: 7 }));
});

test("a row shows its vendor's name, and the hidden marker only for a hidden vendor", async () => {
  renderExpenses(() => Promise.resolve(yearOf(2026, [ROOF, BOILER, ACCOUNTANT], 195050)));
  const [roof, boiler, general] = within(await table())
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("cell")[3]);
  expect(roof.textContent).toBe("Invented Roofing");
  expect(boiler.textContent).toBe("Made-up Heatinghidden");
  expect(within(boiler).getByText("hidden").className).toContain("expenses-vendor-hidden");
  expect(general.textContent).toBe("");
});
