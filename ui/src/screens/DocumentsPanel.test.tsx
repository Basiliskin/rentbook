import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  AttachDocumentHeaders,
  AttachedDocumentDto,
  AttachOutcome,
  BrowseDocumentsDto,
  BrowseFilter,
  CommandError,
  CommandName,
  DocumentDto,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsPanel } from "./DocumentsPanel";
import { SlideOver } from "./SlideOver";

const OBJECT_URL = "blob:rentbook/scan-1";

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png", fileType: "image", links: [], note: null };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 3 * 1024 * 1024, addedAt: "2026-11-03", viewableMime: "application/pdf", fileType: "pdf", links: [], note: null };
const SHEET: DocumentDto = { id: 13, originalName: "inventory.pdf", size: 512, addedAt: "2026-11-04", viewableMime: null, fileType: "other", links: [], note: null };

type Answer = (args: unknown) => Promise<unknown>;

function fakeCall(lists: DocumentDto[][], answers: Partial<Record<CommandName, Answer>> = {}) {
  let listed = 0;
  return vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_documents") return Promise.resolve(lists[Math.min(listed++, lists.length - 1)]);
    return answers[command]?.(args) ?? Promise.resolve(undefined);
  });
}

const callsOf = (call: ReturnType<typeof fakeCall>, name: CommandName) =>
  call.mock.calls.filter(([command]) => command === name);

const attached = (outcome: AttachOutcome, originalName: string): AttachedDocumentDto => ({
  documentId: 11,
  originalName,
  outcome,
});

function renderPanel(
  call: ReturnType<typeof fakeCall>,
  callRaw = vi.fn(() => Promise.resolve(attached("saved", "boiler-scan.png"))),
) {
  const onRefusal = vi.fn();
  const view = render(
    <DocumentsPanel
      call={call as unknown as Call}
      callRaw={callRaw as unknown as RawCall}
      entityKind="unit"
      entityId={7}
      onRefusal={onRefusal}
    />,
  );
  return { ...view, callRaw, onRefusal };
}

const rowOf = async (name: string) => (await screen.findByText(name)).closest("tr") as HTMLElement;

const createObjectURL = vi.fn((_blob: Blob) => OBJECT_URL);
const revokeObjectURL = vi.fn((_url: string) => undefined);

beforeEach(() => {
  createObjectURL.mockClear();
  revokeObjectURL.mockClear();
  URL.createObjectURL = createObjectURL;
  URL.revokeObjectURL = revokeObjectURL;
});

afterEach(cleanup);

const viewAnswer = { view_document: () => Promise.resolve(new Uint8Array([1, 2, 3]).buffer) };

test("lists the entity's documents with display sizes", async () => {
  const call = fakeCall([[SCAN, CONTRACT]]);
  renderPanel(call);

  const scan = await rowOf("boiler-scan.png");
  expect(within(scan).getByText("2.0 KB")).toBeTruthy();
  expect(within(scan).getByText("2026-11-02")).toBeTruthy();
  expect(within(await rowOf("contract.pdf")).getByText("3.0 MB")).toBeTruthy();
  expect(callsOf(call, "list_documents")[0][1]).toEqual({ kind: "unit", entityId: 7 });
});

test("attach sends the file bytes and headers raw, then reloads the list", async () => {
  const call = fakeCall([[], [SCAN]]);
  const { callRaw } = renderPanel(call);
  await screen.findByText("No documents yet.");

  const file = new File([new Uint8Array([5, 6, 7, 8, 9])], "contrat été.pdf", { type: "application/pdf" });
  fireEvent.change(screen.getByLabelText("Attach a file"), { target: { files: [file] } });

  await screen.findByText("boiler-scan.png");
  expect(callRaw).toHaveBeenCalledTimes(1);
  const [command, bytes, headers] = callRaw.mock.calls[0] as unknown as [string, Uint8Array, AttachDocumentHeaders];
  expect(command).toBe("attach_document");
  expect(bytes).toBeInstanceOf(Uint8Array);
  expect(bytes.length).toBe(Number(headers.byteLength));
  expect(Array.from(bytes)).toEqual([5, 6, 7, 8, 9]);
  expect(headers).toEqual({
    entityKind: "unit",
    entityId: "7",
    fileName: "contrat%20%C3%A9t%C3%A9.pdf",
    mime: "application/pdf",
    byteLength: "5",
  });
  expect(callsOf(call, "list_documents")).toHaveLength(2);
});

const chooseFile = (name: string) =>
  fireEvent.change(screen.getByLabelText("Attach a file"), {
    target: { files: [new File([new Uint8Array(4)], name)] },
  });

const uploadSettled = () =>
  waitFor(() => expect((screen.getByLabelText("Attach a file") as HTMLInputElement).disabled).toBe(false));

test("a linked upload names the stored file, and the message goes when the next upload starts", async () => {
  let finishSecond!: (result: AttachedDocumentDto) => void;
  const callRaw = vi
    .fn<() => Promise<AttachedDocumentDto>>()
    .mockResolvedValueOnce(attached("linked", "boiler-scan.png"))
    .mockReturnValueOnce(new Promise((resolve) => (finishSecond = resolve)));
  renderPanel(fakeCall([[], [SCAN], [SCAN, CONTRACT]]), callRaw);
  await screen.findByText("No documents yet.");

  chooseFile("copy of scan.png");
  expect((await screen.findByRole("status")).textContent).toBe("Already stored as boiler-scan.png, now linked");
  await uploadSettled();

  chooseFile("contract.pdf");
  await waitFor(() => expect(callRaw).toHaveBeenCalledTimes(2));
  expect(screen.queryByRole("status")).toBeNull();

  finishSecond(attached("saved", "contract.pdf"));
  await screen.findByText("contract.pdf");
  expect(screen.queryByRole("status")).toBeNull();
});

test("a file already on this record is named, and unlinking clears the message", async () => {
  const callRaw = vi.fn(() => Promise.resolve(attached("alreadyOnRecord", "boiler-scan.png")));
  renderPanel(fakeCall([[SCAN], [SCAN], []]), callRaw);
  await rowOf("boiler-scan.png");

  chooseFile("copy of scan.png");
  expect((await screen.findByRole("status")).textContent).toBe("Already on this record as boiler-scan.png");
  await uploadSettled();

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "Unlink" }));
  await screen.findByText("No documents yet.");
  expect(screen.queryByRole("status")).toBeNull();
});

const panelOn = (entityId: number, call: ReturnType<typeof fakeCall>, callRaw: () => Promise<AttachedDocumentDto>) => (
  <DocumentsPanel
    call={call as unknown as Call}
    callRaw={callRaw as unknown as RawCall}
    entityKind="unit"
    entityId={entityId}
    onRefusal={noRefusal}
  />
);
const noRefusal = () => undefined;

test("the linked message does not follow the panel to another record", async () => {
  const call = fakeCall([[SCAN]]);
  const callRaw = () => Promise.resolve(attached("linked", "boiler-scan.png"));
  const { rerender } = render(panelOn(7, call, callRaw));
  await rowOf("boiler-scan.png");
  chooseFile("copy of scan.png");
  await screen.findByRole("status");

  rerender(panelOn(8, call, callRaw));

  expect(screen.queryByRole("status")).toBeNull();
  await rowOf("boiler-scan.png");
  expect(screen.queryByRole("status")).toBeNull();
});

test("an upload that finishes after the panel moved on shows no message there", async () => {
  let finish!: (result: AttachedDocumentDto) => void;
  const callRaw = vi.fn(() => new Promise<AttachedDocumentDto>((resolve) => (finish = resolve)));
  const call = fakeCall([[SCAN]]);
  const { rerender } = render(panelOn(7, call, callRaw));
  await rowOf("boiler-scan.png");
  chooseFile("copy of scan.png");
  await waitFor(() => expect(callRaw).toHaveBeenCalledTimes(1));

  rerender(panelOn(8, call, callRaw));
  finish(attached("linked", "boiler-scan.png"));

  await uploadSettled();
  expect(screen.queryByRole("status")).toBeNull();
});

test("an oversize refusal shows Rust's message", async () => {
  const refusal: CommandError = { kind: "DocumentTooLarge", message: "the file is larger than 25 MB" };
  const callRaw = vi.fn(() => Promise.reject(refusal));
  const { onRefusal } = renderPanel(fakeCall([[]]), callRaw);
  await screen.findByText("No documents yet.");

  fireEvent.change(screen.getByLabelText("Attach a file"), {
    target: { files: [new File([new Uint8Array(4)], "huge.bin")] },
  });

  await waitFor(() => expect(onRefusal).toHaveBeenCalledWith("the file is larger than 25 MB"));
});

test("a row Rust marks not viewable has no View button", async () => {
  renderPanel(fakeCall([[SHEET]]));

  const row = await rowOf("inventory.pdf");
  expect(within(row).getByText("not viewable")).toBeTruthy();
  expect(within(row).queryByRole("button", { name: "View" })).toBeNull();
});

test("viewing an image uses a typed blob URL that is revoked on close", async () => {
  const call = fakeCall([[SCAN]], viewAnswer);
  renderPanel(call);

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "View" }));

  const image = (await screen.findByRole("img", { name: "boiler-scan.png" })) as HTMLImageElement;
  expect(image.getAttribute("src")).toBe(OBJECT_URL);
  expect(callsOf(call, "view_document")[0][1]).toEqual({ documentId: 11 });
  expect(createObjectURL).toHaveBeenCalledTimes(1);
  expect(createObjectURL.mock.calls[0][0].type).toBe("image/png");
  expect(revokeObjectURL).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Close" }));

  expect(revokeObjectURL).toHaveBeenCalledWith(OBJECT_URL);
  expect(screen.queryByRole("img")).toBeNull();
});

test("a PDF opens in an iframe typed with its viewable MIME", async () => {
  renderPanel(fakeCall([[CONTRACT]], viewAnswer));

  fireEvent.click(within(await rowOf("contract.pdf")).getByRole("button", { name: "View" }));

  const frame = await screen.findByTitle("contract.pdf");
  expect(frame.tagName).toBe("IFRAME");
  expect(frame.getAttribute("src")).toBe(OBJECT_URL);
  expect(createObjectURL.mock.calls[0][0].type).toBe("application/pdf");
});

test("opening a second document revokes the first URL", async () => {
  renderPanel(fakeCall([[SCAN, CONTRACT]], viewAnswer));

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "View" }));
  await screen.findByRole("img", { name: "boiler-scan.png" });
  fireEvent.click(within(await rowOf("contract.pdf")).getByRole("button", { name: "View" }));

  await screen.findByTitle("contract.pdf");
  expect(revokeObjectURL).toHaveBeenCalledWith(OBJECT_URL);
  expect(createObjectURL).toHaveBeenCalledTimes(2);
});

test("unmounting the panel with the viewer open revokes the URL", async () => {
  const { unmount } = renderPanel(fakeCall([[SCAN]], viewAnswer));

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "View" }));
  await screen.findByRole("img", { name: "boiler-scan.png" });
  unmount();

  expect(revokeObjectURL).toHaveBeenCalledWith(OBJECT_URL);
});

test("unlink takes the document off this record without deleting it, then reloads", async () => {
  const call = fakeCall([[SCAN], []], { unlink_document: () => Promise.resolve(SCAN) });
  renderPanel(call);

  const row = await rowOf("boiler-scan.png");
  expect(screen.queryByRole("button", { name: /delete/i })).toBeNull();
  fireEvent.click(within(row).getByRole("button", { name: "Unlink" }));

  await screen.findByText("No documents yet.");
  expect(screen.queryByText("boiler-scan.png")).toBeNull();
  expect(call.mock.calls.map(([command]) => command)).toEqual(["list_documents", "unlink_document", "list_documents"]);
  expect(callsOf(call, "unlink_document")).toEqual([
    ["unlink_document", { documentId: 11, kind: "unit", entityId: 7 }],
  ]);
  expect(callsOf(call, "delete_document")).toHaveLength(0);
});

test("a refused unlink shows Rust's message and keeps the row", async () => {
  const refusal: CommandError = { kind: "DocumentNotFound", message: "that document no longer exists" };
  const call = fakeCall([[SCAN]], { unlink_document: () => Promise.reject(refusal) });
  const { onRefusal } = renderPanel(call);

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "Unlink" }));

  await waitFor(() => expect(onRefusal).toHaveBeenLastCalledWith("that document no longer exists"));
  expect(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "Unlink" })).toBeTruthy();
  expect(callsOf(call, "delete_document")).toHaveLength(0);
});

test("unlinking the open document closes the viewer", async () => {
  const call = fakeCall([[SCAN, CONTRACT], [CONTRACT]], viewAnswer);
  renderPanel(call);

  const scan = await rowOf("boiler-scan.png");
  fireEvent.click(within(scan).getByRole("button", { name: "View" }));
  await screen.findByRole("img", { name: "boiler-scan.png" });
  fireEvent.click(within(scan).getByRole("button", { name: "Unlink" }));

  await waitFor(() => expect(screen.queryByRole("img")).toBeNull());
  expect(revokeObjectURL).toHaveBeenCalledWith(OBJECT_URL);
});

test("unlinking another document leaves the viewer open", async () => {
  const call = fakeCall([[SCAN, CONTRACT], [SCAN]], viewAnswer);
  renderPanel(call);

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "View" }));
  await screen.findByRole("img", { name: "boiler-scan.png" });
  fireEvent.click(within(await rowOf("contract.pdf")).getByRole("button", { name: "Unlink" }));

  await waitFor(() => expect(screen.queryByText("contract.pdf")).toBeNull());
  expect(screen.getByRole("img", { name: "boiler-scan.png" })).toBeTruthy();
});

const browsed = (documents: DocumentDto[]): BrowseDocumentsDto => ({
  documents,
  records: [],
  evidenceIds: [],
  unlinkedCount: 0,
  totalCount: documents.length,
  typeCounts: { image: 0, pdf: 0, other: documents.length },
});

const storedFiles = (...documents: DocumentDto[]) => ({
  browse_documents: () => Promise.resolve(browsed(documents)),
});

const linkButton = () => screen.getByRole("button", { name: "Link existing…" }) as HTMLButtonElement;
const searchField = () => screen.getByRole("searchbox", { name: "Search stored documents" });
const pickerRow = (name: RegExp) => screen.findByRole("button", { name }) as Promise<HTMLButtonElement>;
const pickerIsOpen = () => screen.queryByRole("group", { name: "Link an existing document" }) !== null;

async function openPicker() {
  await waitFor(() => expect(linkButton().disabled).toBe(false));
  fireEvent.click(linkButton());
}

test("the picker searches every stored document through Rust", async () => {
  const call = fakeCall([[]], storedFiles(CONTRACT));
  renderPanel(call);
  await openPicker();
  await pickerRow(/contract\.pdf/);

  fireEvent.change(searchField(), { target: { value: "contr" } });

  await waitFor(() => expect(callsOf(call, "browse_documents")).toHaveLength(2));
  expect(callsOf(call, "browse_documents").map(([, args]) => args)).toEqual([
    { filter: { search: null, linkedState: "all", records: [], fileTypes: [] } },
    { filter: { search: "contr", linkedState: "all", records: [], fileTypes: [] } },
  ]);
});

test("the picker says when it is loading, finds nothing or fails", async () => {
  const answers: Promise<unknown>[] = [
    Promise.resolve(browsed([])),
    Promise.resolve(browsed([])),
    Promise.reject({ kind: "Storage", message: "the records could not be read" }),
    Promise.resolve(browsed([CONTRACT])),
  ];
  answers[2].catch(() => undefined);
  renderPanel(fakeCall([[]], { browse_documents: () => answers.shift()! }));
  await openPicker();

  expect(screen.getByText("Loading stored documents…")).toBeTruthy();
  await screen.findByText("No stored documents yet.");

  fireEvent.change(searchField(), { target: { value: "deed" } });
  await screen.findByText("No stored document matches “deed”.");

  fireEvent.change(searchField(), { target: { value: "deeds" } });
  expect((await screen.findByRole("alert")).textContent).toBe("the records could not be read");

  fireEvent.change(searchField(), { target: { value: "contract" } });
  await pickerRow(/contract\.pdf/);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a slow answer to an earlier search does not replace the newer one", async () => {
  const finish: Record<string, (result: BrowseDocumentsDto) => void> = {};
  const call = fakeCall([[]], {
    browse_documents: (args) =>
      new Promise((resolve) => (finish[String((args as { filter: BrowseFilter }).filter.search)] = resolve)),
  });
  renderPanel(call);
  await openPicker();
  fireEvent.change(searchField(), { target: { value: "scan" } });
  await waitFor(() => expect(finish.scan).toBeTruthy());
  fireEvent.change(searchField(), { target: { value: "contract" } });
  await waitFor(() => expect(finish.contract).toBeTruthy());

  finish.contract(browsed([CONTRACT]));
  await pickerRow(/contract\.pdf/);
  await act(async () => finish.scan(browsed([SCAN])));

  expect(screen.getByText("contract.pdf")).toBeTruthy();
  expect(screen.queryByText("boiler-scan.png")).toBeNull();
});

test("picking a stored document links it to this record, reloads the tab and closes the picker", async () => {
  const call = fakeCall([[], [CONTRACT]], { ...storedFiles(CONTRACT), link_document: () => Promise.resolve(CONTRACT) });
  renderPanel(call);
  await openPicker();

  fireEvent.click(await pickerRow(/contract\.pdf/));

  await rowOf("contract.pdf");
  await waitFor(() => expect(pickerIsOpen()).toBe(false));
  expect(callsOf(call, "link_document")).toEqual([
    ["link_document", { documentId: 12, kind: "unit", entityId: 7 }],
  ]);
  expect(callsOf(call, "list_documents")).toHaveLength(2);
  expect(document.activeElement).toBe(linkButton());
});

test("a refused link is shown, changes nothing and can be tried again", async () => {
  const refusal: CommandError = { kind: "UnknownLinkedEntity", message: "that record no longer exists" };
  const link = vi.fn<Answer>().mockRejectedValueOnce(refusal).mockResolvedValueOnce(CONTRACT);
  const call = fakeCall([[SCAN], [SCAN, CONTRACT]], { ...storedFiles(CONTRACT), link_document: link });
  renderPanel(call);
  await openPicker();

  fireEvent.click(await pickerRow(/contract\.pdf/));

  expect((await screen.findByRole("alert")).textContent).toBe("that record no longer exists");
  expect(callsOf(call, "list_documents")).toHaveLength(1);
  expect(within(screen.getByRole("table")).queryByText("contract.pdf")).toBeNull();

  fireEvent.click(await pickerRow(/contract\.pdf/));
  await waitFor(() => expect(pickerIsOpen()).toBe(false));
  expect(link).toHaveBeenCalledTimes(2);
  expect(within(screen.getByRole("table")).getByText("contract.pdf")).toBeTruthy();
});

test("files with the same name are told apart by their added date", async () => {
  const later = { ...CONTRACT, id: 14, addedAt: "2026-12-01" };
  renderPanel(fakeCall([[]], storedFiles(CONTRACT, later)));
  await openPicker();

  await pickerRow(/contract\.pdf.*2026-11-03/);
  await pickerRow(/contract\.pdf.*2026-12-01/);
});

test("a document this tab already lists is marked and cannot be picked", async () => {
  const call = fakeCall([[SCAN]], storedFiles(SCAN, CONTRACT));
  renderPanel(call);
  await openPicker();

  const here = await pickerRow(/boiler-scan\.png.*2026-11-02.*Already here/);
  expect(here.disabled).toBe(true);
  fireEvent.click(here);
  expect(callsOf(call, "link_document")).toHaveLength(0);
  expect((await pickerRow(/contract\.pdf/)).disabled).toBe(false);
});

test("moving to another record closes the picker and clears its search", async () => {
  const call = fakeCall([[]], storedFiles(CONTRACT));
  const callRaw = () => Promise.resolve(attached("saved", "x"));
  const { rerender } = render(panelOn(7, call, callRaw));
  await openPicker();
  fireEvent.change(searchField(), { target: { value: "contr" } });

  rerender(panelOn(8, call, callRaw));
  expect(pickerIsOpen()).toBe(false);

  await openPicker();
  expect((searchField() as HTMLInputElement).value).toBe("");
});

test("a link that finishes after the panel moved on leaves the new record's tab alone", async () => {
  let finish!: (result: DocumentDto) => void;
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_documents") {
      return Promise.resolve((args as { entityId: number }).entityId === 7 ? [SCAN] : [SHEET]);
    }
    if (command === "browse_documents") return Promise.resolve(browsed([CONTRACT]));
    return new Promise<DocumentDto>((resolve) => (finish = resolve));
  }) as ReturnType<typeof fakeCall>;
  const callRaw = () => Promise.resolve(attached("saved", "x"));
  const { rerender } = render(panelOn(7, call, callRaw));
  await openPicker();
  fireEvent.click(await pickerRow(/contract\.pdf/));

  rerender(panelOn(8, call, callRaw));
  await rowOf("inventory.pdf");
  await openPicker();
  await act(async () => finish(CONTRACT));

  expect(pickerIsOpen()).toBe(true);
  expect(screen.getByText("inventory.pdf")).toBeTruthy();
  expect(screen.queryByText("boiler-scan.png")).toBeNull();
});

test("Escape closes the picker but not the panel around it", async () => {
  const closePanel = vi.fn();
  render(
    <SlideOver title="Documents" onClose={closePanel}>
      {panelOn(7, fakeCall([[]], storedFiles(CONTRACT)), () => Promise.resolve(attached("saved", "x")))}
    </SlideOver>,
  );
  await openPicker();
  expect(document.activeElement).toBe(searchField());
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(await screen.findByRole("list", { name: "Stored documents" })).toBeTruthy();

  fireEvent.keyDown(searchField(), { key: "Escape" });

  expect(pickerIsOpen()).toBe(false);
  expect(closePanel).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(linkButton());

  fireEvent.keyDown(linkButton(), { key: "Escape" });
  expect(closePanel).toHaveBeenCalledTimes(1);
});
