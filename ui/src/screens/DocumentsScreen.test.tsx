import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BrowseDocumentsDto, CommandName, DocumentDto, DocumentLinkDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsScreen } from "./DocumentsScreen";

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png", links: [] };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 4096, addedAt: "2026-11-03", viewableMime: "application/pdf", links: [] };
const SHEET: DocumentDto = { id: 13, originalName: "inventory.ods", size: 512, addedAt: "2026-11-04", viewableMime: null, links: [] };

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

const ELM: DocumentLinkDto = { kind: "property", id: 1, label: "Elm Row 4, Lakeside" };
const ELM_FLAT: DocumentLinkDto = { kind: "unit", id: 2, label: "Elm Row 4, Lakeside — Flat 1" };
const ELM_LEASE: DocumentLinkDto = { kind: "lease", id: 3, label: "Elm Row 4, Lakeside — Flat 1 — Robin Ash — from 2026-06-01" };
const ROBIN: DocumentLinkDto = { kind: "tenant", id: 2, label: "Robin Ash" };

const TWO_PROPERTIES: BrowseDocumentsDto = {
  ...BROWSED,
  records: [
    { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 5 },
    { kind: "unit", id: 2, label: "Flat 1", depth: 1, count: 3 },
    { kind: "lease", id: 3, label: "Flat 1 — Robin Ash — from 2026-06-01", depth: 2, count: 1 },
    { kind: "unit", id: 5, label: "Attic", depth: 1, count: 0 },
    { kind: "property", id: 6, label: "Oak Lane 9, Hillview", depth: 0, count: 0 },
    { kind: "unit", id: 7, label: "Flat 1", depth: 1, count: 0 },
    { kind: "tenant", id: 2, label: "Robin Ash", depth: 0, count: 2 },
  ],
};

const linkedTo = (...links: DocumentLinkDto[]): DocumentDto => ({ ...CONTRACT, links });
const browsedWith = (...documents: DocumentDto[]) => () => Promise.resolve({ ...TWO_PROPERTIES, documents });

async function openLinks(name = "contract.pdf") {
  fireEvent.click(within(await tileOf(name)).getByRole("button", { name: "Link to…" }));
  return screen.getByRole("dialog", { name: `Link ${name} to…` });
}

const currentLinks = (dialog: HTMLElement) =>
  within(dialog)
    .queryAllByRole("button", { name: /^Unlink from / })
    .map((button) => button.getAttribute("aria-label")?.replace("Unlink from ", ""));
const recordButtons = (dialog: HTMLElement) =>
  within(within(dialog).getByRole("list", { name: "Records" })).getAllByRole("button") as HTMLButtonElement[];
const recordLabels = (dialog: HTMLElement) => recordButtons(dialog).map((button) => button.textContent);
const searchRecords = (dialog: HTMLElement, text: string) =>
  fireEvent.change(within(dialog).getByRole("searchbox", { name: "Search records" }), { target: { value: text } });

test.each([
  ["property", 0, ELM],
  ["unit", 1, ELM_FLAT],
  ["lease", 2, ELM_LEASE],
  ["tenant", 6, ROBIN],
] as const)("an Unlinked document can be linked to a %s", async (kind, row, link) => {
  const call = fakeCall({ browse_documents: browsedWith(CONTRACT), link_document: () => Promise.resolve(linkedTo(link)) });
  renderScreen(call);
  const dialog = await openLinks();
  expect(within(dialog).getByText("Not linked to any record.")).not.toBeNull();

  fireEvent.click(recordButtons(dialog)[row]);

  await vi.waitFor(() => expect(currentLinks(dialog)).toEqual([link.label]));
  expect(callsOf(call, "link_document")).toEqual([
    ["link_document", { documentId: CONTRACT.id, kind, entityId: link.id }],
  ]);
  expect(recordButtons(dialog).filter((button) => button.disabled)).toEqual([recordButtons(dialog)[row]]);
});

test("a linked record cannot be picked again, but a tenant with the same number can", async () => {
  const call = fakeCall({
    browse_documents: browsedWith(linkedTo(ELM_FLAT)),
    link_document: () => Promise.resolve(linkedTo(ELM_FLAT, ROBIN)),
  });
  renderScreen(call);
  const dialog = await openLinks();

  const [, flat, , , , otherFlat, robin] = recordButtons(dialog);
  expect(flat.disabled).toBe(true);
  expect(flat.textContent).toBe("Flat 1Already linked");
  expect(otherFlat.disabled).toBe(false);
  expect(robin.disabled).toBe(false);
  fireEvent.click(flat);
  expect(callsOf(call, "link_document")).toHaveLength(0);

  fireEvent.click(robin);
  await vi.waitFor(() => expect(currentLinks(dialog)).toEqual([ELM_FLAT.label, ROBIN.label]));
});

test("searching records keeps the property above units with the same name", async () => {
  renderScreen(fakeCall({ browse_documents: browsedWith(CONTRACT) }));
  const dialog = await openLinks();

  searchRecords(dialog, " flat 1 ");
  expect(recordLabels(dialog)).toEqual([
    "Elm Row 4, Lakeside",
    "Flat 1",
    "Flat 1 — Robin Ash — from 2026-06-01",
    "Oak Lane 9, Hillview",
    "Flat 1",
  ]);

  searchRecords(dialog, "oak");
  expect(recordLabels(dialog)).toEqual(["Oak Lane 9, Hillview", "Flat 1"]);

  searchRecords(dialog, "birch");
  expect(within(dialog).getByRole("status").textContent).toBe("No record matches “birch”.");
  expect(within(dialog).queryByRole("list", { name: "Records" })).toBeNull();
});

test("unlinking one of three records leaves the other two", async () => {
  const call = fakeCall({
    browse_documents: browsedWith(linkedTo(ELM, ELM_FLAT, ROBIN)),
    unlink_document: () => Promise.resolve(linkedTo(ELM, ROBIN)),
  });
  renderScreen(call);
  const dialog = await openLinks();
  expect(currentLinks(dialog)).toEqual([ELM.label, ELM_FLAT.label, ROBIN.label]);

  fireEvent.click(within(dialog).getByRole("button", { name: `Unlink from ${ELM_FLAT.label}` }));

  await vi.waitFor(() => expect(currentLinks(dialog)).toEqual([ELM.label, ROBIN.label]));
  expect(callsOf(call, "unlink_document")).toEqual([
    ["unlink_document", { documentId: CONTRACT.id, kind: "unit", entityId: 2 }],
  ]);
});

test("unlinking the filtered record drops the tile but keeps the surface open", async () => {
  let unlinked = false;
  const call = fakeCall({
    browse_documents: (args) => {
      const filtered = (args as { recordKind: string | null }).recordKind !== null;
      return unlinked && filtered
        ? Promise.resolve({
            ...TWO_PROPERTIES,
            documents: [],
            records: TWO_PROPERTIES.records.map((record) => (record.kind === "tenant" ? { ...record, count: 1 } : record)),
          })
        : browsedWith(linkedTo(ELM, ROBIN))();
    },
    unlink_document: () => {
      unlinked = true;
      return Promise.resolve(linkedTo(ELM));
    },
  });
  renderScreen(call);
  await tileOf("contract.pdf");
  fireEvent.change(screen.getByRole("searchbox", { name: "Search documents" }), { target: { value: "contract" } });
  fireEvent.click(filterRow(/^Robin Ash/));
  const pageArgs = { search: "contract", unlinkedOnly: false, recordKind: "tenant", recordId: 2 };
  await vi.waitFor(() => expect(call).toHaveBeenLastCalledWith("browse_documents", pageArgs));
  const before = callsOf(call, "browse_documents").length;
  const dialog = await openLinks();

  fireEvent.click(within(dialog).getByRole("button", { name: `Unlink from ${ROBIN.label}` }));

  await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Open contract.pdf" })).toBeNull());
  expect(callsOf(call, "browse_documents")).toHaveLength(before + 1);
  expect(call).toHaveBeenLastCalledWith("browse_documents", pageArgs);
  expect(currentLinks(screen.getByRole("dialog"))).toEqual([ELM.label]);
  expect(filterRow(/^Robin Ash/).textContent).toBe("Robin Ash1");
});

test("linking while only Unlinked documents are shown keeps the surface open with the new link", async () => {
  let linked = false;
  const call = fakeCall({
    browse_documents: () =>
      Promise.resolve(
        linked
          ? { ...TWO_PROPERTIES, documents: [], unlinkedCount: 5 }
          : { ...TWO_PROPERTIES, documents: [CONTRACT] },
      ),
    link_document: () => {
      linked = true;
      return Promise.resolve(linkedTo(ELM));
    },
  });
  renderScreen(call);
  await tileOf("contract.pdf");
  fireEvent.click(filterRow(/^Unlinked only/));
  const dialog = await openLinks();

  fireEvent.click(recordButtons(dialog)[0]);

  await vi.waitFor(() => expect(filterRow(/^Unlinked only/).textContent).toBe("Unlinked only5"));
  expect(filterRow(/^All/).textContent).toBe("All42");
  expect(call).toHaveBeenLastCalledWith("browse_documents", { ...ALL_ARGS, unlinkedOnly: true });
  expect(screen.getByText("No documents match.")).not.toBeNull();
  expect(currentLinks(screen.getByRole("dialog"))).toEqual([ELM.label]);
});

test("removing the last link lists the document under Unlinked only", async () => {
  let unlinked = false;
  const call = fakeCall({
    browse_documents: (args) => {
      const { unlinkedOnly } = args as { unlinkedOnly: boolean };
      const document = unlinked ? CONTRACT : linkedTo(ELM);
      return Promise.resolve({
        ...TWO_PROPERTIES,
        documents: unlinkedOnly && !unlinked ? [] : [document],
        unlinkedCount: unlinked ? 1 : 0,
      });
    },
    unlink_document: () => {
      unlinked = true;
      return Promise.resolve(CONTRACT);
    },
  });
  renderScreen(call);
  const dialog = await openLinks();

  fireEvent.click(within(dialog).getByRole("button", { name: `Unlink from ${ELM.label}` }));

  expect(await within(dialog).findByText("Not linked to any record.")).not.toBeNull();
  await vi.waitFor(() => expect(filterRow(/^Unlinked only/).textContent).toBe("Unlinked only1"));
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.click(filterRow(/^Unlinked only/));
  await vi.waitFor(() =>
    expect(call).toHaveBeenLastCalledWith("browse_documents", { ...ALL_ARGS, unlinkedOnly: true }),
  );
  expect(await tileOf("contract.pdf")).not.toBeNull();
});

test.each(["link_document", "unlink_document"] as const)(
  "a refused %s is explained only inside the surface and changes no link",
  async (command) => {
    const refuse = () => Promise.reject({ kind: "DocumentNotFound", message: "that document no longer exists" });
    const call = fakeCall({ browse_documents: browsedWith(linkedTo(ROBIN)), [command]: refuse });
    renderScreen(call);
    const dialog = await openLinks();

    fireEvent.click(
      command === "link_document"
        ? recordButtons(dialog)[0]
        : within(dialog).getByRole("button", { name: `Unlink from ${ROBIN.label}` }),
    );

    expect((await within(dialog).findByRole("alert")).textContent).toBe("that document no longer exists");
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    expect(currentLinks(dialog)).toEqual([ROBIN.label]);

    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  },
);

test("an earlier refusal on the page is not shown in the surface", async () => {
  const call = fakeCall({
    browse_documents: browsedWith(CONTRACT),
    delete_document: () => Promise.reject({ kind: "DocumentNotFound", message: "that document no longer exists" }),
  });
  renderScreen(call);
  const tile = await tileOf("contract.pdf");
  fireEvent.click(within(tile).getByRole("button", { name: "Delete" }));
  fireEvent.click(within(tile).getByRole("button", { name: "Yes, delete" }));
  await screen.findByRole("alert");

  await openLinks();

  expect(screen.queryByRole("alert")).toBeNull();
});

test("only one panel is open and Escape returns to the page", async () => {
  renderScreen(fakeCall({ browse_documents: browsedWith(CONTRACT) }));
  fireEvent.click(await screen.findByRole("button", { name: "Open contract.pdf" }));
  await screen.findByRole("dialog", { name: "contract.pdf" });

  await openLinks();
  expect(screen.getAllByRole("dialog")).toHaveLength(1);

  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await tileOf("contract.pdf")).not.toBeNull();
});

test("a second click while a change is running sends nothing", async () => {
  const reply = deferred<DocumentDto>();
  const call = fakeCall({ browse_documents: browsedWith(linkedTo(ROBIN)), link_document: () => reply.promise });
  renderScreen(call);
  const dialog = await openLinks();

  fireEvent.click(recordButtons(dialog)[0]);
  fireEvent.click(recordButtons(dialog)[0]);
  fireEvent.click(recordButtons(dialog)[1]);
  fireEvent.click(within(dialog).getByRole("button", { name: `Unlink from ${ROBIN.label}` }));
  await act(async () => reply.resolve(linkedTo(ELM, ROBIN)));

  expect(callsOf(call, "link_document")).toHaveLength(1);
  expect(callsOf(call, "unlink_document")).toHaveLength(0);
  expect(currentLinks(dialog)).toEqual([ELM.label, ROBIN.label]);
});
