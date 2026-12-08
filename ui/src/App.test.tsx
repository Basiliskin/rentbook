import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CommandName, SessionStatus } from "./ipc/contract";
import { App } from "./App";

vi.mock("./ipc/invoke", () => ({ call: vi.fn() }));
const { call } = await import("./ipc/invoke");
const callMock = vi.mocked(call);

type Handlers = Partial<Record<CommandName, () => Promise<unknown>>>;

let status: SessionStatus;
let handlers: Handlers;

const OPENING_COMMANDS: CommandName[] = ["confirm_setup", "unlock_with_password", "set_new_password"];

beforeEach(() => {
  vi.useFakeTimers();
  status = "unlocked";
  handlers = {};
  callMock.mockReset();
  callMock.mockImplementation(((command: CommandName) => {
    const handler = handlers[command];
    if (handler) return handler();
    if (command === "session_state") return Promise.resolve(status);
    if (command === "list_properties") return Promise.resolve([]);
    if (OPENING_COMMANDS.includes(command)) return Promise.resolve({ activationWarning: null });
    return Promise.resolve(undefined);
  }) as typeof call);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

async function launch() {
  render(<App />);
  await act(async () => {});
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

function calls(command: CommandName) {
  return callMock.mock.calls.filter(([name]) => name === command).length;
}

const heading = (name: string) => screen.queryByRole("heading", { name });

test("an empty profile opens Setup", async () => {
  status = "needsSetup";
  await launch();
  expect(heading("Set up Rentbook")).not.toBeNull();
});

test("a set-up profile opens Unlock", async () => {
  status = "locked";
  await launch();
  expect(heading("Unlock Rentbook")).not.toBeNull();
});

test("a leftover database shows an explanation and offers no delete", async () => {
  handlers.session_state = () =>
    Promise.reject({ kind: "LeftoverDatabase", message: "leftover database" });
  await launch();
  expect(screen.getByRole("alert").textContent).toMatch(/left over from a setup that was\s+interrupted/);
  expect(screen.queryByRole("button")).toBeNull();
});

test("pressing Lock locks the vault and shows Unlock", async () => {
  await launch();
  fireEvent.click(screen.getByRole("button", { name: "Lock" }));
  await act(async () => {});
  expect(calls("lock")).toBe(1);
  expect(heading("Unlock Rentbook")).not.toBeNull();
});

test("a Locked error from a background call while Home is shown moves to Unlock", async () => {
  handlers.record_activity = () => Promise.reject({ kind: "Locked", message: "the vault is locked" });
  await launch();
  fireEvent.keyDown(window, { key: "a" });
  await act(async () => {});
  expect(heading("Unlock Rentbook")).not.toBeNull();
});

test("an auto-lock noticed by the 30 s check moves to Unlock and stops the checks", async () => {
  await launch();
  expect(calls("session_state")).toBe(1);
  status = "locked";
  await advance(30_000);
  expect(calls("session_state")).toBe(2);
  expect(heading("Unlock Rentbook")).not.toBeNull();
  await advance(120_000);
  expect(calls("session_state")).toBe(2);
});

test("no input means no activity is reported, however long Home stays open", async () => {
  await launch();
  await advance(20 * 60_000);
  expect(calls("record_activity")).toBe(0);
});

test("input reports activity at most once every 30 s", async () => {
  await launch();
  for (let i = 0; i < 10; i += 1) {
    fireEvent.keyDown(window, { key: "a" });
    await advance(2_000);
  }
  expect(calls("record_activity")).toBe(1);
  await advance(30_000);
  fireEvent.pointerDown(window);
  expect(calls("record_activity")).toBe(2);
});

test("no activity is reported after locking", async () => {
  await launch();
  fireEvent.click(screen.getByRole("button", { name: "Lock" }));
  await act(async () => {});
  await advance(60_000);
  fireEvent.keyDown(window, { key: "a" });
  fireEvent.wheel(window);
  expect(calls("record_activity")).toBe(0);
});

async function unlockWithPassword() {
  fireEvent.change(screen.getByLabelText("Password"), { target: { value: "correct horse" } });
  fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
  await act(async () => {});
}

test("an activation warning from unlocking is shown on Home and cleared by the next clean unlock", async () => {
  status = "locked";
  handlers.unlock_with_password = () => Promise.resolve({ activationWarning: "leases not activated" });
  await launch();
  await unlockWithPassword();
  expect(heading("Vault unlocked")).not.toBeNull();
  expect(screen.getByRole("alert").textContent).toBe("leases not activated");

  fireEvent.click(screen.getByRole("button", { name: "Lock" }));
  await act(async () => {});
  handlers.unlock_with_password = () => Promise.resolve({ activationWarning: null });
  await unlockWithPassword();
  expect(heading("Vault unlocked")).not.toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});
