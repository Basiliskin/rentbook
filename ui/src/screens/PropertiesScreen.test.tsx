import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, PropertyDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { PropertiesScreen } from "./PropertiesScreen";

afterEach(cleanup);

const NO_SPECS = { beds: null, baths: null, areaSqm: null, notes: null };

const HAIFA: PropertyDto = {
  id: 1,
  addressLines: ["12 Invented St", "Haifa"],
  units: [
    { id: 3, label: "Flat A", specs: { beds: 2, baths: 1, areaSqm: 70, notes: null } },
    { id: 4, label: "Flat B", specs: NO_SPECS },
  ],
};

type Answer = (args: unknown) => Promise<unknown>;

function renderProperties(lists: PropertyDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  let listed = 0;
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_properties") {
      return Promise.resolve(lists[Math.min(listed++, lists.length - 1)]);
    }
    return answers[command]?.(args) ?? Promise.resolve(undefined);
  });
  render(<PropertiesScreen call={call as unknown as Call} />);
  return call;
}

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

test("lists each property with its units and specs", async () => {
  renderProperties([[HAIFA]]);
  expect(await screen.findByText("12 Invented St")).not.toBeNull();
  const units = screen.getByRole("list", { name: "Units at 12 Invented St" });
  expect(within(units).getByText("Flat A")).not.toBeNull();
  expect(within(units).getByText("2 bed · 1 bath · 70 m²")).not.toBeNull();
  expect(within(units).getByText("Flat B")).not.toBeNull();
});

test("an empty list says there are no properties yet", async () => {
  renderProperties([[]]);
  expect(await screen.findByText("No properties yet.")).not.toBeNull();
});

test("adding a property sends its address lines and shows the refreshed list", async () => {
  const call = renderProperties([[], [HAIFA]], { add_property: () => Promise.resolve(1) });
  const form = await screen.findByRole("form", { name: "Add property" });
  type(within(form).getByLabelText(/Address/), "12 Invented St\nHaifa");
  fireEvent.submit(form);

  expect(await screen.findByText("12 Invented St")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("add_property", { addressLines: ["12 Invented St", "Haifa"] });
  expect(call.mock.calls.filter(([command]) => command === "list_properties")).toHaveLength(2);
});

test("adding a unit sends its label and specs, with blank specs as null", async () => {
  const withFlatC: PropertyDto = {
    ...HAIFA,
    units: [...HAIFA.units, { id: 5, label: "Flat C", specs: { ...NO_SPECS, beds: 3 } }],
  };
  const call = renderProperties([[HAIFA], [withFlatC]], { add_unit: () => Promise.resolve(5) });
  fireEvent.click(await screen.findByRole("button", { name: "Add unit" }));
  const form = screen.getByRole("form", { name: "Add unit" });
  type(within(form).getByLabelText("Label"), "Flat C");
  type(within(form).getByLabelText("Beds"), "3");
  fireEvent.submit(form);

  expect(await screen.findByText("Flat C")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("add_unit", {
    propertyId: 1,
    label: "Flat C",
    specs: { ...NO_SPECS, beds: 3 },
  });
});

test("editing an address starts from the current lines", async () => {
  const moved: PropertyDto = { ...HAIFA, addressLines: ["14 Invented St", "Haifa"] };
  const call = renderProperties([[HAIFA], [moved]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit address" }));
  const form = screen.getByRole("form", { name: "Edit address" });
  const address = within(form).getByLabelText(/Address/) as HTMLTextAreaElement;
  expect(address.value).toBe("12 Invented St\nHaifa");
  type(address, "14 Invented St\nHaifa");
  fireEvent.submit(form);

  expect(await screen.findByText("14 Invented St")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("edit_property", {
    propertyId: 1,
    addressLines: ["14 Invented St", "Haifa"],
  });
});

test("editing a unit sends its id with the changed label and kept specs", async () => {
  const call = renderProperties([[HAIFA]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit unit Flat A" }));
  const form = screen.getByRole("form", { name: "Edit unit Flat A" });
  type(within(form).getByLabelText("Label"), "Flat 1");
  fireEvent.submit(form);

  await vi.waitFor(() =>
    expect(call).toHaveBeenCalledWith("edit_unit", {
      unitId: 3,
      label: "Flat 1",
      specs: { beds: 2, baths: 1, areaSqm: 70, notes: null },
    }),
  );
  await vi.waitFor(() => expect(screen.queryByRole("form", { name: "Edit unit Flat A" })).toBeNull());
});

test("a duplicate unit label is reported as an alert and the form stays open", async () => {
  renderProperties([[HAIFA]], {
    edit_unit: () =>
      Promise.reject({
        kind: "DuplicateUnitLabel",
        message: 'this property already has a unit labelled "Flat A"',
      }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Edit unit Flat B" }));
  const form = screen.getByRole("form", { name: "Edit unit Flat B" });
  type(within(form).getByLabelText("Label"), "Flat A");
  fireEvent.submit(form);

  expect((await screen.findByRole("alert")).textContent).toBe(
    "Another unit in this property already has that label. Choose a different one.",
  );
  expect(screen.getByRole("form", { name: "Edit unit Flat B" })).not.toBeNull();
});

test("other refusals show the message the app sent", async () => {
  renderProperties([[]], {
    add_property: () =>
      Promise.reject({ kind: "Domain", message: "an address needs at least one non-blank line" }),
  });
  fireEvent.submit(await screen.findByRole("form", { name: "Add property" }));

  expect((await screen.findByRole("alert")).textContent).toBe(
    "an address needs at least one non-blank line",
  );
});

test("a failed load is reported instead of an empty list", async () => {
  const call = vi.fn(() => Promise.reject({ kind: "Locked", message: "the vault is locked" }));
  render(<PropertiesScreen call={call as unknown as Call} />);

  expect((await screen.findByRole("alert")).textContent).toBe("the vault is locked");
  expect(screen.queryByText("No properties yet.")).toBeNull();
});
