import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BrowseDocumentsDto, CommandName, DocumentDto, DocumentLinkDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { NOTHING_SELECTED, toggle, type Selection } from "./documentSelection";
import { PreviewWindow } from "./PreviewWindow";

const ELM: DocumentLinkDto = { kind: "property", id: 1, label: "Elm Row 4, Lakeside" };
const ROBIN: DocumentLinkDto = { kind: "tenant", id: 4, label: "Robin Ash" };

const SCAN: DocumentDto = { id: 11, originalName: "boiler-scan.png", size: 2048, addedAt: "2026-11-02", viewableMime: "image/png", fileType: "image", links: [ELM, ROBIN], note: null };
const CONTRACT: DocumentDto = { id: 12, originalName: "contract.pdf", size: 4096, addedAt: "2026-11-03", viewableMime: "application/pdf", fileType: "pdf", links: [], note: null };
const SHEET: DocumentDto = { id: 13, originalName: "inventory.ods", size: 512, addedAt: "2026-11-04", viewableMime: null, fileType: "other", links: [], note: null };

const RECORDS: BrowseDocumentsDto["records"] = [
  { kind: "property", id: 1, label: "Elm Row 4, Lakeside", depth: 0, count: 1, parentLabel: null, hidden: false },
  { kind: "tenant", id: 4, label: "Robin Ash", depth: 0, count: 1, parentLabel: null, hidden: false },
];

function browsedWith(...documents: DocumentDto[]): BrowseDocumentsDto {
  return { documents, evidenceIds: [], records: RECORDS, unlinkedCount: 0, totalCount: 42, typeCounts: { image: 1, pdf: 1, other: 1 } };
}

type Answer = (args: unknown) => Promise<unknown>;

function fakeCall(answers: Partial<Record<CommandName, Answer>> = {}) {
  return vi.fn((command: CommandName, args?: unknown) => {
    const answer = answers[command];
    if (answer) return answer(args);
    if (command === "view_document") return Promise.resolve(new Uint8Array([1, 2, 3]).buffer);
    return Promise.resolve(undefined);
  });
}

type FakeCall = ReturnType<typeof fakeCall>;

const callsOf = (call: FakeCall, name: CommandName) => call.mock.calls.filter(([command]) => command === name);

interface HarnessProps {
  call: FakeCall;
  documents: DocumentDto[];
  evidenceIds: number[];
  startId: number;
  onClose: () => void;
}

function Harness({ call, documents: initial, evidenceIds: initialEvidence, startId, onClose }: HarnessProps) {
  const [documents, setDocuments] = useState(initial);
  const [evidenceIds, setEvidenceIds] = useState(initialEvidence);
  const [selected, setSelected] = useState<Selection>(NOTHING_SELECTED);
  const reload = async () => {
    const browsed = (await call("browse_documents", {})) as BrowseDocumentsDto;
    setDocuments(browsed.documents);
    setEvidenceIds(browsed.evidenceIds);
  };
  const deleteSelection = async () => {
    await call("delete_documents", { documentIds: [...selected] });
    setSelected(NOTHING_SELECTED);
    await reload();
  };
  return (
    <PreviewWindow
      call={call as unknown as Call}
      documents={documents}
      evidenceIds={evidenceIds}
      startId={startId}
      records={RECORDS}
      selected={selected}
      onToggleSelect={(id) => setSelected((current) => toggle(current, id))}
      onClearSelection={() => setSelected(NOTHING_SELECTED)}
      onDeleteSelection={deleteSelection}
      onReload={reload}
      onClose={onClose}
    />
  );
}

function renderPreview(call: FakeCall, startId = SCAN.id, documents = [SCAN, CONTRACT, SHEET], evidenceIds: number[] = []) {
  const onClose = vi.fn();
  render(<Harness call={call} documents={documents} evidenceIds={evidenceIds} startId={startId} onClose={onClose} />);
  return onClose;
}

const theWindow = () => screen.getAllByRole("dialog")[0];
const heading = () => within(theWindow()).getByRole("heading", { level: 2 }).textContent;
const position = () => within(theWindow()).getByText(/\d+ of \d+/).textContent;
const button = (name: string | RegExp) => screen.getByRole("button", { name }) as HTMLButtonElement;
const press = (key: string, target: Element = theWindow()) => fireEvent.keyDown(target, { key });

beforeEach(() => {
  URL.createObjectURL = vi.fn(() => "blob:rentbook/1");
  URL.revokeObjectURL = vi.fn();
});

afterEach(cleanup);

test("the header counts through the shown Documents, not the total, with one title", () => {
  renderPreview(fakeCall(), CONTRACT.id);

  expect(position()).toBe("2 of 3");
  expect(heading()).toBe("contract.pdf");
  expect(screen.getAllByText("contract.pdf")).toHaveLength(1);
});

test("the arrow buttons flip one Document and stop at both ends", () => {
  renderPreview(fakeCall());

  expect(button("Previous").disabled).toBe(true);
  fireEvent.click(button("Next"));
  expect(heading()).toBe("contract.pdf");
  fireEvent.click(button("Next"));
  expect(heading()).toBe("inventory.ods");
  expect(position()).toBe("3 of 3");
  expect(button("Next").disabled).toBe(true);
  fireEvent.click(button("Previous"));
  expect(heading()).toBe("contract.pdf");
});

test("the arrow keys flip and do nothing past either end", () => {
  renderPreview(fakeCall());

  press("ArrowLeft");
  expect(heading()).toBe("boiler-scan.png");
  press("ArrowRight");
  press("ArrowRight");
  expect(position()).toBe("3 of 3");
  press("ArrowRight");
  expect(position()).toBe("3 of 3");
  press("ArrowLeft");
  expect(heading()).toBe("contract.pdf");
});

test("a reload that drops the current Document stays at the same position", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(SCAN, SHEET)) });
  renderPreview(call, SCAN.id);
  fireEvent.click(button("Next"));
  fireEvent.click(button("+ Link to…"));
  fireEvent.click(screen.getByRole("checkbox", { name: /Robin Ash/ }));
  await act(async () => fireEvent.click(button("Apply to 1 documents")));

  expect(heading()).toBe("inventory.ods");
  expect(position()).toBe("2 of 2");
});

test("Space and X toggle selection and the footer offers Link N to… and Clear", () => {
  renderPreview(fakeCall());

  expect(button("Select").getAttribute("aria-pressed")).toBe("false");
  expect(screen.queryByRole("region", { name: "Selection" })).toBeNull();
  press(" ");
  expect(button("Selected").getAttribute("aria-pressed")).toBe("true");
  press("ArrowRight");
  press("x");
  const footer = screen.getByRole("region", { name: "Selection" });
  expect(within(footer).getByText("2 selected")).not.toBeNull();
  expect(within(footer).getByRole("button", { name: "Link 2 to…" })).not.toBeNull();

  press("X");
  expect(within(footer).getByText("1 selected")).not.toBeNull();
  fireEvent.click(within(footer).getByRole("button", { name: "Clear" }));
  expect(screen.queryByRole("region", { name: "Selection" })).toBeNull();
});

test("Space on a focused button toggles once and does not also press it", () => {
  renderPreview(fakeCall());
  const next = button("Next");
  next.focus();

  const notPrevented = press(" ", next);

  expect(notPrevented).toBe(false);
  expect(button("Selected").getAttribute("aria-pressed")).toBe("true");
  expect(heading()).toBe("boiler-scan.png");
});

test("Link N to… opens the Link dialog for the selected Documents", () => {
  renderPreview(fakeCall());
  press(" ");
  press("ArrowRight");
  press(" ");

  fireEvent.click(button("Link 2 to…"));

  expect(screen.getByRole("dialog", { name: "Link 2 documents" })).not.toBeNull();
});

test("Escape closes the window", () => {
  const onClose = renderPreview(fakeCall());
  press("Escape");
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("a click on the backdrop closes the window and a click inside it does not", () => {
  const onClose = renderPreview(fakeCall());

  fireEvent.mouseDown(theWindow());
  fireEvent.mouseDown(within(theWindow()).getByRole("complementary", { name: "Details" }));
  expect(onClose).not.toHaveBeenCalled();

  fireEvent.mouseDown(theWindow().parentElement as HTMLElement);
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("inside the Link dialog, Space types and Escape closes only the dialog", () => {
  const onClose = renderPreview(fakeCall());
  fireEvent.click(button("+ Link to…"));
  const search = screen.getByRole("searchbox", { name: "Search records" });

  press(" ", search);
  press("ArrowRight", search);
  press("Escape", search);

  expect(screen.queryByRole("dialog", { name: "Link 1 documents" })).toBeNull();
  expect(button("Select").getAttribute("aria-pressed")).toBe("false");
  expect(heading()).toBe("boiler-scan.png");
  expect(onClose).not.toHaveBeenCalled();

  press("Escape");
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("Escape in the delete confirm cancels it and keeps the window open", () => {
  const onClose = renderPreview(fakeCall());
  fireEvent.click(button("Delete document…"));

  press(" ");
  press("ArrowRight");
  press("Escape");

  expect(screen.queryByRole("group", { name: "Confirm delete" })).toBeNull();
  expect(button("Select").getAttribute("aria-pressed")).toBe("false");
  expect(heading()).toBe("boiler-scan.png");
  expect(onClose).not.toHaveBeenCalled();
});

test("an unviewable file never fetches its bytes and says it can't be previewed", async () => {
  const call = fakeCall();
  renderPreview(call, SHEET.id);
  await act(async () => undefined);

  const note = screen.getByText("This file can't be previewed here");
  expect(note.parentElement?.querySelector("button")).toBeNull();
  expect(callsOf(call, "view_document")).toHaveLength(0);
  expect(screen.getByText("File · 512 B · 2026-11-04")).not.toBeNull();
});

test("a viewable image is fetched and shown", async () => {
  const call = fakeCall();
  renderPreview(call);

  expect(await within(theWindow()).findByRole("img", { name: "boiler-scan.png" })).not.toBeNull();
  expect(call).toHaveBeenCalledWith("view_document", { documentId: SCAN.id });
  expect(screen.getByText("Image · 2.0 KB · 2026-11-02")).not.toBeNull();
});

test("a chip's ✕ unlinks that record and reloads", async () => {
  const unlinked = { ...SCAN, links: [ROBIN] };
  const call = fakeCall({
    unlink_document: () => Promise.resolve(unlinked),
    browse_documents: () => Promise.resolve(browsedWith(unlinked, CONTRACT, SHEET)),
  });
  renderPreview(call);

  await act(async () => fireEvent.click(button(`Unlink from ${ELM.label}`)));

  expect(call).toHaveBeenCalledWith("unlink_document", { documentId: SCAN.id, kind: "property", entityId: 1 });
  const changes = call.mock.calls.map(([command]) => command).filter((command) => command !== "view_document");
  expect(changes).toEqual(["unlink_document", "browse_documents"]);
  expect(screen.queryByRole("button", { name: `Unlink from ${ELM.label}` })).toBeNull();
  expect(button(`Unlink from ${ROBIN.label}`)).not.toBeNull();
});

test("deleting moves on to the Document that followed it", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(SCAN, SHEET)) });
  const onClose = renderPreview(call, CONTRACT.id);

  fireEvent.click(button("Delete document…"));
  expect(screen.getByText("Delete this document and its links?")).not.toBeNull();
  await act(async () => fireEvent.click(button("Yes, delete")));

  expect(call).toHaveBeenCalledWith("delete_document", { documentId: CONTRACT.id });
  expect(heading()).toBe("inventory.ods");
  expect(position()).toBe("2 of 2");
  expect(onClose).not.toHaveBeenCalled();
});

test("deleting the last Document in the order closes the window", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(SCAN, CONTRACT)) });
  const onClose = renderPreview(call, SHEET.id);

  fireEvent.click(button("Delete document…"));
  await act(async () => fireEvent.click(button("Yes, delete")));

  expect(call).toHaveBeenCalledWith("delete_document", { documentId: SHEET.id });
  expect(onClose).toHaveBeenCalled();
});

test("cancelling the delete confirm deletes nothing", () => {
  const call = fakeCall();
  renderPreview(call);

  fireEvent.click(button("Delete document…"));
  fireEvent.click(button("Cancel"));

  expect(callsOf(call, "delete_document")).toHaveLength(0);
  expect(button("Delete document…")).not.toBeNull();
});

test("a refused delete is shown in the window and nothing moves", async () => {
  const call = fakeCall({
    delete_document: () => Promise.reject({ kind: "DocumentNotFound", message: "that document no longer exists" }),
  });
  const onClose = renderPreview(call);

  fireEvent.click(button("Delete document…"));
  await act(async () => fireEvent.click(button("Yes, delete")));

  expect(within(theWindow()).getByRole("alert").textContent).toBe("that document no longer exists");
  expect(callsOf(call, "browse_documents")).toHaveLength(0);
  expect(heading()).toBe("boiler-scan.png");
  expect(onClose).not.toHaveBeenCalled();
});

const footer = () => screen.getByRole("region", { name: "Selection" });
const footerConfirm = () => within(footer()).getByRole("group", { name: "Confirm delete" });

test("the footer Delete asks first, and Cancel or Escape deletes nothing and keeps the window", () => {
  const call = fakeCall();
  const onClose = renderPreview(call);
  press(" ");
  press("ArrowRight");
  press(" ");

  fireEvent.click(within(footer()).getByRole("button", { name: "Delete" }));
  expect(within(footerConfirm()).getByText("Delete 2 documents and their links?")).not.toBeNull();
  fireEvent.click(within(footerConfirm()).getByRole("button", { name: "Cancel" }));
  expect(within(footer()).queryByRole("group", { name: "Confirm delete" })).toBeNull();

  fireEvent.click(within(footer()).getByRole("button", { name: "Delete" }));
  press("Escape");

  expect(within(footer()).queryByRole("group", { name: "Confirm delete" })).toBeNull();
  expect(within(footer()).getByText("2 selected")).not.toBeNull();
  expect(callsOf(call, "delete_documents")).toHaveLength(0);
  expect(onClose).not.toHaveBeenCalled();
});

test("the footer Delete and the single Delete confirm never show together", () => {
  renderPreview(fakeCall());
  press(" ");

  fireEvent.click(button("Delete document…"));
  fireEvent.click(within(footer()).getByRole("button", { name: "Delete" }));

  expect(screen.getAllByRole("group", { name: "Confirm delete" })).toEqual([footerConfirm()]);
});

test("Yes in the footer deletes the Selection and keeps the window on a Document that stays", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(SCAN, CONTRACT)) });
  const onClose = renderPreview(call);
  press("ArrowRight");
  press("ArrowRight");
  press(" ");
  press("ArrowLeft");

  fireEvent.click(within(footer()).getByRole("button", { name: "Delete" }));
  expect(within(footerConfirm()).getByText("Delete 1 document and its links?")).not.toBeNull();
  await act(async () => fireEvent.click(within(footerConfirm()).getByRole("button", { name: "Yes" })));

  expect(callsOf(call, "delete_documents")).toEqual([["delete_documents", { documentIds: [SHEET.id] }]]);
  expect(screen.queryByRole("region", { name: "Selection" })).toBeNull();
  expect(heading()).toBe("contract.pdf");
  expect(onClose).not.toHaveBeenCalled();
});

test("Yes in the footer closes the window when the shown Document was deleted", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(CONTRACT, SHEET)) });
  const onClose = renderPreview(call);
  press(" ");

  fireEvent.click(within(footer()).getByRole("button", { name: "Delete" }));
  await act(async () => fireEvent.click(within(footerConfirm()).getByRole("button", { name: "Yes" })));

  expect(callsOf(call, "delete_documents")).toEqual([["delete_documents", { documentIds: [SCAN.id] }]]);
  expect(onClose).toHaveBeenCalled();
});

test("a refused footer delete is shown in the window and keeps the Selection", async () => {
  const call = fakeCall({
    delete_documents: () => Promise.reject({ kind: "DocumentNotFound", message: "that document no longer exists" }),
  });
  const onClose = renderPreview(call);
  press(" ");

  fireEvent.click(within(footer()).getByRole("button", { name: "Delete" }));
  await act(async () => fireEvent.click(within(footerConfirm()).getByRole("button", { name: "Yes" })));

  expect(within(theWindow()).getByRole("alert").textContent).toBe("that document no longer exists");
  expect(within(footer()).getByText("1 selected")).not.toBeNull();
  expect(callsOf(call, "browse_documents")).toHaveLength(0);
  expect(onClose).not.toHaveBeenCalled();
});

const field = (name: "Name" | "Note") =>
  within(screen.getByRole("complementary", { name: "Details" })).getByLabelText(name) as HTMLInputElement | HTMLTextAreaElement;

test("Name and Note sit at the top of the Details panel, before Linked to", () => {
  renderPreview(fakeCall());
  const details = screen.getByRole("complementary", { name: "Details" });
  const linkedTo = within(details).getByRole("heading", { name: "Linked to" });

  expect(field("Name").value).toBe("boiler-scan.png");
  expect(field("Note").value).toBe("");
  expect(field("Name").compareDocumentPosition(linkedTo) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(field("Note").compareDocumentPosition(linkedTo) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("saving a new name renames the Document and shows the reloaded name", async () => {
  const call = fakeCall({
    rename_document: () => Promise.resolve({ ...SCAN, originalName: "boiler.png" }),
    browse_documents: () => Promise.resolve(browsedWith({ ...SCAN, originalName: "boiler.png" }, CONTRACT, SHEET)),
  });
  renderPreview(call);

  fireEvent.change(field("Name"), { target: { value: "  boiler.png  " } });
  await act(async () => fireEvent.click(button("Save name")));

  expect(callsOf(call, "rename_document")).toEqual([["rename_document", { id: SCAN.id, name: "  boiler.png  " }]]);
  expect(callsOf(call, "browse_documents")).toHaveLength(1);
  expect(field("Name").value).toBe("boiler.png");
  expect(heading()).toBe("boiler.png");
  expect(screen.queryByRole("button", { name: "Save name" })).toBeNull();
});

test("saving a note sends the typed text and shows the reloaded note", async () => {
  const call = fakeCall({
    browse_documents: () => Promise.resolve(browsedWith({ ...SCAN, note: "Serviced in March" }, CONTRACT, SHEET)),
  });
  renderPreview(call);

  fireEvent.change(field("Note"), { target: { value: "Serviced in March " } });
  await act(async () => fireEvent.click(button("Save note")));

  expect(callsOf(call, "set_document_note")).toEqual([["set_document_note", { id: SCAN.id, note: "Serviced in March " }]]);
  expect(callsOf(call, "browse_documents")).toHaveLength(1);
  expect(field("Note").value).toBe("Serviced in March");
});

test("clearing a note and saving sends empty text and shows the note cleared", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(SCAN, CONTRACT, SHEET)) });
  renderPreview(call, SCAN.id, [{ ...SCAN, note: "Old note" }, CONTRACT, SHEET]);
  expect(field("Note").value).toBe("Old note");

  fireEvent.change(field("Note"), { target: { value: "" } });
  await act(async () => fireEvent.click(button("Save note")));

  expect(callsOf(call, "set_document_note")).toEqual([["set_document_note", { id: SCAN.id, note: "" }]]);
  expect(callsOf(call, "browse_documents")).toHaveLength(1);
  expect(field("Note").value).toBe("");
});

test("Cancel puts back the stored name without calling anything", () => {
  const call = fakeCall();
  renderPreview(call);

  fireEvent.change(field("Name"), { target: { value: "something else" } });
  fireEvent.click(button("Cancel name"));

  expect(field("Name").value).toBe("boiler-scan.png");
  expect(callsOf(call, "rename_document")).toHaveLength(0);
  expect(callsOf(call, "browse_documents")).toHaveLength(0);
});

test("flipping to the next Document shows its own name, not the unsaved edit", () => {
  renderPreview(fakeCall());

  fireEvent.change(field("Name"), { target: { value: "half-typed" } });
  press("ArrowRight");

  expect(heading()).toBe("contract.pdf");
  expect(field("Name").value).toBe("contract.pdf");
  expect(screen.queryByRole("button", { name: "Save name" })).toBeNull();
});

test("a refused rename shows Rust's message and keeps the typed name", async () => {
  const call = fakeCall({
    rename_document: () => Promise.reject({ kind: "Validation", message: "a document name cannot be empty" }),
  });
  renderPreview(call);

  fireEvent.change(field("Name"), { target: { value: "   " } });
  await act(async () => fireEvent.click(button("Save name")));

  expect(within(theWindow()).getByRole("alert").textContent).toBe("a document name cannot be empty");
  expect(field("Name").value).toBe("   ");
  expect(callsOf(call, "browse_documents")).toHaveLength(0);
});

const NOT_LINKED = "Not linked to any record.";
const linkedTo = () => within(screen.getByRole("complementary", { name: "Details" }));

test("the Details show Evidence, the links, both, or that the Document is not linked", () => {
  const cases = [
    { document: CONTRACT, evidenceIds: [CONTRACT.id], evidence: true, notLinked: false },
    { document: SCAN, evidenceIds: [SCAN.id], evidence: true, notLinked: false },
    { document: SCAN, evidenceIds: [], evidence: false, notLinked: false },
    { document: CONTRACT, evidenceIds: [], evidence: false, notLinked: true },
  ];
  for (const { document, evidenceIds, evidence, notLinked } of cases) {
    renderPreview(fakeCall(), document.id, [document], evidenceIds);

    expect(linkedTo().queryByText("Evidence") !== null).toBe(evidence);
    expect(linkedTo().queryByText(NOT_LINKED) !== null).toBe(notLinked);
    expect(linkedTo().queryAllByRole("button", { name: /^Unlink from/ }).map((unlink) => unlink.getAttribute("aria-label"))).toEqual(
      document.links.map((link) => `Unlink from ${link.label}`),
    );
    if (evidence) expect(within(linkedTo().getByText("Evidence")).queryByRole("button")).toBeNull();
    cleanup();
  }
});

test("the Evidence mark follows the Document shown while flipping", () => {
  renderPreview(fakeCall(), SCAN.id, [SCAN, CONTRACT, SHEET], [CONTRACT.id]);
  expect(linkedTo().queryByText("Evidence")).toBeNull();

  fireEvent.click(button("Next"));
  expect(linkedTo().getByText("Evidence")).not.toBeNull();

  fireEvent.click(button("Next"));
  expect(linkedTo().queryByText("Evidence")).toBeNull();
  expect(linkedTo().getByText(NOT_LINKED)).not.toBeNull();
});

test("the preview drops the Evidence mark when a reload no longer names the Document", async () => {
  const call = fakeCall({ browse_documents: () => Promise.resolve(browsedWith(CONTRACT)) });
  renderPreview(call, CONTRACT.id, [CONTRACT], [CONTRACT.id]);
  expect(linkedTo().getByText("Evidence")).not.toBeNull();

  fireEvent.change(field("Note"), { target: { value: "Checked" } });
  await act(async () => fireEvent.click(button("Save note")));

  expect(linkedTo().queryByText("Evidence")).toBeNull();
  expect(linkedTo().getByText(NOT_LINKED)).not.toBeNull();
});
