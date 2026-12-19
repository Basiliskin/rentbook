import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { CommandError, DocumentDto, DocumentLinkDto, RecordRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { DocumentLinkDialog } from "./DocumentLinkDialog";

const PROPERTY: DocumentLinkDto = { kind: "property", id: 1, label: "14 Larch Lane" };
const UNIT: DocumentLinkDto = { kind: "unit", id: 3, label: "Flat 3" };
const LEASE: DocumentLinkDto = { kind: "lease", id: 3, label: "Flat 3 · Ines Varga" };
const TENANT: DocumentLinkDto = { kind: "tenant", id: 6, label: "Ines Varga" };
const OTHER_TENANT: DocumentLinkDto = { kind: "tenant", id: 7, label: "Teodor Blum" };

const RECORDS: RecordRowDto[] = [
  { ...PROPERTY, depth: 0, count: 0, parentLabel: null, hidden: false },
  { ...UNIT, depth: 1, count: 2, parentLabel: "14 Larch Lane", hidden: false },
  { ...LEASE, depth: 2, count: 1, parentLabel: "Flat 3", hidden: false },
  { ...TENANT, depth: 0, count: 3, parentLabel: null, hidden: false },
  { ...OTHER_TENANT, depth: 0, count: 0, parentLabel: null, hidden: false },
];

function doc(id: number, links: DocumentLinkDto[]): DocumentDto {
  return { id, originalName: `scan-${id}.pdf`, size: 10, addedAt: "2026-10-02", viewableMime: null, fileType: "other", links, note: null };
}

const SELECTED = [doc(21, [UNIT, TENANT]), doc(22, [UNIT, TENANT]), doc(23, [LEASE, TENANT])];

function renderDialog(answer: () => Promise<unknown> = () => Promise.resolve(undefined)) {
  const call = vi.fn(answer);
  const onApplied = vi.fn();
  const onClose = vi.fn();
  render(
    <DocumentLinkDialog
      call={call as unknown as Call}
      documents={SELECTED}
      records={RECORDS}
      onApplied={onApplied}
      onClose={onClose}
    />,
  );
  return { call, onApplied, onClose };
}

const labelOf = (box: HTMLElement) => box.querySelector(".document-links-label")?.textContent;
const row = (label: string) => {
  const found = screen.getAllByRole("checkbox").find((box) => labelOf(box) === label);
  if (!found) throw new Error(`no row ${label}`);
  return found;
};
const state = (label: string) => row(label).getAttribute("aria-checked");
const applyButton = () => screen.getByRole("button", { name: "Apply to 3 documents" }) as HTMLButtonElement;

afterEach(cleanup);

test("rows are ticked, mixed with 'on k of n', or empty from the direct links of the selected Documents", () => {
  renderDialog();

  expect(state("Ines Varga")).toBe("true");
  expect(state("Flat 3 · Ines Varga")).toBe("mixed");
  expect(row("Flat 3 · Ines Varga").textContent).toContain("on 1 of 3");
  expect(state("Flat 3")).toBe("mixed");
  expect(row("Flat 3").textContent).toContain("on 2 of 3");
  expect(state("Teodor Blum")).toBe("false");
  expect(row("Teodor Blum").textContent).not.toContain("of 3");
});

test("a Document linked only to a Unit or Lease does not count toward its Property", () => {
  renderDialog();

  expect(state("14 Larch Lane")).toBe("false");
});

test("the record search keeps matching rows and the rows they sit under", () => {
  renderDialog();

  fireEvent.change(screen.getByRole("searchbox", { name: "Search records" }), { target: { value: "ines" } });

  const labels = screen.getAllByRole("checkbox").map(labelOf);
  expect(labels).toEqual(["14 Larch Lane", "Flat 3", "Flat 3 · Ines Varga", "Ines Varga"]);
});

test("clicks only stage: empty to link and back, ticked to unlink and back, mixed to link, unlink, unchanged", () => {
  const { call } = renderDialog();
  expect(applyButton().disabled).toBe(true);

  fireEvent.click(row("Teodor Blum"));
  expect(state("Teodor Blum")).toBe("true");
  expect(row("Teodor Blum").textContent).toContain("will link");
  expect(applyButton().disabled).toBe(false);
  fireEvent.click(row("Teodor Blum"));
  expect(state("Teodor Blum")).toBe("false");
  expect(applyButton().disabled).toBe(true);

  fireEvent.click(row("Ines Varga"));
  expect(state("Ines Varga")).toBe("false");
  expect(row("Ines Varga").textContent).toContain("will unlink");
  fireEvent.click(row("Ines Varga"));
  expect(state("Ines Varga")).toBe("true");

  fireEvent.click(row("Flat 3"));
  expect(state("Flat 3")).toBe("true");
  fireEvent.click(row("Flat 3"));
  expect(state("Flat 3")).toBe("false");
  fireEvent.click(row("Flat 3"));
  expect(state("Flat 3")).toBe("mixed");
  expect(row("Flat 3").textContent).toContain("on 2 of 3");
  expect(applyButton().disabled).toBe(true);

  expect(call).not.toHaveBeenCalled();
});

test("Apply sends one bulk_link_documents call with only the staged rows", async () => {
  const { call, onApplied, onClose } = renderDialog();

  fireEvent.click(row("14 Larch Lane"));
  fireEvent.click(row("Ines Varga"));
  fireEvent.click(row("Flat 3 · Ines Varga"));
  await act(async () => {
    fireEvent.click(applyButton());
  });

  expect(call).toHaveBeenCalledTimes(1);
  expect(call).toHaveBeenCalledWith("bulk_link_documents", {
    documentIds: [21, 22, 23],
    changes: [
      { kind: "property", entityId: 1, link: true },
      { kind: "tenant", entityId: 6, link: false },
      { kind: "lease", entityId: 3, link: true },
    ],
  });
  expect(onApplied).toHaveBeenCalledTimes(1);
  expect(onClose).not.toHaveBeenCalled();
});

test.each<CommandError>([
  { kind: "UnknownLinkedEntity", message: "that record no longer exists" },
  { kind: "DocumentNotFound", message: "one of the documents was deleted" },
])("a refused Apply ($kind) shows the reason and keeps the dialog and the staged rows", async (refusal) => {
  const { call, onApplied, onClose } = renderDialog(() => Promise.reject(refusal));

  fireEvent.click(row("Teodor Blum"));
  await act(async () => {
    fireEvent.click(applyButton());
  });

  expect(screen.getByRole("alert").textContent).toBe(refusal.message);
  expect(screen.getByRole("dialog", { name: "Link 3 documents" })).not.toBeNull();
  expect(state("Teodor Blum")).toBe("true");
  expect(applyButton().disabled).toBe(false);
  expect(call).toHaveBeenCalledTimes(1);
  expect(onApplied).not.toHaveBeenCalled();
  expect(onClose).not.toHaveBeenCalled();
});

test("Escape closes the dialog and does not reach a window listener around it", () => {
  const { onClose } = renderDialog();
  const outer = vi.fn();
  window.addEventListener("keydown", outer);

  fireEvent.keyDown(screen.getByRole("searchbox", { name: "Search records" }), { key: "Escape" });
  fireEvent.keyDown(row("Ines Varga"), { key: "Escape" });

  window.removeEventListener("keydown", outer);
  expect(onClose).toHaveBeenCalledTimes(2);
  expect(outer).not.toHaveBeenCalled();
});

test("Cancel closes without calling anything", () => {
  const { call, onClose } = renderDialog();

  fireEvent.click(row("Teodor Blum"));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

  expect(onClose).toHaveBeenCalledTimes(1);
  expect(call).not.toHaveBeenCalled();
});

test("the record search ignores case and spaces, keeps same-named units under their own property, and says when nothing matches", () => {
  const records: RecordRowDto[] = [
    { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 0, parentLabel: null, hidden: false },
    { kind: "unit", id: 2, label: "Flat 1", depth: 1, count: 0, parentLabel: "Elm Row 4, Lakeside", hidden: false },
    { kind: "lease", id: 3, label: "Flat 1 — Robin Ash", depth: 2, count: 0, parentLabel: "Flat 1", hidden: false },
    { kind: "unit", id: 5, label: "Attic", depth: 1, count: 0, parentLabel: "Elm Row 4, Lakeside", hidden: false },
    { kind: "property", id: 6, label: "Oak Lane 9, Hillview", depth: 0, count: 0, parentLabel: null, hidden: false },
    { kind: "unit", id: 7, label: "Flat 1", depth: 1, count: 0, parentLabel: "Oak Lane 9, Hillview", hidden: false },
  ];
  render(<DocumentLinkDialog call={vi.fn() as unknown as Call} documents={SELECTED} records={records} onApplied={vi.fn()} onClose={vi.fn()} />);
  const search = (text: string) =>
    fireEvent.change(screen.getByRole("searchbox", { name: "Search records" }), { target: { value: text } });
  const labels = () => screen.getAllByRole("checkbox").map(labelOf);

  search(" FLAT 1 ");
  expect(labels()).toEqual(["Elm Row 4, Lakeside", "Flat 1", "Flat 1 — Robin Ash", "Oak Lane 9, Hillview", "Flat 1"]);

  search("oak");
  expect(labels()).toEqual(["Oak Lane 9, Hillview", "Flat 1"]);

  search("birch");
  expect(screen.getByRole("status").textContent).toBe("No record matches “birch”.");
  expect(screen.queryByRole("list", { name: "Records" })).toBeNull();
});

const PROPERTY_REPAIR: RecordRowDto = { kind: "expense", id: 31, label: "Repair — 2026-03-10 — 80.00 ILS", depth: 0, count: 0, parentLabel: "14 Larch Lane", hidden: false };
const GENERAL_REPAIR: RecordRowDto = { kind: "expense", id: 32, label: "Repair — 2026-03-10 — 80.00 ILS", depth: 0, count: 0, parentLabel: "General", hidden: false };
const VISIBLE_VENDOR: RecordRowDto = { kind: "vendor", id: 41, label: "Invented Plumbing", depth: 0, count: 0, parentLabel: null, hidden: false };
const HIDDEN_VENDOR: RecordRowDto = { kind: "vendor", id: 42, label: "Old Glazing Works", depth: 0, count: 0, parentLabel: null, hidden: true };

function renderWithExpensesAndVendors() {
  const call = vi.fn(() => Promise.resolve(undefined));
  render(
    <DocumentLinkDialog
      call={call as unknown as Call}
      documents={SELECTED}
      records={[...RECORDS, PROPERTY_REPAIR, GENERAL_REPAIR, VISIBLE_VENDOR, HIDDEN_VENDOR]}
      onApplied={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  return call;
}

test("the search names expenses and vendors", () => {
  renderDialog();

  expect(screen.getByRole("searchbox", { name: "Search records" }).getAttribute("placeholder")).toBe(
    "Search properties, units, leases, tenants, expenses and vendors",
  );
});

test("an Expense row shows the detail Rust sent, so same-named Expenses can be told apart", () => {
  renderWithExpensesAndVendors();

  const repairs = screen.getAllByRole("checkbox").filter((box) => labelOf(box) === PROPERTY_REPAIR.label);
  expect(repairs.map((box) => box.querySelector("small")?.textContent)).toEqual(["14 Larch Lane", "General"]);
  expect(row("Flat 3").textContent).not.toContain("14 Larch Lane");
});

test("only a hidden Vendor row shows the hidden pill", () => {
  renderWithExpensesAndVendors();

  expect(row("Old Glazing Works").querySelector(".pill.pill-ended")?.textContent).toBe("hidden");
  expect(row("Invented Plumbing").querySelector(".pill")).toBeNull();
});

test("Apply links a staged Expense and a staged hidden Vendor", async () => {
  const call = renderWithExpensesAndVendors();

  fireEvent.click(screen.getAllByRole("checkbox").filter((box) => labelOf(box) === GENERAL_REPAIR.label)[1]);
  fireEvent.click(row("Old Glazing Works"));
  await act(async () => {
    fireEvent.click(applyButton());
  });

  expect(call).toHaveBeenCalledWith("bulk_link_documents", {
    documentIds: [21, 22, 23],
    changes: [
      { kind: "expense", entityId: 32, link: true },
      { kind: "vendor", entityId: 42, link: true },
    ],
  });
});
