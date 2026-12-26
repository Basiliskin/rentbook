import { act, cleanup, createEvent, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { AttachDocumentHeaders, AttachedDocumentDto, BrowseDocumentsDto, BrowseFilter, CommandError, CommandName, DocumentDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsScreen } from "./DocumentsScreen";

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png", fileType: "image", links: [], note: null };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 4096, addedAt: "2026-11-03", viewableMime: "application/pdf", fileType: "pdf", links: [], note: null };

const BROWSED: BrowseDocumentsDto = {
  documents: [SCAN, CONTRACT],
  records: [
    { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 2, parentLabel: null, hidden: false },
    { kind: "property", id: 5, label: "Birch Lane 9, Hillview", depth: 0, count: 0, parentLabel: null, hidden: false },
    { kind: "tenant", id: 4, label: "Robin Ash", depth: 0, count: 1, parentLabel: null, hidden: false },
    { kind: "expense", id: 31, label: "Repair — 2026-03-10 — 80.00 ILS", depth: 0, count: 0, parentLabel: "General", hidden: false },
    { kind: "vendor", id: 42, label: "Old Glazing Works", depth: 0, count: 0, parentLabel: null, hidden: true },
  ],
  evidenceIds: [],
  unlinkedCount: 0,
  totalCount: 2,
  typeCounts: { image: 1, pdf: 1, other: 0 },
};

const UNLINKED_EMPTY: BrowseDocumentsDto = { ...BROWSED, documents: [] };

const ALL_ARGS = { filter: { search: null, linkedState: "all", records: [], fileTypes: [] } };

function fakeCall() {
  return vi.fn((command: CommandName, args?: unknown) => {
    if (command === "browse_documents") {
      const unlinked = (args as { filter: BrowseFilter }).filter.linkedState === "unlinked";
      return Promise.resolve(unlinked ? UNLINKED_EMPTY : BROWSED);
    }
    return Promise.resolve(undefined);
  });
}

type FakeCall = ReturnType<typeof fakeCall>;
type RawAnswer = (bytes: Uint8Array, headers: AttachDocumentHeaders) => Promise<AttachedDocumentDto>;

const SAVED: AttachedDocumentDto = { documentId: 11, originalName: "boiler-scan.png", outcome: "saved" };

function fakeCallRaw(answer: RawAnswer = () => Promise.resolve(SAVED)) {
  return vi.fn((_command: "attach_document", bytes: Uint8Array, headers: AttachDocumentHeaders) =>
    answer(bytes, headers),
  );
}

type FakeCallRaw = ReturnType<typeof fakeCallRaw>;

function fakeFile(name: string, byteLength = 3, type = "image/png"): File {
  return {
    name,
    type,
    size: byteLength,
    arrayBuffer: () => Promise.resolve(new ArrayBuffer(byteLength)),
  } as unknown as File;
}

function unreadableFile(name: string): File {
  return {
    name,
    type: "application/pdf",
    size: 10,
    arrayBuffer: () => Promise.reject(new Error("permission denied")),
  } as unknown as File;
}

const refusal = (kind: CommandError["kind"], message: string, existingDocumentId?: number): CommandError =>
  existingDocumentId === undefined ? { kind, message } : { kind, message, existingDocumentId };

const callsOf = (call: FakeCall, name: CommandName) => call.mock.calls.filter(([command]) => command === name);
const headersOf = (callRaw: FakeCallRaw, index: number) => callRaw.mock.calls[index][2];

async function renderScreen(call: FakeCall, callRaw: FakeCallRaw) {
  const view = render(<DocumentsScreen call={call as unknown as Call} callRaw={callRaw as unknown as RawCall} />);
  await screen.findByText("boiler-scan.png");
  return view.container.querySelector(".doc-gallery") as HTMLElement;
}

async function drop(target: Element, files: File[]) {
  await act(async () => {
    fireEvent.drop(target, { dataTransfer: { files, types: ["Files"] } });
  });
}

const report = () => screen.findByRole("region", { name: "Upload report" });
const linkedButton = (label: "All" | "Unlinked") => screen.getByRole("button", { name: new RegExp(`^${label}`) });

function tick(kind: string, name: RegExp) {
  const button = screen.getByRole("button", { name: new RegExp(`^${kind}`) });
  if (button.getAttribute("aria-expanded") !== "true") fireEvent.click(button);
  const group = screen.getByRole("group", { name: new RegExp(`^${kind}`) });
  fireEvent.click(within(group).getByRole("checkbox", { name }));
}

const linkHeaders = (callRaw: FakeCallRaw, index: number) =>
  Object.keys(headersOf(callRaw, index)).filter((key) => key === "entityKind" || key === "entityId");

class NoopIntersectionObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return [];
  }
}

const scrollIntoView = vi.fn();

beforeEach(() => {
  scrollIntoView.mockClear();
  Element.prototype.scrollIntoView = scrollIntoView;
  globalThis.IntersectionObserver = NoopIntersectionObserver as unknown as typeof IntersectionObserver;
});

afterEach(cleanup);

test("a drop with nothing ticked sends no record headers", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);

  await drop(page, [fakeFile("lease scan.png", 5)]);
  await report();

  const headers = headersOf(callRaw, 0);
  expect(Object.keys(headers).sort()).toEqual(["byteLength", "fileName", "mime"]);
  expect(headers.fileName).toBe("lease%20scan.png");
  expect(headers.byteLength).toBe("5");
  expect(headers.mime).toBe("image/png");
});

test("a drop while Unlinked is chosen sends no record headers", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);
  fireEvent.click(linkedButton("Unlinked"));
  await vi.waitFor(() => expect(callsOf(call, "browse_documents")).toHaveLength(2));

  await drop(page, [fakeFile("receipt.png")]);
  await report();

  expect(linkHeaders(callRaw, 0)).toEqual([]);
});

test("a drop with exactly one ticked property links each file to it, even while searching", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);
  tick("Property", /^Elm Row/);
  fireEvent.change(screen.getByRole("searchbox", { name: "Search documents by name or note" }), { target: { value: "boiler" } });

  await drop(page, [fakeFile("a.png"), fakeFile("b.png")]);
  await report();

  for (const index of [0, 1]) {
    expect(headersOf(callRaw, index).entityKind).toBe("property");
    expect(headersOf(callRaw, index).entityId).toBe("1");
  }
});

test("a drop with exactly one ticked tenant links the file to that tenant", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);
  tick("Tenant", /^Robin Ash/);

  await drop(page, [fakeFile("id-card.png")]);
  await report();

  expect(headersOf(callRaw, 0).entityKind).toBe("tenant");
  expect(headersOf(callRaw, 0).entityId).toBe("4");
});

test.each([
  ["Expense", /^Repair/, "expense", "31"],
  ["Vendor", /^Old Glazing Works/, "vendor", "42"],
] as const)("a drop and Add files with exactly one ticked %s link the file to it", async (kind, name, entityKind, entityId) => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);
  tick(kind, name);

  await drop(page, [fakeFile("receipt.png")]);
  await report();
  await act(async () => {
    fireEvent.change(screen.getByLabelText("Add files"), { target: { files: [fakeFile("invoice.png")] } });
  });
  await vi.waitFor(() => expect(callRaw).toHaveBeenCalledTimes(2));

  for (const index of [0, 1]) {
    expect(headersOf(callRaw, index).entityKind).toBe(entityKind);
    expect(headersOf(callRaw, index).entityId).toBe(entityId);
  }
});

test.each([
  ["two properties in one drop-down", [["Property", /^Elm Row/], ["Property", /^Birch Lane/]]],
  ["a property and a tenant", [["Property", /^Elm Row/], ["Tenant", /^Robin Ash/]]],
  ["only a file type", [["Type", /^Images/]]],
] as const)("a drop with %s ticked saves the file Unlinked", async (_case, ticks) => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);
  for (const [kind, name] of ticks) tick(kind, name);

  await drop(page, [fakeFile("scan.png")]);
  await report();

  expect(linkHeaders(callRaw, 0)).toEqual([]);
});

test("a drop with only a search typed saves the file Unlinked", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);
  fireEvent.change(screen.getByRole("searchbox", { name: "Search documents by name or note" }), { target: { value: "boiler" } });

  await drop(page, [fakeFile("scan.png")]);
  await report();

  expect(linkHeaders(callRaw, 0)).toEqual([]);
});

test("files are sent one after another, never together", async () => {
  const call = fakeCall();
  let finishFirst!: () => void;
  const callRaw = fakeCallRaw(() =>
    callRaw.mock.calls.length === 1
      ? new Promise((resolve) => {
          finishFirst = () => resolve(SAVED);
        })
      : Promise.resolve(SAVED),
  );
  const page = await renderScreen(call, callRaw);

  await drop(page, [fakeFile("first.png"), fakeFile("second.png")]);
  expect(callRaw).toHaveBeenCalledTimes(1);
  expect(screen.getByText("Uploading 1 of 2…")).toBeTruthy();

  await act(async () => finishFirst());
  await report();
  expect(callRaw).toHaveBeenCalledTimes(2);
  expect(headersOf(callRaw, 1).fileName).toBe("second.png");
});

test("one refused file does not stop the next, and the grid refreshes once after the batch", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw((_bytes, headers) =>
    headers.fileName === "bad.png" ? Promise.reject(refusal("Validation", "the file name is not valid")) : Promise.resolve(SAVED),
  );
  const page = await renderScreen(call, callRaw);

  await drop(page, [fakeFile("one.png"), fakeFile("bad.png"), fakeFile("three.png")]);
  const shown = await report();

  expect(callRaw).toHaveBeenCalledTimes(3);
  expect(headersOf(callRaw, 2).fileName).toBe("three.png");
  expect(within(shown).getByText("2 files saved, 1 refused")).toBeTruthy();
  expect(within(shown).getByText("bad.png")).toBeTruthy();
  expect(within(shown).getByText("the file name is not valid")).toBeTruthy();
  expect(callsOf(call, "browse_documents")).toHaveLength(2);
});

test("saved, linked, already-here and refused files are counted apart, naming the stored file", async () => {
  const answers: Record<string, () => Promise<AttachedDocumentDto>> = {
    "new.png": () => Promise.resolve({ documentId: 20, originalName: "new.png", outcome: "saved" }),
    "deed-copy.pdf": () => Promise.resolve({ documentId: 12, originalName: "contract.pdf", outcome: "linked" }),
    "photo-again.png": () =>
      Promise.resolve({ documentId: 11, originalName: "boiler-scan.png", outcome: "alreadyOnRecord" }),
    "huge.mov": () => Promise.reject(refusal("DocumentTooLarge", "the file is larger than 25 MB")),
  };
  const callRaw = fakeCallRaw((_bytes, headers) => answers[headers.fileName]());
  const page = await renderScreen(fakeCall(), callRaw);
  tick("Property", /^Elm Row/);

  await drop(page, Object.keys(answers).map((name) => fakeFile(name)));
  const shown = await report();

  expect(
    within(shown).getByText("1 file saved, 1 already stored and now linked, 1 already on this record, 1 refused"),
  ).toBeTruthy();
  const linked = within(shown).getByRole("list", { name: "Linked files" });
  expect(within(linked).getByText("deed-copy.pdf")).toBeTruthy();
  expect(within(linked).getByText("Already stored as contract.pdf, now linked")).toBeTruthy();
  const alreadyHere = within(shown).getByRole("list", { name: "Files already on this record" });
  expect(within(alreadyHere).getByText("photo-again.png")).toBeTruthy();
  expect(within(alreadyHere).getByText("Already on this record as boiler-scan.png")).toBeTruthy();
  const refused = within(shown).getByRole("list", { name: "Refused files" });
  expect(within(refused).getAllByRole("listitem")).toHaveLength(1);
  expect(within(shown).queryByText("new.png")).toBeNull();
});

test("an unreadable file is reported and never sent", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);

  await drop(page, [unreadableFile("locked.pdf"), fakeFile("fine.png")]);
  const shown = await report();

  expect(callRaw).toHaveBeenCalledTimes(1);
  expect(headersOf(callRaw, 0).fileName).toBe("fine.png");
  expect(within(shown).getByText("locked.pdf")).toBeTruthy();
  expect(within(shown).getByText("could not be read")).toBeTruthy();
  expect(within(shown).getByText("1 file saved, 1 refused")).toBeTruthy();
});

test("each refusal kind gets its own reason", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw((_bytes, headers) => {
    if (headers.fileName === "huge.mov") return Promise.reject(refusal("DocumentTooLarge", "the file is larger than 25 MB"));
    return Promise.reject(refusal("UnknownLinkedEntity", "that record no longer exists"));
  });
  const page = await renderScreen(call, callRaw);

  await drop(page, [fakeFile("huge.mov"), fakeFile("orphan.png")]);
  const shown = await report();

  const rows = within(shown).getAllByRole("listitem");
  expect(within(rows[0]).getByText("too large")).toBeTruthy();
  expect(within(rows[1]).getByText("that record no longer exists")).toBeTruthy();
  expect(within(shown).queryByRole("button", { name: "See existing" })).toBeNull();
});

test("a file over 25 MB is sent, and only Rust decides it is too large", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);

  await drop(page, [fakeFile("walkthrough.mp4", 26 * 1024 * 1024, "video/mp4")]);
  const shown = await report();

  expect(callRaw).toHaveBeenCalledTimes(1);
  expect(within(shown).getByText("1 file saved")).toBeTruthy();
});

test("an Unlinked drop of a stored file shows already stored, and See existing finds the tile", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw(() =>
    Promise.reject(refusal("DocumentAlreadyStored", "this file is already stored", 12)),
  );
  const page = await renderScreen(call, callRaw);
  fireEvent.click(linkedButton("Unlinked"));
  await screen.findByText("No documents match.");

  await drop(page, [fakeFile("contract-copy.pdf", 3, "application/pdf")]);
  const shown = await report();

  const row = within(shown).getByText("contract-copy.pdf").closest("li") as HTMLElement;
  expect(within(row).getByText("already stored")).toBeTruthy();
  const browsesBefore = callsOf(call, "browse_documents").length;

  fireEvent.click(within(row).getByRole("button", { name: "See existing" }));

  const tile = (await screen.findByRole("button", { name: "Open contract.pdf" })).closest("li") as HTMLElement;
  await vi.waitFor(() => expect(tile.className).toContain("doc-tile-highlight"));
  expect(callsOf(call, "browse_documents").slice(browsesBefore)).toEqual([["browse_documents", ALL_ARGS]]);
  // The scroll runs in the tile's effect, which React may run after the class is committed.
  await vi.waitFor(() => expect(scrollIntoView).toHaveBeenCalledTimes(1));
  expect(scrollIntoView.mock.contexts[0]).toBe(tile);
  expect(linkedButton("All").getAttribute("aria-pressed")).toBe("true");
});

test("dragover is accepted on the whole page and a drop on the filter toolbar uploads", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);

  const dragOver = createEvent.dragOver(page);
  fireEvent(page, dragOver);
  expect(dragOver.defaultPrevented).toBe(true);

  await drop(page.querySelector(".doc-filter-bar") as HTMLElement, [fakeFile("from-toolbar.png")]);
  await report();
  expect(callRaw).toHaveBeenCalledTimes(1);
});

test("a drop with no files starts no upload and shows no report", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  const page = await renderScreen(call, callRaw);

  await act(async () => {
    fireEvent.drop(page, { dataTransfer: { files: [], types: ["text/plain"] } });
  });

  expect(callRaw).not.toHaveBeenCalled();
  expect(screen.queryByRole("region", { name: "Upload report" })).toBeNull();
});

test("Add files uploads every picked file", async () => {
  const call = fakeCall();
  const callRaw = fakeCallRaw();
  await renderScreen(call, callRaw);
  const input = screen.getByLabelText("Add files") as HTMLInputElement;
  expect(input.multiple).toBe(true);

  await act(async () => {
    fireEvent.change(input, { target: { files: [fakeFile("one.png"), fakeFile("two.png")] } });
  });
  const shown = await report();

  expect(callRaw).toHaveBeenCalledTimes(2);
  expect(within(shown).getByText("2 files saved")).toBeTruthy();
});
