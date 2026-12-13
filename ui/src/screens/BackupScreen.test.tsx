import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { BackupScreen, type BackupActions, type ExportStatus } from "./BackupScreen";

afterEach(cleanup);

const SUCCESS = /Export finished/;
const FILE = "export-2026-03-01.rentbook";

type SafetyCopyAnswer = boolean | "fails" | "pending";

function callAnswering(safetyCopy: SafetyCopyAnswer) {
  return vi.fn((command: string) => {
    if (command === "has_safety_copy") {
      if (safetyCopy === "fails") return Promise.reject({ kind: "Storage", message: "the disk could not be read" });
      if (safetyCopy === "pending") return new Promise(() => {});
      return Promise.resolve(safetyCopy);
    }
    if (command === "choose_import_file") return Promise.resolve(FILE);
    return Promise.reject({ kind: "Internal", message: `unexpected ${command}` });
  });
}

function renderBackup(overrides: Partial<BackupActions> = {}, safetyCopy: SafetyCopyAnswer = false) {
  const actions: BackupActions = {
    running: null,
    exportStatus: { kind: "idle" },
    failure: null,
    restoreFile: null,
    onRestoreFileChosen: vi.fn(),
    onExport: vi.fn(),
    onRestore: vi.fn(),
    onGoBack: vi.fn(),
    onDeleteSafetyCopy: vi.fn(() => Promise.resolve(true)),
    ...overrides,
  };
  const call = callAnswering(safetyCopy);
  render(<BackupScreen call={call as unknown as Call} actions={actions} />);
  return { actions, call };
}

function renderExport(status: ExportStatus, running = false) {
  return renderBackup({ exportStatus: status, running: running ? "export" : null });
}

const button = (name: string | RegExp) => screen.getByRole("button", { name }) as HTMLButtonElement;
const exportButton = () => button(/^Export/);
const settle = () => act(async () => {});

test("before an export the page says what the file holds and how it opens", async () => {
  const { actions } = renderExport({ kind: "idle" });
  await settle();

  expect(screen.getByText("The file holds all your records and documents.")).not.toBeNull();
  expect(
    screen.getByText(/password you use now, even if you change your password later, or with your 24 recovery words/),
  ).not.toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();

  fireEvent.click(exportButton());
  expect(actions.onExport).toHaveBeenCalledOnce();
});

test("a running export disables every action and says what waits", async () => {
  renderBackup({ running: "export", restoreFile: FILE }, true);
  await settle();

  expect(exportButton().textContent).toBe("Exporting…");
  for (const name of [/^Export/, "Choose another file", "Continue", "Go back to the safety copy", "Delete the safety copy"]) {
    expect(button(name).disabled).toBe(true);
  }
  const note = screen.getByRole("status").textContent;
  expect(note).toContain("Do not quit Rentbook until the export finishes");
  expect(note).toContain("Other actions, including locking, wait until then");
  expect(note).toContain("you will not see the result");
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(screen.queryByText(/%/)).toBeNull();
});

test.each([
  ["restore", "Do not quit Rentbook until the restore finishes"],
  ["goBack", "Do not quit Rentbook until it has gone back to the safety copy"],
  ["delete", "Do not quit Rentbook until the safety copy is deleted"],
] as const)("while a %s runs the page says not to quit and export waits", async (running, note) => {
  renderBackup({ running }, true);
  await settle();

  expect(screen.getByRole("status").textContent).toContain(note);
  expect(exportButton().disabled).toBe(true);
  expect(button("Go back to the safety copy").disabled).toBe(true);
});

test("a complete export is a success without a warning", async () => {
  renderExport({ kind: "exported", leftOut: [] });
  await settle();

  expect(screen.getByRole("status").textContent).toMatch(SUCCESS);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(exportButton().disabled).toBe(false);
});

test("an export with left-out documents warns, lists each one and claims no success", async () => {
  const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
  renderExport({
    kind: "exported",
    leftOut: [
      { id: 4, originalName: "boiler.pdf", addedAt: "2026-02-03" },
      { id: 9, originalName: "boiler.pdf", addedAt: "2026-05-06" },
    ],
  });
  await settle();

  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("The file was saved, but it is incomplete.");
  const rows = within(alert).getAllByRole("listitem").map((row) => row.textContent);
  expect(rows).toEqual(["boiler.pdf Added 2026-02-03", "boiler.pdf Added 2026-05-06"]);
  expect(screen.queryByText(SUCCESS)).toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  expect(consoleError).not.toHaveBeenCalled();
  consoleError.mockRestore();
});

test("one left-out document is described in the singular", async () => {
  renderExport({ kind: "exported", leftOut: [{ id: 4, originalName: "boiler.pdf", addedAt: "2026-02-03" }] });
  await settle();
  expect(screen.getByRole("alert").textContent).toContain("does not hold this document");
});

test("a failed export shows its message and no success", async () => {
  renderExport({ kind: "failed", message: "the disk is full" });
  await settle();

  expect(screen.getByRole("alert").textContent).toBe("the disk is full");
  expect(screen.queryByText(SUCCESS)).toBeNull();
  expect(exportButton().disabled).toBe(false);
});

const passwordField = () => screen.getByLabelText("Password from when the file was made") as HTMLInputElement;
const phraseField = () => screen.getByLabelText(/to replace your records with this file/) as HTMLInputElement;
const nestedForms = () => document.querySelectorAll("form form").length;

test("choosing a file reports its name to the shell", async () => {
  const { actions, call } = renderBackup();
  fireEvent.click(button("Choose a file"));
  await settle();

  expect(call).toHaveBeenCalledWith("choose_import_file");
  expect(actions.onRestoreFileChosen).toHaveBeenCalledWith(FILE);
});

test("restore asks for a file and a secret before it goes on", async () => {
  renderBackup();
  await settle();
  fireEvent.change(passwordField(), { target: { value: "old secret" } });
  expect(button("Continue").disabled).toBe(true);
});

test("pressing Enter in the password field shows the warning and restores nothing", async () => {
  const { actions } = renderBackup({ restoreFile: FILE });
  await settle();
  fireEvent.change(passwordField(), { target: { value: "old secret" } });
  fireEvent.submit(passwordField().form!);

  const warning = screen.getByText(/Everything in Rentbook now is replaced by/).closest(".backup-warning")!;
  expect(warning.textContent).toContain(`replaced by ${FILE}`);
  expect(warning.textContent).toContain("an earlier safety copy is deleted");
  expect(warning.textContent).toContain("opens with the password Rentbook had when the file was made");
  expect(actions.onRestore).not.toHaveBeenCalled();
  expect(nestedForms()).toBe(0);
});

test("restore is sent only after the exact phrase, with the typed secret", async () => {
  const { actions } = renderBackup({ restoreFile: FILE });
  await settle();
  fireEvent.change(passwordField(), { target: { value: "old secret" } });
  fireEvent.click(button("Continue"));

  for (const typed of ["replace my record", "Replace my records", "replace my records "]) {
    fireEvent.change(phraseField(), { target: { value: typed } });
    expect(button("Restore").disabled).toBe(true);
    fireEvent.submit(phraseField().form!);
  }
  expect(actions.onRestore).not.toHaveBeenCalled();

  fireEvent.change(phraseField(), { target: { value: "replace my records" } });
  fireEvent.click(button("Restore"));
  expect(actions.onRestore).toHaveBeenCalledExactlyOnceWith("password", "old secret");
  expect(passwordField().value).toBe("");
  expect(screen.getByText(`Chosen file: ${FILE}`)).not.toBeNull();
});

test("restore with the recovery words names them in the warning and sends them", async () => {
  const { actions } = renderBackup({ restoreFile: FILE });
  await settle();
  fireEvent.click(within(screen.getByRole("form", { name: "Restore from an export file" })).getByLabelText("The 24 recovery words"));
  fireEvent.change(screen.getByLabelText("Recovery words, in order, separated by spaces"), {
    target: { value: "alpha beta gamma" },
  });
  fireEvent.click(button("Continue"));

  expect(screen.getByText(/the 24 recovery words you typed/)).not.toBeNull();
  fireEvent.change(phraseField(), { target: { value: "replace my records" } });
  fireEvent.click(button("Restore"));
  expect(actions.onRestore).toHaveBeenCalledExactlyOnceWith("words", "alpha beta gamma");
});

test("cancel on the warning sends nothing and returns to the first step with the file kept", async () => {
  const { actions } = renderBackup({ restoreFile: FILE });
  await settle();
  fireEvent.change(passwordField(), { target: { value: "old secret" } });
  fireEvent.click(button("Continue"));
  fireEvent.change(phraseField(), { target: { value: "replace my records" } });
  fireEvent.click(button("Cancel"));

  expect(actions.onRestore).not.toHaveBeenCalled();
  expect(screen.getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(passwordField().value).toBe("");
});

test("a restore failure is shown beside the restore form", async () => {
  renderBackup({ restoreFile: FILE, failure: { task: "restore", message: "That password does not open the chosen file." } });
  await settle();

  const restore = screen.getByRole("region", { name: "Restore from an export file" });
  expect(within(restore).getByRole("alert").textContent).toBe("That password does not open the chosen file.");
  expect(within(restore).getByText(`Chosen file: ${FILE}`)).not.toBeNull();
});

test("without a safety copy there is no card", async () => {
  renderBackup({}, false);
  await settle();

  expect(screen.queryByRole("heading", { name: "Safety copy" })).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("while the safety copy question is open the page claims nothing about it", async () => {
  renderBackup({}, "pending");
  await settle();

  expect(screen.queryByRole("heading", { name: "Safety copy" })).toBeNull();
  expect(screen.queryByText(/no safety copy/i)).toBeNull();
});

test("a failing safety copy check shows its message and keeps export and restore usable", async () => {
  const { actions } = renderBackup({ restoreFile: FILE }, "fails");
  await settle();

  expect(screen.getByRole("alert").textContent).toContain("could not check whether it keeps a safety copy");
  expect(screen.getByRole("alert").textContent).toContain("the disk could not be read");
  expect(screen.queryByText(/no safety copy/i)).toBeNull();
  fireEvent.click(exportButton());
  expect(actions.onExport).toHaveBeenCalledOnce();
  fireEvent.change(passwordField(), { target: { value: "old secret" } });
  expect(button("Continue").disabled).toBe(false);
});

test("the safety copy card says how the copy opens and claims nothing more", async () => {
  renderBackup({}, true);
  await settle();

  const card = screen.getByRole("region", { name: "Safety copy" });
  expect(card.textContent).toContain("opens with the password it last had, or with its own 24 recovery words");
  expect(card.textContent).not.toMatch(/before the restore|\d{4}-\d{2}-\d{2}/);
});

test("going back asks for the copy's secret, then a plain confirmation, and never window.confirm", async () => {
  const confirm = vi.spyOn(window, "confirm");
  const { actions } = renderBackup({}, true);
  await settle();
  fireEvent.click(button("Go back to the safety copy"));
  const field = screen.getByLabelText("The password the safety copy last had") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "copy secret" } });
  fireEvent.submit(field.form!);

  expect(actions.onGoBack).not.toHaveBeenCalled();
  const question = screen.getByRole("group", { name: "Confirm going back" });
  expect(question.textContent).toContain("The records in use now become the safety copy");
  fireEvent.click(within(question).getByRole("button", { name: "Go back" }));

  expect(actions.onGoBack).toHaveBeenCalledExactlyOnceWith("password", "copy secret");
  expect(confirm).not.toHaveBeenCalled();
  expect(nestedForms()).toBe(0);
  confirm.mockRestore();
});

test("going back with the recovery words sends them, and cancel sends nothing", async () => {
  const { actions } = renderBackup({}, true);
  await settle();
  fireEvent.click(button("Go back to the safety copy"));
  fireEvent.click(button("Cancel"));
  expect(actions.onGoBack).not.toHaveBeenCalled();

  fireEvent.click(button("Go back to the safety copy"));
  const form = screen.getByRole("form", { name: "Go back to the safety copy" });
  fireEvent.click(within(form).getByLabelText("The 24 recovery words"));
  fireEvent.change(within(form).getByLabelText("Recovery words, in order, separated by spaces"), {
    target: { value: "alpha beta" },
  });
  fireEvent.click(within(form).getByRole("button", { name: "Continue" }));
  expect(screen.getByText(/safety copy's 24 recovery words/)).not.toBeNull();
  fireEvent.click(button("Cancel"));
  expect(actions.onGoBack).not.toHaveBeenCalled();
});

test("delete needs the exact phrase, then removes the card and stays on the page", async () => {
  const { actions } = renderBackup({}, true);
  await settle();
  fireEvent.click(button("Delete the safety copy"));
  const phrase = screen.getByLabelText(/to delete it for good/) as HTMLInputElement;
  fireEvent.change(phrase, { target: { value: "delete the safety" } });
  fireEvent.submit(phrase.form!);
  expect(actions.onDeleteSafetyCopy).not.toHaveBeenCalled();

  fireEvent.change(phrase, { target: { value: "delete the safety copy" } });
  fireEvent.click(button("Delete"));
  await settle();

  expect(actions.onDeleteSafetyCopy).toHaveBeenCalledOnce();
  expect(screen.queryByRole("heading", { name: "Safety copy" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Restore from an export file" })).not.toBeNull();
});

test("a failed delete keeps the card and shows the error in it", async () => {
  renderBackup(
    { onDeleteSafetyCopy: vi.fn(() => Promise.resolve(false)), failure: { task: "delete", message: "could not delete" } },
    true,
  );
  await settle();

  const card = screen.getByRole("region", { name: "Safety copy" });
  expect(within(card).getByRole("alert").textContent).toBe("could not delete");
});
