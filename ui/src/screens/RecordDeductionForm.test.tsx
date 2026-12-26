import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandName, DocumentDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { type Answer, callsOf, fakeCall, lease, noRawCall } from "./leaseFixture";

afterEach(cleanup);

const ENDED = lease({ id: 7, displayStatus: "Ended" });
const SETTLEABLE = { currency: "ILS", agreed: 900000, held: 5000, stillToCome: 0, canSettle: true, entries: [] };

const stored = (id: number, originalName: string): DocumentDto => ({
  id,
  originalName,
  size: 100,
  addedAt: "2026-06-20",
  viewableMime: null,
  fileType: "other",
  links: [],
  note: null,
});

const BROWSED = { documents: [stored(31, "window.jpg"), stored(17, "glazier.pdf")] };

async function openDeduction(answers: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall([[ENDED]], {
    get_lease_deposit: () => Promise.resolve(SETTLEABLE),
    browse_documents: () => Promise.resolve(BROWSED),
    ...answers,
  });
  render(<LeasesScreen call={call as unknown as Call} callRaw={noRawCall} />);
  fireEvent.click(await screen.findByRole("button", { name: "Record deduction for lease 7" }));
  return { call, dialog: screen.getByRole("dialog", { name: "Record deduction" }) };
}

const field = (dialog: HTMLElement, label: string) => within(dialog).getByLabelText(label) as HTMLInputElement;
const type = (dialog: HTMLElement, label: string, value: string) =>
  fireEvent.change(field(dialog, label), { target: { value } });
const radio = (dialog: HTMLElement, name: string) =>
  within(dialog).getByRole("radio", { name }) as HTMLInputElement;
const choose = (dialog: HTMLElement, name: string) => fireEvent.click(radio(dialog, name));
const save = (dialog: HTMLElement) => fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
const sent = (call: ReturnType<typeof fakeCall>) =>
  callsOf(call, "record_deposit_deduction").map(([, args]) => args);

function fill(dialog: HTMLElement, kind: string) {
  choose(dialog, kind);
  type(dialog, "Amount", "1200.50");
  type(dialog, "Date of deduction", "2026-07-01");
}

const openPicker = (dialog: HTMLElement) => {
  fireEvent.click(within(dialog).getByRole("button", { name: "Add evidence…" }));
  return within(dialog).getByRole("group", { name: "Choose evidence" });
};

async function pick(dialog: HTMLElement, name: string) {
  const picker = openPicker(dialog);
  fireEvent.click(await within(picker).findByRole("button", { name: new RegExp(name) }));
  await within(dialog).findByRole("button", { name: `Remove ${name}` });
}

const chosen = (dialog: HTMLElement) =>
  within(dialog)
    .queryAllByRole("button", { name: /^Remove / })
    .map((button) => button.getAttribute("aria-label"));

test("no kind is preselected and nothing is prefilled", async () => {
  const { dialog } = await openDeduction();

  const kinds = within(dialog).getAllByRole("radio") as HTMLInputElement[];
  expect(kinds).toHaveLength(4);
  expect(kinds.some((kind) => kind.checked)).toBe(false);
  expect(field(dialog, "Amount").value).toBe("");
  expect(field(dialog, "Date of deduction").value).toBe("");
  expect(within(dialog).queryByRole("button", { name: "Add evidence…" })).toBeNull();
});

const BAD_AMOUNT = "Enter the amount as a plain number such as 4500 or 4500.50.";

test.each([
  [null, "1200", "2026-07-01", "Choose what the deduction is for."],
  ["Unpaid rent", "", "2026-07-01", BAD_AMOUNT],
  ["Unpaid rent", "1,200", "2026-07-01", BAD_AMOUNT],
  ["Unpaid rent", "1200", "", "Choose the date of the deduction."],
  ["Damage", "1200", "2026-07-01", "Add at least one document as evidence."],
  ["Cleaning", "1200", "2026-07-01", "Add at least one document as evidence."],
  ["Other", "1200", "2026-07-01", "Add at least one document as evidence."],
])("kind %s, amount %j and date %j are stopped before anything is sent", async (kind, amount, day, message) => {
  const { call, dialog } = await openDeduction();
  if (kind !== null) choose(dialog, kind);
  type(dialog, "Amount", amount);
  type(dialog, "Date of deduction", day);

  save(dialog);

  expect(within(dialog).getByRole("alert").textContent).toBe(message);
  expect(sent(call)).toEqual([]);
});

test("an unpaid rent Deduction needs no evidence, says where it goes, and reloads the deposit and Ledger", async () => {
  const { call, dialog } = await openDeduction();
  const depositsBefore = callsOf(call, "get_lease_deposit").length;
  const ledgersBefore = callsOf(call, "get_lease_ledger").length;
  fill(dialog, "Unpaid rent");
  expect(within(dialog).getByText("The amount pays the lease's unpaid rent, oldest first.")).toBeTruthy();

  save(dialog);

  await vi.waitFor(() => expect(callsOf(call, "get_lease_deposit").length).toBeGreaterThan(depositsBefore));
  expect(callsOf(call, "get_lease_ledger").length).toBeGreaterThan(ledgersBefore);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(sent(call)).toEqual([
    { leaseId: 7, kind: "UnpaidRent", amount: 120050, deductedOn: "2026-07-01", note: null, documentIds: [] },
  ]);
});

test("two Documents picked and one removed sends the note and only the remaining id", async () => {
  const { call, dialog } = await openDeduction();
  fill(dialog, "Damage");
  type(dialog, "Note (optional)", "Broken window");
  await pick(dialog, "window.jpg");
  await pick(dialog, "glazier.pdf");
  expect(chosen(dialog)).toEqual(["Remove window.jpg", "Remove glazier.pdf"]);

  fireEvent.click(within(dialog).getByRole("button", { name: "Remove window.jpg" }));
  save(dialog);

  await vi.waitFor(() =>
    expect(sent(call)).toEqual([
      {
        leaseId: 7,
        kind: "Damage",
        amount: 120050,
        deductedOn: "2026-07-01",
        note: "Broken window",
        documentIds: [17],
      },
    ]),
  );
});

test("a Document already picked cannot be picked again", async () => {
  const { dialog } = await openDeduction();
  choose(dialog, "Cleaning");
  await pick(dialog, "window.jpg");

  const picker = openPicker(dialog);

  expect(await within(picker).findByRole("button", { name: /window\.jpg/ })).toHaveProperty("disabled", true);
  expect(within(picker).getByRole("button", { name: /glazier\.pdf/ })).toHaveProperty("disabled", false);
});

test("changing between kinds that need evidence keeps it, and changing to Unpaid rent drops it", async () => {
  const { call, dialog } = await openDeduction();
  fill(dialog, "Damage");
  await pick(dialog, "window.jpg");
  choose(dialog, "Other");
  expect(chosen(dialog)).toEqual(["Remove window.jpg"]);

  choose(dialog, "Unpaid rent");
  choose(dialog, "Damage");
  expect(chosen(dialog)).toEqual([]);

  await pick(dialog, "window.jpg");
  openPicker(dialog);
  choose(dialog, "Unpaid rent");
  expect(within(dialog).queryByRole("group", { name: "Choose evidence" })).toBeNull();
  save(dialog);

  await vi.waitFor(() => expect(sent(call)).toHaveLength(1));
  expect(sent(call)[0]).toMatchObject({ kind: "UnpaidRent", documentIds: [] });
});

test("the picker's search box belongs to no form, so Enter there cannot save", async () => {
  const { call, dialog } = await openDeduction();
  fill(dialog, "Damage");
  await pick(dialog, "window.jpg");
  const search = within(openPicker(dialog)).getByLabelText("Search stored documents") as HTMLInputElement;

  fireEvent.keyDown(search, { key: "Enter" });

  expect(search.form).toBeNull();
  expect((within(dialog).getByRole("button", { name: "Save" }) as HTMLButtonElement).form).toBe(
    within(dialog).getByRole("form", { name: "Record deduction" }),
  );
  expect(sent(call)).toEqual([]);
});

test("Escape in the picker closes only the picker and gives focus back", async () => {
  const { dialog } = await openDeduction();
  fill(dialog, "Damage");
  await pick(dialog, "window.jpg");

  fireEvent.keyDown(within(openPicker(dialog)).getByLabelText("Search stored documents"), { key: "Escape" });

  expect(within(dialog).queryByRole("group", { name: "Choose evidence" })).toBeNull();
  expect(screen.getByRole("dialog", { name: "Record deduction" })).toBe(dialog);
  expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Add evidence…" }));
  expect(field(dialog, "Amount").value).toBe("1200.50");
  expect(chosen(dialog)).toEqual(["Remove window.jpg"]);
});

test("a refusal shows Rust's message and keeps everything entered", async () => {
  const message = "that is more than the deposit money still held";
  const { call, dialog } = await openDeduction({
    record_deposit_deduction: () => Promise.reject({ kind: "Domain", message }),
  });
  fill(dialog, "Damage");
  type(dialog, "Amount", "99999");
  type(dialog, "Note (optional)", "Broken window");
  await pick(dialog, "window.jpg");

  save(dialog);

  expect((await within(dialog).findByRole("alert")).textContent).toBe(message);
  expect(sent(call)).toHaveLength(1);
  expect(radio(dialog, "Damage").checked).toBe(true);
  expect(field(dialog, "Amount").value).toBe("99999");
  expect(field(dialog, "Date of deduction").value).toBe("2026-07-01");
  expect(field(dialog, "Note (optional)").value).toBe("Broken window");
  expect(chosen(dialog)).toEqual(["Remove window.jpg"]);
});
