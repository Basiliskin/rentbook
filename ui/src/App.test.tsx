import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CommandName, OverviewSummaryDto, PropertyDto, SessionStatus } from "./ipc/contract";
import { App } from "./App";

vi.mock("./ipc/invoke", () => ({ call: vi.fn(), callRaw: vi.fn() }));
const { call, callRaw } = await import("./ipc/invoke");
const callMock = vi.mocked(call);
const callRawMock = vi.mocked(callRaw);

type Handlers = Partial<Record<CommandName, () => Promise<unknown>>>;

let status: SessionStatus;
let handlers: Handlers;
let properties: PropertyDto[];

const OPENING_COMMANDS: CommandName[] = ["confirm_setup", "unlock_with_password", "set_new_password"];

const SUMMARY: OverviewSummaryDto = {
  monthlyRent: 98765,
  currency: "EUR",
  occupiedUnits: 2,
  totalUnits: 3,
  propertyCount: 2,
  tenantCount: 2,
  attention: [
    {
      kind: "endingSoon",
      leaseId: 1,
      addressLabel: "Main St 1, Springfield",
      unitLabel: "Flat 1",
      tenantNames: ["Ada Lovelace"],
      daysLeft: 40,
      noticeDeadline: "2026-06-10",
      daysToNoticeDeadline: 9,
    },
  ],
};

beforeEach(() => {
  vi.useFakeTimers();
  status = "unlocked";
  handlers = {};
  properties = [];
  callMock.mockReset();
  callRawMock.mockReset();
  callMock.mockImplementation(((command: CommandName) => {
    const handler = handlers[command];
    if (handler) return handler();
    if (command === "session_state") return Promise.resolve(status);
    if (command === "list_properties") return Promise.resolve(properties);
    if (command === "list_documents") return Promise.resolve([]);
    if (command === "list_tenants") return Promise.resolve([]);
    if (command === "list_leases") return Promise.resolve([]);
    if (command === "get_overview_summary") return Promise.resolve(SUMMARY);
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

async function importWithPassword() {
  fireEvent.click(screen.getByRole("button", { name: "Import an export file" }));
  fireEvent.click(screen.getByRole("button", { name: "Choose a file" }));
  await act(async () => {});
  fireEvent.change(screen.getByLabelText("Password from when the file was made"), {
    target: { value: "correct horse" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Import" }));
  await act(async () => {});
}

test("a finished import on an empty profile leads to Unlock without opening the vault", async () => {
  status = "needsSetup";
  handlers.choose_import_file = () => Promise.resolve("Rentbook 2026-01-02.rentbook");
  await launch();
  await importWithPassword();
  expect(callMock).toHaveBeenCalledWith("import_vault_with_password", { password: "correct horse" });
  expect(heading("Unlock")).not.toBeNull();
  expect(screen.queryByText("Vault unlocked")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(calls("begin_setup")).toBe(0);
});

test("an import refused because setup was left unfinished says to reopen Rentbook", async () => {
  const refusal =
    "setup was started but not finished; close Rentbook and open it again to import";
  status = "pendingSetup";
  handlers.choose_import_file = () => Promise.resolve("Rentbook 2026-01-02.rentbook");
  handlers.import_vault_with_password = () =>
    Promise.reject({ kind: "WrongState", message: refusal });
  await launch();
  await importWithPassword();
  expect(screen.getByRole("alert").textContent).toBe(refusal);
  expect(heading("Import an export file")).not.toBeNull();
  expect(calls("begin_setup")).toBe(0);
});

test("a set-up profile opens Unlock", async () => {
  status = "locked";
  await launch();
  expect(heading("Unlock")).not.toBeNull();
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
  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
  await act(async () => {});
  expect(calls("lock")).toBe(1);
  expect(heading("Unlock")).not.toBeNull();
});

test("a Locked error from a background call while Home is shown moves to Unlock", async () => {
  handlers.record_activity = () => Promise.reject({ kind: "Locked", message: "the vault is locked" });
  await launch();
  fireEvent.keyDown(window, { key: "a" });
  await act(async () => {});
  expect(heading("Unlock")).not.toBeNull();
});

test("an auto-lock noticed by the 30 s check moves to Unlock and stops the checks", async () => {
  await launch();
  expect(calls("session_state")).toBe(1);
  status = "locked";
  await advance(30_000);
  expect(calls("session_state")).toBe(2);
  expect(heading("Unlock")).not.toBeNull();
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
  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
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
  expect(screen.getByText("Vault unlocked")).not.toBeNull();
  expect(screen.getByRole("alert").textContent).toBe("leases not activated");

  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
  await act(async () => {});
  handlers.unlock_with_password = () => Promise.resolve({ activationWarning: null });
  await unlockWithPassword();
  expect(screen.getByText("Vault unlocked")).not.toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("unlocking opens the shell on the Overview with the summary's figures", async () => {
  status = "locked";
  await launch();
  await unlockWithPassword();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Overview");
  expect(screen.getByText("987.65 EUR")).not.toBeNull();
  expect(screen.getByText("Notice Deadline in 9 days")).not.toBeNull();
});

test("locking and unlocking again opens a fresh shell on Overview", async () => {
  status = "locked";
  handlers.list_tenants = () => Promise.resolve([]);
  await launch();
  await unlockWithPassword();
  fireEvent.click(screen.getByRole("button", { name: "Tenants" }));
  await act(async () => {});
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Tenants");

  fireEvent.click(screen.getByRole("button", { name: "Lock now" }));
  await act(async () => {});
  await unlockWithPassword();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Overview");
});

test("a Locked refusal while saving from the Add property panel returns to Unlock with no panel left", async () => {
  handlers.add_property = () => Promise.reject({ kind: "Locked", message: "the vault is locked" });
  await launch();
  fireEvent.click(screen.getByRole("button", { name: "Properties" }));
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: "+ Add property" }));
  expect(screen.getByRole("dialog", { name: "Add property" })).not.toBeNull();

  fireEvent.submit(screen.getByRole("form", { name: "Add property" }));
  await act(async () => {});
  expect(calls("add_property")).toBe(1);
  expect(heading("Unlock")).not.toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a Locked refusal while attaching a document returns to Unlock with no panel left", async () => {
  properties = [
    {
      id: 1,
      address: {
        street: "Invented St",
        houseNumber: "12",
        city: "Haifa",
        postalCode: null,
        country: "IL",
        needsReview: false,
        preservedLines: [],
      },
      units: [],
    },
  ];
  callRawMock.mockRejectedValue({ kind: "Locked", message: "the vault is locked" });
  await launch();
  fireEvent.click(screen.getByRole("button", { name: "Properties" }));
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: /^Documents for / }));
  await act(async () => {});

  const file = new File([new Uint8Array([1, 2, 3])], "lease.pdf", { type: "application/pdf" });
  fireEvent.change(screen.getByLabelText("Attach a file"), { target: { files: [file] } });
  await act(async () => {});
  expect(callRawMock).toHaveBeenCalledTimes(1);
  expect(heading("Unlock")).not.toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
});
