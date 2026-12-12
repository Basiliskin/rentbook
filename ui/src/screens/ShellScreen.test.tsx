import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { ArrearsViewDto, BrowseDocumentsDto, ExportVaultDto, OverviewSummaryDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { ShellScreen } from "./ShellScreen";

afterEach(cleanup);

const PAGES = ["Overview", "Properties", "Tenants", "Leases", "Arrears", "Documents", "Backup"];

const SUMMARY: OverviewSummaryDto = {
  monthlyRent: 250000,
  currency: "EUR",
  occupiedUnits: 1,
  totalUnits: 2,
  propertyCount: 1,
  tenantCount: 1,
  attention: [
    {
      kind: "draftToSign",
      leaseId: 3,
      addressLabel: "Main St 1, Springfield",
      unitLabel: "Flat 1",
      tenantNames: ["Ada Lovelace"],
    },
  ],
};

const ARREARS: ArrearsViewDto = {
  currency: "EUR",
  arrears: [
    {
      leaseId: 3,
      overdue: [{ chargeId: 8, pending: false, period: "2026-04", outstanding: 120000, agingDays: 12 }],
    },
  ],
  inCredit: [],
};

const BROWSED: BrowseDocumentsDto = {
  documents: [{ id: 5, originalName: "gas-safety.pdf", size: 900, addedAt: "2026-10-01", viewableMime: "application/pdf", links: [] }],
  records: [],
  unlinkedCount: 1,
  totalCount: 1,
};

function callAnswering(lock: () => Promise<void>, exportVault: () => Promise<ExportVaultDto>) {
  return vi.fn((command: string) => {
    if (command === "lock") return lock();
    if (command === "export_vault") return exportVault();
    if (command === "get_overview_summary") return Promise.resolve(SUMMARY);
    if (command === "get_arrears") return Promise.resolve(ARREARS);
    if (command === "browse_documents") return Promise.resolve(BROWSED);
    return Promise.resolve([]);
  });
}

function renderShell(
  lock: () => Promise<void>,
  activationWarning: string | null = null,
  exportVault: () => Promise<ExportVaultDto> = () => new Promise(() => {}),
) {
  const call = callAnswering(lock, exportVault);
  const callRaw = vi.fn();
  const onLocked = vi.fn();
  render(
    <ShellScreen
      call={call as unknown as Call}
      callRaw={callRaw as unknown as RawCall}
      activationWarning={activationWarning}
      onLocked={onLocked}
    />,
  );
  return { call, onLocked };
}

const pageTitle = () => screen.getByRole("heading", { level: 1 }).textContent;
const screenHeading = (name: string) => screen.findByRole("heading", { level: 2, name });
const navButton = (name: string) =>
  within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name });

function expectActivePage(name: string) {
  for (const page of PAGES) {
    expect(navButton(page).getAttribute("aria-current")).toBe(page === name ? "page" : null);
  }
  expect(pageTitle()).toBe(name);
  expect(screen.getByText(`Rentbook / ${name}`)).not.toBeNull();
}

test("Lock now locks the vault and leaves the shell", async () => {
  const { call, onLocked } = renderShell(() => Promise.resolve());
  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
  await vi.waitFor(() => expect(onLocked).toHaveBeenCalledOnce());
  expect(call).toHaveBeenCalledWith("lock");
});

test("Lock now on an already locked vault still leaves the shell", async () => {
  const { onLocked } = renderShell(() =>
    Promise.reject({ kind: "Locked", message: "the vault is locked" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
  await vi.waitFor(() => expect(onLocked).toHaveBeenCalledOnce());
});

test("a failed lock stays on the shell and says so", async () => {
  const { onLocked } = renderShell(() =>
    Promise.reject({ kind: "Internal", message: "could not lock" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
  expect((await screen.findByRole("alert")).textContent).toBe("could not lock");
  expect(onLocked).not.toHaveBeenCalled();
  expect(pageTitle()).toBe("Overview");
});

test("an activation warning is shown as an alert above the page", () => {
  renderShell(() => Promise.resolve(), "leases not activated");
  expect(screen.getByRole("alert").textContent).toBe("leases not activated");
});

test("no activation warning means no alert", async () => {
  renderShell(() => Promise.resolve());
  await screen.findByText("Needs your attention");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("the shell shows the vault badge, its idle note and a plain Lock now button", () => {
  renderShell(() => new Promise(() => {}));
  expect(screen.getByText("Vault unlocked")).not.toBeNull();
  expect(screen.getByText("Auto-locks after 15 min idle")).not.toBeNull();
  expect(screen.getByRole("button", { name: "Lock now" }).getAttribute("type")).toBe("button");
});

test("the shell opens on Overview", async () => {
  const { call } = renderShell(() => new Promise(() => {}));
  expectActivePage("Overview");
  expect(await screen.findByText("2500.00 EUR")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("get_overview_summary");
});

test("the Properties nav item switches to the Properties page", async () => {
  const { call } = renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Properties"));

  expectActivePage("Properties");
  expect(await screenHeading("Properties")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("list_properties");
});

test("Open on an attention item switches to its page", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(await screen.findByRole("button", { name: /Open/ }));

  expectActivePage("Leases");
  expect(await screenHeading("Leases")).not.toBeNull();
});

test("the Tenants nav item switches to the Tenants page", async () => {
  const { call } = renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Tenants"));

  expectActivePage("Tenants");
  expect(await screenHeading("Tenants")).not.toBeNull();
  expect(screen.queryByRole("heading", { level: 2, name: "Properties" })).toBeNull();
  expect(call).toHaveBeenCalledWith("list_tenants");
});

test("the Leases nav item switches to the Leases page", async () => {
  const { call } = renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Leases"));

  expectActivePage("Leases");
  expect(await screenHeading("Leases")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("list_leases");
});

test("the Arrears nav item switches to the Arrears page", async () => {
  const { call } = renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Arrears"));

  expectActivePage("Arrears");
  expect(await screenHeading("Arrears")).not.toBeNull();
  expect(await screen.findByText("12 days overdue")).not.toBeNull();
  expect(screen.getByText("1200.00 EUR")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("get_arrears");
});

test("the Documents nav item switches to the Documents page", async () => {
  const { call } = renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Documents"));

  expectActivePage("Documents");
  expect(await screenHeading("Documents")).not.toBeNull();
  expect(await screen.findByText("gas-safety.pdf")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("browse_documents", {
    search: null,
    unlinkedOnly: false,
    recordKind: null,
    recordId: null,
  });
});

test("going back to Overview moves the breadcrumb and title with it", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Leases"));
  fireEvent.click(navButton("Overview"));

  expectActivePage("Overview");
  expect(await screen.findByText("Needs your attention")).not.toBeNull();
});

const headerAction = () => screen.queryByRole("button", { name: "+ Add property" });

test("the Properties page offers '+ Add property' in the header and Overview does not", async () => {
  renderShell(() => new Promise(() => {}));
  expect(headerAction()).toBeNull();
  fireEvent.click(navButton("Properties"));
  expect(headerAction()).not.toBeNull();
});

test("'+ Add property' opens the Add property panel, and again after it is closed", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Properties"));
  await screenHeading("Properties");

  fireEvent.click(headerAction() as HTMLElement);
  expect(await screen.findByRole("dialog", { name: "Add property" })).not.toBeNull();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();

  fireEvent.click(headerAction() as HTMLElement);
  expect(await screen.findByRole("dialog", { name: "Add property" })).not.toBeNull();
});

test("coming back to Properties after using '+ Add property' opens no panel by itself", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Properties"));
  fireEvent.click(headerAction() as HTMLElement);
  await screen.findByRole("dialog", { name: "Add property" });
  fireEvent.keyDown(window, { key: "Escape" });

  fireEvent.click(navButton("Overview"));
  fireEvent.click(navButton("Properties"));
  await screenHeading("Properties");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the Tenants page offers '+ Add tenant' in the header, which opens the Add tenant panel", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Tenants"));
  await screenHeading("Tenants");
  expect(headerAction()).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "+ Add tenant" }));
  expect(await screen.findByRole("dialog", { name: "Add tenant" })).not.toBeNull();
});

test("the Leases page offers '+ Draft lease' in the header, which opens the Draft lease panel", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Leases"));
  await screenHeading("Leases");
  expect(screen.queryByRole("button", { name: "+ Add tenant" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "+ Draft lease" }));
  expect(await screen.findByRole("dialog", { name: "Draft lease" })).not.toBeNull();
});

function openBackup(exportVault: () => Promise<ExportVaultDto>) {
  const { call } = renderShell(() => new Promise(() => {}), null, exportVault);
  fireEvent.click(navButton("Backup"));
  return { exportCalls: () => call.mock.calls.filter(([command]) => command === "export_vault").length };
}

function pendingExport() {
  let finish!: (result: ExportVaultDto) => void;
  const result = new Promise<ExportVaultDto>((resolve) => {
    finish = resolve;
  });
  return { exportVault: () => result, finish };
}

const exportButton = () => screen.getByRole("button", { name: /^Export/ }) as HTMLButtonElement;

const LEFT_OUT: ExportVaultDto = {
  kind: "exported",
  leftOut: [{ id: 4, originalName: "boiler.pdf", addedAt: "2026-02-03" }],
};

test("the Backup nav item switches to the Backup page", () => {
  const { exportCalls } = openBackup(() => new Promise(() => {}));

  expectActivePage("Backup");
  expect(exportButton().textContent).toBe("Export");
  expect(exportCalls()).toBe(0);
});

test("two quick clicks on Export start one export", () => {
  const { exportCalls } = openBackup(() => new Promise(() => {}));
  const button = exportButton();
  act(() => {
    button.click();
    button.click();
  });

  expect(exportCalls()).toBe(1);
  expect(exportButton().disabled).toBe(true);
});

test("a running export and then its result survive switching pages", async () => {
  const { exportVault, finish } = pendingExport();
  const { exportCalls } = openBackup(exportVault);
  fireEvent.click(exportButton());

  fireEvent.click(navButton("Overview"));
  fireEvent.click(navButton("Backup"));
  expect(exportButton().disabled).toBe(true);
  expect(screen.getByRole("status").textContent).toContain("Do not quit Rentbook");

  fireEvent.click(navButton("Overview"));
  await act(async () => finish(LEFT_OUT));
  fireEvent.click(navButton("Backup"));
  expect(screen.getByRole("alert").textContent).toContain("boiler.pdf Added 2026-02-03");
  expect(exportButton().disabled).toBe(false);

  fireEvent.click(navButton("Overview"));
  fireEvent.click(navButton("Backup"));
  expect(screen.getByRole("alert").textContent).toContain("boiler.pdf");
  expect(exportCalls()).toBe(1);
});

test("a new export removes the previous result, and a cancel shows no message", async () => {
  const { exportVault, finish } = pendingExport();
  const answers = [() => Promise.resolve(LEFT_OUT), exportVault];
  openBackup(() => answers.shift()!());
  fireEvent.click(exportButton());
  await screen.findByRole("alert");

  fireEvent.click(exportButton());
  expect(screen.queryByRole("alert")).toBeNull();

  await act(async () => finish({ kind: "cancelled" }));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  expect(exportButton().disabled).toBe(false);
});

test("a failed export shows the command's message and can be tried again", async () => {
  const { exportCalls } = openBackup(() =>
    Promise.reject({ kind: "Internal", message: "could not write the file" }),
  );
  fireEvent.click(exportButton());

  expect((await screen.findByRole("alert")).textContent).toBe("could not write the file");
  fireEvent.click(exportButton());
  expect(exportCalls()).toBe(2);
  await screen.findByRole("alert");
});
