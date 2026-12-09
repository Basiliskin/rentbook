import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { PageHeader } from "./PageHeader";

afterEach(cleanup);

test("without an action it shows the crumb and title and no button", () => {
  render(<PageHeader title="Properties" />);
  expect(screen.getByText("Rentbook / Properties")).toBeTruthy();
  expect(screen.getByRole("heading", { level: 1, name: "Properties" })).toBeTruthy();
  expect(screen.queryByRole("button")).toBeNull();
});

test("with an action it shows a primary button that calls onClick", () => {
  const onClick = vi.fn();
  render(<PageHeader title="Properties" action={{ label: "+ Add property", onClick }} />);
  const button = screen.getByRole("button", { name: "+ Add property" });
  expect(button.classList.contains("btn-primary")).toBe(true);
  expect(button).toHaveProperty("type", "button");
  fireEvent.click(button);
  expect(onClick).toHaveBeenCalledTimes(1);
  expect(screen.getByText("Rentbook / Properties")).toBeTruthy();
  expect(screen.getByRole("heading", { level: 1, name: "Properties" })).toBeTruthy();
});
