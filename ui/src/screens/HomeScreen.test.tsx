import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { HomeScreen } from "./HomeScreen";

afterEach(cleanup);

function callAnswering(lock: () => Promise<void>) {
  return vi.fn((command: string) => (command === "lock" ? lock() : Promise.resolve([])));
}

function renderHome(lock: () => Promise<void>) {
  const call = callAnswering(lock);
  const onLocked = vi.fn();
  render(<HomeScreen call={call as unknown as Call} activationWarning={null} onLocked={onLocked} />);
  fireEvent.click(screen.getByRole("button", { name: "Lock" }));
  return { call, onLocked };
}

test("Lock locks the vault and leaves Home", async () => {
  const { call, onLocked } = renderHome(() => Promise.resolve());
  await vi.waitFor(() => expect(onLocked).toHaveBeenCalledOnce());
  expect(call).toHaveBeenCalledWith("lock");
});

test("Lock on an already locked vault still leaves Home", async () => {
  const { onLocked } = renderHome(() => Promise.reject({ kind: "Locked", message: "the vault is locked" }));
  await vi.waitFor(() => expect(onLocked).toHaveBeenCalledOnce());
});

test("a failed lock stays on Home and says so", async () => {
  const { onLocked } = renderHome(() => Promise.reject({ kind: "Internal", message: "could not lock" }));
  expect((await screen.findByRole("alert")).textContent).toBe("could not lock");
  expect(onLocked).not.toHaveBeenCalled();
});

test("an activation warning is shown as an alert", () => {
  render(
    <HomeScreen
      call={callAnswering(() => Promise.resolve()) as unknown as Call}
      activationWarning="leases not activated"
      onLocked={vi.fn()}
    />,
  );
  expect(screen.getByRole("alert").textContent).toBe("leases not activated");
});

test("no activation warning means no alert", async () => {
  render(
    <HomeScreen
      call={callAnswering(() => Promise.resolve()) as unknown as Call}
      activationWarning={null}
      onLocked={vi.fn()}
    />,
  );
  await screen.findByText("No properties yet.");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("Home opens on the Properties section and keeps the Lock button", async () => {
  const { call } = renderHome(() => new Promise(() => {}));
  expect(screen.getByRole("button", { name: "Lock" })).not.toBeNull();
  expect(screen.getByRole("button", { name: "Properties" }).getAttribute("aria-current")).toBe("page");
  expect(await screen.findByRole("heading", { name: "Properties" })).not.toBeNull();
  expect(call).toHaveBeenCalledWith("list_properties");
});

test("the Tenants entry switches Home to the Tenants section", async () => {
  const { call } = renderHome(() => new Promise(() => {}));
  expect(screen.getByRole("button", { name: "Properties" })).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Tenants" }));

  expect(screen.getByRole("button", { name: "Tenants" }).getAttribute("aria-current")).toBe("page");
  expect(await screen.findByRole("heading", { name: "Tenants" })).not.toBeNull();
  expect(screen.queryByRole("heading", { name: "Properties" })).toBeNull();
  expect(call).toHaveBeenCalledWith("list_tenants");
});

test("the Leases entry switches Home to the Leases section", async () => {
  const { call } = renderHome(() => new Promise(() => {}));
  fireEvent.click(screen.getByRole("button", { name: "Leases" }));

  expect(screen.getByRole("button", { name: "Leases" }).getAttribute("aria-current")).toBe("page");
  expect(await screen.findByRole("heading", { name: "Leases" })).not.toBeNull();
  expect(call).toHaveBeenCalledWith("list_leases");
});
