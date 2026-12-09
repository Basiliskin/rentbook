import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, TenantDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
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

function renderTenants(lists: TenantDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  let listed = 0;
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_tenants") {
      return Promise.resolve(lists[Math.min(listed++, lists.length - 1)]);
    }
    return answers[command]?.(args) ?? Promise.resolve(undefined);
  });
  render(<TenantsScreen call={call as unknown as Call} />);
  return call;
}

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

test("lists each tenant with their contact details", async () => {
  renderTenants([[DANA, OMER]]);
  expect(await screen.findByText("Dana Levi")).not.toBeNull();
  expect(screen.getByText("050-0000000 · dana@example.test")).not.toBeNull();
  expect(screen.getByText("pays by transfer")).not.toBeNull();
  expect(screen.getByText("Omer Cohen")).not.toBeNull();
});

test("an empty list says there are no tenants yet", async () => {
  renderTenants([[]]);
  expect(await screen.findByText("No tenants yet.")).not.toBeNull();
});

test("the form asks only for name, phone, email and notes, and nothing can be deleted", async () => {
  renderTenants([[DANA]]);
  const form = await screen.findByRole("form", { name: "Add tenant" });
  expect(within(form).getByLabelText("Display name")).not.toBeNull();
  expect(within(form).getByLabelText("Phone")).not.toBeNull();
  expect(within(form).getByLabelText("Email")).not.toBeNull();
  expect(within(form).getByLabelText("Notes")).not.toBeNull();
  expect(form.querySelectorAll("input, textarea, select")).toHaveLength(4);
  expect(screen.queryByLabelText(/id number|passport|national/i)).toBeNull();
  expect(screen.queryByRole("button", { name: /delete|remove/i })).toBeNull();
});

test("adding a tenant sends blank contact fields as null and shows the refreshed list", async () => {
  const call = renderTenants([[], [OMER]], { add_tenant: () => Promise.resolve(2) });
  const form = await screen.findByRole("form", { name: "Add tenant" });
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
  expect((within(form).getByLabelText("Display name") as HTMLInputElement).value).toBe("");
});

test("editing a tenant can clear their email", async () => {
  const cleared = { ...DANA, email: null };
  const call = renderTenants([[DANA], [cleared]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit tenant Dana Levi" }));
  const form = screen.getByRole("form", { name: "Edit tenant Dana Levi" });
  expect((within(form).getByLabelText("Email") as HTMLInputElement).value).toBe("dana@example.test");
  type(within(form).getByLabelText("Email"), "");
  fireEvent.submit(form);

  expect(await screen.findByText("050-0000000")).not.toBeNull();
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
  fireEvent.click(screen.getByRole("button", { name: "Edit tenant Omer Cohen" }));

  expect(screen.queryByRole("form", { name: "Edit tenant Dana Levi" })).toBeNull();
  const form = screen.getByRole("form", { name: "Edit tenant Omer Cohen" });
  expect((within(form).getByLabelText("Display name") as HTMLInputElement).value).toBe("Omer Cohen");
  expect((within(form).getByLabelText("Phone") as HTMLInputElement).value).toBe("");
  expect((within(form).getByLabelText("Email") as HTMLInputElement).value).toBe("");
});

test("a blank name refused as Validation is explained in an alert and keeps the form", async () => {
  renderTenants([[]], {
    add_tenant: () => Promise.reject({ kind: "Validation", message: "a tenant needs a name" }),
  });
  const form = await screen.findByRole("form", { name: "Add tenant" });
  type(within(form).getByLabelText("Display name"), "  ");
  type(within(form).getByLabelText("Phone"), "050-0000000");
  fireEvent.submit(form);

  expect((await screen.findByRole("alert")).textContent).toMatch(/needs a name/);
  expect((within(form).getByLabelText("Phone") as HTMLInputElement).value).toBe("050-0000000");
});

test("a malformed email refused as InvalidEmail shows the email message, not the name message", async () => {
  renderTenants([[]], {
    add_tenant: () =>
      Promise.reject({ kind: "InvalidEmail", message: "that email address does not look right" }),
  });
  const form = await screen.findByRole("form", { name: "Add tenant" });
  type(within(form).getByLabelText("Display name"), "Dana Levi");
  type(within(form).getByLabelText("Email"), "invented-at-example");
  fireEvent.submit(form);

  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toBe("Check the email — it needs one @ and a domain like example.com.");
  expect(alert.textContent).not.toMatch(/needs a name/);
  expect((within(form).getByLabelText("Email") as HTMLInputElement).value).toBe("invented-at-example");
});

test("other refusals show the message from the app", async () => {
  renderTenants([[DANA]], {
    edit_tenant: () => Promise.reject({ kind: "Domain", message: "that tenant is not on record" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Edit tenant Dana Levi" }));
  fireEvent.submit(screen.getByRole("form", { name: "Edit tenant Dana Levi" }));

  expect((await screen.findByRole("alert")).textContent).toBe("that tenant is not on record");
});
