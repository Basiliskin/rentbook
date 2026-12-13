import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BrowseDocumentsDto, CommandName, DocumentDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsScreen } from "./DocumentsScreen";

function doc(id: number, originalName: string, viewableMime: string | null = "application/pdf"): DocumentDto {
  return {
    id,
    originalName,
    size: 100,
    addedAt: "2026-11-01",
    viewableMime,
    fileType: viewableMime === null ? "other" : "pdf",
    links: [],
  };
}

const DOCS = [
  doc(31, "gas-cert.pdf"),
  doc(17, "deposit-receipt.pdf"),
  doc(52, "meter-photo.pdf"),
  doc(8, "inventory.ods", null),
  doc(40, "notice.pdf"),
];

function browsed(documents: DocumentDto[]): BrowseDocumentsDto {
  return {
    documents,
    records: [],
    unlinkedCount: documents.length,
    totalCount: 99,
    typeCounts: { image: 0, pdf: documents.length, other: 0 },
  };
}

function fakeCall(answers: BrowseDocumentsDto[]) {
  let next = 0;
  return vi.fn((command: CommandName) => {
    if (command === "browse_documents") {
      const answer = answers[Math.min(next, answers.length - 1)];
      next += 1;
      return Promise.resolve(answer);
    }
    return Promise.resolve(undefined);
  });
}

function renderScreen(answers: BrowseDocumentsDto[] = [browsed(DOCS)]) {
  const call = fakeCall(answers);
  render(<DocumentsScreen call={call as unknown as Call} callRaw={vi.fn() as unknown as RawCall} />);
  return call;
}

const tickBox = (name: string) => screen.getByRole("checkbox", { name: `Select ${name}` }) as HTMLInputElement;
const card = (name: string) => screen.getByRole("button", { name: `Open ${name}` });
const tray = () => screen.queryByRole("region", { name: "Selection" });
const ticked = () =>
  DOCS.map((document) => document.originalName).filter((name) => screen.queryByRole("checkbox", { name: `Select ${name}` }) && tickBox(name).checked);

async function shown() {
  await screen.findByRole("checkbox", { name: "Select gas-cert.pdf" });
}

class FakeIntersectionObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return [];
  }
}

beforeEach(() => {
  globalThis.IntersectionObserver = FakeIntersectionObserver as unknown as typeof IntersectionObserver;
});

afterEach(cleanup);

test("the tick box selects a card without opening it", async () => {
  renderScreen();
  await shown();

  fireEvent.click(tickBox("deposit-receipt.pdf"));

  expect(ticked()).toEqual(["deposit-receipt.pdf"]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(within(tray()!).getByText("1 selected")).not.toBeNull();
});

test("a card click opens it while nothing is selected and selects it once anything is", async () => {
  renderScreen();
  await shown();
  const grid = screen.getByRole("list", { name: "Documents" });
  expect(grid.classList.contains("is-selecting")).toBe(false);

  fireEvent.click(card("gas-cert.pdf"));
  expect(await screen.findByRole("dialog", { name: "gas-cert.pdf" })).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));

  fireEvent.click(tickBox("gas-cert.pdf"));
  expect(grid.classList.contains("is-selecting")).toBe(true);
  fireEvent.click(card("notice.pdf"));
  fireEvent.click(card("inventory.ods"));

  expect(screen.queryByRole("dialog")).toBeNull();
  expect(ticked()).toEqual(["gas-cert.pdf", "inventory.ods", "notice.pdf"]);

  fireEvent.click(card("notice.pdf"));
  expect(ticked()).toEqual(["gas-cert.pdf", "inventory.ods"]);
});

test("Shift+click selects the range in the order the page shows, both downwards and upwards", async () => {
  renderScreen();
  await shown();

  fireEvent.click(tickBox("deposit-receipt.pdf"));
  fireEvent.click(card("inventory.ods"), { shiftKey: true });
  expect(ticked()).toEqual(["deposit-receipt.pdf", "meter-photo.pdf", "inventory.ods"]);

  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  fireEvent.click(tickBox("notice.pdf"));
  fireEvent.click(tickBox("deposit-receipt.pdf"), { shiftKey: true });
  expect(ticked()).toEqual(["deposit-receipt.pdf", "meter-photo.pdf", "inventory.ods", "notice.pdf"]);
});

test("a Shift+click range adds to what was already selected", async () => {
  renderScreen();
  await shown();

  fireEvent.click(tickBox("gas-cert.pdf"));
  fireEvent.click(tickBox("inventory.ods"));
  fireEvent.click(card("notice.pdf"), { shiftKey: true });

  expect(ticked()).toEqual(["gas-cert.pdf", "inventory.ods", "notice.pdf"]);
});

test("the tray offers Select all shown, then Deselect shown, and Clear hides it", async () => {
  renderScreen();
  await shown();
  expect(tray()).toBeNull();

  fireEvent.click(tickBox("meter-photo.pdf"));
  const bar = tray()!;
  expect(within(bar).queryByRole("button", { name: /Delete/ })).toBeNull();

  fireEvent.click(within(bar).getByRole("button", { name: "Select all 5 shown" }));
  expect(within(bar).getByText("5 selected")).not.toBeNull();
  expect(ticked()).toHaveLength(5);

  fireEvent.click(within(bar).getByRole("button", { name: "Deselect shown" }));
  expect(tray()).toBeNull();
  expect(ticked()).toEqual([]);

  fireEvent.click(tickBox("meter-photo.pdf"));
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  expect(tray()).toBeNull();
  expect(screen.getByRole("list", { name: "Documents" }).classList.contains("is-selecting")).toBe(false);
});

test("a reload that narrows the list drops the ids no longer shown", async () => {
  const narrowed = browsed([DOCS[0], DOCS[2], DOCS[4]]);
  renderScreen([browsed(DOCS), narrowed]);
  await shown();

  fireEvent.click(tickBox("gas-cert.pdf"));
  fireEvent.click(tickBox("deposit-receipt.pdf"));
  fireEvent.click(tickBox("inventory.ods"));
  expect(within(tray()!).getByText("3 selected")).not.toBeNull();

  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: /^Unlinked/ }));
  });

  await screen.findByText("1 selected");
  expect(within(tray()!).getByRole("button", { name: "Select all 3 shown" })).not.toBeNull();
  expect(screen.queryByRole("checkbox", { name: "Select deposit-receipt.pdf" })).toBeNull();
});

test("deleting a selected Document drops it from the selection", async () => {
  const afterDelete = browsed([DOCS[0], DOCS[1], DOCS[3], DOCS[4]]);
  const call = renderScreen([browsed(DOCS), afterDelete]);
  await shown();

  fireEvent.click(tickBox("meter-photo.pdf"));
  fireEvent.click(tickBox("notice.pdf"));
  const tile = card("meter-photo.pdf").closest("li") as HTMLElement;
  fireEvent.click(within(tile).getByRole("button", { name: "Delete" }));
  await act(async () => {
    fireEvent.click(within(tile).getByRole("button", { name: "Yes, delete" }));
  });

  expect(call).toHaveBeenCalledWith("delete_document", { documentId: 52 });
  await screen.findByText("1 selected");
  expect(tickBox("notice.pdf").checked).toBe(true);
});

test("Link to… in the tray links the selected Documents in one call, reloads and keeps the selection", async () => {
  const withTenant: BrowseDocumentsDto = {
    ...browsed(DOCS),
    records: [{ kind: "tenant", id: 9, label: "Odile Marsh", depth: 0, count: 0, parentLabel: null }],
  };
  const call = renderScreen([withTenant]);
  await shown();

  fireEvent.click(tickBox("gas-cert.pdf"));
  fireEvent.click(tickBox("notice.pdf"));
  fireEvent.click(within(tray()!).getByRole("button", { name: "Link to…" }));
  const dialog = screen.getByRole("dialog", { name: "Link 2 documents" });
  fireEvent.click(within(dialog).getByRole("checkbox"));
  const browsesBefore = call.mock.calls.filter(([command]) => command === "browse_documents").length;
  await act(async () => {
    fireEvent.click(within(dialog).getByRole("button", { name: "Apply to 2 documents" }));
  });

  expect(call).toHaveBeenCalledWith("bulk_link_documents", {
    documentIds: [31, 40],
    changes: [{ kind: "tenant", entityId: 9, link: true }],
  });
  expect(call.mock.calls.filter(([command]) => command === "link_document")).toEqual([]);
  expect(call.mock.calls.filter(([command]) => command === "browse_documents").length).toBe(browsesBefore + 1);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(ticked()).toEqual(["gas-cert.pdf", "notice.pdf"]);
});
