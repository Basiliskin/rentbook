import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { ExpenseCategoryRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ExpenseCategoriesSection } from "./ExpenseCategoriesSection";

afterEach(cleanup);

const RENAMED_BUILT_IN: ExpenseCategoryRowDto = { id: 1, name: "Invented upkeep", builtIn: true, inUse: false };
const USED: ExpenseCategoryRowDto = { id: 12, name: "Invented garden care", builtIn: false, inUse: true };
const UNUSED: ExpenseCategoryRowDto = { id: 13, name: "Invented pest control", builtIn: false, inUse: false };

type Answers = Partial<Record<string, () => Promise<unknown>>>;

function renderSection(lists: ExpenseCategoryRowDto[][], answers: Answers = {}) {
  let shown = 0;
  const call = vi.fn((command: string) => {
    if (command === "list_expense_categories") {
      const list = lists[Math.min(shown, lists.length - 1)];
      shown += 1;
      return Promise.resolve(list);
    }
    return answers[command]?.() ?? Promise.resolve(undefined);
  });
  render(<ExpenseCategoriesSection call={call as unknown as Call} />);
  return call;
}

const rows = () => within(screen.getByRole("table", { name: "Expense categories" })).getAllByRole("row");
const listCalls = (call: ReturnType<typeof vi.fn>) =>
  call.mock.calls.filter(([command]) => command === "list_expense_categories").length;

test("rows keep the order Rust returned", async () => {
  renderSection([[UNUSED, RENAMED_BUILT_IN, USED]]);
  await screen.findByText("Invented pest control");

  expect(rows().map((row) => (row as HTMLTableRowElement).cells[0].textContent)).toEqual([
    "Invented pest control",
    "Invented upkeep",
    "Invented garden care",
  ]);
});

test("Delete is offered only for an unused, landlord-added category, whatever its name", async () => {
  renderSection([[RENAMED_BUILT_IN, USED, UNUSED]]);
  await screen.findByText("Invented upkeep");

  expect(screen.queryByRole("button", { name: "Delete category Invented upkeep" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Delete category Invented garden care" })).toBeNull();
  expect(screen.getByRole("button", { name: "Delete category Invented pest control" })).not.toBeNull();
  for (const name of ["Invented upkeep", "Invented garden care", "Invented pest control"]) {
    expect(screen.getByRole("button", { name: `Rename category ${name}` })).not.toBeNull();
  }
});

test("Yes deletes the category by id after a question naming it, and reloads", async () => {
  const call = renderSection([[USED, UNUSED], [USED]]);
  fireEvent.click(await screen.findByRole("button", { name: "Delete category Invented pest control" }));

  const confirm = screen.getByRole("group", { name: "Confirm delete" });
  expect(within(confirm).getByText("Delete the category Invented pest control?")).not.toBeNull();
  await act(async () => {
    fireEvent.click(within(confirm).getByRole("button", { name: "Yes" }));
  });

  expect(call).toHaveBeenCalledWith("delete_expense_category", { categoryId: 13 });
  expect(listCalls(call)).toBe(2);
  expect(screen.queryByText("Invented pest control")).toBeNull();
  expect(screen.queryByRole("group")).toBeNull();
});

test("Cancel sends nothing and hides the question", async () => {
  const call = renderSection([[UNUSED]]);
  fireEvent.click(await screen.findByRole("button", { name: "Delete category Invented pest control" }));
  fireEvent.click(within(screen.getByRole("group")).getByRole("button", { name: "Cancel" }));

  expect(screen.queryByRole("group")).toBeNull();
  expect(call).not.toHaveBeenCalledWith("delete_expense_category", expect.anything());
  expect(screen.getByText("Invented pest control")).not.toBeNull();
});

test("a delete Rust refuses shows the refusal and the row stays", async () => {
  const nowUsed = { ...UNUSED, inUse: true };
  renderSection([[UNUSED], [nowUsed]], {
    delete_expense_category: () => Promise.reject({ kind: "Domain", message: "an Expense uses this category" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Delete category Invented pest control" }));
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  });

  expect(screen.getByRole("alert").textContent).toBe("an Expense uses this category");
  expect(screen.getByText("Invented pest control")).not.toBeNull();
  expect(screen.queryByRole("button", { name: "Delete category Invented pest control" })).toBeNull();
});

test("adding goes through the slide-over and the new category shows after a reload", async () => {
  const call = renderSection([[USED], [USED, UNUSED]], { add_expense_category: () => Promise.resolve(13) });
  await screen.findByText("Invented garden care");
  fireEvent.click(screen.getByRole("button", { name: "Add category" }));

  const panel = screen.getByRole("dialog", { name: "Add category" });
  fireEvent.change(within(panel).getByLabelText("Name"), { target: { value: "Invented pest control" } });
  await act(async () => {
    fireEvent.click(within(panel).getByRole("button", { name: "Save category" }));
  });

  expect(call).toHaveBeenCalledWith("add_expense_category", { name: "Invented pest control" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(listCalls(call)).toBe(2);
  expect(screen.getByText("Invented pest control")).not.toBeNull();
});

test("a rename shows at once from the reloaded list", async () => {
  const renamed = { ...RENAMED_BUILT_IN, name: "Invented maintenance" };
  const call = renderSection([[RENAMED_BUILT_IN], [renamed]]);
  fireEvent.click(await screen.findByRole("button", { name: "Rename category Invented upkeep" }));

  const panel = screen.getByRole("dialog", { name: "Rename category Invented upkeep" });
  fireEvent.change(within(panel).getByLabelText("Name"), { target: { value: "Invented maintenance" } });
  await act(async () => {
    fireEvent.click(within(panel).getByRole("button", { name: "Save name" }));
  });

  expect(call).toHaveBeenCalledWith("rename_expense_category", { categoryId: 1, name: "Invented maintenance" });
  expect(listCalls(call)).toBe(2);
  expect(screen.getByText("Invented maintenance")).not.toBeNull();
  expect(screen.queryByText("Invented upkeep")).toBeNull();
});

test("closing the slide-over drops the typed name without sending it", async () => {
  const call = renderSection([[USED]]);
  fireEvent.click(await screen.findByRole("button", { name: "Add category" }));
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Invented unsaved" } });
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));

  expect(screen.queryByRole("dialog")).toBeNull();
  expect(call).not.toHaveBeenCalledWith("add_expense_category", expect.anything());
  expect(listCalls(call)).toBe(1);
});

test("a refused delete's message goes away once the landlord moves on", async () => {
  const other = { ...UNUSED, id: 14, name: "Invented snow removal" };
  renderSection([[UNUSED, other]], {
    delete_expense_category: () => Promise.reject({ kind: "Domain", message: "an Expense uses this category" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Delete category Invented pest control" }));
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Yes" }));
  });
  expect(screen.getByRole("alert").textContent).toBe("an Expense uses this category");

  fireEvent.click(screen.getByRole("button", { name: "Delete category Invented snow removal" }));
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alert")).toBeNull();
});
