import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseDisplayStatus, LeaseRowDto, TenantDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { noRawCall } from "./leaseFixture";
import { TenantsScreen } from "./TenantsScreen";

afterEach(cleanup);

const DANA: TenantDto = {
  id: 1,
  displayName: "Dana Levi",
  phone: "050-0000000",
  email: "dana@example.test",
  notes: "pays by transfer",
};

const OMER: TenantDto = { id: 2, displayName: "Omer Cohen", phone: null, email: null, notes: null };

type Answer = (args: unknown) => Promise<unknown>;

interface Fixtures {
  leases?: LeaseRowDto[];
  openRequest?: number;
}

function renderTenants(
  lists: TenantDto[][],
  answers: Partial<Record<CommandName, Answer>> = {},
  { leases = [], openRequest = 0 }: Fixtures = {},
) {
  let listed = 0;
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_tenants") {
      return Promise.resolve(lists[Math.min(listed++, lists.length - 1)]);
    }
    if (command === "list_leases") return Promise.resolve(leases);
    return answers[command]?.(args) ?? Promise.resolve(undefined);
  });
  render(<TenantsScreen call={call as unknown as Call} callRaw={noRawCall} openRequest={openRequest} />);
  return call;
}

const OPENED = { openRequest: 1 };

const panel = () => screen.getByRole("dialog");
const panelAlert = () => within(panel()).findByRole("alert");

function expectNoAlertOutsidePanel() {
  const dialog = screen.queryByRole("dialog");
  for (const alert of screen.queryAllByRole("alert")) {
    expect(dialog?.contains(alert)).toBe(true);
  }
}

function tenantRow(name: string) {
  const row = within(screen.getByRole("table", { name: "Tenants" }))
    .getByText(name)
    .closest("tr") as HTMLElement;
  const [nameCell, phone, email, leases] = within(row).getAllByRole("cell");
  return {
    nameCell,
    phone: phone.textContent,
    email: email.textContent,
    leases: leases.textContent,
  };
}

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

const fieldValue = (form: HTMLElement, label: string) =>
  (within(form).getByLabelText(label) as HTMLInputElement).value;

test("lists each tenant with their contact details", async () => {
  renderTenants([[DANA, OMER]]);
  expect(await screen.findByText("Dana Levi")).not.toBeNull();
  const dana = tenantRow("Dana Levi");
  expect(dana.phone).toBe("050-0000000");
  expect(dana.email).toBe("dana@example.test");
  expect(screen.queryByText("pays by transfer")).toBeNull();
  expect(screen.getByText("Omer Cohen")).not.toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Edit tenant Dana Levi" }));
  const dialog = screen.getByRole("dialog", { name: "Edit tenant Dana Levi" });
  expect(fieldValue(dialog, "Notes")).toBe("pays by transfer");
});

test("an empty list says there are no tenants yet", async () => {
  renderTenants([[]]);
  expect(await screen.findByText("No tenants yet.")).not.toBeNull();
});

test("the form asks only for name, phone, email and notes, and nothing can be deleted", async () => {
  renderTenants([[DANA]], {}, OPENED);
  const dialog = await screen.findByRole("dialog", { name: "Add tenant" });
  const form = within(dialog).getByRole("form", { name: "Add tenant" });
  expect(within(form).getByLabelText("Display name")).not.toBeNull();
  expect(within(form).getByLabelText("Phone")).not.toBeNull();
  expect(within(form).getByLabelText("Email")).not.toBeNull();
  expect(within(form).getByLabelText("Notes")).not.toBeNull();
  expect(form.querySelectorAll("input, textarea, select")).toHaveLength(4);
  expect(screen.queryByLabelText(/id number|passport|national/i)).toBeNull();
  expect(within(dialog).queryByRole("button", { name: /delete|remove/i })).toBeNull();
  await screen.findByText("Dana Levi");
  expect(screen.queryByRole("button", { name: /delete|remove/i })).toBeNull();
  expect(screen.queryByText(/delete/i)).toBeNull();
});

test("adding a tenant sends blank contact fields as null and shows the refreshed list", async () => {
  const call = renderTenants([[], [OMER]], { add_tenant: () => Promise.resolve(2) }, OPENED);
  const form = within(await screen.findByRole("dialog", { name: "Add tenant" })).getByRole("form");
  type(within(form).getByLabelText("Display name"), "Omer Cohen");
  type(within(form).getByLabelText("Email"), "   ");
  fireEvent.submit(form);

  expect(await screen.findByText("Omer Cohen")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("add_tenant", {
    displayName: "Omer Cohen",
    phone: null,
    email: null,
    notes: null,
  });
  expect(call.mock.calls.filter(([command]) => command === "list_tenants")).toHaveLength(2);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("editing a tenant can clear their email", async () => {
  const cleared = { ...DANA, email: null };
  const call = renderTenants([[DANA], [cleared]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit tenant Dana Levi" }));
  const form = within(panel()).getByRole("form", { name: "Edit tenant Dana Levi" });
  expect(fieldValue(form, "Email")).toBe("dana@example.test");
  type(within(form).getByLabelText("Email"), "");
  fireEvent.submit(form);

  await vi.waitFor(() => expect(tenantRow("Dana Levi").email).toBe("—"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(call).toHaveBeenCalledWith("edit_tenant", {
    tenantId: 1,
    displayName: "Dana Levi",
    phone: "050-0000000",
    email: null,
    notes: "pays by transfer",
  });
});

test("switching to another tenant's edit form shows that tenant's values", async () => {
  renderTenants([[DANA, OMER]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit tenant Dana Levi" }));
  type(within(panel()).getByLabelText("Phone"), "typed for Dana");
  fireEvent.click(screen.getByRole("button", { name: "Edit tenant Omer Cohen" }));

  expect(screen.queryByRole("dialog", { name: "Edit tenant Dana Levi" })).toBeNull();
  const form = within(panel()).getByRole("form", { name: "Edit tenant Omer Cohen" });
  expect(fieldValue(form, "Display name")).toBe("Omer Cohen");
  expect(fieldValue(form, "Phone")).toBe("");
  expect(fieldValue(form, "Email")).toBe("");

  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Edit tenant Dana Levi" }));
  expect(fieldValue(panel(), "Phone")).toBe("050-0000000");
});

test("a blank name refused as Validation is explained in an alert and keeps the form", async () => {
  renderTenants(
    [[]],
    { add_tenant: () => Promise.reject({ kind: "Validation", message: "a tenant needs a name" }) },
    OPENED,
  );
  const form = within(await screen.findByRole("dialog", { name: "Add tenant" })).getByRole("form");
  type(within(form).getByLabelText("Display name"), "  ");
  type(within(form).getByLabelText("Phone"), "050-0000000");
  fireEvent.submit(form);

  expect((await panelAlert()).textContent).toBe(
    "A tenant needs a name. Enter at least one non-blank character.",
  );
  expect(screen.getByRole("dialog", { name: "Add tenant" })).not.toBeNull();
  expect(fieldValue(form, "Phone")).toBe("050-0000000");
  expectNoAlertOutsidePanel();
});

test("a malformed email refused as InvalidEmail shows the email message, not the name message", async () => {
  renderTenants(
    [[]],
    {
      add_tenant: () =>
        Promise.reject({ kind: "InvalidEmail", message: "that email address does not look right" }),
    },
    OPENED,
  );
  const form = within(await screen.findByRole("dialog", { name: "Add tenant" })).getByRole("form");
  type(within(form).getByLabelText("Display name"), "Dana Levi");
  type(within(form).getByLabelText("Email"), "invented-at-example");
  fireEvent.submit(form);

  const alert = await panelAlert();
  expect(alert.textContent).toBe("Check the email — it needs one @ and a domain like example.com.");
  expect(alert.textContent).not.toMatch(/needs a name/);
  expect(fieldValue(form, "Email")).toBe("invented-at-example");
  expectNoAlertOutsidePanel();
});

test("other refusals show the message from the app", async () => {
  renderTenants([[DANA]], {
    edit_tenant: () => Promise.reject({ kind: "Domain", message: "that tenant is not on record" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Edit tenant Dana Levi" }));
  fireEvent.submit(within(panel()).getByRole("form", { name: "Edit tenant Dana Levi" }));

  expect((await panelAlert()).textContent).toBe("that tenant is not on record");
  expect(screen.getByRole("dialog", { name: "Edit tenant Dana Levi" })).not.toBeNull();
  expectNoAlertOutsidePanel();
});

function lease(id: number, tenantIds: number[], displayStatus: LeaseDisplayStatus, isHoldover = false) {
  return {
    id,
    unitId: 10 + id,
    tenantIds,
    start: "2026-01-01",
    end: "2026-12-31",
    currentRent: 100000,
    currency: "EUR",
    dueDay: 1,
    deposit: 0,
    displayStatus,
    isHoldover,
    renewalStart: null,
    renewalEnd: null,
    hasPendingRenewal: false,
    needsTrackingStart: false,
    noticeDays: null,
    noticeDeadline: null,
    endingSoon: false,
    termRemaining: null,
  };
}

test("the Leases column counts Draft, Signed and Active leases, holdover included, and not Ended or Cancelled", async () => {
  const leases = [
    lease(1, [1], "Draft"),
    lease(2, [1], "Signed"),
    lease(3, [1, 3], "Active", true),
    lease(4, [1], "Ended"),
    lease(5, [1], "Cancelled"),
  ];
  renderTenants([[DANA, OMER]], {}, { leases });
  await screen.findByText("Dana Levi");
  expect(tenantRow("Dana Levi").leases).toBe("3");
  expect(tenantRow("Omer Cohen").leases).toBe("0");
});

test("a tenant with no phone or email shows a dash in both cells", async () => {
  renderTenants([[OMER]]);
  await screen.findByText("Omer Cohen");
  const omer = tenantRow("Omer Cohen");
  expect(omer.phone).toBe("—");
  expect(omer.email).toBe("—");
});

test("the avatar letter is hidden from the row's name and keeps a whole first character", async () => {
  const party: TenantDto = { ...OMER, id: 3, displayName: "🎉 Party Flat" };
  renderTenants([[DANA, party]]);
  await screen.findByText("Dana Levi");

  const dana = tenantRow("Dana Levi").nameCell;
  expect(within(screen.getByRole("table")).getByRole("cell", { name: "Dana Levi" })).toBe(dana);
  const danaAvatar = dana.querySelector(".avatar") as HTMLElement;
  expect(danaAvatar.getAttribute("aria-hidden")).toBe("true");
  expect(danaAvatar.textContent).toBe("D");

  const partyAvatar = tenantRow("🎉 Party Flat").nameCell.querySelector(".avatar") as HTMLElement;
  expect(partyAvatar.textContent).toBe("🎉");
});

test("a failure loading leases is shown as an alert instead of a table", async () => {
  const call = vi.fn((command: CommandName) => {
    if (command === "list_tenants") return Promise.resolve([DANA]);
    if (command === "list_leases") {
      return Promise.reject({ kind: "Domain", message: "the leases could not be read" });
    }
    return Promise.resolve(undefined);
  });
  render(<TenantsScreen call={call as unknown as Call} callRaw={noRawCall} />);

  expect((await screen.findByRole("alert")).textContent).toBe("the leases could not be read");
  expect(screen.queryByRole("table")).toBeNull();
});

test("the panel closes on Escape, a scrim click or Cancel without saving", async () => {
  const call = renderTenants([[DANA]]);
  const openEdit = async () => {
    fireEvent.click(await screen.findByRole("button", { name: "Edit tenant Dana Levi" }));
    return screen.getByRole("dialog", { name: "Edit tenant Dana Levi" });
  };

  await openEdit();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();

  const dialog = await openEdit();
  fireEvent.click(dialog);
  expect(screen.getByRole("dialog")).not.toBeNull();
  fireEvent.click(dialog.parentElement as HTMLElement);
  expect(screen.queryByRole("dialog")).toBeNull();

  fireEvent.click(within(await openEdit()).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();

  const commands = call.mock.calls.map(([command]) => command);
  expect(commands).not.toContain("add_tenant");
  expect(commands).not.toContain("edit_tenant");
});

test("Cancel closes the Add tenant panel without saving", async () => {
  const call = renderTenants([[]], {}, OPENED);
  const dialog = await screen.findByRole("dialog", { name: "Add tenant" });
  type(within(dialog).getByLabelText("Display name"), "Dana Levi");
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(call).not.toHaveBeenCalledWith("add_tenant", expect.anything());
});

test("Documents on a tenant row opens that tenant's documents", async () => {
  const call = renderTenants([[DANA, OMER]], { list_documents: () => Promise.resolve([]) });

  fireEvent.click(await screen.findByRole("button", { name: "Documents for tenant Omer Cohen" }));
  expect(await within(panel()).findByText("No documents yet.")).not.toBeNull();
  const documentCalls = call.mock.calls.filter(([command]) => command === "list_documents");
  expect(documentCalls).toEqual([["list_documents", { kind: "tenant", entityId: 2 }]]);
});
