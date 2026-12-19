import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, VendorExpensesDto, VendorRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ROOF } from "./expenseFixture";
import { noRawCall } from "./leaseFixture";
import { VendorsScreen } from "./VendorsScreen";

afterEach(cleanup);

const ROOFER: VendorRowDto = {
  id: 3,
  name: "Invented Roofing",
  phone: "000-0000",
  email: "roofing@example.test",
  address: "Invented St 9, Haifa",
  businessNumber: "000000000",
  note: null,
  hidden: false,
  deletable: false,
};

const PLUMBER: VendorRowDto = {
  ...ROOFER,
  id: 4,
  name: "Made-up Plumbing",
  email: null,
  deletable: true,
};

const OLD_PAINTER: VendorRowDto = { ...ROOFER, id: 5, name: "Pretend Painters", hidden: true };

function expensesOf(year: number, totalMinor: number, expenses = [ROOF]): VendorExpensesDto {
  return { year, years: [2026, 2025], expenses, totalMinor, currency: "ILS" };
}

type Answer = (args: unknown) => Promise<unknown>;

function renderVendors(
  listVendors: Answer,
  answers: Partial<Record<CommandName, Answer>> = {},
  openRequest = 0,
) {
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_vendors") return listVendors(args);
    return answers[command]?.(args) ?? Promise.resolve([]);
  });
  render(<VendorsScreen call={call as unknown as Call} callRaw={noRawCall} openRequest={openRequest} />);
  return call;
}

const listed = (...vendors: VendorRowDto[]) => () => Promise.resolve(vendors);
const table = () => screen.findByRole("table", { name: "Vendors" });
const listCalls = (call: ReturnType<typeof renderVendors>) =>
  call.mock.calls.filter(([command]) => command === "list_vendors");

test("lists the Vendors Rust returns, visible ones only at first", async () => {
  const call = renderVendors(listed(ROOFER, PLUMBER));
  const rows = within(await table()).getAllByRole("row").slice(1);
  expect(rows.map((row) => within(row).getAllByRole("cell")[0].textContent)).toEqual([
    "Invented Roofing",
    "Made-up Plumbing",
  ]);
  expect(within(rows[1]).getAllByRole("cell")[2].textContent).toBe("—");
  expect(call).toHaveBeenCalledWith("list_vendors", { showHidden: false });
});

test("with no Vendors it says so", async () => {
  renderVendors(listed());
  expect(await screen.findByText("No vendors yet.")).not.toBeNull();
});

test("'+ Add vendor' opens the form, and saving adds the Vendor and reloads", async () => {
  const addVendor = vi.fn(() => Promise.resolve(6));
  const call = renderVendors(listed(), { add_vendor: addVendor }, 1);
  const form = await screen.findByRole("form", { name: "Add vendor" });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "Invented Glazing" } });
  fireEvent.change(within(form).getByLabelText("Email"), { target: { value: "glass@example.test" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save vendor" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(addVendor).toHaveBeenCalledWith({
    details: {
      name: "Invented Glazing",
      phone: null,
      email: "glass@example.test",
      address: null,
      businessNumber: null,
      note: null,
    },
  });
  expect(listCalls(call)).toHaveLength(2);
});

test("renaming sends the vendorId and the new name, and the row shows it after the reload", async () => {
  const editVendor = vi.fn((_args: unknown) => Promise.resolve());
  let renamed = false;
  renderVendors(
    () => Promise.resolve([renamed ? { ...ROOFER, name: "Invented Roofing Ltd" } : ROOFER]),
    {
      edit_vendor: (args) => {
        renamed = true;
        return editVendor(args);
      },
    },
  );
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Edit vendor Invented Roofing" }));
  const form = screen.getByRole("form", { name: "Edit vendor Invented Roofing" });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "Invented Roofing Ltd" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save vendor" }));
  expect(await screen.findByText("Invented Roofing Ltd")).not.toBeNull();
  expect(editVendor).toHaveBeenCalledWith({
    vendorId: 3,
    details: expect.objectContaining({ name: "Invented Roofing Ltd", email: "roofing@example.test" }),
  });
});

test("an email Rust refuses shows its message and keeps the form open", async () => {
  renderVendors(listed(), {
    add_vendor: () => Promise.reject({ kind: "InvalidEmail", message: "that email address does not look right" }),
  }, 1);
  const form = await screen.findByRole("form", { name: "Add vendor" });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "Invented Glazing" } });
  fireEvent.change(within(form).getByLabelText("Email"), { target: { value: "not-an-email" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save vendor" }));
  const dialog = screen.getByRole("dialog", { name: "Add vendor" });
  expect((await within(dialog).findByRole("alert")).textContent).toBe("that email address does not look right");
  expect((within(form).getByLabelText("Email") as HTMLInputElement).value).toBe("not-an-email");
});

test("a name another Vendor has shows the Rust refusal", async () => {
  renderVendors(listed(ROOFER), {
    add_vendor: () => Promise.reject({ kind: "Domain", message: "another vendor already has that name" }),
  }, 1);
  const form = await screen.findByRole("form", { name: "Add vendor" });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "invented roofing" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save vendor" }));
  expect((await screen.findByRole("alert")).textContent).toBe("another vendor already has that name");
});

test("closing the form drops the input without asking", async () => {
  renderVendors(listed(), {}, 1);
  const form = await screen.findByRole("form", { name: "Add vendor" });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "Half typed" } });
  fireEvent.click(screen.getByRole("button", { name: "Close panel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("group", { name: "Confirm delete" })).toBeNull();
});

test("Show hidden asks Rust for hidden Vendors too and marks them", async () => {
  const call = renderVendors((args) =>
    Promise.resolve((args as { showHidden: boolean }).showHidden ? [ROOFER, OLD_PAINTER] : [ROOFER]),
  );
  await table();
  expect(screen.queryByText("Pretend Painters")).toBeNull();
  fireEvent.click(screen.getByRole("checkbox", { name: "Show hidden" }));
  expect(await screen.findByText("Pretend Painters")).not.toBeNull();
  expect(call).toHaveBeenLastCalledWith("list_vendors", { showHidden: true });
  const hiddenRow = screen.getByText("Pretend Painters").closest("tr") as HTMLElement;
  expect(within(hiddenRow).getByText("hidden")).not.toBeNull();
  expect(within(hiddenRow).getByRole("button", { name: "Unhide vendor Pretend Painters" })).not.toBeNull();
  expect(screen.getByRole("button", { name: "Hide vendor Invented Roofing" })).not.toBeNull();
});

test("Hide and Unhide send the flag and reload the list", async () => {
  const setHidden = vi.fn(() => Promise.resolve());
  const call = renderVendors(listed(ROOFER, OLD_PAINTER), { set_vendor_hidden: setHidden });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Hide vendor Invented Roofing" }));
  await vi.waitFor(() => expect(listCalls(call)).toHaveLength(2));
  expect(setHidden).toHaveBeenCalledWith({ vendorId: 3, hidden: true });
  fireEvent.click(screen.getByRole("button", { name: "Unhide vendor Pretend Painters" }));
  await vi.waitFor(() => expect(listCalls(call)).toHaveLength(3));
  expect(setHidden).toHaveBeenLastCalledWith({ vendorId: 5, hidden: false });
});

test("a Vendor an Expense names offers no Delete", async () => {
  renderVendors(listed(ROOFER, PLUMBER));
  await table();
  expect(screen.queryByRole("button", { name: "Delete vendor Invented Roofing" })).toBeNull();
  expect(screen.getByRole("button", { name: "Delete vendor Made-up Plumbing" })).not.toBeNull();
});

test("Yes deletes the Vendor, says its documents are kept, and reloads", async () => {
  const deleteVendor = vi.fn(() => Promise.resolve());
  const call = renderVendors(listed(PLUMBER), { delete_vendor: deleteVendor });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Delete vendor Made-up Plumbing" }));
  const confirm = screen.getByRole("group", { name: "Confirm delete" });
  expect(within(confirm).getByText("Delete this vendor? Its documents are kept.")).not.toBeNull();
  fireEvent.click(within(confirm).getByRole("button", { name: "Yes" }));
  await vi.waitFor(() => expect(listCalls(call)).toHaveLength(2));
  expect(deleteVendor).toHaveBeenCalledOnce();
  expect(deleteVendor).toHaveBeenCalledWith({ vendorId: 4 });
});

test("Cancel keeps the Vendor", async () => {
  const deleteVendor = vi.fn(() => Promise.resolve());
  renderVendors(listed(PLUMBER), { delete_vendor: deleteVendor });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Delete vendor Made-up Plumbing" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("group", { name: "Confirm delete" })).toBeNull();
  expect(deleteVendor).not.toHaveBeenCalled();
});

test("Yes is disabled while the delete runs, so it is sent once", async () => {
  const deleteVendor = vi.fn(() => new Promise<void>(() => {}));
  renderVendors(listed(PLUMBER), { delete_vendor: deleteVendor });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Delete vendor Made-up Plumbing" }));
  const yes = screen.getByRole("button", { name: "Yes" }) as HTMLButtonElement;
  fireEvent.click(yes);
  await vi.waitFor(() => expect(yes.disabled).toBe(true));
  fireEvent.click(yes);
  expect(deleteVendor).toHaveBeenCalledOnce();
});

test("Expenses shows the Vendor's rows and Rust total, and another year asks Rust for it", async () => {
  const vendorExpenses = vi.fn((args: unknown) =>
    Promise.resolve(
      (args as { year: number | null }).year === 2025
        ? expensesOf(2025, 9900, [{ ...ROOF, id: 9, paidOn: "2025-06-01", amountMinor: 9900 }])
        : expensesOf(2026, 45050),
    ),
  );
  renderVendors(listed(ROOFER), { vendor_expenses: vendorExpenses });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Expenses for vendor Invented Roofing" }));
  const dialog = await screen.findByRole("dialog", { name: "Expenses for Invented Roofing" });
  expect(await within(dialog).findByText("2026-03-02")).not.toBeNull();
  expect(vendorExpenses).toHaveBeenCalledWith({ vendorId: 3, year: null });
  expect(within(dialog).getByText("450.50 ILS", { selector: "strong" })).not.toBeNull();

  fireEvent.change(within(dialog).getByLabelText("Year"), { target: { value: "2025" } });
  expect(await within(dialog).findByText("2025-06-01")).not.toBeNull();
  expect(vendorExpenses).toHaveBeenLastCalledWith({ vendorId: 3, year: 2025 });
  expect(within(dialog).getByText("99.00 ILS", { selector: "strong" })).not.toBeNull();
});

test("a year with no expenses for the Vendor says so", async () => {
  renderVendors(listed(ROOFER), { vendor_expenses: () => Promise.resolve(expensesOf(2026, 0, [])) });
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Expenses for vendor Invented Roofing" }));
  expect(await screen.findByText("No expenses for this vendor in 2026.")).not.toBeNull();
});

test("Documents opens the Vendor's documents", async () => {
  const call = renderVendors(listed(ROOFER));
  await table();
  fireEvent.click(screen.getByRole("button", { name: "Documents for vendor Invented Roofing" }));
  expect(await screen.findByRole("dialog", { name: "Documents for Invented Roofing" })).not.toBeNull();
  await vi.waitFor(() => expect(call).toHaveBeenCalledWith("list_documents", { kind: "vendor", entityId: 3 }));
});
