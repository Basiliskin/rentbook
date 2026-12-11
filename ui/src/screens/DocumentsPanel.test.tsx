import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { AttachDocumentHeaders, CommandError, CommandName, DocumentDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsPanel } from "./DocumentsPanel";

const OBJECT_URL = "blob:rentbook/scan-1";

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png" };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 3 * 1024 * 1024, addedAt: "2026-11-03", viewableMime: "application/pdf" };
const SHEET: DocumentDto = { id: 13, originalName: "inventory.pdf", size: 512, addedAt: "2026-11-04", viewableMime: null };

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

function renderPanel(call: ReturnType<typeof fakeCall>, callRaw = vi.fn(() => Promise.resolve(99))) {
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

test("delete asks for confirmation before calling delete_document, then reloads", async () => {
  const call = fakeCall([[SCAN], []]);
  renderPanel(call);

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "Delete" }));
  expect(callsOf(call, "delete_document")).toHaveLength(0);

  fireEvent.click(screen.getByRole("button", { name: "Yes, delete" }));

  await screen.findByText("No documents yet.");
  expect(callsOf(call, "delete_document")).toEqual([["delete_document", { documentId: 11 }]]);
  expect(callsOf(call, "list_documents")).toHaveLength(2);
});

test("cancelling the delete keeps the row and makes no call", async () => {
  const call = fakeCall([[SCAN]]);
  renderPanel(call);

  fireEvent.click(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "Delete" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

  expect(callsOf(call, "delete_document")).toHaveLength(0);
  expect(within(await rowOf("boiler-scan.png")).getByRole("button", { name: "Delete" })).toBeTruthy();
});
