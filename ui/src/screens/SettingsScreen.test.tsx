import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { SettingsScreen } from "./SettingsScreen";

afterEach(cleanup);

const CURRENT = "invented-current-secret";
const NEW = "invented-new-secret";

function renderSettings(changePassword: () => Promise<void>) {
  const call = vi.fn((command: string) => {
    if (command === "change_password") return changePassword();
    if (command === "list_expense_categories") return Promise.resolve([]);
    return Promise.resolve(undefined);
  });
  render(<SettingsScreen call={call as unknown as Call} />);
  return call;
}

const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement;
const fields = () => [field("Current password"), field("New password"), field("Repeat new password")];
const submitButton = () => screen.getByRole("button", { name: /^Chang/ }) as HTMLButtonElement;

function fill(current: string, next: string, again: string) {
  fireEvent.change(field("Current password"), { target: { value: current } });
  fireEvent.change(field("New password"), { target: { value: next } });
  fireEvent.change(field("Repeat new password"), { target: { value: again } });
  fireEvent.click(submitButton());
}

test("the three password fields hide what is typed", () => {
  renderSettings(() => Promise.resolve());
  for (const input of fields()) expect(input.type).toBe("password");
  expect(screen.getByRole("heading", { level: 2, name: "Password" })).not.toBeNull();
});

test("two different new passwords are refused without calling Rust", () => {
  const call = renderSettings(() => Promise.resolve());
  fill(CURRENT, NEW, "invented-other-secret");

  expect(screen.getByRole("alert").textContent).toBe(
    "The two new passwords are not the same. Type the new password twice.",
  );
  expect(call).not.toHaveBeenCalledWith("change_password", expect.anything());
  for (const input of fields()) expect(input.value).toBe("");
});

test("a wrong current password shows the refusal, clears every field and never echoes them", async () => {
  renderSettings(() => Promise.reject({ kind: "WrongPassword", message: "wrong password" }));
  fill(CURRENT, NEW, NEW);

  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toBe("wrong password");
  expect(document.body.textContent).not.toContain(CURRENT);
  expect(document.body.textContent).not.toContain(NEW);
  for (const input of fields()) expect(input.value).toBe("");
  expect(submitButton().disabled).toBe(false);
});

test("the button is disabled while the change runs and every field is cleared after it", async () => {
  let finish!: () => void;
  const call = renderSettings(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  fill(CURRENT, NEW, NEW);

  expect(call).toHaveBeenCalledWith("change_password", { currentPassword: CURRENT, newPassword: NEW });
  expect(submitButton().disabled).toBe(true);
  expect(screen.getByRole("status").textContent).toBe("Changing the password…");
  for (const input of fields()) expect(input.value).toBe("");

  await act(async () => finish());

  expect(submitButton().disabled).toBe(false);
  expect(screen.getByRole("status").textContent).toBe(
    "The password is changed. Use the new one next time you unlock.",
  );
  for (const input of fields()) expect(input.value).toBe("");
});

test("an empty new password is left for Rust to refuse", async () => {
  const call = renderSettings(() => Promise.reject({ kind: "EmptyPassword", message: "the password is empty" }));
  fill(CURRENT, "", "");

  expect(call).toHaveBeenCalledWith("change_password", { currentPassword: CURRENT, newPassword: "" });
  expect((await screen.findByRole("alert")).textContent).toBe("the password is empty");
});

test("the Expense categories section sits under the password form", async () => {
  const call = renderSettings(() => Promise.resolve());

  expect(await screen.findByRole("heading", { level: 2, name: "Expense categories" })).not.toBeNull();
  expect(screen.getByRole("heading", { level: 2, name: "Password" })).not.toBeNull();
  expect(call).toHaveBeenCalledWith("list_expense_categories");
});
