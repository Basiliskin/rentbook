import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { UnlockScreen } from "./UnlockScreen";

afterEach(cleanup);

function renderUnlock(result: Promise<unknown>) {
  const call = vi.fn(() => result);
  const onUnlocked = vi.fn();
  render(<UnlockScreen call={call as unknown as Call} onUnlocked={onUnlocked} onRecover={vi.fn()} />);
  const field = screen.getByLabelText("Password") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "correct horse" } });
  fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
  return { call, onUnlocked, field };
}

test("a correct password unlocks and clears the field", async () => {
  const { call, onUnlocked, field } = renderUnlock(Promise.resolve({ activationWarning: null }));
  expect(field.value).toBe("");
  expect(field.type).toBe("password");
  await vi.waitFor(() => expect(onUnlocked).toHaveBeenCalledWith(null));
  expect(call).toHaveBeenCalledWith("unlock_with_password", { password: "correct horse" });
});

test("a wrong password shows a clear message and stays on Unlock", async () => {
  const { onUnlocked, field } = renderUnlock(
    Promise.reject({ kind: "WrongPassword", message: "wrong password" }),
  );
  expect((await screen.findByRole("alert")).textContent).toMatch(/password is not correct/);
  expect(field.value).toBe("");
  expect(screen.getByRole("heading", { name: "Unlock" })).toBeDefined();
  expect(onUnlocked).not.toHaveBeenCalled();
});

test("an activation warning from the unlock is handed on", async () => {
  const { onUnlocked } = renderUnlock(Promise.resolve({ activationWarning: "leases not activated" }));
  await vi.waitFor(() => expect(onUnlocked).toHaveBeenCalledWith("leases not activated"));
});

function renderIdle() {
  render(<UnlockScreen call={vi.fn() as unknown as Call} onUnlocked={vi.fn()} onRecover={vi.fn()} />);
  return screen.getByLabelText("Password") as HTMLInputElement;
}

test("the Unlock button stays disabled until a password is typed", () => {
  const field = renderIdle();
  const unlock = screen.getByRole("button", { name: "Unlock" }) as HTMLButtonElement;
  expect(unlock.disabled).toBe(true);
  fireEvent.change(field, { target: { value: "x" } });
  expect(unlock.disabled).toBe(false);
});

test("while the unlock is pending the button reads Unlocking… and is disabled", () => {
  renderUnlock(new Promise(() => {}));
  const pending = screen.getByRole("button", { name: "Unlocking…" }) as HTMLButtonElement;
  expect(pending.disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Unlock" })).toBeNull();
});

test("Show password reveals the typed text and Hide password masks it again", () => {
  const field = renderIdle();
  fireEvent.click(screen.getByRole("button", { name: "Show password" }));
  expect(field.type).toBe("text");
  fireEvent.click(screen.getByRole("button", { name: "Hide password" }));
  expect(field.type).toBe("password");
  expect(screen.getByRole("button", { name: "Show password" })).toBeDefined();
});

test("the Caps Lock warning follows the key state on key down and key up", () => {
  const field = renderIdle();
  expect(screen.queryByText(/Caps Lock is on/)).toBeNull();
  fireEvent.keyDown(field, { key: "A", modifierCapsLock: true });
  expect(screen.getByText(/Caps Lock is on/)).toBeDefined();
  fireEvent.keyUp(field, { key: "CapsLock", modifierCapsLock: false });
  expect(screen.queryByText(/Caps Lock is on/)).toBeNull();
});

test("the recovery action is a secondary button below a divider", () => {
  renderIdle();
  const recover = screen.getByRole("button", { name: "Use recovery words instead" });
  expect(recover.className).toContain("btn-secondary");
  expect(recover.previousElementSibling?.tagName).toBe("HR");
});
