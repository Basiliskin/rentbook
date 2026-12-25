import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { ExpenseCategoryRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ExpenseCategoryForm } from "./ExpenseCategoryForm";

afterEach(cleanup);

const GARDEN: ExpenseCategoryRowDto = { id: 12, name: "Invented garden care", builtIn: false, inUse: true };

function renderForm(category: ExpenseCategoryRowDto | null, answer: () => Promise<unknown> = () => Promise.resolve(13)) {
  const call = vi.fn(() => answer());
  const onSaved = vi.fn();
  const onClose = vi.fn();
  render(
    <ExpenseCategoryForm call={call as unknown as Call} category={category} onSaved={onSaved} onClose={onClose} />,
  );
  return { call, onSaved, onClose };
}

const nameField = () => screen.getByLabelText("Name") as HTMLInputElement;

test("adding sends the name as typed and reports the save", async () => {
  const { call, onSaved } = renderForm(null);
  expect(screen.getByRole("dialog", { name: "Add category" })).not.toBeNull();
  fireEvent.change(nameField(), { target: { value: " Invented pest control " } });
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Save category" }));
  });

  expect(call).toHaveBeenCalledWith("add_expense_category", { name: " Invented pest control " });
  expect(onSaved).toHaveBeenCalledTimes(1);
});

test("renaming starts from the current name and sends the category id", async () => {
  const { call, onSaved } = renderForm(GARDEN, () => Promise.resolve(undefined));
  expect(nameField().value).toBe("Invented garden care");
  fireEvent.change(nameField(), { target: { value: "Invented garden" } });
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Save name" }));
  });

  expect(call).toHaveBeenCalledWith("rename_expense_category", { categoryId: 12, name: "Invented garden" });
  expect(onSaved).toHaveBeenCalledTimes(1);
});

test("a duplicate name shows Rust's refusal in the slide-over and keeps it open with the input", async () => {
  const { onSaved, onClose } = renderForm(null, () =>
    Promise.reject({ kind: "Domain", message: "another category already has this name" }),
  );
  fireEvent.change(nameField(), { target: { value: "repairs" } });
  fireEvent.click(screen.getByRole("button", { name: "Save category" }));

  const refusal = await screen.findByRole("alert");
  expect(refusal.className).toBe("slide-over-refusal");
  expect(refusal.textContent).toBe("another category already has this name");
  expect(screen.getByRole("dialog")).not.toBeNull();
  expect(nameField().value).toBe("repairs");
  expect((screen.getByRole("button", { name: "Save category" }) as HTMLButtonElement).disabled).toBe(false);
  expect(onSaved).not.toHaveBeenCalled();
  expect(onClose).not.toHaveBeenCalled();
});

test("an empty name is left for Rust to refuse", async () => {
  const { call } = renderForm(null, () => Promise.reject({ kind: "Validation", message: "the name is empty" }));
  fireEvent.change(nameField(), { target: { value: "   " } });
  fireEvent.click(screen.getByRole("button", { name: "Save category" }));

  expect(call).toHaveBeenCalledWith("add_expense_category", { name: "   " });
  expect((await screen.findByRole("alert")).textContent).toBe("the name is empty");
});

test("closing with typed input sends nothing and asks nothing", () => {
  const { call, onClose } = renderForm(GARDEN);
  fireEvent.change(nameField(), { target: { value: "Invented unsaved name" } });
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));

  expect(onClose).toHaveBeenCalledTimes(1);
  expect(call).not.toHaveBeenCalled();
  expect(screen.queryByRole("group")).toBeNull();
});
