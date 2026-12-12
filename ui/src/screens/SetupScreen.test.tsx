import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { SetupScreen } from "./SetupScreen";

afterEach(cleanup);

const WORDS = Array.from({ length: 24 }, (_, index) => `word${index + 1}`);

const OPENED = { activationWarning: null };

function renderSetup(confirm: () => Promise<unknown> = () => Promise.resolve(OPENED)) {
  const call = vi.fn((command: string) =>
    command === "begin_setup" ? Promise.resolve([...WORDS]) : confirm(),
  );
  const onUnlocked = vi.fn();
  const onImported = vi.fn();
  render(
    <SetupScreen
      call={call as unknown as Call}
      onUnlocked={onUnlocked}
      onImported={onImported}
    />,
  );
  return { call, onUnlocked, onImported };
}

function passwordFields() {
  return [screen.getByLabelText("Password"), screen.getByLabelText("Password again")] as HTMLInputElement[];
}

function submitPasswords(first: string, second: string) {
  const [password, repeated] = passwordFields();
  fireEvent.change(password, { target: { value: first } });
  fireEvent.change(repeated, { target: { value: second } });
  fireEvent.click(screen.getByRole("button", { name: "Create vault" }));
}

function wordsField() {
  return screen.getByLabelText(/Type all 24 recovery words/) as HTMLTextAreaElement;
}

async function reachTypeBack() {
  submitPasswords("correct horse", "correct horse");
  await screen.findByText("word1");
  fireEvent.click(screen.getByRole("button", { name: "I have written them down" }));
}

test("different passwords show an error and never start setup", () => {
  const { call } = renderSetup();
  submitPasswords("correct horse", "correct hose");
  expect(screen.getByRole("alert").textContent).toMatch(/passwords are different/);
  expect(call).not.toHaveBeenCalled();
});

test("offers exactly ILS, USD and EUR", () => {
  renderSetup();
  const options = screen.getAllByRole("option").map((option) => option.textContent);
  expect(options).toEqual(["ILS", "USD", "EUR"]);
});

test("happy path shows the words once, removes them, and confirms the typed words", async () => {
  const { call, onUnlocked } = renderSetup();
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "USD" } });
  submitPasswords("correct horse", "correct horse");
  expect(passwordFields().every((field) => field.value === "")).toBe(true);

  for (const word of WORDS) {
    expect(await screen.findByText(word)).toBeDefined();
  }
  expect(call).toHaveBeenCalledWith("begin_setup", { currency: "USD", password: "correct horse" });
  expect(screen.queryByRole("button", { name: /copy|print|download/i })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "I have written them down" }));
  for (const word of WORDS) {
    expect(screen.queryByText(word)).toBeNull();
  }

  fireEvent.change(wordsField(), { target: { value: WORDS.join(" ") } });
  fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
  expect(wordsField().value).toBe("");
  await vi.waitFor(() => expect(onUnlocked).toHaveBeenCalledWith(null));
  expect(call).toHaveBeenCalledWith("confirm_setup", { typedWords: WORDS.join(" ") });
});

test("a word mismatch keeps the type-back step and retries confirm only", async () => {
  const confirm = vi
    .fn<() => Promise<unknown>>()
    .mockRejectedValueOnce({ kind: "NotConfirmed", message: "the recovery words do not match" })
    .mockResolvedValueOnce(OPENED);
  const { call, onUnlocked } = renderSetup(confirm);
  await reachTypeBack();

  fireEvent.change(wordsField(), { target: { value: "wrong words" } });
  fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/do not match the 24 recovery words/);
  expect(onUnlocked).not.toHaveBeenCalled();

  fireEvent.change(wordsField(), { target: { value: WORDS.join(" ") } });
  fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
  await vi.waitFor(() => expect(onUnlocked).toHaveBeenCalledOnce());
  const commands = call.mock.calls.map(([command]) => command);
  expect(commands).toEqual(["begin_setup", "confirm_setup", "confirm_setup"]);
});

test("the words field resists autofill and spellcheck", async () => {
  renderSetup();
  await reachTypeBack();
  expect(wordsField().getAttribute("autocomplete")).toBe("off");
  expect(wordsField().getAttribute("spellcheck")).toBe("false");
});

test("an activation warning from confirming setup is handed on", async () => {
  const { onUnlocked } = renderSetup(() => Promise.resolve({ activationWarning: "leases not activated" }));
  await reachTypeBack();
  fireEvent.change(wordsField(), { target: { value: WORDS.join(" ") } });
  fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
  await vi.waitFor(() => expect(onUnlocked).toHaveBeenCalledWith("leases not activated"));
});

const importOffer = () => screen.queryByRole("button", { name: "Import an export file" });

test("import is offered beside the password step and never beside the recovery words", async () => {
  renderSetup();
  expect(importOffer()).not.toBeNull();

  submitPasswords("correct horse", "correct horse");
  await screen.findByText("word1");
  expect(importOffer()).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "I have written them down" }));
  expect(wordsField()).not.toBeNull();
  expect(importOffer()).toBeNull();
});

test("import cannot be opened while the vault is being created", () => {
  renderSetup();
  submitPasswords("correct horse", "correct horse");
  expect((importOffer() as HTMLButtonElement).disabled).toBe(true);
});

test("going to import and back leaves no password or error behind", async () => {
  const call = vi.fn(() => Promise.reject({ kind: "Validation", message: "that file cannot be used" }));
  render(<SetupScreen call={call as unknown as Call} onUnlocked={vi.fn()} onImported={vi.fn()} />);
  submitPasswords("correct horse", "correct hose");
  expect(screen.getByRole("alert").textContent).toMatch(/passwords are different/);
  fireEvent.change(passwordFields()[0], { target: { value: "half typed" } });

  fireEvent.click(importOffer() as HTMLButtonElement);
  expect(screen.getByRole("heading", { name: "Import an export file" })).not.toBeNull();
  expect(screen.queryByRole("heading", { name: "Set up Rentbook" })).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Choose a file" }));
  expect((await screen.findByRole("alert")).textContent).toBe("that file cannot be used");

  fireEvent.click(screen.getByRole("button", { name: "Back to setup" }));
  expect(screen.getByRole("heading", { name: "Set up Rentbook" })).not.toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(passwordFields().every((field) => field.value === "")).toBe(true);
  expect(call.mock.calls).toEqual([["choose_import_file"]]);
});
