import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { UnlockScreen } from "./UnlockScreen";

afterEach(cleanup);

function renderUnlock(result: Promise<void>) {
  const call = vi.fn(() => result);
  const onUnlocked = vi.fn();
  render(<UnlockScreen call={call as unknown as Call} onUnlocked={onUnlocked} onRecover={vi.fn()} />);
  const field = screen.getByLabelText("Password") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "correct horse" } });
  fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
  return { call, onUnlocked, field };
}

test("a correct password unlocks and clears the field", async () => {
  const { call, onUnlocked, field } = renderUnlock(Promise.resolve());
  expect(field.value).toBe("");
  expect(field.type).toBe("password");
  await vi.waitFor(() => expect(onUnlocked).toHaveBeenCalledOnce());
  expect(call).toHaveBeenCalledWith("unlock_with_password", { password: "correct horse" });
});

test("a wrong password shows a clear message and stays on Unlock", async () => {
  const { onUnlocked, field } = renderUnlock(
    Promise.reject({ kind: "WrongPassword", message: "wrong password" }),
  );
  expect((await screen.findByRole("alert")).textContent).toMatch(/password is not correct/);
  expect(field.value).toBe("");
  expect(screen.getByRole("heading", { name: "Unlock Rentbook" })).toBeDefined();
  expect(onUnlocked).not.toHaveBeenCalled();
});
