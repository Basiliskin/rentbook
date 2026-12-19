import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { VendorRowDto } from "../ipc/contract";
import { VendorForm } from "./VendorForm";

afterEach(cleanup);

const GLAZIER: VendorRowDto = {
  id: 6,
  name: "Invented Glazing",
  phone: "000-1111",
  email: "glass@example.test",
  address: null,
  businessNumber: "000000001",
  note: "invented note",
  hidden: false,
  deletable: true,
};

test("starts from the Vendor being edited and sends every field as typed", () => {
  const onSubmit = vi.fn();
  render(<VendorForm title="Edit vendor" initial={GLAZIER} busy={false} onSubmit={onSubmit} onCancel={() => {}} />);
  fireEvent.change(screen.getByLabelText("Address"), { target: { value: " Invented St 2 " } });
  fireEvent.click(screen.getByRole("button", { name: "Save vendor" }));
  expect(onSubmit).toHaveBeenCalledWith({
    name: "Invented Glazing",
    phone: "000-1111",
    email: "glass@example.test",
    address: " Invented St 2 ",
    businessNumber: "000000001",
    note: "invented note",
  });
});

test("blank optional fields are sent as empty, and the name as typed", () => {
  const onSubmit = vi.fn();
  render(<VendorForm title="Add vendor" initial={null} busy={false} onSubmit={onSubmit} onCancel={() => {}} />);
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "  " } });
  fireEvent.change(screen.getByLabelText("Phone"), { target: { value: "   " } });
  fireEvent.click(screen.getByRole("button", { name: "Save vendor" }));
  expect(onSubmit).toHaveBeenCalledWith({
    name: "  ",
    phone: null,
    email: null,
    address: null,
    businessNumber: null,
    note: null,
  });
});

test("while saving, Save and Cancel are disabled", () => {
  render(<VendorForm title="Add vendor" initial={null} busy onSubmit={() => {}} onCancel={() => {}} />);
  expect((screen.getByRole("button", { name: "Save vendor" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
});
