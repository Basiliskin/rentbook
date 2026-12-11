import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { WriteOffForm } from "./WriteOffForm";

afterEach(cleanup);

function renderForm() {
  const onSubmit = vi.fn();
  const onRefusal = vi.fn();
  render(
    <WriteOffForm
      leaseId={4}
      label="Unit A · Dana Levi"
      currency="ILS"
      busy={false}
      onRefusal={onRefusal}
      onSubmit={onSubmit}
      onCancel={() => {}}
    />,
  );
  return { onSubmit, onRefusal };
}

const amountField = () => screen.getByLabelText(/Amount/) as HTMLInputElement;
const reasonField = () => screen.getByLabelText("Reason") as HTMLInputElement;
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });
const submit = () => fireEvent.submit(screen.getByRole("form", { name: "Write off debt for Unit A · Dana Levi" }));

test("both fields start empty, a warning is shown and no amount is suggested", () => {
  renderForm();
  expect(amountField().value).toBe("");
  expect(reasonField().value).toBe("");
  expect(screen.getByText("A write-off cannot be undone.")).not.toBeNull();
  expect(screen.queryByText(/ILS\s*$/)).toBeNull();
  expect(screen.queryByText(/owe|outstanding|total/i)).toBeNull();
});

test("submits the lease, the typed amount in minor units and the reason exactly as typed", () => {
  const { onSubmit, onRefusal } = renderForm();
  type(amountField(), "4500");
  type(reasonField(), " tenant left ");
  submit();
  expect(onSubmit).toHaveBeenCalledWith({ leaseId: 4, amount: 450000, reason: " tenant left " });
  expect(onRefusal).not.toHaveBeenCalled();
});

test("a decimal amount is converted to minor units", () => {
  const { onSubmit } = renderForm();
  type(amountField(), "4500.50");
  type(reasonField(), "moved abroad");
  submit();
  expect(onSubmit).toHaveBeenCalledWith({ leaseId: 4, amount: 450050, reason: "moved abroad" });
});

test.each(["", "   "])("a reason of %j submits nothing and asks for a reason", (reason) => {
  const { onSubmit, onRefusal } = renderForm();
  type(amountField(), "100");
  type(reasonField(), reason);
  submit();
  expect(onSubmit).not.toHaveBeenCalled();
  expect(onRefusal).toHaveBeenCalledWith("Enter a reason for the write-off.");
});

test.each(["", "abc", "12,50", "-5"])("an amount of %j submits nothing and asks for a plain number", (amount) => {
  const { onSubmit, onRefusal } = renderForm();
  type(amountField(), amount);
  type(reasonField(), "tenant left");
  submit();
  expect(onSubmit).not.toHaveBeenCalled();
  expect(onRefusal).toHaveBeenCalledWith("Enter the amount as a plain number such as 4500 or 4500.50.");
});
