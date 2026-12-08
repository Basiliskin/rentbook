import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { HomeScreen } from "./HomeScreen";

afterEach(cleanup);

function renderHome(result: Promise<void>) {
  const call = vi.fn(() => result);
  const onLocked = vi.fn();
  render(<HomeScreen call={call as unknown as Call} onLocked={onLocked} />);
  fireEvent.click(screen.getByRole("button", { name: "Lock" }));
  return { call, onLocked };
}

test("Lock locks the vault and leaves Home", async () => {
  const { call, onLocked } = renderHome(Promise.resolve());
  await vi.waitFor(() => expect(onLocked).toHaveBeenCalledOnce());
  expect(call).toHaveBeenCalledWith("lock");
});

test("Lock on an already locked vault still leaves Home", async () => {
  const { onLocked } = renderHome(Promise.reject({ kind: "Locked", message: "the vault is locked" }));
  await vi.waitFor(() => expect(onLocked).toHaveBeenCalledOnce());
});

test("a failed lock stays on Home and says so", async () => {
  const { onLocked } = renderHome(Promise.reject({ kind: "Internal", message: "could not lock" }));
  expect((await screen.findByRole("alert")).textContent).toBe("could not lock");
  expect(onLocked).not.toHaveBeenCalled();
});
