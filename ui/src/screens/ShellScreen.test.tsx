import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type {
  ArrearsViewDto,
  BrowseDocumentsDto,
  CommandName,
  ExpensesYearDto,
  ExportVaultDto,
  OverviewSummaryDto,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { ShellScreen } from "./ShellScreen";
import { fakeCall, lease, PROPERTY } from "./leaseFixture";

afterEach(cleanup);

const PAGES = ["Overview", "Properties", "Tenants", "Leases", "Arrears", "Expenses", "Vendors", "Documents", "Backup", "Settings"];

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
  documents: [{ id: 5, originalName: "gas-safety.pdf", size: 900, addedAt: "2026-10-01", viewableMime: "application/pdf", fileType: "pdf", links: [], note: null }],
  records: [],
  evidenceIds: [],
  unlinkedCount: 1,
  totalCount: 1,
  typeCounts: { image: 0, pdf: 1, other: 0 },
};

const EXPENSES: ExpensesYearDto = { year: 2026, years: [2026], expenses: [], totalMinor: 0, currency: "ILS" };

function callAnswering(lock: () => Promise<void>, exportVault: () => Promise<ExportVaultDto>) {
  return vi.fn((command: string) => {
    if (command === "lock") return lock();
    if (command === "export_vault") return exportVault();
    if (command === "get_overview_summary") return Promise.resolve(SUMMARY);
    if (command === "get_arrears") return Promise.resolve(ARREARS);
    if (command === "browse_documents") return Promise.resolve(BROWSED);
    if (command === "list_expenses") return Promise.resolve(EXPENSES);
    if (command === "has_safety_copy") return Promise.resolve(false);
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

const REVIEW_PROPERTY = {
  ...PROPERTY,
  id: 4,
  units: [],
  address: { ...PROPERTY.address, street: "Invented Mill Lane", needsReview: true },
};

const DEEP_LINK_ANSWERS: Record<string, unknown> = {
  get_overview_summary: {
    ...SUMMARY,
    attention: [
      ...SUMMARY.attention,
      { kind: "addressNeedsReview", propertyId: 4, addressLabel: "Invented Mill Lane 1, Haifa", tenantNames: [] },
    ],
  },
  list_properties: [PROPERTY, REVIEW_PROPERTY],
};

function renderDeepLinkShell() {
  const leases = fakeCall([[lease({ id: 1 }), lease({ id: 3, unitId: 11 })]]);
  const call = vi.fn((command: CommandName, args?: unknown) =>
    command in DEEP_LINK_ANSWERS ? Promise.resolve(DEEP_LINK_ANSWERS[command]) : leases(command, args),
  );
  render(<ShellScreen call={call as unknown as Call} callRaw={vi.fn()} activationWarning={null} onLocked={vi.fn()} />);
}

const openOn = async (title: string) => {
  const row = (await screen.findByText(title)).closest("li") as HTMLElement;
  fireEvent.click(within(row).getByRole("button", { name: /Open/ }));
};
const leaseButton = (id: number) =>
  within(screen.getByRole("list", { name: "Leases" })).getByRole("button", { name: `Lease ${id}` });

test("Open on a lease item lands on Leases with that lease selected, and the sidebar forgets it", async () => {
  renderDeepLinkShell();
  await openOn("Draft waiting to be signed");

  expectActivePage("Leases");
  expect(await screen.findByRole("article", { name: "Lease 3" })).not.toBeNull();
  expect(leaseButton(3).getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("dialog")).toBeNull();

  fireEvent.click(navButton("Tenants"));
  fireEvent.click(navButton("Leases"));
  expect(await screen.findByRole("article", { name: "Lease 1" })).not.toBeNull();
  expect(leaseButton(3).getAttribute("aria-pressed")).toBe("false");
});

test("Open on an address item lands on Properties with its Edit address panel, and the sidebar forgets it", async () => {
  renderDeepLinkShell();
  await openOn("Address needs review");

  expectActivePage("Properties");
  const dialog = await screen.findByRole("dialog", { name: "Edit address" });
  expect((within(dialog).getByLabelText("Street") as HTMLInputElement).value).toBe("Invented Mill Lane");

  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.click(navButton("Tenants"));
  fireEvent.click(navButton("Properties"));
  await screen.findByText("Needs review");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("after an Open landing, the sidebar shows Properties and Leases in their default state", async () => {
  renderDeepLinkShell();
  await openOn("Address needs review");
  await screen.findByRole("dialog", { name: "Edit address" });

  fireEvent.click(navButton("Leases"));
  expect(await screen.findByRole("article", { name: "Lease 1" })).not.toBeNull();
  fireEvent.click(navButton("Properties"));
  await screen.findByText("Needs review");
  expect(screen.queryByRole("dialog")).toBeNull();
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
    filter: { search: null, linkedState: "all", records: [], fileTypes: [] },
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

test("the Expenses page offers '+ Record expense' in the header, which opens the Record expense panel", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Expenses"));
  expectActivePage("Expenses");
  await screenHeading("Expenses");
  fireEvent.click(screen.getByRole("button", { name: "+ Record expense" }));
  expect(await screen.findByRole("dialog", { name: "Record expense" })).not.toBeNull();
});

test("the Vendors page offers '+ Add vendor' in the header, which opens the Add vendor panel", async () => {
  renderShell(() => new Promise(() => {}));
  fireEvent.click(navButton("Vendors"));
  expectActivePage("Vendors");
  await screenHeading("Vendors");
  fireEvent.click(screen.getByRole("button", { name: "+ Add vendor" }));
  expect(await screen.findByRole("dialog", { name: "Add vendor" })).not.toBeNull();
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

test("the Settings nav item switches to the Settings page", async () => {
  renderShell(() => Promise.resolve());
  fireEvent.click(navButton("Settings"));

  expectActivePage("Settings");
  expect(await screenHeading("Password")).not.toBeNull();
});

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

const FILE = "export-2026-03-01.rentbook";

type Answer = (args?: Record<string, string>) => Promise<unknown>;

function deferred() {
  let resolve!: () => void;
  let reject!: (failure: unknown) => void;
  const promise = new Promise<void>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { answer: () => promise, resolve, reject };
}

function openBackupWith(answers: Record<string, Answer>, safetyCopy = false) {
  const call = vi.fn((command: string, args?: Record<string, string>) => {
    const answer = answers[command];
    if (answer) return answer(args);
    if (command === "has_safety_copy") return Promise.resolve(safetyCopy);
    if (command === "choose_import_file") return Promise.resolve(FILE);
    if (command === "get_overview_summary") return Promise.resolve(SUMMARY);
    return Promise.resolve([]);
  });
  const onLocked = vi.fn();
  render(
    <ShellScreen
      call={call as unknown as Call}
      callRaw={vi.fn() as unknown as RawCall}
      activationWarning={null}
      onLocked={onLocked}
    />,
  );
  fireEvent.click(navButton("Backup"));
  const sent = (command: string) => call.mock.calls.filter(([name]) => name === command);
  return { call, onLocked, sent };
}

const restoreRegion = () => screen.getByRole("region", { name: "Restore from an export file" });
const safetyCopyRegion = () => screen.findByRole("region", { name: "Safety copy" });
const passwordField = () => screen.getByLabelText("Password from when the file was made") as HTMLInputElement;

async function startRestore(useWords = false) {
  fireEvent.click(within(restoreRegion()).getByRole("button", { name: "Choose a file" }));
  await within(restoreRegion()).findByText(`Chosen file: ${FILE}`);
  if (useWords) {
    fireEvent.click(within(restoreRegion()).getByLabelText("The 24 recovery words"));
    fireEvent.change(within(restoreRegion()).getByLabelText("Recovery words, in order, separated by spaces"), {
      target: { value: "alpha beta gamma" },
    });
  } else {
    fireEvent.change(passwordField(), { target: { value: "old secret" } });
  }
  fireEvent.click(within(restoreRegion()).getByRole("button", { name: "Continue" }));
  fireEvent.change(screen.getByLabelText(/to replace your records with this file/), {
    target: { value: "replace my records" },
  });
  return within(restoreRegion()).getByRole("button", { name: "Restore" }) as HTMLButtonElement;
}

async function startGoBack(useWords = false) {
  const card = await safetyCopyRegion();
  fireEvent.click(within(card).getByRole("button", { name: "Go back to the safety copy" }));
  if (useWords) {
    fireEvent.click(within(card).getByLabelText("The 24 recovery words"));
    fireEvent.change(within(card).getByLabelText("Recovery words, in order, separated by spaces"), {
      target: { value: "delta epsilon" },
    });
  } else {
    fireEvent.change(within(card).getByLabelText("The password the safety copy last had"), {
      target: { value: "copy secret" },
    });
  }
  fireEvent.click(within(card).getByRole("button", { name: "Continue" }));
  fireEvent.click(within(card).getByRole("button", { name: "Go back" }));
}

test("a restore with the password sends the typed password and then shows the unlock screen", async () => {
  const { onLocked, sent } = openBackupWith({ restore_vault_with_password: () => Promise.resolve() });
  fireEvent.click(await startRestore());
  await act(async () => {});

  expect(sent("restore_vault_with_password")).toEqual([["restore_vault_with_password", { password: "old secret" }]]);
  expect(sent("restore_vault_with_words")).toEqual([]);
  expect(onLocked).toHaveBeenCalledOnce();
});

test("a restore with the recovery words sends the typed words", async () => {
  const { onLocked, sent } = openBackupWith({ restore_vault_with_words: () => Promise.resolve() });
  fireEvent.click(await startRestore(true));
  await act(async () => {});

  expect(sent("restore_vault_with_words")).toEqual([["restore_vault_with_words", { words: "alpha beta gamma" }]]);
  expect(onLocked).toHaveBeenCalledOnce();
});

test("a wrong password returns to the first step with the error and the file still chosen", async () => {
  const { onLocked } = openBackupWith({
    restore_vault_with_password: () => Promise.reject({ kind: "WrongPassword", message: "wrong password" }),
  });
  fireEvent.click(await startRestore());

  expect((await within(restoreRegion()).findByRole("alert")).textContent).toBe(
    "That password does not open the chosen file. Type the password Rentbook had when the file was made.",
  );
  expect(within(restoreRegion()).getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(passwordField().value).toBe("");
  expect(onLocked).not.toHaveBeenCalled();
});

test("wrong recovery words for the file speak about the file, not about this Rentbook", async () => {
  openBackupWith({
    restore_vault_with_words: () => Promise.reject({ kind: "WrongRecoveryKey", message: "wrong key" }),
  });
  fireEvent.click(await startRestore(true));

  const message = (await within(restoreRegion()).findByRole("alert")).textContent;
  expect(message).toContain("do not open the chosen file");
  expect(message).not.toContain("this Rentbook");
});

test("a running restore and then its failure survive switching pages", async () => {
  const restore = deferred();
  const { onLocked, sent } = openBackupWith({ restore_vault_with_password: restore.answer });
  fireEvent.click(await startRestore());

  fireEvent.click(navButton("Overview"));
  fireEvent.click(navButton("Backup"));
  expect(screen.getByRole("status").textContent).toContain("Do not quit Rentbook until the restore finishes");
  expect(within(restoreRegion()).getByRole("button", { name: "Restoring…" })).not.toBeNull();
  expect(exportButton().disabled).toBe(true);

  fireEvent.click(navButton("Overview"));
  await act(async () => restore.reject({ kind: "Storage", message: "the export was not restored" }));
  fireEvent.click(navButton("Backup"));

  expect(within(restoreRegion()).getByRole("alert").textContent).toBe("the export was not restored");
  expect(within(restoreRegion()).getByText(`Chosen file: ${FILE}`)).not.toBeNull();
  expect(exportButton().disabled).toBe(false);
  expect(onLocked).not.toHaveBeenCalled();
  expect(sent("restore_vault_with_password")).toHaveLength(1);
});

test("a restore that finishes while another page is open still shows the unlock screen", async () => {
  const restore = deferred();
  const { onLocked } = openBackupWith({ restore_vault_with_password: restore.answer });
  fireEvent.click(await startRestore());
  fireEvent.click(navButton("Overview"));

  await act(async () => restore.resolve());
  expect(onLocked).toHaveBeenCalledOnce();
});

test("while a restore runs no other action can start, and two quick clicks send one restore", async () => {
  const { sent } = openBackupWith({ restore_vault_with_password: () => new Promise(() => {}) }, true);
  const card = await safetyCopyRegion();
  const restoreButton = await startRestore();
  act(() => {
    restoreButton.click();
    restoreButton.click();
  });

  expect(sent("restore_vault_with_password")).toHaveLength(1);
  expect(exportButton().disabled).toBe(true);
  expect(within(card).getByRole("button", { name: "Go back to the safety copy" }).hasAttribute("disabled")).toBe(true);
  expect(within(card).getByRole("button", { name: "Delete the safety copy" }).hasAttribute("disabled")).toBe(true);
  fireEvent.click(exportButton());
  expect(sent("export_vault")).toEqual([]);
});

test("while an export runs, restore cannot be sent", async () => {
  const { sent } = openBackupWith({ export_vault: () => new Promise(() => {}) });
  const restoreButton = await startRestore();
  fireEvent.click(exportButton());

  expect(restoreButton.disabled).toBe(true);
  fireEvent.submit(restoreButton.form!);
  expect(sent("restore_vault_with_password")).toEqual([]);
});

test("going back with the password sends it and then shows the unlock screen", async () => {
  const { onLocked, sent } = openBackupWith({ go_back_with_password: () => Promise.resolve() }, true);
  await startGoBack();
  await act(async () => {});

  expect(sent("go_back_with_password")).toEqual([["go_back_with_password", { password: "copy secret" }]]);
  expect(onLocked).toHaveBeenCalledOnce();
});

test("going back with the recovery words sends them", async () => {
  const { onLocked, sent } = openBackupWith({ go_back_with_words: () => Promise.resolve() }, true);
  await startGoBack(true);
  await act(async () => {});

  expect(sent("go_back_with_words")).toEqual([["go_back_with_words", { words: "delta epsilon" }]]);
  expect(onLocked).toHaveBeenCalledOnce();
});

test.each([
  ["password", false, { kind: "WrongPassword", message: "x" }, "That password does not open the safety copy. Type the password it last had."],
  ["words", true, { kind: "WrongRecoveryKey", message: "x" }, "do not open the safety copy"],
] as const)("a wrong %s for going back speaks about the safety copy", async (_, useWords, failure, shows) => {
  const { onLocked } = openBackupWith(
    { go_back_with_password: () => Promise.reject(failure), go_back_with_words: () => Promise.reject(failure) },
    true,
  );
  await startGoBack(useWords);

  const message = (await within(await safetyCopyRegion()).findByRole("alert")).textContent;
  expect(message).toContain(shows);
  expect(message).not.toContain("file");
  expect(onLocked).not.toHaveBeenCalled();
});

async function deleteCopy() {
  const card = await safetyCopyRegion();
  fireEvent.click(within(card).getByRole("button", { name: "Delete the safety copy" }));
  fireEvent.change(within(card).getByLabelText(/to delete it for good/), { target: { value: "delete the safety copy" } });
  fireEvent.click(within(card).getByRole("button", { name: "Delete" }));
}

test("deleting the safety copy removes the card, stays on the page and does not lock", async () => {
  const { onLocked, sent } = openBackupWith({ delete_safety_copy: () => Promise.resolve() }, true);
  await deleteCopy();
  await act(async () => {});

  expect(sent("delete_safety_copy")).toHaveLength(1);
  expect(screen.queryByRole("region", { name: "Safety copy" })).toBeNull();
  expectActivePage("Backup");
  expect(onLocked).not.toHaveBeenCalled();
});

test("a failed delete keeps the card and shows the message", async () => {
  const { onLocked } = openBackupWith(
    { delete_safety_copy: () => Promise.reject({ kind: "Storage", message: "the safety copy could not be deleted" }) },
    true,
  );
  await deleteCopy();

  const card = await safetyCopyRegion();
  expect((await within(card).findByRole("alert")).textContent).toBe("the safety copy could not be deleted");
  expect(onLocked).not.toHaveBeenCalled();
});
