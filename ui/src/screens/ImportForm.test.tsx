import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ImportForm } from "./ImportForm";

afterEach(cleanup);

const FILE = "Rentbook 2026-01-02.rentbook";
const WORDS = Array.from({ length: 24 }, (_, index) => `word${index + 1}`).join(" ");

type Answer = () => Promise<unknown>;

const chooses = (name: string | null): Answer => () => Promise.resolve(name);
const succeeds: Answer = () => Promise.resolve(undefined);
const fails =
  (kind: string, message: string): Answer =>
  () =>
    Promise.reject({ kind, message });

function renderImport(answers: { choose?: Answer[]; import?: Answer[] } = {}) {
  const choose = [...(answers.choose ?? [chooses(FILE)])];
  const imports = [...(answers.import ?? [succeeds])];
  const call = vi.fn((command: CommandName, ..._args: unknown[]) => {
    const answer = command === "choose_import_file" ? choose.shift() : imports.shift();
    if (!answer) throw new Error(`unexpected ${command}`);
    return answer();
  });
  const onImported = vi.fn();
  const onBack = vi.fn();
  render(<ImportForm call={call as unknown as Call} onImported={onImported} onBack={onBack} />);
  const calls = (command: CommandName) =>
    call.mock.calls.filter(([name]) => name === command).length;
  return { call, calls, onImported, onBack };
}

async function press(name: string) {
  fireEvent.click(screen.getByRole("button", { name }));
  await act(async () => {});
}

const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const passwordField = () =>
  screen.getByLabelText("Password from when the file was made") as HTMLInputElement;
const wordsField = () => screen.getByLabelText(/^Recovery words/) as HTMLTextAreaElement;
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });
const useWords = () => fireEvent.click(screen.getByLabelText("The 24 recovery words"));
const usePassword = () => fireEvent.click(screen.getByLabelText("The password"));
const alertText = () => screen.getByRole("alert").textContent;

test("import needs both a file and a secret", async () => {
  renderImport();
  expect(button("Import").disabled).toBe(true);
  type(passwordField(), "correct horse");
  expect(button("Import").disabled).toBe(true);

  await press("Choose a file");
  expect(screen.getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(button("Import").disabled).toBe(false);

  type(passwordField(), "");
  expect(button("Import").disabled).toBe(true);
});

test("a wrong password keeps the file, drops the password and allows a second try", async () => {
  const { call, calls, onImported } = renderImport({
    import: [fails("WrongPassword", "wrong password"), succeeds],
  });
  await press("Choose a file");
  type(passwordField(), "wrong horse");
  await press("Import");
  expect(alertText()).toMatch(/password does not open this file/);
  expect(screen.getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(passwordField().value).toBe("");
  expect(onImported).not.toHaveBeenCalled();

  type(passwordField(), "correct horse");
  await press("Import");
  expect(call).toHaveBeenLastCalledWith("import_vault_with_password", { password: "correct horse" });
  expect(onImported).toHaveBeenCalledOnce();
  expect(passwordField().value).toBe("");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(calls("choose_import_file")).toBe(1);
});

test("a misspelled recovery word is named by position, and a second try succeeds", async () => {
  const { call, calls, onImported } = renderImport({
    import: [fails("UnknownRecoveryWord", "recovery word 7 is not in the word list"), succeeds],
  });
  await press("Choose a file");
  useWords();
  type(wordsField(), "misspelled words");
  await press("Import");
  expect(alertText()).toMatch(/^Word 7 is not a recovery word/);
  expect(screen.getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(wordsField().value).toBe("");

  type(wordsField(), WORDS);
  await press("Import");
  expect(call).toHaveBeenLastCalledWith("import_vault_with_words", { words: WORDS });
  expect(onImported).toHaveBeenCalledOnce();
  expect(wordsField().value).toBe("");
  expect(calls("choose_import_file")).toBe(1);
});

test("closing the open window without choosing changes nothing", async () => {
  renderImport({
    choose: [chooses(FILE), chooses(null)],
    import: [fails("WrongPassword", "wrong password")],
  });
  await press("Choose a file");
  type(passwordField(), "wrong horse");
  await press("Import");
  type(passwordField(), "half typed");
  const before = alertText();

  await press("Choose another file");
  expect(screen.getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(passwordField().value).toBe("half typed");
  expect(alertText()).toBe(before);
});

test("closing the first open window leaves no file chosen", async () => {
  renderImport({ choose: [chooses(null)] });
  await press("Choose a file");
  expect(screen.queryByText(/Chosen file/)).toBeNull();
  expect(button("Choose a file").disabled).toBe(false);
});

test("choosing another file replaces the name and clears the old error", async () => {
  renderImport({
    choose: [chooses(FILE), chooses("other.rentbook")],
    import: [fails("DamagedVault", "the file is damaged or is not a Rentbook export")],
  });
  await press("Choose a file");
  type(passwordField(), "correct horse");
  await press("Import");
  await press("Choose another file");
  expect(screen.getByText("Chosen file: other.rentbook")).not.toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("switching between password and recovery words drops the other secret and the error", async () => {
  renderImport({ import: [fails("WrongPassword", "wrong password")] });
  await press("Choose a file");
  type(passwordField(), "wrong horse");
  await press("Import");
  type(passwordField(), "half typed");

  useWords();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(wordsField().value).toBe("");
  type(wordsField(), WORDS);

  usePassword();
  expect(passwordField().value).toBe("");
  useWords();
  expect(wordsField().value).toBe("");
});

test.each([
  ["a damaged file", "DamagedVault", "the file is damaged or is not a Rentbook export"],
  [
    "a newer version",
    "SchemaTooNew",
    "database schema version 99 is newer than this version of Rentbook supports (10)",
  ],
])("%s shows the command's own message for either secret", async (_case, kind, message) => {
  renderImport({ import: [fails(kind, message), fails(kind, message)] });
  await press("Choose a file");
  type(passwordField(), "correct horse");
  await press("Import");
  expect(alertText()).toBe(message);

  useWords();
  type(wordsField(), WORDS);
  await press("Import");
  expect(alertText()).toBe(message);
});

test("a running import disables every control and says not to quit, and a failure enables them again", async () => {
  let refuse: (failure: unknown) => void = () => {};
  const { onBack } = renderImport({
    import: [() => new Promise((_, reject) => (refuse = reject))],
  });
  await press("Choose a file");
  type(passwordField(), "correct horse");
  await press("Import");

  const controls = () => [
    ...screen.getAllByRole("button"),
    ...screen.getAllByRole("radio"),
    passwordField(),
  ];
  expect(controls()).toHaveLength(6);
  expect(controls().every((control) => control.matches(":disabled"))).toBe(true);
  expect(button("Importing…")).not.toBeNull();
  expect(screen.getByRole("status").textContent).toMatch(/Do not quit Rentbook/);

  await act(async () => refuse({ kind: "Storage", message: "nothing was imported" }));
  expect(alertText()).toBe("nothing was imported");
  expect(screen.queryByRole("status")).toBeNull();
  type(passwordField(), "correct horse");
  expect(controls().some((control) => control.matches(":disabled"))).toBe(false);
  await press("Back to setup");
  expect(onBack).toHaveBeenCalledOnce();
});

test("the form waits while the open window is showing", async () => {
  let close: (name: string | null) => void = () => {};
  renderImport({ choose: [() => new Promise((resolve) => (close = resolve))] });
  await press("Choose a file");
  expect(button("Back to setup").disabled).toBe(true);
  expect(screen.queryByRole("status")).toBeNull();
  await act(async () => close(FILE));
  expect(button("Back to setup").disabled).toBe(false);
});

test("the recovery words field resists autofill, correction and spellcheck", () => {
  renderImport();
  useWords();
  expect(wordsField().getAttribute("autocomplete")).toBe("off");
  expect(wordsField().getAttribute("autocorrect")).toBe("off");
  expect(wordsField().getAttribute("autocapitalize")).toBe("off");
  expect(wordsField().getAttribute("spellcheck")).toBe("false");
});
