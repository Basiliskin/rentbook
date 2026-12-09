import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CommandName, OverviewSummaryDto, SessionStatus } from "../ipc/contract";
import { App } from "../App";

vi.mock("../ipc/invoke", () => ({ call: vi.fn() }));
const { call } = await import("../ipc/invoke");
const callMock = vi.mocked(call);

type Handlers = Partial<Record<CommandName, () => Promise<unknown>>>;

let status: SessionStatus;
let handlers: Handlers;

const OPENING_COMMANDS: CommandName[] = ["confirm_setup", "unlock_with_password", "set_new_password"];

const EMPTY_SUMMARY: OverviewSummaryDto = {
  monthlyRent: 0,
  currency: "EUR",
  occupiedUnits: 0,
  totalUnits: 0,
  propertyCount: 0,
  tenantCount: 0,
  attention: [],
};

beforeEach(() => {
  vi.useFakeTimers();
  status = "locked";
  handlers = {};
  callMock.mockReset();
  callMock.mockImplementation(((command: CommandName) => {
    const handler = handlers[command];
    if (handler) return handler();
    if (command === "session_state") return Promise.resolve(status);
    if (command === "list_properties") return Promise.resolve([]);
    if (command === "get_overview_summary") return Promise.resolve(EMPTY_SUMMARY);
    if (OPENING_COMMANDS.includes(command)) return Promise.resolve({ activationWarning: null });
    return Promise.resolve(undefined);
  }) as typeof call);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const WORDS = Array.from({ length: 24 }, (_, i) => `word${i + 1}`).join(" ");

const heading = (name: string) => screen.queryByRole("heading", { name });
const commandsCalled = () => callMock.mock.calls.map(([name]) => name);
const calls = (command: CommandName) => commandsCalled().filter((name) => name === command).length;

async function settle() {
  await act(async () => {});
}

async function launch() {
  render(<App />);
  await settle();
}

async function openRecovery() {
  await launch();
  fireEvent.click(screen.getByRole("button", { name: "Use recovery words" }));
  await settle();
}

function wordsField() {
  return screen.getByLabelText(/Recovery words/) as HTMLTextAreaElement;
}

async function submitWords(words = WORDS) {
  fireEvent.change(wordsField(), { target: { value: words } });
  fireEvent.click(screen.getByRole("button", { name: "Open with recovery words" }));
  await settle();
}

function passwordFields() {
  return {
    password: screen.getByLabelText("New password") as HTMLInputElement,
    repeated: screen.getByLabelText("Repeat new password") as HTMLInputElement,
  };
}

async function submitNewPassword(password: string, repeated = password) {
  const fields = passwordFields();
  fireEvent.change(fields.password, { target: { value: password } });
  fireEvent.change(fields.repeated, { target: { value: repeated } });
  fireEvent.click(screen.getByRole("button", { name: "Save new password" }));
  await settle();
  return fields;
}

test("recovery words then a matching new password reach Home", async () => {
  await openRecovery();
  await submitWords();
  expect(heading("Choose a new password")).not.toBeNull();
  expect(screen.queryByText("Vault unlocked")).toBeNull();

  await submitNewPassword("new secret");

  expect(screen.queryByText("Vault unlocked")).not.toBeNull();
  expect(callMock).toHaveBeenCalledWith("recover_with_words", { words: WORDS });
  expect(callMock).toHaveBeenCalledWith("set_new_password", { newPassword: "new secret" });
  const order = commandsCalled();
  expect(order.indexOf("recover_with_words")).toBeLessThan(order.indexOf("set_new_password"));
});

test("an empty new password is refused before Rust is asked", async () => {
  await openRecovery();
  await submitWords();
  await submitNewPassword("");
  expect(screen.getByRole("alert").textContent).toMatch(/Type a new password/);
  expect(calls("set_new_password")).toBe(0);
  expect(heading("Choose a new password")).not.toBeNull();
});

test("two different new passwords are refused before Rust is asked, including a trailing space", async () => {
  await openRecovery();
  await submitWords();
  const fields = await submitNewPassword("new secret", "other secret");
  expect(screen.getByRole("alert").textContent).toMatch(/not the same/);
  expect(fields.password.value).toBe("");
  expect(fields.repeated.value).toBe("");

  await submitNewPassword("new secret", "new secret ");
  expect(screen.getByRole("alert").textContent).toMatch(/not the same/);
  expect(calls("set_new_password")).toBe(0);
});

test("launching while the vault is in the Recovered state shows the new-password step", async () => {
  status = "recovered";
  await launch();
  expect(heading("Choose a new password")).not.toBeNull();
  expect(screen.queryByText("Vault unlocked")).toBeNull();
  expect(heading("Unlock Rentbook")).toBeNull();
});

test("the 30 s check during the new-password step stays there and never skips to Home", async () => {
  await openRecovery();
  await submitWords();
  status = "recovered";
  await act(async () => {
    await vi.advanceTimersByTimeAsync(30_000);
  });
  expect(calls("session_state")).toBe(2);
  expect(heading("Choose a new password")).not.toBeNull();
  expect(screen.queryByText("Vault unlocked")).toBeNull();
});

test("an auto-lock during the new-password step is noticed and shows Unlock", async () => {
  await openRecovery();
  await submitWords();
  status = "locked";
  await act(async () => {
    await vi.advanceTimersByTimeAsync(30_000);
  });
  expect(heading("Unlock Rentbook")).not.toBeNull();
});

test("typing during the new-password step reports activity", async () => {
  await openRecovery();
  await submitWords();
  fireEvent.keyDown(window, { key: "a" });
  expect(calls("record_activity")).toBe(1);
});

test("a rejected new password shows its error and stays on the new-password step", async () => {
  handlers.set_new_password = () =>
    Promise.reject({ kind: "Storage", message: "the vault files could not be read or written" });
  await openRecovery();
  await submitWords();
  await submitNewPassword("new secret");
  expect(screen.getByRole("alert").textContent).toMatch(/could not be read or written/);
  expect(heading("Choose a new password")).not.toBeNull();
  expect(screen.queryByText("Vault unlocked")).toBeNull();
});

test("a Locked error while saving the new password shows Unlock", async () => {
  handlers.set_new_password = () => Promise.reject({ kind: "Locked", message: "the vault is locked" });
  await openRecovery();
  await submitWords();
  await submitNewPassword("new secret");
  expect(heading("Unlock Rentbook")).not.toBeNull();
});

test("Back on the new-password step locks the vault before Unlock appears", async () => {
  let unlockShownWhenLocking: boolean | null = null;
  handlers.lock = () => {
    unlockShownWhenLocking = heading("Unlock Rentbook") !== null;
    return Promise.resolve(undefined);
  };
  await openRecovery();
  await submitWords();
  fireEvent.change(passwordFields().password, { target: { value: "half typed" } });
  fireEvent.click(screen.getByRole("button", { name: "Back to unlock" }));
  await settle();
  expect(calls("lock")).toBe(1);
  expect(unlockShownWhenLocking).toBe(false);
  expect(heading("Unlock Rentbook")).not.toBeNull();
});

test("Unlock offers recovery, and Back from the words step returns without locking", async () => {
  await openRecovery();
  expect(heading("Open with recovery words")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Back to unlock" }));
  await settle();
  expect(heading("Unlock Rentbook")).not.toBeNull();
  expect(calls("lock")).toBe(0);
  expect(screen.queryByRole("alert")).toBeNull();
});

const WORD_ERRORS = [
  {
    kind: "WrongRecoveryKey",
    message: "wrong recovery key",
    shows: /do not open this Rentbook/,
  },
  {
    kind: "WrongWordCount",
    message: "expected 24 recovery words, got 23",
    shows: /exactly 24 words; you typed 23/,
  },
  {
    kind: "UnknownRecoveryWord",
    message: "recovery word 7 is not in the word list",
    shows: /Word 7 is not a recovery word/,
  },
  {
    kind: "BadRecoveryChecksum",
    message: "recovery words do not pass their checksum",
    shows: /do not form a valid key/,
  },
] as const;

test.each(WORD_ERRORS)("$kind shows its own message and stays on the words step", async (error) => {
  handlers.recover_with_words = () => Promise.reject({ kind: error.kind, message: error.message });
  await openRecovery();
  await submitWords();
  const shown = screen.getByRole("alert").textContent ?? "";
  expect(shown).toMatch(error.shows);
  for (const other of WORD_ERRORS.filter((candidate) => candidate !== error)) {
    expect(shown).not.toMatch(other.shows);
  }
  expect(heading("Open with recovery words")).not.toBeNull();
  expect(wordsField().value).toBe("");
  expect(calls("set_new_password")).toBe(0);
});

test("an activation warning from saving the new password is shown on Home", async () => {
  handlers.set_new_password = () => Promise.resolve({ activationWarning: "leases not activated" });
  await openRecovery();
  await submitWords();
  await submitNewPassword("new secret");
  expect(screen.queryByText("Vault unlocked")).not.toBeNull();
  expect(screen.getByRole("alert").textContent).toBe("leases not activated");
});
