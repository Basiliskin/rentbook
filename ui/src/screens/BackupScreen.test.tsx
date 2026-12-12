import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { BackupScreen, type ExportStatus } from "./BackupScreen";

afterEach(cleanup);

const SUCCESS = /Export finished/;

function renderBackup(status: ExportStatus) {
  const onExport = vi.fn();
  render(<BackupScreen status={status} onExport={onExport} />);
  return { onExport };
}

const exportButton = () => screen.getByRole("button") as HTMLButtonElement;

test("before an export the page says what the file holds and how it opens", () => {
  const { onExport } = renderBackup({ kind: "idle" });

  expect(screen.getByText("The file holds all your records and documents.")).not.toBeNull();
  expect(
    screen.getByText(/password you use now, even if you change your password later, or with your 24 recovery words/),
  ).not.toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();

  fireEvent.click(exportButton());
  expect(onExport).toHaveBeenCalledOnce();
});

test("a running export disables the only button and says what waits", () => {
  renderBackup({ kind: "running" });

  expect(exportButton().disabled).toBe(true);
  expect(exportButton().textContent).toBe("Exporting…");
  const note = screen.getByRole("status").textContent;
  expect(note).toContain("Do not quit Rentbook until the export finishes");
  expect(note).toContain("Other actions, including locking, wait until then");
  expect(note).toContain("you will not see the result");
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(screen.queryByText(/%/)).toBeNull();
});

test("a complete export is a success without a warning", () => {
  renderBackup({ kind: "exported", leftOut: [] });

  expect(screen.getByRole("status").textContent).toMatch(SUCCESS);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(exportButton().disabled).toBe(false);
});

test("an export with left-out documents warns, lists each one and claims no success", () => {
  const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
  renderBackup({
    kind: "exported",
    leftOut: [
      { id: 4, originalName: "boiler.pdf", addedAt: "2026-02-03" },
      { id: 9, originalName: "boiler.pdf", addedAt: "2026-05-06" },
    ],
  });

  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("The file was saved, but it is incomplete.");
  const rows = within(alert).getAllByRole("listitem").map((row) => row.textContent);
  expect(rows).toEqual(["boiler.pdf Added 2026-02-03", "boiler.pdf Added 2026-05-06"]);
  expect(screen.queryByText(SUCCESS)).toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  expect(consoleError).not.toHaveBeenCalled();
  consoleError.mockRestore();
});

test("one left-out document is described in the singular", () => {
  renderBackup({
    kind: "exported",
    leftOut: [{ id: 4, originalName: "boiler.pdf", addedAt: "2026-02-03" }],
  });
  expect(screen.getByRole("alert").textContent).toContain("does not hold this document");
});

test("a failed export shows its message and no success", () => {
  renderBackup({ kind: "failed", message: "the disk is full" });

  expect(screen.getByRole("alert").textContent).toBe("the disk is full");
  expect(screen.queryByText(SUCCESS)).toBeNull();
  expect(exportButton().disabled).toBe(false);
});
