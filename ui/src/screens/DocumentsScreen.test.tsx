import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BrowseDocumentsDto, BrowseFilter, CommandName, DocumentDto, DocumentLinkDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsScreen } from "./DocumentsScreen";

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png", fileType: "image", links: [], note: null };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 4096, addedAt: "2026-11-03", viewableMime: "application/pdf", fileType: "pdf", links: [], note: null };
const SHEET: DocumentDto = { id: 13, originalName: "inventory.ods", size: 512, addedAt: "2026-11-04", viewableMime: null, fileType: "other", links: [], note: null };

const BROWSED: BrowseDocumentsDto = {
  documents: [SCAN, CONTRACT, SHEET],
  records: [
    { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 5, parentLabel: null, hidden: false },
    { kind: "unit", id: 2, label: "Flat B", depth: 1, count: 3, parentLabel: "Elm Row 4, Lakeside", hidden: false },
    { kind: "lease", id: 3, label: "Flat B · Robin Ash", depth: 2, count: 1, parentLabel: "Flat B", hidden: false },
    { kind: "tenant", id: 4, label: "Robin Ash", depth: 0, count: 2, parentLabel: null, hidden: false },
  ],
  evidenceIds: [],
  unlinkedCount: 6,
  totalCount: 42,
  typeCounts: { image: 1, pdf: 1, other: 1 },
};

const ALL_FILTER = { search: null, linkedState: "all", records: [], fileTypes: [] };
const ALL_ARGS = { filter: ALL_FILTER };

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
const searchBox = () => screen.getByRole("searchbox", { name: "Search documents by name or note" });
const linkedButton = (label: "All" | "Unlinked" | "Linked") =>
  screen.getByRole("button", { name: new RegExp(`^${label}`) }) as HTMLButtonElement;
const dropdown = (kind: string) => screen.getByRole("button", { name: new RegExp(`^${kind}`) }) as HTMLButtonElement;

function openDropdown(kind: string) {
  if (dropdown(kind).getAttribute("aria-expanded") !== "true") fireEvent.click(dropdown(kind));
  return screen.getByRole("group", { name: new RegExp(`^${kind}`) });
}

const option = (kind: string, name: RegExp) =>
  within(openDropdown(kind)).getByRole("checkbox", { name }) as HTMLInputElement;
const tick = (kind: string, name: RegExp) => fireEvent.click(option(kind, name));
const lastFilter = (call: FakeCall) => (callsOf(call, "browse_documents").at(-1)?.[1] as { filter: BrowseFilter }).filter;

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

test("the toolbar shows the counts and parent labels from the browse_documents answer", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  expect(call).toHaveBeenCalledWith("browse_documents", ALL_ARGS);
  expect(linkedButton("Unlinked").textContent).toBe("Unlinked6");
  expect(linkedButton("All").getAttribute("aria-pressed")).toBe("true");
  expect(option("Unit", /^Flat B/).closest("label")?.textContent).toBe("Flat BElm Row 4, Lakeside3");
  expect(option("Lease", /^Flat B ·/).closest("label")?.textContent).toBe("Flat B · Robin AshFlat B1");
  expect(option("Tenant", /^Robin Ash/).closest("label")?.textContent).toBe("Robin Ash2");
  expect(option("Type", /^PDFs/).closest("label")?.textContent).toBe("PDFs1");
  expect(screen.queryByText(/ of 42$/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Clear all" })).toBeNull();
});

const SPREAD: BrowseDocumentsDto = {
  ...BROWSED,
  records: [
    { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 5, parentLabel: null, hidden: false },
    { kind: "property", id: 7, label: "Birch Lane 9, Hillview", depth: 0, count: 2, parentLabel: null, hidden: false },
    { kind: "tenant", id: 4, label: "Robin Ash", depth: 0, count: 2, parentLabel: null, hidden: false },
  ],
};

test("two ticked properties and a ticked tenant are sent as exactly those three records", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(SPREAD) });
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  tick("Property", /^Elm Row/);
  tick("Property", /^Birch Lane/);
  tick("Tenant", /^Robin Ash/);

  await vi.waitFor(() =>
    expect(lastFilter(call)).toEqual({
      ...ALL_FILTER,
      records: [
        { kind: "property", id: 1 },
        { kind: "property", id: 7 },
        { kind: "tenant", id: 4 },
      ],
    }),
  );
  expect(dropdown("Property").textContent).toBe("Property: Elm Row 4, Lakeside +1");
  expect(dropdown("Tenant").textContent).toBe("Tenant: Robin Ash");
  for (const label of ["Elm Row 4, Lakeside", "Birch Lane 9, Hillview", "Robin Ash"]) {
    expect(screen.getByRole("button", { name: `Remove ${label}` })).not.toBeNull();
  }
});

test("ticking a file type sends it, and the type drop-down names the pick", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  tick("Type", /^PDFs/);
  tick("Type", /^Images/);

  await vi.waitFor(() => expect(lastFilter(call)).toEqual({ ...ALL_FILTER, fileTypes: ["pdf", "image"] }));
  expect(dropdown("Type").textContent).toBe("Type: PDFs +1");
});

test("choosing Unlinked clears and disables the record drop-downs and never sends a record with it", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");
  tick("Tenant", /^Robin Ash/);
  tick("Type", /^Images/);
  await vi.waitFor(() => expect(lastFilter(call).records).toEqual([{ kind: "tenant", id: 4 }]));

  fireEvent.click(linkedButton("Unlinked"));

  await vi.waitFor(() =>
    expect(lastFilter(call)).toEqual({ ...ALL_FILTER, linkedState: "unlinked", fileTypes: ["image"] }),
  );
  for (const kind of ["Property", "Unit", "Lease", "Tenant"]) expect(dropdown(kind).disabled).toBe(true);
  expect(dropdown("Type").disabled).toBe(false);
  expect(screen.queryByRole("button", { name: "Remove Robin Ash" })).toBeNull();
  const refused = callsOf(call, "browse_documents").filter(([, args]) => {
    const { filter } = args as { filter: BrowseFilter };
    return filter.linkedState === "unlinked" && filter.records.length > 0;
  });
  expect(refused).toEqual([]);

  fireEvent.click(linkedButton("All"));
  expect(dropdown("Tenant").disabled).toBe(false);
  expect(option("Tenant", /^Robin Ash/).checked).toBe(false);
});

const WITH_EXPENSES_AND_VENDORS: BrowseDocumentsDto = {
  ...BROWSED,
  records: [
    ...BROWSED.records,
    { kind: "expense", id: 31, label: "Repair — 2026-03-10 — 80.00 ILS", depth: 0, count: 2, parentLabel: "Elm Row 4, Lakeside", hidden: false },
    { kind: "expense", id: 32, label: "Insurance — 2026-02-01 — 120.00 ILS", depth: 0, count: 1, parentLabel: "General", hidden: false },
    { kind: "vendor", id: 41, label: "Invented Plumbing", depth: 0, count: 4, parentLabel: null, hidden: false },
    { kind: "vendor", id: 42, label: "Old Glazing Works", depth: 0, count: 7, parentLabel: null, hidden: true },
  ],
};

function renderWithExpensesAndVendors() {
  const call = fakeCall({ browse_documents: () => Promise.resolve(WITH_EXPENSES_AND_VENDORS) });
  renderScreen(call);
  return call;
}

const optionTexts = (kind: string) =>
  within(openDropdown(kind))
    .getAllByRole("checkbox")
    .map((box) => box.closest("label")?.textContent);

test("the Expense and Vendor drop-downs follow Tenant and list the rows and counts Rust sent", async () => {
  renderWithExpensesAndVendors();
  await screen.findByText("boiler-scan.png");

  const kinds = screen
    .getAllByRole("button", { expanded: false })
    .map((button) => button.textContent)
    .filter((text) => ["Property", "Unit", "Lease", "Tenant", "Expense", "Vendor", "Type"].includes(text ?? ""));
  expect(kinds).toEqual(["Property", "Unit", "Lease", "Tenant", "Expense", "Vendor", "Type"]);
  expect(optionTexts("Expense")).toEqual([
    "Repair — 2026-03-10 — 80.00 ILSElm Row 4, Lakeside2",
    "Insurance — 2026-02-01 — 120.00 ILSGeneral1",
  ]);
  expect(within(openDropdown("Expense")).queryByText(/Includes/)).toBeNull();
  expect(optionTexts("Vendor")).toEqual(["Invented Plumbing4", "Old Glazing Workshidden7"]);
  expect(within(openDropdown("Vendor")).getByText("Includes its Expenses.")).not.toBeNull();
});

test("the hidden pill shows only on a Vendor whose row is hidden", async () => {
  renderWithExpensesAndVendors();
  await screen.findByText("boiler-scan.png");

  const pillOf = (name: RegExp) => option("Vendor", name).closest("label")?.querySelector(".pill.pill-ended");
  expect(pillOf(/^Old Glazing Works/)?.textContent).toBe("hidden");
  expect(pillOf(/^Invented Plumbing/)).toBeNull();
});

test("a ticked Expense and a ticked Vendor are both sent in the query", async () => {
  const call = renderWithExpensesAndVendors();
  await screen.findByText("boiler-scan.png");

  tick("Expense", /^Insurance/);
  tick("Vendor", /^Old Glazing Works/);

  await vi.waitFor(() =>
    expect(lastFilter(call)).toEqual({
      ...ALL_FILTER,
      records: [
        { kind: "expense", id: 32 },
        { kind: "vendor", id: 42 },
      ],
    }),
  );
  expect(dropdown("Expense").textContent).toBe("Expense: Insurance — 2026-02-01 — 120.00 ILS");
  expect(dropdown("Vendor").textContent).toBe("Vendor: Old Glazing Works");
});

test("choosing Unlinked disables the Expense and Vendor drop-downs and clears their ticks", async () => {
  const call = renderWithExpensesAndVendors();
  await screen.findByText("boiler-scan.png");
  tick("Expense", /^Repair/);
  tick("Vendor", /^Invented Plumbing/);
  await vi.waitFor(() => expect(lastFilter(call).records).toHaveLength(2));

  fireEvent.click(linkedButton("Unlinked"));

  await vi.waitFor(() => expect(lastFilter(call)).toEqual({ ...ALL_FILTER, linkedState: "unlinked" }));
  expect(dropdown("Expense").disabled).toBe(true);
  expect(dropdown("Vendor").disabled).toBe(true);

  fireEvent.click(linkedButton("All"));
  expect(option("Expense", /^Repair/).checked).toBe(false);
  expect(option("Vendor", /^Invented Plumbing/).checked).toBe(false);
});

test("removing a chip unticks that option and asks again", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");
  tick("Tenant", /^Robin Ash/);
  tick("Unit", /^Flat B/);
  await vi.waitFor(() => expect(lastFilter(call).records).toHaveLength(2));

  fireEvent.click(screen.getByRole("button", { name: "Remove Robin Ash" }));

  await vi.waitFor(() => expect(lastFilter(call)).toEqual({ ...ALL_FILTER, records: [{ kind: "unit", id: 2 }] }));
  expect(option("Tenant", /^Robin Ash/).checked).toBe(false);
  expect(option("Unit", /^Flat B/).checked).toBe(true);
  expect(dropdown("Tenant").textContent).toBe("Tenant");
});

test("n of N shows the length of the returned list against the total", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  tick("Tenant", /^Robin Ash/);

  expect(await screen.findByText("3 of 42")).not.toBeNull();
});

test("Clear all resets the search, the linked state, the records and the types", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");
  fireEvent.change(searchBox(), { target: { value: "boiler" } });
  tick("Tenant", /^Robin Ash/);
  tick("Type", /^Images/);
  fireEvent.click(linkedButton("Linked"));
  await vi.waitFor(() => expect(lastFilter(call).search).toBe("boiler"));

  fireEvent.click(screen.getByRole("button", { name: "Clear all" }));

  await vi.waitFor(() => expect(call).toHaveBeenLastCalledWith("browse_documents", ALL_ARGS));
  expect((searchBox() as HTMLInputElement).value).toBe("");
  expect(linkedButton("All").getAttribute("aria-pressed")).toBe("true");
  expect(option("Tenant", /^Robin Ash/).checked).toBe(false);
  expect(option("Type", /^Images/).checked).toBe(false);
  expect(screen.queryByRole("button", { name: "Clear all" })).toBeNull();
});

test("each record option is a checkbox named after its record", async () => {
  const call = fakeCall();
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  const property = option("Property", /^Elm Row 4, Lakeside/);
  expect(property.type).toBe("checkbox");
  expect(property.tabIndex).not.toBe(-1);
  expect(dropdown("Property").getAttribute("aria-expanded")).toBe("true");
  fireEvent.keyDown(property, { key: "Escape" });
  expect(dropdown("Property").getAttribute("aria-expanded")).toBe("false");
});

test("a search that matches only a Document's note shows that Document", async () => {
  vi.useFakeTimers();
  const noted = { ...SHEET, note: "boiler service receipt" };
  const call = fakeCall({
    browse_documents: (args) =>
      Promise.resolve((args as { filter: BrowseFilter }).filter.search === "receipt" ? { ...BROWSED, documents: [noted] } : BROWSED),
  });
  renderScreen(call);
  await act(async () => {});

  fireEvent.change(searchBox(), { target: { value: "receipt" } });
  await act(async () => {
    vi.advanceTimersByTime(300);
  });

  expect(lastFilter(call).search).toBe("receipt");
  expect(screen.getByRole("button", { name: "Open inventory.ods" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Open boiler-scan.png" })).toBeNull();
});

test("typing quickly sends one search with the full text", async () => {
  vi.useFakeTimers();
  const call = fakeCall();
  renderScreen(call);
  await act(async () => {});
  const search = searchBox() as HTMLInputElement;
  expect(search.placeholder).toBe("Search by name or note");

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
  expect(call).toHaveBeenLastCalledWith("browse_documents", { filter: { ...ALL_FILTER, search: "lea" } });
});

test("a late reply to an older request does not replace the newer one", async () => {
  const older = deferred<BrowseDocumentsDto>();
  const newer = deferred<BrowseDocumentsDto>();
  const replies = [Promise.resolve(BROWSED), older.promise, newer.promise];
  const call = fakeCall({ browse_documents: () => replies.shift() ?? Promise.resolve(BROWSED) });
  renderScreen(call);
  await screen.findByText("boiler-scan.png");

  fireEvent.click(linkedButton("Unlinked"));
  tick("Type", /^PDFs/);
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

test("opening a tile shows it in the preview window at its place in the shown order", async () => {
  const call = fakeCall();
  renderScreen(call);

  fireEvent.click(await screen.findByRole("button", { name: "Open boiler-scan.png" }));

  const preview = await screen.findByRole("dialog", { name: "boiler-scan.png" });
  expect(within(preview).getByText("1 of 3")).not.toBeNull();
  expect(await within(preview).findByRole("img", { name: "boiler-scan.png" })).not.toBeNull();
  expect(screen.queryByRole("region", { name: "Viewing boiler-scan.png" })).toBeNull();
});

test("an unviewable tile opens the preview window without fetching its bytes", async () => {
  const call = fakeCall();
  renderScreen(call);

  fireEvent.click(await screen.findByRole("button", { name: "Open inventory.ods" }));

  const preview = await screen.findByRole("dialog", { name: "inventory.ods" });
  expect(within(preview).getByText("3 of 3")).not.toBeNull();
  expect(within(preview).getByText("This file can't be previewed here")).not.toBeNull();
  expect(callsOf(call, "view_document")).toHaveLength(0);
});

test("selecting in the preview window selects the tile and Escape returns to the page", async () => {
  renderScreen(fakeCall());
  fireEvent.click(await screen.findByRole("button", { name: "Open contract.pdf" }));
  await screen.findByRole("dialog", { name: "contract.pdf" });

  fireEvent.keyDown(document.body, { key: " " });
  fireEvent.keyDown(document.body, { key: "Escape" });

  expect(screen.queryByRole("dialog")).toBeNull();
  expect((screen.getByRole("checkbox", { name: "Select contract.pdf" }) as HTMLInputElement).checked).toBe(true);
});

const ELM: DocumentLinkDto = { kind: "property", id: 1, label: "Elm Row 4, Lakeside" };
const ROBIN: DocumentLinkDto = { kind: "tenant", id: 4, label: "Robin Ash" };

test("a tile shows its type, name and links, or Unlinked, and has no Link… or Delete button", async () => {
  const linkedContract = { ...CONTRACT, links: [ELM, ROBIN] };
  renderScreen(fakeCall({ browse_documents: () => Promise.resolve({ ...BROWSED, documents: [SCAN, linkedContract] }) }));

  const scan = await tileOf("boiler-scan.png");
  const contract = await tileOf("contract.pdf");

  expect(scan.querySelector(".doc-tile-badge")?.textContent).toBe("Image");
  expect(within(scan).getByText("Unlinked")).not.toBeNull();
  expect(within(contract).getByText("PDF")).not.toBeNull();
  expect(within(contract).getByText(ELM.label)).not.toBeNull();
  expect(within(contract).getByText(ROBIN.label)).not.toBeNull();
  expect(within(contract).queryByText("Unlinked")).toBeNull();
  for (const tile of [scan, contract]) {
    expect(within(tile).queryByRole("button", { name: /Link…|Delete/ })).toBeNull();
    expect(within(tile).getAllByRole("button")).toHaveLength(1);
  }
});

test("a tile shows Evidence instead of Unlinked, and beside its links when it has any", async () => {
  const linkedContract = { ...CONTRACT, links: [ELM] };
  const linkedSheet = { ...SHEET, links: [ROBIN] };
  const loose = { ...SHEET, id: 14, originalName: "loose.ods" };
  const documents = [SCAN, linkedContract, linkedSheet, loose];
  renderScreen(fakeCall({ browse_documents: () => Promise.resolve({ ...BROWSED, documents, evidenceIds: [SCAN.id, CONTRACT.id] }) }));
  await tileOf("boiler-scan.png");

  const labels = async (name: string) =>
    Array.from((await tileOf(name)).querySelectorAll(".doc-tile-links > span")).map((label) => label.textContent);

  expect(await labels("boiler-scan.png")).toEqual(["Evidence"]);
  expect(await labels("contract.pdf")).toEqual(["Evidence", ELM.label]);
  expect(await labels("inventory.ods")).toEqual([ROBIN.label]);
  expect(await labels("loose.ods")).toEqual(["Unlinked"]);
});

test("unlinking the last link of an Evidence document leaves Evidence on the tile and in the preview", async () => {
  const linked = { ...SCAN, links: [ELM] };
  let documents: DocumentDto[] = [linked];
  const call = fakeCall({
    browse_documents: () => Promise.resolve({ ...BROWSED, documents, evidenceIds: [SCAN.id] }),
    unlink_document: () => {
      documents = [SCAN];
      return Promise.resolve(SCAN);
    },
  });
  renderScreen(call);
  fireEvent.click(await screen.findByRole("button", { name: "Open boiler-scan.png" }));
  const preview = await screen.findByRole("dialog", { name: "boiler-scan.png" });

  await act(async () => fireEvent.click(within(preview).getByRole("button", { name: `Unlink from ${ELM.label}` })));

  expect(callsOf(call, "browse_documents")).toHaveLength(2);
  const tile = await tileOf("boiler-scan.png");
  for (const place of [tile, preview]) {
    expect(within(place).getByText("Evidence")).not.toBeNull();
    expect(within(place).queryByText(ELM.label)).toBeNull();
  }
  expect(within(tile).queryByText("Unlinked")).toBeNull();
  expect(within(preview).queryByText("Not linked to any record.")).toBeNull();
});

test("a reload after the deduction was undone takes the Evidence mark off the tile", async () => {
  let evidenceIds = [SCAN.id];
  const call = fakeCall({ browse_documents: () => Promise.resolve({ ...BROWSED, documents: [SCAN], evidenceIds }) });
  renderScreen(call);
  expect(within(await tileOf("boiler-scan.png")).getByText("Evidence")).not.toBeNull();

  evidenceIds = [];
  tick("Type", /^Images/);
  await vi.waitFor(() => expect(callsOf(call, "browse_documents")).toHaveLength(2));

  const tile = await tileOf("boiler-scan.png");
  expect(await within(tile).findByText("Unlinked")).not.toBeNull();
  expect(within(tile).queryByText("Evidence")).toBeNull();
});
