import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Call } from "../ipc/invoke";
import { PostRentButton } from "./PostRentButton";

afterEach(cleanup);

function renderButton(answer: () => Promise<unknown>) {
  const call = vi.fn(answer);
  render(<PostRentButton call={call as unknown as Call} />);
  return call;
}

const postRent = () => fireEvent.click(screen.getByRole("button", { name: "Post rent" }));

test.each([
  [3, "Posted 3 rent charges"],
  [1, "Posted 1 rent charge"],
  [0, "Posted 0 rent charges"],
])("posting shows the count Rust returns (%i)", async (posted, text) => {
  const call = renderButton(() => Promise.resolve({ posted }));
  postRent();

  expect((await screen.findByRole("status")).textContent).toBe(text);
  expect(call).toHaveBeenCalledWith("post_due_rent");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a refusal shows its message and no count", async () => {
  renderButton(() => Promise.reject({ kind: "Locked", message: "Unlock Rentbook first." }));
  postRent();

  expect((await screen.findByRole("alert")).textContent).toBe("Unlock Rentbook first.");
  expect(screen.queryByRole("status")).toBeNull();
});

test("the button is disabled while posting, so a double click makes one call", async () => {
  let finish: (result: { posted: number }) => void = () => {};
  const call = renderButton(() => new Promise((resolve) => (finish = resolve)));
  const button = screen.getByRole("button", { name: "Post rent" }) as HTMLButtonElement;

  fireEvent.click(button);
  fireEvent.click(button);
  expect(button.disabled).toBe(true);
  expect(call).toHaveBeenCalledTimes(1);

  finish({ posted: 2 });
  expect((await screen.findByRole("status")).textContent).toBe("Posted 2 rent charges");
  expect(button.disabled).toBe(false);
});

test("a second post replaces the earlier message", async () => {
  const answers = [Promise.resolve({ posted: 2 }), Promise.resolve({ posted: 0 })];
  renderButton(() => answers.shift()!);
  postRent();
  expect((await screen.findByRole("status")).textContent).toBe("Posted 2 rent charges");

  postRent();
  await vi.waitFor(() => expect(screen.getByRole("status").textContent).toBe("Posted 0 rent charges"));
});
