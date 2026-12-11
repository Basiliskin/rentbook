import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BrowseDocumentsDto, CommandName, DocumentDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsScreen } from "./DocumentsScreen";

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png" };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 4096, addedAt: "2026-11-03", viewableMime: "application/pdf" };
const SHEET: DocumentDto = { id: 13, originalName: "inventory.ods", size: 512, addedAt: "2026-11-04", viewableMime: null };

const BROWSED: BrowseDocumentsDto = {
  documents: [SCAN, CONTRACT, SHEET],
  records: [
    { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 5 },
    { kind: "unit", id: 2, label: "Flat B", depth: 1, count: 3 },
    { kind: "lease", id: 3, label: "Flat B · Robin Ash", depth: 2, count: 1 },
    { kind: "tenant", id: 4, label: "Robin Ash", depth: 0, count: 2 },
  ],
  unlinkedCount: 6,
  totalCount: 42,
};

const ALL_ARGS = { search: null, unlinkedOnly: false, recordKind: null, recordId: null };

type Answer = (args: unknown) => Promise<unknown>;

function fakeCall(answers: Partial<Record<CommandName, Answer>> = {}) {
  return vi.fn((command: CommandName, args?: unknown) => {
    const answer = answers[command];
    if (answer) return answer(args);
    if (command === "browse_documents") return Promise.resolve(BROWSED);
    if (command === "view_document") return Promise.resolve(new Uint8Array([1, 2, 3]).buffer);
    return Promise.resolve(undefined);
  });
}

type FakeCall = ReturnType<typeof fakeCall>;

const callsOf = (call: FakeCall, name: CommandName) => call.mock.calls.filter(([command]) => command === name);

function renderScreen(call: FakeCall) {
  return render(<DocumentsScreen call={call as unknown as Call} callRaw={vi.fn() as unknown as RawCall} />);
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

class FakeIntersectionObserver {
  static live = new Set<FakeIntersectionObserver>();
  readonly elements: Element[] = [];

  constructor(private readonly callback: IntersectionObserverCallback) {
    FakeIntersectionObserver.live.add(this);
  }

  observe(element: Element) {
    this.elements.push(element);
  }

  unobserve() {}

  takeRecords() {
    return [];
  }

  disconnect() {
    FakeIntersectionObserver.live.delete(this);
  }

  report(element: Element, isIntersecting: boolean) {
    const entry = { target: element, isIntersecting } as IntersectionObserverEntry;
    this.callback([entry], this as unknown as IntersectionObserver);
  }
}

async function setInView(element: Element, isIntersecting: boolean) {
  await act(async () => {
    for (const observer of FakeIntersectionObserver.live) {
      if (observer.elements.includes(element)) observer.report(element, isIntersecting);
    }
  });
}

const tileOf = async (name: string) =>
  (await screen.findByRole("button", { name: `Open ${name}` })).closest("li") as HTMLElement;
const filterRow = (label: RegExp) =>
  within(screen.getByRole("complementary", { name: "Filter documents" })).getByRole("button", { name: label });

let urlCount = 0;
const createObjectURL = vi.fn((_blob: Blob) => `blob:rentbook/${++urlCount}`);
const revokeObjectURL = vi.fn((_url: string) => undefined);

beforeEach(() => {
  urlCount = 0;
  createObjectURL.mockClear();
  revokeObjectURL.mockClear();
  URL.createObjectURL = createObjectURL;
  URL.revokeObjectURL = revokeObjectURL;
  FakeIntersectionObserver.live.clear();
  globalThis.IntersectionObserver = FakeIntersectionObserver as unknown as typeof IntersectionObserver;
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("filter rows and counts come from the browse_documents answer", async () => {
  const call = fakeCall();
  renderScreen(call);

  expect((await screen.findByRole("button", { name: /^All/ })).textContent).toBe("All42");
  expect(filterRow(/^Unlinked only/).textContent).toBe("Unlinked only6");
  expect(filterRow(/^Flat B ·/).textContent).toBe("Flat B · Robin Ash1");
  expect(filterRow(/^Elm Row/).className).toContain("doc-filter-depth-0");
  expect(filterRow(/^Flat B\d/).className).toContain("doc-filter-depth-1");
  expect(filterRow(/^Flat B ·/).className).toContain("doc-filter-depth-2");
  expect(filterRow(/^All/).getAttribute("aria-pressed")).toBe("true");
  expect(call).toHaveBeenCalledWith("browse_documents", ALL_ARGS);
});

test("clicking a record asks for that record's documents", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  fireEvent.click(filterRow(/^Flat B\d/));

  await vi.waitFor(() =>
    expect(call).toHaveBeenLastCalledWith("browse_documents", {
      search: null,
      unlinkedOnly: false,
      recordKind: "unit",
      recordId: 2,
    }),
  );
  expect(filterRow(/^Flat B\d/).getAttribute("aria-pressed")).toBe("true");
});

test("Unlinked only drops the selected record from the request", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  fireEvent.click(filterRow(/^Robin Ash/));
  fireEvent.click(filterRow(/^Unlinked only/));

  await vi.waitFor(() =>
    expect(call).toHaveBeenLastCalledWith("browse_documents", {
      search: null,
      unlinkedOnly: true,
      recordKind: null,
      recordId: null,
    }),
  );
});

test("typing quickly sends one search with the full text", async () => {
  vi.useFakeTimers();
  const call = fakeCall();
  renderScreen(call);
  await act(async () => {});
  const search = screen.getByRole("searchbox", { name: "Search documents" });

  fireEvent.change(search, { target: { value: "l" } });
  fireEvent.change(search, { target: { value: "le" } });
  fireEvent.change(search, { target: { value: "lea" } });
  await act(async () => {
    vi.advanceTimersByTime(299);
  });
  expect(callsOf(call, "browse_documents")).toHaveLength(1);

  await act(async () => {
    vi.advanceTimersByTime(1);
  });
  expect(callsOf(call, "browse_documents")).toHaveLength(2);
  expect(call).toHaveBeenLastCalledWith("browse_documents", { ...ALL_ARGS, search: "lea" });
});

test("a late reply to an older request does not replace the newer one", async () => {
  const older = deferred<BrowseDocumentsDto>();
  const newer = deferred<BrowseDocumentsDto>();
  const replies = [Promise.resolve(BROWSED), older.promise, newer.promise];
  const call = fakeCall({ browse_documents: () => replies.shift() ?? Promise.resolve(BROWSED) });
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  fireEvent.click(filterRow(/^Unlinked only/));
  fireEvent.click(filterRow(/^Robin Ash/));
  await act(async () => newer.resolve({ ...BROWSED, documents: [CONTRACT] }));
  await act(async () => older.resolve({ ...BROWSED, documents: [SHEET] }));

  expect(screen.getByText("contract.pdf")).not.toBeNull();
  expect(screen.queryByText("inventory.ods")).toBeNull();
});

test("PDF and unviewable tiles never fetch their bytes", async () => {
  const call = fakeCall();
  renderScreen(call);

  for (const name of ["contract.pdf", "inventory.ods"]) await setInView(await tileOf(name), true);

  expect(callsOf(call, "view_document")).toHaveLength(0);
  expect(within(await tileOf("contract.pdf")).getByText("PDF")).not.toBeNull();
  expect(within(await tileOf("inventory.ods")).getByText("File")).not.toBeNull();
});

test("an image tile loads its thumbnail only once it is in view", async () => {
  const call = fakeCall();
  renderScreen(call);
  const tile = await tileOf("boiler-scan.png");
  await act(async () => {});
  expect(callsOf(call, "view_document")).toHaveLength(0);

  await setInView(tile, true);

  expect(call).toHaveBeenCalledWith("view_document", { documentId: SCAN.id });
  expect(tile.querySelector("img")?.getAttribute("src")).toBe("blob:rentbook/1");
});

test("no more than four thumbnails load at the same time", async () => {
  const images = Array.from({ length: 6 }, (_, i) => ({ ...SCAN, id: 100 + i, originalName: `photo-${i}.jpg` }));
  const pending = new Map<number, ReturnType<typeof deferred<ArrayBuffer>>>();
  const call = fakeCall({
    browse_documents: () => Promise.resolve({ ...BROWSED, documents: images }),
    view_document: (args) => {
      const reply = deferred<ArrayBuffer>();
      pending.set((args as { documentId: number }).documentId, reply);
      return reply.promise;
    },
  });
  renderScreen(call);

  for (const image of images) await setInView(await tileOf(image.originalName), true);
  expect(pending.size).toBe(4);

  await act(async () => pending.get(100)?.resolve(new ArrayBuffer(1)));
  expect(pending.size).toBe(5);
  await act(async () => pending.get(101)?.resolve(new ArrayBuffer(1)));
  expect(pending.size).toBe(6);
});

test("a tile that leaves the view frees its thumbnail", async () => {
  const call = fakeCall();
  renderScreen(call);
  const tile = await tileOf("boiler-scan.png");
  await setInView(tile, true);
  expect(tile.querySelector("img")).not.toBeNull();

  await setInView(tile, false);

  expect(revokeObjectURL).toHaveBeenCalledWith("blob:rentbook/1");
  expect(tile.querySelector("img")).toBeNull();
});

test("opening an image tile shows it in the document viewer", async () => {
  const call = fakeCall();
  renderScreen(call);

  fireEvent.click(await screen.findByRole("button", { name: "Open boiler-scan.png" }));

  expect(await screen.findByRole("dialog", { name: "boiler-scan.png" })).not.toBeNull();
  expect(screen.getByRole("region", { name: "Viewing boiler-scan.png" })).not.toBeNull();
  expect((screen.getByRole("button", { name: "Open inventory.ods" }) as HTMLButtonElement).disabled).toBe(true);
});

test("Delete asks first and cancelling deletes nothing", async () => {
  const call = fakeCall();
  renderScreen(call);
  const tile = await tileOf("contract.pdf");

  fireEvent.click(within(tile).getByRole("button", { name: "Delete" }));
  expect(within(tile).getByText("Delete this document and its links?")).not.toBeNull();
  fireEvent.click(within(tile).getByRole("button", { name: "Cancel" }));

  expect(callsOf(call, "delete_document")).toHaveLength(0);
  expect(within(tile).queryByText("Delete this document and its links?")).toBeNull();
});

test("confirming Delete deletes the document and reloads the same filter", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("contract.pdf");
  fireEvent.click(filterRow(/^Robin Ash/));
  const recordArgs = { ...ALL_ARGS, recordKind: "tenant", recordId: 4 };
  await vi.waitFor(() => expect(call).toHaveBeenLastCalledWith("browse_documents", recordArgs));

  const tile = await tileOf("contract.pdf");
  fireEvent.click(within(tile).getByRole("button", { name: "Delete" }));
  fireEvent.click(within(tile).getByRole("button", { name: "Yes, delete" }));

  await vi.waitFor(() => expect(call).toHaveBeenLastCalledWith("browse_documents", recordArgs));
  const commands = call.mock.calls.map(([command]) => command);
  expect(commands.slice(-2)).toEqual(["delete_document", "browse_documents"]);
  expect(call).toHaveBeenCalledWith("delete_document", { documentId: CONTRACT.id });
});

test("a refused delete is shown as an alert", async () => {
  const call = fakeCall({
    delete_document: () => Promise.reject({ kind: "DocumentNotFound", message: "that document no longer exists" }),
  });
  renderScreen(call);
  const tile = await tileOf("contract.pdf");

  fireEvent.click(within(tile).getByRole("button", { name: "Delete" }));
  fireEvent.click(within(tile).getByRole("button", { name: "Yes, delete" }));

  expect((await screen.findByRole("alert")).textContent).toBe("that document no longer exists");
  expect(callsOf(call, "browse_documents")).toHaveLength(1);
});

test("deleting the document being viewed closes the viewer", async () => {
  const call = fakeCall();
  renderScreen(call);
  fireEvent.click(await screen.findByRole("button", { name: "Open boiler-scan.png" }));
  await screen.findByRole("dialog", { name: "boiler-scan.png" });

  const tile = await tileOf("boiler-scan.png");
  fireEvent.click(within(tile).getByRole("button", { name: "Delete" }));
  fireEvent.click(within(tile).getByRole("button", { name: "Yes, delete" }));

  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(call).toHaveBeenCalledWith("delete_document", { documentId: SCAN.id });
});
