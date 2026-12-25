import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, LeaseRowDto, PropertyDto, TenantDto } from "../ipc/contract";
import { SUPPORTED_COUNTRIES } from "../ipc/countries";
import type { Call } from "../ipc/invoke";
import { noRawCall } from "./leaseFixture";
import { PropertiesScreen } from "./PropertiesScreen";

afterEach(cleanup);

const NO_SPECS = { beds: null, baths: null, areaSqm: null, notes: null };

const HAIFA_ADDRESS = {
  street: "Invented St",
  houseNumber: "12",
  city: "Haifa",
  postalCode: null,
  country: "IL",
};

const HAIFA: PropertyDto = {
  id: 1,
  address: { ...HAIFA_ADDRESS, needsReview: false, preservedLines: [] },
  units: [
    { id: 3, label: "Flat A", specs: { beds: 2, baths: 1, areaSqm: 70, notes: null } },
    { id: 4, label: "Flat B", specs: NO_SPECS },
  ],
};

const MIGRATED: PropertyDto = {
  id: 2,
  address: {
    street: "7 Invented Lane",
    houseNumber: null,
    city: "",
    postalCode: null,
    country: "",
    needsReview: true,
    preservedLines: ["Flat 3", "Invented Town 0000"],
  },
  units: [],
};

type Answer = (args: unknown) => Promise<unknown>;

interface Fixtures {
  tenants?: TenantDto[];
  leases?: LeaseRowDto[];
  openRequest?: number;
  openPropertyId?: number;
  propertiesListed?: Promise<void>;
}

function renderProperties(
  lists: PropertyDto[][],
  answers: Partial<Record<CommandName, Answer>> = {},
  { tenants = [], leases = [], openRequest = 0, openPropertyId, propertiesListed }: Fixtures = {},
) {
  let listed = 0;
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_properties") {
      const list = lists[Math.min(listed++, lists.length - 1)];
      return propertiesListed ? propertiesListed.then(() => list) : Promise.resolve(list);
    }
    if (command === "list_tenants") return Promise.resolve(tenants);
    if (command === "list_leases") return Promise.resolve(leases);
    return answers[command]?.(args) ?? Promise.resolve(undefined);
  });
  const screenFor = (request: number) => (
    <PropertiesScreen
      call={call as unknown as Call}
      callRaw={noRawCall}
      openRequest={request}
      openPropertyId={openPropertyId}
    />
  );
  const { rerender } = render(screenFor(openRequest));
  return Object.assign(call, { requestOpen: (request: number) => rerender(screenFor(request)) });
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

function type(field: HTMLElement, value: string) {
  fireEvent.change(field, { target: { value } });
}

function fillAddress(form: HTMLElement, fields: Record<string, string>) {
  for (const [label, value] of Object.entries(fields)) {
    type(within(form).getByLabelText(label), value);
  }
}

test("lists each property with its units and specs", async () => {
  renderProperties([[HAIFA]]);
  expect(await screen.findByText("Invented St 12, Haifa, IL")).not.toBeNull();
  const units = screen.getByRole("table", { name: "Units at Invented St 12, Haifa, IL" });
  expect(within(units).getByText("Flat A")).not.toBeNull();
  expect(within(units).getByText("2 bed · 1 bath · 70 m²")).not.toBeNull();
  expect(within(units).getByText("Flat B")).not.toBeNull();
});

test("an empty list says there are no properties yet", async () => {
  renderProperties([[]]);
  expect(await screen.findByText("No properties yet.")).not.toBeNull();
});

test("adding a property sends the structured address with the picked country", async () => {
  const call = renderProperties([[], [HAIFA]], { add_property: () => Promise.resolve(1) }, OPENED);
  const form = await screen.findByRole("form", { name: "Add property" });
  fillAddress(form, { Street: "Invented St", "House number": "12", City: "Haifa", Country: "IL" });
  fireEvent.submit(form);

  expect(await screen.findByText("Invented St 12, Haifa, IL")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("add_property", { address: HAIFA_ADDRESS });
  expect(call.mock.calls.filter(([command]) => command === "list_properties")).toHaveLength(2);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("adding a unit sends its label and specs, with blank specs as null", async () => {
  const withFlatC: PropertyDto = {
    ...HAIFA,
    units: [...HAIFA.units, { id: 5, label: "Flat C", specs: { ...NO_SPECS, beds: 3 } }],
  };
  const call = renderProperties([[HAIFA], [withFlatC]], { add_unit: () => Promise.resolve(5) });
  fireEvent.click(await screen.findByRole("button", { name: "+ Add unit" }));
  const form = within(panel()).getByRole("form", { name: "Add unit" });
  type(within(form).getByLabelText("Label"), "Flat C");
  type(within(form).getByLabelText("Beds"), "3");
  fireEvent.submit(form);

  expect(await screen.findByText("Flat C")).not.toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(call).toHaveBeenCalledWith("add_unit", {
    propertyId: 1,
    label: "Flat C",
    specs: { ...NO_SPECS, beds: 3 },
  });
});

test("the country picker offers the supported countries after a blank prompt", async () => {
  renderProperties([[]], {}, OPENED);
  const form = await screen.findByRole("form", { name: "Add property" });
  const country = within(form).getByLabelText("Country") as HTMLSelectElement;

  expect(country.value).toBe("");
  expect(country.options[0].textContent).toBe("Choose a country");
  expect(country.options[0].disabled).toBe(true);
  expect(country.options).toHaveLength(SUPPORTED_COUNTRIES.length + 1);
  expect(within(country).getByRole("option", { name: "Israel" })).toHaveProperty("value", "IL");
});

test("editing an address starts from the current fields", async () => {
  const moved: PropertyDto = { ...HAIFA, address: { ...HAIFA.address, houseNumber: "14" } };
  const call = renderProperties([[HAIFA], [moved]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit" }));
  const form = within(panel()).getByRole("form", { name: "Edit address" });
  expect((within(form).getByLabelText("Street") as HTMLInputElement).value).toBe("Invented St");
  expect((within(form).getByLabelText("Country") as HTMLSelectElement).value).toBe("IL");
  fillAddress(form, { "House number": "14" });
  fireEvent.submit(form);

  expect(await screen.findByText("Invented St 14, Haifa, IL")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("edit_property", {
    propertyId: 1,
    address: { ...HAIFA_ADDRESS, houseNumber: "14" },
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a property awaiting review shows a badge and its old address lines", async () => {
  renderProperties([[MIGRATED]]);

  expect(await screen.findByText("Needs review")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Fix address" }));
  const lines = within(panel()).getByRole("list", { name: "Old address lines" });
  expect(within(lines).getByText("Flat 3")).not.toBeNull();
  expect(within(lines).getByText("Invented Town 0000")).not.toBeNull();
});

test("saving a complete address for a property awaiting review clears the badge", async () => {
  const reviewed: PropertyDto = {
    ...MIGRATED,
    address: {
      street: "Invented Lane",
      houseNumber: "7",
      city: "Invented Town",
      postalCode: "0000",
      country: "IL",
      needsReview: false,
      preservedLines: [],
    },
  };
  const call = renderProperties([[MIGRATED], [reviewed]]);
  fireEvent.click(await screen.findByRole("button", { name: "Fix address" }));
  const form = within(panel()).getByRole("form", { name: "Edit address" });
  expect((within(form).getByLabelText("Street") as HTMLInputElement).value).toBe("7 Invented Lane");
  expect((within(form).getByLabelText("Country") as HTMLSelectElement).value).toBe("");
  expect(within(panel()).getByRole("list", { name: "Old address lines" })).not.toBeNull();
  fillAddress(form, {
    Street: "Invented Lane",
    "House number": "7",
    City: "Invented Town",
    "Postal code": "0000",
    Country: "IL",
  });
  fireEvent.submit(form);

  expect(await screen.findByText("Invented Lane 7, 0000 Invented Town, IL")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("edit_property", {
    propertyId: 2,
    address: {
      street: "Invented Lane",
      houseNumber: "7",
      city: "Invented Town",
      postalCode: "0000",
      country: "IL",
    },
  });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText("Needs review")).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  expect(within(panel()).getByRole("form", { name: "Edit address" })).not.toBeNull();
  expect(within(panel()).queryByRole("list", { name: "Old address lines" })).toBeNull();
});

test("editing a unit sends its id with the changed label and kept specs", async () => {
  const call = renderProperties([[HAIFA]]);
  fireEvent.click(await screen.findByRole("button", { name: "Edit unit Flat A" }));
  const form = within(panel()).getByRole("form", { name: "Edit unit Flat A" });
  type(within(form).getByLabelText("Label"), "Flat 1");
  fireEvent.submit(form);

  await vi.waitFor(() =>
    expect(call).toHaveBeenCalledWith("edit_unit", {
      unitId: 3,
      label: "Flat 1",
      specs: { beds: 2, baths: 1, areaSqm: 70, notes: null },
    }),
  );
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("a duplicate unit label is reported as an alert and the panel stays open", async () => {
  renderProperties([[HAIFA]], {
    edit_unit: () =>
      Promise.reject({
        kind: "DuplicateUnitLabel",
        message: 'this property already has a unit labelled "Flat A"',
      }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Edit unit Flat B" }));
  const form = within(panel()).getByRole("form", { name: "Edit unit Flat B" });
  type(within(form).getByLabelText("Label"), "Flat A");
  fireEvent.submit(form);

  expect((await panelAlert()).textContent).toBe(
    "Another unit in this property already has that label. Choose a different one.",
  );
  expect(within(panel()).getByRole("form", { name: "Edit unit Flat B" })).not.toBeNull();
  expectNoAlertOutsidePanel();
});

const SPEC_REFUSALS = [
  {
    kind: "InvalidBeds",
    field: "Beds",
    value: "51",
    message: "beds must be a whole number from 0 to 50",
    shown: "Beds must be a whole number from 0 to 50.",
  },
  {
    kind: "InvalidBaths",
    field: "Baths",
    value: "2.5",
    message: "baths must be a whole number from 0 to 50",
    shown: "Baths must be a whole number from 0 to 50.",
  },
  {
    kind: "InvalidArea",
    field: "Area (m²)",
    value: "0",
    message: "area must be between 1 and 100000 m²",
    shown: "Area must be a whole number of m² from 1 to 100000.",
  },
];

test.each(SPEC_REFUSALS)("an $kind refusal from add_unit shows its own text", async ({ kind, field, value, message, shown }) => {
  const call = renderProperties([[HAIFA]], {
    add_unit: () => Promise.reject({ kind, message }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "+ Add unit" }));
  const form = within(panel()).getByRole("form", { name: "Add unit" });
  type(within(form).getByLabelText("Label"), "Flat C");
  type(within(form).getByLabelText(field), value);
  fireEvent.submit(form);

  expect((await panelAlert()).textContent).toBe(shown);
  expect(call).toHaveBeenCalledWith("add_unit", expect.anything());
  expect(within(panel()).getByRole("form", { name: "Add unit" })).not.toBeNull();
  expectNoAlertOutsidePanel();
});

const ADDRESS_REFUSALS = [
  { kind: "MissingStreet", message: "an address needs a street", shown: "Enter the street." },
  { kind: "MissingCity", message: "an address needs a city", shown: "Enter the city." },
  {
    kind: "InvalidCountry",
    message: "choose a country from the list",
    shown: "Choose a country from the list.",
  },
];

test.each(ADDRESS_REFUSALS)("an $kind refusal from add_property shows its own text", async ({ kind, message, shown }) => {
  renderProperties([[]], { add_property: () => Promise.reject({ kind, message }) }, OPENED);
  const form = await screen.findByRole("form", { name: "Add property" });
  fillAddress(form, { Street: "Invented St", City: "Haifa", Country: "IL" });
  fireEvent.submit(form);

  expect((await panelAlert()).textContent).toBe(shown);
  expectNoAlertOutsidePanel();
  expect((within(form).getByLabelText("Street") as HTMLInputElement).value).toBe("Invented St");
});

test("other refusals show the message the app sent", async () => {
  renderProperties([[HAIFA]], {
    add_unit: () => Promise.reject({ kind: "Domain", message: "that property is not on record" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "+ Add unit" }));
  const form = within(panel()).getByRole("form", { name: "Add unit" });
  type(within(form).getByLabelText("Label"), "Flat C");
  fireEvent.submit(form);

  expect((await panelAlert()).textContent).toBe("that property is not on record");
  expect(screen.getByRole("dialog")).not.toBeNull();
});

test("a failed load is reported instead of an empty list", async () => {
  const call = vi.fn(() => Promise.reject({ kind: "Locked", message: "the vault is locked" }));
  render(<PropertiesScreen call={call as unknown as Call} callRaw={noRawCall} />);

  expect((await screen.findByRole("alert")).textContent).toBe("the vault is locked");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText("No properties yet.")).toBeNull();
});

test("an edit address refusal shows inside the panel and keeps it open", async () => {
  renderProperties([[HAIFA]], {
    edit_property: () => Promise.reject({ kind: "MissingCity", message: "an address needs a city" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "Edit" }));
  const form = within(panel()).getByRole("form", { name: "Edit address" });
  fillAddress(form, { City: "" });
  fireEvent.submit(form);

  expect((await panelAlert()).textContent).toBe("Enter the city.");
  expect(within(panel()).getByRole("form", { name: "Edit address" })).not.toBeNull();
  expectNoAlertOutsidePanel();
});

test("the panel closes on Escape", async () => {
  renderProperties([[]], {}, OPENED);
  await screen.findByRole("dialog", { name: "Add property" });
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the panel closes on a click on the scrim but not inside it", async () => {
  renderProperties([[]], {}, OPENED);
  const dialog = await screen.findByRole("dialog", { name: "Add property" });
  fireEvent.click(dialog);
  expect(screen.getByRole("dialog")).not.toBeNull();
  fireEvent.click(dialog.parentElement as HTMLElement);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("Cancel closes the Add property panel without saving", async () => {
  const call = renderProperties([[]], {}, OPENED);
  const dialog = await screen.findByRole("dialog", { name: "Add property" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(call).not.toHaveBeenCalledWith("add_property", expect.anything());
});

test("a refusal shown in a closed panel is gone when the next panel opens", async () => {
  renderProperties([[HAIFA]], {
    add_unit: () => Promise.reject({ kind: "Domain", message: "that property is not on record" }),
  });
  fireEvent.click(await screen.findByRole("button", { name: "+ Add unit" }));
  fireEvent.submit(within(panel()).getByRole("form", { name: "Add unit" }));
  await panelAlert();
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Edit unit Flat A" }));
  expect(within(panel()).queryByRole("alert")).toBeNull();
});

const STREET: PropertyDto = {
  id: 9,
  address: { ...HAIFA_ADDRESS, needsReview: false, preservedLines: [] },
  units: ["1", "2", "3", "4", "5"].map((label, index) => ({
    id: 11 + index,
    label: `Flat ${label}`,
    specs: NO_SPECS,
  })),
};

const TENANTS: TenantDto[] = [
  { id: 1, displayName: "Ada Invented", phone: null, email: null, notes: null },
  { id: 2, displayName: "Bo Invented", phone: null, email: null, notes: null },
  { id: 3, displayName: "Cy Invented", phone: null, email: null, notes: null },
];

function lease(
  id: number,
  unitId: number,
  displayStatus: LeaseRowDto["displayStatus"],
  currentRent: number,
  tenantIds: number[],
  isHoldover = false,
): LeaseRowDto {
  return {
    id,
    unitId,
    tenantIds,
    start: "2026-01-01",
    end: "2026-12-31",
    currentRent,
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

const LEASES: LeaseRowDto[] = [
  lease(1, 11, "Ended", 90000, [3]),
  lease(2, 11, "Active", 120000, [1]),
  lease(3, 12, "Active", 150000, [1, 2], true),
  lease(4, 13, "Signed", 110000, [2]),
  lease(5, 14, "Draft", 100000, [3]),
  lease(6, 15, "Ended", 80000, [3]),
];

function unitRow(label: string) {
  const table = screen.getByRole("table", { name: "Units at Invented St 12, Haifa, IL" });
  const row = within(table).getByText(label).closest("tr") as HTMLElement;
  const [, , tenant, rent, status] = within(row).getAllByRole("cell");
  return { tenant: tenant.textContent, rent: rent.textContent, status: status.textContent };
}

test("each unit's status pill, tenant and rent come from the lease that sets the pill", async () => {
  renderProperties([[STREET]], {}, { tenants: TENANTS, leases: LEASES });
  await screen.findByText("Invented St 12, Haifa, IL");

  expect(unitRow("Flat 1")).toEqual({ tenant: "Ada Invented", rent: "1200.00 EUR", status: "Active" });
  expect(unitRow("Flat 2")).toEqual({
    tenant: "Ada Invented, Bo Invented",
    rent: "1500.00 EUR",
    status: "Holdover",
  });
  expect(unitRow("Flat 3")).toEqual({ tenant: "Bo Invented", rent: "1100.00 EUR", status: "Signed" });
  expect(unitRow("Flat 4")).toEqual({ tenant: "Cy Invented", rent: "1000.00 EUR", status: "Draft" });
  expect(unitRow("Flat 5")).toEqual({ tenant: "—", rent: "—", status: "Vacant" });
  expect(screen.getByText("Holdover").className).toBe("pill pill-holdover");
});

test("Documents on a property card and on a unit row each open that entity's documents", async () => {
  const call = renderProperties([[HAIFA]], { list_documents: () => Promise.resolve([]) });
  const documentCalls = () => call.mock.calls.filter(([command]) => command === "list_documents");

  fireEvent.click(await screen.findByRole("button", { name: "Documents for Invented St 12, Haifa, IL" }));
  expect(await within(panel()).findByText("No documents yet.")).not.toBeNull();
  expect(documentCalls().at(-1)?.[1]).toEqual({ kind: "property", entityId: 1 });

  fireEvent.keyDown(panel(), { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Documents for unit Flat A" }));
  expect(await within(panel()).findByText("No documents yet.")).not.toBeNull();
  expect(documentCalls().at(-1)?.[1]).toEqual({ kind: "unit", entityId: 3 });
  expect(documentCalls()).toHaveLength(2);
});

test("arriving with a property id opens its Edit address panel once the list loads", async () => {
  let listProperties = () => {};
  const propertiesListed = new Promise<void>((resolve) => {
    listProperties = resolve;
  });
  renderProperties([[HAIFA, MIGRATED]], {}, { openPropertyId: 2, propertiesListed });
  expect(screen.queryByRole("dialog")).toBeNull();

  listProperties();
  const dialog = await screen.findByRole("dialog", { name: "Edit address" });
  const form = within(dialog).getByRole("form", { name: "Edit address" });
  expect((within(form).getByLabelText("Street") as HTMLInputElement).value).toBe("7 Invented Lane");
});

test("the arrival panel closes on Escape and does not come back after a later reload", async () => {
  const withFlatC: PropertyDto = { ...HAIFA, units: [...HAIFA.units, { id: 5, label: "Flat C", specs: NO_SPECS }] };
  const call = renderProperties(
    [[HAIFA, MIGRATED], [withFlatC, MIGRATED]],
    { add_unit: () => Promise.resolve(5) },
    { openPropertyId: 2 },
  );
  await screen.findByRole("dialog", { name: "Edit address" });

  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();

  fireEvent.click(screen.getAllByRole("button", { name: "+ Add unit" })[0]);
  const form = within(panel()).getByRole("form", { name: "Add unit" });
  type(within(form).getByLabelText("Label"), "Flat C");
  fireEvent.submit(form);
  expect(await screen.findByText("Flat C")).not.toBeNull();
  expect(call).toHaveBeenCalledWith("add_unit", { propertyId: 1, label: "Flat C", specs: NO_SPECS });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("arriving with a property id that no longer exists shows the plain page without an error", async () => {
  renderProperties([[MIGRATED]], {}, { openPropertyId: 99 });
  expect(await screen.findByText("Needs review")).not.toBeNull();

  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Fix address" }));
  expect(screen.getByRole("dialog", { name: "Edit address" })).not.toBeNull();
});

test("+ Add property still opens Add property after arriving with a property id", async () => {
  const call = renderProperties([[HAIFA, MIGRATED]], {}, { openPropertyId: 2 });
  await screen.findByRole("dialog", { name: "Edit address" });
  fireEvent.keyDown(window, { key: "Escape" });

  call.requestOpen(1);
  expect(await screen.findByRole("dialog", { name: "Add property" })).not.toBeNull();
});
