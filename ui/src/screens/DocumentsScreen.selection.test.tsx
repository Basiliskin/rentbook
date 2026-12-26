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
    note: null,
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
    evidenceIds: [],
    unlinkedCount: documents.length,
    totalCount: 99,
    typeCounts: { image: 0, pdf: documents.length, other: 0 },
  };
}

type Answer = () => Promise<unknown>;

function fakeCall(answers: BrowseDocumentsDto[], others: Partial<Record<CommandName, Answer>> = {}) {
  let next = 0;
  return vi.fn((command: CommandName, _args?: unknown) => {
    if (command === "browse_documents") {
      const answer = answers[Math.min(next, answers.length - 1)];
      next += 1;
      return Promise.resolve(answer);
    }
    if (command === "view_document") return Promise.resolve(new Uint8Array([1, 2, 3]).buffer);
    return others[command]?.() ?? Promise.resolve(undefined);
  });
}

function renderScreen(answers: BrowseDocumentsDto[] = [browsed(DOCS)], others: Partial<Record<CommandName, Answer>> = {}) {
  const call = fakeCall(answers, others);
  render(<DocumentsScreen call={call as unknown as Call} callRaw={vi.fn() as unknown as RawCall} />);
  return call;
}

const tickBox = (name: string) => screen.getByRole("checkbox", { name: `Select ${name}` }) as HTMLInputElement;
const card = (name: string) => screen.getByRole("button", { name: `Open ${name}` });
const tray = () => screen.queryByRole("region", { name: "Selection" });
const confirmBox = (within_: HTMLElement) => within(within_).getByRole("group", { name: "Confirm delete" });
const callsOf = (call: ReturnType<typeof fakeCall>, name: CommandName) =>
  call.mock.calls.filter(([command]) => command === name);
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

test("Delete in the tray asks first, and Cancel deletes nothing and keeps the Selection", async () => {
  const call = renderScreen();
  await shown();
  fireEvent.click(tickBox("meter-photo.pdf"));
  fireEvent.click(tickBox("notice.pdf"));

  fireEvent.click(within(tray()!).getByRole("button", { name: "Delete" }));
  const confirm = confirmBox(tray()!);
  expect(within(confirm).getByText("Delete 2 documents and their links?")).not.toBeNull();
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));

  expect(callsOf(call, "delete_documents")).toEqual([]);
  expect(within(tray()!).queryByRole("group", { name: "Confirm delete" })).toBeNull();
  expect(within(tray()!).getByText("2 selected")).not.toBeNull();
  expect(ticked()).toEqual(["meter-photo.pdf", "notice.pdf"]);
});

test("the confirm counts one Document in the singular", async () => {
  renderScreen();
  await shown();
  fireEvent.click(tickBox("notice.pdf"));

  fireEvent.click(within(tray()!).getByRole("button", { name: "Delete" }));

  expect(within(confirmBox(tray()!)).getByText("Delete 1 document and its links?")).not.toBeNull();
});

test("Yes in the tray deletes the selected Documents in one call, clears the Selection and reloads", async () => {
  const afterDelete = browsed([DOCS[0], DOCS[1], DOCS[3]]);
  const call = renderScreen([browsed(DOCS), afterDelete]);
  await shown();
  fireEvent.click(tickBox("meter-photo.pdf"));
  fireEvent.click(tickBox("notice.pdf"));

  fireEvent.click(within(tray()!).getByRole("button", { name: "Delete" }));
  await act(async () => {
    fireEvent.click(within(confirmBox(tray()!)).getByRole("button", { name: "Yes" }));
  });

  expect(callsOf(call, "delete_documents")).toEqual([["delete_documents", { documentIds: [52, 40] }]]);
  expect(callsOf(call, "delete_document")).toEqual([]);
  expect(callsOf(call, "browse_documents")).toHaveLength(2);
  expect(tray()).toBeNull();
  expect(screen.queryByRole("button", { name: "Open notice.pdf" })).toBeNull();
  expect(ticked()).toEqual([]);
});

test("a refused bulk delete is shown as an alert and keeps the Selection", async () => {
  const refuse = () => Promise.reject({ kind: "DocumentNotFound", message: "that document no longer exists" });
  const call = renderScreen([browsed(DOCS)], { delete_documents: refuse });
  await shown();
  fireEvent.click(tickBox("gas-cert.pdf"));
  fireEvent.click(tickBox("inventory.ods"));

  fireEvent.click(within(tray()!).getByRole("button", { name: "Delete" }));
  await act(async () => {
    fireEvent.click(within(confirmBox(tray()!)).getByRole("button", { name: "Yes" }));
  });

  expect((await screen.findByRole("alert")).textContent).toBe("that document no longer exists");
  expect(within(tray()!).getByText("2 selected")).not.toBeNull();
  expect(ticked()).toEqual(["gas-cert.pdf", "inventory.ods"]);
  expect(callsOf(call, "browse_documents")).toHaveLength(1);
});

test("a bulk delete refused for a Deduction's last evidence shows Rust's message and deletes nothing", async () => {
  const message = "a deduction would be left without evidence; undo that deduction first";
  const call = renderScreen([browsed(DOCS)], { delete_documents: () => Promise.reject({ kind: "Domain", message }) });
  await shown();
  fireEvent.click(tickBox("meter-photo.pdf"));
  fireEvent.click(tickBox("notice.pdf"));

  fireEvent.click(within(tray()!).getByRole("button", { name: "Delete" }));
  await act(async () => {
    fireEvent.click(within(confirmBox(tray()!)).getByRole("button", { name: "Yes" }));
  });

  expect((await screen.findByRole("alert")).textContent).toBe(message);
  expect(callsOf(call, "delete_documents")).toHaveLength(1);
  expect(card("meter-photo.pdf")).not.toBeNull();
  expect(ticked()).toEqual(["meter-photo.pdf", "notice.pdf"]);
});

test("deleting the Selection from the preview footer closes the preview on a deleted Document", async () => {
  const afterDelete = browsed([DOCS[0], DOCS[1], DOCS[3]]);
  const call = renderScreen([browsed(DOCS), afterDelete]);
  await shown();
  fireEvent.click(card("notice.pdf"));
  await screen.findByRole("dialog", { name: "notice.pdf" });
  fireEvent.keyDown(document.body, { key: " " });
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  expect(within(screen.getByRole("dialog")).getByRole("heading", { level: 2 }).textContent).toBe("meter-photo.pdf");
  fireEvent.keyDown(document.body, { key: " " });

  const footer = within(screen.getByRole("dialog")).getByRole("region", { name: "Selection" });
  fireEvent.click(within(footer).getByRole("button", { name: "Delete" }));
  const confirm = confirmBox(footer);
  expect(within(confirm).getByText("Delete 2 documents and their links?")).not.toBeNull();
  await act(async () => {
    fireEvent.click(within(confirm).getByRole("button", { name: "Yes" }));
  });

  expect(callsOf(call, "delete_documents")).toEqual([["delete_documents", { documentIds: [52, 40] }]]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(tray()).toBeNull();
  expect(screen.queryByRole("button", { name: "Open meter-photo.pdf" })).toBeNull();
});

test("a tile selected from the keyboard can be linked from the tray", async () => {
  renderScreen([
    {
      ...browsed(DOCS),
      records: [{ kind: "tenant", id: 9, label: "Odile Marsh", depth: 0, count: 0, parentLabel: null, hidden: false }],
    },
  ]);
  await shown();
  const box = tickBox("deposit-receipt.pdf");

  box.focus();
  expect(document.activeElement).toBe(box);
  expect(box.tabIndex).toBe(0);
  fireEvent.click(box);

  fireEvent.click(within(tray()!).getByRole("button", { name: "Link to…" }));
  expect(screen.getByRole("dialog", { name: "Link 1 documents" })).not.toBeNull();
});

test("Link to… in the tray links the selected Documents in one call, reloads and keeps the selection", async () => {
  const withTenant: BrowseDocumentsDto = {
    ...browsed(DOCS),
    records: [{ kind: "tenant", id: 9, label: "Odile Marsh", depth: 0, count: 0, parentLabel: null, hidden: false }],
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
